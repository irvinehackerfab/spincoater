//! This module contains utilities for motor control.

use libspincoater::{
    motor_control::feedforward::{CUBIC_A, CUBIC_B, CUBIC_C, CUBIC_D},
    pwm::STOP_DUTY,
};

pub mod pid;
pub mod state_space;

/// Uses a cubic equation between motor RPM and duty cycle to find the setpoint duty cycle.
#[must_use]
pub fn cubic_conversion(setpoint_rpm: f32) -> f32 {
    let setpoint_rpm_squared = setpoint_rpm * setpoint_rpm;
    let setpoint_rpm_cubed = setpoint_rpm_squared * setpoint_rpm;

    setpoint_rpm_cubed * CUBIC_D
        + setpoint_rpm_squared * CUBIC_C
        + setpoint_rpm * CUBIC_B
        + const { CUBIC_A + STOP_DUTY as f32 }
}
