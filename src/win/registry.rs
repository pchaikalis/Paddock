//! The real registry, and restarting Explorer.

use super::{desktop, wide};
use crate::classic_menu::ClsidStore;
use crate::desktop_menu;
use crate::folders::{Numbers, ViewStore, is_ordinary};
use crate::taskbar::Alignment;
use std::collections::{HashMap, HashSet};
use std::io;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::RestartManager::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Owned, PCWSTR, PWSTR, w};

const CLSIDS: &str = r"Software\Classes\CLSID";
const DESKTOP_MENU: &str = r"Software\Classes\DesktopBackground\Shell";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Where Task Manager and Windows' settings note which of those are switched off.
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const RUN_NAME: &str = "Paddock";
const ADVANCED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const ALIGNMENT: &str = "TaskbarAl";
const COMPACT: &str = "UseCompactMode";
const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const LIGHT_TASKBAR: &str = "SystemUsesLightTheme";
const BAGS: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\Bags";
/// Which folder has which number in `Bags`.
const PLACES: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\BagMRU";
const FOLDER_TYPES: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\FolderTypes";
const VIEW: [&str; 3] = ["LogicalViewMode", "Mode", "IconSize"];

/// Class entries below a key of the current user.
pub struct HkcuClsids {
    root: String,
}

impl Default for HkcuClsids {
    fn default() -> Self {
        HkcuClsids { root: CLSIDS.into() }
    }
}

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn check(e: WIN32_ERROR) -> io::Result<()> {
    if e == ERROR_SUCCESS { Ok(()) } else { Err(io::Error::from_raw_os_error(e.0 as i32)) }
}

fn open(path: &str, access: REG_SAM_FLAGS) -> io::Result<Key> {
    let mut h = HKEY::default();
    check(unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(path), None, access, &mut h) })?;
    Ok(Key(h))
}

fn create(path: &str) -> io::Result<Key> {
    let mut h = HKEY::default();
    check(unsafe {
        RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(path), None, None, REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut h, None)
    })?;
    Ok(Key(h))
}

fn set_text(key: &Key, name: Option<&str>, value: &str) -> io::Result<()> {
    let bytes: Vec<u8> = wide(value).iter().flat_map(|c| c.to_le_bytes()).collect();
    let name = name.map(HSTRING::from);
    let name = name.as_ref().map_or(PCWSTR::null(), |n| PCWSTR(n.as_ptr()));
    check(unsafe { RegSetValueExW(key.0, name, None, REG_SZ, Some(&bytes)) })
}

/// Deletes a key that has no subkeys. Not there is fine.
fn delete(path: &str) -> io::Result<()> {
    match unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(path)) } {
        ERROR_FILE_NOT_FOUND => Ok(()),
        e => check(e),
    }
}

/// No subkeys and no values.
fn is_empty(path: &str) -> bool {
    let Ok(key) = open(path, KEY_READ) else { return false };
    let (mut subkeys, mut values) = (1, 1);
    let ok = unsafe {
        RegQueryInfoKeyW(key.0, None, None, None, Some(&mut subkeys), None, None, Some(&mut values), None, None, None, None)
    };
    ok == ERROR_SUCCESS && subkeys == 0 && values == 0
}

impl ClsidStore for HkcuClsids {
    fn exists(&self, clsid: &str) -> bool {
        open(&format!(r"{}\{clsid}\InprocServer32", self.root), KEY_READ).is_ok()
    }

    fn add(&mut self, clsid: &str) -> io::Result<()> {
        set_text(&create(&format!(r"{}\{clsid}\InprocServer32", self.root))?, None, "")
    }

    fn remove(&mut self, clsid: &str) -> io::Result<()> {
        let class = format!(r"{}\{clsid}", self.root);
        delete(&format!(r"{class}\InprocServer32"))?;
        if is_empty(&class) { delete(&class) } else { Ok(()) }
    }
}

pub fn autostart() -> bool {
    runs_at_start(RUN, APPROVED)
}

pub fn set_autostart(on: bool) -> io::Result<()> {
    set_run_at_start(RUN, APPROVED, on)
}

fn runs_at_start(run: &str, approved: &str) -> bool {
    starts_this(run) && !switched_off(approved)
}

/// An odd first number means off.
fn switched_off(approved: &str) -> bool {
    let (mut b, mut size) = ([0u8; 64], 64u32);
    let (path, name) = (HSTRING::from(approved), HSTRING::from(RUN_NAME));
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, &path, &name, RRF_RT_REG_BINARY, None, Some(b.as_mut_ptr() as *mut _), Some(&mut size)) };
    read.is_ok() && b[0] % 2 == 1
}

/// True only for this very program: an entry left by a copy that was moved away does nothing.
fn starts_this(run: &str) -> bool {
    run_command().is_ok_and(|wanted| text_of(run, Some(RUN_NAME)).is_some_and(|t| t.eq_ignore_ascii_case(&wanted)))
}

fn text_of(path: &str, name: Option<&str>) -> Option<String> {
    let key = open(path, KEY_READ).ok()?;
    let name = name.map(HSTRING::from);
    let name = name.as_ref().map_or(PCWSTR::null(), |n| PCWSTR(n.as_ptr()));
    let mut b = [0u16; 1024];
    let mut size = size_of_val(&b) as u32;
    let read = unsafe { RegQueryValueExW(key.0, name, None, None, Some(b.as_mut_ptr() as *mut u8), Some(&mut size)) };
    (read == ERROR_SUCCESS).then(|| super::from_wide(&b))
}

/// Removes what starts this very program. Entries of another copy stay.
pub fn forget_program() -> io::Result<()> {
    let exe = std::env::current_exe()?.display().to_string();
    let menu = forget_menu(DESKTOP_MENU, &exe);
    if starts_this(RUN) { set_autostart(false)? }
    menu
}

fn forget_menu(root: &str, exe: &str) -> io::Result<()> {
    let ours = |e: &desktop_menu::Entry| text_of(&format!(r"{root}\{}\command", e.key), None).is_some_and(|c| c.eq_ignore_ascii_case(&e.command));
    if desktop_menu::entries(exe).iter().any(ours) { remove_menu(root) } else { Ok(()) }
}

fn run_command() -> io::Result<String> {
    Ok(format!("\"{}\"", std::env::current_exe()?.display()))
}

fn set_run_at_start(run: &str, approved: &str, on: bool) -> io::Result<()> {
    // Or it would stay off, whatever our own switch says.
    delete_value(approved, RUN_NAME)?;
    if on {
        return set_text(&create(run)?, Some(RUN_NAME), &run_command()?);
    }
    delete_value(run, RUN_NAME)
}

/// Not there is fine.
fn delete_value(path: &str, name: &str) -> io::Result<()> {
    let key = match open(path, KEY_WRITE) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        k => k?,
    };
    match unsafe { RegDeleteValueW(key.0, &HSTRING::from(name)) } {
        ERROR_FILE_NOT_FOUND => Ok(()),
        e => check(e),
    }
}

/// Where Windows puts the taskbar buttons: 0 is left, 1 is centered. Often not there.
pub fn taskbar_alignment() -> Option<u32> {
    number(ADVANCED, ALIGNMENT)
}

/// "Compact view" in Explorer's View menu: 1 is on. Often not there.
pub fn compact_rows() -> Option<u32> {
    number(ADVANCED, COMPACT)
}

/// Open folder windows follow at once: Explorer watches this key.
pub fn set_compact_rows(to: Option<u32>) -> io::Result<()> {
    set_number(ADVANCED, COMPACT, to)
}

/// The taskbar follows at once.
pub fn align_taskbar(what: Alignment) -> io::Result<()> {
    match what {
        Alignment::Leave => return Ok(()),
        Alignment::Write(v) => set_number(ADVANCED, ALIGNMENT, Some(v))?,
        Alignment::Remove => set_number(ADVANCED, ALIGNMENT, None)?,
    }
    unsafe {
        if let Ok(h) = FindWindowW(w!("Shell_TrayWnd"), None) {
            SendMessageTimeoutW(h, WM_SETTINGCHANGE, WPARAM(0), LPARAM(w!("TraySettings").as_ptr() as isize), SMTO_ABORTIFHUNG, 1000, None);
        }
    }
    Ok(())
}

/// Windows' mode, for taskbar, Start and notifications: 0 is dark. Programs have another one.
pub fn light_taskbar() -> Option<u32> {
    number(PERSONALIZE, LIGHT_TASKBAR)
}

/// Returns when all windows know: for a program that is about to end.
pub fn set_light_taskbar(to: Option<u32>) -> io::Result<()> {
    set_number(PERSONALIZE, LIGHT_TASKBAR, to)?;
    tell_mode();
    Ok(())
}

/// How many threads are telling the windows about a new mode.
static TELLING: AtomicU32 = AtomicU32::new(0);

/// As `set_light_taskbar`, but a thread of its own tells the windows: that takes up to half a second.
pub fn switch_light_taskbar(to: Option<u32>) -> io::Result<()> {
    set_number(PERSONALIZE, LIGHT_TASKBAR, to)?;
    TELLING.fetch_add(1, Ordering::Relaxed);
    let tell = || {
        tell_mode();
        TELLING.fetch_sub(1, Ordering::Relaxed);
    };
    // Without a thread it takes a moment here. A panic now would come before the crash record.
    if std::thread::Builder::new().spawn(tell).is_err() {
        tell();
    }
    Ok(())
}

/// Before the program ends, and that thread with it. It is not waited for, because it may itself
/// wait for a window of the caller. Telling twice does no harm.
pub fn finish_telling() {
    if TELLING.load(Ordering::Relaxed) > 0 {
        tell_mode();
    }
}

fn tell_mode() {
    unsafe {
        SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(w!("ImmersiveColorSet").as_ptr() as isize), SMTO_ABORTIFHUNG, 200, None);
    }
}

fn number(path: &str, name: &str) -> Option<u32> {
    let (mut v, mut size) = (0u32, 4u32);
    let (path, name) = (HSTRING::from(path), HSTRING::from(name));
    unsafe { RegGetValueW(HKEY_CURRENT_USER, &path, &name, RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as *mut _), Some(&mut size)) }.is_ok().then_some(v)
}

fn set_number(path: &str, name: &str, to: Option<u32>) -> io::Result<()> {
    match to {
        Some(v) => check(unsafe { RegSetValueExW(create(path)?.0, &HSTRING::from(name), None, REG_DWORD, Some(&v.to_le_bytes())) }),
        None => delete_value(path, name),
    }
}

fn subkeys(key: &Key) -> Vec<String> {
    let mut all = Vec::new();
    loop {
        let (mut b, mut n) = ([0u16; 256], 256);
        if unsafe { RegEnumKeyExW(key.0, all.len() as u32, Some(PWSTR(b.as_mut_ptr())), &mut n, None, None, None, None) } != ERROR_SUCCESS {
            return all;
        }
        all.push(super::from_wide(&b));
    }
}

/// What Windows calls a type of folder.
fn type_name(id: &str) -> Option<String> {
    let (mut b, mut size) = ([0u16; 128], 256u32);
    let path = HSTRING::from(format!(r"{FOLDER_TYPES}\{id}"));
    unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, &path, w!("CanonicalName"), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as *mut _), Some(&mut size)) }
        .is_ok()
        .then(|| super::from_wide(&b))
}

/// The views File Explorer has saved for the current user. A key is `12\Shell\{type of folder}`.
pub struct HkcuViews {
    root: String,
    places: String,
}

impl Default for HkcuViews {
    fn default() -> Self {
        HkcuViews { root: BAGS.into(), places: PLACES.into() }
    }
}

impl HkcuViews {
    /// The numbers of This PC, Network and the like. Windows gives them the type of an ordinary
    /// folder. They are at the top, and nothing but a name: 22 bytes of kind 1F.
    fn own_places(&self) -> HashSet<String> {
        let names = open(&self.places, KEY_READ).map(|k| subkeys(&k)).unwrap_or_default();
        let is_name = |n: &String| {
            let (mut b, mut size) = ([0u8; 22], 22u32);
            let (path, name) = (HSTRING::from(&self.places), HSTRING::from(n));
            unsafe { RegGetValueW(HKEY_CURRENT_USER, &path, &name, RRF_RT_REG_BINARY, None, Some(b.as_mut_ptr() as *mut _), Some(&mut size)) }.is_ok() && size == 22 && b[2] == 0x1F
        };
        names.iter().filter(|n| is_name(n)).filter_map(|n| number(&format!(r"{}\{n}", self.places), "NodeSlot")).map(|slot| slot.to_string()).collect()
    }
}

impl ViewStore for HkcuViews {
    fn all(&self) -> Vec<(String, Numbers)> {
        let mut ordinary = HashMap::new();
        let mut found = Vec::new();
        let below = |path: &str| open(path, KEY_READ).map(|k| subkeys(&k)).unwrap_or_default();
        let own = self.own_places();
        for bag in below(&self.root).into_iter().filter(|b| !own.contains(b)) {
            // File dialogs have theirs under `ComDlg`, the desktop under `Desktop`.
            for id in below(&format!(r"{}\{bag}\Shell", self.root)) {
                let key = format!(r"{bag}\Shell\{id}");
                if !*ordinary.entry(id).or_insert_with_key(|id| type_name(id).is_some_and(|n| is_ordinary(&n))) {
                    continue;
                }
                if let Ok(Some(n)) = self.read(&key) {
                    found.push((key, n));
                }
            }
        }
        found
    }

    fn read(&self, key: &str) -> io::Result<Option<Numbers>> {
        let path = format!(r"{}\{key}", self.root);
        match open(&path, KEY_READ) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            k => k?,
        };
        let get = |name| number(&path, name);
        Ok(match (get(VIEW[0]), get(VIEW[1]), get(VIEW[2])) {
            (Some(logical), Some(mode), Some(icon)) => Some(Numbers { logical, mode, icon }),
            _ => None,
        })
    }

    fn write(&mut self, key: &str, n: Numbers) -> io::Result<()> {
        // Never made here: a folder without a saved view has none.
        let key = open(&format!(r"{}\{key}", self.root), KEY_SET_VALUE)?;
        for (name, v) in VIEW.iter().zip([n.logical, n.mode, n.icon]) {
            check(unsafe { RegSetValueExW(key.0, &HSTRING::from(*name), None, REG_DWORD, Some(&v.to_le_bytes())) })?;
        }
        Ok(())
    }
}

/// Adds or removes the two entries in the desktop's right-click menu. Adding again points them at
/// this very program, so they keep working after it was moved.
pub fn set_desktop_menu(on: bool) -> io::Result<()> {
    if on {
        write_menu(DESKTOP_MENU, &std::env::current_exe()?.display().to_string())
    } else {
        remove_menu(DESKTOP_MENU)
    }
}

fn write_menu(root: &str, exe: &str) -> io::Result<()> {
    for e in desktop_menu::entries(exe) {
        let path = format!(r"{root}\{}", e.key);
        // The command first: an entry without one would do nothing when clicked.
        set_text(&create(&format!(r"{path}\command"))?, None, &e.command)?;
        set_text(&create(&path)?, None, e.text)?;
    }
    Ok(())
}

fn remove_menu(root: &str) -> io::Result<()> {
    for e in desktop_menu::entries("") {
        delete(&format!(r"{root}\{}\command", e.key))?;
        delete(&format!(r"{root}\{}", e.key))?;
    }
    Ok(())
}

#[derive(Debug, PartialEq)]
enum Next {
    Start,
    /// Its windows are gone but the process is not: it would freeze every new taskbar.
    End,
    /// It did not close at all, so nothing is broken.
    Leave,
}

fn after_shutdown(running: bool, has_desktop: bool) -> Next {
    match (running, has_desktop) {
        (false, _) => Next::Start,
        (true, false) => Next::End,
        (true, true) => Next::Leave,
    }
}

/// Waits for a process to go, then ends it. True if it had to be ended.
fn end_leftover(process: HANDLE, wait_ms: u32) -> io::Result<bool> {
    unsafe {
        if WaitForSingleObject(process, wait_ms) == WAIT_OBJECT_0 {
            return Ok(false);
        }
        TerminateProcess(process, 1)?;
        if WaitForSingleObject(process, 5000) != WAIT_OBJECT_0 {
            return Err(io::Error::other("the old Explorer did not end"));
        }
    }
    Ok(true)
}

fn owner(h: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    pid
}

/// True while Explorer shows the progress of copying, moving or deleting files.
fn is_busy(pid: u32) -> bool {
    let mut last = None;
    while let Ok(h) = unsafe { FindWindowExW(None, last, w!("OperationStatusWindow"), None) } {
        // Explorer keeps a hidden one around when nothing is going on.
        if owner(h) == pid && unsafe { IsWindowVisible(h) }.as_bool() {
            return true;
        }
        last = Some(h);
    }
    false
}

fn taskbar_answers() -> bool {
    unsafe {
        FindWindowW(w!("Shell_TrayWnd"), None)
            .is_ok_and(|h| SendMessageTimeoutW(h, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 1000, None).0 != 0)
    }
}

/// Asks Explorer to close properly and starts it again. Takes seconds: not for the UI thread.
pub fn restart_explorer() -> io::Result<()> {
    let pid = owner(desktop::find_desktop().ok_or(io::ErrorKind::NotFound)?.host);
    if is_busy(pid) {
        return Err(io::Error::other("Explorer is still copying, moving or deleting files."));
    }
    unsafe {
        let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE;
        let process = Owned::new(OpenProcess(access, false, pid)?);
        let (mut start, mut a, mut b, mut c) = Default::default();
        GetProcessTimes(*process, &mut start, &mut a, &mut b, &mut c)?;
        let mut session = 0;
        let mut name = [0u16; CCH_RM_SESSION_KEY as usize + 1];
        check(RmStartSession(&mut session, None, PWSTR(name.as_mut_ptr())))?;
        let app = RM_UNIQUE_PROCESS { dwProcessId: pid, ProcessStartTime: start };
        let mut result = check(RmRegisterResources(session, None, Some(&[app]), None));
        if result.is_ok() {
            result = check(RmShutdown(session, 0, None));
            let running = WaitForSingleObject(*process, 0) != WAIT_OBJECT_0;
            let has_desktop = desktop::find_desktop().is_some_and(|d| owner(d.host) == pid);
            match after_shutdown(running, has_desktop) {
                Next::Start => result = check(RmRestart(session, None, None)),
                // Windows starts the desktop again by itself when it was ended like this.
                Next::End => result = end_leftover(*process, 3000).map(|_| ()),
                Next::Leave => {}
            }
        }
        let _ = RmEndSession(session);
        // Whatever happened, never leave the user without a taskbar.
        for i in 0..60 {
            if !GetShellWindow().is_invalid() && taskbar_answers() {
                return result;
            }
            if i == 20 && GetShellWindow().is_invalid() {
                std::process::Command::new("explorer.exe").spawn()?;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        result.and(Err(io::Error::other("The new taskbar does not respond.")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stand_in() -> std::process::Child {
        std::process::Command::new("ping").args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap()
    }

    fn handle(c: &std::process::Child) -> HANDLE {
        HANDLE(std::os::windows::io::AsRawHandle::as_raw_handle(c))
    }

    #[test]
    fn a_process_that_stays_is_ended() {
        let mut c = stand_in();
        assert!(end_leftover(handle(&c), 50).unwrap());
        assert!(c.try_wait().unwrap().is_some());
    }

    #[test]
    fn a_process_that_is_gone_is_left_at_that() {
        let mut c = stand_in();
        c.kill().unwrap();
        c.wait().unwrap();
        assert!(!end_leftover(handle(&c), 50).unwrap());
    }

    #[test]
    fn explorer_is_only_ended_once_its_desktop_is_gone() {
        assert_eq!(after_shutdown(false, false), Next::Start);
        assert_eq!(after_shutdown(true, false), Next::End);
        // It refused to close: the user still has a working desktop.
        assert_eq!(after_shutdown(true, true), Next::Leave);
    }

    const ID: &str = "{00000000-0000-0000-0000-00000000F3CE}";

    /// Its own key, away from the real class entries, and gone afterwards.
    struct Scratch(HkcuClsids);

    impl Scratch {
        fn new(name: &str) -> Self {
            Scratch(HkcuClsids { root: format!(r"Software\PaddockTest-{}-{name}", std::process::id()) })
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            unsafe {
                let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(&self.0.root));
            }
        }
    }

    #[test]
    fn add_then_remove_leaves_nothing() {
        let mut s = Scratch::new("a");
        assert!(!s.0.exists(ID));
        s.0.add(ID).unwrap();
        assert!(s.0.exists(ID));
        // The empty default value has to be there: that is what turns the new menu off.
        let key = open(&format!(r"{}\{ID}\InprocServer32", s.0.root), KEY_READ).unwrap();
        assert_eq!(unsafe { RegQueryValueExW(key.0, None, None, None, None, None) }, ERROR_SUCCESS);
        drop(key);
        s.0.remove(ID).unwrap();
        assert!(is_empty(&s.0.root));
    }

    #[test]
    fn remove_keeps_a_class_with_other_content() {
        let mut s = Scratch::new("b");
        s.0.add(ID).unwrap();
        set_text(&create(&format!(r"{}\{ID}", s.0.root)).unwrap(), Some("mine"), "x").unwrap();
        s.0.remove(ID).unwrap();
        assert!(!s.0.exists(ID));
        assert!(open(&format!(r"{}\{ID}", s.0.root), KEY_READ).is_ok());
    }

    #[test]
    fn removing_what_is_not_there_is_fine() {
        assert!(Scratch::new("c").0.remove(ID).is_ok());
    }

    fn type_id(name: &str) -> String {
        let path = HSTRING::from(FOLDER_TYPES);
        let mut h = HKEY::default();
        check(unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, &path, None, KEY_READ, &mut h) }).unwrap();
        subkeys(&Key(h)).into_iter().find(|id| type_name(id).as_deref() == Some(name)).unwrap()
    }

    /// Its own `Bags`, gone afterwards.
    struct Bags(HkcuViews);

    impl Bags {
        fn new(name: &str) -> Self {
            let root = format!(r"Software\PaddockTest-{}-{name}", std::process::id());
            Bags(HkcuViews { places: format!(r"{root}\places"), root })
        }

        fn put(&self, key: &str, values: &[(&str, u32)]) {
            for (name, v) in values {
                set_number(&format!(r"{}\{key}", self.0.root), name, Some(*v)).unwrap();
            }
        }
    }

    impl Drop for Bags {
        fn drop(&mut self) {
            unsafe {
                let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(&self.0.root));
            }
        }
    }

    const PHOTOS: [(&str, u32); 3] = [("LogicalViewMode", 3), ("Mode", 1), ("IconSize", 110)];

    #[test]
    fn finds_only_ordinary_folders() {
        let b = Bags::new("views");
        let id = type_id("Generic");
        let cloud = type_id("StorageProviderGeneric");
        b.put(&format!(r"1\Shell\{id}"), &PHOTOS);
        b.put(&format!(r"2\Shell\{cloud}"), &PHOTOS);
        b.put(&format!(r"3\ComDlg\{id}"), &PHOTOS);
        b.put(&format!(r"4\Shell\{}", type_id("Generic.SearchResults")), &PHOTOS);
        b.put(&format!(r"5\Shell\{id}"), &PHOTOS[..2]);
        b.put(r"6\Desktop", &PHOTOS);
        let mut found = b.0.all();
        found.sort_by(|a, b| a.0.cmp(&b.0));
        let n = Numbers { logical: 3, mode: 1, icon: 110 };
        assert_eq!(found, [(format!(r"1\Shell\{id}"), n), (format!(r"2\Shell\{cloud}"), n)]);
    }

    #[test]
    fn windows_own_places_are_no_folders() {
        let b = Bags::new("places");
        let id = type_id("Generic");
        for bag in 7..=9 {
            b.put(&format!(r"{bag}\Shell\{id}"), &PHOTOS);
        }
        let place = |n: u32, bag: u32, item: &[u8]| {
            let path = &b.0.places;
            check(unsafe { RegSetValueExW(create(path).unwrap().0, &HSTRING::from(n.to_string()), None, REG_BINARY, Some(item)) }).unwrap();
            set_number(&format!(r"{path}\{n}"), "NodeSlot", Some(bag)).unwrap();
        };
        // This PC is only a name. The user's own folder has more to it, and a drive is of another kind.
        let mut pc = vec![20, 0, 0x1F, 0x50, 0xE0, 0x4F, 0xD0, 0x20, 0xEA, 0x3A, 0x69, 0x10, 0xA2, 0xD8, 0x08, 0x00, 0x2B, 0x30, 0x30, 0x9D, 0, 0];
        place(0, 7, &pc);
        let mut own = pc.clone();
        own.splice(20..20, [0; 38]);
        own[0] = 58;
        place(1, 8, &own);
        pc[2] = 0x2F;
        place(2, 9, &pc);
        let mut found: Vec<_> = b.0.all().into_iter().map(|(k, _)| k).collect();
        found.sort();
        assert_eq!(found, [format!(r"8\Shell\{id}"), format!(r"9\Shell\{id}")]);
    }

    #[test]
    fn writing_a_view_changes_only_its_three_numbers() {
        let mut b = Bags::new("write");
        let key = format!(r"1\Shell\{}", type_id("Generic"));
        b.put(&key, &PHOTOS);
        b.put(&key, &[("GroupView", 7)]);
        let n = Numbers { logical: 1, mode: 4, icon: 16 };
        b.0.write(&key, n).unwrap();
        assert_eq!(b.0.all(), [(key.clone(), n)]);
        assert_eq!(number(&format!(r"{}\{key}", b.0.root), "GroupView"), Some(7));
    }

    #[test]
    fn a_folder_that_is_gone_is_not_made_again() {
        let mut b = Bags::new("gone");
        let key = format!(r"1\Shell\{}", type_id("Generic"));
        assert!(b.0.write(&key, Numbers { logical: 1, mode: 4, icon: 16 }).is_err());
        assert!(open(&b.0.root, KEY_READ).is_err());
    }

    /// Only reads: `cargo test -- --ignored views_of_this_account --nocapture`.
    #[test]
    #[ignore]
    fn finds_the_views_of_this_account() {
        let all = HkcuViews::default().all();
        println!("{} views of ordinary folders", all.len());
        assert!(all.iter().all(|(k, _)| k.contains(r"\Shell\") && !k.contains("ComDlg")));
    }

    /// For a check by hand on one real folder: `PADDOCK_TEST_KEY` is its key, `PADDOCK_TEST_DIR`
    /// where its earlier view is kept. Tidies it to Tiles, or puts it back if that was done.
    #[test]
    #[ignore]
    fn one_real_view_changes_and_returns() {
        struct One(HkcuViews, String);
        impl ViewStore for One {
            fn all(&self) -> Vec<(String, Numbers)> {
                self.0.all().into_iter().filter(|(k, _)| *k == self.1).collect()
            }
            fn read(&self, key: &str) -> io::Result<Option<Numbers>> {
                self.0.read(key)
            }
            fn write(&mut self, key: &str, n: Numbers) -> io::Result<()> {
                assert_eq!(key, self.1);
                self.0.write(key, n)
            }
        }
        let (Ok(key), Ok(dir)) = (std::env::var("PADDOCK_TEST_KEY"), std::env::var("PADDOCK_TEST_DIR")) else { return };
        let dir = std::path::PathBuf::from(dir);
        let mut store = One(HkcuViews::default(), key);
        assert_eq!(store.all().len(), 1);
        let mut known = crate::store::load_views(&dir).unwrap();
        let mut keep = |k: &[crate::folders::Changed]| crate::store::save_views(&dir, k);
        let failed = if known.is_empty() {
            crate::folders::tidy(&mut store, &mut known, crate::folders::View::Tiles, &mut keep)
        } else {
            crate::folders::put_back(&mut store, &mut known, &mut keep)
        };
        assert_eq!(failed.unwrap(), 0);
    }

    fn text_of(path: &str) -> Option<String> {
        super::text_of(path, None)
    }

    #[test]
    fn uninstalling_leaves_the_menu_of_another_copy() {
        let s = Scratch::new("menu2");
        let root = &s.0.root;
        write_menu(root, r"C:\one\paddock.exe").unwrap();
        forget_menu(root, r"C:\two\paddock.exe").unwrap();
        assert!(text_of(&format!(r"{root}\Paddock.NewFence")).is_some());
        forget_menu(root, r"C:\ONE\paddock.exe").unwrap();
        assert!(text_of(&format!(r"{root}\Paddock.NewFence")).is_none());
        forget_menu(root, r"C:\one\paddock.exe").unwrap(); // already gone
    }

    #[test]
    fn menu_entries_follow_a_moved_program_and_leave_others_alone() {
        let s = Scratch::new("menu");
        let root = &s.0.root;
        set_text(&create(&format!(r"{root}\Neighbour")).unwrap(), None, "mine").unwrap();
        write_menu(root, r"C:\old\paddock.exe").unwrap();
        write_menu(root, r"C:\new\paddock.exe").unwrap();
        assert_eq!(text_of(&format!(r"{root}\Paddock.NewFence")).unwrap(), "New fence");
        assert_eq!(text_of(&format!(r"{root}\Paddock.NewFence\command")).unwrap(), r#""C:\new\paddock.exe" --new-fence"#);
        assert_eq!(text_of(&format!(r"{root}\Paddock.NewPortal\command")).unwrap(), r#""C:\new\paddock.exe" --new-portal"#);
        remove_menu(root).unwrap();
        remove_menu(root).unwrap(); // already gone
        assert!(open(&format!(r"{root}\Paddock.NewFence"), KEY_READ).is_err());
        assert!(open(&format!(r"{root}\Paddock.NewPortal"), KEY_READ).is_err());
        assert_eq!(text_of(&format!(r"{root}\Neighbour")).unwrap(), "mine");
    }

    const NONE: &str = r"Software\Paddock tests\none";

    #[test]
    fn autostart_on_and_off() {
        let s = Scratch::new("run");
        assert!(!runs_at_start(&s.0.root, NONE));
        set_run_at_start(&s.0.root, NONE, true).unwrap();
        assert!(runs_at_start(&s.0.root, NONE));
        set_run_at_start(&s.0.root, NONE, false).unwrap();
        assert!(!runs_at_start(&s.0.root, NONE));
        set_run_at_start(&s.0.root, NONE, false).unwrap(); // already off
    }

    #[test]
    fn a_number_is_written_and_removed() {
        let s = Scratch::new("number");
        let root = &s.0.root;
        assert_eq!(number(root, "a"), None);
        set_number(root, "a", None).unwrap(); // not even the key is there
        set_number(root, "a", Some(0)).unwrap();
        assert_eq!(number(root, "a"), Some(0));
        set_number(root, "a", Some(1)).unwrap();
        assert_eq!(number(root, "a"), Some(1));
        set_number(root, "a", None).unwrap();
        assert_eq!(number(root, "a"), None);
        set_number(root, "a", None).unwrap(); // already gone
        set_text(&create(root).unwrap(), Some("a"), "text").unwrap();
        assert_eq!(number(root, "a"), None);
    }

    #[test]
    fn autostart_switched_off_in_windows_counts_as_off() {
        let s = Scratch::new("approved");
        let (run, approved) = (s.0.root.clone(), format!(r"{}\approved", s.0.root));
        set_run_at_start(&run, &approved, true).unwrap();
        let mark = |first: u8| {
            let mut bytes = [0u8; 12];
            bytes[0] = first;
            let key = create(&approved).unwrap();
            check(unsafe { RegSetValueExW(key.0, &HSTRING::from(RUN_NAME), None, REG_BINARY, Some(&bytes)) }).unwrap();
        };
        mark(2);
        assert!(runs_at_start(&run, &approved));
        mark(3);
        assert!(!runs_at_start(&run, &approved));
        assert!(starts_this(&run)); // so uninstalling removes it
        set_run_at_start(&run, &approved, true).unwrap();
        assert!(runs_at_start(&run, &approved));
        mark(3);
        set_run_at_start(&run, &approved, false).unwrap();
        assert!(!switched_off(&approved) && !starts_this(&run));
    }

    #[test]
    fn autostart_of_a_moved_copy_counts_as_off() {
        let s = Scratch::new("old");
        set_text(&create(&s.0.root).unwrap(), Some(RUN_NAME), r#""C:\gone\paddock.exe""#).unwrap();
        assert!(!runs_at_start(&s.0.root, NONE));
    }
}
