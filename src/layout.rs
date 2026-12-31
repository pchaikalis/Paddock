//! Where fences go on the monitors, and where items go inside a fence.

use crate::model::Placement;
use std::ops::Range;

/// Sizes in 96-DPI units.
pub const TITLE_H: i32 = 28;
/// The normal icon size, and all sizes there are. The largest still fits the narrowest fence.
pub const ICON: i32 = 48;
pub const ICONS: [i32; 8] = [24, 32, 40, 48, 56, 64, 80, 96];
pub const MIN_W: i32 = 120;
pub const MIN_H: i32 = 120;
/// How close to the bottom of the screen a fence attaches to it.
pub const SNAP: i32 = 16;

/// Pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Monitor {
    pub id: String,
    pub work: Rect,
    pub dpi: u32,
    pub primary: bool,
}

pub fn scale(v: i32, dpi: u32) -> i32 {
    (v as f64 * dpi as f64 / 96.0).round() as i32
}

/// The pixel rectangle for a saved placement, kept on screen. A missing monitor falls back to
/// the primary one; the placement itself is not changed, so the fence returns with its monitor.
pub fn resolve(p: &Placement, monitors: &[Monitor]) -> Rect {
    let found = monitors.iter().find(|m| m.id == p.monitor);
    let Some(m) = found.or(monitors.iter().find(|m| m.primary)).or(monitors.first()) else {
        return Rect { x: p.x, y: p.y, w: p.w, h: p.h };
    };
    let w = scale(p.w, m.dpi).min(m.work.w);
    let h = scale(p.h, m.dpi).min(m.work.h);
    Rect {
        x: m.work.x + scale(p.x, m.dpi).clamp(0, m.work.w - w),
        y: m.work.y + scale(p.y, m.dpi).clamp(0, m.work.h - h),
        w,
        h,
    }
}

/// Where a fence is shown: rolled up only its title bar, and at the bottom of the screen if it is
/// attached there.
pub fn stand(p: &Placement, rolled_up: bool, at_bottom: bool, monitors: &[Monitor]) -> Rect {
    let h = if rolled_up { TITLE_H } else { p.h };
    let r = resolve(&Placement { h, ..p.clone() }, monitors);
    match nearest(r, monitors).filter(|_| at_bottom) {
        Some(m) => Rect { y: m.work.y + m.work.h - r.h, ..r },
        None => r,
    }
}

/// Where a fence is while it opens or closes and is `h` high.
pub fn on_the_way(closed: Rect, open: Rect, h: i32) -> Rect {
    let y = closed.y + (open.y - closed.y) * (h - closed.h) / (open.h - closed.h).max(1);
    Rect { y, h, ..open }
}

/// Whether a fence let go here belongs to the bottom of the screen.
pub fn reaches_bottom(r: Rect, monitors: &[Monitor]) -> bool {
    nearest(r, monitors).is_some_and(|m| r.y + r.h >= m.work.y + m.work.h - scale(SNAP, m.dpi))
}

/// How far from the top of a window of height `h` the title bar is, and the items.
pub fn title_top(h: i32, dpi: u32, at_bottom: bool) -> i32 {
    if at_bottom { (h - scale(TITLE_H, dpi)).max(0) } else { 0 }
}

pub fn body_top(dpi: u32, at_bottom: bool) -> i32 {
    if at_bottom { 0 } else { scale(TITLE_H, dpi) }
}

/// The monitor a rectangle overlaps most. One that is only over a taskbar overlaps none.
fn nearest(r: Rect, monitors: &[Monitor]) -> Option<&Monitor> {
    let key = |m: &&Monitor| {
        let w = (r.x + r.w).min(m.work.x + m.work.w) - r.x.max(m.work.x);
        let h = (r.y + r.h).min(m.work.y + m.work.h) - r.y.max(m.work.y);
        let away = w.min(0) as i64 + h.min(0) as i64;
        (w.max(0) as i64 * h.max(0) as i64, away, m.primary)
    };
    monitors.iter().max_by_key(key)
}

/// The placement for a pixel rectangle, on the monitor it overlaps most.
pub fn capture(r: Rect, monitors: &[Monitor]) -> Placement {
    let Some(m) = nearest(r, monitors) else {
        return Placement { monitor: String::new(), x: r.x, y: r.y, w: r.w, h: r.h };
    };
    let unscale = |v: i32| (v as f64 * 96.0 / m.dpi as f64).round() as i32;
    Placement {
        monitor: m.id.clone(),
        x: unscale(r.x - m.work.x),
        y: unscale(r.y - m.work.y),
        w: unscale(r.w),
        h: unscale(r.h),
    }
}

/// Which edges of a fence are being dragged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Edges {
    pub left: bool,
    pub top: bool,
    pub right: bool,
    pub bottom: bool,
}

/// The part of a fence under the mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    Edge(Edges),
    Back,
    Arrow,
    Title,
    Body,
}

/// `w` and `h` are the window size in pixels. A rolled-up fence resizes only sideways,
/// and one attached to the bottom keeps its lower edge.
#[allow(clippy::too_many_arguments)]
pub fn zone(x: i32, y: i32, w: i32, h: i32, dpi: u32, back: bool, rolled_up: bool, arrow: bool, at_bottom: bool) -> Zone {
    let grip = scale(5, dpi);
    let edges = Edges {
        left: x < grip,
        top: y < grip && !rolled_up,
        right: x >= w - grip,
        bottom: y >= h - grip && !rolled_up && !at_bottom,
    };
    let side = scale(TITLE_H, dpi);
    if edges != Edges::default() {
        Zone::Edge(edges)
    } else if !(0..side).contains(&(y - title_top(h, dpi, at_bottom))) {
        Zone::Body
    } else if back && x < side {
        Zone::Back
    } else if arrow && x >= w - side {
        Zone::Arrow
    } else {
        Zone::Title
    }
}

/// The size to remember after a drag. `edges` is None for a move, which keeps the size, also
/// between monitors with different scaling. Rolled up, the height is not the user's choice.
pub fn stored_size(edges: Option<Edges>, old: (i32, i32), new: (i32, i32)) -> (i32, i32) {
    match edges {
        None => old,
        Some(e) if e.top || e.bottom => new,
        Some(_) => (new.0, old.1),
    }
}

/// The rectangle after dragging `edges` by (dx, dy), never below the minimum size.
pub fn resize(r: Rect, edges: Edges, dx: i32, dy: i32, dpi: u32) -> Rect {
    let axis = |pos: i32, len: i32, d: i32, near: bool, far: bool, min: i32| {
        if near {
            let new = (len - d).max(min);
            (pos + len - new, new)
        } else if far {
            (pos, (len + d).max(min))
        } else {
            (pos, len)
        }
    };
    let (x, w) = axis(r.x, r.w, dx, edges.left, edges.right, scale(MIN_W, dpi));
    let (y, h) = axis(r.y, r.h, dy, edges.top, edges.bottom, scale(MIN_H, dpi));
    Rect { x, y, w, h }
}

/// The icon size after turning the wheel by `delta`, and what is left of the turn: a touchpad sends
/// many small ones. `turned` is what was left before.
pub fn zoom(icon: i32, turned: i32, delta: i32) -> (i32, i32) {
    // Turning back counts from where it turns.
    let turned = if turned.signum() == -delta.signum() { delta } else { turned + delta };
    let next = |size: i32| {
        let found = if turned > 0 { ICONS.iter().find(|i| **i > size) } else { ICONS.iter().rev().find(|i| **i < size) };
        found.copied().unwrap_or(size)
    };
    ((0..(turned / 120).abs()).fold(icon, |size, _| next(size)), turned % 120)
}

/// Item layout in a fence body (the part below the title), in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    pub width: i32,
    pub height: i32,
    pub count: usize,
    pub scroll: i32,
    pub dpi: u32,
    /// In 96-DPI units.
    pub icon: i32,
}

impl Grid {
    /// Columns and cell height. The columns share the whole width.
    fn metrics(&self) -> (i32, i32) {
        // Below small icons there is still room for a name.
        let least = scale((self.icon + 40).max(72), self.dpi);
        ((self.width / least).max(1), scale(self.icon + 44, self.dpi))
    }

    /// The room above the first row.
    fn above(&self) -> i32 {
        scale(4, self.dpi)
    }

    /// The same items with icons of another size, scrolled so that the first one in view stays.
    pub fn resized(&self, icon: i32) -> Grid {
        let (cols, h) = self.metrics();
        let first = (self.scroll / h * cols) as usize;
        let mut g = Grid { icon, scroll: 0, ..*self };
        g.scroll = (g.cell(first.min(self.count)).y - g.above()).min(g.max_scroll());
        g
    }

    /// How far one notch of the wheel scrolls.
    pub fn row(&self) -> i32 {
        self.metrics().1
    }

    /// Where a turn of the wheel leads, from the goal of the one before, and whether to glide
    /// there: a touchpad's small steps are smooth already.
    pub fn turned(&self, goal: i32, delta: i32) -> (i32, bool) {
        ((goal - delta * self.row() / 120).clamp(0, self.max_scroll()), delta.abs() >= 120)
    }

    pub fn cell(&self, index: usize) -> Rect {
        let (cols, h) = self.metrics();
        let (col, row) = (index as i32 % cols, index as i32 / cols);
        let x = col * self.width / cols;
        Rect { x, y: self.above() + row * h - self.scroll, w: ((col + 1) * self.width / cols - x).max(1), h }
    }

    pub fn hit(&self, x: i32, y: i32) -> Option<usize> {
        if !(Rect { x: 0, y: 0, w: self.width, h: self.height }).contains(x, y) {
            return None;
        }
        self.visible().find(|i| self.cell(*i).contains(x, y))
    }

    /// Where an item dropped at this point should be inserted, from 0 to `count`.
    pub fn insert_index(&self, x: i32, y: i32) -> usize {
        let (cols, h) = self.metrics();
        let row = ((y + self.scroll - self.above()) / h).max(0);
        // Between which two middles of cells it is.
        let col = (0..cols).filter(|c| x >= (2 * c + 1) * self.width / (2 * cols)).count() as i32;
        ((row * cols + col) as usize).min(self.count)
    }

    pub fn max_scroll(&self) -> i32 {
        let (cols, h) = self.metrics();
        let rows = (self.count as i32 + cols - 1) / cols;
        if rows == 0 { 0 } else { (self.above() + rows * h - self.height).max(0) }
    }

    pub fn visible(&self) -> Range<usize> {
        let (cols, h) = self.metrics();
        let scrolled = self.scroll - self.above();
        let first = (scrolled.max(0) / h * cols) as usize;
        let last = ((scrolled + self.height + h - 1).max(0) / h * cols) as usize;
        first.min(self.count)..last.min(self.count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wheel_adds_to_where_it_is_going() {
        let g = Grid { width: 320, height: 200, count: 40, scroll: 0, dpi: 96, icon: 48 };
        let (row, end) = (g.row(), g.max_scroll());
        assert_eq!(g.turned(0, -120), (row, true));
        assert_eq!(g.turned(row, -120), (2 * row, true));
        assert_eq!(g.turned(row, 240), (0, true));
        assert_eq!(g.turned(end, -120), (end, true));
        // A touchpad's small steps are smooth already.
        assert_eq!(g.turned(100, -30), (100 + row / 4, false));
    }

    #[test]
    fn an_opening_fence_keeps_the_edge_that_stays() {
        let r = |y, h| Rect { x: 10, y, w: 300, h };
        assert_eq!(on_the_way(r(100, 28), r(100, 228), 128), r(100, 128));
        // At the bottom of the screen the lower edge stays, at every height.
        assert!((28..=228).all(|h| on_the_way(r(1012, 28), r(812, 228), h) == r(1040 - h, h)));
        // One that has to move up to have room arrives together with its height.
        assert_eq!(on_the_way(r(1000, 28), r(900, 228), 128), r(950, 128));
        assert_eq!(on_the_way(r(100, 28), r(100, 28), 28), r(100, 28));
    }

    fn mon(id: &str, x: i32, y: i32, w: i32, h: i32, dpi: u32, primary: bool) -> Monitor {
        Monitor { id: id.into(), work: Rect { x, y, w, h }, dpi, primary }
    }

    fn two() -> [Monitor; 2] {
        [mon("A", 0, 0, 1920, 1040, 96, true), mon("B", -1536, -100, 1536, 824, 120, false)]
    }

    fn at(monitor: &str, x: i32, y: i32, w: i32, h: i32) -> Placement {
        Placement { monitor: monitor.into(), x, y, w, h }
    }

    fn grid(width: i32, height: i32, count: usize, scroll: i32) -> Grid {
        Grid { width, height, count, scroll, dpi: 96, icon: ICON }
    }

    #[test]
    fn round_trips_on_left_monitor_at_125_percent() {
        let p = at("B", 40, 80, 320, 220);
        let r = resolve(&p, &two());
        assert_eq!(r, Rect { x: -1486, y: 0, w: 400, h: 275 });
        assert_eq!(capture(r, &two()), p);
    }

    #[test]
    fn repeated_round_trips_do_not_drift() {
        for v in 1..200 {
            let p = at("B", v, v, 300 + v, 200 + v);
            assert_eq!(capture(resolve(&p, &two()), &two()), p);
        }
    }

    #[test]
    fn unplugged_monitor_falls_back_to_primary() {
        let p = at("GONE", 40, 80, 320, 220);
        assert_eq!(resolve(&p, &two()), Rect { x: 40, y: 80, w: 320, h: 220 });
    }

    #[test]
    fn fence_is_pulled_back_on_screen() {
        assert_eq!(resolve(&at("A", 5000, 3000, 320, 220), &two()), Rect { x: 1600, y: 820, w: 320, h: 220 });
        assert_eq!(resolve(&at("A", -50, -50, 320, 220), &two()), Rect { x: 0, y: 0, w: 320, h: 220 });
    }

    #[test]
    fn oversized_fence_keeps_title_on_screen() {
        let r = resolve(&at("A", 0, 100, 320, 5000), &two());
        assert_eq!((r.y, r.h), (0, 1040));
    }

    #[test]
    fn grid_wraps_and_hits() {
        let g = grid(264, 200, 4, 0);
        assert_eq!(g.cell(3), Rect { x: 0, y: 96, w: 88, h: 92 });
        assert_eq!(g.hit(10, 100), Some(3));
        assert_eq!(g.hit(200, 100), None);
        assert_eq!(g.hit(-1, 10), None);
    }

    #[test]
    fn grid_narrower_than_one_cell_has_one_column() {
        assert_eq!(grid(50, 200, 2, 0).cell(1).y, 96);
    }

    #[test]
    fn scrolling_limits_and_visible_range() {
        let g = grid(88, 92, 10, 96);
        assert_eq!(g.max_scroll(), 832);
        assert_eq!(g.visible(), 1..2);
        assert_eq!(grid(88, 92, 10, 100).visible(), 1..3);
        assert_eq!(grid(88, 920, 3, 0).max_scroll(), 0);
        assert_eq!(grid(88, 920, 0, 0).visible(), 0..0);
    }

    #[test]
    fn columns_share_the_whole_width() {
        // Three columns of 88 would leave 56 empty at the right.
        let g = grid(320, 200, 7, 0);
        let cells: Vec<Rect> = (0..3).map(|i| g.cell(i)).collect();
        assert_eq!((cells[0].x, cells[2].x + cells[2].w), (0, 320));
        assert!(cells.windows(2).all(|c| c[0].x + c[0].w == c[1].x && (c[0].w - c[1].w).abs() <= 1));
        assert_eq!(g.cell(3).x, 0);
        // Every place in the row belongs to an item, and a drop there goes next to it.
        assert!((0..320).all(|x| g.hit(x, 50).is_some_and(|i| [i, i + 1].contains(&g.insert_index(x, 50)))));
    }

    #[test]
    fn there_is_some_room_above_the_first_row() {
        let g = grid(264, 92, 30, 0);
        assert_eq!(g.cell(0).y, 4);
        assert_eq!(g.hit(10, 2), None);
        let end = Grid { scroll: g.max_scroll(), ..g };
        assert_eq!(end.cell(29).y + end.cell(29).h, 92);
        assert!(end.visible().contains(&29));
    }

    #[test]
    fn wheel_steps_through_the_icon_sizes() {
        assert_eq!(zoom(48, 0, 120), (56, 0));
        assert_eq!(zoom(48, 0, -120), (40, 0));
        assert_eq!(zoom(48, 0, 360), (80, 0));
        assert_eq!(zoom(96, 0, 120), (96, 0));
        assert_eq!(zoom(24, 0, -240), (24, 0));
        assert_eq!(zoom(50, 0, -120), (48, 0)); // edited by hand
    }

    #[test]
    fn small_wheel_turns_add_up() {
        assert_eq!(zoom(48, 0, 50), (48, 50));
        assert_eq!(zoom(48, 100, 50), (56, 30));
        assert_eq!(zoom(48, 100, -50), (48, -50));
    }

    #[test]
    fn cells_follow_the_icon_size() {
        let g = grid(320, 200, 12, 0);
        assert_eq!(g.resized(96).cell(1), Rect { x: 160, y: 4, w: 160, h: 140 });
        assert_eq!(g.resized(24).cell(4), Rect { x: 0, y: 72, w: 80, h: 68 });
        assert_eq!(g.resized(ICON), g);
        // The narrowest fence: the largest icon is in the middle of it.
        assert_eq!(grid(MIN_W, 92, 2, 0).resized(96).cell(1), Rect { x: 0, y: 144, w: 120, h: 140 });
    }

    #[test]
    fn first_visible_item_stays_when_icons_are_resized() {
        let g = grid(264, 92, 30, 4 * 92); // 3 columns, item 12 first
        for icon in ICONS {
            let r = g.resized(icon);
            assert!(r.visible().contains(&12), "{icon}");
            assert!(r.scroll <= r.max_scroll());
        }
        assert_eq!(grid(264, 900, 3, 0).resized(96).scroll, 0);
    }

    #[test]
    fn insert_index_uses_the_half_of_the_cell() {
        let g = grid(264, 200, 4, 0);
        assert_eq!(g.insert_index(100, 10), 1); // left half of item 1
        assert_eq!(g.insert_index(160, 10), 2); // right half of item 1
        assert_eq!(g.insert_index(200, 150), 4); // empty space after the last item
        assert_eq!(g.insert_index(-20, -20), 0);
    }

    #[test]
    fn zones_of_a_fence() {
        let z = |x, y| zone(x, y, 320, 220, 96, true, false, true, false);
        assert_eq!(z(1, 100), Zone::Edge(Edges { left: true, ..Default::default() }));
        assert_eq!(z(318, 218), Zone::Edge(Edges { right: true, bottom: true, ..Default::default() }));
        assert_eq!(z(15, 14), Zone::Back);
        assert_eq!(z(305, 14), Zone::Arrow);
        assert_eq!(z(150, 14), Zone::Title);
        assert_eq!(z(150, 100), Zone::Body);
        assert_eq!(zone(15, 14, 320, 220, 96, false, false, true, false), Zone::Title);
    }

    #[test]
    fn without_an_arrow_its_place_is_title() {
        assert_eq!(zone(305, 14, 320, 220, 96, false, false, false, false), Zone::Title);
        assert_eq!(zone(305, 14, 320, 220, 96, false, false, true, false), Zone::Arrow);
    }

    #[test]
    fn only_a_dragged_top_or_bottom_edge_changes_the_stored_height() {
        let side = Edges { right: true, ..Default::default() };
        let corner = Edges { right: true, bottom: true, ..Default::default() };
        assert_eq!(stored_size(None, (320, 220), (300, 28)), (320, 220));
        assert_eq!(stored_size(Some(side), (320, 220), (400, 28)), (400, 220));
        assert_eq!(stored_size(Some(corner), (320, 220), (400, 300)), (400, 300));
    }

    #[test]
    fn rolled_up_fence_resizes_only_sideways() {
        assert_eq!(zone(150, 27, 320, 28, 96, false, true, true, false), Zone::Title);
        assert_eq!(zone(150, 0, 320, 28, 96, false, true, true, false), Zone::Title);
        assert_eq!(zone(0, 27, 320, 28, 96, false, true, true, false), Zone::Edge(Edges { left: true, ..Default::default() }));
    }

    #[test]
    fn at_the_bottom_only_the_top_edge_moves() {
        let p = at("B", 40, 80, 320, 220);
        let open = stand(&p, false, true, &two());
        let shut = stand(&p, true, true, &two());
        assert_eq!(open, Rect { x: -1486, y: 724 - 275, w: 400, h: 275 });
        assert_eq!(shut, Rect { x: -1486, y: 724 - 35, w: 400, h: 35 });
        // The title is in the same place on the screen.
        assert_eq!(open.y + title_top(open.h, 120, true), shut.y + title_top(shut.h, 120, true));
        assert_eq!(stand(&p, false, false, &two()), resolve(&p, &two()));
        assert_eq!(stand(&p, true, false, &two()).h, 35);
    }

    #[test]
    fn attaches_near_or_below_the_bottom() {
        let r = |y, h| Rect { x: 100, y, w: 320, h };
        assert!(reaches_bottom(r(804, 220), &two()));
        assert!(!reaches_bottom(r(803, 220), &two()));
        assert!(reaches_bottom(r(1000, 220), &two()));
        assert!(reaches_bottom(r(1050, 28), &two()));
        assert!(!reaches_bottom(r(500, 28), &two()));
        assert!(!reaches_bottom(r(0, 28), &[]));
    }

    #[test]
    fn over_a_taskbar_it_stays_on_that_monitor() {
        let strip = Rect { x: -1000, y: 730, w: 400, h: 35 };
        assert_eq!(capture(strip, &two()).monitor, "B");
        assert!(reaches_bottom(strip, &two()));
    }

    #[test]
    fn zones_with_the_title_at_the_bottom() {
        let z = |x, y| zone(x, y, 320, 220, 96, true, false, true, true);
        assert_eq!(z(150, 14), Zone::Body);
        assert_eq!(z(150, 191), Zone::Body);
        assert_eq!((z(150, 192), z(150, 219)), (Zone::Title, Zone::Title));
        assert_eq!((z(15, 205), z(305, 205)), (Zone::Back, Zone::Arrow));
        assert_eq!(z(150, 1), Zone::Edge(Edges { top: true, ..Default::default() }));
        assert_eq!(zone(150, 1, 320, 28, 96, false, true, true, true), Zone::Title);
        assert_eq!((body_top(96, true), body_top(96, false)), (0, 28));
    }

    #[test]
    fn resizing_stops_at_the_minimum_and_keeps_the_other_edge() {
        let r = Rect { x: 100, y: 100, w: 320, h: 220 };
        let left_top = Edges { left: true, top: true, ..Default::default() };
        assert_eq!(resize(r, left_top, 900, 900, 96), Rect { x: 300, y: 200, w: 120, h: 120 });
        let right = Edges { right: true, ..Default::default() };
        assert_eq!(resize(r, right, 10, 50, 96), Rect { x: 100, y: 100, w: 330, h: 220 });
        assert_eq!(resize(r, right, -900, 0, 144).w, 180);
    }
}
