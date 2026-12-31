//! Rules for File Explorer's windows: giving all folders the same view, and the way back.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io;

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
}

/// Whether folder windows can have a look now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fit {
    Yes,
    NeedsDark,
    NotSupported,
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
    /// Every view it was given since `was`. All of them are ours: the last one may not have been
    /// written if the program was ended.
    pub set: Vec<Numbers>,
}

/// The views Windows has saved.
pub trait ViewStore {
    /// Those of ordinary folders that have all three numbers.
    fn all(&self) -> Vec<(String, Numbers)>;
    fn write(&mut self, key: &str, n: Numbers) -> io::Result<()>;
}

/// By the name Windows has for the type. Folders in OneDrive have types of their own.
pub fn is_ordinary(type_name: &str) -> bool {
    let name = type_name.strip_prefix("StorageProvider").unwrap_or(type_name);
    ["Generic", "Documents", "Pictures", "Music", "Videos", "Downloads"].contains(&name)
}

fn others(store: &dyn ViewStore, to: View) -> Vec<(String, Numbers)> {
    store.all().into_iter().filter(|(_, n)| *n != to.numbers()).collect()
}

/// How many folders `tidy` would change now.
pub fn to_change(store: &dyn ViewStore, to: View) -> usize {
    others(store, to).len()
}

/// Gives all folders one view. `keep` has to save what is needed to put the earlier ones back.
/// Returns how many could not be changed. Err: `keep` failed, and nothing was changed.
pub fn tidy(store: &mut dyn ViewStore, known: &mut Vec<Changed>, to: View, keep: &mut dyn FnMut(&[Changed]) -> io::Result<()>) -> io::Result<usize> {
    let (change, n) = (others(store, to), to.numbers());
    let mut next = known.clone();
    for (key, now) in &change {
        let i = next.iter().position(|c| c.key == *key);
        match i.map(|i| &mut next[i]) {
            Some(c) if c.set.contains(now) => {
                if !c.set.contains(&n) {
                    c.set.push(n);
                }
            }
            // The user has chosen another one since: that is theirs now.
            Some(c) => (c.was, c.set) = (*now, vec![n]),
            None => next.push(Changed { key: key.clone(), was: *now, set: vec![n] }),
        }
    }
    keep(&next)?;
    *known = next;
    Ok(change.iter().filter(|(key, _)| store.write(key, n).is_err()).count())
}

/// Returns the earlier views, except where the user has chosen another one since. Folders that
/// could not be changed are counted and stay in `known`.
pub fn put_back(store: &mut dyn ViewStore, known: &mut Vec<Changed>, keep: &mut dyn FnMut(&[Changed]) -> io::Result<()>) -> io::Result<usize> {
    let saved: HashMap<_, _> = store.all().into_iter().collect();
    known.retain(|c| saved.get(&c.key).is_some_and(|now| c.set.contains(now)) && store.write(&c.key, c.was).is_err());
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[derive(Default, Clone, PartialEq, Debug)]
    struct Fake {
        saved: BTreeMap<String, Numbers>,
        refuses: Vec<String>,
    }

    impl ViewStore for Fake {
        fn all(&self) -> Vec<(String, Numbers)> {
            self.saved.iter().map(|(k, n)| (k.clone(), *n)).collect()
        }

        fn write(&mut self, key: &str, n: Numbers) -> io::Result<()> {
            if self.refuses.iter().any(|r| r == key) {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            *self.saved.get_mut(key).ok_or(io::ErrorKind::NotFound)? = n;
            Ok(())
        }
    }

    const PHOTOS: Numbers = Numbers { logical: 3, mode: 1, icon: 110 };

    fn details() -> Numbers {
        View::Details.numbers()
    }

    fn store(saved: &[(&str, Numbers)]) -> Fake {
        Fake { saved: saved.iter().map(|(k, n)| (k.to_string(), *n)).collect(), refuses: Vec::new() }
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
        assert_eq!(old.folders, FolderSettings { on: false, look: FolderLook::Glass, view: View::Details, before: None });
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
    fn a_folder_that_is_gone_is_forgotten() {
        let (mut s, mut known) = (store(&[("1", PHOTOS)]), Vec::new());
        tidy(&mut s, &mut known, View::Details, &mut fine).unwrap();
        s.saved.clear();
        assert_eq!(put_back(&mut s, &mut known, &mut fine).unwrap(), 0);
        assert!(known.is_empty());
    }
}
