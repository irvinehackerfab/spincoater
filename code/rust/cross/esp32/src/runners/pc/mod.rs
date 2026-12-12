//! This module contains the functionality for running commands sent by the host PC.

pub mod channel;
pub mod server;

use core::mem::DropGuard;

use crate::{
    gpio::encoder::manual::{Differentiator, ENCODER_STATE, EncoderState},
    motor_control::{cubic_conversion, pid::Pid},
    runners::{
        LOOP_PERIOD, MAX_RPM, SETPOINT_LIST_LENGTH,
        pc::channel::{ResponseSenderMutex, RunnerRequestReceiver},
    },
};
use embassy_executor::task;
use embassy_sync::zerocopy_channel::{ReceiveSlot, SendSlot};
use embassy_time::{Ticker, Timer};
use esp_hal::{mcpwm::operator::PwmPin, peripherals::MCPWM0, time::Instant};
use heapless::Vec;
use libspincoater::{
    icd::{
        self,
        motion_profile::{
            HostMessage, McuMessage, Setpoint, State, next_setpoint_pair, next_setpoint_rpm,
        },
    },
    motor_control::{
        SystemLoop,
        feedback::{Feedback, LinearQuadraticRegulator, PiController},
        feedforward::{CubicFeedforward, Feedforward, LinearPlantInversionFeedforward},
    },
    pwm::{DutyCycle, HALF_POWER_DUTY, STOP_DUTY},
};

/// The duty cycle to run at during the constant duty test.
///
/// This is currently set to a duty cycle that results in around 5000 RPM.
const SYS_ID_CONSTANT_DUTY: u16 = 5170;

/// How long to run the constant duty test in microseconds.
///
/// This is currently set to a time that allows for the motor to reach steady state.
const SYS_ID_TIME_MICROS: u32 = 10_000_000;

/// The type of motion to execute.
#[derive(Debug)]
pub enum RunKind {
    /// Host-defined motion profile.
    ///
    /// The setpoints are already in the Vec.
    MotionProfile,
    /// Host-defined constant RPM.
    Constant(Setpoint),
    /// A constant duty cycle and then a linearly increasing duty cycle.
    SystemIdentification,
}

/// The runner that executes motion profiles.
pub struct Runner<S> {
    setpoints: &'static mut Vec<Setpoint, SETPOINT_LIST_LENGTH>,
    pwm_pin: PwmPin<'static, MCPWM0<'static>, 0, true>,
    from_server: RunnerRequestReceiver,
    to_server: &'static ResponseSenderMutex,
    /// The optional [`SystemLoop`].
    system: S,
}

impl<S> Runner<S> {
    pub const fn new(
        setpoints: &'static mut Vec<Setpoint, SETPOINT_LIST_LENGTH>,
        pwm_pin: PwmPin<'static, MCPWM0<'static>, 0, true>,
        from_server: RunnerRequestReceiver,
        to_server: &'static ResponseSenderMutex,
        system: S,
    ) -> Self {
        Self {
            setpoints,
            pwm_pin,
            from_server,
            to_server,
            system,
        }
    }

    /// Clears all setpoints except for the 0 rpm 0 time element.
    ///
    /// This is an associated method so it can be called while other parts of [`Runner`] are borrowed.
    fn clear(setpoints: &mut Vec<Setpoint, SETPOINT_LIST_LENGTH>) {
        setpoints.truncate(1);
    }

    /// Waits until the RPM is 0.
    ///
    /// Returns [`Err`] if and only if the host sent a stop request.
    async fn wait_until_not_rotating(&mut self) -> Result<(), ()> {
        loop {
            // Clear the buffer.
            // If the motor isn't running, the buffer will still be empty the next time it is checked.
            ENCODER_STATE.with(EncoderState::reset);
            Timer::after_secs(1).await;
            // Check for stop requests.
            if self.should_stop() {
                return Err(());
            }
            if ENCODER_STATE.with(|buffer| buffer.is_empty()) {
                break Ok(());
            }
        }
    }

    /// Sets up the runner using commands from the server.
    ///
    /// Repeatedly waits for setpoints until a start message is received.
    ///
    /// Returns the type of motion to execute.
    #[must_use]
    async fn setup(&mut self) -> RunKind {
        loop {
            let mut message =
                DropGuard::new(self.from_server.receive().await, ReceiveSlot::receive_done);
            match &mut **message {
                HostMessage::Add(setpoint) => {
                    // Limit the rpm.
                    // We don't need to send anything to the user because the setpoint RPM will update accordingly.
                    setpoint.rpm = setpoint.rpm.min(MAX_RPM);
                    let _ = self.setpoints.push(setpoint.clone());
                }
                HostMessage::ClearSetpoints => Self::clear(self.setpoints),
                HostMessage::Start => {
                    // Sort the setpoints just in case the host PC sent them out of order.
                    self.setpoints.sort();
                    break RunKind::MotionProfile;
                }
                HostMessage::Run(setpoint) => {
                    break RunKind::Constant(setpoint.clone());
                }
                HostMessage::IdentifySystem => {
                    break RunKind::SystemIdentification;
                }
                HostMessage::Stop => {}
            }
        }
    }

    /// Executes system identification,
    /// logging info every iteration.
    async fn execute_system_identification(&mut self) {
        if !self.quasistatic_test().await {
            return;
        }
        // Don't start the second test until the RPM is 0.
        if self.wait_until_not_rotating().await.is_err() {
            return;
        }
        let _ = self.dynamic_test().await;
    }

    /// Runs the spincoater with a linearly increasing duty cycle.
    ///
    /// See [WPILib](https://docs.wpilib.org/en/stable/docs/software/advanced-controls/system-identification/creating-routine.html) for more info.
    ///
    /// Returns whether or not system identification should continue.
    #[must_use]
    async fn quasistatic_test(&mut self) -> bool {
        let starting_time = Instant::now();
        let mut ticker = Ticker::every(LOOP_PERIOD);
        let mut differentiator = Differentiator::new(starting_time);
        let mut message_to_send = McuMessage::Finished;
        // Run at a linearly increasing duty cycle
        'run_1: for duty_cycle in STOP_DUTY..HALF_POWER_DUTY - 400 {
            // Run each duty cycle 8 times so that the first test takes 160 seconds.
            for _ in 0..20 {
                let now = Instant::now();

                // Check for stop requests.
                if self.should_stop() {
                    break 'run_1;
                }

                #[allow(
                    clippy::arithmetic_side_effects,
                    reason = "Timer is monotonic and this program will not run for 36,558 years so the time will not overflow."
                )]
                let Ok(elapsed_since_start_micros) =
                    u32::try_from((now - starting_time).as_micros())
                else {
                    break 'run_1;
                };

                // Get current RPM and angular acceleration
                let Some(current_rpm) = ENCODER_STATE.with(EncoderState::calculate_rpm) else {
                    message_to_send = McuMessage::Overfull;
                    break 'run_1;
                };
                let current_angular_accel = differentiator.differentiate(current_rpm, now);

                self.pwm_pin.set_timestamp(duty_cycle);

                // Logging
                let state = State {
                    setpoint_rpm: 0.,
                    current_rpm,
                    estimated_rpm: 0.,
                    rpm_error: 0.,
                    angular_accel: current_angular_accel,
                    duty_cycle: f32::from(duty_cycle),
                    time: elapsed_since_start_micros,
                };
                self.send_message(&McuMessage::State(state)).await;

                // Sleep
                ticker.next().await;
            }
        }
        // Disable PWM
        self.pwm_pin.set_timestamp(STOP_DUTY);
        // Report that the first test is finished.
        self.send_message(&message_to_send).await;
        !matches!(message_to_send, McuMessage::Overfull)
    }

    /// Runs the spincoater with a constant duty cycle.
    ///
    /// See [WPILib](https://docs.wpilib.org/en/stable/docs/software/advanced-controls/system-identification/creating-routine.html) for more info.
    ///
    /// Returns whether or not system identification should continue.
    #[must_use]
    async fn dynamic_test(&mut self) -> bool {
        let starting_time = Instant::now();
        let mut ticker = Ticker::every(LOOP_PERIOD);
        let mut differentiator = Differentiator::new(starting_time);
        // Run at a constant duty cycle
        let message = loop {
            let now = Instant::now();

            // Check for stop requests.
            if self.should_stop() {
                break McuMessage::Finished;
            }

            #[allow(
                clippy::arithmetic_side_effects,
                reason = "Timer is monotonic and this program will not run for 36,558 years so the time will not overflow."
            )]
            let Ok(elapsed_since_start_micros) = u32::try_from((now - starting_time).as_micros())
            else {
                break McuMessage::Finished;
            };
            // Check if we finished.
            if elapsed_since_start_micros >= SYS_ID_TIME_MICROS {
                break McuMessage::Finished;
            }

            // Get current RPM and angular acceleration
            let Some(current_rpm) = ENCODER_STATE.with(EncoderState::calculate_rpm) else {
                break McuMessage::Overfull;
            };
            let current_angular_accel = differentiator.differentiate(current_rpm, now);

            self.pwm_pin.set_timestamp(SYS_ID_CONSTANT_DUTY);

            // Logging
            let state = State {
                setpoint_rpm: 0.,
                current_rpm,
                estimated_rpm: 0.,
                rpm_error: 0.,
                angular_accel: current_angular_accel,
                duty_cycle: f32::from(SYS_ID_CONSTANT_DUTY),
                time: elapsed_since_start_micros,
            };
            self.send_message(&McuMessage::State(state)).await;

            // Sleep
            ticker.next().await;
        };
        // Disable PWM
        self.pwm_pin.set_timestamp(STOP_DUTY);
        // Report that the second test is finished.
        self.send_message(&message).await;
        !matches!(message, McuMessage::Overfull)
    }

    /// Sends a message to the server.
    async fn send_message(&self, message: &McuMessage) {
        DropGuard::new(
            self.to_server.lock().await.send().await,
            SendSlot::send_done,
        )
        .clone_from(&icd::McuMessage::MotionProfile(message.clone()));
    }

    /// Returns `true` if the host sent a stop request. Discards all other messages from the host.
    fn should_stop(&mut self) -> bool {
        while let Some(slot) = self.from_server.try_receive()
            // Immediately wrap the slot to avoid potential misuse
            && let message = DropGuard::new(slot, ReceiveSlot::receive_done)
        {
            if matches!(**message, HostMessage::Stop) {
                return true;
            }
        }
        false
    }
}

impl<S> Runner<S>
where
    Self: ExecuteCommands,
{
    /// Runs the main control loop.
    async fn run(mut self) -> ! {
        'outer: loop {
            Self::clear(self.setpoints);
            let run_kind = self.setup().await;
            // Don't start until the RPM is 0.
            if self.wait_until_not_rotating().await.is_err() {
                continue 'outer;
            }
            match run_kind {
                RunKind::MotionProfile => self.execute_motion_profile().await,
                RunKind::Constant(setpoint) => self.execute_single_rpm(setpoint).await,
                RunKind::SystemIdentification => self.execute_system_identification().await,
            }
        }
    }
}

/// This trait helps to deduplicate the interface between [`Runner`]s with different `system`s.
#[allow(
    async_fn_in_trait,
    reason = "We are only using this trait in our own code."
)]
pub trait ExecuteCommands {
    /// Executes a single RPM,
    /// logging info every iteration and checking for a stop command.
    async fn execute_single_rpm(&mut self, setpoint: Setpoint);

    /// Executes the motion profile,
    /// logging info every iteration and checking for a stop command.
    async fn execute_motion_profile(&mut self);
}

impl ExecuteCommands for Runner<()> {
    async fn execute_single_rpm(&mut self, setpoint: Setpoint) {
        let starting_time = Instant::now();
        let mut ticker = Ticker::every(LOOP_PERIOD);
        let mut differentiator = Differentiator::new(starting_time);
        // Feedforward
        // We can get the feedforward for the entire run.
        let setpoint_rpm = f32::from(setpoint.rpm);
        let setpoint_duty_cycle = cubic_conversion(setpoint_rpm);

        // Feedback
        // Initialize the controller
        let mut pi_controller = Pid::new();

        let message = loop {
            let now = Instant::now();

            #[allow(
                clippy::arithmetic_side_effects,
                reason = "Timer is monotonic and this program will not run for 36,558 years so the time will not overflow."
            )]
            let Ok(elapsed_since_start_micros) = u32::try_from((now - starting_time).as_micros())
            else {
                break McuMessage::Finished;
            };
            // Check if we finished.
            if elapsed_since_start_micros >= setpoint.time {
                break McuMessage::Finished;
            }

            // Check for stop requests.
            if self.should_stop() {
                break McuMessage::Finished;
            }

            // Get current RPM and angular acceleration
            let Some(current_rpm) = ENCODER_STATE.with(EncoderState::calculate_rpm) else {
                break McuMessage::Overfull;
            };
            let current_angular_accel = differentiator.differentiate(current_rpm, now);

            // Feedback
            let negative_rpm_error = setpoint_rpm - current_rpm;
            let output = pi_controller.next_control_output(negative_rpm_error);
            let duty_cycle = setpoint_duty_cycle + output;

            // Limit to half of the max power to avoid tripping overcurrent protection
            self.pwm_pin
                .set_timestamp(DutyCycle::from(duty_cycle).min(HALF_POWER_DUTY));

            // Logging
            let state = State {
                setpoint_rpm,
                current_rpm,
                estimated_rpm: 0.,
                rpm_error: -negative_rpm_error,
                angular_accel: current_angular_accel,
                duty_cycle,
                time: elapsed_since_start_micros,
            };
            self.send_message(&McuMessage::State(state)).await;

            // Sleep
            ticker.next().await;
        };
        // Disable PWM
        self.pwm_pin.set_timestamp(STOP_DUTY);
        // Report that the motion profile is finished.
        self.send_message(&message).await;
    }

    async fn execute_motion_profile(&mut self) {
        let starting_time = Instant::now();
        let mut ticker = Ticker::every(LOOP_PERIOD);
        let mut differentiator = Differentiator::new(starting_time);
        let mut setpoint_idx = 0;

        // Feedback
        // Initialize the controller
        let mut pi_controller = Pid::new();

        let message = loop {
            let now = Instant::now();

            #[allow(
                clippy::arithmetic_side_effects,
                reason = "Timer is monotonic and this program will not run for 36,558 years so the time will not overflow."
            )]
            let Ok(elapsed_since_start_micros) = u32::try_from((now - starting_time).as_micros())
            else {
                break McuMessage::Finished;
            };

            // Check for stop requests.
            if self.should_stop() {
                break McuMessage::Finished;
            }

            // Get current RPM and angular acceleration
            let Some(current_rpm) = ENCODER_STATE.with(EncoderState::calculate_rpm) else {
                break McuMessage::Overfull;
            };
            let current_angular_accel = differentiator.differentiate(current_rpm, now);

            // Feedforward
            // Get next pair of setpoints.
            // If there are no more, the motion profile is finished.
            let Some((previous_setpoint, current_setpoint)) = next_setpoint_pair(
                self.setpoints,
                &mut setpoint_idx,
                elapsed_since_start_micros,
            ) else {
                break McuMessage::Finished;
            };

            // Get setpoint rpm.
            #[allow(clippy::cast_precision_loss)]
            let setpoint_rpm = next_setpoint_rpm(
                previous_setpoint,
                current_setpoint,
                elapsed_since_start_micros as f32,
            );
            // Then we need to interpolate to find the required duty cycle.
            let setpoint_duty_cycle = cubic_conversion(setpoint_rpm);

            // Feedback
            let negative_rpm_error = setpoint_rpm - current_rpm;
            let output = pi_controller.next_control_output(negative_rpm_error);
            let duty_cycle = setpoint_duty_cycle + output;

            // Limit to half of the max power to avoid tripping overcurrent protection
            self.pwm_pin
                .set_timestamp(DutyCycle::from(duty_cycle).min(HALF_POWER_DUTY));

            // Logging
            let state = State {
                setpoint_rpm,
                current_rpm,
                estimated_rpm: 0.,
                rpm_error: -negative_rpm_error,
                angular_accel: current_angular_accel,
                duty_cycle,
                time: elapsed_since_start_micros,
            };
            self.send_message(&McuMessage::State(state)).await;

            // Sleep
            ticker.next().await;
        };
        // Disable PWM
        self.pwm_pin.set_timestamp(STOP_DUTY);
        // Report that the motion profile is finished.
        self.send_message(&message).await;
    }
}

impl<FB, FF> ExecuteCommands for Runner<&'static mut SystemLoop<FB, FF>>
where
    FB: Feedback,
    FF: Feedforward,
{
    async fn execute_single_rpm(&mut self, setpoint: Setpoint) {
        let starting_time = Instant::now();
        let mut ticker = Ticker::every(LOOP_PERIOD);
        let mut differentiator = Differentiator::new(starting_time);
        // Reset system
        self.system.reset(0., false);
        // We can get the setpoint for the entire run.
        let setpoint_rpm = f32::from(setpoint.rpm);
        self.system.set_next_r(setpoint_rpm);

        let message = loop {
            let now = Instant::now();

            #[allow(
                clippy::arithmetic_side_effects,
                reason = "Timer is monotonic and this program will not run for 36,558 years so the time will not overflow."
            )]
            let Ok(elapsed_since_start_micros) = u32::try_from((now - starting_time).as_micros())
            else {
                break McuMessage::Finished;
            };
            // Check if we finished.
            if elapsed_since_start_micros >= setpoint.time {
                break McuMessage::Finished;
            }

            // Check for stop requests.
            if self.should_stop() {
                break McuMessage::Finished;
            }

            // Get current RPM and angular acceleration
            let Some(current_rpm) = ENCODER_STATE.with(EncoderState::calculate_rpm) else {
                break McuMessage::Overfull;
            };
            let current_angular_accel = differentiator.differentiate(current_rpm, now);

            // Correct our Kalman filter's state estimate with encoder data.
            self.system.correct(current_rpm);

            // Calculate the feedback output and update the Kalman filter.
            self.system.predict();

            // Get the duty cycle to send to the motor.
            // We add `STOP_DUTY` to re-center the duty cycle at the true 0 value.
            let duty_cycle = self.system.control_input() + f32::from(STOP_DUTY);

            self.pwm_pin.set_timestamp(*DutyCycle::from(duty_cycle));

            // Logging
            let state = State {
                setpoint_rpm,
                current_rpm,
                estimated_rpm: self.system.state_estimate(),
                rpm_error: current_rpm - setpoint_rpm,
                angular_accel: current_angular_accel,
                duty_cycle,
                time: elapsed_since_start_micros,
            };
            self.send_message(&McuMessage::State(state)).await;

            // Sleep
            ticker.next().await;
        };
        // Disable PWM
        self.pwm_pin.set_timestamp(STOP_DUTY);
        // Report that the motion profile is finished.
        self.send_message(&message).await;
    }

    async fn execute_motion_profile(&mut self) {
        let starting_time = Instant::now();
        let mut ticker = Ticker::every(LOOP_PERIOD);
        let mut differentiator = Differentiator::new(starting_time);
        let mut setpoint_idx = 0;
        // Reset system
        self.system.reset(0., false);

        let message = loop {
            let now = Instant::now();

            #[allow(
                clippy::arithmetic_side_effects,
                reason = "Timer is monotonic and this program will not run for 36,558 years so the time will not overflow."
            )]
            let Ok(elapsed_since_start_micros) = u32::try_from((now - starting_time).as_micros())
            else {
                break McuMessage::Finished;
            };

            // Check for stop requests.
            if self.should_stop() {
                break McuMessage::Finished;
            }

            // Get current RPM and angular acceleration
            let Some(current_rpm) = ENCODER_STATE.with(EncoderState::calculate_rpm) else {
                break McuMessage::Overfull;
            };
            let current_angular_accel = differentiator.differentiate(current_rpm, now);

            // Feedforward
            // Get next pair of setpoints.
            // If there are no more, the motion profile is finished.
            let Some((previous_setpoint, current_setpoint)) = next_setpoint_pair(
                self.setpoints,
                &mut setpoint_idx,
                elapsed_since_start_micros,
            ) else {
                break McuMessage::Finished;
            };

            // Get setpoint rpm.
            #[allow(clippy::cast_precision_loss)]
            let setpoint_rpm = next_setpoint_rpm(
                previous_setpoint,
                current_setpoint,
                elapsed_since_start_micros as f32,
            );
            self.system.set_next_r(setpoint_rpm);

            // Correct our Kalman filter's state estimate with encoder data.
            self.system.correct(current_rpm);

            // Calculate the feedback output and update the Kalman filter.
            self.system.predict();

            // Get the duty cycle to send to the motor.
            // We add `STOP_DUTY` to re-center the duty cycle at the true 0 value.
            let duty_cycle = self.system.control_input() + f32::from(STOP_DUTY);

            self.pwm_pin.set_timestamp(*DutyCycle::from(duty_cycle));

            // Logging
            let state = State {
                setpoint_rpm,
                current_rpm,
                estimated_rpm: self.system.state_estimate(),
                rpm_error: current_rpm - setpoint_rpm,
                angular_accel: current_angular_accel,
                duty_cycle,
                time: elapsed_since_start_micros,
            };
            self.send_message(&McuMessage::State(state)).await;

            // Sleep
            ticker.next().await;
        };
        // Disable PWM
        self.pwm_pin.set_timestamp(STOP_DUTY);
        // Report that the motion profile is finished.
        self.send_message(&message).await;
    }
}

/// Runs the [`Runner`] without a [`SystemLoop`].
#[task]
pub async fn run_without_system(runner: Runner<()>) {
    runner.run().await;
}

/// Runs the [`Runner`] with a linear [`SystemLoop`].
#[task]
pub async fn run_with_linear_system(
    runner: Runner<
        &'static mut SystemLoop<LinearQuadraticRegulator, LinearPlantInversionFeedforward>,
    >,
) {
    runner.run().await;
}

/// Runs the [`Runner`] with a custom [`SystemLoop`].
#[task]
pub async fn run_with_system(
    runner: Runner<&'static mut SystemLoop<PiController, CubicFeedforward>>,
) {
    runner.run().await;
}
