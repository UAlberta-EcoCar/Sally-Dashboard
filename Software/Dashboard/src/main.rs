#![no_std]
#![no_main]
use core::cell::RefCell;
use dashboard::display_mod::display_task;
use dashboard::touch_mod::touch_task;
use defmt::*;
use embassy_embedded_hal::shared_bus::blocking::spi::SpiDeviceWithConfig;
use embassy_executor::Spawner;
use embassy_stm32::exti::ExtiInput;
use embassy_stm32::gpio::{Level, Output, Speed};
use embassy_stm32::mode::Async;
use embassy_stm32::spi::mode::Master;
use embassy_stm32::spi::{self, MODE_0, Spi};
use embassy_stm32::time::Hertz;
use embassy_stm32::{Config, bind_interrupts, dma, exti, interrupt, peripherals};
use embassy_sync::blocking_mutex::NoopMutex;
use embassy_time::Delay;
use embedded_hal_bus::spi::ExclusiveDevice;
use embedded_sdmmc::{SdCard, VolumeIdx, VolumeManager};
use mipidsi::Builder;
use mipidsi::interface::SpiInterface;
use mipidsi::models;
use mipidsi::options::Orientation;
use static_cell::StaticCell;
use xpt2046_async::Xpt2046Blocking;
use {defmt_rtt as _, panic_probe as _};

// SD Card Code taken from https://github.com/stm32-rs/stm32h7xx-hal/blob/master/examples/sdmmc_fat.rs#L74
// and https://crates.io/crates/embedded-sdmmc
// This is just a placeholder TimeSource. In a real world application
// one would probably use the RTC to provide time.
pub struct TimeSource;

impl embedded_sdmmc::TimeSource for TimeSource {
    fn get_timestamp(&self) -> embedded_sdmmc::Timestamp {
        embedded_sdmmc::Timestamp {
            year_since_1970: 0,
            zero_indexed_month: 0,
            zero_indexed_day: 0,
            hours: 0,
            minutes: 0,
            seconds: 0,
        }
    }
}

bind_interrupts!(
    pub struct Irqs {
        DMA1_CHANNEL3 => dma::InterruptHandler<peripherals::DMA1_CH3>;
        DMA2_CHANNEL3 => dma::InterruptHandler<peripherals::DMA2_CH3>;
        DMA2_CHANNEL1 => dma::InterruptHandler<peripherals::DMA2_CH1>;
        DMA2_CHANNEL2 => dma::InterruptHandler<peripherals::DMA2_CH2>;
        EXTI1 => exti::InterruptHandler<interrupt::typelevel::EXTI1>;
    }
);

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
    // SPI Peripherals
    let spi1_peri = peripherals.SPI1;
    let spi1_tx_dma = peripherals.DMA1_CH3;
    let spi1_rx_dma = peripherals.DMA2_CH3;
    let spi1_sck = peripherals.PA1; // A1
    let spi1_miso = peripherals.PA6; // A5
    let spi1_mosi = peripherals.PA7; // A6
    // LCD Display Peripherals
    let lcd_cs = peripherals.PA5; // A4
    let lcd_reset = peripherals.PA3; // A2
    let lcd_bright = peripherals.PA4; // A3, or connect directly to 3.3V
    let lcd_dc = peripherals.PA2; // A7
    // Touch Screen Peripherals
    let touch_cs = peripherals.PB0; // D3
    let touch_irq = peripherals.PB1; // D6
    let touch_exti = peripherals.EXTI1;
    // SD Card Peripherals
    // NOTE: The SD Card breakout board requires a 5V power supply, NOT 3.3V
    let spi3_peri = peripherals.SPI3;
    let spi3_tx_dma = peripherals.DMA2_CH2;
    let spi3_rx_dma = peripherals.DMA2_CH1;
    let spi3_sck = peripherals.PB3; // D13
    let spi3_miso = peripherals.PB4; // D12
    let spi3_mosi = peripherals.PB5; // D11
    let sd_cs = peripherals.PB6; // D5

    ////////////////////////////////
    // Initialize External Interrupt Buttons
    ////////////////////////////////
    // let btn1 = ExtiInput::new(peripherals.PA8, peripherals.EXTI8, Pull::Up);
    // let btn2 = ExtiInput::new(peripherals.PA9, peripherals.EXTI9, Pull::Up);

    ////////////////////////////////
    // Initialize SPI
    ////////////////////////////////
    // The LCD Screen can run up to 40 MHz
    let mut lcd_spi_config = spi::Config::default();
    lcd_spi_config.frequency = Hertz::mhz(10);
    lcd_spi_config.miso_pull = embassy_stm32::gpio::Pull::Up;
    lcd_spi_config.gpio_speed = Speed::VeryHigh;

    // The XPT2046 IC can only run at 2-2.5 MHz
    let mut touch_spi_config = lcd_spi_config.clone();
    touch_spi_config.frequency = Hertz::mhz(2);

    // Comment from: https://github.com/stm32-rs/stm32h7xx-hal/blob/master/examples/sdmmc_fat.rs#L74
    // On most development boards this can be increased up to 50MHz. We choose a
    // lower frequency here so that it should work even with flying leads
    // connected to a SD card breakout.
    let mut sd_spi_config = lcd_spi_config.clone();
    sd_spi_config.frequency = Hertz::khz(400);
    sd_spi_config.mode = MODE_0;

    let spi1 = Spi::new(
        spi1_peri,
        spi1_sck,
        spi1_mosi,
        spi1_miso,
        spi1_tx_dma,
        spi1_rx_dma,
        Irqs,
        lcd_spi_config,
    );
    // let spi3 = Spi::new(
    //     spi3_peri,
    //     spi3_sck,
    //     spi3_mosi,
    //     spi3_miso,
    //     spi3_tx_dma,
    //     spi3_rx_dma,
    //     Irqs,
    //     sd_spi_config,
    // );
    let mut spi3 = Spi::new_blocking(spi3_peri, spi3_sck, spi3_mosi, spi3_miso, sd_spi_config);

    static SPI_BUS_REF: StaticCell<NoopMutex<RefCell<Spi<'static, Async, Master>>>> =
        StaticCell::new();
    let spi_bus_ref = SPI_BUS_REF.init(NoopMutex::new(RefCell::new(spi1)));

    info!("Configured SPI Peripherals");

    ////////////////////////////////
    // Initialize LCD Screen Peripherals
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
    let lcd_spi = SpiDeviceWithConfig::new(spi_bus_ref, lcd_cs, lcd_spi_config);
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

    ////////////////////////////////
    // Initialize Touch Screen Peripherals
    ////////////////////////////////
    // https://crates.io/crates/xpt2046
    let xpt2046_cs = Output::new(touch_cs, Level::High, Speed::VeryHigh);
    let xpt2046_exti = ExtiInput::new(touch_irq, touch_exti, embassy_stm32::gpio::Pull::Up, Irqs);
    let xpt2046_spi = SpiDeviceWithConfig::new(spi_bus_ref, xpt2046_cs, touch_spi_config);
    let xpt2046 = Xpt2046Blocking::new(
        xpt2046_spi,
        xpt2046_exti,
        xpt2046_async::Orientation::Landscape,
    );
    info!("Configured XPT2046 Touch Screen IC");

    ////////////////////////////////
    // Initialize SD Card Peripherals
    ////////////////////////////////
    let sd_cs = Output::new(sd_cs, Level::High, Speed::VeryHigh);
    spi3.blocking_write(&[0xFFu8; 10]).unwrap();
    let sd_spi = ExclusiveDevice::new(spi3, sd_cs, Delay).unwrap();
    let sdcard = SdCard::new(sd_spi, Delay);
    // Get the card size (this also triggers card initialisation because it's not been done yet)
    match sdcard.num_bytes() {
        Ok(card_size) => {
            info!("SD Card size is {} bytes", card_size);
            // Now let's look for volumes (also known as partitions) on our block device.
            // To do this we need a Volume Manager. It will take ownership of the block device.
            let volume_mgr = VolumeManager::new(sdcard, TimeSource);
            // Try and access Volume 0 (i.e. the first partition).
            // The volume object holds information about the filesystem on that volume.
            let volume0 = volume_mgr.open_volume(VolumeIdx(0)).unwrap();
            info!("Volume 0: {:?}", volume0);
            // Open the root directory (mutably borrows from the volume).
            let root_dir = volume0.open_root_dir().unwrap();
            // Open a file called "MY_FILE.TXT" in the root directory
            // This mutably borrows the directory.
            info!("Opening File from SD Card");
            match root_dir.open_file_in_dir("MY_FILE.TXT", embedded_sdmmc::Mode::ReadOnly) {
                Ok(file) => {
                    // Print the contents of the file, assuming it's in ISO-8859-1 encoding
                    info!("Reading file contents from SD Card");
                    while !file.is_eof() {
                        let mut buffer = [0u8; 32];
                        let num_read = file.read(&mut buffer).unwrap();
                        for b in &buffer[0..num_read] {
                            println!("{}", *b as char);
                        }
                    }
                    file.close().unwrap();
                }
                Err(e) => {
                    error!("Error opening file: {}", e);
                }
            }
        }
        Err(e) => {
            error!("{}", e);
            error!("Could not get SD Card size!");
        }
    }

    // Spawn Tasks
    ////////////////////////////////
    info!("Spawning Tasks");
    spawner.spawn(display_task(display)).unwrap();
    spawner.spawn(touch_task(xpt2046)).unwrap();
}
