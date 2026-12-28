//! Module for the Screen
//!
//! The [embedded_graphics](https://docs.rs/embedded-graphics/latest/embedded_graphics/) library
//! is used to render 2D graphics to the screen. Examples for how to use the library can be
//! found [here](https://docs.rs/embedded-graphics/latest/embedded_graphics/#shapes-and-text).
//!
//! The STM32G491KE has 512 Kbytes of Flash memory, and 112 Kbytes of SRAM. Because of the
//! low memory constraints, a framebuffer cannot be used.
//!
//! # How rendering works
//! The ILIxxxx IC drivers operate using commands and data. The command list can be found
//!  [here](https://www.displayfuture.com/Display/datasheet/controller/ILI9488.pdf#pages=140)
//!
//! What happens is the following:
//!
//! - A drawing window is prepared (with the 2 opposite corner coordinates), using three commands.
//!     - The [column address set](https://www.displayfuture.com/Display/datasheet/controller/ILI9488.pdf#pages=175)
//!     command.
//!     - The [page address set](https://www.displayfuture.com/Display/datasheet/controller/ILI9488.pdf#pages=177)
//!     command.
//!     - The [memory write](https://www.displayfuture.com/Display/datasheet/controller/ILI9488.pdf#pages=179)
//!     command begins the transmission of pixel data to the area defined by the column/page address set commands.
//! - The starting point for drawint is the top left corner of this window
//! - Every set of bytes received is intepreted as a pixel value in the current display format (Rgb565, Rgb565, etc.).
//! How pixels are formatted into bytes depends on the display format and interface type. More information can be
//! found in the [Display Data Format](https://www.displayfuture.com/Display/datasheet/controller/ILI9488.pdf#pages=119)
//! section of the ILI9488 datasheet.
//! - As soon as a pixel is received, an internal counter is incremented,
//!   and the next word will fill the next pixel (the adjacent on the right, or
//!   the first of the next row if the row ended)
//!
//! # Optimization Strategies
//! 1. The hardware is optimized for drawing rectangles. So prefer rendering rectangles over other shapes.
//! 1. If a text/gui element's state does not change between render frames, do not redraw it.
//! 1. Numbers that are rendered on each frame (e.g speed, temperature) should use the seven-segment display font.
//!  The reason for this is because the seven-segment font is rendered using multiple horizontal/veritcal lines
//! (rectangles), [source](https://github.com/embedded-graphics/eg-seven-segment/blob/master/src/segment.rs#L39).

use defmt::{error, info, trace};
use embassy_embedded_hal::shared_bus::blocking::spi::SpiDeviceWithConfig;
use embassy_stm32::spi::Spi;
use embassy_stm32::spi::mode::Master;
use embassy_stm32::{gpio::Output, mode::Async};
use embassy_sync::blocking_mutex::raw::NoopRawMutex;
use embassy_time::{Instant, Timer};
use embedded_graphics::draw_target::DrawTarget;
use embedded_graphics::image::{Image, ImageRawLE};
use embedded_graphics::primitives::{Circle, PrimitiveStyle, StyledDrawable};
use embedded_graphics::{
    Drawable,
    pixelcolor::Rgb565,
    prelude::{Point, RgbColor},
};
use mipidsi::{Display, interface::SpiInterface, models};

// use crate::eco_can::RelayState;
use crate::touch_mod::TOUCH_POINT;
// use crate::{
//     can_mod::RELAY_STATE,
//     mode::{
//         charging::render_charging_gui, init_charging::init_render_charging_gui,
//         init_running::init_render_running_gui, running::render_running_gui,
//         standby::render_standby_gui, startup::render_startup_gui,
//     },
// };

use embassy_time::Delay;
use embedded_hal_bus::spi::ExclusiveDevice;
use embedded_sdmmc::{File, SdCard, VolumeIdx, VolumeManager};
/// Type Alias for ILI9488 driver, the current display driver
///
// Display<DI, MODEL, RST
// pub type DisplayDevice = Display<
//     ExclusiveDevice<
//         SpiInterface<'static, Spi<'static, embassy_stm32::mode::Async>, Output<'static>>,
//         Output<'static>,
//         embedded_hal_bus::spi::NoDelay,
//     >,
//     ILI9488Rgb565,
//     Output<'static>,
// >;
pub type DisplayDevice = Display<
    SpiInterface<
        'static,
        SpiDeviceWithConfig<'static, NoopRawMutex, Spi<'static, Async, Master>, Output<'static>>,
        Output<'static>,
    >,
    models::ST7796,
    Output<'static>,
>;

pub type SDCardDevice =
    SdCard<ExclusiveDevice<Spi<'static, Async, Master>, Output<'static>, Delay>, Delay>;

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

pub const DISPLAY_WIDTH: u32 = 480;
pub const DISPLAY_HEIGHT: u32 = 320;
pub const CENTER_POINT: Point = Point::new(DISPLAY_WIDTH as i32 / 2, DISPLAY_HEIGHT as i32 / 2);

/// Responsible for rendering data to the display
#[embassy_executor::task]
pub async fn display_task(
    mut display: DisplayDevice, // _spi_bus: &'static RefCell<Spi<'static, Async>>,
    sd_card: SDCardDevice,
) {
    info!("Initializing LCD Screen");
    let start = Instant::now().as_millis();
    display.clear(Rgb565::BLUE).unwrap();
    let end = Instant::now().as_millis();
    info!("Full Screen Clear: {} ms", end - start);

    // let mut prev_relay_state = RelayState::RELAY_STRTP;

    // Always render default startup screen
    // render_startup_gui(&mut display);
    let mut volume_mgr = sd_card_init(sd_card).unwrap();
    sd_card_task(&mut display, &mut volume_mgr);

    loop {
        // let relay_state_lock = RELAY_STATE.lock().await;
        // let relay_state = relay_state_lock.clone();
        // drop(relay_state_lock);

        //         // Inialized display screen if switching relay state
        //         if prev_relay_state != relay_state {
        //             let _ = display.clear(Rgb565::BLACK);
        //
        //             match relay_state {
        //                 RelayState::RELAY_STRTP => render_startup_gui(&mut display),
        //                 RelayState::RELAY_CHRGE => init_render_charging_gui(&mut display),
        //                 RelayState::RELAY_STBY => render_standby_gui(&mut display, true).await,
        //                 RelayState::RELAY_RUN => init_render_running_gui(&mut display),
        //             }
        //             // Update previous relay state
        //             prev_relay_state = relay_state.clone();
        //         }
        //
        let frame_start = Instant::now().as_millis();
        //         // Update display with current relay state
        //         match relay_state {
        //             RelayState::RELAY_STRTP => (),
        //             RelayState::RELAY_CHRGE => render_charging_gui(&mut display).await,
        //             RelayState::RELAY_STBY => {
        //                 render_standby_gui(&mut display, false).await;
        //             }
        //             RelayState::RELAY_RUN => render_running_gui(&mut display).await,
        //         }

        // For testing touch screen accuracy
        info!("Rendering dots");
        let dot_style = PrimitiveStyle::with_fill(Rgb565::GREEN);
        let line_style = PrimitiveStyle::with_fill(Rgb565::RED);
        let dot1 = Circle::with_center(Point::new(50, 50), 5);
        let dot2 = Circle::with_center(Point::new(200, 200), 5);
        let dot3 = Circle::with_center(Point::new(300, 120), 5);

        dot1.draw_styled(&dot_style, &mut display).unwrap();
        dot2.draw_styled(&dot_style, &mut display).unwrap();
        dot3.draw_styled(&dot_style, &mut display).unwrap();

        // Test drawing points on display
        info!("Awaiting touch_point mutex");
        let mut touch_point = TOUCH_POINT.lock().await;
        if let Some(point) = *touch_point {
            info!("Drawing custom touch point");
            let dot = Circle::with_center(point, 10);
            dot.draw_styled(&line_style, &mut display).unwrap();
            *touch_point = None;
        }
        drop(touch_point);

        let frame_end = Instant::now().as_millis();
        trace!(
            "Display Health Check: Frame Rate = {} fps",
            (1000.0 / (frame_end - frame_start) as f32 + 0.5) as u32
        );
        Timer::after_millis(15).await;
    }
}

fn sd_card_init(sd_card: SDCardDevice) -> Option<VolumeManager<SDCardDevice, TimeSource>> {
    // Get the card size (this also triggers card initialisation because it's not been done yet)
    match sd_card.num_bytes() {
        Ok(card_size) => {
            info!("SD Card size is {} bytes", card_size);
            // Now let's look for volumes (also known as partitions) on our block device.
            // To do this we need a Volume Manager. It will take ownership of the block device.
            Some(VolumeManager::new(sd_card, TimeSource))
        }
        Err(e) => {
            error!("{}", e);
            error!("SD Card Initialization Failed");
            error!("Could not get SD Card size!");
            None
        }
    }
}

fn sd_card_task(
    display: &mut DisplayDevice,
    volume_mgr: &mut VolumeManager<SDCardDevice, TimeSource>,
) {
    // Try and access Volume 0 (i.e. the first partition).
    // The volume object holds information about the filesystem on that volume.
    let volume0 = volume_mgr.open_volume(VolumeIdx(0)).unwrap();
    info!("Volume 0: {:?}", volume0);
    // Open the root directory (mutably borrows from the volume).
    let root_dir = volume0.open_root_dir().unwrap();
    // Open a file called "MY_FILE.TXT" in the root directory
    // This mutably borrows the directory.
    let file_name = "CAT_PIC.RAW";
    info!("Opening File '{}' from SD Card", file_name);
    match root_dir.open_file_in_dir(file_name, embedded_sdmmc::Mode::ReadOnly) {
        Ok(file) => {
            // sd_card_read_txt_file(file);
            sd_card_render_raw_image(display, file);
        }
        Err(e) => {
            error!("Error opening file: {}", e);
        }
    }
}
fn sd_card_render_raw_image(
    display: &mut DisplayDevice,
    file: File<'_, SDCardDevice, TimeSource, 4, 4, 1>,
) {
    // Docs for rendering a raw image
    // https://docs.rs/embedded-graphics/latest/embedded_graphics/image/index.html
    //
    // Picture Size (cat_pic.raw): 414 x 320 (width x height)
    // RGB565 Format: 2 bytes/pixel
    // Size: 265 kB
    const IMAGE_WIDTH: usize = 414;
    const IMAGE_HEIGHT: usize = 320;
    const BYTES_PER_PIXEL: usize = 2; // uses RGB565 format
    const BUFFER_HEIGHT: usize = 4; // number of lines rendered per loop

    info!("Rendering Raw Image");
    let mut line_number = 0;

    while !file.is_eof() {
        let mut data_buffer = [0u8; IMAGE_WIDTH * BYTES_PER_PIXEL * BUFFER_HEIGHT];
        let _ = file.read(&mut data_buffer).unwrap();
        let raw_sub_img = ImageRawLE::<Rgb565>::new(&data_buffer, IMAGE_WIDTH as u32);
        let sub_img_pos = Point::new(0, line_number);

        let sub_img = Image::new(&raw_sub_img, sub_img_pos);
        sub_img.draw(display).unwrap();

        line_number += BUFFER_HEIGHT as i32;
    }
}
fn sd_card_read_txt_file(file: File<'_, SDCardDevice, TimeSource, 4, 4, 1>) {
    // Print the contents of the file, assuming it's in ISO-8859-1 encoding
    info!("Reading file contents from SD Card");
    while !file.is_eof() {
        let mut buffer = [0u8; 32];
        let num_read = file.read(&mut buffer).unwrap();
        info!("{} bytes read", num_read);
        info!("File Content: {}", &str::from_utf8(&buffer).unwrap());
    }
}
