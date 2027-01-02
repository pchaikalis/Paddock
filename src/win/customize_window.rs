//! The window that changes how one fence looks. Everything in it applies at once.

use super::ui::{self, Fonts, Kind, Look};
use super::{app, tray, wide};
use crate::layout::{Rect, scale};
use crate::style::{Align, OPACITY, RADIUS, Rgb, Style};
use std::cell::{Cell, RefCell};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetActiveWindow, GetFocus, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result, w};

const CLASS: PCWSTR = w!("PaddockCustomize");
/// Client size at 96 DPI.
const SIZE: (i32, i32) = (400, 320);

const BACK: i32 = 301;
const TITLE: i32 = 302;
const TEXT: i32 = 303;
const SEE_THROUGH: i32 = 304;
const CORNERS: i32 = 305;
const ALL: i32 = 306;
const RESET: i32 = 307;
/// The three choices for the title, in the order of `ALIGN`.
const LEFT: i32 = 308;
const ALIGN: [(Align, &str); 3] = [(Align::Left, "Left"), (Align::Center, "Center"), (Align::Right, "Right")];

/// The two groups of rows.
const CARDS: [Rect; 2] = [Rect { x: 14, y: 12, w: 372, h: 122 }, Rect { x: 14, y: 142, w: 372, h: 122 }];
/// Distance from the top, label.
const LABELS: [(i32, &str); 6] =
    [(20, "Background"), (58, "Title bar"), (96, "Text"), (150, "Title alignment"), (188, "Background opacity"), (226, "Corner radius")];

thread_local! {
    static WINDOW: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
    static LOOK: Cell<Option<Look>> = const { Cell::new(None) };
    static FONTS: RefCell<Option<Fonts>> = const { RefCell::new(None) };
    static FOCUS: Cell<i32> = const { Cell::new(0) };
    /// The fence, and its look as shown here.
    static SHOWN: Cell<Option<(u64, Style)>> = const { Cell::new(None) };
}

/// Opens the window next to the fence, which is at `fence` on the screen. False if it cannot.
pub fn open(id: u64, title: &str, style: Style, fence: Rect) -> bool {
    close();
    SHOWN.set(Some((id, style)));
    if create(title, fence).is_err() {
        SHOWN.set(None);
        return false;
    }
    fill_in();
    unsafe {
        let _ = ShowWindow(WINDOW.get(), SW_SHOWNORMAL);
        let _ = SetForegroundWindow(WINDOW.get());
    }
    true
}

pub fn close() {
    let h = WINDOW.get();
    if !h.is_invalid() {
        unsafe {
            let _ = DestroyWindow(h);
        }
    }
}

/// The fence whose look is being changed.
pub fn fence() -> Option<u64> {
    SHOWN.get().map(|s| s.0)
}

/// The window, if the user is working in it.
pub fn active() -> Option<HWND> {
    Some(WINDOW.get()).filter(|h| !h.is_invalid() && *h == unsafe { GetActiveWindow() })
}

pub fn is_dialog_message(msg: &MSG) -> bool {
    let h = WINDOW.get();
    !h.is_invalid() && unsafe { IsDialogMessageW(h, msg) }.as_bool()
}

/// The colour picker has closed. `button` is what it was opened for.
pub fn picked(id: u64, button: i32, color: Option<Rgb>) {
    if fence() != Some(id) {
        return;
    }
    let h = WINDOW.get();
    unsafe {
        // The picker does this too, unless it was ended by force.
        let _ = EnableWindow(h, true);
        let _ = SetForegroundWindow(h);
    }
    if let Some(c) = color {
        change(|s| *part(s, button) = c);
    }
}

fn part(s: &mut Style, button: i32) -> &mut Rgb {
    match button {
        BACK => &mut s.back,
        TITLE => &mut s.title,
        _ => &mut s.text,
    }
}

pub fn color_of(mut s: Style, button: i32) -> Rgb {
    *part(&mut s, button)
}

fn change(f: impl FnOnce(&mut Style)) {
    let Some((id, mut s)) = SHOWN.get() else { return };
    let before = s;
    f(&mut s);
    if s != before {
        SHOWN.set(Some((id, s)));
        fill_in();
        app::restyle(id, s);
    }
}

/// Puts the look into the controls.
fn fill_in() {
    let (h, Some((_, s))) = (WINDOW.get(), SHOWN.get()) else { return };
    ui::set_position(h, SEE_THROUGH, s.opacity);
    ui::set_position(h, CORNERS, s.radius);
    let chosen = ALIGN.iter().position(|a| a.0 == s.align).unwrap_or(0) as i32;
    unsafe {
        let _ = CheckRadioButton(h, LEFT, LEFT + 2, LEFT + chosen);
        // The numbers are drawn by the window, the colours by their buttons.
        let _ = RedrawWindow(Some(h), None, None, RDW_INVALIDATE | RDW_ALLCHILDREN);
    }
}

fn create(title: &str, fence: Rect) -> Result<()> {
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
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
        let name = wide(&format!("Customize {title}"));
        // On the fence's monitor first, because its scaling decides the size.
        let h = CreateWindowExW(
            WS_EX_CONTROLPARENT, CLASS, PCWSTR(name.as_ptr()), style, fence.x, fence.y, 10, 10, None, None, Some(inst.into()), None,
        )?;
        WINDOW.set(h);
        FOCUS.set(BACK);
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let near = POINT { x: fence.x + fence.w / 2, y: fence.y + fence.h / 2 };
        let _ = GetMonitorInfoW(MonitorFromPoint(near, MONITOR_DEFAULTTONEAREST), &mut m);
        let dpi = GetDpiForWindow(h);
        let mut r = RECT { left: 0, top: 0, right: scale(SIZE.0, dpi), bottom: scale(SIZE.1, dpi) };
        let _ = AdjustWindowRectExForDpi(&mut r, style, false, WS_EX_CONTROLPARENT, dpi);
        let work = Rect { x: m.rcWork.left, y: m.rcWork.top, w: m.rcWork.right - m.rcWork.left, h: m.rcWork.bottom - m.rcWork.top };
        let (cx, cy) = (r.right - r.left, r.bottom - r.top);
        let (x, y) = beside(fence, (cx, cy), work, scale(8, dpi));
        let _ = SetWindowPos(h, None, x, y, cx, cy, SWP_NOZORDER | SWP_NOACTIVATE);
        make_controls(h)
    }
}

/// Where a window of this size does not cover the fence, if there is such a place.
fn beside(fence: Rect, (w, h): (i32, i32), work: Rect, gap: i32) -> (i32, i32) {
    let (right, left) = (fence.x + fence.w + gap, fence.x - gap - w);
    let x = if right + w <= work.x + work.w {
        right
    } else if left >= work.x {
        left
    } else {
        work.x + (work.w - w) / 2
    };
    (x, fence.y.min(work.y + work.h - h).max(work.y))
}

fn scaled(r: Rect, dpi: u32) -> Rect {
    let s = |n| scale(n, dpi);
    Rect { x: s(r.x), y: s(r.y), w: s(r.w), h: s(r.h) }
}

/// Makes all controls for the window's scaling, replacing earlier ones.
fn make_controls(h: HWND) -> Result<()> {
    unsafe {
        while let Ok(c) = GetWindow(h, GW_CHILD) {
            DestroyWindow(c)?;
        }
        let dpi = GetDpiForWindow(h);
        let look = Look::now();
        LOOK.set(Some(look));
        FONTS.set(Some(Fonts::new(dpi)));
        let at = |x, y, w, h| scaled(Rect { x, y, w, h }, dpi);
        let button = WS_GROUP.0 | WS_TABSTOP.0;
        // The names here are for screen readers.
        for (id, y, name) in [(BACK, 20, "Background color"), (TITLE, 58, "Title bar color"), (TEXT, 96, "Text color")] {
            ui::add(h, WC_BUTTONW, name, button, at(250, y, 120, 30), id)?;
        }
        for (i, (_, name)) in ALIGN.iter().enumerate() {
            let first = if i == 0 { button } else { 0 };
            let name = format!("Title alignment: {name}");
            ui::add(h, WC_BUTTONW, &name, first | BS_AUTORADIOBUTTON as u32, at(166 + i as i32 * 69, 150, 66, 30), LEFT + i as i32)?;
        }
        ui::slider(h, "Background opacity", at(166, 188, 156, 30), SEE_THROUGH, OPACITY, 10)?;
        ui::slider(h, "Corner radius", at(166, 226, 156, 30), CORNERS, RADIUS, 4)?;
        ui::add(h, WC_BUTTONW, "Use for all fences", button, at(14, 276, 180, 32), ALL)?;
        ui::add(h, WC_BUTTONW, "Reset", button, at(276, 276, 110, 32), RESET)?;
        ui::frame(h, &look);
    }
    Ok(())
}

fn paint(h: HWND) {
    let (Some(look), Some((_, s)), dpi) = (LOOK.get(), SHOWN.get(), unsafe { GetDpiForWindow(h) }) else { return };
    FONTS.with_borrow(|f| {
        let Some(f) = f else { return };
        ui::paint_window(h, &look, |c| {
            for r in CARDS {
                c.framed(scaled(r, dpi), scale(6, dpi), scale(1, dpi), if look.card == look.back { look.line } else { look.card }, look.card);
            }
            for (y, label) in LABELS {
                c.text(f.body, label, scaled(Rect { x: 28, y, w: 136, h: 30 }, dpi), look.text, DT_LEFT);
            }
            for (y, value) in [(188, format!("{} %", s.opacity)), (226, s.radius.to_string())] {
                c.text(f.body, &value, scaled(Rect { x: 322, y, w: 48, h: 30 }, dpi), look.text, DT_RIGHT);
            }
        });
    });
}

fn draw(h: HWND, d: &NMCUSTOMDRAW) -> LRESULT {
    let id = d.hdr.idFrom as i32;
    let (look, Some((_, s))) = (LOOK.get().unwrap_or_else(Look::now), SHOWN.get()) else { return LRESULT(0) };
    let (under, kind) = match id {
        BACK | TITLE | TEXT => (look.card, Kind::Swatch(color_of(s, id))),
        SEE_THROUGH | CORNERS => (look.card, Kind::Slider),
        ALL | RESET => (look.back, Kind::Push),
        _ => (look.card, Kind::Choice(ALIGN[(id - LEFT).clamp(0, 2) as usize].1)),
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
                match (id, SHOWN.get()) {
                    _ if id == IDCANCEL.0 => {
                        let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                    (BACK | TITLE | TEXT, Some((fence, s))) if code == BN_CLICKED => {
                        // Until the answer is there. The picker is a window of another process.
                        let _ = EnableWindow(h, false);
                        app::pick_color(fence, id, s, h);
                    }
                    (LEFT..=310, _) if code == BN_CLICKED => change(|s| s.align = ALIGN[(id - LEFT) as usize].0),
                    (ALL, Some((fence, _))) if code == BN_CLICKED => app::restyle_all(fence),
                    (RESET, _) if code == BN_CLICKED => change(|s| *s = Style::default()),
                    _ => {}
                }
                return LRESULT(0);
            }
            WM_HSCROLL => {
                let c = HWND(lp.0 as *mut _);
                ui::repaint(c);
                let n = SendMessageW(c, ui::TBM_GETPOS, None, None).0 as u32;
                match GetDlgCtrlID(c) {
                    SEE_THROUGH => change(|s| s.opacity = n),
                    CORNERS => change(|s| s.radius = n),
                    _ => {}
                }
                return LRESULT(0);
            }
            WM_NOTIFY if (*(lp.0 as *const NMHDR)).code == NM_CUSTOMDRAW => return draw(h, &*(lp.0 as *const NMCUSTOMDRAW)),
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => {
                paint(h);
                return LRESULT(0);
            }
            // Another theme, accent color or contrast. The message goes on to Windows as well.
            WM_SETTINGCHANGE | WM_THEMECHANGED | WM_DWMCOLORIZATIONCOLORCHANGED => {
                let look = Look::now();
                if LOOK.replace(Some(look)) != Some(look) {
                    ui::frame(h, &look);
                }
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
                if make_controls(h).is_ok() {
                    fill_in();
                }
                return LRESULT(0);
            }
            WM_DESTROY => {
                WINDOW.set(HWND::default());
                FONTS.take();
                if let Some((id, _)) = SHOWN.take() {
                    app::customized(id);
                }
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
    fn opens_where_it_does_not_cover_the_fence() {
        let work = Rect { x: -1000, y: 0, w: 1000, h: 700 };
        let at = |x, y, w| beside(Rect { x, y, w, h: 200 }, (300, 250), work, 8);
        assert_eq!(at(-900, 100, 300), (-592, 100));
        assert_eq!(at(-400, 100, 300), (-708, 100));
        assert_eq!(at(-900, 100, 800), (-650, 100));
        // At the bottom of the screen it moves up.
        assert_eq!(at(-900, 600, 300), (-592, 450));
    }
}
