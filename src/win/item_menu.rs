//! Shows the normal Windows menu for a file. Runs in the helper process only.

use super::{helper, ui, wide};
use crate::items::{MenuMode, MenuResult, is_blocked};
use std::cell::RefCell;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Interface, PCSTR, PCWSTR, PSTR, Result, w};

const FIRST: u32 = 1;
const LAST: u32 = 0x7FFF;
const REMOVE: u32 = 0x8000;

thread_local! {
    static MENU: RefCell<Option<IContextMenu2>> = const { RefCell::new(None) };
}

pub fn helper_main(mode: MenuMode, x: i32, y: i32, target: &str) -> MenuResult {
    show(mode, x, y, target).unwrap_or(MenuResult::Failed)
}

fn show(mode: MenuMode, x: i32, y: i32, target: &str) -> Result<MenuResult> {
    unsafe {
        // Windows such as Properties hold this reference for as long as they are open.
        let mut users = 0;
        let mut process_ref = None;
        SHCreateThreadRef(&mut users, &mut process_ref)?;
        SHSetThreadRef(process_ref.as_ref())?;
        SHSetInstanceExplorer(process_ref.as_ref());

        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(target), None)?;
        let shell_menu: IContextMenu = item.BindToHandler(None, &BHID_SFUIObject)?;
        let owner = window()?;
        ui::theme_menus();
        let menu = CreatePopupMenu()?;
        shell_menu.QueryContextMenu(menu, 0, FIRST, LAST, CMF_NORMAL | CMF_CANRENAME).ok()?;
        remove_blocked(menu, &shell_menu, mode);
        if mode == MenuMode::Shortcut {
            InsertMenuW(menu, 0, MF_BYPOSITION | MF_STRING, REMOVE as usize, w!("Remove from fence"))?;
            InsertMenuW(menu, 1, MF_BYPOSITION | MF_SEPARATOR, 0, None)?;
        }
        MENU.set(shell_menu.cast().ok());
        let _ = SetForegroundWindow(owner);
        let id = TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, x, y, owner, None).0 as u32;
        MENU.set(None);
        // The app may need the keyboard next, for renaming.
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        if id == 0 {
            return Ok(MenuResult::Done);
        }
        if id == REMOVE {
            return Ok(MenuResult::RemoveFromFence);
        }
        let name = verb(&shell_menu, id - FIRST);
        if is_blocked(mode, &name) {
            return Ok(MenuResult::Done);
        }
        if name.eq_ignore_ascii_case("rename") {
            return Ok(MenuResult::Rename);
        }
        helper::print(".");
        let which = (id - FIRST) as usize;
        let info = CMINVOKECOMMANDINFOEX {
            cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32,
            fMask: SEE_MASK_UNICODE | CMIC_MASK_PTINVOKE,
            hwnd: owner,
            lpVerb: PCSTR(which as *const u8),
            lpVerbW: PCWSTR(which as *const u16),
            nShow: SW_SHOWNORMAL.0,
            ptInvoke: POINT { x, y },
            ..Default::default()
        };
        let result = shell_menu.InvokeCommand(&info as *const _ as *const CMINVOKECOMMANDINFO);
        drop(shell_menu);
        drop(item);
        // Stay while something other than us (the 1) uses this process, like a Properties window.
        let mut msg = MSG::default();
        while std::ptr::read_volatile(&users) > 1 && GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        SHSetInstanceExplorer(None);
        let _ = SHSetThreadRef(None);
        drop(process_ref);
        // Cancelling "Delete?" also arrives as an error, and is no failure.
        let _ = result;
        Ok(MenuResult::Done)
    }
}

fn verb(m: &IContextMenu, index: u32) -> String {
    let mut b = [0u16; 128];
    let ok = unsafe { m.GetCommandString(index as usize, GCS_VERBW, None, PSTR(b.as_mut_ptr() as *mut u8), b.len() as u32) };
    if ok.is_ok() { super::from_wide(&b) } else { String::new() }
}

unsafe fn remove_blocked(menu: HMENU, shell_menu: &IContextMenu, mode: MenuMode) {
    unsafe {
        for pos in (0..GetMenuItemCount(Some(menu))).rev() {
            let id = GetMenuItemID(menu, pos);
            if (FIRST..=LAST).contains(&id) && is_blocked(mode, &verb(shell_menu, id - FIRST)) {
                let _ = DeleteMenu(menu, pos as u32, MF_BYPOSITION);
            }
        }
        // Do not leave two lines next to each other, or one at the end.
        let mut below_is_line = true;
        for pos in (0..GetMenuItemCount(Some(menu))).rev() {
            let line = GetMenuState(menu, pos as u32, MF_BYPOSITION) & MF_SEPARATOR.0 != 0 && GetSubMenu(menu, pos).is_invalid();
            if line && below_is_line {
                let _ = DeleteMenu(menu, pos as u32, MF_BYPOSITION);
            }
            below_is_line = line;
        }
    }
}

fn window() -> Result<HWND> {
    unsafe {
        let inst = GetModuleHandleW(None)?;
        let class = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst.into(), lpszClassName: w!("PaddockMenu"), ..Default::default() };
        RegisterClassW(&class);
        let title = wide("Paddock");
        CreateWindowExW(WS_EX_TOOLWINDOW, w!("PaddockMenu"), PCWSTR(title.as_ptr()), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst.into()), None)
    }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        // Submenus such as "Send to" and "Open with" are filled and drawn by the shell.
        if matches!(msg, WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR) {
            let menu = MENU.with_borrow(|m| m.clone());
            if let Some(m) = menu {
                let mut r = LRESULT(0);
                let ok = match m.cast::<IContextMenu3>() {
                    Ok(m3) => m3.HandleMenuMsg2(msg, wp, lp, Some(&mut r)),
                    Err(_) => m.HandleMenuMsg(msg, wp, lp),
                };
                if ok.is_ok() {
                    return if msg == WM_MENUCHAR { r } else { LRESULT((msg != WM_INITMENUPOPUP) as isize) };
                }
            }
        }
        DefWindowProcW(h, msg, wp, lp)
    }
}
