//! This module contains all encoder functionality.

pub mod manual;
pub mod potentiometer;

use libspincoater::{MOTOR_TO_PLATE_CONVERSION_F32, PLATE_TO_MOTOR_CONVERSION_F32};

/// Converts from plate revolutions to motor revolutions.
#[must_use]
pub const fn plate_to_motor_revolutions(rpm: f32) -> f32 {
    rpm * PLATE_TO_MOTOR_CONVERSION_F32
}

/// Converts from motor revolutions to plate revolutions.
#[must_use]
pub const fn motor_to_plate_revolutions(rpm: f32) -> f32 {
    rpm * MOTOR_TO_PLATE_CONVERSION_F32
}
