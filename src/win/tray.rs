//! The tray icon, its menu and its notifications.

use super::{WM_TRAY, copy_wide, paint, wide};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

pub struct Tray {
    owner: HWND,
    icon: HICON,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Command {
    NewFence = 1,
    NewPortal,
    HideShow,
    ClassicMenu,
    ReplaceIcons,
    StartWithWindows,
    Exit,
}

pub struct Checks {
    pub hidden: bool,
    pub classic_menu: bool,
    pub replace_icons: bool,
    pub start_with_windows: bool,
}

impl Tray {
    pub fn new(owner: HWND) -> Tray {
        let t = Tray { owner, icon: make_icon() };
        t.add();
        t
    }

    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: self.owner, uID: 1, ..Default::default() }
    }

    /// Also used after Explorer restarts, when the old icon is gone or half there.
    pub fn add(&self) {
        let mut d = self.data();
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &d);
        }
        d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        d.uCallbackMessage = WM_TRAY;
        d.hIcon = self.icon;
        copy_wide(&mut d.szTip, "Paddock");
        unsafe {
            let _ = Shell_NotifyIconW(NIM_ADD, &d);
        }
    }

    pub fn notify(&self, text: &str) {
        let mut d = self.data();
        d.uFlags = NIF_INFO;
        copy_wide(&mut d.szInfoTitle, "Paddock");
        copy_wide(&mut d.szInfo, text);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.data());
            let _ = DestroyIcon(self.icon);
        }
    }
}

fn make_icon() -> HICON {
    unsafe {
        let px = GetSystemMetrics(SM_CXSMICON);
        let Some(color) = paint::tray_pixels(px) else { return HICON::default() };
        let mask = CreateBitmap(px, px, 1, 1, None);
        let info = ICONINFO { fIcon: true.into(), hbmMask: mask, hbmColor: color, ..Default::default() };
        let icon = CreateIconIndirect(&info).unwrap_or_default();
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        icon
    }
}

/// Shows a popup menu at the cursor and returns the chosen id. `None` in `entries` is a separator.
/// Runs a message loop: the caller must not hold the app state.
pub fn popup(owner: HWND, entries: &[Option<(usize, &str, bool)>]) -> usize {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return 0 };
        for e in entries {
            let _ = match e {
                Some((id, text, checked)) => {
                    let flags = if *checked { MF_STRING | MF_CHECKED } else { MF_STRING };
                    AppendMenuW(menu, flags, *id, PCWSTR(wide(text).as_ptr()))
                }
                None => AppendMenuW(menu, MF_SEPARATOR, 0, None),
            };
        }
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        // Without this, a click elsewhere would not close the menu.
        let _ = SetForegroundWindow(owner);
        let id = TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, p.x, p.y, owner, None).0;
        let _ = PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        id as usize
    }
}

pub fn menu(owner: HWND, c: &Checks) -> Option<Command> {
    use Command::*;
    let all = [NewFence, NewPortal, HideShow, ClassicMenu, ReplaceIcons, StartWithWindows, Exit];
    let hide = if c.hidden { "Show fences and icons" } else { "Hide fences and icons" };
    let id = popup(owner, &[
        Some((NewFence as usize, "New fence", false)),
        Some((NewPortal as usize, "New portal...", false)),
        None,
        Some((HideShow as usize, hide, false)),
        Some((ReplaceIcons as usize, "Replace desktop icons", c.replace_icons)),
        Some((ClassicMenu as usize, "Classic right-click menu", c.classic_menu)),
        Some((StartWithWindows as usize, "Start with Windows", c.start_with_windows)),
        None,
        Some((Exit as usize, "Exit", false)),
    ]);
    all.into_iter().find(|c| *c as usize == id)
}
