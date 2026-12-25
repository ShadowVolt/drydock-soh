// SPDX-License-Identifier: MIT
//! Route tests through the ship: by walking and ladders first, then with the lifts crew ride. The routes themselves are
//! `explain_route`'s (checks/diagnostics_pathing.rs), the game's own rule; nothing here is a second version of it.

use super::costs::LONG_ROUTE_FT;
use super::paths::places;
use super::walker::shut_doors;
use crate::build::rooms::num_setting;
use crate::checks::diagnostics_pathing::{explain_route, path_network, runs_into, RouteExplanation, RouteLegKind};
use crate::checks::kept::{changed, Kept, WHOLE};
use crate::companion::{Companion, DesignState, DoorIs, StatesApart, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::*;
use crate::format::parts::{Part, PartId, BIT_OMIT};
use crate::format::units::FEET_PER_METER;
use crate::geometry::movement::path_blocked;
use crate::geometry::obstruction::live_of;
use crate::geometry::paths::{closest_path_node, lift_stops};
use crate::geometry::state::flight_state;
use crate::geometry::voids::is_inside_stored_faces;
use crate::geometry::rasterise::lift_stop_meshes;
use crate::model::bodies::lift_stop_names;
use crate::model::body_common::describe_part;
use crate::model::commands::replace_parts;
use crate::model::state_parts::LIFT_ROOM_VOID;
use crate::rev::Rev;
use crate::vec3::Vec3;
use std::collections::BTreeMap;
use std::sync::Arc;

named! {
    /// What the game would take, since it goes by the fewest segments and a lift is one between any two stops.
    pub enum GameTakes { Walk = "walk", Lift = "lift" }
}

#[derive(Clone)]
pub struct ShipRoute {
    /// The route with no lift; and with crew lifts, when there are any.
    pub walk: RouteExplanation,
    pub with_lifts: Option<RouteExplanation>,
    /// The lifts the second one rides, by name.
    pub lifts: Vec<(PartId, Text)>,
    pub game_takes: Option<GameTakes>,
    /// A players-only lift, or a player space, that would close the break.
    pub players_only: Option<Text>,
    /// A door on the way that whoever walks it comes up against shut: the game's route goes through it all the same.
    pub stopped_at: Option<PartId>,
    /// What a path on the way runs into, by the check `path-through-solid`: the game's route goes over that path all the same.
    pub runs_into: Option<PartId>,
    /// Sentences: information, never a problem to clear.
    pub notes: Vec<String>,
}

pub fn route_in_ship(d: &Arc<Design>, c: &Arc<Companion>, from: &Vec3, to: &Vec3, s: Option<&DesignState>) -> Result<ShipRoute, SohError> {
    let s = s.unwrap_or(flight_state());
    let crewed = crew_lifts(d)?;
    let walk = explain_route(&without(d, &crewed)?, from, to, Some(s))?;
    let with_lifts = if crewed.is_empty() { None } else { Some(explain_route(d, from, to, Some(s))?) };
    let mut out = ShipRoute { walk, with_lifts, lifts: vec![], game_takes: None, players_only: None, stopped_at: None, runs_into: None, notes: vec![] };
    if let Some(r) = out.with_lifts.as_ref().filter(|r| r.ok) {
        for l in r.legs.iter().filter(|l| l.kind == RouteLegKind::Lift) {
            let Some(id) = l.part_id.filter(|id| out.lifts.iter().all(|x| x.0 != *id)) else { continue };
            out.lifts.push((id, lift_name(d, c, id)));
            if let Some(note) = waits(d, c, s, id, &l.from)? {
                out.notes.push(note);
            }
        }
    }
    // With every lift in, the route is the one the game takes: fewest segments, and a lift is one.
    out.game_takes = if !out.lifts.is_empty() { Some(GameTakes::Lift) } else if out.walk.ok { Some(GameTakes::Walk) } else { None };
    let names = out.lifts.iter().map(|l| l.1.to_string()).collect::<Vec<_>>().join(" and ");
    if out.walk.ok && !out.lifts.is_empty() {
        out.notes.push(format!("There is a way on foot, but in the game crew take {names}: that has fewer legs."));
    } else if !out.lifts.is_empty() {
        out.notes.push(format!("This way needs {names}."));
    }
    let taken = out.with_lifts.as_ref().filter(|r| r.ok).unwrap_or(&out.walk);
    let long: f64 = taken.legs.iter().map(|l| l.length_ft).sum();
    if taken.ok && long > LONG_ROUTE_FT {
        out.notes.push(format!("This way is {} m long.", (long / FEET_PER_METER).round()));
    }
    out.stopped_at = stopped_at(d, taken, s)?;
    if let Some(p) = out.stopped_at.and_then(|id| d.parts.held(id)) {
        out.notes.push(format!("People stop at {}: it is shut, it doesn't open for someone who comes near, and the path through it isn't tied to it.", describe_part(p)));
    }
    for l in taken.legs.iter().filter(|l| taken.ok && l.kind == RouteLegKind::Walk) {
        let Some(path) = l.part_id.and_then(|id| d.parts.held(id)) else { continue };
        if let Some(hit) = runs_into(d, path, s)?.filter(|x| Some(x.part.id) != out.stopped_at) {
            out.runs_into = Some(hit.part.id);
            out.notes.push(format!("People run into {}: the crew path there goes through it.", describe_part(&hit.part)));
            break;
        }
    }
    if !taken.ok {
        out.players_only = closes(d, c, from, to, s)?;
        if let Some(name) = &out.players_only {
            out.notes.push(format!("{name} would join the two, but it is for players only. Let crew use it, or add stairs, a ladder or a ramp."));
        }
    }
    Ok(out)
}

/// The first door along a way that stays shut before whoever walks it. The game lays a route over a path whatever door is across it, and a walker
/// opens only the door that their path is tied to, in whichever state (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:8043-8067,
/// OpenShoresMain@063e763 src/lib/atom/entities/actors/dasentient.cpp:4273-4281). One who can't unlock a door gets no path tied to a locked one.
fn stopped_at(d: &Arc<Design>, r: &RouteExplanation, s: &DesignState) -> Result<Option<PartId>, SohError> {
    for l in r.legs.iter().filter(|l| r.ok && l.kind == RouteLegKind::Walk) {
        let Some(path) = l.part_id.and_then(|id| d.parts.held(id)) else { continue };
        let tied = |id: PartId| num_setting(path, "assoc_part") == Some(f64::from(id.0));
        for x in shut_doors(d, &l.from, &l.to, s)?.into_iter().filter(|x| !tied(x.door)) {
            // One that stands inside a room's walked space stops nobody: the game asks no door of a step there.
            let mut one = StatesApart { doors: Default::default(), lifts: Default::default() };
            one.doors.insert(x.door, DoorIs::Closed);
            if path_blocked(d, &l.from, &l.to, &DesignState { apart: Some(one.kept()), ..*flight_state() })? {
                return Ok(Some(x.door));
            }
        }
    }
    Ok(None)
}

/// The lifts with a segment in the game's network: two stops or more that crew can use.
fn crew_lifts(d: &Arc<Design>) -> Result<Vec<PartId>, SohError> {
    let mut stops: BTreeMap<PartId, usize> = BTreeMap::new();
    for x in lift_stops(d)?.into_iter().filter(|x| x.linked) {
        *stops.entry(x.lift_id).or_default() += 1;
    }
    Ok(stops.into_iter().filter(|x| x.1 > 1).map(|x| x.0).collect())
}

/// The design with some parts left out, as the game leaves an omitted one out. Never saved. Kept for the design it was made of: the network and what is solid are
/// kept on it, and Crew asks for a route from each berth.
fn without(d: &Arc<Design>, ids: &[PartId]) -> Result<Arc<Design>, SohError> {
    static KEPT: Kept<Arc<Design>, (Rev, u64)> = Kept::new(2);
    if ids.is_empty() {
        return Ok(d.clone());
    }
    // Which lifts crew ride follows from the design, so its number says it all.
    KEPT.get_or((WHOLE, d.rev.0), changed(d, &[]), || Ok(left_out(d, ids)))
}

fn left_out(d: &Arc<Design>, ids: &[PartId]) -> Arc<Design> {
    let out: Vec<Arc<Part>> = ids
        .iter()
        .filter_map(|id| d.parts.held(*id))
        .map(|p| {
            let mut header = p.header.clone();
            header.bits |= BIT_OMIT;
            Arc::new(p.with_header(header))
        })
        .collect();
    replace_parts(d, &out)
}

fn lift_name(d: &Arc<Design>, c: &Arc<Companion>, id: PartId) -> Text {
    if let Some(n) = c.names.get(&id) {
        return n.clone();
    }
    let group = d.parts.held(id).map(|p| crate::build::rooms::group_text(p)).filter(|g| !g.is_empty());
    Text::from(group.unwrap_or_else(|| format!("lift {id}")))
}

/// What a crew member boarding at a place waits for, when the lift is set to stand at another stop.
fn waits(d: &Arc<Design>, c: &Arc<Companion>, s: &DesignState, id: PartId, at: &Vec3) -> Result<Option<String>, SohError> {
    let (Some(is), Some(p)) = (s.apart.and_then(|a| a.lifts.get(&id)), d.parts.held(id)) else { return Ok(None) };
    let meshes = lift_stop_meshes(p, Some(LIFT_ROOM_VOID))?;
    let here = lift_stop_names(p).zip(&meshes).find(|(_, m)| is_inside_stored_faces(m, at)).map(|x| Text::from_units(x.0));
    Ok(here.filter(|h| h != is).map(|h| format!("{} stands at {is}, so crew at {h} call it and wait.", lift_name(d, c, id))))
}

/// The one players-only lift or player space that, crossed, would join two places: told by the network's pieces on its two sides.
fn closes(d: &Arc<Design>, c: &Arc<Companion>, from: &Vec3, to: &Vec3, s: &DesignState) -> Result<Option<Text>, SohError> {
    let (Some(a), Some(b)) = (closest_path_node(d, from, Some(s))?, closest_path_node(d, to, Some(s))?) else { return Ok(None) };
    let net = path_network(d, s)?;
    let (a, b) = (net.piece_of[a as usize], net.piece_of[b as usize]);
    if a == b {
        return Ok(None);
    }
    let crewed = crew_lifts(d)?;
    for p in live_of(d, &[LIFT]).into_iter().filter(|p| !crewed.contains(&p.id)) {
        // A door by each stop, and the piece people come to that door from.
        let mut pieces = vec![];
        for name in lift_stop_names(p) {
            for door in live_of(d, &[DOOR]).into_iter().filter(|x| crate::model::bodies::door_stop_name(x) == &name[..]) {
                for at in crate::model::state_parts::decode_door(door)?.switches.into_iter().flatten() {
                    pieces.extend(closest_path_node(d, &at, Some(s))?.map(|n| net.piece_of[n as usize]));
                }
            }
        }
        if pieces.contains(&a) && pieces.contains(&b) {
            return Ok(Some(lift_name(d, c, p.id)));
        }
    }
    let Some(e) = &c.rooms else { return Ok(None) };
    for (k, r) in e.rooms.iter().filter(|(_, r)| !r.crew) {
        // The paths of the doors into it end on both pieces.
        let mut pieces = vec![];
        for at in super::paths::fixed_joints(d, c, k)? {
            let near = net.g.nodes.iter().find(|n| crate::vec3::distance(&n.at, &at) < 1e-3);
            pieces.extend(near.map(|n| net.piece_of[n.id as usize]));
        }
        if pieces.contains(&a) && pieces.contains(&b) {
            return Ok(Some(r.name.clone()));
        }
    }
    Ok(None)
}

/// What depends on a lift: the berths and stations that can't reach the network's main piece on foot, the one with the most berths.
#[derive(Clone)]
pub struct LiftDependents {
    pub lift: PartId,
    /// Players only, so these are stranded.
    pub players: bool,
    pub berths: f64,
    pub stations: f64,
    pub spots: Vec<PartId>,
}

pub fn lift_dependents(d: &Arc<Design>) -> Result<Vec<LiftDependents>, SohError> {
    let crewed = crew_lifts(d)?;
    let afoot = without(d, &crewed)?;
    let net = path_network(&afoot, flight_state())?;
    let is_berth = |id: &PartId| d.parts.held(*id).is_some_and(|p| (BERTH_CAPT..=BERTH_TROOP).contains(&p.ty));
    let mut at: Vec<(PartId, i32)> = vec![];
    for (id, loc) in places(d)? {
        if at.last().is_none_or(|x| x.0 != id) {
            at.push((id, closest_path_node(&afoot, &loc, None)?.map_or(-1, |n| net.piece_of[n as usize])));
        }
    }
    let mut berths: BTreeMap<i32, (usize, usize)> = BTreeMap::new();
    for (id, piece) in at.iter().filter(|x| x.1 >= 0) {
        let x = berths.entry(*piece).or_default();
        (x.0, x.1) = (x.0 + usize::from(is_berth(id)), x.1 + 1);
    }
    // The first of equals.
    let Some(main) = berths.iter().rev().max_by_key(|x| *x.1).map(|x| *x.0) else { return Ok(vec![]) };
    let mut out = vec![];
    for lift in live_of(d, &[LIFT]) {
        // The pieces a lift touches: where its stops' doors are reached from.
        let mut touches = vec![];
        for name in lift_stop_names(lift) {
            for door in live_of(d, &[DOOR]).into_iter().filter(|x| crate::model::bodies::door_stop_name(x) == &name[..]) {
                for loc in crate::model::state_parts::decode_door(door)?.switches.into_iter().flatten() {
                    touches.extend(closest_path_node(&afoot, &loc, None)?.map(|n| net.piece_of[n as usize]));
                }
            }
        }
        let spots: Vec<PartId> = at.iter().filter(|(_, p)| *p != main && *p >= 0 && touches.contains(p)).map(|x| x.0).collect();
        if spots.is_empty() {
            continue;
        }
        let beds = spots.iter().filter(|id| is_berth(id)).count();
        out.push(LiftDependents { lift: lift.id, players: !crewed.contains(&lift.id), berths: beds as f64, stations: (spots.len() - beds) as f64, spots });
    }
    Ok(out)
}
