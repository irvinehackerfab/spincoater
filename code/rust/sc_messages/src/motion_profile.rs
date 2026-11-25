use core::cmp::Ordering;

use serde::{Deserialize, Serialize};

use crate::pwm::DutyCycle;

/// The maximum allowed number of setpoints in a single motion profile.
///
/// Any further setpoints will be ignored by the microcontroller.
pub const MAX_SETPOINTS: usize = 127;

/// All message types sent from the MCU to the host PC.
#[derive(Debug, Clone, Serialize, Deserialize)]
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
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct State {
    /// The setpoint motor RPM.
    pub setpoint_rpm: f32,
    /// The measured motor RPM.
    pub current_rpm: f32,
    /// Current RPM - setpoint RPM.
    pub rpm_error: f32,
    /// The computed motor angular acceleration in RPM per minute.
    pub angular_accel: f32,
    /// The current duty cycle being set to try and reach the setpoint.
    pub duty_cycle: DutyCycle,
    /// The time (in micros) since the motion profile started.
    // I would like to use `embassy_time::duration::Duration`,
    // but it doesn't impl Serialize.
    pub time: u32,
}
