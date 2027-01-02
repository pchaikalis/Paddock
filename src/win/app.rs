//! Owns all state and routes events. Anything that runs its own message loop (menus, message
//! boxes) must happen while the state is not borrowed: those are the free functions.

use super::editor::Colors;
use super::fence_window::{self as fw, Drag, FenceWin, Moving, PortalView, Rename, cursor, message_cursor, rect_of};
use super::paint::{self, FenceView, ItemView, Picture};
use super::settings_window::{Change, Values};
use super::steps::{self, Steps};
use super::tray::{self, Command, Tray};
use super::watcher::Watcher;
use super::worker::{self, Done, IconJob, Outbox};
use super::{Bitmap, Notify, WM_ACTION, WM_DONE, WM_DOUBLE_CLICK, WM_FOLDER, WM_STEP, WM_TRAY, WM_WATCH, customize_window, desktop, drop_target, folders, helper, mouse, overlay::{self, Blur}, registry, relocate, settings_window, start_menu::{self, StartMenu}, taskbar::{self, Bars, Wanted}, taskbar_theme, ui, veil::{self, Veil}, wide};
use crate::classic_menu;
use crate::dark_mode::{DarkMode, Step};
use crate::desktop_menu::Action;
use crate::desktop_state::DesktopState;
use crate::folders::{self as rules, Fit, FolderSettings, Support, View};
use crate::items::{MenuMode, MenuResult};
use crate::layout::{self, Edges, Grid, Monitor, Rect, TITLE_H, Zone, scale};
use crate::model::{Fence, FenceKind, ItemRef, Placement, Settings, to_front};
use crate::motion::{DIM_MS, HIDE_MS, Motion, OPEN_MS, SCROLL_MS, WAKE_MS};
use crate::portal::{display_name, rewritten};
use crate::presence::{self, Look, Presence, Rules};
use crate::shelf::{self, Failed, Shelf};
use crate::store::{self, Loaded};
use crate::style::Style;
use crate::start_menu::StartSettings;
use crate::taskbar::{Can, Layout, TaskbarSettings, Theme, enter_classic, leave_classic};
use crate::veil as hiding;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{OleInitialize, RevokeDragDrop};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result, w};

/// Monitors, work area or scaling changed.
const WM_REFRESH: u32 = WM_APP + 4;
/// Explorer has started again.
const WM_EXPLORER: u32 = WM_APP + 5;
/// Ask about items that were in fences before they could leave the desktop.
const WM_ASK: u32 = WM_APP + 8;

const T_SAVE: usize = 1;
const T_RECHECK: usize = 2;
const T_DESKTOP: usize = 3;
const T_REFRESH: usize = 4;
const T_LOADING: usize = 5;
const T_RETRY: usize = 6;
const T_PRESENCE: usize = 7;
const T_ZOOM: usize = 8;
const T_TASKBAR: usize = 9;
const T_FOLDERS: usize = 10;

const MAX_ICONS: usize = 128;

/// For a crash: what Windows' mode was before the Dark theme.
static DARK_MODE: Mutex<DarkMode> = Mutex::new(DarkMode { before: None, declined: false });

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static MAIN: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    static RECHECK_MS: Cell<u32> = const { Cell::new(0) };
    /// When folder windows are looked at again, after the next time.
    static FOLDERS_AGAIN: Cell<&'static [u32]> = const { Cell::new(&[]) };
    /// Explorer is being restarted. Ending the program now would leave the user without a taskbar.
    static RESTART: Cell<Option<JoinHandle<()>>> = const { Cell::new(None) };
}

/// Runs `f` with the app state. None if it is in use, or the app is starting or ending.
pub fn with<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}

pub fn refresh_later() {
    unsafe {
        let _ = PostMessageW(Some(MAIN.get()), WM_REFRESH, WPARAM(0), LPARAM(0));
    }
}

fn timer(id: usize, ms: u32) {
    unsafe {
        SetTimer(Some(MAIN.get()), id, ms, None);
    }
}

fn stop_timer(id: usize) {
    unsafe {
        let _ = KillTimer(Some(MAIN.get()), id);
    }
}

pub const ICONS_HIDDEN: &str =
    "Windows did not bring the desktop icons back. Start Paddock again, or right-click the desktop and choose View > Show desktop icons.";

fn message(text: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    let text = wide(text);
    // Over the window in use, so that nothing in it can be clicked meanwhile.
    unsafe { MessageBoxW(settings_window::active().or_else(customize_window::active), PCWSTR(text.as_ptr()), w!("Paddock"), style | MB_SETFOREGROUND) }
}

struct Icon {
    bitmap: Option<Bitmap>,
    used: u64,
    /// The file was written since. Shown until the new one is here.
    old: bool,
}

pub struct App {
    main: HWND,
    dir: PathBuf,
    settings: Settings,
    /// None if Windows does not say where the desktop is: then items are only linked.
    shelf: Option<Shelf>,
    shared_desktop: Option<PathBuf>,
    /// From the first time an icon on the shared desktop is hidden.
    veil: Option<Veil>,
    veiled: Vec<hiding::Veiled>,
    /// Only while the taskbar is customized.
    bars: Option<Bars>,
    /// Only while the Start menu has a theme.
    start_menu: Option<StartMenu>,
    /// The buttons of the taskbar were moved to the left, or were there already.
    aligned: bool,
    /// Windows was switched to dark for the Dark theme, or was dark already.
    dark_entered: bool,
    /// High contrast kept Windows' mode from being switched or given back.
    dark_waits: bool,
    /// The user has been told that it could not be switched, and it has not worked since.
    dark_failed: bool,
    taskbar_supported: bool,
    folders_support: Support,
    /// Paddock is closing: nothing gets a look any more.
    ending: bool,
    /// There are earlier views of folders to put back.
    tidied: bool,
    /// Until folders have been counted, asked about and changed.
    tidying: bool,
    tray: Tray,
    fences: Vec<FenceWin>,
    monitors: Vec<Monitor>,
    state: DesktopState,
    /// The desktop has been found at least once, so `state` is real.
    attached: bool,
    done: Receiver<Done>,
    out: Outbox,
    icon_jobs: Sender<IconJob>,
    icons: HashMap<(String, i32), Icon>,
    /// Icons asked for and not yet here.
    asked: HashSet<(String, i32)>,
    /// Those of them whose file was written meanwhile.
    ask_again: HashSet<(String, i32)>,
    /// How the files in shortcut fences were when last looked at. See `portal::stamp`.
    stamps: HashMap<String, u64>,
    /// Until the answer to `check_items` is here.
    checking: bool,
    /// Ctrl + wheel is turning: sizes only passed through are not worth loading icons for.
    zooming: bool,
    clock: u64,
    missing: HashSet<String>,
    save_failed: bool,
    /// What the times of movements count from.
    born: Instant,
    /// Only while a fence moves.
    steps: Option<Steps>,
    /// When the steps were asked for, until the first one comes.
    first_step: Option<u64>,
}

/// Another copy is running: it does the work. It may still be starting, so wait a little for it.
fn hand_over(action: Action) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        unsafe {
            if let Ok(h) = FindWindowW(w!("PaddockMain"), None) {
                let mut pid = 0;
                GetWindowThreadProcessId(h, Some(&mut pid));
                // The click was ours, so only we can let the folder dialog come to the front.
                let _ = AllowSetForegroundWindow(pid);
                let _ = PostMessageW(Some(h), WM_ACTION, WPARAM(action as usize), LPARAM(0));
                return;
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// `first` is done once the app is up, here or in the copy that is already running.
pub fn run(first: Option<Action>) -> Result<()> {

    unsafe {
        let _mutex = CreateMutexW(None, false, w!(r"Local\Paddock"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Some(a) = first {
                hand_over(a);
            }
            return Ok(());
        }
        let dir = store::settings_dir();
        let (settings, backup) = match store::load(&dir) {
            Ok(Loaded::Ok(s)) => (s, None),
            Ok(Loaded::Fresh) => (Settings::default(), None),
            Ok(Loaded::Recovered { backup }) => (Settings::default(), Some(backup)),
            Err(e) => {
                // Starting empty would overwrite the user's fences at the next save.
                message(&format!("Paddock could not read its settings and will not start.\n\n{e}\n\nDesktop items that were in a fence may be in the folder \"Paddock items\" next to your desktop folder."), MB_ICONERROR);
                return Ok(());
            }
        };
        // A run that was killed may have left them hidden: until they are back, that is ours to undo.
        desktop::note_icons_hidden(settings.icons_hidden_by_us);
        OleInitialize(None)?;
        let main_thread = std::thread::current().id();
        std::panic::set_hook(Box::new(move |_| {
            desktop::restore_icons();
            veil::reveal();
            let here = std::thread::current();
            if here.id() == main_thread {
                // The end of the program. After a panic in another thread it goes on.
                taskbar::crashed();
                folders::crashed();
                start_menu::restore();
                undo_dark_mode();
            } else if here.name() == Some(taskbar::THREAD) {
                taskbar::restore(false);
            } else if here.name() == Some(start_menu::THREAD) {
                start_menu::restore();
            }
        }));
        let main = create_main()?;
        MAIN.set(main);
        fw::register_class()?;
        let (tx, done) = channel();
        let out = Outbox { tx, notify: Notify::new(main) };
        let mut app = App {
            main,
            dir: dir.clone(),
            tray: Tray::new(main),
            fences: Vec::new(),
            monitors: desktop::monitors(),
            state: DesktopState::startup(true, settings.icons_hidden_by_us, settings.replace_desktop_icons),
            attached: false,
            done,
            icon_jobs: worker::start_icons(out.clone()),
            out,
            icons: HashMap::new(),
            asked: HashSet::new(),
            ask_again: HashSet::new(),
            stamps: HashMap::new(),
            checking: false,
            zooming: false,
            clock: 0,
            missing: HashSet::new(),
            save_failed: false,
            born: Instant::now(),
            steps: None,
            first_step: None,
            settings,
            shelf: relocate::shelf(),
            shared_desktop: relocate::shared_desktop(),
            veil: None,
            veiled: Vec::new(),
            bars: None,
            start_menu: None,
            aligned: false,
            dark_entered: false,
            dark_waits: false,
            dark_failed: false,
            taskbar_supported: true,
            folders_support: Support::default(),
            ending: false,
            // Damaged: Put back then says so.
            tidied: store::load_views(&dir).map_or(true, |v| !v.is_empty()),
            tidying: false,
        };
        if let Some(b) = backup {
            let name = b.file_name().unwrap_or_default().to_string_lossy();
            app.tray.notify(&format!("The settings file was damaged, so Paddock started empty. The old file was kept as {name}."));
        }
        app.take_again();
        for id in app.settings.fences.iter().map(|f| f.id).collect::<Vec<_>>() {
            app.open_window(id);
        }
        app.attach();
        app.check_missing(None);
        app.update_veil();
        // The last run may have been killed.
        app.restore_taskbar();
        app.with_dark_mode(|a| {
            a.update_taskbar();
            a.start_start_menu();
        });
        app.release_folders();
        app.start_folders();
        if app.settings.move_items && !std::mem::replace(&mut app.settings.asked_to_hide, true) {
            app.save_soon();
            Notify::new(main).post(WM_ASK, 0, 0);
        }
        if app.settings.desktop_menu {
            // Not worth a message at every start.
            let _ = registry::set_desktop_menu(true);
        }
        APP.set(Some(app));
        if let Some(a) = first {
            Notify::new(main).post(WM_ACTION, a as usize, 0);
        }

        mouse::start(Notify::new(main));
        SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(on_foreground), 0, 0, WINEVENT_OUTOFCONTEXT);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if !settings_window::is_dialog_message(&msg) && !customize_window::is_dialog_message(&msg) {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if let Some(restart) = RESTART.take() {
            let _ = restart.join();
            // The icons could not come back while there was no Explorer.
            let start = Instant::now();
            while !desktop::restore_icons() {
                if start.elapsed() > Duration::from_secs(5) {
                    message(ICONS_HIDDEN, MB_ICONWARNING);
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(200));
            }
            store::icons_are_back(&dir);
        }
    }
    Ok(())
}

/// The program is about to end by a crash: Windows gets its earlier mode back. In high contrast the
/// next start does it.
fn undo_dark_mode() {
    if ui::high_contrast() {
        return;
    }
    if let Ok(mut m) = DARK_MODE.try_lock()
        && let Some(to) = m.leave(registry::light_taskbar())
    {
        let _ = registry::set_light_taskbar(to);
    }
    registry::finish_telling();
}

/// Hidden, but a normal top-level window: message-only windows get no broadcasts.
fn create_main() -> Result<HWND> {
    unsafe {
        TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        let inst = GetModuleHandleW(None)?;
        let class = WNDCLASSW { lpfnWndProc: Some(main_proc), hInstance: inst.into(), lpszClassName: w!("PaddockMain"), ..Default::default() };
        RegisterClassW(&class);
        CreateWindowExW(WS_EX_TOOLWINDOW, w!("PaddockMain"), w!("Paddock"), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst.into()), None)
    }
}

unsafe extern "system" fn on_foreground(_: HWINEVENTHOOK, _: u32, h: HWND, _: i32, _: i32, _: u32, _: u32) {
    recheck_order();
    // The state may be in use, so it queues behind it.
    if folders::is_folder(h) {
        Notify::new(MAIN.get()).post(WM_FOLDER, h.0 as usize, 0);
    } else if folders::leave() {
        // Explorer also takes the look away from a window that goes to the back.
        Notify::new(MAIN.get()).post(WM_FOLDER, 0, 0);
    }
}

/// Now, and at 150, 300, 600 and 1200 ms: Windows can reorder well after the event.
fn recheck_order() {
    restack();
    RECHECK_MS.set(150);
    timer(T_RECHECK, 150);
}

fn restack() {
    let shown = with(|a| if a.state.hidden { Vec::new() } else { a.fences.iter().map(|f| f.hwnd).collect() });
    if let Some(shown) = shown.filter(|s| !s.is_empty()) {
        desktop::restack(&shown);
    }
}

unsafe extern "system" fn main_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_DOUBLE_CLICK => {
                with(|a| if a.settings.double_click_hides { a.toggle_hidden() });
                return LRESULT(0);
            }
            WM_ACTION => {
                if let Some(a) = Action::from_code(wp.0) {
                    let _ = SetForegroundWindow(h);
                    act(a);
                }
                return LRESULT(0);
            }
            WM_TIMER => {
                on_timer(wp.0);
                return LRESULT(0);
            }
            WM_DONE => {
                // One at a time, so nothing is held while a result is handled.
                while let Some(Some(d)) = with(|a| a.done.try_recv().ok()) {
                    on_done(d);
                }
                return LRESULT(0);
            }
            WM_WATCH => {
                with(|a| a.folder_changed(wp.0 as u64, lp.0 != 0));
                return LRESULT(0);
            }
            WM_TRAY => {
                if matches!(lp.0 as u32, WM_RBUTTONUP | WM_LBUTTONUP) {
                    tray_menu();
                }
                return LRESULT(0);
            }
            // These can arrive while the state is in use, so they queue behind it.
            WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED => refresh_later(),
            WM_REFRESH => {
                refresh();
                // Windows may still be moving things around.
                timer(T_REFRESH, 1000);
                return LRESULT(0);
            }
            WM_EXPLORER => {
                with(|a| {
                    a.tray.add();
                    if let Some(v) = &a.veil {
                        v.explorer_started();
                    }
                    if let Some(b) = &a.bars {
                        b.look_again();
                    }
                    a.attach();
                });
                recheck_order();
                return LRESULT(0);
            }
            WM_STEP => {
                // First, or a state that is in use would end the steps.
                steps::handled();
                with(App::step);
                return LRESULT(0);
            }
            WM_FOLDER => {
                let front = HWND(wp.0 as *mut _);
                with_folders(|a| a.dress_folder(front));
                if with(|a| a.folders_wanted()) == Some(true) {
                    folders::follow(front, Notify::new(h));
                    // Explorer sets its own frame late.
                    FOLDERS_AGAIN.set(&[40, 60, 200, 700, 2000]);
                    timer(T_FOLDERS, 30);
                }
                return LRESULT(0);
            }
            WM_ASK => {
                ask_about_links();
                return LRESULT(0);
            }
            WM_CLOSE => {
                quit();
                return LRESULT(0);
            }
            WM_ENDSESSION if wp.0 != 0 => {
                with(App::wind_down);
            }
            WM_DESTROY => PostQuitMessage(0),
            m if m != 0 && m == TASKBAR_CREATED.get() => {
                let _ = PostMessageW(Some(h), WM_EXPLORER, WPARAM(0), LPARAM(0));
            }
            _ => {}
        }
        DefWindowProcW(h, msg, wp, lp)
    }
}

fn on_timer(id: usize) {
    if id != T_RETRY && id != T_RECHECK && id != T_DESKTOP {
        stop_timer(id);
    }
    match id {
        T_SAVE => {
            with(App::save_now);
        }
        T_RECHECK => {
            restack();
            let next = RECHECK_MS.get() * 2;
            RECHECK_MS.set(next);
            if next <= 1200 { timer(T_RECHECK, next) } else { stop_timer(T_RECHECK) }
        }
        T_DESKTOP => {
            with(App::attach);
            recheck_order();
        }
        T_REFRESH => refresh(),
        T_LOADING => {
            with(App::show_loading);
        }
        T_ZOOM => {
            with(|a| {
                a.zooming = false;
                a.redraw_all();
            });
        }
        T_TASKBAR => {
            with(App::restore_taskbar);
        }
        T_FOLDERS => {
            with_folders(App::update_folders);
            if let [next, rest @ ..] = FOLDERS_AGAIN.get() {
                FOLDERS_AGAIN.set(rest);
                timer(T_FOLDERS, *next);
            }
        }
        T_PRESENCE => {
            with(App::update_presence);
        }
        T_RETRY => {
            with(App::retry_portals);
        }
        _ => {}
    }
}

fn on_done(d: Done) {
    match d {
        Done::Picked(Some(path)) => {
            with(|a| a.new_portal(path));
        }
        Done::Colored { fence, button, color } => customize_window::picked(fence, button, color),
        Done::MenuClosed { fence } => {
            with(|a| a.release(fence));
        }
        Done::ItemMenu { fence, target, result, closed } => {
            match result {
                MenuResult::RemoveFromFence => {
                    stayed(with(|a| a.remove_item(fence, &target)).unwrap_or_default());
                }
                MenuResult::Rename => rename_file(fence, &target),
                MenuResult::Failed => {
                    with(|a| a.check_missing(Some(target)));
                }
                MenuResult::Done => {}
            }
            // Last, so a rename box has taken over by now.
            if !closed {
                with(|a| a.release(fence));
            }
        }
        Done::Taskbar { supported } => {
            let now = with(|a| {
                // One that comes after it was turned off is out of date.
                a.taskbar_supported = supported || a.bars.is_none();
                a.values()
            });
            if let Some(v) = now {
                settings_window::show(&v);
            }
        }
        Done::ToTidy { to, count } => {
            let yes = if count == 0 {
                message("All your folders have this view already.", MB_ICONINFORMATION);
                false
            } else {
                message(&rules::ask(count, to), MB_YESNO | MB_ICONQUESTION) == IDYES
            };
            let now = with(|a| {
                if yes { a.change_views(Some(to)) } else { a.tidying = false }
                a.values()
            });
            if let Some(v) = now {
                settings_window::show(&v);
            }
        }
        Done::Tidied { put_back, failed, left } => {
            let now = with(|a| {
                (a.tidying, a.tidied) = (false, left);
                a.values()
            });
            if let Some(v) = now {
                settings_window::show(&v);
            }
            match failed {
                Ok(n) => {
                    if let Some(text) = rules::report(put_back, n) {
                        message(&text, MB_ICONWARNING);
                    }
                }
                Err(e) => {
                    let file = with(|a| store::views_file(&a.dir)).unwrap_or_default();
                    message(&rules::trouble(put_back, &file, &e), MB_ICONWARNING);
                }
            }
        }
        d => {
            with(|a| a.on_done(d));
        }
    }
}

fn restarting() -> bool {
    let restart = RESTART.take();
    let running = restart.as_ref().is_some_and(|r| !r.is_finished());
    RESTART.set(restart);
    running
}

fn stayed(items: Failed) {
    if !items.is_empty() {
        message(&format!("These items could not be moved:\n\n{}\n\nThey are still in this folder:\n{}", shelf::describe(&items), shelf::folders(&items)), MB_ICONWARNING);
    }
}

fn quit() {
    settings_window::close();
    customize_window::close();
    // First, so their spots are still free.
    with(App::unveil);
    // During a restart, `run` tries again once Explorer is back.
    let stuck = with(App::put_back).unwrap_or_default();
    if !stuck.is_empty() {
        let text = format!("These items could not go back to your desktop:\n\n{}\n\nThey are safe in this folder:\n{}\n\nIf one is open in a program, close it, then start and close Paddock again. You can also move them back yourself.", shelf::describe(&stuck), shelf::folders(&stuck));
        message(&text, MB_ICONWARNING);
    }
    if with(App::wind_down) == Some(false) && !restarting() {
        message(ICONS_HIDDEN, MB_ICONWARNING);
    }
    // Out of the state first: dropping it closes windows, which send messages.
    let app = APP.with(|a| a.borrow_mut().take());
    if let Some(app) = app {
        for f in &app.fences {
            unsafe {
                let _ = RevokeDragDrop(f.hwnd);
                let _ = DestroyWindow(f.hwnd);
            }
        }
        let main = app.main;
        drop(app);
        unsafe {
            let _ = DestroyWindow(main);
        }
    }
}

// ---- Menus ----

fn act(a: Action) {
    match a {
        Action::NewFence => with(App::new_fence),
        Action::NewPortal => with(|a| a.out.run(|| Done::Picked(helper::pick_folder()))),
    };
}

fn tray_menu() {
    let Some(hidden) = with(|a| a.state.hidden) else { return };
    match tray::menu(MAIN.get(), hidden) {
        Some(Command::NewFence) => {
            act(Action::NewFence);
        }
        Some(Command::NewPortal) => {
            act(Action::NewPortal);
        }
        Some(Command::HideShow) => {
            with(App::toggle_hidden);
        }
        Some(Command::Settings) => {
            if let Some(v) = with(|a| a.values()) {
                settings_window::open(&v);
            }
        }
        Some(Command::Exit) => quit(),
        None => {}
    }
}

/// Puts one changed setting into effect. The window then shows what is really so: a change that
/// failed or was refused flips back.
pub fn apply(change: Change) {
    let worked = |r: std::io::Result<()>| {
        if let Err(e) = &r {
            message(&format!("This setting could not be changed.\n\n{e}"), MB_ICONWARNING);
        }
        r.is_ok()
    };
    with(|a| {
        if asks_for_dark(change, &a.settings) {
            a.settings.dark_mode.declined = false;
        }
    });
    match change {
        Change::ClassicMenu(on) => switch_classic_menu(on),
        Change::Autostart(on) => {
            worked(registry::set_autostart(on));
        }
        Change::Animations(on) => {
            with(|a| {
                a.set(|s| s.animations = on);
                if let Some(b) = &a.bars {
                    b.set(a.wanted_taskbar());
                }
                a.follow_start_menu();
            });
        }
        Change::ReplaceIcons(on) => {
            with(|a| if a.state.replace != on { a.toggle_replace() });
        }
        Change::DesktopMenu(on) => {
            if worked(registry::set_desktop_menu(on)) {
                with(|a| a.set(|s| s.desktop_menu = on));
            }
        }
        Change::DoubleClick(on) => {
            with(|a| a.set(|s| s.double_click_hides = on));
        }
        Change::AutoHide(on) => {
            with(|a| a.set(|s| s.auto_hide = on));
        }
        Change::Seconds(n) => {
            with(|a| a.set(|s| s.auto_hide_secs = n));
        }
        Change::Percent(n) => {
            with(|a| a.set(|s| s.auto_hide_percent = n));
        }
        Change::MoveItems(on) => switch_move_items(on),
        Change::AutoCollapse(on) => {
            with(|a| a.set(|s| s.auto_collapse = on));
        }
        Change::Taskbar(on) => change_taskbar(|t| t.on = on),
        Change::TaskbarLayout(l) => change_taskbar(|t| t.layout = l),
        Change::TaskbarOpacity(n) => change_taskbar(|t| t.set_opacity(n, can(t.theme))),
        Change::TaskbarDarkness(n) => change_taskbar(|t| t.darkness = n),
        Change::TaskbarCorners(n) => change_taskbar(|t| t.set_corners(n as i32, can(t.theme))),
        Change::TaskbarSpace(n) => change_taskbar(|t| t.now_mut().space = n as i32),
        Change::TaskbarTheme(n) => change_taskbar(|t| t.theme = n),
        Change::TaskbarFade(on) => change_taskbar(|t| t.fade = on),
        Change::TaskbarFull(on) => change_taskbar(|t| t.now_mut().full = on),
        Change::StartMenu(on) => change_start_menu(|t| t.on = on),
        Change::StartTheme(n) => change_start_menu(|t| t.theme = n),
        Change::StartOpacity(n) => change_start_menu(|t| t.opacity = n),
        Change::StartDarkness(n) => change_start_menu(|t| t.darkness = n),
        Change::Folders(on) => change_folders(|f| f.on = on),
        Change::FolderLook(l) => change_folders(|f| f.look = l),
        Change::FolderView(v) => change_folders(|f| f.view = v),
        Change::TighterRows(on) => {
            if let Some(r) = with(|a| a.switch_rows(on)) {
                worked(r);
            }
        }
        Change::Tidy => {
            with(|a| {
                let to = a.settings.folders.view;
                a.tidying = true;
                a.out.run(move || Done::ToTidy { to, count: rules::to_change(&registry::HkcuViews::default(), to) });
            });
        }
        Change::PutBack => {
            with(|a| a.change_views(None));
        }
    }
    show_values();
}

/// The user wants the Dark theme, even if they chose light in Windows before.
fn asks_for_dark(change: Change, s: &Settings) -> bool {
    match change {
        Change::TaskbarTheme(t) | Change::StartTheme(t) => t == Theme::Dark,
        Change::Taskbar(on) => on && s.taskbar.theme == Theme::Dark,
        Change::StartMenu(on) => on && s.start_menu.theme == Theme::Dark,
        _ => false,
    }
}

/// Also tells the settings window if folder windows turn out to take the look or not.
fn with_folders(f: impl FnOnce(&mut App)) {
    let was = with(|a| a.folders_fit());
    with(f);
    if with(|a| a.folders_fit()) != was {
        show_values();
    }
}

/// In the settings window, if it is open.
fn show_values() {
    if let Some(v) = with(|a| a.values()) {
        settings_window::show(&v);
    }
}

fn refresh() {
    with(App::refresh);
    // Folder windows and the Dark theme can show in dark mode only, and their pages say so.
    show_values();
}

/// What Windows can show now. It is asked about blur only if the theme needs it.
fn can(theme: Theme) -> Can {
    Can { blur: overlay::blur_for(theme) == Blur::Yes, dark: ui::dark_taskbar() }
}

fn change_taskbar(change: impl FnOnce(&mut TaskbarSettings)) {
    with(|a| {
        change(&mut a.settings.taskbar);
        a.settings.clamp();
        a.save_now();
        a.with_dark_mode(App::update_taskbar);
    });
}

fn change_start_menu(change: impl FnOnce(&mut StartSettings)) {
    with(|a| {
        change(&mut a.settings.start_menu);
        a.settings.clamp();
        a.save_now();
        a.with_dark_mode(App::update_start_menu);
    });
}

fn change_folders(change: impl FnOnce(&mut FolderSettings)) {
    with(|a| {
        change(&mut a.settings.folders);
        a.save_now();
        // Worth another try: it may have been one odd window.
        a.folders_support = Support::default();
        a.start_folders();
    });
}

fn switch_move_items(on: bool) {
    with(|a| {
        a.set(|s| s.move_items = on);
        if !on {
            hiding::hide_none(&mut a.settings);
            a.update_veil();
        }
    });
    if on {
        ask_about_links();
    } else {
        stayed(with(|a| a.let_go(None)).unwrap_or_default());
    }
}

/// Items in fences that still show on the desktop.
fn ask_about_links() {
    let links = with(|a| {
        let own = a.shelf.as_ref().map(|h| h.on_desktop(&a.settings)).unwrap_or_default();
        let shared = a.shared_desktop.as_ref().map(|d| hiding::showing(&a.settings, d)).unwrap_or_default();
        [own, shared].concat()
    }).unwrap_or_default();
    if links.is_empty() {
        return;
    }
    let mut names: Vec<_> = links.iter().take(10).filter_map(|l| Some(Path::new(l).file_stem()?.to_string_lossy().into_owned())).collect();
    if links.len() > names.len() {
        names.push("...".into());
    }
    let ask = format!("These items are in your fences and still show on the desktop:\n\n{}\n\nShow them only in the fences? They return to the desktop when you close Paddock.", names.join("\n"));
    if message(&ask, MB_YESNO | MB_ICONQUESTION) == IDYES {
        stayed(with(|a| a.take(&links)).unwrap_or_default());
    }
}

fn switch_classic_menu(on: bool) {
    // One at a time: a second restart could close the Explorer the first one has just started.
    if restarting() {
        message("Explorer is still restarting. Try again in a moment.", MB_ICONINFORMATION);
        return;
    }

    let result = with(|a| {
        let mut keys = registry::HkcuClsids::default();
        let added = &mut a.settings.classic_menu_keys_added;
        let had = added.len();
        let r = if on { classic_menu::turn_on(&mut keys, added) } else { classic_menu::turn_off(&mut keys, added) };
        let changed = had != added.len();
        a.save_now();
        (r, changed, classic_menu::is_on(&keys))
    });
    let Some((result, changed, now_on)) = result else { return };
    if let Err(e) = result {
        message(&format!("The right-click menu could not be changed.\n\n{e}"), MB_ICONWARNING);
        return;
    }
    if !on && now_on {
        message("The classic menu stays on, because its registry keys were not made by Paddock. They were left alone.", MB_ICONINFORMATION);
    }
    if !on && !changed {
        return;
    }
    let ask = "Windows Explorer must restart to apply this. Open folder windows will close. Restart now?\n\nChoose No to apply it the next time you sign in.";
    if message(ask, MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES && !restarting() {
        RESTART.set(Some(std::thread::spawn(|| {
            if let Err(e) = registry::restart_explorer() {
                message(&format!("Explorer could not be restarted. The change applies the next time you sign in.\n\n{e}"), MB_ICONWARNING);
            }
        })));
    }
}

pub fn right_click(id: u64, at: (i32, i32)) {
    let Some((zone, item)) = with(|a| (a.zone_at(id, at.0, at.1), a.item_at(id, at.0, at.1))) else { return };
    match (zone, item) {
        (Some(Zone::Body), Some(target)) => item_menu(id, target),
        _ => fence_menu(id),
    }
}

fn item_menu(id: u64, target: String) {
    let Some((portal, missing)) = with(|a| (a.is_portal(id), a.missing.contains(&target))) else { return };
    if missing && !portal {
        with(|a| a.hold(id));
        if tray::popup(MAIN.get(), &[Some((1, "Remove from fence", false))]) == 1 {
            stayed(with(|a| a.remove_item(id, &target)).unwrap_or_default());
        }
        with(|a| a.release(id));
        return;
    }
    let mode = if portal { MenuMode::Portal } else { MenuMode::Shortcut };
    let (x, y) = cursor();
    with(|a| {
        a.hold(id);
        let out = a.out.clone();
        a.out.run(move || {
            let mut closed = false;
            let result = helper::show_menu(mode, x, y, &target, || {
                closed = true;
                out.send(Done::MenuClosed { fence: id });
            });
            Done::ItemMenu { fence: id, target, result, closed }
        })
    });
}

fn fence_menu(id: u64) {
    const RENAME: usize = 1;
    const ROLL: usize = 2;
    const DELETE: usize = 3;
    const CUSTOMIZE: usize = 4;
    let Some((rolled, by_itself)) = with(|a| {
        a.hold(id);
        (a.rolled(id), a.settings.auto_collapse)
    }) else {
        return;
    };
    let roll = if rolled { "Unroll" } else { "Roll up" };
    let mut entries = vec![Some((RENAME, "Rename", false)), Some((CUSTOMIZE, "Customize...", false)), Some((ROLL, roll, false)), None, Some((DELETE, "Delete fence", false))];
    if by_itself {
        entries.remove(2);
    }
    match tray::popup(MAIN.get(), &entries) {
        RENAME => {
            if let Some(Some((r, dpi, title, colors))) = with(|a| a.title_box(id)) {
                let all = title.encode_utf16().count();
                ask_name(id, r, dpi, colors, title, all, Rename::Fence(id));
            }
        }
        CUSTOMIZE => customize(id),
        ROLL => {
            with(|a| a.toggle_roll(id));
        }
        DELETE if message("Delete this fence? Your files are kept. Items that came from your desktop go back there, unless another fence shows them too.", MB_YESNO | MB_ICONQUESTION) == IDYES => {
            if customize_window::fence() == Some(id) {
                customize_window::close();
            }
            stayed(with(|a| a.delete_fence(id)).unwrap_or_default());
        }
        _ => {}
    }
    with(|a| a.release(id));
}

// ---- Customize ----

fn customize(id: u64) {
    let Some(Some((title, style, r))) = with(|a| {
        let (f, win) = (a.fence(id)?, a.win(id)?);
        Some((f.title.clone(), f.style, a.place_of(win)))
    }) else {
        return;
    };
    // Open and bright as long as the window is there, or the changes could not be seen.
    if customize_window::open(id, &title, style, r) {
        with(|a| a.hold(id));
    }
}

/// The Customize window has closed.
pub fn customized(id: u64) {
    with(|a| a.release(id));
}

pub fn restyle(id: u64, style: Style) {
    with(|a| {
        if let Some(f) = a.fence_mut(id) {
            f.style = style;
            a.paint(id);
            a.save_soon();
        }
    });
}

/// Gives every fence the look of this one.
pub fn restyle_all(id: u64) {
    let Some(Some((style, lost))) = with(|a| {
        let style = a.fence(id)?.style;
        let own = |f: &&Fence| f.style != style && f.style != Style::default();
        Some((style, a.settings.fences.iter().filter(own).count()))
    }) else {
        return;
    };
    let ask = "Other fences have a look of their own. Replace it?";
    if lost > 0 && message(ask, MB_YESNO | MB_ICONQUESTION) != IDYES {
        return;
    }
    with(|a| {
        a.settings.fences.iter_mut().for_each(|f| f.style = style);
        a.redraw_all();
        a.save_soon();
    });
}

pub fn pick_color(fence: u64, button: i32, now: Style, owner: HWND) {
    let owner = owner.0 as isize;
    with(|a| {
        a.out.run(move || {
            let current = customize_window::color_of(now, button);
            Done::Colored { fence, button, color: helper::pick_color(owner, current, [now.back, now.title, now.text]) }
        })
    });
}

fn rename_file(id: u64, target: &str) {
    let Some(Some((r, dpi, colors))) = with(|a| a.label_box(id, target)) else { return };
    let path = PathBuf::from(target);
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    // Like Explorer: select the name without its ending.
    let stem = if path.is_dir() { None } else { path.file_stem().map(|s| s.to_string_lossy().encode_utf16().count()) };
    let select = stem.unwrap_or(name.encode_utf16().count());
    ask_name(id, r, dpi, colors, name, select, Rename::File(path));
}

fn ask_name(fence: u64, r: Rect, dpi: u32, colors: Colors, name: String, select: usize, what: Rename) {
    with(|a| {
        a.hold(fence);
        a.out.run(move || {
            let text = helper::ask_name(r, dpi, colors, &name, select);
            Done::Typed { fence, what, text }
        })
    });
}

// ---- State ----

impl App {
    fn fence(&self, id: u64) -> Option<&Fence> {
        self.settings.fences.iter().find(|f| f.id == id)
    }

    pub fn fence_mut(&mut self, id: u64) -> Option<&mut Fence> {
        self.settings.fences.iter_mut().find(|f| f.id == id)
    }

    fn win(&self, id: u64) -> Option<&FenceWin> {
        self.fences.iter().find(|f| f.id == id)
    }

    fn win_mut(&mut self, id: u64) -> Option<&mut FenceWin> {
        self.fences.iter_mut().find(|f| f.id == id)
    }

    fn ids(&self) -> Vec<u64> {
        self.fences.iter().map(|f| f.id).collect()
    }

    fn at_bottom(&self, id: u64) -> bool {
        self.fence(id).is_some_and(|f| f.at_bottom)
    }

    fn is_portal(&self, id: u64) -> bool {
        self.win(id).is_some_and(|f| f.portal.is_some())
    }

    fn set(&mut self, change: impl FnOnce(&mut Settings)) {
        change(&mut self.settings);
        self.settings.clamp();
        self.save_now();
        self.update_presence();
        // The share or the rule itself may have changed, not only who is dimmed or open.
        for id in self.ids() {
            self.place(id);
        }
    }

    // ---- Auto hide and auto collapse ----

    /// Whether only the title bar shows, by the user's choice or by itself.
    fn rolled(&self, id: u64) -> bool {
        let look = self.win(id).map_or(Look { dimmed: false, open: false }, |w| w.look);
        presence::rolled(&Rules::of(&self.settings), look, self.fence(id).is_some_and(|f| f.rolled_up))
    }

    /// Looks at every fence, applies what changed, and sets the timer only if something is due.
    fn update_presence(&mut self) {
        let now = unsafe { GetTickCount64() };
        let rules = Rules::of(&self.settings);
        let (mut next, mut dim, mut turn) = (None::<u64>, Vec::new(), Vec::new());
        for w in &mut self.fences {
            w.presence.set_here(w.pointer || w.drag_over || w.busy > 0 || w.drag.is_some(), now);
            let (look, due) = w.presence.update(&rules, now);
            next = next.into_iter().chain(due).min();
            let old = std::mem::replace(&mut w.look, look);
            if old.dimmed != look.dimmed {
                dim.push(w.id);
            }
            if old.open != look.open {
                turn.push((w.id, w.hwnd, look.open));
            }
        }
        match next {
            Some(ms) => timer(T_PRESENCE, ms as u32),
            None => stop_timer(T_PRESENCE),
        }
        let smooth = self.moves();
        for id in dim {
            if smooth { self.dim(id) } else { self.paint(id) }
        }
        for (id, hwnd, open) in turn {
            if open {
                desktop::raise(hwnd, &self.fences.iter().map(|f| f.hwnd).collect::<Vec<_>>());
            }
            self.roll(id);
        }
    }

    // ---- Movements ----

    fn now(&self) -> u64 {
        self.born.elapsed().as_millis() as u64
    }

    /// Whether changes are shown as movements, or at once.
    fn moves(&self) -> bool {
        self.state.fences_visible() && self.animates()
    }

    fn animates(&self) -> bool {
        self.settings.animations && self.attached && steps::windows_animates()
    }

    /// Where the fence is, or will be when it has finished moving.
    fn place_of(&self, win: &FenceWin) -> Rect {
        win.moving.as_ref().map_or_else(|| rect_of(win.hwnd), Moving::end)
    }

    /// Of 255, when nothing fades.
    fn wanted_strength(&self, win: &FenceWin) -> i32 {
        if win.leaving {
            return 0;
        }
        let percent = if win.look.dimmed { self.settings.auto_hide_percent } else { 100 };
        (255 * percent / 100) as i32
    }

    fn dim(&mut self, id: u64) {
        let now = self.now();
        let Some(to) = self.win(id).map(|w| self.wanted_strength(w)) else { return };
        if let Some(w) = self.win_mut(id) {
            w.strength.go(to, if w.look.dimmed { DIM_MS } else { WAKE_MS }, now);
        }
        self.start_steps();
    }

    /// Opens or closes the fence, as the settings and `rolled` say.
    fn roll(&mut self, id: u64) {
        let (Some(f), Some(win)) = (self.fence(id), self.win(id)) else { return };
        if win.drag.is_some() {
            return;
        }
        let stand = |rolled_up| layout::stand(&f.placement, rolled_up, f.at_bottom, &self.monitors);
        let (open, closed) = (stand(false), stand(true));
        let to = if self.rolled(id) { closed.h } else { open.h };
        let at = rect_of(win.hwnd).h;
        if !self.moves() || (win.moving.is_none() && at == to) {
            self.place(id);
            return;
        }
        let now = self.now();
        if self.win(id).and_then(|w| w.moving.as_ref()).is_none_or(|m| (m.open, m.closed) != (open, closed)) {
            let Some(picture) = self.picture(id, open, false) else { return self.place(id) };
            if let Some(w) = self.win_mut(id) {
                w.moving = Some(Moving { picture, open, closed, height: Motion::still(at) });
            }
        }
        if let Some(m) = self.win_mut(id).and_then(|w| w.moving.as_mut()) {
            m.height.go(to, OPEN_MS, now);
        }
        self.start_steps();
    }

    /// Shows a fence that opens or closes as high as it is now.
    fn put_part(&mut self, id: u64) {
        let (now, from_top) = (self.now(), !self.at_bottom(id));
        if let Some(w) = self.win_mut(id)
            && let Some(m) = &mut w.moving
        {
            w.shown = w.strength.at(now);
            m.picture.put(w.hwnd, layout::on_the_way(m.closed, m.open, m.height.at(now)), from_top, w.shown as u8);
        }
    }

    /// Ends every movement of the fence where it was going.
    fn settle(&mut self, id: u64) {
        let Some(w) = self.win_mut(id) else { return };
        let changed = w.scroll != w.glide.goal() || w.shown != w.strength.goal();
        let end = w.arrive();
        if let Some(r) = end.or_else(|| changed.then(|| rect_of(w.hwnd))) {
            self.paint_at(id, r);
        }
        self.hide_if_left(id);
    }

    /// A fence that has faded out is hidden, and ready to be shown again.
    fn hide_if_left(&mut self, id: u64) {
        let now = self.now();
        let Some(w) = self.win_mut(id).filter(|w| w.leaving && w.strength.arrived(now)) else { return };
        unsafe {
            let _ = ShowWindow(w.hwnd, SW_HIDE);
        }
        w.leaving = false;
        fw::let_through(w.hwnd, false);
        let Some(to) = self.win(id).map(|w| self.wanted_strength(w)) else { return };
        if let Some(w) = self.win_mut(id) {
            w.strength = Motion::still(to);
            w.shown = to;
            paint::fade(w.hwnd, to as u8);
        }
    }

    /// Fades the fence out, or in again.
    fn leave(&mut self, id: u64, leaving: bool) {
        let now = self.now();
        let Some(w) = self.win_mut(id) else { return };
        let hidden = unsafe { !IsWindowVisible(w.hwnd).as_bool() };
        if leaving == (w.leaving || hidden) {
            return;
        }
        w.leaving = leaving;
        fw::let_through(w.hwnd, leaving);
        if hidden {
            w.strength = Motion::still(0);
            w.shown = 0;
            paint::fade(w.hwnd, 0);
            unsafe {
                let _ = ShowWindow(w.hwnd, SW_SHOWNOACTIVATE);
            }
        }
        let Some(to) = self.win(id).map(|w| self.wanted_strength(w)) else { return };
        if let Some(w) = self.win_mut(id) {
            w.strength.go(to, HIDE_MS, now);
        }
        self.start_steps();
    }

    fn settle_all(&mut self) {
        self.ids().into_iter().for_each(|id| self.settle(id));
    }

    fn start_steps(&mut self) {
        if self.steps.is_none() {
            self.first_step = Some(self.now());
            self.steps = Steps::start(self.out.notify);
            if self.steps.is_none() {
                self.settle_all();
            }
        }
    }

    /// Everything that moves, a little further. Late steps skip ahead, as the clock decides.
    fn step(&mut self) {
        // Hiding the desktop icons can take longer than half a fade. Without this, only the rest
        // of it would be seen.
        if let Some(asked) = self.first_step.take() {
            self.born += Duration::from_millis((self.now() - asked).saturating_sub(16));
        }
        let now = self.now();
        let mut more = false;
        for id in self.ids() {
            let Some(w) = self.win_mut(id) else { continue };
            more |= !w.strength.arrived(now) || !w.glide.arrived(now);
            let scrolled = std::mem::replace(&mut w.scroll, w.glide.at(now)) != w.glide.at(now);
            match &w.moving {
                Some(m) if m.height.arrived(now) => {
                    let end = m.end();
                    w.moving = None;
                    self.paint_at(id, end);
                }
                Some(_) => {
                    more = true;
                    if scrolled { self.paint(id) } else { self.put_part(id) }
                }
                None if scrolled => self.paint(id),
                None if w.shown != w.strength.at(now) => {
                    w.shown = w.strength.at(now);
                    paint::fade(w.hwnd, w.shown as u8);
                }
                None => {}
            }
            self.hide_if_left(id);
        }
        if !more {
            self.steps = None;
        }
    }

    /// Keeps a fence open and bright while something that belongs to it is on screen.
    fn hold(&mut self, id: u64) {
        if let Some(w) = self.win_mut(id) {
            w.busy += 1;
        }
        self.update_presence();
    }

    fn release(&mut self, id: u64) {
        if let Some(w) = self.win_mut(id) {
            w.busy = w.busy.saturating_sub(1);
        }
        self.find_pointer(id);
    }

    /// Windows says nothing when a menu or a drag ends with the mouse already over a fence.
    fn find_pointer(&mut self, id: u64) {
        if let Some(w) = self.win_mut(id) {
            w.pointer = fw::has_pointer(w.hwnd);
            if w.pointer {
                fw::track_leave(w.hwnd);
            }
        }
        self.update_presence();
    }

    pub fn mouse_left(&mut self, id: u64) {
        self.set_hover(id, None);
        if let Some(w) = self.win_mut(id) {
            w.pointer = false;
        }
        self.update_presence();
    }

    fn dragged_over(&mut self, id: u64, over: bool) {
        if let Some(w) = self.win_mut(id) {
            w.drag_over = over;
        }
        if over { self.update_presence() } else { self.find_pointer(id) }
    }

    fn values(&self) -> Values {
        let s = &self.settings;
        Values {
            double_click: s.double_click_hides,
            classic_menu: classic_menu::is_on(&registry::HkcuClsids::default()),
            desktop_menu: s.desktop_menu,
            replace_icons: self.state.replace,
            autostart: registry::autostart(),
            animations: s.animations,
            auto_hide: s.auto_hide,
            seconds: s.auto_hide_secs,
            percent: s.auto_hide_percent,
            auto_collapse: s.auto_collapse,
            move_items: s.move_items,
            taskbar: s.taskbar.on,
            layout: s.taskbar.layout,
            adjust: s.taskbar.look_now(can(s.taskbar.theme)),
            taskbar_supported: self.taskbar_supported,
            theme: s.taskbar.theme,
            darkness: s.taskbar.darkness,
            dark_mode: ui::dark_taskbar(),
            blur: overlay::blur_for(s.taskbar.theme),
            fade: s.taskbar.fade,
            start_on: s.start_menu.on,
            start_theme: s.start_menu.theme,
            start_opacity: s.start_menu.opacity,
            start_darkness: s.start_menu.darkness,
            start_blur: overlay::blur_for(s.start_menu.theme),
            folders: s.folders.on,
            folder_look: s.folders.look,
            folder_view: s.folders.view,
            folders_fit: self.folders_fit(),
            tighter_rows: rules::is_tight(registry::compact_rows()),
            tidied: self.tidied,
            tidying: self.tidying,
        }
    }

    pub fn save_soon(&mut self) {
        timer(T_SAVE, 500);
    }

    fn save_now(&mut self) -> bool {
        stop_timer(T_SAVE);
        match store::save(&self.dir, &self.settings) {
            Ok(()) => {
                self.save_failed = false;
                true
            }
            Err(e) => {
                if !std::mem::replace(&mut self.save_failed, true) {
                    self.tray.notify(&format!("Your changes could not be saved: {e}"));
                }
                false
            }
        }
    }

    fn redraw(&self, id: u64) {
        if let Some(f) = self.win(id) {
            unsafe {
                let _ = InvalidateRect(Some(f.hwnd), None, false);
            }
        }
    }

    // ---- The desktop ----

    fn attach(&mut self) {
        let Some(d) = desktop::find_desktop() else {
            // Explorer is still starting.
            timer(T_DESKTOP, 1000);
            return;
        };
        stop_timer(T_DESKTOP);
        if !self.attached {
            self.attached = true;
            let s = &self.settings;
            self.state = DesktopState::startup(desktop::icons_visible(&d), s.icons_hidden_by_us, s.replace_desktop_icons);
        } else {
            self.look_at_icons();
        }
        self.settle_all();
        for f in &self.fences {
            desktop::attach(f.hwnd, &d);
        }
        self.apply_visibility(false);
    }

    /// Makes the desktop look as `state` says. The fences may fade, the icons cannot.
    fn apply_visibility(&mut self, smooth: bool) {
        if !self.attached {
            return;
        }
        if self.state.icons_were_visible
            && let Some(d) = desktop::find_desktop()
        {
            if self.state.icons_visible() {
                self.show_icons(&d);
            } else if self.settings.icons_hidden_by_us || self.mark_hidden() {
                desktop::note_icons_hidden(true);
                desktop::set_icons_visible(&d, false);
            } else {
                // Without the mark a crash could leave the icons hidden, so do not hide them.
                self.state.hidden = false;
                self.state.replace = false;
                self.settings.replace_desktop_icons = false;
            }
        }
        let show = self.state.fences_visible();
        if smooth && self.animates() {
            self.ids().into_iter().for_each(|id| self.leave(id, !show));
        } else {
            self.settle_all();
            for f in &self.fences {
                unsafe {
                    let _ = ShowWindow(f.hwnd, if show { SW_SHOWNOACTIVATE } else { SW_HIDE });
                }
            }
        }
        if show {
            desktop::restack(&self.fences.iter().map(|f| f.hwnd).collect::<Vec<_>>());
        }
    }

    fn mark_hidden(&mut self) -> bool {
        self.settings.icons_hidden_by_us = true;
        if !self.save_now() {
            self.settings.icons_hidden_by_us = false;
        }
        self.settings.icons_hidden_by_us
    }

    fn show_icons(&mut self, d: &desktop::Desktop) {
        if desktop::set_icons_visible(d, true) {
            desktop::note_icons_hidden(false);
            if self.settings.icons_hidden_by_us {
                self.settings.icons_hidden_by_us = false;
                self.save_now();
            }
        } else {
            // Explorer did not answer. The mark stays, and `attach` tries again.
            timer(T_DESKTOP, 1000);
        }
    }

    /// The user may have switched the icons off or on in Explorer's own menu since the start.
    fn look_at_icons(&mut self) {
        if let Some(d) = desktop::find_desktop() {
            self.state.observe(desktop::icons_visible(&d), self.settings.icons_hidden_by_us);
        }
    }

    fn toggle_hidden(&mut self) {
        self.look_at_icons();
        self.state.hidden = !self.state.hidden;
        self.apply_visibility(true);
    }

    fn toggle_replace(&mut self) {
        self.look_at_icons();
        self.state.replace = !self.state.replace;
        self.settings.replace_desktop_icons = self.state.replace;
        self.apply_visibility(false);
        self.save_now();
    }

    /// Before exit or sign-out: save and put the icons back. False if they are still hidden; the
    /// mark then stays, so the next start tries again.
    fn wind_down(&mut self) -> bool {
        self.ending = true;
        // First, because Windows allows only a few seconds at sign-out.
        self.save_now();
        self.settle_all();
        self.put_back();
        self.release_start_menu();
        self.release_taskbar();
        self.release_folders();
        // Before the mode: telling all windows of that can take longer than Windows waits.
        desktop::restore_icons();
        self.update_dark_mode();
        registry::finish_telling();
        // If that did not work, there may be no Explorer for a moment.
        let start = Instant::now();
        while !desktop::restore_icons() {
            if start.elapsed() > Duration::from_secs(2) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        if std::mem::take(&mut self.settings.icons_hidden_by_us) {
            self.save_now();
        }
        true
    }

    // ---- Fences ----

    fn placed(&self, f: &Fence) -> Rect {
        layout::stand(&f.placement, self.rolled(f.id), f.at_bottom, &self.monitors)
    }

    fn open_window(&mut self, id: u64) {
        let Some(f) = self.fence(id) else { return };
        let portal = match &f.kind {
            FenceKind::Portal { root } => Some(PortalView::new(root.into())),
            FenceKind::Shortcuts { .. } => None,
        };
        let Ok(hwnd) = fw::create(id, self.placed(f)) else { return };
        let dropped = |id, items| {
            with(|a| a.add_items(id, items));
        };
        let over = |id, over| {
            with(|a| a.dragged_over(id, over));
        };
        let _ = drop_target::register(hwnd, portal.is_none(), id, dropped, over);
        let is_portal = portal.is_some();
        self.fences.push(FenceWin { id, hwnd, scroll: 0, glide: Motion::still(0), hover: None, marker: None, drag: None, portal,
            presence: Presence::new(unsafe { GetTickCount64() }), look: Look { dimmed: false, open: false },
            strength: Motion::still(255), shown: 255, leaving: false, moving: None, pointer: false, drag_over: false, turned: 0, busy: 0,
        });
        if is_portal {
            self.open_folder(id);
        }
        self.paint(id);
        self.update_presence();
    }

    fn add_fence(&mut self, title: String, kind: FenceKind) {
        let id = self.settings.next_id();
        let (x, y) = cursor();
        let Some(m) = self.monitors.iter().find(|m| m.work.contains(x, y)).or(self.monitors.first()) else { return };
        // Each new one a little lower, so they do not hide each other.
        let step = 24 * (self.settings.fences.len() as i32 % 8);
        let placement = Placement { monitor: m.id.clone(), x: 80 + step, y: 80 + step, w: 320, h: 220 };
        self.settings.fences.push(Fence { id, title, placement, rolled_up: false, at_bottom: false, icon: layout::ICON, style: Default::default(), kind });
        self.state.hidden = false;
        self.open_window(id);
        self.attach();
        self.bring_forward(id);
        self.save_soon();
    }

    /// Shows a fence above the others, also after the next start: the first is on top.
    fn bring_forward(&mut self, id: u64) {
        to_front(&mut self.fences, |f| f.id == id);
        if to_front(&mut self.settings.fences, |f| f.id == id) {
            self.save_soon();
        }
        if let Some(w) = self.win(id) {
            desktop::raise(w.hwnd, &self.fences.iter().map(|f| f.hwnd).collect::<Vec<_>>());
        }
    }

    fn new_fence(&mut self) {
        self.add_fence("New fence".into(), FenceKind::Shortcuts { items: Vec::new() });
    }

    fn new_portal(&mut self, root: PathBuf) {
        // A whole drive has no name of its own.
        let title = root.file_name().unwrap_or(root.as_os_str()).to_string_lossy().into_owned();
        self.add_fence(title, FenceKind::Portal { root: root.to_string_lossy().into_owned() });
    }

    /// Keeps the fence if something in it could not go back to the desktop.
    fn delete_fence(&mut self, id: u64) -> Failed {
        let failed = self.let_go(Some(id));
        if !failed.is_empty() {
            return failed;
        }
        self.settings.fences.retain(|f| f.id != id);
        self.update_veil();
        if let Some(i) = self.fences.iter().position(|f| f.id == id) {
            let f = self.fences.remove(i);
            unsafe {
                let _ = RevokeDragDrop(f.hwnd);
                let _ = DestroyWindow(f.hwnd);
            }
        }
        self.save_soon();
        failed
    }

    fn toggle_roll(&mut self, id: u64) {
        if self.settings.auto_collapse {
            return;
        }
        let Some(f) = self.fence_mut(id) else { return };
        f.rolled_up = !f.rolled_up;
        self.roll(id);
        self.save_soon();
    }

    /// Moves the window to where the settings say it belongs, at once.
    fn place(&mut self, id: u64) {
        let (Some(f), Some(win)) = (self.fence(id), self.win(id)) else { return };
        if win.drag.is_some() {
            return;
        }
        let r = self.placed(f);
        if let Some(w) = self.win_mut(id) {
            w.arrive();
        }
        self.paint_at(id, r);
    }

    /// Stored placements stay as they are: a fence returns when its monitor does.
    fn refresh(&mut self) {
        // First: the themes below depend on it.
        self.follow_dark_mode();
        let monitors = desktop::monitors();
        if monitors.is_empty() {
            return;
        }
        // Also when it is another setting that changed, such as the desktop icons being hidden.
        // Fences on their way are then going to the right place already.
        let same = std::mem::replace(&mut self.monitors, monitors) == self.monitors;
        let now = self.now();
        for id in self.ids() {
            if !(same && self.win(id).is_some_and(|w| w.on_its_way(now))) {
                self.place(id);
            }
        }
        if let Some(b) = &self.bars {
            // Windows' own animations may have been switched off or on, too.
            b.set(self.wanted_taskbar());
        }
        self.follow_start_menu();
        self.start_folders();
    }

    // ---- Folder windows ----

    fn folders_fit(&self) -> Fit {
        // Not in high contrast either, which counts as light.
        if !super::ui::Look::now().dark {
            Fit::NeedsDark
        } else if self.folders_support.is_refused() {
            Fit::NotSupported
        } else {
            Fit::Yes
        }
    }

    /// Also when a window has refused it: the next one may not.
    fn folders_wanted(&self) -> bool {
        self.settings.folders.on && !self.ending && self.folders_fit() != Fit::NeedsDark
    }

    /// Now, and as after every switch of windows: Explorer may still have an earlier message to
    /// answer, and the window in front has to be followed.
    fn start_folders(&mut self) {
        self.update_folders();
        if self.folders_wanted() {
            Notify::new(self.main).post(WM_FOLDER, unsafe { GetForegroundWindow() }.0 as usize, 0);
        }
    }

    /// Gives all folder windows the look, or takes it from them.
    fn update_folders(&mut self) {
        if self.folders_wanted() {
            for h in folders::windows() {
                self.dress_folder(h);
            }
        } else {
            self.release_folders();
        }
    }

    fn dress_folder(&mut self, h: HWND) {
        if !self.folders_wanted() || !folders::is_folder(h) {
            return;
        }
        if self.settings.folders.before.is_none() {
            if !folders::is_ready(h) {
                return;
            }
            // On disk first, so that the next start can undo it after a crash.
            let Some(before) = folders::backdrop(h) else { return self.learn(h, false) };
            self.settings.folders.before = Some(before);
            if !self.save_now() {
                self.settings.folders.before = None;
                return;
            }
            folders::note(self.settings.folders.before);
        }
        self.learn(h, folders::dress(h, self.settings.folders.look));
    }

    /// A window that has just closed says nothing about Windows.
    fn learn(&mut self, h: HWND, took_it: bool) {
        if took_it || folders::is_folder(h) {
            self.folders_support = self.folders_support.after(took_it);
        }
    }

    fn switch_rows(&mut self, on: bool) -> std::io::Result<()> {
        let before = self.settings.folders.rows_before;
        let what = rules::switch_rows(registry::compact_rows(), on, &mut self.settings.folders.rows_before);
        // On disk first, so that removing Paddock can always undo it.
        if on && what.is_some() && !self.save_now() {
            self.settings.folders.rows_before = before;
            return Ok(()); // the user was told
        }
        let done = what.map_or(Ok(()), registry::set_compact_rows);
        if done.is_err() {
            self.settings.folders.rows_before = before;
        }
        self.save_now();
        done
    }

    /// Gives all folders a view, or puts the earlier ones back. Away from the interface.
    fn change_views(&mut self, to: Option<View>) {
        self.tidying = true;
        let dir = self.dir.clone();
        self.out.run(move || {
            let mut store = registry::HkcuViews::default();
            let mut known = match store::load_views(&dir) {
                Ok(k) => k,
                Err(e) => return Done::Tidied { put_back: to.is_none(), failed: Err(e), left: true },
            };
            let mut keep = |k: &[rules::Changed]| store::save_views(&dir, k);
            let failed = match to {
                Some(to) => rules::tidy(&mut store, &mut known, to, &mut keep),
                None => rules::put_back(&mut store, &mut known, &mut keep),
            };
            Done::Tidied { put_back: to.is_none(), failed, left: !known.is_empty() }
        });
    }

    /// The normal windows. The setting stays.
    fn release_folders(&mut self) {
        if let Some(before) = self.settings.folders.before.take() {
            folders::leave();
            folders::undress(before);
            folders::note(None);
            self.save_now();
        }
    }

    // ---- Windows' dark mode ----

    fn dark_wanted(&self) -> bool {
        self.settings.uses_dark() && !self.ending
    }

    /// Windows is dark before a theme needs it, and gets its mode back after the themes have let go.
    fn with_dark_mode(&mut self, update: impl FnOnce(&mut App)) {
        let wanted = self.dark_wanted();
        if wanted {
            self.update_dark_mode();
        }
        update(self);
        if !wanted {
            self.update_dark_mode();
        }
    }

    /// Switches Windows to dark, or gives the earlier mode back.
    fn update_dark_mode(&mut self) {
        let on = self.dark_wanted();
        let before = self.settings.dark_mode;
        let step = before.step(on, self.dark_entered, ui::high_contrast());
        self.dark_waits = step == Step::Wait;
        let current = registry::light_taskbar();
        let known = &mut self.settings.dark_mode;
        let what = match step {
            Step::Enter => known.enter(current),
            Step::Leave => known.leave(current),
            Step::Wait => {
                self.note_light_at_end(current);
                return;
            }
            Step::Nothing => {
                // Another failure later is told again.
                self.dark_failed = false;
                return;
            }
        };
        let changed = *known != before;
        // On disk first, so that the next start can undo it after a crash.
        let result = if on && changed && !self.save_now() {
            Err(None)
        } else {
            let write = if self.ending { registry::set_light_taskbar } else { registry::switch_light_taskbar };
            what.map_or(Ok(()), write).map_err(Some)
        };
        if let Err(e) = result {
            self.settings.dark_mode = before;
            if let Some(e) = e {
                let mode = if on { "switched to dark mode" } else { "switched back to light mode" };
                // A slider would tell it at each of its steps.
                if !std::mem::replace(&mut self.dark_failed, true) {
                    self.tray.notify(&format!("Windows could not be {mode}: {e}"));
                }
                self.save_now();
            }
            return;
        }
        self.dark_entered = on;
        self.dark_failed = false;
        self.note_dark_mode();
        if changed && !on {
            self.save_now();
        }
    }

    /// Closing in high contrast: whether the user has chosen light meanwhile would be forgotten.
    fn note_light_at_end(&mut self, current: Option<u32>) {
        let used = self.ending && self.dark_entered && self.settings.uses_dark();
        if used && self.settings.dark_mode.closes_in_contrast(current) {
            self.save_now();
        }
    }

    /// Something in Windows has changed: perhaps its mode, by the user, or high contrast is over.
    /// The caller updates the themes.
    fn follow_dark_mode(&mut self) {
        if ui::high_contrast() {
            return;
        }
        if self.dark_entered && self.dark_wanted() {
            if self.settings.dark_mode.noticed(registry::light_taskbar()) {
                self.dark_entered = false;
                self.note_dark_mode();
                self.save_now();
            }
        } else if self.dark_waits {
            self.update_dark_mode();
        }
    }

    fn note_dark_mode(&self) {
        *DARK_MODE.lock().unwrap_or_else(PoisonError::into_inner) = self.settings.dark_mode;
    }

    // ---- The Start menu ----

    /// None: as Windows shows it, also while Paddock closes.
    fn wanted_start_menu(&self) -> Option<start_menu::Style> {
        let t = &self.settings.start_menu;
        let can = can(t.theme);
        let theme = t.theme_now(can);
        let smooth = self.settings.animations && steps::windows_animates();
        let wanted = t.on && !self.ending && theme != Theme::Plain && !ui::high_contrast();
        wanted.then(|| start_menu::Style { theme, accent: ui::Look::now().accent, dark: ui::dark_taskbar(), opacity: t.opacity_now(can), blur: can.blur, smooth })
    }

    /// At the start of the program: the last run may have been killed.
    fn start_start_menu(&mut self) {
        self.update_start_menu();
        if self.start_menu.is_none() {
            // Its thread does so too. A Start menu that hangs must not hold this one up.
            std::thread::spawn(start_menu::restore);
        }
    }

    /// Makes it look as the settings say.
    fn update_start_menu(&mut self) {
        let Some(s) = self.wanted_start_menu() else {
            self.release_start_menu();
            return;
        };
        if !self.start_menu.as_ref().is_some_and(|m| m.set(s)) {
            self.start_menu = StartMenu::start(s);
        }
    }

    /// Something in Windows has changed. If its thread has crashed, it stays off until the user changes a setting.
    fn follow_start_menu(&mut self) {
        match (&self.start_menu, self.wanted_start_menu()) {
            (Some(m), Some(s)) => _ = m.set(s),
            _ => self.update_start_menu(),
        }
    }

    fn release_start_menu(&mut self) {
        if let Some(m) = self.start_menu.take()
            && !m.stop()
        {
            // It undoes the rest when it can, or the next start does.
            start_menu::make_solid();
        }
    }

    // ---- The taskbar ----

    fn wanted_taskbar(&self) -> Wanted {
        let t = &self.settings.taskbar;
        let smooth = self.settings.animations && steps::windows_animates();
        let can = can(t.theme);
        let (theme, adjust, look) = (t.theme_now(can), t.look_now(can), ui::Look::now());
        let style = taskbar_theme::Style { theme, accent: look.accent, dark: ui::dark_taskbar(), opacity: adjust.opacity, darkness: t.darkness, blur: t.blurs(can), fade: t.fade, smooth };
        Wanted { layout: t.layout, adjust, smooth, theme: ((theme != Theme::Plain || t.fade) && !ui::high_contrast()).then_some(style) }
    }

    /// Makes it look as the settings say.
    fn update_taskbar(&mut self) {
        if !self.settings.taskbar.on || self.ending {
            self.release_taskbar();
            return;
        }
        let w = self.wanted_taskbar();
        self.align_taskbar(w.layout == Layout::Classic);
        if let Some(b) = &self.bars {
            b.set(w);
        } else if self.mark_taskbar() {
            // Marked on disk first, so that the next start can undo it after a crash.
            self.bars = Bars::start(w, self.out.clone());
        }
    }

    /// The normal taskbar. The setting stays.
    fn release_taskbar(&mut self) {
        if let Some(b) = self.bars.take()
            && b.stop()
        {
            self.settings.taskbar.changed = false;
            self.save_now();
        }
        self.restore_taskbar();
        self.taskbar_supported = true;
        self.align_taskbar(false);
    }

    fn mark_taskbar(&mut self) -> bool {
        if !self.settings.taskbar.changed {
            self.settings.taskbar.changed = true;
            self.settings.taskbar.changed = self.save_now();
        }
        self.settings.taskbar.changed
    }

    /// Undoes what could not be undone before. Tries again later if Explorer still hangs.
    fn restore_taskbar(&mut self) {
        stop_timer(T_TASKBAR);
        if self.bars.is_some() || !self.settings.taskbar.changed {
            return;
        }
        if taskbar::restore(true) {
            self.settings.taskbar.changed = false;
            self.save_now();
        } else {
            timer(T_TASKBAR, 2000);
        }
    }

    /// Moves the buttons to the left, or gives the earlier alignment back. Only when that changes:
    /// what the user chooses in Windows meanwhile stays.
    fn align_taskbar(&mut self, left: bool) {
        let before = self.settings.taskbar.alignment_before;
        if left == self.aligned && (left || before.is_none()) {
            return;
        }
        let current = registry::taskbar_alignment();
        let known = &mut self.settings.taskbar.alignment_before;
        let what = if left { enter_classic(current, known) } else { leave_classic(current, known) };
        let changed = *known != before;
        // On disk first, so that the next start can undo it after a crash.
        let result = if left && changed && !self.save_now() {
            Err(None)
        } else {
            registry::align_taskbar(what).map_err(Some)
        };
        if let Err(e) = result {
            self.settings.taskbar.alignment_before = before;
            if let Some(e) = e {
                self.tray.notify(&format!("The taskbar buttons could not be moved: {e}"));
                self.save_now();
            }
            return;
        }
        self.aligned = left;
        taskbar::note_alignment(self.settings.taskbar.alignment_before);
        if changed && !left {
            self.save_now();
        }
    }

    fn renamed(&mut self, what: Rename, text: &str) {
        match what {
            Rename::Fence(id) => {
                if let Some(f) = self.fence_mut(id) {
                    f.title = text.into();
                    self.redraw(id);
                    self.save_soon();
                }
            }
            Rename::File(path) => {
                if path.file_name().is_some_and(|n| n != text) {
                    let (path, text) = (path.to_string_lossy().into_owned(), text.to_string());
                    self.out.run(move || Done::Renamed { ok: helper::rename(&path, &text) });
                }
            }
        }
    }

    fn title_box(&self, id: u64) -> Option<(Rect, u32, String, Colors)> {
        let (f, win) = (self.fence(id)?, self.win(id)?);
        let (r, dpi) = (self.place_of(win), self.dpi(win));
        Some((Rect { y: r.y + layout::title_top(r.h, dpi, f.at_bottom), h: scale(TITLE_H, dpi), ..r }, dpi, f.title.clone(), Colors { back: f.style.title, text: f.style.text }))
    }

    fn label_box(&self, id: u64, target: &str) -> Option<(Rect, u32, Colors)> {
        let (win, style) = (self.win(id)?, self.fence(id)?.style);
        let (r, dpi) = (self.place_of(win), self.dpi(win));
        let grid = self.grid(id)?;
        let index = (0..grid.count).find(|i| self.target(id, *i).is_some_and(|t| t == target))?;
        let c = grid.cell(index);
        let w = scale(200, dpi).max(c.w);
        let y = r.y + layout::body_top(dpi, self.at_bottom(id)) + scale(grid.icon + 8, dpi) + c.y;
        Some((Rect { x: r.x + c.x + (c.w - w) / 2, y, w, h: scale(24, dpi) }, dpi, Colors { back: style.back, text: style.text }))
    }

    // ---- Items ----

    fn dpi(&self, win: &FenceWin) -> u32 {
        unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(win.hwnd) }.max(96)
    }

    fn grid(&self, id: u64) -> Option<Grid> {
        self.grid_in(id, self.place_of(self.win(id)?))
    }

    /// The grid if the window were at `r`.
    fn grid_in(&self, id: u64, r: Rect) -> Option<Grid> {
        let (f, win) = (self.fence(id)?, self.win(id)?);
        let dpi = self.dpi(win);
        let count = match (&win.portal, &f.kind) {
            (Some(p), _) => p.entries.len(),
            (None, FenceKind::Shortcuts { items }) => items.len(),
            _ => 0,
        };
        Some(Grid { width: r.w, height: (r.h - scale(TITLE_H, dpi)).max(0), count, scroll: win.scroll, dpi, icon: f.icon })
    }

    fn target(&self, id: u64, index: usize) -> Option<String> {
        let (f, win) = (self.fence(id)?, self.win(id)?);
        match (&win.portal, &f.kind) {
            (Some(p), _) => Some(p.dir.join(&p.entries.get(index)?.name).to_string_lossy().into_owned()),
            (None, FenceKind::Shortcuts { items }) => items.get(index).map(|i| i.target.clone()),
            _ => None,
        }
    }

    fn index_at(&self, id: u64, x: i32, y: i32) -> Option<usize> {
        if self.zone_at(id, x, y)? != Zone::Body {
            return None;
        }
        let grid = self.grid(id)?;
        let y = self.in_place(self.win(id)?, y)?;
        grid.hit(x, y - layout::body_top(grid.dpi, self.at_bottom(id)))
    }

    fn item_at(&self, id: u64, x: i32, y: i32) -> Option<String> {
        self.target(id, self.index_at(id, x, y)?)
    }

    fn add_items(&mut self, id: u64, items: Vec<ItemRef>) {
        let Some(f) = self.fence_mut(id) else { return };
        let targets: Vec<String> = items.iter().map(|i| i.target.clone()).collect();
        for i in items {
            f.kind.add_item(i);
        }
        if self.settings.move_items {
            let failed = self.take(&targets);
            if !failed.is_empty() {
                self.tray.notify(&format!("Still on your desktop too:\n{}", shelf::describe(&failed)));
            }
        }
        self.redraw(id);
        self.save_soon();
    }

    // ---- Items that leave the desktop ----

    /// Runs one of the shelf's jobs, which save as they go. None if there is no desktop to move to.
    fn move_files<T>(&mut self, job: impl FnOnce(&Shelf, &mut Settings, &mut dyn FnMut(&Settings) -> bool) -> T) -> Option<T> {
        let shelf = self.shelf.take()?;
        let dir = self.dir.clone();
        let done = job(&shelf, &mut self.settings, &mut |s| store::save(&dir, s).is_ok());
        self.shelf = Some(shelf);
        Some(done)
    }

    fn take(&mut self, targets: &[String]) -> Failed {
        let failed = self.move_files(|h, s, save| h.take(s, targets, save)).unwrap_or_default();
        if let Some(shared) = &self.shared_desktop {
            for t in targets.iter().filter(|t| hiding::can_hide(t, shared)) {
                hiding::set_hidden(&mut self.settings, t, true);
            }
        }
        self.update_veil();
        self.save_soon();
        self.check_missing(None);
        self.redraw_all();
        failed
    }

    /// Hides the icons that have to be hidden now, and shows the others.
    fn update_veil(&mut self) {
        let wanted = hiding::wanted(&self.settings);
        let paths = |v: &[hiding::Veiled]| v.iter().map(|v| v.path.clone()).collect::<Vec<_>>();
        if paths(&wanted) == paths(&self.veiled) {
            return;
        }
        if self.veil.is_none() {
            self.veil = Veil::start(self.out.clone());
        }
        if let Some(v) = &self.veil {
            v.hide(wanted.clone());
            self.veiled = wanted;
        }
    }

    /// At exit.
    fn unveil(&mut self) {
        let Some(v) = self.veil.take() else { return };
        for t in v.end() {
            hiding::set_spot(&mut self.settings, &t, None);
        }
        self.veiled.clear();
        self.save_now();
    }

    /// At the start, before the fences show.
    fn take_again(&mut self) {
        let (n, failed) = self.move_files(|h, s, save| h.start(s, save)).unwrap_or_else(|| (0, shelf::no_desktop(&shelf::stored(&self.settings))));
        let mut text = Vec::new();
        if n > 0 {
            text.push(format!("Items that belong to no fence are back on your desktop: {n}."));
        }
        if !failed.is_empty() {
            text.push(format!("Could not be moved:\n{}", shelf::describe(&failed)));
        }
        if !text.is_empty() {
            self.tray.notify(&text.join("\n"));
        }
    }

    /// At exit: the fences keep their items, but the files go back to the desktop.
    fn put_back(&mut self) -> Failed {
        self.move_files(|h, s, save| h.clear(s, save)).unwrap_or_else(|| shelf::no_desktop(&shelf::stored(&self.settings)))
    }

    /// Turns the items of one fence, or of all, back into plain links to the desktop.
    fn let_go(&mut self, id: Option<u64>) -> Failed {
        // One that another fence shows too stays where it is.
        let others: HashSet<String> = self.settings.fences.iter().filter(|f| id.is_some_and(|id| id != f.id)).flat_map(|f| f.kind.items()).map(|i| i.target.clone()).collect();
        self.let_go_of(|t| !others.contains(t))
    }

    fn let_go_of(&mut self, which: impl Fn(&str) -> bool) -> Failed {
        let stored: Vec<String> = shelf::stored(&self.settings).into_iter().filter(|t| which(t)).collect();
        if stored.is_empty() {
            return Failed::new();
        }
        let failed = self.move_files(|h, s, save| h.release(s, &stored, save)).unwrap_or_else(|| shelf::no_desktop(&stored));
        self.check_missing(None);
        self.redraw_all();
        failed
    }

    fn remove_item(&mut self, id: u64, target: &str) -> Failed {
        let shared = self.settings.fences.iter().any(|f| f.id != id && f.kind.items().iter().any(|i| i.target == target));
        let Some(f) = self.fence(id) else { return Failed::new() };
        let Some(index) = f.kind.items().iter().position(|i| i.target == target) else { return Failed::new() };
        // First back to the desktop. If that fails, the item stays, or nothing would lead to it.
        let failed = if shared { Failed::new() } else { self.let_go_of(|t| t == target) };
        if failed.is_empty() {
            if let Some(f) = self.fence_mut(id) {
                f.kind.remove_at(index);
            }
            self.update_veil();
            self.clamp_scroll(id);
            self.redraw(id);
            self.save_soon();
        }
        failed
    }

    /// All shortcut items, or just one.
    fn check_missing(&self, only: Option<String>) {
        let targets: Vec<String> = match only {
            Some(t) => vec![t],
            None => self.settings.items().map(|i| i.target.clone()).collect(),
        };
        self.check_items(targets);
    }

    fn check_items(&self, targets: Vec<String>) {
        if !targets.is_empty() {
            self.out.run(|| Done::Checked { targets: targets.into_iter().map(|t| { let c = worker::check(&t); (t, c) }).collect() });
        }
    }

    /// The mouse has come to a fence: its files may have changed since. One look at a time, because
    /// a server that is switched off can take minutes.
    fn look_again(&mut self, id: u64) {
        let targets: Vec<String> = self.fence(id).map_or(&[][..], |f| f.kind.items()).iter().map(|i| i.target.clone()).collect();
        if !targets.is_empty() && !std::mem::replace(&mut self.checking, true) {
            self.check_items(targets);
        }
    }

    /// Its icon is loaded again when it shows next.
    fn outdate(&mut self, target: &str) {
        self.icons.iter_mut().filter(|(k, _)| k.0 == target).for_each(|(_, i)| i.old = true);
        let waiting: Vec<_> = self.asked.iter().filter(|k| k.0 == target).cloned().collect();
        self.ask_again.extend(waiting);
    }

    /// Draws the fence where it is.
    pub fn paint(&mut self, id: u64) {
        let Some(w) = self.win(id) else { return };
        if let Some(open) = w.moving.as_ref().map(|m| m.open) {
            let new = self.picture(id, open, false);
            if let (Some(new), Some(m)) = (new, self.win_mut(id).and_then(|w| w.moving.as_mut())) {
                m.picture = new;
                self.put_part(id);
            }
            return;
        }
        let r = rect_of(w.hwnd);
        self.paint_at(id, r);
    }

    /// Moves the fence to `r` and draws it, in one step, so nothing flashes in the wrong place.
    fn paint_at(&mut self, id: u64, r: Rect) {
        let Some(mut picture) = self.picture(id, r, self.rolled(id)) else { return };
        let now = self.now();
        let Some(to) = self.win(id).map(|w| self.wanted_strength(w)) else { return };
        if let Some(w) = self.win_mut(id) {
            if w.strength.goal() != to {
                w.strength = Motion::still(to);
            }
            w.shown = w.strength.at(now);
            picture.put(w.hwnd, r, true, w.shown as u8);
        }
    }

    /// The fence as it looks at `r`.
    fn picture(&mut self, id: u64, r: Rect, rolled_up: bool) -> Option<Picture> {
        self.clamp_scroll_in(id, r);
        let grid = self.grid_in(id, r)?;
        let px = scale(grid.icon, grid.dpi);
        self.clock += 1;
        let clock = self.clock;
        let visible = if rolled_up { 0..0 } else { grid.visible() };
        let keys: Vec<(String, i32)> = visible.clone().filter_map(|i| Some((self.target(id, i)?, px))).collect();
        let mut wanted = Vec::new();
        for k in &keys {
            let found = self.icons.get_mut(k);
            let old = found.as_ref().is_some_and(|i| i.old);
            if let Some(icon) = found {
                icon.used = clock;
                if old && self.asked.insert(k.clone()) {
                    wanted.push(k.0.clone());
                }
            } else if !(self.zooming && self.stand_in(&k.0).is_some()) && self.asked.insert(k.clone()) {
                wanted.push(k.0.clone());
            }
        }
        if !wanted.is_empty() {
            let _ = self.icon_jobs.send(IconJob { targets: wanted, px });
        }
        let (f, win) = (self.fence(id)?, self.win(id)?);
        let label = |i: usize| match (&win.portal, &f.kind) {
            (Some(p), _) => display_name(&p.entries[i].name),
            (None, FenceKind::Shortcuts { items }) => items[i].label.as_str(),
            _ => "",
        };
        let items = visible.clone().zip(&keys).map(|(i, k)| ItemView {
            label: label(i),
            icon: self.icons.get(k).map_or_else(|| self.stand_in(&k.0), |i| i.bitmap.as_ref()),
            missing: win.portal.is_none() && self.missing.contains(&k.0),
        });
        let mut title = f.title.clone();
        let (mut back, mut text) = (false, None);
        if let Some(p) = &win.portal {
            back = !p.nav.at_root();
            if back {
                title = p.nav.current().file_name().unwrap_or_default().to_string_lossy().into_owned();
            }
            if p.slow {
                title += " \u{2013} Loading...";
            }
            if p.unavailable {
                text = Some("Folder unavailable");
            } else if p.entries.is_empty() && !p.waiting {
                text = Some("This folder is empty");
            }
        } else if grid.count == 0 {
            text = Some("Drop programs, files or folders here");
        }
        let view = FenceView {
            title: &title,
            back,
            rolled_up,
            arrow: !self.settings.auto_collapse,
            items: items.collect(),
            first: visible.start,
            grid,
            hover: win.hover,
            marker: win.marker,
            message: text,
            style: f.style,
            at_bottom: f.at_bottom,
            title_top: layout::title_top(r.h, grid.dpi, f.at_bottom),
            body_top: layout::body_top(grid.dpi, f.at_bottom),
        };
        paint::draw_fence(r.w, r.h, &view)
    }

    /// The same icon in another size, until the right one is loaded.
    fn stand_in(&self, target: &str) -> Option<&Bitmap> {
        self.icons.iter().filter(|(k, _)| k.0 == target).filter_map(|(k, i)| Some((k.1, i.bitmap.as_ref()?))).max_by_key(|(px, _)| *px).map(|(_, b)| b)
    }

    /// Lets go of the icons unused for longest, but never of one that is on screen.
    fn trim_icons(&mut self) {
        if self.icons.len() <= MAX_ICONS {
            return;
        }
        let shown: HashSet<String> = self.fences.iter().filter_map(|f| {
            let grid = self.grid(f.id)?;
            Some(grid.visible().filter_map(|i| self.target(f.id, i)).collect::<Vec<_>>())
        }).flatten().collect();
        let mut old: Vec<_> = self.icons.iter().filter(|(k, _)| !shown.contains(&k.0)).map(|(k, i)| (i.used, k.clone())).collect();
        old.sort();
        for (_, k) in old.into_iter().take(self.icons.len() - MAX_ICONS) {
            self.icons.remove(&k);
        }
    }

    fn on_done(&mut self, d: Done) {
        match d {
            Done::Icon { target, px, bitmap } => {
                let key = (target, px);
                self.asked.remove(&key);
                // Sizes no fence shows any more only cost memory.
                let sizes: Vec<i32> = self.fences.iter().filter_map(|w| Some(scale(self.fence(w.id)?.icon, self.dpi(w)))).collect();
                self.icons.retain(|k, _| k.0 != key.0 || sizes.contains(&k.1));
                let old = self.ask_again.remove(&key);
                self.icons.insert(key, Icon { bitmap, used: self.clock, old });
                self.trim_icons();
                self.redraw_all();
            }
            Done::Checked { targets } => {
                self.checking = false;
                let mut changed = false;
                for (t, c) in targets {
                    if c.missing {
                        changed |= self.missing.insert(t);
                        continue;
                    }
                    // A file that is back needs its real icon again.
                    let back = self.missing.remove(&t);
                    let written = c.stamp != 0 && self.stamps.insert(t.clone(), c.stamp).is_some_and(|s| s != c.stamp);
                    if back || written {
                        self.outdate(&t);
                        changed = true;
                    }
                }
                if changed {
                    self.redraw_all();
                }
            }
            Done::Listed { fence, generation, result } => self.listed(fence, generation, result),
            Done::Opened { target, ok } => {
                if !ok || self.missing.contains(&target) {
                    self.check_missing(Some(target));
                }
            }
            Done::Renamed { ok } => {
                if !ok {
                    self.tray.notify("The file could not be renamed.");
                }
            }
            Done::Typed { fence, what, text } => {
                if let Some(text) = text {
                    self.renamed(what, &text);
                }
                self.release(fence);
            }
            // One that comes after `unveil` is out of date.
            Done::Spot { target, spot } if self.veil.is_some() => {
                hiding::set_spot(&mut self.settings, &target, spot);
                self.save_soon();
            }
            Done::Spot { .. } | Done::Taskbar { .. } | Done::ToTidy { .. } | Done::Tidied { .. } | Done::Picked(_) | Done::Colored { .. } | Done::MenuClosed { .. } | Done::ItemMenu { .. } => {}
        }
    }

    fn redraw_all(&self) {
        self.fences.iter().for_each(|f| self.redraw(f.id));
    }

    // ---- Mouse ----

    /// From a height in the window to one in the fence as it will be. None if that has no such
    /// place: the part of a closing fence that is about to go.
    fn in_place(&self, win: &FenceWin, y: i32) -> Option<i32> {
        if win.moving.is_none() {
            return Some(y);
        }
        let end = self.place_of(win).h;
        let y = if self.at_bottom(win.id) { y + end - rect_of(win.hwnd).h } else { y };
        (0..end).contains(&y).then_some(y)
    }

    pub fn zone_at(&self, id: u64, x: i32, y: i32) -> Option<Zone> {
        let win = self.win(id)?;
        let (r, y) = (self.place_of(win), self.in_place(win, y)?);
        let back = win.portal.as_ref().is_some_and(|p| !p.nav.at_root());
        Some(layout::zone(x, y, r.w, r.h, self.dpi(win), back, self.rolled(id), !self.settings.auto_collapse, self.at_bottom(id)))
    }

    pub fn mouse_down(&mut self, id: u64, (x, y): (i32, i32)) {
        let Some(zone) = self.zone_at(id, x, y) else { return };
        self.bring_forward(id);
        let index = self.index_at(id, x, y);
        let is_portal = self.is_portal(id);
        let start = message_cursor();
        if matches!(zone, Zone::Edge(_) | Zone::Title) {
            self.settle(id);
        }
        let Some(win) = self.win_mut(id) else { return };
        let from = rect_of(win.hwnd);
        win.drag = match zone {
            Zone::Edge(edges) => Some(Drag::Size { start, from, edges }),
            Zone::Title => Some(Drag::Move { start, from }),
            Zone::Body if !is_portal => index.map(|index| Drag::Item { start, index, moving: false }),
            _ => None,
        };
        match zone {
            Zone::Arrow => self.toggle_roll(id),
            Zone::Back => self.go_back(id),
            _ => {}
        }
    }

    pub fn mouse_move(&mut self, id: u64, (x, y): (i32, i32)) {
        if let Some(w) = self.win_mut(id).filter(|w| !w.pointer) {
            w.pointer = true;
            fw::track_leave(w.hwnd);
            self.update_presence();
            self.look_again(id);
        }
        let hover = self.index_at(id, x, y);
        let Some(grid) = self.grid(id) else { return };
        let body = layout::body_top(grid.dpi, self.at_bottom(id));
        let now = message_cursor();
        let Some(win) = self.win_mut(id) else { return };
        let delta = |start: (i32, i32)| (now.0 - start.0, now.1 - start.1);
        let (hwnd, drag) = (win.hwnd, win.drag);
        let to = match drag {
            Some(Drag::Move { start, from }) => {
                let (dx, dy) = delta(start);
                Rect { x: from.x + dx, y: from.y + dy, ..from }
            }
            Some(Drag::Size { start, from, edges }) => {
                let (dx, dy) = delta(start);
                let r = layout::resize(from, edges, dx, dy, grid.dpi);
                // Rolled up, the height is not the user's choice.
                if edges.top || edges.bottom { r } else { Rect { h: from.h, ..r } }
            }
            Some(Drag::Item { start, index, moving }) => {
                if moving || fw::is_drag(start, now, grid.dpi) {
                    let inside = x >= 0 && x < grid.width && y >= 0 && y < grid.height + scale(TITLE_H, grid.dpi);
                    let marker = inside.then(|| grid.insert_index(x, y - body));
                    win.drag = Some(Drag::Item { start, index, moving: true });
                    if win.marker != marker {
                        win.marker = marker;
                        self.redraw(id);
                    }
                }
                return;
            }
            None => {
                self.set_hover(id, hover);
                return;
            }
        };
        if matches!(drag, Some(Drag::Size { .. })) {
            self.paint_at(id, to);
            return;
        }
        unsafe {
            let _ = SetWindowPos(hwnd, None, to.x, to.y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
        }
    }

    pub fn mouse_up(&mut self, id: u64, at: (i32, i32)) {
        self.mouse_move(id, at);
        self.finish_drag(id);
    }

    fn finish_drag(&mut self, id: u64) {
        let Some(win) = self.win_mut(id) else { return };
        let to = win.marker.take();
        match win.drag.take() {
            Some(Drag::Item { index, moving: true, .. }) => {
                if let (Some(to), Some(f)) = (to, self.fence_mut(id))
                    && f.kind.move_item(index, to)
                {
                    self.save_soon();
                }
                self.redraw(id);
            }
            Some(Drag::Move { from, .. }) => self.moved(id, from, None),
            Some(Drag::Size { from, edges, .. }) => self.moved(id, from, Some(edges)),
            _ => {}
        }
        // The mouse may have been let go elsewhere, and it was captured until now.
        self.find_pointer(id);
    }

    /// Another window took the mouse: keep what was done so far.
    pub fn drag_lost(&mut self, id: u64) {
        if let Some(win) = self.win_mut(id) {
            if matches!(win.drag, Some(Drag::Item { .. })) {
                win.drag = None;
            }
            self.finish_drag(id);
            self.redraw(id);
        }
    }

    fn moved(&mut self, id: u64, from: Rect, edges: Option<Edges>) {
        let Some(win) = self.win(id) else { return };
        let r = rect_of(win.hwnd);
        if r == from {
            // It may have been due to open while the button was down.
            self.place(id);
            return;
        }
        let new = layout::capture(r, &self.monitors);
        let bottom = layout::reaches_bottom(r, &self.monitors);
        let Some(f) = self.fence_mut(id) else { return };
        // Resizing is not a request to attach it, or to let it go.
        if edges.is_none() {
            f.at_bottom = bottom;
        }
        let old = &f.placement;
        let (w, h) = layout::stored_size(edges, (old.w, old.h), (new.w, new.h));
        f.placement = Placement { w, h, ..new };
        self.place(id);
        self.save_soon();
    }

    pub fn double_click(&mut self, id: u64, (x, y): (i32, i32)) {
        match self.zone_at(id, x, y) {
            Some(Zone::Title) => self.toggle_roll(id),
            // Quick clicks on these are just more clicks.
            Some(Zone::Arrow) => self.toggle_roll(id),
            Some(Zone::Back) => self.go_back(id),
            Some(Zone::Body) => {
                let Some(index) = self.index_at(id, x, y) else { return };
                let Some(target) = self.target(id, index) else { return };
                if let Some(p) = self.win_mut(id).and_then(|w| w.portal.as_mut())
                    && p.entries[index].is_dir
                {
                    // A click on the old contents while the next folder loads would mix them up.
                    if p.dir == p.nav.current() {
                        let name = p.entries[index].name.clone();
                        p.nav.enter(&name);
                        self.open_folder(id);
                    }
                    return;
                }
                self.out.run(move || {
                    let ok = helper::open_item(&target);
                    Done::Opened { target, ok }
                });
            }
            _ => {}
        }
    }

    pub fn set_hover(&mut self, id: u64, hover: Option<usize>) {
        let Some(win) = self.win_mut(id) else { return };
        if win.hover != hover {
            if win.hover.is_none() {
                fw::track_leave(win.hwnd);
            }
            win.hover = hover;
            self.redraw(id);
        }
    }

    pub fn wheel(&mut self, id: u64, delta: i32) {
        if self.rolled(id) {
            return;
        }
        let Some(grid) = self.grid(id) else { return };
        let (now, smooth) = (self.now(), self.moves());
        let Some(win) = self.win_mut(id) else { return };
        let (to, glides) = grid.turned(win.glide.goal(), delta);
        if to == win.glide.goal() {
            return;
        }
        win.hover = None;
        if glides && smooth {
            win.glide.go(to, SCROLL_MS, now);
            self.start_steps();
        } else {
            win.scroll_to(to);
            self.redraw(id);
        }
    }

    /// Ctrl + wheel: larger or smaller icons in this fence.
    pub fn zoom(&mut self, id: u64, delta: i32) {
        if self.rolled(id) {
            return;
        }
        let Some(grid) = self.grid(id) else { return };
        let Some(win) = self.win_mut(id).filter(|w| w.drag.is_none()) else { return };
        let (icon, turned) = layout::zoom(grid.icon, win.turned, delta);
        win.turned = turned;
        if icon == grid.icon {
            return;
        }
        win.scroll_to(grid.resized(icon).scroll);
        win.hover = None;
        if let Some(f) = self.fence_mut(id) {
            f.icon = icon;
        }
        self.zooming = true;
        timer(T_ZOOM, 200);
        self.redraw(id);
        self.save_soon();
    }

    fn clamp_scroll(&mut self, id: u64) {
        if let Some(r) = self.win(id).map(|w| self.place_of(w)) {
            self.clamp_scroll_in(id, r);
        }
    }

    fn clamp_scroll_in(&mut self, id: u64, r: Rect) {
        if self.rolled(id) {
            return;
        }
        let Some(max) = self.grid_in(id, r).map(|g| g.max_scroll()) else { return };
        if let Some(win) = self.win_mut(id).filter(|w| w.scroll.max(w.glide.goal()) > max) {
            win.scroll_to(win.scroll.min(max));
        }
    }

    // ---- Portals ----

    /// Starts on the portal's current folder. The watcher reports when it is ready, and that
    /// report asks for the listing, so no change can slip in between.
    fn open_folder(&mut self, id: u64) {
        let notify = self.out.notify;
        let Some(p) = self.win_mut(id).and_then(|w| w.portal.as_mut()) else { return };
        p.nav.refresh();
        p.listing = false;
        p.dirty = false;
        p.waiting = true;
        p.watcher = Watcher::start(p.nav.current(), id, notify);
        if p.watcher.is_none() {
            self.folder_changed(id, true);
        }
        timer(T_LOADING, 300);
        self.redraw(id);
    }

    fn go_back(&mut self, id: u64) {
        if self.win_mut(id).and_then(|w| w.portal.as_mut()).and_then(|p| p.nav.back()).is_some() {
            self.open_folder(id);
        }
    }

    fn folder_changed(&mut self, id: u64, watch_ended: bool) {
        let out = self.out.clone();
        let Some(p) = self.win_mut(id).and_then(|w| w.portal.as_mut()) else { return };
        if watch_ended {
            p.watcher = None;
            timer(T_RETRY, 30_000);
        }
        if p.listing {
            p.dirty = true;
            return;
        }
        p.listing = true;
        let (generation, dir) = (p.nav.refresh(), p.nav.current().to_path_buf());
        out.run(move || Done::Listed { fence: id, generation, result: worker::list_dir(&dir) });
    }

    fn listed(&mut self, id: u64, generation: u64, result: std::io::Result<Vec<crate::portal::Entry>>) {
        let Some(win) = self.win_mut(id) else { return };
        let Some(p) = win.portal.as_mut() else { return };
        if !p.nav.accepts(generation) {
            return;
        }
        let other = p.dir != p.nav.current();
        // Often a file was only written, and nothing looks different.
        let same = !other && !p.waiting && !p.unavailable && result.as_ref().is_ok_and(|now| *now == p.entries);
        let new_icons: Vec<String> = match &result {
            Ok(now) if !other => rewritten(&p.entries, now).iter().map(|n| p.dir.join(n).to_string_lossy().into_owned()).collect(),
            _ => Vec::new(),
        };
        if other {
            p.dir = p.nav.current().to_path_buf();
        }
        p.listing = false;
        p.waiting = false;
        p.slow = false;
        p.unavailable = result.is_err();
        p.entries = result.unwrap_or_default();
        if !same {
            win.hover = None;
        }
        if p.unavailable {
            timer(T_RETRY, 30_000);
        }
        let dirty = std::mem::take(&mut p.dirty);
        if other {
            win.scroll_to(0);
        }
        if dirty {
            self.folder_changed(id, false);
        }
        if same {
            return;
        }
        new_icons.iter().for_each(|t| self.outdate(t));
        self.clamp_scroll(id);
        self.redraw(id);
    }

    fn show_loading(&mut self) {
        for p in self.fences.iter_mut().filter_map(|f| f.portal.as_mut()) {
            p.slow = p.waiting;
        }
        self.redraw_all();
    }

    fn retry_portals(&mut self) {
        let lost = |f: &FenceWin| f.portal.as_ref().is_some_and(|p| p.watcher.is_none() || p.unavailable);
        let ids: Vec<u64> = self.fences.iter().filter(|f| lost(f)).map(|f| f.id).collect();
        if ids.is_empty() {
            stop_timer(T_RETRY);
        }
        for id in ids {
            // One still waiting for an answer is not asked again.
            if self.win(id).and_then(|w| w.portal.as_ref()).is_some_and(|p| !p.listing) {
                self.open_folder(id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_is_asked_for_by_choosing_it_or_switching_its_page_on() {
        let mut s = Settings::default();
        assert!(asks_for_dark(Change::TaskbarTheme(Theme::Dark), &s) && asks_for_dark(Change::StartTheme(Theme::Dark), &s));
        assert!(!asks_for_dark(Change::TaskbarTheme(Theme::Liquid), &s) && !asks_for_dark(Change::Taskbar(true), &s));
        s.taskbar.theme = Theme::Dark;
        assert!(asks_for_dark(Change::Taskbar(true), &s));
        // The other page has another theme.
        assert!(!asks_for_dark(Change::Taskbar(false), &s) && !asks_for_dark(Change::StartMenu(true), &s));
        s.start_menu.theme = Theme::Dark;
        assert!(asks_for_dark(Change::StartMenu(true), &s) && !asks_for_dark(Change::TaskbarOpacity(50), &s));
    }
}
