//! This module contains utilities that are shared between programs on the host.

use std::{
    env::current_dir,
    fs::{DirBuilder, File, OpenOptions},
    io::ErrorKind,
};

use chrono::Local;
use color_eyre::eyre::Result;
use csv::{Writer, WriterBuilder};

/// The directory for log files.
pub const LOG_DIR: &str = "logs";

/// The subdirectory for motor data files.
pub const MOTOR_DATA_SUB_DIR: &str = "motor_data";

/// The subdirectory for touchscreen data files.
pub const TOUCHSCREEN_DATA_SUB_DIR: &str = "touchscreen_data";

/// Opens a log file.
/// If the date is taken, appends a number to the end of the name.
///
/// # Errors
/// Returns an error if unable to get the current dir or create a file.
pub fn open_log_file(sub_dir: &str, simulation: bool) -> Result<Writer<File>> {
    let mut dir = current_dir()?;
    dir.push(LOG_DIR);
    dir.push(sub_dir);

    DirBuilder::new().recursive(true).create(dir.clone())?;
    let date = Local::now().date_naive().to_string();
    let name = if simulation {
        format!("{date}_simulation.csv")
    } else {
        format!("{date}.csv")
    };
    dir.push(name);
    // If the file already exists, we need to make a new one.
    let mut open_options = OpenOptions::new();
    open_options.read(true).append(true).create_new(true);
    let file = match open_options.open(dir.clone()) {
        Ok(file) => file,
        Err(err) => match err.kind() {
            ErrorKind::AlreadyExists => {
                let mut i = 1;
                loop {
                    let name = if simulation {
                        format!("{date}_simulation_({i}).csv")
                    } else {
                        format!("{date}_({i}).csv")
                    };
                    dir.set_file_name(name);
                    match open_options.open(dir.clone()) {
                        Ok(file) => break file,
                        Err(err) => match err.kind() {
                            ErrorKind::AlreadyExists => i += 1,
                            _ => return Err(err.into()),
                        },
                    }
                }
            }
            _ => return Err(err.into()),
        },
    };
    let writer = WriterBuilder::new().from_writer(file);
    Ok(writer)
}
