#![no_std]
#![no_main]
use core::cell::RefCell;
use critical_section::Mutex;
use dashboard::display_mod::display_task;
use defmt::*;
use embassy_executor::Spawner;
use embassy_stm32::Config;
use embassy_stm32::exti::ExtiInput;
use embassy_stm32::gpio::{Level, Output, Speed};
use embassy_stm32::mode::Async;
use embassy_stm32::spi::{self, Spi};
use embassy_stm32::time::Hertz;
use embassy_time::Delay;
use embedded_hal_bus::spi as spi_bus;
use mipidsi::Builder;
use mipidsi::interface::SpiInterface;
use mipidsi::models;
use mipidsi::options::Orientation;
use static_cell::StaticCell;
use {defmt_rtt as _, panic_probe as _};

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    ////////////////////////////////
    // Initialize Clock
    ////////////////////////////////
    let mut config = Config::default();
    {
        use embassy_stm32::rcc::*;
        config.rcc.pll = Some(Pll {
            source: PllSource::HSI,
            prediv: PllPreDiv::DIV1,
            mul: PllMul::MUL10,
            divp: None,
            divq: None,
            divr: Some(PllRDiv::DIV2), // Main system clock at 80 MHz
        });
        config.rcc.hsi = true;
        config.rcc.sys = Sysclk::PLL1_R;
    }
    let peripherals = embassy_stm32::init(config);

    ////////////////////////////////
    // Declare Periherals
    ////////////////////////////////
    // NucleoL432KC pin names in comments
    // Power LCD Display with 5V or 3.3V
    let spi_sck = peripherals.PA1; // A1
    let spi_miso = peripherals.PA6; // A5
    let spi_mosi = peripherals.PA7; // A6

    let lcd_cs = peripherals.PA5; // A4
    let lcd_reset = peripherals.PA3; // A2
    let lcd_bright = peripherals.PA4; // A3, or connect directly to 3.3V
    let lcd_dc = peripherals.PA2; // A7

    let touch_cs = peripherals.PB0; // D3
    let touch_irq = peripherals.PB1; // D6

    ////////////////////////////////
    // Initialize External Interrupt Buttons
    ////////////////////////////////
    // let btn1 = ExtiInput::new(peripherals.PA8, peripherals.EXTI8, Pull::Up);
    // let btn2 = ExtiInput::new(peripherals.PA9, peripherals.EXTI9, Pull::Up);

    ////////////////////////////////
    // Initialize SPI
    ////////////////////////////////
    let mut spi_config = spi::Config::default();
    spi_config.frequency = Hertz::mhz(40);
    spi_config.miso_pull = embassy_stm32::gpio::Pull::Up;
    spi_config.gpio_speed = Speed::VeryHigh;

    let spi1 = Spi::new(
        peripherals.SPI1,
        spi_sck,
        spi_mosi,
        spi_miso,
        peripherals.DMA1_CH3,
        peripherals.DMA2_CH3,
        spi_config,
    );

    info!("Configured SPI Peripherals");

    ////////////////////////////////
    // Initialize Touch Screen Peripherals
    ////////////////////////////////
    // https://crates.io/crates/xpt2046
    static SPI_BUS: StaticCell<Mutex<RefCell<Spi<'static, Async>>>> = StaticCell::new();
    // The SPI bus should only be accessed in one thread.
    let spi_bus = SPI_BUS.init(Mutex::new(RefCell::new(spi1)));
    // CS is Active Low
    let touch_cs = Output::new(touch_cs, Level::High, Speed::VeryHigh);
    let xpt2046_device = spi_bus::CriticalSectionDevice::new_no_delay(spi_bus, touch_cs);
    let xpt2046_int = ExtiInput::new(touch_irq, peripherals.EXTI1, embassy_stm32::gpio::Pull::Up);

    ////////////////////////////////
    // Initialize Screen Peripherals
    ////////////////////////////////
    let lcd_cs = Output::new(lcd_cs, Level::High, Speed::VeryHigh);
    let lcd_reset = Output::new(lcd_reset, Level::Low, Speed::VeryHigh);
    // Turn the LCD's backlight on indefinetly
    // Because the destructor resets the gpio pin's state, use mem::forget to drop the variable
    let _lcd_bright = Output::new(lcd_bright, Level::High, Speed::Medium);
    core::mem::forget(_lcd_bright);
    let lcd_dc = Output::new(lcd_dc, Level::Low, Speed::VeryHigh);
    let mut delay = Delay;

    // Turn on LCD Display
    static DISPLAY_BUFFER: StaticCell<[u8; 512]> = StaticCell::new();
    let spi_buffer = DISPLAY_BUFFER.init([0u8; 512]);
    let lcd_spi = spi_bus::CriticalSectionDevice::new_no_delay(spi_bus, lcd_cs).unwrap();
    let spi_interface = SpiInterface::new(lcd_spi, lcd_dc, spi_buffer);

    let display = Builder::new(models::ST7796, spi_interface)
        .reset_pin(lcd_reset)
        .color_order(mipidsi::options::ColorOrder::Bgr)
        .orientation(
            Orientation::new()
                .rotate(mipidsi::options::Rotation::Deg270)
                .flip_vertical(),
        )
        .init(&mut delay)
        .unwrap();
    info!("Configured ST7796S Display");

    ////////////////////////////////3
    // Spawn Tasks
    ////////////////////////////////
    info!("Spawning Tasks");
    spawner.spawn(display_task(display)).unwrap();
}
