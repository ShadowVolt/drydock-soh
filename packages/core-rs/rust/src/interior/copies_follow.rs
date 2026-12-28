// SPDX-License-Identifier: MIT
//! How linked copies of rooms (copies.rs) follow each other: after a step, what it did to one is done to the others as part of it.
//!
//! - **The copy that was changed is read as a prop library,** once as it was before the step and once as it is now, and every other copy as a room placed from it, which Update Props then
//!   brings up to date (build/prop_update.rs, saved_rooms.rs `bring_rooms`). So a copy follows field by field, and what it has of its own stays its own. The placed props this takes are
//!   there while it runs alone; the ship's own are put back after it.
//! - **What was moved is moved** in the others too, before that, and not made anew where it is now: so all that the companion says of a part goes along with it. The reading of what was is
//!   then taken with those moves in it.
//! - **Where a copy stands is its own.** Everything is by the frame of one of its rooms, one that the step left where it was if there is any.
//! - **Several changed at once:** each gives its change to the others, and where two were changed in the same thing, each keeps its own.
//! - **Joints to rooms that aren't in the copy** go by their place (`joints_beside`), as they do when it is made, and the readings are without them. With a floor each goes by its own copy's
//!   (joint_floors.rs `beside_copies`), and one that comes apart is named. One that can't be where the first one's is stays where it is and is asked again whenever that is changed.
//! - **What several copies stand at,** such as the ring that twelve open onto, is made again once for all of them (work.rs `made_once`).
//! - A copy that can't follow stays as it was, with a note, and the step stands.

use super::contents::{owners, Why};
use super::copies::{joint_by, joint_like, library, member, put_sets, sets_in, with_props, without, Copy, CopySet, LIBRARY, PROP};
use super::arrange::hand_over;
use super::extent::{middle_of, part_bounds, rough_outline, space_corners};
use super::runs::leg_place;
use super::shape::floor_at;
use super::follow::apart_since;
use super::joint_floors::{beside_copies, lifted, place_lifted};
use super::links::{gap_words, remove_link, rooms_of, LinkPatch, SetRoomLink};
use super::place::overlaps;
use super::platforms::{host_of, platform_of};
use super::save_room::parts_and_joints;
use super::saved_rooms::{areas_of, is_within, rooms_differ, stops_in, touches};
use super::shape::listed;
use super::solids::go_along;
use super::twins::{also, clause, is_joint, outline_across, room_in, take, turned_about, Redraw, TakeBody};
use super::work::Work;
use crate::build::path_frames::col;
use crate::build::place_props::{prop_as_read, LibraryInput};
use crate::build::prop_overrides::prop_overrides;
use crate::build::prop_update::UpdatePropsCommand;
use crate::build::rooms::group_text;
use crate::companion::drop::drop_placed_parts;
use crate::companion::placed_props::{link_value, room_value, with_placed_props};
use crate::companion::room_look::with_key;
use crate::companion::rooms::{is_rigid, link_frame};
use crate::companion::{changed_keys, CachedProp, Companion, LibraryRef, PlacedPart, PlacedProp, PlacedProps, PlacedRoom, Rec, RoomLink, RoomLinkKind, RoomRecord, RoomsEntry, Space, Text};
use crate::format::errors::SohError;
use crate::format::part_types::{ROOM, ROOM_VOID};
use crate::format::parts::{Part, PartId};
use crate::js::map::JsMap;
use crate::model::edit::{run, Cx, Done, Edit, Made, Op, State};
use crate::model::mat4::{apply_point, identity, invert_affine, multiply, translation, Mat4};
use crate::vec3::{cross, distance, dot, length, scale, sub, Vec3};
use crate::wire::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

/// How near two places are one, in feet, and two turns one, as numbers of a matrix.
const SAME_PLACE: f64 = 1e-3;

/// What a step did to one copy, done to the others as part of it. `follow_twins` (twins.rs) calls it after every step, so it gives `done` back untouched where no copy changed, and costs
/// nothing in a ship without copies.
pub fn follow_copies(before: &State, mut done: Done) -> Result<Done, SohError> {
    let (Some(was), Some(now)) = (before.companion().rooms.clone(), done.state.companion().rooms.clone()) else { return Ok(done) };
    let (had, listed_now) = (sets_in(&was), sets_in(&now));
    if had.is_empty() || listed_now.is_empty() || Arc::ptr_eq(&was, &now) && done.state.design().parts.same(&before.design().parts) {
        return Ok(done);
    }
    let user = done.state.clone();
    let gone = |k: &Text| now.rooms.get(k).is_none();
    let mut sets = listed_now.clone();
    if sets.iter().flat_map(|s| s.rooms.iter().flatten()).any(gone) {
        sets = without(sets, &gone, &*owners(before.design(), before.companion())?);
    }
    // One copied in this step has all there is already.
    let linked = |k: &Text| was.rooms.get(k).is_some() && had.iter().any(|s| s.rooms.iter().flatten().any(|x| x == k));
    let brought = brought_in(before, &user, &sets)?;
    for s in &mut sets {
        one_set(before, &user, &linked, &brought, s, &mut done)?;
    }
    let d = done.state.design().clone();
    for id in sets.iter_mut().flat_map(|s| s.parts.iter_mut().flatten()) {
        *id = id.filter(|id| d.parts.held(*id).is_some());
    }
    let sets: Vec<CopySet> = sets.into_iter().map(CopySet::tidy).collect();
    if sets != listed_now {
        also(&mut done, PutSets { sets })?;
    }
    done.told.companion = changed_keys(before.companion(), done.state.companion());
    Ok(done)
}

/// Writes the sets down.
struct PutSets {
    sets: Vec<CopySet>,
}

impl Op for PutSets {
    fn label(&self) -> String {
        "Linked copies".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        put_sets(&mut w, &self.sets);
        Ok(w.finish(before))
    }
}

/// The rooms of copies that a step put something into: a part that is new, or that came from elsewhere.
fn brought_in(before: &State, user: &State, sets: &[CopySet]) -> Result<HashSet<Text>, SohError> {
    let mut known: HashSet<PartId> = sets.iter().flat_map(|s| s.parts.iter().flatten()).flatten().copied().collect();
    let e = user.companion().rooms.iter();
    known.extend(e.clone().flat_map(|e| e.rooms.values()).flat_map(|r| &r.parts).chain(e.flat_map(|e| e.links.values()).flat_map(|l| &l.parts)).filter_map(|p| p.part));
    let other = |id: PartId| match (before.design().parts.held(id), user.design().parts.held(id)) {
        (Some(a), Some(b)) => a.rev != b.rev,
        _ => true,
    };
    let new: Vec<PartId> = user.design().parts.iter().map(|p| p.id).filter(|id| !known.contains(id) && other(*id)).collect();
    if new.is_empty() {
        return Ok(HashSet::new());
    }
    let owned = owners(user.design(), user.companion())?;
    Ok(new.iter().filter_map(|id| owned.get(id)).filter(|o| o.1 != Why::Own).map(|o| o.0.clone()).collect())
}

/// Whether a step may have changed copy `at`.
fn is_touched(before: &State, user: &State, s: &CopySet, at: usize, brought: &HashSet<Text>) -> bool {
    let rooms = &s.rooms[at];
    let (Some(e), Some(f)) = (&before.companion().rooms, &user.companion().rooms) else { return false };
    let room = |k: &Text| match (e.rooms.get(k), f.rooms.get(k)) {
        (Some(a), Some(b)) => !Arc::ptr_eq(a, b) && room_value(a) != room_value(b),
        _ => true,
    };
    let other = |a: &Rec<Arc<RoomLink>>, b: &Rec<Arc<RoomLink>>| a.iter().filter(|(_, l)| touches(l, rooms)).any(|(k, l)| b.get(k).is_none_or(|m| !Arc::ptr_eq(l, m) && link_value(l) != link_value(m)));
    let part = |id: &PartId| before.design().parts.held(*id).map(|p| p.rev) != user.design().parts.held(*id).map(|p| p.rev);
    rooms.iter().any(|k| brought.contains(k) || room(k)) || s.parts[at].iter().flatten().any(part) || !Arc::ptr_eq(e, f) && (other(&e.links, &f.links) || other(&f.links, &e.links))
}

/// One set after a step. `user`: the ship as the user's own edit left it.
fn one_set(before: &State, user: &State, linked: &dyn Fn(&Text) -> bool, brought: &HashSet<Text>, s: &mut CopySet, done: &mut Done) -> Result<(), SohError> {
    let ready: Vec<usize> = (0..s.rooms.len()).filter(|i| s.rooms[*i].iter().all(linked)).collect();
    let mut from: Vec<usize> = ready.iter().copied().filter(|i| is_touched(before, user, s, *i, brought)).collect();
    let Some(first) = from.first().copied() else { return Ok(()) };
    // Changed alike, as when the ship is scaled or several are picked: nothing to give each other.
    let mut alike: Vec<usize> = vec![];
    if from.len() > 1 {
        let now = Reading::of(user, &s.rooms[first], s, first, &|_| true, vec![]);
        for i in &from[1..] {
            if now.as_ref().is_ok_and(|now| agrees(user, s, first, *i, now).unwrap_or(false)) {
                alike.push(*i);
            }
        }
        from.retain(|i| !alike.contains(i));
    }
    for i in from {
        let to: Vec<usize> = ready.iter().copied().filter(|t| *t != i && !(i == first && alike.contains(t))).collect();
        if to.is_empty() {
            continue;
        }
        // Together, and where one of them can't, each by itself.
        let tries = match follow(before, user, s, i, &to, &done.state) {
            Ok(x) => vec![(to, Ok(x))],
            Err(why) if to.len() == 1 => vec![(to, Err(why))],
            Err(_) => to.into_iter().map(|t| (vec![t], Err(SohError::new("")))).collect(),
        };
        for (to, tried) in tries {
            let tried = match tried {
                Err(e) if e.message.is_empty() => follow(before, user, s, i, &to, &done.state),
                x => x,
            };
            match tried {
                Ok((steps, set, said)) => {
                    steps.into_iter().for_each(|x| take(done, x));
                    done.told.notes.extend(said);
                    *s = set;
                }
                Err(why) => {
                    let name = |i: usize| room_in(user, &s.rooms[i][0]).map_or_else(|| s.rooms[i][0].to_string(), |r| r.name.to_string());
                    let names: Vec<String> = to.iter().map(|t| name(*t)).collect();
                    done.told.notes.push(format!("{} stayed as {} when its linked copy {} was changed: {}.", listed(&names), if names.len() == 1 { "it was" } else { "they were" }, name(i), clause(&why)));
                }
            }
        }
    }
    // Those that are alike may yet have had something done to a joint beside them, which is no part of what was compared. The first has given the others its own above.
    for i in std::iter::once(first).chain(alike.iter().copied()) {
        let (was, is) = (invert_affine(&frame_of(before, &s.rooms[i][0])?)?, invert_affine(&frame_of(user, &s.rooms[i][0])?)?);
        let mut now = Steps { state: done.state.clone(), done: vec![] };
        let others = ready.iter().filter(|t| **t != i && (i != first || alike.contains(t))).map(|t| {
            let place = frame_of(&now.state, &s.rooms[*t][0])?;
            Ok(Beside { rooms: &s.rooms[*t], was: multiply(&place, &was), is: multiply(&place, &is) })
        });
        let others = others.collect::<Result<Vec<_>, SohError>>()?;
        let said = joints_beside([before, user], &s.rooms[i], &others, &mut now);
        now.done.into_iter().for_each(|x| take(done, x));
        done.told.notes.extend(said);
    }
    Ok(())
}

// ------------------------------------------------------------------ a copy read as a library

/// A copy as Update Props reads a saved room.
struct Reading {
    lib: LibraryInput,
    prop: Arc<CachedProp>,
    members: Rec<PartId>,
}

impl Reading {
    /// Copy `at` of a set with the parts of it that `takes` says, by their place in the set, and those `new` to it.
    fn of(ship: &State, rooms: &[Text], s: &CopySet, at: usize, takes: &dyn Fn(usize) -> bool, new: Vec<(Text, PartId)>) -> Result<Reading, SohError> {
        let there = |id: &PartId| ship.design().parts.held(*id).is_some();
        let known = s.parts[at].iter().enumerate().filter(|(i, _)| takes(*i)).filter_map(|(i, id)| Some((member(i), (*id)?)));
        let members: Rec<PartId> = known.chain(new).filter(|x| there(&x.1)).collect();
        // Names the copies have in common stay common.
        let groups = |k: &Text| room_in(ship, k).map_or_else(Vec::new, |r| areas_of(&r).map(|l| l.group.clone()).collect::<Vec<_>>());
        let others: Vec<Text> = s.rooms.iter().enumerate().filter(|(i, _)| *i != at).flat_map(|(_, l)| l.iter().flat_map(groups)).collect();
        let shared = s.rooms[at].iter().flat_map(groups).filter(|g| others.contains(g)).collect();
        // A joint to a room that isn't in the copy is left open in a saved room. Here it would come into every other copy as a gap, beside the joint that one has.
        let mut c = (**ship.companion()).clone();
        if let Some(e) = &mut c.rooms {
            let e = Arc::make_mut(e);
            e.links = e.links.iter().filter(|(_, l)| !touches(l, rooms) || is_within(l, rooms)).map(|(k, l)| (k.clone(), l.clone())).collect();
        }
        let lib = library(&State::new(ship.design().clone(), Arc::new(c)), rooms, members.clone(), shared);
        let prop = prop_as_read(&lib, PROP)?.ok_or_else(|| SohError::new("its rooms can't be read"))?;
        Ok(Reading { lib, prop, members })
    }
}

fn frame_of(s: &State, room: &Text) -> Result<Mat4, SohError> {
    room_in(s, room).map(|r| r.frame).ok_or_else(|| SohError::new("a room of it is gone"))
}

/// What copy `to` is of copy `from`, as a design has a saved room it placed. `parts`: the reading's stable ids with the parts here and where each stands.
fn placed(a: &State, b: &State, s: &CopySet, [from, to]: [usize; 2], at: &Mat4, read: &Reading, parts: Vec<PlacedPart>) -> PlacedProp {
    let removed = read.members.iter().map(|(m, _)| m).filter(|m| !parts.iter().any(|p| p.from == **m)).cloned().collect();
    let mut names: Rec<Text> = Rec::new();
    let mut call = |x: Text, y: Text| {
        if x != y && names.get(&x).is_none() {
            names.insert(x, y);
        }
    };
    let mut rooms: Rec<Text> = Rec::new();
    for (k, h) in s.rooms[from].iter().zip(&s.rooms[to]) {
        rooms.insert(k.clone(), h.clone());
        let (Some(r), Some(q)) = (room_in(a, k), room_in(b, h)) else { continue };
        call(r.name.clone(), q.name.clone());
        areas_of(&r).zip(areas_of(&q)).for_each(|(x, y)| call(x.group.clone(), y.group.clone()));
    }
    for (x, y) in s.parts[from].iter().zip(&s.parts[to]).filter_map(|(x, y)| Some((a.design().parts.held((*x)?)?, b.design().parts.held((*y)?)?))) {
        if matches!(x.ty, ROOM | ROOM_VOID) {
            call(Text::from(group_text(x)), Text::from(group_text(y)));
        }
        stops_in(x).into_iter().zip(stops_in(y)).for_each(|(x, y)| call(x, y));
    }
    let links = joints_paired(a, b, s, [from, to]);
    let slots: BTreeMap<u8, u8> = read.prop.palette.iter().filter_map(|(k, _)| k.as_str()?.parse::<u8>().ok()).map(|k| (k, k)).collect();
    PlacedProp { library: Text::from(LIB), prop: Text::from(PROP), frame: *at, room_group: None, back_group: None, parts, removed, slots, room: Some(Arc::new(PlacedRoom { rooms, links, names })) }
}

/// The joints within a copy, by those of another. One that has none is named with a key no joint has: it was let go here, and doesn't come back.
fn joints_paired(a: &State, b: &State, s: &CopySet, [from, to]: [usize; 2]) -> Rec<Text> {
    let (Some(e), Some(f)) = (&a.companion().rooms, &b.companion().rooms) else { return Rec::new() };
    let (mine, theirs) = (&s.rooms[from], &s.rooms[to]);
    let ends = |l: &RoomLink, of: &[Text]| -> Vec<(Option<usize>, Mat4)> {
        l.ends.iter().map(|x| match x {
            crate::companion::LinkEnd::Room { room, at, .. } => (of.iter().position(|k| k == room), *at),
            crate::companion::LinkEnd::Outside { at } => (None, *at),
        }).collect()
    };
    let mut left: Vec<(&Text, &Arc<RoomLink>)> = f.links.iter().filter(|(_, l)| is_within(l, theirs)).collect();
    let mut out = Rec::new();
    for (i, (k, l)) in e.links.iter().filter(|(_, l)| is_within(l, mine)).enumerate() {
        let x = ends(l, mine);
        let far = |m: &RoomLink| {
            let y = ends(m, theirs);
            let same = m.kind == l.kind && x.len() == y.len() && x.iter().zip(&y).all(|(p, q)| p.0 == q.0);
            same.then(|| x.iter().zip(&y).map(|(p, q)| distance(&col(&p.1, 3), &col(&q.1, 3))).fold(0.0, f64::max))
        };
        let best = left.iter().enumerate().filter_map(|(at, (_, m))| Some((at, far(m)?))).min_by(|p, q| p.1.total_cmp(&q.1));
        let here = best.map_or_else(|| Text::from(format!("link-{}", NO_LINK + i)), |(at, _)| left.remove(at).0.clone());
        out.insert(k.clone(), here);
    }
    out
}

const NO_LINK: usize = 900_000_000;

/// The key of the one library ref while copies follow.
const LIB: &str = "lib-1";

/// The ship with these as the only placed props.
fn with_placings(b: &State, prop: &Arc<CachedProp>, placed: Vec<PlacedProp>) -> Result<State, SohError> {
    let library = LibraryRef { path: Text::from("Ship.SoH"), id: Text::from(LIBRARY), cache: Arc::new([(Text::from(PROP), prop.clone())].into_iter().collect()) };
    let placed = placed.into_iter().enumerate().map(|(i, p)| (placing_key(i), p)).collect();
    let props = PlacedProps { libraries: [(Text::from(LIB), library)].into_iter().collect(), placed, game: None };
    let bare = Arc::new(Companion { props: None, ..(**b.companion()).clone() });
    Ok(State::new(b.design().clone(), with_placed_props(&bare, Arc::new(props))?))
}

fn placing_key(at: usize) -> Text {
    Text::from(format!("placed-{}", at + 1))
}

/// Whether copy `at` is now as copy `first` is, but for where it stands.
fn agrees(user: &State, s: &CopySet, first: usize, at: usize, now: &Reading) -> Result<bool, SohError> {
    let there = |id: &Option<PartId>| id.is_some_and(|id| user.design().parts.held(id).is_some());
    if s.parts[first].iter().zip(&s.parts[at]).any(|(x, y)| there(x) != there(y)) {
        return Ok(false);
    }
    let place = frame_of(user, &s.rooms[at][0])?;
    let parts = s.parts[at].iter().enumerate().filter_map(|(i, id)| Some(PlacedPart { id: (*id)?, from: member(i), matrix: place })).filter(|p| now.members.get(&p.from).is_some()).collect();
    let pp = placed(user, user, s, [first, at], &place, now, parts);
    let ship = with_placings(user, &now.prop, vec![pp.clone()])?;
    Ok(prop_overrides(ship.design(), ship.companion()).is_empty() && !rooms_differ(&Work::reading(&ship)?, &pp, &now.prop)?)
}

// ------------------------------------------------------------------ one copy's change, given to others

/// Moves parts, each lot by its own matrix, with what stops people at them.
struct Shift {
    moves: Vec<(Vec<PartId>, Mat4)>,
}

impl Op for Shift {
    fn label(&self) -> String {
        "Move in a linked copy".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        for (ids, m) in &self.moves {
            w.move_parts(ids, m)?;
        }
        go_along(&mut w, &self.moves.iter().flat_map(|x| x.0.iter().copied()).collect(), &[])?;
        Ok(w.finish(before))
    }
}

/// The steps so far on top of a ship.
struct Steps {
    state: State,
    done: Vec<Done>,
}

impl Steps {
    fn run(&mut self, op: impl Op + 'static) -> Result<(), SohError> {
        // What they say is of placed props and their libraries.
        self.told(op).map(|_| ())
    }

    /// The same, with what it says.
    fn told(&mut self, op: impl Op + 'static) -> Result<Vec<String>, SohError> {
        let mut x = run(&Edit::internal(Arc::new(op)), &self.state, &mut Cx::default())?;
        let said = std::mem::take(&mut x.told.notes);
        self.state = x.state.clone();
        self.done.push(x);
        Ok(said)
    }

    /// Puts another companion in the place of the one the last step left.
    fn with(&mut self, c: Arc<Companion>) {
        if Arc::ptr_eq(&c, self.state.companion()) {
            return;
        }
        self.state = State::new(self.state.design().clone(), c);
        if let Some(x) = self.done.last_mut() {
            x.state = self.state.clone();
        }
    }
}

type Followed = (Vec<Done>, CopySet, Vec<String>);

fn add_move(all: &mut Vec<(Vec<PartId>, Mat4)>, id: PartId, m: &Mat4) {
    match all.iter_mut().find(|x| within(&x.1, m, 1e-9)) {
        Some(x) => x.0.push(id),
        None => all.push((vec![id], *m)),
    }
}

/// What the step did to copy `from`, done to the copies `to` in the ship so far: the steps it takes, the set as it is then, and what there is to say.
fn follow(before: &State, user: &State, s: &CopySet, from: usize, to: &[usize], ship: &State) -> Result<Followed, SohError> {
    let rooms = &s.rooms[from];
    let gone = || SohError::new("a room of it is gone");
    let pairs = rooms.iter().map(|k| Ok((room_in(before, k).ok_or_else(gone)?, room_in(user, k).ok_or_else(gone)?))).collect::<Result<Vec<_>, SohError>>()?;
    // By a room that stayed where it was; where all of them went, the copy was moved.
    let anchor = pairs.iter().position(|(a, b)| within(&a.frame, &b.frame, 1e-9)).unwrap_or(0);
    let mut was = Steps { state: before.clone(), done: vec![] };
    let mut now = Steps { state: ship.clone(), done: vec![] };

    // ---- rooms that were drawn anew from another corner, and stayed where they were
    for (i, (a, b)) in pairs.iter().enumerate().filter(|(_, (a, b))| is_redrawn(a, b)) {
        let gravity = (a.gravity != b.gravity).then(|| b.gravity.clone());
        let reshape = |room: &Text, r: &RoomRecord, frame: Mat4| Redraw { room: room.clone(), seen: r.seen.clone(), walked: Some(r.walked.clone()), frame, gravity: gravity.clone() };
        for t in to {
            let Some(own) = room_in(&now.state, &s.rooms[*t][i]) else { continue };
            // One with a shape of its own keeps it.
            let there = multiply(&own.frame, &invert_affine(&a.frame)?);
            if is_shaped_as(&own, a) {
                now.run(reshape(&s.rooms[*t][i], b, multiply(&there, &b.frame)))?;
            }
        }
        was.run(reshape(&rooms[i], b, b.frame))?;
    }

    // ---- rooms shaped by their points: another's net brings along what is on its walls, and by them
    for (i, (a, b)) in pairs.iter().enumerate().filter(|(_, (a, b))| matches!(b.seen, Space::Body(_)) && a.seen != b.seen && !is_redrawn(a, b)) {
        for t in to {
            let Some(own) = room_in(&now.state, &s.rooms[*t][i]) else { continue };
            if let (true, Space::Body(net)) = (is_shaped_as(&own, a), &b.seen) {
                now.run(TakeBody { room: s.rooms[*t][i].clone(), net: net.clone() })?;
            }
        }
        if let Space::Body(net) = &b.seen {
            was.run(TakeBody { room: rooms[i].clone(), net: net.clone() })?;
        }
    }

    // ---- what is in it, and what of that was moved
    let mut order: Vec<Text> = std::iter::once(anchor).chain((0..rooms.len()).filter(|i| *i != anchor)).map(|i| rooms[i].clone()).collect();
    let mut after = order.clone();
    after.extend(rooms_new_inside(before, user, &order));
    let parted = legs_parted(before, user, rooms, &pairs);
    after.extend(parted.iter().filter(|k| !after.contains(k)).cloned().collect::<Vec<_>>());
    let (ids, ..) = parts_and_joints(user.design(), user.companion(), &after)?;
    let frame = |x: &State| frame_of(x, &rooms[anchor]);
    let (old_frame, new_frame) = (frame(&was.state)?, frame(user)?);
    let to_new = invert_affine(&new_frame)?;
    let places = to.iter().map(|t| frame_of(&now.state, &s.rooms[*t][anchor])).collect::<Result<Vec<_>, _>>()?;
    let mut parts: Vec<Vec<PlacedPart>> = vec![vec![]; to.len()];
    let mut moves: Vec<(Vec<PartId>, Mat4)> = vec![];
    let mut moves_here: Vec<(Vec<PartId>, Mat4)> = vec![];
    let mut left_out: HashSet<usize> = HashSet::new();
    let to_old = invert_affine(&old_frame)?;
    for (i, id) in s.parts[from].iter().enumerate() {
        let Some(p) = id.and_then(|id| was.state.design().parts.held(id)) else { continue };
        let q = user.design().parts.held(p.id);
        // From where it was in the room to where it is.
        let mut by = identity();
        if let Some(q) = q {
            let m = if p.rev == q.rev { Some(identity()) } else { moved_by(p, q) };
            if let Some(m) = m {
                let rel = multiply(&multiply(&to_new, &m), &old_frame);
                if !within(&rel, &identity(), SAME_PLACE / 10.0) {
                    if within(&m, &identity(), 1e-9) {
                        // The room went and this stayed where it was: that is about this one alone.
                        left_out.insert(i);
                        continue;
                    }
                    by = rel;
                    add_move(&mut moves, p.id, &multiply(&multiply(&old_frame, &rel), &to_old));
                }
            }
            if !ids.contains(&p.id) {
                left_out.insert(i);
            }
        }
        for (n, t) in to.iter().enumerate() {
            let Some(own) = s.parts[*t][i].and_then(|id| now.state.design().parts.held(id)) else { continue };
            let place = &places[n];
            // One that stands elsewhere in its room than this did has a place of its own.
            let own_place = moved_by(p, own).map(|m| multiply(&m, &old_frame)).filter(|m| !within(m, place, SAME_PLACE));
            let matrix = match own_place {
                Some(m) => multiply(&m, &invert_affine(&by)?),
                None => {
                    if !within(&by, &identity(), 1e-12) {
                        add_move(&mut moves_here, own.id, &multiply(&multiply(place, &by), &invert_affine(place)?));
                    }
                    *place
                }
            };
            if !left_out.contains(&i) {
                parts[n].push(PlacedPart { id: own.id, from: member(i), matrix });
            }
        }
    }
    if !moves.is_empty() {
        was.run(Shift { moves })?;
    }
    if !moves_here.is_empty() {
        now.run(Shift { moves: moves_here })?;
    }

    // ---- what is new in it: not what was in it already and has no counterpart, nor a surface that was changed by hand
    let owned = owners(before.design(), before.companion())?;
    let mut kept: HashSet<PartId> = after.iter().filter_map(|k| room_in(user, k)).flat_map(|r| r.parts.iter().filter_map(|p| p.part).collect::<Vec<_>>()).collect();
    kept.extend(user.companion().rooms.iter().flat_map(|e| e.links.values()).filter(|l| touches(l, &after)).flat_map(|l| &l.parts).filter_map(|p| p.part));
    // Nor what stood in a room that this step deleted, linked or not: it stayed, and stands in the room round it now.
    let was_in = |id: &PartId| owned.get(id).is_some_and(|o| order.contains(&o.0) || room_in(user, &o.0).is_none()) && before.design().parts.held(*id).is_some();
    let fresh: Vec<PartId> = ids.iter().copied().filter(|id| !s.parts[from].contains(&Some(*id)) && !kept.contains(id) && !was_in(id)).collect();
    let columns = s.parts[from].len();
    let new: Vec<(Text, PartId)> = fresh.iter().enumerate().map(|(i, id)| (member(columns + i), *id)).collect();

    // ---- the reading of what was, and of what is
    order.retain(|k| room_in(&was.state, k).is_some());
    let takes = |i: usize| !left_out.contains(&i);
    let old = Reading::of(&was.state, &order, s, from, &takes, vec![])?;
    let read = Reading::of(user, &after, s, from, &takes, new.clone())?;
    let all = to.iter().enumerate().map(|(n, t)| {
        let mine = std::mem::take(&mut parts[n]).into_iter().filter(|p| old.members.get(&p.from).is_some()).collect();
        placed(&was.state, &now.state, s, [from, *t], &places[n], &old, mine)
    });
    let all: Vec<PlacedProp> = all.collect();
    let shapes: Vec<bool> = pairs.iter().map(|(a, b)| a.seen != b.seen).collect();
    let start = now.state.clone();
    let own_props = start.companion().props.clone();
    now.state = with_placings(&start, &old.prop, all)?;
    let update = UpdatePropsCommand { libs: JsMap::from_iter([(LIB.to_owned(), read.lib)]), only: None };
    let mut x = run(&Edit::internal(Arc::new(update)), &now.state, &mut Cx::default())?;
    if let Some(why) = x.told.notes.iter().find_map(|n| n.split_once("so it stays out of date: ")) {
        return Err(SohError::new(why.1));
    }
    x.told.notes.clear();
    let removed: crate::companion::drop::Ids = x.told.ids.iter().flat_map(|i| i.removed.iter().copied()).collect();
    let brought = x.state.companion().props.clone();
    // ---- the ship's own placed props again, and the set with what came. A ship that nothing was done to stays the very one it was.
    let mut c = start.companion().clone();
    if x.state.same(&now.state) {
        now.state = start.clone();
    } else {
        c = Arc::new(Companion { props: own_props, ..(**x.state.companion()).clone() });
        now.state = x.state.clone();
        now.done.push(x);
    }
    if !removed.is_empty() {
        c = drop_placed_parts(&c, &removed, &Default::default())?;
    }
    let mut set = s.clone();
    set.parts.iter_mut().for_each(|l| l.resize(columns + fresh.len(), None));
    fresh.iter().enumerate().for_each(|(i, id)| set.parts[from][columns + i] = Some(*id));
    let mut rooms_come: Vec<Vec<Option<Text>>> = vec![vec![None; after.len() - rooms.len()]; s.rooms.len()];
    let more = &after[rooms.len()..];
    rooms_come[from] = more.iter().cloned().map(Some).collect();
    for (n, t) in to.iter().enumerate() {
        let Some(pp) = brought.as_ref().and_then(|p| p.placed.get(&placing_key(n))) else { continue };
        let mut copy = Copy::default();
        for (i, (m, of)) in new.iter().enumerate() {
            if let Some(here) = pp.parts.iter().find(|p| p.from == *m) {
                set.parts[*t][columns + i] = Some(here.id);
                copy.parts.push((*of, here.id));
            }
        }
        c = with_props(&c, user.companion(), &copy, &multiply(&places[n], &to_new))?;
        if let Some(r) = &pp.room {
            rooms_come[*t] = more.iter().map(|k| r.rooms.get(k).cloned()).collect();
        }
    }
    now.with(c);
    // What stood on a leg that is a room of its own now stands in that room in the others as well.
    if !parted.is_empty() {
        let owned = owners(user.design(), user.companion())?;
        let mut to_rooms: Vec<(PartId, Text)> = vec![];
        for (i, id) in s.parts[from].iter().enumerate() {
            let Some(at) = id.and_then(|id| owned.get(&id)).and_then(|o| more.iter().position(|k| *k == o.0 && parted.contains(k))) else { continue };
            to_rooms.extend(to.iter().filter_map(|t| Some((s.parts[*t][i]?, rooms_come[*t][at].clone()?))));
        }
        to_rooms.retain(|x| now.state.design().parts.held(x.0).is_some());
        if !to_rooms.is_empty() {
            now.run(HandOver { to: to_rooms, was: ship.clone() })?;
        }
    }
    // A room that was cut into it is linked too, where every copy has it.
    for i in 0..more.len() {
        if rooms_come.iter().all(|l| l[i].is_some()) {
            set.rooms.iter_mut().zip(&rooms_come).for_each(|(l, come)| l.extend(come[i].clone()));
        }
    }

    // ---- its joints to rooms beside it: with the floors of rooms that were given another shape just now, and then as the first one's went
    let from_old = invert_affine(&frame(before)?)?;
    let ship_rooms = ship.companion().rooms.clone().unwrap_or_default();
    let shaped = |(a, b): &(Arc<RoomRecord>, Arc<RoomRecord>)| a.seen != b.seen && !is_redrawn(a, b) && !matches!(b.seen, Space::Body(_));
    let given: Vec<Text> = to.iter().flat_map(|t| s.rooms[*t].iter().zip(&pairs)).filter(|(_, p)| shaped(p)).map(|x| x.0.clone()).collect();
    if !given.is_empty() {
        now.run(WithFloors { was: ship_rooms.clone(), rooms: given, copies: to.iter().map(|t| set.rooms[*t].clone()).collect() })?;
    }
    let others: Vec<Beside> = to.iter().zip(&places).map(|(t, place)| Beside { rooms: &set.rooms[*t], was: multiply(place, &from_old), is: multiply(place, &to_new) }).collect();
    let mut said = joints_beside([before, user], &set.rooms[from], &others, &mut now);
    if let Some(e) = &now.state.companion().rooms {
        let beside = |l: &RoomLink| to.iter().any(|t| touches(l, &set.rooms[*t]) && !is_within(l, &set.rooms[*t]));
        said.extend(apart_since(&ship_rooms, e, &beside));
    }
    // ---- a copy that got larger may reach into what is beside it
    let (mut stand, mut stood) = (HashMap::new(), HashMap::new());
    for (_, k) in to.iter().flat_map(|t| s.rooms[*t].iter().enumerate()).filter(|(i, _)| shapes[*i]) {
        let after = overlaps(now.state.design(), now.state.companion(), k, &mut stand)?;
        if after.is_empty() {
            continue;
        }
        let was = overlaps(ship.design(), ship.companion(), k, &mut stood)?;
        let into: Vec<String> = after.iter().filter(|n| !was.contains(n)).map(ToString::to_string).collect();
        if let (false, Some(r)) = (into.is_empty(), room_in(&now.state, k)) {
            said.push(format!("{} shares some of its space with {} now.", r.name, listed(&into)));
        }
    }
    Ok((now.done, set, said))
}

/// The rooms that a step made inside some rooms, with those in them; and the platforms it brought into them from other rooms, as whatever is brought in comes into the copies. Not one that is linked
/// itself: a room is in one set.
fn rooms_new_inside(before: &State, user: &State, rooms: &[Text]) -> Vec<Text> {
    let Some(e) = &user.companion().rooms else { return vec![] };
    let linked: Vec<Text> = sets_in(e).into_iter().flat_map(|s| s.rooms).flatten().collect();
    let brought = |x: &Text, into: &Text| {
        let was = before.companion().rooms.as_ref().and_then(|e| host_of(e, x));
        e.rooms.get(x).is_some_and(|r| platform_of(r).is_some()) && was.as_ref() != Some(into) && !linked.contains(x)
    };
    let mut out: Vec<Text> = vec![];
    let mut todo: Vec<Text> = rooms.to_vec();
    while let Some(k) = todo.pop() {
        for x in e.rooms.get(&k).iter().flat_map(|r| &r.inside) {
            if (room_in(before, x).is_none() || brought(x, &k)) && e.rooms.get(x).is_some() && !out.contains(x) && !rooms.contains(x) {
                out.push(x.clone());
                todo.push(x.clone());
            }
        }
    }
    out
}

/// The legs of bent hallways that are hallways of their own since the step (hands/ways.rs `bent_up`): they keep their names. `pairs`: `rooms` before the step and after it.
fn legs_parted(before: &State, user: &State, rooms: &[Text], pairs: &[(Arc<RoomRecord>, Arc<RoomRecord>)]) -> Vec<Text> {
    let Some(e) = &user.companion().rooms else { return vec![] };
    let mut lost: Vec<&Text> = vec![];
    for (a, b) in pairs.iter().filter(|(a, b)| is_redrawn(a, b)) {
        if let (Space::Run(x), Space::Run(y)) = (&a.seen, &b.seen) {
            lost.extend(x.legs.iter().map(|l| &l.id).filter(|id| !y.legs.iter().any(|l| l.id == **id)));
        }
    }
    let of_lost = |r: &RoomRecord| matches!(&r.seen, Space::Run(run) if run.legs.iter().all(|l| lost.contains(&&l.id)));
    if lost.is_empty() {
        return vec![];
    }
    e.rooms.iter().filter(|(k, r)| !rooms.contains(k) && room_in(before, k).is_none() && of_lost(r)).map(|x| x.0.clone()).collect()
}

/// Gives things to the rooms they stand in now.
struct HandOver {
    to: Vec<(PartId, Text)>,
    /// The ship when they stood in others.
    was: State,
}

impl Op for HandOver {
    fn label(&self) -> String {
        "Hand over in a linked copy".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let had = owners(self.was.design(), self.was.companion())?;
        for (id, room) in &self.to {
            let Some(b) = w.design().parts.held(*id).and_then(|p| part_bounds(p)) else { continue };
            hand_over(&mut w, &had, before, &[*id], room, &middle_of(&b))?;
        }
        Ok(w.finish(before))
    }
}

/// Whether a room is drawn in its frame as another is in its own.
fn is_shaped_as(a: &RoomRecord, b: &RoomRecord) -> bool {
    let (x, y) = (space_corners(None, &identity(), &a.seen), space_corners(None, &identity(), &b.seen));
    x.len() == y.len() && x.iter().zip(&y).all(|(p, q)| distance(p, q) <= SAME_PLACE)
}

/// Whether a drawn room has another frame and another shape, and yet more of it is where it was than went with the frame: a hallway pulled at its start begins elsewhere,
/// and one bent up or down has its frame in the axis of the bend, with its middle where it was.
pub(super) fn is_redrawn(a: &RoomRecord, b: &RoomRecord) -> bool {
    let drawn = |r: &RoomRecord| matches!(r.seen, Space::Pieces(_) | Space::Run(_) | Space::Body(_));
    if within(&a.frame, &b.frame, 1e-9) || a.seen == b.seen || !drawn(a) || !drawn(b) {
        return false;
    }
    // Its corners, and the middles of its floor.
    let points = |frame: &Mat4, s: &Space| -> Vec<Vec3> {
        let floor: Vec<Vec3> = match s {
            Space::Run(run) => std::iter::once(run.start).chain(run.legs.iter().flat_map(|l| [leg_place(run, &l.id, 0.5).map_or(l.to, |p| col(&p.frame, 3)), l.to])).collect(),
            Space::Pieces(l) => l.iter().filter_map(|p| {
                let b = crate::vec3::box_of(&rough_outline(&p.outline).iter().map(|q| [q[0], q[1], 0.0]).collect::<Vec<Vec3>>())?;
                let m = middle_of(&b);
                Some([m[0], m[1], floor_at(&p.floor, &[m[0], m[1]])])
            }).collect(),
            _ => vec![],
        };
        space_corners(None, frame, s).into_iter().chain(floor.iter().map(|p| apply_point(frame, p))).collect()
    };
    let now = points(&b.frame, &b.seen);
    let stay = |frame: &Mat4| {
        let was = points(frame, &a.seen);
        now.iter().filter(|p| was.iter().any(|q| distance(p, q) <= 0.01)).count()
    };
    stay(&a.frame) > stay(&b.frame)
}

fn within(a: &Mat4, b: &Mat4, by: f64) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= by)
}

/// The move and turn that takes one part's points to another's, one for one; None where none does, or there are too few to tell.
fn moved_by(a: &Part, b: &Part) -> Option<Mat4> {
    let points = |p: &Part| -> Vec<Vec3> { p.meshes().flat_map(|m| m.shape.pos.view().iter().copied().collect::<Vec<_>>()).collect() };
    let (p, q) = (points(a), points(b));
    if a.ty != b.ty || p.is_empty() || p.len() != q.len() {
        return None;
    }
    let by = sub(&q[0], &p[0]);
    if p.iter().zip(&q).all(|(x, y)| distance(&sub(y, x), &by) < SAME_PLACE / 10.0) {
        // Not moved but for rounding is not moved.
        return Some(if length(&by) < 1e-9 { identity() } else { translation(&by) });
    }
    let far = |f: &dyn Fn(usize) -> f64| (0..p.len()).max_by(|i, j| f(*i).total_cmp(&f(*j))).unwrap_or(0);
    let i = far(&|i| distance(&p[i], &p[0]));
    let j = far(&|j| length(&cross(&sub(&p[i], &p[0]), &sub(&p[j], &p[0]))));
    let frame = |l: &[Vec3]| -> Option<Mat4> {
        let (u, v) = (sub(&l[i], &l[0]), sub(&l[j], &l[0]));
        let n = cross(&u, &v);
        if length(&u) < 1e-3 || length(&n) < 1e-4 {
            return None;
        }
        let (x, z) = (scale(&u, 1.0 / length(&u)), scale(&n, 1.0 / length(&n)));
        let y = cross(&z, &x);
        let o = l[0];
        Some([x[0], y[0], z[0], o[0], x[1], y[1], z[1], o[1], x[2], y[2], z[2], o[2], 0.0, 0.0, 0.0, 1.0])
    };
    let m = multiply(&frame(&q)?, &invert_affine(&frame(&p)?).ok()?);
    p.iter().zip(&q).all(|(x, y)| distance(&apply_point(&m, x), y) < SAME_PLACE).then_some(m)
}

// ------------------------------------------------------------------ joints to rooms beside a copy

/// A joint made in a copy as it is in another.
struct JointLike {
    entry: Arc<RoomsEntry>,
    like: Text,
    m: Mat4,
    rooms: Vec<(Text, Text)>,
    /// The copy's own that it takes the place of.
    instead_of: Option<Text>,
}

impl JointLike {
    fn on(&self, w: &mut Work) -> Result<(), SohError> {
        if let Some(link) = &self.instead_of {
            w.quietly(|w| remove_link(w, link))?;
        }
        let Some(l) = self.entry.links.get(&self.like) else { return Ok(()) };
        // Another copy may have brought it: two that open onto each other have it both.
        if link_frame(&self.entry, l).is_some_and(|at| is_there(&w.rooms(), l, &joint_by(&self.m, &at, &l.outline), &[])) {
            return Ok(());
        }
        let to = |k: &Text| self.rooms.iter().find(|x| x.0 == *k).map(|x| x.1.clone());
        // Where there is nothing to join, the copy goes without.
        let mut tried = w.clone();
        if joint_like(&mut tried, &self.entry, &self.like, l, &self.m, &to)?.is_some() {
            *w = tried;
        }
        Ok(())
    }
}

/// The key of a joint's fields with the place its linked copy's would give it, where it has no wall, in the frame of the copy's first room and as if no floor had been raised: so it is still known for the
/// one that follows that. It is gone once the joint is moved. A version that doesn't know it writes it back.
pub(super) const SHOULD_BE: &str = "shouldBe";

fn should_be(l: &RoomLink) -> Option<Mat4> {
    is_rigid(l.extra.as_ref()?.get(SHOULD_BE))
}

/// A change to a joint of a copy, with the copy's name and what `SHOULD_BE` keeps where it can't be.
struct SetLike {
    x: SetRoomLink,
    name: String,
    place: Mat4,
}

enum JointStep {
    Remove(Text),
    Set(SetLike),
    Make(JointLike),
}

impl JointStep {
    fn on(&self, w: &mut Work) -> Result<(), SohError> {
        match self {
            JointStep::Remove(link) => w.quietly(|w| remove_link(w, link)),
            JointStep::Set(SetLike { x, name, place }) => {
                // The room beside this copy is another one than beside the first, or stands elsewhere to it. Where that has no wall for it the joint stays where it is, joined, and gets the outline there.
                let mut tried = w.clone();
                tried.quietly(|w| x.on(w))?;
                if let (None, Some(g)) = (w.link(&x.link)?.gap, tried.link(&x.link)?.gap) {
                    let mut here = w.clone();
                    let own = SetRoomLink { link: x.link.clone(), patch: LinkPatch { outline: x.patch.outline.clone(), ..LinkPatch::default() } };
                    let is = w.link(&x.link)?;
                    let same = |o: &super::given::Outline| o.0.len() == is.outline.len() && o.0.iter().zip(&is.outline).all(|(a, b)| a.bulge == b.bulge && (0..2).all(|k| (a.at[k] - b.at[k]).abs() < 1e-6));
                    if own.patch.outline.as_ref().is_some_and(|o| !same(o)) {
                        here.quietly(|w| own.on(w))?;
                        if here.link(&x.link)?.gap.is_none() {
                            *w = here;
                        }
                    }
                    let l = w.link(&x.link)?;
                    let to = Value::List(place.iter().map(|x| Value::Num(*x)).collect());
                    w.set_link(&x.link, RoomLink { extra: with_key(l.extra.clone(), SHOULD_BE, Some(to)), ..(*l).clone() });
                    w.note(not_the_same(name, gap_words(g.why)));
                    return Ok(());
                }
                *w = tried;
                Ok(())
            }
            JointStep::Make(x) => x.on(w),
        }
    }
}

/// Changes to the joints of copies, all in one, so that what they open onto is made again once.
struct JointSteps {
    all: Vec<Arc<JointStep>>,
    /// Whether some are doors: a leaf is made to fit the walls and the floor there are, so those are made one after another.
    doors: bool,
}

impl Op for JointSteps {
    fn label(&self) -> String {
        "Change the connections of linked copies".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let each = |w: &mut Work| self.all.iter().try_for_each(|x| x.on(w));
        if self.doors { each(&mut w)? } else { w.made_once(each)? }
        Ok(w.finish(before))
    }
}

fn rim(at: &Mat4, l: &[crate::companion::Corner]) -> Vec<Vec3> {
    l.iter().map(|c| apply_point(at, &[c.at[0], c.at[1], 0.0])).collect()
}

fn one_rim(a: &[Vec3], b: &[Vec3], by: f64) -> bool {
    a.len() == b.len() && a.iter().all(|p| b.iter().any(|q| distance(p, q) <= by))
}

/// Whether a ship has a joint like `l` at a place already, but for those named in `but`.
fn is_there(e: &Arc<RoomsEntry>, l: &RoomLink, (at, outline): &(Mat4, super::given::Outline), but: &[Text]) -> bool {
    let own = rim(at, &outline.0);
    e.links.iter().any(|(k, m)| m.kind == l.kind && is_joint(m) && !but.contains(k) && link_frame(e, m).is_some_and(|at| one_rim(&own, &rim(&at, &m.outline), 0.01)))
}

fn not_the_same(name: &str, why: &str) -> String {
    format!("{name} didn't get the same connection as its linked copy: {why}.")
}

/// Has the joints beside copies that were given another shape go with their floors.
struct WithFloors {
    was: Arc<RoomsEntry>,
    rooms: Vec<Text>,
    copies: Vec<Vec<Text>>,
}

impl Op for WithFloors {
    fn label(&self) -> String {
        "Change the connections of linked copies".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        beside_copies(&mut w, &self.was, &self.rooms, &|l| self.copies.iter().any(|c| is_within(l, c)))?;
        Ok(w.finish(before))
    }
}

/// Another copy of the one whose joints are followed, with what takes a place at that one to its place at this: before the step, and after it.
struct Beside<'a> {
    rooms: &'a [Text],
    was: Mat4,
    is: Mat4,
}

/// The doors, openings and windows between a copy (`mine`: its rooms) and what is beside it that a step made, moved or took away, in the other copies too. Gives what there is to say.
fn joints_beside([before, user]: [&State; 2], mine: &[Text], others: &[Beside], now: &mut Steps) -> Vec<String> {
    let (Some(was), Some(is)) = (before.companion().rooms.clone(), user.companion().rooms.clone()) else { return vec![] };
    let e = now.state.companion().rooms.clone().unwrap_or_default();
    let beside = |l: &RoomLink, of: &[Text]| is_joint(l) && touches(l, of) && !is_within(l, of);
    // Where a joint of the first copy is in the other, but for how far up floors took it: each goes by its own.
    let own = |e: &Arc<RoomsEntry>, l: &Arc<RoomLink>| place_lifted(e, l, 0.0);
    let there = |e: &Arc<RoomsEntry>, l: &Arc<RoomLink>, over: &Mat4| own(e, l).map(|at| joint_by(over, &at, &l.outline));
    let name_of = |x: &Beside| x.rooms.first().and_then(|k| e.rooms.get(k)).map_or_else(|| "A linked copy".to_owned(), |r| r.name.to_string());
    let mut steps: Vec<(&Beside, Arc<JointStep>)> = vec![];
    let mut doors = false;
    for x in others {
        // Its counterpart, when the step began.
        let like = |l: &Arc<RoomLink>| -> Option<Text> {
            let (at, o) = there(&was, l, &x.was)?;
            let first = rim(&at, &o.0);
            let is_it = |m: &Arc<RoomLink>| m.kind == l.kind && beside(m, x.rooms) && own(&was, m).is_some_and(|at| one_rim(&first, &rim(&at, &m.outline), 0.01));
            // One that couldn't follow before is at another place, and keeps where it should be.
            let stayed = |m: &Arc<RoomLink>| m.kind == l.kind && beside(m, x.rooms) && should_be(m).zip(x.rooms.first().and_then(|k| was.rooms.get(k))).is_some_and(|(to, r)| within(&multiply(&r.frame, &to), &at, 0.01));
            was.links.iter().find(|(_, m)| is_it(m)).or_else(|| was.links.iter().find(|(_, m)| stayed(m))).map(|(k, _)| k.clone())
        };
        let mut gone: Vec<Text> = vec![];
        for (_, l) in was.links.iter().filter(|(k, l)| beside(l, mine) && is.links.get(k).is_none()) {
            // With the far room the joint went as well, and there the other copy's is about another place.
            if !rooms_of(l).iter().all(|k| is.rooms.get(k).is_some()) {
                continue;
            }
            gone.extend(like(l).filter(|k| e.links.get(k).is_some()));
        }
        gone.iter().for_each(|k| {
            // One between two copies is the counterpart of one at each of them.
            if !steps.iter().any(|(_, s)| matches!(&**s, JointStep::Remove(o) if o == k)) {
                steps.push((x, Arc::new(JointStep::Remove(k.clone()))));
            }
        });
        for (k, l) in is.links.iter().filter(|(_, l)| l.gap.is_none() && beside(l, mine)) {
            let Some(place) = there(&is, l, &x.is) else { continue };
            let old = was.links.get(k);
            // A door taken out of it, or put into it, makes another joint of it, and so does a leg that it was on and that is a room of its own now.
            let other_kind = old.is_some_and(|x| x.kind != l.kind || rooms_of(x) != rooms_of(l));
            if let Some((a, o)) = old.filter(|_| !other_kind).and_then(|o| there(&was, o, &x.was)) {
                if one_rim(&rim(&a, &o.0), &rim(&place.0, &place.1 .0), 1e-6) {
                    continue;
                }
            }
            let but: Vec<Text> = gone.iter().cloned().chain(old.filter(|_| other_kind).and_then(like)).collect();
            let counterpart = old.map(|o| like(o).and_then(|k| Some((k.clone(), e.links.get(&k)?.clone()))));
            // As far up as this copy's floors have it. A window that was moved by hand has its own place where it is now, and so has the copy's.
            let up = match (&counterpart, old) {
                (Some(Some((_, m))), Some(o)) if !other_kind => if l.kind == RoomLinkKind::Window && lifted(o).up != 0.0 && lifted(l).up == 0.0 { 0.0 } else { lifted(m).up },
                _ => lifted(l).up,
            };
            let level = place.0;
            let place = match place_lifted(&is, l, up) {
                Some(at) => joint_by(&x.is, &at, &l.outline),
                None => place,
            };
            if is_there(&e, l, &place, &but) {
                continue;
            }
            let make = |instead_of| JointStep::Make(JointLike { entry: is.clone(), like: k.clone(), m: x.is, rooms: mine.iter().cloned().zip(x.rooms.iter().cloned()).collect(), instead_of });
            let step = match counterpart {
                // It has none, or one of its own at another place.
                Some(None) => continue,
                Some(Some((link, _))) if other_kind => make(Some(link)),
                Some(Some((link, m))) => {
                    let (at, outline) = place;
                    let first = x.rooms.first().and_then(|k| e.rooms.get(k)).and_then(|r| invert_affine(&r.frame).ok());
                    let should = first.map_or(level, |to| multiply(&to, &level));
                    let turned = link_frame(&e, &m).is_some_and(|a| dot(&col(&a, 2), &col(&at, 2)) < 0.0);
                    let (at, outline) = if turned { (turned_about(&at), super::given::Outline(outline_across(&outline.0))) } else { (at, outline) };
                    let x = SetLike { x: SetRoomLink { link, patch: LinkPatch { at: Some(at), outline: Some(outline), ..LinkPatch::default() } }, name: name_of(x), place: should };
                    JointStep::Set(x)
                }
                None => make(None),
            };
            doors = doors || l.kind == RoomLinkKind::Door;
            steps.push((x, Arc::new(step)));
        }
    }
    let mut said = vec![];
    if steps.is_empty() {
        return said;
    }
    if let Ok(told) = now.told(JointSteps { all: steps.iter().map(|x| x.1.clone()).collect(), doors }) {
        return told;
    }
    // Together they can't, so each by itself, and those that can't stay as they are.
    for (x, step) in steps {
        match now.told(JointSteps { all: vec![step], doors }) {
            Ok(told) => said.extend(told),
            Err(why) => {
                said.push(not_the_same(&name_of(x), &clause(&why)));
            }
        }
    }
    said
}
