//! The [interface control document](https://en.wikipedia.org/wiki/Interface_control_document) for the microcontrollers and host PC.
//!
//! UART requirements:
//! - No parity (parity doesn't work on Linux)
//! - 8 data bits
//! - 1 stop bit
//! - No flow control
//! - COBS encoding
//!
//! Wire format: [Postcard](https://postcard.rs/wire/1.0/wire-format.html)
//! (useful if you want to communicate in a language other than Rust)

pub mod motion_profile;
pub mod vacuum_pump;

use postcard::experimental::max_size::MaxSize;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// The baud rate for UART communication.
///
/// This value was taken from [`esp_hal::uart::Config::default`]
/// and is placed here so [`esp_hal::uart::Config::default`] doesn't change it under our feet.
pub const BAUD_RATE: u32 = 115_200;

/// The max [COBS](https://en.wikipedia.org/wiki/Consistent_Overhead_Byte_Stuffing)-serialized size of an [`McuMessage`].
///
/// An [`McuMessage`] is guaranteed to take up at most this many bytes in a buffer.
pub const MAX_MCU_MESSAGE_SIZE: usize = 64;

/// The max [COBS](https://en.wikipedia.org/wiki/Consistent_Overhead_Byte_Stuffing)-serialized size of a [`HostMessage`].
///
/// An [`HostMessage`] is guaranteed to take up at most this many bytes in a buffer.
pub const MAX_HOST_MESSAGE_SIZE: usize = MAX_MCU_MESSAGE_SIZE;

/// All message types sent from the MCU to the host PC.
#[derive(Debug, Clone, Serialize, Deserialize, MaxSize)]
pub enum McuMessage {
    MotionProfile(motion_profile::McuMessage),
    /// The MCU is responding to [`HostMessage::Heartbeat`].
    Heartbeat,
    /// An error has occurred.
    Error(Error),
}

/// All possible MCU errors.
#[derive(Debug, Clone, Serialize, Deserialize, Error, MaxSize)]
pub enum Error {
    #[error("spincoater failed to read a HostMessage")]
    UartReadFailed,
    #[error("spincoater failed to deserialize a HostMessage")]
    DeserializationFailed,
}

/// All message types sent from the host PC to the MCU.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum HostMessage {
    MotionProfile(motion_profile::HostMessage),
    VacuumPump(vacuum_pump::HostMessage),
    /// The host is disconnecting.
    Disconnecting,
    /// The host wants to make sure the connection is still open.
    Heartbeat,
}

#[cfg(test)]
mod test {
    use postcard::to_vec_cobs;

    use crate::icd::motion_profile::{Setpoint, State};

    use super::*;

    /// Proves that [`MAX_MCU_MESSAGE_SIZE`] is valid for all [`McuMessage`].
    #[test]
    fn max_mcu_message_size() {
        // Keep in mind that a Postcard varint's max length occurs when it is furthest from 0.
        // https://postcard.jamesmunns.com/wire-format#maximum-encoded-length

        let message = McuMessage::MotionProfile(motion_profile::McuMessage::Finished);
        to_vec_cobs::<_, MAX_MCU_MESSAGE_SIZE>(&message)
            .expect("Failed to fit `Finished` in `MAX_MCU_MESSAGE_SIZE` bytes");

        let message = McuMessage::MotionProfile(motion_profile::McuMessage::State(State {
            setpoint_rpm: 1000.,
            current_rpm: 1000.,
            estimated_rpm: 1000.,
            rpm_error: 100.,
            angular_accel: 100.,
            duty_cycle: 60000_f32,
            time: 100_000,
        }));
        to_vec_cobs::<_, MAX_MCU_MESSAGE_SIZE>(&message)
            .expect("Failed to fit `State` in `MAX_MCU_MESSAGE_SIZE` bytes");

        let message = McuMessage::MotionProfile(motion_profile::McuMessage::State(State {
            setpoint_rpm: f32::from(u16::MAX),
            current_rpm: f32::from(u16::MAX),
            estimated_rpm: f32::from(u16::MAX),
            rpm_error: f32::from(i16::MAX),
            angular_accel: f32::from(u16::MAX),
            duty_cycle: f32::from(u16::MAX),
            time: u32::MAX,
        }));
        to_vec_cobs::<_, MAX_MCU_MESSAGE_SIZE>(&message)
            .expect("Failed to fit `State` in `MAX_MCU_MESSAGE_SIZE` bytes");
    }

    /// Proves that [`MAX_HOST_MESSAGE_SIZE`] is valid for all [`HostMessage`].
    #[test]
    fn max_host_message_size() {
        // Keep in mind that a Postcard varint's max length occurs when it is furthest from 0.
        // https://postcard.jamesmunns.com/wire-format#maximum-encoded-length

        let message = HostMessage::Disconnecting;
        to_vec_cobs::<_, MAX_HOST_MESSAGE_SIZE>(&message)
            .expect("Failed to fit `Finished` in `MAX_MCU_MESSAGE_SIZE` bytes");

        let message = HostMessage::MotionProfile(motion_profile::HostMessage::Add(Setpoint {
            rpm: 10000,
            time: 100_000,
        }));
        to_vec_cobs::<_, MAX_HOST_MESSAGE_SIZE>(&message)
            .expect("Failed to fit `State` in `MAX_MCU_MESSAGE_SIZE` bytes");

        let message = HostMessage::MotionProfile(motion_profile::HostMessage::Add(Setpoint {
            rpm: u16::MAX,
            time: u32::MAX,
        }));
        to_vec_cobs::<_, MAX_HOST_MESSAGE_SIZE>(&message)
            .expect("Failed to fit `State` in `MAX_MCU_MESSAGE_SIZE` bytes");

        let message = HostMessage::VacuumPump(vacuum_pump::HostMessage::Enable);
        to_vec_cobs::<_, MAX_HOST_MESSAGE_SIZE>(&message)
            .expect("Failed to fit `State` in `MAX_MCU_MESSAGE_SIZE` bytes");
    }
}
