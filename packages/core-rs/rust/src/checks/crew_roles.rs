// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Who crews the ship (checks/crew-roles.ts): each station, console and turret by its job, the flight jobs with no station, whether the ship can fly
//! itself and whether an officer can run its orders, the bays crewed, the transporter and what it still needs, the berths and how many people the life
//! support keeps, and what the ship's systems make of each door. Built from the ship report (report.rs) and the checks' problems; it changes nothing.
//!
//! The two summary lines are Drydock's, as the owner set them: three flight stations (navigator, helm, engineer) fly the ship, and an officer, who needs a
//! berth and a command seat, runs the order queue. They are separate, and an officer is good practice, never a fault. The figures (transporter range, life
//! support, doors) are the game's, cited at each.

use crate::checks::calc::CalculatedValues;
use crate::checks::combat::{combat_report, module_gap};
use crate::checks::crew_reach::crew_reach;
use crate::checks::data::{game_type_name, quality_boost_f, sys, CUBIC_FEET_PER_CUBIC_METER as CF};
use crate::checks::geometry_checks::{kept_by_id, number_setting, operator_loc, room_void_containing_loc};
use crate::checks::problem::Problem;
use crate::checks::report::{door_facts, group_text, live, part_module_system, DoorFact, ShipReport};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{CONSOLE_TRANSPORTER, STATION_COMMAND, STATION_TRANSPORTER, TURRET};
use crate::format::parts::{Part, PartId};
use crate::format::units::FEET_PER_METER;
use crate::geometry::paths::path_graph;
use crate::geometry::state::flight_state;
use crate::js::jsnum::{fround, js_round};
use crate::js::map::{JsMap, JsSet};
use crate::planned::Makers;
use std::collections::HashMap;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The jobs in the order rows are listed.
pub const CREW_JOBS: &[CrewJob] = &[
    CrewJob::Navigator,
    CrewJob::Helm,
    CrewJob::Engineer,
    CrewJob::Command,
    CrewJob::FireControl,
    CrewJob::Shields,
    CrewJob::Sensors,
    CrewJob::Transporter,
    CrewJob::Medic,
    CrewJob::PowerRelay,
    CrewJob::Turret,
];

/// The jobs the ship needs to fly itself (Drydock's rule, as the owner set it).
pub const FLIGHT_JOBS: &[CrewJob] = &[CrewJob::Navigator, CrewJob::Helm, CrewJob::Engineer];

named! {
    pub enum CrewJob {
        Navigator = "navigator",
        Helm = "helm",
        Engineer = "engineer",
        Command = "command",
        FireControl = "fireControl",
        Shields = "shields",
        Sensors = "sensors",
        Transporter = "transporter",
        Medic = "medic",
        PowerRelay = "powerRelay",
        Turret = "turret",
    }
}

#[derive(Clone)]
pub struct CrewRow {
    pub job: CrewJob,
    pub part: PartId,
    /// The part type's name in the game ('Helm Station').
    pub name: String,
    /// The name of the room the operator stands in (the report's room, RoomVoidContainingLoc); None when in none.
    pub room: Option<String>,
    /// The module a user picks for it (engineer, fire control, medic, sensor, shield, transporter, turret); None for the rest.
    pub module: Option<u16>,
    /// The ids of the problems that name this part, in the order the checks gave them, each once.
    pub problems: Vec<String>,
}

/// What the ship's systems make of one door (checks/report.ts doorFacts).
pub type CrewDoor = DoorFact;

#[derive(Clone)]
pub struct CrewRoles {
    /// A row per station, console and turret, by job in CREW_JOBS order, then by part id.
    pub rows: Vec<CrewRow>,
    /// The flight jobs (navigator, helm, engineer) no station does.
    pub missing: Vec<CrewJob>,
    /// Every flight job has a station crew reach: a berth's occupant sits there or walks a clear straight line to it (crew_reach), or the ship has walk
    /// paths and the station has a place to stand and no station-unreachable problem.
    pub flies_itself: bool,
    /// Command seats and officer berths; ready when there is one of each.
    pub officer: CrewRolesOfficer,
    /// Bays whose fire control station crew reach (as for flies_itself), of all the bays.
    pub bays: CrewRolesBays,
    /// None when the ship has no transporter station. A ship can hold several, and the game gives each its own range from its own quality
    /// (DaVessel::TransporterRange, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.h:4823-4833); `range_m` is the first one's, the
    /// transporter with the lowest part id that holds a module.
    pub transporter: Option<CrewRolesTransporter>,
    pub berths: JsMap<CrewRolesBerthsKey, f64>,
    /// How many people the life support keeps, by the game's rule; None when Drydock has no figures for its module.
    pub life_support_for: Option<f64>,
    pub doors: Vec<CrewDoor>,
}

#[derive(Clone)]
pub struct CrewRolesOfficer {
    pub seats: f64,
    pub berths: f64,
    pub ready: bool,
}

#[derive(Clone)]
pub struct CrewRolesBays {
    pub crewed: f64,
    pub of: f64,
}

#[derive(Clone)]
pub struct CrewRolesTransporter {
    pub pads: f64,
    pub range_m: f64,
    pub needs: Vec<CrewRolesTransporterNeed>,
}

named! {
    pub enum CrewRolesTransporterNeed {
        Module = "module",
        Pads = "pads",
        Sensors = "sensors",
        Operator = "operator",
    }
}

named! {
    pub enum CrewRolesBerthsKey {
        Captain = "captain",
        Officer = "officer",
        Crew = "crew",
        Passenger = "passenger",
        Troop = "troop",
        Cryo = "cryo",
    }
}

/// Stations 20-29 and consoles 30-39 by their last digit (PART_TYPE, OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:1349-1368), and the turret
/// (:1386).
fn job_of(ty: u8) -> Option<CrewJob> {
    use CrewJob::*;
    const BY_DIGIT: [CrewJob; 10] = [Command, Engineer, FireControl, Helm, Medic, Navigator, PowerRelay, Sensors, Shields, Transporter];
    match ty {
        TURRET => Some(Turret),
        STATION_COMMAND..=CONSOLE_TRANSPORTER => Some(BY_DIGIT[usize::from(ty % 10)]),
        _ => None,
    }
}

const UNREACHABLE: &str = "station-unreachable";
const NO_PATHS: &str = "no-paths";

/// A transporter's range, whole meters: the smaller of the sensor range and the nominal range of 10,000 m times the transporter's quality boost, in floats
/// (DaVessel::TransporterRange, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.h:4823-4833; NominalTransporterRange, OpenShoresMain@063e763
/// src/lib/util/audef.h:2478-2481).
fn transporter_range_m(sensor_range_ft: f64, quality: f64) -> f64 {
    let sensor = fround(sensor_range_ft);
    let max = fround(10000.0 * FEET_PER_METER * quality_boost_f(quality));
    js_round((if sensor < max { sensor } else { max }) / FEET_PER_METER)
}

/// How many people the life support keeps: the most berths for which the game's need, berths times a cubic meter over the quality boost and never under one
/// cubic meter, is no more than its volume (CalcLifeSupportNeeded, OpenShoresMain@063e763 src/lib/data/designs/auscreport.cpp:5164-5173, as calc.rs ports
/// it).
fn life_support_for(r: &ShipReport) -> Option<f64> {
    if module_gap(r.life_support.module, &sys::LIFE_SUPPORT).is_some() {
        return None;
    }
    let lscuft = r.life_support.volume * CF;
    let tl = quality_boost_f(r.life_support.quality);
    let short = |n: f64| {
        let need = (n * CF) / tl;
        lscuft < if need < CF { CF } else { need }
    };
    if short(0.0) {
        return Some(0.0);
    }
    let mut n = ((lscuft * tl) / CF).floor() + 1.0;
    while n > 0.0 && short(n) {
        n -= 1.0;
    }
    Some(n)
}

/// The report's room id for part `p`, from whichever of its station lists holds it, or as the report finds one.
fn room_id_of(d: &Arc<Design>, r: &ShipReport, p: &Arc<Part>) -> Result<PartId, SohError> {
    let id = &p.id;
    let station = r.command_stations.get(id).or_else(|| r.crew_stations.get(id)).map(|s| s.room_id);
    if let Some(room) = station.or_else(|| r.transporters.get(id).map(|s| s.room_id)).or_else(|| r.turrets.get(id).map(|s| s.room_id)) {
        return Ok(room);
    }
    operator_loc(p)?.map_or(Ok(PartId(0)), |at| room_void_containing_loc(d, &at, 0.5))
}

/// Who crews design `d`: `r` is its ship report, `c` calculate(r), and `problems` the checks' (check_design's), which say which stations crew can't reach.
/// Rows hold every station, console and turret Finalize keeps.
pub fn crew_roles(d: &Arc<Design>, r: &ShipReport, c: &CalculatedValues, problems: &[Problem]) -> Result<CrewRoles, SohError> {
    let mut named: HashMap<PartId, Vec<String>> = HashMap::new();
    for q in problems {
        for id in &q.parts {
            let ids = named.entry(*id).or_default();
            if !ids.contains(&q.id) {
                ids.push(q.id.clone());
            }
        }
    }
    let named = |id: PartId| named.get(&id).map_or(&[][..], |ids| &ids[..]);
    // Crew reach a station as the game seats them (crew_reach.rs): a berth of the right kind close enough that its occupant sits down where it starts, or a
    // clear straight line from the berth, needs no path node, so a ship with no walk paths can still fly itself. Otherwise walk paths must lead to the
    // station's place. The pathing checks name a station they can't reach, but only on a ship with paths: with none in flight they raise the one no-paths
    // warning and name no station (the targets check in diagnostics_pathing.rs stops at a missing main network, which happens exactly when the flight path graph
    // has no segments). A station with no place to stand (no operator location) is never a target, so it counts as out of reach as well.
    let reach = crew_reach(d)?;
    let no_paths = problems.iter().any(|q| q.id == NO_PATHS) || path_graph(d, flight_state())?.segments.is_empty();
    let reachable = |id: PartId| -> Result<bool, SohError> {
        if reach.stations.has(&id) {
            return Ok(true);
        }
        if no_paths || named(id).iter().any(|q| q == UNREACHABLE) {
            return Ok(false);
        }
        // The finite check is defensive: no input reaches it alone (a place that isn't a number is named by the pathing checks).
        let at = kept_by_id(d, id).map_or(Ok(None), operator_loc)?;
        Ok(at.is_some_and(|at| at.iter().all(|x| x.is_finite())))
    };
    let count = |ids: &mut dyn Iterator<Item = PartId>| -> Result<usize, SohError> {
        let mut n = 0;
        for id in ids {
            n += usize::from(reachable(id)?);
        }
        Ok(n)
    };

    let mut rows = vec![];
    for p in live(d) {
        let Some(job) = job_of(p.ty) else { continue };
        let room = Some(room_id_of(d, r, p)?).filter(|id| *id != PartId(0)).and_then(|id| kept_by_id(d, id));
        let module = if part_module_system(p.ty) == sys::COUNT { None } else { number_setting(p, "module") };
        rows.push(CrewRow {
            job,
            part: p.id,
            name: game_type_name(p.ty).map_or_else(|| format!("Part type {}", p.ty), str::to_owned),
            room: room.map(|p| group_text(p)).filter(|name| !name.is_empty()),
            module: module.map(|m| m as u16),
            problems: named(p.id).to_vec(),
        });
    }
    let place = |job: CrewJob| CREW_JOBS.iter().position(|j| *j == job);
    rows.sort_by_key(|x| (place(x.job), x.part));

    let of_job = |job: CrewJob| rows.iter().filter(move |x| x.job == job).map(|x| x.part);
    let missing: Vec<CrewJob> = FLIGHT_JOBS.iter().copied().filter(|job| of_job(*job).next().is_none()).collect();
    let mut flies_itself = true;
    for job in FLIGHT_JOBS {
        flies_itself = flies_itself && count(&mut of_job(*job))? > 0;
    }
    let seats = of_job(CrewJob::Command).count() as f64;

    let stations = live(d).filter(|p| matches!(p.ty, STATION_TRANSPORTER | CONSOLE_TRANSPORTER)).map(|p| p.id);
    let transporter_ids: JsSet<PartId> = stations.chain(r.transporters.keys().copied()).collect();
    let mut transporter = None;
    if !transporter_ids.is_empty() {
        let mut needs = vec![];
        if transporter_ids.iter().any(|id| !r.transporters.contains_key(id)) {
            needs.push(CrewRolesTransporterNeed::Module);
        }
        if r.transporters.values().any(|t| t.pads == 0.0) {
            needs.push(CrewRolesTransporterNeed::Pads);
        }
        let sensors = c.sensor_range > 0.0;
        if !sensors {
            needs.push(CrewRolesTransporterNeed::Sensors);
        }
        // An operator can't be seen in a design: the need is raised only when no transporter station has a place crew reach.
        if count(&mut transporter_ids.iter().copied())? == 0 {
            needs.push(CrewRolesTransporterNeed::Operator);
        }
        let range_m = r.transporters.values().next().filter(|_| sensors).map_or(0.0, |t| transporter_range_m(c.sensor_range, t.quality));
        transporter = Some(CrewRolesTransporter { pads: r.transporters.values().fold(0.0, |n, t| n + t.pads), range_m, needs });
    }

    use CrewRolesBerthsKey::*;
    let berths = [
        (Captain, r.capt_berths),
        (Officer, r.officer_berths),
        (Crew, r.crew_berths),
        (Passenger, r.passenger_berths),
        (Troop, r.troop_berths),
        (Cryo, combat_report(r, c).cryo_berths),
    ];
    Ok(CrewRoles {
        missing,
        flies_itself,
        officer: CrewRolesOfficer { seats, berths: r.officer_berths, ready: seats > 0.0 && r.officer_berths > 0.0 },
        bays: CrewRolesBays { crewed: count(&mut r.bays.keys().copied())? as f64, of: r.bays.len() as f64 },
        transporter,
        berths: berths.into_iter().collect(),
        life_support_for: life_support_for(r),
        doors: door_facts(d)?,
        rows,
    })
}
