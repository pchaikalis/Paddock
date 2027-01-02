//! Looks for the Windows taskbar: which parts of it stay visible, and giving back what was changed.

use crate::layout::{Rect, scale};
use crate::motion::{FLOW_MS, INWARD_MS, SHAPE_MS, ease, swing};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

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

/// The style of the taskbar. The layout decides its shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    Plain,
    /// A line in the accent color.
    Outline,
    /// A shadow and a fine light edge.
    Floating,
    /// What is behind shows through, blurred.
    Frosted,
    /// Windows' dark mode, with a black of the chosen darkness.
    Dark,
    /// A glass edge that swings.
    Liquid,
}

/// What Windows can show now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Can {
    pub blur: bool,
    /// Its taskbar and Start are dark.
    pub dark: bool,
}

/// For `deserialize_with`: whatever this version does not know is Plain, or the whole file would count as damaged.
pub fn known_theme<'de, D: Deserializer<'de>>(d: D) -> Result<Theme, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    // Serde would also take {"Dark": null}.
    Ok(if v.is_string() { Theme::deserialize(v).unwrap_or_default() } else { Theme::Plain })
}

/// What Frosted and Liquid have instead of the layout's own adjustments.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Frost {
    #[serde(deserialize_with = "crate::model::whole")]
    pub opacity: u32,
    pub corners: i32,
}

impl Default for Frost {
    fn default() -> Self {
        Frost { opacity: 70, corners: 8 }
    }
}

/// What can be adjusted, in 96-DPI units. A layout ignores what it has no use for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Adjust {
    /// Percent, of the icons too.
    #[serde(deserialize_with = "crate::model::whole")]
    pub opacity: u32,
    pub corners: i32,
    pub space: i32,
    /// One bar from edge to edge.
    pub full: bool,
}

pub const OPACITY: (u32, u32) = (40, 100);
/// When all is solid, nothing shows through.
pub const FROST_OPACITY: (u32, u32) = (40, 90);
/// Of the black in Dark, in percent.
pub const DARKNESS: (u32, u32) = (20, 60);
pub const CORNERS: (i32, i32) = (0, 20);
pub const FROST_CORNERS: (i32, i32) = (0, 8);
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
    #[serde(deserialize_with = "known_theme")]
    pub theme: Theme,
    pub frost: Frost,
    pub liquid: Frost,
    #[serde(deserialize_with = "crate::model::whole")]
    pub darkness: u32,
    /// Fades while it is not in use.
    pub fade: bool,
    /// The shape or opacity may not be normal. Saved before they are changed, and cleared when all is undone.
    pub changed: bool,
    /// Saved before the alignment is changed, so a crash can be undone.
    pub alignment_before: Option<Before>,
}

impl Default for TaskbarSettings {
    fn default() -> Self {
        let dock = Adjust::default();
        TaskbarSettings { on: false, layout: Layout::Dock, classic: dock, clear: Adjust { corners: 8, ..dock }, dock, theme: Theme::Plain, frost: Frost::default(), liquid: Frost { opacity: 70, corners: 20 }, darkness: 30, fade: false, changed: false, alignment_before: None }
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

    /// What shows. In Clear, Frosted would need a window for every button.
    pub fn theme_now(&self, can: Can) -> Theme {
        match self.theme {
            Theme::Frosted if !can.blur || self.layout == Layout::Clear => Theme::Plain,
            Theme::Dark if !can.dark => Theme::Plain,
            t => t,
        }
    }

    /// What is behind Frosted and Liquid shows blurred. In Clear it would need a window for every button.
    pub fn blurs(&self, can: Can) -> bool {
        can.blur && self.layout != Layout::Clear
    }

    /// The adjustments that count.
    pub fn look_now(&self, can: Can) -> Adjust {
        match self.theme_now(can) {
            Theme::Frosted => Adjust { opacity: self.frost.opacity, corners: self.frost.corners, ..self.now() },
            // Without blur it has those of the layout.
            Theme::Liquid if can.blur => Adjust { opacity: self.liquid.opacity, corners: self.liquid.corners, ..self.now() },
            Theme::Dark => Adjust { opacity: 100, ..self.now() },
            _ => self.now(),
        }
    }

    pub fn set_opacity(&mut self, n: u32, can: Can) {
        // It has a darkness instead, also while Plain shows in its place.
        if self.theme == Theme::Dark {
            return;
        }
        match self.theme_now(can) {
            Theme::Frosted => self.frost.opacity = n,
            Theme::Liquid if can.blur => self.liquid.opacity = n,
            _ => self.now_mut().opacity = n,
        }
    }

    pub fn set_corners(&mut self, n: i32, can: Can) {
        match self.theme_now(can) {
            Theme::Frosted => self.frost.corners = frost_corners(n),
            Theme::Liquid if can.blur => self.liquid.corners = n,
            _ => self.now_mut().corners = n,
        }
    }

    pub fn clamp(&mut self) {
        self.frost.opacity = self.frost.opacity.clamp(FROST_OPACITY.0, FROST_OPACITY.1);
        self.frost.corners = frost_corners(self.frost.corners);
        self.liquid.opacity = self.liquid.opacity.clamp(FROST_OPACITY.0, FROST_OPACITY.1);
        self.liquid.corners = self.liquid.corners.clamp(CORNERS.0, CORNERS.1);
        self.darkness = self.darkness.clamp(DARKNESS.0, DARKNESS.1);
        for a in [&mut self.classic, &mut self.clear, &mut self.dock] {
            a.opacity = a.opacity.clamp(OPACITY.0, OPACITY.1);
            a.corners = a.corners.clamp(CORNERS.0, CORNERS.1);
            a.space = a.space.clamp(SPACE.0, SPACE.1);
        }
    }
}

/// Windows rounds a blurred window only like this.
pub fn frost_corners(n: i32) -> i32 {
    match n {
        ..=1 => 0,
        2..=5 => 4,
        _ => 8,
    }
}

/// A part of the taskbar that stays, in pixels inside its window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    pub rect: Rect,
    pub radius: i32,
    /// Its button's, if it has only one, otherwise 0.
    pub key: u64,
}

/// `key` tells it apart from the others, also the next time they are read. Never 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Button {
    pub rect: Rect,
    pub key: u64,
}

/// For the automation ids of all buttons, as they stand. Equal ones are told apart by their order.
pub fn keys(ids: &[String]) -> Vec<u64> {
    let mut counts = HashMap::new();
    let key = |id: &String| {
        let n = counts.entry(id.clone()).and_modify(|n| *n += 1).or_insert(0);
        let mut h = DefaultHasher::new();
        (id, *n).hash(&mut h);
        h.finish().max(1)
    };
    ids.iter().map(key).collect()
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
    Some(Shape { rect, radius: 0, key: 0 })
}

/// From and to, along the taskbar.
type Span = (i32, i32);

/// One direction for all: at the left or right of the screen the same holds from top to bottom.
struct Line {
    upright: bool,
    length: i32,
    depth: i32,
    dpi: u32,
    corners: i32,
}

impl Line {
    fn of(bar: (i32, i32), a: &Adjust, dpi: u32) -> Line {
        let upright = bar.1 > bar.0;
        let (length, depth) = if upright { (bar.1, bar.0) } else { bar };
        Line { upright, length, depth, dpi, corners: a.corners }
    }

    /// Those that are inside the taskbar.
    fn spans(&self, of: &[Button]) -> Vec<(Span, u64)> {
        let along = |b: &Button| (span(&b.rect, self.upright), b.key);
        of.iter().map(along).filter(|((from, to), _)| *from >= 0 && *to <= self.length && from < to).collect()
    }

    fn shape(&self, (from, to): Span, margin: i32, key: u64) -> Shape {
        let (y, h) = (scale(margin, self.dpi), self.depth - 2 * scale(margin, self.dpi));
        let rect = if self.upright { Rect { x: y, y: from, w: h, h: to - from } } else { Rect { x: from, y, w: to - from, h } };
        Shape { rect, radius: scale(self.corners, self.dpi), key }
    }

    /// For one button of a clear taskbar. None if it is too narrow to be one.
    fn tile(&self, ((from, to), key): (Span, u64)) -> Option<Shape> {
        let free = scale(MARGIN, self.dpi);
        (to - from >= scale(BUTTON, self.dpi)).then(|| self.shape((from + free, to - free), TILE, key))
    }
}

fn span(r: &Rect, upright: bool) -> Span {
    if upright { (r.y, r.y + r.h) } else { (r.x, r.x + r.w) }
}

/// `bar` is the size of the taskbar; `apps` and `tray` are inside it, all in pixels.
pub fn cut(layout: Layout, a: &Adjust, bar: (i32, i32), apps: &[Button], tray: &[Button], dpi: u32) -> Cut {
    if layout == Layout::Classic {
        return Cut::Whole;
    }
    let s = |v| scale(v, dpi);
    let line = Line::of(bar, a, dpi);
    let (apps, tray) = (line.spans(apps), line.spans(tray));
    if apps.is_empty() {
        return Cut::Unknown;
    }
    if layout == Layout::Clear {
        return Cut::Shapes(apps.into_iter().chain(tray).filter_map(|b| line.tile(b)).collect());
    }
    let only = |v: Vec<(Span, u64)>| v.into_iter().map(|(span, _)| span).collect::<Vec<_>>();
    let (apps, tray, length) = (only(apps), only(tray), line.length);
    let spans = if a.full {
        let is_button = |(from, to): &Span| to - from >= s(BUTTON);
        let (first, last) = around(apps.into_iter().chain(tray).filter(is_button)).unwrap_or((0, length));
        vec![(first.min(s(a.space)), last.max(length - s(a.space)))]
    } else {
        let groups = join(apps, s(GAP)).into_iter().chain(around(tray.into_iter()));
        let wide = |(from, to): Span| ((from - s(a.space)).max(s(MARGIN)), (to + s(a.space)).min(length - s(MARGIN)));
        join(groups.map(wide).collect(), 0)
    };
    Cut::Shapes(spans.into_iter().map(|span| line.shape(span, MARGIN, 0)).collect())
}

/// If Windows tells late that the buttons move, they are on their way already: the shapes start this
/// many milliseconds ahead.
pub const HEAD_START: u64 = 50;

/// The buttons of a taskbar that has not told yet that they move, although another one has: joined,
/// and with room at the ends, whichever way they go.
pub fn loose(now: &[Button], bar: (i32, i32), dpi: u32) -> Vec<Button> {
    longer(now, now, true, bar, dpi)
}

/// The buttons while they slide, each as long as its whole way since `before`. Windows tells the
/// new places before the buttons go there, or late and only in part. So neighbours are joined,
/// and an end that moves outward reaches as far as one new button pushes it. The place of a button
/// that is gone stays too: of several with equal ids, another one may still be sliding away from it.
pub fn reach(before: &[Button], now: &[Button], bar: (i32, i32), dpi: u32) -> Vec<Button> {
    longer(before, now, false, bar, dpi)
}

/// `room`: at the ends, whether something moves there or not.
fn longer(before: &[Button], now: &[Button], room: bool, bar: (i32, i32), dpi: u32) -> Vec<Button> {
    let upright = bar.1 > bar.0;
    let length = bar.0.max(bar.1);
    let middle = |n: Span| (n.0 + n.1) / 2;
    // Longer by this, but not past the ends of the taskbar.
    let with = |b: &Button, start: i32, end: i32| {
        let (from, to) = span(&b.rect, upright);
        let (start, end) = (start.max(0).min(from), end.min(length).max(to));
        let r = b.rect;
        let rect = if upright { Rect { y: start, h: end - start, ..r } } else { Rect { x: start, w: end - start, ..r } };
        Button { rect, ..*b }
    };
    let mut row: Vec<(Span, Button)> = now.iter().map(|b| (span(&b.rect, upright), *b)).collect();
    row.sort_by_key(|b| b.0);
    let near = |a: Span, b: Span| b.0 - a.1 <= scale(GAP, dpi);
    let long = |(i, (at, b)): (usize, &(Span, Button))| {
        // So far one new button pushes the ends: at the side of the screen by all of its length.
        let ((from, to), push) = (*at, (at.1 - at.0) / if upright { 1 } else { 2 });
        let old = before.iter().find(|o| o.key == b.key).map_or(*at, |o| span(&o.rect, upright));
        let left = i.checked_sub(1).map(|i| row[i].0).filter(|n| near(*n, *at));
        let right = row.get(i + 1).map(|n| n.0).filter(|n| near(*at, *n));
        let start = match left {
            Some(n) => middle(n),
            None if room || from < old.0 => old.0 - push,
            None => from,
        };
        let end = match right {
            Some(n) => middle(n),
            None if room || to > old.1 => old.1 + push,
            None => to,
        };
        with(b, start.min(old.0), end.max(old.1))
    };
    let mut all: Vec<Button> = row.iter().enumerate().map(long).collect();
    // Where each one is, and how far it reaches.
    let gone = before.iter().filter(|o| now.iter().all(|b| b.key != o.key));
    let places: Vec<(Span, Span)> = row.iter().zip(&all).map(|(at, b)| (at.0, span(&b.rect, upright))).chain(gone.clone().map(|o| (span(&o.rect, upright), span(&o.rect, upright)))).collect();
    all.extend(gone.map(|o| {
        let at = span(&o.rect, upright);
        let left = places.iter().filter(|p| p.1.0 < at.0 && near(p.1, at)).max_by_key(|p| p.1.0);
        let right = places.iter().filter(|p| p.1.1 > at.1 && near(at, p.1)).min_by_key(|p| p.1.1);
        with(o, left.map_or(at.0, |p| middle(p.0)), right.map_or(at.1, |p| middle(p.0)))
    }));
    all
}

/// Which shape becomes which. One without a partner comes from its own middle, or goes there.
pub fn pair(from: &[Shape], to: &[Shape], upright: bool) -> Vec<(Shape, Shape)> {
    let mut partner = vec![None; to.len()];
    if from.iter().chain(to).any(|s| s.key != 0) {
        for (p, t) in partner.iter_mut().zip(to) {
            *p = from.iter().position(|f| f.key == t.key);
        }
    } else if from.len() == to.len() {
        partner = (0..to.len()).map(Some).collect();
    } else {
        let overlap = |a: &Shape, b: &Shape| {
            let (a, b) = (span(&a.rect, upright), span(&b.rect, upright));
            a.1.min(b.1) - a.0.max(b.0)
        };
        let mut all: Vec<(i32, usize, usize)> = from.iter().enumerate().flat_map(|(i, f)| to.iter().enumerate().map(move |(j, t)| (overlap(f, t), i, j))).filter(|o| o.0 > 0).collect();
        all.sort_by_key(|o| -o.0);
        for (_, i, j) in all {
            if partner[j].is_none() && !partner.contains(&Some(i)) {
                partner[j] = Some(i);
            }
        }
    }
    let middle = |s: &Shape| {
        let Rect { x, y, w, h } = s.rect;
        let rect = if upright { Rect { x, y: y + h / 2, w, h: 0 } } else { Rect { x: x + w / 2, y, w: 0, h } };
        Shape { rect, ..*s }
    };
    let stay = to.iter().zip(&partner).map(|(t, p)| (p.map_or_else(|| middle(t), |i| from[i]), *t));
    let go = from.iter().enumerate().filter(|(i, _)| !partner.contains(&Some(*i))).map(|(_, f)| (*f, middle(f)));
    stay.chain(go).collect()
}

/// The shapes at `part`, from 0 to 1, of the way.
pub fn between(pairs: &[(Shape, Shape)], part: f64) -> Vec<Shape> {
    let mid = |a: i32, b: i32| (a as f64 + (b - a) as f64 * part).round() as i32;
    let shape = |(a, b): &(Shape, Shape)| {
        let (p, q) = (a.rect, b.rect);
        let rect = Rect { x: mid(p.x, q.x), y: mid(p.y, q.y), w: mid(p.w, q.w), h: mid(p.h, q.h) };
        Shape { rect, radius: mid(a.radius, b.radius), key: b.key }
    };
    pairs.iter().map(shape).filter(|s| s.rect.w > 0 && s.rect.h > 0).collect()
}

/// Liquid, in 96-DPI units: how far an end swings past its goal at most.
const SWING: i32 = 6;
/// A part that gets longer by this or more gets thinner by up to so much on both sides, for this long.
const LONGER: i32 = 16;
const THINNER: i32 = 2;
const THIN_MS: u64 = 200;
/// Free below the underline of a running program: a part that gets thinner must not cut it.
const BELOW_UNDERLINE: i32 = 5;

/// The shapes of Liquid, `passed` milliseconds after they have begun to move. An end that moves
/// outward is never behind `between`, so no button is cut that is not cut there.
pub fn flow(pairs: &[(Shape, Shape)], passed: u64, bar: (i32, i32), dpi: u32) -> Vec<Shape> {
    if passed >= FLOW_MS {
        return between(pairs, 1.0);
    }
    let upright = bar.1 > bar.0;
    let length = bar.0.max(bar.1);
    let (outward, inward) = (ease(passed, SHAPE_MS), ease(passed, INWARD_MS));
    let mid = |a: i32, b: i32, part: f64| (a as f64 + (b - a) as f64 * part).round() as i32;
    let past = |way: i32, room: i32| ((way as f64 * swing(passed)).round() as i32).min(scale(SWING, dpi)).min(room);
    let goals: Vec<Span> = pairs.iter().map(|(_, b)| span(&b.rect, upright)).filter(|g| g.0 < g.1).collect();
    let shape = |(a, b): &(Shape, Shape)| {
        let (from, to) = (span(&a.rect, upright), span(&b.rect, upright));
        // To the middle of the gap, or to the end of the taskbar.
        let before = goals.iter().filter(|g| g.0 < to.0).map(|g| (to.0 - g.1).max(0) / 2).min().unwrap_or(to.0);
        let after = goals.iter().filter(|g| g.1 > to.1).map(|g| (g.0 - to.1).max(0) / 2).min().unwrap_or(length - to.1);
        // Rounded as in `between`.
        let start = mid(from.0, to.0, outward);
        let end = start + mid(from.1 - from.0, to.1 - to.0, outward);
        let start = if to.0 <= from.0 { start - past(from.0 - to.0, before) } else { mid(from.0, to.0, inward) };
        let end = if to.1 >= from.1 { end + past(to.1 - from.1, after) } else { mid(from.1, to.1, inward) };

        let (old, new) = (span(&a.rect, !upright), span(&b.rect, !upright));
        let longer = (to.1 - to.0) - (from.1 - from.0) >= scale(LONGER, dpi);
        let thin = if longer && passed < THIN_MS {
            // Rounded down: a row that is only partly the underline's stays too.
            let most = (BELOW_UNDERLINE * dpi as i32 / 96 - new.0).clamp(0, scale(THINNER, dpi));
            (most as f64 * (std::f64::consts::PI * passed as f64 / THIN_MS as f64).sin()).round() as i32
        } else {
            0
        };
        // It may be thinner already, from a movement before.
        let (top, bottom) = (mid(old.0, new.0, outward).max(new.0 + thin), mid(old.1, new.1, outward).min(new.1 - thin));
        let rect = if upright { Rect { x: top, y: start, w: bottom - top, h: end - start } } else { Rect { x: start, y: top, w: end - start, h: bottom - top } };
        Shape { rect, radius: mid(a.radius, b.radius, outward), key: b.key }
    };
    pairs.iter().map(shape).filter(|s| s.rect.w > 0 && s.rect.h > 0).collect()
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
pub mod tests {
    use super::Layout::*;
    use super::*;

    const BAR: (i32, i32) = (1920, 48);

    fn r(x: i32, w: i32) -> Rect {
        Rect { x, y: 0, w, h: 48 }
    }

    fn std(layout: Layout) -> Adjust {
        TaskbarSettings { layout, ..Default::default() }.now()
    }

    fn buttons(all: &[Rect]) -> Vec<Button> {
        all.iter().map(|rect| Button { rect: *rect, key: 5 }).collect()
    }

    const ALL: Can = Can { blur: true, dark: true };

    /// As they can stand in the settings file, and how they are read.
    pub const THEMES: [(&str, Theme); 6] = [
        ("null", Theme::Plain),
        ("3", Theme::Plain),
        (r#"{"Dark":null}"#, Theme::Plain),
        (r#"["Dark"]"#, Theme::Plain),
        (r#""Glitter""#, Theme::Plain),
        (r#""Dark""#, Theme::Dark),
    ];

    #[test]
    fn frosted_keeps_the_adjustments_of_the_layouts() {
        let mut t = TaskbarSettings { on: true, theme: Theme::Frosted, ..Default::default() };
        t.dock = Adjust { opacity: 77, corners: 14, space: 3, full: true };
        assert_eq!(t.look_now(ALL), Adjust { opacity: 70, corners: 8, space: 3, full: true });
        t.set_opacity(55, ALL);
        t.set_corners(5, ALL);
        assert_eq!((t.frost, t.dock.opacity, t.dock.corners), (Frost { opacity: 55, corners: 4 }, 77, 14));
        t.theme = Theme::Outline;
        assert_eq!(t.look_now(ALL), t.dock);
    }

    #[test]
    fn frosted_is_plain_where_it_is_not_possible() {
        let mut t = TaskbarSettings { theme: Theme::Frosted, layout: Clear, ..Default::default() };
        assert_eq!((t.theme_now(ALL), t.look_now(ALL)), (Theme::Plain, t.clear));
        t.layout = Dock;
        let no_blur = Can { blur: false, ..ALL };
        assert_eq!((t.theme_now(ALL), t.theme_now(no_blur)), (Theme::Frosted, Theme::Plain));
        t.set_opacity(60, no_blur);
        assert_eq!((t.dock.opacity, t.frost.opacity), (60, 70));
    }

    #[test]
    fn settings_without_a_theme_are_plain_and_wrong_ones_are_brought_into_range() {
        let t: TaskbarSettings = serde_json::from_str(r#"{"on":true}"#).unwrap();
        assert_eq!((t.theme, t.frost, t.fade), (Theme::Plain, Frost { opacity: 70, corners: 8 }, false));
        let mut t: TaskbarSettings = serde_json::from_str(r#"{"frost":{"opacity":100.0,"corners":7}}"#).unwrap();
        t.clamp();
        assert_eq!(t.frost, Frost { opacity: 90, corners: 8 });
        assert_eq!((t.liquid, t.darkness), (Frost { opacity: 70, corners: 20 }, 30));
        for (n, right) in [(5, 20), (99, 60)] {
            let mut t: TaskbarSettings = serde_json::from_str(&format!(r#"{{"liquid":{{"opacity":100.0,"corners":99}},"darkness":{n}}}"#)).unwrap();
            t.clamp();
            assert_eq!((t.liquid, t.darkness), (Frost { opacity: 90, corners: 20 }, right));
        }
    }

    #[test]
    fn liquid_keeps_the_adjustments_of_the_layouts() {
        let mut t = TaskbarSettings { theme: Theme::Liquid, ..Default::default() };
        t.dock = Adjust { opacity: 77, corners: 14, space: 3, full: true };
        assert_eq!(t.look_now(ALL), Adjust { opacity: 70, corners: 20, space: 3, full: true });
        t.set_opacity(55, ALL);
        t.set_corners(5, ALL);
        assert_eq!((t.liquid, t.frost, t.dock.opacity), (Frost { opacity: 55, corners: 5 }, Frost::default(), 77));
        t.layout = Layout::Clear;
        assert_eq!((t.theme_now(ALL), t.look_now(ALL).opacity), (Theme::Liquid, 55));
    }

    #[test]
    fn liquid_without_blur_has_the_look_of_the_layout() {
        let can = Can { blur: false, ..ALL };
        let mut t = TaskbarSettings { theme: Theme::Liquid, ..Default::default() };
        assert_eq!((t.theme_now(can), t.look_now(can)), (Theme::Liquid, t.dock));
        t.set_corners(4, can);
        assert_eq!((t.dock.corners, t.liquid.corners), (4, 20));
    }

    #[test]
    fn nothing_is_blurred_in_clear() {
        let blurs = |layout, blur| TaskbarSettings { theme: Theme::Liquid, layout, ..Default::default() }.blurs(Can { blur, ..ALL });
        assert_eq!([Dock, Classic, Clear].map(|l| blurs(l, true)), [true, true, false]);
        assert_eq!([Dock, Classic, Clear].map(|l| blurs(l, false)), [false; 3]);
    }

    #[test]
    fn dark_is_solid_and_needs_dark_mode() {
        let mut t = TaskbarSettings { theme: Theme::Dark, ..Default::default() };
        t.dock.opacity = 60;
        assert_eq!((t.theme_now(ALL), t.look_now(ALL).opacity, t.darkness), (Theme::Dark, 100, 30));
        let light = Can { dark: false, ..ALL };
        assert_eq!((t.theme_now(light), t.look_now(light)), (Theme::Plain, t.dock));
        // It has no opacity to change, also while it does not show.
        for can in [ALL, light] {
            t.set_opacity(90, can);
            assert_eq!(t.dock.opacity, 60);
        }
    }

    #[test]
    fn an_unknown_theme_is_plain() {
        for (json, theme) in THEMES {
            let t: TaskbarSettings = serde_json::from_str(&format!(r#"{{"on":true,"theme":{json},"darkness":99.0}}"#)).unwrap();
            assert_eq!((t.on, t.theme, t.darkness), (true, theme, 99), "{json}");
        }
    }

    #[test]
    fn windows_rounds_a_blurred_window_only_in_three_ways() {
        assert_eq!([-3, 1, 2, 5, 6, 20].map(frost_corners), [0, 0, 4, 4, 8, 8]);
    }

    /// Without the keys.
    fn shapes(layout: Layout, a: Adjust, bar: (i32, i32), apps: &[Rect], tray: &[Rect], dpi: u32) -> Vec<Shape> {
        match cut(layout, &a, bar, &buttons(apps), &buttons(tray), dpi) {
            Cut::Shapes(s) => s.into_iter().map(|s| Shape { key: 0, ..s }).collect(),
            other => panic!("{other:?}"),
        }
    }

    fn shape(x: i32, y: i32, w: i32, h: i32, radius: i32) -> Shape {
        Shape { rect: Rect { x, y, w, h }, radius, key: 0 }
    }

    fn s(x: i32, w: i32, key: u64) -> Shape {
        Shape { key, ..shape(x, 2, w, 44, 14) }
    }

    #[test]
    fn bars_of_a_dock_move_to_their_new_place() {
        let (old, new) = ([s(668, 101, 0), s(1603, 315, 0)], [s(646, 145, 0), s(1603, 315, 0)]);
        let p = pair(&old, &new, false);
        assert_eq!(between(&p, 0.0), old);
        assert_eq!(between(&p, 0.5), [s(657, 123, 0), s(1603, 315, 0)]);
        assert_eq!(between(&p, 1.0), new);
    }

    #[test]
    fn bars_that_join_follow_the_one_they_overlap_most() {
        let p = pair(&[s(4, 160, 0), s(668, 101, 0), s(1603, 315, 0)], &[s(646, 145, 0), s(1603, 315, 0)], false);
        assert_eq!(between(&p, 0.0).len(), 3);
        // The first one goes, into its own middle.
        assert_eq!(between(&p, 0.5), [s(657, 123, 0), s(1603, 315, 0), s(44, 80, 0)]);
        assert_eq!(between(&p, 1.0), [s(646, 145, 0), s(1603, 315, 0)]);
    }

    #[test]
    fn tiles_belong_to_their_button() {
        // The first button goes, the second takes half of its place, a third one comes.
        let new = [s(699, 40, 8), s(742, 40, 9)];
        let p = pair(&[s(676, 41, 7), s(721, 40, 8)], &new, false);
        assert_eq!(between(&p, 1.0), new);
        let half = between(&p, 0.5);
        assert!(half.contains(&s(710, 40, 8)) && half.contains(&s(752, 20, 9)), "{half:?}");
        // As many as before, but not the same ones.
        let p = pair(&[s(100, 40, 1), s(200, 40, 2)], &[s(100, 40, 2), s(200, 40, 3)], false);
        assert!(between(&p, 0.5).contains(&s(150, 40, 2)));
    }

    #[test]
    fn at_the_side_a_new_shape_grows_along_the_taskbar() {
        let p = pair(&[], &[shape(2, 300, 44, 40, 14)], true);
        assert_eq!(between(&p, 0.0), []);
        assert_eq!(between(&p, 0.5), [shape(2, 310, 44, 20, 14)]);
    }

    #[test]
    fn equal_ids_are_told_apart() {
        let ids = ["Appid: a", "Appid: a", "Appid: b", ""].map(String::from);
        let k = keys(&ids);
        let mut all = k.clone();
        all.sort();
        all.dedup();
        assert!(all.len() == 4 && !all.contains(&0), "{k:?}");
        assert_eq!(keys(&ids[..3]), k[..3]);
    }

    #[test]
    fn a_moving_button_reaches_from_where_it_was() {
        let b = |x, key| Button { rect: r(x, 44), key };
        let long = |x, w, key| Button { rect: r(x, w), key };
        let one = reach(&[b(100, 1), b(144, 2)], &[b(78, 1), b(266, 3)], BAR, 96);
        // 3 is new. 2 is gone, but its place stays, joined to its neighbour.
        assert_eq!(one, [long(78, 66, 1), b(266, 3), long(100, 88, 2)]);
        // Windows takes it back at first, and then it slides.
        assert_eq!(reach(&one, &[b(99, 1), b(266, 3)], BAR, 96), one);
        // Neighbours are joined on the way. Whoever stands alone is not.
        let row = reach(&[b(100, 1), b(144, 2), b(300, 3)], &[b(101, 1), b(144, 2), b(300, 3)], BAR, 96);
        assert_eq!(row, [long(100, 66, 1), long(123, 65, 2), b(300, 3)]);
        let up = |y, h| Button { rect: Rect { x: 0, y, w: 48, h }, key: 1 };
        assert_eq!(reach(&[up(100, 44)], &[up(122, 44)], (48, 1080), 96), [up(100, 88)]);
        // Not past the ends of the taskbar.
        assert_eq!(reach(&[b(20, 1)], &[b(2, 1)], BAR, 96), [long(0, 64, 1)]);
        assert_eq!(reach(&[b(1860, 1)], &[b(1876, 1)], BAR, 96), [long(1860, 60, 1)]);
        assert_eq!(reach(&[up(20, 44)], &[up(2, 44)], (48, 1080), 96), [up(0, 64)]);
    }

    #[test]
    fn no_icon_is_cut_before_the_other_taskbars_tell() {
        use crate::motion::{SHAPE_MS, ease};
        for (dpi, size, bar) in [(96, 44, BAR), (120, 55, (1920, 60))] {
            let row = |by: i32| -> Vec<Button> { (0..9).map(|i| Button { rect: Rect { x: 600 + size * i + by, y: 0, w: size, h: bar.1 }, key: i as u64 + 1 }).collect() };
            for (layout, way) in [(Dock, -1), (Dock, 1), (Clear, -1), (Clear, 1)] {
                let shapes = |b: &[Button]| match cut(layout, &std(layout), bar, b, &[], dpi) {
                    Cut::Shapes(s) => s,
                    other => panic!("{other:?}"),
                };
                let pairs = pair(&shapes(&row(0)), &shapes(&loose(&row(0), bar, dpi)), false);
                for (ms, by) in SLIDE {
                    let shown = between(&pairs, ease(ms, SHAPE_MS));
                    let icon = size * 24 / 44;
                    for b in row(by * way * size / 44) {
                        let from = b.rect.x + (size - icon) / 2;
                        let covered = (from..from + icon).all(|x| shown.iter().any(|s| s.rect.contains(x, 24)));
                        assert!(covered, "{layout:?}, {way}, after {ms} ms at {dpi}");
                    }
                }
            }
        }
        // Never past the ends of the taskbar.
        assert_eq!(loose(&[Button { rect: r(0, 1920), key: 1 }], BAR, 96), [Button { rect: r(0, 1920), key: 1 }]);
    }

    #[test]
    fn at_the_side_the_first_icon_is_not_cut_either() {
        use crate::motion::{SHAPE_MS, ease};
        // There they slide by a whole button. The first answer comes late, on the way.
        let bar = (48, 1080);
        let row = |by: i32| -> Vec<Button> { (0..9).map(|i| Button { rect: Rect { x: 0, y: 200 + 44 * i + by, w: 48, h: 44 }, key: i as u64 + 1 }).collect() };
        for (layout, way) in [(Dock, -1), (Dock, 1), (Clear, -1), (Clear, 1)] {
            let shapes = |b: &[Button]| match cut(layout, &std(layout), bar, b, &[], 96) {
                Cut::Shapes(s) => s,
                other => panic!("{other:?}"),
            };
            for told in [reach(&row(0), &row(4 * way), bar, 96), loose(&row(0), bar, 96)] {
                let pairs = pair(&shapes(&row(0)), &shapes(&told), true);
                for (ms, by) in SLIDE {
                    let shown = between(&pairs, ease(ms, SHAPE_MS));
                    for b in row(2 * by * way) {
                        let covered = (b.rect.y + 10..b.rect.y + 34).all(|y| shown.iter().any(|s| s.rect.contains(24, y)));
                        assert!(covered, "{layout:?}, {way}, after {ms} ms");
                    }
                }
            }
        }
    }

    #[test]
    fn no_icon_is_cut_when_one_of_equal_ids_goes() {
        use crate::motion::{SHAPE_MS, ease};
        let b = |i: i32, key| Button { rect: r(100 + 44 * i, 44), key };
        let before: Vec<Button> = (0..4).map(|i| b(i, i as u64 + 1)).collect();
        // The second goes, and the ones after it take each other's keys.
        let now: Vec<Button> = before[..3].to_vec();
        for layout in [Dock, Clear] {
            let shapes = |b: &[Button]| match cut(layout, &std(layout), BAR, b, &[], 96) {
                Cut::Shapes(s) => s,
                other => panic!("{other:?}"),
            };
            let pairs = pair(&shapes(&before), &shapes(&reach(&before, &now, BAR, 96)), false);
            for ms in (0..=500).step_by(10) {
                let shown = between(&pairs, ease(ms, SHAPE_MS));
                let by = 44 * ms.min(250) as i32 / 250;
                for x in [100, 188 - by, 232 - by] {
                    let covered = (x + 10..x + 34).all(|x| shown.iter().any(|s| s.rect.contains(x, 24)));
                    assert!(covered, "{layout:?}, button at {x} after {ms} ms");
                }
            }
        }
    }

    /// Milliseconds after the notice, and how far the buttons were on the screen, as measured.
    const SLIDE: [(u64, i32); 11] = [(0, 0), (24, 1), (42, 2), (57, 4), (75, 8), (90, 13), (108, 16), (124, 17), (142, 19), (175, 20), (240, 22)];

    #[test]
    fn no_icon_is_cut_while_the_buttons_slide() {
        use crate::motion::{SHAPE_MS, ease};
        let row = |by: i32| -> Vec<Button> { (0..9).map(|i| Button { rect: r(696 + 44 * i + by, 44), key: i as u64 + 1 }).collect() };
        for (layout, way) in [(Dock, -1), (Dock, 1), (Clear, -1), (Clear, 1)] {
            let shapes = |b: &[Button]| match cut(layout, &std(layout), BAR, b, &[], 96) {
                Cut::Shapes(s) => s,
                other => panic!("{other:?}"),
            };
            // Windows tells the end at once, or its first answer comes late, on the way: then the
            // buttons further inside have not moved yet.
            let mut first = row(0);
            first[if way < 0 { 0 } else { 8 }].rect.x += 2 * way;
            let answers = [(0, row(22 * way)), (24, first.clone()), (60, first), (108, row(16 * way)), (240, row(22 * way))];
            for ((late, answer), (ms, by)) in answers.iter().flat_map(|a| SLIDE.map(|s| (a, s))).filter(|(a, s)| s.0 >= a.0) {
                let pairs = pair(&shapes(&row(0)), &shapes(&reach(&row(0), answer, BAR, 96)), false);
                let shown = between(&pairs, ease(ms - late + HEAD_START.min(*late), SHAPE_MS));
                for b in row(by * way) {
                    // The icon is 24 wide, in the middle.
                    let covered = (b.rect.x + 10..b.rect.x + 34).all(|x| shown.iter().any(|s| s.rect.contains(x, 24)));
                    assert!(covered, "{layout:?}, {way}, after {ms} ms, told after {late}");
                }
            }
        }
    }

    const fn tile(x: i32, w: i32) -> Shape {
        Shape { rect: Rect { x, y: 2, w, h: 44 }, radius: 20, key: 0 }
    }

    #[test]
    fn an_end_that_moves_outward_is_never_behind_today() {
        let pairs = [(tile(800, 300), tile(778, 344))];
        for t in 0..=450 {
            let (new, old) = (flow(&pairs, t, BAR, 96)[0].rect, between(&pairs, ease(t, SHAPE_MS))[0].rect);
            assert!(new.x <= old.x && new.x + new.w >= old.x + old.w, "{t}");
            assert!(new.x >= 778 - 6 && new.y <= 4 && new.h >= 40, "{t}");
        }
        assert!((150..400).any(|t| flow(&pairs, t, BAR, 96)[0].rect.x < 778));
        assert_eq!(flow(&pairs, 400, BAR, 96), [tile(778, 344)]);
    }

    #[test]
    fn what_gets_shorter_never_goes_inside_its_goal() {
        let pairs = [(tile(778, 344), tile(800, 300))];
        for t in 0..=450 {
            let r = flow(&pairs, t, BAR, 96)[0].rect;
            assert!(r.x <= 800 && r.x + r.w >= 1100 && r.h == 44, "{t} {r:?}");
        }
        assert_eq!(flow(&pairs, 320, BAR, 96), [tile(800, 300)]);
        // One that goes shrinks to its middle, and then there is nothing.
        let pairs = pair(&[tile(100, 44)], &[], false);
        assert_eq!(flow(&pairs, 0, BAR, 96), [tile(100, 44)]);
        assert_eq!(flow(&pairs, 320, BAR, 96), []);
    }

    #[test]
    fn a_swing_stays_away_from_its_neighbour_and_the_ends() {
        let pairs = [(tile(62, 40), tile(2, 160)), (tile(900, 40), tile(840, 160)), (tile(1064, 40), tile(1004, 160)), (tile(1800, 40), tile(1740, 179))];
        let all: Vec<Vec<Span>> = (0..=450).map(|t| flow(&pairs, t, BAR, 96).iter().map(|s| span(&s.rect, false)).collect()).collect();
        assert_eq!(all.iter().map(|s| s[0].0).min(), Some(0));
        assert_eq!(all.iter().map(|s| s[1].1).max(), Some(1002));
        assert_eq!(all.iter().map(|s| s[2].0).min(), Some(1002));
        assert_eq!(all.iter().map(|s| s[3].1).max(), Some(1920));
        // Where there is room, 6 at most.
        assert_eq!(all.iter().map(|s| s[1].0).min(), Some(834));
    }

    #[test]
    fn a_new_goal_goes_on_from_where_it_is() {
        let goals = [(tile(778, 344), 120), (tile(756, 388), 120), (tile(734, 432), 218), (tile(745, 410), 400)];
        let mut at = tile(800, 300);
        for (goal, until) in goals {
            let pairs = [(at, goal)];
            assert_eq!(flow(&pairs, 0, BAR, 96), [at]);
            let mut outside = false;
            for t in (0..=until).step_by(10).chain([until]) {
                let next = flow(&pairs, t, BAR, 96)[0];
                let (r, g) = (next.rect, goal.rect);
                assert!((r.x - at.rect.x).abs() <= 30, "{goal:?} {t}");
                let covers = r.x <= g.x && r.x + r.w >= g.x + g.w;
                assert!(covers || !outside, "{goal:?} {t}");
                assert!(r.y <= 4 && r.y + r.h >= 44, "{goal:?} {t}");
                outside = covers;
                at = next;
            }
        }
        assert_eq!(at, tile(745, 410));
    }

    #[test]
    fn a_part_gets_thinner_but_never_cuts_an_underline() {
        // Its last row is 42 of 48. A tile of Clear has less room below than a dock.
        for (y, thinnest) in [(2, 4), (4, 5)] {
            let part = |x, w| shape(x, y, w, 48 - 2 * y, 8);
            let top = |to, t| flow(&[(part(800, 44), to)], t, BAR, 96)[0].rect.y;
            assert_eq!((0..=200).map(|t| top(part(790, 64), t)).max(), Some(thinnest));
            assert!((200..=400).all(|t| top(part(790, 64), t) == y));
            assert!((0..=400).all(|t| top(part(793, 58), t) == y), "15 longer is too little");
            for t in 0..=400 {
                let r = flow(&[(part(800, 44), part(790, 64))], t, BAR, 96)[0].rect;
                assert!(r.y + r.h > 42, "{y} {t}");
            }
        }
        for dpi in [96, 120, 144, 168, 240] {
            let s = |n| scale(n, dpi);
            for y in [2, 4].map(s) {
                let part = |x, w| shape(s(x), y, s(w), s(48) - 2 * y, s(8));
                for t in 0..=400 {
                    let r = flow(&[(part(800, 44), part(790, 64))], t, (s(1920), s(48)), dpi)[0].rect;
                    // Also a row that is only partly its.
                    assert!((r.y + r.h) * 96 >= 43 * dpi as i32, "{dpi} {y} {t} {r:?}");
                }
            }
        }
    }

    #[test]
    fn at_the_side_it_flows_along_the_height() {
        let turned = |s: Shape| Shape { rect: Rect { x: s.rect.y, y: s.rect.x, w: s.rect.h, h: s.rect.w }, ..s };
        let (from, to) = (tile(800, 100), tile(778, 144));
        for t in (0..=400).step_by(10) {
            assert_eq!(flow(&[(turned(from), turned(to))], t, (48, 1920), 96), [turned(flow(&[(from, to)], t, BAR, 96)[0])], "{t}");
        }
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
        assert_eq!(cut(Dock, &std(Dock), BAR, &buttons(&[]), &buttons(&[r(1609, 32)]), 96), Cut::Unknown);
        assert_eq!(cut(Clear, &std(Clear), BAR, &buttons(&[r(5000, 44)]), &buttons(&[]), 96), Cut::Unknown);
        assert_eq!(cut(Classic, &std(Classic), BAR, &buttons(&[]), &buttons(&[]), 96), Cut::Whole);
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
