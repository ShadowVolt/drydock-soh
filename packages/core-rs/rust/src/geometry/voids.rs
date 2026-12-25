// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Whether a point is inside a void, as the game tests it (geometry/voids.ts): AuScFaceList::TestInside, the gate of a
//! void tied to a door or landing gear, and the voids of a design. Also a shell's open edges and its faces that aren't
//! planar.

// The comparisons are the original's, NaN and all.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use super::rasterise::{each_tri, fuzzy_eq, fuzzy_zero, lift_stop_meshes, mesh_tris, side, state_mesh, tri_collapsed, tri_normal, Tri, FUZZ};
use super::state::{compare_associated_door_state, compare_associated_gear_state, PartStates};
use crate::companion::Text;
use crate::format::clamp::FaceOf;
use crate::format::design::Design;
use crate::format::errors::{guarded, SohError};
use crate::format::part_types::{DOOR, ENVIRONMENT_VOID, HULL_VOID, LANDING_GEAR, LIFT, ROOM_VOID};
use crate::format::parts::{Part, PartBody, PartId, StateId, BIT_OMIT};
use crate::js::jsnum::{js_max, js_min, js_round};
use crate::js::map::JsSet;
use crate::mesh::Mesh;
use crate::model::bodies::lift_stop_names;
use crate::model::index::{Box3, BoxTree, QuickMap};
use crate::model::settings::{setting_of, SettingValue};
use crate::model::state_parts::LIFT_ROOM_VOID;
use crate::planned::Makers;
use crate::rev::Rev;
use crate::vec3::{box_of, dot, each, length, scale, sub, unit_div_or_x as unit, Bounds, Segment, Vec3};
use std::cmp::Ordering;
use std::collections::HashSet;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// How far off an edge's line another edge's ends may be and still lie on it, for T-junction pairing (open_edges). @internal Exported for the deformers' shell check.
pub const COLLINEAR_TOL_FT: f64 = 1e-3;

named! {
    /// What a void is: a room void (72) or a lift's room void, a hull void (71), or an environment void (40).
    pub enum VoidKind {
        Room = "room",
        Hull = "hull",
        Environment = "environment",
    }
}

/// The voids that cut the hull: AuScEnvironmentVoid derives from AuScHullVoid.
pub const HULL_VOID_KINDS: &[VoidKind] = &[VoidKind::Hull, VoidKind::Environment];

/// A void as a move can read it (see movement's moveMemo): the part, the part it is tied to (or null), its places' boxes.
#[derive(Clone)]
pub struct VoidDep {
    pub part: Arc<Part>,
    pub tied: Option<Arc<Part>>,
    pub boxes: Vec<Bounds>,
}

#[derive(Clone, Default)]
pub struct WeldedOpenEdgesOpts {
    pub same_first: Option<bool>,
}

/// An edge of a welded shell: its ends as the first triangle using it has them, and how many triangles use it.
#[derive(Clone)]
pub struct EdgeUse {
    pub a: Vec3,
    pub b: Vec3,
    pub n: f64,
}

// ------------------------------------------------------------------ TestInside

/// A face list as TestInside reads it, kept with the mesh's shape: its box, and for each triangle its corners in x and y,
/// its unit normal and that normal's product with the first corner.
pub struct FaceListData {
    pub min: Vec3,
    pub max: Vec3,
    tris: Box<[[f64; 10]]>,
    /// Each triangle's face.
    face_of: Box<[u32]>,
    grid: Option<TriGrid>,
}

/// The triangles by where they are in x and y, so a vertical line asks only those near it: `at` has where each cell
/// starts in `of`, and one more. Ascending in each cell.
struct TriGrid {
    n: usize,
    cw: f64,
    ch: f64,
    at: Box<[u32]>,
    of: Box<[u32]>,
}

/// Below this many triangles a list is simply gone through.
const GRID_MIN_TRIS: usize = 24;

pub(crate) fn face_list_data(m: &Mesh) -> &FaceListData {
    m.shape.memo.get_or_init(Box::default).face_list.get_or_init(|| FaceListData::new(m))
}

impl FaceListData {
    fn new(m: &Mesh) -> FaceListData {
        let tris: Box<[[f64; 10]]> = mesh_tris(m)
            .map(|t| {
                let n = unit(&tri_normal(&t));
                [t[0][0], t[0][1], t[1][0], t[1][1], t[2][0], t[2][1], n[0], n[1], n[2], dot(&t[0], &n)]
            })
            .collect();
        let face_of = (0..m.faces()).flat_map(|f| m.tris(f).map(move |_| f)).collect();
        let Bounds { min, max } = box_of(m.shape.pos.view().iter()).unwrap_or(Bounds { min: [0.0; 3], max: [0.0; 3] });
        let grid = TriGrid::new(&tris, &min, &max);
        FaceListData { min, max, tris, face_of, grid }
    }

    pub fn bounds(&self) -> Bounds {
        Bounds { min: self.min, max: self.max }
    }

    /// Whether the point is outside the box.
    #[inline(always)]
    fn misses(&self, p: &Vec3) -> bool {
        (0..3).any(|k| p[k] < self.min[k] || p[k] > self.max[k])
    }

    /// The triangles that can hold (x, y), in order.
    fn near(&self, x: f64, y: f64) -> impl Iterator<Item = usize> + '_ {
        let cell = self.grid.as_ref().map(|g| {
            let c = g.cell(y - self.min[1], g.ch) * g.n + g.cell(x - self.min[0], g.cw);
            &g.of[g.at[c] as usize..g.at[c + 1] as usize]
        });
        let all = if cell.is_some() { 0..0 } else { 0..self.tris.len() };
        cell.unwrap_or(&[]).iter().map(|t| *t as usize).chain(all)
    }

    /// AuScFaceList::TestInside (OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:3995-4019): 1 outside, 0 on the surface, -1 inside. Each face counts once, by its first triangle the line up through the
    /// point meets, and crossings at one place count once.
    fn test_inside(&self, p: &Vec3, use_grid: bool) -> i32 {
        if self.misses(p) {
            return 1;
        }
        let mut hits: Vec<Vec3> = vec![];
        let mut done = None;
        let mut on = |t: usize| {
            if done == Some(self.face_of[t]) {
                return false;
            }
            match try_tri(&self.tris[t], p, &mut hits) {
                Crossed::On => return true,
                Crossed::Yes => done = Some(self.face_of[t]),
                Crossed::No => {}
            }
            false
        };
        // Not `any(&mut on)`: a closure passed by reference is called through a function that isn't inlined across codegen units.
        #[allow(clippy::redundant_closure)]
        let found = if use_grid { self.near(p[0], p[1]).any(|t| on(t)) } else { (0..self.tris.len()).any(|t| on(t)) };
        match (found, hits.len() % 2) {
            (true, _) => 0,
            (_, 1) => -1,
            _ => 1,
        }
    }
}

impl TriGrid {
    fn new(tris: &[[f64; 10]], min: &Vec3, max: &Vec3) -> Option<TriGrid> {
        let (w, h) = (max[0] - min[0], max[1] - min[1]);
        if tris.len() < GRID_MIN_TRIS || !(w > 0.0) || !(h > 0.0) {
            return None;
        }
        let n = js_round(2.0 * (tris.len() as f64).sqrt()).clamp(1.0, 128.0);
        let mut g = TriGrid { n: n as usize, cw: w / n, ch: h / n, at: Box::default(), of: Box::default() };
        // The cells a triangle's box covers, and one more on every side.
        let span = |t: &[f64; 10], k: usize| {
            let (lo, hi) = (js_min(js_min(t[k], t[k + 2]), t[k + 4]), js_max(js_max(t[k], t[k + 2]), t[k + 4]));
            if lo.is_nan() || hi.is_nan() {
                return 0..0;
            }
            let size = if k == 0 { g.cw } else { g.ch };
            g.cell(lo - min[k], size).saturating_sub(1)..(g.cell(hi - min[k], size) + 2).min(g.n)
        };
        let mut at = vec![0u32; g.n * g.n + 1];
        for t in tris {
            for y in span(t, 1) {
                span(t, 0).for_each(|x| at[y * g.n + x + 1] += 1);
            }
        }
        (1..at.len()).for_each(|c| at[c] += at[c - 1]);
        let mut next = at.clone();
        let mut of = vec![0; at[g.n * g.n] as usize];
        for (i, t) in tris.iter().enumerate() {
            for y in span(t, 1) {
                for x in span(t, 0) {
                    of[next[y * g.n + x] as usize] = i as u32;
                    next[y * g.n + x] += 1;
                }
            }
        }
        (g.at, g.of) = (at.into(), of.into());
        Some(g)
    }

    fn cell(&self, from: f64, size: f64) -> usize {
        // A negative one or a NaN is cell 0.
        ((from / size).floor() as usize).min(self.n - 1)
    }
}

enum Crossed {
    No,
    Yes,
    /// The point lies on the triangle.
    On,
}

/// Whether the vertical line through (x, y) goes through the triangle, its border included.
#[inline(always)]
fn holds_xy(t: &[f64; 10], x: f64, y: f64) -> bool {
    let s = [side(x, y, t[0], t[1], t[2], t[3]), side(x, y, t[2], t[3], t[4], t[5]), side(x, y, t[4], t[5], t[0], t[1])];
    (s[0] <= 0 && s[1] <= 0 && s[2] <= 0) || (s[0] >= 0 && s[1] >= 0 && s[2] >= 0)
}

/// The ray up from the point against a triangle. A crossing below the point is counted, once a place (the game's own way
/// round).
fn try_tri(t: &[f64; 10], p: &Vec3, hits: &mut Vec<Vec3>) -> Crossed {
    let [px, py, pz] = *p;
    if !holds_xy(t, px, py) {
        return Crossed::No;
    }
    let [nx, ny, nz, d] = [t[6], t[7], t[8], t[9]];
    let r_dot = 0.0 * nx + 0.0 * ny + 1.0 * nz;
    if r_dot == 0.0 {
        return Crossed::No;
    }
    let s = (d - (px * nx + py * ny + pz * nz)) / r_dot;
    let at = [px + 0.0 * s, py + 0.0 * s, pz + 1.0 * s];
    if fuzzy_zero(at[2] - pz) {
        return Crossed::On;
    }
    if !(at[2] > pz) && !hits.iter().any(|h| fuzzy_eq(h, &at)) {
        hits.push(at);
    }
    Crossed::Yes
}

/// Whether `p` is inside or on the closed surface `faces`, as the game tests a void (AuScVoid::IsInsideVoid's `TestInside(loc) != 1`, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:23286-23291; TestInside,
/// OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:3995-4019).
pub fn is_inside_faces(faces: &Arc<Mesh>, p: &Vec3) -> bool {
    face_list_data(faces).test_inside(p, false) != 1
}

/// is_inside_faces by the grid over the faces: for many tests of one mesh.
pub fn is_inside_stored_faces(faces: &Arc<Mesh>, p: &Vec3) -> bool {
    face_list_data(faces).test_inside(p, true) != 1
}

/// The heights, ascending, at which the vertical line through (x, y) crosses a stored face list, counted as TestInside counts the crossings below a point (OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:3995-4019): each face gives
/// its first triangle's crossing, and crossings within FUZZ of each other count once.
pub fn vertical_crossings(faces: &Arc<Mesh>, x: f64, y: f64) -> Vec<f64> {
    let data = face_list_data(faces);
    if x < data.min[0] || x > data.max[0] || y < data.min[1] || y > data.max[1] {
        return vec![];
    }
    let mut zs: Vec<f64> = vec![];
    let mut done = None;
    for i in data.near(x, y) {
        let (t, face) = (&data.tris[i], data.face_of[i]);
        if done == Some(face) || !holds_xy(t, x, y) || t[8] == 0.0 {
            continue;
        }
        done = Some(face);
        let z = 0.0 + (t[9] - (x * t[6] + y * t[7] + 0.0 * t[8])) / t[8];
        if !zs.iter().any(|h| fuzzy_zero(h - z)) {
            zs.push(z);
        }
    }
    zs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    zs
}

// ------------------------------------------------------------------ a design's voids

/// What a void part is tested by, kept with the part: a face list a place, one a stop for a lift's room void.
pub struct VoidData {
    kind: VoidKind,
    assoc_part: PartId,
    assoc_state: StateId,
    places: Vec<Arc<Mesh>>,
    /// A lift, and its stops' names, a place each.
    stops: Option<(PartId, Vec<Text>)>,
}

/// Which part a void or a barrier is tied to (0 for none), and in which of its states it counts.
pub(crate) fn tie_of(p: &Part) -> (PartId, StateId) {
    let num = |name| if let Some(SettingValue::Num(x)) = setting_of(p, name) { *x } else { 0.0 };
    (PartId(num("assoc_part") as u16), StateId(num("assoc_state") as u8))
}

pub(crate) fn void_data(p: &Arc<Part>) -> Option<&Arc<VoidData>> {
    let kind = match p.ty {
        ENVIRONMENT_VOID => VoidKind::Environment,
        HULL_VOID => VoidKind::Hull,
        ROOM_VOID | LIFT => VoidKind::Room,
        _ => return None,
    };
    let make = || match &p.body {
        PartBody::List { mesh, .. } if p.ty != LIFT => {
            let (assoc_part, assoc_state) = tie_of(p);
            Some(VoidData { kind, assoc_part, assoc_state, places: vec![mesh.clone()], stops: None })
        }
        PartBody::State(_) if p.ty == LIFT && state_mesh(p, LIFT_ROOM_VOID).is_some() => {
            let names = lift_stop_names(p).map(|n| Text::from_units(n)).collect();
            Some(VoidData { kind, assoc_part: PartId(0), assoc_state: StateId(0), places: lift_stop_meshes(p, Some(LIFT_ROOM_VOID)).ok()?, stops: Some((p.id, names)) })
        }
        _ => None,
    };
    p.memo.get_or_init(Box::default).void.get_or_init(|| make().map(Arc::new)).as_ref()
}

/// The voids of a part list, in part order, kept while no void or lift changes: numbered among themselves, and named by
/// id.
pub struct VoidList {
    all: Vec<(PartId, Rev, Arc<VoidData>)>,
    /// The voids in each 8 ft cell, ascending, and those over too many cells or too far out, which are always asked.
    cells: QuickMap<u64, Vec<u32>>,
    always: Vec<u32>,
    /// Every place's box.
    tree: BoxTree,
}

const VOID_CELL_FT: f64 = 8.0;
/// A void over more cells than this is always asked.
const VOID_CELL_MAX: f64 = 4096.0;
const CELL_SPAN: f64 = 4096.0;

/// A cell on one axis; None past the grid.
fn cell_on(v: f64) -> Option<u64> {
    let k = (v / VOID_CELL_FT).floor() + CELL_SPAN / 2.0;
    (0.0..CELL_SPAN).contains(&k).then_some(k as u64)
}

fn cell_key(x: u64, y: u64, z: u64) -> u64 {
    (x * CELL_SPAN as u64 + y) * CELL_SPAN as u64 + z
}

pub(crate) fn voids_of(d: &Design) -> &Arc<VoidList> {
    let index = d.parts.index();
    index.voids(|| {
        let mut places: Vec<u32> = [ENVIRONMENT_VOID, HULL_VOID, ROOM_VOID, LIFT].iter().flat_map(|t| index.of_type(*t)).copied().collect();
        places.sort_unstable();
        VoidList::new(places.into_iter().filter_map(|i| d.parts.get(i as usize)).filter_map(|p| Some((p.id, p.rev, void_data(p)?.clone()))).collect())
    })
}

impl VoidList {
    fn new(all: Vec<(PartId, Rev, Arc<VoidData>)>) -> VoidList {
        let (mut cells, mut always): (QuickMap<u64, Vec<u32>>, Vec<u32>) = Default::default();
        let mut boxes = vec![];
        for (i, (_, _, v)) in all.iter().enumerate() {
            let i = i as u32;
            let data = || v.places.iter().map(|m| face_list_data(m).bounds());
            boxes.extend(data().map(|b| (Box3::around(&b), i)));
            let spans: Option<Vec<[[u64; 2]; 3]>> = data()
                .map(|b| {
                    let on = |k: usize| Some([cell_on(b.min[k])?, cell_on(b.max[k])?]);
                    Some([on(0)?, on(1)?, on(2)?])
                })
                .collect();
            let many = |s: &Vec<[[u64; 2]; 3]>| s.iter().map(|b| b.iter().map(|[lo, hi]| *hi as f64 - *lo as f64 + 1.0).product::<f64>()).sum::<f64>() > VOID_CELL_MAX;
            let Some(spans) = spans.filter(|s| !many(s)) else {
                always.push(i);
                continue;
            };
            for [x, y, z] in spans {
                for x in x[0]..=x[1] {
                    for y in y[0]..=y[1] {
                        for z in z[0]..=z[1] {
                            let at = cells.entry(cell_key(x, y, z)).or_default();
                            if at.last() != Some(&i) {
                                at.push(i);
                            }
                        }
                    }
                }
            }
        }
        VoidList { all, cells, always, tree: BoxTree::new(boxes) }
    }

    /// The first void that can hold the point and that `test` says does, in part order.
    fn first(&self, p: &Vec3, mut test: impl FnMut(&(PartId, Rev, Arc<VoidData>)) -> Result<bool, SohError>) -> Result<Option<PartId>, SohError> {
        let mut ask = |i: usize| test(&self.all[i]).map(|yes| yes.then_some(self.all[i].0));
        let (Some(x), Some(y), Some(z)) = (cell_on(p[0]), cell_on(p[1]), cell_on(p[2])) else {
            for i in 0..self.all.len() {
                if let Some(id) = ask(i)? {
                    return Ok(Some(id));
                }
            }
            return Ok(None);
        };
        let (mut a, mut b) = (&self.always[..], self.cells.get(&cell_key(x, y, z)).map_or(&[][..], |c| &c[..]));
        loop {
            let from = match (a.first(), b.first()) {
                (None, None) => return Ok(None),
                (Some(i), j) if j.is_none_or(|j| i < j) => &mut a,
                _ => &mut b,
            };
            if let Some(id) = ask(from[0] as usize)? {
                return Ok(Some(id));
            }
            *from = &from[1..];
        }
    }

    /// The voids with a place whose box meets this one, in part order.
    pub(crate) fn meeting(&self, q: &Box3) -> impl Iterator<Item = &(PartId, Rev, Arc<VoidData>)> {
        let mut near = vec![];
        self.tree.meeting(q, &mut near);
        near.into_iter().map(|i| &self.all[i as usize])
    }
}

/// The gate of AuScVoid::IsInsideVoid (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:23316-23336) for a part tied to another (a barrier's is
/// another: obstruction.rs barrier_gate_open): open unless that part is a door or landing gear in another state than the one it is tied in.
pub fn assoc_gate_open(d: &Arc<Design>, assoc_part: PartId, assoc_state: StateId, s: &dyn PartStates) -> Result<bool, SohError> {
    if assoc_part.0 == 0 {
        return Ok(true);
    }
    let Some(a) = d.parts.held(assoc_part).filter(|a| a.header.bits & BIT_OMIT == 0) else { return Ok(true) };
    let holds = || match a.ty {
        DOOR => Ok(compare_associated_door_state(assoc_state, s.door(a)?)),
        LANDING_GEAR => Ok(compare_associated_gear_state(assoc_state, s.gear(a)?)),
        _ => Ok(true),
    };
    guarded(holds, true)
}

impl VoidData {
    pub(crate) fn gate_open(&self, d: &Arc<Design>, s: &dyn PartStates) -> Result<bool, SohError> {
        assoc_gate_open(d, self.assoc_part, self.assoc_state, s)
    }

    pub(crate) fn kind(&self) -> VoidKind {
        self.kind
    }

    /// Every place, whatever the state.
    pub(crate) fn all_places(&self) -> &[Arc<Mesh>] {
        &self.places
    }

    /// Where it is in state `s`: a lift set to a stop is at that one alone, and any other at all of them.
    pub(crate) fn places(&self, s: &dyn PartStates) -> &[Arc<Mesh>] {
        self.stop_set(s).map_or(&self.places, |i| &self.places[i..=i])
    }

    /// Which of a lift's places it is at, when it is set to one of its stops.
    pub(crate) fn stop_set(&self, s: &dyn PartStates) -> Option<usize> {
        let (id, names) = self.stops.as_ref()?;
        let at = s.lift_stop(*id)?;
        names.iter().position(|n| n == at).filter(|i| *i < self.places.len())
    }

    /// The planes of each place that is a convex closed shell, and its box.
    pub(crate) fn convex_places(&self, s: &dyn PartStates) -> impl Iterator<Item = (&FaceListData, &[[f64; 4]])> {
        let mut places = self.places(s).iter();
        // Not `filter_map`: it calls its closure through a function that isn't inlined across codegen units.
        std::iter::from_fn(move || loop {
            let m = places.next()?;
            if let Some(planes) = convex_planes(m) {
                return Some((face_list_data(m), planes));
            }
        })
    }

    pub(crate) fn holds(&self, d: &Arc<Design>, p: &Vec3, s: &dyn PartStates) -> Result<bool, SohError> {
        let near = |b: &FaceListData| (0..3).all(|k| p[k] >= b.min[k] && p[k] <= b.max[k]);
        let places = self.places(s);
        if !places.iter().any(|m| near(face_list_data(m))) || !self.gate_open(d, s)? {
            return Ok(false);
        }
        // A point well inside every face of a convex shell is inside, with no ray.
        let deep = |m: &Arc<Mesh>| near(face_list_data(m)) && convex_planes(m).is_some_and(|planes| deep_inside(planes, p, CONVEX_INSET_FT));
        Ok(places.iter().any(deep) || places.iter().any(|m| face_list_data(m).test_inside(p, true) != 1))
    }
}

/// Whether `p` is inside (or on the surface of) void part `void_part` of design `d` in state `s`.
/// - Environment, hull and room voids: their faces, when the state they are tied to holds.
/// - A lift with a room void: that void at any of its stops.
/// - Anything else: false.
pub fn is_inside_void(d: &Arc<Design>, void_part: &Arc<Part>, p: &Vec3, s: &dyn PartStates) -> Result<bool, SohError> {
    void_data(void_part).map_or(Ok(false), |v| v.holds(d, p, s))
}

/// The first part of `d`, in part order, that is a void of one of `kinds` (default: all) containing `p` in state `s` (see is_inside_void). `except` is passed over.
pub fn void_containing(d: &Arc<Design>, p: &Vec3, s: &dyn PartStates, kinds: Option<&[VoidKind]>, except: Option<&Arc<Part>>) -> Result<Option<Arc<Part>>, SohError> {
    void_containing_but(d, p, s, kinds, except.map(|e| e.rev))
}

/// void_containing, with the part passed over by its number.
pub(crate) fn void_containing_but(d: &Arc<Design>, p: &Vec3, s: &dyn PartStates, kinds: Option<&[VoidKind]>, except: Option<Rev>) -> Result<Option<Arc<Part>>, SohError> {
    let id = voids_of(d).first(p, |(_, rev, v)| {
        if except == Some(*rev) || kinds.is_some_and(|k| !k.contains(&v.kind)) {
            return Ok(false);
        }
        v.holds(d, p, s)
    })?;
    Ok(id.and_then(|id| d.parts.held(id)).cloned())
}

/// How far inside every plane of a convex shell a point is inside for sure.
pub(crate) const CONVEX_INSET_FT: f64 = 1e-3;

/// A convex closed shell's planes, their normals outward (n, and n · p on the plane), or None for any other mesh. Kept
/// with its shape.
pub(crate) fn convex_planes(m: &Mesh) -> Option<&[[f64; 4]]> {
    m.shape.memo.get_or_init(Box::default).convex.get_or_init(|| find_convex_planes(m)).as_deref()
}

fn find_convex_planes(m: &Mesh) -> Option<Box<[[f64; 4]]>> {
    let tris: Vec<Tri> = mesh_tris(m).filter(|t| !tri_collapsed(t)).collect();
    if tris.len() < 4 {
        return None;
    }
    let size = tris.iter().flatten().flatten().fold(0.0, |s, x| js_max(s, x.abs()));
    let eps = 1e-9 * js_max(1.0, size);
    let mut planes = Vec::with_capacity(tris.len());
    for t in &tris {
        let n = unit(&tri_normal(t));
        if !n.iter().all(|x| x.is_finite()) || n == [0.0; 3] {
            return None;
        }
        let d = dot(&t[0], &n);
        let (mut pos, mut neg) = (false, false);
        for v in tris.iter().flatten() {
            let e = dot(v, &n) - d;
            pos |= e > eps;
            neg |= e < -eps;
            if pos && neg {
                return None;
            }
        }
        planes.push(if pos { [-n[0], -n[1], -n[2], -d] } else { [n[0], n[1], n[2], d] });
    }
    // Asked last: most shells that aren't convex fail sooner.
    edge_uses(m, false, false).0.iter().all(|e| e.n != 1.0).then(|| planes.into())
}

/// Whether the point is at least `inset` inside every plane.
#[inline(always)]
pub(crate) fn deep_inside(planes: &[[f64; 4]], p: &Vec3, inset: f64) -> bool {
    !planes.iter().any(|q| q[0] * p[0] + q[1] * p[1] + q[2] * p[2] - q[3] > -inset)
}

/// Whether some void of `d` that counts in state `s` is a convex closed shell holding both `a` and `b` at least CONVEX_INSET_FT inside every face.
/// `only` has the ids of the voids that are asked; all when left out.
pub fn convex_void_holds(d: &Arc<Design>, a: &Vec3, b: &Vec3, s: &dyn PartStates, only: Option<&JsSet<u32>>) -> Result<bool, SohError> {
    for (id, _, v) in voids_of(d).meeting(&Box3::around(&Bounds { min: *a, max: *a })) {
        if only.is_some_and(|o| !o.has(&u32::from(id.0))) {
            continue;
        }
        for m in v.places(s) {
            let l = face_list_data(m);
            if l.misses(a) || l.misses(b) {
                continue;
            }
            let Some(planes) = convex_planes(m) else { continue };
            if deep_inside(planes, a, CONVEX_INSET_FT) && deep_inside(planes, b, CONVEX_INSET_FT) && v.gate_open(d, s)? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Whether `p` is inside some void of `d` in at least one of its states or stops, as AuScParts::IsPathEverUnobstructed asks (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:4807-4814): a void ignoring the part it is tied
/// to.
pub fn is_inside_any_void_ever(d: &Arc<Design>, p: &Vec3) -> Result<bool, SohError> {
    let near = Box3::around(&Bounds { min: *p, max: *p });
    let found = voids_of(d).meeting(&near).any(|(_, _, v)| v.places.iter().any(|m| face_list_data(m).test_inside(p, true) != 1));
    Ok(found)
}

/// The part a void is tied to, by its number; Rev(0) for none.
fn tied_rev(d: &Design, v: &VoidData) -> Rev {
    tied(d, v).map_or(Rev(0), |p| p.rev)
}

fn tied<'d>(d: &'d Design, v: &VoidData) -> Option<&'d Arc<Part>> {
    (v.assoc_part.0 != 0).then(|| d.parts.held(v.assoc_part)).flatten()
}

/// What a void test of `d` can read for a point within the box lo..hi (for path_deps): each void, in part order, with a place whose box meets it, followed by the part it is tied to (or Rev(0)), pushed onto `out`.
pub fn voids_meeting(d: &Arc<Design>, lo: &Vec3, hi: &Vec3, out: &mut Vec<Rev>) -> Result<(), SohError> {
    for (_, rev, v) in voids_of(d).meeting(&Box3::around(&Bounds { min: *lo, max: *hi })) {
        let meets = |m: &Arc<Mesh>| {
            let l = face_list_data(m);
            !(0..3).any(|k| hi[k] < l.min[k] || lo[k] > l.max[k])
        };
        if v.places.iter().any(meets) {
            out.extend([*rev, tied_rev(d, v)]);
        }
    }
    Ok(())
}

/// Every void of `d` a void test can read, in part order, each with its tied part and the boxes of its places.
pub fn void_deps(d: &Arc<Design>) -> Result<Vec<VoidDep>, SohError> {
    let dep = |(id, _, v): &(PartId, Rev, Arc<VoidData>)| {
        Some(VoidDep { part: d.parts.held(*id)?.clone(), tied: tied(d, v).cloned(), boxes: v.places.iter().map(|m| face_list_data(m).bounds()).collect() })
    };
    Ok(voids_of(d).all.iter().filter_map(dep).collect())
}

// ------------------------------------------------------------------ planar faces and open edges

/// AuScFace::IsPlane, by a face's kind.
fn is_plane(f: FaceOf<'_>) -> bool {
    let mut ts = each_tri(f);
    let kind = f.0.kind(f.1);
    if kind == 1 {
        return true;
    }
    let Some(first) = ts.next() else { return false };
    let n = tri_normal(&first);
    if let (2, 1, Some(second)) = (kind, ts.len(), ts.clone().next()) {
        return tri_collapsed(&first) || tri_collapsed(&second) || fuzzy_zero(dot(&sub(&second[1], &first[0]), &n));
    }
    each_tri(f).filter(|t| !tri_collapsed(t)).all(|t| fuzzy_eq(&tri_normal(&t), &n) && fuzzy_zero(dot(&sub(&t[0], &first[0]), &n)))
}

/// Indices of the faces that aren't planar (AuScFaceList::CheckFacesPlanar, OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:7206, face by face).
pub fn non_planar_faces(faces: &Arc<Mesh>) -> Vec<u32> {
    (0..faces.faces()).filter(|f| !is_plane((faces, *f))).collect()
}

/// The holes in the shell `faces`: its open edges once T-junctions are paired. An open edge is paired when other open
/// edges on its line (within COLLINEAR_TOL_FT) cover it end to end.
pub fn open_edges(faces: &Arc<Mesh>) -> Vec<Segment> {
    let open = welded_open_edges(faces, &WeldedOpenEdgesOpts::default());
    let covered = |(i, e): (usize, &Segment)| {
        let d = sub(&e.b, &e.a);
        let len = length(&d);
        if !(len > COLLINEAR_TOL_FT) {
            return true;
        }
        let u = scale(&d, 1.0 / len);
        let off_line = |p: &Vec3| {
            let w = sub(p, &e.a);
            length(&sub(&w, &scale(&u, dot(&w, &u))))
        };
        let mut spans: Vec<[f64; 2]> = vec![];
        for (j, f) in open.iter().enumerate() {
            if j == i || off_line(&f.a) > COLLINEAR_TOL_FT || off_line(&f.b) > COLLINEAR_TOL_FT {
                continue;
            }
            let (s, t) = (dot(&sub(&f.a, &e.a), &u), dot(&sub(&f.b, &e.a), &u));
            let (lo, hi) = (js_max(0.0, js_min(s, t)), js_min(len, js_max(s, t)));
            if hi > lo {
                spans.push([lo, hi]);
            }
        }
        spans.sort_by(|x, y| x[0].partial_cmp(&y[0]).unwrap_or(Ordering::Equal));
        let mut reach = 0.0;
        for [lo, hi] in spans {
            if lo > reach + COLLINEAR_TOL_FT {
                return false;
            }
            reach = js_max(reach, hi);
        }
        reach >= len - COLLINEAR_TOL_FT
    };
    open.iter().enumerate().filter(|x| !covered(*x)).map(|x| *x.1).collect()
}

/// The edges used by exactly one triangle of `faces` (their stored triangles; a quad's diagonal is shared by its two), with vertices within FUZZ on each axis taken as the same vertex.
pub fn welded_open_edges(faces: &Arc<Mesh>, opts: &WeldedOpenEdgesOpts) -> Vec<Segment> {
    edge_uses(faces, false, opts.same_first == Some(true)).0.iter().filter(|e| e.n == 1.0).map(|e| Segment { a: e.a, b: e.b }).collect()
}

/// Points within FUZZ on each axis taken as one. The original looks through the 27 cells of FUZZ a side round a point, in
/// their order, and takes the first point it finds in them. Here the points are kept in blocks of 64 such cells a side,
/// so one or a few of those are looked at, and of the points close enough the one whose cell comes first is taken: the
/// same one.
#[derive(Clone, Default)]
pub struct FuzzyWeld {
    points: Vec<(Vec3, [i64; 3])>,
    /// Each block's last point, and for each point the one before it in its block. Two blocks may share a key: the points
    /// themselves are compared.
    last: QuickMap<u64, u32>,
    before: Vec<u32>,
}

const NO_POINT: u32 = u32::MAX;

impl FuzzyWeld {
    fn block(b: [i64; 3]) -> u64 {
        (b[0].wrapping_mul(0x9e37_79b1) ^ b[1].wrapping_mul(0x85eb_ca77_c2b3) ^ b[2].wrapping_mul(0x27d4_eb2f_1656_67c5)) as u64
    }

    /// The point's number: that of the one it is taken as, or a new one.
    pub fn id(&mut self, v: &Vec3) -> u32 {
        self.id_by(v, |c, i| (c, i))
    }

    /// The same with the lowest number of those close enough (geometry/normals.rs `Welder`). A point met before, exactly,
    /// has that one's number: no earlier point was close to it when it was added.
    pub fn id_lowest(&mut self, v: &Vec3) -> u32 {
        self.id_by(v, |_, i| ([0; 3], i))
    }

    pub fn count(&self) -> usize {
        self.points.len()
    }

    /// The first point given a number.
    pub fn at(&self, id: u32) -> Vec3 {
        self.points[id as usize].0
    }

    /// The lowest number of those close enough, with nothing added.
    pub fn find_lowest(&self, v: &Vec3) -> Option<u32> {
        self.find_by(v, |_, i| ([0; 3], i)).1
    }

    fn find_by(&self, v: &Vec3, rank: impl Fn([i64; 3], u32) -> ([i64; 3], u32)) -> ([i64; 3], Option<u32>) {
        let cell = each(*v, |x| (x / FUZZ).floor() as i64);
        let (lo, hi) = (each(cell, |c| c.saturating_sub(1) >> 6), each(cell, |c| c.saturating_add(1) >> 6));
        let mut found: Option<([i64; 3], u32)> = None;
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    let mut i = self.last.get(&Self::block([x, y, z])).copied().unwrap_or(NO_POINT);
                    while i != NO_POINT {
                        let (p, c) = &self.points[i as usize];
                        if fuzzy_eq(p, v) && (0..3).all(|k| c[k].abs_diff(cell[k]) <= 1) && found.is_none_or(|f| rank(*c, i) < f) {
                            found = Some(rank(*c, i));
                        }
                        i = self.before[i as usize];
                    }
                }
            }
        }
        (cell, found.map(|f| f.1))
    }

    fn id_by(&mut self, v: &Vec3, rank: impl Fn([i64; 3], u32) -> ([i64; 3], u32)) -> u32 {
        let (cell, found) = self.find_by(v, rank);
        if let Some(i) = found {
            return i;
        }
        let id = self.points.len() as u32;
        self.points.push((*v, cell));
        self.before.push(self.last.insert(Self::block(each(cell, |c| c >> 6)), id).unwrap_or(NO_POINT));
        id
    }
}

/// How many triangles use each edge, in the order the edges are first met, and the triangles met before with the same
/// three corners when `repeats` asks for them. Collapsed triangles are left out. With `same_first` a vertex with the very
/// numbers of an earlier one is that one, whatever came between.
pub fn edge_uses(m: &Mesh, repeats: bool, same_first: bool) -> (Vec<EdgeUse>, Vec<Tri>) {
    let mut weld = FuzzyWeld::default();
    let mut same: QuickMap<(u64, u64, u64), u32> = QuickMap::default();
    let mut id_of = |v: &Vec3| {
        if !same_first {
            return weld.id(v);
        }
        // By `===`: -0 is 0, and a NaN is never the same.
        let [x, y, z] = each(*v, |x| (x + 0.0).to_bits());
        let key = (x, y, z);
        match same.get(&key) {
            Some(id) if !v.iter().any(|x| x.is_nan()) => *id,
            _ => {
                let id = weld.id(v);
                same.insert(key, id);
                id
            }
        }
    };
    let mut edges: Vec<EdgeUse> = vec![];
    let mut at: QuickMap<u64, u32> = QuickMap::default();
    let mut seen: HashSet<[u32; 3]> = HashSet::new();
    let mut again = vec![];
    for t in mesh_tris(m).filter(|t| !tri_collapsed(t)) {
        let ids = [id_of(&t[0]), id_of(&t[1]), id_of(&t[2])];
        if repeats {
            let mut sorted = ids;
            sorted.sort_unstable();
            if sorted[0] != sorted[1] && sorted[1] != sorted[2] && !seen.insert(sorted) {
                again.push(t);
            }
        }
        for e in 0..3 {
            let (i, j) = (ids[e], ids[(e + 1) % 3]);
            if i == j {
                continue;
            }
            let key = u64::from(i.min(j)) << 32 | u64::from(i.max(j));
            let k = *at.entry(key).or_insert_with(|| {
                edges.push(EdgeUse { a: t[e], b: t[(e + 1) % 3], n: 0.0 });
                edges.len() as u32 - 1
            });
            edges[k as usize].n += 1.0;
        }
    }
    (edges, again)
}

#[derive(Clone, Default)]
pub struct WeldedEdgeUsesOpts {
    pub repeats: Option<bool>,
    pub same_first: Option<bool>,
}

/// The edges of `faces` with how many triangles use each, and the triangles stored twice when `repeats` asks for them.
pub fn welded_edge_uses(faces: &Arc<Mesh>, opts: &WeldedEdgeUsesOpts) -> (Vec<EdgeUse>, Vec<Tri>) {
    edge_uses(faces, opts.repeats == Some(true), opts.same_first == Some(true))
}

