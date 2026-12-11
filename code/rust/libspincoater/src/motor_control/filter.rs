//! This module contains filters for measurement data.

#[cfg(feature = "std")]
use crate::motor_control::{
    LinearSystem, covariance_matrix, dare, discretize_a_q, discretize_b, discretize_r,
};

/// A [Kalman filter](https://en.wikipedia.org/wiki/Kalman_filter).
///
/// Based on [WPILib](https://github.com/wpilibsuite/allwpilib/blob/677bf7875391ebc2a66b644867909ba9e4ec37f4/wpimath/src/main/native/include/wpi/math/estimator/KalmanFilter.hpp)
#[derive(Debug, Clone)]
pub struct KalmanFilter {
    /// The discrete system matrix.
    discrete_a: f32,
    /// The discrete input matrix.
    discrete_b: f32,
    /// The covariance matrix of the process noise.
    discrete_q: f32,
    /// The covariance matrix of the measurement noise.
    discrete_r: f32,
    /// The output matrix.
    c: f32,
    /// The feedthrough matrix.
    d: f32,
    /// The initial error covariance matrix to use at the start and after every reset.
    initial_p: f32,
    /// The error covariance matrix.
    p: f32,
    /// The state estimate vector.
    x_hat: f32,
}

impl KalmanFilter {
    #[cfg(feature = "std")]
    /// Creates a new Kalman filter using the provided system,
    /// state standard deviations and measurement standard deviations.
    ///
    /// This uses nalgebra operations that are only available on `std`.
    ///
    /// See [WPILib](https://docs.wpilib.org/en/latest/docs/software/advanced-controls/state-space/state-space-flywheel-walkthrough.html#kalman-filters-observing-flywheel-state)
    /// for tips on choosing standard deviations.
    #[must_use]
    pub fn from_system(
        system: &LinearSystem,
        state_std_devs: f32,
        measurement_std_devs: f32,
        delta_time: f32,
    ) -> Self {
        let continuous_q = covariance_matrix(state_std_devs);
        let continuous_r = covariance_matrix(measurement_std_devs);
        // Find discrete A and Q
        let (discrete_a, discrete_q) = discretize_a_q(system.a, continuous_q, delta_time);
        // Find discrete B
        let discrete_b = discretize_b(system.a, discrete_a, system.b);
        // Find discrete R
        let discrete_r = discretize_r(continuous_r, delta_time);
        // Find inital error covariance matrix
        let initial_p = dare(discrete_a, system.c, discrete_q, discrete_r);
        Self {
            discrete_a,
            discrete_b,
            discrete_q,
            discrete_r,
            c: system.c,
            d: system.d,
            initial_p,
            p: initial_p,
            x_hat: 0.,
        }
    }

    /// Creates a new Kalman filter using the values computed by a call to [`Self::from_system`].
    #[must_use]
    pub const fn from_precomputed(
        discrete_a: f32,
        discrete_b: f32,
        discrete_q: f32,
        discrete_r: f32,
        c: f32,
        d: f32,
        initial_p: f32,
    ) -> Self {
        Self {
            discrete_a,
            discrete_b,
            discrete_q,
            discrete_r,
            c,
            d,
            initial_p,
            p: initial_p,
            x_hat: 0.,
        }
    }

    /// Returns the state estimate `x-hat`.
    #[must_use]
    pub const fn state_estimate(&self) -> f32 {
        self.x_hat
    }

    /// Resets the observer.
    ///
    /// The state estimate is set to `initial_state`.
    ///
    /// The error covariance matrix is set to 0 if `zero_error` is true.
    /// Only use this when you are 100% confident that your current state estimate
    /// has 0 measurement noise.
    /// Otherwise, the matrix is set to its initial value.
    pub const fn reset(&mut self, initial_state: f32, zero_error: bool) {
        self.x_hat = initial_state;
        if zero_error {
            self.p = 0.;
        } else {
            self.p = self.initial_p;
        }
    }

    /// Corrects the state estimate `x-hat` using the control input `u` and measurement `y`.
    ///
    /// The same control input should be passed to [`Self::predict`].
    pub const fn correct(&mut self, control_input: f32, measurement: f32) {
        // Sₖ₊₁ = CPₖ₊₁⁻Cᵀ + Rₖ₊₁
        let s = self.c * self.p * self.c + self.discrete_r;
        // Kₖ₊₁ = Pₖ₊₁⁻CᵀSₖ₊₁⁻¹
        // K = PCᵀ / S
        // K = (Sᵀ \ CPᵀ)ᵀ
        // K = (S \ CP)ᵀ because S and P are symmetric
        //
        // https://github.com/wpilibsuite/allwpilib/blob/e60b159c95f68f7f5514ab6882b79571ffa11b8e/wpimath/docs/LinalgIdentities.md
        let k = self.p * self.c * s.recip();
        // x̂ₖ₊₁⁺ = x̂ₖ₊₁⁻ + Kₖ₊₁(y − (Cx̂ₖ₊₁⁻ + Duₖ₊₁))
        self.x_hat += k * (measurement - (self.c * self.x_hat + self.d * control_input));
        // Pₖ₊₁⁺ = (I − Kₖ₊₁C)Pₖ₊₁⁻(I − Kₖ₊₁C)ᵀ + Kₖ₊₁Rₖ₊₁Kₖ₊₁ᵀ
        // If you ever decide to add matrix support, use the commented Joseph form for numerical stability.
        self.p = (1. - k * self.c) * self.p;
    }

    /// Project the model into the future with a new control input `u`.
    pub const fn predict(&mut self, control_input: f32) {
        self.x_hat = calculate_x(self.discrete_a, self.x_hat, self.discrete_b, control_input);
        // Pₖ₊₁⁻ = APₖ⁻Aᵀ + Q
        self.p = self.discrete_a * self.p * self.discrete_a + self.discrete_q;
    }
}

/// Estimates the state `x-hat` given:
/// - the discrete system matrix `A`
/// - the discrete input matrix `B`
/// - the old state `x`
/// - the control input `u`
///
/// This is used by state observers directly to run updates based on state estimate.
///
/// Based on [WPILib](https://github.com/wpilibsuite/allwpilib/blob/677bf7875391ebc2a66b644867909ba9e4ec37f4/wpimath/src/main/native/include/wpi/math/system/LinearSystem.hpp#L164)
#[must_use]
const fn calculate_x(discrete_a: f32, state: f32, discrete_b: f32, control_input: f32) -> f32 {
    discrete_a * state + discrete_b * control_input
}
