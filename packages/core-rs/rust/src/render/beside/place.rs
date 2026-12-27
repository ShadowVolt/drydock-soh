// SPDX-License-Identifier: MIT
//! A place of the ship on a reference picture: the lines through it that run across the picture, along the ship's axes.

use crate::fit::lay::{Lay, LaidPicture};
use crate::format::errors::SohError;
use crate::geometry::picture::read_picture;
use crate::geometry::png_encode::encode_png;
use crate::render::raster::{draw_text, fill_rect};
use crate::texture::font::{text_width, TEXT_HEIGHT};
use crate::vec3::{dot, sub, Vec2, Vec3};
use std::sync::Arc;

pub struct MarkedPicture {
    /// The picture, at most `max_side` pixels, with the lines.
    pub png: Arc<[u8]>,
    /// Where the place is, in the reference's own pixels.
    pub px: Vec2,
    /// False when it lies outside the picture: the line that still crosses it is drawn, and px says how far off it is.
    pub on_picture: bool,
}

const RED: [f64; 3] = [220.0, 0.0, 0.0];
const LIGHT: [f64; 3] = [255.0; 3];
/// The pixels left clear on each side of the place itself.
const GAP: f64 = 6.0;

/// What a line says: the ship's coordinate it holds, where the picture's side runs along an axis, else the feet from the picture's middle.
fn line_name(side: &Vec3, way: &str, origin: &Vec3, at: &Vec3) -> String {
    let along: Vec<usize> = (0..3).filter(|i| side[*i].abs() > 1e-9).collect();
    let (name, feet) = match along[..] {
        [i] => (["x", "y", "z"][i], at[i]),
        _ => (way, dot(&sub(at, origin), side)),
    };
    format!("{name} {:.1}", (feet * 10.0).round() / 10.0 + 0.0)
}

/// Marks `at` on a reference: a line up and a line across through it, red with a light edge, so that they show on any ground, a small gap left at the place itself, and at the picture's edge
/// what each line is ("y 112.0").
pub fn mark_place(picture: &LaidPicture, at: &Vec3, max_side: u32) -> Result<MarkedPicture, SohError> {
    if !at.iter().all(|x| x.is_finite()) {
        return Err(SohError::new("a place is [x, y, z] in feet"));
    }
    let lay = Lay::of(picture)?;
    let px = lay.to_picture(at);
    let shown = read_picture(&picture.png, None, Some(f64::from(max_side)))?;
    let (w, h) = (shown.width, shown.height);
    let mut rgb: Vec<u8> = shown.pixels.as_chunks::<4>().0.iter().flat_map(|c| [c[0], c[1], c[2]]).collect();
    let (wide, high) = (f64::from(w), f64::from(h));
    let (x, y) = (px[0] * wide / lay.px[0], px[1] * high / lay.px[1]);
    // The column and row of each line, none for a line that passes the picture by.
    let column = (0.0..=lay.px[0]).contains(&px[0]).then(|| x.floor().min(wide - 1.0));
    let row = (0.0..=lay.px[1]).contains(&px[1]).then(|| y.floor().min(high - 1.0));
    for (half, color) in [(1.0, &LIGHT), (0.0, &RED)] {
        let thick = 2.0 * half + 1.0;
        if let Some(c) = column {
            for (from, to) in [(0.0, high.min(y - GAP)), ((y + GAP).max(0.0), high)] {
                if to > from {
                    fill_rect(&mut rgb, w, h, c - half, from, thick, to - from, color);
                }
            }
        }
        if let Some(r) = row {
            for (from, to) in [(0.0, wide.min(x - GAP)), ((x + GAP).max(0.0), wide)] {
                if to > from {
                    fill_rect(&mut rgb, w, h, from, r - half, to - from, thick, color);
                }
            }
        }
    }
    let scale = if wide.max(high) >= 600.0 { 2.0 } else { 1.0 };
    let (edge, text_high) = (4.0 * scale, TEXT_HEIGHT * scale);
    let mut say = |x: f64, y: f64, s: &str| draw_text(&mut rgb, w, h, x, y, s, scale, &RED, Some(&LIGHT));
    if let Some(c) = column {
        // At the top, right of its line, or left of it where there is no room.
        let s = line_name(&lay.u, "right", &lay.origin, at);
        let long = text_width(&s, scale);
        say(if c + edge + long <= wide { c + edge } else { (c - edge - long).max(0.0) }, edge, &s);
    }
    if let Some(r) = row {
        // At the left, over its line, or under it at the top of the picture.
        let s = line_name(&lay.v, "up", &lay.origin, at);
        say(edge, if r - edge - text_high >= 0.0 { r - edge - text_high } else { r + edge }, &s);
    }
    Ok(MarkedPicture { png: encode_png(w, h, &rgb)?.into(), px, on_picture: lay.holds(&px) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::picture::read;

    /// A white side view seen from starboard: 200 x 100 pixels, half a foot each.
    fn side() -> LaidPicture {
        let png = encode_png(200, 100, &vec![255u8; 200 * 100 * 3]).unwrap();
        LaidPicture { png: png.into(), origin: [0.0, 10.0, 5.0], u: [0.0, 1.0, 0.0], v: [0.0, 0.0, 1.0], width_ft: 100.0, name: "ref-1".to_owned() }
    }

    fn red(m: &MarkedPicture, x: usize, y: usize) -> bool {
        let p = read(&m.png).unwrap();
        p.pixels[(y * p.width as usize + x) * 4..][..3] == [220, 0, 0]
    }

    #[test]
    fn a_place_in_the_middle_has_two_lines_and_a_gap() {
        let m = mark_place(&side(), &[3.0, 10.0, 5.0], 1024).unwrap();
        assert_eq!((m.px, m.on_picture), ([100.0, 50.0], true));
        assert!(red(&m, 100, 80) && red(&m, 160, 50) && !red(&m, 100, 50));
    }

    #[test]
    fn a_place_outside_draws_the_line_that_crosses() {
        let m = mark_place(&side(), &[0.0, 500.0, 5.0], 1024).unwrap();
        assert!(!m.on_picture && m.px[0] > 200.0);
        assert!(red(&m, 150, 50) && !red(&m, 150, 80));
    }

    #[test]
    fn a_line_is_named_by_its_axis_or_its_feet() {
        assert_eq!(line_name(&[0.0, -1.0, 0.0], "right", &[0.0; 3], &[1.0, 112.0, 3.0]), "y 112.0");
        assert_eq!(line_name(&[0.6, 0.8, 0.0], "right", &[0.0; 3], &[3.0, 4.0, 0.0]), "right 5.0");
    }
}
