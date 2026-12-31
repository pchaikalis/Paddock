//! The windows that give the Windows taskbar its theme: a click-through drawing over each taskbar,
//! and blurred windows below it. One thread has them all. The drawings are owned by Explorer's
//! windows, which ties this thread to Explorer's: it must not do anything that can take long.
//! It fades the taskbar too. It exists only while there is something for it to do.
//! See docs/superpowers/specs/2026-12-31-taskbar-themes-design.md.

use super::paint::{self, Layer};
use super::steps::next_frame;
use super::taskbar::{THREAD, place, rect, screen_of, try_change};
use super::{from_wide, ui};
use crate::layout::Rect;
use crate::taskbar::{Shape, Theme, sliding};
use crate::taskbar_theme::{Drawing, Fade, Use, belongs_to_taskbar, floor_of, paint as draw, parts_or_whole, room};
use std::cell::{Cell, RefCell};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, PWSTR, Result, s, w};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    pub theme: Theme,
    pub accent: [u8; 3],
    pub dark: bool,
    /// Of the taskbar, in percent.
    pub opacity: u32,
    pub fade: bool,
    pub smooth: bool,
}

enum Say {
    Set(Style),
    /// None: nothing is drawn.
    Follow(isize, Option<Vec<Shape>>),
    Mouse(Option<isize>),
    End(Sender<()>),
}

#[derive(Clone)]
pub struct Themes {
    says: Sender<Say>,
    wake: Arc<OwnedHandle>,
    /// From then on this one changes no taskbar any more.
    ended: Arc<AtomicBool>,
}

/// The one that runs.
static CURRENT: Mutex<Option<Themes>> = Mutex::new(None);
/// While fading: where the taskbars are, for the thread that notices the mouse.
static FADING: AtomicBool = AtomicBool::new(false);
static PLACES: Mutex<Vec<(isize, Rect)>> = Mutex::new(Vec::new());

/// Some programs fill the screen only after they have come to the front.
const AGAIN: Duration = Duration::from_millis(200);
/// When to try again what another thread has held up.
const LATE_MS: u64 = 30;
const CLASS: PCWSTR = w!("PaddockTheme");
const FLASH: usize = 0x8006;

thread_local! {
    /// Another window has come to the front, or a taskbar has another place among them.
    static FRONT: Cell<bool> = const { Cell::new(false) };
    /// A taskbar has moved.
    static MOVED: Cell<bool> = const { Cell::new(false) };
    static ATTENTION: Cell<bool> = const { Cell::new(false) };
    static BARS: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) };
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn window(h: isize) -> HWND {
    HWND(h as *mut _)
}

impl Themes {
    pub fn start(style: Style) -> Option<Themes> {
        let wake = Arc::new(unsafe { OwnedHandle::from_raw_handle(CreateEventW(None, false, false, None).ok()?.0) });
        let (says, rx) = channel();
        let ended = Arc::new(AtomicBool::new(false));
        let (theirs, end) = (wake.clone(), ended.clone());
        std::thread::Builder::new().name(THREAD.into()).stack_size(128 * 1024).spawn(move || run(style, rx, &theirs, end)).ok()?;
        let t = Themes { says, wake, ended };
        *lock(&CURRENT) = Some(t.clone());
        Some(t)
    }

    fn say(&self, s: Say) {
        let _ = self.says.send(s);
        unsafe {
            let _ = SetEvent(HANDLE(self.wake.as_raw_handle()));
        }
    }

    pub fn set(&self, s: Style) {
        self.say(Say::Set(s));
    }

    /// Its windows are gone when this returns, unless something hangs.
    pub fn stop(&self) {
        *lock(&CURRENT) = None;
        self.ended.store(true, Ordering::Relaxed);
        FADING.store(false, Ordering::Relaxed);
        let (tx, rx) = channel();
        self.say(Say::End(tx));
        let _ = rx.recv_timeout(Duration::from_secs(1));
    }
}

fn say(s: Say) {
    if let Some(t) = &*lock(&CURRENT) {
        t.say(s);
    }
}

/// The parts a taskbar has from now on, empty for all of it. None if they are not known.
pub fn follow(bar: HWND, shapes: Option<&[Shape]>) {
    say(Say::Follow(bar.0 as isize, shapes.map(<[_]>::to_vec)));
}

fn taskbar_at(places: &[(isize, Rect)], x: i32, y: i32) -> Option<isize> {
    places.iter().find(|(_, r)| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h).map(|p| p.0)
}

thread_local!(static LAST: Cell<Option<isize>> = const { Cell::new(None) });

/// Whether `mouse_at` is needed. For every movement of the mouse, on the thread that gets them.
pub fn wants_mouse() -> bool {
    let wants = FADING.load(Ordering::Relaxed);
    if !wants {
        LAST.set(None);
    }
    wants
}

/// Where the mouse is now, on the same thread.
pub fn mouse_at(x: i32, y: i32) {
    let on = taskbar_at(&lock(&PLACES), x, y);
    if LAST.replace(on) != on {
        say(Say::Mouse(on));
    }
}

// ---- Blur ----

/// Whether Windows can show what is behind a window blurred.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Blur {
    Yes,
    /// Transparency effects are off, or high contrast is on.
    Off,
    Refused,
}

#[repr(C)]
struct Accent {
    state: i32,
    flags: i32,
    /// ABGR.
    tint: u32,
    animation: i32,
}

#[repr(C)]
struct Attribute {
    which: i32,
    data: *mut Accent,
    size: usize,
}

/// Not documented by Microsoft, so it may be missing or refuse. Only for our own windows.
fn set_blur(h: HWND, dark: bool) -> bool {
    let mut a = Accent { state: 4, flags: 0, tint: if dark { 0x4030_2830 } else { 0x40F0_F0F0 }, animation: 0 };
    let mut what = Attribute { which: 19, data: &mut a, size: size_of::<Accent>() };
    unsafe {
        let Some(f) = GetModuleHandleW(w!("user32.dll")).ok().and_then(|m| GetProcAddress(m, s!("SetWindowCompositionAttribute"))) else { return false };
        let f = std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn(HWND, *mut Attribute) -> i32>(f);
        f(h, &mut what) != 0
    }
}

pub fn blur() -> Blur {
    static WORKS: OnceLock<bool> = OnceLock::new();
    let works = || {
        let Ok(h) = make(None, false) else { return false };
        let works = set_blur(h, true);
        unsafe {
            let _ = DestroyWindow(h);
        }
        works
    };
    if !ui::transparency() {
        Blur::Off
    } else if *WORKS.get_or_init(works) {
        Blur::Yes
    } else {
        Blur::Refused
    }
}

/// Asks Windows only if the theme needs it.
pub fn blur_for(theme: Theme) -> Blur {
    if theme == Theme::Frosted { blur() } else { Blur::Yes }
}

// ---- Windows ----

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ if msg == shell_message() => {
            if wp.0 == FLASH {
                ATTENTION.set(true);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

fn shell_message() -> u32 {
    static ID: OnceLock<u32> = OnceLock::new();
    *ID.get_or_init(|| unsafe { RegisterWindowMessageW(w!("SHELLHOOK")) })
}

/// Hidden at first. With an owner it is a drawing, otherwise one to be blurred.
fn make(owner: Option<HWND>, topmost: bool) -> Result<HWND> {
    unsafe {
        let inst = GetModuleHandleW(None)?;
        // Fails if it is there already.
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst.into(), lpszClassName: CLASS, hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0), ..Default::default() });
        let mut ex = WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_LAYERED;
        if topmost {
            ex |= WS_EX_TOPMOST;
        }
        CreateWindowExW(ex, CLASS, None, WS_POPUP, 0, 0, 1, 1, owner, None, Some(inst.into()), None)
    }
}

fn is_topmost(h: HWND) -> bool {
    let style = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) };
    style & WS_EX_TOPMOST.0 as isize != 0
}

const STAY: SET_WINDOW_POS_FLAGS = SET_WINDOW_POS_FLAGS(SWP_NOMOVE.0 | SWP_NOSIZE.0 | SWP_NOACTIVATE.0 | SWP_NOOWNERZORDER.0);

/// What belongs to one taskbar.
struct Over {
    bar: HWND,
    shapes: Option<Vec<Shape>>,
    line: Option<HWND>,
    /// What it shows, and where.
    drawn: Option<(Drawing, Rect)>,
    blurs: Vec<HWND>,
    used: Use,
    fade: Fade,
    /// Percent of the strength now.
    now: u32,
    /// The taskbar itself could not get it yet.
    late: bool,
}

impl Drop for Over {
    fn drop(&mut self) {
        self.clear();
    }
}

impl Over {
    fn clear(&mut self) {
        self.drawn = None;
        for h in self.line.take().into_iter().chain(self.blurs.drain(..)) {
            unsafe {
                let _ = DestroyWindow(h);
            }
        }
    }

    fn hide(&mut self) {
        self.drawn = None;
        for h in self.line.iter().chain(&self.blurs) {
            unsafe {
                let _ = ShowWindow(*h, SW_HIDE);
            }
        }
    }

    /// Draws it as it has to be, if it is not so already.
    fn update(&mut self, style: &Style) {
        if style.theme == Theme::Plain {
            self.clear();
            return;
        }
        // They go with their owner.
        if self.line.is_some_and(|h| !unsafe { IsWindow(Some(h)) }.as_bool()) {
            self.clear();
        }
        let (at, screen, dpi) = (rect(place(self.bar)), rect(screen_of(self.bar)), unsafe { GetDpiForWindow(self.bar) });
        let shown = unsafe { IsWindowVisible(self.bar) }.as_bool() && at.w > 0 && sliding(at, screen, dpi).is_none();
        let Some(shapes) = self.shapes.as_ref().filter(|_| shown) else {
            self.hide();
            return;
        };
        let drawing = Drawing { theme: style.theme, parts: parts_or_whole(shapes, at), accent: style.accent, dpi };
        if self.drawn.as_ref().is_some_and(|d| d.0 == drawing && d.1 == at) {
            return;
        }
        if style.theme == Theme::Frosted {
            self.place_blurs(&drawing, at, style.dark);
        } else {
            self.blurs.drain(..).for_each(|h| unsafe {
                let _ = DestroyWindow(h);
            });
        }
        let area = room(style.theme, at, screen, dpi);
        let top = is_topmost(self.bar);
        let Some(h) = self.line.or_else(|| make(Some(self.bar), top).ok()) else { return };
        self.line = Some(h);
        let Some(mut sheet) = Layer::new(area.w, area.h) else { return };
        draw(&drawing, at, area, sheet.pixels());
        paint::put(h, area, &sheet, strength(self.now));
        self.drawn = Some((drawing, at));
        self.order();
        unsafe {
            if !IsWindowVisible(h).as_bool() {
                let _ = SetWindowPos(h, None, 0, 0, 0, 0, STAY | SWP_NOZORDER | SWP_SHOWWINDOW);
            }
        }
    }

    fn place_blurs(&mut self, d: &Drawing, at: Rect, dark: bool) {
        while self.blurs.len() > d.parts.len() {
            if let Some(h) = self.blurs.pop() {
                unsafe {
                    let _ = DestroyWindow(h);
                }
            }
        }
        while self.blurs.len() < d.parts.len() {
            let Ok(h) = make(None, false) else { return };
            unsafe {
                let none = 0xFFFF_FFFEu32;
                let _ = DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR, (&raw const none).cast(), 4);
                let _ = SetLayeredWindowAttributes(h, COLORREF(0), strength(self.now), LWA_ALPHA);
            }
            self.blurs.push(h);
        }
        for (h, p) in self.blurs.iter().zip(&d.parts) {
            // 1: none, 3: small, 2: normal.
            let corners: i32 = match p.radius * 96 / d.dpi.max(1) as i32 {
                ..=1 => 1,
                2..=5 => 3,
                _ => 2,
            };
            set_blur(*h, dark);
            unsafe {
                let _ = DwmSetWindowAttribute(*h, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const corners).cast(), 4);
                let _ = SetWindowPos(*h, Some(self.bar), at.x + p.rect.x, at.y + p.rect.y, p.rect.w, p.rect.h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
        }
    }

    /// Follows the taskbar when a program in full screen takes its place on top, and back.
    /// No more than that: an owned window that is moved without need can end up behind its owner.
    fn order(&self) {
        if self.drawn.is_none() {
            return;
        }
        let top = is_topmost(self.bar);
        unsafe {
            if let Some(h) = self.line {
                if is_topmost(h) != top {
                    let _ = SetWindowPos(h, Some(if top { HWND_TOPMOST } else { HWND_NOTOPMOST }), 0, 0, 0, 0, STAY);
                }
                // Under a program in full screen a new window begins above that one.
                if !top
                    && let Ok(above) = GetWindow(self.bar, GW_HWNDPREV)
                    && above != h
                {
                    let _ = SetWindowPos(h, Some(above), 0, 0, 0, 0, STAY);
                }
            }
            let mut next = self.bar;
            let below = self.blurs.iter().all(|_| {
                next = GetWindow(next, GW_HWNDNEXT).unwrap_or_default();
                self.blurs.contains(&next)
            });
            if !below {
                for h in &self.blurs {
                    let _ = SetWindowPos(*h, Some(self.bar), 0, 0, 0, 0, STAY);
                }
            }
        }
    }

    fn set_strength(&mut self, percent: u32, style: &Style, ended: &AtomicBool) {
        self.now = percent;
        if let Some(h) = self.line {
            paint::fade(h, strength(percent));
        }
        unsafe {
            for h in &self.blurs {
                let _ = SetLayeredWindowAttributes(*h, COLORREF(0), strength(percent), LWA_ALPHA);
            }
            // The taskbar's thread makes it a layered window. That one can wait for Explorer, this one must not.
            let done = try_change(|| ended.load(Ordering::Relaxed) || SetLayeredWindowAttributes(self.bar, COLORREF(0), (255 * style.opacity * percent / 10_000) as u8, LWA_ALPHA).is_ok());
            self.late = done.map_or(true, |ok| !ok && style.fade);
        }
    }
}

fn strength(percent: u32) -> u8 {
    (255 * percent.min(100) / 100) as u8
}

// ---- Notices ----

unsafe extern "system" fn on_event(_: HWINEVENTHOOK, event: u32, h: HWND, object: i32, _: i32, _: u32, _: u32) {
    // The windows of the desktop have another order: what is in front already can go full screen.
    if event == EVENT_SYSTEM_FOREGROUND || event == EVENT_OBJECT_REORDER && h == unsafe { GetDesktopWindow() } {
        FRONT.set(true);
    } else if event == EVENT_OBJECT_LOCATIONCHANGE && object == OBJID_WINDOW.0 && BARS.with_borrow(|b| b.contains(&(h.0 as isize))) {
        MOVED.set(true);
    }
}

struct Hook(HWINEVENTHOOK);

impl Hook {
    fn new(event: u32, pid: u32, thread: u32) -> Hook {
        Hook(unsafe { SetWinEventHook(event, event, None, Some(on_event), pid, thread, WINEVENT_OUTOFCONTEXT) })
    }
}

impl Drop for Hook {
    fn drop(&mut self) {
        unsafe {
            let _ = UnhookWinEvent(self.0);
        }
    }
}

/// Gets to know when a program asks for attention.
struct Ear(HWND);

impl Ear {
    fn new() -> Option<Ear> {
        shell_message();
        let h = make(None, false).ok()?;
        unsafe {
            let _ = RegisterShellHookWindow(h);
        }
        Some(Ear(h))
    }
}

impl Drop for Ear {
    fn drop(&mut self) {
        unsafe {
            let _ = DeregisterShellHookWindow(self.0);
            let _ = DestroyWindow(self.0);
        }
    }
}

fn program_of(h: HWND) -> String {
    let mut pid = 0;
    let (mut name, mut n) = ([0u16; 260], 260);
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut pid));
        if let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            let _ = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(name.as_mut_ptr()), &mut n);
            let _ = CloseHandle(p);
        }
    }
    from_wide(&name).rsplit('\\').next().unwrap_or_default().to_owned()
}

/// The monitor on which the taskbar, or something it has opened, is in front.
fn open_on() -> Option<HMONITOR> {
    let h = unsafe { GetForegroundWindow() };
    let mut class = [0u16; 128];
    unsafe { GetClassNameW(h, &mut class) };
    (!h.is_invalid() && belongs_to_taskbar(&from_wide(&class), &program_of(h))).then(|| unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) })
}

// ---- The thread ----

struct Stage {
    style: Style,
    bars: Vec<Over>,
    mouse: Option<isize>,
    open: Option<HMONITOR>,
    ear: Option<Ear>,
    /// Of the taskbars' own thread, and of Explorer.
    moves: Option<(Hook, Hook)>,
    ended: Arc<AtomicBool>,
    start: Instant,
}

impl Stage {
    fn now(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }

    fn follow(&mut self, h: isize, shapes: Option<Vec<Shape>>) {
        let now = self.now();
        self.bars.retain(|o| unsafe { IsWindow(Some(o.bar)) }.as_bool());
        match self.bars.iter_mut().find(|o| o.bar == window(h)) {
            Some(o) => o.shapes = shapes,
            None => {
                self.bars.push(Over { bar: window(h), shapes, line: None, drawn: None, blurs: Vec::new(), used: Use::default(), fade: Fade::new(now), now: 100, late: false });
                let mut pid = 0;
                let thread = unsafe { GetWindowThreadProcessId(window(h), Some(&mut pid)) };
                self.moves = Some((Hook::new(EVENT_OBJECT_LOCATIONCHANGE, pid, thread), Hook::new(EVENT_OBJECT_REORDER, pid, 0)));
                self.look_who_is_open();
            }
        }
        BARS.set(self.bars.iter().map(|o| o.bar.0 as isize).collect());
        self.note_places();
    }

    fn note_places(&self) {
        *lock(&PLACES) = if self.style.fade { self.bars.iter().map(|o| (o.bar.0 as isize, rect(place(o.bar)))).collect() } else { Vec::new() };
    }

    fn set(&mut self, style: Style) {
        let now = self.now();
        if style.fade != self.style.fade {
            // It starts, or ends, with all of it there.
            for o in &mut self.bars {
                o.fade = Fade::new(now);
                o.used = Use::default();
                o.set_strength(100, &style, &self.ended);
            }
        }
        let opacity = style.opacity != self.style.opacity;
        if style.dark != self.style.dark {
            self.bars.iter_mut().for_each(|o| o.drawn = None);
        }
        self.style = style;
        if opacity && style.fade {
            self.bars.iter_mut().for_each(|o| o.set_strength(o.now, &style, &self.ended));
        }
        self.listen();
    }

    /// Follows use only while it fades.
    fn listen(&mut self) {
        let fade = self.style.fade;
        if fade != self.ear.is_some() {
            self.ear = if fade { Ear::new() } else { None };
        }
        self.note_places();
        FADING.store(fade && !self.ended.load(Ordering::Relaxed), Ordering::Relaxed);
        self.look_who_is_open();
    }

    fn look_who_is_open(&mut self) {
        if self.style.fade {
            self.open = open_on();
        }
    }

    /// Brings all up to date. Returns when it has to look again, None if only something new can change it.
    fn step(&mut self) -> Option<u64> {
        let now = self.now();
        let attention = ATTENTION.take();
        let mut next: Option<u64> = None;
        for o in &mut self.bars {
            o.update(&self.style);
            if o.late {
                o.set_strength(o.now, &self.style, &self.ended);
            }
            if o.late {
                next = next.into_iter().chain([now + LATE_MS]).min();
            }
            if !self.style.fade {
                continue;
            }
            let on = |m: HMONITOR| unsafe { MonitorFromWindow(o.bar, MONITOR_DEFAULTTONEAREST) } == m;
            let used = Use { mouse: self.mouse == Some(o.bar.0 as isize), open: self.open.is_some_and(on) };
            if used != o.used {
                o.used = used;
                o.fade.note(used, now);
            }
            if attention {
                o.fade.attention(now);
            }
            let percent = o.fade.at(now, floor_of(self.style.opacity), self.style.smooth);
            if percent != o.now {
                o.set_strength(percent, &self.style, &self.ended);
            }
            next = o.fade.next(now, self.style.smooth).into_iter().chain(next).min();
        }
        next
    }
}

fn run(style: Style, says: Receiver<Say>, wake: &OwnedHandle, ended: Arc<AtomicBool>) {
    let _front = Hook::new(EVENT_SYSTEM_FOREGROUND, 0, 0);
    let mut stage = Stage { style, bars: Vec::new(), mouse: None, open: None, ear: None, moves: None, ended, start: Instant::now() };
    stage.listen();
    let mut again: Option<Instant> = None;
    let done = 'run: loop {
        while let Ok(s) = says.try_recv() {
            match s {
                Say::Set(s) => stage.set(s),
                Say::Follow(h, shapes) => stage.follow(h, shapes),
                Say::Mouse(m) => stage.mouse = m,
                Say::End(tx) => break 'run tx,
            }
        }
        if MOVED.take() {
            stage.note_places();
        }
        if FRONT.take() {
            again = Some(Instant::now() + AGAIN);
            stage.look_who_is_open();
            stage.bars.iter().for_each(Over::order);
        }
        if again.is_some_and(|t| t <= Instant::now()) {
            again = None;
            stage.look_who_is_open();
            stage.bars.iter().for_each(Over::order);
        }
        let next = stage.step();
        let now = stage.now();
        let ms = if next.is_some_and(|t| t <= now) {
            next_frame();
            0
        } else {
            let left = again.map(|t| t.saturating_duration_since(Instant::now()).as_millis() as u64 + 1);
            next.map(|t| t - now).into_iter().chain(left).min().map_or(INFINITE, |n| n as u32)
        };
        unsafe {
            MsgWaitForMultipleObjects(Some(&[HANDLE(wake.as_raw_handle())]), false, ms, QS_ALLINPUT);
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
        }
    };
    drop(stage);
    let _ = done.send(());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread::sleep;

    /// Those that show windows.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    const STYLE: Style = Style { theme: Theme::Outline, accent: [200, 100, 50], dark: true, opacity: 100, fade: false, smooth: false };

    #[test]
    fn the_mouse_is_on_one_taskbar_or_none() {
        let places = [(1, Rect { x: 0, y: 1032, w: 1920, h: 48 }), (2, Rect { x: 1920, y: 1020, w: 1920, h: 60 })];
        let at = |x, y| taskbar_at(&places, x, y);
        assert_eq!([at(0, 1032), at(1919, 1079), at(1920, 1032), at(3839, 1020)], [Some(1), Some(1), Some(2), Some(2)]);
        assert_eq!([at(0, 1031), at(1920, 1019), at(3840, 1050), at(-1, 1050)], [None; 4]);
    }

    fn all_of(class: PCWSTR) -> Vec<HWND> {
        let (mut all, mut last) = (Vec::new(), None);
        while let Ok(h) = unsafe { FindWindowExW(None, last, class, None) } {
            all.push(h);
            last = Some(h);
        }
        all.retain(|h| unsafe { IsWindowVisible(*h) }.as_bool());
        all
    }

    /// A program that is in front already goes full screen: no other window comes to the front.
    #[test]
    #[ignore]
    fn the_line_never_covers_a_full_screen_program() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        use windows::Win32::UI::HiDpi::*;
        unsafe {
            let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let window = |y, h, ex| CreateWindowExW(ex | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, w!("STATIC"), None, WS_POPUP | WS_VISIBLE | WINDOW_STYLE(0x100), 300, y, 800, h, None, None, None, None).unwrap();
            let pump = |ms| {
                let end = Instant::now() + Duration::from_millis(ms);
                while Instant::now() < end {
                    let mut msg = MSG::default();
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&msg);
                    }
                    sleep(Duration::from_millis(5));
                }
            };
            let (bar, film) = (window(500, 48, WS_EX_TOPMOST), window(400, 200, WINDOW_EX_STYLE(0)));
            let shape = |w| [Shape { rect: Rect { x: 10, y: 2, w, h: 44 }, radius: 4, key: 0 }];
            let t = Themes::start(STYLE).unwrap();
            follow(bar, Some(&shape(300)));
            pump(300);
            let order = || {
                let all = std::iter::successors(GetTopWindow(None).ok(), |h| GetWindow(*h, GW_HWNDNEXT).ok());
                let line = all_of(CLASS)[0];
                all.filter_map(|h| [(line, "line"), (film, "film"), (bar, "bar")].iter().find(|n| n.0 == h).map(|n| n.1)).collect::<Vec<_>>()
            };
            assert_eq!(order(), ["line", "bar", "film"]);
            // As Explorer does it: no longer on top, and behind the program.
            let step_back = || {
                let _ = SetWindowPos(bar, Some(HWND_NOTOPMOST), 0, 0, 0, 0, STAY);
                let _ = SetWindowPos(bar, Some(film), 0, 0, 0, 0, STAY);
            };
            step_back();
            pump(100);
            assert_eq!(order(), ["film", "line", "bar"]);
            // A button slides meanwhile.
            follow(bar, Some(&shape(340)));
            pump(100);
            assert_eq!(order(), ["film", "line", "bar"]);
            // The theme is chosen meanwhile.
            t.set(Style { theme: Theme::Plain, ..STYLE });
            pump(100);
            t.set(STYLE);
            pump(100);
            assert_eq!(order(), ["film", "line", "bar"]);
            let _ = SetWindowPos(bar, Some(HWND_TOPMOST), 0, 0, 0, 0, STAY);
            pump(100);
            assert_eq!(order(), ["line", "bar", "film"]);
            t.stop();
            let _ = DestroyWindow(film);
            let _ = DestroyWindow(bar);
        }
    }

    /// Shows windows for a moment, in place of a taskbar one of its own.
    #[test]
    #[ignore]
    fn theme_windows_are_beside_their_taskbar_and_take_no_clicks() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        use windows::Win32::UI::HiDpi::*;
        let pump = |ms| {
            let end = Instant::now() + Duration::from_millis(ms);
            while Instant::now() < end {
                let mut msg = MSG::default();
                while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
                    unsafe { DispatchMessageW(&msg) };
                }
                sleep(Duration::from_millis(5));
            }
        };
        unsafe {
            let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let ex = WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
            // Sticks to the lower edge, as a taskbar does, but far from the real one's.
            let bar = CreateWindowExW(ex, w!("STATIC"), None, WS_POPUP | WS_VISIBLE | WINDOW_STYLE(0x100), 300, 500, 800, 48, None, None, None, None).unwrap();
            pump(100);
            let parts = [(10, 300), (500, 200)].map(|(x, w)| Shape { rect: Rect { x, y: 2, w, h: 44 }, radius: 4, key: 0 });
            let t = Themes::start(STYLE).unwrap();
            follow(bar, Some(&parts));
            pump(300);
            let line = all_of(CLASS);
            assert_eq!(line.len(), 1);
            assert_eq!(rect(place(line[0])), rect(place(bar)));
            assert_eq!(GetWindow(line[0], GW_OWNER).unwrap(), bar);
            // Something else may be between them.
            let above = std::iter::successors(GetWindow(bar, GW_HWNDPREV).ok(), |h| GetWindow(*h, GW_HWNDPREV).ok());
            assert!(above.into_iter().any(|h| h == line[0]));
            assert_eq!(WindowFromPoint(POINT { x: 311, y: 520 }), bar);
            t.set(Style { theme: Theme::Frosted, ..STYLE });
            pump(300);
            let mut blurs = all_of(CLASS);
            blurs.retain(|h| *h != line[0]);
            let mut at: Vec<i32> = blurs.iter().map(|h| place(*h).left).collect();
            at.sort();
            assert_eq!(at, [310, 800]);
            assert!(blurs.contains(&GetWindow(bar, GW_HWNDNEXT).unwrap()));
            follow(bar, None);
            pump(200);
            assert!(all_of(CLASS).is_empty());
            follow(bar, Some(&parts[..1]));
            pump(200);
            assert_eq!(all_of(CLASS).len(), 2);
            t.stop();
            assert!(FindWindowExW(None, None, CLASS, None).is_err());
            let _ = DestroyWindow(bar);
        }
    }
}
