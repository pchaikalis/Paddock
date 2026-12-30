//! Draws a fence with plain GDI.

use super::{Bitmap, new_dib};
use crate::layout::{self, Grid, ICON, TITLE_H, scale};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::core::w;

const BACK: COLORREF = COLORREF(0x202020);
const TITLE: COLORREF = COLORREF(0x2D2D2D);
const HOVER: COLORREF = COLORREF(0x3C3C3C);
const DIM: COLORREF = COLORREF(0x909090);
const TEXT: COLORREF = COLORREF(0xF0F0F0);
const ACCENT: COLORREF = COLORREF(0xD0A060);

pub struct ItemView<'a> {
    pub label: &'a str,
    pub icon: Option<&'a Bitmap>,
    pub missing: bool,
}

pub struct FenceView<'a> {
    pub title: &'a str,
    pub back: bool,
    pub rolled_up: bool,
    /// Off while fences collapse by themselves.
    pub arrow: bool,
    pub items: Vec<ItemView<'a>>,
    /// Index of `items[0]`: only the visible items are passed in.
    pub first: usize,
    pub grid: Grid,
    pub hover: Option<usize>,
    /// Where a dragged item would land.
    pub marker: Option<usize>,
    pub message: Option<&'a str>,
}

fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

fn fill(dc: HDC, r: RECT, c: COLORREF) {
    unsafe {
        SetDCBrushColor(dc, c);
        FillRect(dc, &r, HBRUSH(GetStockObject(DC_BRUSH).0));
    }
}

fn text(dc: HDC, s: &str, mut r: RECT, c: COLORREF, how: DRAW_TEXT_FORMAT) {
    let mut s: Vec<u16> = s.encode_utf16().collect();
    if s.is_empty() {
        return;
    }
    unsafe {
        SetTextColor(dc, c);
        DrawTextW(dc, &mut s, &mut r, how | DT_NOPREFIX);
    }
}

pub fn font(dpi: u32) -> HFONT {
    // 9 pt is 12 units at 96 DPI.
    unsafe {
        CreateFontW(
            -scale(12, dpi), 0, 0, 0, 400, 0, 0, 0,
            DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"),
        )
    }
}

pub fn paint_fence(target: HDC, width: i32, height: i32, v: &FenceView) {
    unsafe {
        let dc = CreateCompatibleDC(Some(target));
        let bmp = CreateCompatibleBitmap(target, width, height);
        let old_bmp = SelectObject(dc, bmp.into());
        let f = font(v.grid.dpi);
        let old_font = SelectObject(dc, f.into());
        SetBkMode(dc, TRANSPARENT);
        draw(dc, width, height, v);
        let _ = BitBlt(target, 0, 0, width, height, Some(dc), 0, 0, SRCCOPY);
        SelectObject(dc, old_font);
        SelectObject(dc, old_bmp);
        let _ = DeleteObject(f.into());
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
    }
}

fn draw(dc: HDC, width: i32, height: i32, v: &FenceView) {
    let s = |n| scale(n, v.grid.dpi);
    let top = s(TITLE_H);
    fill(dc, rect(0, 0, width, height), BACK);
    if !v.rolled_up {
        for (n, item) in v.items.iter().enumerate() {
            draw_item(dc, v, v.first + n, item, top);
        }
        if let Some(m) = v.marker {
            // At the end of a row, mark the right edge of the item before the gap.
            let c = v.grid.cell(m);
            let prev = v.grid.cell(m.saturating_sub(1));
            let (x, y) = if m > 0 && c.x == 0 { (prev.x + prev.w - s(3), prev.y) } else { (c.x, c.y) };
            fill(dc, rect(x, top + y + s(6), s(3), c.h - s(12)), ACCENT);
        }
        if let Some(m) = v.message {
            let r = rect(s(12), top + s(12), width - s(24), height - top - s(24));
            text(dc, m, r, DIM, DT_CENTER | DT_WORDBREAK);
        }
        let max = v.grid.max_scroll();
        if max > 0 {
            let track = v.grid.height;
            let bar = (track * track / (track + max)).max(s(20)).min(track);
            fill(dc, rect(width - s(4), top + (track - bar) * v.grid.scroll / max, s(3), bar), DIM);
        }
    }
    // The title goes last, so scrolled items disappear under it.
    fill(dc, rect(0, 0, width, top), TITLE);
    let side = s(layout::TITLE_H);
    let one_line = DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS;
    let left = if v.back { side } else { s(10) };
    text(dc, v.title, rect(left, 0, width - left - if v.arrow { side } else { s(10) }, top), TEXT, one_line | DT_LEFT);
    if v.arrow {
        text(dc, if v.rolled_up { "\u{25BE}" } else { "\u{25B4}" }, rect(width - side, 0, side, top), DIM, one_line | DT_CENTER);
    }
    if v.back {
        text(dc, "\u{2190}", rect(0, 0, side, top), TEXT, one_line | DT_CENTER);
    }
}

fn draw_item(dc: HDC, v: &FenceView, index: usize, item: &ItemView, top: i32) {
    let s = |n| scale(n, v.grid.dpi);
    let c = v.grid.cell(index);
    let y = top + c.y;
    if v.hover == Some(index) {
        fill(dc, rect(c.x + s(2), y + s(2), c.w - s(4), c.h - s(4)), HOVER);
    }
    let px = s(ICON);
    let (ix, iy) = (c.x + (c.w - px) / 2, y + s(6));
    if let Some(icon) = item.icon {
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: if item.missing { 128 } else { 255 },
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            let src = CreateCompatibleDC(Some(dc));
            let old = SelectObject(src, icon.handle().into());
            let _ = AlphaBlend(dc, ix, iy, px, px, src, 0, 0, icon.px, icon.px, blend);
            SelectObject(src, old);
            let _ = DeleteDC(src);
        }
    }
    let label = rect(c.x + s(4), iy + px + s(2), c.w - s(8), s(32));
    text(dc, item.label, label, if item.missing { DIM } else { TEXT }, DT_CENTER | DT_WORDBREAK | DT_EDITCONTROL | DT_END_ELLIPSIS);
}

/// The tray icon: four small tiles. Drawn here, so there is no image file to ship.
pub fn tray_pixels(px: i32) -> Option<HBITMAP> {
    let (bmp, bits) = new_dib(px, px)?;
    let (gap, edge) = ((px / 8).max(1), px / 16);
    let tile = (px - gap - 2 * edge) / 2;
    for y in 0..px {
        for x in 0..px {
            let inside = |v: i32| {
                let v = v - edge;
                (0..tile).contains(&v) || (tile + gap..2 * tile + gap).contains(&v)
            };
            if inside(x) && inside(y) {
                let accent = x < px / 2 && y < px / 2;
                let bgra: [u8; 4] = if accent { [0xD0, 0xA0, 0x60, 0xFF] } else { [0xF0, 0xF0, 0xF0, 0xFF] };
                unsafe { std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits.offset(((y * px + x) * 4) as isize), 4) };
            }
        }
    }
    Some(bmp)
}
