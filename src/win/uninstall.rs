//! What the installer needs from the program: closing the copy that runs, and undoing everything
//! Paddock has changed before its files are deleted.

use super::{app, desktop, folders as windows_of_folders, registry, relocate, start_menu, taskbar, wide};
use crate::folders::{self, ViewStore};
use crate::model::Settings;
use crate::shelf::{self, Shelf};
use crate::store::{self, Loaded};
use crate::classic_menu;
use crate::dark_mode;
use crate::taskbar::{Alignment, leave_classic};
use std::ffi::OsString;
use std::path::Path;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Owned, PCWSTR, w};

/// Closes Paddock as Exit does, and waits for it.
const CLOSE: &str = "--close";
/// Also brings every item back and removes what is in the registry.
const UNINSTALL: &str = "--uninstall";
/// After `UNINSTALL`: deletes the settings as well.
const FORGET: &str = "--forget";

/// Does the job named by the arguments: 0 if it is done, 1 if not. None: they are not ours.
pub fn run(args: &[OsString]) -> Option<u32> {
    let is = |i: usize, a: &str| args.get(i).is_some_and(|b| b == a);
    let done = if is(0, CLOSE) {
        close().is_some()
    } else if is(0, UNINSTALL) {
        uninstall(is(1, FORGET))
    } else {
        return None;
    };
    Some(!done as u32)
}

/// Keeps Paddock from starting for as long as it lives. None if a running copy does not close.
fn close() -> Option<Owned<HANDLE>> {
    let start = Instant::now();
    // It may be asking the user something first, such as where items should go.
    while start.elapsed() < Duration::from_secs(300) {
        unsafe {
            let lock = Owned::new(CreateMutexW(None, false, w!(r"Local\Paddock")).ok()?);
            if GetLastError() != ERROR_ALREADY_EXISTS {
                return Some(lock);
            }
            drop(lock);
            // None while it is still starting, or already on its way out.
            if let Ok(h) = FindWindowW(w!("PaddockMain"), None) {
                let mut pid = 0;
                GetWindowThreadProcessId(h, Some(&mut pid));
                let _ = AllowSetForegroundWindow(pid);
                if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
                    let p = Owned::new(p);
                    let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
                    let left = Duration::from_secs(300).saturating_sub(start.elapsed());
                    WaitForSingleObject(*p, left.as_millis() as u32);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    None
}

fn message(text: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    let text = wide(text);
    unsafe { MessageBoxW(None, PCWSTR(text.as_ptr()), w!("Remove Paddock"), style | MB_ICONWARNING | MB_SETFOREGROUND) }
}

fn uninstall(forget: bool) -> bool {
    let Some(_lock) = close() else {
        message("Paddock does not close. Choose Exit in the menu of its tray icon, then try again.", MB_OK);
        return false;
    };
    unsafe {
        let _ = OleInitialize(None);
    }
    let dir = store::settings_dir();
    let mut s = match store::load(&dir) {
        Ok(Loaded::Ok(s)) => s,
        // What is in our folder goes back to the desktop without a record, too.
        Ok(_) => Settings::default(),
        Err(e) => {
            message(&format!("Paddock could not read its settings, so nothing was removed.\n\n{e}"), MB_OK);
            return false;
        }
    };
    let mut save = |s: &Settings| store::save(&dir, s).is_ok();
    // Nothing is left to do here after a normal exit, but the last run may have ended by force.
    while let Some(text) = still_away(&mut s, relocate::shelf().as_ref(), &mut save) {
        if message(&text, MB_RETRYCANCEL) != IDRETRY {
            return false;
        }
    }
    desktop::note_icons_hidden(s.icons_hidden_by_us);
    if desktop::restore_icons() {
        s.icons_hidden_by_us = false;
    } else {
        message(app::ICONS_HIDDEN, MB_OK);
    }
    let known = s.taskbar.alignment_before;
    let what = give_back_alignment(&mut s, registry::taskbar_alignment());
    if registry::align_taskbar(what).is_err() {
        s.taskbar.alignment_before = known;
    }
    let known = s.dark_mode;
    // In high contrast too: there is no later start that could do it.
    if let Some(v) = give_back_dark_mode(&mut s, registry::light_taskbar())
        && registry::set_light_taskbar(v).is_err()
    {
        s.dark_mode = known;
    }
    if s.taskbar.changed && taskbar::restore(true) {
        s.taskbar.changed = false;
    }
    start_menu::restore();
    if let Some(before) = s.folders.before.take() {
        windows_of_folders::undress(before);
    }
    let known = s.folders.rows_before;
    if let Some(v) = give_back_rows(&mut s, registry::compact_rows())
        && registry::set_compact_rows(v).is_err()
    {
        s.folders.rows_before = known;
    }
    if !give_back_views(&mut registry::HkcuViews::default(), &dir) {
        message("Some folders keep the view Paddock gave them. You can change it in File Explorer.", MB_OK);
    }
    // What cannot be removed only does nothing from now on.
    let _ = registry::forget_program();
    let _ = classic_menu::turn_off(&mut registry::HkcuClsids::default(), &mut s.classic_menu_keys_added);
    if forget {
        let _ = store::forget(&dir);
    } else if dir.exists() {
        save(&s);
    }
    true
}

/// What to do so that the taskbar buttons are where they were before Paddock moved them.
fn give_back_alignment(s: &mut Settings, current: Option<u32>) -> Alignment {
    leave_classic(current, &mut s.taskbar.alignment_before)
}

/// What to write so that Windows has the mode it had before Paddock made it dark.
fn give_back_dark_mode(s: &mut Settings, current: Option<u32>) -> dark_mode::Change {
    s.dark_mode.leave(current)
}

/// What to write so that rows are as they were before Paddock made them tighter.
fn give_back_rows(s: &mut Settings, current: Option<u32>) -> Option<Option<u32>> {
    let before = &mut s.folders.rows_before;
    if before.is_some() { folders::switch_rows(current, false, before) } else { None }
}

/// False if some folders keep the view Paddock gave them.
fn give_back_views(views: &mut dyn ViewStore, dir: &Path) -> bool {
    store::load_views(dir).and_then(|mut known| if known.is_empty() { Ok(0) } else { folders::put_back(views, &mut known, &mut |k| store::save_views(dir, k)) }).is_ok_and(|failed| failed == 0)
}

/// Brings everything back to the desktop. What to tell the user if something stays behind.
fn still_away(s: &mut Settings, shelf: Option<&Shelf>, save: &mut dyn FnMut(&Settings) -> bool) -> Option<String> {
    let failed = match shelf {
        Some(h) => h.clear(s, save),
        None => shelf::no_desktop(&shelf::stored(s)),
    };
    (!failed.is_empty()).then(|| {
        format!("Paddock was not removed, because these items could not go back to your desktop:\n\n{}\n\nThey are safe in this folder:\n{}\n\nIf one is open in a program, close it and choose Retry.", shelf::describe(&failed), shelf::folders(&failed))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folders::{Numbers, View};
    use crate::taskbar::Before;
    use std::fs;
    use std::io;

    #[test]
    fn only_its_own_arguments_are_taken() {
        assert_eq!(run(&[]), None);
        assert_eq!(run(&["--new-fence".into()]), None);
        assert_eq!(run(&["--forget".into()]), None);
    }

    #[test]
    fn the_taskbar_buttons_go_back() {
        let mut s = Settings::default();
        assert_eq!(give_back_alignment(&mut s, Some(0)), Alignment::Leave);
        s.taskbar.alignment_before = Some(Before::Missing);
        assert_eq!(give_back_alignment(&mut s, Some(0)), Alignment::Remove);
        assert_eq!(s.taskbar.alignment_before, None);
        // Chosen in Windows since then.
        s.taskbar.alignment_before = Some(Before::Missing);
        assert_eq!(give_back_alignment(&mut s, Some(1)), Alignment::Leave);
    }

    #[test]
    fn dark_mode_is_given_back() {
        let mut s = Settings::default();
        assert_eq!(give_back_dark_mode(&mut s, Some(0)), None);
        s.dark_mode.before = Some(Before::Value(1));
        assert_eq!(give_back_dark_mode(&mut s, Some(0)), Some(Some(1)));
        assert_eq!(s.dark_mode.before, None);
        // Chosen in Windows since then.
        s.dark_mode.before = Some(Before::Value(1));
        assert_eq!(give_back_dark_mode(&mut s, Some(1)), None);
        assert_eq!(s.dark_mode.before, None);
    }

    #[test]
    fn only_rows_paddock_made_tighter_go_back() {
        let mut s = Settings::default();
        assert_eq!(give_back_rows(&mut s, Some(1)), None);
        s.folders.rows_before = Some(Before::Missing);
        assert_eq!(give_back_rows(&mut s, Some(1)), Some(None));
        assert_eq!(s.folders.rows_before, None);
        s.folders.rows_before = Some(Before::Value(0));
        assert_eq!(give_back_rows(&mut s, Some(0)), None);
    }

    struct One(Numbers, bool);

    impl ViewStore for One {
        fn all(&self) -> Vec<(String, Numbers)> {
            vec![("1".into(), self.0)]
        }

        fn read(&self, _: &str) -> io::Result<Option<Numbers>> {
            Ok(Some(self.0))
        }

        fn write(&mut self, _: &str, n: Numbers) -> io::Result<()> {
            if self.1 {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            self.0 = n;
            Ok(())
        }
    }

    #[test]
    fn folder_views_go_back_when_removed() {
        let was = Numbers { logical: 3, mode: 1, icon: 110 };
        for refuses in [false, true] {
            let t = tempfile::tempdir().unwrap();
            let mut s = One(was, false);
            assert!(give_back_views(&mut s, t.path()));
            folders::tidy(&mut s, &mut Vec::new(), View::Details, &mut |k| store::save_views(t.path(), k)).unwrap();
            s.1 = refuses;
            assert_eq!(give_back_views(&mut s, t.path()), !refuses);
            assert_eq!(s.0 == was, !refuses);
            assert_eq!(store::load_views(t.path()).unwrap().is_empty(), !refuses);
        }
    }

    fn rename(a: &Path, b: &Path) -> io::Result<()> {
        if a.file_name().is_some_and(|n| n == "open.txt") { Err(io::Error::from_raw_os_error(32)) } else { fs::rename(a, b) }
    }

    #[test]
    fn everything_returns_or_the_user_is_told() {
        let t = tempfile::tempdir().unwrap();
        let desktop = t.path().join("Desktop");
        fs::create_dir(&desktop).unwrap();
        let shelf = Shelf::new(desktop.clone(), "PC", Vec::new(), rename).unwrap();
        fs::create_dir(shelf.folder()).unwrap();
        fs::write(shelf.folder().join("a.txt"), "a").unwrap();
        let mut s = Settings::default();
        // Not on record, as after losing the settings.
        assert_eq!(still_away(&mut s, Some(&shelf), &mut |_| true), None);
        assert_eq!(fs::read_to_string(desktop.join("a.txt")).unwrap(), "a");

        fs::create_dir_all(shelf.folder()).unwrap();
        fs::write(shelf.folder().join("open.txt"), "o").unwrap();
        let text = still_away(&mut s, Some(&shelf), &mut |_| true).unwrap();
        assert!(text.contains("open.txt") && text.contains(&*shelf.folder().to_string_lossy()), "{text}");
        assert!(shelf.folder().join("open.txt").exists());
        // Nothing in fences: a missing desktop is no reason to stay.
        assert_eq!(still_away(&mut s, None, &mut |_| true), None);
    }
}
