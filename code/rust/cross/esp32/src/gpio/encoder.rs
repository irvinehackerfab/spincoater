//! This module contains all encoder functionality.
//!
//! How to calculate motor RPM:
//! 1 interrupt * (1 motor revolution / 2 interrupts) * 1/(`time_since_last_interrupt` μs) * (10^6 μs / 1 s) * (60 s / 1 min)
//!     = 30,000,000 revolution μs / (`time_since_last_interrupt` μs) min
//! Final units: motor revolutions per minute

use esp_hal::{gpio::Input, handler, interrupt::Priority, time::Instant};
use esp_sync::NonReentrantMutex;
use heapless::Vec;
use libspincoater::{
    LOOP_PERIOD_MILLIS_USIZE, MOTOR_REVOLUTIONS, MOTOR_TO_PLATE_CONVERSION_F32, PLATE_REVOLUTIONS,
    PLATE_TO_MOTOR_CONVERSION_F32,
};

use crate::runners::MAX_RPM;

/// Provides global access to the encoder state.
pub static ENCODER_STATE: NonReentrantMutex<EncoderState> =
    NonReentrantMutex::new(EncoderState::new());

/// The length of the buffer, set programatically based on the maximum allowed RPM and loop period.
///
/// Explanation:
/// [`MAX_RPM`] * [`MOTOR_REVOLUTIONS`] / [`PLATE_REVOLUTIONS`] = max motor revolutions / 1 min
///
/// (max revolutions / 1 min) * (2 interrupts / 1 revolution) * (1 min / 60 sec) * (1 sec / 10^3 ms) * [`LOOP_PERIOD_MILLIS`]
///     = the max number of interrupts that could occur within the loop period.
/// Final units: interrupts
///
/// We add a few extra to handle spurious interrupts.
pub const BUFFER_LENGTH: usize =
    MAX_RPM as usize * MOTOR_REVOLUTIONS as usize * 2 * LOOP_PERIOD_MILLIS_USIZE
        / (PLATE_REVOLUTIONS as usize * 60 * 1000)
        + 4;

/// Data that is used by the encoder interrupt.
#[derive(Debug)]
pub struct EncoderState {
    /// Holds the encoder pin.
    ///
    /// [`detect_motor_revolutions`] will not work until this is [`Some`].
    encoder: Option<Input<'static>>,
    /// The buffer that stores all interrupt times between runner loop iterations.
    ///
    /// Must always have at least one element.
    time_buffer: Vec<Instant, BUFFER_LENGTH>,
    /// Stores whether or not too many times were pushed to the buffer.
    overfull: bool,
}

impl EncoderState {
    /// Creates a new encoder state.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            encoder: None,
            time_buffer: Vec::from_array([Instant::EPOCH]),
            overfull: false,
        }
    }

    /// Places the pin in the encoder state.
    pub const fn set_pin(&mut self, encoder: Input<'static>) {
        self.encoder = Some(encoder);
    }

    /// Appends an item to the back of the buffer.
    fn push(&mut self, now: Instant) {
        /// The maximum allowed motor RPM that can be stored in the buffer.
        ///
        /// Some padding should be added for flexibility, hence the `+ 1000`.
        const MAX_ALLOWED_RPM: u64 =
            (MAX_RPM as u64 + 1000) * MOTOR_REVOLUTIONS as u64 / PLATE_REVOLUTIONS as u64;
        /// The minimum difference between two times that can be stored in the buffer.
        const MIN_ALLOWED_DELTA: u64 = 30_000_000 / MAX_ALLOWED_RPM;
        // Simple filter to remove spurious interrupts
        let previous_time = self
            .time_buffer
            .last()
            .unwrap_or_else(|| unreachable!("Buffer is never empty"));
        #[allow(
            clippy::arithmetic_side_effects,
            reason = "Timer is monotonic and this program will not run for 36,558 years so the time will not overflow."
        )]
        let delta_time = now - *previous_time;
        if delta_time.as_micros() > MIN_ALLOWED_DELTA && self.time_buffer.push(now).is_err() {
            self.overfull = true;
        }
    }

    /// Whether the buffer is empty.
    ///
    /// The buffer is considered empty when no interrupts have written to it.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.time_buffer.len() == 1
    }

    /// Resets the encoder state.
    ///
    /// The first element is set to the current time so that the very next interrupt results in a valid RPM.
    pub fn reset(&mut self) {
        self.time_buffer.clear();
        let _ = self.time_buffer.push(Instant::now());
        self.overfull = false;
    }

    /// Calculates the average motor RPM using the times accumulated since the last call to this method.
    ///
    /// Returns [`None`] if the buffer overfilled. If this is the case, the runner should stop cleanly.
    ///
    /// The current implementation guarantees that the measurement delay is always `time between calls` / 2.
    pub fn calculate_rpm(&mut self) -> Option<f32> {
        if self.overfull {
            return None;
        }
        let rpms = self.time_buffer.windows(2).map(|time_pair| {
            #[allow(
                clippy::arithmetic_side_effects,
                reason = "Timer is monotonic and this program will not run for 36,558 years so the time will not overflow."
            )]
            let delta_time = time_pair[1] - time_pair[0];
            #[allow(
                clippy::cast_precision_loss,
                reason = "The program will not run for 36,558 years"
            )]
            let delta_time = delta_time.as_micros() as f32;
            30_000_000f32.algebraic_div(delta_time)
        });
        // Windows returns the exact size.
        let size = rpms.size_hint().0;
        if size == 0 {
            return Some(0.);
        }
        #[allow(
            clippy::cast_precision_loss,
            reason = "The max size of the time buffer is low enough that precision loss will never occur"
        )]
        let average = rpms
            .fold(0f32, f32::algebraic_add)
            .algebraic_div(size as f32);
        self.mark_as_read();
        Some(average)
    }

    /// Marks the encoder state as read.
    ///
    /// Only the last time is kept in the buffer so that the very next interrupt results in a valid RPM.
    fn mark_as_read(&mut self) {
        #[allow(
            clippy::arithmetic_side_effects,
            reason = "Length is always greater than 0"
        )]
        let end_idx = self.time_buffer.len() - 1;
        self.time_buffer.swap(0, end_idx);
        self.time_buffer.truncate(1);
    }
}

impl Default for EncoderState {
    fn default() -> Self {
        Self::new()
    }
}

/// Stores the information needed to calculate angular acceleration every loop iteration
#[derive(Debug)]
pub struct Differentiator {
    previous_rpm: f32,
    /// Units: minutes
    previous_time: f32,
}

#[allow(
    clippy::cast_precision_loss,
    reason = "The program will not run for 36,558 years"
)]
impl Differentiator {
    /// Creates a new diferentiator.
    #[must_use]
    pub fn new(now: Instant) -> Self {
        let now =
            (now.duration_since_epoch().as_micros() as f32).algebraic_div(const { 1e6 * 60. });
        Self {
            previous_rpm: 0.,
            previous_time: now,
        }
    }

    /// Resets the differentiator.
    pub fn reset(&mut self, now: Instant) {
        self.previous_rpm = 0.;
        self.previous_time =
            (now.duration_since_epoch().as_micros() as f32).algebraic_div(const { 1e6 * 60. });
    }

    /// Calculates the angular acceleration.
    #[must_use]
    pub fn differentiate(&mut self, rpm: f32, now: Instant) -> f32 {
        let now =
            (now.duration_since_epoch().as_micros() as f32).algebraic_div(const { 1e6 * 60. });
        let accel = rpm
            .algebraic_sub(self.previous_rpm)
            .algebraic_div(now.algebraic_sub(self.previous_time));
        self.previous_rpm = rpm;
        self.previous_time = now;
        accel
    }
}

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

/// The interrupt handler for detecting motor revolutions.
///
/// Using an interrupt handler allows us to detect rising edges with minimal latency.
#[handler(priority = Priority::Priority3)]
pub fn detect_motor_revolutions() {
    // Get the time immediately, before the mutex busy-waits.
    // This prevents the runner from messing with RPM calculation by accessing the mutex.
    let now = Instant::now();
    // Check for the encoder interrupt
    ENCODER_STATE.with(|state| {
        if let Some(encoder) = &mut state.encoder
            && encoder.is_interrupt_set()
        {
            // We need to clear the interrupt or else it will fire infinitely.
            encoder.clear_interrupt();

            state.push(now);
        }
    });
}
