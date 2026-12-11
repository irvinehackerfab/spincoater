//! This module contains feedforward controllers.

#[cfg(feature = "std")]
use crate::motor_control::{LinearSystem, discretize_a_b};

use crate::pwm::STOP_DUTY;

// Values obtained by putting a system identification quasistatic log into
// https://livephysics.com/labs/scientific-data-graphing-lab/
/// The coefficient of the x^3 term in the motor RPM vs duty cycle cubic equation.
pub const CUBIC_D: f32 = 5.829e-11;

/// The coefficient of the x^2 term in the motor RPM vs duty cycle cubic equation.
pub const CUBIC_C: f32 = -9.048e-7;

/// The coefficient of the x term in the motor RPM vs duty cycle cubic equation.
pub const CUBIC_B: f32 = 0.0179;

/// The intercept in the motor RPM vs duty cycle cubic equation.
/// centered around 0.
pub const CUBIC_A: f32 = 4983.75 - STOP_DUTY as f32;

/// The interface for feedforward controllers.
pub trait Feedforward {
    /// Resets the controller with the initial state `x`.
    fn reset(&mut self, initial_state: f32);

    /// Returns the previously calculated control input `u_ff`.
    #[must_use]
    fn control_input_feedforward(&self) -> f32;

    /// Calculates the feedforward with the desired future reference `r_k+1`.
    #[must_use]
    fn calculate(&mut self, next_reference: f32) -> f32;
}

/// Plant inversion model-based feedforward
///
/// Based on [WPILib](https://github.com/wpilibsuite/allwpilib/blob/324fefd68a0af3dde6b4a3ffdc5de0be00168c06/wpimath/src/main/native/include/wpi/math/controller/LinearPlantInversionFeedforward.hpp)
#[derive(Debug, Clone)]
pub struct LinearPlantInversionFeedforward {
    /// The discrete system matrix.
    discrete_a: f32,
    /// The discrete input matrix.
    discrete_b: f32,
    /// The minimum input required for motion `kS`.
    min_input: f32,
    /// The current reference.
    reference: f32,
    /// The computed feedforward control input `u_ff`.
    control_input_feedforward: f32,
}

impl LinearPlantInversionFeedforward {
    #[cfg(feature = "std")]
    /// Constructs feedforward using the provided system and minimum input `kS`.
    ///
    /// This uses nalgebra operations that are only available on `std`.
    #[must_use]
    pub fn from_system(system: &LinearSystem, min_input: f32, delta_time: f32) -> Self {
        let (discrete_a, discrete_b) = discretize_a_b(system.a, system.b, delta_time);
        Self {
            discrete_a,
            discrete_b,
            min_input,
            reference: 0.,
            control_input_feedforward: 0.,
        }
    }

    /// Creates feedforward using the values computed by a call to [`Self::from_system`]
    /// and the minimum input `kS`.
    #[must_use]
    pub const fn from_precomputed(discrete_a: f32, discrete_b: f32, min_input: f32) -> Self {
        Self {
            discrete_a,
            discrete_b,
            min_input,
            reference: 0.,
            control_input_feedforward: 0.,
        }
    }
}

impl Feedforward for LinearPlantInversionFeedforward {
    fn reset(&mut self, initial_state: f32) {
        self.reference = initial_state;
        self.control_input_feedforward = 0.;
    }

    fn control_input_feedforward(&self) -> f32 {
        self.control_input_feedforward
    }

    fn calculate(&mut self, next_reference: f32) -> f32 {
        // rₖ₊₁ = Arₖ + Buₖ
        // Buₖ = rₖ₊₁ − Arₖ
        // uₖ = B⁺(rₖ₊₁ − Arₖ)
        self.control_input_feedforward =
            self.discrete_b.recip() * (next_reference - self.discrete_a * self.reference);
        self.reference = next_reference;
        // If the reference is far enough away from zero,
        // it is interpreted as a request for motion
        // and mininimum input is applied.
        if next_reference <= -f32::MIN_POSITIVE {
            self.control_input_feedforward = self.control_input_feedforward.min(-self.min_input);
        } else if next_reference >= f32::MIN_POSITIVE {
            self.control_input_feedforward = self.control_input_feedforward.max(self.min_input);
        }
        self.control_input_feedforward
    }
}

/// A cubic equation feedforward controller.
#[derive(Debug, Clone)]
pub struct CubicFeedforward {
    /// The coefficient of the x^3 term in the motor RPM vs duty cycle cubic equation.
    cubic_d: f32,
    /// The coefficient of the x^2 term in the motor RPM vs duty cycle cubic equation.
    cubic_c: f32,
    /// The coefficient of the x term in the motor RPM vs duty cycle cubic equation.
    cubic_b: f32,
    /// The intercept in the motor RPM vs duty cycle cubic equation.
    cubic_a: f32,
    /// The computed feedforward control input `u_ff`.
    control_input_feedforward: f32,
}

impl CubicFeedforward {
    /// Creates a feedforward controller using the given coefficients
    /// to the motor RPM vs duty cycle cubic equation.
    #[must_use]
    pub const fn new(cubic_d: f32, cubic_c: f32, cubic_b: f32, cubic_a: f32) -> Self {
        Self {
            cubic_d,
            cubic_c,
            cubic_b,
            cubic_a,
            control_input_feedforward: 0.,
        }
    }
}

impl Feedforward for CubicFeedforward {
    fn reset(&mut self, _initial_state: f32) {
        self.control_input_feedforward = 0.;
    }

    fn control_input_feedforward(&self) -> f32 {
        self.control_input_feedforward
    }

    fn calculate(&mut self, next_reference: f32) -> f32 {
        let reference_squared = next_reference * next_reference;
        let reference_cubed = reference_squared * next_reference;
        self.control_input_feedforward = reference_cubed * self.cubic_d
            + reference_squared * self.cubic_c
            + next_reference * self.cubic_b
            + self.cubic_a;
        self.control_input_feedforward
    }
}
