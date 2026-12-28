// SPDX-License-Identifier: MIT
//! Hallways that open into what they meet: no door, wall or frame between. The opening is what of the hallway's whole end lies on the other wall, whatever the angle, slope or
//! roll it comes at and however round the wall is; where the two don't lie in one plane the way between them is lined (links.rs), and people are held at its sides (passage.rs).
//!
//! **Such an opening stays the whole end.** Its link is marked (`open`, among the fields a version may not know), and its outline is worked out anew whenever its rooms are made, so
//! a hallway made wider or a room made lower keeps it whole. One that got an outline of its own, or a door, is an opening like any other from then on.

use super::corridors::{door_at, end_outline};
use super::cuts::link_closes;
use super::extent::{grown, holds, is_filled, refuse, room_bounds, walked_space};
use super::follow::end_of;
use super::given::{Outline, RoomRef};
use super::contents::is_joint;
use super::links::{add_open, end_on, heal_cuts, joint_of, parts_from, room_name, walked_parts, JointKind, LinkSpec, Side};
use super::openings::{box2, on_wall, size_of, straight_corners, upright, wall_under, OnWall, Opening};
use super::platforms::{host_of, platform_of, platforms_in};
use super::players::middle_ft;
use super::runs::RunEnd;
use super::shape::{ceiling_at, pieces_of, MIDDLE_FT};
use super::solids::clipped;
use super::work::Work;
use crate::build::hull::kernel::inside2;
use crate::build::path_frames::col;
use crate::build::room_owned::WantedPart;
use crate::build::rooms::list_mesh;
use crate::companion::room_look::with_key;
use crate::companion::rooms::link_frame;
use crate::companion::{Corner, Gap, GapReason, Leg, LinkEnd, RoomLink, RoomLinkKind, RoomRecord, RoomsEntry, Run, Space, Text};
use crate::format::errors::SohError;
use crate::format::part_types::ROOM_VOID;
use crate::format::parts::PartId;
use crate::format::units::FEET_PER_METER;
use crate::geometry::movement::path_blocker_in;
use crate::geometry::obstruction::obstruction_model;
use crate::geometry::rays::find_nearest_face;
use crate::geometry::state::flight_state;
use crate::geometry::voids::is_inside_stored_faces;
use crate::js::jsmath::{atan, cos, hypot2, sin, tan};
use crate::mesh::Mesh;
use crate::model::mat4::{apply_point, identity, invert_affine, multiply, translation, Mat4};
use crate::model::transform::transform_faces;
use crate::vec3::{add_scaled, area_twice, distance, dot, lerp, Vec2, Vec3};
use crate::wire::Value;
use std::sync::Arc;

const OPEN: &str = "open";

/// The size of a door put into an opening that was a hallway's whole end, where nobody gave one.
const DOOR_WIDTH_FT: f64 = 1.4 * FEET_PER_METER;
const DOOR_HEIGHT_FT: f64 = 2.3 * FEET_PER_METER;
/// How near a hallway's end, at its middle, a room's wall has to be for the two to open into each other.
pub(super) const MEETS_FT: f64 = 2.0;
/// The same for the inside of a hull part, whose walls lean and bend as the hull does: at half its height a hallway's end is then farther off than at its foot.
const MEETS_HULL_FT: f64 = 4.0;
/// The least of the end that has to lie on the wall, across and up.
const LEAST_FT: f64 = 1.0;
/// How far over or under a platform's floor a hallway's may begin to open onto it.
const AT_FLOOR_FT: f64 = 1.5;
/// An outline this near another is the same one.
const SAME_FT: f64 = 0.05;

fn meets_ft(r: &RoomRecord) -> f64 {
    if is_filled(r) { MEETS_HULL_FT } else { MEETS_FT }
}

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

/// The outline a link has as a hallway's whole end, in its own frame: what of that end lies on the other room's wall, and why nobody walks through it, if so. None where neither of its ends
/// is a hallway's, or no wall is there.
fn open_outline(w: &Work, l: &Arc<RoomLink>) -> Result<Option<(Vec<Vec2>, Option<GapReason>)>, SohError> {
    let e = w.rooms();
    let (Some(at), [a, b]) = (link_frame(&e, l), &l.ends[..]) else { return Ok(None) };
    // By the second room where both end there: that is the one that was drawn to the first.
    for (i, mine, other) in [(1, b, a), (0, a, b)] {
        let (Some((run, frame, end)), LinkEnd::Room { room, .. }) = (run_end(&e, mine)?, other) else { continue };
        let (Some(p), Some(r)) = (whole_end(&run, &frame, end, &at)?, walled_by(w, l, 1 - i)?.or_else(|| e.rooms.get(room).cloned())) else { continue };
        let r = &r;
        if !matches!(r.seen, Space::Pieces(_) | Space::Run(_) | Space::Body(_)) && !link_closes(w, l)? {
            // A modeled wall whose hole somebody changed can't be told from its hole any more.
            return Ok(Some((Opening { at, outline: l.outline.clone() }.straight(), None)));
        }
        let o = Opening { at, outline: straight_corners(&p) }.moved(&invert_affine(&r.frame)?);
        let on = on_wall(w, r, &if i == 1 { o } else { o.turned() })?;
        return Ok(on.filter(large_enough).map(|on| {
            let amiss = out_of_reach(r, &on.outline, &p);
            (if i == 1 { on.outline } else { on.outline.iter().rev().map(|q| [-q[0], q[1]]).collect() }, amiss)
        }));
    }
    Ok(None)
}

fn large_enough(on: &OnWall) -> bool {
    let [lo, hi] = box2(&on.outline);
    hi[0] - lo[0] >= LEAST_FT && hi[1] - lo[1] >= LEAST_FT
}

/// Why nobody who walks in a hallway comes through what is open of its end into a room in a hull part, if so: their middle has to be before it, and in a low hallway half its height, or they stand
/// before the hull. Between drawn rooms such an opening stays, as a step that is told of (passage.rs `Amiss::Step`).
fn out_of_reach(r: &RoomRecord, open: &[Vec2], end: &[Vec2]) -> Option<GapReason> {
    if !is_filled(r) {
        return None;
    }
    let ([a, b], [lo, hi]) = (box2(open), box2(end));
    let middle = lo[1] + MIDDLE_FT.min((hi[1] - lo[1]) / 2.0);
    if a[1] >= middle {
        Some(GapReason::Height)
    } else {
        (b[1] <= middle).then_some(GapReason::TooShort)
    }
}

/// Whether whoever walks in a hallway is stopped before they are in the room in a hull part that it opens into, or whoever comes from there before they are in the hallway. In none of the spaces people walk
/// in the game stops them at any hull part they are in, the room's own or another one that the hallway leads through (geometry/movement.rs): so it is where a platform's slab lies before the mouth at the height
/// of their middle. A floor that goes up on the way takes them up. Barriers aren't asked, since those go by what is joined. `way`: the parts the connection wants, in its frame `at`; one that came apart has none
/// in the ship. `up` is the room's.
pub(super) fn stopped_between(w: &Work, l: &RoomLink, at: &Mat4, up: &Vec3, way: &[WantedPart]) -> Result<bool, SohError> {
    /// How high somebody's middle is over the floor, in the lowest and the highest body of the usual size; the ship's largest player is asked for too.
    const MIDDLES_FT: [f64; 2] = [2.95, 3.15];
    const STEP_FT: f64 = 0.02;
    const MOST_FT: f64 = 30.0;
    /// A face steeper than this is no floor that takes people up, such as the end of a way before a round wall.
    const LEAST_UP: f64 = 0.5;
    /// So far into a space somebody has to get: a sliver of the room may lie before a slab.
    const INTO_FT: f64 = 0.5;
    let e = w.rooms();
    let [a, b] = &l.ends[..] else { return Ok(false) };
    for (mine, other, into) in [(b, a, 1.0), (a, b, -1.0)] {
        let (Some((run, frame, end)), LinkEnd::Room { room: hallway, .. }, LinkEnd::Room { room, .. }) = (run_end(&e, mine)?, mine, other) else { continue };
        let host = host_of(&e, room).unwrap_or_else(|| room.clone());
        let (Some(end), true) = (whole_end(&run, &frame, end, at)?, e.rooms.get(&host).is_some_and(|r| is_filled(r))) else { continue };
        let walked = |k: &Text| -> Vec<Arc<Mesh>> { e.rooms.get(k).into_iter().flat_map(|r| walked_parts(w.design(), r)).filter_map(|p| list_mesh(&p).cloned()).collect() };
        // From the mouth one comes into the room itself or onto a platform in it.
        let there: Vec<Arc<Mesh>> = std::iter::once(&host).chain(&platforms_in(&e, &host)).flat_map(walked).collect();
        let here = walked(hallway);
        let way = way.iter().filter(|x| x.ty == ROOM_VOID).filter_map(|x| x.faces.as_ref()).map(|m| transform_faces(m, at)).collect::<Result<Vec<_>, _>>()?;
        let all: Vec<&Arc<Mesh>> = way.iter().chain(&there).chain(&here).collect();
        let model = obstruction_model(w.design(), flight_state())?;
        let down = up.map(|x| -x);
        // How far the floor is under a place, through each space that goes on into another. None in no space.
        let over_floor = |p: &Vec3| -> Option<f64> {
            let mut q = *p;
            for _ in 0..all.len() {
                let Some(floor) = all.iter().find(|m| is_inside_stored_faces(m, &q)).and_then(|m| find_nearest_face(m, &q, &down)) else { break };
                if dot(&floor.normal, up) < LEAST_UP {
                    return None;
                }
                q = add_scaled(&floor.loc, up, -0.01);
            }
            (q != *p).then(|| distance(p, &q))
        };
        let gets = |from: Vec3, h: f64, k: f64, to: &[Arc<Mesh>]| -> Result<bool, SohError> {
            let (ahead, mut p, mut far) = (col(at, 2), from, 0.0);
            for _ in 0..(MOST_FT / STEP_FT) as usize {
                let next = add_scaled(&p, &ahead, k * STEP_FT);
                if !way.iter().any(|m| is_inside_stored_faces(m, &next)) && path_blocker_in(&model, &p, &next, flight_state(), &|x| Ok(!x.barrier))?.is_some() {
                    return Ok(false);
                }
                p = add_scaled(&next, up, over_floor(&next).map_or(0.0, |x| (h - x).max(0.0)));
                if far > 0.0 || to.iter().any(|m| is_inside_stored_faces(m, &p)) {
                    far += STEP_FT;
                }
                if far > INTO_FT {
                    break;
                }
            }
            Ok(true)
        };
        let ([lo, hi], [from, to]) = (box2(&end), box2(&Opening { at: identity(), outline: l.outline.clone() }.straight()));
        let [low, high] = MIDDLES_FT;
        for h in [low, high, middle_ft(w.companion())].map(|h| h.min((hi[1] - lo[1]) / 2.0)) {
            let mut free = false;
            for k in [0.5, 0.25, 0.75, 0.1, 0.9] {
                let p = apply_point(at, &[from[0] + k * (to[0] - from[0]), lo[1] + h, 0.0]);
                free = free || gets(p, h, into, &there)? && gets(p, h, -into, &here)?;
            }
            if !free {
                return Ok(true);
            }
        }
        return Ok(false);
    }
    Ok(false)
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
    let on = now.map(|x| x.0).filter(|now| covers_same(&Opening { at: identity(), outline: l.outline.clone() }.straight(), now));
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

/// Gives an open end the outline it has now that its rooms may have another shape. One that came apart keeps what it had. What is told is the gap where so little of it is left, or so high up,
/// that nobody walks through.
pub(super) fn follow_open(w: &mut Work, key: &Text) -> Result<Option<Gap>, SohError> {
    // What moved by less than this is only rounding.
    const MOVED_FT: f64 = 2e-3;
    let l = w.link(key)?;
    if !is_open(&l) {
        return Ok(None);
    }
    let Some((now, amiss)) = open_outline(w, &l)? else { return Ok(None) };
    if let (Some(why), Some(at)) = (amiss, link_frame(&w.rooms(), &l)) {
        return Ok(Some(Gap { why, at: Opening { at, outline: l.outline.clone() }.middle() }));
    }
    if same(&Opening { at: identity(), outline: l.outline.clone() }.straight(), &now, MOVED_FT) {
        return Ok(None);
    }
    // A hole in a hull or a model closes as it was cut.
    heal_cuts(w, key)?;
    w.set_link(key, RoomLink { outline: straight_corners(&now), ..(*w.link(key)?).clone() });
    Ok(None)
}

/// A hallway's whole end that slid along the other room's wall: its place stays where it was, and only the outline goes. So far off that the place is no more at the hallway's end (follow.rs `end_of`),
/// it couldn't be told from a side door after that, and would come apart at the next step: then the place goes to the end. `was`: with the hallway's end where it was in the hallway.
pub(super) fn at_hallways_end(e: &Arc<RoomsEntry>, was: &Arc<RoomLink>, next: RoomLink) -> Result<RoomLink, SohError> {
    let ([_, mine], [_, now]) = (&was.ends[..], &next.ends[..]) else { return Ok(next) };
    if !is_open(was) || run_end(e, now)?.is_some() {
        return Ok(next);
    }
    let (Some((run, frame, end)), Some(at)) = (run_end(e, mine)?, link_frame(e, was)) else { return Ok(next) };
    let there = multiply(&invert_affine(&at)?, &multiply(&frame, &door_at(&run, end)?));
    let (x, y) = (there[3], there[7]);
    let at = multiply(&at, &translation(&[x, y, 0.0]));
    let ends = next.ends.iter().map(|q| match q {
        LinkEnd::Room { room, on, .. } => Ok(match end_on(e, room, &at)? {
            LinkEnd::Room { room, at, .. } => LinkEnd::Room { room, at, on: on.clone() },
            q => q,
        }),
        q => Ok(q.clone()),
    });
    let ends = ends.collect::<Result<Vec<_>, SohError>>()?;
    let outline = next.outline.iter().map(|c| Corner { at: [c.at[0] - x, c.at[1] - y], ..*c }).collect();
    let next = RoomLink { ends, outline, ..next };
    Ok(RoomLink { parts: parts_from(e, was, &next)?, ..next })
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

// ------------------------------------------------------------------ mouths before a platform

/// Where a joint is on one of its rooms' walls, if it is: near enough, and enough of it.
pub(super) fn lies_on(w: &Work, r: &RoomRecord, l: &RoomLink, end: usize, at: &Mat4) -> Result<Option<Opening>, SohError> {
    lies_by(w, r, l, end, at, &[0.0; 2])
}

/// The same where the wall may be some way off the joint's plane, from here to there along its +z.
fn lies_by(w: &Work, r: &RoomRecord, l: &RoomLink, end: usize, at: &Mat4, off: &Vec2) -> Result<Option<Opening>, SohError> {
    let o = in_room(r, l, end, at)?;
    let near = |z: f64| z >= off[0] - meets_ft(r) && z <= off[1] + meets_ft(r);
    Ok(on_wall(w, r, &o)?.filter(large_enough).is_some_and(|on| near(on.middle)).then_some(o))
}

/// A joint in the frame of a room at one end of it, +z into the room.
fn in_room(r: &RoomRecord, l: &RoomLink, end: usize, at: &Mat4) -> Result<Opening, SohError> {
    let o = Opening { at: multiply(&invert_affine(&r.frame)?, at), outline: l.outline.clone() };
    Ok(if end == 0 { o } else { o.turned() })
}

/// How far off a joint's plane, there in the ship, the wall of a room in a hull part is at the joint's foot, where a platform before it begins: from the plane to the farthest of it. A hallway ends where all
/// of the wall is still before it, so low in a round hull, where the wall leans out, its foot is some feet farther in. In any other room the wall stands in the joint's plane.
fn foot_off(w: &Work, host: &Text, l: &RoomLink, end: usize, at: &Mat4) -> Result<Vec2, SohError> {
    let e = w.rooms();
    let Some(h) = e.rooms.get(host).filter(|h| is_filled(h)) else { return Ok([0.0; 2]) };
    let Ok(wall) = wall_under(w, h, &in_room(h, l, end, at)?)? else { return Ok([0.0; 2]) };
    let least = wall.rim.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
    Ok(wall.rim.iter().filter(|p| p[1] < least + SAME_FT).fold([0.0; 2], |[a, b], p| [a.min(p[2]), b.max(p[2])]))
}

/// The room a platform stands in, where the opening onto that platform at this end of a joint is in the room's wall. None for a hallway that comes to the platform's edge in the open.
pub(super) fn walls_round(w: &Work, l: &RoomLink, end: usize) -> Result<Option<Text>, SohError> {
    let e = w.rooms();
    let Some(LinkEnd::Room { room, at, .. }) = l.ends.get(end).filter(|_| is_joint(l)) else { return Ok(None) };
    let Some((host, r)) = host_of(&e, room).and_then(|h| Some((h, e.rooms.get(room)?))) else { return Ok(None) };
    let Some(h) = e.rooms.get(&host) else { return Ok(None) };
    Ok(lies_on(w, h, l, end, &multiply(&r.frame, at))?.map(|_| host))
}

/// The room in whose wall an end of a joint is, the room it leads to but for a platform's: the walls of a platform are the unseen ends of its space, and what opens onto it is in the wall
/// of its room.
pub(super) fn walled_by(w: &Work, l: &RoomLink, end: usize) -> Result<Option<Arc<RoomRecord>>, SohError> {
    let Some(LinkEnd::Room { room, .. }) = l.ends.get(end) else { return Ok(None) };
    let key = walls_round(w, l, end)?;
    Ok(w.rooms().rooms.get(key.as_ref().unwrap_or(room)).cloned())
}

/// Whether the opening at one end of a joint, there in the ship, lies on a platform's edge: at its floor, and all of it that is over the floor, or whoever comes through would walk past the platform.
/// The opening's own foot counts, and not its place: that stays with the wall when a hull part goes up or down, while the opening stays with the hallway.
fn opens_onto(w: &Work, l: &RoomLink, host: &Text, platform: &Text, end: usize, at: &Mat4) -> Result<bool, SohError> {
    let r = w.room(platform)?;
    let floor = pieces_of(&r.seen).first().map_or(0.0, |p| p.floor.z);
    let there = Opening { at: multiply(&invert_affine(&r.frame)?, at), outline: l.outline.clone() };
    let foot = there.straight().iter().map(|p| apply_point(&there.at, &[p[0], p[1], 0.0])[2]).fold(f64::INFINITY, f64::min);
    // Where its gravity goes up higher, as in a room with gravity, its space and not the room's is before a mouth farther over its floor too.
    let top = walked_space(&r).and_then(|s| pieces_of(s).first()).map_or(floor, |p| ceiling_at(p, &[0.0, 0.0]));
    if foot < floor - AT_FLOOR_FT || foot > floor + AT_FLOOR_FT.max(top - floor - MIDDLE_FT) {
        return Ok(false);
    }
    let Some(o) = lies_by(w, &r, l, end, at, &foot_off(w, host, l, end, at)?)? else { return Ok(false) };
    if foot > floor - SAME_FT {
        return Ok(wall_under(w, &r, &o)?.is_ok());
    }
    // It begins a little under the floor, and one steps up onto the platform.
    let line: Vec<Vec3> = o.straight().iter().map(|p| apply_point(&o.at, &[p[0], p[1], 0.0])).collect();
    let back = invert_affine(&o.at)?;
    let over: Vec<Vec2> = clipped(&line, 2, floor, true).iter().map(|p| apply_point(&back, p)).map(|p| [p[0], p[1]]).collect();
    Ok(over.len() > 2 && wall_under(w, &r, &Opening { at: o.at, outline: straight_corners(&over) })?.is_ok())
}

/// Puts an end of a joint on another room, where it is in the ship. Its parts stay as they are.
fn end_goes_to(w: &mut Work, link: &Text, end: usize, room: &Text) -> Result<(), SohError> {
    let (e, l) = (w.rooms(), w.link(link)?);
    let Some(LinkEnd::Room { room: was, at, .. }) = l.ends.get(end) else { return Ok(()) };
    let Some(r) = e.rooms.get(was) else { return Ok(()) };
    let mut next = (*l).clone();
    next.ends[end] = end_on(&e, room, &multiply(&r.frame, at))?;
    next.parts = parts_from(&e, &l, &next)?;
    w.set_link(link, next);
    Ok(())
}

/// Gives the joints that open onto these platforms back to the room the platforms stand in, whose walls they are in, and says which those are: before a platform goes, or the wall moves.
/// Those that open onto one after it are that one's when the room is made (`share_mouths`).
pub(super) fn mouths_back(w: &mut Work, platforms: &[Text]) -> Result<Vec<Text>, SohError> {
    let mut out = vec![];
    for (key, l) in w.rooms().links.iter() {
        for (i, x) in l.ends.iter().enumerate() {
            if !matches!(x, LinkEnd::Room { room, .. } if platforms.contains(room)) {
                continue;
            }
            if let Some(host) = walls_round(w, l, i)? {
                end_goes_to(w, key, i, &host)?;
                out.push(key.clone());
            }
        }
    }
    Ok(out)
}

/// Gives each joint in the walls of a room to the platform it opens onto, and to the room itself where none of its platforms is before it any more. The opening stays where it is.
pub(super) fn share_mouths(w: &mut Work, host: &Text, platforms: &[Text]) -> Result<(), SohError> {
    let e = w.rooms();
    for (key, l) in e.links.iter().filter(|(_, l)| is_joint(l) && !l.planned) {
        for (i, x) in l.ends.iter().enumerate() {
            let LinkEnd::Room { room, at, .. } = x else { continue };
            // A window lights the room it is in, whatever stands before it.
            let mine = if room == host { matches!(l.kind, RoomLinkKind::Door | RoomLinkKind::Opening) } else { platforms.contains(room) && walls_round(w, l, i)?.is_some() };
            let Some(r) = e.rooms.get(room).filter(|_| mine) else { continue };
            let at = multiply(&r.frame, at);
            let mut to = host;
            // The one that has it keeps it as long as it can.
            for k in platforms.iter().filter(|k| *k == room).chain(platforms.iter().filter(|k| *k != room)) {
                if opens_onto(w, l, host, k, i, &at)? {
                    to = k;
                    break;
                }
            }
            // One between a platform and its own room stays so.
            let other = l.ends.iter().enumerate().any(|(j, x)| j != i && matches!(x, LinkEnd::Room { room, .. } if room == to));
            if to == room || other {
                continue;
            }
            end_goes_to(w, key, i, to)?;
            if to == host {
                let from = l.ends.iter().enumerate().find_map(|(j, x)| if let LinkEnd::Room { room, .. } = x { (j != i).then(|| room_name(w, room)) } else { None }).unwrap_or_else(|| "A way out".to_owned());
                let (host, platform) = (room_name(w, host), room_name(w, room));
                w.note(format!("{from} opens into {host} now and no longer onto {platform}, since it can't follow {platform} there."));
            }
        }
    }
    Ok(())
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
        let Some(on) = on_wall(w, r, &o)?.filter(|on| large_enough(on) && out_of_reach(r, &on.outline, &o.straight()).is_none()) else { continue };
        let far = on.middle.abs();
        if far <= meets_ft(r) && best.as_ref().is_none_or(|b| nearer(far, k, b)) {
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
