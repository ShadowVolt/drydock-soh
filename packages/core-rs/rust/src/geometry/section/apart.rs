// SPDX-License-Identifier: MIT
//! The distance between two parts at points in space, and which of them stands out there.

use crate::build::hull::kernel::{closest_on_tri, edge_crossing, segment_distance, Tri};
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::geometry::joins::solid::Solid;
use crate::geometry::joins::cross::cross_lines;
use crate::geometry::section::{Welded, TOUCH_FT};
use crate::geometry::walls::{boxes_meet, in_box, skin_box_dist, skin_segment_hits};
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
    /// Without a point asked for: the most that one stands above the other or hangs below it anywhere, and `out_at` is where.
    pub stands_out: Option<PartId>,
    pub out_ft: f64,
    pub out_at: Option<Vec3>,
    /// The one that lies wholly inside the other. Told without a point alone.
    pub inside: Option<PartId>,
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
        let x = told(a, b, mid(&on_a, &on_b), on_a, on_b, ft);
        if ft < -TOUCH_FT {
            if let Some((inner, _)) = [(a, b), (b, a)].into_iter().find(|(x, y)| lies_inside(x, y)) {
                return Ok(vec![Apart { inside: Some(inner.part), stands_out: None, out_ft: 0.0, ..x }]);
            }
        }
        if ft > TOUCH_FT {
            return Ok(vec![x]);
        }
        return Ok(vec![match largest_step(a, b) {
            Some((part, out_ft, at)) if out_ft > TOUCH_FT => Apart { stands_out: Some(part), out_ft, out_at: Some(at), ..x },
            _ => x,
        }]);
    }
    Ok(points
        .iter()
        .map(|p| {
            let (on_a, on_b) = (nearest(a, p).at, nearest(b, p).at);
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
    Apart { at, on_a, on_b, ft: if ft.abs() <= TOUCH_FT { 0.0 } else { ft }, stands_out, out_ft, out_at: None, inside: None }
}

/// Whether all of `x` is inside `y`, or on its surface from within.
pub(crate) fn lies_inside(x: &Solid, y: &Solid) -> bool {
    if !y.closed || !(0..3).all(|k| x.box_.min[k] >= y.box_.min[k] - TOUCH_FT && x.box_.max[k] <= y.box_.max[k] + TOUCH_FT) {
        return false;
    }
    let mut some = false;
    let all = Welded::of(&x.mesh).at.iter().all(|p| {
        let ft = depth(y, p).0;
        some |= ft > TOUCH_FT;
        ft > -TOUCH_FT
    });
    // Of two alike neither is in the other.
    all && cross_lines(x, y).is_empty() && (some || deepest(x, y).is_some())
}

/// The most triangles whose corners are looked at for a step.
const STEP_TRIS: usize = 5000;

/// The most that one part's surface is straight above or below the other's, where nothing but the one is between: which part, how far and where on it. Told of
/// a surface that goes on beyond the one that covers it: a plate stands on a hull by its thickness, and the hull isn't told as hanging below the plate's foot. Only when there is none
/// such, of surfaces that are covered whole: two boxes of one width, one on the other.
fn largest_step(a: &Solid, b: &Solid) -> Option<(PartId, f64, Vec3)> {
    let (mut seen, mut covered): (Option<(PartId, f64, Vec3)>, Option<(PartId, f64, Vec3)>) = (None, None);
    for (x, y) in [(a, b), (b, a)] {
        let n = x.skin.tri.len() / 9;
        for i in (0..n as u32).step_by(n / STEP_TRIS + 1) {
            let t = x.tri(i);
            let c = scale(&add(&add(&t[0], &t[1]), &t[2]), 1.0 / 3.0);
            for corner in &t {
                // A hair into the triangle, off the edges of what is below. A place in the other part or on it stands out of nothing: a ray
                // from there would run to the part's far side and tell its height.
                let p = lerp(corner, &c, js_min(0.005 / js_max(distance(corner, &c), 1e-9), 0.5));
                if !(0..2).all(|k| p[k] >= y.box_.min[k] && p[k] <= y.box_.max[k]) || depth(y, &p).0 > -TOUCH_FT {
                    continue;
                }
                for (end, up) in [(y.box_.min[2] - 1.0, false), (y.box_.max[2] + 1.0, true)] {
                    if (end > p[2]) != up {
                        continue;
                    }
                    let to = [p[0], p[1], end];
                    let mut first = f64::INFINITY;
                    skin_segment_hits(&y.skin, &p, &to, true, |t, _| first = js_min(first, t));
                    let ft = first * (end - p[2]).abs();
                    let most = |best: &Option<(PartId, f64, Vec3)>| best.map_or(TOUCH_FT, |b| b.1);
                    if !first.is_finite() || ft <= most(&seen) {
                        continue;
                    }
                    let q = lerp(&p, &to, first);
                    // With a gap between the two it is no step.
                    if ![0.25, 0.5, 0.75].iter().all(|s| x.off(&lerp(&p, &q, *s), 1.0) <= TOUCH_FT) {
                        continue;
                    }
                    let mut goes_on = false;
                    y.near(Bounds { min: q, max: q }, 0.001, |j| {
                        let level = y.outward(j)[2].abs() > SAME_WAY;
                        goes_on |= level && y.tri(j).iter().any(|c| depth(x, c).0 < -TOUCH_FT);
                    });
                    let to = if goes_on { &mut seen } else { &mut covered };
                    if ft > most(to) {
                        *to = Some((x.part, ft, *corner));
                    }
                }
            }
        }
    }
    seen.or(covered)
}

/// How far the place on `a` is beyond the one on `b`, along the way both surfaces face there; None when they don't face the same way. At an edge or a corner
/// the largest step between two faces that do counts: two ends in one plane are level, and the tops beside them may be not.
fn out_beyond(a: &Solid, b: &Solid, on_a: &Vec3, on_b: &Vec3) -> Option<f64> {
    let (of_a, of_b) = (normals_at(a, on_a), normals_at(b, on_b));
    let pairs = of_a.iter().flat_map(|n| of_b.iter().map(move |m| (dot(n, m), add(n, m))));
    let step = |way: Vec3| Some(dot(&sub(on_a, on_b), &unit_div_over(&way, length(&way), 0.0)?));
    pairs.filter(|x| x.0 >= SAME_WAY).filter_map(|x| step(x.1)).max_by(|x, y| x.abs().total_cmp(&y.abs()))
}

/// The way out of each triangle at a place on the surface.
fn normals_at(s: &Solid, p: &Vec3) -> Vec<Vec3> {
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
pub(crate) struct Nearest {
    pub ft: f64,
    pub at: Vec3,
    tri: Tri,
}

pub(crate) fn nearest(s: &Solid, p: &Vec3) -> Nearest {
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
fn walk(s: &Solid, goes: impl Fn(f64) -> bool, p: &Vec3, mut each: impl FnMut(&Tri)) {
    let mut todo = vec![(skin_box_dist(&s.skin, 0, p), 0)];
    while let Some((near, node)) = todo.pop() {
        if !goes(near) {
            continue;
        }
        match s.node(node).1 {
            Ok(tris) => tris.iter().for_each(|t| each(&s.tri(*t as u32))),
            Err(two) => {
                let [l, r] = two.map(|n| (skin_box_dist(&s.skin, n, p), n));
                todo.extend(if l.0 <= r.0 { [r, l] } else { [l, r] });
            }
        }
    }
}

/// How deep a point lies inside a solid, below 0 for one outside, with the nearest place on its surface.
fn depth(s: &Solid, p: &Vec3) -> (f64, Nearest) {
    let n = nearest(s, p);
    (if s.closed && s.holds(p) { n.ft } else { -n.ft }, n)
}

/// The places where two parts lie deepest in each other, below 0 the depth; for two that don't, the nearest places and how far they are apart.
fn closest_or_deepest(a: &Solid, b: &Solid) -> (Vec3, Vec3, f64) {
    let deep = [deepest(a, b), deepest(b, a).map(|(on_b, on_a, ft)| (on_a, on_b, ft))];
    if let Some((on_a, on_b, ft)) = deep.into_iter().flatten().max_by(|x, y| x.2.total_cmp(&y.2)) {
        // Of two that lie far in each other the nearest way out is through the far side: then what counts is how far one would have to move.
        let through = |x: &Solid, p: &Vec3, q: &Vec3| normals_at(x, p).iter().any(|n| dot(&sub(q, p), n) > 0.5 * ft);
        if (through(a, &on_a, &on_b) || through(b, &on_b, &on_a)) && a.closed && b.closed && !lies_inside(a, b) && !lies_inside(b, a) {
            return across_shared(a, b).unwrap_or((on_a, on_b, -ft));
        }
        return (on_a, on_b, -ft);
    }
    let (on_a, on_b, ft) = closest(a, b);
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
    for t in 0..(x.skin.tri.len() / 9) as u32 {
        let t = x.tri(t);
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
fn closest(a: &Solid, b: &Solid) -> (Vec3, Vec3, f64) {
    let between = |i: u32, j: u32| {
        let (x, y) = (a.node(i).0, b.node(j).0);
        length(&[0, 1, 2].map(|k| js_max(0.0, js_max(y.min[k] - x.max[k], x.min[k] - y.max[k]))))
    };
    let size = |s: &Solid, n: u32| {
        let b = s.node(n).0;
        distance(&b.min, &b.max)
    };
    let mut best = ([0.0; 3], [0.0; 3], f64::INFINITY);
    let mut todo = vec![(between(0, 0), 0, 0)];
    while let Some((least, i, j)) = todo.pop() {
        if least >= best.2 {
            continue;
        }
        let mut next = match (a.node(i).1, b.node(j).1) {
            (Ok(x), Ok(y)) => {
                for t in x.iter().map(|t| a.tri(*t as u32)) {
                    for u in y.iter().map(|u| b.tri(*u as u32)) {
                        let n = tris_near(&t, &u);
                        if n.2 < best.2 {
                            best = n;
                        }
                    }
                }
                continue;
            }
            (Err(x), Ok(_)) => x.map(|i| (i, j)),
            (Ok(_), Err(y)) => y.map(|j| (i, j)),
            (Err(x), Err(y)) => if size(a, i) >= size(b, j) { x.map(|i| (i, j)) } else { y.map(|j| (i, j)) },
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

/// The most ways looked along for the shortest way across what two share.
const MOST_WAYS: usize = 40;

/// The shortest way across what two solids share, by its corners: along an axis, or square to a face of either there.
fn across_shared(a: &Solid, b: &Solid) -> Option<(Vec3, Vec3, f64)> {
    let mut points: Vec<Vec3> = cross_lines(a, b).into_iter().flat_map(|l| l.points).collect();
    for (x, y) in [(a, b), (b, a)] {
        points.extend(Welded::of(&x.mesh).at.into_iter().filter(|p| in_box(y.box_, p, Some(TOUCH_FT)) && depth(y, p).0 >= -TOUCH_FT));
    }
    let around = crate::vec3::box_of(&points)?;
    let mut ways: Vec<Vec3> = vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for s in [a, b] {
        s.near(around, 0.0, |i| {
            let n = s.outward(i);
            if ways.len() < MOST_WAYS && length(&n) > 0.0 && ways.iter().all(|w| dot(w, &n).abs() < 0.999) {
                ways.push(n);
            }
        });
    }
    let wide = |w: &Vec3| points.iter().map(|p| dot(p, w)).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| (js_min(lo, x), js_max(hi, x)));
    let (way, (lo, hi)) = ways.iter().map(|w| (*w, wide(w))).min_by(|x, y| (x.1 .1 - x.1 .0).total_cmp(&(y.1 .1 - y.1 .0)))?;
    let middle = mid(&around.min, &around.max);
    let at = |x: f64| add(&middle, &scale(&way, x - dot(&middle, &way)));
    let (p, q) = (at(lo), at(hi));
    // Each of the two ends is on one part's surface.
    let (on_a, on_b) = if nearest(a, &p).ft + nearest(b, &q).ft <= nearest(a, &q).ft + nearest(b, &p).ft { (p, q) } else { (q, p) };
    Some((on_a, on_b, lo - hi))
}

/// Of two solids whose surfaces nowhere lie in each other: whether they are in one place all the same, as two of the same shape are, and then the shortest way across the
/// box both share, which is how far one would have to move to be clear of the other.
fn same_place(a: &Solid, b: &Solid) -> Option<(Vec3, Vec3, f64)> {
    // A point just inside a large face of one is inside the other too; of two that touch it isn't.
    let area = |t: &Tri| cross(&sub(&t[2], &t[0]), &sub(&t[1], &t[0]));
    let within = |x: &Solid, y: &Solid| {
        let t = (0..(x.skin.tri.len() / 9) as u32).map(|t| x.tri(t)).max_by(|t, u| length(&area(t)).total_cmp(&length(&area(u))))?;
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
