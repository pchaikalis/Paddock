//! What the themes of the taskbar and of the Start menu have in common: click-through windows that
//! are drawn on, or that show what is behind them blurred.

use super::{from_wide, ui};
use crate::taskbar::Theme;
use std::cell::Cell;
use std::sync::OnceLock;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, PWSTR, Result, s, w};

pub const CLASS: PCWSTR = w!("PaddockTheme");

pub const STAY: SET_WINDOW_POS_FLAGS = SET_WINDOW_POS_FLAGS(SWP_NOMOVE.0 | SWP_NOSIZE.0 | SWP_NOACTIVATE.0 | SWP_NOOWNERZORDER.0);

thread_local! {
    /// Gets the messages this file does not know, of all such windows of this thread. True: it was for it.
    pub static MORE: Cell<fn(u32, WPARAM) -> bool> = const { Cell::new(|_, _| false) };
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ if MORE.get()(msg, wp) => LRESULT(0),
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

/// Hidden at first. With an owner it is a drawing, otherwise one to be blurred.
pub fn make(owner: Option<HWND>, topmost: bool) -> Result<HWND> {
    unsafe {
        let inst = GetModuleHandleW(None)?;
        // Fails if it is there already.
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst.into(), lpszClassName: CLASS, hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0), ..Default::default() });
        let mut ex = WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_LAYERED;
        if topmost {
            ex |= WS_EX_TOPMOST;
        }
        CreateWindowExW(ex, CLASS, None, WS_POPUP, 0, 0, 1, 1, owner, None, Some(inst.into()), None)
    }
}

/// Whether Windows can show what is behind a window blurred.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Blur {
    Yes,
    /// Transparency effects are off, or high contrast is on.
    Off,
    Refused,
}

#[repr(C)]
struct Accent {
    state: i32,
    flags: i32,
    /// ABGR.
    tint: u32,
    animation: i32,
}

#[repr(C)]
struct Attribute {
    which: i32,
    data: *mut Accent,
    size: usize,
}

/// Not documented by Microsoft, so it may be missing or refuse. Only for our own windows.
pub fn set_blur(h: HWND, dark: bool) -> bool {
    let mut a = Accent { state: 4, flags: 0, tint: if dark { 0x4030_2830 } else { 0x40F0_F0F0 }, animation: 0 };
    let mut what = Attribute { which: 19, data: &mut a, size: size_of::<Accent>() };
    unsafe {
        let Some(f) = GetModuleHandleW(w!("user32.dll")).ok().and_then(|m| GetProcAddress(m, s!("SetWindowCompositionAttribute"))) else { return false };
        let f = std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn(HWND, *mut Attribute) -> i32>(f);
        f(h, &mut what) != 0
    }
}

pub fn blur() -> Blur {
    static WORKS: OnceLock<bool> = OnceLock::new();
    let works = || {
        let Ok(h) = make(None, false) else { return false };
        let works = set_blur(h, true);
        unsafe {
            let _ = DestroyWindow(h);
        }
        works
    };
    if !ui::transparency() {
        Blur::Off
    } else if *WORKS.get_or_init(works) {
        Blur::Yes
    } else {
        Blur::Refused
    }
}

/// Asks Windows only if the theme needs it.
pub fn blur_for(theme: Theme) -> Blur {
    if matches!(theme, Theme::Frosted | Theme::Liquid) { blur() } else { Blur::Yes }
}

/// 1: none, 3: small, 2: normal. The only ones Windows has for a blurred window. It gets no border.
pub fn corners(h: HWND, preference: i32) {
    let none = 0xFFFF_FFFEu32;
    unsafe {
        let _ = DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR, (&raw const none).cast(), 4);
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const preference).cast(), 4);
    }
}

pub fn strength(percent: u32) -> u8 {
    (255 * percent.min(100) / 100) as u8
}

pub fn program_of(h: HWND) -> String {
    let mut pid = 0;
    let (mut name, mut n) = ([0u16; 260], 260);
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut pid));
        if let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            let _ = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(name.as_mut_ptr()), &mut n);
            let _ = CloseHandle(p);
        }
    }
    from_wide(&name).rsplit('\\').next().unwrap_or_default().to_owned()
}

/// Notices from Windows, on the thread that asked for them.
pub struct Hook(HWINEVENTHOOK);

impl Hook {
    /// 0: from all programs, or all threads of one.
    pub fn new(to: unsafe extern "system" fn(HWINEVENTHOOK, u32, HWND, i32, i32, u32, u32), event: u32, pid: u32, thread: u32) -> Hook {
        Hook(unsafe { SetWinEventHook(event, event, None, Some(to), pid, thread, WINEVENT_OUTOFCONTEXT) })
    }
}

impl Drop for Hook {
    fn drop(&mut self) {
        unsafe {
            let _ = UnhookWinEvent(self.0);
        }
    }
}

/// All such windows of this program.
#[cfg(test)]
pub fn ours() -> Vec<HWND> {
    let (mut all, mut last) = (Vec::new(), None);
    while let Ok(h) = unsafe { FindWindowExW(None, last, CLASS, None) } {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
        if pid == std::process::id() {
            all.push(h);
        }
        last = Some(h);
    }
    all
}
