//! The Windows desktop: finding it, keeping fences on it, its icons and the monitors.
//! See docs/spike-results.md for why fences are owned by the desktop window.

use super::from_wide;
use crate::layout::{Monitor, Rect};
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PCWSTR, w};

/// Explorer's own "Show desktop icons" command.
const TOGGLE_ICONS: usize = 0x7402;
const ROLE_LIST_ITEM: i32 = 0x22;

#[derive(Clone, Copy)]
pub struct Desktop {
    pub host: HWND,
    pub view: HWND,
    pub list: HWND,
}

pub fn find_desktop() -> Option<Desktop> {
    unsafe extern "system" fn each(h: HWND, out: LPARAM) -> BOOL {
        unsafe {
            let Ok(view) = FindWindowExW(Some(h), None, w!("SHELLDLL_DefView"), None) else { return BOOL(1) };
            let Ok(list) = FindWindowExW(Some(view), None, w!("SysListView32"), None) else { return BOOL(1) };
            *(out.0 as *mut Option<Desktop>) = Some(Desktop { host: h, view, list });
            BOOL(0)
        }
    }
    let mut found: Option<Desktop> = None;
    // Stopping the enumeration early reports an error; `found` is the real answer.
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut found as *mut _ as isize));
    }
    found
}

/// Makes the desktop own a fence, which is what keeps it visible during Show Desktop.
pub fn attach(fence: HWND, d: &Desktop) {
    unsafe {
        SetWindowLongPtrW(fence, GWLP_HWNDPARENT, d.host.0 as isize);
    }
    place_above(fence, d);
}

fn above(h: HWND) -> HWND {
    unsafe { GetWindow(h, GW_HWNDPREV) }.unwrap_or_default()
}

fn place_above(fence: HWND, d: &Desktop) {
    let mut after = above(d.host);
    if after == fence {
        return;
    }
    if after.is_invalid() {
        after = HWND_TOP;
    }
    unsafe {
        let _ = SetWindowPos(fence, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
    }
}

/// Shows one fence above the others. Moves the others down, so it can never cover another program.
pub fn raise(fence: HWND, all: &[HWND]) {
    let Some(d) = find_desktop() else { return };
    for f in all.iter().filter(|f| **f != fence) {
        place_above(*f, &d);
    }
}

/// Puts the fences back directly above the desktop if any other window has got in between.
pub fn restack(fences: &[HWND]) {
    let Some(d) = find_desktop() else { return };
    let mut h = d.host;
    let in_place = fences.iter().all(|_| {
        h = above(h);
        fences.contains(&h)
    });
    if !in_place {
        for f in fences {
            place_above(*f, &d);
        }
    }
}

pub fn icons_visible(d: &Desktop) -> bool {
    unsafe { GetWindowLongPtrW(d.list, GWL_STYLE) as u32 & WS_VISIBLE.0 != 0 }
}

/// The command is a toggle, so the current state is read first. True if it is now as asked.
pub fn set_icons_visible(d: &Desktop, show: bool) -> bool {
    if icons_visible(d) != show {
        // With a timeout, so a hung Explorer cannot hang this app too.
        unsafe {
            SendMessageTimeoutW(d.view, WM_COMMAND, WPARAM(TOGGLE_ICONS), LPARAM(0), SMTO_ABORTIFHUNG, 2000, None);
        }
    }
    icons_visible(d) == show
}

static ICONS_HIDDEN: AtomicBool = AtomicBool::new(false);

/// Remembers, for `restore_icons`, whether this app has the icons hidden right now.
pub fn note_icons_hidden(hidden: bool) {
    ICONS_HIDDEN.store(hidden, Ordering::SeqCst);
}

/// Shows the icons again if this app hid them. Safe to call at any time, also while panicking.
pub fn restore_icons() -> bool {
    if !ICONS_HIDDEN.load(Ordering::SeqCst) {
        return true;
    }
    let ok = find_desktop().is_some_and(|d| set_icons_visible(&d, true));
    if ok {
        note_icons_hidden(false);
    }
    ok
}

/// True for the bare desktop: not an icon, a fence or any other window.
pub fn is_empty_desktop(x: i32, y: i32) -> bool {
    let Some(d) = find_desktop() else { return false };
    let p = POINT { x, y };
    unsafe {
        let h = WindowFromPoint(p);
        if h == d.host || h == d.view {
            return true;
        }
        if h != d.list {
            return false;
        }
        let (mut acc, mut child) = (None, VARIANT::default());
        if AccessibleObjectFromPoint(p, &mut acc, &mut child).is_err() {
            return false;
        }
        let Some(acc) = acc else { return false };
        let role = acc.get_accRole(&child).ok().and_then(|v| i32::try_from(&v).ok());
        role.is_some_and(|r| r != ROLE_LIST_ITEM)
    }
}

pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn each(h: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
        unsafe {
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            if !GetMonitorInfoW(h, &mut info as *mut _ as *mut MONITORINFO).as_bool() {
                return BOOL(1);
            }
            let (mut dpi, mut dpi_y) = (96, 96);
            let _ = GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
            // The interface name stays the same across restarts; \\.\DISPLAY1 does not.
            let mut dev = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
            const EDD_GET_DEVICE_INTERFACE_NAME: u32 = 1;
            let named = EnumDisplayDevicesW(PCWSTR(info.szDevice.as_ptr()), 0, &mut dev, EDD_GET_DEVICE_INTERFACE_NAME);
            let mut id = if named.as_bool() { from_wide(&dev.DeviceID) } else { String::new() };
            if id.is_empty() {
                id = from_wide(&info.szDevice);
            }
            let r = info.monitorInfo.rcWork;
            (*(out.0 as *mut Vec<Monitor>)).push(Monitor {
                id,
                work: Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top },
                dpi,
                primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
            });
            BOOL(1)
        }
    }
    let mut all = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut all as *mut _ as isize));
    }
    all
}
