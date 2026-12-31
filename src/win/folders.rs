//! The look of File Explorer's windows. Set from outside: nothing runs inside Explorer, and Windows
//! draws the effect.

use super::{Notify, WM_FOLDER};
use crate::folders::FolderLook;
use std::cell::Cell;
use std::sync::atomic::{AtomicI32, Ordering};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::BOOL;

const NONE: i32 = i32::MIN;
/// For `crashed`: the backdrop folder windows had before.
static BEFORE: AtomicI32 = AtomicI32::new(NONE);

/// Also one that does not show yet: the notice about a new window comes that early.
pub fn is_folder(h: HWND) -> bool {
    let mut b = [0u16; 32];
    unsafe { GetClassNameW(h, &mut b) };
    super::from_wide(&b) == "CabinetWClass"
}

/// All folder windows, also minimized and hidden ones.
pub fn windows() -> Vec<HWND> {
    unsafe extern "system" fn add(h: HWND, all: LPARAM) -> BOOL {
        if is_folder(h) {
            unsafe { (*(all.0 as *mut Vec<HWND>)).push(h) };
        }
        true.into()
    }
    let mut all = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(add), LPARAM(&mut all as *mut _ as isize));
    }
    all
}

/// Explorer has made it ready, so what it has now is its own.
pub fn is_ready(h: HWND) -> bool {
    unsafe { IsWindowVisible(h) }.as_bool()
}

/// None if this Windows does not know them.
pub fn backdrop(h: HWND) -> Option<i32> {
    let mut v = 0i32;
    unsafe { DwmGetWindowAttribute(h, DWMWA_SYSTEMBACKDROP_TYPE, &mut v as *mut _ as *mut _, 4) }.is_ok().then_some(v)
}

fn set_backdrop(h: HWND, v: i32) -> bool {
    unsafe { DwmSetWindowAttribute(h, DWMWA_SYSTEMBACKDROP_TYPE, &v as *const _ as *const _, 4) }.is_ok()
}

/// False if Windows refuses.
pub fn dress(h: HWND, look: FolderLook) -> bool {
    let whole = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
    set_backdrop(h, look.backdrop()) && unsafe { DwmExtendFrameIntoClientArea(h, &whole) }.is_ok()
}

/// All folder windows back to normal. Waits for none of them, and is safe while panicking.
pub fn undress(before: i32) {
    windows().into_iter().for_each(|h| undress_one(h, before));
}

fn undress_one(h: HWND, before: i32) {
    set_backdrop(h, before);
    // Explorer then sets its own frame again. Taking ours away would leave a black title bar.
    unsafe {
        let _ = PostMessageW(Some(h), WM_DWMCOMPOSITIONCHANGED, WPARAM(0), LPARAM(0));
    }
}

thread_local! {
    /// The folder window in front, its scaling, and who wants to know when that changes.
    static FRONT: Cell<Option<(HWINEVENTHOOK, isize, u32, Notify)>> = const { Cell::new(None) };
}

/// Explorer takes the look away when a window comes to a monitor with other scaling. Then
/// `notify` gets WM_FOLDER. For one window at a time, until `leave`.
pub fn follow(h: HWND, notify: Notify) {
    leave();
    if !is_folder(h) {
        return;
    }
    unsafe {
        let mut pid = 0;
        let thread = GetWindowThreadProcessId(h, Some(&mut pid));
        let hook = SetWinEventHook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, None, Some(on_moved), pid, thread, WINEVENT_OUTOFCONTEXT);
        if !hook.is_invalid() {
            FRONT.set(Some((hook, h.0 as isize, GetDpiForWindow(h), notify)));
        }
    }
}

/// True if there was one.
pub fn leave() -> bool {
    let Some((hook, ..)) = FRONT.take() else { return false };
    unsafe {
        let _ = UnhookWinEvent(hook);
    }
    true
}

unsafe extern "system" fn on_moved(_: HWINEVENTHOOK, _: u32, h: HWND, object: i32, _: i32, _: u32, _: u32) {
    if let Some((hook, front, was, notify)) = FRONT.get()
        && object == OBJID_WINDOW.0
        && h.0 as isize == front
    {
        let dpi = unsafe { GetDpiForWindow(h) };
        if dpi != was {
            FRONT.set(Some((hook, front, dpi, notify)));
            notify.post(WM_FOLDER, front as usize, 0);
        }
    }
}

/// Remembers what `crashed` has to go back to.
pub fn note(before: Option<i32>) {
    BEFORE.store(before.unwrap_or(NONE), Ordering::Relaxed);
}

pub fn crashed() {
    let before = BEFORE.swap(NONE, Ordering::Relaxed);
    if before != NONE {
        undress(before);
    }
}

/// These open a real folder window for a moment: `cargo test -- --ignored folder`.
#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    use std::time::{Duration, Instant};
    use windows::core::w;
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::UI::HiDpi::*;

    /// Closed when it goes.
    struct Window(HWND);

    impl Window {
        fn open(dir: &std::path::Path) -> Window {
            let name = dir.file_name().unwrap().to_string_lossy().into_owned();
            let _ = Command::new("explorer.exe").arg("/n,").arg(dir).status();
            let start = Instant::now();
            loop {
                let mine = windows().into_iter().find(|h| {
                    let mut b = [0u16; 128];
                    unsafe { GetWindowTextW(*h, &mut b) };
                    super::super::from_wide(&b).starts_with(&name)
                });
                if let Some(h) = mine {
                    return Window(h);
                }
                assert!(start.elapsed() < Duration::from_secs(10), "no window came");
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }

    impl Drop for Window {
        fn drop(&mut self) {
            unsafe {
                let _ = PostMessageW(Some(self.0), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            std::thread::sleep(Duration::from_millis(800));
        }
    }

    fn picture(r: RECT) -> Vec<u32> {
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let mut px = vec![0u32; (w * h) as usize];
        unsafe {
            let screen = GetDC(None);
            let dc = CreateCompatibleDC(Some(screen));
            let bmp = CreateCompatibleBitmap(screen, w, h);
            let old = SelectObject(dc, bmp.into());
            BitBlt(dc, 0, 0, w, h, Some(screen), r.left, r.top, SRCCOPY).unwrap();
            SelectObject(dc, old);
            let mut i = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
            GetDIBits(dc, bmp, 0, h as u32, Some(px.as_mut_ptr() as *mut _), &mut i, DIB_RGB_COLORS);
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(dc);
            ReleaseDC(None, screen);
        }
        px
    }

    /// Windows tells about a new window a moment before it shows.
    #[test]
    fn a_window_that_does_not_show_yet_is_known() {
        unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            unsafe { DefWindowProcW(h, m, w, l) }
        }
        unsafe {
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: w!("CabinetWClass"), ..Default::default() });
            let h = CreateWindowExW(Default::default(), w!("CabinetWClass"), None, WS_OVERLAPPEDWINDOW, 0, 0, 9, 9, None, None, None, None).unwrap();
            let known = (is_folder(h), windows().contains(&h));
            DestroyWindow(h).unwrap();
            assert_eq!(known, (true, true));
            assert!(!is_folder(h));
        }
    }

    #[test]
    #[ignore]
    fn a_folder_window_gets_the_look_and_loses_it() {
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        let t = tempfile::tempdir().unwrap();
        std::fs::write(t.path().join("a.txt"), "").unwrap();
        let w = Window::open(t.path());
        std::thread::sleep(Duration::from_secs(2));
        // The inside only: other windows show through the edges.
        let r = RECT { left: 160, top: 130, right: 940, bottom: 570 };
        unsafe { SetWindowPos(w.0, Some(HWND_TOPMOST), 150, 120, 800, 460, SWP_NOACTIVATE) }.unwrap();
        let wait = || std::thread::sleep(Duration::from_millis(1000));
        wait();
        let (plain, before) = (picture(r), backdrop(w.0).unwrap());
        // Only this one, whatever else the user has open.
        assert!(dress(w.0, FolderLook::Glass));
        wait();
        assert_eq!(backdrop(w.0), Some(3));
        let glass = picture(r);
        undress_one(w.0, before);
        wait();
        let after = picture(r);
        let differ = |a: &[u32], b: &[u32]| a.iter().zip(b).filter(|(a, b)| a != b).count();
        assert!(differ(&plain, &glass) > plain.len() / 10, "it looks the same");
        assert_eq!(differ(&plain, &after), 0);
    }
}
