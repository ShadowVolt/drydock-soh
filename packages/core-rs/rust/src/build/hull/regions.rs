// SPDX-License-Identifier: MIT
//! The flat regions of a welded mesh, and one region cut into triangles again (build/hull/regions.ts): over its own
//! outline alone, or with points added where a triangle would be thin.

// The comparisons are the original's, NaN and all.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::build::cdt::{blocked, circle_middle, middle, orient, refine, sorted3, triangulate, Fatten, Work};
use crate::build::hull::kernel::{bary_corner, plane_axes, SNAP_FT};
use crate::checks::diagnostics_shape::is_sliver;
use crate::geometry::rasterise::tri_collapsed;
use crate::js::jsmath::{asin, hypot2};
use crate::js::jsnum::{js_max, js_min};
use crate::js::map::JsMap;
use crate::model::index::QuickMap;
use crate::vec3::{add, cross, dot, length as len, scale, sub};
use std::cmp::Ordering;
use std::collections::HashSet;
use crate::build::hull::kernel::{Corner, HullMesh, MeshTri};
use crate::format::errors::SohError;
use crate::geometry::rasterise::FUZZ;
use crate::js::map::JsSet;
use crate::planned::Makers;
use crate::vec3::{Vec2, Vec3};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// How far a corner may be from a region's plane: a tenth of FUZZ, as the union's repair takes a plane.
pub const PLANE_FT: f64 = FUZZ / 10.0;

/// What rebuildFlat needs to know of the region.
pub struct FlatFillOptions<'a> {
    /// Whether a point is in the region: triangles whose middle isn't are left out, and no point is added outside.
    pub keeps: Box<dyn Fn(&Vec2) -> bool + 'a>,
    /// The nearest a point added may be to a segment or to another point, whatever the triangle's size.
    pub clear: f64,
    /// The most points it may add.
    pub most: f64,
    /// Whether points are added for needles (a corner under NEEDLE_DEG), graded from the outline's spacing (the union), or only where a triangle would be a sliver (build/cdt.ts refine).
    pub grade: bool,
    /// False: no point is added, whatever the triangles are (push-pull and the bevel's loop faces, which keep the outline's own points and judge the triangles themselves; the imprint where it isn't asked to fatten).
    pub add: Option<bool>,
    /// Which triangles of a cut are the region's, given the points they index: by default those whose middle `keeps` allows.
    pub mine: Option<Box<dyn Fn(&[u32; 3], &[Vec2]) -> bool + 'a>>,
    /// Which triangles points are added for: slivers as faceFaults counts them (sliver2) by default.
    pub thin: Option<Box<dyn Fn(&Vec2, &Vec2, &Vec2) -> bool + 'a>>,
    /// Where a point may be added, given those added already.
    pub free: Option<Box<dyn Fn(&Vec2, &[Vec2]) -> bool + 'a>>,
    /// Whether to give back `fixed` too (the imprint reads it).
    pub with_fixed: Option<bool>,
    /// Work left, shared between calls (build/cdt.ts refine's `work`); without `grade` only.
    pub work: Option<Work>,
}


/// A flat region triangulated again: its points (those given, then any added inside), its triangles, and, when asked for (withFixed), whether the edge between two points is a segment or part of one.
#[derive(Clone)]
pub struct FlatFill {
    pub points: Vec<Vec2>,
    pub tris: Vec<[u32; 3]>,
    pub fixed: Option<HashSet<(u32, u32)>>,
}

/// flatRegions' tolerances, each with the default above.
#[derive(Default)]
pub struct RegionOptions<'a> {
    pub same_field: Option<f64>,
    pub normal_bend: Option<f64>,
    pub plane: Option<f64>,
    pub nearly_flat: Option<RegionOptionsNearlyFlat<'a>>,
    pub field: Option<bool>,
}

pub struct RegionOptionsNearlyFlat<'a> {
    pub of: Box<dyn Fn(u32) -> bool + 'a>,
    pub plane: f64,
}

/// Options for rebuildRegion.
#[derive(Clone, Default)]
pub struct RebuildOptions {
    /// Points added for needles, graded (rebuildFlat's `grade`); otherwise only where a sliver would be left.
    pub grade: Option<bool>,
    /// The most points added inside (twice the outline's points and 16 by default).
    pub most: Option<f64>,
    /// Corners inside the region to keep (ids).
    pub keep: Option<JsSet<u32>>,
    /// Edges that must stay edges, each a pair of corner ids on the outline or kept (a line imprinted across the region, say).
    pub lines: Option<Vec<[u32; 2]>>,
    /// The nearest a point added may be to the outline, a line or another point (SNAP_FT, the sliver line, by default).
    pub clear: Option<f64>,
    /// How far the new triangles' area in the plane may be from the old, as a share of it (1e-9 by default).
    pub cover: Option<f64>,
    /// Work left, shared between calls (rebuildFlat's `work`).
    pub work: Option<Work>,
}


/// A region rebuilt: its new triangles, the points added inside it (the first has id m.pos.length), and how many of the triangles are slivers.
#[derive(Clone)]
pub struct Rebuilt {
    pub tris: Vec<MeshTri>,
    pub added: Vec<Vec3>,
    pub slivers: f64,
}

/// A corner under this many degrees makes a triangle a needle.
pub const NEEDLE_DEG: f64 = 10.0;
/// The most rounds of adding points.
const ROUNDS: usize = 24;
/// How clear of other points and of segments an added point is, as a share of its triangle's circle.
const POINT_CLEAR: f64 = 0.7;
const SEGMENT_CLEAR: f64 = 0.35;

/// How far apart UVs and normals may be and still go on over an edge as one field.
pub const SAME_FIELD: f64 = 1e-6;
/// How far a normal may be from its neighbor's field: smooth shading bends a little inside a flat region.
pub const NORMAL_BEND: f64 = 0.02;

fn dist(a: &Vec2, b: &Vec2) -> f64 {
    hypot2(a[0] - b[0], a[1] - b[1])
}

/// The smallest corner of a triangle, in degrees; 0 for one with two corners together.
pub fn min_angle_deg(a: &Vec2, b: &Vec2, c: &Vec2) -> f64 {
    let (la, lb, lc) = (dist(b, c), dist(c, a), dist(a, b));
    let s = js_min(js_min(la, lb), lc);
    if !(s > 0.0) {
        return 0.0;
    }
    let other = if s == la {
        lb * lc
    } else if s == lb {
        lc * la
    } else {
        la * lb
    };
    (asin(js_min(1.0, orient(a, b, c).abs() / other)) * 180.0) / std::f64::consts::PI
}

pub(crate) fn segment_dist(q: &Vec2, a: &Vec2, b: &Vec2) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 { js_max(0.0, js_min(1.0, ((q[0] - a[0]) * dx + (q[1] - a[1]) * dy) / l2)) } else { 0.0 };
    hypot2(q[0] - a[0] - t * dx, q[1] - a[1] - t * dy)
}

/// rebuild_flat with `grade`: a point at the middle of a needle's circle, or half way there, round by round, each clear of
/// the points and segments by a share of the circle, so the triangles grow away from the outline.
fn fill_flat(points: &[Vec2], segments: &[[u32; 2]], what: &str, o: &FlatFillOptions<'_>) -> Result<FlatFill, SohError> {
    let mut pts = points.to_vec();
    let at = |i: u32| &points[i as usize];
    let inside = |ts: &[[u32; 3]], pts: &[Vec2]| -> Vec<[u32; 3]> { ts.iter().filter(|t| (o.keeps)(&middle(t, pts))).copied().collect() };
    let mut cut = triangulate(&pts, segments, what)?;
    let mut tris = inside(&cut.tris, &pts);
    let mut stuck: HashSet<[u32; 3]> = HashSet::new();
    let added = |pts: &[Vec2]| (pts.len() - points.len()) as f64;
    for _ in 0..ROUNDS {
        if !(added(&pts) < o.most) {
            break;
        }
        let mut bad: Vec<([u32; 3], f64)> = vec![];
        for t in tris.iter().filter(|t| !stuck.contains(&sorted3(t))) {
            let angle = min_angle_deg(&pts[t[0] as usize], &pts[t[1] as usize], &pts[t[2] as usize]);
            if angle < NEEDLE_DEG {
                bad.push((*t, angle));
            }
        }
        bad.sort_by(|x, y| x.1.partial_cmp(&y.1).unwrap_or(Ordering::Equal).then(x.0.cmp(&y.0)));
        let before = pts.len();
        for (t, _) in &bad {
            if added(&pts) >= o.most {
                break;
            }
            let [a, b, c] = t.map(|i| pts[i as usize]);
            let k = circle_middle(&a, &b, &c).map(|m| (m, dist(&m, &a)));
            let g = middle(t, &pts);
            let spot = k.and_then(|(m, r)| {
                [1.0, 0.5].into_iter().find_map(|f| {
                    let q = [g[0] + f * (m[0] - g[0]), g[1] + f * (m[1] - g[1])];
                    let r = f * r;
                    let near = |a: &Vec2, b: &Vec2| {
                        let l = dist(a, b);
                        js_max(js_max(o.clear, SEGMENT_CLEAR * js_min(r, l)), (o.clear * l) / r)
                    };
                    let free = (o.keeps)(&q)
                        && !blocked(points, segments, &g, &q)
                        && !segments.iter().any(|[i, j]| segment_dist(&q, at(*i), at(*j)) < near(at(*i), at(*j)))
                        && !pts.iter().any(|p| dist(p, &q) < js_max(o.clear, POINT_CLEAR * r));
                    free.then_some(q)
                })
            });
            match spot {
                Some(q) => pts.push(q),
                // Another point of this round in its circle may do for it: it is tried again then.
                None if pts[before..].iter().any(|p| k.is_some_and(|(m, r)| dist(p, &m) < r)) => {}
                None => {
                    stuck.insert(sorted3(t));
                }
            }
        }
        if pts.len() == before {
            break;
        }
        cut = triangulate(&pts, segments, what)?;
        tris = inside(&cut.tris, &pts);
    }
    Ok(FlatFill { points: pts, tris, fixed: (o.with_fixed == Some(true)).then_some(cut.fixed) })
}

/// What a triangle's corners carry at point `p` in its plane, past its edges too.
pub fn field_corner(src: &[Corner; 3], p: &Vec3) -> Corner {
    let [wa, wb] = field_weights(&[src[0].pos, src[1].pos, src[2].pos], p);
    Corner { pos: *p, ..bary_corner(src, &[wa, wb, 1.0 - wa - wb]) }
}

/// The weights of a triangle's first two corners at a point in its plane.
pub(crate) fn field_weights([a, b, c]: &[Vec3; 3], p: &Vec3) -> [f64; 2] {
    let n = cross(&sub(b, a), &sub(c, a));
    let n2 = dot(&n, &n);
    [dot(&cross(&sub(c, b), &sub(p, b)), &n) / n2, dot(&cross(&sub(a, c), &sub(p, c)), &n) / n2]
}

/// A triangle's corners where the mesh has them.
pub fn corners_of(m: &HullMesh, i: u32) -> [Corner; 3] {
    let t = &m.tris[i as usize];
    std::array::from_fn(|k| crate::build::hull::kernel::placed(m, t, k))
}

/// The triangle across each side of each triangle (side k runs from corner k to the next): None at an open edge and where
/// more than two meet.
pub struct Neighbors {
    of: Vec<[u32; 3]>,
}

impl Neighbors {
    pub fn across(&self, i: u32, k: usize) -> Option<u32> {
        Some(self.of[i as usize][k]).filter(|j| *j != u32::MAX)
    }
}

pub fn neighbors(m: &HullMesh) -> Neighbors {
    const TWICE: u32 = u32::MAX;
    let key = |a: u32, b: u32| u64::from(a) << 32 | u64::from(b);
    let mut dir: QuickMap<u64, u32> = QuickMap::default();
    for (i, t) in m.tris.iter().enumerate() {
        for k in 0..3 {
            dir.entry(key(t.v[k], t.v[(k + 1) % 3])).and_modify(|x| *x = TWICE).or_insert(i as u32);
        }
    }
    let of = m.tris.iter().map(|t| {
        std::array::from_fn(|k| {
            let (a, b) = (t.v[k], t.v[(k + 1) % 3]);
            if dir.get(&key(a, b)) == Some(&TWICE) { TWICE } else { dir.get(&key(b, a)).copied().unwrap_or(TWICE) }
        })
    });
    Neighbors { of: of.collect() }
}

/// What makes a triangle part of a seed's region: how far its corners may be from the seed's plane, whether the two must
/// face the very same way, and how closely UVs and normals must go on over the edge between.
struct Fit<'m> {
    m: &'m HullMesh,
    normal: &'m [Option<Vec3>],
    same: f64,
    bend: f64,
    field: bool,
}

impl Fit<'_> {
    /// Whether triangle `j`, over side `k` of triangle `i`, goes on the region of `seed`.
    fn fits(&self, seed: usize, plane: f64, exact: bool, i: usize, k: usize, j: usize) -> bool {
        let m = self.m;
        let (Some(n), Some(nj)) = (&self.normal[seed], &self.normal[j]) else { return false };
        let (ti, tj, first) = (&m.tris[i], &m.tris[j], &m.tris[seed]);
        let at = |g: u32| &m.pos[g as usize];
        let d = dot(n, at(first.v[0]));
        if !(if exact { dot(n, nj) >= 1.0 - 1e-9 } else { dot(n, nj) > 0.0 }) || tj.attr != first.attr {
            return false;
        }
        let near = |a: &[f64], b: &[f64], by: f64| !a.iter().zip(b).any(|(a, b)| (a - b).abs() > by);
        let (g0, g1) = (ti.v[k], ti.v[(k + 1) % 3]);
        (0..3).all(|c| {
            let (g, x) = (tj.v[c], &tj.c[c]);
            let p = at(g);
            if (dot(n, p) - d).abs() > plane {
                return false;
            }
            if g == g0 || g == g1 {
                let y = &ti.c[if g == g0 { k } else { (k + 1) % 3 }];
                return near(&y.uv, &x.uv, self.same) && near(&y.normal, &x.normal, self.same) && y.extra == x.extra;
            }
            if !self.field {
                return true;
            }
            // The corner across: what `i` carries, gone on to there. Rounding grows with how far past its own height that is.
            let (p0, e) = (at(g0), sub(at(g1), at(g0)));
            let off = |q: &Vec3| len(&cross(&sub(q, p0), &e)) / len(&e);
            let high = off(at(ti.v[(k + 2) % 3]));
            let tol = self.same * js_max(1.0, if high > 0.0 { off(p) / high } else { f64::INFINITY });
            let [ca, cb, cc] = &ti.c;
            let (uv, normal) = if [ca, cb, cc].iter().all(|y| y.extra == x.extra) {
                let [wa, wb] = field_weights(&ti.v.map(|g| *at(g)), p);
                let wc = 1.0 - wa - wb;
                let v: Vec3 = std::array::from_fn(|k| wa * ca.normal[k] + wb * cb.normal[k] + wc * cc.normal[k]);
                let l = len(&v);
                if !(l > 0.0) {
                    return false;
                }
                ([0, 1].map(|k| wa * ca.uv[k] + wb * cb.uv[k] + wc * cc.uv[k]), scale(&v, 1.0 / l))
            } else {
                let f = field_corner(&corners_of(m, i as u32), p);
                if f.extra != x.extra {
                    return false;
                }
                (f.uv, f.normal)
            };
            near(&uv, &x.uv, tol) && near(&normal, &x.normal, js_max(tol, self.bend))
        })
    }
}

/// The triangle of a region with the most area: the one whose numbers say most about its plane and its field.
pub fn widest(m: &HullMesh, tris: &[u32]) -> u32 {
    let (mut best, mut most) = (tris[0], -1.0);
    for &i in tris {
        let [a, b, c] = m.tris[i as usize].v.map(|g| m.pos[g as usize]);
        let area = len(&cross(&sub(&b, &a), &sub(&c, &a)));
        if area > most {
            (best, most) = (i, area);
        }
    }
    best
}

/// Whether a point is in one of the triangles (counterclockwise), by a grid over them.
struct HolderGrid<'t> {
    tris: &'t [[Vec2; 3]],
    n: usize,
    lo: Vec2,
    hi: Vec2,
    size: Vec2,
    cells: Vec<Vec<u32>>,
}

impl HolderGrid<'_> {
    fn new(tris: &[[Vec2; 3]]) -> HolderGrid<'_> {
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for p in tris.iter().flatten() {
            for k in 0..2 {
                lo[k] = js_min(lo[k], p[k]);
                hi[k] = js_max(hi[k], p[k]);
            }
        }
        let n = ((tris.len() as f64).sqrt().ceil() as usize).max(1);
        let size = [0, 1].map(|k| Some((hi[k] - lo[k]) / n as f64).filter(|s| *s != 0.0 && !s.is_nan()).unwrap_or(1.0));
        let mut g = HolderGrid { tris, n, lo, hi, size, cells: vec![vec![]; n * n] };
        for (i, t) in tris.iter().enumerate() {
            let span = |k: usize| g.cell(js_min(js_min(t[0][k], t[1][k]), t[2][k]), k)..=g.cell(js_max(js_max(t[0][k], t[1][k]), t[2][k]), k);
            let (rows, columns) = (span(1), span(0));
            for r in rows {
                for c in columns.clone() {
                    g.cells[r * n + c].push(i as u32);
                }
            }
        }
        g
    }

    fn cell(&self, x: f64, k: usize) -> usize {
        (((x - self.lo[k]) / self.size[k]).floor() as usize).min(self.n - 1)
    }

    fn holds(&self, q: &Vec2) -> bool {
        if !(0..2).all(|k| q[k] >= self.lo[k] && q[k] <= self.hi[k]) {
            return false;
        }
        self.cells[self.cell(q[1], 1) * self.n + self.cell(q[0], 0)].iter().any(|i| {
            let [a, b, c] = &self.tris[*i as usize];
            orient(a, b, q) >= 0.0 && orient(b, c, q) >= 0.0 && orient(c, a, q) >= 0.0
        })
    }
}

/// Whether a triangle in the plane is a sliver as faceFaults counts one.
pub fn sliver2(a: &Vec2, b: &Vec2, c: &Vec2) -> bool {
    let longest = js_max(js_max(dist(a, b), dist(b, c)), dist(c, a));
    is_sliver(if longest > 0.0 { orient(a, b, c).abs() / longest } else { 0.0 }, longest)
}

/// A flat region triangulated again from its outline.
pub fn rebuild_flat(points: &[Vec2], segments: &[[u32; 2]], what: &str, o: &mut FlatFillOptions<'_>) -> Result<FlatFill, SohError> {
    if o.grade {
        return fill_flat(points, segments, what, o);
    }
    let o = &*o;
    let mine = |t: &[u32; 3], at: &[Vec2]| o.mine.as_ref().map_or_else(|| (o.keeps)(&middle(t, at)), |f| f(t, at));
    let thin = |a: &Vec2, b: &Vec2, c: &Vec2| o.thin.as_ref().map_or_else(|| sliver2(a, b, c), |f| f(a, b, c));
    let with_fixed = o.with_fixed == Some(true);
    let cut = triangulate(points, segments, what)?;
    if let Some(w) = &o.work {
        w.set(w.get() - points.len() as f64);
    }
    let at = |i: u32| &points[i as usize];
    let plain: Vec<[u32; 3]> = cut.tris.iter().filter(|t| mine(t, points)).copied().collect();
    if o.add == Some(false) || !plain.iter().any(|t| thin(at(t[0]), at(t[1]), at(t[2]))) {
        return Ok(FlatFill { points: points.to_vec(), tris: plain, fixed: with_fixed.then_some(cut.fixed) });
    }
    let free = |q: &Vec2, added: &[Vec2]| match &o.free {
        Some(f) => f(q, added),
        None => (o.keeps)(q) && segments.iter().all(|[i, j]| segment_dist(q, at(*i), at(*j)) >= o.clear) && points.iter().chain(added).all(|p| dist(p, q) >= o.clear),
    };
    let mut fatten = Fatten { thin: Box::new(thin), keeps: Box::new(|q| (o.keeps)(q)), free: Box::new(free), most: o.most, work: o.work.clone() };
    let r = refine(points, segments, what, &mut fatten)?;
    let tris = r.tris.iter().filter(|t| mine(t, &r.points)).copied().collect();
    Ok(FlatFill { tris, points: r.points, fixed: with_fixed.then_some(r.fixed) })
}

/// The mesh's flat regions: for each triangle, the lowest index of a triangle of its region.
pub fn flat_regions(m: &HullMesh, o: &RegionOptions<'_>) -> Vec<u32> {
    let plane = o.plane.unwrap_or(PLANE_FT);
    let count = m.tris.len();
    let next = neighbors(m);
    let normal: Vec<Option<Vec3>> = m
        .tris
        .iter()
        .map(|t| {
            if t.v[0] == t.v[1] || t.v[1] == t.v[2] || t.v[2] == t.v[0] {
                return None;
            }
            let [a, b, c] = t.v.map(|g| m.pos[g as usize]);
            let n = cross(&sub(&c, &a), &sub(&b, &a));
            let l = len(&n);
            (l > 0.0 && !tri_collapsed(&[a, b, c])).then(|| scale(&n, 1.0 / l))
        })
        .collect();
    let fit = Fit { m, normal: &normal, same: o.same_field.unwrap_or(SAME_FIELD), bend: o.normal_bend.unwrap_or(NORMAL_BEND), field: o.field.unwrap_or(true) };
    const NONE: u32 = u32::MAX;
    let mut region = vec![NONE; count];
    for seed in 0..count {
        if region[seed] != NONE {
            continue;
        }
        region[seed] = seed as u32;
        if normal[seed].is_none() {
            continue;
        }
        let mut todo = vec![seed as u32];
        while let Some(i) = todo.pop() {
            for k in 0..3 {
                let Some(j) = next.across(i, k).filter(|j| region[*j as usize] == NONE) else { continue };
                if fit.fits(seed, plane, plane <= PLANE_FT, i as usize, k, j as usize) {
                    region[j as usize] = seed as u32;
                    todo.push(j);
                }
            }
        }
    }
    let Some(near) = &o.nearly_flat else { return region };
    // Triangles left alone join a region they nearly lie in: the regions of more than one first, then those of one.
    let mut size = vec![0u32; count];
    region.iter().for_each(|r| size[*r as usize] += 1);
    let mut members: JsMap<u32, Vec<u32>> = JsMap::new();
    region.iter().enumerate().for_each(|(i, r)| members.get_or_set(*r, Vec::new).push(i as u32));
    for many in [true, false] {
        for (&seed, mine) in members.iter_mut() {
            let s = seed as usize;
            if normal[s].is_none() || region[s] != seed || many != (size[s] > 1) {
                continue;
            }
            let mut todo = mine.clone();
            while let Some(i) = todo.pop() {
                for k in 0..3 {
                    let Some(j) = next.across(i, k).filter(|j| *j != seed) else { continue };
                    let u = j as usize;
                    let alone = region[u] == j && size[u] == 1 && normal[u].is_some() && (near.of)(j);
                    if alone && fit.fits(s, near.plane, false, i as usize, k, u) {
                        region[u] = seed;
                        size[s] += 1;
                        size[u] = 0;
                        mine.push(j);
                        todo.push(j);
                    }
                }
            }
        }
    }
    // Each region by its first triangle.
    let mut least = vec![NONE; count];
    for (i, r) in region.iter().enumerate() {
        let l = &mut least[*r as usize];
        *l = (*l).min(i as u32);
    }
    region.iter().map(|r| least[*r as usize]).collect()
}

/// Which of `tris` (triangles in the plane, counter-clockwise) holds point q: the one q is furthest inside, or nearest to being inside where rounding leaves it in none.
pub fn holder_of(tris: &[[Vec2; 3]], q: &Vec2) -> usize {
    let (mut best, mut most) = (0, f64::NEG_INFINITY);
    for (i, [a, b, c]) in tris.iter().enumerate() {
        let area = orient(a, b, c);
        if !(area > 0.0) {
            continue;
        }
        let w = js_min(js_min(orient(a, b, q), orient(b, c, q)), orient(c, a, q)) / area;
        if w > most {
            (best, most) = (i, w);
        }
        if w >= 0.0 {
            break;
        }
    }
    best
}

/// The corner at the point of triangle i of `m` that lies on the line through `p` along `n` (the region's normal): on the triangle's own plane, with what its corners give there.
pub fn held_corner(m: &HullMesh, i: u32, p: &Vec3, n: &Vec3) -> Corner {
    let src = corners_of(m, i);
    let nt = cross(&sub(&src[1].pos, &src[0].pos), &sub(&src[2].pos, &src[0].pos));
    let along = dot(n, &nt);
    let s = if along != 0.0 { dot(&sub(&src[0].pos, p), &nt) / along } else { 0.0 };
    field_corner(&src, &if s.abs() > PLANE_FT { add(p, &scale(n, s)) } else { *p })
}

/// The flat region made of triangles `tris` of `m` (one region of flatRegions, or part of one) triangulated again from its outline, holes and all (see the file comment for what is kept).
pub fn rebuild_region(m: &HullMesh, tris: &[u32], what: &str, o: &RebuildOptions) -> Result<Option<Rebuilt>, SohError> {
    let seed = &m.tris[tris[0] as usize];
    let src = m.tris[widest(m, tris) as usize].v.map(|g| m.pos[g as usize]);
    let nn = cross(&sub(&src[2], &src[0]), &sub(&src[1], &src[0]));
    let nl = len(&nn);
    if !(nl > 0.0) {
        return Ok(None);
    }
    let n = scale(&nn, 1.0 / nl);
    let [e1, e2] = plane_axes(&n);
    let h = dot(&n, &src[0]);
    let to2 = |g: u32| [dot(&m.pos[g as usize], &e1), dot(&m.pos[g as usize], &e2)];
    let turned = !(dot(&cross(&e1, &e2), &n) > 0.0);
    // Its outline: the sides no other triangle of it has the other way round.
    let mut directed: JsSet<(u32, u32)> = JsSet::new();
    let mut corner_at: JsMap<u32, &Corner> = JsMap::new();
    for i in tris {
        let t = &m.tris[*i as usize];
        for k in 0..3 {
            corner_at.get_or_set(t.v[k], || &t.c[k]);
            let e = (t.v[k], t.v[(k + 1) % 3]);
            if directed.has(&e) {
                return Ok(None);
            }
            directed.add(e);
        }
    }
    let outline: Vec<(u32, u32)> = directed.iter().filter(|(x, y)| !directed.has(&(*y, *x))).map(|&(x, y)| if turned { (x, y) } else { (y, x) }).collect();
    let mut ids: JsMap<u32, u32> = JsMap::new();
    let mut put = |g: u32| {
        let next = ids.len() as u32;
        ids.get_or_set(g, || next);
    };
    outline.iter().for_each(|(x, y)| {
        put(*x);
        put(*y);
    });
    corner_at.keys().filter(|g| o.keep.as_ref().is_some_and(|k| k.has(g))).for_each(|g| put(*g));
    let flat: Vec<Vec2> = ids.keys().map(|g| to2(*g)).collect();
    let mut segs: Vec<[u32; 2]> = vec![];
    for (x, y) in outline.iter().copied().chain(o.lines.iter().flatten().map(|l| (l[0], l[1]))) {
        let (Some(a), Some(b)) = (ids.get(&x), ids.get(&y)) else { return Ok(None) };
        segs.push([*a, *b]);
    }
    let old: Vec<[Vec2; 3]> = tris
        .iter()
        .map(|i| {
            let [a, b, c] = m.tris[*i as usize].v.map(to2);
            if turned { [a, b, c] } else { [a, c, b] }
        })
        .collect();
    if old.iter().any(|[a, b, c]| !(orient(a, b, c) > 0.0)) {
        return Ok(None);
    }
    let grid = HolderGrid::new(&old);
    let area = old.iter().fold(0.0, |s, [a, b, c]| s + orient(a, b, c));
    let mut fill = FlatFillOptions {
        keeps: Box::new(|q| grid.holds(q)),
        clear: o.clear.unwrap_or(SNAP_FT),
        most: o.most.unwrap_or((2 * outline.len() + 16) as f64),
        grade: o.grade.unwrap_or(false),
        add: None,
        mine: None,
        thin: None,
        free: None,
        with_fixed: None,
        work: o.work.clone(),
    };
    let r = rebuild_flat(&flat, &segs, what, &mut fill)?;
    let at = |i: u32| &r.points[i as usize];
    let area2 = r.tris.iter().fold(0.0, |s, t| s + orient(at(t[0]), at(t[1]), at(t[2])));
    if !((area2 - area).abs() <= o.cover.unwrap_or(1e-9) * area.abs()) {
        return Ok(None);
    }
    // Every side of the outline is a side of one new triangle, the right way round.
    let made: HashSet<[u32; 2]> = r.tris.iter().flat_map(|t| [[t[0], t[1]], [t[1], t[2]], [t[2], t[0]]]).collect();
    if segs[..outline.len()].iter().any(|[x, y]| !made.contains(&[*x, *y]) || made.contains(&[*y, *x])) {
        return Ok(None);
    }
    let mut corners: Vec<Corner> = ids.keys().filter_map(|g| Some(Corner { pos: m.pos[*g as usize], ..(*corner_at.get(g)?).clone() })).collect();
    let mut added = vec![];
    for q in &r.points[flat.len()..] {
        let p = add(&add(&scale(&e1, q[0]), &scale(&e2, q[1])), &scale(&n, h));
        let c = held_corner(m, tris[holder_of(&old, q)], &p, &n);
        added.push(c.pos);
        corners.push(c);
    }
    let names: Vec<u32> = ids.keys().copied().chain((0..added.len()).map(|j| (m.pos.len() + j) as u32)).collect();
    let mut slivers = 0.0;
    let tris = r.tris.iter().map(|t| {
        if sliver2(at(t[0]), at(t[1]), at(t[2])) {
            slivers += 1.0;
        }
        let v = if turned { *t } else { [t[0], t[2], t[1]] };
        MeshTri { v: v.map(|i| names[i as usize]), c: v.map(|i| corners[i as usize].clone()), attr: seed.attr.clone(), face: seed.face, group: seed.group, quad_of: None }
    });
    Ok(Some(Rebuilt { tris: tris.collect(), added, slivers }))
}
