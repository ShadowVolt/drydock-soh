// SPDX-License-Identifier: MIT
//! Walking on a mesh surface and imprinting loops on it: the fillet's first part. A fillet trims each shell back from the
//! seam by walking across its surface, square to the seam, and bridges the two trim lines; this file has the walk and the
//! imprint that turns a trim line into edges of the mesh. Nothing here is ported from the game. Units are feet.
//!
//! The walk is Polthier and Schmies' straightest geodesic ("Straightest geodesics on polyhedral surfaces", 1998): inside a
//! triangle it runs straight; across an edge the two triangles are unfolded into one plane and it runs on straight; at a
//! vertex it leaves so that the angle round the vertex on its left equals the angle on its right. Its arithmetic is the
//! tracing query of Sharp, Soliman and Crane ("Navigating Intrinsic Triangulations", ACM Trans. Graph. 38(4), 2019): each
//! triangle laid out flat from its side lengths, the walk a point and a direction in that layout.
//!
//! The imprint traces every side of every loop on the mesh as it was given, changing nothing: each side follows the line of
//! a plane across the surface, from piece to piece (a flat face with its holes, a quad or a triangle), and each crossing of
//! an edge is worked out once from the edge's welded ends, so the pieces on both sides share it. Where the line passes within
//! ROUTE_FT of a corner of the mesh, the loop is taken through the corner. Only then is each piece the loops touch cut into
//! triangles, once, from its outline with every crossing on it and every run of a loop through it (build/cdt.rs), and what
//! the loops leave of each face is one face again on either side of them.

// `!(a > b)` is as the original has it: true for a NaN.
#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::needless_range_loop)]

use crate::build::hull::fold::{plane_of_loops, FACE_FLAT_FT};
use crate::build::hull::frames::point_text as at;
use crate::build::hull::kernel::{Corner, EdgeUses, HullMesh, MeshTri, NEW_FACE, NO_GROUP, SNAP_FT, edge_uses, lerp_corner, new_group, plane_axes, snap_text};
use crate::build::hull::push_pull::metres;
use crate::build::hull::refusal::{Caught, Stop};
use crate::build::hull::quads::quad_of;
use crate::build::hull::recut::{hidden_lines, loops_in};
use crate::build::hull::regions::{FlatFillOptions, Neighbors, RegionOptions, RegionOptionsNearlyFlat, flat_regions, held_corner, holder_of, neighbors, rebuild_flat, sliver2};
use crate::build::hull::thin::{FlatFaces, ThinWays};
use crate::build::hull::slice::SurfacePoint;
use crate::checks::diagnostics_shape::is_sliver;
use crate::format::errors::SohError;
use crate::geometry::normals::SMOOTH_CREASE_DEG;
use crate::geometry::rasterise::{FUZZ, tri_collapsed};
use crate::js::jsmath::{atan2, cos, hypot2, sin};
use crate::js::jsnum::{js_max, js_min, js_sign, to_fixed, to_js_string};
use crate::js::map::{JsMap, JsSet};
use crate::planned::Makers;
use crate::vec3::{Vec2, Vec3, add, cross, cross2, distance, dot, length as len, lerp_weighted as lerp, newell, scale, sub, unit_div_or_x, unit_recip as unit};
use std::cell::{Cell, OnceCell};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use std::sync::OnceLock;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// How near a loop's line may pass a corner of the mesh before the loop is taken through that corner: 0.04 ft, about 12 mm, four times the sliver line (SNAP_FT, about 3 mm).
pub const ROUTE_FT: f64 = 4.0 * SNAP_FT;

#[derive(Clone)]
pub struct WalkEnd {
    pub at: SurfacePoint,
    pub dir: Vec3,
    pub crossed: f64,
}

#[derive(Clone)]
pub struct WalkStop {
    pub stopped: WalkStopStopped,
    pub where_: Vec3,
}

named! {
    /// A walk that couldn't go the whole way: at an open edge, at an edge bending more than SMOOTH_CREASE_DEG, or at a triangle too nearly a line to measure across ('degenerate', see FLAT_SLACK).
    pub enum WalkStopStopped {
        OpenEdge = "open-edge",
        Crease = "crease",
        Degenerate = "degenerate",
    }
}

#[derive(Clone)]
pub enum WalkResult {
    WalkEnd { at: SurfacePoint, dir: Vec3, crossed: f64 },
    WalkStop { stopped: WalkResultStopped, where_: Vec3 },
}

named! {
    pub enum WalkResultStopped {
        OpenEdge = "open-edge",
        Crease = "crease",
        Degenerate = "degenerate",
    }
}

/// A corner of the mesh where a side of a loop cuts across the tip of a narrow face, too near it to leave anything but a sliver: the corner's id (in the mesh given and the new one), the loop and side (from point `side` to the next, ...
#[derive(Clone)]
pub struct NarrowTip {
    pub corner: u32,
    pub loop_: u32,
    pub side: f64,
    pub from: f64,
    pub need: f64,
}

/// Options for imprintLoops (`nearlyFlat` is described with it).
pub struct ImprintOptions<'a> {
    pub removed: Option<Box<dyn Fn(&Imprinted) -> JsSet<u32> + 'a>>,
    /// Triangles that may join a flat region though they lie a little off its plane, and how far (regions.ts RegionOptions.nearlyFlat): the triangles at a union's seam, which its repair may have bent by under SNAP_FT.
    pub nearly_flat: Option<ImprintOptionsNearlyFlat<'a>>,
    /// Whether slivers that are no fault are let through (they are when left out).
    pub thin: Option<ThinWays>,
}

/// An imprint: the new mesh; each loop as its welded corner ids in order (not repeating the first); the ids of the points given for each loop, in the order given (each is in its loop); and for each triangle of the new mesh the index ...
#[derive(Clone)]
pub struct Imprinted {
    pub mesh: HullMesh,
    pub loops: Vec<Vec<u32>>,
    pub points: Vec<Vec<u32>>,
    pub from: Vec<u32>,
}

pub struct ImprintOptionsNearlyFlat<'a> {
    pub of: Box<dyn Fn(u32) -> bool + 'a>,
    pub plane: f64,
}

/// An edge by its two corners, the lower first.
pub(crate) fn key_of(a: u32, b: u32) -> (u32, u32) {
    if a < b { (a, b) } else { (b, a) }
}

/// `a - b` as a comparer of `Array.prototype.sort` takes it.
pub(crate) fn by_number(a: f64, b: f64) -> Ordering {
    a.partial_cmp(&b).unwrap_or(Ordering::Equal)
}

/// The point of segment a-b nearest p.
pub(crate) fn on_segment(p: &Vec3, a: &Vec3, b: &Vec3) -> Vec3 {
    let e = sub(b, a);
    let l2 = dot(&e, &e);
    let t = if l2 > 0.0 { js_max(0.0, js_min(1.0, dot(&sub(p, a), &e) / l2)) } else { 0.0 };
    add(a, &scale(&e, t))
}

/// The cosine of SMOOTH_CREASE_DEG: two triangles whose normals are further apart meet at a crease.
///.
pub(crate) fn cos_crease() -> f64 {
    static ONCE: OnceLock<f64> = OnceLock::new();
    *ONCE.get_or_init(|| cos((SMOOTH_CREASE_DEG * std::f64::consts::PI) / 180.0))
}

// ------------------------------------------------------------------ points on the surface

fn check_point<'a>(m: &'a HullMesh, s: &SurfacePoint, what: &str, which: &str) -> Result<&'a MeshTri, SohError> {
    match m.tris.get(s.tri as usize) {
        Some(t) if s.w.iter().all(|x| x.is_finite()) => Ok(t),
        _ => Err(SohError::new(format!("{what}: {which} must be {{ tri, w }}, a triangle of the mesh and three weights of its corners"))),
    }
}

fn place(m: &HullMesh, t: &MeshTri, w: &Vec3) -> Vec3 {
    let mut p = [0.0; 3];
    for k in 0..3 {
        for a in 0..3 {
            p[a] += w[k] * m.pos[t.v[k] as usize][a];
        }
    }
    p
}

/// Where surface point `s` is: its weights of its triangle's corners (as `m.pos` has them).
pub fn point_at(m: &HullMesh, s: &SurfacePoint) -> Result<Vec3, SohError> {
    Ok(place(m, check_point(m, s, "can't find the point", "the point")?, &s.w))
}

/// The lighting normal at surface point `s`: its triangle's corner normals mixed by its weights, made unit.
pub fn normal_at(m: &HullMesh, s: &SurfacePoint) -> Result<Vec3, SohError> {
    let t = check_point(m, s, "can't find the normal", "the point")?;
    let mut n = [0.0; 3];
    for k in 0..3 {
        for a in 0..3 {
            n[a] += s.w[k] * t.c[k].normal[a];
        }
    }
    Ok(unit_div_or_x(&n))
}

// ------------------------------------------------------------------ the mesh round a point

/// The triangles using each edge (edge_uses) and each welded corner, for a mesh whose triangles don't change. Who walks
/// many times on one mesh makes it once (`walk_on`).
pub(crate) struct Around {
    pub uses: EdgeUses,
    pub at: HashMap<u32, Vec<u32>>,
}

fn distinct(v: &[u32; 3]) -> bool {
    v[0] != v[1] && v[1] != v[2] && v[2] != v[0]
}

impl Around {
    pub(crate) fn of(m: &HullMesh) -> Around {
        let mut at: HashMap<u32, Vec<u32>> = HashMap::new();
        for (i, t) in m.tris.iter().enumerate() {
            if distinct(&t.v) {
                for v in t.v {
                    at.entry(v).or_default().push(i as u32);
                }
            }
        }
        Around { uses: edge_uses(m), at }
    }

    pub(crate) fn round(&self, v: u32) -> &[u32] {
        self.at.get(&v).map_or(&[], |l| l)
    }

    pub(crate) fn on(&self, key: (u32, u32)) -> &[u32] {
        self.uses.get(&key).map_or(&[], |l| l)
    }
}

fn corners(m: &HullMesh, i: u32) -> [Vec3; 3] {
    m.tris[i as usize].v.map(|v| m.pos[v as usize])
}

/// Which corner of a stored triangle `v` is (every caller has it from that triangle).
fn slot(t: &[u32; 3], v: u32) -> usize {
    t.iter().position(|x| *x == v).unwrap_or(0)
}

/// A triangle's facing (outward: triangles are stored clockwise seen from outside), unit, or None for no area.
fn facing(m: &HullMesh, i: u32) -> Option<Vec3> {
    let [a, b, c] = corners(m, i);
    let n = cross(&sub(&c, &a), &sub(&b, &a));
    let l = len(&n);
    (l > 0.0).then(|| scale(&n, 1.0 / l))
}

/// Whether the edge between triangles i and j bends more than SMOOTH_CREASE_DEG.
pub(crate) fn creased(m: &HullMesh, i: u32, j: u32) -> bool {
    match (facing(m, i), facing(m, j)) {
        (Some(a), Some(b)) => dot(&a, &b) < cos_crease(),
        _ => true,
    }
}

#[derive(Clone, Copy)]
pub(crate) struct FanTri {
    pub(crate) tri: u32,
    pub(crate) x: u32,
    pub(crate) y: u32,
}

/// The triangles round corner `v` in order, each with its two other corners (x then y, as the triangle is stored, so each
/// one's y is the next one's x), starting with triangle `first`; None where the fan is open or not one fan.
pub(crate) fn fan_of(m: &HullMesh, around: &Around, v: u32, first: u32) -> Option<Vec<FanTri>> {
    let ts = around.round(v);
    let mut by_x: HashMap<u32, FanTri> = HashMap::new();
    for &i in ts {
        let t = &m.tris[i as usize].v;
        let k = slot(t, v);
        let e = FanTri { tri: i, x: t[(k + 1) % 3], y: t[(k + 2) % 3] };
        if by_x.insert(e.x, e).is_some() {
            return None;
        }
    }
    let t0 = &m.tris[first as usize].v;
    let mut last = *by_x.get(&t0[(slot(t0, v) + 1) % 3])?;
    let mut out = vec![last];
    loop {
        last = *by_x.get(&last.y)?;
        if last.tri == first {
            break;
        }
        out.push(last);
        if out.len() > ts.len() {
            return None;
        }
    }
    (out.len() == ts.len()).then_some(out)
}

// ------------------------------------------------------------------ the walk

/// How nearly a line a triangle may be for a walk to cross it: its two shorter sides together must be longer than its
/// longest by more than this share of the longest. This is the test of Sharp and Crane's mollification ("A Laplacian for
/// Nonmanifold Triangle Meshes", 2020, section 4.5: the triangle inequality with a margin), used here to refuse and not to
/// mend, and with a far smaller margin than their 1e-4 of the mean edge: a walk must still cross the thin triangles a union
/// keeps (0.1 mm high)..
const FLAT_SLACK: f64 = 1e-11;

fn dot2(a: Vec2, b: Vec2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn sub2(a: Vec2, b: Vec2) -> Vec2 {
    [a[0] - b[0], a[1] - b[1]]
}

/// A triangle laid out flat from its three side lengths (Sharp, Soliman and Crane, 2019, section 3.2.2 and figure 9): corner
/// 0 at the origin, corner 1 along x, corner 2 above the x axis, so the corners run counter-clockwise and the inside is to
/// the left of each side. `ok` is false for a triangle too nearly a line (FLAT_SLACK), whose layout isn't used.
#[derive(Clone, Copy)]
struct Layout {
    p: [Vec2; 3],
    ok: bool,
}

fn layout_of(a: &Vec3, b: &Vec3, c: &Vec3) -> Layout {
    let l01 = distance(b, a);
    let l12 = distance(c, b);
    let l20 = distance(a, c);
    // Longest first: the tightest of the three inequalities is the two shorter against the longest.
    let mut s = [l01, l12, l20];
    s.sort_by(|p, q| by_number(*q, *p));
    let [x, y, z] = s;
    let slack = z - (x - y);
    if !(slack > FLAT_SLACK * x) {
        return Layout { p: [[0.0, 0.0], [l01, 0.0], [0.0, 0.0]], ok: false };
    }
    // Twice the area from the lengths, in the order that loses nothing to cancellation (Kahan's form of Heron's).
    let area2 = ((x + (y + z)) * slack * (z + (x - y)) * (x + (y - z))).sqrt() / 2.0;
    let px = (l01 * l01 + (l20 - l12) * (l20 + l12)) / (2.0 * l01);
    Layout { p: [[0.0, 0.0], [l01, 0.0], [px, area2 / l01]], ok: true }
}

/// How far round, as a sine, a direction may lie outside a corner's wedge and still count as in it: rounding only. A
/// direction exactly along an edge from a corner is in both triangles on that edge.
///.
const WEDGE_SLACK: f64 = 1e-9;

/// Where a walk from corner `at` along `dir` sets off: the triangle of `tris` (those round the corner) whose wedge at the
/// corner holds `dir`, and `dir` taken into that triangle's plane. The wedges are compared in the corner's tangent plane
/// (square to the angle-weighted mean of the triangles' facings), each side and `dir` laid into it: on a curved fan, a
/// direction along an edge laid into each triangle's own plane instead can fall just outside both triangles on it. `dir`
/// written as a mix of the wedge's two sides there (each share at least 0) is the same mix of the triangle's own sides in
/// space. None when `dir` is square to the tangent plane or points out of every wedge, past an open edge.
fn vertex_start(m: &HullMesh, tris: &[u32], at: u32, dir: &Vec3) -> Option<(u32, Vec3)> {
    let p = &m.pos[at as usize];
    let sides = |i: u32| -> [Vec3; 2] {
        let v = &m.tris[i as usize].v;
        let k = slot(v, at);
        [sub(&m.pos[v[(k + 1) % 3] as usize], p), sub(&m.pos[v[(k + 2) % 3] as usize], p)]
    };
    let mut sum = [0.0; 3];
    for &i in tris {
        let Some(n) = facing(m, i) else { continue };
        let [ex, ey] = sides(i);
        let w = atan2(len(&cross(&ex, &ey)), dot(&ex, &ey));
        for a in 0..3 {
            sum[a] += n[a] * w;
        }
    }
    if !(len(&sum) > 0.0) {
        return None;
    }
    let n = unit(&sum);
    let flat = |v: &Vec3| sub(v, &scale(&n, dot(v, &n)));
    let dt = flat(dir);
    if !(len(&dt) > 1e-9 * len(dir)) {
        return None;
    }
    let u = unit(&dt);
    let mut best: Option<(u32, Vec3, f64)> = None;
    for &i in tris {
        if facing(m, i).is_none() {
            continue;
        }
        // Triangles are stored clockwise seen from outside, so from the corner the second side turns to the first about
        // the outward normal: the wedge runs from ey round to ex.
        let [ex, ey] = sides(i);
        let (px, py) = (flat(&ex), flat(&ey));
        if !(len(&px) > 0.0 && len(&py) > 0.0) {
            continue;
        }
        let den = dot(&cross(&py, &px), &n);
        if !(den > 0.0) {
            continue; // folded over in the tangent plane: no wedge there
        }
        let sy = dot(&cross(&unit(&py), &u), &n);
        let sx = dot(&cross(&u, &unit(&px)), &n);
        let worst = js_min(sx, sy);
        if !(worst >= -WEDGE_SLACK) || best.is_some_and(|b| worst <= b.2) {
            continue;
        }
        // u = a px + b py, each share held at 0 or more (rounding past an edge is along it).
        let a = js_max(0.0, dot(&cross(&py, &u), &n) / den);
        let b = js_max(0.0, dot(&cross(&u, &px), &n) / den);
        let d = add(&scale(&ex, a), &scale(&ey, b));
        if len(&d) > 0.0 {
            best = Some((i, d, worst));
        }
    }
    best.map(|b| (b.0, b.1))
}

/// A number as JSON.stringify writes it.
fn json_number(x: f64) -> String {
    if x.is_finite() { to_js_string(x) } else { "null".into() }
}

/// Walks `dist` feet over the surface from `from` along `dir` (taken into the surface there), on the straightest path
/// (Polthier and Schmies): straight within a triangle, unfolded across each edge it crosses, and through a corner it reaches
/// (within FUZZ) in the direction that leaves half the angle round that corner on each side. Starting on an edge, it sets
/// off into the triangle there that `dir` points into most nearly; starting on a corner, into the triangle whose wedge holds
/// `dir` in the corner's tangent plane (vertex_start), so a direction exactly along an edge stays on the surface however the
/// fan round the corner bends (on a fan folded back so far that no wedge there holds `dir`, into the triangle whose own wedge
/// holds it, laid into its plane). It stops at an open edge (or a corner on one), and at an edge bending more than
/// SMOOTH_CREASE_DEG (or a corner with one), except the edges through its start: a walk may set off from a seam across it;
/// and at a triangle too nearly a line to measure across (FLAT_SLACK). Returns where it ends, its direction there and how
/// many edges and corners it crossed, or where it stopped and why.
///
/// The arithmetic is Sharp, Soliman and Crane's tracing query (2019, section 3.2.2 and appendix A), on the mesh as given.
/// Their rules are kept: a walk never leaves by the edge or corner it came in by, a crossing is held to its edge's ends, and
/// an end a rounding outside its triangle is put on its edge.
pub fn walk(m: &HullMesh, from: &SurfacePoint, dir: &Vec3, dist: f64) -> Result<WalkResult, SohError> {
    walk_on(m, &Around::of(m), from, dir, dist)
}

/// `walk`, with the mesh's `Around` made before.
pub(crate) fn walk_on(m: &HullMesh, around: &Around, from: &SurfacePoint, dir: &Vec3, dist: f64) -> Result<WalkResult, SohError> {
    walk_asking(m, around, from, dir, dist, &mut |_, _| false)
}

/// What a walk comes to on its way.
pub(crate) enum Meets {
    /// An edge between two corners: how far along it from the first, and how squarely, 1 straight at it and 0 along it.
    Edge { ends: [u32; 2], along: f64, square: f64 },
    /// A corner, and the direction in which the walk comes to it.
    Corner { v: u32, dir: Vec3 },
}

/// `walk_on` for who knows of more edges that stop a walk: `stops` is told each edge and corner it comes to, the one it stops at too,
/// with how far it has gone, and says whether it stops there, as at a crease.
pub(crate) fn walk_asking(m: &HullMesh, around: &Around, from: &SurfacePoint, dir: &Vec3, dist: f64, stops: &mut dyn FnMut(Meets, f64) -> bool) -> Result<WalkResult, SohError> {
    let what = "can't walk on the surface";
    let t0 = check_point(m, from, what, "the start")?;
    if !dir.iter().all(|x| x.is_finite()) || !(len(dir) > 0.0) {
        return Err(SohError::new(format!("{what}: the direction must be [x, y, z], three numbers not all 0, got [{},{},{}]", json_number(dir[0]), json_number(dir[1]), json_number(dir[2]))));
    }
    if !(dist.is_finite() && dist >= 0.0) {
        return Err(SohError::new(format!("{what}: the distance must be a number, 0 or more, got {}", json_number(dist))));
    }
    let pos = |v: u32| &m.pos[v as usize];
    let stop = |stopped: WalkResultStopped, where_: Vec3| Ok(WalkResult::WalkStop { stopped, where_ });
    let p0 = place(m, t0, &from.w);
    let layout = |i: u32| -> Layout {
        let v = &m.tris[i as usize].v;
        if distinct(v) { layout_of(pos(v[0]), pos(v[1]), pos(v[2])) } else { Layout { p: [[0.0; 2]; 3], ok: false } }
    };

    // Where the start is: on a corner, on an edge, or inside its triangle; and the edges through it.
    let mut exempt: HashSet<(u32, u32)> = HashSet::new();
    let start_v = t0.v.iter().copied().find(|v| distance(pos(*v), &p0) <= FUZZ);
    let mut start_e: Option<(u32, u32)> = None;
    if let Some(sv) = start_v {
        for &i in around.round(sv) {
            for v in m.tris[i as usize].v {
                if v != sv {
                    exempt.insert(key_of(sv, v));
                }
            }
        }
    } else {
        for k in 0..3 {
            let (a, b) = (t0.v[k], t0.v[(k + 1) % 3]);
            let q = on_segment(&p0, pos(a), pos(b));
            if a != b && distance(&q, &p0) <= FUZZ {
                start_e = Some(key_of(a, b));
                break;
            }
        }
        exempt.extend(start_e);
    }
    let own = [from.tri];
    let start_tris: &[u32] = match (start_v, start_e) {
        (Some(v), _) => around.round(v),
        (None, Some(e)) => around.on(e),
        _ => &own,
    };

    // The start triangle: the one `dir`, laid into its plane, points into from the start, most nearly in its plane. From a
    // corner the choice is made in the corner's tangent plane instead (vertex_start), and `dir` is then taken into the
    // chosen triangle as the same mix of its two sides from the corner. When the tangent plane has no wedge for `dir` (a fan
    // folded back on itself: vertex_start leaves out a triangle turned more than 90 degrees from the fan's mean facing),
    // each triangle is judged in its own plane instead, so the walk can still set off into the folded one rather than stop
    // as if at an open edge.
    let mut best: Option<(u32, f64)> = None;
    let mut dir_in = *dir;
    if let Some((tri, d)) = start_v.and_then(|v| vertex_start(m, start_tris, v, dir)) {
        best = Some((tri, 1.0));
        dir_in = d;
    }
    if best.is_none() {
        for &i in start_tris {
            let Some(n) = facing(m, i) else { continue };
            let dp = sub(dir, &scale(&n, dot(dir, &n)));
            let score = len(&dp) / len(dir);
            if !(score > 1e-9) {
                continue;
            }
            let d = unit(&dp);
            let v = &m.tris[i as usize].v;
            let mut inward = true;
            if let Some(sv) = start_v {
                let k = slot(v, sv);
                let ex = sub(pos(v[(k + 1) % 3]), pos(sv));
                let ey = sub(pos(v[(k + 2) % 3]), pos(sv));
                let s = dot(&cross(&ex, &ey), &n);
                inward = dot(&cross(&ex, &d), &n) * s >= 0.0 && dot(&cross(&d, &ey), &n) * s >= 0.0;
            } else if let Some((ea, eb)) = start_e {
                let k = (0..3).find(|x| v[*x] != ea && v[*x] != eb).unwrap_or(0);
                let a = pos(v[(k + 1) % 3]);
                let e = unit(&sub(pos(v[(k + 2) % 3]), a));
                let to_c = sub(pos(v[k]), a);
                // Heading along the edge (within rounding) both triangles on it qualify, and the one more nearly in dir's
                // plane is taken (the first of equals): a walk may set off along an inner edge.
                inward = dot(&d, &unit(&sub(&to_c, &scale(&e, dot(&to_c, &e))))) > -1e-9;
            }
            if inward && best.is_none_or(|b| score > b.1) {
                best = Some((i, score));
            }
        }
    }
    let Some((mut t, _)) = best else {
        if start_tris.iter().any(|i| facing(m, *i).is_some()) {
            return stop(WalkResultStopped::OpenEdge, p0);
        }
        return Err(SohError::new(format!("{what}: the start, at {}, is on triangles with no area", at(&p0))));
    };

    let mut lay = layout(t);
    if !lay.ok {
        return stop(WalkResultStopped::Degenerate, p0);
    }
    // The start and the direction in the start triangle's layout. The direction is given in space: its parts along the
    // triangle's sides from corner 0 fix it in the layout.
    let mut p: Vec2;
    let mut d: Vec2;
    {
        let v = &m.tris[t as usize].v;
        let [a, b, c] = corners(m, t);
        let q = &lay.p;
        p = match (start_v, start_e) {
            (Some(sv), _) => q[slot(v, sv)],
            (None, Some((ea, eb))) if t != from.tri => {
                // On an edge, setting off into the triangle across it: the same place along the edge.
                let e = sub(pos(eb), pos(ea));
                let s = js_max(0.0, js_min(1.0, dot(&sub(&p0, pos(ea)), &e) / dot(&e, &e)));
                let (a2, b2) = (q[slot(v, ea)], q[slot(v, eb)]);
                [a2[0] + (b2[0] - a2[0]) * s, a2[1] + (b2[1] - a2[1]) * s]
            }
            _ => [from.w[1] * q[1][0] + from.w[2] * q[2][0], from.w[2] * q[2][1]],
        };
        let x = dot(&dir_in, &sub(&b, &a)) / q[1][0];
        let y = (dot(&dir_in, &sub(&c, &a)) - x * q[2][0]) / q[2][1];
        let l = hypot2(x, y);
        d = [x / l, y / l];
    }
    // The point of a layout as weights of its triangle's corners, small overshoots made 0.
    let weights = |q: &[Vec2; 3], x: Vec2| -> Vec3 {
        let w = [cross2(&sub2(q[2], q[1]), &sub2(x, q[1])), cross2(&sub2(q[0], q[2]), &sub2(x, q[2])), cross2(&sub2(q[1], q[0]), &sub2(x, q[0]))];
        let cl = w.map(|x| js_max(0.0, x));
        let s = cl[0] + cl[1] + cl[2];
        [cl[0] / s, cl[1] / s, cl[2] / s]
    };
    // A direction of triangle i's layout as a unit direction in space.
    let in_space = |i: u32, q: &[Vec2; 3], x: Vec2| -> Vec3 {
        let [a, b, c] = corners(m, i);
        // x = its share of side 0-1 + its share of side 0-2, in the layout and so in space.
        let v = x[1] / q[2][1];
        let u = (x[0] - v * q[2][0]) / q[1][0];
        unit(&add(&scale(&sub(&b, &a), u), &scale(&sub(&c, &a), v)))
    };

    let mut left = dist;
    let mut crossed = 0.0;
    let mut from_edge = start_e;
    let mut from_v = start_v;
    let guard = 64 * m.tris.len() + 1024;
    for _ in 0..guard {
        let v = m.tris[t as usize].v;
        let q = lay.p;
        // Each corner's weight at p and how fast it falls along d (both times twice the triangle's area, which doesn't
        // change which is first); the walk leaves by the edge opposite the corner whose weight reaches 0 first, never by the
        // edge (or the corner's edges) it came in by.
        let mut exit: Option<usize> = None;
        let mut s_best = f64::INFINITY;
        for k in 0..3 {
            let (a, b) = (v[(k + 1) % 3], v[(k + 2) % 3]);
            if from_v.is_some_and(|x| a == x || b == x) || from_edge == Some(key_of(a, b)) {
                continue;
            }
            let b0 = q[(k + 1) % 3];
            let e = sub2(q[(k + 2) % 3], b0);
            let g = cross2(&e, &d);
            if !(g < 0.0) {
                continue;
            }
            let s = js_max(0.0, cross2(&e, &sub2(p, b0))) / -g;
            if s < s_best {
                s_best = s;
                exit = Some(k);
            }
        }
        let Some(exit) = exit else {
            return Err(SohError::new(format!("{what}: the walk lost its way in the triangle at {}", at(&place(m, &m.tris[t as usize], &weights(&q, p))))));
        };
        if s_best >= left {
            let end = [p[0] + d[0] * left, p[1] + d[1] * left];
            return Ok(WalkResult::WalkEnd { at: SurfacePoint { tri: t, w: weights(&q, end) }, dir: in_space(t, &q, d), crossed });
        }
        left -= s_best;
        let (a, b) = (v[(exit + 1) % 3], v[(exit + 2) % 3]);
        let b0 = q[(exit + 1) % 3];
        let e = sub2(q[(exit + 2) % 3], b0);
        let le = hypot2(e[0], e[1]);
        let eu = [e[0] / le, e[1] / le];
        // How far along the edge from a the crossing is, held to the edge's ends.
        let along = js_max(0.0, js_min(le, dot2(sub2([p[0] + d[0] * s_best, p[1] + d[1] * s_best], b0), eu)));
        let hit_v = if along <= FUZZ {
            Some(a)
        } else if le - along <= FUZZ {
            Some(b)
        } else {
            None
        };
        let Some(hit_v) = hit_v else {
            // Across edge a-b into the triangle on its other side: the same place along the edge, and the same angle to it.
            let x = lerp(pos(a), pos(b), along / le);
            if stops(Meets::Edge { ends: [a, b], along, square: cross2(&d, &eu) }, dist - left) {
                return stop(WalkResultStopped::Crease, x);
            }
            let key = key_of(a, b);
            let uses = around.on(key);
            if uses.len() != 2 {
                return stop(WalkResultStopped::OpenEdge, x);
            }
            let u = if uses[0] == t { uses[1] } else { uses[0] };
            let lu = layout(u);
            if !lu.ok {
                return stop(WalkResultStopped::Degenerate, x);
            }
            if !exempt.contains(&key) && creased(m, t, u) {
                return stop(WalkResultStopped::Crease, x);
            }
            // d as so much along the edge and so much out across it (the inside of a layout is on the left of its sides).
            let d_along = dot2(d, eu);
            let d_out = cross2(&d, &eu);
            let uv = &m.tris[u as usize].v;
            let (ia, ib) = (slot(uv, a), slot(uv, b));
            let au = lu.p[ia];
            let f = sub2(lu.p[ib], au);
            let lf = hypot2(f[0], f[1]);
            let fu = [f[0] / lf, f[1] / lf];
            // Into u: on the left of its side from a to b when that is the way u's corners run, else on the right.
            let in_u = if ib == (ia + 1) % 3 { [-fu[1], fu[0]] } else { [fu[1], -fu[0]] };
            let nd = [d_along * fu[0] + d_out * in_u[0], d_along * fu[1] + d_out * in_u[1]];
            let nl = hypot2(nd[0], nd[1]);
            d = [nd[0] / nl, nd[1] / nl];
            let s = along / le;
            p = [au[0] + f[0] * s, au[1] + f[1] * s];
            t = u;
            lay = lu;
            from_edge = Some(key);
            from_v = None;
            crossed += 1.0;
            continue;
        };
        // Through corner hit_v: half the angle round it on each side.
        let hit = *pos(hit_v);
        if stops(Meets::Corner { v: hit_v, dir: in_space(t, &q, d) }, dist - left) {
            return stop(WalkResultStopped::Crease, hit);
        }
        let Some(fan) = fan_of(m, around, hit_v, t) else { return stop(WalkResultStopped::OpenEdge, hit) };
        if fan.iter().any(|f| !layout(f.tri).ok) {
            return stop(WalkResultStopped::Degenerate, hit);
        }
        for (i, f) in fan.iter().enumerate() {
            if !exempt.contains(&key_of(hit_v, f.y)) && creased(m, f.tri, fan[(i + 1) % fan.len()].tri) {
                return stop(WalkResultStopped::Crease, hit);
            }
        }
        // In fan triangle i's layout: the corner, and its sides to x and to y (x to y turns counter-clockwise).
        let wedge = |i: usize| -> [Vec2; 3] {
            let q = layout(fan[i].tri).p;
            let k = slot(&m.tris[fan[i].tri as usize].v, hit_v);
            [q[k], sub2(q[(k + 1) % 3], q[k]), sub2(q[(k + 2) % 3], q[k])]
        };
        let spans: Vec<f64> = (0..fan.len())
            .map(|i| {
                let [_, x, y] = wedge(i);
                atan2(cross2(&x, &y), dot2(x, y))
            })
            .collect();
        let total = spans.iter().fold(0.0, |s, x| s + x);
        // The way back, as an angle from the first triangle's side to x, within that triangle.
        let [_, x0, _] = wedge(0);
        let back = [-d[0], -d[1]];
        let back_at = js_max(0.0, js_min(spans[0], atan2(cross2(&x0, &back), dot2(x0, back))));
        let mut target = (back_at + total / 2.0) % total;
        let mut k = 0;
        while k < fan.len() - 1 && target > spans[k] {
            target -= spans[k];
            k += 1;
        }
        let [o, wx, _] = wedge(k);
        let beta = js_min(target, spans[k]);
        let lx = hypot2(wx[0], wx[1]);
        let (cb, sb) = (cos(beta), sin(beta));
        d = [(wx[0] * cb - wx[1] * sb) / lx, (wx[0] * sb + wx[1] * cb) / lx];
        t = fan[k].tri;
        lay = layout(t);
        p = o;
        from_v = Some(hit_v);
        from_edge = None;
        crossed += 1.0;
    }
    Err(SohError::new(format!("{what}: the walk of {} ft crossed more than {guard} edges; walk a shorter way", to_js_string(dist))))
}

// ------------------------------------------------------------------ the mesh in flat pieces

/// A flat piece of the mesh for imprinting: a triangle, a quad, or many triangles in one plane, with its holes.
struct Piece {
    /// Its triangles, and places for the new ones.
    tris: Vec<u32>,
    /// Its outline and its holes as sides, counterclockwise from outside (a hole the other way round). An edge inside it on
    /// which another face stands is two sides, there and back.
    sides: Vec<[u32; 2]>,
    /// The corners on its sides, each once, and what each carries.
    points: Vec<u32>,
    corners: HashMap<u32, Corner>,
    /// More than one stored triangle or quad: it needn't be convex.
    many: bool,
    /// A triangle with two corners welded together: never cut.
    fixed: bool,
}

/// Whether these triangles are one flat face, all of them facing its way, none without area. `uses`: the mesh's edges.
pub(crate) fn flat_face(m: &HullMesh, uses: &EdgeUses, tris: &[u32]) -> bool {
    let at = |g: &u32| m.pos[*g as usize];
    let Some(loops) = loops_in(m, uses, tris) else { return false };
    let places: Vec<Vec<Vec3>> = loops.iter().map(|l| l.iter().map(at).collect()).collect();
    let Some(plane) = plane_of_loops(places.iter().map(|l| &l[..])) else { return false };
    tris.iter().all(|i| {
        let t = corners(m, *i);
        // Stored loops run clockwise from outside, so the plane's normal points in, as this one does.
        !tri_collapsed(&t) && t.iter().all(|p| plane.above(p).abs() <= FACE_FLAT_FT) && dot(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0])), &plane.n) > 0.0
    })
}

/// The mesh in flat pieces. A loop is traced from piece to piece, so it crosses a piece's outline and holes only, however the
/// piece is cut inside, and the piece is cut into triangles afresh. Points inside a piece, which only its own triangles use,
/// go then.
///
/// - A flat face (a group) is one piece, or one for each area between its hidden lines (recut.rs hidden_lines), so the loop
///   gets a corner where it meets one and the picture stays as it is.
/// - Loose triangles and quads that lie in one plane with one field of corner data are one piece (regions.rs flat_regions): a
///   boolean leaves each flat face it cut as many triangles, often a fan of needles, and nobody has joined them yet. So are
///   those of a face that isn't flat.
/// - A quad that lies in no such area is one piece whatever its corners carry.
///
/// The pieces round a triangle are made when something first asks for them (`ensure`): a loop touches a few faces of a mesh.
struct Pieces<'a> {
    m: &'a HullMesh,
    next: Neighbors,
    uses: OnceCell<EdgeUses>,
    flat: Vec<u32>,
    /// The triangles of each flat region, and of each face.
    regions: HashMap<u32, Vec<u32>>,
    groups: HashMap<u32, Vec<u32>>,
    all: Vec<Piece>,
    of_tri: Vec<Option<usize>>,
}

impl<'a> Pieces<'a> {
    fn new(m: &'a HullMesh, o: &RegionOptions<'_>) -> Self {
        let flat = flat_regions(m, o);
        let (mut regions, mut groups): (HashMap<u32, Vec<u32>>, HashMap<u32, Vec<u32>>) = Default::default();
        for (i, t) in m.tris.iter().enumerate() {
            let its = if t.group == NO_GROUP { regions.entry(flat[i]) } else { groups.entry(t.group) };
            its.or_default().push(i as u32);
        }
        Pieces { m, next: neighbors(m), uses: OnceCell::new(), flat, regions, groups, all: vec![], of_tri: vec![None; m.tris.len()] }
    }

    fn ensure(&mut self, tri: u32) {
        if self.of_tri[tri as usize].is_some() {
            return;
        }
        let m = self.m;
        let group = m.tris[tri as usize].group;
        let tris = if group == NO_GROUP { &self.regions[&self.flat[tri as usize]] } else { &self.groups[&group] };
        let by_lines = if group != NO_GROUP && flat_face(m, self.uses.get_or_init(|| edge_uses(m)), tris) { self.between_lines(tris) } else { None };
        let whole_quads = by_lines.is_none();
        let areas = by_lines.unwrap_or_else(|| self.areas(tris, &|i, _, j| self.flat[i as usize] == self.flat[j as usize]));
        // A quad whose halves are areas of their own is one all the same. A loose one's other half may be of another region.
        let lone: HashSet<u32> = areas.iter().filter(|a| a.len() == 1).map(|a| a[0]).collect();
        for a in areas {
            let i = a[0];
            if self.of_tri[i as usize].is_some() {
                continue;
            }
            let half = m.tris[i as usize].quad_of.filter(|_| whole_quads && a.len() == 1).filter(|j| {
                let j = *j;
                let of_its_own = lone.contains(&j) || (group == NO_GROUP && self.regions.get(&self.flat[j as usize]).is_some_and(|r| r.len() == 1));
                of_its_own && self.of_tri[j as usize].is_none() && m.tris[j as usize].group == group && convex_quad(m, i, j)
            });
            let a = half.map_or(a, |j| vec![i.min(j), i.max(j)]);
            self.add(a);
        }
    }

    /// A flat face's areas between its hidden lines. None where a line ends inside it, with one area on both its sides.
    fn between_lines(&self, tris: &[u32]) -> Option<Vec<Vec<u32>>> {
        let lines: HashSet<[u32; 2]> = hidden_lines(self.m, tris).into_iter().collect();
        let line = |i: u32, k: usize| {
            let v = self.m.tris[i as usize].v;
            let (a, b) = key_of(v[k], v[(k + 1) % 3]);
            lines.contains(&[a, b])
        };
        let areas = self.areas(tris, &|i, k, _| !line(i, k));
        let area_of: HashMap<u32, usize> = areas.iter().enumerate().flat_map(|(n, a)| a.iter().map(move |i| (*i, n))).collect();
        let parted = |i: u32, k: usize| !line(i, k) || self.next.across(i, k).is_none_or(|j| area_of.get(&j) != area_of.get(&i));
        tris.iter().all(|i| (0..3).all(|k| parted(*i, k))).then_some(areas)
    }

    /// Some of the mesh's triangles in areas: from triangle i over side k to j, where `on` says so.
    fn areas(&self, tris: &[u32], on: &dyn Fn(u32, usize, u32) -> bool) -> Vec<Vec<u32>> {
        areas_of(&self.next, tris, on)
    }

    fn add(&mut self, tris: Vec<u32>) {
        let m = self.m;
        let ours: HashSet<u32> = tris.iter().copied().collect();
        let mut p = Piece { sides: vec![], points: vec![], corners: HashMap::new(), many: false, fixed: false, tris };
        for &i in &p.tris {
            let t = &m.tris[i as usize];
            p.fixed |= !distinct(&t.v);
            self.of_tri[i as usize] = Some(self.all.len());
            for k in 0..3 {
                let (a, b) = (t.v[k], t.v[(k + 1) % 3]);
                if a == b || self.next.across(i, k).is_some_and(|j| j != i && ours.contains(&j)) {
                    continue;
                }
                // Stored clockwise from outside.
                p.sides.push([b, a]);
                for (v, k) in [(a, k), (b, (k + 1) % 3)] {
                    p.corners.entry(v).or_insert_with(|| {
                        p.points.push(v);
                        t.c[k].clone()
                    });
                }
            }
        }
        p.many = p.tris.len() > 2 || (p.tris.len() == 2 && !convex_quad(m, p.tris[0], p.tris[1]));
        self.all.push(p);
    }
}

/// Triangles in areas, each from its lowest on: from triangle i over side k to its neighbor j, where `on` says so.
fn areas_of(next: &Neighbors, tris: &[u32], on: &dyn Fn(u32, usize, u32) -> bool) -> Vec<Vec<u32>> {
    let mut left: HashSet<u32> = tris.iter().copied().collect();
    let mut out = vec![];
    for &first in tris {
        if !left.remove(&first) {
            continue;
        }
        let mut area = vec![first];
        let mut n = 0;
        while n < area.len() {
            let i = area[n];
            n += 1;
            for k in 0..3 {
                if let Some(j) = next.across(i, k).filter(|j| left.contains(j) && on(i, k, *j)) {
                    left.remove(&j);
                    area.push(j);
                }
            }
        }
        area.sort_unstable();
        out.push(area);
    }
    out
}

/// Whether two triangles are the halves of a stored quad with four corners that all turn out.
fn convex_quad(m: &HullMesh, i: u32, j: u32) -> bool {
    let (Some(a), Some(b)) = (m.tris.get(i as usize), m.tris.get(j as usize)) else { return false };
    if a.quad_of != Some(j) || b.quad_of != Some(i) || a.attr != b.attr {
        return false;
    }
    let Some(q) = quad_of(m, i, j) else { return false };
    let ps = q.v.map(|v| m.pos[v as usize]);
    let n = newell(&ps);
    (0..4).all(|k| dot(&cross(&sub(&ps[(k + 1) % 4], &ps[k]), &sub(&ps[(k + 2) % 4], &ps[(k + 1) % 4])), &n) > 0.0)
}

// ------------------------------------------------------------------ imprinting

const ROUTE_TEXT: &str = "12 mm";
/// ROUTE_FT (12.19 mm) rounded up, for advice to move something at least that far.
const ROUTE_MORE_TEXT: &str = "13 mm";
/// The most rounds of adding corners on edges, or points inside pieces, to clear thin triangles: a bound on the work.
///.
const EASE_ROUNDS: usize = 16;
/// The most corners that are cut into triangles again and again in one imprint to mend thin ones, for a caller that counts its work: each point tried cuts the whole
/// piece again, and a long line of many corners across one large face would take minutes.
const EASE_WORK: f64 = 40_000.0;
/// How far a corner added on an edge must be from the other edges of the pieces on it: half as much again as the sliver line.
///.
const EASE_CLEAR_FT: f64 = 1.5 * SNAP_FT;

/// No id yet.
const NONE: u32 = u32::MAX;

/// What a corner of an imprinted loop is.
#[derive(Clone, Copy, PartialEq)]
enum Spot {
    /// A corner of the mesh.
    V(u32),
    /// A point on one of its edges: the edge's welded ends, the lower id first.
    E(u32, u32),
    /// A point inside a piece.
    I(usize),
}

/// A corner of an imprinted loop.
#[derive(Clone, Copy)]
struct LoopNode {
    spot: Spot,
    /// On an edge, how far along it from its lower end (0 to 1).
    t: f64,
    pos: Vec3,
    /// Its loop, or -1 for a corner added to clear a thin triangle.
    of: i32,
    /// Its id in the new mesh, given once every loop is traced.
    id: u32,
}

/// One straight step of a loop, from one of its corners to the next (by number), across or along the edge of piece `u`.
#[derive(Clone, Copy)]
struct Hop {
    u: usize,
    a: usize,
    b: usize,
}

fn orient2(a: Vec2, b: Vec2, c: Vec2) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// The distance from p to segment a-b in the plane.
fn seg_dist2(p: Vec2, a: Vec2, b: Vec2) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 { js_max(0.0, js_min(1.0, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2)) } else { 0.0 };
    hypot2(p[0] - a[0] - t * dx, p[1] - a[1] - t * dy)
}

/// Whether a point in the plane is inside the sides of an outline with holes: an odd number of them to one side of it.
fn inside_sides(q: &Vec2, sides: &[[Vec2; 2]]) -> bool {
    let to_right = |[a, b]: &&[Vec2; 2]| (a[1] > q[1]) != (b[1] > q[1]) && q[0] < ((b[0] - a[0]) * (q[1] - a[1])) / (b[1] - a[1]) + a[0];
    sides.iter().filter(to_right).count() % 2 == 1
}

/// How far a point in the plane is from the nearest of some sides.
fn off_sides(q: Vec2, sides: &[[Vec2; 2]]) -> f64 {
    sides.iter().fold(f64::INFINITY, |d, [a, b]| js_min(d, seg_dist2(q, *a, *b)))
}

/// A piece's outward unit normal and axes in its plane.
#[derive(Clone, Copy)]
struct Frame {
    n: Vec3,
    e1: Vec3,
    e2: Vec3,
}

impl Frame {
    fn to2(&self, p: &Vec3) -> Vec2 {
        [dot(p, &self.e1), dot(p, &self.e2)]
    }
}

#[derive(Clone, Copy)]
struct TipNote {
    from: f64,
    need: f64,
    of: i32,
    side: usize,
}

/// A stretch of an edge a loop runs along.
struct Run {
    t0: f64,
    t1: f64,
    of: i32,
}

/// A point of a piece being cut: its id (NONE until given), place and corner data; the outline edge it is on, by its ends,
/// the lower first, for one that is no corner of the piece; its loop or -1.
struct CutPoint {
    id: u32,
    p: Vec3,
    c: Corner,
    on: Option<(u32, u32)>,
    of: i32,
}

impl CutPoint {
    /// Whether it is on that side of the piece's outline.
    fn on_side(&self, [a, b]: [u32; 2]) -> bool {
        self.on == Some(key_of(a, b)) || self.id == a || self.id == b
    }
}

/// A piece cut into triangles: its points, flat and in space, its sides in the plane, and the loops' lines across it.
struct Cut {
    ps: Vec<CutPoint>,
    flat: Vec<Vec2>,
    sides: Vec<[Vec2; 2]>,
    lines: Vec<(usize, usize, i32)>,
    tris: Vec<[u32; 3]>,
    thin: Vec<[u32; 3]>,
    /// The edges between two points the cut had to keep, the lower first: parts of the outline or of a loop's line.
    fixed: HashSet<(u32, u32)>,
}

/// Where a side may go next.
#[derive(Clone, Copy)]
struct Offer {
    /// None: the side's end.
    node: Option<LoopNode>,
    fwd: f64,
    heading: f64,
    /// Whether the way there is inside the piece: from a corner of a piece with a hole or a notch, it may lead over that.
    inside: bool,
}

/// One call of imprint_loops at work.
/// Why an imprint stops when the caller's work is used up.
pub(crate) const TOO_MUCH: &str = "it takes too long to work out";

struct Imprint<'a> {
    m: &'a HullMesh,
    what: &'a str,
    many: bool,
    around: Around,
    f: Pieces<'a>,
    /// How many of the pieces are listed in `v_units` and `e_units`.
    listed: usize,
    v_units: HashMap<u32, Vec<usize>>,
    e_units: HashMap<(u32, u32), Vec<usize>>,
    /// Edges of triangles with two corners welded together: such a triangle can't be cut, so no loop may cross one.
    dead: HashSet<(u32, u32)>,
    frames: HashMap<usize, Option<Frame>>,
    nodes: Vec<LoopNode>,
    /// Corners of the mesh where a side cuts across the tip of a narrow face and would leave a sliver there: how far from the
    /// corner the side crosses, and how far from it the face is wide enough to cross. And the crossings there.
    tips: HashMap<u32, TipNote>,
    tip_nodes: HashMap<usize, u32>,
    edge_nodes: JsMap<(u32, u32), Vec<usize>>,
    inner: JsMap<usize, Vec<usize>>,
    lines: JsMap<usize, Vec<Hop>>,
    runs: JsMap<(u32, u32), Vec<Run>>,
    checked: HashSet<usize>,
    /// For each piece cut: its triangles as given, in its plane, counterclockwise.
    held_tris: HashMap<usize, Vec<[Vec2; 3]>>,
    /// The new corners of the mesh, whose ids go on from its own.
    added: Vec<Vec3>,
    /// For a loop's corner across a narrow tip, by its id: the tip's corner.
    tip_of_id: HashMap<u32, u32>,
    /// ThinWays::work, and what is left of it for points that mend thin triangles here.
    work: Option<Rc<Cell<f64>>>,
    easing: Option<Rc<Cell<f64>>>,
}

fn longest3(a: f64, b: f64, c: f64) -> f64 {
    js_max(js_max(a, b), c)
}

impl<'a> Imprint<'a> {
    fn pos(&self, v: u32) -> &'a Vec3 {
        &self.m.pos[v as usize]
    }

    fn name(&self, li: i32) -> String {
        if self.many { format!("loop {}", li + 1) } else { "the loop".into() }
    }

    fn refuse<T>(&self, text: String) -> Result<T, Stop> {
        Err(SohError::new(format!("{}: {text}", self.what)).into())
    }

    fn cross_at<T>(&self, li: i32, o: i32, p: &Vec3) -> Result<T, Stop> {
        self.refuse(if o == li {
            format!("{} crosses itself at {}; move its points so its sides don't cross", self.name(li), at(p))
        } else {
            format!("loops {} and {} cross at {}; move their points so they don't meet", o.min(li) + 1, o.max(li) + 1, at(p))
        })
    }

    fn near_at<T>(&self, li: i32, o: i32, p: &Vec3) -> Result<T, Stop> {
        let snap = snap_text();
        self.refuse(if o == li {
            format!("{} comes within {snap} of itself at {}; move its points so its sides stay {snap} or more apart", self.name(li), at(p))
        } else {
            format!("loops {} and {} come within {snap} of each other at {}; move their points so the loops stay {snap} or more apart", o.min(li) + 1, o.max(li) + 1, at(p))
        })
    }

    /// Lists the pieces made since on their edges and round their corners.
    fn list(&mut self) {
        while self.listed < self.f.all.len() {
            let u = &self.f.all[self.listed];
            for &[a, b] in &u.sides {
                if u.fixed {
                    self.dead.insert(key_of(a, b));
                } else {
                    self.e_units.entry(key_of(a, b)).or_default().push(self.listed);
                }
            }
            if !u.fixed {
                for v in &u.points {
                    self.v_units.entry(*v).or_default().push(self.listed);
                }
            }
            self.listed += 1;
        }
    }

    /// The pieces on the edge between corners a and b: one twice where it is on both sides of an edge another face stands on.
    fn units_at_edge(&mut self, a: u32, b: u32) -> Vec<usize> {
        for i in self.around.on(key_of(a, b)) {
            self.f.ensure(*i);
        }
        self.list();
        self.e_units.get(&key_of(a, b)).cloned().unwrap_or_default()
    }

    /// The pieces round corner v.
    fn units_at_corner(&mut self, v: u32) -> Vec<usize> {
        for i in self.around.round(v) {
            self.f.ensure(*i);
        }
        self.list();
        self.v_units.get(&v).cloned().unwrap_or_default()
    }

    /// Piece ui's frame; None for a piece with no area.
    fn frame_of(&mut self, ui: usize) -> Option<Frame> {
        let (m, all) = (self.m, &self.f.all);
        *self.frames.entry(ui).or_insert_with(|| {
            let u = &all[ui];
            let from = m.pos[u.sides.first()?[0] as usize];
            let near = |v: u32| sub(&m.pos[v as usize], &from);
            let nn = u.sides.iter().fold([0.0; 3], |s, [a, b]| add(&s, &cross(&near(*a), &near(*b))));
            let l = len(&nn);
            (l > 0.0 && !u.fixed).then(|| {
                let n = scale(&nn, 1.0 / l);
                let [e1, e2] = plane_axes(&n);
                Frame { n, e1, e2 }
            })
        })
    }

    /// Piece ui's sides in its plane.
    fn sides2(&self, ui: usize, fr: &Frame) -> Vec<[Vec2; 2]> {
        self.f.all[ui].sides.iter().map(|s| s.map(|v| fr.to2(self.pos(v)))).collect()
    }

    fn v_node(&self, v: u32, of: i32) -> LoopNode {
        LoopNode { spot: Spot::V(v), t: 0.0, pos: *self.pos(v), of, id: NONE }
    }

    /// A point given, by the snap rule (see imprint_loops).
    fn resolve(&mut self, s: &SurfacePoint, p: &Vec3, li: i32, k: usize) -> Result<LoopNode, Stop> {
        self.f.ensure(s.tri);
        self.list();
        let ui = self.f.of_tri[s.tri as usize].unwrap_or(0);
        if self.frame_of(ui).is_none() {
            return self.refuse(format!("point {} of loop {}, at {}, is on a triangle with no area; give a point on a triangle that has some", k + 1, li + 1, at(p)));
        }
        let Piece { points, sides, .. } = &self.f.all[ui];
        let nearest = |d: &dyn Fn(usize) -> f64, n: usize| (0..n).map(|k| (k, d(k))).fold((0, f64::INFINITY), |b, x| if x.1 < b.1 { x } else { b });
        let (kv, away) = nearest(&|k| distance(self.pos(points[k]), p), points.len());
        if away < SNAP_FT {
            return Ok(self.v_node(points[kv], li));
        }
        let (ke, away) = nearest(&|k| distance(&on_segment(p, self.pos(sides[k][0]), self.pos(sides[k][1])), p), sides.len());
        if away < SNAP_FT {
            let [a, b] = sides[ke];
            let (lo, hi) = key_of(a, b);
            let q = on_segment(p, self.pos(lo), self.pos(hi));
            for v in [a, b] {
                if distance(self.pos(v), &q) < SNAP_FT {
                    return Ok(self.v_node(v, li));
                }
            }
            return Ok(LoopNode { spot: Spot::E(lo, hi), t: distance(&q, self.pos(lo)) / distance(self.pos(hi), self.pos(lo)), pos: q, of: li, id: NONE });
        }
        Ok(LoopNode { spot: Spot::I(ui), t: 0.0, pos: *p, of: li, id: NONE })
    }

    /// The side from node `ia` to node `ib` as steps across pieces: the line of the plane through both that holds `nm`,
    /// followed forward from the first. In each piece the line runs along the piece's normal crossed with the plane's, which
    /// points towards the second and keeps doing so however far round the surface the side goes.
    fn trace(&mut self, ia: usize, ib: usize, nm: &Vec3, li: i32, taken: &HashSet<u32>, side_no: usize) -> Result<Vec<Hop>, Stop> {
        let (na, nb) = (self.nodes[ia], self.nodes[ib]);
        let (pa, pb) = (na.pos, nb.pos);
        let side = format!("the side of {} from {} to {}", self.name(li), at(&pa), at(&pb));
        let nn = cross(&sub(&pb, &pa), nm);
        if !(len(&nn) > 1e-12 * js_max(1.0, distance(&pb, &pa))) {
            return self.refuse(format!("{side} can't be traced: the surface there faces along the line between its ends, so no plane holds both ends and the surface's normal"));
        }
        let mut plane = SidePlane { n: unit(&nn), pa, a: na.spot, b: nb.spot, taken, seen: HashMap::new() };
        let mut hops: Vec<Hop> = vec![];
        let mut cur = ia;
        let mut prev: Option<usize> = None;
        for _ in 0..=self.m.tris.len() + 8 {
            let c = self.nodes[cur];
            let around = match c.spot {
                Spot::I(u) => vec![u],
                Spot::V(v) => self.units_at_corner(v),
                Spot::E(lo, hi) => {
                    let mut us = self.units_at_edge(lo, hi);
                    if self.dead.contains(&(lo, hi)) {
                        return self.refuse(format!("{side} meets a triangle with no area at {}; keep the loop off it", at(&c.pos)));
                    }
                    if prev.is_some() && us.len() != 2 {
                        return self.refuse(if us.len() < 2 {
                            format!("{side} runs off an open edge of the surface at {}; keep the loop on the surface", at(&c.pos))
                        } else {
                            format!("{side} meets an edge that more than two faces share, at {}; keep the loop off that edge", at(&c.pos))
                        });
                    }
                    us.retain(|x| Some(*x) != prev);
                    us
                }
            };
            let mut best: Option<(Offer, usize)> = None;
            for ui in around {
                let Some(o) = self.propose(ui, &c, &nb, &mut plane, li) else { continue };
                let ahead = |b: &Offer| o.heading > b.heading + 1e-12 || (o.heading > b.heading - 1e-12 && o.fwd < b.fwd);
                if best.is_none_or(|(b, _)| if o.inside == b.inside { ahead(&b) } else { o.inside }) {
                    best = Some((o, ui));
                }
            }
            let Some((o, u)) = best else { break };
            let Some(node) = o.node else {
                hops.push(Hop { u, a: cur, b: ib });
                self.clear_of_tips(&hops, ia, ib, li, side_no);
                return Ok(hops);
            };
            self.nodes.push(node);
            hops.push(Hop { u, a: cur, b: self.nodes.len() - 1 });
            prev = Some(u);
            cur = self.nodes.len() - 1;
        }
        self.refuse(format!("{side} can't be followed across the surface past {}", at(&self.nodes[cur].pos)))
    }

    /// Where the line goes next from `cur` through piece ui: the end B if the piece holds it; else the nearest thing ahead, a
    /// corner of the piece within ROUTE_FT of the plane or the crossing of an edge whose ends are on either side of it. A
    /// corner nearly square to the line (more than 60 degrees off it) is passed over while there is anything else.
    fn propose(&mut self, ui: usize, cur: &LoopNode, end: &LoopNode, plane: &mut SidePlane<'_>, li: i32) -> Option<Offer> {
        let mut o = self.next_in(ui, cur, end, plane, li)?;
        if self.f.all[ui].many {
            let fr = self.frame_of(ui)?;
            let sides = self.sides2(ui, &fr);
            let q = fr.to2(&lerp(&cur.pos, &o.node.map_or(end.pos, |n| n.pos), 0.5));
            o.inside = inside_sides(&q, &sides) || off_sides(q, &sides) <= FUZZ;
        }
        Some(o)
    }

    /// `propose`, without a look at whether the way there is inside the piece.
    fn next_in(&mut self, ui: usize, cur: &LoopNode, end: &LoopNode, plane: &mut SidePlane<'_>, li: i32) -> Option<Offer> {
        let fr = self.frame_of(ui)?;
        let fx = cross(&fr.n, &plane.n);
        let lf = len(&fx);
        if !(lf > 1e-9) {
            return None;
        }
        let f = scale(&fx, 1.0 / lf);
        let Piece { points, sides, corners, .. } = &self.f.all[ui];
        let mut offers: Vec<Offer> = vec![];
        let mut offer = |node: LoopNode| {
            let r = sub(&node.pos, &cur.pos);
            let fwd = dot(&r, &f);
            let l = len(&r);
            if fwd > 1e-9 && l > 0.0 {
                offers.push(Offer { node: Some(node), fwd, heading: fwd / l, inside: true });
            }
        };
        for &v in points {
            if cur.spot == Spot::V(v) || end.spot == Spot::V(v) {
                continue;
            }
            if plane.band(v, self.pos(v)).1 == 0.0 {
                offer(self.v_node(v, li));
            }
        }
        for &[a, b] in sides {
            if plane.band(a, self.pos(a)).1 * plane.band(b, self.pos(b)).1 >= 0.0 {
                continue;
            }
            let (lo, hi) = key_of(a, b);
            if cur.spot == Spot::E(lo, hi) || end.spot == Spot::E(lo, hi) {
                continue;
            }
            let dl = plane.band(lo, self.pos(lo)).0;
            let t = dl / (dl - plane.band(hi, self.pos(hi)).0);
            offer(LoopNode { spot: Spot::E(lo, hi), t, pos: lerp(self.pos(lo), self.pos(hi), t), of: li, id: NONE });
        }
        let here = match end.spot {
            Spot::V(v) => corners.contains_key(&v),
            Spot::E(lo, hi) => sides.iter().any(|[a, b]| key_of(*a, *b) == (lo, hi)),
            Spot::I(u) => u == ui,
        };
        let to_b = dot(&sub(&end.pos, &cur.pos), &f);
        let mut best: Option<Offer> = None;
        for o in &offers {
            if o.heading < 0.5 || (here && o.fwd >= to_b - 1e-9) {
                continue;
            }
            if best.is_none_or(|b| o.fwd < b.fwd) {
                best = Some(*o);
            }
        }
        if best.is_some() {
            return best;
        }
        if here {
            return Some(Offer { node: None, fwd: to_b, heading: 2.0, inside: true });
        }
        for o in &offers {
            if best.is_none_or(|b| o.heading > b.heading) {
                best = Some(*o);
            }
        }
        best
    }

    /// The corner whose tip a step cuts across: the one the edges at its two ends share.
    fn tip_of(&self, h: &Hop) -> Option<u32> {
        match (self.nodes[h.a].spot, self.nodes[h.b].spot) {
            (Spot::E(al, ah), Spot::E(bl, bh)) if (al, ah) != (bl, bh) => {
                if al == bl || al == bh {
                    Some(al)
                } else if ah == bl || ah == bh {
                    Some(ah)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    /// Where the side cuts across the tip of a narrow face, crossing both edges of a corner so near it that the triangle cut
    /// off would be a sliver, the crossings are moved out along their edges, all by the same share of their distance from the
    /// corner, until it is not; so across each of a fan of narrow faces at one corner. Never by more than ROUTE_FT, and never
    /// a point the caller gave: a tip that needs more is left and noted (`tips`), and the imprint is then refused for the
    /// sliver.
    fn clear_of_tips(&mut self, hs: &[Hop], ia: usize, ib: usize, li: i32, side_no: usize) {
        let mut i = 0;
        while i < hs.len() {
            let Some(c) = self.tip_of(&hs[i]) else {
                i += 1;
                continue;
            };
            let mut j = i;
            while j + 1 < hs.len() && self.tip_of(&hs[j + 1]) == Some(c) {
                j += 1;
            }
            let tip = self.pos(c);
            let mut grow = 1.0;
            for h in &hs[i..=j] {
                let (p, q) = (self.nodes[h.a].pos, self.nodes[h.b].pos);
                let longest = longest3(distance(&p, tip), distance(&q, tip), distance(&q, &p));
                let h = len(&cross(&sub(&p, tip), &sub(&q, tip))) / longest;
                if is_sliver(h, longest) {
                    grow = js_max(grow, (1.02 * SNAP_FT) / h);
                }
            }
            let nodes: Vec<usize> = std::iter::once(hs[i].a).chain(hs[i..=j].iter().map(|h| h.b)).collect();
            // Every one is on an edge, or tip_of would have none.
            let ends = |x: usize| if let Spot::E(lo, hi) = self.nodes[x].spot { (lo, hi) } else { (c, c) };
            let fits = nodes.iter().all(|&x| {
                let d = distance(&self.nodes[x].pos, tip);
                let (lo, hi) = ends(x);
                let whole = distance(self.pos(lo), self.pos(hi));
                x != ia && x != ib && (grow - 1.0) * d <= ROUTE_FT && whole - grow * d >= ROUTE_FT
            });
            if grow > 1.0 && fits {
                for &x in &nodes {
                    let (lo, hi) = if let Spot::E(lo, hi) = self.nodes[x].spot { (lo, hi) } else { (c, c) };
                    let t = self.nodes[x].t;
                    let t = if c == lo { t * grow } else { 1.0 - (1.0 - t) * grow };
                    self.nodes[x].t = t;
                    self.nodes[x].pos = lerp(self.pos(lo), self.pos(hi), t);
                }
            } else if grow > 1.0 {
                let far = nodes.iter().map(|x| distance(&self.nodes[*x].pos, tip)).fold(f64::NEG_INFINITY, js_max);
                if self.tips.get(&c).is_none_or(|was| grow * far > was.need) {
                    self.tips.insert(c, TipNote { from: far, need: grow * far, of: li, side: side_no });
                }
                for x in nodes {
                    self.tip_nodes.insert(x, c);
                }
            }
            i = j + 1;
        }
    }

    /// Piece ui cut into triangles (build/cdt.rs) from its outline with every corner now on its edges, the loops' points
    /// inside it, and the loops' lines across it; with `fatten`, points are added inside it where triangles are thin.
    fn cut_unit(&mut self, ui: usize, fatten: bool) -> Result<Cut, Stop> {
        let Some(fr) = self.frame_of(ui) else {
            return self.refuse("a piece with no area can't be cut".into());
        };
        let m = self.m;
        let u = &self.f.all[ui];
        self.held_tris.entry(ui).or_insert_with(|| {
            let flat = |i: &u32| {
                let [a, b, c] = corners(m, *i).map(|p| fr.to2(&p));
                if orient2(a, b, c) > 0.0 { [a, b, c] } else { [a, c, b] }
            };
            u.tris.iter().map(flat).collect()
        });
        // The piece's corners, then the loops' corners on its sides, then the points inside; and its sides from one to the next.
        let mut ps: Vec<CutPoint> = u.points.iter().map(|v| CutPoint { id: *v, p: *self.pos(*v), c: u.corners[v].clone(), on: None, of: -1 }).collect();
        let place: HashMap<u32, usize> = u.points.iter().enumerate().map(|(k, v)| (*v, k)).collect();
        let mut index: HashMap<usize, usize> = HashMap::new();
        let mut segs: Vec<[u32; 2]> = vec![];
        let mut outline: HashSet<(u32, u32)> = HashSet::new();
        for &[a, b] in &u.sides {
            let on = self.edge_nodes.get(&key_of(a, b)).map_or(&[][..], |l| l);
            let mut last = place[&a];
            // The edge's corners are kept in order from its lower end.
            for j in 0..on.len() {
                let i = if a < b { on[j] } else { on[on.len() - 1 - j] };
                let to = *index.entry(i).or_insert_with(|| {
                    let x = &self.nodes[i];
                    let c = Corner { pos: x.pos, ..lerp_corner(&u.corners[&a], &u.corners[&b], if a < b { x.t } else { 1.0 - x.t }) };
                    ps.push(CutPoint { id: x.id, p: x.pos, c, on: Some(key_of(a, b)), of: x.of });
                    ps.len() - 1
                });
                if outline.insert(key_of(last as u32, to as u32)) {
                    segs.push([last as u32, to as u32]);
                }
                last = to;
            }
            if outline.insert(key_of(last as u32, place[&b] as u32)) {
                segs.push([last as u32, place[&b] as u32]);
            }
        }
        // The corner at q inside the piece, from the triangle of the mesh as given that holds q: the point is put on that
        // triangle (the piece may be flat only to a tolerance, and its normals bend a little across it), with what the
        // triangle's own corners give there, so the surface and its shading at a new point are as they were.
        let held = &self.held_tris[&ui];
        let in_piece = |q: &Vec3| -> Corner { held_corner(m, u.tris[holder_of(held, &fr.to2(q))], q, &fr.n) };
        for &i in self.inner.get(&ui).into_iter().flatten() {
            let x = &self.nodes[i];
            index.insert(i, ps.len());
            ps.push(CutPoint { id: x.id, p: x.pos, c: Corner { pos: x.pos, ..in_piece(&x.pos) }, on: None, of: x.of });
        }
        let at2 = |i: usize| -> usize {
            match self.nodes[i].spot {
                Spot::V(v) => place[&v],
                _ => index[&i],
            }
        };
        let across: Vec<(usize, usize, i32)> = self.lines.get(&ui).into_iter().flatten().map(|h| (at2(h.a), at2(h.b), self.nodes[h.a].of)).collect();
        let flat: Vec<Vec2> = ps.iter().map(|e| fr.to2(&e.p)).collect();
        if self.checked.insert(ui) {
            // No two lines of loops across the piece may cross, or pass within SNAP_FT of each other or of another corner of a
            // loop, unless they share that corner.
            for (i, &(a, b, la)) in across.iter().enumerate() {
                for &(c, d, lb) in &across[i + 1..] {
                    if a == c || a == d || b == c || b == d {
                        continue;
                    }
                    let [fa, fb, fc, fd] = [flat[a], flat[b], flat[c], flat[d]];
                    let oa = orient2(fc, fd, fa);
                    let ob = orient2(fc, fd, fb);
                    if oa * ob < 0.0 && orient2(fa, fb, fc) * orient2(fa, fb, fd) < 0.0 {
                        return self.cross_at(la, lb, &lerp(&ps[a].p, &ps[b].p, oa / (oa - ob)));
                    }
                    if let Some((x, _, _)) = [(a, fc, fd), (b, fc, fd), (c, fa, fb), (d, fa, fb)].into_iter().find(|(x, p, q)| seg_dist2(flat[*x], *p, *q) < SNAP_FT) {
                        return self.near_at(la, lb, &ps[x].p);
                    }
                }
                for (x, e) in ps.iter().enumerate() {
                    if x == a || x == b || e.of < 0 {
                        continue;
                    }
                    if seg_dist2(flat[x], flat[a], flat[b]) < SNAP_FT {
                        return self.near_at(la, e.of, &e.p);
                    }
                }
            }
        }
        segs.extend(across.iter().map(|l| [l.0 as u32, l.1 as u32]));
        let sides = self.sides2(ui, &fr);
        // The points by their places, so that among equal cuts those decide, never the order the corners came in.
        let mut order: Vec<u32> = (0..ps.len() as u32).collect();
        order.sort_by(|a, b| {
            let (p, q) = (&ps[*a as usize].p, &ps[*b as usize].p);
            p[0].total_cmp(&q[0]).then(p[1].total_cmp(&q[1])).then(p[2].total_cmp(&q[2])).then(a.cmp(b))
        });
        let mut rank = vec![0; ps.len()];
        order.iter().enumerate().for_each(|(k, i)| rank[*i as usize] = k as u32);
        let sorted: Vec<Vec2> = order.iter().map(|i| flat[*i as usize]).collect();
        let segs: Vec<[u32; 2]> = segs.iter().map(|s| s.map(|i| rank[i as usize])).collect();
        // The number here of a point of the cut: points added inside keep theirs.
        let back = |k: u32| order.get(k as usize).copied().unwrap_or(k);
        // The shared flat rebuild (regions.rs rebuild_flat), with the imprint's own rules: which triangles are the piece's
        // (`mine`), and where a point may go (clear of the sides, the loops' lines and every point by SNAP_FT). Points are
        // added only with `fatten`, where a triangle of the piece is thin.
        // A piece of many needn't be convex, and may have holes: the triangulation covers its points' hull, and only the
        // triangles inside it are its own.
        // A triangle of three points on one side of the outline has no area: the triangulation may make one from rounding.
        let mine = |t: &[u32; 3], at2d: &[Vec2]| -> bool {
            if u.sides.iter().any(|s| t.iter().all(|i| ps.get(back(*i) as usize).is_some_and(|p| p.on_side(*s)))) {
                return false;
            }
            let [a, b, c] = t.map(|i| at2d[i as usize]);
            !u.many || inside_sides(&[(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0], &sides)
        };
        if let Some(w) = &self.work {
            // Whether each triangle is inside asks all the sides.
            let n = ps.len() as f64;
            w.set(w.get() - n * (1.0 + sides.len() as f64 / 200.0));
            if !(w.get() > 0.0) {
                return self.refuse(TOO_MUCH.to_owned());
            }
        }
        let easing = self.easing.as_ref().map_or(0.0, |w| w.get());
        let clear_of = |q: &Vec2, xs: &[Vec2]| xs.iter().all(|x| hypot2(x[0] - q[0], x[1] - q[1]) >= SNAP_FT);
        let r = rebuild_flat(
            &sorted,
            &segs,
            self.what,
            &mut FlatFillOptions {
                keeps: Box::new(|q| inside_sides(q, &sides) && off_sides(*q, &sides) > 1e-9),
                clear: SNAP_FT,
                // A piece of many may hold a long stretch of a loop, and each shallow bend in it can need a point of its own.
                most: if u.many { 8.0 + (across.len() as f64 / 2.0).ceil() } else { 8.0 },
                grade: false,
                add: Some(fatten),
                mine: Some(Box::new(mine)),
                thin: None,
                free: Some(Box::new(|q, more| {
                    inside_sides(q, &sides) && off_sides(*q, &sides) >= SNAP_FT && across.iter().all(|(a, b, _)| seg_dist2(*q, flat[*a], flat[*b]) >= SNAP_FT) && clear_of(q, &flat) && clear_of(q, more)
                })),
                with_fixed: Some(true),
                work: self.easing.clone(),
            },
        )?;
        if let (Some(work), Some(left)) = (&self.work, &self.easing) {
            work.set(work.get() - (easing - left.get()));
        }
        let mut all = flat;
        all.extend(&r.points[ps.len()..]);
        let got: Vec<[u32; 3]> = r.tris.iter().map(|t| t.map(back)).collect();
        let fixed: HashSet<(u32, u32)> = r.fixed.unwrap_or_default().into_iter().map(|(a, b)| key_of(back(a), back(b))).collect();
        let thin: Vec<[u32; 3]> = got.iter().copied().filter(|t| sliver2(&all[t[0] as usize], &all[t[1] as usize], &all[t[2] as usize])).collect();
        // Points added inside, back on the piece (in_piece puts each on the triangle that held its place).
        let h = dot(&ps[0].p, &fr.n);
        let new: Vec<Corner> = all[ps.len()..].iter().map(|q| in_piece(&add(&add(&scale(&fr.e1, q[0]), &scale(&fr.e2, q[1])), &scale(&fr.n, h)))).collect();
        ps.extend(new.into_iter().map(|c| CutPoint { id: NONE, p: c.pos, c, on: None, of: -1 }));
        // The triangles must cover the piece, no more and no less.
        let mut area = 0.0;
        for t in &got {
            area += orient2(all[t[0] as usize], all[t[1] as usize], all[t[2] as usize]);
        }
        let from = sides[0][0];
        let whole = sides.iter().fold(0.0, |s, [a, b]| s + orient2(from, *a, *b));
        if !((area - whole).abs() <= 1e-9 * whole.abs()) || (!u.many && got.len() < u.tris.len()) {
            let middle = scale(&u.points.iter().fold([0.0; 3], |s, v| add(&s, self.pos(*v))), 1.0 / u.points.len() as f64);
            return self.refuse(format!("the face at {} couldn't be cut into triangles along the loops", at(&middle)));
        }
        Ok(Cut { ps, flat: all, sides, lines: across, tris: got, thin, fixed })
    }

    /// A corner to add on an edge of piece ui's outline so that thin triangle `t` of its cut needn't be: the edge's ends, the
    /// lower first, and how far along it. A thin triangle is there because a side the cut had to keep (a stretch of the
    /// outline or of a loop's line) found no better third corner. So, for each such side of t, the longest first: where the
    /// line square to the side, from its middle and on t's side of it, first meets the outline; or, where a corner is already
    /// within ROUTE_FT of that place, the point of that outline edge nearest either end of the side. A triangle on the side
    /// with its third corner there is about as high as the outline is far. None where a loop's line is met before the
    /// outline, or no such place is ROUTE_FT or more from the corners already on its edge.
    fn ease_for(&mut self, ui: usize, cut: &Cut, t: &[u32; 3]) -> Option<(u32, u32, f64)> {
        let Cut { flat, sides, ps, .. } = cut;
        let p2 = |i: u32| flat[i as usize];
        let side = |k: usize| -> f64 {
            let (a, b) = (p2(t[k]), p2(t[(k + 1) % 3]));
            hypot2(b[0] - a[0], b[1] - a[1])
        };
        let mut kept: Vec<usize> = (0..3).filter(|k| cut.fixed.contains(&key_of(t[*k], t[(k + 1) % 3]))).collect();
        kept.sort_by(|x, y| by_number(side(*y), side(*x)));
        for k0 in kept {
            let (ip, iq, ir) = (t[k0], t[(k0 + 1) % 3], t[(k0 + 2) % 3]);
            let (p, q, r) = (p2(ip), p2(iq), p2(ir));
            let mid = [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0];
            let l = side(k0);
            if !(l > 0.0) {
                continue;
            }
            let mut d = [-(q[1] - p[1]) / l, (q[0] - p[0]) / l];
            if d[0] * (r[0] - mid[0]) + d[1] * (r[1] - mid[1]) < 0.0 {
                d = [-d[0], -d[1]];
            }
            // Where the line from the middle along d meets segment a-b: how far along the line, and along the segment.
            let meet = |a: Vec2, b: Vec2| -> Option<(f64, f64)> {
                let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
                let den = d[0] * ey - d[1] * ex;
                if den.abs() < 1e-14 {
                    return None;
                }
                let s = ((a[0] - mid[0]) * ey - (a[1] - mid[1]) * ex) / den;
                let u = ((a[0] - mid[0]) * d[1] - (a[1] - mid[1]) * d[0]) / den;
                (s > 1e-9 && (0.0..=1.0).contains(&u)).then_some((s, u))
            };
            let mut best = f64::INFINITY;
            let mut hit: Option<(usize, f64)> = None;
            let (up, uq) = (ip as usize, iq as usize);
            for &(a, b, _) in &cut.lines {
                if (a == up && b == uq) || (a == uq && b == up) {
                    continue;
                }
                if let Some((s, _)) = meet(flat[a], flat[b]).filter(|x| x.0 < best) {
                    best = s;
                    hit = None;
                }
            }
            for (k, [a, b]) in sides.iter().enumerate() {
                let s = self.f.all[ui].sides[k];
                if ps[up].on_side(s) && ps[uq].on_side(s) {
                    continue;
                }
                if let Some((s, u)) = meet(*a, *b).filter(|x| x.0 < best) {
                    best = s;
                    hit = Some((k, u));
                }
            }
            let Some((hk, hu)) = hit else { continue };
            let on = self.f.all[ui].sides[hk];
            let [a, b] = on;
            let (lo, hi) = key_of(a, b);
            if self.dead.contains(&(lo, hi)) {
                continue;
            }
            let long = distance(self.pos(hi), self.pos(lo));
            let [a2, b2] = sides[hk];
            let (ex, ey) = (b2[0] - a2[0], b2[1] - a2[1]);
            let foot = |x: Vec2| ((x[0] - a2[0]) * ex + (x[1] - a2[1]) * ey) / (ex * ex + ey * ey);
            // A side with one end on that edge makes a wedge with it: the place across from the side's other end leaves the
            // wedge's triangle highest, so it is tried first.
            let mut places: Vec<f64> = [ip, iq].into_iter().filter(|i| !ps[*i as usize].on_side(on)).map(|i| foot(p2(i))).collect();
            let first = if places.len() == 1 { 1 } else { 0 };
            places.insert(first, hu);
            for u in places {
                let tt = if a < b { u } else { 1.0 - u };
                if !(tt * long >= ROUTE_FT && (1.0 - tt) * long >= ROUTE_FT) {
                    continue;
                }
                if self.edge_nodes.get(&(lo, hi)).into_iter().flatten().any(|x| (self.nodes[*x].t - tt).abs() * long < ROUTE_FT) {
                    continue;
                }
                // Not on a stretch of the edge a loop runs along: a corner there would split one of the loop's own edges.
                if self.runs.get(&(lo, hi)).into_iter().flatten().any(|r| tt > r.t0 - 1e-12 && tt < r.t1 + 1e-12) {
                    continue;
                }
                // Not where a piece on that edge is narrow (near the tip of a thin triangle, say): a corner there would be
                // close to the piece's other edges, and leave it a sliver of its own.
                let p = lerp(self.pos(lo), self.pos(hi), tt);
                let narrow = self.units_at_edge(lo, hi).into_iter().any(|o| {
                    self.f.all[o].sides.iter().any(|[x, y]| key_of(*x, *y) != (lo, hi) && distance(&on_segment(&p, self.pos(*x), self.pos(*y)), &p) < EASE_CLEAR_FT)
                });
                if !narrow {
                    return Some((lo, hi, tt));
                }
            }
        }
        None
    }

    /// The touched pieces cut into triangles, each once: over their corners and the loops', nothing added.
    ///
    /// With `ease`, the way it was before a thin triangle was judged by its face (imprint_loops says when it is still taken):
    /// where a cut leaves a thin triangle, a corner is added on an edge across from it (the pieces on both sides of that edge
    /// are then cut again with it), or failing that points inside the piece; and so on until nothing is thin or nothing more
    /// helps.
    fn cut_all(&mut self, touched: &BTreeSet<usize>, ease: bool) -> Result<BTreeMap<usize, Cut>, Stop> {
        let mut cuts: BTreeMap<usize, Cut> = BTreeMap::new();
        // A piece of many triangles gets points inside from the first: it has room for them, and a corner added on its outline
        // would cut up the piece across that edge for a thin triangle that a point inside clears.
        let mut fattened: HashSet<usize> = touched.iter().copied().filter(|ui| ease && self.f.all[*ui].many).collect();
        let mut dirty = touched.clone();
        let mut round = 0;
        while !dirty.is_empty() {
            for &ui in &dirty {
                cuts.insert(ui, self.cut_unit(ui, fattened.contains(&ui))?);
            }
            // Past the last round nothing more is added: every piece is cut with every corner on its edges, and what is still
            // thin is judged as it is.
            if !ease || round >= EASE_ROUNDS || self.easing.as_ref().is_some_and(|w| !(w.get() > 0.0)) {
                break;
            }
            let mut again: BTreeSet<usize> = BTreeSet::new();
            for (&ui, cut) in &cuts {
                if cut.thin.is_empty() || again.contains(&ui) {
                    continue;
                }
                // One corner a round for each piece: a corner added for one thin triangle often serves those beside it, and the
                // fewer are added along an edge the less the piece on its other side is cut up.
                let mut eased = false;
                for t in &cut.thin {
                    let Some((lo, hi, tt)) = self.ease_for(ui, cut, t) else { continue };
                    let p = lerp(self.pos(lo), self.pos(hi), tt);
                    self.nodes.push(LoopNode { spot: Spot::E(lo, hi), t: tt, pos: p, of: -1, id: (self.m.pos.len() + self.added.len()) as u32 });
                    self.added.push(p);
                    let mut l = self.edge_nodes.get(&(lo, hi)).cloned().unwrap_or_default();
                    l.push(self.nodes.len() - 1);
                    l.sort_by(|x, y| by_number(self.nodes[*x].t, self.nodes[*y].t));
                    self.edge_nodes.set((lo, hi), l);
                    again.extend(self.units_at_edge(lo, hi));
                    eased = true;
                    break;
                }
                if !eased && fattened.insert(ui) {
                    again.insert(ui);
                }
            }
            dirty = again;
            round += 1;
        }
        Ok(cuts)
    }

    /// The mesh with these pieces cut, each side of the loops a face of its own, and the indexes of the triangles made.
    fn put_together(&mut self, cuts: BTreeMap<usize, Cut>, seqs: &[Vec<usize>], givens: &[Vec<usize>]) -> Result<(Imprinted, Vec<u32>), Stop> {
        let m = self.m;
        let nv = m.pos.len() as u32;
        let mut out_pos: Vec<Vec3> = m.pos.clone();
        out_pos.extend(&self.added);
        let mut tris: Vec<MeshTri> = m.tris.clone();
        let mut from: Vec<u32> = (0..m.tris.len() as u32).collect();
        // The triangles made, by their indexes in `tris`, each with its piece.
        let mut made: Vec<(u32, usize)> = vec![];
        let mut edges_made: HashSet<(u32, u32)> = HashSet::new();
        let mut gone: BTreeSet<u32> = BTreeSet::new();
        for (ui, mut cut) in cuts {
            let u = &self.f.all[ui];
            let first = &m.tris[u.tris[0] as usize];
            for x in &mut cut.ps {
                if x.id == NONE {
                    x.id = out_pos.len() as u32;
                    out_pos.push(x.p);
                }
            }
            for &i in &u.tris {
                if let Some(j) = m.tris[i as usize].quad_of.filter(|j| !u.tris.contains(j)) {
                    if let Some(t) = tris.get_mut(j as usize).filter(|t| t.quad_of == Some(i)) {
                        t.quad_of = None;
                    }
                }
            }
            for (x, t) in cut.tris.iter().enumerate() {
                // Counter-clockwise from outside, stored clockwise.
                let [a, b, c] = [t[0], t[2], t[1]].map(|i| &cut.ps[i as usize]);
                let v = [a.id, b.id, c.id];
                let t = MeshTri { v, c: [a.c.clone(), b.c.clone(), c.c.clone()], attr: first.attr.clone(), face: NEW_FACE, group: first.group, quad_of: None };
                if let Some(&i) = u.tris.get(x) {
                    tris[i as usize] = t;
                    made.push((i, ui));
                } else {
                    made.push((tris.len() as u32, ui));
                    tris.push(t);
                    from.push(u.tris[0]);
                }
                for k in 0..3 {
                    edges_made.insert(key_of(v[k], v[(k + 1) % 3]));
                }
            }
            // A piece cut into fewer triangles than it had: the rest of its places are emptied.
            gone.extend(u.tris.iter().skip(cut.tris.len()));
        }
        if !gone.is_empty() {
            // The emptied places take triangles made and put at the end, while there are any: then no other triangle changes its
            // index, and every triangle of a piece not cut stays the same entry (a quad's half holds its other half's index).
            let mut moved: HashMap<u32, u32> = HashMap::new();
            for h in gone.clone() {
                if tris.len() <= m.tris.len() {
                    break;
                }
                moved.insert(tris.len() as u32 - 1, h);
                tris.swap_remove(h as usize);
                from.swap_remove(h as usize);
                gone.remove(&h);
            }
            for (i, _) in &mut made {
                *i = moved.get(i).copied().unwrap_or(*i);
            }
        }
        if !gone.is_empty() {
            let mut index: Vec<Option<u32>> = vec![];
            let mut kept = 0;
            for i in 0..tris.len() as u32 {
                index.push((!gone.contains(&i)).then_some(kept));
                kept += index[i as usize].is_some() as u32;
            }
            let mut i = 0;
            tris.retain(|_| {
                i += 1;
                index[i - 1].is_some()
            });
            i = 0;
            from.retain(|_| {
                i += 1;
                index[i - 1].is_some()
            });
            for t in &mut tris {
                t.quad_of = t.quad_of.and_then(|q| index.get(q as usize).copied().flatten());
            }
            made = made.iter().filter_map(|(i, ui)| Some((index[*i as usize]?, *ui))).collect();
        }

        // Every step of every loop is an edge of the new mesh.
        let out: Vec<Vec<u32>> = seqs.iter().map(|s| s.iter().map(|x| self.nodes[*x].id).collect()).collect();
        for (li, l) in out.iter().enumerate() {
            for (i, &a) in l.iter().enumerate() {
                let b = l[(i + 1) % l.len()];
                let kept = a < nv && b < nv && !self.units_at_edge(a, b).is_empty() && !self.edge_nodes.has(&key_of(a, b));
                if a == b || !(kept || edges_made.contains(&key_of(a, b))) {
                    return self.refuse(format!("{} couldn't be made edges of the mesh at {}", self.name(li as i32), at(&out_pos[a as usize])));
                }
            }
        }
        let mut mesh = HullMesh { pos: out_pos, tris };
        name_faces(&mut mesh, &made, &out);
        let points = givens.iter().map(|g| g.iter().map(|x| self.nodes[*x].id).collect()).collect();
        Ok((Imprinted { mesh, loops: out, points, from }, made.into_iter().map(|x| x.0).collect()))
    }

    /// The thin triangles among those `made` and kept, each judged by the flat face it lies in (hull/thin.rs). Triangles passed
    /// through as they were are not judged, so a mesh with slivers elsewhere can still be imprinted; nor are those the caller
    /// removes. A sliver at fault comes from where the loop's line meets the faces, and as a rule no one change to the loop is
    /// known to clear it, so none is suggested; the exception is a cut across the tip of a narrow face (below), where every such
    /// tip is named. `strict`: a thin triangle that is no fault is refused too.
    fn judge(&self, done: &Imprinted, made: &[u32], removed: &JsSet<u32>, strict: bool) -> Judged {
        let what = self.what;
        let mut first: Option<String> = None;
        let mut first_tip: Option<String> = None;
        let mut tips_left: Vec<u32> = vec![];
        let mut flat: Option<FlatFaces<'_>> = None;
        let mut sound_all = true;
        for &i in made {
            if removed.has(&i) {
                continue;
            }
            let v = &done.mesh.tris[i as usize].v;
            let [a, b, c] = v.map(|k| done.mesh.pos[k as usize]);
            let longest = longest3(distance(&b, &a), distance(&c, &b), distance(&a, &c));
            let h = if longest > 0.0 { len(&cross(&sub(&b, &a), &sub(&c, &a))) / longest } else { 0.0 };
            if !tri_collapsed(&[a, b, c]) && !is_sliver(h, longest) {
                continue;
            }
            let sound = flat.get_or_insert_with(|| FlatFaces::without(&done.mesh, &|i| removed.has(&i))).fault(i).is_none();
            if sound && !strict {
                continue;
            }
            sound_all &= sound;
            let mid = scale(&add(&add(&a, &b), &c), 1.0 / 3.0);
            let sliver = || format!("{what}: {} would leave a sliver at {}, a triangle {} mm high, too thin to keep", if self.many { "the loops" } else { "the loop" }, at(&mid), to_fixed(h * 304.8, 1));
            first.get_or_insert_with(sliver);
            let Some(tip) = v.iter().find(|k| self.tips.contains_key(k)).copied().or_else(|| v.iter().find_map(|k| self.tip_of_id.get(k).copied())) else { continue };
            first_tip.get_or_insert_with(sliver);
            if !tips_left.contains(&tip) {
                tips_left.push(tip);
            }
        }
        if let (Some(first_tip), [one, more @ ..]) = (first_tip, &tips_left[..]) {
            // Across the tip of a narrow face there are two ways out, and both are known to work: far enough from the corner that
            // the face is wide enough to cut, or near enough that the loop is taken through the corner.
            let n = self.tips[one];
            let cm = to_js_string((n.need * 1.05 * 30.48).ceil());
            let s = if more.len() > 1 { "s" } else { "" };
            let rest = if more.is_empty() {
                String::new()
            } else {
                format!("; and across {} more narrow tip{s} the same way, at the corner{s} at {}", more.len(), more.iter().map(|k| at(self.pos(*k))).collect::<Vec<_>>().join(", "))
            };
            let said = SohError::new(format!(
                "{first_tip}: {} cuts across the narrow tip of a face there, {} from its corner at {}; move it to cross {cm} cm or more from that corner, or to pass within {ROUTE_TEXT} of it{rest}",
                self.name(n.of),
                metres(n.from, None),
                at(self.pos(*one))
            ));
            let tips = tips_left.iter().map(|k| (*k, self.tips[k])).map(|(corner, t)| NarrowTip { corner, loop_: t.of as u32, side: t.side as f64, from: t.from, need: t.need }).collect();
            return Judged { refusal: Some(Caught::Tip { said, tips }.into()), sound: sound_all };
        }
        Judged { refusal: first.map(|f| SohError::new(f).into()), sound: sound_all }
    }
}

/// What `Imprint::judge` finds.
struct Judged {
    refusal: Option<Stop>,
    /// Whether no thin triangle is at fault.
    sound: bool,
}

/// What of each face the loops cut or touched is one face again: a new number for each stretch of it that no loop parts, where
/// it is flat. Loose triangles that were cut as one flat piece are a face for each such stretch too: one outline. What isn't
/// flat stays loose triangles. A face no loop came to keeps its number.
fn name_faces(mesh: &mut HullMesh, made: &[(u32, usize)], loops: &[Vec<u32>]) {
    let lines: HashSet<(u32, u32)> = loops.iter().flat_map(|l| (0..l.len()).map(|i| key_of(l[i], l[(i + 1) % l.len()]))).collect();
    let next = neighbors(mesh);
    let piece_of: HashMap<u32, usize> = made.iter().copied().collect();
    let line = |i: u32, k: usize| {
        let v = mesh.tris[i as usize].v;
        lines.contains(&key_of(v[k], v[(k + 1) % 3]))
    };
    let group = |i: u32| mesh.tris[i as usize].group;
    // A loop along a hidden line parts a face too, with none of its triangles cut.
    let mut groups: HashSet<u32> = made.iter().map(|x| group(x.0)).collect();
    groups.extend((0..mesh.tris.len() as u32).filter(|i| group(*i) != NO_GROUP && (0..3).any(|k| line(*i, k) && next.across(*i, k).is_some_and(|j| group(j) == group(*i)))).map(group));
    groups.remove(&NO_GROUP);
    // Loose triangles go by the piece they were cut from.
    let ours: Vec<u32> = (0..mesh.tris.len() as u32).filter(|i| groups.contains(&group(*i)) || piece_of.contains_key(i)).collect();
    let one = |i: u32, k: usize, j: u32| !line(i, k) && group(i) == group(j) && (group(i) != NO_GROUP || piece_of.get(&i) == piece_of.get(&j));
    let uses = edge_uses(mesh);
    let names: Vec<(Vec<u32>, u32)> = areas_of(&next, &ours, &one).into_iter().map(|a| {
        let name = if a.len() > 1 && flat_face(mesh, &uses, &a) { new_group() } else { NO_GROUP };
        (a, name)
    }).collect();
    for (area, name) in names {
        area.iter().for_each(|i| mesh.tris[*i as usize].group = name);
    }
}

/// The plane a side of a loop is traced along.
struct SidePlane<'t> {
    n: Vec3,
    pa: Vec3,
    a: Spot,
    b: Spot,
    taken: &'t HashSet<u32>,
    seen: HashMap<u32, (f64, f64)>,
}

impl SidePlane<'_> {
    /// Corner v's height over the plane, and its side of it: 0 within ROUTE_FT, where the loop goes through the corner. Not so
    /// for a corner this loop has been taken through already (`taken`; the side before this one, ending just past the corner,
    /// say): going through it again would be the loop meeting itself, so it is on whichever side of the plane it is, and this
    /// side crosses the edges beside it.
    fn band(&mut self, v: u32, p: &Vec3) -> (f64, f64) {
        *self.seen.entry(v).or_insert_with(|| {
            let d = dot(&sub(p, &self.pa), &self.n);
            let again = self.taken.contains(&v) && self.a != Spot::V(v) && self.b != Spot::V(v);
            let g = if d > ROUTE_FT {
                1.0
            } else if d < -ROUTE_FT {
                -1.0
            } else if again && d.abs() > FUZZ {
                js_sign(d)
            } else {
                0.0
            };
            (d, g)
        })
    }
}

/// Imprints `loops`, each a closed loop of points found on `m` (at least 3), as edges of the mesh, all in one call.
///
/// Pieces. The mesh is taken in flat pieces with their holes (Pieces): a face, or an area of it between hidden lines; loose
/// triangles in one plane with the same attributes and one field of corner data; else a quad or a triangle by itself. So a
/// loop across a face crosses its outline only, whatever the face's cut.
///
/// Tracing. Each point is placed by the snap rule on the mesh as given: within SNAP_FT of a corner of its piece it is that
/// corner; within SNAP_FT of one of its edges it moves onto the edge; otherwise it stays where it is, inside the piece. Each
/// side of a loop, from one point to the next, follows the line where the surface meets the plane through both points that
/// holds their mean normal (normal_at), piece by piece from the first point to the second. Where that line crosses an edge
/// the loop gets a corner there, worked out once from the edge's welded ends. Two rules keep the line clear of corners of the
/// mesh, and neither moves a corner of a loop more than ROUTE_FT:
/// - a corner of the mesh within ROUTE_FT of the plane, on a piece the line reaches, is on the line: the loop goes through it
///   and crosses none of the edges beside it (unless the loop has been through that corner already);
/// - where the line cuts across the tip of a narrow face and would cut off a sliver, its crossings there move out along their
///   edges until the piece cut off is no sliver.
///
/// Nothing is cut until every side of every loop is traced.
///
/// Cutting. Each piece the loops touch is cut into triangles once: its outline and holes with the loops' corners on their
/// sides, the loops' points inside it, and each step of a loop across it kept as an edge. Nothing is added: a thin triangle
/// inside a flat face is no fault (hull/thin.rs). Only where one is at fault is the piece cut the way it was before that rule:
/// a corner is added on an edge of the piece across from the thin triangle, and the pieces on both sides of that edge are cut
/// again with it; failing that, points are added inside the piece (a piece of many triangles gets those first). The corners
/// inside a piece, which only its own triangles used, are gone from the new triangles (they stay in `pos`, unused). Triangles
/// of pieces not cut are the same entries as in `m`, but for the group of a face the loops part, and no corner of `m` moves, so
/// the surface keeps its shape exactly. A new corner takes its UV, normal and trailer from its own piece: on an edge, each
/// piece mixes its own two corners there, so nothing is mixed across a seam; inside, from the triangle of `m` that holds the
/// point, so the shading there is what it was.
///
/// Faces. What is left of a face the loops cut or touch, or run through along a hidden line, is one face on each side of them,
/// each with a new group; so is each flat piece of loose triangles that was cut.
///
/// `opts.nearly_flat` names triangles that may join a flat region though they lie a little off its plane (the triangles at a
/// union's seam, which its repair may have bent by under SNAP_FT). Such a region is flat only to that tolerance: cut again
/// from its outline, its surface inside moves by under the tolerance, and a new point in it is put on the triangle that held
/// its place.
///
/// Returns the new mesh, each loop as its welded corner ids in order (not repeating the first), and where each triangle came
/// from (Imprinted). Refused (`what` begins the refusal) where two points are under SNAP_FT apart; where a loop crosses,
/// touches or comes within SNAP_FT of itself or another; where two loops would both be taken through one corner; where a side
/// runs off an open edge; and where a triangle made and kept (opts.removed) would still be a sliver or collapsed. The sliver
/// refusal says where and how thin; it suggests a change only for cuts across narrow faces' tips, where the two ways out are
/// known: then it is a Caught::Tip naming every such tip.
pub fn imprint_loops(m: &HullMesh, loops: &[Vec<SurfacePoint>], what: &str, opts: Option<&ImprintOptions<'_>>) -> Result<Imprinted, Stop> {
    struct Given {
        p: Vec3,
        n: Vec3,
    }
    let mut pts: Vec<Vec<Given>> = vec![];
    for (li, l) in loops.iter().enumerate() {
        if l.len() < 3 {
            return Err(SohError::new(format!("{what}: loop {} needs at least 3 points, got {}", li + 1, l.len())).into());
        }
        let mut given = vec![];
        for (k, s) in l.iter().enumerate() {
            let t = check_point(m, s, what, &format!("point {} of loop {}", k + 1, li + 1))?;
            given.push(Given { p: place(m, t, &s.w), n: normal_at(m, s)? });
        }
        pts.push(given);
    }
    // No two points under SNAP_FT apart: they would be the same corner.
    let all: Vec<(Vec3, usize)> = pts.iter().enumerate().flat_map(|(li, l)| l.iter().map(move |x| (x.p, li))).collect();
    for (i, (p, a)) in all.iter().enumerate() {
        for (q, b) in &all[i + 1..] {
            if distance(p, q) >= SNAP_FT {
                continue;
            }
            let snap = snap_text();
            return Err(SohError::new(if a == b {
                format!("{what}: two points of loop {} are under {snap} apart, at {}; move them apart or drop one", a + 1, at(p))
            } else {
                format!("{what}: loops {} and {} have points under {snap} apart, at {}; move them apart so the loops don't meet", a + 1, b + 1, at(p))
            })
            .into());
        }
    }

    // The mesh as given, in flat pieces, and which pieces are on each edge and round each corner. A face's pieces are made when
    // the trace first comes to one of its triangles, and listed then.
    let nearly_flat = opts.and_then(|o| o.nearly_flat.as_ref()).map(|f| RegionOptionsNearlyFlat { of: Box::new(|i| (f.of)(i)), plane: f.plane });
    let f = Pieces::new(m, &RegionOptions { nearly_flat, ..RegionOptions::default() });
    let mut w = Imprint {
        m,
        what,
        many: pts.len() > 1,
        around: Around::of(m),
        f,
        listed: 0,
        v_units: HashMap::new(),
        e_units: HashMap::new(),
        dead: HashSet::new(),
        frames: HashMap::new(),
        nodes: vec![],
        tips: HashMap::new(),
        tip_nodes: HashMap::new(),
        edge_nodes: JsMap::new(),
        inner: JsMap::new(),
        lines: JsMap::new(),
        runs: JsMap::new(),
        checked: HashSet::new(),
        held_tris: HashMap::new(),
        added: vec![],
        tip_of_id: HashMap::new(),
        work: opts.and_then(|o| o.thin.as_ref()).and_then(|t| t.work.clone()),
        easing: None,
    };
    w.easing = w.work.as_ref().map(|_| Rc::new(Cell::new(EASE_WORK)));
    let nv = m.pos.len() as u32;

    // Every side of every loop, traced on the mesh as given.
    let mut seqs: Vec<Vec<usize>> = vec![];
    let mut givens: Vec<Vec<usize>> = vec![];
    let mut hops: Vec<Hop> = vec![];
    for (n, l) in pts.iter().enumerate() {
        let li = n as i32;
        let mut given: Vec<usize> = vec![];
        for (k, x) in l.iter().enumerate() {
            let node = w.resolve(&loops[n][k], &x.p, li, k)?;
            w.nodes.push(node);
            given.push(w.nodes.len() - 1);
        }
        let mut seq = vec![given[0]];
        // The corners of the mesh this loop has been taken through so far.
        let mut taken: HashSet<u32> = HashSet::new();
        for i in 0..l.len() {
            let j = (i + 1) % l.len();
            let (a, b) = (given[i], given[j]);
            if matches!(w.nodes[a].spot, Spot::V(_)) && w.nodes[a].spot == w.nodes[b].spot {
                return w.refuse(format!("points {} and {} of loop {} are both within {} of the corner at {}; move one of them further from it", i + 1, j + 1, li + 1, snap_text(), at(&w.nodes[a].pos)));
            }
            for h in w.trace(a, b, &add(&l[i].n, &l[j].n), li, &taken, i)? {
                hops.push(h);
                if h.b != given[0] {
                    seq.push(h.b);
                }
                if let Spot::V(v) = w.nodes[h.b].spot {
                    taken.insert(v);
                }
            }
        }
        givens.push(given);
        seqs.push(seq);
    }

    // The loops' corners: ids, and where each is (a corner of the mesh, on an edge, inside a piece).
    let mut visited: HashMap<u32, i32> = HashMap::new();
    for &i in seqs.iter().flatten() {
        let x = w.nodes[i];
        if let Spot::V(v) = x.spot {
            if let Some(&o) = visited.get(&v) {
                return w.refuse(if o == x.of {
                    format!("{} meets itself at the corner at {}", w.name(o), at(&x.pos))
                } else {
                    format!(
                        "loops {} and {} both pass within {ROUTE_TEXT} of the corner at {}, and each would be taken through it; move one of them {ROUTE_MORE_TEXT} or more from that corner",
                        o.min(x.of) + 1,
                        o.max(x.of) + 1,
                        at(&x.pos)
                    )
                });
            }
            visited.insert(v, x.of);
            w.nodes[i].id = v;
            continue;
        }
        let id = nv + w.added.len() as u32;
        w.nodes[i].id = id;
        w.added.push(x.pos);
        if let Some(tip) = w.tip_nodes.get(&i) {
            w.tip_of_id.insert(id, *tip);
        }
        match x.spot {
            Spot::E(lo, hi) => w.edge_nodes.get_or_set((lo, hi), Vec::new).push(i),
            Spot::I(u) => w.inner.get_or_set(u, Vec::new).push(i),
            Spot::V(_) => {}
        }
    }
    // Each step either runs along an edge of the mesh or is a line across a piece that the piece's triangles must keep.
    for h in &hops {
        let sides = &w.f.all[h.u].sides;
        let on = |i: usize, [a, b]: [u32; 2]| match w.nodes[i].spot {
            Spot::I(_) => false,
            Spot::E(lo, hi) => key_of(a, b) == (lo, hi),
            Spot::V(v) => a == v || b == v,
        };
        let Some(&[a, b]) = sides.iter().find(|s| on(h.a, **s) && on(h.b, **s)) else {
            w.lines.get_or_set(h.u, Vec::new).push(*h);
            continue;
        };
        let key = key_of(a, b);
        let t_on = |i: usize| match w.nodes[i].spot {
            Spot::E(..) => w.nodes[i].t,
            Spot::V(v) if v == key.0 => 0.0,
            _ => 1.0,
        };
        let (ta, tb) = (t_on(h.a), t_on(h.b));
        let run = Run { t0: js_min(ta, tb), t1: js_max(ta, tb), of: w.nodes[h.a].of };
        w.runs.get_or_set(key, Vec::new).push(run);
    }
    // Along each edge: no two corners under SNAP_FT apart, no stretch of a loop running through another's corner or along
    // another stretch.
    let keys: Vec<(u32, u32)> = w.edge_nodes.keys().copied().collect();
    for key in keys {
        let mut l = w.edge_nodes.get(&key).cloned().unwrap_or_default();
        let first = w.nodes[l[0]];
        if w.dead.contains(&key) {
            return w.refuse(format!("{} meets a triangle with no area at {}; keep the loop off it", w.name(first.of), at(&first.pos)));
        }
        l.sort_by(|x, y| by_number(w.nodes[*x].t, w.nodes[*y].t));
        for e in l.windows(2) {
            let (a, b) = (&w.nodes[e[0]], &w.nodes[e[1]]);
            if distance(&b.pos, &a.pos) < SNAP_FT {
                return w.near_at(a.of, b.of, &a.pos);
            }
        }
        w.edge_nodes.set(key, l);
    }
    for (key, rs) in w.runs.iter() {
        for r in rs {
            for x in w.edge_nodes.get(key).into_iter().flatten() {
                let x = &w.nodes[*x];
                if x.t > r.t0 + 1e-12 && x.t < r.t1 - 1e-12 {
                    return w.cross_at(r.of, x.of, &x.pos);
                }
            }
        }
        for (i, a) in rs.iter().enumerate() {
            for b in &rs[i + 1..] {
                let (from, to) = (js_max(a.t0, b.t0), js_min(a.t1, b.t1));
                if !(from >= to - 1e-12) {
                    return w.near_at(a.of, b.of, &lerp(w.pos(key.0), w.pos(key.1), (from + to) / 2.0));
                }
            }
        }
    }

    // The pieces to cut: those with a loop's corner on an edge or inside, or a loop's line across them.
    let mut touched: BTreeSet<usize> = w.lines.keys().chain(w.inner.keys()).copied().collect();
    let keys: Vec<(u32, u32)> = w.edge_nodes.keys().copied().collect();
    for (lo, hi) in keys {
        touched.extend(w.units_at_edge(lo, hi));
    }

    // Thin triangles inside a flat face are no fault (hull/thin.rs), so the pieces are cut over their corners alone, and that is
    // what is given back wherever it is sound. The old way, which adds corners and points until nothing is thin, is tried where
    // it isn't: a thin triangle at fault may be one a point clears. It is tried too for a caller that has other ways to go
    // (opts.thin, not on): what the old way refused is refused there, so such a caller still takes the way it took before.
    let ways = opts.and_then(|o| o.thin.as_ref());
    let strict = ways.is_some_and(|w| !w.on);
    let removed_of = |r: &Imprinted| opts.and_then(|o| o.removed.as_ref()).map(|f| f(r)).unwrap_or_default();
    let cuts = w.cut_all(&touched, false)?;
    let (plain, made) = w.put_together(cuts, &seqs, &givens)?;
    let first = w.judge(&plain, &made, &removed_of(&plain), strict);
    if first.refusal.is_none() {
        return Ok(plain);
    }
    let cuts = w.cut_all(&touched, true)?;
    let (eased, made) = w.put_together(cuts, &seqs, &givens)?;
    let second = w.judge(&eased, &made, &removed_of(&eased), strict);
    match second.refusal {
        None if first.sound => {
            // The caller keeps what `removed` said last.
            removed_of(&plain);
            Ok(plain)
        }
        None => Ok(eased),
        Some(e) => {
            if let Some(ways) = ways.filter(|_| first.sound || second.sound) {
                ways.lets();
            }
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::recut::tests::mesh;

    /// Whether every edge two triangles don't share is on the square from 0 to `side`.
    fn closed_but_for(m: &HullMesh, side: f64) -> bool {
        let rim = |v: u32, k: usize, x: f64| m.pos[v as usize][k] == x;
        edge_uses(m).iter().filter(|(_, u)| u.len() != 2).all(|((a, b), _)| (0..2).any(|k| [0.0, side].iter().any(|x| rim(*a, k, *x) && rim(*b, k, *x))))
    }

    fn count(m: &HullMesh) -> usize {
        m.tris.iter().map(|t| t.group).collect::<HashSet<_>>().len()
    }

    fn area(m: &HullMesh, tris: impl Iterator<Item = u32>) -> f64 {
        tris.map(|i| corners(m, i)).map(|[a, b, c]| len(&cross(&sub(&b, &a), &sub(&c, &a))) / 2.0).sum()
    }

    /// A point of the mesh by its place, on a triangle that holds it.
    fn on(m: &HullMesh, x: f64, y: f64) -> SurfacePoint {
        let weights = |i: u32| {
            let [a, b, c] = corners(m, i).map(|p| [p[0], p[1]]);
            let all = orient2(a, b, c);
            [orient2(b, c, [x, y]) / all, orient2(c, a, [x, y]) / all, orient2(a, b, [x, y]) / all]
        };
        (0..m.tris.len() as u32).map(|tri| SurfacePoint { tri, w: weights(tri) }).find(|s| s.w.iter().all(|w| *w >= 0.0)).unwrap()
    }

    /// A plate 12 by 12 with a window 4 by 4 in its middle, as one face of eight triangles.
    fn window() -> HullMesh {
        let pos = [[0.0, 0.0, 0.0], [12.0, 0.0, 0.0], [12.0, 12.0, 0.0], [0.0, 12.0, 0.0], [4.0, 4.0, 0.0], [8.0, 4.0, 0.0], [8.0, 8.0, 0.0], [4.0, 8.0, 0.0]];
        mesh(&pos, &[[0, 4, 5], [0, 5, 1], [1, 5, 6], [1, 6, 2], [2, 6, 7], [2, 7, 3], [3, 7, 4], [3, 4, 0]], |_, p| [p[0] / 12.0, p[1] / 12.0])
    }

    #[test]
    fn a_loop_round_a_window_leaves_two_faces_and_adds_no_point() {
        let m = window();
        let round = [[2.0, 2.0], [10.0, 2.0], [10.0, 10.0], [2.0, 10.0]].map(|[x, y]| on(&m, x, y)).to_vec();
        let r = imprint_loops(&m, &[round], "test", None).ok().unwrap();
        // The loop's four corners alone: it crosses no line of the old cut.
        assert_eq!((r.loops[0].len(), r.mesh.pos.len()), (4, 12));
        // Two rings of eight corners, each with a hole.
        assert_eq!((r.mesh.tris.len(), count(&r.mesh)), (16, 2));
        let inner = r.mesh.tris.iter().find(|t| t.v.iter().all(|v| (4..12).contains(v))).unwrap().group;
        let of = |g: u32| (0..16).filter(|i| r.mesh.tris[*i as usize].group == g).collect::<Vec<u32>>();
        assert!((area(&r.mesh, of(inner).into_iter()) - 48.0).abs() < 1e-9);
        assert!((area(&r.mesh, 0..16) - 128.0).abs() < 1e-9);
    }

    #[test]
    fn a_loop_gets_a_corner_where_it_meets_a_hidden_line() {
        // One face 4 by 4 whose picture jumps at x = 2.
        let m = crate::build::hull::recut::tests::halves();
        let round = [[1.0, 1.0], [3.0, 1.0], [3.0, 3.0], [1.0, 3.0]].map(|[x, y]| on(&m, x, y)).to_vec();
        let r = imprint_loops(&m, &[round], "test", None).ok().unwrap();
        assert_eq!((r.loops[0].len(), r.points[0].len(), count(&r.mesh)), (6, 4, 2));
        assert!(closed_but_for(&r.mesh, 4.0));
        for t in &r.mesh.tris {
            let right = t.v.iter().any(|v| r.mesh.pos[*v as usize][0] > 2.001);
            for (v, c) in t.v.iter().zip(&t.c) {
                let p = r.mesh.pos[*v as usize];
                assert!((c.uv[0] - p[0] / 4.0 - if right { 0.5 } else { 0.0 }).abs() < 1e-6 && (c.uv[1] - p[1] / 4.0).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn a_thin_triangle_inside_a_flat_face_gets_no_corner_to_clear_it() {
        // Along the side of a plate 40 ft long, 2 cm from it, with a bend of 1.5 mm: between the bend and the side the best cut
        // has a triangle that high. A corner on the plate's side cleared it once, and cut up whatever is across that side.
        let pos = [[0.0, 0.0, 0.0], [40.0, 0.0, 0.0], [40.0, 40.0, 0.0], [0.0, 40.0, 0.0]];
        let m = mesh(&pos, &[[0, 3, 2], [0, 2, 1]], |_, p| [p[0] / 40.0, p[1] / 40.0]);
        let round = [[10.0, 0.066], [19.0, 0.066], [20.0, 0.071], [21.0, 0.066], [30.0, 0.066], [30.0, 20.0], [10.0, 20.0]].map(|[x, y]| on(&m, x, y)).to_vec();
        let r = imprint_loops(&m, &[round], "test", None).ok().unwrap();
        assert!((0..r.mesh.tris.len() as u32).any(|i| crate::build::hull::thin::is_thin(&corners(&r.mesh, i))));
        assert_eq!((r.mesh.pos.len(), r.mesh.tris.len(), count(&r.mesh)), (11, 16, 2));
        assert!(closed_but_for(&r.mesh, 40.0));
    }
}
