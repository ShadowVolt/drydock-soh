// SPDX-License-Identifier: MIT
//! Proportional editing: how far every point of a part is from the points picked, and how much of a move it takes for that
//! (DETAIL.md, "Proportional editing"). `move_elements` moves by it, `draw.reach` gives the page the distances.

use crate::build::hull::elements::{points_inside, resolve_points, MeshElements};
use crate::build::hull::faces::{faces_of, Across};
use crate::build::hull::kernel::HullMesh;
use crate::build::hull::welded_view::welded_view;
use crate::format::errors::SohError;
use crate::js::jsmath::{atan2, cos, sin};
use crate::mesh::Mesh;
use crate::model::args::{quoted, FromValue};
use crate::model::mat4::{apply_point, determinant3, Mat4};
use crate::model::names::check_options;
use crate::planned::Makers;
use crate::vec3::{add, add_scaled, cross, cross2, distance, dot, length, lerp, scale, sub, unit_div, Vec2, Vec3};
use crate::wire::Value;
use std::cmp::{Ordering, Reverse};
use std::collections::BinaryHeap;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

named! {
    /// With t = 1 - distance / reach: how much of the move a point takes.
    pub enum FalloffShape {
        /// t * t * (3 - 2 * t)
        Smooth = "smooth",
        /// sqrt(t * (2 - t))
        Sphere = "sphere",
        /// sqrt(t)
        Root = "root",
        /// t * t
        Sharp = "sharp",
        /// t
        Linear = "linear",
        /// 1
        Constant = "constant",
    }
}

/// moveElements' `falloff`, checked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Falloff {
    /// How far from the points picked a point still moves, in feet. 0: only those picked, as without a falloff.
    pub reach: f64,
    pub shape: FalloffShape,
    /// The distance is measured over the surface, and a point no surface leads to stays. Else straight through space.
    pub connected: bool,
}

/// A falloff bag for `what`: { reach, shape?, connected? }; 'smooth' and false when left out.
pub fn falloff(v: &Value, what: &str) -> Result<Falloff, SohError> {
    check_options(Some(v), &["reach", "shape", "connected"], "the falloff", what, &[], None)?;
    let given = |name: &str| if let Value::Obj(o) = v { o.get(name).filter(|v| !matches!(v, Value::Null | Value::Undef)) } else { None };
    let reach = match given("reach") {
        Some(Value::Num(r)) if r.is_finite() && *r >= 0.0 => *r,
        v => return Err(SohError::new(format!("{what}: the falloff's reach must be a length in feet, 0 or more, got {}", quoted(v)))),
    };
    let shape = match given("shape") {
        None => FalloffShape::Smooth,
        Some(v) => match if let Value::Str(s) = v { FalloffShape::from_name(s) } else { None } {
            Some(s) => s,
            None => return Err(SohError::new(format!("{what}: the falloff's shape must be 'smooth', 'sphere', 'root', 'sharp', 'linear' or 'constant', got {}", quoted(Some(v))))),
        },
    };
    let connected = match given("connected") {
        None => false,
        Some(Value::Bool(b)) => *b,
        v => return Err(SohError::new(format!("{what}: the falloff's connected must be true or false, got {}", quoted(v)))),
    };
    Ok(Falloff { reach, shape, connected })
}

impl FromValue for Falloff {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        falloff(v, place)
    }
}

/// How far each welded point of `faces` (in `to_mesh`'s order, those inside faces too) is from the nearest one `sel` names, in
/// feet: 0 for those named and for what lies inside a face named with its whole outline, infinite for one that `connected`
/// leads nowhere near.
pub fn distances(faces: &Arc<Mesh>, sel: &MeshElements, connected: bool, what: &str) -> Result<Vec<f64>, SohError> {
    let v = welded_view(faces);
    let mut from = resolve_points(&v.m, faces, sel, what)?;
    from.extend(points_inside(faces, &from));
    let mut places: Vec<Vec3> = from.iter().map(|i| v.m.pos[*i as usize]).collect();
    let tree = Nearest::new(&mut places);
    let mut straight: Vec<f64> = v.m.pos.iter().map(|p| tree.distance(p)).collect();
    from.iter().for_each(|i| straight[*i as usize] = 0.0);
    Ok(if connected { over_surface(&v.m, &faces_of(v).across, &from, &straight) } else { straight })
}

/// How much of the move a point at `distance` takes, from 0 to 1: 1 at distance 0 whatever the reach, 0 from the reach on.
pub fn weight(f: &Falloff, distance: f64) -> f64 {
    if distance == 0.0 {
        return 1.0;
    }
    let t = 1.0 - distance / f.reach;
    // No number is no share: a reach of 0, a point nothing leads to.
    if !(t > 0.0) {
        return 0.0;
    }
    match f.shape {
        FalloffShape::Smooth => t * t * (3.0 - 2.0 * t),
        FalloffShape::Sphere => (t * (2.0 - t)).sqrt(),
        FalloffShape::Root => t.sqrt(),
        FalloffShape::Sharp => t * t,
        FalloffShape::Linear => t,
        FalloffShape::Constant => 1.0,
    }
}

/// A matrix taken in part: at weight 1 exactly `apply_point`'s place, at 0 the point's own. A turn (a linear part that is a
/// rotation) is taken by its angle about its own axis, the shorter way round; anything else by the way from the point to its place.
pub struct Partly {
    pub m: Mat4,
    /// What of it is a turn: a point on the axis, the unit axis, the angle in radians from 0 to pi, and the slide along the axis.
    pub turn: Option<PartTurn>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PartTurn {
    pub through: Vec3,
    pub axis: Vec3,
    pub angle: f64,
    pub along: f64,
}

/// How far the rows of a turn may be from unit length and from square to each other.
const TURN_OFF: f64 = 1e-7;
/// A turn by less than this, in radians, is taken straight: its axis may be too far away to keep its digits, and the straight
/// way differs from the arc by less than a weld on any ship.
const LEAST_TURN: f64 = 1e-7;

impl Partly {
    pub fn of(m: &Mat4) -> Partly {
        Partly { m: *m, turn: turn_of(m) }
    }

    pub fn place(&self, p: &Vec3, weight: f64) -> Vec3 {
        if weight >= 1.0 {
            return apply_point(&self.m, p);
        }
        if !(weight > 0.0) {
            return *p;
        }
        let Some(t) = &self.turn else { return lerp(p, &apply_point(&self.m, p), weight) };
        let (q, n) = (sub(p, &t.through), &t.axis);
        let (c, s) = (cos(t.angle * weight), sin(t.angle * weight));
        let turned = add_scaled(&add_scaled(&scale(&q, c), &cross(n, &q), s), n, dot(n, &q) * (1.0 - c));
        add_scaled(&add(&t.through, &turned), n, t.along * weight)
    }
}

/// The turn a matrix is, with the slide along its axis; None where it is none, or no more than a move.
fn turn_of(m: &Mat4) -> Option<PartTurn> {
    let r = [[m[0], m[1], m[2]], [m[4], m[5], m[6]], [m[8], m[9], m[10]]];
    let square = (0..3).all(|i| (i..3).all(|j| (dot(&r[i], &r[j]) - f64::from(u8::from(i == j))).abs() <= TURN_OFF));
    if !square || !(determinant3(m) > 0.0) {
        return None;
    }
    // The axis times twice the sine, and twice the cosine.
    let w = [r[2][1] - r[1][2], r[0][2] - r[2][0], r[1][0] - r[0][1]];
    let c2 = r[0][0] + r[1][1] + r[2][2] - 1.0;
    let angle = atan2(length(&w), c2);
    if !(angle > LEAST_TURN) {
        return None;
    }
    let axis = if c2 > 0.0 {
        unit_div(&w)
    } else {
        // Near half a turn the sine says little: the axis is the longest column of (R + Rt) / 2 - cos I, which is (1 - cos) n nt.
        let k = (0..3).fold(0, |k, i| if r[i][i] > r[k][k] { i } else { k });
        let n: Vec3 = std::array::from_fn(|i| (r[i][k] + r[k][i]) / 2.0 - if i == k { c2 / 2.0 } else { 0.0 });
        unit_div(&if dot(&n, &w) < 0.0 { scale(&n, -1.0) } else { n })
    };
    let t = [m[3], m[7], m[11]];
    let along = dot(&t, &axis);
    let across = sub(&t, &scale(&axis, along));
    // The point nearest the origin that the turn leaves where it is: half of (t + cot(angle / 2) n x t).
    let half = angle / 2.0;
    let through = scale(&add_scaled(&across, &cross(&axis, &across), cos(half) / sin(half)), 0.5);
    Some(PartTurn { through, axis, angle, along })
}

// ------------------------------------------------------------------ straight

/// The nearest of many places: a k-d tree in the order of the list itself, the middle of each piece its root.
struct Nearest<'a>(&'a [Vec3]);

impl Nearest<'_> {
    fn new(l: &mut [Vec3]) -> Nearest<'_> {
        fn sort(l: &mut [Vec3], k: usize) {
            if l.len() < 2 {
                return;
            }
            let mid = l.len() / 2;
            let (lo, _, hi) = l.select_nth_unstable_by(mid, |a, b| a[k].total_cmp(&b[k]));
            sort(lo, (k + 1) % 3);
            sort(hi, (k + 1) % 3);
        }
        sort(l, 0);
        Nearest(l)
    }

    fn distance(&self, p: &Vec3) -> f64 {
        fn look(l: &[Vec3], k: usize, p: &Vec3, best: &mut f64) {
            let mid = l.len() / 2;
            let Some(q) = l.get(mid) else { return };
            *best = best.min(distance(p, q));
            let off = p[k] - q[k];
            let (near, far) = if off < 0.0 { (&l[..mid], &l[mid + 1..]) } else { (&l[mid + 1..], &l[..mid]) };
            look(near, (k + 1) % 3, p, best);
            if off.abs() < *best {
                look(far, (k + 1) % 3, p, best);
            }
        }
        let mut best = f64::INFINITY;
        look(self.0, 0, p, &mut best);
        best
    }
}

// ------------------------------------------------------------------ over the surface

/// Through which a point is seen from another two, `a` and `b`: a triangle, or one opened out flat across the edges between
/// (Kimmel and Sethian 1998, for corners wider than a right angle). The point itself is the origin of the flat places, and
/// turns from `a` to `b` to the left.
struct Window {
    to: u32,
    ends: [u32; 2],
    at: [Vec2; 2],
}

/// How many triangles a wide corner is opened across. Past that the window stays as wide as it is.
const OPEN_MOST: u32 = 12;

/// The distance of each point over the surface from the nearest of `from`: Dijkstra's order, each point worked out through
/// the windows round it from two points already done, as in fast marching (Kimmel and Sethian 1998). `least` is the straight
/// distance, which no way over a surface is shorter than.
///
/// Where both ends of a window were reached from one picked point, the way is the straight one from that point's image, which
/// is exact on whatever unfolds flat; from two points the front between them is taken as straight, as Kimmel and Sethian do.
fn over_surface(m: &HullMesh, across: &Across, from: &[u32], least: &[f64]) -> Vec<f64> {
    let windows = windows_of(m, across);
    let mut at_end: Vec<Vec<u32>> = vec![vec![]; m.pos.len()];
    for (i, w) in windows.iter().enumerate() {
        w.ends.iter().for_each(|e| at_end[*e as usize].push(i as u32));
    }
    let mut far = vec![f64::INFINITY; m.pos.len()];
    let mut source = vec![u32::MAX; m.pos.len()];
    let mut done = vec![false; m.pos.len()];
    let mut next = BinaryHeap::new();
    for i in from {
        (far[*i as usize], source[*i as usize]) = (0.0, *i);
        next.push(Reverse(Far(0.0, *i)));
    }
    while let Some(Reverse(Far(_, p))) = next.pop() {
        if std::mem::replace(&mut done[p as usize], true) {
            continue;
        }
        for w in at_end[p as usize].iter().map(|i| &windows[*i as usize]) {
            let c = w.to as usize;
            if done[c] {
                continue;
            }
            let [a, b] = w.ends.map(|e| e as usize);
            let d = |e: usize| if done[e] { far[e] } else { f64::INFINITY };
            let (da, db) = (d(a), d(b));
            let (by_a, by_b) = (da + length2(&w.at[0]), db + length2(&w.at[1]));
            let (mut best, mut of) = if by_b < by_a { (by_b, source[b]) } else { (by_a, source[a]) };
            if done[a] && done[b] {
                let through = if source[a] == source[b] { from_image(&w.at, da, db) } else { from_front(&w.at, da, db) };
                if let Some(x) = through.filter(|x| *x < best) {
                    (best, of) = (x, if db < da { source[b] } else { source[a] });
                }
            }
            let best = best.max(least[c]);
            if best < far[c] {
                (far[c], source[c]) = (best, of);
                next.push(Reverse(Far(best, w.to)));
            }
        }
    }
    far
}

/// A point by its distance, then by its number, so that equal ones always come in one order.
#[derive(PartialEq)]
struct Far(f64, u32);

impl Eq for Far {}

impl PartialOrd for Far {
    fn partial_cmp(&self, o: &Far) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

impl Ord for Far {
    fn cmp(&self, o: &Far) -> Ordering {
        self.0.total_cmp(&o.0).then(self.1.cmp(&o.1))
    }
}

fn length2(a: &Vec2) -> f64 {
    (a[0] * a[0] + a[1] * a[1]).sqrt()
}

/// The third corner of a triangle, `da` from `a` and `db` from `b`, on the right of the way from `a` to `b` or on its left.
/// None where the lengths make no triangle.
fn third(a: &Vec2, b: &Vec2, da: f64, db: f64, right: bool) -> Option<Vec2> {
    let e = [b[0] - a[0], b[1] - a[1]];
    let l = length2(&e);
    if !(l > 0.0) {
        return None;
    }
    let x = (da * da - db * db + l * l) / (2.0 * l);
    let h2 = da * da - x * x;
    if !(h2 >= -1e-9 * l * l) {
        return None;
    }
    let h = if right { h2.max(0.0).sqrt() } else { -h2.max(0.0).sqrt() };
    Some([a[0] + (e[0] * x + e[1] * h) / l, a[1] + (e[1] * x - e[0] * h) / l])
}

/// How far the origin is from the point `da` from one end of a window and `db` from the other, beyond it. None where the
/// straight way doesn't go through the window.
fn from_image(at: &[Vec2; 2], da: f64, db: f64) -> Option<f64> {
    let [a, b] = at;
    let s = third(a, b, da, db, true)?;
    (cross2(a, &s) >= 0.0 && cross2(&s, b) >= 0.0).then(|| length2(&s))
}

/// When a straight front that passes one end of a window at `da` and the other at `db` comes to the origin. None where it
/// doesn't come through the window.
fn from_front(at: &[Vec2; 2], da: f64, db: f64) -> Option<f64> {
    let [a, b] = at;
    let e = [b[0] - a[0], b[1] - a[1]];
    let l = length2(&e);
    let slope = (db - da) / l;
    if !(slope.abs() < 1.0) {
        return None;
    }
    // Along the window from a, and away from it: where the origin is, and which way the front goes.
    let (x, h) = (-(a[0] * e[0] + a[1] * e[1]) / l, cross2(a, b).abs() / l);
    let up = (1.0 - slope * slope).sqrt();
    let from = x - h * slope / up;
    (from >= 0.0 && from <= l).then(|| da + x * slope + h * up)
}

/// The windows of every corner of every triangle.
fn windows_of(m: &HullMesh, across: &Across) -> Vec<Window> {
    let mut out = Vec::with_capacity(m.tris.len() * 3);
    let gap = |a: u32, b: u32| distance(&m.pos[a as usize], &m.pos[b as usize]);
    for (i, t) in m.tris.iter().enumerate() {
        let [p, q, r] = t.v;
        if p == q || q == r || r == p {
            continue;
        }
        for k in 0..3 {
            let (c, a, b) = (t.v[k], t.v[(k + 1) % 3], t.v[(k + 2) % 3]);
            let (la, lb, l) = (gap(c, a), gap(c, b), gap(a, b));
            // a on the x axis, b on its left.
            let x = (la * la + lb * lb - l * l) / (2.0 * la);
            let pb = [x, (lb * lb - x * x).max(0.0).sqrt()];
            let first = Window { to: c, ends: [a, b], at: [[la, 0.0], pb] };
            open(m, across, first, [(a, [la, 0.0]), (b, pb)], (i as u32, (k + 1) % 3), OPEN_MOST, &mut out);
        }
    }
    out
}

/// Puts a window in the list, parted first while it is wider than a right angle: the triangle over the edge `side` (whose
/// ends are `edge`) is laid flat beside it, and where its far corner is seen through the window, that parts it in two.
fn open(m: &HullMesh, across: &Across, w: Window, edge: [(u32, Vec2); 2], side: (u32, usize), left: u32, out: &mut Vec<Window>) {
    let [a, b] = w.at;
    let wide = a[0] * b[0] + a[1] * b[1] < -1e-12 * length2(&a) * length2(&b);
    let beyond = across.at(side.0, side.1).filter(|_| wide && left > 0);
    let Some((j, l)) = beyond else { return out.push(w) };
    let d = m.tris[j as usize].v[(l + 2) % 3];
    let gap = |p: u32| distance(&m.pos[p as usize], &m.pos[d as usize]);
    let [(p, pp), (q, pq)] = edge;
    let Some(pd) = third(&pp, &pq, gap(p), gap(q), true).filter(|_| d != w.to) else { return out.push(w) };
    // The side of triangle j from the edge's end q to d, and the one from d to p: side l runs from q to p.
    let (to_q, to_p) = ((j, (l + 2) % 3), (j, (l + 1) % 3));
    let (from_a, to_b) = (cross2(&a, &pd), cross2(&pd, &b));
    // Past both by more than half a turn, it is past the one it is nearer to.
    let nearer_a = (pd[0] * a[0] + pd[1] * a[1]) * length2(&b) >= (pd[0] * b[0] + pd[1] * b[1]) * length2(&a);
    if from_a <= 0.0 && (to_b > 0.0 || nearer_a) {
        // Out of sight past a: what is seen goes on over the other side.
        open(m, across, w, [(d, pd), (q, pq)], to_q, left - 1, out);
    } else if to_b <= 0.0 {
        open(m, across, w, [(p, pp), (d, pd)], to_p, left - 1, out);
    } else {
        open(m, across, Window { to: w.to, ends: [w.ends[0], d], at: [a, pd] }, [(p, pp), (d, pd)], to_p, left - 1, out);
        open(m, across, Window { to: w.to, ends: [d, w.ends[1]], at: [pd, b] }, [(d, pd), (q, pq)], to_q, left - 1, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::faces::tests::tiles;
    use crate::build::hull::kernel::to_mesh;
    use crate::model::mat4::{multiply, rotation, translation};

    fn by_place(m: &Arc<Mesh>, sel: Vec<Vec3>, connected: bool) -> Vec<(Vec3, f64)> {
        let d = distances(m, &MeshElements::Points { points: sel }, connected, "test").unwrap_or_else(|e| panic!("{}", e.message));
        to_mesh(m).pos.into_iter().zip(d).collect()
    }

    #[test]
    fn the_shapes_are_their_formulas() {
        let at = |shape, d| weight(&Falloff { reach: 4.0, shape, connected: false }, d);
        use FalloffShape::*;
        for (shape, w) in [(Smooth, 0.15625), (Sphere, 0.4375f64.sqrt()), (Root, 0.5), (Sharp, 0.0625), (Linear, 0.25), (Constant, 1.0)] {
            assert_eq!([at(shape, 0.0), at(shape, 3.0), at(shape, 4.0), at(shape, f64::INFINITY)], [1.0, w, 0.0, 0.0]);
        }
        assert_eq!([0.0, 1e-9].map(|d| weight(&Falloff { reach: 0.0, shape: Constant, connected: false }, d)), [1.0, 0.0]);
    }

    #[test]
    fn over_a_flat_sheet_the_connected_distance_is_the_straight_one() {
        // Six by six tiles: over edges alone the far corners read too long.
        let all: Vec<([f64; 2], u8)> = (0..36).map(|i| ([f64::from(i % 6), f64::from(i / 6)], 1)).collect();
        for (p, d) in by_place(&tiles(&all), vec![[0.0; 3]], true) {
            assert!((d - length(&p)).abs() < 1e-9, "{p:?}: {d}");
        }
        // Round a corner that isn't there the way is longer than straight, and to a tile apart there is none.
        let l = tiles(&[([0.0, 0.0], 1), ([0.0, 1.0], 1), ([1.0, 1.0], 1), ([5.0, 0.0], 1)]);
        let to = |connected: bool, q: Vec3| by_place(&l, vec![[1.0, 0.0, 0.0]], connected).into_iter().find(|x| x.0 == q).map(|x| x.1);
        assert_eq!((to(true, [2.0, 1.0, 0.0]), to(false, [2.0, 1.0, 0.0])), (Some(2.0), Some(2f64.sqrt())));
        assert_eq!((to(true, [5.0, 0.0, 0.0]), to(false, [5.0, 0.0, 0.0])), (Some(f64::INFINITY), Some(4.0)));
    }

    #[test]
    fn a_turn_is_taken_by_its_angle_and_the_rest_straight() {
        let near = |a: Vec3, b: Vec3| assert!(distance(&a, &b) < 1e-9, "{a:?} is not {b:?}");
        // A quarter, and half a turn, about the line x = 1, y = 2, a foot up it.
        for (degrees, half) in [(90.0, [1.0 + 0.5f64.sqrt(), 2.0 + 0.5f64.sqrt(), 0.5]), (180.0, [1.0, 3.0, 0.5])] {
            let turn = rotation(&[0.0, 0.0, 1.0], degrees).unwrap_or_else(|e| panic!("{}", e.message));
            let part = Partly::of(&multiply(&translation(&[1.0, 2.0, 1.0]), &multiply(&turn, &translation(&[-1.0, -2.0, 0.0]))));
            near(part.place(&[2.0, 2.0, 0.0], 0.5), half);
            near(part.place(&[2.0, 2.0, 0.0], 1.0), apply_point(&part.m, &[2.0, 2.0, 0.0]));
        }
        let part = Partly::of(&translation(&[0.0, 0.0, 3.0]));
        assert!(part.turn.is_none());
        assert_eq!((part.place(&[1.0, 0.0, 0.0], 0.5), part.place(&[1.0, 0.0, 0.0], 0.0)), ([1.0, 0.0, 1.5], [1.0, 0.0, 0.0]));
    }
}
