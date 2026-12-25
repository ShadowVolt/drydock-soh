// SPDX-License-Identifier: MIT
//! Which parts go with a station, console or turret when it is moved (build/station-sets.ts): the ones near its screen or
//! its operator, in its own room, with the companion's adds and removes applied.

use crate::build::clearances::clearances_ft::OPERATOR_STAND_DISTANCE_FT;
use crate::build::crew_spots::{crew_spots, gunner_screen, own_mesh, CrewSpotKind, BERTHS};
use crate::build::rooms::group_text;
use crate::checks::geometry_checks::screen_center;
use crate::companion::index::{stale_station_entries, StaleEntryWhere};
use crate::format::errors::guarded;
use crate::format::part_types::{MESH, ROOM, ROOM_VOID, TURRET};
use crate::format::parts::{part_family, Family, Part, PartKind};
use crate::geometry::obstruction::live_parts;
use crate::geometry::state::flight_state;
use crate::geometry::voids::{void_containing, VoidKind};
use crate::js::jsnum::{js_max, js_min};
use crate::model::state_parts::decode_turret;
use crate::model::transform::can_transform;
use crate::vec3::{box_of, distance_hypot, Vec3};
use std::collections::{BTreeMap, HashSet};
use crate::build::crew_spots::CrewSpot;
use crate::companion::Companion;
use crate::companion::index::StaleEntry;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::format::units::FEET_PER_METER;
use crate::planned::Makers;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// How near a part's box center must be to a station's screen center or crew spot to join its set: the community's median standing distance from screen to operator, 3.5 ft (CLEARANCES.operatorStandDistanceFt).
pub fn set_reach_ft() -> f64 {
    OPERATOR_STAND_DISTANCE_FT
}

/// The longest side a part's box may have and still join a set: 3 m.
pub const SET_PART_MAX_FT: f64 = 3.0 * FEET_PER_METER;

#[derive(Clone)]
pub struct StationSet {
    /// The station, console or turret the set is built round.
    pub station: PartId,
    /// What `station` is: a station or console, or a turret.
    pub kind: StationSetKind,
    /// The station first, then the other parts by ascending id, with the companion's adds and removes applied.
    pub members: Vec<PartId>,
    /// What the rule gives, the station left out, by id, before the companion.
    pub derived: Vec<PartId>,
    /// Parts the companion put in that the rule didn't, by id.
    pub added: Vec<PartId>,
    /// Parts the rule gave that the companion took out, by id.
    pub removed: Vec<PartId>,
    /// The station's operator, the console's seated user or the turret's gunner (not a medic's patient); null when it has none.
    pub spot: Option<CrewSpot>,
}

named! {
    pub enum StationSetKind {
        Station = "station",
        Turret = "turret",
    }
}

#[derive(Clone)]
pub struct StationSetsResult {
    pub sets: Vec<StationSet>,
    pub stale: Vec<StaleEntry>,
}

#[derive(Clone)]
pub struct TurretSetSidesResult {
    pub screen: Vec<PartId>,
    pub gunner: Vec<PartId>,
}

/// Every station's, console's and turret's set, by its id, with the companion's adds and removes applied, and the companion's station-set entries that can't be applied.
pub fn station_sets(d: &Arc<Design>, companion: Option<&Arc<Companion>>) -> Result<StationSetsResult, SohError> {
    let (anchors, derived) = derive(d)?;
    let mut stale: Vec<StaleEntry> = match companion {
        Some(c) => stale_station_entries(d, c)?.into_iter().filter(|e| e.where_ == StaleEntryWhere::StationSets).collect(),
        None => vec![],
    };
    let kind = |id: PartId| anchors.iter().find(|a| a.part.id == id).map(|a| if is_turret(&a.part) { StationSetKind::Turret } else { StationSetKind::Station });
    let stuck = |id: &&PartId| !d.parts.held(**id).is_some_and(|p| can_transform(p));
    let mut entries: Vec<(PartId, &crate::companion::StationSet)> = vec![];
    for (&id, e) in companion.iter().flat_map(|c| c.station_sets.iter()) {
        let key = crate::companion::Text::from(id.to_string());
        if stale.iter().any(|s| s.key == key) {
            continue;
        }
        let why = if kind(id).is_none() {
            format!("part {id} isn't a station, console or turret the design holds")
        } else if let Some((x, k)) = e.add.iter().find_map(|x| kind(*x).map(|k| (x, k))) {
            format!("part {x} is a {} with a set of its own", if k == StationSetKind::Turret { "turret" } else { "station or console" })
        } else if let Some(x) = e.add.iter().find(stuck) {
            format!("part {x} can't be moved with the set")
        } else if e.remove.contains(&id) {
            "a station can't be taken out of its own set".to_owned()
        } else {
            entries.push((id, e));
            continue;
        };
        stale.push(StaleEntry { where_: StaleEntryWhere::StationSets, key, missing: vec![], text: format!("The station set override for part {id} can't be applied: {why}.") });
    }
    let number = |k: &crate::companion::Text| k.as_str().map_or(f64::NAN, crate::js::jsnum::parse_js_number);
    stale.sort_by(|a, b| number(&a.key).total_cmp(&number(&b.key)));
    // Each part's set: the rule's, then the adds (the lower station id first, so it keeps a part two entries add), then each
    // entry's removes from its own set.
    let mut owner: BTreeMap<PartId, PartId> = derived.iter().flat_map(|(a, ids)| ids.iter().map(|id| (*id, *a))).collect();
    let mut added_by: BTreeMap<PartId, PartId> = BTreeMap::new();
    for (a, e) in &entries {
        for id in &e.add {
            added_by.entry(*id).or_insert(*a);
        }
    }
    owner.extend(added_by.iter().map(|(id, a)| (*id, *a)));
    let mut removed: BTreeMap<PartId, Vec<PartId>> = BTreeMap::new();
    for (a, e) in &entries {
        for id in &e.remove {
            if owner.get(id) == Some(a) && !added_by.contains_key(id) {
                owner.remove(id);
            }
            if derived.get(a).is_some_and(|own| own.contains(id)) {
                removed.entry(*a).or_default().push(*id);
            }
        }
    }
    let mut rests: BTreeMap<PartId, Vec<PartId>> = BTreeMap::new();
    for (id, a) in owner {
        rests.entry(a).or_default().push(id);
    }
    let sets = anchors
        .into_iter()
        .map(|x| {
            let a = x.part.id;
            let own = derived.get(&a).cloned().unwrap_or_default();
            let rest = rests.remove(&a).unwrap_or_default();
            let mut out: Vec<PartId> = removed.remove(&a).unwrap_or_default().into_iter().filter(|id| !rest.contains(id)).collect();
            out.sort_unstable();
            StationSet {
                station: a,
                kind: if is_turret(&x.part) { StationSetKind::Turret } else { StationSetKind::Station },
                members: std::iter::once(a).chain(rest.iter().copied()).collect(),
                added: rest.iter().copied().filter(|id| !own.contains(id)).collect(),
                removed: out,
                derived: own,
                spot: x.spot,
            }
        })
        .collect();
    Ok(StationSetsResult { sets, stale })
}

/// The set part `partId` is a member of (its own, for a station, console or turret); null when it is in none.
pub fn station_set_of(d: &Arc<Design>, part_id: PartId, companion: Option<&Arc<Companion>>) -> Result<Option<StationSet>, SohError> {
    Ok(station_sets(d, companion)?.sets.into_iter().find(|s| s.members.contains(&part_id)))
}

/// Which side of turret `id`'s own set each member (the turret left out) is on, by id: the gunner screen's side, the
/// members whose box center is nearer the center of the gunner screen's box than the gunner's place (the two points the
/// set is built round), and the gunner's side, the rest. A tie goes to the screen; with no gunner screen every member is
/// on the gunner's side, and a member with no faces goes with the screen when the turret has one. Moving one piece of a
/// turret (build/turret-pieces.ts) brings that piece's side, so a seat stays under its gunner while the screen moves, and
/// the set the rule gives afterwards is the one it gave before. Drydock's own rule. Null when `id` is no turret with a
/// set here.
pub fn turret_set_sides(d: &Arc<Design>, id: PartId, companion: Option<&Arc<Companion>>) -> Result<Option<TurretSetSidesResult>, SohError> {
    let set = station_sets(d, companion)?.sets.into_iter().find(|x| x.station == id && x.kind == StationSetKind::Turret);
    let (Some(set), Some(p)) = (set, d.parts.held(id).filter(|p| is_turret(p))) else { return Ok(None) };
    let screen = guarded(|| gunner_screen(p), None)?;
    let spot = guarded(|| Ok(crew_spots(d, Some(id))?.into_iter().find(|x| x.kind != CrewSpotKind::Patient)), None)?;
    let place = spot.map(|s| s.at).or_else(|| gunner_place(p));
    let mut out = TurretSetSidesResult { screen: vec![], gunner: vec![] };
    for m in set.members.into_iter().filter(|m| *m != id) {
        let middle = d.parts.held(m).and_then(|q| middle_and_longest(q)).map(|b| b.0);
        let on_screen = screen.is_some_and(|s| match (middle, place) {
            (Some(c), Some(p)) => distance_hypot(&c, &s) <= distance_hypot(&c, &p),
            _ => true,
        });
        if on_screen { &mut out.screen } else { &mut out.gunner }.push(m);
    }
    Ok(Some(out))
}

/// How far above a crew spot its room is looked for, as the game finds a station's room (crew_spots.rs gravity_up_at).
const ROOM_TEST_RISE_FT: f64 = 0.5;

fn is_turret(p: &Part) -> bool {
    p.ty == TURRET && p.kind() == PartKind::State
}

fn is_anchor(p: &Part) -> bool {
    matches!(part_family(p.ty), Some(Family::Station | Family::Console)) || is_turret(p)
}

/// A type that may join a set: Mesh, a screen or icon other than a berth, or a post. Barriers stay out (the owner's
/// ruling, 2026-12-02; a Barrier can also be a floor, a step or a ramp). A companion `add`
/// can still put one in a set.
fn joinable(ty: u8) -> bool {
    ty == MESH
        || match part_family(ty) {
            Some(Family::Screen | Family::Icon) => !BERTHS.contains(&ty),
            f => f == Some(Family::Post),
        }
}

/// The center and longest side of the box round a part's faces; None for a part with none.
fn middle_and_longest(p: &Part) -> Option<(Vec3, f64)> {
    let b = box_of(own_mesh(p)?.shape.pos.view().iter())?;
    let side = |k: usize| b.max[k] - b.min[k];
    Some((std::array::from_fn(|k| (b.min[k] + b.max[k]) / 2.0), js_max(js_max(side(0), side(1)), side(2))))
}

struct Anchor {
    part: Arc<Part>,
    screen: Option<Vec3>,
    spot: Option<CrewSpot>,
    place: Option<Vec3>,
    rooms: Vec<String>,
    void: Option<PartId>,
}

/// The gunner's place, m_GunnerLocation, which crew_spots gives no spot for when the turret has no gunner screen.
fn gunner_place(p: &Part) -> Option<Vec3> {
    decode_turret(p).ok().map(|b| b.gunner_location)
}

fn room_at(d: &Arc<Design>, at: &Vec3) -> Result<Option<Arc<Part>>, SohError> {
    guarded(|| void_containing(d, at, flight_state(), Some(&[VoidKind::Room]), None), None)
}

/// The rule without the companion: each anchor and the parts it takes.
fn derive(d: &Arc<Design>) -> Result<(Vec<Anchor>, BTreeMap<PartId, Vec<PartId>>), SohError> {
    let live = live_parts(d);
    let room_names: HashSet<String> = live.iter().filter(|p| p.ty == ROOM || p.ty == ROOM_VOID).map(|p| group_text(p)).filter(|g| !g.is_empty()).collect();
    let mut spots: BTreeMap<PartId, CrewSpot> = BTreeMap::new();
    for s in crew_spots(d, None)? {
        if s.kind != CrewSpotKind::Patient {
            spots.entry(s.part_id).or_insert(s);
        }
    }
    let mut anchors = vec![];
    for p in live.iter().filter(|p| is_anchor(p)) {
        let turret = is_turret(p);
        let screen = if turret { guarded(|| gunner_screen(p), None)? } else { screen_center(p) };
        let spot = spots.remove(&p.id);
        let place = spot.as_ref().map(|s| s.at).or_else(|| if turret { gunner_place(p) } else { None });
        // The anchor's own rooms: its group when that names a room, and the room it stands in (found above its crew spot, or
        // at its screen when it has no spot).
        let mut rooms: Vec<String> = vec![group_text(p)];
        rooms.retain(|g| room_names.contains(g));
        let room = match place.or(screen) {
            Some(at) => room_at(d, &[at[0], at[1], at[2] + ROOM_TEST_RISE_FT])?,
            None => None,
        };
        rooms.extend(room.iter().map(|v| group_text(v)).filter(|g| !g.is_empty()));
        anchors.push(Anchor { part: p.clone(), screen, spot, place, rooms, void: room.map(|v| v.id) });
    }
    anchors.sort_by_key(|a| a.part.id);
    let mut derived: BTreeMap<PartId, Vec<PartId>> = anchors.iter().map(|a| (a.part.id, vec![])).collect();
    for p in &live {
        if is_anchor(p) || !joinable(p.ty) || !can_transform(p) {
            continue;
        }
        let Some((center, _)) = middle_and_longest(p).filter(|b| b.1 <= SET_PART_MAX_FT) else { continue };
        let group = group_text(p);
        // The room the part's box center lies in, if any (looked up once, and only when some anchor is near).
        let mut in_room: Option<Option<Arc<Part>>> = None;
        let (mut best, mut gap) = (None, f64::INFINITY);
        for a in &anchors {
            let to = |q: Option<Vec3>| q.map_or(f64::INFINITY, |q| distance_hypot(&center, &q));
            let near = js_min(to(a.screen), to(a.place));
            if near > set_reach_ft() {
                continue;
            }
            // Where the part sits decides before its group does: inside the station's own room it joins whatever its group
            // names, inside any other room it stays out; in no room, a group naming a room other than the station's leaves it
            // out.
            let room = match &in_room {
                Some(r) => r,
                None => in_room.insert(room_at(d, &center)?),
            };
            let out = match room {
                Some(room) => a.void != Some(room.id) && !a.rooms.contains(&group_text(room)),
                None => room_names.contains(&group) && !a.rooms.contains(&group),
            };
            // Anchors are met by ascending id, so a tie keeps the lower id.
            if !out && near < gap {
                (best, gap) = (Some(a.part.id), near);
            }
        }
        if let Some(ids) = best.and_then(|a| derived.get_mut(&a)) {
            ids.push(p.id);
        }
    }
    derived.values_mut().for_each(|ids| ids.sort_unstable());
    Ok((anchors, derived))
}
