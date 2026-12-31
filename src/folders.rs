//! Rules for File Explorer's windows: giving all folders the same view, and the way back.

use crate::taskbar::Before;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;

/// How File Explorer's windows look.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub enum FolderLook {
    /// What is behind the window shows through, blurred.
    #[default]
    Glass,
    /// A tint of the wallpaper.
    Mica,
}

impl FolderLook {
    /// As in `DWM_SYSTEMBACKDROP_TYPE`. The one Windows calls Mica is a flat gray; this is its
    /// other one, which Explorer has in its title bar.
    pub fn backdrop(self) -> i32 {
        match self {
            FolderLook::Glass => 3,
            FolderLook::Mica => 4,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FolderSettings {
    pub on: bool,
    pub look: FolderLook,
    /// What "Tidy all folders" gives them.
    pub view: View,
    /// The backdrop folder windows had before, for as long as some may have ours.
    pub before: Option<i32>,
    /// What Windows had for the distance between rows before Paddock made them tighter.
    pub rows_before: Option<Before>,
}

/// Whether folder windows can have a look now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fit {
    Yes,
    NeedsDark,
    NotSupported,
}

/// Whether this Windows takes the look, as far as is known.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Support {
    #[default]
    Unknown,
    Works,
    Refused,
}

impl Support {
    /// After a window took the look or did not. Once it has worked, it is that window's fault.
    pub fn after(self, took_it: bool) -> Support {
        match (self, took_it) {
            (_, true) | (Support::Works, _) => Support::Works,
            _ => Support::Refused,
        }
    }

    pub fn is_refused(self) -> bool {
        self == Support::Refused
    }
}

/// Whether rows are tighter. Windows calls it "Compact view", and it is often not there.
pub fn is_tight(current: Option<u32>) -> bool {
    current.is_some_and(|v| v != 0)
}

/// What to put into the registry, if anything: a value, or none at all. Rows that are tight
/// already were made so by the user, so nothing is noted for them.
pub fn switch_rows(current: Option<u32>, on: bool, before: &mut Option<Before>) -> Option<Option<u32>> {
    if on {
        return (!is_tight(current)).then(|| {
            *before = Some(current.map_or(Before::Missing, Before::Value));
            Some(1)
        });
    }
    let was = before.take();
    is_tight(current).then_some(match was {
        Some(Before::Value(v)) => Some(v),
        _ => None,
    })
}

/// How a folder shows its files.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub enum View {
    #[default]
    Details,
    List,
    Tiles,
    LargeIcons,
}

/// What Windows keeps for a folder.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Numbers {
    pub logical: u32,
    pub mode: u32,
    pub icon: u32,
}

impl View {
    pub fn numbers(self) -> Numbers {
        let (logical, mode, icon) = match self {
            View::Details => (1, 4, 16),
            View::List => (4, 3, 16),
            View::Tiles => (2, 6, 48),
            View::LargeIcons => (3, 1, 96),
        };
        Numbers { logical, mode, icon }
    }
}

/// One folder Paddock has changed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Changed {
    pub key: String,
    pub was: Numbers,
    /// What it may have now if it is still ours: the view it was given, and while it is being
    /// changed also what a program that ends in between leaves behind.
    pub set: Vec<Numbers>,
}

/// The views Windows has saved.
pub trait ViewStore {
    /// Those of ordinary folders that have all three numbers.
    fn all(&self) -> Vec<(String, Numbers)>;
    /// None if the folder has no view any more.
    fn read(&self, key: &str) -> io::Result<Option<Numbers>>;
    /// One number after the other, in the order they have in `Numbers`.
    fn write(&mut self, key: &str, n: Numbers) -> io::Result<()>;
}

impl Changed {
    /// About to go from one view to another.
    fn expect(&mut self, from: Numbers, to: Numbers) {
        for n in [Numbers { logical: to.logical, ..from }, Numbers { icon: from.icon, ..to }, to] {
            if !self.set.contains(&n) {
                self.set.push(n);
            }
        }
    }
}

/// By the name Windows has for the type. Folders in OneDrive have types of their own.
pub fn is_ordinary(type_name: &str) -> bool {
    let name = type_name.strip_prefix("StorageProvider").unwrap_or(type_name);
    ["Generic", "Documents", "Pictures", "Music", "Videos", "Downloads"].contains(&name)
}

/// How many folders `tidy` would change now.
pub fn to_change(store: &dyn ViewStore, to: View) -> usize {
    store.all().iter().filter(|(_, n)| *n != to.numbers()).count()
}

/// Gives all folders one view. `keep` has to save what is needed to put the earlier ones back.
/// Returns how many could not be changed. Err: `keep` failed before anything was changed.
pub fn tidy(store: &mut dyn ViewStore, known: &mut Vec<Changed>, to: View, keep: &mut dyn FnMut(&[Changed]) -> io::Result<()>) -> io::Result<usize> {
    let n = to.numbers();
    let saved: HashMap<_, _> = store.all().into_iter().collect();
    let change: Vec<_> = saved.iter().filter(|(_, now)| **now != n).collect();
    let mut next = known.clone();
    // Where the user has chosen another one since, that is theirs now.
    next.retain(|c| saved.get(&c.key).is_none_or(|now| c.set.contains(now)));
    for (key, now) in &change {
        let i = next.iter().position(|c| c.key == **key).unwrap_or_else(|| {
            next.push(Changed { key: key.to_string(), was: **now, set: Vec::new() });
            next.len() - 1
        });
        next[i].expect(**now, n);
    }
    keep(&next)?;
    *known = next;
    let failed: HashSet<_> = change.iter().filter(|(key, _)| store.write(key, n).is_err()).map(|(key, _)| *key).collect();
    // From here on, anything else is the user's own choice, also a view they once had from us.
    for c in known.iter_mut().filter(|c| saved.contains_key(&c.key) && !failed.contains(&c.key)) {
        c.set = vec![n];
    }
    // If this fails, the longer list stays, which is only less exact.
    let _ = keep(known);
    Ok(failed.len())
}

/// Returns the earlier views, except where the user has chosen another one since. Folders that
/// could not be read or changed are counted and stay in `known`.
pub fn put_back(store: &mut dyn ViewStore, known: &mut Vec<Changed>, keep: &mut dyn FnMut(&[Changed]) -> io::Result<()>) -> io::Result<usize> {
    known.retain_mut(|c| match store.read(&c.key) {
        Ok(Some(now)) if c.set.contains(&now) => {
            c.expect(now, c.was);
            true
        }
        Ok(_) => false,
        Err(_) => true,
    });
    keep(known)?;
    known.retain(|c| store.read(&c.key).is_err() || store.write(&c.key, c.was).is_err());
    keep(known)?;
    Ok(known.len())
}

fn folders(n: usize) -> String {
    if n == 1 { "1 folder".into() } else { format!("{n} folders") }
}

pub fn ask(count: usize, to: View) -> String {
    let view = match to {
        View::Details => "Details",
        View::List => "List",
        View::Tiles => "Tiles",
        View::LargeIcons => "Large icons",
    };
    format!("Give {} the {view} view?\n\nTheir views now are kept, and Put back returns them. Close your folder windows first: one that is open can save its old view again.", folders(count))
}

/// What to tell the user about folders that were left out, if there are any.
pub fn report(put_back: bool, failed: usize) -> Option<String> {
    let what = if put_back { "put back" } else { "changed" };
    (failed > 0).then(|| format!("{} could not be {what}. Try again later.", folders(failed)))
}

/// What to tell the user when the record of earlier views fails.
pub fn trouble(put_back: bool, record: &Path, e: &io::Error) -> String {
    let what = if put_back {
        "The record of your folders\u{2019} earlier views could not be read or updated."
    } else {
        "The views your folders have now could not be kept, so nothing was changed."
    };
    // What serde says about text that makes no sense.
    let damaged = matches!(e.kind(), io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof);
    let way_out = if damaged { "\n\nThe file is damaged. If you delete it, your folders keep the views they have now, and Tidy all folders works again." } else { "" };
    format!("{what}\n\n{}\n{e}{way_out}", record.display())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[derive(Default, Clone, PartialEq, Debug)]
    struct Fake {
        saved: BTreeMap<String, Numbers>,
        refuses: Vec<String>,
        /// Writes only so many of the three numbers, as when the program ends in between.
        cut: Option<usize>,
        unreadable: bool,
    }

    impl ViewStore for Fake {
        fn all(&self) -> Vec<(String, Numbers)> {
            self.saved.iter().map(|(k, n)| (k.clone(), *n)).collect()
        }

        fn read(&self, key: &str) -> io::Result<Option<Numbers>> {
            if self.unreadable { Err(io::ErrorKind::PermissionDenied.into()) } else { Ok(self.saved.get(key).copied()) }
        }

        fn write(&mut self, key: &str, n: Numbers) -> io::Result<()> {
            if self.refuses.iter().any(|r| r == key) {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            let now = self.saved.get_mut(key).ok_or(io::ErrorKind::NotFound)?;
            let written = self.cut.unwrap_or(3);
            for (i, (to, v)) in [(&mut now.logical, n.logical), (&mut now.mode, n.mode), (&mut now.icon, n.icon)].into_iter().enumerate() {
                if i < written {
                    *to = v;
                }
            }
            if self.cut.is_some() { Err(io::ErrorKind::Interrupted.into()) } else { Ok(()) }
        }
    }

    const PHOTOS: Numbers = Numbers { logical: 3, mode: 1, icon: 110 };

    fn details() -> Numbers {
        View::Details.numbers()
    }

    fn store(saved: &[(&str, Numbers)]) -> Fake {
        Fake { saved: saved.iter().map(|(k, n)| (k.to_string(), *n)).collect(), ..Fake::default() }
    }

    fn fine(_: &[Changed]) -> io::Result<()> {
        Ok(())
    }

    #[test]
    fn the_looks_have_the_backdrops_windows_uses() {
        assert_eq!((FolderLook::Glass.backdrop(), FolderLook::Mica.backdrop()), (3, 4));
    }

    #[test]
    fn folders_start_switched_off() {
        let old: crate::model::Settings = serde_json::from_str("{\"version\":1}").unwrap();
        assert_eq!(old.folders, FolderSettings { on: false, look: FolderLook::Glass, view: View::Details, before: None, rows_before: None });
    }

    #[test]
    fn each_view_has_the_numbers_windows_uses() {
        let n = |v: View| (v.numbers().logical, v.numbers().mode, v.numbers().icon);
        assert_eq!(n(View::Details), (1, 4, 16));
        assert_eq!(n(View::List), (4, 3, 16));
        assert_eq!(n(View::Tiles), (2, 6, 48));
        assert_eq!(n(View::LargeIcons), (3, 1, 96));
    }

    #[test]
    fn only_ordinary_folders_count() {
        for yes in ["Generic", "Documents", "Pictures", "Music", "Videos", "Downloads", "StorageProviderGeneric", "StorageProviderPictures"] {
            assert!(is_ordinary(yes), "{yes}");
        }
        for no in ["Generic.SearchResults", "CompressedFolder", "HomeFolder", "ControlPanelCategory", "StorageProvider", ""] {
            assert!(!is_ordinary(no), "{no}");
        }
    }

    #[test]
    fn tidying_and_putting_back_leaves_everything_as_it_was() {
        let before = store(&[("1", PHOTOS), ("2", details()), ("3", View::Tiles.numbers())]);
        let (mut s, mut known, mut kept) = (before.clone(), Vec::new(), 0);
        assert_eq!(to_change(&s, View::Details), 2);
        assert_eq!(tidy(&mut s, &mut known, View::Details, &mut |k| { kept = k.len(); Ok(()) }).unwrap(), 0);
        assert_eq!((kept, known.len()), (2, 2));
        assert!(s.saved.values().all(|n| *n == details()));
        assert_eq!(put_back(&mut s, &mut known, &mut fine).unwrap(), 0);
        assert_eq!((s, known), (before, vec![]));
    }

    #[test]
    fn a_second_view_keeps_the_first_earlier_one() {
        let (mut s, mut known) = (store(&[("1", PHOTOS)]), Vec::new());
        tidy(&mut s, &mut known, View::Details, &mut fine).unwrap();
        tidy(&mut s, &mut known, View::List, &mut fine).unwrap();
        assert_eq!(s.saved["1"], View::List.numbers());
        put_back(&mut s, &mut known, &mut fine).unwrap();
        assert_eq!(s.saved["1"], PHOTOS);
    }

    #[test]
    fn a_view_the_user_chose_since_then_stays() {
        let (mut s, mut known) = (store(&[("1", PHOTOS), ("2", PHOTOS)]), Vec::new());
        tidy(&mut s, &mut known, View::Details, &mut fine).unwrap();
        s.write("1", View::Tiles.numbers()).unwrap();
        put_back(&mut s, &mut known, &mut fine).unwrap();
        assert_eq!((s.saved["1"], s.saved["2"]), (View::Tiles.numbers(), PHOTOS));
        assert!(known.is_empty());
    }

    #[test]
    fn a_view_chosen_between_two_tidies_is_the_one_to_return_to() {
        let (mut s, mut known) = (store(&[("1", PHOTOS)]), Vec::new());
        tidy(&mut s, &mut known, View::Details, &mut fine).unwrap();
        s.write("1", View::Tiles.numbers()).unwrap();
        tidy(&mut s, &mut known, View::Details, &mut fine).unwrap();
        assert_eq!(known.len(), 1);
        put_back(&mut s, &mut known, &mut fine).unwrap();
        assert_eq!(s.saved["1"], View::Tiles.numbers());
    }

    #[test]
    fn nothing_changes_if_the_earlier_views_cannot_be_kept() {
        let before = store(&[("1", PHOTOS)]);
        let (mut s, mut known) = (before.clone(), Vec::new());
        assert!(tidy(&mut s, &mut known, View::Details, &mut |_| Err(io::ErrorKind::StorageFull.into())).is_err());
        assert_eq!((s, known), (before, vec![]));
    }

    #[test]
    fn ended_in_the_middle_of_a_second_tidy() {
        let set = vec![details(), View::List.numbers()];
        let mut known: Vec<_> = ["1", "2"].map(|k| Changed { key: k.into(), was: PHOTOS, set: set.clone() }).into();
        let mut s = store(&[("1", details()), ("2", View::List.numbers())]);
        put_back(&mut s, &mut known, &mut fine).unwrap();
        assert!(s.saved.values().all(|n| *n == PHOTOS));
    }

    #[test]
    fn a_view_paddock_gave_earlier_is_the_users_when_they_choose_it() {
        let (mut s, mut known) = (store(&[("1", PHOTOS), ("2", PHOTOS)]), Vec::new());
        tidy(&mut s, &mut known, View::Details, &mut fine).unwrap();
        s.write("2", View::List.numbers()).unwrap();
        tidy(&mut s, &mut known, View::List, &mut fine).unwrap();
        // The first had Details from an earlier time, the second already was as asked for.
        s.write("1", details()).unwrap();
        s.write("2", details()).unwrap();
        put_back(&mut s, &mut known, &mut fine).unwrap();
        assert_eq!((s.saved["1"], s.saved["2"]), (details(), details()));
    }

    #[test]
    fn ended_between_the_numbers_of_one_folder() {
        for cut in 0..=3 {
            for (first, second) in [(None, Some(View::Details)), (Some(View::Details), Some(View::LargeIcons)), (Some(View::Details), None), (Some(View::LargeIcons), None)] {
                let (mut s, mut known, mut disk) = (store(&[("1", PHOTOS)]), Vec::new(), Vec::new());
                let mut keep = |k: &[Changed]| {
                    disk = k.to_vec();
                    Ok(())
                };
                if let Some(v) = first {
                    tidy(&mut s, &mut known, v, &mut keep).unwrap();
                }
                s.cut = Some(cut);
                let last = match second {
                    Some(v) => tidy(&mut s, &mut known, v, &mut keep),
                    None => put_back(&mut s, &mut known, &mut keep),
                };
                assert_eq!(last.unwrap(), 1);
                s.cut = None;
                // Started again: once straight back, once after another tidying.
                for again in [None, Some(View::Tiles)] {
                    let (mut s, mut known) = (s.clone(), disk.clone());
                    if let Some(v) = again {
                        tidy(&mut s, &mut known, v, &mut fine).unwrap();
                    }
                    put_back(&mut s, &mut known, &mut fine).unwrap();
                    assert_eq!(s.saved["1"], PHOTOS, "{cut} {first:?} {second:?} {again:?}");
                }
            }
        }
    }

    #[test]
    fn a_folder_that_refuses_is_counted_and_kept_for_later() {
        let (mut s, mut known) = (store(&[("1", PHOTOS), ("2", PHOTOS)]), Vec::new());
        tidy(&mut s, &mut known, View::Details, &mut fine).unwrap();
        s.refuses.push("2".into());
        assert_eq!(put_back(&mut s, &mut known, &mut fine).unwrap(), 1);
        assert_eq!(known.iter().map(|c| c.key.as_str()).collect::<Vec<_>>(), ["2"]);
        assert_eq!(s.saved["1"], PHOTOS);
    }

    #[test]
    fn what_the_user_reads() {
        assert_eq!(
            ask(188, View::Details),
            "Give 188 folders the Details view?\n\nTheir views now are kept, and Put back returns them. Close your folder windows first: one that is open can save its old view again."
        );
        assert!(ask(1, View::LargeIcons).starts_with("Give 1 folder the Large icons view?"));
        assert_eq!((report(false, 0), report(true, 0)), (None, None));
        assert_eq!(report(false, 3).unwrap(), "3 folders could not be changed. Try again later.");
        assert_eq!(report(true, 1).unwrap(), "1 folder could not be put back. Try again later.");
    }

    #[test]
    fn a_folder_that_cannot_be_read_is_not_forgotten() {
        let (mut s, mut known) = (store(&[("1", PHOTOS)]), Vec::new());
        tidy(&mut s, &mut known, View::Details, &mut fine).unwrap();
        s.unreadable = true;
        assert_eq!(put_back(&mut s, &mut known, &mut fine).unwrap(), 1);
        s.unreadable = false;
        assert_eq!(put_back(&mut s, &mut known, &mut fine).unwrap(), 0);
        assert_eq!(s.saved["1"], PHOTOS);
    }

    #[test]
    fn one_window_that_refuses_says_nothing_once_the_look_has_worked() {
        let s = Support::default();
        assert!(!s.is_refused());
        assert!(s.after(false).is_refused());
        // It may have been one odd window, so the next one decides.
        assert!(!s.after(false).after(true).is_refused());
        assert!(!s.after(true).after(false).is_refused());
    }

    #[test]
    fn a_damaged_record_is_named_with_a_way_out() {
        let file = std::path::Path::new(r"C:\x\views.json");
        let damaged: io::Error = serde_json::from_str::<Vec<Changed>>("[{").unwrap_err().into();
        let wrong: io::Error = serde_json::from_str::<Vec<Changed>>("{}").unwrap_err().into();
        for put_back in [false, true] {
            for e in [&damaged, &wrong] {
                let text = trouble(put_back, file, e);
                assert!(text.contains(r"C:\x\views.json") && text.contains("delete it") && text.contains("views they have now"), "{text}");
            }
            // Nothing is wrong with the file then, and deleting it would lose the earlier views.
            let text = trouble(put_back, file, &io::ErrorKind::StorageFull.into());
            assert!(text.contains(r"C:\x\views.json") && !text.contains("delete"), "{text}");
        }
        assert!(trouble(false, file, &damaged).contains("nothing was changed"));
        assert!(!trouble(true, file, &damaged).contains("nothing was changed"));
    }

    #[test]
    fn tighter_rows_and_back() {
        // What Windows has, and what it has again afterwards.
        for (was, back) in [(None, None), (Some(0), Some(0))] {
            let mut before = None;
            assert_eq!(switch_rows(was, true, &mut before), Some(Some(1)));
            // On already: what was there first is still known.
            assert_eq!(switch_rows(Some(1), true, &mut before), None);
            assert_eq!(switch_rows(Some(1), false, &mut before), Some(back));
            assert_eq!(before, None);
        }
    }

    #[test]
    fn rows_the_user_made_tighter_are_not_ours() {
        let mut before = None;
        assert_eq!(switch_rows(Some(1), true, &mut before), None);
        assert_eq!(before, None);
        // The switch still turns them off.
        assert_eq!(switch_rows(Some(1), false, &mut before), Some(None));
    }

    #[test]
    fn rows_the_user_has_put_back_are_left_alone() {
        for now in [None, Some(0)] {
            let mut before = Some(Before::Missing);
            assert_eq!(switch_rows(now, false, &mut before), None);
            assert_eq!(before, None);
        }
    }

    #[test]
    fn a_folder_that_is_gone_is_forgotten() {
        let (mut s, mut known) = (store(&[("1", PHOTOS)]), Vec::new());
        tidy(&mut s, &mut known, View::Details, &mut fine).unwrap();
        s.saved.clear();
        assert_eq!(put_back(&mut s, &mut known, &mut fine).unwrap(), 0);
        assert!(known.is_empty());
    }
}
