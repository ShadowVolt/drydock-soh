// SPDX-License-Identifier: MIT
//! The rasterizer (render/raster.ts): a z-buffer frame, triangles clipped and scanned, lines, outlines and text.


use crate::js::jsmath::hypot2;
use crate::js::jsnum::{js_max, js_min, js_round};
use crate::planned::Makers;
use crate::render::cameras::Camera;
use crate::texture::font::{drawn_text, glyphs, text_width, ADVANCE, TEXT_HEIGHT};
use crate::vec3::{each, Vec3};
use std::collections::HashSet;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// A camera-space half-space: the points p with n·p >= d are kept.
#[derive(Clone)]
pub struct ClipPlane {
    pub n: Vec3,
    pub d: f64,
}

/// A picture being drawn: depth, the id of what is in front, and the color, a pixel each.
#[derive(Clone)]
pub struct Frame {
    pub w: u32,
    pub h: u32,
    pub depth: Vec<f32>,
    pub id: Vec<i32>,
    pub rgb: Vec<f32>,
}

impl Frame {
    pub fn new(w: u32, h: u32) -> Frame {
    let n = w as usize * h as usize;
        Frame { w, h, depth: vec![f32::NEG_INFINITY; n], id: vec![-1; n], rgb: vec![0.0; 3 * n] }
    }

    /// Blends a color over a pixel's.
    fn blend(&mut self, i: usize, c: &Vec3, alpha: f64) {
        for (p, c) in self.rgb[3 * i..3 * i + 3].iter_mut().zip(c) {
            let was = f64::from(*p);
            *p = (was + (c - was) * alpha) as f32;
        }
    }
}

/// A triangle on the screen: x, y and depth key for each corner.
#[derive(Clone)]
pub struct ScreenTri {
    pub x: Vec3,
    pub y: Vec3,
    pub k: Vec3,
    /// Each corner's barycentric coordinates (b0, b1; b2 = 1 - b0 - b1) in the camera-space triangle it was clipped from, so attributes can be interpolated per pixel.
    pub b: Option<[f64; 6]>,
    /// Interpolate `b` perspective-correctly (by the depth key, 1/t); otherwise linearly on the screen (orthographic).
    pub persp: bool,
}

#[derive(Clone)]
pub struct OutlineOptions {
    /// Per triangle id, its unit camera-space normal (three a triangle).
    pub normals: Vec<f32>,
    /// Depth steps bigger than this (in depth-key units) are silhouettes: orthographic, absolute; perspective, relative.
    pub depth_tol: f64,
    pub ortho: bool,
    /// Creases sharper than this angle (cos) are drawn.
    pub crease_cos: f64,
}

/// A camera-space triangle clipped to planes (the near plane, a cutaway's section), as screen triangles: none, or a fan of the clipped polygon.
pub fn clip_project(cam: &Camera, a: &Vec3, b: &Vec3, c: &Vec3, planes: &[ClipPlane]) -> Vec<ScreenTri> {
    // Each corner carries its barycentric coordinates (b0, b1) through the clipping, interpolated with its position.
    let mut poly: Vec<[f64; 5]> = vec![[a[0], a[1], a[2], 1.0, 0.0], [b[0], b[1], b[2], 0.0, 1.0], [c[0], c[1], c[2], 0.0, 0.0]];
    for ClipPlane { n, d } in planes {
        let v = |p: &[f64; 5]| n[0] * p[0] + n[1] * p[1] + n[2] * p[2] - d;
        if poly.iter().all(|p| v(p) >= 0.0) {
            continue;
        }
        let mut out = Vec::with_capacity(poly.len() + 1);
        for (i, p) in poly.iter().enumerate() {
            let q = &poly[(i + 1) % poly.len()];
            let (vp, vq) = (v(p), v(q));
            if vp >= 0.0 {
                out.push(*p);
            }
            if (vp >= 0.0) != (vq >= 0.0) {
                let s = vp / (vp - vq);
                out.push([0, 1, 2, 3, 4].map(|k| p[k] + s * (q[k] - p[k])));
            }
        }
        if out.len() < 3 {
            return vec![];
        }
        poly = out;
    }
    let s: Vec<Vec3> = poly.iter().map(|p| to_screen(cam, p)).collect();
    let tri = |i: usize| {
        let ([p0, p1, p2], [s0, s1, s2]) = ([&poly[0], &poly[i], &poly[i + 1]], [&s[0], &s[i], &s[i + 1]]);
        ScreenTri { x: [s0[0], s1[0], s2[0]], y: [s0[1], s1[1], s2[1]], k: [s0[2], s1[2], s2[2]], b: Some([p0[3], p0[4], p1[3], p1[4], p2[3], p2[4]]), persp: !cam.ortho }
    };
    (1..s.len() - 1).map(tri).collect()
}

/// Visits the pixels whose centers a screen triangle covers (either winding), with each pixel's index and depth key, and,
/// when the triangle has `b`, the pixel's barycentric coordinates b0 and b1 in the original triangle (perspective-correct
/// when `persp`: weighted by 1/t, which the depth key is). Shared edges are owned by one side (a top-left style rule), so
/// adjacent triangles neither gap nor double up.
pub fn scan_tri(w: u32, h: u32, t: &ScreenTri, visit: impl FnMut(usize, f64, f64, f64)) {
    // Top-left rule: a pixel exactly on an edge belongs to it only when the edge is a left or top edge.
    scan(w, h, t, |a, b| if a > 0.0 || (a == 0.0 && b < 0.0) { 0.0 } else { -1e-9 }, visit);
}

/// scan_tri with each edge `over` pixels further out: two triangles side by side both have the pixels between them, and rounding leaves no crack.
pub fn scan_tri_over(w: u32, h: u32, t: &ScreenTri, over: f64, visit: impl FnMut(usize, f64, f64, f64)) {
    scan(w, h, t, |a, b| over * hypot2(a, b), visit);
}

fn scan(w: u32, h: u32, t: &ScreenTri, own: impl Fn(f64, f64) -> f64, mut visit: impl FnMut(usize, f64, f64, f64)) {
    let ([x0, x1, x2], [y0, y1, y2]) = (t.x, t.y);
    let mut area = (x1 - x0) * (y2 - y0) - (x2 - x0) * (y1 - y0);
    if area.is_nan() || area.abs() <= 1e-12 {
        return;
    }
    let min_x = js_max(0.0, js_min(js_min(x0, x1), x2).floor());
    let max_x = js_min(f64::from(w) - 1.0, js_max(js_max(x0, x1), x2).ceil());
    let min_y = js_max(0.0, js_min(js_min(y0, y1), y2).floor());
    let max_y = js_min(f64::from(h) - 1.0, js_max(js_max(y0, y1), y2).ceil());
    if min_x > max_x || min_y > max_y {
        return;
    }
    let sgn = if area > 0.0 { 1.0 } else { -1.0 };
    area *= sgn;
    // Edge functions, positive inside, for edges (1,2), (2,0), (0,1).
    let (a0, b0, c0) = ((y1 - y2) * sgn, (x2 - x1) * sgn, (x1 * y2 - x2 * y1) * sgn);
    let (a1, b1, c1) = ((y2 - y0) * sgn, (x0 - x2) * sgn, (x2 * y0 - x0 * y2) * sgn);
    let (a2, b2, c2) = ((y0 - y1) * sgn, (x1 - x0) * sgn, (x0 * y1 - x1 * y0) * sgn);
    let (o0, o1, o2) = (own(a0, b0), own(a1, b1), own(a2, b2));
    let [k0, k1, k2] = t.k;
    let inv = 1.0 / area;
    // Per corner: its weight's multiplier (1/t for perspective, 1 otherwise).
    let [m0, m1, m2] = if t.persp { t.k } else { [1.0; 3] };
    for y in min_y as usize..=max_y as usize {
        let py = y as f64 + 0.5;
        let mut e0 = a0 * (min_x + 0.5) + b0 * py + c0;
        let mut e1 = a1 * (min_x + 0.5) + b1 * py + c1;
        let mut e2 = a2 * (min_x + 0.5) + b2 * py + c2;
        let row = y * w as usize;
        for x in min_x as usize..=max_x as usize {
            if e0 + o0 >= 0.0 && e1 + o1 >= 0.0 && e2 + o2 >= 0.0 {
                let k = (e0 * k0 + e1 * k1 + e2 * k2) * inv;
                if let Some(b) = &t.b {
                    let (w0, w1, w2) = (e0 * m0, e1 * m1, e2 * m2);
                    let sw = 1.0 / (w0 + w1 + w2);
                    visit(row + x, k, (w0 * b[0] + w1 * b[2] + w2 * b[4]) * sw, (w0 * b[1] + w1 * b[3] + w2 * b[5]) * sw);
                } else {
                    visit(row + x, k, 0.0, 0.0);
                }
            }
            e0 += a0;
            e1 += a1;
            e2 += a2;
        }
    }
}

/// Draws an opaque triangle into the z-buffer: the nearest triangle's id wins each pixel.
pub fn draw_opaque(f: &mut Frame, t: &ScreenTri, id: i32) {
    let (depth, ids) = (&mut f.depth, &mut f.id);
    scan_tri(f.w, f.h, t, |i, k, _, _| {
        if k > f64::from(depth[i]) {
            depth[i] = k as f32;
            ids[i] = id;
        }
    });
}

/// Blends color c with `alpha` over the pixels of a triangle, in front of the opaque surface only when `depthTest`.
pub fn draw_blended(f: &mut Frame, t: &ScreenTri, c: &Vec3, alpha: f64, depth_test: bool, mut top: Option<(&mut [i32], i32)>) {
    let slack = depth_slack(t);
    scan_tri(f.w, f.h, t, |i, k, _, _| {
        if depth_test && k < f64::from(f.depth[i]) - slack {
            return;
        }
        if let Some((top, id)) = &mut top {
            top[i] = *id;
        }
        f.blend(i, c, alpha);
    });
}

/// A little depth tolerance, so a blended surface lying on an opaque one still shows.
pub fn depth_slack(t: &ScreenTri) -> f64 {
    1e-4 * t.k.iter().fold(1e-3, |n, k| js_max(n, k.abs()))
}

/// The pixels of a line `width` pixels wide between two screen points with depth keys, each with the line's key there; one may come more than once.
pub fn line_pixels(w: u32, h: u32, from: &Vec3, to: &Vec3, width: f64, mut visit: impl FnMut(usize, f64)) {
    let n = js_max(1.0, (hypot2(to[0] - from[0], to[1] - from[1]) * 2.0).ceil());
    if n > 1e6 {
        return;
    }
    let r = width / 2.0;
    for s in 0..=n as u32 {
        let u = f64::from(s) / n;
        let [x, y, k] = each([0, 1, 2], |a| from[a] + (to[a] - from[a]) * u);
        for py in pixels(y - r + 0.5, (y + r - 0.5).floor(), h) {
            for px in pixels(x - r + 0.5, (x + r - 0.5).floor(), w) {
                visit(py * w as usize + px, k);
            }
        }
    }
}

/// The part of a segment where `of`, which is even along it, is 0 or more.
pub fn clip_segment_to([a, b]: [Vec3; 2], of: impl Fn(&Vec3) -> f64) -> Option<[Vec3; 2]> {
    let (da, db) = (of(&a), of(&b));
    if da < 0.0 && db < 0.0 {
        return None;
    }
    let at = da / (da - db);
    let cut = || each([0, 1, 2], |k| a[k] + at * (b[k] - a[k]));
    Some([if da < 0.0 { cut() } else { a }, if db < 0.0 { cut() } else { b }])
}

/// Draws a line of `width` pixels between two screen points with depth keys: at full `alpha` where it is in front of the opaque surface, at `hiddenAlpha` where it is behind it.
pub fn draw_line(f: &mut Frame, x0: f64, y0: f64, k0: f64, x1: f64, y1: f64, k1: f64, c: &Vec3, width: f64, alpha: f64, hidden_alpha: f64) {
    let mut touched: HashSet<usize> = HashSet::new();
    line_pixels(f.w, f.h, &[x0, y0, k0], &[x1, y1, k1], width, |i, k| {
        if touched.insert(i) {
            let shown = k >= f64::from(f.depth[i]) - 1e-4 * js_max(k.abs(), 1e-3);
            f.blend(i, c, if shown { alpha } else { hidden_alpha });
        }
    });
}

/// A filled disc with a darker rim, drawn over everything (problem markers).
pub fn draw_disc(f: &mut Frame, x: f64, y: f64, r: f64, fill: &Vec3, rim: &Vec3) {
    for py in pixels(y - r - 1.0, (y + r + 1.0).ceil(), f.h) {
        for px in pixels(x - r - 1.0, (x + r + 1.0).ceil(), f.w) {
            let d = hypot2(px as f64 + 0.5 - x, py as f64 + 0.5 - y);
            if d > r {
                continue;
            }
            let j = 3 * (py * f.w as usize + px);
            f.rgb[j..j + 3].copy_from_slice(&(if d > r * 0.62 { rim } else { fill }).map(|c| c as f32));
        }
    }
}

/// The outline pass on the opaque image: silhouette lines where the surface meets the background or steps in depth (a
/// second difference of the depth key, which is zero across any flat face at any slope), and lighter crease lines where
/// neighboring faces meet at a sharp angle. Each line is two pixels wide, one either side of the boundary. Returns 2 for
/// silhouette pixels, 1 for crease pixels, 0 elsewhere.
pub fn outlines(f: &Frame, o: &OutlineOptions) -> Vec<u8> {
    let (w, h) = (f.w as usize, f.h as usize);
    let (id, depth) = (&f.id, &f.depth);
    let mut mark = vec![0u8; w * h];
    let seen = |i: Option<usize>| i.filter(|&i| id[i] >= 0).map(|i| f64::from(depth[i]));
    let normal = |t: i32| each([0, 1, 2], |k| f64::from(o.normals[3 * t as usize + k]));
    // i and j are neighbors; `before` lies before i, `beyond` beyond j, on the same line.
    let mut step = |i: usize, j: usize, beyond: Option<usize>, before: Option<usize>| {
        let (a, b) = (id[i], id[j]);
        if a < 0 && b < 0 {
            return;
        }
        if a < 0 || b < 0 {
            (mark[i], mark[j]) = (2, 2);
            return;
        }
        let (di, dj) = (f64::from(depth[i]), f64::from(depth[j]));
        let tol = if o.ortho { o.depth_tol } else { o.depth_tol * js_max(di.abs(), dj.abs()) };
        // The second difference about i and about j; across a step both are large.
        let li = seen(before).map_or(0.0, |d| d + dj - 2.0 * di);
        let lj = seen(beyond).map_or(0.0, |d| di + d - 2.0 * dj);
        if (li.abs() > tol && lj.abs() > tol) || (di - dj).abs() > tol * 8.0 {
            (mark[i], mark[j]) = (2, 2);
            return;
        }
        if a != b {
            let (p, q) = (normal(a), normal(b));
            if p[0] * q[0] + p[1] * q[1] + p[2] * q[2] < o.crease_cos {
                for m in [i, j] {
                    mark[m] = mark[m].max(1);
                }
            }
        }
    };
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if x + 1 < w {
                step(i, i + 1, (x + 2 < w).then_some(i + 2), (x > 0).then(|| i - 1));
            }
            if y + 1 < h {
                step(i, i + w, (y + 2 < h).then_some(i + 2 * w), (y > 0).then(|| i - w));
            }
        }
    }
    mark
}

/// The image box-filtered down by `ss` in each direction, as 8-bit RGB.
pub fn downsample(f: &Frame, ss: u32) -> Vec<u8> {
    let (n, fw) = (ss as usize, f.w as usize);
    let (w, h) = (fw / n, f.h as usize / n);
    let inv = 255.0 / f64::from(ss * ss);
    let mut out = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0.0; 3];
            for sy in 0..n {
                let at = 3 * ((y * n + sy) * fw + x * n);
                for px in f.rgb[at..at + 3 * n].as_chunks::<3>().0 {
                    (0..3).for_each(|k| sum[k] += f64::from(px[k]));
                }
            }
            out.extend_from_slice(&each(sum, |v| js_max(0.0, js_min(255.0, js_round(v * inv))) as u8));
        }
    }
    out
}

/// Draws `s` (upper-cased; unknown characters as '?') onto an 8-bit RGB image at (x, y), its top-left, on a light panel so it reads over any background. (`ink` is [20, 24, 32] when left out, `panel` is [255, 255, 255] when left out.)
pub fn draw_text(img: &mut [u8], w: u32, h: u32, x: f64, y: f64, s: &str, scale: f64, ink: &Vec3, panel: Option<&Vec3>) {
    let text = drawn_text(s);
    let (tw, th) = (text_width(s, scale), TEXT_HEIGHT * scale);
    let mut put = |x: f64, y: f64, rw: f64, rh: f64, c: &Vec3, a: f64| {
        for py in pixels(y, y + rh - 1.0, h) {
            for px in pixels(x, x + rw - 1.0, w) {
                let j = 3 * (py * w as usize + px);
                for (p, c) in img[j..j + 3].iter_mut().zip(c) {
                    *p = js_round(f64::from(*p) + (c - f64::from(*p)) * a) as u8;
                }
            }
        }
    };
    if let Some(panel) = panel {
        let pad = 2.0 * scale;
        put(x - pad, y - pad, tw + 2.0 * pad, th + 2.0 * pad, panel, 0.78);
    }
    let glyphs = glyphs();
    for (n, ch) in text.chars().enumerate() {
        let Some(g) = glyphs.get(&ch.to_string()).or_else(|| glyphs.get(&"?".to_owned())) else { continue };
        for (r, row) in g.iter().enumerate() {
            for c in (0..5).filter(|c| *row as u32 >> (4 - c) & 1 == 1) {
                put(x + (n as f64 * ADVANCE + f64::from(c)) * scale, y + r as f64 * scale, scale, scale, ink, 1.0);
            }
        }
    }
}

/// Fills a rectangle of an 8-bit RGB image.
pub fn fill_rect(img: &mut [u8], w: u32, h: u32, x: f64, y: f64, rw: f64, rh: f64, c: &Vec3) {
    for py in pixels(y, y + rh - 1.0, h) {
        for px in pixels(x, x + rw - 1.0, w) {
            let j = 3 * (py * w as usize + px);
            img[j..j + 3].copy_from_slice(&c.map(|v| v as u8));
        }
    }
}

/// The pixels from the one `from` lies in to `to`, those inside an image `size` wide.
fn pixels(from: f64, to: f64, size: u32) -> std::ops::Range<usize> {
    let from = js_max(0.0, from.floor());
    let end = js_min(f64::from(size), to + 1.0);
    if end > from { from as usize..end as usize } else { 0..0 }
}

fn key_of(cam: &Camera, t: f64) -> f64 {
    if cam.ortho { -t } else { 1.0 / t }
}

/// Camera-space corners [x, y, t] to the screen.
pub(crate) fn to_screen(cam: &Camera, p: &[f64]) -> Vec3 {
    let k = key_of(cam, p[2]);
    if cam.ortho {
        return [cam.cx + p[0] * cam.scale, cam.cy - p[1] * cam.scale, k];
    }
    [cam.cx + (p[0] * cam.scale) / p[2], cam.cy - (p[1] * cam.scale) / p[2], k]
}
