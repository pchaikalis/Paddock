//! Tells a portal when its folder changes.

use super::{Notify, WM_WATCH};
use std::path::Path;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::*;
use windows::core::HSTRING;

/// Posts `WM_WATCH` once when it is ready, after every change, and with lparam 1 if it has to
/// give up. Stops when dropped.
pub struct Watcher {
    stop: HANDLE,
}

impl Watcher {
    pub fn start(dir: &Path, fence: u64, notify: Notify) -> Option<Watcher> {
        let stop = unsafe { CreateEventW(None, true, false, None) }.ok()?;
        // The thread gets its own handle, so it never uses one that was closed here.
        let mut copy = HANDLE::default();
        unsafe {
            let me = GetCurrentProcess();
            if DuplicateHandle(me, stop, me, &mut copy, 0, false, DUPLICATE_SAME_ACCESS).is_err() {
                let _ = CloseHandle(stop);
                return None;
            }
        }
        let (dir, copy) = (dir.to_path_buf(), copy.0 as isize);
        let started = std::thread::Builder::new().stack_size(128 * 1024).spawn(move || {
            let stop = HANDLE(copy as *mut _);
            if !watch(&dir, stop, || notify.post(WM_WATCH, fence as usize, 0)) {
                notify.post(WM_WATCH, fence as usize, 1);
            }
            unsafe {
                let _ = CloseHandle(stop);
            }
        });
        if started.is_err() {
            unsafe {
                let _ = CloseHandle(HANDLE(copy as *mut _));
            }
        }
        Some(Watcher { stop })
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        unsafe {
            let _ = SetEvent(self.stop);
            let _ = CloseHandle(self.stop);
        }
    }
}

/// The form without a length limit. Rust adds it to its own calls, but this one goes straight to
/// Windows.
pub fn verbatim(dir: &str) -> String {
    if dir.starts_with(r"\\?\") || dir.starts_with(r"\\.\") {
        dir.into()
    } else if let Some(share) = dir.strip_prefix(r"\\") {
        format!(r"\\?\UNC\{share}")
    } else {
        format!(r"\\?\{dir}")
    }
}

/// A file that is being written changes all the time. Its folder is listed this often at most.
const WRITES_MS: u64 = if cfg!(test) { 50 } else { 2000 };

/// True when told to stop, false when the folder cannot be watched.
fn watch(dir: &Path, stop: HANDLE, changed: impl Fn()) -> bool {
    let Ok(dir) = std::path::absolute(dir) else { return false };
    let dir = HSTRING::from(verbatim(&dir.to_string_lossy()));
    let filter = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_ATTRIBUTES;
    unsafe {
        let Ok(change) = FindFirstChangeNotificationW(&dir, false, filter) else { return false };
        let Ok(written) = FindFirstChangeNotificationW(&dir, false, FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_SIZE) else {
            let _ = FindCloseChangeNotification(change);
            return false;
        };
        changed();
        // When to report what was written.
        let mut due = None::<u64>;
        let stopped = loop {
            let all = [stop, change, written];
            let (handles, wait) = match due {
                None => (&all[..], INFINITE),
                Some(at) => (&all[..2], at.saturating_sub(GetTickCount64()) as u32),
            };
            let woke = WaitForMultipleObjects(handles, false, wait);
            if woke == WAIT_OBJECT_0 {
                break true;
            }
            if woke.0 == WAIT_OBJECT_0.0 + 2 {
                due = Some(GetTickCount64() + WRITES_MS);
                continue;
            }
            if woke == WAIT_TIMEOUT {
                due = None;
                if FindNextChangeNotification(written).is_err() {
                    break false;
                }
                changed();
                continue;
            }
            // Many changes often come together: wait a little and report them once.
            if WaitForSingleObject(stop, 200) == WAIT_OBJECT_0 {
                break true;
            }
            if woke.0 != WAIT_OBJECT_0.0 + 1 || FindNextChangeNotification(change).is_err() {
                break false;
            }
            changed();
        };
        let _ = FindCloseChangeNotification(change);
        let _ = FindCloseChangeNotification(written);
        stopped
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn can_watch(dir: &Path) -> bool {
        let (stop, ready) = (unsafe { CreateEventW(None, true, true, None) }.unwrap(), Cell::new(false));
        let stopped = watch(dir, stop, || ready.set(true));
        unsafe { CloseHandle(stop) }.unwrap();
        stopped && ready.get()
    }

    #[test]
    fn watches_short_and_long_folders() {
        let t = tempfile::tempdir().unwrap();
        assert!(can_watch(t.path()));
        let mut dir = t.path().to_path_buf();
        (0..8).for_each(|_| dir.push("Φάκελος με μεγάλο όνομα για δοκιμή"));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(dir.as_os_str().len() > 260);
        assert!(can_watch(&dir));
        assert!(!can_watch(&t.path().join("gone")));
    }

    #[test]
    fn reports_that_a_file_was_written() {
        let t = tempfile::tempdir().unwrap();
        let file = t.path().join("tool.exe");
        std::fs::write(&file, "").unwrap();
        let stop = unsafe { CreateEventW(None, true, false, None) }.unwrap();
        let count = Cell::new(0);
        // The first report says that it is ready. The second must come from the file.
        let stopped = watch(t.path(), stop, || {
            count.set(count.get() + 1);
            if count.get() == 1 {
                std::fs::write(&file, vec![1; 5000]).unwrap();
            } else {
                unsafe { SetEvent(stop) }.unwrap();
            }
        });
        unsafe { CloseHandle(stop) }.unwrap();
        assert_eq!((stopped, count.get()), (true, 2));
    }

    #[test]
    fn verbatim_forms() {
        assert_eq!(verbatim(r"C:\a"), r"\\?\C:\a");
        assert_eq!(verbatim(r"\\server\share\a"), r"\\?\UNC\server\share\a");
        assert_eq!(verbatim(r"\\?\C:\a"), r"\\?\C:\a");
    }
}
