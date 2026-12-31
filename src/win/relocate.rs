//! Renames files so that nothing is ever replaced, and tells Explorer at once.

use crate::shelf::Shelf;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use windows::Win32::Storage::FileSystem::{MOVE_FILE_FLAGS, MoveFileExW};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::*;
use windows::core::{GUID, PCWSTR};

fn known(folder: &GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(folder, KF_FLAG_DEFAULT, None).ok()?;
        let path = PathBuf::from(String::from_utf16_lossy(p.as_wide()));
        CoTaskMemFree(Some(p.0 as *const _));
        Some(path)
    }
}

/// The desktop that all accounts on this PC share.
pub fn shared_desktop() -> Option<PathBuf> {
    known(&FOLDERID_PublicDesktop)
}

pub fn shelf() -> Option<Shelf> {
    let desktop = known(&FOLDERID_Desktop)?;
    let pc = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "this PC".into());
    let own = std::env::current_exe().into_iter().chain([crate::store::settings_dir()]).collect();
    Shelf::new(desktop, &pc, own, rename)
}

fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain([0]).collect()
}

/// Fails if `to` exists or is on another drive: without flags Windows neither replaces nor copies.
fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let long = |p: &Path| wide(Path::new(&super::watcher::verbatim(&p.to_string_lossy())));
    let is_dir = from.is_dir();
    unsafe { MoveFileExW(PCWSTR(long(from).as_ptr()), PCWSTR(long(to).as_ptr()), MOVE_FILE_FLAGS(0)) }?;
    for (event, path) in notices(from, to, is_dir) {
        let path = wide(path);
        unsafe { SHChangeNotify(event, SHCNF_PATHW | SHCNF_FLUSHNOWAIT, Some(path.as_ptr() as *const _), None) };
    }
    Ok(())
}

/// What Explorer is told. Not that it was renamed: our folder is beside the desktop, and Explorer
/// then keeps the icon where it was.
fn notices<'a>(from: &'a Path, to: &'a Path, is_dir: bool) -> [(SHCNE_ID, &'a Path); 2] {
    let (gone, new) = if is_dir { (SHCNE_RMDIR, SHCNE_MKDIR) } else { (SHCNE_DELETE, SHCNE_CREATE) };
    [(gone, from), (new, to)]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// After a rename notice Explorer keeps the icon on a desktop that is beside our folder.
    #[test]
    fn explorer_hears_that_an_item_is_gone_and_a_new_one_there() {
        let (a, b) = (Path::new("a"), Path::new("b"));
        assert_eq!(notices(a, b, false), [(SHCNE_DELETE, a), (SHCNE_CREATE, b)]);
        assert_eq!(notices(a, b, true), [(SHCNE_RMDIR, a), (SHCNE_MKDIR, b)]);
    }
    use std::fs;

    #[test]
    fn renames_long_greek_paths_and_never_replaces() {
        let t = tempfile::tempdir().unwrap();
        let deep = t.path().join("α".repeat(150)).join("β".repeat(150));
        fs::create_dir_all(&deep).unwrap();
        let (a, b) = (deep.join("Τιμή.txt"), t.path().join("Τιμή.txt"));
        fs::write(&a, "a").unwrap();
        rename(&a, &b).unwrap();
        assert_eq!((fs::read_to_string(&b).unwrap(), a.exists()), ("a".into(), false));
        fs::write(&a, "other").unwrap();
        assert_eq!(rename(&a, &b).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!((fs::read_to_string(&b).unwrap(), fs::read_to_string(&a).unwrap()), ("a".into(), "other".into()));
    }

    #[test]
    fn a_file_in_use_stays() {
        use std::os::windows::fs::OpenOptionsExt;
        let t = tempfile::tempdir().unwrap();
        let (a, b) = (t.path().join("a"), t.path().join("b"));
        fs::write(&a, "a").unwrap();
        let open = fs::OpenOptions::new().read(true).share_mode(1).open(&a).unwrap();
        assert!(rename(&a, &b).is_err());
        drop(open);
        assert!(a.exists() && !b.exists());
    }

    #[test]
    fn the_desktop_is_known() {
        let shelf = shelf().unwrap();
        let name = shelf.folder().file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(name, format!("Paddock items ({})", std::env::var("COMPUTERNAME").unwrap()));
    }
}
