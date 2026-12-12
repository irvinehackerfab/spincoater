#![no_std]
#![no_main]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those \
    holding buffers for the duration of a data transfer."
)]
#![deny(clippy::large_stack_frames)]

use as5600::As5600;
use defmt::info;
use embassy_executor::Spawner;
use esp_backtrace as _;
use esp_bootloader_esp_idf::RECLAIMED_MEMORY_SIZE;
use esp_hal::{
    clock::CpuClock,
    i2c::master::{Config, I2c},
    timer::timg::TimerGroup,
};
use esp32::gpio::encoder::potentiometer::MAX_I2C_FREQUENCY;

// This creates a default app-descriptor required by the esp-idf bootloader.
// For more information see: <https://docs.espressif.com/projects/esp-idf/en/stable/esp32/api-reference/system/app_image_format.html#application-description>
esp_bootloader_esp_idf::esp_app_desc!();

#[allow(
    clippy::large_stack_frames,
    reason = "main is the only place you should be allowed to allocate large buffers."
)]
#[esp_rtos::main]
async fn main(spawner: Spawner) -> ! {
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);
    esp_log::init_uart!(peripherals);

    // The following pins are used to bootstrap the chip. They are available
    // for use, but check the datasheet of the module for more information on them.
    // - GPIO0
    // - GPIO2
    // - GPIO5
    // - GPIO12
    // - GPIO15
    // These GPIO pins are in use by some feature of the module and should not be used.
    let _ = peripherals.GPIO6;
    let _ = peripherals.GPIO7;
    let _ = peripherals.GPIO8;
    let _ = peripherals.GPIO9;
    let _ = peripherals.GPIO10;
    let _ = peripherals.GPIO11;
    let _ = peripherals.GPIO16;
    let _ = peripherals.GPIO20;

    esp_alloc::heap_allocator!(#[esp_hal::ram(reclaimed)] size: RECLAIMED_MEMORY_SIZE);

    let timg0 = TimerGroup::new(peripherals.TIMG0);
    esp_rtos::start(timg0.timer0);

    info!("Embassy initialized!");

    // Initialize I2C
    let i2c_config = Config::default().with_frequency(MAX_I2C_FREQUENCY);
    // Note: Do not use async for I2C because potentiometer transactions are extremely short
    // and async has a small overhead.
    // https://docs.espressif.com/projects/rust/esp-hal/1.2.0/esp32/esp_hal/struct.Async.html
    let i2c = I2c::new(peripherals.I2C0, i2c_config)
        .unwrap_or_else(|_| unreachable!("The frequency is valid and no timeout is set."))
        .with_sda(peripherals.GPIO4)
        .with_scl(peripherals.GPIO21);
    let mut potentiometer = As5600::new(i2c);

    loop {
        let angle = f32::from(potentiometer.angle().expect("I2C should work")) / 4095. * 360.;
        let agc = potentiometer
            .automatic_gain_control()
            .expect("I2C should work")
            .checked_signed_diff(64)
            .expect("0-64=-64");
        info!("Angle: {}. agc: {}", angle, agc);
    }
}
