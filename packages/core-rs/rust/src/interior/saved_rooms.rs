// SPDX-License-Identifier: MIT
//! Saved rooms: what a room of a prop library is, taken out of its records, and put into a ship as rooms of its own
//!.
//!
//! **The library keeps the room itself,** as any other recorded room, and the prop only names it (companion/types.rs `PropRoom`). So a wall
//! moved in the library is a change of the prop, with nothing saved a second time that could be out of date. A design that places it keeps
//! the records as it last read them (`CachedRoom`), which is what a copy is compared with.
//!
//! **Hidden parts aren't copied.** The records go into the ship, and `make::remake` makes the parts where the copy stands, cut to its hull
//! and its neighbors. What the records alone don't give again goes along (`Rooms.hidden`): painted walls, faces the user made, the
//! barriers of solid objects. A hidden part the user had changed is a part like any other, and stays theirs.
//!
//! **A copy follows field by field.** What of a copy is as it was last read takes the library's change; what the user changed here stays
//! (`bring_rooms`). Nothing marks a copy as changed: it is compared, so no edit of a room can forget to say so.
//!
//! **A fix of a Dim room's light** (dim_fixes.rs) goes along described, and is made anew where the copy stands. It is no change of the user's
//! light: a copy that has one more or less than its library is still as the library has it. The glass of a window between two of the rooms goes
//! along hidden when it has a fix, which is about that very part.
//!
//! **A copy is tied to its rooms,** never to its furniture: it stands where its first room does (`frame_here`), and what is new in the
//! library or brought back goes in by that, rooms and furniture alike. A piece of furniture has a place of its own beside it, so moving,
//! stretching or arranging one is about that piece alone. The library's frame is its first room's as well; where that becomes another room,
//! the pieces' places are carried over to it (`frame_moved`).
//!
//! **What Drydock keeps for a room is part of the room:** walls, joints' parts and what stops people. An update brings the library's change of
//! what stops people (`bring_stops`), and a revert gives back all that isn't as the library has it (`strayed`, `hand_back`).
//!
//! **A copy has every name for itself,** or the game would take two lights of one name for one, and dark in one copy would be dark in all. What
//! is new in the library gets a name of the copy's own as the rest did when it was placed (`names_now`).
//!
//! **Light baked into a copy is no paint** (room_light.rs): walls are compared without it, and the library's paint comes under it.
//!
//! Prior art: Unity's prefab overrides, told by comparing with the source; Blender's library overrides and their resync; Revit's groups,
//! whose copies leave out what is hosted outside the group and say so.

use super::dim_fixes::{lifted, merged_fixes, put_on, Lifted};
use super::aboard::aboard_shell;
use super::contents::owners;
use super::keep::{made_of, with_made, CutMade, Held, LinkMade};
use super::lifts::put_part;
use super::links::{change_made, heal_cuts, parts_from, remove_link};
use super::make::{remake_beside, say_kept, some_faces, surfaces_wanted, Remake};
use super::room_light::{also_dimmed, baked_in, baked_of, unlit_parts};
use super::platforms::{apart_from_room, held_edges, host_of, light_follows, platform_of, say_nowhere, to_their_rooms, with_held_edges, with_platform};
use super::rename::{written_as, TAKEN_GROUPS};
use super::save_room::users_of;
use super::shape::listed;
use super::solids::{keep_solid, solidity_in, solidity_of, Solidity};
use super::theirs::is_theirs;
use super::work::Work;
use crate::build::kit::{list_carried, used_slots, NewIds, SlotWords};
use crate::build::pictures::{bring, cached_slots, carry as carry_in, Incoming, Shown};
use crate::build::place_props::{cached_palette, same_values, text_of};
use crate::build::prop_overrides::{record_from, with_faces};
use crate::build::room_owned::{held_surfaces, laid_of, owner_of, put_with_looks, room_parts, states_of, HeldSurface, Laid, OwnedState, Owner};
use crate::build::rooms::{group_text, settings};
use crate::companion::doors::with_door_record;
use crate::companion::placed_props::{cache_part, cached_parts_of, link_value, part_of_cache, placed_props_of, room_value};
use crate::companion::rooms::{rooms_by, side_in_mirror, with_new_link, with_new_room};
use crate::companion::{
    BakedLight, Belongs, CachedProp, CachedRoom, Companion, Dimmed, Gap, GapReason, LightArea, LightFixKind, LinkEnd, OwnedJob, OwnedPart, PlacedPart, PlacedProp, PlacedProps, PlacedRoom, Rec, RoomLink, RoomLinkKind, RoomRecord, RoomsEntry, Space, StationSet, Text,
    Walked,
};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::header::{Slot, PALETTE_SIZE};
use crate::format::part_types::{DOOR, HULL, LIFT, ROOM, ROOM_VOID};
use crate::format::parts::{Part, PartBody, PartHeader, PartId, PartList};
use crate::js::json::Map;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::change::ChangeEvent;
use crate::model::commands::{copy_part_as, replace_parts, set_part_settings};
use crate::model::mat4::{apply_point, determinant3, identity, invert_affine, multiply, Mat4};
use crate::model::settings::{setting_of, SettingValue};
use crate::model::state_parts::{decode_lift, encode_lift, LiftBody, LiftStop};
use crate::model::transform::transform_faces;
use crate::vec3::{cross, dot, sub, Vec3};
use crate::wire::Value;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

/// Rooms with the joints between them, the first the one they are placed by, and the parts that go along with the records.
#[derive(Clone, Default)]
pub struct Rooms {
    pub rooms: Rec<Arc<RoomRecord>>,
    pub links: Rec<Arc<RoomLink>>,
    pub shared: Vec<Text>,
    pub hidden: Vec<Arc<Part>>,
    /// The rooms that a bake of their light dimmed, by their keys, with the light each had.
    pub dimmed: Vec<Dimmed>,
}

/// A part's number where the records come from, to the one it has where they go; None for a part that doesn't go along.
type To<'a> = &'a dyn Fn(PartId) -> Option<PartId>;

const WHAT: &str = "can't place the room";
const SLOTS: SlotWords<'static> = SlotWords { what: WHAT, source: "the library's", move_in: "in the library", items: "the rooms'", faces: "placed" };

// ------------------------------------------------------------------ records with other numbers

/// The number a solid object's barrier is keyed by ("12.0"), and the rest; None for the barrier of a slab.
fn solid_key(key: &Text) -> Option<(PartId, String)> {
    let s = key.as_str()?;
    let (n, rest) = s.split_once('.').map_or((s, String::new()), |(n, r)| (n, format!(".{r}")));
    n.parse().ok().map(|n| (PartId(n), rest))
}

fn renumbered_parts(parts: &[OwnedPart], to: To) -> Vec<OwnedPart> {
    let one = |p: &OwnedPart| {
        let mut p = p.clone();
        if let Some(id) = p.part {
            p.part = Some(to(id)?);
        }
        if p.job == OwnedJob::Solid {
            let (of, rest) = solid_key(&p.key)?;
            p.key = Text::from(format!("{}{rest}", to(of)?));
        }
        Some(p)
    };
    parts.iter().filter_map(one).collect()
}

fn renumbered_space(s: &Space, to: To) -> Space {
    let ids = |l: &[PartId]| l.iter().filter_map(|id| to(*id)).collect();
    match s {
        Space::Parts(l) => Space::Parts(ids(l)),
        Space::Hull { ids: l, at } => Space::Hull { ids: ids(l), at: *at },
        Space::Fit { of, options, pieces } => Space::Fit { of: ids(of), options: *options, pieces: pieces.clone() },
        Space::Filled { of, inset_ft } => Space::Filled { of: ids(of), inset_ft: *inset_ft },
        s => s.clone(),
    }
}

/// A room's record with other part numbers; what it says of a part that has none is left out.
fn renumbered(r: &RoomRecord, to: To) -> RoomRecord {
    let ids = |l: &[PartId]| l.iter().filter_map(|id| to(*id)).collect();
    RoomRecord {
        seen: renumbered_space(&r.seen, to),
        walked: if let Walked::Space(s) = &r.walked { Walked::Space(Box::new(renumbered_space(s, to))) } else { r.walked.clone() },
        belongs: Belongs { add: ids(&r.belongs.add), remove: ids(&r.belongs.remove) },
        uses: r.uses.iter().filter_map(|u| Some(crate::companion::RoomUse { part: to(u.part)?, to: to(u.to)?, at: u.at })).collect(),
        light: r.light.iter().filter_map(|l| Some(LightArea { fix: l.fix.as_ref().map(|f| f.through(to).ok_or(())).transpose().ok()?, ..l.clone() })).collect(),
        parts: renumbered_parts(&r.parts, to),
        ..r.clone()
    }
}

fn renumbered_link(l: &RoomLink, to: To) -> RoomLink {
    let made = made_of(l);
    let next = LinkMade {
        held: made.held.iter().filter_map(|h| Some(Held { part: to(h.part)?, ..h.clone() })).collect(),
        cuts: made.cuts.iter().filter_map(|c| Some(CutMade { part: to(c.part)?, ..c.clone() })).collect(),
        ..made.clone()
    };
    let l = RoomLink { part: l.part.and_then(to), parts: renumbered_parts(&l.parts, to), ..l.clone() };
    if next == made { l } else { with_made(l, &next) }
}

// ------------------------------------------------------------------ out of a design

/// The end of a joint in the ship, wherever it is.
fn place_of_end(c: &Companion, x: &LinkEnd) -> Option<Mat4> {
    match x {
        LinkEnd::Outside { at } => Some(*at),
        LinkEnd::Room { room, at, .. } => Some(multiply(&c.rooms.as_ref()?.rooms.get(room)?.frame, at)),
    }
}

/// Whether a joint goes along with these rooms: every end of it is in one of them.
pub(crate) fn is_within(l: &RoomLink, rooms: &[Text]) -> bool {
    l.kind != RoomLinkKind::Entrance && l.ends.len() > 1 && l.ends.iter().all(|x| matches!(x, LinkEnd::Room { room, .. } if rooms.contains(room)))
}

pub(crate) fn touches(l: &RoomLink, rooms: &[Text]) -> bool {
    l.ends.iter().any(|x| matches!(x, LinkEnd::Room { room, .. } if rooms.contains(room)))
}

/// The entries of an owner's parts that go along with its record, and the hidden parts that have to (`Rooms.hidden`). A part Drydock keeps
/// that is as it made it is left out, and made again, but for those of a joint that `all` names: beside a door that came with the ship nothing
/// is made that isn't in its record already, and a fix of a room's light is about the very glass.
fn entries(d: &Arc<Design>, owner: &Owner, has: &dyn Fn(PartId) -> bool, all: &dyn Fn(PartId) -> bool, hidden: &mut Vec<Arc<Part>>) -> Result<Vec<OwnedPart>, SohError> {
    let (walls, states) = (room_parts(d, owner)?, states_of(d, owner)?);
    let mut out = vec![];
    for (at, p) in owner.parts.iter().enumerate() {
        // Deleted on purpose: it stays out of every copy as well.
        let Some(id) = p.part else {
            if p.job != OwnedJob::Solid {
                out.push(p.clone());
            }
            continue;
        };
        if p.users {
            if has(id) {
                out.push(p.clone());
            }
            continue;
        }
        if let Some(marks) = &p.surfaces {
            let Some(w) = walls.iter().find(|w| w.at == at) else { continue };
            if !w.follows {
                if has(w.part) {
                    out.push(OwnedPart { part: Some(w.part), users: true, ..p.clone() });
                }
                continue;
            }
            // Only the faces that are the user's or in their paint: the others are made again.
            let painted: Vec<&HeldSurface> = w.surfaces.iter().filter(|s| s.follows && s.painted).collect();
            let faces: Vec<u32> = painted.iter().flat_map(|s| s.faces.iter().copied()).chain(w.users.iter().copied()).collect::<BTreeSet<_>>().into_iter().collect();
            let Some((part, mesh)) = d.parts.held(w.part).and_then(|x| Some((x, x.meshes().next()?))).filter(|_| !faces.is_empty()) else { continue };
            let marks: Vec<_> = marks.iter().filter(|m| w.surfaces.iter().any(|s| s.key == m.key && (s.painted || !s.follows))).cloned().map(|m| crate::companion::SurfaceMark { users: !painted.iter().any(|s| s.key == m.key), ..m }).collect();
            hidden.push(if faces.len() == mesh.faces() as usize { part.clone() } else { with_faces(part, &some_faces(mesh, &faces)) });
            // With no surface of Drydock's left in it, that is what an empty `written` says (build/room_owned.rs `is_leftover`).
            let written = marks.iter().all(|m| m.users).then(Arc::default);
            out.push(OwnedPart { part: Some(w.part), written, surfaces: Some(Arc::new(marks)), ..p.clone() });
            continue;
        }
        let Some(now) = states.iter().find(|s| s.job == p.job && p.key == *s.key.as_str()) else { continue };
        match (now.state, now.part) {
            (OwnedState::Follows, Some(part)) => {
                // Which objects are solid is said by their barriers alone, and so is whether a room keeps people aboard.
                let said = match p.job {
                    OwnedJob::Solid => solid_key(&p.key).is_some_and(|k| has(k.0)),
                    OwnedJob::Aboard => true,
                    _ => all(part),
                };
                if let Some(x) = d.parts.held(part).filter(|_| said) {
                    hidden.push(x.clone());
                    out.push(OwnedPart { part: Some(part), ..p.clone() });
                }
            }
            (_, Some(part)) if has(part) => out.push(OwnedPart { part: Some(part), users: true, ..p.clone() }),
            _ => {}
        }
    }
    Ok(out)
}

/// Rooms `keys` of a design as they are saved: their records and joints, in the frame `to` takes the design's places to, with the parts
/// `has` names under their own numbers. A joint with an end elsewhere is left open there, as when the room on that side was deleted; a lift
/// that also stops elsewhere isn't there at all. The design is one with no fixes made (`lifted`).
pub fn rooms_of(d: &Arc<Design>, c: &Arc<Companion>, keys: &[Text], shared: &[Text], has: &dyn Fn(PartId) -> bool, to: &Mat4) -> Result<Rooms, SohError> {
    let dimmed = baked_of(c, &|_| false, keys).map_or_else(Vec::new, |b| b.dimmed.clone());
    let mut out = Rooms { shared: shared.to_vec(), dimmed, ..Rooms::default() };
    let Some(e) = &c.rooms else { return Ok(out) };
    let (mut rooms, mut links): (Rec<Arc<RoomRecord>>, Rec<Arc<RoomLink>>) = (Rec::new(), Rec::new());
    let mut hidden: Vec<Arc<Part>> = vec![];
    for k in keys {
        let Some(r) = e.rooms.get(k) else { continue };
        let parts = entries(d, &owner_of(c, &k.to_string())?, has, &|_| false, &mut hidden)?;
        let inside = r.inside.iter().filter(|x| keys.contains(x)).cloned().collect();
        rooms.insert(k.clone(), Arc::new(RoomRecord { inside, parts, ..(**r).clone() }));
    }
    let fixed: HashSet<PartId> = keys.iter().filter_map(|k| e.rooms.get(k)).flat_map(|r| fixes_of(r)).filter_map(|l| l.fix).filter(|f| f.kind == LightFixKind::Window).flat_map(|f| f.of).collect();
    for (k, l) in e.links.iter().filter(|(_, l)| touches(l, keys)) {
        if is_within(l, keys) {
            let parts = entries(d, &owner_of(c, &k.to_string())?, has, &|id| is_theirs(l) || fixed.contains(&id), &mut hidden)?;
            links.insert(k.clone(), Arc::new(RoomLink { parts, ..(**l).clone() }));
        } else if l.kind != RoomLinkKind::Lift {
            let mut at = None;
            let ends = l.ends.iter().filter_map(|x| match x {
                LinkEnd::Room { room, .. } if keys.contains(room) => Some(x.clone()),
                x => {
                    let place = place_of_end(c, x)?;
                    at = Some([place[3], place[7], place[11]]);
                    Some(LinkEnd::Outside { at: place })
                }
            });
            let ends: Vec<LinkEnd> = ends.collect();
            let made = made_of(l);
            let kept = LinkMade { width: made.width, riser: made.riser, ..LinkMade::default() };
            let gap = Some(Gap { why: GapReason::FarEndGone, at: at.unwrap_or_default() });
            links.insert(k.clone(), Arc::new(with_made(RoomLink { ends, part: None, parts: vec![], gap, extra: None, ..(**l).clone() }, &kept)));
        }
    }
    let goes: HashSet<PartId> = hidden.iter().map(|p| p.id).collect();
    let same: To = &|id| (goes.contains(&id) || has(id)).then_some(id);
    let rooms = rooms.iter().map(|(k, r)| (k.clone(), Arc::new(renumbered(r, same)))).collect();
    let links = links.iter().map(|(k, l)| (k.clone(), Arc::new(renumbered_link(l, same)))).collect();
    (out.rooms, out.links) = moved(&rooms, &links, to)?;
    out.hidden = hidden.iter().map(|p| copy_part_as(p, p.id, "can't save the room", Some(to))).collect::<Result<_, _>>()?;
    Ok(out)
}

fn moved(rooms: &Rec<Arc<RoomRecord>>, links: &Rec<Arc<RoomLink>>, m: &Mat4) -> Result<(Rec<Arc<RoomRecord>>, Rec<Arc<RoomLink>>), SohError> {
    rooms_by(m, rooms, links).ok_or_else(|| SohError::new(format!("{WHAT}: a room can be placed larger, smaller or mirrored, but not stretched more one way than another. Nothing was changed.")))
}

/// The rooms as a design keeps them of a prop it placed.
pub fn cached_room(r: &Rooms) -> Result<CachedRoom, SohError> {
    let hidden = r.hidden.iter().map(|p| Ok(Text::from(cache_part(p)?))).collect::<Result<_, SohError>>()?;
    Ok(CachedRoom { rooms: r.rooms.clone(), links: r.links.clone(), shared: r.shared.clone(), hidden })
}

/// The other way: a prop's rooms as last read.
pub fn rooms_of_cache(p: &CachedProp) -> Option<Rooms> {
    let r = p.room.as_ref()?;
    Some(Rooms { rooms: r.rooms.clone(), links: r.links.clone(), shared: r.shared.clone(), hidden: r.hidden.iter().filter_map(part_of_cache).collect(), dimmed: p.baked.as_ref().map_or_else(Vec::new, |b| b.dimmed.clone()) })
}

/// What two readings of a saved room are compared by: its records with its parts named by their stable ids, as numbers change from one
/// saving of the library to the next. Two are the same when these are, number by number within a millionth, and so are the hidden parts.
pub fn told(p: &CachedProp) -> Option<Value> {
    let r = rooms_of_cache(p)?;
    let mut names: HashMap<PartId, PartId> = HashMap::new();
    let mut next = 0u16;
    let mut parts: Vec<(f64, PartId)> = cached_parts_of(p).iter().map(|(k, x)| (k[1..].parse().unwrap_or(f64::INFINITY), x.id)).collect();
    parts.sort_by(|a, b| a.0.total_cmp(&b.0));
    for id in parts.into_iter().map(|x| x.1).chain(r.hidden.iter().map(|p| p.id)) {
        next += 1;
        names.entry(id).or_insert(PartId(next));
    }
    let to: To = &|id| names.get(&id).copied();
    // An outline as it was written follows from the part, which is compared itself.
    let bare = |l: &[OwnedPart]| -> Vec<OwnedPart> { l.iter().map(|p| OwnedPart { written: None, settings: Text::from(""), surfaces: None, ..p.clone() }).collect() };
    let mut m = Map::new();
    for (k, x) in r.rooms.iter() {
        let mut x = renumbered(x, to);
        // Where a fix has its walked space is found anew in every ship.
        x.light.iter_mut().filter_map(|l| l.fix.as_mut()).for_each(|f| f.boxes = vec![]);
        m.insert_key(k.clone(), room_value(&RoomRecord { parts: bare(&x.parts), ..x }));
    }
    for (k, x) in r.links.iter() {
        let x = renumbered_link(x, to);
        m.insert_key(k.clone(), link_value(&RoomLink { parts: bare(&x.parts), ..x }));
    }
    m.insert("shared".to_owned(), Value::List(r.shared.iter().map(|t| crate::js::json::string_value(&t.to_units())).collect()));
    Some(Value::Obj(m))
}

// ------------------------------------------------------------------ names

/// A name for each of `names` that nothing in `taken` has, ignoring case: all of them as they are, or all with one number after them, the
/// least that will do, so what belongs together is still seen to. Names in `shared` stay. Only those that change are in the answer.
pub fn fix_up_names(names: &[Text], taken: &HashSet<String>, shared: &HashSet<String>) -> Rec<Text> {
    let low = |t: &str| t.to_lowercase();
    let mut mine: Vec<&Text> = vec![];
    for n in names.iter().filter(|n| **n != "" && !shared.contains(&low(&n.to_string()))) {
        if !mine.contains(&n) {
            mine.push(n);
        }
    }
    // Two names that differ in case alone are two to the one who gave them, and are told apart here.
    let mut given = HashSet::new();
    let base: Vec<String> = mine
        .iter()
        .map(|n| {
            let n = n.to_string();
            let own = std::iter::once(n.clone()).chain((2..).map(|k| format!("{n} ({k})"))).find(|x| !given.contains(&low(x))).unwrap_or(n);
            given.insert(low(&own));
            own
        })
        .collect();
    let free = |n: usize| {
        let mut seen = HashSet::new();
        base.iter().map(|b| low(&numbered(b, n))).all(|x| !taken.contains(&x) && !shared.contains(&x) && seen.insert(x))
    };
    let n = (1..).find(|n| free(*n)).unwrap_or(1);
    mine.iter().zip(&base).map(|(was, b)| ((*was).clone(), Text::from(numbered(b, n)))).filter(|(was, now)| was != now).collect()
}

/// The `n`th of a name. One that ends in a number is counted on from it, so that no copy of a copy ends in two.
fn numbered(name: &str, n: usize) -> String {
    if n == 1 {
        return name.to_owned();
    }
    let last = name.rsplit_once(' ').and_then(|(a, k)| Some((a, k.parse::<u32>().ok()?))).filter(|(a, _)| !a.trim().is_empty());
    last.map_or_else(|| format!("{name} {n}"), |(a, k)| format!("{a} {}", u64::from(k) + n as u64 - 1))
}

fn stop_of(p: &Part) -> Option<Text> {
    match setting_of(p, "door_stop") {
        Some(SettingValue::Text(t)) if *t != "" => Some(t.clone()),
        _ => None,
    }
}

pub(super) fn stops_in(p: &Part) -> Vec<Text> {
    match p.ty {
        LIFT => decode_lift(p).map(|b| b.stops.iter().map(|s| Text::from_units(&s.name)).collect()).unwrap_or_default(),
        DOOR => stop_of(p).into_iter().collect(),
        _ => vec![],
    }
}

/// The names of rooms and of what stands in them that a ship may have only once: the rooms' own, those of their lights (by which the game
/// knows a room), and the stops of their lifts. Of a platform saved without its room the light is that room's, and no name of its own.
fn names_in<'a>(r: &Rooms, parts: impl Iterator<Item = &'a Arc<Part>>) -> Vec<Text> {
    let mut out: Vec<Text> = r.rooms.values().map(|x| x.name.clone()).collect();
    out.extend(r.rooms.values().flat_map(|x| &x.light).map(|l| l.group.clone()));
    for p in parts {
        if matches!(p.ty, ROOM | ROOM_VOID) {
            out.push(Text::from(group_text(p)));
        }
        out.extend(stops_in(p));
    }
    let of_host = |n: &Text| r.rooms.values().any(|x| light_follows(x) && x.light.first().is_some_and(|l| l.group == *n));
    let own = |n: &Text| r.rooms.values().any(|x| x.name == *n || x.light.iter().skip(usize::from(light_follows(x))).any(|l| l.group == *n));
    out.retain(|n| !TAKEN_GROUPS.iter().any(|t| n == t) && (own(n) || !of_host(n)));
    out
}

/// Every such name a design has, but for those of the parts `but`.
fn names_taken(d: &Design, c: &Companion, but: &[PartId]) -> HashSet<String> {
    let rooms = c.rooms.iter().flat_map(|e| e.rooms.values()).flat_map(|r| std::iter::once(r.name.to_string()).chain(r.light.iter().map(|l| l.group.to_string())));
    let parts = d.parts.iter().filter(|p| !but.contains(&p.id)).flat_map(|p| std::iter::once(group_text(p)).chain(stops_in(p).into_iter().map(|t| t.to_string())));
    rooms.chain(parts).chain(TAKEN_GROUPS.map(str::to_owned)).map(|n| n.to_lowercase()).collect()
}

/// The names a copy of these rooms takes in a design. `name`: the first room's here, and those made from its name go with it.
pub fn copy_names<'a>(d: &Design, c: &Companion, r: &Rooms, parts: impl Iterator<Item = &'a Arc<Part>>, name: Option<&Text>) -> Result<Rec<Text>, SohError> {
    let (all, taken) = (names_in(r, parts), names_taken(d, c, &[]));
    let first = r.rooms.values().next().map(|x| x.name.to_string()).unwrap_or_default();
    let Some(name) = name else { return Ok(fix_up_names(&all, &taken, &low_names(&r.shared))) };
    let name = name.to_string();
    let name = name.trim();
    if name.is_empty() {
        return Err(SohError::new(format!("{WHAT}: a room needs a name, not an empty one. Nothing was changed.")));
    }
    Ok(names_after(&all, [&first, name], &taken, &low_names(&r.shared)))
}

fn low_names(l: &[Text]) -> HashSet<String> {
    l.iter().map(|t| t.to_string().to_lowercase()).collect()
}

/// Names for `all` in a copy whose first room is called `name` where its library says `first`: those made from the one are made from the
/// other, and all are fixed up together.
fn names_after(all: &[Text], [first, name]: [&str; 2], taken: &HashSet<String>, shared: &HashSet<String>) -> Rec<Text> {
    let asked = |n: &Text| -> Text {
        let s = n.to_string();
        match s.strip_prefix(first).filter(|rest| !first.is_empty() && (rest.is_empty() || rest.starts_with(' ')) && !shared.contains(&s.to_lowercase())) {
            Some(rest) => Text::from(format!("{name}{rest}")),
            None => n.clone(),
        }
    };
    let wanted: Vec<Text> = all.iter().map(asked).collect();
    let fixed = fix_up_names(&wanted, taken, shared);
    all.iter().zip(&wanted).map(|(was, x)| (was.clone(), fixed.get(x).unwrap_or(x).clone())).filter(|(was, now)| was != now).collect()
}

/// The names of a copy when its library goes from `was` to `now`: those it has, as they are by now, and for what is new in the library names of
/// its own, given as `copy_names` gives them. `waiting`: parts that came in this step and still have the library's names. Under `force` what the
/// user took away here comes back, and has its old name again unless another room's light has it by now. With them, the ones given now.
fn names_now(w: &mut Work, pp: &PlacedProp, here: &PlacedRoom, [was, now]: [&CachedProp; 2], waiting: &[PartId], force: bool) -> Result<[Rec<Text>; 2], SohError> {
    let (Some(old), Some(new)) = (rooms_of_cache(was), rooms_of_cache(now)) else { return Ok([here.names.clone(), Rec::new()]) };
    let e = w.rooms();
    let shared = low_names(&new.shared);
    let is_shared = |n: &Text| shared.contains(&n.to_string().to_lowercase());
    let mut names = here.names.clone();
    // ---- the lights that are here, by the names they have now: their room may have been given another
    let mut lost: Vec<Text> = vec![];
    let mut known = names_in(&old, cached_parts_of(was).values());
    for (k, o) in old.rooms.iter() {
        let there: Vec<Text> = areas_of(o).map(|l| l.group.clone()).collect();
        let given: Vec<Text> = there.iter().map(|n| renamed(&here.names, n)).collect();
        let mine: Vec<Text> = here.rooms.get(k).and_then(|h| e.rooms.get(h)).map_or_else(Vec::new, |r| areas_of(r).map(|l| l.group.clone()).collect());
        for (i, n) in there.iter().enumerate() {
            let same = mine.iter().find(|g| **g == given[i]);
            match same.or_else(|| mine.get(i).filter(|g| !given.contains(g))) {
                Some(g) if g != n => names.insert(n.clone(), g.clone()),
                Some(_) => drop(names.remove(n)),
                None => lost.push(n.clone()),
            }
        }
        // An area the library only gave another name is still the one it was.
        let Some(x) = new.rooms.get(k) else { continue };
        let next: Vec<Text> = areas_of(x).map(|l| l.group.clone()).collect();
        for (a, b) in there.iter().zip(&next).filter(|(a, b)| !next.contains(a) && !there.contains(b) && !is_shared(b)) {
            let g = renamed(&names, a);
            if g == *b { drop(names.remove(b)) } else { names.insert(b.clone(), g) }
            known.push(b.clone());
        }
    }
    // ---- what is new, and what comes back under a name that is another's by now
    let rooms: HashSet<&Text> = here.rooms.values().collect();
    let mut own: HashSet<PartId> = pp.parts.iter().map(|x| x.id).collect();
    own.extend(here.rooms.values().filter_map(|h| e.rooms.get(h)).flat_map(|r| &r.parts).filter_map(|p| p.part));
    own.extend(here.links.values().filter_map(|h| e.links.get(h)).flat_map(|l| &l.parts).filter_map(|p| p.part));
    let mut elsewhere: HashSet<String> = e.rooms.iter().filter(|(k, _)| !rooms.contains(k)).flat_map(|(_, r)| &r.light).map(|l| l.group.to_string().to_lowercase()).collect();
    elsewhere.extend(w.design().parts.iter().filter(|p| matches!(p.ty, ROOM | ROOM_VOID) && !own.contains(&p.id)).map(|p| group_text(p).to_lowercase()));
    let back: Vec<(Text, Text)> = lost.into_iter().filter(|n| force && !is_shared(n)).map(|n| (n.clone(), renamed(&names, &n))).filter(|(_, g)| elsewhere.contains(&g.to_string().to_lowercase())).collect();
    let mut fresh: Vec<Text> = names_in(&new, cached_parts_of(now).values()).into_iter().filter(|n| !known.contains(n)).collect();
    fresh.iter().for_each(|n| drop(names.remove(n)));
    fresh.extend(back.iter().map(|x| x.0.clone()));
    if fresh.is_empty() {
        return Ok([names, Rec::new()]);
    }
    let taken = names_taken(w.design(), w.companion(), waiting);
    let first = new.rooms.values().next().map(|x| x.name.to_string()).unwrap_or_default();
    let called = here.rooms.values().next().and_then(|h| e.rooms.get(h)).map_or_else(|| first.clone(), |r| r.name.to_string());
    // A copy that has only a number after the library's name keeps its number where that is free.
    let number = called.strip_prefix(&first).and_then(|x| x.strip_prefix(' ')).and_then(|x| x.parse::<usize>().ok());
    let with_number = number.map(|n| fresh.iter().filter(|x| !is_shared(x)).map(|x| (x.clone(), Text::from(numbered(&x.to_string(), n)))).collect::<Rec<Text>>());
    let is_free = |l: &Rec<Text>| {
        let mut seen = HashSet::new();
        l.values().map(|x| x.to_string().to_lowercase()).all(|x| !taken.contains(&x) && seen.insert(x))
    };
    let name = if number.is_some() { &first } else { &called };
    let given = with_number.filter(is_free).unwrap_or_else(|| names_after(&fresh, [&first, name], &taken, &shared));
    for n in &fresh {
        match given.get(n) {
            Some(x) => names.insert(n.clone(), x.clone()),
            None => drop(names.remove(n)),
        }
    }
    // The copy's parts that kept the old name of a light that comes back go with it.
    let went: Rec<Text> = back.into_iter().map(|(n, g)| (g, renamed(&names, &n))).collect();
    let parts: Vec<PartId> = pp.parts.iter().map(|x| x.id).filter(|id| !waiting.contains(id)).collect();
    rename_parts(w, &parts, &went)?;
    Ok([names, given])
}

fn renamed(names: &Rec<Text>, t: &Text) -> Text {
    names.get(t).unwrap_or(t).clone()
}

/// Parts `ids`, just copied, with their copy's names: their groups, and the stops of lifts and of the doors that call them.
pub fn rename_parts(w: &mut Work, ids: &[PartId], names: &Rec<Text>) -> Result<(), SohError> {
    if names.is_empty() {
        return Ok(());
    }
    let mut next = vec![];
    for p in ids.iter().filter_map(|id| w.design().parts.held(*id)) {
        if let Some(new) = p.header.group.as_ref().and_then(|g| names.get(&Text::from_units(g))) {
            next.push(Arc::new(p.with_header(PartHeader { group: Some(new.to_units().into()), ..p.header.clone() })));
        }
    }
    if !next.is_empty() {
        let changed = next.iter().map(|p| p.id).collect();
        w.after(replace_parts(w.design(), &next), &ChangeEvent::parts(vec![], vec![], changed))?;
    }
    for id in ids {
        let Some(p) = w.design().parts.held(*id).cloned() else { continue };
        if p.ty == DOOR {
            if let Some(new) = stop_of(&p).and_then(|t| names.get(&t)) {
                let (d, told) = set_part_settings(w.design(), *id, &settings([("door_stop", SettingValue::Text(new.clone()))]))?;
                w.after(d, &told)?;
            }
        } else if let (LIFT, PartBody::State(body)) = (p.ty, &p.body) {
            let b = decode_lift(&p)?;
            let to = |n: &[u16]| names.get(&Text::from_units(n)).map(|t| t.to_units().into());
            if b.stops.iter().any(|s| to(&s.name).is_some()) {
                let mut stops: Vec<LiftStop> = b.stops.iter().map(|s| LiftStop { name: to(&s.name).unwrap_or_else(|| s.name.clone()), matrix: s.matrix }).collect();
                stops.sort_by(|x, y| crate::js::jsstr::cmp_utf16(&String::from_utf16_lossy(&x.name), &String::from_utf16_lossy(&y.name)));
                let now = LiftBody { current_stop: to(&b.current_stop).unwrap_or_else(|| b.current_stop.clone()), stops, ..b.clone() };
                let lift = encode_lift(&p, body.current, body.meshes.clone(), &now)?;
                put_part(w, lift)?;
            }
        }
    }
    Ok(())
}

fn named_parts(parts: &[OwnedPart], names: &Rec<Text>) -> Vec<OwnedPart> {
    let pairs: Vec<(Text, Text)> = names.iter().map(|(a, b)| (a.clone(), b.clone())).collect();
    parts.iter().map(|p| OwnedPart { settings: written_as(&p.settings, &pairs).unwrap_or_else(|| p.settings.clone()), ..p.clone() }).collect()
}

fn named_room(r: &RoomRecord, names: &Rec<Text>) -> RoomRecord {
    let light = r.light.iter().map(|l| LightArea { group: renamed(names, &l.group), ..l.clone() }).collect();
    RoomRecord { name: renamed(names, &r.name), light, parts: named_parts(&r.parts, names), ..r.clone() }
}

fn named_link(l: &RoomLink, names: &Rec<Text>) -> RoomLink {
    let l = RoomLink { parts: named_parts(&l.parts, names), ..l.clone() };
    let mut made = made_of(&l);
    if made.stops.is_empty() {
        return l;
    }
    made.stops.iter_mut().for_each(|s| s.name = renamed(names, &s.name));
    with_made(l, &made)
}

/// A link with its rooms by other keys; an end on a room that has none is open.
fn on_rooms(l: &RoomLink, rooms: &Rec<Text>, from: &Rec<Arc<RoomRecord>>) -> RoomLink {
    let end = |x: &LinkEnd| match x {
        LinkEnd::Room { room, at, on } => match rooms.get(room) {
            Some(k) => LinkEnd::Room { room: k.clone(), at: *at, on: on.clone() },
            None => LinkEnd::Outside { at: from.get(room).map_or(*at, |r| multiply(&r.frame, at)) },
        },
        x => x.clone(),
    };
    let l = RoomLink { ends: l.ends.iter().map(end).collect(), ..l.clone() };
    let mut made = made_of(&l);
    match made.car.take().and_then(|(room, piece)| Some((rooms.get(&room)?.clone(), piece))) {
        Some(car) => {
            made.car = Some(car);
            with_made(l, &made)
        }
        None => l,
    }
}

// ------------------------------------------------------------------ into a ship

/// Where rooms go, and what they are called there.
pub struct Placing<'a> {
    /// From the rooms' frame to the ship.
    pub at: &'a Mat4,
    /// Their parts' numbers here, for those that were copied already.
    pub ids: &'a HashMap<PartId, PartId>,
    pub names: &'a Rec<Text>,
    /// The palette the hidden parts' faces are on; None for this design's own.
    pub palette: Option<&'a [Slot; PALETTE_SIZE]>,
    /// Rooms that are here already, for a joint of a new one with them.
    pub known: &'a Rec<Text>,
}

/// The slots of the design that `parts`' faces go to, carried in where it lacks them.
fn carry(w: &mut Work, parts: &[Arc<Part>], palette: &[Slot; PALETTE_SIZE]) -> Result<Shown, SohError> {
    used_slots(parts, WHAT, "the library's")?;
    let incoming = Incoming { palette, parts: parts.iter().collect(), list: None, from: Default::default(), sheets: None, whole: false };
    let brought = bring(w.design(), w.companion(), std::slice::from_ref(&incoming), &SLOTS)?;
    if brought.is_new() {
        w.after(brought.design.clone(), &brought.change)?;
    }
    let c = brought.record(w.companion());
    w.change_companion(|x| *x = (*c).clone());
    let (carried, shown) = carry_in(w.design(), w.companion(), &incoming, &[], &SLOTS)?;
    if carried.added > 0 {
        let d = carried.put(w.design())?;
        w.after(d, &ChangeEvent::design(crate::model::change::PartIds::default()))?;
        let c = list_carried(w.companion(), &carried.carried);
        w.change_companion(|x| *x = (*c).clone());
    }
    w.notes(carried.notes);
    Ok(shown)
}

/// Puts hidden parts of a library into the ship, and their numbers here into `ids`.
fn put_hidden(w: &mut Work, hidden: &[Arc<Part>], p: &Placing, ids: &mut HashMap<PartId, PartId>) -> Result<(), SohError> {
    if hidden.is_empty() {
        return Ok(());
    }
    let slots = p.palette.map(|s| carry(w, hidden, s)).transpose()?;
    let mut free = NewIds::of(w.design());
    let mut new = vec![];
    for x in hidden {
        let id = free.next(WHAT)?;
        let copy = copy_part_as(x, id, WHAT, Some(p.at))?;
        w.add(&slots.as_ref().map_or_else(|| Ok(copy.clone()), |s| s.on(&copy))?)?;
        ids.insert(x.id, id);
        new.push(id);
    }
    rename_parts(w, &new, p.names)
}

/// Puts rooms into the ship: their hidden parts, then their records and joints under keys of their own. Nothing is made yet: the caller has
/// `make::remake_beside` do that for what comes back.
pub fn put_rooms(w: &mut Work, r: &Rooms, p: &Placing) -> Result<PlacedRoom, SohError> {
    let mut ids = p.ids.clone();
    put_hidden(w, &r.hidden, p, &mut ids)?;
    let to: To = &|id| ids.get(&id).copied();
    let (rooms, links) = moved(&r.rooms, &r.links, p.at)?;
    let mut out = PlacedRoom { names: p.names.clone(), ..PlacedRoom::default() };
    let mut fixes: Vec<(Text, Vec<LightArea>)> = vec![];
    for (k, x) in rooms.iter() {
        let mut x = named_room(&renumbered(x, to), p.names);
        let (of_fixes, light) = x.light.into_iter().partition(|l| l.fix.is_some());
        x.light = light;
        let (e, key) = with_new_room(&w.rooms(), x);
        w.set_rooms(e);
        fixes.push((key.clone(), of_fixes));
        out.rooms.insert(k.clone(), key);
    }
    let mut keys = p.known.clone();
    out.rooms.iter().for_each(|(k, here)| keys.insert(k.clone(), here.clone()));
    for here in out.rooms.values() {
        let x = w.room(here)?;
        if !x.inside.is_empty() {
            let inside = x.inside.iter().filter_map(|k| keys.get(k).cloned()).collect();
            w.set_room(here, RoomRecord { inside, ..(*x).clone() });
        }
    }
    for (k, x) in links.iter() {
        let x = on_rooms(&named_link(&renumbered_link(x, to), p.names), &keys, &rooms);
        let (e, key) = with_new_link(&w.rooms(), x.kind, vec![], &mut |l| *l = x.clone());
        w.set_rooms(e);
        out.links.insert(k.clone(), key);
    }
    for (here, all) in &fixes {
        put_on(w, here, all)?;
    }
    let dimmed = r.dimmed.iter().filter_map(|x| Some(Dimmed { room: Some(out.rooms.get(x.room.as_ref()?)?.clone()), group: renamed(p.names, &x.group), ..x.clone() })).collect();
    also_dimmed(w, dimmed)?;
    Ok(out)
}

/// A placed prop's parts by the numbers they have in `from`, to the ones they have here.
pub fn ids_here(pp: &PlacedProp, from: &CachedProp) -> HashMap<PartId, PartId> {
    let parts = cached_parts_of(from);
    pp.parts.iter().filter_map(|x| Some((parts.get(&text_of(&x.from))?.id, x.id))).collect()
}

/// The door records and station sets a prop's parts `of` bring to the ship.
pub fn record_parts(c: &Arc<Companion>, pp: &PlacedProp, from: &CachedProp, of: &[PartId], doors: bool) -> Result<Arc<Companion>, SohError> {
    let mut out = c.clone();
    let here = |m: &Text| pp.parts.iter().find(|x| x.from == *m).map(|x| x.id);
    let new = || pp.parts.iter().filter(|x| of.contains(&x.id));
    for x in new().filter(|_| doors) {
        if let Some(rec) = from.doors.get(&x.from) {
            out = with_door_record(&out, x.id, Some(&record_from(rec, x.id, &x.matrix, &here, None)?))?;
        }
    }
    let sets: Vec<(PartId, StationSet)> = new().filter_map(|x| {
        let s = from.sets.as_ref()?.get(&x.from)?;
        let ids = |l: &[Text]| l.iter().filter_map(here).collect::<Vec<_>>();
        Some((x.id, StationSet { add: ids(&s.add), remove: ids(&s.remove), extra: None }))
    }).filter(|(_, s)| !(s.add.is_empty() && s.remove.is_empty())).collect();
    if !sets.is_empty() {
        let mut all = (*out.station_sets).clone();
        all.extend(sets);
        out = Arc::new(Companion { station_sets: Arc::new(all), ..(*out).clone() });
    }
    Ok(out)
}

// ------------------------------------------------------------------ a copy beside its library

named! {
    /// What of a room a copy can have of its own.
    pub enum Own {
        Shape = "shape",
        Surfaces = "surfaces",
        Light = "light",
        Rules = "rules",
    }
}

/// The fields of a room's record that each is.
fn fields_of(own: Own) -> &'static [&'static str] {
    match own {
        Own::Shape => &["seen", "walked", "gravity", "openEdges", "inside", "corridor", "platform", "heldEdges"],
        Own::Surfaces => &["surfaces"],
        Own::Light => &["light"],
        Own::Rules => &["crew", "access", "sight", "crawl", "note"],
    }
}

/// How far apart two numbers of a record may be and still be the same, in feet.
const SAME: f64 = 1e-6;

/// Which of these a room has otherwise than `was`. The names of its lights are its own, always, and a fix is no change of its light. What a platform has of the room it stands in is no change of
/// the platform.
fn own_of(room: &RoomRecord, was: &RoomRecord) -> Vec<Own> {
    let bare = |r: &RoomRecord| room_value(&RoomRecord { light: areas_of(r).map(|l| LightArea { group: Text::from(""), ..l.clone() }).collect(), ..apart_from_room(r).into_owned() });
    let (Value::Obj(a), Value::Obj(b)) = (bare(room), bare(was)) else { return vec![] };
    Own::ALL.iter().copied().filter(|o| fields_of(*o).iter().any(|f| !same_values(a.get(f), b.get(f), SAME))).collect()
}

/// A room's light areas but for its fixes.
pub(super) fn areas_of(r: &RoomRecord) -> impl Iterator<Item = &LightArea> {
    r.light.iter().filter(|l| l.fix.is_none())
}

fn fixes_of(r: &RoomRecord) -> Vec<LightArea> {
    r.light.iter().filter(|l| l.fix.is_some()).cloned().collect()
}

/// A copy's rooms as its library has them, where the copy stands: its parts, rooms and names by those here, the records still under the
/// library's keys.
struct Expected {
    rooms: Rec<Arc<RoomRecord>>,
    links: Rec<Arc<RoomLink>>,
    /// From the prop's frame to the ship.
    at: Mat4,
}

/// Where a placed prop stands, from its library's frame to the ship. A copy of a saved room stands by the first of its rooms that is still
/// here, whatever became of its furniture, so one with nothing in it is found as well. Its own `frame` says how large it is and whether it
/// is mirrored, which a room's frame doesn't, and is all there is once no room is left.
pub fn frame_here(c: &Companion, pp: &PlacedProp, of: &CachedProp) -> Result<Mat4, SohError> {
    let (Some(r), Some(here), Some(e)) = (&of.room, &pp.room, &c.rooms) else { return Ok(pp.frame) };
    let Some((was, now)) = r.rooms.iter().find_map(|(k, x)| Some((x, e.rooms.get(here.rooms.get(k)?)?))) else { return Ok(pp.frame) };
    let one = [(Text::from("room-1"), was.clone())].into_iter().collect();
    let placed = rooms_by(&pp.frame, &one, &Rec::new()).and_then(|x| x.0.values().next().cloned());
    let Some(placed) = placed else { return Ok(multiply(&now.frame, &invert_affine(&was.frame)?)) };
    let at = multiply(&multiply(&now.frame, &invert_affine(&placed.frame)?), &pp.frame);
    // One that never moved keeps its very numbers.
    Ok(if within(&at, &pp.frame, 1e-9) { pp.frame } else { at })
}

/// From the frame of a saved room as it is read now to the one it was read in, where its library's first room is another since; None where
/// the frame is the same. A piece's place in a ship times this is its place by the new frame.
pub fn frame_moved(was: &CachedProp, now: &CachedProp) -> Result<Option<Mat4>, SohError> {
    let (Some(a), Some(b)) = (&was.room, &now.room) else { return Ok(None) };
    let Some((x, y)) = b.rooms.iter().find_map(|(k, y)| Some((a.rooms.get(k)?, y))) else { return Ok(None) };
    let m = multiply(&x.frame, &invert_affine(&y.frame)?);
    Ok((!within(&m, &identity(), SAME)).then_some(m))
}

/// The glass that Drydock keeps for a window's joint, with its key: what of it a copy has is known by the joint.
fn glass_in(l: &RoomLink) -> impl Iterator<Item = (&Text, PartId)> {
    l.parts.iter().filter(|p| l.kind == RoomLinkKind::Window && p.job == OwnedJob::Lining && !p.users).filter_map(|p| Some((&p.key, p.part?)))
}

/// The joint whose glass a part is.
fn joint_of_glass(c: &Companion, id: PartId) -> Option<Text> {
    c.rooms.as_ref()?.links.iter().find(|(_, l)| glass_in(l).any(|g| g.1 == id)).map(|(k, _)| k.clone())
}

fn expected(c: &Companion, pp: &PlacedProp, of: &CachedProp) -> Result<Option<Expected>, SohError> {
    let (Some(r), Some(here)) = (&of.room, &pp.room) else { return Ok(None) };
    let at = frame_here(c, pp, of)?;
    let mut ids = ids_here(pp, of);
    for (k, l) in r.links.iter() {
        let Some(now) = here.links.get(k).and_then(|h| c.rooms.as_ref()?.links.get(h)) else { continue };
        for (key, id) in glass_in(l) {
            if let Some(x) = glass_in(now).find(|x| x.0 == key) {
                ids.entry(id).or_insert(x.1);
            }
        }
    }
    let to: To = &|id| ids.get(&id).copied();
    let (rooms, links) = moved(&r.rooms, &r.links, &at)?;
    // What stands in a room of the copy and is none of the library's, as a platform that was put there or that the library has no more, stays in it, and is no change of the room.
    let known: Vec<&Text> = r.rooms.iter().filter_map(|(k, _)| here.rooms.get(k)).collect();
    let room = |k: &Text, x: &Arc<RoomRecord>| {
        let x = named_room(&renumbered(x, to), &here.names);
        let named: Vec<Text> = x.inside.iter().filter_map(|k| here.rooms.get(k).cloned()).collect();
        let now = here.rooms.get(k).and_then(|h| c.rooms.as_ref()?.rooms.get(h));
        let mut inside: Vec<Text> = now.map_or_else(Vec::new, |r| r.inside.iter().filter(|i| named.contains(i) || !known.contains(i)).cloned().collect());
        let more: Vec<Text> = named.into_iter().filter(|i| !inside.contains(i)).collect();
        inside.extend(more);
        Arc::new(RoomRecord { inside, ..x })
    };
    let link = |x: &Arc<RoomLink>| Arc::new(on_rooms(&named_link(&renumbered_link(x, to), &here.names), &here.rooms, &rooms));
    let named = rooms.iter().map(|(k, x)| (k.clone(), room(k, x))).collect();
    let links = links.iter().map(|(k, x)| (k.clone(), link(x))).collect();
    Ok(Some(Expected { rooms: named, links, at }))
}

#[derive(Clone)]
pub struct CopiedRoom {
    /// The library's key.
    pub from: Text,
    pub room: Text,
    pub name: Text,
    pub own: Vec<Own>,
}

/// A placed copy of a saved room, for the panels.
#[derive(Clone)]
pub struct RoomCopy {
    pub placed: Text,
    pub prop: Text,
    /// The saved room's name in its library.
    pub name: Text,
    pub path: Text,
    pub rooms: Vec<CopiedRoom>,
    pub names: Rec<Text>,
}

/// The saved rooms a design placed that are still linked, each with what of it is the copy's own.
pub fn room_copies(d: &Arc<Design>, c: &Arc<Companion>) -> Result<Vec<RoomCopy>, SohError> {
    let (props, Some(e)) = (placed_props_of(c), &c.rooms) else { return Ok(vec![]) };
    let mut out = vec![];
    for (placed, pp) in props.placed.iter() {
        let (Some(r), Some(lib)) = (&pp.room, props.libraries.get(&pp.library)) else { continue };
        let Some(cached) = lib.cache.get(&pp.prop) else { continue };
        let Some(was) = expected(c, pp, cached)? else { continue };
        let theirs = Theirs::of(d, cached, &was.at)?;
        let ids = ids_here(pp, cached);
        let mut rooms = vec![];
        for (from, room) in r.rooms.iter() {
            let Some(now) = e.rooms.get(room) else { continue };
            let mut own = was.rooms.get(from).map_or_else(Vec::new, |x| own_of(now, x));
            // Walls and what else Drydock keeps for it, changed by hand or deleted.
            let owner = owner_of(c, &room.to_string())?;
            own.extend(strayed(d, &owner, &theirs, from, &|id| ids.get(&id).copied())?.into_iter().map(|at| own_of_job(owner.parts[at].job)));
            let own = Own::ALL.iter().copied().filter(|o| own.contains(o)).collect();
            rooms.push(CopiedRoom { from: from.clone(), room: room.clone(), name: now.name.clone(), own });
        }
        out.push(RoomCopy { placed: placed.clone(), prop: pp.prop.clone(), name: cached.name.clone(), path: lib.path.clone(), rooms, names: r.names.clone() });
    }
    Ok(out)
}

/// Whether a revert of a placed copy has something to do beside its parts' own shape and paint: a room changed here, or deleted, its joint, what
/// Drydock keeps for them, what stops people, or a piece in another place.
pub fn rooms_differ(w: &Work, pp: &PlacedProp, of: &CachedProp) -> Result<bool, SohError> {
    let (Some(x), Some(here)) = (expected(w.companion(), pp, of)?, &pp.room) else { return Ok(false) };
    let e = w.rooms();
    for (k, was) in x.rooms.iter() {
        let Some(now) = here.rooms.get(k).and_then(|h| e.rooms.get(h)) else { return Ok(true) };
        if !own_of(now, was).is_empty() || !same_place(&now.frame, &was.frame) {
            return Ok(true);
        }
    }
    if x.links.iter().any(|(k, was)| here.links.get(k).and_then(|h| e.links.get(h)).is_none_or(|now| !same_joint(now, was) || now.part != was.part)) {
        return Ok(true);
    }
    let (d, c) = (w.design(), w.companion());
    if pp.parts.iter().any(|p| d.parts.held(p.id).is_some() && !same_place(&p.matrix, &x.at)) {
        return Ok(true);
    }
    // What Drydock keeps for them.
    let (theirs, ids) = (Theirs::of(d, of, &x.at)?, ids_here(pp, of));
    for (k, h) in here.rooms.iter().filter(|(k, h)| x.rooms.get(k).is_some() && e.rooms.get(h).is_some()).chain(here.links.iter().filter(|(k, h)| x.links.get(k).is_some() && e.links.get(h).is_some())) {
        if !strayed(d, &owner_of(c, &h.to_string())?, &theirs, k, &|id| ids.get(&id).copied())?.is_empty() {
            return Ok(true);
        }
    }
    let stops = Stops::of(of);
    for p in pp.parts.iter().filter(|p| d.parts.held(p.id).is_some()) {
        if solidity_of(d, c, p.id)? != stops.how(&p.from) {
            return Ok(true);
        }
    }
    if here.rooms.iter().any(|(k, h)| x.rooms.get(k).is_some() && e.rooms.get(h).is_some_and(|r| keeps_aboard(r) != stops.aboard.contains(k))) {
        return Ok(true);
    }
    // Its paint.
    let looks = Looks::of(w, of)?;
    for (k, room) in here.rooms.iter() {
        let (Some(now), Some(was)) = (e.rooms.get(room), x.rooms.get(k)) else { continue };
        if !painted_here(w, [k, room], &looks, &to_room_here(&now.frame, &was.frame, &x.at)?)?.is_empty() {
            return Ok(true);
        }
    }
    Ok(false)
}

fn within(a: &Mat4, b: &Mat4, by: f64) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= by)
}

fn same_place(a: &Mat4, b: &Mat4) -> bool {
    within(a, b, 1e-4)
}

/// Whether a joint is where another is, with the same outline and for the same people.
fn same_joint(a: &RoomLink, b: &RoomLink) -> bool {
    let end = |x: &LinkEnd, y: &LinkEnd| match (x, y) {
        (LinkEnd::Room { room: a, at: x, .. }, LinkEnd::Room { room: b, at: y, .. }) => a == b && same_place(x, y),
        (LinkEnd::Outside { at: x }, LinkEnd::Outside { at: y }) => same_place(x, y),
        _ => false,
    };
    let corner = |x: &crate::companion::Corner, y: &crate::companion::Corner| (x.at[0] - y.at[0]).abs() <= 1e-4 && (x.at[1] - y.at[1]).abs() <= 1e-4 && (x.bulge.unwrap_or(0.0) - y.bulge.unwrap_or(0.0)).abs() <= 1e-6;
    let (m, n) = (made_of(a), made_of(b));
    let size = m.size.unwrap_or_default().iter().zip(n.size.unwrap_or_default()).all(|(x, y)| (x - y).abs() <= 1e-4);
    a.kind == b.kind && a.crew == b.crew && a.ends.len() == b.ends.len() && a.ends.iter().zip(&b.ends).all(|(x, y)| end(x, y)) && a.outline.len() == b.outline.len() && a.outline.iter().zip(&b.outline).all(|(x, y)| corner(x, y)) && size && m.width == n.width && m.riser == n.riser
}

// ------------------------------------------------------------------ what Drydock keeps for a room, beside its library's

fn own_of_job(j: OwnedJob) -> Own {
    match j {
        OwnedJob::Surfaces => Own::Surfaces,
        OwnedJob::Walked | OwnedJob::Edge => Own::Shape,
        OwnedJob::Light => Own::Light,
        _ => Own::Rules,
    }
}

/// What a library's record says of the parts Drydock keeps for its rooms and joints. What it doesn't say is as Drydock makes it.
struct Theirs {
    rooms: Rec<Arc<RoomRecord>>,
    links: Rec<Arc<RoomLink>>,
    /// The corners of the faces its user changed by hand, in the ship, by the room and the part's key.
    faces: HashMap<(Text, Text), Vec<Vec3>>,
}

impl Theirs {
    /// `at`: where the copy stands.
    fn of(d: &Arc<Design>, p: &CachedProp, at: &Mat4) -> Result<Theirs, SohError> {
        let mut out = Theirs { rooms: Rec::new(), links: Rec::new(), faces: HashMap::new() };
        let Some(r) = &p.room else { return Ok(out) };
        (out.rooms, out.links) = moved(&r.rooms, &r.links, at)?;
        let walls = |x: &RoomRecord| x.parts.iter().filter(|p| p.surfaces.is_some() && !p.users && p.part.is_some()).cloned().collect::<Vec<_>>();
        if r.rooms.values().all(|x| walls(x).is_empty()) {
            return Ok(out);
        }
        let hidden: Vec<Arc<Part>> = r.hidden.iter().filter_map(part_of_cache).collect();
        let only = d.with_parts(PartList::new(hidden.into()));
        for (k, x) in r.rooms.iter() {
            let owner = Owner { frame: x.frame, parts: walls(x), others: None };
            for w in room_parts(&only, &owner)? {
                let Some(mesh) = only.parts.held(w.part).and_then(|p| p.meshes().next()) else { continue };
                let all = corners_of(mesh, &w.users).iter().map(|p| apply_point(at, p)).collect();
                out.faces.insert((k.clone(), owner.parts[w.at].key.clone()), all);
            }
        }
        Ok(out)
    }

    fn parts(&self, key: &Text) -> &[OwnedPart] {
        self.rooms.get(key).map(|r| &r.parts[..]).or_else(|| self.links.get(key).map(|l| &l.parts[..])).unwrap_or(&[])
    }
}

fn corners_of(m: &Mesh, faces: &[u32]) -> Vec<Vec3> {
    let pos = m.shape.pos.view();
    faces.iter().flat_map(|f| m.corners(*f)).map(|c| *pos.at(c)).collect()
}

/// Whether some faces have their corners where others have theirs, however they are cut.
fn same_corners(a: &[Vec3], b: &[Vec3]) -> bool {
    let near = |p: &Vec3, l: &[Vec3]| l.iter().any(|q| (0..3).all(|k| (p[k] - q[k]).abs() < 0.01));
    a.iter().all(|p| near(p, b)) && b.iter().all(|p| near(p, a))
}

/// The places in the list of a copy's room or joint (`owner`) of those parts that aren't as the library has them: changed by hand or deleted
/// here, or no longer so there. `key` is the library's, `to` its parts' numbers here. What stops people is told by the thing it is at
/// (`Stops`), so of a barrier only what was done to it by hand counts.
fn strayed(d: &Arc<Design>, owner: &Owner, theirs: &Theirs, key: &Text, to: To) -> Result<Vec<usize>, SohError> {
    let (walls, states) = (room_parts(d, owner)?, states_of(d, owner)?);
    let none = vec![];
    let mut out = vec![];
    for (at, p) in owner.parts.iter().enumerate() {
        let was = theirs.parts(key).iter().find(|x| x.job == p.job && x.key == p.key);
        let same = match p.part {
            None => matches!(p.job, OwnedJob::Solid | OwnedJob::Aboard) || was.is_some_and(|x| x.part.is_none()),
            Some(id) if p.users => was.is_some_and(|x| x.users && x.part.and_then(to) == Some(id)),
            Some(_) if was.is_some_and(|x| x.users || x.part.is_none()) => false,
            Some(id) if p.surfaces.is_some() => {
                let by_hand = |k: &Text| was.and_then(|x| x.surfaces.as_ref()).is_some_and(|l| l.iter().any(|m| m.users && m.key == *k));
                let faces = theirs.faces.get(&(key.clone(), p.key.clone())).unwrap_or(&none);
                let mesh = |id: PartId| d.parts.held(id).and_then(|p| p.meshes().next());
                walls.iter().find(|w| w.at == at).is_some_and(|w| w.follows && w.surfaces.iter().all(|s| s.follows || by_hand(&s.key)) && mesh(w.part).is_some_and(|m| same_corners(&corners_of(m, &w.users), faces)))
                    || d.parts.held(id).is_none()
            }
            Some(_) => states.iter().find(|s| s.job == p.job && p.key == *s.key.as_str()).is_none_or(|s| s.state == OwnedState::Follows),
        };
        if !same {
            out.push(at);
        }
    }
    Ok(out)
}

/// Has a room or joint of a copy keep what its library has it keep: what was changed, deleted or put in its place here goes from the list,
/// Drydock's own from the ship too, and what the library's user changed comes again. The rest is `remake`'s to make, as it makes what a room has no
/// entry for. `members`: the copy's parts, which have a revert of their own. Whether there was anything to do.
fn hand_back(w: &mut Work, here: &Text, theirs: &Theirs, key: &Text, hidden: &[Arc<Part>], p: &Placing, members: &HashSet<PartId>) -> Result<bool, SohError> {
    let owner = w.owner(here)?;
    let out = strayed(w.design(), &owner, theirs, key, &|id| p.ids.get(&id).copied())?;
    if out.is_empty() {
        return Ok(false);
    }
    let mut left: Vec<OwnedPart> = vec![];
    for (at, e) in owner.parts.iter().enumerate() {
        if !out.contains(&at) {
            left.push(e.clone());
            continue;
        }
        // A model that the user gave the room stays in the ship, as a part of theirs.
        let given = e.users && e.written.is_none() && e.surfaces.is_none();
        let elsewhere = |id: &PartId| members.contains(id) || owner.others.as_ref().is_some_and(|o| o.has(id));
        if let Some(id) = e.part.filter(|id| !given && !elsewhere(id) && w.design().parts.held(*id).is_some()) {
            w.delete(id)?;
        }
    }
    let missing: Vec<OwnedPart> = theirs.parts(key).iter().filter(|x| !matches!(x.job, OwnedJob::Solid | OwnedJob::Aboard) && !left.iter().any(|e| e.job == x.job && e.key == x.key)).cloned().collect();
    let come: Vec<Arc<Part>> = hidden.iter().filter(|h| missing.iter().any(|x| x.part == Some(h.id))).cloned().collect();
    let mut ids = p.ids.clone();
    put_hidden(w, &come, p, &mut ids)?;
    left.extend(named_parts(&renumbered_parts(&missing, &|id| ids.get(&id).copied()), p.names));
    left.sort_by_key(|p| p.job as u8);
    w.set_owned(here, left);
    Ok(true)
}

/// What stops people in a saved room: how each of its parts does, by stable id, for those that do, and the rooms that keep people aboard. Its
/// barriers alone say so (`entries`).
struct Stops {
    solid: Vec<(Text, Solidity, Text)>,
    aboard: Vec<Text>,
}

impl Stops {
    fn of(p: &CachedProp) -> Stops {
        let mut out = Stops { solid: vec![], aboard: vec![] };
        let Some(r) = &p.room else { return out };
        out.aboard = r.rooms.iter().filter(|(_, x)| keeps_aboard(x)).map(|(k, _)| k.clone()).collect();
        if r.rooms.values().any(|x| x.parts.iter().any(|p| p.job == OwnedJob::Solid)) {
            for (m, part) in cached_parts_of(p).iter() {
                out.solid.extend(r.rooms.iter().find_map(|(k, x)| Some((Text::from(m.as_str()), solidity_in(x, part.id)?, k.clone()))));
            }
        }
        out
    }

    fn how(&self, member: &Text) -> Solidity {
        self.solid.iter().find(|x| x.0 == *member).map_or(Solidity::Through, |x| x.1)
    }
}

fn keeps_aboard(r: &RoomRecord) -> bool {
    r.parts.iter().any(|p| p.job == OwnedJob::Aboard && p.part.is_some())
}

/// Has what stops people in a copy be as the library says now, where it was as the library said before, or everywhere (`force`); and has the
/// barriers of things the library changed stand round their new shapes. A barrier whose thing is gone goes.
fn bring_stops(w: &mut Work, key: &Text, was: &CachedProp, now: &CachedProp, force: bool) -> Result<(), SohError> {
    let props = placed_props_of(w.companion());
    let Some((pp, here)) = props.placed.get(key).and_then(|pp| Some((pp, pp.room.as_ref()?))) else { return Ok(()) };
    let (old, new) = (Stops::of(was), Stops::of(now));
    let mut set: Vec<(Text, PartId, Solidity)> = vec![];
    for x in pp.parts.iter().filter(|x| w.design().parts.held(x.id).is_some()) {
        let (mine, want) = (solidity_of(w.design(), w.companion(), x.id)?, new.how(&x.from));
        let how = if force || mine == old.how(&x.from) { want } else { mine };
        let reshaped = force || was.parts.get(&x.from) != now.parts.get(&x.from);
        if how == mine && (mine == Solidity::Through || !reshaped) {
            continue;
        }
        // The room that keeps its barriers, else the one it stands in, else the one it is in in the library.
        let keeps = w.rooms().rooms.iter().find(|(_, r)| solidity_in(r, x.id).is_some()).map(|(k, _)| k.clone());
        let stands = || -> Result<Option<Text>, SohError> { Ok(owners(w.design(), w.companion())?.get(&x.id).map(|o| o.0.clone())) };
        let room = match keeps {
            Some(k) => Some(k),
            None => stands()?.or_else(|| here.rooms.get(&new.solid.iter().find(|s| s.0 == x.from)?.2).cloned()),
        };
        set.extend(room.filter(|k| w.room(k).is_ok()).map(|k| (k, x.id, how)));
    }
    for h in here.rooms.values() {
        let Ok(r) = w.room(h) else { continue };
        let gone: BTreeSet<PartId> = r.parts.iter().filter(|p| p.job == OwnedJob::Solid && p.part.is_some()).filter_map(|p| Some(solid_key(&p.key)?.0)).filter(|id| w.design().parts.held(*id).is_none()).collect();
        set.extend(gone.into_iter().map(|id| (h.clone(), id, Solidity::Through)));
    }
    let rooms: Vec<Text> = set.iter().fold(vec![], |mut l, x| {
        if !l.contains(&x.0) {
            l.push(x.0.clone());
        }
        l
    });
    for k in rooms {
        let how: Vec<(PartId, Solidity)> = set.iter().filter(|x| x.0 == k).map(|x| (x.1, x.2)).collect();
        let r = w.room(&k)?;
        let kept = keep_solid(w, &k, &how)?;
        say_kept(w, &r, &kept);
    }
    for (k, h) in here.rooms.iter() {
        let Ok(r) = w.room(h) else { continue };
        let (mine, want) = (keeps_aboard(&r), new.aboard.contains(k));
        if mine == want || !(force || mine == old.aboard.contains(k)) {
            continue;
        }
        let shell = if want { aboard_shell(w, h)? } else { vec![] };
        let back: Vec<String> = shell.iter().map(|x| x.key.clone()).collect();
        let kept = w.rebuild_jobs(h, &[OwnedJob::Aboard], &shell, &back)?;
        say_kept(w, &r, &kept);
    }
    Ok(())
}

/// Puts the pieces of a copy back in their places in its rooms, for a revert, with what is attached to them. One that another room had taken
/// in is no more that room's, and has the group it came with again if it had that room's.
pub(crate) fn furniture_back(w: &mut Work, key: &Text, of: &CachedProp) -> Result<(), SohError> {
    let props = placed_props_of(w.companion());
    let Some((pp, here)) = props.placed.get(key).and_then(|pp| Some((pp, pp.room.as_ref()?))) else { return Ok(()) };
    let at = frame_here(w.companion(), pp, of)?;
    let away: Vec<&PlacedPart> = pp.parts.iter().filter(|x| w.design().parts.held(x.id).is_some() && !same_place(&x.matrix, &at)).collect();
    if away.is_empty() {
        return Ok(());
    }
    let start = w.state();
    for x in &away {
        w.move_parts(&[x.id], &multiply(&at, &invert_affine(&x.matrix)?))?;
    }
    // A piece of the copy has its own way back, also where it hangs on another.
    let mut moved: HashSet<PartId> = pp.parts.iter().map(|x| x.id).collect();
    super::follow::attached_go_along(w, &start, &mut moved)?;
    let ids: HashSet<PartId> = away.iter().map(|x| x.id).collect();
    super::solids::go_along(w, &ids, &[])?;
    let mut lights: HashSet<Vec<u16>> = HashSet::new();
    for (k, r) in w.rooms().rooms.iter().filter(|(k, _)| !here.rooms.values().any(|h| h == *k)) {
        lights.extend(r.light.iter().map(|l| l.group.to_units()));
        if r.belongs.add.iter().any(|id| ids.contains(id)) || r.uses.iter().any(|u| ids.contains(&u.part)) {
            let mut r = (**r).clone();
            r.belongs.add.retain(|id| !ids.contains(id));
            r.uses.retain(|u| !ids.contains(&u.part));
            w.set_room(k, r);
        }
    }
    let cached = cached_parts_of(of);
    let regrouped: Vec<Arc<Part>> = away.iter().filter_map(|x| {
        let p = w.design().parts.held(x.id)?;
        let g = cached.get(&text_of(&x.from))?.header.group.as_ref()?;
        p.header.group.as_ref().filter(|g| lights.contains(&g.to_vec()))?;
        Some(Arc::new(p.with_header(PartHeader { group: Some(renamed(&here.names, &Text::from_units(g)).to_units().into()), ..p.header.clone() })))
    }).collect();
    if !regrouped.is_empty() {
        let changed = regrouped.iter().map(|p| p.id).collect();
        w.after(replace_parts(w.design(), &regrouped), &ChangeEvent::parts(vec![], vec![], changed))?;
    }
    Ok(())
}

/// The doors, and what is held with them, of joints that the library has no more but that were changed in a copy: they stay with the joint.
pub(crate) fn doors_staying(c: &Companion, pp: &PlacedProp, [was, now]: [&CachedProp; 2]) -> Result<HashSet<PartId>, SohError> {
    let (Some(old), Some(new), Some(here), Some(e)) = (expected(c, pp, was)?, &now.room, &pp.room, &c.rooms) else { return Ok(HashSet::new()) };
    let lost = old.links.iter().filter(|(k, _)| new.links.get(k).is_none());
    let changed = lost.filter_map(|(k, o)| e.links.get(here.links.get(k)?).filter(|l| !same_joint(l, o)));
    Ok(changed.flat_map(|l| l.part.into_iter().chain(made_of(l).held.iter().map(|h| h.part)).collect::<Vec<_>>()).collect())
}

/// A joint as a note has it: "The door between Suite and Suite bath".
fn joint_words(e: &RoomsEntry, l: &RoomLink) -> String {
    let rooms: Vec<String> = l.ends.iter().filter_map(|x| if let LinkEnd::Room { room, .. } = x { Some(e.rooms.get(room)?.name.to_string()) } else { None }).collect();
    let kind = match l.kind {
        RoomLinkKind::Door => "door",
        RoomLinkKind::Opening => "opening",
        RoomLinkKind::Window => "window",
        RoomLinkKind::Lift => "lift",
        RoomLinkKind::Ladder => "ladder",
        RoomLinkKind::Stairs => "stairs",
        RoomLinkKind::Slope => "slope",
        RoomLinkKind::Entrance => "entrance",
    };
    format!("The {} between {}", kind, listed(&rooms))
}

// ------------------------------------------------------------------ paint

/// How some faces look, whatever their number and order, for a wall that a door may have cut into more of them: what they are painted with,
/// and how the picture lies on each triangle, in the ship.
struct Seen {
    attrs: BTreeSet<Vec<u8>>,
    laid: Vec<Laid>,
}

/// How far apart a picture may lie at a corner and still lie the same, in pictures.
const SAME_UV: f64 = 2e-3;
/// Triangles smaller than this, in square feet, say too little of how a picture lies.
const TELLING_FT2: f64 = 0.01;

fn seen(m: &Arc<Mesh>, faces: &[u32]) -> Seen {
    Seen { attrs: faces.iter().map(|f| m.attr(*f).to_vec()).collect(), laid: faces.iter().flat_map(|f| laid_of(m, *f)).collect() }
}

/// Whether two walls look the same. A picture slid by its whole width or height does.
fn look_alike(a: &Option<Seen>, b: &Option<Seen>) -> bool {
    let (Some(a), Some(b)) = (a, b) else { return a.is_none() && b.is_none() };
    let at = |l: &Laid, p: &Vec3| -> [f64; 2] {
        let q = sub(p, &l.tri[0]);
        [l.uv0[0] + dot(&q, &l.gu), l.uv0[1] + dot(&q, &l.gv)]
    };
    let area = |l: &Laid| {
        let n = cross(&sub(&l.tri[1], &l.tri[0]), &sub(&l.tri[2], &l.tri[0]));
        dot(&n, &n).sqrt() / 2.0
    };
    let same = |x: &Laid, y: &Laid| {
        let off = |p: &Vec3| -> [f64; 2] { std::array::from_fn(|k| at(x, p)[k] - at(y, p)[k]) };
        let whole = off(&x.tri[0]).map(f64::round);
        x.tri.iter().all(|p| off(p).iter().zip(&whole).all(|(o, w)| (o - w).abs() <= SAME_UV))
    };
    let within = |a: &[Laid], b: &[Laid]| a.iter().filter(|x| area(x) > TELLING_FT2).all(|x| b.iter().any(|y| same(x, y)));
    a.attrs == b.attrs && within(&a.laid, &b.laid) && within(&b.laid, &a.laid)
}

/// A room's surfaces, with those painted that are but for the light baked into them.
pub(super) fn surfaces_unlit(w: &Work, room: &Text) -> Result<Vec<HeldSurface>, SohError> {
    let owner = w.owner(room)?;
    let d = unlit_parts(w.design(), baked_in(w.companion()), &|id| owner.parts.iter().any(|p| p.part == Some(id)))?;
    held_surfaces(&d, &owner)
}

fn looks_now(w: &Work, s: &HeldSurface) -> Option<Seen> {
    let mesh = w.design().parts.held(s.part)?.meshes().next()?;
    s.painted.then(|| seen(mesh, &s.faces))
}

/// The painted surfaces of a saved room, by the library's room and the surface's key, their faces on this design's slots.
struct Looks(Vec<(Text, Text, Arc<Mesh>)>);

impl Looks {
    /// None of a design that lacks a picture some of them show: nothing here can look like that.
    fn of(w: &Work, p: &CachedProp) -> Result<Looks, SohError> {
        let Some(r) = rooms_of_cache(p).filter(|r| !r.hidden.is_empty()) else { return Ok(Looks(vec![])) };
        used_slots(&r.hidden, WHAT, "the library's")?;
        let palette = cached_slots(p);
        let incoming = Incoming { palette: &palette, parts: r.hidden.iter().collect(), list: None, from: Default::default(), sheets: None, whole: false };
        let Ok((carried, shown)) = carry_in(w.design(), w.companion(), &incoming, &[], &SLOTS) else { return Ok(Looks(vec![])) };
        if carried.added > 0 { Ok(Looks(vec![])) } else { Looks::on(w.design(), &r, &shown, p.baked.as_deref()) }
    }

    /// The same with what they show carried into the design.
    fn carried(w: &mut Work, p: &CachedProp) -> Result<Looks, SohError> {
        let Some(r) = rooms_of_cache(p).filter(|r| !r.hidden.is_empty()) else { return Ok(Looks(vec![])) };
        let map = carry(w, &r.hidden, &cached_palette(p))?;
        Looks::on(w.design(), &r, &map, p.baked.as_deref())
    }

    fn on(d: &Arc<Design>, r: &Rooms, shown: &Shown, baked: Option<&BakedLight>) -> Result<Looks, SohError> {
        let hidden = r.hidden.iter().map(|p| shown.on(p)).collect::<Result<Vec<_>, _>>()?;
        let only = unlit_parts(&d.with_parts(PartList::new(hidden.into())), baked, &|_| true)?;
        let mut out = vec![];
        for (k, x) in r.rooms.iter() {
            let parts = x.parts.iter().filter(|p| p.surfaces.is_some() && !p.users).cloned().collect();
            for s in held_surfaces(&only, &Owner { frame: x.frame, parts, others: None })?.into_iter().filter(|s| s.follows && s.painted) {
                let Some(mesh) = only.parts.held(s.part).and_then(|p| p.meshes().next()) else { continue };
                out.push((k.clone(), s.key.clone(), some_faces(mesh, &s.faces)));
            }
        }
        Ok(Looks(out))
    }

    /// `to` as in `seen`: in a copy placed mirrored, a corridor's sides have each other's names.
    fn get(&self, room: &Text, key: &Text, to: &Mat4) -> Option<&Arc<Mesh>> {
        let there = key.as_str().filter(|_| determinant3(to) < 0.0).and_then(side_in_mirror).map(Text::from);
        let key = there.as_ref().unwrap_or(key);
        self.0.iter().find(|x| x.0 == *room && x.1 == *key).map(|x| &x.2)
    }

    /// `to` takes the prop's frame to the room as it stands.
    fn seen(&self, room: &Text, key: &Text, to: &Mat4) -> Result<Option<Seen>, SohError> {
        self.get(room, key, to).map(|m| Ok(seen(&transform_faces(m, to)?, &(0..m.faces()).collect::<Vec<_>>()))).transpose()
    }
}

/// From the prop's frame to a room as it stands, which may have been moved apart from the copy's others: `is` is its frame, `placed` the one it
/// has where the copy stands (`at`).
fn to_room_here(is: &Mat4, placed: &Mat4, at: &Mat4) -> Result<Mat4, SohError> {
    Ok(multiply(&multiply(is, &invert_affine(placed)?), at))
}

/// The surfaces of a room that have paint of their own here, or none where the library has some. Asked before anything of the copy changes:
/// paint goes with a wall that gets another shape.
fn painted_here(w: &Work, [from, here]: [&Text; 2], was: &Looks, to: &Mat4) -> Result<HashSet<Text>, SohError> {
    let mut out = HashSet::new();
    for s in surfaces_unlit(w, here)?.into_iter().filter(|s| s.follows) {
        if !look_alike(&looks_now(w, &s), &was.seen(from, &s.key, to)?) {
            out.insert(s.key);
        }
    }
    Ok(out)
}

/// Gives a room's surfaces the library's paint but for those with paint of their own (`own`), under the light that is baked into them. `to` takes
/// the prop's frame to the room as it stands.
fn bring_paint(w: &mut Work, [from, here]: [&Text; 2], own: &HashSet<Text>, now: &Looks, to: &Mat4) -> Result<(), SohError> {
    let mut lay: Vec<(HeldSurface, Arc<Mesh>)> = vec![];
    let mut plain = None;
    for s in surfaces_unlit(w, here)?.into_iter().filter(|s| s.follows) {
        if own.contains(&s.key) || look_alike(&looks_now(w, &s), &now.seen(from, &s.key, to)?) {
            continue;
        }
        let donor = match now.get(from, &s.key, to) {
            Some(m) => transform_faces(m, to)?,
            None => {
                // Plain again, as Drydock makes it.
                let r = w.room(here)?;
                if plain.is_none() {
                    plain = Some(surfaces_wanted(w, here, &r)?);
                }
                let own = plain.iter().flatten().find_map(|x| Some(some_faces(x.faces.as_ref()?, x.surfaces.as_ref()?.get(&s.key.to_string())?)));
                let Some(own) = own else { continue };
                transform_faces(&own, &r.frame)?
            }
        };
        lay.push((s, donor));
    }
    let parts: BTreeSet<PartId> = lay.iter().map(|x| x.0.part).collect();
    for id in parts {
        let Some(mesh) = w.design().parts.held(id).and_then(|p| p.meshes().next()).cloned() else { continue };
        let mine: Vec<(&HeldSurface, &Arc<Mesh>, Vec<Laid>)> = lay.iter().filter(|x| x.0.part == id).map(|(s, m)| (s, m, (0..m.faces()).flat_map(|f| laid_of(m, f)).collect())).collect();
        let mut b = MeshBuilder::new(0, 0);
        for f in 0..mesh.faces() {
            match mine.iter().find(|x| x.0.faces.contains(&f)) {
                Some((_, donor, laid)) => put_with_looks(&mut b, &mesh, f, laid, donor),
                None => drop(b.copy_face(&mesh, f)),
            }
        }
        w.replace_faces(id, &b.finish(Some(&mesh)))?;
    }
    Ok(())
}

// ------------------------------------------------------------------ following the library

/// What a room takes of `new`: every field that is as `was` has it, or all of them. Its fixes are `bring_rooms`' to see to.
fn followed(now: &RoomRecord, was: &RoomRecord, new: &RoomRecord, force: bool) -> RoomRecord {
    let own = if force { vec![] } else { own_of(now, was) };
    let takes = |o: Own| !own.contains(&o);
    let mut r = now.clone();
    if takes(Own::Shape) {
        (r.seen, r.walked, r.gravity, r.open_edges, r.inside, r.corridor) = (new.seen.clone(), new.walked.clone(), new.gravity.clone(), new.open_edges.clone(), new.inside.clone(), new.corridor);
        r.extra = with_held_edges(with_platform(r.extra.take(), platform_of(new).as_ref()), &held_edges(new));
    }
    if takes(Own::Surfaces) {
        r.surfaces = new.surfaces;
    }
    // Areas are by the pieces of the shape, so they come only with it.
    if takes(Own::Light) && (takes(Own::Shape) || areas_of(new).all(|l| l.pieces.is_none())) {
        // By the names of this copy (`names_now`).
        r.light = areas_of(new).cloned().collect();
    }
    if takes(Own::Rules) {
        (r.crew, r.access, r.sight, r.crawl, r.note) = (new.crew, new.access, new.sight, new.crawl, new.note.clone());
    }
    // What hangs on what, and what belongs to the room: the library's changes, over the ones made here.
    let there = |l: &[crate::companion::RoomUse], u: &crate::companion::RoomUse| l.iter().any(|x| x.part == u.part && x.to == u.to);
    r.uses.retain(|u| !(there(&was.uses, u) && !there(&new.uses, u)));
    for u in &new.uses {
        if !there(&r.uses, u) && (force || !there(&was.uses, u)) {
            r.uses.retain(|x| x.part != u.part);
            r.uses.push(u.clone());
        }
    }
    if force || r.belongs == was.belongs {
        r.belongs = new.belongs.clone();
    }
    r
}

/// Moves a room's hidden parts, with those of the joints that hang in it, to another place, so that they are known there.
fn move_hidden(w: &mut Work, here: &Text, m: &Mat4) -> Result<(), SohError> {
    let e = w.rooms();
    let own = |l: &[OwnedPart]| l.iter().filter(|p| !p.users).filter_map(|p| p.part).collect::<Vec<_>>();
    let mut ids = e.rooms.get(here).map_or_else(Vec::new, |r| own(&r.parts));
    ids.extend(e.links.values().filter(|l| matches!(l.ends.first(), Some(LinkEnd::Room { room, .. }) if room == here)).flat_map(|l| own(&l.parts)));
    ids.retain(|id| w.design().parts.held(*id).is_some());
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() { Ok(()) } else { w.move_parts(&ids, m) }
}

/// Makes one described fix in a room of a copy, under the name it had here, if no light took that in this step, or one that is free.
fn put_fix(w: &mut Work, room: &Text, l: LightArea, mine: &[LightArea]) -> Result<(), SohError> {
    let has_light = w.rooms().rooms.values().flat_map(|r| &r.light).any(|x| x.group == l.group);
    let group = if !has_light && mine.iter().any(|x| x.group == l.group) { l.group.clone() } else { Text::from(super::make::free_group(w, &l.group)) };
    put_on(w, room, &[LightArea { group, ..l }])
}

/// What `rooms_brought` goes on with, once the rooms are made again.
pub(crate) struct Brought {
    here: Arc<PlacedRoom>,
    placed: PlacedRoom,
    /// The names given in this step.
    given: Rec<Text>,
    new: Expected,
    old_looks: Looks,
    /// By room, the surfaces with paint of their own.
    own_paint: HashMap<Text, HashSet<Text>>,
    /// The fixes on the glass of joints, which may be made again: they come last.
    on_glass: Vec<(Text, Text, LightArea, bool)>,
}

/// Brings the rooms of placed copy `key` from the prop as it was read before (`was`) to the prop as it is read now (`now`), once its parts
/// are there: what the user changed here stays, or goes back too (`force`, Revert). `added`: the parts that came into the copy in this step,
/// and `waiting`, those with the ones that came into copies still to be brought. `fixes`: those that were taken off before its parts were changed; they are made again as the copy is to
/// have them. `rooms_brought` does the rest, with what this gives: in between, copies of one prop are made again together (`Work::made_once`).
pub(crate) fn bring_rooms(w: &mut Work, key: &Text, was: &CachedProp, now: &CachedProp, [added, waiting]: [&[PartId]; 2], force: bool, fixes: &mut Lifted) -> Result<Option<Brought>, SohError> {
    let props = placed_props_of(w.companion());
    let Some(pp) = props.placed.get(key) else { return Ok(None) };
    let Some(here) = pp.room.clone() else { return Ok(None) };
    let start = w.rooms();
    let old_looks = Looks::of(w, was)?;
    let [names, given] = names_now(w, pp, &here, [was, now], waiting, force)?;
    rename_parts(w, added, &names)?;
    let mut placed = PlacedRoom { names: names.clone(), ..(*here).clone() };
    let pp = &PlacedProp { room: Some(Arc::new(placed.clone())), ..pp.clone() };
    let (Some(old), Some(new), Some(cached)) = (expected(w.companion(), pp, was)?, expected(w.companion(), pp, now)?, rooms_of_cache(now)) else { return Ok(None) };
    let mut own_paint: HashMap<Text, HashSet<Text>> = HashMap::new();
    for (k, h) in here.rooms.iter().filter(|_| !force) {
        let (Some(r), Some(o)) = (start.rooms.get(h), old.rooms.get(k)) else { continue };
        own_paint.insert(h.clone(), painted_here(w, [k, h], &old_looks, &to_room_here(&r.frame, &o.frame, &old.at)?)?);
    }
    let mut on_glass: Vec<(Text, Text, LightArea, bool)> = vec![];
    let (mut rooms, mut links, mut fresh): (Vec<Text>, Vec<Text>, Rooms) = (vec![], vec![], Rooms { shared: cached.shared.clone(), dimmed: cached.dimmed.clone(), ..Rooms::default() });
    // ---- the rooms
    for (k, n) in new.rooms.iter() {
        let Some(h) = here.rooms.get(k).filter(|h| start.rooms.get(h).is_some()) else {
            if force || here.rooms.get(k).is_none() {
                cached.rooms.get(k).into_iter().for_each(|r| fresh.rooms.insert(k.clone(), r.clone()));
            }
            continue;
        };
        let (r, o) = (w.room(h)?, old.rooms.get(k).unwrap_or(n));
        let stood = same_place(&r.frame, &o.frame);
        let next = followed(&r, o, n, force);
        if !force {
            let own = own_of(&r, o);
            let held: Vec<String> = own_of(n, o).into_iter().filter(|x| own.contains(x)).map(|x| x.name().to_owned()).collect();
            if !held.is_empty() {
                w.note(format!("{} keeps its own {} here, so the library's change of {} didn't reach it. Revert to saved room takes the library's version.", r.name, listed(&held), if held.len() == 1 && held[0] != "surfaces" && held[0] != "rules" { "it" } else { "them" }));
            }
        }
        let changed = !own_of(&next, &r).is_empty() || next.uses != r.uses || next.belongs != r.belongs;
        let goes = (force || stood) && !same_place(&r.frame, &n.frame);
        let mine = fixes.take(h);
        let dim = areas_of(&next).any(|l| l.light == crate::companion::InteriorLight::Dim);
        let mut lit = merged_fixes(&mine, &fixes_of(o), &fixes_of(n));
        // One that is new in the library is for a dim room.
        lit.retain(|l| dim || mine.iter().any(|x| x.group == l.group));
        if goes {
            move_hidden(w, h, &multiply(&n.frame, &invert_affine(&r.frame)?))?;
        }
        // The names of its areas have to be the ones that `names_now` says, whatever else is as it was.
        let named = areas_of(&next).map(|l| &l.group).eq(areas_of(&r).map(|l| &l.group));
        if !changed && named && !goes && mine.is_empty() && lit.is_empty() {
            continue;
        }
        // The parts' own following may have touched the record's list.
        let parts = w.room(h)?.parts.clone();
        w.set_room(h, RoomRecord { frame: if goes { n.frame } else { r.frame }, parts, ..next });
        for l in lit {
            let glass = l.fix.as_ref().and_then(|f| joint_of_glass(w.companion(), *f.of.first()?));
            match glass {
                Some(link) => {
                    let had = mine.iter().any(|x| x.group == l.group);
                    on_glass.push((h.clone(), link, l, had));
                },
                None => put_fix(w, h, l, &mine)?,
            }
        }
        rooms.push(h.clone());
    }
    if force {
        // A platform that was taken to another room of the ship is back in its own.
        let back: Vec<Text> = here.rooms.values().filter_map(|h| w.room(h).ok()).flat_map(|r| r.inside.clone()).collect();
        for (k, r) in w.rooms().rooms.iter().filter(|(k, r)| !here.rooms.values().any(|h| h == *k) && r.inside.iter().any(|i| back.contains(i))) {
            w.set_room(k, RoomRecord { inside: r.inside.iter().filter(|i| !back.contains(i)).cloned().collect(), ..(**r).clone() });
            rooms.push(k.clone());
        }
    }
    for (k, h) in here.rooms.iter().filter(|(k, _)| new.rooms.get(k).is_none()) {
        placed.rooms.remove(k);
        if let Some(r) = start.rooms.get(h) {
            w.note(format!("{} is no longer in the saved room {}, so it stays here as a room of this ship.", r.name, now.name));
        }
    }
    // ---- the joints
    for (k, n) in new.links.iter() {
        let Some(h) = here.links.get(k).filter(|h| start.links.get(h).is_some()) else {
            if force || here.links.get(k).is_none() {
                cached.links.get(k).into_iter().for_each(|l| fresh.links.insert(k.clone(), l.clone()));
            }
            continue;
        };
        let l = w.link(h)?;
        let mine = old.links.get(k).is_some_and(|o| !same_joint(&l, o));
        // A door that was deleted here and is back hangs in its joint again.
        if same_joint(&l, n) && (!force || l.part == n.part) {
            continue;
        }
        if mine && !force {
            if old.links.get(k).is_some_and(|o| !same_joint(o, n)) {
                w.note(format!("{} changed here, so the library's change didn't reach it. Revert to saved room takes the library's version.", joint_words(&start, &l)));
            }
            continue;
        }
        heal_cuts(w, h)?;
        if l.kind == RoomLinkKind::Window {
            // Its glass has the old wall's shape.
            w.rebuild(h, &[], &[])?;
        }
        let l = w.link(h)?;
        let mut next = RoomLink { parts: vec![], ..(**n).clone() };
        next.parts = parts_from(&w.rooms(), &l, &next)?;
        w.set_link(h, next);
        change_made(w, h, |m| m.cuts.clear())?;
        links.push(h.clone());
    }
    for (k, h) in here.links.iter().filter(|(k, _)| new.links.get(k).is_none()) {
        placed.links.remove(k);
        let Ok(l) = w.link(h) else { continue };
        if !force && old.links.get(k).is_some_and(|o| !same_joint(&l, o)) {
            w.note(format!("{} is no longer in the saved room {}, but changed here, so it stays.", joint_words(&start, &l), now.name));
            continue;
        }
        remove_link(w, h)?;
    }
    // ---- the parts that Drydock keeps for them
    if force {
        let theirs = Theirs::of(w.design(), now, &new.at)?;
        let (ids, palette) = (ids_here(pp, now), cached_palette(now));
        let placing = Placing { at: &new.at, ids: &ids, names: &names, palette: Some(&palette), known: &placed.rooms };
        let members: HashSet<PartId> = pp.parts.iter().map(|x| x.id).collect();
        for (k, h) in here.rooms.iter().filter(|(k, _)| new.rooms.get(k).is_some()) {
            if w.room(h).is_ok() && hand_back(w, h, &theirs, k, &cached.hidden, &placing, &members)? && !rooms.contains(h) {
                rooms.push(h.clone());
            }
        }
        for (k, h) in here.links.iter().filter(|(k, _)| new.links.get(k).is_some()) {
            if w.link(h).is_ok() && hand_back(w, h, &theirs, k, &cached.hidden, &placing, &members)? && !links.contains(h) {
                links.push(h.clone());
            }
        }
    }
    // ---- what the library has more of now
    if !fresh.rooms.is_empty() || !fresh.links.is_empty() {
        let of_these: HashSet<PartId> = fresh.rooms.values().flat_map(|r| r.parts.iter()).chain(fresh.links.values().flat_map(|l| l.parts.iter())).filter_map(|p| p.part).collect();
        fresh.hidden = cached.hidden.iter().filter(|p| of_these.contains(&p.id)).cloned().collect();
        // A room given back takes the name it had, unless another has it by now.
        let ids = ids_here(pp, now);
        let put = put_rooms(w, &fresh, &Placing { at: &new.at, ids: &ids, names: &names, palette: Some(&cached_palette(now)), known: &placed.rooms })?;
        for h in put.rooms.values() {
            let r = w.room(h)?;
            let others: HashSet<String> = w.rooms().rooms.iter().filter(|(k, _)| *k != h).map(|(_, r)| r.name.to_string().to_lowercase()).collect();
            if others.contains(&r.name.to_string().to_lowercase()) {
                let name = super::make::free_name(w, &r.name);
                w.set_room(h, RoomRecord { name, ..(*r).clone() });
            }
        }
        rooms.extend(put.rooms.values().cloned());
        links.extend(put.links.values().cloned());
        put.rooms.iter().for_each(|(k, h)| placed.rooms.insert(k.clone(), h.clone()));
        put.links.iter().for_each(|(k, h)| placed.links.insert(k.clone(), h.clone()));
        // What stands in a room there, as a platform does, stands in it here too. The record of a room that was here already had no key for it until now.
        let came: Vec<Text> = put.rooms.values().cloned().collect();
        for (k, x) in cached.rooms.iter().filter(|(_, x)| x.inside.iter().any(|i| put.rooms.get(i).is_some())) {
            let Some(h) = placed.rooms.get(k).cloned() else { continue };
            let Ok(r) = w.room(&h) else { continue };
            let mut inside: Vec<Text> = x.inside.iter().filter_map(|i| placed.rooms.get(i)).filter(|i| came.contains(i) || r.inside.contains(i)).cloned().collect();
            let own: Vec<Text> = r.inside.iter().filter(|i| !inside.contains(i) && w.room(i).is_ok()).cloned().collect();
            inside.extend(own);
            if inside != r.inside {
                w.set_room(&h, RoomRecord { inside, ..(*r).clone() });
            }
            if !rooms.contains(&h) {
                rooms.push(h);
            }
        }
        // A platform saved without the room it stood in stands in the one it comes to.
        let e = w.rooms();
        let alone: Vec<Text> = came.into_iter().filter(|k| host_of(&e, k).is_none()).collect();
        to_their_rooms(w, &alone)?;
    }
    if !rooms.is_empty() || !links.is_empty() {
        remake_beside(w, &start, Remake { rooms, links, ..Remake::default() })?;
    }
    Ok(Some(Brought { here, placed, given, new, old_looks, own_paint, on_glass }))
}

/// The rest of `bring_rooms`, on the parts as they are made: what stops people, the fixes on glass, and the paint.
pub(crate) fn rooms_brought(w: &mut Work, key: &Text, was: &CachedProp, now: &CachedProp, force: bool, b: Brought) -> Result<(), SohError> {
    let Brought { here, placed, given, new, old_looks, own_paint, on_glass } = b;
    bring_stops(w, key, was, now, force)?;
    let mut again: Vec<Text> = vec![];
    for (h, link, l, had) in on_glass {
        let glass = w.link(&link).ok().and_then(|x| glass_in(&x).next().map(|g| g.1));
        // A window that went took its fix along.
        let Some((Some(id), f)) = l.fix.as_ref().map(|f| (glass, f)) else { continue };
        let was = f.of.first().copied();
        let Some(fix) = f.through(&|x| Some(if Some(x) == was { id } else { x })) else { continue };
        let l = LightArea { fix: Some(fix), ..l };
        put_fix(w, &h, l.clone(), if had { std::slice::from_ref(&l) } else { &[] })?;
        if !again.contains(&h) {
            again.push(h);
        }
    }
    if !again.is_empty() {
        super::make::remake(w, &Remake { rooms: again.clone(), quiet: again, ..Remake::default() })?;
    }
    // ---- the paint, on the walls as they are now
    let new_looks = Looks::carried(w, now)?;
    if !(old_looks.0.is_empty() && new_looks.0.is_empty()) || force {
        for (k, h) in here.rooms.iter() {
            let (Ok(r), Some(n)) = (w.room(h), new.rooms.get(k)) else { continue };
            let to = to_room_here(&r.frame, &n.frame, &new.at)?;
            bring_paint(w, [k, h], own_paint.get(h).unwrap_or(&HashSet::new()), &new_looks, &to)?;
        }
    }
    if placed != *here {
        set_placed_room(w, key, placed);
    }
    // One of an area that the copy's own light kept out isn't there to be named.
    let there = names_taken(w.design(), w.companion(), &[]);
    let list: Vec<String> = given.iter().filter(|(_, x)| there.contains(&x.to_string().to_lowercase())).map(|(a, b)| format!("{a} is {b} here")).collect();
    if !list.is_empty() {
        w.note(format!("Names this copy took: {}.", list.join(", ")));
    }
    Ok(())
}

/// Says in the companion which rooms a placed copy is.
pub fn set_placed_room(w: &mut Work, key: &Text, room: PlacedRoom) {
    w.change_companion(|c| {
        let mut p: PlacedProps = c.props.as_deref().cloned().unwrap_or_default();
        if let Some(pp) = p.placed.get(key).cloned() {
            p.placed.insert(key.clone(), PlacedProp { room: Some(Arc::new(room)), ..pp });
            c.props = Some(Arc::new(p));
        }
    });
}

/// The rooms of a copy that stand partly outside the hull, or reach into another room: what the answer says after placing one. A draft for
/// the owner's text pass.
pub fn standing_notes(w: &mut Work, rooms: &[Text]) -> Result<(), SohError> {
    for k in rooms {
        let at = super::place::room_placed(w.design(), w.companion(), k)?;
        let r = w.room(k)?;
        let name = r.name.clone();
        if !at.outside_hull.is_empty() && super::room_hull::at_hull(&r) == super::room_hull::RoomHull::Trim {
            w.note(format!("Part of {name} is outside the hull there. Its plain walls and floor are cut to the hull; move it in, or make the hull larger."));
        }
        let others: Vec<String> = at.overlaps.iter().map(ToString::to_string).collect();
        if !others.is_empty() {
            w.note(format!("{name} shares some of its space with {}.", super::shape::listed(&others)));
        }
    }
    Ok(())
}

/// Copies rooms of this ship as they stand, with the parts that were copied already (`ids`), and has their hidden parts made. Walls and other
/// parts of theirs that the user changed by hand are copied as they are.
pub fn copy_rooms(w: &mut Work, keys: &[Text], shared: &[Text], m: &Mat4, ids: &HashMap<PartId, PartId>) -> Result<PlacedRoom, SohError> {
    let start = w.rooms();
    let (from, said) = lifted(w.design(), w.companion())?.unwrap_or_else(|| (w.design().clone(), w.companion().clone()));
    let mut ids = ids.clone();
    let within = said.rooms.iter().flat_map(|e| e.links.iter()).filter(|(_, l)| is_within(l, keys)).map(|(k, _)| k);
    let mut by_hand: BTreeSet<PartId> = BTreeSet::new();
    for k in keys.iter().chain(within) {
        by_hand.extend(users_of(&from, &said, k)?);
    }
    let mut free = NewIds::of(w.design());
    by_hand.retain(|id| !ids.contains_key(id));
    for of in by_hand {
        // The hull stays the ship's.
        let Some(p) = from.parts.held(of).filter(|p| p.ty != HULL) else { continue };
        let id = free.next(WHAT)?;
        w.add(&copy_part_as(p, id, WHAT, Some(m))?)?;
        w.made_from(id, of, m);
        ids.insert(of, id);
    }
    let ids = &ids;
    let r = rooms_of(&from, &said, keys, shared, &|id| ids.contains_key(&id), &identity())?;
    let d = w.design().clone();
    let names = copy_names(&d, w.companion(), &r, ids.keys().filter_map(|id| d.parts.held(*id)), None)?;
    let copies: Vec<PartId> = ids.values().copied().collect();
    rename_parts(w, &copies, &names)?;
    let out = put_rooms(w, &r, &Placing { at: m, ids, names: &names, palette: None, known: &Rec::new() })?;
    let new: Vec<Text> = out.rooms.values().cloned().collect();
    to_their_rooms(w, &new)?;
    remake_beside(w, &start, Remake { rooms: new.clone(), links: out.links.values().cloned().collect(), ..Remake::default() })?;
    say_nowhere(w, &new)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A wall 4 ft by 2, cut along either diagonal, with its picture slid along by `off`.
    fn wall(other: bool, off: f64) -> Option<Seen> {
        let p: [Vec3; 4] = [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 0.0, 2.0], [0.0, 0.0, 2.0]];
        let mut b = MeshBuilder::new(2, 2);
        for t in if other { [[0, 1, 3], [1, 2, 3]] } else { [[0, 1, 2], [0, 2, 3]] } {
            t.iter().for_each(|k: &usize| b.corner(p[*k], [0.0, -1.0, 0.0], [p[*k][0] / 4.0 + off, p[*k][2] / 4.0], &[0]));
            b.face(1, &[2, 5], &[], None);
        }
        Some(seen(&b.finish(None), &[0, 1]))
    }

    #[test]
    fn a_picture_that_was_slid_is_paint_of_the_users() {
        assert!(look_alike(&wall(false, 0.0), &wall(true, 0.0)) && look_alike(&wall(false, 0.0), &wall(true, 1.0)));
        assert!(!look_alike(&wall(false, 0.0), &wall(false, 0.25)) && !look_alike(&wall(false, 0.0), &None));
    }
}
