//! Themes for the Windows taskbar: what is drawn over it, and when it fades.
//! See docs/superpowers/specs/2026-12-31-taskbar-themes-design.md.

use crate::layout::{Rect, scale};
use crate::motion::ease;
use crate::taskbar::{Shape, Theme};

/// How far the shadow reaches, and how far it is moved down, in 96-DPI units.
pub const REACH: i32 = 14;
const DROP: i32 = 3;
/// Of the shadow where it is strongest, and of the light edge, of 255.
const SHADOW: f32 = 110.0;
const EDGE: f32 = 70.0;

/// What the window over one taskbar shows, in pixels inside the taskbar.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawing {
    pub theme: Theme,
    pub parts: Vec<Shape>,
    pub accent: [u8; 3],
    pub dpi: u32,
}

/// Where that window goes on the screen: over the taskbar, larger by the shadow, but only on its monitor.
pub fn room(theme: Theme, bar: Rect, screen: Rect, dpi: u32) -> Rect {
    if theme != Theme::Floating {
        return bar;
    }
    let (reach, drop) = (scale(REACH, dpi), scale(DROP, dpi));
    let (x, y) = ((bar.x - reach).max(screen.x), (bar.y - reach + drop).max(screen.y));
    let right = (bar.x + bar.w + reach).min(screen.x + screen.w);
    let bottom = (bar.y + bar.h + reach + drop).min(screen.y + screen.h);
    Rect { x, y, w: right - x, h: bottom - y }
}

/// In Classic there are no shapes: then it is all of the taskbar.
pub fn parts_or_whole(shapes: &[Shape], bar: Rect) -> Vec<Shape> {
    if shapes.is_empty() { vec![Shape { rect: Rect { x: 0, y: 0, ..bar }, radius: 0, key: 0 }] } else { shapes.to_vec() }
}

/// From the edge of a part to a point: negative inside.
fn distance(r: &Rect, radius: f32, x: f32, y: f32) -> f32 {
    let (hw, hh) = (r.w as f32 / 2.0, r.h as f32 / 2.0);
    let radius = radius.min(hw).min(hh);
    let qx = (x - r.x as f32 - hw).abs() - hw + radius;
    let qy = (y - r.y as f32 - hh).abs() - hh + radius;
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius
}

/// Which part of a pixel is inside, at this distance.
fn inside(d: f32) -> f32 {
    (0.5 - d).clamp(0.0, 1.0)
}

/// A picture whose pixels are not colored yet.
struct Sheet<'a> {
    w: i32,
    h: i32,
    pixels: &'a mut [u8],
}

impl Sheet<'_> {
    /// Changes the pixels in `area`. `value` is the same from `same.0` to `same.1`, so there it is
    /// asked once for each row.
    fn change(&mut self, area: Rect, same: (i32, i32), value: impl Fn(f32, f32) -> f32, mut put: impl FnMut(&mut [u8], f32)) {
        let (left, right) = (area.x.max(0), (area.x + area.w).min(self.w));
        for y in area.y.max(0)..(area.y + area.h).min(self.h) {
            let middle = value((same.0 + same.1) as f32 / 2.0, y as f32 + 0.5);
            for x in left..right {
                let v = if x >= same.0 && x < same.1 { middle } else { value(x as f32 + 0.5, y as f32 + 0.5) };
                let i = ((y * self.w + x) * 4) as usize;
                put(&mut self.pixels[i..i + 4], v);
            }
        }
    }
}

/// Of the line or the light edge, inside the edge of a part.
pub fn line_width(theme: Theme, dpi: u32) -> i32 {
    match theme {
        // Dark and Liquid are not drawn yet.
        Theme::Plain | Theme::Dark | Theme::Liquid => 0,
        Theme::Outline => scale(2, dpi),
        Theme::Floating | Theme::Frosted => scale(1, dpi),
    }
}

/// Premultiplied BGRA for a window at `at`. The parts belong to the taskbar at `bar`.
pub fn paint(d: &Drawing, bar: Rect, at: Rect, pixels: &mut [u8]) {
    pixels.fill(0);
    let s = |n| scale(n, d.dpi);
    let mut sheet = Sheet { w: at.w, h: at.h, pixels };
    let moved = |p: &Shape| Rect { x: p.rect.x + bar.x - at.x, y: p.rect.y + bar.y - at.y, ..p.rect };
    let larger = |r: Rect, by: i32| Rect { x: r.x - by, y: r.y - by, w: r.w + 2 * by, h: r.h + 2 * by };
    let straight = |r: Rect, radius: i32| (r.x + radius + 1, (r.x + r.w - radius - 1).max(r.x + radius + 1));
    if d.theme == Theme::Floating {
        let (reach, drop) = (s(REACH) as f32, s(DROP) as f32);
        for p in &d.parts {
            let (r, radius) = (moved(p), p.radius);
            let strength = |x, y| SHADOW * ((reach - distance(&r, radius as f32, x, y - drop)) / (reach + drop)).clamp(0.0, 1.0).powi(2);
            sheet.change(larger(r, s(REACH) + s(DROP)), straight(r, radius), strength, |px, v| px[3] = px[3].max(v as u8));
        }
    }
    let width = line_width(d.theme, d.dpi);
    let (color, strength) = match d.theme {
        Theme::Plain | Theme::Dark | Theme::Liquid => return,
        Theme::Outline => (d.accent, 255.0),
        Theme::Floating | Theme::Frosted => ([255; 3], EDGE),
    };
    for p in &d.parts {
        let (r, radius) = (moved(p), p.radius);
        let far = |x, y| distance(&r, radius as f32, x, y);
        // No shadow on the taskbar itself.
        sheet.change(r, straight(r, radius), |x, y| 1.0 - inside(far(x, y)), |px, v| px[3] = (px[3] as f32 * v) as u8);
        let line = |x, y| {
            let d = far(x, y);
            (inside(d) - inside(d + width as f32)) * strength / 255.0
        };
        sheet.change(r, straight(r, radius.max(width)), line, |px, v| {
            for (i, c) in [color[2], color[1], color[0], 255].into_iter().enumerate() {
                px[i] = (c as f32 * v + px[i] as f32 * (1.0 - v)).round() as u8;
            }
        });
    }
}

/// How long it stays after it was used, how long it takes to go and to come back, and how long a
/// program that asks for attention brings it back.
const STAY: u64 = 1000;
const GO: u64 = 300;
const COME: u64 = 150;
const ATTENTION: u64 = 5000;
/// What is left of a faded taskbar, in percent.
const FADED: u32 = 35;

/// Why a taskbar is in use.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Use {
    pub mouse: bool,
    /// It, or something it has opened, is in front.
    pub open: bool,
}

/// The fading of one taskbar. Times are in milliseconds since any fixed moment.
#[derive(Debug, Clone)]
pub struct Fade {
    used: bool,
    /// Until then it counts as used.
    until: u64,
    /// When it last began to come back, and how much of it was there then, from 0 to 1.
    back: (u64, f64),
}

impl Fade {
    pub fn new(now: u64) -> Fade {
        Fade { used: false, until: now, back: (now, 1.0) }
    }

    pub fn note(&mut self, u: Use, now: u64) {
        let used = u.mouse || u.open;
        if used && !self.used {
            self.come(now);
        } else if self.used && !used {
            self.until = self.until.max(now);
        }
        self.used = used;
    }

    pub fn attention(&mut self, now: u64) {
        self.come(now);
        self.until = self.until.max(now + ATTENTION);
    }

    fn come(&mut self, now: u64) {
        if !self.stays(now) {
            self.back = (now, self.level(now));
        }
    }

    fn stays(&self, now: u64) -> bool {
        self.used || now < self.until + STAY
    }

    /// From 0, faded, to 1.
    fn level(&self, now: u64) -> f64 {
        if self.stays(now) {
            let (since, from) = self.back;
            from + (1.0 - from) * ease(now.saturating_sub(since), COME)
        } else {
            1.0 - ease(now - self.until - STAY, GO)
        }
    }

    /// Percent of the opacity the user has set. `floor` is the least.
    pub fn at(&self, now: u64, floor: u32, smooth: bool) -> u32 {
        let level = if smooth { self.level(now) } else { self.stays(now) as u32 as f64 };
        floor + ((100 - floor) as f64 * level).round() as u32
    }

    /// When it has to be looked at again. None while nothing changes by itself.
    pub fn next(&self, now: u64, smooth: bool) -> Option<u64> {
        if smooth && self.stays(now) && self.back.1 < 1.0 && now < self.back.0 + COME {
            return Some(now);
        }
        if self.used {
            None
        } else if self.stays(now) {
            Some(self.until + STAY)
        } else {
            (smooth && now < self.until + STAY + GO).then_some(now)
        }
    }
}

/// What is left of a faded taskbar, as a part of the opacity the user has set.
pub fn floor_of(opacity: u32) -> u32 {
    (FADED * 100 / opacity.max(1)).min(100)
}

/// A window of the taskbar, or one that it opens.
pub fn belongs_to_taskbar(class: &str, program: &str) -> bool {
    let is = |s: &str, all: &[&str]| all.iter().any(|a| a.eq_ignore_ascii_case(s));
    is(class, &["Shell_TrayWnd", "Shell_SecondaryTrayWnd", "TopLevelWindowForOverflowXamlIsland", "XamlExplorerHostIslandWindow", "ControlCenterWindow"])
        || is(class, &["Windows.UI.Core.CoreWindow"]) && is(program, &["StartMenuExperienceHost.exe", "SearchHost.exe", "ShellExperienceHost.exe"])
}

#[cfg(test)]
mod tests {
    use super::*;

    const BAR: Rect = Rect { x: 0, y: 0, w: 200, h: 48 };
    const ACCENT: [u8; 3] = [200, 100, 50];

    fn drawing(theme: Theme, radius: i32) -> Drawing {
        Drawing { theme, parts: vec![Shape { rect: Rect { x: 10, y: 2, w: 100, h: 44 }, radius, key: 0 }], accent: ACCENT, dpi: 96 }
    }

    /// The pixels, by their place on the taskbar.
    fn painted(d: &Drawing, at: Rect) -> impl Fn(i32, i32) -> [u8; 4] + use<> {
        let mut b = vec![7; (at.w * at.h * 4) as usize];
        paint(d, BAR, at, &mut b);
        move |x, y| {
            let i = (((y - at.y) * at.w + x - at.x) * 4) as usize;
            b[i..i + 4].try_into().unwrap()
        }
    }

    #[test]
    fn a_line_is_inside_its_part_and_the_middle_stays_free() {
        let at = painted(&drawing(Theme::Outline, 0), BAR);
        let line = [50, 100, 200, 255];
        assert_eq!([at(10, 20), at(11, 20), at(109, 20), at(60, 2), at(60, 45)], [line; 5]);
        assert_eq!([at(9, 20), at(12, 20), at(60, 24), at(110, 20), at(60, 46)], [[0; 4]; 5]);
    }

    #[test]
    fn a_line_has_soft_round_corners() {
        let at = painted(&drawing(Theme::Outline, 8), BAR);
        assert_eq!(at(10, 2), [0; 4]);
        assert!((10..18).any(|x| (1..255).contains(&at(x, 3)[3])));
        assert_eq!(at(60, 2)[3], 255);
    }

    #[test]
    fn a_shadow_fades_outward_and_is_not_under_the_part() {
        let large = Rect { x: -20, y: -20, w: 240, h: 100 };
        let at = painted(&drawing(Theme::Floating, 4), large);
        let below: Vec<u8> = (46..62).map(|y| at(60, y)[3]).collect();
        assert!(below.is_sorted_by(|a, b| a > b || *b == 0) && below[0] > 40, "{below:?}");
        assert_eq!([at(60, 46 + REACH + DROP)[3], at(60, 24)[3]], [0, 0]);
        assert!(at(5, 24)[3] > 0 && at(60, 0)[3] > 0);
    }

    #[test]
    fn a_shadow_does_not_fall_on_the_part_beside_it() {
        let mut d = drawing(Theme::Floating, 0);
        d.parts.push(Shape { rect: Rect { x: 114, y: 2, w: 60, h: 44 }, radius: 0, key: 0 });
        let at = painted(&d, BAR);
        assert_eq!([at(108, 24), at(116, 24)], [[0; 4]; 2]);
        assert!(at(112, 24)[3] > 0);
    }

    #[test]
    fn every_pixel_is_premultiplied() {
        for theme in [Theme::Outline, Theme::Floating, Theme::Frosted] {
            let at = painted(&Drawing { accent: [255; 3], ..drawing(theme, 8) }, BAR);
            for (x, y) in (0..BAR.w).flat_map(|x| (0..BAR.h).map(move |y| (x, y))) {
                let p = at(x, y);
                assert!(p[..3].iter().all(|c| *c <= p[3]), "{theme:?} {x} {y} {p:?}");
            }
        }
    }

    #[test]
    fn a_long_part_looks_as_if_every_pixel_was_computed() {
        // The straight stretch is copied: the first pixels after it must not differ from the last in it.
        let at = painted(&drawing(Theme::Floating, 8), BAR);
        for y in 0..BAR.h {
            assert_eq!(at(60, y), at(19, y), "{y}");
            assert_eq!(at(60, y), at(100, y), "{y}");
        }
    }

    #[test]
    fn the_shadow_stays_on_its_monitor() {
        let (screen, bar) = (Rect { x: 0, y: 0, w: 1920, h: 1080 }, Rect { x: 0, y: 1032, w: 1920, h: 48 });
        assert_eq!(room(Theme::Floating, bar, screen, 96), Rect { x: 0, y: 1021, w: 1920, h: 59 });
        assert_eq!(room(Theme::Outline, bar, screen, 96), bar);
    }

    #[test]
    fn without_shapes_it_is_the_whole_taskbar() {
        let all = parts_or_whole(&[], Rect { x: 1920, y: 1032, w: 1920, h: 48 });
        assert_eq!((all.len(), all[0].rect), (1, Rect { x: 0, y: 0, w: 1920, h: 48 }));
        assert_eq!(parts_or_whole(&drawing(Theme::Plain, 3).parts, BAR), drawing(Theme::Plain, 3).parts);
    }

    #[test]
    fn it_fades_a_second_after_the_last_use_and_comes_back_faster() {
        let mut f = Fade::new(0);
        let at = |f: &Fade, t| f.at(t, 35, true);
        assert_eq!((at(&f, 999), at(&f, 1300), f.next(10, true)), (100, 35, Some(1000)));
        assert!((36..100).contains(&at(&f, 1100)));
        assert_eq!(f.next(2000, true), None);
        f.note(Use { mouse: true, open: false }, 2000);
        assert_eq!((at(&f, 2000), at(&f, 2150), f.next(9000, true)), (35, 100, None));
        f.note(Use::default(), 9000);
        assert_eq!((at(&f, 9999), at(&f, 10_300)), (100, 35));
    }

    #[test]
    fn it_turns_around_from_where_it_is() {
        let mut f = Fade::new(0);
        let there = f.at(1100, 35, true);
        f.note(Use { mouse: true, open: false }, 1100);
        let way: Vec<u32> = (1100..=1250).step_by(10).map(|t| f.at(t, 35, true)).collect();
        assert!(way[0] == there && way.is_sorted() && way[15] == 100, "{there} {way:?}");
    }

    #[test]
    fn an_open_menu_and_a_call_for_attention_hold_it() {
        let mut f = Fade::new(0);
        f.note(Use { mouse: false, open: true }, 0);
        // The mouse leaves, the menu is still open.
        f.note(Use { mouse: true, open: true }, 100);
        f.note(Use { mouse: false, open: true }, 200);
        assert_eq!(f.at(60_000, 35, true), 100);
        let mut f = Fade::new(0);
        f.attention(0);
        f.note(Use::default(), 100);
        assert_eq!((f.at(5900, 35, true), f.at(6300, 35, true)), (100, 35));
    }

    #[test]
    fn without_animations_it_only_changes() {
        let f = Fade::new(0);
        assert_eq!((f.at(999, 35, false), f.at(1000, 35, false)), (100, 35));
        assert_eq!((f.next(999, false), f.next(1000, false)), (Some(1000), None));
    }

    #[test]
    fn it_never_makes_the_taskbar_more_solid() {
        assert_eq!([100, 70, 35, 20].map(floor_of), [35, 50, 100, 100]);
    }

    #[test]
    fn windows_of_the_taskbar_are_known() {
        for class in ["Shell_TrayWnd", "Shell_SecondaryTrayWnd", "TopLevelWindowForOverflowXamlIsland", "XamlExplorerHostIslandWindow"] {
            assert!(belongs_to_taskbar(class, "explorer.exe"));
        }
        for program in ["StartMenuExperienceHost.exe", "searchhost.exe", "ShellExperienceHost.exe"] {
            assert!(belongs_to_taskbar("Windows.UI.Core.CoreWindow", program));
        }
        // Quick settings: network, volume and battery.
        assert!(belongs_to_taskbar("ControlCenterWindow", "ShellHost.exe"));
        assert!(!belongs_to_taskbar("Windows.UI.Core.CoreWindow", "Calculator.exe"));
        assert!(!belongs_to_taskbar("Chrome_WidgetWin_1", "SearchHost.exe"));
    }
}
