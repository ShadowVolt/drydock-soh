// SPDX-License-Identifier: MIT
//! The knife's lines walked over the surface: from face to face, each step in the plane through the view and its two ends, and
//! every place worked out once, for all faces and lines that come to it.

// A NaN is no yes.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use super::net::beside_by;
use super::ready::{Halt, Ready, ReadyLine, ReadyOn};
use super::{KnifeLine, KnifeView};
use crate::build::hull::faces::{faces_of, FaceKind, Faces};
use crate::build::hull::frames::point_text;
use crate::build::hull::kernel::{closest_on_tri, plane_axes, SNAP_FT};
use crate::build::hull::welded_view::WeldedView;
use crate::build::shapes::MIN_EDGE_FT;
use crate::format::errors::SohError;
use crate::geometry::rasterise::{tri_collapsed, FUZZ};
use crate::geometry::ray_index::RayIndex;
use crate::mesh::Mesh;
use crate::vec3::{add, add_scaled, box_of, clamp01, cross, cross2, distance, distance2_to_segment, dot, length, lerp_weighted, scale, sub, Vec2, Vec3};
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

const HIDDEN: &str = "the line comes to a side that can't be seen from there";
const BEHIND: &str = "the line goes behind another face";
const OPEN: &str = "the line runs off the edge of the part";
const THREE: &str = "the line comes to an edge that two faces don't simply share; click a point on that edge to go on from it";
const NO_WAY: &str = "the surface seen doesn't lead straight to the next point";
const IN_LINE: &str = "the next point lies right behind the last one in this view";

/// How squarely a face has to look at the view to be seen: the sine of 0.0001 degrees or so.
const EDGE_ON: f64 = 1e-6;
/// How far from a corner that a line passes a named place may be that it takes in, in times as near as the line may be pulled.
const NAMED_BY: f64 = 10.0;
/// How far off a leg's plane the triangles that may hide it are gathered, so that a step a little beside it asks the same ones.
const BAND_FT: f64 = 16.0 * SNAP_FT;

impl KnifeView {
    /// The way one looks at `p`.
    fn ray(&self, p: &Vec3) -> Vec3 {
        match self {
            KnifeView::Eye(e) => sub(p, e),
            KnifeView::Along(d) => *d,
        }
    }

    /// The unit normal of the plane through the view and two places; None where one lies behind the other.
    fn plane(&self, p: &Vec3, q: &Vec3) -> Option<Vec3> {
        let ray = self.ray(p);
        let n = cross(&ray, &sub(q, p));
        let l = length(&n);
        (l > MIN_EDGE_FT * length(&ray) && l > 0.0).then(|| scale(&n, 1.0 / l))
    }

    /// Whether a face that looks along `out` is seen from its front at `p`.
    fn sees(&self, out: &Vec3, p: &Vec3) -> bool {
        let ray = self.ray(p);
        -dot(out, &ray) > EDGE_ON * length(&ray)
    }
}

/// Projects any line with `project == true` onto `faces` along its view ray before walking.
/// Returns a borrowed slice without allocating when no line requests projection.
pub(super) fn project_lines<'a>(faces: &Mesh, lines: &'a [KnifeLine], what: &str) -> Result<Cow<'a, [KnifeLine]>, SohError> {
    if !lines.iter().any(|l| l.project) {
        return Ok(Cow::Borrowed(lines));
    }
    let Some(bounds) = box_of(faces.shape.pos.view().iter()) else {
        return Err(SohError::new(format!("{what}: the part has no faces to project onto")));
    };
    let corners = [
        [bounds.min[0], bounds.min[1], bounds.min[2]],
        [bounds.max[0], bounds.min[1], bounds.min[2]],
        [bounds.min[0], bounds.max[1], bounds.min[2]],
        [bounds.max[0], bounds.max[1], bounds.min[2]],
        [bounds.min[0], bounds.min[1], bounds.max[2]],
        [bounds.max[0], bounds.min[1], bounds.max[2]],
        [bounds.min[0], bounds.max[1], bounds.max[2]],
        [bounds.max[0], bounds.max[1], bounds.max[2]],
    ];
    let index = RayIndex::from_mesh(faces);
    let mut out = Vec::with_capacity(lines.len());
    for (i, l) in lines.iter().enumerate() {
        if !l.project {
            out.push(l.clone());
            continue;
        }
        let mut points = Vec::with_capacity(l.points.len());
        for (k, p) in l.points.iter().enumerate() {
            let (origin, udir) = match l.from {
                KnifeView::Along(d) => {
                    let dl = length(&d);
                    if !(dl > 0.0) || !dl.is_finite() {
                        return Err(SohError::new(format!("{what}: line {i} has an invalid view direction")));
                    }
                    let udir = [d[0] / dl, d[1] / dl, d[2] / dl];
                    let min_t = corners.iter().map(|c| dot(&sub(c, p), &udir)).fold(f64::INFINITY, f64::min);
                    (add_scaled(p, &udir, min_t - 10.0), udir)
                }
                KnifeView::Eye(eye) => {
                    let d = sub(p, &eye);
                    let dl = length(&d);
                    if !(dl > 1e-12) || !dl.is_finite() {
                        return Err(SohError::new(format!("{what}: point {k} of line {i}, at {}, is at the eye and can't be projected", point_text(p))));
                    }
                    (eye, [d[0] / dl, d[1] / dl, d[2] / dl])
                }
            };
            let hit = index
                .cast_ray(origin, udir, f64::INFINITY, true)
                .or_else(|| index.cast_ray(origin, udir, f64::INFINITY, false))
                .ok_or_else(|| SohError::new(format!("{what}: point {k} of line {i}, at {}, misses the part when projected along this view", point_text(p))))?;
            points.push(hit.point);
        }
        out.push(KnifeLine { points, from: l.from, project: false });
    }
    Ok(Cow::Owned(out))
}

/// What a line is walked over and a face is cut by: a flat face, or one triangle of a bent one.
pub(super) struct Unit {
    pub id: u32,
    /// Its face's place in `Faces::all`.
    pub face: u32,
    /// The way it looks, out of the part.
    pub out: Vec3,
    /// Its outline, the outer loop first, then holes and slits, in stored winding.
    pub rings: Vec<Vec<u32>>,
    pub tris: Vec<u32>,
    /// A place on it and two axes in it. In stored winding its outer loop runs counterclockwise in them.
    from: Vec3,
    axes: [Vec3; 2],
}

impl Unit {
    pub fn flat(&self, p: &Vec3) -> Vec2 {
        let d = sub(p, &self.from);
        self.axes.each_ref().map(|e| dot(&d, e))
    }

    fn along(&self, d: &Vec3) -> Vec2 {
        self.axes.each_ref().map(|e| dot(d, e))
    }

    /// Its sides in the loops' direction.
    pub fn sides(&self) -> impl Iterator<Item = [u32; 2]> + '_ {
        self.rings.iter().flat_map(|l| sides_of(l))
    }
}

/// A loop's sides, in its direction.
pub(super) fn sides_of(l: &[u32]) -> impl Iterator<Item = [u32; 2]> + '_ {
    (0..l.len()).map(|k| [l[k], l[(k + 1) % l.len()]])
}

pub(super) fn key([a, b]: [u32; 2]) -> [u32; 2] {
    [a.min(b), a.max(b)]
}

/// A direction as a number that grows counterclockwise from 0 to 4.
pub(super) fn turn(d: &Vec2) -> f64 {
    let c = d[0] / (d[0].abs() + d[1].abs());
    if d[1] >= 0.0 { 1.0 - c } else { 3.0 + c }
}

/// How far clockwise from direction `a` direction `b` is, above 0 and up to 4: the same way is once round.
pub(super) fn clockwise(a: f64, b: f64) -> f64 {
    let d = a - b;
    if d <= 0.0 { d + 4.0 } else { d }
}

/// What a place is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum On {
    Point(u32),
    /// The lower point first.
    Edge([u32; 2]),
    Unit(u32),
}

/// A line as walked: its places, and for each step the unit it goes over, None for one along an edge there is.
#[derive(Clone, Debug, Default)]
pub(super) struct Way {
    pub nodes: Vec<u32>,
    pub over: Vec<Option<u32>>,
}

pub(super) struct Stopped {
    pub line: usize,
    pub after: usize,
    pub at: Vec3,
    pub why: &'static str,
}

/// Where the next step goes, and the unit it is over.
struct Step {
    to: Goal,
    over: Option<Rc<Unit>>,
}

#[derive(Clone, Copy)]
enum Goal {
    Node(u32),
    /// How far along the edge, from its lower point.
    Edge([u32; 2], f64),
}

/// The surface and all places on it: the points of the part by their numbers, then those the lines made.
pub(super) struct Surface<'a> {
    pub v: &'a WeldedView,
    pub faces: &'a Faces,
    pub pos: Vec<Vec3>,
    /// What each place made is on.
    made: Vec<On>,
    /// The places made on each edge, and inside each unit.
    on_edge: HashMap<[u32; 2], Vec<u32>>,
    in_unit: HashMap<u32, Vec<u32>>,
    units: RefCell<HashMap<u32, Option<Rc<Unit>>>>,
    /// The triangles at each point.
    pub at: Vec<Vec<u32>>,
    /// The places of the points given.
    pub clicked: HashSet<u32>,
    /// Flat faces that are taken by their triangles all the same, by their places in `Faces::all`: none for the tool.
    pub apart: HashSet<u32>,
}

impl<'a> Surface<'a> {
    pub fn new(v: &'a WeldedView) -> Surface<'a> {
        let mut at = vec![vec![]; v.m.pos.len()];
        for (i, t) in v.m.tris.iter().enumerate() {
            t.v.iter().for_each(|g| at[*g as usize].push(i as u32));
        }
        Surface { v, faces: faces_of(v), pos: v.m.pos.clone(), made: vec![], on_edge: HashMap::new(), in_unit: HashMap::new(), units: RefCell::default(), at, clicked: HashSet::new(), apart: HashSet::new() }
    }

    pub fn on(&self, node: u32) -> On {
        let given = self.v.m.pos.len();
        if (node as usize) < given { On::Point(node) } else { self.made[node as usize - given] }
    }

    pub fn place(&self, node: u32) -> &Vec3 {
        &self.pos[node as usize]
    }

    /// A flat face goes by its place, the triangles of the others after those. One of more than two triangles is flat here as far as a joined face
    /// may be off its plane (model/faces_kept.rs): a ship scaled up scales that too.
    pub fn unit_of_tri(&self, i: u32) -> u32 {
        let f = self.faces.of_tri[i as usize];
        let whole = self.faces.all.get(f as usize).is_some_and(|x| (x.kind == FaceKind::Flat || (x.tris.len() > 2 && x.plane.off <= SNAP_FT)) && !x.loops.is_empty());
        if whole && !self.apart.contains(&f) { f } else { self.faces.all.len() as u32 + i }
    }

    /// The triangles of a unit, of one with no area too.
    pub fn tris_of(&self, id: u32) -> Vec<u32> {
        self.faces.all.get(id as usize).map_or_else(|| vec![id - self.faces.all.len() as u32], |f| f.tris.clone())
    }

    /// None for a triangle with no area.
    pub fn unit(&self, id: u32) -> Option<Rc<Unit>> {
        self.units.borrow_mut().entry(id).or_insert_with(|| self.new_unit(id).map(Rc::new)).clone()
    }

    fn new_unit(&self, id: u32) -> Option<Unit> {
        let made = |face: u32, out: Vec3, rings: Vec<Vec<u32>>, tris: Vec<u32>| {
            let from = self.v.m.pos[rings[0][0] as usize];
            Unit { id, face, out, rings, tris, from, axes: plane_axes(&scale(&out, -1.0)) }
        };
        if let Some(f) = self.faces.all.get(id as usize) {
            return Some(made(id, scale(&f.plane.n, -1.0), f.loops.clone(), f.tris.clone()));
        }
        let i = id - self.faces.all.len() as u32;
        let v = self.v.m.tris[i as usize].v;
        let t = v.map(|g| self.v.m.pos[g as usize]);
        let n = cross(&sub(&t[2], &t[0]), &sub(&t[1], &t[0]));
        let l = length(&n);
        (l > 0.0 && !tri_collapsed(&t)).then(|| made(self.faces.of_tri[i as usize], scale(&n, 1.0 / l), vec![v.to_vec()], vec![i]))
    }

    /// The triangles at an edge.
    pub fn users(&self, [a, b]: [u32; 2]) -> &[u32] {
        self.v.uses.get(&(a, b)).map_or(&[], |l| l)
    }

    /// The units on both sides of an edge; one inside a flat face gives that face once.
    pub fn units_at_edge(&self, e: [u32; 2]) -> Vec<u32> {
        let mut out: Vec<u32> = self.users(e).iter().map(|i| self.unit_of_tri(*i)).collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Whether two points have an edge between them that is on an outline, not a line of a flat face's own cut.
    fn is_side(&self, e: [u32; 2]) -> bool {
        self.users(e).len() != 2 && !self.users(e).is_empty() || self.units_at_edge(e).len() > 1
    }

    /// The units a place is on.
    fn units_at(&self, node: u32) -> Vec<Rc<Unit>> {
        let ids = match self.on(node) {
            On::Unit(u) => vec![u],
            On::Edge(e) => self.units_at_edge(e),
            On::Point(p) => {
                let mut l: Vec<u32> = self.at[p as usize].iter().map(|i| self.unit_of_tri(*i)).collect();
                l.sort_unstable();
                l.dedup();
                l
            }
        };
        ids.into_iter().filter_map(|u| self.unit(u)).collect()
    }

    /// The stored faces a place is on.
    pub fn stored_at(&self, node: u32) -> Vec<u32> {
        let mut l: Vec<u32> = self.units_at(node).iter().flat_map(|u| u.tris.iter().map(|i| self.v.m.tris[*i as usize].face)).collect();
        l.sort_unstable();
        l.dedup();
        l
    }

    /// The edge both places are on, an edge's ends among its places.
    pub fn shared_edge(&self, a: u32, b: u32) -> Option<[u32; 2]> {
        match (self.on(a), self.on(b)) {
            (On::Edge(e), On::Edge(f)) => (e == f).then_some(e),
            (On::Edge(e), On::Point(p)) | (On::Point(p), On::Edge(e)) => e.contains(&p).then_some(e),
            (On::Point(p), On::Point(q)) => Some(key([p, q])).filter(|e| p != q && self.is_side(*e)),
            _ => None,
        }
    }

    /// The places made on an edge.
    pub fn made_on(&self, e: [u32; 2]) -> &[u32] {
        self.on_edge.get(&e).map_or(&[], |l| l)
    }

    fn make(&mut self, at: Vec3, on: On) -> u32 {
        self.pos.push(at);
        self.made.push(on);
        self.pos.len() as u32 - 1
    }

    /// The place `s` of the way along an edge from its lower point: an end or a place there already within SNAP_FT, else a new one.
    fn node_on(&mut self, e: [u32; 2], s: f64) -> u32 {
        self.node_on_by(e, s, SNAP_FT)
    }

    /// `node_on`, for which only what lies within `by` is there already.
    fn node_on_by(&mut self, e: [u32; 2], s: f64, by: f64) -> u32 {
        let [a, b] = e.map(|g| self.v.m.pos[g as usize]);
        let p = lerp_weighted(&a, &b, s);
        let (da, db) = (distance(&p, &a), distance(&p, &b));
        if da.min(db) < by {
            return if da <= db { e[0] } else { e[1] };
        }
        if let Some(n) = self.nearest_by(self.made_on(e), &p, by) {
            return n;
        }
        let n = self.make(p, On::Edge(e));
        self.on_edge.entry(e).or_default().push(n);
        n
    }

    /// The place inside a unit at `p`: one there already within SNAP_FT, else a new one.
    pub fn node_in(&mut self, unit: u32, p: Vec3) -> u32 {
        self.node_in_by(unit, p, SNAP_FT)
    }

    /// `node_in`, for which only what lies within `by` is there already.
    pub fn node_in_by(&mut self, unit: u32, p: Vec3, by: f64) -> u32 {
        if let Some(n) = self.in_unit.get(&unit).and_then(|l| self.nearest_by(l, &p, by)) {
            return n;
        }
        let n = self.make(p, On::Unit(unit));
        self.in_unit.entry(unit).or_default().push(n);
        n
    }

    /// The nearest of some places to `p` within SNAP_FT of it.
    pub fn nearest(&self, among: &[u32], p: &Vec3) -> Option<u32> {
        self.nearest_by(among, p, SNAP_FT)
    }

    pub fn nearest_by(&self, among: &[u32], p: &Vec3, by: f64) -> Option<u32> {
        let near = among.iter().map(|n| (distance(self.place(*n), p), *n)).filter(|x| x.0 < by);
        near.min_by(|x, y| x.0.total_cmp(&y.0)).map(|x| x.1)
    }

    /// Where a point given is on the part; None where it isn't on it. Of two faces as near, the one seen.
    fn located(&mut self, p: &Vec3, view: &KnifeView) -> Option<u32> {
        let mut best: Option<((bool, f64), u32, Vec3)> = None;
        for (i, t) in self.v.m.tris.iter().enumerate() {
            let t = t.v.map(|g| self.v.m.pos[g as usize]);
            let off = |k: usize| t.iter().all(|q| q[k] > p[k] + SNAP_FT) || t.iter().all(|q| q[k] < p[k] - SNAP_FT);
            if (0..3).any(off) {
                continue;
            }
            let q = closest_on_tri(p, &t);
            let d = distance(&q, p);
            if !(d <= SNAP_FT + FUZZ) {
                continue;
            }
            let Some(u) = self.unit(self.unit_of_tri(i as u32)) else { continue };
            let rank = (!view.sees(&u.out, &q), d);
            if best.is_none_or(|b| rank < b.0) {
                best = Some((rank, u.id, q));
            }
        }
        let (_, unit, q) = best?;
        let u = self.unit(unit)?;
        let corners: Vec<u32> = u.rings.iter().flatten().copied().collect();
        if let Some(c) = self.nearest(&corners, &q) {
            return Some(c);
        }
        let away = |e: &[u32; 2]| distance2_to_segment(&q, self.place(e[0]), self.place(e[1]));
        let side = u.sides().map(|e| (away(&e), key(e))).filter(|x| x.0 < SNAP_FT * SNAP_FT).min_by(|x, y| x.0.total_cmp(&y.0));
        let Some((_, e)) = side else { return Some(self.node_in(unit, q)) };
        let (a, way) = (*self.place(e[0]), sub(self.place(e[1]), self.place(e[0])));
        Some(self.node_on(e, clamp01(dot(&sub(&q, &a), &way) / dot(&way, &way))))
    }

    /// The first thing the line from `cur` to `goal` comes to in a unit seen, or None where it doesn't go into it from `cur`; and how
    /// fast it goes away from the view there, which of two units tells the nearer.
    fn step_over(&self, u: &Rc<Unit>, cur: u32, goal: u32, n: &Vec3, view: &KnifeView, goal_on: bool) -> Option<(Step, f64)> {
        let from = *self.place(cur);
        let ray = view.ray(&from);
        let ahead = cross(n, &ray);
        let line = cross(n, &u.out);
        let sine = length(&line);
        let d = scale(&line, if dot(&line, &ahead) < 0.0 { -1.0 } else { 1.0 } / sine);
        let along = |p: &Vec3| dot(&sub(p, &from), &d);
        let off = |p: &Vec3| dot(n, &sub(p, &from));
        let reach = Some(along(self.place(goal))).filter(|r| goal_on && *r > 0.0).unwrap_or(f64::INFINITY);
        let near = |c: u32| {
            let p = self.place(c);
            Some(along(p)).filter(|x| c != cur && *x > FUZZ && *x < reach && off(p).abs() < SNAP_FT * sine)
        };
        let is_cur = |e: &[u32; 2]| match self.on(cur) {
            On::Point(p) => e.contains(&p),
            On::Edge(x) => key(*e) == x,
            On::Unit(_) => false,
        };
        // Along a side it is on, to that side's end, unless that is seen past the goal.
        let short = |c: &u32| goal_on || dot(&cross(&view.ray(self.place(*c)), &sub(self.place(goal), self.place(*c))), n) > 0.0;
        let end = u.sides().filter(is_cur).flatten().filter(short).filter_map(|c| near(c).map(|x| (x, c))).min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, c)) = end {
            return Some((Step { to: Goal::Node(c), over: None }, f64::NEG_INFINITY));
        }
        if !self.goes_in(u, cur, &u.along(&d)) {
            return None;
        }
        let mut best: Option<(f64, Goal)> = None;
        let mut meets = |x: f64, g: Goal| {
            if best.is_none_or(|b| x < b.0) {
                best = Some((x, g));
            }
        };
        u.rings.iter().flatten().for_each(|c| if let Some(x) = near(*c) { meets(x, Goal::Node(*c)) });
        let at_goal = |e: &[u32; 2]| match self.on(goal) {
            On::Point(p) => e.contains(&p),
            On::Edge(x) => key(*e) == x,
            On::Unit(_) => false,
        };
        for e in u.sides().filter(|e| !is_cur(e) && !(goal_on && at_goal(e))).map(key) {
            let [a, b] = e.map(|g| self.place(g));
            let (da, db) = (off(a), off(b));
            if !(da * db < 0.0) || near(e[0]).is_some() || near(e[1]).is_some() {
                continue;
            }
            // From the lower point, whichever face asks.
            let s = da / (da - db);
            let x = along(&lerp_weighted(a, b, s));
            if x > 0.0 {
                meets(x, Goal::Edge(e, s));
            }
        }
        let to = match best {
            Some((x, g)) if x < reach => g,
            _ if reach < f64::INFINITY => Goal::Node(goal),
            _ => return None,
        };
        let away = dot(&d, &ray) / (dot(&d, &ahead) * length(&ray));
        Some((Step { to, over: Some(u.clone()) }, away))
    }

    /// Whether direction `d` leads from a place on a unit into it.
    fn goes_in(&self, u: &Unit, cur: u32, d: &Vec2) -> bool {
        let flat = |g: u32| u.flat(self.place(g));
        match self.on(cur) {
            On::Unit(_) => true,
            On::Edge(e) => u.sides().filter(|s| key(*s) == e).any(|[a, b]| {
                let (p, q) = (flat(a), flat(b));
                cross2(&[q[0] - p[0], q[1] - p[1]], d) > 0.0
            }),
            On::Point(c) => {
                // The first side clockwise from it: the inside is on the left of a side that leaves the point.
                let (p, way) = (flat(c), turn(d));
                let mut first: Option<(f64, bool)> = None;
                for [a, b] in u.rings.iter().filter(|l| l.len() > 2).flat_map(|l| sides_of(l)).filter(|e| e.contains(&c)) {
                    let q = flat(if a == c { b } else { a });
                    let x = clockwise(way, turn(&[q[0] - p[0], q[1] - p[1]]));
                    if first.is_none_or(|f| x < f.0) {
                        first = Some((x, a == c));
                    }
                }
                first.is_none_or(|f| f.1)
            }
        }
    }

    /// Whether a part's surface ends at a place.
    pub fn at_open_edge(&self, node: u32) -> bool {
        match self.on(node) {
            On::Unit(_) => false,
            On::Edge(e) => self.users(e).len() < 2,
            On::Point(p) => self.at[p as usize].iter().any(|i| sides_of(&self.v.m.tris[*i as usize].v).any(|e| e[0] != e[1] && e.contains(&p) && self.users(key(e)).len() < 2)),
        }
    }

    /// Walks from one place to another, adding to the way. Err: where it can't go on, and why.
    fn leg(&mut self, way: &mut Way, goal: u32, view: &KnifeView) -> Result<(), (Vec3, &'static str)> {
        let start = *way.nodes.last().unwrap_or(&goal);
        let mut cur = start;
        if cur == goal {
            return Ok(());
        }
        let first = view.plane(self.place(cur), self.place(goal));
        let mut hiders: Option<Hiders> = None;
        // Every step goes on toward the goal; the count is for a surface that folds back on itself within SNAP_FT.
        for _ in 0..4 * self.v.m.tris.len() + 64 {
            let at = *self.place(cur);
            let units = self.units_at(cur);
            let seen: Vec<Rc<Unit>> = units.iter().filter(|u| view.sees(&u.out, &at)).cloned().collect();
            if seen.is_empty() {
                return Err((at, HIDDEN));
            }
            let step = if let Some(e) = self.shared_edge(cur, goal) {
                if !self.units_at_edge(e).iter().any(|u| seen.iter().any(|s| s.id == *u)) {
                    return Err((at, HIDDEN));
                }
                Step { to: Goal::Node(goal), over: None }
            } else {
                if let On::Edge(e) = self.on(cur) {
                    if cur != start && self.users(e).len() != 2 {
                        return Err((at, if self.users(e).len() < 2 { OPEN } else { THREE }));
                    }
                }
                let of_goal: Vec<u32> = self.units_at(goal).iter().map(|u| u.id).collect();
                let beside = seen.iter().any(|u| of_goal.contains(&u.id));
                let to_goal = sub(self.place(goal), &at);
                if !beside && first.is_some_and(|n| !(dot(&cross(&view.ray(&at), &to_goal), &n) > 0.0)) {
                    return Err((at, NO_WAY));
                }
                let Some(n) = view.plane(&at, self.place(goal)) else { return Err((at, IN_LINE)) };
                let ways = seen.iter().filter_map(|u| self.step_over(u, cur, goal, &n, view, of_goal.contains(&u.id)));
                let Some((step, _)) = ways.min_by(|a, b| a.1.total_cmp(&b.1)) else {
                    return Err((at, if self.at_open_edge(cur) { OPEN } else { HIDDEN }));
                };
                step
            };
            let to = match step.to {
                Goal::Node(n) => n,
                Goal::Edge(e, s) => self.node_on(e, s),
            };
            if to == cur {
                return Err((at, NO_WAY));
            }
            let end = *self.place(to);
            if !hiders.as_ref().is_some_and(|h| h.good_for(&at, &end)) {
                hiders = view.plane(&at, self.place(goal)).or_else(|| view.plane(&at, &end)).map(|n| Hiders::near(self, view, at, n));
            }
            let own: Vec<u32> = step.over.as_ref().map_or_else(|| units.iter().map(|u| u.id).collect(), |u| vec![u.id]);
            if let Some(p) = hiders.as_ref().and_then(|h| h.hidden(view, &at, &end, &own)) {
                return Err((p, BEHIND));
            }
            way.nodes.push(to);
            way.over.push(step.over.map(|u| u.id));
            if to == goal {
                return Ok(());
            }
            cur = to;
        }
        Err((*self.place(cur), NO_WAY))
    }

    /// All lines, up to the first that can't go on. The points given come first, so a crossing beside one is that point.
    pub fn walk(&mut self, lines: &[KnifeLine], what: &str) -> Result<(Vec<Way>, Option<Stopped>), SohError> {
        let mut given: Vec<Vec<u32>> = Vec::with_capacity(lines.len());
        for (i, l) in lines.iter().enumerate() {
            let mut on = Vec::with_capacity(l.points.len());
            for (k, p) in l.points.iter().enumerate() {
                on.push(self.located(p, &l.from).ok_or_else(|| SohError::new(format!("{what}: point {k} of line {i}, at {}, isn't on the part", point_text(p))))?);
            }
            self.clicked.extend(&on);
            given.push(on);
        }
        let mut ways = vec![];
        for (line, (l, on)) in lines.iter().zip(&given).enumerate() {
            let mut way = Way { nodes: on[..1].to_vec(), over: vec![] };
            for (after, goal) in on[1..].iter().enumerate() {
                if let Err((at, why)) = self.leg(&mut way, *goal, &l.from) {
                    ways.push(way);
                    return Ok((ways, Some(Stopped { line, after, at, why })));
                }
            }
            ways.push(way);
        }
        Ok((ways, None))
    }

    /// The node of a place given ready; None for a crossing without a name that lies inside a flat face, whose own cut is no edge.
    fn ready_node(&mut self, r: &Ready) -> Result<Option<u32>, Halt> {
        let unit = match r.on {
            ReadyOn::Point(p) => return Ok(Some(p)),
            ReadyOn::Edge([a, b], s) => {
                let (e, s) = if a < b { ([a, b], s) } else { ([b, a], 1.0 - s) };
                if self.is_side(e) {
                    return Ok(Some(self.node_on_by(e, s, r.pull)));
                }
                if !r.named {
                    return Ok(None);
                }
                self.units_at_edge(e).first().copied()
            }
            ReadyOn::Tri(t) => Some(self.unit_of_tri(t)),
        };
        let Some(u) = unit.and_then(|u| self.unit(u)) else { return Err(Halt::new(r.at, "a line comes to a triangle with no area")) };
        let corners: Vec<u32> = u.rings.iter().flatten().copied().collect();
        if let Some(c) = self.nearest_by(&corners, &r.at, r.pull) {
            return Ok(Some(c));
        }
        let away = |e: &[u32; 2]| distance2_to_segment(&r.at, self.place(e[0]), self.place(e[1]));
        let side = u.sides().map(|e| (away(&e), key(e))).filter(|x| x.0 < r.pull * r.pull).min_by(|x, y| x.0.total_cmp(&y.0));
        let Some((_, e)) = side else { return Ok(Some(self.node_in_by(u.id, r.at, r.pull))) };
        let (a, way) = (*self.place(e[0]), sub(self.place(e[1]), self.place(e[0])));
        Ok(Some(self.node_on_by(e, clamp01(dot(&sub(&r.at, &a), &way) / dot(&way, &way)), r.pull)))
    }

    /// The places of a line given ready, as they are to be laid. A line that passes a corner as near as it may be pulled goes through that
    /// corner (`lay`). If it kept its places on the edges that end there, just before the corner and after it, the three would lie all but in
    /// a row, and needles would hang on them. So the corner stands for these too; for a named one, whose section would lean by it, only from
    /// near by.
    fn past_corners(&self, l: &ReadyLine, held: &HashSet<u32>) -> Vec<Ready> {
        let mut out = l.places.clone();
        let ends_at = |r: &Ready, c: u32| match r.on {
            ReadyOn::Edge(e, _) => e.contains(&c) && self.is_side(key(e)) && (!r.named || distance2_to_segment(self.place(c), &r.at, &r.at) <= (NAMED_BY * r.pull).powi(2)),
            _ => false,
        };
        let mut k = 1;
        while k + 1 < out.len() {
            let ReadyOn::Edge(e, _) = out[k].on else {
                k += 1;
                continue;
            };
            // The corner nearest to the line, with the last place on an edge of it.
            let by = |c: u32| {
                let last = (k..out.len() - 1).take_while(|j| ends_at(&out[*j], c)).last()?;
                let off = (k - 1..=last).map(|j| distance2_to_segment(self.place(c), &out[j].at, &out[j + 1].at)).fold(f64::INFINITY, f64::min);
                (off < out[k].pull * out[k].pull).then_some((off, c, last))
            };
            let Some((_, c, last)) = e.into_iter().filter(|c| !held.contains(c)).filter_map(by).min_by(|x, y| x.0.total_cmp(&y.0)) else {
                k += 1;
                continue;
            };
            for r in &mut out[k..=last] {
                (r.at, r.on) = (*self.place(c), ReadyOn::Point(c));
            }
            k = last + 1;
        }
        out
    }

    /// Puts a line given ready on the surface, and gives the nodes of its named places with it. A step takes in the corners of its face
    /// that it passes as near as its ends may be pulled, but for those `held`, which are taken out anyway.
    pub fn lay(&mut self, l: &ReadyLine, held: &HashSet<u32>) -> Result<(Way, Vec<u32>), Halt> {
        let (mut way, mut named) = (Way::default(), vec![]);
        let mut before = 0.0;
        for (k, r) in self.past_corners(l, held).iter().enumerate() {
            let Some(node) = self.ready_node(r)? else { continue };
            if r.named {
                named.push(node);
            }
            let by = r.pull.min(std::mem::replace(&mut before, r.pull));
            let Some(&last) = way.nodes.last() else {
                way.nodes.push(node);
                continue;
            };
            if last == node {
                continue;
            }
            if self.shared_edge(last, node).is_some() {
                way.nodes.push(node);
                way.over.push(None);
                continue;
            }
            let Some(u) = self.unit(self.unit_of_tri(l.over[k - 1])) else { return Err(Halt::new(r.at, "a line goes over a triangle with no area")) };
            let (a, b) = (*self.place(last), *self.place(node));
            let passed = u.rings.iter().flatten().filter(|c| **c != last && **c != node && !held.contains(c));
            let mut passed: Vec<(f64, u32)> = passed.filter_map(|c| Some((beside_by(self.place(*c), &a, &b, by)?, *c))).collect();
            passed.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
            passed.dedup_by_key(|x| x.1);
            for n in passed.into_iter().map(|x| x.1).chain([node]) {
                way.nodes.push(n);
                way.over.push(Some(u.id));
            }
        }
        Ok((way, named))
    }
}

// ------------------------------------------------------------------ what hides a line

/// The triangles seen from their front that a leg's plane goes through or close by. One seen from behind hides nothing: the view
/// doesn't draw it.
struct Hiders {
    from: Vec3,
    n: Vec3,
    tris: Vec<([Vec3; 3], u32)>,
}

impl Hiders {
    fn near(s: &Surface<'_>, view: &KnifeView, from: Vec3, n: Vec3) -> Hiders {
        let mut tris = vec![];
        for (i, t) in s.v.m.tris.iter().enumerate() {
            let t = t.v.map(|g| s.v.m.pos[g as usize]);
            let d = t.map(|p| dot(&n, &sub(&p, &from)));
            if d.iter().all(|x| *x > BAND_FT) || d.iter().all(|x| *x < -BAND_FT) {
                continue;
            }
            // Which side the view is on is the same all over a triangle.
            let out = cross(&sub(&t[2], &t[0]), &sub(&t[1], &t[0]));
            if dot(&out, &view.ray(&t[0])) < 0.0 {
                tris.push((t, s.unit_of_tri(i as u32)));
            }
        }
        Hiders { from, n, tris }
    }

    /// Whether a step lies in the band the triangles were gathered for.
    fn good_for(&self, a: &Vec3, b: &Vec3) -> bool {
        [a, b].iter().all(|p| dot(&self.n, &sub(p, &self.from)).abs() < BAND_FT / 2.0)
    }

    /// The first place of the step from `a` to `b` that a face stands before by more than SNAP_FT, over more than SNAP_FT of it.
    /// `own`: units the step is on.
    ///
    /// In the plane of the step a place is told by how far to the side it is seen and how near it is; for an eye both over its
    /// depth, in which straight lines stay straight.
    fn hidden(&self, view: &KnifeView, a: &Vec3, b: &Vec3, own: &[u32]) -> Option<Vec3> {
        let n = view.plane(a, b)?;
        let unit = |v: Vec3| scale(&v, 1.0 / length(&v));
        let (from, deep) = match view {
            KnifeView::Eye(e) => (*e, unit(add(&unit(view.ray(a)), &unit(view.ray(b))))),
            KnifeView::Along(d) => (*a, unit(*d)),
        };
        let eye = matches!(view, KnifeView::Eye(_));
        let across = cross(&n, &deep);
        let flat = |p: &Vec3| -> Vec2 { let q = sub(p, &from); [dot(&q, &across), dot(&q, &deep)] };
        let seen = |[x, y]: Vec2| -> Vec2 { if eye { [x / y, 1.0 / y] } else { [x, -y] } };
        let depth = |near: f64| if eye { 1.0 / near } else { -near };
        let at = |[p, q]: &[Vec2; 2], t: f64| p[1] + (t - p[0]) / (q[0] - p[0]) * (q[1] - p[1]);
        let (fa, fb) = (flat(a), flat(b));
        let step = [seen(fa), seen(fb)];
        let mut first: Option<f64> = None;
        for (t, _) in self.tris.iter().filter(|x| !own.contains(&x.1)) {
            let d = t.map(|p| dot(&n, &sub(&p, a)));
            let mut cut: Vec<Vec2> = (0..3).filter(|k| d[*k] == 0.0).map(|k| flat(&t[k])).collect();
            for k in 0..3 {
                let l = (k + 1) % 3;
                if d[k] * d[l] < 0.0 {
                    cut.push(flat(&lerp_weighted(&t[k], &t[l], d[k] / (d[k] - d[l]))));
                }
            }
            let &[mut p, mut q] = &cut[..] else { continue };
            if eye {
                // What is behind the eye, or at it, hides nothing.
                let least = MIN_EDGE_FT;
                if p[1] < q[1] {
                    (p, q) = (q, p);
                }
                if p[1] <= least {
                    continue;
                }
                if q[1] < least {
                    let s = (p[1] - least) / (p[1] - q[1]);
                    q = [p[0] + s * (q[0] - p[0]), least];
                }
            }
            let mut face = [seen(p), seen(q)];
            if face[0][0] > face[1][0] {
                face.swap(0, 1);
            }
            let (lo, hi) = (step[0][0].max(face[0][0]), step[1][0].min(face[1][0]));
            if !(hi > lo) {
                continue;
            }
            let wide = (hi - lo) * if eye { fa[1].min(fb[1]) } else { 1.0 };
            let before = |t: f64| depth(at(&step, t)) - depth(at(&face, t));
            let (x, y) = (before(lo), before(hi));
            if wide <= SNAP_FT || !(x > SNAP_FT || y > SNAP_FT) {
                continue;
            }
            // Where they pass through each other it is hidden from there on.
            let t = if x >= 0.0 {
                lo
            } else {
                let [g, h] = [lo, hi].map(|t| at(&face, t) - at(&step, t));
                lo + (hi - lo) * g / (g - h)
            };
            first = Some(first.map_or(t, |f| f.min(t)));
        }
        let t = first?;
        // The place of the step seen `t` to the side.
        let s = if eye { (t * fa[1] - fa[0]) / ((fb[0] - fa[0]) - t * (fb[1] - fa[1])) } else { (t - fa[0]) / (fb[0] - fa[0]) };
        Some(lerp_weighted(a, b, clamp01(s)))
    }
}
