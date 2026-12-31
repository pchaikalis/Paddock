//! Notices double-clicks on the empty desktop, and the mouse on a taskbar that fades.
//!
//! On its own thread, because asking Explorer what is under the mouse can take a moment.

use super::{Notify, WM_DOUBLE_CLICK, desktop, fence_window::{cursor, message_cursor}, taskbar_theme};
use crate::desktop_state::ClickDetector;
use std::cell::{Cell, RefCell};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
use windows::Win32::UI::Input::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, w};

thread_local! {
    static WATCH: RefCell<Option<(ClickDetector, Notify)>> = const { RefCell::new(None) };
    static MOVED: Cell<Moved> = const { Cell::new(Moved::No) };
}

/// How long after a movement to look where the mouse is.
const LOOK_MS: u32 = 30;

/// `WM_INPUT` comes before the pointer has moved, so its place is right only a little later.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Moved {
    No,
    /// The timer runs.
    Waiting,
    /// And the mouse has moved again since.
    Again,
}

impl Moved {
    /// The mouse has moved. True: start the timer.
    fn on_input(&mut self) -> bool {
        let start = *self == Moved::No;
        *self = if start { Moved::Waiting } else { Moved::Again };
        start
    }

    /// The timer has come. True: stop it, as nothing has moved since the last time.
    fn on_timer(&mut self) -> bool {
        let stop = *self != Moved::Again;
        *self = if stop { Moved::No } else { Moved::Waiting };
        stop
    }
}

/// Posts `WM_DOUBLE_CLICK` for each one. Runs until the app ends.
pub fn start(notify: Notify) {
    let _ = std::thread::Builder::new().stack_size(128 * 1024).spawn(move || listen(notify));
}

fn listen(notify: Notify) -> Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let (dx, dy) = (GetSystemMetrics(SM_CXDOUBLECLK), GetSystemMetrics(SM_CYDOUBLECLK));
        WATCH.set(Some((ClickDetector::new(GetDoubleClickTime(), dx, dy), notify)));
        let inst = GetModuleHandleW(None)?;
        let class = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst.into(), lpszClassName: w!("PaddockMouse"), ..Default::default() };
        RegisterClassW(&class);
        let h = CreateWindowExW(
            WINDOW_EX_STYLE(0), w!("PaddockMouse"), None, WINDOW_STYLE(0), 0, 0, 0, 0,
            Some(HWND_MESSAGE), None, Some(inst.into()), None,
        )?;
        let mouse = RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, dwFlags: RIDEV_INPUTSINK, hwndTarget: h };
        RegisterRawInputDevices(&[mouse], size_of::<RAWINPUTDEVICE>() as u32)?;
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
        Ok(())
    }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_INPUT {
        let mut moved = MOVED.get();
        if taskbar_theme::wants_mouse() && moved.on_input() {
            unsafe { SetTimer(Some(h), 1, LOOK_MS, None) };
        }
        MOVED.set(moved);
    }
    if msg == WM_TIMER {
        let mut moved = MOVED.get();
        if moved.on_timer() {
            let _ = unsafe { KillTimer(Some(h), 1) };
        }
        MOVED.set(moved);
        let (x, y) = cursor();
        taskbar_theme::mouse_at(x, y);
    }
    if msg == WM_INPUT && left_button_down(lp) {
        let (x, y) = message_cursor();
        let empty = desktop::is_empty_desktop(x, y);
        let time = unsafe { GetMessageTime() } as u32;
        WATCH.with_borrow_mut(|w| {
            if let Some((clicks, notify)) = w
                && clicks.on_down(time, x, y, empty)
            {
                notify.post(WM_DOUBLE_CLICK, 0, 0);
            }
        });
    }
    unsafe { DefWindowProcW(h, msg, wp, lp) }
}

fn left_button_down(lp: LPARAM) -> bool {
    let mut raw = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    unsafe {
        let got = GetRawInputData(
            HRAWINPUT(lp.0 as *mut _), RID_INPUT, Some(&mut raw as *mut _ as *mut _), &mut size, size_of::<RAWINPUTHEADER>() as u32,
        );
        got != u32::MAX
            && raw.header.dwType == RIM_TYPEMOUSE.0
            && raw.data.mouse.Anonymous.Anonymous.usButtonFlags as u32 & RI_MOUSE_LEFT_BUTTON_DOWN != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_movement_is_always_looked_at_later() {
        let mut m = Moved::No;
        assert!(m.on_input());
        assert!(!m.on_input() && !m.on_input());
        // Something came while it waited: once more.
        assert!(!m.on_timer());
        assert!(m.on_timer());
        assert_eq!(m, Moved::No);
        assert!(m.on_input() && m.on_timer());
    }
}
