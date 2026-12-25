// SPDX-License-Identifier: MIT
//! Decimation: fewer triangles for nearly the same shape, by half-edge collapse. One point of an edge merges into the
//! other, which stays where it is, so no point ever moves and every corner written is one the mesh already held. The
//! order is Garland and Heckbert's quadric error ("Surface simplification using quadric error metrics", SIGGRAPH 1997)
//! taken at the kept point; what may collapse is ruled by the kind of point (free, on a feature line, a corner of
//! feature lines, locked), as Hoppe's progressive meshes (1996) and meshoptimizer's simplifier class points, and by the
//! usual checks on the triangles a collapse moves (the link condition of Dey, Edelsbrunner, Guha and Nekhayev 1999,
//! fold-over, slivers, and crossing the rest of the part). The error bound is the usual error-controlled reduction:
//! each triangle stands for the points taken out that lie nearest it, and a collapse that would leave one of them too
//! far is not made (Klein, Liebich and Strasser, "Mesh reduction with error control", 1996; Cohen and others,
//! "Simplification envelopes", 1996). Ideas from those, no code. Nothing here is the game's: it has no decimation.
//! Units are feet.

// `!(a > b)` is as the original has it: true for a NaN.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::build::hull::bevel::select::bend_deg;
use crate::build::hull::kernel::{Corner, HullMesh, MeshTri, NEW_FACE, NO_GROUP, Tri, TriGrid, closest_on_tri, edge_uses, mesh_faces, new_group, to_mesh, triangles_meet};
use crate::checks::diagnostics_shape::is_sliver;
use crate::checks::triangle_budget::triangles as triangles_text;
use crate::format::errors::SohError;
use crate::geometry::normals::{SMOOTH_CREASE_DEG, fallback_min_dot};
use crate::geometry::rasterise::{FUZZ, fuzzy_eq, tri_collapsed, tri_normal};
use crate::js::jsmath::{cos, tan};
use crate::js::jsnum::{js_max, js_min, to_int32, to_locale_en_us};
use crate::mesh::Mesh;
use crate::model::args::quoted;
use crate::model::index::QuickMap;
use crate::model::names::{by_fields, check_options};
use crate::planned::Makers;
use crate::vec3::{Vec3, cross, dot, length as len, sub};
use crate::wire::Value;
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The most a triangle's normal may turn in one collapse, in degrees: past it the triangle is folding over its
/// neighbors..
pub const MAX_TURN_DEG: f64 = 60.0;

/// How heavily a feature edge holds its points to its line in the order collapses are taken: the plane through the edge
/// square to its face is weighted by the edge's length squared times this..
pub const FEATURE_WEIGHT: f64 = 1000.0;

/// How far a feature line (an open rim, a crease, a seam, a color line) may be left from any point it had, in feet,
/// when no maxErrorFt is given: 1 cm..
pub const LINE_TOLERANCE_FT: f64 = 0.01 / 0.3048;

/// Two corners of one point whose stored normals are more than this many degrees apart are a split in the shading, and
/// the edge between their triangles is a seam..
pub const NORMAL_SPLIT_DEG: f64 = 1.0;

/// The live grid's cells are this many mean edges of the mesh given across..
const GRID_CELL_EDGES: f64 = 2.0;

/// The most cells of the live grid one triangle is filed under; a larger one goes on a list every query reads.
///.
const MAX_GRID_CELLS: f64 = 64.0;

/// When more than one triangle in this many is on the live grid's list of large ones, the grid is filed again with
/// cells twice the size..
const GRID_BIG_SHARE: usize = 8;

/// How to decimate. See decimate_mesh.
#[derive(Clone)]
pub struct DecimateMeshOptions {
    /// The triangle count to get down to.
    pub target: f64,
    /// The furthest, in feet, a point taken out may be left from the result's surface, and an open rim or a crease from
    /// any point it had; seams and color lines keep within the smaller of this and LINE_TOLERANCE_FT. Left out: the
    /// surface has no such limit, and every line keeps within LINE_TOLERANCE_FT.
    pub max_error_ft: Option<f64>,
    /// Edges bending more than this many degrees are feature edges (default SMOOTH_CREASE_DEG).
    pub crease_deg: Option<f64>,
    /// Points that must stay: a point of the mesh within FUZZ of one never merges away.
    pub locked: Option<Vec<Vec3>>,
}

named! {
    /// Why decimate_mesh stopped: the target met; no collapse left that is allowed, at least one of them held back only by
    /// maxErrorFt ('error'); or no collapse left that is allowed, maxErrorFt or no ('no-collapse').
    pub enum DecimateStop {
        Target = "target",
        Error = "error",
        NoCollapse = "no-collapse",
    }
}

/// What makes an edge a feature edge, as bits.
mod kind {
    pub const OPEN: u8 = 1;
    pub const CREASE: u8 = 2;
    pub const SEAM: u8 = 4;
    pub const ATTR: u8 = 8;
}

/// What a seam's two triangles' corners differ in (feature_edges): UV, trailer bytes, stored normal (shading).
mod split {
    pub const UV: u8 = 1;
    pub const TRAILER: u8 = 2;
    pub const SHADING: u8 = 4;
}

/// DecimateMeshOptions checked: the bound (infinity for none), and the tolerances of rims and creases, and of seams and
/// color lines.
struct Checked<'a> {
    target: f64,
    bound: f64,
    line_tol: f64,
    look_tol: f64,
    crease_deg: f64,
    locked: &'a [Vec3],
}

fn bad_bound(what: &str, got: &Value) -> SohError {
    SohError::new(format!("{what}: maxErrorFt must be a length in feet, 0 or more, got {}", quoted(Some(got))))
}

fn bad_crease(what: &str, got: &Value) -> SohError {
    SohError::new(format!("{what}: creaseDeg must be a number of degrees from 0 to 180, got {}", quoted(Some(got))))
}

fn bad_locked(what: &str, got: &Value) -> SohError {
    SohError::new(format!("{what}: locked must be a list of points, each [x, y, z], got {}", quoted(Some(got))))
}

fn point_value(p: &Vec3) -> Value {
    Value::List(p.map(Value::Num).to_vec())
}

/// The options checked: target a whole number from 0, maxErrorFt from 0, creaseDeg 0 to 180, locked points.
fn checked<'a>(target: f64, max: Option<f64>, crease_deg: Option<f64>, locked: Option<&'a [Vec3]>, what: &str) -> Result<Checked<'a>, SohError> {
    if !(target.fract() == 0.0 && target >= 0.0) {
        return Err(SohError::new(format!("{what}: target must be a whole number of triangles, 0 or more, got {}", quoted(Some(&Value::Num(target))))));
    }
    if let Some(m) = max.filter(|m| !(m.is_finite() && *m >= 0.0)) {
        return Err(bad_bound(what, &Value::Num(m)));
    }
    let crease_deg = crease_deg.unwrap_or(SMOOTH_CREASE_DEG);
    if !(0.0..=180.0).contains(&crease_deg) {
        return Err(bad_crease(what, &Value::Num(crease_deg)));
    }
    let locked = locked.unwrap_or(&[]);
    if locked.iter().flatten().any(|x| !x.is_finite()) {
        return Err(bad_locked(what, &Value::List(locked.iter().map(point_value).collect())));
    }
    Ok(Checked {
        target,
        bound: max.unwrap_or(f64::INFINITY),
        line_tol: max.unwrap_or(LINE_TOLERANCE_FT),
        look_tol: max.map_or(LINE_TOLERANCE_FT, |m| js_min(m, LINE_TOLERANCE_FT)),
        crease_deg,
        locked,
    })
}

/// A collapse waiting: of u into v, ordered by cost, then by `fan` (how many triangles the kept point v had when it was
/// put in, fewer first), then u, then v, so equal costs come out by the kept point's fan and then the points' welded ids.
/// It carries the two points' stamps as they were then; the caller drops one whose stamps have moved on.
struct Offer {
    cost: f64,
    fan: u32,
    u: u32,
    v: u32,
    stamps: [u32; 2],
}

impl Ord for Offer {
    /// The cheapest is the greatest: std's heap gives the greatest first. (A cost is never NaN: cost_of.)
    fn cmp(&self, o: &Offer) -> Ordering {
        o.cost.partial_cmp(&self.cost).unwrap_or(Ordering::Equal).then_with(|| (o.fan, o.u, o.v).cmp(&(self.fan, self.u, self.v)))
    }
}

impl PartialOrd for Offer {
    fn partial_cmp(&self, o: &Offer) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

impl PartialEq for Offer {
    fn eq(&self, o: &Offer) -> bool {
        self.cmp(o) == Ordering::Equal
    }
}

impl Eq for Offer {}

/// Numbers from 0 up to a count, put in and taken out at once, listed in any order.
struct Held {
    list: Vec<u32>,
    at: Vec<u32>,
}

impl Held {
    fn new(count: usize) -> Held {
        Held { list: vec![], at: vec![u32::MAX; count] }
    }

    fn add(&mut self, i: u32) {
        if self.at[i as usize] == u32::MAX {
            self.at[i as usize] = self.list.len() as u32;
            self.list.push(i);
        }
    }

    fn delete(&mut self, i: u32) {
        let at = std::mem::replace(&mut self.at[i as usize], u32::MAX);
        if at != u32::MAX {
            self.list.swap_remove(at as usize);
            if let Some(moved) = self.list.get(at as usize) {
                self.at[*moved as usize] = at;
            }
        }
    }
}

/// The mesh's triangles as they stand, filed in a uniform grid for finding those near a box, with triangles taken out
/// and put back as collapses change them (kernel.rs TriGrid is built once and can't follow them). Cells start
/// GRID_CELL_EDGES mean edges across. A triangle spanning more than MAX_GRID_CELLS cells goes on a list every query
/// reads; as triangles grow that list does, and when it holds more than one in GRID_BIG_SHARE of them the grid is filed
/// again with cells twice the size. The order triangles come out in means nothing: a query asks whether any of them meets.
struct LiveGrid {
    h: f64,
    cells: QuickMap<u64, Vec<u32>>,
    big: Held,
    all: Held,
    boxes: Vec<[Vec3; 2]>,
}

fn box_of(t: &Tri) -> [Vec3; 2] {
    [[0, 1, 2].map(|k| js_min(js_min(t[0][k], t[1][k]), t[2][k])), [0, 1, 2].map(|k| js_max(js_max(t[0][k], t[1][k]), t[2][k]))]
}

/// A cell's key, which others may share.
fn cell_key(x: f64, y: f64, z: f64) -> u64 {
    let k = to_int32(x).wrapping_mul(73_856_093) ^ to_int32(y).wrapping_mul(19_349_663) ^ to_int32(z).wrapping_mul(83_492_791);
    u64::from(k as u32)
}

fn each_cell(a: &Vec3, b: &Vec3, mut f: impl FnMut(u64)) {
    let mut x = a[0];
    while x <= b[0] {
        let mut y = a[1];
        while y <= b[1] {
            let mut z = a[2];
            while z <= b[2] {
                f(cell_key(x, y, z));
                z += 1.0;
            }
            y += 1.0;
        }
        x += 1.0;
    }
}

fn cell_count(a: &Vec3, b: &Vec3) -> f64 {
    (b[0] - a[0] + 1.0) * (b[1] - a[1] + 1.0) * (b[2] - a[2] + 1.0)
}

impl LiveGrid {
    /// The triangles filed in cells `h` across.
    fn new(boxes: Vec<[Vec3; 2]>, h: f64) -> LiveGrid {
        let n = boxes.len();
        let mut g = LiveGrid { h: 1.0, cells: QuickMap::default(), big: Held::new(n), all: Held::new(n), boxes };
        g.all.list = (0..n as u32).collect();
        g.all.at = g.all.list.clone();
        g.build(h);
        g
    }

    /// Files every triangle held afresh, in cells `h` across.
    fn build(&mut self, h: f64) {
        self.h = if h > 1e-3 { h } else { 1e-3 };
        self.cells.clear();
        while let Some(i) = self.big.list.pop() {
            self.big.at[i as usize] = u32::MAX;
        }
        for n in 0..self.all.list.len() {
            self.file(self.all.list[n]);
        }
    }

    fn cells_of(&self, lo: &Vec3, hi: &Vec3) -> [Vec3; 2] {
        [lo.map(|x| (x / self.h).floor()), hi.map(|x| (x / self.h).floor())]
    }

    fn file(&mut self, i: u32) {
        let [lo, hi] = &self.boxes[i as usize];
        let [a, b] = self.cells_of(lo, hi);
        if cell_count(&a, &b) > MAX_GRID_CELLS {
            self.big.add(i);
            return;
        }
        each_cell(&a, &b, |k| self.cells.entry(k).or_default().push(i));
    }

    /// Takes triangle `i` out, as it was when filed.
    fn remove(&mut self, i: u32) {
        let [lo, hi] = &self.boxes[i as usize];
        let [a, b] = self.cells_of(lo, hi);
        if cell_count(&a, &b) > MAX_GRID_CELLS {
            self.big.delete(i);
        } else {
            each_cell(&a, &b, |k| {
                let Some(l) = self.cells.get_mut(&k) else { return };
                if let Some(at) = l.iter().position(|x| *x == i) {
                    l.swap_remove(at);
                }
            });
        }
        self.all.delete(i);
    }

    /// Files triangle `i` as it now stands.
    fn add(&mut self, i: u32, t: &Tri) {
        self.boxes[i as usize] = box_of(t);
        self.all.add(i);
        self.file(i);
        while self.big.list.len() * GRID_BIG_SHARE > self.all.list.len() {
            self.build(self.h * 2.0);
        }
    }

    /// Adds to `out` the triangles whose boxes may meet the box lo..hi (a triangle may be given more than once).
    fn near(&self, lo: &Vec3, hi: &Vec3, out: &mut Vec<u32>) {
        let [a, b] = self.cells_of(lo, hi);
        if !(cell_count(&a, &b) <= self.all.list.len() as f64) {
            out.extend(&self.all.list);
            return;
        }
        out.extend(&self.big.list);
        each_cell(&a, &b, |k| out.extend(self.cells.get(&k).into_iter().flatten()));
    }

    /// Whether triangle `i`'s box, as filed, meets the box lo..hi grown by FUZZ.
    fn meets(&self, i: u32, lo: &Vec3, hi: &Vec3) -> bool {
        let [a, b] = &self.boxes[i as usize];
        !(0..3).any(|k| a[k] > hi[k] + FUZZ || b[k] < lo[k] - FUZZ)
    }
}

/// Whether a plane of triangle `a` (its own, or one through an edge square to it) has all of `b` more than FUZZ beyond
/// it: then the two are more than FUZZ apart and can't meet. Says nothing when it is false.
fn apart(a: &Tri, b: &Tri) -> bool {
    let n = cross(&sub(&a[1], &a[0]), &sub(&a[2], &a[0]));
    let nl = len(&n);
    if !(nl > 0.0) {
        return false;
    }
    let side = |m: &Vec3, ml: f64, o: &Vec3| {
        let d = b.map(|p| dot(m, &sub(&p, o)) / ml);
        (d.iter().all(|d| *d > FUZZ), d.iter().all(|d| *d < -FUZZ))
    };
    let (above, below) = side(&n, nl, &a[0]);
    if above || below {
        return true;
    }
    (0..3).any(|k| {
        let out = cross(&sub(&a[(k + 1) % 3], &a[k]), &n);
        let ol = len(&out);
        ol > 0.0 && side(&out, ol, &a[k]).0
    })
}

/// How far point `p` is from the segment `a` to `b`.
fn off_segment(p: &Vec3, a: &Vec3, b: &Vec3) -> f64 {
    let ab = sub(b, a);
    let l2 = dot(&ab, &ab);
    let t = if l2 > 0.0 { js_min(1.0, js_max(0.0, dot(&sub(p, a), &ab) / l2)) } else { 0.0 };
    len(&[p[0] - a[0] - t * ab[0], p[1] - a[1] - t * ab[1], p[2] - a[2] - t * ab[2]])
}

/// Whether two stored normals of one point are a split in the shading: more than NORMAL_SPLIT_DEG apart.
fn shading_split(a: &Vec3, b: &Vec3, tan_split: f64) -> bool {
    if a == b {
        return false;
    }
    let along = dot(a, b);
    !(along > 0.0) || len(&cross(a, b)) > tan_split * along
}

struct FeatureEdge {
    a: u32,
    b: u32,
    kind: u8,
    split: u8,
}

/// Every edge of `m` (by welded ids, as edge_uses keys them) and what makes it a feature edge, as KIND bits (0 for none):
/// open, a crease past `creaseDeg`, a seam (corners differ in UV, trailer or shading), an attribute boundary. `split`
/// says what a seam's corners differ in, as SPLIT bits.
fn feature_edges(m: &HullMesh, crease_deg: f64) -> Vec<FeatureEdge> {
    let tan_split = tan((NORMAL_SPLIT_DEG * std::f64::consts::PI) / 180.0);
    let slot = |t: &MeshTri, p: u32| t.v.iter().position(|x| *x == p).unwrap_or(0);
    let edge = |(&(a, b), l): (&(u32, u32), &Vec<u32>)| {
        let [i1, i2] = l[..] else { return FeatureEdge { a, b, kind: kind::OPEN, split: 0 } };
        let (t1, t2) = (&m.tris[i1 as usize], &m.tris[i2 as usize]);
        let (mut kinds, mut split) = (0, 0);
        // Two triangles of one surface walk their shared edge opposite ways.
        let forward = |t: &MeshTri| t.v[(slot(t, a) + 1) % 3] == b;
        if forward(t1) == forward(t2) {
            kinds |= kind::OPEN;
        }
        if !bend_deg(m, i1, i2).is_some_and(|bend| !(bend > crease_deg)) {
            kinds |= kind::CREASE;
        }
        for p in [a, b] {
            let (c1, c2) = (&t1.c[slot(t1, p)], &t2.c[slot(t2, p)]);
            if c1.uv != c2.uv {
                split |= split::UV;
            }
            if c1.extra != c2.extra {
                split |= split::TRAILER;
            }
            if shading_split(&c1.normal, &c2.normal, tan_split) {
                split |= split::SHADING;
            }
        }
        if split != 0 {
            kinds |= kind::SEAM;
        }
        if t1.attr != t2.attr {
            kinds |= kind::ATTR;
        }
        FeatureEdge { a, b, kind: kinds, split }
    };
    edge_uses(m).iter().map(edge).collect()
}

/// What decimate_mesh gives.
pub struct DecimateMeshResult {
    pub mesh: HullMesh,
    pub collapses: f64,
    pub stopped_by: DecimateStop,
}

/// `m` with fewer triangles, by half-edge collapses: point u of an edge merges into its other point v, v staying where
/// it is, so the result's points are some of `m`'s, none moved.
///
/// Cost. Each point has a quadric (Garland and Heckbert): the sum of its triangles' plane quadrics, each weighted by
/// the triangle's area, plus, for each feature edge at it and each triangle on that edge, the plane through the edge
/// square to the triangle, weighted by the edge's length squared times FEATURE_WEIGHT. Collapsing u into v costs
/// (Q_u + Q_v) at v, divided by the area of the two points' triangles: a mean squared distance, in square feet, so the
/// order is the same whatever the part's size. A point's quadric is of its triangles as they stand: after a collapse
/// those of v and of the points joined to it are taken afresh, not summed from the points merged into them. A cost of
/// FUZZ squared or less (rounding included) counts as zero. The cost only sets the order; it bounds nothing.
///
/// Feature edges, found once in the mesh given and carried through the collapses (when u goes, its feature edges
/// become v's): open edges (one triangle; an edge of three or more, or one its two triangles walk the same way, counts
/// too), edges whose two triangles bend more than `creaseDeg` (default SMOOTH_CREASE_DEG; bevel/select.ts bend_deg),
/// seams, and attribute boundaries (the two triangles' attribute bytes differ). A seam is an edge whose two triangles'
/// corners at either shared point differ, however little the edge bends: in UV, in trailer bytes (a glow or effect
/// line), or in stored normal by more than NORMAL_SPLIT_DEG (a hard line in the shading). So a part shaded flat, each
/// face with its own normal, has a seam on every edge that bends more than that, as a part with a UV tile to each face
/// has one on every edge, and only points inside its flat regions and along its straight lines can go.
///
/// The error bound. With `maxErrorFt`, every point taken out stays within that distance of the result's surface, for
/// the whole run and not only the step that took it out: each triangle stands for the points taken out that are
/// nearest it; when a collapse moves u's triangles, u and every point they stand for must each be within maxErrorFt
/// of the nearest of the triangles as moved (closest_on_tri), which then stands for it. So surface_distance of the
/// result is never more than maxErrorFt. It is one-sided: it bounds how far the old points are from the new surface,
/// not how far the new surface's inside is from the old one. Without `maxErrorFt` nothing limits how far the surface
/// moves but the checks below.
///
/// A feature line is held the same way, bound or no: each feature edge stands for the line's points taken out between
/// its ends, and a collapse along the line is made only if u and every point the two edges at u stand for are within
/// the line tolerance of the one edge that replaces them (the segment, not its whole line). The line tolerance of an
/// open rim or a crease is maxErrorFt when that is given, else LINE_TOLERANCE_FT; that of a seam or a color line (what
/// the eye sees in the texture and the shading, not the shape) is the smaller of the two. So a straight run shortens freely, a round rim only until its
/// points are that far off, and a turn sharper than that (the corner of a color patch, the square end of a stripe)
/// stays.
///
/// A collapse of u into v is allowed only when all of these hold:
/// - u isn't within FUZZ (on every axis, as the weld compares) of a `locked` point, and isn't a corner of a triangle
///   the mesh given already had collapsed;
/// - u is on no feature edge, or on exactly two, of the same kinds, with u to v one of them: a point along a feature
///   line moves only along it, and the line's ends, its corners and the points where it changes kind stay;
/// - when u is on a feature line, the line's point on the other side of u isn't already joined to v by a feature edge:
///   a closed line never goes below three points, and one line is never laid on another;
/// - the link condition: one or two triangles use the edge, and the points joined to both u and v are exactly those
///   triangles' third corners, so a closed part stays closed and every edge keeps its two triangles. No triangle may
///   land on one v already has;
/// - each triangle of u's that moves (takes v for u) turns its normal no more than MAX_TURN_DEG, isn't collapsed
///   (tri_collapsed) or a sliver (is_sliver), and has every corner normal, v's new one included, within 89 degrees of
///   its new normal (FALLBACK_MIN_DOT);
/// - no moved triangle comes within FUZZ of a triangle it shares no point with (triangles_meet, over a grid of the
///   triangles as they stand), so the part doesn't cut through itself. A triangle already touching one it shares no
///   point with is held by this too;
/// - the line tolerance and the error bound, above. These are looked at last, so a collapse they hold back is one
///   nothing else does.
///
/// Corner data. A moved triangle takes, for v, the corner record v has in one of the triangles on the collapsed edge:
/// the one reached from it round u without crossing a feature edge, the nearer where both are (the lower triangle
/// first on a tie). So across a seam each side keeps its own UV, normal and trailer, and every corner of the result
/// has the UV, normal and trailer some corner of `m` had at that point.
///
/// Order. Cheapest first; equal costs (every collapse on a flat region costs zero) by how many triangles the kept
/// point v has, fewer first, so no point gathers a long thin fan; then by u's welded id, then v's. After a collapse
/// the costs and checks of every collapse at v or at a point joined to v are worked out again. A collapse found not
/// allowed is put aside until then, so one held only by a triangle further off (the crossing check) isn't tried again
/// when that triangle changes. It stops when the triangles are down to `target` ('target'), or when no collapse is
/// left that is allowed: 'error' if maxErrorFt was given and is all that holds at least one of them back,
/// 'no-collapse' otherwise.
///
/// The result is a new mesh holding only the points still used, in `m`'s order, and the triangles left, in `m`'s
/// order. A triangle no collapse changed keeps its `face` (and its `quadOf` when its other half is unchanged too), so
/// mesh_faces gives back the source face of triangles left alone, a quad both of whose halves were; every other
/// triangle has face -1 and comes back a tri face. `m` is not changed. `what` starts each refusal (the options').
pub fn decimate_mesh(m: &HullMesh, opts: &DecimateMeshOptions, what: &str) -> Result<DecimateMeshResult, SohError> {
    let o = checked(opts.target, opts.max_error_ft, opts.crease_deg, opts.locked.as_deref(), what)?;
    let r = collapse_all(m, None, &[], &o);
    Ok(DecimateMeshResult { mesh: r.mesh, collapses: r.collapses, stopped_by: r.stopped_by })
}

struct Collapsed {
    mesh: HullMesh,
    collapses: f64,
    stopped_by: DecimateStop,
    /// The triangle of the mesh given that each triangle was.
    from: Vec<u32>,
}

/// A triangle a collapse moves: its slot for v, and the corner record it takes for v.
struct Moved {
    t: u32,
    k: usize,
    from: u32,
}

/// One collapse worked out.
struct Plan {
    /// The triangles on the edge.
    on: Vec<u32>,
    /// The points joined to u.
    ring: Vec<u32>,
    moved: Vec<Moved>,
    /// When u is on a feature line: the line's other point at u, and the points the new edge from it to v stands for.
    line: Option<(u32, Vec<u32>)>,
    /// Each point taken out that u's triangles stood for, u among them, with the triangle that stands for it now.
    put: Vec<(u32, u32)>,
    /// Whether the collapse is held back by distance alone: a point taken out would be left too far from the result.
    far: bool,
}

/// An edge's key, either way round.
fn ekey(a: u32, b: u32) -> u64 {
    u64::from(a.min(b)) << 32 | u64::from(a.max(b))
}

/// The mesh as its collapses leave it.
struct Work<'a> {
    m: &'a HullMesh,
    o: &'a Checked<'a>,
    group: Option<&'a [u32]>,
    /// Each triangle's points, and its corner records: corner k of triangle t of `m` is 3t + k.
    tv: Vec<[u32; 3]>,
    tc: Vec<[u32; 3]>,
    dead: Vec<bool>,
    changed: Vec<bool>,
    /// Each point's triangles.
    vt: Vec<Vec<u32>>,
    gone: Vec<bool>,
    /// Points that never merge away: the locked and pinned ones, and the corners of triangles already collapsed.
    locked: Vec<bool>,
    /// Marks for one pass over some points: `mark[p] == pass` once p has been met in it.
    mark: Vec<u32>,
    pass: u32,
    /// The feature edges.
    feat: QuickMap<u64, u8>,
    /// Each point's quadric, about its group's first point (so the products stay small): 10 numbers, the upper half of
    /// the symmetric 4 x 4, in the order xx xy xz xw yy yz yw zz zw ww.
    q: Vec<[f64; 10]>,
    origin: Vec<Vec3>,
    /// The area of each point's triangles, summed: what its cost is divided by.
    spread: Vec<f64>,
    grid: LiveGrid,
    seen: Vec<u32>,
    look: u32,
    near: Vec<u32>,
    cos_turn: f64,
    min_dot: f64,
    /// The points taken out that each triangle stands for (kept only under an error bound), and those each feature edge
    /// stands for.
    carried: Vec<Vec<u32>>,
    line_carried: QuickMap<u64, Vec<u32>>,
}

impl Work<'_> {
    fn pos(&self, p: u32) -> &Vec3 {
        &self.m.pos[p as usize]
    }

    fn tri(&self, t: u32) -> Tri {
        self.tv[t as usize].map(|p| self.m.pos[p as usize])
    }

    fn has(&self, t: u32, p: u32) -> bool {
        self.tv[t as usize].contains(&p)
    }

    fn slot(&self, t: u32, p: u32) -> usize {
        self.tv[t as usize].iter().position(|x| *x == p).unwrap_or(2)
    }

    fn corner(&self, c: u32) -> &Corner {
        &self.m.tris[c as usize / 3].c[c as usize % 3]
    }

    /// The corner of triangle `t` that is neither `a` nor `b`.
    fn third(&self, t: u32, a: u32, b: u32) -> u32 {
        self.tv[t as usize].iter().copied().find(|p| *p != a && *p != b).unwrap_or(u32::MAX)
    }

    /// The points joined to `p` by an edge, in the order its triangles give them; each is left marked with `pass`.
    fn joined(&mut self, p: u32) -> Vec<u32> {
        let mut out = Vec::with_capacity(8);
        self.pass += 1;
        self.mark[p as usize] = self.pass;
        for t in &self.vt[p as usize] {
            for q in self.tv[*t as usize] {
                if self.mark[q as usize] != self.pass {
                    self.mark[q as usize] = self.pass;
                    out.push(q);
                }
            }
        }
        out
    }

    fn add_plane(&mut self, p: u32, n: &Vec3, l: f64, through: &Vec3, w: f64) {
        let origin = &self.origin[p as usize];
        let [x, y, z] = [n[0] / l, n[1] / l, n[2] / l];
        let d = -(x * (through[0] - origin[0]) + y * (through[1] - origin[1]) + z * (through[2] - origin[2]));
        let q = &mut self.q[p as usize];
        q[0] += w * x * x;
        q[1] += w * x * y;
        q[2] += w * x * z;
        q[3] += w * x * d;
        q[4] += w * y * y;
        q[5] += w * y * z;
        q[6] += w * y * d;
        q[7] += w * z * z;
        q[8] += w * z * d;
        q[9] += w * d * d;
    }

    /// Point p's quadric from its triangles and feature edges as they stand.
    fn quadric(&mut self, p: u32) {
        self.q[p as usize] = [0.0; 10];
        self.spread[p as usize] = 0.0;
        let mine = std::mem::take(&mut self.vt[p as usize]);
        let mut normals: Vec<Option<Vec3>> = Vec::with_capacity(mine.len());
        for i in &mine {
            let t = self.tri(*i);
            let n = cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]));
            let l = len(&n);
            normals.push((l > 0.0).then_some(n));
            if l > 0.0 {
                self.add_plane(p, &n, l, &t[0], l / 2.0);
                self.spread[p as usize] += l / 2.0;
            }
        }
        self.vt[p as usize] = mine;
        for w in self.joined(p) {
            if !self.feat.contains_key(&ekey(p, w)) {
                continue;
            }
            let at = *self.pos(p);
            let along = sub(self.pos(w), &at);
            let weight = dot(&along, &along) * FEATURE_WEIGHT;
            for (k, n) in normals.iter().enumerate() {
                let Some(n) = n else { continue };
                if !self.has(self.vt[p as usize][k], w) {
                    continue;
                }
                let square = cross(&along, n);
                let l = len(&square);
                if l > 0.0 {
                    self.add_plane(p, &square, l, &at, weight);
                }
            }
        }
    }

    /// What collapsing u into v costs: (Q_u + Q_v) at v over the area of the two points' triangles, in square feet; FUZZ
    /// squared or less is 0.
    fn cost_of(&self, u: u32, v: u32) -> f64 {
        let [x, y, z] = sub(self.pos(v), &self.origin[v as usize]);
        let (a, b) = (&self.q[u as usize], &self.q[v as usize]);
        let s = |k: usize| a[k] + b[k];
        let c = s(0) * x * x + 2.0 * s(1) * x * y + 2.0 * s(2) * x * z + 2.0 * s(3) * x + s(4) * y * y + 2.0 * s(5) * y * z + 2.0 * s(6) * y + s(7) * z * z + 2.0 * s(8) * z + s(9);
        let mean = c / (self.spread[u as usize] + self.spread[v as usize]);
        if mean > FUZZ * FUZZ { mean } else { 0.0 }
    }

    /// The collapse of u into v if it is allowed (see decimate_mesh), else None.
    fn plan(&mut self, u: u32, v: u32) -> Option<Plan> {
        if self.locked[u as usize] {
            return None;
        }
        let on: Vec<u32> = self.vt[u as usize].iter().copied().filter(|t| self.has(*t, v)).collect();
        if on.is_empty() || on.len() > 2 {
            return None;
        }
        // u's feature edges: none, or two of one kind with this edge one of them.
        let ring = self.joined(u);
        let here = self.feat.get(&ekey(u, v)).copied().unwrap_or(0);
        let mut count = 0;
        let mut other = 0;
        let mut a = u32::MAX;
        for w in &ring {
            let Some(k) = self.feat.get(&ekey(u, *w)) else { continue };
            count += 1;
            if *w != v {
                other = *k;
                a = *w;
            }
        }
        if count > 0 && (count != 2 || here == 0 || other != here) {
            return None;
        }
        // The line's two points either side of u already joined by a feature edge: the collapse would close a loop of three
        // down to two, or lay one line on another.
        if count > 0 && self.feat.contains_key(&ekey(a, v)) {
            return None;
        }
        if on.len() == 1 && here & kind::OPEN == 0 {
            return None;
        }
        // The link condition.
        let opp: Vec<u32> = on.iter().map(|t| self.third(*t, u, v)).collect();
        if opp.len() == 2 && opp[0] == opp[1] {
            return None;
        }
        self.joined(v);
        let mut both = 0;
        for w in &ring {
            if *w == v || self.mark[*w as usize] != self.pass {
                continue;
            }
            if !opp.contains(w) {
                return None;
            }
            both += 1;
        }
        if both != opp.len() {
            return None;
        }
        let this = &*self;
        let tu = &this.vt[u as usize];
        // A triangle of u's on both third corners would land on one v already has there (the last collapses of a
        // tetrahedron would leave two triangles back to back).
        if let [a, b] = opp[..] {
            let on_both = |t: &u32| this.has(*t, a) && this.has(*t, b);
            if tu.iter().any(on_both) && this.vt[v as usize].iter().any(on_both) {
                return None;
            }
        }
        // Which triangle on the edge each of u's others takes v's corner from: walking round u from each, stopping at a
        // feature edge, an edge without exactly two triangles, or the other triangle on the edge. By u's triangles.
        let mut source: Vec<Option<(u32, usize)>> = vec![None; tu.len()];
        for (from, opp) in on.iter().zip(&opp) {
            let (mut t, mut w) = (*from, *opp);
            for steps in 1..=tu.len() {
                if this.feat.contains_key(&ekey(u, w)) {
                    break;
                }
                // u's triangles on the edge to w.
                let mut across = (0..tu.len()).filter(|i| this.has(tu[*i], w));
                let (Some(i), Some(j), None) = (across.next(), across.next(), across.next()) else { break };
                let at = if tu[i] == t { j } else { i };
                let next = tu[at];
                if on.contains(&next) {
                    break;
                }
                if source[at].is_none_or(|had| steps < had.1 || (steps == had.1 && *from < had.0)) {
                    source[at] = Some((*from, steps));
                }
                w = this.third(next, u, w);
                t = next;
            }
        }
        let pv = this.pos(v);
        let mut moved: Vec<Moved> = Vec::with_capacity(tu.len());
        let mut after: Vec<Tri> = Vec::with_capacity(tu.len());
        for (i, t) in tu.iter().enumerate() {
            if on.contains(t) {
                continue;
            }
            let (s, _) = source[i]?;
            let k = this.slot(*t, u);
            let was = this.tri(*t);
            let mut now = was;
            now[k] = *pv;
            if tri_collapsed(&now) {
                return None;
            }
            let area2 = len(&cross(&sub(&now[1], &now[0]), &sub(&now[2], &now[0])));
            let longest = js_max(js_max(len(&sub(&now[1], &now[0])), len(&sub(&now[2], &now[1]))), len(&sub(&now[0], &now[2])));
            if !(area2 > 0.0) || is_sliver(area2 / longest, longest) {
                return None;
            }
            let n = tri_normal(&now);
            if !(dot(&tri_normal(&was), &n) >= this.cos_turn) {
                return None;
            }
            let from = this.tc[s as usize][this.slot(s, v)];
            if (0..3).any(|j| !(dot(&this.corner(if j == k { from } else { this.tc[*t as usize][j] }).normal, &n) >= this.min_dot)) {
                return None;
            }
            moved.push(Moved { t: *t, k, from });
            after.push(now);
        }
        // Crossing the rest of the part: each moved triangle against every triangle near it that shares none of its points.
        for (x, now) in moved.iter().zip(&after) {
            if self.crosses(x.t, now, u, v) {
                return None;
            }
        }
        // Distance, last, so that a collapse held back here is one nothing else holds. The line: u, and the points the
        // line's two edges at u stand for, against the edge that would replace them.
        let mut far = false;
        let mut line = None;
        if count > 0 {
            let mut points = vec![u];
            for w in [a, v] {
                points.extend(self.line_carried.get(&ekey(u, w)).into_iter().flatten());
            }
            let tol = if here & (kind::SEAM | kind::ATTR) != 0 { self.o.look_tol } else { self.o.line_tol };
            far = points.iter().any(|p| off_segment(self.pos(*p), self.pos(a), self.pos(v)) > tol);
            line = Some((a, points));
        }
        // The surface: u, and the points u's triangles stand for, each against the nearest of the triangles that moved
        // (v's others when none did: the last triangle of a rim's corner went).
        let mut put = vec![];
        if self.o.bound < f64::INFINITY && !far {
            let ids: Vec<u32> = if moved.is_empty() { self.vt[v as usize].iter().copied().filter(|t| !on.contains(t)).collect() } else { moved.iter().map(|x| x.t).collect() };
            let shapes = if moved.is_empty() { ids.iter().map(|t| self.tri(*t)).collect() } else { after };
            let points = std::iter::once(&u).chain(self.vt[u as usize].iter().flat_map(|t| &self.carried[*t as usize]));
            for p in points {
                let at = self.pos(*p);
                let mut best = f64::INFINITY;
                let mut nearest = None;
                for (shape, id) in shapes.iter().zip(&ids) {
                    let d = len(&sub(&closest_on_tri(at, shape), at));
                    if d < best {
                        best = d;
                        nearest = Some(*id);
                    }
                }
                match nearest.filter(|_| best <= self.o.bound) {
                    Some(id) => put.push((*p, id)),
                    None => {
                        far = true;
                        break;
                    }
                }
            }
        }
        Some(Plan { on, ring, moved, line, put, far })
    }

    /// Whether triangle t of u's, as `now`, would meet one near it that shares no point with it.
    fn crosses(&mut self, t: u32, now: &Tri, u: u32, v: u32) -> bool {
        let [lo, hi] = box_of(now);
        let mut near = std::mem::take(&mut self.near);
        near.clear();
        self.grid.near(&lo.map(|x| x - FUZZ), &hi.map(|x| x + FUZZ), &mut near);
        self.look += 1;
        let mine = self.tv[t as usize];
        let crossed = near.iter().any(|x| {
            if std::mem::replace(&mut self.seen[*x as usize], self.look) == self.look {
                return false;
            }
            // u's own triangles all move or go; the rest are filed as they stand.
            let theirs = &self.tv[*x as usize];
            if theirs.iter().any(|p| *p == u || *p == v || mine.contains(p)) || self.group.is_some_and(|g| g[*x as usize] != g[t as usize]) || !self.grid.meets(*x, &lo, &hi) {
                return false;
            }
            let it = theirs.map(|p| self.m.pos[p as usize]);
            !apart(now, &it) && !apart(&it, now) && triangles_meet(now, &it)
        });
        self.near = near;
        crossed
    }

    fn drop_from(&mut self, p: u32, t: u32) {
        let l = &mut self.vt[p as usize];
        if let Some(at) = l.iter().position(|x| *x == t) {
            l.remove(at);
        }
    }

    /// Makes the collapse: the triangles on the edge go, u's others take v, u's feature edges become v's.
    fn collapse(&mut self, u: u32, v: u32, p: Plan) {
        for t in &p.on {
            self.dead[*t as usize] = true;
            self.grid.remove(*t);
            for w in self.tv[*t as usize] {
                if w != u {
                    self.drop_from(w, *t);
                }
            }
            self.carried[*t as usize] = vec![];
        }
        for x in &p.moved {
            self.grid.remove(x.t);
            self.tv[x.t as usize][x.k] = v;
            self.tc[x.t as usize][x.k] = x.from;
            self.changed[x.t as usize] = true;
            self.vt[v as usize].push(x.t);
            let now = self.tri(x.t);
            self.grid.add(x.t, &now);
            self.carried[x.t as usize] = vec![];
        }
        // The points taken out go to the triangles and the line edge that stand for them now.
        for (q, t) in p.put {
            self.carried[t as usize].push(q);
        }
        if let Some((a, line)) = p.line {
            self.line_carried.remove(&ekey(u, a));
            self.line_carried.remove(&ekey(u, v));
            self.line_carried.insert(ekey(v, a), line);
        }
        self.vt[u as usize] = vec![];
        self.gone[u as usize] = true;
        for w in &p.ring {
            if let Some(k) = self.feat.remove(&ekey(u, *w)) {
                if *w != v {
                    *self.feat.entry(ekey(v, *w)).or_insert(0) |= k;
                }
            }
        }
    }
}

/// decimate_mesh's work, on `m` with its triangles in groups (`group`, one entry a triangle; None for one group): each
/// group is a mesh of its own that shares no point with another, so no collapse joins two, and a moved triangle is
/// checked for crossing only its own group's. The queue and the target are shared. Points marked in `pinned` stay, as
/// locked ones do (none where it is empty).
fn collapse_all(m: &HullMesh, group: Option<&[u32]>, pinned: &[bool], o: &Checked<'_>) -> Collapsed {
    let (n_p, n_t) = (m.pos.len(), m.tris.len());
    let mut vt: Vec<Vec<u32>> = vec![vec![]; n_p];
    let mut locked: Vec<bool> = if pinned.is_empty() { vec![false; n_p] } else { pinned.to_vec() };
    let mut boxes = Vec::with_capacity(n_t);
    let mut sum = 0.0;
    // Each group's quadrics are about its own first point.
    let mut group_of = vec![0; n_p];
    for (i, t) in m.tris.iter().enumerate() {
        for v in t.v {
            if vt[v as usize].last() != Some(&(i as u32)) {
                vt[v as usize].push(i as u32);
            }
            if let Some(g) = group {
                group_of[v as usize] = g[i];
            }
        }
        let tri = t.v.map(|v| m.pos[v as usize]);
        boxes.push(box_of(&tri));
        sum += len(&sub(&tri[1], &tri[0])) + len(&sub(&tri[2], &tri[1])) + len(&sub(&tri[0], &tri[2]));
        let twice = t.v[0] == t.v[1] || t.v[1] == t.v[2] || t.v[2] == t.v[0];
        if twice || tri_collapsed(&tri) || !(len(&cross(&sub(&tri[1], &tri[0]), &sub(&tri[2], &tri[0]))) > 0.0) {
            for v in t.v {
                locked[v as usize] = true;
            }
        }
    }
    for p in o.locked {
        for (q, l) in m.pos.iter().zip(&mut locked) {
            *l = *l || fuzzy_eq(q, p);
        }
    }
    let mut firsts: QuickMap<u32, Vec3> = QuickMap::default();
    let origin = m.pos.iter().zip(&group_of).map(|(p, g)| *firsts.entry(*g).or_insert(*p)).collect();

    let mut feat = QuickMap::default();
    let mut edges: Vec<[u32; 2]> = vec![];
    for e in feature_edges(m, o.crease_deg) {
        edges.push([e.a, e.b]);
        if e.kind != 0 {
            feat.insert(ekey(e.a, e.b), e.kind);
        }
    }
    let mut w = Work {
        m,
        o,
        group,
        tv: m.tris.iter().map(|t| t.v).collect(),
        tc: (0..n_t as u32).map(|i| [3 * i, 3 * i + 1, 3 * i + 2]).collect(),
        dead: vec![false; n_t],
        changed: vec![false; n_t],
        vt,
        gone: vec![false; n_p],
        locked,
        mark: vec![0; n_p],
        pass: 0,
        feat,
        q: vec![[0.0; 10]; n_p],
        origin,
        spread: vec![0.0; n_p],
        grid: LiveGrid::new(boxes, if n_t > 0 { (GRID_CELL_EDGES * sum) / (3 * n_t) as f64 } else { 1.0 }),
        seen: vec![0; n_t],
        look: 0,
        near: vec![],
        cos_turn: cos((MAX_TURN_DEG * std::f64::consts::PI) / 180.0),
        min_dot: fallback_min_dot(),
        carried: vec![vec![]; n_t],
        line_carried: QuickMap::default(),
    };
    for p in 0..n_p as u32 {
        w.quadric(p);
    }

    let mut queue: BinaryHeap<Offer> = BinaryHeap::with_capacity(2 * edges.len());
    let mut stamp = vec![0u32; n_p];
    let offer = |queue: &mut BinaryHeap<Offer>, w: &Work<'_>, stamp: &[u32], u: u32, v: u32| {
        if !w.locked[u as usize] {
            queue.push(Offer { cost: w.cost_of(u, v), fan: w.vt[v as usize].len() as u32, u, v, stamps: [stamp[u as usize], stamp[v as usize]] });
        }
    };
    for [a, b] in &edges {
        offer(&mut queue, &w, &stamp, *a, *b);
        offer(&mut queue, &w, &stamp, *b, *a);
    }

    let bounded = o.bound < f64::INFINITY;
    let mut live = n_t;
    let mut collapses = 0.0;
    let mut stopped_by = DecimateStop::Target;
    // The collapses maxErrorFt alone held back: u, v and their stamps then.
    let mut held: Vec<(u32, u32, [u32; 2])> = vec![];
    let stale = |w: &Work<'_>, stamp: &[u32], u: u32, v: u32, stamps: &[u32; 2]| w.gone[u as usize] || w.gone[v as usize] || [stamp[u as usize], stamp[v as usize]] != *stamps;
    while live as f64 > o.target {
        let Some(Offer { u, v, stamps, .. }) = queue.pop() else {
            stopped_by = if held.iter().any(|(u, v, s)| !stale(&w, &stamp, *u, *v, s)) { DecimateStop::Error } else { DecimateStop::NoCollapse };
            break;
        };
        if stale(&w, &stamp, u, v, &stamps) {
            continue;
        }
        let Some(p) = w.plan(u, v) else { continue };
        if p.far {
            if bounded {
                held.push((u, v, stamps));
            }
            continue;
        }
        live -= p.on.len();
        w.collapse(u, v, p);
        collapses += 1.0;
        // v and the points joined to it have triangles that changed: their quadrics are taken afresh, and every collapse
        // at one of them is offered again, the older offers left to go stale.
        let mut woken = vec![v];
        woken.extend(w.joined(v));
        for z in &woken {
            w.quadric(*z);
            stamp[*z as usize] += 1;
        }
        let mut offered: HashSet<(u32, u32)> = HashSet::new();
        for z in woken {
            for x in w.joined(z) {
                for (a, b) in [(z, x), (x, z)] {
                    if offered.insert((a, b)) {
                        offer(&mut queue, &w, &stamp, a, b);
                    }
                }
            }
        }
    }

    // The mesh left: the points still used and the triangles still there, each in the order given.
    let mut place: Vec<u32> = vec![0; n_t];
    let mut used = vec![false; n_p];
    let from: Vec<u32> = (0..n_t as u32).filter(|i| !w.dead[*i as usize]).collect();
    for (at, i) in from.iter().enumerate() {
        place[*i as usize] = at as u32;
        for p in w.tv[*i as usize] {
            used[p as usize] = true;
        }
    }
    let mut id = vec![0; n_p];
    let mut pos: Vec<Vec3> = vec![];
    for (i, p) in m.pos.iter().enumerate().filter(|(i, _)| used[*i]) {
        id[i] = pos.len() as u32;
        pos.push(*p);
    }
    let touched = (0..n_t).filter(|i| (w.dead[*i] || w.changed[*i]) && m.tris[*i].group != NO_GROUP);
    let mut names: HashMap<u32, u32> = HashMap::new();
    touched.for_each(|i| {
        names.entry(m.tris[i].group).or_insert_with(new_group);
    });
    let tris = from
        .iter()
        .map(|&t| {
            let i = t as usize;
            let was = &m.tris[i];
            let changed = w.changed[i];
            let half = was.quad_of.filter(|h| !changed && (*h as usize) < n_t && !w.dead[*h as usize] && !w.changed[*h as usize]);
            MeshTri {
                v: w.tv[i].map(|p| id[p as usize]),
                // A corner taken from another triangle stands where its point does.
                c: std::array::from_fn(|k| {
                    let c = w.tc[i][k];
                    if c == 3 * t + k as u32 { was.c[k].clone() } else { Corner { pos: *w.pos(w.tv[i][k]), ..w.corner(c).clone() } }
                }),
                attr: was.attr.clone(),
                face: if changed { NEW_FACE } else { was.face },
                quad_of: half.map(|h| place[h as usize]),
                // A face that lost or changed a triangle is one face still, where it lies flat (model/faces_kept.rs).
                group: names.get(&was.group).copied().unwrap_or(was.group),
            }
        })
        .collect();
    Collapsed { mesh: HullMesh { pos, tris }, collapses, stopped_by, from }
}

/// How far decimation left the shape: the largest distance, in feet, from a point of `original` that `result` no
/// longer has (no point of it at exactly that place) to the nearest point of `result`'s surface. 0 when no point was
/// removed; Infinity when points were and `result` has no triangles. Found over a TriGrid of `result`, looking in a box
/// round each removed point that doubles until the nearest triangle found is no further than the box reaches. It is
/// one-sided and taken at points only: it doesn't say how far the inside of a triangle of `result` is from `original`,
/// and on a thin part the nearest triangle may be the other skin's. decimate_mesh's maxErrorFt bounds it.
pub fn surface_distance(original: &HullMesh, result: &HullMesh) -> f64 {
    // Two places are one where their numbers' text is: -0 is written as 0.
    let key = |p: &Vec3| p.map(|x| (x + 0.0).to_bits());
    let kept: HashSet<[u64; 3]> = result.tris.iter().flat_map(|t| t.v).map(|v| key(&result.pos[v as usize])).collect();
    let mut removed = original.pos.iter().filter(|p| !kept.contains(&key(p))).peekable();
    if removed.peek().is_none() {
        return 0.0;
    }
    let tris: Vec<Tri> = result.tris.iter().map(|t| t.v.map(|v| result.pos[v as usize])).collect();
    if tris.is_empty() {
        return f64::INFINITY;
    }
    let grid = TriGrid::new(&tris);
    // The first box: a mean edge of the result each way.
    let sum = tris.iter().fold(0.0, |s, t| s + (len(&sub(&t[1], &t[0])) + len(&sub(&t[2], &t[1])) + len(&sub(&t[0], &t[2]))));
    let first = js_max(sum / (3 * tris.len()) as f64, FUZZ);
    let mut worst = 0.0;
    for p in removed {
        let mut best = f64::INFINITY;
        let mut looked = 0;
        let mut r = first;
        loop {
            let ids = grid.near(&p.map(|x| x - r), &p.map(|x| x + r));
            if ids.len() > looked {
                best = ids.iter().fold(best, |b, i| js_min(b, len(&sub(&closest_on_tri(p, &tris[*i as usize]), p))));
                looked = ids.len();
            }
            if best <= r || ids.len() == tris.len() {
                break;
            }
            r *= 2.0;
        }
        worst = js_max(worst, best);
    }
    worst
}

// ------------------------------------------------------------------ targets, several parts, and faces

/// The error bound a triangles or ratio target carries when none is given, in feet: LINE_TOLERANCE_FT, 1 cm.
/// (A choice.)
pub const DEFAULT_MAX_ERROR_FT: f64 = LINE_TOLERANCE_FT;

/// What to decimate to: a triangle count (for several parts, their total), a share of the triangles now (above 0 and
/// below 1), or as far as an error bound in feet allows.
#[derive(Clone)]
pub enum DecimateTarget {
    Triangles { triangles: f64 },
    Ratio { ratio: f64 },
    MaxErrorFt { max_error_ft: f64 },
}

/// How decimate_faces and the decimateParts edit decimate.
#[derive(Clone)]
pub struct DecimateOptions {
    pub target: DecimateTarget,
    /// With a triangles or ratio target, the furthest in feet a point taken out may be left from the surface (and an open
    /// rim or crease from its line): DEFAULT_MAX_ERROR_FT, 1 cm, when left out. A { maxErrorFt } target gives its own.
    pub max_error_ft: Option<f64>,
    /// Edges bending more than this many degrees are creases, kept (default SMOOTH_CREASE_DEG).
    pub crease_deg: Option<f64>,
    /// Points that must stay.
    pub locked: Option<Vec<Vec3>>,
}

/// DecimateOptions checked: the target's form and number, and the options decimate_mesh takes, the bound always set.
#[derive(Clone)]
pub struct DecimatePlan {
    pub form: DecimatePlanForm,
    pub value: f64,
    pub mesh: DecimatePlanMesh,
}

named! {
    /// The target's form.
    pub enum DecimatePlanForm {
        Triangles = "triangles",
        Ratio = "ratio",
        MaxErrorFt = "maxErrorFt",
    }
}

/// decimate_mesh's options but for the target.
#[derive(Clone, Default)]
pub struct DecimatePlanMesh {
    pub max_error_ft: Option<f64>,
    pub crease_deg: Option<f64>,
    pub locked: Option<Vec<Vec3>>,
}

pub type DecimateMeshesOpts = DecimatePlanMesh;

/// A caller's options as they came: the target, the target's own numbers left to `planned`.
fn planned(form: DecimatePlanForm, value: &Value, mesh: DecimatePlanMesh, what: &str) -> Result<DecimatePlan, SohError> {
    let n = if let Value::Num(n) = value { *n } else { f64::NAN };
    let refuse = |text: &str| Err(SohError::new(format!("{what}: {text}, got {}", quoted(Some(value)))));
    match form {
        DecimatePlanForm::Triangles if !(n.fract() == 0.0 && n >= 0.0) => return refuse("triangles must be a whole number of triangles, 0 or more"),
        DecimatePlanForm::Ratio if !(n > 0.0 && n < 1.0) => return refuse("ratio must be a share of the triangles above 0 and below 1"),
        DecimatePlanForm::MaxErrorFt if mesh.max_error_ft.is_some() => {
            return Err(SohError::new(format!("{what}: give maxErrorFt once: in the target, or beside a triangles or ratio target")));
        }
        DecimatePlanForm::MaxErrorFt if !(n.is_finite() && n >= 0.0) => return Err(bad_bound(what, value)),
        _ => {}
    }
    let bound = if form == DecimatePlanForm::MaxErrorFt { n } else { mesh.max_error_ft.unwrap_or(DEFAULT_MAX_ERROR_FT) };
    let mesh = DecimatePlanMesh { max_error_ft: Some(bound), ..mesh };
    checked(0.0, mesh.max_error_ft, mesh.crease_deg, mesh.locked.as_deref(), what)?;
    Ok(DecimatePlan { form, value: n, mesh })
}

/// Options already read, checked as check_decimate_options does a caller's.
pub fn plan_of(o: &DecimateOptions, what: &str) -> Result<DecimatePlan, SohError> {
    let (form, value) = match o.target {
        DecimateTarget::Triangles { triangles } => (DecimatePlanForm::Triangles, triangles),
        DecimateTarget::Ratio { ratio } => (DecimatePlanForm::Ratio, ratio),
        DecimateTarget::MaxErrorFt { max_error_ft } => (DecimatePlanForm::MaxErrorFt, max_error_ft),
    };
    planned(form, &Value::Num(value), DecimatePlanMesh { max_error_ft: o.max_error_ft, crease_deg: o.crease_deg, locked: o.locked.clone() }, what)
}

/// Checks `opts` for `what` (the names DecimateOptions has and `extra`), refusing unknown names, a target with other
/// than one of its three forms, a triangles count that isn't a whole number from 0, a ratio not above 0 and below 1, a
/// bound not a length from 0, a bound given both in the target and beside it, and what decimate_mesh refuses.
/// (`extra` is [] when left out.)
pub fn check_decimate_options(opts: &Value, what: &str, extra: Option<&[&str]>) -> Result<DecimatePlan, SohError> {
    if matches!(opts, Value::Null | Value::Undef) {
        return Err(SohError::new(format!("{what}: give the options with a target, such as {{ target: {{ ratio: 0.5 }} }}")));
    }
    let names: Vec<&str> = ["target", "maxErrorFt", "creaseDeg", "locked"].iter().chain(extra.unwrap_or(&[])).copied().collect();
    check_options(Some(opts), &names, "the options", what, &[], None)?;
    let opts = &*by_fields(opts);
    let given = |name: &str| if let Value::Obj(o) = opts { o.get(name).filter(|v| **v != Value::Undef) } else { None };
    let target = given("target").map(by_fields);
    let target = target.as_deref();
    let Some(t @ Value::Obj(target)) = target else {
        return Err(SohError::new(format!("{what}: the target must be {{ triangles }}, {{ ratio }} or {{ maxErrorFt }}, got {}", quoted(target))));
    };
    let forms = [DecimatePlanForm::Triangles, DecimatePlanForm::Ratio, DecimatePlanForm::MaxErrorFt];
    check_options(Some(t), &forms.map(DecimatePlanForm::name), "the target", what, &[], None)?;
    let forms: Vec<_> = forms.into_iter().filter_map(|f| target.get(f.name()).filter(|v| **v != Value::Undef).map(|v| (f, v))).collect();
    let [(form, value)] = forms[..] else {
        return Err(SohError::new(format!("{what}: the target takes one of triangles, ratio or maxErrorFt, as {{ ratio: 0.5 }}; got {}", quoted(Some(t)))));
    };
    // The target first, then the bound beside it, creaseDeg and locked, as they are checked: one that isn't a number is
    // refused in its turn.
    if form == DecimatePlanForm::MaxErrorFt && given("maxErrorFt").is_some() {
        return planned(form, value, DecimatePlanMesh { max_error_ft: Some(0.0), ..Default::default() }, what);
    }
    planned(form, value, DecimatePlanMesh::default(), what)?;
    let max_error_ft = match given("maxErrorFt") {
        None | Some(Value::Null) => None,
        Some(Value::Num(n)) if n.is_finite() && *n >= 0.0 => Some(*n),
        Some(v) => return Err(bad_bound(what, v)),
    };
    let crease_deg = match given("creaseDeg") {
        None | Some(Value::Null) => None,
        Some(Value::Num(n)) if (0.0..=180.0).contains(n) => Some(*n),
        Some(v) => return Err(bad_crease(what, v)),
    };
    let locked = match given("locked") {
        None | Some(Value::Null) => None,
        Some(v) => {
            let point = |p: &Value| match p {
                Value::List(l) => match l[..] {
                    [Value::Num(x), Value::Num(y), Value::Num(z)] if x.is_finite() && y.is_finite() && z.is_finite() => Some([x, y, z]),
                    _ => None,
                },
                _ => None,
            };
            let points = if let Value::List(l) = v { l.iter().map(point).collect::<Option<Vec<_>>>() } else { None };
            Some(points.ok_or_else(|| bad_locked(what, v))?)
        }
    };
    planned(form, value, DecimatePlanMesh { max_error_ft, crease_deg, locked }, what)
}

/// The triangle count `plan` asks of meshes with `total` triangles between them: a triangles target as given, refused
/// when it is `total` or more ("part 5 has 1,200 triangles already, fewer than the 2,000 asked for", `has` naming what
/// has them); a ratio's share, rounded down; 0 for a bound alone.
pub fn target_count(plan: &DecimatePlan, total: f64, has: &str, what: &str) -> Result<f64, SohError> {
    match plan.form {
        DecimatePlanForm::MaxErrorFt => Ok(0.0),
        DecimatePlanForm::Ratio => Ok((total * plan.value).floor()),
        DecimatePlanForm::Triangles if plan.value >= total => {
            let than = if plan.value > total { "fewer than " } else { "" };
            Err(SohError::new(format!("{what}: {has} {} already, {than}the {} asked for", triangles_text(total), to_locale_en_us(plan.value, 0, 3))))
        }
        DecimatePlanForm::Triangles => Ok(plan.value),
    }
}

#[derive(Clone)]
pub struct DecimateMeshesResult {
    pub meshes: Vec<HullMesh>,
    pub collapses: f64,
    pub stopped_by: DecimateStop,
}

/// `meshes` decimated together down to `target` triangles between them, as decimate_mesh does with `opts`, on one queue:
/// the cheapest collapse anywhere goes first, so a flat part gives up its points before a curved one does, but each is
/// collapsed in its own mesh, never into another, and checked for crossing only itself. `pinned[i]` marks points of
/// mesh i that stay. Returns each mesh's result, in the order given.
pub fn decimate_meshes(meshes: &[HullMesh], target: f64, opts: &DecimateMeshesOpts, what: &str, pinned: Option<&[Option<Vec<bool>>]>) -> Result<DecimateMeshesResult, SohError> {
    let o = checked(target, opts.max_error_ft, opts.crease_deg, opts.locked.as_deref(), what)?;
    let mut all = HullMesh { pos: vec![], tris: vec![] };
    let mut group: Vec<u32> = vec![];
    let mut pins: Vec<bool> = vec![];
    for (g, m) in meshes.iter().enumerate() {
        let (pb, tb) = (all.pos.len() as u32, all.tris.len() as u32);
        match pinned.and_then(|p| p.get(g)?.as_ref()) {
            Some(p) => pins.extend(p),
            None => pins.resize(pins.len() + m.pos.len(), false),
        }
        all.pos.extend(&m.pos);
        all.tris.extend(m.tris.iter().map(|t| MeshTri { v: t.v.map(|v| v + pb), quad_of: t.quad_of.map(|q| q + tb), ..t.clone() }));
        group.resize(all.tris.len(), g as u32);
    }
    let r = collapse_all(&all, Some(&group), &pins, &o);
    // Each group's triangles and points are a run of the result's, in the order given.
    let mut out: Vec<HullMesh> = meshes.iter().map(|_| HullMesh { pos: vec![], tris: vec![] }).collect();
    let mut base: Vec<Option<(u32, u32, u32)>> = vec![None; meshes.len()];
    for (i, (t, from)) in r.mesh.tris.iter().zip(&r.from).enumerate() {
        let (_, lo, hi) = base[group[*from as usize] as usize].get_or_insert((i as u32, u32::MAX, 0));
        for v in t.v {
            *lo = v.min(*lo);
            *hi = v.max(*hi);
        }
    }
    for (t, from) in r.mesh.tris.into_iter().zip(&r.from) {
        let g = group[*from as usize] as usize;
        let Some((tb, pb, _)) = base[g] else { continue };
        out[g].tris.push(MeshTri { v: t.v.map(|v| v - pb), quad_of: t.quad_of.map(|q| q - tb), ..t });
    }
    for (m, b) in out.iter_mut().zip(base) {
        if let Some((_, lo, hi)) = b {
            m.pos = r.mesh.pos[lo as usize..=hi as usize].to_vec();
        }
    }
    Ok(DecimateMeshesResult { meshes: out, collapses: r.collapses, stopped_by: r.stopped_by })
}

#[derive(Clone)]
pub struct SplitShareResult {
    pub all: f64,
    pub uv: f64,
    pub shading: f64,
}

/// The share of `m`'s smooth edges (two triangles, bending no more than `creaseDeg`) whose two triangles' corners differ
/// in UV, shading or trailer (`all`): near 1 for a part with a UV tile to each face or shaded flat, which can hardly
/// decimate; and the shares that differ in UV (`uv`) and in shading (`shading`), which say which of the two it is. All
/// 0 when it has no smooth edge.
/// (`crease_deg` is SMOOTH_CREASE_DEG when left out.)
pub fn split_share(m: &HullMesh, crease_deg: Option<f64>) -> SplitShareResult {
    let edges = feature_edges(m, crease_deg.unwrap_or(SMOOTH_CREASE_DEG));
    let smooth: Vec<u8> = edges.iter().filter(|e| e.kind & (kind::OPEN | kind::CREASE) == 0).map(|e| e.split).collect();
    let share = |bits: u8| if smooth.is_empty() { 0.0 } else { smooth.iter().filter(|s| **s & bits != 0).count() as f64 / smooth.len() as f64 };
    SplitShareResult { all: share(split::UV | split::TRAILER | split::SHADING), uv: share(split::UV), shading: share(split::SHADING) }
}

/// What decimate_faces made: the faces, the triangles before and after, how far the surface moved (surface_distance, feet), and why it stopped.
#[derive(Clone)]
pub struct Decimated {
    pub faces: Arc<Mesh>,
    pub before: f64,
    pub after: f64,
    pub max_error_ft: f64,
    pub stopped_by: DecimateStop,
}

/// `faces` (one part's mesh) decimated as the decimateParts edit does one part: to `opts.target` ({ triangles },
/// { ratio } or { maxErrorFt }), a triangles or ratio target within `opts.maxErrorFt` (DEFAULT_MAX_ERROR_FT, 1 cm, when
/// left out). Faces no collapse touched come back as the same objects. `maxErrorFt` in the result is how far the surface
/// moved: surface_distance, never more than the bound. Refused, starting with `what`: options decimate_mesh or
/// check_decimate_options refuses, and a triangles target the faces already meet.
pub fn decimate_faces(faces: &Arc<Mesh>, opts: &DecimateOptions, what: &str) -> Result<Decimated, SohError> {
    let plan = plan_of(opts, what)?;
    let m = to_mesh(faces);
    let before = m.tris.len() as f64;
    let target = target_count(&plan, before, "the faces have", what)?;
    let o = checked(target, plan.mesh.max_error_ft, plan.mesh.crease_deg, plan.mesh.locked.as_deref(), what)?;
    let r = collapse_all(&m, None, &[], &o);
    let out = mesh_faces(&r.mesh, Some(faces), Some(what))?;
    Ok(Decimated { faces: out, before, after: r.mesh.tris.len() as f64, max_error_ft: surface_distance(&m, &r.mesh), stopped_by: r.stopped_by })
}
