//! Portal fences: which folder is showing, and in what order its contents appear.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use windows::Win32::UI::Shell::StrCmpLogicalW;
use windows::core::HSTRING;

const HIDDEN: u32 = 0x2;
const SYSTEM: u32 = 0x4;

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub name: String,
    pub is_dir: bool,
    pub attributes: u32,
    /// See `stamp`.
    pub stamp: u64,
}

/// Changes when a file that brings its own icon is written. 0 for all others: they look the same
/// whatever is in them.
pub fn stamp(name: &str, written: u64, size: u64) -> u64 {
    const OWN_ICON: [&str; 8] = ["exe", "lnk", "url", "ico", "scr", "cur", "ani", "com"];
    match name.rsplit_once('.') {
        Some((_, end)) if OWN_ICON.iter().any(|e| e.eq_ignore_ascii_case(end)) => (written.rotate_left(20) ^ size).max(1),
        _ => 0,
    }
}

/// The files that need a new icon.
pub fn rewritten(before: &[Entry], now: &[Entry]) -> Vec<String> {
    let known: HashMap<&str, u64> = before.iter().filter(|e| e.stamp != 0).map(|e| (e.name.as_str(), e.stamp)).collect();
    now.iter().filter(|e| known.get(e.name.as_str()).is_some_and(|s| *s != e.stamp)).map(|e| e.name.clone()).collect()
}

/// Drops hidden and system items; folders first; "file2" before "file10", as in Explorer.
pub fn sort_entries(v: &mut Vec<Entry>) {
    v.retain(|e| e.attributes & (HIDDEN | SYSTEM) == 0);
    // Convert the names once, not on every comparison.
    let mut keyed: Vec<_> = v.drain(..).map(|e| (HSTRING::from(&e.name), e)).collect();
    keyed.sort_by(|(an, a), (bn, b)| {
        b.is_dir.cmp(&a.is_dir).then_with(|| unsafe { StrCmpLogicalW(an, bn) }.cmp(&0))
    });
    v.extend(keyed.into_iter().map(|(_, e)| e));
}

/// The name to show: like Explorer, without the ending of a shortcut.
pub fn display_name(name: &str) -> &str {
    match name.rsplit_once('.') {
        Some((stem, end)) if !stem.is_empty() && ["lnk", "url"].iter().any(|e| e.eq_ignore_ascii_case(end)) => stem,
        _ => name,
    }
}

/// The folder a portal shows. Each change gets a new generation, so a slow listing that
/// arrives late can be recognised and dropped.
#[derive(Debug)]
pub struct PortalNav {
    root: PathBuf,
    current: PathBuf,
    generation: u64,
}

impl PortalNav {
    pub fn new(root: PathBuf) -> Self {
        PortalNav { current: root.clone(), root, generation: 0 }
    }

    pub fn current(&self) -> &Path {
        &self.current
    }

    pub fn at_root(&self) -> bool {
        self.current == self.root
    }

    pub fn enter(&mut self, name: &str) -> u64 {
        self.current.push(name);
        self.refresh()
    }

    /// None at the root.
    pub fn back(&mut self) -> Option<u64> {
        if self.at_root() {
            return None;
        }
        self.current.pop();
        Some(self.refresh())
    }

    pub fn refresh(&mut self) -> u64 {
        // One count for all portals: a new one can get the id of one deleted while it was loading.
        static LAST: AtomicU64 = AtomicU64::new(0);
        self.generation = LAST.fetch_add(1, Ordering::Relaxed) + 1;
        self.generation
    }

    pub fn accepts(&self, generation: u64) -> bool {
        generation == self.generation
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_file_with_an_icon_of_its_own_can_get_a_new_one() {
        let e = |name: &str, stamp| Entry { name: name.into(), is_dir: false, attributes: 0, stamp };
        let old = [e("a.exe", 1), e("b.exe", 2), e("c.exe", 3)];
        assert_eq!(rewritten(&old, &[e("a.exe", 1), e("b.exe", 9), e("d.exe", 4)]), ["b.exe"]);
        assert_ne!(stamp("Τιμή.EXE", 5, 10), stamp("Τιμή.EXE", 5, 11));
        assert_ne!(stamp("a.lnk", 5, 10), stamp("a.lnk", 6, 10));
        // A growing log file never looks different.
        assert_eq!((stamp("a.log", 5, 10), stamp("exe", 5, 10)), (0, 0));
    }

    #[test]
    fn late_listing_is_ignored() {
        let mut n = PortalNav::new(r"D:\Τιμολόγια".into());
        let a = n.enter("2025");
        n.back();
        let b = n.enter("2026");
        assert!(!n.accepts(a));
        assert!(n.accepts(b));
        assert_eq!(n.current(), Path::new(r"D:\Τιμολόγια\2026"));
    }

    #[test]
    fn a_deleted_portals_listing_does_not_fit_a_new_one() {
        let (mut old, mut new) = (PortalNav::new(r"D:\slow".into()), PortalNav::new(r"D:\b".into()));
        let late = old.refresh();
        let own = new.refresh();
        assert!(!new.accepts(late) && new.accepts(own));
    }

    #[test]
    fn only_the_newest_refresh_counts() {
        let mut n = PortalNav::new(r"D:\a".into());
        let (a, b) = (n.refresh(), n.refresh());
        assert!(!n.accepts(a) && n.accepts(b));
    }

    #[test]
    fn back_stops_at_the_root() {
        let mut n = PortalNav::new(r"D:\a\b".into());
        assert_eq!(n.back(), None);
        assert_eq!(n.current(), Path::new(r"D:\a\b"));
        n.enter("c");
        assert!(!n.at_root());
        assert!(n.back().is_some() && n.at_root());
    }

    #[test]
    fn sorts_folders_then_natural_order() {
        let e = |name: &str, is_dir, attributes| Entry { name: name.into(), is_dir, attributes, stamp: 0 };
        let mut v = vec![
            e("file10.txt", false, 0x20),
            e("desktop.ini", false, 0x26),
            e("file2.txt", false, 0x20),
            e("b", true, 0x10),
            e("x", true, 0x12),
        ];
        sort_entries(&mut v);
        assert_eq!(v.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["b", "file2.txt", "file10.txt"]);
    }

    #[test]
    fn hides_only_shortcut_endings() {
        assert_eq!(display_name("Έγγραφο.LNK"), "Έγγραφο");
        assert_eq!(display_name("site.url"), "site");
        assert_eq!(display_name("a.pdf"), "a.pdf");
        assert_eq!(display_name(".lnk"), ".lnk");
        assert_eq!(display_name("αβ"), "αβ");
    }
}
