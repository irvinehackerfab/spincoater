//! This module contains utilities for [state-space control](https://en.wikipedia.org/wiki/State-space_representation).

use libspincoater::state_space::{
    DISCRETE_A, DISCRETE_B, DISCRETE_Q, DISCRETE_R, GAIN, INITIAL_P, KalmanFilter,
    LinearQuadraticRegulator, LinearSystem, LinearSystemInversionFeedforward, LinearSystemLoop,
    MAX_ALLOWED_INPUT, MIN_REQUIRED_INPUT,
};
use static_cell::ConstStaticCell;

/// The linear system loop.
pub static LINEAR_SYSTEM_LOOP: ConstStaticCell<LinearSystemLoop> =
    ConstStaticCell::new(LinearSystemLoop::from_parts(
        KalmanFilter::from_precomputed(
            DISCRETE_A,
            DISCRETE_B,
            DISCRETE_Q,
            DISCRETE_R,
            LinearSystem::C,
            LinearSystem::D,
            INITIAL_P,
        ),
        LinearQuadraticRegulator::from_precomputed(GAIN),
        LinearSystemInversionFeedforward::from_precomputed(
            DISCRETE_A,
            DISCRETE_B,
            MIN_REQUIRED_INPUT,
        ),
        MAX_ALLOWED_INPUT,
    ));
