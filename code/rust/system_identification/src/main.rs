use std::path::PathBuf;

use clap::{Parser, Subcommand};
use color_eyre::eyre::{OptionExt, Result};
use csv::StringRecord;
use host_tui::app::state::MotionProfileState;
use libspincoater::pwm::STOP_DUTY;
use nalgebra::{MatrixXx1, MatrixXx3};

/// Computes system information using one or more log files.
#[derive(Debug, Parser)]
#[command(about)]
struct Args {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Models the system using quasistatic and dynamic tests.
    Model {
        /// The path to the quasistatic routine log file.
        #[arg(short, long)]
        quasistatic_log_path: PathBuf,

        /// The path to the dynamic routine log file.
        #[arg(short, long)]
        dynamic_log_path: PathBuf,
    },
    /// Computes the measurement standard deviations.
    ComputeStdDevs {
        /// The path to a steady-state RPM log file.
        #[arg(short, long)]
        steady_state_log_path: PathBuf,
    },
}

fn main() -> Result<()> {
    let args = Args::parse();

    // Vecs used by both subcommands
    let mut angular_velocities = Vec::new();
    let mut record = StringRecord::new();

    match args.command {
        Commands::Model {
            quasistatic_log_path,
            dynamic_log_path,
        } => {
            let mut angular_accelerations = Vec::new();
            let mut duty_cycles = Vec::new();

            // Quasistatic data
            let mut file = csv::Reader::from_path(quasistatic_log_path)?;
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
            let mut file = csv::Reader::from_path(dynamic_log_path)?;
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
        }
        Commands::ComputeStdDevs {
            steady_state_log_path,
        } => {
            // Measurement standard deviations
            let mut file = csv::Reader::from_path(steady_state_log_path)?;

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
        }
    }

    Ok(())
}
