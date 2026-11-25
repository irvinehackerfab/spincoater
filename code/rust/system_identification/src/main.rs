use std::env;

use color_eyre::eyre::{OptionExt, Result};
use csv::StringRecord;
use host_tui::app::state::MotionProfileState;

fn main() -> Result<()> {
    let paths = rfd::FileDialog::new()
        .add_filter("CSV", &["csv"])
        .set_directory(env::current_dir()?)
        .set_title("Please choose 2 motor data CSV files.")
        .pick_files()
        .ok_or_eyre("File not selected.")?;

    let mut angular_accelerations = Vec::new();
    let mut angular_velocities = Vec::new();
    let mut duty_cycles = Vec::new();
    let mut record = StringRecord::new();

    for path in &paths {
        let mut file = csv::Reader::from_path(path)?;
        while file.read_record(&mut record)? {
            let state: MotionProfileState = record.deserialize(None)?;
            angular_accelerations.push(state.current_angular_accel);
            angular_velocities.push(state.current_rpm);
            duty_cycles.push(state.duty_cycle_f64);
        }
    }

    Ok(())
}
