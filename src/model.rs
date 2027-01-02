//! Settings and fence types, as saved on disk.

use crate::dark_mode::DarkMode;
use crate::items::same_path;
use crate::layout::{ICON, ICONS, MIN_H, MIN_W};
use crate::start_menu::StartSettings;
use crate::style::Style;
use crate::folders::FolderSettings;
use crate::taskbar::{TaskbarSettings, Theme};
use crate::veil::Spot;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub version: u32,
    pub fences: Vec<Fence>,
    pub replace_desktop_icons: bool,
    /// Written before we hide the desktop icons, so a crash can be undone at the next start.
    pub icons_hidden_by_us: bool,
    /// Registry keys this app created, so turning the classic menu off removes only those.
    pub classic_menu_keys_added: Vec<String>,
    pub double_click_hides: bool,
    /// "New fence" and "New portal" in the desktop's right-click menu.
    pub desktop_menu: bool,
    /// Dim fences the mouse has been away from.
    pub auto_hide: bool,
    #[serde(deserialize_with = "whole")]
    pub auto_hide_secs: u32,
    /// How much of the normal opacity is left.
    #[serde(deserialize_with = "whole")]
    pub auto_hide_percent: u32,
    /// Show only the title bar until the mouse is there.
    pub auto_collapse: bool,
    /// Items from the user's desktop leave it while they are in a fence. See `shelf`.
    pub move_items: bool,
    /// The user was asked once about items that were in fences before they could leave the desktop.
    pub asked_to_hide: bool,
    pub taskbar: TaskbarSettings,
    pub start_menu: StartSettings,
    pub dark_mode: DarkMode,
    pub folders: FolderSettings,
    /// Fences and the taskbar move and fade smoothly.
    pub animations: bool,
}

pub const HIDE_SECS: (u32, u32) = (1, 600);
pub const HIDE_PERCENT: (u32, u32) = (10, 90);

impl Default for Settings {
    fn default() -> Self {
        Settings {
            version: 1,
            fences: Vec::new(),
            replace_desktop_icons: false,
            icons_hidden_by_us: false,
            classic_menu_keys_added: Vec::new(),
            double_click_hides: true,
            desktop_menu: true,
            auto_hide: false,
            auto_hide_secs: 5,
            auto_hide_percent: 30,
            auto_collapse: false,
            move_items: true,
            asked_to_hide: false,
            taskbar: TaskbarSettings::default(),
            start_menu: StartSettings::default(),
            dark_mode: DarkMode::default(),
            folders: FolderSettings::default(),
            animations: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fence {
    pub id: u64,
    pub title: String,
    pub placement: Placement,
    #[serde(default)]
    pub rolled_up: bool,
    /// Attached to the bottom of the screen: the title is at its lower edge.
    #[serde(default)]
    pub at_bottom: bool,
    /// Icon size in 96-DPI units.
    #[serde(default = "normal_icon")]
    pub icon: i32,
    #[serde(default)]
    pub style: Style,
    pub kind: FenceKind,
}

/// Any number, for one that is held to its limits afterwards: a slip in a file edited by hand must
/// not cost the user all fences.
pub fn whole<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    Ok(f64::deserialize(d)? as u32)
}

/// Moves one to the front. False if it was there already.
pub fn to_front<T>(all: &mut [T], which: impl FnMut(&T) -> bool) -> bool {
    match all.iter().position(which) {
        None | Some(0) => false,
        Some(i) => {
            all[..=i].rotate_right(1);
            true
        }
    }
}

fn normal_icon() -> i32 {
    ICON
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum FenceKind {
    Shortcuts { items: Vec<ItemRef> },
    Portal { root: String },
}

/// A link to a file, folder or Store app. `target` is a path or a shell parsing name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ItemRef {
    pub target: String,
    pub label: String,
    /// Set while the item is ours to bring back: its place on the desktop. `target` is then in
    /// our own folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home: Option<String>,
    /// When that file was created, to tell it from another one with the same name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub born: Option<u64>,
    /// Its icon on the shared desktop is hidden. See `veil`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// Where that icon was, until it is back there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spot: Option<Spot>,
}

impl ItemRef {
    pub fn link(target: String, label: String) -> ItemRef {
        ItemRef { target, label, home: None, born: None, hidden: false, spot: None }
    }
}

/// Position in 96-DPI units, relative to the work area of `monitor`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    pub monitor: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Settings {
    /// Holds the numbers to their limits: the file may have been edited by hand.
    pub fn clamp(&mut self) {
        self.auto_hide_secs = self.auto_hide_secs.clamp(HIDE_SECS.0, HIDE_SECS.1);
        self.auto_hide_percent = self.auto_hide_percent.clamp(HIDE_PERCENT.0, HIDE_PERCENT.1);
        self.taskbar.clamp();
        self.start_menu.clamp();
        for f in &mut self.fences {
            f.style.clamp();
            f.placement.w = f.placement.w.max(MIN_W);
            f.placement.h = f.placement.h.max(MIN_H);
            f.icon = f.icon.clamp(ICONS[0], ICONS[ICONS.len() - 1]);
        }
    }

    /// The Dark theme shows somewhere, so Windows has to be dark.
    pub fn uses_dark(&self) -> bool {
        let chosen = self.taskbar.on && self.taskbar.theme == Theme::Dark || self.start_menu.on && self.start_menu.theme == Theme::Dark;
        chosen && !self.dark_mode.declined
    }

    /// All items in shortcut fences.
    pub fn items(&self) -> impl Iterator<Item = &ItemRef> {
        self.fences.iter().flat_map(|f| f.kind.items())
    }

    pub fn next_id(&self) -> u64 {
        self.fences.iter().map(|f| f.id).max().unwrap_or(0) + 1
    }
}

impl FenceKind {
    /// None for a portal, whose contents are not ours.
    pub fn items(&self) -> &[ItemRef] {
        match self {
            FenceKind::Shortcuts { items } => items,
            FenceKind::Portal { .. } => &[],
        }
    }

    /// Removes the link only. False if it was not there.
    pub fn remove_at(&mut self, index: usize) -> bool {
        let FenceKind::Shortcuts { items } = self else { return false };
        index < items.len() && { items.remove(index); true }
    }

    /// Moves an item to an insert position counted before the move, as `Grid::insert_index` gives.
    pub fn move_item(&mut self, from: usize, to: usize) -> bool {
        let FenceKind::Shortcuts { items } = self else { return false };
        // Just before or just after itself is where it already is.
        if from >= items.len() || to > items.len() || to == from || to == from + 1 {
            return false;
        }
        let item = items.remove(from);
        items.insert(if to > from { to - 1 } else { to }, item);
        true
    }

    /// Adds a link. False when it is already there (ignoring case) or this is a portal.
    pub fn add_item(&mut self, item: ItemRef) -> bool {
        let FenceKind::Shortcuts { items } = self else { return false };
        if items.iter().any(|i| same_path(&i.target, &item.target)) {
            return false;
        }
        items.push(item);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::taskbar::{Adjust, Layout};

    #[test]
    fn the_one_in_front_comes_first_and_the_others_keep_their_order() {
        let mut v = [1, 2, 3, 4];
        assert!(to_front(&mut v, |n| *n == 3));
        assert_eq!(v, [3, 1, 2, 4]);
        assert!(!to_front(&mut v, |n| *n == 3));
        assert!(!to_front(&mut v, |n| *n == 9));
        assert_eq!(v, [3, 1, 2, 4]);
    }

    fn item(target: &str) -> ItemRef {
        ItemRef::link(target.into(), "x".into())
    }

    fn fence(id: u64) -> Fence {
        Fence {
            id,
            title: String::new(),
            placement: Placement { monitor: "A".into(), x: 0, y: 0, w: 320, h: 220 },
            rolled_up: false, at_bottom: false, icon: ICON, style: Default::default(),
            kind: FenceKind::Shortcuts { items: vec![] },
        }
    }

    #[test]
    fn old_settings_get_the_new_defaults() {
        let s: Settings = serde_json::from_str(r#"{"version":1,"fences":[],"replace_desktop_icons":true}"#).unwrap();
        assert!(s.replace_desktop_icons && s.double_click_hides && s.desktop_menu && s.move_items);
        assert!(!s.auto_hide && !s.auto_collapse);
        assert!(s.animations);
        assert_eq!((s.auto_hide_secs, s.auto_hide_percent), (5, 30));
        assert!(!s.taskbar.on && s.taskbar.layout == Layout::Dock && s.taskbar.alignment_before.is_none());
        assert_eq!(s.taskbar.dock, Adjust { opacity: 100, corners: 14, space: 6, full: false });
        assert_eq!(s.dark_mode, DarkMode::default());
        assert_eq!((s.taskbar.classic.opacity, s.taskbar.clear.opacity, s.taskbar.clear.corners), (100, 100, 8));
    }

    #[test]
    fn dark_is_used_where_its_page_is_on() {
        let mut s = Settings::default();
        (s.taskbar.theme, s.start_menu.theme) = (Theme::Dark, Theme::Dark);
        assert!(!s.uses_dark());
        s.start_menu.on = true;
        assert!(s.uses_dark());
        s.start_menu.theme = Theme::Plain;
        assert!(!s.uses_dark());
        s.taskbar.on = true;
        assert!(s.uses_dark());
        s.dark_mode.declined = true;
        assert!(!s.uses_dark());
    }

    #[test]
    fn limits_are_kept() {
        let mut s = Settings { auto_hide_secs: 0, auto_hide_percent: 500, ..Default::default() };
        s.clamp();
        assert_eq!((s.auto_hide_secs, s.auto_hide_percent), (1, 90));
        let mut s = Settings { auto_hide_secs: 9999, auto_hide_percent: 0, ..Default::default() };
        s.clamp();
        assert_eq!((s.auto_hide_secs, s.auto_hide_percent), (600, 10));
        s.taskbar.classic.opacity = 0;
        s.taskbar.dock = Adjust { opacity: 500, corners: 99, space: -5, full: true };
        s.clamp();
        assert_eq!((s.taskbar.classic.opacity, s.taskbar.dock), (40, Adjust { opacity: 100, corners: 20, space: 0, full: true }));
    }

    #[test]
    fn icon_size_is_kept_and_limited() {
        let old = r#"{"fences":[{"id":1,"title":"","placement":{"monitor":"A","x":0,"y":0,"w":320,"h":220},"kind":{"Shortcuts":{"items":[]}}}]}"#;
        let mut s: Settings = serde_json::from_str(old).unwrap();
        assert_eq!(s.fences[0].icon, 48);
        s.fences[0].icon = 64;
        let mut s: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(s.fences[0].icon, 64);
        s.fences[0].icon = 100_000;
        s.clamp();
        assert_eq!(s.fences[0].icon, 96);
    }

    #[test]
    fn duplicate_item_is_ignored() {
        let mut k = FenceKind::Shortcuts { items: vec![] };
        assert!(k.add_item(item(r"C:\Τιμή.txt")));
        assert!(!k.add_item(item(r"c:\τιμή.TXT")));
        assert_eq!(k, FenceKind::Shortcuts { items: vec![item(r"C:\Τιμή.txt")] });
    }

    #[test]
    fn portal_takes_no_items() {
        let mut k = FenceKind::Portal { root: r"C:\".into() };
        assert!(!k.add_item(item(r"C:\a.txt")));
    }

    #[test]
    fn next_id_follows_highest() {
        let mut s = Settings::default();
        assert_eq!(s.next_id(), 1);
        s.fences = vec![fence(7), fence(1)];
        assert_eq!(s.next_id(), 8);
    }

    #[test]
    fn removes_only_the_named_link() {
        let mut k = FenceKind::Shortcuts { items: vec![item("a"), item("b")] };
        assert!(k.remove_at(0));
        assert!(!k.remove_at(1));
        assert_eq!(k, FenceKind::Shortcuts { items: vec![item("b")] });
    }

    #[test]
    fn moves_items_both_ways() {
        let order = |from, to| {
            let mut k = FenceKind::Shortcuts { items: vec![item("a"), item("b"), item("c")] };
            let moved = k.move_item(from, to);
            let FenceKind::Shortcuts { items } = k else { unreachable!() };
            (moved, items.into_iter().map(|i| i.target).collect::<String>())
        };
        assert_eq!(order(0, 3), (true, "bca".into()));
        assert_eq!(order(2, 0), (true, "cab".into()));
        assert_eq!(order(1, 1), (false, "abc".into()));
        assert_eq!(order(1, 2), (false, "abc".into()));
        assert_eq!(order(9, 0), (false, "abc".into()));
    }
}
