//! The theme of the Windows Start menu: a click-through drawing around its panel while it is open.
//! Start is in a layer above all normal windows, so only what is outside the panel shows. One thread
//! waits for Windows' notices that Start opens or closes; it exists only while there is a theme.
//! See docs/superpowers/specs/2026-12-31-start-menu-design.md.

use super::from_wide;
use super::overlay::{Hook, make, program_of, strength};
use super::paint::{self, Layer};
use super::steps::next_frame;
use super::taskbar::{place, rect};
use crate::layout::Rect;
use crate::start_menu::{Notice, Seen, Which, drawing_of, panel_of};
use crate::taskbar::Theme;
use crate::taskbar_theme::{Drawing, paint as draw};
use std::cell::RefCell;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BSTR, Interface, PCWSTR, Result, w};

pub const THREAD: &str = "start menu";

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    pub theme: Theme,
    pub accent: [u8; 3],
    pub dark: bool,
    /// Of Start with Frosted, in percent.
    pub opacity: u32,
    pub smooth: bool,
}

enum Say {
    Set(Style),
    End(Sender<()>),
}

pub struct StartMenu {
    says: Sender<Say>,
    wake: Arc<OwnedHandle>,
}

impl StartMenu {
    pub fn start(style: Style) -> Option<StartMenu> {
        let wake = Arc::new(unsafe { OwnedHandle::from_raw_handle(CreateEventW(None, false, false, None).ok()?.0) });
        let (says, rx) = channel();
        let theirs = wake.clone();
        std::thread::Builder::new().name(THREAD.into()).stack_size(128 * 1024).spawn(move || run(style, rx, &theirs)).ok()?;
        Some(StartMenu { says, wake })
    }

    /// False if its thread is gone.
    fn say(&self, s: Say) -> bool {
        let there = self.says.send(s).is_ok();
        unsafe {
            let _ = SetEvent(HANDLE(self.wake.as_raw_handle()));
        }
        there
    }

    pub fn set(&self, s: Style) -> bool {
        self.say(Say::Set(s))
    }

    /// True: its windows are gone. False: something hangs, or its thread is gone.
    pub fn stop(&self) -> bool {
        let (tx, rx) = channel();
        self.say(Say::End(tx)) && rx.recv_timeout(Duration::from_millis(500)).is_ok()
    }
}

// ---- Start's windows ----

const CORE: PCWSTR = w!("Windows.UI.Core.CoreWindow");

fn core_windows() -> Vec<HWND> {
    let (mut all, mut last) = (Vec::new(), None);
    while let Ok(h) = unsafe { FindWindowExW(None, last, CORE, None) } {
        all.push(h);
        last = Some(h);
    }
    all
}

/// By its program: the titles are translated.
fn which_of(h: HWND) -> Option<Which> {
    match program_of(h) {
        p if p.eq_ignore_ascii_case("StartMenuExperienceHost.exe") => Some(Which::Start),
        p if p.eq_ignore_ascii_case("SearchHost.exe") => Some(Which::Search),
        _ => None,
    }
}

/// Windows keeps a closed Start ready, but does not show it.
fn cloaked(h: HWND) -> bool {
    let mut v = 0u32;
    let known = unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut v).cast(), 4) };
    known.is_err() || v != 0
}

/// One of the two windows, as long as its program runs.
struct Host {
    h: HWND,
    which: Which,
    process: OwnedHandle,
    _moves: Hook,
}

impl Host {
    fn new(h: HWND, which: Which) -> Option<Host> {
        let mut pid = 0;
        unsafe {
            let thread = GetWindowThreadProcessId(h, Some(&mut pid));
            let process = OwnedHandle::from_raw_handle(OpenProcess(PROCESS_SYNCHRONIZE, false, pid).ok()?.0);
            Some(Host { h, which, process, _moves: Hook::new(on_event, EVENT_OBJECT_LOCATIONCHANGE, pid, thread) })
        }
    }
}

thread_local! {
    static EVENTS: RefCell<Vec<(u32, isize)>> = const { RefCell::new(Vec::new()) };
}

unsafe extern "system" fn on_event(_: HWINEVENTHOOK, event: u32, h: HWND, object: i32, child: i32, _: u32, _: u32) {
    if object != OBJID_WINDOW.0 || child != 0 {
        return;
    }
    let mut class = [0u16; 64];
    unsafe { GetClassNameW(h, &mut class) };
    if from_wide(&class) == "Windows.UI.Core.CoreWindow" {
        EVENTS.with_borrow_mut(|e| e.push((event, h.0 as isize)));
    }
}

/// Finds the panel.
#[derive(Default)]
struct Finder {
    /// Start's search box, for UI Automation.
    field: Option<(IUIAutomation, IUIAutomationCondition, IUIAutomationCacheRequest)>,
}

impl Finder {
    fn open(&mut self) -> Result<&(IUIAutomation, IUIAutomationCondition, IUIAutomationCacheRequest)> {
        if self.field.is_none() {
            unsafe {
                let ui: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
                if let Ok(ui) = ui.cast::<IUIAutomation2>() {
                    // A hanging Start must not hold this up for long.
                    let _ = ui.SetConnectionTimeout(300);
                    let _ = ui.SetTransactionTimeout(300);
                }
                let place = ui.CreateCacheRequest()?;
                place.AddProperty(UIA_BoundingRectanglePropertyId)?;
                let its = ui.CreatePropertyCondition(UIA_AutomationIdPropertyId, &VARIANT::from(BSTR::from("SearchBoxToggleButton")))?;
                self.field = Some((ui, its, place));
            }
        }
        self.field.as_ref().ok_or_else(|| E_FAIL.into())
    }

    fn field_of(&mut self, start: HWND) -> Result<Rect> {
        let (ui, its, place) = self.open()?;
        unsafe { Ok(rect(ui.ElementFromHandle(start)?.FindFirstBuildCache(TreeScope_Children, its, place)?.CachedBoundingRectangle()?)) }
    }

    /// The panel as it is now, the part of its monitor above the taskbar, and the scaling there.
    fn panel(&mut self, search: HWND, start: Option<HWND>) -> Option<(Rect, Rect, u32)> {
        let field = match start.filter(|h| !cloaked(*h)) {
            Some(h) if unsafe { IsHungAppWindow(h) }.as_bool() => return None,
            Some(h) => Some(self.field_of(h).ok()?),
            None => None,
        };
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let (at, dpi) = unsafe {
            if !GetMonitorInfoW(MonitorFromWindow(search, MONITOR_DEFAULTTONEAREST), &mut m).as_bool() {
                return None;
            }
            (rect(place(search)), GetDpiForWindow(search))
        };
        let work = rect(m.rcWork);
        Some((panel_of(at, field, work, dpi)?, work, dpi))
    }
}

// ---- The thread ----

/// While the panel is not where it is expected, it is looked for this often, for so long.
const AGAIN_MS: u64 = 50;
const GIVE_UP_MS: u64 = 1000;

struct Stage {
    style: Style,
    hosts: Vec<Host>,
    /// Windows of the same kind that are not Start's.
    others: Vec<isize>,
    seen: Seen,
    finder: Finder,
    /// Where the panel is may have changed. Since when it is looked for.
    look: Option<u64>,
    line: Option<HWND>,
    /// What it shows, and where.
    drawn: Option<(Drawing, Rect)>,
    /// Percent of the strength now.
    now: u32,
    start: Instant,
}

impl Drop for Stage {
    fn drop(&mut self) {
        self.clear();
    }
}

impl Stage {
    fn time(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }

    fn host(&self, which: Which) -> Option<HWND> {
        self.hosts.iter().find(|o| o.which == which).map(|o| o.h)
    }

    /// Whether, and which, it is. A new one is remembered.
    fn know(&mut self, h: HWND) -> Option<Which> {
        if let Some(o) = self.hosts.iter().find(|o| o.h == h) {
            return Some(o.which);
        }
        if self.others.contains(&(h.0 as isize)) {
            return None;
        }
        let Some(which) = which_of(h) else {
            if self.others.len() >= 32 {
                self.others.clear();
            }
            self.others.push(h.0 as isize);
            return None;
        };
        self.hosts.retain(|o| o.which != which);
        self.hosts.push(Host::new(h, which)?);
        Some(which)
    }

    fn note(&mut self, n: Notice) {
        let (now, was) = (self.time(), self.seen.is_open());
        self.seen.note(n, now);
        if !self.seen.is_open() {
            self.clear();
        } else if !was || n != Notice::Moved(Which::Start) {
            self.look = Some(now);
        }
    }

    fn on_event(&mut self, event: u32, h: HWND) {
        let Some(which) = self.know(h) else { return };
        self.note(match event {
            EVENT_OBJECT_UNCLOAKED => Notice::Shown(which),
            EVENT_OBJECT_CLOAKED => Notice::Hidden(which),
            _ => Notice::Moved(which),
        });
    }

    /// Its program has ended, and its windows with it. It is told apart when it starts again.
    fn forget(&mut self, i: usize) {
        if i < self.hosts.len() {
            let which = self.hosts.remove(i).which;
            self.others.clear();
            self.note(Notice::Hidden(which));
        }
    }

    fn clear(&mut self) {
        (self.drawn, self.look, self.now) = (None, None, 0);
        if let Some(h) = self.line.take() {
            unsafe {
                let _ = DestroyWindow(h);
            }
        }
    }

    /// Looks where the panel is, and draws around it. False if it is not to be found now.
    fn update(&mut self) -> bool {
        let Some(search) = self.host(Which::Search) else { return false };
        let Some((panel, work, dpi)) = self.finder.panel(search, self.host(Which::Start)) else { return false };
        // It has been closed meanwhile, and the notice is still on its way.
        if cloaked(search) {
            return false;
        }
        let (drawing, all, at) = drawing_of(self.style.theme, panel, work, self.style.accent, dpi);
        if self.drawn.as_ref().is_some_and(|d| d.0 == drawing && d.1 == at) {
            return true;
        }
        let Some(h) = self.line.or_else(|| make(None, true).ok()) else { return false };
        self.line = Some(h);
        let Some(mut sheet) = Layer::new(at.w, at.h) else { return false };
        draw(&drawing, all, at, sheet.pixels());
        paint::put(h, at, &sheet, strength(self.now));
        self.drawn = Some((drawing, at));
        unsafe {
            let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, super::overlay::STAY | SWP_SHOWWINDOW);
        }
        true
    }

    fn set_strength(&mut self, percent: u32) {
        self.now = percent;
        if let Some(h) = self.line {
            paint::fade(h, strength(percent));
        }
    }

    /// Brings all up to date. Returns when it has to look again, None if only something new can change it.
    fn step(&mut self) -> Option<u64> {
        let now = self.time();
        let percent = self.seen.strength(now, self.style.smooth);
        let next = self.seen.next(now, self.style.smooth);
        if !self.seen.is_open() || next.is_some_and(|t| t > now) {
            return next;
        }
        if let Some(since) = self.look {
            if self.update() {
                self.look = None;
            } else {
                // Rather nothing than a line at the wrong place.
                self.clear();
                if now < since + GIVE_UP_MS {
                    self.look = Some(since);
                    return Some(now + AGAIN_MS);
                }
                return None;
            }
        }
        if percent != self.now {
            self.set_strength(percent);
        }
        next
    }
}

fn run(style: Style, says: Receiver<Say>, wake: &OwnedHandle) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let _hooks = [EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED].map(|e| Hook::new(on_event, e, 0, 0));
    let mut stage = Stage { style, hosts: Vec::new(), others: Vec::new(), seen: Seen::new(), finder: Finder::default(), look: None, line: None, drawn: None, now: 0, start: Instant::now() };
    for h in core_windows() {
        if stage.know(h) == Some(Which::Search) && !cloaked(h) {
            stage.note(Notice::Shown(Which::Search));
        }
    }
    let done = 'run: loop {
        loop {
            match says.try_recv() {
                Ok(Say::Set(s)) => {
                    stage.style = s;
                    if stage.seen.is_open() {
                        stage.look = Some(stage.time());
                    }
                }
                Ok(Say::End(tx)) => break 'run Some(tx),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => break 'run None,
            }
        }
        for (event, h) in EVENTS.take() {
            stage.on_event(event, HWND(h as *mut _));
        }
        let next = stage.step();
        let now = stage.time();
        let ms = if next.is_some_and(|t| t <= now) {
            next_frame();
            0
        } else {
            next.map_or(INFINITE, |t| (t - now) as u32)
        };
        let mut wait = vec![HANDLE(wake.as_raw_handle())];
        wait.extend(stage.hosts.iter().map(|o| HANDLE(o.process.as_raw_handle())));
        unsafe {
            let which = MsgWaitForMultipleObjects(Some(&wait), false, ms, QS_ALLINPUT).0 as usize;
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
            if (1..wait.len()).contains(&which) {
                stage.forget(which - 1);
            }
        }
    };
    drop(stage);
    if let Some(tx) = done {
        let _ = tx.send(());
    }
}

#[cfg(test)]
mod tests {
    use super::super::overlay::ours;
    use super::*;
    use std::thread::sleep;
    use windows::Win32::UI::Input::KeyboardAndMouse::*;

    const STYLE: Style = Style { theme: Theme::Outline, accent: [255, 90, 0], dark: true, opacity: 80, smooth: true };

    /// Those that open the real Start menu.
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// Opens or closes Start.
    fn press(ms: u64) {
        unsafe {
            keybd_event(VK_LWIN.0 as u8, 0, KEYBD_EVENT_FLAGS(0), 0);
            keybd_event(VK_LWIN.0 as u8, 0, KEYEVENTF_KEYUP, 0);
        }
        sleep(Duration::from_millis(ms));
    }

    fn host(which: Which) -> HWND {
        core_windows().into_iter().find(|h| which_of(*h) == Some(which)).expect("Start's program does not run")
    }

    fn shown() -> Vec<HWND> {
        ours().into_iter().filter(|h| unsafe { IsWindowVisible(*h) }.as_bool()).collect()
    }

    #[test]
    #[ignore]
    fn a_line_is_around_the_real_start_menu() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let search = host(Which::Search);
        assert!(cloaked(search), "Start is open");
        let t = StartMenu::start(STYLE).unwrap();
        sleep(Duration::from_millis(300));
        assert!(shown().is_empty());
        press(900);
        let all = shown();
        let front = program_of(unsafe { GetForegroundWindow() });
        let (panel, work, dpi) = Finder::default().panel(search, Some(host(Which::Start))).expect("no panel");
        let at = drawing_of(Theme::Outline, panel, work, STYLE.accent, dpi).2;
        let places: Vec<_> = all.iter().map(|h| rect(place(*h))).collect();
        press(100);
        let left = shown().len();
        assert_eq!(places, [at]);
        assert_eq!((front.as_str(), left), ("SearchHost.exe", 0));
        assert!(t.stop());
        assert!(ours().is_empty());
    }
}
