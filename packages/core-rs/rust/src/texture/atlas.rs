// SPDX-License-Identifier: MIT
//! Atlas UVs and atlas baking. atlasUV lays faces out as islands packed onto one 0-1 sheet at one texel density (the
//! charts of ./charts, at true scale, each turned to its smallest box and shelf-packed with margins). bake_atlas paints
//! that sheet: each texel inside an island is traced back to the surface point and normal it covers, and filled from a
//! material evaluated in world feet (a tiling image projected along the face's dominant axis, so panels line up across
//! islands) with markings placed on the ship in world space composited over it; the islands are then grown by
//! `padding_px` so the game's mipmaps (OpenShoresMain@5972fc2 src/lib/graphics/augleffects.cpp:3857-3900) don't pull the
//! background into their edges. UVs: u right, v up from the image's bottom row (the renderer's sampler).

// `!(x > 0)` refuses a NaN too, as the original does.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::decode_face_attr;
use crate::format::header::{shown_slot, IMAGE_LIMIT_WHY, IMAGE_WRITE_LIMIT_PX, PALETTE_SIZE};
use crate::given::MeshFace;
use crate::js::json::Map;
use crate::js::jsmath::{atan2, cos, hypot2, log2, sin};
use crate::js::jsnum::{fround, js_max, js_min, js_round, to_fixed, to_js_string};
use crate::mesh::{Mesh, V3};
use crate::model::args::FromValue;
use crate::model::change::ChangeEvent;
use crate::model::commands::{write_mesh_faces, MeshFaces};
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use crate::texture::charts::{layout_charts, LayoutChartsGiven};
use crate::texture::image::{Image, Rgba};
use crate::texture::materials::index::{pattern_material, plating_pattern, PlatingOptions};
use crate::texture::uv::{resolve_selection, with_new_uvs, UvSelection, DEFAULT_CREASE_DEG};
use crate::vec3::{cross, dot, length, sub, unit_div_over, Vec2, Vec3};
use crate::wire::Value;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("atlasUV", |a, _| Ok(Arc::new(AtlasUV { sel: crate::texture::uv::given_selection(a.value(0)?), opts: a.typed(1, "opts")? })));
}

/// The default gap between islands, in pixels of the sheet (also kept, halved, from its edges, which wrap).
pub const ATLAS_MARGIN_PX: f64 = 8.0;

/// The default sheet size for atlasUV and bake_atlas: 512² RGBA decodes to 1 MB (2048², the most, to 16 MB; indexed, a quarter; 1-bit, a 32nd).
pub const ATLAS_IMAGE_PX: f64 = 512.0;

/// The default rings of texels bake_atlas paints round each island.
pub const ATLAS_PADDING_PX: f64 = 2.0;

/// The default plate side, in feet, of the hullPlating bake material.
pub const HULL_PLATING_PANEL_FT: f64 = 4.0;

/// The default depth window of a mark, in feet either side of its `at` along its normal.
pub const ATLAS_MARK_DEPTH_FT: f64 = 0.5;

/// The largest margin a `size` px sheet takes: a quarter of its side, and a texel on a 2 or 3 px one. A 1 px sheet shows
/// its one texel everywhere, so nothing on it can bleed and it needs none.
pub(crate) fn margin_most(size: f64) -> f64 {
    if size == 1.0 { 0.0 } else { js_max(1.0, (size / 4.0).floor()) }
}

/// Whether `v` is a whole number from `lo` to `hi`.
pub(crate) fn is_int(v: f64, lo: f64, hi: f64) -> bool {
    v.is_finite() && v.fract() == 0.0 && v >= lo && v <= hi
}

/// A number of an options object: None when it is left out or null, NaN (which every check refuses) when it is of
/// another kind.
pub(crate) fn option_number(m: &Map, key: &str) -> Option<f64> {
    match m.get(key) {
        None | Some(Value::Undef | Value::Null) => None,
        Some(Value::Num(x)) => Some(*x),
        Some(_) => Some(f64::NAN),
    }
}

#[derive(Clone)]
pub struct AtlasUVOpts {
    pub slot: u8,
    pub image_px: Option<f64>,
    pub margin_px: Option<f64>,
}

/// A tiling image laid on the surface at world scale: `tile_ft` feet across its width, tinted by `tint`.
#[derive(Clone)]
pub struct MaterialSpec {
    pub image: Arc<Image>,
    pub tile_ft: f64,
    pub tint: Option<Rgba>,
}

/// A marking placed on the ship: `image` centered at `at`, its top toward `up`, facing out along `normal`, `size_ft`
/// [width, height] feet; projected along `normal` onto the surface that faces its way (within 60°) and lies within
/// `depth_ft` (default 0.5 ft, more on surfaces that slope away from the mark's plane) of `at` along the normal, on every
/// island it touches. Surfaces further in or out (a hull behind the one marked) are left alone.
#[derive(Clone)]
pub struct AtlasMark {
    pub image: Arc<Image>,
    pub at: Vec3,
    pub up: Vec3,
    pub normal: Vec3,
    pub size_ft: Vec2,
    pub depth_ft: Option<f64>,
}

/// What a material gives at a surface point: a color, taken at the texel's center, or a MaterialSpec, whose image is
/// averaged over the texel's footprint.
#[derive(Clone)]
pub enum Material {
    Rgba(Rgba),
    MaterialSpec(MaterialSpec),
}

/// A material: the color at a surface point, given its normal and the sheet's density there (px per ft, so a pattern can keep its lines at least a texel wide).
pub type MaterialFn<'a> = Box<dyn Fn(&Vec3, &Vec3, f64) -> Material + 'a>;

/// A baked sheet, and notes on what may not look right in it (detail too fine for the sheet's px per ft, say).
#[derive(Clone)]
pub struct AtlasBake {
    pub image: Image,
    pub notes: Vec<String>,
}

#[derive(Clone, Default)]
pub struct HullPlatingMaterialOpts {
    pub panel_ft: Option<f64>,
    pub seed: Option<f64>,
    pub tone: Option<Rgba>,
}

pub struct BakeAtlasOpts<'a> {
    pub image_px: Option<f64>,
    pub material: MaterialFn<'a>,
    pub marks: Option<Vec<AtlasMark>>,
    pub padding_px: Option<f64>,
    pub margin_px: Option<f64>,
    pub translucent: Option<bool>,
}

// ------------------------------------------------------------------ packing

/// One island: faces of one mesh, their corners in feet on the chart's plane.
struct Island {
    mesh: usize,
    faces: Vec<u32>,
    /// Each face's corners, in the order of its triangles.
    uvs: Vec<Vec<Vec2>>,
    w: f64,
    h: f64,
    /// The angle in the chart that the world pattern's s axis (triplanar) runs along: turning by it squares the pattern.
    square: f64,
    x: f64,
    y: f64,
}

/// The convex hull of 2D points (monotone chain), counter-clockwise.
fn hull2(ps: &[Vec2]) -> Vec<Vec2> {
    let mut p = ps.to_vec();
    p.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    if p.len() < 3 {
        return p;
    }
    let cross_z = |o: &Vec2, a: &Vec2, b: &Vec2| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let half = |points: &mut dyn Iterator<Item = &Vec2>| {
        let mut out: Vec<Vec2> = vec![];
        for q in points {
            while out.len() >= 2 && cross_z(&out[out.len() - 2], &out[out.len() - 1], q) <= 0.0 {
                out.pop();
            }
            out.push(*q);
        }
        out.pop();
        out
    };
    let mut lo = half(&mut p.iter());
    lo.extend(half(&mut p.iter().rev()));
    lo
}

/// The share of its box an island must save before it's laid at a slant (patterns drawn on it then step).
const ORIENT_SAVING: f64 = 1.0 / 2.0;

/// The change of a pattern's coordinate `p` over the chart's two edges a and b, as [along x, along y].
fn gradient(d1: f64, d2: f64, [ax, ay, bx, by]: [f64; 4], det: f64) -> Vec2 {
    [(d1 * by - d2 * ay) / det, (d2 * ax - d1 * bx) / det]
}

/// The direction, in a face's chart (its layout `uvs`), along which the world pattern's s (triplanar) grows.
fn square_angle(m: &Mesh, face: u32, n: &Vec3, uvs: &[Vec2]) -> f64 {
    let pos = m.shape.pos.view();
    for (k, t) in pos.tris_of(m.tris(face)).enumerate() {
        let u = &uvs[3 * k..3 * k + 3];
        let s = t.map(|p| triplanar(p, n)[0]);
        let edges = [u[1][0] - u[0][0], u[1][1] - u[0][1], u[2][0] - u[0][0], u[2][1] - u[0][1]];
        let det = edges[0] * edges[3] - edges[2] * edges[1];
        if !(det.abs() > 1e-12) {
            continue;
        }
        let [sx, sy] = gradient(s[1] - s[0], s[2] - s[0], edges, det);
        if hypot2(sx, sy) > 1e-9 {
            return atan2(sy, sx);
        }
    }
    0.0
}

/// The box of points turned by the angle of `c` and `s`: [x0, y0, x1, y1].
fn turned_box<'p>(points: impl Iterator<Item = &'p Vec2>, c: f64, s: f64) -> [f64; 4] {
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for p in points {
        let (x, y) = (c * p[0] + s * p[1], -s * p[0] + c * p[1]);
        b = [js_min(b[0], x), js_min(b[1], y), js_max(b[2], x), js_max(b[3], y)];
    }
    b
}

/// Turns an island to the angle (one of its hull's edges) giving the smallest box, lying down, and moves it to 0.
fn orient(isl: &mut Island) {
    let points: Vec<Vec2> = isl.uvs.iter().flatten().copied().collect();
    let h = hull2(&points);
    let mut best = (f64::INFINITY, 0.0);
    let try_angle = |a: f64, best: &mut (f64, f64)| {
        let [x0, y0, x1, y1] = turned_box(h.iter(), cos(a), sin(a));
        let area = (x1 - x0) * (y1 - y0);
        if area < best.0 - 1e-9 {
            *best = (area, a);
        }
    };
    try_angle(isl.square, &mut best);
    let square = best;
    for (i, p) in h.iter().enumerate() {
        let q = &h[(i + 1) % h.len()];
        try_angle(atan2(q[1] - p[1], q[0] - p[0]), &mut best);
    }
    // The chart's own frame keeps a world pattern square to the texels (crisp lines); turn only to save half or more.
    if best.0 > square.0 * (1.0 - ORIENT_SAVING) {
        best = square;
    }
    let (mut c, mut s) = (cos(best.1), sin(best.1));
    let mut b = turned_box(points.iter(), c, s);
    if b[3] - b[1] > b[2] - b[0] {
        // A quarter turn more, so the island lies down: shelves then waste less.
        (c, s) = (-s, c);
        b = turned_box(points.iter(), c, s);
    }
    for p in isl.uvs.iter_mut().flatten() {
        let (x, y) = (c * p[0] + s * p[1], -s * p[0] + c * p[1]);
        *p = [x - b[0], y - b[1]];
    }
    isl.w = b[2] - b[0];
    isl.h = b[3] - b[1];
}

/// Shelf-packs the islands at `s` px per ft; true (with each island's place set) when they fit.
fn shelf_pack(islands: &mut [Island], order: &[usize], s: f64, size: f64, margin: f64) -> bool {
    let (mut x, mut y, mut shelf) = (0.0, 0.0, 0.0);
    for k in order {
        let isl = &mut islands[*k];
        let (w, h) = (isl.w * s + margin, isl.h * s + margin);
        if w > size {
            return false;
        }
        if x + w > size {
            y += shelf;
            x = 0.0;
            shelf = 0.0;
        }
        if y + h > size {
            return false;
        }
        isl.x = x + margin / 2.0;
        isl.y = y + margin / 2.0;
        x += w;
        shelf = js_max(shelf, h);
    }
    true
}

/// atlasUV(faces, { slot, imagePx?, marginPx? }): lays the faces out as islands packed onto one 0-1 sheet, every island
/// at one texel density (as many px per ft as fit), with `marginPx` (default 8, or a quarter of a sheet under 32 px)
/// between islands and half that from the sheet's edges (which wrap). The islands are the charts autoUV makes, at true
/// scale; each is turned to its smallest box. Faces are picked as autoUV picks them; each mapped face takes slot `slot`.
/// `imagePx` is the sheet's size (default 512; at most IMAGE_WRITE_LIMIT_PX, 2048). uvReport gives the px per ft.
#[derive(Clone)]
pub struct AtlasUV {
    pub sel: Vec<UvSelection>,
    pub opts: AtlasUVOpts,
}

impl Op for AtlasUV {
    fn label(&self) -> String {
        "Lay out atlas UVs".to_string()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (design, told) = atlas_uv(before.design(), &self.sel, &self.opts)?;
        Ok(Made::new(design, told))
    }
}

const LAY_OUT: &str = "can't lay out atlas UVs";

fn slot_refusal() -> SohError {
    SohError::new(format!("{LAY_OUT}: slot must be a palette slot, 0 to {}", PALETTE_SIZE - 1))
}

fn sheet_size(px: Option<f64>, what: &str) -> Result<f64, SohError> {
    let size = px.unwrap_or(ATLAS_IMAGE_PX);
    if is_int(size, 1.0, f64::from(IMAGE_WRITE_LIMIT_PX)) {
        return Ok(size);
    }
    Err(SohError::new(format!("{what}: imagePx must be a whole number of pixels from 1 to {IMAGE_WRITE_LIMIT_PX} ({IMAGE_LIMIT_WHY})")))
}

fn sheet_margin(px: Option<f64>, size: f64, what: &str) -> Result<f64, SohError> {
    let margin = px.unwrap_or_else(|| js_min(ATLAS_MARGIN_PX, margin_most(size)));
    if is_int(margin, 0.0, margin_most(size)) {
        return Ok(margin);
    }
    Err(SohError::new(format!("{what}: marginPx must be a whole number of pixels from 0 to {}", margin_most(size))))
}

/// `AtlasUV` on a design, for the edits that build on it.
pub fn atlas_uv(d: &Arc<Design>, sel: &[UvSelection], opts: &AtlasUVOpts) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    if usize::from(opts.slot) >= PALETTE_SIZE {
        return Err(slot_refusal());
    }
    let size = sheet_size(opts.image_px, LAY_OUT)?;
    let margin = sheet_margin(opts.margin_px, size, LAY_OUT)?;
    let meshes = resolve_selection(d, sel, LAY_OUT)?;
    let mut islands: Vec<Island> = vec![];
    for (mi, m) in meshes.iter().enumerate() {
        if m.picked.is_empty() {
            continue;
        }
        let items: Vec<LayoutChartsGiven> = m.picked.iter().map(|f| LayoutChartsGiven { face: MeshFace { mesh: m.faces.clone(), face: *f } }).collect();
        // At true scale: one repeat a foot, so the layout's units are feet.
        let laid = layout_charts(&items, 1.0, DEFAULT_CREASE_DEG, None);
        for chart in &laid.charts {
            let Some(first) = chart.first() else { continue };
            let faces: Vec<u32> = chart.iter().map(|k| m.picked[*k as usize]).collect();
            let uvs: Vec<Vec<Vec2>> = chart.iter().map(|k| laid.layout.get(k).map_or_else(Vec::new, |t| t.iter().flatten().copied().collect())).collect();
            let face = m.picked[*first as usize];
            let normal = m.geoms.get(&face).map_or([0.0; 3], |g| g.normal);
            let square = square_angle(&m.faces, face, &normal, &uvs[0]);
            islands.push(Island { mesh: mi, faces, uvs, w: 0.0, h: 0.0, square, x: 0.0, y: 0.0 });
        }
    }
    if islands.is_empty() {
        return write_mesh_faces(d, &[]).map(|r| (r.design, r.change));
    }
    islands.iter_mut().for_each(orient);
    let mut order: Vec<usize> = (0..islands.len()).collect();
    order.sort_by(|a, b| {
        let (a, b) = (&islands[*a], &islands[*b]);
        [b.h, b.w].partial_cmp(&[a.h, a.w]).unwrap_or(std::cmp::Ordering::Equal)
    });
    // The largest density that packs: no more than the sheet's area allows, found by halving.
    let area = islands.iter().fold(0.0, |a, i| a + js_max(i.w * i.h, 1e-12));
    let (mut lo, mut hi) = (0.0, ((size * size) / area).sqrt() * 1.01);
    let max_side = islands.iter().fold(f64::NEG_INFINITY, |a, i| js_max(a, js_max(i.w, i.h)));
    if max_side > 0.0 {
        hi = js_min(hi, (size - margin) / max_side);
    }
    if !(hi > 0.0) || !hi.is_finite() {
        return Err(SohError::new(format!("{LAY_OUT}: the faces have no size to lay out")));
    }
    if shelf_pack(&mut islands, &order, hi, size, margin) {
        lo = hi;
    } else {
        for _ in 0..40 {
            let mid = (lo + hi) / 2.0;
            if shelf_pack(&mut islands, &order, mid, size, margin) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
    }
    if !(lo > 0.0) || !shelf_pack(&mut islands, &order, lo, size, margin) {
        return Err(SohError::new(format!("{LAY_OUT}: the islands don't fit a {size} px sheet with {margin} px margins")));
    }
    let mut new: Vec<Vec<(u32, Vec<Vec2>)>> = vec![vec![]; meshes.len()];
    for isl in islands {
        let place = |p: Vec2| [fround((isl.x + p[0] * lo) / size), fround(1.0 - (isl.y + (isl.h - p[1]) * lo) / size)];
        new[isl.mesh].extend(isl.faces.iter().zip(isl.uvs).map(|(f, uvs)| (*f, uvs.into_iter().map(place).collect())));
    }
    let mut writes: Vec<MeshFaces> = vec![];
    for (m, new) in meshes.iter().zip(new) {
        if !new.is_empty() {
            writes.push(MeshFaces { part: m.part, state: m.state, faces: with_new_uvs(&m.faces, &new, Some(opts.slot))? });
        }
    }
    write_mesh_faces(d, &writes).map(|r| (r.design, r.change))
}

// ------------------------------------------------------------------ baking

/// Mark samples per texel, each way: a mark's edges take their coverage of the texel (antialiasing).
const MARK_SS: usize = 4;
/// A mark lands on surfaces facing within 60° of its normal.
const MARK_FACING: f64 = 0.5;

struct Mip {
    w: usize,
    h: usize,
    px: Vec<[f32; 4]>,
}

/// An image's mip levels (2×2 box averages, as GL builds them), premultiplied by alpha. Whoever samples an image makes
/// them once and keeps them for as long as it does.
pub struct Mips(Vec<Mip>);

/// A texel premultiplied by its alpha.
fn premultiplied(p: &[u8; 4]) -> [f32; 4] {
    let a = f64::from(p[3]) / 255.0;
    [(f64::from(p[0]) * a) as f32, (f64::from(p[1]) * a) as f32, (f64::from(p[2]) * a) as f32, f32::from(p[3])]
}

impl Mips {
    pub fn of(img: &Image) -> Mips {
        let mut all = vec![Mip { w: img.width as usize, h: img.height as usize, px: img.data.as_chunks::<4>().0.iter().map(premultiplied).collect() }];
        while let Some(p) = all.last().filter(|p| p.w > 1 || p.h > 1) {
            let (w, h) = ((p.w >> 1).max(1), (p.h >> 1).max(1));
            let mut px = Vec::with_capacity(w * h);
            for y in 0..h {
                let (y0, y1) = (y * 2, (y * 2 + 1).min(p.h - 1));
                for x in 0..w {
                    let (x0, x1) = (x * 2, (x * 2 + 1).min(p.w - 1));
                    let four = [&p.px[y0 * p.w + x0], &p.px[y0 * p.w + x1], &p.px[y1 * p.w + x0], &p.px[y1 * p.w + x1]];
                    px.push(std::array::from_fn(|k| (four.iter().fold(0.0, |s, c| s + f64::from(c[k])) / 4.0) as f32));
                }
            }
            all.push(Mip { w, h, px });
        }
        Mips(all)
    }
}

/// Adds `wt` × the color at (fx, fy) of a picture of `w` x `h` texels, given by their place row by row.
#[inline]
fn bilinear([w, h]: [usize; 2], texel: impl Fn(usize) -> [f32; 4], fx: f64, fy: f64, wrap: bool, wt: f64, out: &mut [f64; 4]) {
    let (u, v) = (fx * w as f64 - 0.5, fy * h as f64 - 0.5);
    let (x0, y0) = (u.floor(), v.floor());
    let (ax, ay) = (u - x0, v - y0);
    let (x0, y0, w, h) = (x0 as i64, y0 as i64, w as i64, h as i64);
    for k in 0..4 {
        let (mut x, mut y) = (x0.saturating_add(k & 1), y0.saturating_add(k >> 1));
        if wrap {
            (x, y) = (x.rem_euclid(w), y.rem_euclid(h));
        } else if x < 0 || y < 0 || x >= w || y >= h {
            continue;
        }
        let q = wt * (if k & 1 == 1 { ax } else { 1.0 - ax }) * (if k >> 1 == 1 { ay } else { 1.0 - ay });
        let p = texel((y * w + x) as usize);
        for c in 0..4 {
            out[c] += q * f64::from(p[c]);
        }
    }
}

/// sample_img at a ratio of 1, weight 1: it reads the picture at its own size only, so its four texels are taken from the
/// image itself and no level is made of it. For who samples a few places of a picture, or an island at a time.
pub fn sample_base(img: &Image, fx: f64, fy: f64, wrap: bool, out: &mut [f64; 4]) {
    let px = img.data.as_chunks::<4>().0;
    bilinear([img.width as usize, img.height as usize], |i| premultiplied(&px[i]), fx, fy, wrap, 1.0, out);
}

/// Adds `wt` × the premultiplied color of an image at (fx, fy) (fractions of its width and height from the top left) to
/// `out`: bilinear, trilinear between the mip levels for `ratio` image texels a sample. Repeats when `wrap`; else
/// transparent outside.
pub fn sample_img(img: &Mips, fx: f64, fy: f64, ratio: f64, wrap: bool, wt: f64, out: &mut [f64; 4]) {
    let ls = &img.0;
    let lod = if ratio > 1.0 { js_max(0.0, js_min(ls.len() as f64 - 1.0, log2(ratio))) } else { 0.0 };
    let l0 = lod.floor();
    let f = lod - l0;
    let mut bil = |m: &Mip, w: f64| bilinear([m.w, m.h], |i| m.px[i], fx, fy, wrap, w, out);
    let l0 = l0 as usize;
    bil(&ls[l0], wt * (1.0 - f));
    if f > 0.0 {
        bil(&ls[(l0 + 1).min(ls.len() - 1)], wt * f);
    }
}

/// sample_img for a sample covering `[rx, ry]` image texels across and up, its middle at `[fx, fy]`: when one way is
/// squeezed at least half as much again as the other, the mip is chosen for the less squeezed way and as many samples as
/// the squeeze takes are averaged along the other (anisotropic filtering), so neither way aliases or blurs for the
/// other's sake. `[du, dv]` is the sample's size in fractions of the image.
pub fn sample_fitted(img: &Mips, [fx, fy]: Vec2, [rx, ry]: Vec2, [du, dv]: Vec2, wt: f64, out: &mut [f64; 4]) {
    let (a, b) = (js_max(1.0, rx), js_max(1.0, ry));
    let n = js_round(js_max(a, b) / js_min(a, b));
    if n < 2.0 {
        return sample_img(img, fx, fy, rx, false, wt, out);
    }
    for k in 0..n as usize {
        let t = (k as f64 + 0.5) / n - 0.5;
        let (x, y) = if a > b { (fx + t * du, fy) } else { (fx, fy + t * dv) };
        sample_img(img, x, y, js_min(a, b), false, wt / n, out);
    }
}

/// Where a surface point falls on a world-scale pattern, in feet: [s, t], s across and t up, projected along the normal's dominant axis (the larger |component|) and read unmirrored from outside.
pub fn triplanar(p: &Vec3, n: &Vec3) -> Vec2 {
    let [ax, ay, az] = n.map(f64::abs);
    if ax >= ay && ax >= az {
        return [if n[0] >= 0.0 { p[1] } else { -p[1] }, p[2]];
    }
    if ay >= az {
        return [if n[1] >= 0.0 { -p[0] } else { p[0] }, p[2]];
    }
    [if n[2] >= 0.0 { p[0] } else { -p[0] }, p[1]]
}

/// A MaterialSpec's color at `p` (premultiplied), averaged over a texel's footprint at `px_per_ft`.
fn sample_spec(m: &MaterialSpec, mips: &Mips, p: &Vec3, n: &Vec3, px_per_ft: f64) -> [f64; 4] {
    let [s, t] = triplanar(p, n);
    let (w, h) = (f64::from(m.image.width), f64::from(m.image.height));
    let tile_h = (m.tile_ft * h) / w;
    let mut out = [0.0; 4];
    sample_img(mips, s / m.tile_ft, 1.0 - t / tile_h, w / m.tile_ft / px_per_ft, true, 1.0, &mut out);
    if let Some(tint) = &m.tint {
        let ta = tint.a.unwrap_or(255.0) / 255.0;
        for k in 0..3 {
            out[k] = (out[k] * tint.rgb[k] * ta) / 255.0;
        }
        out[3] *= ta;
    }
    out
}

fn check_color(c: &Rgba, what: &str) -> Result<(), SohError> {
    if c.rgb.iter().chain(&c.a).all(|x| x.is_finite()) { Ok(()) } else { Err(SohError::new(format!("{what} must hold finite numbers, 0 to 255"))) }
}

/// hullPlatingMaterial({ panelFt?, seed?, tone? }): hullPlating as a procedural material, drawn at each texel's world
/// position instead of resampled from an image, so it stays crisp at any px per ft: plates `panelFt` feet square (default
/// 4), every other row offset by half a plate, in layered shades of `tone`; bevelled seams, rivet rows at real size, the
/// odd recessed hatch, light weathering (./materials plating_pattern). Lines are at least a texel wide. Projected along
/// the face's dominant axis, as a MaterialSpec is, so plates line up across islands.
pub fn hull_plating_material(opts: &HullPlatingMaterialOpts) -> Result<MaterialFn<'static>, SohError> {
    let (panel_ft, seed) = (opts.panel_ft.unwrap_or(HULL_PLATING_PANEL_FT), opts.seed.unwrap_or(1.0).floor());
    let tone = opts.tone.unwrap_or(Rgba { rgb: [128.0, 132.0, 140.0], a: None });
    if !(panel_ft.is_finite() && panel_ft > 0.0) {
        return Err(SohError::new("hullPlatingMaterial: panelFt is feet above 0"));
    }
    if !seed.is_finite() {
        return Err(SohError::new("hullPlatingMaterial: seed is a number"));
    }
    check_color(&tone, "hullPlatingMaterial: tone")?;
    // Drawn by ./materials' plating pattern, the same one hullPlating's image is rendered from (four plates a repeat).
    let p = plating_pattern(&PlatingOptions { panel_ft: Some(panel_ft), panels: Some(4.0), seed: Some(seed), tone: Some(tone), ..PlatingOptions::default() })?;
    Ok(pattern_material(p))
}

/// One triangle in sheet pixels with its corners' world positions, the face's normal and its density.
struct BakeTri {
    x: [f64; 3],
    y: [f64; 3],
    p: [V3; 3],
    n: Vec3,
    px_per_ft: f64,
    /// Whether the world pattern's axes (triplanar s, t) run along the sheet's rows and columns here.
    aligned: bool,
}

/// Whether the world pattern's axes (triplanar s and t) run along the sheet's rows and columns on a triangle (x, y in
/// sheet pixels, p its corners): then a pattern drawn at the sheet's px per ft lands on whole texels, and is taken at each
/// texel's center; otherwise it is averaged over the texel.
fn pattern_aligned(x: &[f64; 3], y: &[f64; 3], p: &[V3; 3], n: &Vec3) -> bool {
    let st = p.map(|q| triplanar(&q, n));
    let edges = [x[1] - x[0], y[1] - y[0], x[2] - x[0], y[2] - y[0]];
    let det = edges[0] * edges[3] - edges[2] * edges[1];
    if !(det.abs() > 1e-12) {
        return true;
    }
    // d(s, t)/d(x, y) from the two edges.
    let [sx, sy] = gradient(st[1][0] - st[0][0], st[2][0] - st[0][0], edges, det);
    let [tx, ty] = gradient(st[1][1] - st[0][1], st[2][1] - st[0][1], edges, det);
    let (straight, turned) = (sy.abs() + tx.abs(), sx.abs() + ty.abs());
    js_min(straight, turned) <= 0.01 * js_max(straight, turned)
}

impl BakeTri {
    /// Barycentric weights of (px, py), or None when it has no area.
    fn bary(&self, px: f64, py: f64) -> Option<[f64; 3]> {
        let ([x0, x1, x2], [y0, y1, y2]) = (self.x, self.y);
        let den = (y1 - y2) * (x0 - x2) + (x2 - x1) * (y0 - y2);
        if !(den.abs() > 1e-12) {
            return None;
        }
        let a = ((y1 - y2) * (px - x2) + (x2 - x1) * (py - y2)) / den;
        let b = ((y2 - y0) * (px - x2) + (x0 - x2) * (py - y2)) / den;
        Some([a, b, 1.0 - a - b])
    }

    /// The surface point at a point of the sheet, the triangle's plane going on past its edges.
    fn at(&self, px: f64, py: f64) -> Vec3 {
        let b = self.bary(px, py).unwrap_or([f64::NAN; 3]);
        std::array::from_fn(|a| b[0] * self.p[0][a] + b[1] * self.p[1][a] + b[2] * self.p[2][a])
    }
}

/// The middles of a texel's samples, row by row.
fn samples(x: usize, y: usize) -> impl Iterator<Item = (f64, f64)> {
    let ss = MARK_SS as f64;
    (0..MARK_SS).flat_map(move |j| (0..MARK_SS).map(move |i| (x as f64 + (i as f64 + 0.5) / ss, y as f64 + (j as f64 + 0.5) / ss)))
}

/// A mark, ready to be laid.
struct Mark<'m> {
    mk: &'m AtlasMark,
    mips: Mips,
    n: Vec3,
    up: Vec3,
    right: Vec3,
    depth: f64,
}

impl Mark<'_> {
    fn new<'m>(mk: &'m AtlasMark, what: &str) -> Result<Mark<'m>, SohError> {
        for (v, name) in [(&mk.at, "at"), (&mk.up, "up"), (&mk.normal, "normal")] {
            if !v.iter().all(|x| x.is_finite()) {
                return Err(SohError::new(format!("{what}: {name} must be [x, y, z], three finite numbers")));
            }
        }
        if !mk.size_ft.iter().all(|x| x.is_finite() && *x > 0.0) {
            return Err(SohError::new(format!("{what}: sizeFt must be [width, height], feet above 0")));
        }
        let depth = mk.depth_ft.unwrap_or(ATLAS_MARK_DEPTH_FT);
        if !(depth.is_finite() && depth >= 0.0) {
            return Err(SohError::new(format!("{what}: depthFt must be feet, 0 or more")));
        }
        let unit = |a: &Vec3| unit_div_over(a, length(a), 0.0).unwrap_or([0.0; 3]);
        let n = unit(&mk.normal);
        let along = dot(&mk.up, &n);
        let up = unit(&sub(&mk.up, &n.map(|x| x * along)));
        if length(&n) == 0.0 || length(&up) == 0.0 {
            return Err(SohError::new(format!("{what}: normal and up must be non-zero and not parallel")));
        }
        let right = cross(&up, &n); // reads left to right seen from outside, looking along -normal
        Ok(Mark { mk, mips: Mips::of(&mk.image), n, up, right, depth })
    }
}

/// A material image met while baking: its mips, and where it is laid coarsest.
struct Seen {
    image: Arc<Image>,
    mips: Mips,
    tile_ft: f64,
    px_per_ft: f64,
}

struct Baker<'b> {
    size: usize,
    img: Image,
    /// Each texel's triangle, or -1.
    owner: Vec<i32>,
    tris: Vec<BakeTri>,
    marks: Vec<Mark<'b>>,
    material: &'b MaterialFn<'b>,
    translucent: bool,
    seen: Vec<Seen>,
}

const BAKE: &str = "can't bake the atlas";

impl Baker<'_> {
    /// The material's premultiplied color at p on triangle k, for a sample 1/ss of a texel across.
    fn shade_at(&mut self, p: &Vec3, k: usize, ss: f64) -> Result<[f64; 4], SohError> {
        let t = &self.tris[k];
        match (self.material)(p, &t.n, t.px_per_ft) {
            Material::MaterialSpec(m) => {
                let at = match self.seen.iter().position(|s| Arc::ptr_eq(&s.image, &m.image)) {
                    Some(at) => at,
                    None => {
                        self.seen.push(Seen { image: m.image.clone(), mips: Mips::of(&m.image), tile_ft: m.tile_ft, px_per_ft: t.px_per_ft });
                        self.seen.len() - 1
                    }
                };
                let s = &mut self.seen[at];
                if s.px_per_ft > t.px_per_ft {
                    (s.tile_ft, s.px_per_ft) = (m.tile_ft, t.px_per_ft);
                }
                Ok(sample_spec(&m, &s.mips, p, &t.n, t.px_per_ft * ss))
            }
            Material::Rgba(c) => {
                check_color(&c, "can't bake the atlas: the material's color")?;
                let alpha = c.a.unwrap_or(255.0);
                let a = alpha / 255.0;
                Ok([c.rgb[0] * a, c.rgb[1] * a, c.rgb[2] * a, alpha])
            }
        }
    }

    /// Paints texel (x, y) from triangle k, extended past its edges when (x, y) is outside it.
    fn paint(&mut self, x: usize, y: usize, k: usize) -> Result<(), SohError> {
        const ALL: f64 = (MARK_SS * MARK_SS) as f64;
        let p = self.tris[k].at(x as f64 + 0.5, y as f64 + 0.5);
        let mut rgba = [0.0; 4];
        if self.tris[k].aligned {
            rgba = self.shade_at(&p, k, 1.0)?;
        } else {
            // The pattern runs at a slant to the texels: average samples over the texel so its lines are antialiased.
            for (sx, sy) in samples(x, y) {
                let q = self.tris[k].at(sx, sy);
                let c = self.shade_at(&q, k, MARK_SS as f64)?;
                for ch in 0..4 {
                    rgba[ch] += c[ch] / ALL;
                }
            }
        }
        let t = &self.tris[k];
        for m in &self.marks {
            let c = dot(&t.n, &m.n);
            if c < MARK_FACING {
                continue;
            }
            let q0 = sub(&p, &m.mk.at);
            let [w, h] = m.mk.size_ft;
            // Quick reject: the texel's center is well clear of the mark.
            if dot(&q0, &m.right).abs() > w / 2.0 + 2.0 / t.px_per_ft || dot(&q0, &m.up).abs() > h / 2.0 + 2.0 / t.px_per_ft {
                continue;
            }
            let slope = js_max(0.0, 1.0 - c * c).sqrt() / c;
            let mut mc = [0.0; 4];
            // Image texels a sample covers each way: a mark's feet needn't have its image's shape.
            let fine = t.px_per_ft * MARK_SS as f64;
            let step = 1.0 / fine;
            let ratio = [f64::from(m.mk.image.width) / w / fine, f64::from(m.mk.image.height) / h / fine];
            for (sx, sy) in samples(x, y) {
                let q = sub(&t.at(sx, sy), &m.mk.at);
                let (across, up) = (dot(&q, &m.right), dot(&q, &m.up));
                let (fx, fy) = (across / w + 0.5, 0.5 - up / h);
                if fx < 0.0 || fy < 0.0 || fx >= 1.0 || fy >= 1.0 {
                    continue;
                }
                // In the mark's depth window: wider where the surface slopes away from the mark's plane.
                if dot(&q, &m.n).abs() > m.depth + hypot2(across, up) * slope {
                    continue;
                }
                sample_fitted(&m.mips, [fx, fy], ratio, [step / w, step / h], 1.0 / ALL, &mut mc);
            }
            let a = mc[3] / 255.0;
            for ch in 0..4 {
                rgba[ch] = mc[ch] + rgba[ch] * (1.0 - a);
            }
        }
        let i = y * self.size + x;
        let a = rgba[3];
        let level = |v: f64| js_max(0.0, js_min(255.0, js_round(v))) as u8;
        let px = &mut self.img.data[i * 4..i * 4 + 4];
        for ch in 0..3 {
            px[ch] = if a > 0.0 { level((rgba[ch] * 255.0) / a) } else { 0 };
        }
        px[3] = if self.translucent { level(a) } else { 255 };
        self.owner[i] = k as i32;
        Ok(())
    }
}

/// bakeAtlas(design, faces, { imagePx?, material, marks?, paddingPx?, marginPx?, translucent? }): paints the atlas sheet
/// for faces atlasUV laid out, and refuses faces that aren't one atlas (more than one slot, UVs outside 0-1, or islands
/// that overlap). Each texel whose center lies inside a face's triangle in UV space is traced to the surface point and
/// normal it covers and filled from `material` there: a color (taken at the texel's center; a procedural material such as
/// hull_plating_material), or a MaterialSpec, its image projected along the face's dominant axis at world scale and
/// averaged over the texel's footprint. `marks` are composited over it, antialiased (each texel takes its coverage). Each
/// island then grows by `paddingPx` rings (default 2, at most half `marginPx`, default 8), painted as the surface would
/// continue past its edge; the rest of the sheet takes the nearest island's color. The sheet is opaque (alpha 255) unless
/// `translucent` is set, when the material's alpha is kept. `imagePx` defaults to 512: an RGBA sheet of 512² decodes to
/// 1 MB, 2048² to 16 MB; an indexed one is a quarter of that. `notes` warns of detail that will come out under about 2 px
/// at the sheet's px per ft, with what to change.
pub fn bake_atlas(d: &Arc<Design>, sel: &[UvSelection], opts: &BakeAtlasOpts<'_>) -> Result<AtlasBake, SohError> {
    let refuse = |m: String| SohError::new(format!("{BAKE}: {m}"));
    let side = sheet_size(opts.image_px, BAKE)?;
    let margin = sheet_margin(opts.margin_px, side, BAKE)?;
    let half = (margin / 2.0).floor();
    let pad = opts.padding_px.unwrap_or_else(|| js_min(ATLAS_PADDING_PX, half));
    if !is_int(pad, 0.0, half) {
        return Err(refuse(format!("paddingPx must be a whole number of pixels from 0 to half marginPx ({half}), so islands' padding doesn't meet")));
    }
    let marks = opts.marks.iter().flatten().enumerate().map(|(i, mk)| Mark::new(mk, &format!("{BAKE}: mark {i}"))).collect::<Result<Vec<_>, _>>()?;
    let mut tris: Vec<BakeTri> = vec![];
    let mut slots: Vec<u8> = vec![];
    for m in resolve_selection(d, sel, BAKE)? {
        let pos = m.faces.shape.pos.view();
        for i in &m.picked {
            let slot = shown_slot(decode_face_attr(m.faces.attr(*i))?.tex_index);
            if !slots.contains(&slot) {
                slots.push(slot);
            }
            let n = m.geoms.get(i).map_or([0.0; 3], |g| g.normal);
            for t in m.faces.tris(*i) {
                let uv: [Vec2; 3] = std::array::from_fn(|k| m.faces.uv.at(3 * t + k as u32));
                if !uv.iter().flatten().all(|x| (-1e-6..=1.0 + 1e-6).contains(x)) {
                    return Err(refuse(format!("part {}'s face {i} has UVs outside 0 to 1, so it isn't on an atlas sheet; lay the faces out with atlasUV first", m.part)));
                }
                let (x, y, p) = (uv.map(|c| c[0] * side), uv.map(|c| (1.0 - c[1]) * side), pos.tri(t).map(|p| *p));
                let uv_area = ((x[1] - x[0]) * (y[2] - y[0]) - (x[2] - x[0]) * (y[1] - y[0])).abs() / 2.0;
                let w_area = length(&cross(&sub(&p[1], &p[0]), &sub(&p[2], &p[0]))) / 2.0;
                if !(uv_area > 0.0) || !(w_area > 0.0) {
                    continue;
                }
                tris.push(BakeTri { x, y, p, n, px_per_ft: (uv_area / w_area).sqrt(), aligned: pattern_aligned(&x, &y, &p, &n) });
            }
        }
    }
    if slots.len() > 1 {
        slots.sort_unstable();
        let list = slots.iter().map(u8::to_string).collect::<Vec<_>>().join(", ");
        return Err(refuse(format!("the faces use slots {list}; an atlas is one slot's sheet, so lay them out together with atlasUV")));
    }
    let size = side as usize;
    let mut b = Baker { size, img: Image::new(side, side, None)?, owner: vec![-1; size * size], tris, marks, material: &opts.material, translucent: opts.translucent == Some(true), seen: vec![] };
    let mut strict = vec![false; size * size];
    let min3 = |v: &[f64; 3]| js_max(0.0, js_min(js_min(v[0], v[1]), v[2]).floor()) as usize;
    let end3 = |v: &[f64; 3]| js_min(side - 1.0, js_max(js_max(v[0], v[1]), v[2]).ceil()) as usize + 1;
    for k in 0..b.tris.len() {
        let t = &b.tris[k];
        let (xs, ys) = (min3(&t.x)..end3(&t.x), min3(&t.y)..end3(&t.y));
        for y in ys {
            for x in xs.clone() {
                let Some(w) = b.tris[k].bary(x as f64 + 0.5, y as f64 + 0.5) else { continue };
                if w.iter().any(|w| *w < -1e-9) {
                    continue;
                }
                let i = y * size + x;
                if w.iter().all(|w| *w > 1e-6) {
                    if strict[i] {
                        return Err(refuse(format!("islands overlap on the sheet (at pixel {x}, {y}); lay the faces out together with atlasUV")));
                    }
                    strict[i] = true;
                }
                if b.owner[i] < 0 {
                    b.paint(x, y, k)?;
                }
            }
        }
    }
    // Padding: ring by ring, each empty texel beside a painted one is painted from that neighbor's triangle, extended.
    const N8: [[i64; 2]; 8] = [[-1, 0], [1, 0], [0, -1], [0, 1], [-1, -1], [1, -1], [-1, 1], [1, 1]];
    let n = size as i64;
    let owned = |owner: &[i32]| (0..owner.len()).filter(|i| owner[*i] >= 0).collect::<Vec<usize>>();
    let mut front = owned(&b.owner);
    let mut met = vec![false; size * size];
    for _ in 0..pad as usize {
        if front.is_empty() {
            break;
        }
        let mut next: Vec<(usize, usize)> = vec![];
        for i in front {
            let (x, y) = ((i % size) as i64, (i / size) as i64);
            for [dx, dy] in N8 {
                let (nx, ny) = (x + dx, y + dy);
                if nx < 0 || ny < 0 || nx >= n || ny >= n {
                    continue;
                }
                let ni = (ny * n + nx) as usize;
                if b.owner[ni] >= 0 || met[ni] {
                    continue;
                }
                met[ni] = true;
                next.push((ni, b.owner[i] as usize));
            }
        }
        for (ni, k) in &next {
            b.paint(ni % size, ni / size, *k)?;
        }
        front = next.into_iter().map(|x| x.0).collect();
    }
    // The rest: the mean color of the nearest island triangle's texels, opaque, so mipmaps at any level see only island
    // colors, and the sheet stays plain between islands (copying edge texels outward would streak lines and marks).
    let mut mean = vec![[0.0; 5]; b.tris.len()];
    for (o, px) in b.owner.iter().zip(b.img.data.as_chunks::<4>().0.iter()) {
        if *o >= 0 {
            let m = &mut mean[*o as usize];
            for ch in 0..4 {
                m[ch] += f64::from(px[ch]);
            }
            m[4] += 1.0;
        }
    }
    let mut q = owned(&b.owner);
    let mut near = std::mem::take(&mut b.owner);
    while !q.is_empty() {
        let mut nq = vec![];
        for i in q {
            let (x, y) = ((i % size) as i64, (i / size) as i64);
            for [dx, dy] in &N8[..4] {
                let ni = ((y + dy).rem_euclid(n) * n + (x + dx).rem_euclid(n)) as usize;
                if near[ni] >= 0 {
                    continue;
                }
                near[ni] = near[i];
                let m = &mean[near[i] as usize];
                for ch in 0..4 {
                    b.img.data[ni * 4 + ch] = js_round(m[ch] / m[4]) as u8;
                }
                nq.push(ni);
            }
        }
        q = nq;
    }
    // Notes: detail drawn 1-2 px wide in a material image that lands under 2 px of the sheet blurs or speckles.
    let mut notes = vec![];
    for s in &b.seen {
        let (w, tile, ppf) = (f64::from(s.image.width), s.tile_ft, s.px_per_ft);
        let feature_px = (2.0 * ppf * tile) / w;
        if feature_px >= 2.0 - 1e-9 {
            continue;
        }
        let (need, sheet) = ((w / ppf).ceil(), ((side * 2.0) / feature_px).ceil());
        let larger = if sheet <= f64::from(IMAGE_WRITE_LIMIT_PX) { format!("imagePx {}, ", to_js_string(sheet)) } else { String::new() };
        notes.push(format!(
            "a material image {} px across {} ft ({} px/ft) on a sheet of {} px/ft: its 1-2 px details (seams, rivets) come out under 2 px ({}) and blur or speckle. \
             Use tileFt {} or more, {larger}a smaller image, or a procedural material (hullPlatingMaterial) drawn at the sheet's own px/ft.",
            to_js_string(w), to_js_string(tile), to_fixed(w / tile, 1), to_fixed(ppf, 1), to_fixed(feature_px, 2), to_js_string(need)
        ));
    }
    for (i, m) in b.marks.iter().enumerate() {
        let ppf = b.tris.iter().filter(|t| dot(&t.n, &m.n) >= MARK_FACING).fold(f64::INFINITY, |a, t| js_min(a, t.px_per_ft));
        let h_px = m.mk.size_ft[1] * ppf;
        if h_px.is_finite() && h_px < 12.0 {
            notes.push(format!(
                "mark {i} is {} px tall on the sheet; lettering under about 12 px won't read. Make it taller than {} ft, or use a larger imagePx.",
                to_fixed(h_px, 1), to_fixed(12.0 / ppf, 1)
            ));
        }
    }
    Ok(AtlasBake { image: b.img, notes })
}

impl FromValue for AtlasUVOpts {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        let Value::Obj(m) = v else { return Err(SohError::new(format!("{LAY_OUT}: the options must be {{ slot, imagePx?, marginPx? }}"))) };
        let slot = option_number(m, "slot").filter(|s| is_int(*s, 0.0, PALETTE_SIZE as f64 - 1.0)).ok_or_else(slot_refusal)?;
        Ok(AtlasUVOpts { slot: slot as u8, image_px: option_number(m, "imagePx"), margin_px: option_number(m, "marginPx") })
    }
}
