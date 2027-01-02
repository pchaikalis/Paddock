//! Loading and saving settings without ever losing the user's file.

use crate::folders::Changed;
use crate::model::Settings;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

const FILE: &str = "settings.json";
const TEMP: &str = "settings.json.tmp";
const VIEWS: &str = "views.json";
const VIEWS_TEMP: &str = "views.json.tmp";

#[derive(Debug)]
pub enum Loaded {
    Ok(Settings),
    /// No settings yet: first run.
    Fresh,
    /// The file was damaged. It was kept as `backup` and the app starts empty.
    Recovered { backup: PathBuf },
}

/// `PADDOCK_HOME` if set, else `%APPDATA%\Paddock`.
pub fn settings_dir() -> PathBuf {
    match std::env::var_os("PADDOCK_HOME") {
        Some(dir) if !dir.is_empty() => dir.into(),
        _ => PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("Paddock"),
    }
}

pub fn load(dir: &Path) -> io::Result<Loaded> {
    let file = dir.join(FILE);
    let bytes = match fs::read(&file) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Loaded::Fresh),
        Err(e) => return Err(e),
    };
    // Notepad and PowerShell may put a mark in front.
    let text = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    if let Ok(mut s) = serde_json::from_slice::<Settings>(text) {
        s.clamp();
        return Ok(Loaded::Ok(s));
    }
    let backup = (1..)
        .map(|n| dir.join(format!("settings.damaged-{n}.json")))
        .find(|p| !p.exists())
        .expect("some number is free");
    fs::rename(&file, &backup)?;
    Ok(Loaded::Recovered { backup })
}

pub fn save(dir: &Path, s: &Settings) -> io::Result<()> {
    replace(dir, FILE, TEMP, &serde_json::to_vec_pretty(s)?)
}

/// The views folders had before Paddock changed them. A damaged file is an error: it is all that
/// is left of them.
/// Where `save_views` keeps them.
pub fn views_file(dir: &Path) -> PathBuf {
    dir.join(VIEWS)
}

pub fn load_views(dir: &Path) -> io::Result<Vec<Changed>> {
    match fs::read(dir.join(VIEWS)) {
        Ok(b) => Ok(serde_json::from_slice(&b)?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

pub fn save_views(dir: &Path, v: &[Changed]) -> io::Result<()> {
    if v.is_empty() {
        return match fs::remove_file(dir.join(VIEWS)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    replace(dir, VIEWS, VIEWS_TEMP, &serde_json::to_vec(v)?)
}

/// Either the old file or the whole new one is there, whatever happens.
fn replace(dir: &Path, file: &str, temp: &str, bytes: &[u8]) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let tmp = dir.join(temp);
    let mut f = fs::File::create(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    fs::rename(&tmp, dir.join(file))
}

/// Notes that the desktop icons are visible again, after the app has let go of its settings.
pub fn icons_are_back(dir: &Path) {
    if let Ok(Loaded::Ok(mut s)) = load(dir)
        && std::mem::take(&mut s.icons_hidden_by_us)
    {
        let _ = save(dir, &s);
    }
}

/// Deletes the settings, and the folder if nothing else is in it.
pub fn forget(dir: &Path) -> io::Result<()> {
    if !dir.exists() {
        return Ok(());
    }
    for f in fs::read_dir(dir)? {
        let f = f?;
        let name = f.file_name().to_string_lossy().into_owned();
        let backup = name.strip_prefix("settings.damaged-").and_then(|n| n.strip_suffix(".json"));
        if [FILE, TEMP, VIEWS, VIEWS_TEMP].contains(&name.as_str()) || backup.is_some_and(|n| n.parse::<u32>().is_ok()) {
            fs::remove_file(f.path())?;
        }
    }
    // Fails if something else is in it, and then it stays.
    let _ = fs::remove_dir(dir);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folders::Numbers;

    fn earlier() -> Vec<Changed> {
        let (was, now) = (Numbers { logical: 3, mode: 1, icon: 110 }, Numbers { logical: 1, mode: 4, icon: 16 });
        vec![Changed { key: r"12\Shell\{5c4f28b5}".into(), was, set: vec![now] }]
    }

    #[test]
    fn earlier_views_survive_a_restart() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("Paddock");
        assert_eq!(load_views(&dir).unwrap(), []);
        save_views(&dir, &earlier()).unwrap();
        assert_eq!(load_views(&dir).unwrap(), earlier());
    }

    #[test]
    fn no_earlier_views_no_file() {
        let t = tempfile::tempdir().unwrap();
        save_views(t.path(), &[]).unwrap();
        save_views(t.path(), &earlier()).unwrap();
        save_views(t.path(), &[]).unwrap();
        assert_eq!(fs::read_dir(t.path()).unwrap().count(), 0);
    }

    #[test]
    fn damaged_earlier_views_are_an_error_and_stay() {
        let t = tempfile::tempdir().unwrap();
        fs::write(t.path().join(VIEWS), "[{").unwrap();
        assert!(load_views(t.path()).is_err());
        assert_eq!(fs::read(t.path().join(VIEWS)).unwrap(), b"[{");
    }

    #[test]
    fn forgetting_deletes_only_our_own_files() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("Paddock");
        forget(&dir).unwrap();
        for other in [true, false] {
            fs::create_dir_all(&dir).unwrap();
            for f in ["settings.json", "settings.json.tmp", "settings.damaged-1.json", "settings.damaged-12.json", "views.json", "views.json.tmp"] {
                fs::write(dir.join(f), "x").unwrap();
            }
            if other {
                fs::write(dir.join("settings.damaged-by-me.txt"), "mine").unwrap();
            }
            forget(&dir).unwrap();
            let left: Vec<_> = fs::read_dir(&dir).map(|d| d.map(|f| f.unwrap().file_name()).collect()).unwrap_or_default();
            assert_eq!(left.len(), other as usize, "{left:?}");
            assert_eq!(dir.exists(), other);
            let _ = fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn the_icons_mark_is_cleared_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        let before = Settings { icons_hidden_by_us: true, auto_hide_secs: 42, ..Default::default() };
        save(dir.path(), &before).unwrap();
        icons_are_back(dir.path());
        let Loaded::Ok(after) = load(dir.path()).unwrap() else { panic!() };
        assert!(!after.icons_hidden_by_us);
        assert_eq!(after.auto_hide_secs, 42);
    }
    use crate::model::{Fence, FenceKind, ItemRef, Placement};

    #[test]
    fn round_trips_greek_and_long_paths() {
        let d = tempfile::tempdir().unwrap();
        let mut s = Settings::default();
        s.fences.push(Fence {
            id: 1,
            title: "Δουλειά".into(),
            placement: Placement { monitor: "A".into(), x: -5, y: 10, w: 320, h: 220 },
            rolled_up: true, at_bottom: false, icon: 64, style: Default::default(),
            kind: FenceKind::Shortcuts {
                items: vec![ItemRef::link(format!(r"C:\{}\Τιμολόγιο.pdf", "α".repeat(300)), "Τιμολόγιο".into())],
            },
        });
        save(d.path(), &s).unwrap();
        assert!(matches!(load(d.path()).unwrap(), Loaded::Ok(got) if got == s));
    }

    #[test]
    fn creates_the_folder_on_first_save() {
        let d = tempfile::tempdir().unwrap();
        let sub = d.path().join("a").join("b");
        save(&sub, &Settings::default()).unwrap();
        assert!(sub.join(FILE).exists());
    }

    #[test]
    fn settings_from_before_styles_get_the_standard_look() {
        let d = tempfile::tempdir().unwrap();
        let old = r#"{"version":1,"fences":[{"id":1,"title":"T","placement":{"monitor":"A","x":1,"y":2,"w":3,"h":4},"kind":{"Portal":{"root":"C:"}}},
            {"id":2,"title":"U","placement":{"monitor":"A","x":1,"y":2,"w":3,"h":4},"style":{"opacity":3,"radius":500},"kind":{"Portal":{"root":"C:"}}}]}"#;
        fs::write(d.path().join(FILE), old).unwrap();
        let Loaded::Ok(s) = load(d.path()).unwrap() else { panic!() };
        assert_eq!((s.fences[0].style, s.fences[0].at_bottom), (Default::default(), false));
        assert_eq!((s.fences[1].style.opacity, s.fences[1].style.radius), (20, 24));
    }

    #[test]
    fn small_mistakes_of_a_hand_edited_file_are_corrected() {
        let d = tempfile::tempdir().unwrap();
        // With the mark that PowerShell and Notepad may put first.
        let text = "\u{FEFF}{\"auto_hide_secs\":-1,\"auto_hide_percent\":40.7,\"fences\":[{\"id\":1,\"title\":\"T\",\"placement\":{\"monitor\":\"A\",\"x\":1,\"y\":2,\"w\":0,\"h\":-4},\"style\":{\"opacity\":-5},\"kind\":{\"Portal\":{\"root\":\"C:\"}}}]}";
        fs::write(d.path().join(FILE), text).unwrap();
        let Loaded::Ok(s) = load(d.path()).unwrap() else { panic!() };
        assert_eq!((s.auto_hide_secs, s.auto_hide_percent), (1, 40));
        assert_eq!((s.fences[0].placement.w, s.fences[0].placement.h), (120, 120));
        assert_eq!((s.fences[0].style.opacity, s.fences[0].style.radius), (20, 8));
    }

    #[test]
    fn missing_file_is_fresh() {
        let d = tempfile::tempdir().unwrap();
        assert!(matches!(load(d.path()).unwrap(), Loaded::Fresh));
    }

    #[test]
    fn older_file_without_new_fields_still_loads() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join(FILE), r#"{"version":1,"fences":[]}"#).unwrap();
        assert!(matches!(load(d.path()).unwrap(), Loaded::Ok(got) if got == Settings::default()));
    }

    #[test]
    fn loaded_settings_are_within_limits() {
        let d = tempfile::tempdir().unwrap();
        save(d.path(), &Settings { auto_hide_secs: 0, ..Default::default() }).unwrap();
        assert!(matches!(load(d.path()).unwrap(), Loaded::Ok(got) if got.auto_hide_secs == 1));
    }

    #[test]
    fn damaged_file_is_kept() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join(FILE), "{ broken").unwrap();
        let Loaded::Recovered { backup } = load(d.path()).unwrap() else { panic!() };
        assert_eq!(fs::read_to_string(backup).unwrap(), "{ broken");
        assert!(!d.path().join(FILE).exists());
    }

    #[test]
    fn second_backup_does_not_replace_first() {
        let d = tempfile::tempdir().unwrap();
        let mut backups = vec![];
        for text in ["one", "two"] {
            fs::write(d.path().join(FILE), text).unwrap();
            let Loaded::Recovered { backup } = load(d.path()).unwrap() else { panic!() };
            backups.push(backup);
        }
        assert_eq!(fs::read_to_string(&backups[0]).unwrap(), "one");
        assert_eq!(fs::read_to_string(&backups[1]).unwrap(), "two");
    }

    #[test]
    fn save_replaces_and_leaves_no_temp_file() {
        let d = tempfile::tempdir().unwrap();
        save(d.path(), &Settings::default()).unwrap();
        save(d.path(), &Settings { replace_desktop_icons: true, ..Default::default() }).unwrap();
        let names: Vec<_> = fs::read_dir(d.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, [FILE]);
        assert!(matches!(load(d.path()).unwrap(), Loaded::Ok(s) if s.replace_desktop_icons));
    }
}
