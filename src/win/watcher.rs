//! Tells a portal when its folder changes.

use super::{Notify, WM_WATCH};
use std::path::Path;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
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
        let (dir, copy) = (HSTRING::from(dir), copy.0 as isize);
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

/// True when told to stop, false when the folder cannot be watched.
fn watch(dir: &HSTRING, stop: HANDLE, changed: impl Fn()) -> bool {
    let filter = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_ATTRIBUTES;
    unsafe {
        let Ok(change) = FindFirstChangeNotificationW(dir, false, filter) else { return false };
        changed();
        let stopped = loop {
            let woke = WaitForMultipleObjects(&[stop, change], false, INFINITE);
            if woke == WAIT_OBJECT_0 {
                break true;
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
        stopped
    }
}
