//! How a fence looks, and the arithmetic for see-through backgrounds and round corners.

use crate::layout::scale;
use serde::{Deserialize, Serialize};

/// Red, green, blue.
pub type Rgb = [u8; 3];

pub const OPACITY: (u32, u32) = (20, 100);
pub const RADIUS: (u32, u32) = (0, 24);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Style {
    pub back: Rgb,
    pub title: Rgb,
    pub text: Rgb,
    /// Of the background, in percent. Icons and text are always solid.
    #[serde(deserialize_with = "crate::model::whole")]
    pub opacity: u32,
    /// In 96-DPI units.
    #[serde(deserialize_with = "crate::model::whole")]
    pub radius: u32,
    /// Of the title.
    pub align: Align,
}

impl Default for Style {
    fn default() -> Self {
        Style { back: [0x20; 3], title: [0x2D; 3], text: [0xF0; 3], opacity: 90, radius: 8, align: Align::Left }
    }
}

fn mix(a: Rgb, b: Rgb, percent: i32) -> Rgb {
    std::array::from_fn(|i| (a[i] as i32 + (b[i] as i32 - a[i] as i32) * percent / 100) as u8)
}

impl Style {
    pub fn clamp(&mut self) {
        self.opacity = self.opacity.clamp(OPACITY.0, OPACITY.1);
        self.radius = self.radius.clamp(RADIUS.0, RADIUS.1);
    }

    /// Behind the item under the mouse.
    pub fn hover(&self) -> Rgb {
        mix(self.back, self.text, 14)
    }

    /// For things that matter less, such as missing items.
    pub fn faint(&self) -> Rgb {
        mix(self.back, self.text, 54)
    }

    /// In pixels, and never more than fits.
    pub fn corner(&self, w: i32, h: i32, dpi: u32) -> i32 {
        scale(self.radius as i32, dpi).min(w / 2).min(h / 2)
    }
}

/// From where to where a title goes, in a bar of width `w` with `left` and `right` in use.
pub fn title_span(w: i32, left: i32, right: i32, text: i32, align: Align) -> (i32, i32) {
    let (from, to) = (left, (w - right).max(left));
    let side = left.max(right);
    if align == Align::Center && text <= w - 2 * side { (side, w - side) } else { (from, to) }
}

/// How well two colours can be told apart, from 1 (not at all) to 21, as WCAG defines it.
pub fn contrast(a: Rgb, b: Rgb) -> f32 {
    let part = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    let light = |c: Rgb| 0.2126 * part(c[0]) + 0.7152 * part(c[1]) + 0.0722 * part(c[2]) + 0.05;
    let (a, b) = (light(a), light(b));
    a.max(b) / a.min(b)
}

/// `c`, or the nearest lighter or darker one that shows on `back`.
pub fn stand_out(c: Rgb, back: Rgb) -> Rgb {
    let away = ink_on(back);
    (0..=100).map(|p| mix(c, away, p)).find(|m| contrast(*m, back) >= 3.0).unwrap_or(away)
}

/// Black or white, whichever is easier to read on `c`.
pub fn ink_on(c: Rgb) -> Rgb {
    if contrast(c, [0; 3]) > contrast(c, [255; 3]) { [0; 3] } else { [255; 3] }
}

/// How much of a pixel, of 255, is inside a w * h rectangle with corners of radius `r`.
pub fn coverage(x: i32, y: i32, w: i32, h: i32, r: i32) -> u32 {
    // Distance into the corner square, from the centre of its circle to the pixel's centre.
    let into = |v: i32, len: i32| (r - v).max(v - (len - r) + 1) as f32 - 0.5;
    let (dx, dy) = (into(x, w), into(y, h));
    if dx <= 0.0 || dy <= 0.0 {
        return 255;
    }
    ((r as f32 + 0.5 - dx.hypot(dy)).clamp(0.0, 1.0) * 255.0).round() as u32
}

/// Rounds the corners of `rows`, the last rows of a picture `w` wide or, with `top`, its first ones.
/// Four bytes for each pixel, with the opacity already worked into the colours.
pub fn round_edge(rows: &mut [u8], w: i32, radius: i32, top: bool) {
    for (i, pixel) in rows.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i as i32 % w, i as i32 / w);
        let inside = coverage(x, if top { y } else { radius + y }, w, 2 * radius, radius);
        if inside < 255 {
            pixel.iter_mut().for_each(|c| *c = (*c as u32 * inside / 255) as u8);
        }
    }
}

/// Windows smooths text with a different opacity for each colour. This gives such a pixel one
/// opacity, so that it can go on any background. Others come back as they are.
pub fn even_out(black: [u8; 4], white: [u8; 4], ink: Rgb) -> ([u8; 4], [u8; 4]) {
    let through: [i32; 3] = std::array::from_fn(|i| (white[i] as i32 - black[i] as i32).max(0));
    let (least, most) = (*through.iter().min().unwrap(), *through.iter().max().unwrap());
    // Rounding makes a difference of one or two in icons.
    if most - least <= 2 {
        return (black, white);
    }
    let even = through.iter().sum::<i32>() / 3;
    let (mut b, mut w) = (black, white);
    for i in 0..3 {
        let covered = 255 - through[i];
        let full = if covered > 0 { (black[i] as i32 * 255 / covered).min(255) } else { ink[2 - i] as i32 };
        let c = full * (255 - even) / 255;
        b[i] = c as u8;
        w[i] = (c + even).min(255) as u8;
    }
    (b, w)
}

/// One finished pixel, blue first and premultiplied. `black` and `white` are the same contents
/// drawn on those colours: where they differ, the background shows through.
pub fn blend(back: Rgb, opacity: u32, black: [u8; 4], white: [u8; 4], coverage: u32) -> [u8; 4] {
    let through = (white[1] as u32).saturating_sub(black[1] as u32);
    let behind = through * opacity / 100;
    let alpha = 255 - through + behind;
    let part = |c: u32| ((c.min(alpha) * coverage + 127) / 255) as u8;
    let color = |i: usize| part(black[i] as u32 + (back[2 - i] as u32 * behind + 127) / 255);
    [color(0), color(1), color(2), part(alpha)]
}

/// As the colour picker's helper writes it: `RRGGBB`.
pub fn to_hex(c: Rgb) -> String {
    format!("{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

pub fn from_hex(s: &str) -> Option<Rgb> {
    let n = u32::from_str_radix(s, 16).ok().filter(|_| s.len() == 6)?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moving_edge_is_rounded_like_a_real_one() {
        let (w, r) = (40, 8);
        let new = || vec![200u8; (w * r * 4) as usize];
        let (mut end, mut top) = (new(), new());
        round_edge(&mut end, w, r, false);
        round_edge(&mut top, w, r, true);
        for y in 0..r {
            for x in 0..w {
                let want = 200 * coverage(x, 100 - r + y, w, 100, r) / 255;
                assert!((end[((y * w + x) * 4) as usize] as u32).abs_diff(want) <= 1, "{x}, {y}");
            }
        }
        let row = |v: &[u8], y: i32| v[(y * w * 4) as usize..((y + 1) * w * 4) as usize].to_vec();
        assert!((0..r).all(|y| row(&top, y) == row(&end, r - 1 - y)));
    }

    #[test]
    fn a_title_goes_where_it_is_asked_and_never_over_the_buttons() {
        let span = |text, align| title_span(200, 10, 28, text, align);
        assert_eq!(span(50, Align::Left), (10, 172));
        assert_eq!(span(50, Align::Right), (10, 172));
        // Centred in the whole bar.
        assert_eq!(span(50, Align::Center), (28, 172));
        // Too long for that: all the room there is.
        assert_eq!(span(150, Align::Center), (10, 172));
        assert_eq!(title_span(20, 10, 28, 5, Align::Left), (10, 10));
    }

    #[test]
    fn alignment_is_saved_and_old_looks_are_left_aligned() {
        let old: Style = serde_json::from_str(r#"{"radius":3}"#).unwrap();
        assert_eq!(old.align, Align::Left);
        let s = Style { align: Align::Right, ..old };
        assert_eq!(serde_json::from_str::<Style>(&serde_json::to_string(&s).unwrap()).unwrap(), s);
    }

    #[test]
    fn contrast_as_defined() {
        assert!((contrast([0; 3], [255; 3]) - 21.0).abs() < 0.01);
        assert!((contrast([255; 3], [255; 3]) - 1.0).abs() < 0.01);
        assert!((contrast([0x77; 3], [255; 3]) - 4.48).abs() < 0.02);
    }

    #[test]
    fn a_dark_accent_still_shows_on_a_dark_window() {
        for (c, back) in [([0x39, 0x22, 0x59], [0x2B; 3]), ([255, 240, 200], [0xFB; 3]), ([0; 3], [0; 3])] {
            let shown = stand_out(c, back);
            assert!(contrast(shown, back) >= 3.0, "{shown:?}");
            assert!(contrast(shown, back) < 3.6, "no further than needed: {shown:?}");
            assert!(contrast(ink_on(shown), shown) >= 4.5);
        }
        assert_eq!(stand_out([0, 0x78, 0xD4], [0xFB; 3]), [0, 0x78, 0xD4]);
    }

    #[test]
    fn corners_are_round_and_the_rest_is_whole() {
        let at = |x, y| coverage(x, y, 100, 60, 10);
        assert_eq!((at(0, 0), at(99, 0), at(0, 59), at(99, 59)), (0, 0, 0, 0));
        assert_eq!((at(50, 0), at(0, 30), at(10, 0), at(5, 5)), (255, 255, 255, 255));
        // Smooth: somewhere along the curve a pixel is only partly inside.
        assert!((0..10).any(|x| (1..255).contains(&at(x, 0))));
        for (x, y) in (0..10).flat_map(|x| (0..10).map(move |y| (x, y))) {
            assert_eq!([at(99 - x, y), at(x, 59 - y), at(99 - x, 59 - y)], [at(x, y); 3]);
        }
    }

    #[test]
    fn square_corners_are_whole() {
        assert!((0..20).all(|x| (0..20).all(|y| coverage(x, y, 20, 20, 0) == 255)));
    }

    #[test]
    fn an_empty_place_shows_the_background_at_its_opacity() {
        let empty = |opacity| blend([200, 100, 50], opacity, [0; 4], [255; 4], 255);
        assert_eq!(empty(100), [50, 100, 200, 255]);
        assert_eq!(empty(20), [10, 20, 40, 51]);
    }

    #[test]
    fn smoothed_text_gets_one_opacity() {
        // Orange-ish text covering blue 0, green 50 % and red 100 % of the pixel.
        let (ink, black) = ([200, 100, 50], [0, 50, 200, 0]);
        let white = [255, 50 + 127, 200, 0];
        let (b, w) = even_out(black, white, ink);
        let covered: Vec<i32> = (0..3).map(|i| 255 - (w[i] as i32 - b[i] as i32)).collect();
        assert!(covered.iter().all(|c| (127..=128).contains(c)), "{covered:?}");
        for (got, want) in b.iter().zip([25, 50, 100]) {
            assert!((*got as i32 - want).abs() <= 1, "{b:?}");
        }
    }

    #[test]
    fn pixels_with_one_opacity_stay_as_they_are() {
        for (b, w) in [([0; 4], [255, 255, 255, 0]), ([9, 8, 7, 0], [9, 8, 7, 0]), ([10, 60, 20, 0], [110, 160, 120, 0])] {
            assert_eq!(even_out(b, w, [1, 2, 3]), (b, w));
        }
    }

    #[test]
    fn contents_stay_solid_on_a_faint_background() {
        assert_eq!(blend([0; 3], 20, [30, 20, 10, 0], [30, 20, 10, 0], 255), [30, 20, 10, 255]);
    }

    #[test]
    fn a_soft_edge_is_part_contents_part_background() {
        // Half-covering white text on a black, solid background.
        assert_eq!(blend([0; 3], 100, [128, 128, 128, 0], [255, 255, 255, 0], 255), [128, 128, 128, 255]);
    }

    #[test]
    fn outside_the_corner_nothing_is_left() {
        assert_eq!(blend([255; 3], 100, [9; 4], [200; 4], 0), [0; 4]);
    }

    #[test]
    fn colours_never_exceed_the_alpha() {
        for v in (0..=255u8).step_by(5) {
            for o in [20, 55, 100] {
                let p = blend([255; 3], o, [v; 4], [255; 4], 77);
                assert!(p[..3].iter().all(|c| *c <= p[3]), "{v} {o} {p:?}");
            }
        }
    }

    #[test]
    fn limits_and_derived_colours() {
        let mut s = Style { opacity: 0, radius: 99, ..Default::default() };
        s.clamp();
        assert_eq!((s.opacity, s.radius), (20, 24));
        assert_eq!(s.corner(300, 28, 96), 14);
        assert_eq!(s.corner(300, 200, 144), 36);
        assert_eq!(Style::default().hover(), [0x3D; 3]);
        assert_eq!(Style { back: [255; 3], text: [0; 3], ..s }.hover(), [220; 3]);
    }

    #[test]
    fn hex_round_trips_and_rejects_rubbish() {
        assert_eq!(from_hex(&to_hex([1, 171, 255])), Some([1, 171, 255]));
        assert_eq!((from_hex("12345"), from_hex("GG0000"), from_hex("")), (None, None, None));
    }
}
