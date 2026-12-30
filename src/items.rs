//! Small rules about items: which icon is safe to load, and what an item's menu may offer.

/// Where to get an icon from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum IconSource {
    /// Ask the shell about the item itself.
    Item,
    /// Use only the file extension, because opening the file would download it.
    ExtensionOnly,
}

pub fn icon_source(attributes: u32) -> IconSource {
    const OFFLINE: u32 = 0x1000;
    const RECALL_ON_OPEN: u32 = 0x0004_0000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
    if attributes & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0 {
        IconSource::ExtensionOnly
    } else {
        IconSource::Item
    }
}

/// True for a path on a drive or network share; false for shell names such as Store apps.
pub fn is_file_path(target: &str) -> bool {
    let b = target.as_bytes();
    target.starts_with(r"\\") || (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\')
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MenuMode {
    Shortcut,
    Portal,
}

/// In a shortcut fence the menu must not offer anything that changes the original file.
pub fn is_blocked(mode: MenuMode, verb: &str) -> bool {
    mode == MenuMode::Shortcut && ["delete", "rename", "cut"].iter().any(|v| v.eq_ignore_ascii_case(verb))
}

/// What the menu helper process reports back, as its exit code.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MenuResult {
    Done,
    Rename,
    RemoveFromFence,
    Failed,
}

impl MenuResult {
    pub fn code(self) -> u32 {
        match self {
            MenuResult::Done => 0,
            MenuResult::Rename => 10,
            MenuResult::RemoveFromFence => 11,
            MenuResult::Failed => 1,
        }
    }

    pub fn from_code(c: u32) -> Self {
        match c {
            0 => MenuResult::Done,
            10 => MenuResult::Rename,
            11 => MenuResult::RemoveFromFence,
            _ => MenuResult::Failed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloud_only_files_use_extension_icon() {
        // Recall on data access, recall on open, offline.
        for a in [0x0040_0000, 0x0004_0000, 0x1000] {
            assert_eq!(icon_source(a | 0x20), IconSource::ExtensionOnly);
        }
        assert_eq!(icon_source(0x20), IconSource::Item);
    }

    #[test]
    fn tells_paths_from_shell_names() {
        for p in [r"C:\a.txt", r"d:\", r"\\server\share\Τιμές.xlsx"] {
            assert!(is_file_path(p), "{p}");
        }
        for p in ["::{20D04FE0-3AEA-1069-A2D8-08002B30309D}", r"shell:AppsFolder\X!App", "Microsoft.X_8we!App", ""] {
            assert!(!is_file_path(p), "{p}");
        }
    }

    #[test]
    fn shortcut_menu_protects_the_original() {
        for v in ["delete", "Delete", "rename", "cut"] {
            assert!(is_blocked(MenuMode::Shortcut, v), "{v}");
        }
        for v in ["open", "copy", "properties", ""] {
            assert!(!is_blocked(MenuMode::Shortcut, v), "{v}");
        }
    }

    #[test]
    fn portal_menu_blocks_nothing() {
        for v in ["delete", "rename", "cut"] {
            assert!(!is_blocked(MenuMode::Portal, v));
        }
    }

    #[test]
    fn result_codes_round_trip() {
        for r in [MenuResult::Done, MenuResult::Rename, MenuResult::RemoveFromFence] {
            assert_eq!(MenuResult::from_code(r.code()), r);
        }
        assert_eq!(MenuResult::from_code(3), MenuResult::Failed);
        assert_eq!(MenuResult::from_code(0xC000_0005), MenuResult::Failed);
    }
}
