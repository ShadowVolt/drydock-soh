// SPDX-License-Identifier: MIT
//! The ruler of a render (RenderOptions::ruler), drawn on the finished picture. The scale bar is labels.rs' and stands in every view without perspective already.
//!
//! In a view along an axis the marks are the ship's own places ("y -120"), along the bottom and the left edge. In any other view without perspective they count feet from the picture's
//! middle. With perspective there is no one scale: nothing is drawn, and the description says so.

use crate::render::cameras::Camera;
use crate::render::labels::{format_number, MIN_LABEL_SIZE};
use crate::render::raster::{draw_text, fill_rect};
use crate::texture::font::{text_width, TEXT_HEIGHT};
use crate::vec3::Vec3;

pub struct RulerInput<'a> {
    /// The picture's side in pixels.
    pub size: u32,
    /// Its camera, whose own picture is `ss` times as large.
    pub cam: &'a Camera,
    pub ss: f64,
    /// What a camera of the caller's own looks at.
    pub target: Option<Vec3>,
}

const INK: Vec3 = [20.0, 24.0, 32.0];
const PANEL: Vec3 = [255.0; 3];
const NO_SCALE: &str = "No ruler: a view with perspective has no one scale. Take a view without, or give camera an orthoHeight.";

/// Draws the ruler on 8-bit RGB pixels, and gives what the picture's description says of it: "Ruler: y along the bottom, z up the left side, a mark every 20 ft." None when it drew nothing.
pub fn draw_ruler(rgb: &mut [u8], o: &RulerInput<'_>) -> Option<String> {
    // What the camera looks at has no say: with perspective there are no marks, and without it the picture's middle is it.
    let _ = o.target;
    let (size, cam) = (f64::from(o.size), o.cam);
    if !cam.ortho {
        return Some(NO_SCALE.to_owned());
    }
    if size < MIN_LABEL_SIZE || rgb.len() < 3 * (o.size as usize).pow(2) {
        return None;
    }
    let (across, up) = (along(&cam.right), along(&cam.up));
    let ((across, up), own) = match (across, up) {
        (Some(a), Some(u)) => ((a, u), true),
        _ => (((0, 1.0), (1, 1.0)), false),
    };
    // Feet a pixel of the finished picture, and the feet the whole picture shows.
    let ft = o.ss / cam.scale;
    let step = mark_step(size * ft)?;
    // The value at the left edge and at the top, and which way each grows to the right and upwards.
    let (left, top, sx, sy) = if own {
        let ((k, sx), (m, sy)) = (across, up);
        (cam.origin[k] - sx * cam.cx / cam.scale, cam.origin[m] + sy * cam.cy / cam.scale, sx, sy)
    } else {
        (-size * ft / 2.0, size * ft / 2.0, 1.0, 1.0)
    };
    let k = if size >= 600.0 { 2.0 } else { 1.0 };
    let text = |axis: usize, v: f64| if own { format!("{} {}", ["x", "y", "z"][axis], format_number(v)) } else { format_number(v) };
    // The bottom row stands above the scale bar's block; the left column keeps under the caption.
    let row = size - 26.0 * k;
    let column = 44.0 * k;
    let mut free = column;
    for (v, px) in marks(left, sx * ft, step, size) {
        fill_rect(rgb, o.size, o.size, px - k / 2.0, row - 4.0 * k, k, 4.0 * k, &INK);
        let label = text(across.0, v);
        let w = text_width(&label, k);
        let x = px - w / 2.0;
        if x >= free && x + w <= size - 2.0 * k {
            draw_text(rgb, o.size, o.size, x.round(), row - 4.0 * k - (TEXT_HEIGHT + 2.0) * k, &label, k, &INK, Some(&PANEL));
            free = x + w + 6.0 * k;
        }
    }
    for (v, py) in marks(top, -sy * ft, step, size) {
        if py < 34.0 * k || py > row - 18.0 * k {
            continue;
        }
        fill_rect(rgb, o.size, o.size, 0.0, py - k / 2.0, 4.0 * k, k, &INK);
        draw_text(rgb, o.size, o.size, 6.0 * k, (py - TEXT_HEIGHT * k / 2.0).round(), &text(up.0, v), k, &INK, Some(&PANEL));
    }
    let each = format_number(step);
    Some(if own {
        let axis = |k: usize| ["x", "y", "z"][k];
        format!("Ruler: {} along the bottom, {} up the left side, a mark every {each} ft.", axis(across.0), axis(up.0))
    } else {
        format!("Ruler: feet from the picture's middle along the bottom and up the left side, a mark every {each} ft.")
    })
}

/// The ship's axis that a direction of the picture runs along, and which way; None when it runs along none.
fn along(d: &Vec3) -> Option<(usize, f64)> {
    (0..3).find(|k| d[*k].abs() > 0.9999).map(|k| (k, d[k].signum()))
}

/// The feet between marks: the smallest of 1, 2 and 5 times a power of ten that makes at most 10 of them on `span` feet.
fn mark_step(span: f64) -> Option<f64> {
    let mut p = 0.001;
    while p < 1e9 {
        if let Some(m) = [1.0, 2.0, 5.0].into_iter().find(|m| m * p * 10.0 >= span) {
            return Some(m * p);
        }
        p *= 10.0;
    }
    None
}

/// The marks on an edge `size` pixels long whose first pixel shows `first` and each next one `per_px` more: each value and its pixel.
fn marks(first: f64, per_px: f64, step: f64, size: f64) -> Vec<(f64, f64)> {
    let last = first + per_px * size;
    let (lo, hi) = if first < last { (first, last) } else { (last, first) };
    let from = (lo / step).ceil();
    if !(from.is_finite() && per_px != 0.0) {
        return vec![];
    }
    // At most 10 steps fit, so 12 is past the last.
    (0..12).map(|i| (from + f64::from(i)) * step).filter(|v| *v <= hi).map(|v| (v + 0.0, (v - first) / per_px)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::cameras::{custom_camera, CustomView};

    fn camera(eye: Vec3, target: Vec3, ortho_height: Option<f64>, size: f64) -> Camera {
        custom_camera(&CustomView { eye, target, up: None, fov_deg: None, ortho_height }, size).unwrap()
    }

    fn ruled(cam: &Camera, size: u32) -> Option<String> {
        let mut rgb = vec![200u8; 3 * (size as usize).pow(2)];
        draw_ruler(&mut rgb, &RulerInput { size, cam, ss: 2.0, target: None })
    }

    #[test]
    fn marks_stand_at_round_places() {
        // 125 ft from y -12.5 on the left to 112.5 on the right: y 50 is in the middle.
        assert_eq!(mark_step(125.0), Some(20.0));
        let found = marks(-12.5, 125.0 / 512.0, 25.0, 512.0);
        assert_eq!(found.iter().map(|m| m.0).collect::<Vec<_>>(), [0.0, 25.0, 50.0, 75.0, 100.0]);
        assert!((found[2].1 - 256.0).abs() < 1e-9);
        // The other way round, as in a view from the front: the larger numbers stand on the left.
        let back = marks(112.5, -125.0 / 512.0, 25.0, 512.0);
        assert!((back[0].0 - 0.0).abs() < 1e-9 && back[0].1 > back[4].1);
        for span in [3.0, 40.0, 125.0, 777.0, 5000.0] {
            let n = span / mark_step(span).unwrap();
            assert!((4.0..=10.0).contains(&n), "{span}: {n}");
        }
    }

    #[test]
    fn a_view_along_an_axis_says_the_ships_own() {
        let left = camera([-200.0, 50.0, 0.0], [0.0, 50.0, 0.0], Some(125.0), 1024.0);
        assert_eq!(ruled(&left, 512).unwrap(), "Ruler: y along the bottom, z up the left side, a mark every 20 ft.");
        assert_eq!(along(&camera([0.0, 200.0, 0.0], [0.0; 3], Some(125.0), 1024.0).right), Some((0, -1.0)));
        let slant = camera([-200.0, 200.0, 100.0], [0.0; 3], Some(125.0), 1024.0);
        assert!(ruled(&slant, 512).unwrap().contains("from the picture's middle"));
    }

    #[test]
    fn perspective_and_small_pictures() {
        assert_eq!(ruled(&camera([0.0, 1.0, 0.0], [0.0; 3], None, 1024.0), 512).unwrap(), NO_SCALE);
        assert!(ruled(&camera([-200.0, 0.0, 0.0], [0.0; 3], Some(50.0), 128.0), 64).is_some());
        assert!(ruled(&camera([-200.0, 0.0, 0.0], [0.0; 3], Some(50.0), 64.0), 32).is_none());
    }
}
