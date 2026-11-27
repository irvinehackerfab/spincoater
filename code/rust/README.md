# Rust for Spin Coater
This is the workspace for device-agnostic libraries and [Rust](https://rust-lang.org/) programs that run on the host PC.

Programs that run on the spin coater's microcontrollers can be found in the [cross](./cross) folder.

To develop these programs, either [install Rust](https://rust-lang.org/tools/install/) or use the dev environment provided by and documented in [DEVELOPMENT.md](DEVELOPMENT.md).

# Configuring your editor
The [`editor_configurations`](editor_configurations) folder contains default configurations for various editors. To avoid conflicting with any configurations you may have, they have no effect until you move them out into [this](./) folder and add a `.` to the front of the name.

# Host TUI
This program allows you to control the spincoater in the terminal.
See [host_tui/README.md](host_tui/README.md) for more information.

# System Identification
This program allows you to get state-space information about your system, which can be used to better control the motor.
See [system_identification/README](system_identification/README.md) for more information.

# Simulator
This program allows you to simulate the spincoater and create a log file with similar data to a spincoater log file.
See [simulator/README.md](simulator/README.md) for more information.
