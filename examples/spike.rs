//! THROWAWAY prototype for Task 1. Deleted in Task 4.
//!
//! spike.exe <a|b|c> <seconds> [watch]
//!   a = held at the bottom, b = a + owned by the desktop, c = a + raised during Show Desktop
//! Exits by itself after <seconds> and puts the desktop icons back.
//! `watch` logs fence state changes to target/spike.log four times a second.
#![windows_subsystem = "windows"]

use std::cell::{Cell, RefCell};
use std::io::Write;
use std::mem::size_of;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, w};

const TOGGLE_ICONS: usize = 0x7402;
const ROLE_LIST_ITEM: i32 = 0x22;
const T_EXIT: usize = 1;
const T_WATCH: usize = 2;
const T_RECHECK: usize = 3;
const T_PROBE: usize = 4;

thread_local! {
    static FENCES: RefCell<Vec<HWND>> = const { RefCell::new(Vec::new()) };
    static METHOD: Cell<char> = const { Cell::new('a') };
    static RAISING: Cell<bool> = const { Cell::new(false) };
    static RECHECK_MS: Cell<u32> = const { Cell::new(0) };
    static HID_ICONS: Cell<bool> = const { Cell::new(false) };
    static LAST_DOWN: Cell<(u32, i32, i32)> = const { Cell::new((0, i32::MIN, 0)) };
    static LAST_STATE: RefCell<String> = const { RefCell::new(String::new()) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
}

#[derive(Clone, Copy)]
struct Desktop {
    host: HWND,
    view: HWND,
    list: HWND,
}

fn log(text: &str) {
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open("target/spike.log") {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() % 1_000_000;
        let _ = writeln!(f, "{t:06} {text}");
    }
}

fn class_name(h: HWND) -> String {
    let mut b = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

fn find_desktop() -> Option<Desktop> {
    unsafe extern "system" fn each(h: HWND, out: LPARAM) -> BOOL {
        unsafe {
            if let Ok(view) = FindWindowExW(Some(h), None, w!("SHELLDLL_DefView"), None) {
                let list = FindWindowExW(Some(view), None, w!("SysListView32"), None).unwrap_or_default();
                *(out.0 as *mut Option<Desktop>) = Some(Desktop { host: h, view, list });
                return BOOL(0);
            }
            BOOL(1)
        }
    }
    let mut found: Option<Desktop> = None;
    // Stopping the enumeration early reports an error; `found` is the real answer.
    unsafe { let _ = EnumWindows(Some(each), LPARAM(&mut found as *mut _ as isize)); }
    found
}

fn icons_visible(d: &Desktop) -> bool {
    unsafe { GetWindowLongPtrW(d.list, GWL_STYLE) as u32 & WS_VISIBLE.0 != 0 }
}

fn set_icons_visible(show: bool) {
    if let Some(d) = find_desktop() {
        if icons_visible(&d) != show {
            unsafe { SendMessageW(d.view, WM_COMMAND, Some(WPARAM(TOGGLE_ICONS)), Some(LPARAM(0))); }
            log(&format!("icons requested={show} now={}", icons_visible(&d)));
        }
    }
}

fn is_empty_desktop(p: POINT) -> bool {
    let Some(d) = find_desktop() else { return false };
    unsafe {
        let h = WindowFromPoint(p);
        if h != d.host && h != d.view && h != d.list {
            return false;
        }
        if h != d.list {
            return true;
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

/// True when the desktop window has been moved above our fences (Show Desktop).
fn desktop_is_raised(host: HWND, fence: HWND) -> bool {
    let mut h = host;
    unsafe {
        while let Ok(next) = GetWindow(h, GW_HWNDNEXT) {
            if next == fence {
                return true;
            }
            h = next;
        }
    }
    false
}

fn restack() {
    if METHOD.get() == 'b' {
        let Some(d) = find_desktop() else { return };
        let fences = FENCES.with_borrow(|f| f.clone());
        let mut h = d.host;
        let in_place = fences.iter().all(|_| {
            h = unsafe { GetWindow(h, GW_HWNDPREV) }.unwrap_or_default();
            fences.contains(&h)
        });
        if !in_place && !HID_ICONS.get() {
            fences.into_iter().for_each(place_above_desktop);
            log("put fences back above the desktop");
        }
        return;
    }
    if METHOD.get() != 'c' {
        return;
    }
    let Some(d) = find_desktop() else { return };
    let fences = FENCES.with_borrow(|f| f.clone());
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
    let fg = class_name(unsafe { GetForegroundWindow() });
    let on_desktop = fg == "Progman" || fg == "WorkerW";
    if fences.first().is_some_and(|f| desktop_is_raised(d.host, *f)) {
        RAISING.set(true);
        for f in &fences {
            unsafe {
                let _ = SetWindowPos(*f, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
                let _ = SetWindowPos(*f, Some(HWND_NOTOPMOST), 0, 0, 0, 0, flags);
            }
        }
        RAISING.set(false);
        log("raised above desktop");
    } else if !on_desktop {
        for f in &fences {
            unsafe { let _ = SetWindowPos(*f, Some(HWND_BOTTOM), 0, 0, 0, 0, flags); }
        }
    }
}

unsafe extern "system" fn on_foreground(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    restack();
    // Windows can reorder well after the event, so look again at 150, 300, 600 and 1200 ms.
    RECHECK_MS.set(150);
    if let Some(f) = FENCES.with_borrow(|f| f.first().copied()) {
        unsafe { SetTimer(Some(f), T_RECHECK, 150, None); }
    }
}

fn attach() {
    let Some(d) = find_desktop() else { return };
    log(&format!("desktop host={} icons={}", class_name(d.host), icons_visible(&d)));
    if METHOD.get() == 'b' {
        for f in FENCES.with_borrow(|f| f.clone()) {
            unsafe { SetWindowLongPtrW(f, GWLP_HWNDPARENT, d.host.0 as isize); }
            place_above_desktop(f);
        }
    }
}

fn watch() {
    let state = FENCES.with_borrow(|fences| {
        fences.iter().map(|f| unsafe {
            let mut r = RECT::default();
            let _ = GetWindowRect(*f, &mut r);
            let mid = POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 };
            let shown = IsWindowVisible(*f).as_bool() && WindowFromPoint(mid) == *f;
            if shown { 'V' } else { '-' }
        }).collect::<String>()
    });
    let fg = class_name(unsafe { GetForegroundWindow() });
    let line = format!("fences={state} foreground={fg}");
    if LAST_STATE.with_borrow(|s| *s != line) {
        log(&line);
        LAST_STATE.set(line);
    }
}

fn on_raw_input(l: LPARAM) {
    let mut raw = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    let got = unsafe {
        GetRawInputData(HRAWINPUT(l.0 as *mut _), RID_INPUT, Some(&mut raw as *mut _ as *mut _), &mut size, size_of::<RAWINPUTHEADER>() as u32)
    };
    if got == u32::MAX || raw.header.dwType != RIM_TYPEMOUSE.0 {
        return;
    }
    let buttons = unsafe { raw.data.mouse.Anonymous.Anonymous.usButtonFlags } as u32;
    if buttons & RI_MOUSE_LEFT_BUTTON_DOWN == 0 {
        return;
    }
    let mut p = POINT::default();
    unsafe { let _ = GetCursorPos(&mut p); }
    let empty = is_empty_desktop(p);
    log(&format!("mouse down, empty desktop={empty}"));
    let now = unsafe { GetMessageTime() } as u32;
    let (t, x, y) = LAST_DOWN.get();
    let close = unsafe {
        x != i32::MIN
            && now.wrapping_sub(t) <= windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime()
            && (p.x - x).abs() <= GetSystemMetrics(SM_CXDOUBLECLK)
            && (p.y - y).abs() <= GetSystemMetrics(SM_CYDOUBLECLK)
    };
    if !empty {
        LAST_DOWN.set((0, i32::MIN, 0));
    } else if close {
        LAST_DOWN.set((0, i32::MIN, 0));
        let hide = !HID_ICONS.get();
        log(&format!("double-click on empty desktop, hide={hide}"));
        HID_ICONS.set(hide);
        set_icons_visible(!hide);
        for f in FENCES.with_borrow(|f| f.clone()) {
            unsafe { let _ = ShowWindow(f, if hide { SW_HIDE } else { SW_SHOWNOACTIVATE }); }
            if !hide && METHOD.get() == 'b' {
                place_above_desktop(f);
            }
        }
    } else {
        LAST_DOWN.set((now, p.x, p.y));
    }
}

/// Method b: put a fence directly above the desktop once. Windows then keeps an owned window
/// above its owner by itself, so WM_WINDOWPOSCHANGING must not touch the order.
fn place_above_desktop(f: HWND) {
    let Some(d) = find_desktop() else { return };
    unsafe {
        let mut above = GetWindow(d.host, GW_HWNDPREV).unwrap_or_default();
        if above == f {
            return;
        }
        if above.is_invalid() {
            above = HWND_TOP;
        }
        let _ = SetWindowPos(f, Some(above), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

/// Ask the hit test itself where the icons are. Logs one icon point and one empty point.
fn probe() {
    let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    let (mut icons, mut icon, mut empty) = (0, None, None);
    let Some(d) = find_desktop() else { return };
    for y in (30..h - 60).step_by(45) {
        for x in (30..w).step_by(45) {
            let p = POINT { x, y };
            if unsafe { WindowFromPoint(p) } != d.list {
                continue;
            }
            if is_empty_desktop(p) {
                empty = Some((x, y));
            } else {
                icons += 1;
                icon = icon.or(Some((x, y)));
            }
        }
    }
    log(&format!("probe icon_points={icons} icon={icon:?} empty={empty:?}"));
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_WINDOWPOSCHANGING if !RAISING.get() => {
                let pos = &mut *(lp.0 as *mut WINDOWPOS);
                if pos.x == -32000 || pos.y == -32000 {
                    pos.flags |= SWP_NOMOVE | SWP_NOSIZE;
                }
                if METHOD.get() != 'b' {
                    pos.hwndInsertAfter = HWND_BOTTOM;
                    pos.flags &= !SWP_NOZORDER;
                }
                return LRESULT(0);
            }
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_INPUT => on_raw_input(lp),
            WM_TIMER => match wp.0 {
                T_EXIT => PostQuitMessage(0),
                T_WATCH => watch(),
                T_PROBE => {
                    let _ = KillTimer(Some(h), T_PROBE);
                    probe();
                }
                T_RECHECK => {
                    let _ = KillTimer(Some(h), T_RECHECK);
                    restack();
                    let next = RECHECK_MS.get() * 2;
                    if next <= 1200 {
                        RECHECK_MS.set(next);
                        SetTimer(Some(h), T_RECHECK, next, None);
                    }
                }
                _ => {}
            },
            WM_ENDSESSION if wp.0 != 0 && HID_ICONS.get() => set_icons_visible(true),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                let mut r = RECT::default();
                let _ = GetClientRect(h, &mut r);
                let (bg, title) = (CreateSolidBrush(COLORREF(0x202020)), CreateSolidBrush(COLORREF(0x2D2D2D)));
                FillRect(dc, &r, bg);
                r.bottom = 28;
                FillRect(dc, &r, title);
                SetTextColor(dc, COLORREF(0xF0F0F0));
                SetBkMode(dc, TRANSPARENT);
                let mut text: Vec<u16> = "Prototype fence".encode_utf16().collect();
                DrawTextW(dc, &mut text, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                let _ = DeleteObject(bg.into());
                let _ = DeleteObject(title.into());
                let _ = EndPaint(h, &ps);
                return LRESULT(0);
            }
            m if m != 0 && m == TASKBAR_CREATED.get() && FENCES.with_borrow(|f| f.first() == Some(&h)) => {
                log("explorer restarted");
                attach();
                if HID_ICONS.get() {
                    set_icons_visible(false);
                }
            }
            _ => {}
        }
        DefWindowProcW(h, msg, wp, lp)
    }
}

fn main() -> windows::core::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    METHOD.set(args.get(1).and_then(|a| a.chars().next()).unwrap_or('a'));
    let seconds: u32 = args.get(2).and_then(|a| a.parse().ok()).unwrap_or(60);
    let watching = args.iter().any(|a| a == "watch");
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        let inst = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: inst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: w!("PaddockSpike"),
            ..Default::default()
        };
        RegisterClassW(&class);
        for i in 0..5 {
            let h = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
                w!("PaddockSpike"), w!("Paddock prototype"), WS_POPUP,
                420 + (i % 3) * 340, 120 + (i / 3) * 240, 320, 220,
                None, None, Some(inst.into()), None,
            )?;
            SetLayeredWindowAttributes(h, COLORREF(0), 230, LWA_ALPHA)?;
            FENCES.with_borrow_mut(|f| f.push(h));
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        }
        let first = FENCES.with_borrow(|f| f[0]);
        log(&format!("--- start method={}", METHOD.get()));
        attach();
        let mouse = RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, dwFlags: RIDEV_INPUTSINK, hwndTarget: first };
        RegisterRawInputDevices(&[mouse], size_of::<RAWINPUTDEVICE>() as u32)?;
        if METHOD.get() != 'a' {
            SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(on_foreground), 0, 0, WINEVENT_OUTOFCONTEXT);
        }
        SetTimer(Some(first), T_EXIT, seconds * 1000, None);
        if watching {
            SetTimer(Some(first), T_WATCH, 250, None);
        }
        if args.iter().any(|a| a == "probe") {
            SetTimer(Some(first), T_PROBE, 2500, None);
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if HID_ICONS.get() {
            set_icons_visible(true);
        }
        log("exit");
    }
    Ok(())
}
