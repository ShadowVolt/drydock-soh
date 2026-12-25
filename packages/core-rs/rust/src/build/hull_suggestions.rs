// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The finalize pass's volume suggestions (build/hull-suggestions.ts): closed Hull boxes that add grid volume where nobody
//! sees them. HullVolume counts the game's whole-metre grid corners inside some Hull part
//! (OpenShoresMain@1c4a45c src/lib/data/designs/auscparts.cpp:5294-5325, 9874-9959), so
//! - a hidden core: a box inside a hull skin made of thin parts, where no Hull part holds the corners, adds them;
//! - a stacked part: a box inside a Hull part whose grid starts on another whole metre. The game keys a corner by its exact
//!   doubles (a QMap<AuPoint, bool>), and `min + i * voxelSize` from another `min` often gives other last digits, so the
//!   same space is counted twice. A rounding quirk of the game, offered unticked.
//!
//! How: cells on the game's lattice (one whole metre, or k of them when the hulls span more than 96 cells), each centred on a
//! grid corner. A cell any Hull face touches is a wall (the triangle-box overlap test by separating axes, Akenine-Möller
//! 2001), so a closed skin can't leak however thin it is; the outside is flooded from a border of empty cells through faces
//! only (6-connectivity); what is left is inside. Cells near any part that isn't a Hull are taken out. The largest box of
//! free cells is found exactly by slab AND: for each bottom layer, the running AND of the layers above it, and the largest
//! rectangle of each AND (the histogram and its stack). Ties go to the lowest corner. Every suggestion's gain is then
//! measured by adding it, and one that adds an error or a warning isn't offered.

use crate::build::new_part::{new_part, NewPartOptions, PartGeometry};
use crate::build::offset_search::{new_trouble, CheckFn};
use crate::checks::index::{check_design, CheckOptions};
use crate::checks::problem::Problem;
use crate::format::build::box_faces;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{HULL, LIFT};
use crate::format::parts::{Part, PartBody, PartId, PartKind};
use crate::format::units::FEET_PER_METER;
use crate::geometry::obstruction::live_parts;
use crate::geometry::rasterise::{lift_stop_meshes, part_faces};
use crate::geometry::silhouette::OBSTRUCT_MARGIN_FT;
use crate::geometry::volume::{grid_round, hull_grids, hull_volume_parts, HullGrid};
use crate::given::{stopped, TypeOrName};
use crate::js::jsnum::{js_max, js_min, js_round, to_js_string};
use crate::js::map::JsMap;
use crate::mesh::Columns;
use crate::model::bodies::path_ends;
use crate::model::commands::add_part;
use crate::model::state_parts::{LIFT_CAR, LIFT_ROOM_VOID};
use crate::planned::Makers;
use crate::vec3::{box_of, cross, dot, sub, Bounds, Vec3};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

const VS: f64 = FEET_PER_METER;

/// At most this many of each kind are offered.
pub const MAX_SUGGESTIONS: usize = 3;
/// A suggestion is offered only when it gains at least this share of the hull volume.
pub const MIN_SUGGESTION_SHARE: f64 = 0.005;
/// At most this many cells on the longest side; past it a cell is k whole metres.
pub const MAX_CELLS_PER_SIDE: f64 = 96.0;
/// How far a box's faces stand past its outermost grid corners, in metres: clear of the half-metre rounding ties.
pub const BOX_FACE_PAST_M: f64 = 0.35;

/// A box to add: its id, kind, measured gain in m³, the hull part it sits in, where it sits, and the part. The id names the
/// place: `core@-3,2,1..4,6,3` is the core box over the grid corners from (-3, 2, 1) to (4, 6, 3) m, and
/// `stacked-14@0,-2,1..5,2,3` the box stacked inside Hull part 14 over those corners. After an edit an id means the same box
/// or none, never another one.
#[derive(Clone)]
pub struct HullSuggestion {
    pub id: String,
    pub kind: HullSuggestionKind,
    pub gain: f64,
    /// The Hull part it sits in: whose paint and texture slot it takes.
    pub near: PartId,
    /// The grid corners the box spans, low and high, in whole metres of the design it was made for.
    pub from: Vec3,
    pub to: Vec3,
    /// Which of HullVolume's estimates sets the hull volume with the box added (hull_volume_parts): the summed outlines of the
    /// hulls, the grid corners, or the box round the hulls. A stacked box gains through it by counting the same space twice.
    pub by: HullSuggestionBy,
    /// The Hull part to add, under the lowest free id of the design it was made for.
    pub part: Arc<Part>,
    /// The grid corners the box should add, from the cells: what its gain is when the grid sets the volume.
    pub points: f64,
}

named! {
    /// Inside the skin where no Hull part is, or inside a Hull part.
    pub enum HullSuggestionKind {
        Core = "core",
        Stacked = "stacked",
    }
}

named! {
    /// The estimate that sets the hull volume.
    pub enum HullSuggestionBy {
        Outlines = "outlines",
        Grid = "grid",
        BoxArea = "box",
    }
}

#[derive(Clone)]
pub struct HullSuggestions {
    pub suggestions: Vec<HullSuggestion>,
    /// Why there are none of a kind, or what was left out, a sentence each.
    pub notes: Vec<String>,
}

#[derive(Default)]
pub struct SuggestOptions<'a> {
    /// The check a suggestion must add no error or warning to; checkDesign's problems by default.
    pub check: Option<&'a CheckFn<'a>>,
    /// The check's problems for the design itself, when the caller has them already: not checked again.
    pub before: Option<&'a [Problem]>,
}

/// How far the suggestions are: `done` of the `of` boxes measured.
#[derive(Clone)]
pub struct SuggestProgress {
    pub done: f64,
    pub of: f64,
}

/// A suggestion's id from its kind, hull part and corners: the place, not a rank.
pub fn suggestion_id(kind: HullSuggestionKind, near: PartId, p0: &Vec3, p1: &Vec3) -> String {
    let words = |p: &Vec3| p.map(to_js_string).join(",");
    let head = if kind == HullSuggestionKind::Core { "core".to_owned() } else { format!("stacked-{near}") };
    format!("{head}@{}..{}", words(p0), words(p1))
}

// ------------------------------------------------------------------ the triangle-box test

/// How much `triangle_touches_box` widens the box by, unless told otherwise.
pub const BOX_EPS: f64 = 1e-6;

/// Whether the triangle touches the box of centre `c` and half size `h` on every axis (touching counts): no separating axis
/// among the box's three face normals, the triangle's normal and the nine edge-by-axis cross products (Akenine-Möller, "Fast
/// 3D Triangle-Box Overlap Testing", 2001; written from the paper's idea). `eps` widens the box, so a face lying on a cell's
/// side wall marks both cells.
pub fn triangle_touches_box(c: &Vec3, h: f64, t: [&Vec3; 3], eps: f64) -> bool {
    let r0 = h + eps;
    let v = t.map(|p| sub(p, c));
    let apart = |p: [f64; 3], r: f64| p.iter().all(|x| *x > r) || p.iter().all(|x| *x < -r);
    if (0..3).any(|k| apart(v.map(|p| p[k]), r0)) {
        return false;
    }
    let e = [sub(&v[1], &v[0]), sub(&v[2], &v[1]), sub(&v[0], &v[2])];
    let reach = |a: &Vec3| r0 * (a[0].abs() + a[1].abs() + a[2].abs());
    let n = cross(&e[0], &e[1]);
    if dot(&n, &v[0]).abs() > reach(&n) {
        return false;
    }
    const AXES: [Vec3; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    !e.iter().any(|ed| {
        AXES.iter().any(|u| {
            let ax = cross(u, ed);
            let r = reach(&ax);
            r != 0.0 && apart(v.map(|p| dot(&ax, &p)), r)
        })
    })
}

// ------------------------------------------------------------------ the cells

/// The cell grid: `k` whole metres a cell, `base` the lattice index (in metres) of cell 0's first corner, and its size.
struct Cells {
    k: f64,
    base: Vec3,
    n: [usize; 3],
}

/// The cells of a range on each axis, z slowest.
fn each_cell(r: [std::ops::RangeInclusive<usize>; 3]) -> impl Iterator<Item = [usize; 3]> {
    let [rx, ry, rz] = r;
    rz.flat_map(move |z| {
        let rx = rx.clone();
        ry.clone().flat_map(move |y| rx.clone().map(move |x| [x, y, z]))
    })
}

impl Cells {
    fn at(&self, [x, y, z]: [usize; 3]) -> usize {
        (z * self.n[1] + y) * self.n[0] + x
    }

    /// Cell `i`'s span on axis `a` in feet, from half a metre below its first corner to half a metre past its last.
    fn lo(&self, a: usize, i: usize) -> f64 {
        (self.base[a] + i as f64 * self.k - 0.5) * VS
    }

    fn hi(&self, a: usize, i: usize) -> f64 {
        (self.base[a] + i as f64 * self.k + self.k - 0.5) * VS
    }

    /// The cells whose span meets [lo, hi] on axis `a`, clipped to the grid.
    #[allow(clippy::reversed_empty_ranges)]
    fn range(&self, a: usize, lo: f64, hi: f64) -> std::ops::RangeInclusive<usize> {
        let cell = |v: f64| ((v / VS + 0.5 - self.base[a]) / self.k).floor();
        let (i0, i1) = (js_max(0.0, cell(lo)), js_min(self.n[a] as f64 - 1.0, cell(hi)));
        if i1 >= i0 { i0 as usize..=i1 as usize } else { 1..=0 }
    }

    /// The cell a lattice point lies in, from cell 0 on: outside the grid when it is under 0 or past `n`.
    fn cell_of(&self, a: usize, lattice: f64) -> f64 {
        ((lattice - self.base[a]) / self.k).floor()
    }

    /// The lattice corners of a cell box that starts at cell `from`.
    fn corners(&self, b: &CellBox, from: [usize; 3]) -> (Vec3, Vec3) {
        let first = |a: usize, i: usize| self.base[a] + (from[a] + i) as f64 * self.k;
        (std::array::from_fn(|a| first(a, b.lo[a])), std::array::from_fn(|a| first(a, b.hi[a]) + self.k - 1.0))
    }
}

/// The box round every vertex a part has anywhere: its faces, each state's mesh, a lift's car and void at every stop, a path's
/// ends.
fn part_box(p: &Arc<Part>) -> Option<Bounds> {
    let mut pts: Vec<Vec3> = vec![];
    if let Some(m) = part_faces(p) {
        return box_of(m.shape.pos.view().iter());
    }
    match &p.body {
        // A lift's state meshes are in its own frame; its car and room void stand at each stop. A body that doesn't decode
        // adds only the faces it has.
        PartBody::State(_) if p.ty == LIFT => {
            for s in [LIFT_CAR, LIFT_ROOM_VOID] {
                let Ok(stops) = lift_stop_meshes(p, Some(s)) else { break };
                stops.iter().for_each(|m| pts.extend(m.shape.pos.view().iter().copied()));
            }
        }
        PartBody::State(s) => s.meshes.iter().for_each(|m| pts.extend(m.mesh.shape.pos.view().iter().copied())),
        PartBody::Path(_) => pts.extend(path_ends(p).into_iter().flatten()),
        _ => {}
    }
    box_of(&pts)
}

/// What the cells hold.
struct Grid {
    g: Cells,
    /// Where a Hull face touches the cell.
    wall: Vec<bool>,
    /// The Hull part whose face marked the cell first, in part order; 0 when none.
    owner: Vec<PartId>,
    /// Where the outside reaches the cell.
    outside: Vec<bool>,
    /// Within the obstruct margin and a cell of a part that isn't a Hull.
    blocked: Vec<bool>,
    /// How many of the cell's corners some hull's grid holds.
    counted: Vec<u16>,
    grids: Vec<HullGrid>,
}

/// The lattice index (whole metres) of a grid coordinate in feet.
fn lattice_of(v: f64) -> f64 {
    js_round(v / VS)
}

/// The corners a hull's grid holds, each by its number on each axis, x slowest.
fn held_corners(h: &HullGrid) -> impl Iterator<Item = [usize; 3]> + '_ {
    let [n0, n1, n2] = [0, 1, 2].map(|a| h.n[a] as usize);
    (0..n0 * n1 * n2).filter(|bit| h.bits[bit >> 5] & (1 << (bit & 31)) != 0).map(move |bit| [bit / n2 / n1, bit / n2 % n1, bit % n2])
}

/// The lattice index of each corner coordinate of a hull's grid.
fn lattice_axes(h: &HullGrid) -> [Vec<f64>; 3] {
    std::array::from_fn(|a| h.axes[a].iter().map(|v| lattice_of(*v)).collect())
}

fn build_grid(d: &Arc<Design>, live: &[Arc<Part>], hulls: &[&Arc<Part>]) -> Result<Option<Grid>, SohError> {
    let Some(b) = box_of(hulls.iter().flat_map(|p| part_faces(p)).flat_map(|m| m.shape.pos.view().iter())) else { return Ok(None) };
    if !b.min[0].is_finite() {
        return Ok(None);
    }
    let l0 = b.min.map(|v| (v / VS).floor());
    let l1 = b.max.map(|v| (v / VS).ceil());
    let longest = (0..3).fold(f64::NEG_INFINITY, |m, a| js_max(m, l1[a] - l0[a] + 1.0));
    let k = js_max(1.0, (longest / MAX_CELLS_PER_SIDE).ceil());
    // One empty cell all round, so the flood starts outside.
    let g = Cells { k, base: l0.map(|v| v - k), n: std::array::from_fn(|a| (((l1[a] - l0[a] + 1.0) / k).ceil() + 2.0) as usize) };
    let size = g.n[0] * g.n[1] * g.n[2];
    let mut wall = vec![false; size];
    let mut owner = vec![PartId(0); size];
    let half = k * VS / 2.0;
    let middle = |a: usize, i: usize| (g.lo(a, i) + g.hi(a, i)) / 2.0;
    for p in hulls {
        let Some(m) = part_faces(p) else { continue };
        for t in m.shape.pos.view().tris() {
            let r = std::array::from_fn(|a| {
                let [x, y, z] = t.map(|q| q[a]);
                g.range(a, js_min(js_min(x, y), z) - 1e-6, js_max(js_max(x, y), z) + 1e-6)
            });
            for c in each_cell(r) {
                let i = g.at(c);
                if !wall[i] && triangle_touches_box(&std::array::from_fn(|a| middle(a, c[a])), half, t, BOX_EPS) {
                    wall[i] = true;
                    owner[i] = p.id;
                }
            }
        }
    }
    let outside = flood(&g, &wall);
    let mut blocked = vec![false; size];
    let pad = OBSTRUCT_MARGIN_FT + k * VS;
    for p in live.iter().filter(|p| p.ty != HULL) {
        let Some(b) = part_box(p) else { continue };
        for c in each_cell(std::array::from_fn(|a| g.range(a, b.min[a] - pad, b.max[a] + pad))) {
            blocked[g.at(c)] = true;
        }
    }
    let grids = hull_grids(d)?;
    let mut counted = vec![0u16; size];
    let mut seen: HashSet<u64> = HashSet::new();
    for h in &grids {
        let axes = lattice_axes(h);
        for ix in held_corners(h) {
            let l: Vec3 = std::array::from_fn(|a| axes[a][ix[a]]);
            let c: Vec3 = std::array::from_fn(|a| g.cell_of(a, l[a]));
            if (0..3).any(|a| c[a] < 0.0 || c[a] >= g.n[a] as f64) {
                continue;
            }
            // A lattice point two hulls both hold counts once here: the cell's corners, not the game's keys. The key is the
            // original's double, which is exact up to 512 m from the origin.
            let key = (l[0] * 4194304.0 + l[1]) * 4194304.0 + l[2];
            if seen.insert((key + 0.0).to_bits()) {
                let i = g.at(c.map(|v| v as usize));
                counted[i] = counted[i].wrapping_add(1);
            }
        }
    }
    Ok(Some(Grid { g, wall, owner, outside, blocked, counted, grids }))
}

/// The cells the outside reaches through cells that aren't walls, across faces only, from the border.
fn flood(g: &Cells, wall: &[bool]) -> Vec<bool> {
    let [nx, ny, nz] = g.n;
    let mut out = vec![false; wall.len()];
    let mut open: Vec<usize> = vec![];
    let mut push = |i: usize, open: &mut Vec<usize>| {
        if !out[i] && !wall[i] {
            out[i] = true;
            open.push(i);
        }
    };
    for [x, y, z] in each_cell([0..=nx - 1, 0..=ny - 1, 0..=nz - 1]) {
        if x == 0 || y == 0 || z == 0 || x == nx - 1 || y == ny - 1 || z == nz - 1 {
            push(g.at([x, y, z]), &mut open);
        }
    }
    // What it reaches is the same in whatever order the cells are taken.
    while let Some(i) = open.pop() {
        let c = [i % nx, i / nx % ny, i / (nx * ny)];
        for (a, by) in [1, nx, nx * ny].into_iter().enumerate() {
            if c[a] > 0 {
                push(i - by, &mut open);
            }
            if c[a] < g.n[a] - 1 {
                push(i + by, &mut open);
            }
        }
    }
    out
}

// ------------------------------------------------------------------ the largest box

/// A box of cells, inclusive at both ends, and how many cells it holds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CellBox {
    pub lo: [usize; 3],
    pub hi: [usize; 3],
    pub cells: usize,
}

/// A rectangle of a mask, inclusive at both ends.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MaskRectangle {
    pub x0: usize,
    pub y0: usize,
    pub x1: usize,
    pub y1: usize,
    pub area: usize,
}

/// The largest rectangle of set cells in an `nx` by `ny` mask (row-major, y rows): row by row, the column heights and a
/// monotone stack over them. Ties go to the lowest corner, y then x. None when the mask has none set.
pub fn largest_rectangle(mask: &[bool], nx: usize, ny: usize) -> Option<MaskRectangle> {
    let mut h = vec![0usize; nx];
    let mut stack: Vec<usize> = Vec::with_capacity(nx + 1);
    let mut best: Option<MaskRectangle> = None;
    for y in 0..ny {
        for (h, on) in h.iter_mut().zip(&mask[y * nx..(y + 1) * nx]) {
            *h = if *on { *h + 1 } else { 0 };
        }
        stack.clear();
        for x in 0..=nx {
            let cur = if x < nx { h[x] } else { 0 };
            while let Some(top) = stack.pop_if(|t| h[*t] >= cur) {
                let height = h[top];
                let x0 = stack.last().map_or(0, |l| l + 1);
                if height == 0 {
                    continue;
                }
                let r = MaskRectangle { x0, y0: y + 1 - height, x1: x - 1, y1: y, area: (x - x0) * height };
                if best.is_none_or(|b| r.area > b.area || (r.area == b.area && (r.y0, r.x0) < (b.y0, b.x0))) {
                    best = Some(r);
                }
            }
            stack.push(x);
        }
    }
    best
}

/// The largest box of set cells in a 3-D mask over `n` cells (x fastest, then y, then z): for each bottom layer z0, the AND
/// of layers z0..z1 and its largest rectangle, the box being that rectangle over those layers. Stops a bottom layer early
/// when what is left can't beat the best. Ties go to the lowest corner, z, then y, then x. Exact; None with none set.
pub fn largest_box(mask: &[bool], n: [usize; 3]) -> Option<CellBox> {
    let [nx, ny, nz] = n;
    let layer = nx * ny;
    let mut best: Option<CellBox> = None;
    for z0 in 0..nz {
        let beaten = |most: usize, best: &Option<CellBox>| best.is_some_and(|b| most * (nz - z0) <= b.cells);
        if beaten(layer, &best) {
            break;
        }
        let mut acc = mask[z0 * layer..(z0 + 1) * layer].to_vec();
        for z1 in z0..nz {
            if z1 > z0 {
                acc.iter_mut().zip(&mask[z1 * layer..(z1 + 1) * layer]).for_each(|(a, m)| *a &= *m);
            }
            let ones = acc.iter().filter(|a| **a).count();
            if ones == 0 || beaten(ones, &best) {
                break;
            }
            let Some(r) = largest_rectangle(&acc, nx, ny) else { break };
            let cells = r.area * (z1 - z0 + 1);
            if best.is_none_or(|b| cells > b.cells) {
                best = Some(CellBox { lo: [r.x0, r.y0, z0], hi: [r.x1, r.y1, z1], cells });
            }
        }
    }
    best
}

// ------------------------------------------------------------------ boxes as parts

/// The Hull part for a box of lattice corners `p0`..`p1` (whole metres): faces BOX_FACE_PAST_M past the outer corners, so its
/// rounded extents are those corners and no face sits on a rounding tie or a pixel edge. Its faces take the attributes
/// (paint, texture slot) of the first face of `near`. Normals are the box's outward axes, as box_faces makes them from the
/// corners.
pub fn box_part(d: &Arc<Design>, p0: &Vec3, p1: &Vec3, near: Option<&Arc<Part>>) -> Result<Arc<Part>, SohError> {
    let mut faces = box_faces(&p0.map(|v| (v - BOX_FACE_PAST_M) * VS), &p1.map(|v| (v + BOX_FACE_PAST_M) * VS));
    if let Some(m) = near.and_then(|p| part_faces(p)).filter(|m| m.faces() > 0) {
        let mut c = Columns::of(&faces);
        c.set_attrs((0..faces.faces()).map(|f| (f, m.attr(0))));
        faces = c.finish(Some(&faces));
    }
    new_part(d, &TypeOrName::Name("Hull".to_owned()), &PartGeometry::Faces { faces }, None, &NewPartOptions::default())
}

/// The corners of a box hull over lattice corners p0..p1 that no hull of `grids` holds, by the game's exact doubles.
fn new_corners(grids: &[HullGrid], p0: &Vec3, p1: &Vec3) -> usize {
    let axes: [Vec<f64>; 3] = std::array::from_fn(|a| {
        let first = grid_round((p0[a] - BOX_FACE_PAST_M) * VS);
        (0..(p1[a] - p0[a] + 1.0) as usize).map(|i| first + i as f64 * VS).collect()
    });
    let meets = |h: &&HullGrid| {
        (0..3).all(|a| {
            let ends = |v: &[f64]| Some((*v.first()?, *v.last()?));
            matches!((ends(&h.axes[a]), ends(&axes[a])), (Some((lo, hi)), Some((first, last))) if lo <= last && hi >= first)
        })
    };
    // Of each hull near, the number of each of the box's coordinates among its own, where it has it.
    type Found = [Vec<Option<usize>>; 3];
    let near: Vec<(&HullGrid, Found)> = grids
        .iter()
        .filter(meets)
        .map(|h| {
            let of = |a: usize| {
                let own: HashMap<u64, usize> = h.axes[a].iter().enumerate().map(|(i, v)| ((v + 0.0).to_bits(), i)).collect();
                axes[a].iter().map(|v| own.get(&(v + 0.0).to_bits()).copied()).collect()
            };
            (h, [of(0), of(1), of(2)])
        })
        .collect();
    let mut fresh = 0;
    for x in 0..axes[0].len() {
        for y in 0..axes[1].len() {
            for z in 0..axes[2].len() {
                let held = near.iter().any(|(h, at)| {
                    let (Some(ix), Some(iy), Some(iz)) = (at[0][x], at[1][y], at[2][z]) else { return false };
                    let bit = (ix * h.n[1] as usize + iy) * h.n[2] as usize + iz;
                    h.bits[bit >> 5] & (1 << (bit & 31)) != 0
                });
                fresh += usize::from(!held);
            }
        }
    }
    fresh
}

/// The Hull part a box sits in: the owner of most of the wall cells met walking out from its middle along each axis.
fn near_of(grid: &Grid, b: &CellBox) -> PartId {
    let g = &grid.g;
    let mid: [usize; 3] = std::array::from_fn(|a| (b.lo[a] + b.hi[a]) / 2);
    let mut votes: JsMap<PartId, usize> = JsMap::new();
    for a in 0..3 {
        let cell = |i: usize| {
            let mut c = mid;
            c[a] = i;
            g.at(c)
        };
        let down = (0..b.lo[a]).rev().map(cell).find(|i| grid.wall[*i]);
        let up = (b.hi[a] + 1..g.n[a]).map(cell).find(|i| grid.wall[*i]);
        for i in [down, up].into_iter().flatten() {
            *votes.get_or_set(grid.owner[i], || 0) += 1;
        }
    }
    let (mut id, mut most) = (PartId(0), 0);
    for (k, v) in votes.iter() {
        if *v > most || (*v == most && *k < id) {
            (id, most) = (*k, *v);
        }
    }
    id
}

// ------------------------------------------------------------------ the suggestions

/// The hidden core boxes and stacked parts for `d` (the design as finalize will write it, after its offset). Each is measured
/// by adding it alone to `d` (hull_volume_parts) and offered only when it gains at least MIN_SUGGESTION_SHARE of the hull
/// volume and adds no error or warning to the check; at most MAX_SUGGESTIONS of each kind. Ids name the kind and the place
/// (suggestion_id). Depends only on the design.
pub fn hull_suggestions(d: &Arc<Design>, o: &SuggestOptions<'_>) -> Result<HullSuggestions, SohError> {
    suggestion_steps(d, o, &mut |_| true)
}

/// A box to measure, by its lattice corners.
struct Pick {
    p0: Vec3,
    p1: Vec3,
    near: PartId,
    /// The grid corners it should add.
    points: f64,
}

fn corners_in(p0: &Vec3, p1: &Vec3) -> f64 {
    (p1[0] - p0[0] + 1.0) * (p1[1] - p0[1] + 1.0) * (p1[2] - p0[2] + 1.0)
}

/// hull_suggestions as steps: it calls `on_step` before each box it measures, where the original yields, and stops with the
/// refusal `given::stopped()` when that says false.
pub fn suggestion_steps(d: &Arc<Design>, o: &SuggestOptions<'_>, on_step: &mut dyn FnMut(&SuggestProgress) -> bool) -> Result<HullSuggestions, SohError> {
    let mut notes = vec![];
    let nothing = || Ok(HullSuggestions { suggestions: vec![], notes: vec![] });
    let parts = hull_volume_parts(d)?;
    let (Some(volume), None) = (parts.volume, parts.old_plan) else { return nothing() };
    let live = live_parts(d);
    let hulls: Vec<&Arc<Part>> = live.iter().filter(|p| p.ty == HULL && p.kind() == PartKind::List && part_faces(p).is_some_and(|m| m.faces() > 0)).collect();
    let Some(grid) = build_grid(d, &live, &hulls)? else { return nothing() };
    let g = &grid.g;
    let least = js_max(1.0, (volume * MIN_SUGGESTION_SHARE).ceil());
    let k3 = g.k * g.k * g.k;

    // Hidden core: inside, no corner held, nothing else near.
    let mut free: Vec<bool> = (0..grid.wall.len()).map(|i| !grid.wall[i] && !grid.outside[i] && !grid.blocked[i] && grid.counted[i] == 0).collect();
    let mut cores: Vec<Pick> = vec![];
    for _ in 0..MAX_SUGGESTIONS {
        let Some(b) = largest_box(&free, g.n).filter(|b| b.cells as f64 * k3 >= least) else { break };
        let (p0, p1) = g.corners(&b, [0; 3]);
        cores.push(Pick { p0, p1, near: near_of(&grid, &b), points: b.cells as f64 * k3 });
        for c in each_cell(std::array::from_fn(|a| b.lo[a]..=b.hi[a])) {
            free[g.at(c)] = false;
        }
    }
    // Stacked: inside one hull's own corners, on another whole metre.
    let mut stacked: Vec<Pick> = vec![];
    for h in &grid.grids {
        let Some(own) = hull_cells(&grid, h) else { continue };
        let Some(b) = largest_box(&own.mask, own.n) else { continue };
        let (lo, hi) = g.corners(&b, own.at);
        if corners_in(&lo, &hi) < least {
            continue;
        }
        // A few whole-metre starts: the low corner moved in by 0 to 2 metres on each axis, kept when its corners' last digits
        // differ most from the hulls' (new_corners), then the larger box, then the smaller trim.
        let mut pick: Option<(Vec3, usize)> = None;
        for t in 0..27 {
            let p0 = [lo[0] + f64::from(t / 9), lo[1] + f64::from(t / 3 % 3), lo[2] + f64::from(t % 3)];
            if (0..3).any(|a| p0[a] > hi[a]) {
                continue;
            }
            let fresh = new_corners(&grid.grids, &p0, &hi);
            if pick.is_none_or(|p| fresh > p.1) {
                pick = Some((p0, fresh));
            }
        }
        if let Some((p0, fresh)) = pick {
            stacked.push(Pick { p0, p1: hi, near: h.part_id, points: fresh as f64 });
        }
    }

    // Measured one at a time on the design, then checked.
    let own = |x: &Arc<Design>| Ok(check_design(x, &CheckOptions::default())?.problems);
    let check: &CheckFn<'_> = o.check.unwrap_or(&own);
    let mut before: Option<Vec<Problem>> = None;
    let mut offer = |kind: HullSuggestionKind, p: &Pick| -> Result<Option<HullSuggestion>, SohError> {
        let part = box_part(d, &p.p0, &p.p1, hulls.iter().find(|h| h.id == p.near).copied())?;
        let after = add_part(d, &part)?.0;
        let measured = hull_volume_parts(&after)?;
        let gain = measured.volume.unwrap_or(0.0) - volume;
        if gain < least {
            return Ok(None);
        }
        if o.before.is_none() && before.is_none() {
            before = Some(check(d)?);
        }
        if !new_trouble(o.before.or(before.as_deref()).unwrap_or(&[]), &check(&after)?).is_empty() {
            return Ok(None);
        }
        // HullVolume's pick, in its order (OpenShoresMain@1c4a45c src/lib/data/designs/auscparts.cpp:5324-5329).
        let (bx, vx, sx) = (measured.box_, measured.voxels, measured.silhouettes);
        let by = if bx < vx && bx < sx {
            HullSuggestionBy::BoxArea
        } else if vx < sx {
            HullSuggestionBy::Grid
        } else {
            HullSuggestionBy::Outlines
        };
        Ok(Some(HullSuggestion { id: suggestion_id(kind, p.near, &p.p0, &p.p1), kind, gain, near: p.near, from: p.p0, to: p.p1, by, part, points: p.points }))
    };
    let mut out: Vec<HullSuggestion> = vec![];
    let mut skipped = 0;
    let by_number = |a: f64, b: f64| a.partial_cmp(&b).unwrap_or(Ordering::Equal);
    stacked.retain(|s| s.points > 0.0 || parts.silhouettes < parts.voxels);
    stacked.sort_by(|a, b| by_number(b.points, a.points).then_with(|| by_number(corners_in(&b.p0, &b.p1), corners_in(&a.p0, &a.p1))).then_with(|| a.near.cmp(&b.near)));
    // At most this many are measured: every core box, and stacked ones until MAX_SUGGESTIONS are offered.
    let of = (cores.len() + stacked.len()) as f64;
    let mut done = 0.0;
    let mut offered = 0;
    let all = cores.iter().map(|p| (HullSuggestionKind::Core, p)).chain(stacked.iter().map(|p| (HullSuggestionKind::Stacked, p)));
    for (kind, p) in all {
        if offered >= MAX_SUGGESTIONS {
            break;
        }
        if !on_step(&SuggestProgress { done, of }) {
            return Err(stopped());
        }
        done += 1.0;
        match offer(kind, p)? {
            Some(s) => {
                out.push(s);
                offered += usize::from(kind == HullSuggestionKind::Stacked);
            }
            None => skipped += 1,
        }
    }
    // Whenever no core box ends up offered (none found, or each left out), and an opening let the outside into enough space to
    // matter, say so.
    if !out.iter().any(|x| x.kind == HullSuggestionKind::Core) && leaks(&grid, least) {
        notes.push("The hull skin has an opening, so the space inside it joins the outside and no hidden core box is suggested.".to_owned());
    }
    if skipped > 0 {
        let (es, they) = if skipped == 1 { ("", "it is") } else { ("es", "they are") };
        notes.push(format!("{skipped} box{es} gained too little or added a check problem, so {they} left out."));
    }
    Ok(HullSuggestions { suggestions: out, notes })
}

/// A mask of cells, its size and the grid's cell it starts at.
struct HullCells {
    mask: Vec<bool>,
    n: [usize; 3],
    at: [usize; 3],
}

/// The cells, within hull `h`'s own box, that are inside, clear and whose every corner `h` holds.
fn hull_cells(grid: &Grid, h: &HullGrid) -> Option<HullCells> {
    let g = &grid.g;
    let axes = lattice_axes(h);
    if axes.iter().any(Vec::is_empty) {
        return None;
    }
    let lo: Vec3 = std::array::from_fn(|a| js_max(0.0, g.cell_of(a, axes[a][0])));
    let hi: Vec3 = std::array::from_fn(|a| js_min(g.n[a] as f64 - 1.0, g.cell_of(a, axes[a][axes[a].len() - 1])));
    if (0..3).any(|a| hi[a] < lo[a]) {
        return None;
    }
    let n: [usize; 3] = std::array::from_fn(|a| (hi[a] - lo[a] + 1.0) as usize);
    let at = lo.map(|v| v as usize);
    let own = |c: [usize; 3]| (c[2] * n[1] + c[1]) * n[0] + c[0];
    let mut held = vec![0u16; n[0] * n[1] * n[2]];
    for ix in held_corners(h) {
        let c: Vec3 = std::array::from_fn(|a| g.cell_of(a, axes[a][ix[a]]) - lo[a]);
        if (0..3).all(|a| c[a] >= 0.0 && c[a] < n[a] as f64) {
            let j = own(c.map(|v| v as usize));
            held[j] = held[j].wrapping_add(1);
        }
    }
    let k3 = g.k * g.k * g.k;
    let mut mask = vec![false; held.len()];
    for c in each_cell(n.map(|n| 0..=n - 1)) {
        let i = g.at(std::array::from_fn(|a| at[a] + c[a]));
        mask[own(c)] = f64::from(held[own(c)]) == k3 && !grid.wall[i] && !grid.outside[i] && !grid.blocked[i];
    }
    mask.contains(&true).then_some(HullCells { mask, n, at })
}

/// Whether the outside reached space the skin otherwise encloses: at least `least` corners' worth of cells the flood reached
/// that no hull holds and nothing blocks, with a wall on both sides along each of the three axes. That is what a closed skin
/// with an opening leaves: a hollow the flood got into.
fn leaks(grid: &Grid, least: f64) -> bool {
    let g = &grid.g;
    // How many of the axes have a wall on both sides of the cell.
    let mut between = vec![0u8; grid.wall.len()];
    for a in 0..3 {
        let across = std::array::from_fn(|k| 0..=if k == a { 0 } else { g.n[k] - 1 });
        for c in each_cell(across) {
            let cell = |i: usize| {
                let mut c = c;
                c[a] = i;
                g.at(c)
            };
            let wall = |i: &usize| grid.wall[cell(*i)];
            if let (Some(first), Some(last)) = ((0..g.n[a]).find(wall), (0..g.n[a]).rev().find(wall)) {
                (first + 1..last).for_each(|i| between[cell(i)] += 1);
            }
        }
    }
    let cells = (0..between.len()).filter(|i| grid.outside[*i] && !grid.blocked[*i] && grid.counted[*i] == 0 && between[*i] == 3).count();
    cells as f64 * (g.k * g.k * g.k) >= least
}
