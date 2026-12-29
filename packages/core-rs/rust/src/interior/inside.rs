// SPDX-License-Identifier: MIT
//! A room inside another: the inner walked space, a hair larger, cut out of the outer one, never added as a
//! second shell, since the game's inside test then fails twice (look-ups §1.5). Also what keeps walked spaces of different downs
//! from ever sharing a place (bend 18): a weightless middle has every other room cut out of it, and so has a room that is all of the inside
//! of a hull part (`gives_way`). Of two such rooms whose parts run into each other the later one stays as far from the other as from its hull. A platform (platforms.rs) is cut out of its room
//! too, a hair smaller than its own space instead of larger, so that people step across.
//!
//! **How it is cut.** The inner shell is grown by moving each corner until every flat side that meets there has gone out by its
//! amount, so walls stay parallel to where they were. Grown, it also sticks out through a floor both rooms stand on, and no two faces
//! lie on each other. **A side where people can step across** goes in instead, by less than two spaces may share (`open_sides`): a gap stops every step that ends in it. That gap is all that holds
//! people at a wall the inner room draws, so it stays there. A room cut out before this was so has no mark (`meets_outer`), and its gap stays until somebody cuts it out or fits it again. The solids are then cut by build/hull/boolean.rs, which refuses near touches: another size is tried then. One
//! that touches nothing is wholly inside, a hollow and right for a walked space, or wholly outside.

use super::costs::PATCH_OVERLAP_FT;
use super::extent::{is_filled, meets, refuse, walked_bounds, walked_space};
use super::filled::{corner_move, filled, refusal_to_make, NoSpace, PERSON_FT};
use super::fit::fit_of;
use super::given::RoomRef;
use super::kept::{Print, PrintKept};
use super::make::{called, down_is_straight, marked, remake, Remake};
use super::platforms::{check_host, cut_by, host_of, place_of, platform_of, platforms_in, space_of, LESS_FT};
use super::shape::{long, pieces_of, shells_held, walked_record, Shell, Shells};
use super::split::bodies;
use super::steps::{flight_hole, flights_in};
use super::theirs::users_walked;
use super::trim::walked_in_hull;
use super::slabs::{slab_between, walked_now, Walk, SHARED_FT};
use super::solid::{Build, Flat, Solid};
use super::surfaces::{cut_flat, plain_surfaces, Surfaces};
use super::work::Work;
use crate::build::path_frames::col;
use crate::build::hull::boolean::{boolean_faces, boolean_faces_unless_thin, BooleanMode, BooleanOptions};
use crate::build::hull::contacts::contacts;
use crate::build::rooms::list_mesh;
use crate::build::shapes::reverse_facing;
use crate::companion::{Companion, OwnedJob, RoomRecord, RoomsEntry, Space, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::geometry::rasterise::{mesh_tris, tri_normal};
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::{apply_vector, invert_affine, multiply};
use crate::model::transform::transform_faces;
use crate::planned::Makers;
use crate::vec3::{add, box_of, dot, sub, Vec3};
use std::collections::HashSet;
use std::sync::Arc;

/// How much larger than the inner space the hole is, and what is tried when a cut that large would leave two faces a hair apart.
pub(super) const HOLES_FT: [f64; TRIES] = [0.1, 0.13, 0.08, 0.17];
pub(super) const TRIES: usize = 4;
const WHAT: &str = "can't cut the room out";

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("keepInside", |a, _| Ok(Arc::new(KeepInside { inner: a.typed(0, "keepInside: inner")?, outer: a.typed_or_none(1, "keepInside: outer")? })));
}

/// Cuts one room out of another and keeps the cut as either moves. No outer room: the hole it was in closes.
#[derive(Clone)]
pub struct KeepInside {
    pub inner: RoomRef,
    pub outer: Option<RoomRef>,
}

impl Op for KeepInside {
    fn label(&self) -> String {
        if self.outer.is_some() { "Keep a room inside another" } else { "Take a room out of another" }.to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let inner = w.key(&self.inner)?;
        let mut outer = self.outer.as_ref().map(|o| w.key(o)).transpose()?;
        let e = w.rooms();
        let platform = platform_of(&*w.room(&inner)?).is_some();
        if platform {
            // On another platform it stands in that one's room.
            outer = outer.map(|o| host_of(&e, &o).unwrap_or(o));
            let Some(o) = &outer else { return refuse(format!("{} is a platform, and a platform stands in a room", w.room(&inner)?.name)) };
            check_host(&*w.room(o)?)?;
            if !users_walked(&w, o)?.is_empty() {
                return refuse(format!("where people walk in {} is a part of your own, and a platform has to be cut out of it. Let Drydock keep that part first, by Reset Manual Edit", w.room(o)?.name));
            }
        }
        let round: Vec<Text> = e.rooms.iter().filter(|(_, r)| r.inside.contains(&inner)).map(|(k, _)| k.clone()).collect();
        // One cut out before its open sides met the other room has them cut again.
        if round.iter().eq(outer.iter()) && (outer.is_none() || platform || meets_outer(&*w.room(&inner)?)) {
            return Ok(Made::unchanged(before));
        }
        let name = w.room(&inner)?.name.clone();
        if let Some(o) = &outer {
            if *o == inner {
                return refuse(format!("{name} can't stand inside itself"));
            }
            if rooms_within(&e, &inner).contains(o) {
                return refuse(format!("{} stands inside {name}, so {name} can't stand inside it", w.room(o)?.name));
            }
        }
        if !platform {
            let r = w.room(&inner)?;
            w.set_room(&inner, RoomRecord { extra: marked(r.extra.clone(), MEETS_OUTER, outer.is_some()), ..(*r).clone() });
        }
        let mut rooms = vec![inner.clone()];
        for k in round.iter().filter(|k| Some(*k) != outer.as_ref()) {
            let r = w.room(k)?;
            w.set_room(k, RoomRecord { inside: r.inside.iter().filter(|x| **x != inner).cloned().collect(), ..(*r).clone() });
            rooms.push(k.clone());
        }
        if let Some(o) = &outer {
            let r = w.room(o)?;
            if !r.inside.contains(&inner) {
                w.set_room(o, RoomRecord { inside: r.inside.iter().chain([&inner]).cloned().collect(), ..(*r).clone() });
            }
            rooms.push(o.clone());
        }
        // A room round the outer one is cut by everything in it.
        let e = w.rooms();
        let further: Vec<Text> = e.rooms.iter().filter(|(k, _)| !rooms.contains(k) && rooms_within(&e, k).iter().any(|x| rooms.contains(x))).map(|(k, _)| k.clone()).collect();
        rooms.extend(further);
        remake(&mut w, &Remake { rooms, ..Remake::default() })?;
        if let Some(o) = &outer {
            if let (Some(a), Some(b)) = (walk_of(&w, &inner)?, walk_of(&w, o)?) {
                if !share(&a, &b)? {
                    let r = w.room(o)?;
                    w.note(format!("{name} doesn't reach into {} where it stands now, so nothing is cut out yet. Once it does, the cut is made.", r.name));
                }
            }
        }
        Ok(w.finish(before))
    }
}

/// The key of a room's record that says it is cut out of the room round it side by side (`open_sides`).
const MEETS_OUTER: &str = "meetsOuter";

/// Whether people can step from a room into the one it is cut out of. Not at a wall it draws.
pub fn meets_outer(r: &RoomRecord) -> bool {
    r.extra.as_ref().is_some_and(|x| x.get(MEETS_OUTER).is_some())
}

/// Marks a room, and those inside it, as cut out side by side from now on: of a pair either may be the one that is fitted again.
pub(super) fn meet_again(w: &mut Work, key: &Text) -> Result<(), SohError> {
    let e = w.rooms();
    let inner = |k: &Text| e.rooms.iter().any(|(_, o)| o.inside.contains(k));
    let own = e.rooms.get(key).into_iter().flat_map(|r| &r.inside);
    for k in own.chain([key]).filter(|k| inner(k) && host_of(&e, k).is_none()) {
        if let Some(r) = e.rooms.get(k).filter(|r| !meets_outer(r)) {
            w.set_room(k, RoomRecord { extra: marked(r.extra.clone(), MEETS_OUTER, true), ..(**r).clone() });
        }
    }
    Ok(())
}

/// Every room that stands in this one, or in one that does, the nearest first.
pub(super) fn rooms_within(e: &RoomsEntry, key: &Text) -> Vec<Text> {
    let mut out: Vec<Text> = vec![];
    let mut at = Some(key.clone());
    let mut i = 0;
    while let Some(k) = at {
        for x in e.rooms.get(&k).iter().flat_map(|r| &r.inside) {
            if x != key && !out.contains(x) && e.rooms.get(x).is_some() {
                out.push(x.clone());
            }
        }
        at = out.get(i).cloned();
        i += 1;
    }
    out
}

// ------------------------------------------------------------------ the cut

/// What is cut out of a room's space: each kind meets it in its own way.
#[derive(Clone, PartialEq, Debug)]
pub(super) enum Cutter {
    /// A room that stands in it.
    Room(Text),
    /// A platform: its column, a hair smaller than its own space where people step across, and as deep as its slab.
    Platform(Text),
    /// The steps up to a platform or down from one, by their link.
    Flight(Text),
}

/// What is left of some shells, and sentences for the answer.
#[derive(Default)]
pub struct CutOut {
    pub shells: Vec<Shell>,
    pub notes: Vec<String>,
}

/// One thing to cut out, in the frame of the room it is cut out of.
struct Cut {
    name: String,
    /// The space that is there, to tell whether the two share a place at all.
    space: Arc<Mesh>,
    place: Place,
}

/// The place a thing takes in the space it is cut out of.
pub(super) enum Place {
    /// A closed one, a little other at each of the `TRIES`: what is tried when a cut would leave two faces a hair apart. None where there is no such place.
    Solid(Box<dyn Fn(usize) -> Option<Arc<Mesh>>>),
    /// All between two heights along a direction, which cuts the space through.
    Layer { up: Vec3, from: f64, to: f64 },
}

/// Everything that is cut out of a room's space whatever its down: the platforms in it with their flights, the rooms inside it (`rooms_within`), and for one that gives way every other room
/// that reaches into it. Out of a platform's the platforms it is `cut_by`.
pub(super) fn cutters_of(w: &Work, key: &Text) -> Result<Vec<Cutter>, SohError> {
    let e = w.rooms();
    let mut out: Vec<Cutter> = platforms_in(&e, key).into_iter().chain(cut_by(w, key)?).map(Cutter::Platform).collect();
    out.extend(flights_in(w, key)?.into_iter().map(Cutter::Flight));
    // A platform of a room in this one lies in that room.
    out.extend(rooms_within(&e, key).into_iter().filter(|k| host_of(&e, k).is_none()).map(Cutter::Room));
    if gives_way(&e, key) {
        out.extend(in_the_middle_of(w, key)?.into_iter().map(Cutter::Room));
    }
    Ok(out)
}

/// `shells`: the space they are cut out of.
fn cuts_of(w: &Work, key: &Text, shells: &[Shell], cutters: &[Cutter]) -> Result<Vec<Cut>, SohError> {
    let (e, own) = (w.rooms(), w.room(key)?);
    let to_own = invert_affine(&own.frame)?;
    // A platform stays as far from things as its room does.
    let round = host_of(&e, key).and_then(|h| e.rooms.get(&h)).unwrap_or(&own);
    let mut out: Vec<Cut> = vec![];
    let platform = host_of(&e, key).is_some().then_some(&own.frame);
    let mut taken: Vec<Solid> = vec![];
    let mut outer: Option<Vec<Solid>> = None;
    for c in cutters {
        let k = match c {
            Cutter::Room(k) | Cutter::Platform(k) => k,
            Cutter::Flight(k) => {
                let holes = FLIGHTS_LESS_FT.iter().map(|less| flight_hole(w, k, key, *less)).collect::<Result<Vec<_>, _>>()?;
                if let Some(space) = holes[0].clone() {
                    out.push(Cut { name: "the steps to a platform".to_owned(), space, place: Place::Solid(Box::new(move |i| holes[i].clone())) });
                }
                continue;
            }
        };
        let r = w.room(k)?;
        if matches!(c, Cutter::Platform(_)) {
            if let Some((space, place)) = place_of(w, k, &to_own, platform)? {
                if let Place::Solid(hole) = &place {
                    taken.extend(hole(0).map(|h| Solid::of_mesh(&h)));
                }
                out.push(Cut { name: r.name.to_string(), space, place });
                continue;
            }
        }
        let to = multiply(&to_own, &r.frame);
        let sizes = match walked_space(round) {
            Some(Space::Filled { inset_ft, .. }) if is_filled(&r) => apart_by(*inset_ft),
            _ => HOLES_FT,
        };
        for m in shells_now(w, k)? {
            let m = transform_faces(&m, &to)?;
            // One that stands wholly in a room or on a platform cut out already takes nothing more.
            if taken.iter().any(|h| m.shape.pos.view().iter().all(|p| h.holds(p))) {
                continue;
            }
            let mut open = HashSet::new();
            if (meets_outer(&r) || gives_way(&e, key)) && !is_filled(&r) {
                let outer = outer.get_or_insert_with(|| shells.iter().map(|s| Solid::of_mesh(&s.faces)).collect());
                open = open_sides(&r, &m, &apply_vector(&to, &[0.0, 0.0, 1.0]), outer)?;
            }
            let of = m.clone();
            let hole = move |i: usize| grown(&of, &|f| if open.contains(&f.of) { -LESS_FT[i] } else { sizes[i] }).ok();
            taken.extend(hole(0).map(|h| Solid::of_mesh(&h)));
            out.push(Cut { name: r.name.to_string(), space: m, place: Place::Solid(Box::new(hole)) });
        }
    }
    Ok(out)
}

/// How much smaller than a flight's space its place in the room is, at each of the `TRIES`.
const FLIGHTS_LESS_FT: [f64; TRIES] = [PATCH_OVERLAP_FT, 0.07, 0.04, 0.1];
/// How far past a side of a room the space round it is looked for.
const BEYOND_FT: f64 = 0.3;

/// The flat sides of a room's space, by their numbers in the solid `grown` moves, where people can step into the space round it: it draws nothing there, and that space goes on behind them.
/// Never its floors, or a film of the other space would lie on them. None where a side doesn't say what is a wall: under a down that turns, and for a room that is a model.
/// `m`, `up` and `outer` in one frame.
fn open_sides(r: &RoomRecord, m: &Arc<Mesh>, up: &Vec3, outer: &[Solid]) -> Result<HashSet<u32>, SohError> {
    /// A side that leans more than this off upright is a floor or a ceiling.
    const LEANS: f64 = 0.5;
    if !down_is_straight(r) || !matches!(r.seen, Space::Pieces(_) | Space::Run(_) | Space::Body(_)) {
        return Ok(HashSet::new());
    }
    let s = Solid::of_mesh(m).tidy()?;
    let stands_open = |f: &&Flat| {
        let lies = dot(&f.n, up);
        let drawn = if lies > LEANS { r.surfaces.ceiling } else { r.surfaces.walls };
        lies > -LEANS && !drawn && outer.iter().any(|o| o.holds(&s.middle_of(f, BEYOND_FT)))
    };
    Ok(s.faces.iter().filter(stands_open).map(|f| f.of).collect())
}

/// How much larger than an earlier room's space its place in a later one is, both being of hull parts: the hull between them is as thick as the later one stays from its own hull.
fn apart_by(inset_ft: f64) -> [f64; TRIES] {
    [0.0, 0.03, 0.07, -0.02].map(|x| (inset_ft + x).max(0.0))
}

/// Shells of a room, in its frame, with other things cut out. A shell cut in two keeps its key for the larger part. A hollow is right for a walked space.
pub(super) fn without(w: &Work, key: &Text, shells: Vec<Shell>, cutters: &[Cutter]) -> Result<CutOut, SohError> {
    let own = w.room(key)?;
    let cuts = cuts_of(w, key, &shells, cutters)?;
    let mut out = CutOut::default();
    for s in shells {
        let mut left = vec![s.faces.clone()];
        for c in &cuts {
            let mut next = vec![];
            for m in left {
                match cut_out(&m, c)? {
                    Some(l) => next.extend(l),
                    None => {
                        let name = &c.name;
                        let text = format!("Drydock couldn't cut {name} out of {}, so both are walked where they overlap. Move {name} a little and it is tried again.", own.name);
                        if !out.notes.contains(&text) {
                            out.notes.push(text);
                        }
                        next.push(m);
                    }
                }
            }
            left = next;
        }
        for (i, faces) in left.into_iter().enumerate() {
            out.shells.push(Shell { key: if i == 0 { s.key.clone() } else { format!("{} cut {}", s.key, i + 1) }, faces });
        }
    }
    if out.shells.is_empty() && !cuts.is_empty() && cutters.iter().any(|c| matches!(c, Cutter::Room(_))) {
        out.notes.push(format!("The rooms inside {} fill all of it, so nobody can walk in {} itself.", own.name, own.name));
    }
    Ok(out)
}

/// Whether every other room that reaches into this one's space is cut out of it, without being told so: a room that is all of the inside of a hull part, and a platform, which has its room's
/// space. The weightless middle of a turned space gives way too, but that is one part of its room (`has_middle`).
pub(super) fn gives_way(e: &RoomsEntry, key: &Text) -> bool {
    e.rooms.get(key).is_some_and(|r| is_filled(r)) || host_of(e, key).is_some()
}

/// The number in a room's key: of two the one made later has the larger.
pub(super) fn made_as(key: &Text) -> f64 {
    key.to_string().rsplit('-').next().and_then(|n| n.parse().ok()).unwrap_or(f64::INFINITY)
}

/// The rooms that have to be cut out of a weightless middle of this one, or of all of one that gives way (`gives_way`): every room whose walked space reaches
/// into it, but for those it is cut round anyway, those it stands in itself, and platforms, which lie in their rooms. Of two rooms with such a middle the smaller keeps its own, and of two of hull parts
/// the one made first; a platform does as its room.
pub fn in_the_middle_of(w: &Work, key: &Text) -> Result<Vec<Text>, SohError> {
    let (e, r) = (w.rooms(), w.room(key)?);
    let Some(own) = walk_of(w, key)? else { return Ok(vec![]) };
    let mine = rooms_within(&e, key);
    let of = host_of(&e, key).unwrap_or_else(|| key.clone());
    let is_filled_room = e.rooms.get(&of).is_some_and(|r| is_filled(r));
    let size = |x: &Walk| (0..3).map(|k| x.bounds.max[k] - x.bounds.min[k]).product::<f64>();
    let mut out = vec![];
    for (k, o) in e.rooms.iter().filter(|(k, _)| *k != key && !mine.contains(k)) {
        if !walked_bounds(Some(w.design()), o).is_some_and(|b| meets(&b, &own.bounds)) || host_of(&e, k).is_some() || rooms_within(&e, k).contains(key) {
            continue;
        }
        // One of a hull part gives way to every other room, and to another of its kind that was there before it.
        if is_filled(o) && !(is_filled_room && made_as(k) < made_as(&of)) {
            continue;
        }
        let Some(walk) = walk_of(w, k)? else { continue };
        let larger = || (size(&walk), k.to_string()) > (size(&own), key.to_string());
        if !is_filled_room && has_middle(o) && has_middle(&r) && larger() {
            continue;
        }
        if share(&own, &walk)? {
            out.push(k.clone());
        }
    }
    Ok(out)
}

/// Whether a turned down leaves this room a weightless middle.
pub(super) fn has_middle(r: &RoomRecord) -> bool {
    r.gravity.iter().any(|g| g.on && g.weightless) && !down_is_straight(r)
}

fn share(a: &Walk, b: &Walk) -> Result<bool, SohError> {
    Ok(slab_between(a, b, 0.0)?.is_some_and(|s| s.ft < -SHARED_FT))
}

/// The walked spaces, in the ship, of the rooms inside this one, as they are cut out of it.
pub(super) fn cut_from(d: &Arc<Design>, c: &Arc<Companion>, key: &Text) -> Result<Vec<Arc<Mesh>>, SohError> {
    let w = Work::reading(&State::new(d.clone(), c.clone()))?;
    let mut out = vec![];
    for k in rooms_within(&w.rooms(), key) {
        let frame = w.room(&k)?.frame;
        for m in shells_now(&w, &k)? {
            out.push(transform_faces(&m, &frame)?);
        }
    }
    Ok(out)
}

/// The farthest a cut's side is from the room it was made for.
pub(super) const CUT_OFF_FT: f64 = 0.2;

/// Whether a `Space::Filled` room has any hand-edited or detached `OwnedJob::Walked` part (`Custom`).
pub(super) fn has_custom_walked(w: &Work, key: &Text, r: &RoomRecord) -> Result<bool, SohError> {
    if !matches!(walked_space(r), Some(Space::Filled { .. })) {
        return Ok(false);
    }
    if r.parts.iter().any(|p| p.job == OwnedJob::Walked && p.users) {
        return Ok(true);
    }
    if !r.parts.iter().any(|p| p.job == OwnedJob::Walked) {
        return Ok(false);
    }
    let key_str = key.to_string();
    let states = crate::build::room_owned::owned_states(w.design(), w.companion(), &key_str)?;
    Ok(states.iter().any(|s| s.job == OwnedJob::Walked && s.state == crate::build::room_owned::OwnedState::Edited))
}

/// A room's space before anything is cut out of it or into patches, in its frame, its tops held down to `held`; a platform's as far as its room goes. The inner Err is the reason, in words, why its hull parts give it none
/// any more: such a room keeps the parts it has.
pub(super) fn whole_space(w: &Work, key: &Text, r: &Arc<RoomRecord>, held: Option<f64>) -> Result<Result<Shells, String>, SohError> {
    if let Some(l) = space_of(w, key)? {
        let name = pieces_of(&r.seen).first().map_or_else(|| "p1".to_owned(), |p| p.id.to_string());
        let key = |i: usize| if i == 0 { name.clone() } else { format!("{name} more {}", i + 1) };
        return Ok(Ok(Shells { shells: l.into_iter().enumerate().map(|(i, faces)| Shell { key: key(i), faces }).collect(), notes: vec![] }));
    }
    if has_custom_walked(w, key, r)? {
        let custom = parts_now(w, r)?;
        if !custom.is_empty() {
            let shells = custom.into_iter().enumerate().map(|(i, faces)| Shell { key: format!("custom {}", i + 1), faces }).collect();
            return Ok(Ok(Shells { shells, notes: vec![] }));
        }
    }
    let Shells { mut shells, notes } = shells_held(&walked_record(w.companion(), key, r)?, held)?;
    match walked_space(r) {
        Some(Space::Fit { of, options, .. }) if down_is_straight(r) => shells = fit_of(w.design(), of, &r.frame, options, &mut |_, _| true)?.shells.clone(),
        Some(Space::Filled { of, inset_ft }) => match filled(w, r)? {
            Ok(f) => shells = f.shells.clone(),
            Err(why) => return Ok(Err(no_space(w, &why, of.first().copied(), *inset_ft))),
        },
        _ => {}
    }
    Ok(walked_in_hull(w, r, shells)?.map(|shells| Shells { shells, notes }))
}

/// Why a hull part gives a room no space, in words. Where people would have room if they were let nearer to the hull, how near.
fn no_space(w: &Work, why: &NoSpace, part: Option<PartId>, inset_ft: f64) -> String {
    let name = part.map_or_else(|| "the hull part".to_owned(), |id| called(w, id));
    if let NoSpace::Narrow { wide_ft } = why {
        // Down to the hundredth, so that the number does.
        let most = ((wide_ft / 2.0 - PERSON_FT * super::players::size(w.companion())) * 100.0 - 1e-6).floor() / 100.0;
        if most >= 0.0 && inset_ft > most {
            return format!("nobody has room in {name} at {} from the hull: {} is the most there", long(inset_ft), long(most));
        }
    }
    refusal_to_make(why, &name)
}

/// The space people walk in, before anything is cut out of it or into patches, in the room's frame: from the record where it says, else
/// from the parts there are.
pub(super) fn shells_now(w: &Work, key: &Text) -> Result<Vec<Arc<Mesh>>, SohError> {
    let r = w.room(key)?;
    if has_custom_walked(w, key, &r)? {
        let custom = parts_now(w, &r)?;
        if !custom.is_empty() {
            return Ok(custom);
        }
    }
    let told = match walked_space(&r) {
        None => return Ok(vec![]),
        Some(Space::Pieces(_) | Space::Run(_) | Space::Filled { .. }) => true,
        Some(Space::Fit { .. }) => down_is_straight(&r),
        Some(_) => false,
    };
    if told {
        if let Ok(s) = whole_space(w, key, &r, None)? {
            return Ok(s.shells.into_iter().map(|s| s.faces).collect());
        }
    }
    parts_now(w, &r)
}

/// The walked parts a room has, in its frame.
fn parts_now(w: &Work, r: &RoomRecord) -> Result<Vec<Arc<Mesh>>, SohError> {
    let to = invert_affine(&r.frame)?;
    walked_now(w.design(), r).iter().filter_map(|id| list_mesh(w.design().parts.held(*id)?)).map(|m| transform_faces(m, &to)).collect()
}

fn walk_of(w: &Work, key: &Text) -> Result<Option<Walk>, SohError> {
    let r = w.room(key)?;
    let shells = shells_now(w, key)?.iter().map(|m| transform_faces(m, &r.frame)).collect::<Result<Vec<_>, _>>()?;
    Ok(Walk::new(shells, col(&r.frame, 2)))
}

/// A closed shell with every flat side moved out by what `by` gives for it, in feet; in where that is under 0. A corner goes to where its sides meet then: the least move x with
/// n·x = by(n) for each different side n, exact where three meet, the nearest to it where more do. Moved in so far that it folds through itself, a shell still comes out facing the
/// right way (`Build::done`): what moves one in has to look.
pub(super) fn grown(m: &Arc<Mesh>, by: &dyn Fn(&Flat) -> f64) -> Result<Arc<Mesh>, SohError> {
    let s = Solid::of_mesh(m).tidy()?;
    let mut sides: Vec<Vec<(Vec3, f64)>> = vec![vec![]; s.at.len()];
    for f in &s.faces {
        let by_ft = by(f);
        for i in &f.ring {
            let l = &mut sides[*i as usize];
            if !l.iter().any(|(n, _)| dot(n, &f.n) > 1.0 - 1e-9) {
                l.push((f.n, by_ft));
            }
        }
    }
    let at: Vec<Vec3> = s.at.iter().zip(&sides).map(|(p, l)| add(p, &corner_move(l))).collect();
    let mut b = Build::default();
    for f in &s.faces {
        let q: Vec<Vec3> = f.ring.iter().map(|i| at[*i as usize]).collect();
        match &q[..] {
            [p, q, r, s] => b.add_bent(&[*p, *q, *r, *s]),
            l => (1..l.len() - 1).for_each(|k| b.add(&[l[0], l[k], l[k + 1]])),
        }
    }
    b.done().mesh("the hole for the inner room")
}

/// What is left of a closed solid after a place is cut out of it, the largest part first. None when it can't be cut.
fn cut_out(m: &Arc<Mesh>, cut: &Cut) -> Result<Option<Vec<Arc<Mesh>>>, SohError> {
    // A room that gives way is cut again whenever a room near it changes, and most often by the same things.
    static LEFT: PrintKept<Option<Vec<Arc<Mesh>>>> = PrintKept::new(1024);
    let hole = match &cut.place {
        Place::Solid(hole) => hole,
        Place::Layer { up, from, to } => return layer_out(m, up, *from, *to).map(Some),
    };
    let Some(first) = hole(0) else { return cut_anew(m, cut, hole) };
    let mut print = Print::new();
    for x in [m, &first] {
        print.put(f64::from(x.faces()));
        x.shape.pos.view().iter().for_each(|p| print.near(p));
    }
    LEFT.get_or(print.0, || cut_anew(m, cut, hole))
}

/// What is left of a closed solid without all of it between two heights along a direction.
fn layer_out(m: &Arc<Mesh>, up: &Vec3, from: f64, to: f64) -> Result<Vec<Arc<Mesh>>, SohError> {
    let s = Solid::of_mesh(m);
    let mut left = vec![];
    for (n, d) in [(*up, from), (up.map(|x| -x), -to)] {
        left.extend(bodies(&s.clip(&n, d)?));
    }
    left.sort_by(|a, b| b.volume().total_cmp(&a.volume()));
    meshes(&left)
}

fn cut_anew(m: &Arc<Mesh>, cut: &Cut, hole: &dyn Fn(usize) -> Option<Arc<Mesh>>) -> Result<Option<Vec<Arc<Mesh>>>, SohError> {
    let holes: Vec<Arc<Mesh>> = (0..TRIES).filter_map(hole).collect();
    let o = BooleanOptions { new_faces: None, what: Some(WHAT.to_owned()) };
    let all = |faces: &Arc<Mesh>| meshes(&bodies(&Solid::of_mesh(faces))).ok();
    for hole in &holes {
        let (Some(a), Some(b)) = (box_of(m.shape.pos.view().iter()), box_of(hole.shape.pos.view().iter())) else { return Ok(Some(vec![m.clone()])) };
        if !meets(&a, &b) {
            return Ok(Some(vec![m.clone()]));
        }
        let Ok(c) = contacts(m, hole, WHAT) else { continue };
        if c.segs.is_empty() && c.coplanar.is_empty() {
            let (a, b) = (Solid::of_mesh(m), Solid::of_mesh(hole));
            let within = |out: &Solid, inner: &Solid| inner.corners().next().is_some_and(|p| out.holds(p));
            return Ok(Some(if within(&a, &b) {
                vec![together([m, &reverse_facing(hole)])]
            } else if within(&b, &a) {
                vec![]
            } else {
                vec![m.clone()]
            }));
        }
        if let Some(l) = boolean_faces_unless_thin(m, hole, BooleanMode::Difference, &o).ok().and_then(|r| all(&r.faces)) {
            return Ok(Some(l));
        }
    }
    // Any cut is better than none: with thin faces along it, which each flat area loses again, or a hair beside its place.
    for hole in &holes {
        if let Some(l) = boolean_faces(m, hole, BooleanMode::Difference, &o).ok().and_then(|r| all(&r.faces)) {
            return Ok(Some(l));
        }
    }
    // Two spaces that only touch are no trouble, and the solids' cut refuses to take nothing away.
    let walk = |m: &Arc<Mesh>| Walk::new(vec![m.clone()], [0.0, 0.0, 1.0]);
    let apart = match (walk(m), walk(&cut.space)) {
        (Some(a), Some(b)) => !share(&a, &b)?,
        _ => true,
    };
    Ok(apart.then(|| vec![m.clone()]))
}

fn together<'a>(all: impl IntoIterator<Item = &'a Arc<Mesh>>) -> Arc<Mesh> {
    let mut b = MeshBuilder::new(0, 0);
    for m in all {
        b.copy_faces(m, 0..m.faces());
    }
    b.finish(None)
}

/// Separate spaces as faces, their flat areas joined again.
fn meshes(l: &[Solid]) -> Result<Vec<Arc<Mesh>>, SohError> {
    l.iter().map(|s| s.mesh("the walkable space round what is inside")).collect()
}

// ------------------------------------------------------------------ what is seen

/// A room's plain surfaces without what a room inside it draws in the same plane, facing the same way: two floors in one place flicker.
pub fn seen_round_inner(w: &Work, key: &Text, s: &Surfaces) -> Result<Surfaces, SohError> {
    let to_own = invert_affine(&w.room(key)?.frame)?;
    let mut tris: Vec<(Vec3, [Vec3; 3])> = vec![];
    for k in rooms_within(&w.rooms(), key) {
        let r = w.room(&k)?;
        let inner = plain_surfaces(&r)?;
        let m = transform_faces(&inner.faces, &multiply(&to_own, &r.frame))?;
        if !inner.of.is_empty() {
            tris.extend(mesh_tris(&m).map(|t| (tri_normal(&t), t)));
        }
    }
    if tris.is_empty() {
        return Ok(s.clone());
    }
    let cuts = |f: &super::surfaces::Flat| {
        let on = tris.iter().filter(|(n, t)| dot(n, &f.n) > 1.0 - 1e-6 && t.iter().all(|p| dot(&sub(p, &f.o), &f.n).abs() < 0.005));
        on.map(|(_, t)| t.iter().map(|p| f.flat(p)).collect()).collect()
    };
    cut_flat(s, &cuts, &|_, over| over.is_empty())
}
