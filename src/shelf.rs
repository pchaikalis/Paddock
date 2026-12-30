//! Moves desktop items into a folder of our own while they are in a fence, and back.
//!
//! The settings are the record. They are saved before a file moves, so after a crash the record
//! and the disk together say where every file is. Files are only ever renamed, never replaced.
//! Whatever is in our folder without being on record goes to the desktop at the next start or exit.

use crate::items::same_path;
use crate::model::{FenceKind, ItemRef, Settings};
use std::fs;
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};

pub struct Shelf {
    desktop: PathBuf,
    /// Where the items are while they are in a fence.
    dir: PathBuf,
    /// Our program and settings: moving them would stop us from working.
    own: Vec<PathBuf>,
    /// Must fail if the new name is taken or on another drive.
    rename: fn(&Path, &Path) -> io::Result<()>,
}

type Save<'a> = &'a mut dyn FnMut(&Settings) -> bool;

#[derive(Debug, Clone, PartialEq)]
pub enum Why {
    InUse,
    OtherDrive,
    /// The settings could not be saved, so nothing was moved.
    NotSaved,
    Other(String),
}

/// An item that stayed where it was.
#[derive(Debug, Clone, PartialEq)]
pub struct Stuck {
    pub path: PathBuf,
    pub why: Why,
}

pub type Failed = Vec<Stuck>;

impl Stuck {
    fn new(path: impl Into<PathBuf>, why: Why) -> Stuck {
        Stuck { path: path.into(), why }
    }

    fn name(&self) -> String {
        self.path.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }

    fn reason(&self) -> &str {
        match &self.why {
            Why::InUse => "it may be open in a program, or protected",
            Why::OtherDrive => "your desktop is now on another drive",
            Why::NotSaved => "Paddock could not save its settings",
            Why::Other(e) => e,
        }
    }
}

/// One line for each item, with the reason. Long lists are cut.
pub fn describe(failed: &[Stuck]) -> String {
    const MOST: usize = 8;
    let mut lines: Vec<String> = failed.iter().take(MOST).map(|f| format!("{}: {}", f.name(), f.reason())).collect();
    if failed.len() > MOST {
        lines.push(format!("and {} more", failed.len() - MOST));
    }
    lines.join("\n")
}

/// The folders the items are really in, once each.
pub fn folders(failed: &[Stuck]) -> String {
    let mut all: Vec<String> = failed.iter().filter_map(|f| f.path.parent()).map(text).collect();
    all.sort();
    all.dedup();
    all.join("\n")
}

fn why(e: io::Error) -> Why {
    // As an error of its own or wrapped by Windows (0x8007....).
    let code = e.raw_os_error().map(|c| c & 0xFFFF);
    match (e.kind(), code) {
        (io::ErrorKind::PermissionDenied, _) | (_, Some(5 | 32 | 33)) => Why::InUse,
        (io::ErrorKind::CrossesDevices, _) | (_, Some(17)) => Why::OtherDrive,
        _ => Why::Other(e.to_string()),
    }
}

fn absent(p: &Path) -> bool {
    fs::symlink_metadata(p).is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
}

/// Certainly not there. A drive that is switched off also says "not found", so something above must
/// answer. Two levels, because our own folder is removed when it is empty.
fn gone(p: &Path) -> bool {
    absent(p) && p.ancestors().skip(1).take(2).any(|d| fs::symlink_metadata(d).is_ok())
}

/// Tells a file from another one that has taken its name. It survives renaming, and saving in
/// programs that replace the file.
fn born(p: &Path) -> Option<u64> {
    fs::symlink_metadata(p).ok().map(|m| m.creation_time())
}

fn text(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

pub fn is_in(p: &Path, dir: &Path) -> bool {
    p.parent().is_some_and(|d| same_path(&text(d), &text(dir)))
}

/// `name` in `dir`, or `name (2)` and so on if that is taken on disk or in `planned`.
fn free(dir: &Path, name: &str, is_dir: bool, planned: &[String]) -> Option<String> {
    let (stem, ending) = match name.rfind('.') {
        Some(dot) if dot > 0 && !is_dir => name.split_at(dot),
        _ => (name, ""),
    };
    let names = std::iter::once(name.to_string()).chain((2..1000).map(|n| format!("{stem} ({n}){ending}")));
    names.map(|n| dir.join(n)).find(|p| absent(p) && !planned.iter().any(|t| same_path(t, &text(p)))).map(|p| text(&p))
}

pub fn all_items(s: &mut Settings) -> impl Iterator<Item = &mut ItemRef> {
    s.fences.iter_mut().flat_map(|f| match &mut f.kind {
        FenceKind::Shortcuts { items } => items.as_mut_slice(),
        FenceKind::Portal { .. } => &mut [],
    })
}

/// The first item with this target.
fn find(s: &Settings, target: &str) -> Option<ItemRef> {
    s.items().find(|i| same_path(&i.target, target)).cloned()
}

/// Every link to `from` follows it, in whichever fence it is. False if there was none.
fn repoint(s: &mut Settings, from: &str, to: &str, home: Option<(&str, Option<u64>)>) -> bool {
    let mut any = false;
    for i in all_items(s).filter(|i| same_path(&i.target, from)) {
        i.target = to.into();
        i.home = home.map(|h| h.0.into());
        i.born = home.and_then(|h| h.1);
        any = true;
    }
    any
}

pub fn once(targets: impl Iterator<Item = String>) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for t in targets {
        if !seen.iter().any(|s| same_path(s, &t)) {
            seen.push(t);
        }
    }
    seen
}

/// Items that are ours to bring back, once each.
pub fn stored(s: &Settings) -> Vec<String> {
    once(s.items().filter(|i| i.home.is_some()).map(|i| i.target.clone()))
}

/// When Windows does not say where the desktop is, nothing can move.
pub fn no_desktop(targets: &[String]) -> Failed {
    targets.iter().map(|t| Stuck::new(t, Why::Other("Windows did not say where your desktop is".into()))).collect()
}

impl Shelf {
    /// `owner` keeps computers apart that share one desktop, for example through OneDrive.
    /// None if the desktop has no folder around it.
    pub fn new(desktop: PathBuf, owner: &str, own: Vec<PathBuf>, rename: fn(&Path, &Path) -> io::Result<()>) -> Option<Shelf> {
        let dir = desktop.parent()?.join(format!("Paddock items ({owner})"));
        Some(Shelf { desktop, dir, own, rename })
    }

    pub fn folder(&self) -> &Path {
        &self.dir
    }

    /// Whether this is a file or folder directly on the user's own desktop, and not our own.
    pub fn takes(&self, target: &str) -> bool {
        let p = Path::new(target);
        let ours = || self.own.iter().any(|o| o.ancestors().any(|a| same_path(&text(a), target)));
        is_in(p, &self.desktop) && fs::symlink_metadata(p).is_ok() && !ours()
    }

    /// Links to items that are still on the desktop.
    pub fn on_desktop(&self, s: &Settings) -> Vec<String> {
        once(s.items().filter(|i| i.home.is_none() && self.takes(&i.target)).map(|i| i.target.clone()))
    }

    fn move_file(&self, from: &str, to: &str) -> Result<(), Why> {
        (self.rename)(Path::new(from), Path::new(to)).map_err(why)
    }

    fn make_dir(&self) -> Result<(), Why> {
        fs::create_dir_all(&self.dir).map_err(why)
    }

    /// An item dragged in from our own folder must find its way back as well.
    fn adopt(&self, s: &mut Settings) {
        let strays: Vec<String> = s.items().filter(|i| i.home.is_none() && is_in(Path::new(&i.target), &self.dir)).map(|i| i.target.clone()).collect();
        for t in strays {
            let known = s.items().find(|i| i.home.is_some() && same_path(&i.target, &t)).and_then(|i| i.home.clone());
            let home = known.unwrap_or_else(|| text(&self.desktop.join(Path::new(&t).file_name().unwrap_or_default())));
            repoint(s, &t, &t, Some((&home, born(Path::new(&t)))));
        }
    }

    /// Moves desktop items that are in a fence into our folder.
    pub fn take(&self, s: &mut Settings, targets: &[String], save: Save) -> Failed {
        self.adopt(s);
        let (mut plan, mut planned, mut failed) = (Vec::new(), Vec::new(), Failed::new());
        for t in targets.iter().filter(|t| self.takes(t)) {
            let from = Path::new(t);
            let name = from.file_name().unwrap_or_default().to_string_lossy();
            let Some(to) = free(&self.dir, &name, from.is_dir(), &planned) else {
                failed.push(Stuck::new(t, Why::Other("its name is taken".into())));
                continue;
            };
            // Without an item on record nothing would bring the file back.
            if repoint(s, t, &to, Some((t, born(from)))) {
                planned.push(to.clone());
                plan.push((t.clone(), to));
            }
        }
        if plan.is_empty() {
            return failed;
        }
        let ready = if save(s) { self.make_dir() } else { Err(Why::NotSaved) };
        let before = failed.len();
        for (from, to) in plan {
            if let Err(why) = ready.clone().and_then(|_| self.move_file(&from, &to)) {
                repoint(s, &to, &from, None);
                failed.push(Stuck::new(from, why));
            }
        }
        if failed.len() > before {
            save(s);
        }
        self.tidy(&self.dir);
        failed
    }

    /// Moves items back to the desktop. The record stays, so the next start can take them again.
    pub fn put_back(&self, s: &mut Settings, stored: &[String], save: Save) -> Failed {
        let (mut plan, mut planned, mut changed, mut failed) = (Vec::new(), Vec::new(), false, Failed::new());
        for t in stored.iter().filter(|t| !gone(Path::new(t))) {
            let Some((home, was)) = find(s, t).and_then(|i| Some((i.home?, i.born))) else { continue };
            let from = Path::new(t);
            let name = Path::new(&home).file_name().unwrap_or_default().to_string_lossy();
            // The desktop itself may have moved since, for example into OneDrive.
            let Some(to) = free(&self.desktop, &name, from.is_dir(), &planned) else {
                failed.push(Stuck::new(t, Why::Other("its name is taken".into())));
                continue;
            };
            planned.push(to.clone());
            let now = born(from);
            if to != home || now != was {
                repoint(s, t, t, Some((&to, now)));
                changed = true;
            }
            plan.push((t.clone(), home, to));
        }
        // Without the new name on record, the next start would look for the wrong file.
        let saved = !changed || save(s);
        let mut late = false;
        for (from, home, to) in plan {
            let moved = if to != home && !saved { Err(Why::NotSaved) } else { self.move_file(&from, &to) };
            match moved {
                Ok(()) => {
                    // Windows gives a file the creation time of one that had its name seconds ago.
                    let now = born(Path::new(&to));
                    if find(s, &from).is_some_and(|i| i.born != now) {
                        repoint(s, &from, &from, Some((&to, now)));
                        late = true;
                    }
                    self.tidy(Path::new(&from).parent().unwrap_or(&self.dir));
                }
                Err(why) => {
                    repoint(s, &from, &from, Some((&home, born(Path::new(&from)))));
                    failed.push(Stuck::new(from, why));
                }
            }
        }
        if late {
            save(s);
        }
        failed
    }

    /// Moves items back and forgets them: what is left are plain links to the desktop.
    pub fn release(&self, s: &mut Settings, stored: &[String], save: Save) -> Failed {
        let failed = self.put_back(s, stored, save);
        for t in stored.iter().filter(|t| gone(Path::new(t))) {
            if let Some(home) = find(s, t).and_then(|i| i.home) {
                repoint(s, t, &home, None);
            }
        }
        save(s);
        failed
    }

    /// Everything back to the desktop, on record or not. For exit.
    pub fn clear(&self, s: &mut Settings, save: Save) -> Failed {
        let mut failed = self.put_back(s, &stored(s), save);
        failed.extend(self.sweep(s).1);
        failed
    }

    /// Brings disk and record together after the last run, however it ended. Also says how many
    /// items without a record went to the desktop.
    pub fn start(&self, s: &mut Settings, save: Save) -> (usize, Failed) {
        self.adopt(s);
        let all = stored(s);
        let mut failed = Failed::new();
        if s.move_items {
            for t in all.into_iter().filter(|t| gone(Path::new(t))) {
                failed.extend(self.take_again(s, &t, save));
            }
        } else if !all.is_empty() {
            failed = self.release(s, &all, save);
        }
        let (moved, more) = self.sweep(s);
        failed.extend(more);
        (moved, failed)
    }

    fn take_again(&self, s: &mut Settings, t: &str, save: Save) -> Option<Stuck> {
        let item = find(s, t)?;
        let home = item.home?;
        let name = Path::new(&home).file_name()?.to_string_lossy().into_owned();
        // The desktop may have moved while we were not running.
        let places = [home.clone(), text(&self.desktop.join(&name))];
        let from = places.iter().find(|p| born(Path::new(p)).is_some_and(|b| item.born.is_none_or(|i| i == b)));
        let Some(from) = from else {
            // Another file has the name now: show it, but it is not ours to move.
            if !absent(Path::new(&home)) {
                repoint(s, t, &home, None);
                save(s);
            }
            return None;
        };
        let mut to = t.to_string();
        let mut moved = self.make_dir();
        if !is_in(Path::new(t), &self.dir) || from != &home {
            to = free(&self.dir, &name, Path::new(from).is_dir(), &stored(s))?;
            repoint(s, t, &to, Some((from, item.born)));
            if !save(s) {
                moved = Err(Why::NotSaved);
            }
        }
        let why = moved.and_then(|_| self.move_file(from, &to)).err()?;
        repoint(s, &to, from, None);
        save(s);
        Some(Stuck::new(from, why))
    }

    /// Whatever is in our folder without a record goes to the desktop: a copy saved next to an
    /// item, or items whose record was lost. Says how many did.
    fn sweep(&self, s: &Settings) -> (usize, Failed) {
        let (mut moved, mut failed) = (0, Failed::new());
        for e in fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let (path, name) = (e.path(), e.file_name().to_string_lossy().into_owned());
            // Windows' own note about the folder, and Office's about an open document.
            let note = name.eq_ignore_ascii_case("desktop.ini") || name.starts_with("~$");
            if note || find(s, &text(&path)).is_some() {
                continue;
            }
            let to = free(&self.desktop, &name, path.is_dir(), &[]).ok_or(Why::Other("its name is taken".into()));
            match to.and_then(|to| (self.rename)(&path, Path::new(&to)).map_err(why)) {
                Ok(()) => moved += 1,
                Err(why) => failed.push(Stuck::new(path, why)),
            }
        }
        self.tidy(&self.dir);
        (moved, failed)
    }

    /// Removes a folder of ours if nothing is in it.
    fn tidy(&self, dir: &Path) {
        let ours = dir.file_name().is_some_and(|n| n.to_string_lossy().starts_with("Paddock items"));
        if ours && fs::read_dir(dir).is_ok_and(|mut d| d.next().is_none()) {
            // OneDrive marks folders read-only, and Windows then refuses to remove them.
            if let Ok(mut p) = fs::metadata(dir).map(|m| m.permissions()) {
                #[allow(clippy::permissions_set_readonly_false)]
                p.set_readonly(false);
                let _ = fs::set_permissions(dir, p);
            }
            let _ = fs::remove_dir(dir);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Fence, Placement};

    fn rename(a: &Path, b: &Path) -> io::Result<()> {
        if a.to_string_lossy().contains("busy") {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        if gone(b) { fs::rename(a, b) } else { Err(io::ErrorKind::AlreadyExists.into()) }
    }

    struct Test {
        _t: tempfile::TempDir,
        desk: PathBuf,
        shelf: Shelf,
        s: Settings,
        /// What a crash would leave on disk.
        saved: Vec<Settings>,
        can_save: bool,
    }

    impl Test {
        fn new() -> Test {
            let t = tempfile::tempdir().unwrap();
            let desk = t.path().join("Επιφάνεια εργασίας");
            fs::create_dir(&desk).unwrap();
            let shelf = Shelf::new(desk.clone(), "PC", vec![], rename).unwrap();
            let s = Settings { fences: vec![fence(1), fence(2)], ..Default::default() };
            Test { _t: t, desk, shelf, s, saved: vec![], can_save: true }
        }

        fn file(&self, name: &str, content: &str) -> String {
            fs::write(self.desk.join(name), content).unwrap();
            text(&self.desk.join(name))
        }

        fn link(&mut self, fence: usize, target: &str) {
            self.s.fences[fence].kind.add_item(ItemRef::link(target.into(), "x".into()));
        }

        fn run(&mut self, f: impl FnOnce(&Shelf, &mut Settings, Save) -> Failed) -> Vec<String> {
            let (saved, can) = (&mut self.saved, self.can_save);
            let failed = f(&self.shelf, &mut self.s, &mut |s| {
                if can {
                    saved.push(s.clone());
                }
                can
            });
            failed.iter().map(Stuck::name).collect()
        }

        fn take(&mut self, t: &str) -> Vec<String> {
            self.link(0, t);
            self.run(|h, s, save| h.take(s, &[t.into()], save))
        }

        fn exit(&mut self) -> Vec<String> {
            self.run(|h, s, save| h.clear(s, save))
        }

        fn start(&mut self) -> Vec<String> {
            self.run(|h, s, save| h.start(s, save).1)
        }

        fn run_lost(&mut self) -> usize {
            self.shelf.start(&mut Settings::default(), &mut |_| true).0
        }

        fn item(&self, fence: usize, i: usize) -> ItemRef {
            let FenceKind::Shortcuts { items } = &self.s.fences[fence].kind else { panic!() };
            items[i].clone()
        }

        fn desk_names(&self) -> Vec<String> {
            names(&self.desk)
        }

        fn shelf_names(&self) -> Vec<String> {
            names(&self.shelf.dir)
        }
    }

    fn set_born(p: impl AsRef<Path>, n: u64) {
        use std::os::windows::fs::FileTimesExt;
        let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(n);
        fs::File::options().write(true).open(p).unwrap().set_times(fs::FileTimes::new().set_created(time)).unwrap();
    }

    fn names(d: &Path) -> Vec<String> {
        let mut v: Vec<_> = fs::read_dir(d).map(|d| d.map(|e| e.unwrap().file_name().into_string().unwrap()).collect()).unwrap_or_default();
        v.sort();
        v
    }

    fn fence(id: u64) -> Fence {
        let placement = Placement { monitor: String::new(), x: 0, y: 0, w: 1, h: 1 };
        Fence { id, title: String::new(), placement, rolled_up: false, at_bottom: false, icon: crate::layout::ICON, style: Default::default(), kind: FenceKind::Shortcuts { items: vec![] } }
    }

    #[test]
    fn a_dropped_item_leaves_the_desktop_and_returns_at_exit() {
        let mut t = Test::new();
        let a = t.file("Τιμή.txt", "1");
        assert!(t.take(&a).is_empty());
        assert!(t.desk_names().is_empty());
        assert_eq!(fs::read_to_string(t.item(0, 0).target).unwrap(), "1");
        assert!(t.exit().is_empty());
        assert_eq!(t.desk_names(), ["Τιμή.txt"]);
        assert!(gone(&t.shelf.dir), "our empty folder is removed");
        assert!(t.start().is_empty());
        assert!(t.desk_names().is_empty());
        assert_eq!(t.shelf_names(), ["Τιμή.txt"]);
    }

    #[test]
    fn folders_move_whole() {
        let mut t = Test::new();
        let d = t.desk.join("Έργα.2026");
        fs::create_dir(&d).unwrap();
        fs::write(d.join("a"), "1").unwrap();
        t.take(&text(&d));
        assert_eq!(names(Path::new(&t.item(0, 0).target)), ["a"]);
        fs::create_dir(&d).unwrap();
        t.exit();
        assert_eq!(t.desk_names(), ["Έργα.2026", "Έργα.2026 (2)"]);
    }

    #[test]
    fn only_items_directly_on_the_own_desktop_move() {
        let mut t = Test::new();
        let elsewhere = t._t.path().join("b.txt");
        fs::write(&elsewhere, "").unwrap();
        fs::create_dir(t.desk.join("sub")).unwrap();
        let inside = text(&t.desk.join("sub").join("c.txt"));
        fs::write(&inside, "").unwrap();
        for p in [text(&elsewhere), inside, "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}".into(), text(&t.desk.join("gone"))] {
            assert!(t.take(&p).is_empty());
            assert!(stored(&t.s).is_empty(), "{p}");
        }
        assert!(t.shelf.takes(&text(&t.desk.join("sub")).to_ascii_uppercase()));
        assert!(elsewhere.exists() && t.saved.is_empty());
    }

    #[test]
    fn nothing_is_ever_overwritten() {
        let mut t = Test::new();
        let a = t.file("a.txt", "first");
        t.take(&a);
        t.file("a.txt", "second");
        t.link(1, &a);
        t.run(|h, s, save| h.take(s, std::slice::from_ref(&a), save));
        assert_eq!(t.shelf_names(), ["a (2).txt", "a.txt"]);
        t.file("a.txt", "third");
        assert!(t.exit().is_empty());
        let read = |n: &str| fs::read_to_string(t.desk.join(n)).unwrap();
        assert_eq!((read("a.txt"), read("a (2).txt"), read("a (3).txt")), ("third".into(), "first".into(), "second".into()));
        // The next start takes only the two that are ours.
        t.start();
        assert_eq!(fs::read_to_string(&a).unwrap(), "third");
        assert_eq!(t.desk_names(), ["a.txt"]);
    }

    #[test]
    fn a_crash_before_or_after_the_move_loses_nothing() {
        let mut t = Test::new();
        let a = t.file("a.txt", "1");
        t.take(&a);
        // The record from before the move, with the file already moved.
        t.s = t.saved[0].clone();
        t.start();
        assert_eq!((t.desk_names().len(), t.shelf_names().len()), (0, 1));
        // And with the file not moved yet.
        rename(Path::new(&t.item(0, 0).target), Path::new(&a)).unwrap();
        t.start();
        assert_eq!((t.desk_names().len(), t.shelf_names().len()), (0, 1));
    }

    #[test]
    fn a_new_name_is_on_record_before_the_file_has_it() {
        let mut t = Test::new();
        let a = t.file("a.txt", "ours");
        t.take(&a);
        t.file("a.txt", "theirs");
        t.exit();
        t.s = t.saved.last().unwrap().clone();
        t.start();
        assert_eq!(fs::read_to_string(&a).unwrap(), "theirs");
        assert_eq!(fs::read_to_string(t.item(0, 0).target).unwrap(), "ours");
    }

    #[test]
    fn without_a_saved_record_nothing_moves() {
        let mut t = Test::new();
        let a = t.file("a.txt", "1");
        t.can_save = false;
        assert_eq!(t.take(&a), ["a.txt"]);
        assert_eq!((t.desk_names(), t.item(0, 0)), (vec!["a.txt".into()], ItemRef::link(a.clone(), "x".into())));
        t.can_save = true;
        t.run(|h, s, save| h.take(s, std::slice::from_ref(&a), save));
        t.can_save = false;
        assert!(t.exit().is_empty(), "the same name needs no new record");
        t.can_save = true;
        t.start();
        t.file("a.txt", "theirs");
        t.can_save = false;
        assert_eq!(t.exit(), ["a.txt"]);
        assert_eq!(t.item(0, 0).home, Some(a));
    }

    #[test]
    fn an_item_in_use_stays_and_is_named() {
        let mut t = Test::new();
        let a = t.file("busy.txt", "1");
        assert_eq!(t.take(&a), ["busy.txt"]);
        assert_eq!(t.item(0, 0), ItemRef::link(a.clone(), "x".into()));
        assert_eq!(t.saved.last().unwrap(), &t.s);
        // Taken earlier, in use now.
        let inside = text(&t.shelf.dir.join("busy.txt"));
        fs::create_dir_all(&t.shelf.dir).unwrap();
        fs::rename(&a, &inside).unwrap();
        repoint(&mut t.s, &a, &inside, Some((&a, None)));
        assert_eq!(t.run(|h, s, save| h.release(s, &stored(s), save)), ["busy.txt"]);
        assert_eq!(t.item(0, 0).home, Some(a));
        assert_eq!(t.shelf_names(), ["busy.txt"]);
    }

    #[test]
    fn one_that_cannot_be_taken_again_becomes_a_link() {
        let mut t = Test::new();
        let a = t.file("busy.txt", "1");
        t.link(0, &a);
        let stored = text(&t.shelf.dir.join("busy.txt"));
        repoint(&mut t.s, &a, &stored, Some((&a, None)));
        assert_eq!(t.start(), ["busy.txt"]);
        assert_eq!(t.item(0, 0), ItemRef::link(a, "x".into()));
    }

    #[test]
    fn links_in_other_fences_follow() {
        let mut t = Test::new();
        let a = t.file("a.txt", "1");
        t.link(1, &a);
        t.take(&a);
        assert_eq!(t.item(0, 0), t.item(1, 0));
        assert_eq!(stored(&t.s).len(), 1);
        t.run(|h, s, save| h.release(s, &stored(s), save));
        assert_eq!((t.item(0, 0), t.item(1, 0)), (ItemRef::link(a.clone(), "x".into()), ItemRef::link(a, "x".into())));
    }

    #[test]
    fn switched_off_everything_goes_back_at_start() {
        let mut t = Test::new();
        let a = t.file("a.txt", "1");
        t.take(&a);
        t.s.move_items = false;
        t.start();
        assert_eq!((t.desk_names(), t.item(0, 0).home), (vec!["a.txt".into()], None));
        assert_eq!(t.shelf.on_desktop(&t.s), [a]);
    }

    #[test]
    fn an_item_deleted_meanwhile_is_no_failure() {
        let mut t = Test::new();
        let a = t.file("a.txt", "1");
        t.take(&a);
        fs::remove_file(t.item(0, 0).target).unwrap();
        assert!(t.exit().is_empty() && t.start().is_empty());
        assert!(t.run(|h, s, save| h.release(s, &stored(s), save)).is_empty());
    }

    #[test]
    fn a_moved_desktop_gets_its_items() {
        let mut t = Test::new();
        let a = t.file("a.txt", "1");
        t.take(&a);
        let new = t._t.path().join("OneDrive desktop");
        fs::create_dir(&new).unwrap();
        t.shelf = Shelf::new(new.clone(), "PC", vec![], rename).unwrap();
        assert!(t.exit().is_empty());
        assert_eq!(names(&new), ["a.txt"]);
        assert_eq!(t.item(0, 0).home, Some(text(&new.join("a.txt"))));
    }

    #[test]
    fn a_link_into_our_folder_brings_the_file_back_too() {
        let mut t = Test::new();
        let a = t.file("a.txt", "1");
        t.take(&a);
        let stored = t.item(0, 0).target;
        t.link(1, &stored);
        t.run(|h, s, save| h.take(s, std::slice::from_ref(&stored), save));
        assert_eq!(t.item(1, 0).home, Some(a.clone()));
        t.s.fences.remove(0);
        assert!(t.exit().is_empty());
        assert_eq!(t.desk_names(), ["a.txt"]);
        // Even when no other item knows where it came from.
        t.start();
        repoint(&mut t.s, &stored, &stored, None);
        t.start();
        assert_eq!(t.item(0, 0).home, Some(a));
    }

    #[test]
    fn a_copy_saved_next_to_an_item_goes_to_the_desktop() {
        let mut t = Test::new();
        let a = t.file("a.txt", "1");
        t.take(&a);
        fs::write(t.shelf.dir.join("a v2.txt"), "2").unwrap();
        fs::write(t.shelf.dir.join("~$a.docx"), "").unwrap();
        assert!(t.exit().is_empty());
        assert_eq!(t.desk_names(), ["a v2.txt", "a.txt"]);
    }

    #[test]
    fn a_copy_that_is_still_open_is_named_and_returns_later() {
        let mut t = Test::new();
        let a = t.file("a.txt", "1");
        t.take(&a);
        fs::write(t.shelf.dir.join("busy copy.txt"), "2").unwrap();
        assert_eq!(t.exit(), ["busy copy.txt"]);
        t.shelf.rename = |a, b| if gone(b) { fs::rename(a, b) } else { Err(io::ErrorKind::AlreadyExists.into()) };
        t.start();
        assert_eq!((t.desk_names(), t.shelf_names()), (vec!["busy copy.txt".to_string()], vec!["a.txt".to_string()]));
    }

    #[test]
    fn older_settings_bring_everything_back() {
        let mut t = Test::new();
        let older = t.s.clone();
        let a = t.file("a.txt", "1");
        t.take(&a);
        t.s = older;
        t.start();
        assert_eq!(t.desk_names(), ["a.txt"]);
    }

    #[test]
    fn similar_names_are_different_files() {
        for (x, y) in [("straße.txt", "strasse.txt"), ("λόγος", "λόγοσ"), ("5µm", "5μm"), ("λόγος", "ΛΌΓΟΣ")] {
            for together in [false, true] {
                let mut t = Test::new();
                let both = [t.file(x, "x"), t.file(y, "y")];
                both.iter().for_each(|f| t.link(0, f));
                if together {
                    t.run(|h, s, save| h.take(s, &both, save));
                } else {
                    both.iter().for_each(|f| assert!(t.run(|h, s, save| h.take(s, std::slice::from_ref(f), save)).is_empty()));
                }
                assert_eq!((t.shelf_names().len(), stored(&t.s).len()), (2, 2), "{x} {y} {together}");
                assert_eq!(fs::read_to_string(t.item(0, 1).target).unwrap(), "y");
                t.exit();
                assert_eq!(t.desk_names().len(), 2, "{x} {y} {together}");
            }
        }
    }

    #[test]
    fn another_file_with_the_old_name_is_left_alone() {
        let mut t = Test::new();
        let a = t.file("a.txt", "old");
        t.take(&a);
        fs::remove_file(t.item(0, 0).target).unwrap();
        t.exit();
        t.file("a.txt", "new");
        set_born(&a, 1);
        t.start();
        assert_eq!(t.desk_names(), ["a.txt"]);
        assert_eq!(t.item(0, 0), ItemRef::link(a, "x".into()));
    }

    #[test]
    fn a_file_replaced_by_its_program_is_still_ours() {
        let mut t = Test::new();
        let a = t.file("a.txt", "1");
        t.take(&a);
        // Saved in the fence by a program that makes a new file.
        let stored = t.item(0, 0).target;
        fs::remove_file(&stored).unwrap();
        fs::write(&stored, "2").unwrap();
        set_born(&stored, 7);
        t.exit();
        t.s = t.saved.last().unwrap().clone();
        t.start();
        assert_eq!((t.desk_names().len(), t.shelf_names()), (0, vec!["a.txt".to_string()]));
    }

    #[test]
    fn a_drive_that_is_off_is_not_a_deleted_file() {
        let mut t = Test::new();
        let drive = ('D'..='Z').rev().map(|c| format!(r"{c}:\")).find(|d| !Path::new(d).exists()).unwrap();
        let (target, home) = (format!(r"{drive}Paddock items (PC)\a.txt"), format!(r"{drive}Desktop\a.txt"));
        t.link(0, &target);
        repoint(&mut t.s, &target, &target, Some((&home, None)));
        assert_eq!(t.run(|h, s, save| h.release(s, &stored(s), save)), ["a.txt"]);
        assert_eq!(t.item(0, 0).home, Some(home));
    }

    #[test]
    fn a_folder_that_was_out_of_reach_is_emptied_later() {
        let mut t = Test::new();
        let a = t.file("a.txt", "1");
        t.take(&a);
        let off = t._t.path().join("off");
        fs::rename(&t.shelf.dir, &off).unwrap();
        t.run(|h, s, save| h.release(s, &stored(s), save));
        fs::rename(&off, &t.shelf.dir).unwrap();
        t.start();
        assert_eq!(t.desk_names(), ["a.txt"]);
    }

    #[test]
    fn after_the_desktop_moved_the_new_folder_is_used() {
        for while_running in [true, false] {
            let mut t = Test::new();
            let a = t.file("a.txt", "1");
            t.take(&a);
            let (old, new) = (t.shelf.dir.clone(), t._t.path().join("OneDrive").join("Desktop"));
            fs::create_dir_all(&new).unwrap();
            if !while_running {
                t.exit();
                fs::rename(&a, new.join("a.txt")).unwrap();
            }
            t.shelf = Shelf::new(new.clone(), "PC", vec![], rename).unwrap();
            if while_running {
                t.exit();
            }
            assert!(t.start().is_empty());
            assert_eq!((names(&old), t.shelf_names()), (vec![], vec!["a.txt".to_string()]), "{while_running}");
            assert_eq!(t.saved.last().unwrap(), &t.s);
            t.exit();
            assert_eq!(names(&new), ["a.txt"]);
        }
    }

    #[test]
    fn our_own_program_and_settings_are_never_moved() {
        let mut t = Test::new();
        let (exe, tools) = (t.file("paddock.exe", ""), t.desk.join("tools"));
        fs::create_dir(&tools).unwrap();
        t.shelf.own = vec![exe.clone().into(), tools.join("home")];
        for p in [exe, text(&tools)] {
            assert!(!t.shelf.takes(&p) && !t.shelf.takes(&p.to_ascii_uppercase()));
            assert!(t.take(&p).is_empty());
        }
        assert_eq!(t.desk_names().len(), 2);
    }

    #[test]
    fn computers_that_share_a_desktop_keep_apart() {
        let mut t = Test::new();
        let a = t.file("a.txt", "1");
        t.take(&a);
        let other = Shelf::new(t.desk.clone(), "Laptop", vec![], rename).unwrap();
        let (moved, failed) = other.start(&mut Settings::default(), &mut |_| true);
        assert!(moved == 0 && failed.is_empty());
        assert_eq!((t.desk_names().len(), t.shelf_names().len()), (0, 1));
    }

    #[test]
    fn the_same_file_twice_in_one_drop_is_no_failure() {
        let mut t = Test::new();
        let a = t.file("a.txt", "1");
        t.link(0, &a);
        assert!(t.run(|h, s, save| h.take(s, &[a.clone(), a.clone()], save)).is_empty());
        assert_eq!(t.shelf_names(), ["a.txt"]);
    }

    #[test]
    fn reasons_and_folders_are_the_real_ones() {
        assert_eq!(why(io::Error::from_raw_os_error(32)), Why::InUse);
        assert_eq!(why(io::Error::from_raw_os_error(17)), Why::OtherDrive);
        assert_eq!(why(io::Error::from_raw_os_error(0x8007_0011_u32 as i32)), Why::OtherDrive);
        let f = [Stuck::new(r"D:\old\a.txt", Why::OtherDrive), Stuck::new(r"D:\old\b.txt", Why::NotSaved)];
        assert_eq!(describe(&f), "a.txt: your desktop is now on another drive\nb.txt: Paddock could not save its settings");
        assert_eq!(folders(&f), r"D:\old");
        assert!(describe(&vec![f[0].clone(); 10]).ends_with("and 2 more"));
    }

    #[test]
    fn a_lost_record_brings_everything_back() {
        let mut t = Test::new();
        for n in ["a.txt", "b.txt"] {
            let f = t.file(n, "ours");
            t.take(&f);
        }
        t.file("a.txt", "theirs");
        assert_eq!(t.run_lost(), 2);
        assert_eq!(t.desk_names(), ["a (2).txt", "a.txt", "b.txt"]);
        assert!(gone(&t.shelf.dir));
        assert_eq!(t.run_lost(), 0);
    }
}
