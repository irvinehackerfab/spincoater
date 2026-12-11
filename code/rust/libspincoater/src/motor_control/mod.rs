//! This crate contains utilities for modelling and controlling the system you are running.
//! See [state-space representation](https://en.wikipedia.org/wiki/State-space_representation) for more info.
//!
//! All types operate on [`f32`] because the ESP32 only has hardware [`f32`] support.
//!
//! Types are based on `WPILib` source which is based on [Controls Engineering in FRC](https://file.tavsys.net/control/controls-engineering-in-frc.pdf).
//!
//! Right now, these utilities only work with a single state and input in the model.
//! However, they can be adapted to work with multiple by using the sources and equations in the comments.
//! If you decide to do so, use the row and column quantities provided by table 7.4 of [Controls Engineering in FRC](https://file.tavsys.net/control/controls-engineering-in-frc.pdf).
//!
//! These utilities also expect a constant timestep right now,
//! which allows us to discretize all matrices once during startup and use them for the entire program.
//! Discretization without [approximation](https://en.wikipedia.org/wiki/Discretization#Approximations)
//! requires `std`.
//!
//! Do not use [algebraic float operators](https://doc.rust-lang.org/core/primitive.f32.html#algebraic-operators) in this module
//! because we expect determinism when modelling a system.

pub mod feedback;
pub mod feedforward;
pub mod filter;

#[cfg(feature = "std")]
use nalgebra::Matrix2;

use crate::LOOP_PERIOD_MILLIS_U64;
use crate::motor_control::feedback::{
    Feedback, I_LIMIT, K_I, K_P, LinearQuadraticRegulator, PiController,
};
use crate::motor_control::feedforward::{
    CUBIC_A, CUBIC_B, CUBIC_C, CUBIC_D, CubicFeedforward, Feedforward,
    LinearPlantInversionFeedforward,
};
use crate::motor_control::filter::KalmanFilter;
use crate::pwm::{HALF_POWER_DUTY, STOP_DUTY};

/// The precomputed [`SystemLoop`] using conventional feedforward and feedback.
pub const PRECOMPUTED_LINEAR_SYSTEM_LOOP: SystemLoop<
    LinearQuadraticRegulator,
    LinearPlantInversionFeedforward,
> = SystemLoop::from_parts(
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
    LinearPlantInversionFeedforward::from_precomputed(DISCRETE_A, DISCRETE_B, MIN_REQUIRED_INPUT),
    MAX_ALLOWED_INPUT,
);

/// The precomputed [`SystemLoop`] using custom feedforward and feedback.
pub const PRECOMPUTED_SYSTEM_LOOP: SystemLoop<PiController, CubicFeedforward> =
    SystemLoop::from_parts(
        KalmanFilter::from_precomputed(
            DISCRETE_A,
            DISCRETE_B,
            DISCRETE_Q,
            DISCRETE_R,
            LinearSystem::C,
            LinearSystem::D,
            INITIAL_P,
        ),
        PiController::new(K_P, K_I, I_LIMIT, LOOP_PERIOD_SECS),
        CubicFeedforward::new(CUBIC_D, CUBIC_C, CUBIC_B, CUBIC_A),
        MAX_ALLOWED_INPUT,
    );

/// The period in seconds as an [`f32`].
#[allow(clippy::cast_precision_loss)]
pub const LOOP_PERIOD_SECS: f32 = LOOP_PERIOD_MILLIS_U64 as f32 / 1000.;

/// The period in minutes as an [`f32`].
#[allow(clippy::cast_precision_loss)]
pub const LOOP_PERIOD_MINUTES: f32 = LOOP_PERIOD_MILLIS_U64 as f32 / (1e3 * 60.);

/// The measurement delay in minutes as an [`f32`].
pub const MEASUREMENT_DELAY_MINUTES: f32 = LOOP_PERIOD_MINUTES / 2.0;

// Values found from system identification
/// The most recent `a` / `beta_1` obtained from `system_identification`.
pub const SYSTEM_COEFFICIENT: f32 = -34.962_467;

/// The most recent `b` / `beta_2` obtained from `system_identification`.
pub const INPUT_COEFFICIENT: f32 = 2_093.606_2;

/// Our minimum required input, centered around 0.
///
/// This is the minimum value required to overcome static friction.
pub const MIN_REQUIRED_INPUT: f32 = 274.;

/// The standard deviations for measurements.
pub const MEASUREMENT_STD_DEVS: f32 = 184.440_84;

// Values taken from the linear system loop constructed in `simulator`
/// The precomputed discrete `A`
pub const DISCRETE_A: f32 = 0.988_413_5;

/// The precomputed discrete `B`.
pub const DISCRETE_B: f32 = 0.693_816_6;

/// The precomputed discrete `Q`.
pub const DISCRETE_Q: f32 = 112_083.42;

/// The precomputed discrete `R`.
pub const DISCRETE_R: f32 = 102_055_280.0;

/// The precomputed initial `P`.
pub const INITIAL_P: f32 = 2_443_031.3;

/// The precomputed gain `K`.
pub const GAIN: f32 = 0.454_742_4;

// Values tuned by hand
/// The standard deviations for the model.
///
/// This decides how much less the state estimate is trusted compared to measurements.
///
/// See [WPILib](https://docs.wpilib.org/en/latest/docs/software/advanced-controls/state-space/state-space-flywheel-walkthrough.html#kalman-filters-observing-flywheel-state)
/// for recommendations on this value.
pub const STATE_STD_DEVS: f32 = MEASUREMENT_STD_DEVS * 100.;

/// Our maximum desired error tolerance.
///
/// Units: motor revolutions per minute
pub const MAX_ERROR_TOLERANCE: f32 = 240.;

/// Our maximum desired input, centered around 0.
pub const MAX_DESIRED_INPUT: f32 = MAX_ALLOWED_INPUT;

/// Our maximum allowed input, centered around 0.
///
/// This is limited to half of max power
/// to avoid tripping overcurrent protection on the power supply.
pub const MAX_ALLOWED_INPUT: f32 = (HALF_POWER_DUTY - STOP_DUTY) as f32;

/// A model of a motor's dynamics.
///
/// Inspired by [WPILib](https://github.com/wpilibsuite/allwpilib/blob/677bf7875391ebc2a66b644867909ba9e4ec37f4/wpimath/src/main/native/include/wpi/math/system/LinearSystem.hpp)
#[derive(Debug, Clone)]
pub struct LinearSystem {
    #[cfg(feature = "std")]
    /// The system matrix.
    a: f32,
    #[cfg(feature = "std")]
    /// The input matrix.
    b: f32,
    #[cfg(feature = "std")]
    /// The output matrix.
    c: f32,
    #[cfg(feature = "std")]
    /// The feedthrough matrix.
    d: f32,
}

impl LinearSystem {
    /// The standard output matrix.
    pub const C: f32 = 1.;

    /// The standard feedthrough matrix.
    pub const D: f32 = 0.;

    #[cfg(feature = "std")]
    /// Creates a linear system from the results of [Ordinary Least Squares](https://en.wikipedia.org/wiki/Ordinary_least_squares).
    #[must_use]
    pub const fn from_ols(a: f32, b: f32) -> Self {
        Self { a, b, c: 1., d: 0. }
    }

    #[cfg(feature = "std")]
    /// Creates a linear system from a motor's feedforward gains.
    #[must_use]
    pub const fn from_feedforward(k_v: f32, k_a: f32) -> Self {
        Self {
            a: -k_v / k_a,
            b: k_a.recip(),
            c: 1.,
            d: 0.,
        }
    }

    // TODO: Allow modelling with physical constants
    // https://docs.wpilib.org/en/latest/docs/software/advanced-controls/state-space/state-space-flywheel-walkthrough.html#modeling-using-flywheel-moment-of-inertia-and-gearing
    // https://github.com/wpilibsuite/allwpilib/blob/main/wpimath/src/main/native/include/wpi/math/system/Models.hpp#L59
}

#[cfg(feature = "std")]
/// Based on [WPILib](https://github.com/wpilibsuite/allwpilib/blob/677bf7875391ebc2a66b644867909ba9e4ec37f4/wpimath/src/main/native/cpp/util/StateSpaceUtil.cpp#L30)
#[must_use]
pub const fn covariance_matrix(std_devs: f32) -> f32 {
    std_devs * std_devs
}

#[cfg(feature = "std")]
/// Based on [WPILib](https://github.com/wpilibsuite/allwpilib/blob/677bf7875391ebc2a66b644867909ba9e4ec37f4/wpimath/src/main/native/cpp/util/StateSpaceUtil.cpp#L16)
#[must_use]
pub const fn cost_matrix(cost: f32) -> f32 {
    if cost.is_infinite() {
        0.
    } else {
        (cost * cost).recip()
    }
}

#[cfg(feature = "std")]
/// Discretizes the given continuous B matrix.
///
/// Returns the discrete B.
///
/// Based on formula 7.5 of [Controls Engineering in FRC](https://file.tavsys.net/control/controls-engineering-in-frc.pdf).
#[must_use]
pub const fn discretize_b(continuous_a: f32, discrete_a: f32, continuous_b: f32) -> f32 {
    // B_d = A_c^-1 * (A_d - I) * B_c
    continuous_a.recip() * (discrete_a - 1.) * continuous_b
}

#[cfg(feature = "std")]
/// Discretizes the given continuous A and Q matrices.
///
/// Returns discrete A and Q matrices.
///
/// This uses nalgebra operations that are only available on `std`.
///
/// Based on [WPILib](https://github.com/wpilibsuite/allwpilib/blob/d1adcca0d925eaca3fcaac6c41bcc8d8c5d25b4b/wpimath/src/main/native/include/wpi/math/system/Discretization.hpp#L71)
#[must_use]
pub fn discretize_a_q(continuous_a: f32, continuous_q: f32, delta_time: f32) -> (f32, f32) {
    // M = [−A  Q ]
    //     [ 0  Aᵀ]
    let m = Matrix2::new(-continuous_a, 0., continuous_q, continuous_a);
    // ϕ = eᴹᵀ = [−A_d  A_d⁻¹Q_d]
    //           [ 0      A_dᵀ  ]
    let phi = (m * delta_time).exp();
    // ϕ₁₂ = A_d⁻¹Q_d
    let phi_1_2 = phi[(1, 0)];
    // ϕ₂₂ = A_dᵀ
    let phi_2_2 = phi[(1, 1)];
    let discrete_a = phi_2_2;
    let discrete_q = discrete_a * phi_1_2;
    (discrete_a, discrete_q)
}

#[cfg(feature = "std")]
/// Discretizes the given continuous A and B matrices.
///
/// Returns discrete A and B matrices.
///
/// This uses nalgebra operations that are only available on `std`.
///
/// Based on [WPILib](https://github.com/wpilibsuite/allwpilib/blob/d1adcca0d925eaca3fcaac6c41bcc8d8c5d25b4b/wpimath/src/main/native/include/wpi/math/system/Discretization.hpp#L41)
#[must_use]
fn discretize_a_b(continuous_a: f32, continuous_b: f32, delta_time: f32) -> (f32, f32) {
    // M = [A  B]
    //     [0  0]
    let m = Matrix2::new(continuous_a, 0., continuous_b, 0.);
    // ϕ = eᴹᵀ = [A_d  B_d]
    //           [ 0    I ]
    let phi = (m * delta_time).exp();
    (phi[(0, 0)], phi[(1, 0)])
}

#[cfg(feature = "std")]
/// Discretizes the given continuous continuous measurement noise covariance matrix.
///
/// Returns the discrete R.
///
/// Based on [WPILib](https://github.com/wpilibsuite/allwpilib/blob/d1adcca0d925eaca3fcaac6c41bcc8d8c5d25b4b/wpimath/src/main/native/include/wpi/math/system/Discretization.hpp#L113)
#[must_use]
pub const fn discretize_r(continuous_r: f32, delta_time: f32) -> f32 {
    // R_d = 1/T R
    continuous_r / delta_time
}

#[cfg(feature = "std")]
/// Computes the unique stabilizing solution X to the discrete-time algebraic Riccati equation:
///
/// `AᵀXA − X − AᵀXB(BᵀXB + R)⁻¹BᵀXA + Q = 0`
///
/// Based on [WPILib](https://github.com/wpilibsuite/allwpilib/blob/95ae2054f1da358aade2f59d94c63a8b8baec1b6/wpimath/src/main/native/include/wpi/math/linalg/DARE.hpp)
#[must_use]
#[allow(clippy::many_single_char_names)]
pub fn dare(a: f32, b: f32, q: f32, r: f32) -> f32 {
    // Since we're working with 1 by 1 matrices,
    // we don't have to worry about symmetric/positive definite/stabilizable checks.

    // A₀ = A
    let mut a_k = a;
    // G₀ = BR⁻¹Bᵀ
    let mut g_k = b * r.recip() * b;
    // H₀ = Q
    let mut h_k_1 = q;
    loop {
        let h_k = h_k_1;
        // W = I + GₖHₖ
        let w = 1. + g_k * h_k;
        // Solve WV₁ = Aₖ for V₁
        let v_1 = a_k / w;
        // Solve V₂Wᵀ = Gₖ for V₂
        let v_2 = g_k / w;
        // Gₖ₊₁ = Gₖ + AₖV₂Aₖᵀ
        g_k += a_k * v_2 * a_k;
        // Hₖ₊₁ = Hₖ + V₁ᵀHₖAₖ
        h_k_1 = h_k + v_1 * h_k * a_k;
        // Aₖ₊₁ = AₖV₁
        a_k *= v_1;
        // while |Hₖ₊₁ − Hₖ| > ε |Hₖ₊₁|
        if (h_k_1 - h_k).abs() <= 1e-10 * h_k_1.abs() {
            break;
        }
    }
    h_k_1
}

/// A state-space loop with a system, controller and observer
///
/// Based on [WPILib](https://github.com/wpilibsuite/allwpilib/blob/324fefd68a0af3dde6b4a3ffdc5de0be00168c06/wpimath/src/main/native/include/wpi/math/controller/LinearQuadraticRegulator.hpp)
#[derive(Debug, Clone)]
pub struct SystemLoop<FB, FF> {
    /// The measurement filter and prediction-maker.
    observer: KalmanFilter,
    /// The feedback controller.
    feedback: FB,
    /// The feedforward controller.
    feedforward: FF,
    /// The maximum allowed control effort.
    max_input: f32,
    /// Controller reference for the next timestep.
    next_reference: f32,
}

impl SystemLoop<LinearQuadraticRegulator, LinearPlantInversionFeedforward> {
    #[cfg(feature = "std")]
    /// Constructs a state-space loop using:
    /// - the provided [`LinearSystem`]
    /// - state standard deviations (how much to trust the state estimate)
    /// - measurement standard deviations (how much to trust measurements)
    /// - the maximum desired error tolerance.
    ///   Units: same as your state
    /// - the maximum desired control effort (AKA the soft limit).
    ///   Units: same as your input.
    ///   Note: This must be centered around 0.
    /// - the minimum required control effort for motion `kS`.
    ///   Units: same as your input.
    ///   Note: This must be centered around 0.
    /// - the maximum allowed control effort (AKA the hard limit).
    ///   Units: same as your input.
    ///   Note: This must be centered around 0.
    /// - the delta time / timestep.
    ///   Units: same time unit your `k_A` / `B` uses.
    ///   For example, if you calculated angular acceleration by dividing your angular velocity
    ///   by the number of minutes, your timestep should be in minutes.
    /// - (optional) measurement delay.
    ///   Units: same time unit as delta time.
    ///
    /// This uses `std` operations and nalgebra operations that are only available on `std`.
    #[must_use]
    pub fn from_system(
        system: &LinearSystem,
        (state_std_devs, measurement_std_devs): (f32, f32),
        (max_error, max_desired_input): (f32, f32),
        min_input: f32,
        max_input: f32,
        delta_time: f32,
        measurement_delay: Option<f32>,
    ) -> Self {
        // Note: This method reimplements each part's `from_system` constructor and deduplicates computations.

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
        let observer = KalmanFilter::from_precomputed(
            discrete_a, discrete_b, discrete_q, discrete_r, system.c, system.d, initial_p,
        );

        let q = cost_matrix(max_error);
        let r = cost_matrix(max_desired_input);
        let s = dare(discrete_a, discrete_b, q, r);
        // K = (BᵀSB + R)⁻¹BᵀSA
        let mut k = (discrete_b * s * discrete_b + r).recip() * discrete_b * s * discrete_a;
        if let Some(measurement_delay) = measurement_delay {
            // Perform latency compensation
            // https://github.com/wpilibsuite/allwpilib/blob/e74d9b95412d0ac377b354c42c039c88cad5748d/wpimath/src/main/native/include/wpi/math/controller/LinearQuadraticRegulator.hpp#L320
            k *= (discrete_a - discrete_b * k).powf(measurement_delay / delta_time);
        }
        let feedback = LinearQuadraticRegulator::from_precomputed(k);

        let feedforward =
            LinearPlantInversionFeedforward::from_precomputed(discrete_a, discrete_b, min_input);

        Self {
            observer,
            feedback,
            feedforward,
            max_input,
            next_reference: 0.,
        }
    }
}

impl<FB, FF> SystemLoop<FB, FF>
where
    FB: Feedback,
    FF: Feedforward,
{
    /// Constructs a state-space loop using the plant, observer, feedback,
    /// feedforward and maximum allowed control effort.
    #[must_use]
    pub const fn from_parts(
        observer: KalmanFilter,
        feedback: FB,
        feedforward: FF,
        max_input: f32,
    ) -> Self {
        Self {
            observer,
            feedback,
            feedforward,
            max_input,
            next_reference: 0.,
        }
    }

    /// Zeroes the reference `r` and controller's output `u`.
    /// Feedforward needs a previous reference
    /// and the Kalman filter needs an initial state estimate,
    /// so these are set to the given state.
    ///
    /// If you are 100% confident that your `initial_state` has no measurement noise,
    /// pass `true` to `state_is_exact` so the Kalman filter can zero its error covariance matrix.
    pub fn reset(&mut self, initial_state: f32, state_is_exact: bool) {
        self.next_reference = 0.;
        self.feedback.reset();
        self.feedforward.reset(initial_state);
        self.observer.reset(initial_state, state_is_exact);
    }

    /// Sets the next reference `r`.
    pub const fn set_next_r(&mut self, next_reference: f32) {
        self.next_reference = next_reference;
    }

    /// Correct the state estimate x-hat using the given measurement.
    pub fn correct(&mut self, measurement: f32) {
        self.observer.correct(self.control_input(), measurement);
    }

    /// Returns the control input `u`.
    #[must_use]
    pub fn control_input(&self) -> f32 {
        (self.feedback.control_input() + self.feedforward.control_input_feedforward())
            .min(self.max_input)
    }

    /// Sets new controller output, projects the model forward
    /// and runs observer prediction.
    ///
    /// The user should get the control input `u` and send it to the actuators.
    pub fn predict(&mut self) {
        let u = (self
            .feedback
            .calculate(self.observer.state_estimate(), self.next_reference)
            + self.feedforward.calculate(self.next_reference))
        .min(self.max_input);
        self.observer.predict(u);
    }

    /// Returns the observer's state estimate `x-hat`.
    #[must_use]
    pub const fn state_estimate(&self) -> f32 {
        self.observer.state_estimate()
    }
}
