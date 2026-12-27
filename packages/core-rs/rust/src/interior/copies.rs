// SPDX-License-Identifier: MIT
//! The same room many times: copies with what is in them, which follow each other when they are linked. Their list stands under `copies` on the rooms' entry, beside the twins' (twins.rs), so
//! an older Drydock writes it back as it was: `[{ "rooms": [["room-3", "room-4"], ["room-7", "room-8"], ...], "parts": [[12, 13], [45, null], ...] }]`, for each set one list a copy,
//! all in the same order. `parts` are what stands in them and the doors within.
//!
//! **A copy is made as a saved room is placed** (`Source`): the ship is read as the library the rooms are saved in. How one follows the others is in copies_follow.rs. Where a copy
//! stands is its own always, so moving one moves one.

use super::arrange::{copy_set, places_of, to_copy, ContentsArray};
use super::contents::{owners, Owners, RoomSpace};
use super::extent::{grown, holds, middle_of, refuse, room_bounds};
use super::given::{Outline, RoomRef};
use super::keep::made_of;
use super::links::{add_joint_like, as_it_was, remake_with_rooms, room_name, rooms_of, shape_door, JointKind, LinkDoor, LinkSpec, Side};
use super::make::{remake_beside, Remake};
use super::moves::and_inside;
use super::outer::outer_set;
use super::platforms::{host_of, platform_of, say_nowhere, to_their_rooms};
use super::save_room::parts_and_joints;
use super::saved_rooms::{is_within, standing_notes, touches};
use super::shape::listed;
use super::twins::{clause, is_joint, pair_copies};
use super::work::Work;
use crate::build::place_props::{first_free, place_all, put_placed_props, unused_placed, LibraryInput};
use crate::companion::groups::{copy_groups, copy_room_groups};
use crate::companion::placed_props::placed_props_of;
use crate::companion::room_look::with_key;
use crate::companion::rooms::link_frame;
use crate::companion::{Companion, Corner, LinkEnd, PlacedPart, PlacedProp, PlacedRoom, PropDef, PropLibrary, PropRoom, Rec, RoomLink, RoomLinkKind, RoomRecord, RoomsEntry, Space, Text};
use crate::format::errors::SohError;
use crate::format::part_types::{DOOR, HULL};
use crate::format::parts::{Part, PartId};
use crate::js::jsnum::to_js_string;
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::{apply_point, identity, multiply, Mat4};
use crate::planned::Makers;
use crate::vec3::{box_of, distance, Vec3};
use crate::wire::Value;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("duplicateRooms", |a, _| {
        Ok(Arc::new(DuplicateRooms { rooms: a.typed(0, "duplicateRooms: rooms")?, matrix: a.typed(1, "duplicateRooms: matrix")?, opts: a.typed_or_default(2, "duplicateRooms: opts")? }))
    });
    makers.own("arrayRooms", |a, _| Ok(Arc::new(ArrayRooms { rooms: a.typed(0, "arrayRooms: rooms")?, spec: a.typed(1, "arrayRooms: spec")? })));
    makers.own("unlinkRooms", |a, _| Ok(Arc::new(UnlinkRooms { rooms: a.typed(0, "unlinkRooms: rooms")? })));
}

bag! {
    #[derive(Default)]
    pub struct DuplicateRoomsOpts {
        may {
            /// The copies follow.
            linked: bool = "linked",
        }
    }
}

/// Copies rooms, with what is in them and the joints between them.
#[derive(Clone)]
pub struct DuplicateRooms {
    pub rooms: Vec<RoomRef>,
    /// In the ship, a turn and a move. A smaller room is made by Scale, and a mirrored one is a twin (twins.rs).
    pub matrix: Mat4,
    pub opts: DuplicateRoomsOpts,
}

/// Linked copies in a row, a row along a wall, or a ring. The first is the rooms themselves.
#[derive(Clone)]
pub struct ArrayRooms {
    pub rooms: Vec<RoomRef>,
    pub spec: ContentsArray,
}

/// Each is its own from now on.
#[derive(Clone)]
pub struct UnlinkRooms {
    pub rooms: Vec<RoomRef>,
}

impl Op for DuplicateRooms {
    fn label(&self) -> String {
        if self.opts.linked == Some(true) { "Duplicate Linked Rooms" } else { "Duplicate Rooms" }.to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let from = Source::of(&mut w, &self.rooms)?;
        copy_to(&mut w, &from, &[self.matrix], self.opts.linked == Some(true))?;
        Ok(w.finish(before))
    }
}

impl Op for ArrayRooms {
    fn label(&self) -> String {
        "Array of Rooms".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let from = Source::of(&mut w, &self.rooms)?;
        let start = w.state();
        let (d, c) = (start.design(), start.companion());
        let corners: Vec<Vec3> = from.keys.iter().filter_map(|k| room_bounds(Some(&**d), &*w.room(k).ok()?)).flat_map(|b| [b.min, b.max]).collect();
        let middle = box_of(&corners).map_or([0.0; 3], |b| middle_of(&b));
        let places = places_of(d, c, &self.spec, from.keys.first(), &middle)?;
        copy_to(&mut w, &from, &places[1..], true)?;
        Ok(w.finish(before))
    }
}

impl Op for UnlinkRooms {
    fn label(&self) -> String {
        "Unlink Rooms".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let keys = self.rooms.iter().map(|r| w.key(r)).collect::<Result<Vec<_>, _>>()?;
        if keys.iter().all(|k| linked_with(w.companion(), k).is_empty()) {
            let names: Vec<String> = keys.iter().filter_map(|k| Some(w.room(k).ok()?.name.to_string())).collect();
            return refuse(format!("{} {} no linked copies", listed(&names), if names.len() == 1 { "has" } else { "have" }));
        }
        let owned = owners(w.design(), w.companion())?;
        let sets = without(sets_in(&w.rooms()), &|k| keys.contains(k), &owned);
        put_sets(&mut w, &sets);
        Ok(w.finish(before))
    }
}

// ------------------------------------------------------------------ the copying

/// Rooms as they stand when they are copied, read as a prop library reads a saved room (saved_rooms.rs), so that a copy has all that one of those has.
struct Source {
    keys: Vec<Text>,
    lib: LibraryInput,
    /// Of the first room: where the copies are placed from.
    frame: Mat4,
    parts: Vec<PartId>,
}

impl Source {
    /// The rooms, with those that stand in them.
    fn of(w: &mut Work, rooms: &[RoomRef]) -> Result<Source, SohError> {
        let mut keys: Vec<Text> = vec![];
        for r in rooms {
            let k = w.key(r)?;
            if !keys.contains(&k) {
                keys.push(k);
            }
        }
        let keys = and_inside(&w.rooms(), keys);
        let Some(first) = keys.first() else { return refuse("name the rooms to copy") };
        let frame = w.room(first)?.frame;
        for k in &keys {
            let r = w.room(k)?;
            let of_hull = match &r.seen {
                Space::Hull { .. } => true,
                // Its own lining may be all that one sees of it.
                _ if super::extent::is_filled(&r) => true,
                Space::Parts(l) | Space::Fit { of: l, .. } => l.iter().any(|id| w.design().parts.held(*id).is_some_and(|p| p.ty == HULL)),
                _ => false,
            };
            if of_hull {
                return refuse(format!("{} is the inside of a hull, so it can't be copied apart from the hull. Draw its space first", r.name));
            }
        }
        let (parts, left, _) = parts_and_joints(w.design(), w.companion(), &keys)?;
        w.notes(left.into_iter().map(|n| n.replace("in a saved room", "in a copy")));
        let members = parts.iter().enumerate().map(|(i, id)| (member(i), *id)).collect();
        let lib = library(&w.state(), &keys, members, shared_names(w, &keys));
        Ok(Source { keys, lib, frame, parts })
    }
}

/// The stable id of the part at a place of a list.
pub(super) fn member(at: usize) -> Text {
    Text::from(format!("m{}", at + 1))
}

/// The key of the one prop in such a library, and the library's id.
pub(super) const PROP: &str = "prop-1";
pub(super) const LIBRARY: &str = "copied rooms";

/// A ship as the library that rooms of it are copied from: `keys`, the first the one the copies are placed by, as one saved room with these parts. Without the records of its painted
/// sheets, which are here already.
pub(super) fn library(s: &State, keys: &[Text], members: Rec<PartId>, shared: Vec<Text>) -> LibraryInput {
    let frame = s.companion().rooms.as_ref().and_then(|e| e.rooms.get(keys.first()?)).map_or_else(identity, |r| r.frame);
    let prop = PropDef { name: Text::from("Rooms"), frame, members, room: Some(Arc::new(PropRoom { rooms: keys.to_vec(), shared })), foot: None };
    let library = PropLibrary { id: Text::from(LIBRARY), next: 70000.0, props: [(Text::from(PROP), prop)].into_iter().collect() };
    let companion = Companion { library: Some(Arc::new(library)), props: None, surface: None, ..(**s.companion()).clone() };
    LibraryInput { design: s.design().clone(), companion: Arc::new(companion), path: "Ship.SoH".to_owned(), whole: false }
}

/// The names that linked copies of these rooms have in common already, which a further copy keeps too: the light of one is then the light of all, as somebody wanted it.
fn shared_names(w: &Work, keys: &[Text]) -> Vec<Text> {
    let e = w.rooms();
    let groups = |k: &Text| e.rooms.get(k).map_or_else(Vec::new, |r| r.light.iter().map(|l| l.group.clone()).collect::<Vec<_>>());
    let mut out: Vec<Text> = vec![];
    for k in keys {
        let others: Vec<Text> = linked_with(w.companion(), k).iter().flat_map(groups).collect();
        out.extend(groups(k).into_iter().filter(|g| others.contains(g)));
    }
    out
}

/// What of one copy is what of the rooms it was made of.
#[derive(Clone, Default)]
pub(super) struct Copy {
    pub rooms: Vec<(Text, Text)>,
    pub links: Vec<(Text, Text)>,
    pub parts: Vec<(PartId, PartId)>,
    pub names: Rec<Text>,
}

impl Copy {
    fn room(&self, of: &Text) -> Option<Text> {
        self.rooms.iter().find(|x| x.0 == *of).map(|x| x.1.clone())
    }

    fn part(&self, of: PartId) -> Option<PartId> {
        self.parts.iter().find(|x| x.0 == of).map(|x| x.1)
    }
}

/// Puts a copy of the rooms at each of these places, by where they stand.
fn copy_to(w: &mut Work, from: &Source, places: &[Mat4], linked: bool) -> Result<(), SohError> {
    let start = w.state();
    let mut made: Vec<Copy> = vec![];
    let mut platforms: Vec<Text> = vec![];
    for m in places {
        let copy = w.quietly(|w| copy_one(w, from, m))?;
        platforms.extend(in_their_rooms(w, &start, from, &copy)?);
        with_joints_beside(w, &start, from, &copy, m)?;
        let c = with_props(w.companion(), start.companion(), &copy, m)?;
        let c = copy_groups(&c, &copy.parts);
        let c = copy_room_groups(&c, &copy.rooms, &copy.parts);
        w.change_companion(|x| *x = (*c).clone());
        pair_copies(w, &copy.rooms)?;
        for (of, new) in &copy.parts {
            w.made_from(*new, *of, m);
        }
        made.push(copy);
    }
    // What a single copy came to stand in; of a row it would be said for each.
    if let [copy] = &made[..] {
        standing_notes(w, &copy.rooms.iter().map(|x| x.1.clone()).collect::<Vec<_>>())?;
    }
    say_nowhere(w, &platforms)?;
    if linked {
        let sets = with_copies(sets_in(&w.rooms()), from, &made);
        put_sets(w, &sets);
    }
    Ok(())
}

fn copy_one(w: &mut Work, from: &Source, m: &Mat4) -> Result<Copy, SohError> {
    let mut v = crate::js::json::Map::new();
    v.insert("prop".to_owned(), Value::Str(PROP.to_owned()));
    v.insert("matrix".to_owned(), Value::List(multiply(m, &from.frame).iter().map(|x| Value::Num(*x)).collect()));
    v.insert("roomGroup".to_owned(), Value::Null);
    let placed = place_all(w, &from.lib, &Value::List(vec![Value::Obj(v)]), false, None, true)?.into_iter().next();
    let Some((ids, r)) = placed.and_then(|x| Some((x.ids, x.rooms?))) else { return refuse("the rooms couldn't be copied") };
    let mut parts: Vec<(PartId, PartId)> = from.parts.iter().filter_map(|id| Some((*id, *ids.get(id)?))).collect();
    parts.sort_unstable();
    let list = |l: &Rec<Text>| l.iter().map(|(a, b)| (a.clone(), b.clone())).collect();
    Ok(Copy { rooms: list(&r.rooms), links: list(&r.links), parts, names: r.names })
}

/// A platform copied without the room it stands in stands in the room it came to, and in the first one's where no other holds it: it is cut out of it like the first. Gives those platforms.
fn in_their_rooms(w: &mut Work, start: &State, from: &Source, copy: &Copy) -> Result<Vec<Text>, SohError> {
    let Some(e) = start.companion().rooms.clone() else { return Ok(vec![]) };
    let mut out: Vec<Text> = vec![];
    for (of, new) in &copy.rooms {
        let host = host_of(&e, of);
        if platform_of(&*w.room(new)?).is_none() || host.as_ref().is_some_and(|h| from.keys.contains(h)) {
            continue;
        }
        if let Some(host) = host {
            let h = w.room(&host)?;
            w.set_room(&host, RoomRecord { inside: h.inside.iter().filter(|k| *k != new).chain([new]).cloned().collect(), ..(*h).clone() });
        }
        out.push(new.clone());
    }
    if out.is_empty() {
        return Ok(out);
    }
    to_their_rooms(w, &out)?;
    let now = w.rooms();
    let mut rooms = out.clone();
    for host in out.iter().filter_map(|k| host_of(&now, k)) {
        if !rooms.contains(&host) {
            rooms.push(host);
        }
    }
    w.quietly(|w| remake_beside(w, &now, Remake { rooms, ..Remake::default() }))?;
    Ok(out)
}

/// The placed props among the parts a copy was made of, and the saved rooms among its rooms, as ones of their own that follow the same library. One of which something stayed behind is
/// parts like any other in the copy. `from`: the companion that says what the parts copied were.
pub(super) fn with_props(c: &Arc<Companion>, from: &Companion, copy: &Copy, m: &Mat4) -> Result<Arc<Companion>, SohError> {
    let Some(props) = from.props.as_ref().filter(|p| !p.placed.is_empty()) else { return Ok(c.clone()) };
    let rooms_of = |pp: &PlacedProp| -> Vec<Text> {
        let there = |k: &&Text| from.rooms.as_ref().is_some_and(|e| e.rooms.get(k).is_some());
        pp.room.iter().flat_map(|r| r.rooms.values()).filter(there).cloned().collect()
    };
    let whole = |pp: &PlacedProp| {
        let rooms = rooms_of(pp);
        !(pp.parts.is_empty() && rooms.is_empty()) && pp.parts.iter().all(|x| copy.part(x.id).is_some()) && rooms.iter().all(|k| copy.room(k).is_some())
    };
    let now = placed_props_of(c);
    let mut out = (*now).clone();
    let mut k = first_free(now.placed.iter().map(|(k, _)| k).chain(unused_placed(c)), "placed-");
    let named = |g: &Option<Text>| g.as_ref().map(|g| copy.names.get(g).unwrap_or(g).clone());
    let mut any = false;
    for pp in props.placed.values().filter(|pp| whole(pp)) {
        let through = |l: &Rec<Text>, to: &[(Text, Text)]| l.iter().filter_map(|(k, here)| Some((k.clone(), to.iter().find(|x| x.0 == *here)?.1.clone()))).collect::<Rec<Text>>();
        let room = pp.room.as_ref().map(|r| {
            let mut names: Rec<Text> = r.names.iter().map(|(n, here)| (n.clone(), copy.names.get(here).unwrap_or(here).clone())).collect();
            copy.names.iter().filter(|(n, _)| !r.names.values().any(|x| x == *n)).for_each(|(n, x)| names.insert(n.clone(), x.clone()));
            Arc::new(PlacedRoom { rooms: through(&r.rooms, &copy.rooms), links: through(&r.links, &copy.links), names })
        });
        let parts = pp.parts.iter().filter_map(|x| Some(PlacedPart { id: copy.part(x.id)?, from: x.from.clone(), matrix: multiply(m, &x.matrix) })).collect();
        if let (None, Some(l)) = (out.libraries.get(&pp.library), props.libraries.get(&pp.library)) {
            out.libraries.insert(pp.library.clone(), l.clone());
        }
        out.placed.insert(Text::from(format!("placed-{}", to_js_string(k))), PlacedProp { frame: multiply(m, &pp.frame), parts, room, room_group: named(&pp.room_group), back_group: named(&pp.back_group), ..pp.clone() });
        k += 1.0;
        any = true;
    }
    if any { put_placed_props(c, out, "can't copy the rooms") } else { Ok(c.clone()) }
}

// ------------------------------------------------------------------ joints to what is beside

/// The joints of the rooms copied to rooms that weren't: a copy has them too where there is a room to join, as each of twelve round a ring has an opening to it. Elsewhere the gap that
/// a copy has there stays, and says so.
fn with_joints_beside(w: &mut Work, start: &State, from: &Source, copy: &Copy, m: &Mat4) -> Result<(), SohError> {
    let Some(e) = start.companion().rooms.clone() else { return Ok(()) };
    let mut open: Vec<String> = vec![];
    for (k, l) in e.links.iter().filter(|(_, l)| touches(l, &from.keys) && !is_within(l, &from.keys)) {
        let gap = copy.links.iter().find(|x| x.0 == *k).map(|x| x.1.clone());
        if l.gap.is_some() {
            continue;
        }
        let mut tried = w.clone();
        if is_joint(l) {
            if let Some(gap) = &gap {
                tried.change_rooms(|e| drop(e.links.remove(gap)));
            }
            let to = |k: &Text| copy.room(k);
            if joint_like(&mut tried, &e, k, l, m, &to).is_ok_and(|x| x.is_some()) {
                *w = tried;
                continue;
            }
        }
        let kind = match l.kind {
            RoomLinkKind::Door => "door",
            RoomLinkKind::Opening => "opening",
            RoomLinkKind::Window => "window",
            RoomLinkKind::Lift => "lift",
            _ => "way",
        };
        let far = l.ends.iter().map(|x| match x {
            LinkEnd::Room { room, .. } if from.keys.contains(room) => None,
            LinkEnd::Room { room, .. } => e.rooms.get(room).map(|r| r.name.to_string()),
            LinkEnd::Outside { .. } => Some("the outside".to_owned()),
        });
        open.push(format!("the {kind} to {}", listed(&far.flatten().collect::<Vec<_>>())));
    }
    if !open.is_empty() {
        w.note(format!("Not in the copy, as there is nothing to join at its place: {}.", open.join("; ")));
    }
    Ok(())
}

/// A joint's place and outline moved by `m`, a turn and a move.
pub(super) fn joint_by(m: &Mat4, place: &Mat4, outline: &[Corner]) -> (Mat4, Outline) {
    (multiply(m, place), Outline(outline.to_vec()))
}

/// How far beyond a joint a room is looked for: walls stand that far apart at most.
const BEYOND_FT: [f64; 3] = [0.3, 1.0, 2.5];

/// The room on the far side of a joint's place that isn't one of `not`: `first` where it is there, else another.
fn room_beyond(w: &Work, at: &Mat4, outline: &Outline, toward: f64, first: &Text, not: &[Text]) -> Result<Option<Text>, SohError> {
    let (lo, hi) = outline.0.iter().fold(([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]), |(a, b), c| ([a[0].min(c.at[0]), a[1].min(c.at[1])], [b[0].max(c.at[0]), b[1].max(c.at[1])]));
    let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let there = BEYOND_FT.map(|ft| apply_point(at, &[mid[0], mid[1], ft * toward]));
    let e = w.rooms();
    let all = std::iter::once(first).chain(e.rooms.iter().map(|(k, _)| k).filter(|k| *k != first));
    for k in all.filter(|k| !not.contains(k)) {
        let Some(r) = e.rooms.get(k) else { continue };
        let near = room_bounds(Some(&**w.design()), r).is_some_and(|b| there.iter().any(|p| holds(&grown(&b, 1.0), p)));
        if near {
            let s = RoomSpace::new(w.design(), r)?;
            if there.iter().any(|p| s.holds(p)) {
                return Ok(Some(k.clone()));
            }
        }
    }
    Ok(None)
}

/// Makes a joint like `l` (`like`, of the rooms `e`) for a copy that stands where `m` takes the rooms, whose rooms `to` names. None, with the ship perhaps half changed, where there is
/// no room beyond or no wall for it. Only what became of a door of the user's is said.
pub(super) fn joint_like(w: &mut Work, e: &Arc<RoomsEntry>, like: &Text, l: &Arc<RoomLink>, m: &Mat4, to: &dyn Fn(&Text) -> Option<Text>) -> Result<Option<Text>, SohError> {
    let Some(place) = link_frame(e, l) else { return Ok(None) };
    let (at, outline) = joint_by(m, &place, &l.outline);
    let own: Vec<Text> = e.rooms.iter().filter_map(|(k, _)| to(k)).collect();
    let mut ends: Vec<Side> = vec![];
    for (i, x) in l.ends.iter().enumerate() {
        ends.push(match x {
            LinkEnd::Outside { .. } => Side::Outside,
            LinkEnd::Room { room, .. } => match to(room) {
                Some(k) => Side::Room(RoomRef::Key(k)),
                // +z of a joint's place is toward its first room.
                None => match room_beyond(w, &at, &outline, if i == 0 { 1.0 } else { -1.0 }, room, &own)? {
                    Some(k) => Side::Room(RoomRef::Key(k)),
                    None => return Ok(None),
                },
            },
        });
    }
    let [Side::Room(from), far] = &ends[..] else { return Ok(None) };
    let (kind, door, lost) = kind_like(w, l, m);
    let outer = outer_set(l).filter(|_| *far == Side::Outside).map(|o| joint_by(m, &place, &o.0).1);
    let spec = LinkSpec { kind, from: from.clone(), to: far.clone(), at, outline, door, crew: Some(l.crew), outer, hold: None };
    let key = w.quietly(|w| add_joint_like(w, &spec, l))?;
    if w.link(&key)?.gap.is_some() {
        return Ok(None);
    }
    // As a twin's door: one that Drydock made moves as the first one does.
    if kind == JointKind::Door && made_of(l).held.iter().any(|h| h.stop.is_none() && h.shaped) && w.link(like).is_ok() {
        let opts = as_it_was(w, like)?;
        w.quietly(|w| {
            shape_door(w, &key, &opts)?;
            remake_with_rooms(w, &key)
        })?;
    }
    if let Some(why) = lost {
        say_open(w, &key, &why)?;
    }
    Ok(Some(key))
}

/// The kind of a joint made like `l`, `m` away from it, which may be the mirror, and its door. A door that Drydock didn't make is copied. Where it can't be, the joint is an opening, never
/// a door nobody asked for; last, why.
pub(super) fn kind_like(w: &mut Work, l: &RoomLink, m: &Mat4) -> (JointKind, Option<LinkDoor>, Option<String>) {
    match l.kind {
        RoomLinkKind::Door => {}
        RoomLinkKind::Opening => return (JointKind::Opening, None, None),
        _ => return (JointKind::Window, None, None),
    }
    // One whose door was deleted is a way without one.
    let Some(id) = l.part.filter(|id| w.design().parts.held(*id).is_some()) else { return (JointKind::Opening, None, None) };
    if made_of(l).held.iter().any(|h| h.part == id && h.shaped) {
        return (JointKind::Door, None, None);
    }
    // It may stand there already: hung in one of several linked rooms, it stood in each of them before.
    if let Some(there) = door_there(w, id, m) {
        return (JointKind::Door, Some(LinkDoor::Part(there)), None);
    }
    let mut tried = w.clone();
    match tried.quietly(|w| copy_door(w, l, id, m)) {
        Ok(new) => {
            *w = tried;
            (JointKind::Door, Some(LinkDoor::Part(new)), None)
        }
        Err(why) => (JointKind::Opening, None, Some(clause(&why))),
    }
}

/// A door that is no joint's yet, with its corners where those of door `id` are, moved by `m`.
fn door_there(w: &Work, id: PartId, m: &Mat4) -> Option<PartId> {
    const SAME_FT: f64 = 1e-2;
    let corners = |p: &Part| p.meshes().flat_map(|x| x.shape.pos.view().iter().copied().collect::<Vec<_>>()).collect::<Vec<Vec3>>();
    let there: Vec<Vec3> = corners(w.design().parts.held(id)?).iter().map(|p| apply_point(m, p)).collect();
    let e = w.rooms();
    let hung = |id: PartId| e.links.values().any(|l| l.part == Some(id) || made_of(l).held.iter().any(|h| h.part == id));
    let same = |l: &[Vec3]| l.len() == there.len() && l.iter().all(|p| there.iter().any(|q| distance(p, q) < SAME_FT));
    w.design().parts.iter().filter(|p| p.ty == DOOR && p.id != id && !hung(p.id)).find(|p| same(&corners(p))).map(|p| p.id)
}

/// Copies a door of the user's, with the rest of the prop it is of. What Drydock keeps for its joint is made for the copy's own.
fn copy_door(w: &mut Work, l: &RoomLink, id: PartId, m: &Mat4) -> Result<PartId, SohError> {
    let props = placed_props_of(w.companion());
    let mut set = vec![id];
    for x in props.placed.values().filter(|pp| pp.room.is_none() && pp.parts.iter().any(|x| x.id == id)).flat_map(|pp| &pp.parts) {
        if !set.contains(&x.id) && !l.parts.iter().any(|p| p.part == Some(x.id)) && w.design().parts.held(x.id).is_some() {
            set.push(x.id);
        }
    }
    let maps = copy_set(w, &set, std::slice::from_ref(m))?;
    maps.first().and_then(|map| to_copy(map, id)).ok_or_else(|| SohError::new("the door has no copy"))
}

/// Says that a joint has no door where the one it was made like has. A draft for the owner's text pass.
pub(super) fn say_open(w: &mut Work, key: &Text, why: &str) -> Result<(), SohError> {
    let rooms: Vec<String> = rooms_of(&*w.link(key)?).iter().map(|k| room_name(w, k)).collect();
    w.note(format!("{} got an opening without a door, since the door it was to be like is your own and can't be copied: {why}.", listed(&rooms)));
    Ok(())
}

// ------------------------------------------------------------------ the list

/// The key of the ship's rooms record with its sets of copies.
const COPIES: &str = "copies";

/// Rooms that were copied together, with all their copies. A room's place in its copy is the same in each, and so is a part's.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct CopySet {
    pub rooms: Vec<Vec<Text>>,
    /// What stands in each copy and the doors within it, under `parts`; None where a copy has nothing for what another has.
    pub parts: Vec<Vec<Option<PartId>>>,
}

impl CopySet {
    /// The places in a copy of these rooms, as a set of their own with the parts that `goes` says, and what is left.
    fn apart(&self, rooms: &[usize], goes: &dyn Fn(usize) -> bool) -> [CopySet; 2] {
        let pick = |in_it: bool| CopySet {
            rooms: self.rooms.iter().map(|l| l.iter().enumerate().filter(|(i, _)| rooms.contains(i) == in_it).map(|x| x.1.clone()).collect()).collect(),
            parts: self.parts.iter().map(|l| l.iter().enumerate().filter(|(i, _)| goes(*i) == in_it).map(|x| *x.1).collect()).collect(),
        };
        [pick(true), pick(false)]
    }

    /// Without the copies at these places.
    fn less(&self, gone: &dyn Fn(usize) -> bool) -> CopySet {
        fn left<T: Clone>(l: &[T], gone: &dyn Fn(usize) -> bool) -> Vec<T> {
            l.iter().enumerate().filter(|(i, _)| !gone(*i)).map(|x| x.1.clone()).collect()
        }
        CopySet { rooms: left(&self.rooms, gone), parts: left(&self.parts, gone) }.tidy()
    }

    /// Without the parts that fewer than two copies have.
    pub(super) fn tidy(mut self) -> CopySet {
        let n = self.parts.first().map_or(0, Vec::len);
        let keep: Vec<bool> = (0..n).map(|i| self.parts.iter().filter(|l| l[i].is_some()).count() > 1).collect();
        for l in &mut self.parts {
            let mut at = keep.iter();
            l.retain(|_| *at.next().unwrap_or(&false));
        }
        self
    }
}

fn set_in(v: &Value) -> Option<CopySet> {
    let Value::Obj(m) = v else { return None };
    let Some(Value::List(l)) = m.get("rooms") else { return None };
    let copy = |v: &Value| -> Option<Vec<Text>> {
        let Value::List(l) = v else { return None };
        l.iter().map(|k| if let Value::Str(s) = k { Some(s.as_str().into()) } else { None }).collect()
    };
    let rooms: Vec<Vec<Text>> = l.iter().map(copy).collect::<Option<_>>()?;
    // Every copy has as many rooms as the first.
    if !rooms.first().is_some_and(|a| !a.is_empty() && rooms.iter().all(|b| b.len() == a.len())) {
        return None;
    }
    let part = |v: &Value| match v {
        Value::Num(n) if *n >= 0.0 && *n <= f64::from(u16::MAX) && n.fract() == 0.0 => Some(PartId(*n as u16)),
        _ => None,
    };
    let row = |v: &Value| if let Value::List(l) = v { l.iter().map(part).collect() } else { vec![] };
    let parts: Vec<Vec<Option<PartId>>> = if let Some(Value::List(l)) = m.get("parts") { l.iter().map(row).collect() } else { vec![] };
    let whole = parts.len() == rooms.len() && parts.iter().all(|l| l.len() == parts[0].len());
    let parts = if whole { parts } else { vec![vec![]; rooms.len()] };
    Some(CopySet { rooms, parts })
}

fn set_value(s: &CopySet) -> Value {
    let copy = |l: &Vec<Text>| Value::List(l.iter().map(|k| Value::Str(k.to_string())).collect::<Vec<_>>().into());
    let row = |l: &Vec<Option<PartId>>| Value::List(l.iter().map(|x| x.map_or(Value::Null, |id| Value::Num(f64::from(id.0)))).collect::<Vec<_>>().into());
    let mut m = crate::js::json::Map::new();
    m.insert("rooms".to_owned(), Value::List(s.rooms.iter().map(copy).collect::<Vec<_>>().into()));
    if s.parts.iter().any(|l| !l.is_empty()) {
        m.insert("parts".to_owned(), Value::List(s.parts.iter().map(row).collect::<Vec<_>>().into()));
    }
    Value::Obj(m)
}

fn listed_in(e: &RoomsEntry) -> &[Value] {
    match e.extra.as_ref().and_then(|x| x.get(COPIES)) {
        Some(Value::List(l)) => l,
        _ => &[],
    }
}

/// The ship's sets of copies.
pub fn sets_in(e: &RoomsEntry) -> Vec<CopySet> {
    listed_in(e).iter().filter_map(set_in).collect()
}

/// Puts other sets in their place; one with a single copy left is none. What of the old list can't be read stays in it, for the version that wrote it.
pub(super) fn put_sets(w: &mut Work, sets: &[CopySet]) {
    let now = w.rooms();
    let l: Vec<Value> = listed_in(&now).iter().filter(|v| set_in(v).is_none()).cloned().chain(sets.iter().filter(|s| s.rooms.len() > 1).map(set_value)).collect();
    if listed_in(&now) != &l[..] {
        w.change_rooms(|e| e.extra = with_key(e.extra.take(), COPIES, (!l.is_empty()).then(|| Value::List(l.into()))));
    }
}

/// The rooms that follow this one and that it follows, without its own key.
pub fn linked_with(c: &Companion, room: &Text) -> Vec<Text> {
    let Some(e) = &c.rooms else { return vec![] };
    let sets = sets_in(e);
    let mine = sets.iter().find_map(|s| s.rooms.iter().find_map(|copy| copy.iter().position(|k| k == room)).map(|at| (s, at)));
    mine.map_or(vec![], |(s, at)| s.rooms.iter().map(|copy| copy[at].clone()).filter(|k| k != room && e.rooms.get(k).is_some()).collect())
}

/// The sets once these rooms are in none. The rest of a copy that lost some of its rooms goes on: each room that was lost anywhere is then a set of its own among the copies that still
/// have it, so that nobody else's copy is taken apart.
pub(super) fn without(sets: Vec<CopySet>, gone: &dyn Fn(&Text) -> bool, owners: &Owners) -> Vec<CopySet> {
    let mut out = vec![];
    for s in sets {
        let all_gone = |i: usize| s.rooms[i].iter().all(gone);
        let mut rest = s.less(&all_gone);
        while let Some(at) = rest.rooms.iter().find_map(|l| l.iter().position(gone)) {
            let whole = rest.rooms[0].len() == 1;
            // What stands in it goes with it.
            let in_it = |i: usize| rest.rooms.iter().zip(&rest.parts).any(|(rooms, parts)| parts[i].and_then(|id| owners.get(&id)).is_some_and(|o| o.0 == rooms[at]));
            let [one, more] = if whole { [rest.clone(), CopySet::default()] } else { rest.apart(&[at], &in_it) };
            let lost: Vec<bool> = one.rooms.iter().map(|l| gone(&l[0])).collect();
            out.push(one.less(&|i| lost[i]));
            rest = more;
            if whole {
                break;
            }
        }
        out.push(rest);
    }
    out.retain(|s| s.rooms.len() > 1);
    out
}

/// The sets with these new copies in them. Rooms that have linked copies already get one more; those that have none are a set of their own with theirs.
fn with_copies(sets: Vec<CopySet>, from: &Source, made: &[Copy]) -> Vec<CopySet> {
    let mut left: Vec<Text> = from.keys.clone();
    let mut parts: Vec<PartId> = from.parts.clone();
    let mut out: Vec<CopySet> = vec![];
    for s in sets {
        let holds = |l: &Vec<Text>| l.iter().any(|k| from.keys.contains(k));
        let of: Vec<usize> = (0..s.rooms.len()).filter(|i| holds(&s.rooms[*i])).collect();
        let Some(first) = of.first().copied() else {
            out.push(s);
            continue;
        };
        // Copied without the others of its copy, a room's set parts from theirs, as what it was linked by no longer names one lot of rooms.
        let picked: Vec<usize> = (0..s.rooms[first].len()).filter(|i| from.keys.contains(&s.rooms[first][*i])).collect();
        let whole = picked.len() == s.rooms[first].len();
        let goes = |i: usize| s.parts[first][i].is_some_and(|id| from.parts.contains(&id));
        let [mut mine, rest] = if whole { [s.clone(), CopySet::default()] } else { s.apart(&picked, &goes) };
        for i in of {
            // Of a second copy among the rooms, only one whose same rooms were copied.
            if !mine.rooms[i].iter().all(|k| left.contains(k)) {
                continue;
            }
            for copy in made {
                let rooms: Option<Vec<Text>> = mine.rooms[i].iter().map(|k| copy.room(k)).collect();
                let Some(rooms) = rooms else { continue };
                let own = mine.parts[i].iter().map(|id| id.and_then(|id| copy.part(id))).collect();
                mine.rooms.push(rooms);
                mine.parts.push(own);
            }
            left.retain(|k| !mine.rooms[i].contains(k));
            parts.retain(|id| !mine.parts[i].contains(&Some(*id)));
        }
        out.push(mine.tidy());
        if !whole {
            out.push(rest.tidy());
        }
    }
    if !left.is_empty() {
        let mut new = CopySet { rooms: vec![left.clone()], parts: vec![parts.iter().map(|id| Some(*id)).collect()] };
        for copy in made {
            new.rooms.push(left.iter().filter_map(|k| copy.room(k)).collect());
            new.parts.push(parts.iter().map(|id| copy.part(*id)).collect());
        }
        if new.rooms.iter().all(|l| l.len() == left.len()) {
            out.push(new.tidy());
        }
    }
    out
}

/// Takes a room out of the copies that follow each other, for an edit that gives it a shape none can follow; `why`: what was done to it, after its name. A draft for the owner's text pass.
pub(super) fn leave(w: &mut Work, room: &Text, why: &str) -> Result<(), SohError> {
    if linked_with(w.companion(), room).is_empty() {
        return Ok(());
    }
    let name = w.room(room)?.name.clone();
    let owned = owners(w.design(), w.companion())?;
    let sets = without(sets_in(&w.rooms()), &|k| k == room, &owned);
    put_sets(w, &sets);
    w.note(format!("{name} is no longer linked with its copies: {name} {why}."));
    Ok(())
}
