//! Shapes the Windows taskbar from outside: which parts of it show, and how solid it is. Nothing
//! runs inside Explorer. A thread reads where the buttons are and follows them; it exists only
//! while a layout is on. See docs/superpowers/specs/2026-12-30-taskbar-design.md.

use super::registry;
use super::worker::{Done, Outbox};
use crate::layout::Rect;
use crate::taskbar::{Adjust, Before, Button, Cut, keys, Layout, Part, Shape, cut, during, leave_classic, part_of, sliding};
use std::cell::Cell;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::{Arc, Mutex, PoisonError, TryLockError};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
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

/// Its thread's name.
pub const THREAD: &str = "taskbar";

/// Buttons slide to their places. They are read this often until they are still.
const STEP: u32 = 60;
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
fn change(f: impl FnOnce()) {
    let _held = CHANGING.lock().unwrap_or_else(PoisonError::into_inner);
    if !ENDED.load(Ordering::Relaxed) {
        f();
    }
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

fn place(h: HWND) -> RECT {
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

fn screen_of(h: HWND) -> RECT {
    let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m);
    }
    m.rcMonitor
}

fn rect(r: RECT) -> Rect {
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
    }
}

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

    /// The program buttons and the tray of a taskbar at `at`, inside its window.
    fn buttons(&self, h: HWND, at: &RECT) -> Result<(Vec<Button>, Vec<Button>)> {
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

struct Bar {
    h: HWND,
    /// The last answer. The buttons are still when it comes twice.
    seen: Option<Cut>,
    /// What shows now, and the box around it as Windows tells it.
    shown: Vec<Shape>,
    shown_box: RECT,
    unknown_since: Option<Instant>,
    found: Instant,
}

struct Worker {
    wanted: Wanted,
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

impl Worker {
    /// Brings all taskbars up to date. Returns how long that is good for.
    fn check(&mut self) -> u32 {
        let found = taskbars();
        if !found.iter().eq(self.bars.iter().map(|b| &b.h)) {
            let mut old = std::mem::take(&mut self.bars);
            self.bars = found.iter().map(|h| match old.iter().position(|b| b.h == *h) {
                Some(i) => old.swap_remove(i),
                None => Bar { h: *h, seen: None, shown: Vec::new(), shown_box: visible_box(*h), unknown_since: None, found: Instant::now() },
            }).collect();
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
            moving |= self.check_bar(i);
        }
        let supported = self.bars.first().is_none_or(|b| b.unknown_since.is_none_or(|t| t.elapsed() < PATIENCE));
        if supported != self.supported {
            self.supported = supported;
            self.out.send(Done::Taskbar { supported });
        }
        let unknown = self.bars.iter().filter_map(|b| b.unknown_since).max().map(|t| t.elapsed());
        pause(moving, unknown, self.bars.iter().map(|b| b.found).max().map(|t| t.elapsed()))
    }

    fn check_bar(&mut self, i: usize) -> bool {
        let Wanted { layout, adjust } = self.wanted;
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
        change(|| set_opacity(bar.h, adjust.opacity));
        let new = match hidden {
            Some(all) => Cut::Shapes(vec![all]),
            None => cut(layout, &adjust, size, &apps, &tray, dpi),
        };
        if new == Cut::Unknown {
            // Whatever shows now stays for a while. `pause` decides when to ask again.
            if bar.unknown_since.get_or_insert_with(Instant::now).elapsed() < PATIENCE {
                return false;
            }
        } else {
            bar.unknown_since = None;
        }
        let still = bar.seen.as_ref() == Some(&new);
        let shapes = match &new {
            Cut::Shapes(s) => s.clone(),
            Cut::Whole | Cut::Unknown => Vec::new(),
        };
        let shapes = match &bar.seen {
            Some(Cut::Shapes(old)) if !still && hidden.is_none() && !shapes.is_empty() => during(old, &shapes),
            _ => shapes,
        };
        bar.seen = Some(new);
        // Setting a shape causes notices, so only when something is different.
        if shapes != bar.shown || visible_box(bar.h) != bar.shown_box {
            change(|| show(bar.h, &shapes));
            bar.shown_box = visible_box(bar.h);
            bar.shown = shapes;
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
    let mut w = Worker { wanted, bars: Vec::new(), reader: None, supported: true, out, ending };
    let mut done = None;
    'run: loop {
        CHANGED.set(false);
        let good_for = w.check();
        let from = Instant::now();
        loop {
            match asks.try_recv() {
                Ok(Ask::Set(wanted)) => {
                    w.wanted = wanted;
                    CHANGED.set(true);
                }
                Ok(Ask::Again) => CHANGED.set(true),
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
        taskbars().into_iter().map(|h| (visible_box(h), unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) })).collect()
    }

    /// As the program itself is, through its manifest. For all threads.
    fn aware() {
        use windows::Win32::UI::HiDpi::*;
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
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
        let bars = Bars::start(Wanted { layout: Layout::Dock, adjust }, Outbox { tx, notify: Notify::new(HWND::default()) }).unwrap();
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
        let bars = Bars::start(Wanted { layout: Layout::Dock, adjust }, Outbox { tx, notify: Notify::new(HWND::default()) }).unwrap();
        std::thread::sleep(Duration::from_secs(2));
        let shaped = now();
        bars.set(Wanted { layout: Layout::Classic, adjust: Adjust { opacity: 100, ..adjust } });
        std::thread::sleep(Duration::from_millis(500));
        let classic = now();
        assert!(bars.stop());
        assert_eq!(now(), before);
        assert_eq!(classic, before);
        assert!(shaped.iter().zip(&before).all(|(s, b)| s.0 != b.0 && s.1 != b.1), "{shaped:?}");
        assert!(rx.try_recv().is_err(), "it said that the taskbar is not supported");
    }
}
