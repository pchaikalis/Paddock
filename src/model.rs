//! Settings and fence types, as saved on disk.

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
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            version: 1,
            fences: Vec::new(),
            replace_desktop_icons: false,
            icons_hidden_by_us: false,
            classic_menu_keys_added: Vec::new(),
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
    pub kind: FenceKind,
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
    pub fn next_id(&self) -> u64 {
        self.fences.iter().map(|f| f.id).max().unwrap_or(0) + 1
    }
}

impl FenceKind {
    /// Removes the link only. False if it was not there.
    pub fn remove_item(&mut self, target: &str) -> bool {
        let FenceKind::Shortcuts { items } = self else { return false };
        let before = items.len();
        items.retain(|i| i.target != target);
        items.len() != before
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
        // Upper case, because Greek has two lower-case sigmas.
        let key = item.target.to_uppercase();
        if items.iter().any(|i| i.target.to_uppercase() == key) {
            return false;
        }
        items.push(item);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(target: &str) -> ItemRef {
        ItemRef { target: target.into(), label: "x".into() }
    }

    fn fence(id: u64) -> Fence {
        Fence {
            id,
            title: String::new(),
            placement: Placement { monitor: "A".into(), x: 0, y: 0, w: 320, h: 220 },
            rolled_up: false,
            kind: FenceKind::Shortcuts { items: vec![] },
        }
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
        assert!(k.remove_item("a"));
        assert!(!k.remove_item("a"));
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
