// SPDX-License-Identifier: MIT
//! Twins: two rooms across the ship's middle that follow each other, whoever changes one of them and by whatever edit. Their list
//! stands under `twins` on the rooms' entry, beside the fields a version knows (as `keepCrewPaths` does, paths.rs), so an older Drydock
//! writes it back as it was. A room's own record says nothing of it: a copy or a half of it would then name a room that isn't its twin.
//!
//! The mirror image is taken across x = 0. The outline is mirrored and the sides p1.1 and p1.3 change over; a room's frame is
//! never mirrored. A hallway's path is mirrored leg by leg. The net of a room shaped by its points keeps its points, and its own frame is
//! mirrored; the twin has the names of its areas, so what is on them stays.
//!
//! **How one follows the other** (`follow_twins`): from the ship before a step and after it. A room that moved whole moves its twin with all
//! that is in it; sides that moved move the twin's own (moves.rs `move_sides`), so what stands by them and the doors in them go along; any other
//! shape is given to the twin whole, and so is where people can be, when that has a shape of its own. A platform's gravity height and held edges follow too. Names follow by their first part, and
//! doors, openings and windows by their place. What nobody listed doesn't follow: light, looks, what stands in a room. Linked copies follow in those too (copies_follow.rs).

use super::copies::{kind_like, leave, say_open, sets_in};
use super::copies_follow::{follow_copies, is_redrawn};
use super::contents::{read_side, side_ends, in_outline, RoomSpace, SideOf};
use super::arrange::room_sides;
use super::body_room::{body_by, take_body};
use super::corridors::EditCorridor;
use super::extent::{grown, meets, refuse, room_bounds, space_corners};
use super::given::{Outline, RoomRef};
use super::keep::made_of;
use super::links::{add_joint_like, as_it_was, remake_with_rooms, rooms_of, shape_door, JointKind, LinkPatch, LinkSpec, RemoveRoomLink, SetRoomLink, Side};
use super::make::{make_room, numbered, remake, reshape, NewShapeOpts, Remake, RemoveRoom, RemoveRoomOpts, RoomOpts, RoomPatch, RoomShape, SetRoom, SpaceShape};
use super::outer::outer_set;
use super::rim::{hold_like, is_to_space};
use super::platforms::{apart_from_room, held_edges, host_of, platform_of, with_held_edges, with_platform, Platform, PlatformOpts};
use super::moves::{and_inside, down_by, move_rooms, move_sides, with_sides, SideMoved};
use super::shape::{ceiling_at, floor_at, pieces_of};
use super::work::Work;
use crate::build::path_frames::col;
use crate::build::room_owned::{owned_states, OwnedState};
use crate::companion::drop::link_part_ids;
use crate::companion::room_look::with_key;
use crate::companion::rooms::link_frame;
use crate::companion::body::{BodyDrawing, BodyLine};
use crate::companion::{changed_keys, Ceiling, Corner, GravityArea, GravityDown, Leg, LinkEnd, OwnedJob, Piece, RoomLink, RoomLinkKind, RoomRecord, RoomsEntry, Run, Slope, Space, Text, Walked};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::model::change::merge_changes;
use crate::model::edit::{run, Cx, Done, Edit, Made, Op, State};
use crate::model::mat4::{apply_point, identity, invert_affine, multiply, Mat4};
use crate::planned::Makers;
use crate::vec3::{add, cross, distance, dot, length, lerp, sub, Vec2, Vec3};
use crate::wire::Value;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("pairRooms", |a, _| Ok(Arc::new(PairRooms { a: a.typed(0, "pairRooms: a")?, b: a.typed(1, "pairRooms: b")? })));
    makers.own("unpairRooms", |a, _| Ok(Arc::new(UnpairRooms { room: a.typed(0, "unpairRooms: room")? })));
}

/// Makes two rooms that are each other's mirror image twins. Refused for two that aren't.
#[derive(Clone)]
pub struct PairRooms {
    pub a: RoomRef,
    pub b: RoomRef,
}

/// Lets go of a room's twin: both stay as they are.
#[derive(Clone)]
pub struct UnpairRooms {
    pub room: RoomRef,
}

impl Op for PairRooms {
    fn label(&self) -> String {
        "Link mirror copies".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let (a, b) = (w.key(&self.a)?, w.key(&self.b)?);
        let (ra, rb) = (w.room(&a)?, w.room(&b)?);
        if a == b {
            return refuse(format!("{} can't be its own mirror copy: name two rooms", ra.name));
        }
        if twin_of(&w.rooms(), &a)?.as_ref() == Some(&b) {
            return Ok(Made::unchanged(before));
        }
        for (k, r) in [(&a, &ra), (&b, &rb)] {
            if let Some(other) = twin_of(&w.rooms(), k)? {
                return refuse(format!("{} has a mirror copy already, {}. Let go of that one first", r.name, w.room(&other)?.name));
            }
        }
        if !is_across(&ra, &rb) {
            return refuse(format!("{} and {} aren't each other's mirror image across the ship's middle, so they can't be mirror copies", ra.name, rb.name));
        }
        pair(&mut w, &a, &b);
        Ok(w.finish(before))
    }
}

impl Op for UnpairRooms {
    fn label(&self) -> String {
        "Unlink mirror copy".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let key = w.key(&self.room)?;
        if twin_of(&w.rooms(), &key)?.is_none() {
            return refuse(format!("{} has no mirror copy", w.room(&key)?.name));
        }
        unpair(&mut w, &key);
        Ok(w.finish(before))
    }
}

// ------------------------------------------------------------------ the list

/// The key of the ship's rooms record with its pairs of twins: a list of lists of two keys.
const TWINS: &str = "twins";

type Pair = [Text; 2];

fn pair_in(v: &Value) -> Option<Pair> {
    let Value::List(l) = v else { return None };
    let [Value::Str(a), Value::Str(b)] = &l[..] else { return None };
    Some([a.as_str().into(), b.as_str().into()])
}

fn listed_in(e: &RoomsEntry) -> &[Value] {
    match e.extra.as_ref().and_then(|x| x.get(TWINS)) {
        Some(Value::List(l)) => l,
        _ => &[],
    }
}

fn pairs_in(e: &RoomsEntry) -> Vec<Pair> {
    listed_in(e).iter().filter_map(pair_in).collect()
}

/// Puts another list in its place. What of the old one can't be read stays in it, for the version that wrote it.
fn change_list(w: &mut Work, f: impl FnOnce(&mut Vec<Value>)) {
    let mut l = listed_in(&w.rooms()).to_vec();
    let n = l.len();
    f(&mut l);
    if l.len() != n {
        let v = (!l.is_empty()).then_some(Value::List(l));
        w.change_rooms(|e| e.extra = with_key(e.extra.take(), TWINS, v));
    }
}

/// Makes two rooms of one step twins, where they are each other's mirror image. One that met something on its way and is shorter would be made as long as the other at the next change.
pub(super) fn pair(w: &mut Work, a: &Text, b: &Text) {
    let (Ok(x), Ok(y)) = (w.room(a), w.room(b)) else { return };
    if !is_across(&x, &y) {
        w.note(format!("{} and {} won't follow each other, since they aren't each other's mirror image.", x.name, y.name));
        return;
    }
    change_list(w, |l| l.push(Value::List([a, b].map(|k| Value::Str(k.to_string())).into())));
}

fn unpair(w: &mut Work, room: &Text) {
    change_list(w, |l| l.retain(|v| pair_in(v).is_none_or(|p| !p.contains(room))));
}

/// The twin of a room; None for one without.
pub fn twin_of(e: &RoomsEntry, room: &Text) -> Result<Option<Text>, SohError> {
    let other = pairs_in(e).into_iter().find(|p| p.contains(room)).map(|[a, b]| if a == *room { b } else { a });
    Ok(other.filter(|k| e.rooms.get(k).is_some()))
}

/// Ends the pair a room is in, and its place among linked copies, for an edit that gives it a shape neither can follow; `why`: what was done to it, after its name. A draft for the
/// owner's text pass.
pub(super) fn let_go(w: &mut Work, room: &Text, why: &str) -> Result<(), SohError> {
    leave(w, room, why)?;
    let name = w.room(room)?.name.clone();
    part_twins(w, room, &format!("{name} {why}"))
}

/// Ends the pair a room is in; `why`: a clause for the note.
pub(super) fn part_twins(w: &mut Work, room: &Text, why: &str) -> Result<(), SohError> {
    let Some(other) = twin_of(&w.rooms(), room)? else { return Ok(()) };
    let (a, b) = (w.room(room)?.name.clone(), w.room(&other)?.name.clone());
    unpair(w, room);
    w.note(no_longer(&a.to_string(), &b.to_string(), why));
    Ok(())
}

fn no_longer(a: &str, b: &str, why: &str) -> String {
    format!("{a} and {b} no longer follow each other: {why}.")
}

/// Copies of two twins, made in one step, are twins too where they are each other's mirror image as well.
pub(super) fn pair_copies(w: &mut Work, copies: &[(Text, Text)]) -> Result<(), SohError> {
    let copy_of = |k: &Text| copies.iter().find(|x| x.0 == *k).map(|x| x.1.clone());
    for [a, b] in pairs_in(&w.rooms()) {
        let (Some(a), Some(b)) = (copy_of(&a), copy_of(&b)) else { continue };
        if is_across(&*w.room(&a)?, &*w.room(&b)?) {
            pair(w, &a, &b);
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ the mirror image

/// How far a place may be from the other's mirror image for the two to be one.
const TWIN_FT: f64 = 0.01;

pub(super) fn over_middle(p: &Vec3) -> Vec3 {
    [-p[0] + 0.0, p[1], p[2]]
}

/// A turn and a move as they are on the other side. A frame comes out as a frame: its own x is turned about once more, so it isn't mirrored,
/// and what is given in it is mirrored in x instead.
fn across(m: &Mat4) -> Mat4 {
    std::array::from_fn(|i| if (i / 4 == 0) != (i % 4 == 0) { -m[i] + 0.0 } else { m[i] })
}

/// A closed outline mirrored in x, still running the way it did: side 0 is side 0, and the others count the other way about.
pub(super) fn outline_across(l: &[Corner]) -> Vec<Corner> {
    let n = l.len();
    (0..n).map(|j| Corner { at: [-l[(n + 1 - j) % n].at[0] + 0.0, l[(n + 1 - j) % n].at[1]], bulge: l[(n - j) % n].bulge }).collect()
}

fn piece_across(p: &Piece) -> Piece {
    let slope = |s: &Slope| Slope { x: -s.x + 0.0, ..*s };
    let ceiling = match &p.ceiling {
        Ceiling::Slope(s) => Ceiling::Slope(slope(s)),
        x => x.clone(),
    };
    Piece { outline: outline_across(&p.outline), floor: slope(&p.floor), ceiling, ..p.clone() }
}

/// A drawn space, or where people walk in one, in the frame of the room across. None for one that follows a model or the hull.
fn space_across(s: &Space) -> Option<Space> {
    Some(match s {
        Space::Pieces(l) => Space::Pieces(l.iter().map(piece_across).collect()),
        Space::Run(r) => Space::Run(run_across(r)?),
        // Its points stay as they are and its frame is mirrored, as in a room that is moved mirrored (companion/rooms.rs).
        Space::Body(b) => Space::Body(Arc::new(body_by(b, &MIRROR))),
        _ => return None,
    })
}

const MIRROR: Mat4 = [-1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

/// A hallway's path mirrored in x. Its legs keep their names; left and right are by the way people go, so those change over.
fn run_across(r: &Run) -> Option<Run> {
    let back = |x: Option<f64>| x.map(|x| -x + 0.0);
    let leg = |l: &Leg| Leg { to: over_middle(&l.to), bulge: back(l.bulge), facing: l.facing.map(|d| [-d[0] + 0.0, d[1]]), roll: back(l.roll), ..l.clone() };
    let down = match &r.down {
        Some(d) => Some(down_across(d)?),
        None => None,
    };
    Some(Run { start: over_middle(&r.start), legs: r.legs.iter().map(leg).collect(), down, shape: r.shape.as_ref().map(|s| Arc::new(s.mirrored())), ..r.clone() })
}

fn walked_across(x: &Walked) -> Option<Walked> {
    match x {
        Walked::Space(s) => space_across(s).map(|s| Walked::Space(Box::new(s))),
        x => Some(x.clone()),
    }
}

fn down_across(g: &GravityDown) -> Option<GravityDown> {
    Some(match g {
        GravityDown::Flat { dir } => GravityDown::Flat { dir: over_middle(dir) },
        GravityDown::Point { at, inward } => GravityDown::Point { at: over_middle(at), inward: *inward },
        GravityDown::Line { at, along, inward } => GravityDown::Line { at: over_middle(at), along: over_middle(along), inward: *inward },
        GravityDown::Floor => GravityDown::Floor,
        GravityDown::Curve { frame, path, closed, inward } => GravityDown::Curve {
            frame: across(frame),
            path: path.iter().map(|c| Corner { at: [-c.at[0] + 0.0, c.at[1]], bulge: c.bulge.map(|b| -b + 0.0) }).collect(),
            closed: *closed,
            inward: *inward,
        },
    })
}

/// The corners of a piece in the ship: on its floor, at its ceiling, and the bend of the side that begins there.
fn corners(r: &RoomRecord, p: &Piece) -> Vec<(Vec3, Vec3, f64)> {
    let at = |c: &Corner, z: f64| apply_point(&r.frame, &[c.at[0], c.at[1], z]);
    p.outline.iter().map(|c| (at(c, floor_at(&p.floor, &c.at)), at(c, ceiling_at(p, &c.at)), c.bulge.unwrap_or(0.0))).collect()
}

fn rise(p: &Piece) -> f64 {
    if let Ceiling::Dome { rise, .. } = p.ceiling { rise } else { 0.0 }
}

type SideKey = (Text, usize);

/// Which side of `b` is across from each side of `a`, by where they are in the ship and not by their names. None when the two aren't each other's
/// mirror image.
fn sides_across(a: &RoomRecord, b: &RoomRecord) -> Option<Vec<(SideKey, SideKey)>> {
    let (Space::Pieces(l), Space::Pieces(m)) = (&a.seen, &b.seen) else { return None };
    if l.len() != m.len() {
        return None;
    }
    let near = |p: &Vec3, q: &Vec3| distance(&over_middle(p), q) <= TWIN_FT;
    let mut left: Vec<&Piece> = m.iter().collect();
    let mut out = vec![];
    for p in l {
        let (x, n) = (corners(a, p), p.outline.len());
        let found = left.iter().enumerate().find_map(|(at, q)| {
            let y = corners(b, q);
            let fits = |k: usize| (0..n).all(|i| {
                let (j, side) = ((k + n - i) % n, (k + 2 * n - i - 1) % n);
                near(&x[i].0, &y[j].0) && near(&x[i].1, &y[j].1) && (x[i].2 - y[side].2).abs() < 1e-6
            });
            let k = if y.len() == n && (rise(p) - rise(q)).abs() <= TWIN_FT { (0..n).find(|k| fits(*k)) } else { None };
            k.map(|k| (at, (0..n).map(|i| ((p.id.clone(), i), (q.id.clone(), (k + 2 * n - i - 1) % n))).collect::<Vec<_>>()))
        });
        let (at, sides) = found?;
        left.remove(at);
        out.extend(sides);
    }
    Some(out)
}

/// Whether two rooms are each other's mirror image. Two platforms are, however high the rooms they stand in.
pub(super) fn is_across(a: &RoomRecord, b: &RoomRecord) -> bool {
    let (a, b) = (apart_from_room(a), apart_from_room(b));
    let (a, b): (&RoomRecord, &RoomRecord) = (&a, &b);
    match (&a.seen, &b.seen) {
        (Space::Pieces(_), _) => sides_across(a, b).is_some(),
        _ => one_place(a, b, &over_middle, TWIN_FT),
    }
}

/// A room with one of its spaces as what is seen of it, for the questions that go by that.
fn seen_as(r: &RoomRecord, s: &Space) -> Arc<RoomRecord> {
    Arc::new(RoomRecord { seen: s.clone(), ..r.clone() })
}

/// Whether where people can be in two rooms is each other's mirror image.
fn walked_is_across(a: &RoomRecord, b: &RoomRecord) -> bool {
    match (&a.walked, &b.walked) {
        (Walked::Space(x), Walked::Space(y)) => is_across(&seen_as(a, x), &seen_as(b, y)),
        (Walked::Space(_), _) | (_, Walked::Space(_)) => false,
        (x, y) => x == y,
    }
}

/// Whether two records of a room say the same of where people can be, in the room or in the ship.
fn same_walked(a: &RoomRecord, b: &RoomRecord) -> bool {
    a.walked == b.walked || matches!((&a.walked, &b.walked), (Walked::Space(x), Walked::Space(y)) if same_shape(&seen_as(a, x), &seen_as(b, y)))
}

/// A hallway told from its end to its start. None where that isn't the same hallway: a roll and a lean are told from the start on, and so is how a steep one without a down of its own stands.
fn other_way(r: &Run) -> Option<Run> {
    let level = r.legs.iter().all(|l| (l.to[2] - r.start[2]).abs() < 1e-6);
    if r.down.is_none() && !level || r.legs.iter().any(|l| l.facing.is_some() || l.roll.is_some_and(|x| x != 0.0)) {
        return None;
    }
    let from = |i: usize| if i == 0 { r.start } else { r.legs[i - 1].to };
    let legs = (0..r.legs.len()).rev().map(|i| Leg { to: from(i), bulge: r.legs[i].bulge.map(|b| -b), ..r.legs[i].clone() }).collect();
    Some(Run { start: r.legs.last()?.to, legs, shape: r.shape.as_ref().map(|s| Arc::new(s.backward())), ..r.clone() })
}

/// Whether two hallways, or two rooms shaped by their points, are one in the ship once the first is taken through `by`, which is the mirror or leaves it.
fn one_place(a: &RoomRecord, b: &RoomRecord, by: &dyn Fn(&Vec3) -> Vec3, near: f64) -> bool {
    let mirrored = by(&[1.0, 0.0, 0.0])[0] < 0.0;
    match (&a.seen, &b.seen) {
        (Space::Run(x), Space::Run(y)) => {
            let at = |p: &Vec3, q: &Vec3| distance(&by(&apply_point(&a.frame, p)), &apply_point(&b.frame, q)) <= near;
            let turn = |m: Option<f64>, n: Option<f64>| (if mirrored { -m.unwrap_or(0.0) } else { m.unwrap_or(0.0) } - n.unwrap_or(0.0)).abs() < 1e-6;
            // A way as the difference of two places.
            let way = |f: &Mat4, v: &Vec3| sub(&apply_point(f, v), &apply_point(f, &[0.0; 3]));
            let along = |v: &Vec3, w: &Vec3| distance(&by(&way(&a.frame, v)), &way(&b.frame, w)) < 1e-6;
            // A bend turns about the frame's own z, and a path in a plane is the same told with that the other way: then its bends are too.
            let [up, turned] = [1.0, -1.0].map(|z| along(&[0.0, 0.0, z], &[0.0, 0.0, 1.0]));
            let bend = |m: Option<f64>, n: Option<f64>| turn(if up { m } else { m.map(|x| -x) }, n);
            let facing = |m: Option<Vec2>, n: Option<Vec2>| match (m, n) {
                (None, None) => true,
                (Some(m), Some(n)) => along(&[m[0], m[1], 0.0], &[n[0], n[1], 0.0]),
                _ => false,
            };
            let down = |x: &Run, y: &Run| match (&x.down, &y.down) {
                (None, None) | (Some(GravityDown::Floor), Some(GravityDown::Floor)) => true,
                (Some(GravityDown::Flat { dir }), Some(GravityDown::Flat { dir: e })) => along(dir, e),
                (Some(GravityDown::Point { at: p, inward: i }), Some(GravityDown::Point { at: q, inward: j })) => i == j && at(p, q),
                // An axis is the same whichever way it is told.
                (Some(GravityDown::Line { at: p, along: v, inward: i }), Some(GravityDown::Line { at: q, along: w, inward: j })) => i == j && at(p, q) && (along(v, w) || along(&v.map(|x| -x), w)),
                // By its own path, in a frame that goes along.
                (Some(x @ GravityDown::Curve { .. }), Some(y)) => if mirrored { down_across(x).as_ref() == Some(y) } else { x == y },
                _ => false,
            };
            let same = |x: &Run, y: &Run| {
                let size = (x.width - y.width).abs() < 1e-6 && (x.height - y.height).abs() < 1e-6 && x.closed == y.closed;
                let legs = x.legs.len() == y.legs.len() && x.legs.iter().zip(&y.legs).all(|(l, m)| l.jog == m.jog && at(&l.to, &m.to) && bend(l.bulge, m.bulge) && turn(l.roll, m.roll) && facing(l.facing, m.facing));
                size && legs && down(x, y) && (up || turned && x.down.is_some()) && at(&x.start, &y.start)
            };
            // Two box rooms made as twins both run the same way in the ship once they are bent, and not each the mirror image of the other's.
            same(x, y) || mirrored && other_way(y).is_some_and(|y| same(x, &y))
        }
        (Space::Body(x), Space::Body(y)) => {
            let (f, g) = (multiply(&a.frame, &x.frame), multiply(&b.frame, &y.frame));
            let at = |p: &Vec3, q: &Vec3| distance(&by(&apply_point(&f, p)), &apply_point(&g, q)) <= near;
            // One has the other's names (body_room.rs `take_body`), and two that were made as twins have the same.
            let point = |id: u32| x.points.iter().find(|p| p.id == id).zip(y.points.iter().find(|p| p.id == id));
            let handles = |l: &BodyLine, m: &BodyLine| match (l.handles, m.handles) {
                (None, None) => true,
                (Some(h), Some(k)) => (0..2).all(|i| point(l.ends[i]).is_some_and(|(p, q)| at(&add(&p.at, &h[i]), &add(&q.at, &k[i])))),
                _ => false,
            };
            let points = x.points.len() == y.points.len() && x.points.iter().all(|p| point(p.id).is_some_and(|(p, q)| p.corner == q.corner && at(&p.at, &q.at)));
            let line = |l: &BodyLine| y.lines.iter().find(|m| m.id == l.id).is_some_and(|m| l.ends == m.ends && l.straight == m.straight && l.hard == m.hard && l.steps == m.steps && handles(l, m));
            points && x.lines.len() == y.lines.len() && x.lines.iter().all(line) && x.areas == y.areas && x.steps == y.steps
        }
        _ => false,
    }
}

/// Whether two records of a room are of one shape in one place.
fn same_shape(a: &Arc<RoomRecord>, b: &Arc<RoomRecord>) -> bool {
    if Arc::ptr_eq(a, b) || a.frame == b.frame && a.seen == b.seen {
        return true;
    }
    let (a, b) = (apart_from_room(a), apart_from_room(b));
    let (a, b): (&RoomRecord, &RoomRecord) = (&a, &b);
    let (Space::Pieces(l), Space::Pieces(m)) = (&a.seen, &b.seen) else { return one_place(a, b, &|p| *p, 1e-6) };
    let same = |p: &Piece, q: &Piece| {
        let (x, y) = (corners(a, p), corners(b, q));
        x.len() == y.len() && rise(p) == rise(q) && x.iter().zip(&y).all(|(c, d)| distance(&c.0, &d.0) < 1e-6 && distance(&c.1, &d.1) < 1e-6 && (c.2 - d.2).abs() < 1e-9)
    };
    l.len() == m.len() && l.iter().zip(m).all(|(p, q)| same(p, q))
}

/// From where to where across the ship a drawn room lies.
pub(super) fn reach(r: &RoomRecord) -> [f64; 2] {
    let all: Vec<f64> = match &r.seen {
        Space::Pieces(l) => l.iter().flat_map(|p| corners(r, p)).flat_map(|c| [c.0[0], c.1[0]]).collect(),
        s => space_corners(None, &r.frame, s).iter().map(|p| p[0]).collect(),
    };
    all.into_iter().fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], x| [lo.min(x), hi.max(x)])
}

// ------------------------------------------------------------------ names

/// What a twin's name ends in, by the side it is on: x is to starboard.
const SIDES: [&str; 2] = [", starboard", ", port"];

fn side_of(r: &RoomRecord) -> &'static str {
    let [lo, hi] = reach(r);
    SIDES[usize::from(lo + hi < 0.0)]
}

/// A name without the side at its end.
fn without_side(name: &str) -> &str {
    SIDES.iter().find_map(|s| name.strip_suffix(s)).filter(|n| !n.trim().is_empty()).unwrap_or(name)
}

// ------------------------------------------------------------------ made as two

/// `makeRoom` with `twin`: the room, and its mirror image on the ship's other side, as twins. The two are called by one name and their sides. A platform's mirror image stands in the twin of
/// its room, or in that room itself; where it has none there, as when it lies across the middle or goes from wall to wall, the one platform is made.
pub(super) fn make_twins(w: &mut Work, shape: &RoomShape, o: &RoomOpts) -> Result<(), SohError> {
    let (seen, frame) = shape.space("p1")?;
    let frame = frame.unwrap_or_else(identity);
    let walked = shape.walked().cloned();
    let there = walked.as_ref().map(walked_across);
    let down = |g: &GravityArea| down_across(&g.down).map(|down| GravityArea { down, ..g.clone() });
    let gravity = o.gravity.as_ref().map(|l| l.iter().map(down).collect::<Option<Vec<_>>>());
    let (Some(mirrored), false, false) = (space_across(&seen), there == Some(None), gravity == Some(None)) else {
        return refuse("only a room that is drawn can be made on both sides of the ship at once, not one of a model or the hull's inside");
    };
    let across_x: Vec<f64> = if !matches!(seen, Space::Pieces(_)) { space_corners(None, &frame, &seen).iter().map(|p| p[0]).collect() } else { pieces_of(&seen).iter().flat_map(|p| p.outline.iter().map(|c| apply_point(&frame, &[c.at[0], c.at[1], floor_at(&p.floor, &c.at)])[0])).collect() };
    let [lo, hi] = across_x.iter().fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], x| [lo.min(*x), hi.max(*x)]);
    let over_middle = lo < -TWIN_FT && hi > TWIN_FT;
    let mut there_too = o.platform.clone();
    if let Some(p) = &mut there_too {
        let at = w.key(&p.room)?;
        let host = host_of(&w.rooms(), &at).unwrap_or(at);
        let twin = twin_of(&w.rooms(), &host)?;
        if twin.is_none() && (over_middle || p.whole == Some(true)) {
            return make_room(w, shape, &RoomOpts { twin: None, ..o.clone() }).map(|_| ());
        }
        // The joint is on this side.
        *p = PlatformOpts { room: RoomRef::Key(twin.unwrap_or(host)), joint: None, ..p.clone() };
    }
    if over_middle {
        return refuse("a room that lies across the ship's middle has no mirror copy on the other side");
    }
    let given = o.name.as_ref().map_or_else(|| if o.platform.is_some() { "Platform" } else { "Room" }.to_owned(), Text::to_string);
    let used: Vec<String> = w.rooms().rooms.values().map(|r| r.name.to_string().to_lowercase()).collect();
    let name = numbered(without_side(&given), &|n| SIDES.iter().any(|s| used.contains(&format!("{n}{s}").to_lowercase())));
    let side = usize::from(lo + hi < 0.0);
    let named = |i: usize| Some(Text::from(format!("{name}{}", SIDES[i])));
    // An empty name is refused by `make_room`, in its words.
    let names = if given.trim().is_empty() { [o.name.clone(), o.name.clone()] } else { [named(side), named(1 - side)] };
    let [here, beyond] = names;
    let a = make_room(w, &RoomShape::Space(SpaceShape { seen, walked, frame: Some(frame) }), &RoomOpts { name: here, twin: None, ..o.clone() })?;
    let opts = RoomOpts { name: beyond, twin: None, gravity: gravity.flatten(), platform: there_too, ..o.clone() };
    let b = make_room(w, &RoomShape::Space(SpaceShape { seen: mirrored, walked: there.flatten(), frame: Some(across(&frame)) }), &opts)?;
    pair(w, &a, &b);
    Ok(())
}

// ------------------------------------------------------------------ after a step

/// A step that somebody made, with what it did to one of two twins done to the other. The document asks it once a step
/// (model/document.rs), before `follow_ground`, so an undo takes both back; a preview doesn't, so what shows one sends both.
/// Where both were changed and are mirror images already, nothing is done. A twin that can't take the change ends the pair with a
/// note, and the user's own change stands.
///
/// It costs nothing on a ship without twins, and next to nothing at a step that changes no record and no part of theirs.
pub fn follow_twins(before: &State, done: Done) -> Result<Done, SohError> {
    let has_pairs = |s: &State| s.companion().rooms.as_ref().is_some_and(|e| !pairs_in(e).is_empty());
    let has_copies = |s: &State| s.companion().rooms.as_ref().is_some_and(|e| !sets_in(e).is_empty());
    // Linked copies first, so that a copy's twin follows what its copies gave it.
    let mut done = follow_copies(before, done)?;
    if !has_pairs(&done.state) {
        return Ok(done);
    }
    // What a twin was given goes to its copies, and theirs to their twins: each time only what the time before did, so it ends when that was nothing.
    let mut from = before.clone();
    for _ in 0..ROUNDS {
        let copied = done.state.clone();
        done = follow_pairs(&from, done)?;
        if done.state.same(&copied) || !has_copies(&done.state) {
            break;
        }
        let paired = done.state.clone();
        done = follow_copies(&copied, done)?;
        if done.state.same(&paired) {
            break;
        }
        from = paired;
    }
    done.told.companion = changed_keys(before.companion(), done.state.companion());
    Ok(done)
}

/// How often a change goes to and fro between twins and linked copies: a room, its twin, that one's copies and their twins are two.
const ROUNDS: usize = 4;

fn follow_pairs(before: &State, mut done: Done) -> Result<Done, SohError> {
    let (Some(was), Some(now)) = (before.companion().rooms.clone(), done.state.companion().rooms.clone()) else { return Ok(done) };
    let same = Arc::ptr_eq(&was, &now) && done.state.design().parts.same(&before.design().parts);
    // A pair made in this step is two mirror images already.
    let had = pairs_in(&was);
    let mut pairs: Vec<Pair> = pairs_in(&now).into_iter().filter(|p| had.contains(p)).collect();
    if same || pairs.is_empty() {
        return Ok(done);
    }
    let user = done.state.clone();
    // A pair of rooms before the pairs that stand in them, which go along with it.
    pairs.sort_by_cached_key(|p| std::cmp::Reverse(and_inside(&now, p.to_vec()).len()));
    for p in &pairs {
        one_pair(before, &user, p, &mut done)?;
    }
    joints(before, &user, &mut done)?;
    done.told.companion = changed_keys(before.companion(), done.state.companion());
    Ok(done)
}

/// Runs an edit on the step so far, as part of it.
pub(super) fn also(done: &mut Done, op: impl Op + 'static) -> Result<(), SohError> {
    let x = run(&Edit::internal(Arc::new(op)), &done.state, &mut Cx::default())?;
    take(done, x);
    Ok(())
}

pub(super) fn take(done: &mut Done, x: Done) {
    if x.state.same(&done.state) {
        return;
    }
    done.told = merge_changes(&done.told, &x.told);
    done.state = x.state;
    done.removed_here.extend(x.removed_here);
    done.motions.extend(x.motions);
    done.copies.extend(x.copies);
}

/// Ends a pair; `why`: a clause for the note, none where nothing is left to say.
struct Ends {
    pair: Pair,
    why: Option<String>,
}

impl Op for Ends {
    fn label(&self) -> String {
        "Unlink mirror copy".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        unpair(&mut w, &self.pair[0]);
        if let Some(why) = &self.why {
            let name = |k: &Text| w.room(k).map_or_else(|_| k.to_string(), |r| r.name.to_string());
            let said = no_longer(&name(&self.pair[0]), &name(&self.pair[1]), why);
            w.note(said);
        }
        Ok(w.finish(before))
    }
}

pub(super) fn room_in(s: &State, key: &Text) -> Option<Arc<RoomRecord>> {
    s.companion().rooms.as_ref()?.rooms.get(key).cloned()
}

/// What a refusal says, as the end of a sentence.
pub(super) fn clause(e: &SohError) -> String {
    e.message.trim_end_matches(" Nothing was changed.").trim_end_matches('.').to_owned()
}

/// One pair after a step. `user`: the ship as the user's own edit left it.
fn one_pair(before: &State, user: &State, p: &Pair, done: &mut Done) -> Result<(), SohError> {
    let [a, b] = p;
    let ends = |done: &mut Done, why: Option<String>| also(done, Ends { pair: p.clone(), why });
    let (Some(a0), Some(b0)) = (room_in(before, a), room_in(before, b)) else { return ends(done, None) };
    // One that stood in a room went with it, when that room's own mirror copy was deleted.
    if p.iter().any(|k| room_in(user, k).is_some() && room_in(&done.state, k).is_none()) {
        return ends(done, None);
    }
    let (a1, b1) = match (room_in(user, a), room_in(user, b)) {
        (Some(x), Some(y)) => (x, y),
        (None, None) => return ends(done, None),
        (x, _) => {
            // One was deleted, so the other goes, with as much of what stood in it.
            let (gone, left) = if x.is_none() { (a, b) } else { (b, a) };
            let (went, stays) = (room_in(before, gone).map(|r| r.name.clone()), room_in(user, left).map(|r| r.name.clone()));
            let opts = deleted_how(before, user, gone)?;
            also(done, RemoveRoom { room: RoomRef::Key(left.clone()), opts })?;
            if let (Some(went), Some(stays)) = (went, stays) {
                done.told.notes.push(format!("{stays} was deleted with its mirror copy, {went}."));
            }
            return ends(done, None);
        }
    };
    for (k, r0, r1) in [(a, &a0, &a1), (b, &b0, &b1)] {
        if !matches!(r1.seen, Space::Pieces(_) | Space::Run(_) | Space::Body(_)) {
            return ends(done, Some(format!("{} has a model for its walls now, or the hull's inside", r1.name)));
        }
        if changed_by_hand(before, user, k, r0, r1)? {
            return ends(done, Some(format!("a surface of {} was changed by hand", r1.name)));
        }
    }
    let across_now = is_across(&a1, &b1);
    if !across_now || !walked_is_across(&a1, &b1) {
        let same = |x: &Arc<RoomRecord>, y: &Arc<RoomRecord>| same_shape(x, y) && same_walked(x, y);
        let changed = match (same(&a0, &a1), same(&b0, &b1)) {
            (true, true) => None,
            // Where people can be was each one's own already.
            (false, false) if across_now && !walked_is_across(&a0, &b0) => None,
            (false, false) => return ends(done, Some("both were changed, and they aren't each other's mirror image any more".to_owned())),
            (false, true) => Some((a, b, &a0, &a1)),
            (true, false) => Some((b, a, &b0, &b1)),
        };
        if let Some((from, to, was, is)) = changed {
            match shape_across(done, before, from, to, was, is) {
                // What the other can't take leaves it as it was.
                Err(why) => return ends(done, Some(clause(&why))),
                Ok(l) => l.into_iter().for_each(|x| take(done, x)),
            }
        }
    }
    if let Err(why) = marks_across(p, [&a0, &b0], [&a1, &b1], done) {
        return ends(done, Some(clause(&why)));
    }
    names_across(p, [&a0, &b0], [&a1, &b1], done)?;
    Ok(())
}

/// How a room was deleted, read from what is left of it: whether what stood in it went, and what others made of it.
fn deleted_how(before: &State, user: &State, room: &Text) -> Result<RemoveRoomOpts, SohError> {
    let Some(r) = room_in(before, room) else { return Ok(RemoveRoomOpts::default()) };
    let own = super::contents::own_parts(&r);
    let of_links: Vec<_> = before.companion().rooms.iter().flat_map(|e| e.links.values()).flat_map(|l| link_part_ids(l).collect::<Vec<_>>()).collect();
    let gone = |id: &crate::format::parts::PartId| user.design().parts.held(*id).is_none();
    let stood: Vec<_> = super::contents::room_contents(before.design(), before.companion(), room)?.into_iter().filter(|b| b.why != super::contents::Why::Own && !of_links.contains(&b.part)).map(|b| b.part).collect();
    let users: Vec<_> = r.parts.iter().filter(|p| p.users).filter_map(|p| p.part).filter(|id| own.contains(id)).collect();
    Ok(RemoveRoomOpts { contents: Some(!stood.is_empty() && stood.iter().all(gone)), parts: Some(!users.is_empty() && users.iter().all(gone)) })
}

/// Whether a step changed some of a room's walls by hand, or took one away: its record says another shape than they have, and didn't before.
fn changed_by_hand(before: &State, user: &State, key: &Text, was: &RoomRecord, is: &RoomRecord) -> Result<bool, SohError> {
    let shapes = |j: OwnedJob| matches!(j, OwnedJob::Surfaces | OwnedJob::Walked);
    let rev = |s: &State, id| s.design().parts.held(id).map(|p| p.rev);
    // Only a part that isn't the one it was can have been; paint makes another of it too, and is told apart below.
    let touched = was.parts.iter().filter(|p| shapes(p.job) && !p.users).filter_map(|p| p.part).any(|id| rev(before, id) != rev(user, id));
    if !touched {
        return Ok(false);
    }
    let count = |s: &State| -> Result<usize, SohError> { Ok(owned_states(s.design(), s.companion(), &key.to_string())?.iter().filter(|x| shapes(x.job) && matches!(x.state, OwnedState::Edited | OwnedState::Deleted)).count()) };
    Ok(!is.parts.is_empty() && count(user)? > count(before)?)
}

// ------------------------------------------------------------------ outline, place, height, floor

/// Moves a room as its twin was moved, and then those of its sides that the twin's were.
struct Follow {
    /// Before the step.
    start: State,
    from: Text,
    to: Text,
}

impl Op for Follow {
    fn label(&self) -> String {
        "Change the mirror copy".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let (Some(was), Some(twin)) = (room_in(&self.start, &self.from), room_in(&self.start, &self.to)) else { return Ok(Made::unchanged(before)) };
        let (is, here) = (w.room(&self.from)?, w.room(&self.to)?);
        let m = multiply(&is.frame, &invert_affine(&was.frame)?);
        // One drawn anew in another frame, such as one that was bent up, went nowhere: `shape_across` gives the twin its shape.
        if m.iter().zip(identity()).any(|(x, y)| (x - y).abs() > 1e-9) && !is_redrawn(&was, &is) {
            // One that went along with the room it stands in has only the rest of the way to go, and what stands in it too.
            let there = if here.frame == twin.frame { across(&m) } else { multiply(&multiply(&across(&m), &twin.frame), &invert_affine(&here.frame)?) };
            if there.iter().zip(identity()).any(|(x, y)| (x - y).abs() > 1e-9) {
                let rooms = and_inside(&w.rooms(), vec![self.to.clone()]);
                move_rooms(&mut w, &rooms.into_iter().map(|k| (k, there)).collect::<Vec<_>>())?;
            }
        }
        // Nor do its sides go twice, where they went with its room's.
        if let (Some(moved), Some(map), true) = (sides_moved(&was, &is), sides_across(&was, &twin), here.seen == twin.seen) {
            let there = |side: &Text| match read_side(side) {
                Some(SideOf::Wall { piece, side }) => map.iter().find(|(s, _)| *s == (piece.clone(), side)).map(|(_, (piece, side))| Text::from(format!("{piece}.{side}"))),
                _ => Some(side.clone()),
            };
            let moves: Vec<SideMoved> = moved.iter().filter_map(|(side, by_ft)| Some(SideMoved { room: self.to.clone(), side: there(side)?, by_ft: *by_ft })).collect();
            if !moves.is_empty() {
                move_sides(&mut w, &moves, &NewShapeOpts::default())?;
            }
        }
        Ok(w.finish(before))
    }
}

/// How far each side of a room went, when that is all that makes one of its records of the other. None when it isn't.
fn sides_moved(was: &RoomRecord, is: &RoomRecord) -> Option<Vec<(Text, f64)>> {
    // A Whole Floor's are where its room's are.
    if platform_of(is).is_some_and(|p| p.whole) {
        return Some(vec![]);
    }
    let (Space::Pieces(l), Space::Pieces(m)) = (&was.seen, &is.seen) else { return None };
    if l.len() != m.len() || l.iter().zip(m).any(|(p, q)| p.id != q.id || p.outline.len() != q.outline.len()) {
        return None;
    }
    let mut out: Vec<(Text, f64)> = vec![];
    for (p, q) in l.iter().zip(m) {
        for i in 0..p.outline.len() {
            let (_, _, way) = side_ends(p, i)?;
            let off = |k: usize| {
                let (a, b): (Vec2, Vec2) = (p.outline[k % p.outline.len()].at, q.outline[k % p.outline.len()].at);
                (b[0] - a[0]) * way[0] + (b[1] - a[1]) * way[1]
            };
            if (off(i) - off(i + 1)).abs() > 1e-6 {
                return None;
            }
            if off(i).abs() > 1e-9 {
                out.push((Text::from(format!("{}.{i}", p.id)), off(i)));
            }
        }
    }
    let top = |p: &Piece| match p.ceiling {
        Ceiling::Slope(s) => s.z,
        Ceiling::Dome { z, .. } => z,
    };
    let (p, q) = (l.first()?, m.first()?);
    let levels = [("floor", p.floor.z - q.floor.z), ("ceiling", top(q) - top(p))];
    // How high a platform's space goes is its room's to say.
    out.extend(levels.into_iter().filter(|x| x.1.abs() > 1e-9 && (x.0 == "floor" || platform_of(is).is_none())).map(|(side, by)| (Text::from(side), by)));
    // Done to the old one, it has to give the new one.
    let sides: Vec<(&Text, f64)> = out.iter().map(|(s, by)| (s, *by)).collect();
    let made = Arc::new(RoomRecord { seen: with_sides(was, &sides).ok()?.0, ..was.clone() });
    same_shape(&made, &Arc::new(RoomRecord { frame: was.frame, ..is.clone() })).then_some(out)
}

/// Draws a room anew in another frame, where it stands. `walked`: None leaves where people can be; `gravity`, in the new frame: None leaves it.
pub(super) struct Redraw {
    pub room: Text,
    pub seen: Space,
    pub walked: Option<Walked>,
    pub frame: Mat4,
    pub gravity: Option<Vec<GravityArea>>,
}

impl Op for Redraw {
    fn label(&self) -> String {
        "Reshape room".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        if let Some(gravity) = &self.gravity {
            // The down first, said in the frame it still has, so that the room is walked by it when it is made. A flat one is the floor's own, whatever the frame.
            let r = w.room(&self.room)?;
            let back = multiply(&invert_affine(&r.frame)?, &self.frame);
            let down = |d: &GravityDown| if matches!(d, GravityDown::Flat { .. }) { d.clone() } else { down_by(d, &back) };
            let gravity = gravity.iter().map(|g| GravityArea { down: down(&g.down), ..g.clone() }).collect();
            w.set_room(&self.room, RoomRecord { gravity, ..(*r).clone() });
        }
        let shape = RoomShape::Space(SpaceShape { seen: self.seen.clone(), walked: self.walked.clone(), frame: Some(self.frame) });
        reshape(&mut w, &self.room, &shape, &NewShapeOpts::default())?;
        Ok(w.finish(before))
    }
}

/// Gives a room the net of another, for a twin and for linked copies: `net` in the room's own frame.
pub(super) struct TakeBody {
    pub room: Text,
    pub net: Arc<BodyDrawing>,
}

impl Op for TakeBody {
    fn label(&self) -> String {
        "Change the mirror copy".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        take_body(&mut w, &self.room, &self.net)?;
        Ok(w.finish(before))
    }
}

/// The edits that give `to` the mirror image of the shape `from` has now, run one after another on the step so far. Refused where one of
/// them is, and where the room would then run into another that it stood clear of.
fn shape_across(done: &Done, before: &State, from: &Text, to: &Text, was: &Arc<RoomRecord>, is: &Arc<RoomRecord>) -> Result<Vec<Done>, SohError> {
    // Where people can be goes along where the two had it alike, or when it alone was changed.
    let walks = room_in(before, to).is_some_and(|t| walked_is_across(was, &t)) || !same_walked(was, is) && same_shape(was, is);
    let down = if was.gravity == is.gravity { None } else { is.gravity.iter().map(|g| down_across(&g.down).map(|down| GravityArea { down, ..g.clone() })).collect::<Option<Vec<_>>>() };
    let there = across(&is.frame);
    let mut out: Vec<Done> = vec![];
    let start = done.state.clone();
    let x = run(&Edit::internal(Arc::new(Follow { start: before.clone(), from: from.clone(), to: to.clone() })), &start, &mut Cx::default())?;
    let mut s = x.state.clone();
    out.push(x);
    let mirrored = |s: &State| room_in(s, to).is_some_and(|r| is_across(is, &r));
    if !mirrored(&s) {
        let twin = room_in(&s, to).ok_or_else(|| SohError::new("the mirror copy is gone"))?;
        let Some(mut seen) = space_across(&is.seen) else { return refuse("it isn't drawn") };
        // One outline in the place of one is the same piece, with what was done to its walls.
        if let (Space::Pieces(l), [own]) = (&mut seen, pieces_of(&twin.seen)) {
            if let [p] = &mut l[..] {
                p.id = own.id.clone();
            }
        }
        let room = RoomRef::Key(to.clone());
        let mut down = down;
        let op: Arc<dyn Op> = match (seen, &twin.seen) {
            // From the frame the mirrored room has to the twin's own, which stays.
            (Space::Body(b), _) => Arc::new(TakeBody { room: to.clone(), net: Arc::new(body_by(&b, &multiply(&invert_affine(&twin.frame)?, &there))) }),
            // Its doors go along with its ends and its legs.
            (Space::Run(r), Space::Run(_)) if there.iter().zip(&twin.frame).all(|(x, y)| (x - y).abs() < 1e-9) => Arc::new(EditCorridor { room, run: r, opts: NewShapeOpts::default() }),
            (seen, _) => {
                let walked = if let Walked::Space(_) = &is.walked { walked_across(&is.walked) } else { None };
                Arc::new(Redraw { room: to.clone(), seen, walked, frame: there, gravity: down.take() })
            }
        };
        let x = run(&Edit::internal(op), &s, &mut Cx::default())?;
        s = x.state.clone();
        out.push(x);
        // A down that was set with the shape, as a hallway's that was bent up to a drum.
        if let Some(gravity) = down {
            let patch = RoomPatch { gravity: Some(gravity), ..RoomPatch::default() };
            let x = run(&Edit::internal(Arc::new(SetRoom { room: RoomRef::Key(to.clone()), patch })), &s, &mut Cx::default())?;
            s = x.state.clone();
            out.push(x);
        }
    }
    if !mirrored(&s) {
        return refuse("the other can't have the same shape");
    }
    if let Some(own) = room_in(&s, to).filter(|own| walks && !walked_is_across(is, own)) {
        match walked_across(&is.walked) {
            // Fitted to a model, and only its room was moved.
            None if was.walked == is.walked => {}
            None => return refuse("where people can be in it follows a model"),
            Some(walked) => {
                let here = there.iter().zip(&own.frame).all(|(x, y)| (x - y).abs() < 1e-9);
                let seen = if here { Some(own.seen.clone()) } else { space_across(&is.seen) };
                let Some(seen) = seen else { return refuse("it isn't drawn") };
                let x = run(&Edit::internal(Arc::new(Redraw { room: to.clone(), seen, walked: Some(walked), frame: if here { own.frame } else { there }, gravity: None })), &s, &mut Cx::default())?;
                s = x.state.clone();
                out.push(x);
            }
        }
    }
    if let Some(other) = runs_into(&start, &s, from, to)? {
        return refuse(format!("the other would run into {other}"));
    }
    Ok(out)
}

/// The name of a room that `to` shares a place with after a change and didn't before, unless its twin does the same on its own side.
fn runs_into(start: &State, now: &State, from: &Text, to: &Text) -> Result<Option<Text>, SohError> {
    let (Some(e), Some(was)) = (&now.companion().rooms, &start.companion().rooms) else { return Ok(None) };
    let (Some(r), Some(r0), Some(own)) = (e.rooms.get(to), was.rooms.get(to), e.rooms.get(from)) else { return Ok(None) };
    for (k, o) in e.rooms.iter().filter(|(k, o)| *k != to && !o.inside.contains(to) && !r.inside.contains(k)) {
        if !share_a_place(now.design(), r, o)? || was.rooms.get(k).is_some_and(|x| share_a_place(start.design(), r0, x).unwrap_or(false)) {
            continue;
        }
        let across = twin_of(e, k)?.and_then(|t| e.rooms.get(&t).cloned()).unwrap_or_else(|| o.clone());
        if k == from || !share_a_place(now.design(), own, &across)? {
            return Ok(Some(o.name.clone()));
        }
    }
    Ok(None)
}

/// How far inside a wall a place is asked about: rooms meet at their walls.
const INSIDE_FT: f64 = 0.15;

/// Whether two rooms have some place in common, asked a foot apart along the walls of each, just inside them.
fn share_a_place(d: &Arc<Design>, a: &RoomRecord, b: &RoomRecord) -> Result<bool, SohError> {
    let (Some(x), Some(y)) = (room_bounds(Some(d), a), room_bounds(Some(d), b)) else { return Ok(false) };
    if !meets(&grown(&x, -INSIDE_FT), &y) {
        return Ok(false);
    }
    let (x, y) = (RoomSpace::new(d, a)?, RoomSpace::new(d, b)?);
    Ok(places_in(a, &x)?.iter().any(|p| y.holds(p)) || places_in(b, &y)?.iter().any(|p| x.holds(p)))
}

fn places_in(r: &RoomRecord, own: &RoomSpace) -> Result<Vec<Vec3>, SohError> {
    let mut out = vec![];
    if matches!(r.seen, Space::Run(_) | Space::Body(_)) {
        // Along its sides as they are drawn, each triangle by places that far apart at most.
        const APART_FT: f64 = 4.0;
        for t in room_sides(r)?.iter().flat_map(|s| &s.tris) {
            let (u, v) = (sub(&t[1], &t[0]), sub(&t[2], &t[0]));
            let n = cross(&u, &v);
            let big = length(&n);
            if big < 1e-6 {
                continue;
            }
            let long = length(&u).max(length(&v)).max(distance(&t[1], &t[2]));
            let steps = (long / APART_FT).ceil().clamp(1.0, 12.0) as usize;
            for i in 0..steps {
                for j in 0..steps - i {
                    let [a, b] = [i, j].map(|k| (k as f64 + 1.0 / 3.0) / steps as f64);
                    out.push(std::array::from_fn(|k| t[0][k] + u[k] * a + v[k] * b + n[k] / big * INSIDE_FT));
                }
            }
        }
        out.retain(|p| own.holds(p));
        return Ok(out);
    }
    for p in pieces_of(&r.seen) {
        for i in 0..p.outline.len() {
            let Some((a, b, way)) = side_ends(p, i) else { continue };
            let long = distance(&[a[0], a[1], 0.0], &[b[0], b[1], 0.0]);
            let n = long.ceil().max(1.0);
            for k in 0..n as usize {
                let q = lerp(&[a[0], a[1], 0.0], &[b[0], b[1], 0.0], (k as f64 + 0.5) / n);
                let at: Vec2 = [q[0] - way[0] * INSIDE_FT, q[1] - way[1] * INSIDE_FT];
                if !in_outline(p, &at) {
                    continue;
                }
                let (lo, hi) = (floor_at(&p.floor, &at), ceiling_at(p, &at));
                out.extend([lo + INSIDE_FT, (lo + hi) / 2.0, hi - INSIDE_FT].map(|z| apply_point(&r.frame, &[at[0], at[1], z])));
            }
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------ what a platform is told

/// Gives a platform how high its gravity goes, and the edges of it that are held.
struct TakeMarks {
    room: Text,
    mark: Platform,
    held: Vec<Text>,
}

impl Op for TakeMarks {
    fn label(&self) -> String {
        "Change the mirror copy".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let r = w.room(&self.room)?;
        w.set_room(&self.room, RoomRecord { extra: with_held_edges(with_platform(r.extra.clone(), Some(&self.mark)), &self.held), ..(*r).clone() });
        remake(&mut w, &Remake { rooms: vec![self.room.clone()], ..Remake::default() })?;
        Ok(w.finish(before))
    }
}

/// The gravity height that a platform was given, and the edges of it that were held or let go, are the other's too. Its sides are told by where they are, since the two don't call them alike.
fn marks_across(p: &Pair, was: [&Arc<RoomRecord>; 2], is: [&Arc<RoomRecord>; 2], done: &mut Done) -> Result<(), SohError> {
    let first = match [0, 1].map(|i| (platform_of(was[i]), held_edges(was[i])) != (platform_of(is[i]), held_edges(is[i]))) {
        [true, false] => 0,
        [false, true] => 1,
        _ => return Ok(()),
    };
    let (was, is) = (was[first], is[first]);
    let Some(other) = room_in(&done.state, &p[1 - first]) else { return Ok(()) };
    let (Some(given), Some(own), Some(map)) = (platform_of(is), platform_of(&other), sides_across(is, &other)) else { return Ok(()) };
    let there = |side: &Text| match read_side(side) {
        Some(SideOf::Wall { piece, side }) => map.iter().find(|(s, _)| *s == (piece.clone(), side)).map(|(_, (piece, side))| Text::from(format!("{piece}.{side}"))),
        _ => None,
    };
    let mark = if platform_of(was) == Some(given) { own } else { given };
    let held = if held_edges(was) == held_edges(is) { held_edges(&other) } else { held_edges(is).iter().filter_map(there).collect() };
    if mark != own || held != held_edges(&other) {
        also(done, TakeMarks { room: p[1 - first].clone(), mark, held })?;
    }
    Ok(())
}

// ------------------------------------------------------------------ names, doors

/// A new name for one is the other's too, each with its own side at the end.
fn names_across(p: &Pair, was: [&Arc<RoomRecord>; 2], is: [&Arc<RoomRecord>; 2], done: &mut Done) -> Result<(), SohError> {
    let first = match [0, 1].map(|i| was[i].name != is[i].name) {
        [true, false] => 0,
        [false, true] => 1,
        _ => return Ok(()),
    };
    let name = is[first].name.to_string();
    // The one that was renamed first: with the wrong side at its end, it has the other's name.
    for k in [&p[first], &p[1 - first]] {
        let Some(r) = room_in(&done.state, k) else { continue };
        let own = Text::from(format!("{}{}", without_side(&name), side_of(&r)));
        if r.name != own {
            also(done, SetRoom { room: RoomRef::Key(k.clone()), patch: RoomPatch { name: Some(own), ..RoomPatch::default() } })?;
        }
    }
    Ok(())
}

pub(super) fn is_joint(l: &RoomLink) -> bool {
    matches!(l.kind, RoomLinkKind::Door | RoomLinkKind::Opening | RoomLinkKind::Window) && !l.planned
}

/// A joint's outline in the ship.
fn rim(e: &Arc<RoomsEntry>, l: &Arc<RoomLink>) -> Option<Vec<Vec3>> {
    let at = link_frame(e, l)?;
    Some(l.outline.iter().map(|c| apply_point(&at, &[c.at[0], c.at[1], 0.0])).collect())
}

/// Whether two joints are at each other's place across the ship's middle.
fn joints_across(e: &Arc<RoomsEntry>, l: &Arc<RoomLink>, f: &Arc<RoomsEntry>, m: &Arc<RoomLink>) -> bool {
    let (Some(x), Some(y)) = (rim(e, l), rim(f, m)) else { return false };
    l.kind == m.kind && x.len() == y.len() && x.iter().all(|p| y.iter().any(|q| distance(&over_middle(p), q) <= TWIN_FT))
}

fn same_rim(e: &Arc<RoomsEntry>, l: &Arc<RoomLink>, f: &Arc<RoomsEntry>, m: &Arc<RoomLink>) -> bool {
    matches!((rim(e, l), rim(f, m)), (Some(x), Some(y)) if x.len() == y.len() && x.iter().zip(&y).all(|(p, q)| distance(p, q) < 1e-6))
}

/// The place of a joint across the ship, with its outline: +z into the first room and +y up, as here.
fn joint_place_across(at: &Mat4, outline: &[Corner]) -> (Mat4, Outline) {
    (across(at), Outline(outline_across(outline)))
}

/// The same place looking into the other room.
pub(super) fn turned_about(at: &Mat4) -> Mat4 {
    std::array::from_fn(|i| if i < 12 && (i % 4 == 0 || i % 4 == 2) { -at[i] + 0.0 } else { at[i] })
}

/// Makes a joint like another, across the ship from it.
struct JointAcross {
    like: Text,
    /// Its kind and its door are the first's.
    spec: LinkSpec,
}

impl Op for JointAcross {
    fn label(&self) -> String {
        "Add the mirror copy's door".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let l = w.link(&self.like)?;
        let (kind, door, lost) = kind_like(&mut w, &l, &MIRROR);
        let key = add_joint_like(&mut w, &LinkSpec { kind, door, ..self.spec.clone() }, &l)?;
        if w.link(&key)?.gap.is_some() {
            return refuse("there is no wall for it");
        }
        // A door that Drydock made moves as the first one does; one of the user's own stays the only one of its kind.
        let shaped = made_of(&*w.link(&self.like)?).held.iter().any(|h| h.stop.is_none() && h.shaped);
        if kind == JointKind::Door && shaped {
            let opts = as_it_was(&w, &self.like)?;
            shape_door(&mut w, &key, &opts)?;
            remake_with_rooms(&mut w, &key)?;
        }
        if let Some(why) = lost {
            say_open(&mut w, &key, &why)?;
        }
        Ok(w.finish(before))
    }
}

/// The doors, openings and windows a step made, moved or deleted on one of two twins, on the other: where the room on their far side has a
/// twin of its own, lies across the ship's middle, or is the outside.
fn joints(before: &State, user: &State, done: &mut Done) -> Result<(), SohError> {
    let (Some(was), Some(is)) = (before.companion().rooms.clone(), user.companion().rooms.clone()) else { return Ok(()) };
    let Some(now) = done.state.companion().rooms.clone() else { return Ok(()) };
    let had = pairs_in(&was);
    let pairs: Vec<Pair> = pairs_in(&now).into_iter().filter(|p| had.contains(p)).collect();
    let paired = |k: &Text| pairs.iter().any(|p| p.contains(k));
    if pairs.is_empty() {
        return Ok(());
    }
    // The room across from one: its twin, or itself.
    let beyond = |k: &Text| -> Option<Text> {
        if let Some([a, b]) = pairs.iter().find(|p| p.contains(k)) {
            return Some(if a == k { b.clone() } else { a.clone() });
        }
        let [lo, hi] = reach(now.rooms.get(k)?);
        (lo < -TWIN_FT && hi > TWIN_FT).then(|| k.clone())
    };
    let across_at_start = |key: &Text, l: &Arc<RoomLink>| was.links.iter().find(|(k, m)| *k != key && is_joint(m) && joints_across(&was, l, &was, m)).map(|(k, _)| k.clone());
    // Those that went first, so that what takes their place finds the wall whole.
    for (key, l) in was.links.iter().filter(|(k, l)| is_joint(l) && is.links.get(k).is_none() && rooms_of(l).iter().any(&paired)) {
        if !rooms_of(l).iter().all(|k| is.rooms.get(k).is_some()) {
            continue;
        }
        let Some(other) = across_at_start(key, l) else { continue };
        if is.links.get(&other).is_some() && done.state.companion().rooms.as_ref().is_some_and(|e| e.links.get(&other).is_some()) {
            also(done, RemoveRoomLink { link: other })?;
        }
    }
    for (key, l) in is.links.iter().filter(|(_, l)| is_joint(l) && l.gap.is_none() && rooms_of(l).iter().any(&paired)) {
        let old = was.links.get(key);
        // What was said of its rim in this step: whether it holds people.
        let hold = old.filter(|x| hold_like(x) != hold_like(l)).and_then(|_| hold_like(l));
        if hold.is_none() && old.is_some_and(|x| Arc::ptr_eq(x, l) || same_rim(&was, x, &is, l)) {
            continue;
        }
        let Some(e) = done.state.companion().rooms.clone() else { continue };
        // Made on both sides in one step, taken along by its room's twin, or in the middle itself.
        if let Some((link, m)) = e.links.iter().find(|(_, m)| is_joint(m) && joints_across(&is, l, &e, m)) {
            // One whose own rim the user set as well is as they want it.
            let said = matches!((was.links.get(link), is.links.get(link)), (Some(x), Some(y)) if hold_like(x) != hold_like(y));
            if hold.is_some() && link != key && !said && is_to_space(m) && hold_like(m) != hold {
                also(done, SetRoomLink { link: link.clone(), patch: LinkPatch { hold, ..LinkPatch::default() } })?;
            }
            continue;
        }
        let Some(place) = link_frame(&is, l) else { continue };
        let (at, outline) = joint_place_across(&place, &l.outline);
        let other = old.and_then(|x| across_at_start(key, x)).filter(|k| e.links.get(k).is_some());
        let tried = match other {
            // One the user moved as well is where they want it.
            Some(k) if !matches!((was.links.get(&k), is.links.get(&k)), (Some(x), Some(y)) if same_rim(&was, x, &is, y)) => continue,
            Some(link) => {
                // Its first room may be the one on the far side: then its place looks the other way.
                let there = e.links.get(&link).and_then(|m| link_frame(&e, m)).unwrap_or(at);
                let (at, outline) = if dot(&col(&there, 2), &col(&at, 2)) < 0.0 { (turned_about(&at), Outline(outline_across(&outline.0))) } else { (at, outline) };
                also(done, SetRoomLink { link, patch: LinkPatch { at: Some(at), outline: Some(outline), hold, ..LinkPatch::default() } })
            }
            None if old.is_some() => continue,
            None => {
                let ends: Vec<Option<Side>> = l.ends.iter().map(|x| match x {
                    LinkEnd::Outside { .. } => Some(Side::Outside),
                    LinkEnd::Room { room, .. } => beyond(room).map(|k| Side::Room(RoomRef::Key(k))),
                }).collect();
                let [Some(Side::Room(from)), Some(to)] = &ends[..] else { continue };
                let kind = match l.kind {
                    RoomLinkKind::Door => JointKind::Door,
                    RoomLinkKind::Opening => JointKind::Opening,
                    _ => JointKind::Window,
                };
                let spec = LinkSpec { kind, from: from.clone(), to: to.clone(), at, outline, door: None, crew: Some(l.crew), outer: outer_set(l).map(|o| Outline(outline_across(&o.0))), hold: None };
                also(done, JointAcross { like: key.clone(), spec })
            }
        };
        if let Err(why) = tried {
            let name = l.ends.iter().find_map(|x| if let LinkEnd::Room { room, .. } = x { beyond(room).filter(|_| paired(room)).and_then(|k| Some(e.rooms.get(&k)?.name.to_string())) } else { None });
            done.told.notes.push(format!("{} didn't get the same connection as its mirror copy: {}.", name.unwrap_or_else(|| "The other side".to_owned()), clause(&why)));
        }
    }
    Ok(())
}
