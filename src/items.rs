//! Small rules about items: which icon is safe to load, and what an item's menu may offer.

use std::io::{self, Read, Write};
use windows::Win32::Globalization::{CSTR_EQUAL, CompareStringOrdinal};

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

/// Whether two paths name the same file, as the file system sees it. Upper or lower case from
/// Rust would also make one of "ß" and "ss", or of the two Greek sigmas, which are different files.
pub fn same_path(a: &str, b: &str) -> bool {
    let wide = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
    a == b || unsafe { CompareStringOrdinal(&wide(a), &wide(b), true) } == CSTR_EQUAL
}

/// One icon on its way from the helper process: its size, then px * px BGRA pixels. 0 is "none".
pub fn write_icon(out: &mut impl Write, icon: Option<(u32, &[u8])>) -> io::Result<()> {
    let (px, bgra) = icon.unwrap_or((0, &[]));
    out.write_all(&px.to_le_bytes())?;
    out.write_all(bgra)?;
    out.flush()
}

/// Refuses sizes no icon has, so a confused helper cannot make this app reserve huge memory.
pub fn read_icon(from: &mut impl Read) -> io::Result<Option<(u32, Vec<u8>)>> {
    const LARGEST: u32 = 512;
    let mut px = [0; 4];
    from.read_exact(&mut px)?;
    let px = u32::from_le_bytes(px);
    if px == 0 {
        return Ok(None);
    }
    if px > LARGEST {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bgra = vec![0; (px * px * 4) as usize];
    from.read_exact(&mut bgra)?;
    Ok(Some((px, bgra)))
}

/// Prepares BGRA pixels for drawing. The shell gives icons with plain alpha, but not always;
/// a colour brighter than its alpha gives it away. Very old icons have no alpha: they are solid.
pub fn premultiply(bgra: &mut [u8]) {
    let pixels = || bgra.as_chunks::<4>().0.iter();
    if pixels().all(|p| p[3] == 0) {
        bgra.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
    } else if pixels().any(|p| p[..3].iter().any(|c| *c > p[3])) {
        for p in bgra.as_chunks_mut::<4>().0 {
            let alpha = p[3] as u32;
            p[..3].iter_mut().for_each(|c| *c = ((*c as u32 * alpha + 127) / 255) as u8);
        }
    }
}

/// A name that can be opened later. Windows names apps from the Start menu without saying that
/// they are in its apps folder.
pub fn full_target(name: String) -> String {
    if is_file_path(&name) || name.starts_with("::") || name.starts_with("shell:") {
        name
    } else {
        format!(r"shell:AppsFolder\{name}")
    }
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
    fn compares_paths_like_the_file_system() {
        assert!(same_path(r"C:\Τιμή.txt", r"c:\τιμή.TXT"));
        for (a, b) in [("straße", "strasse"), ("λόγος", "λόγοσ"), ("5µm", "5μm"), ("a", "ab")] {
            assert!(!same_path(a, b), "{a} {b}");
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

    #[test]
    fn icons_survive_the_trip() {
        let mut pipe = Vec::new();
        write_icon(&mut pipe, Some((2, &[7; 16]))).unwrap();
        write_icon(&mut pipe, None).unwrap();
        let mut r = pipe.as_slice();
        assert_eq!(read_icon(&mut r).unwrap(), Some((2, vec![7; 16])));
        assert_eq!(read_icon(&mut r).unwrap(), None);
        assert!(read_icon(&mut r).is_err()); // the helper is gone
    }

    #[test]
    fn absurd_icon_size_is_refused() {
        assert!(read_icon(&mut [0xFF; 64].as_slice()).is_err());
    }

    #[test]
    fn plain_alpha_is_premultiplied_once() {
        let mut p = [200, 100, 0, 128, 10, 20, 30, 255, 0, 0, 0, 0];
        premultiply(&mut p);
        assert_eq!(p, [100, 50, 0, 128, 10, 20, 30, 255, 0, 0, 0, 0]);
        premultiply(&mut p);
        assert_eq!(p[..4], [100, 50, 0, 128]);
    }

    #[test]
    fn icon_without_alpha_is_solid() {
        let mut p = [1, 2, 3, 0, 4, 5, 6, 0];
        premultiply(&mut p);
        assert_eq!(p, [1, 2, 3, 255, 4, 5, 6, 255]);
    }

    #[test]
    fn apps_get_their_folder_and_others_stay() {
        assert_eq!(full_target("Microsoft.X_8we!App".into()), r"shell:AppsFolder\Microsoft.X_8we!App");
        let known = r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\a.exe";
        assert_eq!(full_target(known.into()), format!(r"shell:AppsFolder\{known}"));
        for t in [r"C:\Τιμή.txt", r"\\server\share", "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}", r"shell:AppsFolder\A!B"] {
            assert_eq!(full_target(t.into()), t);
        }
    }
}
