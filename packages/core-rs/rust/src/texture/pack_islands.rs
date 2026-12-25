// SPDX-License-Identifier: MIT
//! Pack islands: a texture's UV islands laid again on its picture or sheet rect by MaxRects (Jylanki 2010, best short
//! side fit), pinned islands first as occupied rectangles, the rest largest first, each turned a quarter when that fits
//! better; every island on the planner's 8 px grid with a margin on every side (the sheet's edge too), so mip 3 never
//! mixes two islands. A picture too small for that takes a margin in proportion (small_gutter). Density is made even,
//! kept, or set. On authored pixels the look is kept (look.rs keep_look). A repeating texture is never packed: its
//! islands repeat across the faces.

// `!(x > 0)` refuses a NaN too, as the original does.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

pub(crate) use crate::texture::surface_state::option_sources;
use crate::checks::blueprint_v2::{compressed_size_check, CompressedSizeOptions};
use crate::checks::memory::{memory_breakdown, palette_image_bytes};
use crate::companion::surface::surface_of;
use crate::companion::surface_uv::{detail_of, DetailOfS};
use crate::companion::{Companion, SurfaceEntry, SurfaceTexture, Text, TextureSource, UvLayer};
use crate::format::design::Design;
use crate::format::errors::{guarded, SohError};
use crate::format::header::IMAGE_WRITE_LIMIT_PX;
use crate::format::parts::{PartId, StateId};
use crate::given::{plural, FacesOrAll, MeshFace, OneOrTwo, StateOrAll};
use crate::js::jsmath::{log2, pow};
use crate::js::jsnum::{fround, js_max, js_min, js_round, to_fixed, to_js_string};
use crate::js::json::string_value;
use crate::js::jsstr::cmp_utf16;
use crate::js::map::JsMap;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::args::{quoted, FromValue};
use crate::model::change::ChangeEvent;
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use crate::texture::atlas::{is_int, option_number, ATLAS_MARGIN_PX};
use crate::texture::atlas_sheet::{face_area_ft, relaid_own_texels, RelaidIsland};
use crate::texture::auto_density::thousands;
use crate::texture::image::{is_uniform, png_size};
use crate::texture::islands::{layer_selection, uv_islands};
use crate::texture::look::{has_authored_pixels, keep_look, FaceUvs, KeepLookO, KeepLookResult};
use crate::texture::planner::PLANNER_GUTTER_PX;
use crate::texture::surface_state::{faces_by_slot, has_image, in_rect, picture_of, slot_of_face, with_entry, write_faces, FaceAt, SurfaceSources, WriteFacesChange};
use crate::texture::uv::UvSelection;
use crate::vec3::{cross, length_hypot, sub, Vec2};
use crate::wire::Value;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::ops::Deref;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("packIslands", |a, _| {
        // The options are checked first.
        let opts = a.typed_or_default(1, "opts")?;
        Ok(Arc::new(PackIslands { target: a.typed(0, "target")?, opts }))
    });
}

const PACK: &str = "can't pack islands";

type Tri = [Vec2; 3];

// ------------------------------------------------------------------ MaxRects

/// One island to place, in px: its size and, for a pinned one, where it is (it never moves).
#[derive(Clone)]
pub struct IslandBox {
    pub id: String,
    pub w: f64,
    pub h: f64,
    pub pinned: Option<Rect>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

const G: f64 = PLANNER_GUTTER_PX;

fn up(x: f64, g: f64) -> f64 {
    (x / g - 1e-9).ceil() * g
}

/// The gutter of a picture whose shorter side is `side` px: an eighth of it, as a power of two so each mip level halves
/// it exactly, never under a texel. 64 px and up take the planner's full 8 px, clean to mip 3; a 32 px picture 4 (clean to
/// mip 2, where it is 8 texels wide, as a 64 px one is at mip 3), 16 px 2, and anything smaller 1.
pub fn small_gutter(side: f64) -> f64 {
    js_min(G, js_max(1.0, pow(2.0, log2(js_max(1.0, side) / 8.0).floor())))
}

impl Rect {
    fn contains(&self, b: &Rect) -> bool {
        b.x >= self.x && b.y >= self.y && b.x + b.w <= self.x + self.w && b.y + b.h <= self.y + self.h
    }

    fn overlaps(&self, b: &Rect) -> bool {
        self.x < b.x + b.w && b.x < self.x + self.w && self.y < b.y + b.h && b.y < self.y + self.h
    }

    fn whole(&self) -> bool {
        [self.x, self.y, self.w, self.h].iter().all(|v| v.fract() == 0.0)
    }
}

/// The free rectangles after `used` is taken from them (MaxRects' split), less those inside another.
fn split(free: &[Rect], used: &Rect) -> Vec<Rect> {
    // On whole numbers a piece never reaches past the rectangle it was cut from, so one that wasn't cut can't lie inside
    // a piece: only the pieces are looked at (and one of no size, as a sheet narrower than a grid step is, which goes).
    let whole = used.whole() && free.iter().all(Rect::whole);
    let mut out: Vec<(Rect, bool)> = Vec::with_capacity(free.len() + 4);
    for f in free {
        if !f.overlaps(used) {
            out.push((*f, !whole || !(f.w > 0.0 && f.h > 0.0)));
            continue;
        }
        let mut piece = |x: f64, y: f64, w: f64, h: f64| out.push((Rect { x, y, w, h }, true));
        if used.x > f.x {
            piece(f.x, f.y, used.x - f.x, f.h);
        }
        if used.x + used.w < f.x + f.w {
            piece(used.x + used.w, f.y, f.x + f.w - used.x - used.w, f.h);
        }
        if used.y > f.y {
            piece(f.x, f.y, f.w, used.y - f.y);
        }
        if used.y + used.h < f.y + f.h {
            piece(f.x, used.y + used.h, f.w, f.y + f.h - used.y - used.h);
        }
    }
    let keeps = |i: usize, r: &Rect| r.w > 0.0 && r.h > 0.0 && !out.iter().enumerate().any(|(j, (o, _))| j != i && o.contains(r) && (!r.contains(o) || j < i));
    out.iter().enumerate().filter(|(i, (r, look))| !look || keeps(*i, r)).map(|(_, (r, _))| *r).collect()
}

pub struct LayoutIslandsO<'a> {
    pub sheet: Vec2,
    pub margin_px: f64,
    pub rotate: bool,
    /// free_after_pinned's answer for the same boxes and sheet, when the caller has it.
    pub pinned_free: Option<&'a [Rect]>,
    /// PLANNER_GUTTER_PX when left out.
    pub grid_px: Option<f64>,
    pub to_edge: bool,
}

/// Where a box was put.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Spot {
    pub x: f64,
    pub y: f64,
    pub turned: bool,
}

#[derive(Clone)]
pub struct LayoutIslandsResult {
    /// Each box's place, in the order of the boxes; None for one that found no place.
    pub at: Vec<Option<Spot>>,
    pub fits: bool,
}

impl LayoutIslandsResult {
    /// The place of a box that was laid.
    pub fn spot(&self, k: usize) -> Spot {
        self.at[k].unwrap_or(Spot { x: 0.0, y: 0.0, turned: false })
    }
}

/// MaxRects, best short side fit (Jylanki 2010): the pinned boxes first, as they lie, each taking its rect and
/// `margin_px` round it as occupied; then the rest, largest first (by area, then longer side, then id), each where the
/// free rectangle it fits leaves the least on its shorter side (then its longer), turned 90 degrees when `rotate` and
/// that fits better. Every box is padded by `margin_px` on every side, the sheet's edge included, and lands on the
/// planner's grid (PLANNER_GUTTER_PX, or `grid_px`): its x and y are multiples of it. With `to_edge` the sheet's last part
/// of a grid step is used too (a 2047 px sheet packs 2047 px, not 2040). `fits` is false when a box found no place.
pub fn layout_islands(boxes: &[IslandBox], o: &LayoutIslandsO<'_>) -> LayoutIslandsResult {
    let (m, g) = (js_max(0.0, o.margin_px), o.grid_px.unwrap_or(G));
    let lead = up(m, g);
    let mut at: Vec<Option<Spot>> = boxes.iter().map(|b| b.pinned.map(|p| Spot { x: p.x, y: p.y, turned: false })).collect();
    let mut free = o.pinned_free.map_or_else(|| free_after_pinned(boxes, o.sheet, m, Some(g), o.to_edge), <[Rect]>::to_vec);
    let mut rest: Vec<usize> = (0..boxes.len()).filter(|k| boxes[*k].pinned.is_none()).collect();
    rest.sort_by(|a, b| {
        let (a, b) = (&boxes[*a], &boxes[*b]);
        let more = |x: f64, y: f64| y.partial_cmp(&x).unwrap_or(Ordering::Equal);
        more(a.w * a.h, b.w * b.h).then_with(|| more(js_max(a.w, a.h), js_max(b.w, b.h))).then_with(|| cmp_utf16(&a.id, &b.id))
    });
    let mut fits = true;
    for k in rest {
        let b = &boxes[k];
        // What a box needs, and what it takes: rounded up to the grid, less what the sheet's edge cuts off (only a free
        // rectangle at the edge is no multiple of the grid).
        let sizes = [(lead + b.w + m, lead + b.h + m, false), (lead + b.h + m, lead + b.w + m, true)];
        let sizes = &sizes[..if o.rotate && b.w != b.h { 2 } else { 1 }];
        let mut best: Option<(Rect, bool, f64, f64)> = None;
        for f in &free {
            for (nw, nh, turned) in sizes {
                if *nw > f.w + 1e-9 || *nh > f.h + 1e-9 {
                    continue;
                }
                let (w, h) = (js_min(f.w, lead + up(nw - lead, g)), js_min(f.h, lead + up(nh - lead, g)));
                let (s, l) = (js_min(f.w - w, f.h - h), js_max(f.w - w, f.h - h));
                let better = best.as_ref().is_none_or(|(r, _, bs, bl)| s < *bs || s == *bs && (l < *bl || l == *bl && (f.y < r.y || f.y == r.y && f.x < r.x)));
                if better {
                    best = Some((Rect { x: f.x, y: f.y, w, h }, *turned, s, l));
                }
            }
        }
        let Some((r, turned, ..)) = best else {
            fits = false;
            continue;
        };
        free = split(&free, &r);
        at[k] = Some(Spot { x: r.x + lead, y: r.y + lead, turned });
    }
    LayoutIslandsResult { at, fits }
}

/// The free rectangles of a `sheet` once the pinned boxes of `boxes` (grown by the margin) are taken out: layout_islands'
/// start, the same for every try of one placement, so it is worked out once. (`grid_px` is PLANNER_GUTTER_PX when left
/// out.)
pub fn free_after_pinned(boxes: &[IslandBox], sheet: Vec2, margin_px: f64, grid_px: Option<f64>, to_edge: bool) -> Vec<Rect> {
    let g = grid_px.unwrap_or(G);
    let [w, h] = if to_edge { sheet } else { sheet.map(|s| (s / g).floor() * g) };
    let m = js_max(0.0, margin_px);
    let mut free = vec![Rect { x: 0.0, y: 0.0, w, h }];
    for p in boxes.iter().filter_map(|b| b.pinned.as_ref()) {
        let (x, y) = (js_max(0.0, ((p.x - m) / g).floor() * g), js_max(0.0, ((p.y - m) / g).floor() * g));
        free = split(&free, &Rect { x, y, w: up(p.x + p.w + m, g) - x, h: up(p.y + p.h + m, g) - y });
    }
    free
}

// ------------------------------------------------------------------ where a face's texture lies

/// A texture of a list, held by its place there.
#[derive(Clone)]
pub struct Listed {
    list: Arc<Vec<SurfaceTexture>>,
    at: usize,
}

impl Listed {
    /// The texture of a list with this id.
    pub fn by_id(entry: &SurfaceEntry, id: &Text) -> Option<Listed> {
        let at = entry.textures.iter().position(|t| t.id == *id)?;
        Some(Listed { list: entry.textures.clone(), at })
    }
}

impl Deref for Listed {
    type Target = SurfaceTexture;

    fn deref(&self) -> &SurfaceTexture {
        &self.list[self.at]
    }
}

/// A texture's region: its slot, its rect on a sheet (or the whole image), and the image's size.
#[derive(Clone)]
pub struct Region {
    pub t: Listed,
    pub slot: u8,
    pub rect: Option<[f64; 4]>,
    /// The slot image's size.
    pub sw: f64,
    pub sh: f64,
    /// The region's size in px.
    pub w: f64,
    pub h: f64,
    /// The texture is the only one on its slot, whole: the game repeats a slot's image, so it tiles truly (owner's R29 ruling).
    pub alone: bool,
}

/// The texture of the list the face at `at` shows, and its region; None when its slot holds no image or no texture of the
/// list is placed there.
pub fn region_of(d: &Arc<Design>, entry: &Arc<SurfaceEntry>, at: &FaceAt) -> Result<Option<Region>, SohError> {
    let slot = slot_of_face((&at.f.mesh, at.f.face))?;
    let Some(image) = d.head.header.slots.get(usize::from(slot)).filter(|s| has_image(s)).and_then(|s| s.image.as_ref()) else { return Ok(None) };
    let [sw, sh] = png_size(&image.png.bytes)?;
    let mut whole = None;
    let mut on = 0;
    for (i, t) in entry.textures.iter().enumerate() {
        let Some(place) = t.place.as_ref().filter(|p| p.slot == u16::from(slot)) else { continue };
        on += 1;
        if let Some(rect) = place.rect.map(|r| r.map(f64::from)) {
            if in_rect(at, &rect, sw, sh) {
                return Ok(Some(Region { t: Listed { list: entry.textures.clone(), at: i }, slot, rect: Some(rect), sw, sh, w: rect[2], h: rect[3], alone: false }));
            }
        } else {
            whole = whole.or(Some(i));
        }
    }
    Ok(whole.map(|i| Region { t: Listed { list: entry.textures.clone(), at: i }, slot, rect: None, sw, sh, w: sw, h: sh, alone: on == 1 }))
}

/// UVs as stored taken to region px (x right, y down from the region's top).
pub fn to_px(r: &Region) -> impl Fn(&Vec2) -> Vec2 + Copy + 'static {
    let (sw, sh, [x, y, ..]) = (r.sw, r.sh, r.rect.unwrap_or([0.0; 4]));
    move |p| [p[0] * sw - x, (1.0 - p[1]) * sh - y]
}

/// to_px's other way.
pub fn from_px(r: &Region) -> impl Fn(&Vec2) -> Vec2 + Copy + 'static {
    let (sw, sh, rect) = (r.sw, r.sh, r.rect);
    move |p| match rect {
        Some([x, y, ..]) => [(p[0] + x) / sw, 1.0 - (p[1] + y) / sh],
        None => [p[0] / sw, 1.0 - p[1] / sh],
    }
}

// ------------------------------------------------------------------ a picture is never tiled (R29)

/// A Picture on a shared sheet is never tiled; one alone on its own slot may run past its edge and repeat (held_inside).
/// Every edit that could carry a picture's UVs past its edge goes through the helpers below, so turning this off lifts
/// the rule in one place. Unwrap and Pack islands keep a picture's islands inside its region by packing (place_in_region)
/// whatever it is.
pub const PICTURE_NEVER_TILED: bool = true;

/// Whether a picture's UVs must stay inside region `r` (the one switch for R29): a picture alone on its own slot may run
/// past its edge, since the game repeats a whole slot image and so tiles it truly; a picture on a shared sheet stops at
/// its rect, past which lie other pictures' pixels.
pub fn held_inside(r: &Region) -> bool {
    PICTURE_NEVER_TILED && !r.alone
}

/// The note an edit gives when a picture alone on its slot now runs past its edge (and repeats there).
pub fn repeats_note(name: &str) -> String {
    format!("{name} now repeats past its edge: it is alone on its slot, so the game tiles it there.")
}

/// Region `r`'s bounds in UV as stored: [u0, v0, u1, v1] (the picture's 0-1, or its rect on its sheet).
pub fn picture_bounds(r: &Region) -> [f64; 4] {
    let back = from_px(r);
    let (a, b) = (back(&[0.0, r.h]), back(&[r.w, 0.0]));
    [js_min(a[0], b[0]), js_min(a[1], b[1]), js_max(a[0], b[0]), js_max(a[1], b[1])]
}

/// How far past a picture's bounds a UV may lie and still count as inside: what the game's floats round to.
const EDGE_SLACK: f64 = 1e-6;

/// Whether every UV of `uvs` lies within `b` ([u0, v0, u1, v1]).
pub fn inside_bounds(b: &[f64; 4], uvs: &[[Vec2; 3]]) -> bool {
    uvs.iter().flatten().all(|p| p[0] >= b[0] - EDGE_SLACK && p[0] <= b[2] + EDGE_SLACK && p[1] >= b[1] - EDGE_SLACK && p[1] <= b[3] + EDGE_SLACK)
}

/// The share t (0 to 1) of a move to make so that `at(t)` (the UVs moved by that share of it) stays within `b`: 1 when
/// the whole move does, else the most that does, found by halving (40 steps). A move whose start is already outside
/// isn't held back (it was tiled before the edit).
pub fn share_inside(b: &[f64; 4], at: &mut dyn FnMut(f64) -> Vec<[Vec2; 3]>) -> f64 {
    if !PICTURE_NEVER_TILED || inside_bounds(b, &at(1.0)) || !inside_bounds(b, &at(0.0)) {
        return 1.0;
    }
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..40 {
        let mid = (lo + hi) / 2.0;
        if inside_bounds(b, &at(mid)) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

#[derive(Clone)]
pub struct FitInsideResult {
    pub uvs: Vec<[Vec2; 3]>,
    pub fitted: bool,
}

/// `uvs` fitted inside `b`: as they are when they fit; else moved, and scaled about their middle when larger than `b`,
/// so their bounds lie inside. `fitted` says whether anything changed.
pub fn fit_inside(b: &[f64; 4], uvs: &[[Vec2; 3]]) -> FitInsideResult {
    if !PICTURE_NEVER_TILED || inside_bounds(b, uvs) {
        return FitInsideResult { uvs: uvs.to_vec(), fitted: false };
    }
    let [u0, v0, u1, v1] = extent_of(uvs.iter().flatten().copied());
    let k = js_min(js_min(1.0, (b[2] - b[0]) / js_max(1e-12, u1 - u0)), (b[3] - b[1]) / js_max(1e-12, v1 - v0));
    let (cu, cv) = ((u0 + u1) / 2.0, (v0 + v1) / 2.0);
    let (hw, hh) = (((u1 - u0) * k) / 2.0, ((v1 - v0) * k) / 2.0);
    let (nu, nv) = (js_min(js_max(cu, b[0] + hw), b[2] - hw), js_min(js_max(cv, b[1] + hh), b[3] - hh));
    FitInsideResult { uvs: uvs.iter().map(|t| t.map(|p| [nu + (p[0] - cu) * k, nv + (p[1] - cv) * k])).collect(), fitted: true }
}

/// The least x and y and the greatest of some points; infinities the wrong way round for none.
pub(crate) fn extent_of(points: impl Iterator<Item = Vec2>) -> [f64; 4] {
    points.fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, p| [js_min(b[0], p[0]), js_min(b[1], p[1]), js_max(b[2], p[0]), js_max(b[3], p[1])])
}

// ------------------------------------------------------------------ faces and their UVs

/// A face's triangles' UVs, as stored.
pub(crate) fn uvs_of(f: &MeshFace) -> impl ExactSizeIterator<Item = [Vec2; 3]> + '_ {
    f.mesh.tris(f.face).map(|t| std::array::from_fn(|k| f.mesh.uv.at(3 * t + k as u32)))
}

/// How many triangles a face has.
pub(crate) fn tris_len(x: &FaceAt) -> usize {
    x.f.mesh.tris(x.f.face).len()
}

/// The faces as a mesh of their own, in their order.
pub(crate) fn mesh_of<'a>(faces: impl Iterator<Item = &'a MeshFace> + Clone) -> Arc<Mesh> {
    let tris = faces.clone().map(|f| f.mesh.tris(f.face).len()).sum();
    let mut b = MeshBuilder::new(tris, faces.clone().count());
    for f in faces {
        b.copy_face(&f.mesh, f.face);
    }
    b.finish(None)
}

/// What names a face of a design: its part, its state, its number.
pub(crate) type FaceKey = (PartId, Option<StateId>, u32);

pub(crate) fn face_key(x: &FaceAt) -> FaceKey {
    (x.part, x.state, x.face)
}

/// Faces mesh by mesh (a part, a state), in the order the meshes are first met.
pub(crate) fn by_mesh<'a>(faces: impl IntoIterator<Item = &'a FaceAt>) -> Vec<Vec<&'a FaceAt>> {
    let mut m: JsMap<(PartId, Option<StateId>), Vec<&FaceAt>> = JsMap::new();
    for x in faces {
        m.get_or_set((x.part, x.state), Vec::new).push(x);
    }
    m.into_entries().map(|e| e.1).collect()
}

/// The changes that write triangles `uvs` (all the faces' end to end) on `at`, on slot `slot` when given.
pub(crate) fn uv_changes<'a>(at: &'a [FaceAt], uvs: &'a [Tri], slot: Option<u8>) -> impl Iterator<Item = WriteFacesChange> + 'a {
    let mut from = 0;
    at.iter().map(move |x| {
        let n = tris_len(x);
        from += n;
        WriteFacesChange { at: x.clone(), slot, uvs: Some(uvs[from - n..from].as_flattened().to_vec()) }
    })
}

/// The area of a triangle in a plane.
pub(crate) fn tri_area(p: &Vec2, q: &Vec2, s: &Vec2) -> f64 {
    ((q[0] - p[0]) * (s[1] - p[1]) - (s[0] - p[0]) * (q[1] - p[1])).abs() / 2.0
}

/// An island to lay: its faces (where they are) and their UVs, as stored: every face's triangles, end to end.
#[derive(Clone)]
pub struct Laying {
    pub id: String,
    pub at: Vec<FaceAt>,
    pub uvs: Vec<[Vec2; 3]>,
    pub pinned: bool,
}

#[derive(Clone, Copy)]
pub struct PlaceInRegionO<'a> {
    pub rotate: bool,
    pub shrink: bool,
    pub what: &'a str,
}

#[derive(Clone)]
pub struct PlaceInRegionResult {
    pub uvs: Vec<Vec<[Vec2; 3]>>,
    pub moved: usize,
    pub fit: f64,
    pub which: Vec<bool>,
}

/// Whether a refusal is place_in_region's own.
fn dont_fit(e: &SohError) -> bool {
    e.message.contains("don't fit")
}

/// Islands placed in region `r` by layout_islands: each scaled by its number of `scales` about its own corner, turned a
/// quarter when that fits better, at its place; pinned ones as they lie. When they don't fit at `shrink` true they are all
/// scaled down together, by 5% at a time, until they do (at most 60 tries); with `shrink` false that refuses. Islands that
/// don't fit at their size with the full 8 px margins are laid again using the picture to its very edge and, on one under
/// 64 px, with a margin in proportion (small_gutter; a thinner one, to a texel, when that holds too few), and that layout
/// is taken when it scales them down less. One island on a picture too small for any margin is laid with none: there is
/// no neighbor to bleed. Answers each island's new UVs (as stored) and whether it moved.
pub fn place_in_region(r: &Region, islands: &[Laying], scales: &[f64], o: &PlaceInRegionO<'_>) -> Result<PlaceInRegionResult, SohError> {
    let (px, back) = (to_px(r), from_px(r));
    let extents: Vec<[f64; 4]> = islands.iter().map(|isl| extent_of(isl.uvs.iter().flatten().map(px))).collect();
    let sized = |k: usize, s: f64| {
        let [x0, y0, x1, y1] = extents[k];
        [(x1 - x0) * s, (y1 - y0) * s]
    };
    let whole = |v: f64| js_max(1.0, (v - 1e-9).ceil());
    // The fit is 0.95 to a power n (0 to 60): the largest that fits is found by halving the range of n, after 1 and the
    // smallest are tried, so a refusal comes after two layouts and a fit after about eight. The pinned boxes' free space
    // is worked out once.
    let boxes_at = |fit: f64| -> Vec<IslandBox> {
        let one = |(k, isl): (usize, &Laying)| {
            let [w, h] = sized(k, if isl.pinned { 1.0 } else { scales[k] * fit });
            let pinned = isl.pinned.then(|| Rect { x: extents[k][0].floor(), y: extents[k][1].floor(), w: w.ceil(), h: h.ceil() });
            IslandBox { id: k.to_string(), w: whole(w), h: whole(h), pinned }
        };
        islands.iter().enumerate().map(one).collect()
    };
    let at_size = boxes_at(1.0);
    /// The least n up to `most` at which the islands fit, with its layout: 0 first, then `most`, then by halving.
    type Found = Option<(i32, LayoutIslandsResult)>;
    let search = |margin_px: f64, grid_px: f64, to_edge: bool, most: i32| -> Found {
        let sheet = [r.w, r.h];
        let free = free_after_pinned(&at_size, sheet, margin_px, Some(grid_px), to_edge);
        let lay_o = LayoutIslandsO { sheet, margin_px, rotate: o.rotate, pinned_free: Some(&free), grid_px: Some(grid_px), to_edge };
        let try_at = |n: i32| layout_islands(&boxes_at(pow(0.95, f64::from(n))), &lay_o);
        let first = try_at(0);
        if first.fits {
            return Some((0, first));
        }
        if !o.shrink || most < 1 {
            return None;
        }
        let mut lay = try_at(most);
        if !lay.fits {
            return None;
        }
        let (mut lo, mut hi) = (0, most);
        while hi - lo > 1 {
            let mid = (lo + hi) >> 1;
            let t = try_at(mid);
            if t.fits {
                hi = mid;
                lay = t;
            } else {
                lo = mid;
            }
        }
        Some((hi, lay))
    };
    let mut found = search(ATLAS_MARGIN_PX, G, false, 60);
    if found.as_ref().is_none_or(|f| f.0 != 0) {
        let small = small_gutter(js_min(r.w, r.h));
        if small < G || r.w % G != 0.0 || r.h % G != 0.0 {
            let most = found.as_ref().map_or(60, |f| f.0 - 1);
            found = search(small, small, true, most).or(found);
        }
        // A small picture with more islands than its gutters leave room for takes thinner ones, to a texel, before refusing.
        if small < G {
            let mut g = small / 2.0;
            while found.is_none() && g >= 1.0 {
                found = search(g, g, true, 60);
                g /= 2.0;
            }
        }
        if found.is_none() && islands.len() == 1 && !islands[0].pinned {
            found = search(0.0, 1.0, true, 60);
        }
    }
    let Some((n, lay)) = found else {
        let size = format!("{}: the islands of {} don't fit its {} x {} px picture", o.what, r.t.name, to_js_string(r.w), to_js_string(r.h));
        return Err(SohError::new(if o.shrink {
            format!("{size} even scaled down. Nothing was changed.")
        } else {
            format!("{size} at that density. Nothing was changed. Pack with density 'uniform', or a lower density.")
        }));
    };
    let fit = pow(0.95, f64::from(n));
    let mut which = vec![false; islands.len()];
    let place = |(k, isl): (usize, &Laying)| {
        if isl.pinned {
            return isl.uvs.clone();
        }
        let s = scales[k] * fit;
        let ([x0, y0, ..], [w, _], p) = (extents[k], sized(k, s), lay.spot(k));
        let out: Vec<Tri> = isl
            .uvs
            .iter()
            .map(|t| {
                t.map(|q| {
                    let q = px(&q);
                    let (x, y) = ((q[0] - x0) * s, (q[1] - y0) * s);
                    // A quarter turn, counterclockwise as seen in UV (v up): in px (y down) x' = y, y' = w - x.
                    back(&if p.turned { [p.x + y, p.y + (w - x)] } else { [p.x + x, p.y + y] })
                })
            })
            .collect();
        which[k] = out != isl.uvs;
        out
    };
    let uvs = islands.iter().enumerate().map(place).collect();
    Ok(PlaceInRegionResult { uvs, moved: which.iter().filter(|w| **w).count(), fit, which })
}

/// The least share of the fit an empty region would give that fixed space (pinned islands, the texture's other faces)
/// may squeeze moved islands to; below it they take texels of their own (Unwrap, Pack) or Pack refuses with the look
/// not kept. fit_pinned's least scale about a pin too: one threshold for "fixed space costs too much".
pub const FIT_PINNED_MIN: f64 = 0.5;

/// Whether placing `islands` (pinned ones fixed) in region `r` at `fit` (place_in_region's) squeezed the moved ones below
/// FIT_PINNED_MIN of the fit they get alone on an empty region: that fit, or None when they weren't squeezed (or don't
/// fit even alone, so fixed space isn't what costs).
pub fn squeezed_by_fixed(r: &Region, islands: &[Laying], scales: &[f64], fit: f64, rotate: bool, what: &str) -> Result<Option<f64>, SohError> {
    if fit >= FIT_PINNED_MIN {
        return Ok(None);
    }
    let (free, scales): (Vec<Laying>, Vec<f64>) = islands.iter().zip(scales).filter(|(x, _)| !x.pinned).map(|(x, s)| (x.clone(), *s)).unzip();
    if free.is_empty() {
        return Ok(None);
    }
    let empty = match place_in_region(r, &free, &scales, &PlaceInRegionO { rotate, shrink: true, what }) {
        Ok(p) => p.fit,
        Err(e) if dont_fit(&e) => return Ok(None),
        Err(e) => return Err(e),
    };
    Ok((fit / empty < FIT_PINNED_MIN).then_some(empty))
}

/// Whether a triangle holds a point, its edges included; one with no area holds none.
fn holds([a, b, c]: &Tri, x: f64, y: f64) -> bool {
    let d1 = (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0]);
    let d2 = (c[0] - b[0]) * (y - b[1]) - (c[1] - b[1]) * (x - b[0]);
    let d3 = (a[0] - c[0]) * (y - c[1]) - (a[1] - c[1]) * (x - c[0]);
    let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    if area.abs() < 1e-12 {
        return false;
    }
    let e = 1e-9 * area.abs();
    if area > 0.0 { d1 >= -e && d2 >= -e && d3 >= -e } else { d1 <= e && d2 <= e && d3 <= e }
}

/// The texels of the box [x0, y0, x1, y1] (both ends in it) whose centers one of `tris` holds, each given once a triangle,
/// until `f` says to stop. Only the texels round each triangle are looked at.
pub(crate) fn centers_held(tris: &[Tri], [x0, y0, x1, y1]: [f64; 4], f: &mut dyn FnMut(usize) -> bool) -> bool {
    let w = (x1 - x0) as usize + 1;
    for t in tris {
        let [ax, ay, bx, by] = extent_of(t.iter().copied());
        let (mut y, to) = (js_max(y0, ay.floor() - 1.0), [js_min(x1, bx.ceil() + 1.0), js_min(y1, by.ceil() + 1.0)]);
        while y <= to[1] {
            let mut x = js_max(x0, ax.floor() - 1.0);
            while x <= to[0] {
                if holds(t, x + 0.5, y + 0.5) && f((y - y0) as usize * w + (x - x0) as usize) {
                    return true;
                }
                x += 1.0;
            }
            y += 1.0;
        }
    }
    false
}

/// The islands of `islands` that share texels in region `r` (one shows a texel center another shows too), in groups
/// of indices, each ascending, groups in order of their first: a sign laid twice over one picture, mirrored halves, a
/// trim repeated. Pack lays each group as one block so they stay stacked (as Blender's Pack "merge overlapping"). Boxes
/// first (sorted on x), then the texel centers inside the two boxes' overlap.
pub fn stacked_groups(r: &Region, islands: &[&[[Vec2; 3]]]) -> Vec<Vec<usize>> {
    let px = to_px(r);
    let tris: Vec<Vec<Tri>> = islands.iter().map(|isl| isl.iter().map(|t| [px(&t[0]), px(&t[1]), px(&t[2])]).collect()).collect();
    let boxes: Vec<[f64; 4]> = tris.iter().map(|ts| extent_of(ts.iter().flatten().copied())).collect();
    let mut parent: Vec<usize> = (0..islands.len()).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let mut order: Vec<usize> = (0..islands.len()).filter(|i| boxes[*i][0] <= boxes[*i][2]).collect();
    order.sort_by(|a, b| boxes[*a][0].partial_cmp(&boxes[*b][0]).unwrap_or(Ordering::Equal));
    let mut seen: Vec<bool> = vec![];
    for (oi, i) in order.iter().copied().enumerate() {
        let a = boxes[i];
        for j in order[oi + 1..].iter().copied() {
            let b = boxes[j];
            if b[0] > a[2] {
                break;
            }
            if b[1] > a[3] || a[1] > b[3] || root(&mut parent, i) == root(&mut parent, j) {
                continue;
            }
            // Texel centers in the boxes' overlap that a triangle of each holds.
            let over = [(js_max(a[0], b[0]) - 0.5).ceil(), (js_max(a[1], b[1]) - 0.5).ceil(), (js_min(a[2], b[2]) - 0.5).floor(), (js_min(a[3], b[3]) - 0.5).floor()];
            if !(over[2] >= over[0] && over[3] >= over[1]) {
                continue;
            }
            seen.clear();
            seen.resize(((over[2] - over[0] + 1.0) * (over[3] - over[1] + 1.0)) as usize, false);
            centers_held(&tris[i], over, &mut |k| {
                seen[k] = true;
                false
            });
            if centers_held(&tris[j], over, &mut |k| seen[k]) {
                let (to, from) = (root(&mut parent, i), root(&mut parent, j));
                parent[from] = to;
            }
        }
    }
    let mut groups: JsMap<usize, Vec<usize>> = JsMap::new();
    for i in 0..islands.len() {
        groups.get_or_set(root(&mut parent, i), Vec::new).push(i);
    }
    groups.into_entries().map(|e| e.1).collect()
}

// ------------------------------------------------------------------ packIslands

/// What Pack islands did to a texture: its density spread, waste before and after, its sheet, its bytes, islands moved and pinned.
#[derive(Clone)]
pub struct IslandPackReport {
    pub px_per_ft: Option<IslandPackReportPxPerFt>,
    pub waste: IslandPackReportWaste,
    pub sheet_px: Vec2,
    pub decoded_bytes: f64,
    pub moved: usize,
    pub pinned: usize,
}

#[derive(Clone)]
pub struct IslandPackReportPxPerFt {
    pub min: f64,
    pub median: f64,
    pub max: f64,
}

#[derive(Clone)]
pub struct IslandPackReportWaste {
    pub before: f64,
    pub after: f64,
}

#[derive(Clone, Default)]
pub struct PackIslandsOptions {
    /// 'uniform' (the default: every island at one px per foot, the most that fits), 'keep' (only moved) or a px per foot; each island's Detail weight scales the one density.
    pub density: Option<PackIslandsOptionsDensity>,
    /// Turn islands a quarter where that fits better: true by default.
    pub rotate: Option<bool>,
    /// A new size for a texture with a slot of its own (1 to 2048 px): one number is its longer side, the other following its shape, or [width, height] as given; its picture is scaled to it first.
    pub sheet_px: Option<OneOrTwo>,
    /// Keep the look on authored pixels (true by default there); false moves the UVs over the fixed image.
    pub keep_look: Option<bool>,
    /// Islands that share texels: 'keep' (the default) lays each such group as one block, so they stay stacked and show what they showed; 'separate' lays every island on its own.
    pub overlaps: Option<PackIslandsOptionsOverlaps>,
    pub sources: Option<SurfaceSources>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum PackIslandsOptionsDensity {
    Uniform,
    Keep,
    Number(f64),
}

named! {
    pub enum PackIslandsOptionsOverlaps {
        Keep = "keep",
        Separate = "separate",
    }
}

fn median(xs: &[f64]) -> f64 {
    let mut s = xs.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    let m = s.len() >> 1;
    if s.len() % 2 == 1 { s[m] } else { (s[m - 1] + s[m]) / 2.0 }
}

/// The least of some numbers, their median and the greatest; None for none.
fn spread(xs: &[f64]) -> Option<IslandPackReportPxPerFt> {
    let least = |f: fn(f64, f64) -> f64, from: f64| xs.iter().fold(from, |a, x| f(a, *x));
    (!xs.is_empty()).then(|| IslandPackReportPxPerFt { min: least(js_min, f64::INFINITY), median: median(xs), max: least(js_max, f64::NEG_INFINITY) })
}

/// 1 less the islands' area over the region's, in px (each island its triangles' UV area).
fn waste_of<'a>(r: &Region, tris: impl Iterator<Item = &'a Tri>) -> f64 {
    let px = to_px(r);
    1.0 - tris.fold(0.0, |a, t| a + tri_area(&px(&t[0]), &px(&t[1]), &px(&t[2]))) / (r.w * r.h)
}

/// An island's px per foot in region `r` from its faces and UVs.
fn density_of(r: &Region, at: &[FaceAt], uvs: &[Tri]) -> f64 {
    let px = to_px(r);
    let (mut a, mut ft) = (0.0, 0.0);
    let mut uvs = uvs.iter();
    for x in at {
        let pos = x.f.mesh.shape.pos.view();
        for ([p, q, s], t) in pos.tris_of(x.f.mesh.tris(x.f.face)).zip(uvs.by_ref()) {
            a += tri_area(&px(&t[0]), &px(&t[1]), &px(&t[2]));
            ft += length_hypot(&cross(&sub(q, p), &sub(s, p))) / 2.0;
        }
    }
    if ft > 0.0 { (a / ft).sqrt() } else { 0.0 }
}

/// packIslands(target, opts?): the islands of the picked faces (or of every face on the textures named) laid again on
/// their texture's picture or sheet rect, as one undo step: MaxRects (layout_islands), pinned islands never moved or
/// turned, density per opts.density, turned a quarter where that fits better (opts.rotate, on by default). On authored
/// pixels (has_authored_pixels) the look is kept unless opts.keep_look is false: the pixels follow the islands and become
/// the texture's new source (kept unsaved until the next save). A repeating texture is refused by name. The notes give
/// each texture's figures (IslandPackReport) and the design's memory and compressed size before and after, saying when
/// either rose.
#[derive(Clone)]
pub struct PackIslands {
    pub target: PackIslandsTarget,
    pub opts: PackIslandsOptions,
}

impl Op for PackIslands {
    fn label(&self) -> String {
        "Pack islands".to_string()
    }

    fn sources(&self) -> Option<&SurfaceSources> {
        self.opts.sources.as_ref()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let p = pack_islands(before, &self.target, &self.opts)?;
        Ok(recording_entry(Made::new(p.design, p.told), p.entry))
    }
}

/// `made`, recording `entry` as the texture list, when there is one to record.
pub(crate) fn recording_entry(made: Made<'_>, entry: Option<Arc<SurfaceEntry>>) -> Made<'_> {
    match entry {
        Some(e) => made.recording(move |c, _| Ok(with_entry(&c, &e))),
        None => made,
    }
}

/// The texture list to record: `now`, unless it is the one the companion had. A list worked out from the design is
/// recorded even when the edit left it as it was, as the original does.
pub(crate) fn changed_entry(c: &Companion, was: &Arc<SurfaceEntry>, now: Arc<SurfaceEntry>) -> Option<Arc<SurfaceEntry>> {
    (c.surface.is_none() || !Arc::ptr_eq(was, &now)).then_some(now)
}

/// What packing did: the design, what the edit said, the texture list, and a report a texture.
pub struct Packed {
    pub design: Arc<Design>,
    pub told: ChangeEvent,
    pub entry: Option<Arc<SurfaceEntry>>,
    pub report: Vec<IslandPackReport>,
}

/// The faces a target names on the texture list, where naming a texture that isn't there or isn't placed is refused.
pub(crate) fn listed_texture<'a>(entry: &'a SurfaceEntry, id: &Text, what: &str, unplaced: &str) -> Result<(&'a SurfaceTexture, usize), SohError> {
    let Some(t) = entry.textures.iter().find(|x| x.id == *id) else {
        return Err(SohError::new(format!("{what}: there is no texture {}. Nothing was changed.", quoted(Some(&string_value(&id.to_units()))))));
    };
    match &t.place {
        Some(p) => Ok((t, usize::from(p.slot))),
        None => Err(SohError::new(format!("{what}: {} isn't on any faces{unplaced}. Nothing was changed.", t.name))),
    }
}

/// `PackIslands` on a state, for the callers that want its report.
pub fn pack_islands(before: &State, target: &PackIslandsTarget, opts: &PackIslandsOptions) -> Result<Packed, SohError> {
    let (d, comp) = (before.design(), before.companion());
    let what = PACK;
    let first = surface_of(d, comp)?;
    let mut entry = first.clone();
    // ---- the faces, by texture
    let mut by_texture: JsMap<Text, (Region, Vec<FaceAt>)> = JsMap::new();
    let mut add = |at: FaceAt, r: Option<Region>| {
        let Some(r) = r else {
            let slot = slot_of_face((&at.f.mesh, at.f.face))?;
            return Err(SohError::new(format!("{what}: face {} of part {} is on slot {slot}, which holds no picture of the texture list, so it has no islands to pack. Nothing was changed.", at.face, at.part)));
        };
        by_texture.get_or_set(r.t.id.clone(), || (r, vec![])).1.push(at);
        Ok(())
    };
    match target {
        PackIslandsTarget::Faces(sel) => {
            for m in layer_selection(d, sel, UvLayer::Base, what)? {
                for i in &m.picked {
                    let at = FaceAt { part: m.part, state: m.state, face: *i, f: MeshFace { mesh: m.faces.clone(), face: *i } };
                    let r = region_of(d, &first, &at)?;
                    add(at, r)?;
                }
            }
        }
        PackIslandsTarget::Textures(ids) => {
            let by_slot = faces_by_slot(d, what)?;
            for id in ids {
                let (_, slot) = listed_texture(&first, id, what, ", so it has no islands")?;
                for at in by_slot.get(slot).into_iter().flatten() {
                    let r = region_of(d, &first, at)?;
                    if r.as_ref().is_some_and(|r| r.t.id == *id) {
                        add(at.clone(), r)?;
                    }
                }
            }
        }
    }
    if by_texture.is_empty() {
        return Err(SohError::new(format!("{what}: the selection holds no face to pack. Nothing was changed.")));
    }
    let (mem_before, comp_before) = (safe_memory(d)?, safe_compressed(d)?);
    let none = SurfaceSources::new();
    let sources = opts.sources.as_ref().unwrap_or(&none);
    let density = opts.density.unwrap_or(PackIslandsOptionsDensity::Uniform);
    let uniform_density = density == PackIslandsOptionsDensity::Uniform;
    let rotate = opts.rotate.unwrap_or(true);
    let details = DetailOfS { detail: entry.detail.as_ref().map(|v| (**v).clone()) };
    let mut design = d.clone();
    let mut notes: Vec<String> = vec![];
    let mut report = vec![];
    for (r, at) in by_texture.values() {
        let name = &r.t.name;
        if r.t.repeats {
            return Err(SohError::new(format!("{what}: {name} repeats across its faces, so its islands aren't packed: each one shows the texture at its own size. Nothing was changed.")));
        }
        // The islands of these faces, mesh by mesh.
        let mut islands: Vec<Laying> = vec![];
        for list in by_mesh(at) {
            let mut place: HashMap<u32, &FaceAt> = HashMap::new();
            for x in &list {
                place.entry(x.face).or_insert(x);
            }
            let sel = UvSelection { part: list[0].part, faces: FacesOrAll::These(list.iter().map(|x| x.face).collect()), state: list[0].state.map(StateOrAll::One), include: None, fault: None };
            for isl in uv_islands(&design, comp, &[sel], Some(UvLayer::Base))? {
                let at: Vec<FaceAt> = isl.faces.iter().filter_map(|i| place.get(i).map(|x| (*x).clone())).collect();
                islands.push(Laying { uvs: at.iter().flat_map(|x| uvs_of(&x.f)).collect(), id: isl.id, at, pinned: isl.pinned });
            }
        }
        // The texture's faces not picked keep their place: each is occupied space, as a pinned island is.
        let others = others_on(&design, &entry, r, &at.iter().map(face_key).collect(), what)?;
        let before_waste = waste_of(r, islands.iter().flat_map(|x| &x.uvs));
        let pinned_count = islands.iter().filter(|i| i.pinned).count();
        let islands_text = plural(islands.len() as f64, "island", "islands");
        // ---- islands that share texels stay stacked: each group laid as one block, at one place and scale; a group
        // holding a pinned island, or one of the faces not picked, stays where it lies.
        let mut laid: Vec<Laying> = vec![];
        // How many islands each block holds.
        let mut members: Vec<usize> = vec![];
        if opts.overlaps != Some(PackIslandsOptionsOverlaps::Separate) {
            let all: Vec<&[Tri]> = islands.iter().chain(&others).map(|x| &x.uvs[..]).collect();
            for g in stacked_groups(r, &all) {
                let mine: Vec<&Laying> = g.iter().filter_map(|i| islands.get(*i)).collect();
                let Some(one) = mine.first() else { continue };
                laid.push(if g.len() == 1 {
                    (*one).clone()
                } else {
                    Laying {
                        id: one.id.clone(),
                        at: mine.iter().flat_map(|x| x.at.iter().cloned()).collect(),
                        uvs: mine.iter().flat_map(|x| x.uvs.iter().copied()).collect(),
                        pinned: mine.iter().any(|x| x.pinned) || g.len() > mine.len(),
                    }
                });
                members.push(mine.len());
            }
        } else {
            members.resize(islands.len(), 1);
            laid = islands;
        }
        // ---- the region: a new size for a texture of its own slot
        let mut region = r.clone();
        if let Some(px) = &opts.sheet_px {
            if r.rect.is_some() {
                return Err(SohError::new(format!("{what}: {name} is a piece of the sheet in slot {}, so its size is the sheet's; leave sheetPx out. Nothing was changed.", r.slot)));
            }
            let [w, h] = sized_to(px, r.w, r.h);
            region = Region { w, h, sw: w, sh: h, ..region };
        }
        // Densities in the region's px as it will be (a new sheet_px included): UVs are fractions of the picture, so an
        // island's px per foot at the new size is its UVs measured there; no other factor.
        let dens: Vec<f64> = laid.iter().map(|isl| density_of(&region, &isl.at, &isl.uvs)).collect();
        let area_ft = |isl: &Laying| isl.at.iter().fold(0.0, |s, x| s + face_area_ft((&x.f.mesh, x.f.face)));
        let aim = match density {
            PackIslandsOptionsDensity::Uniform => {
                let (mut a, mut ft) = (0.0, 0.0);
                for (isl, dens) in laid.iter().zip(&dens) {
                    let f = if *dens > 0.0 { area_ft(isl) } else { 0.0 };
                    ft += f;
                    a += f * pow(*dens, 2.0);
                }
                if ft > 0.0 { (a / ft).sqrt() } else { 1.0 }
            }
            PackIslandsOptionsDensity::Number(n) => n,
            PackIslandsOptionsDensity::Keep => 1.0,
        };
        // Each island's Detail weight (its faces' area-weighted): a linear scale on its px per foot at one density, so a
        // High island gets twice a Normal one's.
        let weight = |isl: &Laying| {
            let (mut w, mut a) = (0.0, 0.0);
            for x in &isl.at {
                let f = 0.0 + face_area_ft((&x.f.mesh, x.f.face));
                w += f * detail_of(&details, x.part, x.state, (&x.f.mesh, x.f.face));
                a += f;
            }
            if a > 0.0 { w / a } else { 1.0 }
        };
        // A uniform picture (one color everywhere, alpha included) shows the same on any texel: each of its islands takes a
        // minimal block, about one texel, whatever the density. Never one painted in layers: what a layer hides is still
        // there, and would be laid on that one texel.
        let pic = picture_of(&r.t, &design.head.header.slots, sources, &entry, &design)?;
        let uniform = match &pic {
            Some(p) if !matches!(r.t.source, TextureSource::Stack(_)) => is_uniform(&p.img)?,
            _ => false,
        };
        let px = to_px(&region);
        let mut scales: Vec<f64> = laid
            .iter()
            .zip(&dens)
            .map(|(isl, dens)| {
                if uniform {
                    let [x0, y0, x1, y1] = extent_of(isl.uvs.iter().flatten().map(px));
                    return js_min(1.0, 1.0 / js_max(1e-9, js_max(x1 - x0, y1 - y0)));
                }
                if density == PackIslandsOptionsDensity::Keep || !(*dens > 0.0) { 1.0 } else { (aim * weight(isl)) / dens }
            })
            .collect();
        let keep = match opts.keep_look {
            Some(k) => k,
            None => has_authored_pixels(d, &with_entry(comp, &entry), r.t.id.as_str().unwrap_or(""))?,
        };
        // The laid islands and, after them, the fixed space.
        let n = laid.len();
        scales.resize(n + others.len(), 1.0);
        let mut all = laid;
        all.extend(others);
        // On a one-color picture too small to hold its islands apart they stay where they lie: any texel shows the same.
        let mut still = false;
        let placed = match place_in_region(&region, &all, &scales, &PlaceInRegionO { rotate, shrink: uniform_density, what }) {
            Err(e) if uniform && dont_fit(&e) => {
                still = true;
                PlaceInRegionResult { uvs: all[..n].iter().map(|x| x.uvs.clone()).collect(), moved: 0, fit: 1.0, which: vec![false; n] }
            }
            r => r?,
        };
        if still {
            notes.push(format!("{name} is one color and too small to set its islands apart, so they stay where they lie."));
        }
        // ---- fixed space squeezing the moved islands below FIT_PINNED_MIN of what an empty picture gives (Unwrap's rule):
        // with the look kept they take texels of their own; without it Pack refuses with the figures.
        let empty = if uniform_density { squeezed_by_fixed(&region, &all, &scales, placed.fit, rotate, what)? } else { None };
        let laid = &all[..n];
        let packed_text = |p: &Option<IslandPackReportPxPerFt>| match p {
            Some(p) => format!("{} to {} px per foot (median {})", to_fixed(p.min, 1), to_fixed(p.max, 1), to_fixed(p.median, 1)),
            None => "no density".to_string(),
        };
        let slot_bytes = |d: &Design, slot: u8| palette_image_bytes(d.head.header.slots.get(usize::from(slot)).and_then(|s| s.image.as_ref()).map(|i| &i.png.bytes[..]));
        if let Some(empty) = empty {
            let free: Vec<usize> = (0..n).filter(|k| !laid[*k].pinned).collect();
            if !keep {
                let span = |f: f64| {
                    let xs: Vec<f64> = free.iter().map(|k| dens[*k] * scales[*k] * f).filter(|x| *x > 0.0).collect();
                    spread(&xs).map_or("no density".to_string(), |s| format!("{} to {} px per foot", to_fixed(s.min, 1), to_fixed(s.max, 1)))
                };
                return Err(SohError::new(format!(
                    "{what}: the pinned islands and other faces of {name} leave its islands room at {}% of the size they'd take on an empty picture, {} instead of {}, under the {}% Pack squeezes to. Nothing was changed. Keep the look to give them texels of their own, or unpin islands, or select more of its faces.",
                    to_fixed((placed.fit / empty) * 100.0, 0), span(placed.fit), span(empty), to_fixed(FIT_PINNED_MIN * 100.0, 0)
                )));
            }
            let list: Vec<RelaidIsland<'_>> = free.iter().map(|k| RelaidIsland { x: &laid[*k], before: &laid[*k].uvs, s: scales[*k] }).collect();
            let own = relaid_own_texels(&design, comp, &entry, &region, &list, sources, what)?;
            design = own.design;
            entry = own.entry;
            let [w, h] = own.size;
            let sheet = Region { t: r.t.clone(), slot: own.slot, rect: None, sw: w, sh: h, w, h, alone: false };
            let ds: Vec<f64> = free.iter().zip(&own.uvs).map(|(k, uvs)| density_of(&sheet, &laid[*k].at, uvs)).filter(|x| *x > 0.0).collect();
            let rep = IslandPackReport {
                px_per_ft: spread(&ds),
                waste: IslandPackReportWaste { before: before_waste, after: waste_of(&sheet, own.uvs.iter().flatten()) },
                sheet_px: own.size,
                decoded_bytes: slot_bytes(&design, own.slot),
                moved: free.iter().map(|k| members[*k]).sum(),
                pinned: pinned_count,
            };
            notes.push(format!("{name}: {islands_text} packed ({} moved to texels of their own, {} pinned); {}.", rep.moved, rep.pinned, packed_text(&rep.px_per_ft)));
            notes.extend(own.notes);
            report.push(rep);
            continue;
        }
        // ---- the UVs, and the look
        let changes: Vec<WriteFacesChange> = laid.iter().zip(&placed.uvs).flat_map(|(isl, uvs)| uv_changes(&isl.at, uvs, None)).collect();
        design = write_faces(&design, &changes)?;
        if (keep && !still) || opts.sheet_px.is_some() {
            let moved: Vec<FaceUvs> = laid
                .iter()
                .zip(&placed.uvs)
                .map(|(isl, uvs)| FaceUvs { faces: mesh_of(isl.at.iter().map(|x| &x.f)), before: isl.uvs.clone(), after: uvs.clone() })
                .collect();
            let size = opts.sheet_px.map(|_| [region.w, region.h]);
            if let Some(kept) = keep_look_resized(&design, &entry, &r.t, moved, sources, what, size, keep)? {
                design = kept.design;
                entry = kept.entry;
                notes.extend(kept.notes);
            }
        }
        // As stored: the game's floats.
        let stored: Vec<Vec<Tri>> = placed.uvs[..n].iter().map(|uvs| uvs.iter().map(|t| t.map(|p| p.map(fround))).collect()).collect();
        let ds: Vec<f64> = laid.iter().zip(&stored).map(|(isl, uvs)| density_of(&region, &isl.at, uvs)).filter(|x| *x > 0.0).collect();
        let rep = IslandPackReport {
            px_per_ft: spread(&ds),
            waste: IslandPackReportWaste { before: before_waste, after: waste_of(&region, stored.iter().flatten()) },
            sheet_px: [region.w, region.h],
            decoded_bytes: slot_bytes(&design, r.slot),
            moved: members.iter().zip(&placed.which).filter(|(_, w)| **w).map(|(m, _)| m).sum(),
            pinned: pinned_count,
        };
        let scaled = if placed.fit < 1.0 { format!(", scaled to {}% to fit", to_fixed(placed.fit * 100.0, 0)) } else { String::new() };
        notes.insert(0, format!(
            "{name}: {islands_text} packed ({} moved, {} pinned){scaled}; waste {}% before, {}% after; {}; its {} x {} px {}, {} bytes decoded.",
            rep.moved, rep.pinned, to_fixed(rep.waste.before * 100.0, 1), to_fixed(rep.waste.after * 100.0, 1), packed_text(&rep.px_per_ft),
            to_js_string(rep.sheet_px[0]), to_js_string(rep.sheet_px[1]), if r.rect.is_some() { "rect" } else { "picture" }, thousands(rep.decoded_bytes)
        ));
        report.push(rep);
    }
    notes.extend(cost_notes(mem_before, safe_memory(&design)?, comp_before, safe_compressed(&design)?));
    Ok(Packed { design, told: ChangeEvent::unknown().with_notes(notes), entry: changed_entry(comp, &first, entry), report })
}

/// What to pack: these faces, or the sheets of these textures.
#[derive(Clone)]
pub enum PackIslandsTarget {
    Faces(Vec<UvSelection>),
    Textures(Vec<Text>),
}

/// The faces of region `r`'s texture that aren't among `picked`, each as a pinned laying: occupied space a pack or
/// unwrap of the picked faces lays around, so their texels and UVs never change.
pub(crate) fn others_on(d: &Arc<Design>, entry: &Arc<SurfaceEntry>, r: &Region, picked: &HashSet<FaceKey>, what: &str) -> Result<Vec<Laying>, SohError> {
    let mut out = vec![];
    for x in faces_by_slot(d, what)?.swap_remove(usize::from(r.slot)) {
        if picked.contains(&face_key(&x)) || !region_of(d, entry, &x)?.is_some_and(|o| o.t.id == r.t.id) {
            continue;
        }
        let state = x.state.map_or(String::new(), |s| s.0.to_string());
        out.push(Laying { id: format!("other {}/{state}/{}", x.part, x.face), uvs: uvs_of(&x.f).collect(), at: vec![x], pinned: true });
    }
    Ok(out)
}

/// A picture of w x h px at a new size: `to` its longer side, the other in proportion (a texel at least), or both as given.
fn sized_to(to: &OneOrTwo, w: f64, h: f64) -> Vec2 {
    match to {
        OneOrTwo::Two(s) => *s,
        OneOrTwo::One(to) => {
            let k = to / js_max(w, h);
            [js_max(1.0, js_round(w * k)), js_max(1.0, js_round(h * k))]
        }
    }
}

/// keep_look, with the picture scaled to a new size first when `size_px` asks (so its old UVs still show it as before).
#[allow(clippy::too_many_arguments)]
fn keep_look_resized(d: &Arc<Design>, entry: &Arc<SurfaceEntry>, t: &SurfaceTexture, mut moved: Vec<FaceUvs>, sources: &SurfaceSources, what: &str, size_px: Option<Vec2>, keep: bool) -> Result<Option<KeepLookResult>, SohError> {
    if size_px.is_some() && !keep {
        moved.iter_mut().for_each(|m| m.after.clone_from(&m.before));
    }
    keep_look(d, entry, t, &moved, sources, what, &KeepLookO { size_px, keep: None })
}

/// The design's memory, None when it can't be worked out.
pub(crate) fn safe_memory(d: &Arc<Design>) -> Result<Option<f64>, SohError> {
    guarded(|| memory_breakdown(d, None).map(|m| Some(m.total)), None)
}

/// The design's compressed size by the quick check, None when it can't be worked out.
pub(crate) fn safe_compressed(d: &Arc<Design>) -> Result<Option<f64>, SohError> {
    guarded(|| compressed_size_check(d, &CompressedSizeOptions { rule: None, zlib: None, exact: Some(false) }).map(|k| Some(k.shown)), None)
}

/// The design's memory and compressed size before and after, as one note, saying when either rose (pre-flight ruling R7).
pub fn cost_notes(mem_before: Option<f64>, mem_after: Option<f64>, comp_before: Option<f64>, comp_after: Option<f64>) -> Vec<String> {
    let mut rose = false;
    let mut part = |text: &str, was: Option<f64>, now: Option<f64>| {
        let (was, now) = was.zip(now)?;
        rose |= now > was;
        let up = if now > was { format!(" (up {})", thousands(now - was)) } else { String::new() };
        Some(format!("{text} {} to {} bytes{up}", thousands(was), thousands(now)))
    };
    let parts: Vec<String> = [part("memory", mem_before, mem_after), part("compressed size about", comp_before, comp_after)].into_iter().flatten().collect();
    if parts.is_empty() {
        return vec![];
    }
    vec![format!("The design's {}{}.", parts.join("; "), if rose { ": it is heavier than before" } else { "" })]
}

impl FromValue for PackIslandsTarget {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        match faces_or_textures(v, PACK)? {
            FacesOrTextures::Faces(v) => Ok(PackIslandsTarget::Faces(crate::texture::uv::given_selection(Some(v.clone())))),
            FacesOrTextures::Textures(t) => Ok(PackIslandsTarget::Textures(t)),
        }
    }
}

/// A target as a caller gives it: a list of faces, not read yet, or the ids of textures.
pub(crate) enum FacesOrTextures<'a> {
    Faces(&'a Value),
    Textures(Vec<Text>),
}

/// The target of an edit that takes a list of faces or `{ textures: [ids] }`. An id that isn't a text names no texture.
pub(crate) fn faces_or_textures<'a>(v: &'a Value, what: &str) -> Result<FacesOrTextures<'a>, SohError> {
    let list = match v {
        Value::List(_) => return Ok(FacesOrTextures::Faces(v)),
        Value::Obj(m) => m.get("textures"),
        _ => None,
    };
    let Some(Value::List(ids)) = list else { return Err(SohError::new(format!("{what}: the target is a list of faces, or {{ textures: [ids] }}"))) };
    ids.iter()
        .map(|id| match id {
            Value::Str(s) => Ok(Text::from(s.as_str())),
            _ => Text::from_value(id, what).map_err(|_| SohError::new(format!("{what}: there is no texture {}. Nothing was changed.", quoted(Some(id))))),
        })
        .collect::<Result<_, _>>()
        .map(FacesOrTextures::Textures)
}

/// A field that is true, false or left out; anything else is refused in the words given.
pub(crate) fn option_flag(m: &crate::js::json::Map, key: &str, what: &str) -> Result<Option<bool>, SohError> {
    match m.get(key) {
        None | Some(Value::Undef) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(SohError::new(format!("{what}: {key} is true or false"))),
    }
}

/// The `layer` of an options object: Base when left out.
pub(crate) fn option_layer(m: &crate::js::json::Map, what: &str) -> Result<UvLayer, SohError> {
    match m.get("layer") {
        None | Some(Value::Undef | Value::Null) => Ok(UvLayer::Base),
        Some(Value::Str(s)) if s == "base" => Ok(UvLayer::Base),
        Some(Value::Str(s)) if s == "effect" => Ok(UvLayer::Effect),
        Some(_) => Err(SohError::new(format!("{what}: the layer is 'base' or 'effect'"))),
    }
}

impl FromValue for PackIslandsOptions {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let refuse = |m: String| Err(SohError::new(format!("{PACK}: {m}")));
        let Value::Obj(m) = v else { return refuse("the options are { density?, rotate?, sheetPx?, keepLook?, overlaps?, layer?, sources? }".to_string()) };
        let density = match m.get("density") {
            None | Some(Value::Undef | Value::Null) => None,
            Some(Value::Str(s)) if s == "uniform" => Some(PackIslandsOptionsDensity::Uniform),
            Some(Value::Str(s)) if s == "keep" => Some(PackIslandsOptionsDensity::Keep),
            Some(Value::Num(n)) if n.is_finite() && *n > 0.0 => Some(PackIslandsOptionsDensity::Number(*n)),
            Some(_) => return refuse("density is 'uniform', 'keep' or a number of px per foot above 0".to_string()),
        };
        let rotate = option_flag(m, "rotate", PACK)?;
        let keep_look = option_flag(m, "keepLook", PACK)?;
        let overlaps = match m.get("overlaps") {
            None | Some(Value::Undef) => None,
            Some(Value::Str(s)) if PackIslandsOptionsOverlaps::from_name(s).is_some() => PackIslandsOptionsOverlaps::from_name(s),
            Some(_) => return refuse("overlaps is 'keep' or 'separate'".to_string()),
        };
        let most = f64::from(IMAGE_WRITE_LIMIT_PX);
        let sheet_px = match m.get("sheetPx") {
            None | Some(Value::Undef) => None,
            Some(Value::List(l)) => match l[..] {
                [Value::Num(w), Value::Num(h)] if is_int(w, 1.0, most) && is_int(h, 1.0, most) => Some(OneOrTwo::Two([w, h])),
                _ => Some(OneOrTwo::One(f64::NAN)),
            },
            Some(Value::Num(_)) => option_number(m, "sheetPx").map(OneOrTwo::One),
            Some(_) => Some(OneOrTwo::One(f64::NAN)),
        };
        if matches!(sheet_px, Some(OneOrTwo::One(n)) if !is_int(n, 1.0, most)) {
            return refuse(format!("sheetPx is a whole number of px from 1 to {IMAGE_WRITE_LIMIT_PX} (the longer side), or two of them, [width, height]"));
        }
        if option_layer(m, PACK)? == UvLayer::Effect {
            return refuse("effect UVs lay a frame of the game's effect library, which repeats, so its islands aren't packed. Nothing was changed.".to_string());
        }
        Ok(PackIslandsOptions { density, rotate, sheet_px, keep_look, overlaps, sources: option_sources(m, place)? })
    }
}
