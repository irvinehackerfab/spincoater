//! This module contains additional functionality for tracking the MCU's state.

use std::time::Duration;

use libspincoater::{
    MOTOR_REVOLUTIONS, MOTOR_TO_PLATE_CONVERSION, PLATE_REVOLUTIONS,
    icd::motion_profile::{self, Setpoint},
    pwm::{DutyCycle, MAX_POWER_DUTY, PERIOD, STOP_DUTY},
};
use ratatui::prelude::{Frame, Rect};
use ratatui::text::{Line, Text};
use ratatui::widgets::{Block, Paragraph};
use serde::{Deserialize, Serialize};

/// A single target plate RPM value with the corresponding time taken to reach that RPM.
///
/// These setpoints are combined to create a motion profile.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MotionProfileSetpoint {
    /// The target plate RPM.
    pub rpm: f32,
    /// The time (in micros) since the start of the motion profile.
    // I would like to use `embassy_time::duration::Duration`,
    // but it doesn't impl Serialize.
    #[serde(rename = "time (micros)")]
    pub time: u32,
}

impl From<MotionProfileSetpoint> for Setpoint {
    fn from(value: MotionProfileSetpoint) -> Self {
        #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
        const {
            // Proves that truncation will not occur when casting.
            assert!(f32::MAX as u16 == u16::MAX);
            assert!((f32::MAX - 1.) as u16 == u16::MAX);
            // Proves that float to int casts are saturating.
            assert!(-1. as u16 == 0);
            assert!(-2. as u16 == 0);
        }

        #[allow(
            clippy::cast_sign_loss,
            clippy::cast_possible_truncation,
            reason = "See proofs above"
        )]
        // We don't use algebraic operators here.
        // Non-determinism in the setpoint RPM would show up blatantly in the logs
        // and cause the user to think the spincoater is broken.
        let rpm = (value.rpm * const { MOTOR_REVOLUTIONS as f32 / PLATE_REVOLUTIONS as f32 })
            .round_ties_even() as u16;
        Self {
            rpm,
            time: value.time,
        }
    }
}

/// A wrapper around [`motion_profile::State`] with the plate RPM added.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MotionProfileState {
    /// The setpoint motor RPM.
    pub setpoint_rpm: f64,
    /// The setpoint plate RPM.
    pub setpoint_plate_rpm: f64,
    /// The measured motor RPM.
    pub current_rpm: f64,
    /// The measured plate RPM.
    pub current_plate_rpm: f64,
    /// The state estimate motor RPM.
    pub estimate_rpm: f64,
    /// The state estimate plate RPM.
    pub estimate_plate_rpm: f64,
    /// Current motor RPM - setpoint motor RPM.
    pub rpm_error: f64,
    /// Current plate RPM - setpoint plate RPM.
    pub plate_rpm_error: f64,
    /// Current motor RPM - estimate motor RPM.
    pub simulation_error: f64,
    /// Current plate RPM - estimate plate RPM.
    pub plate_simulation_error: f64,
    /// The motor angular acceleration in RPM per minute.
    pub current_angular_accel: f64,
    /// The plate angular acceleration in RPM per minute.
    pub plate_angular_accel: f64,
    /// The current duty cycle being set to try and reach the setpoint.
    pub duty_cycle: DutyCycle,
    /// The duty cycle's operational range from 0.0..=1.0.
    pub duty_cycle_norm: f64,
    /// The time (in micros) since the motion profile started.
    // I would like to use `embassy_time::duration::Duration`,
    // but it doesn't impl Serialize.
    #[serde(rename = "time (micros)")]
    pub time: u32,
}

impl MotionProfileState {
    /// Renders the motion profile state.
    pub fn render(&self, block: Block<'_>, area: Rect, frame: &mut Frame) {
        let paragraph = Paragraph::new(Text::from_iter([
            Line::raw(format!(
                "Time (s): {}",
                Duration::from_micros(u64::from(self.time)).as_secs_f64()
            )),
            Line::raw(format!("Setpoint RPM: {}", self.setpoint_rpm)),
            Line::raw(format!("Setpoint plate RPM: {}", self.setpoint_plate_rpm)),
            Line::raw(format!("Current RPM: {}", self.current_rpm)),
            Line::raw(format!("Current plate RPM: {}", self.current_plate_rpm)),
            Line::raw(format!("RPM error: {}", self.rpm_error)),
            Line::raw(format!("Plate RPM error: {}", self.plate_rpm_error)),
            Line::raw(format!("Duty Cycle (0..{PERIOD}): {}", self.duty_cycle)),
            Line::raw(format!("Duty Cycle (0.0..1.0): {}", self.duty_cycle_norm)),
        ]))
        .block(block);
        frame.render_widget(paragraph, area);
    }
}

impl From<motion_profile::State> for MotionProfileState {
    fn from(state: motion_profile::State) -> Self {
        Self {
            setpoint_rpm: f64::from(state.setpoint_rpm),
            setpoint_plate_rpm: f64::from(state.setpoint_rpm) * MOTOR_TO_PLATE_CONVERSION,
            current_rpm: f64::from(state.current_rpm),
            current_plate_rpm: f64::from(state.current_rpm) * MOTOR_TO_PLATE_CONVERSION,
            estimate_rpm: f64::from(state.estimated_rpm),
            estimate_plate_rpm: f64::from(state.estimated_rpm) * MOTOR_TO_PLATE_CONVERSION,
            rpm_error: f64::from(state.rpm_error),
            plate_rpm_error: f64::from(state.rpm_error) * MOTOR_TO_PLATE_CONVERSION,
            simulation_error: f64::from(state.current_rpm) - f64::from(state.estimated_rpm),
            plate_simulation_error: (f64::from(state.current_rpm) - f64::from(state.estimated_rpm))
                * MOTOR_TO_PLATE_CONVERSION,
            current_angular_accel: f64::from(state.angular_accel),
            plate_angular_accel: f64::from(state.angular_accel) * MOTOR_TO_PLATE_CONVERSION,
            duty_cycle: DutyCycle::from(state.duty_cycle),
            duty_cycle_norm: (f64::from(state.duty_cycle) - f64::from(STOP_DUTY))
                / f64::from(MAX_POWER_DUTY - STOP_DUTY),
            time: state.time,
        }
    }
}
