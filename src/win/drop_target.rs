//! Accepts programs, files and folders dropped on a shortcut fence. Only links are taken.

use crate::items::full_target;
use crate::model::ItemRef;
use crate::portal::display_name;
use std::path::Path;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::*;
use windows::core::{Ref, Result, implement};

#[implement(IDropTarget)]
struct Target {
    accept: bool,
    fence: u64,
    on_drop: fn(u64, Vec<ItemRef>),
    on_over: fn(u64, bool),
}

/// Never "move": with that, the source could delete the original.
fn effect(accept: bool, allowed: DROPEFFECT) -> DROPEFFECT {
    let first = [DROPEFFECT_LINK, DROPEFFECT_COPY].into_iter().find(|e| allowed.0 & e.0 != 0);
    first.filter(|_| accept).unwrap_or(DROPEFFECT_NONE)
}

/// `accept` false shows the "not allowed" cursor, for portals.
/// `on_over` hears when a drag arrives and when it has left or was dropped.
pub fn register(hwnd: HWND, accept: bool, fence: u64, on_drop: fn(u64, Vec<ItemRef>), on_over: fn(u64, bool)) -> Result<()> {
    let target: IDropTarget = Target { accept, fence, on_drop, on_over }.into();
    unsafe { RegisterDragDrop(hwnd, &target) }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, _: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        unsafe { *e = effect(self.accept, *e) };
        (self.on_over)(self.fence, true);
        Ok(())
    }

    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        unsafe { *e = effect(self.accept, *e) };
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        (self.on_over)(self.fence, false);
        Ok(())
    }

    fn Drop(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        unsafe { *e = effect(self.accept, *e) };
        if unsafe { *e } != DROPEFFECT_NONE {
            let items = data.ok().and_then(|d| read_items(d).or_else(|_| read_files(d)));
            match items {
                Ok(items) => (self.on_drop)(self.fence, items),
                Err(_) => unsafe { *e = DROPEFFECT_NONE },
            }
        }
        (self.on_over)(self.fence, false);
        Ok(())
    }
}

fn read_items(data: &IDataObject) -> Result<Vec<ItemRef>> {
    unsafe {
        let array: IShellItemArray = SHCreateShellItemArrayFromDataObject(data)?;
        let mut items = Vec::new();
        for i in 0..array.GetCount()? {
            let item = array.GetItemAt(i)?;
            let target = full_target(name(&item, SIGDN_DESKTOPABSOLUTEPARSING)?);
            let label = name(&item, SIGDN_NORMALDISPLAY).unwrap_or_else(|_| target.clone());
            items.push(ItemRef::link(target, label));
        }
        Ok(items)
    }
}

/// The plain list of files, all that many programs offer.
fn read_files(data: &IDataObject) -> Result<Vec<ItemRef>> {
    let format = FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    unsafe {
        let mut medium = data.GetData(&format)?;
        let list = HDROP(medium.u.hGlobal.0);
        let mut items = Vec::new();
        for i in 0..DragQueryFileW(list, u32::MAX, None) {
            let mut path = vec![0u16; DragQueryFileW(list, i, None) as usize + 1];
            DragQueryFileW(list, i, Some(&mut path));
            let target = super::from_wide(&path);
            let file = Path::new(&target).file_name().map_or(target.clone(), |n| n.to_string_lossy().into_owned());
            items.push(ItemRef::link(target.clone(), display_name(&file).to_string()));
        }
        ReleaseStgMedium(&mut medium);
        Ok(items)
    }
}

pub fn name(item: &IShellItem, kind: SIGDN) -> Result<String> {
    unsafe {
        let p = item.GetDisplayName(kind)?;
        let s = String::from_utf16_lossy(p.as_wide());
        CoTaskMemFree(Some(p.0 as *const _));
        Ok(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_first_copies_second_never_moves() {
        let all = DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK;
        assert_eq!(effect(true, all), DROPEFFECT_LINK);
        assert_eq!(effect(true, DROPEFFECT_COPY | DROPEFFECT_MOVE), DROPEFFECT_COPY);
        assert_eq!(effect(true, DROPEFFECT_MOVE), DROPEFFECT_NONE);
        assert_eq!(effect(false, all), DROPEFFECT_NONE);
    }
}
