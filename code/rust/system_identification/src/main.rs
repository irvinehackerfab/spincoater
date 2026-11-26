use std::{env, fs::File, ops::Mul};

use color_eyre::eyre::{OptionExt, Result};
use csv::{Reader, StringRecord};
use host_tui::app::state::MotionProfileState;
use nalgebra::{MatrixXx1, MatrixXx3};

fn main() -> Result<()> {
    // Quasistatic data
    let path = rfd::FileDialog::new()
        .add_filter("CSV", &["csv"])
        .set_directory(env::current_dir()?)
        .set_title("Please choose the quasistatic motor data CSV file.")
        .pick_file()
        .ok_or_eyre("File not selected.")?;

    let mut angular_accelerations = Vec::new();
    let mut angular_velocities = Vec::new();
    let mut duty_cycles = Vec::new();
    let mut record = StringRecord::new();

    let mut file = csv::Reader::from_path(path)?;
    read_to_vec(
        &mut angular_accelerations,
        &mut angular_velocities,
        &mut duty_cycles,
        &mut file,
        &mut record,
    )?;

    let idx_of_first_motion = angular_velocities
        .iter()
        .position(|velocity| *velocity > 0.)
        .ok_or_eyre("Failed to find a non-zero velocity")?;
    // idx - 1 because the duty cycle from the previous timestep is what causes the motor to start spinning.
    let k_s = duty_cycles[idx_of_first_motion - 1];
    println!("kS: {k_s}");

    // Dynamic data
    let path = rfd::FileDialog::new()
        .add_filter("CSV", &["csv"])
        .set_directory(env::current_dir()?)
        .set_title("Please choose the dynamic motor data CSV file.")
        .pick_file()
        .ok_or_eyre("File not selected.")?;

    let mut file = csv::Reader::from_path(path)?;
    read_to_vec(
        &mut angular_accelerations,
        &mut angular_velocities,
        &mut duty_cycles,
        &mut file,
        &mut record,
    )?;

    // Compute ordinary least squares with nalgebra
    // https://torlenor.org/machine%20learning/rust/2022/03/29/linear_regression_in_rust_from_scratch.html
    let x = MatrixXx3::from_iterator(
        angular_velocities.len(),
        angular_velocities
            .clone()
            .into_iter()
            .map(f64::signum)
            .chain(angular_velocities)
            .chain(duty_cycles),
    );
    let y = MatrixXx1::from_iterator(angular_accelerations.len(), angular_accelerations);
    let betas = x
        .tr_mul(&x)
        .try_inverse()
        .ok_or_eyre("The columns in X are linearly dependent. Try running the spincoater again")?
        .mul(x.tr_mul(&y));
    // We ignore betas[0] because OLS does not provide a good estimate for kS.
    // The duty cycle at which the motor starts to spin is a better estimate.
    // See https://docs.wpilib.org/en/stable/docs/software/advanced-controls/controllers/feedforward.html#the-wpilib-feedforward-classes
    // b1 = -kV / kA
    // b2 = 1 / kA
    // See https://docs.wpilib.org/en/stable/docs/software/advanced-controls/state-space/state-space-intro.html#state-space-notation-example-flywheel-from-kv-and-ka
    let k_a = betas[2].recip();
    let k_v = -betas[1] * k_a;
    println!("kV: {k_v}\nkA: {k_a}");
    println!(
        "Please use these coefficients in the linear system:\nb_1: {}\nb_2: {}",
        betas[1], betas[2]
    );

    // WPILib's method (https://github.com/wpilibsuite/allwpilib/blob/main/tools/sysid/src/main/native/cpp/analysis/OLS.cpp#L45)
    // gives the same answer but with less precision.
    Ok(())
}

/// Deserializes the data to the given vectors.
fn read_to_vec(
    angular_accelerations: &mut Vec<f64>,
    angular_velocities: &mut Vec<f64>,
    duty_cycles: &mut Vec<f64>,
    file: &mut Reader<File>,
    record: &mut StringRecord,
) -> Result<()> {
    // Each angular acceleration value must be that of the next timestep
    // (since we are modelling acceleration as a function of velocity and duty cycle)
    // so we need to shift all acceleration values up one.
    // See Equation 7.2 in https://file.tavsys.net/control/controls-engineering-in-frc.pdf
    file.read_record(record)?;
    let state: MotionProfileState = record.deserialize(None)?;
    let mut next_rpm = state.current_rpm;
    let mut next_duty_cycle = f64::from(*state.duty_cycle);

    while file.read_record(record)? {
        let state: MotionProfileState = record.deserialize(None)?;
        angular_accelerations.push(state.current_angular_accel);
        angular_velocities.push(next_rpm);
        duty_cycles.push(next_duty_cycle);
        next_rpm = state.current_rpm;
        next_duty_cycle = f64::from(*state.duty_cycle);
    }
    Ok(())
}
