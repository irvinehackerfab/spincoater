//! This module contains the functionality for running the spincoater with the touchscreen.

pub mod channel;

use crate::{
    gpio::{
        display::terminal::channel::{TerminalSender, TuiEvent},
        encoder::{
            manual::{ENCODER_STATE, EncoderState},
            motor_to_plate_revolutions, plate_to_motor_revolutions,
        },
    },
    motor_control::{cubic_conversion, pid::Pid},
    runners::LOOP_PERIOD,
};
use channel::{RunAt, RunnerReceiver, RunnerRequest};
use defmt::error;
use embassy_executor::task;
use embassy_time::{Ticker, Timer};
use esp_hal::{
    mcpwm::operator::PwmPin,
    peripherals::MCPWM0,
    time::{Duration, Instant},
};
use libspincoater::{
    motor_control::{
        SystemLoop,
        feedback::{Feedback, LinearQuadraticRegulator, PiController},
        feedforward::{CubicFeedforward, Feedforward, LinearPlantInversionFeedforward},
    },
    pwm::{DutyCycle, HALF_POWER_DUTY, STOP_DUTY},
};

/// The time between motor/time updates on the terminal.
const LOG_PERIOD: Duration = Duration::from_millis(250);

/// The runner that executes single RPM values.
pub struct Runner<S> {
    pwm_pin: PwmPin<'static, MCPWM0<'static>, 0, true>,
    from_terminal: RunnerReceiver,
    to_terminal: TerminalSender,
    /// The optional [`SystemLoop`].
    system: S,
}

impl<S> Runner<S> {
    /// Creates the runner.
    #[must_use]
    pub const fn new(
        pwm_pin: PwmPin<'static, MCPWM0<'static>, 0, true>,
        from_terminal: RunnerReceiver,
        to_terminal: TerminalSender,
        system: S,
    ) -> Self {
        Self {
            pwm_pin,
            from_terminal,
            to_terminal,
            system,
        }
    }

    /// Returns `true` if the host sent a stop request. Discards all other messages from the host.
    fn should_stop(&mut self) -> bool {
        while let Ok(message) = self.from_terminal.try_receive() {
            if matches!(message, RunnerRequest::Stop) {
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
    ///
    /// # Panics
    /// Panics if the encoder is not in the mutex.
    pub async fn run(mut self) -> ! {
        'outer: loop {
            if let RunnerRequest::Run(run_at) = self.from_terminal.receive().await {
                // Don't start until the RPM is 0.
                loop {
                    // Clear the buffer.
                    // If the motor isn't running, the RPM will be 0 the next time it is checked.
                    ENCODER_STATE.with(EncoderState::reset);
                    Timer::after_secs(1).await;
                    // Check for stop requests.
                    if self.should_stop() {
                        continue 'outer;
                    }
                    if ENCODER_STATE.with(|buffer| buffer.is_empty()) {
                        break;
                    }
                }
                self.execute(run_at).await;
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
    /// Executes the run request,
    /// logging info every iteration and checking for a stop command.
    async fn execute(&mut self, run_at: RunAt);
}

impl ExecuteCommands for Runner<()> {
    async fn execute(&mut self, run_at: RunAt) {
        let starting_time = Instant::now();
        let mut ticker = Ticker::every(LOOP_PERIOD);
        let mut previous_log = starting_time;
        // Feedforward
        // First we need to convert from plate rpm to motor rpm.
        let setpoint_rpm = plate_to_motor_revolutions(f32::from(run_at.rpm));
        let setpoint_duty_cycle = cubic_conversion(setpoint_rpm);

        // Feedback
        // Initialize the controller
        let mut pi_controller = Pid::new();

        loop {
            // Check for stop requests.
            if self.should_stop() {
                break;
            }

            // Check if we finished.
            let time_since_start_secs = starting_time
                .elapsed()
                .as_secs()
                .try_into()
                .unwrap_or(u16::MAX);
            if time_since_start_secs >= run_at.time {
                break;
            }

            // Feedback
            let Some(current_rpm) = ENCODER_STATE.with(EncoderState::calculate_rpm) else {
                error!(
                    "The buffer overfilled due to too many spurious interrupts. Please consider increasing the buffer size."
                );
                break;
            };
            let negative_rpm_error = setpoint_rpm - current_rpm;
            let output = pi_controller.next_control_output(negative_rpm_error);
            let duty_cycle = DutyCycle::from(setpoint_duty_cycle + output);

            // Limit to half of the max power to avoid tripping overcurrent protection
            self.pwm_pin.set_timestamp(duty_cycle.min(HALF_POWER_DUTY));

            // Logging
            let now = Instant::now();
            #[allow(
                clippy::arithmetic_side_effects,
                reason = "Timer is monotonic and this program will not run for 36,558 years so the time will not overflow."
            )]
            if now - previous_log > LOG_PERIOD {
                #[allow(clippy::cast_sign_loss, reason = "RPM is always positive")]
                #[allow(
                    clippy::cast_possible_truncation,
                    reason = "Float to int casts are saturating"
                )]
                let current_rpm = motor_to_plate_revolutions(current_rpm) as u16;
                let state = RunAt::new(current_rpm, time_since_start_secs);
                self.to_terminal.send(TuiEvent::Runner(state)).await;
                previous_log = now;
            }

            // Sleep
            ticker.next().await;
        }
        // Disable PWM
        self.pwm_pin.set_timestamp(STOP_DUTY);
        // Report that there is no more state.
        self.to_terminal.send(TuiEvent::RunnerFinished).await;
    }
}

impl<FB, FF> ExecuteCommands for Runner<&'static mut SystemLoop<FB, FF>>
where
    FB: Feedback,
    FF: Feedforward,
{
    async fn execute(&mut self, run_at: RunAt) {
        let starting_time = Instant::now();
        let mut ticker = Ticker::every(LOOP_PERIOD);
        let mut previous_log = starting_time;
        // Reset system
        self.system.reset(0., false);
        // We can get the setpoint for the entire run.
        // Note that the RPM must be converted.
        let setpoint_rpm = plate_to_motor_revolutions(f32::from(run_at.rpm));
        self.system.set_next_r(setpoint_rpm);

        loop {
            // Check for stop requests.
            if self.should_stop() {
                break;
            }

            // Check if we finished.
            let time_since_start_secs = starting_time
                .elapsed()
                .as_secs()
                .try_into()
                .unwrap_or(u16::MAX);
            if time_since_start_secs >= run_at.time {
                break;
            }

            let Some(current_rpm) = ENCODER_STATE.with(EncoderState::calculate_rpm) else {
                error!(
                    "The buffer overfilled due to too many spurious interrupts. Please consider increasing the buffer size."
                );
                break;
            };

            // Correct our Kalman filter's state estimate with encoder data.
            self.system.correct(current_rpm);

            // Calculate the feedback output and update the Kalman filter.
            self.system.predict();

            // Get the duty cycle to send to the motor.
            // We add `STOP_DUTY` to re-center the duty cycle at the true 0 value.
            let duty_cycle = self.system.control_input() + f32::from(STOP_DUTY);

            self.pwm_pin.set_timestamp(*DutyCycle::from(duty_cycle));

            // Logging
            let now = Instant::now();
            #[allow(
                clippy::arithmetic_side_effects,
                reason = "Timer is monotonic and this program will not run for 36,558 years so the time will not overflow."
            )]
            if now - previous_log > LOG_PERIOD {
                #[allow(clippy::cast_sign_loss, reason = "RPM is always positive")]
                #[allow(
                    clippy::cast_possible_truncation,
                    reason = "Float to int casts are saturating"
                )]
                let current_rpm = motor_to_plate_revolutions(current_rpm) as u16;
                let state = RunAt::new(current_rpm, time_since_start_secs);
                self.to_terminal.send(TuiEvent::Runner(state)).await;
                previous_log = now;
            }

            // Sleep
            ticker.next().await;
        }
        // Disable PWM
        self.pwm_pin.set_timestamp(STOP_DUTY);
        // Report that there is no more state.
        self.to_terminal.send(TuiEvent::RunnerFinished).await;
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
