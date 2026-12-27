// SPDX-License-Identifier: MIT
//! Hallways that open into what they meet: no door, wall or frame between. The opening is what of the hallway's whole end lies on the other wall, whatever the angle, slope or
//! roll it comes at and however round the wall is; where the two don't lie in one plane the way between them is lined (links.rs), and people are held at its sides (passage.rs).
//!
//! **Such an opening stays the whole end.** Its link is marked (`open`, among the fields a version may not know), and its outline is worked out anew whenever its rooms are made, so
//! a hallway made wider or a room made lower keeps it whole. One that got an outline of its own, or a door, is an opening like any other from then on.

use super::corridors::{door_at, end_outline};
use super::cuts::hole_is_there;
use super::extent::{grown, holds, refuse, room_bounds};
use super::follow::end_of;
use super::given::{Outline, RoomRef};
use super::links::{add_open, heal_cuts, joint_of, JointKind, LinkSpec, Side};
use super::openings::{box2, on_wall, size_of, straight_corners, upright, OnWall, Opening};
use super::platforms::{host_of, platform_of};
use super::runs::RunEnd;
use super::work::Work;
use crate::build::hull::kernel::inside2;
use crate::build::path_frames::col;
use crate::companion::room_look::with_key;
use crate::companion::rooms::link_frame;
use crate::companion::{Leg, LinkEnd, RoomLink, RoomLinkKind, RoomsEntry, Run, Space, Text};
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::format::units::FEET_PER_METER;
use crate::js::jsmath::{atan, cos, hypot2, sin, tan};
use crate::model::mat4::{apply_point, identity, invert_affine, multiply, Mat4};
use crate::vec3::{area_twice, lerp, Vec2, Vec3};
use crate::wire::Value;
use std::sync::Arc;

const OPEN: &str = "open";

/// The size of a door put into an opening that was a hallway's whole end, where nobody gave one.
const DOOR_WIDTH_FT: f64 = 1.4 * FEET_PER_METER;
const DOOR_HEIGHT_FT: f64 = 2.3 * FEET_PER_METER;
/// How near a hallway's end, at its middle, a room's wall has to be for the two to open into each other.
pub(super) const MEETS_FT: f64 = 2.0;
/// The least of the end that has to lie on the wall, across and up.
const LEAST_FT: f64 = 1.0;
/// How far over or under a platform's floor a hallway's may begin to open onto it.
const AT_FLOOR_FT: f64 = 1.5;
/// An outline this near another is the same one.
const SAME_FT: f64 = 0.05;

/// Whether a link is a hallway's whole end.
pub(super) fn is_open(l: &RoomLink) -> bool {
    l.kind == RoomLinkKind::Opening && l.extra.as_ref().and_then(|x| x.get(OPEN)) == Some(&Value::Bool(true))
}

pub(super) fn with_open(mut l: RoomLink, on: bool) -> RoomLink {
    l.extra = with_key(l.extra.take(), OPEN, on.then_some(Value::Bool(true)));
    l
}

/// The end of the hallway a link's end is at. None in a hallway's side, and in a room that is none.
fn run_end(e: &RoomsEntry, x: &LinkEnd) -> Result<Option<(Run, Mat4, RunEnd)>, SohError> {
    let LinkEnd::Room { room, at, on } = x else { return Ok(None) };
    let Some(r) = e.rooms.get(room) else { return Ok(None) };
    let Space::Run(run) = &r.seen else { return Ok(None) };
    Ok(end_of(run, at, on.as_ref())?.map(|end| (run.clone(), r.frame, end)))
}

/// A hallway's whole end in the frame of a link, counterclockwise. None where the two don't lie in one plane any more.
fn whole_end(run: &Run, frame: &Mat4, end: RunEnd, link: &Mat4) -> Result<Option<Vec<Vec2>>, SohError> {
    let m = multiply(&invert_affine(link)?, &multiply(frame, &door_at(run, end)?));
    let p: Vec<Vec3> = end_outline(run, end)?.0.iter().map(|c| apply_point(&m, &[c.at[0], c.at[1], 0.0])).collect();
    if m[10].abs() < 0.999 || p.iter().any(|q| q[2].abs() > MEETS_FT) {
        return Ok(None);
    }
    let mut p: Vec<Vec2> = p.iter().map(|q| [q[0], q[1]]).collect();
    if m[10] < 0.0 {
        p.reverse();
    }
    Ok(Some(p))
}

/// The outline a link has as a hallway's whole end, in its own frame: what of that end lies on the other room's wall. None where neither of its ends is a hallway's, or no wall is
/// there.
fn open_outline(w: &Work, l: &Arc<RoomLink>) -> Result<Option<Vec<Vec2>>, SohError> {
    let e = w.rooms();
    let (Some(at), [a, b]) = (link_frame(&e, l), &l.ends[..]) else { return Ok(None) };
    // By the second room where both end there: that is the one that was drawn to the first.
    for (i, mine, other) in [(1, b, a), (0, a, b)] {
        let (Some((run, frame, end)), LinkEnd::Room { room, .. }) = (run_end(&e, mine)?, other) else { continue };
        let (Some(p), Some(r)) = (whole_end(&run, &frame, end, &at)?, e.rooms.get(room)) else { continue };
        let mut closes = true;
        for c in &super::keep::made_of(l).cuts {
            closes = closes && hole_is_there(w, c)?;
        }
        if !matches!(r.seen, Space::Pieces(_) | Space::Run(_) | Space::Body(_)) && !closes {
            // A modeled wall whose hole somebody changed can't be told from its hole any more.
            return Ok(Some(Opening { at, outline: l.outline.clone() }.straight()));
        }
        let o = Opening { at, outline: straight_corners(&p) }.moved(&invert_affine(&r.frame)?);
        let on = on_wall(w, r, &if i == 1 { o } else { o.turned() })?;
        return Ok(on.filter(large_enough).map(|on| if i == 1 { on.outline } else { on.outline.iter().rev().map(|q| [-q[0], q[1]]).collect() }));
    }
    Ok(None)
}

fn large_enough(on: &OnWall) -> bool {
    let [lo, hi] = box2(&on.outline);
    hi[0] - lo[0] >= LEAST_FT && hi[1] - lo[1] >= LEAST_FT
}

/// Whether two outlines have the same corners within `by` feet, wherever each begins.
fn same(a: &[Vec2], b: &[Vec2], by: f64) -> bool {
    let n = a.len();
    n == b.len() && (0..n).any(|k| (0..n).all(|i| hypot2(a[i][0] - b[(i + k) % n][0], a[i][1] - b[(i + k) % n][1]) <= by))
}

/// Whether two outlines cover the same, whatever corners they have on their straight sides.
fn covers_same(a: &[Vec2], b: &[Vec2]) -> bool {
    let ([a0, a1], [b0, b1]) = (box2(a), box2(b));
    let near = |p: Vec2, q: Vec2| (p[0] - q[0]).abs() <= SAME_FT && (p[1] - q[1]).abs() <= SAME_FT;
    near(a0, b0) && near(a1, b1) && (area_twice(a) - area_twice(b)).abs() <= 4.0 * SAME_FT * (a1[0] - a0[0] + a1[1] - a0[1])
}

/// Marks a link whose outline is a hallway's whole end, and takes the mark off one whose outline isn't.
pub(super) fn mark_open(w: &mut Work, key: &Text) -> Result<(), SohError> {
    let l = w.link(key)?;
    let now = if l.kind == RoomLinkKind::Opening { open_outline(w, &l)? } else { None };
    let on = now.filter(|now| covers_same(&Opening { at: identity(), outline: l.outline.clone() }.straight(), now));
    if on.is_none() && !is_open(&l) {
        return Ok(());
    }
    let mut next = with_open((*l).clone(), on.is_some());
    if let Some(now) = on {
        next.outline = straight_corners(&now);
    }
    w.set_link(key, next);
    Ok(())
}

/// Gives an open end the outline it has now that its rooms may have another shape. One that came apart keeps what it had.
pub(super) fn follow_open(w: &mut Work, key: &Text) -> Result<(), SohError> {
    // What moved by less than this is only rounding.
    const MOVED_FT: f64 = 2e-3;
    let l = w.link(key)?;
    if !is_open(&l) {
        return Ok(());
    }
    let Some(now) = open_outline(w, &l)? else { return Ok(()) };
    if same(&Opening { at: identity(), outline: l.outline.clone() }.straight(), &now, MOVED_FT) {
        return Ok(());
    }
    // A hole in a hull or a model closes as it was cut.
    heal_cuts(w, key)?;
    w.set_link(key, RoomLink { outline: straight_corners(&now), ..(*w.link(key)?).clone() });
    Ok(())
}

/// The outline of a door in an opening, in the link's frame: as large as their own door, or a plain one's size, on the middle of its sill and within it.
pub(super) fn door_in(w: &Work, l: &Arc<RoomLink>, door: Option<PartId>) -> Result<Outline, SohError> {
    let j = joint_of(w, l)?;
    let [lo, hi] = box2(&j.place.outline);
    let (wide, high) = (hi[0] - lo[0], hi[1] - lo[1]);
    let mut size = [DOOR_WIDTH_FT * super::players::size(w.companion()), DOOR_HEIGHT_FT * super::players::largest(w.companion())];
    if let Some(p) = door.and_then(|id| w.design().parts.held(id)) {
        let inv = invert_affine(&j.place.frame)?;
        let at: Vec<Vec2> = p.meshes().flat_map(|m| m.shape.pos.view().iter().map(|q| apply_point(&inv, q)).collect::<Vec<_>>()).map(|q| [q[0], q[1]]).collect();
        let [a, b] = box2(&at);
        if b[0] - a[0] > 0.1 && b[1] - a[1] > 0.1 {
            size = [b[0] - a[0], b[1] - a[1]];
        }
    }
    let size = [size[0].min(wide * if door.is_some() { 1.0 } else { 0.8 }), size[1].min(high)];
    let foot = [(lo[0] + hi[0]) / 2.0, if j.place.level { (lo[1] + hi[1] - size[1]) / 2.0 } else { lo[1] }];
    let back = multiply(&invert_affine(&j.at)?, &j.place.frame);
    let mut corners = vec![];
    // Smaller, and up off the sill, until it is within an outline that isn't upright.
    'sizes: for k in 0..18 {
        let s = 1.0 - 0.05 * f64::from(k);
        for up in 0..20 {
            corners = upright(size[0] * s, size[1] * s);
            let lift = (high - size[1] * s) * f64::from(up) / 20.0;
            corners.iter_mut().for_each(|c| c.at = [c.at[0] + foot[0], c.at[1] + foot[1] + lift]);
            // A hair in from its corners, which may be on the outline itself.
            let mid = [foot[0], foot[1] + lift + size[1] * s / 2.0];
            if corners.iter().all(|c| inside2(&[c.at[0] + (mid[0] - c.at[0]) * 0.01, c.at[1] + (mid[1] - c.at[1]) * 0.01], &j.place.outline)) {
                break 'sizes;
            }
            if j.place.level {
                break;
            }
        }
    }
    for c in &mut corners {
        let p = apply_point(&back, &[c.at[0], c.at[1], 0.0]);
        c.at = [p[0], p[1]];
    }
    if size_of(&corners).iter().any(|x| *x < 0.1) {
        return refuse("the opening is too small for a door");
    }
    Ok(Outline(corners))
}

// ------------------------------------------------------------------ what a hallway meets

/// The room a hallway's end meets, by its key, and how far the end has to be drawn back for all of it to be before the wall.
pub(super) struct Meets {
    pub room: Text,
    pub back: f64,
}

/// The room whose wall an end of a hallway lies on: of several the one whose wall is nearest its middle, and at one distance a platform before the room it stands in, whose wall is behind it. `but`: the hallway itself, when it is in the ship already; `only`: the one it was found to meet before.
pub(super) fn meets(w: &Work, but: Option<&Text>, run: &Run, frame: &Mat4, end: RunEnd, only: Option<&Text>) -> Result<Option<Meets>, SohError> {
    let at = multiply(frame, &door_at(run, end)?);
    let outline = end_outline(run, end)?;
    let middle = Opening { at, outline: outline.0.clone() }.middle();
    let mut best: Option<(f64, Meets)> = None;
    let e = w.rooms();
    let nearer = |far: f64, k: &Text, b: &(f64, Meets)| {
        const ONE_PLACE_FT: f64 = 0.1;
        let stands_in = |a: &Text, b: &Text| host_of(&e, a).as_ref() == Some(b);
        match (far - b.0).abs() <= ONE_PLACE_FT {
            true if stands_in(k, &b.1.room) => true,
            true if stands_in(&b.1.room, k) => false,
            _ => far < b.0 - 1e-6,
        }
    };
    for (k, r) in e.rooms.iter().filter(|(k, _)| Some(*k) != but && only.is_none_or(|o| o == *k)) {
        if !room_bounds(Some(w.design()), r).is_some_and(|b| [middle, col(&at, 3)].iter().any(|p| holds(&grown(&b, MEETS_FT), p))) {
            continue;
        }
        let to_room = invert_affine(&r.frame)?;
        // The unseen walls of a platform go up to the top of its room: a hallway far over its floor, or under it, comes to the room.
        if only.is_none() && platform_of(r).is_some() && apply_point(&to_room, &col(&at, 3))[2].abs() > AT_FLOOR_FT {
            continue;
        }
        let o = Opening { at: multiply(&to_room, &at), outline: outline.0.clone() };
        let Some(on) = on_wall(w, r, &o)?.filter(large_enough) else { continue };
        let far = on.middle.abs();
        if far <= MEETS_FT && best.as_ref().is_none_or(|b| nearer(far, k, b)) {
            best = Some((far, Meets { room: k.clone(), back: (-on.low).max(0.0) }));
        }
    }
    Ok(best.map(|b| b.1))
}

/// A run with one end drawn back by some feet along its way there, as far as its last leg allows: an end that comes at a slant would stand out into the room by one of its sides.
pub(super) fn drawn_back(run: &Run, end: RunEnd, by: f64) -> Run {
    let n = run.legs.len();
    let at_end = end == RunEnd::End;
    let i = if at_end { n.saturating_sub(1) } else { 0 };
    let Some(l) = run.legs.get(i).filter(|_| !run.closed) else { return run.clone() };
    let a = if i == 0 { run.start } else { run.legs[i - 1].to };
    let bend = 4.0 * atan(l.bulge.unwrap_or(0.0));
    let chord = hypot2(l.to[0] - a[0], l.to[1] - a[1]);
    // A leg that leans has its ends in its doors' planes already.
    if l.facing.is_some() || by < 1e-3 {
        return run.clone();
    }
    let radius = if bend == 0.0 { 0.0 } else { chord / (2.0 * sin(bend.abs() / 2.0)) };
    // The end's plane stands upright unless the leg is steep, and then the way is the leg's own.
    let rise = l.to[2] - a[2];
    let flat = if bend == 0.0 { chord } else { radius * bend.abs() };
    let whole = if rise.abs() > 0.87 * hypot2(flat, rise) || run.down.is_some() { hypot2(flat, rise) } else { flat };
    let left = (whole - by).max(super::runs::LEAST_LEG_FT).min(whole);
    let share = left / whole.max(1e-9);
    let t = if at_end { share } else { 1.0 - share };
    let p = if bend == 0.0 {
        lerp(&a, &l.to, t)
    } else {
        // Round the bend's middle, which lies to the left of the chord for a bend to the left under half a turn.
        let h = radius * cos(bend.abs() / 2.0) * bend.signum();
        let round = [(a[0] + l.to[0]) / 2.0 - (l.to[1] - a[1]) / chord * h, (a[1] + l.to[1]) / 2.0 + (l.to[0] - a[0]) / chord * h];
        let (c, s, d) = (cos(bend * t), sin(bend * t), [a[0] - round[0], a[1] - round[1]]);
        [round[0] + d[0] * c - d[1] * s, round[1] + d[0] * s + d[1] * c, a[2] + rise * t]
    };
    let mut out = run.clone();
    if at_end {
        out.legs[i].to = p;
    } else {
        out.start = p;
    }
    if bend != 0.0 {
        out.legs[i] = Leg { bulge: Some(tan(bend * share / 4.0)), ..out.legs[i].clone() };
    }
    out
}

/// An open end between a room and a hallway, `at` its place in the ship with +z into the room.
pub(super) fn open_joint(w: &mut Work, room: &Text, hallway: &Text, end: RunEnd, at: &Mat4) -> Result<Text, SohError> {
    let r = w.room(hallway)?;
    let Space::Run(run) = &r.seen else { return refuse(format!("{} is not a hallway", r.name)) };
    let outline = whole_end(run, &r.frame, end, at)?.map_or_else(|| upright(run.width, run.height), |p| straight_corners(&p));
    let spec = LinkSpec { kind: JointKind::Opening, from: RoomRef::Key(room.clone()), to: Side::Room(RoomRef::Key(hallway.clone())), at: *at, outline: Outline(outline), door: None, crew: None, outer: None, hold: None };
    add_open(w, &spec)
}
