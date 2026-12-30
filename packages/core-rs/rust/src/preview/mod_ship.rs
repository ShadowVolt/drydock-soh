// SPDX-License-Identifier: MIT
//! The running ship as a mod sees it: the figures of the mod API's OsmShipState, OsmSystem, OsmStation and OsmContact (github.com/ShadowVolt/drydock-mods, api/osm.h), whose
//! numbers for kinds, stances and bits are used as they are. In the game the hook works the same out from the game's own functions.
//!
//! What a ship hasn't got, or the run doesn't know, has its bit in `has` off, and is 0.

use super::attack::UNKNOWN;
use super::body::In;
use super::fight::hurt::is_structural;
use super::fight::hit::HitReport;
use super::fight::meet::On;
use super::fight::{Other, Who};
use super::flight::LIGHT_FT_S;
use super::frames::Lies;
use super::given::Ms;
use super::panels::Kind;
use super::run::Run;
use super::works::{ftl, FtlPower, SysId};
use super::world::Goal;
use crate::checks::data::{cid, sys};
use crate::companion::Companion;
use crate::format::design::Design;
use crate::format::part_types::*;
use crate::format::parts::{Part, PartId, BIT_HIDE};
use crate::interior::display_tags::{system_id_for_marker_key, system_marker_key_of_group};
use crate::model::settings::part_refs;
use crate::vec3::{box_of, length, mid, Vec3};
use crate::wire::SohError;
use std::collections::BTreeMap;
use std::sync::Arc;

/// OsmShipState.has
pub mod has {
    pub const ALERT: u32 = 1;
    pub const ON: u32 = 2;
    pub const STRUCTURE: u32 = 4;
    pub const WORST_SYSTEM: u32 = 8;
    pub const FUEL: u32 = 16;
    pub const CAPACITOR: u32 = 32;
    pub const SHIELDS: u32 = 64;
    pub const SENSOR_RANGE: u32 = 128;
    pub const SPEED: u32 = 256;
    pub const NAME: u32 = 512;
    pub const DESIGN: u32 = 1024;
    pub const ATTITUDE: u32 = 2048;
    pub const VELOCITY: u32 = 4096;
    pub const ALTITUDE: u32 = 8192;
    pub const FTL: u32 = 16384;
    pub const TARGET: u32 = 32768;
    pub const WEAPONS: u32 = 65536;
    pub const TARGET_HAS_SHIELD: u32 = 131072;
    /* API 1.3 */
    pub const CREW_META: u32 = 4_194_304;
}
/// OsmShipState.ship_flags (API 1.3)
pub mod ship_flags {
    pub const IS_STATION: u32 = 1;
    pub const IS_PRIVATE: u32 = 2;
    pub const IS_PIRATE: u32 = 4;
    pub const HAS_BAR: u32 = 8;
    pub const HAS_PANTRY: u32 = 16;
    pub const HAS_GRAV_LS: u32 = 32;
    pub const DOCKED_IN_BAY: u32 = 64;
    pub const DIRECTLY_ABOARD: u32 = 128;
}
/// OsmShipState.ftl_state
pub mod ftl_state {
    pub const OFF: u32 = 0;
    pub const CHARGING: u32 = 1;
    pub const READY: u32 = 2;
    pub const ENGAGED: u32 = 3;
    pub const COOLING: u32 = 4;
}
/// OsmEvent.flags for OSM_EVENT_HIT
pub mod hit_flags {
    pub const HAS_AT: u32 = 1;
    pub const SHIELD: u32 = 2;
}
/// OsmShipState.on and .fitted
pub mod on {
    pub const POWER_PLANT: u32 = 1;
    pub const SHIELDS: u32 = 2;
    pub const SENSORS: u32 = 4;
    pub const DRIVE: u32 = 8;
    pub const CLOAK: u32 = 16;
    pub const MOORED: u32 = 32;
    pub const LANDED: u32 = 64;
    pub const FTL: u32 = 128;
}
/// OsmContact.kind: those that Preview has.
pub mod contact {
    pub const SHIP: u32 = 1;
    pub const STATION: u32 = 2;
    pub const PLANET: u32 = 8;
    pub const STAR: u32 = 9;
}
/// OsmStation.kind and .who
pub mod station {
    pub const COMMAND: u32 = 1;
    pub const HELM: u32 = 2;
    pub const NAVIGATION: u32 = 3;
    pub const SENSORS: u32 = 4;
    pub const SHIELDS: u32 = 5;
    pub const FIRE_CONTROL: u32 = 6;
    pub const ENGINEER: u32 = 7;
    pub const POWER_RELAY: u32 = 8;
    pub const TRANSPORTER: u32 = 9;
    pub const SURGERY: u32 = 10;
    pub const TURRET: u32 = 11;
}
pub mod who {
    pub const NOBODY: u32 = 0;
    pub const CREW: u32 = 1;
    /// The user. Preview has no other player (2).
    pub const THIS_PLAYER: u32 = 3;
}
/// OsmContact.stance and .flags
pub mod stance {
    pub const UNKNOWN: u32 = 0;
    pub const ENEMY: u32 = 4;
}
pub mod flags {
    pub const HIDES: u32 = 1;
    pub const SHIELDS_UP: u32 = 2;
    pub const LOCKED_ON: u32 = 4;
}

/// Impact details for `OSM_EVENT_HIT` (API 1.1).
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct ModHit {
    /// Impact point in the ship's frame (ft), when known (`hit_flags::HAS_AT`).
    pub at: Option<[f32; 3]>,
    pub shield: bool,
    pub severity: f32,
    pub flags: u32,
}

#[derive(Clone, PartialEq, Debug)]
pub struct ModShip {
    pub has: u32,
    /// 0 green, 1 yellow, 2 red.
    pub alert: u32,
    pub on: u32,
    pub fitted: u32,
    /// Shares, 0 to 1.
    pub structure: f64,
    pub worst_system: f64,
    pub fuel: f64,
    pub capacitor: f64,
    /// What each side holds of what it can hold now, in the order of `works::Side`.
    pub shields: [f64; 6],
    pub sensor_range_ft: f64,
    pub speed_fps: f64,
    pub name: String,
    pub design: String,
    /// World-frame forward and up unit vectors from `Motion::attitude`.
    pub forward: Vec3,
    pub up: Vec3,
    /// Ship-frame velocity in ft/s.
    pub velocity_fps: Vec3,
    pub altitude_ft: f64,
    pub gravity_fps2: f64,
    pub in_atmosphere: bool,
    pub ftl_state: u32,
    pub ftl_charge: f64,
    pub ftl_power_need: f64,
    pub ftl_dest: String,
    /// Aboard + seated gated target telemetry. `target_shield_avg` is `-1.0` unless `has::TARGET_HAS_SHIELD`.
    pub target_id: u32,
    pub target_range_ft: f64,
    pub target_shield_avg: f64,
    pub target_stance: u32,
    /// Aboard + seated gated weapon readiness telemetry.
    pub bays_total: u32,
    pub bays_ready: u32,
    pub turrets_total: u32,
    pub turrets_ready: u32,
    pub incoming_missiles: u32,
    /// Most recent hit on the user's own ship, when any.
    pub last_hit: Option<ModHit>,
    /// All it has, damaged or not, in the order of `Hurt::systems`: the hull, the hold, the fuel and the consoles too, which aren't in `Works::systems`.
    pub systems: Vec<ModSystem>,
    /// By part id.
    pub stations: Vec<ModStation>,
    /// The nearest first.
    pub contacts: Vec<ModContact>,
    /// 0: none to be had; 1: the user sits at the sensors; 2: what is around the ship.
    pub source: u32,
    pub aboard: bool,
    /* API 1.3 trailing fields (`has::CREW_META`). `ship_structure` is distinct from `structure`. */
    pub crew_capacity: u32,
    pub empire_id: u32,
    pub dominant_species: String,
    /// `0=SC_Hull`, `1=SC_Starship`, `2=SC_Spaceship`, `4=SC_Station`.
    pub ship_structure: u32,
    pub ship_flags: u32,
    pub trade_range_ft: f64,
    pub park_spacecraft: u32,
    pub repair_secs: f64,
    pub cargo_used: f64,
    pub cargo_cap: f64,
    pub parent_ship: u32,
    pub to_parent: [f64; 12],
}

impl Default for ModShip {
    fn default() -> Self {
        Self {
            has: 0,
            alert: 0,
            on: 0,
            fitted: 0,
            structure: 0.0,
            worst_system: 0.0,
            fuel: 0.0,
            capacitor: 0.0,
            shields: [0.0; 6],
            sensor_range_ft: 0.0,
            speed_fps: 0.0,
            name: String::new(),
            design: String::new(),
            forward: [0.0, 1.0, 0.0],
            up: [0.0, 0.0, 1.0],
            velocity_fps: [0.0; 3],
            altitude_ft: 0.0,
            gravity_fps2: 0.0,
            in_atmosphere: false,
            ftl_state: ftl_state::OFF,
            ftl_charge: 0.0,
            ftl_power_need: 0.0,
            ftl_dest: String::new(),
            target_id: 0,
            target_range_ft: 0.0,
            target_shield_avg: -1.0,
            target_stance: 0,
            bays_total: 0,
            bays_ready: 0,
            turrets_total: 0,
            turrets_ready: 0,
            incoming_missiles: 0,
            last_hit: None,
            systems: vec![],
            stations: vec![],
            contacts: vec![],
            source: 0,
            aboard: false,
            crew_capacity: 0,
            empire_id: 0,
            dominant_species: String::new(),
            ship_structure: 0,
            ship_flags: 0,
            trade_range_ft: 0.0,
            park_spacecraft: 0,
            repair_secs: 0.0,
            cargo_used: 0.0,
            cargo_cap: 0.0,
            parent_ship: 0,
            to_parent: [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0],
        }
    }
}

/// `kind`: the game's SYSTEM and 1 (`SysId.system` counts from 0). `part`: 0 where a ship has only one of the kind.
#[derive(Clone, PartialEq, Debug)]
pub struct ModSystem {
    pub kind: u32,
    pub part: Option<PartId>,
    pub left: f64,
    /// Where it sits, in feet, in the ship's frame; None where no part says so (`place_of`).
    pub at: Option<Vec3>,
}

/// A station or turret: its part, `station`'s kind of work, `who` is at it now (`Run.seat`, and the crew who sit at theirs), and the middle of the part.
#[derive(Clone, PartialEq, Debug)]
pub struct ModStation {
    pub part: PartId,
    pub kind: u32,
    pub who: u32,
    pub at: Vec3,
}

/// `at`: feet, in the ship's frame. `id`: the same for as long as the contact is there: 1 for the target, and from 100 on the globes and then the stars by their places in `World`.
#[derive(Clone, PartialEq, Debug)]
pub struct ModContact {
    pub id: u32,
    pub kind: u32,
    pub stance: u32,
    pub flags: u32,
    pub at: Vec3,
    pub name: String,
    pub line: String,
}

/// A part that belongs to a system: `kind` counts from 0, as `SysId.system` does.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SystemPart {
    pub part: PartId,
    pub kind: u8,
    /// The station that a service panel is tied to (AssociatedPartId): the bay's or the FTL drive's it stands for.
    pub of: Option<PartId>,
    pub at: Vec3,
}

/// What of the design a mod is told, worked out once a run (`Run::mod_places`): a ship has thousands of parts, and they don't change while it runs. Both by part id.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Places {
    pub systems: Vec<SystemPart>,
    /// Explicit system position overrides keyed by `sys::*`: `BIT_HIDE` `Mesh` parts tagged `#osm1-x-sys-<key>`
    /// win over `companion.system_markers` when both are present.
    pub markers: BTreeMap<u8, Vec3>,
    /// Each with nobody at it.
    pub stations: Vec<ModStation>,
}

impl Places {
    pub fn of(d: &Design) -> Places {
        Self::of_with_companion(d, None)
    }

    pub fn of_with_companion(d: &Design, companion: Option<&Companion>) -> Places {
        let mut out = Places::default();
        let mut marker_parts: Vec<(PartId, u8, Vec3)> = vec![];
        for p in d.parts.iter() {
            if p.ty == MESH && (p.header.bits & BIT_HIDE) != 0 {
                if let Some(units) = p.header.group.as_deref() {
                    let group = String::from_utf16_lossy(units);
                    if let Some(key) = system_marker_key_of_group(&group) {
                        if let (Some(sys_id), Some(at)) = (system_id_for_marker_key(key), middle(p)) {
                            marker_parts.push((p.id, sys_id, at));
                        }
                    }
                }
            }
            let (kind, station) = (system_of_type(p.ty), station_of_type(p.ty));
            if kind.is_none() && station.is_none() {
                continue;
            }
            let Some(at) = middle(p) else { continue };
            if let Some(kind) = kind {
                let of = matches!(p.ty, PANEL_FTL_DRIVE | PANEL_WEAPON).then(|| part_refs(p).map(|r| r.1).next()).flatten();
                out.systems.push(SystemPart { part: p.id, kind, of, at });
            }
            if let Some(kind) = station {
                out.stations.push(ModStation { part: p.id, kind, who: who::NOBODY, at });
            }
        }
        marker_parts.sort_by_key(|(id, _, _)| *id);
        for (_, sys_id, at) in marker_parts {
            out.markers.entry(sys_id).or_insert(at);
        }
        if let Some(markers) = companion.and_then(|c| c.system_markers.as_deref()) {
            for (key, pt) in markers.iter() {
                if let Some(sys_id) = key.as_str().and_then(system_id_for_marker_key) {
                    out.markers.entry(sys_id).or_insert(*pt);
                }
            }
        }
        out.systems.sort_by_key(|s| s.part);
        out.stations.sort_by_key(|s| s.part);
        out
    }
}

/// Of the box round it, in every state it has.
fn middle(p: &Part) -> Option<Vec3> {
    let corners: Vec<Vec3> = p.meshes().flat_map(|m| m.shape.pos.view().iter().copied().collect::<Vec<_>>()).collect();
    box_of(&corners).map(|b| mid(&b.min, &b.max))
}

/// Converts a fight `HitReport` into API 1.1 `ModHit` metadata in the ship's frame.
pub fn mod_hit_of(hit: &HitReport, lies: &Lies, shield_units: f64, structure: f64) -> ModHit {
    let at = hit.at.map(|p| {
        let local = lies.place_in(&p);
        [local[0] as f32, local[1] as f32, local[2] as f32]
    });
    let shield = matches!(hit.on, On::Side(_));
    let raw_dmg = hit.shield[0] + hit.shield[1] + hit.armor[0] + hit.armor[1] + hit.damage[0] + hit.damage[1];
    let denom = if shield { shield_units.max(1.0) } else { structure.max(1.0) };
    let severity = (raw_dmg / denom).clamp(0.0, 1.0) as f32;
    let mut flags = 0;
    if at.is_some() {
        flags |= hit_flags::HAS_AT;
    }
    if shield {
        flags |= hit_flags::SHIELD;
    }
    ModHit { at, shield, severity, flags }
}

/// As the ship is now. It changes nothing: a run that is asked goes on as one that isn't.
///
/// Contacts are there only while the sensors work: the target when it is in their range and its cloak doesn't hide it (`Run::is_enemy_hidden`; one cloaked and near is an "Unidentified Contact"), and
/// the globes and stars of the system the ship is in, at any distance, as the game's own scan has them.
pub fn mod_ship(run: &mut Run) -> Result<ModShip, SohError> {
    let now = run.now;
    let sensors_work = run.own.ship.sensors_work();
    let hidden = run.is_enemy_hidden();
    let contacts = if sensors_work { contacts_of(run, now) } else { vec![] };
    let target_shield_avg = if sensors_work && !hidden {
        run.other.as_ref().filter(|o| !o.is_gone()).and_then(|o| {
            let cloaked = matches!(o, Other::Crewed(e) if e.vessel.ship.works.cloaked);
            if cloaked {
                return None;
            }
            let (sides, full) = o.sides(now)?;
            (full > 0.0).then(|| (sides.charge.iter().sum::<f64>() / (6.0 * full)).clamp(0.0, 1.0))
        })
    } else {
        None
    };
    let incoming_missiles = if sensors_work {
        run.fight.thrown.iter().filter(|t| t.by.ship() == Who::Foe && t.sort.is_missile()).count() as u32
    } else {
        0
    };
    let last_hit = {
        let lies = run.own.ship.works.motion.lies();
        let shield_units = run.own.ship.works.shield_units();
        let structure_hits = run.own.can.as_ref().map_or(0.0, |c| f64::from(c.hurt.structure()));
        run.fight
            .told
            .shots
            .iter()
            .rev()
            .flat_map(|s| s.hits.iter().rev())
            .find(|h| h.who == Who::Own)
            .map(|h| mod_hit_of(h, &lies, shield_units, structure_hits))
    };
    let Run { mod_places, own: v, seat, you, .. } = run;
    let places = &*mod_places.get_or_insert_with(|| Places::of(&v.copy.design));
    let (v, ship, w) = (&*v, &v.ship, &v.ship.works);
    let r = &v.report;

    let bits = |all: &[(u32, bool)]| all.iter().filter(|x| x.1).fold(0, |sum, x| sum | x.0);
    let fitted = bits(&[
        (on::POWER_PLANT, r.power_plant.volume > 0.0),
        (on::SHIELDS, r.shield.module != cid::INVALID && r.shield.volume > 0.0),
        (on::SENSORS, r.sensor.module != cid::INVALID && r.sensor.volume > 0.0),
        (on::DRIVE, r.maneuver_drive.volume > 0.0),
        (on::CLOAK, w.of.cloaks),
        (on::FTL, !r.ftl_drives.is_empty()),
    ]);
    let on_now = bits(&[
        (on::POWER_PLANT, ship.plant_works()),
        (on::SHIELDS, ship.shields_on(now)),
        (on::SENSORS, ship.sensors_work()),
        (on::DRIVE, ship.drive_works()),
        (on::CLOAK, w.cloaked),
        (on::MOORED, w.moored),
        (on::LANDED, ship.on_ground(&v.outside)),
        (on::FTL, ship.any_ftl_hot()),
    ]);

    // What a fight goes by has all of a ship's systems. Without it, as for a ship whose hit points can't be worked out, those that take power are known.
    let left: Vec<(SysId, f64)> = match &v.can {
        Some(can) => can.hurt.systems.iter().map(|s| (s.id, share(s.left().into(), s.most.into()))).collect(),
        None => w.systems.iter().map(|s| (s.id, share(s.health.into(), s.hits.into()))).collect(),
    };
    let structure = v.can.as_ref().filter(|can| can.hurt.structure() > 0).map(|can| share(can.hurt.structure().saturating_sub(can.hurt.structural()).into(), can.hurt.structure().into()));
    let worst = left.iter().filter(|s| !is_structural(s.0)).map(|s| s.1).reduce(f64::min);
    let fuel = (w.of.fuel_max > 0.0).then(|| share(w.fuel, w.of.fuel_max.into()));
    let capacitor = (w.of.capacitor_max > 0.0).then(|| share(ship.power.capacitor.into(), w.of.capacitor_max.into()));
    let shields = (fitted & on::SHIELDS != 0).then(|| w.shield_charge.map(|c| share(c, w.shield_units())));
    let range = (fitted & on::SENSORS != 0).then(|| f64::from(w.sensor_range()));
    // Preview has no name for the ship beside its design's.
    let design = v.copy.design.head.name.as_deref().map(String::from_utf16_lossy).unwrap_or_default();

    let lies = w.motion.lies();
    let forward = lies.way_out(&[0.0, 1.0, 0.0]);
    let up = lies.way_out(&[0.0, 0.0, 1.0]);
    let velocity_fps = w.motion.speed;
    let speed_fps = length(&velocity_fps);
    let altitude_ft = v.outside.altitude;
    let gravity_fps2 = v.outside.gravity;
    let in_atmosphere = v.outside.in_atmosphere;

    let has_ftl = !w.ftl.is_empty();
    let (ftl_state, ftl_charge, ftl_power_need) = if let Some((id, state)) = w.ftl.iter().next() {
        let (st, charge) = match state.commit {
            c if state.power == FtlPower::On && (ftl::CHARGED_BEGIN..=ftl::CHARGED_END).contains(&c) => {
                (if speed_fps > LIGHT_FT_S { ftl_state::ENGAGED } else { ftl_state::READY }, 1.0)
            }
            c if (ftl::PRECHARGE_1..ftl::CHARGED_BEGIN).contains(&c) => {
                (ftl_state::CHARGING, (f64::from(c) / f64::from(ftl::CHARGED_BEGIN)).clamp(0.0, 1.0))
            }
            c if c >= ftl::DISCHARGE_1 => {
                let span = f64::from(ftl::DISCHARGED.saturating_sub(ftl::CHARGED_END).max(1));
                (ftl_state::COOLING, (f64::from(ftl::DISCHARGED.saturating_sub(c)) / span).clamp(0.0, 1.0))
            }
            _ => (ftl_state::OFF, 0.0),
        };
        let need = f64::from(w.power_to_engage(*id, state.setting).max(0.0));
        (st, charge, need)
    } else {
        (ftl_state::OFF, 0.0, 0.0)
    };
    let ftl_dest = w.mission.waypoint.map_or_else(String::new, |wp| match wp.to {
        Goal::Star(k) => v.outside.world.stars.get(k).map_or_else(String::new, |s| s.name.to_owned()),
        Goal::Globe(k) => v.outside.world.globes.get(k).map_or_else(String::new, |g| g.name.to_owned()),
        Goal::Start => String::new(),
    });

    let aboard = you.body.parent == In::Ship;
    let can_see_combat = aboard && seat.is_some();

    let (target_id, target_range_ft, target_stance, out_shield_avg, has_target, has_target_shield) = if can_see_combat {
        if let Some(c) = contacts.iter().find(|c| c.id == 1) {
            match target_shield_avg {
                Some(avg) => (c.id, length(&c.at), c.stance, avg, true, true),
                None => (c.id, length(&c.at), c.stance, -1.0, true, false),
            }
        } else {
            (0, 0.0, 0, -1.0, false, false)
        }
    } else {
        (0, 0.0, 0, -1.0, false, false)
    };

    let (bays_total, bays_ready, turrets_total, turrets_ready, out_incoming) = if can_see_combat {
        let mut bt = 0_u32;
        let mut br = 0_u32;
        let mut tt = 0_u32;
        let mut tr = 0_u32;
        for s in &w.systems {
            match s.id.system {
                sys::WEAPON => {
                    bt += 1;
                    if s.takes > 0 && !v.guns.waiting.iter().any(|p| p.bay == s.id.which) {
                        br += 1;
                    }
                }
                sys::TURRET => {
                    tt += 1;
                    if s.takes > 0 && !v.guns.loads.turrets.get(&s.id.which).is_some_and(|b| b.left == 0) {
                        tr += 1;
                    }
                }
                _ => {}
            }
        }
        (bt, br, tt, tr, incoming_missiles)
    } else {
        (0, 0, 0, 0, 0)
    };

    let ship_structure = r.structure as u32;
    let crew_capacity = (r.capt_berths + r.crew_berths + r.officer_berths + r.passenger_berths + r.troop_berths).max(0.0) as u32;
    let ship_flags = bits(&[
        (ship_flags::IS_STATION, ship_structure == 4),
        (ship_flags::HAS_BAR, r.has_bar),
        (ship_flags::HAS_PANTRY, r.has_pantry),
        (ship_flags::HAS_GRAV_LS, ship.power.life_support && ship.power.gravity_module),
        (ship_flags::DIRECTLY_ABOARD, aboard),
    ]);
    let has = bits(&[
        (has::ALERT | has::ON | has::SPEED | has::ATTITUDE | has::VELOCITY | has::ALTITUDE | has::CREW_META, true),
        (has::STRUCTURE, structure.is_some()),
        (has::WORST_SYSTEM, worst.is_some()),
        (has::FUEL, fuel.is_some()),
        (has::CAPACITOR, capacitor.is_some()),
        (has::SHIELDS, shields.is_some()),
        (has::SENSOR_RANGE, range.is_some()),
        (has::NAME | has::DESIGN, !design.is_empty()),
        (has::FTL, has_ftl),
        (has::TARGET, has_target),
        (has::TARGET_HAS_SHIELD, has_target_shield),
        (has::WEAPONS, can_see_combat),
    ]);
    let source = match (ship.sensors_work(), seat.as_ref().and_then(|s| s.kind)) {
        (false, _) => 0,
        (true, Some(Kind::Sensors)) => 1,
        (true, _) => 2,
    };
    let at_station = |part: PartId| {
        if seat.as_ref().is_some_and(|s| s.station == part) {
            who::THIS_PLAYER
        } else if v.crew.people.iter().any(|p| p.wants.seat == Some(part)) {
            who::CREW
        } else {
            who::NOBODY
        }
    };
    Ok(ModShip {
        has,
        alert: w.alert as u32,
        on: on_now,
        fitted,
        structure: structure.unwrap_or(0.0),
        worst_system: worst.unwrap_or(0.0),
        fuel: fuel.unwrap_or(0.0),
        capacitor: capacitor.unwrap_or(0.0),
        shields: shields.unwrap_or([0.0; 6]),
        sensor_range_ft: range.unwrap_or(0.0),
        speed_fps,
        name: design.clone(),
        design,
        forward,
        up,
        velocity_fps,
        altitude_ft,
        gravity_fps2,
        in_atmosphere,
        ftl_state,
        ftl_charge,
        ftl_power_need,
        ftl_dest,
        target_id,
        target_range_ft,
        target_shield_avg: out_shield_avg,
        target_stance,
        bays_total,
        bays_ready,
        turrets_total,
        turrets_ready,
        incoming_missiles: out_incoming,
        last_hit,
        systems: left.iter().map(|(id, left)| ModSystem { kind: u32::from(id.system) + 1, part: Some(id.which).filter(|p| p.0 != 0), left: *left, at: place_of_with_markers(&places.systems, &places.markers, *id) }).collect(),
        stations: places.stations.iter().map(|s| ModStation { who: at_station(s.part), ..s.clone() }).collect(),
        contacts,
        source,
        aboard,
        crew_capacity,
        empire_id: 0,
        dominant_species: "human".to_owned(),
        ship_structure,
        ship_flags,
        trade_range_ft: 0.0,
        park_spacecraft: r.park_spacecraft.max(0.0) as u32,
        repair_secs: 0.0,
        cargo_used: 0.0,
        cargo_cap: r.hold_volume.max(0.0),
        parent_ship: 0,
        to_parent: [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0],
    })
}

/// 0 to 1; 0 of nothing.
fn share(left: f64, most: f64) -> f64 {
    if most > 0.0 { (left / most).clamp(0.0, 1.0) } else { 0.0 }
}

/// What the ship's sensors find, the nearest first.
fn contacts_of(run: &mut Run, now: Ms) -> Vec<ModContact> {
    /// The numbers of the globes and stars begin here.
    const FIRST_FAR: u32 = 100;
    let hidden = run.is_enemy_hidden();
    let (own, lies) = (&run.own, run.own.ship.works.motion.lies());
    let mut out = vec![];
    if let Some(o) = run.other.as_ref().filter(|o| !hidden && !o.is_gone()) {
        let seen = o.known().zip(o.hurt()).map(|(known, hurt)| known.seen(&o.lies(), hurt));
        // As `Run::look` has it for the ship's own scopes, but as it is now.
        let cloaked = matches!(o, Other::Crewed(e) if e.vessel.ship.works.cloaked);
        if let Some((t, at)) = seen.map(|t| { let at = t.from_ship(&lies); (t, at) }).filter(|(_, at)| length(at) < f64::from(own.ship.works.sensor_range())) {
            let bits = [(flags::HIDES, cloaked), (flags::SHIELDS_UP, o.sides(now).is_some()), (flags::LOCKED_ON, own.ship.works.locked)];
            out.push(ModContact {
                id: 1,
                kind: if t.kind == "Station" { contact::STATION } else { contact::SHIP },
                // The game's own scan tells whose enemy a cloaked one is, too (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:10283-10308).
                stance: stance::ENEMY,
                flags: bits.iter().filter(|b| b.1).fold(0, |sum, b| sum | b.0),
                at,
                name: if cloaked { UNKNOWN.to_owned() } else { t.name },
                line: if cloaked || t.class.is_empty() { String::new() } else { format!("{} class", t.class) },
            });
        }
    }
    let world = &own.outside.world;
    let star = world.star_of(&lies.place);
    let far = |place: usize, kind, name: &str, middle: &Vec3| ModContact { id: FIRST_FAR + place as u32, kind, stance: stance::UNKNOWN, flags: 0, at: lies.place_in(middle), name: name.to_owned(), line: String::new() };
    out.extend(world.globes.iter().enumerate().filter(|(_, g)| g.star == star).map(|(k, g)| far(k, contact::PLANET, g.name, &g.middle)));
    let s = &world.stars[star];
    out.push(far(world.globes.len() + star, contact::STAR, s.name, &s.middle));
    out.sort_by(|a, b| length(&a.at).total_cmp(&length(&b.at)));
    out
}

/// The system that a part of this type stands for: what the game's AuScPart::SightedSystem answers (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:15213-21315), but for its SYS_Hull, which every plain part
/// has, and a berth's life support, which is no system of the ship. The service panels, stations and consoles, turrets, launchers and vehicle spots. A landing system is one too, though the game says hull of it: the system
/// goes by that part's own number (auscreport.cpp:5870-5873).
pub fn system_of_type(ty: u8) -> Option<u8> {
    Some(match ty {
        PANEL_FTL_DRIVE => sys::FTL_DRIVE,
        PANEL_LIFE_SUPPORT => sys::LIFE_SUPPORT,
        PANEL_MANEUVER_DRIVE => sys::MANEUVER_DRIVE,
        PANEL_POWER_PLANT => sys::POWER_PLANT,
        PANEL_SENSOR => sys::SENSOR,
        PANEL_SHIELD => sys::SHIELD,
        PANEL_WEAPON => sys::WEAPON,
        PANEL_CAPACITOR => sys::CAPACITOR,
        STATION_COMMAND..=CONSOLE_TRANSPORTER => sys::COMMAND_AND_CONTROL,
        TURRET => sys::TURRET,
        SPACE_VEHICLE_LAUNCHER => sys::VEHICLE_LAUNCH,
        SPACE_VEHICLE_PARKING_SPOT | ROCKET_PARKING_SPOT | SPACE_VEHICLE_LANDING_SYSTEM => sys::VEHICLE_LANDING,
        _ => return None,
    })
}

/// `station`'s number for a part of this type; None for what is no station. A console and a station of the same work are one kind.
pub fn station_of_type(ty: u8) -> Option<u32> {
    if ty == TURRET {
        return Some(station::TURRET);
    }
    Some(match Kind::of(ty)? {
        Kind::Command => station::COMMAND,
        Kind::Helm => station::HELM,
        Kind::Navigation => station::NAVIGATION,
        Kind::Sensors => station::SENSORS,
        Kind::Shields => station::SHIELDS,
        Kind::FireControl => station::FIRE_CONTROL,
        Kind::Engineer => station::ENGINEER,
        Kind::Power => station::POWER_RELAY,
        Kind::Transporter => station::TRANSPORTER,
        Kind::Surgery => station::SURGERY,
    })
}

/// Where a system sits: the middle of the box round its part. That is the part its id names. A bay's and an FTL drive's id names its station, and they sit at the service panel that is tied to that. One without a part of its own,
/// and one whose panel is tied to nothing, sits at the part of its kind with the lowest id. The hook has the same rule (hook/src/game/design.h of the mods' repository). `parts` by id.
pub fn place_of(parts: &[SystemPart], id: SysId) -> Option<Vec3> {
    let at_panels = matches!(id.system, sys::FTL_DRIVE | sys::WEAPON);
    let its = parts.iter().filter(|_| id.which.0 != 0).find(|s| if at_panels { s.kind == id.system && s.of == Some(id.which) } else { s.part == id.which });
    its.or_else(|| parts.iter().find(|s| s.kind == id.system)).map(|s| s.at)
}

/// Like `place_of`, preferring explicit system marker overrides (`#osm1-x-sys-<key>` or `companion.system_markers`).
pub fn place_of_with_markers(parts: &[SystemPart], markers: &BTreeMap<u8, Vec3>, id: SysId) -> Option<Vec3> {
    if let Some(at) = markers.get(&id.system) {
        return Some(*at);
    }
    place_of(parts, id)
}

/// The most triangles of a hull that a mod is told of.
const MOST_TRIANGLES: usize = 2_000_000;

/// The triangles of the ship's Hull parts, nine numbers each, by part id and then as the part has them: feet, in the ship's frame, counterclockwise seen from outside; 2,000,000 at the most. It is asked for once a run and copied whole.
pub fn mod_hull(run: &Run) -> Result<Arc<[f32]>, SohError> {
    let mut hulls: Vec<&Arc<Part>> = run.own.copy.design.parts.iter().filter(|p| p.ty == HULL).collect();
    hulls.sort_by_key(|p| p.id);
    let mut out = vec![];
    for m in hulls.iter().flat_map(|p| p.meshes()) {
        let room = MOST_TRIANGLES - out.len() / 9;
        // Stored clockwise.
        out.extend(m.shape.pos.view().tris().take(room).flat_map(|[a, b, c]| [*a, *c, *b]).flatten().map(|x| x as f32));
    }
    Ok(out.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::works::Side;
    use crate::build::new_part::{new_part, PartGeometry};
    use crate::build::part_modules::set_part_module;
    use crate::build::rooms::{add_room, RoomOptions, RoomSpec};
    use crate::format::build::box_faces;
    use crate::format::design::DesignType;
    use crate::format::new_design::new_design;
    use crate::format::props::{decode_props, with_props, DesignProps, ScTail};
    use crate::given::TypeOrName;
    use crate::model::commands::{add_part, set_part_settings};
    use crate::model::settings::SettingValue;
    use crate::preview::camera::View;
    use crate::preview::character::Character;
    use crate::preview::fight::enemy::Behaves;
    use crate::preview::fight::foe::Place;
    use crate::preview::fight::hit;
    use crate::preview::outside::Setting;
    use crate::preview::run::{Choices, Entry};
    use crate::preview::stations::{sit, stand};
    use crate::preview::wish::KeySet;
    use crate::preview::works::Shields;
    use crate::vec3::distance;

    fn with(d: &Arc<Design>, ty: &str, geometry: PartGeometry) -> (Arc<Design>, PartId) {
        let p = new_part(d, &TypeOrName::Name(ty.into()), &geometry, None, &Default::default()).unwrap();
        (add_part(d, &p).unwrap().0, p.id)
    }

    /// A bridge with the captain's chair, a sensor and a shield station, a berth for each, a panel of the power plant, and all that makes a ship go but an FTL drive.
    fn ship() -> Arc<Design> {
        let d = new_design(DesignType::Spacecraft, None).unwrap();
        let (d, _) = with(&d, "Hull", PartGeometry::Faces { faces: box_faces(&[-2.0, -2.0, -2.0], &[62.0, 32.0, 14.0]) });
        let named = RoomOptions { name: Some("Bridge".into()), ..RoomOptions::default() };
        let mut d = add_room(&d, Ok(&RoomSpec::Box { min: [0.0; 3], max: [60.0, 30.0, 12.0] }), &named).unwrap().design;
        let facing = |x: f64, y: f64| PartGeometry::AtFacing { at: [x, y, 3.0], facing: [-1.0, 0.0, 0.0], size: None, up: None };
        for (i, (ty, module)) in [("StationCommand", None), ("StationSensor", Some(cid::SENSOR_MODULE)), ("StationShield", Some(cid::ENERGY_SHIELD_MODULE))].into_iter().enumerate() {
            let (next, id) = with(&d, ty, facing(8.0 * i as f64 + 5.0, 8.0));
            d = if let Some(module) = module { set_part_module(&next, id, module.into()).unwrap().0 } else { next };
            d = with(&d, if i == 0 { "BerthOfficer" } else { "BerthCrew" }, facing(8.0 * i as f64 + 5.0, 24.0)).0;
        }
        d = with(&d, "PanelPowerPlant", facing(40.0, 8.0)).0;
        let Some(DesignProps::Spacecraft(pre, tail)) = decode_props(&d.head).unwrap() else { panic!("no ship") };
        let tail = ScTail { capacitor: 400, fuel: 500, maneuver_drive: 600, power_plant: 300, sensors: 200, shields: 200, ..tail };
        with_props(&d, &DesignProps::Spacecraft(pre, tail)).unwrap()
    }
    fn started(d: &Arc<Design>) -> Run {
        let choices = Choices { setting: Setting::Space, power_on: true, view: View::First, views: Default::default(), body: Character::DEFAULT_HUMAN, keys: KeySet::Classic, starlight: None };
        Run::enter(d, choices, &Entry { eye: [-90.0, 8.0, 40.0], toward: [0.0, 1.0, -1.0], looked_at: None, aboard: true }).unwrap().0
    }
    /// The same with everything on and the crew in their seats.
    fn at_work() -> Run {
        let mut run = started(&ship());
        run.own.make_ready(run.now);
        run
    }
    fn part(run: &Run, ty: u8) -> PartId {
        run.own.copy.design.parts.iter().find(|p| p.ty == ty).unwrap().id
    }
    fn system(s: &ModShip, kind: u8) -> &ModSystem {
        s.systems.iter().find(|x| x.kind == u32::from(kind) + 1).unwrap_or_else(|| panic!("no system {kind}"))
    }

    #[test]
    fn a_new_ship_is_whole_and_green() {
        let mut run = started(&ship());
        let s = mod_ship(&mut run).unwrap();
        assert_eq!((s.alert, s.structure, s.worst_system, s.fuel, s.aboard), (0, 1.0, 1.0, 1.0, true));
        assert!(s.systems.iter().all(|x| x.left == 1.0));
        assert_eq!(s.fitted, on::POWER_PLANT | on::SHIELDS | on::SENSORS | on::DRIVE);
        // Cold, it has all this and nothing of it is on; and a design without a name has none to tell.
        assert_eq!(s.on & s.fitted, 0);
        assert_eq!(s.has & (has::SHIELDS | has::SENSOR_RANGE | has::CAPACITOR | has::STRUCTURE), has::SHIELDS | has::SENSOR_RANGE | has::CAPACITOR | has::STRUCTURE);
        assert_eq!(s.has & has::NAME == 0, s.name.is_empty());
        // Asked again, the same.
        assert_eq!(mod_ship(&mut run).unwrap(), s);
    }

    #[test]
    fn what_a_ship_has_not_got_is_not_told_as_zero() {
        let d = new_design(DesignType::Spacecraft, None).unwrap();
        let (d, _) = with(&d, "Hull", PartGeometry::Faces { faces: box_faces(&[-2.0, -2.0, -2.0], &[62.0, 32.0, 14.0]) });
        let named = RoomOptions { name: Some("Bridge".into()), ..RoomOptions::default() };
        let d = add_room(&d, Ok(&RoomSpec::Box { min: [0.0; 3], max: [60.0, 30.0, 12.0] }), &named).unwrap().design;
        let s = mod_ship(&mut started(&d)).unwrap();
        assert_eq!((s.fitted, s.source, s.contacts.len()), (0, 0, 0));
        assert_eq!(s.has & (has::SHIELDS | has::SENSOR_RANGE | has::FUEL | has::CAPACITOR), 0);
    }

    #[test]
    fn damage_takes_from_the_system_and_from_the_structure() {
        let mut run = at_work();
        let can = run.own.can.as_mut().unwrap();
        for s in &mut can.hurt.systems {
            s.hurt = match s.id.system {
                sys::SENSOR => s.most,
                sys::POWER_PLANT => s.most / 4,
                _ if is_structural(s.id) => s.most / 2,
                _ => 0,
            };
        }
        hit::carry(&mut run.own.ship, &can.hurt).unwrap();
        let s = mod_ship(&mut run).unwrap();
        assert!(s.structure < 1.0 && s.structure > 0.4 && (system(&s, sys::FUEL).left - 0.5).abs() < 0.01, "{}", s.structure);
        assert_eq!((s.worst_system, system(&s, sys::SENSOR).left, s.alert), (0.0, 0.0, 2));
        let plant = system(&s, sys::POWER_PLANT).left;
        assert!((0.74..0.8).contains(&plant), "{plant}");
        // Its sensors are gone, so it finds nothing.
        assert_eq!((s.on & on::SENSORS, s.fitted & on::SENSORS, s.source, s.contacts.len()), (0, on::SENSORS, 0, 0));
    }

    #[test]
    fn shields_are_shares_of_what_a_side_holds() {
        let mut run = at_work();
        run.own.ship.works.shields = Shields::Up;
        let most = run.own.ship.works.shield_units();
        run.own.ship.works.shield_charge = [most, most / 2.0, 0.0, most, most, most * 2.0];
        let s = mod_ship(&mut run).unwrap();
        assert_eq!((s.shields, s.on & on::SHIELDS), ([1.0, 0.5, 0.0, 1.0, 1.0, 1.0], on::SHIELDS));
    }

    #[test]
    fn the_enemy_is_a_contact_where_it_is_unless_its_cloak_hides_it() {
        let mut run = at_work();
        let d = run.own.copy.design.clone();
        // To starboard.
        run.pick_target(&d, "Other".into(), None, &Place { range_m: 1_000.0, bearing: 90.0 }, Behaves::Attacks).unwrap().unwrap();
        let enemy = |s: &ModShip| s.contacts.iter().find(|c| c.id == 1).cloned();
        let s = mod_ship(&mut run).unwrap();
        let c = enemy(&s).unwrap();
        assert_eq!((s.source, c.stance, c.flags & flags::HIDES, &*c.name), (2, stance::ENEMY, 0, "Other"));
        assert!(c.at[0] > 3_000.0 && c.at[1].abs() < 100.0, "{:?}", c.at);
        assert_eq!(s.contacts[0].id, 1, "the nearest first");
        assert!(s.contacts.iter().any(|c| c.kind == contact::STAR) && s.contacts.windows(2).all(|w| length(&w[0].at) <= length(&w[1].at)));
        let Some(Other::Crewed(e)) = &mut run.other else { panic!("no enemy") };
        e.vessel.ship.works.cloaked = true;
        run.place_target(&Place { range_m: 20_000.0, bearing: 90.0 });
        assert_eq!(enemy(&mod_ship(&mut run).unwrap()), None);
        run.place_target(&Place { range_m: 300.0, bearing: 90.0 });
        let near = enemy(&mod_ship(&mut run).unwrap()).unwrap();
        assert_eq!((&*near.name, &*near.line, near.flags & flags::HIDES), ("Unidentified Contact", "", flags::HIDES));
        // Without sensors there is none, and nobody can say otherwise.
        run.own.ship.turn_sensors(false);
        let s = mod_ship(&mut run).unwrap();
        assert_eq!((s.source, s.contacts.len()), (0, 0));
    }

    #[test]
    fn who_sits_down_is_at_the_station() {
        let mut run = at_work();
        let (chair, sensors) = (part(&run, STATION_COMMAND), part(&run, STATION_SENSOR));
        let at = |s: &ModShip, part: PartId| s.stations.iter().find(|x| x.part == part).map(|x| (x.kind, x.who));
        let s = mod_ship(&mut run).unwrap();
        assert_eq!(s.stations.len(), 3);
        assert_eq!((at(&s, chair), at(&s, sensors), s.source), (Some((station::COMMAND, who::CREW)), Some((station::SENSORS, who::CREW)), 2));
        // The seat's own reach is asked, so they stand before it.
        let before = run.own.crew.places.station(sensors).unwrap().at;
        run.you.body.at = before;
        sit(&mut run, sensors).unwrap();
        let s = mod_ship(&mut run).unwrap();
        assert_eq!((at(&s, sensors), at(&s, chair), s.source), (Some((station::SENSORS, who::THIS_PLAYER)), Some((station::COMMAND, who::CREW)), 1));
        stand(&mut run).unwrap();
        assert_eq!(at(&mod_ship(&mut run).unwrap(), sensors), Some((station::SENSORS, who::NOBODY)));
    }

    #[test]
    fn a_system_sits_at_its_part_and_the_hull_nowhere() {
        let mut run = at_work();
        let s = mod_ship(&mut run).unwrap();
        let panel = middle(run.own.copy.design.parts.held(part(&run, PANEL_POWER_PLANT)).unwrap()).unwrap();
        assert_eq!(system(&s, sys::POWER_PLANT).at, Some(panel));
        assert!(distance(&panel, &[40.0, 8.0, 3.0]) < 2.0, "{panel:?}");
        // No panel, no place: its station is a console, and no sensor.
        assert_eq!((system(&s, sys::FUEL).at, system(&s, sys::SENSOR).at), (None, None));
        let chair = part(&run, STATION_COMMAND);
        let console = s.systems.iter().find(|x| x.part == Some(chair)).unwrap();
        assert_eq!((console.kind, console.at), (u32::from(sys::COMMAND_AND_CONTROL) + 1, s.stations.iter().find(|x| x.part == chair).map(|x| x.at)));
    }

    #[test]
    fn each_bay_sits_at_the_panel_tied_to_it() {
        let d = new_design(DesignType::Spacecraft, None).unwrap();
        let facing = |x: f64| PartGeometry::AtFacing { at: [x, 0.0, 3.0], facing: [-1.0, 0.0, 0.0], size: None, up: None };
        let (d, first) = with(&d, "StationFireControl", facing(0.0));
        let (d, second) = with(&d, "StationFireControl", facing(10.0));
        let (d, loose) = with(&d, "PanelWeapon", facing(20.0));
        let (d, tied) = with(&d, "PanelWeapon", facing(30.0));
        let tie = [("assoc_part".to_owned(), SettingValue::Num(f64::from(second.0)))].into_iter().collect();
        let d = set_part_settings(&d, tied, &tie).unwrap().0;
        let parts = Places::of(&d);
        let at = |system: u8, which: PartId| place_of(&parts.systems, SysId { system, which }).map(|at| at[0].round());
        assert!(first < second && loose < tied);
        assert_eq!((at(sys::WEAPON, second), at(sys::WEAPON, first), at(sys::COMMAND_AND_CONTROL, second)), (Some(30.0), Some(20.0), Some(10.0)));
        assert_eq!((at(sys::FTL_DRIVE, first), at(sys::HULL, PartId(0))), (None, None));
    }

    #[test]
    fn the_hulls_triangles_look_out() {
        let run = started(&ship());
        let xyz = mod_hull(&run).unwrap();
        // One hull part, a box from -2 to 62, 32 and 14.
        assert_eq!(xyz.len(), 12 * 9);
        let six: f64 = xyz.as_chunks::<9>().0.iter().map(|t| {
            let [a, b, c] = [0, 3, 6].map(|k| [t[k], t[k + 1], t[k + 2]].map(f64::from));
            crate::vec3::dot(&a, &crate::vec3::cross(&b, &c))
        }).sum();
        assert_eq!(six / 6.0, 64.0 * 34.0 * 16.0);
    }

    #[test]
    fn target_and_weapons_are_gated_to_aboard_and_seated() {
        let mut run = at_work();
        let d = run.own.copy.design.clone();
        run.pick_target(&d, "Other".into(), None, &Place { range_m: 1_000.0, bearing: 90.0 }, Behaves::Attacks).unwrap().unwrap();

        // Aboard but unseated: no target or weapons bits, shield avg stays -1.
        let unseated = mod_ship(&mut run).unwrap();
        assert_eq!(unseated.has & (has::TARGET | has::TARGET_HAS_SHIELD | has::WEAPONS), 0);
        assert_eq!(unseated.target_shield_avg, -1.0);
        assert_eq!((unseated.target_id, unseated.bays_total, unseated.turrets_total), (0, 0, 0));

        // Seated aboard: target and weapons bits are exposed.
        let sensors = part(&run, STATION_SENSOR);
        run.you.body.at = run.own.crew.places.station(sensors).unwrap().at;
        sit(&mut run, sensors).unwrap();
        let seated = mod_ship(&mut run).unwrap();
        assert_ne!(seated.has & has::TARGET, 0);
        assert_ne!(seated.has & has::WEAPONS, 0);
        assert_eq!(seated.target_id, 1);
        assert_eq!(seated.target_stance, stance::ENEMY);
        assert_eq!(seated.has & has::TARGET_HAS_SHIELD == 0, seated.target_shield_avg == -1.0);

        // Not aboard: gated off even if seat state were ignored.
        stand(&mut run).unwrap();
        run.you.body.parent = In::World;
        let outside = mod_ship(&mut run).unwrap();
        assert_eq!(outside.has & (has::TARGET | has::TARGET_HAS_SHIELD | has::WEAPONS), 0);
        assert_eq!(outside.target_shield_avg, -1.0);
    }

    #[test]
    fn hit_report_converts_to_ship_frame_impact_and_shield_flag() {
        let lies = Lies::at([100.0, 200.0, 300.0]);
        let hit = HitReport {
            who: Who::Own,
            on: On::Side(Side::Front),
            at: Some([101.0, 220.0, 303.0]),
            shield: [50.0, 0.0],
            armor: [0.0, 0.0],
            effects: [None, None],
            damage: [0.0, 0.0],
            crits: 0,
            went: vec![],
            side_down: false,
            stunned_ms: None,
            set_fire: false,
            set_acid: false,
            ended: None,
        };
        let m = mod_hit_of(&hit, &lies, 100.0, 500.0);
        assert_eq!(m.flags, hit_flags::HAS_AT | hit_flags::SHIELD);
        assert_eq!(m.at, Some([1.0, 20.0, 3.0]));
        assert!(m.shield);
        assert!((m.severity - 0.5).abs() < 1e-6);
    }

    #[test]
    fn hidden_sys_marker_part_overrides_companion_and_auto_inferred_coords() {
        use crate::build::new_part::NewPartOptions;
        use crate::companion::{Companion, Rec, Text};
        use crate::format::parts::PartHeader;
        use crate::model::commands::add_part;

        let base = ship();
        // Add a hidden 0.25 ft Mesh tagged #osm1-x-sys-power at [12, 22, 6].
        let marker_center = [12.0, 22.0, 6.0];
        let half = 0.125;
        let min = [marker_center[0] - half, marker_center[1] - half, marker_center[2] - half];
        let max = [marker_center[0] + half, marker_center[1] + half, marker_center[2] + half];
        let opts = NewPartOptions { group: Some("#osm1-x-sys-power".to_owned()), ..NewPartOptions::default() };
        let raw = new_part(&base, &TypeOrName::Name("Mesh".into()), &PartGeometry::Faces { faces: box_faces(&min, &max) }, None, &opts).unwrap();
        let marker = Arc::new(raw.with_header(PartHeader { bits: raw.header.bits | BIT_HIDE, ..raw.header.clone() }));
        let (d, _) = add_part(&base, &marker).unwrap();

        // Companion specifies both `power` (must lose to hidden part) and `fuel` (must win as fallback).
        let mut cm: Rec<Vec3> = Rec::new();
        cm.insert(Text::from("power"), [99.0, 99.0, 99.0]);
        cm.insert(Text::from("fuel"), [15.0, 5.0, 2.0]);
        let comp = Companion { system_markers: Some(Arc::new(cm)), ..Companion::default() };

        let places = Places::of_with_companion(&d, Some(&comp));
        assert_eq!(place_of_with_markers(&places.systems, &places.markers, SysId { system: sys::POWER_PLANT, which: PartId(0) }), Some(marker_center));
        assert_eq!(place_of_with_markers(&places.systems, &places.markers, SysId { system: sys::FUEL, which: PartId(0) }), Some([15.0, 5.0, 2.0]));

        // Live mod_ship reads the hidden marker part directly from the design.
        let mut run = started(&d);
        let s = mod_ship(&mut run).unwrap();
        assert_eq!(system(&s, sys::POWER_PLANT).at, Some(marker_center));
    }
}
