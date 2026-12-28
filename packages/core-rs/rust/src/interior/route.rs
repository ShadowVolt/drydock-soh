// SPDX-License-Identifier: MIT
//! A way for a corridor round what is in the way, seen from above: from one door to another, square to both.
//!
//! Prior art: orthogonal connector routing in diagram editors (Wybrow, Marriott and Stuckey, "Orthogonal Connector Routing", 2009). Lines
//! are laid through the doors and past every room, half the corridor's width off it; where they cross are the places it may bend. From
//! a place it goes on to any other it can reach straight along a line, so a step is a whole leg and its least length is known; A* finds
//! the cheapest, a foot of length costing one and a bend one corridor's width. Pitfall: a search from crossing to crossing can't tell
//! two bends too near each other.
//!
//! Everything here is in the plan of one frame, the corridor's: what stands in its height, and the hull cut at its middle.

use super::contents::own_parts;
use super::extent::{part_bounds, piece_corners, rough_outline, space_corners};
use super::runs::{run_length, run_place, run_stations, LEAST_LEG_FT};
use super::shape::pieces_of;
use super::slabs::found_voids;
use super::solids::hull_2d;
use crate::build::path_frames::col;
use crate::build::rooms::list_mesh;
use crate::companion::{Companion, Leg, Run, Space, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{BARRIER, HULL};
use crate::geometry::rasterise::mesh_tris;
use crate::js::jsmath::{atan2, hypot2, tan};
use crate::model::body_common::describe_part;
use crate::model::mat4::{apply_point, invert_affine, multiply, Mat4};
use crate::vec3::{add_scaled, cross2, Vec2, Vec3};
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};
use std::sync::Arc;

/// How near a door nothing is in the way: a wall of the room it leads to, and a hull it goes through.
const ROOM_AT_DOOR_FT: f64 = 0.5;
const HULL_AT_DOOR_FT: f64 = 1.5;
/// What may overlap: walls that touch are not in the way.
const TOUCH_FT: f64 = 0.02;
/// How far past a room the way is laid where there is room for it, and where there isn't.
const PAST_FT: [f64; 2] = [1.0, 0.0];

/// A door as the way meets it: the middle of the floor there, and the way out of it, level.
#[derive(Clone, Copy, Debug)]
pub(super) struct Door {
    pub at: Vec3,
    pub out: Vec3,
}

/// A thing in the way, as outlines in plan.
struct Thing {
    /// None: the hull.
    name: Option<String>,
    shapes: Vec<Vec<Vec2>>,
}

/// What stands in a corridor's height.
pub(super) struct Field {
    things: Vec<Thing>,
}

/// A straight stretch of corridor in plan.
struct Strip {
    from: Vec2,
    way: Vec2,
    long: f64,
    half: f64,
}

impl Strip {
    fn between(a: &Vec2, b: &Vec2, half: f64) -> Option<Strip> {
        let way = super::plan::way(a, b)?;
        Some(Strip { from: *a, way, long: hypot2(b[0] - a[0], b[1] - a[1]), half })
    }

    /// Whether an outline, or a line of two points, has some of itself in the strip.
    fn meets(&self, l: &[Vec2]) -> bool {
        let own = |p: &Vec2| {
            let d = [p[0] - self.from[0], p[1] - self.from[1]];
            [d[0] * self.way[0] + d[1] * self.way[1], cross2(&self.way, &d)]
        };
        let (lo, hi) = ([TOUCH_FT, TOUCH_FT - self.half], [self.long - TOUCH_FT, self.half - TOUCH_FT]);
        if lo[0] >= hi[0] || lo[1] >= hi[1] {
            return false;
        }
        let q: Vec<Vec2> = l.iter().map(own).collect();
        if (0..2).any(|k| q.iter().all(|p| p[k] <= lo[k]) || q.iter().all(|p| p[k] >= hi[k])) {
            return false;
        }
        let sides = if q.len() == 2 { 1 } else { q.len() };
        let crosses = |a: &Vec2, b: &Vec2| {
            let (mut s, mut t) = (0.0_f64, 1.0_f64);
            for k in 0..2 {
                let d = b[k] - a[k];
                if d == 0.0 {
                    if a[k] <= lo[k] || a[k] >= hi[k] {
                        return false;
                    }
                    continue;
                }
                let (x, y) = ((lo[k] - a[k]) / d, (hi[k] - a[k]) / d);
                (s, t) = (s.max(x.min(y)), t.min(x.max(y)));
            }
            s < t
        };
        (0..sides).any(|i| crosses(&q[i], &q[(i + 1) % q.len()])) || q.len() > 2 && holds(&q, &[(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0])
    }
}

fn holds(l: &[Vec2], p: &Vec2) -> bool {
    (0..l.len()).fold(false, |odd, i| {
        let (a, b) = (l[i], l[(i + 1) % l.len()]);
        odd != ((a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0])
    })
}

fn flat(p: &Vec3) -> Vec2 {
    [p[0], p[1]]
}

impl Field {
    /// What stands between two heights of a frame, but for one room.
    pub fn of(d: &Arc<Design>, c: &Companion, but: Option<&Text>, frame: &Mat4, low: f64, high: f64) -> Result<Field, SohError> {
        let to = invert_affine(frame)?;
        let mut things = vec![];
        let in_height = |l: &[Vec3]| l.iter().any(|p| p[2] > low + 0.05) && l.iter().any(|p| p[2] < high - 0.05);
        // A shape by its corners: the outline round them.
        let round = |l: &[Vec3]| (in_height(l)).then(|| hull_2d(l.iter().map(flat).collect())).filter(|h| h.len() > 2);
        for (_, r) in c.rooms.iter().flat_map(|e| e.rooms.iter()).filter(|(k, _)| Some(*k) != but) {
            let here = multiply(&to, &r.frame);
            let mut shapes: Vec<Vec<Vec2>> = vec![];
            for p in pieces_of(&r.seen) {
                let l: Vec<Vec3> = piece_corners(p).iter().map(|q| apply_point(&here, q)).collect();
                if here[10] > 1.0 - 1e-9 {
                    if in_height(&l) {
                        shapes.push(rough_outline(&p.outline).iter().map(|q| flat(&apply_point(&here, &[q[0], q[1], 0.0]))).collect());
                    }
                } else {
                    shapes.extend(round(&l));
                }
            }
            match &r.seen {
                Space::Run(run) => {
                    let mut cuts: Vec<Mat4> = run_stations(run)?.into_iter().map(|p| p.frame).collect();
                    cuts.push(if run.closed { cuts[0] } else { run_place(run, run_length(run))?.frame });
                    let corners = |m: &Mat4| [[-0.5, 0.0], [0.5, 0.0], [0.5, 1.0], [-0.5, 1.0]].map(|[y, z]| apply_point(&here, &apply_point(m, &[0.0, y * run.width, z * run.height])));
                    shapes.extend(cuts.windows(2).filter_map(|w| round(&[corners(&w[0]), corners(&w[1])].concat())));
                }
                Space::Parts(_) => {
                    // A barrier reaches past the room it holds people in.
                    for b in own_parts(r).iter().filter_map(|id| d.parts.held(*id)).filter(|p| p.ty != BARRIER).filter_map(|p| part_bounds(p)) {
                        let l: Vec<Vec3> = (0..8).map(|i| std::array::from_fn(|k| if i >> k & 1 == 0 { b.min[k] } else { b.max[k] })).map(|p| apply_point(&to, &p)).collect();
                        shapes.extend(round(&l));
                    }
                }
                _ if super::extent::is_filled(r) => {
                    shapes.extend(super::extent::walked_space(r).and_then(|s| round(&space_corners(Some(d), &r.frame, s).iter().map(|p| apply_point(&to, p)).collect::<Vec<_>>())));
                }
                s @ (Space::Body(_) | Space::Fit { .. }) if super::shape::pieces_of(s).is_empty() => {
                    shapes.extend(round(&space_corners(Some(d), &r.frame, s).iter().map(|p| apply_point(&to, p)).collect::<Vec<_>>()));
                }
                _ => {}
            }
            things.push(Thing { name: Some(r.name.to_string()), shapes });
        }
        // Walked spaces of a ship made elsewhere, which no room of the record has.
        for p in found_voids(d, c).into_iter().filter_map(|id| d.parts.held(id)) {
            let l: Vec<Vec3> = p.meshes().flat_map(|m| m.shape.pos.view().iter().map(|q| apply_point(&to, q)).collect::<Vec<_>>()).collect();
            things.push(Thing { name: Some(describe_part(p)), shapes: round(&l).into_iter().collect() });
        }
        // The hull where a level plane at the corridor's middle cuts it.
        let z = (low + high) / 2.0 + 0.0007;
        let mut lines = vec![];
        for m in d.parts.index().of_type(HULL).iter().filter_map(|i| list_mesh(d.parts.get(*i as usize)?)) {
            for t in mesh_tris(m) {
                let t = t.map(|p| apply_point(&to, &p));
                let on: Vec<Vec2> = (0..3).filter_map(|k| {
                    let (a, b) = (&t[k], &t[(k + 1) % 3]);
                    ((a[2] > z) != (b[2] > z)).then(|| {
                        let s = (z - a[2]) / (b[2] - a[2]);
                        [a[0] + (b[0] - a[0]) * s, a[1] + (b[1] - a[1]) * s]
                    })
                }).collect();
                if on.len() == 2 {
                    lines.push(on);
                }
            }
        }
        things.push(Thing { name: None, shapes: lines });
        things.retain(|t| !t.shapes.is_empty());
        Ok(Field { things })
    }

    /// Without the rooms a place just out of a door is in: a corridor from a booth is in the hall round it from the start.
    fn round_doors(&mut self, doors: &[Door]) {
        let out: Vec<Vec2> = doors.iter().map(|d| flat(&add_scaled(&d.at, &d.out, 0.75))).collect();
        self.things.retain(|t| t.name.is_none() || !t.shapes.iter().any(|l| out.iter().any(|p| holds(l, p))));
    }

    /// What a stretch from `a` to `b` runs into, but for what is right at a door on its line.
    fn hit(&self, a: &Vec2, b: &Vec2, half: f64, doors: &[Door]) -> Option<&Thing> {
        let whole = Strip::between(a, b, half)?;
        let less = |ft: f64| -> Option<Strip> {
            let (mut from, mut to) = (0.0_f64, whole.long);
            for d in doors {
                let (o, w) = (flat(&d.at), flat(&d.out));
                let rel = [o[0] - a[0], o[1] - a[1]];
                if cross2(&whole.way, &rel).abs() > 1e-6 || cross2(&whole.way, &w).abs() > 1e-6 {
                    continue;
                }
                let s = rel[0] * whole.way[0] + rel[1] * whole.way[1];
                if w[0] * whole.way[0] + w[1] * whole.way[1] > 0.0 {
                    if s > -ft && from >= s - 1e-6 {
                        from = from.max(s + ft);
                    }
                } else if s < whole.long + ft && to <= s + 1e-6 {
                    to = to.min(s - ft);
                }
            }
            (to > from).then(|| Strip { from: [a[0] + whole.way[0] * from, a[1] + whole.way[1] * from], long: to - from, ..whole })
        };
        let (rooms, hull) = (less(ROOM_AT_DOOR_FT), less(HULL_AT_DOOR_FT));
        self.things.iter().find(|t| if t.name.is_some() { &rooms } else { &hull }.as_ref().is_some_and(|s| t.shapes.iter().any(|l| s.meets(l))))
    }

    /// Whether a corridor can bend at a place.
    fn bends_at(&self, p: &Vec2, way: &Vec2, half: f64) -> bool {
        let (a, b) = ([p[0] - way[0] * half, p[1] - way[1] * half], [p[0] + way[0] * half, p[1] + way[1] * half]);
        self.hit(&a, &b, half, &[]).is_none()
    }

    /// The names of the rooms a corridor runs into, and whether it runs into the hull.
    pub fn crossed(&self, run: &Run, doors: &[Door]) -> Result<(Vec<String>, bool), SohError> {
        // The path runs under the middle of the section, which is where a rolled one is in plan too: its floor stands to the side of that.
        let mut at: Vec<Vec2> = run_stations(run)?.iter().map(|p| flat(&add_scaled(&col(&p.frame, 3), &col(&p.frame, 2), run.height / 2.0))).collect();
        at.push(run.legs.last().map_or(flat(&run.start), |l| flat(&l.to)));
        // A leg that leans out of its door is narrower than the run, and its square strip has a corner behind the door's wall: that much of it
        // is left out there.
        let part = |w: &[Vec2], ft: f64| -> Option<(Vec2, Vec2, f64)> {
            let (a, b, way) = (w[0], w[1], super::plan::way(&w[0], &w[1])?);
            let (mut half, mut from, mut to) = (run.width / 2.0, 0.0, hypot2(b[0] - a[0], b[1] - a[1]));
            for d in doors {
                let (o, out) = (flat(&d.at), flat(&d.out));
                let (c, s) = ((way[0] * out[0] + way[1] * out[1]).abs(), cross2(&way, &out).abs());
                let at = |p: &Vec2| hypot2(p[0] - o[0], p[1] - o[1]) < 1e-6;
                if s < 1e-6 || c < 1e-6 || !(at(&a) || at(&b)) {
                    continue;
                }
                half = run.width / 2.0 * c;
                let less = (ft + half * s) / c;
                if at(&a) { from = less } else { to -= less }
            }
            (to > from).then(|| ([a[0] + way[0] * from, a[1] + way[1] * from], [a[0] + way[0] * to, a[1] + way[1] * to], half))
        };
        let (mut names, mut hull) = (vec![], false);
        for t in &self.things {
            let one = Field { things: vec![Thing { name: t.name.clone(), shapes: t.shapes.clone() }] };
            let ft = if t.name.is_some() { ROOM_AT_DOOR_FT } else { HULL_AT_DOOR_FT };
            if at.windows(2).filter_map(|w| part(w, ft)).any(|(a, b, half)| one.hit(&a, &b, half, doors).is_some()) {
                match &t.name {
                    Some(n) if !names.contains(n) => names.push(n.clone()),
                    Some(_) => {}
                    None => hull = true,
                }
            }
        }
        Ok((names, hull))
    }
}

/// What a way is asked for.
pub(super) struct Ask {
    pub from: Door,
    pub to: Door,
    pub width: f64,
    pub height: f64,
    /// How far the section turns in all from the first door to the second.
    pub roll: f64,
    /// The radius its bends are rounded to where there is room; None for square ones.
    pub radius: Option<f64>,
}

/// The way from one door to the other that keeps clear of everything: straight, or with as few bends as its length is worth. None when there
/// is none, and when the longest leg would be steeper than 45 degrees.
pub(super) fn find_route(mut field: Field, ask: &Ask) -> Option<Run> {
    let doors = [ask.from, ask.to];
    field.round_doors(&doors);
    let points = PAST_FT.iter().find_map(|past| Search::new(&field, ask, *past).run())?;
    let size: Vec<f64> = points.windows(2).map(|w| hypot2(w[1][0] - w[0][0], w[1][1] - w[0][1])).collect();
    let long = (1..size.len()).fold(0, |k, i| if size[i] > size[k] { i } else { k });
    let rise = ask.to.at[2] - ask.from.at[2];
    if rise.abs() > size[long] {
        return None;
    }
    let n = points.len() - 1;
    let tall = |i: usize| if i > long { ask.to.at[2] } else { ask.from.at[2] };
    // The legs' ends, each with the bulge of the leg that comes to it.
    let mut out: Vec<(Vec3, Option<f64>, usize)> = vec![];
    for i in 1..n {
        let (a, p, b) = (&points[i - 1], &points[i], &points[i + 1]);
        let z = tall(i);
        match ask.radius.and_then(|r| rounded(&field, ask, [a, p, b], [i == 1, i + 1 == n], r)) {
            Some((s, e, bulge)) => out.extend([([s[0], s[1], z], None, i - 1), ([e[0], e[1], z], Some(bulge), usize::MAX)]),
            None => out.push(([p[0], p[1], z], None, i - 1)),
        }
    }
    out.push((ask.to.at, None, n - 1));
    let legs = out.into_iter().enumerate().map(|(i, (to, bulge, of))| Leg { id: format!("l{}", i + 1).into(), to, bulge, jog: false, facing: None, roll: (of == long && ask.roll.abs() > 1e-6).then_some(ask.roll) }).collect();
    Some(Run { start: ask.from.at, legs, closed: false, width: ask.width, height: ask.height, down: None, shape: None })
}

/// A bend made round: where its arc starts and ends, and its bulge. None where it would run into something, or is too tight for the width.
fn rounded(field: &Field, ask: &Ask, [a, p, b]: [&Vec2; 3], at_door: [bool; 2], radius: f64) -> Option<(Vec2, Vec2, f64)> {
    let (u, v) = (super::plan::way(a, p)?, super::plan::way(p, b)?);
    let turn = atan2(cross2(&u, &v), u[0] * v[0] + u[1] * v[1]);
    let free = |q: &Vec2, door: bool| {
        let l = hypot2(q[0] - p[0], q[1] - p[1]);
        if door { l - LEAST_LEG_FT } else { (l - LEAST_LEG_FT) / 2.0 }
    };
    let room = free(a, at_door[0]).min(free(b, at_door[1])) / tan(turn.abs() / 2.0);
    let half = ask.width / 2.0;
    [radius, radius / 2.0].into_iter().map(|r| r.min(room)).filter(|r| *r > half * 1.1).find_map(|r| {
        let t = r * tan(turn.abs() / 2.0);
        let (s, e) = ([p[0] - u[0] * t, p[1] - u[1] * t], [p[0] + v[0] * t, p[1] + v[1] * t]);
        let bulge = tan(turn / 4.0);
        let arc = Run { start: [s[0], s[1], 0.0], legs: vec![Leg { id: "l1".into(), to: [e[0], e[1], 0.0], bulge: Some(bulge), jog: false, facing: None, roll: None }], closed: false, width: ask.width, height: ask.height, down: None, shape: None };
        field.crossed(&arc, &[]).is_ok_and(|(names, hull)| names.is_empty() && !hull).then_some((s, e, bulge))
    })
}

// ------------------------------------------------------------------ the search

type Node = (u32, u32, u8);
/// Where the way ends.
const DONE: Node = (u32::MAX, u32::MAX, 0);

struct Search<'a> {
    field: &'a Field,
    ask: &'a Ask,
    /// Half the width with what is kept free beside it.
    half: f64,
    /// The first door's way out and the way to its left: the axes of the lines.
    axes: [Vec2; 2],
    lines: [Vec<f64>; 2],
    /// The last bend when the second door doesn't face along the lines.
    slant: Option<Vec2>,
    free: HashMap<Node, bool>,
    bends: HashMap<(u32, u32), bool>,
}

struct Open {
    least: f64,
    cost: f64,
    node: Node,
}

impl PartialEq for Open {
    fn eq(&self, o: &Open) -> bool {
        self.cmp(o) == Ordering::Equal
    }
}
impl Eq for Open {}
impl PartialOrd for Open {
    fn partial_cmp(&self, o: &Open) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
/// The heap gives its greatest first: the least cost, and of equals the lower number, so the answer never hangs on the order of a table.
impl Ord for Open {
    fn cmp(&self, o: &Open) -> Ordering {
        o.least.total_cmp(&self.least).then(self.cost.total_cmp(&o.cost)).then(o.node.cmp(&self.node))
    }
}

impl<'a> Search<'a> {
    fn new(field: &'a Field, ask: &'a Ask, past: f64) -> Search<'a> {
        let half = ask.width / 2.0 + past;
        let u = flat(&ask.from.out);
        let axes = [u, [-u[1], u[0]]];
        let o = flat(&ask.from.at);
        let own = |p: &Vec2| axes.map(|x| (p[0] - o[0]) * x[0] + (p[1] - o[1]) * x[1]);
        let (t, w) = (flat(&ask.to.at), flat(&ask.to.out));
        let stub = ask.width / 2.0 + LEAST_LEG_FT;
        let along = axes.iter().any(|x| cross2(x, &w).abs() < 1e-6);
        let slant = (!along).then(|| [t[0] + w[0] * (stub + ask.width / 2.0), t[1] + w[1] * (stub + ask.width / 2.0)]);
        let goal = own(&slant.unwrap_or(t));
        let before = own(&[t[0] + w[0] * stub, t[1] + w[1] * stub]);
        let mut lines = [0, 1].map(|k| vec![0.0, goal[k], goal[k] / 2.0, before[k], ask.width, -ask.width, goal[k] + ask.width, goal[k] - ask.width]);
        lines[0].push(stub);
        for l in field.things.iter().filter(|x| x.name.is_some()).flat_map(|x| &x.shapes) {
            let q: Vec<Vec2> = l.iter().map(own).collect();
            for k in 0..2 {
                let ends = q.iter().fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], p| [a.min(p[k]), b.max(p[k])]);
                lines[k].extend([ends[0] - half, ends[1] + half]);
                if q.len() <= 8 {
                    lines[k].extend(q.iter().flat_map(|p| [p[k] - half, p[k] + half]));
                }
            }
        }
        for (k, l) in lines.iter_mut().enumerate() {
            l.sort_by(f64::total_cmp);
            // Lines a hair apart are one; the doors' own stay as they are.
            let kept = |x: f64| x == 0.0 || x == goal[k];
            let mut out: Vec<f64> = vec![];
            for x in l.iter().copied() {
                match out.last_mut() {
                    Some(y) if x - *y < 0.01 && (x == *y || !(kept(x) && kept(*y))) => {
                        if kept(x) {
                            *y = x;
                        }
                    }
                    _ => out.push(x),
                }
            }
            *l = out;
        }
        Search { field, ask, half, axes, lines, slant, free: HashMap::new(), bends: HashMap::new() }
    }

    fn at(&self, i: u32, j: u32) -> Vec2 {
        let (o, [u, v]) = (flat(&self.ask.from.at), self.axes);
        let (a, b) = (self.lines[0][i as usize], self.lines[1][j as usize]);
        [o[0] + u[0] * a + v[0] * b, o[1] + u[1] * a + v[1] * b]
    }

    /// Whether the stretch from a crossing to the next along an axis is free.
    fn is_free(&mut self, i: u32, j: u32, axis: u8) -> bool {
        if let Some(x) = self.free.get(&(i, j, axis)) {
            return *x;
        }
        let (a, b) = (self.at(i, j), if axis == 0 { self.at(i + 1, j) } else { self.at(i, j + 1) });
        let x = self.field.hit(&a, &b, self.half, &[self.ask.from, self.ask.to]).is_none();
        self.free.insert((i, j, axis), x);
        x
    }

    fn can_bend(&mut self, i: u32, j: u32) -> bool {
        if let Some(x) = self.bends.get(&(i, j)) {
            return *x;
        }
        let x = self.field.bends_at(&self.at(i, j), &self.axes[0], self.half);
        self.bends.insert((i, j), x);
        x
    }

    fn run(mut self) -> Option<Vec<Vec2>> {
        let find = |l: &[f64], x: f64| l.iter().position(|y| *y == x).map(|i| i as u32);
        let start = (find(&self.lines[0], 0.0)?, find(&self.lines[1], 0.0)?);
        let (o, t) = (flat(&self.ask.from.at), flat(&self.ask.to.at));
        let aim = self.slant.unwrap_or(t);
        let own = self.axes.map(|x| (aim[0] - o[0]) * x[0] + (aim[1] - o[1]) * x[1]);
        let goal = (find(&self.lines[0], own[0])?, find(&self.lines[1], own[1])?);
        // The way into the second door.
        let into = flat(&self.ask.to.out).map(|x| -x);
        let stub = self.ask.width / 2.0 + LEAST_LEG_FT;
        let doors = [self.ask.from, self.ask.to];
        // Whether the second door can be come to at all is asked first: with something right before it the search would go everywhere for nothing.
        let last = self.slant.unwrap_or([t[0] - into[0] * LEAST_LEG_FT, t[1] - into[1] * LEAST_LEG_FT]);
        let blocked = |from: &Vec2| self.field.hit(from, &t, self.half, &doors).is_some();
        if blocked(&last) || self.slant.is_some_and(|q| !self.field.bends_at(&q, &into, self.half)) {
            return None;
        }
        // After a bend it needs more room; with less only the straight way is left.
        let straight = into[0] * self.axes[0][0] + into[1] * self.axes[0][1] > 1.0 - 1e-6 && own[1].abs() < 1e-6;
        if self.slant.is_none() && !straight && blocked(&[t[0] - into[0] * stub, t[1] - into[1] * stub]) {
            return None;
        }
        let mut best: HashMap<Node, (f64, Node)> = HashMap::new();
        let mut open = BinaryHeap::new();
        // The first door is left along the first axis, so it counts as come to along the second.
        let first: Node = (start.0, start.1, 1);
        best.insert(first, (0.0, first));
        open.push(Open { least: 0.0, cost: 0.0, node: first });
        while let Some(Open { cost, node, .. }) = open.pop() {
            if best.get(&node).is_some_and(|b| b.0 < cost) {
                continue;
            }
            if node == DONE {
                let mut l = vec![t];
                if self.slant.is_some() {
                    l.push(aim);
                }
                let mut at = best[&DONE].1;
                while at != first {
                    l.push(self.at(at.0, at.1));
                    at = best[&at].1;
                }
                l.push(o);
                l.reverse();
                return Some(l);
            }
            let (i, j, came) = node;
            let axis = 1 - came;
            let k = usize::from(axis);
            let is_start = node == first;
            let place = if axis == 0 { i } else { j };
            for up in [true, false] {
                if is_start && !up {
                    continue;
                }
                let mut at = place;
                loop {
                    let next = if up { at + 1 } else if at == 0 { break } else { at - 1 };
                    if next as usize >= self.lines[k].len() {
                        break;
                    }
                    let low = at.min(next);
                    if !(if axis == 0 { self.is_free(low, j, 0) } else { self.is_free(i, low, 1) }) {
                        break;
                    }
                    at = next;
                    let leg = (self.lines[k][at as usize] - self.lines[k][place as usize]).abs();
                    let (ni, nj) = if axis == 0 { (at, j) } else { (i, at) };
                    let way = if up { self.axes[k] } else { self.axes[k].map(|x| -x) };
                    let meets = way[0] * into[0] + way[1] * into[1];
                    let mut step = |to: Node, cost: f64, least: f64| {
                        if best.get(&to).is_none_or(|b| cost < b.0) {
                            best.insert(to, (cost, node));
                            open.push(Open { least, cost, node: to });
                        }
                    };
                    let (from_bend, whole) = (if is_start { stub } else { self.ask.width }, cost + leg);
                    if (ni, nj) == goal {
                        match self.slant {
                            None if meets > 1.0 - 1e-6 && leg >= if is_start { LEAST_LEG_FT } else { stub } - 1e-9 => {
                                step(DONE, whole, whole);
                                continue;
                            }
                            Some(q) if meets > -0.2 && leg >= from_bend - 1e-9 => {
                                let whole = whole + hypot2(t[0] - q[0], t[1] - q[1]) + self.ask.width;
                                // The slanted leg is the way on from here: the node before it is this bend's.
                                step(DONE, whole, whole);
                                continue;
                            }
                            _ => {}
                        }
                    }
                    if leg >= from_bend - 1e-9 && self.can_bend(ni, nj) {
                        let cost = whole + self.ask.width;
                        let left = (self.lines[0][ni as usize] - own[0]).abs() + (self.lines[1][nj as usize] - own[1]).abs();
                        step((ni, nj, axis), cost, cost + left);
                    }
                }
            }
        }
        None
    }
}
