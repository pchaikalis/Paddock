//! One fence window: turning mouse messages into actions, and the inline text box.

use super::app::{self, App};
use super::watcher::Watcher;
use super::paint::Picture;
use super::point;
use crate::layout::{Edges, Rect, Zone, scale};
use crate::motion::Motion;
use crate::portal::{Entry, PortalNav};
use crate::presence::{Look, Presence};
use std::path::PathBuf;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemServices::MK_CONTROL;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result, w};

pub const CLASS: PCWSTR = w!("PaddockFence");

/// What a fence window is doing right now. What it *is* lives in the settings.
pub struct FenceWin {
    pub id: u64,
    pub hwnd: HWND,
    /// As on the screen. `glide` knows where it is going.
    pub scroll: i32,
    pub glide: Motion,
    pub hover: Option<usize>,
    pub marker: Option<usize>,
    pub drag: Option<Drag>,
    pub portal: Option<PortalView>,
    pub presence: Presence,
    /// How it looks right now, as `presence` last said.
    pub look: Look,
    /// Its opacity, of 255, and the one that is on the screen.
    pub strength: Motion,
    pub shown: i32,
    /// It fades out and hides then. The mouse goes through it already.
    pub leaving: bool,
    /// Only while it opens or closes.
    pub moving: Option<Moving>,
    /// The mouse is over it.
    pub pointer: bool,
    /// Something from another program is being dragged over it.
    pub drag_over: bool,
    /// Part of a Ctrl + wheel step, from a touchpad.
    pub turned: i32,
    /// Open menus and rename boxes that belong to it.
    pub busy: u32,
}

impl FenceWin {
    pub fn scroll_to(&mut self, y: i32) {
        self.scroll = y;
        self.glide = Motion::still(y);
    }

    pub fn on_its_way(&self, now: u64) -> bool {
        self.moving.is_some() || self.leaving || !self.strength.arrived(now) || !self.glide.arrived(now)
    }

    /// Everything on its way arrives. The place it was opening or closing to, if it was.
    pub fn arrive(&mut self) -> Option<Rect> {
        self.scroll_to(self.glide.goal());
        self.strength = Motion::still(self.strength.goal());
        self.moving.take().map(|m| m.end())
    }
}

/// A fence on its way between open and closed.
pub struct Moving {
    /// The open fence. Part of it shows.
    pub picture: Picture,
    pub open: Rect,
    pub closed: Rect,
    pub height: Motion,
}

impl Moving {
    /// Where the window ends up.
    pub fn end(&self) -> Rect {
        if self.height.goal() == self.open.h { self.open } else { self.closed }
    }
}

#[derive(Clone, Copy)]
pub enum Drag {
    Move { start: (i32, i32), from: Rect },
    Size { start: (i32, i32), from: Rect, edges: Edges },
    Item { start: (i32, i32), index: usize, moving: bool },
}

pub struct PortalView {
    pub nav: PortalNav,
    /// The folder `entries` came from: not yet the current one while a new one loads.
    pub dir: PathBuf,
    pub entries: Vec<Entry>,
    pub watcher: Option<Watcher>,
    /// A listing is on its way.
    pub listing: bool,
    /// The folder changed meanwhile: list once more.
    pub dirty: bool,
    /// Nothing has arrived yet for the current folder.
    pub waiting: bool,
    pub slow: bool,
    pub unavailable: bool,
}

impl PortalView {
    pub fn new(root: PathBuf) -> Self {
        PortalView {
            dir: root.clone(),
            nav: PortalNav::new(root),
            entries: Vec::new(),
            watcher: None,
            listing: false,
            dirty: false,
            waiting: true,
            slow: false,
            unavailable: false,
        }
    }
}

pub fn register_class() -> Result<()> {
    unsafe {
        let class = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(proc),
            hInstance: GetModuleHandleW(None)?.into(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassW(&class);
    }
    Ok(())
}

pub fn create(id: u64, r: Rect) -> Result<HWND> {
    unsafe {
        let h = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
            CLASS, w!("Paddock fence"), WS_POPUP, r.x, r.y, r.w, r.h,
            None, None, Some(GetModuleHandleW(None)?.into()), None,
        )?;
        SetWindowLongPtrW(h, GWLP_USERDATA, id as isize);
        Ok(h)
    }
}

/// Whether the mouse reaches what is behind the window instead of it.
pub fn let_through(h: HWND, on: bool) {
    unsafe {
        let style = GetWindowLongPtrW(h, GWL_EXSTYLE);
        let bit = WS_EX_TRANSPARENT.0 as isize;
        SetWindowLongPtrW(h, GWL_EXSTYLE, if on { style | bit } else { style & !bit });
    }
}

/// Whether the mouse is over this window and not over something in front of it.
pub fn has_pointer(h: HWND) -> bool {
    let (x, y) = cursor();
    unsafe { WindowFromPoint(POINT { x, y }) == h }
}

pub fn rect_of(h: HWND) -> Rect {
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(h, &mut r);
    }
    Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top }
}

pub fn cursor() -> (i32, i32) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}

/// Where the mouse was when the current message was sent, which may be a while ago.
pub fn message_cursor() -> (i32, i32) {
    point(LPARAM(unsafe { GetMessagePos() } as isize))
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let id = GetWindowLongPtrW(h, GWLP_USERDATA) as u64;
        let on = |f: fn(&mut App, u64, (i32, i32))| app::with(|a| f(a, id, point(lp)));
        match msg {
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                BeginPaint(h, &mut ps);
                let _ = EndPaint(h, &ps);
                app::with(|a| a.paint(id));
                return LRESULT(0);
            }
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            // Show Desktop tries to move windows far away.
            WM_WINDOWPOSCHANGING => {
                let pos = &mut *(lp.0 as *mut WINDOWPOS);
                if pos.x == -32000 || pos.y == -32000 {
                    pos.flags |= SWP_NOMOVE | SWP_NOSIZE;
                }
                return LRESULT(0);
            }
            WM_SETCURSOR => {
                let (x, y) = cursor();
                let r = rect_of(h);
                let shape = match app::with(|a| a.zone_at(id, x - r.x, y - r.y)).flatten() {
                    Some(Zone::Edge(e)) => match (e.left || e.right, e.top || e.bottom) {
                        (true, true) if e.left == e.top => IDC_SIZENWSE,
                        (true, true) => IDC_SIZENESW,
                        (true, false) => IDC_SIZEWE,
                        _ => IDC_SIZENS,
                    },
                    _ => IDC_ARROW,
                };
                SetCursor(LoadCursorW(None, shape).ok());
                return LRESULT(1);
            }
            WM_LBUTTONDOWN => {
                // The mouse stays with this window until the button is up. Not while the app
                // state is in use: this sends messages.
                SetCapture(h);
                on(App::mouse_down);
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                on(App::mouse_move);
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                on(App::mouse_up);
                let _ = ReleaseCapture();
                return LRESULT(0);
            }
            WM_CAPTURECHANGED => {
                app::with(|a| a.drag_lost(id));
                return LRESULT(0);
            }
            WM_LBUTTONDBLCLK => {
                on(App::double_click);
                return LRESULT(0);
            }
            WM_RBUTTONUP => {
                app::right_click(id, point(lp));
                return LRESULT(0);
            }
            WM_MOUSELEAVE => {
                app::with(|a| a.mouse_left(id));
                return LRESULT(0);
            }
            WM_MOUSEWHEEL => {
                let delta = (wp.0 >> 16) as i16 as i32;
                let ctrl = wp.0 as u32 & MK_CONTROL.0 != 0;
                app::with(|a| if ctrl { a.zoom(id, delta) } else { a.wheel(id, delta) });
                return LRESULT(0);
            }
            WM_DPICHANGED => {
                app::refresh_later();
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(h, msg, wp, lp)
    }
}

pub fn track_leave(h: HWND) {
    let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
    unsafe {
        let _ = TrackMouseEvent(&mut t);
    }
}

/// What a typed name is for.
pub enum Rename {
    Fence(u64),
    File(PathBuf),
}

/// How far the mouse must move before a press becomes a drag.
pub fn is_drag(start: (i32, i32), now: (i32, i32), dpi: u32) -> bool {
    (now.0 - start.0).abs().max((now.1 - start.1).abs()) > scale(4, dpi)
}
