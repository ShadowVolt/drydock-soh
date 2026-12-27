// SPDX-License-Identifier: MIT
//! Overlays follow their hull (build/hull/overlay-follow.ts): when an edit moves or remakes a hull's points, the overlay
//! parts lying over it (panel lines, a Decal part, any part marked as an overlay) move with it, each corner to the same spot
//! on the same triangle at the same height over it. Units are feet. Nothing here is the game's.
//!
//! Why overlays sit off the skin at all: the game offsets a decal only by depth slope (OpenShoresMain@1c4a45c
//! src/lib/atom/entities/vehicles/dasc.cpp:18029-18036), so an overlay face in the hull's own plane fights it; Drydock lays
//! them DECAL_OFFSET_FT off it (texture/decal.rs), and that gap must hold through every edit.
//!
//! The idea is Blender's Surface Deform modifier: each overlay corner is bound to the hull triangle under it by barycentric
//! weights in the triangle's plane and a height along its normal, found when the edit runs (never stored), and put back on
//! the same weights and height of that triangle after the edit. Where the triangle is gone (a cut, a bevel, a merge), the
//! corner is read from the new surface along the old normal (Shrinkwrap's "Keep Above Surface" with an offset), within
//! RESEAT_REACH_FT. The pitfalls, and how they are met:
//! - A corner just past the wall of a cut or of a united solid is beside the skin and stays: put on the wall, it would pull its strip into the hull or off it.
//! - Binding to the wrong side of a thin hull: a corner binds only to a triangle facing the same way as its face.
//! - A solid thing that stands on a hull or touches another is no overlay, however near some of its faces lie: a Mesh part
//!   nobody marked follows only when nearly all of it lies on hulls, or on one other part (`attach_whole`).
//! - A line across the seam of two hulls, one of them moved: each point has one hull that it lies on, and each loose piece of line one that it goes with
//!   (`Bound`), found among all the hulls of the ship and not only among those that move. Nothing of it is kept: before an edit every line lies where the
//!   last one put it, so what it lies on is there to be read (measured on 124 moves in a row, 2026-12-23: under 1% of the points read otherwise).
//! - A part never hosts itself: the hosts are the parts the edit changed, and the overlays are the other parts.
//! - A Parts-level move of the hull leaves a marked overlay's own transform behind: a part marked 'follow' moves rigidly
//!   with a host moved rigidly (no scale), as one part edit (`transform_parts`).
//! - A scale must not scale the height: the height is kept in feet, so a scaled ship keeps its overlays' gap.
//! - Stored normals: the moved corners are relit (`relight_around`), as every edit moving corners relights.
//!
//! The marks a companion keeps on points (UV pins, seams, face marks) go with the points the edit and the follow moved:
//! `CarriedMarks`, which the runner asks (api/index.ts runFollowing's UvMoves).

// The comparisons are the original's, NaN and all.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use super::bodies::bodies_along;
use super::edits::own_mesh;
use super::kernel::closest_on_tri;
use crate::checks::diagnostics_shape::SLIVER_ALTITUDE_FT;
use crate::build::room_owned::looks_after_cut;
use crate::checks::report::box_of_faces;
use crate::companion::face_marks::{marks_after_cut, marks_of_new_parts, marks_over_wrapper};
use crate::companion::surface::surface_of;
use crate::companion::surface_sheets::{lines_of, mark_of, move_sheets, LineNetwork, SheetMove, SheetWent};
use crate::companion::surface_uv::PIN_FT;
use crate::companion::surface_uv_follow::{follow_pins, marks_given_back, move_pins, move_surface_uv, moved_map, trails_on, PinStep, PinTrail};
use crate::companion::{Companion, CompanionKey, IdMap, OverlayMode, SurfaceEntry, UvPin};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{DECAL, HULL, LANDING_GEAR, LIFT, MESH, TURRET};
use crate::format::parts::{Part, PartBody, PartId, PartKind, StateId};
use crate::geometry::normals::Welder;
use crate::geometry::rasterise::FUZZ;
use crate::geometry::relight::relight_around;
use crate::interior::kept::MeshKept;
use crate::js::jsmath::cos;
use crate::js::jsnum::{js_max, js_min};
use crate::js::map::{JsMap, JsSet};
use crate::mesh::{Columns, Mesh};
use crate::model::args::FromValue;
use crate::model::change::{ChangeEvent, ChangeKind, NoteWarning, OverlayFollow};
use crate::model::commands::{no_scale, replace_geometry, transform_parts, ReplaceGeometryOpts};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::hull_motion::{HullMotion, MadeFrom};
use crate::model::index::QuickMap;
use crate::model::mat4::{apply_point, Mat4};
use crate::model::state_parts::{decode_state_meshes, GEAR_EXTENDED, LIFT_CAR};
use crate::model::symmetry_follow::follow_parts;
use crate::model::transform::{is_quad_layout, quad_swapped, reversed};
use crate::planned::Makers;
use crate::texture::uv::{OVERLAY_GAP_FT, OVERLAY_MIN_GAP_FT};
use crate::vec3::{add, cross, dot, length, scale, sub, Moved, Vec3};
use crate::wire::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::f64::consts::PI;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("setOverlay", |a, _| Ok(Arc::new(SetOverlay { part: a.id(0)?, mode: a.typed(1, MARK)? })));
}

/// How far along its old normal a corner whose triangle is gone looks for the new surface, in feet.
/// (A choice.)
pub const RESEAT_REACH_FT: f64 = 0.5;
/// The cosine of 50 degrees: a surface that leans further from the skin than this may be a wall on it (`Surface::is_wall`). A bevel leans by 45.
const WALL_FROM: f64 = 0.643;
/// This near to where it was, a surface that was only cut otherwise is still there. A line on it stays: along the normal from a place at a face's edge one
/// could find the skin behind instead.
const STILL_FT: f64 = 0.01;
/// A corner whose new place is this close to its old one stays exactly where it was (a re-made triangle under it in the
/// same plane): rounding is not a move..
const STAY_FT: f64 = 1e-9;
/// An unmarked part's face counts as an overlay when it faces its host's way within this many degrees (texture/uv.rs
/// `faces_behind`'s rule)..
const PARALLEL_DEG: f64 = 2.0;

/// Pieces of line that hang over a seam by more than this, and more of them than `FEW_PIECES`, are told of.
const OVERHANG_FT: f64 = 0.25;
const FEW_PIECES: usize = 3;

/// The edits whose motion is each point by its place in the faces: they keep the part's faces and their order (scaleShip by R19).
pub const BY_INDEX_OPS: &[&str] = &["scaleShip", "transformDesign", "smoothParts", "flattenParts", "deformPart"];

pub(super) type Tri = [Vec3; 3];

/// One overlay corner bound to a host triangle: where it is in the triangle's plane (weights) and its height over it.
#[derive(Clone)]
pub struct Attachment {
    pub overlay: PartId,
    pub state: Option<StateId>,
    /// The face of the overlay part and the corner (its triangles' corners counted in order, three each).
    pub face: u32,
    pub corner: u32,
    pub host: PartId,
    pub host_state: Option<StateId>,
    /// The host triangle's corners in `before`, as stored.
    pub tri: [Vec3; 3],
    /// The corner's foot on the triangle's plane as weights of its corners (they may be under 0 past an edge).
    pub bary: Vec3,
    /// Its height over the plane, along the triangle's outward normal, in feet.
    pub offset_ft: f64,
    /// Which way the triangle faces out: 1 along cross(b - a, c - a), -1 against it (the game stores triangles clockwise from outside).
    pub side: f64,
}

impl Attachment {
    /// The corner's number in the overlay's mesh.
    fn at(&self, m: &Mesh) -> u32 {
        m.corners(self.face).start + self.corner
    }
}

/// A box, from its low corner to its high one.
#[derive(Clone)]
pub struct BoxArea {
    pub lo: Vec3,
    pub hi: Vec3,
}

impl BoxArea {
    pub(super) fn none() -> BoxArea {
        BoxArea { lo: [f64::INFINITY; 3], hi: [f64::NEG_INFINITY; 3] }
    }

    pub(super) fn grow(&mut self, p: &Vec3) {
        for k in 0..3 {
            self.lo[k] = js_min(self.lo[k], p[k]);
            self.hi[k] = js_max(self.hi[k], p[k]);
        }
    }
}

/// A triangle of a host, as read.
#[derive(Clone, Copy)]
pub(super) struct HostTri {
    part: PartId,
    pub tri: Tri,
    /// Its outward unit normal.
    pub n: Vec3,
    pub side: f64,
}

// ------------------------------------------------------------------ what a part hosts

/// AuScTurret's Base and Gun states (OpenShoresMain@1c4a45c src/lib/data/designs/auscparts.h:9990-9991): game state
/// numbers, not tolerances..
const TURRET_BASE: StateId = StateId(0);
/// The Gun state..
const TURRET_GUN: StateId = StateId(1);

/// The faces a part hosts overlays on: its own, or for a part with states what the game shows of it (review I4 and N2):
/// - a door: the state it stores (the designer draws a door as stored), or its first state with faces when that one has
///   none (a door shown Open is empty; overlays not moving as a door opens is the game's own limit);
/// - landing gear: Extended, as a ship shows its gear (DaSc::SetDesign, OpenShoresMain@1c4a45c
///   src/lib/atom/entities/vehicles/dasc.cpp:13958-13961);
/// - a lift: its Car, the state the game leaves it in so it doesn't disappear (OpenShoresMain@1c4a45c
///   src/lib/data/designs/auscparts.cpp:3723);
/// - a turret: its Base and Gun together, as the designer draws its solid model (OpenShoresMain@1c4a45c
///   src/lib/atom/entities/design/dadesigner.cpp:4349-4359).
///
/// None for a part with neither, or a state body that doesn't decode.
fn host_meshes(p: &Part) -> Option<Vec<&Arc<Mesh>>> {
    if let Some(m) = own_mesh(p) {
        return Some(vec![m]);
    }
    if !matches!(p.body, PartBody::State(_)) {
        return None;
    }
    let b = decode_state_meshes(p).ok()??;
    let of = |st: StateId| b.meshes.iter().find(|m| m.state == st).map(|m| &m.mesh);
    Some(match p.ty {
        LANDING_GEAR => of(GEAR_EXTENDED).into_iter().collect(),
        LIFT => of(LIFT_CAR).into_iter().collect(),
        TURRET => of(TURRET_BASE).into_iter().chain(of(TURRET_GUN)).collect(),
        _ => vec![of(b.current).filter(|m| m.faces() > 0).or_else(|| b.meshes.iter().map(|m| &m.mesh).find(|m| m.faces() > 0))?],
    })
}

/// A triangle's outward unit normal, its side and its area twice, from its stored normals (the game stores triangles
/// clockwise from outside), or None with no area.
fn outward(p: [&Vec3; 3], normals: [&Vec3; 3]) -> Option<(Vec3, f64, f64)> {
    let c = cross(&sub(p[1], p[0]), &sub(p[2], p[0]));
    let l = length(&c);
    if !(l > 0.0) {
        return None;
    }
    let hint = dot(&c, &add(&add(normals[0], normals[1]), normals[2]));
    let side = if hint > 0.0 { 1.0 } else { -1.0 };
    Some((scale(&c, side / l), side, l))
}

/// The outward unit normal of corners `p` on side `side`, or None with no area. With `out`, the outward normal of the host's
/// triangle at those corners after the edit (its stored normals), the side is read from it instead: a mirror carries a
/// triangle's corners in their old order, which winds them the other way round, so the side the binding read would put the
/// overlay inside the host.
pub(super) fn normal_on(p: &Tri, side: f64, out: Option<&Vec3>) -> Option<Vec3> {
    let c = cross(&sub(&p[1], &p[0]), &sub(&p[2], &p[0]));
    let l = length(&c);
    if !(l > 0.0) {
        return None;
    }
    let along = out.map_or(0.0, |o| dot(&c, o));
    Some(scale(&c, (if along > 0.0 { 1.0 } else if along < 0.0 { -1.0 } else { side }) / l))
}

/// Whether the box `b` grown by `grow` and the box from `lo` to `hi` don't meet.
pub(super) fn boxes_apart(b: &BoxArea, lo: &Vec3, hi: &Vec3, grow: f64) -> bool {
    (0..3).any(|k| hi[k] < b.lo[k] - grow || lo[k] > b.hi[k] + grow)
}

pub(super) fn box_of(points: &[&Vec3]) -> BoxArea {
    let mut b = BoxArea::none();
    points.iter().for_each(|p| b.grow(p));
    b
}

/// Every triangle of the parts `ids` in `d` with an area, with its outward normal. With `near`, only those whose box meets
/// that box grown by the length beside it.
pub(super) fn host_tris(d: &Design, ids: impl IntoIterator<Item = PartId>, near: Option<(&BoxArea, f64)>) -> Vec<HostTri> {
    let mut out = vec![];
    for id in ids {
        let Some(meshes) = d.parts.held(id).and_then(|p| host_meshes(p)) else { continue };
        for m in meshes {
            // A mesh whose own box misses is passed over whole.
            if near.is_some_and(|(b, grow)| box_of_faces(m).is_none_or(|own| boxes_apart(b, &own.min, &own.max, grow))) {
                continue;
            }
            for (p, n) in m.shape.pos.view().tris().zip(m.nrm.view().tris()) {
                if near.is_some_and(|(b, grow)| {
                    let own = box_of(&p);
                    boxes_apart(b, &own.lo, &own.hi, grow)
                }) {
                    continue;
                }
                if let Some((n, side, _)) = outward(p, n) {
                    out.push(HostTri { part: id, tri: p.map(|x| *x), n, side });
                }
            }
        }
    }
    out
}

/// The same of faces that are in no ship.
pub(super) fn tris_in(m: &Mesh) -> Vec<HostTri> {
    let tris = m.shape.pos.view().tris().zip(m.nrm.view().tris());
    tris.filter_map(|(p, n)| outward(p, n).map(|(n, side, _)| HostTri { part: PartId(0), tri: p.map(|x| *x), n, side })).collect()
}

// ------------------------------------------------------------------ finding the triangles near a point

/// Host triangles kept in cells of a grid by their boxes grown by a reach, so a point finds the few near it.
pub(super) struct TriCells {
    /// The triangles over few cells, by cell.
    small: Filed,
    /// Those over more, each with its first and last cell, ascending; and by how much larger the cells are that they are
    /// filed in (each step doubles them), by their places in `large`. So none is in more than 8 cells, however large it is
    /// beside the rest.
    large: Vec<(u32, [[i64; 3]; 2])>,
    coarse: BTreeMap<u32, Filed>,
    size: f64,
    /// The cell numbers' range on each axis: a cell's number is its offset from the low end.
    lo: [f64; 3],
    span: [f64; 3],
}

/// A triangle over more cells than this is filed in larger ones.
const MAX_SMALL_CELLS: f64 = 64.0;

/// Numbers filed by cell.
#[derive(Default)]
struct Filed {
    /// Where a cell's numbers are in `held`, by the cell's number.
    cells: QuickMap<u64, (u32, u32)>,
    held: Vec<u32>,
}

impl Filed {
    fn new(mut entries: Vec<(u64, u32)>) -> Filed {
        entries.sort_unstable();
        let mut cells = QuickMap::default();
        let mut at = 0;
        for same in entries.chunk_by(|a, b| a.0 == b.0) {
            cells.insert(same[0].0, (at, at + same.len() as u32));
            at += same.len() as u32;
        }
        Filed { cells, held: entries.into_iter().map(|x| x.1).collect() }
    }

    /// Ascending.
    fn at(&self, cell: u64) -> &[u32] {
        self.cells.get(&cell).map_or(&[], |(a, b)| &self.held[*a as usize..*b as usize])
    }
}

impl TriCells {
    pub(super) fn new(tris: &[HostTri], reach: f64) -> TriCells {
        // Cells about as large as the triangles, and never under the reach, so most triangles sit in few cells.
        let boxes: Vec<BoxArea> = tris.iter().map(|t| box_of(&[&t.tri[0], &t.tri[1], &t.tri[2]])).collect();
        let mut sum = 0.0;
        for b in &boxes {
            sum += (0..3).fold(f64::NEG_INFINITY, |w, k| js_max(w, b.hi[k] - b.lo[k]));
        }
        let size = js_max(js_max(reach, if tris.is_empty() { 1.0 } else { sum / tris.len() as f64 }), 1e-3);
        let mut out = TriCells { small: Filed::default(), large: vec![], coarse: BTreeMap::new(), size, lo: [0.0; 3], span: [1.0; 3] };
        if tris.is_empty() {
            return out;
        }
        // Each triangle's cells, and the range they all lie in.
        let mut all = BoxArea::none();
        let ranges: Vec<[Vec3; 2]> = boxes
            .iter()
            .map(|b| {
                let r = [b.lo.map(|x| ((x - reach) / size).floor()), b.hi.map(|x| ((x + reach) / size).floor())];
                r.iter().for_each(|x| all.grow(x));
                r
            })
            .collect();
        out.lo = all.lo;
        out.span = std::array::from_fn(|k| all.hi[k] - all.lo[k] + 1.0);
        let mut small: Vec<(u64, u32)> = Vec::with_capacity(2 * tris.len());
        let mut coarse: BTreeMap<u32, Vec<(u64, u32)>> = BTreeMap::new();
        for (i, [lo, hi]) in ranges.iter().enumerate() {
            let few = (0..3).map(|k| hi[k] - lo[k] + 1.0).product::<f64>() <= MAX_SMALL_CELLS;
            let [lo, hi] = [lo, hi].map(|c| c.map(|x| x as i64));
            if few {
                each_in(lo, hi, |c| small.push((out.number(c, 0), i as u32)));
                continue;
            }
            // The smallest of the larger cells that it is in at most two of on each axis.
            let [a, b] = [lo, hi].map(|c| out.offsets(c));
            let step = (0..63).find(|n| (0..3).all(|k| (b[k] >> n) - (a[k] >> n) <= 1)).unwrap_or(63);
            let (at, held) = (out.large.len() as u32, coarse.entry(step).or_default());
            each_in(a.map(|x| x >> step), b.map(|x| x >> step), |c| held.push((out.joined(c), at)));
            out.large.push((i as u32, [lo, hi]));
        }
        out.small = Filed::new(small);
        out.coarse = coarse.into_iter().map(|(step, held)| (step, Filed::new(held))).collect();
        out
    }

    /// A cell's offsets from the low end.
    fn offsets(&self, c: [i64; 3]) -> [i64; 3] {
        std::array::from_fn(|k| c[k].wrapping_sub(self.lo[k] as i64))
    }

    /// One number for a cell's offsets.
    fn joined(&self, at: [i64; 3]) -> u64 {
        ((at[0].wrapping_mul(self.span[1] as i64)).wrapping_add(at[1]).wrapping_mul(self.span[2] as i64)).wrapping_add(at[2]) as u64
    }

    /// The number of the cell that holds cell `c` where cells are doubled `step` times.
    fn number(&self, c: [i64; 3], step: u32) -> u64 {
        self.joined(self.offsets(c).map(|x| x >> step))
    }

    /// The triangles whose grown boxes reach p's cell, ascending. `room` is for putting them together, where some are large.
    pub(super) fn near<'a>(&'a self, p: &Vec3, room: &'a mut Vec<u32>) -> &'a [u32] {
        let c = p.map(|x| (x / self.size).floor());
        // A cell outside the range holds nothing (and would have another one's number).
        if !(0..3).all(|k| c[k] >= self.lo[k] && c[k] < self.lo[k] + self.span[k]) {
            return &[];
        }
        let c = c.map(|x| x as i64);
        let small = self.small.at(self.number(c, 0));
        room.clear();
        for (step, filed) in &self.coarse {
            let reaches = |(_, [lo, hi]): &&(u32, [[i64; 3]; 2])| (0..3).all(|k| lo[k] <= c[k] && c[k] <= hi[k]);
            room.extend(filed.at(self.number(c, *step)).iter().map(|i| &self.large[*i as usize]).filter(reaches).map(|l| l.0));
        }
        if room.is_empty() {
            return small;
        }
        room.extend_from_slice(small);
        room.sort_unstable();
        room
    }
}

/// Every cell from `lo` to `hi`.
fn each_in(lo: [i64; 3], hi: [i64; 3], mut f: impl FnMut([i64; 3])) {
    for x in lo[0]..=hi[0] {
        for y in lo[1]..=hi[1] {
            (lo[2]..=hi[2]).for_each(|z| f([x, y, z]));
        }
    }
}

/// Whether `p` is surely more than `limit` from triangle `t`: farther than that from its box on some axis (the distance to
/// the triangle is at least that, the slack far above the rounding). Lets a search skip the exact distance.
pub(super) fn apart_from(p: &Vec3, t: &Tri, limit: f64) -> bool {
    let reach = limit + 1e-9;
    (0..3).any(|k| p[k] < js_min(js_min(t[0][k], t[1][k]), t[2][k]) - reach || p[k] > js_max(js_max(t[0][k], t[1][k]), t[2][k]) + reach)
}

/// Weights of p's foot on the plane of triangle t (any sign).
pub(super) fn plane_weights(t: &Tri, p: &Vec3) -> Vec3 {
    let (v0, v1, v2) = (sub(&t[1], &t[0]), sub(&t[2], &t[0]), sub(p, &t[0]));
    let (d00, d01, d11) = (dot(&v0, &v0), dot(&v0, &v1), dot(&v1, &v1));
    let (d20, d21) = (dot(&v2, &v0), dot(&v2, &v1));
    let den = d00 * d11 - d01 * d01;
    let b = (d11 * d20 - d01 * d21) / den;
    let c = (d00 * d21 - d01 * d20) / den;
    [1.0 - b - c, b, c]
}

/// The point of weights w on corners t, `h` feet out along n.
pub(super) fn placed(t: &Tri, w: &Vec3, n: &Vec3, h: f64) -> Vec3 {
    std::array::from_fn(|k| t[0][k] * w[0] + t[1][k] * w[1] + t[2][k] * w[2] + n[k] * h)
}

/// A face's outward unit normal (area-weighted, out by its stored normals) and its centroid, or None with no area.
fn face_geometry(m: &Mesh, f: u32) -> Option<(Vec3, Vec3)> {
    let (mut n, mut c, mut area) = ([0.0; 3], [0.0; 3], 0.0);
    for (p, normals) in m.shape.pos.view().tris_of(m.tris(f)).zip(m.nrm.view().tris_of(m.tris(f))) {
        let Some((o, _, l)) = outward(p, normals) else { continue };
        let a = l / 2.0;
        n = add(&n, &scale(&o, a));
        c = add(&c, &scale(&add(&add(p[0], p[1]), p[2]), a / 3.0));
        area += a;
    }
    let l = length(&n);
    (area > 0.0 && l > 0.0).then(|| (scale(&n, 1.0 / l), scale(&c, 1.0 / area)))
}

/// Whether p lies on triangle t's plane within its edges (weights all at least -1e-9).
fn inside(w: &Vec3) -> bool {
    w.iter().all(|x| *x >= -1e-9)
}

// ------------------------------------------------------------------ binding

/// The overlay marks, by part id. (A companion without a texture list has none: the one read from the design holds none.)
pub(super) fn marks_of(c: &Companion) -> Option<&IdMap<OverlayMode>> {
    c.surface.as_ref()?.overlays.as_deref()
}

pub(super) type Marks<'a> = Option<&'a IdMap<OverlayMode>>;

pub(super) fn mark(marks: Marks<'_>, id: PartId) -> Option<OverlayMode> {
    marks?.get(&id).copied()
}

/// Whether a part counts as an overlay wherever it lies over a hull: a Decal, or one marked so.
pub(super) fn always_follows(marks: Marks<'_>, p: &Part) -> bool {
    mark(marks, p.id) == Some(OverlayMode::Follow) || p.ty == DECAL
}

/// How `attach_overlays` binds.
#[derive(Clone, Copy, Default)]
pub struct AttachOverlaysO<'a> {
    pub hosts_follow: bool,
    /// Just this part is read for overlay faces.
    pub only: Option<PartId>,
    /// Every hull of the hosts moves whole, so a loose piece of line goes whole too; without it each point goes with the face it lies on.
    pub whole: bool,
    /// Of a part nobody marked, only the faces that by themselves show it to be laid there (`counts` in `attach_inner`): for a caller that asks what
    /// a part is and moves nothing.
    pub shown_only: bool,
    /// Just these parts are read, each as a marked one is.
    pub taken: Option<&'a HashSet<PartId>>,
}

/// The points of a mesh, those within the weld of each other as one.
fn points_of(m: Option<&Arc<Mesh>>) -> usize {
    let mut w = Welder::new();
    m.into_iter().for_each(|m| m.shape.pos.view().iter().for_each(|p| {
        w.id(p);
    }));
    w.count()
}

/// A part nobody marked is laid on hulls, or on one other part, when this share of its points is bound there. Of the parts seen, panel lines have 98.5% or more, a
/// solid thing 82.6% at most (a stool a hair over a copy of itself).
const LAID_SHARE: f64 = 0.9;
/// Open sheets are laid on hulls from this share on: lines that hang over nothing, since a hull part was moved or deleted, are still lines.
const SHEET_SHARE: f64 = 0.5;
/// A part is an open sheet when this share of its triangles' edges have one triangle alone. Lines have 56% or more, solid things on hulls 34% at most.
const OPEN_SHARE: f64 = 0.45;

/// The share of a part's points that lie on the parts `on`, as an overlay's do.
fn share_on(d: &Design, c: &Companion, part: PartId, on: &[PartId]) -> f64 {
    let Some(m) = d.parts.held(part).and_then(|p| own_mesh(p)) else { return 0.0 };
    let Some(own) = box_of_faces(m) else { return 0.0 };
    // One corner is bound for each point.
    let bound = attach_inner(d, c, on, Some(&BoxArea { lo: own.min, hi: own.max }), &AttachOverlaysO { only: Some(part), ..Default::default() });
    bound.len() as f64 / points_of(Some(m)).max(1) as f64
}

/// By its faces, whether a part is an open sheet: each edit asks it of every Mesh part near what moves.
static SHEETS: MeshKept<bool> = MeshKept::new(20_000);

/// Whether a part is an open sheet, and no closed body.
fn is_sheet(d: &Design, part: PartId) -> bool {
    let Some(m) = d.parts.held(part).and_then(|p| own_mesh(p)) else { return false };
    SHEETS.get_or(m, 0, || Ok(open_sheet(m))).unwrap_or(false)
}

fn open_sheet(m: &Mesh) -> bool {
    let mut edges: HashMap<(u32, u32), u32> = HashMap::new();
    for t in Joined::of(m).ids.as_chunks::<3>().0 {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            *edges.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    let open = edges.values().filter(|n| **n == 1).count();
    !edges.is_empty() && open as f64 >= OPEN_SHARE * edges.len() as f64
}

/// What `attach_inner` binds, without the Mesh parts nobody marked that are no overlays. **It is asked of the part as a whole:** one is an overlay when nearly all of
/// its points lie on hulls of the ship, those that move or not, or on one other part (a door, gear, a turret, a piece of the interior), or when it is an open sheet
/// and half of it lies on hulls (`laid_on`). A solid thing (furniture, a console, a crate) lies over what it stands on or touches with some of its faces only, and to
/// move those alone would bend it.
fn attach_whole(d: &Design, c: &Companion, hosts: &[PartId], within: Option<&BoxArea>, o: &AttachOverlaysO<'_>) -> Vec<Attachment> {
    let mut all = attach_inner(d, c, hosts, within, o);
    let mut on: BTreeMap<PartId, HashSet<PartId>> = BTreeMap::new();
    for a in all.iter().filter(|a| !d.parts.held(a.overlay).is_some_and(|p| always_follows(marks_of(c), p))) {
        on.entry(a.overlay).or_default().insert(a.host);
    }
    if on.is_empty() {
        return all;
    }
    let hulls = hulls_in(d);
    let own: HashSet<PartId> = on.iter().filter(|(part, found)| laid_on(d, c, **part, &hulls, found).is_none()).map(|x| *x.0).collect();
    all.retain(|a| !own.contains(&a.overlay));
    all
}

pub(super) fn hulls_in(d: &Design) -> Vec<PartId> {
    d.parts.iter().filter(|p| p.ty == HULL).map(|p| p.id).collect()
}

/// What a Mesh part nobody marked is laid on.
pub(super) enum LaidOn {
    Hulls,
    One(PartId),
}

/// `found`: the parts under it that may be the one.
pub(super) fn laid_on(d: &Design, c: &Companion, part: PartId, hulls: &[PartId], found: &HashSet<PartId>) -> Option<LaidOn> {
    let on_hulls = share_on(d, c, part, hulls);
    if on_hulls >= LAID_SHARE || on_hulls >= SHEET_SHARE && is_sheet(d, part) {
        return Some(LaidOn::Hulls);
    }
    let one = found.iter().copied().filter(|h| !hulls.contains(h) && share_on(d, c, part, &[*h]) >= LAID_SHARE).min();
    one.map(LaidOn::One)
}

/// One overlay as an edit finds it: its points on the parts that move and on those that don't.
struct Bound {
    part: PartId,
    moves: Vec<Attachment>,
    stays: Vec<Attachment>,
    /// The loose pieces that go with one hull and lie partly on another: each point there, with the part it lies on and the one it goes with.
    across: Vec<Vec<(Vec3, PartId, PartId)>>,
}

/// The overlays over `hosts`, each point bound to the part it lies on, or its piece goes with. **Among all the parts it may lie on, those that
/// stay too:** a point near the edge of a hull that moves may well lie on the next one.
fn bound_overlays(d: &Design, c: &Companion, hosts: &[PartId], within: Option<&BoxArea>, o: &AttachOverlaysO<'_>) -> Vec<Bound> {
    let (marks, hulls) = (marks_of(c), hulls_in(d));
    let mut found: BTreeMap<PartId, HashSet<PartId>> = BTreeMap::new();
    for a in attach_inner(d, c, hosts, within, o) {
        found.entry(a.overlay).or_default().insert(a.host);
    }
    // A sheet of lines may lie over these hosts with faces alone that show nothing by themselves: on a rounded hull a line's faces are some degrees off it.
    let asked = |p: &&Arc<Part>| p.ty == MESH && mark(marks, p.id).is_none() && !found.contains_key(&p.id) && !hosts.contains(&p.id) && o.only.is_none_or(|id| id == p.id);
    let sheets: HashSet<PartId> = d.parts.iter().filter(asked).filter(|p| near_hosts(d, p, hosts, within) && is_sheet(d, p.id)).map(|p| p.id).collect();
    if !sheets.is_empty() {
        for a in attach_inner(d, c, hosts, within, &AttachOverlaysO { taken: Some(&sheets), ..*o }) {
            found.entry(a.overlay).or_default().insert(a.host);
        }
    }
    let follows = |id: PartId| d.parts.held(id).is_some_and(|p| always_follows(marks, p));
    let mut out = vec![];
    for (part, on) in &found {
        let Some(m) = d.parts.held(*part).and_then(|p| own_mesh(p)) else { continue };
        let Some(own) = box_of_faces(m).map(|b| BoxArea { lo: b.min, hi: b.max }) else { continue };
        let area = within.unwrap_or(&own);
        let always = follows(*part);
        let laid = if always { Some(LaidOn::Hulls) } else { laid_on(d, c, *part, &hulls, on) };
        let (among, hulls_first) = match laid {
            None => continue,
            Some(LaidOn::One(x)) => (vec![x], false),
            Some(LaidOn::Hulls) => {
                // Lines never host each other, but where one of them is moved by itself.
                let can = |id: PartId| id != *part && (hosts.contains(&id) || !follows(id));
                let others: Vec<PartId> = d.parts.iter().filter(|p| p.ty != HULL && can(p.id)).map(|p| p.id).collect();
                let near: BTreeSet<PartId> = attach_inner(d, c, &others, Some(area), &AttachOverlaysO { only: Some(*part), ..Default::default() }).iter().map(|a| a.host).collect();
                let lines = |id: &PartId| !hosts.contains(id) && d.parts.held(*id).is_some_and(|p| p.ty == MESH) && laid_on(d, c, *id, &hulls, &HashSet::new()).is_some();
                let among = hulls.iter().copied().filter(|id| can(*id)).chain(near.into_iter().filter(|id| !lines(id))).collect();
                (among, !always || share_on(d, c, *part, &hulls) >= LAID_SHARE)
            }
        };
        out.push(bound(d, *part, m, &among, hosts, area, if hulls_first { &hulls } else { &[] }, o.whole));
    }
    out
}

/// Nearer by less than this isn't nearer: of two surfaces that meet, a point is on the one its face lies flatter on.
const AS_NEAR_FT: f64 = 1e-3;

/// `bound_overlays` for one part, over `among`: a point is on the nearest of their triangles that faces its way, one of `first` where any is in
/// reach. Only the points in `area` are read. With `whole`, a loose piece of line that lies on several goes with the one that most of its area is on, if
/// that is in reach of all its points; if not, as with a long strip, each point goes with its own, and the faces between them bend.
#[allow(clippy::too_many_arguments)]
fn bound(d: &Design, part: PartId, m: &Arc<Mesh>, among: &[PartId], hosts: &[PartId], area: &BoxArea, first: &[PartId], whole: bool) -> Bound {
    let reach = OVERLAY_GAP_FT;
    let tris = host_tris(d, among.iter().copied(), Some((area, 2.0 * reach)));
    let cells = TriCells::new(&tris, reach);
    let first: HashSet<PartId> = first.iter().copied().collect();
    let mut room = vec![];
    // The number of the triangle a point is on, whose face or faces look along `ways`.
    let mut on_of = |p: &Vec3, ways: &[Vec3], ok: &dyn Fn(PartId) -> bool| -> Option<u32> {
        let near = cells.near(p, &mut room);
        let nearest = |ok: &dyn Fn(PartId) -> bool| {
            let mut best: Option<(u32, f64, f64)> = None;
            for i in near {
                let h = &tris[*i as usize];
                let flat = ways.iter().map(|n| dot(n, &h.n)).fold(f64::NEG_INFINITY, f64::max);
                if !(flat > 0.0) || !ok(h.part) || apart_from(p, &h.tri, reach) {
                    continue;
                }
                let off = length(&sub(p, &closest_on_tri(p, &h.tri)));
                if off <= reach && best.is_none_or(|b| off < b.1 - AS_NEAR_FT || off < b.1 + AS_NEAR_FT && flat > b.2 + 1e-6) {
                    best = Some((*i, best.map_or(off, |b| b.1.min(off)), flat));
                }
            }
            best.map(|b| b.0)
        };
        nearest(&|id| ok(id) && first.contains(&id)).or_else(|| nearest(ok))
    };
    let j = Joined::of(m);
    let mut ways: Vec<Vec<Vec3>> = vec![vec![]; j.pos.len()];
    let faces: Vec<Option<Vec3>> = m.shape.pos.view().tris().zip(m.nrm.view().tris()).map(|(p, n)| outward(p, n).map(|x| x.0)).collect();
    for (t, n) in j.ids.as_chunks::<3>().0.iter().zip(&faces) {
        n.iter().for_each(|n| t.iter().for_each(|i| ways[*i as usize].push(*n)));
    }
    let inside = |p: &Vec3| !boxes_apart(area, p, p, reach);
    let mut on: Vec<Option<u32>> = j.pos.iter().zip(&ways).map(|(p, ways)| if inside(p) { on_of(p, ways, &|_| true) } else { None }).collect();
    let mut across = vec![];
    if whole {
        // The loose pieces, by the points that the faces join: each point's piece, named by one of its points.
        let mut up: Vec<u32> = (0..j.pos.len() as u32).collect();
        fn top(up: &mut [u32], mut i: u32) -> u32 {
            while up[i as usize] != i {
                up[i as usize] = up[up[i as usize] as usize];
                i = up[i as usize];
            }
            i
        }
        for t in j.ids.as_chunks::<3>().0 {
            for k in [1, 2] {
                let (a, b) = (top(&mut up, t[0]), top(&mut up, t[k]));
                up[a.max(b) as usize] = a.min(b);
            }
        }
        let mut pieces: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        (0..j.pos.len() as u32).for_each(|i| pieces.entry(top(&mut up, i)).or_default().push(i));
        let owner = |on: &[Option<u32>], i: u32| on[i as usize].map(|t| tris[t as usize].part);
        pieces.retain(|_, l| l.iter().filter_map(|i| owner(&on, *i)).collect::<BTreeSet<_>>().len() > 1);
        // How much of each lies on what, and how flat.
        let mut votes: BTreeMap<u32, BTreeMap<PartId, [f64; 2]>> = BTreeMap::new();
        for (t, n) in j.ids.as_chunks::<3>().0.iter().zip(&faces) {
            let (piece, Some(n)) = (top(&mut up, t[0]), n) else { continue };
            if !pieces.contains_key(&piece) {
                continue;
            }
            let [a, b, c] = t.map(|i| j.pos[i as usize]);
            let Some(h) = on_of(&scale(&add(&add(a, b), c), 1.0 / 3.0), &[*n], &|_| true).map(|h| &tris[h as usize]) else { continue };
            let (size, v) = (length(&cross(&sub(b, a), &sub(c, a))), votes.entry(piece).or_default().entry(h.part).or_default());
            v[0] += size;
            v[1] += size * dot(n, &h.n);
        }
        for (piece, points) in &pieces {
            let Some(votes) = votes.get(piece) else { continue };
            // As much on each, to a millionth: the flatter, then the lower number.
            let most = votes.values().fold(0.0, |a: f64, v| a.max(v[0]));
            let like = votes.iter().filter(|(_, v)| v[0] >= most * (1.0 - 1e-6));
            let Some(goes) = like.max_by(|a, b| a.1[1].total_cmp(&b.1[1]).then(b.0.cmp(a.0))).map(|x| *x.0) else { continue };
            let on_it: Option<Vec<(u32, u32)>> = points.iter().filter(|i| on[**i as usize].is_some()).map(|i| Some((*i, on_of(j.pos[*i as usize], &ways[*i as usize], &|id| id == goes)?))).collect();
            let Some(on_it) = on_it else { continue };
            across.push(points.iter().filter_map(|i| Some((*j.pos[*i as usize], owner(&on, *i).filter(|h| *h != goes)?, goes))).collect());
            on_it.into_iter().for_each(|(i, t)| on[i as usize] = Some(t));
        }
    }
    let mut out = Bound { part, moves: vec![], stays: vec![], across };
    let mut f = 0;
    // The first corner of each point, ascending, so the faces are met in order.
    for (i, at) in j.first.iter().enumerate() {
        while m.corners(f).end <= *at {
            f += 1;
        }
        let Some(h) = on[i].map(|t| &tris[t as usize]) else { continue };
        let a = Attachment {
            overlay: part,
            state: None,
            face: f,
            corner: at - m.corners(f).start,
            host: h.part,
            host_state: None,
            tri: h.tri,
            bary: plane_weights(&h.tri, j.pos[i]),
            offset_ft: dot(&sub(j.pos[i], &h.tri[0]), &h.n),
            side: h.side,
        };
        if hosts.contains(&h.part) { &mut out.moves } else { &mut out.stays }.push(a);
    }
    out
}

/// Whether the box of part `p` comes within an overlay's reach of one of `hosts`, and of `within`.
fn near_hosts(d: &Design, p: &Part, hosts: &[PartId], within: Option<&BoxArea>) -> bool {
    let Some(own) = own_mesh(p).and_then(|m| box_of_faces(m)) else { return false };
    let meets = |b: &BoxArea| !boxes_apart(b, &own.min, &own.max, OVERLAY_GAP_FT);
    let on = |h: &PartId| {
        let meshes = d.parts.held(*h).and_then(|h| host_meshes(h));
        meshes.into_iter().flatten().filter_map(|m| box_of_faces(m)).any(|b| meets(&BoxArea { lo: b.min, hi: b.max }))
    };
    within.is_none_or(meets) && hosts.iter().any(on)
}

/// The overlay corners over `hosts` in `d`, each bound to the host triangle under it. Decal parts and parts marked
/// 'follow' always count, wherever a host triangle facing the same way lies within OVERLAY_GAP_FT of a face; a Mesh part
/// nobody marked counts only when nearly all of it lies on hulls or on one other part (`laid_on`), read from its faces whose center lies OVERLAY_MIN_GAP_FT to
/// OVERLAY_GAP_FT over a host triangle facing the same way within 2 degrees (texture/uv.rs `faces_behind`'s rule); a part marked 'never', a host, and a part
/// with states never do. One corner is bound for each point (the corners at one place move together), where the point lies on a host and on none of the
/// other parts (`bound_overlays`), to the nearest triangle there that faces its way within OVERLAY_GAP_FT. Found when an edit runs, never stored.
/// With `within`, only the hulls' triangles and the overlay faces reaching into that box (grown by OVERLAY_GAP_FT) are read:
/// an edit's follow binds only round what it changed.
pub fn attach_overlays(d: &Arc<Design>, c: &Arc<Companion>, hosts: &[PartId], within: Option<&BoxArea>, o: &AttachOverlaysO<'_>) -> Vec<Attachment> {
    if o.shown_only {
        return attach_whole(d, c, hosts, within, o);
    }
    if !o.hosts_follow {
        return bound_overlays(d, c, hosts, within, o).into_iter().flat_map(|b| b.moves).collect();
    }
    // Every part moved (a scale): first the parts that lie over another as overlays, then those bound to the rest only, so
    // overlays never host each other (review N1: a Decal over panel lines binds to the hull, not the lines). An unmarked
    // Mesh part counts only when every one of its points binds: one touching another part only in places (a console against a
    // wall) is no overlay, and putting some of its corners back would bend it.
    let all = attach_inner(d, c, hosts, within, &AttachOverlaysO { hosts_follow: true, ..Default::default() });
    let marks = marks_of(c);
    let mesh = |id: PartId| d.parts.held(id).and_then(|p| own_mesh(p));
    let mut first: JsMap<PartId, Vec<usize>> = JsMap::new();
    all.iter().enumerate().for_each(|(i, a)| first.get_or_set(a.overlay, Vec::new).push(i));
    let mut overlays: JsSet<PartId> = JsSet::new();
    for (part, of) in first.iter() {
        if d.parts.held(*part).is_some_and(|p| always_follows(marks, p)) || of.len() == points_of(mesh(*part)) {
            overlays.add(*part);
        }
    }
    let hulls: Vec<PartId> = hosts.iter().copied().filter(|h| !overlays.has(h)).collect();
    let mut second = attach_inner(d, c, &hulls, within, &AttachOverlaysO::default());
    second.retain(|a| overlays.has(&a.overlay));
    // A plate the first pass bound to other overlays only (a decal on panel lines) that the second binds only in part, or not
    // at all, follows those overlays instead (final review D2): bound to the hull in part, putting back only those corners
    // would bend it. One level deep: the overlays it lies on bind to the hull.
    let mut bound: HashMap<PartId, usize> = HashMap::new();
    second.iter().for_each(|a| *bound.entry(a.overlay).or_default() += 1);
    let mut stacked: JsSet<PartId> = JsSet::new();
    for part in overlays.iter() {
        let on_overlays = first.get(part).is_some_and(|l| l.iter().all(|i| all[*i].host != *part && overlays.has(&all[*i].host)));
        if on_overlays && bound.get(part).copied().unwrap_or(0) < points_of(mesh(*part)) {
            stacked.add(*part);
        }
    }
    for part in stacked.iter().copied().collect::<Vec<_>>() {
        if first.get(&part).is_some_and(|l| l.iter().any(|i| stacked.has(&all[*i].host))) {
            stacked.delete(&part);
        }
    }
    second.retain(|a| !stacked.has(&a.overlay));
    second.extend(all.into_iter().filter(|a| stacked.has(&a.overlay)));
    second
}

/// Among parts `ids`, each that an edit of another of them would carry along as an overlay, whole or in part, and the one that most of its
/// corners lie on. As an edit of the other has it: a Mesh part nobody marked counts when nearly all of it lies on hulls or on one other part.
pub(crate) fn overlays_among(d: &Design, c: &Companion, ids: &[PartId]) -> Vec<(PartId, PartId)> {
    let among: HashSet<PartId> = ids.iter().copied().collect();
    let mut votes: BTreeMap<PartId, BTreeMap<PartId, u32>> = BTreeMap::new();
    for a in attach_whole(d, c, ids, None, &AttachOverlaysO { hosts_follow: true, ..Default::default() }) {
        if among.contains(&a.overlay) {
            *votes.entry(a.overlay).or_default().entry(a.host).or_default() += 1;
        }
    }
    votes.into_iter().filter_map(|(part, on)| Some((part, on.into_iter().max_by_key(|(h, n)| (*n, std::cmp::Reverse(*h)))?.0))).collect()
}

/// `attach_overlays`' binding pass; with `hosts_follow`, a host may lie over another part too (never itself).
fn attach_inner(d: &Design, c: &Companion, hosts: &[PartId], within: Option<&BoxArea>, o: &AttachOverlaysO<'_>) -> Vec<Attachment> {
    let host_set: JsSet<PartId> = hosts.iter().copied().collect();
    let reach = OVERLAY_GAP_FT;
    let tris = host_tris(d, host_set.iter().copied(), within.map(|b| (b, 2.0 * reach)));
    if tris.is_empty() {
        return vec![];
    }
    let cos_parallel = cos((PARALLEL_DEG * PI) / 180.0);
    let marks = marks_of(c);
    // The hosts' box, grown by the reach, and cut to `within`: a part wholly outside it has nothing to bind to.
    let mut near = BoxArea::none();
    for p in tris.iter().flat_map(|t| &t.tri) {
        for k in 0..3 {
            near.lo[k] = js_min(near.lo[k], p[k] - reach);
            near.hi[k] = js_max(near.hi[k], p[k] + reach);
        }
    }
    if let Some(b) = within {
        for k in 0..3 {
            near.lo[k] = js_max(near.lo[k], b.lo[k] - reach);
            near.hi[k] = js_min(near.hi[k], b.hi[k] + reach);
        }
    }
    let mut cells: Option<TriCells> = None;
    let (mut out, mut room) = (vec![], vec![]);
    for p in d.parts.iter() {
        // A host follows too only where every part moved (a scaled ship): then a part lies over the others, never itself.
        if host_set.has(&p.id) && !o.hosts_follow || o.only.is_some_and(|id| id != p.id) {
            continue;
        }
        let Some(m) = own_mesh(p).filter(|_| o.taken.is_none_or(|t| t.contains(&p.id))) else { continue };
        let always = always_follows(marks, p) || o.taken.is_some();
        if mark(marks, p.id) == Some(OverlayMode::Never) || !always && p.ty != MESH {
            continue;
        }
        // The part's own box first (kept on its mesh): a part whose box misses the hosts' has no point in theirs.
        if box_of_faces(m).is_none_or(|own| boxes_apart(&near, &own.min, &own.max, 0.0)) {
            continue;
        }
        let pos = m.shape.pos.view();
        if !pos.iter().any(|v| (0..3).all(|k| v[k] >= near.lo[k] && v[k] <= near.hi[k])) {
            continue;
        }
        let cells = cells.get_or_insert_with(|| TriCells::new(&tris, reach));
        let mut seen = Welder::new();
        for f in 0..m.faces() {
            let meets = |points: &[&Vec3], slack: f64| {
                let b = box_of(points);
                !boxes_apart(&near, &b.lo, &b.hi, slack)
            };
            // With no box, a face counts only with its center within the reach of a host triangle, so inside the hosts' box
            // (grown by the reach): a face with no corner near it can't count. The slack is far above the center's rounding.
            let reaches = match within {
                Some(_) => pos.tris_of(m.tris(f)).any(|t| meets(&t, 0.0)),
                None => {
                    let mut b = BoxArea::none();
                    pos.iter_of(m.corners(f)).for_each(|p| b.grow(p));
                    !boxes_apart(&near, &b.lo, &b.hi, 1e-6)
                }
            };
            if !reaches {
                continue;
            }
            let Some((n, center)) = face_geometry(m, f) else { continue };
            let counts = cells.near(&center, &mut room).iter().any(|i| {
                let t = &tris[*i as usize];
                if t.part == p.id {
                    return false;
                }
                if always {
                    return dot(&t.n, &n) > 0.0 && !apart_from(&center, &t.tri, reach) && length(&sub(&center, &closest_on_tri(&center, &t.tri))) <= reach;
                }
                if dot(&t.n, &n) < cos_parallel {
                    return false;
                }
                let gap = dot(&sub(&center, &t.tri[0]), &t.n);
                (OVERLAY_MIN_GAP_FT..=OVERLAY_GAP_FT).contains(&gap) && inside(&plane_weights(&t.tri, &sub(&center, &scale(&t.n, gap))))
            });
            if !counts {
                continue;
            }
            for (corner, v) in pos.iter_of(m.corners(f)).enumerate() {
                let known = seen.count();
                if (seen.id(v) as usize) < known {
                    continue;
                }
                let mut best: Option<(&HostTri, f64)> = None;
                for i in cells.near(v, &mut room) {
                    let h = &tris[*i as usize];
                    let best_off = best.map_or(f64::INFINITY, |b| b.1);
                    if h.part == p.id || !(dot(&h.n, &n) > 0.0) || apart_from(v, &h.tri, js_min(reach, best_off)) {
                        continue;
                    }
                    let off = length(&sub(v, &closest_on_tri(v, &h.tri)));
                    if off <= reach && off < best_off {
                        best = Some((h, off));
                    }
                }
                let Some((h, _)) = best else { continue };
                out.push(Attachment {
                    overlay: p.id,
                    state: None,
                    face: f,
                    corner: corner as u32,
                    host: h.part,
                    host_state: None,
                    tri: h.tri,
                    bary: plane_weights(&h.tri, v),
                    offset_ft: dot(&sub(v, &h.tri[0]), &h.n),
                    side: h.side,
                });
            }
        }
    }
    out
}

/// Whether `b` holds the same faces as `a` (as many, each with as many triangles), its points maybe moved.
fn same_shape(a: &Arc<Mesh>, b: &Arc<Mesh>) -> bool {
    Arc::ptr_eq(a, b) || a.shape.topo.start == b.shape.topo.start
}

// ------------------------------------------------------------------ the follow

/// What the follow did.
#[derive(Clone)]
pub struct Followed {
    pub design: Arc<Design>,
    /// The overlay parts moved, and how many of their faces.
    pub moved: Vec<FollowedMoved>,
    /// Overlay parts with corners over hull that is gone: those corners stayed.
    pub unattached: Vec<PartId>,
    /// Parts not marked as overlays (nor Decal parts) that moved with the hull.
    pub unmarked_followed: Vec<PartId>,
    pub notes: Vec<String>,
    /// The marked parts moved whole, and by what: the edit's companion step carries their live symmetry and the rest (followRigid).
    pub rigid: Vec<(PartId, Mat4)>,
    /// How the records of the marks and panel lines among the others went (companion/surface_sheets.rs).
    pub sheets: Vec<SheetMove>,
    /// What stands on a drawn form and couldn't go along with it (bodies.rs). Its note is among the notes.
    pub warnings: Vec<NoteWarning>,
}

#[derive(Clone)]
pub struct FollowedMoved {
    pub part: PartId,
    pub faces: f64,
}

#[derive(Clone, Default)]
pub struct FollowOverlaysO {
    pub hosts_follow: Option<bool>,
}

/// `c` after the follow's own companion step: each part moved whole carries its companion entries (live symmetry, hidden faces, links) as a Parts-level move does (transformParts' step; review m2).
pub fn follow_rigid(c: &Arc<Companion>, _d: &Arc<Design>, rigid: &[(PartId, Mat4)]) -> Result<Arc<Companion>, SohError> {
    rigid.iter().try_fold(c.clone(), |c, (part, m)| follow_parts(&c, &[*part], m))
}

/// The parts `c` marks as overlays that `d` doesn't hold, ascending: the marks dropGoneOverlayMarks takes away.
pub fn gone_overlay_marks(c: Option<&Arc<Companion>>, d: &Arc<Design>) -> Vec<PartId> {
    let marks = c.and_then(|c| marks_of(c));
    marks.into_iter().flat_map(|m| m.keys()).copied().filter(|id| d.parts.place_of(*id).is_none()).collect()
}

/// `c` with the overlay marks of parts `d` doesn't hold taken away (review m3: a new part may take a deleted one's id); `c` itself when there are none.
pub fn drop_gone_overlay_marks(c: &Arc<Companion>, d: &Arc<Design>) -> Arc<Companion> {
    if gone_overlay_marks(Some(c), d).is_empty() {
        return c.clone();
    }
    let left = marks_of(c).into_iter().flatten().filter(|(id, _)| d.parts.place_of(**id).is_some()).map(|(id, m)| (*id, *m)).collect();
    with_marks(c, c.surface.as_deref().cloned().unwrap_or_default(), left)
}

fn with_marks(c: &Companion, s: SurfaceEntry, marks: IdMap<OverlayMode>) -> Arc<Companion> {
    let surface = SurfaceEntry { overlays: (!marks.is_empty()).then(|| Arc::new(marks)), ..s };
    Arc::new(Companion { surface: Some(Arc::new(surface)), ..c.clone() })
}

/// A host as the edit left it: its triangles, and each by its corners' places, with its outward normal (`normal_on` reads a
/// carried triangle's side from it); None where two triangles on the same corners face opposite ways (a two-sided sheet),
/// which says nothing.
pub(super) struct AfterHost {
    pub tris: Vec<HostTri>,
    points: Welder,
    by_corners: QuickMap<[u32; 3], Option<Vec3>>,
}

impl AfterHost {
    pub(super) fn read(d: &Design, host: PartId) -> AfterHost {
        AfterHost::over(host_tris(d, [host], None))
    }

    pub(super) fn over(tris: Vec<HostTri>) -> AfterHost {
        let mut out = AfterHost { tris, points: Welder::new(), by_corners: QuickMap::default() };
        for t in &out.tris {
            let mut key = t.tri.map(|p| out.points.id(&p));
            key.sort_unstable();
            out.by_corners.entry(key).and_modify(|n| *n = n.filter(|n| dot(n, &t.n) > 0.0)).or_insert(Some(t.n));
        }
        out
    }

    /// The triangle at corners `t`: None when there is none, and in it its outward normal, if it has one side.
    pub(super) fn at(&self, t: &Tri) -> Option<Option<Vec3>> {
        let mut key = [0; 3];
        for (k, p) in key.iter_mut().zip(t) {
            *k = self.points.find(p)?;
        }
        key.sort_unstable();
        self.by_corners.get(&key).copied()
    }
}

/// The hosts in the design after the edit, each read when first asked for.
struct After<'a> {
    design: &'a Design,
    hosts: HashMap<PartId, AfterHost>,
}

impl After<'_> {
    fn host(&mut self, id: PartId) -> &AfterHost {
        let d = self.design;
        self.hosts.entry(id).or_insert_with(|| AfterHost::read(d, id))
    }
}

/// Something known of points, found by their place.
pub(super) struct Places<T> {
    points: Welder,
    known: Vec<Option<T>>,
}

impl Places<Vec3> {
    /// Where points went, each from its old place to its new one. The first of two moves from one place stands.
    pub(super) fn went(points: &[[Vec3; 2]]) -> Places<Vec3> {
        let mut to = Places::new();
        for [from, at] in points {
            if to.points.id(from) as usize == to.known.len() {
                to.known.push(Some(*at));
            }
        }
        to
    }
}

impl<T: Copy> Places<T> {
    pub(super) fn new() -> Places<T> {
        Places { points: Welder::new(), known: vec![] }
    }

    pub(super) fn set(&mut self, p: &Vec3, v: T) {
        let k = self.points.id(p) as usize;
        if k >= self.known.len() {
            self.known.resize(k + 1, None);
        }
        self.known[k] = Some(v);
    }

    fn of(&self, k: u32) -> Option<T> {
        self.known.get(k as usize).copied().flatten()
    }

    pub(super) fn get(&self, p: &Vec3) -> Option<T> {
        self.points.find(p).and_then(|k| self.of(k))
    }

    /// What is known at `p`, whose place gets a number when it has none and there are any: the original's lookup, which
    /// decides what a later `set` near `p` is filed under.
    fn look(&mut self, p: &Vec3) -> Option<T> {
        if self.points.count() == 0 {
            return None;
        }
        let k = self.points.id(p);
        self.of(k)
    }
}

/// The places on the surface after the edit (every host as it left it, and the parts it added: a slice or a separate puts
/// some of a host's faces in a new part), found along a line.
struct Surface {
    tris: Vec<HostTri>,
    cells: TriCells,
}

impl Surface {
    /// Whether the surface still is where it was at `s`, facing n's way: within the width a drawn place may be off it.
    fn still_at(&self, s: &Vec3, n: &Vec3) -> bool {
        self.cells.near(s, &mut vec![]).iter().map(|i| &self.tris[*i as usize]).any(|h| dot(n, &h.n) > 0.0 && length(&sub(s, &closest_on_tri(s, &h.tri))) <= STILL_FT)
    }

    /// The place on the surface along n from s (nearest, either way, within the reach), facing n's way: a triangle and weights.
    /// The original asks every triangle; the grid passes over only those too far from `s` to be hit within the reach.
    fn reseat(&self, s: &Vec3, n: &Vec3) -> Option<(&HostTri, Vec3)> {
        let mut best: Option<(&HostTri, Vec3, f64)> = None;
        for i in self.cells.near(s, &mut vec![]) {
            let h = &self.tris[*i as usize];
            let along = dot(n, &h.n);
            if !(along > 0.0) {
                continue;
            }
            let t = dot(&sub(&h.tri[0], s), &h.n) / along;
            if !(t.abs() <= RESEAT_REACH_FT) || best.is_some_and(|b| t.abs() >= b.2.abs()) {
                continue;
            }
            let w = plane_weights(&h.tri, &add(s, &scale(n, t)));
            if inside(&w) && !self.is_wall(s, n, h, t) {
                best = Some((h, w, t));
            }
        }
        best.map(|b| (b.0, b.1))
    }

    /// Whether `h`, which the line from s along n meets at `t`, is a wall that stands on the skin: the side of a cutter, or of a solid that was united. The skin goes on right up
    /// to where the two meet, and what lay past that is beside the skin now, not on the wall. A rounded edge leaves the skin little by little.
    fn is_wall(&self, s: &Vec3, n: &Vec3, h: &HostTri, t: f64) -> bool {
        let along = dot(n, &h.n);
        if along >= WALL_FROM {
            return false;
        }
        let foot = add(s, &scale(&sub(&h.n, &scale(n, along)), t * along / (1.0 - along * along)));
        // A bent side goes on a little off its own plane.
        let off = js_max(STILL_FT, 0.2 * t.abs());
        self.cells.near(&foot, &mut vec![]).iter().map(|i| &self.tris[*i as usize]).any(|x| dot(n, &x.n) > 0.95 && length(&sub(&foot, &closest_on_tri(&foot, &x.tri))) <= off)
    }
}

/// The points of an overlay's faces by number, as its corners name them.
struct Joined<'a> {
    /// Each corner's point.
    ids: Vec<u32>,
    points: Welder,
    /// Each point's first corner's place.
    pos: Vec<&'a Vec3>,
    /// The first corner of each point.
    first: Vec<u32>,
}

impl<'a> Joined<'a> {
    fn of(m: &'a Mesh) -> Joined<'a> {
        let mut out = Joined { ids: Vec::with_capacity(m.corners_len()), points: Welder::new(), pos: vec![], first: vec![] };
        for (c, p) in m.shape.pos.view().iter().enumerate() {
            let id = out.points.id(p);
            if id as usize == out.pos.len() {
                out.pos.push(p);
                out.first.push(c as u32);
            }
            out.ids.push(id);
        }
        out
    }

    /// Breadth first from the points `from` has over the overlay's own edges: each free point takes after its first finder.
    /// The points reached, in order, each with the point of `from` that it takes after.
    fn spread(&self, from: &Known) -> Vec<(u32, u32)> {
        let mut nb: Vec<Vec<u32>> = vec![vec![]; self.pos.len()];
        let mut seen: HashSet<(u32, u32)> = HashSet::new();
        for t in self.ids.as_chunks::<3>().0 {
            for i in t {
                for j in t {
                    if i != j && seen.insert((*i, *j)) {
                        nb[*i as usize].push(*j);
                    }
                }
            }
        }
        let mut got: Vec<Option<u32>> = from.at.iter().zip(0..).map(|(at, i)| at.map(|_| i)).collect();
        let mut queue = from.order.clone();
        let mut out = vec![];
        let mut next = 0;
        while next < queue.len() {
            let i = queue[next] as usize;
            next += 1;
            let Some(d) = got[i] else { continue };
            for j in &nb[i] {
                if got[*j as usize].is_none() {
                    got[*j as usize] = Some(d);
                    queue.push(*j);
                    out.push((*j, d));
                }
            }
        }
        out
    }
}

/// A shift for some of the points, in the order they were given one.
struct Known {
    at: Vec<Option<Vec3>>,
    order: Vec<u32>,
}

impl Known {
    fn new(points: usize) -> Known {
        Known { at: vec![None; points], order: vec![] }
    }

    fn set(&mut self, id: u32, v: Vec3) {
        if self.at[id as usize].replace(v).is_none() {
            self.order.push(id);
        }
    }

    fn has(&self, id: u32) -> bool {
        self.at[id as usize].is_some()
    }
}

/// Each overlay's points' new places, by the corner's old place.
type NewPlaces = BTreeMap<PartId, Places<Vec3>>;

/// Under a scale of every part (scaleShip, a scaled transformDesign), the points of an overlay that bind to no hull (past
/// the hull's edge) were only scaled, so the faces joining them to put-back points bent (final review D1). Each takes the
/// correction (put back less scaled) of the nearest bound point it joins through the overlay's own faces, breadth first.
fn spread_correction(part: PartId, (ov, now): (&Arc<Mesh>, &Arc<Mesh>), list: &[&Attachment], new_place: &mut NewPlaces) {
    let had = new_place.remove(&part);
    let kept = had.is_some();
    let mut np = had.unwrap_or_else(Places::new);
    let j = Joined::of(ov);
    let scaled = |id: u32| now.shape.pos.view().at(j.first[id as usize]);
    let mut fix = Known::new(j.pos.len());
    for a in list {
        let id = j.ids[a.at(ov) as usize];
        let to = np.look(j.pos[id as usize]);
        fix.set(id, to.map_or([0.0; 3], |to| sub(&to, scaled(id))));
    }
    let mut added = false;
    if !fix.order.is_empty() && fix.order.len() < j.pos.len() {
        for (i, after) in j.spread(&fix) {
            let Some(d) = fix.at[after as usize] else { continue };
            if length(&d) > STAY_FT {
                np.set(j.pos[i as usize], add(scaled(i), &d));
                added = true;
            }
        }
    }
    if kept || added {
        new_place.insert(part, np);
    }
}

/// `after` with every overlay corner over the hosts `motions` name moved with them: bound on `before` (attachOverlays), then
/// put at the same weights and height on its triangle as the motion carries it (a matrix, or each moved point to its new
/// place; a triangle the motion leaves where it was keeps its corners exactly). A corner whose triangle isn't in `after` any
/// more (by its corners' places, within FUZZ) but whose old triangle is, stays; one with neither is read from the new surface
/// along the old normal, within RESEAT_REACH_FT, at the same height; one with no surface there stays and its part is named in
/// `unattached`. A part marked 'follow' whose hosts all moved by one matrix with no scale moves rigidly with it
/// (transformParts). UVs never change; the moved corners are relit (relightAround).
///
/// The plates, blocks and ribs that stand on a drawn form go first (bodies.rs), and the overlays are bound to them as to every hull that moved, so
/// that a line across a form and a plate on it goes with both.
pub fn follow_overlays(before: &Arc<Design>, after: &Arc<Design>, c: &Arc<Companion>, motions: &[HullMotion], o: &FollowOverlaysO) -> Result<Followed, SohError> {
    // Where every part moves, so does what stands on it.
    let along = if o.hosts_follow == Some(true) { None } else { bodies_along(before, after, c, motions)? };
    let Some(along) = along else { return follow_lines(before, after, c, motions, o) };
    let motions = [motions, &along.motions].concat();
    let lines = follow_lines(before, &along.design, c, &motions, o)?;
    let mut moved = [along.moved, lines.moved].concat();
    moved.sort_by_key(|m| m.part);
    let notes = along.notes.into_iter().chain(along.warnings.iter().map(|w| w.note.clone())).chain(lines.notes).collect();
    Ok(Followed { moved, notes, rigid: [along.rigid, lines.rigid].concat(), warnings: along.warnings, ..lines })
}

/// `follow_overlays` for the overlays alone.
fn follow_lines(before: &Arc<Design>, after: &Arc<Design>, c: &Arc<Companion>, motions: &[HullMotion], o: &FollowOverlaysO) -> Result<Followed, SohError> {
    let hosts_follow = o.hosts_follow == Some(true);
    let none = || Followed { design: after.clone(), moved: vec![], unattached: vec![], unmarked_followed: vec![], notes: vec![], rigid: vec![], sheets: vec![], warnings: vec![] };
    if motions.is_empty() {
        return Ok(none());
    }
    let mut by_part: JsMap<PartId, HullMotion> = JsMap::new();
    motions.iter().for_each(|m| {
        by_part.set(m.part(), motion_by_points(m, before, after));
    });
    let mut now_hosts = After { design: after, hosts: HashMap::new() };

    // Each moved host's points, from where they were to where they went.
    let mut moved_to: HashMap<PartId, Places<Vec3>> = HashMap::new();
    for m in by_part.values() {
        let HullMotion::Moved { part, points } = m else { continue };
        moved_to.insert(*part, Places::went(points));
    }
    // Where the edit changed the hosts: the triangles with a moved point, or (remade) those `after` lacks; a whole part
    // moved by a matrix changes everywhere. Only overlays round there are bound.
    let whole = by_part.values().any(|m| matches!(m, HullMotion::Rigid { .. }));
    let mut region = BoxArea::none();
    for part in by_part.keys().filter(|_| !whole) {
        let was = host_tris(before, [*part], None);
        let to = moved_to.get(part);
        let host = if to.is_none() { Some(now_hosts.host(*part)) } else { None };
        for t in &was {
            let changed = match (to, host) {
                (Some(to), _) => t.tri.iter().any(|p| to.points.find(p).is_some()),
                (_, Some(host)) => host.at(&t.tri).is_none(),
                _ => false,
            };
            if changed {
                t.tri.iter().for_each(|p| region.grow(p));
            }
        }
    }
    if !whole && !(region.lo[0] <= region.hi[0]) {
        return Ok(none());
    }
    let hosts: Vec<PartId> = by_part.keys().copied().collect();
    // AFTER THE MATCHING (lane 4): an overlay that the same step also moves by itself (it is selected with its hull) goes by
    // the hull alone, never twice. As in the original, it isn't known here: under Individual Origins each selected part is an
    // edit of its own, so the plate follows the hull's and is then moved again by its own.
    let within = (!whole).then_some(&region);
    let mut found: BTreeMap<PartId, Bound> = BTreeMap::new();
    let atts: Vec<Attachment> = if hosts_follow {
        attach_overlays(before, c, &hosts, within, &AttachOverlaysO { hosts_follow, ..Default::default() })
    } else {
        found.extend(bound_overlays(before, c, &hosts, within, &AttachOverlaysO { whole, ..Default::default() }).into_iter().map(|b| (b.part, b)));
        found.values().flat_map(|b| b.moves.iter().cloned()).collect()
    };
    if atts.is_empty() {
        return Ok(none());
    }
    let marks = marks_of(c);

    // Where triangle t of `host` went under its motion.
    let carried = |host: PartId, t: &Tri| -> Tri {
        match by_part.get(&host) {
            Some(HullMotion::Rigid { m, .. }) => t.map(|p| apply_point(m, &p)),
            Some(HullMotion::Moved { .. }) => t.map(|p| moved_to[&host].get(&p).unwrap_or(p)),
            _ => *t,
        }
    };

    let overlay_ids: HashSet<PartId> = atts.iter().map(|a| a.overlay).collect();
    // Whether some of an overlay lies on what the edit left.
    let stays = |part: PartId| found.get(&part).is_some_and(|b| !b.stays.is_empty());

    // Parts marked 'follow' whose hosts all moved by one matrix with no scale move whole.
    let mut hosts_of: JsMap<PartId, JsSet<PartId>> = JsMap::new();
    for a in &atts {
        hosts_of.get_or_set(a.overlay, JsSet::new).add(a.host);
    }
    let mut rigid: Vec<(PartId, Mat4)> = vec![];
    for (part, on) in hosts_of.iter() {
        if mark(marks, *part) != Some(OverlayMode::Follow) {
            continue;
        }
        let mut ms = on.iter().map(|h| match by_part.get(h) {
            Some(HullMotion::Rigid { m, .. }) => Some(m),
            _ => None,
        });
        let Some(Some(m0)) = ms.next() else { continue };
        if !no_scale(m0) || !ms.all(|m| m == Some(m0)) {
            continue;
        }
        // Each face follows its own host (review m1): a part lying over another hull too, one the edit left, isn't moved
        // whole (its faces over the moved hull follow by their binding, the rest stay).
        if !stays(*part) {
            rigid.push((*part, *m0));
        }
    }
    let is_rigid = |id: PartId| rigid.iter().any(|r| r.0 == id);
    // What the record of a mark or of panel lines does. One moved whole just now goes with its part (`follow_rigid`); where every part
    // moves, the edit's own record has it.
    let mut sheets: Vec<SheetMove> = vec![];
    let mut networks: Vec<(PartId, &LineNetwork)> = vec![];
    for (part, on) in hosts_of.iter().filter(|(part, _)| !hosts_follow && !is_rigid(**part)) {
        let lines = lines_of(c, *part);
        if lines.is_none() && mark_of(c, *part).is_none() {
            continue;
        }
        let one = on.iter().map(|h| if let Some(HullMotion::Rigid { m, .. }) = by_part.get(h) { Some(*m) } else { None }).reduce(|a, b| a.filter(|_| a == b)).flatten();
        match one.filter(|_| !stays(*part)) {
            Some(m) => sheets.push(SheetMove { part: *part, how: SheetWent::Whole(m) }),
            None => networks.extend(lines.map(|l| (*part, l))),
        }
    }

    // Each overlay before and after the edit. It must be in `after` with the same faces (an edit that remade it made it a host
    // instead; scaleShip moves its points and keeps its faces, and its corners are put back at their height).
    let shapes: HashMap<PartId, (&Arc<Mesh>, &Arc<Mesh>)> = overlay_ids
        .iter()
        .filter_map(|id| Some((*id, (own_mesh(before.parts.held(*id)?)?, own_mesh(after.parts.held(*id)?)?))))
        .filter(|(_, (a, b))| same_shape(a, b))
        .collect();

    let mut new_place: NewPlaces = BTreeMap::new();
    // Each overlay part's corners whose host triangle the edit turned inside out (a mirror), by the corner's old place: true
    // where it did, false where it didn't. A triangle of the overlay whose corners say so is re-wound (fix round 2).
    let mut turned: HashMap<PartId, Places<bool>> = HashMap::new();
    let mut unattached: HashSet<PartId> = HashSet::new();
    let mut surface: Option<Surface> = None;
    let new_surface = |now_hosts: &mut After<'_>| {
        let mut tris: Vec<HostTri> = vec![];
        hosts.iter().for_each(|h| tris.extend_from_slice(&now_hosts.host(*h).tris));
        let added: JsSet<PartId> = after.parts.iter().map(|p| p.id).filter(|id| before.parts.held(*id).is_none()).collect();
        tris.extend(host_tris(after, added.iter().copied(), None));
        // A little past the reach: a hit's weights may be a rounding outside its triangle.
        let cells = TriCells::new(&tris, RESEAT_REACH_FT + 1e-3);
        Surface { tris, cells }
    };
    // An attachment to another overlay (attachOverlays' plate on panel lines, under a scale) is placed after the overlays
    // under it, on where they end up.
    let on_overlay = |a: &Attachment| overlay_ids.contains(&a.host);
    for a in &atts {
        if is_rigid(a.overlay) || on_overlay(a) {
            continue;
        }
        let Some((ov, shown)) = shapes.get(&a.overlay) else { continue };
        let corner = ov.shape.pos.view().at(a.at(ov));
        let now = carried(a.host, &a.tri);
        let same = now == a.tri;
        let host = now_hosts.host(a.host);
        let to = if let Some(out) = host.at(&now) {
            if same {
                continue; // nothing moved under it
            }
            let Some(n) = normal_on(&now, a.side, out.as_ref()) else { continue };
            let inside = dot(&cross(&sub(&now[1], &now[0]), &sub(&now[2], &now[0])), &n) * a.side < 0.0;
            // Said before the stay below: a corner on the mirror's own plane stays where it is, and its triangle still turns.
            let tn = turned.entry(a.overlay).or_insert_with(Places::new);
            let was = tn.get(corner).unwrap_or(true);
            tn.set(corner, was && inside);
            placed(&now, &a.bary, &n, a.offset_ft)
        } else if !same && host.at(&a.tri).is_some() {
            continue; // its triangle is still where it was (the motion moved a point it shares with moved faces only)
        } else {
            // Its triangle is gone: read the new surface along its normal from its spot there.
            let surface = surface.get_or_insert_with(|| new_surface(&mut now_hosts));
            let n0 = normal_on(&now, a.side, None).or_else(|| normal_on(&a.tri, a.side, None));
            let foot = placed(&now, &a.bary, &[0.0; 3], 0.0);
            if same && (surface.still_at(&foot, &n0.unwrap_or([0.0; 3])) || surface.still_at(&closest_on_tri(&foot, &a.tri), &n0.unwrap_or([0.0; 3]))) {
                continue;
            }
            let hit = n0.and_then(|n0| surface.reseat(&foot, &n0));
            let Some((h, w)) = hit else {
                unattached.insert(a.overlay);
                continue;
            };
            placed(&h.tri, &w, &h.n, a.offset_ft)
        };
        if !(length(&sub(&to, shown.shape.pos.view().at(a.at(shown)))) <= STAY_FT) {
            new_place.entry(a.overlay).or_insert_with(Places::new).set(corner, to);
        }
    }

    // The points of panel lines, each by the rule of the strips' corners: on the same spot of the triangle that is nearest to it.
    let mut lost_points: Vec<(PartId, usize)> = vec![];
    if !networks.is_empty() {
        let reach = OVERLAY_GAP_FT;
        let near = |p: &Vec3| whole || !boxes_apart(&region, p, p, reach);
        let points = || networks.iter().flat_map(|(_, l)| &l.points).filter(|p| near(p));
        let round = box_of(&points().collect::<Vec<_>>());
        let tris = host_tris(before, hosts.iter().copied(), Some((&round, 2.0 * reach)));
        let cells = TriCells::new(&tris, reach);
        let mut room = vec![];
        for (part, l) in &networks {
            let (mut to, mut lost): (Vec<(u32, Vec3)>, usize) = (vec![], 0);
            // Each goes with what the strip's own corners round it do.
            let corners: Vec<(&Vec3, PartId)> = found.get(part).zip(shapes.get(part)).into_iter().flat_map(|(b, (ov, _))| b.moves.iter().chain(&b.stays).map(|a| (ov.shape.pos.view().at(a.at(ov)), a.host))).collect();
            for (i, p) in l.points.iter().enumerate().filter(|(_, p)| near(p)) {
                let off = |t: &u32| length(&sub(p, &closest_on_tri(p, &tris[*t as usize].tri)));
                let Some(goes) = corners.iter().map(|(q, h)| (length(&sub(p, q)), *h)).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1) else { continue };
                let on = cells.near(p, &mut room).iter().filter(|t| tris[**t as usize].part == goes).map(|t| (off(t), *t)).filter(|x| x.0 <= reach).min_by(|a, b| a.0.total_cmp(&b.0));
                let Some(t) = on.map(|x| tris[x.1 as usize]) else { continue };
                let (now, w, h) = (carried(t.part, &t.tri), plane_weights(&t.tri, p), dot(&sub(p, &t.tri[0]), &t.n));
                let host = now_hosts.host(t.part);
                let at = if let Some(out) = host.at(&now) {
                    if now == t.tri {
                        continue;
                    }
                    normal_on(&now, t.side, out.as_ref()).map(|n| placed(&now, &w, &n, h))
                } else if now != t.tri && host.at(&t.tri).is_some() {
                    continue;
                } else {
                    let surface = surface.get_or_insert_with(|| new_surface(&mut now_hosts));
                    let n = normal_on(&now, t.side, None).or_else(|| normal_on(&t.tri, t.side, None));
                    let foot = placed(&now, &w, &[0.0; 3], 0.0);
                    if now == t.tri && n.is_some_and(|n| surface.still_at(&foot, &n) || surface.still_at(&closest_on_tri(&foot, &t.tri), &n)) {
                        continue;
                    }
                    n.and_then(|n| surface.reseat(&foot, &n)).map(|(h2, w)| placed(&h2.tri, &w, &h2.n, h))
                };
                match at {
                    Some(at) if length(&sub(&at, p)) > STAY_FT => to.push((i as u32, at)),
                    Some(_) => {}
                    None => lost += 1,
                }
            }
            if !to.is_empty() {
                sheets.push(SheetMove { part: *part, how: SheetWent::Points(to) });
            }
            lost_points.extend((lost > 0).then_some((*part, lost)));
        }
    }

    let mut by_overlay: JsMap<PartId, Vec<&Attachment>> = JsMap::new();
    for a in atts.iter().filter(|a| !is_rigid(a.overlay)) {
        by_overlay.get_or_set(a.overlay, Vec::new).push(a);
    }

    // Under a whole-part move (a Parts-level move, every corner bound), the points of an overlay's faces that bind to no hull
    // (a strip hanging past the hull's edge) move with the nearest bound point they join through the overlay's own faces: as its
    // hull moved, each from its own place, as a turn or a scale shifts no two points alike; bound points over hull that stayed shift by nothing, so what hangs off them stays. Without it they stayed
    // where they were and the faces joining them stretched.
    if whole {
        for (part, list) in by_overlay.iter() {
            let Some((ov, _)) = shapes.get(part) else { continue };
            let had = new_place.remove(part);
            let kept = had.is_some();
            let mut np = had.unwrap_or_else(Places::new);
            let j = Joined::of(ov);
            let mut shift = Known::new(j.pos.len());
            let mut hull_of: HashMap<u32, PartId> = HashMap::new();
            for a in list {
                let p0 = ov.shape.pos.view().at(a.at(ov));
                let to = np.look(p0);
                shift.set(j.ids[a.at(ov) as usize], to.map_or([0.0; 3], |to| sub(&to, p0)));
                hull_of.insert(j.ids[a.at(ov) as usize], a.host);
            }
            // Points over hull the edit left stay (an overlay over two hulls, one moved: review m1).
            for a in found.get(part).into_iter().flat_map(|b| &b.stays) {
                let id = j.ids[a.at(ov) as usize];
                if !shift.has(id) {
                    shift.set(id, [0.0; 3]);
                }
            }
            let mut added = false;
            if shift.order.len() < j.pos.len() {
                for (i, after) in j.spread(&shift) {
                    let p = j.pos[i as usize];
                    let d = match hull_of.get(&after).and_then(|h| by_part.get(h)) {
                        Some(HullMotion::Rigid { m, .. }) => sub(&apply_point(m, p), p),
                        _ => shift.at[after as usize].unwrap_or([0.0; 3]),
                    };
                    if length(&d) > STAY_FT {
                        np.set(p, add(p, &d));
                        added = true;
                    }
                }
            }
            if kept || added {
                new_place.insert(*part, np);
            }
        }
    }

    let stacked: JsSet<PartId> = atts.iter().filter(|a| on_overlay(a)).map(|a| a.overlay).collect();
    let correct = |part: PartId, new_place: &mut NewPlaces| {
        if let (Some(both), Some(list)) = (shapes.get(&part), by_overlay.get(&part)) {
            spread_correction(part, *both, list, new_place);
        }
    };
    if hosts_follow {
        by_overlay.keys().filter(|p| !stacked.has(p)).for_each(|p| correct(*p, &mut new_place));
    }
    // A plate bound to other overlays (D2): each corner at its weights and height on its overlay's triangle where that
    // overlay ends up (its put-back points, the rest as the edit left them).
    if !stacked.is_empty() {
        let mut ends: HashMap<PartId, Option<Joined<'_>>> = HashMap::new();
        for a in atts.iter().filter(|a| on_overlay(a)) {
            let Some((ov, shown)) = shapes.get(&a.overlay) else { continue };
            let under = shapes.get(&a.host);
            let j = ends.entry(a.host).or_insert_with(|| under.map(|(ov, _)| Joined::of(ov)));
            let end = |p: &Vec3| -> Option<Vec3> {
                if let Some(to) = new_place.get(&a.host).and_then(|np| np.get(p)) {
                    return Some(to);
                }
                let (j, (_, now)) = (j.as_ref()?, under?);
                Some(*now.shape.pos.view().at(j.first[j.points.find(p)? as usize]))
            };
            let [Some(x), Some(y), Some(z)] = [end(&a.tri[0]), end(&a.tri[1]), end(&a.tri[2])] else { continue };
            let tri = [x, y, z];
            let Some(n) = normal_on(&tri, a.side, None) else { continue };
            let to = placed(&tri, &a.bary, &n, a.offset_ft);
            if !(length(&sub(&to, shown.shape.pos.view().at(a.at(shown)))) <= STAY_FT) {
                new_place.entry(a.overlay).or_insert_with(Places::new).set(ov.shape.pos.view().at(a.at(ov)), to);
            }
        }
        if hosts_follow {
            stacked.iter().for_each(|p| correct(*p, &mut new_place));
        }
    }

    let mut design = after.clone();
    let mut moved = vec![];
    for (part, m) in &rigid {
        design = transform_parts(&design, &[*part], m)?.0;
        let faces = before.parts.held(*part).and_then(|p| own_mesh(p)).map_or(0, |m| m.faces());
        moved.push(FollowedMoved { part: *part, faces: f64::from(faces) });
    }
    let mut unmarked_followed = vec![];
    for (part, np) in &new_place {
        let (Some(p), Some((old, _))) = (before.parts.held(*part), shapes.get(part)) else { continue };
        let Some(base) = design.parts.held(*part).and_then(|p| own_mesh(p)).cloned() else { continue };
        let (next, shifts, faces) = put(old, &base, np, turned.get(part), p.kind() == PartKind::Quad);
        let lit = relight_around(&base, &next, &shifts)?;
        design = replace_geometry(&design, *part, &lit, &ReplaceGeometryOpts::default())?.0;
        moved.push(FollowedMoved { part: *part, faces });
        if !always_follows(marks, p) {
            unmarked_followed.push(*part);
        }
    }
    moved.sort_by_key(|m| m.part);
    let mut unattached: Vec<PartId> = unattached.into_iter().collect();
    unattached.sort_unstable();
    let followed = unmarked_followed.iter().map(|part| format!("part {part} lay over a part that moved, and moved with it; mark it as an overlay to keep it so, or set it never to follow"));
    let left = unattached.iter().map(|part| format!("part {part} lay over hull faces that are gone, so its corners there stayed where they were"));
    // Pieces that went with one hull while part of them lies on another that went elsewhere, or stayed, stand over it now.
    let place = |host: PartId, p: &Vec3| if let Some(HullMotion::Rigid { m, .. }) = by_part.get(&host) { apply_point(m, p) } else { *p };
    let over = |l: &&Vec<(Vec3, PartId, PartId)>| l.iter().any(|(p, on, goes)| length(&sub(&place(*on, p), &place(*goes, p))) > OVERHANG_FT);
    let seams = found.values().filter(|_| whole).map(|b| (b.part, b.across.iter().filter(over).count())).filter(|x| x.1 > FEW_PIECES);
    let hang = seams.map(|(part, n)| format!("{n} pieces of the panel lines in part {part} lie across a seam: each went whole with the hull that most of it lies on, and no longer lies on the other")).collect::<Vec<_>>();
    let points = lost_points.iter().map(|(part, n)| format!("{n} {} of the panel lines in part {part} lay on hull that is gone, and stayed where {}", if *n == 1 { "point" } else { "points" }, if *n == 1 { "it was" } else { "they were" }));
    let notes = followed.chain(left).chain(points).chain(hang).collect();
    Ok(Followed { design, moved, unattached, unmarked_followed, notes, rigid, sheets, warnings: vec![] })
}

/// The faces `base` with the points `np` knows put at their new places, the points it moved, and how many faces that
/// touched. The corners are found by their places in `old`, the part before the edit (the same faces). A triangle whose
/// corners all lay on host triangles the edit turned inside out is turned with them, so it still faces out. A quad part's
/// face, both its triangles turned, has its left and right swapped instead, as transform_part mirrors a quad, so its up and
/// its UV slots stay.
pub(super) fn put(old: &Mesh, base: &Arc<Mesh>, np: &Places<Vec3>, turned: Option<&Places<bool>>, quad: bool) -> (Arc<Mesh>, Vec<Moved>, f64) {
    // The box round the points to move, grown past the weld's reach: a corner outside it welds to none of them.
    let mut near = BoxArea::none();
    for i in 0..np.points.count() {
        near.grow(&np.points.at(i as u32));
    }
    let (was, shown) = (old.shape.pos.view(), base.shape.pos.view());
    // Every corner, not only those it says something of: a corner over no host, or over a host the edit left, keeps the
    // triangle's side, and the triangle is stretched rather than turned.
    let turns = |t: u32| turned.is_some_and(|tn| was.tri(t).into_iter().all(|v| tn.get(v) == Some(true)));
    let mut to: Vec<(u32, Vec3)> = vec![];
    // Which corner comes to each place of the triangles turned.
    let mut from: Vec<(u32, u32)> = vec![];
    let mut faces: Vec<u32> = vec![];
    let mut shifts: Vec<Moved> = vec![];
    let mut named: HashSet<[u64; 3]> = HashSet::new();
    for f in 0..base.faces() {
        let first = to.len();
        for c in base.corners(f) {
            let at = was.at(c);
            if !(0..3).all(|k| at[k] >= near.lo[k] - 2.0 * FUZZ && at[k] <= near.hi[k] + 2.0 * FUZZ) {
                continue;
            }
            let Some(p) = np.get(at) else { continue };
            to.push((c, p));
            let v = shown.at(c);
            if named.insert(v.map(|x| (x + 0.0).to_bits())) {
                shifts.push(Moved { from: *v, to: p });
            }
        }
        if to.len() == first {
            continue;
        }
        faces.push(f);
        let start = base.corners(f).start;
        if !quad {
            from.extend(base.tris(f).filter(|t| turns(*t)).flat_map(|t| 3 * t..3 * t + 3).map(|c| (c, reversed(c))));
        } else if is_quad_layout(base, f) && base.tris(f).all(turns) {
            from.extend((0..6).map(|c| (start + c, start + quad_swapped(c))));
        }
    }
    let mut c = Columns::of(base);
    c.pos = c.pos.set(to);
    if !from.is_empty() {
        c.pos = c.pos.set(from.iter().map(|(at, x)| (*at, *c.pos.view().at(*x))));
        c.nrm = c.nrm.set(from.iter().map(|(at, x)| (*at, *base.nrm.view().at(*x))));
        if base.trail.is_some() {
            c.set_trailers(from.iter().map(|(at, x)| (*at, base.trailer(*x))));
        }
        if !quad {
            c.uv = c.uv.set(from.iter().map(|(at, x)| (*at, base.uv.at(*x))));
        }
    }
    // A face made again has no mapping hint.
    if base.hints.is_some() {
        c.set_hints(faces.iter().map(|f| (*f, None)));
    }
    (c.finish(Some(base)), shifts, faces.len() as f64)
}

/// The change an edit made, with what its overlay follow did added: the parts moved among the changed ones, the notes and warnings after the edit's own, and `overlays` when any part followed unmarked or was left over gone hull.
pub fn with_follow(change: &ChangeEvent, f: &Followed) -> ChangeEvent {
    let mut out = change.clone();
    if change.kind == ChangeKind::Companion || f.moved.is_empty() && f.unattached.is_empty() && f.warnings.is_empty() {
        return out;
    }
    if let Some(ids) = &mut out.ids {
        let changed: JsSet<PartId> = ids.changed.iter().copied().chain(f.moved.iter().map(|m| m.part)).collect();
        ids.changed = changed.iter().copied().collect();
    }
    out.notes.extend(f.notes.iter().cloned());
    out.warnings.extend(f.warnings.iter().cloned());
    if !f.unmarked_followed.is_empty() || !f.unattached.is_empty() {
        out.overlays = Some(OverlayFollow { followed: f.unmarked_followed.clone(), unattached: f.unattached.clone() });
    }
    out
}

// ------------------------------------------------------------------ how a part's points moved by place

/// Each point of `a` that moved, with where the point at the same place in `b` (same faces, triangles and order) is; None
/// when they differ in shape or a point splits. `reversed`: each triangle of `b` is in the opposite order, as a mirror leaves
/// it.
fn by_index(a: &Arc<Mesh>, b: &Arc<Mesh>, reversed: bool) -> Option<Vec<[Vec3; 2]>> {
    if !same_shape(a, b) {
        return None;
    }
    let key = |p: &Vec3| p.map(|x| (x + 0.0).to_bits());
    let mut place: QuickMap<[u64; 3], u32> = QuickMap::default();
    let mut pairs: Vec<[Vec3; 2]> = vec![];
    for (p, mut q) in a.shape.pos.view().tris().zip(b.shape.pos.view().tris()) {
        if reversed {
            q.reverse();
        }
        for (p, q) in p.into_iter().zip(q) {
            let at = *place.entry(key(p)).or_insert(pairs.len() as u32) as usize;
            if at == pairs.len() {
                pairs.push([*p, *q]);
            } else if pairs[at][1] != *q {
                return None;
            }
        }
    }
    pairs.retain(|[p, q]| p != q);
    Some(pairs)
}

/// A motion as the original has it: corners moved by place are named point by point, or read again where they can't be.
pub(crate) fn motion_by_points(m: &HullMotion, before: &Design, after: &Design) -> HullMotion {
    let HullMotion::ByPlace { part, reversed } = m else { return m.clone() };
    let mesh = |d: &'_ Design| d.parts.held(*part).and_then(|p| own_mesh(p)).cloned();
    match mesh(before).zip(mesh(after)).and_then(|(b, a)| by_index(&b, &a, *reversed)) {
        Some(points) => HullMotion::Moved { part: *part, points },
        None => HullMotion::Reseat { part: *part, points: None },
    }
}

// ------------------------------------------------------------------ the companion's marks on the points that moved

type Maps = JsMap<u32, Box<dyn Fn(&Vec3) -> Option<Vec3>>>;

/// One stage of an edit's moved points, with the designs before and after it. `pins_only`: a merge's, whose seams go stale as a
/// remade part's do, and whose face marks go by place; `more`, the further places of points that went to several.
struct UvMove {
    maps: Maps,
    step: PinStep,
    pins_only: bool,
    more: Vec<Maps>,
}

/// What an edit and its follow did to the points a companion's marks are kept by: the UV pins, seams and face marks on
/// points moved one by one go with them, and a marked overlay moved whole carries its entries (api/index.ts runFollowing's
/// UvMoves, and commandOf's companion step).
pub(crate) struct CarriedMarks<'a> {
    /// The designs around the edit itself, before the follow, and the planes withSymmetry names. For a wrapper `before` is
    /// what its own edits left: each of them has carried its marks, and only what the wrapper did itself is left.
    pub step: PinStep,
    /// How the edit moved its points, none by place (`motion_by_points`). Empty for an edit that moves every part by one
    /// matrix (scaleShip, transformDesign), whose own record carries them.
    pub motions: &'a [HullMotion],
    /// A wrapper's own edits' motions.
    pub carried: &'a [HullMotion],
    pub followed: Option<&'a Followed>,
    /// The parts it made from the faces of others, and the companion it began with: the record may have dropped those others.
    pub made_from: &'a [MadeFrom],
    pub from: &'a Companion,
}

fn moves<'p>(points: impl Iterator<Item = &'p [Vec3; 2]>) -> Box<dyn Fn(&Vec3) -> Option<Vec3>> {
    moved_map(&points.map(|[from, to]| Moved { from: *from, to: *to }).collect::<Vec<_>>())
}

impl CarriedMarks<'_> {
    /// The edit's own moves. For a wrapper `all` takes in the points its edits moved too, from where they were before it.
    fn own_stages(&self, all: bool) -> Vec<UvMove> {
        let key = |p: &Vec3| p.map(|x| (x + 0.0).to_bits());
        let gone = |part: PartId| -> HashSet<[u64; 3]> {
            let of = self.carried.iter().filter(|m| !all && m.part() == part);
            of.flat_map(|m| match m {
                HullMotion::Moved { points, .. } => &points[..],
                _ => &[],
            })
            .map(|x| key(&x[0]))
            .collect()
        };
        let mut out = vec![];
        let mut maps: Maps = JsMap::new();
        // The first place each point went, then the second, and so on (a wrapper's may go to several).
        let mut merged: Vec<Maps> = vec![];
        for m in self.motions {
            match m {
                HullMotion::Moved { part, points } if !points.is_empty() => {
                    let gone = gone(*part);
                    maps.set(u32::from(part.0), moves(points.iter().filter(|x| !gone.contains(&key(&x[0])))));
                }
                HullMotion::Reseat { part, points: Some(points) } => {
                    let mut times: HashMap<[u64; 3], usize> = HashMap::new();
                    let mut turns: Vec<Vec<&[Vec3; 2]>> = vec![vec![]];
                    for x in points {
                        let n = times.entry(key(&x[0])).or_default();
                        if *n == turns.len() {
                            turns.push(vec![]);
                        }
                        turns[*n].push(x);
                        *n += 1;
                    }
                    for (n, l) in turns.into_iter().enumerate() {
                        if n == merged.len() {
                            merged.push(JsMap::new());
                        }
                        merged[n].set(u32::from(part.0), moves(l.into_iter()));
                    }
                }
                _ => {}
            }
        }
        if !maps.is_empty() {
            out.push(UvMove { maps, step: self.step.clone(), pins_only: false, more: vec![] });
        }
        if !merged.is_empty() {
            let more = merged.split_off(1);
            out.extend(merged.pop().map(|maps| UvMove { maps, step: self.step.clone(), pins_only: true, more }));
        }
        out
    }

    fn stages(&self) -> Vec<UvMove> {
        let mut out = self.own_stages(false);
        // The overlays the follow moved corner by corner (not whole): each point by its place in their faces.
        if let Some(f) = self.followed {
            let mut maps: Maps = JsMap::new();
            for m in f.moved.iter().filter(|m| f.rigid.iter().all(|r| r.0 != m.part)) {
                let mesh = |d: &Design| d.parts.held(m.part).and_then(|p| own_mesh(p)).cloned();
                let pairs = mesh(&self.step.after).zip(mesh(&f.design)).and_then(|(a, b)| by_index(&a, &b, false));
                if let Some(pairs) = pairs.filter(|p| !p.is_empty()) {
                    maps.set(u32::from(m.part.0), moves(pairs.iter()));
                }
            }
            if !maps.is_empty() {
                out.push(UvMove { maps, step: PinStep { before: self.step.after.clone(), after: f.design.clone(), planes: None }, pins_only: false, more: vec![] });
            }
        }
        out
    }

    /// The pins of `c` that the moves give up, and where each pin they carried went.
    pub fn pins(&self, c: &Companion) -> Result<(Vec<UvPin>, Vec<PinTrail>), SohError> {
        let Some(pins) = c.surface.as_ref().and_then(|s| s.uv_pins.as_ref()).filter(|p| !p.is_empty()) else { return Ok((vec![], vec![])) };
        let mut pins = pins.to_vec();
        let (mut gone, mut trails) = (vec![], vec![]);
        for m in self.stages() {
            let f = follow_pins(&pins, &m.maps, &m.step, Some(&m.more))?;
            let carried = pins.into_iter().zip(f.to).filter(|(from, now)| now.len() != 1 || now[0] != *from);
            trails = trails_on(trails, carried.map(|(from, now)| PinTrail { from, now }).collect());
            pins = f.pins;
            gone.extend(f.dropped);
        }
        Ok((gone, trails))
    }

    /// Where a wrapper as a whole took a point pinned before it: one place, or several.
    pub fn places(&self) -> impl Fn(&UvPin) -> Vec<Vec3> {
        let stages = self.own_stages(true);
        move |p| {
            let maps = stages.iter().flat_map(|m| std::iter::once(&m.maps).chain(&m.more));
            maps.filter_map(|m| m.get(&u32::from(p.on_mesh.part.0))?(&p.at)).collect()
        }
    }

    /// Where a wrapper as a whole may have taken a corner of a part: every place its point went, and for a part made whole
    /// across a plane, where the mirror image of what became of its mirror image is, which is what the far half is made from.
    fn corner_places(&self) -> impl Fn(PartId, &Vec3) -> Vec<Vec3> + '_ {
        let cell = |p: &Vec3| p.map(|x| (x / PIN_FT).floor() as i64);
        let mut points: HashMap<(PartId, [i64; 3]), Vec<&[Vec3; 2]>> = HashMap::new();
        for m in self.motions {
            if let HullMotion::Moved { part, points: l } | HullMotion::Reseat { part, points: Some(l) } = m {
                l.iter().for_each(|x| points.entry((*part, cell(&x[0]))).or_default().push(x));
            }
        }
        let went = move |part: PartId, p: &Vec3| -> Vec<Vec3> {
            let (c, mut out) = (cell(p), vec![]);
            for n in 0..27 {
                let near = [c[0] + n / 9 - 1, c[1] + n / 3 % 3 - 1, c[2] + n % 3 - 1];
                let at = points.get(&(part, near)).into_iter().flatten().filter(|x| (0..3).all(|k| (x[0][k] - p[k]).abs() <= PIN_FT));
                out.extend(at.map(|x| x[1]));
            }
            out.extend(self.motions.iter().filter_map(|m| match m {
                HullMotion::Rigid { part: of, m } if *of == part => Some(apply_point(m, p)),
                _ => None,
            }));
            out
        };
        move |part, p| {
            let mut out = went(part, p);
            if let Some(plane) = self.step.planes.as_ref().and_then(|l| l.get(&u32::from(part.0))) {
                let k = plane.k as usize;
                let across = |p: &Vec3| -> Vec3 { std::array::from_fn(|i| if i == k { 2.0 * plane.at - p[i] } else { p[i] }) };
                out.extend(went(part, &across(p)).iter().map(across));
                // What ends near the plane is put on it.
                let on: Vec<Vec3> = out.iter().filter(|q| (q[k] - plane.at).abs() < SLIVER_ALTITUDE_FT).map(|q| std::array::from_fn(|i| if i == k { plane.at } else { q[i] })).collect();
                out.extend(on);
            }
            out
        }
    }

    /// For a wrapper: `c` with the seams and face marks its edits carried to where the far half no longer has them put where
    /// the wrapper as a whole took them.
    pub fn give_back(&self, c: Arc<Companion>, before: &State, after: &Design) -> Arc<Companion> {
        if !c.surface.as_ref().is_some_and(|s| marks_points(s)) {
            return c;
        }
        let c = marks_given_back(&c, before.companion(), before.design(), after, self.corner_places());
        marks_over_wrapper(&c, before.companion(), before.design(), after, &self.corner_places())
    }

    /// `c`, as the edit's own record left it, with the marks carried on the parts that were there, and on those made from them.
    pub fn carry(&self, c: &Arc<Companion>, d: &Arc<Design>) -> Result<Arc<Companion>, SohError> {
        Ok(marks_of_new_parts(&self.carried_on(c, d)?, self.from, &self.step.before, d, self.made_from))
    }

    /// The first of the two: on the points that moved, then on the faces that were cut
    /// anew (companion/face_marks.rs), and what is known of a room's walls (build/room_owned.rs). `d` is the design after the
    /// follow.
    fn carried_on(&self, c: &Arc<Companion>, d: &Arc<Design>) -> Result<Arc<Companion>, SohError> {
        let was = follow_rigid(c, d, self.followed.map_or(&[], |f| &f.rigid))?;
        // The record of a mark or of panel lines whose hull moved under it.
        let was = move_sheets(&was, self.followed.map_or(&[], |f| &f.sheets));
        let c = looks_after_cut(&was, &self.step.before, d)?;
        let points = was.surface.as_ref().is_some_and(|s| marks_points(s));
        if !points && was.hidden_faces.is_empty() {
            return Ok(c);
        }
        let stages = self.stages();
        let c = if points {
            stages.iter().try_fold(c, |c, m| if m.pins_only { move_pins(&c, &m.maps, &m.step, Some(&m.more)) } else { move_surface_uv(&c, &m.maps, Some(&m.step)) })?
        } else {
            c
        };
        // A merge's too: where it took a point first.
        let went = |part: PartId, p: &Vec3| -> Option<Vec3> {
            stages.iter().fold(None, |at: Option<Vec3>, m| m.maps.get(&u32::from(part.0)).and_then(|f| f(at.as_ref().unwrap_or(p))).or(at))
        };
        Ok(marks_after_cut(&c, &was, &self.step.before, d, &went))
    }
}

/// Whether the texture list keeps anything by a corner's place: seams, pins, weights, own texels or a layer's mask.
fn marks_points(s: &SurfaceEntry) -> bool {
    fn some<T>(l: &Option<Arc<Vec<T>>>) -> bool {
        l.as_ref().is_some_and(|l| !l.is_empty())
    }
    some(&s.seams) || some(&s.uv_pins) || some(&s.detail) || some(&s.own_texels) || s.stacks.is_some()
}

// ------------------------------------------------------------------ marking an overlay

/// The beginning of the refusals.
const MARK: &str = "can't mark the overlay";

named! {
    pub enum SetOverlayMode {
        Follow = "follow",
        Never = "never",
        Auto = "auto",
    }
}

impl FromValue for SetOverlayMode {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let mode = if let Value::Str(s) = v { SetOverlayMode::from_name(s) } else { None };
        mode.ok_or_else(|| SohError::new(format!("{place}: the mode is 'follow', 'never' or 'auto', got {}", super::slice::json_text(Some(v)))))
    }
}

/// setOverlay(part, mode): mark a part as an overlay ('follow': it moves with the hull under it in every edit that moves the
/// hull, rigidly with a Parts-level move), as never to follow ('never'), or clear the mark ('auto': a Decal part, or a Mesh
/// part lying just over the hull, follows; nothing else does). Kept in the companion by part id; one undo step that changes
/// no geometry.
#[derive(Clone)]
pub struct SetOverlay {
    pub part: PartId,
    pub mode: SetOverlayMode,
}

impl Op for SetOverlay {
    fn label(&self) -> String {
        match self.mode {
            SetOverlayMode::Follow => "Attach to Hull",
            SetOverlayMode::Never => "Detach from Hull",
            SetOverlayMode::Auto => "Clear overlay mark",
        }
        .to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let part = self.part;
        let p = before.design().parts.held(part).ok_or_else(|| SohError::new(format!("{MARK}: there is no part {part}")))?;
        if own_mesh(p).is_none() {
            return Err(SohError::new(format!("{MARK}: part {part} has no faces of its own to follow with (a part with states or a path)")));
        }
        let note = match self.mode {
            SetOverlayMode::Follow => format!("part {part} is marked as an overlay: it moves with the hull under it"),
            SetOverlayMode::Never => format!("part {part} never follows the hull under it"),
            SetOverlayMode::Auto => format!("part {part}'s overlay mark is cleared"),
        };
        let told = ChangeEvent::companion(vec![CompanionKey::Surface]).with_notes([note]);
        Ok(Made::new(before.design().clone(), told).recording(move |c, d| {
            let was = marks_of(&c).cloned().unwrap_or_default();
            let mut marks = was.clone();
            match self.mode {
                SetOverlayMode::Follow => marks.insert(part, OverlayMode::Follow),
                SetOverlayMode::Never => marks.insert(part, OverlayMode::Never),
                SetOverlayMode::Auto => marks.remove(&part),
            };
            if marks == was {
                return Ok(c);
            }
            let entry = surface_of(d, &c)?;
            Ok(with_marks(&c, (*entry).clone(), marks))
        }))
    }
}

#[cfg(test)]
mod grid_tests {
    use super::*;
    use crate::model::testing::mixed_tris;

    #[test]
    fn the_cells_give_a_large_triangle_as_filing_it_everywhere_would() {
        let tris: Vec<HostTri> = mixed_tris().into_iter().map(|tri| HostTri { part: PartId(1), tri, n: [0.0, 0.0, 1.0], side: 1.0 }).collect();
        for reach in [0.15, 0.5] {
            let c = TriCells::new(&tris, reach);
            assert!(c.coarse.len() > 1 && c.small.held.len() + c.coarse.values().map(|f| f.held.len()).sum::<usize>() < 70 * tris.len());
            let cell = |x: f64| (x / c.size).floor();
            for p in tris.iter().take(500).flat_map(|t| [t.tri[0], scale(&add(&t.tri[1], &t.tri[2]), 0.5), t.tri[2].map(|x| x + 7.0)]) {
                let holds = |t: &HostTri| {
                    let b = box_of(&t.tri.each_ref());
                    (0..3).all(|k| cell(b.lo[k] - reach) <= cell(p[k]) && cell(p[k]) <= cell(b.hi[k] + reach))
                };
                let every: Vec<u32> = (0..tris.len() as u32).filter(|i| holds(&tris[*i as usize])).collect();
                assert_eq!(c.near(&p, &mut vec![]), every);
            }
        }
    }
}

#[cfg(test)]
mod solid_tests {
    use super::*;
    use crate::build::shapes::faces_from_polygons;
    use crate::format::build::box_faces;
    use crate::format::part_types::DOOR;
    use crate::model::mat4::translation;
    use crate::model::testing::{design, plain};

    fn part(id: u16, ty: u8, mesh: Arc<Mesh>) -> Arc<Part> {
        Arc::new(plain(id, ty, 0, PartBody::List { mesh, suffix: Arc::default() }))
    }
    fn joined(boxes: &[[Vec3; 2]]) -> Arc<Mesh> {
        let mut b = crate::mesh::MeshBuilder::new(0, 0);
        for [lo, hi] in boxes {
            let m = box_faces(lo, hi);
            b.copy_faces(&m, 0..m.faces());
        }
        b.finish(None)
    }
    /// Four legs, a seat and a back, its feet at `at`.
    fn chair(id: u16, at: Vec3) -> Arc<Part> {
        let leg = |x: f64, y: f64| [[x, y, 0.0], [x + 0.2, y + 0.2, 1.4]];
        let l = [leg(0.0, 0.0), leg(1.3, 0.0), leg(0.0, 1.3), leg(1.3, 1.3), [[0.0, 0.0, 1.4], [1.5, 1.5, 1.5]], [[0.0, 1.4, 1.5], [1.5, 1.5, 3.0]]];
        part(id, MESH, joined(&l.map(|b| b.map(|p| add(&p, &at)))))
    }
    /// A sheet that looks up, `gap` over 0: four corners on each side of `middle`.
    fn sheet(id: u16, [x0, middle, x1]: [f64; 3], gap: f64) -> Arc<Part> {
        let quad = |a: f64, b: f64| vec![[a, 1.0, gap], [b, 1.0, gap], [b, 1.2, gap], [a, 1.2, gap]];
        part(id, MESH, faces_from_polygons(&[quad(x0, middle), quad(middle, x1)], None).unwrap())
    }
    fn hull(id: u16, x: [f64; 2]) -> Arc<Part> {
        part(id, HULL, box_faces(&[x[0], 0.0, -5.0], &[x[1], 10.0, 0.0]))
    }
    /// What followed, and how far each of the part's points went, when parts `ids` move whole.
    fn moved(d: &Arc<Design>, ids: &[u16], by: Vec3) -> (Followed, impl Fn(u16) -> Vec<f64>) {
        moved_by(d, ids, translation(&by))
    }
    fn moved_by(d: &Arc<Design>, ids: &[u16], m: Mat4) -> (Followed, impl Fn(u16) -> Vec<f64>) {
        let ids: Vec<PartId> = ids.iter().map(|x| PartId(*x)).collect();
        let after = transform_parts(d, &ids, &m).unwrap().0;
        let motions: Vec<HullMotion> = ids.iter().map(|part| HullMotion::Rigid { part: *part, m }).collect();
        let f = follow_overlays(d, &after, &Arc::new(Companion::default()), &motions, &FollowOverlaysO::default()).unwrap();
        let mesh = |d: &Arc<Design>, id: u16| own_mesh(d.parts.held(PartId(id)).unwrap()).unwrap().clone();
        let (d, end) = (d.clone(), f.design.clone());
        let went = move |id: u16| mesh(&d, id).shape.pos.view().iter().zip(mesh(&end, id).shape.pos.view().iter()).map(|(a, b)| length(&sub(a, b))).collect();
        (f, went)
    }

    #[test]
    fn a_solid_thing_is_never_bent_by_what_moves_beside_it_or_under_it() {
        // Two chairs that overlap, the second a hair higher: its seat lies over the other's as an overlay would. A console half over two hulls, sunk in as
        // its base is, with a face a hair over them.
        let console = joined(&[[[8.0, 2.0, -0.5], [12.0, 4.0, 0.02]], [[9.0, 2.0, 0.02], [11.0, 3.0, 3.0]]]);
        let d = design(vec![hull(1, [0.0, 10.0]), hull(2, [10.0, 20.0]), chair(3, [3.0, 5.0, 0.01]), chair(4, [3.8, 5.4, 0.03]), part(5, MESH, console)]);
        for ids in [&[3][..], &[4], &[1], &[2], &[1, 2], &[5]] {
            let (f, went) = moved(&d, ids, [0.4, 0.3, 1.0]);
            assert!(f.moved.is_empty() && f.notes.is_empty() && f.unattached.is_empty(), "{ids:?}: {:?}", f.notes);
            for id in [3, 4, 5].into_iter().filter(|id| !ids.contains(id)) {
                assert!(went(id).iter().all(|x| *x == 0.0), "{ids:?} moved {id}");
            }
        }
        // Nor by some of the points of what is beside it.
        let after = transform_parts(&d, &[PartId(3)], &translation(&[0.0, 0.0, 0.5])).unwrap().0;
        let mesh = |d: &Design| own_mesh(d.parts.held(PartId(3)).unwrap()).unwrap().clone();
        let points = by_index(&mesh(&d), &mesh(&after), false).unwrap();
        let f = follow_overlays(&d, &after, &Arc::new(Companion::default()), &[HullMotion::Moved { part: PartId(3), points }], &FollowOverlaysO::default()).unwrap();
        assert!(f.moved.is_empty());
    }

    #[test]
    fn panel_lines_follow_their_hull_and_over_two_hulls_the_one_that_moves() {
        let d = design(vec![hull(1, [0.0, 10.0]), hull(2, [10.0, 20.0]), sheet(3, [2.0, 4.0, 6.0], 0.02), sheet(4, [8.0, 10.0, 12.0], 0.02)]);
        let by = [0.0, 0.0, 1.0];
        let (f, went) = moved(&d, &[1], by);
        assert_eq!(f.unmarked_followed, [PartId(3), PartId(4)]);
        assert!(went(3).iter().all(|x| (x - 1.0).abs() < 1e-9));
        let over = went(4);
        assert!(over.iter().any(|x| (x - 1.0).abs() < 1e-9) && over.contains(&0.0), "{over:?}");
        let (_, went) = moved(&d, &[1, 2], by);
        assert!(went(4).iter().all(|x| (x - 1.0).abs() < 1e-9));
    }

    #[test]
    fn lines_of_which_a_few_points_hang_off_or_half_since_a_hull_went_still_follow() {
        // A strip along x, a corner pair each foot.
        let strip = |id: u16, from: f64, to: f64| {
            let quads: Vec<Vec<Vec3>> = (0..(to - from) as u32).map(|k| from + f64::from(k)).map(|a| vec![[a, 1.0, 0.02], [a + 1.0, 1.0, 0.02], [a + 1.0, 1.2, 0.02], [a, 1.2, 0.02]]).collect();
            part(id, MESH, faces_from_polygons(&quads, None).unwrap())
        };
        // Past the hull's end by a tenth of the points, by nearly half, and by most.
        let d = design(vec![hull(1, [0.0, 10.0]), strip(2, 1.0, 11.0), strip(3, 3.0, 16.0), strip(4, 8.0, 20.0)]);
        let (f, went) = moved(&d, &[1], [0.0, 0.0, 1.0]);
        assert_eq!(f.unmarked_followed, [PartId(2), PartId(3)]);
        // Moved whole, what hangs off goes with the rest.
        assert!([2, 3].iter().all(|id| went(*id).iter().all(|x| (x - 1.0).abs() < 1e-9)) && went(4).iter().all(|x| *x == 0.0));
    }

    #[test]
    fn lines_on_one_door_gear_turret_or_mesh_follow_it_and_those_over_two_dont() {
        for ty in [DOOR, LANDING_GEAR, TURRET, MESH] {
            let host = |id: u16, x: [f64; 2]| part(id, ty, box_faces(&[x[0], 0.0, -5.0], &[x[1], 10.0, 0.0]));
            let d = design(vec![host(1, [0.0, 10.0]), host(2, [10.0, 20.0]), sheet(3, [2.0, 4.0, 6.0], 0.02), sheet(4, [8.0, 10.0, 12.0], 0.02)]);
            let (f, went) = moved(&d, &[1], [0.0, 0.0, 1.0]);
            assert_eq!(f.unmarked_followed, [PartId(3)], "type {ty}");
            assert!(went(3).iter().all(|x| (x - 1.0).abs() < 1e-9));
        }
        // A bed that stands on a seat, and one piece against another.
        let bed = joined(&[[[3.1, 5.1, 1.52], [4.4, 6.2, 2.0]]]);
        let d = design(vec![chair(1, [3.0, 5.0, 0.0]), part(2, MESH, bed), chair(3, [4.51, 5.0, 0.0])]);
        for id in [1, 2, 3] {
            assert!(moved(&d, &[id], [0.0, 0.5, 0.0]).0.moved.is_empty(), "{id}");
        }
    }

    /// A sheet of quads, each joined to nothing, by their corners.
    fn loose(id: u16, quads: &[[Vec3; 4]]) -> Arc<Part> {
        part(id, MESH, faces_from_polygons(&quads.iter().map(|q| q.to_vec()).collect::<Vec<_>>(), None).unwrap())
    }
    fn flat(x0: f64, x1: f64, y: f64) -> [Vec3; 4] {
        [[x0, y, 0.02], [x1, y, 0.02], [x1, y + 0.2, 0.02], [x0, y + 0.2, 0.02]]
    }

    #[test]
    fn a_loose_piece_of_line_across_a_seam_goes_whole_with_the_hull_most_of_it_lies_on() {
        // Two on each hull, one 5 degrees off hull 1, and one over the seam by 0.1 ft, most of it on hull 1. A strip that is long on both.
        let off = [[6.0, 5.0, 0.01], [7.0, 5.0, 0.1], [7.0, 5.2, 0.1], [6.0, 5.2, 0.01]];
        let lines = loose(3, &[flat(1.0, 2.0, 1.0), flat(3.0, 4.0, 1.0), flat(12.0, 13.0, 1.0), flat(14.0, 15.0, 1.0), off, flat(9.5, 10.1, 3.0)]);
        let d = design(vec![hull(1, [0.0, 10.0]), hull(2, [10.0, 20.0]), lines, sheet(4, [8.0, 10.0, 12.0], 0.02)]);
        // Six corners a face.
        let quads = |went: Vec<f64>| -> Vec<Vec<f64>> { went.chunks(6).map(<[f64]>::to_vec).collect() };
        let all = |q: &[f64], x: f64| q.iter().all(|w| (w - x).abs() < 1e-9);
        for (id, goes) in [(1, [1.0, 1.0, 0.0, 0.0, 1.0, 1.0]), (2, [0.0, 0.0, 1.0, 1.0, 0.0, 0.0])] {
            let (f, went) = moved(&d, &[id], [0.0, 0.0, 1.0]);
            let q = quads(went(3));
            assert!(q.iter().zip(goes).all(|(q, x)| all(q, x)), "{id}: {q:?}");
            // The strip has points far out on both, so it bends at the seam.
            let over = went(4);
            assert!(over.iter().any(|x| (x - 1.0).abs() < 1e-9) && over.contains(&0.0), "{over:?}");
            assert!(!f.notes.iter().any(|n| n.contains("seam")), "one piece alone isn't told of");
        }
        // Of more than a few the edit says how many.
        let seam: Vec<[Vec3; 4]> = (0..5).map(|k| flat(9.5, 10.1, f64::from(k))).collect();
        let d = design(vec![hull(1, [0.0, 10.0]), hull(2, [10.0, 20.0]), loose(3, &seam)]);
        let told = |by: f64| moved(&d, &[1], [0.0, 0.0, by]).0.notes.iter().any(|n| n.starts_with("5 pieces of the panel lines in part 3"));
        assert!(told(1.0) && !told(0.2));
    }

    #[test]
    fn lines_on_a_face_that_is_only_cut_the_other_way_stay() {
        // A face of two triangles with a second skin 0.3 ft behind it, and a strip that runs a little past the face's edge.
        let [a, b, c, d] = [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 10.0, 0.0], [0.0, 10.0, 0.0]];
        let behind = vec![[-5.0, -5.0, -0.3], [15.0, -5.0, -0.3], [15.0, 15.0, -0.3], [-5.0, 15.0, -0.3]];
        let skin = |two: [[Vec3; 3]; 2]| faces_from_polygons(&[two[0].to_vec(), two[1].to_vec(), behind.clone()], None).unwrap();
        let ship = design(vec![part(1, HULL, skin([[a, b, c], [a, c, d]])), loose(3, &[flat(-0.05, 0.5, 3.0), flat(4.0, 6.0, 5.0), flat(9.5, 10.05, 7.0)])]);
        let after = replace_geometry(&ship, PartId(1), &skin([[a, b, d], [b, c, d]]), &ReplaceGeometryOpts::default()).unwrap().0;
        let lines = |d: &Design| own_mesh(d.parts.held(PartId(3)).unwrap()).unwrap().shape.pos.view().iter().copied().collect::<Vec<Vec3>>();
        for motion in [HullMotion::Moved { part: PartId(1), points: vec![] }, HullMotion::Reseat { part: PartId(1), points: None }] {
            let f = follow_overlays(&ship, &after, &Arc::new(Companion::default()), &[motion], &FollowOverlaysO::default()).unwrap();
            assert_eq!(lines(&f.design), lines(&ship));
        }
    }

    #[test]
    fn a_hull_that_is_bent_bends_the_lines_on_it_and_leaves_those_on_the_next() {
        let d = design(vec![hull(1, [0.0, 10.0]), hull(2, [10.0, 20.0]), loose(3, &[flat(5.0, 6.0, 1.0), flat(9.5, 10.1, 3.0), flat(12.0, 13.0, 1.0)])]);
        // Hull 1's far side stays and its side at the seam goes up by 1.
        let mesh = |d: &Design, id: u16| own_mesh(d.parts.held(PartId(id)).unwrap()).unwrap().clone();
        let was = mesh(&d, 1);
        let mut c = Columns::of(&was);
        let up: Vec<(u32, Vec3)> = was.shape.pos.view().iter().enumerate().filter(|(_, p)| p[0] == 10.0 && p[2] == 0.0).map(|(i, p)| (i as u32, [p[0], p[1], 1.0])).collect();
        let points = up.iter().map(|(i, to)| [*was.shape.pos.view().at(*i), *to]).collect();
        c.pos = c.pos.set(up);
        let after = replace_geometry(&d, PartId(1), &c.finish(Some(&was)), &ReplaceGeometryOpts::default()).unwrap().0;
        let f = follow_overlays(&d, &after, &Arc::new(Companion::default()), &[HullMotion::Moved { part: PartId(1), points }], &FollowOverlaysO::default()).unwrap();
        let end = mesh(&f.design, 3);
        for (p, q) in mesh(&d, 3).shape.pos.view().iter().zip(end.shape.pos.view().iter()) {
            // On hull 1 up with its slope, which is a tenth; on hull 2, and past the seam, not at all.
            let want = if p[0] < 10.0 { p[0] / 10.0 } else { 0.0 };
            assert!((q[2] - p[2] - want).abs() < 0.01, "{p:?} went to {q:?}");
        }
    }

    #[test]
    fn what_hangs_off_a_hull_turns_and_grows_with_it() {
        // Its last corners are 1 ft past the hull's end, on nothing.
        let d = design(vec![hull(1, [0.0, 10.0]), sheet(2, [6.0, 9.0, 11.0], 0.02)]);
        let (co, si) = (0.9396926207859084, 0.3420201433256687);
        for m in [[co, -si, 0.0, 2.0, si, co, 0.0, 1.0, 0.0, 0.0, 1.0, 3.0, 0.0, 0.0, 0.0, 1.0], [1.1, 0.0, 0.0, 0.0, 0.0, 1.1, 0.0, 0.0, 0.0, 0.0, 1.1, 0.0, 0.0, 0.0, 0.0, 1.0]] {
            let (f, _) = moved_by(&d, &[1], m);
            let mesh = |d: &Design| own_mesh(d.parts.held(PartId(2)).unwrap()).unwrap().clone();
            for (p, q) in mesh(&d).shape.pos.view().iter().zip(mesh(&f.design).shape.pos.view().iter()) {
                // Under a scale the height over the hull stays.
                assert!(length(&sub(&apply_point(&m, p), q)) < 0.003, "{p:?} went to {q:?}");
            }
        }
    }
}
