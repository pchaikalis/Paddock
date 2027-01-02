//! The look of Paddock's own windows. The controls are ordinary Windows ones, so the keyboard and
//! screen readers work as anywhere; only their drawing is ours (`NM_CUSTOMDRAW`).

use super::paint::{Layer, color};
use super::{from_wide, wide};
use crate::layout::{Rect, scale};
use crate::style::{Rgb, coverage, ink_on, stand_out};
use crate::taskbar::{Layout, Theme};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PCSTR, PCWSTR, Result, w};

/// WM_USER, which the `windows` crate does not name.
pub const TBM_GETPOS: u32 = WM_USER;

/// The colours in use now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub dark: bool,
    pub back: Rgb,
    pub card: Rgb,
    /// Under the mouse, or selected.
    pub hot: Rgb,
    pub line: Rgb,
    pub text: Rgb,
    pub faint: Rgb,
    pub accent: Rgb,
    pub on_accent: Rgb,
}

fn setting(path: PCWSTR, name: PCWSTR) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    unsafe { RegGetValueW(HKEY_CURRENT_USER, path, name, RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as *mut _), Some(&mut n)) }.is_ok().then_some(v)
}

fn bytes(c: u32) -> Rgb {
    let b = c.to_le_bytes();
    [b[0], b[1], b[2]]
}

/// Lets the menus of this process be dark when apps are. Windows has no documented way: these are
/// SetPreferredAppMode (1: as the user chose) and FlushMenuThemes. Without them menus stay light.
pub fn theme_menus() {
    unsafe {
        let Ok(lib) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else { return };
        let find = |n: usize| GetProcAddress(lib, PCSTR(n as *const u8));
        if let (Some(mode), Some(flush)) = (find(135), find(136)) {
            std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn(i32) -> i32>(mode)(1);
            std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn()>(flush)();
        }
    }
}

pub fn high_contrast() -> bool {
    let mut hc = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    let asked = unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, Some(&mut hc as *mut _ as *mut _), Default::default()) };
    asked.is_ok() && hc.dwFlags.contains(HCF_HIGHCONTRASTON)
}

/// Windows shows see-through surfaces. Never in high contrast.
pub fn transparency() -> bool {
    !high_contrast() && setting(w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"), w!("EnableTransparency")) != Some(0)
}

/// The taskbar is dark. Programs can have the other mode.
pub fn dark_taskbar() -> bool {
    setting(w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"), w!("SystemUsesLightTheme")) == Some(0)
}

impl Look {
    pub fn now() -> Look {
        if high_contrast() {
            let c = |i| bytes(unsafe { GetSysColor(i) });
            let (back, text) = (c(COLOR_WINDOW), c(COLOR_WINDOWTEXT));
            return Look { dark: false, back, card: back, hot: back, line: text, text, faint: text, accent: c(COLOR_HIGHLIGHT), on_accent: c(COLOR_HIGHLIGHTTEXT) };
        }
        let light = setting(w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"), w!("AppsUseLightTheme")) != Some(0);
        let accent = setting(w!(r"Software\Microsoft\Windows\DWM"), w!("AccentColor")).map_or([0, 0x78, 0xD4], bytes);
        Look::of(!light, accent)
    }

    fn of(dark: bool, accent: Rgb) -> Look {
        let g = |v| [v; 3];
        let l = if dark {
            Look { dark, back: g(0x20), card: g(0x2B), hot: g(0x35), line: g(0x48), text: g(0xFF), faint: g(0xB8), accent, on_accent: accent }
        } else {
            Look { dark, back: g(0xF3), card: g(0xFD), hot: g(0xEA), line: g(0xD8), text: g(0x1A), faint: g(0x5E), accent, on_accent: accent }
        };
        let accent = stand_out(accent, l.hot);
        Look { accent, on_accent: ink_on(accent), ..l }
    }
}

pub struct Fonts {
    pub body: HFONT,
    pub small: HFONT,
    pub head: HFONT,
    pub icon: HFONT,
}

impl Fonts {
    pub fn new(dpi: u32) -> Fonts {
        let f = |name: PCWSTR, size, weight| unsafe {
            CreateFontW(-scale(size, dpi), 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, name)
        };
        Fonts { body: f(w!("Segoe UI"), 14, 400), small: f(w!("Segoe UI"), 12, 400), head: f(w!("Segoe UI"), 20, 600), icon: f(w!("Segoe Fluent Icons"), 16, 400) }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        for f in [self.body, self.small, self.head, self.icon] {
            unsafe {
                let _ = DeleteObject(f.into());
            }
        }
    }
}

/// Drawn in memory, then shown at once, so nothing flickers.
pub struct Canvas {
    layer: Layer,
    w: i32,
    h: i32,
}

impl Canvas {
    pub fn new(w: i32, h: i32, back: Rgb) -> Option<Canvas> {
        let mut c = Canvas { layer: (w > 0 && h > 0).then(|| Layer::new(w, h))??, w, h };
        c.round(Rect { x: 0, y: 0, w, h }, 0, back);
        Some(c)
    }

    pub fn round(&mut self, r: Rect, radius: i32, c: Rgb) {
        let (w, h) = (self.w, self.h);
        let radius = radius.min(r.w / 2).min(r.h / 2);
        let px = self.layer.pixels();
        for y in r.y.max(0)..(r.y + r.h).min(h) {
            for x in r.x.max(0)..(r.x + r.w).min(w) {
                let part = coverage(x - r.x, y - r.y, r.w, r.h, radius);
                let i = ((y * w + x) * 4) as usize;
                for (k, v) in [c[2], c[1], c[0]].into_iter().enumerate() {
                    let under = px[i + k] as u32;
                    px[i + k] = ((v as u32 * part + under * (255 - part) + 127) / 255) as u8;
                }
            }
        }
    }

    /// A filled shape with a line around it.
    pub fn framed(&mut self, r: Rect, radius: i32, width: i32, line: Rgb, inside: Rgb) {
        self.round(r, radius, line);
        let r = Rect { x: r.x + width, y: r.y + width, w: r.w - 2 * width, h: r.h - 2 * width };
        self.round(r, radius - width, inside);
    }

    pub fn text(&self, f: HFONT, s: &str, r: Rect, c: Rgb, how: DRAW_TEXT_FORMAT) {
        let mut s: Vec<u16> = s.encode_utf16().collect();
        let mut r = RECT { left: r.x, top: r.y, right: r.x + r.w, bottom: r.y + r.h };
        unsafe {
            let old = SelectObject(self.layer.dc, f.into());
            SetBkMode(self.layer.dc, TRANSPARENT);
            SetTextColor(self.layer.dc, color(c));
            DrawTextW(self.layer.dc, &mut s, &mut r, how | DT_NOPREFIX | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
            SelectObject(self.layer.dc, old);
        }
    }

    fn show(self, dc: HDC) {
        unsafe {
            let _ = BitBlt(dc, 0, 0, self.w, self.h, Some(self.layer.dc), 0, 0, SRCCOPY);
        }
    }
}

fn client(h: HWND) -> (i32, i32) {
    let mut r = RECT::default();
    unsafe {
        let _ = GetClientRect(h, &mut r);
    }
    (r.right, r.bottom)
}

/// Answers WM_PAINT for the window itself.
pub fn paint_window(h: HWND, look: &Look, draw: impl FnOnce(&mut Canvas)) {
    let mut ps = PAINTSTRUCT::default();
    let (cx, cy) = client(h);
    unsafe {
        let dc = BeginPaint(h, &mut ps);
        if let Some(mut c) = Canvas::new(cx, cy, look.back) {
            draw(&mut c);
            c.show(dc);
        }
        let _ = EndPaint(h, &ps);
    }
}

/// Gives the title bar the same theme, and draws everything again.
pub fn frame(h: HWND, look: &Look) {
    let dark = BOOL::from(look.dark);
    unsafe {
        let _ = DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as *const _, 4);
        let _ = RedrawWindow(Some(h), None, None, RDW_INVALIDATE | RDW_ALLCHILDREN);
    }
}

pub fn add(h: HWND, class: PCWSTR, text: &str, style: u32, r: Rect, id: i32) -> Result<HWND> {
    unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0), class, PCWSTR(wide(text).as_ptr()), WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style),
            r.x, r.y, r.w, r.h, Some(h), Some(HMENU(id as usize as *mut _)), Some(GetModuleHandleW(None)?.into()), None,
        )
    }
}

/// Added to a slider's id: its label.
pub const LABEL: i32 = 100;

/// `name` is for screen readers. They read it from a label before the slider, which takes no room.
pub fn slider(h: HWND, name: &str, r: Rect, id: i32, (min, max): (u32, u32), page: isize) -> Result<HWND> {
    // The arrow keys of a group of choices before it must not get here.
    add(h, WC_STATICW, name, WS_GROUP.0, Rect { w: 0, h: 0, ..r }, id + LABEL)?;
    let c = add(h, TRACKBAR_CLASSW, name, WS_TABSTOP.0 | TBS_NOTICKS, r, id)?;
    unsafe {
        SendMessageW(c, TBM_SETRANGEMIN, Some(WPARAM(0)), Some(LPARAM(min as isize)));
        SendMessageW(c, TBM_SETRANGEMAX, Some(WPARAM(0)), Some(LPARAM(max as isize)));
        SendMessageW(c, TBM_SETPAGESIZE, None, Some(LPARAM(page)));
    }
    Ok(c)
}

/// For a slider whose knob has moved, also by hand: Windows paints only the place of its own knob,
/// which is narrower than ours.
pub fn repaint(slider: HWND) {
    let _ = unsafe { InvalidateRect(Some(slider), None, true) };
}

pub fn set_range(h: HWND, id: i32, (min, max): (u32, u32)) {
    if let Ok(c) = unsafe { GetDlgItem(Some(h), id) } {
        unsafe {
            let get = |m| SendMessageW(c, m, None, None).0;
            if (get(TBM_GETRANGEMIN), get(TBM_GETRANGEMAX)) == (min as isize, max as isize) {
                return;
            }
            SendMessageW(c, TBM_SETRANGEMIN, Some(WPARAM(0)), Some(LPARAM(min as isize)));
            // Only with a redraw does the thumb move.
            SendMessageW(c, TBM_SETRANGEMAX, Some(WPARAM(1)), Some(LPARAM(max as isize)));
        }
        repaint(c);
    }
}

pub fn position(h: HWND, id: i32) -> Option<u32> {
    let c = unsafe { GetDlgItem(Some(h), id) }.ok()?;
    Some(unsafe { SendMessageW(c, TBM_GETPOS, None, None) }.0 as u32)
}

pub fn set_position(h: HWND, id: i32, value: u32) {
    if position(h, id).is_some_and(|p| p != value)
        && let Ok(c) = unsafe { GetDlgItem(Some(h), id) }
    {
        unsafe { SendMessageW(c, TBM_SETPOS, Some(WPARAM(1)), Some(LPARAM(value as isize))) };
        repaint(c);
    }
}

pub enum Kind<'a> {
    /// A whole row with a switch at its end. The explanation is the text below its name.
    Switch(&'a str),
    /// A category, with its picture.
    Category(&'a str),
    /// One of a few choices next to each other.
    Choice(&'a str),
    /// A taskbar layout, with a drawing of it above its name.
    Layout(Layout),
    /// A theme for it and its name, the same way. True: for the Start menu.
    Theme(Theme, &'a str, bool),
    Push,
    /// Shows a colour.
    Swatch(Rgb),
    Slider,
}

fn name(h: HWND) -> String {
    let mut b = [0u16; 128];
    unsafe { GetWindowTextW(h, &mut b) };
    from_wide(&b)
}

/// Answers NM_CUSTOMDRAW. `under` is the colour behind the control.
pub fn draw(d: &NMCUSTOMDRAW, look: &Look, fonts: &Fonts, dpi: u32, under: Rgb, kind: Kind) -> LRESULT {
    if d.dwDrawStage != CDDS_PREPAINT && d.dwDrawStage != CDDS_PREERASE {
        return LRESULT(CDRF_DODEFAULT as isize);
    }
    let s = |n| scale(n, dpi);
    let h = d.hdr.hwndFrom;
    let (cx, cy) = client(h);
    let Some(mut c) = Canvas::new(cx, cy, under) else { return LRESULT(CDRF_DODEFAULT as isize) };
    let has = |f: NMCUSTOMDRAW_DRAW_STATE_FLAGS| d.uItemState.contains(f);
    let on = unsafe { SendMessageW(h, BM_GETCHECK, None, None) }.0 == BST_CHECKED.0 as isize;
    let whole = Rect { x: 0, y: 0, w: cx, h: cy };
    let (hot, down) = (has(CDIS_HOT), has(CDIS_SELECTED));
    let off = has(CDIS_DISABLED);
    let ink = if off { look.line } else { look.text };
    // For what is still worth reading while it is off.
    let pale = if off { look.faint } else { look.text };
    match kind {
        Kind::Switch(about) => {
            c.framed(whole, s(6), s(1), if look.card == look.back { look.line } else { look.card }, if hot { look.hot } else { look.card });
            let (sw, sh) = (s(40), s(20));
            let r = Rect { x: cx - sw - s(16), y: (cy - sh) / 2, w: sw, h: sh };
            let room = r.x - s(32);
            c.text(fonts.body, &name(h), Rect { x: s(16), y: s(9), w: room, h: s(20) }, pale, DT_LEFT);
            c.text(fonts.small, about, Rect { x: s(16), y: s(30), w: room, h: s(18) }, look.faint, DT_LEFT);
            let k = if down { s(14) } else { s(12) };
            let knob = |x| Rect { x, y: r.y + (sh - k) / 2, w: k, h: k };
            let gap = (sh - k) / 2;
            if on && off {
                c.round(r, sh / 2, look.line);
                c.round(knob(r.x + sw - k - gap), k / 2, look.card);
            } else if on {
                c.round(r, sh / 2, look.accent);
                c.round(knob(r.x + sw - k - gap), k / 2, look.on_accent);
            } else {
                c.framed(r, sh / 2, s(1), look.faint, if hot { look.hot } else { look.card });
                c.round(knob(r.x + gap), k / 2, look.faint);
            }
        }
        Kind::Category(icon) => {
            if on || hot {
                c.framed(whole, s(5), s(1), if look.hot == look.back { look.line } else { look.hot }, look.hot);
            }
            if on {
                c.round(Rect { x: 0, y: (cy - s(16)) / 2, w: s(3), h: s(16) }, s(2), look.accent);
            }
            c.text(fonts.icon, icon, Rect { x: s(10), y: 0, w: s(24), h: cy }, ink, DT_CENTER);
            c.text(fonts.body, &name(h), Rect { x: s(42), y: 0, w: cx - s(46), h: cy }, ink, DT_LEFT);
        }
        Kind::Layout(l) => {
            let line = if on && off { look.faint } else if on { look.accent } else if look.card == look.back { look.line } else { look.card };
            c.framed(whole, s(6), s(2), line, if hot || down { look.hot } else { look.card });
            let screen = Rect { x: s(16), y: s(8), w: cx - 2 * s(16), h: s(36) };
            c.framed(screen, s(4), s(1), look.line, look.back);
            let icons = if on && !off { look.accent } else { look.faint };
            draw_taskbar(&mut c, l, screen, dpi, look.line, icons);
            c.text(fonts.body, &name(h), Rect { x: 0, y: s(46), w: cx, h: s(22) }, pale, DT_CENTER);
        }
        Kind::Theme(t, label, panel) => {
            let line = if on && off { look.faint } else if on { look.accent } else if look.card == look.back { look.line } else { look.card };
            let inside = if hot || down { look.hot } else { look.card };
            c.framed(whole, s(6), s(2), line, inside);
            let ink = if on && !off { look.accent } else { look.faint };
            let place = if panel { Rect { x: (cx - s(44)) / 2, y: s(12), w: s(44), h: s(44) } } else { Rect { x: s(12), y: s(11), w: cx - 2 * s(12), h: s(16) } };
            draw_theme(&mut c, t, place, if panel { 2 } else { 1 }, dpi, look, inside, ink);
            c.text(fonts.body, label, Rect { x: 0, y: cy - s(26), w: cx, h: s(22) }, pale, DT_CENTER);
        }
        Kind::Choice(_) | Kind::Push => {
            let (line, inside, ink) = if on && off { (look.faint, look.card, look.faint) } else if on { (look.accent, look.accent, look.on_accent) } else { (look.line, if hot || down { look.hot } else { look.card }, ink) };
            c.framed(whole, s(5), s(1), line, inside);
            let own = name(h);
            let label = if let Kind::Choice(l) = kind { l } else { &own };
            c.text(fonts.body, label, whole, ink, DT_CENTER);
        }
        Kind::Swatch(shown) => c.framed(whole, s(5), s(1), if hot { look.text } else { look.faint }, shown),
        Kind::Slider => {
            let mut t = RECT::default();
            unsafe { SendMessageW(h, TBM_GETTHUMBRECT, None, Some(LPARAM(&mut t as *mut _ as isize))) };
            let enabled = !unsafe { GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_DISABLED.0 != 0 };
            let (accent, k, bar) = (if enabled { look.accent } else { look.line }, s(16), s(4));
            let x = ((t.left + t.right) / 2).clamp(k / 2, (cx - k / 2).max(k / 2));
            c.round(Rect { x: k / 2, y: (cy - bar) / 2, w: cx - k, h: bar }, bar / 2, look.line);
            c.round(Rect { x: k / 2, y: (cy - bar) / 2, w: x - k / 2, h: bar }, bar / 2, accent);
            c.framed(Rect { x: x - k / 2, y: (cy - k) / 2, w: k, h: k }, k / 2, s(4), if enabled { look.text } else { look.faint }, accent);
        }
    }
    // Only for those who use the keyboard, as Windows does.
    const HIDE_FOCUS: isize = 1;
    if has(CDIS_FOCUS) && unsafe { SendMessageW(h, WM_QUERYUISTATE, None, None) }.0 & HIDE_FOCUS == 0 {
        focus_ring(&mut c, whole, s(5), s(2), look.text);
    }
    c.show(d.hdc);
    LRESULT(CDRF_SKIPDEFAULT as isize)
}

/// A small taskbar at the bottom of a drawn screen: four buttons and two tray icons.
fn draw_taskbar(c: &mut Canvas, l: Layout, screen: Rect, dpi: u32, bar: Rgb, icons: Rgb) {
    let s = |n| scale(n, dpi);
    let (step, dot, high) = (s(9), s(5), s(11));
    let y = screen.y + screen.h - high - s(3);
    let left = if l == Layout::Classic { screen.x + s(5) } else { screen.x + (screen.w - 3 * step - dot) / 2 };
    let right = screen.x + screen.w - s(6) - step - dot;
    let parts = [(left, 4), (right, 2)];
    if l == Layout::Classic {
        let edge = s(1);
        c.round(Rect { x: screen.x + edge, y: y + s(2), w: screen.w - 2 * edge, h: high }, 0, bar);
    }
    for (x, count) in parts {
        let wide = (count - 1) * step + dot;
        if l == Layout::Dock {
            c.round(Rect { x: x - s(4), y, w: wide + s(8), h: high }, s(4), bar);
        }
        for i in 0..count {
            let down = if l == Layout::Classic { s(2) } else { 0 };
            let r = Rect { x: x + i * step, y: y + (high - dot) / 2 + down, w: dot, h: dot };
            if l == Layout::Clear {
                c.round(Rect { x: r.x - s(1), y: r.y - s(1), w: dot + s(2), h: dot + s(2) }, s(2), bar);
            }
            c.round(r, s(1), icons);
        }
    }
}

/// A small bar or panel with rows of three buttons, in the theme.
#[allow(clippy::too_many_arguments)]
fn draw_theme(c: &mut Canvas, t: Theme, r: Rect, rows: i32, dpi: u32, look: &Look, back: Rgb, icons: Rgb) {
    let s = |n| scale(n, dpi);
    let mix = |a: Rgb, b: Rgb, of_b: u32| std::array::from_fn(|i| ((a[i] as u32 * (100 - of_b) + b[i] as u32 * of_b) / 100) as u8);
    let stripes = |c: &mut Canvas| {
        for i in 0..3 {
            c.round(Rect { x: r.x + s(4) + i * r.w / 3, y: r.y - s(5), w: s(8), h: r.h + s(10) }, s(2), icons);
        }
    };
    match t {
        Theme::Plain => c.round(r, s(4), look.line),
        Theme::Outline => c.framed(r, s(4), s(2), icons, look.line),
        Theme::Floating => {
            for (n, dark) in [(4, 15), (3, 30), (2, 45)] {
                c.round(Rect { x: r.x - s(n - 1), y: r.y + s(1), w: r.w + 2 * s(n - 1), h: r.h + s(n - 1) }, s(3 + n), mix(back, [0; 3], dark));
            }
            c.framed(r, s(4), s(1), mix(look.line, look.text, 35), look.line);
        }
        Theme::Frosted => {
            stripes(c);
            c.framed(r, s(4), s(1), mix(look.line, look.text, 45), mix(look.line, icons, 25));
        }
        Theme::Dark => c.framed(r, s(4), s(1), [0x60; 3], [0; 3]),
        Theme::Liquid => {
            stripes(c);
            let glass = mix(look.line, icons, 25);
            let (light, px) = (mix(glass, [255; 3], 85), s(1));
            // The glass is a little lower than the light, which so gets thinner towards the ends.
            c.framed(r, s(8), px, mix(look.line, [0; 3], 25), light);
            c.round(Rect { x: r.x + px, y: r.y + 2 * px, w: r.w - 2 * px, h: r.h - 3 * px }, s(7), glass);
            c.round(Rect { x: r.x + r.w - s(16), y: r.y + r.h - 2 * px, w: s(8), h: px }, 0, mix(glass, [255; 3], 45));
        }
    }
    let (dot, step) = (s(5), s(10));
    let start = |room: i32, count: i32| (room - (count - 1) * step - dot) / 2;
    for i in 0..3 * rows {
        let (x, y) = (r.x + start(r.w, 3) + i % 3 * step, r.y + start(r.h, rows) + i / 3 * step);
        let ink = match t {
            Theme::Frosted | Theme::Liquid => look.text,
            // The accent color can be too dark for black.
            Theme::Dark => [0xD0; 3],
            _ => icons,
        };
        c.round(Rect { x, y, w: dot, h: dot }, s(1), ink);
    }
}

/// A line inside the edge that leaves what is in it as it is.
fn focus_ring(c: &mut Canvas, r: Rect, radius: i32, width: i32, ink: Rgb) {
    let w = c.w;
    let px = c.layer.pixels();
    for y in 0..r.h {
        for x in 0..r.w {
            let outer = coverage(x, y, r.w, r.h, radius);
            let inside = x >= width && y >= width && x < r.w - width && y < r.h - width;
            let inner = if inside { coverage(x - width, y - width, r.w - 2 * width, r.h - 2 * width, (radius - width).max(0)) } else { 0 };
            let part = outer.saturating_sub(inner);
            let i = ((y * w + x) * 4) as usize;
            for (k, v) in [ink[2], ink[1], ink[0]].into_iter().enumerate() {
                px[i + k] = ((v as u32 * part + px[i + k] as u32 * (255 - part) + 127) / 255) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::contrast;

    #[test]
    fn everything_can_be_read_in_both_themes() {
        for dark in [false, true] {
            for accent in [[0x39, 0x22, 0x59], [0, 0x78, 0xD4], [255, 240, 0], [0; 3], [255; 3]] {
                let l = Look::of(dark, accent);
                for back in [l.back, l.card, l.hot] {
                    assert!(contrast(l.text, back) >= 7.0);
                    assert!(contrast(l.faint, back) >= 4.5, "{dark} {back:?}");
                    assert!(contrast(l.accent, back) >= 2.5, "{dark} {accent:?} {back:?}");
                }
                assert!(contrast(l.on_accent, l.accent) >= 4.5);
            }
        }
    }

    unsafe extern "system" fn around_a_slider(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe {
            match msg {
                WM_NOTIFY if (*(lp.0 as *const NMHDR)).code == NM_CUSTOMDRAW => {
                    draw(&*(lp.0 as *const NMCUSTOMDRAW), &Look::of(true, [255, 240, 0]), &Fonts::new(96), 96, [0; 3], Kind::Slider)
                }
                // As Paddock's windows do.
                WM_HSCROLL => {
                    repaint(HWND(lp.0 as *mut _));
                    LRESULT(0)
                }
                _ => DefWindowProcW(h, msg, wp, lp),
            }
        }
    }

    /// What a slider at 14 of 20 shows after this, and what it shows when all of it is painted again.
    /// Its window is on the screen, but cannot be seen or clicked: Windows paints no hidden one.
    fn slider_after(act: impl Fn(HWND, HWND)) -> [Vec<u8>; 2] {
        unsafe {
            InitCommonControlsEx(&INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_BAR_CLASSES }).unwrap();
            let inst = GetModuleHandleW(None).unwrap();
            // The second test finds it registered.
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(around_a_slider), hInstance: inst.into(), lpszClassName: w!("PaddockSliderTest"), ..Default::default() });
            let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
            let h = CreateWindowExW(ex, w!("PaddockSliderTest"), None, WS_POPUP, 0, 0, 200, 30, None, None, Some(inst.into()), None).unwrap();
            SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA).unwrap();
            let c = slider(h, "Corners", Rect { x: 0, y: 0, w: 200, h: 30 }, 7, (0, 20), 4).unwrap();
            set_position(h, 7, 14);
            let _ = ShowWindow(h, SW_SHOWNA);
            let shown = || {
                let _ = UpdateWindow(c);
                let mut l = Layer::new(200, 30).unwrap();
                let dc = GetDC(Some(c));
                BitBlt(l.dc, 0, 0, 200, 30, Some(dc), 0, 0, SRCCOPY).unwrap();
                ReleaseDC(Some(c), dc);
                l.pixels().to_vec()
            };
            let whole = || {
                let _ = InvalidateRect(Some(c), None, true);
                shown()
            };
            let before = whole();
            act(h, c);
            let after = shown();
            let right = whole();
            assert!(before != right && before.iter().any(|v| *v > 0), "the knob has to move");
            DestroyWindow(h).unwrap();
            [after, right]
        }
    }

    #[test]
    fn a_slider_that_changed_leaves_nothing_of_its_old_knob() {
        let changes: [fn(HWND, HWND); 3] = [|h, _| set_position(h, 7, 20), |h, _| set_position(h, 7, 2), |h, _| set_range(h, 7, (0, 40))];
        for (i, change) in changes.into_iter().enumerate() {
            let [after, right] = slider_after(change);
            assert!(after == right, "{i}");
        }
    }

    #[test]
    fn a_slider_moved_by_hand_leaves_nothing_of_its_old_knob() {
        let key: fn(HWND, HWND) = |_, c| unsafe {
            SendMessageW(c, WM_KEYDOWN, Some(WPARAM(0x27)), None);
        };
        let drag: fn(HWND, HWND) = |_, c| unsafe {
            let mut t = RECT::default();
            SendMessageW(c, TBM_GETTHUMBRECT, None, Some(LPARAM(&mut t as *mut _ as isize)));
            let at = |x: i32| Some(LPARAM((15 << 16 | x) as isize));
            let x = (t.left + t.right) / 2;
            SendMessageW(c, WM_LBUTTONDOWN, Some(WPARAM(1)), at(x));
            SendMessageW(c, WM_MOUSEMOVE, Some(WPARAM(1)), at(x - 40));
            SendMessageW(c, WM_LBUTTONUP, None, at(x - 40));
        };
        for (i, by_hand) in [key, drag].into_iter().enumerate() {
            let [after, right] = slider_after(by_hand);
            assert!(after == right, "{i}");
        }
    }
}
