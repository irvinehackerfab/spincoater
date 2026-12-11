//! This cross-platform crate describes the message types sent between the host PC and microcontrollers.
#![cfg_attr(not(feature = "std"), no_std)]

#[cfg(feature = "std")]
pub mod host;

pub mod icd;
pub mod motor_control;
pub mod pwm;

/// The number of motor revolutions per [`PLATE_REVOLUTIONS`] plate revolutions.
pub const MOTOR_REVOLUTIONS: u16 = 72;

/// The number of plate revolutions per [`MOTOR_REVOLUTIONS`] motor revolutions.
pub const PLATE_REVOLUTIONS: u16 = 30;

/// The period as a [`usize`].
pub const LOOP_PERIOD_MILLIS_USIZE: usize = 20;

/// The period as a [`u64`].
pub const LOOP_PERIOD_MILLIS_U64: u64 = LOOP_PERIOD_MILLIS_USIZE as u64;

/// The conversion factor from motor revolutions to plate revolutions.
pub const MOTOR_TO_PLATE_CONVERSION: f64 = PLATE_REVOLUTIONS as f64 / MOTOR_REVOLUTIONS as f64;

/// The conversion factor from motor revolutions to plate revolutions as an [`f32`].
#[allow(clippy::cast_possible_truncation)]
pub const MOTOR_TO_PLATE_CONVERSION_F32: f32 = MOTOR_TO_PLATE_CONVERSION as f32;

/// The conversion factor from plate revolutions to motor revolutions.
pub const PLATE_TO_MOTOR_CONVERSION: f64 = MOTOR_REVOLUTIONS as f64 / PLATE_REVOLUTIONS as f64;

/// The conversion factor from plate revolutions to motor revolutions as an [`f32`].
#[allow(clippy::cast_possible_truncation)]
pub const PLATE_TO_MOTOR_CONVERSION_F32: f32 = PLATE_TO_MOTOR_CONVERSION as f32;
