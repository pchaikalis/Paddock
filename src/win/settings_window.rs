//! The settings window: an ordinary window with standard controls, gone from memory when closed.

use super::{app, from_wide, tray, wide};
use crate::layout::scale;
use crate::model::{HIDE_PERCENT, HIDE_SECS};
use std::cell::{Cell, RefCell};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetActiveWindow, GetFocus, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result, w};

/// One setting the user has just changed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Change {
    DoubleClick(bool),
    ClassicMenu(bool),
    DesktopMenu(bool),
    ReplaceIcons(bool),
    Autostart(bool),
    AutoHide(bool),
    Seconds(u32),
    Percent(u32),
    AutoCollapse(bool),
    MoveItems(bool),
}

/// What the window shows: always the real state, not what was asked for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Values {
    pub double_click: bool,
    pub classic_menu: bool,
    pub desktop_menu: bool,
    pub replace_icons: bool,
    pub autostart: bool,
    pub auto_hide: bool,
    pub seconds: u32,
    pub percent: u32,
    pub auto_collapse: bool,
    pub move_items: bool,
}

const CLASS: PCWSTR = w!("PaddockSettings");
/// Client size at 96 DPI.
const SIZE: (i32, i32) = (430, 302);

/// SS_ETCHEDHORZ, which the `windows` crate lacks here.
const LINE: u32 = 0x10;
const SECONDS: i32 = 201;
const PERCENT: i32 = 202;

type Make = fn(bool) -> Change;

/// Control id, distance from the top, label, change.
const BOXES: [(i32, i32, &str, Make); 8] = [
    (101, 14, "Double-click the desktop to hide icons and fences", Change::DoubleClick),
    (102, 40, "Classic right-click menu", Change::ClassicMenu),
    (103, 66, "\u{201C}New fence\u{201D} and \u{201C}New portal\u{201D} in the desktop's right-click menu", Change::DesktopMenu),
    (104, 92, "Replace all desktop icons", Change::ReplaceIcons),
    (105, 118, "Start with Windows", Change::Autostart),
    (108, 144, "Move desktop items into fences, and back when Paddock closes", Change::MoveItems),
    (106, 184, "Auto hide: dim fences while the mouse is elsewhere", Change::AutoHide),
    (107, 264, "Auto collapse: show only the title until the mouse is on a fence", Change::AutoCollapse),
];

thread_local! {
    static WINDOW: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
    static FONT: Cell<HFONT> = const { Cell::new(HFONT(std::ptr::null_mut())) };
    /// The control that had the keyboard when the window was last in front.
    static FOCUS: Cell<i32> = const { Cell::new(0) };
    static SHOWN: RefCell<Option<Values>> = const { RefCell::new(None) };
    /// The program itself is filling in the controls.
    static FILLING: Cell<bool> = const { Cell::new(false) };
}

/// Opens the window, or brings the open one forward.
pub fn open(v: &Values) {
    if WINDOW.get().is_invalid() && create().is_err() {
        return;
    }
    show(v);
    unsafe {
        let _ = ShowWindow(WINDOW.get(), SW_SHOWNORMAL);
        let _ = SetForegroundWindow(WINDOW.get());
    }
}

/// Like the window's own close button: a number just typed still counts.
pub fn close() {
    let h = WINDOW.get();
    if !h.is_invalid() {
        unsafe { SendMessageW(h, WM_CLOSE, None, None) };
    }
}

/// The window, if the user is working in it. Only on the thread that made it.
pub fn active() -> Option<HWND> {
    Some(WINDOW.get()).filter(|h| !h.is_invalid() && *h == unsafe { GetActiveWindow() })
}

/// Tab, Space and Esc work through this. True if the message is dealt with.
pub fn is_dialog_message(msg: &MSG) -> bool {
    let h = WINDOW.get();
    !h.is_invalid() && unsafe { IsDialogMessageW(h, msg) }.as_bool()
}

/// Puts the real values into an open window.
pub fn show(v: &Values) {
    let h = WINDOW.get();
    if h.is_invalid() {
        return;
    }
    let before = SHOWN.replace(Some(*v));
    FILLING.set(true);
    let states = [v.double_click, v.classic_menu, v.desktop_menu, v.replace_icons, v.autostart, v.move_items, v.auto_hide, v.auto_collapse];
    unsafe {
        for ((id, ..), on) in BOXES.iter().zip(states) {
            let _ = CheckDlgButton(h, *id, if on { BST_CHECKED } else { BST_UNCHECKED });
        }
        // Only a changed number is written, so the caret stays where the user is typing.
        for (id, new, old) in [(SECONDS, v.seconds, before.map(|b| b.seconds)), (PERCENT, v.percent, before.map(|b| b.percent))] {
            if old != Some(new) && number(h, id) != new.to_string() {
                let _ = SetDlgItemInt(h, id, new, false);
            }
            if let Ok(c) = GetDlgItem(Some(h), id) {
                let _ = EnableWindow(c, v.auto_hide);
            }
            if let Ok(c) = GetDlgItem(Some(h), id + 100) {
                let _ = EnableWindow(c, v.auto_hide);
            }
        }
    }
    FILLING.set(false);
}

fn create() -> Result<()> {
    unsafe {
        let _ = InitCommonControlsEx(&INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_UPDOWN_CLASS });
        let inst = GetModuleHandleW(None)?;
        let mut known = WNDCLASSW::default();
        if GetClassInfoW(Some(inst.into()), CLASS, &mut known).is_err() {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: inst.into(),
                lpszClassName: CLASS,
                hIcon: tray::make_icon(),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
                ..Default::default()
            });
        }
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        // On the monitor in use first, because its scaling decides the size.
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
        let h = CreateWindowExW(
            WS_EX_CONTROLPARENT, CLASS, w!("Paddock settings"), style, p.x, p.y, 10, 10, None, None, Some(inst.into()), None,
        )?;
        WINDOW.set(h);
        FOCUS.set(BOXES[0].0);
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mut m);
        let dpi = GetDpiForWindow(h);
        let mut r = RECT { left: 0, top: 0, right: scale(SIZE.0, dpi), bottom: scale(SIZE.1, dpi) };
        let _ = AdjustWindowRectExForDpi(&mut r, style, false, WS_EX_CONTROLPARENT, dpi);
        let (cx, cy) = (r.right - r.left, r.bottom - r.top);
        let work = m.rcWork;
        let (x, y) = ((work.left + work.right - cx) / 2, (work.top + work.bottom - cy) / 2);
        let _ = SetWindowPos(h, None, x, y, cx, cy, SWP_NOZORDER | SWP_NOACTIVATE);
        fill(h)
    }
}

/// Makes all controls for the window's scaling, replacing earlier ones.
fn fill(h: HWND) -> Result<()> {
    unsafe {
        while let Ok(c) = GetWindow(h, GW_CHILD) {
            DestroyWindow(c)?;
        }
        let dpi = GetDpiForWindow(h);
        let mut m = NONCLIENTMETRICSW { cbSize: size_of::<NONCLIENTMETRICSW>() as u32, ..Default::default() };
        let _ = SystemParametersInfoForDpi(SPI_GETNONCLIENTMETRICS.0, m.cbSize, Some(&mut m as *mut _ as *mut _), 0, dpi);
        let font = CreateFontIndirectW(&m.lfMessageFont);
        let old = FONT.replace(font);
        if !old.is_invalid() {
            let _ = DeleteObject(old.into());
        }
        let inst = GetModuleHandleW(None)?;
        let add = |class: PCWSTR, text: &str, style: u32, (x, y, w, height): (i32, i32, i32, i32), id: i32| -> Result<HWND> {
            let s = |n| scale(n, dpi);
            let ex = if class == WC_EDITW { WS_EX_CLIENTEDGE } else { WINDOW_EX_STYLE(0) };
            let c = CreateWindowExW(
                ex, class, PCWSTR(wide(text).as_ptr()), WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style),
                s(x), s(y), s(w), s(height), Some(h), Some(HMENU(id as usize as *mut _)), Some(inst.into()), None,
            )?;
            SendMessageW(c, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(0)));
            Ok(c)
        };
        let tab = WS_TABSTOP.0;
        for (id, y, label, _) in BOXES {
            // Created in the order of the Tab key.
            if id == 107 {
                add(WC_STATICW, "Dim after", 0, (34, 216, 60, 20), -1)?;
                let e = add(WC_EDITW, "", tab | (ES_NUMBER | ES_RIGHT) as u32, (96, 213, 60, 23), SECONDS)?;
                spin(&add, e, SECONDS, HIDE_SECS)?;
                add(WC_STATICW, "seconds, to", 0, (164, 216, 68, 20), -1)?;
                let e = add(WC_EDITW, "", tab | (ES_NUMBER | ES_RIGHT) as u32, (234, 213, 60, 23), PERCENT)?;
                spin(&add, e, PERCENT, HIDE_PERCENT)?;
                add(WC_STATICW, "% of normal", 0, (302, 216, 100, 20), -1)?;
                add(WC_STATICW, "", LINE, (14, 252, SIZE.0 - 28, 2), -1)?;
            } else if id == 106 {
                add(WC_STATICW, "", LINE, (14, 173, SIZE.0 - 28, 2), -1)?;
            }
            add(WC_BUTTONW, label, tab | BS_AUTOCHECKBOX as u32, (14, y, SIZE.0 - 28, 22), id)?;
        }
    }
    Ok(())
}

type Add<'a> = &'a dyn Fn(PCWSTR, &str, u32, (i32, i32, i32, i32), i32) -> Result<HWND>;

/// The little arrows at a number field.
fn spin(add: Add, edit: HWND, id: i32, (min, max): (u32, u32)) -> Result<()> {
    let style = UDS_SETBUDDYINT | UDS_ALIGNRIGHT | UDS_ARROWKEYS | UDS_NOTHOUSANDS;
    let c = add(UPDOWN_CLASSW, "", style, (0, 0, 0, 0), id + 100)?;
    unsafe {
        SendMessageW(c, UDM_SETBUDDY, Some(WPARAM(edit.0 as usize)), None);
        SendMessageW(c, UDM_SETRANGE32, Some(WPARAM(min as usize)), Some(LPARAM(max as isize)));
        SendMessageW(edit, EM_SETLIMITTEXT, Some(WPARAM(3)), None);
    }
    Ok(())
}

fn number(h: HWND, id: i32) -> String {
    let mut b = [0u16; 16];
    unsafe { GetDlgItemTextW(h, id, &mut b) };
    from_wide(&b)
}

/// None if it is not a number at all.
fn typed_number(text: &str, min: u32, max: u32) -> Option<u32> {
    let text = text.trim();
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(text.parse().unwrap_or(max).clamp(min, max))
}

/// While typing, only a number that is fine as it stands counts.
fn finished_number(text: &str, min: u32, max: u32) -> Option<u32> {
    text.trim().parse().ok().filter(|n| (min..=max).contains(n))
}

/// Applies a number field. `done`: the user has left it, so a bad entry is put right.
fn take_number(h: HWND, id: i32, done: bool) {
    let Some(shown) = SHOWN.with_borrow(|s| *s) else { return };
    let (limits, old, change): (_, _, fn(u32) -> Change) = match id {
        SECONDS => (HIDE_SECS, shown.seconds, Change::Seconds),
        _ => (HIDE_PERCENT, shown.percent, Change::Percent),
    };
    let read = if done { typed_number } else { finished_number };
    let new = read(&number(h, id), limits.0, limits.1);
    if done && new.unwrap_or(old).to_string() != number(h, id) {
        FILLING.set(true);
        unsafe {
            let _ = SetDlgItemInt(h, id, new.unwrap_or(old), false);
        }
        FILLING.set(false);
    }
    if let Some(n) = new.filter(|n| *n != old) {
        app::apply(change(n));
    }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_COMMAND => {
                let (id, code) = ((wp.0 & 0xFFFF) as i32, (wp.0 >> 16) as u32);
                if id == IDCANCEL.0 {
                    let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
                } else if id == SECONDS || id == PERCENT {
                    if FILLING.get() {
                        return LRESULT(0);
                    }
                    match code {
                        // Once the user pauses.
                        EN_CHANGE => {
                            SetTimer(Some(h), id as usize, 500, None);
                        }
                        EN_KILLFOCUS => {
                            let _ = KillTimer(Some(h), id as usize);
                            take_number(h, id, true);
                        }
                        _ => {}
                    }
                } else if code == BN_CLICKED
                    && let Some((.., change)) = BOXES.iter().find(|b| b.0 == id)
                {
                    app::apply(change(IsDlgButtonChecked(h, id) == BST_CHECKED.0));
                }
                return LRESULT(0);
            }
            WM_TIMER => {
                let _ = KillTimer(Some(h), wp.0);
                take_number(h, wp.0 as i32, false);
                return LRESULT(0);
            }
            // Windows gives the keyboard to the window itself, where Space would do nothing.
            WM_ACTIVATE if wp.0 & 0xFFFF == WA_INACTIVE as usize => {
                let id = GetDlgCtrlID(GetFocus());
                if id > 0 {
                    FOCUS.set(id);
                }
            }
            WM_SETFOCUS => {
                if let Ok(c) = GetDlgItem(Some(h), FOCUS.get()) {
                    let _ = SetFocus(Some(c));
                }
                return LRESULT(0);
            }
            WM_DPICHANGED => {
                let r = &*(lp.0 as *const RECT);
                let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                FILLING.set(true);
                let made = fill(h);
                FILLING.set(false);
                if let (Ok(()), Some(v)) = (made, SHOWN.take()) {
                    show(&v);
                }
                return LRESULT(0);
            }
            WM_CLOSE => {
                take_number(h, SECONDS, true);
                take_number(h, PERCENT, true);
                let _ = DestroyWindow(h);
                return LRESULT(0);
            }
            WM_DESTROY => {
                WINDOW.set(HWND::default());
                SHOWN.take();
                let _ = DeleteObject(FONT.take().into());
            }
            _ => {}
        }
        DefWindowProcW(h, msg, wp, lp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_numbers_are_held_to_the_limits() {
        assert_eq!(typed_number("5", 1, 600), Some(5));
        assert_eq!(typed_number(" 15 ", 1, 600), Some(15));
        assert_eq!(typed_number("0", 1, 600), Some(1));
        assert_eq!(typed_number("99999999999", 1, 600), Some(600));
        assert_eq!(typed_number("", 1, 600), None);
        assert_eq!(typed_number("abc", 1, 600), None);
    }

    #[test]
    fn half_typed_numbers_are_left_alone() {
        // "5" on the way to "50" must not turn into the minimum under the user's hands.
        assert_eq!(finished_number("5", 10, 90), None);
        assert_eq!(finished_number("50", 10, 90), Some(50));
        assert_eq!(finished_number("500", 10, 90), None);
        assert_eq!(finished_number("", 10, 90), None);
    }
}
