//! This module contains the runners we use to control the spincoater's motor.

pub mod pc;
pub mod touchscreen;

use crate::gpio::pwm::FREQUENCY;
use embassy_time::Duration;
use heapless::Vec;
use libspincoater::{
    LOOP_PERIOD_MILLIS_U64,
    icd::motion_profile::{MAX_SETPOINTS, Setpoint},
};
use static_cell::ConstStaticCell;

/// The period that the main control loop runs at.
pub const LOOP_PERIOD: Duration = Duration::from_millis(LOOP_PERIOD_MILLIS_U64);

/// There is no point in making the runner update at a greater frequency than the motor controller.
const _: () = assert!(LOOP_PERIOD.as_micros() >= FREQUENCY.as_duration().as_micros());

/// The maximum setpoint plate RPM allowed by the runners.
pub const MAX_RPM: u16 = 9_000;

pub const SETPOINT_LIST_LENGTH: usize = MAX_SETPOINTS + 1;

/// The static cell for storing a motion profile.
pub static SETPOINTS: ConstStaticCell<Vec<Setpoint, SETPOINT_LIST_LENGTH>> =
    ConstStaticCell::new(Vec::from_array([Setpoint { rpm: 0, time: 0 }]));
