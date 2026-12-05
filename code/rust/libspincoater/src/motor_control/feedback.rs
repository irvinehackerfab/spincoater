//! This module contains feedback controllers.

#[cfg(feature = "std")]
use crate::motor_control::{LinearSystem, cost_matrix, dare, discretize_a_b};

/// The PI controller proportional gain.
///
/// Units: duty cycle per motor RPM error.
pub const K_P: f32 = 0.1;

/// The PI controller integral gain.
///
/// Units: duty cycle per motor RPM error seconds.
pub const K_I: f32 = 0.03;

/// The PI controller integral output limit.
///
/// Units: duty cycle.
pub const I_LIMIT: f32 = 20.;

/// The interface for feedback controllers.
pub trait Feedback {
    /// Resets the controller.
    fn reset(&mut self);

    /// Returns the control input `u`.
    #[must_use]
    fn control_input(&self) -> f32;

    /// Returns the next output of the controller using the current state `x`
    /// and the next reference `r`.
    #[must_use]
    fn calculate(&mut self, state: f32, next_reference: f32) -> f32;
}

/// A proportional controller that uses a model of a system to decide the gain.
///
/// Based on [WPILib](https://github.com/wpilibsuite/allwpilib/blob/324fefd68a0af3dde6b4a3ffdc5de0be00168c06/wpimath/src/main/native/include/wpi/math/controller/LinearQuadraticRegulator.hpp)
#[derive(Debug, Clone)]
pub struct LinearQuadraticRegulator {
    /// The computed controller input `u`,
    /// AKA the output of the controller.
    control_input: f32,
    /// The controller proportional gain `K`.
    gain: f32,
}

impl LinearQuadraticRegulator {
    #[cfg(feature = "std")]
    /// Creates a linear quadratic regulator using:
    ///
    /// - the provided system
    /// - the maximum desired error tolerance.
    ///   Units: same as your state.
    ///   Note: This must be centered around 0.
    /// - the maximum desired control effort.
    ///   Units: same as your input
    ///   Note: This must be centered around 0.
    /// - delta time / discretization timestep
    ///   Units: same time unit your `k_A` / `B` uses.
    ///   For example, if you calculated angular acceleration by dividing your angular velocity
    ///   by the number of minutes, your timestep should be in minutes.
    /// - (optional) measurement delay.
    ///   Units: same time unit as delta time.
    ///
    /// This uses nalgebra operations that are only available on `std`.
    ///
    /// See [WPILib](https://docs.wpilib.org/en/latest/docs/software/advanced-controls/state-space/state-space-intro.html#lqr-example-application)
    /// for tips on tuning your error tolerance and control effort.
    #[must_use]
    pub fn from_system(
        system: &LinearSystem,
        max_error: f32,
        max_input: f32,
        delta_time: f32,
        measurement_delay: Option<f32>,
    ) -> Self {
        let q = cost_matrix(max_error);
        let r = cost_matrix(max_input);
        let (discrete_a, discrete_b) = discretize_a_b(system.a, system.b, delta_time);
        let s = dare(discrete_a, discrete_b, q, r);
        // K = (BᵀSB + R)⁻¹BᵀSA
        let mut k = (discrete_b * s * discrete_b + r).recip() * discrete_b * s * discrete_a;
        if let Some(measurement_delay) = measurement_delay {
            // Perform latency compensation
            // https://github.com/wpilibsuite/allwpilib/blob/e74d9b95412d0ac377b354c42c039c88cad5748d/wpimath/src/main/native/include/wpi/math/controller/LinearQuadraticRegulator.hpp#L320
            k *= (discrete_a - discrete_b * k).powf(measurement_delay / delta_time);
        }
        Self {
            control_input: 0.,
            gain: k,
        }
    }

    /// Creates a linear quadratic regulator using the gain computed by a call to [`Self::from_system`].
    #[must_use]
    pub const fn from_precomputed(gain: f32) -> Self {
        Self {
            control_input: 0.,
            gain,
        }
    }
}

impl Feedback for LinearQuadraticRegulator {
    fn reset(&mut self) {
        self.control_input = 0.;
    }

    fn control_input(&self) -> f32 {
        self.control_input
    }

    fn calculate(&mut self, state: f32, next_reference: f32) -> f32 {
        let error = next_reference - state;
        self.control_input = self.gain * error;
        self.control_input
    }
}

/// A PI controller.
#[derive(Debug, Clone)]
pub struct PiController {
    /// The proportional gain.
    k_p: f32,
    /// The integral gain times the delta time.
    k_i_times_d_t: f32,
    /// The integral limit, used to prevent integral windup.
    i_limit: f32,
    /// The accumulated I output.
    ///
    /// Units: duty cycle.
    i_sum: f32,
    /// The computed controller input `u`,
    /// AKA the output of the controller.
    control_input: f32,
}

impl PiController {
    /// Creates a PI controller using:
    ///
    /// - the proportional gain.
    ///   Units: input `u` units per state `x` units error.
    /// - the integral gain.
    ///   Units: input `u` units per (state `x` units error * `delta_time` units)
    /// - the integral limit.
    ///   Units: input `u` units.
    /// - delta time / discretization timestep.
    ///   Units: any time units you want.
    #[must_use]
    pub const fn new(k_p: f32, k_i: f32, i_limit: f32, delta_time: f32) -> Self {
        Self {
            k_p,
            k_i_times_d_t: k_i * delta_time,
            i_limit,
            i_sum: 0.,
            control_input: 0.,
        }
    }
}

impl Feedback for PiController {
    fn reset(&mut self) {
        self.control_input = 0.;
        self.i_sum = 0.;
    }

    fn control_input(&self) -> f32 {
        self.control_input
    }

    fn calculate(&mut self, state: f32, next_reference: f32) -> f32 {
        let error = next_reference - state;
        // P = K_P * error
        let p_term = self.k_p * error;
        // I = total error + error * period * K_I
        // I is clamped to mitigate integral windup.
        // https://docs.wpilib.org/en/stable/docs/software/advanced-controls/introduction/common-control-issues.html#integral-term-windup
        self.i_sum = (self.i_sum + (error * self.k_i_times_d_t)).clamp(-self.i_limit, self.i_limit);
        self.control_input = p_term + self.i_sum;
        self.control_input
    }
}
