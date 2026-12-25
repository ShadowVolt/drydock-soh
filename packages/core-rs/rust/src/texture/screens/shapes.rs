// SPDX-License-Identifier: MIT
//! Path builders for screen styles, in pixels (x right, y down): rounded and chamfered rectangles and elbows.

use crate::js::jsnum::{js_max as max, js_min as min};
use crate::planned::Makers;
use crate::texture::font::OutlineCmd::{self, C, L, M};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// A quarter circle as one cubic.
const K: f64 = 0.5523;

fn or1(x: f64) -> f64 {
    if x == 0.0 || x.is_nan() { 1.0 } else { x }
}

/// A rectangle with each corner rounded by its radius [top-left, top-right, bottom-right, bottom-left], in pixels; radii too big for a side they share are made smaller together.
pub fn round_rect(x: f64, y: f64, w: f64, h: f64, r: &[f64; 4]) -> Vec<OutlineCmd> {
    let q = r.map(|v| max(0.0, v));
    let f = min(min(min(min(1.0, w / or1(q[0] + q[1])), h / or1(q[1] + q[2])), w / or1(q[2] + q[3])), h / or1(q[3] + q[0]));
    let [a, b, c, d] = if f < 1.0 { q.map(|v| v * f) } else { q };
    vec![
        M { x: x + a, y },
        L { x: x + w - b, y },
        C { c1x: x + w - b + b * K, c1y: y, c2x: x + w, c2y: y + b - b * K, x: x + w, y: y + b },
        L { x: x + w, y: y + h - c },
        C { c1x: x + w, c1y: y + h - c + c * K, c2x: x + w - c + c * K, c2y: y + h, x: x + w - c, y: y + h },
        L { x: x + d, y: y + h },
        C { c1x: x + d - d * K, c1y: y + h, c2x: x, c2y: y + h - d + d * K, x, y: y + h - d },
        L { x, y: y + a },
        C { c1x: x, c1y: y + a - a * K, c2x: x + a - a * K, c2y: y, x: x + a, y },
    ]
}

/// A rectangle with each corner cut off at 45° by its size [top-left, top-right, bottom-right, bottom-left].
pub fn chamfer_rect(x: f64, y: f64, w: f64, h: f64, c: &[f64; 4]) -> Vec<OutlineCmd> {
    let [a, b, d, e] = c.map(|v| max(0.0, min(min(v, w / 2.0), h / 2.0)));
    vec![
        M { x: x + a, y },
        L { x: x + w - b, y },
        L { x: x + w, y: y + b },
        L { x: x + w, y: y + h - d },
        L { x: x + w - d, y: y + h },
        L { x: x + e, y: y + h },
        L { x, y: y + h - e },
        L { x, y: y + a },
    ]
}

/// An elbow in the box (x, y, w, h): a vertical arm `side_w` wide down one side turning into a horizontal arm `bar_h`
/// tall along the top, the outer corner rounded by `outer_r` and the inner by `inner_r`. `flip_y` puts the horizontal
/// arm at the bottom; `flip_x` puts the vertical arm on the right (both false when left out).
#[allow(clippy::too_many_arguments)]
pub fn elbow(x: f64, y: f64, w: f64, h: f64, side_w: f64, bar_h: f64, outer_r: f64, inner_r: f64, flip_y: Option<bool>, flip_x: Option<bool>) -> Vec<OutlineCmd> {
    let (flip_y, flip_x) = (flip_y == Some(true), flip_x == Some(true));
    let outer_r = max(0.0, min(min(outer_r, w), h));
    let inner_r = max(0.0, min(min(inner_r, w - side_w), h - bar_h));
    let xx = |v: f64| if flip_x { x + w - v } else { x + v };
    let yy = |v: f64| if flip_y { y + h - v } else { y + v };
    vec![
        M { x: xx(0.0), y: yy(h) },
        L { x: xx(0.0), y: yy(outer_r) },
        C { c1x: xx(0.0), c1y: yy(outer_r - outer_r * K), c2x: xx(outer_r - outer_r * K), c2y: yy(0.0), x: xx(outer_r), y: yy(0.0) },
        L { x: xx(w), y: yy(0.0) },
        L { x: xx(w), y: yy(bar_h) },
        L { x: xx(side_w + inner_r), y: yy(bar_h) },
        C { c1x: xx(side_w + inner_r - inner_r * K), c1y: yy(bar_h), c2x: xx(side_w), c2y: yy(bar_h + inner_r - inner_r * K), x: xx(side_w), y: yy(bar_h + inner_r) },
        L { x: xx(side_w), y: yy(h) },
    ]
}
