// SPDX-License-Identifier: MIT
//! One sheet from many: the atlas puts several textures' faces on one new picture, and unwrap for painting
//! (paint_unwrap.rs) gives faces texels of their own on one. Both lay islands at one density, pack them by MaxRects
//! (pack_islands.rs layout_islands, the planner's mip-3 gutters), bake each face's look into the sheet by tracing every
//! texel to its surface point and sampling the face's old texture where that point lay (look.rs transfer_look: copied,
//! never lit), put the sheet on a slot as a Picture whose source is kept unsaved until the next save, and free the slots
//! it empties with the game's default (slots.rs freed_slot, ruling R7: never through Pack). The game wraps a texture with
//! GL_REPEAT (OpenShoresMain@1c4a45c src/lib/graphics/augleffects.cpp:1199), so a repeating texture's faces sample it
//! wrapped; its tiling is baked flat and the plan says so. Overlays and Decal faces never go into a sheet.

// `!(x > 0)` refuses a NaN too, as the original does.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::checks::data::MAX_MEMORY_BYTES;
use crate::checks::blueprint_v2::{compressed_size_check, CompressedSizeOptions};
use crate::checks::memory::{palette_image_bytes, png_q_image_depth};
use crate::companion::placed_props::to_base64;
use crate::companion::surface::{next_texture_id, surface_of};
use crate::companion::{Companion, Depth, SurfaceEntry, SurfaceTexture, Text, TexturePlace, TextureSource, UvLayer};
use crate::format::clamp::FaceOf;
use crate::format::design::Design;
use crate::format::errors::{guarded, SohError};
use crate::format::header::{with_header, Header, Slot, Stored, IMAGE_WRITE_LIMIT_PX, PALETTE_SIZE};
use crate::format::part_types::{DECAL, DECAL_JIG};
use crate::format::parts::PartId;
use crate::given::{FacesOrAll, MeshFace, OrAuto, StateOrAll};
use crate::js::jsmath::pow;
use crate::js::jsnum::{is_js_whitespace, js_max, js_min, js_round, to_fixed, to_js_string};
use crate::js::map::JsMap;
use crate::model::args::FromValue;
use crate::model::change::ChangeEvent;
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::state_parts::decode_state_meshes;
use crate::planned::Makers;
use crate::texture::atlas::{option_number, sample_base, ATLAS_MARGIN_PX};
use crate::texture::auto_density::{auto_density, is_kit_part, thousands, up8 as side_up8, DensityRole, AUTO_PACK_FILL};
use crate::texture::charts::{layout_charts, LayoutChartsGiven};
use crate::texture::image::{is_uniform, Image, PngOptions};
use crate::texture::islands::uv_islands;
use crate::texture::look::{lay_look, relaid, to_piece, FaceUvs, RelaidKind};
use crate::texture::pack_islands::{
    by_mesh, cost_notes, extent_of, face_key, faces_or_textures, layout_islands, listed_texture, mesh_of, option_sources, recording_entry, region_of, safe_compressed, safe_memory, to_px, tri_area, tris_len, uvs_of, FaceKey,
    FacesOrTextures, IslandBox, LayoutIslandsO, LayoutIslandsResult, Laying, Rect, Region, Spot,
};
use crate::texture::paint::relay::{layered_sheet, movable_stack};
use crate::texture::planner::{piece_gutter, PLANNER_GUTTER_PX};
use crate::texture::preview::stored_image;
use crate::texture::slots::{freed_slot, image_gone};
use crate::texture::surface_state::{faces_by_slot, has_image, lost_note, picture_of, same_state_face, slot_of_face, write_faces, FaceAt, Picture, SurfaceSources, WriteFacesChange};
use crate::texture::uv::{faces_behind, resolve_selection, FacesBehindItem, MeshSelection, UvSelection, UvSelectionInclude, DEFAULT_CREASE_DEG, OVERLAY_GAP_FT};
use crate::texture::uv_edits::{moved_pins, pinned_faces_of, LaidFace};
use crate::vec3::{cross, length_hypot, sub, Vec2};
use crate::wire::Value;
use std::collections::HashSet;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("atlasTextures", |a, _| {
        let target = a.typed(0, "target")?;
        Ok(Arc::new(AtlasTextures { target, opts: a.typed_or_default(1, "opts")? }))
    });
}

const ATLAS: &str = "can't atlas the textures";

type Tri = [Vec2; 3];

// ------------------------------------------------------------------ the shared machinery

/// Where a face's look comes from: its texture's picture (its own 0 to 1), and whether it repeats.
pub struct LookSource {
    pub key: Text,
    pub img: Image,
    pub repeats: bool,
}

/// One island for a sheet: its faces, each with its look's source (None: no pixels to copy) and its UVs there, and its
/// shape in sheet px at the density asked (x right, y down).
#[derive(Clone, Default)]
pub struct SheetIsland {
    pub id: String,
    pub faces: Vec<SheetIslandFace>,
    /// The faces' triangles' corners in px, end to end, in the island's own frame.
    pub shape: Vec<[Vec2; 3]>,
    /// Laid where it is (px in the sheet, its shape's frame at 0, 0 there), never scaled: a pinned block.
    pub pinned: Option<Vec2>,
    /// Its box's width and height, from 0, 0 in its shape's frame, when larger than its faces (a pinned picture's whole region, a hidden face's texel).
    pub frame: Option<Vec2>,
    /// One texel of this color (RGBA), every face of the island on it: faces showing one color only (a uniform picture such as a clear pane, or a face painted flat with all its corners on one UV) take a minimal block, not their area.
    pub point: Option<[u8; 4]>,
    /// Copied at its own size: placed like any island, never scaled when the sheet's islands are scaled down to fit.
    pub fixed: bool,
    /// A fixed island's px per foot at its own size (the atlas's readout).
    pub own_px_per_ft: Option<f64>,
}

#[derive(Clone)]
pub struct SheetIslandFace {
    pub at: FaceAt,
    pub src: Option<Arc<LookSource>>,
    pub before: Vec<[Vec2; 3]>,
}

/// Whether UVs (as given) all lie on one point: their face shows the one color there.
fn one_point(uvs: impl IntoIterator<Item = Tri>) -> bool {
    let mut first = None;
    uvs.into_iter().flatten().all(|q| {
        let f = *first.get_or_insert(q);
        (q[0] - f[0]).abs() <= 1e-9 && (q[1] - f[1]).abs() <= 1e-9
    })
}

/// A picture's color at UV `q` (v up) as the game samples it at mip 0: bilinear, rounded.
fn color_at(img: &Image, q: &Vec2) -> [u8; 4] {
    let mut out = [0.0; 4];
    sample_base(img, q[0], 1.0 - q[1], false, &mut out);
    out.map(|x| js_max(0.0, js_min(255.0, js_round(x))) as u8)
}

/// A picture island whose density on the sheet would be at least this share of its own is copied at its own size.
pub const PICTURE_COPY_SHARE: f64 = 0.9;

/// An island of one texel colored `rgba`, carrying `faces` (each face's corners all on its middle).
fn point_island(id: String, faces: Vec<SheetIslandFace>, rgba: [u8; 4]) -> SheetIsland {
    let n = faces.iter().map(|x| tris_len(&x.at)).sum();
    SheetIsland { id, faces, shape: vec![[[0.5; 2]; 3]; n], frame: Some([1.0, 1.0]), point: Some(rgba), ..SheetIsland::default() }
}

fn up8(x: f64) -> f64 {
    js_max(8.0, (x / 8.0 - 1e-9).ceil() * 8.0)
}

/// The bounds of an island: its frame, else its shape's: the least corner, and the width and height.
fn bounds_of(isl: &SheetIsland) -> Rect {
    if let Some([w, h]) = isl.frame {
        return Rect { x: 0.0, y: 0.0, w, h };
    }
    let [x0, y0, x1, y1] = extent_of(isl.shape.iter().flatten().copied());
    if !x0.is_finite() {
        return Rect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
    }
    // A copy keeps its texel grid: its box starts and ends on whole texels, so it lands on the sheet's grid (a quarter turn
    // included) and every texel maps onto one texel.
    if isl.fixed {
        return Rect { x: x0.floor(), y: y0.floor(), w: x1.ceil() - x0.floor(), h: y1.ceil() - y0.floor() };
    }
    Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
}

/// A sheet this full of island boxes is as small as packing is asked to make it.
const SHEET_FULL: f64 = 0.85;

#[derive(Clone)]
pub struct PackSheetResult {
    pub size: Vec2,
    pub fit: f64,
    pub demoted: bool,
    pub uvs: Vec<Vec<[Vec2; 3]>>,
}

/// A layout on a sheet of some size.
struct LaidSheet {
    size: Vec2,
    at: LayoutIslandsResult,
}

/// How the islands of one pack_sheet are laid, whatever the sheet.
struct Packing<'a> {
    islands: &'a [SheetIsland],
    bounds: Vec<Rect>,
    grid: f64,
    margin: f64,
}

impl Packing<'_> {
    fn gup(&self, x: f64) -> f64 {
        (x / self.grid - 1e-9).ceil() * self.grid
    }

    fn lay_on(&self, boxes: &[IslandBox], sheet: Vec2) -> LayoutIslandsResult {
        layout_islands(boxes, &LayoutIslandsO { sheet, margin_px: self.margin, rotate: true, pinned_free: None, grid_px: Some(self.grid), to_edge: false })
    }

    fn scale_of(isl: &SheetIsland, fit: f64, demoted: bool) -> f64 {
        if isl.pinned.is_some() || isl.fixed && !demoted { 1.0 } else { fit }
    }

    fn boxes_at(&self, pick: impl Fn(&SheetIsland) -> bool, fit: f64, demoted: bool) -> Vec<IslandBox> {
        let one = |(k, (isl, b)): (usize, (&SheetIsland, &Rect))| {
            let s = Self::scale_of(isl, fit, demoted);
            let whole = |v: f64| js_max(1.0, (v * s - 1e-9).ceil());
            IslandBox { id: k.to_string(), w: whole(b.w), h: whole(b.h), pinned: isl.pinned.map(|[x, y]| Rect { x, y, w: b.w.ceil(), h: b.h.ceil() }) }
        };
        self.islands.iter().zip(&self.bounds).filter(|(isl, _)| pick(isl)).enumerate().map(one).collect()
    }

    /// What the boxes as laid reach, with the margin round them (a pinned block lies where it lies, with none asked).
    fn reach(&self, boxes: &[IslandBox], at: &LayoutIslandsResult) -> Vec2 {
        boxes.iter().enumerate().fold([1.0, 1.0], |[w, h], (k, b)| {
            let p = at.spot(k);
            let (m, [bw, bh]) = match &b.pinned {
                Some(p) => (0.0, [p.w, p.h]),
                None => (self.margin, if p.turned { [b.h, b.w] } else { [b.w, b.h] }),
            };
            [js_max(w, self.gup(p.x + bw + m)), js_max(h, self.gup(p.y + bh + m))]
        })
    }

    /// The sheet of fewest texels among the widths tried, `from` (the square's side and layout) included; None when none
    /// holds the boxes in `most` texels.
    fn shrunk(&self, boxes: &[IslandBox], from: Option<(f64, LayoutIslandsResult)>, most: f64) -> Option<LaidSheet> {
        let texels = |s: &Vec2| s[0] * s[1];
        let (grid, margin, lead) = (self.grid, self.margin, self.gup(self.margin));
        let limit = f64::from(IMAGE_WRITE_LIMIT_PX);
        let start = from.as_ref().map_or_else(|| js_min(limit, self.gup(most.sqrt())), |f| f.0);
        // Never larger than the square it starts from: the reach is cut from it.
        let mut best = from.map(|(side, at)| LaidSheet { size: self.reach(boxes, &at).map(|s| js_min(s, side)), at });
        let taken = boxes.iter().fold(0.0, |s, b| {
            s + match &b.pinned {
                Some(p) => p.w * p.h,
                None => (lead + self.gup(b.w + margin)) * (lead + self.gup(b.h + margin)),
            }
        });
        if taken > most {
            return best;
        }
        let greatest = |from: f64, f: &dyn Fn(&IslandBox) -> f64| boxes.iter().fold(from, |a, b| js_max(a, f(b)));
        let least = greatest(grid, &|b| match &b.pinned {
            Some(p) => self.gup(p.x + p.w),
            None => lead + self.gup(js_min(b.w, b.h) + margin),
        });
        let long_side = greatest(least, &|b| if b.pinned.is_some() { least } else { lead + self.gup(js_max(b.w, b.h) + margin) });
        let tall = greatest(grid, &|b| b.pinned.map_or(grid, |p| self.gup(p.y + p.h)));
        let mut widths: Vec<f64> = vec![];
        let mut add = |w: f64| {
            if !widths.contains(&w) {
                widths.push(w);
            }
        };
        add(long_side);
        add(least);
        let mut w = start;
        while w >= least {
            add(self.gup(w));
            w /= 2.0;
        }
        w = start * 2.0;
        while w <= limit {
            add(self.gup(w));
            w *= 2.0;
        }
        for w in widths {
            if best.as_ref().is_some_and(|b| taken >= SHEET_FULL * texels(&b.size)) {
                break;
            }
            if w < least || w > limit {
                continue;
            }
            let room = best.as_ref().map_or(most, |b| js_min(most, texels(&b.size)));
            let h = js_min(limit, (room / w / grid).floor() * grid);
            if h < tall {
                continue;
            }
            let at = self.lay_on(boxes, [w, h]);
            if !at.fits {
                continue;
            }
            let size = self.reach(boxes, &at);
            if texels(&size) <= most && best.as_ref().is_none_or(|b| texels(&size) < texels(&b.size)) {
                best = Some(LaidSheet { size, at });
            }
        }
        best
    }

    /// Each island's corners in a laid sheet's UVs.
    fn uvs_on(&self, l: &LaidSheet, fit: f64, demoted: bool) -> Vec<Vec<Tri>> {
        let [w, h] = l.size;
        let one = |(k, (isl, b)): (usize, (&SheetIsland, &Rect))| {
            let s = Self::scale_of(isl, fit, demoted);
            let p: Spot = l.at.spot(k);
            let place = |q: Vec2| {
                let (x, y) = ((q[0] - b.x) * s, (q[1] - b.y) * s);
                // A quarter turn as pack_islands.rs place_in_region makes it: x' = y, y' = w - x (px, y down).
                let [x, y] = if p.turned { [p.x + y, p.y + (b.w * s - x)] } else { [p.x + x, p.y + y] };
                [x / w, 1.0 - y / h]
            };
            isl.shape.iter().map(|t| t.map(place)).collect()
        };
        self.islands.iter().zip(&self.bounds).enumerate().map(one).collect()
    }
}

/// The islands packed on a sheet: first a square one, from `side0` px, grown by a tenth (on the 8 px grid) up to `max_side`
/// while they don't fit, then every unpinned island scaled down together by 5% at a time (at most 60 tries); then the
/// sheet is cut to what its islands reach, and other widths are tried (halves and doubles of the square's side, the
/// islands' own least and greatest) until one is SHEET_FULL: the fewest texels win, either side at most 2048 px, so a
/// long strip gets a long sheet. Islands that fit the square only scaled down are tried on those widths at their own
/// size first, on no more texels than `max_side` squared. Islands copied at their own size (`fixed`) keep it unless they
/// alone, with the pinned blocks, overflow the largest sheet: then they are scaled with the rest (`demoted`, the caller
/// says so). With `size` the sheet is that size (w x h px), never grown: a pinned block keeps the UVs it had on a sheet
/// of that size. Islands all of 4 px or less (one-color faces) take the gutters such small pieces need (planner.rs
/// piece_gutter), and a single texel a sheet of its own size. Answers the sheet's size, the scale the unpinned islands
/// took, whether the fixed ones were scaled too, and each island's corners in the sheet's UVs (0 to 1, v up).
pub fn pack_sheet(islands: &[SheetIsland], side0: f64, max_side: f64, what: &str, size: Option<Vec2>) -> Result<PackSheetResult, SohError> {
    let bounds: Vec<Rect> = islands.iter().map(bounds_of).collect();
    let exact = size.map(|s| s.map(|v| js_max(1.0, v.ceil())));
    let limit = f64::from(IMAGE_WRITE_LIMIT_PX);
    let mut side = exact.map_or_else(|| js_min(up8(side0), max_side), |e| e[0]);
    // A pinned block's far corner bounds the sheet from below.
    for (isl, b) in islands.iter().zip(&bounds) {
        let Some([x, y]) = isl.pinned else { continue };
        if let Some([w, h]) = exact {
            if x + b.w > w + 1e-9 || y + b.h > h + 1e-9 {
                return Err(SohError::new(format!("{what}: a pinned island lies past its {w} x {h} px sheet, so it can't keep its place on a new one. Unpin it. Nothing was changed.")));
            }
            continue;
        }
        side = js_max(js_max(side, up8(x + b.w)), up8(y + b.h));
    }
    if side > limit || exact.is_some_and(|e| e[1] > limit) {
        return Err(SohError::new(format!("{what}: a pinned island's texture lies past {IMAGE_WRITE_LIMIT_PX} px on its sheet, so it can't keep its place on a new one. Unpin it. Nothing was changed.")));
    }
    // Islands of a few texels need no more gutter than they have mip levels to show.
    let longest = islands.iter().zip(&bounds).fold(0.0, |a, (isl, b)| js_max(a, if isl.pinned.is_some() { f64::INFINITY } else { js_max(b.w, b.h) }));
    let grid = if exact.is_some() { PLANNER_GUTTER_PX } else { piece_gutter(js_max(1.0, (longest - 1e-9).ceil())) };
    let margin = if grid == PLANNER_GUTTER_PX { ATLAS_MARGIN_PX } else { grid };
    // One island of one texel: a sheet of that texel, which wraps onto itself.
    if let (None, [one], true) = (exact, islands, longest <= 1.0) {
        if one.frame.is_some() {
            return Ok(PackSheetResult { size: [1.0, 1.0], fit: 1.0, demoted: false, uvs: vec![vec![[[0.5; 2]; 3]; one.shape.len()]] });
        }
    }
    let l = Packing { islands, bounds, grid, margin };
    let top = exact.map_or(max_side, |e| e[0]);
    let any_fixed = islands.iter().any(|isl| isl.fixed && isl.pinned.is_none());
    let least_fit = pow(0.95, 60.0);
    let (mut fit, mut demoted, mut tried_long) = (1.0, false, false);
    for _ in 0..200 {
        let boxes = l.boxes_at(|_| true, fit, demoted);
        let sheet = exact.unwrap_or([side, side]);
        let lay = l.lay_on(&boxes, sheet);
        if lay.fits {
            let laid = match exact {
                Some(size) => LaidSheet { size, at: lay },
                None => match l.shrunk(&boxes, Some((side, lay)), side * side) {
                    Some(laid) => laid,
                    None => break,
                },
            };
            return Ok(PackSheetResult { size: laid.size, fit, demoted: demoted && any_fixed, uvs: l.uvs_on(&laid, fit, demoted) });
        }
        if side < top {
            side = js_min(top, up8(side * 1.1));
            continue;
        }
        // At the largest square, a sheet of another shape with no more texels may still hold them at their own size.
        if exact.is_none() && fit == 1.0 && !demoted && !tried_long {
            tried_long = true;
            if let Some(long) = l.shrunk(&boxes, None, max_side * max_side) {
                return Ok(PackSheetResult { size: long.size, fit: 1.0, demoted: false, uvs: l.uvs_on(&long, 1.0, false) });
            }
        }
        // At the largest sheet: when the islands copied at their own size can't fit even alone (with the pinned blocks), they
        // are scaled with the rest from here.
        if any_fixed && !demoted && fit == 1.0 && !l.lay_on(&l.boxes_at(|isl| isl.pinned.is_some() || isl.fixed, 1.0, false), sheet).fits {
            demoted = true;
            continue;
        }
        fit *= 0.95;
        if fit < least_fit {
            // Past the last try with them at their own size, the fixed islands are scaled too, from the start.
            if any_fixed && !demoted {
                demoted = true;
                fit = 1.0;
                continue;
            }
            break;
        }
    }
    let size = exact.map_or_else(|| to_js_string(max_side), |[w, h]| format!("{w} x {h}"));
    Err(SohError::new(format!("{what}: the faces don't fit one {size} px sheet even scaled down. Nothing was changed.")))
}

/// The color a texel of a face with no pixels to copy (a library texture, the hull material) starts as.
pub const NO_PIXELS: [u8; 4] = [128, 128, 128, 255];

/// The faces of a sheet's islands with their UVs there, island by island.
pub(crate) fn laid_faces(islands: &[SheetIsland], uvs: &[Vec<Tri>]) -> Vec<LaidFace> {
    let mut out = vec![];
    for (isl, uvs) in islands.iter().zip(uvs) {
        let mut from = 0;
        for x in &isl.faces {
            let n = tris_len(&x.at);
            out.push(LaidFace { at: x.at.clone(), uvs: uvs[from..from + n].as_flattened().to_vec() });
            from += n;
        }
    }
    out
}

/// The faces of one island that take their look from one source.
#[derive(Default)]
struct FromSource<'a> {
    src: Option<&'a Arc<LookSource>>,
    faces: Vec<&'a MeshFace>,
    before: Vec<Tri>,
    after: Vec<Tri>,
}

/// The sheet baked: each face's texels traced to its surface point and sampled from its source where that point lay
/// (transfer_look, island by island and source by source, never over texels an earlier island wrote), faces with no
/// source filled with NO_PIXELS; then the islands grown into the gutters between them, PLANNER_GUTTER_PX rings, so the
/// game's mipmaps don't pull other colors in. Copied, never lit.
pub fn bake_sheet(size: &Vec2, islands: &[SheetIsland], uvs: &[Vec<[Vec2; 3]>]) -> Result<Image, SohError> {
    let mut out = Image::new(size[0], size[1], None)?;
    let (side, tall) = (out.width as usize, out.height as usize);
    let mut taken = vec![0u8; side * tall];
    let mut gray = None;
    for (isl, uvs) in islands.iter().zip(uvs) {
        if let Some(color) = isl.point {
            // One texel, its color written where the island's faces now point.
            let Some([q, ..]) = uvs.first() else { continue };
            let texel = |v: f64, n: usize| js_min(n as f64 - 1.0, js_max(0.0, (v * n as f64).floor())) as usize;
            let i = texel(1.0 - q[1], tall) * side + texel(q[0], side);
            out.data[i * 4..i * 4 + 4].copy_from_slice(&color);
            taken[i] = 1;
            continue;
        }
        let mut by_src: JsMap<Option<&Text>, FromSource<'_>> = JsMap::new();
        let mut from = 0;
        for x in &isl.faces {
            let n = tris_len(&x.at);
            let g = by_src.get_or_set(x.src.as_ref().map(|s| &s.key), || FromSource { src: x.src.as_ref(), ..FromSource::default() });
            g.faces.push(&x.at.f);
            g.before.extend_from_slice(&x.before);
            g.after.extend_from_slice(&uvs[from..from + n]);
            from += n;
        }
        for (_, g) in by_src.into_entries() {
            let no_look;
            let (img, repeats, before) = match g.src {
                Some(s) => (&s.img, s.repeats, g.before),
                None => {
                    if gray.is_none() {
                        let mut img = Image::new(1.0, 1.0, None)?;
                        img.data.copy_from_slice(&NO_PIXELS);
                        gray = Some(img);
                    }
                    no_look = vec![[[0.5; 2]; 3]; g.before.len()];
                    let Some(img) = &gray else { continue };
                    (img, true, no_look)
                }
            };
            let moved = [FaceUvs { faces: mesh_of(g.faces.iter().copied()), before, after: g.after }];
            lay_look(img, repeats, &moved, &mut out, Some(&taken), false).mark(&mut taken, side);
        }
    }
    // The gutters: rings grown from every island at once, each empty texel taking its first written neighbor's color
    // (left, right, up, down, of the texels written before its ring). Grown from the last ring's texels only, not by a
    // pass over the whole sheet each ring.
    let beside = |i: usize| {
        let (x, y) = (i % side, i / side);
        [(x > 0).then(|| i - 1), (x + 1 < side).then(|| i + 1), (y > 0).then(|| i - side), (y + 1 < tall).then(|| i + side)].into_iter().flatten()
    };
    let mut front: Vec<usize> = (0..taken.len()).filter(|i| taken[*i] != 0).collect();
    // Which texels a ring has listed already.
    let mut listed = vec![false; side * tall];
    for _ in 0..PLANNER_GUTTER_PX as usize {
        let mut next: Vec<usize> = vec![];
        for j in front.iter().flat_map(|i| beside(*i)) {
            if taken[j] == 0 && !listed[j] {
                listed[j] = true;
                next.push(j);
            }
        }
        for j in &next {
            if let Some(from) = beside(*j).find(|k| taken[*k] != 0) {
                out.data.copy_within(from * 4..from * 4 + 4, j * 4);
            }
        }
        next.iter().for_each(|j| taken[*j] = 1);
        front = next;
    }
    Ok(out)
}

/// How many faces of the design each slot has now, less `moving`.
fn others_on_slots(d: &Arc<Design>, moving: &HashSet<FaceKey>, what: &str) -> Result<Vec<usize>, SohError> {
    Ok(faces_by_slot(d, what)?.iter().map(|list| list.iter().filter(|x| !moving.contains(&face_key(x))).count()).collect())
}

/// The slots the faces show, each once, in the order first met.
fn slots_of<'a>(faces: impl Iterator<Item = &'a FaceAt>) -> Result<Vec<u8>, SohError> {
    let mut out: Vec<u8> = vec![];
    for x in faces {
        let s = slot_of_face((&x.f.mesh, x.f.face))?;
        if !out.contains(&s) {
            out.push(s);
        }
    }
    Ok(out)
}

/// The memory an edit moving `faces` to a new sheet gives back: the images of the slots it empties that write_sheet frees
/// or reuses, pinned slots aside (they keep their images).
pub fn released_bytes(d: &Arc<Design>, entry: &Arc<SurfaceEntry>, faces: &[FaceAt], what: &str) -> Result<f64, SohError> {
    let slots: Vec<u8> = emptied_by(d, faces, what)?.into_iter().filter(|s| !entry.pins.contains(s)).collect();
    Ok(slot_bytes(d, &slots))
}

/// The slots `faces` leave with no face when they move: what an edit moving them all empties.
pub fn emptied_by(d: &Arc<Design>, faces: &[FaceAt], what: &str) -> Result<Vec<u8>, SohError> {
    let others = others_on_slots(d, &faces.iter().map(face_key).collect(), what)?;
    Ok(slots_of(faces.iter())?.into_iter().filter(|s| others[usize::from(*s)] == 0).collect())
}

/// How far a reduced sheet is from the sheet: the worst and mean channel error, and the share of texels that changed.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ReductionFigures {
    pub worst: f64,
    pub mean: f64,
    pub changed_pct: f64,
}

/// How far `stored` (a sheet reduced to its depth) is from `sheet`, over the texels the islands cover (those `sheet`
/// wrote: alpha above 0) and on the color channels only.
pub fn reduction_figures(sheet: &Image, stored: &Image) -> ReductionFigures {
    let (mut worst, mut sum, mut n, mut changed) = (0u8, 0u64, 0u64, 0u64);
    for (a, b) in sheet.data.as_chunks::<4>().0.iter().zip(stored.data.as_chunks::<4>().0).filter(|(a, _)| a[3] != 0) {
        n += 1;
        let e: [u8; 3] = std::array::from_fn(|k| a[k].abs_diff(b[k]));
        worst = e.into_iter().fold(worst, u8::max);
        sum += e.iter().map(|e| u64::from(*e)).sum::<u64>();
        changed += u64::from(e != [0; 3]);
    }
    let n = n as f64;
    let [mean, changed_pct] = if n > 0.0 { [sum as f64 / (3.0 * n), (100.0 * changed as f64) / n] } else { [0.0; 2] };
    ReductionFigures { worst: f64::from(worst), mean, changed_pct }
}

pub struct WriteSheetO<'a> {
    pub name: &'a Text,
    pub depth: Depth,
    pub kind: RelaidKind,
    pub what: &'a str,
    /// The textures the companion's file had that this version can't use: their ids stay theirs.
    pub unused_ids: Option<&'a [Value]>,
    /// Whether a reduction's note points to depth 32.
    pub depth_hint: bool,
    /// The ship's companion and the source images read, for the pictures of the slots that empty to stay with their textures; None leaves that to the caller.
    pub keep: Option<(&'a Companion, &'a SurfaceSources)>,
}

#[derive(Clone)]
pub struct WriteSheetResult {
    pub design: Arc<Design>,
    pub entry: Arc<SurfaceEntry>,
    pub slot: u8,
    pub freed: Vec<u8>,
    pub notes: Vec<String>,
}

/// The bits a depth names, None for auto.
pub(crate) fn bits_of(d: Depth) -> Option<u8> {
    match d {
        Depth::Auto => None,
        Depth::One => Some(1),
        Depth::Eight => Some(8),
        Depth::ThirtyTwo => Some(32),
    }
}

/// Slots as a sentence lists them.
fn listed_slots(s: &[u8]) -> String {
    s.iter().map(u8::to_string).collect::<Vec<_>>().join(", ")
}

/// The game's textures that what `faces` show now was made from: a sheet baked of it holds their pixels.
fn baked_from(palette: &[Slot], entry: &SurfaceEntry, faces: &[LaidFace]) -> Result<Option<crate::companion::game_textures::GameIds>, SohError> {
    let mut all = vec![];
    for t in entry.textures.iter().filter(|t| t.game.is_some()) {
        let Some(place) = t.place else { continue };
        let Some(png) = palette.get(usize::from(place.slot)).filter(|s| has_image(s)).and_then(|s| s.image.as_ref()) else { continue };
        let [w, h] = crate::texture::image::png_size(&png.png.bytes)?;
        for x in faces {
            if u16::from(slot_of_face((&x.at.f.mesh, x.at.f.face))?) == place.slot && place.rect.is_none_or(|r| crate::texture::surface_state::in_rect(&x.at, &r.map(f64::from), w, h)) {
                all.push(t);
                break;
            }
        }
    }
    Ok(crate::companion::game_textures::joined(all.into_iter()))
}

/// A new sheet put on the palette, as one step's design and list: `faces` (each with its UVs on the sheet) move to its
/// slot, the lowest slot they empty that isn't pinned, else a slot no face uses that isn't pinned (one holding nothing
/// first), else refused; every other slot they empty that isn't pinned is freed with the game's default (freed_slot,
/// R7), and the textures placed there lose their place, with `keep` not their pictures. The sheet joins the list as a Picture named `name`, its source
/// `relaid(.., kind)`'s file, kept unsaved. Answers the design, the list, the slot, the slots freed and the notes.
pub fn write_sheet(d: &Arc<Design>, entry: &Arc<SurfaceEntry>, faces: &[LaidFace], sheet: &Image, o: &WriteSheetO<'_>) -> Result<WriteSheetResult, SohError> {
    let palette = &d.head.header.slots;
    let what = o.what;
    let others = others_on_slots(d, &faces.iter().map(|x| face_key(&x.at)).collect(), what)?;
    let pinned = |s: u8| entry.pins.contains(&s);
    let was = slots_of(faces.iter().map(|x| &x.at))?;
    let mut emptied: Vec<u8> = was.iter().copied().filter(|s| others[usize::from(*s)] == 0).collect();
    emptied.sort_unstable();
    let rank = |s: u8| if has_image(&palette[usize::from(s)]) { 2 } else if s == 1 { 3 } else { 1 };
    let free = || (0..PALETTE_SIZE as u8).filter(|s| !pinned(*s) && others[usize::from(*s)] == 0 && !was.contains(s) && !has_image(&palette[usize::from(*s)])).min_by_key(|s| (rank(*s), *s));
    let Some(slot) = emptied.iter().copied().find(|s| !pinned(*s)).or_else(free) else {
        return Err(SohError::new(format!("{what}: no slot is free for the new sheet (every slot not pinned holds faces this doesn't move). Free a slot or unpin one. Nothing was changed.")).for_room(1));
    };
    let freed: Vec<u8> = emptied.iter().copied().filter(|s| *s != slot && !pinned(*s)).collect();
    let stored = stored_image(sheet, o.depth, false)?;
    let png = stored.to_png(&PngOptions { depth: Some(o.depth), ..PngOptions::default() })?;
    let mut notes: Vec<String> = vec![];
    let name = o.name;
    // Colors the depth can't hold (several palettes merged, the bake's blends): reduced, and said with the error. A
    // reduction always changes a pixel, so an equal picture is the sheet itself.
    if stored.data != sheet.data {
        let r = reduction_figures(sheet, &stored);
        let depth = bits_of(o.depth).map_or("stored".to_string(), |b| format!("{b}-bit"));
        notes.push(format!(
            "{name} came out with {} colors, more than its {depth} depth holds, so it was reduced to {}: over its islands' texels, worst error {} of 255, mean {}, {}% of them changed.{}",
            thousands(sheet.color_count() as f64), thousands(stored.color_count() as f64), r.worst, to_fixed(r.mean, 2), to_fixed(r.changed_pct, 1),
            if o.depth_hint { " Depth 32 keeps every color." } else { "" }
        ));
    }
    let mut slots = palette.clone();
    for s in &freed {
        slots[usize::from(*s)] = freed_slot(*s);
    }
    slots[usize::from(slot)] = Slot { tex_lib_id: 0, image: Some(Stored::new(&png)), name: Some(name.to_units().into()) };
    let design = with_header(d, Header { slots, ..(*d.head.header).clone() })?;
    let changes: Vec<WriteFacesChange> = faces.iter().map(|x| WriteFacesChange { at: x.at.clone(), slot: Some(slot), uvs: Some(x.uvs.clone()) }).collect();
    let design = write_faces(&design, &changes)?;
    let game = baked_from(palette, entry, faces)?;
    let mut kept = entry.clone();
    if let Some((c, sources)) = o.keep {
        for s in std::iter::once(slot).chain(freed.iter().copied()) {
            let off = image_gone(what, d, c, &kept, s, Some(sources))?;
            notes.extend(off.notes());
            kept = off.entry;
        }
    }
    let entry = &kept;
    let mut t = SurfaceTexture {
        id: next_texture_id(entry, o.unused_ids),
        name: name.clone(),
        // Until the sheet has a file, so relaid takes its name.
        source: TextureSource::Slot(u16::from(slot)),
        depth: o.depth,
        dither: false,
        repeats: false,
        place: Some(TexturePlace { slot: u16::from(slot), rect: None }),
        crop: None,
        source_hash: None,
        pictures: None,
        from: None,
        trim: None,
        game,
        no_source: false,
        extra: None,
    };
    let file = Text::from(relaid(entry, &t, Some(o.kind)));
    t.source = TextureSource::File { file: file.clone(), original: None };
    let mut textures = (*entry.textures).clone();
    for x in &mut textures {
        if x.place.as_ref().is_some_and(|p| p.slot == u16::from(slot) || freed.iter().any(|s| u16::from(*s) == p.slot)) {
            x.place = None;
        }
    }
    textures.push(t);
    let kept_pinned: Vec<u8> = emptied.iter().copied().filter(|s| *s != slot && pinned(*s)).collect();
    if !freed.is_empty() {
        let (slots, are) = if freed.len() == 1 { ("Slot", "is") } else { ("Slots", "are") };
        notes.push(format!("{slots} {} {are} free now.", listed_slots(&freed)));
    }
    if !kept_pinned.is_empty() {
        let l = listed_slots(&kept_pinned);
        notes.push(if kept_pinned.len() == 1 {
            format!("Slot {l} is pinned, so it keeps what it holds, though no face uses it now.")
        } else {
            format!("Slots {l} are pinned, so they keep what they hold, though no face uses them now.")
        });
    }
    let mut unsaved = entry.unsaved.as_deref().cloned().unwrap_or_default();
    unsaved.insert(file, Arc::from(to_base64(&sheet.to_png(&PngOptions { depth: Some(Depth::ThirtyTwo), ..PngOptions::default() })?)));
    let entry = Arc::new(SurfaceEntry { textures: Arc::new(textures), unsaved: Some(Arc::new(unsaved)), ..(**entry).clone() });
    Ok(WriteSheetResult { design, entry, slot, freed, notes })
}

/// An island to give texels of its own: its UVs as laid now, those its look comes from, and its scale from region px.
pub struct RelaidIsland<'a> {
    pub x: &'a Laying,
    pub before: &'a [[Vec2; 3]],
    pub s: f64,
}

#[derive(Clone)]
pub struct RelaidOwnTexelsResult {
    pub design: Arc<Design>,
    pub entry: Arc<SurfaceEntry>,
    pub notes: Vec<String>,
    pub size: Vec2,
    pub fit: f64,
    pub uvs: Vec<Vec<[Vec2; 3]>>,
    pub slot: u8,
}

/// UVs as stored taken to the texture's own 0-1.
fn local_of(r: &Region) -> impl Fn(Tri) -> Tri + Copy + 'static {
    let piece = r.rect.as_ref().map(|rect| to_piece(rect, r.sw, r.sh));
    move |t| piece.as_ref().map_or(t, |f| [f(&t[0]), f(&t[1]), f(&t[2])])
}

/// Islands of region `r`'s texture that its free space can't hold (or holds only squeezed past FIT_PINNED_MIN) given
/// texels of their own on a new sheet, their look baked in: Unwrap for Painting's path (pack_sheet, bake_sheet,
/// write_sheet), shared by Unwrap and Pack. Each of `list` is an island (`x`, its UVs as laid now), its faces' UVs before
/// (`before`, the look's source) and its scale `s` from region px. A pinned island keeps its UVs: the new sheet is the
/// old sheet's size (sw x sh, a piece's whole sheet), and the island lies at the texels its UVs name there, its block its
/// own bounds on the sheet. Refused only when the palette has no slot left. Answers the design, the entry, the note, and
/// the sheet's size, fit and each island's new UVs.
pub fn relaid_own_texels(design: &Arc<Design>, c: &Companion, entry: &Arc<SurfaceEntry>, r: &Region, list: &[RelaidIsland<'_>], sources: &SurfaceSources, what: &str) -> Result<RelaidOwnTexelsResult, SohError> {
    let pic = picture_of(&r.t, &design.head.header.slots, sources, entry, design)?;
    let lost = pic.as_ref().is_some_and(|p| p.lost == Some(true));
    let src = pic.map(|p| Arc::new(LookSource { key: r.t.id.clone(), img: p.img, repeats: false }));
    if let TextureSource::Stack(_) = r.t.source {
        movable_stack(entry, &r.t, what)?;
    }
    let (local, px, [sw, sh]) = (local_of(r), to_px(r), [r.sw, r.sh]);
    let sheet_px = |q: Vec2| [q[0] * sw, (1.0 - q[1]) * sh];
    let mut islands: Vec<SheetIsland> = vec![];
    for RelaidIsland { x, before, s } in list {
        let mut from = 0;
        let faces = x
            .at
            .iter()
            .map(|at| {
                let n = tris_len(at);
                from += n;
                SheetIslandFace { at: at.clone(), src: src.clone(), before: before[from - n..from].iter().map(|t| local(*t)).collect() }
            })
            .collect();
        let isl = SheetIsland { id: x.id.clone(), faces, ..SheetIsland::default() };
        islands.push(if x.pinned {
            let [x0, y0, x1, y1] = extent_of(x.uvs.iter().flatten().map(|q| sheet_px(*q)));
            let (bx, by) = (js_max(0.0, js_min(sw - 1.0, x0.floor())), js_max(0.0, js_min(sh - 1.0, y0.floor())));
            let (ex, ey) = (js_max(bx + 1.0, js_min(sw, x1.ceil())), js_max(by + 1.0, js_min(sh, y1.ceil())));
            let place = |q: Vec2| {
                let p = sheet_px(q);
                [p[0] - bx, p[1] - by]
            };
            SheetIsland { shape: x.uvs.iter().map(|t| t.map(place)).collect(), pinned: Some([bx, by]), frame: Some([ex - bx, ey - by]), ..isl }
        } else {
            SheetIsland { shape: x.uvs.iter().map(|t| t.map(|q| px(&q).map(|v| v * s))).collect(), ..isl }
        });
    }
    let area = islands.iter().fold(0.0, |a, isl| {
        let [x0, y0, x1, y1] = extent_of(isl.shape.iter().flatten().copied());
        a + (x1 - x0 + 16.0) * (y1 - y0 + 16.0)
    });
    let pinned_any = list.iter().any(|i| i.x.pinned);
    let packed = pack_sheet(&islands, area.sqrt(), f64::from(IMAGE_WRITE_LIMIT_PX), what, pinned_any.then_some([sw, sh]))?;
    let image = bake_sheet(&packed.size, &islands, &packed.uvs)?;
    let faces = laid_faces(&islands, &packed.uvs);
    let o = WriteSheetO { name: &r.t.name, depth: r.t.depth, kind: RelaidKind::Relaid, what, unused_ids: None, depth_hint: true, keep: Some((c, sources)) };
    let mut w = write_sheet(design, entry, &faces, &image, &o)?;
    if let Some(layered) = layered_sheet(&w, entry, &islands, &packed.uvs, &packed.size, what)? {
        w.design = layered.design;
        w.entry = layered.entry;
        w.notes.extend(layered.notes);
    }
    let scaled = if packed.fit < 1.0 { format!(", scaled to {}%", to_fixed(packed.fit * 100.0, 0)) } else { String::new() };
    let [width, height] = packed.size;
    let mut notes = vec![format!("The islands of {} didn't fit its free space, so they got texels of their own on a new {width} x {height} px sheet in slot {}, their look kept{scaled}.", r.t.name, w.slot)];
    if lost {
        notes.push(lost_note(&[r.t.name.to_string()]));
    }
    notes.extend(w.notes);
    Ok(RelaidOwnTexelsResult { design: w.design, entry: w.entry, notes, size: packed.size, fit: packed.fit, uvs: packed.uvs, slot: w.slot })
}

/// A face's 3D area.
pub fn face_area_ft((m, face): FaceOf<'_>) -> f64 {
    m.shape.pos.view().tris_of(m.tris(face)).fold(0.0, |a, [p, q, s]| a + length_hypot(&cross(&sub(q, p), &sub(s, p))) / 2.0)
}

/// The memory the images of `slots` (those an edit empties, each once) take now: what freeing or replacing them gives back.
pub fn slot_bytes(d: &Design, slots: &[u8]) -> f64 {
    let once = slots.iter().enumerate().filter(|(i, s)| !slots[..*i].contains(s));
    once.fold(0.0, |n, (_, s)| n + palette_image_bytes(d.head.header.slots.get(usize::from(*s)).and_then(|s| s.image.as_ref()).map(|i| &i.png.bytes[..])))
}

#[derive(Clone)]
pub struct SheetForResult {
    pub px_per_ft: f64,
    pub side: f64,
    pub max_side: f64,
    pub notes: Vec<String>,
}

/// A sheet's side and density at the depth it will be stored at: Auto's (auto_density, with the memory the emptied slots
/// give back), or `density` px per foot on the sheet the area asks, with a note when that sheet takes more memory or
/// compressed size than the design has left. `max_side`: how far packing may grow it.
pub fn sheet_for(d: &Arc<Design>, c: &Arc<Companion>, area_ft2: f64, role: DensityRole, density: OrAuto, depth: f64, released_bytes: f64) -> Result<SheetForResult, SohError> {
    let a = auto_density(d, c, area_ft2, role, depth, Some(released_bytes))?;
    let OrAuto::Is(density) = density else { return Ok(SheetForResult { px_per_ft: a.px_per_ft, side: a.sheet_px[0], max_side: a.max_side_px, notes: a.notes }) };
    let limit = f64::from(IMAGE_WRITE_LIMIT_PX);
    let side = js_min(limit, side_up8((area_ft2 / AUTO_PACK_FILL).sqrt() * density));
    let mut notes = vec![];
    if side > a.max_side_px {
        notes.push(format!(
            "At {} px per foot the sheet takes about {} texels, past the {} the design's memory and compressed size left allow at {depth}-bit; Auto would keep under them.",
            to_js_string(density), thousands(side * side), thousands(a.max_side_px * a.max_side_px)
        ));
    }
    Ok(SheetForResult { px_per_ft: density, side, max_side: limit, notes })
}

/// A line for each game limit the design is over after an edit: memory, or the quick compressed figure. One that can't be
/// worked out has no figure to state.
pub fn limit_notes(d: &Arc<Design>) -> Result<Vec<String>, SohError> {
    let mut out = vec![];
    if let Some(m) = safe_memory(d)?.filter(|m| *m > MAX_MEMORY_BYTES) {
        out.push(format!("The design is over the game's memory limit now: {} of {} bytes. Lower the density, or choose a smaller depth.", thousands(m), thousands(MAX_MEMORY_BYTES)));
    }
    let quick = CompressedSizeOptions { rule: None, zlib: None, exact: Some(false) };
    if let Some(k) = guarded(|| compressed_size_check(d, &quick).map(Some), None)?.filter(|k| k.shown > k.shown_limit) {
        out.push(format!("The design is over the game's compressed size limit now: about {} of {} bytes. Lower the density, or choose a smaller depth.", thousands(k.shown), thousands(k.shown_limit)));
    }
    Ok(out)
}

/// The memory and compressed size before and after, and the limits the design is over: the notes an edit making a sheet adds (R7).
pub fn sheet_cost_notes(before: &Arc<Design>, after: &Arc<Design>) -> Result<Vec<String>, SohError> {
    let mut notes = cost_notes(safe_memory(before)?, safe_memory(after)?, safe_compressed(before)?, safe_compressed(after)?);
    notes.extend(limit_notes(after)?);
    Ok(notes)
}

/// Faces with pinned islands (atlas and painting, ruling R30): on a picture, the whole texture's faces go in as one block
/// where they lie on it (`pinned` at its rect's place, never scaled). On a repeating texture, a library texture or none,
/// "where it lies" means nothing on a new sheet, so the callers refuse it by name.
pub fn block_of(r: &Region, faces: Vec<SheetIslandFace>) -> SheetIsland {
    let to_region = to_px(r);
    SheetIsland {
        id: format!("{}/block", r.t.id),
        shape: faces.iter().flat_map(|x| uvs_of(&x.at.f)).map(|t| t.map(|q| to_region(&q))).collect(),
        faces,
        pinned: Some(r.rect.map_or([0.0; 2], |r| [r[0], r[1]])),
        frame: Some([r.w, r.h]),
        ..SheetIsland::default()
    }
}

/// Refuses two pinned blocks that overlap where they lie: both can't keep their place on one sheet.
pub fn check_blocks(islands: &[SheetIsland], what: &str) -> Result<(), SohError> {
    let pinned: Vec<(&str, Vec2, Rect)> = islands.iter().filter_map(|i| Some((i.id.split('/').next()?, i.pinned?, bounds_of(i)))).collect();
    for (i, (a, pa, ba)) in pinned.iter().enumerate() {
        for (b, pb, bb) in &pinned[i + 1..] {
            if pa[0] < pb[0] + bb.w && pb[0] < pa[0] + ba.w && pa[1] < pb[1] + bb.h && pb[1] < pa[1] + ba.h {
                return Err(SohError::new(format!("{what}: {a} and {b} each hold a pinned island, and where they lie on their own pictures they overlap, so both can't keep their place on one sheet. Unpin one. Nothing was changed.")));
            }
        }
    }
    Ok(())
}

/// The role of faces' parts: 'kit' when every one is a kit piece or prop, else 'hull'.
pub fn role_of(d: &Arc<Design>, c: &Arc<Companion>, parts: impl IntoIterator<Item = PartId>) -> DensityRole {
    let mut seen = HashSet::new();
    if parts.into_iter().filter(|p| seen.insert(*p)).all(|p| is_kit_part(d, c, p)) { DensityRole::Kit } else { DensityRole::Hull }
}

// ------------------------------------------------------------------ the atlas

/// What an atlas would do: its textures, faces, sheet, density, waste and costs, the slots it frees, tiling baked flat, faces refused, notes.
#[derive(Clone)]
pub struct AtlasPlan {
    pub textures: Vec<Text>,
    pub faces: usize,
    pub sheet_px: Vec2,
    pub px_per_ft: f64,
    pub waste: f64,
    pub decoded_bytes: f64,
    pub compressed_bytes: f64,
    pub freed_slots: Vec<u8>,
    pub tiling_lost: Vec<AtlasPlanTilingLost>,
    pub refused: Vec<AtlasPlanRefused>,
    pub notes: Vec<String>,
}

#[derive(Clone)]
pub struct AtlasPlanTilingLost {
    pub texture: Text,
    pub px_per_ft: f64,
}

#[derive(Clone, PartialEq)]
pub struct AtlasPlanRefused {
    pub part: PartId,
    pub why: String,
}

#[derive(Clone, Default)]
pub struct AtlasOptions {
    /// Px per foot on the sheet, or 'auto' (the default: auto_density).
    pub density: Option<OrAuto>,
    /// The sheet's depth: 'auto' (the default: the richest the textures it takes are stored at), 1, 8 or 32.
    pub depth: Option<Depth>,
    /// The sheet's name on the texture list: 'Atlas' by default.
    pub name: Option<Text>,
    pub sources: Option<SurfaceSources>,
}

/// Which faces go into the atlas: these, or every face of these textures.
#[derive(Clone)]
pub enum AtlasTexturesTarget {
    Faces(Vec<UvSelection>),
    Textures(Vec<Text>),
}

/// An atlas worked out: the plan, the sheet, and the design and list after (None when it refuses faces).
struct Built {
    plan: AtlasPlan,
    image: Image,
    after: Option<(Arc<Design>, Arc<SurfaceEntry>)>,
}

/// A word for one or for more.
fn either<'a>(n: usize, one: &'a str, many: &'a str) -> &'a str {
    if n == 1 { one } else { many }
}

/// Everything an atlas works out.
fn build_atlas(d: &Arc<Design>, c: &Arc<Companion>, target: &AtlasTexturesTarget, opts: &AtlasOptions, what: &str) -> Result<Built, SohError> {
    let entry = surface_of(d, c)?;
    let palette = &d.head.header.slots;
    let none = SurfaceSources::new();
    let sources = opts.sources.as_ref().unwrap_or(&none);
    // ---- the faces
    let mut faces: Vec<FaceAt> = vec![];
    let mut notes: Vec<String> = vec![];
    match target {
        AtlasTexturesTarget::Faces(sel) => {
            for m in resolve_selection(d, sel, what)? {
                faces.extend(m.picked.iter().map(|i| FaceAt { part: m.part, state: m.state, face: *i, f: MeshFace { mesh: m.faces.clone(), face: *i } }));
                let over = m.skipped.iter().filter(|s| s.why.contains("overlay")).count();
                if over > 0 {
                    notes.push(format!("{over} overlay {} of part {} left on {} own sheet: overlays never go into an atlas.", either(over, "face", "faces"), m.part, either(over, "its", "their")));
                }
            }
        }
        AtlasTexturesTarget::Textures(ids) => {
            let by_slot = faces_by_slot(d, what)?;
            for id in ids {
                let (t, slot) = listed_texture(&entry, id, what, "")?;
                let whole = t.place.as_ref().is_none_or(|p| p.rect.is_none());
                for at in by_slot.get(slot).into_iter().flatten() {
                    if whole || region_of(d, &entry, at)?.is_some_and(|r| r.t.id == *id) {
                        faces.push(at.clone());
                    }
                }
            }
        }
    }
    if faces.is_empty() {
        return Err(SohError::new(format!("{what}: the target holds no face. Nothing was changed.")));
    }
    // ---- the same face in a part's other states (ruling R5's rule, same_state_face): it leaves the old slot with its
    // state's face, so no state of a door or landing gear is left on a slot the atlas frees.
    let mut have: HashSet<FaceKey> = faces.iter().map(face_key).collect();
    let mut more: Vec<FaceAt> = vec![];
    for x in &faces {
        let (Some(state), Some(p)) = (x.state, d.parts.held(x.part)) else { continue };
        for m in decode_state_meshes(p)?.iter().flat_map(|b| b.meshes.iter()) {
            let k = (x.part, Some(m.state), x.face);
            if m.state == state || x.face >= m.mesh.faces() || have.contains(&k) || !same_state_face(p.ty, (&x.f.mesh, x.f.face), (&m.mesh, x.face))? {
                continue;
            }
            have.insert(k);
            more.push(FaceAt { part: x.part, state: Some(m.state), face: x.face, f: MeshFace { mesh: m.mesh.clone(), face: x.face } });
        }
    }
    if !more.is_empty() {
        notes.push(format!("{} {} of the same parts' other states came along (the same face in each state).", more.len(), either(more.len(), "face", "faces")));
    }
    faces.extend(more);
    // ---- refused: Decal parts, overlays, faces with no pixels the design holds
    let mut refused: Vec<AtlasPlanRefused> = vec![];
    let refuse = |refused: &mut Vec<AtlasPlanRefused>, part: PartId, why: String| {
        let r = AtlasPlanRefused { part, why };
        if !refused.contains(&r) {
            refused.push(r);
        }
    };
    let items: Vec<FacesBehindItem> = faces.iter().map(|x| FacesBehindItem { part: x.part, face: x.f.clone() }).collect();
    let behind = faces_behind(d, &items, OVERLAY_GAP_FT)?;
    let mut regions: JsMap<Text, Region> = JsMap::new();
    let mut kept: JsMap<Text, Vec<FaceAt>> = JsMap::new();
    // The kept faces in the order they came, for what is summed over them all.
    let mut order: Vec<(FaceAt, Text)> = vec![];
    for (x, behind) in faces.into_iter().zip(behind) {
        if d.parts.held(x.part).is_some_and(|p| matches!(p.ty, DECAL | DECAL_JIG)) {
            refuse(&mut refused, x.part, "a Decal, and overlays never go into an atlas: it keeps its own sheet".to_string());
            continue;
        }
        if behind {
            refuse(&mut refused, x.part, format!("an overlay (a face of it lies within {OVERLAY_GAP_FT} ft of a face behind it), and overlays never go into an atlas"));
            continue;
        }
        let Some(r) = region_of(d, &entry, &x)? else {
            let s = slot_of_face((&x.f.mesh, x.f.face))?;
            refuse(&mut refused, x.part, if s == 1 && !has_image(&palette[1]) {
                "its faces show the hull material, whose pixels the design doesn't hold".to_string()
            } else {
                format!("its faces show slot {s}, a library texture whose pixels the design doesn't hold")
            });
            continue;
        };
        kept.get_or_set(r.t.id.clone(), Vec::new).push(x.clone());
        order.push((x, r.t.id.clone()));
        regions.set(r.t.id.clone(), r);
    }
    // ---- pinned islands: a picture's go in as blocks; a repeating texture's are refused
    let mut pinned: HashSet<FaceKey> = HashSet::new();
    for list in by_mesh(order.iter().map(|x| &x.0)) {
        let mut picked: Vec<u32> = list.iter().map(|x| x.face).collect();
        picked.sort_unstable();
        let m = MeshSelection { part: list[0].part, state: list[0].state, faces: list[0].f.mesh.clone(), picked, geoms: JsMap::new(), skipped: vec![] };
        pinned.extend(pinned_faces_of(&m, UvLayer::Base, c)?.iter().map(|i| (m.part, m.state, *i)));
    }
    for (x, id) in &order {
        let Some(r) = regions.get(id).filter(|r| r.t.repeats && pinned.contains(&face_key(x))) else { continue };
        refuse(&mut refused, x.part, format!("an island of it holds a pinned corner on {}, which repeats, so it has no place to keep on a new sheet; unpin it or leave it out", r.t.name));
    }
    // Each picture once; a uniform one (one color everywhere, alpha included) and the faces of a picture painted flat (all
    // their corners on one UV) show one color each, so they take one texel apiece and no share of the sheet's area.
    let mut pics: JsMap<Text, Option<Picture<'_>>> = JsMap::new();
    for r in regions.values() {
        pics.set(r.t.id.clone(), picture_of(&r.t, palette, sources, &entry, d)?);
    }
    let pic_of = |r: &Region| pics.get(&r.t.id).and_then(Option::as_ref);
    let is_stack = |r: &Region| matches!(r.t.source, TextureSource::Stack(_));
    // ---- the depth it will be stored at ('auto': the richest its textures are stored at, or would be now for one painted
    // in layers since), then the density and sheet
    let stored_depths: Vec<f64> = regions
        .values()
        .map(|r| {
            let q = palette[usize::from(r.slot)].image.as_ref().map_or(32.0, |i| png_q_image_depth(&i.png.bytes));
            if q == 1.0 && is_stack(r) && pic_of(r).is_some_and(|p| p.img.color_count() > 2) { 8.0 } else { q }
        })
        .collect();
    let sheet_depth = match opts.depth.unwrap_or(Depth::Auto) {
        Depth::Auto if stored_depths.iter().any(|q| *q != 1.0 && *q != 8.0) => Depth::ThirtyTwo,
        Depth::Auto if stored_depths.contains(&8.0) => Depth::Eight,
        Depth::Auto => Depth::One,
        d => d,
    };
    let bits = bits_of(sheet_depth).unwrap_or(32);
    let lost: Vec<String> = regions.values().filter(|r| pic_of(r).is_some_and(|p| p.lost == Some(true))).map(|r| r.t.name.to_string()).collect();
    if !lost.is_empty() {
        notes.push(lost_note(&lost));
    }
    // A picture painted in layers is reduced as a commit would: what that can't keep of them is said, as Pack says it.
    for p in regions.values().filter_map(pic_of) {
        if let Some(stored) = &p.stored {
            notes.extend(stored(&p.img).notes);
        }
    }
    let painted: Vec<String> = regions.values().filter(|r| is_stack(r)).map(|r| r.t.name.to_string()).collect();
    if !painted.is_empty() {
        let n = painted.len();
        notes.push(format!(
            "{} {} painted in layers, and the atlas takes {} look flattened to one picture. The layers stay on the texture list, with {}.",
            painted.join(", "), either(n, "is", "are"), either(n, "its", "their"), either(n, &painted[0], "those textures")
        ));
    }
    let mut uniform_ids: HashSet<&Text> = HashSet::new();
    for r in regions.values().filter(|r| !r.t.repeats) {
        if let Some(p) = pic_of(r) {
            if is_uniform(&p.img)? {
                uniform_ids.insert(&r.t.id);
            }
        }
    }
    let flat_at = |x: &FaceAt, r: &Region| !r.t.repeats && one_point(uvs_of(&x.f));
    let mut area = 0.0;
    for (x, id) in &order {
        if !uniform_ids.contains(id) && !regions.get(id).is_some_and(|r| flat_at(x, r)) {
            area += face_area_ft((&x.f.mesh, x.f.face));
        }
    }
    let role = role_of(d, c, order.iter().map(|x| x.0.part));
    let all: Vec<FaceAt> = order.iter().map(|x| x.0.clone()).collect();
    let sheet0 = sheet_for(d, c, js_max(area, 1e-6), role, opts.density.unwrap_or(OrAuto::Auto), f64::from(bits), released_bytes(d, &entry, &all, what)?)?;
    notes.extend(sheet0.notes);
    let px = sheet0.px_per_ft;
    // ---- the islands, texture by texture
    let mut islands: Vec<SheetIsland> = vec![];
    let mut tiling_lost: Vec<AtlasPlanTilingLost> = vec![];
    let mut blocks: Vec<String> = vec![];
    for r in regions.values() {
        let id = &r.t.id;
        let mine = kept.get(id).map_or(&[][..], |v| &v[..]);
        let Some(pic) = pics.get_mut(id).and_then(Option::take) else {
            mine.iter().for_each(|x| refuse(&mut refused, x.part, format!("its faces show {}, which has no picture to copy", r.t.name)));
            continue;
        };
        let src = Arc::new(LookSource { key: id.clone(), img: pic.img, repeats: r.t.repeats });
        let local = local_of(r);
        let sheet_face = |x: &FaceAt| SheetIslandFace { at: x.clone(), src: Some(src.clone()), before: uvs_of(&x.f).map(local).collect() };
        if r.t.repeats {
            // Tiled: laid at the density from the faces' shape (charts), its tiling baked flat.
            let (w, h) = (f64::from(src.img.width), f64::from(src.img.height));
            let a = mine.iter().flat_map(|x| uvs_of(&x.f)).fold(0.0, |a, t| {
                let [p, q, s] = t.map(|v| [v[0] * w, v[1] * h]);
                a + tri_area(&p, &q, &s)
            });
            let ft = mine.iter().fold(0.0, |a, x| a + face_area_ft((&x.f.mesh, x.f.face)));
            tiling_lost.push(AtlasPlanTilingLost { texture: id.clone(), px_per_ft: if ft > 0.0 { (a / ft).sqrt() } else { 0.0 } });
            for list in by_mesh(mine) {
                let given: Vec<LayoutChartsGiven> = list.iter().map(|x| LayoutChartsGiven { face: x.f.clone() }).collect();
                let lay = layout_charts(&given, 1.0, DEFAULT_CREASE_DEG, None);
                for (ci, ch) in lay.charts.iter().enumerate() {
                    let state = list[0].state.map_or("-".to_string(), |s| s.0.to_string());
                    islands.push(SheetIsland {
                        id: format!("{id}/{}/{state}/chart {ci}", list[0].part),
                        faces: ch.iter().map(|k| sheet_face(list[*k as usize])).collect(),
                        shape: ch.iter().filter_map(|k| lay.layout.get(k)).flatten().map(|t| std::array::from_fn(|k| [t[k][0] * px, -t[k][1] * px])).collect(),
                        ..SheetIsland::default()
                    });
                }
            }
            continue;
        }
        // A picture: a pinned island holds its whole texture in place as one block; else its islands keep
        // their shape, each at the density.
        if mine.iter().any(|x| pinned.contains(&face_key(x))) {
            blocks.push(r.t.name.to_string());
            islands.push(block_of(r, mine.iter().map(sheet_face).collect()));
            continue;
        }
        if uniform_ids.contains(id) {
            islands.push(point_island(format!("{id}/uniform"), mine.iter().map(sheet_face).collect(), color_at(&src.img, &[0.5, 0.5])));
            continue;
        }
        // Faces painted flat on the picture: one texel for each color they show.
        let mut flat: JsMap<[u8; 4], Vec<SheetIslandFace>> = JsMap::new();
        let mut rest: Vec<&FaceAt> = vec![];
        for x in mine {
            if !flat_at(x, r) {
                rest.push(x);
                continue;
            }
            let f = sheet_face(x);
            let Some([q, ..]) = f.before.first() else { continue };
            flat.get_or_set(color_at(&src.img, q), Vec::new).push(f);
        }
        for (rgba, faces) in flat.into_entries() {
            islands.push(point_island(format!("{id}/flat {},{},{},{}", rgba[0], rgba[1], rgba[2], rgba[3]), faces, rgba));
        }
        let to_region = to_px(r);
        for list in by_mesh(rest) {
            let sel = UvSelection { part: list[0].part, faces: FacesOrAll::These(list.iter().map(|x| x.face).collect()), state: list[0].state.map(StateOrAll::One), include: Some(UvSelectionInclude::All), fault: None };
            for isl in uv_islands(d, c, &[sel], Some(UvLayer::Base))? {
                let fs: Vec<&FaceAt> = isl.faces.iter().filter_map(|i| list.iter().find(|x| x.face == *i).copied()).collect();
                let mut shape: Vec<Tri> = fs.iter().flat_map(|x| uvs_of(&x.f)).map(|t| t.map(|q| to_region(&q))).collect();
                let a = shape.iter().fold(0.0, |a, [p, q, s]| a + tri_area(p, q, s));
                let ft = fs.iter().fold(0.0, |a, x| a + face_area_ft((&x.f.mesh, x.f.face)));
                // A picture's island goes in at its own texel size, copied texel for texel, unless the sheet's density is below
                // nine tenths of its own: never drawn larger than its picture holds, and never resampled for a few percent (a
                // sign's hard edges blur when resampled).
                let own = (a / ft).sqrt();
                let k0 = if ft > 0.0 && a > 0.0 { px / own } else { 1.0 };
                let fixed = k0 >= PICTURE_COPY_SHARE;
                if !fixed {
                    shape.iter_mut().flatten().flatten().for_each(|v| *v *= k0);
                }
                islands.push(SheetIsland { id: format!("{id}/{}", isl.id), faces: fs.into_iter().map(sheet_face).collect(), shape, fixed, own_px_per_ft: fixed.then_some(own), ..SheetIsland::default() });
            }
        }
    }
    if !blocks.is_empty() {
        let n = blocks.len();
        notes.push(format!(
            "{} {} a pinned island, so {} in as laid, where {} on {} own picture.",
            blocks.join(", "), either(n, "holds", "hold"), either(n, "it goes", "they go"), either(n, "it lies", "they lie"), either(n, "its", "their")
        ));
    }
    check_blocks(&islands, what)?;
    let ids: Vec<Text> = regions
        .keys()
        .filter(|id| {
            let start = format!("{id}/");
            islands.iter().any(|i| i.id.starts_with(&start))
        })
        .cloned()
        .collect();
    let packed = if islands.is_empty() {
        PackSheetResult { size: [1.0, 1.0], fit: 1.0, demoted: false, uvs: vec![] }
    } else {
        pack_sheet(&islands, sheet0.side, sheet0.max_side, what, None)?
    };
    let uvs = &packed.uvs;
    let px_per_ft = px * packed.fit;
    let max_side = to_js_string(sheet0.max_side);
    if packed.fit < 1.0 {
        notes.push(format!(
            "At {} px per foot the faces need more than one sheet of {max_side} x {max_side} px or as many texels; they were scaled to {} px per foot to fit one (the atlas never splits into several sheets, and never writes one over {IMAGE_WRITE_LIMIT_PX} px).",
            to_fixed(px, 2), to_fixed(px_per_ft, 2)
        ));
    }
    if packed.demoted {
        notes.push(format!("The picture islands copied at their own size don't fit one sheet of {max_side} x {max_side} px by themselves, so they were scaled down with the rest, to {}% of their own size.", to_fixed(packed.fit * 100.0, 0)));
    }
    // The islands copied at their own size show their own density, not the sheet's: the readout gives both.
    let own: Vec<f64> = islands.iter().filter(|isl| isl.pinned.is_none()).filter_map(|isl| isl.own_px_per_ft).map(|p| p * if packed.demoted { packed.fit } else { 1.0 }).collect();
    let own_text = if own.is_empty() {
        String::new()
    } else {
        let least = to_fixed(own.iter().fold(f64::INFINITY, |a, x| js_min(a, *x)), 2);
        let most = to_fixed(own.iter().fold(f64::NEG_INFINITY, |a, x| js_max(a, *x)), 2);
        let n = own.len();
        format!("; {n} picture {} copied at {} own size, {least}{} px per foot", either(n, "island", "islands"), either(n, "its", "their"), if most == least { String::new() } else { format!(" to {most}") })
    };
    for t in &tiling_lost {
        let Some(name) = regions.get(&t.texture).map(|r| &r.t.name) else { continue };
        notes.push(format!(
            "{name} repeats across its faces at {} px per foot; on the sheet its tiling is baked flat at {}{}.",
            to_fixed(t.px_per_ft, 2), to_fixed(px_per_ft, 2), if t.px_per_ft > px_per_ft * 1.1 { ", so it loses detail" } else { "" }
        ));
    }
    let image = bake_sheet(&packed.size, &islands, uvs)?;
    let used = uvs.iter().flatten().fold(0.0, |a, [p, q, s]| a + tri_area(p, q, s));
    let mut plan = AtlasPlan {
        textures: ids, faces: order.len(), sheet_px: packed.size, px_per_ft, waste: 1.0 - used, decoded_bytes: 0.0, compressed_bytes: 0.0, freed_slots: vec![], tiling_lost, refused, notes,
    };
    if !plan.refused.is_empty() || islands.is_empty() {
        return Ok(Built { plan, image, after: None });
    }
    let atlas = Text::from("Atlas");
    let name = opts.name.as_ref().unwrap_or(&atlas);
    let laid = laid_faces(&islands, uvs);
    let unused_ids = c.unused.as_ref().and_then(|u| u.surface.as_deref());
    let w = write_sheet(d, &entry, &laid, &image, &WriteSheetO { name, depth: sheet_depth, kind: RelaidKind::Atlas, what, unused_ids, depth_hint: true, keep: Some((c, sources)) })?;
    plan.decoded_bytes = slot_bytes(&w.design, &[w.slot]);
    plan.compressed_bytes = safe_compressed(&w.design)?.unwrap_or(0.0);
    let mut notes = vec![format!(
        "{} faces of {} {} on one {} x {} px sheet ({name}, slot {}, {bits}-bit) at {} px per foot{own_text}; {}% of it left empty; {} bytes decoded.",
        plan.faces, plan.textures.len(), either(plan.textures.len(), "texture", "textures"), packed.size[0], packed.size[1], w.slot, to_fixed(px_per_ft, 2), to_fixed(plan.waste * 100.0, 1), thousands(plan.decoded_bytes)
    )];
    notes.append(&mut plan.notes);
    notes.extend(w.notes);
    notes.extend(limit_notes(&w.design)?);
    plan.notes = notes;
    plan.freed_slots = w.freed;
    let after = moved_pins(&w.entry, &laid, d, UvLayer::Base);
    Ok(Built { plan, image, after: Some((w.design, after)) })
}

/// planAtlas(d, c, target, opts?): what atlasTextures would do, and its sheet, changing nothing: the textures and faces
/// it takes, the sheet's size, density and waste, its decoded bytes and the design's compressed size after (the quick
/// figure, R20), the slots it frees, each repeating texture whose tiling it bakes flat (with its px per foot), and the
/// faces it refuses (overlays, Decal parts, faces with no pixels to copy), by part.
pub fn plan_atlas(d: &Arc<Design>, c: &Arc<Companion>, target: &AtlasTexturesTarget, opts: &AtlasOptions) -> Result<(AtlasPlan, Image), SohError> {
    build_atlas(d, c, target, opts, "can't plan the atlas").map(|b| (b.plan, b.image))
}

/// atlasTextures(target, opts?): one step: the picked faces' (or the textures named) looks on one new sheet. Islands
/// inside a picture keep their shape, faces on a repeating texture are laid at the density (its tiling baked flat), a
/// picture holding a pinned island goes in as one block where it lies (R30); packed by MaxRects with the planner's
/// gutters; every face's look baked in (copied, never lit); faces moved to the sheet's slot; the sheet added as a
/// Picture with its source unsaved; the slots emptied freed (freed_slot, R7). Refuses overlays and Decal faces by name
/// (overlays never bake), and faces with no pixels to copy. The notes give the plan and the design's memory and
/// compressed size before and after.
#[derive(Clone)]
pub struct AtlasTextures {
    pub target: AtlasTexturesTarget,
    pub opts: AtlasOptions,
}

impl Op for AtlasTextures {
    fn label(&self) -> String {
        "Atlas textures".to_string()
    }

    fn sources(&self) -> Option<&SurfaceSources> {
        self.opts.sources.as_ref()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let d = before.design();
        let b = build_atlas(d, before.companion(), &self.target, &self.opts, ATLAS)?;
        if !b.plan.refused.is_empty() {
            let why: Vec<String> = b.plan.refused.iter().map(|r| format!("part {}: {}", r.part, r.why)).collect();
            return Err(SohError::new(format!("{ATLAS}: {}. Nothing was changed. Leave those faces out.", why.join("; "))));
        }
        let Some((design, entry)) = b.after else { return Err(SohError::new(format!("{ATLAS}: the target holds no face to atlas. Nothing was changed."))) };
        // The plan's notes already say which limits the design is over after.
        let costs = cost_notes(safe_memory(d)?, safe_memory(&design)?, safe_compressed(d)?, safe_compressed(&design)?);
        let told = ChangeEvent::unknown().with_notes(b.plan.notes).with_notes(costs);
        Ok(recording_entry(Made::new(design, told), Some(entry)))
    }
}

impl FromValue for AtlasTexturesTarget {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        match faces_or_textures(v, ATLAS)? {
            FacesOrTextures::Faces(v) => Ok(AtlasTexturesTarget::Faces(crate::texture::uv::given_selection(Some(v.clone())))),
            FacesOrTextures::Textures(t) => Ok(AtlasTexturesTarget::Textures(t)),
        }
    }
}

/// A density of an options object: 'auto', or a number above 0. None when left out; the refusal is the caller's.
pub(crate) fn option_density(m: &crate::js::json::Map) -> Result<Option<OrAuto>, ()> {
    match m.get("density") {
        Some(Value::Str(s)) if s == "auto" => Ok(Some(OrAuto::Auto)),
        _ => match option_number(m, "density") {
            None => Ok(None),
            Some(n) if n.is_finite() && n > 0.0 => Ok(Some(OrAuto::Is(n))),
            Some(_) => Err(()),
        },
    }
}

/// A depth of an options object: 'auto', 1, 8 or 32. None when left out; the refusal is the caller's.
pub(crate) fn option_depth(v: Option<&Value>) -> Result<Option<Depth>, ()> {
    match v {
        None | Some(Value::Undef) => Ok(None),
        Some(Value::Str(s)) if s == "auto" => Ok(Some(Depth::Auto)),
        Some(Value::Num(1.0)) => Ok(Some(Depth::One)),
        Some(Value::Num(8.0)) => Ok(Some(Depth::Eight)),
        Some(Value::Num(32.0)) => Ok(Some(Depth::ThirtyTwo)),
        Some(_) => Err(()),
    }
}

impl FromValue for AtlasOptions {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let refuse = |m: &str| SohError::new(format!("{ATLAS}: {m}"));
        let Value::Obj(m) = v else { return Err(refuse("the options are { density?, depth?, name?, sources? }")) };
        let density = option_density(m).map_err(|()| refuse("density is 'auto' or a number of px per foot above 0"))?;
        let depth = option_depth(m.get("depth").filter(|v| **v != Value::Null)).map_err(|()| refuse("depth is 'auto', 1, 8 or 32"))?;
        let name = match m.get("name") {
            None | Some(Value::Undef) => None,
            Some(v) => Some(crate::model::args::units_of(v).filter(|u| !String::from_utf16_lossy(u).trim_matches(is_js_whitespace).is_empty()).map(|u| Text::from_units(&u)).ok_or_else(|| refuse("the name can't be empty"))?),
        };
        Ok(AtlasOptions { density, depth, name, sources: option_sources(m, place)? })
    }
}
