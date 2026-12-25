// SPDX-License-Identifier: MIT
//! Keeping the look the user made when UVs move: a texture's texels re-laid from its old UVs to its new ones (texture
//! baking from one UV set to another, as Blender's bake from a UV map). The result is the texture's new source art: it
//! goes back on its slot or sheet rect (slots.rs redraw_texture) and is kept as an unsaved image (companion
//! surface.unsaved) until a host writes it on save. Nothing is lit or shaded: texels are copied (no baked shading).

// `!(x > 0)` refuses a NaN too, as the original does.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::checks::memory::png_q_image_depth;
use crate::companion::placed_props::to_base64;
use crate::companion::surface::surface_of;
use crate::companion::surface_paint::{files_named, is_device_name};
use crate::companion::{Companion, Depth, SurfaceEntry, SurfaceTexture, Text, TextureSource};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::header::Slot;
use crate::js::jsnum::{is_js_whitespace, js_max, js_min, js_round, to_fixed, to_js_string};
use crate::js::jsstr::to_lower_case;
use crate::mesh::Mesh;
use crate::planned::Makers;
use crate::texture::atlas::{sample_base, ATLAS_PADDING_PX};
use crate::texture::image::{area_resize, png_size, Image, PngOptions};
use crate::texture::paint::relay::{keep_stack_look, KeepStackLookO, KeepStackLookOImg, KeepStackLookOKeepOn};
use crate::texture::preview::{gradient_mask, ordered_offset, stored_image};
use crate::texture::slots::{redraw_texture, RedrawTextureO};
use crate::texture::source_crop::{repacked, whole_part, with_part};
use crate::texture::surface_state::{has_image, lost_note, picture_of, PictureFrom, SurfaceSources};
use crate::vec3::{cross, length_hypot, sub, Vec2, Vec3};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// One island's faces and their corner UVs before and after (tris order, 3 a triangle), in the texture's own 0-1 (v up).
#[derive(Clone)]
pub struct FaceUvs {
    pub faces: Arc<Mesh>,
    pub before: Vec<[Vec2; 3]>,
    pub after: Vec<[Vec2; 3]>,
}

#[derive(Default)]
pub struct TransferLookO<'a> {
    pub into: Option<Image>,
    pub keep: Option<&'a [u8]>,
    pub wrap: bool,
}

#[derive(Clone)]
pub struct TransferLookResult {
    pub image: Image,
    pub lost_pct: f64,
    pub written: Vec<u8>,
    pub box_: TransferLookResultBoxArea,
}

#[derive(Clone)]
pub struct TransferLookResultBoxArea {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

/// An island's own old texels: a mask over the box [x0, x0 + w) x [y0, y0 + h) of the image, one byte a texel.
#[derive(Clone)]
pub struct OwnTexels {
    pub x0: i64,
    pub y0: i64,
    pub w: i64,
    pub h: i64,
    pub mask: Vec<u8>,
}

named! {
    pub enum RelaidKind {
        Relaid = "relaid",
        Atlas = "atlas",
    }
}

#[derive(Clone, Default)]
pub struct KeepLookO {
    pub size_px: Option<Vec2>,
    /// The triangles, as stored, of the texture's faces that didn't move.
    pub keep: Option<Vec<[Vec2; 3]>>,
}

#[derive(Clone)]
pub struct KeepLookResult {
    pub design: Arc<Design>,
    pub entry: Arc<SurfaceEntry>,
    pub notes: Vec<String>,
    pub lost_pct: f64,
}

/// An island's px per foot may fall by this share before its area counts as lost detail.
const LOST_SHARE: f64 = 0.1;
/// How many rings of its own edge texels an island grows by.
const RINGS: i64 = ATLAS_PADDING_PX as i64;

/// The most texels a triangle laid past the edge of a picture may cover, its box taken: 256 copies of the largest picture
/// (2048 x 2048). Each copy writes over the one before, so no look a design has needs more than a few.
const MOST_TEXELS: f64 = (1u64 << 30) as f64;

type Tri = [Vec2; 3];

/// Refuses to lay a picture of `w` x `h` px again where a triangle's new UVs run over more copies of it than can be gone
/// through (MOST_TEXELS): transfer_look with `wrap` takes every texel of each copy. The original goes on without end.
pub(crate) fn check_reach(moved: &[FaceUvs], w: f64, h: f64, name: &str, what: &str) -> Result<(), SohError> {
    for t in moved.iter().flat_map(|m| &m.after) {
        let ([x0, x1], [y0, y1]) = (extent(t, 0), extent(t, 1));
        if (x1 - x0) * w * ((y1 - y0) * h) > MOST_TEXELS {
            return Err(SohError::new(format!("{what}: the new UVs stretch a face over too many copies of {name} to keep its look. Nothing was changed. Mark seams or move the pins, or do it without keeping the look.")));
        }
    }
    Ok(())
}

/// The barycentric weights of point (x, y) in triangle a, b, c (2D), or None for one with no area.
fn bary(x: f64, y: f64, [a, b, c]: &Tri) -> Option<Vec3> {
    let d = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
    if !(d.abs() > 1e-18) {
        return None;
    }
    let l1 = ((x - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (y - a[1])) / d;
    let l2 = ((b[0] - a[0]) * (y - a[1]) - (x - a[0]) * (b[1] - a[1])) / d;
    Some([1.0 - l1 - l2, l1, l2])
}

/// Whether the middle of texel (x, y) is in a triangle, its edges included.
fn holds(x: i64, y: i64, t: &Tri) -> Option<Vec3> {
    bary(x as f64 + 0.5, y as f64 + 0.5, t).filter(|w| w.iter().all(|w| *w >= -1e-9))
}

fn uv_area(p: &Tri) -> f64 {
    ((p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1])).abs() / 2.0
}

/// UVs in the texels of a w x h image: x right, y down from the top row.
fn in_texels(t: &Tri, w: f64, h: f64) -> Tri {
    t.map(|p| [p[0] * w, (1.0 - p[1]) * h])
}

/// The whole numbers round a triangle's extent on axis k.
fn extent(t: &Tri, k: usize) -> [f64; 2] {
    [js_min(js_min(t[0][k], t[1][k]), t[2][k]), js_max(js_max(t[0][k], t[1][k]), t[2][k])]
}

fn level(v: f64) -> u8 {
    js_max(0.0, js_min(255.0, js_round(v))) as u8
}

/// Each texel of `moved`'s islands as laid `after`, traced to its surface point (its triangle and barycentric place) and
/// sampled from `img` where that point lay `before` (bilinear at mip 0: sample_img, wrapping, when `repeats`, as the
/// game's GL_REPEAT; else over the island's own old texels only, so no neighbor bleeds in). Each island is then grown by
/// ATLAS_PADDING_PX rings of its own edge texels; texels outside every island and its rings keep the destination's. The
/// destination is `img` itself (a copy of it: the result is `img`'s size), or `o.into` (another image, handed over and
/// given back written: an atlas's sheet), whose texels `o.keep` marks are never written by a ring (islands an earlier call
/// laid there). `before` UVs are fractions of `img`, `after` UVs of the destination. `lost_pct`: the share of the
/// islands' area (in feet) whose texels per foot fell by over 10%. `written` marks the texels written, islands and rings.
pub fn transfer_look(img: &Image, repeats: bool, moved: &[FaceUvs], o: TransferLookO<'_>) -> TransferLookResult {
    let mut out = o.into.unwrap_or_else(|| { let mut i = img.clone(); i.wrap = false; i });
    let laid = lay_look(img, repeats, moved, &mut out, o.keep, o.wrap);
    let mut written = vec![0u8; out.width as usize * out.height as usize];
    laid.mark(&mut written, out.width as usize);
    let [x0, y0, x1, y1] = laid.box_.map(|v| v as f64);
    TransferLookResult { image: out, lost_pct: laid.lost_pct, written, box_: TransferLookResultBoxArea { x0, y0, x1, y1 } }
}

/// What lay_look wrote: the box [x0, y0, x1, y1] of the destination it worked in, and which of its texels, row by row.
pub(crate) struct LaidLook {
    lost_pct: f64,
    box_: [i64; 4],
    on: Vec<bool>,
}

impl LaidLook {
    /// Marks the texels written in `taken`, a byte a texel of the whole destination, `w` wide.
    pub(crate) fn mark(&self, taken: &mut [u8], w: usize) {
        let [x0, y0, x1, _] = self.box_;
        if self.on.is_empty() {
            return;
        }
        for (y, row) in self.on.chunks_exact((x1 - x0 + 1) as usize).enumerate() {
            let from = (y0 as usize + y) * w + x0 as usize;
            taken[from..from + row.len()].iter_mut().zip(row).filter(|(_, on)| **on).for_each(|(t, _)| *t = 1);
        }
    }
}

/// transfer_look into `out`. Its work and what it makes are of the islands' box only, so a sheet can be baked an island at a
/// time.
pub(crate) fn lay_look(img: &Image, repeats: bool, moved: &[FaceUvs], out: &mut Image, keep: Option<&[u8]>, wrap: bool) -> LaidLook {
    let (sw, sh) = (f64::from(img.width), f64::from(img.height));
    let (w, h) = (f64::from(out.width), f64::from(out.height));
    let (wi, hi) = (i64::from(out.width), i64::from(out.height));
    // The work stays inside the islands' box as laid, grown by the rings (an atlas bakes one island at a time into a
    // 2048 px sheet, and whole-sheet buffers and ring passes for each made it take minutes).
    let mut b = [w, h, -1.0, -1.0];
    for q in moved.iter().flat_map(|isl| isl.after.iter().flatten()) {
        let (x, y) = (q[0] * w, (1.0 - q[1]) * h);
        if x.is_finite() && y.is_finite() {
            b = [js_min(b[0], x.floor()), js_min(b[1], y.floor()), js_max(b[2], x.ceil()), js_max(b[3], y.ceil())];
        }
    }
    // A picture alone on its slot may run past its edge: the game tiles the slot's image, so the texels written past an
    // edge land wrapped round on the far side (`wrap`), and the work covers the whole image.
    let wrapping = wrap && (b[0] < 0.0 || b[1] < 0.0 || b[2] > w || b[3] > h);
    if wrapping {
        b = [0.0, 0.0, w - 1.0, h - 1.0];
    }
    let [bx0, by0, bx1, by1] = b.map(|v| v as i64);
    let (bx0, by0) = ((bx0 - RINGS - 1).max(0), (by0 - RINGS - 1).max(0));
    let (bx1, by1) = ((bx1 + RINGS + 1).min(wi - 1), (by1 + RINGS + 1).min(hi - 1));
    let (bw, bh) = ((bx1 - bx0 + 1).max(0), (by1 - by0 + 1).max(0));
    // A texel's index in the box's buffers.
    let at = |x: i64, y: i64| ((y - by0) * bw + (x - bx0)) as usize;
    let kept = |x: i64, y: i64| keep.is_some_and(|k| k[(y * wi + x) as usize] != 0);
    let home = |x: i64, y: i64| if wrapping { (x.rem_euclid(wi), y.rem_euclid(hi)) } else { (x, y) };
    let mut on = vec![false; (bw * bh) as usize];
    let (mut lost, mut total) = (0.0, 0.0);
    for isl in moved {
        let pos = isl.faces.shape.pos.view();
        let (mut ft, mut a_before, mut a_after) = (0.0, 0.0, 0.0);
        for (([p, q, r], b), a) in pos.tris().zip(&isl.before).zip(&isl.after) {
            ft += length_hypot(&cross(&sub(q, p), &sub(r, p))) / 2.0;
            a_before += uv_area(b) * sw * sh;
            a_after += uv_area(a) * w * h;
        }
        total += ft;
        if ft > 0.0 && a_before > 0.0 && (a_after / a_before).sqrt() < 1.0 - LOST_SHARE {
            lost += ft;
        }
        // The island's own old texels (centers inside its old triangles): a picture's samples read only these, so a
        // neighbor's texels never bleed in, even where the island's box overlaps it (an L shape, a slanted edge).
        let own = (!repeats).then(|| own_texels(isl, sw, sh));
        // Texel (xr, y) written from the source where barycentric place `p` of the triangle lay before (`t`, in its texels).
        let mut put = |on: &mut [bool], xr: i64, y: i64, p: &Vec3, t: &Tri| {
            let sx = p[0] * t[0][0] + p[1] * t[1][0] + p[2] * t[2][0];
            let sy = p[0] * t[0][1] + p[1] * t[1][1] + p[2] * t[2][1];
            let mut px = [0.0; 4];
            if let Some(own) = &own {
                sample_own(img, own, sx, sy, &mut px);
            } else {
                sample_base(img, sx / sw, sy / sh, true, &mut px);
            }
            let (x, y) = home(xr, y);
            let i = (y * wi + x) as usize * 4;
            let al = px[3];
            for c in 0..3 {
                out.data[i + c] = if al > 0.0 { level((px[c] * 255.0) / al) } else { 0 };
            }
            out.data[i + 3] = level(al);
            on[at(x, y)] = true;
        };
        let laid: Vec<(Tri, Tri, [i64; 4])> = isl
            .before
            .iter()
            .zip(&isl.after)
            .map(|(b, a)| {
                let a = in_texels(a, w, h);
                let ([x0, x1], [y0, y1]) = (extent(&a, 0), extent(&a, 1));
                let r = [x0.floor() as i64, x1.ceil() as i64, y0.floor() as i64, y1.ceil() as i64];
                let r = if wrapping { r } else { [r[0].max(bx0), r[1].min(bx1), r[2].max(by0), r[3].min(by1)] };
                (a, in_texels(b, sw, sh), r)
            })
            .collect();
        for (a, b, [x0, x1, y0, y1]) in &laid {
            for y in *y0..=*y1 {
                for x in *x0..=*x1 {
                    if let Some(p) = holds(x, y, a) {
                        put(&mut on, x, y, &p, b);
                    }
                }
            }
        }
        // Texels the island's triangles cross without holding their centers (a sliver between texel centers), and no
        // island holds: written from the nearest point of the triangle, so the game's bilinear read of a thin face finds
        // its own color there, not a neighbor island's rings (Normandy's thin hull faces at 1 px a foot).
        for (a, b, [x0, x1, y0, y1]) in &laid {
            for yr in *y0..=*y1 {
                for xr in *x0..=*x1 {
                    let (x, y) = home(xr, yr);
                    if x < bx0 || x > bx1 || y < by0 || y > by1 || on[at(x, y)] || kept(x, y) {
                        continue;
                    }
                    let (cx, cy) = (xr as f64 + 0.5, yr as f64 + 0.5);
                    let Some(c) = nearest_on_tri(cx, cy, a).filter(|c| (c[0] - cx).abs() < 0.5 - 1e-9 && (c[1] - cy).abs() < 0.5 - 1e-9) else { continue };
                    if let Some(p) = bary(c[0], c[1], a) {
                        put(&mut on, xr, yr, &p.map(|w| js_max(0.0, w)), b);
                    }
                }
            }
        }
    }
    // The rings: each texel next to an island's texels (and in none, nor kept) takes the first such neighbor's color, ring
    // by ring. (Rings past the box can't be reached: the box holds every island texel grown by ATLAS_PADDING_PX + 1.)
    const N8: [[i64; 2]; 8] = [[-1, 0], [1, 0], [0, -1], [0, 1], [-1, -1], [1, -1], [-1, 1], [1, 1]];
    for _ in 0..RINGS {
        let mut next = on.clone();
        for y in by0..=by1 {
            for x in bx0..=bx1 {
                if on[at(x, y)] || kept(x, y) {
                    continue;
                }
                let beside = N8.iter().map(|[dx, dy]| (x + dx, y + dy)).find(|(x, y)| *x >= bx0 && *y >= by0 && *x <= bx1 && *y <= by1 && on[at(*x, *y)]);
                if let Some((nx, ny)) = beside {
                    let from = (ny * wi + nx) as usize * 4;
                    out.data.copy_within(from..from + 4, (y * wi + x) as usize * 4);
                    next[at(x, y)] = true;
                }
            }
        }
        on = next;
    }
    LaidLook { lost_pct: if total > 0.0 { (100.0 * lost) / total } else { 0.0 }, box_: [bx0, by0, bx1, by1], on }
}

/// The point of a triangle nearest (x, y): (x, y) itself when inside, else the nearest point of its edges; None when it has no numbers.
fn nearest_on_tri(x: f64, y: f64, t: &Tri) -> Option<Vec2> {
    if bary(x, y, t).is_some_and(|w| w.iter().all(|w| *w >= 0.0)) {
        return Some([x, y]);
    }
    let (mut best, mut bd) = (None, f64::INFINITY);
    for (p, q) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
        let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
        let l = dx * dx + dy * dy;
        let k = if l > 0.0 { js_max(0.0, js_min(1.0, ((x - p[0]) * dx + (y - p[1]) * dy) / l)) } else { 0.0 };
        let r = [p[0] + k * dx, p[1] + k * dy];
        let d = (r[0] - x) * (r[0] - x) + (r[1] - y) * (r[1] - y);
        if d < bd {
            bd = d;
            best = Some(r);
        }
    }
    best
}

/// How far, in texels, sample_own looks for the island's own texel when none of a sample's four is one.
const FALLBACK_PX: i64 = 3;

/// Marks the texels of a box [x0, y0, x1, y1] whose centers lie in a triangle (in texels, edges included).
fn mark(mask: &mut [u8], [x0, y0, x1, y1]: [i64; 4], t: &Tri) {
    let ([ax, bx], [ay, by]) = (extent(t, 0), extent(t, 1));
    let w = x1 - x0 + 1;
    for y in (ay.floor() as i64).max(y0)..=(by.ceil() as i64).min(y1) {
        for x in (ax.floor() as i64).max(x0)..=(bx.ceil() as i64).min(x1) {
            if holds(x, y, t).is_some() {
                mask[((y - y0) * w + (x - x0)) as usize] = 1;
            }
        }
    }
}

/// The texels of a W x H image whose centers lie in triangles `tris` (UVs, 0-1, v up; edges included), one byte a texel.
pub fn texels_in(tris: &[[Vec2; 3]], w: f64, h: f64) -> Vec<u8> {
    let mut mask = vec![0; w as usize * h as usize];
    for t in tris {
        mark(&mut mask, [0, 0, w as i64 - 1, h as i64 - 1], &in_texels(t, w, h));
    }
    mask
}

impl OwnTexels {
    fn has(&self, x: i64, y: i64) -> bool {
        x >= self.x0 && y >= self.y0 && x < self.x0 + self.w && y < self.y0 + self.h && self.mask[((y - self.y0) * self.w + (x - self.x0)) as usize] == 1
    }
}

/// The texels whose centers lie in an island's old triangles (edges included), as a mask over the island's box only.
fn own_texels(isl: &FaceUvs, w: f64, h: f64) -> OwnTexels {
    let tris: Vec<Tri> = isl.before.iter().map(|t| in_texels(t, w, h)).collect();
    let mut b = [w, h, -1.0, -1.0];
    for p in tris.iter().flatten() {
        b = [js_min(b[0], p[0].floor() - 1.0), js_min(b[1], p[1].floor() - 1.0), js_max(b[2], p[0].ceil()), js_max(b[3], p[1].ceil())];
    }
    let b = [js_max(0.0, b[0]) as i64, js_max(0.0, b[1]) as i64, js_min(w - 1.0, b[2]) as i64, js_min(h - 1.0, b[3]) as i64];
    let (bw, bh) = ((b[2] - b[0] + 1).max(0), (b[3] - b[1] + 1).max(0));
    let mut mask = vec![0; (bw * bh) as usize];
    if !mask.is_empty() {
        tris.iter().for_each(|t| mark(&mut mask, b, t));
    }
    OwnTexels { x0: b[0], y0: b[1], w: bw, h: bh, mask }
}

/// Adds the premultiplied color of `img` at texel point (sx, sy) to `out` as sample_img does at mip 0 (bilinear), over the
/// texels `own` marks only, their weights taken as the whole; with none of the four marked, the nearest marked texel
/// within FALLBACK_PX, else the texel under the sample.
pub fn sample_own(img: &Image, own: &OwnTexels, sx: f64, sy: f64, out: &mut [f64; 4]) {
    let (w, h) = (i64::from(img.width), i64::from(img.height));
    let texel = |x: i64, y: i64| {
        let j = (y * w + x) as usize * 4;
        let p: [f64; 4] = std::array::from_fn(|c| f64::from(img.data[j + c]));
        (p, p[3] / 255.0)
    };
    let (u, v) = (sx - 0.5, sy - 0.5);
    let (ax, ay) = (u - u.floor(), v - v.floor());
    let (x0, y0) = (u.floor() as i64, v.floor() as i64);
    let (mut acc, mut sum) = ([0.0; 4], 0.0);
    for k in 0..4 {
        let (x, y) = (x0.saturating_add(k & 1), y0.saturating_add(k >> 1));
        if x < 0 || y < 0 || x >= w || y >= h || !own.has(x, y) {
            continue;
        }
        let q = (if k & 1 == 1 { ax } else { 1.0 - ax }) * (if k >> 1 == 1 { ay } else { 1.0 - ay });
        if !(q > 0.0) {
            continue;
        }
        let (p, a) = texel(x, y);
        for c in 0..3 {
            acc[c] += q * p[c] * a;
        }
        acc[3] += q * p[3];
        sum += q;
    }
    if sum > 0.0 {
        for c in 0..4 {
            out[c] += acc[c] / sum;
        }
        return;
    }
    // The nearest of the island's own texels within FALLBACK_PX; with none that near, the texel under the sample.
    let (cx, cy) = ((sx.floor() as i64).clamp(0, w - 1), (sy.floor() as i64).clamp(0, h - 1));
    let (mut x, mut y, mut best) = (cx, cy, f64::INFINITY);
    for yy in (cy - FALLBACK_PX).max(0)..=(cy + FALLBACK_PX).min(h - 1) {
        for xx in (cx - FALLBACK_PX).max(0)..=(cx + FALLBACK_PX).min(w - 1) {
            let (dx, dy) = (xx as f64 + 0.5 - sx, yy as f64 + 0.5 - sy);
            if own.has(xx, yy) && dx * dx + dy * dy < best {
                (x, y, best) = (xx, yy, dx * dx + dy * dy);
            }
        }
    }
    let (p, a) = texel(x, y);
    for c in 0..3 {
        out[c] += p[c] * a;
    }
    out[3] += p[3];
}

/// Whether texture `texture`'s pixels are the user's own, so moving its UVs would change how its faces look: an imported Picture, a { slot } image, an atlas result, one painted in layers. A library texture, a repeating Surface, a slot holding no image, or an id the list doesn't hold: false.
pub fn has_authored_pixels(d: &Arc<Design>, c: &Arc<Companion>, texture: &str) -> Result<bool, SohError> {
    let entry = surface_of(d, c)?;
    let Some(t) = entry.textures.iter().find(|x| x.id.as_str() == Some(texture)) else { return Ok(false) };
    let own = match &t.source {
        TextureSource::Library(_) => return Ok(false),
        TextureSource::File { .. } | TextureSource::Stack(_) => None,
        TextureSource::Slot(s) => Some(t.place.as_ref().map_or(*s, |p| p.slot)),
    };
    Ok(!t.repeats && own.is_none_or(|slot| d.head.header.slots.get(usize::from(slot)).is_some_and(has_image)))
}

/// `img` scaled to `w` x `h` (area_resize).
pub fn resized(img: &Image, w: f64, h: f64) -> Result<Image, SohError> {
    area_resize(img.width, img.height, &mut |x, y| img.get(f64::from(x), f64::from(y)).map(|v| f64::from(v) / 255.0), w, h)
}

/// A text as Rust has it (a lone surrogate, which no file's name can hold, as U+FFFD).
fn plain(t: &Text) -> String {
    String::from_utf16_lossy(&t.to_units())
}

/// The file a re-laid (or atlased) texture's new source takes in the textures folder: its source file's name, or its own
/// name, then `-<kind>-<n>`, n the lowest the entry names no file by (files_named, in any case). The host never writes
/// over a file on save, so a name a folder already has goes in as '<name> 2.png' there. (`kind` is 'relaid' when left
/// out.)
pub fn relaid(entry: &Arc<SurfaceEntry>, t: &SurfaceTexture, kind: Option<RelaidKind>) -> String {
    let kind = kind.unwrap_or(RelaidKind::Relaid).name();
    let own = plain(&t.name);
    let name = match &t.source {
        TextureSource::File { file, .. } => {
            // The file's name without its folder and extension.
            let file = plain(file);
            let last = file.rsplit('/').next().unwrap_or("");
            let stem = last.rfind('.').filter(|dot| *dot > 0).map_or(last, |dot| &last[..dot]);
            if is_placeholder(stem) { own } else { stem.to_string() }
        }
        _ => own,
    };
    let odd = |c: char| matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' | '\0'..='\x1f');
    let whole = without_mark(&name).replace(odd, "_");
    // Cut to 80 characters and 200 bytes: Linux takes 255 bytes of a name, the mark and the host's ' 2' among them.
    let mut cut = String::new();
    for c in whole.trim_start_matches(|c| c == '.' || is_js_whitespace(c)).chars().take(80) {
        if cut.len() + c.len_utf8() > 200 {
            break;
        }
        cut.push(c);
    }
    let cut = cut.trim_matches(is_js_whitespace);
    let cut = if cut.is_empty() { "texture" } else { cut };
    // "con.a-relaid-1" is a Windows device too: it goes by what comes before the first dot.
    let base = if is_device_name(&format!("{cut}-{kind}-1")) { format!("_{cut}") } else { cut.to_owned() };
    let taken = files_named(entry);
    let mut n = 1;
    loop {
        let file = format!("textures/{base}-{kind}-{n}.png");
        if !taken.has(&Text::from(to_lower_case(&file).as_str())) {
            return file;
        }
        n += 1;
    }
}

/// `name` less a mark of its own from before, '-relaid-<n>' or '-atlas-<n>'.
fn without_mark(name: &str) -> &str {
    let stem = name.trim_end_matches(|c: char| c.is_ascii_digit());
    let old = if stem.len() < name.len() { stem.strip_suffix("-relaid-").or_else(|| stem.strip_suffix("-atlas-")) } else { None };
    old.unwrap_or(name)
}

/// Whether a file's name is the one every new sheet once took, 'x-atlas-<n>' or 'x-relaid-<n>', with the host's ' 2' or
/// not: it says nothing of the texture, which goes by its own name.
fn is_placeholder(stem: &str) -> bool {
    let less = stem.trim_end_matches(|c: char| c.is_ascii_digit());
    let stem = less.strip_suffix(' ').filter(|_| less.len() < stem.len()).unwrap_or(stem);
    without_mark(stem) == "x"
}

/// A face's UVs as stored on a sheet piece (rect [x, y, w, h] of an sw x sh image) taken to the piece's own 0-1.
pub fn to_piece(r: &[f64; 4], sw: f64, sh: f64) -> impl Fn(&Vec2) -> Vec2 + Copy + 'static {
    let r = *r;
    move |p| [(p[0] * sw - r[0]) / r[2], 1.0 - ((1.0 - p[1]) * sh - r[1]) / r[3]]
}

/// to_piece's other way: UVs of the piece's own 0-1 as the sheet stores them.
pub fn from_piece(r: &[f64; 4], sw: f64, sh: f64) -> impl Fn(&Vec2) -> Vec2 + Copy + 'static {
    let r = *r;
    move |p| [(r[0] + p[0] * r[2]) / sw, 1.0 - (r[1] + (1.0 - p[1]) * r[3]) / sh]
}

/// The image texture `t` shows on its slot now: its rect of a sheet, or the slot's whole image; None with none.
fn stored_region(palette: &[Slot], t: &SurfaceTexture) -> Result<Option<Image>, SohError> {
    let Some((place, png)) = t.place.as_ref().and_then(|p| Some((p, stored_png(palette, p.slot)?))) else { return Ok(None) };
    let whole = Image::from_png(png)?;
    let Some(r) = place.rect else { return Ok(Some(whole)) };
    let [x, y, w, h] = r.map(usize::from);
    let mut out = Image::new(w as f64, h as f64, None)?;
    for (k, row) in out.data.chunks_exact_mut((w * 4).max(1)).enumerate() {
        let from = ((y + k) * whole.width as usize + x) * 4;
        row.copy_from_slice(&whole.data[from..from + w * 4]);
    }
    Ok(Some(out))
}

/// The PNG a slot holds, None with none.
fn stored_png(palette: &[Slot], slot: u16) -> Option<&[u8]> {
    palette.get(usize::from(slot))?.image.as_ref().map(|i| &i.png.bytes[..]).filter(|b| !b.is_empty())
}

/// `base` with each texel `written` marks taken from `laid`: as it is (`map` false), or as the nearest color, by the sum of
/// squared channel differences, that `base` already holds. Every other texel stays byte for byte.
fn on_palette(base: &Image, laid: &Image, written: &[u8], map: bool, dither: bool) -> Result<Image, SohError> {
    let mut out = base.clone();
    out.wrap = false;
    let mut colors: Vec<[u8; 4]> = vec![];
    if map {
        let mut seen = HashSet::new();
        colors.extend(base.data.as_chunks::<4>().0.iter().filter(|c| seen.insert(**c)));
    }
    let mut cache: HashMap<[u8; 4], [u8; 4]> = HashMap::new();
    // With dither (the texture's setting), a written texel on a smooth gradient is offset by the ordered dither before its
    // color is matched, as the texture's own reduction does (preview.rs).
    let grad = if map && dither { Some(gradient_mask(laid)?) } else { None };
    let texels = laid.data.as_chunks::<4>().0.iter().zip(out.data.as_chunks_mut::<4>().0).zip(written);
    for (p, ((c, to), w)) in texels.enumerate() {
        if *w == 0 {
            continue;
        }
        if !map {
            *to = *c;
            continue;
        }
        let off = if c[3] > 0 && grad.as_ref().is_some_and(|g| g[p] != 0) { ordered_offset(p as u32 % laid.width, p as u32 / laid.width) } else { 0.0 };
        let near = || {
            let far = |q: &[u8; 4]| {
                let d: [f64; 4] = std::array::from_fn(|k| f64::from(q[k]) - f64::from(c[k]) - if k < 3 { off } else { 0.0 });
                d[0] * d[0] + d[1] * d[1] + d[2] * d[2] + d[3] * d[3]
            };
            // The first of the nearest.
            colors.iter().fold((f64::INFINITY, *c), |best, q| if far(q) < best.0 { (far(q), *q) } else { best }).1
        };
        *to = if off == 0.0 { *cache.entry(*c).or_insert_with(near) } else { near() };
    }
    Ok(out)
}

/// The depth the game decodes a stored PNG to, as one Drydock writes: 1-bit, indexed (8) or full color (32); 16- and 64-bit images, which Drydock never writes, are None.
fn stored_depth(png: &[u8]) -> Option<Depth> {
    let q = png_q_image_depth(png);
    [(1.0, Depth::One), (8.0, Depth::Eight), (32.0, Depth::ThirtyTwo)].into_iter().find(|d| d.0 == q).map(|d| d.1)
}

/// Texture `t`'s look kept through a move of its faces' UVs (`moved`, as the design stores them; `d` already has the new
/// UVs): its picture (picture_of: an unsaved image, the host's source, else its stored region) re-laid by transfer_look,
/// stored at its depth and drawn back on its slot or sheet rect (redraw_texture, resized to the rect when the source is
/// another size), and kept as its new source under relaid()'s name. Answers the design, the list after (the texture's
/// source that file, the image in `unsaved`, the pieces' new places) and the notes. A texture painted in layers keeps its
/// stack: each layer is laid again (paint/relay.rs), or the edit refused when one can't be. None when `t` has no place or
/// no picture.
pub fn keep_look(d: &Arc<Design>, entry: &Arc<SurfaceEntry>, t: &SurfaceTexture, moved: &[FaceUvs], sources: &SurfaceSources, what: &str, o: &KeepLookO) -> Result<Option<KeepLookResult>, SohError> {
    let Some(place) = &t.place else { return Ok(None) };
    let palette = &d.head.header.slots;
    let rect = place.rect.map(|r| r.map(f64::from));
    let png = stored_png(palette, place.slot);
    let [sw, sh] = png.filter(|_| rect.is_some()).map(png_size).transpose()?.unwrap_or([1.0, 1.0]);
    let piece = rect.as_ref().map(|r| to_piece(r, sw, sh));
    let local = |t: &[Vec2; 3]| piece.as_ref().map_or(*t, |f| [f(&t[0]), f(&t[1]), f(&t[2])]);
    let moves: Vec<FaceUvs> = moved.iter().map(|m| FaceUvs { faces: m.faces.clone(), before: m.before.iter().map(local).collect(), after: m.after.iter().map(local).collect() }).collect();
    // The texels of the texture's faces that didn't move (`o.keep`, triangles as stored): no padding ring writes over them.
    let keep_tris: Vec<[Vec2; 3]> = o.keep.iter().flatten().map(local).collect();
    let keep_on = |w: f64, h: f64| (!keep_tris.is_empty()).then(|| texels_in(&keep_tris, w, h));
    let wrap = rect.is_none();
    // Painted in layers: each is laid again on its own, and the sheet drawn from them.
    if let TextureSource::Stack(_) = t.source {
        let keep_on = Box::new(|i: &KeepStackLookOImg| KeepStackLookOKeepOn { keep: keep_on(i.width, i.height), wrap: wrap.then_some(true) });
        let r = keep_stack_look(d, entry, t, &moves, sources, what, &KeepStackLookO { size_px: o.size_px, keep_on })?;
        return Ok(Some(KeepLookResult { design: r.design, entry: r.entry, notes: r.notes, lost_pct: r.lost_pct }));
    }
    let Some(found) = picture_of(t, palette, sources, entry, d)? else { return Ok(None) };
    if wrap {
        // Both its source and what its slot holds are laid again, each at its own size.
        let [pw, ph] = png.and_then(|p| png_size(p).ok()).unwrap_or([1.0, 1.0]);
        let [w, h] = o.size_px.unwrap_or([js_max(f64::from(found.img.width), pw), js_max(f64::from(found.img.height), ph)]);
        check_reach(&moves, w, h, &plain(&t.name), what)?;
    }
    let lay = |img: &Image| {
        let keep = keep_on(f64::from(img.width), f64::from(img.height));
        transfer_look(img, t.repeats, &moves, TransferLookO { into: None, keep: keep.as_deref(), wrap })
    };
    // A new size (Pack islands' sheetPx, a texture of its own slot): the picture scaled to it first, its UVs unchanged.
    let scaled = match o.size_px {
        Some([w, h]) if f64::from(found.img.width) != w || f64::from(found.img.height) != h => Some(resized(&found.img, w, h)?),
        _ => None,
    };
    let laid = lay(scaled.as_ref().unwrap_or(&found.img));
    // What goes back on the slot. When the size stays, the stored image as it is now is re-laid too, and only the texels the
    // move wrote change, each taken to the nearest color it already holds: the texels of faces not moved stay byte for
    // byte, and no color reduction runs over the whole picture. A new size (sheetPx), or a stored image with more colors
    // than its depth holds, is stored afresh at the texture's depth.
    let now = if o.size_px.is_none() { stored_region(palette, t)? } else { None };
    // The depth the slot's image is stored at now: a palette PNG of 1, 2, 4 or 8 bits decodes to 1 or 8; a 16- or 64-bit
    // one (never written by Drydock) is taken as full color, and the note says it was stored again.
    let held = now.as_ref().and(png).map(stored_depth);
    let exotic = held == Some(None);
    let depth_now = held.flatten().unwrap_or(Depth::ThirtyTwo);
    let depth = if t.depth == Depth::Auto { depth_now } else { t.depth };
    let (most, bits) = match depth {
        Depth::One => (2, 1),
        Depth::Eight => (256, 8),
        _ => (usize::MAX, 32),
    };
    let name = plain(&t.name);
    // Said when the whole picture is stored again, so texels outside the moved islands can change too.
    let mut restored: Option<String> = None;
    let stored = match now.as_ref().filter(|n| !exotic && n.color_count() <= most) {
        Some(now) => {
            let again = if scaled.is_none() && found.from == PictureFrom::Stored && rect.is_none() { None } else { Some(lay(now)) };
            let relay = again.as_ref().unwrap_or(&laid);
            on_palette(now, &relay.image, &relay.written, depth != Depth::ThirtyTwo, t.dither)?
        }
        None => {
            restored = if let Some([w, h]) = o.size_px {
                Some(format!("{name} was resampled to {} x {} px, so every texel of it changed, the faces not moved too.", to_js_string(w), to_js_string(h)))
            } else if exotic {
                Some(format!("{name}'s stored image is a 16- or 64-bit PNG, which Drydock doesn't write, so the whole picture was stored again at full color; texels outside the moved faces may change slightly."))
            } else {
                now.as_ref().map(|_| format!("{name}'s stored image has more colors than its {bits}-bit depth holds, so the whole picture was stored again at that depth; texels outside the moved faces may change slightly."))
            };
            let stored = stored_image(&laid.image, t.depth, t.dither)?;
            match rect {
                Some([_, _, w, h]) if f64::from(stored.width) != w || f64::from(stored.height) != h => stored_image(&resized(&laid.image, w, h)?, t.depth, t.dither)?,
                _ => stored,
            }
        }
    };
    // Stored at the texture's chosen depth ('auto': the depth it is stored at now, else 1-bit for two tones, else indexed).
    let png_depth = if t.depth != Depth::Auto {
        t.depth
    } else if now.is_some() {
        depth_now
    } else {
        match stored.color_count() {
            0..=2 => Depth::One,
            3..=256 => Depth::Eight,
            _ => Depth::ThirtyTwo,
        }
    };
    let new_png = stored.to_png(&PngOptions { depth: Some(png_depth), quantise: None, dither: Some(t.dither) })?;
    let drawn = redraw_texture(d, entry, t, &stored, &RedrawTextureO { png: Some(new_png), sources: Some(sources), stored: None, what })?;
    let file = relaid(entry, t, None);
    let mut textures = repacked(&entry.textures, &drawn.places, &drawn.parts);
    for x in textures.iter_mut().filter(|x| x.id == t.id) {
        // The new source is the piece itself, so the piece is all of it, whatever size the file has.
        x.no_source = false;
        x.crop = None;
        x.source = TextureSource::File { file: Text::from(file.as_str()), original: None };
        x.pictures = None;
        let part = x.place.as_ref().and_then(|p| p.rect).map(|r| whole_part(u32::from(r[2]), u32::from(r[3])));
        *x = with_part(x, part.as_ref());
    }
    // The redraw's own "no UV changed" lines don't hold here: the UVs moved, and the next line says so.
    let mut notes: Vec<String> = drawn.notes.into_iter().filter(|n| !n.ends_with("no UV changed.")).chain(restored).collect();
    notes.push(format!("{name}'s pixels were re-laid to the new UVs, so its faces look as they did; its new source image {file} is written beside the design on the next save."));
    if found.lost == Some(true) {
        notes.push(lost_note(std::slice::from_ref(&name)));
    }
    if laid.lost_pct > 0.0 {
        notes.push(format!("{}% of {name}'s area lost detail: its pixels per foot fell by over 10% there.", to_fixed(laid.lost_pct, 1)));
    }
    // The new source keeps the richest picture there is: the source before its depth reduced it, re-laid the same way, when
    // the picture came from one at its own size; else the re-laid picture.
    let richest = found.raw.as_ref().filter(|_| scaled.is_none()).map_or(laid.image, |raw| lay(raw).image);
    let mut unsaved = entry.unsaved.as_deref().cloned().unwrap_or_default();
    unsaved.insert(Text::from(file.as_str()), Arc::from(to_base64(&richest.to_png(&PngOptions { depth: Some(Depth::ThirtyTwo), ..PngOptions::default() })?)));
    let entry = Arc::new(SurfaceEntry { textures: Arc::new(textures), unsaved: Some(Arc::new(unsaved)), ..(**entry).clone() });
    Ok(Some(KeepLookResult { design: drawn.design, entry, notes, lost_pct: laid.lost_pct }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mistake D2: a sheet goes by its texture's name, one Windows and Linux both take, and no file the list names.
    #[test]
    fn a_new_sheet_goes_by_the_textures_name() {
        let texture = |name: &str, file: Option<&str>| SurfaceTexture {
            id: "tex-1".into(),
            name: name.into(),
            source: file.map_or(TextureSource::Slot(2), |f| TextureSource::File { file: f.into(), original: None }),
            depth: Depth::Auto,
            dither: false,
            repeats: false,
            place: None,
            crop: None,
            source_hash: None,
            pictures: None,
            from: None,
            trim: None,
            game: None,
            no_source: false,
            extra: None,
        };
        let held = Arc::new(SurfaceEntry { textures: Arc::new(vec![texture("a", Some("textures/HULL-atlas-1.png"))]), ..SurfaceEntry::default() });
        let named = |t: SurfaceTexture| relaid(&held, &t, Some(RelaidKind::Atlas));
        assert_eq!(named(texture("Hull", None)), "textures/Hull-atlas-2.png");
        assert_eq!(named(texture("Deck", Some("textures/x-atlas-3 2.png"))), "textures/Deck-atlas-1.png");
        assert_eq!(named(texture(" . con.old", None)), "textures/_con.old-atlas-1.png");
        assert_eq!(named(texture(&"\u{1f680}".repeat(90), None)), format!("textures/{}-atlas-1.png", "\u{1f680}".repeat(50)));
    }
}
