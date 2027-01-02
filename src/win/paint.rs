//! Draws a fence with plain GDI.

use super::{Bitmap, new_dib};
use crate::layout::{Grid, Rect, TITLE_H, scale};
use crate::style::{Rgb, Style, Align, blend, coverage, even_out, round_edge, title_span};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow};
use windows::core::w;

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
    pub style: Style,
    pub at_bottom: bool,
    /// Where the title bar and the items start, from the top of the window.
    pub title_top: i32,
    pub body_top: i32,
}

fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

pub fn color(c: Rgb) -> COLORREF {
    COLORREF(u32::from_le_bytes([c[0], c[1], c[2], 0]))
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

fn text_width(dc: HDC, s: &str) -> i32 {
    let s: Vec<u16> = s.encode_utf16().collect();
    let mut size = SIZE::default();
    unsafe {
        let _ = GetTextExtentPoint32W(dc, &s, &mut size);
    }
    size.cx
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

/// A bitmap with its own drawing context.
pub struct Layer {
    pub dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    len: usize,
}

impl Layer {
    pub fn new(w: i32, h: i32) -> Option<Layer> {
        let (bmp, bits) = new_dib(w, h)?;
        unsafe {
            let dc = CreateCompatibleDC(None);
            let old = SelectObject(dc, bmp.into());
            Some(Layer { dc, bmp, old, bits, len: (w * h * 4) as usize })
        }
    }

    pub fn pixels(&mut self) -> &mut [u8] {
        unsafe {
            // GDI may still have drawing to finish.
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, self.len)
        }
    }
}

impl Drop for Layer {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

/// A fence drawn and ready to be shown, whole or in part, as often as needed.
pub struct Picture {
    layer: Layer,
    w: i32,
    h: i32,
    radius: i32,
}

pub fn draw_fence(w: i32, h: i32, v: &FenceView) -> Option<Picture> {
    if w <= 0 || h <= 0 {
        return None;
    }
    let (mut black, mut white) = (Layer::new(w, h)?, Layer::new(w, h)?);
    unsafe {
        let f = font(v.grid.dpi);
        for (l, back) in [(&black, COLORREF(0)), (&white, COLORREF(0xFFFFFF))] {
            let old = SelectObject(l.dc, f.into());
            SetBkMode(l.dc, TRANSPARENT);
            fill(l.dc, rect(0, 0, w, h), back);
            draw(l.dc, w, h, v);
            SelectObject(l.dc, old);
        }
        let _ = DeleteObject(f.into());
    }
    finish(black.pixels(), white.pixels(), w, h, v);
    Some(Picture { layer: black, w, h, radius: v.style.corner(w, h, v.grid.dpi) })
}

impl Picture {
    /// Puts it on the screen at `r`, position, size and contents in one step. If `r` is less high,
    /// only the part next to the title shows: `from_top` or from the bottom. `strength` is the
    /// opacity of the whole, of 255.
    pub fn put(&mut self, hwnd: HWND, r: Rect, from_top: bool, strength: u8) {
        let h = r.h.clamp(1, self.h);
        let first = if from_top { 0 } else { self.h - h };
        // The edge where it is cut gets round corners too, only for this time.
        let radius = if h < self.h { self.radius.min(h / 2) } else { 0 };
        let row = self.w as usize * 4;
        let edge = if from_top { h - radius } else { first } as usize * row;
        let edge = edge..edge + radius as usize * row;
        let whole = self.layer.pixels()[edge.clone()].to_vec();
        round_edge(&mut self.layer.pixels()[edge.clone()], self.w, radius, !from_top);
        let (at, size, from) = (POINT { x: r.x, y: r.y }, SIZE { cx: self.w, cy: h }, POINT { x: 0, y: first });
        unsafe {
            let _ = UpdateLayeredWindow(hwnd, None, Some(&at), Some(&size), Some(self.layer.dc), Some(&from), COLORREF(0), Some(&solid(strength)), ULW_ALPHA);
        }
        self.layer.pixels()[edge].copy_from_slice(&whole);
    }
}

/// Shows all of a drawing at `r`. False if Windows refuses.
pub fn put(hwnd: HWND, r: Rect, layer: &Layer, strength: u8) -> bool {
    let (at, size) = (POINT { x: r.x, y: r.y }, SIZE { cx: r.w, cy: r.h });
    unsafe {
        UpdateLayeredWindow(hwnd, None, Some(&at), Some(&size), Some(layer.dc), Some(&POINT::default()), COLORREF(0), Some(&solid(strength)), ULW_ALPHA).is_ok()
    }
}

/// Changes only the opacity of what the window shows.
pub fn fade(hwnd: HWND, strength: u8) {
    unsafe {
        let _ = UpdateLayeredWindow(hwnd, None, None, None, None, None, COLORREF(0), Some(&solid(strength)), ULW_ALPHA);
    }
}

fn solid(strength: u8) -> BLENDFUNCTION {
    BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: strength, AlphaFormat: AC_SRC_ALPHA as u8 }
}

/// Turns the two drawings into one with real transparency, in `black`.
fn finish(black: &mut [u8], white: &[u8], w: i32, h: i32, v: &FenceView) {
    let (dpi, look) = (v.grid.dpi, v.style);
    let radius = look.corner(w, h, dpi);
    let title = v.title_top..v.title_top + scale(TITLE_H, dpi);
    let hover = v.hover.map(|i| hover_rect(v, i));
    // Most of a fence is empty, so that pixel is worked out only once for each background.
    let empty = |c: Rgb| (c, blend(c, look.opacity, [0; 4], [255; 4], 255));
    let (title_back, hover_back, plain_back) = (empty(look.title), empty(look.hover()), empty(look.back));
    for y in 0..h {
        let round = y < radius || y >= h - radius;
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            let (back, done) = if title.contains(&y) {
                title_back
            } else if hover.is_some_and(|r| r.contains(x, y)) {
                hover_back
            } else {
                plain_back
            };
            let inside = if round { coverage(x, y, w, h, radius) } else { 255 };
            if inside == 255 && black[i..i + 3] == [0; 3] && white[i..i + 3] == [255; 3] {
                black[i..i + 4].copy_from_slice(&done);
                continue;
            }
            let at = |p: &[u8]| [p[i], p[i + 1], p[i + 2], 0];
            let (b, w) = even_out(at(black), at(white), look.text);
            let pixel = blend(back, look.opacity, b, w, inside);
            black[i..i + 4].copy_from_slice(&pixel);
        }
    }
}

fn hover_rect(v: &FenceView, index: usize) -> Rect {
    let s = |n| scale(n, v.grid.dpi);
    let c = v.grid.cell(index);
    Rect { x: c.x + s(2), y: v.body_top + c.y + s(2), w: c.w - s(4), h: c.h - s(4) }
}

/// Everything but the backgrounds, which `finish` adds.
fn draw(dc: HDC, width: i32, height: i32, v: &FenceView) {
    let s = |n| scale(n, v.grid.dpi);
    let (top, bar_h) = (v.body_top, s(TITLE_H));
    let (faint, ink) = (color(v.style.faint()), color(v.style.text));
    if !v.rolled_up {
        // Scrolled items end where the title begins.
        unsafe {
            SaveDC(dc);
            IntersectClipRect(dc, 0, top, width, top + v.grid.height);
        }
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
            let r = rect(s(12), top + s(12), width - s(24), height - bar_h - s(24));
            text(dc, m, r, faint, DT_CENTER | DT_WORDBREAK);
        }
        let max = v.grid.max_scroll();
        if max > 0 {
            let track = v.grid.height;
            let bar = (track * track / (track + max)).max(s(20)).min(track);
            fill(dc, rect(width - s(4), top + (track - bar) * v.grid.scroll / max, s(3), bar), faint);
        }
        unsafe {
            let _ = RestoreDC(dc, -1);
        }
    }
    let side = bar_h;
    let one_line = DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS;
    let left = if v.back { side } else { s(10) };
    let y = v.title_top;
    let how = match v.style.align {
        Align::Left => DT_LEFT,
        Align::Center => DT_CENTER,
        Align::Right => DT_RIGHT,
    };
    let (from, to) = title_span(width, left, if v.arrow { side } else { s(10) }, text_width(dc, v.title), v.style.align);
    text(dc, v.title, rect(from, y, to - from, bar_h), ink, one_line | how);
    if v.arrow {
        // Points to where the items appear or go.
        let up = v.rolled_up == v.at_bottom;
        text(dc, if up { "\u{25B4}" } else { "\u{25BE}" }, rect(width - side, y, side, bar_h), faint, one_line | DT_CENTER);
    }
    if v.back {
        text(dc, "\u{2190}", rect(0, y, side, bar_h), ink, one_line | DT_CENTER);
    }
}

fn draw_item(dc: HDC, v: &FenceView, index: usize, item: &ItemView, top: i32) {
    let s = |n| scale(n, v.grid.dpi);
    let c = v.grid.cell(index);
    let y = top + c.y;
    let px = s(v.grid.icon);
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
    text(dc, item.label, label, color(if item.missing { v.style.faint() } else { v.style.text }), DT_CENTER | DT_WORDBREAK | DT_EDITCONTROL | DT_END_ELLIPSIS);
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
