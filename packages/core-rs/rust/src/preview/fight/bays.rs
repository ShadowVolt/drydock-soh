// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Weapon bays: what they fire and how far, the trigger, and the shot two to three seconds later (DaVessel::FireBayWeapon and CycleBayWeapons, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:6033-6272,
//! :16781-17310, of which a line number alone is).
//!
//! Tractor beams and harvesters do nothing, and say so (`Why::NoWeapon`).

use super::arms::{sort_of, Sort, Weapon};
use super::guns::{apart2, cloak_allows, hidden, stunned, ATTACK_RANGE_FT, SHELLS_IN_AIR_FT};
use super::hit::HitReport;
use super::meet::On;
use super::party::{says_hit, Party};
use super::thrown;
use super::told::{By, Came, Quirk, ShotId, Why};
use super::{Field, Gunnery, Ray, Who, ENEMY};
use crate::build::crew_spots::{point_at, suffix_of};
use crate::checks::data::{cid, quality_boost_f, sys};
use crate::checks::fight::hit_chance;
use crate::checks::rounds::{round_info, Round};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::{station_layout, PartId};
use crate::format::units::FEET_PER_METER;
use crate::js::jsnum::fround;
use crate::model::body_common::body_version;
use crate::preview::asks::Asks;
use crate::preview::given::Ms;
use crate::preview::orders::Word;
use crate::preview::ship::Ship;
use crate::preview::works::{Bay, SysId, System};
use crate::vec3::{add_scaled, distance, length, sub, unit_div_or_x, Vec3};
use std::sync::Arc;

/// AuBayFired (atom/entities/base/daatom.h:243-440): a bay whose trigger was pulled. Until it is gone from `Fight::waiting` the bay can't fire again.
#[derive(Clone, PartialEq, Debug)]
pub struct Pulled {
    pub shot: ShotId,
    pub bay: PartId,
    pub by: By,
    /// Its round, how many of them, and their quality, as they were taken from the hold.
    pub round: u16,
    pub count: u32,
    pub quality: u8,
    /// The bay's emit point, and where the target was aimed at, both **in the frame of the ship that fires, of that moment** (m_EmitLoc, m_TargetLoc).
    pub from: Vec3,
    pub aim: Vec3,
    /// The same place in the target's frame: what a missile seeks (m_LocOnTarget).
    pub on_target: Vec3,
    pub at: Ms,
}

/// So long after the trigger, and then in the ship's next second (daatom.h:416-422).
pub const LEAVES_AFTER_MS: Ms = 2_000;

// ------------------------------------------------------------------ what a bay is

/// The power of a bay nobody has set (BayWeaponPowerSetting, davessel.h:519-533). A first setting made by picking a target would be 0 in the game, but only where nothing was loaded before.
pub const FULL_POWER: u8 = 40;

impl Ship {
    fn bay_mut(&mut self, bay: PartId) -> &mut Bay {
        self.works.bays.entry(bay).or_insert(Bay { power: FULL_POWER, ..Bay::default() })
    }
    /// 0 to 40.
    pub fn bay_power(&self, bay: PartId) -> u8 {
        self.works.bays.get(&bay).map_or(FULL_POWER, |b| b.power)
    }
    pub fn set_bay_power(&mut self, bay: PartId, power: u8) {
        self.bay_mut(bay).power = power;
    }
    /// SetBayWeaponTarget (davessel.h:3973): the target is this bay's, or it has none.
    pub fn aim_bay(&mut self, bay: PartId, at_target: bool) {
        self.bay_mut(bay).aimed = at_target;
    }
    pub fn is_aimed(&self, bay: PartId) -> bool {
        self.works.bays.get(&bay).is_some_and(|b| b.aimed)
    }
}

/// None for a station that is no bay.
pub(in crate::preview) fn system_of(ship: &Ship, bay: PartId) -> Option<&System> {
    ship.works.system_of(SysId { system: sys::WEAPON, which: bay })
}

/// Whether a module harvests (IsHarvesterModule).
pub fn harvests(module: u16) -> bool {
    use cid::*;
    matches!(module, ATMOSPHERE_CONDENSER_BAY_MODULE | PROSPECTOR_BAY_MODULE | SIPHON_BAY_MODULE | WILDCATTER_BAY_MODULE | PARTICLE_COLLECTOR_BAY_MODULE)
}

/// WeaponEmitLoc of a fire control station or console (data/designs/auscparts.cpp:6412-6418); the origin where it has none, as in the game.
pub fn emit_loc(copy: &Arc<Design>, bay: PartId) -> Result<Vec3, SohError> {
    let Some(p) = copy.parts.held(bay) else { return Ok([0.0; 3]) };
    let b = suffix_of(p);
    Ok(station_layout(p.ty, body_version(p), b).map(|l| point_at(b, l.emit)).transpose()?.flatten().unwrap_or([0.0; 3]))
}

/// BayWeaponCannons, BayWeaponProjectors, BayWeaponLaunchers and BayWeaponEjectorRacks (util/audef.h:2749-2778); None for a bay that has none of them.
fn barrels(module: u16, units: u32) -> Option<u32> {
    let each = match module {
        cid::BALLISTIC_WEAPON_BAY_MODULE => 10.0,
        cid::ENERGY_WEAPON_BAY_MODULE => 25.0,
        cid::WEAPON_LAUNCHER_BAY_MODULE => 90.0,
        cid::WEAPON_DEPLOYMENT_BAY_MODULE => 100.0,
        _ => return None,
    };
    Some(if units == 0 { 0 } else { (units as f32 / each).round() as u32 + 1 })
}

/// How many of all fire at a setting: whole ones, and one at least.
pub fn share(all: u32, setting: u32) -> u32 {
    (all.saturating_mul(setting + 1) / 41).max(1)
}

/// How many a bay fires at its power, 0 to 40, and what they are called there: barrels, projectors, launchers or racks (parts/dpstationweapon.cpp:1157-1213). None for a bay that isn't a weapon.
pub fn salvo(ship: &Ship, bay: PartId) -> Option<u32> {
    let s = system_of(ship, bay)?;
    Some(share(barrels(s.module, s.takes)?, ship.bay_power(bay).into()))
}

/// BayWeaponRange, ft, whatever is loaded; of all its units at once for a harvester (HarvesterBayRange), and half of that for a tractor beam (data/designs/auscdesign.h:170-173, :310-327, :910-913). A float; 0 for no bay.
pub fn range_ft(ship: &Ship, bay: PartId) -> f64 {
    let Some(bay) = system_of(ship, bay) else { return 0.0 };
    let boost = quality_boost_f(bay.quality.into());
    let spread = || (f64::from(bay.takes.max(1)) * 10.0).sqrt() * 100.0 * FEET_PER_METER * boost;
    fround(match bay.module {
        cid::TRACTOR_BEAM_BAY_MODULE => spread() / 2.0,
        m if harvests(m) => spread(),
        _ => ATTACK_RANGE_FT * boost,
    })
}

/// As far as the crew fire it, from the ship's origin: nine tenths of its range, or of AttackRange for what flies, and no farther than the sensors see (dasentient.cpp:13345-13382). The range itself comes first. Floats.
pub(super) fn crew_range_ft(ship: &Ship, bay: PartId, in_air: bool) -> [f64; 2] {
    let all = match system_of(ship, bay).map(|s| s.module) {
        Some(cid::ENERGY_WEAPON_BAY_MODULE) => range_ft(ship, bay),
        Some(cid::BALLISTIC_WEAPON_BAY_MODULE) if in_air => SHELLS_IN_AIR_FT,
        _ => fround(ATTACK_RANGE_FT),
    };
    [all, f64::from((all as f32 * 0.9).min(ship.works.sensor_range()))]
}

// ------------------------------------------------------------------ the trigger

/// The trigger, by fire control's Fire or by one of the crew. In the order of the game's panel and then of FireBayWeapon: dead, not a weapon, cloaked, stunned, still rearming, no target, no rounds; a beam's bay needs **more** in the capacitor than it takes (:6149). Power goes now; the
/// rounds are never fewer (arms.rs). The aim is the other ship's `Party::aimed_at`.
///
/// The user's bay has to have the target for its own (`works::Bay::aimed`). The crew's gets it by firing, and whoever sits down there finds it picked (:6269).
pub fn pull(g: &mut Gunnery<'_>, ship: &mut Ship, bay: PartId, by: By, now: Ms) -> Result<Result<ShotId, Why>, SohError> {
    let Some(s) = system_of(ship, bay) else { return Ok(Err(Why::NoWeapon)) };
    let (module, takes) = (s.module, s.takes);
    if takes == 0 {
        return Ok(Err(Why::Dead));
    }
    let Some(count) = salvo(ship, bay) else { return Ok(Err(Why::NoWeapon)) };
    if !cloak_allows(ship, now) {
        return Ok(Err(Why::Cloaked));
    }
    if stunned(g, now) {
        return Ok(Err(Why::Stunned));
    }
    if g.is_rearming(bay) {
        return Ok(Err(Why::Rearming));
    }
    let target = g.target().filter(|_| by != By::User || ship.is_aimed(bay));
    let Some((aim, on_target)) = target.map(|p| (p.aimed_at(), p.aim())) else { return Ok(Err(Why::NoTarget)) };
    if g.target().is_some_and(|p| hidden(p, apart2(&p.lies().place, &ship.works.motion.place), ship.works.sensor_range())) {
        return Ok(Err(Why::Hidden));
    }
    let Some(round) = g.guns.loads.rounds.get(&bay).copied() else { return Ok(Err(Why::NoRounds)) };
    if module == cid::ENERGY_WEAPON_BAY_MODULE {
        if count as f32 >= ship.power.capacitor {
            return Ok(Err(Why::NoCharge));
        }
        ship.discharge(count as f32);
    }
    let quality = g.guns.loads.quality;
    let from = emit_loc(&g.guns.copy, bay)?;
    let shot = g.fight.told.fired(bay, by, (round, count, quality), now);
    g.guns.waiting.push(Pulled { shot, bay, by, round, count, quality, from, aim: ship.works.motion.lies().place_in(&aim), on_target, at: now });
    ship.aim_bay(bay, true);
    Ok(Ok(shot))
}

// ------------------------------------------------------------------ the shot

/// The ship's second for those that were pulled long enough ago, by bay (CycleBayWeapons; at the end of DaVessel::Tock, :16103-16108). Stunned: the shot is lost, and so is one whose target is gone.
pub fn second(g: &mut Gunnery<'_>, ship: &mut Ship, asks: &dyn Asks, now: Ms) -> Result<(), SohError> {
    let (mut due, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut g.guns.waiting).into_iter().partition(|p| now.saturating_sub(p.at) >= LEAVES_AFTER_MS);
    g.guns.waiting = waiting;
    due.sort_by_key(|p| p.bay);
    for p in due {
        if g.target().is_none() {
            g.fight.told.ended(p.shot, Came::Nothing, vec![], now);
        } else if stunned(g, now) {
            g.fight.told.ended(p.shot, Came::Stunned, vec![], now);
        } else {
            match sort_of(p.round) {
                Some(Sort::Beam) => beam(g, ship, asks, &p, now)?,
                Some(sort) => throw(g, ship, &p, sort, now)?,
                None => g.fight.told.ended(p.shot, Came::Nothing, vec![], now),
            }
        }
    }
    // Its blip is gone, and with it what each bay had picked: a target made whole again is picked anew.
    if g.other.is_some() && g.target().is_none() {
        ship.works.bays.values_mut().for_each(|b| b.aimed = false);
    }
    Ok(())
}

/// The line from `from` to `aim` as the ship lies now, as far as that point and no farther, their own ship never met, and what comes of it by the game's own rule (:16861-16869).
/// Then one roll of 1,000 for all (:17124), then the range (daatom.cpp:6256), then one hit.
fn beam(g: &mut Gunnery<'_>, ship: &mut Ship, asks: &dyn Asks, p: &Pulled, now: Ms) -> Result<(), SohError> {
    let Some(round) = round_info(p.round) else { return Ok(()) };
    let range = range_ft(ship, p.bay);
    let sensors = ship.works.system(sys::SENSOR).map_or(0, |s| s.quality);
    let me = g.me;
    let e = strike(&mut g.field(ship, asks, Some(p.by), now), me, p, &round, range, sensors)?;
    if ENEMY && e.odd {
        g.fight.told.shows(p.shot, Quirk::Beam);
    }
    says_hit(ship, g.target_name(), &e.hits, now);
    g.fight.told.ended(p.shot, e.came, e.hits, now);
    g.fight.shown.rays.push(Ray { shot: p.shot, from: e.from, to: e.to, round: p.round, count: p.count });
    Ok(())
}

/// What came of a bay's beam, and its line in the world's frame.
struct Beamed {
    came: Came,
    hits: Vec<HitReport>,
    from: Vec3,
    to: Vec3,
    /// For `Quirk::Beam`.
    odd: bool,
}

/// The beam itself, with both ships as they lie now.
fn strike(field: &mut Field<'_>, me: Who, p: &Pulled, round: &Round, range: f64, sensors: u8) -> Result<Beamed, SohError> {
    let foe = me.other();
    let lies = field.lies(me);
    let (from, aim) = (lies.place_out(&p.from), lies.place_out(&p.aim));
    let met = field.meets(&from, &aim, Some(me))?;
    let (on, to) = met.map_or((On::Part(PartId(0)), aim), |(_, met, at)| (met.on, at));
    let odd = met.is_none() && field.stands(foe).and_then(|p| p.sides(field.now)).is_some_and(|s| s.any_holds());
    // The difference of both ships' ways (:16742-16743). With one that stands still it is the ship's own speed, and that in its own frame, to the last bit.
    let speed = match (field.party(foe), field.party(me)) {
        (Some(them @ Party::Crewed(_)), Some(us)) => length(&sub(&them.way(), &us.way())),
        _ => field.crewed(me).map_or(0.0, |(ship, _)| length(&ship.works.motion.speed)),
    };
    let far = distance(&from, &to);
    let chance = field.party(foe).and_then(|p| p.hurt()).map_or(0.0, |h| hit_chance(&h.of, far, range, speed, sensors.into()));
    // (int)(chance * 1000.f)
    let of_1000 = (chance as f32 * 1000.0) as i32;
    let (came, hits) = if field.dice.roll(1, 1000, 0) > of_1000 {
        (Came::Missed { chance: of_1000 as u16 }, vec![])
    } else if far > range {
        (Came::TooFar, vec![])
    } else {
        let w = Weapon::of(round, p.quality, p.count, range, false);
        (Came::Met { who: foe, on }, field.hit(foe, &w, on)?.into_iter().collect())
    };
    Ok(Beamed { odd: odd && matches!(came, Came::Met { .. }), came, hits, from, to })
}

/// One body for the volley (:17160-17258), aimed anew at the target as it lies now. Missiles seek `on_target`. **A bomb** lies where it leaves, with no speed but the ship's; its way is the ship's z, and the game's quarter turn about that is `thrown::leave`'s to add.
fn throw(g: &mut Gunnery<'_>, ship: &mut Ship, p: &Pulled, sort: Sort, now: Ms) -> Result<(), SohError> {
    let Some((round, foe)) = round_info(p.round).zip(g.other.as_ref()) else { return Ok(()) };
    let m = &ship.works.motion;
    let lies = m.lies();
    let speed = if m.at_rest { [0.0; 3] } else { m.speed };
    let way = if sort == Sort::Bomb { [0.0, 0.0, 1.0] } else { led(&sub(&lies.place_in(&foe.aimed_at()), &p.from), &speed, &lies.way_in(&foe.way()), sort.leaves_at()) };
    let weapon = Weapon::of(&round, p.quality, p.count, 0.0, false);
    g.fight.thrown.push(thrown::leave(p.shot, p.by, weapon, sort, &lies, &speed, &p.from, &way, sort.is_missile().then_some(p.on_target), now)?);
    // :17258-17308.
    let target = g.target_name();
    ship.works.mission.ship_says(Word::Away { target, round: p.round, count: p.count, sort }, now);
    Ok(())
}

/// "A firing solution that considers our movement vectors" (:17222-17245): the way to the target, less the ship's own speed for the time it takes to where the target is now at the speed it leaves with, and with the target's. All in the ship's frame.
fn led(to: &Vec3, ship_speed: &Vec3, target_speed: &Vec3, leaves_at: f64) -> Vec3 {
    let takes_s = if leaves_at > 0.0 { length(to) / leaves_at } else { 0.0 };
    let way = add_scaled(to, ship_speed, -takes_s);
    unit_div_or_x(&if *target_speed == [0.0; 3] { way } else { add_scaled(&way, target_speed, takes_s) })
}

#[cfg(test)]
#[path = "bays_recorded.rs"]
mod recorded;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setting_fires_its_share_and_one_at_least() {
        assert_eq!(barrels(cid::ENERGY_WEAPON_BAY_MODULE, 100), Some(5));
        assert_eq!(barrels(cid::ENERGY_WEAPON_BAY_MODULE, 0), Some(0));
        assert_eq!(barrels(cid::TRACTOR_BEAM_BAY_MODULE, 100), None);
        assert_eq!([share(82, 40), share(82, 0), share(5, 0), share(0, 40)], [82, 2, 1, 1]);
    }

    #[test]
    fn a_ship_that_goes_sideways_aims_against_its_way() {
        assert_eq!(led(&[0.0, 1000.0, 0.0], &[0.0; 3], &[0.0; 3], 500.0), [0.0, 1.0, 0.0]);
        // Two seconds on the way at 250 ft/s to starboard: 500 ft back to port.
        let v = led(&[0.0, 1000.0, 0.0], &[250.0, 0.0, 0.0], &[0.0; 3], 500.0);
        assert!((v[0] / v[1] + 0.5).abs() < 1e-12, "{v:?}");
        // One that goes along with it is aimed at straight, and one that crosses alone is led.
        assert_eq!(led(&[0.0, 1000.0, 0.0], &[250.0, 0.0, 0.0], &[250.0, 0.0, 0.0], 500.0), [0.0, 1.0, 0.0]);
        let v = led(&[0.0, 1000.0, 0.0], &[0.0; 3], &[250.0, 0.0, 0.0], 500.0);
        assert!((v[0] / v[1] - 0.5).abs() < 1e-12, "{v:?}");
    }

    #[test]
    fn preview_fires_from_it() {
        use crate::build::firing_point::{FireFrom, SetFiringPoint};
        use crate::build::new_part::{add_part_of_type, NewPartOptions, PartGeometry};
        use crate::format::design::DesignType;
        use crate::format::new_design::new_design;
        use crate::given::TypeOrName;
        use crate::model::change::Who;
        use crate::model::document::DesignDocument;
        use crate::model::edit::{Command, Cx, Edit};

        let d = new_design(DesignType::Spacecraft, None).unwrap();
        let at = PartGeometry::AtFacing { at: [10.0, 20.0, 5.0], facing: [0.0, -1.0, 0.0], size: None, up: None };
        let (d, told) = add_part_of_type(&d, &TypeOrName::Name("StationFireControl".into()), &at, None, &NewPartOptions::default()).unwrap();
        let station = told.ids.unwrap().added[0];
        let mut doc = DesignDocument::new(d, None).unwrap();
        let tip = [30.0, 40.0, 8.0];
        let pick = SetFiringPoint { station, to: FireFrom::Picked { at: tip, part: None } };
        doc.apply(&Command::one(Edit::internal(Arc::new(pick))), Who::USER, &mut Cx::default()).unwrap();
        assert!(distance(&emit_loc(doc.design(), station).unwrap(), &tip) < 1e-9);
    }
}
