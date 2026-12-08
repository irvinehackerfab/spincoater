//! This module contains utilities for state-space control.

use libspincoater::motor_control::{
    PRECOMPUTED_LINEAR_SYSTEM_LOOP, PRECOMPUTED_SYSTEM_LOOP, SystemLoop,
    feedback::{LinearQuadraticRegulator, PiController},
    feedforward::{CubicFeedforward, LinearPlantInversionFeedforward},
};
use static_cell::ConstStaticCell;

/// A conventional linear [`SystemLoop`].
pub static LINEAR_SYSTEM_LOOP: ConstStaticCell<
    SystemLoop<LinearQuadraticRegulator, LinearPlantInversionFeedforward>,
> = ConstStaticCell::new(PRECOMPUTED_LINEAR_SYSTEM_LOOP);

/// A custom [`SystemLoop`].
pub static SYSTEM_LOOP: ConstStaticCell<SystemLoop<PiController, CubicFeedforward>> =
    ConstStaticCell::new(PRECOMPUTED_SYSTEM_LOOP);
