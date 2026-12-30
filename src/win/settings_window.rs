//! The settings window: categories at the left, a switch for each setting at the right. Gone from
//! memory when closed.

use super::ui::{self, Fonts, Kind, Look};
use super::{app, tray};
use crate::layout::{Rect, scale};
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
const SIZE: (i32, i32) = (640, 366);

const SECONDS: i32 = 201;
const PERCENT: i32 = 202;
/// The slider ends here. A longer time that was saved before stays until it is moved.
const MOST_SECONDS: u32 = 60;

/// Control id, name, picture from the Windows icon font.
const PAGES: [(i32, &str, &str); 3] = [(401, "General", "\u{E713}"), (402, "Desktop", "\u{E7F4}"), (403, "Fences", "\u{F0E2}")];

struct Row {
    id: i32,
    /// Index in `PAGES`.
    page: usize,
    /// Place on its page.
    slot: i32,
    name: &'static str,
    about: &'static str,
    change: fn(bool) -> Change,
    is_on: fn(&Values) -> bool,
}

const fn row(id: i32, page: usize, slot: i32, name: &'static str, about: &'static str, change: fn(bool) -> Change, is_on: fn(&Values) -> bool) -> Row {
    Row { id, page, slot, name, about, change, is_on }
}

const ROWS: [Row; 8] = [
    row(105, 0, 0, "Start with Windows", "Start Paddock when you sign in", Change::Autostart, |v| v.autostart),
    row(101, 1, 0, "Hide with a double-click", "Double-click the empty desktop to hide icons and fences", Change::DoubleClick, |v| v.double_click),
    row(104, 1, 1, "Replace desktop icons", "Hide the normal icons and keep only the fences", Change::ReplaceIcons, |v| v.replace_icons),
    row(102, 1, 2, "Classic right-click menu", "The full menu from before Windows 11, everywhere", Change::ClassicMenu, |v| v.classic_menu),
    row(103, 1, 3, "Paddock in the desktop menu", "Adds \u{201C}New fence\u{201D} and \u{201C}New portal\u{201D}", Change::DesktopMenu, |v| v.desktop_menu),
    row(108, 2, 0, "Move desktop items into fences", "They return to the desktop when you close Paddock", Change::MoveItems, |v| v.move_items),
    row(107, 2, 1, "Auto collapse", "Show only the title until you point at a fence", Change::AutoCollapse, |v| v.auto_collapse),
    row(106, 2, 2, "Auto hide", "Dim fences while the mouse is elsewhere", Change::AutoHide, |v| v.auto_hide),
];
/// The page with the sliders, which come below its rows.
const SLIDERS: usize = 2;

const fn row_place(slot: i32) -> Rect {
    Rect { x: 164, y: 54 + slot * 64, w: 460, h: 58 }
}

const fn slider_card() -> Rect {
    let r = row_place(3);
    Rect { h: 96, ..r }
}

thread_local! {
    static WINDOW: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
    static LOOK: Cell<Option<Look>> = const { Cell::new(None) };
    static FONTS: RefCell<Option<Fonts>> = const { RefCell::new(None) };
    /// Stays while Paddock runs.
    static PAGE: Cell<usize> = const { Cell::new(0) };
    /// The control that had the keyboard when the window was last in front.
    static FOCUS: Cell<i32> = const { Cell::new(0) };
    static SHOWN: Cell<Option<Values>> = const { Cell::new(None) };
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

pub fn close() {
    let h = WINDOW.get();
    if !h.is_invalid() {
        unsafe {
            let _ = DestroyWindow(h);
        }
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
    SHOWN.set(Some(*v));
    unsafe {
        for r in &ROWS {
            let _ = CheckDlgButton(h, r.id, if (r.is_on)(v) { BST_CHECKED } else { BST_UNCHECKED });
        }
        for id in [SECONDS, PERCENT] {
            if let Ok(c) = GetDlgItem(Some(h), id) {
                let _ = EnableWindow(c, v.auto_hide);
            }
        }
        ui::set_position(h, SECONDS, v.seconds.min(MOST_SECONDS));
        ui::set_position(h, PERCENT, v.percent);
        // The numbers next to the sliders are drawn by the window.
        let _ = InvalidateRect(Some(h), None, false);
    }
}

fn go_to(h: HWND, page: usize) {
    PAGE.set(page);
    let show = |id, on| unsafe {
        if let Ok(c) = GetDlgItem(Some(h), id) {
            let _ = ShowWindow(c, if on { SW_SHOWNA } else { SW_HIDE });
        }
    };
    ROWS.iter().for_each(|r| show(r.id, r.page == page));
    [SECONDS, PERCENT, SECONDS + ui::LABEL, PERCENT + ui::LABEL].into_iter().for_each(|id| show(id, page == SLIDERS));
    unsafe {
        let _ = CheckRadioButton(h, PAGES[0].0, PAGES[2].0, PAGES[page].0);
        let _ = InvalidateRect(Some(h), None, false);
    }
}

fn create() -> Result<()> {
    unsafe {
        let _ = InitCommonControlsEx(&INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_BAR_CLASSES });
        let inst = GetModuleHandleW(None)?;
        let mut known = WNDCLASSW::default();
        if GetClassInfoW(Some(inst.into()), CLASS, &mut known).is_err() {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: inst.into(),
                lpszClassName: CLASS,
                hIcon: tray::make_icon(),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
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
        FOCUS.set(PAGES[PAGE.get()].0);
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
        let look = Look::now();
        LOOK.set(Some(look));
        FONTS.set(Some(Fonts::new(dpi)));
        let at = |r: Rect| scaled(r, dpi);
        // In the order of the Tab key. The arrow keys go through the categories.
        for (i, (id, name, _)) in PAGES.iter().enumerate() {
            let first = if i == 0 { WS_GROUP.0 | WS_TABSTOP.0 } else { 0 };
            ui::add(h, WC_BUTTONW, name, first | BS_AUTORADIOBUTTON as u32, at(Rect { x: 8, y: 16 + i as i32 * 42, w: 140, h: 38 }), *id)?;
        }
        for r in &ROWS {
            ui::add(h, WC_BUTTONW, r.name, WS_GROUP.0 | WS_TABSTOP.0 | BS_AUTOCHECKBOX as u32, at(row_place(r.slot)), r.id)?;
        }
        let c = slider_card();
        ui::slider(h, "Auto hide: dim after, in seconds", at(Rect { x: c.x + 110, y: c.y + 14, w: 260, h: 30 }), SECONDS, (HIDE_SECS.0, MOST_SECONDS), 5)?;
        ui::slider(h, "Auto hide: dim to, in percent", at(Rect { x: c.x + 110, y: c.y + 52, w: 260, h: 30 }), PERCENT, HIDE_PERCENT, 10)?;
        go_to(h, PAGE.get());
        ui::frame(h, &look);
    }
    Ok(())
}

fn scaled(r: Rect, dpi: u32) -> Rect {
    let s = |n| scale(n, dpi);
    Rect { x: s(r.x), y: s(r.y), w: s(r.w), h: s(r.h) }
}

/// The heading, and what belongs to the sliders.
fn paint(h: HWND) {
    let (Some(look), dpi, page) = (LOOK.get(), unsafe { GetDpiForWindow(h) }, PAGE.get()) else { return };
    FONTS.with_borrow(|f| {
        let Some(f) = f else { return };
        ui::paint_window(h, &look, |c| {
            c.text(f.head, PAGES[page].1, scaled(Rect { x: 164, y: 14, w: 460, h: 30 }, dpi), look.text, DT_LEFT);
            if let (SLIDERS, Some(v)) = (page, SHOWN.get()) {
                let card = slider_card();
                c.framed(scaled(card, dpi), scale(6, dpi), scale(1, dpi), if look.card == look.back { look.line } else { look.card }, look.card);
                let ink = if v.auto_hide { look.text } else { look.faint };
                for (y, name, value) in [(14, "Dim after", format!("{} s", v.seconds)), (52, "Dim to", format!("{} %", v.percent))] {
                    let y = card.y + y;
                    c.text(f.body, name, scaled(Rect { x: card.x + 16, y, w: 90, h: 30 }, dpi), ink, DT_LEFT);
                    c.text(f.body, &value, scaled(Rect { x: card.x + 380, y, w: 64, h: 30 }, dpi), ink, DT_RIGHT);
                }
            }
        });
    });
}

/// A slider has moved, or was only touched.
fn slid(h: HWND, id: i32) {
    let (Some(v), Some(n)) = (SHOWN.get(), ui::position(h, id)) else { return };
    match id {
        SECONDS if n != v.seconds.min(MOST_SECONDS) => app::apply(Change::Seconds(n)),
        PERCENT if n != v.percent => app::apply(Change::Percent(n)),
        _ => {}
    }
}

fn draw(h: HWND, d: &NMCUSTOMDRAW) -> LRESULT {
    let id = d.hdr.idFrom as i32;
    let look = LOOK.get().unwrap_or_else(Look::now);
    let (under, kind) = if let Some(r) = ROWS.iter().find(|r| r.id == id) {
        (look.back, Kind::Switch(r.about))
    } else if let Some(p) = PAGES.iter().find(|p| p.0 == id) {
        (look.back, Kind::Category(p.2))
    } else {
        (look.card, Kind::Slider)
    };
    FONTS.with_borrow(|f| match f {
        Some(f) => ui::draw(d, &look, f, unsafe { GetDpiForWindow(h) }, under, kind),
        None => LRESULT(0),
    })
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_COMMAND => {
                let (id, code) = ((wp.0 & 0xFFFF) as i32, (wp.0 >> 16) as u32);
                if id == IDCANCEL.0 {
                    let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
                } else if code == BN_CLICKED {
                    if let Some(page) = PAGES.iter().position(|p| p.0 == id) {
                        go_to(h, page);
                    } else if let Some(r) = ROWS.iter().find(|r| r.id == id) {
                        app::apply((r.change)(IsDlgButtonChecked(h, id) == BST_CHECKED.0));
                    }
                }
                return LRESULT(0);
            }
            WM_HSCROLL => {
                slid(h, GetDlgCtrlID(HWND(lp.0 as *mut _)));
                return LRESULT(0);
            }
            WM_NOTIFY if (*(lp.0 as *const NMHDR)).code == NM_CUSTOMDRAW => return draw(h, &*(lp.0 as *const NMCUSTOMDRAW)),
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => {
                paint(h);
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
                if let (Ok(()), Some(v)) = (fill(h), SHOWN.get()) {
                    show(&v);
                }
                return LRESULT(0);
            }
            // Another theme, accent color or contrast. The message goes on to Windows as well.
            WM_SETTINGCHANGE | WM_THEMECHANGED | WM_DWMCOLORIZATIONCOLORCHANGED => {
                let look = Look::now();
                if LOOK.replace(Some(look)) != Some(look) {
                    ui::frame(h, &look);
                }
            }
            WM_DESTROY => {
                WINDOW.set(HWND::default());
                SHOWN.take();
                FONTS.take();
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
    fn every_row_has_its_own_place_on_a_page_that_is_big_enough() {
        for (i, r) in ROWS.iter().enumerate() {
            assert!(!ROWS[..i].iter().any(|o| o.id == r.id || (o.page, o.slot) == (r.page, r.slot)), "{}", r.name);
            let p = row_place(r.slot);
            assert!(p.x + p.w < SIZE.0 && p.y + p.h < SIZE.1);
        }
        let below = ROWS.iter().filter(|r| r.page == SLIDERS).all(|r| row_place(r.slot).y + row_place(r.slot).h < slider_card().y);
        assert!(below && slider_card().y + slider_card().h < SIZE.1);
    }

    #[test]
    fn a_switch_shows_and_changes_the_same_setting() {
        let off = Values { double_click: false, classic_menu: false, desktop_menu: false, replace_icons: false, autostart: false, auto_hide: false, seconds: 5, percent: 30, auto_collapse: false, move_items: false };
        for r in &ROWS {
            let mut v = off;
            match (r.change)(true) {
                Change::DoubleClick(on) => v.double_click = on,
                Change::ClassicMenu(on) => v.classic_menu = on,
                Change::DesktopMenu(on) => v.desktop_menu = on,
                Change::ReplaceIcons(on) => v.replace_icons = on,
                Change::Autostart(on) => v.autostart = on,
                Change::AutoHide(on) => v.auto_hide = on,
                Change::AutoCollapse(on) => v.auto_collapse = on,
                Change::MoveItems(on) => v.move_items = on,
                Change::Seconds(_) | Change::Percent(_) => unreachable!(),
            }
            let on: Vec<i32> = ROWS.iter().filter(|o| (o.is_on)(&v)).map(|o| o.id).collect();
            assert_eq!(on, [r.id]);
        }
    }
}
