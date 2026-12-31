//! Everything that talks to Windows. Kept thin: decisions live in the plain modules.

pub mod app;
pub mod customize_window;
pub mod desktop;
pub mod drop_target;
pub mod editor;
pub mod fence_window;
pub mod folders;
pub mod helper;
pub mod item_menu;
pub mod mouse;
pub mod overlay;
pub mod paint;
pub mod registry;
pub mod relocate;
pub mod settings_window;
pub mod start_menu;
pub mod steps;
pub mod taskbar;
pub mod taskbar_theme;
pub mod tray;
pub mod ui;
pub mod uninstall;
pub mod veil;
pub mod watcher;
pub mod worker;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_TRAY: u32 = WM_APP + 1;
/// A worker thread has put a result in the queue.
pub const WM_DONE: u32 = WM_APP + 2;
/// wparam: fence id; lparam: 1 if the folder can no longer be watched.
pub const WM_WATCH: u32 = WM_APP + 3;
/// Someone double-clicked the empty desktop.
pub const WM_DOUBLE_CLICK: u32 = WM_APP + 6;
/// wparam: a `desktop_menu::Action`, from another copy of the program.
pub const WM_ACTION: u32 = WM_APP + 7;
/// Time to draw what moves a little further.
pub const WM_STEP: u32 = WM_APP + 9;
/// wparam: a folder window that has come to the front, or to a monitor with other scaling; 0: one went to the back.
pub const WM_FOLDER: u32 = WM_APP + 10;

/// A window handle that may be handed to other threads, only to post messages to it.
#[derive(Clone, Copy)]
pub struct Notify(isize);

impl Notify {
    pub fn new(h: HWND) -> Self {
        Notify(h.0 as isize)
    }

    pub fn post(self, msg: u32, wp: usize, lp: isize) {
        unsafe {
            let _ = PostMessageW(Some(HWND(self.0 as *mut _)), msg, WPARAM(wp), LPARAM(lp));
        }
    }
}

/// An owned 32-bit bitmap with premultiplied alpha.
pub struct Bitmap {
    handle: HBITMAP,
    pub px: i32,
}

// GDI bitmaps belong to the process, not to a thread, and this is the only owner.
unsafe impl Send for Bitmap {}

impl Bitmap {
    /// `bgra` holds px * px pixels, top row first.
    pub fn from_bgra(px: i32, bgra: &[u8]) -> Option<Bitmap> {
        if bgra.len() != (px * px * 4) as usize {
            return None;
        }
        let (handle, bits) = new_dib(px, px)?;
        unsafe { std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits, bgra.len()) };
        Some(Bitmap { handle, px })
    }

    pub fn handle(&self) -> HBITMAP {
        self.handle
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.handle.into());
        }
    }
}

/// A zeroed top-down 32-bit bitmap and a pointer to its w * h * 4 bytes.
pub fn new_dib(w: i32, h: i32) -> Option<(HBITMAP, *mut u8)> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    let handle = unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) }.ok()?;
    if bits.is_null() { None } else { Some((handle, bits as *mut u8)) }
}

/// Null-terminated UTF-16.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Copies into a fixed Windows string field, cutting it if needed and always ending with a null.
pub fn copy_wide(dst: &mut [u16], s: &str) {
    let room = dst.len() - 1;
    let mut n = 0;
    for (d, c) in dst[..room].iter_mut().zip(s.encode_utf16()) {
        *d = c;
        n += 1;
    }
    dst[n] = 0;
}

pub fn from_wide(s: &[u16]) -> String {
    let end = s.iter().position(|c| *c == 0).unwrap_or(s.len());
    String::from_utf16_lossy(&s[..end])
}

/// The point in a mouse message's lparam.
pub fn point(lp: LPARAM) -> (i32, i32) {
    (lp.0 as i16 as i32, (lp.0 >> 16) as i16 as i32)
}
