//! This module contains the functionality for running commands sent by the host PC.

pub mod channel;
pub mod server;

use core::ops::Neg;

use crate::{
    gpio::{
        encoder::{Differentiator, ENCODER_STATE, EncoderState},
        pwm::{SETPOINT_LIST_LENGTH, cubic_conversion},
    },
    pid::Pid,
    runners::{
        LOOP_PERIOD, MAX_RPM,
        pc::channel::{ResponseSenderMutex, RunnerRequestReceiver},
    },
};
use embassy_executor::task;
use embassy_time::{Ticker, Timer};
use esp_hal::{mcpwm::operator::PwmPin, peripherals::MCPWM0, time::Instant};
use heapless::Vec;
use sc_messages::{
    icd,
    motion_profile::{HostMessage, McuMessage, Setpoint, State},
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
pub struct Runner {
    setpoints: &'static mut Vec<Setpoint, SETPOINT_LIST_LENGTH>,
    pwm_pin: PwmPin<'static, MCPWM0<'static>, 0, true>,
    from_server: RunnerRequestReceiver,
    to_server: &'static ResponseSenderMutex,
}

impl Runner {
    pub const fn new(
        setpoints: &'static mut Vec<Setpoint, SETPOINT_LIST_LENGTH>,
        pwm_pin: PwmPin<'static, MCPWM0<'static>, 0, true>,
        from_server: RunnerRequestReceiver,
        to_server: &'static ResponseSenderMutex,
    ) -> Self {
        Self {
            setpoints,
            pwm_pin,
            from_server,
            to_server,
        }
    }

    /// Clears all setpoints except for the 0 rpm 0 time element.
    fn clear(&mut self) {
        self.setpoints.truncate(1);
    }

    /// Runs the main control loop.
    async fn run(mut self) -> ! {
        'outer: loop {
            self.clear();
            let run_kind = self.setup().await;
            // Don't start until the RPM is 0.
            if self.wait_until_not_rotating().await.is_err() {
                continue 'outer;
            }
            match run_kind {
                RunKind::MotionProfile => self.execute_motion_profile().await,
                RunKind::Constant(setpoint) => self.execute_single_rpm(&setpoint).await,
                RunKind::SystemIdentification => self.execute_system_identification().await,
            }
        }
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
        let run_kind = loop {
            match self.from_server.receive().await {
                HostMessage::Add(setpoint) => {
                    // Limit the rpm.
                    // We don't need to send anything to the user because the setpoint RPM will update accordingly.
                    let mut setpoint = setpoint.clone();
                    setpoint.rpm = setpoint.rpm.min(MAX_RPM);
                    let _ = self.setpoints.push(setpoint);
                }
                HostMessage::ClearSetpoints => self.clear(),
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
            self.from_server.receive_done();
        };
        // Handle the cases where the loop breaks.
        self.from_server.receive_done();
        run_kind
    }

    /// Executes a single RPM,
    /// logging info every iteration and checking for a stop command.
    async fn execute_single_rpm(&mut self, setpoint: &Setpoint) {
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
            let duty_cycle = DutyCycle::from(setpoint_duty_cycle + output);

            // Limit to half of the max power to avoid tripping overcurrent protection
            self.pwm_pin.set_timestamp(duty_cycle.min(HALF_POWER_DUTY));

            // Logging
            let state = State {
                setpoint_rpm,
                current_rpm,
                rpm_error: negative_rpm_error.neg(),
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

    /// Executes the motion profile,
    /// logging info every iteration and checking for a stop command.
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
            let Some((previous_setpoint, current_setpoint)) =
                self.next_setpoint_pair(&mut setpoint_idx, elapsed_since_start_micros)
            else {
                break McuMessage::Finished;
            };

            // Get setpoint rpm.
            let setpoint_rpm = Self::next_setpoint_rpm(
                previous_setpoint,
                current_setpoint,
                elapsed_since_start_micros,
            );
            // Then we need to interpolate to find the required duty cycle.
            let setpoint_duty_cycle = cubic_conversion(setpoint_rpm);

            // Feedback
            let negative_rpm_error = setpoint_rpm - current_rpm;
            let output = pi_controller.next_control_output(negative_rpm_error);
            let duty_cycle = DutyCycle::from(setpoint_duty_cycle + output);

            // Limit to half of the max power to avoid tripping overcurrent protection
            self.pwm_pin.set_timestamp(duty_cycle.min(HALF_POWER_DUTY));

            // Logging
            let state = State {
                setpoint_rpm,
                current_rpm,
                rpm_error: negative_rpm_error.neg(),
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
        'run_1: for duty_cycle in STOP_DUTY..HALF_POWER_DUTY {
            // Run each duty cycle 4 times so that the first test takes 64 seconds.
            for _ in 0..4 {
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
                    rpm_error: 0.,
                    angular_accel: current_angular_accel,
                    duty_cycle: DutyCycle::from(duty_cycle),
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
                rpm_error: 0.,
                angular_accel: current_angular_accel,
                duty_cycle: DutyCycle::from(SYS_ID_CONSTANT_DUTY),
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

    /// Gets the next pair of setpoints.
    ///
    /// Returns [`None`] if there are no more pairs of setpoints to act on.
    fn next_setpoint_pair(
        &self,
        setpoint_idx: &mut usize,
        elapsed_since_start_micros: u32,
    ) -> Option<(&Setpoint, &Setpoint)> {
        loop {
            #[allow(
                clippy::arithmetic_side_effects,
                reason = "Incrementing the index by 1 will never overflow because `self.setpoints.get(usize::MAX)` will always return [`None`] before that can happen"
            )]
            let next_setpoint_idx = *setpoint_idx + 1;
            let current_setpoint = self.setpoints.get(next_setpoint_idx)?;
            let previous_setpoint = self
                .setpoints
                .get(*setpoint_idx)
                .unwrap_or_else(|| unreachable!("next_setpoint_idx > setpoint_idx"));
            // Only act on setpoints that haven't passed.
            if elapsed_since_start_micros <= current_setpoint.time {
                return Some((previous_setpoint, current_setpoint));
            }
            *setpoint_idx = next_setpoint_idx;
        }
    }

    /// Gets the next setpoint RPM.
    ///
    /// See [Wikipedia's explanation for linear approximation](https://en.wikipedia.org/wiki/Linear_interpolation#Linear_interpolation_as_an_approximation).
    #[allow(
        clippy::cast_precision_loss,
        reason = "The program will not run for 36,558 years"
    )]
    fn next_setpoint_rpm(
        previous_setpoint: &Setpoint,
        current_setpoint: &Setpoint,
        elapsed_since_start_micros: u32,
    ) -> f32 {
        let (setpoint, time) = (
            f32::from(current_setpoint.rpm),
            current_setpoint.time as f32,
        );
        let (previous_setpoint, previous_time) = (
            f32::from(previous_setpoint.rpm),
            previous_setpoint.time as f32,
        );
        let now = elapsed_since_start_micros as f32;
        previous_setpoint.algebraic_add(
            setpoint
                .algebraic_sub(previous_setpoint)
                .algebraic_div(time.algebraic_sub(previous_time))
                .algebraic_mul(now.algebraic_sub(previous_time)),
        )
    }

    /// Sends a message to the server.
    async fn send_message(&self, message: &McuMessage) {
        let mut lock = self.to_server.lock().await;
        let buf = lock.send().await;
        *buf = icd::McuMessage::MotionProfile(message.clone());
        lock.send_done();
    }

    /// Returns `true` if the host sent a stop request. Discards all other messages from the host.
    fn should_stop(&mut self) -> bool {
        while let Some(message) = self.from_server.try_receive() {
            let should_stop = matches!(message, HostMessage::Stop);
            self.from_server.receive_done();
            if should_stop {
                return true;
            }
        }
        false
    }
}

/// Runs the [`Runner`] forever.
#[task]
pub async fn run(runner: Runner) {
    runner.run().await;
}
