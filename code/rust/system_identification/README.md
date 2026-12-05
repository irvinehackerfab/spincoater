# System Identification
This is a program that you run after running quasistatic and dynamic motion profiles on the spincoater to get state-space information.

See [WPILib system identification](https://docs.wpilib.org/en/stable/docs/software/advanced-controls/system-identification/introduction.html) for more info.

Right now, you need to manually remove the CSV rows of outlier data before using the log file(s) in system identification.

The program prompts for three files:
- A quasistatic motion profile log file. This is the first log file emitted when you select system identification in [host_tui](../host_tui).
- A dynamic motion profile log file. This is the second log file emitted when you select system identification in [host_tui](../host_tui).
- A steady-state log file. This should only have data points from when the motor is at steady-state.
  You can obtain this by removing all of the CSV rows from the quasistatic log file in which the motor hasn't reached its setpoint.
