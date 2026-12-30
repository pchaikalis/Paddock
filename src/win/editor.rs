//! The small text box for renaming. Runs in the helper process, so the app itself never needs the
//! keyboard or loads text input services.

use super::{paint, wide};
use crate::layout::Rect;
use std::cell::RefCell;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::HFONT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::EM_SETSEL;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result, w};

thread_local! {
    static OLD: RefCell<WNDPROC> = const { RefCell::new(None) };
    static ORIGINAL: RefCell<String> = const { RefCell::new(String::new()) };
    static TYPED: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Enter or clicking elsewhere returns the text; Escape, an empty box or no change returns None.
/// `select` is how many UTF-16 units to select at the start: a name without its ending.
pub fn edit(r: Rect, dpi: u32, text: &str, select: usize) -> Result<Option<String>> {
    unsafe {
        ORIGINAL.set(text.to_string());
        let text = wide(text);
        let inst = GetModuleHandleW(None)?;
        let class = WNDCLASSW { lpfnWndProc: Some(frame), hInstance: inst.into(), lpszClassName: w!("PaddockEdit"), ..Default::default() };
        RegisterClassW(&class);
        // The box needs a parent: as a top-level window it took a second to notice the first key.
        let top = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST, w!("PaddockEdit"), w!("Rename"), WS_POPUP,
            r.x, r.y, r.w, r.h, None, None, Some(inst.into()), None,
        )?;
        let style = WS_CHILD | WS_VISIBLE | WS_BORDER | WINDOW_STYLE(ES_AUTOHSCROLL as u32);
        let h = CreateWindowExW(
            WINDOW_EX_STYLE(0), w!("EDIT"), PCWSTR(text.as_ptr()), style,
            0, 0, r.w, r.h, Some(top), None, Some(inst.into()), None,
        )?;
        let font: HFONT = paint::font(dpi);
        SendMessageW(h, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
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
    if msg == WM_CLOSE {
        unsafe { PostQuitMessage(0) };
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(h, msg, wp, lp) }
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
    fn an_unchanged_name_is_not_a_rename() {
        assert_eq!(new_name(" Τιμή.txt", " Τιμή.txt"), None);
        assert_eq!(new_name(" b.txt ", "a.txt"), Some("b.txt".into()));
        assert_eq!(new_name("  ", "a.txt"), None);
    }
}
