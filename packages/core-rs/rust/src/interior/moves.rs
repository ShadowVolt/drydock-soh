// SPDX-License-Identifier: MIT
//! Rooms moved, resized, split and merged.
//!
//! Every move is worked out from the state it starts from and one whole matrix, so a drag there and back gives every number
//! back. The move always happens; what couldn't follow is a marked gap with its one reason.

use super::contents::{is_joint, left_in, on_side, own_parts, read_side, reference_point, room_contents, side_ends, RoomSpace, SideOf};
use super::edges::{chosen_edges, with_chosen_edges};
use super::extent::{part_bounds, refuse, rough_outline, slope_at, walked_space};
use super::follow::{attached_go_along, follow, plan_shifted, remake_and_tell, say_apart, Shift};
use super::given::RoomRef;
use super::joint_floors::{joints_with_floors, made_with, say_steps};
use super::looks::{hand_on, retie, take_off, without, worn};
use super::make::{free_group, free_name, hand_on_anew, named, remake, walked_too, worn_anew, NewShapeOpts, Remake};
use super::plan::{arrange, PlanMap, PlanOutline};
use super::open_ends::mouths_back;
use super::platforms::{host_of, platform_of, platforms_in, say_nowhere, say_rooms, to_their_rooms, with_platform, Platform};
use super::shape::{ceiling_at, pieces_of, straight_outline};
use super::sides::{drawn_of, rename_sides, Sides};
use super::slabs::{slab_between, walked_now, walks_near, Walk, Who};
use super::theirs::{is_over_theirs, is_users, outgrown_walked, split_theirs, users_walked};
use super::twins::let_go;
use super::work::Work;
use crate::build::path_frames::col;
use crate::companion::drop::link_part_ids;
use crate::companion::{Belongs, Ceiling, Corner, GravityArea, GravityDown, LightArea, LinkEnd, OwnedJob, OwnedPart, Piece, RoomLink, RoomLinkKind, RoomRecord, RoomsEntry, Slope, Space, Text, Walked};
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::js::jsmath::{atan, atan2, cos, hypot2, sin, tan};
use crate::model::body_common::describe_part;
use crate::model::commands::is_identity;
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::{apply_point, invert_affine, multiply, translation, Mat4};
use crate::planned::Makers;
use crate::vec3::{add, area_twice, dot, scale, Vec2, Vec3};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::f64::consts::PI;
use std::sync::Arc;

/// What stands this near a dragged wall goes with it.
pub const WITH_WALL_FT: f64 = 1.0;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("moveRooms", |a, _| Ok(Arc::new(MoveRooms { rooms: a.typed(0, "moveRooms: rooms")?, m: a.typed(1, "moveRooms: matrix")? })));
    makers.own("resizeRoom", |a, _| Ok(Arc::new(ResizeRoom { room: a.typed(0, "resizeRoom: room")?, side: a.typed(1, "resizeRoom: side")?, by_ft: a.number(2)?, opts: a.typed_or_default(3, "resizeRoom: opts")? })));
    makers.own("scaleRoom", |a, _| Ok(Arc::new(ScaleRoom { room: a.typed(0, "scaleRoom: room")?, by: a.typed(1, "scaleRoom: by")?, opts: a.typed_or_default(2, "scaleRoom: opts")? })));
    makers.own("splitRoom", |a, _| Ok(Arc::new(SplitRoom { room: a.typed(0, "splitRoom: room")?, cut: a.typed(1, "splitRoom: cut")? })));
    makers.own("mergeRooms", |a, _| Ok(Arc::new(MergeRooms { rooms: a.typed(0, "mergeRooms: rooms")?, name: a.typed_or_none(1, "mergeRooms: name")? })));
}

/// Moves rooms as one, with everything in them and the links between them. A corridor
/// leaving the group stretches (follow.rs). A room that is the hull's own inside refuses, and says why.
#[derive(Clone)]
pub struct MoveRooms {
    pub rooms: Vec<RoomRef>,
    /// Ship to ship: a turn and a move.
    pub m: Mat4,
}

/// Moves one side of a room, or its floor or ceiling, with what stands on it. Nothing is scaled; what ends up outside is named.
#[derive(Clone)]
pub struct ResizeRoom {
    pub room: RoomRef,
    /// An edge's key such as "p1.2", or "floor" or "ceiling".
    pub side: Text,
    pub by_ft: f64,
    pub opts: NewShapeOpts,
}

bag! {
    #[derive(Default)]
    pub struct ScaleRoomOpts {
        may {
            /// Its contents too, for a look-only room alone.
            contents: bool = "contents",
        }
    }
}

/// Scales a modeled room: its shell and its walked space.
#[derive(Clone)]
pub struct ScaleRoom {
    pub room: RoomRef,
    pub by: Vec3,
    pub opts: ScaleRoomOpts,
}

/// Splits a room along a line drawn across its plan, in its own frame. Each half keeps what is in it.
#[derive(Clone)]
pub struct SplitRoom {
    pub room: RoomRef,
    pub cut: Vec<Vec2>,
}

/// Makes several rooms one, in the first one's frame.
#[derive(Clone)]
pub struct MergeRooms {
    pub rooms: Vec<RoomRef>,
    pub name: Option<Text>,
}

// ------------------------------------------------------------------ moving

/// Rooms by a caller's names for them, each once, in the order given.
fn keys_of(w: &Work, rooms: &[RoomRef]) -> Result<Vec<Text>, SohError> {
    let mut keys: Vec<Text> = vec![];
    for r in rooms {
        let k = w.key(r)?;
        if !keys.contains(&k) {
            keys.push(k);
        }
    }
    Ok(keys)
}

/// Rooms with those that stand in them, and in those.
pub(super) fn and_inside(e: &RoomsEntry, mut keys: Vec<Text>) -> Vec<Text> {
    let mut i = 0;
    while let Some(r) = keys.get(i).and_then(|k| e.rooms.get(k)) {
        let more: Vec<Text> = r.inside.iter().filter(|k| !keys.contains(k) && e.rooms.get(k).is_some()).cloned().collect();
        keys.extend(more);
        i += 1;
    }
    keys
}

impl Op for MoveRooms {
    fn label(&self) -> String {
        if self.rooms.len() == 1 { "Move room" } else { "Move rooms" }.to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        if self.rooms.is_empty() || is_identity(&self.m) {
            return Ok(Made::unchanged(before));
        }
        let mut w = Work::begin(before)?;
        let mut keys = keys_of(&w, &self.rooms)?;
        // A room standing in another goes along with it, as everything else in it does.
        let e = w.rooms();
        let asked = keys.len();
        keys = and_inside(&e, keys);
        let along: Vec<String> = keys[asked..].iter().filter_map(|k| Some(e.rooms.get(k)?.name.to_string())).collect();
        let moves: Vec<(Text, Mat4)> = keys.into_iter().map(|k| (k, self.m)).collect();
        move_rooms(&mut w, &moves)?;
        if !along.is_empty() {
            w.note(format!("{} went along, since {} inside what moved.", listed(&along), if along.len() == 1 { "it stands" } else { "they stand" }));
        }
        Ok(w.finish(before))
    }
}

/// Moves rooms with all that belongs to them, each by its own matrix, then has links follow and parts made again. A platform that went without its room stands in the one it came to.
pub fn move_rooms(w: &mut Work, moves: &[(Text, Mat4)]) -> Result<(), SohError> {
    let mut what = carry_rooms(w, moves)?;
    let e = w.rooms();
    let alone = |k: &Text| e.rooms.get(k).is_some_and(|r| platform_of(r).is_some()) && host_of(&e, k).is_none_or(|h| !moves.iter().any(|m| m.0 == h));
    let alone: Vec<Text> = moves.iter().map(|m| m.0.clone()).filter(alone).collect();
    let went = to_their_rooms(w, &alone)?;
    went.join(&mut what);
    remake_and_tell(w, &what)?;
    say_rooms(w, &went.platforms);
    // One that is out of its own room is told as it is made.
    let e = w.rooms();
    say_nowhere(w, &alone.into_iter().filter(|k| host_of(&e, k).is_none()).collect::<Vec<_>>())?;
    move_notes(w, &moves.iter().map(|m| m.0.clone()).collect::<Vec<_>>())
}

/// What a move changes besides whole rooms.
#[derive(Default)]
pub(super) struct Apart {
    /// Parts that go another way than their room, or stay when it goes (by no move at all).
    pub parts: Vec<(PartId, Mat4)>,
    /// The same for ends of links, by link and place.
    pub ends: Vec<(Text, usize, Mat4)>,
    /// The new spaces of the rooms these are in, in the rooms' frames.
    pub spaces: Vec<(Text, Space, Walked)>,
}

/// The move itself, without making anything again: what is still to be made comes back.
pub fn carry_rooms(w: &mut Work, moves: &[(Text, Mat4)]) -> Result<Remake, SohError> {
    carry(w, moves, Apart::default())
}

/// `carry_rooms` with what goes its own way.
pub(super) fn carry(w: &mut Work, moves: &[(Text, Mat4)], apart: Apart) -> Result<Remake, SohError> {
    let start = w.state();
    let mut stay: Vec<PartId> = vec![];
    for (k, _) in moves {
        let r = w.room(k)?;
        stay.extend(left_in(w.design(), w.companion(), k)?);
        if matches!(r.seen, Space::Hull { .. }) || super::extent::is_filled(&r) {
            return refuse(format!("{} can't move: its walls are the hull's own inside, which would stay behind. Move the hull parts with the Model tools, or reshape the room first", r.name));
        }
    }
    let Apart { parts, ends, spaces } = apart;
    let (shift, plan) = plan_shifted(&start, Shift { rooms: moves.to_vec(), ends })?;
    let of = |k: &Text| moves.iter().find(|(x, _)| x == k).map(|(_, m)| *m);
    let mut by: Vec<(Mat4, Vec<PartId>)> = vec![];
    let mut moved: HashSet<PartId> = HashSet::new();
    let mut take = |id: PartId, m: &Mat4| {
        if start.design().parts.held(id).is_some() && moved.insert(id) {
            match by.iter_mut().find(|g| g.0 == *m) {
                Some(g) => g.1.push(id),
                None => by.push((*m, vec![id])),
            }
        }
    };
    parts.iter().for_each(|(id, m)| take(*id, m));
    // A joint is among its first room's things, so one whose end goes its own way is taken before those.
    for (k, _, m) in shift.ends.iter().filter(|x| x.1 == 0) {
        let l = w.link(k)?;
        link_part_ids(&l).filter(|id| l.kind != RoomLinkKind::Lift || Some(*id) != l.part).for_each(|id| take(id, m));
    }
    for (k, m) in moves {
        for b in room_contents(start.design(), start.companion(), k)? {
            take(b.part, m);
        }
    }
    // A link's hidden parts are kept in the frame of its first end, and go where that goes. A lift goes only when all its stops do.
    for (k, l) in w.rooms().links.iter() {
        let by_itself = |i: usize| shift.ends.iter().find(|(x, j, _)| x == k && *j == i).map(|x| x.2);
        let ends: Vec<Option<Mat4>> = l.ends.iter().enumerate().filter_map(|(i, x)| if let LinkEnd::Room { room, .. } = x { Some(by_itself(i).or_else(|| of(room))) } else { None }).collect();
        let first = match l.ends.first() {
            Some(LinkEnd::Room { room, .. }) => by_itself(0).or_else(|| of(room)),
            Some(LinkEnd::Outside { .. }) => ends.iter().flatten().next().copied(),
            None => None,
        };
        let Some(m) = first else { continue };
        let whole = ends.iter().all(|x| *x == Some(m));
        let lift = l.kind == RoomLinkKind::Lift;
        link_part_ids(l).filter(|id| !lift || whole || Some(*id) != l.part).for_each(|id| take(id, &m));
    }
    for (m, ids) in by.iter_mut().filter(|g| !is_identity(&g.0)) {
        ids.sort_unstable();
        w.move_parts(ids, m)?;
    }
    attached_go_along(w, &start, &mut moved)?;
    stay.sort_unstable();
    stay.dedup();
    let stay: Vec<String> = stay.iter().filter(|id| !moved.contains(id)).filter_map(|id| Some(describe_part(start.design().parts.held(*id)?))).collect();
    if !stay.is_empty() {
        w.note(format!("Left where they are, since they don't belong to what moved: {}.", listed(&stay)));
    }
    // Before the links follow, which look at the walls they are in; and after, since a room may be put back from the start's record.
    let reshape = |w: &mut Work| -> Result<(), SohError> {
        for (k, seen, walked) in &spaces {
            let r = w.room(k)?;
            if r.seen != *seen || r.walked != *walked {
                w.set_room(k, RoomRecord { seen: seen.clone(), walked: walked.clone(), ..(*r).clone() });
            }
        }
        Ok(())
    };
    reshape(w)?;
    let mut what = follow(w, &start, &shift, &moved, &plan)?;
    reshape(w)?;
    for (k, ..) in &spaces {
        touch(w, &start, k, &mut what)?;
    }
    Ok(what)
}

/// What the answer says of a move: what stayed, and what is too near now. Drafts for the owner's text pass.
pub(super) fn move_notes(w: &mut Work, keys: &[Text]) -> Result<(), SohError> {
    let near = now_too_near(w, keys)?;
    if !near.is_empty() {
        let names = near.iter().map(Text::to_string).collect::<Vec<_>>();
        w.note(format!("Now less than 1 ft (0.3 m) from the walkable space of {}, or in it.", listed(&names)));
    }
    Ok(())
}

/// Names as a sentence has them; past eight, how many more there are.
pub(super) fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [a] => a.clone(),
        l if l.len() > 8 => format!("{} and {} more", l[..8].join(", "), l.len() - 8),
        [l @ .., z] => format!("{} and {z}", l.join(", ")),
    }
}

/// A room's walked space as its one part has it, its top kept down under a room over it (slabs.rs `lowered_tops`); `drawn`, as the record
/// alone gives it, where it is cut into several.
fn as_made(w: &Work, r: &RoomRecord, drawn: Walk) -> Result<Walk, SohError> {
    match walked_now(w.design(), r)[..] {
        [one] => Ok(Walk::of_void(w.design(), one)?.unwrap_or(drawn)),
        _ => Ok(drawn),
    }
}

/// The rooms left where they are whose walked space is now too near a moved one, or shares a place with it, by name.
pub fn now_too_near(w: &Work, moved: &[Text]) -> Result<Vec<Text>, SohError> {
    let e = w.rooms();
    let mut out: Vec<Text> = vec![];
    for k in moved {
        let Some(r) = e.rooms.get(k) else { continue };
        let Some(own) = Walk::of_record(r)? else { continue };
        let own = as_made(w, r, own)?;
        for (who, walk) in walks_near(w.design(), w.companion(), &own.bounds, super::slabs::LEAST_SLAB_FT)? {
            let walk = match &who {
                Who::Room(x) => match e.rooms.get(x) {
                    Some(o) => as_made(w, o, walk)?,
                    None => walk,
                },
                Who::Void(_) => walk,
            };
            let name = match &who {
                Who::Room(x) if moved.contains(x) => continue,
                Who::Room(x) => match e.rooms.get(x) {
                    Some(o) if !o.inside.contains(k) && !r.inside.contains(x) => o.name.clone(),
                    _ => continue,
                },
                Who::Void(id) => w.design().parts.held(*id).map_or_else(|| Text::from(""), |p| describe_part(p).into()),
            };
            if !out.contains(&name) && slab_between(&own, &walk, super::slabs::LEAST_SLAB_FT)?.is_some_and(|s| s.ft < super::slabs::LEAST_SLAB_FT - 1e-6) {
                out.push(name);
            }
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------ one side of a room

impl Op for ResizeRoom {
    fn label(&self) -> String {
        "Resize room".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        if self.by_ft == 0.0 {
            return Ok(Made::unchanged(before));
        }
        if !self.by_ft.is_finite() {
            return refuse("resizeRoom: byFt must be a number");
        }
        let mut w = Work::begin(before)?;
        let key = w.key(&self.room)?;
        resize(&mut w, &key, &self.side, self.by_ft, &self.opts)?;
        Ok(w.finish(before))
    }
}

/// One side of a room to move outward by `by_ft`: inward when under 0, and the floor's outward is down.
#[derive(Clone, PartialEq, Debug)]
pub struct SideMoved {
    pub room: Text,
    pub side: Text,
    pub by_ft: f64,
}

/// Moves one side of a room, with what stands by it and the joints in it.
pub fn resize(w: &mut Work, key: &Text, side: &Text, by_ft: f64, opts: &NewShapeOpts) -> Result<(), SohError> {
    move_sides(w, &[SideMoved { room: key.clone(), side: side.clone(), by_ft }], opts)
}

/// Moves sides of one room or of several in one go, each with what stands by it and the joints in it. A joint with both its ends in walls
/// that go the same way stays joined, since links follow once, from all of it. One side that can't go stops all.
pub fn move_sides(w: &mut Work, moves: &[SideMoved], opts: &NewShapeOpts) -> Result<(), SohError> {
    move_shapes(w, moves, &[], opts)
}

/// A piece that goes along whole with a wall it opens off, such as a bay: by so much in the room's plan, with all that stands in it.
#[derive(Clone, PartialEq, Debug)]
pub(super) struct PieceMoved {
    pub room: Text,
    pub piece: Text,
    pub by: Vec2,
}

/// `move_sides` with pieces that go along.
pub(super) fn move_shapes(w: &mut Work, moves: &[SideMoved], along: &[PieceMoved], opts: &NewShapeOpts) -> Result<(), SohError> {
    let mut keys: Vec<Text> = vec![];
    moves.iter().for_each(|m| if !keys.contains(&m.room) { keys.push(m.room.clone()) });
    // An opening goes with the wall it is in, onto whatever platform it opens.
    for key in &keys {
        let platforms = platforms_in(&w.rooms(), key);
        mouths_back(w, &platforms)?;
    }
    // The joints beside a floor go with it.
    let mut on_floors: Vec<Text> = vec![];
    if moves.iter().any(|m| read_side(&m.side) == Some(SideOf::Floor)) {
        let next = |key: &Text| -> Result<(Text, Arc<RoomRecord>), SohError> {
            let r = w.room(key)?;
            let sides: Vec<(&Text, f64)> = moves.iter().filter(|m| m.room == *key).map(|m| (&m.side, m.by_ft)).collect();
            Ok((key.clone(), Arc::new(RoomRecord { seen: with_sides(&r, &sides)?.0, ..(*r).clone() })))
        };
        let next = keys.iter().map(next).collect::<Result<Vec<_>, _>>()?;
        let was = w.rooms();
        on_floors = joints_with_floors(w, &was, &next, &|_| true)?;
    }
    let start = w.state();
    let of_links: HashSet<PartId> = w.rooms().links.values().flat_map(|l| link_part_ids(l).collect::<Vec<_>>()).collect();
    // What stands by the sides and the joints in them, each with how it goes in the ship. In a corner of two sides that go, a thing goes both ways.
    let mut things: Vec<(PartId, Vec3)> = vec![];
    let mut ends: Vec<(Text, usize, Vec3)> = vec![];
    for key in &keys {
        let r = w.room(key)?;
        let sides: Vec<(&Text, f64)> = moves.iter().filter(|m| m.room == *key).map(|m| (&m.side, m.by_ft)).collect();
        let (mut seen, outs) = with_sides(&r, &sides)?;
        let turn = |v: &Vec3| -> Vec3 { std::array::from_fn(|i| r.frame[4 * i] * v[0] + r.frame[4 * i + 1] * v[1] + r.frame[4 * i + 2] * v[2]) };
        let (mut by_part, mut by_end): (BTreeMap<PartId, Vec3>, Vec<(Text, usize, Vec3)>) = (BTreeMap::new(), vec![]);
        for ((side, by_ft), (which, out)) in sides.iter().zip(&outs) {
            let way = scale(&turn(out), *by_ft);
            for id in on_side(start.design(), start.companion(), key, side, WITH_WALL_FT)?.into_iter().filter(|id| !of_links.contains(id)) {
                by_part.entry(id).and_modify(|v| *v = add(v, &way)).or_insert(way);
            }
            for (k, i) in ends_on(w, key, &r, which) {
                match by_end.iter_mut().find(|x| x.0 == k && x.1 == i) {
                    Some(x) => x.2 = add(&x.2, &way),
                    None => by_end.push((k, i, way)),
                }
            }
        }
        for x in along.iter().filter(|x| x.room == *key) {
            let Some(was) = pieces_of(&r.seen).iter().find(|p| p.id == x.piece) else { continue };
            if let Space::Pieces(l) = &mut seen {
                l.iter_mut().filter(|p| p.id == x.piece).for_each(|p| *p = piece_by(p, &translation(&[x.by[0], x.by[1], 0.0])));
            }
            let way = turn(&[x.by[0], x.by[1], 0.0]);
            let to_room = invert_affine(&r.frame)?;
            let own: HashSet<PartId> = own_parts(&r).into_iter().collect();
            for b in room_contents(start.design(), start.companion(), key)?.into_iter().filter(|b| !own.contains(&b.part) && !of_links.contains(&b.part)) {
                let Some(at) = start.design().parts.held(b.part).map(|p| reference_point(start.design(), p)).transpose()?.flatten() else { continue };
                let q = apply_point(&to_room, &at);
                if super::contents::in_outline(was, &[q[0], q[1]]) {
                    by_part.insert(b.part, way);
                }
            }
            for (k, i) in (0..was.outline.len()).flat_map(|side| ends_on(w, key, &r, &SideOf::Wall { piece: x.piece.clone(), side })) {
                if !by_end.iter().any(|e| e.0 == k && e.1 == i) {
                    by_end.push((k, i, way));
                }
            }
        }
        // One that two rooms have goes with the first.
        by_part.into_iter().for_each(|(id, v)| if !things.iter().any(|x| x.0 == id) { things.push((id, v)) });
        ends.extend(by_end);
        w.set_room(key, RoomRecord { seen, ..(*r).clone() });
    }
    for (link, _, way) in ends.iter().filter(|x| x.1 == 0) {
        // A joint's parts are kept in the frame of its first end.
        for id in link_part_ids(&*w.link(link)?) {
            if !things.iter().any(|x| x.0 == id) {
                things.push((id, *way));
            }
        }
    }
    things.retain(|x| w.design().parts.held(x.0).is_some());
    things.sort_by_key(|x| x.0);
    let mut moved: HashSet<PartId> = things.iter().map(|x| x.0).collect();
    let mut ways: Vec<(Vec3, Vec<PartId>)> = vec![];
    for (id, v) in things {
        match ways.iter_mut().find(|x| x.0 == v) {
            Some(x) => x.1.push(id),
            None => ways.push((v, vec![id])),
        }
    }
    for (v, ids) in &ways {
        w.move_parts(ids, &translation(v))?;
    }
    attached_go_along(w, &start, &mut moved)?;
    let (shift, plan) = plan_shifted(&start, Shift { ends: ends.into_iter().map(|(k, i, v)| (k, i, translation(&v))).collect(), ..Shift::default() })?;
    let mut what = follow(w, &start, &shift, &moved, &plan)?;
    for key in &keys {
        touch(w, &start, key, &mut what)?;
        walked_too(w, key, opts)?;
    }
    made_with(w, &on_floors, &mut what)?;
    let settled = w.rooms();
    remake(w, &what)?;
    say_apart(w, &keys, &settled)?;
    say_steps(w, &on_floors)?;
    keys.iter().try_for_each(|key| outside_note(w, &start, key))
}

/// A room's space with some of its sides moved, and which side each was with its way outward in the room's frame. Or why it can't be.
pub(super) fn with_sides(r: &RoomRecord, sides: &[(&Text, f64)]) -> Result<(Space, Vec<(SideOf, Vec3)>), SohError> {
    let mut seen = r.seen.clone();
    let mut outs = vec![];
    for (side, by_ft) in sides {
        let Some(which) = read_side(side) else { return refuse(format!("there is no side {side}; a side is \"floor\", \"ceiling\" or an edge's key, such as \"p1.2\"")) };
        let out = match &mut seen {
            Space::Pieces(pieces) => match &which {
                SideOf::Floor => {
                    pieces.iter_mut().for_each(|p| p.floor.z -= by_ft);
                    [0.0, 0.0, -1.0]
                }
                SideOf::Ceiling => {
                    pieces.iter_mut().for_each(|p| raise_ceiling(p, *by_ft));
                    [0.0, 0.0, 1.0]
                }
                SideOf::Wall { piece, side: n } => {
                    let Some(p) = pieces.iter_mut().find(|p| p.id == *piece) else { return refuse(format!("{} has no piece {piece}", r.name)) };
                    // By the room as it was: a side that passes another on its way to its place would look the other way there.
                    let was = pieces_of(&r.seen).iter().find(|p| p.id == *piece).and_then(|p| side_ends(p, *n));
                    let Some((_, _, out)) = was else { return refuse(format!("{} has no side {side}", r.name)) };
                    push_side(p, *n, &out, *by_ft);
                    [out[0], out[1], 0.0]
                }
            },
            Space::Run(run) if which == SideOf::Ceiling => {
                run.height += by_ft;
                if run.height <= 0.0 {
                    return refuse(format!("{} would have no height left", r.name));
                }
                [0.0, 0.0, 1.0]
            }
            Space::Run(_) => return refuse(format!("{} is a hallway: change its path or its width instead", r.name)),
            // Its areas move by body_room.rs `pull_body`.
            Space::Body(_) => return refuse(format!("{} is shaped by its points, edges and faces, so there is no side to move. Pull its faces instead", r.name)),
            Space::Parts(_) | Space::Fit { .. } | Space::Hull { .. } | Space::Filled { .. } => return refuse(format!("the walls of {} are a model, not drawn, so there is no side to move. Edit the model, or scale the room", r.name)),
        };
        outs.push((which, out));
    }
    if let (Space::Pieces(now), Space::Pieces(was)) = (&seen, &r.seen) {
        if let Some(why) = now.iter().zip(was).find_map(|(p, was)| turned_over(p, was)) {
            return refuse(format!("{} can't be made that small there: {why}", r.name));
        }
    }
    Ok((seen, outs))
}

/// A reshaped room and the rooms beside it, added to what is made again.
pub(super) fn touch(w: &Work, start: &State, key: &Text, what: &mut Remake) -> Result<(), SohError> {
    let was = start.companion().rooms.as_ref().and_then(|e| e.rooms.get(key).cloned());
    let now = w.room(key)?;
    let boxes: Vec<_> = was.iter().chain([&now]).filter_map(|r| super::extent::room_bounds(Some(w.design()), r)).map(|b| super::extent::grown(&b, 2.0)).collect();
    for (k, r) in w.rooms().rooms.iter() {
        let near = k == key || r.inside.contains(key) || super::extent::room_bounds(Some(w.design()), r).is_some_and(|b| boxes.iter().any(|x| super::extent::meets(x, &b)));
        if near && !what.rooms.contains(k) {
            what.rooms.push(k.clone());
        }
    }
    Ok(())
}

/// Names what stood in a room and is outside its new shape. A draft for the owner's text pass.
pub(super) fn outside_note(w: &mut Work, start: &State, key: &Text) -> Result<(), SohError> {
    if w.outside_later {
        return Ok(());
    }
    let r = w.room(key)?;
    let own: HashSet<PartId> = own_parts(&r).into_iter().collect();
    let space = RoomSpace::new(w.design(), &r)?;
    let was = start.companion().rooms.as_ref().and_then(|e| e.rooms.get(key).cloned());
    let old = was.map(|r| RoomSpace::new(start.design(), &r)).transpose()?;
    let mut out = vec![];
    for b in room_contents(start.design(), start.companion(), key)?.into_iter().filter(|b| !own.contains(&b.part)) {
        let (Some(p), Some(q)) = (w.design().parts.held(b.part), start.design().parts.held(b.part)) else { continue };
        let (Some(at), Some(before)) = (reference_point(w.design(), p)?, reference_point(start.design(), q)?) else { continue };
        if old.as_ref().is_some_and(|s| s.near(&before, 0.25)) && !space.near(&at, 0.25) {
            out.push(describe_part(p));
        }
    }
    if !out.is_empty() {
        w.note(format!("Now outside {}: {}.", r.name, listed(&out)));
    }
    Ok(())
}

/// The ends of links that are in one side of a room: by what the end says of itself, else by where it is.
pub(super) fn ends_on(w: &Work, key: &Text, r: &RoomRecord, which: &SideOf) -> Vec<(Text, usize)> {
    let pieces = pieces_of(&r.seen);
    let mut out = vec![];
    for (k, l) in w.rooms().links.iter() {
        for (i, x) in l.ends.iter().enumerate() {
            let LinkEnd::Room { room, at, on } = x else { continue };
            if room != key {
                continue;
            }
            let p = col(at, 3);
            let upright = col(at, 2)[2].abs() < 0.7;
            let here = match which {
                SideOf::Wall { piece, side } => match on.as_ref().and_then(|o| Some((o.piece.as_ref()?, o.edge?))) {
                    Some((q, n)) => q == piece && n == *side as f64,
                    None => {
                        let Some((a, b, out)) = pieces.iter().find(|q| q.id == *piece).and_then(|q| side_ends(q, *side)) else { continue };
                        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                        let along = ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy);
                        upright && is_joint(l) && ((p[0] - a[0]) * out[0] + (p[1] - a[1]) * out[1]).abs() <= WITH_WALL_FT && (0.0..=1.0).contains(&along)
                    }
                },
                // Everything that stands on the floor goes with it, and only what is in the ceiling with the ceiling.
                SideOf::Floor => !is_joint(l) || !upright && near_height(pieces, &p, false),
                SideOf::Ceiling => is_joint(l) && !upright && near_height(pieces, &p, true),
            };
            if here {
                out.push((k.clone(), i));
            }
        }
    }
    out
}

fn near_height(pieces: &[Piece], p: &Vec3, top: bool) -> bool {
    let at = [p[0], p[1]];
    pieces.iter().filter(|q| super::contents::in_outline(q, &at)).any(|q| (p[2] - if top { ceiling_at(q, &at) } else { slope_at(&q.floor, &at) }).abs() <= WITH_WALL_FT)
}

fn raise_ceiling(p: &mut Piece, by: f64) {
    match &mut p.ceiling {
        Ceiling::Slope(s) => s.z += by,
        Ceiling::Dome { z, .. } => *z += by,
    }
}

/// Moves a side outward along `out`. Its corners slide along the sides next to it, so those keep their direction; beside a curve, or a side
/// that runs along with it, they go straight out.
pub(super) fn push_side(p: &mut Piece, side: usize, out: &Vec2, by: f64) {
    let l = &p.outline;
    let n = l.len();
    let (i, j) = (side % n, (side + 1) % n);
    let slide = |at: &Vec2, other: &Vec2, curved: bool| -> Vec2 {
        let d = [other[0] - at[0], other[1] - at[1]];
        let len = hypot2(d[0], d[1]);
        let k = (d[0] * out[0] + d[1] * out[1]) / len;
        if curved || len == 0.0 || k.is_nan() || k.abs() < 0.1 {
            [at[0] + out[0] * by, at[1] + out[1] * by]
        } else {
            [at[0] + d[0] / len * by / k, at[1] + d[1] / len * by / k]
        }
    };
    let bent = |c: &Corner| c.bulge.is_some_and(|b| b != 0.0);
    let (before, after) = ((i + n - 1) % n, (j + 1) % n);
    let a = slide(&l[i].at, &l[before].at, bent(&l[before]));
    let b = slide(&l[j].at, &l[after].at, bent(&l[j]));
    p.outline[i].at = a;
    p.outline[j].at = b;
}

/// Why a piece's new shape is none: turned over, crossed or without height.
pub(super) fn turned_over(p: &Piece, was: &Piece) -> Option<&'static str> {
    let (now, old) = (rough_outline(&p.outline), rough_outline(&was.outline));
    if area_twice(&now) * area_twice(&old) <= 0.0 || area_twice(&now).abs() < 0.1 || crosses_itself(&now) {
        return Some("its outline would turn inside out");
    }
    now.iter().any(|at| ceiling_at(p, at) - slope_at(&p.floor, at) < 0.01).then_some("its ceiling would meet its floor")
}

fn crosses_itself(l: &[Vec2]) -> bool {
    let n = l.len();
    let side = |a: &Vec2, b: &Vec2, c: &Vec2| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    (0..n).any(|i| {
        let (a, b) = (&l[i], &l[(i + 1) % n]);
        (i + 2..n).filter(|j| (j + 1) % n != i).any(|j| {
            let (c, d) = (&l[j], &l[(j + 1) % n]);
            side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
        })
    })
}

// ------------------------------------------------------------------ scaling

impl Op for ScaleRoom {
    fn label(&self) -> String {
        "Scale room".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let by = self.by;
        if by.iter().any(|x| !x.is_finite() || *x <= 0.0) {
            return refuse("scaleRoom: a scale is three numbers over 0");
        }
        if by == [1.0; 3] {
            return Ok(Made::unchanged(before));
        }
        let mut w = Work::begin(before)?;
        let key = w.key(&self.room)?;
        let r = w.room(&key)?;
        let look_only = r.walked == Walked::Nowhere;
        if self.opts.contents == Some(true) && !look_only {
            return refuse(format!("people walk in {}, so what stands in it keeps its size: only a look-only room is scaled with its contents", r.name));
        }
        match r.seen {
            _ if matches!(r.seen, Space::Hull { .. }) || super::extent::is_filled(&r) => return refuse(format!("the walls of {} are the hull's own inside; scale the hull with the Model tools", r.name)),
            Space::Run(_) => return refuse(format!("{} is a hallway: change its path, its width or its height instead", r.name)),
            _ => {}
        }
        let platforms = platforms_in(&w.rooms(), &key);
        mouths_back(&mut w, &platforms)?;
        let start = w.state();
        let s: Mat4 = [by[0], 0.0, 0.0, 0.0, 0.0, by[1], 0.0, 0.0, 0.0, 0.0, by[2], 0.0, 0.0, 0.0, 0.0, 1.0];
        let m = multiply(&multiply(&r.frame, &s), &invert_affine(&r.frame)?);
        // The parts' own following may have scaled the record with them: it is made from the start's instead.
        let space = |x: &Space| match x {
            Space::Pieces(l) => Space::Pieces(l.iter().map(|p| scaled_piece(p, &by)).collect()),
            Space::Fit { of, options, pieces } => Space::Fit { of: of.clone(), options: *options, pieces: pieces.iter().map(|p| scaled_piece(p, &by)).collect() },
            Space::Body(b) => Space::Body(Arc::new(crate::companion::body::BodyDrawing { frame: multiply(&s, &b.frame), ..(**b).clone() })),
            x => x.clone(),
        };
        let was = drawn_of(&r);
        // A curve scaled unevenly is cut straight, so the sides after it get other numbers.
        let numbered = |p: &Piece| if by[0] == by[1] { (0..p.outline.len() as u32).collect() } else { cut_straight(p, &by).1 };
        let of_walls = Sides::scaled(was[0].clone(), &space(&r.seen), &numbered);
        let of_floor = if let Walked::Space(x) = &r.walked { Sides::scaled(was[1].clone(), &space(x), &numbered) } else { of_walls.clone() };
        let had = worn_anew(&w, &key, &of_walls)?.into_iter().map(|x| x.scaled(&m)).collect::<Result<Vec<_>, _>>()?;
        // The model it is made of; what Drydock keeps is made again from the record.
        let kept: HashSet<PartId> = r.parts.iter().filter(|p| !p.users).filter_map(|p| p.part).collect();
        let mut ids: Vec<PartId> = own_parts(&r).into_iter().filter(|id| !kept.contains(id)).collect();
        if self.opts.contents == Some(true) {
            ids.extend(room_contents(start.design(), start.companion(), &key)?.into_iter().map(|b| b.part).filter(|id| !kept.contains(id)));
        }
        ids.sort_unstable();
        ids.dedup();
        ids.retain(|id| w.design().parts.held(*id).is_some());
        w.move_parts(&ids, &m)?;
        let walked = if let Walked::Space(x) = &r.walked { Walked::Space(Box::new(space(x))) } else { r.walked.clone() };
        let gravity = r.gravity.iter().map(|g| GravityArea { down: scaled_down(&g.down, &by), ..g.clone() }).collect();
        w.set_room(&key, RoomRecord { seen: space(&r.seen), walked, gravity, ..(*r).clone() });

        // Each joint keeps its place in the wall, moved as the wall was: never scaled.
        let mut ends = vec![];
        for (k, l) in w.rooms().links.iter() {
            for (i, x) in l.ends.iter().enumerate() {
                if let LinkEnd::Room { room, at, .. } = x {
                    if *room == key {
                        let p = apply_point(&r.frame, &col(at, 3));
                        let q = apply_point(&m, &p);
                        ends.push((k.clone(), i, translation(&crate::vec3::sub(&q, &p))));
                    }
                }
            }
        }
        let mut moved: HashSet<PartId> = ids.into_iter().collect();
        for (k, _, m) in ends.iter().filter(|e| e.1 == 0) {
            let own: Vec<PartId> = link_part_ids(&*w.link(k)?).filter(|id| w.design().parts.held(*id).is_some() && moved.insert(*id)).collect();
            w.move_parts(&own, m)?;
        }
        attached_go_along(&mut w, &start, &mut moved)?;
        let (shift, plan) = plan_shifted(&start, Shift { ends, ..Shift::default() })?;
        let mut what = follow(&mut w, &start, &shift, &moved, &plan)?;
        touch(&w, &start, &key, &mut what)?;
        rename_sides(&mut w, &key, &of_walls, &of_floor)?;
        let left = hand_on_anew(&mut w, &key, &had)?;
        remake(&mut w, &what)?;
        if let Some(left) = left {
            retie(&mut w, left, std::slice::from_ref(&key))?;
        }
        outside_note(&mut w, &start, &key)?;
        Ok(w.finish(before))
    }
}

/// A piece's outline with its curves cut into straight sides, as an uneven scale needs it, and the side each of those is of.
fn cut_straight(p: &Piece, by: &Vec3) -> (Vec<Vec2>, Vec<u32>) {
    straight_outline(&p.outline, super::shape::ROUND_WALL_FT / by[0].max(by[1]).max(1.0))
}

fn scaled_piece(p: &Piece, by: &Vec3) -> Piece {
    let slope = |s: &Slope| Slope { z: s.z * by[2], x: s.x * by[2] / by[0], y: s.y * by[2] / by[1] };
    // An arc scaled unevenly is an ellipse, which the record has no word for: it is cut into straight sides.
    let outline: Vec<Corner> = if by[0] == by[1] { p.outline.clone() } else { cut_straight(p, by).0.into_iter().map(|at| Corner { at, bulge: None }).collect() };
    let ceiling = match &p.ceiling {
        Ceiling::Slope(s) => Ceiling::Slope(slope(s)),
        Ceiling::Dome { z, rise } => Ceiling::Dome { z: z * by[2], rise: rise * by[2] },
    };
    Piece { outline: outline.iter().map(|c| Corner { at: [c.at[0] * by[0], c.at[1] * by[1]], bulge: c.bulge }).collect(), floor: slope(&p.floor), ceiling, ..p.clone() }
}

fn scaled_down(d: &GravityDown, by: &Vec3) -> GravityDown {
    let at = |p: &Vec3| std::array::from_fn(|k| p[k] * by[k]);
    match d {
        GravityDown::Point { at: p, inward } => GravityDown::Point { at: at(p), inward: *inward },
        GravityDown::Line { at: p, along, inward } => GravityDown::Line { at: at(p), along: *along, inward: *inward },
        d => d.clone(),
    }
}

// ------------------------------------------------------------------ splitting

/// A piece cut by a line across its plan: what lies left of the line and what lies right of it.
#[derive(Default)]
pub(super) struct Halves {
    pub left: Vec<Piece>,
    pub right: Vec<Piece>,
}

impl Op for SplitRoom {
    fn label(&self) -> String {
        "Split room".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        if self.cut.len() < 2 || self.cut.iter().flatten().any(|x| !x.is_finite()) || self.cut.windows(2).any(|p| hypot2(p[1][0] - p[0][0], p[1][1] - p[0][1]) < 0.01) {
            return refuse("splitRoom: the line across the room is two points or more, apart from each other");
        }
        let mut w = Work::begin(before)?;
        let key = w.key(&self.room)?;
        let r = w.room(&key)?;
        let start = w.state();
        let Space::Pieces(seen) = &r.seen else {
            return refuse(format!("{} isn't drawn as an outline, so there is no plan to cut", r.name));
        };
        let had = worn(&w, std::slice::from_ref(&key))?;
        let line = extended(&self.cut, seen);
        let seen = halve(seen, &line)?;
        if seen.left.is_empty() || seen.right.is_empty() {
            return refuse(format!("the line doesn't go across {}: all of the room is on one side of it", r.name));
        }
        let walked = match &r.walked {
            Walked::Space(s) => {
                let Space::Pieces(l) = &**s else { return refuse(format!("the walkable space of {} follows its model, so there is no plan to cut", r.name)) };
                let h = halve(l, &line)?;
                let half = |l: Vec<Piece>| if l.is_empty() { Walked::Nowhere } else { Walked::Space(Box::new(Space::Pieces(l))) };
                [half(h.left), half(h.right)]
            }
            x => [x.clone(), x.clone()],
        };
        let [walked_a, walked_b] = walked;
        let name = free_name(&w, &r.name);
        let group: Text = free_group(&w, &name).into();

        // Which side a place in the ship is on, by the room's own plan.
        let to_room = invert_affine(&r.frame)?;
        let on_right = |p: &Vec3| {
            let q = apply_point(&to_room, p);
            side_of(&line, &[q[0], q[1]]) < 0.0
        };
        let part_right = |id: PartId| -> bool {
            let Some(p) = start.design().parts.held(id) else { return false };
            reference_point(start.design(), p).ok().flatten().or_else(|| part_bounds(p).map(|b| super::extent::middle_of(&b))).is_some_and(|q| on_right(&q))
        };
        let split_ids = |l: &[PartId]| -> (Vec<PartId>, Vec<PartId>) { l.iter().partition(|id| !part_right(**id)) };
        // What the user, a group or a set gave the room stays its half's: said outright, since the halves share the group now.
        let own: HashSet<PartId> = own_parts(&r).into_iter().collect();
        let given: Vec<PartId> = room_contents(start.design(), start.companion(), &key)?.into_iter().filter(|b| !own.contains(&b.part) && matches!(b.why, super::contents::Why::Added | super::contents::Why::Group)).map(|b| b.part).collect();
        let (add_a, add_b) = split_ids(&given);
        let e = w.rooms();
        let (inside_b, inside_a): (Vec<Text>, Vec<Text>) = r.inside.iter().cloned().partition(|k| e.rooms.get(k).is_some_and(|x| on_right(&col(&x.frame, 3))));
        let (uses_b, uses_a) = r.uses.iter().cloned().partition(|u| part_right(u.part));
        let of = |ids: &Option<Vec<Text>>, half: &[Piece], was: &[Piece]| -> Option<Option<Vec<Text>>> {
            // An area of some pieces covers the halves of them; one with none left on this side goes.
            let Some(l) = ids else { return Some(None) };
            let mut keep: Vec<Text> = l.iter().filter(|k| half.iter().any(|p| p.id == **k)).cloned().collect();
            keep.extend(half.iter().filter(|p| !was.iter().any(|q| q.id == p.id)).filter(|p| l.contains(&origin(p, was))).map(|p| p.id.clone()));
            (!keep.is_empty() || l.is_empty()).then_some(Some(keep))
        };
        let was = pieces_of(&r.seen);
        let of_a = |x: &Walked, seen: &[Piece]| -> Vec<Piece> { if let Walked::Space(s) = x { pieces_of(s).to_vec() } else { seen.to_vec() } };
        let [parts_a, parts_b] = split_theirs(
            &mut w,
            &key,
            [&of_a(&walked_a, &seen.left), &of_a(&walked_b, &seen.right)],
            &|p| origin(p, walked_space(&r).map_or(&[], pieces_of)),
            &|p| side_of(&line, &[p[0], p[1]]),
            &group,
        )?;
        let light = |half: &[Piece]| -> Vec<LightArea> { r.light.iter().enumerate().filter_map(|(i, l)| if i == 0 { Some(l.clone()) } else { Some(LightArea { pieces: of(&l.pieces, half, was)?, ..l.clone() }) }).collect() };
        // A Dim-room fix goes with the half it stands in, under the name it has.
        let fix_right = |l: &LightArea| l.fix.as_ref().and_then(|f| f.boxes.first()).map(|b| side_of(&line, &[b.at[3], b.at[7]]) < 0.0);
        let light = |half: &[Piece], right: bool| -> Vec<LightArea> { light(half).into_iter().filter(|l| fix_right(l).is_none_or(|r| r == right)).collect() };
        let gravity = |half: &[Piece]| -> Vec<GravityArea> { r.gravity.iter().enumerate().filter_map(|(i, g)| if i == 0 { Some(g.clone()) } else { Some(GravityArea { pieces: of(&g.pieces, half, was)?, ..g.clone() }) }).collect() };
        // What was chosen of an edge stays with every side all of which lies on it.
        let edges = |walked: &Walked, seen: &[Piece]| -> Vec<Text> { Sides::cut(drawn_of(&r)[1].clone(), Some(of_a(walked, seen))).keep(&chosen_edges(&r)) };
        let (edges_a, edges_b) = (edges(&walked_a, &seen.left), edges(&walked_b, &seen.right));
        // Half of a Whole Floor goes from wall to wall no more.
        let extra = not_whole(&r);
        let mut light_b = light(&seen.right, true);
        for (i, l) in light_b.iter_mut().enumerate().filter(|(_, l)| l.fix.is_none()) {
            l.group = if i == 0 { group.clone() } else { format!("{group} {}", i + 1).into() };
        }
        let b = RoomRecord {
            name: name.clone(),
            seen: Space::Pieces(seen.right.clone()),
            walked: walked_b,
            light: light_b,
            gravity: gravity(&seen.right),
            inside: inside_b,
            belongs: Belongs { add: add_b, remove: r.belongs.remove.clone() },
            extra: extra.clone(),
            note: None,
            uses: uses_b,
            parts: without(&parts_b, &had),
            ..(*r).clone()
        };
        let b = with_chosen_edges(&b, edges_b);
        let a = RoomRecord {
            seen: Space::Pieces(seen.left.clone()),
            walked: walked_a,
            light: light(&seen.left, false),
            gravity: gravity(&seen.left),
            inside: inside_a,
            belongs: Belongs { add: add_a, remove: r.belongs.remove.clone() },
            extra,
            uses: uses_a,
            parts: without(&parts_a, &had),
            ..(*r).clone()
        };
        w.set_room(&key, with_chosen_edges(&a, vec![]));
        let (e, other) = crate::companion::rooms::with_new_room(&w.rooms(), b);
        w.set_rooms(e);
        // A room it was cut out of is cut by both halves now.
        w.change_rooms(|e| {
            let round: Vec<(Text, Arc<RoomRecord>)> = e.rooms.iter().filter(|(_, o)| o.inside.contains(&key)).map(|(k, o)| (k.clone(), o.clone())).collect();
            for (k, o) in round {
                let inside = o.inside.iter().cloned().chain([other.clone()]).collect();
                e.rooms.insert(k, Arc::new(RoomRecord { inside, ..(*o).clone() }));
            }
        });
        // Each joint goes to the half its wall is in. Both halves have the room's frame, so its place is the same number.
        for (k, l) in w.rooms().links.iter() {
            let ends: Vec<LinkEnd> = l
                .ends
                .iter()
                .map(|x| match x {
                    LinkEnd::Room { room, at, .. } if *room == key && on_right(&inward_of(&r, at)) => LinkEnd::Room { room: other.clone(), at: *at, on: None },
                    LinkEnd::Room { room, at, on } if *room == key => LinkEnd::Room { room: room.clone(), at: *at, on: on.clone().filter(|o| o.piece.as_ref().is_none_or(|p| seen.left.iter().any(|q| q.id == *p && was.contains(q)))) },
                    x => x.clone(),
                })
                .collect();
            if ends != l.ends {
                w.set_link(k, RoomLink { ends, ..(**l).clone() });
            }
        }
        // The barriers the user changed or took away stay with the sides they were at; every other side is guarded.
        let ([seen_was, walked_was], [seen_now, walked_now]) = (drawn_of(&r), drawn_of(&*w.room(&key)?));
        rename_sides(&mut w, &key, &Sides::cut(seen_was, seen_now), &Sides::cut(walked_was, walked_now))?;
        // By their new names already.
        let named = with_chosen_edges(&*w.room(&key)?, edges_a);
        w.set_room(&key, named);
        // Paint and what the user changed of its walls, each on the side it stands.
        let halves = [key.clone(), other.clone()];
        let left = hand_on(&mut w, &had, &halves, &|p| usize::from(on_right(p)), &[None, Some(group)])?;
        let mut what = Remake { rooms: halves.to_vec(), ..Remake::default() };
        touch(&w, &start, &key, &mut what)?;
        remake(&mut w, &what)?;
        retie(&mut w, left, &halves)?;
        // remake_space says it of the half that is the room there was; the other never had any.
        let is_walked = |r: &RoomRecord| r.parts.iter().any(|p| p.job == OwnedJob::Walked && p.part.is_some());
        let b = w.room(&other)?;
        if is_walked(&r) && b.walked != Walked::Nowhere && b.inside.is_empty() && !is_walked(&b) {
            return refuse(format!("one half of {} would have no walkable space, so nobody could walk in it: nothing on that side of the line is wide and high enough for people", r.name));
        }
        let_go(&mut w, &key, "was split")?;
        w.room_as(&key, &other);
        w.note(format!("The other half is a room of its own now, {name}."));
        Ok(w.finish(before))
    }
}

/// A place a foot into the room from a joint in its wall: which half the joint is in is told from there, since the cut may end at it.
fn inward_of(r: &RoomRecord, at: &Mat4) -> Vec3 {
    let (p, z) = (col(at, 3), col(at, 2));
    let pieces = pieces_of(&r.seen);
    let step = |k: f64| [p[0] + z[0] * k, p[1] + z[1] * k, p[2]];
    let inside = |q: &Vec3| pieces.iter().any(|x| super::contents::in_outline(x, &[q[0], q[1]]));
    let q = [1.0, -1.0].map(step).into_iter().find(|q| inside(q)).unwrap_or(p);
    apply_point(&r.frame, &q)
}

/// The piece a cut one came from: the one whose outline holds its middle.
fn origin(p: &Piece, was: &[Piece]) -> Text {
    let l = rough_outline(&p.outline);
    let mid = inner_point(&l);
    was.iter().find(|q| super::contents::in_outline(q, &mid) && q.floor == p.floor).map_or_else(|| p.id.clone(), |q| q.id.clone())
}

/// A point inside an outline: the middle of the widest stretch of a level line across it.
pub(super) fn inner_point(l: &[Vec2]) -> Vec2 {
    let (lo, hi) = l.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p[1]), b.max(p[1])));
    let mut best = (0.0, l.first().copied().unwrap_or([0.0; 2]));
    for k in 1..8 {
        let y = lo + (hi - lo) * (f64::from(k) + 0.03) / 8.0;
        let mut xs: Vec<f64> = (0..l.len()).filter_map(|i| {
            let (a, b) = (l[i], l[(i + 1) % l.len()]);
            ((a[1] > y) != (b[1] > y)).then(|| a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]))
        }).collect();
        xs.sort_by(f64::total_cmp);
        for x in xs.as_chunks::<2>().0 {
            if x[1] - x[0] > best.0 {
                best = (x[1] - x[0], [(x[0] + x[1]) / 2.0, y]);
            }
        }
    }
    best.1
}

/// The line with its two ends carried on far past the pieces.
pub(super) fn extended(cut: &[Vec2], pieces: &[Piece]) -> Vec<Vec2> {
    let far = pieces.iter().flat_map(|p| rough_outline(&p.outline)).chain(cut.iter().copied()).map(|p| hypot2(p[0] - cut[0][0], p[1] - cut[0][1])).fold(10.0, f64::max) * 3.0;
    let on = |a: &Vec2, b: &Vec2| {
        let l = hypot2(b[0] - a[0], b[1] - a[1]);
        [b[0] + (b[0] - a[0]) / l * far, b[1] + (b[1] - a[1]) / l * far]
    };
    let n = cut.len();
    let mut l = cut.to_vec();
    l[0] = on(&cut[1], &cut[0]);
    l[n - 1] = on(&cut[n - 2], &cut[n - 1]);
    l
}

/// Which side of a line of several stretches a place is on: over 0 to its left. By the stretch nearest it, and at a corner by the two that
/// meet there.
fn side_of(line: &[Vec2], p: &Vec2) -> f64 {
    let (mut best, mut side) = (f64::INFINITY, 0.0);
    for s in line.windows(2) {
        let (d, q) = ([s[1][0] - s[0][0], s[1][1] - s[0][1]], [p[0] - s[0][0], p[1] - s[0][1]]);
        let l2 = d[0] * d[0] + d[1] * d[1];
        let t = ((q[0] * d[0] + q[1] * d[1]) / l2).clamp(0.0, 1.0);
        let off = hypot2(q[0] - d[0] * t, q[1] - d[1] * t);
        let c = (d[0] * q[1] - d[1] * q[0]) / l2.sqrt();
        // At a shared corner both stretches are as near; the one the place is more square to says which side.
        if off < best - 1e-9 || off < best + 1e-9 && c.abs() > f64::abs(side) {
            (best, side) = (off.min(best), c);
        }
    }
    side
}

/// How far off a curve the straight pieces are that a line is cut with: far under a wall's own, since the cut's ends become corners.
const CUT_CURVE_FT: f64 = 0.005;

/// Cuts pieces along a line that runs right across them. A piece the line misses is given back as it was; of one it cuts, the first part
/// left of it keeps its id, and the others get new ones.
pub(super) fn halve(pieces: &[Piece], line: &[Vec2]) -> Result<Halves, SohError> {
    // The line's left side as one outline, closed far behind it.
    let (a, b) = (line[0], line[line.len() - 1]);
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let mut left: Vec<Vec2> = line.to_vec();
    left.extend([[b[0] - dy, b[1] + dx], [a[0] - dy, a[1] + dx]]);
    parted(pieces, &left)
}

/// Pieces cut along an outline: what is within it on the left, and the rest on the right. Named as `halve` names them.
pub(super) fn parted(pieces: &[Piece], left: &[Vec2]) -> Result<Halves, SohError> {
    let mut out = Halves::default();
    let mut next = 1 + pieces.iter().filter_map(|p| p.id.as_str()?.strip_prefix('p')?.parse::<u32>().ok()).max().unwrap_or(0);
    for p in pieces {
        let (straight, sides) = straight_outline(&p.outline, CUT_CURVE_FT);
        let map: PlanMap = arrange(&[PlanOutline { id: 1, points: straight.clone() }, PlanOutline { id: 2, points: left.to_vec() }])?;
        let of = |ids: &[u32]| map.regions.iter().filter(|r| r.over == ids).collect::<Vec<_>>();
        let (ls, rs) = (of(&[1, 2]), of(&[1]));
        let real = |l: &[&super::plan::PlanArea]| l.iter().any(|r| r.loops.first().is_some_and(|x| area_twice(&points_of(&map, x)).abs() > 0.02));
        match (real(&ls), real(&rs)) {
            (true, false) => out.left.push(p.clone()),
            (false, true) => out.right.push(p.clone()),
            (false, false) => {}
            (true, true) => {
                let mut first = true;
                for (areas, to) in [(ls, &mut out.left), (rs, &mut out.right)] {
                    for r in areas {
                        if r.loops.len() != 1 {
                            return refuse("the line turns back on itself inside the room, which would leave a hole in one half");
                        }
                        let pts = points_of(&map, &r.loops[0]);
                        if area_twice(&pts).abs() <= 0.02 {
                            continue;
                        }
                        let id = if std::mem::take(&mut first) {
                            p.id.clone()
                        } else {
                            next += 1;
                            Text::from(format!("p{}", next - 1))
                        };
                        let outline = with_arcs(&pts, &p.outline, (&straight, &sides));
                        if outline.len() < 3 {
                            return refuse("the line leaves a half too narrow to be a room");
                        }
                        to.push(Piece { id, outline, ..p.clone() });
                    }
                }
            }
        }
    }
    Ok(out)
}

fn points_of(map: &PlanMap, l: &[u32]) -> Vec<Vec2> {
    l.iter().map(|i| map.points[*i as usize]).collect()
}

/// A circle of an outline's curved side.
struct Arc2 {
    middle: Vec2,
    from: Vec2,
    to: Vec2,
    /// Over 0 turning left.
    turn: f64,
}

/// The circle of each side of an outline; None for a straight one.
fn arcs_of(outline: &[Corner]) -> Vec<Option<Arc2>> {
    let n = outline.len();
    (0..n)
        .map(|i| {
            let b = outline[i].bulge.filter(|b| *b != 0.0)?;
            let (p, q) = (outline[i].at, outline[(i + 1) % n].at);
            let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
            let c = hypot2(dx, dy);
            let turn = 4.0 * atan(b);
            let radius = c / (2.0 * sin(turn.abs() / 2.0));
            // The middle is left of the chord for a left turn of under half a circle.
            let h = radius * cos(turn.abs() / 2.0) * turn.signum();
            Some(Arc2 { middle: [(p[0] + q[0]) / 2.0 - dy / c * h, (p[1] + q[1]) / 2.0 + dx / c * h], from: p, to: q, turn })
        })
        .collect()
}

/// An outline cut from the straight pieces of another (`straight`, and the side each is of) with that one's arcs put back: pieces that follow
/// each other on one arc are one side again, with the share of the turn between them. The cut itself is on no arc, wherever its ends are.
fn with_arcs(pts: &[Vec2], was: &[Corner], (straight, sides): (&[Vec2], &[u32])) -> Vec<Corner> {
    let arcs = arcs_of(was);
    let left = area_twice(straight) > 0.0;
    let mut l = pts.to_vec();
    if (area_twice(&l) > 0.0) != left {
        l.reverse();
    }
    if arcs.iter().all(Option::is_none) {
        return l.into_iter().map(|at| Corner { at, bulge: None }).collect();
    }
    // The points were snapped to thousandths.
    const ON_FT: f64 = 0.003;
    let n = l.len();
    let side_on: Vec<Option<usize>> = (0..n).map(|i| {
        let (p, q) = (l[i], l[(i + 1) % n]);
        (0..straight.len()).find(|k| {
            let (a, b) = (straight[*k], straight[(k + 1) % straight.len()]);
            let d = [b[0] - a[0], b[1] - a[1]];
            let long = hypot2(d[0], d[1]);
            let on = |q: &Vec2| {
                let e = [q[0] - a[0], q[1] - a[1]];
                let along = (e[0] * d[0] + e[1] * d[1]) / long;
                (e[0] * d[1] - e[1] * d[0]).abs() / long <= ON_FT && along >= -ON_FT && along <= long + ON_FT
            };
            // The same way round: a cut along a piece goes back against it.
            long > 0.0 && on(&p) && on(&q) && (q[0] - p[0]) * d[0] + (q[1] - p[1]) * d[1] > 0.0
        }).map(|k| sides[k] as usize).filter(|s| arcs[*s].is_some())
    }).collect();
    let start = (0..n).find(|i| side_on[*i].is_none() || side_on[(i + n - 1) % n] != side_on[*i]).unwrap_or(0);
    let mut out: Vec<Corner> = vec![];
    let mut i = 0;
    while i < n {
        let at = (start + i) % n;
        let Some(arc) = side_on[at].and_then(|a| arcs[a].as_ref()) else {
            out.push(Corner { at: l[at], bulge: None });
            i += 1;
            continue;
        };
        let many = (i..n).take_while(|j| side_on[(start + j) % n] == side_on[at]).count();
        let angle = |q: &Vec2| atan2(q[1] - arc.middle[1], q[0] - arc.middle[0]);
        let end = l[(start + i + many) % n];
        let mut t = ((angle(&end) - angle(&l[at])) * arc.turn.signum()).rem_euclid(2.0 * PI);
        if t < 1e-9 {
            t = arc.turn.abs();
        }
        // The ends of the whole arc are the corners the user drew.
        let exact = |p: &Vec2| [arc.from, arc.to].into_iter().find(|q| hypot2(p[0] - q[0], p[1] - q[1]) < 0.002).unwrap_or(*p);
        out.push(Corner { at: exact(&l[at]), bulge: Some(tan(t / 4.0) * arc.turn.signum()) });
        i += many;
    }
    // One arc and the cut are two corners, and an outline has three: another in the middle of the arc.
    while out.len() < 3 {
        let Some(i) = (0..out.len()).find(|i| out[*i].bulge.is_some_and(|b| b != 0.0)) else { break };
        let (p, q, b) = (out[i].at, out[(i + 1) % out.len()].at, out[i].bulge.unwrap_or(0.0));
        let half = Some(tan(atan(b) / 2.0));
        out[i].bulge = half;
        out.insert(i + 1, Corner { at: [(p[0] + q[0] + b * (q[1] - p[1])) / 2.0, (p[1] + q[1] - b * (q[0] - p[0])) / 2.0], bulge: half });
    }
    out
}

/// What a room's record holds beside its fields, a Whole Floor's as a platform's with an outline of its own.
fn not_whole(r: &RoomRecord) -> crate::companion::Extra {
    match platform_of(r).filter(|p| p.whole) {
        Some(p) => with_platform(r.extra.clone(), Some(&Platform { whole: false, ..p })),
        None => r.extra.clone(),
    }
}

// ------------------------------------------------------------------ merging

/// Refuses to make a platform one with a room, or with another platform: of several pieces it would have no slab, and nothing would stop people who come up from below.
fn no_platforms(w: &Work, keys: &[Text]) -> Result<(), SohError> {
    let mut kinds = vec![];
    for k in keys {
        let r = w.room(k)?;
        kinds.push((r.name.clone(), platform_of(&r).is_some()));
    }
    match (kinds.iter().find(|x| x.1), kinds.iter().find(|x| !x.1)) {
        (Some(p), Some(r)) => refuse(format!("{} is a platform, which stands in a room and has its own gravity, so it can't be one with {}", p.0, r.0)),
        (Some(_), None) => {
            let names: Vec<String> = kinds.iter().map(|x| x.0.to_string()).collect();
            refuse(format!("{} are platforms, and a platform is one level outline, so they can't be made one. Edge to edge at one height people walk from one to the other. For a single platform, delete all but one and pull its sides out", listed(&names)))
        }
        _ => Ok(()),
    }
}

impl Op for MergeRooms {
    fn label(&self) -> String {
        "Merge rooms".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let keys = keys_of(&w, &self.rooms)?;
        let [first, others @ ..] = &keys[..] else { return refuse("mergeRooms: name two rooms or more") };
        if others.is_empty() {
            return refuse("mergeRooms: name two rooms or more");
        }
        no_platforms(&w, &keys)?;
        let start = w.state();
        for k in &keys {
            let_go(&mut w, k, "was joined with another room")?;
            w.room_as(k, first);
        }
        // Off their lists until the merged room is in the record: what goes with the other rooms isn't the user's paint and faces.
        let had = worn(&w, &keys)?;
        take_off(&mut w, &had);
        let a = w.room(first)?;
        if !matches!(walked_space(&a), None | Some(Space::Pieces(_))) {
            return refuse(format!("the walkable space of {} follows its model, so it can't be joined to another", a.name));
        }
        let pieces = |r: &RoomRecord| -> Result<Vec<Piece>, SohError> {
            match &r.seen {
                Space::Pieces(l) => Ok(l.clone()),
                _ => refuse(format!("{} isn't drawn as an outline, so it can't be one with another room", r.name)),
            }
        };
        let to_first = invert_affine(&a.frame)?;
        let mut seen = pieces(&a)?;
        let mut merged = (*a).clone();
        let mut chosen = chosen_edges(&a);
        let mut walked: Vec<Piece> = walked_space(&a).map_or(vec![], |s| pieces_of(s).to_vec());
        let same_walk = |r: &RoomRecord| r.walked == Walked::Seen;
        let all_seen = same_walk(&a) && others.iter().all(|k| w.room(k).is_ok_and(|r| same_walk(&r)));
        let mut next = super::shape::next_piece_id(&a).trim_start_matches('p').parse::<f64>().unwrap_or(1.0);
        let mut renamed: HashMap<(Text, Text), Text> = HashMap::new();
        // The groups that become the first room's: to the game a room is the parts of one name.
        let mut regrouped: Vec<(Text, (Text, Text))> = vec![];
        // The parts of the others that are the user's: the merged room's now, under the keys its pieces have there.
        let mut theirs: Vec<OwnedPart> = vec![];
        for k in others {
            let r = w.room(k)?;
            if dot(&col(&r.frame, 2), &col(&a.frame, 2)) < 1.0 - 1e-6 {
                return refuse(format!("{} and {} don't have the same up, so they can't be one room", a.name, r.name));
            }
            if (r.walked == Walked::Nowhere) != (a.walked == Walked::Nowhere) {
                return refuse(format!("one of {} and {} is for looks only, and people walk in the other", a.name, r.name));
            }
            let m = multiply(&to_first, &r.frame);
            let mut ids: HashMap<Text, Text> = HashMap::new();
            let mut bring = |p: &Piece| {
                let id = ids.entry(p.id.clone()).or_insert_with(|| {
                    next += 1.0;
                    format!("p{}", next - 1.0).into()
                });
                Piece { id: id.clone(), ..piece_by(p, &m) }
            };
            seen.extend(pieces(&r)?.iter().map(&mut bring));
            if let Some(s) = walked_space(&r) {
                if !matches!(s, Space::Pieces(_)) {
                    return refuse(format!("the walkable space of {} follows its model, so it can't be joined to another", r.name));
                }
                walked.extend(pieces_of(s).iter().map(&mut bring));
            }
            // Its light and its down stay as they were, for its own pieces.
            let now = |l: &Option<Vec<Text>>, of: &[LightOrDown]| -> Vec<Text> {
                match l {
                    Some(l) => l.iter().filter_map(|k| ids.get(k).cloned()).collect(),
                    None => ids.iter().filter(|(k, _)| !of.iter().any(|x| x.contains(k))).map(|(_, v)| v.clone()).collect(),
                }
            };
            let of_light: Vec<LightOrDown> = r.light.iter().filter_map(|l| l.pieces.clone()).collect();
            for l in &r.light {
                if let Some(f) = &l.fix {
                    merged.light.push(LightArea { fix: Some(f.moved(&m)), ..l.clone() });
                    continue;
                }
                let mut p = now(&l.pieces, &of_light);
                p.sort_by_key(Text::to_string);
                if a.light.first().is_none_or(|f| f.light != l.light || f.sunlit != l.sunlit) && !p.is_empty() {
                    merged.light.push(LightArea { pieces: Some(p), ..l.clone() });
                } else if let Some(to) = a.light.first().map(|f| f.group.clone()).filter(|to| *to != l.group) {
                    regrouped.push((r.name.clone(), (l.group.clone(), to)));
                }
            }
            let of_down: Vec<LightOrDown> = r.gravity.iter().filter_map(|g| g.pieces.clone()).collect();
            for g in &r.gravity {
                let mut p = now(&g.pieces, &of_down);
                p.sort_by_key(Text::to_string);
                let down = down_by(&g.down, &m);
                if !p.is_empty() && a.gravity.first().is_none_or(|f| f.on != g.on || !same_down(&f.down, &down) || f.weightless != g.weightless) {
                    merged.gravity.push(GravityArea { down, pieces: Some(p), ..g.clone() });
                }
            }
            merged.crew |= r.crew;
            if !super::make::sun_follows(&r) {
                // The user chose its light, or it is from before.
                merged.extra = super::make::marked(merged.extra.take(), super::make::SUN_FOLLOWS, false);
            }
            merged.extra = super::make::with_came_along(merged.extra.take(), &r);
            merged.sight |= r.sight;
            merged.inside.extend(r.inside.iter().filter(|x| !keys.contains(x)).cloned());
            merged.uses.extend(r.uses.iter().cloned());
            merged.belongs.remove.extend(&r.belongs.remove);
            let users = users_walked(&w, k)?;
            let keyed = |p: &OwnedPart| -> Text {
                let new = ids.iter().find(|(old, _)| **old == p.key).map(|x| x.1.clone());
                new.or_else(|| p.part.map(|id| format!("yours {id}").into())).unwrap_or_else(|| p.key.clone())
            };
            let (own, rest): (Vec<OwnedPart>, Vec<OwnedPart>) = r.parts.iter().cloned().partition(|p| p.part.is_some_and(|id| w.design().parts.held(id).is_some() && (is_users(p) || users.contains(&id))));
            theirs.extend(own.iter().map(|p| OwnedPart { part: p.part, job: p.job, key: keyed(p), users: true, written: None, settings: Text::from(""), surfaces: None }));
            w.set_owned(k, rest);
            // In the order the room has them: `ids` has none.
            for (piece, side) in chosen_edges(&r).iter().filter_map(|k| k.as_str()?.split_once('.')) {
                if let Some(new) = ids.get(&Text::from(piece)) {
                    chosen.push(format!("{new}.{side}").into());
                }
            }
            for (old, new) in &ids {
                renamed.insert((k.clone(), old.clone()), new.clone());
            }
            if merged.note.is_none() {
                merged.note.clone_from(&r.note);
            }
        }
        merged = with_chosen_edges(&merged, chosen);
        merged.inside.retain(|k| !others.contains(k));
        merged.seen = Space::Pieces(seen);
        if !all_seen && a.walked != Walked::Nowhere {
            merged.walked = Walked::Space(Box::new(Space::Pieces(walked)));
        }
        // What was in the rooms by a rule that may not hold for the whole stays in it by name.
        let owned: HashSet<PartId> = keys.iter().filter_map(|k| w.room(k).ok()).flat_map(|r| own_parts(&r)).collect();
        for k in &keys {
            let given = room_contents(start.design(), start.companion(), k)?.into_iter().filter(|b| !owned.contains(&b.part) && matches!(b.why, super::contents::Why::Added | super::contents::Why::Group));
            merged.belongs.add.extend(given.map(|b| b.part));
        }

        // The joints between them go, and their doors stay as they stand.
        let mut doors: Vec<String> = vec![];
        for (k, l) in w.rooms().links.iter() {
            let rooms: Vec<&Text> = l.ends.iter().filter_map(|x| if let LinkEnd::Room { room, .. } = x { Some(room) } else { None }).collect();
            if rooms.len() > 1 && rooms.iter().all(|r| keys.contains(r)) && is_joint(l) {
                w.rebuild(k, &[], &[])?;
                w.change_rooms(|e| drop(e.links.remove(k)));
                if let Some(p) = l.part.and_then(|id| w.design().parts.held(id)) {
                    doors.push(describe_part(p));
                    merged.belongs.add.push(p.id);
                }
                continue;
            }
            if !rooms.iter().any(|r| others.contains(r)) {
                continue;
            }
            let ends = l
                .ends
                .iter()
                .map(|x| match x {
                    LinkEnd::Room { room, at, on } if others.contains(room) => {
                        let frame = multiply(&to_first, &w.room(room)?.frame);
                        let on = on.clone().map(|o| crate::companion::LinkOn { piece: o.piece.as_ref().and_then(|p| renamed.get(&(room.clone(), p.clone())).cloned()), ..o });
                        Ok(LinkEnd::Room { room: first.clone(), at: multiply(&frame, at), on })
                    }
                    x => Ok(x.clone()),
                })
                .collect::<Result<Vec<_>, SohError>>()?;
            w.set_link(k, RoomLink { ends, ..(**l).clone() });
        }
        // The other rooms' hidden parts go; what the user changed of them stays, as a thing in the room, and so do crew paths that aren't kept up.
        for k in others {
            use crate::companion::OwnedJob::*;
            if super::paths::keeps_paths(&w.rooms()) {
                w.rebuild(k, &[], &[])?;
            } else {
                w.rebuild_jobs(k, &[Walked, Surfaces, Light, Edge, Sight, Solid, Doorway, Lining, Steps, Use, Aboard], &[], &[])?;
            }
            let r = w.room(k)?;
            merged.belongs.add.extend(r.parts.iter().filter_map(|p: &OwnedPart| p.part).filter(|id| w.design().parts.held(*id).is_some()));
            w.change_rooms(|e| {
                e.rooms.remove(k);
                // A room it was cut out of is cut by the merged one now.
                let round: Vec<(Text, Arc<RoomRecord>)> = e.rooms.iter().filter(|(x, o)| *x != first && o.inside.contains(k)).map(|(x, o)| (x.clone(), o.clone())).collect();
                for (x, o) in round {
                    let mut inside: Vec<Text> = o.inside.iter().filter(|y| *y != k && *y != first).cloned().collect();
                    inside.push(first.clone());
                    e.rooms.insert(x, Arc::new(RoomRecord { inside, ..(*o).clone() }));
                }
            });
        }
        merged.belongs.add.sort_unstable();
        merged.belongs.add.dedup();
        merged.belongs.remove.sort_unstable();
        merged.belongs.remove.dedup();
        merged.belongs.remove.retain(|id| !merged.belongs.add.contains(id));
        merged.inside.dedup();
        merged.parts = w.room(first)?.parts.clone();
        merged.parts.extend(theirs);
        if let Some(name) = self.name.as_ref().filter(|n| **n != a.name) {
            merged.name = named(&w, name)?;
        }
        let renamed = merged.name != a.name;
        w.set_room(first, merged);
        for (was, one) in regrouped {
            let g = one.0.to_string();
            let shared = w.rooms().rooms.values().any(|o| o.light.iter().any(|x| x.group == one.0));
            if !g.is_empty() && !shared && !super::rename::TAKEN_GROUPS.contains(&&*g) {
                super::rename::regroup(&mut w, first, &was, &[one])?;
            }
        }
        if renamed {
            super::rename::rename_parts(&mut w, first, &a.name)?;
        }
        let one = std::slice::from_ref(first);
        let left = hand_on(&mut w, &had, one, &|_| 0, &[None])?;
        let mut what = Remake { rooms: vec![first.clone()], ..Remake::default() };
        for k in others {
            // What stood beside the rooms that are gone.
            let was = start.companion().rooms.as_ref().and_then(|e| e.rooms.get(k).cloned());
            let b = was.and_then(|r| super::extent::room_bounds(Some(start.design()), &r)).map(|b| super::extent::grown(&b, 2.0));
            for (x, r) in w.rooms().rooms.iter() {
                if !what.rooms.contains(x) && b.as_ref().zip(super::extent::room_bounds(Some(w.design()), r)).is_some_and(|(b, c)| super::extent::meets(b, &c)) {
                    what.rooms.push(x.clone());
                }
            }
        }
        touch(&w, &start, first, &mut what)?;
        remake(&mut w, &what)?;
        retie(&mut w, left, one)?;
        // One walked part for both, half of it the user's: Drydock's half would be made over theirs, or not at all.
        let drawn = |k: &Text| -> bool { start.companion().rooms.as_ref().and_then(|e| e.rooms.get(k)).is_some_and(|r| r.parts.iter().any(|p| p.job == OwnedJob::Walked && !p.users && p.part.is_some())) };
        if keys.iter().any(drawn) && (is_over_theirs(&w, first)? || !outgrown_walked(w.design(), &w.room(first)?)?.is_empty()) {
            return refuse(format!("Drydock keeps where people walk in one of these rooms, and in another it is a part of your own, so one walkable space can't be made of them. Let Drydock keep that part first, then join the rooms to {}", a.name));
        }
        if !doors.is_empty() {
            w.note(format!("The connections between them are gone. {} still stand{} there; delete {} if you don't want {}.", listed(&doors), if doors.len() == 1 { "s" } else { "" }, if doors.len() == 1 { "it" } else { "them" }, if doors.len() == 1 { "it" } else { "them" }));
        }
        Ok(w.finish(before))
    }
}

/// The pieces an area names.
type LightOrDown = Vec<Text>;

/// A piece in another frame with the same up: turned about it and moved.
pub(super) fn piece_by(p: &Piece, m: &Mat4) -> Piece {
    let at = |q: &Vec2| [m[0] * q[0] + m[1] * q[1] + m[3], m[4] * q[0] + m[5] * q[1] + m[7]];
    let slope = |s: &Slope| {
        // The slope's direction turns with the plan; its height is taken where the new origin is.
        let (x, y) = (m[0] * s.x + m[1] * s.y, m[4] * s.x + m[5] * s.y);
        Slope { z: s.z + m[11] - x * m[3] - y * m[7], x, y }
    };
    let ceiling = match &p.ceiling {
        Ceiling::Slope(s) => Ceiling::Slope(slope(s)),
        Ceiling::Dome { z, rise } => Ceiling::Dome { z: z + m[11], rise: *rise },
    };
    Piece { outline: p.outline.iter().map(|c| Corner { at: at(&c.at), bulge: c.bulge }).collect(), floor: slope(&p.floor), ceiling, ..p.clone() }
}

pub(super) fn down_by(d: &GravityDown, m: &Mat4) -> GravityDown {
    let turn = |v: &Vec3| -> Vec3 { std::array::from_fn(|i| m[4 * i] * v[0] + m[4 * i + 1] * v[1] + m[4 * i + 2] * v[2]) };
    match d {
        GravityDown::Flat { dir } => GravityDown::Flat { dir: turn(dir) },
        GravityDown::Point { at, inward } => GravityDown::Point { at: apply_point(m, at), inward: *inward },
        GravityDown::Line { at, along, inward } => GravityDown::Line { at: apply_point(m, at), along: turn(along), inward: *inward },
        GravityDown::Floor => GravityDown::Floor,
        GravityDown::Curve { frame, path, closed, inward } => GravityDown::Curve { frame: multiply(m, frame), path: path.clone(), closed: *closed, inward: *inward },
    }
}

fn same_down(a: &GravityDown, b: &GravityDown) -> bool {
    let near = |p: &Vec3, q: &Vec3| crate::vec3::distance(p, q) < 1e-6;
    match (a, b) {
        (GravityDown::Flat { dir: p }, GravityDown::Flat { dir: q }) => near(p, q),
        (GravityDown::Point { at: p, inward: i }, GravityDown::Point { at: q, inward: j }) => i == j && near(p, q),
        (GravityDown::Line { at: p, along: v, inward: i }, GravityDown::Line { at: q, along: u, inward: j }) => i == j && near(p, q) && near(v, u),
        (a, b) => a == b,
    }
}
