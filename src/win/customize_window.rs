//! The window that changes how one fence looks. Everything in it applies at once.

use super::{app, tray, wide};
use crate::layout::{Rect, scale};
use crate::style::{OPACITY, RADIUS, Rgb, Style};
use std::cell::Cell;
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
const SIZE: (i32, i32) = (330, 242);
/// SS_ETCHEDHORZ, which the `windows` crate lacks here.
const LINE: u32 = 0x10;
/// Also missing there: it is WM_USER.
const TBM_GETPOS: u32 = WM_USER;

const BACK: i32 = 301;
const TITLE: i32 = 302;
const TEXT: i32 = 303;
const SEE_THROUGH: i32 = 304;
const CORNERS: i32 = 305;
const ALL: i32 = 306;
const RESET: i32 = 307;
/// Added to a slider's id: the text that shows its value.
const VALUE: i32 = 100;

thread_local! {
    static WINDOW: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
    static FONT: Cell<HFONT> = const { Cell::new(HFONT(std::ptr::null_mut())) };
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
    unsafe {
        for (id, value, text) in [(SEE_THROUGH, s.opacity, format!("{} %", s.opacity)), (CORNERS, s.radius, s.radius.to_string())] {
            if let Ok(c) = GetDlgItem(Some(h), id)
                && SendMessageW(c, TBM_GETPOS, None, None).0 != value as isize
            {
                SendMessageW(c, TBM_SETPOS, Some(WPARAM(1)), Some(LPARAM(value as isize)));
            }
            let _ = SetDlgItemTextW(h, id + VALUE, PCWSTR(wide(&text).as_ptr()));
        }
        for id in [BACK, TITLE, TEXT] {
            if let Ok(c) = GetDlgItem(Some(h), id) {
                let _ = InvalidateRect(Some(c), None, false);
            }
        }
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
                hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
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

/// Makes all controls for the window's scaling, replacing earlier ones.
fn make_controls(h: HWND) -> Result<()> {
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
            let c = CreateWindowExW(
                WINDOW_EX_STYLE(0), class, PCWSTR(wide(text).as_ptr()), WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style),
                s(x), s(y), s(w), s(height), Some(h), Some(HMENU(id as usize as *mut _)), Some(inst.into()), None,
            )?;
            SendMessageW(c, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(0)));
            Ok(c)
        };
        let tab = WS_TABSTOP.0;
        for (id, y, label) in [(BACK, 14, "Background"), (TITLE, 44, "Title bar"), (TEXT, 74, "Text")] {
            add(WC_STATICW, label, 0, (14, y + 3, 130, 20), -1)?;
            // The text is not drawn, but screen readers read it.
            add(WC_BUTTONW, &format!("{label} color"), tab | BS_OWNERDRAW as u32, (150, y, 166, 24), id)?;
        }
        add(WC_STATICW, "", LINE, (14, 110, SIZE.0 - 28, 2), -1)?;
        for (id, y, label, (min, max), page) in [(SEE_THROUGH, 122, "Background opacity", OPACITY, 10), (CORNERS, 154, "Corner radius", RADIUS, 4)] {
            add(WC_STATICW, label, 0, (14, y + 3, 130, 20), -1)?;
            let c = add(TRACKBAR_CLASSW, label, tab | TBS_NOTICKS, (143, y, 132, 26), id)?;
            SendMessageW(c, TBM_SETRANGEMIN, Some(WPARAM(0)), Some(LPARAM(min as isize)));
            SendMessageW(c, TBM_SETRANGEMAX, Some(WPARAM(0)), Some(LPARAM(max as isize)));
            SendMessageW(c, TBM_SETPAGESIZE, None, Some(LPARAM(page)));
            add(WC_STATICW, "", 0, (280, y + 3, 40, 20), id + VALUE)?;
        }
        add(WC_STATICW, "", LINE, (14, 190, SIZE.0 - 28, 2), -1)?;
        add(WC_BUTTONW, "Use for all fences", tab, (14, 203, 150, 26), ALL)?;
        add(WC_BUTTONW, "Reset", tab, (226, 203, 90, 26), RESET)?;
    }
    Ok(())
}

fn draw_swatch(d: &DRAWITEMSTRUCT) {
    let Some((_, s)) = SHOWN.get() else { return };
    let c = super::paint::color(color_of(s, d.CtlID as i32));
    unsafe {
        FrameRect(d.hDC, &d.rcItem, GetSysColorBrush(COLOR_BTNSHADOW));
        let mut r = d.rcItem;
        let _ = InflateRect(&mut r, -1, -1);
        SetDCBrushColor(d.hDC, c);
        FillRect(d.hDC, &r, HBRUSH(GetStockObject(DC_BRUSH).0));
        if d.itemState.0 & ODS_FOCUS.0 != 0 {
            // White under it, or it would not show on some colours.
            let _ = InflateRect(&mut r, -2, -2);
            FrameRect(d.hDC, &r, HBRUSH(GetStockObject(WHITE_BRUSH).0));
            SetTextColor(d.hDC, COLORREF(0));
            SetBkColor(d.hDC, COLORREF(0xFFFFFF));
            let _ = DrawFocusRect(d.hDC, &r);
        }
    }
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
                    (ALL, Some((fence, _))) if code == BN_CLICKED => app::restyle_all(fence),
                    (RESET, _) if code == BN_CLICKED => change(|s| *s = Style::default()),
                    _ => {}
                }
                return LRESULT(0);
            }
            WM_HSCROLL => {
                let c = HWND(lp.0 as *mut _);
                let n = SendMessageW(c, TBM_GETPOS, None, None).0 as u32;
                match GetDlgCtrlID(c) {
                    SEE_THROUGH => change(|s| s.opacity = n),
                    CORNERS => change(|s| s.radius = n),
                    _ => {}
                }
                return LRESULT(0);
            }
            WM_DRAWITEM => {
                draw_swatch(&*(lp.0 as *const DRAWITEMSTRUCT));
                return LRESULT(1);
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
                let _ = DeleteObject(FONT.take().into());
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
