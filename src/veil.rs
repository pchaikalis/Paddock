//! Which icons on the shared desktop are hidden while they are in a fence. An ordinary account
//! cannot move files there, so only the icon goes. See `win::veil` for how.

use crate::items::same_path;
use crate::model::Settings;
use crate::shelf::{all_items, is_in, once};
use std::path::Path;

/// A place in the desktop's own coordinates.
pub type Spot = [i32; 2];

#[derive(Debug, Clone, PartialEq)]
pub struct Veiled {
    pub path: String,
    /// Where the icon goes when it shows again.
    pub spot: Option<Spot>,
}

/// Whether this is a file directly on the shared desktop.
pub fn can_hide(target: &str, shared: &Path) -> bool {
    let p = Path::new(target);
    is_in(p, shared) && p.is_file()
}

/// Everything that has to be hidden now.
pub fn wanted(s: &Settings) -> Vec<Veiled> {
    let mut all: Vec<Veiled> = Vec::new();
    for i in s.items().filter(|i| s.move_items && i.hidden) {
        if !all.iter().any(|v| same_path(&v.path, &i.target)) {
            all.push(Veiled { path: i.target.clone(), spot: i.spot });
        }
    }
    all
}

/// In every fence that shows this item.
pub fn set_hidden(s: &mut Settings, target: &str, on: bool) {
    all_items(s).filter(|i| same_path(&i.target, target)).for_each(|i| i.hidden = on);
}

pub fn hide_none(s: &mut Settings) {
    all_items(s).for_each(|i| i.hidden = false);
}

/// Items in fences whose icon still shows on the shared desktop.
pub fn showing(s: &Settings, shared: &Path) -> Vec<String> {
    once(s.items().filter(|i| !i.hidden && can_hide(&i.target, shared)).map(|i| i.target.clone()))
}

pub fn set_spot(s: &mut Settings, target: &str, spot: Option<Spot>) {
    all_items(s).filter(|i| same_path(&i.target, target)).for_each(|i| i.spot = spot);
}

/// Milliseconds until the next try when an icon keeps showing, or None to wait for a change.
pub fn pause(tries: u32) -> Option<u32> {
    match tries {
        0..=40 => Some(15),
        41..=70 => Some(1000),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Fence, FenceKind, ItemRef, Placement};

    fn settings(fences: &[&[&str]]) -> Settings {
        let fence = |(i, items): (usize, &&[&str])| Fence {
            id: i as u64,
            title: String::new(),
            placement: Placement { monitor: String::new(), x: 0, y: 0, w: 100, h: 100 },
            rolled_up: false,
            at_bottom: false, icon: 48,
            style: Default::default(),
            kind: FenceKind::Shortcuts { items: items.iter().map(|t| ItemRef::link(t.to_string(), String::new())).collect() },
        };
        Settings { fences: fences.iter().enumerate().map(fence).collect(), ..Default::default() }
    }

    #[test]
    fn only_files_directly_on_the_shared_desktop() {
        let t = tempfile::tempdir().unwrap();
        let at = |n: &str| t.path().join(n).to_string_lossy().into_owned();
        std::fs::write(at("App.lnk"), "").unwrap();
        std::fs::create_dir(at("Folder")).unwrap();
        std::fs::write(at(r"Folder\Inner.lnk"), "").unwrap();
        assert!(can_hide(&at("App.lnk"), t.path()));
        assert!(can_hide(&at("App.lnk").to_uppercase(), t.path()));
        for n in ["Folder", r"Folder\Inner.lnk", "Gone.lnk"] {
            assert!(!can_hide(&at(n), t.path()), "{n}");
        }
        assert!(!can_hide("::{4234d49b-0245-4df3-b780-3893943456e1}\\App", t.path()));
    }

    #[test]
    fn an_item_in_two_fences_is_hidden_until_it_is_in_none() {
        let mut s = settings(&[&[r"C:\S\A.lnk", r"C:\S\B.lnk"], &[r"c:\s\a.LNK"]]);
        assert!(wanted(&s).is_empty());
        set_hidden(&mut s, r"C:\S\A.lnk", true);
        set_spot(&mut s, r"C:\S\A.lnk", Some([5, 9]));
        let hidden = [Veiled { path: r"C:\S\A.lnk".into(), spot: Some([5, 9]) }];
        assert_eq!(wanted(&s), hidden);
        s.fences.remove(0);
        assert_eq!(wanted(&s)[0].spot, Some([5, 9]));
        s.fences.remove(0);
        assert!(wanted(&s).is_empty());
    }

    #[test]
    fn nothing_is_hidden_when_the_setting_is_off() {
        let mut s = settings(&[&[r"C:\S\A.lnk"]]);
        set_hidden(&mut s, r"C:\S\A.lnk", true);
        s.move_items = false;
        assert!(wanted(&s).is_empty());
        s.move_items = true;
        hide_none(&mut s);
        assert!(wanted(&s).is_empty());
    }

    #[test]
    fn finds_the_ones_that_still_show() {
        let t = tempfile::tempdir().unwrap();
        let at = |n: &str| t.path().join(n).to_string_lossy().into_owned();
        std::fs::write(at("A.lnk"), "").unwrap();
        std::fs::write(at("B.lnk"), "").unwrap();
        let (a, b) = (at("A.lnk"), at("B.lnk"));
        let mut s = settings(&[&[&a, &b, r"C:\Windows\notepad.exe"], &[&a]]);
        assert_eq!(showing(&s, t.path()), [a.clone(), b.clone()]);
        set_hidden(&mut s, &a, true);
        assert_eq!(showing(&s, t.path()), [b]);
    }

    #[test]
    fn hidden_items_and_spots_survive_saving_and_old_files_load() {
        let mut s = settings(&[&[r"C:\S\A.lnk"]]);
        let plain = serde_json::to_string(&s).unwrap();
        assert!(!plain.contains("hidden\"") && !plain.contains("spot"));
        assert_eq!(serde_json::from_str::<Settings>(&plain).unwrap(), s);
        set_hidden(&mut s, r"C:\S\A.lnk", true);
        set_spot(&mut s, r"C:\S\A.lnk", Some([-5, 9]));
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(wanted(&back), [Veiled { path: r"C:\S\A.lnk".into(), spot: Some([-5, 9]) }]);
    }

    #[test]
    fn a_stubborn_icon_does_not_keep_us_busy() {
        assert!(pause(1).unwrap() <= 20);
        assert!(pause(60).unwrap() >= 500);
        assert_eq!(pause(1000), None);
        let total: u32 = (1..).map_while(pause).sum();
        assert!((10_000..120_000).contains(&total), "{total}");
    }
}
