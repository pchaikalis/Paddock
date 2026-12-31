//! Slow work away from the interface: icons, folder listings and helper processes.

use super::fence_window::Rename;
use super::helper::IconHelper;
use super::{Bitmap, Notify, WM_DONE};
use crate::folders::View;
use crate::items::{MenuResult, is_file_path};
use crate::portal::{Entry, sort_entries};
use crate::style::Rgb;
use crate::veil::Spot;
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

pub enum Done {
    Icon { target: String, px: i32, bitmap: Option<Bitmap> },
    Missing { targets: Vec<(String, bool)> },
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

fn icon_loop(rx: Receiver<IconJob>, out: Outbox) {
    let mut helper: Option<IconHelper> = None;
    loop {
        // The helper stays a moment for more work (scrolling), then goes, with all it loaded.
        let wait = if helper.is_some() { Duration::from_secs(3) } else { Duration::MAX };
        let job = match rx.recv_timeout(wait) {
            Ok(job) => job,
            Err(RecvTimeoutError::Timeout) => {
                helper = None;
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        };
        for target in job.targets {
            if helper.is_none() {
                helper = IconHelper::start().ok();
            }
            let icon = match helper.as_mut().map(|h| h.load(&target, job.px)) {
                Some(Ok(icon)) => icon,
                // It crashed on this item: go on without this icon, in a new helper.
                _ => {
                    helper = None;
                    None
                }
            };
            let bitmap = icon.and_then(|(px, bgra)| Bitmap::from_bgra(px as i32, &bgra));
            out.send(Done::Icon { target, px: job.px, bitmap });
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
        entries.push(Entry { name: e.file_name().to_string_lossy().into_owned(), is_dir, attributes });
    }
    sort_entries(&mut entries);
    Ok(entries)
}

/// Only a definite "not there" counts; shell names such as Store apps are never missing.
pub fn is_missing(target: &str) -> bool {
    is_file_path(target) && std::fs::symlink_metadata(target).is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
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
    fn listing_a_missing_folder_is_an_error() {
        let d = tempfile::tempdir().unwrap();
        assert!(list_dir(&d.path().join("gone")).is_err());
    }

    #[test]
    fn only_absent_files_are_missing() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("Τιμή.txt");
        fs::write(&f, "").unwrap();
        assert!(!is_missing(f.to_str().unwrap()));
        fs::remove_file(&f).unwrap();
        assert!(is_missing(f.to_str().unwrap()));
        assert!(!is_missing(r"::{4234D49B-0245-4DF3-B780-3893943456E1}\No.Such!App"));
    }
}
