//! Themes for the Windows Start menu: where its panel is, what is drawn around it, and when.
//! See docs/superpowers/specs/2026-12-31-start-menu-design.md.

use crate::layout::{Rect, scale};
use crate::motion::ease;
use crate::taskbar::{Can, DARKNESS, Shape, Theme, known_theme};
use crate::taskbar_theme::{Drawing, line_width, room};
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StartSettings {
    pub on: bool,
    #[serde(deserialize_with = "known_theme")]
    pub theme: Theme,
    /// Percent, with Frosted and Liquid.
    #[serde(deserialize_with = "crate::model::whole")]
    pub opacity: u32,
    /// Of the black in Dark, in percent.
    #[serde(deserialize_with = "crate::model::whole")]
    pub darkness: u32,
}

/// Text and icons fade too: with less, small text is hard to read.
pub const OPACITY: (u32, u32) = (60, 90);

impl Default for StartSettings {
    fn default() -> Self {
        StartSettings { on: false, theme: Theme::Plain, opacity: 80, darkness: 30 }
    }
}

impl StartSettings {
    pub fn clamp(&mut self) {
        self.opacity = self.opacity.clamp(OPACITY.0, OPACITY.1);
        self.darkness = self.darkness.clamp(DARKNESS.0, DARKNESS.1);
    }

    /// What shows.
    pub fn theme_now(&self, can: Can) -> Theme {
        match self.theme {
            Theme::Frosted if !can.blur => Theme::Plain,
            Theme::Dark if !can.dark => Theme::Plain,
            t => t,
        }
    }

    /// Of Start itself, in percent: 100 if it stays solid.
    pub fn opacity_now(&self, can: Can) -> u32 {
        match self.theme_now(can) {
            Theme::Dark => 100 - self.darkness,
            Theme::Frosted => self.opacity,
            Theme::Liquid if can.blur => self.opacity,
            _ => 100,
        }
    }
}

/// In 96-DPI units: the panel's corners, how far inside the search window its edge is, and how far
/// inside the panel its own search box begins.
const RADIUS: i32 = 8;
const MARGIN: i32 = 12;
const FIELD: i32 = 33;
/// The search box is this near to the panel's upper edge once it stands.
const FIELD_TOP: i32 = 30;

/// A child of Start, as UI Automation tells of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Child {
    pub id: String,
    pub class: String,
    pub at: Rect,
    /// Of a button that can be switched on.
    pub on: bool,
}

/// Start's search box, what is below it, and the button that opens the panel of a linked phone.
pub const BOX: &str = "SearchBoxToggleButton";
pub const ROOT: &str = "TopLevelRoot";
pub const PHONE_BUTTON: &str = "ShowHideCompanion";
/// The phone's panel has no name, only this class.
pub const PHONE: &str = "NamedContainerAutomationPeer";
/// The panels are wider than what is in them, on each side.
const AROUND: i32 = 1;

/// Where the panels are: Start's, and then a linked phone's if it is open. While Start itself shows,
/// it can be narrower than the search window or beside it: then `start` is what is in it. None if
/// that is not Start as we know it, or it still slides.
pub fn panels_of(search: Rect, start: Option<&[Child]>, work: Rect, dpi: u32) -> Option<Vec<Rect>> {
    let m = scale(MARGIN, dpi);
    let mut p = Rect { x: search.x + m, y: search.y + m, w: search.w - 2 * m, h: search.h - 2 * m };
    let fits = |p: &Rect| p.w > 0 && p.h > 0 && p.x >= work.x && p.y >= work.y && p.x + p.w <= work.x + work.w && p.y + p.h <= work.y + work.h;
    let Some(start) = start else { return fits(&p).then(|| vec![p]) };
    let named = |id: &str| start.iter().find(|c| c.id == id);
    let around = scale(AROUND, dpi);
    let f = named(BOX)?.at;
    if f.w <= 0 || f.y < p.y || f.y > p.y + scale(FIELD_TOP, dpi) {
        return None;
    }
    if let Some(root) = named(ROOT) {
        if root.at.w <= 0 {
            return None;
        }
        (p.x, p.w) = (root.at.x - around, root.at.w + 2 * around);
    } else {
        let by = scale(FIELD, dpi);
        if f.x - by < p.x || f.x + f.w + by > p.x + p.w {
            return None;
        }
        (p.x, p.w) = (f.x - by, f.w + 2 * by);
    }
    if !fits(&p) {
        return None;
    }
    let mut panels = vec![p];
    if named(PHONE_BUTTON).is_some_and(|c| c.on) {
        let phone = start.iter().filter(|c| c.id.is_empty() && c.class == PHONE && c.at.w > 0 && c.at.h > 0);
        let mut phone = phone.map(|c| Rect { x: c.at.x - around, w: c.at.w + 2 * around, ..p });
        panels.push(phone.find(|r| fits(r) && (r.x >= p.x + p.w || r.x + r.w <= p.x))?);
    }
    Some(panels)
}

/// The results of a search fill the search window. Whether they will reach past what Dark's drawing
/// covers around these panels: then there is no black behind all of them yet when they show.
pub fn results_reach_past(panels: &[Rect], search: Rect, dpi: u32) -> bool {
    let (m, line) = (scale(MARGIN, dpi), line_width(Theme::Dark, dpi));
    // One panel has to do it: between two of them nothing is black.
    !panels.iter().any(|p| search.x + m >= p.x - line && search.x + search.w - m <= p.x + p.w + line)
}

/// The drawing with a part for each panel, the box they are in, and where its window goes: the
/// panels cover what is inside. `look` has no parts yet.
pub fn drawing_of(look: Drawing, panels: &[Rect], work: Rect) -> (Drawing, Rect, Rect) {
    let (theme, dpi) = (look.theme, look.dpi);
    let line = line_width(theme, dpi);
    let (mut left, mut top, mut right, mut bottom) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for p in panels {
        (left, top) = (left.min(p.x - line), top.min(p.y - line));
        (right, bottom) = (right.max(p.x + p.w + line), bottom.max(p.y + p.h + line));
    }
    let all = Rect { x: left, y: top, w: right - left, h: bottom - top };
    let part = |p: &Rect| Shape { rect: Rect { x: p.x - line - left, y: p.y - line - top, w: p.w + 2 * line, h: p.h + 2 * line }, radius: scale(RADIUS, dpi) + line, key: 0 };
    (Drawing { parts: panels.iter().map(part).collect(), sheen: false, ..look }, all, room(theme, all, work, dpi))
}

/// Start is made of two windows. The one for the search is there all the time it is open, also
/// when it is opened for searching only. The other one goes when the user types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which {
    Start,
    Search,
}

/// What Windows tells about them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notice {
    Shown(Which),
    Hidden(Which),
    Moved(Which),
    /// Something else is in front.
    Left,
}

/// What a change of the program in front tells. `front`: None if there is no window there,
/// Some(None) if it is not one of Start's. `shown`: Windows shows the one for the search.
pub fn in_front(front: Option<Option<Which>>, open: bool, shown: bool) -> Option<Notice> {
    match front? {
        None => open.then_some(Notice::Left),
        Some(_) => (!open && shown).then_some(Notice::Shown(Which::Search)),
    }
}

/// The panel slides in. When Windows does not tell that it stands, it does after this time.
pub const SETTLE_MS: u64 = 300;
pub const APPEAR_MS: u64 = 120;
/// Liquid's light runs once around the panel.
pub const LIGHT_MS: u64 = 520;

/// Whether Start is open, and since when its panel stands.
#[derive(Debug, Default)]
pub struct Seen {
    stands: Option<u64>,
    /// It is only expected.
    slides: bool,
    /// Since when it stood before the user went to the search results and back. The light counts from then.
    first: Option<u64>,
}

impl Seen {
    pub fn new() -> Seen {
        Seen::default()
    }

    pub fn note(&mut self, n: Notice, now: u64) {
        match n {
            Notice::Shown(Which::Search) if self.stands.is_none() => (self.stands, self.slides) = (Some(now + SETTLE_MS), true),
            Notice::Shown(Which::Start) if self.is_open() && !self.slides => {
                self.first = self.first.or(self.stands);
                (self.stands, self.slides) = (Some(now + SETTLE_MS), true);
            }
            Notice::Hidden(Which::Search) | Notice::Left => *self = Seen::new(),
            Notice::Moved(Which::Start) if self.slides => (self.stands, self.slides) = (self.stands.map(|t| t.min(now)), false),
            _ => {}
        }
    }

    pub fn is_open(&self) -> bool {
        self.stands.is_some()
    }

    /// Of the theme, in percent.
    pub fn strength(&self, now: u64, smooth: bool) -> u32 {
        match self.stands {
            Some(t) if now >= t => if smooth { (ease(now - t, APPEAR_MS) * 100.0).round() as u32 } else { 100 },
            _ => 0,
        }
    }

    /// Of Liquid's light, in radians: from -2 PI to 0. 0 before the panel stands, and once it has
    /// run since Start was opened.
    pub fn turn(&self, now: u64, smooth: bool) -> f32 {
        match self.stands {
            Some(t) if smooth && now >= t => (-TAU * (1.0 - ease(now - self.first.unwrap_or(t), LIGHT_MS))) as f32,
            _ => 0.0,
        }
    }

    /// When the strength changes next. `light`: also while Liquid's light runs.
    pub fn next(&self, now: u64, smooth: bool, light: bool) -> Option<u64> {
        let t = self.stands?;
        if now < t {
            return Some(t);
        }
        let runs = light && now < self.first.unwrap_or(t) + LIGHT_MS;
        (smooth && (now < t + APPEAR_MS || runs)).then_some(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Settings;
    use std::f32::consts::TAU;
    use Notice::*;
    use Which::*;

    const WORK: Rect = Rect { x: 0, y: 0, w: 1920, h: 1032 };
    const SEARCH: Rect = Rect { x: 531, y: 142, w: 858, h: 890 };
    const PANEL: Rect = Rect { x: 543, y: 154, w: 834, h: 866 };

    #[test]
    fn it_is_off_and_plain_at_first() {
        let s: Settings = serde_json::from_str(r#"{"version":1}"#).unwrap();
        assert_eq!(s.start_menu, StartSettings { on: false, theme: Theme::Plain, opacity: 80, darkness: 30 });
    }

    #[test]
    fn nonsense_in_the_file_is_put_right() {
        for (n, right, dark, darkness) in [("0", 60, "5", 20), ("1000", 90, "99", 60), ("75.4", 75, "45.6", 45)] {
            let mut s: Settings = serde_json::from_str(&format!(r#"{{"version":1,"start_menu":{{"on":true,"theme":"Frosted","opacity":{n},"darkness":{dark}}}}}"#)).unwrap();
            s.clamp();
            assert_eq!(s.start_menu, StartSettings { on: true, theme: Theme::Frosted, opacity: right, darkness });
        }
    }

    #[test]
    fn an_unknown_theme_is_plain() {
        for (json, theme) in crate::taskbar::tests::THEMES {
            let s: StartSettings = serde_json::from_str(&format!(r#"{{"on":true,"theme":{json},"opacity":70}}"#)).unwrap();
            assert_eq!(s, StartSettings { on: true, theme, opacity: 70, darkness: 30 }, "{json}");
        }
    }

    #[test]
    fn frosted_is_plain_without_blur() {
        let now = |theme, blur| StartSettings { theme, ..Default::default() }.theme_now(Can { blur, dark: true });
        assert_eq!([now(Theme::Frosted, true), now(Theme::Frosted, false)], [Theme::Frosted, Theme::Plain]);
        assert_eq!([now(Theme::Outline, false), now(Theme::Floating, false)], [Theme::Outline, Theme::Floating]);
    }

    #[test]
    fn how_solid_start_is() {
        const ALL: Can = Can { blur: true, dark: true };
        let now = |theme, can| StartSettings { theme, darkness: 45, ..Default::default() }.opacity_now(can);
        let no_blur = Can { blur: false, dark: true };
        assert_eq!([now(Theme::Dark, ALL), now(Theme::Liquid, ALL), now(Theme::Frosted, ALL), now(Theme::Outline, ALL)], [55, 80, 80, 100]);
        assert_eq!([now(Theme::Dark, no_blur), now(Theme::Liquid, no_blur)], [55, 100]);
    }

    #[test]
    fn the_panel_is_inside_the_search_window() {
        assert_eq!(panels_of(SEARCH, None, WORK, 96), Some(vec![PANEL]));
        let field = child(BOX, Rect { x: 576, y: 171, w: 768, h: 32 });
        assert_eq!(panels_of(SEARCH, Some(&[field]), WORK, 96), Some(vec![PANEL]));
        // No search box: not Start as we know it.
        assert_eq!(panels_of(SEARCH, Some(&[]), WORK, 96), None);
        // Not there yet, or something else than Start.
        assert_eq!(panels_of(Rect { w: 0, h: 0, ..SEARCH }, None, WORK, 96), None);
        assert_eq!(panels_of(Rect { x: 1900, ..SEARCH }, None, WORK, 96), None);
        assert_eq!(panels_of(Rect { x: 0, y: 0, w: 1920, h: 1080 }, None, WORK, 96), None);
    }

    #[test]
    fn start_can_be_narrower_than_search() {
        let work = Rect { x: -1920, y: 0, w: 1920, h: 1020 };
        let search = Rect { x: -1460, y: 82, w: 1000, h: 938 };
        let field = Rect { x: -1321, y: 117, w: 721, h: 40 };
        let panel = |field: Option<Rect>| panels_of(search, field.map(|f| [child(BOX, f)]).as_ref().map(|c| &c[..]), work, 120);
        assert_eq!(panel(Some(field)), Some(vec![Rect { x: -1362, y: 97, w: 803, h: 908 }]));
        assert_eq!(panel(None), Some(vec![Rect { x: -1445, y: 97, w: 970, h: 908 }]));
        // It still slides, or is of another monitor, or is not there.
        assert_eq!(panel(Some(Rect { y: 150, ..field })), None);
        assert_eq!(panel(Some(Rect { x: 576, ..field })), None);
        assert_eq!(panel(Some(Rect { w: 0, h: 0, ..field })), None);
    }

    fn child(id: &str, at: Rect) -> Child {
        Child { id: id.into(), class: String::new(), at, on: false }
    }

    /// Measured at 100 % with a phone linked: what is in Start, without and with the phone's panel.
    const WIDE_WORK: Rect = Rect { x: 0, y: 0, w: 3440, h: 1392 };
    const WIDE_SEARCH: Rect = Rect { x: 1291, y: 502, w: 858, h: 890 };

    fn hidden_phone() -> Vec<Child> {
        vec![child(BOX, Rect { x: 1336, y: 531, w: 736, h: 32 }), child(PHONE_BUTTON, Rect { x: 2076, y: 531, w: 32, h: 32 }), child(ROOT, Rect { x: 1304, y: 579, w: 832, h: 736 })]
    }

    fn open_phone() -> Vec<Child> {
        vec![
            child(BOX, Rect { x: 1195, y: 531, w: 736, h: 32 }),
            Child { on: true, ..child(PHONE_BUTTON, Rect { x: 1935, y: 531, w: 32, h: 32 }) },
            child(ROOT, Rect { x: 1163, y: 579, w: 832, h: 736 }),
            Child { class: PHONE.into(), ..child("", Rect { x: 2001, y: 543, w: 276, h: 772 }) },
        ]
    }

    fn with_phone(c: &[Child]) -> Option<Vec<Rect>> {
        panels_of(WIDE_SEARCH, Some(c), WIDE_WORK, 96)
    }

    const ALONE: Rect = Rect { x: 1303, y: 514, w: 834, h: 866 };
    const BOTH: [Rect; 2] = [Rect { x: 1162, y: 514, w: 834, h: 866 }, Rect { x: 2000, y: 514, w: 278, h: 866 }];

    #[test]
    fn the_phones_panel_is_a_second_one() {
        assert_eq!(with_phone(&hidden_phone()), Some(vec![ALONE]));
        assert_eq!(with_phone(&open_phone()), Some(BOTH.to_vec()));
        // At the left.
        let mut c = open_phone();
        (c[0].at.x, c[1].at.x, c[2].at.x, c[3].at.x) = (1477, 2217, 1445, 1163);
        assert_eq!(with_phone(&c), Some(vec![Rect { x: 1444, ..BOTH[0] }, Rect { x: 1162, ..BOTH[1] }]));
        // It goes, or there is no button for it.
        let mut c = open_phone();
        c[1].on = false;
        assert_eq!(with_phone(&c), Some(vec![BOTH[0]]));
        c.remove(1);
        assert_eq!(with_phone(&c), Some(vec![BOTH[0]]));
    }

    #[test]
    fn start_waits_for_the_phones_panel() {
        let now = |change: fn(&mut Vec<Child>)| {
            let mut c = open_phone();
            change(&mut c);
            with_phone(&c)
        };
        assert_eq!(now(|c| drop(c.pop())), None);
        assert_eq!(now(|c| c[3].at.w = 0), None);
        assert_eq!(now(|c| c[3].at.h = 0), None);
        // Still partly behind Start, or past the edge of the screen.
        assert_eq!(now(|c| c[3].at.x = 1900), None);
        assert_eq!(now(|c| c[3].at.x = 3300), None);
        // Something else in Start.
        assert_eq!(now(|c| c[3].id = "Other".into()), None);
        assert_eq!(now(|c| c[3].class = "Other".into()), None);
        // Start itself has no size yet, or still slides.
        assert_eq!(now(|c| c[2].at.w = 0), None);
        assert_eq!(now(|c| c[0].at.w = 0), None);
        assert_eq!(now(|c| c[0].at.y = 600), None);
    }

    #[test]
    fn without_a_phone_the_box_and_the_root_tell_the_same() {
        let field = child(BOX, Rect { x: 1336, y: 531, w: 768, h: 32 });
        let root = child(ROOT, Rect { x: 1304, y: 579, w: 832, h: 736 });
        assert_eq!(with_phone(std::slice::from_ref(&field)), Some(vec![ALONE]));
        assert_eq!(with_phone(&[field, root]), Some(vec![ALONE]));
    }

    #[test]
    fn results_lie_over_both_panels_and_the_gap() {
        assert!(!results_reach_past(&[ALONE], WIDE_SEARCH, 96));
        assert!(results_reach_past(&BOTH, WIDE_SEARCH, 96));
        // Between the two nothing is black, also if they reach far enough together.
        assert!(results_reach_past(&[BOTH[0], Rect { w: 500, ..BOTH[1] }], WIDE_SEARCH, 96));
    }

    #[test]
    fn one_drawing_has_both_panels_and_nothing_between() {
        let (d, all, at) = drawing_of(look(Theme::Dark, 96), &BOTH, WIDE_WORK);
        assert_eq!((all, at), (Rect { x: 1161, y: 513, w: 1118, h: 868 }, all));
        let part = |x, w| Shape { rect: Rect { x, y: 0, w, h: 868 }, radius: 9, key: 0 };
        assert_eq!(d.parts, [part(0, 836), part(838, 280)]);
        let mut pixels = vec![0; (at.w * at.h * 4) as usize];
        crate::taskbar_theme::paint(&d, all, at, &mut pixels);
        let row = |x: i32| pixels[((400 * at.w + x) * 4 + 3) as usize];
        assert_eq!([400, 835, 836, 837, 838, 1000, 1117].map(row), [255, 255, 0, 0, 255, 255, 255]);
        // At the left it is the same the other way round.
        let (d, all, _) = drawing_of(look(Theme::Dark, 96), &[Rect { x: 1444, ..BOTH[0] }, Rect { x: 1162, ..BOTH[1] }], WIDE_WORK);
        assert_eq!((all.x, all.w), (1161, 1118));
        assert_eq!(d.parts, [part(282, 836), part(0, 280)]);
    }

    #[test]
    fn on_some_monitors_the_results_reach_past_start() {
        // Measured at 100 and at 125 %.
        assert!(!results_reach_past(&[PANEL], SEARCH, 96));
        let search = Rect { x: -1460, y: 82, w: 1000, h: 938 };
        assert!(results_reach_past(&[Rect { x: -1362, y: 97, w: 803, h: 908 }], search, 120));
        // The results themselves.
        assert!(!results_reach_past(&[Rect { x: -1445, y: 97, w: 970, h: 908 }], search, 120));
        // Rounded differently: the line covers 1 on each side.
        assert!(!results_reach_past(&[Rect { x: PANEL.x + 1, w: PANEL.w - 2, ..PANEL }], SEARCH, 96));
        assert!(results_reach_past(&[Rect { x: PANEL.x + 2, w: PANEL.w - 2, ..PANEL }], SEARCH, 96));
        assert!(results_reach_past(&[Rect { w: PANEL.w - 2, ..PANEL }], SEARCH, 96));
    }

    fn look(theme: Theme, dpi: u32) -> Drawing {
        Drawing { theme, parts: Vec::new(), accent: [1, 2, 3], dpi, dark: true, darkness: 100, turn: 0.0, sheen: true }
    }

    #[test]
    fn dark_and_liquid_have_their_line_outside_too() {
        let (d, all, at) = drawing_of(look(Theme::Dark, 96), &[PANEL], WORK);
        assert_eq!((all, at), (Rect { x: 542, y: 153, w: 836, h: 868 }, all));
        assert_eq!(d.parts, [Shape { rect: Rect { x: 0, y: 0, ..all }, radius: 9, key: 0 }]);
        // In the middle of its width: near the top, and halfway down.
        let middle = |d: &Drawing, all: Rect| {
            let mut pixels = vec![0; (all.w * all.h * 4) as usize];
            crate::taskbar_theme::paint(d, all, all, &mut pixels);
            [20, 400].map(|y| pixels[((y * all.w + 400) * 4 + 3) as usize])
        };
        // Black lies behind all of Start, but glass has no sheen there.
        assert_eq!(middle(&d, all), [255; 2]);
        let (d, all, _) = drawing_of(look(Theme::Liquid, 96), &[PANEL], WORK);
        assert_eq!((all, d.parts[0].radius), (Rect { x: 541, y: 152, w: 838, h: 870 }, 10));
        assert_eq!(middle(&d, all), [0; 2]);
    }

    #[test]
    fn the_line_is_right_outside_the_panel() {
        let (d, all, at) = drawing_of(look(Theme::Outline, 96), &[PANEL], WORK);
        assert_eq!((all, at), (Rect { x: 541, y: 152, w: 838, h: 870 }, all));
        assert_eq!(d.parts, [Shape { rect: Rect { x: 0, y: 0, w: 838, h: 870 }, radius: 10, key: 0 }]);
        let (d, all, _) = drawing_of(look(Theme::Outline, 120), &[PANEL], WORK);
        assert_eq!((all.x, all.w, d.parts[0].radius), (540, 840, 13));
        let (d, all, _) = drawing_of(look(Theme::Frosted, 96), &[PANEL], WORK);
        assert_eq!((all.x, all.w, d.parts[0].radius), (542, 836, 9));
        // Its pixels: the line is 2 wide, and nothing is where the panel is.
        let (d, all, at) = drawing_of(look(Theme::Outline, 96), &[PANEL], WORK);
        let mut pixels = vec![0; (at.w * at.h * 4) as usize];
        crate::taskbar_theme::paint(&d, all, at, &mut pixels);
        let row = |x: i32| pixels[((400 * at.w + x) * 4 + 3) as usize];
        assert_eq!([row(0), row(1), row(2), row(835), row(836), row(837)], [255, 255, 0, 0, 255, 255]);
    }

    #[test]
    fn nothing_reaches_over_the_taskbar() {
        let (_, all, at) = drawing_of(look(Theme::Floating, 96), &[PANEL], WORK);
        assert_eq!((at.y + at.h, at.x < all.x, at.y < all.y), (1032, true, true));
    }

    fn open() -> Seen {
        let mut s = Seen::new();
        s.note(Shown(Start), 0);
        s.note(Shown(Search), 0);
        s.note(Moved(Search), 0);
        s
    }

    #[test]
    fn it_shows_when_the_panel_stands() {
        let mut s = open();
        assert_eq!((s.strength(150, true), s.next(150, true, false)), (0, Some(300)));
        s.note(Moved(Start), 200);
        assert_eq!((s.strength(200, true), s.strength(320, true)), (0, 100));
        assert!((1..100).contains(&s.strength(240, true)));
        assert_eq!(s.next(240, true, false), Some(240));
        assert_eq!(s.strength(200, false), 100);
        assert_eq!((s.next(320, true, false), s.next(200, false, false)), (None, None));
    }

    #[test]
    fn search_alone_shows_without_start() {
        let mut s = Seen::new();
        s.note(Shown(Search), 0);
        assert_eq!((s.strength(299, true), s.strength(420, true), s.next(420, true, false)), (0, 100, None));
    }

    #[test]
    fn typing_is_not_closing() {
        let mut s = open();
        s.note(Moved(Start), 200);
        for n in [Moved(Start), Hidden(Start)] {
            s.note(n, 1000);
            assert!(s.is_open());
            assert_eq!((s.strength(1000, true), s.next(1000, true, false)), (100, None));
        }
        let mut s = open();
        s.note(Moved(Start), 50);
        s.note(Hidden(Start), 50);
        assert_eq!((s.strength(420, true), s.next(420, true, false)), (100, None));
    }

    #[test]
    fn the_light_runs_once_each_time_start_opens() {
        let mut s = Seen::new();
        s.note(Shown(Search), 0);
        assert_eq!(s.turn(100, true), 0.0);
        s.note(Moved(Start), 200);
        assert!((s.turn(200, true) + TAU).abs() < 0.01 && s.turn(300, true) > s.turn(210, true));
        assert_eq!((s.next(400, true, true), s.next(400, true, false)), (Some(400), None));
        assert_eq!((s.turn(720, true), s.next(720, true, true)), (0.0, None));
        // The user types, and goes back.
        s.note(Hidden(Start), 800);
        s.note(Shown(Start), 900);
        assert_eq!(s.turn(1300, true), 0.0);
        s.note(Hidden(Search), 2000);
        s.note(Shown(Search), 3000);
        assert!(s.turn(3310, true) < -1.0);
        assert_eq!(s.turn(3310, false), 0.0);
    }

    #[test]
    fn the_light_goes_on_when_the_user_types_and_returns_while_it_runs() {
        let mut s = open();
        s.note(Moved(Start), 200);
        let undisturbed = s.turn(500, true);
        s.note(Hidden(Start), 250);
        assert_eq!(s.turn(500, true), undisturbed);
        s.note(Shown(Start), 300);
        // Nothing shows while Start slides in again.
        assert_eq!((s.turn(350, true), s.next(350, true, true)), (0.0, Some(600)));
        s.note(Moved(Start), 400);
        assert_eq!((s.turn(500, true), s.next(719, true, true), s.next(720, true, true)), (undisturbed, Some(719), None));
        // Closed in the middle of it.
        s.note(Hidden(Search), 500);
        assert_eq!((s.turn(510, true), s.next(510, true, true)), (0.0, None));
    }

    /// Notices come late: another program may have been in front for a moment only.
    #[test]
    fn what_is_in_front_now_counts() {
        let not_starts = Some(None);
        assert_eq!(in_front(not_starts, true, true), Some(Left));
        assert_eq!(in_front(not_starts, false, true), None);
        for which in [Start, Search] {
            assert_eq!(in_front(Some(Some(which)), true, true), None);
            // It was taken for closed.
            assert_eq!(in_front(Some(Some(which)), false, true), Some(Shown(Search)));
            assert_eq!(in_front(Some(Some(which)), false, false), None);
        }
        // Nothing is, between two programs.
        assert_eq!(in_front(None, true, true), None);
    }

    /// Win, or the arrow, in the search results: Start slides in again.
    #[test]
    fn back_from_the_results_it_waits_for_the_panel_again() {
        let mut s = open();
        s.note(Moved(Start), 200);
        s.note(Hidden(Start), 1000);
        s.note(Shown(Start), 2000);
        assert_eq!((s.strength(2000, true), s.strength(2190, false), s.next(2000, true, false)), (0, 0, Some(2300)));
        s.note(Moved(Start), 2200);
        assert_eq!((s.strength(2320, true), s.next(2320, true, false)), (100, None));
    }

    /// Windows closes it then, but tells so only when it is gone.
    #[test]
    fn it_is_gone_when_another_program_comes_to_the_front() {
        let mut s = open();
        s.note(Moved(Start), 200);
        s.note(Left, 1000);
        s.note(Hidden(Search), 1200);
        assert_eq!((s.is_open(), s.strength(1000, true), s.next(1200, true, false)), (false, 0, None));
    }

    #[test]
    fn it_is_gone_at_the_first_notice_of_closing() {
        let mut s = open();
        s.note(Moved(Start), 200);
        s.note(Hidden(Search), 1000);
        assert!(!s.is_open());
        // The end of the slide.
        s.note(Moved(Start), 1180);
        assert_eq!((s.strength(1180, true), s.strength(9000, false), s.next(1180, true, false)), (0, 0, None));
    }

    #[test]
    fn after_quick_presses_the_last_one_counts() {
        let mut s = Seen::new();
        for (n, at) in [(Shown(Search), 0), (Hidden(Search), 40), (Moved(Start), 90), (Shown(Search), 100), (Hidden(Search), 200)] {
            s.note(n, at);
        }
        assert_eq!((s.is_open(), s.strength(1000, true), s.next(1000, true, false)), (false, 0, None));
        s.note(Moved(Start), 960);
        s.note(Shown(Search), 1000);
        assert_eq!((s.strength(1299, true), s.strength(1420, true)), (0, 100));
    }
}
