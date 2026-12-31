//! The steps of a movement: a message to the main window for each frame of the screen, from a
//! thread that exists only while something moves.

use super::{Notify, WM_STEP};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::BOOL;

/// A step was asked for and is not done yet. More would only pile up.
static WAITING: AtomicBool = AtomicBool::new(false);

pub struct Steps {
    stop: Arc<AtomicBool>,
}

impl Steps {
    pub fn start(notify: Notify) -> Option<Steps> {
        let stop = Arc::new(AtomicBool::new(false));
        let ended = stop.clone();
        WAITING.store(false, Ordering::Relaxed);
        std::thread::Builder::new().stack_size(64 * 1024).spawn(move || {
            while !ended.load(Ordering::Relaxed) {
                next_frame();
                if !ended.load(Ordering::Relaxed) && !WAITING.swap(true, Ordering::Relaxed) {
                    notify.post(WM_STEP, 0, 0);
                }
            }
        }).ok()?;
        Some(Steps { stop })
    }
}

impl Drop for Steps {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// The next step may come.
pub fn handled() {
    WAITING.store(false, Ordering::Relaxed);
}

/// Waits until the screen has shown a frame, or about as long if Windows does not say.
pub fn next_frame() {
    let start = Instant::now();
    if unsafe { DwmFlush() }.is_err() {
        std::thread::sleep(Duration::from_millis(16));
    } else if start.elapsed() < Duration::from_millis(1) {
        // The frame was almost over. If Windows never waits, this keeps us from spinning.
        std::thread::sleep(Duration::from_millis(3));
    }
}

/// "Animation effects" is on in Windows, and nobody watches over a slow remote connection.
pub fn windows_animates() -> bool {
    let mut on = BOOL(1);
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut on).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        on.as_bool() && GetSystemMetrics(SM_REMOTESESSION) == 0
    }
}
