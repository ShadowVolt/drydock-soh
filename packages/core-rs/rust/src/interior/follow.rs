// SPDX-License-Identifier: MIT
//! What is joined follows: when rooms move, each corridor leaving them stretches by one hop, or stays and is
//! marked as a gap. The room at its far end never moves and no second corridor changes. A plan first, from the record at the
//! start and the whole moves, so the app can show it during a drag; then `follow` carries it out.
//!
//! Prior art: connectors in diagram editors, Vectorworks' connected walls (prior art §1). No solver.
//!
//! How the ends of a link stand to each other is never assumed: it is read from the record at the start, where a joint that isn't a gap
//! has both ends at one place, so the same relation is asked for after the move.

use super::arrange::whole_set;
use super::contents::{is_joint, own_parts, reference_point, room_contents, RoomSpace};
use super::cuts::lay_mirrored;
use super::extent::{grown, holds, is_filled, room_bounds, space_corners, turned, walked_space};
use super::lifts::follow_stops;
use super::links::{gap_words, lost_its_way, refresh_gap, rooms_of, settle_shut};
use super::make::Remake;
use super::open_ends::{lies_on, walls_round};
use super::platforms::{host_of, platform_of};
use super::moves::and_inside;
use super::openings::size_of;
use super::runs::{leg_place, run_length, run_place, short_leg, stretch_run, RunEnd, RunPlace, ShortLeg};
use super::shape::carry_shells;
use super::uses::follow_uses;
use super::work::Work;
use crate::build::path_frames::col;
use crate::build::room_owned::{owned_states, OwnedState};
use crate::build::rooms::list_mesh;
use crate::companion::drop::link_part_ids;
use crate::companion::room_look::with_key;
use crate::companion::rooms::{link_frame, link_turned_over, own_mirror, read_corners, room_turned_over, squared};
use crate::companion::rooms_write::corners_value;
use crate::companion::{Companion, Corner, Gap, GapReason, GravityArea, GravityDown, LinkEnd, LinkOn, OwnedJob, RoomLink, RoomLinkKind, RoomRecord, RoomsEntry, Run, Space, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::HULL;
use crate::format::parts::PartId;
use crate::geometry::walls::{skin_of_faces, skin_segment_hits};
use crate::model::bodies::path_ends;
use crate::model::commands::no_scale;
use crate::model::edit::State;
use crate::model::mat4::{apply_point, determinant3, identity, invert_affine, multiply, Mat4};
use crate::vec3::{add_scaled, box_of, distance, dot, mid, sub, Vec2, Vec3};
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
    Ok(plan_or_stay(&State::new(d.clone(), c.clone()), Shift { rooms: moves.to_vec(), ..Shift::default() }, None)?.1)
}

/// The plan, and the shift with what stays behind. A hallway follows a platform it opens onto as it does any room. Its mouth is in the wall of the platform's room, so where that would come out of
/// the wall, or the way there folds or runs through something, it stays as it is, and so does any other opening onto the platform: `share_mouths` gives it to the room.
fn plan_or_stay(start: &State, mut shift: Shift, went: Option<&Went>) -> Result<(Shift, FollowPlan), SohError> {
    let (d, c) = (start.design(), start.companion());
    let plan = plan_with(d, c, &shift, went)?;
    let Some(e) = c.rooms.as_ref().filter(|e| e.rooms.values().any(|r| platform_of(r).is_some())) else { return Ok((shift, plan)) };
    let w = Work::reading(start)?;
    let by = |k: &Text| shift.rooms.iter().find(|(x, _)| x == k).map(|x| x.1);
    let mut stay: Vec<(Text, usize, Mat4)> = vec![];
    for (key, l) in e.links.iter().filter(|(_, l)| l.gap.is_none()) {
        for (i, x) in l.ends.iter().enumerate() {
            let LinkEnd::Room { room, at, .. } = x else { continue };
            let goes = |j: usize, k: &Text| shift.ends.iter().find(|(q, n, _)| q == key && *n == j).map(|x| x.2).or_else(|| by(k));
            let (Some(m), Some(r)) = (goes(i, room), e.rooms.get(room).filter(|r| platform_of(r).is_some())) else { continue };
            let other = l.ends.iter().enumerate().find_map(|(j, x)| if let LinkEnd::Room { room, .. } = x { (j != i).then_some((j, room)) } else { None });
            let Some(host) = walls_round(&w, l, i)?.filter(|h| by(h) != Some(m) && other.is_none_or(|(j, k)| goes(j, k) != Some(m))) else { continue };
            let Some(h) = e.rooms.get(&host) else { continue };
            let walls = by(&host).unwrap_or_else(identity);
            let hallway = other.and_then(|(_, k)| e.rooms.get(k)).is_some_and(|r| r.corridor && matches!(&r.seen, Space::Run(run) if !run.closed));
            // Where it comes to in the wall as that is now.
            let there = multiply(&invert_affine(&walls)?, &multiply(&m, &multiply(&r.frame, at)));
            if !hallway || plan.gaps.iter().any(|g| g.link == *key) || lies_on(&w, h, l, i, &there)?.is_none() {
                stay.push((key.clone(), i, walls));
            }
        }
    }
    if stay.is_empty() {
        return Ok((shift, plan));
    }
    shift.ends.retain(|(k, i, _)| !stay.iter().any(|x| x.0 == *k && x.1 == *i));
    shift.ends.extend(stay);
    let plan = plan_with(d, c, &shift, went)?;
    Ok((shift, plan))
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

/// Hull parts that go in the same step, all by `m`, and the rooms that are their inside: a corridor runs into them where they are after it, or not at all.
struct Went {
    m: Mat4,
    hulls: HashSet<PartId>,
    rooms: Vec<Text>,
}

/// `plan_or_stay` for a step that takes no hull part along.
pub(super) fn plan_shifted(start: &State, shift: Shift) -> Result<(Shift, FollowPlan), SohError> {
    plan_or_stay(start, shift, None)
}

/// `plan_follow` for ends moved by themselves as well.
pub fn plan_shift(d: &Arc<Design>, c: &Arc<Companion>, shift: &Shift) -> Result<FollowPlan, SohError> {
    plan_with(d, c, shift, None)
}

/// The same while hull parts go as well.
fn plan_with(d: &Arc<Design>, c: &Arc<Companion>, shift: &Shift, went: Option<&Went>) -> Result<FollowPlan, SohError> {
    let mut out = FollowPlan::default();
    let Some(e) = c.rooms.as_ref() else { return Ok(out) };
    let room_by = |k: &Text| shift.rooms.iter().find(|(x, _)| x == k).map(|(_, m)| *m);
    let mut runs: BTreeMap<String, (Text, Run)> = BTreeMap::new();
    // The ends of hallways that went, each by how much: an end goes once, however many joints are in it.
    let mut ends_gone: Vec<(Text, RunEnd, Mat4)> = vec![];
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
        if let Some((.., first)) = ends_gone.iter().find(|g| g.0 == *x.room && g.1 == end) {
            // With a room that went another way than the first it can't go as well.
            if !same_place(&multiply(first, &x.at), &place) {
                out.gaps.push(gap(GapReason::NoWall));
                continue;
            }
        } else {
            let next = match stretch_run(&now, end, &by) {
                Ok(run) => run,
                Err(why) => {
                    out.gaps.push(gap(why));
                    continue;
                }
            };
            // The way to a platform ends in the wall of its room.
            let host = host_of(e, y.room);
            let at_ends: Vec<&Text> = [x.room, y.room].into_iter().chain(&host).collect();
            if let Some(why) = in_the_way(d, e, shift, went, x.room, &frame, was, &next, &at_ends)? {
                out.gaps.push(gap(why));
                continue;
            }
            runs.insert(x.room.to_string(), (x.room.clone(), next));
            ends_gone.push((x.room.clone(), end, by));
        }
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
fn in_the_way(d: &Arc<Design>, e: &RoomsEntry, shift: &Shift, went: Option<&Went>, key: &Text, frame: &Mat4, was: &Run, now: &Run, ends: &[&Text]) -> Result<Option<GapReason>, SohError> {
    let old_frame = e.rooms.get(key).map_or(*frame, |r| r.frame);
    let (old, new) = (middle_line(was, &old_frame)?, middle_line(now, frame)?);
    let Some(b) = crate::vec3::box_of(new.iter().map(|x| &x.1)) else { return Ok(None) };
    let long = run_length(now);
    // A room at its other end or beside it is only touched there, and which side of its wall that is is a matter of rounding.
    let beside: HashSet<&Text> = e.links.values().map(|l| l.ends.iter().filter_map(|x| if let LinkEnd::Room { room, .. } = x { Some(room) } else { None }).collect::<Vec<_>>()).filter(|l| l.contains(&key)).flatten().collect();
    for (k, r) in e.rooms.iter().filter(|(k, _)| *k != key) {
        // The inside of a hull part that was stretched is where the part is, not where its frame went.
        let by = went.filter(|x| x.rooms.contains(k)).map(|x| x.m).or_else(|| shift.rooms.iter().find(|(x, _)| x == k).map(|x| x.1));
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
    let back = went.map(|x| invert_affine(&x.m)).transpose()?;
    // The hull parts whose inside it comes to.
    let doors: HashSet<PartId> = ends.iter().filter_map(|k| walked_space(e.rooms.get(k)?)).flat_map(|s| if let Space::Filled { of, .. } = s { of.clone() } else { vec![] }).collect();
    let pierces = |l: &[(f64, Vec3)], long: f64, after: bool| {
        d.parts.index().of_type(HULL).iter().filter_map(|i| d.parts.get(*i as usize)).filter_map(|p| Some((p.id, skin_of_faces(list_mesh(p)?)?))).any(|(id, skin)| {
            let goes = went.is_some_and(|x| x.hulls.contains(&id));
            let back = back.as_ref().filter(|_| goes && after);
            let at = |p: &Vec3| back.map_or(*p, |m| apply_point(m, p));
            let mut hit = false;
            // At its ends the corridor stands in the doorways of such a part. Each a little past the next point, so that a skin right at one isn't missed between two.
            l.windows(2).filter(|w| !(goes || after && doors.contains(&id)) || w[0].0 > AT_DOOR_FT && w[1].0 < long - AT_DOOR_FT).for_each(|w| skin_segment_hits(&skin, &at(&w[0].1), &at(&crate::vec3::lerp(&w[0].1, &w[1].1, 1.01)), true, |_, _| hit = true));
            hit
        })
    };
    Ok((pierces(&new, long, true) && !pierces(&old, run_length(was), false)).then_some(GapReason::ThroughHull))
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
                (None, LinkEnd::Outside { at }, Some(m)) => LinkEnd::Outside { at: squared(&multiply(&end_by(i).unwrap_or(m), at)) },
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

/// What a link is between, in words.
fn between(e: &RoomsEntry, l: &RoomLink) -> String {
    let name = |x: &LinkEnd| match x {
        LinkEnd::Room { room, .. } => e.rooms.get(room).map_or_else(|| "a room that is gone".to_owned(), |r| r.name.to_string()),
        LinkEnd::Outside { .. } => "the outside".to_owned(),
    };
    l.ends.iter().map(name).collect::<Vec<_>>().join(" and ")
}

/// Makes again what a move changed. The hallways of these rooms that nobody gets through any more after it come apart, and a sentence says so.
pub(super) fn remake_and_tell(w: &mut Work, what: &Remake) -> Result<(), SohError> {
    let settled = w.rooms();
    super::make::remake(w, what)?;
    let links: Vec<Text> = settled.links.iter().filter(|(k, l)| what.links.contains(k) || rooms_of(l).iter().any(|r| what.rooms.contains(r))).map(|x| x.0.clone()).collect();
    settle_shut(w, &links, &settled)?;
    gap_notes(w, &links, &settled);
    Ok(())
}

/// A sentence for each joint of these rooms, or of the platforms in them, that came apart since `before`: where a room got another shape, no wall may be left under a door.
pub(super) fn say_apart(w: &mut Work, rooms: &[Text], before: &RoomsEntry) -> Result<(), SohError> {
    let on = |r: &Text| rooms.contains(r) || super::platforms::host_of(before, r).is_some_and(|h| rooms.contains(&h));
    let links: Vec<Text> = before.links.iter().filter(|(_, l)| !l.planned && rooms_of(l).iter().any(on)).map(|x| x.0.clone()).collect();
    let e = w.rooms();
    let lost: Vec<Text> = links.iter().filter(|k| e.links.get(k).is_some_and(|l| lost_its_way(k, l, before))).cloned().collect();
    settle_shut(w, &lost, before)?;
    gap_notes(w, &links, before);
    Ok(())
}

/// A sentence for each new gap. Draft for the owner's text pass.
fn gap_notes(w: &mut Work, links: &[Text], before: &RoomsEntry) {
    let e = w.rooms();
    for k in links {
        let (Some(l), was) = (e.links.get(k), before.links.get(k).and_then(|l| l.gap)) else { continue };
        if let Some(g) = l.gap.filter(|g| was.is_none_or(|x| x.why != g.why)) {
            w.note(apart_words(&e, l, g.why));
        }
    }
}

fn apart_words(e: &RoomsEntry, l: &RoomLink, why: GapReason) -> String {
    format!("The connection between {} came apart: {}.", between(e, l), gap_says(e, l, why))
}

/// The same of the joints that were whole `before`, for linked copies, whose steps say nothing themselves. `which`: those that are asked.
pub(super) fn apart_since(before: &RoomsEntry, e: &RoomsEntry, which: &dyn Fn(&RoomLink) -> bool) -> Vec<String> {
    let whole = |k: &Text| before.links.get(k).is_some_and(|l| l.gap.is_none() && !l.planned);
    e.links.iter().filter(|(k, l)| whole(k) && which(l)).filter_map(|(_, l)| Some(apart_words(e, l, l.gap?.why))).collect()
}

/// The same after a hull part was reshaped, with the hallways nobody gets through any more taken apart, and a sentence for each opening of which that left less than three quarters across or up.
pub(super) fn wall_notes(w: &mut Work, links: &[Text], before: &RoomsEntry) -> Result<(), SohError> {
    settle_shut(w, links, before)?;
    gap_notes(w, links, before);
    let e = w.rooms();
    for k in links {
        let (Some(l), Some(was)) = (e.links.get(k), before.links.get(k)) else { continue };
        let (now, had) = (size_of(&l.outline), size_of(&was.outline));
        if l.gap.is_none() && was.gap.is_none() && (0..2).any(|i| now[i] < 0.75 * had[i]) {
            let by = |s: Vec2| format!("{} by {}", super::shape::long(s[0]), super::shape::long(s[1]));
            w.note(format!("The opening between {} is only {} now, and was {}: the rest of it has no wall any more. Move one of the two to where there is more wall.", between(&e, l), by(now), by(had)));
        }
    }
    Ok(())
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
/// already, and `start` is the state before. A room that is the inside of a moved hull part goes with it, whatever the move was
/// (`insides_go_along`), and so does what is attached to a moved part. False when nothing followed: it took no room whole, or scaled or
/// mirrored them, and nothing is attached to them, stops people at them or lights them.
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
    let rigid = no_scale(m) && determinant3(m) > 0.0;
    let over = if determinant3(m) < 0.0 { insides_turned_over(w, start, moved)? } else { None };
    // In a mirror what is attached is mirrored with the rest of its room, and only its record is brought up to date after it.
    let first = over.is_none() && attached_go_along(w, start, moved)?;
    let hulls = moved.iter().copied().filter(|id| start.design().parts.held(*id).is_some_and(|p| p.ty == HULL)).collect();
    let (mut shift, inside) = insides_go_along(w, start, moved, m)?;
    let along = first || over.is_some() && attached_go_along(w, start, moved)?;
    let start = over.as_ref().unwrap_or(start);
    let Some(e) = start.companion().rooms.as_ref() else { return Ok((along, vec![])) };
    let with_hulls: Vec<Text> = shift.rooms.iter().map(|x| x.0.clone()).collect();
    if rigid {
        // The inside of a hull part goes with that alone.
        let whole = |r: &RoomRecord| {
            let own = own_parts(r);
            !own.is_empty() && own.iter().all(|id| moved.contains(id)) && !matches!(r.seen, Space::Hull { .. }) && !is_filled(r)
        };
        let m = squared(m);
        let more: Vec<(Text, Mat4)> = e.rooms.iter().filter(|(k, r)| whole(r) && !shift.rooms.iter().any(|x| x.0 == **k)).map(|(k, _)| (k.clone(), m)).collect();
        shift.rooms.extend(more);
    }
    if shift.rooms.is_empty() {
        return Ok((along, vec![]));
    }
    // In a part that is stretched each opening has its place already.
    let went = Went { m: *m, hulls, rooms: inside.clone() };
    // In a part that is stretched each opening has its place already.
    let (shift, plan) = if rigid { plan_or_stay(start, shift, Some(&went))? } else { let plan = plan_with(start.design(), start.companion(), &shift, Some(&went))?; (shift, plan) };
    let mut what = follow(w, start, &shift, moved, &plan)?;
    if rigid {
        // Quiet: a step in Model isn't refused for what is in the way of a platform.
        what.quiet.extend(with_hulls);
        remake_and_tell(w, &what)?;
        return Ok((true, what.rooms));
    }
    for k in &inside {
        places_go_along(w, e, k, m)?;
        if over.is_some() {
            say_upside_down(w, e, k)?;
        }
    }
    // The space in a part of another shape is worked out once, at the end of the step (keeps_to_part.rs), and what there is to say of it is said then.
    what.rooms.retain(|k| !with_hulls.contains(k));
    w.quietly(|w| super::make::remake(w, &what))?;
    Ok((true, what.rooms))
}

/// The rooms that are the inside of hull parts among `moved`.
fn hosts_among<'a>(e: &'a RoomsEntry, moved: &HashSet<PartId>, rigid: bool) -> Vec<(&'a Text, &'a Arc<RoomRecord>)> {
    // What a stretch or a mirror took whole has it in its record already (companion/rooms.rs `follow_rooms`).
    let whole = |r: &RoomRecord| {
        let own = own_parts(r);
        !own.is_empty() && own.iter().all(|id| moved.contains(id))
    };
    let goes = |r: &RoomRecord| matches!(walked_space(r), Some(Space::Filled { of, .. }) if !of.is_empty() && of.iter().all(|id| moved.contains(id)));
    e.rooms.iter().filter(|(_, r)| goes(r) && (rigid || !whole(r))).collect()
}

/// A room that stands in one of those, with all that stand in it. The inside of another hull part stays with that one.
fn standing<'a>(e: &'a RoomsEntry, key: &Text) -> Vec<(Text, &'a Arc<RoomRecord>)> {
    let stays = |r: &RoomRecord| is_filled(r) || matches!(r.seen, Space::Hull { .. });
    and_inside(e, vec![key.clone()]).into_iter().filter_map(|k| e.rooms.get(&k).filter(|r| !stays(r)).map(|r| (k, r))).collect()
}

/// The axis of its place that a link is turned over along. What is in a wall keeps the way through the wall and its up; steps keep their up and the way they go.
fn over_along(l: &RoomLink) -> usize {
    usize::from(matches!(l.kind, RoomLinkKind::Ladder | RoomLinkKind::Stairs | RoomLinkKind::Slope))
}

/// A mirror that takes hull parts with a room in them takes along all there is in the room and in its walls, as if all of it had been picked. A place stays a turn and a move in a record, so
/// that is done in two steps: here each room in it and each link is turned over in itself, where it is, and from there on everything goes along as it does with a part that is turned.
///
/// Gives the ship at the start with that done, which is what `plan_with` and `follow` go by, and does the same to `w`, but for parts that moved already, mirror and all. The rooms from the hull
/// parts have their own parts turned over in `w` alone, and their records last of all (`places_go_along`), since the hull tells where their space is. None where the mirror took no such room.
fn insides_turned_over(w: &mut Work, start: &State, moved: &HashSet<PartId>) -> Result<Option<State>, SohError> {
    let Some(e) = &start.companion().rooms else { return Ok(None) };
    let hosts = hosts_among(e, moved, false);
    if hosts.is_empty() {
        return Ok(None);
    }
    let mut rooms: Vec<(Text, &Arc<RoomRecord>)> = vec![];
    for (k, r) in hosts.iter().flat_map(|(_, r)| &r.inside).flat_map(|x| standing(e, x)) {
        if !rooms.iter().any(|x| x.0 == k) {
            rooms.push((k, r));
        }
    }
    let goes = |x: &LinkEnd| matches!(x, LinkEnd::Room { room, .. } if hosts.iter().any(|h| h.0 == room) || rooms.iter().any(|r| r.0 == *room));
    let links: Vec<(&Text, &Arc<RoomLink>, Mat4)> = e.links.iter().filter(|(_, l)| l.ends.iter().any(goes)).filter_map(|(k, l)| Some((k, l, link_frame(e, l)?))).collect();

    let turn_over = |w: &mut Work, but: &HashSet<PartId>| -> Result<(), SohError> {
        // The parts, then the record, and last what the record says of plain walls, whose texture is laid again.
        let mut one = |ids: Vec<PartId>, m: Mat4, record: &dyn Fn(&mut Work)| -> Result<(), SohError> {
            let before = w.state();
            let ids: Vec<PartId> = ids.into_iter().filter(|id| !but.contains(id) && before.design().parts.held(*id).is_some()).collect();
            if !ids.is_empty() {
                w.move_parts(&ids, &m)?;
            }
            record(w);
            lay_mirrored(w, &before, &ids, &m)?;
            Ok(())
        };
        for (k, r) in &rooms {
            one(own_parts(r), own_mirror(&r.frame, 0), &|w: &mut Work| w.set_room(k, room_turned_over(r)))?;
        }
        for (k, l, at) in &links {
            let flip = over_along(l);
            one(link_part_ids(l).collect(), own_mirror(at, flip), &|w: &mut Work| w.set_link(k, link_turned_over(l, at, flip)))?;
        }
        Ok(())
    };
    let mut over = Work::reading(start)?;
    turn_over(&mut over, &HashSet::new())?;
    turn_over(w, moved)?;
    for (k, _) in &rooms {
        w.set_room(k, (*over.room(k)?).clone());
    }
    for (k, ..) in &links {
        w.set_link(k, (*over.link(k)?).clone());
    }
    for (_, r) in &hosts {
        // A copy of the hull's faces goes as the hull does.
        let lining = if let Space::Parts(ids) = &r.seen { &ids[..] } else { &[] };
        let own: Vec<PartId> = own_parts(r).into_iter().filter(|id| !moved.contains(id) && !lining.contains(id) && w.design().parts.held(*id).is_some()).collect();
        if !own.is_empty() {
            w.move_parts(&own, &own_mirror(&r.frame, 0))?;
        }
    }
    Ok(Some(over.state()))
}

/// Says so where a mirror put a room's floor over people's heads: its gravity went along.
fn say_upside_down(w: &mut Work, before: &RoomsEntry, key: &Text) -> Result<(), SohError> {
    let (Some(was), now) = (before.rooms.get(key), w.room(key)?) else { return Ok(()) };
    let pulls = and_inside(before, vec![key.clone()]).iter().filter_map(|k| before.rooms.get(k)).any(|r| r.gravity.iter().any(|g| g.on));
    if pulls && dot(&col(&was.frame, 2), &col(&now.frame, 2)) < -0.5 {
        w.note(format!("{} is upside down now, with all that is in it, gravity too, since its hull part was mirrored from top to bottom. Turn the part by 180 degrees to have its floor below again.", now.name));
    }
    Ok(())
}

/// Moves what belongs to the rooms that are the inside of hull parts among `moved`: how each of them goes, with the platforms in it and the joints' ends on its hull, and which rooms they
/// are. A part moved or turned takes all of it along as it is. In one that is stretched each thing goes to where its place is now, turned as the whole was, and keeps its size: a platform with
/// all that stands on it, a station with its set, a joint with its door. In one that is mirrored it is the same, and each is mirrored there as well: rooms, links and their parts were turned over
/// before this (`insides_turned_over`), so for them it is a turn and a move.
fn insides_go_along(w: &mut Work, start: &State, moved: &mut HashSet<PartId>, m: &Mat4) -> Result<(Shift, Vec<Text>), SohError> {
    let (d, c, mut shift) = (start.design(), start.companion(), Shift::default());
    let Some(e) = &c.rooms else { return Ok((shift, vec![])) };
    let mirrored = determinant3(m) < 0.0;
    let stretched = !no_scale(m);
    let rigid = !stretched && !mirrored;
    let hosts = hosts_among(e, moved, rigid);
    if hosts.is_empty() {
        return Ok((shift, vec![]));
    }
    let turn = if rigid { squared(m) } else { turn_in(m)? };
    // The move of what has its place at `p`, in a mirror with the mirror in it.
    let by = |p: &Vec3| -> Mat4 {
        let mut out = turn;
        if !rigid {
            let to = if stretched { sub(&apply_point(m, p), &turned(&turn, p)) } else { col(m, 3) };
            (out[3], out[7], out[11]) = (to[0], to[1], to[2]);
        }
        out
    };
    // What is left of it for what was turned over in itself along an axis of its frame.
    let rest_of = |goes: Mat4, frame: &Mat4, flip: usize| if mirrored { squared(&multiply(&goes, &own_mirror(frame, flip))) } else { goes };
    let is_host = |k: &Text| hosts.iter().any(|x| x.0 == k);
    for (k, r) in &hosts {
        shift.rooms.push(((*k).clone(), rest_of(by(&col(&r.frame, 3)), &r.frame, 0)));
    }
    // How all goes that stands in a room that stands in one of them.
    let mut inner: Vec<(Text, Mat4)> = vec![];
    for x in hosts.iter().flat_map(|(_, r)| &r.inside) {
        let Some(r) = e.rooms.get(x) else { continue };
        let there = by(&foot_of(&space_corners(Some(d), &r.frame, &r.seen), &r.frame, true)?.unwrap_or(col(&r.frame, 3)));
        for (k, r) in standing(e, x) {
            if !shift.rooms.iter().any(|x| x.0 == k) {
                shift.rooms.push((k.clone(), rest_of(there, &r.frame, 0)));
                inner.push((k, there));
            }
        }
    }
    for (k, l) in e.links.iter().filter(|_| !rigid) {
        let goes = |x: &LinkEnd| -> Option<Mat4> {
            let LinkEnd::Room { room, at, .. } = x else { return None };
            let r = e.rooms.get(room)?;
            let on_hull = is_host(room) || is_joint(l) && host_of(e, room).is_some_and(|h| is_host(&h));
            // Turned over by itself, a link has to be told where every end of it goes.
            if on_hull { Some(by(&apply_point(&r.frame, &col(at, 3)))) } else { inner.iter().find(|x| mirrored && x.0 == *room).map(|x| x.1) }
        };
        let ends: Vec<Option<Mat4>> = l.ends.iter().map(goes).collect();
        let first = ends.iter().flatten().next().copied();
        for (i, x) in l.ends.iter().enumerate() {
            let (there, place) = match x {
                LinkEnd::Outside { at } => (first, *at),
                LinkEnd::Room { room, at, .. } => (ends[i], e.rooms.get(room).map_or(*at, |r| multiply(&r.frame, at))),
            };
            shift.ends.extend(there.map(|t| (k.clone(), i, rest_of(t, &place, over_along(l)))));
        }
    }

    let mut groups: Vec<(Mat4, Vec<PartId>)> = vec![];
    let mut take = |id: PartId, by: &Mat4| {
        if d.parts.held(id).is_some() && moved.insert(id) {
            match groups.iter_mut().find(|g| g.0 == *by) {
                Some(g) => g.1.push(id),
                None => groups.push((*by, vec![id])),
            }
        }
    };
    // A link's parts are kept in the frame of its first end. A lift goes only when all its stops go alike.
    for (k, l) in e.links.iter() {
        let own = |i: usize| shift.ends.iter().find(|(x, j, _)| x == k && *j == i).map(|x| x.2);
        let end = |(i, x): (usize, &LinkEnd)| own(i).or_else(|| if let LinkEnd::Room { room, .. } = x { shift.rooms.iter().find(|y| y.0 == *room).map(|y| y.1) } else { None });
        let ends: Vec<Option<Mat4>> = l.ends.iter().enumerate().map(end).collect();
        let outside = matches!(l.ends.first(), Some(LinkEnd::Outside { .. }));
        let Some(first) = (if outside { ends.iter().flatten().next().copied() } else { ends.first().copied().flatten() }) else { continue };
        let alike = |x: &Option<Mat4>| x.is_some_and(|x| x.iter().zip(&first).all(|(a, b)| (a - b).abs() < 1e-9));
        let all = l.kind != RoomLinkKind::Lift || ends.iter().all(alike);
        link_part_ids(l).filter(|id| all || Some(*id) != l.part).for_each(|id| take(id, &first));
    }
    let of_links: HashSet<PartId> = e.links.values().flat_map(|l| link_part_ids(l)).collect();
    for (k, by_room) in &shift.rooms {
        let Some(r) = e.rooms.get(k) else { continue };
        let mut rest: Vec<PartId> = room_contents(d, c, k)?.into_iter().map(|b| b.part).collect();
        if let Some((_, there)) = inner.iter().find(|x| mirrored && x.0 == *k) {
            let own = own_parts(r);
            rest.iter().filter(|id| !own.contains(id) && !of_links.contains(id)).for_each(|id| take(*id, there));
        }
        if !rigid && is_host(k) {
            // A copy of the hull's faces is as large as the hull.
            if let Space::Parts(ids) = &r.seen {
                ids.iter().for_each(|id| take(*id, m));
            }
            let own = own_parts(r);
            own.iter().for_each(|id| take(*id, by_room));
            rest.retain(|id| !own.contains(id) && !of_links.contains(id));
            while let Some(id) = rest.first().copied() {
                let set = whole_set(d, c, &[id]).unwrap_or_default();
                let (mut thing, others): (Vec<PartId>, Vec<PartId>) = rest.into_iter().partition(|x| *x == id || set.contains(x));
                rest = others;
                thing.sort_unstable();
                let corners: Vec<Vec3> = thing.iter().filter_map(|x| d.parts.held(*x)).flat_map(|p| p.meshes().flat_map(|m| m.shape.pos.view().iter().copied().collect::<Vec<_>>()).chain(path_ends(p).into_iter().flatten().copied()).collect::<Vec<_>>()).collect();
                if let Some(p) = foot_of(&corners, &r.frame, r.gravity.iter().any(|g| g.on))? {
                    thing.iter().for_each(|x| take(*x, &by(&p)));
                }
            }
        }
        rest.into_iter().for_each(|id| take(id, by_room));
    }
    for (by, ids) in &mut groups {
        ids.sort_unstable();
        w.move_parts(ids, by)?;
    }
    Ok((shift, hosts.iter().map(|x| x.0.clone()).collect()))
}

/// The place in the ship that says where something is when all round it is stretched: the middle of its box along the room's axes, on its foot where it `stands`.
fn foot_of(corners: &[Vec3], frame: &Mat4, stands: bool) -> Result<Option<Vec3>, SohError> {
    let to_room = invert_affine(frame)?;
    let own: Vec<Vec3> = corners.iter().map(|p| apply_point(&to_room, p)).collect();
    Ok(box_of(&own).map(|b| {
        let c = mid(&b.min, &b.max);
        apply_point(frame, &[c[0], c[1], if stands { b.min[2] } else { c[2] }])
    }))
}

/// The turn in a matrix that stretches: the nearest one to it (its polar decomposition), so along whatever line it stretches, nothing leans for it. In one that mirrors as well, the nearest
/// matrix that only turns and mirrors.
fn turn_in(m: &Mat4) -> Result<Mat4, SohError> {
    let mut r = *m;
    (r[3], r[7], r[11]) = (0.0, 0.0, 0.0);
    let det = determinant3(&r);
    if det == 0.0 {
        return Ok(identity());
    }
    // With all three axes the other way round, a mirror is a turn.
    let over = |r: Mat4| -> Mat4 { if det < 0.0 { std::array::from_fn(|i| if i / 4 < 3 && i % 4 < 3 { 0.0 - r[i] } else { r[i] }) } else { r } };
    r = over(r);
    // Halfway to its own inverse turned over, until it is a turn, as in uses.rs `turn_between`.
    for _ in 0..60 {
        let v = invert_affine(&r)?;
        let next: Mat4 = std::array::from_fn(|i| if i / 4 < 3 && i % 4 < 3 { (r[i] + v[i % 4 * 4 + i / 4]) / 2.0 } else { r[i] });
        let most = next.iter().zip(&r).fold(0.0_f64, |most, (a, b)| most.max((a - b).abs()));
        r = next;
        if most < 1e-15 {
            break;
        }
    }
    Ok(over(squared(&r)))
}

/// The places a room from a hull part keeps in its frame, after the part was stretched by `m`: the one inside it, and the middle its down goes toward. In a mirror its whole record is turned over.
fn places_go_along(w: &mut Work, before: &RoomsEntry, key: &Text, m: &Mat4) -> Result<(), SohError> {
    let (Some(was), now) = (before.rooms.get(key), w.room(key)?) else { return Ok(()) };
    let mirrored = determinant3(m) < 0.0;
    let (over, m) = if mirrored { (Arc::new(room_turned_over(was)), multiply(m, &own_mirror(&was.frame, 0))) } else { (was.clone(), *m) };
    let there = multiply(&invert_affine(&now.frame)?, &multiply(&m, &was.frame));
    let to = |p: &Vec3| apply_point(&there, p);
    let down = |g: &GravityDown| match g {
        GravityDown::Point { at, inward } => GravityDown::Point { at: to(at), inward: *inward },
        GravityDown::Line { at, along, inward } => GravityDown::Line { at: to(at), along: *along, inward: *inward },
        g => g.clone(),
    };
    let seen = if let Space::Hull { ids, at } = &over.seen { Space::Hull { ids: ids.clone(), at: to(at) } } else { over.seen.clone() };
    let gravity = over.gravity.iter().map(|g| GravityArea { down: down(&g.down), ..g.clone() }).collect();
    // What is attached has its place by the parts, which `follow_uses` has read from them.
    let next = if mirrored { RoomRecord { frame: now.frame, uses: now.uses.clone(), ..(*over).clone() } } else { (*now).clone() };
    w.set_room(key, RoomRecord { seen, gravity, ..next });
    Ok(())
}
