//! This module describes the motion profile and state logging interface.

use core::cmp::Ordering;

use postcard::experimental::max_size::MaxSize;
use serde::{Deserialize, Serialize};

/// The maximum allowed number of setpoints in a single motion profile.
///
/// Any further setpoints will be ignored by the microcontroller.
pub const MAX_SETPOINTS: usize = 127;

/// All message types sent from the MCU to the host PC.
#[derive(Debug, Clone, Serialize, Deserialize, MaxSize)]
pub enum McuMessage {
    /// The MCU has state to report.
    ///
    /// The MCU will send this while running.
    State(State),
    /// The MCU finished the motion profile.
    Finished,
    /// The MCU received too many spurious interrupts.
    ///
    /// The internal buffer may need to be increased.
    Overfull,
}

/// All message types sent from the host PC to the MCU.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum HostMessage {
    /// Add a setpoint to the motion profile.
    ///
    /// The MCU will only accept this while disabled.
    Add(Setpoint),
    /// Clear all setpoints.
    ///
    /// The MCU will only accept this while disabled.
    ClearSetpoints,
    /// Execute the motion profile.
    ///
    /// The MCU will only accept this while disabled.
    Start,
    /// Immediately start running at the given motor RPM for the given time.
    ///
    /// The MCU will only accept this while disabled.
    Run(Setpoint),
    /// Immediately run two times--once with a linearly increasing duty cycle
    /// and once with a constant duty cycle.
    ///
    /// The MCU will only accept this while disabled.
    IdentifySystem,
    /// Stop the motion profile and discard it.
    ///
    /// The MCU will only accept this while enabled.
    Stop,
}

/// A single target motor RPM value with the corresponding time taken to reach that RPM.
///
/// These setpoints are combined to create a motion profile.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Setpoint {
    /// The target motor RPM.
    pub rpm: u16,
    /// The time (in micros) since the start of the motion profile.
    // I would like to use `embassy_time::duration::Duration`,
    // but it doesn't impl Serialize.
    #[serde(rename = "time (micros)")]
    pub time: u32,
}

/// Setpoints are ordered by time.
impl Ord for Setpoint {
    fn cmp(&self, other: &Self) -> Ordering {
        self.time.cmp(&other.time)
    }
}

/// Setpoints are ordered by time.
impl PartialOrd for Setpoint {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The current state of the motion profile.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, MaxSize)]
pub struct State {
    /// The setpoint motor RPM.
    pub setpoint_rpm: f32,
    /// The measured motor RPM.
    pub current_rpm: f32,
    /// The state estimate motor RPM.
    pub estimated_rpm: f32,
    /// Current RPM - setpoint RPM.
    pub rpm_error: f32,
    /// The computed motor angular acceleration in RPM per minute.
    pub angular_accel: f32,
    /// The current duty cycle being set to try and reach the setpoint.
    pub duty_cycle: f32,
    /// The time (in micros) since the motion profile started.
    // I would like to use `embassy_time::duration::Duration`,
    // but it doesn't impl Serialize.
    pub time: u32,
}

/// Linearly interpolates between two [`Setpoint`]s.
///
/// See [Wikipedia's explanation for linear approximation](https://en.wikipedia.org/wiki/Linear_interpolation#Linear_interpolation_as_an_approximation).
#[allow(
    clippy::cast_precision_loss,
    reason = "The program will not run for 36,558 years"
)]
#[must_use]
pub fn next_setpoint_rpm(
    previous_setpoint: &Setpoint,
    current_setpoint: &Setpoint,
    elapsed_since_start_micros: f32,
) -> f32 {
    let (setpoint, time) = (
        f32::from(current_setpoint.rpm),
        current_setpoint.time as f32,
    );
    let (previous_setpoint, previous_time) = (
        f32::from(previous_setpoint.rpm),
        previous_setpoint.time as f32,
    );
    let now = elapsed_since_start_micros;
    previous_setpoint
        + (setpoint - previous_setpoint) / (time - previous_time) * (now - previous_time)
}

/// Gets the next pair of setpoints.
///
/// Returns [`None`] if there are no more pairs of setpoints to act on.
pub fn next_setpoint_pair<'a>(
    setpoints: &'a [Setpoint],
    setpoint_idx: &mut usize,
    elapsed_since_start_micros: u32,
) -> Option<(&'a Setpoint, &'a Setpoint)> {
    loop {
        #[allow(
            clippy::arithmetic_side_effects,
            reason = "Incrementing the index by 1 will never overflow because `self.setpoints.get(usize::MAX)` will always return [`None`] before that can happen"
        )]
        let next_setpoint_idx = *setpoint_idx + 1;
        let current_setpoint = setpoints.get(next_setpoint_idx)?;
        let previous_setpoint = setpoints
            .get(*setpoint_idx)
            .unwrap_or_else(|| unreachable!("next_setpoint_idx > setpoint_idx"));
        // Only act on setpoints that haven't passed.
        if elapsed_since_start_micros <= current_setpoint.time {
            return Some((previous_setpoint, current_setpoint));
        }
        *setpoint_idx = next_setpoint_idx;
    }
}
