// SPDX-License-Identifier: MIT
//! The edits of saved rooms: Save Room, sent to a prop library, Place Room, sent to a ship, and a prop's foot. What a saved room is, and how
//! it goes into a ship, is in saved_rooms.rs.

use super::contents::{own_parts, owners, RoomSpace, Why};
use super::given::RoomRef;
use super::keep::made_of;
use super::moves::and_inside;
use super::saved_rooms::{is_within, touches};
use super::work::{room_key, Work};
use crate::api::plain;
use crate::build::kit::box_of_parts;
use crate::build::place_props::{place_all, LibraryInput, with_layers};
use crate::build::prop_part_types::saved_room_part_problem;
use crate::build::room_owned::{owner_of, room_parts, states_of, OwnedState};
use crate::companion::prop_library::{checked_name, first_free, frame_of};
use crate::companion::{Companion, LinkEnd, OwnedPart, PropDef, PropLibrary, PropRoom, Rec, RoomLink, RoomLinkKind, RoomRecord, Space, Text, Walked};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::HULL;
use crate::format::parts::PartId;
use crate::js::jsnum::to_js_string;
use crate::js::map::JsSet;
use crate::model::args::FromValue;
use crate::model::body_common::describe_part;
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::{invert_affine, multiply, translation, Mat4};
use crate::planned::Makers;
use crate::vec3::Vec3;
use crate::wire::Value;
use std::collections::BTreeSet;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("saveRoom", |a, _| Ok(Arc::new(SaveRoom { rooms: a.typed(0, "saveRoom: rooms")?, name: a.typed(1, "saveRoom: name")?, opts: a.typed_or_default(2, "saveRoom: opts")? })));
    makers.own("placeRoom", |a, _| {
        let lib = LibraryInput::from_value(&a.value(0)?.unwrap_or(Value::Undef), "placeRoom")?;
        Ok(Arc::new(PlaceRoom { lib, prop: a.typed(1, "placeRoom: prop")?, at: a.matrix(2)?, opts: a.typed_or_default(3, "placeRoom: opts")? }))
    });
    makers.own("setPropFoot", |a, _| Ok(Arc::new(SetPropFoot { prop: a.typed(0, "setPropFoot: prop")?, foot: a.typed(1, "setPropFoot: foot")? })));
}

fn refuse<T>(why: impl std::fmt::Display) -> Result<T, SohError> {
    Err(SohError::new(format!("{why}. Nothing was changed.")))
}

/// One room or several.
#[derive(Clone)]
pub struct RoomsRef(pub Vec<RoomRef>);

impl FromValue for RoomsRef {
    fn from_value(v: &Value, place: &str) -> Result<RoomsRef, SohError> {
        let all = if let Value::List(_) = v { Vec::<RoomRef>::from_value(v, place)? } else { vec![RoomRef::from_value(v, place)?] };
        if all.is_empty() { Err(plain::must_be(place, "a room, or a list of one or more")) } else { Ok(RoomsRef(all)) }
    }
}

/// The ship a room is saved from.
#[derive(Clone)]
pub struct ShipInput {
    pub design: Arc<Design>,
    pub companion: Arc<Companion>,
}

impl FromValue for ShipInput {
    fn from_value(v: &Value, place: &str) -> Result<ShipInput, SohError> {
        let m = plain::object(v, place)?;
        let design = Arc::<Design>::from_value(m.get("design").unwrap_or(&Value::Undef), &format!("{place}.design"))?;
        let companion = match m.get("companion") {
            Some(Value::Str(text)) => crate::companion::text::read_companion(text)?,
            // As a caller of the api gives it (api/edits_in.rs): it may hold its layers' pixels, which its text doesn't.
            Some(v @ Value::Handle(_)) => crate::handles::companion(v)?,
            _ => return Err(plain::must_be(&format!("{place}.companion"), "a companion")),
        };
        // The PNGs of its layers, where the caller read them beside the ship.
        Ok(ShipInput { design, companion: with_layers(&companion, m)? })
    }
}

bag! {
    #[derive(Default)]
    pub struct SaveRoomOpts {
        may {
            /// Names every copy keeps as they are: a light or a lift stop that is one for all of them.
            shared: Vec<Text> = "shared",
            /// The saved room to update. Left out: the one all of whose rooms are among these, else a new one.
            prop: Text = "prop",
            /// The ship the rooms are in. Left out: they are rooms of this library.
            from: ShipInput = "from",
        }
    }
}

bag! {
    #[derive(Default)]
    pub struct PlaceRoomOpts {
        may {
            /// What its first room is to be called here. Left out: its name in the library, with a number when that is taken.
            name: Text = "name",
            /// False: its parts and rooms alone, which follow no library.
            linked: bool = "linked",
        }
    }
}

/// Makes a prop of one or several rooms with the joints between them, or takes in what stands in them now.
#[derive(Clone)]
pub struct SaveRoom {
    pub rooms: RoomsRef,
    pub name: Text,
    pub opts: SaveRoomOpts,
}

/// Places a saved room: rooms of the ship's own with names of their own, their hidden parts made where they stand.
#[derive(Clone)]
pub struct PlaceRoom {
    pub lib: LibraryInput,
    pub prop: Text,
    pub at: Mat4,
    pub opts: PlaceRoomOpts,
}

/// Says where a prop of a library stands on what is under it, or no longer does.
#[derive(Clone)]
pub struct SetPropFoot {
    pub prop: Text,
    pub foot: Option<Mat4>,
}

// ------------------------------------------------------------------ what stands in a room

/// A link's own parts that are parts like any other: its door, those at a lift's stops, and what the user made or changed.
fn parts_of_link(d: &Arc<Design>, c: &Companion, key: &Text, l: &RoomLink) -> Result<Vec<PartId>, SohError> {
    let mut out: Vec<PartId> = l.part.into_iter().chain(made_of(l).held.iter().map(|h| h.part)).collect();
    out.extend(users_of(d, c, key)?);
    Ok(out)
}

/// The hidden parts of a room or joint that aren't Drydock's: changed by hand, or there before it.
pub(super) fn users_of(d: &Arc<Design>, c: &Companion, key: &Text) -> Result<Vec<PartId>, SohError> {
    let owner = owner_of(c, &key.to_string())?;
    let walls = room_parts(d, &owner)?;
    let states = states_of(d, &owner)?;
    let theirs = |(at, p): (usize, &OwnedPart)| -> Option<PartId> {
        if p.users {
            return p.part;
        }
        if p.surfaces.is_some() {
            return walls.iter().find(|w| w.at == at && !w.follows).map(|w| w.part);
        }
        states.iter().find(|s| s.job == p.job && p.key == *s.key.as_str() && !matches!(s.state, OwnedState::Follows | OwnedState::Deleted))?.part
    };
    Ok(owner.parts.iter().enumerate().filter_map(theirs).collect())
}

fn spaces_of(r: &RoomRecord) -> impl Iterator<Item = &Space> {
    std::iter::once(&r.seen).chain(if let Walked::Space(s) = &r.walked { Some(&**s) } else { None })
}

/// The parts a saved room of these rooms holds, by id, and sentences on what was left out.
pub fn parts_to_save(d: &Arc<Design>, c: &Arc<Companion>, keys: &[Text]) -> Result<(Vec<PartId>, Vec<String>), SohError> {
    let (ids, mut notes, open) = parts_and_joints(d, c, keys)?;
    notes.extend(open);
    Ok((ids, notes))
}

/// The same, with the sentences on the joints to elsewhere apart from the others: a copy in this ship may have them again (copies.rs).
pub(super) fn parts_and_joints(d: &Arc<Design>, c: &Arc<Companion>, keys: &[Text]) -> Result<(Vec<PartId>, Vec<String>, Vec<String>), SohError> {
    let (mut ids, mut notes): (BTreeSet<PartId>, Vec<String>) = (BTreeSet::new(), vec![]);
    let Some(e) = &c.rooms else { return Ok((vec![], notes, vec![])) };
    let rooms: Vec<(&Text, &Arc<RoomRecord>)> = keys.iter().filter_map(|k| Some((k, e.rooms.get(k)?))).collect();
    // Every joint's parts are the joint's, whatever room they hang in.
    let mut of_links: BTreeSet<PartId> = BTreeSet::new();
    let mut open: Vec<String> = vec![];
    for (k, l) in e.links.iter() {
        of_links.extend(crate::companion::drop::link_part_ids(l).chain(made_of(l).held.iter().map(|h| h.part)));
        if is_within(l, keys) {
            ids.extend(parts_of_link(d, c, k, l)?);
        } else if touches(l, keys) {
            let to: Vec<String> = l.ends.iter().filter_map(|x| match x {
                LinkEnd::Room { room, .. } if keys.contains(room) => None,
                LinkEnd::Room { room, .. } => Some(e.rooms.get(room).map_or_else(|| room.to_string(), |r| r.name.to_string())),
                LinkEnd::Outside { .. } => Some("the outside".to_owned()),
            }).collect();
            let to = super::shape::listed(&to);
            open.push(match l.kind {
                RoomLinkKind::Lift => format!("The lift that also stops in {to} is left out: a lift goes in only with all its stops."),
                RoomLinkKind::Door => format!("The door to {to} is left out. A copy has a gap there to join."),
                RoomLinkKind::Window => format!("The window to {to} is left out. A copy has a gap there."),
                _ => format!("The way to {to} is left out. A copy has a gap there to join."),
            });
        }
    }
    let mut hull = false;
    for (k, r) in &rooms {
        if spaces_of(r).any(|s| matches!(s, Space::Hull { .. } | Space::Filled { .. })) {
            return refuse(format!("{} is the hull's own inside, so it can't be saved apart from the hull. Draw its space first", r.name));
        }
        ids.extend(users_of(d, c, k)?);
        let listed: BTreeSet<PartId> = r.parts.iter().filter_map(|p| p.part).collect();
        // The models it is made of. A hull among them is the ship's.
        for id in own_parts(r).into_iter().filter(|id| !listed.contains(id)) {
            if d.parts.held(id).is_some_and(|p| p.ty == HULL) { hull = true } else { ids.insert(id); }
        }
    }
    if hull {
        notes.push("The hull that shapes the room stays with the ship and isn't saved with it.".to_owned());
    }
    ids.extend(owners(d, c)?.iter().filter(|(id, (k, why))| keys.contains(k) && *why != Why::Own && !of_links.contains(id)).map(|(id, _)| *id));
    // The glass a fix made goes with its window, as the fix does.
    ids.retain(|id| d.parts.held(*id).is_some() && !super::dim_fixes::is_glass(c, *id));
    // What a saved room can't hold stays out, and what hung on that with it.
    let spaces = rooms.iter().map(|(_, r)| RoomSpace::new(d, r)).collect::<Result<Vec<_>, _>>()?;
    let holds = |p: &Vec3| spaces.iter().any(|s| s.near(p, 1.0));
    loop {
        let set: JsSet<PartId> = ids.iter().copied().collect();
        let out: Vec<(PartId, String)> = ids.iter().filter_map(|id| { let p = d.parts.held(*id)?; Some((*id, format!("{} is left out: {}.", describe_part(p), saved_room_part_problem(d, p, &set, &holds)?))) }).collect();
        if out.is_empty() {
            break;
        }
        for (id, why) in out {
            ids.remove(&id);
            notes.push(why);
        }
    }
    // The answer names a few of many.
    const SAID: usize = 6;
    if notes.len() > SAID {
        let more = notes.len() - (SAID - 1);
        notes.truncate(SAID - 1);
        notes.push(format!("{more} more parts are left out for reasons like these."));
    }
    Ok((ids.into_iter().collect(), notes, open))
}

/// A saved room as a library lists it.
#[derive(Clone)]
pub struct SavedRoomRow {
    pub prop: Text,
    pub name: Text,
    /// Its rooms by key and name.
    pub rooms: Vec<(Text, Text)>,
    pub shared: Vec<Text>,
    /// Parts that stand in it now and that the prop doesn't hold: Save Room again takes them in.
    pub unsaved: Vec<PartId>,
}

pub fn saved_rooms(d: &Arc<Design>, c: &Arc<Companion>) -> Result<Vec<SavedRoomRow>, SohError> {
    let mut out = vec![];
    for (k, p) in c.library.iter().flat_map(|l| l.props.iter()) {
        let Some(r) = &p.room else { continue };
        let name = |k: &Text| c.rooms.as_ref().and_then(|e| e.rooms.get(k)).map(|r| (k.clone(), r.name.clone()));
        let has: BTreeSet<PartId> = p.members.values().copied().collect();
        // One that can't be saved any more says so when it is.
        let unsaved = parts_to_save(d, c, &r.rooms).map_or_else(|_| vec![], |x| x.0.into_iter().filter(|id| !has.contains(id)).collect());
        out.push(SavedRoomRow { prop: k.clone(), name: p.name.clone(), rooms: r.rooms.iter().filter_map(name).collect(), shared: r.shared.clone(), unsaved });
    }
    Ok(out)
}

// ------------------------------------------------------------------ the edits

const NOT_A_LIBRARY: &str = "a room is saved in a prop library, and this design isn't one";

/// How far a room taken into a library stands from what is there, in feet.
const APART_FT: f64 = 10.0;

/// Copies rooms of a ship into the library, level and beside what it holds: their keys there, and their parts.
fn take_in(w: &mut Work, from: &ShipInput, keys: &[Text], ids: &[PartId], shared: &[Text]) -> Result<Vec<Text>, SohError> {
    let first = from.companion.rooms.as_ref().and_then(|e| e.rooms.get(&keys[0])).ok_or_else(|| SohError::new("the ship has no such room. Nothing was changed."))?;
    let prop = PropDef {
        name: first.name.clone(),
        frame: first.frame,
        members: ids.iter().map(|id| (Text::from(format!("m{}", id.0 as u32 + 1)), *id)).collect(),
        room: Some(Arc::new(PropRoom { rooms: keys.to_vec(), shared: shared.to_vec() })),
        foot: None,
    };
    let library = PropLibrary { id: Text::from("the ship"), next: 70000.0, props: [(Text::from("prop-1"), prop)].into_iter().collect() };
    let lib = LibraryInput { design: from.design.clone(), companion: Arc::new(Companion { library: Some(Arc::new(library)), ..(*from.companion).clone() }), path: "Ship.SoH".to_owned(), whole: false };
    // Beside the rest along x, by its own box there.
    let bounds = crate::build::place_props::props_in(&lib)?.first().map(|p| p.bounds);
    let rest = box_of_parts(w.design().parts.iter());
    let x = rest.zip(bounds).map_or(0.0, |(r, b)| r.max[0] + APART_FT - b.min[0]);
    let mut m = crate::js::json::Map::new();
    m.insert("prop".to_owned(), Value::Str("prop-1".to_owned()));
    m.insert("matrix".to_owned(), Value::List(translation(&[x, 0.0, 0.0]).iter().map(|x| Value::Num(*x)).collect()));
    m.insert("roomGroup".to_owned(), Value::Null);
    let made = place_all(w, &lib, &Value::List(vec![Value::Obj(m)]), false, None, true)?;
    let rooms = made.first().and_then(|x| x.rooms.as_ref()).map(|r| keys.iter().filter_map(|k| r.rooms.get(k).cloned()).collect::<Vec<_>>()).unwrap_or_default();
    if rooms.is_empty() { refuse("the room couldn't be copied into the library") } else { Ok(rooms) }
}

impl Op for SaveRoom {
    fn label(&self) -> String {
        "Save Room".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let Some(lib) = w.companion().library.clone() else { return refuse(NOT_A_LIBRARY) };
        let shared = self.opts.shared.clone();
        let source = self.opts.from.as_ref().map_or(before.companion(), |f| &f.companion);
        let mut keys: Vec<Text> = vec![];
        for r in &self.rooms.0 {
            let k = room_key(source, r)?;
            if !keys.contains(&k) {
                keys.push(k);
            }
        }
        // What stands in a room is saved with it, its platforms first of all, as it is copied and moved with it.
        if let Some(e) = &source.rooms {
            let asked = keys.len();
            keys = and_inside(e, keys);
            let along: Vec<String> = keys[asked..].iter().filter_map(|k| Some(e.rooms.get(k)?.name.to_string())).collect();
            if !along.is_empty() {
                w.note(format!("{} {} saved too, since {} inside what you saved.", super::shape::listed(&along), if along.len() == 1 { "is" } else { "are" }, if along.len() == 1 { "it stands" } else { "they stand" }));
            }
        }
        if let Some(from) = &self.opts.from {
            if self.opts.prop.is_some() {
                return refuse("a saved room is changed in its library, where its copies can tell what changed. Open the library, change the room there and save it again");
            }
            // The name is looked at first: the copying is the long part.
            checked_name(&lib, &self.name, None)?;
            let (ids, notes) = parts_to_save(&from.design, &from.companion, &keys)?;
            keys = take_in(&mut w, from, &keys, &ids, shared.as_deref().unwrap_or(&[]))?;
            w.notes(notes);
        }
        // A saved room is saved again with all of its rooms: with fewer named, its copies in ships would lose the others.
        let e = w.rooms();
        let saved = |p: &PropDef| p.room.iter().flat_map(|r| r.rooms.iter()).filter(|k| e.rooms.get(k).is_some()).cloned().collect::<Vec<Text>>();
        let some = lib.props.iter().map(|(k, p)| (k, p, saved(p))).find(|(_, _, l)| l.iter().any(|k| keys.contains(k)));
        if let Some((_, p, l)) = some.as_ref().filter(|x| self.opts.prop.is_none() && !x.2.iter().all(|k| keys.contains(k))) {
            let name = |k: &Text| e.rooms.get(k).map_or_else(|| k.to_string(), |r| r.name.to_string());
            let (here, left): (Vec<&Text>, Vec<&Text>) = l.iter().partition(|k| keys.contains(k));
            let (here, left) = (here.into_iter().map(name).collect::<Vec<_>>(), left.into_iter().map(name).collect::<Vec<_>>());
            return refuse(format!("{} {} saved together with {}, as \"{}\". Select all of them to save it again. To take a room out of it, delete that room here first", super::shape::listed(&here), if here.len() == 1 { "is" } else { "are" }, super::shape::listed(&left), p.name));
        }
        let key = self.opts.prop.clone().or(some.map(|x| x.0.clone()));
        let was = key.as_ref().map(|k| lib.props.get(k).ok_or_else(|| SohError::new(format!("there is no prop {k} in this library. Nothing was changed.")))).transpose()?;
        let name = checked_name(&lib, &self.name, key.as_ref())?;
        // Its frame is its first room's, so the rooms that were in it keep their order, whichever was picked first.
        if let Some(r) = was.and_then(|p| p.room.as_ref()) {
            let (mut first, more): (Vec<Text>, Vec<Text>) = (r.rooms.iter().filter(|k| keys.contains(k)).cloned().collect(), keys.iter().filter(|k| !r.rooms.contains(k)).cloned().collect());
            first.extend(more);
            keys = first;
        }
        let (ids, notes) = parts_to_save(w.design(), w.companion(), &keys)?;
        if self.opts.from.is_none() {
            w.notes(notes);
        }
        for (k, p) in lib.props.iter().filter(|(k, _)| Some(*k) != key.as_ref()) {
            if let Some(id) = ids.iter().find(|id| p.members.values().any(|x| x == *id)) {
                return refuse(format!("part {id} already belongs to the prop \"{}\"", p.name));
            }
            if let Some(room) = keys.iter().find(|r| p.room.as_ref().is_some_and(|x| x.rooms.contains(r))) {
                return refuse(format!("{room} is already in the saved room \"{}\" ({k})", p.name));
            }
        }
        // Parts that were in it keep their stable ids, by which every placed copy knows them.
        let mut next = first_free(w.companion(), &lib);
        let mut take = |prefix: &str| {
            next += 1.0;
            Text::from(format!("{prefix}{}", to_js_string(next - 1.0)))
        };
        let new_key = key.clone().unwrap_or_else(|| take("prop-"));
        let mut members: Rec<PartId> = was.iter().flat_map(|p| p.members.iter()).filter(|(_, id)| ids.contains(id)).map(|(m, id)| (m.clone(), *id)).collect();
        let kept: BTreeSet<PartId> = members.values().copied().collect();
        let joined: Vec<PartId> = ids.iter().filter(|id| !kept.contains(id)).copied().collect();
        joined.iter().for_each(|id| members.insert(take("m"), *id));
        let frame = w.room(&keys[0])?.frame;
        let shared = shared.or_else(|| was.and_then(|p| Some(p.room.as_ref()?.shared.clone()))).unwrap_or_default();
        if was.is_some() {
            let left = was.map_or(0, |p| p.members.len()) - kept.len();
            if !joined.is_empty() || left > 0 {
                let count = |n: usize| format!("{n} part{}", if n == 1 { "" } else { "s" });
                w.note(format!("The saved room {name} took in {} and lost {}.", count(joined.len()), count(left)));
            }
        }
        // Its foot stays where it is when the frame becomes another room's.
        let foot = was.and_then(|p| Some((frame_of(w.companion(), p), p.foot?)));
        let foot = foot.map(|(old, f)| if old == frame { Ok(f) } else { Ok::<_, SohError>(multiply(&multiply(&invert_affine(&frame)?, &old), &f)) }).transpose()?;
        let prop = PropDef { name, frame, members, room: Some(Arc::new(PropRoom { rooms: keys, shared })), foot };
        let mut after = PropLibrary { next, ..(*lib).clone() };
        after.props.insert(new_key, prop);
        w.change_companion(|c| c.library = Some(Arc::new(after)));
        Ok(w.finish(before))
    }
}

impl Op for PlaceRoom {
    fn label(&self) -> String {
        "Place Room".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let is_room = |l: &Arc<PropLibrary>| l.props.get(&self.prop).map(|p| p.room.is_some());
        if self.lib.companion.library.as_ref().and_then(is_room) == Some(false) {
            return refuse(format!("the prop {} isn't a saved room. Place it as a prop", self.prop));
        }
        let mut w = Work::begin(before)?;
        let mut m = crate::js::json::Map::new();
        m.insert("prop".to_owned(), crate::js::json::string_value(&self.prop.to_units()));
        m.insert("matrix".to_owned(), Value::List(self.at.iter().map(|x| Value::Num(*x)).collect()));
        m.insert("roomGroup".to_owned(), Value::Null);
        place_all(&mut w, &self.lib, &Value::List(vec![Value::Obj(m)]), self.opts.linked != Some(false), self.opts.name.as_ref(), false)?;
        Ok(w.finish(before))
    }
}

impl Op for SetPropFoot {
    fn label(&self) -> String {
        "Set Prop Foot".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let Some(lib) = &before.companion().library else { return refuse("a prop's foot is set in its library, and this design isn't one") };
        let Some(prop) = lib.props.get(&self.prop) else { return refuse(format!("there is no prop {} in this library", self.prop)) };
        let mut after = (**lib).clone();
        after.props.insert(self.prop.clone(), PropDef { foot: self.foot, ..prop.clone() });
        let told = crate::model::change::ChangeEvent::companion(vec![]);
        Ok(Made::new(before.design().clone(), told).recording(move |c, _| Ok(Arc::new(Companion { library: Some(Arc::new(after)), ..(*c).clone() }))))
    }
}
