#![no_std]
#![no_main]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those \
    holding buffers for the duration of a data transfer."
)]
#![deny(clippy::large_stack_frames)]

use defmt::{flush, info};
use embassy_executor::Spawner;
use embassy_sync::zerocopy_channel::Channel;
use embassy_time::Timer;
use esp_backtrace as _;
use esp_hal::{
    clock::CpuClock,
    gpio::{DriveStrength, Event, Input, InputConfig, Io, Level, Output, OutputConfig, Pull},
    mcpwm::{McPwm, PeripheralClockConfig, operator::PwmPinConfig, timer::PwmWorkingMode},
    timer::timg::TimerGroup,
    uart::{self, AtCmdConfig, DataBits, Parity, RxConfig, StopBits, Uart},
};
use esp_println as _;
use esp32::{
    SECOND_CORE_STACK,
    gpio::{
        encoder::manual::{ENCODER_STATE, detect_motor_revolutions},
        pwm::{FREQUENCY, PERIOD, PERIPHERAL_CLOCK_PRESCALER},
    },
    runners::{
        SETPOINTS,
        pc::{
            Runner,
            channel::{
                REQUEST_BUFFER, REQUEST_CHANNEL, RESPONSE_BUFFER, RESPONSE_CHANNEL,
                RESPONSE_SENDER_MUTEX, ResponseSenderMutex,
            },
            run_without_system,
            server::{
                READ_ACCUMULATOR, READ_BUFFER, SEND_BUFFER, ServerRx, ServerTx, run_server_rx,
            },
        },
    },
};
use libspincoater::{
    icd::{BAUD_RATE, McuMessage},
    pwm::STOP_DUTY,
};
use postcard::experimental::max_size::MaxSize;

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

    esp_alloc::heap_allocator!(#[esp_hal::ram(reclaimed)] size: 98768);

    let timg0 = TimerGroup::new(peripherals.TIMG0);
    esp_rtos::start(timg0.timer0, peripherals.FROM_CPU_INTR0);

    info!("Embassy initialized!");

    // ESC Workaround
    let _ = Output::new(
        peripherals.GPIO15,
        Level::High,
        OutputConfig::default().with_drive_strength(DriveStrength::_20mA),
    );

    // Run the encoder task/ISR on the second core so it doesn't block the program.
    esp_rtos::start_second_core(
        peripherals.CPU_CTRL,
        peripherals.FROM_CPU_INTR1,
        SECOND_CORE_STACK.take(),
        move || {
            // Required for using handling encoder edges in an interrupt handler
            let mut io = Io::new(peripherals.IO_MUX);
            io.set_interrupt_handler(detect_motor_revolutions);

            // Initialize encoder pin
            let mut encoder = Input::new(
                peripherals.GPIO27,
                InputConfig::default().with_pull(Pull::None),
            );

            // Get access to the encoder state used by `detect_motor_revolutions`
            ENCODER_STATE.with(|state| {
                // Start listening for encoder edges
                encoder.listen(Event::RisingEdge);
                // Place the pin in the encoder state
                state.set_pin(encoder);
            });
        },
    );

    // Initialize PWM
    let clock_cfg = PeripheralClockConfig::with_prescaler(PERIPHERAL_CLOCK_PRESCALER);
    let mut mcpwm = McPwm::new(peripherals.MCPWM0, clock_cfg);
    mcpwm.operator0.set_timer(&mcpwm.timer0);
    // connect operator0 to pin IO26:
    // https://docs.espressif.com/projects/esp-dev-kits/en/latest/esp32/esp32-devkitc/user_guide.html#j3
    let mut pwm_pin = mcpwm
        .operator0
        .with_pin_a(peripherals.GPIO26, PwmPinConfig::UP_ACTIVE_HIGH);
    // start timer with timestamp values in the range that we choose.
    let timer_clock_cfg = clock_cfg
        .timer_clock_with_frequency(PERIOD, PwmWorkingMode::Increase, FREQUENCY)
        .expect("Failed to create TimerClockConfig");
    mcpwm.timer0.start(timer_clock_cfg);
    pwm_pin.set_timestamp(STOP_DUTY);

    // Initialize vacuum pump pin
    let vacuum_pump_pin = Output::new(peripherals.GPIO17, Level::Low, OutputConfig::default());

    // Setup communication between tasks
    let request_channel = REQUEST_CHANNEL.init_with(|| Channel::new(REQUEST_BUFFER.take()));
    let (to_runner, from_server) = request_channel.split();
    let response_channel = RESPONSE_CHANNEL.init_with(|| Channel::new(RESPONSE_BUFFER.take()));
    let (to_server, from_runner) = response_channel.split();
    let to_server = RESPONSE_SENDER_MUTEX.init_with(|| ResponseSenderMutex::new(to_server));

    // Initialize the setpoint list with a starting setpoint of (0, 0).
    let setpoints = SETPOINTS.take();

    // Setup UART
    let rx_config = RxConfig::default()
        // POSTCARD_MAX_SIZE is less than what COBS actually serializes to,
        // but it's still a useful estimate that helps the internal implementation of `UartRx::read_async`.
        .with_fifo_full_threshold(McuMessage::POSTCARD_MAX_SIZE.try_into().unwrap_or(u16::MAX));
    let config = uart::Config::default()
        .with_baudrate(BAUD_RATE)
        .with_parity(Parity::None)
        .with_data_bits(DataBits::_8)
        .with_stop_bits(StopBits::_1)
        .with_rx(rx_config);
    let mut uart = Uart::new(peripherals.UART1, config)
        .expect("Failed to initialize UART")
        .into_async();
    // Telling UartRx what the last byte is guaranteed to be
    // also helps the internal implementation of `UartRx::read_async`.
    uart.set_at_cmd(AtCmdConfig::default().with_cmd_char(0));
    // Select pins based on the cargo feature
    cfg_select! {
        feature = "uart_over_adapter" => {
            uart = uart
                .with_tx(peripherals.GPIO23)
                .with_rx(peripherals.GPIO22);
        }
        _ => {
            info!("Taking control of the UART port. Please close RTT and open the host PC program.");
            // We have to wait for the print statement to arrive at `espflash`'s RTT monitor before taking control.
            flush();
            // Flush doesn't work with `esp-println` so we also have to wait.
            Timer::after_millis(100).await;
            uart = uart
                .with_tx(peripherals.GPIO1)
                .with_rx(peripherals.GPIO3);
        }
    }
    let (rx, tx) = uart.split();
    let server_rx = ServerRx::new(
        rx,
        READ_BUFFER.take(),
        READ_ACCUMULATOR.take(),
        to_runner,
        &*to_server,
        vacuum_pump_pin,
    );
    spawner.spawn(
        run_server_rx(server_rx)
            .unwrap_or_else(|_| unreachable!("The server RX task is not running")),
    );
    let mut server_tx = ServerTx::new(tx, SEND_BUFFER.take(), from_runner);

    // Setup runner
    let runner = Runner::new(setpoints, pwm_pin, from_server, &*to_server, ());
    spawner.spawn(
        run_without_system(runner)
            .unwrap_or_else(|_| unreachable!("The runner task is not running")),
    );

    server_tx.send_messages().await;
}
