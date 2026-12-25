// SPDX-License-Identifier: MIT
//! Bevel (see bevel.rs): cutting a face back: its patches of triangles, the new outline traced through them, and each
//! patch triangulated afresh with the fattest triangles that keep clear of slivers.
//! Nothing here is ported from the game. Units are feet.

// `!(a > b)` is as the original has it: true for a NaN.
#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::needless_range_loop)]

pub use crate::build::cdt::orient as orient2;
use crate::build::hull::bevel::common::{Plan, PosKey, Region, flat_of, pos_key, thin_at, thin_cut};
use crate::build::hull::frames::point_text as at;
use crate::build::hull::kernel::{Corner, HullMesh, MeshTri, Poly, SNAP_FT, bary_corner, faces_from_corners, inside2, mesh_faces, plane_axes};
use crate::build::hull::push_pull::{carries_nothing, same_corner_data};
use crate::build::hull::recut::{NewOutline, OldFace, cut_again, hidden_lines};
use crate::build::hull::refusal::Stop;
use crate::build::hull::regions::{FlatFillOptions, rebuild_flat};
use crate::build::hull::surface_walk::{by_number, key_of};
use crate::build::hull::thin::LEAST_FT;
use crate::checks::diagnostics_shape::{SLIVER_ALTITUDE_FT, SLIVER_ASPECT, is_sliver};
use crate::format::errors::SohError;
use crate::geometry::rasterise::{FUZZ, tri_collapsed};
use crate::js::jsmath::{atan2, hypot2};
use crate::js::jsnum::{js_max, js_min};
use crate::js::map::{JsMap, JsSet};
use crate::mesh::Mesh;
use crate::planned::Makers;
use crate::vec3::{Vec2, Vec3, add, cross, distance, dot, length as len, mid, newell, scale, sub, unit_recip as unit};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::f64::consts::PI;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Barycentric weights of point `p` (in its plane) in an old triangle, unclamped, or None for a degenerate one.
fn weights_in(m: &HullMesh, t: &MeshTri, p: &Vec3) -> Option<Vec3> {
    let [a, b, c] = t.v.map(|v| &m.pos[v as usize]);
    let n = cross(&sub(b, a), &sub(c, a));
    let nn = dot(&n, &n);
    if !(nn > 0.0) {
        return None;
    }
    let w1 = dot(&cross(&sub(p, a), &sub(c, a)), &n) / nn;
    let w2 = dot(&cross(&sub(b, a), &sub(p, a)), &n) / nn;
    Some([1.0 - w1 - w2, w1, w2])
}

/// How far outside a triangle (in its own weights) a point may lie and still count as in it.
///.
pub const OUTSIDE_W: f64 = 1e-9;

/// The corner at point `p` (in their plane) of the old triangles `tris`: mixed from the one that holds it (the one it is
/// furthest inside), its position `p` exactly. A point outside all of them (a cove's fill, beyond the old outline) takes
/// the map of triangle `extend` carried on, unclamped, where one is given: that triangle's UV map and trailer are affine
/// across its plane, so the fill follows its island's map, and meets another patch on the same map without a step. With
/// no `extend`, the weights are clamped, giving the nearest point of the triangle.
pub fn corner_in(m: &HullMesh, tris: &[u32], p: &Vec3, extend: Option<u32>) -> Corner {
    let mixed = |t: &MeshTri, w: &Vec3| -> Corner {
        let placed = [0, 1, 2].map(|k| Corner { pos: m.pos[t.v[k] as usize], ..t.c[k].clone() });
        Corner { pos: *p, ..bary_corner(&placed, w) }
    };
    let mut best: Option<(&MeshTri, Vec3, f64)> = None;
    for ti in tris {
        let t = &m.tris[*ti as usize];
        let Some(w) = weights_in(m, t, p) else { continue };
        let score = js_min(js_min(w[0], w[1]), w[2]);
        if best.is_none_or(|b| score > b.2) {
            best = Some((t, w, score));
        }
    }
    // A region with no area at all has no face beside a bevelled edge.
    let Some((t, w, score)) = best else { return Corner { pos: *p, ..m.tris[tris[0] as usize].c[0].clone() } };
    if let Some(e) = extend.filter(|_| score < -OUTSIDE_W) {
        let t = &m.tris[e as usize];
        if let Some(w) = weights_in(m, t, p) {
            return mixed(t, &w);
        }
    }
    let w = w.map(|x| js_max(0.0, x));
    let s = w[0] + w[1] + w[2];
    mixed(t, &w.map(|x| x / s))
}

/// Whether c, in line with a and b (d, their orient2, is 0), lies between them.
fn on_span2(a: &Vec2, b: &Vec2, c: &Vec2, d: f64) -> bool {
    d == 0.0 && (0..2).all(|k| js_min(a[k], b[k]) <= c[k] && c[k] <= js_max(a[k], b[k]))
}

/// Whether four orientations are those of two segments that cross.
fn crossing(d: [f64; 4]) -> bool {
    let apart = |x: f64, y: f64| (x > 0.0 && y < 0.0) || (x < 0.0 && y > 0.0);
    apart(d[0], d[1]) && apart(d[2], d[3])
}

/// Whether segments p0-p1 and q0-q1, in a plane, cross or touch.
pub fn segments_meet(p0: &Vec2, p1: &Vec2, q0: &Vec2, q1: &Vec2) -> bool {
    let d = [orient2(q0, q1, p0), orient2(q0, q1, p1), orient2(p0, p1, q0), orient2(p0, p1, q1)];
    crossing(d) || on_span2(q0, q1, p0, d[0]) || on_span2(q0, q1, p1, d[1]) || on_span2(p0, p1, q0, d[2]) || on_span2(p0, p1, q1, d[3])
}

/// The first sliver (or collapsed) triangle of some faces: the middle of its shortest edge, the short way across it.
pub fn sliver_in(faces: &Mesh) -> Option<Vec3> {
    faces.shape.pos.view().tris().find_map(|[a, b, c]| {
        let ls = [distance(b, a), distance(c, b), distance(a, c)];
        let longest = js_max(js_max(ls[0], ls[1]), ls[2]);
        if !tri_collapsed(&[*a, *b, *c]) && !is_sliver(len(&cross(&sub(b, a), &sub(c, a))) / longest, longest) {
            return None;
        }
        let least = js_min(js_min(ls[0], ls[1]), ls[2]);
        Some(if ls[0] == least {
            mid(a, b)
        } else if ls[1] == least {
            mid(b, c)
        } else {
            mid(c, a)
        })
    })
}

/// The most corners a face may have for the best-shaped triangulation to be searched (its work grows as the cube).
///.
const MAX_SEARCH_CORNERS: usize = 160;

/// How far a triangle is from a sliver: 1 or more is not one (its altitude 0.01 ft or more, or a tenth of its longest edge or
/// more).
fn fatness(a: &Vec3, b: &Vec3, c: &Vec3) -> f64 {
    if tri_collapsed(&[*a, *b, *c]) {
        return 0.0;
    }
    let longest = js_max(js_max(distance(b, a), distance(c, b)), distance(a, c));
    let h = len(&cross(&sub(b, a), &sub(c, a))) / longest;
    js_max(h / SLIVER_ALTITUDE_FT, (SLIVER_ASPECT * h) / longest)
}

/// Whether corners i < j of a simple polygon (2D, counter-clockwise) may be joined: an outline edge, or a diagonal inside it
/// through no other corner.
fn diagonal_ok(flat: &[Vec2], i: usize, j: usize) -> bool {
    let n = flat.len();
    if j == i + 1 || (i == 0 && j == n - 1) {
        return true;
    }
    let (a, b) = (&flat[i], &flat[j]);
    for k in 0..n {
        let k1 = (k + 1) % n;
        if k != i && k != j && k1 != i && k1 != j && segments_meet(a, b, &flat[k], &flat[k1]) {
            return false;
        }
    }
    // Neither through another corner nor outside the outline.
    for k in 0..n {
        if k != i && k != j && orient2(a, b, &flat[k]) == 0.0 && segments_meet(a, b, &flat[k], &flat[k]) {
            return false;
        }
    }
    inside2(&[(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0], flat)
}

/// The triangulation of a simple polygon (2D points counter-clockwise, with their 3D places) whose thinnest triangle is as fat
/// as can be (dynamic programming over the polygon's diagonals), or None when even that one's fatness is under `least` (1 for a
/// sliver). A face with a fine arc
/// in one corner (a round bevel's end) needs it: fanned from any one corner, the arc's short edges make slivers with the far
/// corners, but fanned from the corner beside the arc they don't.
fn fattest_triangulation(flat: &[Vec2], ps: &[Vec3], least: f64) -> Option<Vec<[usize; 3]>> {
    let n = flat.len();
    if n > MAX_SEARCH_CORNERS {
        return None;
    }
    let mut ok = vec![false; n * n];
    for i in 0..n {
        for j in i + 1..n {
            ok[i * n + j] = diagonal_ok(flat, i, j);
        }
    }
    let mut best = vec![-1.0; n * n];
    let mut pick = vec![0; n * n];
    for i in 0..n - 1 {
        best[i * n + i + 1] = f64::INFINITY;
    }
    for gap in 2..n {
        for i in 0..n - gap {
            let j = i + gap;
            if !ok[i * n + j] {
                continue;
            }
            for k in i + 1..j {
                if !ok[i * n + k] || !ok[k * n + j] {
                    continue;
                }
                // The triangle's own fatness is worked out only where it could raise the best so far.
                let sides = js_min(best[i * n + k], best[k * n + j]);
                if !(sides > best[i * n + j]) || !(orient2(&flat[i], &flat[k], &flat[j]) > 0.0) {
                    continue;
                }
                let v = js_min(sides, fatness(&ps[i], &ps[k], &ps[j]));
                if v > best[i * n + j] {
                    best[i * n + j] = v;
                    pick[i * n + j] = k;
                }
            }
        }
    }
    if !(best[n - 1] >= least) {
        return None;
    }
    let mut out = vec![];
    let mut todo = vec![(0, n - 1)];
    while let Some((i, j)) = todo.pop() {
        if j - i < 2 {
            continue;
        }
        let k = pick[i * n + j];
        out.push([i, k, j]);
        todo.extend([(k, j), (i, k)]);
    }
    Some(out)
}

/// A flat polygon as faces: faces_from_corners, or where that leaves a sliver, the triangulation whose thinnest triangle is
/// fattest; a Thin refusal at the sliver when that one has a sliver too (or the outline can't be cut).
pub fn flat_faces(poly: &Poly, what: &str) -> Result<Arc<Mesh>, Stop> {
    flat_cut(poly, false, what)
}

/// flat_faces; with `thin_too` a triangulation with slivers is taken where there is none without (the caller judges them once all
/// is made, by the flat face they lie in: hull/thin.rs).
pub fn flat_cut(poly: &Poly, thin_too: bool, what: &str) -> Result<Arc<Mesh>, Stop> {
    let (first, thin) = match faces_from_corners(std::slice::from_ref(poly), what) {
        Ok(faces) => match sliver_in(&faces) {
            None => return Ok(faces),
            at => (at, Some(faces)),
        },
        Err(_) => (None, None),
    };
    let ps: Vec<Vec3> = poly.corners.iter().map(|c| c.pos).collect();
    let [e1, e2] = plane_axes(&unit(&newell(&ps)));
    let flat: Vec<Vec2> = ps.iter().map(|p| [dot(p, &e1), dot(p, &e2)]).collect();
    let least = if thin_too { LEAST_FT / SLIVER_ALTITUDE_FT } else { 1.0 };
    let Some(tris) = fattest_triangulation(&flat, &ps, least) else {
        // Past MAX_SEARCH_CORNERS none is looked for.
        if let Some(faces) = thin.filter(|_| thin_too) {
            return Ok(faces);
        }
        return Err(thin_cut(first.unwrap_or_else(|| scale(&ps.iter().fold([0.0; 3], |a, b| add(&a, b)), 1.0 / ps.len() as f64))));
    };
    let polys: Vec<Poly> = tris.iter().map(|t| Poly { corners: t.iter().map(|k| poly.corners[*k].clone()).collect(), attr: poly.attr.clone() }).collect();
    Ok(faces_from_corners(&polys, what)?)
}

/// A loop of corners in a plane: the corners, and their places in it.
struct Ring {
    corners: Vec<Corner>,
    flat: Vec<Vec2>,
}

/// An old corner inside a patch's new outline, and whether it carries nothing.
struct Inner {
    c: Corner,
    p2: Vec2,
    spare: bool,
}

/// A flat polygon (corners counter-clockwise seen from outside) with holes (rings the other way round, kept triangles of
/// the face standing in them) and old corners `inner` inside it, as faces: the constrained Delaunay triangulation of all
/// of them (build/cdt.rs), the inner corners kept; or, where that leaves a sliver, there are no holes and every inner
/// corner carries nothing, without them (flat_faces). A Thin refusal otherwise, or with `thin_too` (flat_cut) the first with its
/// slivers.
/// function loop_faces(outer: Ring, holes: readonly Ring[], inner: readonly { c: Corner; p2: P2; spare: boolean }[], attr: Uint8Array, what: string): Face[] {
fn loop_faces(outer: Ring, holes: &[Ring], inner: &[Inner], attr: &[u8], thin_too: bool, what: &str) -> Result<Arc<Mesh>, Stop> {
    if inner.is_empty() && holes.is_empty() {
        return flat_cut(&Poly { corners: outer.corners, attr: attr.to_vec() }, thin_too, what);
    }
    let rings = || std::iter::once(&outer).chain(holes);
    let pts: Vec<&Corner> = rings().flat_map(|r| &r.corners).chain(inner.iter().map(|x| &x.c)).collect();
    let p2: Vec<Vec2> = rings().flat_map(|r| r.flat.iter().copied()).chain(inner.iter().map(|x| x.p2)).collect();
    let mut segments: Vec<[u32; 2]> = vec![];
    let mut base = 0;
    for r in rings() {
        let n = r.flat.len() as u32;
        segments.extend((0..n).map(|i| [base + i, base + (i + 1) % n]));
        base += n;
    }
    // The shared flat rebuild (regions.rs rebuild_flat), adding no point: the count and sliver checks below judge it.
    let mut fill = FlatFillOptions {
        keeps: Box::new(|g| inside2(g, &outer.flat) && !holes.iter().any(|h| inside2(g, &h.flat))),
        clear: SNAP_FT,
        most: 0.0,
        grade: false,
        add: Some(false),
        mine: None,
        thin: None,
        free: None,
        with_fixed: None,
        work: None,
    };
    let made = rebuild_flat(&p2, &segments, what, &mut fill).ok().and_then(|kept| {
        // A disc's count, two more for each hole and each corner inside.
        if kept.tris.len() + 2 != base as usize + 2 * holes.len() + 2 * inner.len() {
            return None;
        }
        let polys: Vec<Poly> = kept.tris.iter().map(|t| Poly { corners: t.iter().map(|k| pts[*k as usize].clone()).collect(), attr: attr.to_vec() }).collect();
        faces_from_corners(&polys, what).ok()
    });
    drop(fill);
    let thin = match made {
        Some(made) if sliver_in(&made).is_none() => return Ok(made),
        thin => thin,
    };
    if holes.is_empty() && inner.iter().all(|x| x.spare) {
        return flat_cut(&Poly { corners: outer.corners, attr: attr.to_vec() }, thin_too, what);
    }
    if let Some(made) = thin.filter(|_| thin_too) {
        return Ok(made);
    }
    Err(thin_cut(inner.first().map_or(outer.corners[0].pos, |x| x.c.pos)))
}

/// Corner v's place in region `reg`'s plane.
pub fn flat_at(m: &HullMesh, reg: &Region, v: u32) -> Vec2 {
    flat_of(reg, &m.pos[v as usize])
}

/// The distance from p to segment a-b, and the parameter along a-b of the nearest point of its line.
#[derive(Clone, Copy)]
pub struct FootOnResult {
    pub t: f64,
    pub d: f64,
}

pub fn foot_on(p: &Vec2, a: &Vec2, b: &Vec2) -> FootOnResult {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 { ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2 } else { 0.0 };
    let c = js_max(0.0, js_min(1.0, t));
    FootOnResult { t, d: hypot2(p[0] - (a[0] + c * dx), p[1] - (a[1] + c * dy)) }
}

/// Whether p is inside the area the directed edges go round (crossing number), or within FUZZ of one of them.
pub fn in_or_on(p: &Vec2, edges: &[[Vec2; 2]]) -> bool {
    let mut inn = false;
    for [a, b] in edges {
        if foot_on(p, a, b).d <= FUZZ {
            return true;
        }
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < ((b[0] - a[0]) * (p[1] - a[1])) / (b[1] - a[1]) + a[0] {
            inn = !inn;
        }
    }
    inn
}

/// Whether segment p-q reaches into triangle `tri` (counter-clockwise) anywhere but at one of its corners: the segment clipped
/// to the triangle grown by FUZZ (Cyrus-Beck), unless all that is left lies at one corner.
pub fn reaches(p: &Vec2, q: &Vec2, tri: &[Vec2; 3]) -> bool {
    let (mut t0, mut t1) = (0.0, 1.0);
    let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
    for k in 0..3 {
        let (a, b) = (&tri[k], &tri[(k + 1) % 3]);
        let el = hypot2(b[0] - a[0], b[1] - a[1]);
        if !(el > 0.0) {
            return false;
        }
        // Inward, for a counter-clockwise triangle.
        let (nx, ny) = (-(b[1] - a[1]) / el, (b[0] - a[0]) / el);
        let num = (p[0] - a[0]) * nx + (p[1] - a[1]) * ny + FUZZ;
        let den = dx * nx + dy * ny;
        if den == 0.0 {
            if num < 0.0 {
                return false;
            }
            continue;
        }
        let t = -num / den;
        if den > 0.0 {
            t0 = js_max(t0, t);
        } else {
            t1 = js_min(t1, t);
        }
        if t0 > t1 {
            return false;
        }
    }
    let ends = [t0, t1].map(|t| [p[0] + dx * t, p[1] + dy * t]);
    !tri.iter().any(|c| ends.iter().all(|e| hypot2(e[0] - c[0], e[1] - c[1]) <= 2.0 * FUZZ))
}

/// Where two segments meet: s along the first, t along the second, and the point in space.
struct Hit {
    s: f64,
    t: f64,
    pos: Vec3,
}

/// Where segment a0-a1 (at A0-A1 in space) meets segment b0-b1 (B0-B1), within FUZZ: each end of one lying on the other
/// (that end, exactly; the first segment's ends first, so where ends of both coincide the first's is kept), else their
/// crossing, placed along the first. Two segments along one line meet at the ends that lie on the other.
fn meets([a0, a1]: [&Vec2; 2], [pa0, pa1]: [&Vec3; 2], [b0, b1]: [&Vec2; 2], [pb0, pb1]: [&Vec3; 2]) -> Vec<Hit> {
    let mut out: Vec<Hit> = vec![];
    if (0..2).any(|k| js_min(a0[k], a1[k]) > js_max(b0[k], b1[k]) + FUZZ || js_min(b0[k], b1[k]) > js_max(a0[k], a1[k]) + FUZZ) {
        return out;
    }
    // One segment's end on the other: s or t is that end's (0 or 1), the other the foot's; not where a hit is already.
    let mut put = |f: FootOnResult, s: Option<f64>, t: Option<f64>, pos: &Vec3| {
        if f.d <= FUZZ && !out.iter().any(|o| distance(&o.pos, pos) <= FUZZ) {
            let along = js_max(0.0, js_min(1.0, f.t));
            out.push(Hit { s: s.unwrap_or(along), t: t.unwrap_or(along), pos: *pos });
        }
    };
    put(foot_on(a0, b0, b1), Some(0.0), None, pa0);
    put(foot_on(a1, b0, b1), Some(1.0), None, pa1);
    put(foot_on(b0, a0, a1), None, Some(0.0), pb0);
    put(foot_on(b1, a0, a1), None, Some(1.0), pb1);
    if !out.is_empty() {
        return out;
    }
    let o = [orient2(b0, b1, a0), orient2(b0, b1, a1), orient2(a0, a1, b0), orient2(a0, a1, b1)];
    if crossing(o) {
        let s = o[0] / (o[0] - o[1]);
        out.push(Hit { s, t: o[2] / (o[2] - o[3]), pos: [0, 1, 2].map(|k: usize| pa0[k] + s * (pa1[k] - pa0[k])) });
    }
    out
}

/// A node of a patch's new outline: its place in space and in the plane, and the old corner it is.
struct Node {
    pos: Vec3,
    p2: Vec2,
    v: Option<u32>,
}

/// The nodes of a patch, one for each place.
struct Nodes<'a> {
    m: &'a HullMesh,
    reg: &'a Region,
    list: Vec<Node>,
    at: HashMap<PosKey, usize>,
}

impl Nodes<'_> {
    fn node(&mut self, pos: &Vec3) -> usize {
        let k = pos_key(pos);
        if let Some(i) = self.at.get(&k) {
            return *i;
        }
        let v = keys_of(self.m, self.reg).get(&k).copied();
        self.list.push(Node { pos: *pos, p2: v.map_or_else(|| flat_of(self.reg, pos), |v| flat_at(self.m, self.reg, v)), v });
        self.at.insert(k, self.list.len() - 1);
        self.list.len() - 1
    }
}

/// The loops a set of directed edges (node numbers, from and to) closes into, each a list of nodes with the area on its left;
/// where several edges leave one node, the first clockwise from the way in is taken, so loops that touch at a point come apart
/// there. Where an edge leads nowhere, the node it stops at instead.
fn trace_loops(edges: &JsSet<(usize, usize)>, nodes: &[Node]) -> Result<Vec<Vec<usize>>, usize> {
    let mut leaving: HashMap<usize, Vec<usize>> = HashMap::new();
    for &(a, b) in edges.iter() {
        leaving.entry(a).or_default().push(b);
    }
    let mut used: HashSet<(usize, usize)> = HashSet::new();
    let mut loops = vec![];
    for &first in edges.iter() {
        if !used.insert(first) {
            continue;
        }
        let start = first.0;
        let mut out = vec![start];
        let mut cur = first;
        let mut guard = 0;
        loop {
            if guard > edges.len() {
                return Err(start);
            }
            guard += 1;
            let (a, b) = cur;
            if b == start {
                break;
            }
            let ways: Vec<usize> = leaving.get(&b).into_iter().flatten().copied().filter(|x| !used.contains(&(b, *x))).collect();
            let Some(&one) = ways.first() else { return Err(b) };
            let mut pick = one;
            if ways.len() > 1 {
                let pb = nodes[b].p2;
                let angle = |x: usize| atan2(nodes[x].p2[1] - pb[1], nodes[x].p2[0] - pb[0]);
                let back = angle(a);
                let mut best_turn = f64::INFINITY;
                for w in ways {
                    let mut turn = back - angle(w);
                    while turn <= 0.0 {
                        turn += 2.0 * PI;
                    }
                    while turn > 2.0 * PI {
                        turn -= 2.0 * PI;
                    }
                    if turn < best_turn {
                        best_turn = turn;
                        pick = w;
                    }
                }
            }
            used.insert((b, pick));
            out.push(b);
            cur = (b, pick);
        }
        loops.push(out);
    }
    Ok(loops)
}

/// One region's new outline, loop after loop: its corners, their places in the plane, its edges there, and the cut's segments
/// (index pairs into it, the outline's inside on their left).
pub struct Outline {
    pub p: Vec<Vec3>,
    pub flat: Vec<Vec2>,
    pub edges2: Vec<[Vec2; 2]>,
    pub chain: Vec<[usize; 2]>,
    /// Runs of the cut outside the old outline (a concave edge's cove or chamfer adds to the face beside it).
    pub added: Vec<OutlineAdded>,
    /// Corners of the new outline lying inside an old outline edge that end no segment of the cut (indices into p).
    pub pins: Vec<usize>,
}

impl Outline {
    /// Whether a point of the plane is inside it, in none of its holes (crossing number).
    pub fn holds(&self, p: &Vec2) -> bool {
        self.edges2.iter().filter(|[b, a]| (a[1] > p[1]) != (b[1] > p[1]) && p[0] < ((b[0] - a[0]) * (p[1] - a[1])) / (b[1] - a[1]) + a[0]).count() % 2 == 1
    }
}

/// A run of the cut outside the old outline: its segments (indices into chain) and the triangle holding the old outline edge
/// where it starts, whose patch takes the run's area in; the old outline edges the run goes round (indices into the region's
/// sides, in its order, from the one the run starts on to the one it ends on), and the run's first and last points (indices into
/// p).
pub struct OutlineAdded {
    pub segs: Vec<usize>,
    pub tri: u32,
    pub span: Vec<usize>,
    pub from: usize,
    pub to: usize,
}

/// A patch: triangles of one region made again together, and the UV, normal and trailer each of their corners has.
pub struct Patch<'a> {
    pub tris: Vec<u32>,
    pub data: JsMap<u32, &'a Corner>,
}

impl<'a> Patch<'a> {
    /// All triangles of one face. Where corners at one point carry unlike data, the last one's stand in `data`: a cut by the
    /// outline reads them from the triangles.
    pub fn whole(plan: &'a Plan, tris: &[u32]) -> Patch<'a> {
        let mut data = JsMap::new();
        for t in tris.iter().map(|t| &plan.m.tris[*t as usize]) {
            t.v.iter().zip(&t.c).for_each(|(x, c)| {
                data.set(*x, c);
            });
        }
        Patch { tris: tris.to_vec(), data }
    }
}

/// How a patch is cut into triangles again.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PatchBy {
    /// With the fattest triangles, its inner corners kept; refused where one is thin.
    Fattest,
    /// The same, thin ones taken where there is no cut without.
    ThinToo,
    /// By its outline alone, as one face (hull/recut.rs): no corner inside but on hidden lines, thin or not.
    Outline,
}

/// Whether triangle t's corners agree with the corner data a patch has so far.
pub fn agrees(t: &MeshTri, data: &JsMap<u32, &Corner>) -> bool {
    t.v.iter().zip(&t.c).all(|(x, c)| data.get(x).is_none_or(|d| same_corner_data(d, c)))
}

/// The triangles `cut` grouped into patches: joined across edges, each triangle taken in only where its corners carry the same
/// data as the patch has at each shared corner (push-pull's rule) and it is in the same flat part of the face (`part`; all one
/// in a flat face), in triangle order.
pub fn patches_of<'a>(plan: &'a Plan, cut: &BTreeSet<u32>, part: &dyn Fn(u32) -> u32) -> Vec<Patch<'a>> {
    let tris = &plan.m.tris;
    let mut taken: HashSet<u32> = HashSet::new();
    let mut out = vec![];
    for &t0 in cut {
        if !taken.insert(t0) {
            continue;
        }
        let mut p = Patch { tris: vec![t0], data: JsMap::new() };
        let own = |p: &mut Patch<'a>, t: u32| {
            let t = &tris[t as usize];
            for (x, c) in t.v.iter().zip(&t.c) {
                p.data.set(*x, c);
            }
        };
        own(&mut p, t0);
        let mut q = 0;
        while q < p.tris.len() {
            let v = tris[p.tris[q] as usize].v;
            for k in 0..3 {
                for &j in plan.on(key_of(v[k], v[(k + 1) % 3])) {
                    if taken.contains(&j) || !cut.contains(&j) || part(j) != part(t0) || !agrees(&tris[j as usize], &p.data) {
                        continue;
                    }
                    taken.insert(j);
                    p.tris.push(j);
                    own(&mut p, j);
                }
            }
            q += 1;
        }
        out.push(p);
    }
    out
}

/// The ids of the corners of region `reg`'s triangles by position, kept between widths.
pub fn keys_of<'a>(m: &HullMesh, reg: &'a Region) -> &'a HashMap<PosKey, u32> {
    reg.keys.get_or_init(|| reg.tris.iter().flat_map(|t| m.tris[*t as usize].v).map(|v| (pos_key(&m.pos[v as usize]), v)).collect())
}

/// Whether corner v carries nothing a flat face needs (push-pull's carriesNothing).
fn spare(plan: &Plan, reg: &Region, v: u32) -> bool {
    let round: Vec<&MeshTri> = plan.round(v).iter().map(|t| &plan.m.tris[*t as usize]).collect();
    carries_nothing(&round, v, &|id| flat_at(&plan.m, reg, id))
}

/// What cut_patch gives: the patch's faces and the new corners lying inside the cut's segments (by segment), or the triangles
/// beside the patch that must be made again too.
pub enum CutPatchResult {
    Faces { faces: Vec<Arc<Mesh>>, on_cut: Vec<(usize, Vec3)> },
    More(Vec<u32>),
}

/// A patch's new loops (nodes, the area on their left seen from outside) cut into triangles again as one face for each outer
/// loop, with its holes; and where a hidden line of the patch meets the cut, by the cut's segment. A thin_cut refusal where that
/// can't be done.
fn outline_faces(plan: &Plan, reg: &Region, patch: &Patch<'_>, nodes: &[Node], loops: &[Vec<usize>], o: &Outline, what: &str) -> Result<(Vec<Arc<Mesh>>, Vec<(usize, Vec3)>), Stop> {
    let m = &*plan.m;
    // The patch as a mesh of its own, its points first and then the new ones.
    let mut local: HashMap<u32, u32> = HashMap::new();
    let mut old = HullMesh { pos: vec![], tris: vec![] };
    for t in patch.tris.iter().map(|t| &m.tris[*t as usize]) {
        let v = t.v.map(|v| {
            *local.entry(v).or_insert_with(|| {
                old.pos.push(m.pos[v as usize]);
                old.pos.len() as u32 - 1
            })
        });
        old.tris.push(MeshTri { v, quad_of: None, ..t.clone() });
    }
    let all: Vec<u32> = (0..old.tris.len() as u32).collect();
    let mut pos = old.pos.clone();
    let mut names: HashMap<usize, u32> = HashMap::new();
    // Each loop as places and names; one that comes back to a node is two there.
    let mut outers: Vec<(f64, Vec<Vec2>, Vec<Vec<u32>>)> = vec![];
    let mut holes: Vec<(Vec<Vec2>, Vec<u32>)> = vec![];
    let mut parts: Vec<Vec<usize>> = vec![];
    for l in loops {
        let mut path: Vec<usize> = vec![];
        for n in l {
            if let Some(k) = path.iter().position(|x| x == n) {
                parts.push(path.split_off(k));
            }
            path.push(*n);
        }
        parts.push(path);
    }
    for l in parts {
        let flat: Vec<Vec2> = l.iter().map(|n| nodes[*n].p2).collect();
        let twice: f64 = (1..flat.len().max(2) - 1).map(|i| orient2(&flat[0], &flat[i], &flat[i + 1])).sum();
        if twice.abs() <= FUZZ * FUZZ {
            continue;
        }
        // Stored loops run the other way.
        let ids = l.iter().rev().map(|n| {
            *names.entry(*n).or_insert_with(|| {
                let node = &nodes[*n];
                node.v.and_then(|v| local.get(&v).copied()).unwrap_or_else(|| {
                    pos.push(node.pos);
                    pos.len() as u32 - 1
                })
            })
        }).collect();
        if twice > 0.0 { outers.push((twice, flat, vec![ids])) } else { holes.push((flat, ids)) }
    }
    for (flat, ids) in holes {
        let round = outers.iter_mut().filter(|x| inside2(&flat[0], &x.1)).min_by(|a, b| a.0.total_cmp(&b.0));
        let Some(x) = round else { return Err(thin_cut(pos[ids[0] as usize])) };
        x.2.push(ids);
    }
    let lines = hidden_lines(&old, &all);
    let (mut faces, mut on_cut) = (vec![], vec![]);
    for (_, _, loops) in outers {
        let place = pos[loops[0][0] as usize];
        let cut = cut_again(&OldFace { m: &old, tris: &all }, &NewOutline { loops: &loops, lines: &lines, pos: &pos }, what).map_err(|_| thin_cut(place))?;
        // Beside the cut is a strip, which takes the point in. Any other side has a face on it that wouldn't.
        for (_, p) in &cut.border {
            let q = flat_of(reg, p);
            let Some(ci) = o.chain.iter().position(|[i, j]| foot_on(&q, &o.flat[*i], &o.flat[*j]).d <= FUZZ) else { return Err(thin_cut(*p)) };
            on_cut.push((ci, *p));
        }
        let mut made = HullMesh { pos: pos.clone(), tris: vec![] };
        cut.put_in(&mut made, pos.len());
        faces.push(mesh_faces(&made, None, Some(what)).map_err(|_| thin_cut(place))?);
    }
    Ok((faces, on_cut))
}

/// One patch of region r cut to the region's new outline: the patch's outline (the edges of its triangles no other of
/// them has) and the cut's segments, each split where they meet; the outline's pieces inside the new outline and the
/// cut's pieces inside the patch are the patch's new edges, closed into loops and triangulated (loop_faces, or outline_faces by `how`); a piece of
/// the old outline inside the new one (where a cove adds to the face) is left out, and the run of the cut outside the
/// old outline that adds that area put in, by the patch holding the run's start. Gives the faces and the new corners
/// lying inside the cut's segments (the strip beside it takes them in too), or the triangles beside the patch that the
/// cut touches inside one of their edges (they must be made again too, or the patch's new corner there would be a
/// T-junction in them).
pub fn cut_patch(plan: &Plan, r: usize, patch: &Patch<'_>, o: &Outline, cut: &BTreeSet<u32>, gone: &dyn Fn(u32) -> bool, how: PatchBy, what: &str) -> Result<CutPatchResult, Stop> {
    let m = &*plan.m;
    let reg = &plan.regions[r];
    let flat = |v: u32| flat_at(m, reg, v);
    let mut nodes = Nodes { m, reg, list: vec![], at: HashMap::new() };
    let in_patch: HashSet<u32> = patch.tris.iter().copied().collect();
    // The patch's outline, counter-clockwise seen from outside: stored clockwise, so v[k+1] to v[k].
    let all: Vec<(u32, u32)> = patch.tris.iter().flat_map(|ti| [0, 1, 2].map(|k: usize| (m.tris[*ti as usize].v[(k + 1) % 3], m.tris[*ti as usize].v[k]))).collect();
    let directed: HashSet<(u32, u32)> = all.iter().copied().collect();
    let outline: Vec<(u32, u32)> = all.into_iter().filter(|(a, b)| a != b && !directed.contains(&(*b, *a))).collect();
    let in_order = |l: &mut Vec<(f64, usize)>| l.sort_by(|x, y| by_number(x.0, y.0));
    // Where the cut's segment ci meets old edge a-b, worked out the same way from either side of the edge, so a patch across a
    // seam gets the same point: how far along the edge from a, how far along the segment, and the place.
    let hits = |a: u32, b: u32, ci: usize| -> Vec<(f64, f64, Vec3)> {
        let (lo, hi) = key_of(a, b);
        let [i, j] = o.chain[ci];
        let l = meets([&flat(lo), &flat(hi)], [plan.pos(lo), plan.pos(hi)], [&o.flat[i], &o.flat[j]], [&o.p[i], &o.p[j]]);
        l.into_iter().map(|h| (if a == lo { h.s } else { 1.0 - h.s }, h.t, h.pos)).collect()
    };
    // Where a pin lies inside old edge a-b, if it does.
    let pinned = |a: u32, b: u32, pi: usize| -> Option<f64> {
        let f = foot_on(&o.flat[pi], &flat(a), &flat(b));
        (f.d <= FUZZ && f.t > 0.0 && f.t < 1.0).then_some(f.t)
    };
    let mut q_splits: Vec<Vec<(f64, usize)>> = vec![vec![]; outline.len()];
    let mut c_splits: Vec<Vec<(f64, usize)>> = vec![vec![]; o.chain.len()];
    let mut more: Vec<u32> = vec![];
    for (qi, &(a, b)) in outline.iter().enumerate() {
        let (ka, kb) = (nodes.node(plan.pos(a)), nodes.node(plan.pos(b)));
        let mut split = |s: f64, key: usize| {
            q_splits[qi].push((s, key));
            let across = plan.on(key_of(a, b)).iter().copied().find(|t| !in_patch.contains(t));
            if let Some(t) = across.filter(|t| plan.region(*t) == Some(r) && !cut.contains(t) && !more.contains(t)) {
                more.push(t);
            }
        };
        for ci in 0..o.chain.len() {
            for (s, t, pos) in hits(a, b, ci) {
                let key = nodes.node(&pos);
                c_splits[ci].push((t, key));
                if key != ka && key != kb {
                    split(s, key);
                }
            }
        }
        for &pi in &o.pins {
            let key = nodes.node(&o.p[pi]);
            if let Some(t) = pinned(a, b, pi).filter(|_| key != ka && key != kb) {
                split(t, key);
            }
        }
    }
    if !more.is_empty() {
        return Ok(CutPatchResult::More(more));
    }
    let q_edges2: Vec<[Vec2; 2]> = outline.iter().map(|(a, b)| [flat(*a), flat(*b)]).collect();
    let mut edges: JsSet<(usize, usize)> = JsSet::new();
    let add_edge = |edges: &mut JsSet<(usize, usize)>, x: usize, y: usize| {
        if x != y && !edges.has(&(x, y)) && !edges.delete(&(y, x)) {
            edges.add((x, y));
        }
    };
    let mid_of = |n: &Nodes<'_>, x: usize, y: usize| -> Vec2 {
        let (p, q) = (n.list[x].p2, n.list[y].p2);
        [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0]
    };
    let sides = reg.sides();
    let old_edge = |k: usize| sides[k];
    // Whether a point lies on an old outline edge that a run of the cut outside the old outline goes round.
    let spanned = |p: &Vec2| {
        o.added.iter().flat_map(|x| &x.span).any(|k| {
            let (a, b) = old_edge(*k);
            foot_on(p, &flat(a), &flat(b)).d <= FUZZ
        })
    };
    // A piece of the old outline inside the new one, not on it, that no run goes round: the corner it leads to (or from).
    let mut inside: Option<u32> = None;
    for (qi, &(a, b)) in outline.iter().enumerate() {
        let rim = plan.on(key_of(a, b)).iter().any(|t| plan.region(*t) != Some(r));
        in_order(&mut q_splits[qi]);
        let run: Vec<usize> = std::iter::once(nodes.node(plan.pos(a))).chain(q_splits[qi].iter().map(|x| x.1)).chain([nodes.node(plan.pos(b))]).collect();
        for k in run.windows(2) {
            let mp = mid_of(&nodes, k[0], k[1]);
            if !in_or_on(&mp, &o.edges2) {
                continue;
            }
            // A piece a run goes round is kept here: the patch at the run's start fills over it (below), and every other patch
            // closes along it as it was.
            if rim && !o.edges2.iter().any(|[p, q]| foot_on(&mp, p, q).d <= FUZZ) && !spanned(&mp) {
                inside.get_or_insert(if gone(b) || !gone(a) { b } else { a });
            } else {
                add_edge(&mut edges, k[0], k[1]);
            }
        }
    }
    if let Some(v) = inside {
        return Err(SohError::new(format!(
            "{what}: the bevel by {} would fill its corner across two parts of the face with different texture or glow; this version can't do that, so leave that edge out",
            at(plan.pos(v))
        ))
        .into());
    }
    for x in o.added.iter().filter(|x| in_patch.contains(&x.tri)) {
        // The patch at the run's start takes the area between the run and the old outline it goes round: the run, then that
        // outline back from the run's end to its start (cancelling the patch's own pieces of it).
        for &ci in &x.segs {
            let (from, to) = (nodes.node(&o.p[o.chain[ci][0]]), nodes.node(&o.p[o.chain[ci][1]]));
            add_edge(&mut edges, from, to);
        }
        let mut keys: Vec<usize> = vec![];
        for (n, &k) in x.span.iter().enumerate() {
            // The nodes along the old edge: its ends and where the cut meets it, worked out as for the patch's outline above.
            let (a, b) = old_edge(k);
            let (ka, kb) = (nodes.node(plan.pos(a)), nodes.node(plan.pos(b)));
            let mut on: Vec<(f64, usize)> = vec![];
            for ci in 0..o.chain.len() {
                for (s, _, pos) in hits(a, b, ci) {
                    on.push((s, nodes.node(&pos)));
                }
            }
            for &pi in &o.pins {
                let key = nodes.node(&o.p[pi]);
                on.extend(pinned(a, b, pi).map(|t| (t, key)));
            }
            on.retain(|x| x.1 != ka && x.1 != kb);
            in_order(&mut on);
            let mut ks: Vec<usize> = std::iter::once(ka).chain(on.iter().map(|x| x.1)).chain([kb]).collect();
            ks.dedup();
            let near = |ks: &[usize], p: &Vec3| ks.iter().position(|key| distance(&nodes.list[*key].pos, p) <= FUZZ);
            if n == x.span.len() - 1 {
                ks.truncate(near(&ks, &o.p[x.to]).map_or(0, |i| i + 1));
            }
            if n == 0 {
                ks.drain(..near(&ks, &o.p[x.from]).unwrap_or(0));
            }
            keys.extend(ks);
            keys.dedup();
        }
        for k in (1..keys.len()).rev() {
            add_edge(&mut edges, keys[k], keys[k - 1]);
        }
    }
    let mut short_cut: Option<Vec3> = None;
    for (ci, [i, j]) in o.chain.iter().enumerate() {
        if o.added.iter().any(|x| x.segs.contains(&ci)) {
            continue;
        }
        in_order(&mut c_splits[ci]);
        let run: Vec<usize> = std::iter::once(nodes.node(&o.p[*i])).chain(c_splits[ci].iter().map(|x| x.1)).chain([nodes.node(&o.p[*j])]).collect();
        for k in run.windows(2) {
            if k[0] == k[1] || !in_or_on(&mid_of(&nodes, k[0], k[1]), &q_edges2) {
                continue;
            }
            add_edge(&mut edges, k[0], k[1]);
            // In a soft face a piece of the cut under 6 mm long (the cut passing close by a corner of this flat part) would leave
            // the strip beside it a sliver, whatever is left of this part (a strip's triangle on that piece is as thin as the
            // piece seen from its far corner, often at half a right angle): too thin, so the part is joined with those beside it
            // (build) and the cut runs straight on there.
            let (a, b) = (&nodes.list[k[0]].pos, &nodes.list[k[1]].pos);
            if reg.soft && !c_splits[ci].is_empty() && distance(a, b) < 2.0 * SLIVER_ALTITUDE_FT {
                short_cut.get_or_insert(mid(a, b));
            }
        }
    }
    if let Some(p) = short_cut {
        return Err(thin_at(p));
    }
    let loops = trace_loops(&edges, &nodes.list).map_err(|n| {
        // Not a sliver (no other width or patch would mend it), so not a Thin: said as it is, at the point the trace stopped.
        SohError::new(format!("{what}: the face by {} can't be cut back cleanly there, as its new outline doesn't close; leave that edge out", at(&nodes.list[n].pos)))
    })?;
    let attr = &m.tris[patch.tris[0] as usize].attr;
    // The triangle where the patch's run outside the old outline starts: the fill's corners carry on its map.
    let fill_from = o.added.iter().map(|x| x.tri).find(|t| in_patch.contains(t));
    let corner = |pos: &Vec3, v: Option<u32>| -> Corner {
        match v.and_then(|v| patch.data.get(&v)) {
            Some(d) => Corner { pos: *pos, ..(*d).clone() },
            None => corner_in(m, &patch.tris, pos, fill_from),
        }
    };
    let on_loops: HashSet<usize> = loops.iter().flatten().copied().collect();
    // Where the cut's segments get corners inside them.
    let mut on_cut = vec![];
    for (ci, [i, j]) in o.chain.iter().enumerate() {
        let ends = [pos_key(&o.p[*i]), pos_key(&o.p[*j])];
        for (_, key) in &c_splits[ci] {
            let pos = nodes.list[*key].pos;
            if !ends.contains(&pos_key(&pos)) && on_loops.contains(key) {
                on_cut.push((ci, pos));
            }
        }
    }
    if how == PatchBy::Outline {
        let (faces, more) = outline_faces(plan, reg, patch, &nodes.list, &loops, o, what)?;
        on_cut.extend(more);
        return Ok(CutPatchResult::Faces { faces, on_cut });
    }
    // Loops round the patch's new area (counter-clockwise), and holes in it where kept triangles stand inside (the inner cells of
    // a gridded cap whose whole rim is bevelled, say), each with the outer loop it lies in.
    let mut outers: Vec<(Ring, Vec<Ring>)> = vec![];
    let mut holes: Vec<Ring> = vec![];
    for l in &loops {
        let places: Vec<Vec2> = l.iter().map(|k| nodes.list[*k].p2).collect();
        let mut twice = 0.0;
        for i in 0..places.len() {
            twice += orient2(&[0.0, 0.0], &places[i], &places[(i + 1) % places.len()]);
        }
        if twice.abs() <= FUZZ * FUZZ {
            continue;
        }
        let ring = Ring { corners: l.iter().map(|k| corner(&nodes.list[*k].pos, nodes.list[*k].v)).collect(), flat: places };
        if twice > 0.0 {
            outers.push((ring, vec![]));
        } else {
            holes.push(ring);
        }
    }
    for h in holes {
        match outers.iter_mut().find(|x| inside2(&h.flat[0], &x.0.flat)) {
            Some(x) => x.1.push(h),
            None => return Err(thin_at(h.corners[0].pos)),
        }
    }
    let mut faces = vec![];
    for (ring, hs) in outers {
        // The patch's own corners left inside this loop: kept, or left out where that leaves slivers and they carry nothing.
        let mut inner: Vec<Inner> = vec![];
        for &v in patch.data.keys() {
            if nodes.at.get(&pos_key(plan.pos(v))).is_some_and(|k| on_loops.contains(k)) || gone(v) {
                continue;
            }
            let p2 = flat(v);
            if !inside2(&p2, &ring.flat) || hs.iter().any(|h| inside2(&p2, &h.flat)) {
                continue;
            }
            inner.push(Inner { c: corner(plan.pos(v), Some(v)), p2, spare: spare(plan, reg, v) });
        }
        faces.push(loop_faces(ring, &hs, &inner, attr, how == PatchBy::ThinToo, what)?);
    }
    Ok(CutPatchResult::Faces { faces, on_cut })
}
