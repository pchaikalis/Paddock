//! Hides icons on the desktop without touching their files, by telling Explorer that they are gone.
//! Explorer brings them back whenever it reads the desktop again, so a thread listens for that. It
//! sends a notice only for icons that are really there: anything else would keep causing itself.
//! See docs/spike-results.md.

use super::desktop::find_desktop;
use super::worker::{Done, Outbox};
use crate::items::same_path;
use crate::veil::{Spot, Veiled, pause};
use std::cell::Cell;
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::path::Path;
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Interface, Result};

enum Ask {
    Hide(Vec<Veiled>),
    /// Explorer has started again.
    Explorer,
    /// Show everything and end. Answers with the icons that are back in their spots.
    End(Sender<Vec<String>>),
}

/// Hides the icons it was last told to. The thread ends with this, and then leaves them hidden
/// unless `end` was called.
pub struct Veil {
    asks: Sender<Ask>,
    wake: OwnedHandle,
}

/// What is hidden now, for `reveal`.
static HIDDEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

thread_local! {
    static LIST: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
    static CHANGED: Cell<bool> = const { Cell::new(false) };
}

fn event(h: &OwnedHandle) -> HANDLE {
    HANDLE(h.as_raw_handle())
}

impl Veil {
    pub fn start(out: Outbox) -> Option<Veil> {
        use std::os::windows::io::FromRawHandle;
        let wake = unsafe { OwnedHandle::from_raw_handle(CreateEventW(None, false, false, None).ok()?.0) };
        let theirs = wake.try_clone().ok()?;
        let (asks, rx) = channel();
        std::thread::Builder::new().stack_size(256 * 1024).spawn(move || run(rx, theirs, out)).ok()?;
        Some(Veil { asks, wake })
    }

    fn ask(&self, a: Ask) {
        let _ = self.asks.send(a);
        unsafe {
            let _ = SetEvent(event(&self.wake));
        }
    }

    pub fn hide(&self, items: Vec<Veiled>) {
        self.ask(Ask::Hide(items));
    }

    pub fn explorer_started(&self) {
        self.ask(Ask::Explorer);
    }

    /// Shows all icons again. Says which of them are back in their spots.
    pub fn end(self) -> Vec<String> {
        let (tx, rx) = channel();
        self.ask(Ask::End(tx));
        // Not forever: Explorer may hang.
        rx.recv_timeout(Duration::from_secs(4)).unwrap_or_else(|_| {
            reveal();
            Vec::new()
        })
    }
}

impl Drop for Veil {
    fn drop(&mut self) {
        // The thread wakes up and finds nobody there.
        self.asks = channel().0;
        unsafe {
            let _ = SetEvent(event(&self.wake));
        }
    }
}

/// Shows the hidden icons, without caring for their spots. Safe at any time, also while panicking.
pub fn reveal() {
    if let Ok(hidden) = HIDDEN.try_lock() {
        for path in hidden.iter() {
            tell(path, SHCNE_CREATE);
        }
    }
}

fn tell(path: &str, what: SHCNE_ID) {
    let path = HSTRING::from(path);
    unsafe { SHChangeNotify(what, SHCNF_PATHW | SHCNF_FLUSHNOWAIT, Some(path.as_ptr() as *const _), None) };
}

unsafe extern "system" fn on_change(_: HWINEVENTHOOK, _: u32, h: HWND, _: i32, _: i32, _: u32, _: u32) {
    if h == LIST.get() {
        CHANGED.set(true);
    }
}

/// Explorer's view of the desktop.
struct View {
    folder: IFolderView,
    hook: HWINEVENTHOOK,
}

impl Drop for View {
    fn drop(&mut self) {
        unsafe {
            let _ = UnhookWinEvent(self.hook);
        }
    }
}

struct Shown {
    id: IdList,
    path: String,
}

/// An item id that frees itself.
struct IdList(*mut ITEMIDLIST);

impl Drop for IdList {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(Some(self.0 as *const _)) }
    }
}

impl View {
    fn open() -> Result<View> {
        let list = find_desktop().ok_or_else(windows::core::Error::empty)?.list;
        unsafe {
            let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
            let mut h = 0;
            let desktop = VARIANT::from(CSIDL_DESKTOP as i32);
            let found = windows.FindWindowSW(&desktop, &VARIANT::default(), SWC_DESKTOP, &mut h, SWFO_NEEDDISPATCH)?;
            let browser: IShellBrowser = found.cast::<IServiceProvider>()?.QueryService(&SID_STopLevelBrowser)?;
            let folder = browser.QueryActiveShellView()?.cast()?;
            let mut pid = 0;
            let thread = GetWindowThreadProcessId(list, Some(&mut pid));
            LIST.set(list);
            let hook = SetWinEventHook(EVENT_OBJECT_CREATE, EVENT_OBJECT_DESTROY, None, Some(on_change), pid, thread, WINEVENT_OUTOFCONTEXT);
            Ok(View { folder, hook })
        }
    }

    /// The icons that show now and are in `of`.
    fn shown(&self, of: &[Veiled]) -> Result<Vec<Shown>> {
        let mut all = Vec::new();
        unsafe {
            for i in 0..self.folder.ItemCount(SVGIO_ALLVIEW)? {
                // The list can get shorter meanwhile.
                let Ok(id) = self.folder.Item(i) else { continue };
                let id = IdList(id);
                let Ok(name) = SHGetNameFromIDList(id.0, SIGDN_FILESYSPATH) else { continue };
                let path = String::from_utf16_lossy(name.as_wide());
                CoTaskMemFree(Some(name.0 as *const _));
                if of.iter().any(|v| same_path(&v.path, &path)) {
                    all.push(Shown { id, path });
                }
            }
        }
        Ok(all)
    }

    /// Puts a shown icon in its spot. True also if Explorer arranges the icons by itself.
    fn place(&self, s: &Shown, spot: Spot) -> bool {
        let at = POINT { x: spot[0], y: spot[1] };
        unsafe {
            // Only the raw call tells yes from no.
            (self.folder.vtable().GetAutoArrange)(self.folder.as_raw()) == S_OK
                || self.folder.SelectAndPositionItems(1, &(s.id.0 as *const ITEMIDLIST), Some(&at), SVSI_POSITIONITEM.0 as u32).is_ok()
        }
    }
}

struct Worker {
    hidden: Vec<Veiled>,
    view: Option<View>,
    out: Outbox,
}

impl Worker {
    fn set_hidden(&mut self, items: Vec<Veiled>) {
        if let Ok(mut h) = HIDDEN.lock() {
            *h = items.iter().map(|v| v.path.clone()).collect();
        }
        self.hidden = items;
    }

    fn connect(&mut self) -> bool {
        // Explorer sometimes has no view to give for a moment.
        self.view = self.view.take().or_else(|| View::open().ok());
        self.view.is_some()
    }

    /// Hides what shows. False if it has to be looked at again soon.
    fn check(&mut self) -> bool {
        if self.hidden.is_empty() {
            return true;
        }
        if !self.connect() {
            return false;
        }
        let view = self.view.as_ref().unwrap();
        let Ok(shown) = view.shown(&self.hidden) else {
            self.view = None;
            return false;
        };
        for s in &shown {
            if let Some(v) = self.hidden.iter_mut().find(|v| v.spot.is_none() && same_path(&v.path, &s.path))
                && let Ok(p) = unsafe { view.folder.GetItemPosition(s.id.0) }
            {
                v.spot = Some([p.x, p.y]);
                self.out.send(Done::Spot { target: v.path.clone(), spot: v.spot });
            }
            tell(&s.path, SHCNE_DELETE);
        }
        shown.is_empty()
    }

    /// Shows these again, in their spots. Says which of them are there.
    fn show(&mut self, mut items: Vec<Veiled>) -> Vec<String> {
        // Explorer would show an icon for a file that is gone.
        items.retain(|v| Path::new(&v.path).is_file());
        for v in &items {
            tell(&v.path, SHCNE_CREATE);
        }
        let mut back = Vec::new();
        let start = Instant::now();
        while !items.is_empty() && start.elapsed() < Duration::from_millis(1500) {
            if self.connect() {
                let view = self.view.as_ref().unwrap();
                match view.shown(&items) {
                    Ok(shown) => {
                        for s in &shown {
                            let Some(i) = items.iter().position(|v| same_path(&v.path, &s.path)) else { continue };
                            if items[i].spot.is_none_or(|spot| view.place(s, spot)) {
                                back.push(items.remove(i).path);
                            }
                        }
                    }
                    Err(_) => self.view = None,
                }
            }
            if !items.is_empty() {
                wait(&[], 20);
            }
        }
        back
    }

    /// None when this was the last one.
    fn answer(&mut self, a: Ask) -> Option<()> {
        match a {
            Ask::Hide(mut items) => {
                let (keep, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut self.hidden).into_iter().partition(|v| items.iter().any(|i| same_path(&i.path, &v.path)));
                for i in items.iter_mut().filter(|i| i.spot.is_none()) {
                    i.spot = keep.iter().find(|v| same_path(&v.path, &i.path)).and_then(|v| v.spot);
                }
                self.set_hidden(items);
                for target in self.show(gone) {
                    self.out.send(Done::Spot { target, spot: None });
                }
            }
            Ask::Explorer => self.view = None,
            Ask::End(done) => {
                let all = std::mem::take(&mut self.hidden);
                let back = self.show(all);
                self.set_hidden(Vec::new());
                let _ = done.send(back);
                return None;
            }
        }
        Some(())
    }
}

/// Waits for one of the handles, a message or the time, and handles the messages.
fn wait(handles: &[HANDLE], ms: u32) {
    unsafe {
        MsgWaitForMultipleObjects(Some(handles), false, ms, QS_ALLINPUT);
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
    }
}

fn run(asks: Receiver<Ask>, wake: OwnedHandle, out: Outbox) {
    use std::sync::mpsc::TryRecvError;
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let mut w = Worker { hidden: Vec::new(), view: None, out };
    let mut tries = 0;
    'run: loop {
        loop {
            match asks.try_recv() {
                Ok(a) => {
                    if w.answer(a).is_none() {
                        break 'run;
                    }
                    CHANGED.set(true);
                    tries = 0;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => break 'run,
            }
        }
        if CHANGED.take() || tries > 0 {
            tries = if w.check() { 0 } else { tries + 1 };
        }
        // Calls to Explorer let events in too, so there may already be another change.
        let ms = if CHANGED.get() || tries > 0 { pause(tries) } else { None };
        if ms.is_none() {
            tries = 0;
        }
        wait(&[event(&wake)], ms.unwrap_or(INFINITE));
    }
    drop(w);
    unsafe { CoUninitialize() };
}
