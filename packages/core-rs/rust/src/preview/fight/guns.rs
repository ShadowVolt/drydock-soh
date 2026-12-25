// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Turrets that fire, by the user in the seat or by one of the crew (DaVessel::FireTurret, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:5745-6030, of which a line number alone is). Where a turret
//! points and what its muzzle is, is checks/turret_fire.rs's; nothing of it is written again here.

use super::arms::{lens_range_ft, sort_of, Barrel, Loads, Sort, Weapon};
use super::meet::{Met, On};
use super::party::{says_hit, Party};
use super::thrown::{self, Thrown};
use super::told::{By, Came, ShotId, Why};
use super::{Field, Gunnery, Ray, Who};
use crate::checks::calc::FEET_PER_MOON_ORBIT;
use crate::checks::data::{cid, quality_boost_f, sys};
use crate::checks::rounds::Round;
use crate::checks::turret_fire::{muzzle_at, turret_facts, Muzzle, Pose};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::format::units::FEET_PER_METER;
use crate::js::jsmath::cbrt;
use crate::js::jsnum::fround;
use crate::model::state_parts::{decode_turret, TurretBody};
use crate::preview::asks::Asks;
use crate::preview::given::Ms;
use crate::preview::ship::Ship;
use crate::preview::works::SysId;
use crate::vec3::{add_scaled, distance, dot, length, sub, Vec3};
use std::sync::Arc;

/// A shot's line begins so far past the muzzle, ft (:5799).
const PAST_MUZZLE_FT: f64 = 3.0;
/// The question whether a person could walk through what was met goes so far past it, ft (:5823-5826).
const PAST_HIT_FT: f64 = 1.0;
/// No weapon fires for so long after the cloak went off (c_CloakWeaponLockMs, davessel.h:1662).
const CLOAK_HOLDS_MS: Ms = 3_000;
/// AttackRange (util/audef.h:1457-1460): how far the crew fire what flies.
pub const ATTACK_RANGE_FT: f64 = FEET_PER_MOON_ORBIT * 2.0;
/// The same of shells in air: "5 sec lifetime at 500 fps" (dasentient.cpp:4617-4626).
pub const SHELLS_IN_AIR_FT: f64 = 5.0 * 500.0;

/// A turret of the ship whose copy and works are asked.
pub struct Gun<'d> {
    pub id: PartId,
    pub body: &'d TurretBody,
    pub module: u16,
    pub quality: u8,
    /// Whether it gets power and has a hit point left.
    pub works: bool,
    /// Its points say where its shots go (`turret_facts`).
    pub readable: bool,
}

impl<'d> Gun<'d> {
    /// None for a part that is no turret of this ship's.
    pub fn of(copy: &'d Arc<Design>, ship: &Ship, id: PartId) -> Result<Option<Gun<'d>>, SohError> {
        let Some((part, s)) = copy.parts.held(id).zip(ship.works.system_of(SysId { system: sys::TURRET, which: id })) else { return Ok(None) };
        let readable = turret_facts(copy, id, s.quality.into())?.problem.is_none();
        Ok(Some(Gun { id, body: decode_turret(part)?, module: s.module, quality: s.quality, works: s.takes > 0 && s.health > 0, readable }))
    }
    pub fn is_beam(&self) -> bool {
        self.module == cid::ENERGY_WEAPON_TURRET_MODULE
    }
    /// As far as the crew fire it (dasentient.cpp:4612-4626), a float there. A beam: TurretRange by the turret's own quality, and in space as the game has it there (dasc.cpp:11939-11947),
    /// whatever lens is in it.
    pub fn crew_range_ft(&self, in_air: bool) -> f64 {
        fround(match self.module {
            cid::ENERGY_WEAPON_TURRET_MODULE => 1000.0 * FEET_PER_METER * quality_boost_f(self.quality.into()) * if in_air { 1.0 } else { 6.0 },
            cid::BALLISTIC_WEAPON_TURRET_MODULE if in_air => SHELLS_IN_AIR_FT,
            _ => ATTACK_RANGE_FT,
        })
    }
}

/// CloakAllowsWeaponFire (:20327-20337): a trigger ends the cloak, and then nothing fires for 3 s.
pub(super) fn cloak_allows(ship: &mut Ship, now: Ms) -> bool {
    ship.uncloak(now);
    !cloak_stops(ship, now)
}
/// The same question without a trigger.
pub(super) fn cloak_stops(ship: &Ship, now: Ms) -> bool {
    ship.works.cloaked || ship.works.decloaked.is_some_and(|t| now.saturating_sub(t) < CLOAK_HOLDS_MS)
}
/// Distance2 of two places.
pub(super) fn apart2(a: &Vec3, b: &Vec3) -> f64 {
    let way = sub(a, b);
    dot(&way, &way)
}
/// CloakDetectRadius (:20133-20139): under a cloak a ship is seen from no farther than this by one whose sensors see `sees_ft` far, by its size and its shield's quality. None without a cloak that is on. Worked out in floats, as in the game.
pub fn cloaked_from_ft(p: &Party<'_>, sees_ft: f32) -> Option<f64> {
    let Party::Crewed(c) = p else { return None };
    if !c.ship.works.cloaked {
        return None;
    }
    let volume = c.known.map_or(1.0, |k| f64::from(k.volume)).max(1.0);
    let size = (cbrt(volume / 1000.0) as f32).min(10.0).max(0.5);
    let quality = c.ship.works.system(sys::SHIELD).map_or(0, |s| s.quality);
    let cloak = (quality_boost_f(quality.into()) as f32).max(0.5);
    Some(((0.05 * sees_ft.max(0.0)).min(25_000.0) * size / cloak).max(2_000.0).into())
}
/// CloakHidesAt (davessel.h:1684-1690): whether its cloak hides a ship from one so far off, in ft². **The one rule for gunners, bays, sensors, missiles, pilots and officers** (attack.rs `Quarry`).
pub(super) fn hidden(p: &Party<'_>, far2: f64, sees_ft: f32) -> bool {
    cloaked_from_ft(p, sees_ft).is_some_and(|r| far2 > r * r)
}

/// What a gunner does with all that flies at hand beside the ships. None of it is there for them but in a fight against a crew.
pub(super) fn with_flying<'a, T>(g: &mut Gunnery<'a>, f: impl FnOnce(&mut Gunnery<'a>, &[Thrown]) -> T) -> T {
    let flying = std::mem::take(&mut g.fight.thrown);
    let out = f(g, if g.against_a_crew() { &flying } else { &[] });
    g.fight.thrown = flying;
    out
}

/// Their own ship is.
pub(super) fn stunned(g: &Gunnery<'_>, now: Ms) -> bool {
    g.can.as_ref().is_some_and(|o| o.hurt.stun.is_on(now))
}

/// What is in a turret; None for one with nothing chosen for it.
pub(super) fn round_in(loads: &Loads, turret: PartId) -> Option<(Round, Sort, Barrel)> {
    let round = loads.round(turret)?;
    let sort = sort_of(round.cid)?;
    Some((round, sort, *loads.turrets.get(&turret)?))
}

impl Barrel {
    /// AuOrdnance::CanFire's clock (atom/systems/auordnance.cpp:128-203).
    pub fn is_ready(&self, sort: Sort, now: Ms) -> bool {
        self.fired.is_none_or(|t| now.saturating_sub(t) >= sort.between_ms())
    }
}

/// ReloadTurret (:2359-2420) of an empty one. A beam's takes a unit of a capacitor that has more than one. **A load starts the clock as a shot does** (AuOrdnance::Reload and Load), so the pull that loads fires nothing.
pub(super) fn load(loads: &mut Loads, ship: &mut Ship, turret: PartId, sort: Sort, now: Ms) -> Result<(), Why> {
    if sort == Sort::Beam {
        if ship.power.capacitor <= 1.0 {
            return Err(Why::NoCharge);
        }
        ship.discharge(1.0);
    }
    loads.turrets.insert(turret, Barrel { left: sort.a_load(), fired: Some(now) });
    Ok(())
}

/// A shot's line in the ship's frame: from 3 ft past the muzzle to `range_ft` from it.
fn line(m: &Muzzle, range_ft: f64) -> [Vec3; 2] {
    [PAST_MUZZLE_FT, range_ft].map(|ft| add_scaled(&m.at, &m.dir, ft))
}

/// A turret's beam: what it meets, and where it ends in the world's frame.
pub(super) struct Beam {
    pub ship: Option<(Who, Met)>,
    /// Or what flies, by its place in `flying`.
    pub body: Option<usize>,
    pub end: Vec3,
}

/// What a beam from a gun of `me` meets, and where it ends in the world's frame (:5805-5838). When it is their own hull, and a person could walk from the start to a foot past the place, it is looked at again without the ship.
/// That second look is the ship's and not the gunner's, and a ship sees nothing that flies.
pub(super) fn beam_meets(field: &Field<'_>, me: Who, m: &Muzzle, range_ft: f64, flying: &[Thrown]) -> Result<Beam, SohError> {
    let lies = field.lies(me);
    let [start, end] = line(m, range_ft);
    let (from, to) = (lies.place_out(&start), lies.place_out(&end));
    let mut first = field.meets(&from, &to, None)?;
    if let Some((which, end)) = thrown::on_line(flying, &from, &first.map_or(to, |x| x.2)) {
        return Ok(Beam { ship: None, body: Some(which), end });
    }
    if let Some((_, Met { at, on: On::Part(_) }, _)) = first.filter(|x| x.0 == me) {
        let way = sub(&at, &start);
        let far = length(&way);
        let past = if far > 0.0 { add_scaled(&at, &way, PAST_HIT_FT / far) } else { at };
        let walks = field.crewed(me).map(|(ship, asks)| asks.blocked(&ship.states, &start, &past)).transpose()?.is_some_and(|b| b.is_none());
        if walks {
            first = field.meets(&from, &to, Some(me))?;
        }
    }
    Ok(Beam { ship: first.map(|(who, met, _)| (who, met)), body: None, end: first.map_or(to, |x| x.2) })
}

/// Whether the other ship is the first thing between the muzzle and `aim`, a place of the world, both ships asked, and what flies; else the part of their own that is, where it is that (dasentient.cpp:4793-4806). `from`: the muzzle, which the 3 ft are added to.
pub(super) fn sees(field: &Field<'_>, me: Who, m: &Muzzle, aim: &Vec3, flying: &[Thrown]) -> Result<Result<(), Option<PartId>>, SohError> {
    let from = field.lies(me).place_out(&add_scaled(&m.at, &m.dir, PAST_MUZZLE_FT));
    Ok(match field.meets(&from, aim, None)? {
        Some((_, _, at)) if thrown::on_line(flying, &from, &at).is_some() => Err(None),
        Some((who, ..)) if who != me => Ok(()),
        Some((_, Met { on: On::Part(part), .. }, _)) => Err(Some(part)),
        _ => Err(None),
    })
}

/// The same of a body that flies, by its place in `flying`: neither a ship nor another body before it.
pub(super) fn sees_body(field: &Field<'_>, me: Who, m: &Muzzle, which: usize, flying: &[Thrown]) -> Result<bool, SohError> {
    let Some(t) = flying.get(which) else { return Ok(false) };
    let from = field.lies(me).place_out(&add_scaled(&m.at, &m.dir, PAST_MUZZLE_FT));
    Ok(field.meets(&from, &t.lies.place, None)?.is_none() && thrown::on_line(flying, &from, &t.lies.place).is_some_and(|x| x.0 == which))
}

/// A pull of the trigger, which may come at every tick while it is held. `Ok(None)`: it isn't time for the next shot yet, or the pull loaded the gun, which nobody is told.
///
/// 1. What stops it, in the game's order: stunned, cloaked, no power to the turret (`Why::Dead`), no rounds. An empty one is loaded (`load`). In the game that is so of a beam's alone (:5776-5794), and the rest are loaded by hand or by their gunner: ours, as there is no hold to run out.
/// 2. The line begins 3 ft past the muzzle, by `Works::turrets`' pose.
/// 3. A beam: to its **lens's** range from the muzzle, over both ships (`beam_meets`), and what it meets is hit at once. **The doors stand as they stand,** where turret_fire's red cross counts them as shut. The crew don't fire where it would hit their own ship (`avoidFriends`, :5848-5872).
/// 4. The rest: `thrown::leave`, and it ignores its own ship from then on. A missile seeks the **origin** of the target if that is within AttackRange, wherever the gun points (:5964-5975, :14559-14586).
///
/// The shot goes into the list, its end too for a beam, and what is seen of it into `Fight::shown`.
///
/// **A beam can meet what flies before any ship** (`thrown::shot_at`). The user's takes whatever is there; the crew's fires only where that is what they aimed at (:5847-5876, `fire_at`).
pub fn fire(g: &mut Gunnery<'_>, ship: &mut Ship, asks: &dyn Asks, turret: PartId, by: By, now: Ms) -> Result<Result<Option<ShotId>, Why>, SohError> {
    fire_at(g, ship, asks, turret, by, None, now)
}

/// `at_body`: the body one of the crew aims at, by its place in `Fight::thrown`; None for a ship, and for the user.
pub(super) fn fire_at(g: &mut Gunnery<'_>, ship: &mut Ship, asks: &dyn Asks, turret: PartId, by: By, at_body: Option<usize>, now: Ms) -> Result<Result<Option<ShotId>, Why>, SohError> {
    let (copy, me) = (g.guns.copy.clone(), g.me);
    let Some(gun) = Gun::of(&copy, ship, turret)? else { return Ok(Err(Why::CantTell)) };
    if stunned(g, now) {
        return Ok(Err(Why::Stunned));
    }
    if !cloak_allows(ship, now) {
        return Ok(Err(Why::Cloaked));
    }
    if !gun.works {
        return Ok(Err(Why::Dead));
    }
    if !gun.readable {
        return Ok(Err(Why::CantTell));
    }
    let Some((round, sort, barrel)) = round_in(&g.guns.loads, turret) else { return Ok(Err(Why::NoRounds)) };
    if barrel.left == 0 {
        return Ok(load(&mut g.guns.loads, ship, turret, sort, now).map(|()| None));
    }
    if !barrel.is_ready(sort, now) {
        return Ok(Ok(None));
    }

    let pose = ship.works.turrets.get(&turret).copied().unwrap_or(Pose { turn: 0.0, tilt: 0.0 });
    let muzzle = muzzle_at(gun.body, &pose);
    let quality = g.guns.loads.quality;
    let (cid, lies) = (round.cid, ship.works.motion.lies());
    let shot = if sort == Sort::Beam {
        let range = lens_range_ft(quality);
        let Beam { ship: met, body, end } = with_flying(g, |g, flying| beam_meets(&g.field(ship, asks, None, now), me, &muzzle, range, flying))?;
        if let (By::Crew(..), Some((_, m))) = (by, met.as_ref().filter(|x| x.0 == me)) {
            return Ok(Err(Why::Blocked(if let On::Part(part) = m.on { Some(part) } else { None })));
        }
        if matches!(by, By::Crew(..)) && body.is_some() && body != at_body {
            return Ok(Err(Why::Blocked(None)));
        }
        let shot = g.fight.told.fired(turret, by, (cid, 1, quality), now);
        let weapon = Weapon::of(&round, quality, 1, range, true);
        let (came, hits) = match (met, body) {
            (_, Some(which)) => {
                // Out of the list for the while: its own blast doesn't find it.
                let mut t = g.fight.thrown.remove(which);
                let flying = t.shot;
                match thrown::shot_at(&mut t, &weapon, me, &end, &mut g.field(ship, asks, None, now))? {
                    None => g.fight.thrown.insert(which, t),
                    Some(e) => thrown::ended(g.fight, &t, e, now),
                }
                (Came::Stopped { flying }, vec![])
            }
            (Some((who, m)), _) => (Came::Met { who, on: m.on }, g.field(ship, asks, Some(by), now).hit(who, &weapon, m.on)?.into_iter().collect()),
            _ => (Came::Nothing, vec![]),
        };
        // Of a turret's beam they say only that it was the end of a ship (davessel.cpp:5898-5923).
        if hits.iter().any(|h| h.ended.is_some()) {
            says_hit(ship, g.target_name(), &hits, now);
        }
        g.fight.told.ended(shot, came, hits, now);
        g.fight.shown.rays.push(Ray { shot, from: lies.place_out(&muzzle.at), to: end, round: cid, count: 1 });
        shot
    } else {
        let [from, _] = line(&muzzle, 0.0);
        let (at, sees_ft) = (lies.place_out(&from), ship.works.sensor_range());
        let seeks = g.target().filter(|p| sort.is_missile() && distance(&p.lies().place, &at) < ATTACK_RANGE_FT && !hidden(p, apart2(&p.lies().place, &at), sees_ft)).map(|_| [0.0; 3]);
        let shot = g.fight.told.fired(turret, by, (cid, 1, quality), now);
        let weapon = Weapon::of(&round, quality, 1, 0.0, false);
        g.fight.thrown.push(thrown::leave(shot, by, weapon, sort, &lies, &ship.works.motion.speed, &from, &muzzle.dir, seeks, now)?);
        shot
    };
    g.guns.loads.turrets.insert(turret, Barrel { left: barrel.left - 1, fired: Some(now) });
    if sort == Sort::Beam && barrel.left == 1 {
        // The next hundred at once, if there is the power (:5946). If not, the next pull says so.
        let _ = load(&mut g.guns.loads, ship, turret, sort, now);
    }
    Ok(Ok(Some(shot)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_loaded_gun_waits_as_one_that_fired_and_an_unfired_one_doesnt() {
        assert!(Barrel { left: 1, fired: None }.is_ready(Sort::Beam, 0));
        let b = Barrel { left: 100, fired: Some(1_000) };
        assert!(!b.is_ready(Sort::Beam, 1_399) && b.is_ready(Sort::Beam, 1_400) && !b.is_ready(Sort::LargeMissile, 1_999));
    }

    #[test]
    fn a_shot_begins_three_feet_past_the_muzzle_and_ends_by_its_range_from_the_muzzle() {
        assert_eq!(line(&Muzzle { at: [0.0, 10.0, 0.0], dir: [0.0, 1.0, 0.0] }, 100.0), [[0.0, 13.0, 0.0], [0.0, 110.0, 0.0]]);
    }
}
