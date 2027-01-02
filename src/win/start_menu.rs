//! The theme of the Windows Start menu: a click-through drawing around its panel while it is open.
//! Start is in a layer above all normal windows, so only what is outside the panel shows, except
//! with Frosted, Dark and Liquid: those make Start itself see-through, with a blurred window or
//! black below. One thread waits for Windows' notices that Start opens or closes; it exists only
//! while there is a theme. See docs/superpowers/specs/2026-12-31-start-menu-design.md and
//! 2027-01-02-dark-and-liquid-themes-design.md.

use super::from_wide;
use super::overlay::{Hook, STAY, corners, make, program_of, set_blur, strength};
use super::paint::{self, Layer};
use super::steps::next_frame;
use super::taskbar::{place, rect};
use crate::layout::Rect;
use crate::start_menu::{Child, Notice, PHONE_BUTTON, Seen, Which, drawing_of, in_front, panels_of, results_reach_past};
use crate::taskbar::Theme;
use crate::taskbar_theme::{Drawing, paint as draw};
use std::cell::RefCell;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::{Arc, Mutex};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, PCWSTR, Result, w};

pub const THREAD: &str = "start menu";

/// Held by the thread that changes Start's windows. A new one waits until the last one has undone all.
static TURN: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    pub theme: Theme,
    pub accent: [u8; 3],
    pub dark: bool,
    /// Of Start itself, in percent: 100 if it stays solid.
    pub opacity: u32,
    /// What is behind Frosted and Liquid can show blurred.
    pub blur: bool,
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
    if event == EVENT_SYSTEM_FOREGROUND || from_wide(&class) == "Windows.UI.Core.CoreWindow" {
        EVENTS.with_borrow_mut(|e| e.push((event, h.0 as isize)));
    }
}

// ---- Making it see-through ----

/// On a window whose opacity we may have changed. It is the window's, so it also tells after a crash.
const MARK: PCWSTR = w!("Paddock.Opacity");

/// Prepares it, still solid, while Start is closed. Setting the style waits for its program, so not
/// for one that hangs. False: it cannot be done, or something else has done so already.
fn can_fade(h: HWND) -> bool {
    unsafe {
        if !GetPropW(h, MARK).is_invalid() {
            return true;
        }
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
        if ex & WS_EX_LAYERED.0 as isize != 0 || IsHungAppWindow(h).as_bool() || SetPropW(h, MARK, Some(HANDLE(1 as _))).is_err() {
            return false;
        }
        SetWindowLongPtrW(h, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as isize);
        if SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA).is_ok() {
            return true;
        }
    }
    restore_one(h);
    false
}

fn restore_one(h: HWND) {
    unsafe {
        if GetPropW(h, MARK).is_invalid() {
            return;
        }
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
        // It keeps the mark then, and a later start undoes the rest.
        if IsHungAppWindow(h).as_bool() {
            return;
        }
        SetWindowLongPtrW(h, GWL_EXSTYLE, GetWindowLongPtrW(h, GWL_EXSTYLE) & !(WS_EX_LAYERED.0 as isize));
        let _ = RemovePropW(h, MARK);
    }
}

/// Only that, and without waiting for Start's programs.
pub fn make_solid() {
    for h in core_windows() {
        unsafe {
            if !GetPropW(h, MARK).is_invalid() {
                let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
            }
        }
    }
}

/// Start as Windows made it, also when another Paddock has changed it. From any thread.
pub fn restore() {
    core_windows().into_iter().for_each(restore_one);
}

/// Where the panels are, the part of their monitor above the taskbar, and the scaling there.
type Places = (Vec<Rect>, Rect, u32);

/// Finds the panels.
#[derive(Default)]
struct Finder {
    /// UI Automation, for all that is in Start.
    asks: Option<(IUIAutomation, IUIAutomationCondition, IUIAutomationCacheRequest)>,
    /// A phone is linked, and its panel can open and close while Start shows.
    phone: bool,
    /// What it finds in tests, one after the other. The last one stays.
    #[cfg(test)]
    told: Vec<Option<Places>>,
}

impl Finder {
    fn open(&mut self) -> Result<&(IUIAutomation, IUIAutomationCondition, IUIAutomationCacheRequest)> {
        if self.asks.is_none() {
            unsafe {
                let ui: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
                if let Ok(ui) = ui.cast::<IUIAutomation2>() {
                    // A hanging Start must not hold this up for long.
                    let _ = ui.SetConnectionTimeout(300);
                    let _ = ui.SetTransactionTimeout(300);
                }
                let fields = ui.CreateCacheRequest()?;
                for p in [UIA_BoundingRectanglePropertyId, UIA_AutomationIdPropertyId, UIA_ClassNamePropertyId, UIA_ToggleToggleStatePropertyId] {
                    fields.AddProperty(p)?;
                }
                let all = ui.CreateTrueCondition()?;
                self.asks = Some((ui, all, fields));
            }
        }
        self.asks.as_ref().ok_or_else(|| E_FAIL.into())
    }

    /// Asks Start only once.
    fn children_of(&mut self, start: HWND) -> Result<Vec<Child>> {
        let (ui, all, fields) = self.open()?;
        unsafe {
            let found = ui.ElementFromHandle(start)?.FindAllBuildCache(TreeScope_Children, all, fields)?;
            let child = |i| {
                let e = found.GetElement(i)?;
                let id = String::from_utf16_lossy(&e.CachedAutomationId()?);
                let on = id == PHONE_BUTTON && e.GetCachedPropertyValue(UIA_ToggleToggleStatePropertyId).and_then(|v| i32::try_from(&v)).is_ok_and(|v| v == ToggleState_On.0);
                Ok(Child { id, class: String::from_utf16_lossy(&e.CachedClassName()?), at: rect(e.CachedBoundingRectangle()?), on })
            };
            (0..found.Length()?).map(child).collect()
        }
    }

    /// As they are now.
    fn panels(&mut self, search: HWND, start: Option<HWND>) -> Option<Places> {
        #[cfg(test)]
        if !self.told.is_empty() {
            return if self.told.len() > 1 { self.told.remove(0) } else { self.told[0].clone() };
        }
        let children = match start.filter(|h| !cloaked(*h)) {
            Some(h) if unsafe { IsHungAppWindow(h) }.as_bool() => return None,
            Some(h) => Some(self.children_of(h).ok()?),
            None => None,
        };
        self.phone = children.iter().flatten().any(|c| c.id == PHONE_BUTTON);
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let (at, dpi) = unsafe {
            if !GetMonitorInfoW(MonitorFromWindow(search, MONITOR_DEFAULTTONEAREST), &mut m).as_bool() {
                return None;
            }
            (rect(place(search)), GetDpiForWindow(search))
        };
        let work = rect(m.rcWork);
        Some((panels_of(at, children.as_deref(), work, dpi)?, work, dpi))
    }
}

// ---- The thread ----

/// What to draw, still without its part. Dark's black is behind Start, so it is opaque: how dark it
/// gets is up to Start's own opacity.
fn look_of(style: &Style, dpi: u32, turn: f32) -> Drawing {
    Drawing { theme: style.theme, parts: Vec::new(), accent: style.accent, dpi, dark: style.dark, darkness: 100, turn, sheen: false }
}

/// While the panel is not where it is expected, it is looked for this often, for so long.
const AGAIN_MS: u64 = 50;
const GIVE_UP_MS: u64 = 1000;
/// Windows does not tell that a phone's panel opens or closes. While Start shows and a phone is
/// linked, it is looked for this often.
const WATCH_MS: u64 = 200;

struct Stage {
    style: Style,
    hosts: Vec<Host>,
    /// Windows of the same kind that are not Start's.
    others: Vec<isize>,
    seen: Seen,
    finder: Finder,
    /// Where the panel is may have changed. Since when it is looked for.
    look: Option<u64>,
    /// What was found the last time, and when.
    found: Option<Places>,
    asked: u64,
    /// The phone's panel opens or closes: nothing shows until all stand still.
    slides: bool,
    line: Option<HWND>,
    /// One below each panel.
    blurs: Vec<HWND>,
    /// What the line shows, and where.
    drawn: Option<(Drawing, Rect)>,
    /// Its picture, only while Liquid's light runs.
    sheet: Option<Layer>,
    /// The window for the search stays solid: its results will be wider than Dark's black is now.
    search_waits: bool,
    /// Percent of the strength now.
    now: u32,
    start: Instant,
}

impl Drop for Stage {
    fn drop(&mut self) {
        self.clear();
        // Tests have stages of their own, and must leave the real Start alone.
        #[cfg(test)]
        if std::thread::current().name() != Some(THREAD) {
            return;
        }
        restore();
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
        self.prepare();
        Some(which)
    }

    /// Start gets see-through.
    fn fades(&self) -> bool {
        self.style.opacity < 100
    }

    fn blurs(&self) -> bool {
        self.style.blur && matches!(self.style.theme, Theme::Frosted | Theme::Liquid)
    }

    fn has_light(&self) -> bool {
        self.style.theme == Theme::Liquid
    }

    /// Of Liquid's light. The other themes have none.
    fn turn(&self, now: u64) -> f32 {
        if self.has_light() { self.seen.turn(now, self.style.smooth) } else { 0.0 }
    }

    /// Of the drawing. Dark's black is there at once, so that nothing shows through Start.
    fn line_strength(&self) -> u8 {
        if self.style.theme == Theme::Dark { 255 } else { strength(self.now) }
    }

    fn prepare(&self) {
        for o in &self.hosts {
            if self.fades() {
                can_fade(o.h);
            } else {
                restore_one(o.h);
            }
        }
    }

    /// Start itself, in percent of the theme's strength.
    fn fade_start(&self, percent: u32) {
        for o in &self.hosts {
            let percent = if self.search_waits && o.which == Which::Search { 0 } else { percent };
            let opacity = 100 - (100 - self.style.opacity) * percent / 100;
            unsafe {
                if !GetPropW(o.h, MARK).is_invalid() {
                    let _ = SetLayeredWindowAttributes(o.h, COLORREF(0), strength(opacity), LWA_ALPHA);
                }
            }
        }
    }

    fn set(&mut self, s: Style) {
        if s == self.style {
            return;
        }
        self.clear();
        self.style = s;
        self.prepare();
        if self.seen.is_open() {
            self.look = Some(self.time());
        }
    }

    fn note(&mut self, n: Notice) {
        let (now, was) = (self.time(), self.seen.is_open());
        self.seen.note(n, now);
        // Closed, or it slides in again.
        let gone = self.seen.strength(now, self.style.smooth) == 0;
        if gone {
            self.clear();
            self.slides = false;
        }
        if self.seen.is_open() && (gone || !was || n != Notice::Moved(Which::Start)) {
            self.look = Some(now);
        }
    }

    fn on_event(&mut self, event: u32, h: HWND) {
        if event == EVENT_SYSTEM_FOREGROUND {
            // Not the window of the notice, which can be late.
            let front = Some(unsafe { GetForegroundWindow() }).filter(|h| !h.is_invalid()).map(which_of);
            let shown = self.host(Which::Search).is_some_and(|h| !cloaked(h));
            if let Some(n) = in_front(front, self.seen.is_open(), shown) {
                self.note(n);
            }
            return;
        }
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
            self.hosts.remove(i);
            self.others.clear();
            // Whichever it was, there is no panel now.
            self.note(Notice::Left);
        }
    }

    fn clear(&mut self) {
        (self.drawn, self.sheet, self.look, self.now) = (None, None, None, 0);
        self.search_waits = false;
        // First of all, so that nothing unblurred, or no longer black, shows through.
        if self.fades() {
            self.fade_start(0);
        }
        for h in self.line.take().into_iter().chain(self.blurs.drain(..)) {
            unsafe {
                let _ = DestroyWindow(h);
            }
        }
    }

    /// Looks where the panels are. True if they are where they were the last time.
    fn find(&mut self) -> bool {
        let start = self.host(Which::Start);
        let found = self.host(Which::Search).and_then(|h| self.finder.panels(h, start));
        self.asked = self.time();
        let same = found == self.found;
        self.found = found;
        same
    }

    /// Looks where the panels are, and draws around them. False if they are not to be found now.
    fn update(&mut self, turn: f32) -> bool {
        let same = self.find();
        let Some(search) = self.host(Which::Search) else { return false };
        let Some((panels, work, dpi)) = self.found.clone() else { return false };
        // It has been closed meanwhile, and the notice is still on its way.
        if cloaked(search) || self.slides && !same {
            return false;
        }
        self.slides = false;
        self.surround(&panels, rect(place(search)), work, dpi, turn)
    }

    /// Draws around the panels. False if that cannot be done.
    fn surround(&mut self, panels: &[Rect], search: Rect, work: Rect, dpi: u32, turn: f32) -> bool {
        let waits = self.style.theme == Theme::Dark && results_reach_past(panels, search, dpi);
        // Solid before the black gets narrower, and see-through only when it is wide enough.
        if waits && !self.search_waits {
            self.search_waits = true;
            self.fade_start(self.now);
        }
        let done = self.draw_around(panels, work, dpi, turn);
        if done && !waits && self.search_waits {
            self.search_waits = false;
            self.fade_start(self.now);
        }
        done
    }

    fn draw_around(&mut self, panels: &[Rect], work: Rect, dpi: u32, turn: f32) -> bool {
        let (drawing, all, at) = drawing_of(look_of(&self.style, dpi, turn), panels, work);
        if self.drawn.as_ref().is_some_and(|d| d.0 == drawing && d.1 == at) {
            return true;
        }
        if self.blurs() && !self.place_blurs(panels) {
            return false;
        }
        let Some(h) = self.line.or_else(|| make(None, true).ok()) else { return false };
        self.line = Some(h);
        let Some(put) = self.show(h, drawing, all, at) else { return false };
        let shown = unsafe { SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, STAY | SWP_SHOWWINDOW) }.is_ok();
        // Without the black, Start must stay solid.
        self.style.theme != Theme::Dark || put && shown
    }

    /// Paints it. None if there is no memory for it, false if Windows does not take the picture.
    fn show(&mut self, h: HWND, drawing: Drawing, all: Rect, at: Rect) -> Option<bool> {
        let same_size = self.drawn.as_ref().is_some_and(|d| (d.1.w, d.1.h) == (at.w, at.h));
        let mut sheet = self.sheet.take().filter(|_| same_size).or_else(|| Layer::new(at.w, at.h))?;
        draw(&drawing, all, at, sheet.pixels());
        let put = paint::put(h, at, &sheet, self.line_strength());
        self.sheet = (drawing.turn != 0.0).then_some(sheet);
        self.drawn = Some((drawing, at));
        Some(put)
    }

    /// Moves Liquid's light on, and paints once more when it has run.
    fn move_light(&mut self, turn: f32) {
        if let Some(h) = self.line
            && let Some((d, at)) = &self.drawn
            && d.turn != turn
        {
            // Only Floating's window is larger than what it is around.
            let (drawing, at) = (Drawing { turn, ..d.clone() }, *at);
            self.show(h, drawing, at, at);
        }
    }

    fn place_blurs(&mut self, panels: &[Rect]) -> bool {
        for h in self.blurs.drain(panels.len().min(self.blurs.len())..) {
            unsafe {
                let _ = DestroyWindow(h);
            }
        }
        while self.blurs.len() < panels.len() {
            let Ok(h) = make(None, true) else { return false };
            self.blurs.push(h);
        }
        self.blurs.iter().zip(panels).all(|(&h, p)| {
            corners(h, 2);
            unsafe {
                let _ = SetLayeredWindowAttributes(h, COLORREF(0), strength(self.now), LWA_ALPHA);
                set_blur(h, self.style.dark) && SetWindowPos(h, Some(HWND_TOPMOST), p.x, p.y, p.w, p.h, SWP_NOACTIVATE | SWP_SHOWWINDOW).is_ok()
            }
        })
    }

    fn set_strength(&mut self, percent: u32) {
        self.now = percent;
        for h in &self.blurs {
            unsafe {
                let _ = SetLayeredWindowAttributes(*h, COLORREF(0), strength(percent), LWA_ALPHA);
            }
        }
        if self.fades() {
            self.fade_start(percent);
        }
        if let Some(h) = self.line {
            paint::fade(h, self.line_strength());
        }
    }

    /// Brings all up to date. Returns when it has to look again, None if only something new can change it.
    fn step(&mut self) -> Option<u64> {
        let now = self.time();
        let percent = self.seen.strength(now, self.style.smooth);
        let next = self.seen.next(now, self.style.smooth, self.has_light());
        if !self.seen.is_open() || next.is_some_and(|t| t > now) {
            return next;
        }
        // The phone's panel has come or gone. Start moves with it.
        if self.look.is_none() && self.finder.phone && now >= self.asked + WATCH_MS && !self.find() {
            self.clear();
            (self.slides, self.look) = (true, Some(now));
            return Some(now + AGAIN_MS);
        }
        if let Some(since) = self.look {
            if self.update(self.turn(now)) {
                self.look = None;
            } else {
                // Rather nothing than a line at the wrong place.
                self.clear();
                let early = now < since + GIVE_UP_MS;
                // The phone's panel can take longer.
                if early || self.finder.phone {
                    self.look = Some(since);
                    return Some(now + if early { AGAIN_MS } else { WATCH_MS });
                }
                return None;
            }
        }
        // Not when the panel was not found.
        if self.drawn.is_some() && percent != self.now {
            self.set_strength(percent);
        }
        self.move_light(self.turn(now));
        next.or_else(|| self.finder.phone.then_some(self.asked + WATCH_MS))
    }
}

fn run(style: Style, says: Receiver<Say>, wake: &OwnedHandle) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let _hooks = [EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED, EVENT_SYSTEM_FOREGROUND].map(|e| Hook::new(on_event, e, 0, 0));
    let mut stage = Stage { style, hosts: Vec::new(), others: Vec::new(), seen: Seen::new(), finder: Finder::default(), look: None, found: None, asked: 0, slides: false, line: None, blurs: Vec::new(), drawn: None, sheet: None, search_waits: false, now: 0, start: Instant::now() };
    // Of a run that was killed.
    restore();
    for h in core_windows() {
        if stage.know(h) == Some(Which::Search) && !cloaked(h) {
            stage.note(Notice::Shown(Which::Search));
        }
    }
    let done = 'run: loop {
        loop {
            match says.try_recv() {
                Ok(Say::Set(s)) => stage.set(s),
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

    const STYLE: Style = Style { theme: Theme::Outline, accent: [255, 90, 0], dark: true, opacity: 100, blur: true, smooth: true };

    /// At its usual opacity.
    fn style(theme: Theme) -> Style {
        let opacity = match theme {
            Theme::Dark => 70,
            Theme::Frosted | Theme::Liquid => 80,
            _ => 100,
        };
        Style { theme, opacity, ..STYLE }
    }

    /// Five seconds old, and without Start's windows: the panel is never found.
    fn stage(theme: Theme) -> Stage {
        let start = Instant::now().checked_sub(Duration::from_secs(5)).unwrap();
        Stage { style: style(theme), hosts: Vec::new(), others: Vec::new(), seen: Seen::new(), finder: Finder::default(), look: None, found: None, asked: 0, slides: false, line: None, blurs: Vec::new(), drawn: None, sheet: None, search_waits: false, now: 0, start }
    }

    #[test]
    fn start_stays_solid_when_the_panel_is_not_found() {
        for theme in [Theme::Frosted, Theme::Dark, Theme::Liquid] {
            let mut s = stage(theme);
            s.seen.note(Notice::Shown(Which::Search), 0);
            s.look = Some(0);
            // It gives up. Whatever wakes it later must not fade Start with nothing below.
            assert_eq!((s.step(), s.look, s.now), (None, None, 0), "{theme:?}");
            assert_eq!((s.step(), s.now), (None, 0), "{theme:?}");
        }
    }

    /// Drawn around a small panel, 200 ms after it stands. Its window stays hidden.
    fn drawn(theme: Theme) -> Stage {
        let mut s = stage(theme);
        s.seen.note(Notice::Shown(Which::Search), 4500);
        let h = make(None, true).unwrap();
        s.line = Some(h);
        let (panel, work) = (Rect { x: 100, y: 100, w: 200, h: 100 }, Rect { x: 0, y: 0, w: 800, h: 600 });
        let (drawing, all, at) = drawing_of(look_of(&s.style, 96, s.turn(s.time())), &[panel], work);
        assert_eq!(s.show(h, drawing, all, at), Some(true));
        s
    }

    #[test]
    fn the_picture_is_there_only_while_the_light_runs() {
        let mut s = drawn(Theme::Liquid);
        let first = s.sheet.as_ref().unwrap().dc;
        let before = s.drawn.as_ref().unwrap().0.turn;
        s.start -= Duration::from_millis(20);
        assert!(s.step().is_some());
        // Painted again, in the same picture.
        assert!(s.drawn.as_ref().unwrap().0.turn > before);
        assert_eq!(s.sheet.as_ref().unwrap().dc, first);
        s.start -= Duration::from_secs(1);
        assert_eq!(s.step(), None);
        assert!(s.sheet.is_none() && s.drawn.as_ref().unwrap().0.turn == 0.0);
        // Closed in the middle of it.
        let mut s = drawn(Theme::Liquid);
        s.note(Notice::Hidden(Which::Search));
        assert!(s.sheet.is_none() && s.line.is_none() && s.step().is_none());
        // The others have no light.
        let mut s = drawn(Theme::Dark);
        assert!(s.sheet.is_none() && s.step().is_none());
    }

    #[test]
    fn the_black_has_its_full_strength_at_once_and_the_others_fade_in() {
        let strength = |theme| stage(theme).line_strength();
        assert_eq!([strength(Theme::Dark), strength(Theme::Liquid), strength(Theme::Frosted)], [255, 0, 0]);
    }

    /// Windows of ours in place of Start's two, off the screen and as if Start were open.
    fn with_hosts(theme: Theme) -> (Stage, [HWND; 2]) {
        let mut s = stage(theme);
        let both = [Which::Start, Which::Search].map(|which| {
            let h = make(None, true).unwrap();
            unsafe { SetPropW(h, MARK, Some(HANDLE(1 as _))) }.unwrap();
            let process = unsafe { OwnedHandle::from_raw_handle(CreateEventW(None, true, false, None).unwrap().0) };
            s.hosts.push(Host { h, which, process, _moves: Hook::new(on_event, EVENT_OBJECT_LOCATIONCHANGE, std::process::id(), 0) });
            h
        });
        (s, both)
    }

    /// Start, its results and the search window, as measured at 125 %, but off the screen.
    const WORK: Rect = Rect { x: -21920, y: 0, w: 1920, h: 1020 };
    const NARROW: Rect = Rect { x: -21362, y: 97, w: 803, h: 908 };
    const WIDE: Rect = Rect { x: -21445, y: 97, w: 970, h: 908 };
    const WINDOW: Rect = Rect { x: -21460, y: 82, w: 1000, h: 938 };

    #[test]
    fn wider_results_get_see_through_only_over_black() {
        let (mut s, both) = with_hosts(Theme::Dark);
        assert!(s.surround(&[NARROW], WINDOW, WORK, 120, 0.0));
        s.set_strength(100);
        assert_eq!(both.map(alpha_of), [Some(178), Some(255)]);
        // The user types. First with a window that cannot be painted.
        let gone = make(None, true).unwrap();
        unsafe { DestroyWindow(gone) }.unwrap();
        let line = s.line.replace(gone);
        assert!(!s.surround(&[WIDE], WINDOW, WORK, 120, 0.0));
        assert_eq!(alpha_of(both[1]), Some(255));
        s.line = line;
        s.drawn = None;
        assert!(s.surround(&[WIDE], WINDOW, WORK, 120, 0.0));
        assert_eq!(alpha_of(both[1]), Some(178));
        // Back to Start: solid before the black gets narrower, so also when that fails.
        let line = s.line.replace(gone);
        assert!(!s.surround(&[NARROW], WINDOW, WORK, 120, 0.0));
        assert_eq!(both.map(alpha_of), [Some(178), Some(255)]);
        s.line = line;
        s.clear();
        assert_eq!(both.map(alpha_of), [Some(255); 2]);
        both.iter().for_each(|h| unsafe { DestroyWindow(*h) }.unwrap());
    }

    #[test]
    fn otherwise_both_windows_get_see_through_together() {
        for (theme, panel, alpha) in [(Theme::Dark, WIDE, 178), (Theme::Frosted, NARROW, 204), (Theme::Liquid, NARROW, 204)] {
            let (mut s, both) = with_hosts(theme);
            assert!(s.surround(&[panel], WINDOW, WORK, 120, 0.0));
            s.set_strength(100);
            assert_eq!(both.map(alpha_of), [Some(alpha); 2], "{theme:?}");
            s.clear();
            both.iter().for_each(|h| unsafe { DestroyWindow(*h) }.unwrap());
        }
    }

    /// Off the screen, as if a phone were linked. `told`: where the panels are found, one after the other.
    fn with_phone(theme: Theme, told: &[&[Rect]]) -> (Stage, [HWND; 2]) {
        let (mut s, both) = with_hosts(theme);
        s.finder.phone = true;
        s.finder.told = told.iter().map(|p| (!p.is_empty()).then(|| (p.to_vec(), WORK, 96))).collect();
        s.seen.note(Notice::Shown(Which::Search), 0);
        s.look = Some(s.time());
        (s, both)
    }

    fn passes(s: &mut Stage, ms: u64) {
        s.start -= Duration::from_millis(ms);
    }

    fn end(mut s: Stage, both: [HWND; 2]) {
        s.clear();
        both.iter().for_each(|h| unsafe { DestroyWindow(*h) }.unwrap());
    }

    const ALONE: Rect = Rect { x: -21300, y: 97, w: 834, h: 866 };
    const WITH_PHONE: [Rect; 2] = [Rect { x: -21441, ..ALONE }, Rect { x: -20603, w: 278, ..ALONE }];

    #[test]
    fn the_theme_follows_a_phones_panel_while_start_is_open() {
        for (theme, blurred) in [(Theme::Frosted, true), (Theme::Liquid, true), (Theme::Dark, false)] {
            let halfway = [Rect { x: -21400, ..ALONE }];
            let (mut s, both) = with_phone(theme, &[&[ALONE], &[ALONE], &halfway, &[], &WITH_PHONE, &WITH_PHONE]);
            let blurs = |s: &Stage| s.blurs.iter().map(|h| rect(place(*h))).collect::<Vec<_>>();
            let parts = |s: &Stage| s.drawn.as_ref().map_or(0, |d| d.0.parts.len());
            // It looks again by itself, and nothing changes.
            let now = s.time();
            assert!(s.step().is_some_and(|t| t >= now + WATCH_MS));
            passes(&mut s, WATCH_MS);
            assert!(s.step().is_some());
            assert_eq!((parts(&s), s.now, s.blurs.len()), (1, 100, blurred as usize), "{theme:?}");
            // It opens: nothing at a wrong place, and Start is solid.
            passes(&mut s, WATCH_MS);
            for _ in 0..3 {
                assert!(s.step().is_some());
                assert!(s.drawn.is_none() && s.line.is_none() && s.blurs.is_empty(), "{theme:?}");
                assert_eq!(both.map(alpha_of), [Some(255); 2], "{theme:?}");
                passes(&mut s, AGAIN_MS);
            }
            assert!(s.step().is_some());
            assert_eq!((parts(&s), s.now), (2, 100), "{theme:?}");
            assert_eq!(blurs(&s), if blurred { WITH_PHONE.to_vec() } else { Vec::new() }, "{theme:?}");
            // The user types: the results have one panel, and that is a notice from Windows.
            s.finder.told = vec![Some((vec![ALONE], WORK, 96))];
            s.finder.phone = false;
            s.note(Notice::Hidden(Which::Start));
            assert_eq!(s.step(), None);
            assert_eq!((parts(&s), blurs(&s)), (1, if blurred { vec![ALONE] } else { Vec::new() }), "{theme:?}");
            end(s, both);
        }
    }

    #[test]
    fn it_goes_on_looking_only_with_a_phone_and_while_start_is_open() {
        for (phone, again) in [(false, false), (true, true)] {
            // Found, and not found for long.
            for told in [&[ALONE][..], &[]] {
                let (mut s, both) = with_phone(Theme::Outline, &[told]);
                s.finder.phone = phone;
                s.look = Some(0);
                let now = s.time();
                assert_eq!(s.step().is_some_and(|t| t >= now + WATCH_MS), again);
                passes(&mut s, WATCH_MS);
                assert_eq!(s.step().is_some(), again);
                // It opens late.
                if told.is_empty() {
                    s.finder.told = vec![Some((WITH_PHONE.to_vec(), WORK, 96))];
                    s.step();
                    assert_eq!(s.drawn.is_some(), again);
                }
                s.note(Notice::Hidden(Which::Search));
                assert_eq!(s.step(), None);
                end(s, both);
            }
        }
    }

    #[test]
    fn without_blur_liquid_leaves_start_solid() {
        let mut s = stage(Theme::Liquid);
        assert!(s.fades() && s.blurs());
        s.style = Style { opacity: 100, blur: false, ..s.style };
        assert!(!s.fades() && !s.blurs() && s.has_light());
        let s = stage(Theme::Dark);
        assert!(s.fades() && !s.blurs());
    }

    #[test]
    fn nothing_stays_when_the_program_of_start_ends() {
        for which in [Which::Start, Which::Search] {
            let mut s = stage(Theme::Outline);
            let process = unsafe { OwnedHandle::from_raw_handle(CreateEventW(None, true, false, None).unwrap().0) };
            s.hosts.push(Host { h: HWND::default(), which, process, _moves: Hook::new(on_event, EVENT_OBJECT_LOCATIONCHANGE, std::process::id(), 0) });
            s.seen.note(Notice::Shown(Which::Search), 0);
            s.forget(0);
            assert!(!s.seen.is_open() && s.look.is_none(), "{which:?}");
        }
    }

    /// One that hangs would undo what the next one has done. Needs no key.
    #[test]
    #[ignore]
    fn the_next_one_waits_until_the_last_one_is_gone() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let last = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let t = StartMenu::start(STYLE).unwrap();
        assert!(!t.stop());
        drop(last);
        let since = Instant::now();
        while t.set(STYLE) {
            assert!(since.elapsed() < Duration::from_secs(3));
            sleep(Duration::from_millis(20));
        }
    }

    /// For a thread that does not answer. The rest is undone by it, or by the next start.
    #[test]
    #[ignore]
    fn it_can_be_made_solid_without_the_thread() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let h = host(Which::Search);
        assert!(can_fade(h));
        unsafe { SetLayeredWindowAttributes(h, COLORREF(0), 128, LWA_ALPHA) }.unwrap();
        make_solid();
        assert_eq!(alpha_of(h), Some(255));
        restore();
        assert_eq!(alpha_of(h), None);
    }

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

    fn style_of(h: HWND) -> isize {
        unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) }
    }

    /// Percent of 255, None if it has none of its own.
    fn alpha_of(h: HWND) -> Option<u8> {
        let mut a = 0;
        unsafe { GetLayeredWindowAttributes(h, None, Some(&mut a), None) }.is_ok().then_some(a)
    }

    /// Needs no key: Start stays closed.
    #[test]
    #[ignore]
    fn a_forced_end_is_undone() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let both = [host(Which::Start), host(Which::Search)];
        let before = both.map(style_of);
        for h in both {
            assert!(can_fade(h));
            unsafe { SetLayeredWindowAttributes(h, COLORREF(0), 128, LWA_ALPHA) }.unwrap();
        }
        assert_eq!(both.map(alpha_of), [Some(128); 2]);
        // A Paddock that starts later.
        restore();
        assert_eq!((both.map(style_of), both.map(alpha_of)), (before, [None; 2]));
        assert!(both.iter().all(|h| unsafe { GetPropW(*h, MARK) }.is_invalid()));
    }

    /// One that something else has made see-through is not ours to undo.
    #[test]
    #[ignore]
    fn only_what_is_marked_is_undone() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let h = host(Which::Search);
        assert!(can_fade(h));
        unsafe { RemovePropW(h, MARK) }.unwrap();
        assert!(!can_fade(h));
        restore();
        assert_eq!(alpha_of(h), Some(255));
        unsafe { SetPropW(h, MARK, Some(HANDLE(1 as _))) }.unwrap();
        restore();
        assert_eq!(alpha_of(h), None);
    }

    #[test]
    #[ignore]
    fn start_is_solid_again_after_frosted() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let both = [host(Which::Start), host(Which::Search)];
        for (theme, alpha, blurred) in [(Theme::Frosted, 204, true), (Theme::Dark, 178, false), (Theme::Liquid, 204, true)] {
            assert!(cloaked(both[1]), "Start is open");
            let (style, before) = (style(theme), both.map(style_of));
            let t = StartMenu::start(style).unwrap();
            sleep(Duration::from_millis(300));
            assert_eq!(both.map(alpha_of), [Some(255); 2], "{theme:?}");
            press(900);
            let (open, places) = (both.map(alpha_of), shown().iter().map(|h| rect(place(*h))).collect::<Vec<_>>());
            let found = Finder::default().panels(both[1], Some(both[0]));
            let window = rect(place(both[1]));
            press(100);
            let (closed, left) = (both.map(alpha_of), shown().len());
            sleep(Duration::from_millis(500));
            // Closed again at once, perhaps while the light runs.
            press(250);
            press(100);
            let (soon_closed, soon_left) = (both.map(alpha_of), shown().len());
            assert!(t.stop());
            assert_eq!((soon_closed, soon_left), ([Some(255); 2], 0), "{theme:?}");
            let (panels, work, dpi) = found.expect("no panel");
            let results = if theme == Theme::Dark && results_reach_past(&panels, window, dpi) { 255 } else { alpha };
            assert_eq!((open, closed, left), ([Some(alpha), Some(results)], [Some(255); 2], 0), "{theme:?}");
            let line = drawing_of(look_of(&style, dpi, 0.0), &panels, work).2;
            // With a phone's panel open there are two.
            assert!(places.contains(&line) && panels.iter().all(|p| places.contains(p) == blurred), "{theme:?}");
            assert_eq!(places.len(), 1 + if blurred { panels.len() } else { 0 }, "{theme:?}");
            assert_eq!((both.map(style_of), both.map(alpha_of)), (before, [None; 2]), "{theme:?}");
            assert!(both.iter().all(|h| unsafe { GetPropW(*h, MARK) }.is_invalid()));
            sleep(Duration::from_millis(500));
        }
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
        let (panels, work, dpi) = Finder::default().panels(search, Some(host(Which::Start))).expect("no panel");
        let at = drawing_of(look_of(&STYLE, dpi, 0.0), &panels, work).2;
        let places: Vec<_> = all.iter().map(|h| rect(place(*h))).collect();
        press(100);
        let left = shown().len();
        assert_eq!(places, [at]);
        assert_eq!((front.as_str(), left), ("SearchHost.exe", 0));
        assert!(t.stop());
        assert!(ours().is_empty());
    }
}
