// SPDX-License-Identifier: MIT
//! A corridor's path and the shape along it. Pure geometry of
//! the record, in the corridor's own frame.
//!
//! The path is the middle of the floor's line. A corridor people walk upright in has its section standing upright, so its floor
//! is level across on any slope and bend. One that climbs a wall has no such up: its section is carried along the center line on a
//! frame that doesn't twist by itself (Wang and others, "Computation of Rotation Minimizing Frames", 2008: double reflection).
//! On a closed run such a frame comes back turned; that turn is spread over the run first. Pitfall: a frame taken from the
//! curve's own bend flips where the run straightens. One with a down of its own (a ring whose floor faces the rim) takes its up from
//! that.
//!
//! A leg can lean (`Leg::facing`): it runs straight from door to door while its section stays in the doors' planes, as a sheared box does.
//! So it is flush with a door, or with a leg that goes on the way it faces, with no cut, miter or stub between, and it is narrower across the
//! way people walk: the width times the cosine of the slant. Each leg's roll turns the section on top of these, about its middle, eased along the leg.
//!
//! Two legs join in a miter up to a turn of 95 degrees. A miter's tip lies half the width over the cosine of half the turn from the corner, so
//! without end as the turn nears half a circle. Past that the outer side is cut off square to the bisector (`Blunt`), as the square join of
//! Clipper2 and the clipped miter of the SVG 2 drafts do: one flat wall, one triangle more of floor and of ceiling. It lies half the width over
//! the *sine* of half the turn from the corner: as far as the miter's tip at a square turn, half the width at a full one, so nothing jumps
//! while a corner is dragged, and it is never nearer than a round join's. The inner sides meet as in a miter; where they would do so past
//! the end of a leg, or two legs lie across each other, runs/faults.rs says it.

mod faults;
mod section;

pub use faults::{check_run, run_faults, FaultKind, RunFault};

use self::section::{drawn_in, parted, side_of, Profile, Side};
use super::costs::WALKED_FACES;
use super::gravity::down_at;
use super::shape::{long, Shell, Shells, LEAST_ROUND, LEAST_SET_IN_FT, ROUND_WALL_FT};
use super::solid::{fill, Build, Solid};
use super::surfaces::Surfaces;
use crate::build::clearances::clearances_ft::{DOOR_MIN_WIDTH_FT, VOID_CEILING_INSET_FT};
use crate::build::shapes::{faces_from_polygons, is_good_quad};
use crate::companion::{GapReason, Leg, RoomSurfaces, Run, RunShape, Text};
use crate::format::errors::SohError;
use crate::js::jsmath::{acos, asin, atan, cos, hypot2, sin, tan};
use crate::js::map::JsMap;
use crate::model::mat4::{apply_point, apply_vector, identity, Mat4};
use crate::vec3::{add, add_scaled, angle_about, clamp, clamp01, cross, dot, length, lerp, newell, scale, sub, unit_level, unit_recip_or_zero, unit_square_to, Vec2, Vec3};
use std::f64::consts::PI;

/// The shortest straight leg.
pub const LEAST_LEG_FT: f64 = 1.0;
/// The most the section turns from one cut to the next, so its twisted walls stay near their curve.
const STEP_TURN: f64 = PI / 12.0;
/// The most a roll turns it from one cut to the next: a floor's twisted flats then stay within 5 cm of its curve in a corridor of 2 m.
const STEP_ROLL: f64 = PI / 24.0;
/// A leg steeper than this isn't walked upright.
const STEEP: f64 = 0.87;
const UP: Vec3 = [0.0, 0.0, 1.0];
/// The least clear width of a leg that leans: the narrowest door people were found to walk through well, 38 in (build/clearances.rs,
/// checks/diagnostics_door_motion.rs `door_play_sizes`). The game itself has no such figure: to it a walker is a point.
const LEAST_CLEAR_FT: f64 = DOOR_MIN_WIDTH_FT;
/// A hallway made for smaller players keeps this share of its width.
const LEAST_SHARE: f64 = 0.6;

/// The cosine of the turn past which a corner's outer side is blunt: 95 degrees. A little past a square one, or its cut would be a sliver.
const BLUNT_PAST: f64 = -0.087;

/// A place along a run: `along` feet from its start, on leg `leg` at share `t` of it, its frame there with +x the way on and +z
/// the section's up. The frame stands on the middle of the floor.
#[derive(Clone, Debug)]
pub struct RunPlace {
    pub leg: usize,
    pub t: f64,
    pub along: f64,
    pub frame: Mat4,
    /// How wide it is there, square to the way on: less than the run's width on a leg that leans.
    pub width: f64,
}

// ------------------------------------------------------------------ the center line

/// One leg laid out: a straight one, or an arc in plan with an even slope.
#[derive(Clone, Copy)]
struct Line {
    a: Vec3,
    b: Vec3,
    /// How far it turns in plan, to the left more than 0, and round where.
    bend: f64,
    round: Vec2,
    radius: f64,
    len: f64,
    at: f64,
    roll: f64,
    /// The roll of the legs before it.
    before: f64,
    /// A leg that leans: the way its sections face, level.
    facing: Option<Vec3>,
}

impl Line {
    fn point(&self, t: f64) -> Vec3 {
        if self.bend == 0.0 || t == 0.0 || t == 1.0 {
            return if t == 1.0 { self.b } else { lerp(&self.a, &self.b, t) };
        }
        let (c, s) = (cos(self.bend * t), sin(self.bend * t));
        let d = [self.a[0] - self.round[0], self.a[1] - self.round[1]];
        [self.round[0] + d[0] * c - d[1] * s, self.round[1] + d[0] * s + d[1] * c, self.a[2] + (self.b[2] - self.a[2]) * t]
    }

    fn way(&self, t: f64) -> Vec3 {
        if self.bend == 0.0 {
            return unit_recip_or_zero(&sub(&self.b, &self.a));
        }
        let p = self.point(t);
        let d = [p[0] - self.round[0], p[1] - self.round[1]];
        let s = self.bend.signum();
        let flat = self.radius * self.bend.abs();
        unit_recip_or_zero(&[-d[1] * s * flat / self.radius, d[0] * s * flat / self.radius, self.b[2] - self.a[2]])
    }

    fn roll_at(&self, t: f64) -> f64 {
        self.before + self.roll * t * t * (3.0 - 2.0 * t)
    }
}

/// How the section's up is found.
#[derive(Clone, Copy, PartialEq)]
enum Stand {
    Upright,
    ByDown,
    Free,
}

struct Path<'a> {
    run: &'a Run,
    lines: Vec<Line>,
    stand: Stand,
    /// Free: the up at the start of each leg, square to its way there, and at the run's end; and what a closed run comes back turned by.
    ups: Vec<Vec3>,
    left_over: f64,
    /// How its section is shaped, when it isn't a box.
    profile: Option<Profile>,
}

/// A cut through the run: where, the way in and the way on, the up before the roll, and the roll.
#[derive(Clone, Copy, Debug)]
struct Cut {
    leg: usize,
    t: f64,
    along: f64,
    at: Vec3,
    into: Vec3,
    on: Vec3,
    up: Vec3,
    roll: f64,
    /// On a leg that leans, but at the run's own ends: the way people go there, which isn't the way the cut faces.
    leans: Option<Vec3>,
    /// At a corner too sharp for a miter: which edge of the cut-off corner this is.
    blunt: Option<Blunt>,
}

/// The cuts of a blunt corner. All go through the point where the inner sides meet.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Blunt {
    /// To where the outer side of the leg before ends.
    Before,
    /// To where that of the leg after begins.
    After,
    /// Halfway between the two, and this many feet on along the cut-off side: where one patch of a corridor ends and the next begins.
    Middle(f64),
}

/// Whether a corner between these two ways gets a blunt outer side. One that goes straight back has no sides that meet at all.
fn is_blunt(into: &Vec3, on: &Vec3) -> bool {
    let c = dot(into, on);
    c < BLUNT_PAST && c > -1.0 + 1e-9
}

fn bad(why: &str) -> SohError {
    SohError::new(format!("{why}. Nothing was changed."))
}

/// `v` turned about the unit `axis`.
fn turned(v: &Vec3, axis: &Vec3, by: f64) -> Vec3 {
    if by == 0.0 {
        return *v;
    }
    let (c, s) = (cos(by), sin(by));
    add(&add(&scale(v, c), &scale(&cross(axis, v), s)), &scale(axis, dot(axis, v) * (1.0 - c)))
}

/// An up carried from one place to the next without twisting (double reflection).
fn carried(up: &Vec3, p: &Vec3, t: &Vec3, q: &Vec3, u: &Vec3) -> Vec3 {
    let mirror = |v: &Vec3, w: &Vec3| {
        let l = dot(w, w);
        if l < 1e-24 { *v } else { add_scaled(v, w, -2.0 * dot(v, w) / l) }
    };
    let v1 = sub(q, p);
    let (r, t1) = (mirror(up, &v1), mirror(t, &v1));
    unit_square_to(&mirror(&r, &sub(u, &t1)), u)
}

impl<'a> Path<'a> {
    fn new(run: &'a Run) -> Result<Path<'a>, SohError> {
        let (mut a, mut at, mut before) = (run.start, 0.0, 0.0);
        let mut lines: Vec<Line> = vec![];
        for (i, l) in run.legs.iter().enumerate() {
            let b = l.to;
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let chord = hypot2(dx, dy);
            let bend = if chord > 1e-9 { 4.0 * atan(l.bulge.unwrap_or(0.0)) } else { 0.0 };
            let roll = l.roll.unwrap_or(0.0);
            let mut line = Line { a, b, bend: 0.0, round: [0.0; 2], radius: 0.0, len: length(&sub(&b, &a)), at, roll, before, facing: None };
            if bend.abs() > 1e-9 {
                let r = chord / (2.0 * sin(bend.abs() / 2.0));
                // The middle lies on the left of the chord for a bend to the left under half a turn.
                let h = r * cos(bend.abs() / 2.0) * bend.signum();
                let round = [(a[0] + b[0]) / 2.0 - dy / chord * h, (a[1] + b[1]) / 2.0 + dx / chord * h];
                line = Line { bend, round, radius: r, len: hypot2(r * bend.abs(), b[2] - a[2]), ..line };
            } else if roll == 0.0 {
                // Facing across its way or back along it is no way to lean.
                line.facing = l.facing.map(|d| [d[0], d[1], 0.0]).filter(|d| d[0] * dx + d[1] * dy > 1e-6 * chord);
            }
            if line.len < 1e-6 {
                return Err(bad(&format!("leg {} of the hallway has no length", i + 1)));
            }
            (a, at, before) = (b, at + line.len, before + roll);
            lines.push(line);
        }
        if lines.is_empty() {
            return Err(bad("a hallway needs a leg"));
        }
        if run.closed && length(&sub(&a, &run.start)) > 1e-3 {
            return Err(bad("the last leg of a closed hallway has to end where the first starts"));
        }
        let steep = lines.iter().any(|l| (l.b[2] - l.a[2]).abs() > STEEP * l.len);
        let stand = if run.down.is_some() { Stand::ByDown } else if steep { Stand::Free } else { Stand::Upright };
        if stand != Stand::Upright {
            // Only a section that stands upright stays level across when it is sheared.
            lines.iter_mut().for_each(|l| l.facing = None);
        }
        let mut p = Path { run, lines, stand, ups: vec![], left_over: 0.0, profile: None };
        p.profile = Profile::of(run, p.len());
        if stand == Stand::Free {
            p.carry_ups();
        }
        Ok(p)
    }

    fn carry_ups(&mut self) {
        let way = self.lines[0].way(0.0);
        let first = unit_square_to(&UP, &way);
        let (mut up, mut at, mut way) = (first, self.lines[0].a, way);
        for l in &self.lines {
            let w = l.way(0.0);
            // Round a corner the up turns with the way.
            up = carried(&up, &at, &way, &at, &w);
            (at, way) = (l.a, w);
            self.ups.push(up);
            let n = (l.bend.abs() / 0.1).ceil().max(1.0);
            for i in 1..=n as usize {
                let t = i as f64 / n;
                let (q, u) = (l.point(t), l.way(t));
                up = carried(&up, &at, &way, &q, &u);
                (at, way) = (q, u);
            }
        }
        self.ups.push(up);
        if self.run.closed {
            let w = self.lines[0].way(0.0);
            let back = carried(&up, &at, &way, &at, &w);
            self.left_over = angle_about(&w, &back, &first);
        }
    }

    fn len(&self) -> f64 {
        self.lines.last().map_or(0.0, |l| l.at + l.len)
    }

    fn rolled(&self) -> f64 {
        self.lines.last().map_or(0.0, |l| l.before + l.roll)
    }

    /// The up before any roll, square to the way.
    fn up_at(&self, leg: usize, t: f64, at: &Vec3, way: &Vec3) -> Vec3 {
        match self.stand {
            Stand::Upright => UP,
            Stand::ByDown => {
                let down = self.run.down.as_ref().and_then(|g| down_at(g, &UP, at));
                unit_square_to(&down.map_or(UP, |d| scale(&d, -1.0)), way)
            }
            Stand::Free => {
                let l = &self.lines[leg];
                let n = (l.bend.abs() * t / 0.1).ceil().max(1.0);
                let (mut up, mut p, mut w) = (self.ups[leg], l.a, l.way(0.0));
                for i in 1..=n as usize {
                    let (q, u) = (l.point(t * i as f64 / n), l.way(t * i as f64 / n));
                    up = carried(&up, &p, &w, &q, &u);
                    (p, w) = (q, u);
                }
                let along = l.at + l.len * t;
                turned(&up, &w, self.left_over * along / self.len())
            }
        }
    }

    /// The way people go at a place, level where the section stands upright.
    fn goes(&self, leg: usize, t: f64) -> Vec3 {
        let w = self.lines[leg].way(t);
        if self.stand == Stand::Upright { unit_level(&w) } else { w }
    }

    /// The way a square cut faces there: the same, but on a leg that leans.
    fn faces(&self, leg: usize, t: f64) -> Vec3 {
        self.lines[leg].facing.unwrap_or_else(|| self.goes(leg, t))
    }

    fn cut(&self, leg: usize, t: f64) -> Cut {
        let l = &self.lines[leg];
        let at = l.point(t);
        let into = self.faces(leg, t);
        // The run's ends are its doors' places, so they face as the doors do. A share worked out from a length may miss 1 by a rounding.
        let at_door = !self.run.closed && (leg == 0 && t < 1e-9 || leg + 1 == self.lines.len() && t > 1.0 - 1e-9);
        let leans = l.facing.filter(|_| !at_door).map(|_| self.goes(leg, t));
        Cut { leg, t, along: l.at + l.len * t, at, into, on: into, up: self.up_at(leg, t, &at, &into), roll: l.roll_at(t), leans, blunt: None }
    }

    /// The cut `along` feet from the start.
    fn cut_at(&self, along: f64) -> Cut {
        let len = self.len();
        let s = if self.run.closed { (along % len + len) % len } else { clamp(along, 0.0, len) };
        let leg = self.lines.partition_point(|l| l.at <= s).max(1) - 1;
        self.cut(leg, clamp01((s - self.lines[leg].at) / self.lines[leg].len))
    }

    /// The corner before leg `i`, round the seam of a closed run: the ways in and on, and how far along both legs the mitered section
    /// reaches there. No square cut can stand nearer to it, or the shape would turn over on the corner's inner side. 0 where the run goes
    /// straight on.
    fn corner(&self, i: usize) -> ([Vec3; 2], f64) {
        let n = self.lines.len();
        let way = |leg: usize, t: f64| self.faces(leg, t);
        let on = way(if i == n { 0 } else { i }, 0.0);
        if (i == 0 || i == n) && !self.run.closed {
            return ([on; 2], 0.0);
        }
        let into = way(if i == 0 { n - 1 } else { i - 1 }, 1.0);
        if same_way(&into, &on) {
            return ([into, on], 0.0);
        }
        let level = self.stand == Stand::Upright && self.lines.iter().all(|l| l.roll == 0.0);
        let half = if level { self.run.width } else { hypot2(self.run.width, self.run.height) } / 2.0;
        let slant = length(&sub(&into, &on)) / length(&add(&into, &on)).max(1e-3);
        let mut reach = half * slant + 0.1;
        // The inner side of an arc that bends the way the corner turns is shorter than the arc, so the miter takes more of it.
        let side = cross(&into, &on)[2];
        for l in [&self.lines[if i == 0 { n - 1 } else { i - 1 }], &self.lines[if i == n { 0 } else { i }]] {
            if l.bend * side > 0.0 && l.radius > half {
                let s = half * slant / (l.radius - half);
                if s < 1.0 {
                    reach = reach.max(l.radius * asin(s) + 0.1);
                }
            }
        }
        ([into, on], reach)
    }

    /// A border between two parts of the run, moved off the reach of the corner it is near: onto the corner itself, or past it.
    fn settled(&self, along: f64) -> f64 {
        for i in 0..=self.lines.len() {
            let at = self.lines.get(i).map_or(self.len(), |l| l.at);
            let (d, reach) = (along - at, self.corner(i).1);
            if d.abs() >= reach {
                continue;
            }
            // Past it only where the leg goes on beyond the reach of its other corner.
            let leg = if d > 0.0 { i.checked_rem(self.lines.len()) } else { i.checked_sub(1) };
            let room = leg.is_some_and(|k| self.lines[k].len > self.corner(k).1 + self.corner(k + 1).1 + 0.1);
            return if d.abs() <= reach / 2.0 || !room { at } else { at + reach * d.signum() };
        }
        along
    }

    /// The cut that ends a part `out` feet past a border: square to the way, or along the miter where the border is a corner.
    fn end_cut(&self, border: f64, out: f64) -> Cut {
        if let Some(i) = self.blunt_at(border) {
            let c = self.cut(if i == 0 { self.lines.len() - 1 } else { i - 1 }, 1.0);
            let roll = if i == 0 { 0.0 } else { c.roll };
            return Cut { on: self.corner(i).0[1], roll, blunt: Some(Blunt::Middle(out)), ..c };
        }
        let mut c = self.cut_at(border + out);
        c.on = c.into;
        for i in 0..=self.lines.len() {
            let ([into, on], reach) = self.corner(i);
            if reach > 0.0 && (border - self.lines.get(i).map_or(self.len(), |l| l.at)).abs() < 1e-9 {
                // It stands on one of the corner's two legs; the other's way makes the miter.
                c.on = if length(&sub(&c.into, &into)) < length(&sub(&c.into, &on)) { on } else { into };
            }
        }
        c
    }

    /// The blunt corner that lies exactly at a border.
    fn blunt_at(&self, border: f64) -> Option<usize> {
        (0..=self.lines.len()).find(|i| {
            let ([into, on], reach) = self.corner(*i);
            reach > 0.0 && is_blunt(&into, &on) && (border - self.lines.get(*i).map_or(self.len(), |l| l.at)).abs() < 1e-9
        })
    }

    /// Every cut the shape needs: corners, steps of bends and of turns. A corner's cut has both ways, and a blunt one has two cuts; a closed run's
    /// last is its first again, rolled.
    fn cuts(&self, within: f64) -> Vec<Cut> {
        let mut out: Vec<Cut> = vec![];
        for (i, l) in self.lines.iter().enumerate() {
            let mut n = (l.roll.abs() * 1.25 / STEP_ROLL - 1e-9).ceil().max(1.0);
            if l.bend != 0.0 {
                let r = l.radius + self.run.width / 2.0;
                let step = (2.0 * acos(clamp(1.0 - within / r, -1.0, 1.0))).min(2.0 * PI / LEAST_ROUND);
                n = n.max((l.bend.abs() / step - 1e-9).ceil());
            }
            if self.stand != Stand::Upright {
                let (a, b) = (self.cut(i, 0.0), self.cut(i, 1.0));
                n = n.max((acos(clamp(dot(&a.up, &b.up), -1.0, 1.0)) / (2.0 * STEP_TURN) - 1e-9).ceil());
            }
            let (lo, hi) = (self.corner(i).1 / l.len, self.corner(i + 1).1 / l.len);
            let mut shares: Vec<f64> = vec![0.0];
            if l.bend != 0.0 {
                shares.extend((1..n as usize).map(|k| k as f64 / n).filter(|t| *t > lo && *t < 1.0 - hi));
            } else if n > 1.0 && lo + hi < 1.0 {
                // By the roll and the way in equal parts: even steps along the leg would leave slivers at its ends, where it hardly rolls yet, so
                // nearly flat that whether two are one flat area is a matter of rounding.
                let part = |t: f64| if l.roll == 0.0 { t } else { (t * t * (3.0 - 2.0 * t) + t) / 2.0 };
                let (from, to) = (part(lo), part(1.0 - hi));
                for k in 0..=n as usize {
                    let want = from + (to - from) * k as f64 / n;
                    let (mut a, mut b) = (lo, 1.0 - hi);
                    for _ in 0..50 {
                        let m = (a + b) / 2.0;
                        if part(m) < want { a = m } else { b = m }
                    }
                    let t = if k == 0 { lo } else if k == n as usize { 1.0 - hi } else { b };
                    if t > 0.0 && t < 1.0 {
                        shares.push(t);
                    }
                }
            }
            if let Some(profile) = &self.profile {
                // A section too near a corner is as the corner has it there.
                let least = 0.05 / l.len;
                let own: Vec<f64> = profile.stops().into_iter().map(|s| (s - l.at) / l.len).filter(|t| *t > lo.max(least) && *t < 1.0 - hi.max(least)).collect();
                shares.retain(|t| *t == 0.0 || own.iter().all(|o| (o - t).abs() > least));
                shares.extend(own);
                shares.sort_by(f64::total_cmp);
                shares.dedup_by(|b, a| *b - *a < 1e-9);
            }
            shares.push(1.0);
            for (k, t) in shares.into_iter().enumerate() {
                let c = self.cut(i, t);
                match out.last_mut() {
                    Some(last) if k == 0 => {
                        (last.on, last.leans) = (c.into, c.leans);
                        if is_blunt(&last.into, &last.on) {
                            last.blunt = Some(Blunt::Before);
                            let after = Cut { leg: i, t: 0.0, blunt: Some(Blunt::After), ..*last };
                            out.push(after);
                        }
                    }
                    _ => out.push(c),
                }
            }
        }
        if self.run.closed {
            let n = out.len() - 1;
            let (first, last) = (out[0], out[n]);
            out[0].into = last.into;
            (out[n].on, out[n].leans) = (first.on, first.leans);
            if is_blunt(&last.into, &first.on) {
                (out[0].blunt, out[n].blunt) = (Some(Blunt::After), Some(Blunt::Before));
                out.push(Cut { blunt: Some(Blunt::After), ..out[n] });
            }
        }
        out
    }

    /// A place of the section at a cut: `a` feet to the left of the middle, `b` up from the floor.
    fn place(&self, c: &Cut, a: f64, b: f64) -> Vec3 {
        let half = self.run.height / 2.0;
        let (cs, s) = (cos(c.roll), sin(c.roll));
        let (y, z) = (a * cs - (b - half) * s, a * s + (b - half) * cs);
        let left = cross(&c.up, &c.into);
        let p = add_scaled(&add_scaled(&c.at, &left, y), &c.up, z + half);
        if same_way(&c.into, &c.on) {
            return p;
        }
        // On a corner's own plane, halfway between the two ways.
        let m = add(&c.into, &c.on);
        let across = dot(&c.into, &m);
        if across.abs() < 1e-6 { p } else { add_scaled(&p, &c.into, -dot(&sub(&p, &c.at), &m) / across) }
    }

    /// The section's corners at a cut, given as `place` takes them.
    fn places(&self, c: &Cut, at: &[Vec2]) -> Vec<Vec3> {
        let Some(blunt) = c.blunt else { return at.iter().map(|[a, b]| self.place(c, *a, *b)).collect() };
        let square = Cut { on: c.into, blunt: None, ..*c };
        let at: Vec<Vec3> = at.iter().map(|[a, b]| self.place(&square, *a, *b)).collect();
        // The way out along the bisector, the way across it, and the way out from the first leg.
        let (out, across) = (unit_recip_or_zero(&sub(&c.into, &c.on)), unit_recip_or_zero(&add(&c.into, &c.on)));
        let (s, co) = (dot(&c.into, &out), dot(&c.into, &across));
        let aside = scale(&add_scaled(&out, &c.into, -s), 1.0 / co);
        let far: Vec<f64> = at.iter().map(|p| dot(&sub(p, &c.at), &aside)).collect();
        let cut_off = far.iter().fold(0.0_f64, |m, q| m.max(*q)) / s;
        let there = |k: usize| {
            // On along the first leg: to the bisector's plane, or to where the corner is cut off if that comes first.
            let on = (far[k] * s / co).min((cut_off - far[k] * co) / s);
            let p = add_scaled(&at[k], &c.into, on);
            let short = dot(&sub(&p, &c.at), &across);
            match blunt {
                Blunt::Before => p,
                // The other half mirrors the first.
                Blunt::After => add_scaled(&p, &across, -2.0 * short),
                Blunt::Middle(by) => add_scaled(&p, &across, by - short),
            }
        };
        (0..at.len()).map(there).collect()
    }

    /// How far in toward the middle of its bend a leg's section reaches from the path: with a smaller radius than that the corridor would run
    /// backward on the bend's inner side, its floor and wall turned over. 0 for a straight leg.
    fn least_radius(&self, leg: usize) -> f64 {
        let l = &self.lines[leg];
        if l.bend == 0.0 {
            return 0.0;
        }
        let half = self.run.width / 2.0;
        let mut most = 0.0_f64;
        // A leg that rolls reaches in by its height too, so all along it.
        for k in 0..=16 {
            let c = self.cut(leg, f64::from(k) / 16.0);
            let c = Cut { on: c.into, ..c };
            let out = [(c.at[0] - l.round[0]) / l.radius, (c.at[1] - l.round[1]) / l.radius];
            for (a, b) in [(-half, 0.0), (half, 0.0), (half, self.run.height), (-half, self.run.height)] {
                let p = self.place(&c, a, b);
                most = most.max((c.at[0] - p[0]) * out[0] + (c.at[1] - p[1]) * out[1]);
            }
        }
        most
    }

    fn frame(&self, c: &Cut) -> Mat4 {
        let x = c.leans.unwrap_or(c.on);
        let z = turned(&c.up, &c.into, c.roll);
        let z = unit_square_to(&z, &x);
        let y = cross(&z, &x);
        let half = self.run.height / 2.0;
        let o = sub(&add_scaled(&c.at, &c.up, half), &scale(&z, half));
        [x[0], y[0], z[0], o[0], x[1], y[1], z[1], o[1], x[2], y[2], z[2], o[2], 0.0, 0.0, 0.0, 1.0]
    }

    fn told(&self, c: &Cut) -> RunPlace {
        let width = c.leans.map_or(self.run.width, |w| self.run.width * dot(&w, &c.into));
        RunPlace { leg: c.leg, t: c.t, along: c.along, frame: self.frame(c), width }
    }

    /// How far along its first or last leg the walked space begins, `set` from the end wall. On a leg that leans the straight way in from the
    /// door soon meets a side, so there it begins early enough that the door's middle leads well into it.
    fn off_end(&self, set: f64, at_end: bool) -> f64 {
        let i = if at_end { self.lines.len() - 1 } else { 0 };
        let end = set.min(self.len() / 4.0);
        let Some(d) = self.lines[i].facing else { return end };
        let aside = length(&cross(&d, &self.goes(i, 0.0)));
        end.min((self.run.width / 2.0 - set) / 2.0 / aside.max(1e-9))
    }
}

fn same_way(a: &Vec3, b: &Vec3) -> bool {
    length(&sub(a, b)) < 1e-9
}

pub fn run_length(run: &Run) -> f64 {
    Path::new(run).map_or(0.0, |p| p.len())
}

/// The place `along` feet from the start, held to the run's ends; a closed run goes round.
pub fn run_place(run: &Run, along: f64) -> Result<RunPlace, SohError> {
    let p = Path::new(run)?;
    Ok(p.told(&p.cut_at(along)))
}

/// The place at share `t` of the leg named, for a side door that keeps its place along its leg.
pub fn leg_place(run: &Run, leg: &Text, t: f64) -> Result<RunPlace, SohError> {
    let i = run.legs.iter().position(|l| l.id == *leg).ok_or_else(|| bad(&format!("the hallway has no leg {leg}")))?;
    let p = Path::new(run)?;
    Ok(p.told(&p.cut(i, clamp01(t))))
}

/// Where the section is cut: every corner, every step of a curve, every turn of a roll. Places on both sides of a seam are one.
pub fn run_stations(run: &Run) -> Result<Vec<RunPlace>, SohError> {
    let p = Path::new(run)?;
    let mut cuts = p.cuts(ROUND_WALL_FT);
    if run.closed {
        cuts.pop();
        if cuts.last().is_some_and(|c| c.blunt.is_some()) {
            cuts.pop();
        }
    }
    // A blunt corner is one place too.
    cuts.retain(|c| c.blunt != Some(Blunt::After) || c.along == 0.0);
    Ok(cuts.iter().map(|c| p.told(c)).collect())
}

// ------------------------------------------------------------------ the shape along it

/// The section at a cut, over the floor to the left, up, back over the ceiling and down: a box's floor right and left, and its ceiling left and right.
struct Ring {
    at: Vec<Vec3>,
    /// The same in the section's own plane.
    flat: Vec<Vec2>,
}

impl Ring {
    fn middle(&self) -> Vec3 {
        match &self.at[..] {
            [a, _, c, _] => lerp(a, c, 0.5),
            all => scale(&all.iter().fold([0.0; 3], |s, p| add(&s, p)), 1.0 / all.len() as f64),
        }
    }

    /// What its side `k` is, going on to side `k + o` of ring `on`.
    fn side(&self, k: usize, on: &Ring, o: usize) -> Side {
        let n = self.flat.len();
        let way = |r: &Ring, k: usize| { let (a, b) = (r.flat[k % n], r.flat[(k + 1) % n]); [b[0] - a[0], b[1] - a[1]] };
        let (a, b) = (way(self, k), way(on, k));
        side_of(&if o == 0 { [a[0] + b[0], a[1] + b[1]] } else { a })
    }
}

/// The corners of a run's section as a box, whatever its shape: how far it goes to the sides and up.
type Corners = [Vec3; 4];

fn corners(p: &Path, c: &Cut) -> Corners {
    let (w, top) = (p.run.width / 2.0, p.run.height);
    let l = p.places(c, &[[-w, 0.0], [w, 0.0], [w, top], [-w, top]]);
    [l[0], l[1], l[2], l[3]]
}

fn ring(p: &Path, c: &Cut, set_in: f64, top: f64) -> Ring {
    let w = p.run.width / 2.0 - set_in;
    let flat = match &p.profile {
        None => vec![[-w, 0.0], [w, 0.0], [w, top], [-w, top]],
        Some(shape) => {
            let along = if p.run.closed { c.along.rem_euclid(p.len()) } else { c.along };
            let mut l = shape.ring(along);
            drawn_in(&mut l, set_in, p.run.height - top, p.run.height);
            l
        }
    };
    Ring { at: p.places(c, &flat), flat }
}

/// The section at an end of a run that isn't a box, as `Path::place` has it.
pub(super) fn end_section(run: &Run, end: RunEnd) -> Result<Option<Vec<Vec2>>, SohError> {
    let p = Path::new(run)?;
    section_at(run, if end == RunEnd::Start { 0.0 } else { p.len() })
}

/// The section some feet along, where it isn't a box, as `Path::place` has it.
pub(super) fn section_at(run: &Run, along: f64) -> Result<Option<Vec<Vec2>>, SohError> {
    let p = Path::new(run)?;
    Ok(p.profile.as_ref().map(|s| parted(&s.ring(along), |a, b| hypot2(b[0] - a[0], b[1] - a[1]))))
}

/// The outermost place to the left, or to the right, that the floor and the ceiling have at a share of a leg: a box's lower and upper corner there.
pub(super) fn wall_ends(run: &Run, leg: &Text, t: f64, left: bool) -> Result<[Vec2; 2], SohError> {
    let p = Path::new(run)?;
    let i = p.run.legs.iter().position(|l| l.id == *leg).ok_or_else(|| bad("the hallway has no such leg any more"))?;
    let (sign, half) = (if left { 1.0 } else { -1.0 }, run.width / 2.0);
    let Some(shape) = &p.profile else { return Ok([[sign * half, 0.0], [sign * half, run.height]]) };
    let l = shape.ring(p.lines[i].at + p.lines[i].len * t);
    let n = l.len();
    let of = |side: Side, other: &dyn Fn(&Vec2, &Vec2) -> bool| {
        let mine = (0..n).filter(|k| side_of(&[l[(k + 1) % n][0] - l[*k][0], l[(k + 1) % n][1] - l[*k][1]]) == side && l[*k] != l[(k + 1) % n]).flat_map(|k| [l[k], l[(k + 1) % n]]);
        let out = |a: Vec2, b: Vec2| if b[0] * sign > a[0] * sign { b } else { a };
        // One that comes to a point has none.
        mine.reduce(out).unwrap_or_else(|| l.iter().copied().reduce(|a, b| if other(&b, &a) { b } else { a }).unwrap_or([0.0; 2]))
    };
    Ok([of(Side::Floor, &|a, b| a[1] < b[1]), of(Side::Ceiling, &|a, b| a[1] > b[1])])
}

/// The shape that legs `from` up to `to` have as a corridor of their own.
pub(super) fn shape_of_legs(run: &Run, from: usize, to: usize) -> Result<Option<std::sync::Arc<RunShape>>, SohError> {
    let Some(shape) = &run.shape else { return Ok(None) };
    let p = Path::new(run)?;
    let at = |i: usize| p.lines.get(i).map_or(1.0, |l| l.at / p.len());
    Ok(Some(std::sync::Arc::new(shape.part(at(from), at(to)))))
}

/// The seen section's corners on the outer sides of a run's corners: how far out it goes there.
pub(super) fn outer_corners(run: &Run) -> Result<Vec<Vec3>, SohError> {
    let p = Path::new(run)?;
    let bent = p.cuts(ROUND_WALL_FT).into_iter().filter(|c| !same_way(&c.into, &c.on));
    Ok(bent.flat_map(|c| corners(&p, &c).into_iter().filter(|q| dot(&sub(q, &c.at), &sub(&c.into, &c.on)) > 0.0).collect::<Vec<_>>()).collect())
}


/// The corner of `b` that each of `a`'s goes on to: the same one, but where a closed run comes back rolled over.
fn goes_to(a: &Ring, b: &Ring) -> usize {
    let n = a.at.len();
    let far = |o: usize| (0..n).map(|k| length(&sub(&a.at[k], &b.at[(k + o) % n]))).sum::<f64>();
    (1..n).fold(0, |x, o| if far(o) < far(x) - 1e-6 { o } else { x })
}

fn swept(rings: &[Ring], closed: bool) -> Result<Solid, SohError> {
    let mut b = Build::default();
    let n = rings.len();
    for i in 0..if closed { n } else { n - 1 } {
        let (r, s) = (&rings[i], &rings[(i + 1) % n]);
        let o = goes_to(r, s);
        let inside = lerp(&r.middle(), &s.middle(), 0.5);
        let m = r.at.len();
        for k in 0..m {
            let q = [r.at[k], r.at[(k + 1) % m], s.at[(k + 1 + o) % m], s.at[(k + o) % m]];
            // A twisted side is two triangles. The floor's meet where the plain floor's do; a wall's and the ceiling's where they stand
            // out, or their fold would come up to a third of a foot into the room.
            let (one, other) = (lerp(&q[0], &q[2], 0.5), lerp(&q[1], &q[3], 0.5));
            let out = sub(&lerp(&one, &other, 0.5), &inside);
            if r.side(k, s, o) != Side::Floor && dot(&sub(&other, &one), &out) > 1e-9 {
                b.add_bent(&[q[1], q[2], q[3], q[0]]);
            } else {
                b.add_bent(&q);
            }
        }
    }
    if !closed {
        let (f, l) = (&rings[0], &rings[n - 1]);
        if f.at.len() == 4 {
            b.add(&[f.at[3], f.at[2], f.at[1], f.at[0]]);
            b.add(&l.at);
        } else {
            for (ring, back) in [(f, true), (l, false)] {
                let mut all = parted(&ring.at, |a, b| length(&sub(a, b)));
                if back {
                    all.reverse();
                }
                b.add_outline(&all)?;
            }
        }
    }
    Ok(b.done())
}

/// How far the walked space is really set in: less in a narrow corridor.
fn set_in_of(run: &Run, want: f64) -> f64 {
    [want, LEAST_SET_IN_FT.min(want), 0.0].into_iter().find(|s| run.width - 2.0 * s >= 1.0).unwrap_or(0.0)
}

fn top_of(run: &Run, set_in: f64) -> f64 {
    // A run that rolls over meets its floor with its ceiling, so neither is drawn in.
    let rolls = run.legs.iter().any(|l| l.roll.is_some_and(|r| r != 0.0));
    if set_in > 0.0 && !rolls { (run.height - VOID_CEILING_INSET_FT).max(run.height * 0.8) } else { run.height }
}

fn rings_between(p: &Path, set_in: f64, within: f64, [from, to]: [f64; 2], [before, past]: [f64; 2]) -> Vec<Ring> {
    let (len, top) = (p.len(), top_of(p.run, set_in));
    let all = p.cuts(within);
    let mut cuts = vec![p.end_cut(from, -before)];
    for lap in if p.run.closed { -1..=1 } else { 0..=0 } {
        let shift = f64::from(lap) * len;
        // A closed run's last cut is its first again.
        let some = if p.run.closed { &all[..all.len() - 1] } else { &all[..] };
        // Where a part ends at a blunt corner, it has the cut on its own side of that and not the other.
        let near = |s: f64, border: f64| (s - border).abs() < 1e-9;
        cuts.extend(some.iter().filter(|c| {
            let s = c.along + shift;
            match c.blunt {
                Some(b) if near(s, from) => b == Blunt::After,
                Some(b) if near(s, to) => b == Blunt::Before,
                _ => s > from - before + 0.01 && s < to + past - 0.01,
            }
        }));
    }
    cuts.push(p.end_cut(to, past));
    cuts.iter().map(|c| ring(p, c, set_in, top)).collect()
}

/// Where borders between parts of a run can stand, near the places asked for: off its corners' reach, each once, in order.
pub(super) fn run_borders(run: &Run, along: &[f64]) -> Result<Vec<f64>, SohError> {
    let p = Path::new(run)?;
    let mut out: Vec<f64> = along.iter().map(|s| p.settled(*s)).collect();
    out.dedup_by(|b, a| *b < *a + 0.02);
    Ok(out)
}

/// The walked space of the stretch of a run between two of its borders, each end `out` feet past its own.
pub(super) fn run_part(run: &Run, set_in_ft: f64, [from, to]: [f64; 2], out: [f64; 2]) -> Result<Solid, SohError> {
    let p = Path::new(run)?;
    let set = set_in_of(run, set_in_ft);
    let (mut a, mut b) = (from, to);
    if !run.closed {
        // The run's own ends are walls.
        (a, b) = (a.max(p.off_end(set, false)), b.min(p.len() - p.off_end(set, true)));
    }
    swept(&rings_between(&p, set, ROUND_WALL_FT, [a, b.max(a + 0.02)], out), false)
}

/// The closed shell of a run's walked space, set in from its walls, mitered at corners, with no step between legs.
pub fn run_shells(run: &Run, set_in_ft: f64) -> Result<Shells, SohError> {
    let p = Path::new(run)?;
    let set = set_in_of(run, set_in_ft);
    let mut notes = vec![];
    if set < set_in_ft - 1e-9 {
        let by = if set > 0.0 { format!("{} from the walls instead of {}", long(set), long(set_in_ft)) } else { "right up to the walls".to_owned() };
        notes.push(format!("The hallway is narrow, so people can walk {by}."));
    }
    let made = |within: f64| -> Result<Solid, SohError> {
        let s = if run.closed {
            let top = top_of(run, set);
            let mut cuts = p.cuts(within);
            cuts.pop();
            swept(&cuts.iter().map(|c| ring(&p, c, set, top)).collect::<Vec<_>>(), true)?
        } else {
            swept(&rings_between(&p, set, within, [p.off_end(set, false), p.len() - p.off_end(set, true)], [0.0; 2]), false)?
        };
        s.tidy()
    };
    // One that rolls is walked in slices, each a part of its own, so the faces of the whole say nothing.
    let whole = run.legs.iter().all(|l| l.roll.is_none_or(|r| r == 0.0));
    let mut within = ROUND_WALL_FT;
    let mut s = made(within)?;
    while whole && s.faces.len() as f64 > WALKED_FACES.note && within < 4.0 * ROUND_WALL_FT && p.lines.iter().any(|l| l.bend != 0.0) {
        within *= 1.5;
        s = made(within)?;
    }
    if within > ROUND_WALL_FT {
        notes.push(format!("The curves of the walkable space are cut coarser, up to {} off, to keep its faces down.", long(within)));
    }
    if whole && s.faces.len() as f64 > WALKED_FACES.quiet {
        notes.push(format!("The walkable space has {} faces. The game tests each of them for everyone in the room; {} or fewer is lighter.", s.faces.len(), WALKED_FACES.quiet));
    }
    let step = seam_step(run)?;
    if step > 0.0 {
        let deg = crate::js::jsnum::js_round(p.rolled() * 180.0 / PI);
        notes.push(format!("The hallway rolls by {deg}° in all, so its floor doesn't line up where it closes: a step of {}. Half a turn or a whole one lines up.", long(step)));
    }
    Ok(Shells { shells: vec![Shell { key: "run".to_owned(), faces: s.mesh("the hallway's walkable space")? }], notes })
}

/// Its plain floor, walls and ceiling, keyed by leg.
pub fn run_surfaces(run: &Run, on: &RoomSurfaces) -> Result<Surfaces, SohError> {
    let p = Path::new(run)?;
    let mut cuts = p.cuts(ROUND_WALL_FT);
    if run.closed {
        cuts.pop();
    }
    let rings: Vec<Ring> = cuts.iter().map(|c| ring(&p, c, 0.0, run.height)).collect();
    let n = rings.len();
    let mut polys: Vec<Vec<Vec3>> = vec![];
    let mut of: JsMap<String, Vec<u32>> = JsMap::new();
    let mut put = |key: String, q: &[Vec3; 4], inside: &Vec3| {
        let mut q = *q;
        let normal = newell(&q);
        let c = lerp(&lerp(&q[0], &q[2], 0.5), &lerp(&q[1], &q[3], 0.5), 0.5);
        if dot(&normal, &sub(inside, &c)) < 0.0 {
            q.reverse();
        }
        let good = is_good_quad(&q, &unit_recip_or_zero(&newell(&q)));
        let all = if good { vec![q.to_vec()] } else { vec![vec![q[0], q[1], q[2]], vec![q[0], q[2], q[3]]] };
        for poly in all {
            // The inner side of a bend as tight as the corridor is wide has no length.
            if (0..poly.len()).all(|i| length(&sub(&poly[i], &poly[(i + 1) % poly.len()])) > 1e-3) {
                of.get_or_set(key.clone(), Vec::new).push(polys.len() as u32);
                polys.push(poly);
            }
        }
    };
    for i in 0..if run.closed { n } else { n - 1 } {
        let (r, s) = (&rings[i], &rings[(i + 1) % n]);
        // The leg this stretch is of: the one the later cut is on. The cut-off side of a blunt corner is the later leg's too, but at a seam.
        let leg = if i + 1 < n { cuts[i + 1].leg } else { run.legs.len() - 1 };
        let id = &run.legs[leg].id;
        let o = goes_to(r, s);
        let inside = lerp(&r.middle(), &s.middle(), 0.5);
        let m = r.at.len();
        for k in 0..m {
            let (name, wanted) = match r.side(k, s, o) {
                Side::Floor => ("floor", on.floor),
                Side::Left => ("left", on.walls),
                Side::Ceiling => ("ceiling", on.ceiling),
                Side::Right => ("right", on.walls),
            };
            if wanted {
                let key = if matches!(name, "floor" | "ceiling") { format!("{name} {id}") } else { format!("wall {id}.{name}") };
                put(key, &[r.at[k], r.at[(k + 1) % m], s.at[(k + 1 + o) % m], s.at[(k + o) % m]], &inside);
            }
        }
    }
    let mut caps: Vec<(String, Vec<Vec3>)> = vec![];
    if !run.closed && on.walls {
        let (first, last) = (&run.legs[0].id, &run.legs[run.legs.len() - 1].id);
        for (key, r, next) in [(format!("wall {first}.start"), &rings[0], &rings[1]), (format!("wall {last}.end"), &rings[n - 1], &rings[n - 2])] {
            if let [a, b, c, d] = r.at[..] {
                put(key, &[a, b, c, d], &next.middle());
                continue;
            }
            let mut all = parted(&r.at, |a, b| length(&sub(a, b)));
            if dot(&newell(&all), &sub(&next.middle(), &r.middle())) < 0.0 {
                all.reverse();
            }
            for f in fill(&all, &[(0..all.len() as u32).collect()], &unit_recip_or_zero(&newell(&all)), 0)? {
                // The game's faces have three corners or four.
                let at: Vec<Vec3> = f.ring.iter().map(|i| all[*i as usize]).collect();
                for k in 1..at.len() - 1 {
                    let t = [at[0], at[k], at[k + 1]];
                    if length(&newell(&t)) > 1e-6 {
                        caps.push((key.clone(), t.to_vec()));
                    }
                }
            }
        }
    }
    for (key, poly) in caps {
        of.get_or_set(key, Vec::new).push(polys.len() as u32);
        polys.push(poly);
    }
    Ok(Surfaces { faces: faces_from_polygons(&polys, Some("the hallway's walls"))?, of })
}

/// How far a run's up has turned in all at a place along it.
pub(super) struct UpAt {
    pub along: f64,
    pub turned: f64,
    pub up: Vec3,
}

/// The up at a place along a run.
pub(super) fn run_up(run: &Run, along: f64) -> Result<Vec3, SohError> {
    let c = Path::new(run)?.cut_at(along);
    Ok(turned(&c.up, &c.into, c.roll))
}

/// The up along a run, every foot or so.
pub(super) fn run_up_turn(run: &Run) -> Result<Vec<UpAt>, SohError> {
    let p = Path::new(run)?;
    let len = p.len();
    let n = clamp(len.ceil(), 16.0, 4000.0);
    let mut out: Vec<UpAt> = vec![];
    for i in 0..=n as usize {
        let along = len * i as f64 / n;
        // The end of a closed run, not its start again.
        let c = if i == n as usize { p.cut(p.lines.len() - 1, 1.0) } else { p.cut_at(along) };
        let up = turned(&c.up, &c.into, c.roll);
        let more = out.last().map_or(0.0, |l| l.turned + acos(clamp(dot(&l.up, &up), -1.0, 1.0)));
        out.push(UpAt { along, turned: if more < 1e-6 { 0.0 } else { more }, up });
    }
    Ok(out)
}

/// How far a closed run's section misses itself at the seam: the step's height in feet, 0 when it lines up (a multiple of half a turn, of a
/// quarter for a square section, within half a degree).
pub fn seam_step(run: &Run) -> Result<f64, SohError> {
    if !run.closed {
        return Ok(0.0);
    }
    let every = if (run.width - run.height).abs() < 1e-6 { PI / 2.0 } else { PI };
    let r = Path::new(run)?.rolled();
    let off = r - (r / every).round() * every;
    Ok(if off.abs() <= PI / 360.0 { 0.0 } else { run.width / 2.0 * sin(off.abs()) })
}

// ------------------------------------------------------------------ stretching

/// Which end of a run moved.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RunEnd {
    Start,
    End,
}

/// A leg while a run is stretched: the way from its first corner to its last, counted toward the end that moves.
#[derive(Clone, Debug)]
struct Span {
    /// The legs of the run it stands for: one, or the three of a jog.
    ids: Vec<Leg>,
    v: Vec3,
    /// What it was, for telling whether it got worse.
    was: Vec3,
    bend: f64,
    /// The way a leg that leaned faced, toward the end that moves.
    facing: Option<Vec2>,
}

impl Span {
    fn straight(&self) -> bool {
        self.bend == 0.0
    }

    /// The way it runs in plan: a jogged one by its first leg, one that leaned by the way it faced.
    fn way(&self, jog: &Vec2) -> Vec2 {
        if let Some(d) = self.facing {
            return d;
        }
        let v = [self.was[0] - jog[0], self.was[1] - jog[1]];
        let l = hypot2(v[0], v[1]);
        if l > 1e-9 { [v[0] / l, v[1] / l] } else { [0.0; 2] }
    }
}

fn across(a: &Vec2, b: &Vec2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

/// A door this little beside its corridor's line is in line: places come from the file and the screen in 32 bits, and a room moved
/// straight along its corridor is off by that much.
const IN_LINE_FT: f64 = 1e-3;

/// The run after one of its ends moved by `by`, from the recorded run and the whole move, never from the last frame of a drag:
/// along a straight leg it grows, across one the leg shifts and its neighbor takes it up, a curve keeps its bulge, a sloping leg
/// takes height, and a single leg moved sideways gains two corners marked `jog`, which go again when they line up. Where those would stand
/// nearer each other than the corridor is wide, the leg leans from end to end instead (`facing`), for as long as that leaves people
/// `LEAST_CLEAR_FT`. Which of the two it is depends on where the ends are now and nothing else. Leg ids and their order stay. Or the
/// first reason, in GapReason's order, that it can't: one of them is that it would fold over at a corner or run through itself, where it
/// didn't before.
pub fn stretch_run(run: &Run, end: RunEnd, by: &Mat4) -> Result<Run, GapReason> {
    let out = stretched(run, end, by).map_err(|w| match w {
        Wont::Why(why) => why,
        Wont::Short(_) => GapReason::TooShort,
    })?;
    match faults::first_new(&out, Some(run)) {
        Ok(None) => Ok(out),
        Ok(Some(f)) if f.kind == FaultKind::Tight => Err(GapReason::TooNarrow),
        Ok(Some(_)) => Err(GapReason::TurnsBack),
        Err(_) => Err(GapReason::TooShort),
    }
}

/// A leg that a stretch would leave too short for the corridor's width and its corners.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ShortLeg {
    /// Its number in the corridor, from 1.
    pub leg: usize,
    pub left_ft: f64,
    pub least_ft: f64,
}

/// Why a run can't stretch.
enum Wont {
    Why(GapReason),
    Short(ShortLeg),
}

impl From<GapReason> for Wont {
    fn from(why: GapReason) -> Wont {
        Wont::Why(why)
    }
}

/// The number people know a leg by; a new one, of a step to the side, goes by the leg it is part of.
fn number_of(run: &Run, id: &Text) -> usize {
    run.legs.iter().position(|l| l.id == *id).map_or(run.legs.len(), |i| i + 1)
}

/// The leg that would be too short, where that is why `stretch_run` refuses.
pub fn short_leg(run: &Run, end: RunEnd, by: &Mat4) -> Option<ShortLeg> {
    match stretched(run, end, by) {
        Err(Wont::Short(s)) => Some(s),
        _ => None,
    }
}

fn stretched(run: &Run, end: RunEnd, by: &Mat4) -> Result<Run, Wont> {
    if (0..16).all(|k| (by[k] - identity()[k]).abs() < 1e-12) {
        return Ok(run.clone());
    }
    if run.closed || run.legs.is_empty() {
        return Err(GapReason::NotACorridor.into());
    }
    let p = Path::new(run).map_err(|_| GapReason::NotACorridor)?;
    let at_end = end == RunEnd::End;
    let cut = if at_end { p.cut(p.lines.len() - 1, 1.0) } else { p.cut(0, 0.0) };
    let half = run.height / 2.0;
    // The section's middle moves with the door. Under it, half the height down the up of an unrolled section, the path ends.
    let (way, up) = (apply_vector(by, &cut.into), apply_vector(by, &turned(&cut.up, &cut.into, cut.roll)));
    let middle = apply_point(by, &add_scaled(&cut.at, &cut.up, half));
    let turns = !same_way(&way, &cut.into) && length(&sub(&way, &cut.into)) > 1e-7;
    if p.stand != Stand::Upright {
        return stretch_free(run, at_end, &sub(&apply_point(by, &cut.at), &cut.at), turns);
    }
    if way[2].abs() > 1e-6 {
        return Err(GapReason::Height.into());
    }
    let to = add_scaled(&middle, &UP, -half);
    // The door may have turned about the corridor's own way: the last leg's roll takes that.
    let roll = angle_about(&way, &UP, &up) - cut.roll;
    let roll = roll - (roll / (2.0 * PI)).round() * 2.0 * PI;
    if !at_end && roll.abs() > 1e-6 {
        return Err(GapReason::Height.into());
    }

    let (mut spans, mut jogs) = (vec![], vec![]);
    let mut i = 0;
    while i < run.legs.len() {
        let n = if i + 2 < run.legs.len() && run.legs[i + 1].jog && run.legs[i + 2].jog { 3 } else { 1 };
        let v = sub(&p.lines[i + n - 1].b, &p.lines[i].a);
        // How far a jog goes sideways: what of the whole isn't along its first leg.
        let facing = p.lines[i].facing.filter(|_| n == 1);
        let d = facing.unwrap_or_else(|| unit_level(&sub(&p.lines[i].b, &p.lines[i].a)));
        let along = v[0] * d[0] + v[1] * d[1];
        jogs.push(if n == 3 || facing.is_some() { [v[0] - d[0] * along, v[1] - d[1] * along] } else { [0.0; 2] });
        spans.push(Span { ids: run.legs[i..i + n].to_vec(), v, was: v, bend: if n == 1 { p.lines[i].bend } else { 0.0 }, facing: facing.map(|d| [d[0], d[1]]) });
        i += n;
    }
    let mut more = sub(&to, &cut.at);
    if !at_end {
        // Seen from the end that stays, every leg runs the other way.
        spans.reverse();
        jogs.reverse();
        for s in &mut spans {
            (s.v, s.was, s.bend) = (scale(&s.v, -1.0), scale(&s.was, -1.0), -s.bend);
            s.facing = s.facing.map(|d| [-d[0], -d[1]]);
        }
        jogs.iter_mut().for_each(|j| *j = [-j[0], -j[1]]);
    }
    let last = spans.len() - 1;

    // Height goes to the legs that slope, in equal parts, so the way back takes as much from each.
    if more[2].abs() > 1e-6 {
        let slopes: Vec<usize> = (0..=last).filter(|i| spans[*i].was[2].abs() > 1e-6).collect();
        if slopes.is_empty() {
            return Err(GapReason::Height.into());
        }
        for i in &slopes {
            spans[*i].v[2] += more[2] / slopes.len() as f64;
        }
    }
    more[2] = 0.0;

    let ways: Vec<Vec2> = spans.iter().zip(&jogs).map(|(s, j)| s.way(j)).collect();
    let straight: Vec<bool> = spans.iter().map(Span::straight).collect();
    let sizes: Vec<f64> = spans.iter().map(|s| hypot2(s.was[0], s.was[1])).collect();
    let mut add_to = |i: usize, v: Vec2| {
        spans[i].v[0] += v[0];
        spans[i].v[1] += v[1];
    };
    let first = (0..=last).rev().find(|i| straight[*i]);
    let mut d1 = first.map_or([0.0; 2], |i| ways[i]);
    if turns {
        // The door turned: so does the last leg, about its end. What that moves its other corner by is taken up too.
        if first != Some(last) || jogs[last] != [0.0; 2] {
            return Err(GapReason::TurnsBack.into());
        }
        let on = unit_level(&if at_end { way } else { scale(&way, -1.0) });
        let was = d1;
        d1 = [on[0], on[1]];
        let v = [(d1[0] - was[0]) * sizes[last], (d1[1] - was[1]) * sizes[last]];
        add_to(last, v);
        more = [more[0] - v[0], more[1] - v[1], 0.0];
    }
    let rest: Vec2 = [more[0], more[1]];
    let other = first.and_then(|f| (0..f).rev().chain(f + 1..=last).find(|i| straight[*i] && across(&ways[*i], &d1).abs() > 1e-3));
    if hypot2(rest[0], rest[1]) > 0.0 {
        match (first, other) {
            (Some(f), Some(k)) => {
                let d2 = ways[k];
                let det = across(&d1, &d2);
                let (a, b) = (across(&rest, &d2) / det, across(&d1, &rest) / det);
                add_to(f, [d1[0] * a, d1[1] * a]);
                add_to(k, [d2[0] * b, d2[1] * b]);
            }
            (Some(f), None) => {
                let a = rest[0] * d1[0] + rest[1] * d1[1];
                add_to(f, [d1[0] * a, d1[1] * a]);
                let side: Vec2 = [rest[0] - d1[0] * a, rest[1] - d1[1] * a];
                let l = hypot2(side[0], side[1]);
                let had = (0..=last).find(|i| jogs[*i] != [0.0; 2]);
                if l <= IN_LINE_FT && had.is_none() {
                    add_to(f, side);
                } else {
                    if turns {
                        return Err(GapReason::TurnsBack.into());
                    }
                    // A bend whose chord runs that way widens; else the longest straight leg gets a jog, or has its own changed.
                    let arc = (0..=last).rev().find(|i| !straight[*i] && across(&ways[*i], &side).abs() < 1e-6 * l);
                    match arc {
                        Some(i) => add_to(i, side),
                        None => {
                            let i = had.or_else(|| (0..=last).filter(|i| straight[*i]).max_by(|a, b| sizes[*a].total_cmp(&sizes[*b]))).ok_or(GapReason::TurnsBack)?;
                            add_to(i, side);
                            let now = [jogs[i][0] + side[0], jogs[i][1] + side[1]];
                            jogs[i] = if hypot2(now[0], now[1]) <= IN_LINE_FT { [0.0; 2] } else { now };
                        }
                    }
                }
            }
            (None, _) => add_to(last, rest),
        }
    }

    // What each leg became, by GapReason's order.
    for s in &spans {
        let flat = hypot2(s.v[0], s.v[1]);
        if s.v[2].abs() > flat.max(1e-9) && s.v[2].abs() > s.was[2].abs() + 1e-9 {
            return Err(GapReason::Height.into());
        }
    }
    let ways_now: Vec<Vec2> = (0..=last).map(|i| if i == last && turns { d1 } else { ways[i] }).collect();
    let mut back = false;
    for i in 0..=last {
        let (s, j, w) = (&spans[i], &jogs[i], &ways_now[i]);
        let (now, was) = ([s.v[0] - j[0], s.v[1] - j[1]], hypot2(s.was[0], s.was[1]));
        let l = now[0] * w[0] + now[1] * w[1];
        if l < -1e-9 {
            back = true;
            continue;
        }
        if !s.straight() {
            continue;
        }
        // Mitered corners take up some of a leg.
        let corner = |k: Option<usize>| -> f64 {
            let Some(o) = k.filter(|k| *k <= last) else { return 0.0 };
            if !spans[o].straight() {
                return 0.0;
            }
            let c = clamp(ways_now[o][0] * w[0] + ways_now[o][1] * w[1], -1.0, 1.0);
            run.width / 2.0 * tan((acos(c) / 2.0).min(1.5))
        };
        let need = LEAST_LEG_FT.max(corner(i.checked_sub(1)) + corner(Some(i + 1)));
        if l < need - 1e-9 && l < was - 1e-9 {
            return Err(Wont::Short(ShortLeg { leg: number_of(run, &s.ids[0].id), left_ft: l, least_ft: need }));
        }
    }
    let sharp = |a: &Vec2, b: &Vec2| a[0] * b[0] + a[1] * b[1] < -0.87;
    if back || (turns && last > 0 && spans[last - 1].straight() && sharp(&ways_now[last - 1], &d1)) {
        return Err(GapReason::TurnsBack.into());
    }

    // Laid out again from the end that stays.
    if !at_end {
        spans.reverse();
        jogs.reverse();
        spans.iter_mut().for_each(|s| s.v = scale(&s.v, -1.0));
        jogs.iter_mut().for_each(|j| *j = [-j[0], -j[1]]);
    }
    let sign = if at_end { 1.0 } else { -1.0 };
    let mut out = Run { legs: vec![], ..run.clone() };
    if !at_end {
        out.start = to;
    }
    let far = if at_end { to } else { p.lines[p.lines.len() - 1].b };
    let mut at = out.start;
    let count = spans.len();
    for (i, (s, j)) in spans.into_iter().zip(jogs).enumerate() {
        let next = if i + 1 == count { far } else { add(&at, &s.v) };
        if hypot2(j[0], j[1]) > 1e-7 {
            let v = sub(&next, &at);
            let (a, b) = ([v[0] - j[0], v[1] - j[1]], j);
            // Straight on for a third, across in the middle third, straight on again; the height by the way in plan.
            let third = hypot2(a[0], a[1]) / 3.0;
            // Two bends nearer each other than the corridor is wide leave no straight way between their inner corners.
            if third < run.width - 1e-6 {
                // Rolled over on its side it would have no level floor, sheared.
                let rolls = |l: &[Leg]| l.iter().filter_map(|l| l.roll).any(|r| r != 0.0);
                let upright = sin(out.legs.iter().filter_map(|l| l.roll).sum::<f64>()).abs() < 1e-6 && !rolls(&s.ids) && (i + 1 < count || roll.abs() <= 1e-9);
                let clear = run.width * 3.0 * third / hypot2(v[0], v[1]);
                if !upright || clear < LEAST_CLEAR_FT.min(run.width * LEAST_SHARE) - 1e-9 {
                    return Err(GapReason::TooNarrow.into());
                }
                let k = if at_end { i } else { last - i };
                out.legs.push(Leg { to: next, jog: false, facing: Some(ways_now[k].map(|x| x * sign + 0.0)), ..s.ids[0].clone() });
                at = next;
                continue;
            }
            let mid = hypot2(a[0] / 3.0 + b[0], a[1] / 3.0 + b[1]);
            let (z1, z2) = (v[2] * third / (2.0 * third + mid), v[2] * (third + mid) / (2.0 * third + mid));
            let one = [at[0] + a[0] / 3.0, at[1] + a[1] / 3.0, at[2] + z1];
            let two = [at[0] + a[0] * 2.0 / 3.0 + b[0], at[1] + a[1] * 2.0 / 3.0 + b[1], at[2] + z2];
            let mut ids = s.ids;
            while ids.len() < 3 {
                let taken: Vec<Leg> = run.legs.iter().chain(&ids).chain(&out.legs).cloned().collect();
                ids.push(Leg { id: next_leg_id(&taken), to: next, bulge: None, jog: true, facing: None, roll: None });
            }
            for (l, to) in ids.iter().zip([one, two, next]) {
                out.legs.push(Leg { to, facing: None, ..l.clone() });
            }
        } else {
            let whole: f64 = s.ids.iter().filter_map(|l| l.roll).sum();
            let first = &s.ids[0];
            out.legs.push(Leg { to: next, facing: None, roll: if s.ids.len() > 1 && whole != 0.0 { Some(whole) } else { first.roll }, ..first.clone() });
        }
        at = next;
    }
    if roll.abs() > 1e-9 {
        if let Some(l) = out.legs.last_mut() {
            l.roll = Some(l.roll.unwrap_or(0.0) + roll);
        }
    }
    if out.legs.iter().any(|l| l.facing.is_some()) {
        // Beside a curve that meets it at an angle, the miters take some of a short leg.
        let q = Path::new(&out).map_err(|_| GapReason::TooShort)?;
        for (i, l) in q.lines.iter().enumerate() {
            let Some(d) = l.facing else { continue };
            let (left_ft, least_ft) = (dot(&d, &sub(&l.b, &l.a)), q.corner(i).1 + q.corner(i + 1).1);
            if least_ft > left_ft {
                return Err(Wont::Short(ShortLeg { leg: number_of(run, &out.legs[i].id), left_ft, least_ft }));
            }
        }
    }
    if out.legs.iter().any(|l| l.bulge.is_some_and(|b| b != 0.0)) {
        // A bend keeps its bulge, so it tightens as its ends come together. One that was too tight before may widen.
        let q = Path::new(&out).map_err(|_| GapReason::TooShort)?;
        let was = |id: &Text| run.legs.iter().position(|l| l.id == *id).map_or(f64::INFINITY, |i| p.lines[i].radius);
        if (0..q.lines.len()).any(|i| q.lines[i].bend != 0.0 && q.lines[i].radius < q.least_radius(i).min(was(&out.legs[i].id)) - 1e-6) {
            return Err(GapReason::TooNarrow.into());
        }
    }
    Ok(out)
}

/// The same for a run that climbs a wall or has a down of its own: as many of its straight legs as it takes grow or shrink, the nearest
/// to the end first, and nothing turns.
fn stretch_free(run: &Run, at_end: bool, by: &Vec3, turns: bool) -> Result<Run, Wont> {
    if turns {
        return Err(GapReason::TurnsBack.into());
    }
    let p = Path::new(run).map_err(|_| GapReason::NotACorridor)?;
    let n = p.lines.len();
    let order: Vec<usize> = if at_end { (0..n).rev().collect() } else { (0..n).collect() };
    let mut on: Vec<(usize, Vec3)> = vec![];
    for i in order.into_iter().filter(|i| p.lines[*i].bend == 0.0) {
        let d = p.lines[i].way(0.0);
        let new = match &on[..] {
            [] => true,
            [a] => length(&cross(&a.1, &d)) > 1e-3,
            [a, b] => dot(&cross(&a.1, &b.1), &d).abs() > 1e-3,
            _ => false,
        };
        if new {
            on.push((i, d));
        }
    }
    // The end's move, or the start's the other way, as shares of those ways.
    let v = if at_end { *by } else { scale(by, -1.0) };
    let shares: Vec<f64> = match &on[..] {
        [] => vec![],
        [a] => vec![dot(&v, &a.1)],
        [a, b] => {
            let c = dot(&a.1, &b.1);
            let (x, y) = (dot(&v, &a.1), dot(&v, &b.1));
            vec![(x - c * y) / (1.0 - c * c), (y - c * x) / (1.0 - c * c)]
        }
        [a, b, c, ..] => {
            let det = dot(&cross(&a.1, &b.1), &c.1);
            vec![dot(&cross(&v, &b.1), &c.1) / det, dot(&cross(&a.1, &v), &c.1) / det, dot(&cross(&a.1, &b.1), &v) / det]
        }
    };
    let made = on.iter().zip(&shares).fold([0.0; 3], |s, (o, k)| add_scaled(&s, &o.1, *k));
    let miss = sub(&v, &made);
    if length(&miss) > 1e-7 {
        return Err(if miss[2].abs() > 1e-7 { GapReason::Height } else { GapReason::TurnsBack }.into());
    }
    let mut grown = vec![0.0; n];
    on.iter().zip(&shares).for_each(|(o, k)| grown[o.0] = *k);
    let after = |i: usize| p.lines[i].len + grown[i];
    if let Some(i) = (0..n).find(|i| after(*i) >= 0.0 && after(*i) < LEAST_LEG_FT.max(run.width) && grown[*i] < -1e-9) {
        return Err(Wont::Short(ShortLeg { leg: i + 1, left_ft: after(i), least_ft: LEAST_LEG_FT.max(run.width) }));
    }
    if (0..n).any(|i| after(i) < 0.0) {
        return Err(GapReason::TurnsBack.into());
    }
    let mut out = run.clone();
    if !at_end {
        out.start = add(&run.start, by);
    }
    let mut shift = if at_end { [0.0; 3] } else { *by };
    for i in 0..n {
        shift = add_scaled(&shift, &p.lines[i].way(0.0), grown[i]);
        // Past the last leg that changed nothing moves, to the bit.
        let still = !at_end && grown[i + 1..].iter().all(|g| *g == 0.0);
        out.legs[i].to = if still { run.legs[i].to } else if at_end && i + 1 == n { add(&run.legs[i].to, by) } else { add(&run.legs[i].to, &shift) };
    }
    Ok(out)
}

/// The run between two doors, square to each at its ends, with the roll that meets both: straight where it can be, else one or two
/// bends. `from` and `to` have +z out of the doors and +y up in them, and stand on the middles of their sills. People have to stand
/// upright, +z of the frame both are given in, at the first; the second may be rolled.
pub fn run_between(from: &Mat4, to: &Mat4, width_ft: f64, height_ft: f64) -> Result<Run, GapReason> {
    let col = |m: &Mat4, k: usize| -> Vec3 { [m[k], m[4 + k], m[8 + k]] };
    let (up_a, up_b) = (col(from, 1), col(to, 1));
    let (za, zb) = (col(from, 2), col(to, 2));
    if za[2].abs() > 0.05 || zb[2].abs() > 0.05 || up_a[2] < 0.999 {
        return Err(GapReason::Height);
    }
    let (da, db) = (unit_level(&za), unit_level(&zb));
    // The path runs under the section's middle, and a rolled door's sill isn't there.
    let foot = |m: &Mat4, up: &Vec3| add_scaled(&add_scaled(&col(m, 3), up, height_ft / 2.0), &UP, -height_ft / 2.0);
    let (a, b) = (foot(from, &up_a), foot(to, &up_b));
    let rel = sub(&b, &a);
    let plan = |v: &Vec3| -> Vec2 { [v[0], v[1]] };
    let (pa, pb, r) = (plan(&da), plan(&db), plan(&rel));
    let ahead = r[0] * pa[0] + r[1] * pa[1];
    let aside = across(&pa, &r);
    let stub = width_ft / 2.0 + LEAST_LEG_FT;
    let facing = pa[0] * pb[0] + pa[1] * pb[1];
    let det = across(&pa, &pb);
    let mut corners: Vec<Vec2> = vec![];
    let on = |p: &Vec3, d: &Vec2, s: f64| -> Vec2 { [p[0] + d[0] * s, p[1] + d[1] * s] };
    if facing < -1.0 + 1e-9 && aside.abs() < 1e-6 {
        if ahead <= 0.0 {
            return Err(GapReason::TurnsBack);
        }
    } else if det.abs() > 1e-3 && across(&r, &pb) / det >= stub && across(&r, &pa) / det >= stub {
        // Where the ways out of both doors cross.
        corners.push(on(&a, &pa, across(&r, &pb) / det));
    } else if facing < -1.0 + 1e-3 {
        if ahead < 2.0 * stub {
            return Err(if ahead < 0.0 { GapReason::TurnsBack } else { GapReason::TooShort });
        }
        // A step to the side: square where there is room for it, else slanting over the middle third.
        let (s, t) = if aside.abs() >= width_ft { (0.5, 0.5) } else { (1.0 / 3.0, 1.0 / 3.0) };
        corners = vec![on(&a, &pa, ahead * s), on(&b, &pb, ahead * t)];
    } else if facing > 1.0 - 1e-3 {
        if aside.abs() < width_ft {
            return Err(GapReason::TurnsBack);
        }
        let out = ahead.max(0.0) + stub;
        corners = vec![on(&a, &pa, out), on(&b, &pb, out - ahead)];
    } else {
        corners = vec![on(&a, &pa, stub), on(&b, &pb, stub)];
    }
    let mut pts: Vec<Vec2> = vec![plan(&a)];
    pts.extend(corners);
    pts.push(plan(&b));
    let legs: Vec<Vec2> = pts.windows(2).map(|w| [w[1][0] - w[0][0], w[1][1] - w[0][1]]).collect();
    let size: Vec<f64> = legs.iter().map(|l| hypot2(l[0], l[1])).collect();
    if size.iter().any(|l| *l < LEAST_LEG_FT) {
        return Err(GapReason::TooShort);
    }
    if (1..legs.len()).any(|i| (legs[i - 1][0] * legs[i][0] + legs[i - 1][1] * legs[i][1]) / (size[i - 1] * size[i]) < -0.5) {
        return Err(GapReason::TurnsBack);
    }
    // The longest leg takes the height and the roll.
    let long = (1..size.len()).fold(0, |k, i| if size[i] > size[k] { i } else { k });
    if rel[2].abs() > size[long] {
        return Err(GapReason::Height);
    }
    let arrive = scale(&db, -1.0);
    let roll = angle_about(&arrive, &UP, &unit_square_to(&up_b, &arrive));
    let mut at = a;
    let mut out = vec![];
    for (i, l) in legs.iter().enumerate() {
        let last = i + 1 == legs.len();
        at = if last { b } else { [at[0] + l[0], at[1] + l[1], if i >= long { b[2] } else { a[2] }] };
        out.push(Leg { id: format!("l{}", i + 1).into(), to: at, bulge: None, jog: false, facing: None, roll: (i == long && roll.abs() > 1e-6).then_some(roll) });
    }
    let run = Run { start: a, legs: out, closed: false, width: width_ft, height: height_ft, down: None, shape: None };
    // Between doors at odd angles the stubs may be too short for their corners, or lie across each other.
    match run_faults(&run) {
        Ok(f) if f.is_empty() => Ok(run),
        Ok(_) => Err(GapReason::TurnsBack),
        Err(_) => Err(GapReason::TooShort),
    }
}

/// A walked shell read back as a run of one width, when it is one: for a corridor marked in a ship made elsewhere.
pub fn run_of_shell(shell: &Shell) -> Option<Run> {
    const NEAR_FT: f64 = 0.05;
    let s = Solid::of_mesh(&shell.faces).tidy().ok()?;
    // Its floor's border: the edges of the faces that look down that no two of them share.
    let floors: Vec<&Vec<u32>> = s.faces.iter().filter(|f| f.n[2] < -0.5).map(|f| &f.ring).collect();
    let edges: Vec<(u32, u32)> = floors.iter().flat_map(|r| (0..r.len()).map(|i| (r[i], r[(i + 1) % r.len()]))).collect();
    let rim: Vec<(u32, u32)> = edges.iter().copied().filter(|e| !edges.contains(&(e.1, e.0))).collect();
    let mut loop_: Vec<u32> = vec![rim.first()?.0];
    while loop_.len() <= rim.len() {
        let next = rim.iter().find(|e| Some(&e.0) == loop_.last())?.1;
        if next == loop_[0] {
            break;
        }
        loop_.push(next);
    }
    let n = loop_.len();
    if n != rim.len() || n < 4 || !n.is_multiple_of(2) {
        return None;
    }
    let at: Vec<Vec3> = loop_.iter().map(|i| s.at[*i as usize]).collect();
    // One height over the floor everywhere.
    let tops: Vec<Vec3> = s.faces.iter().filter(|f| f.n[2] > 0.5).flat_map(|f| f.ring.iter().map(|i| s.at[*i as usize])).collect();
    let height_at = |p: &Vec3| tops.iter().filter(|q| hypot2(q[0] - p[0], q[1] - p[1]) < NEAR_FT).map(|q| q[2] - p[2]).reduce(f64::max);
    let height = height_at(&at[0])?;
    if height <= 0.0 || !at.iter().all(|p| height_at(p).is_some_and(|h| (h - height).abs() < NEAR_FT)) {
        return None;
    }
    let m = n / 2;
    let mut best: Option<(f64, Run)> = None;
    for e in 0..m {
        // One end of it runs from corner e to e + 1, the other across from there; the sides are paired corner by corner.
        let pair = |k: usize| (&at[(e + n - k) % n], &at[(e + 1 + k) % n]);
        let mids: Vec<Vec3> = (0..m).map(|k| lerp(pair(k).0, pair(k).1, 0.5)).collect();
        let (mut width, mut ok, mut long) = (None, true, 0.0);
        for k in 1..m {
            let d = [mids[k][0] - mids[k - 1][0], mids[k][1] - mids[k - 1][1]];
            let l = hypot2(d[0], d[1]);
            if l < NEAR_FT {
                ok = false;
                break;
            }
            let side = |p: &Vec3| ((p[0] - mids[k][0]) * d[1] - (p[1] - mids[k][1]) * d[0]) / l;
            let all = [side(pair(k - 1).0), side(pair(k).0), -side(pair(k - 1).1), -side(pair(k).1)];
            let w = width.get_or_insert(all[0].abs() * 2.0);
            ok = ok && all.iter().all(|x| (x.abs() * 2.0 - *w).abs() < 2.0 * NEAR_FT && x.signum() == all[0].signum());
            long += l;
        }
        // Both ends square to the way.
        let square_end = |k: usize, o: usize| {
            let (p, q) = pair(k);
            let d = [mids[o][0] - mids[k][0], mids[o][1] - mids[k][1]];
            ((q[0] - p[0]) * d[0] + (q[1] - p[1]) * d[1]).abs() < NEAR_FT * hypot2(d[0], d[1])
        };
        ok = ok && m >= 2 && square_end(0, 1) && square_end(m - 1, m - 2);
        let Some(width) = width.filter(|w| ok && *w > 0.5) else { continue };
        if best.as_ref().is_none_or(|b| long / width > b.0) {
            let legs = mids[1..].iter().enumerate().map(|(i, p)| Leg { id: format!("l{}", i + 1).into(), to: *p, bulge: None, jog: false, facing: None, roll: None }).collect();
            best = Some((long / width, Run { start: mids[0], legs, closed: false, width, height, down: None, shape: None }));
        }
    }
    best.map(|b| b.1)
}

/// The next free leg id.
pub fn next_leg_id(legs: &[Leg]) -> Text {
    let most = legs.iter().filter_map(|l| l.id.as_str()?.strip_prefix('l')?.parse::<u32>().ok()).max().unwrap_or(0);
    format!("l{}", most + 1).into()
}
