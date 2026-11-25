//! This module contains functionality for sending data to the terminal.

use crate::runners::touchscreen::channel::RunAt;
use embassy_sync::{
    blocking_mutex::raw::CriticalSectionRawMutex,
    channel::{Channel, Receiver, Sender},
};
use embedded_graphics::prelude::Point;
use static_cell::ConstStaticCell;

/// The maximum number of messages allowed at a time in each channel to/from the terminal.
pub const TERMINAL_CHANNEL_SIZE: usize = 8;
/// Used for passing messages to the terminal.
///
/// This uses [`CriticalSectionRawMutex`] because data is shared between executors.
/// This does not use a zerocopy channel because [`TuiEvent`] is relatively cheap to copy.
pub static TERMINAL_CHANNEL: ConstStaticCell<
    Channel<CriticalSectionRawMutex, TuiEvent, TERMINAL_CHANNEL_SIZE>,
> = ConstStaticCell::new(Channel::new());

/// The type of the terminal channel sender.
pub type TerminalSender = Sender<'static, CriticalSectionRawMutex, TuiEvent, TERMINAL_CHANNEL_SIZE>;

/// The type of the terminal channel receiver.
pub type TerminalReceiver =
    Receiver<'static, CriticalSectionRawMutex, TuiEvent, TERMINAL_CHANNEL_SIZE>;

/// All possible messages sent to the terminal.
pub enum TuiEvent {
    /// The screen was touched.
    Point(Point),
    /// The runner sent an update.
    Runner(RunAt),
    /// The runner finished.
    RunnerFinished,
}
