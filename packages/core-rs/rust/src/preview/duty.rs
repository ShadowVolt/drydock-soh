// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The crew at work (job 3.3): what one who sits at a station does there at a thought. `crew::mind` brings them to it and calls `work`; everything else of theirs is in crew/. A line number alone is of
//! OpenShoresMain@063e763 src/lib/atom/entities/actors/dasentient.cpp, whose Operate...Console functions these are, each with its questions in the game's order.
//!
//! **What starts a ship:** in space and in the air its crew do, one step a thought. On the ground nobody does: the pilot leaves the plant alone and turns the drive off there (`hold_position`), and the
//! engineer minds a plant that runs. So a landed ship wakes when the user turns its plant on, or when an order has the pilot take off.
//!
//! What they do for the ship's mission is in orders.rs (the navigator) and pilot.rs, and who fires in fight/crew_fire.rs; here is what they do without one. Left out: repairs.

use super::asks::arc_tangent;
use super::attack::{self, Cloaks};
use super::crew::mind::{leave_station, nap, rests_ms, stay_idle, Order};
use super::crew::places::{Places, Station, Work};
use super::crew::{Goal as Bound, Person, Thinking};
use super::fight::{self, crew_fire};
use super::given::{Ms, DEG2RAD};
use super::helm::{self, Orders};
use super::orders::{self, ShieldsWhy, ShipOrder, WarpOff, Word};
use super::outside::Outside;
use super::panels::Kind;
use super::pilot::{AtHelm, COMES_ROUND};
use super::ship::Ship;
use super::works::{ftl, Drive, FtlPower, Motion, Shields, SysId, Undid};
use super::world::Goal;
use crate::checks::data::{is_warp_ftl_drive_module, sys};
use crate::companion::InteriorLight;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::js::jsmath::asin;
use crate::vec3::Vec3;
use std::f64::consts::PI;

/// A thought of one who sits at `s`, a turret, a post and a command seat aside. `first`: nobody before them sits at one of the same kind (AIPilot and the like, OpenShoresMain@063e763
/// src/lib/atom/entities/vehicles/davessel.cpp:8071-8190).
pub fn work(t: &mut Thinking<'_, '_>, p: &mut Person, s: &Station, first: bool) -> Result<(), SohError> {
    // Those of whom the ship has one on duty (OpenShoresMain@063e763 src/lib/atom/entities/actors/danpc.cpp:3454-3536).
    if !first && matches!(s.work, Work::Navigator | Work::Helm | Work::PowerRelay | Work::Sensor | Work::Shield) {
        nap(t, p);
        return Ok(());
    }
    if s.work != Work::Helm && goes_to_jammed_door(t, p)? {
        return Ok(());
    }
    // A console shot to pieces: they get up. Four of the kinds ask for power first; a transporter's never asks (:13113, :13575, :13879, :13983, :14371, :14877, :16612, :16979).
    let asks = match s.work {
        Work::Engineer | Work::Helm | Work::PowerRelay | Work::Medic => true,
        Work::FireControl | Work::Sensor | Work::Shield | Work::Navigator => has_power(t),
        _ => false,
    };
    if asks && !t.w.ship.works.station_works(s.part) {
        return leave_station(t, p);
    }
    match s.work {
        Work::Engineer => engineer(t, p, s.part),
        Work::FireControl => fire_control(t, p, s.part),
        Work::Sensor => sensors(t, p),
        Work::Shield => shields(t, p),
        Work::Medic => surgery(t, p),
        Work::PowerRelay => power(t, p),
        Work::Transporter => transporter(t, p, s.part),
        Work::Helm => pilot(t, p),
        Work::Navigator => navigator(t, p),
        Work::Command | Work::Turret | Work::Guard => stay_idle(t, p),
    }
}

/// CapacitorLevel over 0: without it no seat turns, and most crew do nothing.
fn has_power(t: &Thinking<'_, '_>) -> bool {
    t.w.ship.power.on()
}

/// Is...MannedByPerson: the user sits at a station of the kind, whichever it is, or in a command seat that has become one.
pub(super) fn user_at(ship: &Ship, places: &Places, work: Work) -> bool {
    match ship.user_as {
        Some(kind) => work_of(kind) == work,
        None => ship.user_at.and_then(|id| places.station(id)).is_some_and(|s| s.work == work),
    }
}

/// What is done at a panel.
pub(super) fn work_of(kind: Kind) -> Work {
    match kind {
        Kind::Command => Work::Command,
        Kind::Engineer => Work::Engineer,
        Kind::FireControl => Work::FireControl,
        Kind::Helm => Work::Helm,
        Kind::Surgery => Work::Medic,
        Kind::Navigation => Work::Navigator,
        Kind::Power => Work::PowerRelay,
        Kind::Sensors => Work::Sensor,
        Kind::Shields => Work::Shield,
        Kind::Transporter => Work::Transporter,
    }
}

/// The jammed door the game names (AnyDoorJammed, OpenShoresMain@063e763 src/lib/data/designs/auscreporthelpers.cpp:419-429): the first, wherever it is.
fn jammed_door(ship: &Ship) -> Option<PartId> {
    ship.states.doors.iter().find(|(_, d)| d.is_jammed() && !d.decor).map(|(id, _)| *id)
}

/// IsAirBreathable for one aboard (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:3757-3764).
fn can_breathe(p: &Person) -> bool {
    (0.15..=0.85).contains(&p.body.around.air_density)
}

/// Where the air is bad and a door is jammed, everyone but the pilot goes there to close it. Whether they do. A gunner asks the same (danpc.cpp:3657-3664), at a turret or on the way to one.
///
/// **They can't mend it, in the game neither:** once there they close the nearest door that is open (`Order::CloseDoor`), so one that is jammed shut has them go back and forth.
pub fn goes_to_jammed_door(t: &mut Thinking<'_, '_>, p: &mut Person) -> Result<bool, SohError> {
    if can_breathe(p) {
        return Ok(false);
    }
    let Some(door) = jammed_door(t.w.ship) else { return Ok(false) };
    let at = t.places.inside_door(t.w.ask, &t.w.ship.states, door)?;
    let now = t.w.now;
    // AmendOrder twice: what they are to do there, and first the way.
    p.wants.first(Order::CloseDoor(door), now);
    p.wants.first(Order::GoTo { to: Bound::Door(door), at, exactly: true }, now);
    p.feet.forget(now);
    Ok(true)
}

/// OperateEngineerConsole, :14342-14843. `drive`: the station, which is the FTL drive it controls where its module is one (ControlId).
///
/// It is the pilot who runs plant and drive, the user or one of the crew, and the engineer only where there is none.
fn engineer(t: &mut Thinking<'_, '_>, p: &mut Person, drive: PartId) -> Result<(), SohError> {
    let can_turn = has_power(t);
    if user_at(t.w.ship, t.places, Work::Engineer) {
        return if can_turn { stay_idle(t, p) } else { Ok(()) };
    }
    let user_flies = user_at(t.w.ship, t.places, Work::Helm);
    let has_pilot = t.taken.seated.iter().filter_map(|id| t.places.station(*id)).any(|s| s.work == Work::Helm);
    let (ship, o) = (&mut *t.w.ship, t.w.outside);
    let can_start = !ship.power.plant_on && ship.works.fuel > 0.0;
    if !has_pilot {
        if ship.works.moored && ship.works.motion.at_rest {
            if ship.works.drive != Drive::Off {
                ship.set_drive(Drive::Off);
            } else {
                ship.turn_plant(false);
            }
        } else if ship.works.moored && ship.on_ground(o) {
            // Neither.
        } else if ship.works.moored || ship.works.of.station {
            if can_start {
                ship.turn_plant(true);
            } else if can_turn {
                ship.set_drive(Drive::On);
                ship.kill_throttles();
            }
        } else if can_start && !(o.in_atmosphere && ship.on_ground(o)) {
            ship.turn_plant(true);
        }
    }

    // The drive is only for space, and a warp drive is not left hot without a course when no person flies (:14470-14482). Turning it on for one is the pilot's.
    let warp = ship.works.system_of(SysId { system: sys::FTL_DRIVE, which: drive }).is_some_and(|s| is_warp_ftl_drive_module(s.module));
    if ship.works.moored || o.in_atmosphere || (ship.ftl_hot(drive) && warp && !user_flies && ship.works.mission.waypoint.is_none()) {
        ship.turn_ftl(drive, false, t.w.now);
    }
    tune(ship);
    if can_turn { stay_idle(t, p) } else { Ok(()) }
}

/// DoShipEngineTune, :24061-24099: each value that drifted a step back, and then it holds for 5 s. A thought comes every 3.3 to 4 s, so with an engineer at work nothing drifts for long.
fn tune(ship: &mut Ship) {
    const HOLDS_S: u8 = 5;
    if ship.works.drive != Drive::Off {
        let [x, y] = ship.works.turn_skew.map(|at| -at.signum());
        if x != 0 || y != 0 {
            ship.skew_turns([x, y], HOLDS_S);
        }
        let back = -ship.works.acceleration_skew.at.signum();
        if back != 0 {
            ship.skew_acceleration(back, HOLDS_S);
        }
    }
    let back = -ship.works.plant_skew.at.signum();
    if ship.power.plant_on && back != 0 {
        ship.skew_plant(back, HOLDS_S);
    }
}

/// OperateFireControlConsole, :13069-13541, for the station's own bay, up to the choice of a target, which is fight/crew_fire.rs's. They don't work a bay the user left at the lowest power, which they put to the highest first.
fn fire_control(t: &mut Thinking<'_, '_>, p: &mut Person, bay: PartId) -> Result<(), SohError> {
    if !has_power(t) {
        nap(t, p);
        return Ok(());
    }
    // They wait for the bay without looking round (:13120-13126).
    if fight::OPEN && t.gunnery.is_rearming(bay) {
        return Ok(());
    }
    let holds = fight::OPEN && crew_fire::order_in_force(t.gunnery) == crew_fire::FireOrder::Hold;
    let ship = &mut *t.w.ship;
    if ship.sensors_work() && !ship.works.cloaked && !holds {
        if ship.works.systems.iter().filter(|s| s.id.system == sys::WEAPON).count() == 1 && user_at(ship, t.places, Work::FireControl) {
            return stay_idle(t, p);
        }
        let bay = SysId { system: sys::WEAPON, which: bay };
        let module = ship.works.system_of(bay).filter(|s| s.takes > 0).map(|s| s.module);
        if module.is_some_and(is_gun_bay) {
            if let Some(b) = ship.works.bays.get_mut(&bay.which).filter(|b| b.power == 0) {
                b.power = FULL_POWER;
                return Ok(());
            }
            if fight::OPEN && crew_fire::at_fire_control(t, p, bay.which)? {
                return Ok(());
            }
        }
    }
    stay_idle(t, p)?;
    nap(t, p);
    Ok(())
}

/// A bay's highest setting (DecideShipWeaponSetPower).
const FULL_POWER: u8 = 40;

/// The bays the crew fire. Harvesters go by the ship's orders, and tractor beams and bombs they can't use (:13282-13403).
fn is_gun_bay(module: u16) -> bool {
    use crate::checks::data::cid::*;
    matches!(module, ENERGY_WEAPON_BAY_MODULE | BALLISTIC_WEAPON_BAY_MODULE | WEAPON_LAUNCHER_BAY_MODULE)
}

/// OperateSensorConsole, :13543-13790. Locking on is fight/crew_fire.rs's.
fn sensors(t: &mut Thinking<'_, '_>, p: &mut Person) -> Result<(), SohError> {
    if !has_power(t) {
        return Ok(());
    }
    if !user_at(t.w.ship, t.places, Work::Sensor) {
        let on = !t.w.ship.works.moored;
        t.w.ship.turn_sensors(on);
        // A target that stands still is nobody they would tell of; with none they take the last one off the scope.
        if t.gunnery.other.is_none() || t.gunnery.against_a_crew() {
            attack::scan(t);
        }
        if fight::OPEN {
            crew_fire::at_sensors(t)?;
        }
    }
    stay_idle(t, p)
}

/// OperateShieldConsole, :13847-13955, and what they do with the cloak, :13805-13845.
fn shields(t: &mut Thinking<'_, '_>, p: &mut Person) -> Result<(), SohError> {
    if !has_power(t) {
        return Ok(());
    }
    if !user_at(t.w.ship, t.places, Work::Shield) {
        let (now, o) = (t.w.now, t.w.outside);
        let crewed = t.gunnery.against_a_crew();
        let wants = if crewed {
            attack::cloaks(t.gunnery, t.w.ship, now)
        } else {
            let in_range = if fight::OPEN { crew_fire::attacks_in_range(t.gunnery, t.w.ship) } else { None };
            Cloaks { attacks: in_range.is_some(), shows: in_range == Some(true) }
        };
        let ship = &mut *t.w.ship;
        if !(crewed && ship.works.harm.stun.is_on(now)) {
            cloak(ship, o, now, wants);
        }
        let (to, why) = shields_wanted(ship);
        if to != ship.works.shields {
            ship.set_shields(to);
            if let Some(why) = why {
                ship.works.mission.say(t.who, Word::Shields { up: to == Shields::Up, why }, now);
            }
        } else if to == Shields::Up {
            ship.balance_shields();
        }
    }
    stay_idle(t, p)
}

/// Fuel under this, in ft³, is kept from the shields.
const FUEL_KEPT: f64 = 20.0;

fn low_on_fuel(ship: &Ship) -> bool {
    let of = &ship.works.of;
    ship.works.fuel < FUEL_KEPT && (!of.solar || of.rocket)
}

/// ShieldStateDesired (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:2583-2607) under the standing orders every ship has at first: up at all times, unless there is no fuel (:135-136). And why, for who sets them; None for a moored ship, of which nobody says a word (dasentient.cpp:13908-13913).
fn shields_wanted(ship: &Ship) -> (Shields, Option<ShieldsWhy>) {
    if ship.works.moored {
        (Shields::Off, None)
    } else if low_on_fuel(ship) {
        (Shields::Off, Some(ShieldsWhy::LowOnFuel))
    } else if ship.works.takes(sys::SHIELD) == 0 {
        (Shields::Off, Some(ShieldsWhy::Inoperative))
    } else {
        (Shields::Up, Some(ShieldsWhy::Ordered))
    }
}

/// OperateCloakAI: **a ship that moves is cloaked,** as soon as it can be, and uncloaked before the strain is too much. One at rest is left as it is.
///
/// `wants`: what the fight has them do (`attack::cloaks`).
fn cloak(ship: &mut Ship, o: &Outside, now: Ms, wants: Cloaks) {
    const STRAINED: f32 = 0.8;
    let w = &ship.works;
    if !w.of.cloaks || w.of.station {
        return;
    }
    if w.cloaked {
        if w.moored || w.strain.now(now) >= STRAINED || wants.shows {
            ship.uncloak(now);
        }
    } else if !w.moored && !wants.shows && (!w.motion.at_rest || wants.attacks) && now >= w.cloak_cools {
        // They fail quietly, where the panel would flash (CloakEngage's quietFailure).
        let refused = w.cloak_refused;
        ship.toggle_cloak(o, now);
        ship.works.cloak_refused = refused;
    }
}

/// OperateSurgeryConsole, :13958-14150: nobody is hurt yet, so there is no patient. It asks for no power.
fn surgery(t: &mut Thinking<'_, '_>, p: &mut Person) -> Result<(), SohError> {
    nap(t, p);
    stay_idle(t, p)
}

/// OperatePowerRelayConsole, :16950-17010.
fn power(t: &mut Thinking<'_, '_>, p: &mut Person) -> Result<(), SohError> {
    let can_turn = has_power(t);
    if user_at(t.w.ship, t.places, Work::PowerRelay) {
        if can_turn {
            stay_idle(t, p)?;
        }
        nap(t, p);
        return Ok(());
    }
    // A damaged plant keeps its shunts (HitsDamageSystem, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:4626-4640).
    let whole = t.gunnery.can.as_ref().is_none_or(|o| o.hurt.systems.iter().all(|s| s.id.system != sys::POWER_PLANT || s.hurt == 0));
    if let Some(what) = tune_relay(t.w.ship, whole) {
        undid(t, what);
    }
    if can_turn {
        stay_idle(t, p)?;
        nap(t, p);
    }
    Ok(())
}

/// DoShipPowerRelayTune, :24101-24106, one thing a thought: the lowest shunt off, else the first system that feeds nothing on its own power again, else the first overclock off
/// (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:4537-4668). A shunt stays on for a plant that is damaged and an overclock for a system that is, **and for a whole one whose hits aren't its units** (`System::health`), which the game takes for damaged there (:4544).
/// **That undoes what the user set there,** but not all of it: a system whose power goes to another one is left so.
fn tune_relay(ship: &mut Ship, plant_whole: bool) -> Option<Undid> {
    if ship.works.shunts != 0 && plant_whole {
        let shunt = ship.works.shunts.trailing_zeros() as u8;
        ship.set_shunt(shunt, false);
        return Some(Undid::Shunt(shunt));
    }
    let systems = &ship.works.systems;
    if let Some(k) = systems.iter().position(|s| s.feeds.is_none()) {
        let id = systems[k].id;
        ship.connect(k, k);
        return Some(Undid::Link(id));
    }
    let k = systems.iter().position(|s| s.overclocked && s.health == s.health_max)?;
    let id = systems[k].id;
    ship.overclock(k, false);
    Some(Undid::Overclock(id))
}

/// OperateTransporterConsole, :17013-17066. It asks for no power. Nobody beams in Preview, so a transporter that is on is idle.
fn transporter(t: &mut Thinking<'_, '_>, p: &mut Person, id: PartId) -> Result<(), SohError> {
    if t.w.ship.works.transporters_on.contains(&id) {
        t.w.ship.turn_transporter(id, false);
        undid(t, Undid::Transporter(id));
    } else {
        for _ in 0..4 {
            nap(t, p);
        }
    }
    stay_idle(t, p)
}

/// OperateNavigatorConsole, :14845-14893: without a mission they keep off the course, and off one the user minds.
fn navigator(t: &mut Thinking<'_, '_>, p: &mut Person) -> Result<(), SohError> {
    if !has_power(t) {
        return Ok(());
    }
    if t.w.ship.works.mission.stands().is_some() && !user_at(t.w.ship, t.places, Work::Navigator) {
        orders::navigate(t);
    }
    stay_idle(t, p)
}

/// OperatePilotConsole, :16600-16948: they start the ship, keep the air in, and fly it by the mission (pilot.rs) or hold it where it is.
fn pilot(t: &mut Thinking<'_, '_>, p: &mut Person) -> Result<(), SohError> {
    let can_turn = has_power(t);
    let (now, who) = (t.w.now, t.who);
    if !user_at(t.w.ship, t.places, Work::Helm) {
        let may_leave = super::crew::may_leave(t);
        // A target that stands still is in nobody's way but theirs who are ordered to attack it.
        let quarry = if t.gunnery.against_a_crew() || t.w.ship.works.mission.stands() == Some(ShipOrder::Attack) { attack::quarry(t.gunnery, t.w.ship, now) } else { None };
        let (ship, o) = (&mut *t.w.ship, t.w.outside);
        if ship.power.is_new {
            start_new(ship, p, can_turn);
            thinks_fast(ship, p, now);
            return Ok(());
        }
        // Thin air outside and in here, or thick (:16672-16698).
        let inside = p.body.around.air_density;
        let bad = (o.air_density < 0.15 && inside < 0.2) || (o.air_density > 0.85 && inside > 0.8);
        if bad && ship.any_hull_door_open() && ship.power.life_support {
            ship.close_hull_doors();
        }
        if fight::ENEMY {
            attack::hears_lock_on(ship, who, now);
        }
        let mission = &ship.works.mission;
        if mission.waypoint.is_some() || mission.stands().is_some_and(|order| order != ShipOrder::Stay) {
            ship.unmoor();
        }
        let mission = &ship.works.mission;
        if ship.works.moored {
            hold_moored(ship, o, can_turn);
        } else if ship.works.of.station {
            hold_station(ship, can_turn, who, now);
        } else if mission.waypoint.is_some() || mission.stands().is_some() {
            let thinks_ms = if in_a_hurry(ship) { fast_ms(p) } else { rests_ms(p) };
            AtHelm { ship, outside: o, quarry, who, left_handed: p.wants.left_handed, may_leave, thinks_ms, now, comes_round: COMES_ROUND }.fly();
        } else {
            hold_position(ship, o, who, now);
        }
    }
    let fast = thinks_fast(t.w.ship, p, now);
    // One who thinks that fast looks round once every odd second.
    if can_turn && (!fast || (now / 1000 % 2 == 1 && now / 1000 != (now - now.min(fast_ms(p))) / 1000)) {
        // It leaves `think_at` alone.
        stay_idle(t, p)?;
    }
    Ok(())
}

/// The pilot of a ship that moves, with power, thinks again this soon (ThinkRateForPose, :10483-10497, for rank 1 as in `mind::rate_ms`, and 1 as there).
pub(super) fn fast_ms(p: &Person) -> Ms {
    Ms::from(p.wants.acuity) * 10 + 70 + 1
}

fn in_a_hurry(ship: &Ship) -> bool {
    !ship.works.motion.at_rest && ship.power.on()
}

/// UpdateThinkRate at the helm. Whether they are in a hurry; else `mind::rests_ms` has when they think again.
fn thinks_fast(ship: &Ship, p: &mut Person, now: Ms) -> bool {
    let fast = in_a_hurry(ship);
    if fast {
        p.wants.think_at = now + fast_ms(p);
    }
    fast
}

/// A ship that was never used, a step a thought: the plant, the light over the helm, the drive, which ends its being new (:16640-16669).
fn start_new(ship: &mut Ship, p: &Person, can_turn: bool) {
    if !ship.power.plant_on && ship.works.fuel > 0.0 {
        ship.turn_plant(true);
    } else if can_turn {
        let room = super::crew::room_of(&p.body);
        match room.and_then(|name| ship.lights.get_mut(&name)).filter(|l| **l != InteriorLight::Bright) {
            Some(light) => *light = InteriorLight::Bright,
            None => {
                ship.set_drive(Drive::On);
                ship.kill_throttles();
            }
        }
    }
}

/// Turns the drive to another state, with the throttles closed, as they always do it.
pub(super) fn drive_to(ship: &mut Ship, to: Drive) {
    if ship.works.drive != to {
        ship.set_drive(to);
        ship.kill_throttles();
    }
}

/// :16745-16785: all off once it lies still.
fn hold_moored(ship: &mut Ship, o: &Outside, can_turn: bool) {
    if ship.works.motion.at_rest {
        if ship.works.drive != Drive::Off {
            drive_to(ship, Drive::Off);
        } else {
            ship.turn_plant(false);
        }
    } else if !ship.on_ground(o) {
        if !ship.power.plant_on && ship.works.fuel > 0.0 {
            ship.turn_plant(true);
        } else if can_turn {
            drive_to(ship, Drive::On);
        }
    }
}

/// :16786-16815: a station's plant and drive are always on, and it stands.
fn hold_station(ship: &mut Ship, can_turn: bool, who: usize, now: Ms) {
    if !ship.power.plant_on && ship.works.fuel > 0.0 {
        ship.turn_plant(true);
    } else if can_turn {
        if ship.works.drive != Drive::On {
            drive_to(ship, Drive::On);
        } else if !ship.works.motion.at_rest {
            ship.kill_throttles();
            brake(ship, who, now);
        }
    }
}

/// PilotHoldPosition, :5369-5531: on the ground gear down and the drive off, the plant as it is; else gear up, plant on, the ship stopped, in the air leveled, and the drive on hold.
///
/// **The throttle stays where the user left it** as long as the drive needn't be switched: "a person might have set the throttle and left the console". With a mission they close it.
/// Left out: that they fly out of the way of a wormhole (:5533-5594), as Preview has none near.
pub(super) fn hold_position(ship: &mut Ship, o: &Outside, who: usize, now: Ms) {
    let mission = &mut ship.works.mission;
    mission.on_approach = false;
    if mission.stands().is_some() {
        ship.kill_throttles();
    }
    end_warp(ship, who, WarpOff::FullStop, None, now);
    if o.in_atmosphere && ship.on_ground(o) {
        put_gear(ship, true);
        if !moves(&ship.works.motion) {
            drive_to(ship, Drive::Off);
        } else if ship.works.drive != Drive::On {
            drive_to(ship, Drive::On);
        } else {
            brake(ship, who, now);
        }
        return;
    }
    put_gear(ship, false);
    if !ship.power.plant_on {
        ship.turn_plant(true);
    } else if o.in_atmosphere {
        match ship.works.drive {
            Drive::Hold => {}
            Drive::Off => drive_to(ship, Drive::On),
            Drive::On => {
                let [pitch, roll] = lies(&o.up).map(|a| if a.abs() < DEG2RAD { 0.0 } else { a });
                turn_by(ship, [pitch, roll, 0.0], who, now);
                brake(ship, who, now);
                if pitch == 0.0 && roll == 0.0 {
                    drive_to(ship, Drive::Hold);
                }
            }
        }
    } else if !moves(&ship.works.motion) {
        ship.set_drive(Drive::Hold);
        ship.kill_throttles();
    } else if ship.works.drive != Drive::On {
        drive_to(ship, Drive::On);
    } else {
        // In space they don't level it.
        turn_by(ship, [0.0; 3], who, now);
        brake(ship, who, now);
    }
}

/// DoShipDisengageFTLDrive (:23997-24070) of a warp drive that is hot: DischargeFTLDrive (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:4874-4892), and the ship stands at once. They say so, and where to when that is given.
pub(super) fn end_warp(ship: &mut Ship, who: usize, why: WarpOff, to: Option<Goal>, now: Ms) {
    let Some(drive) = ship.works.of.warp.filter(|id| ship.ftl_hot(*id)) else { return };
    ship.works.stop(now);
    if let Some(f) = ship.works.ftl.get_mut(&drive).filter(|f| f.power == FtlPower::On) {
        f.commit = ftl::DISCHARGE_1;
    }
    ship.works.mission.say(who, Word::WarpOff { why, to }, now);
}

/// DoShipLandingGear, :23882-23890.
pub(super) fn put_gear(ship: &mut Ship, down: bool) {
    if ship.states.gear_down() != down {
        ship.states.gear_up_or_down();
    }
}

/// DoShipBrakeState, :23897-23904, on each way it goes.
pub(super) fn brake(ship: &mut Ship, who: usize, now: Ms) {
    let [across, ahead, up] = ship.works.motion.speed.map(|v| v != 0.0);
    helm::obey(ship, who, &Orders { brakes: Some([ahead, across || up]), ..Orders::default() }, now);
}

/// RollPitchYaw (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:19489-19505): the ship turns by these angles, about x, y and z, as fast as it can. None at all ends a turn.
pub(super) fn turn_by(ship: &mut Ship, pitch_roll_yaw: Vec3, who: usize, now: Ms) {
    helm::obey(ship, who, &Orders { to_turn: Some(pitch_roll_yaw), ..Orders::default() }, now);
}

/// Pitch and roll as FlightInstruments has them (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:7159-7179), by the way up there (`Outside::up`).
pub(super) fn lies(up: &Vec3) -> [f64; 2] {
    // The ship's bow against the way up, and the way up in the ship's own frame.
    let [x, bow, z] = *up;
    // The game's own arc tangent: with the bow straight up or down it is 0, whatever the last bits of x and z say.
    let roll = PI / 2.0 - arc_tangent(x, z);
    [-asin(bow.clamp(-1.0, 1.0)), if roll > PI { roll - PI * 2.0 } else { roll }]
}

/// DaAtom::IsMoving (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.h:2902-2915): by more than a foot a second on one axis.
pub(super) fn moves(m: &Motion) -> bool {
    !m.at_rest && m.speed.iter().any(|v| v.abs() > 1.0)
}

/// The crew list has the last so many.
const TOLD: usize = 20;

/// For the crew list: the one who thinks set back what the user had set.
fn undid(t: &mut Thinking<'_, '_>, what: Undid) {
    let now = t.w.now;
    let undone = &mut t.w.ship.works.undone;
    undone.push((t.who, what, now));
    if undone.len() > TOLD {
        undone.remove(0);
    }
}

// ------------------------------------------------------------------ why they don't

/// What keeps the crew from their duty. The words are the page's.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kept {
    /// Of the whole ship: no charge, and its plant is off. In space and in the air a pilot or an engineer turns it on; on the ground only the user.
    PlantOff,
    /// No charge: the plant is on, and its fuel is gone.
    NoFuel,
    /// No charge: the plant is on and gives nothing, or not yet.
    NotCharged,
    /// Plant or drive have drifted from their best, and nobody is at an engineer's station to bring them back.
    NoEngineer,
    /// Of one of them: they wait for a charge.
    WaitsForCharge,
    /// The user sits at a station of the same kind, so they leave it alone.
    UserHasIt,
    /// The system gets no power, or the ship hasn't got it: its number in `checks::data::sys`.
    Dead(u8),
    /// The shields stay off to save the last of the fuel.
    SavesFuel,
    /// The ship is moored, so this stays off.
    Moored,
    /// A gunner without sensors.
    Blind,
    /// The air is bad and this door is jammed: they leave their station to close it.
    JammedDoor(PartId),
}

/// Why crew don't do their duty now, for the crew list; None in place of a person for the whole ship. It asks the same as they do, and is worked out when the list is.
pub fn kept(ship: &Ship, places: &Places, people: &[Person]) -> Vec<(Option<usize>, Kept)> {
    let mut out = vec![];
    if !super::stations::OPEN {
        return out;
    }
    let w = &ship.works;
    if !ship.power.on() {
        let why = if !ship.power.plant_on {
            Kept::PlantOff
        } else if w.fuel <= 0.0 && !w.of.solar {
            Kept::NoFuel
        } else {
            Kept::NotCharged
        };
        out.push((None, why));
    }
    let seated = |p: &Person| p.wants.seat.and_then(|id| places.station(id)).map(|s| (s.part, s.work));
    let mans = |work: Work| user_at(ship, places, work) || people.iter().filter_map(seated).any(|s| s.1 == work);
    let drifted = w.plant_skew.at != 0 || w.acceleration_skew.at != 0 || w.turn_skew != [0; 2];
    if drifted && !mans(Work::Engineer) {
        out.push((None, Kept::NoEngineer));
    }
    let jammed = jammed_door(ship);
    for (who, p) in people.iter().enumerate() {
        let for_door = p.wants.orders.iter().any(|(o, _)| matches!(o, Order::CloseDoor(_)));
        let why = match (jammed, seated(p)) {
            (Some(door), _) if for_door => Some(Kept::JammedDoor(door)),
            (_, Some((part, work))) => kept_at(ship, places, part, work),
            _ => None,
        };
        out.extend(why.map(|k| (Some(who), k)));
    }
    out
}

fn kept_at(ship: &Ship, places: &Places, part: PartId, work: Work) -> Option<Kept> {
    let w = &ship.works;
    if user_at(ship, places, work) && !matches!(work, Work::Command | Work::Medic | Work::Turret | Work::Guard | Work::Transporter) {
        return Some(Kept::UserHasIt);
    }
    if !ship.power.on() && matches!(work, Work::FireControl | Work::Navigator | Work::Sensor | Work::Shield) {
        return Some(Kept::WaitsForCharge);
    }
    let dead = |system: u8| (w.takes(system) == 0).then_some(Kept::Dead(system));
    match work {
        Work::Helm => dead(sys::MANEUVER_DRIVE),
        Work::Sensor => dead(sys::SENSOR).or(w.moored.then_some(Kept::Moored)),
        Work::Shield => dead(sys::SHIELD).or(w.moored.then_some(Kept::Moored)).or(low_on_fuel(ship).then_some(Kept::SavesFuel)),
        Work::FireControl if w.system_of(SysId { system: sys::WEAPON, which: part }).is_none_or(|s| s.takes == 0) => Some(Kept::Dead(sys::WEAPON)),
        Work::FireControl => (!ship.sensors_work()).then_some(Kept::Blind),
        _ => None,
    }
}

// By hand from the lines cited above.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview::outside::Setting;
    use crate::preview::ship::Power;
    use crate::preview::states::ShipStates;
    use crate::preview::works::{Figures, Skew, System, Works};
    use std::collections::BTreeMap;

    fn ship() -> Ship {
        let system = |place: usize, system: u8| System { id: SysId { system, which: PartId(0) }, module: 0, quality: 128, hits: 10, health: 10, health_max: 10, feeds: Some(place), overclocked: false, takes: 10 };
        let mut works = Works::none();
        works.of = Figures { capacitor_max: 100.0, fuel_max: 1000.0, plant_hits: 5, ..Figures::default() };
        works.systems = vec![system(0, sys::MANEUVER_DRIVE), system(1, sys::SENSOR), system(2, sys::SHIELD)];
        works.fuel = 1000.0;
        let power = Power { capacitor: 50.0, plant_on: false, is_new: false, assumed: false, life_support: true, gravity_module: true };
        Ship { states: ShipStates::default(), lifts: vec![], calls: vec![], lifts_moved: 0, lights: BTreeMap::new(), air: BTreeMap::new(), power, works, user_at: None, user_as: None, mass: 1e6, next_second: 0 }
    }

    #[test]
    fn the_relay_is_set_back_one_thing_a_thought_and_a_link_to_another_system_stays() {
        let mut s = ship();
        s.set_shunt(5, true);
        s.set_shunt(2, true);
        s.disconnect(1);
        s.disconnect(0);
        s.connect(0, 2);
        s.overclock(2, true);
        let undone: Vec<_> = std::iter::from_fn(|| tune_relay(&mut s, true)).collect();
        let id = |system| SysId { system, which: PartId(0) };
        assert_eq!(undone, [Undid::Shunt(2), Undid::Shunt(5), Undid::Link(id(sys::SENSOR)), Undid::Overclock(id(sys::SHIELD))]);
        assert_eq!(s.works.systems.iter().map(|x| x.feeds).collect::<Vec<_>>(), [Some(2), Some(1), Some(2)]);
    }

    #[test]
    fn the_engineer_brings_each_drift_a_step_back_where_its_system_is_on() {
        let mut s = ship();
        (s.works.plant_skew.at, s.works.acceleration_skew.at, s.works.turn_skew) = (3, -7, [2, 0]);
        s.power.plant_on = true;
        tune(&mut s);
        assert_eq!((s.works.plant_skew, s.works.acceleration_skew.at, s.works.turn_skew), (Skew { at: 2, lasts: 5 }, -7, [2, 0]));
        s.set_drive(Drive::Hold);
        tune(&mut s);
        assert_eq!((s.works.plant_skew.at, s.works.acceleration_skew, s.works.turn_skew, s.works.turn_skew_lasts), (1, Skew { at: -6, lasts: 5 }, [1, 0], 5));
    }

    #[test]
    fn a_pilot_without_orders_starts_a_ship_in_space_and_turns_the_drive_off_on_the_ground() {
        let mut s = ship();
        let space = Outside::of(Setting::Space, None);
        hold_position(&mut s, &space, 0, 0);
        assert_eq!((s.power.plant_on, s.works.drive), (true, Drive::Off));
        hold_position(&mut s, &space, 0, 0);
        assert_eq!(s.works.drive, Drive::Hold);
        s.power.plant_on = false;
        s.works.of.lowest = [Some(-10.0); 2];
        hold_position(&mut s, &Outside::of(Setting::Ground, Some(-10.0)), 0, 0);
        assert_eq!((s.power.plant_on, s.works.drive), (false, Drive::Off));
    }

    #[test]
    fn in_the_air_the_drive_goes_on_and_then_holds_once_the_ship_lies_level() {
        let mut s = ship();
        s.power.plant_on = true;
        let air = Outside::of(Setting::Air, None);
        hold_position(&mut s, &air, 0, 0);
        assert_eq!(s.works.drive, Drive::On);
        // Bow up by 30 degrees.
        s.works.motion = air.rests();
        s.works.motion.attitude = crate::model::mat4::rotation(&[1.0, 0.0, 0.0], 30.0).unwrap();
        let [pitch, roll] = lies(&air.seen_from(s.works.motion.lies()).up);
        assert!((pitch + 30.0 * DEG2RAD).abs() < 1e-9 && roll.abs() < 1e-9);
    }

    #[test]
    fn shields_are_up_but_for_the_last_fuel_and_want_of_power() {
        let mut s = ship();
        assert_eq!(shields_wanted(&s).0, Shields::Up);
        s.works.fuel = 19.0;
        assert_eq!(shields_wanted(&s).0, Shields::Off);
        s.works.of.solar = true;
        assert_eq!(shields_wanted(&s).0, Shields::Up);
        s.disconnect(2);
        assert_eq!(shields_wanted(&s).0, Shields::Off);
    }
}
