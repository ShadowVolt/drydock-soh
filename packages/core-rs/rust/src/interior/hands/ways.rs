// SPDX-License-Identifier: MIT
//! Pulls on hallways: longer, bent to the side or up and down, twisted, closed to a ring, widened at an end into a room. A leg bent up or down is one leg about an axis with its down set
//! there; a hallway of several legs is parted at the ends of that one first. The rules of a run about an axis are in runs.rs.
//!
//! - **Bent to the side,** a leg's ends stay where they are up to half a circle. Past that no chord is long enough, so the leg keeps its length and its ends come together, until they meet
//!   under the middle of where it was.
//! - **Bent up or down,** the middle of its floor stays and the floor keeps its length, as a strip does that is bent: what is `l` long closes to a ring of `l` around. `up`: the
//!   floor rises around one, the axis over it.
//! - **A pull by a length** instead of degrees is told by how far the middle leaves the straight line between the ends: a radius of `(l²/4 + h²) / 2h`.

use super::grab::in_room;
use super::means::{Do, Plan, Pull};
use super::pieces::{first_met, LEAST_FT};
use super::skin::{end_strip, leg_strip, Strip};
use super::{As, Held, WalkedCost, Which};
use crate::build::path_frames::{col, frame_of};
use crate::companion::{GravityArea, GravityDown, Leg, LinkEnd, RoomRecord, Run, Space, Text};
use crate::format::errors::SohError;
use crate::interior::corridors::turned_round;
use crate::interior::extent::refuse;
use crate::interior::follow::end_of;
use crate::interior::given::Outline;
use crate::interior::openings::upright;
use crate::interior::runs::{check_run, shape_of_legs, leg_place, next_leg_id, run_up_turn, RunEnd, LEAST_LEG_FT};
use crate::interior::shape::{long, starter, Starter};
use crate::js::jsmath::{atan, cos, hypot2, sin, tan};
use crate::model::mat4::{invert_affine, multiply, translation, Mat4};
use crate::vec3::{add, add_scaled, cross, distance, dot, length, mid, scale, sub, unit_level, unit_recip_or_zero, Vec3};
use std::f64::consts::PI;

/// A bend or a twist of less than this is none.
const LEAST_TURN: f64 = 0.5 * PI / 180.0;
/// Two ends whose rolls differ by a multiple of half a turn, or nearly, line up.
const LINES_UP: f64 = 10.0 * PI / 180.0;
/// How near the middle of a ring its ceiling may come before the ring is open in the middle.
const OPEN_FT: f64 = 3.0;

pub(super) fn plan(x: &Pull) -> Result<Plan, SohError> {
    let Some(run) = x.room.run() else { return refuse("only a hallway, or a room of one box, can be bent or made longer that way") };
    match x.grab.held {
        Held::Middle => middle(x, &run),
        Held::Post => post(x, &run),
        _ => end(x, &run),
    }
}

fn legs_rolled(run: &Run) -> f64 {
    run.legs.iter().filter_map(|l| l.roll).sum()
}

/// What a path costs in walked parts, and whether crew still go there.
fn cost(r: &RoomRecord, run: &Run) -> Option<WalkedCost> {
    let turned = run_up_turn(run).ok()?.last()?.turned.to_degrees();
    let turn = r.gravity.first().and_then(|g| g.turn_deg).unwrap_or(crate::interior::costs::TURNS_PER_PATCH_DEG[0]);
    let parts = (turned / turn - 1e-6).ceil().max(1.0);
    // Past that Drydock leaves a room to players, unless somebody said that crew use it.
    let chosen = r.extra.as_ref().is_some_and(|m| m.get(crate::interior::make::CREW_CHOSEN).is_some());
    Some(WalkedCost { parts: parts as u32, crew: r.crew && (chosen || parts <= crate::interior::costs::PLAYER_SPACE_PATCHES) })
}

/// The down of a floor that rolls or climbs: its own. One that somebody set to go round something stays.
pub(super) fn floors_own(r: &RoomRecord) -> Option<Vec<GravityArea>> {
    let flat = r.gravity.iter().all(|g| matches!(g.down, GravityDown::Flat { .. }));
    flat.then(|| r.gravity.iter().map(|g| GravityArea { down: GravityDown::Floor, ..g.clone() }).collect())
}

/// Another path for the hallway, refused where it folds or runs through itself.
fn given(x: &Pull, was: &Run, run: Run) -> Result<Do, SohError> {
    check_run(&run, Some(was))?;
    let gravity = if legs_rolled(&run) != 0.0 || run.legs.iter().any(|l| l.roll.is_some_and(|r| r != 0.0)) || run.down.is_none() && crate::interior::corridors::is_steep(&run)? { floors_own(&x.room.r) } else { None };
    if x.room.which == Which::Walked || !matches!(x.room.r.seen, Space::Run(_)) {
        return Ok(Do::Space { room: None, which: x.room.which, space: Space::Run(run), frame: None, gravity });
    }
    Ok(Do::Run { run, gravity })
}

// ------------------------------------------------------------------ an end

fn end(x: &Pull, run: &Run) -> Result<Plan, SohError> {
    if run.closed {
        return refuse("a ring has no end to pull");
    }
    let which = if x.grab.of == *"start" { RunEnd::Start } else { RunEnd::End };
    if x.to.what == Some(As::Twist) || x.to.what.is_none() && x.to.turn_deg.is_some() {
        return Ok(twist(x, run, which));
    }
    if x.to.what == Some(As::Closed) {
        return Ok(Plan::new(As::Closed, 0.0, closed(run).and_then(|r| given(x, run, r))));
    }
    let strip = end_strip(run, which)?;
    let on = strip.on(0.0);
    let left = cross(&on.up, &on.out);
    let (far, aside, high) = (dot(&x.by, &on.out), dot(&x.by, &left), dot(&x.by, &on.up));
    if aside.abs() > run.width / 2.0 && aside.abs() > far.abs() / 4.0 {
        return Ok(Plan { others: vec![], ..Plan::new(As::Longer, aside.abs(), round_corner(run, which, far, aside, high).and_then(|r| given(x, run, r))) });
    }
    // On to a room that is there.
    let straight = last_leg(run, which).bulge.is_none_or(|b| b == 0.0);
    let near = if far > 0.0 && straight { met(x, &strip, far)? } else { None };
    let far = near.as_ref().map_or(far, |n| n.1);
    let made = longer(run, which, far, high);
    if let Ok(r) = &made {
        let ends = (r.start, r.legs[r.legs.len() - 1].to);
        let bent = r.legs.iter().any(|l| l.bulge.is_some_and(|b| b != 0.0)) || r.legs.len() > 2;
        if bent && far > 0.0 && distance(&ends.0, &ends.1) < run.width {
            if let Ok(ring) = closed(r) {
                return Ok(Plan { others: vec![], ..Plan::new(As::Closed, far, given(x, run, ring)) });
            }
        }
    }
    let does = made.and_then(|r| {
        let path = given(x, run, r)?;
        Ok(if near.is_some() { Do::Many(vec![path, Do::Join(which)]) } else { path })
    });
    Ok(Plan { joins: near.map(|n| n.0), ..Plan::new(As::Longer, far.abs().max(high.abs()), does) })
}

fn last_leg(run: &Run, end: RunEnd) -> &Leg {
    if end == RunEnd::Start { &run.legs[0] } else { &run.legs[run.legs.len() - 1] }
}

fn met(x: &Pull, s: &Strip, far: f64) -> Result<Option<(Text, f64)>, SohError> {
    let on = s.on(0.0);
    let high = (length(&sub(&on.head, &on.foot)) / 2.0).min(3.0);
    let places: Vec<Vec3> = [-s.half() + 0.1, 0.0, s.half() - 0.1].iter().map(|t| add_scaled(&s.on(*t).foot, &on.up, high)).collect();
    let joined = x.c.rooms.iter().flat_map(|e| e.links.values()).filter(|l| l.gap.is_none()).any(|l| {
        let mine = l.ends.iter().find_map(|e| if let LinkEnd::Room { room, at, .. } = e { Some(at).filter(|_| Some(room) == x.room.key.as_ref()) } else { None });
        mine.is_some_and(|at| distance(&col(at, 3), &on.foot) < s.half())
    });
    // One that is joined already takes that room's wall nowhere.
    if joined { Ok(None) } else { first_met(x, &places, &on.out, far) }
}

/// The path with its last leg, or its first, so much longer, and its end so much higher. A bent one goes on in its bend.
fn longer(run: &Run, end: RunEnd, far: f64, high: f64) -> Result<Run, SohError> {
    if end == RunEnd::Start {
        if last_leg(run, end).bulge.is_some_and(|b| b != 0.0) {
            return Ok(turned_round(&longer(&turned_round(run), RunEnd::End, far, high)?));
        }
        let mut out = run.clone();
        out.start = straight_on(&run.legs[0].to, &run.start, far, high)?;
        return Ok(out);
    }
    let mut out = run.clone();
    let n = out.legs.len() - 1;
    let from = if n == 0 { run.start } else { run.legs[n - 1].to };
    let l = &mut out.legs[n];
    let Some(b) = l.bulge.filter(|b| *b != 0.0) else {
        l.to = straight_on(&from, &l.to, far, high)?;
        return Ok(out);
    };
    let (c, radius, bend) = circle(&from, &l.to, b);
    let next = bend + far / radius * bend.signum();
    if next * bend <= 0.0 || next.abs() * radius < LEAST_LEG_FT {
        return refuse(format!("the last leg of the hallway is {} long, so it can't be made that much shorter", long(bend.abs() * radius)));
    }
    if next.abs() > 2.0 * PI - 0.02 {
        // All the way round: its end is at its start.
        l.to = from;
        l.bulge = Some(tan((2.0 * PI - 0.02) / 4.0) * bend.signum());
        l.to = on_circle(&from, &c, (2.0 * PI - 0.02) * bend.signum(), l.to[2]);
        return Ok(out);
    }
    let z = from[2] + (l.to[2] - from[2]) * next / bend + high;
    l.to = on_circle(&from, &c, next, z);
    l.bulge = Some(tan(next / 4.0));
    Ok(out)
}

fn straight_on(from: &Vec3, to: &Vec3, far: f64, high: f64) -> Result<Vec3, SohError> {
    let v = sub(to, from);
    let level = hypot2(v[0], v[1]);
    // One that goes straight up has only its own way.
    let l = if level > 1e-6 { level } else { length(&v) };
    if l + far < LEAST_LEG_FT {
        return refuse(format!("the last leg of the hallway is {} long, so it can't be made that much shorter", long(l)));
    }
    let on = add_scaled(from, &v, (l + far) / l);
    Ok([on[0], on[1], on[2] + high])
}

/// The middle of a bent leg's circle in plan, its radius and how far it turns, over 0 to the left.
fn circle(from: &Vec3, to: &Vec3, bulge: f64) -> ([f64; 2], f64, f64) {
    let d = [to[0] - from[0], to[1] - from[1]];
    let off = (1.0 - bulge * bulge) / (4.0 * bulge);
    let c = [(from[0] + to[0]) / 2.0 - d[1] * off, (from[1] + to[1]) / 2.0 + d[0] * off];
    (c, hypot2(from[0] - c[0], from[1] - c[1]), 4.0 * atan(bulge))
}

fn on_circle(from: &Vec3, c: &[f64; 2], turn: f64, z: f64) -> Vec3 {
    let (d, co, s) = ([from[0] - c[0], from[1] - c[1]], cos(turn), sin(turn));
    [c[0] + d[0] * co - d[1] * s, c[1] + d[0] * s + d[1] * co, z]
}

/// An end pulled aside: the hallway turns there by a right angle, in a bend as wide as it is, and goes on that way.
fn round_corner(run: &Run, end: RunEnd, far: f64, aside: f64, high: f64) -> Result<Run, SohError> {
    if run.down.is_some() || run.legs.iter().any(|l| l.roll.is_some_and(|r| r != 0.0)) {
        return refuse("a hallway that is twisted, or bent up or down, turns no corner at its end. Make it longer, and pull another hallway out of its end");
    }
    if end == RunEnd::Start {
        // Seen from its other end, left is right.
        return Ok(turned_round(&round_corner(&turned_round(run), RunEnd::End, far, aside, high)?));
    }
    let mut out = run.clone();
    let n = out.legs.len() - 1;
    if out.legs[n].bulge.is_some_and(|b| b != 0.0) {
        return refuse("the last leg is bent already. Make it longer in its bend, or bend it back first");
    }
    let from = if n == 0 { run.start } else { run.legs[n - 1].to };
    let (u, r) = (unit_level(&sub(&out.legs[n].to, &from)), run.width);
    let (v, side) = ([-u[1], u[0], 0.0], aside.signum());
    let had = dot(&sub(&out.legs[n].to, &from), &u);
    // The leg gives way for the bend as far as it can, and else the corner lies farther out.
    let back = (far - r).max(LEAST_LEG_FT - had);
    let a = add_scaled(&out.legs[n].to, &u, back);
    let b = add_scaled(&add_scaled(&a, &u, r), &v, r * side);
    out.legs[n].to = a;
    let leg = |out: &Run, to: Vec3, bulge: Option<f64>| Leg { id: next_leg_id(&out.legs), to, bulge, jog: false, facing: None, roll: None };
    let rest = aside.abs() - r;
    // With no room for a leg after it, the bend climbs by itself.
    let b = if rest >= LEAST_LEG_FT { b } else { [b[0], b[1], b[2] + high] };
    let bend = leg(&out, b, Some(tan(PI / 8.0) * side));
    out.legs.push(bend);
    if rest >= LEAST_LEG_FT {
        let c = add_scaled(&b, &v, rest * side);
        let on = leg(&out, [c[0], c[1], c[2] + high], None);
        out.legs.push(on);
    }
    Ok(out)
}

fn twist(x: &Pull, run: &Run, end: RunEnd) -> Plan {
    let deg = x.to.turn_deg.unwrap_or(0.0);
    let turn = deg.to_radians();
    let made = || -> Result<Run, SohError> {
        if end == RunEnd::Start {
            return refuse("a hallway is twisted by the end it was pulled out to. Take its other end");
        }
        let mut out = run.clone();
        let l = out.legs.last_mut().ok_or_else(|| SohError::new("the hallway has no legs. Nothing was changed."))?;
        let roll = l.roll.unwrap_or(0.0) + turn;
        l.roll = (roll.abs() > 1e-9).then_some(roll);
        // A leg that leans between two doors stands upright, so one that is twisted goes straight.
        l.facing = None;
        Ok(out)
    };
    let made = made();
    let walked = made.as_ref().ok().and_then(|r| cost(&x.room.r, r));
    Plan { walked, ..Plan::new(As::Twist, deg.abs(), made.and_then(|r| given(x, run, r))) }
}

/// The path with its end on its start.
fn closed(run: &Run) -> Result<Run, SohError> {
    let mut out = run.clone();
    out.closed = true;
    let n = out.legs.len() - 1;
    let roll = legs_rolled(run);
    let off = roll - (roll / PI).round() * PI;
    if off.abs() > LINES_UP {
        return refuse(format!("the two ends are rolled by {}° against each other, so they don't line up. Half a turn or a whole one does", (roll.to_degrees()).round()));
    }
    if n == 0 {
        let Some(b) = out.legs[0].bulge.filter(|b| *b != 0.0) else { return refuse("a straight hallway has no way back to where it starts. Bend it first") };
        // One circle is two bends: a leg can't end where it starts.
        let (c, _, _) = circle(&run.start, &out.legs[0].to, b);
        let across = [2.0 * c[0] - run.start[0], 2.0 * c[1] - run.start[1], run.start[2]];
        let half = out.legs[0].roll.map(|r| (r - off) / 2.0).filter(|r| *r != 0.0);
        let first = Leg { to: across, bulge: Some(b.signum()), roll: half, ..out.legs[0].clone() };
        let second = Leg { id: next_leg_id(&out.legs), to: run.start, ..first.clone() };
        out.legs = vec![first, second];
        return Ok(out);
    }
    if distance(&out.legs[n].to, &run.start) > run.width + 1e-6 {
        return refuse(format!("its two ends are {} apart. Bring them nearer than the hallway is wide", long(distance(&out.legs[n].to, &run.start))));
    }
    out.legs[n].to = run.start;
    if off != 0.0 {
        out.legs[n].roll = out.legs[n].roll.map(|r| r - off);
    }
    Ok(out)
}

// ------------------------------------------------------------------ an end widened

/// A room at the end, as wide as it was pulled and as deep as wide, the hallway opening into it whole.
fn post(x: &Pull, run: &Run) -> Result<Plan, SohError> {
    if run.closed {
        return refuse("a ring has no end to widen");
    }
    if !matches!(x.to.what, None | Some(As::Room)) {
        return Ok(Plan::new(x.to.what.unwrap_or(As::Room), 0.0, refuse("the end of a hallway widens into a room and nothing else")));
    }
    let end = if x.grab.of == *"start" { RunEnd::Start } else { RunEnd::End };
    let s = end_strip(run, end)?;
    let on = s.on(0.0);
    let aside = in_room(&x.room.r, &x.grab.out)?;
    let by = dot(&x.by, &aside);
    let does = || -> Result<Do, SohError> {
        if by < LEAST_FT {
            return refuse("pull the edge away from the hallway to widen its end into a room");
        }
        let taken = x.c.rooms.iter().flat_map(|e| e.links.values()).filter(|l| l.gap.is_none()).any(|l| l.ends.iter().any(|e| matches!(e, LinkEnd::Room { room, at, on } if Some(room) == x.room.key.as_ref() && end_of(run, at, on.as_ref()).is_ok_and(|w| w == Some(end)))));
        if taken {
            return refuse("this end opens into another room already");
        }
        let wide = run.width + by;
        let middle = add_scaled(&add_scaled(&on.foot, &aside, by / 2.0), &on.out, wide / 2.0);
        let frame = multiply(&x.room.r.frame, &frame_of(&middle, &on.out, &cross(&on.up, &on.out), &on.up));
        let z = scale(&on.out, -1.0);
        let at = multiply(&x.room.r.frame, &frame_of(&on.foot, &cross(&on.up, &z), &on.up, &z));
        Ok(Do::Beside { size: [wide, wide, run.height], frame, at, outline: Outline(upright(run.width, run.height)), end: Some(end) })
    };
    Ok(Plan::new(As::Room, by.abs(), does()))
}

// ------------------------------------------------------------------ the middle of a leg

fn middle(x: &Pull, run: &Run) -> Result<Plan, SohError> {
    let Some(i) = run.legs.iter().position(|l| l.id == x.grab.of) else { return refuse("the hallway has no such leg any more. Point at it again") };
    if run.closed {
        return refuse("a ring that is closed can't be bent any further");
    }
    let f = leg_place(run, &run.legs[i].id, 0.5)?.frame;
    let line = leg_length(run, i);
    let by_length = x.to.bend_deg.is_none();
    let [aside, up] = x.to.bend_deg.unwrap_or_else(|| {
        // How far the middle leaves the line between the ends.
        let deg = |h: f64| (4.0 * atan(2.0 * h / line)).to_degrees();
        [deg(dot(&x.by, &col(&f, 1))), deg(dot(&x.by, &col(&f, 2)))]
    });
    let level = up.abs() > aside.abs();
    let deg = if level { up } else { aside };
    let made = if level { bent_up(x, run, i, &f, up.to_radians()) } else { bent_aside(x, run, i, aside.to_radians(), by_length) };
    let (does, path) = match made {
        Ok((does, path)) => (Ok(does), Some(path)),
        Err(e) => (Err(e), None),
    };
    let what = if path.as_ref().is_some_and(|r| r.closed) { As::Closed } else { As::Bend };
    let walked = path.as_ref().and_then(|r| cost(&x.room.r, r));
    Ok(Plan { walked, ..Plan::new(what, deg.abs(), does) })
}

/// How long a leg is along its floor.
fn leg_length(run: &Run, i: usize) -> f64 {
    let from = if i == 0 { run.start } else { run.legs[i - 1].to };
    let l = &run.legs[i];
    match l.bulge.filter(|b| *b != 0.0) {
        Some(b) => {
            let (_, r, turn) = circle(&from, &l.to, b);
            hypot2(r * turn, l.to[2] - from[2])
        }
        None => distance(&from, &l.to),
    }
}

/// `turn`: over 0 the middle goes to the left. `keeps_ends`: the bend was told by a length, so its ends stay however far it goes.
fn bent_aside(x: &Pull, run: &Run, i: usize, turn: f64, keeps_ends: bool) -> Result<(Do, Run), SohError> {
    if run.down.is_some() {
        return refuse("a hallway that is bent up or down can't be bent to the side as well");
    }
    let from = if i == 0 { run.start } else { run.legs[i - 1].to };
    let to = run.legs[i].to;
    let u = unit_level(&sub(&to, &from));
    let chord = hypot2(to[0] - from[0], to[1] - from[1]);
    if chord < 1e-6 {
        return refuse("a leg that goes straight up can't be bent to the side");
    }
    let had = 4.0 * atan(run.legs[i].bulge.unwrap_or(0.0));
    // How long its chord is as long as it has room to be.
    let whole = if had.abs() <= PI { chord } else { 2.0 * had.abs() * (chord / (2.0 * sin(had.abs() / 2.0))) / PI };
    // A leg whose middle lies to the left turns to the right.
    let bend = had - turn;
    let m = mid(&from, &to);
    let mut out = run.clone();
    out.legs[i].facing = None;
    if bend.abs() > 2.0 * PI - LEAST_TURN {
        if run.legs.len() > 1 {
            return refuse("only a hallway of one leg closes to a ring by its middle. Bring the ends of this one together instead");
        }
        let (r, side) = (whole / 4.0, -bend.signum());
        let across = add_scaled(&m, &[-u[1], u[0], 0.0], 2.0 * r * side);
        let roll = run.legs[0].roll.map(|r| r / 2.0);
        let start = m;
        out.start = start;
        let first = Leg { to: across, bulge: Some(bend.signum()), roll, ..out.legs[0].clone() };
        out.legs = vec![first.clone(), Leg { id: next_leg_id(&run.legs), to: start, ..first }];
        out.closed = true;
        let rolled = legs_rolled(run);
        if (rolled - (rolled / PI).round() * PI).abs() > LINES_UP {
            return refuse("its two ends are rolled against each other, so they don't line up. Half a turn or a whole one does");
        }
        return Ok((given(x, run, out.clone())?, out));
    }
    let now = if keeps_ends || bend.abs() <= PI { whole } else { 2.0 * (PI * whole / (2.0 * bend.abs())) * sin(bend.abs() / 2.0) };
    // The legs before and after go along with the ends, square on.
    let on = scale(&u, (chord - now) / 2.0);
    out.start = add(&out.start, &on);
    for (k, l) in out.legs.iter_mut().enumerate() {
        l.to = add_scaled(&l.to, &on, if k < i { 1.0 } else { -1.0 });
    }
    out.legs[i].bulge = (bend.abs() > LEAST_TURN).then(|| tan(bend / 4.0));
    Ok((given(x, run, out.clone())?, out))
}

/// `turn`: over 0 the floor rises around whoever stands on its middle.
fn bent_up(x: &Pull, run: &Run, i: usize, f: &Mat4, turn: f64) -> Result<(Do, Run), SohError> {
    let (way, left, up, at) = (col(f, 0), col(f, 1), col(f, 2), col(f, 3));
    let l = &run.legs[i];
    let line = leg_length(run, i);
    if l.roll.is_some_and(|r| r != 0.0) {
        return refuse("a twisted hallway can't be bent up or down. Bend it first, and twist its end after that");
    }
    let had = match (&run.down, l.bulge) {
        (Some(GravityDown::Line { inward, .. }), Some(b)) => 4.0 * atan(b).abs() * if *inward { -1.0 } else { 1.0 },
        (None, Some(b)) if b != 0.0 => return refuse("a hallway that is bent to the side can't be bent up or down as well"),
        (Some(_), _) => return refuse("the floor of this hallway goes round something of its own, so it can't be bent"),
        _ => 0.0,
    };
    let bend = had + turn;
    let one = run.legs.len() == 1;
    let id = l.id.clone();
    let leg = |id: &Text, to: Vec3, bulge: Option<f64>| Leg { id: id.clone(), to, bulge, jog: false, facing: None, roll: None };
    let blank = |start: Vec3, legs: Vec<Leg>| Run { start, legs, closed: false, down: None, ..run.clone() };
    let r = &x.room.r;
    let (out, frame, gravity) = if bend.abs() < LEAST_TURN {
        // Straight again.
        let m = frame_of(&add_scaled(&at, &way, -line / 2.0), &way, &left, &up);
        let flat = r.gravity.first().map(|g| GravityArea { down: GravityDown::Flat { dir: [0.0, 0.0, -1.0] }, weightless: false, pieces: None, ..g.clone() });
        (blank([0.0; 3], vec![leg(&id, [line, 0.0, 0.0], None)]), m, flat)
    } else {
        let whole = bend.abs() > 2.0 * PI - LEAST_TURN;
        if whole && !one {
            return refuse("only a hallway of one leg closes to a ring. This one has several, which would run into each other");
        }
        let bend = bend.clamp(-2.0 * PI, 2.0 * PI);
        let (radius, rises) = (line / bend.abs(), bend > 0.0);
        if rises && run.height > radius - 0.5 {
            return refuse(format!("bent that far its floor would lie {} round its middle, and it is {} high. Make it longer or lower first", long(radius), long(run.height)));
        }
        if !rises && radius < 1.0 {
            return refuse("bent that far there would be nothing left in its middle. Make it longer first");
        }
        // The new frame stands in the axis, its z along it, the way the leg goes to the right and its up up.
        let middle = add_scaled(&at, &up, if rises { radius } else { -radius });
        let m = frame_of(&middle, &way, &up, &scale(&left, -1.0));
        let down = GravityDown::Line { at: [0.0; 3], along: [0.0, 0.0, 1.0], inward: !rises };
        let turns = if rises { 1.0 } else { -1.0 };
        let place = |a: f64| [radius * cos(a) + 0.0, radius * sin(a) + 0.0, 0.0];
        let foot = -PI / 2.0 * turns;
        let mut out = if whole {
            let (a, b) = (place(-foot), place(foot));
            Run { closed: true, ..blank(a, vec![leg(&id, b, Some(turns)), leg(&next_leg_id(&run.legs), a, Some(turns))]) }
        } else {
            let half = bend.abs() / 2.0 * turns;
            blank(place(foot - half), vec![leg(&id, place(foot + half), Some(tan(bend.abs() / 4.0) * turns))])
        };
        out.down = Some(down);
        // Said in the frame it has now: it goes along when the room gets the other.
        let axis = GravityDown::Line { at: middle, along: scale(&left, -1.0), inward: !rises };
        let turn_deg = r.gravity.first().and_then(|g| g.turn_deg);
        (out, m, Some(GravityArea { on: true, down: axis, weightless: true, pieces: None, turn_deg }))
    };
    check_run(&out, None)?;
    let space = Do::Space { room: None, which: x.room.which, space: Space::Run(out.clone()), frame: Some(multiply(&r.frame, &frame)), gravity: gravity.map(|g| vec![g]) };
    if one {
        return Ok((space, out));
    }
    // Decision 4: its other legs are hallways of their own from now on, and go along with the ends they were at.
    let old = |end: RunEnd| leg_place(run, &id, if end == RunEnd::Start { 0.0 } else { 1.0 }).map(|p| p.frame);
    let new = |end: RunEnd| crate::interior::corridors::end_place(&out, end).map(|p| multiply(&frame, &p));
    let mut rest = vec![];
    for (start, legs, end) in [(run.start, &run.legs[..i], RunEnd::Start), (l.to, &run.legs[i + 1..], RunEnd::End)] {
        if !legs.is_empty() {
            let by = multiply(&new(end)?, &invert_affine(&old(end)?)?);
            let ship = multiply(&multiply(&r.frame, &by), &invert_affine(&r.frame)?);
            let shape = if end == RunEnd::Start { shape_of_legs(run, 0, i)? } else { shape_of_legs(run, i + 1, run.legs.len())? };
            rest.push((Run { start, legs: legs.to_vec(), closed: false, down: None, shape, ..run.clone() }, ship, if end == RunEnd::Start { RunEnd::End } else { RunEnd::Start }));
        }
    }
    Ok((Do::Legs { bent: Box::new(space), rest }, out))
}

// ------------------------------------------------------------------ its section

/// A wall moved: a straight hallway gets wider on that side alone, a bent one on both, or its bends would no longer meet.
pub(super) fn widened(x: &Pull, run: &Run, by: f64) -> Result<Do, SohError> {
    let out = in_room(&x.room.r, &x.grab.out)?;
    let (mut one_way, mut same) = (None, true);
    for l in &run.legs {
        let s = leg_strip(run, l, true)?;
        for t in [-s.half(), 0.0, s.half()] {
            let way = s.on(t).out;
            same &= dot(one_way.get_or_insert(way), &way) > 1.0 - 1e-9;
        }
    }
    let mut next = run.clone();
    next.width += if same { by } else { 2.0 * by };
    if next.width < 2.0 * LEAST_FT {
        return refuse("the hallway would have no width left");
    }
    if same {
        let on = scale(&out, by / 2.0);
        next.start = add(&next.start, &on);
        next.legs.iter_mut().for_each(|l| l.to = add(&l.to, &on));
    }
    given(x, run, next)
}

/// The ceiling up or down. In a ring that is walked on its inside it goes toward the middle, and where it comes to it the ring opens to one drum.
pub(super) fn higher(x: &Pull, run: &Run, by: f64) -> Result<Do, SohError> {
    let next = Run { height: run.height + by, ..run.clone() };
    if next.height < 2.0 * LEAST_FT {
        return refuse("the hallway would have no height left");
    }
    if let Some(GravityDown::Line { at, along, inward: false }) = &run.down {
        let z = unit_recip_or_zero(along);
        let e = sub(&run.start, at);
        let radius = length(&add_scaled(&e, &z, -dot(&e, &z)));
        if next.height > radius - OPEN_FT {
            if !run.closed {
                return refuse(format!("the ceiling would reach the middle that the floor goes round, {} over it", long(radius)));
            }
            return Ok(drum(run, at, &z, radius));
        }
    }
    given(x, run, next)
}

/// A ring without a ceiling: one round room as long as the ring is wide, whose wall people walk on.
fn drum(run: &Run, at: &Vec3, z: &Vec3, radius: f64) -> Do {
    let mut l = starter(Starter::Round, &[2.0 * radius, 2.0 * radius, run.width]);
    // The run's own frame has its z along the axis.
    let m = translation(&[at[0], at[1], at[2] + dot(&sub(&run.start, at), z) - run.width / 2.0]);
    l.iter_mut().for_each(|p| *p = crate::interior::moves::piece_by(p, &m));
    Do::Drum(l)
}
