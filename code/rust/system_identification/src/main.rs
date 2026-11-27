use std::env;

use color_eyre::eyre::{OptionExt, Result};
use csv::StringRecord;
use host_tui::app::state::MotionProfileState;
use libspincoater::pwm::STOP_DUTY;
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
    while file.read_record(&mut record)? {
        let state: MotionProfileState = record.deserialize(None)?;
        angular_accelerations.push(state.current_angular_accel);
        angular_velocities.push(state.current_rpm);
        duty_cycles.push(f64::from(*state.duty_cycle));
    }

    let idx_of_first_motion = angular_velocities
        .iter()
        .position(|velocity| *velocity > 0.)
        .ok_or_eyre("Failed to find a non-zero velocity")?;
    // idx - 1 because the duty cycle from the previous timestep is what causes the motor to start spinning.
    let k_s = idx_of_first_motion
        .checked_sub(1)
        .map(|idx| duty_cycles[idx]);
    println!("kS: {k_s:?}");

    // Dynamic data
    let path = rfd::FileDialog::new()
        .add_filter("CSV", &["csv"])
        .set_directory(env::current_dir()?)
        .set_title("Please choose the dynamic motor data CSV file.")
        .pick_file()
        .ok_or_eyre("File not selected.")?;

    let mut file = csv::Reader::from_path(path)?;
    while file.read_record(&mut record)? {
        let state: MotionProfileState = record.deserialize(None)?;
        angular_accelerations.push(state.current_angular_accel);
        angular_velocities.push(state.current_rpm);
        duty_cycles.push(f64::from(*state.duty_cycle));
    }

    // Compute ordinary least squares with nalgebra
    // https://torlenor.org/machine%20learning/rust/2022/03/29/linear_regression_in_rust_from_scratch.html
    let x = MatrixXx3::from_iterator(
        angular_velocities.len(),
        angular_velocities
            .clone()
            .into_iter()
            .map(f64::signum)
            .chain(angular_velocities.clone())
            .chain(duty_cycles),
    );
    let y = MatrixXx1::from_iterator(angular_accelerations.len(), angular_accelerations);
    // WPILib's Cholesky method (https://github.com/wpilibsuite/allwpilib/blob/main/tools/sysid/src/main/native/cpp/analysis/OLS.cpp#L45)
    // gives the same answer with a difference of about 1e-10.
    let betas = (x.tr_mul(&x))
        .cholesky()
        .expect("XᵀX is guaranteed to be symmetric positive definite")
        .solve(&x.tr_mul(&y));
    // We ignore betas[0] because OLS does not provide a good estimate for kS.
    // The duty cycle at which the motor starts to spin is a better estimate.
    // See https://docs.wpilib.org/en/stable/docs/software/advanced-controls/controllers/feedforward.html#the-wpilib-feedforward-classes
    // b1 = -kV / kA
    // b2 = 1 / kA
    // See https://docs.wpilib.org/en/stable/docs/software/advanced-controls/state-space/state-space-intro.html#state-space-notation-example-flywheel-from-kv-and-ka
    let k_a = betas[2].recip();
    let k_v = -betas[1] * k_a;
    println!("kV: {k_v}\nkA: {k_a}\nb_0: {}", betas[0]);
    println!(
        "Please use these coefficients in the linear system:\nb_1: {}\nb_2: {}\nmin_input: {:?}",
        betas[1],
        betas[2],
        k_s.map(|val| val - f64::from(STOP_DUTY))
    );

    // Measurement standard deviations
    let path = rfd::FileDialog::new()
        .add_filter("CSV", &["csv"])
        .set_directory(env::current_dir()?)
        .set_title("Please choose a motor data CSV file in which the motor is at steady-state.")
        .pick_file()
        .ok_or_eyre("File not selected.")?;
    let mut file = csv::Reader::from_path(path)?;
    angular_velocities.clear();

    while file.read_record(&mut record)? {
        let state: MotionProfileState = record.deserialize(None)?;
        angular_velocities.push(state.current_rpm);
    }

    #[allow(clippy::cast_precision_loss)]
    let len = angular_velocities.len() as f64;

    // https://www.geeksforgeeks.org/maths/standard-deviation-formula/
    let mean = angular_velocities.iter().sum::<f64>() / len;
    let measurement_std_devs = (angular_velocities
        .iter()
        .fold(0., |acc, ang_vel| acc + (ang_vel - mean).powi(2))
        / (len - 1.))
        .sqrt();

    println!("Measurement standard deviations: {measurement_std_devs}");

    Ok(())
}
