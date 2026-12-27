// SPDX-License-Identifier: MIT
//! The checks about people and what they ride in (checks.rs, lane 5): where they leave the ship, seats they can't arrive at, floors
//! nobody meant, launchers, runways and parking. None suggests a berth, or says anything of one that stands on a station.

use super::checks::or_say;
use super::aboard::overboard;
use super::bays::{launchers_for_door, PARKS_OVER_FT};
use super::edges::has_hull;
use super::extent::walked_space;
use super::floors::G_ZERO;
use super::inside::{cut_from, CUT_OFF_FT};
use super::paths::{crew_walk, places, walked_ids};
use super::platforms::{out_of_room, platform_of};
use super::walker::room_of_place;
use super::work::Work;
use crate::build::hull::kernel::closest_on_tri;
use crate::build::rooms::{list_mesh, num_setting};
use crate::checks::diagnostics_pathing::up_of;
use crate::checks::geometry_checks::screen_center;
use crate::checks::problem::{designer, Problem, Severity};
use crate::checks::report::launch_line;
use crate::companion::{Companion, GearIs, OwnedJob, RoomRecord, Space, Walked};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::*;
use crate::format::parts::{Part, PartId};
use crate::format::units::FEET_PER_METER;
use crate::geometry::obstruction::{is_inside_hull, live_of, obstruction_model};
use crate::geometry::paths::{closest_path_node, path_graph};
use crate::geometry::rasterise::{mesh_tris, tri_normal, Tri};
use crate::geometry::state::flight_state;
use crate::geometry::voids::{is_inside_void, void_containing, VoidKind};
use crate::mesh::Mesh;
use crate::model::edit::State;
use crate::model::mat4::{apply_point, invert_affine};
use crate::vec3::{add_scaled, cross, distance, dot, scale, sub, Vec3};
use std::collections::HashSet;
use std::sync::Arc;

/// A floor this far over the room's own, and smaller than this, wasn't meant.
const OVER_FT: f64 = 0.25;
const SMALL_SQ_FT: f64 = 12.0;
/// A walked part follows a curved floor by flats and in cells, so it may be this far off.
const DRAWN_FT: f64 = 0.5;

fn found(id: &str, severity: Severity, title: &str, detail: String, fix: &str, parts: &[PartId], points: Vec<Vec3>) -> Problem {
    Problem { points: (!points.is_empty()).then_some(points), ..designer(id, severity, title.to_owned(), detail, fix.to_owned(), parts) }
}

pub fn people_problems(d: &Arc<Design>, c: &Arc<Companion>) -> Result<Vec<Problem>, SohError> {
    let mut out = vec![];
    // Without a hull there is no ship to leave yet.
    for (key, r) in c.rooms.iter().filter(|_| has_hull(d)).flat_map(|e| e.rooms.iter()) {
        let mut off = vec![];
        or_say(Some(r), &mut out, |_| { off = overboard(d, c, key)?; Ok(()) })?;
        if off.is_empty() {
            continue;
        }
        let (landed, flying): (Vec<_>, Vec<_>) = off.iter().partition(|o| o.state.gear == GearIs::Extended);
        let when = match (flying.is_empty(), landed.is_empty()) {
            (false, false) => "",
            (true, _) => " when landed",
            _ => " in flight",
        };
        // Outside on a hull with no walked space players may mean to step off.
        let severity = if r.walked == Walked::Nowhere { Severity::Note } else { Severity::Warning };
        let detail = format!("In {} people leave the ship at {} of the places tried{when}. In flight they are left behind.", r.name, off.len());
        out.push(found("walked-off-ship", severity, "People here leave the ship", detail, "Add Outer Barrier puts a barrier round the room.", &walked_ids(r), off.iter().map(|o| o.at).collect()));
    }
    for (key, r) in c.rooms.iter().flat_map(|e| e.rooms.iter()).filter(|(_, r)| r.walked != Walked::Nowhere && r.inside.is_empty()) {
        let theirs = if let Some(Space::Parts(ids)) = walked_space(r) { &ids[..] } else { &[] };
        if walked_ids(r).iter().chain(theirs).any(|id| d.parts.held(*id).is_some_and(|p| p.ty == ROOM_VOID)) {
            continue;
        }
        // A platform outside its room has no parts, and is told as that (checks_places.rs).
        if platform_of(r).is_some() && !out_of_room(&Work::reading(&State::new(d.clone(), c.clone()))?, key)?.is_empty() {
            continue;
        }
        let parts: Vec<PartId> = super::contents::own_parts(r).into_iter().filter(|id| d.parts.held(*id).is_some()).collect();
        let detail = format!("{} is a room for people, and no walkable space of it is in the ship. For the game there is no room there: no floor holds anybody, and nothing in it has air or gravity.", r.name);
        out.push(found("room-not-walked", Severity::Error, "Nobody can walk in this room", detail, "Undo what took its walkable space away, or fit it to the room again. If the room is only to look at, set it to have no walkable space.", &parts, vec![[r.frame[3], r.frame[7], r.frame[11]]]));
    }
    seat_arrival(d, &mut out)?;
    for (key, r) in c.rooms.iter().flat_map(|e| e.rooms.iter()) {
        // As people walk it: a flight within the room was drawn too.
        or_say(Some(r), &mut out, |out| {
            let cut = if r.inside.is_empty() { vec![] } else { cut_from(d, c, key)? };
            floors_not_meant(d, &super::shape::walked_record(c, key, r)?, &cut, out)
        })?;
    }
    vehicles(d, &mut out)?;
    Ok(out)
}

/// Which findings about crew paths are nothing to tell of yet, by the record, for each of `found`.
/// - Crew don't walk where nothing pulls them down, nor in a room they don't use, and Drydock lays no paths there (paths.rs `crew_walk`).
/// - A hallway, a door and stairs bring a path of their own. While the ship has no others none are laid yet, and what those few don't reach matters only where one of the crew has a place. That
///   a place can't be reached is told of itself.
pub(super) fn crew_answered(d: &Arc<Design>, c: &Companion, found: &[Problem]) -> Result<Vec<bool>, SohError> {
    const OF_ROOMS: [&str; 2] = ["room-uncovered", "room-node-dead-end"];
    const OF_ALL: [&str; 2] = ["network-split", "room-no-crossing"];
    let asked = |p: &Problem| OF_ROOMS.iter().chain(&OF_ALL).any(|id| p.id == *id);
    let Some(e) = c.rooms.as_ref().filter(|_| found.iter().any(asked)) else { return Ok(vec![false; found.len()]) };
    let of = |walks: bool| -> HashSet<PartId> { e.rooms.values().filter(|r| crew_walk(r) == walks).flat_map(|r| walked_ids(r)).collect() };
    let (walked, unwalked) = (of(true), of(false));
    let joints: HashSet<PartId> = e.links.values().flat_map(|l| l.part.into_iter().chain(l.parts.iter().filter(|p| !p.users).filter_map(|p| p.part))).collect();
    let unlaid = live_of(d, &[PATH_WALK, PATH_LADDER]).iter().all(|p| joints.contains(&p.id));
    let mut theirs: HashSet<PartId> = HashSet::new();
    if unlaid {
        for (_, at) in places(d)? {
            theirs.extend(room_of_place(d, &at, flight_state())?);
        }
    }
    // A platform goes by the name of its room, so what is told of the two together may be about places in the room alone.
    let floating = |p: &Problem| -> Result<bool, SohError> {
        let Some(l) = p.points.as_ref().filter(|l| !l.is_empty()) else { return Ok(false) };
        for at in l {
            if !void_containing(d, at, flight_state(), Some(&[VoidKind::Room]), None)?.is_some_and(|v| unwalked.contains(&v.id)) {
                return Ok(false);
            }
        }
        Ok(true)
    };
    let answered = |p: &Problem| -> Result<bool, SohError> {
        if !asked(p) || OF_ALL.iter().any(|id| p.id == *id) {
            return Ok(asked(p) && unlaid);
        }
        // A doorway and a flight of stairs have a space of their own that goes by a room's name.
        let voids: Vec<&PartId> = p.parts.iter().filter(|id| d.parts.held(**id).is_some_and(|x| x.ty == ROOM_VOID) && !joints.contains(id)).collect();
        if unlaid && !voids.is_empty() && voids.iter().all(|id| (walked.contains(id) || unwalked.contains(id)) && !theirs.contains(id)) {
            return Ok(true);
        }
        Ok(!voids.is_empty() && voids.iter().all(|id| unwalked.contains(id)) || floating(p)?)
    };
    found.iter().map(answered).collect()
}

/// A place whose walked part isn't the one its last path joint is in. Crew count as arrived only in the room of the place
/// (OpenShoresMain@063e763 src/lib/atom/entities/actors/dasentient.cpp:2923-2937), and give an order up after 120 seconds
/// (OpenShoresMain@063e763 src/lib/atom/entities/actors/dasentient.cpp:11799-11806).
fn seat_arrival(d: &Arc<Design>, out: &mut Vec<Problem>) -> Result<(), SohError> {
    let s = flight_state();
    let g = path_graph(d, s)?;
    for (id, at) in places(d)? {
        let Some(v) = room_of_place(d, &at, s)?.and_then(|v| d.parts.held(v)).filter(|v| v.ty == ROOM_VOID) else { continue };
        let Some(n) = closest_path_node(d, &at, Some(s))? else { continue };
        let joint = g.nodes[n as usize].at;
        if is_inside_void(d, v, &joint, s)? {
            continue;
        }
        let Some(other) = void_containing(d, &joint, s, Some(&[VoidKind::Room]), None)? else { continue };
        let detail = format!("Part {id} is in walkable part {}, and the last path joint before it is in {}. Crew who walk here wait two minutes before they sit down.", v.id, other.id);
        out.push(found("seat-arrival", Severity::Warning, "Crew can't arrive at this place", detail, "Put a path joint in the same walkable part, or join the two parts.", &[id, v.id, other.id], vec![at, joint]));
    }
    Ok(())
}

/// `cut`: the walked spaces of the rooms inside this one. What they leave of it over themselves is meant, as they were put there.
fn floors_not_meant(d: &Arc<Design>, r: &Arc<RoomRecord>, cut: &[Arc<Mesh>], out: &mut Vec<Problem>) -> Result<(), SohError> {
    let drawn = super::extent::walked_space(r).map_or(&[][..], super::shape::pieces_of);
    let to_room = invert_affine(&r.frame)?;
    // A hallway and a room shaped by its points have no pieces: there a floor is meant where one is drawn, and a wall that leans until people climb it isn't.
    let sides: Vec<Tri> = match walked_space(r) {
        Some(s @ (Space::Run(_) | Space::Body(_))) => super::arrange::room_sides(&RoomRecord { seen: s.clone(), ..(**r).clone() })?.into_iter().filter(|s| s.side == "floor").flat_map(|s| s.tris).collect(),
        _ => vec![],
    };
    let on_drawn = |p: &Vec3| sides.iter().any(|t| distance(&closest_on_tri(p, t), p) < DRAWN_FT);
    let tops: Vec<(Vec3, Tri)> = cut.iter().flat_map(|m| mesh_tris(m)).map(|t| (tri_normal(&t), t)).collect();
    // A cut's side runs along the inner room's, and faces it.
    let on_cut = |p: &Vec3, n: &Vec3| tops.iter().any(|(o, t)| dot(o, n) < -0.95 && distance(&closest_on_tri(p, t), p) < CUT_OFF_FT);
    // Where nothing pulls people down there is no floor to climb onto. And in a room from a hull part the floors are the hull's own, which a round one has at many heights.
    let of_hull = matches!(walked_space(r), Some(Space::Filled { .. })) && !r.parts.iter().any(|p| p.job == OwnedJob::Walked && p.users);
    let weighs = |p: &&Arc<Part>| !of_hull && num_setting(p, "gravity") != Some(G_ZERO);
    for p in walked_ids(r).into_iter().filter_map(|id| d.parts.held(id)).filter(weighs) {
        let (Some(m), up) = (list_mesh(p), up_of(p)?) else { continue };
        // The flat floors by height: faces of the shell that look down.
        let mut floors: Vec<(f64, f64, Vec3)> = vec![];
        for t in m.shape.pos.view().tris() {
            // Outward, as the game winds a face (geometry/rasterise.rs tri_normal).
            let n = cross(&sub(t[2], t[0]), &sub(t[1], t[0]));
            let area = dot(&n, &n).sqrt() / 2.0;
            if area < 1e-9 || dot(&n, &up) > -0.9 * 2.0 * area {
                continue;
            }
            let mid: Vec3 = std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
            if on_cut(&mid, &scale(&n, 0.5 / area)) {
                continue;
            }
            let h = dot(&mid, &up);
            match floors.iter_mut().find(|f| (f.0 - h).abs() < 0.02) {
                Some(f) => f.1 += area,
                None => floors.push((h, area, mid)),
            }
        }
        let Some(main) = floors.iter().copied().reduce(|a, b| if b.1 > a.1 { b } else { a }) else { continue };
        for f in floors.iter().filter(|f| f.0 - main.0 >= OVER_FT && f.1 < SMALL_SQ_FT) {
            let q = apply_point(&to_room, &f.2);
            let meant = |x: &crate::companion::Piece| (super::shape::floor_at(&x.floor, &[q[0], q[1]]) - q[2]).abs() < 0.1 && super::shape::pieces_hold(std::slice::from_ref(x), &[q[0], q[1], q[2] + 0.1]);
            if !drawn.iter().any(meant) && !on_drawn(&f.2) {
                let detail = format!("In {} a floor of {:.1} m² lies {:.2} m over the rest. People climb onto it.", r.name, f.1 / (FEET_PER_METER * FEET_PER_METER), (f.0 - main.0) / FEET_PER_METER);
                out.push(found("floor-not-meant", Severity::Note, "A small floor over the room's own", detail, "Fit the walkable space to the room again, or draw it as a step.", &[p.id], vec![f.2]));
            }
        }
    }
    Ok(())
}

fn vehicles(d: &Arc<Design>, out: &mut Vec<Problem>) -> Result<(), SohError> {
    let launchers = live_of(d, &[SPACE_VEHICLE_LAUNCHER]);
    if launchers.len() > 1 {
        for door in live_of(d, &[DOOR]) {
            let behind = launchers_for_door(d, door.id)?;
            if behind.len() > 1 {
                let ids = behind.iter().map(|id| id.to_string()).collect::<Vec<_>>().join(", ");
                let detail = format!("Door {} is in the line of launchers {ids}. The game opens it for one of them, and which one isn't fixed.", door.id);
                out.push(found("launcher-door-shared", Severity::Warning, "One door for several launchers", detail, "Give each launcher a door of its own.", &[&[door.id], &behind[..]].concat(), vec![]));
            }
        }
    }
    let hull = obstruction_model(d, flight_state())?;
    for l in launchers {
        let Some([_, exit]) = launch_line(l) else { continue };
        if is_inside_hull(&hull, &exit)? {
            let detail = format!("Launcher {} ends its run inside the hull.", l.id);
            out.push(found("launcher-exit-inside", Severity::Warning, "A launcher's exit is inside the hull", detail, "Move its exit out past the hull.", &[l.id], vec![exit]));
        }
    }
    let spots = [SPACE_VEHICLE_PARKING_SPOT, ROCKET_PARKING_SPOT];
    if live_of(d, &spots).is_empty() && live_of(d, &[VEHICLE_SPOT]).is_empty() {
        for r in live_of(d, &[SPACE_VEHICLE_LANDING_SYSTEM]) {
            let detail = format!("Runway {} brings a vehicle straight to a free spot for its kind, and this ship has no space or rocket spot.", r.id);
            out.push(found("runway-no-spot", Severity::Warning, "A runway with nowhere to put a vehicle", detail, "Add a space or rocket parking spot.", &[r.id], vec![]));
        }
    }
    'spot: for p in live_of(d, &[GROUND_VEHICLE_PARKING_SPOT, SPACE_VEHICLE_PARKING_SPOT, WATER_VEHICLE_PARKING_SPOT, ROCKET_PARKING_SPOT, VEHICLE_SPOT]) {
        let Some(at) = screen_center(p) else { continue };
        let up = list_mesh(p).filter(|m| m.faces() > 0).map_or([0.0, 0.0, 1.0], |m| crate::geometry::rays::face_normal((&**m, 0)));
        for i in 0..=7 {
            if void_containing(d, &add_scaled(&at, &up, 0.1 + (PARKS_OVER_FT - 0.1) * f64::from(i) / 7.0), flight_state(), Some(&[VoidKind::Room]), None)?.is_some() {
                continue 'spot;
            }
        }
        let detail = format!("No room lies over parking spot {}. A vehicle parks only in a room.", p.id);
        out.push(found("parking-not-in-room", Severity::Warning, "A parking spot with no room over it", detail, "Put it on the floor of a room.", &[p.id], vec![at]));
    }
    Ok(())
}
