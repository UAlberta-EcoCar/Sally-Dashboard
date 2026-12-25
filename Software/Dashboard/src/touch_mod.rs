use defmt::{error, info};
use embassy_stm32::spi::mode::Master;
use embassy_time::{Delay, Timer};
use embedded_graphics::geometry::Point;
use xpt2046_async::Xpt2046Blocking;

use embassy_embedded_hal::shared_bus::blocking::spi::SpiDeviceWithConfig;
use embassy_stm32::exti::ExtiInput;
use embassy_stm32::spi::Spi;
use embassy_stm32::{gpio::Output, mode::Async};
use embassy_sync::blocking_mutex::raw::NoopRawMutex;

use embassy_sync::{blocking_mutex::raw::ThreadModeRawMutex, mutex::Mutex};

pub type TouchDevice = Xpt2046Blocking<
    SpiDeviceWithConfig<'static, NoopRawMutex, Spi<'static, Async, Master>, Output<'static>>,
    ExtiInput<'static, Async>,
>;

pub static TOUCH_POINT: Mutex<ThreadModeRawMutex, Option<Point>> = Mutex::new(None);

#[embassy_executor::task]
pub async fn touch_task(mut touch_device: TouchDevice) {
    let mut touch_delay = Delay;
    if let Err(_) = touch_device.init(&mut touch_delay).await {
        error!("TouchScreen Init Error");
    } else {
        info!("TouchScreen Initialization Successful!")
    }
    loop {
        if let Err(_) = touch_device.run().await {
            error!("TouchScreen Bus Error");
        }
        if !touch_device.is_touched() {
            info!("TouchScreen is not touched");
            continue;
        }
        let touch_point = touch_device.get_touch_point();
        let screen_point = touch_point_to_screen_point(touch_point);
        info!("Touch Screen touched at {:?}", &screen_point);

        let mut point = TOUCH_POINT.lock().await;
        *point = Some(screen_point);
        drop(point);

        Timer::after_millis(5).await;
    }
}

fn touch_point_to_screen_point(touch_point: Point) -> Point {
    let (x_raw, y_raw) = (touch_point.x as f32, touch_point.y as f32);
    // Calibration Parameters calculated using calibration.py
    // Math taken from:
    // https://zbotic.in/touchscreen-calibration-for-tft-resistive-touch-xpt2046-guide/
    const ALPHA_X: f32 = 0.2487711305598849;
    const BETA_X: f32 = 0.002997242536866083;
    const DELTA_X: f32 = -25.710346481237245;
    const ALPHA_Y: f32 = 0.0032969667905526916;
    const BETA_Y: f32 = 0.162690324901091;
    const DELTA_Y: f32 = -9.557607001558566;

    let x_cal = ALPHA_X * x_raw + BETA_X * y_raw + DELTA_X;
    let y_cal = ALPHA_Y * x_raw + BETA_Y * y_raw + DELTA_Y;

    Point::new(x_cal as i32, y_cal as i32)
}
