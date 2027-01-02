//! Slow work away from the interface: icons, folder listings and helper processes.

use super::fence_window::Rename;
use super::helper::IconHelper;
use super::{Bitmap, Notify, WM_DONE};
use crate::folders::View;
use crate::items::{MenuResult, is_file_path};
use crate::portal::{Entry, sort_entries, stamp};
use crate::style::Rgb;
use crate::veil::Spot;
use std::collections::VecDeque;
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

pub enum Done {
    Icon { target: String, px: i32, bitmap: Option<Bitmap> },
    Checked { targets: Vec<(String, Check)> },
    Listed { fence: u64, generation: u64, result: io::Result<Vec<Entry>> },
    Picked(Option<PathBuf>),
    Opened { target: String, ok: bool },
    /// The menu is gone, but what was chosen may keep a window open for hours.
    MenuClosed { fence: u64 },
    /// `closed`: `MenuClosed` came before this.
    ItemMenu { fence: u64, target: String, result: MenuResult, closed: bool },
    Typed { fence: u64, what: Rename, text: Option<String> },
    Renamed { ok: bool },
    /// Where a hidden icon was, or None when it is back there.
    Spot { target: String, spot: Option<Spot> },
    /// `button`: what the colour is for, as the Customize window knows it.
    Colored { fence: u64, button: i32, color: Option<Rgb> },
    /// Whether the buttons of the taskbar can be read, when that has changed.
    Taskbar { supported: bool },
    /// How many folders do not have this view yet.
    ToTidy { to: View, count: usize },
    /// `failed`: how many folders were left out. `left`: there are views to put back.
    Tidied { put_back: bool, failed: io::Result<usize>, left: bool },
}

/// Results go into a queue, and the window gets a message to come and look.
#[derive(Clone)]
pub struct Outbox {
    pub tx: Sender<Done>,
    pub notify: Notify,
}

impl Outbox {
    pub fn send(&self, d: Done) {
        if self.tx.send(d).is_ok() {
            self.notify.post(WM_DONE, 0, 0);
        }
    }

    /// Runs one job on its own short-lived thread, so a hung network folder holds up nothing else.
    pub fn run(&self, job: impl FnOnce() -> Done + Send + 'static) {
        let out = self.clone();
        let _ = std::thread::Builder::new().stack_size(256 * 1024).spawn(move || out.send(job()));
    }
}

pub struct IconJob {
    pub targets: Vec<String>,
    pub px: i32,
}

/// Starts the icon thread. It ends when the returned sender is dropped.
pub fn start_icons(out: Outbox) -> Sender<IconJob> {
    let (tx, rx) = channel();
    let _ = std::thread::Builder::new().stack_size(256 * 1024).spawn(move || icon_loop(rx, out));
    tx
}

const FULL: Duration = Duration::from_secs(10);

/// How long to wait for an icon. An item on a server that is switched off can hang for minutes.
#[derive(Default)]
struct Patience {
    /// The last item was waited for in vain, so the next may be on the same server.
    lost: bool,
}

impl Patience {
    fn limit(&self) -> Duration {
        if self.lost { Duration::from_secs(2) } else { FULL }
    }

    /// True if this item was cut short and deserves its full time later.
    fn learn(&mut self, late: bool) -> bool {
        std::mem::replace(&mut self.lost, late) && late
    }
}

fn icon_loop(rx: Receiver<IconJob>, out: Outbox) {
    let mut helper: Option<IconHelper> = None;
    let mut patience = Patience::default();
    let mut later = VecDeque::new();
    let send = |target, px, icon: Option<(u32, Vec<u8>)>| {
        let bitmap = icon.and_then(|(px, bgra)| Bitmap::from_bgra(px as i32, &bgra));
        out.send(Done::Icon { target, px, bitmap });
    };
    loop {
        // The helper stays a moment for more work (scrolling), then goes, with all it loaded.
        let wait = if !later.is_empty() { Duration::ZERO } else if helper.is_some() { Duration::from_secs(3) } else { Duration::MAX };
        let job = match rx.recv_timeout(wait) {
            Ok(job) => job,
            Err(RecvTimeoutError::Timeout) => {
                // Nothing else to do: a second try, one at a time.
                let Some((target, px)): Option<(String, i32)> = later.pop_front() else {
                    helper = None;
                    continue;
                };
                if helper.is_none() {
                    helper = IconHelper::start().ok();
                }
                match helper.as_mut().map(|h| h.load(&target, px, true, FULL)) {
                    Some(Ok(icon)) => send(target, px, icon),
                    // It keeps the icon it got the first time.
                    _ => helper = None,
                }
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        };
        for target in job.targets {
            // If it hangs or crashes on this item, a new one gives the icon of all such files.
            let icon = [true, false].into_iter().find_map(|own| {
                if helper.is_none() {
                    helper = IconHelper::start().ok();
                }
                let icon = helper.as_mut()?.load(&target, job.px, own, patience.limit());
                if own {
                    let late = icon.as_ref().is_err_and(|e| e.kind() == io::ErrorKind::TimedOut);
                    if patience.learn(late) {
                        later.push_back((target.clone(), job.px));
                    }
                }
                if icon.is_err() {
                    helper = None;
                }
                icon.ok()
            }).flatten();
            send(target, job.px, icon);
        }
    }
}

pub fn list_dir(dir: &Path) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for e in std::fs::read_dir(dir)? {
        let e = e?;
        // From the listing itself: does not open the file.
        let Ok(m) = e.metadata() else { continue };
        let attributes = m.file_attributes();
        let is_dir = attributes & 0x10 != 0;
        let name = e.file_name().to_string_lossy().into_owned();
        let stamp = if is_dir { 0 } else { stamp(&name, m.last_write_time(), m.file_size()) };
        entries.push(Entry { name, is_dir, attributes, stamp });
    }
    sort_entries(&mut entries);
    Ok(entries)
}

/// What `check` found out about an item of a fence.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Check {
    pub missing: bool,
    /// See `portal::stamp`.
    pub stamp: u64,
}

/// Only a definite "not there" counts; shell names such as Store apps are never missing.
pub fn check(target: &str) -> Check {
    let mut c = Check { missing: false, stamp: 0 };
    if is_file_path(target) {
        match std::fs::symlink_metadata(target) {
            Ok(m) if m.is_dir() => {}
            Ok(m) => c.stamp = stamp(target, m.last_write_time(), m.file_size()),
            Err(e) => c.missing = e.kind() == io::ErrorKind::NotFound,
        }
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn lists_long_greek_paths_in_order() {
        let d = tempfile::tempdir().unwrap();
        let deep = d.path().join("α".repeat(150)).join("β".repeat(150));
        fs::create_dir_all(deep.join("Φάκελος")).unwrap();
        fs::write(deep.join("τιμή10.txt"), "").unwrap();
        fs::write(deep.join("τιμή2.txt"), "").unwrap();
        assert!(deep.as_os_str().len() > 260);
        let names: Vec<_> = list_dir(&deep).unwrap().into_iter().map(|e| (e.name, e.is_dir)).collect();
        assert_eq!(names, [("Φάκελος".into(), true), ("τιμή2.txt".into(), false), ("τιμή10.txt".into(), false)]);
    }

    #[test]
    fn many_hanging_items_do_not_each_take_the_full_time() {
        let mut p = Patience::default();
        assert_eq!(p.limit(), Duration::from_secs(10));
        assert!(!p.learn(true)); // it had its time
        assert_eq!(p.limit(), Duration::from_secs(2));
        assert!(p.learn(true)); // it may only have been slow
        assert!(!p.learn(false));
        assert_eq!(p.limit(), Duration::from_secs(10));
    }

    #[test]
    fn listing_a_missing_folder_is_an_error() {
        let d = tempfile::tempdir().unwrap();
        assert!(list_dir(&d.path().join("gone")).is_err());
    }

    #[test]
    fn only_absent_files_are_missing() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("Τιμή.txt");
        fs::write(&f, "").unwrap();
        assert!(!check(f.to_str().unwrap()).missing);
        fs::remove_file(&f).unwrap();
        assert!(check(f.to_str().unwrap()).missing);
        assert!(!check(r"::{4234D49B-0245-4DF3-B780-3893943456E1}\No.Such!App").missing);
    }
}
