// SPDX-License-Identifier: MIT
//! The distance between two parts at points in space, and which of them stands out there.

use crate::build::hull::kernel::{closest_on_tri, edge_crossing, segment_distance, Tri};
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::geometry::joins::solid::Solid;
use crate::geometry::section::TOUCH_FT;
use crate::geometry::walls::{boxes_meet, skin_box_dist, Skin};
use crate::js::jsnum::{js_max, js_min};
use crate::vec3::{add, cross, distance, dot, length, lerp, mid, scale, sub, unit_div_over, Bounds, Vec3};
use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::BinaryHeap;

/// Two parts at one point.
#[derive(Clone, Debug)]
pub struct Apart {
    /// The point asked for; without one, halfway between the two nearest places.
    pub at: Vec3,
    /// The nearest place on each part's surface: to the point asked for, or, without one, to the other part.
    pub on_a: Vec3,
    pub on_b: Vec3,
    /// The gap in feet, from the nearer of the two places straight to the other part; below 0, how deep the two lie in each other there; 0 where they touch. Right to 0.05 ft.
    pub ft: f64,
    /// Which one stands out beyond the other there, along the way the surfaces face, and by how much. None where they are level (0.01 ft) or don't face the same way.
    pub stands_out: Option<PartId>,
    pub out_ft: f64,
}

/// How near the deepest place found is to the deepest there is.
const DEPTH_TOL_FT: f64 = 0.02;
/// The most places looked at for the deepest one of a part in another.
const MOST_LOOKS: usize = 50_000;
/// Faces whose normals make less than 45 degrees face the same way.
const SAME_WAY: f64 = 0.7;
/// Triangles this near a place are at it: those round a corner or along an edge.
const AT_FT: f64 = 1e-4;

/// `a` against `b` at each point, in that order; with no points, once, where they are nearest to each other or lie deepest in each other.
pub fn apart(a: &Solid, b: &Solid, points: &[Vec3]) -> Result<Vec<Apart>, SohError> {
    if a.part == b.part {
        return Err(SohError::new("a distance is between two parts, not a part and itself"));
    }
    if points.iter().flatten().any(|x| !x.is_finite()) {
        return Err(SohError::new("a distance between two parts is measured at points of three finite numbers"));
    }
    if points.is_empty() {
        let (on_a, on_b, ft) = closest_or_deepest(a, b);
        return Ok(vec![told(a, b, mid(&on_a, &on_b), on_a, on_b, ft)]);
    }
    Ok(points
        .iter()
        .map(|p| {
            let (on_a, on_b) = (nearest(&a.skin, p).at, nearest(&b.skin, p).at);
            // From each part's place there to the other part: the deeper of the two where one is inside, else the nearer.
            let (in_b, in_a) = (depth(b, &on_a).0, depth(a, &on_b).0);
            let deep = js_max(in_a, in_b);
            told(a, b, *p, on_a, on_b, if deep > TOUCH_FT { -deep } else { js_min(in_a.abs(), in_b.abs()) })
        })
        .collect())
}

fn told(a: &Solid, b: &Solid, at: Vec3, on_a: Vec3, on_b: Vec3, ft: f64) -> Apart {
    let (stands_out, out_ft) = match out_beyond(a, b, &on_a, &on_b) {
        Some(ft) if ft > TOUCH_FT => (Some(a.part), ft),
        Some(ft) if ft < -TOUCH_FT => (Some(b.part), -ft),
        _ => (None, 0.0),
    };
    Apart { at, on_a, on_b, ft: if ft.abs() <= TOUCH_FT { 0.0 } else { ft }, stands_out, out_ft }
}

/// How far the place on `a` is beyond the one on `b`, along the way both surfaces face there; None when they don't face the same way. At an edge or a corner
/// the two faces most alike count.
fn out_beyond(a: &Solid, b: &Solid, on_a: &Vec3, on_b: &Vec3) -> Option<f64> {
    let (of_a, of_b) = (normals_at(&a.skin, on_a), normals_at(&b.skin, on_b));
    let pairs = of_a.iter().flat_map(|n| of_b.iter().map(move |m| (dot(n, m), add(n, m))));
    let (alike, way) = pairs.max_by(|x, y| x.0.total_cmp(&y.0))?;
    let way = unit_div_over(&way, length(&way), 0.0).filter(|_| alike >= SAME_WAY)?;
    Some(dot(&sub(on_a, on_b), &way))
}

/// The way out of each triangle at a place on the surface.
fn normals_at(s: &Skin, p: &Vec3) -> Vec<Vec3> {
    let mut out = vec![];
    walk(s, |near| near <= AT_FT, p, |t| {
        if distance(p, &closest_on_tri(p, t)) <= AT_FT {
            // The game's triangles run clockwise as seen from outside.
            let n = cross(&sub(&t[2], &t[0]), &sub(&t[1], &t[0]));
            out.extend(unit_div_over(&n, length(&n), 1e-12));
        }
    });
    out
}

/// The nearest place on a surface, and the triangle it is on.
struct Nearest {
    ft: f64,
    at: Vec3,
    tri: Tri,
}

fn nearest(s: &Skin, p: &Vec3) -> Nearest {
    let best = RefCell::new(Nearest { ft: f64::INFINITY, at: *p, tri: [*p; 3] });
    walk(s, |near| near < best.borrow().ft, p, |t| {
        let at = closest_on_tri(p, t);
        let ft = distance(p, &at);
        if ft < best.borrow().ft {
            best.replace(Nearest { ft, at, tri: *t });
        }
    });
    best.into_inner()
}

/// Calls `each` with the triangles of a skin's leaves that `goes` wants looked into by how near their box is to `p`, the nearer half of the tree first.
fn walk(s: &Skin, goes: impl Fn(f64) -> bool, p: &Vec3, mut each: impl FnMut(&Tri)) {
    let mut todo = vec![(skin_box_dist(s, 0, p), 0)];
    while let Some((near, node)) = todo.pop() {
        if !goes(near) {
            continue;
        }
        match halves(s, node) {
            Err(tris) => tris.iter().for_each(|t| each(&triangle(s, *t))),
            Ok(two) => {
                let [l, r] = two.map(|n| (skin_box_dist(s, n, p), n));
                todo.extend(if l.0 <= r.0 { [r, l] } else { [l, r] });
            }
        }
    }
}

/// A node's two halves, or a leaf's triangles (geometry/walls.rs `SkinData`).
fn halves(s: &Skin, node: u32) -> Result<[u32; 2], &[i32]> {
    let (first, n) = (s.kids[node as usize * 2], s.kids[node as usize * 2 + 1]);
    if first == -1 { Ok([node + 1, n as u32]) } else { Err(&s.order[first as usize..(first + n) as usize]) }
}

fn triangle(s: &Skin, t: i32) -> Tri {
    let x = &s.tri[t as usize * 9..][..9];
    [[x[0], x[1], x[2]], [x[3], x[4], x[5]], [x[6], x[7], x[8]]]
}

/// The box round a node: its first six numbers.
fn node_box(s: &Skin, node: u32) -> Bounds {
    let per = s.node.len() / (s.kids.len() / 2);
    let x = &s.node[node as usize * per..][..6];
    Bounds { min: [x[0], x[1], x[2]], max: [x[3], x[4], x[5]] }
}

/// How deep a point lies inside a solid, below 0 for one outside, with the nearest place on its surface.
fn depth(s: &Solid, p: &Vec3) -> (f64, Nearest) {
    let n = nearest(&s.skin, p);
    (if s.closed && s.holds(p) { n.ft } else { -n.ft }, n)
}

/// The places where two parts lie deepest in each other, below 0 the depth; for two that don't, the nearest places and how far they are apart.
fn closest_or_deepest(a: &Solid, b: &Solid) -> (Vec3, Vec3, f64) {
    let deep = [deepest(a, b), deepest(b, a).map(|(on_b, on_a, ft)| (on_a, on_b, ft))];
    if let Some((on_a, on_b, ft)) = deep.into_iter().flatten().max_by(|x, y| x.2.total_cmp(&y.2)) {
        return (on_a, on_b, -ft);
    }
    let (on_a, on_b, ft) = closest(&a.skin, &b.skin);
    if ft <= TOUCH_FT {
        if let Some((on_a, on_b, ft)) = same_place(a, b) {
            return (on_a, on_b, -ft);
        }
    }
    (on_a, on_b, ft)
}

/// A triangle with the deepest a place on it could lie, by which they are looked at.
struct Look {
    most: f64,
    tri: Tri,
}

impl Ord for Look {
    fn cmp(&self, o: &Look) -> Ordering {
        self.most.total_cmp(&o.most)
    }
}
impl PartialOrd for Look {
    fn partial_cmp(&self, o: &Look) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl PartialEq for Look {
    fn eq(&self, o: &Look) -> bool {
        self.cmp(o).is_eq()
    }
}
impl Eq for Look {}

/// The place on `x`'s surface that lies deepest inside `y`, the nearest one on `y`'s, and the feet between them, to 0.02 ft; None when none lies deeper than a touch.
///
/// As for an outline (flat.rs `deepest_in`): a triangle is halved only as long as it could hold a deeper place than the best. How deep a point lies changes no faster than
/// the point moves, and is no more than the way to any one triangle, which is farthest at a corner.
fn deepest(x: &Solid, y: &Solid) -> Option<(Vec3, Vec3, f64)> {
    if !y.closed || !boxes_meet(x.box_, y.box_, None) {
        return None;
    }
    let mut best: Option<(Vec3, Vec3, f64)> = None;
    let mut todo: BinaryHeap<Look> = BinaryHeap::new();
    let look = |tri: Tri, best: &mut Option<(Vec3, Vec3, f64)>| -> Option<Look> {
        let t = &tri;
        let c = scale(&add(&add(&t[0], &t[1]), &t[2]), 1.0 / 3.0);
        let (ft, n) = depth(y, &c);
        let so_far = best.map_or(TOUCH_FT, |b| b.2);
        if ft > so_far {
            *best = Some((c, n.at, ft));
        }
        let round = t.iter().fold(0.0, |m, p| js_max(m, distance(p, &c)));
        let far = t.iter().fold(0.0, |m, p| js_max(m, distance(p, &closest_on_tri(p, &n.tri))));
        let most = js_min(ft + round, far);
        (most > js_max(ft, so_far) + DEPTH_TOL_FT).then_some(Look { most, tri })
    };
    for t in 0..(x.skin.tri.len() / 9) as i32 {
        let t = triangle(&x.skin, t);
        let around = |pick: fn(f64, f64) -> f64| [0, 1, 2].map(|k| pick(pick(t[0][k], t[1][k]), t[2][k]));
        if boxes_meet(Bounds { min: around(js_min), max: around(js_max) }, y.box_, None) {
            todo.extend(look(t, &mut best));
        }
    }
    for _ in 0..MOST_LOOKS {
        // The one that could lie deepest; when it can't lie deeper than the best, none can.
        let Some(Look { tri: t, .. }) = todo.pop().filter(|l| l.most > best.map_or(TOUCH_FT, |b| b.2) + DEPTH_TOL_FT) else { break };
        let side = |k: usize| distance(&t[k], &t[(k + 1) % 3]);
        let k = (1..3).fold(0, |k, i| if side(i) > side(k) { i } else { k });
        let (p, q, r) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
        let m = mid(&p, &q);
        for half in [[p, m, r], [m, q, r]] {
            todo.extend(look(half, &mut best));
        }
    }
    best
}

/// The nearest places of two surfaces, and how far apart they are.
fn closest(a: &Skin, b: &Skin) -> (Vec3, Vec3, f64) {
    let between = |i: u32, j: u32| {
        let (x, y) = (node_box(a, i), node_box(b, j));
        length(&[0, 1, 2].map(|k| js_max(0.0, js_max(y.min[k] - x.max[k], x.min[k] - y.max[k]))))
    };
    let size = |s: &Skin, n: u32| {
        let b = node_box(s, n);
        distance(&b.min, &b.max)
    };
    let mut best = ([0.0; 3], [0.0; 3], f64::INFINITY);
    let mut todo = vec![(between(0, 0), 0, 0)];
    while let Some((least, i, j)) = todo.pop() {
        if least >= best.2 {
            continue;
        }
        let mut next = match (halves(a, i), halves(b, j)) {
            (Err(x), Err(y)) => {
                for t in x.iter().map(|t| triangle(a, *t)) {
                    for u in y.iter().map(|u| triangle(b, *u)) {
                        let n = tris_near(&t, &u);
                        if n.2 < best.2 {
                            best = n;
                        }
                    }
                }
                continue;
            }
            (Ok(x), Err(_)) => x.map(|i| (i, j)),
            (Err(_), Ok(y)) => y.map(|j| (i, j)),
            (Ok(x), Ok(y)) => if size(a, i) >= size(b, j) { x.map(|i| (i, j)) } else { y.map(|j| (i, j)) },
        }
        .map(|(i, j)| (between(i, j), i, j));
        // The nearer pair is looked at first.
        next.sort_by(|x, y| y.0.total_cmp(&x.0));
        todo.extend(next);
    }
    best
}

/// The nearest places of two triangles: where one's edge goes through the other, else a corner and a face or two edges.
fn tris_near(t: &Tri, u: &Tri) -> (Vec3, Vec3, f64) {
    let mut best = ([0.0; 3], [0.0; 3], f64::INFINITY);
    let mut take = |p: Vec3, q: Vec3| {
        let ft = distance(&p, &q);
        if ft < best.2 {
            best = (p, q, ft);
        }
    };
    for k in 0..3 {
        let (t0, t1) = (&t[k], &t[(k + 1) % 3]);
        take(*t0, closest_on_tri(t0, u));
        take(closest_on_tri(&u[k], t), u[k]);
        for (e0, e1, face) in [(t0, t1, u), (&u[k], &u[(k + 1) % 3], t)] {
            if let Some(x) = edge_crossing(e0, e1, face) {
                let p = lerp(e0, e1, x.t);
                take(p, p);
            }
        }
        for j in 0..3 {
            let (u0, u1) = (&u[j], &u[(j + 1) % 3]);
            let s = segment_distance(t0, t1, u0, u1);
            take(lerp(t0, t1, s.s), lerp(u0, u1, s.t));
        }
    }
    best
}

/// Of two solids whose surfaces nowhere lie in each other: whether they are in one place all the same, as two of the same shape are, and then the shortest way across the
/// box both share, which is how far one would have to move to be clear of the other.
fn same_place(a: &Solid, b: &Solid) -> Option<(Vec3, Vec3, f64)> {
    // A point just inside a large face of one is inside the other too; of two that touch it isn't.
    let area = |t: &Tri| cross(&sub(&t[2], &t[0]), &sub(&t[1], &t[0]));
    let within = |x: &Solid, y: &Solid| {
        let t = (0..(x.skin.tri.len() / 9) as i32).map(|t| triangle(&x.skin, t)).max_by(|t, u| length(&area(t)).total_cmp(&length(&area(u))))?;
        let n = area(&t);
        let c = scale(&add(&add(&t[0], &t[1]), &t[2]), 1.0 / 3.0);
        let p = sub(&c, &scale(&n, 2.0 * TOUCH_FT / length(&n)));
        Some(x.holds(&p) && y.holds(&p))
    };
    if !a.closed || !b.closed || !(within(a, b)? || within(b, a)?) {
        return None;
    }
    let min = [0, 1, 2].map(|k| js_max(a.box_.min[k], b.box_.min[k]));
    let max = [0, 1, 2].map(|k| js_min(a.box_.max[k], b.box_.max[k]));
    let k = (1..3).fold(0, |k, i| if max[i] - min[i] < max[k] - min[k] { i } else { k });
    let (mut from, mut to) = (mid(&min, &max), mid(&min, &max));
    (from[k], to[k]) = (min[k], max[k]);
    Some((from, to, max[k] - min[k]))
}
