// SPDX-License-Identifier: MIT
//! What is joined follows: when rooms move, each corridor leaving them stretches by one hop, or stays and is
//! marked as a gap. The room at its far end never moves and no second corridor changes. A plan first, from the record at the
//! start and the whole moves, so the app can show it during a drag; then `follow` carries it out.
//!
//! Prior art: connectors in diagram editors, Vectorworks' connected walls (prior art §1). No solver.
//!
//! How the ends of a link stand to each other is never assumed: it is read from the record at the start, where a joint that isn't a gap
//! has both ends at one place, so the same relation is asked for after the move.

use super::contents::{is_joint, reference_point, room_contents, RoomSpace};
use super::extent::{grown, holds, room_bounds};
use super::lifts::follow_stops;
use super::links::{gap_words, refresh_gap};
use super::make::Remake;
use super::runs::{leg_place, run_length, run_place, short_leg, stretch_run, RunEnd, RunPlace, ShortLeg};
use super::shape::carry_shells;
use super::uses::follow_uses;
use super::work::Work;
use crate::build::path_frames::col;
use crate::build::room_owned::{owned_states, OwnedState};
use crate::build::rooms::list_mesh;
use crate::companion::drop::link_part_ids;
use crate::companion::room_look::with_key;
use crate::companion::rooms::{read_corners, squared};
use crate::companion::rooms_write::corners_value;
use crate::companion::{Companion, Corner, Gap, GapReason, LinkEnd, LinkOn, OwnedJob, RoomLink, RoomLinkKind, RoomRecord, RoomsEntry, Run, Space, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::HULL;
use crate::format::parts::PartId;
use crate::geometry::walls::{skin_of_faces, skin_segment_hits};
use crate::model::commands::no_scale;
use crate::model::edit::State;
use crate::model::mat4::{apply_point, determinant3, identity, invert_affine, multiply, Mat4};
use crate::vec3::{add_scaled, distance, dot, Vec3};
use crate::wire::Value;
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

named! {
    /// What is offered for a gap that is a matter of height.
    pub enum Offer { Slope = "slope", Stairs = "stairs", Ladder = "ladder", Lift = "lift" }
}

/// A corridor that stretches.
#[derive(Clone)]
pub struct Stretch {
    pub room: Text,
    pub run: Run,
}

/// A link that can't follow: the first reason that holds, in GapReason's order.
#[derive(Clone)]
pub struct LinkGap {
    pub link: Text,
    pub gap: Gap,
    pub offers: Vec<Offer>,
}

/// An end of a link that has another place than its room's move gives it.
#[derive(Clone)]
pub struct EndMoved {
    pub link: Text,
    pub end: usize,
    pub now: LinkEnd,
}

#[derive(Clone, Default)]
pub struct FollowPlan {
    pub stretches: Vec<Stretch>,
    pub gaps: Vec<LinkGap>,
    /// Links that close again, gaps before.
    pub closes: Vec<Text>,
    /// Drydock's own stairs and ladders between moved floors, built again (steps.rs).
    pub steps: Vec<Text>,
    /// Lifts with some of their stops' rooms moved (lifts.rs `follow_stops`).
    pub lifts: Vec<Text>,
    pub ends: Vec<EndMoved>,
    /// Parts that go with an end of a corridor: its door, and what stands within its width of that end.
    pub carried: Vec<(PartId, Mat4)>,
}

/// What moves: whole rooms, and single ends of links whose wall was moved. All in the ship.
#[derive(Clone, Default)]
pub struct Shift {
    pub rooms: Vec<(Text, Mat4)>,
    pub ends: Vec<(Text, usize, Mat4)>,
}

/// Two places are one within this, in feet and in the cosine of the angle between their axes.
const SAME_PLACE_FT: f64 = 0.005;
const SAME_WAY: f64 = 1.0 - 1e-6;
/// How near a corridor's ends its way isn't tested: the doors there are in the rooms it joins.
const AT_DOOR_FT: f64 = 1.5;

/// What follows when these rooms move, each by its matrix. `c` is the companion at the start. Links wholly among the moved rooms
/// move whole; every gap on a moved room is tried again.
pub fn plan_follow(d: &Arc<Design>, c: &Arc<Companion>, moves: &[(Text, Mat4)]) -> Result<FollowPlan, SohError> {
    plan_shift(d, c, &Shift { rooms: moves.to_vec(), ..Shift::default() })
}

/// One end of a link at the start and after.
struct End<'a> {
    room: &'a Text,
    r: &'a Arc<RoomRecord>,
    at: Mat4,
    on: Option<&'a LinkOn>,
    /// What it moves by, in the ship: its room's move or its own.
    by: Option<Mat4>,
    /// Its room's.
    room_by: Option<Mat4>,
}

impl End<'_> {
    fn before(&self) -> Mat4 {
        multiply(&self.r.frame, &self.at)
    }

    fn after(&self) -> Mat4 {
        self.by.map_or_else(|| self.before(), |m| multiply(&m, &self.before()))
    }

    fn frame_after(&self) -> Mat4 {
        self.room_by.map_or(self.r.frame, |m| multiply(&m, &self.r.frame))
    }

    fn run(&self) -> Option<&Run> {
        match &self.r.seen {
            Space::Run(run) if self.r.corridor => Some(run),
            _ => None,
        }
    }
}

/// `plan_follow` for ends moved by themselves as well.
pub fn plan_shift(d: &Arc<Design>, c: &Arc<Companion>, shift: &Shift) -> Result<FollowPlan, SohError> {
    let mut out = FollowPlan::default();
    let Some(e) = c.rooms.as_ref() else { return Ok(out) };
    let room_by = |k: &Text| shift.rooms.iter().find(|(x, _)| x == k).map(|(_, m)| *m);
    let mut runs: BTreeMap<String, (Text, Run)> = BTreeMap::new();
    for (key, l) in e.links.iter() {
        let own = |i: usize| shift.ends.iter().find(|(k, j, _)| k == key && *j == i).map(|(.., m)| *m);
        let moved = |i: usize, x: &LinkEnd| matches!(x, LinkEnd::Room { room, .. } if room_by(room).is_some()) || own(i).is_some();
        if !l.ends.iter().enumerate().any(|(i, x)| moved(i, x)) {
            continue;
        }
        let gone = l.ends.iter().any(|x| matches!(x, LinkEnd::Room { room, .. } if e.rooms.get(room).is_none()));
        let at = place_after(e, l, shift, key);
        let gap = |why: GapReason| LinkGap { link: key.clone(), gap: Gap { why, at }, offers: if why == GapReason::Height { Offer::ALL.to_vec() } else { vec![] } };
        if gone {
            out.gaps.push(gap(GapReason::FarEndGone));
            continue;
        }
        let ends: Vec<End> = l
            .ends
            .iter()
            .enumerate()
            .filter_map(|(i, x)| match x {
                LinkEnd::Room { room, at, on } => Some(End { room, r: e.rooms.get(room)?, at: *at, on: on.as_ref(), by: own(i).or_else(|| room_by(room)), room_by: room_by(room) }),
                LinkEnd::Outside { .. } => None,
            })
            .collect();
        for (i, m) in shift.ends.iter().filter(|x| x.0 == *key).map(|x| (x.1, x.2)) {
            if let Some(LinkEnd::Room { room, at, on }) = l.ends.get(i) {
                let (Some(r), rb) = (e.rooms.get(room), room_by(room)) else { continue };
                let frame = rb.map_or(r.frame, |b| multiply(&b, &r.frame));
                out.ends.push(EndMoved { link: key.clone(), end: i, now: LinkEnd::Room { room: room.clone(), at: multiply(&invert_affine(&frame)?, &multiply(&m, &multiply(&r.frame, at))), on: on.clone() } });
            }
        }
        let whole = ends.windows(2).all(|w| w[0].by == w[1].by);
        match l.kind {
            RoomLinkKind::Lift => {
                if !whole {
                    out.lifts.push(key.clone());
                }
                continue;
            }
            RoomLinkKind::Ladder | RoomLinkKind::Stairs | RoomLinkKind::Slope => {
                if !whole || l.gap.is_some() {
                    out.steps.push(key.clone());
                }
                continue;
            }
            _ => {}
        }
        let [a, b] = &ends[..] else {
            // A joint with the outside, or a marked entrance: it goes with its room, and is only tried again. One whose other room was
            // deleted has nothing to be tried with (make.rs RemoveRoom leaves its place as an outside end).
            match &l.gap {
                Some(g) if g.why == GapReason::FarEndGone => out.gaps.push(gap(GapReason::FarEndGone)),
                Some(_) => out.closes.push(key.clone()),
                None => {}
            }
            continue;
        };
        let rel = joined_as(l, a, b)?;
        if let Some(rel) = &rel {
            if same_place(&multiply(&a.after(), rel), &b.after()) {
                if l.gap.is_some() {
                    out.closes.push(key.clone());
                }
                continue;
            }
        } else if whole {
            // Apart before, and moved as they were.
            out.gaps.push(LinkGap { gap: Gap { why: l.gap.map_or(GapReason::NotACorridor, |g| g.why), at }, ..gap(GapReason::NotACorridor) });
            continue;
        }
        // The corridor that takes the difference up: one that stays, else one that moved another way (a ring's rooms each do).
        let pick = |stays: bool| [(b, a, false), (a, b, true)].into_iter().find(|(x, y, _)| y.by.is_some() && x.by.is_none() == stays && x.run().is_some_and(|r| !r.closed));
        let Some((x, y, flipped)) = pick(true).or_else(|| pick(false)) else {
            out.gaps.push(gap(GapReason::NotACorridor));
            continue;
        };
        let end_index = l.ends.iter().position(|q| matches!(q, LinkEnd::Room { room, at, .. } if room == x.room && *at == x.at)).unwrap_or(0);
        let kept = runs.get(&x.room.to_string()).map(|(_, r)| r.clone()).or_else(|| x.run().cloned());
        let (Some(was), Some(now)) = (x.run(), kept) else { continue };
        let Some(end) = end_of(was, &x.at, x.on)? else {
            out.gaps.push(gap(GapReason::NotACorridor));
            continue;
        };
        if shape_edited(d, c, x.room)? {
            out.gaps.push(gap(GapReason::Edited));
            continue;
        }
        // Where its end has to be now, in its own frame, and by how much that differs.
        let rel = rel.unwrap_or_else(|| across(&a.after(), &b.after()));
        let wanted = if flipped { multiply(&y.after(), &invert_affine(&rel)?) } else { multiply(&y.after(), &rel) };
        let frame = x.frame_after();
        let place = multiply(&invert_affine(&frame)?, &wanted);
        let by = multiply(&place, &invert_affine(&x.at)?);
        let next = match stretch_run(&now, end, &by) {
            Ok(run) => run,
            Err(why) => {
                out.gaps.push(gap(why));
                continue;
            }
        };
        if let Some(why) = in_the_way(d, e, shift, x.room, &frame, was, &next, &[x.room, y.room])? {
            out.gaps.push(gap(why));
            continue;
        }
        runs.insert(x.room.to_string(), (x.room.clone(), next));
        out.ends.push(EndMoved { link: key.clone(), end: end_index, now: LinkEnd::Room { room: x.room.clone(), at: place, on: x.on.cloned() } });
        if l.gap.is_some() {
            out.closes.push(key.clone());
        }
        // The end's own move in the ship, and what goes with it.
        let ship = multiply(&multiply(&frame, &by), &invert_affine(&x.r.frame)?);
        out.carried.extend(link_part_ids(l).map(|id| (id, ship)));
        let foot = run_place(was, if end == RunEnd::Start { 0.0 } else { run_length(was) })?;
        let foot = apply_point(&x.r.frame, &col(&foot.frame, 3));
        for id in room_contents(d, c, x.room)?.into_iter().map(|b| b.part).filter(|id| !x.r.parts.iter().any(|p| p.part == Some(*id))) {
            let near = d.parts.held(id).and_then(|p| reference_point(d, p).ok().flatten()).is_some_and(|q| distance(&q, &foot) <= was.width.max(was.height));
            if near && within_width(&x.r.frame, was, end, d, id)? {
                out.carried.push((id, ship));
            }
        }
    }
    for (k, run) in runs.into_values() {
        side_doors(e, shift, &k, &run, &mut out)?;
        out.stretches.push(Stretch { room: k, run });
    }
    let mut seen = HashSet::new();
    out.carried.retain(|(id, _)| seen.insert(*id));
    Ok(out)
}

/// Where a link's mark is after the move: at its first end.
fn place_after(e: &RoomsEntry, l: &RoomLink, shift: &Shift, key: &Text) -> Vec3 {
    let Some(first) = l.ends.first() else { return [0.0; 3] };
    match first {
        LinkEnd::Outside { at } => col(at, 3),
        LinkEnd::Room { room, at, .. } => {
            let here = multiply(&e.rooms.get(room).map_or_else(identity, |r| r.frame), at);
            let by = shift.ends.iter().find(|(k, i, _)| k == key && *i == 0).map(|x| x.2).or_else(|| shift.rooms.iter().find(|(k, _)| k == room).map(|x| x.1));
            by.map_or(col(&here, 3), |m| apply_point(&m, &col(&here, 3)))
        }
    }
}

/// How the second end's place stands to the first's while they are joined: None when they are apart.
fn joined_as(l: &RoomLink, a: &End, b: &End) -> Result<Option<Mat4>, SohError> {
    let (p, q) = (a.before(), b.before());
    let rel = multiply(&invert_affine(&p)?, &q);
    if l.gap.is_none() {
        return Ok(Some(rel));
    }
    // A gap: the record can't tell, so the two places count as joined when they are one, facing the same way or each other.
    let turned = across(&a.after(), &b.after());
    Ok(same_place(&multiply(&a.after(), &turned), &b.after()).then_some(turned))
}

/// No turn, or half a turn about the upright when the two places face each other.
fn across(p: &Mat4, q: &Mat4) -> Mat4 {
    if dot(&col(p, 2), &col(q, 2)) >= 0.0 {
        identity()
    } else if dot(&col(p, 1), &col(q, 1)) >= 0.0 {
        [-1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0]
    }
}

fn same_place(p: &Mat4, q: &Mat4) -> bool {
    distance(&col(p, 3), &col(q, 3)) <= SAME_PLACE_FT && [0, 2].iter().all(|k| dot(&col(p, *k), &col(q, *k)) >= SAME_WAY)
}

/// The end of a run a link is at: None for a side door, and on a closed run.
pub fn end_of(run: &Run, at: &Mat4, on: Option<&LinkOn>) -> Result<Option<RunEnd>, SohError> {
    if run.closed || run.legs.is_empty() {
        return Ok(None);
    }
    let (first, last) = (run_place(run, 0.0)?, run_place(run, run_length(run))?);
    let reach = run.width.max(run.height);
    let way = |p: &RunPlace| {
        // Square to the way there, within the section, and at the end of it.
        let d = distance(&col(&p.frame, 3), &col(at, 3));
        let ahead = dot(&crate::vec3::sub(&col(at, 3), &col(&p.frame, 3)), &col(&p.frame, 0)).abs();
        (dot(&col(&p.frame, 0), &col(at, 2)).abs() > 0.7 && ahead <= 1.0 && d <= reach).then_some(d)
    };
    if on.and_then(|o| o.t).is_some_and(|t| t > 1e-9 && t < 1.0 - 1e-9) {
        return Ok(None);
    }
    Ok(match (way(&first), way(&last)) {
        (Some(a), Some(b)) => Some(if a <= b { RunEnd::Start } else { RunEnd::End }),
        (Some(_), None) => Some(RunEnd::Start),
        (None, Some(_)) => Some(RunEnd::End),
        (None, None) => None,
    })
}

/// Whether the user changed the corridor's walked space or its surfaces by hand: it can't stretch then. Paint is no change of shape.
fn shape_edited(d: &Arc<Design>, c: &Arc<Companion>, key: &Text) -> Result<bool, SohError> {
    let shapes = |j: OwnedJob| matches!(j, OwnedJob::Walked | OwnedJob::Surfaces);
    Ok(owned_states(d, c, &key.to_string())?.iter().any(|s| shapes(s.job) && matches!(s.state, OwnedState::Edited | OwnedState::NotMadeHere)))
}

/// Whether a part stands within the corridor's width of an end, along its way.
fn within_width(frame: &Mat4, run: &Run, end: RunEnd, d: &Arc<Design>, id: PartId) -> Result<bool, SohError> {
    let Some(q) = d.parts.held(id).map(|p| reference_point(d, p)).transpose()?.flatten() else { return Ok(false) };
    let q = apply_point(&invert_affine(frame)?, &q);
    let place = run_place(run, if end == RunEnd::Start { 0.0 } else { run_length(run) })?;
    Ok(dot(&crate::vec3::sub(&q, &col(&place.frame, 3)), &col(&place.frame, 0)).abs() <= run.width)
}

/// What a stretched corridor runs into that it didn't before: another room's space, or the hull's skin.
#[allow(clippy::too_many_arguments)]
fn in_the_way(d: &Arc<Design>, e: &RoomsEntry, shift: &Shift, key: &Text, frame: &Mat4, was: &Run, now: &Run, ends: &[&Text]) -> Result<Option<GapReason>, SohError> {
    let old_frame = e.rooms.get(key).map_or(*frame, |r| r.frame);
    let (old, new) = (middle_line(was, &old_frame)?, middle_line(now, frame)?);
    let Some(b) = crate::vec3::box_of(new.iter().map(|x| &x.1)) else { return Ok(None) };
    let long = run_length(now);
    // A room at its other end or beside it is only touched there, and which side of its wall that is is a matter of rounding.
    let beside: HashSet<&Text> = e.links.values().map(|l| l.ends.iter().filter_map(|x| if let LinkEnd::Room { room, .. } = x { Some(room) } else { None }).collect::<Vec<_>>()).filter(|l| l.contains(&key)).flatten().collect();
    for (k, r) in e.rooms.iter().filter(|(k, _)| *k != key) {
        let by = shift.rooms.iter().find(|(x, _)| x == k).map(|x| x.1);
        let back = by.map(|m| invert_affine(&m)).transpose()?;
        let here = |p: &Vec3| back.as_ref().map_or(*p, |m| apply_point(m, p));
        let Some(rb) = room_bounds(Some(d), r) else { continue };
        if by.is_none() && !super::extent::meets(&rb, &grown(&b, 0.1)) || by.is_some() && !new.iter().any(|x| holds(&rb, &here(&x.1))) {
            continue;
        }
        let space = RoomSpace::new(d, r)?;
        let joined = ends.contains(&k) || beside.contains(k);
        let hits = |l: &[(f64, Vec3)], long: f64, moved: bool| l.iter().any(|(s, p)| (!joined || *s > AT_DOOR_FT && *s < long - AT_DOOR_FT) && space.holds(&if moved { here(p) } else { *p }));
        if hits(&new, long, true) && !hits(&old, run_length(was), false) {
            return Ok(Some(GapReason::ThroughRoom));
        }
    }
    let pierces = |l: &[(f64, Vec3)]| {
        d.parts.index().of_type(HULL).iter().filter_map(|i| d.parts.get(*i as usize)).filter_map(|p| skin_of_faces(list_mesh(p)?)).any(|skin| {
            let mut hit = false;
            // Each a little past the next point, so that a skin right at one isn't missed between two.
            l.windows(2).for_each(|w| skin_segment_hits(&skin, &w[0].1, &crate::vec3::lerp(&w[0].1, &w[1].1, 1.01), true, |_, _| hit = true));
            hit
        })
    };
    Ok((pierces(&new) && !pierces(&old)).then_some(GapReason::ThroughHull))
}

/// The line down the middle of a run, a point a foot, in the ship, with how far along each is.
fn middle_line(run: &Run, frame: &Mat4) -> Result<Vec<(f64, Vec3)>, SohError> {
    let long = run_length(run);
    let n = long.ceil().clamp(1.0, 4096.0);
    (0..=n as usize)
        .map(|i| {
            let s = long * i as f64 / n;
            let p = run_place(run, s)?;
            Ok((s, apply_point(frame, &add_scaled(&col(&p.frame, 3), &col(&p.frame, 2), run.height / 2.0))))
        })
        .collect()
}

/// The doors in the sides of a corridor that stretched. A side room doesn't move, so a door stays where it is while its leg still runs
/// past it, at another share of it; where the leg went away from it, the door keeps its place on its leg and the side is a gap.
pub(super) fn side_doors(e: &RoomsEntry, shift: &Shift, key: &Text, now: &Run, out: &mut FollowPlan) -> Result<(), SohError> {
    let Some(r) = e.rooms.get(key) else { return Ok(()) };
    let Space::Run(was) = &r.seen else { return Ok(()) };
    for (link, l) in e.links.iter() {
        for (i, x) in l.ends.iter().enumerate() {
            let LinkEnd::Room { room, at, on: Some(on) } = x else { continue };
            let (Some(leg), Some(t)) = (&on.leg, on.t) else { continue };
            if room != key || out.ends.iter().any(|m| m.link == *link && m.end == i) || end_of(was, at, Some(on))?.is_some() {
                continue;
            }
            let old = leg_place(was, leg, t)?.frame;
            let from_leg = multiply(&invert_affine(&old)?, at);
            let share = nearest_share(now, leg, &col(&old, 3))?;
            let there = multiply(&leg_place(now, leg, share)?.frame, &from_leg);
            // A room that moves too is only held to its own place.
            if same_place(&there, at) {
                if (share - t).abs() > 1e-12 {
                    out.ends.push(EndMoved { link: link.clone(), end: i, now: LinkEnd::Room { room: room.clone(), at: *at, on: Some(LinkOn { t: Some(share), ..on.clone() }) } });
                }
                continue;
            }
            let there = multiply(&leg_place(now, leg, t)?.frame, &from_leg);
            out.ends.push(EndMoved { link: link.clone(), end: i, now: LinkEnd::Room { room: room.clone(), at: there, on: Some(on.clone()) } });
            let by = shift.rooms.iter().find(|(k, _)| k == key).map_or_else(identity, |x| x.1);
            let frame = multiply(&by, &r.frame);
            if i == 0 {
                let ship = multiply(&multiply(&multiply(&frame, &there), &invert_affine(at)?), &invert_affine(&r.frame)?);
                out.carried.extend(link_part_ids(l).map(|id| (id, ship)));
            }
            if l.ends.len() > 1 && is_joint(l) && !out.gaps.iter().any(|g| g.link == *link) {
                out.closes.retain(|k| k != link);
                out.gaps.push(LinkGap { link: link.clone(), gap: Gap { why: GapReason::NotACorridor, at: apply_point(&frame, &col(&there, 3)) }, offers: vec![] });
            }
        }
    }
    Ok(())
}

/// The share of a leg nearest a place on its center line.
pub(super) fn nearest_share(run: &Run, leg: &Text, p: &Vec3) -> Result<f64, SohError> {
    share_by(run, leg, &|q| distance(q, p))
}

/// The share of a leg where its center line is the least off, as `far` tells it.
pub(super) fn share_by(run: &Run, leg: &Text, far: &dyn Fn(&Vec3) -> f64) -> Result<f64, SohError> {
    let off = |t: f64| leg_place(run, leg, t).map(|x| far(&col(&x.frame, 3)));
    let (mut best, mut least) = (0.0, f64::INFINITY);
    for i in 0..=32 {
        let t = f64::from(i) / 32.0;
        let o = off(t)?;
        if o < least {
            (best, least) = (t, o);
        }
    }
    let (mut lo, mut hi) = ((best - 1.0 / 32.0).max(0.0), (best + 1.0 / 32.0).min(1.0));
    for _ in 0..60 {
        let (a, b) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
        if off(a)? <= off(b)? {
            hi = b;
        } else {
            lo = a;
        }
    }
    Ok((lo + hi) / 2.0)
}

/// Carries a plan out: the corridors' records, what stands in them near an end, the links' ends and gaps, and gives the rooms and links
/// whose parts are to be made again. `start` is the state before anything moved, and `moved` the parts that have moved since: the rooms'
/// own, by `shift`. The records of what moved are put right from the start's, never from what the parts' own following made of them.
pub fn follow(w: &mut Work, start: &State, shift: &Shift, moved: &HashSet<PartId>, plan: &FollowPlan) -> Result<Remake, SohError> {
    let e = start.companion().rooms.clone().unwrap_or_default();
    let mut groups: Vec<(Mat4, Vec<PartId>)> = vec![];
    for (id, m) in plan.carried.iter().filter(|(id, _)| !moved.contains(id) && w.design().parts.held(*id).is_some()) {
        match groups.iter_mut().find(|g| g.0 == *m) {
            Some(g) => g.1.push(*id),
            None => groups.push((*m, vec![*id])),
        }
    }
    for (m, ids) in &groups {
        w.move_parts(ids, m)?;
    }

    // The rooms: a room without parts, or with some the user changed, may not have gone along.
    for (k, m) in &shift.rooms {
        let (Some(was), now) = (e.rooms.get(k), w.room(k)?) else { continue };
        let frame = squared(&multiply(m, &was.frame));
        if now.frame.iter().zip(&frame).any(|(a, b)| (a - b).abs() > 1e-9) {
            w.set_room(k, RoomRecord { frame, uses: now.uses.clone(), ..(**was).clone() });
        }
    }
    for s in &plan.stretches {
        let r = w.room(&s.room)?;
        w.set_room(&s.room, RoomRecord { seen: Space::Run(s.run.clone()), ..(*r).clone() });
    }

    // The links: each end where its room took it, or where the plan has it.
    let mut links: Vec<Text> = vec![];
    for (k, l) in e.links.iter() {
        let end_by = |i: usize| shift.ends.iter().find(|(x, j, _)| x == k && *j == i).map(|x| x.2);
        let by = |x: &LinkEnd| if let LinkEnd::Room { room, .. } = x { shift.rooms.iter().find(|(r, _)| r == room).map(|x| x.1) } else { None };
        let touched = l.ends.iter().any(|x| by(x).is_some()) || (0..l.ends.len()).any(|i| end_by(i).is_some()) || plan.ends.iter().any(|x| x.link == *k) || plan.gaps.iter().any(|g| g.link == *k);
        if !touched {
            // One of its parts may have been carried off with a room it isn't joined to: its record follows the parts, as it does anywhere.
            continue;
        }
        let with = l.ends.iter().find_map(by).or_else(|| (0..l.ends.len()).find_map(end_by));
        let ends = l
            .ends
            .iter()
            .enumerate()
            .map(|(i, x)| match (plan.ends.iter().find(|m| m.link == *k && m.end == i), x, with) {
                (Some(m), ..) => m.now.clone(),
                (None, LinkEnd::Outside { at }, Some(m)) => LinkEnd::Outside { at: squared(&multiply(&m, at)) },
                _ => x.clone(),
            })
            .collect();
        let gap = match plan.gaps.iter().find(|g| g.link == *k) {
            Some(g) => Some(g.gap),
            None if plan.closes.contains(k) || plan.steps.contains(k) => None,
            None => l.gap.map(|g| Gap { at: with.map_or(g.at, |m| apply_point(&m, &g.at)), ..g }),
        };
        w.set_link(k, RoomLink { ends, gap, ..(**l).clone() });
        if !l.planned {
            links.push(k.clone());
        }
    }
    for (k, _) in shift.rooms.iter() {
        if let (Some(was), now) = (e.rooms.get(k), w.room(k)?) {
            // Not a room one of whose galleries stayed: its shells are others now.
            if was.seen == now.seen && was.walked == now.walked {
                carry_shells(was, &now);
            }
        }
    }

    // A joint that meets still needs a wall under it; and one whose rooms slid along each other still has one, so it stays joined where
    // its first room has it. Settled here, since the walls are made before the links are, with a hole for each joint that isn't a gap.
    for k in &links {
        let l = w.link(k)?;
        if is_joint(&l) && l.ends.len() > 1 {
            settle_step(w, k)?;
        }
    }
    for k in &plan.lifts {
        follow_stops(w, k)?;
    }
    gap_notes(w, &links, &e);

    let mut rooms: Vec<Text> = shift.rooms.iter().map(|x| x.0.clone()).chain(plan.stretches.iter().map(|s| s.room.clone())).collect();
    let moved_rooms = rooms.len();
    beside(&e, &w.rooms(), &w.design().clone(), &mut rooms);
    let quiet = rooms[moved_rooms..].to_vec();
    Ok(Remake { rooms, links, quiet, ..Remake::default() })
}

/// The key of a link's fields with what its opening was before a room was lifted along the wall it is open to: `whole`, and `now`, what of it was left. A version that doesn't know it writes
/// it back.
const STEPPED: &str = "steppedFrom";

fn with_step(l: RoomLink, whole: Option<&[Corner]>) -> RoomLink {
    let v = whole.map(|whole| {
        let mut m = crate::js::json::Map::new();
        m.insert("whole".to_owned(), corners_value(whole));
        m.insert("now".to_owned(), corners_value(&l.outline));
        Value::Obj(m)
    });
    RoomLink { extra: with_key(l.extra.clone(), STEPPED, v), ..l }
}

/// The whole of an opening of which only a step is left. None for one that somebody gave another outline since: that is what it is now.
fn stepped_from(l: &RoomLink) -> Option<Vec<Corner>> {
    let Value::Obj(m) = l.extra.as_ref()?.get(STEPPED)? else { return None };
    let read = |k: &str| read_corners(m.get(k), "a link's outline", 3).ok();
    let now = read("now")?;
    let same = now.len() == l.outline.len() && now.iter().zip(&l.outline).all(|(a, b)| (0..2).all(|i| (a.at[i] - b.at[i]).abs() < 1e-6));
    if same { read("whole") } else { None }
}

/// The same after a scale or a mirror: `corners` was done to the link's outline already.
pub(super) fn stepped_by(l: RoomLink, corners: &dyn Fn(&[Corner]) -> Vec<Corner>) -> RoomLink {
    let whole = || -> Option<Vec<Corner>> {
        let Value::Obj(m) = l.extra.as_ref()?.get(STEPPED)? else { return None };
        read_corners(m.get("whole"), "a link's outline", 3).ok()
    };
    match whole() {
        Some(whole) => with_step(l, Some(&corners(&whole))),
        None => l,
    }
}

/// Says whether a joint whose rooms moved is a gap. An opening along whose wall one of them was lifted keeps what they still have in common, as a step; it is whole again when they stand as
/// before.
fn settle_step(w: &mut Work, key: &Text) -> Result<(), SohError> {
    let l = w.link(key)?;
    let whole = stepped_from(&l);
    let mut tried = w.clone();
    if let Some(whole) = &whole {
        super::links::heal_cuts(&mut tried, key)?;
        let now = tried.link(key)?;
        tried.set_link(key, with_step(RoomLink { outline: whole.clone(), ..(*now).clone() }, None));
    }
    refresh_gap(&mut tried, key)?;
    let now = tried.link(key)?;
    if now.gap.is_some_and(|g| whole.is_some() || g.why == GapReason::NotACorridor) {
        if let Some(outline) = super::hands::along::still_open(&tried, key)? {
            let mut step = tried.clone();
            super::links::heal_cuts(&mut step, key)?;
            let from = now.outline.clone();
            step.set_link(key, with_step(RoomLink { outline, gap: None, ..(*step.link(key)?).clone() }, Some(&from)));
            refresh_gap(&mut step, key)?;
            if step.link(key)?.gap.is_none() {
                tried = step;
            }
        }
    }
    *w = tried;
    Ok(())
}

/// Adds the rooms whose walked top, hole or edge may depend on these: those cut round one of them, and those they stood by before or
/// stand by now.
pub(super) fn beside(before: &RoomsEntry, now: &RoomsEntry, d: &Design, rooms: &mut Vec<Text>) {
    let of: Vec<Text> = rooms.clone();
    let boxes: Vec<_> = of.iter().flat_map(|k| [before.rooms.get(k), now.rooms.get(k)]).flatten().filter_map(|r| room_bounds(Some(d), r)).map(|b| grown(&b, 2.0)).collect();
    for (k, r) in now.rooms.iter() {
        let near = || room_bounds(Some(d), r).is_some_and(|b| boxes.iter().any(|x| super::extent::meets(x, &b)));
        if !rooms.contains(k) && (r.inside.iter().any(|x| of.contains(x)) || near()) {
            rooms.push(k.clone());
        }
    }
}

/// Why a link's two sides aren't joined, in words, after a colon. A corridor whose leg would be too short is said with the leg and with what
/// would do; `gap_words` has the rest. Draft for the owner's text pass.
pub(super) fn gap_says(e: &RoomsEntry, l: &RoomLink, why: GapReason) -> String {
    let short = if why == GapReason::TooShort { too_short(e, l).ok().flatten() } else { None };
    if why == GapReason::NoWall && super::outer::keeps_to_hull(l) && l.gap.is_some() {
        return format!("{}, or the room has no wall under it", super::outer::NO_HULL);
    }
    let Some((name, s)) = short else { return gap_words(why).to_owned() };
    // Up, so that what is said does.
    let up = |x: f64| super::shape::long((x * 10.0 - 1e-6).ceil() / 10.0);
    let left = if s.left_ft < 0.05 { "nothing of".to_owned() } else { format!("only {} of", super::shape::long(s.left_ft)) };
    format!("{left} leg {} of {name} would be left, and it has to be {} long. Move the room back by {}, or make that leg longer first", s.leg, up(s.least_ft), up(s.least_ft - s.left_ft))
}

/// The leg of a corridor at one end of a link that is too short to reach the other end, with the corridor's name: the same question
/// `plan_shift` asks, of the record as it is now.
fn too_short(e: &RoomsEntry, l: &RoomLink) -> Result<Option<(Text, ShortLeg)>, SohError> {
    let [LinkEnd::Room { room: a, at: at_a, on: on_a }, LinkEnd::Room { room: b, at: at_b, on: on_b }] = &l.ends[..] else { return Ok(None) };
    let (Some(ra), Some(rb)) = (e.rooms.get(a), e.rooms.get(b)) else { return Ok(None) };
    let (p, q) = (multiply(&ra.frame, at_a), multiply(&rb.frame, at_b));
    let rel = across(&p, &q);
    for (r, at, on, wanted) in [(rb, at_b, on_b, multiply(&p, &rel)), (ra, at_a, on_a, multiply(&q, &invert_affine(&rel)?))] {
        let Space::Run(run) = &r.seen else { continue };
        let Some(end) = end_of(run, at, on.as_ref())?.filter(|_| r.corridor) else { continue };
        let by = multiply(&multiply(&invert_affine(&r.frame)?, &wanted), &invert_affine(at)?);
        if let Some(s) = short_leg(run, end, &by) {
            return Ok(Some((r.name.clone(), s)));
        }
    }
    Ok(None)
}

/// A sentence for each new gap. Draft for the owner's text pass.
fn gap_notes(w: &mut Work, links: &[Text], before: &RoomsEntry) {
    let e = w.rooms();
    let name = |x: &LinkEnd| match x {
        LinkEnd::Room { room, .. } => e.rooms.get(room).map_or_else(|| "a room that is gone".to_owned(), |r| r.name.to_string()),
        LinkEnd::Outside { .. } => "the outside".to_owned(),
    };
    for k in links {
        let (Some(l), was) = (e.links.get(k), before.links.get(k).and_then(|l| l.gap)) else { continue };
        if let Some(g) = l.gap.filter(|g| was.is_none_or(|x| x.why != g.why)) {
            let between = l.ends.iter().map(name).collect::<Vec<_>>().join(" and ");
            w.note(format!("The connection between {between} came apart: {}.", gap_says(&e, l, g.why)));
        }
    }
}

/// Has what is attached to the parts that moved go along (uses.rs), and adds it to them. Whether anything changed by it. Before `follow`,
/// which would carry such a part off a second time.
pub fn attached_go_along(w: &mut Work, start: &State, moved: &mut HashSet<PartId>) -> Result<bool, SohError> {
    // One of another shape than at the start counts as moved: a wall made again where a room was reshaped.
    let reshaped = |id: PartId| matches!((start.design().parts.held(id), w.design().parts.held(id)), (Some(a), Some(b)) if a.rev != b.rev);
    let hosts: Vec<PartId> = w.rooms().rooms.values().flat_map(|r| r.uses.iter().map(|u| u.to)).filter(|id| reshaped(*id)).collect();
    moved.extend(hosts);
    let uses: Vec<PartId> = w.rooms().rooms.values().flat_map(|r| r.uses.iter()).filter(|u| moved.contains(&u.to) || moved.contains(&u.part)).map(|u| u.part).collect();
    if uses.is_empty() {
        return Ok(false);
    }
    let (d, c) = (w.design().clone(), w.companion().clone());
    let mut ids: Vec<PartId> = moved.iter().copied().collect();
    ids.sort_unstable();
    follow_uses(w, start.design(), &ids)?;
    let all: Vec<PartId> = w.rooms().rooms.values().flat_map(|r| r.uses.iter().map(|u| u.part)).collect();
    let went = |id: &PartId| matches!((d.parts.held(*id), w.design().parts.held(*id)), (Some(a), Some(b)) if !Arc::ptr_eq(a, b));
    moved.extend(all.into_iter().filter(went));
    Ok(!Arc::ptr_eq(&d, w.design()) || !Arc::ptr_eq(&c, w.companion()))
}

/// For the Model tools' own move (cuts.rs `moved_with_holes`, for TransformParts and its preview): when it took every part of some rooms, the
/// corridors leaving them stretch in the same step, and the hidden parts that depend on them are made again. `w` has the parts moved
/// already, and `start` is the state before. What is attached to a moved part goes along, whatever the move was. False when nothing
/// followed: it took no room whole, or scaled or mirrored them, and nothing is attached to them, stops people at them or lights them.
pub fn after_transform(w: &mut Work, start: &State, ids: &[PartId], m: &Mat4) -> Result<bool, SohError> {
    let mut moved: HashSet<PartId> = ids.iter().copied().collect();
    // A window whose inner side is a part of its own goes whole.
    let half: Vec<PartId> = super::dim_fixes::panes(w.companion()).filter_map(|(a, b)| match (moved.contains(&a), moved.contains(&b)) {
        (true, false) => Some(b),
        (false, true) => Some(a),
        _ => None,
    }).filter(|id| w.design().parts.held(*id).is_some()).collect();
    if !half.is_empty() {
        w.move_parts(&half, m)?;
        moved.extend(&half);
    }
    let (followed, remade) = rooms_go_along(w, start, &mut moved, m)?;
    // What stops people at an object is where the object is. A barrier that was moved with it by hand goes back first, or it would count as
    // the user's own.
    let by_hand: Vec<PartId> = {
        let e = w.rooms();
        let rooms = e.rooms.iter().filter(|(k, _)| !remade.contains(k)).map(|x| x.1);
        rooms.flat_map(|r| moved.iter().flat_map(|id| super::solids::barriers_of(r, *id)).collect::<Vec<_>>()).filter(|id| ids.contains(id) && w.design().parts.held(*id).is_some()).collect()
    };
    if !by_hand.is_empty() && no_scale(m) {
        w.move_parts(&by_hand, &invert_affine(m)?)?;
    }
    let solid = super::solids::go_along(w, &moved, &remade)?;
    // A seat or a window with a light of its own takes it along.
    let lit = super::dim_fixes::go_along(w, &moved)?;
    Ok(!half.is_empty() || followed || solid || lit)
}

/// Whether something followed, and the rooms that were made again for it.
fn rooms_go_along(w: &mut Work, start: &State, moved: &mut HashSet<PartId>, m: &Mat4) -> Result<(bool, Vec<Text>), SohError> {
    let along = attached_go_along(w, start, moved)?;
    let Some(e) = start.companion().rooms.as_ref().filter(|_| no_scale(m) && determinant3(m) > 0.0) else { return Ok((along, vec![])) };
    let whole = |r: &RoomRecord| {
        let own = super::contents::own_parts(r);
        !own.is_empty() && own.iter().all(|id| moved.contains(id)) && !matches!(r.seen, Space::Hull { .. })
    };
    let m = squared(m);
    let rooms: Vec<(Text, Mat4)> = e.rooms.iter().filter(|(_, r)| whole(r)).map(|(k, _)| (k.clone(), m)).collect();
    if rooms.is_empty() {
        return Ok((along, vec![]));
    }
    let shift = Shift { rooms, ..Shift::default() };
    let plan = plan_shift(start.design(), start.companion(), &shift)?;
    let what = follow(w, start, &shift, moved, &plan)?;
    super::make::remake(w, &what)?;
    Ok((true, what.rooms))
}
