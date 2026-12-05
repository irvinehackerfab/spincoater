#![allow(
    clippy::cast_possible_truncation,
    reason = "esp32 uses f32 so we need to truncate some values"
)]

use std::{collections::VecDeque, path::PathBuf};

use clap::Parser;
use color_eyre::eyre::{OptionExt, Result};
use csv::{Reader, StringRecord};
use host_tui::app::state::{MotionProfileSetpoint, MotionProfileState};
use libspincoater::{
    MOTOR_TO_PLATE_CONVERSION_F32, PLATE_TO_MOTOR_CONVERSION_F32,
    host::{MOTOR_DATA_SUB_DIR, open_log_file},
    icd::motion_profile::{Setpoint, next_setpoint_pair, next_setpoint_rpm},
    motor_control::{
        INPUT_COEFFICIENT, LOOP_PERIOD_MINUTES, LinearSystem, MAX_ALLOWED_INPUT, MAX_DESIRED_INPUT,
        MAX_ERROR_TOLERANCE, MEASUREMENT_DELAY_MINUTES, MEASUREMENT_STD_DEVS, MIN_REQUIRED_INPUT,
        STATE_STD_DEVS, SYSTEM_COEFFICIENT, SystemLoop,
    },
    pwm::{DutyCycle, MAX_POWER_DUTY, STOP_DUTY},
};
use serde::{Deserialize, Serialize};

/// Runs a motion profile or single setpoint as if it were running on the spincoater
#[derive(Debug, Parser)]
#[command(about)]
pub struct Args {
    /// Run at a constant RPM given by the first setpoint in the file
    #[arg(short, long)]
    pub constant_rpm: bool,

    /// The path to the motion profile
    #[arg(short, long)]
    pub motion_profile_path: Option<PathBuf>,

    /// The path to a previous log file where you ran the same motion profile on the spincoater
    #[arg(short, long)]
    pub log_path: Option<PathBuf>,
}

fn main() -> Result<()> {
    let args = Args::parse();
    // Print the system loop computed values.
    let system = LinearSystem::from_ols(SYSTEM_COEFFICIENT, INPUT_COEFFICIENT);
    let mut system_loop = SystemLoop::from_system(
        &system,
        (STATE_STD_DEVS, MEASUREMENT_STD_DEVS),
        (MAX_ERROR_TOLERANCE, MAX_DESIRED_INPUT),
        MIN_REQUIRED_INPUT,
        MAX_ALLOWED_INPUT,
        LOOP_PERIOD_MINUTES,
        Some(MEASUREMENT_DELAY_MINUTES),
    );
    dbg!(&system_loop);

    let Some(path) = args.motion_profile_path else {
        return Ok(());
    };
    let mut motion_profile_file = Reader::from_path(path)?;

    let Some(path) = args.log_path else {
        return Ok(());
    };
    let mut measurement_file = Reader::from_path(path)?;
    let mut record = StringRecord::new();
    let mut measurements = VecDeque::new();
    while measurement_file.read_record(&mut record)? {
        let state: MotionProfileState = record.deserialize(None)?;
        measurements.push_back(state);
    }

    let mut log_file = open_log_file(MOTOR_DATA_SUB_DIR, true)?;
    let mut time = 0u32;
    system_loop.reset(0., false);

    if args.constant_rpm {
        let mut setpoints = motion_profile_file.into_deserialize::<MotionProfileSetpoint>();
        let setpoint = setpoints.next().ok_or_eyre("Motion profile was empty")??;
        let setpoint_rpm = setpoint.rpm * PLATE_TO_MOTOR_CONVERSION_F32;
        system_loop.set_next_r(setpoint_rpm);

        while let Some(measurement) = measurements.pop_front() {
            // Correct our Kalman filter's state vector estimate with encoder data.
            system_loop.correct(measurement.current_rpm as f32);
            // Update our LQR to generate new commands and use the duty cycles to predict the next
            // state with our Kalman filter.
            system_loop.predict();
            // We add `STOP_DUTY` to re-center the duty cycles.
            let next_duty_cycle = system_loop.control_input() + f32::from(STOP_DUTY);
            let state_estimate = system_loop.state_estimate();
            let state = State::new(
                setpoint_rpm,
                state_estimate,
                measurement.current_rpm as f32,
                next_duty_cycle,
                time,
            );
            log_file.serialize(state)?;
            time += 20000;
        }
    } else {
        let mut setpoints = Vec::new();
        let mut setpoint_idx = 0;
        while motion_profile_file.read_record(&mut record)? {
            let setpoint: MotionProfileSetpoint = record.deserialize(None)?;
            setpoints.push(Setpoint::from(setpoint));
        }

        while let Some((previous_setpoint, current_setpoint)) =
            next_setpoint_pair(&setpoints, &mut setpoint_idx, time)
        {
            #[allow(clippy::cast_precision_loss)]
            let setpoint_rpm = next_setpoint_rpm(previous_setpoint, current_setpoint, time as f32);

            system_loop.set_next_r(setpoint_rpm);
            let Some(measurement) = measurements.pop_front() else {
                return Ok(());
            };
            // Correct our Kalman filter's state vector estimate with encoder data.
            system_loop.correct(measurement.current_rpm as f32);
            // Update our LQR to generate new commands and use the duty cycles to predict the next
            // state with our Kalman filter.
            system_loop.predict();
            // We add `STOP_DUTY` to re-center the duty cycles.
            let next_duty_cycle = system_loop.control_input() + f32::from(STOP_DUTY);
            let state_estimate = system_loop.state_estimate();
            let state = State::new(
                setpoint_rpm,
                state_estimate,
                measurement.current_rpm as f32,
                next_duty_cycle,
                time,
            );
            log_file.serialize(state)?;
            time += 20000;
        }
    }

    Ok(())
}

/// The state of the simulation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct State {
    /// The setpoint motor RPM.
    pub setpoint_rpm: f32,
    /// The setpoint plate RPM.
    pub setpoint_plate_rpm: f32,
    /// The simulated motor RPM.
    pub simulated_rpm: f32,
    /// The simulated plate RPM.
    pub simulated_plate_rpm: f32,
    /// The measured motor RPM.
    pub current_rpm: f32,
    /// The measured plate RPM.
    pub current_plate_rpm: f32,
    /// Simulated motor RPM - setpoint motor RPM.
    pub simulated_error: f32,
    /// Simulated plate RPM - setpoint plate RPM.
    pub simulated_plate_error: f32,
    /// The duty cycle output from the system loop.
    pub duty_cycle_f64: f32,
    /// The quantized duty cycle being set.
    pub duty_cycle: DutyCycle,
    /// The duty cycle's operational range from 0.0..=1.0.
    pub duty_cycle_norm: f32,
    /// The time (in micros) since the motion profile started.
    pub time: u32,
}

impl State {
    fn new(
        setpoint_rpm: f32,
        simulated_rpm: f32,
        current_rpm: f32,
        duty_cycle: f32,
        time: u32,
    ) -> Self {
        let setpoint_plate_rpm = setpoint_rpm * MOTOR_TO_PLATE_CONVERSION_F32;
        let simulated_plate_rpm = simulated_rpm * MOTOR_TO_PLATE_CONVERSION_F32;
        Self {
            setpoint_rpm,
            setpoint_plate_rpm,
            simulated_rpm,
            simulated_plate_rpm,
            current_rpm,
            current_plate_rpm: current_rpm * MOTOR_TO_PLATE_CONVERSION_F32,
            simulated_error: simulated_rpm - setpoint_rpm,
            simulated_plate_error: simulated_plate_rpm - setpoint_plate_rpm,
            duty_cycle_f64: duty_cycle,
            duty_cycle: DutyCycle::from(duty_cycle),
            duty_cycle_norm: (duty_cycle - f32::from(STOP_DUTY))
                / f32::from(MAX_POWER_DUTY - STOP_DUTY),
            time,
        }
    }
}
