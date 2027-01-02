//! Shapes the Windows taskbar from outside: which parts of it show, and how solid it is. Nothing
//! runs inside Explorer. A thread reads where the buttons are and follows them; it exists only
//! while a layout is on. See docs/superpowers/specs/2026-12-30-taskbar-design.md.

use super::registry;
use super::steps::next_frame;
use super::taskbar_theme::{self, Style, Themes};
use super::worker::{Done, Outbox};
use crate::layout::Rect;
use crate::motion::{FLOW_MS, SHAPE_MS, ease};
use crate::taskbar::{HEAD_START, loose, Adjust, Before, Button, Cut, keys, Layout, Part, Shape, Theme, between, cut, during, flow, leave_classic, pair, part_of, reach, sliding};
use std::cell::Cell;
use std::collections::HashMap;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::{Arc, Mutex, PoisonError, TryLockError};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::{CreateEventW, SetEvent};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, Result, w};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wanted {
    pub layout: Layout,
    pub adjust: Adjust,
    /// The shapes move to a new place instead of jumping there.
    pub smooth: bool,
    /// None: nothing is drawn, and it does not fade.
    pub theme: Option<Style>,
}

impl Wanted {
    /// The shapes move as Liquid does.
    fn flows(&self) -> bool {
        self.smooth && self.theme.is_some_and(|t| t.theme == Theme::Liquid)
    }
}

/// Nothing but the look of the same shapes is new, so what moves can go on.
fn only_style(old: &Wanted, new: &Wanted) -> bool {
    let shape = |w: &Wanted| (w.layout, Adjust { opacity: 0, ..w.adjust }, w.smooth);
    old != new && shape(old) == shape(new)
}

enum Ask {
    Set(Wanted),
    /// Explorer has started again, or monitors or scaling changed.
    Again,
    /// Answers whether everything is undone.
    End(Sender<bool>),
}

/// Keeps the taskbars in the wanted look. They are normal again after `stop`.
pub struct Bars {
    asks: Sender<Ask>,
    wake: OwnedHandle,
    /// Set at the end, so that a check does not go on for long.
    ending: Arc<AtomicBool>,
}

/// Its thread's name, and that of the one that moves shapes.
pub const THREAD: &str = "taskbar";

/// Buttons slide to their places. They are read this often until they are still.
const STEP: u32 = 60;
/// Windows tells the new places first, up to 350 ms before the buttons begin to slide there. So
/// they rest only when nothing has changed for this long.
const REST: Duration = Duration::from_millis(500);
/// A change in the tray alone sends no notice.
const LOOK_AGAIN: u32 = 15_000;
/// While Explorer starts, its buttons can come late, and it may undo a shape.
const SOON: u32 = 1000;
/// The first answers about the buttons can be empty. After this time they count.
const PATIENCE: Duration = Duration::from_secs(10);

/// This run made the taskbars see-through, so that is ours to undo.
static LAYERED: AtomicBool = AtomicBool::new(false);
/// The program is crashing: from now on the taskbars stay as `crashed` leaves them.
static ENDED: AtomicBool = AtomicBool::new(false);
/// Held while the thread changes a taskbar.
static CHANGING: Mutex<()> = Mutex::new(());
/// For `crashed`: the alignment before Classic.
static ALIGNMENT: Mutex<Option<Before>> = Mutex::new(None);

thread_local! {
    static CHANGED: Cell<bool> = const { Cell::new(false) };
    /// When the first change since the last look was told.
    static NOTICED: Cell<Option<Instant>> = const { Cell::new(None) };
}

fn event(h: &OwnedHandle) -> HANDLE {
    HANDLE(h.as_raw_handle())
}

impl Bars {
    pub fn start(w: Wanted, out: Outbox) -> Option<Bars> {
        let wake = unsafe { OwnedHandle::from_raw_handle(CreateEventW(None, false, false, None).ok()?.0) };
        let theirs = wake.try_clone().ok()?;
        let (asks, rx) = channel();
        let ending = Arc::new(AtomicBool::new(false));
        let end = ending.clone();
        std::thread::Builder::new().name(THREAD.into()).stack_size(256 * 1024).spawn(move || run(w, rx, theirs, out, end)).ok()?;
        Some(Bars { asks, wake, ending })
    }

    fn ask(&self, a: Ask) {
        let _ = self.asks.send(a);
        unsafe {
            let _ = SetEvent(event(&self.wake));
        }
    }

    pub fn set(&self, w: Wanted) {
        self.ask(Ask::Set(w));
    }

    pub fn look_again(&self) {
        self.ask(Ask::Again);
    }

    /// Undoes everything, then ends. False if that is not certain: then `restore` has to follow.
    pub fn stop(self) -> bool {
        let (tx, rx) = channel();
        self.ending.store(true, Ordering::Relaxed);
        self.ask(Ask::End(tx));
        // Not forever: Explorer may hang.
        rx.recv_timeout(Duration::from_secs(2)).unwrap_or(false)
    }
}

/// The normal taskbar, on every monitor. Safe at any time, also while panicking. `was_killed`: an
/// earlier run may have left it see-through. False if Explorer hangs, so it has to be done again.
pub fn restore(was_killed: bool) -> bool {
    let layered = LAYERED.swap(false, Ordering::Relaxed) || was_killed;
    let mut all = true;
    for h in taskbars() {
        // Changing a window waits for its owner.
        if unsafe { IsHungAppWindow(h) }.as_bool() {
            all = false;
            continue;
        }
        show(h, &[]);
        if layered {
            set_solid(h);
        }
    }
    all
}

/// Remembers the alignment before Classic, in case of a crash.
pub fn note_alignment(before: Option<Before>) {
    *ALIGNMENT.lock().unwrap_or_else(PoisonError::into_inner) = before;
}

/// The program is about to end by a crash: undoes everything, and nothing is changed after that.
pub fn crashed() {
    ENDED.store(true, Ordering::Relaxed);
    // A change that has begun is let finish, but it must not hold this up.
    let start = Instant::now();
    let _held = loop {
        match CHANGING.try_lock() {
            Ok(g) => break Some(g),
            Err(TryLockError::Poisoned(g)) => break Some(g.into_inner()),
            Err(_) if start.elapsed() > Duration::from_millis(500) => break None,
            Err(_) => std::thread::sleep(Duration::from_millis(5)),
        }
    };
    restore(false);
    if let Ok(mut before) = ALIGNMENT.try_lock() {
        let _ = registry::align_taskbar(leave_classic(registry::taskbar_alignment(), &mut before));
    }
}

/// For the thread's changes: does nothing after a crash.
pub(super) fn change(f: impl FnOnce()) {
    let _held = CHANGING.lock().unwrap_or_else(PoisonError::into_inner);
    if !ENDED.load(Ordering::Relaxed) {
        f();
    }
}

/// The same without waiting. None: another thread holds it.
pub(super) fn try_change<T>(f: impl FnOnce() -> T) -> Option<T> {
    let _held = match CHANGING.try_lock() {
        Ok(g) => g,
        Err(TryLockError::Poisoned(g)) => g.into_inner(),
        Err(TryLockError::WouldBlock) => return None,
    };
    (!ENDED.load(Ordering::Relaxed)).then(f)
}

/// The main one first.
fn taskbars() -> Vec<HWND> {
    let mut all = Vec::new();
    unsafe {
        all.extend(FindWindowW(w!("Shell_TrayWnd"), None).ok());
        let mut last = None;
        while let Ok(h) = FindWindowExW(None, last, w!("Shell_SecondaryTrayWnd"), None) {
            all.push(h);
            last = Some(h);
        }
    }
    all
}

pub(super) fn place(h: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(h, &mut r);
    }
    r
}

/// The rectangle around what shows of a window.
fn visible_box(h: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe {
        GetWindowRgnBox(h, &mut r);
    }
    r
}

/// Only these parts of the taskbar, or all of it if there are none. Windows itself keeps a region
/// of the window's size there, so "all" is that and not "no region".
fn show(h: HWND, shapes: &[Shape]) {
    unsafe {
        let all = if shapes.is_empty() {
            let r = place(h);
            CreateRectRgn(0, 0, r.right - r.left, r.bottom - r.top)
        } else {
            let all = CreateRectRgn(0, 0, 0, 0);
            for Shape { rect: r, radius, .. } in shapes {
                // Windows leaves out the last row and column.
                let one = CreateRoundRectRgn(r.x, r.y, r.x + r.w + 1, r.y + r.h + 1, radius * 2, radius * 2);
                CombineRgn(Some(all), Some(all), Some(one), RGN_OR);
                let _ = DeleteObject(one.into());
            }
            all
        };
        // From here on the region belongs to Windows, unless it was refused.
        if SetWindowRgn(h, Some(all), true) == 0 {
            let _ = DeleteObject(all.into());
        }
    }
}

pub(super) fn screen_of(h: HWND) -> RECT {
    let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m);
    }
    m.rcMonitor
}

pub(super) fn rect(r: RECT) -> Rect {
    Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top }
}

fn set_opacity(h: HWND, percent: u32) {
    unsafe {
        let style = GetWindowLongPtrW(h, GWL_EXSTYLE);
        if percent >= 100 {
            if LAYERED.load(Ordering::Relaxed) {
                set_solid(h);
            }
            return;
        }
        if style & WS_EX_LAYERED.0 as isize == 0 {
            LAYERED.store(true, Ordering::Relaxed);
            SetWindowLongPtrW(h, GWL_EXSTYLE, style | WS_EX_LAYERED.0 as isize);
        }
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), (255 * percent / 100) as u8, LWA_ALPHA);
    }
}

/// Lets another thread change the opacity. That one must not do this: it waits for Explorer.
fn let_fade(h: HWND, percent: u32) {
    let layered = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } & WS_EX_LAYERED.0 as isize != 0;
    if !layered {
        LAYERED.store(true, Ordering::Relaxed);
        unsafe {
            let style = GetWindowLongPtrW(h, GWL_EXSTYLE);
            SetWindowLongPtrW(h, GWL_EXSTYLE, style | WS_EX_LAYERED.0 as isize);
            let _ = SetLayeredWindowAttributes(h, COLORREF(0), (255 * percent / 100) as u8, LWA_ALPHA);
        }
    }
}

fn set_solid(h: HWND) {
    unsafe {
        let style = GetWindowLongPtrW(h, GWL_EXSTYLE);
        if style & WS_EX_LAYERED.0 as isize != 0 {
            let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
            SetWindowLongPtrW(h, GWL_EXSTYLE, style & !(WS_EX_LAYERED.0 as isize));
        }
    }
}

unsafe extern "system" fn on_change(_: HWINEVENTHOOK, _: u32, _: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object != OBJID_CURSOR.0 {
        CHANGED.set(true);
        NOTICED.set(NOTICED.get().or_else(|| Some(Instant::now())));
    }
}

/// Of the programs and of the tray, inside the taskbar's window.
type Buttons = (Vec<Button>, Vec<Button>);

/// Reads the buttons, and gets notices from the thread the taskbars belong to.
struct Reader {
    main: HWND,
    ui: IUIAutomation,
    all: IUIAutomationCondition,
    fields: IUIAutomationCacheRequest,
    hook: HWINEVENTHOOK,
}

impl Drop for Reader {
    fn drop(&mut self) {
        unsafe {
            let _ = UnhookWinEvent(self.hook);
        }
    }
}

impl Reader {
    fn open(main: HWND) -> Result<Reader> {
        unsafe {
            let ui: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            if let Ok(ui) = ui.cast::<IUIAutomation2>() {
                // A hanging Explorer must not hold this up for long.
                let _ = ui.SetConnectionTimeout(1000);
                let _ = ui.SetTransactionTimeout(1000);
            }
            let fields = ui.CreateCacheRequest()?;
            for p in [UIA_BoundingRectanglePropertyId, UIA_AutomationIdPropertyId, UIA_ClassNamePropertyId, UIA_ControlTypePropertyId] {
                fields.AddProperty(p)?;
            }
            let all = ui.CreateTrueCondition()?;
            let mut pid = 0;
            let thread = GetWindowThreadProcessId(main, Some(&mut pid));
            let hook = SetWinEventHook(EVENT_OBJECT_CREATE, EVENT_OBJECT_LOCATIONCHANGE, None, Some(on_change), pid, thread, WINEVENT_OUTOFCONTEXT);
            Ok(Reader { main, ui, all, fields, hook })
        }
    }

    /// Those of a taskbar at `at`.
    fn buttons(&self, h: HWND, at: &RECT) -> Result<Buttons> {
        let (mut ids, mut found_at) = (Vec::new(), Vec::new());
        unsafe {
            let found = self.ui.ElementFromHandle(h)?.FindAllBuildCache(TreeScope_Descendants, &self.all, &self.fields)?;
            for i in 0..found.Length()? {
                let e = found.GetElement(i)?;
                let r = e.CachedBoundingRectangle()?;
                let id = String::from_utf16_lossy(&e.CachedAutomationId()?);
                let class = String::from_utf16_lossy(&e.CachedClassName()?);
                let Some(part) = part_of(e.CachedControlType()? == UIA_ButtonControlTypeId, &id, &class) else { continue };
                if r.right > r.left {
                    ids.push(id);
                    found_at.push((part, Rect { x: r.left - at.left, y: r.top - at.top, w: r.right - r.left, h: r.bottom - r.top }));
                }
            }
        }
        let (mut apps, mut tray) = (Vec::new(), Vec::new());
        for ((part, rect), key) in found_at.into_iter().zip(keys(&ids)) {
            if part == Part::Program { &mut apps } else { &mut tray }.push(Button { rect, key });
        }
        Ok((apps, tray))
    }
}

/// Where the shapes of a taskbar have to go.
struct Goal {
    bar: isize,
    /// Told back when it is reached.
    number: u64,
    shapes: Vec<Shape>,
    /// When the movement began. Another goal with the same time only corrects where it leads.
    since: Instant,
    upright: bool,
    at_once: bool,
    /// These are parts of the taskbar that can have a theme.
    themed: bool,
    /// They move as Liquid does.
    flow: bool,
}

/// Sets the shapes, step by step, in a thread of its own: reading the buttons takes too long for
/// that. While it exists, nobody else sets them. The thread sleeps while nothing moves.
struct Mover {
    goals: Option<Sender<Goal>>,
    /// The goal each taskbar has reached, and the box of its shape then.
    rest: Arc<Mutex<HashMap<isize, (u64, RECT)>>>,
    thread: Option<JoinHandle<()>>,
}

impl Mover {
    fn start() -> Option<Mover> {
        let (goals, rx) = channel();
        let rest = Arc::new(Mutex::new(HashMap::new()));
        let theirs = rest.clone();
        let thread = std::thread::Builder::new().name(THREAD.into()).stack_size(128 * 1024).spawn(move || move_shapes(rx, &theirs)).ok()?;
        Some(Mover { goals: Some(goals), rest, thread: Some(thread) })
    }

    /// False if its thread is gone.
    fn go(&self, g: Goal) -> bool {
        self.goals.as_ref().is_some_and(|s| s.send(g).is_ok())
    }

    /// The box of a taskbar's shape. None as long as it is on its way to this goal.
    fn rest(&self, h: HWND, number: u64) -> Option<RECT> {
        let rest = self.rest.lock().unwrap_or_else(PoisonError::into_inner);
        rest.get(&(h.0 as isize)).filter(|r| r.0 == number).map(|r| r.1)
    }
}

impl Drop for Mover {
    /// After this no shape is set any more.
    fn drop(&mut self) {
        self.goals = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// One taskbar on its way.
struct Moving {
    goal: Goal,
    arrived: bool,
    from: Vec<Shape>,
    pairs: Vec<(Shape, Shape)>,
    /// What shows now.
    at: Vec<Shape>,
}

impl Moving {
    /// A little further. The box of the shape if it has arrived.
    fn step(&mut self) -> Option<RECT> {
        let h = HWND(self.goal.bar as *mut _);
        if self.arrived {
            return None;
        }
        let passed = self.goal.since.elapsed().as_millis() as u64;
        // Changing a window waits for its owner. No taskbar has an empty box, so this one is
        // sent again when it answers.
        if unsafe { IsHungAppWindow(h) }.as_bool() {
            self.arrived = true;
            return Some(RECT::default());
        }
        let there = self.goal.at_once || passed >= if self.goal.flow { FLOW_MS } else { SHAPE_MS };
        let at = if there {
            self.goal.shapes.clone()
        } else if self.goal.flow {
            let r = rect(place(h));
            flow(&self.pairs, passed, (r.w, r.h), unsafe { GetDpiForWindow(h) })
        } else {
            between(&self.pairs, ease(passed, SHAPE_MS))
        };
        if there || at != self.at {
            change(|| show(h, &at));
            taskbar_theme::follow(h, self.goal.themed.then_some(&at));
            self.at = at;
        }
        self.arrived = there;
        there.then(|| visible_box(h))
    }
}

fn move_shapes(goals: Receiver<Goal>, rest: &Mutex<HashMap<isize, (u64, RECT)>>) {
    let mut bars: Vec<Moving> = Vec::new();
    loop {
        let mut next = if bars.iter().any(|b| !b.arrived) {
            next_frame();
            goals.try_recv()
        } else {
            goals.recv().map_err(|_| TryRecvError::Disconnected)
        };
        while let Ok(goal) = next {
            let old = bars.iter().position(|b| b.goal.bar == goal.bar).map(|i| bars.swap_remove(i));
            let (from, at) = match old {
                Some(b) if b.goal.since == goal.since => (b.from, b.at),
                Some(b) => (b.at.clone(), b.at),
                None => Default::default(),
            };
            let pairs = pair(&from, &goal.shapes, goal.upright);
            bars.push(Moving { goal, arrived: false, from, pairs, at });
            next = goals.try_recv();
        }
        if matches!(next, Err(TryRecvError::Disconnected)) {
            return;
        }
        for b in &mut bars {
            if let Some(there) = b.step() {
                rest.lock().unwrap_or_else(PoisonError::into_inner).insert(b.goal.bar, (b.goal.number, there));
            }
        }
    }
}

struct Bar {
    h: HWND,
    /// The last answer. The buttons are still when it comes twice.
    seen: Option<Cut>,
    /// What shows now, and the box around it as Windows tells it.
    shown: Vec<Shape>,
    shown_box: RECT,
    /// For the mover: the last goal, if there was one, and whether it was a part of the taskbar
    /// and not all that is on the screen.
    sent: u64,
    parts: bool,
    /// The parts that have the theme.
    themed: Option<Vec<Shape>>,
    /// It was last seen hidden or on its way.
    strip: bool,
    /// The last answer, and all places the buttons had since they last rested.
    buttons: Buttons,
    reach: Buttons,
    /// Since when they move, and when the answer last changed.
    sliding: Option<(Instant, Instant)>,
    unknown_since: Option<Instant>,
    found: Instant,
}

struct Worker {
    wanted: Wanted,
    themes: Option<Themes>,
    mover: Option<Mover>,
    /// Counts the goals.
    sent: u64,
    /// Something else than the buttons may have changed: then nothing moves, it jumps.
    fresh: bool,
    /// When Windows gave notice of a change, or when this look began.
    noticed: Instant,
    bars: Vec<Bar>,
    reader: Option<Reader>,
    supported: bool,
    out: Outbox,
    ending: Arc<AtomicBool>,
}

/// How long until the next look, in milliseconds. `moving`: something is not still yet.
/// `unknown`: for how long no buttons could be read. `newest`: how long the newest taskbar is known.
fn pause(moving: bool, unknown: Option<Duration>, newest: Option<Duration>) -> u32 {
    let within = |t: Option<Duration>, secs| t.is_some_and(|t| t < Duration::from_secs(secs));
    if moving || within(unknown, 3) {
        STEP
    } else if within(unknown, 60) || newest.is_none() || within(newest, 10) {
        SOON
    } else {
        LOOK_AGAIN
    }
}

/// Whether what shows now stays when the buttons cannot be read, for so long already. `strip`: it is
/// what was on the screen of a taskbar on its way, too little for one that has arrived.
fn stays(strip: bool, unknown: Duration) -> bool {
    !strip && unknown < PATIENCE
}

/// Setting a shape causes notices, and they lead to the next look. So only if something is different.
fn due(lost: bool, different: bool) -> bool {
    lost || different
}

impl Drop for Worker {
    fn drop(&mut self) {
        if let Some(t) = self.themes.take() {
            t.stop();
        }
    }
}

impl Worker {
    /// Begins, changes or ends the theme.
    fn dress(&mut self) {
        match (self.wanted.theme, &self.themes) {
            (Some(s), None) => {
                self.themes = Themes::start(s);
                for b in &self.bars {
                    taskbar_theme::follow(b.h, b.themed.as_deref());
                }
            }
            (Some(s), Some(t)) => t.set(s),
            (None, Some(t)) => {
                t.stop();
                self.themes = None;
            }
            (None, None) => {}
        }
    }

    /// Brings all taskbars up to date. Returns how long that is good for.
    fn check(&mut self) -> u32 {
        let found = taskbars();
        if !found.iter().eq(self.bars.iter().map(|b| &b.h)) {
            let mut old = std::mem::take(&mut self.bars);
            self.bars = found.iter().map(|h| match old.iter().position(|b| b.h == *h) {
                Some(i) => old.swap_remove(i),
                None => Bar { h: *h, seen: None, shown: Vec::new(), shown_box: visible_box(*h), sent: 0, parts: false, themed: None, strip: false, buttons: Buttons::default(), reach: Buttons::default(), sliding: None, unknown_since: None, found: Instant::now() },
            }).collect();
        }
        let smooth = self.wanted.smooth && self.wanted.layout != Layout::Classic;
        if smooth != self.mover.is_some() {
            self.mover = if smooth { Mover::start() } else { None };
            for b in &mut self.bars {
                // Whatever shows now, also of the theme, it is set again.
                (b.sent, b.shown_box, b.themed) = (0, RECT::default(), None);
            }
        }
        // Classic does not need to know where the buttons are.
        let main = found.first().filter(|_| self.wanted.layout != Layout::Classic);
        if self.reader.as_ref().map(|r| r.main) != main.copied() {
            self.reader = main.and_then(|h| Reader::open(*h).ok());
        }
        let mut moving = false;
        for i in 0..self.bars.len() {
            if self.ending.load(Ordering::Relaxed) {
                return STEP;
            }
            let still = self.bars[i].sliding.is_none();
            moving |= self.check_bar(i);
            if let Some((since, _)) = self.bars[i].sliding.filter(|_| still) {
                self.loosen(since);
                moving = true;
            }
        }
        self.fresh = false;
        let supported = self.bars.first().is_none_or(|b| b.unknown_since.is_none_or(|t| t.elapsed() < PATIENCE));
        if supported != self.supported {
            self.supported = supported;
            self.out.send(Done::Taskbar { supported });
        }
        let unknown = self.bars.iter().filter_map(|b| b.unknown_since).max().map(|t| t.elapsed());
        pause(moving, unknown, self.bars.iter().map(|b| b.found).max().map(|t| t.elapsed()))
    }

    /// The buttons of one taskbar have begun to slide. The others most likely do the same, and
    /// reading them takes until their icons would be cut.
    fn loosen(&mut self, since: Instant) {
        let Wanted { layout, adjust, .. } = self.wanted;
        let flow = self.wanted.flows();
        let Some(mover) = &self.mover else { return };
        for bar in self.bars.iter_mut().filter(|b| b.parts && b.sliding.is_none()) {
            let at = place(bar.h);
            let size = (at.right - at.left, at.bottom - at.top);
            let dpi = unsafe { GetDpiForWindow(bar.h) };
            let apps = loose(&bar.buttons.0, size, dpi);
            let Cut::Shapes(shapes) = cut(layout, &adjust, size, &apps, &bar.buttons.1, dpi) else { continue };
            bar.reach.0 = apps;
            bar.sliding = Some((since, Instant::now()));
            self.sent += 1;
            (bar.sent, bar.shown, bar.themed) = (self.sent, shapes.clone(), Some(shapes.clone()));
            // If it has crashed, the next look finds out.
            mover.go(Goal { bar: bar.h.0 as isize, number: self.sent, shapes, since, upright: size.1 > size.0, at_once: false, themed: true, flow });
        }
    }

    fn check_bar(&mut self, i: usize) -> bool {
        let Wanted { layout, adjust, theme, .. } = self.wanted;
        let flow = self.wanted.flows();
        let fades = theme.is_some_and(|t| t.fade) && self.themes.is_some();
        let bar = &mut self.bars[i];
        if unsafe { IsHungAppWindow(bar.h) }.as_bool() {
            return true;
        }
        let at = place(bar.h);
        let size = (at.right - at.left, at.bottom - at.top);
        let dpi = unsafe { GetDpiForWindow(bar.h) };
        let hidden = if layout == Layout::Classic { None } else { sliding(rect(at), rect(screen_of(bar.h)), dpi) };
        let (apps, tray) = match &self.reader {
            Some(r) if hidden.is_none() => r.buttons(bar.h, &at).unwrap_or_default(),
            _ => Default::default(),
        };
        // One that hides itself is on its way, so the places do not belong together.
        if place(bar.h) != at {
            return true;
        }
        change(|| if fades { let_fade(bar.h, adjust.opacity) } else { set_opacity(bar.h, adjust.opacity) });
        let new = match hidden {
            Some(all) => Cut::Shapes(vec![all]),
            None => cut(layout, &adjust, size, &apps, &tray, dpi),
        };
        if new == Cut::Unknown {
            // Whatever shows now stays for a while. `pause` decides when to ask again.
            if stays(bar.strip, bar.unknown_since.get_or_insert_with(Instant::now).elapsed()) {
                return false;
            }
        } else {
            bar.unknown_since = None;
        }
        bar.strip = hidden.is_some();
        let buttons = (apps, tray);
        let still = bar.seen.as_ref() == Some(&new);
        let shapes = match &new {
            Cut::Shapes(s) => s.clone(),
            Cut::Whole | Cut::Unknown => Vec::new(),
        };
        if let Some(mover) = &self.mover {
            let undone = mover.rest(bar.h, bar.sent).is_some_and(|there| there != visible_box(bar.h));
            let parts = hidden.is_none() && !shapes.is_empty();
            let at_once = bar.sent == 0 || undone || self.fresh || !parts || !bar.parts;
            let mut since = Instant::now();
            match &mut bar.sliding {
                _ if at_once => (bar.sliding, bar.reach) = (None, buttons.clone()),
                Some((_, last)) if buttons == bar.buttons && last.elapsed() >= REST => (bar.sliding, bar.reach) = (None, buttons.clone()),
                sliding => {
                    if buttons != bar.buttons {
                        let latest = Instant::now() - Duration::from_millis(HEAD_START);
                        let from = sliding.map_or(self.noticed.max(latest), |s| s.0);
                        *sliding = Some((from, Instant::now()));
                        // Only the side where something moves.
                        if buttons.0 != bar.buttons.0 {
                            bar.reach.0 = reach(&bar.reach.0, &buttons.0, size, dpi);
                        }
                        if buttons.1 != bar.buttons.1 {
                            bar.reach.1 = reach(&bar.reach.1, &buttons.1, size, dpi);
                        }
                    }
                    since = sliding.map_or(since, |s| s.0);
                }
            }
            bar.buttons = buttons;
            let shapes = match cut(layout, &adjust, size, &bar.reach.0, &bar.reach.1, dpi) {
                Cut::Shapes(s) if parts => s,
                _ => shapes,
            };
            bar.parts = parts;
            if due(bar.sent == 0 || undone, shapes != bar.shown) {
                self.sent += 1;
                let goal = Goal { bar: bar.h.0 as isize, number: self.sent, shapes: shapes.clone(), since, upright: size.1 > size.0, at_once, themed: parts, flow };
                (bar.sent, bar.themed) = (self.sent, parts.then(|| shapes.clone()));
                bar.shown = shapes;
                if !mover.go(goal) {
                    // It has crashed. From now on without it.
                    self.wanted.smooth = false;
                }
            }
            bar.seen = Some(new);
            return !still || bar.sliding.is_some();
        }
        let shapes = match &bar.seen {
            Some(Cut::Shapes(old)) if !still && hidden.is_none() && !shapes.is_empty() => during(old, &shapes),
            _ => shapes,
        };
        bar.seen = Some(new);
        // The mover was there until now, and the drawing may still show what it told last. No taskbar
        // has an empty box.
        let untold = bar.shown_box == RECT::default();
        // Setting a shape causes notices, so only when something is different.
        if shapes != bar.shown || visible_box(bar.h) != bar.shown_box {
            change(|| show(bar.h, &shapes));
            bar.shown_box = visible_box(bar.h);
            bar.shown = shapes;
        }
        let themed = (layout == Layout::Classic || hidden.is_none() && !bar.shown.is_empty()).then(|| bar.shown.clone());
        if untold || themed != bar.themed {
            taskbar_theme::follow(bar.h, themed.as_deref());
            bar.themed = themed;
        }
        !still
    }
}

/// Waits for the event, a message or the time, and handles the messages.
fn wait(wake: &OwnedHandle, ms: u32) {
    unsafe {
        MsgWaitForMultipleObjects(Some(&[event(wake)]), false, ms, QS_ALLINPUT);
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
    }
}

fn run(wanted: Wanted, asks: Receiver<Ask>, wake: OwnedHandle, out: Outbox, ending: Arc<AtomicBool>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut w = Worker { wanted, themes: None, mover: None, sent: 0, fresh: false, noticed: Instant::now(), bars: Vec::new(), reader: None, supported: true, out, ending };
    w.dress();
    let mut done = None;
    'run: loop {
        CHANGED.set(false);
        w.noticed = NOTICED.take().unwrap_or_else(Instant::now);
        let good_for = w.check();
        let from = Instant::now();
        loop {
            match asks.try_recv() {
                Ok(Ask::Set(wanted)) => {
                    w.fresh |= !only_style(&w.wanted, &wanted);
                    let new = w.wanted.theme != wanted.theme;
                    w.wanted = wanted;
                    if new {
                        w.dress();
                    }
                    CHANGED.set(true);
                }
                Ok(Ask::Again) => {
                    w.fresh = true;
                    CHANGED.set(true);
                }
                Ok(Ask::End(tx)) => {
                    done = Some(tx);
                    break 'run;
                }
                Err(TryRecvError::Disconnected) => break 'run,
                Err(TryRecvError::Empty) => {
                    let ms = if CHANGED.get() { STEP } else { good_for };
                    let left = ms.saturating_sub(from.elapsed().as_millis() as u32);
                    if left == 0 {
                        break;
                    }
                    wait(&wake, left);
                }
            }
        }
    }
    // Waits until nothing sets a shape any more.
    drop(w);
    let all = restore(false);
    if let Some(tx) = done {
        let _ = tx.send(all);
    }
    unsafe { CoUninitialize() };
}

/// These change the real taskbar for a moment: `cargo test -- --ignored taskbar`.
#[cfg(test)]
mod tests {
    use super::super::Notify;
    use super::*;
    use std::sync::Mutex;

    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    fn now() -> Vec<(RECT, isize)> {
        let mut all = taskbars();
        // Windows lists them in another order when one of them was in front.
        all.sort_by_key(|h| h.0 as isize);
        all.into_iter().map(|h| (visible_box(h), unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) })).collect()
    }

    /// As the program itself is, through its manifest. For all threads.
    fn aware() {
        use windows::Win32::UI::HiDpi::*;
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
    }

    #[test]
    fn a_taskbar_that_came_up_is_whole_until_its_buttons_are_known() {
        let secs = Duration::from_secs;
        assert!(stays(false, secs(0)) && !stays(false, PATIENCE));
        assert!(!stays(true, secs(0)));
    }

    const OUTLINE: Style = Style { theme: crate::taskbar::Theme::Outline, accent: [200, 100, 50], dark: true, opacity: 100, darkness: 30, blur: true, fade: false, smooth: false };

    #[test]
    fn the_theme_does_not_wait_for_a_change_of_the_shape() {
        let _one = ONE_AT_A_TIME.lock();
        let held = CHANGING.lock().unwrap_or_else(PoisonError::into_inner);
        let (tx, rx) = channel();
        std::thread::spawn(move || tx.send(try_change(|| 1)));
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(None));
        drop(held);
        assert_eq!(try_change(|| 1), Some(1));
    }

    #[test]
    fn only_a_new_theme_leaves_the_shape_alone() {
        let old = Wanted { layout: Layout::Dock, adjust: Adjust::default(), smooth: true, theme: None };
        assert!(only_style(&old, &Wanted { theme: Some(OUTLINE), ..old }));
        assert!(only_style(&old, &Wanted { adjust: Adjust { opacity: 60, ..old.adjust }, ..old }));
        assert!(!only_style(&old, &Wanted { adjust: Adjust { corners: 3, ..old.adjust }, theme: Some(OUTLINE), ..old }));
        // Monitors or scaling have changed.
        assert!(!only_style(&old, &old));
    }

    #[test]
    fn only_liquid_flows() {
        use crate::taskbar::Theme::*;
        let w = |theme, smooth| Wanted { layout: Layout::Dock, adjust: Adjust::default(), smooth, theme: Some(Style { theme, ..OUTLINE }) };
        for theme in [Plain, Outline, Floating, Frosted, Dark, Liquid] {
            assert_eq!(w(theme, true).flows(), theme == Liquid, "{theme:?}");
            assert!(!w(theme, false).flows(), "{theme:?}");
        }
        assert!(!Wanted { theme: None, ..w(Liquid, true) }.flows());
    }

    fn drawing_of(bar: HWND) -> Option<HWND> {
        let mut last = None;
        while let Ok(h) = unsafe { FindWindowExW(None, last, crate::win::overlay::CLASS, None) } {
            if unsafe { GetWindow(h, GW_OWNER) }.is_ok_and(|o| o == bar) {
                return Some(h);
            }
            last = Some(h);
        }
        None
    }

    fn strength_of(bar: HWND) -> u8 {
        let mut a = 255;
        unsafe {
            let _ = GetLayeredWindowAttributes(bar, None, Some(&mut a), None);
        }
        a
    }

    /// Each taskbar gets a line, also in Classic, fades, and is as before at the end.
    #[test]
    #[ignore]
    fn a_theme_follows_the_real_taskbar_and_is_undone() {
        let _one = ONE_AT_A_TIME.lock();
        aware();
        assert!(restore(true));
        let before = now();
        let (tx, _rx) = channel();
        let w = Wanted { layout: Layout::Dock, adjust: Adjust::default(), smooth: true, theme: Some(OUTLINE) };
        let bars = Bars::start(w, Outbox { tx, notify: Notify::new(HWND::default()) }).unwrap();
        std::thread::sleep(Duration::from_millis(2500));
        for h in taskbars() {
            let line = drawing_of(h).expect("a line");
            assert_eq!(place(line), place(h));
            assert!(unsafe { IsWindowVisible(line) }.as_bool());
        }
        bars.set(Wanted { theme: Some(Style { fade: true, ..OUTLINE }), ..w });
        std::thread::sleep(Duration::from_millis(1900));
        let faded = taskbars().iter().filter(|h| strength_of(**h) == 89).count();
        assert!(faded >= taskbars().len() - 1, "the mouse can be on one: {faded}");
        assert!(bars.stop());
        assert!(taskbars().iter().all(|h| drawing_of(*h).is_none()));
        assert_eq!(now(), before);
    }

    #[test]
    fn a_taskbar_that_stays_hidden_is_left_alone() {
        assert!(!due(false, false));
        assert!(due(true, false) && due(false, true));
    }

    #[test]
    fn a_taskbar_that_is_not_ready_is_looked_at_again_soon() {
        let s = |n| Some(Duration::from_secs(n));
        // Explorer is gone, or has just started.
        assert_eq!(pause(false, None, None), SOON);
        assert_eq!(pause(false, None, s(2)), SOON);
        assert_eq!(pause(false, None, s(60)), LOOK_AGAIN);
        // The buttons move, or cannot be read yet.
        assert_eq!(pause(true, None, s(60)), STEP);
        assert_eq!(pause(false, s(1), s(60)), STEP);
        assert_eq!(pause(false, s(5), s(60)), SOON);
        // This Windows is not supported: no reason to keep trying hard.
        assert_eq!(pause(false, s(90), s(90)), LOOK_AGAIN);
    }

    #[test]
    #[ignore]
    fn restoring_twice_is_harmless() {
        let _one = ONE_AT_A_TIME.lock();
        aware();
        let before = now();
        assert!(restore(true) && restore(true));
        assert_eq!(now(), before);
    }

    /// The end of the program is near, but the thread still runs and gets notices.
    #[test]
    #[ignore]
    fn after_a_crash_the_taskbar_stays_normal() {
        let _one = ONE_AT_A_TIME.lock();
        aware();
        let before = now();
        let (tx, _rx) = channel();
        let adjust = Adjust { opacity: 80, ..Default::default() };
        let bars = Bars::start(Wanted { layout: Layout::Dock, adjust, smooth: false, theme: None }, Outbox { tx, notify: Notify::new(HWND::default()) }).unwrap();
        std::thread::sleep(Duration::from_secs(1));
        assert_ne!(now(), before);
        crashed();
        bars.look_again();
        std::thread::sleep(Duration::from_millis(500));
        let after = now();
        assert!(bars.stop());
        ENDED.store(false, Ordering::Relaxed);
        assert_eq!(after, before);
    }

    #[test]
    #[ignore]
    fn starting_and_stopping_leaves_the_taskbar_as_it_was() {
        let _one = ONE_AT_A_TIME.lock();
        aware();
        let before = now();
        assert!(!before.is_empty());
        let (tx, rx) = channel();
        let adjust = Adjust { opacity: 80, ..Default::default() };
        let bars = Bars::start(Wanted { layout: Layout::Dock, adjust, smooth: false, theme: None }, Outbox { tx, notify: Notify::new(HWND::default()) }).unwrap();
        std::thread::sleep(Duration::from_secs(2));
        let shaped = now();
        bars.set(Wanted { layout: Layout::Classic, adjust: Adjust { opacity: 100, ..adjust }, smooth: false, theme: None });
        std::thread::sleep(Duration::from_millis(500));
        let classic = now();
        assert!(bars.stop());
        assert_eq!(now(), before);
        assert_eq!(classic, before);
        assert!(shaped.iter().zip(&before).all(|(s, b)| s.0 != b.0 && s.1 != b.1), "{shaped:?}");
        assert!(rx.try_recv().is_err(), "it said that the taskbar is not supported");
    }

    fn start(smooth: bool) -> Bars {
        let (tx, _) = channel();
        let w = Wanted { layout: Layout::Dock, adjust: Adjust::default(), smooth, theme: None };
        let bars = Bars::start(w, Outbox { tx, notify: Notify::new(HWND::default()) }).unwrap();
        std::thread::sleep(Duration::from_secs(2));
        bars
    }

    /// Ends when the test does, also if it fails.
    struct Program(std::process::Child);

    impl Program {
        fn open() -> Program {
            Program(std::process::Command::new("charmap.exe").spawn().unwrap())
        }
    }

    impl Drop for Program {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
            // Its button goes, and the others slide back.
            std::thread::sleep(Duration::from_millis(1500));
        }
    }

    fn left() -> i32 {
        visible_box(taskbars()[0]).left
    }

    fn wait_for_movement() {
        let (at, start) = (left(), Instant::now());
        while left() == at {
            assert!(start.elapsed() < Duration::from_secs(5), "nothing moved");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    #[ignore]
    fn a_smooth_dock_passes_through_shapes_in_between() {
        let _one = ONE_AT_A_TIME.lock();
        aware();
        let before = now();
        let bars = start(true);
        let mut lefts = vec![left()];
        let program = Program::open();
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(2500) {
            if *lefts.last().unwrap() != left() {
                lefts.push(left());
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        bars.set(Wanted { layout: Layout::Dock, adjust: Adjust::default(), smooth: false, theme: None });
        std::thread::sleep(Duration::from_millis(500));
        let at_once = left();
        drop(program);
        assert!(bars.stop());
        assert_eq!(now(), before);
        println!("{lefts:?}");
        assert!(lefts.len() > 4 && lefts.is_sorted_by(|a, b| a > b), "{lefts:?}");
        assert_eq!(lefts.last(), Some(&at_once));
    }

    #[test]
    #[ignore]
    fn stopping_in_the_middle_leaves_the_taskbar_as_it_was() {
        let _one = ONE_AT_A_TIME.lock();
        aware();
        let before = now();
        let bars = start(true);
        let _program = Program::open();
        wait_for_movement();
        assert!(bars.stop());
        assert_eq!(now(), before);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(now(), before);
    }

    #[test]
    #[ignore]
    fn a_crash_in_the_middle_leaves_the_taskbar_normal() {
        let _one = ONE_AT_A_TIME.lock();
        aware();
        let before = now();
        let bars = start(true);
        let _program = Program::open();
        wait_for_movement();
        crashed();
        let after = now();
        std::thread::sleep(Duration::from_millis(300));
        let later = now();
        assert!(bars.stop());
        ENDED.store(false, Ordering::Relaxed);
        assert_eq!((&after, &later), (&before, &before));
    }
}
