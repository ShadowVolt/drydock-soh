// SPDX-License-Identifier: MIT
//! Doors, openings and windows between rooms, and the one way any link's parts are made again. A door part itself is
//! the user's or a prop's; its doorway, hull void, path and lining are Drydock's, under the link.
//!
//! **A joint's ends** both hold the opening's one place, its +z toward the first room, each in its own room's frame. The first is where
//! the opening is (companion/rooms.rs `link_frame`); while the second says the same place, or the second room's wall is under it all
//! the same, the two are joined. The door rides with the first room.
//!
//! What a link needs to remember beside its record (where it cut a wall, what rides with it) is in keep.rs.

use super::entrances::DownBy;
use super::extent::{is_filled, refuse};
use super::given::{Outline, RoomRef};
use super::cuts::{close, closes_as_cut, hole_is_there, open};
use super::keep::{made_of, with_made, CutMade, Held, LinkMade};
use super::joint_floors::{as_lifted, lifted, moved_by_hand, rise_of};
use super::leaf::{held_at, make_leaf, record_door, ride, LeafSpec};
use super::make::{fresh_look, remake, Remake};
use super::surfaces::{grid_of, Grid};
use super::open_ends::{at_hallways_end, door_in, follow_open, is_open, mark_open, stopped_between, walled_by, with_open};
use super::outer::{glass_in_skin, has_skin, keeps_to_hull, outline_at, room_in_the_way, shaft, way_out, with_keeping, with_outer, WayOut};
use super::openings::{at_z, facets, is_inside_part, plain_part, size_of, skin_of, solid_between, straight_corners, wall_under, walls_between, Opening, WallAt};
use super::passage::{group_name, hull_skin, passage, place_of, walked_reach, Amiss, Beyond, Passage, PassageSpec, Place, HATCH};
use super::platforms::host_of;
use super::rim::{hold_like, is_shut_to_people, is_to_space, rim_note, rim_part, with_hold};
use crate::build::path_frames::col;
use super::theirs::{ends_at_door, is_theirs, is_users, their_gap};
use super::work::Work;
use crate::build::clearances::clearances_ft::DOOR_MIN_HEIGHT_FT;
use crate::build::door_builder::MakeDoorOptions;
use super::shape::long;
use crate::build::fresh_look::{laid_flat, Up};
use crate::build::doorway::SIDE_REACH_FT;
use crate::build::hull::kernel::inside2;
use crate::build::room_owned::{in_other_frame, OwnedState, WantedPart};
use crate::build::rooms::{list_mesh, num_setting};
use crate::build::shapes::{faces_from_polygons, reverse_facing, MIN_EDGE_FT};
use crate::checks::diagnostics_pathing::up_of;
use crate::companion::doors::door_record_of;
use crate::companion::room_look::{look_in, with_key, with_look};
use crate::companion::rooms::{link_frame, with_new_link};
use crate::companion::{DoorMade, Gap, GapReason, LinkEnd, OwnedJob, OwnedPart, RoomLink, RoomLinkKind, RoomRecord, RoomsEntry, Space, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::{encode_face_attr, FaceAttr};
use crate::format::part_types::{DOOR, HULL, HULL_VOID, MESH, PATH_WALK, ROOM_VOID, WINDOW};
use crate::format::parts::{Part, PartId};
use crate::js::jsmath::hypot2;
use crate::js::map::JsMap;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::args::FromValue;
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::{apply_point, invert_affine, multiply, Mat4};
use crate::model::state_parts::{DOOR_AUTOMATIC, DOOR_HULL, DOOR_OPEN};
use crate::model::transform::transform_faces;
use crate::planned::Makers;
use crate::vec3::{distance, dot, Vec2, Vec3};
use crate::wire::Value;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("addRoomLink", |a, _| Ok(Arc::new(AddRoomLink { spec: a.typed(0, "addRoomLink: spec")? })));
    makers.own("setRoomLink", |a, _| Ok(Arc::new(SetRoomLink { link: a.typed(0, "setRoomLink: link")?, patch: a.typed(1, "setRoomLink: patch")? })));
    makers.own("removeRoomLink", |a, _| Ok(Arc::new(RemoveRoomLink { link: a.typed(0, "removeRoomLink: link")? })));
    makers.own("closeGap", |a, _| Ok(Arc::new(CloseGap { link: a.typed(0, "closeGap: link")? })));
}

named! {
    pub enum JointKind { Door = "door", Opening = "opening", Window = "window" }
}
by_name!(JointKind);

/// The far side of a joint.
#[derive(Clone, PartialEq, Debug)]
pub enum Side {
    Room(RoomRef),
    Outside,
}

impl FromValue for Side {
    fn from_value(v: &Value, place: &str) -> Result<Side, SohError> {
        match v {
            Value::Str(s) if s == "outside" => Ok(Side::Outside),
            v => RoomRef::from_value(v, place).map(Side::Room),
        }
    }
}

/// The door of a link: one that is there, or how to make one (makeDoor's options, read by it).
#[derive(Clone)]
pub enum LinkDoor {
    Part(PartId),
    Make(Value),
    /// Taken out: what is left is the opening.
    Out,
}

impl FromValue for LinkDoor {
    fn from_value(v: &Value, place: &str) -> Result<LinkDoor, SohError> {
        match v {
            Value::Num(_) => PartId::from_value(v, place).map(LinkDoor::Part),
            Value::Obj(_) => Ok(LinkDoor::Make(v.clone())),
            Value::Str(s) if s == "none" => Ok(LinkDoor::Out),
            _ => Err(crate::api::plain::must_be(place, "a door's part id, makeDoor's options, or 'none'")),
        }
    }
}

bag! {
    /// `at`: the outline's plane in the ship, +z toward the first room. The widths a door needs are warnings, never refusals.
    pub struct LinkSpec {
        needs { kind: JointKind = "kind", from: RoomRef = "from", to: Side = "to", at: Mat4 = "at", outline: Outline = "outline" }
        may {
            door: LinkDoor = "door", crew: bool = "crew",
            /// To the outside: the opening's outline at the hull, in the plane of `outline`, which it is when left out (outer.rs).
            outer: Outline = "outer",
            /// An opening to the outside: whether a barrier keeps people from stepping off its rim (rim.rs). Left out: no.
            hold: bool = "hold",
        }
    }
}

bag! {
    #[derive(Default)]
    pub struct LinkPatch {
        may { at: Mat4 = "at", outline: Outline = "outline", door: LinkDoor = "door", crew: bool = "crew", outer: Outline = "outer", hold: bool = "hold" }
    }
}

/// Joins two rooms, or a room and the outside. A hatch in a floor gets its doorway and no path, and says it needs a ladder.
#[derive(Clone)]
pub struct AddRoomLink {
    pub spec: LinkSpec,
}

/// Moves or changes a joint: the old hole heals, the new one is cut.
#[derive(Clone)]
pub struct SetRoomLink {
    pub link: Text,
    pub patch: LinkPatch,
}

/// Takes any link away, with the parts Drydock keeps for it, and heals its wall.
#[derive(Clone)]
pub struct RemoveRoomLink {
    pub link: Text,
}

/// Tries a gap again: "Join".
#[derive(Clone)]
pub struct CloseGap {
    pub link: Text,
}

// ------------------------------------------------------------------ the edits

fn joint_kind(k: JointKind) -> RoomLinkKind {
    match k {
        JointKind::Door => RoomLinkKind::Door,
        JointKind::Opening => RoomLinkKind::Opening,
        JointKind::Window => RoomLinkKind::Window,
    }
}

/// A place in the ship as an end of a link on a room keeps it; in a corridor's side, with the leg it is on.
pub(super) fn end_on(e: &RoomsEntry, room: &Text, at: &Mat4) -> Result<LinkEnd, SohError> {
    let Some(r) = e.rooms.get(room) else { return refuse(format!("there is no room {room} in this ship")) };
    let at = multiply(&invert_affine(&r.frame)?, at).map(|x| x + 0.0);
    Ok(LinkEnd::Room { room: room.clone(), at, on: super::corridors::on_run(r, &at)? })
}

/// A link's parts for a record of it with other ends. The parts are still where they were, and are to be known there, or they read as moved by hand
/// and are left behind: what was written of them is said from the new place.
pub(super) fn parts_from(e: &Arc<RoomsEntry>, was: &Arc<RoomLink>, next: &RoomLink) -> Result<Vec<OwnedPart>, SohError> {
    Ok(match (link_frame(e, was), link_frame(e, &Arc::new(next.clone()))) {
        (Some(a), Some(b)) if a != b => in_other_frame(&was.parts, &multiply(&invert_affine(&b)?, &a)),
        _ => was.parts.clone(),
    })
}

/// The rooms a link is on, each once.
pub(super) fn rooms_of(l: &RoomLink) -> Vec<Text> {
    let mut out: Vec<Text> = vec![];
    for x in &l.ends {
        if let LinkEnd::Room { room, .. } = x {
            if !out.contains(room) {
                out.push(room.clone());
            }
        }
    }
    out
}

/// Changes what is remembered of a link.
pub(super) fn change_made(w: &mut Work, key: &Text, f: impl FnOnce(&mut LinkMade)) -> Result<(), SohError> {
    let l = w.link(key)?;
    let mut made = made_of(&l);
    f(&mut made);
    if made != made_of(&l) {
        w.set_link(key, with_made((*l).clone(), &made));
    }
    Ok(())
}

pub(super) fn room_name(w: &Work, key: &Text) -> String {
    w.room(key).map_or_else(|_| key.to_string(), |r| r.name.to_string())
}

/// The rooms whose parts depend on a link: those it is on, and for a flight those round the platforms it is on, which it is cut out of (steps.rs `flight_hole`).
pub(super) fn rooms_cut_by(w: &Work, l: &RoomLink) -> Vec<Text> {
    let mut out = rooms_of(l);
    if matches!(l.kind, RoomLinkKind::Ladder | RoomLinkKind::Stairs | RoomLinkKind::Slope) {
        let e = w.rooms();
        for host in rooms_of(l).iter().filter_map(|r| host_of(&e, r)) {
            if !out.contains(&host) {
                out.push(host);
            }
        }
    }
    out
}

/// Has a link's rooms and its own parts made again.
pub(super) fn remake_with_rooms(w: &mut Work, key: &Text) -> Result<(), SohError> {
    let rooms = rooms_cut_by(w, &*w.link(key)?).into_iter().filter(|r| w.room(r).is_ok()).collect();
    remake(w, &Remake { rooms, links: vec![key.clone()], ..Remake::default() })
}

fn make_options(v: &Value) -> Result<MakeDoorOptions, SohError> {
    MakeDoorOptions::from_value(v, "can't make the door")
}

const NOT_HELD: &str = "only an opening to the outside has a rim to hold: a door and a window hold people themselves, and between rooms people walk through";

/// What an outline has to be: three corners or more round some area.
pub(super) fn check_outline(o: &Outline) -> Result<(), SohError> {
    let size = size_of(&o.0);
    if o.0.len() < 3 || size[0] < 0.1 || size[1] < 0.1 {
        return refuse("an opening needs an outline of three corners or more, at least 0.1 ft (0.03 m) across");
    }
    Ok(())
}

/// Gives a link its door: one that is there, or one made from its outline.
fn give_door(w: &mut Work, key: &Text, door: Option<&LinkDoor>) -> Result<(), SohError> {
    if let Some(LinkDoor::Part(id)) = door {
        let Some(p) = w.design().parts.held(*id) else { return refuse(format!("there is no part {id} in this ship")) };
        if p.ty != DOOR {
            return refuse(format!("part {id} is not a door; make a door of it first, or leave the door out and one is made from the outline"));
        }
        if let Some((other, _)) = w.rooms().links.iter().find(|(k, l)| *k != key && (l.part == Some(*id) || made_of(l).held.iter().any(|h| h.part == *id))) {
            return refuse(format!("door {id} is already the door of {other}"));
        }
        let at = place_in_ship(w, key)?;
        let held = held_at(w, *id, &at, None, false);
        w.change_rooms(|e| {
            if let Some(l) = e.links.get(key).cloned() {
                e.links.insert(key.clone(), Arc::new(RoomLink { part: Some(*id), ..(*l).clone() }));
            }
        });
        if let Some(d) = made_of(&*w.link(key)?).down.filter(|d| matches!(d.by, DownBy::Ramp | DownBy::Stairs)) {
            w.note(format!("People still go down the {}, but it isn't drawn: it is drawn as part of the open door, and Drydock doesn't change a door of yours.", d.by.name()));
        }
        return change_made(w, key, |m| {
            m.held.retain(|h| h.stop.is_some());
            m.held.extend(held);
            m.down.iter_mut().for_each(|d| d.treads = None);
        });
    }
    let opts = match door {
        Some(LinkDoor::Make(v)) => make_options(v)?,
        _ => MakeDoorOptions::default(),
    };
    shape_door(w, key, &opts)
}

/// Where a link is in the ship: its first end.
pub(super) fn place_in_ship(w: &Work, key: &Text) -> Result<Mat4, SohError> {
    match link_frame(&w.rooms(), &w.link(key)?) {
        Some(m) => Ok(m),
        None => refuse(format!("the first room of {key} is gone")),
    }
}

/// Makes a joint's or an entrance's door from its outline, or makes the one it has again. An entrance's ramp or stairs come back into it with
/// the next `remake_link`.
pub(super) fn shape_door(w: &mut Work, key: &Text, opts: &MakeDoorOptions) -> Result<(), SohError> {
    let l = w.link(key)?;
    let made = made_of(&l);
    let j = joint_of(w, &l)?;
    let hull = matches!(l.ends.get(1), Some(LinkEnd::Outside { .. }));
    let hangar = made.down.as_ref().and_then(|d| d.hangar);
    let floor = passage(w.design(), &spec_of(&j, &l, None, &made)?)?.floor;
    let bits = hangar.map_or(0, |vehicles| 0x02 | if vehicles { 0x04 } else { 0 });
    let voids = [0, 1].map(|i| if let Beyond::Walked(v) = &j.sides[i] { v.clone() } else { vec![] });
    let place = super::outer::at_hull(&j.place);
    let spec = LeafSpec {
        place: &place,
        walls: j.walls,
        at_far: hull,
        floor,
        voids,
        opts,
        hull,
        access: if hull { DOOR_HULL } else { DOOR_AUTOMATIC },
        stop: None,
        bits,
        group: j.group.clone(),
        attr: j.attr.clone(),
        grid: j.grid,
    };
    let id = make_leaf(w, l.part.filter(|id| w.design().parts.held(*id).is_some()), &spec)?;
    let held = held_at(w, id, &j.at, None, true);
    w.set_link(key, super::outer::with_fresh_leaf(RoomLink { part: Some(id), ..(*w.link(key)?).clone() }));
    change_made(w, key, |m| {
        m.held.retain(|h| h.stop.is_some());
        m.held.extend(held);
        m.down.iter_mut().for_each(|d| d.treads = None);
    })
}

/// Other openings on the same wall that this one runs into, by the rooms they join.
fn clashes(w: &Work, key: &Text) -> Result<Vec<String>, SohError> {
    let l = w.link(key)?;
    let mut out = vec![];
    for room in rooms_of(&l) {
        let all = super::openings::openings_of(w.companion(), &room)?;
        let Some((_, mine)) = all.iter().find(|(k, _)| k == key) else { continue };
        let (inv, a) = (invert_affine(&mine.at)?, mine.straight());
        for (k, o) in all.iter().filter(|(k, _)| k != key) {
            let there = multiply(&inv, &o.at);
            if there[10] < HATCH || there[11].abs() > SIDE_REACH_FT / 2.0 {
                continue;
            }
            let b: Vec<Vec2> = o.straight().iter().map(|p| apply_point(&there, &[p[0], p[1], 0.0])).map(|p| [p[0], p[1]]).collect();
            if meet(&a, &b) {
                let other = w.link(k)?;
                let far: Vec<String> = rooms_of(&other).iter().filter(|r| **r != room).map(|r| room_name(w, r)).collect();
                out.push(if far.is_empty() { format!("the opening from {} to the outside", room_name(w, &room)) } else { format!("the opening between {} and {}", room_name(w, &room), far.join(" and ")) });
            }
        }
    }
    out.dedup();
    Ok(out)
}

/// Whether two outlines in one plane share some area.
fn meet(a: &[Vec2], b: &[Vec2]) -> bool {
    let turn = |p: &Vec2, q: &Vec2, r: &Vec2| (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
    let sides = |l: &[Vec2]| (0..l.len()).map(|i| (l[i], l[(i + 1) % l.len()])).collect::<Vec<_>>();
    let cross = sides(a).iter().any(|(p, q)| sides(b).iter().any(|(r, s)| turn(p, q, r) * turn(p, q, s) < -1e-9 && turn(r, s, p) * turn(r, s, q) < -1e-9));
    cross || inside2(&super::openings::middle2(a), b) || inside2(&super::openings::middle2(b), a)
}

/// What the answer says of a new or changed joint.
pub(super) fn joint_notes(w: &mut Work, key: &Text) -> Result<(), SohError> {
    let l = w.link(key)?;
    for c in clashes(w, key)? {
        w.note(format!("This runs into {c} on the same wall. Both are there; move one of them."));
    }
    if let Some(g) = &l.gap {
        w.note(format!("The two sides aren't joined there: {}. The place is kept as a gap; Join tries it again.", super::follow::gap_says(&w.rooms(), &l, g.why)));
        return Ok(());
    }
    passage_notes(w, &l)?;
    let j = joint_of(w, &l)?;
    let between = if j.out.is_none() && matches!(j.sides[1], Beyond::Outside) && hull_skin(w.design(), &j.place)?.is_none() { room_in_the_way(w, &l, &j.at)? } else { None };
    if let Some(r) = &between {
        w.note(format!("{} is between this and the hull, so the hull isn't cut: only the wall is open.", room_name(w, r)));
    }
    if matches!(l.kind, RoomLinkKind::Window) {
        return Ok(());
    }
    if is_to_space(&l) {
        let held = rim_note(w.companion(), &l, &j).filter(|_| between.is_none());
        w.notes(held);
        if j.place.level {
            return Ok(());
        }
    }
    if j.place.level {
        let same = |x: &RoomLink| {
            let (a, b) = (rooms_of(x), rooms_of(&l));
            a.len() == b.len() && a.iter().all(|r| b.contains(r))
        };
        let ladder = w.rooms().links.values().any(|x| x.kind == RoomLinkKind::Ladder && x.gap.is_none() && same(x));
        if !ladder {
            w.note("This is a hatch in a floor or ceiling, so nobody walks through it: add a ladder through it for people to use it.");
        }
    } else if l.kind == RoomLinkKind::Opening && size_of(&l.outline)[1] < DOOR_MIN_HEIGHT_FT {
        w.note(format!("The opening is {} high, lower than the {} of the lowest door Drydock makes: people may get stuck in it.", long(size_of(&l.outline)[1]), long(DOOR_MIN_HEIGHT_FT)));
    }
    Ok(())
}

/// Why people or crew can't go through a joint as it is, and whether there is a hull before it. Nothing of a window, of a door that came with its own way through, and of a room to look
/// at alone. A room in the way of the hull is `joint_notes`' to name.
fn passage_notes(w: &mut Work, l: &RoomLink) -> Result<(), SohError> {
    if l.kind == RoomLinkKind::Window || is_theirs(l) {
        return Ok(());
    }
    let j = joint_of(w, l)?;
    if j.sides.iter().any(|s| matches!(s, Beyond::Walked(v) if v.is_empty())) {
        return Ok(());
    }
    let between = room_in_the_way(w, l, &j.at)?.is_some();
    let at = Opening { at: j.at, outline: l.outline.clone() }.middle();
    let amiss = passage_of(w, l, &j)?.amiss;
    w.notes(amiss.into_iter().filter(|x| !(between && *x == Amiss::NoHull)).map(|x| x.words(&at)));
    Ok(())
}

/// What to say of a joint whose two floors are more than a step apart.
pub(super) fn step_note(w: &Work, key: &Text) -> Result<Option<String>, SohError> {
    let l = w.link(key)?;
    if l.gap.is_some() || l.kind == RoomLinkKind::Window || is_theirs(&l) {
        return Ok(None);
    }
    let j = joint_of(w, &l)?;
    let at = Opening { at: j.at, outline: l.outline.clone() }.middle();
    Ok(passage_of(w, &l, &j)?.amiss.iter().find(|x| matches!(x, Amiss::Step(_))).map(|x| x.words(&at)))
}

/// A gap's reason in words, after "The two sides aren't joined there:".
pub fn gap_words(why: GapReason) -> &'static str {
    match why {
        GapReason::FarEndGone => "the room at the other end is gone",
        GapReason::NotACorridor => "neither room is a hallway, so nothing stretched to follow",
        GapReason::Edited => "a part there was changed by hand, and Drydock leaves it as it is",
        GapReason::NoWall => "a room has no wall under the opening",
        GapReason::Height => "the floors are at different heights",
        GapReason::TooShort => "the wall ends inside the opening",
        GapReason::TurnsBack => "the way would turn back on itself",
        GapReason::TooNarrow => "it would be too narrow for people",
        GapReason::ThroughRoom => "another room is in the way",
        GapReason::ThroughHull => "the hull is in the way",
    }
}

impl Op for AddRoomLink {
    fn label(&self) -> String {
        match self.spec.kind {
            JointKind::Door => "Add door",
            JointKind::Opening => "Add opening",
            JointKind::Window => "Add window",
        }
        .to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        add_joint(&mut w, &self.spec)?;
        Ok(w.finish(before))
    }
}

/// Joins two rooms, or a room and the outside, on the work so far: `AddRoomLink`, and the doors of a new corridor.
pub(super) fn add_joint(w: &mut Work, s: &LinkSpec) -> Result<Text, SohError> {
    joined(w, s, false, true)
}

/// The same for the counterpart of a joint that is there, a twin's or a copy's: it keeps to the hull only if that one does.
pub(super) fn add_joint_like(w: &mut Work, s: &LinkSpec, like: &RoomLink) -> Result<Text, SohError> {
    let key = joined(w, &LinkSpec { hold: if s.kind == JointKind::Opening { hold_like(like) } else { None }, ..s.clone() }, false, keeps_to_hull(like))?;
    if lifted(like).up != 0.0 {
        w.set_link(&key, as_lifted((*w.link(&key)?).clone(), like));
    }
    Ok(key)
}

/// The same for the whole end of a hallway: the outline is what of that end lies on the other room's wall, now and whenever they change.
pub(super) fn add_open(w: &mut Work, s: &LinkSpec) -> Result<Text, SohError> {
    joined(w, s, true, false)
}

fn joined(w: &mut Work, s: &LinkSpec, whole: bool, keeps: bool) -> Result<Text, SohError> {
    check_outline(&s.outline)?;
    let first = w.key(&s.from)?;
    let mut ends = vec![end_on(&w.rooms(), &first, &s.at)?];
    ends.push(match &s.to {
        Side::Outside => LinkEnd::Outside { at: s.at },
        Side::Room(r) => {
            let k = w.key(r)?;
            if k == first {
                return refuse("a door, an opening or a window joins two different rooms, or a room and the outside");
            }
            end_on(&w.rooms(), &k, &s.at)?
        }
    });
    if s.door.is_some() && s.kind != JointKind::Door {
        return refuse("only a connection of the kind 'door' has a door");
    }
    if matches!(s.door, Some(LinkDoor::Out)) {
        return refuse("a connection of the kind 'door' is made with one; for a way without a door make an opening");
    }
    if s.outer.is_some() && !matches!(s.to, Side::Outside) {
        return refuse("only a connection to the outside has an outline at the hull");
    }
    if s.hold.is_some() && !(s.kind == JointKind::Opening && matches!(s.to, Side::Outside)) {
        return refuse(NOT_HELD);
    }
    let (e, key) = with_new_link(&w.rooms(), joint_kind(s.kind), ends, &mut |l| {
        l.outline = s.outline.0.clone();
        l.crew = s.crew.unwrap_or(true);
        l.extra = with_look(l.extra.take(), &fresh_look(w.design(), false, false));
        l.extra = with_outer(l.extra.take(), s.outer.as_ref());
        if keeps {
            *l = with_keeping(l.clone());
        }
        *l = with_hold(l.clone(), s.hold);
    });
    w.set_rooms(e);
    let mut gap = None;
    if whole {
        w.set_link(&key, with_open((*w.link(&key)?).clone(), true));
        gap = follow_open(w, &key)?;
    } else {
        mark_open(w, &key)?;
    }
    if gap.is_none() {
        gap = joint_gap(w, &key)?;
    }
    w.set_link(&key, RoomLink { gap, ..(*w.link(&key)?).clone() });
    // The walls and walked spaces first: the door is as thick as what it stands in, and its switches need the floor.
    remake_with_rooms(w, &key)?;
    if s.kind == JointKind::Door {
        give_door(w, &key, s.door.as_ref())?;
        remake_with_rooms(w, &key)?;
    }
    joint_notes(w, &key)?;
    Ok(key)
}

impl Op for SetRoomLink {
    fn label(&self) -> String {
        "Change connection".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        self.on(&mut w)?;
        Ok(w.finish(before))
    }
}

impl SetRoomLink {
    /// The same on the work so far.
    pub(super) fn on(&self, mut w: &mut Work) -> Result<(), SohError> {
        let (key, p) = (&self.link, &self.patch);
        let l = w.link(key)?;
        if !matches!(l.kind, RoomLinkKind::Door | RoomLinkKind::Opening | RoomLinkKind::Window | RoomLinkKind::Entrance) {
            return refuse(format!("{key} is a lift or steps, which have edits of their own"));
        }
        if p.door.is_some() && l.kind == RoomLinkKind::Window {
            return refuse("a window has no door");
        }
        if matches!(p.door, Some(LinkDoor::Out)) && l.kind == RoomLinkKind::Entrance {
            return refuse("a way in is made with its door; delete it, or make an opening to the outside instead");
        }
        if let Some(o) = &p.outline {
            check_outline(o)?;
        }
        let mut outline = p.outline.clone();
        match &p.door {
            Some(LinkDoor::Out) if l.kind == RoomLinkKind::Door => take_door_out(&mut w, key)?,
            Some(door @ (LinkDoor::Part(_) | LinkDoor::Make(_))) if l.kind == RoomLinkKind::Opening => {
                // In a hallway's whole end a door gets wall round it.
                if outline.is_none() && is_open(&l) && l.gap.is_none() {
                    outline = Some(door_in(&w, &l, if let LinkDoor::Part(id) = door { Some(*id) } else { None })?);
                }
                w.set_link(key, with_open(RoomLink { kind: RoomLinkKind::Door, ..(*l).clone() }, false));
            }
            _ => {}
        }
        let l = w.link(key)?;
        if p.outer.is_some() && !l.ends.iter().any(|e| matches!(e, LinkEnd::Outside { .. })) {
            return refuse("only a connection to the outside has an outline at the hull");
        }
        if p.hold.is_some() && !is_to_space(&l) {
            return refuse(NOT_HELD);
        }
        let moved = p.at.is_some() || outline.is_some() || p.outer.is_some();
        if let Some((at, was)) = p.at.as_ref().zip(place_in_ship(&w, key).ok()).filter(|_| is_theirs(&l)) {
            // Their door goes there with all it has.
            let ids: Vec<PartId> = l.part.into_iter().chain(l.parts.iter().filter(|x| is_users(x)).filter_map(|x| x.part)).collect();
            w.move_parts(&ids, &multiply(at, &invert_affine(&was)?))?;
        }
        if moved {
            // The old hole closes where it is before the record says another place.
            heal_cuts(&mut w, key)?;
            if l.kind == RoomLinkKind::Window {
                // Its glass has the old wall's shape.
                w.rebuild(key, &[], &[])?;
            }
            let l = w.link(key)?;
            let mut next = (*l).clone();
            if let Some(o) = &outline {
                next.outline = o.0.clone();
            }
            if let Some(o) = &p.outer {
                next.extra = with_outer(next.extra.take(), Some(o));
            }
            if let Some(at) = &p.at {
                let e = w.rooms();
                next = moved_by_hand(next, rise_of(&e, &l, at));
                next.extra = with_key(next.extra.take(), super::copies_follow::SHOULD_BE, None);
                for x in &mut next.ends {
                    *x = match x {
                        LinkEnd::Outside { .. } => LinkEnd::Outside { at: *at },
                        LinkEnd::Room { room, .. } => end_on(&e, &room.clone(), at)?,
                    };
                }
                if !is_theirs(&l) {
                    next.parts = parts_from(&e, &l, &next)?;
                }
            }
            w.set_link(key, with_keeping(next));
            mark_open(&mut w, key)?;
        }
        if p.hold.is_some() {
            w.set_link(key, with_hold((*w.link(key)?).clone(), p.hold));
        }
        if let Some(crew) = p.crew {
            w.set_link(key, RoomLink { crew, ..(*w.link(key)?).clone() });
        }
        if w.link(key)?.planned {
            return Ok(());
        }
        let gap = joint_gap(&w, key)?;
        w.set_link(key, RoomLink { gap, ..(*w.link(key)?).clone() });
        remake_with_rooms(&mut w, key)?;
        let l = w.link(key)?;
        if p.crew == Some(true) && is_theirs(&l) && !l.parts.iter().any(|x| x.job == OwnedJob::Path && x.part.is_some()) {
            // Their door has no path for crew, and now it is asked for.
            remake_link(&mut w, key, &["path".to_owned()])?;
        }
        let shaped = made_of(&*w.link(key)?).held.iter().find(|h| h.stop.is_none()).is_some_and(|h| h.shaped);
        if let Some(door) = p.door.as_ref().filter(|d| !matches!(d, LinkDoor::Out)) {
            let old = w.link(key)?.part.filter(|_| shaped);
            if let (LinkDoor::Part(id), Some(old)) = (door, old) {
                if old != *id {
                    w.set_link(key, RoomLink { part: None, ..(*w.link(key)?).clone() });
                    delete_doors(&mut w, key, &[old])?;
                }
            }
            if matches!(door, LinkDoor::Make(_)) && !shaped {
                // The user's own door stays in the ship; the joint gets one of Drydock's.
                w.set_link(key, RoomLink { part: None, ..(*w.link(key)?).clone() });
            }
            give_door(&mut w, key, Some(door))?;
            remake_with_rooms(&mut w, key)?;
        } else if outline.is_some() && w.link(key)?.part.is_some() {
            if shaped {
                let opts = as_it_was(&w, key)?;
                shape_door(&mut w, key, &opts)?;
                remake_with_rooms(&mut w, key)?;
            } else {
                w.note("The door keeps its own shape, since Drydock didn't make it. Only the opening round it changed.");
            }
        }
        joint_notes(&mut w, key)?;
        Ok(())
    }
}

/// Deletes doors that a link no longer names. Its doorway and path are made again without them first: deleting a part takes its number out of the settings of those tied to it,
/// and with other settings than Drydock wrote they would read as changed by hand from then on.
fn delete_doors(w: &mut Work, key: &Text, doors: &[PartId]) -> Result<(), SohError> {
    remake_link(w, key, &[])?;
    for id in doors {
        if w.design().parts.held(*id).is_some() {
            w.delete(*id)?;
        }
    }
    Ok(())
}

/// Takes the door out of a joint and leaves the opening it stood in. A door Drydock made goes; one of theirs stays in the ship.
fn take_door_out(w: &mut Work, key: &Text) -> Result<(), SohError> {
    let l = w.link(key)?;
    if is_theirs(&l) {
        return refuse("this door came with the ship, with a doorway of its own. Delete the door part itself, and join the rooms with an opening");
    }
    let mine: Vec<PartId> = made_of(&l).held.iter().filter(|h| h.shaped && h.stop.is_none()).map(|h| h.part).collect();
    w.set_link(key, RoomLink { kind: RoomLinkKind::Opening, part: None, ..(*l).clone() });
    change_made(w, key, |m| m.held.retain(|h| h.stop.is_some()))?;
    delete_doors(w, key, &mine)?;
    if l.part.is_some_and(|id| !mine.contains(&id)) {
        w.note("Its door stays in the ship, since Drydock didn't make it.");
    }
    Ok(())
}

/// The options that make a joint's door move as it does now.
pub(super) fn as_it_was(w: &Work, key: &Text) -> Result<MakeDoorOptions, SohError> {
    use crate::companion::DoorMotion::{Slide, Split};
    let l = w.link(key)?;
    let Some(id) = l.part else { return Ok(MakeDoorOptions::default()) };
    let r = door_record_of(w.companion(), id);
    // A slide goes as far as the leaf is wide, so another width is another distance: left to the default.
    let motion = r.as_ref().and_then(|r| r.motion).filter(|m| !matches!(m, Slide { .. } | Split { distance_ft: Some(_) })).map(Ok);
    let access = w.design().parts.held(id).and_then(|p| num_setting(p, "door_access")).filter(|a| [0.0, 1.0, 5.0, 6.0].contains(a));
    Ok(MakeDoorOptions { motion, preset: r.map(|r| r.preset), access, ..MakeDoorOptions::default() })
}

impl Op for RemoveRoomLink {
    fn label(&self) -> String {
        "Remove connection".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        remove_link(&mut w, &self.link)?;
        Ok(w.finish(before))
    }
}

/// Takes a link away with the parts Drydock keeps for it, heals its walls and has its rooms made again.
pub(super) fn remove_link(w: &mut Work, key: &Text) -> Result<(), SohError> {
    let l = w.link(key)?;
    heal_cuts(w, key)?;
    let kept = w.rebuild(key, &[], &[])?;
    let made = made_of(&*w.link(key)?);
    let mine: Vec<PartId> = made.held.iter().filter(|h| h.shaped).map(|h| h.part).chain(l.part.filter(|_| l.kind == RoomLinkKind::Lift)).collect();
    if kept.iter().any(|k| k.state == OwnedState::Edited) {
        w.note("Parts of it you changed by hand are still in the ship.");
    }
    if made.held.iter().any(|h| !h.shaped && w.design().parts.held(h.part).is_some()) {
        w.note("Its door stays in the ship, since Drydock didn't make it.");
    }
    let rooms: Vec<Text> = rooms_cut_by(w, &l).into_iter().filter(|r| w.room(r).is_ok()).collect();
    for id in mine {
        if w.design().parts.held(id).is_some() {
            w.delete(id)?;
        }
    }
    w.change_rooms(|e| drop(e.links.remove(key)));
    remake(w, &Remake { rooms, ..Remake::default() })
}

impl Op for CloseGap {
    fn label(&self) -> String {
        "Join".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let key = &self.link;
        let mut w = Work::begin(before)?;
        if w.link(key)?.gap.is_none() {
            w.note("It is joined already.");
            return Ok(w.finish(before));
        }
        refresh_gap(&mut w, key)?;
        let l = w.link(key)?;
        if let Some(g) = &l.gap {
            w.note(format!("It still can't be joined: {}.", super::follow::gap_says(&w.rooms(), &l, g.why)));
            return Ok(w.finish(before));
        }
        remake_with_rooms(&mut w, key)?;
        Ok(w.finish(before))
    }
}

// ------------------------------------------------------------------ a joint read from the ship

/// A door's, opening's, window's or entrance's place as the ship has it now.
pub(super) struct Joint {
    /// In the ship.
    pub at: Mat4,
    pub place: Place,
    /// The up of the first room there.
    pub up: Vec3,
    pub sides: [Beyond; 2],
    /// Where its two bare walls are along the axis: the far one's, then the first room's. Equal where they touch.
    pub walls: Vec2,
    /// The rims on the two walls, in the opening's own frame; None where a room shows no wall.
    pub rims: [Option<Vec<Vec3>>; 2],
    pub group: String,
    pub attr: Option<Vec<u8>>,
    /// How the texture lies on the wall that `attr` is of, when Drydock drew it.
    pub grid: Option<Grid>,
    /// The way to a hull that is far off, or that it meets with another outline.
    pub out: Option<WayOut>,
}

/// The parts a room's people walk in.
pub(super) fn walked_parts(d: &Design, r: &RoomRecord) -> Vec<Arc<Part>> {
    let own = r.parts.iter().filter(|p| p.job == OwnedJob::Walked).filter_map(|p| d.parts.held(p.part?));
    own.filter(|p| p.ty == ROOM_VOID).cloned().collect()
}

/// A room's up at a place: its walked part's there, else its floor's.
pub(super) fn up_at(d: &Design, r: &RoomRecord, at: &Vec3) -> Result<Vec3, SohError> {
    let mut best: Option<(f64, &Arc<Part>)> = None;
    let all = walked_parts(d, r);
    for p in &all {
        let Some(b) = super::extent::part_bounds(p) else { continue };
        let off: Vec3 = std::array::from_fn(|k| (b.min[k] - at[k]).max(at[k] - b.max[k]).max(0.0));
        let far = dot(&off, &off);
        if best.is_none_or(|x| far < x.0) {
            best = Some((far, p));
        }
    }
    match best {
        Some((_, p)) if num_setting(p, "gravity") == Some(1.0) => up_of(p),
        _ => Ok(col(&r.frame, 2)),
    }
}

/// The group a room's parts are in.
pub(super) fn group_of_room(d: &Design, r: &RoomRecord) -> String {
    r.parts.iter().filter_map(|p| d.parts.held(p.part?)).map(|p| group_name(p)).find(|g| !g.is_empty()).unwrap_or_default()
}

pub(super) fn joint_of(w: &Work, l: &RoomLink) -> Result<Joint, SohError> {
    let (d, e) = (w.design(), w.rooms());
    let Some(at) = link_frame(&e, &Arc::new(l.clone())) else { return refuse("the first room of the connection is gone") };
    let o = Opening { at, outline: l.outline.clone() };
    let middle = o.middle();
    let mut first: Option<Arc<RoomRecord>> = None;
    let mut sides = [Beyond::Outside, Beyond::Outside];
    let mut rims: [Option<Vec<Vec3>>; 2] = [None, None];
    let mut reach = [0.0; 2];
    let (mut attr, mut grid) = (None, None);
    for (i, x) in l.ends.iter().take(2).enumerate() {
        let LinkEnd::Room { room, .. } = x else { continue };
        let Some(r) = e.rooms.get(room) else { continue };
        sides[i] = Beyond::Walked(walked_parts(d, r));
        reach[i] = walked_reach(w, r)?;
        // What opens onto a platform is in the wall of its room.
        let in_wall = walled_by(w, l, i)?;
        let of = in_wall.as_ref().unwrap_or(r);
        let here = o.moved(&invert_affine(&of.frame)?);
        let here = if i == 0 { here } else { here.turned() };
        let wall = wall_under(w, of, &here)?;
        // A room that shows no walls there has none to line or to stand a door in.
        let shown = of.surfaces.walls || !matches!(of.seen, Space::Pieces(_) | Space::Run(_) | Space::Body(_));
        if let Ok(wall) = wall {
            if shown && attr.is_none() {
                attr = Some(wall.attr.clone());
                grid = if wall.key.is_some() { grid_of(of)? } else { None };
            }
            // As the first room sees it: the far wall's corners were read from the other side.
            let rim: Vec<Vec3> = if i == 0 { wall.rim } else { wall.rim.iter().rev().map(|p| [-p[0], p[1], -p[2]]).collect() };
            rims[i] = shown.then_some(rim);
        }
        first = first.or_else(|| Some(r.clone()));
    }
    let up = match &first {
        Some(r) => up_at(d, r, &middle)?,
        None => [0.0, 0.0, 1.0],
    };
    let mut place = Place { open: is_open(l), reach, ..place_of(&o, &up)? };
    let mut skin = if matches!(sides[1], Beyond::Outside) { hull_skin(d, &place)? } else { None };
    let out = way_out(w, l, &at, skin.is_some())?;
    if let Some(x) = &out {
        let turn = multiply(&invert_affine(&place.frame)?, &at);
        let line = x.outline.iter().map(|p| apply_point(&turn, &[p[0], p[1], 0.0])).map(|p| [p[0], p[1]]).collect();
        place.out = Some((x.skin, line));
        skin = Some(x.skin);
    }
    let mean = |rim: &Option<Vec<Vec3>>| rim.as_ref().map(|r| r.iter().map(|p| p[2]).sum::<f64>() / r.len() as f64);
    let near = mean(&rims[0]);
    let far = match (&sides[1], mean(&rims[1])) {
        (Beyond::Outside, _) => skin.map(|s| s[0]),
        (_, z) => z,
    };
    let walls = match (far, near) {
        (Some(a), Some(b)) => [a.min(b), b.max(a)],
        (Some(a), None) | (None, Some(a)) => [a, a],
        (None, None) => [0.0, 0.0],
    };
    let group = first.as_ref().map(|r| group_of_room(d, r)).unwrap_or_default();
    Ok(Joint { at, place, up, sides, walls, rims, group, attr, grid, out })
}

fn spec_of<'a>(j: &'a Joint, l: &RoomLink, door: Option<PartId>, made: &LinkMade) -> Result<PassageSpec<'a>, SohError> {
    let hangar = made.down.as_ref().is_some_and(|d| d.hangar.is_some());
    Ok(PassageSpec {
        place: &j.place,
        sides: j.sides.clone(),
        door,
        prefix: "",
        path: (l.crew && !is_shut_to_people(l, j)) || hangar,
        path_into_ft: hangar.then_some(super::entrances::INTO_HANGAR_FT),
        to_owner: invert_affine(&j.at)?,
    })
}

/// The passage of a joint or an entrance, in the link's frame. A part the door already has from its maker isn't made twice.
pub(super) fn passage_of(w: &Work, l: &RoomLink, j: &Joint) -> Result<Passage, SohError> {
    let mut out = passage(w.design(), &spec_of(j, l, l.part, &made_of(l))?)?;
    if let Some(door) = l.part {
        let mine = |id: PartId| l.parts.iter().any(|p| p.part == Some(id));
        let has = |ty: u8| {
            let tied = |p: &Arc<Part>| p.ty == ty && num_setting(p, "assoc_part") == Some(f64::from(door.0)) && num_setting(p, "assoc_state") == Some(f64::from(DOOR_OPEN.0));
            w.design().parts.iter().any(|p| tied(p) && !mine(p.id))
        };
        for ty in [ROOM_VOID, HULL_VOID, PATH_WALK].into_iter().filter(|ty| has(*ty)) {
            out.wanted.retain(|p| p.ty != ty);
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------ making it again

pub(super) fn wanted(job: OwnedJob, key: &str, ty: u8, faces: Arc<Mesh>, group: &str) -> WantedPart {
    WantedPart { job, key: key.to_owned(), ty, faces: Some(faces), ends: None, facing: None, group: group.to_owned(), settings: JsMap::new(), surfaces: None }
}

pub(super) fn in_looks(m: &Arc<Mesh>, attr: &[u8]) -> Arc<Mesh> {
    let mut b = MeshBuilder::new(m.corners_len() / 3, m.faces() as usize);
    let (pos, nrm) = (m.shape.pos.view(), m.nrm.view());
    for f in 0..m.faces() {
        m.corners(f).for_each(|c| b.corner(*pos.at(c), *nrm.at(c), m.uv.at(c), m.trailer(c)));
        b.face(m.kind(f), attr, m.face_edges(f), None);
        b.as_in(m, f);
    }
    b.finish(None)
}

/// Two walls nearer each other than this touch: there is nothing to line.
const TOUCH_FT: f64 = 0.05;

/// The inside of the hole between two walls, facing into it, in the opening's frame. None where the walls touch or one isn't shown.
fn lining(j: &Joint, far: Option<Vec<Vec3>>) -> Result<Option<Arc<Mesh>>, SohError> {
    let (Some(a), Some(b)) = (&j.rims[0], far) else { return Ok(None) };
    let n = a.len();
    if b.len() != n {
        return Ok(None);
    }
    if (0..n).all(|i| a[i][2] - b[i][2] < TOUCH_FT) {
        return Ok(None);
    }
    let mut polys = vec![];
    for i in 0..n {
        let k = (i + 1) % n;
        // Where the walls meet at one end of a side, what is between them there is one triangle.
        let open = [a[i][2] - b[i][2] >= MIN_EDGE_FT, a[k][2] - b[k][2] >= MIN_EDGE_FT];
        if open[1] {
            polys.push(vec![b[i], b[k], a[k]]);
        }
        if open[0] {
            polys.push(vec![b[i], if open[1] { a[k] } else { b[k] }, a[i]]);
        }
    }
    if polys.is_empty() {
        return Ok(None);
    }
    let m = reverse_facing(&faces_from_polygons(&polys, Some("can't line the opening"))?);
    Ok(Some(match &j.attr {
        Some(a) => in_looks(&m, a),
        None => m,
    }))
}

/// The far wall's rim, matched corner for corner to the near one's.
fn far_rim(w: &Work, j: &Joint) -> Result<Option<Vec<Vec3>>, SohError> {
    let Some(near) = &j.rims[0] else { return Ok(None) };
    if let Some(far) = &j.rims[1] {
        let of = |p: &Vec3| far.iter().min_by(|a, b| hypot2(a[0] - p[0], a[1] - p[1]).total_cmp(&hypot2(b[0] - p[0], b[1] - p[1]))).map(|q| [p[0], p[1], q[2]]);
        return Ok(near.iter().map(of).collect());
    }
    if !matches!(j.sides[1], Beyond::Outside) {
        return Ok(None);
    }
    // To the first hull face behind the wall, whichever way it faces, beside each corner of the hole.
    let inv = invert_affine(&j.at)?;
    let flat: Vec<Vec2> = near.iter().map(|p| [p[0], p[1]]).collect();
    let mid = super::openings::middle2(&flat);
    let mut out = vec![];
    for p in near {
        let l = hypot2(p[0] - mid[0], p[1] - mid[1]).max(1e-9);
        let q = [p[0] + (p[0] - mid[0]) / l * 0.1, p[1] + (p[1] - mid[1]) / l * 0.1];
        let small = [[q[0] - 0.05, q[1] - 0.05], [q[0] + 0.05, q[1] - 0.05], [q[0] + 0.05, q[1] + 0.05], [q[0] - 0.05, q[1] + 0.05]];
        let mut best = f64::NEG_INFINITY;
        for i in w.design().parts.index().of_type(HULL) {
            let Some(m) = w.design().parts.iter().nth(*i as usize).and_then(|p| list_mesh(p)) else { continue };
            for f in facets(m, &inv, &small, &[-SIDE_REACH_FT, p[2] - MIN_EDGE_FT]) {
                best = best.max((f.z[0] + f.z[1]) / 2.0);
            }
        }
        if best == f64::NEG_INFINITY {
            return Ok(None);
        }
        out.push([p[0], p[1], best]);
    }
    Ok(Some(out))
}

/// Glass: a quarter opaque, plain, as build/windows.rs has it.
fn glass_attr() -> Vec<u8> {
    encode_face_attr(&FaceAttr { tex_index: None, color_theme: None, opacity: Some(crate::build::windows::WINDOW_OPACITY as f32), paint: None, reflectivity: None, self_illumination: None, shine: None, surface_effect: None })
}

/// A window's glass in the link's frame: as it is while its place stands, else the shape of what the outline cuts from the outer
/// wall, curved where that is.
fn glass_of(w: &Work, l: &RoomLink, j: &Joint) -> Result<Arc<Mesh>, SohError> {
    let to_link = invert_affine(&j.at)?;
    let own = l.parts.iter().find(|p| p.job == OwnedJob::Lining && p.key == "glass" && !p.users);
    if let Some(m) = own.and_then(|p| w.design().parts.held(p.part?)).and_then(|p| list_mesh(p)) {
        return transform_faces(m, &to_link);
    }
    if let Some(m) = glass_anew(w, l, j)? {
        return Ok(m);
    }
    let o = Opening { at: j.at, outline: l.outline.clone() };
    let outline = o.straight();
    let e = w.rooms();
    let far: Option<Arc<Mesh>> = match l.ends.get(1) {
        Some(LinkEnd::Room { room, .. }) => match e.rooms.get(room) {
            Some(r) => Some(transform_faces(&skin_of(w, r)?.faces, &r.frame)?),
            None => None,
        },
        _ => {
            let mut b = MeshBuilder::new(0, 0);
            for i in w.design().parts.index().of_type(HULL) {
                if let Some(m) = w.design().parts.iter().nth(*i as usize).and_then(|p| list_mesh(p)) {
                    b.copy_faces(m, 0..m.faces());
                }
            }
            Some(b.finish(None))
        }
    };
    if let Some(m) = far.filter(|m| m.faces() > 0) {
        let mut found = facets(&m, &to_link, &outline, &[-SIDE_REACH_FT, SIDE_REACH_FT]);
        found.retain(|f| f.up < 0.0);
        let near = found.iter().map(|f| f.z[1]).fold(f64::NEG_INFINITY, f64::max);
        let [lo, hi] = super::openings::box2(&outline);
        found.retain(|f| f.z[1] >= near - (hi[0] - lo[0]).min(hi[1] - lo[1]).max(1.0));
        if let Some(cut) = super::openings::cut_sheet(&m, &j.at, &outline, &found)? {
            return transform_faces(&in_looks(&cut.piece, &glass_attr()), &to_link);
        }
    }
    // The wall is open there already: a flat pane where the far wall is.
    let z = j.walls[0];
    let pane = solid_between(&at_z(&outline, z + 0.02), &at_z(&outline, z), &crate::model::mat4::identity(), "can't make the glass")?;
    Ok(in_looks(&pane, &glass_attr()))
}

/// The glass of a window to the outside as the hull's skin is now, in the link's frame. None for one between rooms, and with no hull there.
pub(super) fn glass_anew(w: &Work, l: &RoomLink, j: &Joint) -> Result<Option<Arc<Mesh>>, SohError> {
    if !keeps_to_hull(l) {
        return Ok(None);
    }
    let Some(m) = glass_in_skin(w, l, &j.at)? else { return Ok(None) };
    transform_faces(&in_looks(&m, &glass_attr()), &invert_affine(&j.at)?).map(Some)
}

/// The parts a link of any kind wants, in its own frame (companion/rooms.rs `link_frame`): a door's, opening's or window's here, the
/// others' from lifts.rs, steps.rs and entrances.rs. None for a planned link and for a gap.
pub fn wanted_of_link(w: &Work, key: &Text) -> Result<Vec<WantedPart>, SohError> {
    let l = w.link(key)?;
    if l.planned || l.gap.is_some() {
        return Ok(vec![]);
    }
    match l.kind {
        RoomLinkKind::Lift => super::lifts::wanted_of_lift(w, key),
        RoomLinkKind::Ladder | RoomLinkKind::Stairs | RoomLinkKind::Slope => super::steps::wanted_of_steps(w, key),
        RoomLinkKind::Entrance => super::entrances::wanted_of_entrance(w, key),
        RoomLinkKind::Door | RoomLinkKind::Opening | RoomLinkKind::Window => {
            let j = joint_of(w, &l)?;
            let through = if l.kind == RoomLinkKind::Window { Passage::default() } else { passage_of(w, &l, &j)? };
            let mut out = through.wanted;
            if !out.is_empty() {
                out.extend(rim_part(w.companion(), &l, &j, through.floor)?);
            }
            let look = look_in(&l.extra);
            // Drawn with y up, as every joint is.
            out.extend(lining_part(w, &l, &j)?.map(|x| WantedPart { faces: x.faces.map(|m| look.map_or(m.clone(), |k| laid_flat(&m, Up::Y, k.feet))), ..x }));
            if l.kind == RoomLinkKind::Window {
                out.push(wanted(OwnedJob::Lining, "glass", WINDOW, glass_of(w, &l, &j)?, &j.group));
            }
            Ok(out)
        }
    }
}

pub(super) fn lining_part(w: &Work, l: &RoomLink, j: &Joint) -> Result<Option<WantedPart>, SohError> {
    if let (Some(x), Some(rim)) = (&j.out, &j.rims[0]) {
        let m = shaft(rim, &Opening { at: j.at, outline: l.outline.clone() }.straight(), x)?;
        return Ok(m.map(|m| wanted(OwnedJob::Lining, "lining", MESH, j.attr.as_ref().map_or(m.clone(), |a| in_looks(&m, a)), &j.group)));
    }
    Ok(lining(j, far_rim(w, j)?)?.map(|m| wanted(OwnedJob::Lining, "lining", MESH, m, &j.group)))
}

/// Closes every hole a link cut that is still as it was cut. One changed since stays, and the answer says so.
pub(super) fn heal_cuts(w: &mut Work, key: &Text) -> Result<(), SohError> {
    let l = w.link(key)?;
    let made = made_of(&l);
    if made.cuts.is_empty() {
        return Ok(());
    }
    for c in &made.cuts {
        if !close(w, key, c.part)? && w.design().parts.held(c.part).is_some() {
            w.note(format!("The hole in part {} was changed since it was cut, so it stays as it is.", c.part));
        }
    }
    change_made(w, key, |m| m.cuts.clear())
}

/// Whether a hole is where a link is, but for rounding.
pub(super) fn as_cut(a: &Mat4, b: &Mat4) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6)
}

/// How far along the axis a joint's walls can lie: from behind the far one to before the first.
fn wall_range(j: &Joint) -> Vec2 {
    const PAST_FT: f64 = 0.25;
    let at = |rim: &Option<Vec<Vec3>>, f: fn(f64, f64) -> f64, from: f64| rim.iter().flatten().fold(from, |m, p| f(m, p[2]));
    let hi = at(&j.rims[0], f64::max, j.walls[1]).max(at(&j.rims[1], f64::max, f64::NEG_INFINITY));
    let lo = if let Some(x) = &j.out { x.skin[1] } else if matches!(j.sides[1], Beyond::Outside) { -SIDE_REACH_FT } else { at(&j.rims[1], f64::min, j.walls[0]).min(at(&j.rims[0], f64::min, f64::INFINITY)) };
    [lo.min(hi) - PAST_FT, hi + PAST_FT]
}

/// Cuts the hulls and modeled walls a link goes through, and closes the holes of where it was. Plain walls follow by themselves.
pub(super) fn cut_walls(w: &mut Work, key: &Text) -> Result<(), SohError> {
    let l = w.link(key)?;
    let made = made_of(&l);
    if l.gap.is_some() && l.part.is_none() {
        return heal_cuts(w, key);
    }
    let Some(at) = link_frame(&w.rooms(), &l) else { return heal_cuts(w, key) };
    if made.cuts.iter().any(|c| !as_cut(&c.at, &at)) {
        // Moved with everything round it, the hole is where it should be already. Along the door's own axis a hole looks the same from the old place and from the new one: one that still
        // closes to its very faces from where it was cut has stayed there.
        let along = made.cuts.iter().all(|c| !closes_as_cut(w, key, c.part).unwrap_or(true) && hole_is_at(w, c, &at).unwrap_or(false));
        if along {
            return change_made(w, key, |m| m.cuts.iter_mut().for_each(|c| c.at = at));
        }
        heal_cuts(w, key)?;
    }
    let l = w.link(key)?;
    let j = joint_of(w, &l)?;
    let (o, range) = cut_of(&l, &j);
    let mut walls = walls_to_cut(w, &l, &o, &range)?;
    if j.out.is_some() {
        // The room's own modeled wall has the outline that is at the room, which may be the smaller one.
        let more = walls_to_cut(w, &l, &Opening { at: j.at, outline: l.outline.clone() }, &range)?;
        walls.extend(more.into_iter().filter(|x| !walls.iter().any(|y| y.part == x.part)).collect::<Vec<_>>());
    }
    for wall in walls {
        if wall.can_cut {
            let mut o = o.clone();
            if let (Some(x), Some(m)) = (&j.out, w.design().parts.held(wall.part).and_then(|p| list_mesh(p))) {
                let found = facets(m, &invert_affine(&j.at)?, &o.straight(), &range);
                let z = found.iter().map(|f| (f.z[0] + f.z[1]) / 2.0).fold(f64::INFINITY, f64::min);
                o.outline = outline_at(&j, &l.outline, x, z);
            }
            open(w, key, wall.part, &o, &range)?;
        } else if !l.gap.is_some_and(|g| g.why == GapReason::ThroughHull) {
            // Such a gap has said so already.
            let why = wall.why_not.unwrap_or_default();
            w.note(format!("Drydock can't cut the opening in part {}, so that cut is yours to make: {}", wall.part, why.trim_end_matches(" Nothing was changed.")));
        }
    }
    Ok(())
}

/// The opening a joint cuts, and how far along its axis.
fn cut_of(l: &RoomLink, j: &Joint) -> (Opening, Vec2) {
    let mut range = wall_range(j);
    if l.gap.is_some() {
        // A gap keeps the hole its door stands in, and no other.
        range[0] = range[0].max(j.walls[1] - 0.25);
    }
    let outline = j.out.as_ref().map_or_else(|| l.outline.clone(), |x| straight_corners(&x.outline));
    (Opening { at: j.at, outline }, range)
}

/// The hulls and modeled walls in an opening's way that it hasn't cut yet. A wall Drydock keeps is cut by its own record, for the rooms this
/// joins alone: one of another room that the opening only grazes would read as changed by hand from then on.
fn walls_to_cut(w: &Work, l: &RoomLink, o: &Opening, range: &Vec2) -> Result<Vec<WallAt>, SohError> {
    let own: Vec<PartId> = l.parts.iter().filter_map(|p| p.part).chain(l.part).collect();
    let cut = made_of(l).cuts;
    let mut all = walls_between(w.design(), w.companion(), o, range)?;
    all.retain(|x| !(x.surface.is_some() || plain_part(w.companion(), x.part).is_some() || own.contains(&x.part) || cut.iter().any(|c| c.part == x.part) || is_a_links_part(&w.rooms(), x.part)));
    let e = w.rooms();
    let rooms: Vec<Arc<RoomRecord>> = l.ends.iter().filter_map(|x| if let LinkEnd::Room { room, .. } = x { e.rooms.get(room).cloned() } else { None }).collect();
    if rooms.len() == 2 && !all.is_empty() {
        // The hull that is a room's own wall is cut whatever is round it.
        let walls = |id: PartId| rooms.iter().any(|r| match &r.seen {
            Space::Parts(ids) | Space::Hull { ids, .. } | Space::Fit { of: ids, .. } | Space::Filled { of: ids, .. } => ids.contains(&id),
            _ => false,
        });
        let mut kept = vec![];
        for x in all {
            let hull = w.design().parts.held(x.part).filter(|p| p.ty == HULL && !walls(p.id)).and_then(|p| list_mesh(p));
            if !hull.map_or(Ok(false), |m| is_inside_part(m, o, range))? {
                kept.push(x);
            }
        }
        return Ok(kept);
    }
    Ok(all)
}

/// The part a joint's opening can't be cut in, why, and where; None when it can be cut in all of them.
pub(super) fn cant_cut(w: &Work, key: &Text) -> Result<Option<(PartId, String, Vec3)>, SohError> {
    let l = w.link(key)?;
    if !matches!(l.kind, RoomLinkKind::Door | RoomLinkKind::Opening | RoomLinkKind::Window | RoomLinkKind::Entrance) {
        return Ok(None);
    }
    // As if it were joined: a gap reaches less far.
    let l = RoomLink { gap: None, ..(*l).clone() };
    let (o, range) = cut_of(&l, &joint_of(w, &l)?);
    let wall = walls_to_cut(w, &l, &o, &range)?.into_iter().find(|x| !x.can_cut);
    Ok(wall.map(|x| (x.part, x.why_not.unwrap_or_default(), o.middle())))
}

fn hole_is_at(w: &Work, c: &CutMade, at: &Mat4) -> Result<bool, SohError> {
    hole_is_there(w, &CutMade { at: *at, ..c.clone() })
}

/// Whether a part is some link's own: another door's lining or glass is no wall.
fn is_a_links_part(e: &RoomsEntry, id: PartId) -> bool {
    e.links.values().any(|l| l.part == Some(id) || l.parts.iter().any(|p| p.part == Some(id)))
}

/// Whether nobody would get through a joint: the spaces people walk in on its two sides don't lie before it, hardly any of it is over the floor, or people are stopped on the way from a hallway into a room in a
/// hull part or back (`stopped_between`).
pub(super) fn shut(w: &Work, key: &Text) -> Result<bool, SohError> {
    let l = RoomLink { gap: None, ..(*w.link(key)?).clone() };
    let j = joint_of(w, &l)?;
    if j.sides.iter().any(|s| matches!(s, Beyond::Walked(v) if v.is_empty())) {
        return Ok(false);
    }
    let p = passage_of(w, &l, &j)?;
    Ok(p.amiss.iter().any(|x| matches!(x, Amiss::Apart | Amiss::Small)) || !j.place.level && stopped_between(w, &l, &j.at, &j.up, &p.wanted)?)
}

/// Whether a hallway's whole end that had a way through `before` has none any more, though a wall is still there: a corner of the end is all that lies on it.
pub(super) fn lost_its_way(key: &Text, l: &RoomLink, before: &RoomsEntry) -> bool {
    let way = |l: &RoomLink| l.gap.is_none() && l.parts.iter().any(|p| p.job == OwnedJob::Doorway && p.part.is_some());
    is_open(l) && l.gap.is_none() && !way(l) && before.links.get(key).is_some_and(|x| way(x))
}

/// Takes a hallway apart from a room in a hull part, or from a platform in one, where nobody gets through any more, now that both are made, and joins those that came apart so where people do again.
/// Between drawn rooms that is asked of one that lost the way it had `before`.
pub(super) fn settle_shut(w: &mut Work, links: &[Text], before: &RoomsEntry) -> Result<(), SohError> {
    for key in links {
        let l = w.link(key)?;
        let e = w.rooms();
        let filled = rooms_of(&l).iter().any(|r| e.rooms.get(host_of(&e, r).as_ref().unwrap_or(r)).is_some_and(|r| is_filled(r)));
        let lost = || l.gap.is_some_and(|g| g.why == GapReason::TooNarrow) || lost_its_way(key, &l, before);
        if l.planned || !is_open(&l) || !(filled || lost()) {
            continue;
        }
        let gap = match l.gap {
            None if shut(w, key)? => Some(Gap { why: GapReason::TooNarrow, at: link_frame(&e, &l).map_or([0.0; 3], |at| Opening { at, outline: l.outline.clone() }.middle()) }),
            Some(g) if g.why == GapReason::TooNarrow && !shut(w, key)? => None,
            _ => continue,
        };
        w.set_link(key, RoomLink { gap, ..(*l).clone() });
        // Quiet, as after any step in Model.
        let rooms: Vec<Text> = rooms_cut_by(w, &*w.link(key)?).into_iter().filter(|r| w.room(r).is_ok()).collect();
        remake(w, &Remake { quiet: rooms.clone(), rooms, links: vec![key.clone()], ..Remake::default() })?;
    }
    Ok(())
}

/// Has the record say whether a link is joined. A reason already given stays while it isn't.
pub(super) fn refresh_gap(w: &mut Work, key: &Text) -> Result<(), SohError> {
    let amiss = follow_open(w, key)?;
    let l = w.link(key)?;
    // A deleted room left its place as an outside end (make.rs `remove_room`): that is no way out of the ship, and there is nothing to try.
    if l.gap.is_some_and(|g| g.why == GapReason::FarEndGone) && l.ends.iter().any(|x| matches!(x, LinkEnd::Outside { .. })) {
        return Ok(());
    }
    let now = if amiss.is_some() { amiss } else { joint_gap(w, key)? };
    let gap = match (now, &l.gap) {
        (Some(now), Some(was)) => Some(Gap { why: was.why, at: now.at }),
        // A hull that couldn't be cut any more: until it can be.
        (None, Some(was)) if was.why == GapReason::ThroughHull && cant_cut(w, key)?.is_some() => Some(*was),
        (None, Some(was)) if was.why == GapReason::TooNarrow && is_open(&l) && shut(w, key)? => Some(*was),
        (now, _) => now,
    };
    if gap != l.gap {
        w.set_link(key, RoomLink { gap, ..(*l).clone() });
    }
    let l = w.link(key)?;
    if is_theirs(&l) {
        // Their door is where it stands, whichever of its rooms went.
        if let Some(ends) = ends_at_door(w, &l)?.filter(|_| l.gap.is_none()) {
            w.set_link(key, RoomLink { ends, ..(*l).clone() });
        }
        return Ok(());
    }
    // Joined again, the second end says the place it has now.
    if l.gap.is_none() && !matches!(l.kind, RoomLinkKind::Lift | RoomLinkKind::Ladder | RoomLinkKind::Stairs | RoomLinkKind::Slope) {
        let e = w.rooms();
        if let (Some(at), Some(far)) = (link_frame(&e, &l), l.ends.get(1)) {
            let now = match far {
                LinkEnd::Outside { .. } => LinkEnd::Outside { at },
                LinkEnd::Room { room, on, .. } => match end_on(&e, room, &at)? {
                    LinkEnd::Room { room, at, .. } => LinkEnd::Room { room, at, on: on.clone() },
                    x => x,
                },
            };
            let place = |x: &LinkEnd| match x {
                LinkEnd::Outside { at } | LinkEnd::Room { at, .. } => *at,
            };
            if !place(&now).iter().zip(&place(far)).all(|(a, b)| (a - b).abs() < 1e-9) {
                let mut next = (*l).clone();
                next.ends[1] = now;
                let next = at_hallways_end(&e, &l, next)?;
                w.set_link(key, next);
            }
        }
    }
    Ok(())
}

/// Brings a link up to date before the walls it goes through are made: whether any hole of it may be elsewhere now.
pub(super) fn settle_link(w: &mut Work, key: &Text) -> Result<bool, SohError> {
    let was = w.link(key)?;
    if was.planned {
        return Ok(false);
    }
    refresh_gap(w, key)?;
    let now = w.link(key)?;
    let steps = matches!(now.kind, RoomLinkKind::Ladder | RoomLinkKind::Stairs | RoomLinkKind::Slope);
    // Steps hang from their lower foot, so the hole they need in the upper floor moves with the other room.
    Ok(steps || now.gap != was.gap || now.ends != was.ends || now.outline != was.outline)
}

/// Has the doors of a link stand where it is now.
fn ride_along(w: &mut Work, key: &Text) -> Result<(), SohError> {
    let l = w.link(key)?;
    let made = made_of(&l);
    if made.held.is_empty() {
        return Ok(());
    }
    let e = w.rooms();
    let mut held: Vec<Held> = vec![];
    for h in &made.held {
        let end = match &h.stop {
            None => l.ends.first(),
            Some(id) => made.stops.iter().position(|s| s.id == *id).and_then(|i| l.ends.get(i)),
        };
        let now = match end {
            Some(LinkEnd::Outside { at }) => Some(*at),
            Some(LinkEnd::Room { room, at, .. }) => e.rooms.get(room).map(|r| multiply(&r.frame, at)),
            None => None,
        };
        match now {
            Some(now) => held.extend(ride(w, h, &now)?),
            None => held.push(h.clone()),
        }
    }
    change_made(w, key, |m| m.held = held)?;
    // They went to the link. It doesn't go with them, as it does with the last part that is left of one that is apart.
    let now = w.link(key)?;
    if now.ends != l.ends {
        w.set_link(key, RoomLink { ends: l.ends.clone(), ..(*now).clone() });
    }
    Ok(())
}

/// Makes a link's parts again: its cuts, then its wanted parts. What `make::remake` calls.
pub fn remake_link(w: &mut Work, key: &Text, bring_back: &[String]) -> Result<(), SohError> {
    if w.link(key)?.planned {
        return Ok(());
    }
    refresh_gap(w, key)?;
    ride_along(w, key)?;
    match w.link(key)?.kind {
        RoomLinkKind::Lift if !made_of(&*w.link(key)?).stops_known() => {
            w.note(format!("{key}, a lift, is left as it is: it has a stop this Drydock can't read. It may be from a newer one."));
            return Ok(());
        }
        RoomLinkKind::Lift => super::lifts::follow_stops(w, key)?,
        // The holes round their door are theirs too.
        RoomLinkKind::Door if is_theirs(&*w.link(key)?) => {}
        RoomLinkKind::Door | RoomLinkKind::Opening | RoomLinkKind::Window | RoomLinkKind::Entrance => {
            cut_walls(w, key)?;
            super::outer::door_to_hull(w, key)?;
        }
        RoomLinkKind::Ladder | RoomLinkKind::Stairs | RoomLinkKind::Slope => {}
    }
    let l = w.link(key)?;
    let mut seen = None;
    let all = if l.kind == RoomLinkKind::Entrance && l.gap.is_none() {
        // The way down is laid against the doorway as it stands.
        let first = super::entrances::doorway_of(w, key)?;
        w.rebuild(key, &first, bring_back)?;
        let (all, faces) = super::entrances::with_way_down(w, key, first)?;
        match faces {
            Ok(faces) => seen = faces,
            Err(why) => w.note(super::entrances::no_way_down(&l, &why)),
        }
        all
    } else if is_theirs(&l) {
        // Beside their door nothing is made but what the record says is Drydock's, or is asked for by name now.
        let known = |x: &WantedPart| bring_back.contains(&x.key) || l.parts.iter().any(|p| p.job == x.job && p.key == *x.key.as_str());
        match wanted_of_link(w, key) {
            Ok(all) => all.into_iter().filter(known).collect(),
            // A doorway of another kind than Drydock's own: there is nothing of it to make again.
            Err(_) if l.parts.iter().all(is_users) => return Ok(()),
            Err(e) => return Err(e),
        }
    } else {
        wanted_of_link(w, key)?
    };
    let kept = w.rebuild(key, &all, bring_back)?;
    if l.kind == RoomLinkKind::Entrance {
        super::entrances::show_way(w, key, seen)?;
    }
    if kept.iter().any(|k| k.state == OwnedState::Edited) {
        w.note("Parts of a connection you changed by hand were left as they are. Let Drydock keep this again hands them back.");
    }
    own_helpers(w, key)
}

/// Has each door's record name the doorway, path and lining Drydock keeps for it, so the door builder doesn't add its own.
fn own_helpers(w: &mut Work, key: &Text) -> Result<(), SohError> {
    let l = w.link(key)?;
    let made = made_of(&l);
    let doors: Vec<(PartId, String)> = l.part.filter(|_| l.kind != RoomLinkKind::Lift).map(|id| (id, String::new())).into_iter().chain(made.held.iter().filter_map(|h| Some((h.part, format!("{}.", h.stop.as_ref()?))))).collect();
    for (id, prefix) in doors {
        let Some(r) = door_record_of(w.companion(), id) else { continue };
        let of = |jobs: &[OwnedJob]| -> Vec<PartId> { l.parts.iter().filter(|p| jobs.contains(&p.job) && p.key.to_string().starts_with(&prefix)).filter_map(|p| p.part).collect() };
        let mine = |id: &PartId| l.parts.iter().any(|p| p.part == Some(*id));
        // What the builder made for it stays named beside them.
        let with = |was: &[PartId], now: Vec<PartId>| was.iter().copied().filter(|x| !mine(x) && w.design().parts.held(*x).is_some()).chain(now).collect::<Vec<_>>();
        let next = DoorMade { voids: with(&r.made.voids, of(&[OwnedJob::Doorway])), paths: with(&r.made.paths, of(&[OwnedJob::Path])), lining: with(&r.made.lining, of(&[OwnedJob::Lining])) };
        if next != r.made {
            record_door(w, id, &crate::companion::DoorRecord { made: next, ..r })?;
        }
    }
    Ok(())
}

/// Whether a joint's two sides still meet: None when they do, else the gap. For a wall, a plain wall still under the whole outline.
pub fn joint_gap(w: &Work, key: &Text) -> Result<Option<Gap>, SohError> {
    let l = w.link(key)?;
    let e = w.rooms();
    let place = |x: &LinkEnd| match x {
        LinkEnd::Outside { at } => Some(*at),
        LinkEnd::Room { room, at, .. } => e.rooms.get(room).map(|r| multiply(&r.frame, at)),
    };
    let there: Vec<Mat4> = l.ends.iter().filter_map(place).collect();
    let at = there.first().map_or([0.0; 3], |m| col(m, 3));
    let gap = |why: GapReason, at: Vec3| Ok(Some(Gap { why, at }));
    if l.kind == RoomLinkKind::Lift {
        return if there.len() < 2 { gap(GapReason::FarEndGone, at) } else { Ok(None) };
    }
    if there.len() < l.ends.len() || l.ends.is_empty() {
        return gap(GapReason::FarEndGone, at);
    }
    if matches!(l.kind, RoomLinkKind::Ladder | RoomLinkKind::Stairs | RoomLinkKind::Slope) {
        return Ok(super::steps::steps_gap(w, &l)?.map(|(why, at)| Gap { why, at }));
    }
    if is_theirs(&l) {
        if let Some(gap) = their_gap(w, &l)? {
            return Ok(gap);
        }
    }
    let o = Opening { at: there[0], outline: l.outline.clone() };
    for (i, x) in l.ends.iter().enumerate() {
        let LinkEnd::Room { room, .. } = x else {
            // An outside end stays with the hull: a room that moved off it takes its door out of the wall.
            let near = || -> Result<bool, SohError> { Ok(hull_skin(w.design(), &place_of(&o, &[0.0, 0.0, 1.0])?)?.is_some()) };
            // One that lost its hull stays apart until there is one again.
            let lost = keeps_to_hull(&l) && l.gap.is_some_and(|g| matches!(g.why, GapReason::NoWall | GapReason::ThroughRoom));
            let off = l.kind != RoomLinkKind::Window && distance(&col(&there[i], 3), &col(&there[0], 3)) > 0.01;
            if i > 0 && (lost || off) && !near()? && !(keeps_to_hull(&l) && has_skin(w, &l, &there[0])?) {
                return gap(GapReason::NoWall, o.middle());
            }
            continue;
        };
        let Some(r) = walled_by(w, &l, i)?.or_else(|| e.rooms.get(room).cloned()) else { continue };
        let here = o.moved(&invert_affine(&r.frame)?);
        if let Err(why) = wall_under(w, &r, &if i == 0 { here } else { here.turned() })? {
            return gap(why, o.middle());
        }
    }
    Ok(None)
}
