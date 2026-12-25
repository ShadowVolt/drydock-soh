// SPDX-License-Identifier: MIT
//! The checks of joints, lifts and hangars (checks.rs lists them). They read any ship, Drydock's or not, by the parts alone; the
//! record only says what a joint without a door is.

use super::entrances::NO_GRAVITY;
use super::extent::{meets, part_bounds};
use super::keep::made_of;
use super::openings::size_of;
use crate::build::clearances::clearances_ft::DOOR_MIN_HEIGHT_FT;
use crate::build::crew_spots::{crew_spots, CrewSpotKind};
use super::shape::long;
use crate::build::rooms::{list_mesh, num_setting};
use crate::checks::problem::{designer, Problem, Severity, Weight};
use crate::companion::rooms::link_frame;
use crate::companion::{Companion, RoomLinkKind};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::new_design::LIFE_SUPPORT_GRAVITY_MODULE;
use crate::format::part_types::{BARRIER, DOOR, LIFT, PATH_WALK, ROOM_VOID};
use crate::format::parts::{Part, PartBody, PartId};
use crate::format::props::{decode_props, DesignProps};
use crate::geometry::obstruction::{barrier_gate_open, is_omitted, live_of};
use crate::geometry::paths::path_segment_ends;
use crate::geometry::rasterise::lift_stop_meshes;
use crate::geometry::rays::intersect_ray_faces;
use crate::geometry::voids::is_inside_faces;
use crate::mesh::Mesh;
use crate::model::settings::{setting_of, SettingValue};
use crate::model::state_parts::{decode_lift, DOOR_CLOSED, DOOR_OPEN, LIFT_ROOM_VOID};
use crate::vec3::{box_of, Bounds, Vec3};
use std::sync::Arc;

/// Whether the ship's life support gives gravity.
pub(super) fn has_gravity_module(d: &Design) -> Result<bool, SohError> {
    Ok(match decode_props(&d.head)? {
        Some(DesignProps::Spacecraft(s, _)) => s.modules.life_support == LIFE_SUPPORT_GRAVITY_MODULE,
        _ => true,
    })
}

/// A part tied to a door's Open state.
fn tied_open(p: &Part, door: PartId) -> bool {
    num_setting(p, "assoc_part") == Some(f64::from(door.0)) && num_setting(p, "assoc_state") == Some(f64::from(DOOR_OPEN.0))
}

fn mesh_box(m: &Mesh) -> Option<Bounds> {
    box_of(m.shape.pos.view().iter())
}

/// A place inside two closed shapes, looked for on a grid over what their boxes share.
fn shared_place(a: &Arc<Mesh>, b: &Arc<Mesh>) -> Option<Vec3> {
    const EACH_WAY: u32 = 8;
    let (x, y) = (mesh_box(a)?, mesh_box(b)?);
    let (lo, hi): (Vec3, Vec3) = (std::array::from_fn(|k| x.min[k].max(y.min[k])), std::array::from_fn(|k| x.max[k].min(y.max[k])));
    // Faces that only touch, or meet within a rounding, share nothing.
    if (0..3).any(|k| hi[k] - lo[k] < 0.02) {
        return None;
    }
    let at = |i: u32, k: usize| lo[k] + (hi[k] - lo[k]) * (f64::from(i) + 0.5) / f64::from(EACH_WAY);
    let all = (0..EACH_WAY).flat_map(|i| (0..EACH_WAY).flat_map(move |j| (0..EACH_WAY).map(move |k| [i, j, k])));
    all.map(|[i, j, k]| [at(i, 0), at(j, 1), at(k, 2)]).find(|p| is_inside_faces(a, p) && is_inside_faces(b, p))
}

fn text(u: &[u16]) -> String {
    String::from_utf16_lossy(u)
}

fn told(id: &str, severity: Severity, title: String, detail: &str, fix: &str, parts: &[PartId], at: Option<Vec3>) -> Problem {
    Problem { points: at.map(|p| vec![p]), ..designer(id, severity, title, detail.to_owned(), fix.to_owned(), parts) }
}

/// How high over a walked space's floor a barrier is still its floor, or a step on it: the ramp builder lays it 0.3 ft over (build/ramp.rs
/// ROOM_FLOOR_BELOW_FT, more on a ship scaled up afterwards). A choice.
const FLOOR_OVER_FT: f64 = 1.0;

/// Whether a barrier is the floor of a walked space: most places over what the two share stand on it, close over the space's own floor. That
/// works tied as well, since a fall asks no barrier what it is tied to (AuScBarrier::BlockSegment, OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:25750-25777).
fn is_a_floor(d: &Design, barrier: &Arc<Mesh>) -> bool {
    const EACH_WAY: u32 = 5;
    const DOWN: Vec3 = [0.0, 0.0, -1.0];
    let Some(b) = mesh_box(barrier) else { return false };
    let floor_of = |space: &Arc<Mesh>| {
        let Some(v) = mesh_box(space) else { return false };
        let (lo, hi): (Vec3, Vec3) = (std::array::from_fn(|k| b.min[k].max(v.min[k])), std::array::from_fn(|k| b.max[k].min(v.max[k])));
        if (0..3).any(|k| hi[k] <= lo[k]) {
            return false;
        }
        let at = |i: u32, k: usize| lo[k] + (hi[k] - lo[k]) * (f64::from(i) + 0.5) / f64::from(EACH_WAY);
        let stands = |x: f64, y: f64| {
            intersect_ray_faces(barrier, &[x, y, b.max[2] + 1.0], &DOWN).is_some_and(|top| {
                let over = [x, y, top[2] + 0.1];
                is_inside_faces(space, &over) && intersect_ray_faces(space, &over, &DOWN).is_some_and(|floor| top[2] - floor[2] <= FLOOR_OVER_FT)
            })
        };
        let n = (0..EACH_WAY).flat_map(|i| (0..EACH_WAY).map(move |j| (i, j))).filter(|(i, j)| stands(at(*i, 0), at(*j, 1))).count();
        2 * n >= (EACH_WAY * EACH_WAY) as usize
    };
    live_of(d, &[ROOM_VOID]).into_iter().filter_map(|p| list_mesh(p)).any(floor_of)
}

/// barrier-tied: barriers tied to a door or landing gear, which stop nobody in the game (geometry/obstruction.rs barrier_gate_open), but for one
/// that is a floor, as a boarding ramp's is. One warning a ship. A look and a shot do meet them, in every state
/// (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:25635-25643); crew find their way by the test of a step
/// (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:7644), so they walk through as well.
fn tied_barriers(d: &Arc<Design>) -> Result<Option<Problem>, SohError> {
    let idle: Vec<&Arc<Part>> = live_of(d, &[BARRIER]).into_iter().filter(|b| !barrier_gate_open(d, b) && list_mesh(b).is_none_or(|m| !is_a_floor(d, m))).collect();
    let Some(first) = idle.first() else { return Ok(None) };
    let (title, them, each) = match idle.len() {
        1 => (format!("Barrier {} stops nobody.", first.id), "it", "It is"),
        n => (format!("{n} barriers stop nobody."), "them", "They are"),
    };
    let ids: Vec<PartId> = idle.iter().map(|b| b.id).collect();
    // A shut door does what a barrier tied to its Closed state was meant for. For one tied to Open, or to gear, nothing else does.
    let shut = |b: &&Arc<Part>| {
        let to = num_setting(b, "assoc_part").and_then(|n| d.parts.held(PartId(n as u16)));
        num_setting(b, "assoc_state") == Some(f64::from(DOOR_CLOSED.0)) && to.is_some_and(|p| p.ty == DOOR)
    };
    let fix = match idle.iter().filter(|b| shut(b)).count() {
        n if n == idle.len() => format!("To stop people at all times, untie {them}. To stop them only while the door is shut, delete {them}: a shut door does that by itself."),
        0 => format!("To stop people, untie {them}: then people stop there at all times. The game has no barrier that stops people only while a door is open or while gear is down."),
        _ => format!("To stop people, untie {them}: then people stop there at all times. Those tied to a door's Closed state can be deleted: a shut door stops people by itself. The game has no barrier that stops people only while a door is open or while gear is down."),
    };
    let middle = list_mesh(first).and_then(|m| mesh_box(m)).map(|b| std::array::from_fn(|k| (b.min[k] + b.max[k]) / 2.0));
    Ok(Some(told(
        "barrier-tied",
        Severity::Warning,
        title,
        &format!("{each} tied to a door or to landing gear. In the game, everyone walks straight through a barrier like that, whether the door or gear is open or shut. Shots and lines of sight still stop at {them}."),
        &fix,
        &ids,
        middle,
    )))
}

pub fn link_problems(d: &Arc<Design>, c: &Arc<Companion>) -> Result<Vec<Problem>, SohError> {
    let live: Vec<&Arc<Part>> = d.parts.iter().filter(|p| !is_omitted(p) && d.parts.held(p.id).is_some_and(|h| h.rev == p.rev)).collect();
    let of = |ty: u8| live.iter().copied().filter(move |p| p.ty == ty);
    let mut out = vec![];

    out.extend(tied_barriers(d)?);

    // A door that is too low has door-narrow already; an opening has no door to be measured by it.
    if let Some(e) = &c.rooms {
        for l in e.links.values().filter(|l| l.kind == RoomLinkKind::Opening && l.gap.is_none() && !l.planned) {
            let high = size_of(&l.outline)[1];
            let level = link_frame(e, l).is_some_and(|m| l.ends.first().is_some_and(|x| matches!(x, crate::companion::LinkEnd::Room { room, .. } if e.rooms.get(room).is_some_and(|r| (m[2] * r.frame[2] + m[6] * r.frame[6] + m[10] * r.frame[10]).abs() > super::passage::HATCH))));
            let crawl = l.ends.iter().any(|x| matches!(x, crate::companion::LinkEnd::Room { room, .. } if e.rooms.get(room).is_some_and(|r| r.crawl)));
            if high < DOOR_MIN_HEIGHT_FT && !level && !crawl {
                let parts: Vec<PartId> = l.parts.iter().filter_map(|p| p.part).collect();
                out.push(told(
                    "door-low",
                    Severity::Warning,
                    format!("An opening between rooms is {} high.", long(high)),
                    "That is lower than 2 m (6.56 ft), the lowest door Drydock makes. People may get stuck in it.",
                    "Make the opening taller, unless it is meant for crawling.",
                    &parts,
                    link_frame(e, l).map(|m| [m[3], m[7], m[11]]),
                ));
            }
        }
    }

    // Stops: names, doorways, and who idles in them.
    let lifts: Vec<&Arc<Part>> = of(LIFT).collect();
    for (i, a) in lifts.iter().enumerate() {
        for b in &lifts[i + 1..] {
            for s in &decode_lift(a)?.stops {
                if decode_lift(b)?.stops.iter().any(|t| t.name == s.name) {
                    out.push(told(
                        "lift-stop-name-twice",
                        Severity::Warning,
                        format!("Lifts {} and {} both have a stop named \"{}\".", a.id, b.id, text(&s.name)),
                        "The game ties a stop to the first door with its name in the whole ship, so both lifts get the same door there.",
                        "Give each stop a name of its own, and its door the same name.",
                        &[a.id, b.id],
                        None,
                    ));
                }
            }
        }
    }
    let spots = if lifts.is_empty() { vec![] } else { crew_spots(d, None)? };
    for lift in &lifts {
        let PartBody::State(_) = &lift.body else { continue };
        let cars = lift_stop_meshes(lift, Some(LIFT_ROOM_VOID))?;
        for (s, car) in decode_lift(lift)?.stops.iter().zip(&cars) {
            let Some(door) = of(DOOR).find(|p| matches!(setting_of(p, "door_stop"), Some(SettingValue::Text(t)) if t.to_units()[..] == s.name[..])) else { continue };
            for v in of(ROOM_VOID).filter(|p| tied_open(p, door.id)) {
                let Some(m) = list_mesh(v) else { continue };
                if let Some(at) = shared_place(m, car) {
                    out.push(told(
                        "lift-doorway-in-car",
                        Severity::Warning,
                        format!("The doorway at stop \"{}\" of lift {} reaches into the car.", text(&s.name), lift.id),
                        "Someone standing there may be in the doorway or in the lift, whichever the game finds first. In the doorway they hold the lift at every stop, and don't go along.",
                        "End the doorway's room void at the car's wall.",
                        &[lift.id, v.id, door.id],
                        Some(at),
                    ));
                }
                for spot in spots.iter().filter(|x| is_inside_faces(m, &x.at)) {
                    out.push(told(
                        "lift-doorway-idle",
                        Severity::Warning,
                        format!("Part {} puts someone in the doorway at stop \"{}\" of lift {}.", spot.part_id, text(&s.name), lift.id),
                        "A lift doesn't move while anyone is in the doorway of one of its open doors, so one person who stays there holds it at every stop.",
                        "Move the part out of the doorway.",
                        &[spot.part_id, v.id, lift.id],
                        Some(spot.at),
                    )
                    // Someone at a screen holds no door (DaCreature::KeepsAutomaticDoorsOpen, OpenShoresMain@063e763
                    // src/lib/atom/entities/actors/dacreature.cpp:9271-9277; the lift asks it, dasc.cpp:14511).
                    .weighing(if matches!(spot.kind, CrewSpotKind::Operator | CrewSpotKind::Console | CrewSpotKind::Gunner) { Weight::Detail } else { Weight::Breaks }));
                }
            }
        }
    }

    // Hangar doors: a ship inside opens one only through a path into its own room (OpenShoresMain@063e763
    // src/lib/data/designs/audesign.cpp:1178-1240).
    let rooms: Vec<&Arc<Part>> = of(ROOM_VOID).collect();
    for door in of(DOOR).filter(|p| setting_of(p, "door_remote_ship") == Some(&SettingValue::Bool(true))) {
        let mut leads_in = false;
        for p in of(PATH_WALK).filter(|p| tied_open(p, door.id)) {
            let Some(ends) = path_segment_ends(p)? else { continue };
            leads_in = leads_in || rooms.iter().any(|v| !tied_open(v, door.id) && list_mesh(v).is_some_and(|m| ends.iter().any(|e| is_inside_faces(m, e))));
        }
        let near = part_bounds(door).is_some_and(|b| rooms.iter().any(|v| part_bounds(v).is_some_and(|x| meets(&super::extent::grown(&b, 10.0), &x))));
        if !leads_in && near {
            out.push(told(
                "remote-door-no-inside-path",
                Severity::Warning,
                format!("A ship inside can't open door {} by remote.", door.id),
                "The door answers ships' remotes, but no walk path tied to its Open state ends in the room behind it, and that is how the game knows which room it belongs to. It still opens from outside and by its switches.",
                "Add a walk path through the door into the room, tied to the door's Open state, if ships are to fly out by themselves.",
                &[door.id],
                None,
            ));
        }
    }
    if let Some(e) = &c.rooms {
        let hangars: Vec<PartId> = e.links.values().filter(|l| !l.planned && made_of(l).down.is_some_and(|d| d.hangar.is_some())).filter_map(|l| l.part).collect();
        if !hangars.is_empty() && !has_gravity_module(d)? {
            out.push(told("hangar-no-gravity", Severity::Note, "This ship has a hangar and no gravity of its own.".to_owned(), NO_GRAVITY, "Set the ship's life support to the gravity module, or land ships in it only in an atmosphere.", &hangars, None));
        }
    }
    Ok(out)
}
