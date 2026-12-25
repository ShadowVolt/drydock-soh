// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Which stations the game crews without walk paths (checks/crew-reach.ts): a crew member starts at its berth, picks the closest free
//! station of its kind, and sits down at once when it stands strictly under 4 ft from the station's operator place, measured in the
//! station's own frame with height left out. Past that it walks, and a straight line that nothing blocks needs no path node at all.
//!
//! Game source, at OpenShoresMain@063e763:
//! - spawn: BoardCrew puts each hire at its berth's BerthLocation raised 0.1 ft (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:6764-6774).
//!   BerthLocation is the berth face's FaceLocation (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:19515-19518). Free berths of a type go out in part
//!   number order (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:14231-14275).
//! - the station: ClosestUnoccupiedCrewStation (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:2187-2368), ClosestUnoccupiedCommandStation (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:2121-2185) and
//!   ClosestUnoccupiedTroopStation (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:2467-2523) sort the free stations of the kind by straight 3D distance to OperatorLoc.
//! - "close enough": conLoc = station.OpM().UnProject(Location()); conLoc.Length2_2D() < 4*4, for crew
//!   (OpenShoresMain@063e763 src/lib/atom/entities/actors/danpc.cpp:3582-3601), officers (:3375-3391) and troops (:3709-3726). Length2_2D is x*x + y*y
//!   (OpenShoresMain@063e763 src/lib/math/aupoint.h:503-504). The game works in doubles here (AuPoint), and so does this.
//! - the walk: AuScParts::Route takes the straight line, with no path node, when IsPathBlocked finds it clear (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:7655-7663,
//!   7808-7820); path_blocked is that test (geometry/movement.rs).
//! - a known game bug, left out: past the sort, the crew choice compares the closest station's part id with 100 where it means its distance
//!   (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:2316-2318). With an AI in command or no human officer, and that id over 100, a crew member may
//!   take the last free station of its job instead (:2321-2343; AuSkillSet::BestCrewStationSkill, OpenShoresMain@063e763 src/lib/data/core/auskill.cpp:393-405).
//!   The closest rule holds while a person commands, and for any crew member when the closest free station's part id is 100 or under. New hires have some
//!   experience of every station (OpenShoresMain@063e763 src/lib/atom/entities/actors/danpc.cpp:11210), and a design doesn't say of which most, so this takes the closest. Troops at turrets and
//!   officers at command seats have no such branch, so for them the closest rule is exact.
//!
//! Teleporting is how the game recovers a crew member, and isn't reach. An AI crew member under 15 s old with no online player aboard, or one
//! standing in the hull outside every room void, goes straight to its station at any distance (DaVessel::OkToTeleportToStation,
//! OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:3505-3516; ROOM_Hull, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:6716-6722). Nothing here counts it.

use crate::checks::geometry_checks::{operator_loc, room_void_containing_loc, room_void_gravity_up, screen_center};
use crate::checks::kept::{changed, Kept, WHOLE};
use crate::checks::operators::SEAT_HEIGHT_FT;
use crate::checks::report::live;
use crate::format::clamp::FaceOf;
use crate::format::design::Design;
use crate::format::errors::{guarded, SohError};
use crate::format::part_types::*;
use crate::format::parts::{Part, PartBody, PartId, StateId};
use crate::geometry::movement::path_blocked;
use crate::geometry::normals::face_facing;
use crate::geometry::rasterise::state_faces;
use crate::geometry::state::flight_state;
use crate::js::jsnum::js_max;
use crate::js::map::JsMap;
use crate::model::index::Kind;
use crate::vec3::{add_scaled, box_of, cross, dot, sub, unit_div_or_x, Vec3};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use crate::planned::Makers;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

named! {
    /// Who takes a station: crew (control stations and consoles), an officer (command seats) or a troop (turrets).
    pub enum ReachKind {
        Crew = "crew",
        Officer = "officer",
        Troop = "troop",
    }
}

named! {
    /// How a berth's occupant gets to its station: sits down where it starts, walks a clear straight line, or needs the path network.
    pub enum ReachHow {
        Berth = "berth",
        Line = "line",
        Walk = "walk",
    }
}

#[derive(Clone)]
pub struct BerthReach {
    pub berth: PartId,
    pub kind: ReachKind,
    /// The station its occupant takes; null when every station of its kind is already taken (it goes to its bunk room).
    pub station: Option<PartId>,
    /// Null when `station` is.
    pub how: Option<ReachHow>,
}

#[derive(Clone)]
pub struct CrewReach {
    /// Every crew, officer and troop berth, in part order (the order the game hands them out).
    pub berths: Vec<BerthReach>,
    /// The stations the game crews with no path node: each with the berth whose occupant takes it, and how.
    pub stations: JsMap<PartId, CrewReachStations>,
}

#[derive(Clone)]
pub struct CrewReachStations {
    pub berth: PartId,
    pub how: CrewReachStationsHow,
}

named! {
    pub enum CrewReachStationsHow {
        Berth = "berth",
        Line = "line",
    }
}

/// A station's frame, as far as the close-enough test needs it.
#[derive(Clone)]
pub struct StationFrame {
    pub origin: Vec3,
    pub up: Vec3,
}

/// The game's bound: strictly under 4 ft, compared squared (OpenShoresMain@063e763 src/lib/atom/entities/actors/danpc.cpp:3587).
pub const STATION_REACH_FT: f64 = 4.0;
/// BerthLocation's rise before the crew member is placed (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:6770).
pub const SPAWN_RISE_FT: f64 = 0.1;

/// The frame of an operator at `o` looking at `target`, leveled with `gravity_up`: y = unit(target - o), x = unit(y × up),
/// y = unit(up × x), then Translate(o) and RotateToPlane(x, y), whose z is unit(x × y) (AuScStation::OperatorStation,
/// OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:15960-15971; AuScTurret's, :21320-21336; AuMatrix4x4::RotateToPlane,
/// OpenShoresMain@063e763 src/lib/math/aumatrix4x4.cpp:54-69). The facing turn after it (:15973-15983) is a RotateZ, which leaves
/// x² + y² as it is. The game's unit of a zero vector is (1, y, z) (AuPoint::Unit, OpenShoresMain@5972fc2 src/lib/math/aupoint.h:681-688).
pub fn level_station_frame(o: &Vec3, target: &Vec3, gravity_up: &Vec3) -> StationFrame {
    let y0 = unit_div_or_x(&sub(target, o));
    let x = unit_div_or_x(&cross(&y0, gravity_up));
    let y = unit_div_or_x(&cross(gravity_up, &x));
    StationFrame { origin: *o, up: unit_div_or_x(&cross(&x, &y)) }
}

/// A console's frame: PositionMatrix at the face's FaceLocation with x = unit(V3 - V0), y = unit(n × x), z from RotateToPlane, then
/// Translate(0, 0, SeatHeight) along that z (AuScConsole::PositionMatrix and OperatorStation, OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:17306-17315, 17343-17349; SeatHeight 20/12 ft, OpenShoresMain@063e763
/// src/lib/data/designs/austation.h:390-393). None for a face that isn't a quad.
pub fn console_frame((m, face): FaceOf<'_>) -> Option<StationFrame> {
    let tris = m.tris(face);
    if m.kind(face) != 2 || tris.len() < 2 {
        return None;
    }
    let pos = m.shape.pos.view();
    let ([a, b, _], [c, d, _]) = (pos.tri(tris.start), pos.tri(tris.start + 1));
    let o: Vec3 = std::array::from_fn(|k| (a[k] + b[k] + c[k] + d[k]) / 4.0);
    let x = unit_div_or_x(&sub(d, a));
    let y = unit_div_or_x(&cross(&face_facing((m, face)), &x));
    let z = unit_div_or_x(&cross(&x, &y));
    Some(StationFrame { origin: add_scaled(&o, &z, SEAT_HEIGHT_FT), up: z })
}

/// UnProject(loc).Length2_2D() for a station frame: the squared distance from the frame's origin to `loc` with the part along the frame's z
/// left out. The frame is a rotation and a translation, so its inverse keeps lengths.
pub fn station_distance_2d2(f: &StationFrame, loc: &Vec3) -> f64 {
    let d = sub(loc, &f.origin);
    let h = dot(&d, &f.up);
    js_max(0.0, dot(&d, &d) - h * h)
}

/// Whether a crew member at `loc` is close enough to sit at once (OpenShoresMain@063e763
/// src/lib/atom/entities/actors/danpc.cpp:3587): strictly under 4 ft, squared.
pub fn close_enough_to_sit(f: &StationFrame, loc: &Vec3) -> bool {
    station_distance_2d2(f, loc) < STATION_REACH_FT * STATION_REACH_FT
}

/// GunnerScreen, the turret state the gunner looks at (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:10018-10022).
const GUNNER_SCREEN: StateId = StateId(2);

fn kind_of_station(ty: u8) -> Option<ReachKind> {
    match ty {
        STATION_COMMAND | CONSOLE_COMMAND => Some(ReachKind::Officer),
        STATION_ENGINEER..=STATION_TRANSPORTER | CONSOLE_ENGINEER..=CONSOLE_TRANSPORTER => Some(ReachKind::Crew),
        TURRET => Some(ReachKind::Troop),
        _ => None,
    }
}

fn kind_of_berth(ty: u8) -> Option<ReachKind> {
    match ty {
        BERTH_CREW => Some(ReachKind::Crew),
        BERTH_OFFICER => Some(ReachKind::Officer),
        BERTH_TROOP => Some(ReachKind::Troop),
        _ => None,
    }
}

struct Station {
    id: PartId,
    kind: ReachKind,
    /// OperatorLoc, which the choice sorts by.
    at: Vec3,
    frame: StationFrame,
}

struct Berth {
    id: PartId,
    kind: ReachKind,
    at: Vec3,
}

/// The station's OpM as the game builds it, with the gravity up of the station's room (OpenShoresMain@063e763
/// src/lib/atom/entities/vehicles/dasc.cpp:2345-2357).
fn frame_of(d: &Arc<Design>, p: &Arc<Part>, at: &Vec3) -> Result<Option<StationFrame>, SohError> {
    if matches!(p.ty, CONSOLE_COMMAND..=CONSOLE_TRANSPORTER) {
        let (PartBody::List { mesh, .. } | PartBody::Quad { mesh, .. }) = &p.body else { return Ok(None) };
        return Ok(if mesh.faces() > 0 { console_frame((mesh, 0)) } else { None });
    }
    let up = room_void_gravity_up(d, room_void_containing_loc(d, at, 0.5)?)?;
    if p.ty == TURRET {
        // A turret with no gunner screen gives the default AuStation, whose OpM is the identity (OpenShoresMain@063e763
        // src/lib/data/designs/auscparts.cpp:21320-21324).
        let screen = state_faces(p, GUNNER_SCREEN)?.and_then(|m| box_of(m.shape.pos.view().iter()));
        return Ok(Some(match screen {
            None => StationFrame { origin: [0.0; 3], up: [0.0, 0.0, 1.0] },
            Some(b) => level_station_frame(at, &std::array::from_fn(|k| (b.min[k] + b.max[k]) / 2.0), &up),
        }));
    }
    Ok(screen_center(p).map(|screen| level_station_frame(at, &screen, &up)))
}

fn finite(v: Option<Vec3>) -> Option<Vec3> {
    v.filter(|v| v.iter().all(|x| x.is_finite()))
}

static KEPT: Kept<Arc<CrewReach>> = Kept::new(8);

/// Where each berth's occupant ends up, and the stations the game crews with no path node, in flight. Every berth is taken as filled, in part
/// order. Two passes give where the crew settle:
/// 1. each crew member in turn takes the closest free station of its kind (a tie goes to the lower part id: the game's QMap keeps whichever
///    its QHash walk put in last) and sits when it is close enough, so a second berth on a station finds it taken;
/// 2. the rest, in turn, head for the closest station of their kind nobody sits at or is bound for; a clear straight line from where it stands
///    to the station's OpM origin (its Translation, where ORDER_GoToTargetExactly sends it, OpenShoresMain@063e763
///    src/lib/atom/entities/actors/danpc.cpp:3586, 3599) is reach.
///
/// This is where the crew settle, one to a station. On the way the game lets two head for one station when it is within 10 ft of the second
/// (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:2232-2233); the first to arrive sits, and the other picks again.
///
/// Kept until something but a look-only mesh, a path or a light changes: none of those is solid, holds a point or is a place to be.
pub fn crew_reach(d: &Arc<Design>) -> Result<Arc<CrewReach>, SohError> {
    KEPT.get_or(WHOLE, changed(d, &[Kind::Mesh, Kind::Path, Kind::Light]), || crew_reach_now(d).map(Arc::new))
}

fn crew_reach_now(d: &Arc<Design>) -> Result<CrewReach, SohError> {
    let (mut stations, mut berths) = (vec![], vec![]);
    for p in live(d) {
        if let Some(kind) = kind_of_station(p.ty) {
            let Some(at) = finite(operator_loc(p)?) else { continue };
            if let Some(frame) = guarded(|| frame_of(d, p, &at), None)? {
                stations.push(Station { id: p.id, kind, at, frame });
            }
        } else if let Some((kind, c)) = kind_of_berth(p.ty).zip(finite(screen_center(p))) {
            berths.push(Berth { id: p.id, kind, at: [c[0], c[1], c[2] + SPAWN_RISE_FT] });
        }
    }
    berths.sort_by_key(|b| b.id);
    stations.sort_by_key(|s| s.id);
    let closest = |taken: &HashSet<PartId>, b: &Berth| {
        let mut best: Option<(&Station, f64)> = None;
        for s in stations.iter().filter(|s| s.kind == b.kind && !taken.contains(&s.id)) {
            let way = sub(&b.at, &s.at);
            let d2 = dot(&way, &way);
            if d2 < best.map_or(f64::INFINITY, |b| b.1) {
                best = Some((s, d2));
            }
        }
        best.map(|b| b.0)
    };
    let mut taken = HashSet::new();
    let mut out: HashMap<PartId, BerthReach> = HashMap::new();
    let mut reached = JsMap::new();
    for b in &berths {
        let Some(s) = closest(&taken, b).filter(|s| close_enough_to_sit(&s.frame, &b.at)) else { continue };
        taken.insert(s.id);
        out.insert(b.id, BerthReach { berth: b.id, kind: b.kind, station: Some(s.id), how: Some(ReachHow::Berth) });
        reached.set(s.id, CrewReachStations { berth: b.id, how: CrewReachStationsHow::Berth });
    }
    for b in &berths {
        if out.contains_key(&b.id) {
            continue;
        }
        let Some(s) = closest(&taken, b) else {
            out.insert(b.id, BerthReach { berth: b.id, kind: b.kind, station: None, how: None });
            continue;
        };
        taken.insert(s.id);
        let line = !guarded(|| path_blocked(d, &b.at, &s.frame.origin, flight_state()), true)?;
        out.insert(b.id, BerthReach { berth: b.id, kind: b.kind, station: Some(s.id), how: Some(if line { ReachHow::Line } else { ReachHow::Walk }) });
        if line {
            reached.set(s.id, CrewReachStations { berth: b.id, how: CrewReachStationsHow::Line });
        }
    }
    Ok(CrewReach { berths: berths.iter().filter_map(|b| out.get(&b.id).cloned()).collect(), stations: reached })
}
