//! This module contains the functionality for computing the RPM using the [AS5600 potentiometer](https://web.archive.org/web/20261014012652/https://www.infineon.com/assets/row/public/documents/30/49/infineon-as5600-datasheet-en.pdf).

use esp_hal::time::Rate;

/// The maximum allowed SCL clock frequency is 1 MHz [(Figure 16)](https://web.archive.org/web/20261014012652/https://www.infineon.com/assets/row/public/documents/30/49/infineon-as5600-datasheet-en.pdf).
///
/// However, the ESP32 cannot go higher than [400 KHz](https://docs.espressif.com/projects/esp-idf/en/stable/esp32/api-reference/peripherals/i2c.html#introduction) without external pull-up resistors.
pub const MAX_I2C_FREQUENCY: Rate = Rate::from_khz(400);
