//! Accepts programs, files and folders dropped on a shortcut fence. Only links are taken.

use crate::model::ItemRef;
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
}

/// Never "move": with that, the source could delete the original.
fn effect(accept: bool, allowed: DROPEFFECT) -> DROPEFFECT {
    let first = [DROPEFFECT_LINK, DROPEFFECT_COPY].into_iter().find(|e| allowed.0 & e.0 != 0);
    first.filter(|_| accept).unwrap_or(DROPEFFECT_NONE)
}

/// `accept` false shows the "not allowed" cursor, for portals.
pub fn register(hwnd: HWND, accept: bool, fence: u64, on_drop: fn(u64, Vec<ItemRef>)) -> Result<()> {
    let target: IDropTarget = Target { accept, fence, on_drop }.into();
    unsafe { RegisterDragDrop(hwnd, &target) }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, _: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        unsafe { *e = effect(self.accept, *e) };
        Ok(())
    }

    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        unsafe { *e = effect(self.accept, *e) };
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        Ok(())
    }

    fn Drop(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        unsafe { *e = effect(self.accept, *e) };
        if unsafe { *e } != DROPEFFECT_NONE {
            let items = read_items(data.ok()?)?;
            (self.on_drop)(self.fence, items);
        }
        Ok(())
    }
}

fn read_items(data: &IDataObject) -> Result<Vec<ItemRef>> {
    unsafe {
        let array: IShellItemArray = SHCreateShellItemArrayFromDataObject(data)?;
        let mut items = Vec::new();
        for i in 0..array.GetCount()? {
            let item = array.GetItemAt(i)?;
            let target = name(&item, SIGDN_DESKTOPABSOLUTEPARSING)?;
            let label = name(&item, SIGDN_NORMALDISPLAY).unwrap_or_else(|_| target.clone());
            items.push(ItemRef { target, label });
        }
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
