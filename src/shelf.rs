//! Moves desktop items into a folder of our own while they are in a fence, and back.
//!
//! The settings are the record. They are saved before a file moves, so after a crash the record
//! and the disk together say where every file is. Files are only ever renamed, never replaced.

use crate::model::{FenceKind, ItemRef, Settings};
use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const FOLDER: &str = "Paddock items";

pub struct Shelf {
    desktop: PathBuf,
    /// Where the items are while they are in a fence.
    dir: PathBuf,
    /// Must fail if the new name is taken or on another drive.
    rename: fn(&Path, &Path) -> io::Result<()>,
}

type Save<'a> = &'a mut dyn FnMut(&Settings) -> bool;
/// Names of the items that stayed where they were.
pub type Failed = Vec<String>;

/// Only a definite "not there" counts.
fn gone(p: &Path) -> bool {
    fs::symlink_metadata(p).is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
}

/// Upper case, because Greek has two lower-case sigmas.
fn key(p: &str) -> String {
    p.to_uppercase()
}

fn text(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// `name` in `dir`, or `name (2)` and so on if that is taken on disk or in `planned`.
fn free(dir: &Path, name: &str, is_dir: bool, planned: &HashSet<String>) -> PathBuf {
    let (stem, ending) = match name.rfind('.') {
        Some(dot) if dot > 0 && !is_dir => name.split_at(dot),
        _ => (name, ""),
    };
    let names = std::iter::once(name.to_string()).chain((2..).map(|n| format!("{stem} ({n}){ending}")));
    names.map(|n| dir.join(n)).find(|p| gone(p) && !planned.contains(&key(&text(p)))).expect("some number is free")
}

fn all_items(s: &mut Settings) -> impl Iterator<Item = &mut ItemRef> {
    s.fences.iter_mut().flat_map(|f| match &mut f.kind {
        FenceKind::Shortcuts { items } => items.as_mut_slice(),
        FenceKind::Portal { .. } => &mut [],
    })
}

fn home_of(s: &Settings, stored: &str) -> Option<String> {
    s.items().find(|i| i.target == stored)?.home.clone()
}

/// Every link to `from` follows it, in whichever fence it is.
fn repoint(s: &mut Settings, from: &str, to: &str, home: Option<&str>) {
    let from = key(from);
    for i in all_items(s).filter(|i| key(&i.target) == from) {
        i.target = to.into();
        i.home = home.map(Into::into);
    }
}

impl Shelf {
    /// None if the desktop has no folder around it.
    pub fn new(desktop: PathBuf, rename: fn(&Path, &Path) -> io::Result<()>) -> Option<Shelf> {
        let dir = desktop.parent()?.join(FOLDER);
        Some(Shelf { desktop, dir, rename })
    }

    pub fn folder(&self) -> &Path {
        &self.dir
    }

    /// Whether this is a file or folder directly on the user's own desktop.
    pub fn takes(&self, target: &str) -> bool {
        let p = Path::new(target);
        p.parent().is_some_and(|d| key(&text(d)) == key(&text(&self.desktop))) && !gone(p)
    }

    /// Links to items that are still on the desktop.
    pub fn on_desktop(&self, s: &Settings) -> Vec<String> {
        let mut seen = HashSet::new();
        let links = s.items().filter(|i| i.home.is_none() && self.takes(&i.target));
        links.filter(|i| seen.insert(key(&i.target))).map(|i| i.target.clone()).collect()
    }

    /// What is in our folder, once each.
    pub fn stored(&self, s: &Settings) -> Vec<String> {
        let mut seen = HashSet::new();
        s.items().filter(|i| i.home.is_some() && seen.insert(key(&i.target))).map(|i| i.target.clone()).collect()
    }

    /// An item dragged in from our own folder must find its way back as well.
    fn adopt(&self, s: &mut Settings) {
        let ours = key(&text(&self.dir));
        let inside = |t: &str| Path::new(t).parent().is_some_and(|d| key(&text(d)) == ours);
        let strays: Vec<String> = s.items().filter(|i| i.home.is_none() && inside(&i.target)).map(|i| i.target.clone()).collect();
        for t in strays {
            let known = s.items().find(|i| i.home.is_some() && key(&i.target) == key(&t)).and_then(|i| i.home.clone());
            let home = known.unwrap_or_else(|| text(&self.desktop.join(Path::new(&t).file_name().unwrap_or_default())));
            repoint(s, &t, &t, Some(&home));
        }
    }

    /// Moves desktop items that are in a fence into our folder.
    pub fn take(&self, s: &mut Settings, targets: &[String], save: Save) -> Failed {
        self.adopt(s);
        let (mut plan, mut planned) = (Vec::new(), HashSet::new());
        for t in targets.iter().filter(|t| self.takes(t)) {
            let from = Path::new(t);
            let Some(name) = from.file_name() else { continue };
            let to = text(&free(&self.dir, &name.to_string_lossy(), from.is_dir(), &planned));
            planned.insert(key(&to));
            repoint(s, t, &to, Some(t));
            plan.push((t.clone(), to));
        }
        if plan.is_empty() {
            return Vec::new();
        }
        let ready = save(s) && fs::create_dir_all(&self.dir).is_ok();
        let mut failed = Vec::new();
        for (from, to) in plan {
            if !ready || (self.rename)(Path::new(&from), Path::new(&to)).is_err() {
                repoint(s, &to, &from, None);
                failed.push(from);
            }
        }
        if !failed.is_empty() {
            save(s);
        }
        self.names(&failed)
    }

    /// Moves items back to the desktop. The record stays, so the next start can take them again.
    pub fn put_back(&self, s: &mut Settings, stored: &[String], save: Save) -> Failed {
        let (mut plan, mut planned, mut renamed) = (Vec::new(), HashSet::new(), false);
        for t in stored.iter().filter(|t| !gone(Path::new(t))) {
            let Some(home) = home_of(s, t) else { continue };
            let Some(name) = Path::new(&home).file_name() else { continue };
            // The desktop itself may have moved since, for example into OneDrive.
            let to = text(&free(&self.desktop, &name.to_string_lossy(), Path::new(t).is_dir(), &planned));
            planned.insert(key(&to));
            if to != home {
                repoint(s, t, t, Some(&to));
                renamed = true;
            }
            plan.push((t.clone(), home, to));
        }
        // Without the new name on record, the next start would take someone else's file.
        let saved = !renamed || save(s);
        let mut failed = Vec::new();
        for (from, home, to) in plan {
            if (to != home && !saved) || (self.rename)(Path::new(&from), Path::new(&to)).is_err() {
                repoint(s, &from, &from, Some(&home));
                failed.push(from);
            }
        }
        self.tidy();
        self.names(&failed)
    }

    /// Moves items back and forgets them: what is left are plain links to the desktop.
    pub fn release(&self, s: &mut Settings, stored: &[String], save: Save) -> Failed {
        let failed = self.put_back(s, stored, save);
        for t in stored.iter().filter(|t| gone(Path::new(t))) {
            if let Some(home) = home_of(s, t) {
                repoint(s, t, &home, None);
            }
        }
        save(s);
        failed
    }

    /// Brings disk and record together after the last run, however it ended.
    pub fn start(&self, s: &mut Settings, save: Save) -> Failed {
        self.adopt(s);
        let stored = self.stored(s);
        if !s.move_items {
            return if stored.is_empty() { Vec::new() } else { self.release(s, &stored, save) };
        }
        let mut failed = Vec::new();
        for t in stored.into_iter().filter(|t| gone(Path::new(t))) {
            let Some(home) = home_of(s, &t) else { continue };
            if gone(Path::new(&home)) {
                continue;
            }
            if fs::create_dir_all(&self.dir).is_err() || (self.rename)(Path::new(&home), Path::new(&t)).is_err() {
                repoint(s, &t, &home, None);
                failed.push(home);
            }
        }
        if !failed.is_empty() {
            save(s);
        }
        self.names(&failed)
    }

    /// For when the record is lost: everything in our folder goes back. Says how many did.
    pub fn rescue(&self) -> usize {
        let Ok(entries) = fs::read_dir(&self.dir) else { return 0 };
        let names: Vec<_> = entries.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        let back = |n: &String| {
            let from = self.dir.join(n);
            let to = free(&self.desktop, n, from.is_dir(), &HashSet::new());
            !n.eq_ignore_ascii_case("desktop.ini") && (self.rename)(&from, &to).is_ok()
        };
        let moved = names.iter().filter(|n| back(n)).count();
        self.tidy();
        moved
    }

    /// Removes our folder if nothing is in it.
    fn tidy(&self) {
        if fs::read_dir(&self.dir).is_ok_and(|mut d| d.next().is_none()) {
            // OneDrive marks folders read-only, and Windows then refuses to remove them.
            if let Ok(mut p) = fs::metadata(&self.dir).map(|m| m.permissions()) {
                #[allow(clippy::permissions_set_readonly_false)]
                p.set_readonly(false);
                let _ = fs::set_permissions(&self.dir, p);
            }
            let _ = fs::remove_dir(&self.dir);
        }
    }

    fn names(&self, paths: &[String]) -> Failed {
        paths.iter().map(|p| Path::new(p).file_name().unwrap_or_default().to_string_lossy().into_owned()).collect()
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
            let shelf = Shelf::new(desk.clone(), rename).unwrap();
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

        fn run(&mut self, f: impl FnOnce(&Shelf, &mut Settings, Save) -> Failed) -> Failed {
            let (saved, can) = (&mut self.saved, self.can_save);
            f(&self.shelf, &mut self.s, &mut |s| {
                if can {
                    saved.push(s.clone());
                }
                can
            })
        }

        fn take(&mut self, t: &str) -> Failed {
            self.link(0, t);
            self.run(|h, s, save| h.take(s, &[t.into()], save))
        }

        fn exit(&mut self) -> Failed {
            self.run(|h, s, save| h.put_back(s, &h.stored(s), save))
        }

        fn start(&mut self) -> Failed {
            self.run(|h, s, save| h.start(s, save))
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

    fn names(d: &Path) -> Vec<String> {
        let mut v: Vec<_> = fs::read_dir(d).map(|d| d.map(|e| e.unwrap().file_name().into_string().unwrap()).collect()).unwrap_or_default();
        v.sort();
        v
    }

    fn fence(id: u64) -> Fence {
        let placement = Placement { monitor: String::new(), x: 0, y: 0, w: 1, h: 1 };
        Fence { id, title: String::new(), placement, rolled_up: false, kind: FenceKind::Shortcuts { items: vec![] } }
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
            assert!(t.shelf.stored(&t.s).is_empty(), "{p}");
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
        let stored = text(&t.shelf.dir.join("busy.txt"));
        fs::create_dir_all(&t.shelf.dir).unwrap();
        fs::rename(&a, &stored).unwrap();
        repoint(&mut t.s, &a, &stored, Some(&a));
        assert_eq!(t.run(|h, s, save| h.release(s, &h.stored(s), save)), ["busy.txt"]);
        assert_eq!(t.item(0, 0).home, Some(a));
        assert_eq!(t.shelf_names(), ["busy.txt"]);
    }

    #[test]
    fn one_that_cannot_be_taken_again_becomes_a_link() {
        let mut t = Test::new();
        let a = t.file("busy.txt", "1");
        t.link(0, &a);
        let stored = text(&t.shelf.dir.join("busy.txt"));
        repoint(&mut t.s, &a, &stored, Some(&a));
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
        assert_eq!(t.shelf.stored(&t.s).len(), 1);
        t.run(|h, s, save| h.release(s, &h.stored(s), save));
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
        assert!(t.run(|h, s, save| h.release(s, &h.stored(s), save)).is_empty());
    }

    #[test]
    fn a_moved_desktop_gets_its_items() {
        let mut t = Test::new();
        let a = t.file("a.txt", "1");
        t.take(&a);
        let new = t._t.path().join("OneDrive desktop");
        fs::create_dir(&new).unwrap();
        t.shelf = Shelf::new(new.clone(), rename).unwrap();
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
    fn a_lost_record_brings_everything_back() {
        let mut t = Test::new();
        for n in ["a.txt", "b.txt"] {
            let f = t.file(n, "ours");
            t.take(&f);
        }
        t.file("a.txt", "theirs");
        assert_eq!(t.shelf.rescue(), 2);
        assert_eq!(t.desk_names(), ["a (2).txt", "a.txt", "b.txt"]);
        assert!(gone(&t.shelf.dir));
        assert_eq!(t.shelf.rescue(), 0);
    }
}
