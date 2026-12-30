//! Looks for the Windows taskbar: which parts of it stay visible, and giving back what was changed.

use crate::layout::{Rect, scale};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Layout {
    /// Full width, buttons at the left.
    Classic,
    /// Only a small tile around each button.
    Clear,
    /// A rounded bar around the buttons and one around the tray.
    #[default]
    Dock,
}

/// What can be adjusted, in 96-DPI units. A layout ignores what it has no use for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Adjust {
    /// Percent, of the icons too.
    pub opacity: u32,
    pub corners: i32,
    pub space: i32,
    /// One bar from edge to edge.
    pub full: bool,
}

pub const OPACITY: (u32, u32) = (40, 100);
pub const CORNERS: (i32, i32) = (0, 20);
pub const SPACE: (i32, i32) = (0, 12);
/// Left free above and below a dock, and at the ends of the taskbar.
const MARGIN: i32 = 2;
/// Left free above and below a tile.
const TILE: i32 = 4;
/// The "Show desktop" strip at the end is narrower than any button.
const BUTTON: i32 = 14;
/// Buttons with a larger gap between them do not belong together.
const GAP: i32 = 24;

impl Default for Adjust {
    fn default() -> Self {
        Adjust { opacity: 100, corners: 14, space: 6, full: false }
    }
}

/// The alignment before Paddock changed it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Before {
    Missing,
    Value(u32),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TaskbarSettings {
    pub on: bool,
    pub layout: Layout,
    pub classic: Adjust,
    pub clear: Adjust,
    pub dock: Adjust,
    /// The shape or opacity may not be normal. Saved before they are changed, and cleared when all is undone.
    pub changed: bool,
    /// Saved before the alignment is changed, so a crash can be undone.
    pub alignment_before: Option<Before>,
}

impl Default for TaskbarSettings {
    fn default() -> Self {
        let dock = Adjust::default();
        TaskbarSettings { on: false, layout: Layout::Dock, classic: dock, clear: Adjust { corners: 8, ..dock }, dock, changed: false, alignment_before: None }
    }
}

impl TaskbarSettings {
    /// The adjustments of the chosen layout.
    pub fn now(&self) -> Adjust {
        match self.layout {
            Layout::Classic => self.classic,
            Layout::Clear => self.clear,
            Layout::Dock => self.dock,
        }
    }

    pub fn now_mut(&mut self) -> &mut Adjust {
        match self.layout {
            Layout::Classic => &mut self.classic,
            Layout::Clear => &mut self.clear,
            Layout::Dock => &mut self.dock,
        }
    }

    pub fn clamp(&mut self) {
        for a in [&mut self.classic, &mut self.clear, &mut self.dock] {
            a.opacity = a.opacity.clamp(OPACITY.0, OPACITY.1);
            a.corners = a.corners.clamp(CORNERS.0, CORNERS.1);
            a.space = a.space.clamp(SPACE.0, SPACE.1);
        }
    }
}

/// A part of the taskbar that stays, in pixels inside its window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    pub rect: Rect,
    pub radius: i32,
}

/// What a button on the taskbar belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Program,
    Tray,
}

/// From what UI Automation says. Every button counts, so that one nobody knew of is not cut away.
pub fn part_of(button: bool, id: &str, class: &str) -> Option<Part> {
    if class.starts_with("SystemTray.") {
        Some(Part::Tray)
    } else {
        (button || id == "SearchButton").then_some(Part::Program)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cut {
    Whole,
    Shapes(Vec<Shape>),
    /// The buttons are not known, so nothing may be cut.
    Unknown,
}

/// For a taskbar that is hidden or on its way, both in screen pixels: all of it that is on the
/// screen, because the mouse has to find it there. None if it is in its place.
pub fn sliding(bar: Rect, screen: Rect, dpi: u32) -> Option<Shape> {
    let (left, top) = (bar.x.max(screen.x), bar.y.max(screen.y));
    let (right, bottom) = ((bar.x + bar.w).min(screen.x + screen.w), (bar.y + bar.h).min(screen.y + screen.h));
    let slack = scale(4, dpi);
    if bar.w - (right - left) <= slack && bar.h - (bottom - top) <= slack {
        return None;
    }
    let rect = if right > left && bottom > top {
        Rect { x: left - bar.x, y: top - bar.y, w: right - left, h: bottom - top }
    } else {
        Rect { x: 0, y: 0, ..bar }
    };
    Some(Shape { rect, radius: 0 })
}

/// From and to, along the taskbar.
type Span = (i32, i32);

/// `bar` is the size of the taskbar; `apps` and `tray` are inside it, all in pixels.
pub fn cut(layout: Layout, a: &Adjust, bar: (i32, i32), apps: &[Rect], tray: &[Rect], dpi: u32) -> Cut {
    if layout == Layout::Classic {
        return Cut::Whole;
    }
    let s = |v| scale(v, dpi);
    // At the left or right of the screen the same holds from top to bottom.
    let upright = bar.1 > bar.0;
    let (length, depth) = if upright { (bar.1, bar.0) } else { bar };
    let spans = |of: &[Rect]| -> Vec<Span> {
        let along = of.iter().map(|r| if upright { (r.y, r.y + r.h) } else { (r.x, r.x + r.w) });
        along.filter(|(from, to)| *from >= 0 && *to <= length && from < to).collect()
    };
    let (apps, tray) = (spans(apps), spans(tray));
    if apps.is_empty() {
        return Cut::Unknown;
    }
    let is_button = |(from, to): &Span| to - from >= s(BUTTON);
    let buttons = || apps.iter().chain(&tray).copied().filter(is_button);
    let (margin, spans) = match layout {
        Layout::Clear => (TILE, buttons().map(|(from, to)| (from + s(MARGIN), to - s(MARGIN))).collect()),
        _ if a.full => {
            let (first, last) = around(buttons()).unwrap_or((0, length));
            (MARGIN, vec![(first.min(s(a.space)), last.max(length - s(a.space)))])
        }
        _ => {
            let groups = join(apps, s(GAP)).into_iter().chain(around(tray.into_iter()));
            let wide = |(from, to): Span| ((from - s(a.space)).max(s(MARGIN)), (to + s(a.space)).min(length - s(MARGIN)));
            (MARGIN, join(groups.map(wide).collect(), 0))
        }
    };
    let shape = |(from, to): Span| {
        let (y, h) = (s(margin), depth - 2 * s(margin));
        let rect = if upright { Rect { x: y, y: from, w: h, h: to - from } } else { Rect { x: from, y, w: to - from, h } };
        Shape { rect, radius: s(a.corners) }
    };
    Cut::Shapes(spans.into_iter().map(shape).collect())
}

/// Makes one of those with no larger gap than this between them.
fn join(mut spans: Vec<Span>, gap: i32) -> Vec<Span> {
    spans.sort();
    let mut all: Vec<Span> = Vec::new();
    for (from, to) in spans {
        match all.last_mut() {
            Some(last) if from - last.1 <= gap => last.1 = last.1.max(to),
            _ => all.push((from, to)),
        }
    }
    all
}

/// From the start of the first to the end of the last.
fn around(spans: impl Iterator<Item = Span>) -> Option<Span> {
    spans.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
}

/// Both, while the buttons are still moving.
pub fn during(old: &[Shape], new: &[Shape]) -> Vec<Shape> {
    let gone = old.iter().filter(|s| !new.contains(s));
    new.iter().chain(gone).copied().collect()
}

/// What to do with the alignment in the registry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alignment {
    Leave,
    Write(u32),
    Remove,
}

const LEFT: u32 = 0;

pub fn enter_classic(current: Option<u32>, before: &mut Option<Before>) -> Alignment {
    if current == Some(LEFT) {
        return Alignment::Leave;
    }
    *before = Some(current.map_or(Before::Missing, Before::Value));
    Alignment::Write(LEFT)
}

/// Gives the earlier alignment back, unless the user has chosen another one meanwhile.
pub fn leave_classic(current: Option<u32>, before: &mut Option<Before>) -> Alignment {
    match before.take() {
        Some(b) if current == Some(LEFT) => match b {
            Before::Missing => Alignment::Remove,
            Before::Value(v) => Alignment::Write(v),
        },
        _ => Alignment::Leave,
    }
}


#[cfg(test)]
mod tests {
    use super::Layout::*;
    use super::*;

    const BAR: (i32, i32) = (1920, 48);

    fn r(x: i32, w: i32) -> Rect {
        Rect { x, y: 0, w, h: 48 }
    }

    fn std(layout: Layout) -> Adjust {
        TaskbarSettings { layout, ..Default::default() }.now()
    }

    fn shapes(layout: Layout, a: Adjust, bar: (i32, i32), apps: &[Rect], tray: &[Rect], dpi: u32) -> Vec<Shape> {
        match cut(layout, &a, bar, apps, tray, dpi) {
            Cut::Shapes(s) => s,
            other => panic!("{other:?}"),
        }
    }

    fn shape(x: i32, y: i32, w: i32, h: i32, radius: i32) -> Shape {
        Shape { rect: Rect { x, y, w, h }, radius }
    }

    #[test]
    fn dock_has_one_bar_for_buttons_and_one_for_the_tray() {
        let s = shapes(Dock, std(Dock), BAR, &[r(674, 45), r(719, 44)], &[r(1609, 32), r(1840, 80)], 96);
        assert_eq!(s, [shape(668, 2, 101, 44, 14), shape(1603, 2, 315, 44, 14)]);
    }

    #[test]
    fn dock_parts_that_touch_become_one() {
        assert_eq!(shapes(Dock, std(Dock), BAR, &[r(100, 1490)], &[r(1609, 311)], 96).len(), 2);
        assert_eq!(shapes(Dock, std(Dock), BAR, &[r(100, 1500)], &[r(1605, 315)], 96), [shape(94, 2, 1824, 44, 14)]);
    }

    #[test]
    fn buttons_that_stand_apart_get_their_own_bar() {
        // Widgets is at the far left when the buttons are centered.
        let s = shapes(Dock, std(Dock), BAR, &[r(10, 150), r(674, 45), r(719, 44)], &[r(1609, 311)], 96);
        assert_eq!(s, [shape(4, 2, 162, 44, 14), shape(668, 2, 101, 44, 14), shape(1603, 2, 315, 44, 14)]);
        // The first and the last two touch, the others do not.
        let s = shapes(Dock, std(Dock), BAR, &[r(10, 150), r(170, 44), r(1560, 44)], &[r(1609, 311)], 96);
        assert_eq!(s, [shape(4, 2, 216, 44, 14), shape(1554, 2, 364, 44, 14)]);
    }

    #[test]
    fn a_small_gap_does_not_split_a_dock() {
        let none = Adjust { space: 0, ..std(Dock) };
        assert_eq!(shapes(Dock, none, BAR, &[r(1450, 32), r(1487, 27), r(1514, 35)], &[], 96), [shape(1450, 2, 99, 44, 14)]);
    }

    #[test]
    fn every_button_counts_also_unknown_ones() {
        use Part::*;
        assert_eq!(part_of(true, "OverflowButton", "ToggleButton"), Some(Program));
        assert_eq!(part_of(true, "something new", ""), Some(Program));
        assert_eq!(part_of(false, "SearchButton", ""), Some(Program));
        assert_eq!(part_of(true, "SystemTrayIcon", "SystemTray.NormalButton"), Some(Tray));
        assert_eq!(part_of(false, "TaskbarFrame", "Taskbar.TaskbarFrameAutomationPeer"), None);
        assert_eq!(part_of(false, "", "Image"), None);
    }

    #[test]
    fn full_dock_is_one_bar_set_in_from_the_edges() {
        let full = Adjust { full: true, ..std(Dock) };
        assert_eq!(shapes(Dock, full, BAR, &[r(674, 45)], &[r(1609, 295), r(1908, 12)], 96), [shape(6, 2, 1908, 44, 14)]);
    }

    #[test]
    fn a_full_dock_never_cuts_a_button_at_the_edge() {
        let full = Adjust { full: true, space: 12, ..std(Dock) };
        assert_eq!(shapes(Dock, full, BAR, &[r(4, 45)], &[r(1609, 295), r(1908, 12)], 96), [shape(4, 2, 1904, 44, 14)]);
    }

    #[test]
    fn clear_has_a_tile_for_each_button() {
        let s = shapes(Clear, std(Clear), BAR, &[r(674, 45), r(719, 44)], &[r(1609, 32), r(1908, 12)], 96);
        assert_eq!(s, [shape(676, 4, 41, 40, 8), shape(721, 4, 40, 40, 8), shape(1611, 4, 28, 40, 8)]);
    }

    #[test]
    fn a_taskbar_without_known_buttons_is_left_alone() {
        assert_eq!(cut(Dock, &std(Dock), BAR, &[], &[r(1609, 32)], 96), Cut::Unknown);
        assert_eq!(cut(Clear, &std(Clear), BAR, &[r(5000, 44)], &[], 96), Cut::Unknown);
        assert_eq!(cut(Classic, &std(Classic), BAR, &[], &[], 96), Cut::Whole);
    }

    #[test]
    fn a_taskbar_without_a_tray_still_gets_its_dock() {
        assert_eq!(shapes(Dock, std(Dock), BAR, &[r(674, 45)], &[], 96), [shape(668, 2, 57, 44, 14)]);
    }

    #[test]
    fn sizes_follow_the_scaling() {
        let b = Rect { x: 500, y: 0, w: 55, h: 60 };
        assert_eq!(shapes(Dock, std(Dock), (1536, 60), &[b], &[], 120), [shape(492, 3, 71, 54, 18)]);
    }

    #[test]
    fn a_taskbar_at_the_side_is_shaped_along_its_height() {
        let b = |y, h| Rect { x: 0, y, w: 48, h };
        assert_eq!(shapes(Dock, std(Dock), (48, 1080), &[b(300, 44), b(344, 44)], &[], 96), [shape(2, 294, 44, 100, 14)]);
        assert_eq!(shapes(Clear, std(Clear), (48, 1080), &[b(300, 44)], &[], 96), [shape(4, 302, 40, 40, 8)]);
    }

    #[test]
    fn a_hidden_taskbar_keeps_all_that_is_left_of_it() {
        let screen = Rect { x: 0, y: 0, w: 1920, h: 1080 };
        let bar = |x, y, w, h| sliding(Rect { x, y, w, h }, screen, 96);
        assert_eq!(bar(0, 1032, 1920, 48), None);
        assert_eq!(bar(0, 1078, 1920, 48), Some(shape(0, 0, 1920, 2, 0)));
        assert_eq!(bar(0, 1060, 1920, 48), Some(shape(0, 0, 1920, 20, 0)));
        assert_eq!(bar(0, -46, 1920, 48), Some(shape(0, 46, 1920, 2, 0)));
        assert_eq!(bar(-46, 0, 48, 1080), Some(shape(46, 0, 2, 1080, 0)));
        assert_eq!(bar(1918, 0, 48, 1080), Some(shape(0, 0, 2, 1080, 0)));
        // Nothing left at all: then nothing is cut.
        assert_eq!(bar(0, 1090, 1920, 48), Some(shape(0, 0, 1920, 48, 0)));
        // Not hidden, only placed a little off.
        assert_eq!(bar(-1, 1033, 1922, 48), None);
    }

    #[test]
    fn while_buttons_move_nothing_is_cut() {
        let (a, b, c) = (shape(0, 2, 50, 44, 14), shape(60, 2, 50, 44, 14), shape(200, 2, 50, 44, 14));
        assert_eq!(during(&[a, c], &[b, c]), [b, c, a]);
        assert_eq!(during(&[], &[b]), [b]);
    }

    #[test]
    fn classic_remembers_what_was_there() {
        let mut b = None;
        assert_eq!((enter_classic(None, &mut b), b), (Alignment::Write(0), Some(Before::Missing)));
        assert_eq!((leave_classic(Some(0), &mut b), b), (Alignment::Remove, None));
        assert_eq!((enter_classic(Some(1), &mut b), b), (Alignment::Write(0), Some(Before::Value(1))));
        assert_eq!((leave_classic(Some(0), &mut b), b), (Alignment::Write(1), None));
    }

    #[test]
    fn an_alignment_the_user_chose_stays() {
        let mut b = None;
        assert_eq!((enter_classic(Some(0), &mut b), b), (Alignment::Leave, None));
        assert_eq!((leave_classic(Some(0), &mut b), b), (Alignment::Leave, None));
        let mut b = Some(Before::Missing);
        assert_eq!((leave_classic(Some(1), &mut b), b), (Alignment::Leave, None));
        let mut b = Some(Before::Value(1));
        assert_eq!((enter_classic(Some(0), &mut b), b), (Alignment::Leave, Some(Before::Value(1))));
    }
}
