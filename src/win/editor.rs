//! The small text box for renaming. Runs in the helper process, so the app itself never needs the
//! keyboard or loads text input services.

use super::paint::{self, color};
use super::ui::Look;
use super::wide;
use crate::layout::{Rect, scale};
use crate::style::Rgb;
use std::cell::{Cell, RefCell};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::EM_SETSEL;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result, w};

/// What the `windows` crate does not name.
const EM_SETMARGINS: u32 = 0xD3;

thread_local! {
    static COLORS: Cell<(COLORREF, COLORREF)> = const { Cell::new((COLORREF(0), COLORREF(0))) };
    static BACK: Cell<HBRUSH> = const { Cell::new(HBRUSH(std::ptr::null_mut())) };
    static DPI: Cell<u32> = const { Cell::new(96) };
    static OLD: RefCell<WNDPROC> = const { RefCell::new(None) };
    static ORIGINAL: RefCell<String> = const { RefCell::new(String::new()) };
    static TYPED: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Where the text is in a box of this size. `line` is the height of the text.
fn text_place(w: i32, h: i32, line: i32, dpi: u32) -> Rect {
    let side = scale(10, dpi);
    let line = line.min(h);
    Rect { x: side, y: (h - line) / 2, w: (w - 2 * side).max(1), h: line }
}

/// The colours of the fence: background and text.
#[derive(Clone, Copy)]
pub struct Colors {
    pub back: Rgb,
    pub text: Rgb,
}

/// Enter or clicking elsewhere returns the text; Escape, an empty box or no change returns None.
/// `select` is how many UTF-16 units to select at the start: a name without its ending.
pub fn edit(r: Rect, dpi: u32, colors: Colors, text: &str, select: usize) -> Result<Option<String>> {
    unsafe {
        ORIGINAL.set(text.to_string());
        DPI.set(dpi);
        COLORS.set((color(colors.back), color(colors.text)));
        BACK.set(CreateSolidBrush(color(colors.back)));
        let text = wide(text);
        let inst = GetModuleHandleW(None)?;
        let class = WNDCLASSW { lpfnWndProc: Some(frame), hInstance: inst.into(), lpszClassName: w!("PaddockEdit"), ..Default::default() };
        RegisterClassW(&class);
        // The box needs a parent: as a top-level window it took a second to notice the first key.
        let top = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST, w!("PaddockEdit"), w!("Rename"), WS_POPUP,
            r.x, r.y, r.w, r.h, None, None, Some(inst.into()), None,
        )?;
        let font: HFONT = paint::font(dpi);
        let line = line_height(font);
        let at = text_place(r.w, r.h, line, dpi);
        let style = WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_AUTOHSCROLL as u32);
        let h = CreateWindowExW(
            WINDOW_EX_STYLE(0), w!("EDIT"), PCWSTR(text.as_ptr()), style,
            at.x, at.y, at.w, at.h, Some(top), None, Some(inst.into()), None,
        )?;
        SendMessageW(h, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
        // The system would add its own.
        SendMessageW(h, EM_SETMARGINS, Some(WPARAM((EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize)), Some(LPARAM(0)));
        SendMessageW(h, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(select as isize)));
        let old = SetWindowLongPtrW(h, GWLP_WNDPROC, proc as *const () as isize);
        OLD.set(std::mem::transmute::<isize, WNDPROC>(old));
        let _ = ShowWindow(top, SW_SHOW);
        let _ = SetForegroundWindow(top);
        let _ = SetFocus(Some(h));
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        Ok(TYPED.take())
    }
}

unsafe extern "system" fn frame(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_CLOSE => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            WM_CTLCOLOREDIT => {
                let (back, text) = COLORS.get();
                let dc = HDC(wp.0 as *mut _);
                SetBkColor(dc, back);
                SetTextColor(dc, text);
                LRESULT(BACK.get().0 as isize)
            }
            WM_PAINT => {
                let mut p = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut p);
                let mut r = RECT::default();
                let _ = GetClientRect(h, &mut r);
                FillRect(dc, &r, BACK.get());
                // Shows that it can be typed in.
                let accent = CreateSolidBrush(color(Look::now().accent));
                FillRect(dc, &RECT { top: r.bottom - scale(2, DPI.get()), ..r }, accent);
                let _ = DeleteObject(accent.into());
                let _ = EndPaint(h, &p);
                LRESULT(0)
            }
            // A click beside the text is not a click elsewhere.
            WM_SETFOCUS => {
                if let Ok(edit) = GetWindow(h, GW_CHILD) {
                    let _ = SetFocus(Some(edit));
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(h, msg, wp, lp),
        }
    }
}

fn line_height(font: HFONT) -> i32 {
    unsafe {
        let dc = GetDC(None);
        let old = SelectObject(dc, font.into());
        let mut m = TEXTMETRICW::default();
        let _ = GetTextMetricsW(dc, &mut m);
        SelectObject(dc, old);
        ReleaseDC(None, dc);
        m.tmHeight
    }
}

/// None when nothing was changed or nothing is left: then no file may be renamed.
fn new_name(typed: &str, original: &str) -> Option<String> {
    if typed == original {
        return None;
    }
    Some(typed.trim().to_string()).filter(|t| !t.is_empty())
}

fn finish(h: HWND, save: bool) {
    unsafe {
        if save {
            let mut b = [0u16; 512];
            let n = GetWindowTextW(h, &mut b).max(0) as usize;
            let typed = String::from_utf16_lossy(&b[..n]);
            TYPED.set(ORIGINAL.with_borrow(|o| new_name(&typed, o)));
        }
        PostQuitMessage(0);
    }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_KEYDOWN if wp.0 == VK_RETURN.0 as usize => finish(h, true),
        WM_KEYDOWN if wp.0 == VK_ESCAPE.0 as usize => finish(h, false),
        // Would only beep.
        WM_CHAR if wp.0 == 13 || wp.0 == 27 => {}
        _ => {
            if msg == WM_KILLFOCUS {
                finish(h, true);
            }
            return unsafe { CallWindowProcW(OLD.with_borrow(|o| *o), h, msg, wp, lp) };
        }
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_is_in_the_middle_like_the_title() {
        // A title bar at 100 % and at 125 %, and a file's name.
        assert_eq!(text_place(320, 28, 16, 96), Rect { x: 10, y: 6, w: 300, h: 16 });
        assert_eq!(text_place(400, 35, 20, 120), Rect { x: 13, y: 7, w: 374, h: 20 });
        assert_eq!(text_place(200, 24, 16, 96), Rect { x: 10, y: 4, w: 180, h: 16 });
        // Never higher than the box.
        assert_eq!(text_place(200, 10, 16, 96), Rect { x: 10, y: 0, w: 180, h: 10 });
    }

    #[test]
    fn an_unchanged_name_is_not_a_rename() {
        assert_eq!(new_name(" Τιμή.txt", " Τιμή.txt"), None);
        assert_eq!(new_name(" b.txt ", "a.txt"), Some("b.txt".into()));
        assert_eq!(new_name("  ", "a.txt"), None);
    }
}
