// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! What works aboard: the ship's systems and how they are linked, its power, drives, shields, sensors and lights, and how its pilot has the controls (DaVessel, DaSc). The panels, the crew at work and
//! the ship's second all read this one record, and change it by its own methods alone. `Ship.power` keeps what stage 1 had: the capacitor, the plant's switch, and whether the ship is new.

use super::given::Ms;
use super::around::ON_GROUND_FT;
use super::outside::Outside;
use super::ship::Ship;
use crate::checks::calc::{calculate, maneuver_power_rate, power_rate, solar_array_output};
use crate::checks::combat::equipment_volume_hits;
use crate::checks::data::{
    cid, is_warp_ftl_drive_module, is_wormhole_ftl_drive_module, max_capacitor_ftl_setting, power_needed_to_engage_ftl_drive, quality_boost_f, sc_module_system, sys, CUBIC_FEET_PER_CUBIC_METER,
    MAX_HULL_VOLUME, U_DAYS_PER_REAL_DAY,
};
use crate::checks::report::{group_name_of, live, ShipReport, SysVol};
use crate::checks::turret_fire::Pose as Aim;
use crate::companion::{IdMap, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{DOOR, OLD_PLAN, ROOM_VOID, STATUS_LIFE_SUPPORT};
use crate::format::parts::PartId;
use crate::geometry::state::DOOR_OPEN;
use crate::geometry::voids::tie_of;
use crate::model::mat4::{identity, Mat4};
use crate::preview::crew::dice::Dice;
use crate::render::game_screens::Alert;
use crate::vec3::{length, Vec3};
use std::sync::Arc;

/// Which system: one of `checks::data::sys`, and the part for those a ship can have several of (AuSysId; 0 for the others).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct SysId {
    pub system: u8,
    pub which: PartId,
}

/// AuShipSystem (OpenShoresMain@063e763 src/lib/atom/systems/aushipsystem.h:20-235).
#[derive(Clone, PartialEq, Debug)]
pub struct System {
    pub id: SysId,
    pub module: u16,
    pub quality: u8,
    /// SystemHits of the design (auscreport.cpp:5740-5818): what it has whole. Damage is a share of these.
    pub hits: u32,
    /// Those left. **A whole system has not always as many as `health_max`,** as volumes are rounded down here and up there: a drive one less, a life support with cryo berths more.
    pub health: u32,
    /// Its units: the most power it takes and gives.
    pub health_max: u32,
    /// The place in `Works::systems` of the one its power goes to; itself at the start, None once disconnected.
    pub feeds: Option<usize>,
    pub overclocked: bool,
    /// GetPowerConsumptionCurrent: what its suppliers bring it, `health_max` at most. **This, and not `health`, is what a system works with.**
    pub takes: u32,
}

impl System {
    /// GetPowerSupplyCurrent (aushipsystem.h:108-124).
    pub fn gives(&self) -> u32 {
        if self.overclocked { self.health.saturating_mul(2).min(self.health_max) } else { self.health }
    }
}

/// A value that drifts so that the engineer has something to do, and for how many more seconds it stays.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Skew {
    pub at: i8,
    pub lasts: u8,
}

/// GRAVITY_DRIVE_STATE (davessel.h:73-79).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Drive {
    #[default]
    Off,
    On,
    Hold,
}

/// SHIELD_STATE (davessel.h:91-97).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Shields {
    #[default]
    Off,
    Up,
    Down,
}

/// SHIELD, the order of `Works::shield_charge` (davessel.h:99-107).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Front,
    Back,
    Left,
    Right,
    Top,
    Bottom,
}

/// FTL_DRIVE_STATE (OpenShoresMain@063e763 src/lib/util/audef.h:333-340).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum FtlPower {
    #[default]
    Off,
    Warming,
    On,
}

/// AuFTLDriveState.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Ftl {
    pub power: FtlPower,
    /// FTL_COMMIT, 0 to 63: one more a second while the drive is engaged or warms up (audef.h:309-331; `ftl` below).
    pub commit: u8,
    /// A wormhole drive's polarity (0 +, 1 -, 2 neutral), or the warp factor, 0 to 9.
    pub setting: u8,
}

/// FTL_COMMIT's steps.
pub mod ftl {
    pub const DORMANT: u8 = 0;
    pub const PRECHARGE_1: u8 = 1;
    pub const CHARGED_BEGIN: u8 = 7;
    pub const WARMED: u8 = 30;
    pub const CHARGED_END: u8 = 56;
    pub const DISCHARGE_1: u8 = 57;
    pub const DISCHARGED: u8 = 63;
}

/// The ship's own lights outside, by their switches at the helm. Whether they show hangs on power as well.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct OuterLights {
    pub head: bool,
    pub navigation: bool,
    pub beacons: bool,
    pub strobes: bool,
}

// ------------------------------------------------------------------ the flight's block (FLIGHT.md): the controls and the motion

/// Who has the helm, which decides how its controls lapse (DecayMoveActions, davessel.cpp:17311-17428).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Pilot {
    /// What was held lapses.
    #[default]
    Nobody,
    /// The same, 20 ms after a key was last heard.
    User,
    /// One of the crew, by their place in `Crew::people`. **Nothing of theirs lapses** while they have the helm.
    Crew(usize),
}

/// What the pilot has set (m_ControlLock's group, davessel.h:211-250). It outlasts the pilot. The user's hands come in by `helm::hear`, a crew member's wishes by `helm::obey`, and nothing else writes it but the helm's
/// panel (throttle) and `helm::lapse`.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Controls {
    pub pilot: Pilot,
    /// -10 to 10.
    pub throttle: i8,
    /// The momentary ones, -10 to 10 as well: sideways (right is positive), lengthwise, up. Lengthwise stands in for the throttle while it isn't 0 (ThrustLongitudinal, davessel.h:4743-4749).
    pub thrust: [i8; 3],
    /// ACT_TurnMask as the way of each turn, -1, 0 or 1, about x (up is positive), y (right wing down is positive) and z (left is positive).
    pub turns: [i8; 3],
    /// m_byRotSpeedX, Y and Z: how hard, 0 to 255, in hundredths of a radian a second. A held key's grows from 0 to 100 in its first 500 ms (OpenShoresMain@063e763 src/lib/atom/controls/dicontrolinput.cpp:295-309); the stick's is its length.
    pub turn_speeds: [u8; 3],
    /// Since when each turn's key has been down without a break, for that: pitch up, pitch down, turn left, turn right, roll left, roll right.
    pub turning_since: [Option<Ms>; 6],
    /// m_Pitch, m_Roll and m_Yaw, about the same axes: how far a crew pilot still wants the ship to turn, radians. Each tick takes off what it turned. A held turn wipes it.
    pub to_turn: [f32; 3],
    /// When they last said so (RollPitchYawTime).
    pub to_turn_heard: Option<Ms>,
    /// ACT_Brake (lengthwise), and ACT_BrakeLateral with ACT_BrakeVertical, which are always set together.
    pub brakes: bool,
    pub brakes_across: bool,
    /// When each was last heard (m_tmLastPitchControl, RollControl, TurnControl): a turn stops when its key hasn't been seen for a while.
    pub turned: [Ms; 3],
    pub thrust_heard: [Ms; 3],
    pub throttle_heard: Ms,
    pub brakes_heard: Ms,
    pub brakes_across_heard: Ms,
    /// m_FlightStick: the mouse as a stick, x to the right and y down, 100 long at most (`helm::Steer::stick`).
    pub stick: [f64; 2],
}

/// How the ship lies and goes. **Everything else in Preview is in the ship's frame;** this is where that frame is in the world's (world.rs). Only `flight::tick` and `Run::ship_went` change place and attitude.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Motion {
    /// Of the ship's origin in the world's frame, ft.
    pub place: Vec3,
    /// From the ship's frame to the world's, a turn alone: the identity at the start and in each new setting.
    pub attitude: Mat4,
    /// ft/s **in the ship's frame**, so it turns with the ship, as in the game. A rocket's and a dead drive's keep their way in the world instead: whoever turns the ship turns this back (davessel.cpp:16541-16560).
    pub speed: Vec3,
    /// AtRest.
    pub at_rest: bool,
    /// When it last moved or turned.
    pub moved: Ms,
    /// Its drive has worked once since it was put here. Until then a ship with nothing under it is held where it is, as nobody could reach its engineer before it is down. Ours.
    pub drive_has_worked: bool,
    /// IsOnGround and IsCGSubmerged, as the last tick left it: the helm's keys ask (`helm::hear`).
    pub on_ground: bool,
    pub submerged: bool,
    /// How hot too great a speed has made the hull, and what it has cost (flight.rs `Strain`).
    pub strain: super::flight::Strain,
}

impl Motion {
    /// A ship that rests at a place of the world, level.
    pub fn resting(place: Vec3) -> Motion {
        Motion { place, ..Motion::default() }
    }
}

impl Default for Motion {
    fn default() -> Motion {
        Motion { place: [0.0; 3], attitude: identity(), speed: [0.0; 3], at_rest: true, moved: 0, drive_has_worked: false, on_ground: false, submerged: false, strain: super::flight::Strain::default() }
    }
}

/// What the design makes possible (AuScDesign's calculated values), worked out at the start and when the ship is tuned (tune.rs).
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Figures {
    pub capacitor_max: f32,
    /// Units a second.
    pub fuel_burn: f32,
    pub fuel_max: f32,
    pub solar: bool,
    /// Units a second from a solar array in full sunlight.
    pub solar_output: f32,
    /// Hits of the power plant; 0 without one.
    pub plant_hits: u32,
    /// EnginesRequireEngineer: a small ship's values don't drift.
    pub needs_engineer: bool,
    /// Units a second from the capacitor.
    pub life_support_power: f32,
    pub drive_power: f32,
    /// A rocket drive takes fuel instead; 0 for the others.
    pub drive_fuel: f64,
    pub rocket: bool,
    pub shield_power: f32,
    /// ShieldUnits as designed, **not rounded up** as the system's own are.
    pub shield_units: f64,
    pub sensor_power: f32,
    pub ftl_power: IdMap<f32>,
    /// MaxCapacitorFTLSetting. **255 for a drive the capacitor can't engage**: the game keeps its -1 in a byte (auscreport.cpp:4571), so such a drive's setting can go up to 255.
    pub ftl_most: IdMap<u8>,
    /// PowerNeededToEngageFTLDrive at setting 0; `Works::power_to_engage` has the others.
    pub ftl_to_engage: IdMap<f32>,
    /// The same before the drive's quality.
    pub ftl_base: f64,
    /// FTLDriveUnitsToEngage, whole: what a drive has to take at least.
    pub ftl_units: f32,
    /// The surface effect of each drive, 1 to 4, that its console sets (ConsoleEffectWhich).
    pub ftl_effect: IdMap<u8>,
    /// Which drive is the warp drive, and which makes wormholes.
    pub warp: Option<PartId>,
    pub wormhole: Option<PartId>,
    /// rad/s, whole, before damage and skew.
    pub turn_rate: f32,
    /// ft/s², forward and up.
    pub acceleration: f32,
    pub acceleration_up: f32,
    /// ft.
    pub sensor_range: f32,
    /// IsSpaceStation: its drive goes off where another ship's goes on hold.
    pub station: bool,
    pub cloaks: bool,
    /// Units a second while cloaked, and how many seconds of it are all the strain it can take (CloakPowerRate, CloakStrainSeconds).
    pub cloak_power: f32,
    pub cloak_lasts: f32,
    /// Pads by transporter.
    pub pads: IdMap<u32>,
    /// The ship's lowest point with the gear down, and with it up (`Run::enter` puts it here); None for a ship with nothing to stand on.
    pub lowest: [Option<f64>; 2],
    /// How far astern the ship reaches, below 0, gear and all; None as above.
    pub hindmost: Option<f64>,
    /// MaxDrag, by the streamlining (OpenShoresMain@063e763 src/lib/data/designs/auscreport.cpp:4359-4370).
    pub max_drag: f32,
    /// RoughHullRadius, ft (:5330-5338).
    pub rough_radius: f64,
    /// LORI_Tail: it lands with y up.
    pub lands_on_tail: bool,
}

/// AuCloakStrain (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/auhullheat.h:52-103).
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Strain {
    level: f32,
    /// When it was last brought up to date.
    at: Option<Ms>,
}

impl Strain {
    /// d_CloakDrainSeconds.
    const DRAINS_S: f32 = 60.0;

    fn since(&self, now: Ms) -> f32 {
        self.at.map_or(0.0, |t| now.saturating_sub(t) as f32 / 1000.0)
    }
    /// `lasts`: from none to full, in seconds. The level then.
    fn update(&mut self, cloaked: bool, lasts: f32, now: Ms) -> f32 {
        let dt = self.since(now).min(5.0);
        self.at = Some(now);
        let by = if cloaked { dt / lasts.max(1.0) } else { -(dt / Self::DRAINS_S) };
        self.level = (self.level + by).clamp(0.0, 1.0);
        self.level
    }
    /// LevelNow, 0 to 1.
    pub fn now(&self, now: Ms) -> f32 {
        let idle = self.since(now);
        if idle > 1.5 { (self.level - idle / Self::DRAINS_S).max(0.0) } else { self.level }
    }
}

/// A weapon or harvester bay as its operator left it (AuBaySetting): fight/bays.rs fires by it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Bay {
    /// 0 to 40; a harvester's is the number of its goods.
    pub power: u8,
    /// The target is this bay's (m_TargetId). **The bay's own,** whichever station picked it, or one of the crew: whoever sits down there finds it picked.
    pub aimed: bool,
}

/// A thing the user had set that the crew set back, for the crew list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Undid {
    Shunt(u8),
    /// It is connected to itself again.
    Link(SysId),
    Overclock(SysId),
    /// Switched off as nobody used it.
    Transporter(PartId),
}

#[derive(Clone, Debug)]
pub struct Works {
    pub of: Figures,
    /// In the order of GatherShipSystems (aushipsystem.cpp:462-552), by part id where the game walks a hash: the power relay's columns are places in it.
    pub systems: Vec<System>,
    /// A bit for each of the eight.
    pub shunts: u8,
    /// Each second's drift of the capacitor: -1, 0, 1.
    pub trend: i8,
    pub fuel: f64,
    pub fuel_quality: u8,
    pub plant_skew: Skew,
    pub acceleration_skew: Skew,
    /// x and y, with one time for both.
    pub turn_skew: [i8; 2],
    pub turn_skew_lasts: u8,
    pub drive: Drive,
    pub ftl: IdMap<Ftl>,
    pub shields: Shields,
    /// By `Side`: 0 to `shield_units`.
    pub shield_charge: [f64; 6],
    pub cloaked: bool,
    /// Until when it can't cloak again.
    pub cloak_cools: Ms,
    pub strain: Strain,
    /// When the cloak last went off: no shields for 5 s, no weapons for 3.
    pub decloaked: Option<Ms>,
    /// Until when the shield panel flashes that the cloak was refused.
    pub cloak_refused: Ms,
    pub sensors_on: bool,
    /// The transporters that are switched on.
    pub transporters_on: Vec<PartId>,
    pub lights: OuterLights,
    /// m_AlertCondition: what the alert screens show. The commander sets it, and damage; **bad air doesn't** (`Ship::alert_of_systems` has that).
    pub alert: Alert,
    pub moored: bool,
    pub controls: Controls,
    pub motion: Motion,
    /// The orders the ship flies by, and what the crew say of them (orders.rs).
    pub mission: super::orders::Mission,
    /// What the crew do unasked. While `fight::ENEMY` is off nobody asks for it.
    pub posture: super::orders::Posture,
    /// None is here until its operator loads it, as in the game, and then at power 40 (OpenShoresMain@063e763 src/lib/atom/core/auschelpers.cpp:396-401).
    pub bays: IdMap<Bay>,
    /// How each turret points; one that isn't here is as drawn. A turret keeps its pose when its gunner leaves.
    pub turrets: IdMap<Aim>,
    /// The target the ship has locked on to, and whether a person did (m_LockedBlip, m_IsHumanLock).
    pub locked: bool,
    pub locked_by_person: bool,
    /// What the crew undid, the latest last, and by whom (the place in `Crew::people`).
    pub undone: Vec<(usize, Undid, Ms)>,
    /// The game's dice for the drifts, apart from the crew's, so that one doesn't change the other.
    pub dice: Dice,
    /// m_DoorRooms: the room each hull door lets the air out of.
    pub door_rooms: IdMap<Text>,
    /// The room whose air each Life Support Status shows, by its name; empty for one tied to none.
    pub air_displays: IdMap<Text>,
    /// What the capacitor held when "Power on" filled it, to be put back when that goes off.
    pub(super) held: Option<f32>,
    /// What a fight did to it, but for the systems' health, which is theirs.
    pub harm: Harm,
}

/// What shots have done to the ship, as `fight::hit::carry` last put it down.
#[derive(Clone, PartialEq, Debug)]
pub struct Harm {
    /// What the damage to the structure, and to the worst of the other systems, calls for.
    pub structure: Alert,
    pub systems: Alert,
    /// A condition that is seen is cause for red (IsAnyConditionVisible).
    pub burns_or_corrodes: bool,
    pub stun: super::fight::hurt::Stun,
    /// All that have no hit point left, those that aren't in `Works::systems` as well: a station's console is one (SYS_CommandAndControl with its part).
    pub wrecked: Vec<SysId>,
}

impl Default for Harm {
    fn default() -> Harm {
        Harm { structure: Alert::Green, systems: Alert::Green, burns_or_corrodes: false, stun: Default::default(), wrecked: vec![] }
    }
}

impl Ship {
    /// A hit has changed what the ship has left (DamageStateChanged, davessel.h:977-988; UpdateSystemsHealth and UpdateSystemsPower, davessel.cpp:7236-7275): each system gives what it still can, by its links, and takes what it is brought.
    /// The capacitor holds as much as before, however damaged. **The alert follows only where the hit changed what the damage calls for** (dasc.cpp:2721, :3037-3040), so that the commander's own stays otherwise; a fire the hit set doesn't
    /// count in it, as it is lit after.
    pub fn harmed(&mut self, left: impl Fn(SysId) -> u32, harm: Harm) {
        let w = &mut self.works;
        let mut changed = false;
        for s in &mut w.systems {
            let health = left(s.id);
            changed |= s.health != health;
            s.health = health;
        }
        w.of.plant_hits = left(SysId { system: sys::POWER_PLANT, which: PartId(0) });
        if changed {
            self.power_anew();
        }
        let before = self.alert_of_all();
        let new = harm.burns_or_corrodes;
        // Mended, it burns no more; otherwise what burned before the hit still does.
        self.works.harm = Harm { burns_or_corrodes: new && self.works.harm.burns_or_corrodes, ..harm };
        let after = self.alert_of_all();
        self.works.harm.burns_or_corrodes = new;
        if after != before {
            self.works.alert = after;
        }
    }
    /// AlertCondition (davessel.cpp:11434-11459).
    fn alert_of_all(&self) -> Alert {
        let h = &self.works.harm;
        if h.burns_or_corrodes { Alert::Red } else { worse(h.structure, self.alert_of_systems()) }
    }
}

fn worse(a: Alert, b: Alert) -> Alert {
    if a as u8 > b as u8 { a } else { b }
}

impl Works {
    /// IsConsoleOperational (davessel.cpp:20814-20817): whether a station or a gun still has a hit point.
    pub fn is_operational(&self, id: SysId) -> bool {
        !self.harm.wrecked.contains(&id)
    }
    /// The same of the station or turret itself, by its part (StationSysId, atom/entities/actors/dacreature.h:256).
    pub fn station_works(&self, station: PartId) -> bool {
        [sys::COMMAND_AND_CONTROL, sys::TURRET].into_iter().all(|system| self.is_operational(SysId { system, which: station }))
    }
}

impl Works {
    /// The systems of a ship made whole, as InitSystems leaves them, everything off: `fuel` full, unmoored, every system on its own power.
    /// `quality`: the design's (`ShipReport::quality`), which also goes for the fuel.
    pub fn cold(copy: &Arc<Design>, report: &ShipReport) -> Result<Works, SohError> {
        if !super::stations::OPEN {
            return Ok(Works::none());
        }
        Ok(gathered(copy, report))
    }

    /// A ship with no systems at all.
    pub fn none() -> Works {
        Works {
            of: Figures::default(),
            systems: vec![],
            shunts: 0,
            trend: 0,
            fuel: 0.0,
            fuel_quality: 1,
            plant_skew: Skew::default(),
            acceleration_skew: Skew::default(),
            turn_skew: [0; 2],
            turn_skew_lasts: 0,
            drive: Drive::Off,
            ftl: IdMap::new(),
            shields: Shields::Off,
            shield_charge: [0.0; 6],
            cloaked: false,
            cloak_cools: 0,
            strain: Strain::default(),
            decloaked: None,
            cloak_refused: 0,
            sensors_on: false,
            transporters_on: vec![],
            lights: OuterLights::default(),
            alert: Alert::Green,
            moored: false,
            controls: Controls::default(),
            motion: Motion::default(),
            mission: Default::default(),
            // As the crew do without a mission here: they fire at any enemy in reach, and their officer doesn't hunt by themselves.
            posture: super::orders::Posture::DefendArea,
            bays: IdMap::new(),
            turrets: IdMap::new(),
            locked: false,
            locked_by_person: false,
            undone: vec![],
            dice: Dice::seeded(2),
            door_rooms: IdMap::new(),
            air_displays: IdMap::new(),
            held: None,
            harm: Harm::default(),
        }
    }

    /// The first system of a kind.
    pub fn system(&self, system: u8) -> Option<&System> {
        self.systems.iter().find(|s| s.id.system == system)
    }
    pub fn system_of(&self, id: SysId) -> Option<&System> {
        self.systems.iter().find(|s| s.id == id)
    }
    /// GetPowerConsumption: 0 for one the ship hasn't got (aushipsystem.cpp:453-460).
    pub fn takes(&self, system: u8) -> u32 {
        self.system(system).map_or(0, |s| s.takes)
    }
    /// ShieldUnitsWorking (davessel.cpp:11719-11724).
    pub fn shield_units(&self) -> f64 {
        f64::from(self.takes(sys::SHIELD))
    }
    /// SensorRange, ft: by what its sensors take (dasc.cpp:10406-10425). It doesn't ask whether they are on.
    pub fn sensor_range(&self) -> f32 {
        self.system(sys::SENSOR).filter(|s| s.hits > 0).map_or(0.0, |s| self.of.sensor_range * (s.takes as f32 / s.hits as f32))
    }
    /// PowerNeededToEngageFTLDrive at a setting; -1 for no such drive.
    pub fn power_to_engage(&self, drive: PartId, setting: u8) -> f32 {
        let d = self.system_of(SysId { system: sys::FTL_DRIVE, which: drive });
        d.map_or(-1.0, |s| to_engage(self.of.ftl_base, s.module, s.quality.into(), setting) as f32)
    }
    /// The capacitor's level in percent, rounded up, as the panels have it (davessel.cpp:8828-8843).
    pub fn percent_of_capacitor(&self, level: f32) -> u8 {
        if self.of.capacitor_max > 0.0 { (level * 100.0 / self.of.capacitor_max).ceil() as u8 } else { 0 }
    }
    /// The same of the fuel (:8819-8826).
    pub fn percent_of_fuel(&self) -> u8 {
        if self.of.fuel_max > 0.0 { (self.fuel * 100.0 / f64::from(self.of.fuel_max)).ceil() as u8 } else { 0 }
    }
}

/// The systems of a ship, whole (GatherShipSystems, OpenShoresMain@063e763 src/lib/atom/systems/aushipsystem.cpp:462-552).
/// Two consoles with the same module are two systems but for sensors and shields, of which a ship has one, whichever stations it has.
///
/// `add` has a system's hits and then its units: InitSystems ends with UpdateSystemsHealth and UpdateSystemsPower (dasc.cpp:13428-13429, davessel.cpp:7236-7275), which put the hits in place of the units.
pub(super) fn systems_of(r: &ShipReport) -> Vec<System> {
    let quality = quality_of(r);
    let mut systems: Vec<System> = vec![];
    let mut add = |system: u8, which: PartId, module: u16, hits: u32, units: u32| {
        let place = systems.len();
        systems.push(System {
            id: SysId { system, which },
            module,
            quality,
            hits,
            health: hits,
            health_max: units,
            feeds: Some(place),
            overclocked: false,
            takes: hits.min(units),
        });
    };
    // (int)ceilf(LifeSupportUnits()) and the like: a float before it is rounded up.
    let units = |s: &SysVol| ((s.volume * CUBIC_FEET_PER_CUBIC_METER / 256.0) as f32).ceil() as u32;
    let hits = |s: &SysVol| equipment_volume_hits(s.volume) as u32;
    let one = PartId(0);
    if r.life_support.volume > 0.0 {
        // The cryo berths' hits are its own (LifeSupportHits, auscreport.cpp:3966-3969).
        let all = hits(&r.life_support) + equipment_volume_hits(r.cryo_berth_volume) as u32;
        add(sys::LIFE_SUPPORT, one, r.life_support.module, all, units(&r.life_support));
    }
    if r.maneuver_drive.volume > 0.0 {
        add(sys::MANEUVER_DRIVE, one, r.maneuver_drive.module, hits(&r.maneuver_drive), units(&r.maneuver_drive));
    }
    r.ftl_drives.iter().for_each(|(id, s)| add(sys::FTL_DRIVE, *id, s.module, hits(s), hits(s)));
    for (system, s) in [(sys::SENSOR, &r.sensor), (sys::SHIELD, &r.shield)] {
        if s.module != cid::INVALID && s.volume > 0.0 {
            add(system, one, s.module, hits(s), units(s));
        }
    }
    r.crew_stations.iter().filter(|(_, s)| sc_module_system(s.module) == sys::SURGERY_UNIT).for_each(|(id, s)| add(sys::SURGERY_UNIT, *id, s.module, 1, 1));
    r.transporters.iter().for_each(|(id, t)| add(sys::TRANSPORTER, *id, t.module, t.pads as u32, t.pads as u32));
    r.bays.iter().for_each(|(id, s)| add(sys::WEAPON, *id, s.module, hits(s), hits(s)));
    r.turrets.iter().for_each(|(id, t)| add(sys::TURRET, *id, t.module, 1, 1));
    r.vehicle_landing_systems.iter().for_each(|id| add(sys::VEHICLE_LANDING, *id, cid::ELECTRONIC_PART, 3, 1));
    r.vehicle_launchers.iter().for_each(|id| add(sys::VEHICLE_LAUNCH, *id, cid::MECHANICAL_PART, 4, 1));
    systems
}

/// A quint8 that is never 0.
fn quality_of(r: &ShipReport) -> u8 {
    r.quality.clamp(1.0, 255.0) as u8
}

fn gathered(copy: &Arc<Design>, r: &ShipReport) -> Works {
    let of = figures(r);
    Works {
        systems: systems_of(r),
        fuel: of.fuel_max.into(),
        fuel_quality: quality_of(r),
        ftl: r.ftl_drives.keys().map(|id| (*id, Ftl::default())).collect(),
        door_rooms: door_rooms(copy),
        air_displays: r.status_displays.iter().filter(|(_, s)| s.ty == STATUS_LIFE_SUPPORT).map(|(id, s)| (*id, s.room_name.as_str().into())).collect(),
        of,
        ..Works::none()
    }
}

/// What its design makes possible. `lowest` and `hindmost` go by its shape, and `Vessel::cold` puts them in.
pub(super) fn figures(r: &ShipReport) -> Figures {
    let c = calculate(r);
    let first = |takes: fn(u16) -> bool| r.ftl_drives.iter().find(|(_, s)| takes(s.module)).map(|(id, _)| *id);
    let base = power_needed_to_engage_ftl_drive(c.ftl_drive_units_to_engage);
    // HullVolume is a quint32.
    let hull = f64::from(r.hull_volume as u32);
    let smallness = {
        let (small, largest) = (500_f64.log10(), MAX_HULL_VOLUME.log10());
        ((hull.max(1.0).log10() - small) / (largest - small)).clamp(0.0, 1.0)
    };
    let rocket = r.maneuver_drive.module == cid::ROCKET_DRIVE_MODULE;
    let effect = |id: &PartId| r.crew_stations.get(id).map_or(0.0, |s| s.effect);
    Figures {
        capacitor_max: c.capacitor_max as f32,
        fuel_burn: c.fuel_burn_rate as f32,
        fuel_max: c.fuel_capacity as f32,
        solar: r.power_plant.module == cid::SOLAR_ARRAY_MODULE,
        solar_output: solar_array_output(c.fuel_burn_rate, r.power_plant.quality, 1.0) as f32,
        plant_hits: equipment_volume_hits(r.power_plant.volume) as u32,
        needs_engineer: r.power_plant.volume + r.maneuver_drive.volume > 100.0,
        life_support_power: power_rate(&r.life_support) as f32,
        drive_power: maneuver_power_rate(r) as f32,
        drive_fuel: c.maneuver_fuel_rate,
        rocket,
        shield_power: power_rate(&r.shield) as f32,
        shield_units: r.shield.volume * CUBIC_FEET_PER_CUBIC_METER / 256.0,
        station: r.structure == 4.0,
        sensor_power: power_rate(&r.sensor) as f32,
        ftl_power: r.ftl_drives.iter().map(|(id, s)| (*id, power_rate(s) as f32)).collect(),
        // -1 becomes 255 (`Figures::ftl_most`).
        ftl_most: r.ftl_drives.iter().map(|(id, s)| (*id, max_capacitor_ftl_setting(s.module, s.quality, c.ftl_drive_units_to_engage, c.capacitor_max) as i32 as u8)).collect(),
        ftl_to_engage: r.ftl_drives.iter().map(|(id, s)| (*id, to_engage(base, s.module, s.quality, 0) as f32)).collect(),
        ftl_base: base,
        ftl_units: ((c.ftl_drive_units_to_engage / 256.0) as f32).floor(),
        ftl_effect: r.ftl_drives.keys().map(|id| (*id, effect(id))).filter(|(_, e)| (0.0..4.0).contains(e)).map(|(id, e)| (id, e as u8 + 1)).collect(),
        warp: first(is_warp_ftl_drive_module),
        wormhole: first(is_wormhole_ftl_drive_module),
        turn_rate: c.turn_rate as f32,
        acceleration: c.acceleration as f32,
        acceleration_up: c.acceleration_vert as f32,
        sensor_range: c.sensor_range as f32,
        cloaks: r.shield.volume > 0.0 && r.shield.module == cid::CLOAKING_SHIELD_MODULE,
        cloak_power: (hull * CUBIC_FEET_PER_CUBIC_METER / 256.0 * U_DAYS_PER_REAL_DAY / (24.0 * 3600.0) * 12.0) as f32,
        cloak_lasts: (300.0 - 240.0 * smallness) as f32,
        pads: r.transporters.iter().map(|(id, t)| (*id, t.pads as u32)).collect(),
        lowest: [None; 2],
        hindmost: None,
        max_drag: super::flight::max_drag(r),
        rough_radius: r.hull_extents.as_ref().map_or(0.0, |b| length(&b.min).max(length(&b.max))),
        lands_on_tail: r.landing_orient == Some(1.0),
    }
}

/// AuScReport::PowerNeededToEngageFTLDrive (OpenShoresMain@063e763 src/lib/data/designs/auscreport.cpp:4605-4635): -1 for a module that is no drive's.
fn to_engage(base: f64, module: u16, quality: f64, setting: u8) -> f64 {
    let boost = quality_boost_f(quality);
    if is_wormhole_ftl_drive_module(module) {
        base / boost
    } else if is_warp_ftl_drive_module(module) {
        base * (f64::from(setting) * 2.0 + 1.0) / boost
    } else {
        -1.0
    }
}

/// The cache of BalanceRoomAirPressures (dasc.cpp:16747-16787): a hull door's room is the first room void tied to its Open state, or, in a design with an old plan, the door's own group.
/// Which is first the game leaves to a hash; here it is the lowest id.
fn door_rooms(copy: &Arc<Design>) -> IdMap<Text> {
    if live(copy).any(|p| p.ty == OLD_PLAN) {
        return live(copy).filter(|p| p.ty == DOOR).filter_map(|p| Some((p.id, group_name_of(p)?))).map(|(id, n)| (id, Text::from_units(&n))).collect();
    }
    let mut out = IdMap::new();
    let mut voids: Vec<_> = live(copy).filter(|p| p.ty == ROOM_VOID && tie_of(p).1 == DOOR_OPEN).collect();
    voids.sort_by_key(|p| p.id);
    for p in voids {
        out.entry(tie_of(p).0).or_insert_with(|| group_name_of(p).map_or_else(|| "".into(), |n| Text::from_units(&n)));
    }
    out
}

// ------------------------------------------------------------------ what works

/// The questions the game asks of a system before it uses it: on, with power in the capacitor, and not cut off or shot to pieces.
impl Ship {
    /// The height of its lowest point in its own frame, as its gear stands.
    pub fn lowest(&self) -> Option<f64> {
        self.works.of.lowest[usize::from(!self.states.gear_down())]
    }
    /// How far down it reaches from its middle there, below 0. One that stands on its tail reaches to its hindmost point, whatever its gear does; before it has stood up it lies on its belly like any other.
    pub fn reaches(&self, outside: &Outside) -> f64 {
        self.on_its_tail(outside).or(self.lowest()).unwrap_or(0.0)
    }
    fn on_its_tail(&self, outside: &Outside) -> Option<f64> {
        let [_, ahead, up] = outside.up;
        self.works.of.hindmost.filter(|_| self.works.of.lands_on_tail && ahead > up.abs())
    }
    /// IsOnGround, for whoever asks but the flight itself, which has `flight::Stands`: under 3 inches over the ground, by the lowest point.
    ///
    /// **One at rest is still on it after its gear went up,** though it hangs: the gear's switch has nothing asked anew in the game (dasc.cpp:16515-16524), so the crew don't take it for one in the air.
    pub fn on_ground(&self, outside: &Outside) -> bool {
        let Some(ground) = outside.ground_z else { return false };
        let on = |lowest: f64| lowest - ground < ON_GROUND_FT;
        let gear_went = || self.on_its_tail(outside).is_none() && self.works.of.lowest.into_iter().any(|l| on(l.unwrap_or(0.0)));
        on(self.reaches(outside)) || (self.works.motion.at_rest && gear_went())
    }
    fn powered(&self) -> bool {
        self.power.capacitor > 0.0
    }
    /// PowerPlantWorking (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.h:3497-3521). A shunt gets a wrecked one working, and one that isn't there.
    pub fn plant_works(&self) -> bool {
        let w = &self.works;
        self.power.plant_on && (w.fuel > 0.0 || w.of.solar) && (w.shunts != 0 || w.of.plant_hits > 0)
    }
    /// GravityDriveWorking (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:14905-14928): on or on hold.
    pub fn drive_works(&self) -> bool {
        let w = &self.works;
        w.drive != Drive::Off && self.powered() && !(w.of.rocket && w.fuel <= 0.0) && w.takes(sys::MANEUVER_DRIVE) > 0
    }
    /// SensorsWorking (davessel.h:3920-3940).
    pub fn sensors_work(&self) -> bool {
        self.works.sensors_on && self.powered() && self.works.takes(sys::SENSOR) > 0
    }
    /// CloakShieldsBlocked (davessel.h:1674-1679): cloaked, or not 5 s since.
    pub fn cloak_blocks_shields(&self, now: Ms) -> bool {
        self.works.cloaked || self.works.decloaked.is_some_and(|t| now.saturating_sub(t) < 5_000)
    }
    /// ShieldsWorkingAndOn (davessel.cpp:20022-20044): up or down, but not off.
    pub fn shields_on(&self, now: Ms) -> bool {
        self.works.shields != Shields::Off && !self.cloak_blocks_shields(now) && self.powered() && self.works.takes(sys::SHIELD) > 0
    }
    /// ShieldsWorkingAndUp (:20046-20068).
    pub fn shields_up(&self, now: Ms) -> bool {
        self.works.shields == Shields::Up && self.shields_on(now)
    }
    /// FTLDriveWorking (davessel.h:1338-1354).
    pub fn ftl_works(&self, drive: PartId) -> bool {
        self.works.ftl.get(&drive).is_some_and(|f| f.power == FtlPower::On) && self.powered() && self.ftl_takes(drive) > 0
    }
    /// IsFTLDriveHot (dasc.cpp:7262-7277).
    pub fn ftl_hot(&self, drive: PartId) -> bool {
        self.works.ftl.get(&drive).is_some_and(|f| f.power == FtlPower::On && (ftl::CHARGED_BEGIN..=ftl::CHARGED_END).contains(&f.commit))
    }
    /// CanEngageFTLNow (davessel.cpp:17560-17586); false for a drive there isn't.
    pub fn can_engage(&self, drive: PartId, now: Ms) -> bool {
        !self.works.harm.stun.is_on(now) && self.works.ftl.get(&drive).is_some_and(|f| f.commit == ftl::DORMANT) && self.has_units_and_power(drive)
    }
    /// CanReengageFTLNow (:17588-17609).
    fn can_reengage(&self, drive: PartId) -> bool {
        self.ftl_hot(drive) && self.has_units_and_power(drive)
    }
    fn has_units_and_power(&self, drive: PartId) -> bool {
        let setting = self.works.ftl.get(&drive).map_or(0, |f| f.setting);
        self.ftl_works(drive) && self.ftl_has_units(drive) && self.power.capacitor >= self.works.power_to_engage(drive, setting)
    }
    /// IsAnyFTLDriveHot.
    pub fn any_ftl_hot(&self) -> bool {
        self.works.ftl.keys().any(|id| self.ftl_hot(*id))
    }
    /// Whether the drive is large enough for the ship, with what is left of it (FTLDriveUnitsToEngage).
    pub fn ftl_has_units(&self, drive: PartId) -> bool {
        self.ftl_takes(drive) as f32 >= self.works.of.ftl_units
    }
    /// CanEngageFTLAt0 (davessel.cpp:17534-17558), and MaxCapacitorWarpFactor (dasc.cpp:8298-8307): the most the charge allows now, from 0 for warp 1; None while it can't be engaged at all.
    pub fn warp_ready(&self, drive: PartId) -> Option<u8> {
        let need = self.works.power_to_engage(drive, 0);
        let (level, most) = (self.power.capacitor, *self.works.of.ftl_most.get(&drive)?);
        let dormant = self.works.ftl.get(&drive).is_some_and(|f| f.commit == ftl::DORMANT);
        if !(dormant && self.ftl_works(drive) && self.ftl_has_units(drive) && need > 0.0 && level > need && most < u8::MAX) {
            return None;
        }
        Some((((f64::from(level) / f64::from(need) - 1.0) / 2.0) as u8).min(most))
    }
    fn ftl_takes(&self, drive: PartId) -> u32 {
        self.works.system_of(SysId { system: sys::FTL_DRIVE, which: drive }).map_or(0, |s| s.takes)
    }
    /// AlertConditionOfSystems (davessel.cpp:11494-11514): red once no room has air to breathe (IsInsideAirBreathable, dasc.cpp:7336-7350), else by the worst damaged system.
    pub fn alert_of_systems(&self) -> Alert {
        if self.air.values().any(|p| (30..=170).contains(p)) { self.works.harm.systems } else { Alert::Red }
    }
}

// ------------------------------------------------------------------ the ship's second

/// The ship's second after its doors and before its lifts: CycleCapacitor (dasc.cpp:4172-4452), CycleCloak (davessel.cpp:20339-20366), then CycleFTLDrive (dasc.cpp:4454-4551), in the order of
/// davessel.cpp:15076-15096. A new ship has one once its plant is on, and its FTL drives none.
pub fn second(ship: &mut Ship, outside: &Outside, now: Ms) -> Result<(), SohError> {
    // "Power on" is a capacitor that is always full. What it held before comes back when that goes off.
    let assumed = ship.power.assumed;
    if assumed {
        ship.works.held.get_or_insert(ship.power.capacitor);
        ship.power.capacitor = ship.works.of.capacitor_max;
    } else if let Some(held) = ship.works.held.take() {
        ship.power.capacitor = held;
    }
    if !ship.power.is_new || ship.power.plant_on {
        cycle_capacitor(ship, outside, now)?;
        cycle_cloak(ship, outside, now);
        if !ship.power.is_new {
            cycle_ftl(ship, now);
        }
    }
    if assumed {
        ship.power.capacitor = ship.works.of.capacitor_max;
        ship.works.trend = 0;
    }
    Ok(())
}

/// Takes up to `wanted` from what is left.
fn draw(level: &mut f32, wanted: f32) {
    *level -= wanted.min(*level);
}

/// CycleCapacitor. Fuel into power, life support and the air of the rooms, idling FTL drives, the maneuver drive, shields, sensors: who comes later may find nothing left.
///
/// **What works is asked of the level the second began with,** as the game puts the new one down at the end alone: in the first second of a cold ship only life support draws on what the plant has
/// just made. All in floats, but fuel and shields, which are doubles.
fn cycle_capacitor(ship: &mut Ship, outside: &Outside, now: Ms) -> Result<(), SohError> {
    let max = ship.works.of.capacitor_max;
    let began = ship.power.capacitor;
    let mut level = began.min(max);
    // Good fuel gives more.
    let efficiency = quality_boost_f(ship.works.fuel_quality.into()) as f32;

    if ship.plant_works() && ship.works.of.solar {
        let hot = ship.works.ftl.keys().any(|id| ship.ftl_hot(*id));
        // SolarArraySunlight (dasc.cpp:4120-4170): full at the middle of a star's habitable zone. The game asks once a minute, here it is so at once.
        let made = if outside.sunlit && !hot { ship.works.of.solar_output } else { 0.0 };
        let made = if level + made > max { max - level } else { made };
        if made > 0.0 {
            level += made;
        }
    } else if ship.plant_works() {
        let w = &mut ship.works;
        const POWER_PER_FUEL: f32 = crate::checks::data::POWER_PER_FUEL as f32;
        let mut output = w.of.fuel_burn;
        let mut burn = output / efficiency;
        let fuel = w.fuel as f32;
        if burn > fuel {
            burn = fuel;
            output = burn * efficiency;
        }
        let mut power = output * POWER_PER_FUEL;
        if level + power > max {
            power = max - level;
            output = power / POWER_PER_FUEL;
            burn = output / efficiency;
        }
        w.fuel = if w.fuel > f64::from(burn) { w.fuel - f64::from(burn) } else { 0.0 };
        // Off by 16 it makes a quarter less, and burns as much.
        level += power * (1.0 - f32::from(w.plant_skew.at.unsigned_abs()) / 64.0);
        if w.plant_skew.lasts == 0 {
            let most = w.wander_most(16, 4);
            w.plant_skew = if w.of.needs_engineer { Skew { at: wander(w.plant_skew.at, most, &mut w.dice), lasts: 0 } } else { Skew { at: 0, lasts: 255 } };
        } else {
            w.plant_skew.lasts -= 1;
        }
    }

    if level > 0.0 && ship.works.takes(sys::LIFE_SUPPORT) > 0 {
        draw(&mut level, ship.works.of.life_support_power);
        balance_air(ship, outside, true)?;
    } else if ship.any_hull_door_open() {
        balance_air(ship, outside, false)?;
    }

    for (id, f) in &ship.works.ftl {
        if level > 0.0 && f.power != FtlPower::Off {
            draw(&mut level, ship.works.of.ftl_power.get(id).copied().unwrap_or(0.0));
        }
    }

    if ship.drive_works() {
        let w = &mut ship.works;
        if w.of.rocket {
            let burn = ((w.of.drive_fuel / f64::from(efficiency)) as f32).min(w.fuel as f32);
            w.fuel = (w.fuel - f64::from(burn)).max(0.0);
        } else {
            let holds = w.drive == Drive::Hold && w.motion.at_rest;
            draw(&mut level, if holds { w.of.drive_power / 10.0 } else { w.of.drive_power });
        }
        if w.acceleration_skew.lasts == 0 {
            let most = w.wander_most(40, 10);
            w.acceleration_skew = if w.of.needs_engineer { Skew { at: wander(w.acceleration_skew.at, most, &mut w.dice), lasts: 0 } } else { Skew { at: 0, lasts: 255 } };
        } else {
            w.acceleration_skew.lasts -= 1;
        }
        if w.turn_skew_lasts != 0 {
            w.turn_skew_lasts -= 1;
        } else if w.of.needs_engineer {
            let most = w.wander_most(28, 7);
            // Both are thrown before either is used.
            let by = [throw(&mut w.dice), throw(&mut w.dice)];
            w.turn_skew = [0, 1].map(|k| wandered(w.turn_skew[k], by[k], most));
        } else {
            w.turn_skew = [0; 2];
            w.turn_skew_lasts = 255;
        }
    } else if !ship.on_ground(outside) && !ship.works.moored && ship.works.motion.at_rest {
        ship.works.set_in_motion(now);
    }
    // A tractor beam that holds something draws here (dasc.cpp:4364-4377): stage 4's.

    if ship.shields_on(now) {
        let up = ship.works.shields == Shields::Up;
        if up {
            draw(&mut level, ship.works.of.shield_power);
        }
        // A stunned ship's don't charge (dasc.cpp:4398).
        if level > 1.0 && !ship.works.harm.stun.is_on(now) {
            // Ten minutes from empty while they are down, a unit a second and side at least; a tenth of that while up.
            let mut charge = (ship.works.shield_units() / 600.0).max(60.0);
            if up {
                charge /= 10.0;
            }
            charge = charge.min(f64::from(level - 1.0));
            if charge > 0.0 {
                level = (f64::from(level) - ship.works.charge_shields(charge as f32)) as f32;
            }
        }
    }

    if ship.sensors_work() {
        draw(&mut level, ship.works.of.sensor_power);
    }

    ship.power.capacitor = level;
    ship.works.trend = if level < began {
        -1
    } else if level > began {
        1
    } else {
        0
    };
    Ok(())
}

/// What a skew wanders by in a second: -2 to 2.
fn throw(dice: &mut Dice) -> i8 {
    dice.roll(1, 5, -3) as i8
}

/// PowerPlantSkewWander and AccelSkewWander (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:19289-19379).
fn wander(at: i8, most: i8, dice: &mut Dice) -> i8 {
    let by = throw(dice);
    wandered(at, by, most)
}

/// Past `most`, where an engineer can put it, it only comes back.
fn wandered(at: i8, by: i8, most: i8) -> i8 {
    if (at > most && by >= 0) || (at < -most && by <= 0) {
        return at;
    }
    // One step in from far outside is not cut to `most`: the game cuts off at the other end alone.
    if at > most {
        (at + by).max(-most)
    } else if at < -most {
        (at + by).min(most)
    } else {
        (at + by).clamp(-most, most)
    }
}

/// ShieldCharge (davessel.h:4222-4263): each side gets its part of what all lack. How much was used. The target of a fight charges by it too (fight/foe.rs).
pub(super) fn charge_sides(sides: &mut [f64; 6], max: f64, power: f32) -> f64 {
    let mut need = 0.0;
    for c in sides.iter_mut() {
        if *c < max {
            need += max - *c;
        } else {
            *c = max;
        }
    }
    if need <= 0.0 {
        return 0.0;
    }
    let take = need.min(power.into());
    for c in sides.iter_mut().filter(|c| **c < max) {
        *c += (max - *c) / need * take;
    }
    take
}

impl Works {
    /// How far a skew wanders by itself: less with better fuel, in whole numbers.
    fn wander_most(&self, most: i32, less: i32) -> i8 {
        (most - less * i32::from(self.fuel_quality) / 255) as i8
    }

    /// SetInMotion (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:8804-8813).
    fn set_in_motion(&mut self, now: Ms) {
        self.motion.at_rest = false;
        self.motion.moved = now;
    }

    /// ForceVector(0) (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:9437-9455): it stands still, and is at rest at once. **However a warp ends, it ends by this.**
    pub(super) fn stop(&mut self, now: Ms) {
        self.motion.speed = [0.0; 3];
        self.motion.at_rest = true;
        self.motion.moved = now;
    }

    /// Ours, for another start: no drive is hot, charging or discharging there. One that was warm stays so.
    pub(super) fn cool_ftl(&mut self) {
        for f in self.ftl.values_mut().filter(|f| f.power == FtlPower::On) {
            f.commit = ftl::DORMANT;
        }
    }

    /// ShieldCharge of this ship.
    fn charge_shields(&mut self, power: f32) -> f64 {
        let max = self.shield_units();
        charge_sides(&mut self.shield_charge, max, power)
    }

    /// Fills `side` by up to `wanted` out of the others, each by its part of what they have.
    fn take_from_others(&mut self, side: Side, wanted: f64) {
        let one = side as usize;
        let theirs: f64 = (0..6).filter(|k| *k != one).map(|k| self.shield_charge[k]).sum();
        if wanted <= 0.0 || theirs <= 0.0 {
            return;
        }
        self.shield_charge[one] += theirs.min(wanted);
        for k in (0..6).filter(|k| *k != one) {
            let c = &mut self.shield_charge[k];
            *c = if theirs <= wanted { 0.0 } else { *c - *c / theirs * wanted };
        }
    }

    /// Moves up to `most` of `side` to the others, each by its part of what they lack; no more than they lack.
    fn give_to_others(&mut self, side: Side, most: f64) {
        let one = side as usize;
        let max = self.shield_units();
        let lacks = |c: f64| if c < max { max - c } else { 0.0 };
        let need: f64 = (0..6).filter(|k| *k != one).map(|k| lacks(self.shield_charge[k])).sum();
        if self.shield_charge[one] <= 0.0 || need <= 0.0 {
            return;
        }
        let take = need.min(most).min(self.shield_charge[one]);
        self.shield_charge[one] -= take;
        for k in (0..6).filter(|k| *k != one) {
            self.shield_charge[k] += lacks(self.shield_charge[k]) / need * take;
        }
    }

    /// RecalculatePowerConsumption (OpenShoresMain@063e763 src/lib/atom/systems/aushipsystem.cpp:658-678).
    fn recalculate(&mut self, consumer: usize) {
        let given = self.systems.iter().filter(|s| s.feeds == Some(consumer)).fold(0_u32, |sum, s| sum.wrapping_add(s.gives()));
        if let Some(c) = self.systems.get_mut(consumer) {
            c.takes = given.min(c.health_max);
        }
    }
}

/// CloakRefusalHere (davessel.cpp:20086-20118), of what Preview has.
fn cloak_allowed(ship: &Ship, outside: &Outside, now: Ms) -> bool {
    let w = &ship.works;
    let hot = [w.of.warp, w.of.wormhole].into_iter().flatten().any(|id| ship.ftl_hot(id));
    !ship.power.is_new && w.of.cloaks && w.takes(sys::SHIELD) > 0 && !ship.on_ground(outside) && !w.moored && !hot && !w.harm.stun.is_on(now)
}

/// CycleCloak (davessel.cpp:20339-20366). Its strain fills in 1 to 5 minutes, the larger the ship the sooner, and drains in one.
fn cycle_cloak(ship: &mut Ship, outside: &Outside, now: Ms) {
    if !ship.works.cloaked {
        ship.works.strain.update(false, 1.0, now);
        return;
    }
    let power = ship.works.of.cloak_power;
    if !cloak_allowed(ship, outside, now) || ship.power.capacitor < power {
        ship.uncloak(now);
        return;
    }
    ship.discharge(power);
    let lasts = ship.works.of.cloak_lasts;
    if ship.works.strain.update(true, lasts, now) >= 1.0 {
        ship.uncloak(now);
    }
}

/// CycleFTLDrive. A drive warms up in 30 s; engaged, it is hot from the 7th second to the 56th and at rest again after the 63rd. A warp drive stays hot for as long as the capacitor can engage it anew.
fn cycle_ftl(ship: &mut Ship, now: Ms) {
    let warp = ship.works.of.warp;
    let again = warp.filter(|id| ship.can_reengage(*id));
    let (mut reengage, mut kicks_in, mut stops) = (None, false, false);
    for (id, f) in &mut ship.works.ftl {
        match f.power {
            FtlPower::Off => f.commit = ftl::DORMANT,
            FtlPower::Warming => {
                f.commit += 1;
                if f.commit >= ftl::WARMED {
                    *f = Ftl { power: FtlPower::On, commit: ftl::DORMANT, ..*f };
                }
            }
            FtlPower::On if f.commit == ftl::DORMANT => {}
            FtlPower::On => match f.commit + 1 {
                // It goes on, and its state stays as it is until ReengageFTLDrive.
                ftl::CHARGED_END if again == Some(*id) => reengage = again,
                ftl::DISCHARGED.. => f.commit = ftl::DORMANT,
                next => {
                    f.commit = next;
                    kicks_in |= next == ftl::CHARGED_BEGIN && warp == Some(*id);
                    stops |= next == ftl::DISCHARGE_1 && warp == Some(*id);
                }
            },
        }
    }
    if stops {
        ship.works.stop(now);
    }
    if kicks_in {
        ship.works.set_in_motion(now);
    }
    if let Some(id) = reengage {
        ship.fire_ftl(id, ftl::CHARGED_BEGIN, now);
    }
}

/// BalanceRoomAirPressures (dasc.cpp:16745-16925): each room name's pressure by itself, by 12 a second toward the outside through an open hull door of its own, else by 8 toward 100. A hull door's room is the
/// void tied to it in its Open state (`Works::door_rooms`); one without such a void lets no air out. Without life support every room goes toward the outside; it is only called then with a hull door open.
pub fn balance_air(ship: &mut Ship, outside: &Outside, life_support: bool) -> Result<(), SohError> {
    const STANDARD: u8 = 100;
    let doors = &ship.states.doors;
    let open: Vec<&Text> = ship.works.door_rooms.iter().filter(|(id, _)| doors.get(id).is_some_and(|d| d.hull && d.is_open())).map(|(_, room)| room).collect();
    let out = (outside.air_density * 200.0) as u8;
    for (room, p) in &mut ship.air {
        let (to, by) = if !life_support || open.contains(&room) { (out, 12) } else { (STANDARD, 8) };
        *p = if *p > to { p.saturating_sub(by).max(to) } else { p.saturating_add(by).min(to) };
    }
    Ok(())
}

/// The switches and dials, as the panels and the crew work them. None asks whether the ship is new, unless it says so: the panel does. All are DaVessel's or DaSc's of the same name.
impl Ship {
    /// **The one place power is taken from the capacitor** outside its second: flight, weapons, transporters (DischargeCapacitor, davessel.h:1098-1110).
    pub fn discharge(&mut self, units: f32) {
        if self.power.capacitor > 0.0 {
            self.power.capacitor = if units < self.power.capacitor { self.power.capacitor - units } else { 0.0 };
            self.works.trend = -1;
        }
    }
    /// The same for fuel, in units as they lie in the tank: whoever burns them has divided by the fuel's quality. What there was of it.
    pub fn burn_fuel(&mut self, units: f64) -> f64 {
        let burnt = units.clamp(0.0, self.works.fuel.max(0.0));
        self.works.fuel -= burnt;
        burnt
    }

    /// TurnPowerPlantOn, TurnPowerPlantOff (davessel.h:4938-4969). Going on closes the throttle.
    pub fn turn_plant(&mut self, on: bool) {
        if on && !self.power.plant_on && self.works.of.plant_hits > 0 {
            self.power.plant_on = true;
            self.works.controls.throttle = 0;
        } else if !on {
            self.power.plant_on = false;
        }
    }
    /// SetGravityDriveState (davessel.h:4015-4034). A change ends a ship's being new. The throttle stays as it is, off or on.
    pub fn set_drive(&mut self, to: Drive) {
        if self.works.drive != to && self.works.system(sys::MANEUVER_DRIVE).is_some() {
            self.works.drive = to;
            self.power.is_new = false;
        }
    }
    /// KillThrottles (davessel.h:2259-2265): the throttle and what thrusts by itself.
    pub fn kill_throttles(&mut self) {
        self.works.controls.throttle = 0;
        self.works.controls.thrust = [0; 3];
    }
    /// PowerPlantSkewChange, AccelSkewChange, TurnRateSkewChange: `by` more, for so many seconds: within ±16 the plant's, ±40 the drive's, ±28 the turn rate's, whatever the fuel (davessel.h:3481-3490, :316-325, :4972-4990).
    pub fn skew_plant(&mut self, by: i8, lasts: u8) {
        self.works.plant_skew = Skew { at: self.works.plant_skew.at.saturating_add(by).clamp(-16, 16), lasts };
    }
    pub fn skew_acceleration(&mut self, by: i8, lasts: u8) {
        self.works.acceleration_skew = Skew { at: self.works.acceleration_skew.at.saturating_add(by).clamp(-40, 40), lasts };
    }
    pub fn skew_turns(&mut self, by: [i8; 2], lasts: u8) {
        self.works.turn_skew = [0, 1].map(|k| self.works.turn_skew[k].saturating_add(by[k]).clamp(-28, 28));
        self.works.turn_skew_lasts = lasts;
    }

    /// TurnFTLDriveOn, TurnFTLDriveOff (dasc.cpp:11862-11911): nothing on a ship that is new. A warp drive turned off while hot leaves the ship standing.
    pub fn turn_ftl(&mut self, drive: PartId, on: bool, now: Ms) {
        let hot = self.ftl_hot(drive);
        let warp = self.works.system_of(SysId { system: sys::FTL_DRIVE, which: drive }).is_some_and(|s| is_warp_ftl_drive_module(s.module));
        let Some(f) = self.works.ftl.get_mut(&drive).filter(|f| !self.power.is_new && on == (f.power == FtlPower::Off)) else { return };
        f.commit = ftl::DORMANT;
        f.power = if on { FtlPower::Warming } else { FtlPower::Off };
        if hot && warp {
            self.works.stop(now);
        }
    }
    /// Over the most it can have, it is 0 (dasc.cpp:10450-10467).
    pub fn set_ftl(&mut self, drive: PartId, setting: u8) {
        let most = self.works.of.ftl_most.get(&drive).copied().unwrap_or(0);
        if let Some(f) = self.works.ftl.get_mut(&drive) {
            f.setting = if setting > most { 0 } else { setting };
        }
    }
    /// EngageFTLDrive (dasc.cpp:4900-4929), where it can: it charges and discharges. A warp drive that is hot then flies the ship (flight.rs); a wormhole drive charges and glows, and no hole is there.
    pub fn engage_ftl(&mut self, drive: PartId, now: Ms) {
        if self.can_engage(drive, now) {
            self.fire_ftl(drive, ftl::PRECHARGE_1, now);
        }
    }
    /// What engaging has in common with ReengageFTLDrive (dasc.cpp:4931-4956).
    fn fire_ftl(&mut self, drive: PartId, commit: u8, now: Ms) {
        self.uncloak(now);
        let setting = self.works.ftl.get(&drive).map_or(0, |f| f.setting);
        self.discharge(self.works.power_to_engage(drive, setting));
        if let Some(f) = self.works.ftl.get_mut(&drive) {
            f.commit = commit;
        }
    }

    /// SetShieldState (davessel.h:5041-5048).
    pub fn set_shields(&mut self, to: Shields) {
        self.works.shields = to;
    }
    /// ShieldBalance (davessel.h:4195-4208), whose sum is a float.
    pub fn balance_shields(&mut self) {
        let all = self.works.shield_charge.iter().sum::<f64>() as f32;
        self.works.shield_charge = [f64::from(all / 6.0); 6];
    }
    /// ShieldFull, ShieldIncrease, ShieldDecrease and ShieldOff (davessel.h:4358-4540): what one side gets, the others give, and the other way round. More and less are a tenth of a full side.
    pub fn give_shield(&mut self, side: Side, share: Share) {
        let max = self.works.shield_units();
        let lacks = max - self.works.shield_charge[side as usize];
        match share {
            Share::All => self.works.take_from_others(side, lacks),
            Share::More => self.works.take_from_others(side, lacks.min(max / 10.0)),
            Share::Less => self.works.give_to_others(side, max / 10.0),
            Share::Nothing => self.works.give_to_others(side, f64::INFINITY),
        }
    }

    /// CloakToggle and CloakEngage (davessel.cpp:20274-20325): refused on the ground, while an FTL drive is hot, until it has cooled, and with less than ten seconds of power.
    /// The game's own designer never cloaks; Preview's ship does, as in play.
    pub fn toggle_cloak(&mut self, outside: &Outside, now: Ms) {
        if !self.works.of.cloaks {
            return;
        }
        if self.works.cloaked {
            self.uncloak(now);
        } else if cloak_allowed(self, outside, now) && now >= self.works.cloak_cools && self.power.capacitor >= (self.works.of.cloak_power * 10.0).max(1.0) {
            self.works.cloaked = true;
        } else {
            self.works.cloak_refused = now + 1_000;
        }
    }
    /// CloakDisengage (:20302-20311): it cools for two minutes of a full strain, and 10 s at least.
    pub fn uncloak(&mut self, now: Ms) {
        if self.works.cloaked {
            self.works.cloaked = false;
            self.works.decloaked = Some(now);
            self.works.cloak_cools = now + (self.works.strain.now(now) * 120_000.0).max(10_000.0) as Ms;
        }
    }

    /// TurnSensorsOn, TurnSensorsOff (davessel.h:5017-5039).
    pub fn turn_sensors(&mut self, on: bool) {
        self.works.sensors_on = on && (self.works.sensors_on || self.works.system(sys::SENSOR).is_some());
    }
    /// TurnTransporterSystemOn, TurnTransporterSystemOff (dasc.cpp:11913-11937).
    pub fn turn_transporter(&mut self, id: PartId, on: bool) {
        self.works.transporters_on.retain(|t| *t != id);
        if on && self.works.of.pads.contains_key(&id) {
            self.works.transporters_on.push(id);
        }
    }

    /// SystemSupplierSelection (davessel.cpp:10597-10618), by places in `Works::systems`: it feeds nothing.
    pub fn disconnect(&mut self, supplier: usize) {
        if let Some(fed) = self.works.systems.get_mut(supplier).and_then(|s| s.feeds.take()) {
            self.works.recalculate(fed);
            self.relinked();
        }
    }
    /// SystemConsumerSelection (:10620-10630). **Disconnect the supplier first,** as the panel does: whom it fed until now isn't worked out anew here, in the game neither.
    pub fn connect(&mut self, supplier: usize, consumer: usize) {
        if supplier < self.works.systems.len() && consumer < self.works.systems.len() {
            self.works.systems[supplier].feeds = Some(consumer);
            self.works.recalculate(consumer);
            self.relinked();
        }
    }
    /// OverclockSystemSupplier (davessel.h:3235-3246). It gives twice its health, but no more than its units: a system without damage gains what the rounding left, one unit at most of a drive or shields.
    pub fn overclock(&mut self, supplier: usize, on: bool) {
        if let Some(s) = self.works.systems.get_mut(supplier) {
            s.overclocked = on;
            self.power_anew();
        }
    }
    /// UpdateSystemsPower (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:7254-7275): what each system takes, by what it is given now.
    pub(super) fn power_anew(&mut self) {
        (0..self.works.systems.len()).for_each(|k| self.works.recalculate(k));
        self.relinked();
    }
    /// Gravity aboard goes by what life support takes (`Power::life_support`).
    fn relinked(&mut self) {
        self.power.life_support = self.works.takes(sys::LIFE_SUPPORT) > 0;
    }
    /// PowerPlantShuntOn, PowerPlantShuntOff (davessel.cpp:7214-7224).
    pub fn set_shunt(&mut self, shunt: u8, on: bool) {
        self.works.shunts = if on { self.works.shunts | 1 << shunt } else { self.works.shunts & !(1 << shunt) };
    }

    /// CloseAllHullDoors (dasc.cpp:2027-2036; CloseHullDoors, OpenShoresMain@063e763 src/lib/data/designs/auscreporthelpers.cpp:442-452): whoever stands in one. Not those that are jammed.
    pub fn close_hull_doors(&mut self) {
        for d in self.states.doors.values_mut().filter(|d| d.hull && d.is_open() && !d.is_jammed()) {
            d.close();
            self.states.changes += 1;
        }
    }
    pub fn any_hull_door_open(&self) -> bool {
        self.states.doors.values().any(|d| d.hull && d.is_open())
    }
}

/// How much of the shields' power one side is to have.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Share {
    All,
    More,
    Less,
    Nothing,
}

// Worked out by hand from the lines cited above. Never compared with the game's own seconds: seconds.rs does that.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::parts::StateId;
    use crate::geometry::state::DOOR_CLOSED;
    use crate::preview::doors::Door;
    use crate::preview::outside::Setting;
    use crate::preview::ship::Power;
    use crate::preview::states::ShipStates;
    use std::collections::BTreeMap;

    const LIFE: usize = 0;
    const DRIVE: usize = 1;
    const SHIELD: usize = 2;
    const WARP: PartId = PartId(7);

    fn system(place: usize, system: u8, which: PartId, module: u16, units: u32) -> System {
        System { id: SysId { system, which }, module, quality: 128, hits: units, health: units, health_max: units, feeds: Some(place), overclocked: false, takes: units }
    }

    fn ship() -> Ship {
        let of = Figures { capacitor_max: 100.0, fuel_burn: 1.0, fuel_max: 1000.0, plant_hits: 5, life_support_power: 1.0, drive_power: 2.0, warp: Some(WARP), ftl_units: 4.0, ..Figures::default() };
        let works = Works {
            systems: vec![
                system(LIFE, sys::LIFE_SUPPORT, PartId(0), cid::LIFE_SUPPORT_GRAVITY_MODULE, 10),
                system(DRIVE, sys::MANEUVER_DRIVE, PartId(0), cid::GRAVITY_DRIVE_MODULE, 20),
                system(SHIELD, sys::SHIELD, PartId(0), cid::ENERGY_SHIELD_MODULE, 100),
                system(3, sys::FTL_DRIVE, WARP, cid::WARP1_FTL_DRIVE_MODULE, 5),
            ],
            fuel: 1000.0,
            fuel_quality: 128,
            ftl: [(WARP, Ftl::default())].into(),
            of,
            ..Works::none()
        };
        let power = Power { capacitor: 0.0, plant_on: false, is_new: false, assumed: false, life_support: true, gravity_module: true };
        Ship { states: ShipStates::default(), lifts: vec![], calls: vec![], lifts_moved: 0, lights: BTreeMap::new(), air: BTreeMap::new(), power, works, user_at: None, user_as: None, mass: 1e6, next_second: 0 }
    }

    fn space() -> Outside {
        Outside::of(Setting::Space, None)
    }

    fn hull_door(state: StateId) -> Door {
        Door { state, hull: true, doorway: Arc::new([]), decor: false, manual: false, lift: None, stop: "".into(), switches: [[0.0; 3]; 2], opened: None }
    }

    /// Nose up with its middle 50 ft over the ground, on a tail 50 ft long.
    #[test]
    fn a_ship_that_stands_on_its_tail_is_on_the_ground_and_one_held_so_is_not() {
        let on = |lands_on_tail: bool| {
            let mut s = ship();
            (s.works.of.lowest, s.works.of.hindmost, s.works.of.lands_on_tail) = ([Some(-10.0); 2], Some(-50.0), lands_on_tail);
            let o = Outside::of(Setting::Ground, Some(-10.0));
            let [x, y, _] = o.lies.place;
            let o = o.seen_from(super::super::frames::Lies { attitude: crate::model::mat4::rotation(&[1.0, 0.0, 0.0], 90.0).unwrap(), place: [x, y, 50.0] });
            s.on_ground(&o)
        };
        assert_eq!([on(true), on(false)], [true, false]);
    }

    #[test]
    fn a_room_is_empty_after_9_seconds_and_full_after_13() {
        let mut s = ship();
        s.air = [("lock".into(), 100), ("bridge".into(), 100)].into();
        s.works.door_rooms = [(PartId(1), "lock".into())].into();
        s.states.doors.insert(PartId(1), hull_door(DOOR_OPEN));
        let after = |s: &mut Ship, n: u32| {
            (0..n).for_each(|_| balance_air(s, &space(), true).unwrap());
            [s.air[&Text::from("lock")], s.air[&Text::from("bridge")]]
        };
        assert_eq!(after(&mut s, 8), [4, 100]);
        assert_eq!(after(&mut s, 1), [0, 100]);
        s.states.doors.insert(PartId(1), hull_door(DOOR_CLOSED));
        assert_eq!(after(&mut s, 12), [96, 100]);
        assert_eq!(after(&mut s, 1), [100, 100]);
    }

    #[test]
    fn in_the_first_second_only_life_support_draws() {
        let mut s = ship();
        s.turn_plant(true);
        s.set_drive(Drive::On);
        second(&mut s, &space(), 1_000).unwrap();
        assert_eq!((s.power.capacitor, s.works.trend), (9.0, 1));
        second(&mut s, &space(), 2_000).unwrap();
        assert_eq!(s.power.capacitor, 16.0);
    }

    #[test]
    fn a_system_works_with_what_it_is_brought() {
        let mut s = ship();
        s.disconnect(LIFE);
        assert!(!s.power.life_support);
        s.connect(LIFE, DRIVE);
        // More than it can take is lost.
        assert_eq!(s.works.takes(sys::MANEUVER_DRIVE), 20);
        s.disconnect(DRIVE);
        assert_eq!(s.works.takes(sys::MANEUVER_DRIVE), 10);
        s.connect(DRIVE, LIFE);
        assert!(s.power.life_support);
    }

    #[test]
    fn shields_fill_evenly_and_move_by_a_tenth() {
        let mut s = ship();
        assert_eq!(s.works.charge_shields(60.0), 60.0);
        assert!(s.works.shield_charge.iter().all(|c| (c - 10.0).abs() < 1e-9));
        s.give_shield(Side::Left, Share::More);
        assert!((s.works.shield_charge[2] - 20.0).abs() < 1e-9 && (s.works.shield_charge[0] - 8.0).abs() < 1e-9);
        s.give_shield(Side::Left, Share::All);
        assert_eq!(s.works.shield_charge.map(f64::round), [0.0, 0.0, 60.0, 0.0, 0.0, 0.0]);
        s.give_shield(Side::Left, Share::Nothing);
        assert_eq!(s.works.shield_charge.map(f64::round), [12.0, 12.0, 0.0, 12.0, 12.0, 12.0]);
    }

    #[test]
    fn a_warp_drive_warms_in_30_seconds_and_stays_hot_while_there_is_power() {
        let mut s = ship();
        s.power.capacitor = 100.0;
        s.works.of.ftl_base = 40.0 * quality_boost_f(128.0);
        s.turn_ftl(WARP, true, 0);
        (0..29).for_each(|_| cycle_ftl(&mut s, 0));
        assert!(!s.can_engage(WARP, 0));
        cycle_ftl(&mut s, 0);
        assert!(s.can_engage(WARP, 0));
        // Not while the ship is stunned.
        s.works.harm.stun.add(3.0, 0);
        assert!(!s.can_engage(WARP, 0) && s.can_engage(WARP, 3_000));
        s.works.harm = Harm::default();
        s.engage_ftl(WARP, 0);
        assert_eq!((s.power.capacitor.round(), s.works.ftl[&WARP].commit), (60.0, 1));
        (0..6).for_each(|_| cycle_ftl(&mut s, 0));
        assert!(s.ftl_hot(WARP));
        // Once more for 40 of the 60, and then not.
        (0..49).for_each(|_| cycle_ftl(&mut s, 0));
        assert_eq!((s.power.capacitor.round(), s.works.ftl[&WARP].commit), (20.0, ftl::CHARGED_BEGIN));
        (0..50).for_each(|_| cycle_ftl(&mut s, 0));
        assert!(!s.ftl_hot(WARP));
        (0..6).for_each(|_| cycle_ftl(&mut s, 0));
        assert_eq!(s.works.ftl[&WARP].commit, ftl::DORMANT);
    }

    /// ForceVector(0) in the game's three places, and by the helm's button and the crew's pilot, which are its DischargeFTLDrive.
    #[test]
    fn however_a_warp_ends_the_ship_is_at_rest_at_once() {
        let hot = |commit: u8| {
            let mut s = ship();
            s.power.capacitor = 100.0;
            s.works.ftl.insert(WARP, Ftl { power: FtlPower::On, commit, ..Ftl::default() });
            (s.works.motion.speed, s.works.motion.at_rest) = ([0.0, 4.0e7, 0.0], false);
            s
        };
        let ends: [(&str, u8, fn(&mut Ship)); 4] = [
            ("turned off", ftl::CHARGED_BEGIN, |s| s.turn_ftl(WARP, false, 500)),
            ("at the helm", ftl::CHARGED_BEGIN, |s| s.disengage_ftl(WARP, 500)),
            ("by the pilot", ftl::CHARGED_BEGIN, |s| crate::preview::duty::end_warp(s, 0, crate::preview::orders::WarpOff::FullStop, None, 500)),
            // It can't engage anew, as it hasn't the units for it.
            ("cold by itself", ftl::DISCHARGE_1 - 1, |s| {
                s.works.of.ftl_units = 1e9;
                cycle_ftl(s, 500);
            }),
        ];
        for (how, commit, end) in ends {
            let mut s = hot(commit);
            assert!(s.ftl_hot(WARP), "{how}");
            end(&mut s);
            let m = &s.works.motion;
            assert_eq!((s.ftl_hot(WARP), m.speed, m.at_rest, m.moved), (false, [0.0; 3], true, 500), "{how}");
        }
    }
}
