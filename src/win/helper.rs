//! Work done in a short-lived second copy of this program. Icons, menus and dialogs load other
//! companies' code into the process; there it cannot crash or bloat the app.

use super::editor::Colors;
use super::{drop_target, editor, item_menu, new_dib, paint};
use crate::items::{self, IconSource, MenuMode, icon_source, is_file_path};
use crate::layout::Rect;
use crate::style::{Rgb, from_hex, to_hex};
use std::ffi::{OsStr, OsString};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::windows::fs::MetadataExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::Duration;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::UI::Controls::Dialogs::*;
use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Owned, PCWSTR, Result};

const ICONS: &str = "--icons";
const OPEN: &str = "--open";
const RENAME: &str = "--rename";
const PICK: &str = "--pick-folder";
const MENU: &str = "--item-menu";
const EDIT: &str = "--edit";
const COLOR: &str = "--pick-color";

type Icon = Option<(u32, Vec<u8>)>;

// ---- In the app ----

fn command<S: AsRef<OsStr>>(args: &[S]) -> io::Result<Command> {
    let mut c = Command::new(std::env::current_exe()?);
    c.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    Ok(c)
}

/// Starts a helper that may show windows, and lets it come to the front.
fn start(mut c: Command) -> io::Result<Child> {
    let child = c.spawn()?;
    unsafe {
        let _ = AllowSetForegroundWindow(child.id());
    }
    Ok(child)
}

fn exit_code<S: AsRef<OsStr>>(args: &[S]) -> io::Result<u32> {
    Ok(start(command(args)?)?.wait()?.code().unwrap_or(-1) as u32)
}

/// These wait for the helper, so they are for worker threads.
pub fn open_item(target: &str) -> bool {
    exit_code(&[OPEN, target]).is_ok_and(|c| c == 0)
}

pub fn rename(target: &str, new_name: &str) -> bool {
    exit_code(&[RENAME, target, new_name]).is_ok_and(|c| c == 0)
}

/// What the helper prints. None if it prints nothing.
fn answer(mut c: Command) -> Option<String> {
    c.stdout(Stdio::piped());
    let out = start(c).ok()?.wait_with_output().ok()?;
    String::from_utf8(out.stdout).ok().filter(|s| !s.is_empty())
}

pub fn pick_folder() -> Option<PathBuf> {
    answer(command(&[PICK]).ok()?).map(PathBuf::from)
}

/// Windows' colour picker over the window `owner`. `others` are offered as custom colours.
pub fn pick_color(owner: isize, now: Rgb, others: [Rgb; 3]) -> Option<Rgb> {
    let args: Vec<String> = [COLOR.into(), owner.to_string()].into_iter().chain([now].into_iter().chain(others).map(to_hex)).collect();
    from_hex(&answer(command(&args).ok()?)?)
}

/// Shows a text box at `r` and returns what was typed, or None if it was cancelled.
pub fn ask_name(r: Rect, dpi: u32, colors: Colors, text: &str, select: usize) -> Option<String> {
    let n = |v: i32| v.to_string();
    answer(command(&[EDIT, &n(r.x), &n(r.y), &n(r.w), &n(r.h), &dpi.to_string(), &select.to_string(), &to_hex(colors.back), &to_hex(colors.text), text]).ok()?)
}

/// Calls `closed` when a chosen command starts, because its windows can stay open for long.
pub fn show_menu(mode: MenuMode, x: i32, y: i32, target: &str, closed: impl FnOnce()) -> items::MenuResult {
    let mode = if mode == MenuMode::Portal { "portal" } else { "shortcut" };
    let run = || -> io::Result<u32> {
        let mut c = command(&[MENU, mode, &x.to_string(), &y.to_string(), target])?;
        c.stdout(Stdio::piped());
        let mut child = start(c)?;
        // One byte, not the end: programs started from the menu may hold the pipe open.
        if child.stdout.take().is_some_and(|mut out| out.read_exact(&mut [0]).is_ok()) {
            closed();
        }
        Ok(child.wait()?.code().unwrap_or(-1) as u32)
    };
    run().map_or(items::MenuResult::Failed, items::MenuResult::from_code)
}

/// A helper that answers one icon request after another.
pub struct IconHelper {
    child: Child,
    ask: ChildStdin,
    answers: Answers,
    _tied: Option<Owned<HANDLE>>,
}

/// The child ends when the result is dropped, and when this program ends in any way: one that hangs
/// would keep the program file in use, and an update could not replace it.
fn tie(child: &Child) -> Result<Owned<HANDLE>> {
    unsafe {
        let job = Owned::new(CreateJobObjectW(None, None)?);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(*job, JobObjectExtendedLimitInformation, &limits as *const _ as *const _, size_of_val(&limits) as u32)?;
        AssignProcessToJobObject(*job, HANDLE(child.as_raw_handle()))?;
        Ok(job)
    }
}

/// Icons from a helper, read on a thread of its own: a pipe cannot be read with a time limit.
struct Answers(Receiver<io::Result<Icon>>);

impl Answers {
    fn read(from: impl Read + Send + 'static) -> Answers {
        let (tx, rx) = channel();
        let _ = std::thread::Builder::new().stack_size(128 * 1024).spawn(move || {
            let mut from = BufReader::new(from);
            loop {
                let icon = items::read_icon(&mut from);
                let ended = icon.is_err();
                if tx.send(icon).is_err() || ended {
                    break;
                }
            }
        });
        Answers(rx)
    }

    fn next(&self, limit: Duration) -> io::Result<Icon> {
        self.0.recv_timeout(limit).map_err(|e| match e {
            RecvTimeoutError::Timeout => io::Error::from(io::ErrorKind::TimedOut),
            RecvTimeoutError::Disconnected => io::ErrorKind::BrokenPipe.into(),
        })?
    }
}

impl IconHelper {
    pub fn start() -> io::Result<IconHelper> {
        let mut child = command(&[ICONS])?.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
        let (Some(ask), Some(answer)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(io::ErrorKind::BrokenPipe.into());
        };
        let _tied = tie(&child).ok();
        Ok(IconHelper { child, ask, _tied, answers: Answers::read(answer) })
    }

    /// `own`: the item's own icon, not only that of its kind of file. After an error this helper is
    /// of no more use: the answer may still come.
    pub fn load(&mut self, target: &str, px: i32, own: bool, limit: Duration) -> io::Result<Icon> {
        writeln!(self.ask, "{px}\t{}\t{target}", own as u8)?;
        self.answers.next(limit)
    }
}

impl Drop for IconHelper {
    fn drop(&mut self) {
        // Not waited for: one that hangs on a server may take long to go.
        let _ = self.child.kill();
    }
}

// ---- In the helper ----

/// Does the job named by the arguments. None: these are not helper arguments.
pub fn run(args: &[OsString]) -> Option<u32> {
    let text = |i: usize| args.get(i).map(|a| a.to_string_lossy().into_owned()).unwrap_or_default();
    let kind = text(0);
    if ![ICONS, OPEN, RENAME, PICK, MENU, EDIT, COLOR].contains(&kind.as_str()) {
        return None;
    }
    unsafe {
        let _ = OleInitialize(None);
    }
    let code = |r: Result<()>| if r.is_ok() { 0 } else { 1 };
    Some(match kind.as_str() {
        ICONS => serve_icons(),
        OPEN => code(shell_open(&text(1))),
        RENAME => code(shell_rename(&text(1), &text(2))),
        PICK => code(shell_pick()),
        COLOR => {
            let c = |i: usize| from_hex(&text(i)).unwrap_or_default();
            match choose_color(HWND(text(1).parse::<isize>().unwrap_or(0) as *mut _), c(2), [c(3), c(4), c(5)]) {
                Some(c) => {
                    print(&to_hex(c));
                    0
                }
                None => 1,
            }
        }
        EDIT => {
            let n = |i: usize| text(i).parse::<i32>().unwrap_or(0);
            let r = Rect { x: n(1), y: n(2), w: n(3), h: n(4) };
            let c = |i: usize| from_hex(&text(i)).unwrap_or_default();
            let colors = Colors { back: c(7), text: c(8) };
            code(editor::edit(r, n(5).max(96) as u32, colors, &text(9), n(6).max(0) as usize).map(|t| print(&t.unwrap_or_default())))
        }
        _ => {
            let mode = if text(1) == "portal" { MenuMode::Portal } else { MenuMode::Shortcut };
            let (x, y) = (text(2).parse().unwrap_or(0), text(3).parse().unwrap_or(0));
            item_menu::helper_main(mode, x, y, &text(4)).code()
        }
    })
}

fn serve_icons() -> u32 {
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let mut parts = line.splitn(3, '\t');
        let (Some(px), Some(own), Some(target)) = (parts.next(), parts.next(), parts.next()) else { break };
        let px = px.parse().unwrap_or(48);
        let icon = if own == "1" { load_icon(target, px) } else { kind_icon(target, px) };
        if items::write_icon(&mut out, icon.as_ref().map(|(px, b)| (*px, b.as_slice()))).is_err() {
            break;
        }
    }
    0
}

fn load_icon(target: &str, px: i32) -> Icon {
    let mut attributes = 0;
    if is_file_path(target) {
        match std::fs::symlink_metadata(target) {
            Ok(m) => attributes = m.file_attributes(),
            Err(_) => return extension_icon(target, 0, px),
        }
    }
    match icon_source(attributes) {
        IconSource::Item => item_icon(target, px).or_else(|| extension_icon(target, attributes, px)),
        IconSource::ExtensionOnly => extension_icon(target, attributes, px),
    }
}

/// Without looking at the item at all. One without an ending is taken for a folder.
fn kind_icon(target: &str, px: i32) -> Icon {
    let folder = is_file_path(target) && Path::new(target).extension().is_none();
    extension_icon(target, if folder { FILE_ATTRIBUTE_DIRECTORY.0 } else { 0 }, px)
}

fn item_icon(target: &str, px: i32) -> Icon {
    unsafe {
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(target), None).ok()?;
        let bmp = item.GetImage(SIZE { cx: px, cy: px }, SIIGBF_ICONONLY).ok()?;
        let icon = pixels(bmp, px);
        let _ = DeleteObject(bmp.into());
        icon
    }
}

/// Uses only the name, so nothing is read from the file itself.
fn extension_icon(target: &str, attributes: u32, px: i32) -> Icon {
    let name = Path::new(target).file_name().unwrap_or(OsStr::new(target));
    let kind = if attributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0 { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_NORMAL };
    unsafe {
        let mut info = SHFILEINFOW::default();
        let flags = SHGFI_SYSICONINDEX | SHGFI_USEFILEATTRIBUTES;
        if SHGetFileInfoW(&HSTRING::from(name), kind, Some(&mut info), size_of::<SHFILEINFOW>() as u32, flags) == 0 {
            return None;
        }
        let list: IImageList = SHGetImageList(SHIL_EXTRALARGE as i32).ok()?;
        let icon = list.GetIcon(info.iIcon, ILD_TRANSPARENT.0).ok()?;
        let result = new_dib(px, px).and_then(|(bmp, _)| {
            let dc = CreateCompatibleDC(None);
            let old = SelectObject(dc, bmp.into());
            let drawn = DrawIconEx(dc, 0, 0, icon, px, px, 0, None, DI_NORMAL);
            SelectObject(dc, old);
            let _ = DeleteDC(dc);
            let result = drawn.ok().and_then(|_| pixels(bmp, px));
            let _ = DeleteObject(bmp.into());
            result
        });
        let _ = DestroyIcon(icon);
        result
    }
}

/// The bitmap's pixels, centred on a px * px square when it is smaller.
fn pixels(bmp: HBITMAP, px: i32) -> Icon {
    unsafe {
        let mut info = BITMAP::default();
        if GetObjectW(bmp.into(), size_of::<BITMAP>() as i32, Some(&mut info as *mut _ as *mut _)) == 0 {
            return None;
        }
        let (w, h) = (info.bmWidth, info.bmHeight.abs());
        if !(1..=1024).contains(&w) || !(1..=1024).contains(&h) {
            return None;
        }
        let mut src = vec![0u8; (w * h * 4) as usize];
        let mut head = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let dc = CreateCompatibleDC(None);
        let lines = GetDIBits(dc, bmp, 0, h as u32, Some(src.as_mut_ptr() as *mut _), &mut head, DIB_RGB_COLORS);
        let _ = DeleteDC(dc);
        if lines == 0 {
            return None;
        }
        items::premultiply(&mut src);
        let mut out = vec![0u8; (px * px * 4) as usize];
        let (dx, dy) = ((px - w) / 2, (px - h) / 2);
        for y in 0..h {
            for x in 0..w {
                let (tx, ty) = (x + dx, y + dy);
                if (0..px).contains(&tx) && (0..px).contains(&ty) {
                    let (from, to) = (((y * w + x) * 4) as usize, ((ty * px + tx) * 4) as usize);
                    out[to..to + 4].copy_from_slice(&src[from..from + 4]);
                }
            }
        }
        Some((px as u32, out))
    }
}

fn shell_open(target: &str) -> Result<()> {
    unsafe {
        let mut pidl = std::ptr::null_mut();
        SHParseDisplayName(&HSTRING::from(target), None, &mut pidl, 0, None)?;
        // Programs expect to start in their own folder. A shortcut brings its own.
        let is_link = target.to_lowercase().ends_with(".lnk");
        let dir = Path::new(target).parent().filter(|_| is_file_path(target) && !is_link).map(HSTRING::from);
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_IDLIST | SEE_MASK_NOASYNC,
            lpDirectory: dir.as_ref().map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
            nShow: SW_SHOWNORMAL.0,
            lpIDList: pidl as *mut _,
            ..Default::default()
        };
        let result = ShellExecuteExW(&mut info);
        CoTaskMemFree(Some(pidl as *const _));
        result
    }
}

/// Through the shell, so Undo and name conflicts work as in Explorer.
fn shell_rename(target: &str, new_name: &str) -> Result<()> {
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(target), None)?;
        let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        op.SetOperationFlags(FOF_ALLOWUNDO | FOFX_ADDUNDORECORD)?;
        op.RenameItem(&item, &HSTRING::from(new_name), None)?;
        op.PerformOperations()
    }
}

pub fn print(text: &str) {
    let _ = io::stdout().write_all(text.as_bytes());
    let _ = io::stdout().flush();
}

fn choose_color(owner: HWND, now: Rgb, others: [Rgb; 3]) -> Option<Rgb> {
    let mut custom = [COLORREF(0xFFFFFF); 16];
    for (c, o) in custom.iter_mut().zip(others) {
        *c = paint::color(o);
    }
    let mut c = CHOOSECOLORW {
        lStructSize: size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: owner,
        rgbResult: paint::color(now),
        lpCustColors: custom.as_mut_ptr(),
        Flags: CC_RGBINIT | CC_FULLOPEN | CC_ANYCOLOR,
        ..Default::default()
    };
    unsafe { ChooseColorW(&mut c) }.as_bool().then(|| {
        let b = c.rgbResult.0.to_le_bytes();
        [b[0], b[1], b[2]]
    })
}

fn shell_pick() -> Result<()> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL)?;
        dialog.SetOptions(dialog.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)?;
        dialog.Show(None)?;
        let path = drop_target::name(&dialog.GetResult()?, SIGDN_FILESYSPATH)?;
        print(&path);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_helper_that_hangs_ends_with_the_app() {
        // Windows closes the handle when the app ends, however it ends.
        let mut child = Command::new("ping").args(["-n", "30", "127.0.0.1"]).stdout(Stdio::null()).spawn().unwrap();
        let job = tie(&child).unwrap();
        assert!(child.try_wait().unwrap().is_none());
        drop(job);
        let ended = (0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(20));
            child.try_wait().unwrap().is_some()
        });
        let _ = child.kill();
        assert!(ended);
    }

    #[test]
    fn an_answer_that_does_not_come_is_not_waited_for() {
        let (from, mut to) = io::pipe().unwrap();
        let answers = Answers::read(from);
        items::write_icon(&mut to, Some((1, &[1, 2, 3, 4]))).unwrap();
        assert_eq!(answers.next(Duration::from_secs(10)).unwrap(), Some((1, vec![1, 2, 3, 4])));
        // Still running, but silent: one item hangs.
        assert_eq!(answers.next(Duration::from_millis(30)).unwrap_err().kind(), io::ErrorKind::TimedOut);
        drop(to);
        // It has crashed.
        assert_ne!(answers.next(Duration::from_secs(10)).unwrap_err().kind(), io::ErrorKind::TimedOut);
    }
}
