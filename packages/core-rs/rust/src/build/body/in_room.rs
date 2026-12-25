// SPDX-License-Identifier: MIT
//! What interior/body_room.rs needs of a net that is a room's: made of a drawn room's faces, its skin with the cuts in it, and where a place on its walls went when a tool
//! changed it. A net knows nothing of rooms; what is different there is here.
//!
//! - **Its areas face into the room,** so the solid that a hull's faces enclose is what lies round the room here. A cut takes from that and makes the room larger; a union
//!   puts something solid into the room. The cutters are kept in the steps as a hull's are (cutters.rs), and played on the skin, as no part has the walls alone.
//! - **A drawn room's curves are flats.** Where those are of one curve, `rounded` puts one curved line in the place of each quarter turn of them, so that a round room is shaped
//!   by a few points as a new cylinder is.

use super::curve::at as on_curve;
use super::lies::{middle_of, uv_at, Lies, On, SAME_FT};
use super::net::{mirror_of, pair, placed, Net};
use super::shapes::net_from;
use super::skin::{skin, Surface};
use super::went::{Changed, Moves, Ways, Went};
use super::from_mesh::net_of;
use crate::build::hull::boolean::{boolean_joined, BooleanMode, BooleanOptions, BooleanOptionsNewFaces};
use crate::build::hull::kernel::SNAP_FT;
use crate::build::hull::slice::Plane;
use crate::build::hull::steps::{mirror_of_step, on_both_sides, unwrapped, CUT};
use crate::build::hull::symmetry::{is_mirrored, symmetrize_faces, Symmetry, SymmetrySpec};
use crate::build::hull::fold::flat_together;
use crate::build::shapes::{faces_from_polygons, reverse_facing};
use crate::companion::body::{BodyDrawing, BodyStep};
use crate::format::errors::SohError;
use crate::format::view::{object, text};
use crate::geometry::normals::Welder;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::mat4::{invert_affine, multiply, Mat4};
use crate::model::transform::transform_faces;
use crate::vec3::{add, add_scaled, cross, distance, dot, length, lerp, newell, scale, sub, unit_recip_or_zero as unit, Vec3};
use crate::wire::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

// ------------------------------------------------------------------ a net of a drawn room

/// A flat face of a room, three or four corners, counterclockwise seen from inside it.
pub(crate) type Poly = Vec<Vec3>;

/// The net of faces that close, those that lie in one plane and touch as one area. All of its lines are straight and hard.
pub(crate) fn net_of_faces(polys: &[Poly]) -> Result<BodyDrawing, SohError> {
    let whole = faces_from_polygons(polys, Some("the room's walls"))?;
    let mut b = MeshBuilder::new(whole.corners_len() / 3, whole.faces() as usize);
    b.copy_faces(&whole, 0..whole.faces());
    // A polygon that isn't quite flat comes as two faces; then nothing is told of which lies beside which, and each stays one.
    if whole.faces() as usize == polys.len() {
        for group in level_groups(polys).into_iter().filter(|g| g.len() > 1) {
            b.one_face(group);
        }
    }
    let mut net = net_of(&b.finish(None))?;
    net.areas.iter_mut().for_each(|a| a.turned = false);
    begin_as_drawn(&mut net, polys);
    without_idle_points(&mut net);
    Ok(net)
}

/// The polygons that lie in one plane and share edges, by their numbers.
fn level_groups(polys: &[Poly]) -> Vec<Vec<u32>> {
    let mut w = Welder::new();
    let rings: Vec<Vec<u32>> = polys.iter().map(|p| p.iter().map(|q| w.id(q)).collect()).collect();
    let mut at: HashMap<(u32, u32), usize> = HashMap::new();
    for (i, r) in rings.iter().enumerate() {
        at.extend((0..r.len()).map(|k| ((r[k], r[(k + 1) % r.len()]), i)));
    }
    let normals: Vec<Vec3> = polys.iter().map(|p| unit(&newell(p))).collect();
    let mut done = vec![false; polys.len()];
    let mut out = vec![];
    for i in 0..polys.len() {
        if done[i] {
            continue;
        }
        done[i] = true;
        let (mut group, mut k) = (vec![i], 0);
        while k < group.len() {
            let r = &rings[group[k]];
            for e in 0..r.len() {
                let Some(j) = at.get(&(r[(e + 1) % r.len()], r[e])).copied().filter(|j| !done[*j]) else { continue };
                if dot(&normals[i], &normals[j]) > 1.0 - 1e-9 && flat_together(&[polys[i].clone(), polys[j].clone()]) {
                    done[j] = true;
                    group.push(j);
                }
            }
            k += 1;
        }
        group.sort_unstable();
        out.push(group.into_iter().map(|x| x as u32).collect());
    }
    out
}

/// Has the ring of an area that is one polygon begin where that did, so that its face is made as it was.
fn begin_as_drawn(net: &mut BodyDrawing, polys: &[Poly]) {
    let places: HashMap<[u64; 3], u32> = net.points.iter().map(|p| (p.at.map(|x| (x + 0.0).to_bits()), p.id)).collect();
    let mut by: HashMap<Vec<u32>, Vec<u32>> = HashMap::new();
    for p in polys {
        let Some(ring) = p.iter().map(|q| places.get(&q.map(|x| (x + 0.0).to_bits())).copied()).collect::<Option<Vec<u32>>>() else { continue };
        let mut key = ring.clone();
        key.sort_unstable();
        by.insert(key, ring);
    }
    for a in &mut net.areas {
        let mut key = a.ring.clone();
        key.sort_unstable();
        let first = by.get(&key).and_then(|r| a.ring.iter().position(|p| *p == r[0]));
        a.ring.rotate_left(first.unwrap_or(0));
    }
}

/// Takes out points in the middle of a straight line on which nothing else ends.
fn without_idle_points(net: &mut BodyDrawing) {
    let at: HashMap<u32, Vec3> = net.points.iter().map(|p| (p.id, p.at)).collect();
    let ids: Vec<u32> = net.points.iter().map(|p| p.id).collect();
    for p in ids {
        let own: Vec<usize> = net.lines.iter().enumerate().filter(|(_, l)| l.ends.contains(&p)).map(|x| x.0).collect();
        let [i, j] = own[..] else { continue };
        let far = |k: usize| net.lines[k].ends[usize::from(net.lines[k].ends[0] == p)];
        let (a, b) = (far(i), far(j));
        let straight = dot(&unit(&sub(&at[&a], &at[&p])), &unit(&sub(&at[&b], &at[&p]))) < -1.0 + 1e-10;
        let taken = net.lines.iter().any(|l| pair(l.ends[0], l.ends[1]) == pair(a, b));
        if !straight || taken || net.areas.iter().any(|x| x.ring.len() < 4 && x.ring.contains(&p)) {
            continue;
        }
        net.lines[i].ends = [a, b];
        net.lines.remove(j);
        net.points.retain(|x| x.id != p);
        net.areas.iter_mut().for_each(|x| x.ring.retain(|q| *q != p));
    }
}

/// The net of a hallway: faces that need not be flat, each of three or four corners. The second list has for each whether its first and third edge run across the way.
pub(crate) fn net_of_strips(polys: &[Poly], across: &[bool]) -> Result<(BodyDrawing, HashSet<u32>), SohError> {
    let mut w = Welder::new();
    let rings: Vec<Vec<u32>> = polys
        .iter()
        .map(|p| {
            let mut r: Vec<u32> = p.iter().map(|q| w.id(q)).collect();
            r.dedup();
            r
        })
        .collect();
    let places: Vec<Vec3> = (0..w.count() as u32).map(|i| w.at(i)).collect();
    let mut net = net_from(&places, &rings, true, |_, _| true);
    net.plain_lines = true;
    let mut out = HashSet::new();
    {
        let read = Net::of(&net)?;
        for (r, _) in rings.iter().zip(across).filter(|(r, a)| **a && r.len() == 4) {
            out.extend([(r[0], r[1]), (r[2], r[3])].iter().filter_map(|(p, q)| read.line(p + 1, q + 1)).map(|l| l.id));
        }
    }
    Ok((net, out))
}

// ------------------------------------------------------------------ flats that stand for a curve

/// One curve turns no further than this, a hair over a quarter, and between two flats of it no further than that, a hair over a twelfth.
const MOST_TURN: f64 = std::f64::consts::FRAC_PI_2 + 0.01;
const MOST_BREAK: f64 = std::f64::consts::PI / 6.0 + 0.02;
/// So far may a corner of the flats lie off the curve that takes their place, about half a centimeter.
const OFF_CURVE_FT: f64 = 0.02;
/// Two ways that turn less than this run on into each other: cos 5°.
const RUNS_ON: f64 = 0.9962;

/// Points across the way of some flats, side by side, and the lines on to the next such row, one a point.
struct Row {
    points: Vec<u32>,
    on: Vec<u32>,
}

/// A net whose curves are cut into flats, with curves in their place. `across`: the lines that run across the way; `idle`: those of them that only part one curve, and may go.
/// What comes to no body is given back as it was.
pub(crate) fn rounded(net: &BodyDrawing, across: &HashSet<u32>, idle: &HashSet<u32>) -> BodyDrawing {
    match rounded_or_not(net, across, idle) {
        Some(b) if Net::of(&b).is_ok() => b,
        _ => net.clone(),
    }
}

fn rounded_or_not(b: &BodyDrawing, across: &HashSet<u32>, idle: &HashSet<u32>) -> Option<BodyDrawing> {
    let net = Net::of(b).ok()?;
    let sets = idle_sets(&net, idle);
    let of: HashMap<u32, usize> = sets.iter().enumerate().flat_map(|(i, s)| s.iter().map(move |p| (*p, i))).collect();
    let mut seen: HashSet<usize> = HashSet::new();
    let mut gone: HashSet<u32> = HashSet::new();
    // The first line of each stretch that became one, with its ends and handles, and the others.
    let mut curved: HashMap<u32, ([u32; 2], [Vec3; 2])> = HashMap::new();
    let mut lost: HashSet<u32> = HashSet::new();
    for first in 0..sets.len() {
        if seen.contains(&first) {
            continue;
        }
        let Some(rows) = rows_through(&net, &sets, &of, idle, first, &mut seen) else { continue };
        let places = |c: usize, from: usize, to: usize| -> Vec<Vec3> { (from..=to).map(|k| net.at(rows[k].points[c])).collect() };
        let mut from = 0;
        while from + 1 < rows.len() {
            let fits = |to: usize| (0..rows[from].points.len()).map(|c| curve_through(&places(c, from, to))).collect::<Option<Vec<[Vec3; 2]>>>();
            // As far as one curve goes; a closed one comes back to its first row, which stays.
            let far = (from + 2..rows.len()).take_while(|to| fits(*to).is_some()).last();
            let Some(to) = far else {
                from += 1;
                continue;
            };
            let Some(handles) = fits(to) else { break };
            for (c, h) in handles.into_iter().enumerate() {
                curved.insert(rows[from].on[c], ([rows[from].points[c], rows[to].points[c]], h));
                lost.extend(rows[from + 1..to].iter().map(|r| r.on[c]));
            }
            gone.extend(rows[from + 1..to].iter().flat_map(|r| r.points.iter().copied()));
            from = to;
        }
    }
    if curved.is_empty() {
        return None;
    }
    let mut to = b.clone();
    let cut: HashSet<u32> = b.lines.iter().filter(|l| idle.contains(&l.id) && l.ends.iter().all(|p| gone.contains(p))).map(|l| l.id).collect();
    join_areas(&mut to, &net, &cut);
    to.areas.iter_mut().for_each(|a| a.ring.retain(|p| !gone.contains(p)));
    to.points.retain(|p| !gone.contains(&p.id));
    to.lines.retain(|l| !cut.contains(&l.id) && !lost.contains(&l.id));
    for l in &mut to.lines {
        if let Some((ends, h)) = curved.get(&l.id) {
            (l.ends, l.straight, l.handles, l.held) = (*ends, false, Some(*h), true);
        }
    }
    soft_where_it_runs_on(&mut to, across);
    Some(to)
}

/// The points that idle lines join, set by set; those alone at each of whose points one line comes in and one goes on.
fn idle_sets(net: &Net, idle: &HashSet<u32>) -> Vec<Vec<u32>> {
    let mut done: HashSet<u32> = HashSet::new();
    let mut out = vec![];
    for l in net.body.lines.iter().filter(|l| idle.contains(&l.id)) {
        if done.contains(&l.ends[0]) {
            continue;
        }
        let (mut set, mut k) = (vec![l.ends[0]], 0);
        done.insert(l.ends[0]);
        while k < set.len() {
            for x in net.lines_at(set[k]).iter().filter(|x| idle.contains(x)).filter_map(|x| net.line_by(*x)) {
                set.extend(x.ends.iter().copied().filter(|p| done.insert(*p)));
            }
            k += 1;
        }
        if set.iter().all(|p| net.lines_at(*p).iter().filter(|x| !idle.contains(x)).count() == 2) {
            out.push(set);
        }
    }
    out
}

/// The rows that a set of points is one of, from one end to the other. A closed run begins with it and ends with it. Marks the sets on the way as seen.
fn rows_through(net: &Net, sets: &[Vec<u32>], of: &HashMap<u32, usize>, idle: &HashSet<u32>, first: usize, seen: &mut HashSet<usize>) -> Option<Vec<Row>> {
    seen.insert(first);
    let start = sets[first].clone();
    let lines = ways_on(net, &start, idle)?;
    let mut sides: Vec<Vec<Row>> = vec![];
    for way in lines {
        let mut rows = vec![Row { points: start.clone(), on: way }];
        loop {
            let last = rows.last()?;
            let next: Vec<u32> = last.points.iter().zip(&last.on).map(|(p, l)| net.line_by(*l).map(|l| if l.ends[0] == *p { l.ends[1] } else { l.ends[0] })).collect::<Option<_>>()?;
            let set = of.get(&next[0]).copied().filter(|s| sets[*s].len() == next.len() && next.iter().all(|p| of.get(p) == Some(s)));
            let Some(set) = set else {
                rows.push(Row { points: next, on: vec![] });
                break;
            };
            if set == first {
                // All the way round.
                if next != start {
                    return None;
                }
                rows.push(Row { points: next, on: vec![] });
                return Some(rows);
            }
            if !seen.insert(set) {
                return None;
            }
            let came = last.on.clone();
            let on = next.iter().zip(&came).map(|(p, l)| net.lines_at(*p).iter().copied().find(|x| x != l && !idle.contains(x))).collect::<Option<Vec<u32>>>()?;
            rows.push(Row { points: next, on });
        }
        sides.push(rows);
    }
    let (on, back) = (sides.pop()?, sides.pop()?);
    // Backward: each row's lines lead to the row that is after it now.
    let mut all: Vec<Row> = vec![];
    for k in (1..back.len()).rev() {
        all.push(Row { points: back[k].points.clone(), on: back[k - 1].on.clone() });
    }
    all.extend(on);
    Some(all)
}

/// For a set of points, the lines that lead away from it on its one side and on its other, each list in the order of the points.
fn ways_on(net: &Net, set: &[u32], idle: &HashSet<u32>) -> Option<[Vec<u32>; 2]> {
    let others = |p: u32| -> Vec<u32> { net.lines_at(p).iter().copied().filter(|l| !idle.contains(l)).collect() };
    let mut to: HashMap<u32, u32> = HashMap::from([(set[0], *others(set[0]).first()?)]);
    let mut open = vec![set[0]];
    while let Some(p) = open.pop() {
        for x in net.lines_at(p).iter().filter(|x| idle.contains(x)) {
            let q = net.line_by(*x)?.ends.into_iter().find(|q| *q != p)?;
            // The area between the two on that side has both of their lines.
            let side = net.beside(*x).iter().copied().find(|a| net.lines_of(*a).contains(&to[&p]))?;
            let own = net.lines_of(side);
            let l = others(q).into_iter().find(|l| own.contains(l))?;
            match to.insert(q, l) {
                None => open.push(q),
                Some(was) if was != l => return None,
                Some(_) => {}
            }
        }
    }
    let on: Vec<u32> = set.iter().map(|p| to.get(p).copied()).collect::<Option<_>>()?;
    let back = set.iter().zip(&on).map(|(p, l)| others(*p).into_iter().find(|x| x != l)).collect::<Option<_>>()?;
    Some([back, on])
}

/// The handles, as ways from both ends, of one curve through places on a curve; None where one can't be.
fn curve_through(at: &[Vec3]) -> Option<[Vec3; 2]> {
    let n = at.len();
    let ways: Vec<Vec3> = at.windows(2).map(|w| unit(&sub(&w[1], &w[0]))).collect();
    let turns: Vec<f64> = ways.windows(2).map(|w| crate::js::jsmath::acos(dot(&w[0], &w[1]).clamp(-1.0, 1.0))).collect();
    if turns.iter().any(|t| *t > MOST_BREAK) {
        return None;
    }
    // Half a flat's turn more at each end, by which the curve leaves and comes in.
    let [first, last] = [end_way(&at[0], &at[1], &at[2]), end_way(&at[n - 1], &at[n - 2], &at[n - 3])];
    if crate::js::jsmath::acos((-dot(&first, &last)).clamp(-1.0, 1.0)) > MOST_TURN {
        return None;
    }
    let long: Vec<f64> = at.windows(2).map(|w| distance(&w[0], &w[1])).collect();
    let whole: f64 = long.iter().sum();
    let mut share: Vec<f64> = std::iter::once(0.0).chain(long.iter().scan(0.0, |a, l| { *a += l / whole; Some(*a) })).collect();
    let (a, z) = (at[0], at[n - 1]);
    let mut reach = [whole / 3.0; 2];
    for _ in 0..6 {
        // How long the two handles are, by the least squares.
        let (mut m, mut r) = ([0.0; 3], [0.0; 2]);
        for (p, t) in at.iter().zip(&share).take(n - 1).skip(1) {
            let s = 1.0 - t;
            let (w, v) = (scale(&first, 3.0 * s * s * t), scale(&last, 3.0 * s * t * t));
            let still = add(&scale(&a, s * s * s + 3.0 * s * s * t), &scale(&z, t * t * t + 3.0 * s * t * t));
            let off = sub(p, &still);
            m = [m[0] + dot(&w, &w), m[1] + dot(&w, &v), m[2] + dot(&v, &v)];
            r = [r[0] + dot(&w, &off), r[1] + dot(&v, &off)];
        }
        let det = m[0] * m[2] - m[1] * m[1];
        // One place between them says nothing of each alone.
        reach = if det.abs() > 1e-9 * m[0] * m[2] { [(r[0] * m[2] - r[1] * m[1]) / det, (r[1] * m[0] - r[0] * m[1]) / det] } else { [(r[0] + r[1]) / (m[0] + 2.0 * m[1] + m[2]); 2] };
        let c = [a, add_scaled(&a, &first, reach[0]), add_scaled(&z, &last, reach[1]), z];
        for (p, t) in at.iter().zip(share.iter_mut()).take(n - 1).skip(1) {
            let d = [sub(&c[1], &c[0]), sub(&c[2], &c[1]), sub(&c[3], &c[2])];
            let along = scale(&lerp(&lerp(&d[0], &d[1], *t), &lerp(&d[1], &d[2], *t), *t), 3.0);
            *t = (*t + dot(&sub(p, &on_curve(&c, *t)), &along) / dot(&along, &along).max(1e-12)).clamp(0.0, 1.0);
        }
    }
    if reach.iter().any(|x| !(*x > 0.0 && *x < whole)) {
        return None;
    }
    let c = [a, add_scaled(&a, &first, reach[0]), add_scaled(&z, &last, reach[1]), z];
    let near = at.iter().zip(&share).all(|(p, t)| distance(p, &on_curve(&c, *t)) <= OFF_CURVE_FT);
    near.then(|| [scale(&first, reach[0]), scale(&last, reach[1])])
}

/// The way in which a curve through three places leaves the first: that of the circle through them.
fn end_way(a: &Vec3, b: &Vec3, c: &Vec3) -> Vec3 {
    let (u, v) = (sub(b, a), sub(c, a));
    let (uu, vv) = (dot(&u, &u), dot(&v, &v));
    let n = cross(&u, &v);
    if length(&n) <= 1e-9 * (uu * vv).sqrt() {
        return unit(&u);
    }
    // Square to the way to the circle's middle.
    let to_middle = add(&scale(&cross(&v, &n), -uu), &scale(&cross(&u, &n), vv));
    let way = unit(&cross(&n, &to_middle));
    if dot(&way, &u) < 0.0 { scale(&way, -1.0) } else { way }
}

/// The areas on both sides of these lines as one, under the lowest of their ids.
fn join_areas(to: &mut BodyDrawing, net: &Net, cut: &HashSet<u32>) {
    let mut group: BTreeMap<u32, u32> = net.body.areas.iter().map(|a| (a.id, a.id)).collect();
    fn root(g: &BTreeMap<u32, u32>, mut x: u32) -> u32 {
        while let Some(up) = g.get(&x).copied().filter(|u| *u != x) {
            x = up;
        }
        x
    }
    for l in net.body.lines.iter().filter(|l| cut.contains(&l.id)) {
        if let [a, b] = net.beside(l.id) {
            let (a, b) = (root(&group, *a), root(&group, *b));
            group.insert(a.max(b), a.min(b));
        }
    }
    let mut sides: BTreeMap<u32, Vec<[u32; 2]>> = BTreeMap::new();
    for a in &net.body.areas {
        let own = sides.entry(root(&group, a.id)).or_default();
        for k in 0..a.ring.len() {
            let (p, q) = (a.ring[k], a.ring[(k + 1) % a.ring.len()]);
            if net.line(p, q).is_some_and(|l| !cut.contains(&l.id)) {
                own.push([p, q]);
            }
        }
    }
    to.areas.retain(|a| root(&group, a.id) == a.id);
    for a in &mut to.areas {
        let Some(own) = sides.get(&a.id) else { continue };
        let next: HashMap<u32, u32> = own.iter().map(|[p, q]| (*p, *q)).collect();
        let Some(first) = a.ring.iter().copied().find(|p| next.contains_key(p)) else { continue };
        let mut ring = vec![first];
        while let Some(p) = next.get(&ring[ring.len() - 1]).filter(|p| **p != first && ring.len() < own.len()) {
            ring.push(*p);
        }
        a.ring = ring;
    }
}

/// A line across the way is soft where a curve runs on over it at both its ends.
fn soft_where_it_runs_on(b: &mut BodyDrawing, across: &HashSet<u32>) {
    let at: HashMap<u32, Vec3> = b.points.iter().map(|p| (p.id, p.at)).collect();
    let mut on: HashMap<u32, Vec<(Vec3, bool)>> = HashMap::new();
    for l in b.lines.iter().filter(|l| !across.contains(&l.id)) {
        for k in 0..2 {
            let way = l.handles.map_or_else(|| sub(&at[&l.ends[1 - k]], &at[&l.ends[k]]), |h| h[k]);
            on.entry(l.ends[k]).or_default().push((unit(&way), !l.straight));
        }
    }
    let runs = |p: &u32| matches!(on.get(p).map(|l| &l[..]), Some([(a, x), (b, y)]) if (*x || *y) && -dot(a, b) > RUNS_ON);
    for l in b.lines.iter_mut().filter(|l| across.contains(&l.id)) {
        if l.ends.iter().all(runs) {
            l.hard = false;
        }
    }
}

// ------------------------------------------------------------------ the skin, with its cuts

/// What a face of a room's walls is of.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub(crate) enum FaceIn {
    Area(u32),
    Cut { step: u32, area: u32 },
}

/// The walls of a room that is a body: faces that look into it, and what each is of. In the frame that the net's own leads to.
pub(crate) struct RoomSkin {
    pub faces: Arc<Mesh>,
    pub of: Vec<FaceIn>,
    /// Whether anything was cut from it, so that its faces are cut anew.
    pub cut: bool,
    /// For each step whether it meets the walls still.
    pub fits: Vec<bool>,
}

/// The skin of a room's net with its cuts in it. A cut that meets it no more is left out, as in a hull.
pub(crate) fn skin_in_room(b: &BodyDrawing) -> Result<RoomSkin, SohError> {
    let own = skin(b)?;
    let whole = RoomSkin { of: own.of.iter().map(|x| FaceIn::Area(x.area)).collect(), faces: own.faces.clone(), cut: false, fits: vec![false; b.steps.len()] };
    if b.steps.is_empty() {
        return Ok(whole);
    }
    let mut out = own.faces.clone();
    let mut cutters: Vec<(u32, super::skin::Skin, Lies)> = vec![];
    let mut fits = vec![];
    for s in &b.steps {
        fits.push(false);
        let Some((of, solids)) = solids_of(b, s)? else { continue };
        let mut next = out.clone();
        let done = solids.iter().try_for_each(|m| -> Result<(), SohError> {
            next = cut_once(&next, m, mode_of(s))?;
            Ok(())
        });
        if done.is_ok() {
            fits.pop();
            fits.push(true);
            out = next;
            for m in solids {
                cutters.push((s.id, super::skin::Skin { faces: m.clone(), of: of.clone(), lines: vec![] }, Lies::on(&m)));
            }
        }
    }
    if Arc::ptr_eq(&out, &own.faces) {
        return Ok(whole);
    }
    let lies = Lies::on(&own.faces);
    let one = |f: u32| -> FaceIn {
        let none = FaceIn::Area(own.of.first().map_or(0, |x| x.area));
        let Some((p, n)) = middle_of(&out, f) else { return none };
        if let Some(on) = lies.near(&p, Some(&n), SAME_FT) {
            return FaceIn::Area(own.of[on.face as usize].area);
        }
        let cut = cutters.iter().rev().find_map(|(step, s, l)| l.near_either(&p, &n, SAME_FT).map(|on| FaceIn::Cut { step: *step, area: s.of[on.face as usize].area }));
        cut.or_else(|| lies.near(&p, None, f64::INFINITY).map(|on| FaceIn::Area(own.of[on.face as usize].area))).unwrap_or(none)
    };
    Ok(RoomSkin { of: (0..out.faces()).map(one).collect(), faces: out, cut: true, fits })
}

/// The faces of a step's cutter in the frame of the room, and of its mirror image where the cut was done on both sides. None for a step without one.
#[allow(clippy::type_complexity)]
fn solids_of(b: &BodyDrawing, s: &BodyStep) -> Result<Option<(Vec<super::skin::FaceOf>, Vec<Arc<Mesh>>)>, SohError> {
    let Some(c) = &s.cutter else { return Ok(None) };
    let own = skin(&BodyDrawing { frame: multiply(&b.frame, &c.frame), ..(**c).clone() })?;
    let mut all = vec![own.faces.clone()];
    if let Some(m) = mirror_of_step(s)? {
        let there = multiply(&b.frame, &multiply(&m, &invert_affine(&b.frame)?));
        all.push(transform_faces(&own.faces, &there)?);
    }
    Ok(Some((own.of, all)))
}

/// Whether a step takes from what is round the room, or puts its cutter into it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum CutsHow {
    Out,
    In,
}

fn mode_of(s: &BodyStep) -> CutsHow {
    let mode = unwrapped(s).1.get(2).and_then(|o| if let Value::Obj(m) = o { m.get("mode") } else { None });
    if matches!(mode, Some(Value::Str(m)) if m == "union") { CutsHow::In } else { CutsHow::Out }
}

/// Walls that look into a room, cut once.
fn cut_once(walls: &Arc<Mesh>, solid: &Arc<Mesh>, how: CutsHow) -> Result<Arc<Mesh>, SohError> {
    let air = reverse_facing(walls);
    let mode = if how == CutsHow::Out { BooleanMode::Union } else { BooleanMode::Difference };
    let made = boolean_joined(&air, solid, mode, &BooleanOptions { new_faces: Some(BooleanOptionsNewFaces::Own), what: Some("the cut".to_owned()) })?;
    if made.seams.is_empty() {
        return Err(SohError::new("the cutter doesn't meet the walls of this room, so there is nothing to cut"));
    }
    Ok(reverse_facing(&made.faces))
}

/// A room's net with one more cut in it, by a body in the same frame that `b`'s leads to. Refused with its reason where it doesn't meet the walls.
pub(crate) fn with_cut(b: &BodyDrawing, by: &BodyDrawing, how: CutsHow) -> Result<BodyDrawing, SohError> {
    let args = cut_args(how);
    with_step(b, by, how, CUT, args)
}

/// The same on a room that is kept alike on both sides of a plane, whichever side the cutter is on. `faces`: the cutter's own.
///
/// - One clear of the plane is kept once, with its mirror in the step, so that opening it later changes both sides.
/// - One that reaches the plane would meet its own image there. The two become one cutter: the side of it that is kept, made whole, as the hull itself is after a cut.
pub(crate) fn with_cut_on_both(b: &BodyDrawing, by: &BodyDrawing, faces: &Arc<Mesh>, how: CutsHow, alike: &Symmetry) -> Result<BodyDrawing, SohError> {
    let off = |p: &Vec3| alike.sgn * (p[alike.k] - alike.at);
    let [low, high] = faces.shape.pos.view().iter().map(off).fold([f64::INFINITY, f64::NEG_INFINITY], |[l, h], x| [l.min(x), h.max(x)]);
    if low <= SNAP_FT && high >= -SNAP_FT {
        // One that only touches the plane from the other side has nothing on the side that is kept.
        let keep = if high <= SNAP_FT { !alike.keep } else { alike.keep };
        let spec = SymmetrySpec { axis: Some(alike.axis), at: Some(alike.at), keep: Some(keep), twin: None };
        if is_mirrored(faces, &spec, None)? {
            return with_cut(b, by, how);
        }
        let whole = symmetrize_faces(faces, &spec, "the cutter can't be made alike on both sides", Some("the cutter"), None)?.faces;
        return with_cut(b, &net_of(&whole)?, how);
    }
    let mirror = mirror_of(alike);
    let back = invert_affine(&b.frame)?;
    let normal: Vec3 = std::array::from_fn(|k| if k == alike.k { alike.sgn } else { 0.0 });
    let plane = Plane { point: scale(&normal, alike.sgn * alike.at), normal };
    let (op, args) = on_both_sides(CUT, cut_args(how), &plane, &back)?;
    let as_kept = mirror_of_step(&BodyStep { id: 0, op: op.to_owned(), args: args.clone(), cutter: None, extra: None })?;
    let there = multiply(&back, &multiply(&mirror, &b.frame));
    if as_kept.is_some_and(|m| m.iter().zip(&there).all(|(x, y)| (x - y).abs() < 1e-7)) {
        return with_step(b, by, how, op, args);
    }
    // In a frame that is stretched at a slant to the plane the mirror is none, and each side has a cut of its own.
    let far = BodyDrawing { frame: multiply(&mirror, &by.frame), ..by.clone() };
    with_cut(&with_cut(b, by, how)?, &far, how)
}

fn cut_args(how: CutsHow) -> Vec<Value> {
    vec![Value::Null, Value::Null, object([("mode", text(if how == CutsHow::In { "union" } else { "hole" }))])]
}

fn with_step(b: &BodyDrawing, by: &BodyDrawing, how: CutsHow, op: &str, args: Vec<Value>) -> Result<BodyDrawing, SohError> {
    let mut to = b.clone();
    let id = to.new_id();
    let cutter = BodyDrawing { frame: multiply(&invert_affine(&b.frame)?, &by.frame), steps: vec![], print: Default::default(), ..by.clone() };
    let step = BodyStep { id, op: op.to_owned(), args, cutter: Some(Arc::new(cutter)), extra: None };
    let mut now = skin_in_room(b)?.faces;
    if let Some((_, solids)) = solids_of(b, &step)? {
        for (k, s) in solids.iter().enumerate() {
            now = cut_once(&now, s, how).map_err(|e| if k == 0 { e } else { SohError { message: format!("on the other side of the room, as Symmetry is on: {}", e.message), ..e } })?;
        }
    }
    to.steps.push(step);
    Ok(to)
}

// ------------------------------------------------------------------ where a place went

/// What a tool did to a room's walls: which area each is now, and where what is on one went.
pub(crate) struct WallsWent<'a> {
    was: &'a super::skin::Skin,
    lies: &'a Lies,
    ways: &'a Ways<'a>,
    moves: Moves<'a>,
    went: &'a Went,
}

/// How the wall beside a place went.
#[derive(Clone, Copy, Debug)]
pub(crate) struct WallMoved {
    /// The place on it that is nearest, and which way it faced there, into the room, and faces now.
    pub foot: Vec3,
    pub was: Vec3,
    pub now: Vec3,
    /// How far it went the way it faces. Where in its own plane its points went says nothing of what is on it.
    pub by: Vec3,
}

impl WallMoved {
    pub fn is_still(&self) -> bool {
        length(&self.by) < 1e-6 && dot(&self.was, &self.now) > 1.0 - 1e-12
    }

    /// What a thing on it goes by, with the turn of the wall.
    pub fn turned(&self) -> Mat4 {
        turned_onto(&self.was, &self.now, &self.foot, &add(&self.foot, &self.by))
    }
}

impl WallsWent<'_> {
    /// Each old area with each that has a piece of it now.
    pub fn pairs(&self) -> Vec<(u32, u32)> {
        let mut out: Vec<(u32, u32)> = vec![];
        for a in &self.ways.was.body.areas {
            match self.went.areas.get(&a.id) {
                Some(l) => out.extend(l.iter().map(|p| (a.id, p.new))),
                None if self.ways.now.area(a.id).is_some() => out.push((a.id, a.id)),
                None => {}
            }
        }
        out
    }

    fn moved(&self, on: &On) -> Option<WallMoved> {
        let (area, uv) = uv_at(self.was, on);
        let to = self.moves.place(&on.at)?;
        let (new, there) = self.ways.on(area, uv)?;
        let way = |net: &Net, area: u32, uv: [f64; 2]| Surface::of(net, area).ok().map(|s| s.spot(uv).normal);
        let (was, now) = (way(self.ways.was, area, uv)?, way(self.ways.now, new, there)?);
        Some(WallMoved { foot: on.at, was, now, by: scale(&was, dot(&sub(&to, &on.at), &was)) })
    }

    /// The wall nearest to a place that faces `facing`, no further off than `reach`. None where there is none, or it is gone.
    pub fn wall_at(&self, at: &Vec3, facing: &Vec3, reach: f64) -> Option<WallMoved> {
        self.moved(&self.lies.near(at, Some(facing), reach)?)
    }

    /// The walls within `reach` of any of these places, each once, by the place that is nearest to it.
    pub fn walls_near(&self, places: &[Vec3], reach: f64) -> Vec<WallMoved> {
        let mut near: BTreeMap<u32, On> = BTreeMap::new();
        for on in places.iter().flat_map(|p| self.lies.all_near(p, reach)) {
            let area = self.was.of[on.face as usize].area;
            if near.get(&area).is_none_or(|x| on.off < x.off) {
                near.insert(area, on);
            }
        }
        near.values().filter_map(|on| self.moved(on)).collect()
    }
}

/// The least turn that takes a way to another, about `from`, and then the move from there to `to`.
fn turned_onto(a: &Vec3, b: &Vec3, from: &Vec3, to: &Vec3) -> Mat4 {
    let (v, c) = (cross(a, b), dot(a, b));
    let mut m = crate::model::mat4::identity();
    // Turned right over there is no least turn, and what was on such a wall keeps the way it stood.
    if c > -0.99 && length(&v) > 1e-9 {
        let k = [[0.0, -v[2], v[1]], [v[2], 0.0, -v[0]], [-v[1], v[0], 0.0]];
        for r in 0..3 {
            for s in 0..3 {
                let kk: f64 = (0..3).map(|i| k[r][i] * k[i][s]).sum();
                m[4 * r + s] += k[r][s] + kk / (1.0 + c);
            }
        }
    }
    for r in 0..3 {
        m[4 * r + 3] = to[r] - (0..3).map(|s| m[4 * r + s] * from[s]).sum::<f64>();
    }
    m
}

/// Asks where what is on the walls of `old` went, of which a tool made `x`. Both nets have the same frame; places are where that leads.
pub(crate) fn with_walls_went<T>(old: &BodyDrawing, x: &Changed, ask: impl FnOnce(&WallsWent<'_>) -> Result<T, SohError>) -> Result<T, SohError> {
    let (here, there) = (placed(old)?, placed(&x.to)?);
    let (net, next) = (Net::of(&here)?, Net::of(&there)?);
    let was = skin(&here)?;
    let lies = Lies::on(&was.faces);
    let ways = Ways::new(&net, &next, &x.went);
    let kept = HashSet::new();
    let went = WallsWent { was: &was, lies: &lies, ways: &ways, moves: Moves::new(&ways, &was, &lies, &kept, vec![]), went: &x.went };
    ask(&went)
}

// ------------------------------------------------------------------ what is at a place

/// Of the lines of a net as they are drawn (`Skin::lines`) the one nearest to a place, and how near.
pub(crate) fn line_near(lines: &[(u32, Vec<Vec3>)], at: &Vec3) -> Option<(u32, f64)> {
    let far = |l: &[Vec3]| l.windows(2).map(|w| crate::vec3::distance2_to_segment(at, &w[0], &w[1])).fold(f64::INFINITY, f64::min).sqrt();
    lines.iter().map(|(id, l)| (*id, far(l))).min_by(|a, b| a.1.total_cmp(&b.1))
}
