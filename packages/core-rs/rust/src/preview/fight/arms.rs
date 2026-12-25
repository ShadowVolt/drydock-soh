// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! What is fired: its kinds with their figures, what a shot brings to a hit (AuCombatWeapon), and what each gun of the user's ship has in it. The rounds' damage is checks/rounds.rs's, their dice checks/fight.rs's.
//! Cites are OpenShoresMain@063e763 src/lib/.
//!
//! **The hold.** In the game a gun fires what the ship's hold has. Preview's has every kind of round there is, all of one quality and never fewer; which kind goes into which gun is the user's to choose (`Loads`). Without
//! a choice it is the first the crew would take there (SelectBayWeapon and ReloadTurret, atom/entities/vehicles/davessel.cpp:2230-2250, :2430-2456).

use crate::checks::data::{quality_boost_f, sys};
use crate::checks::fight::{boosted, damage_dice, DamageDice, Die, Volley};
use crate::checks::report::ShipReport;
use crate::checks::rounds::{round_info, rounds, Round, WeaponEffect};
use crate::companion::IdMap;
use crate::format::parts::PartId;
use crate::format::units::FEET_PER_METER;
use crate::js::jsnum::fround;
use crate::preview::given::Ms;
use std::collections::BTreeMap;

/// By what a round does on its way: IsEnergyWeapon, IsMissile and the like (global/world/dbcommodity.h).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sort {
    Beam,
    Shell,
    SmallRocket,
    LargeRocket,
    SmallMissile,
    LargeMissile,
    Bomb,
}

/// None for what no ship's gun fires.
pub fn sort_of(cid: u16) -> Option<Sort> {
    Some(match cid {
        309..=318 => Sort::Beam,
        11 | 306..=308 => Sort::Shell,
        67 | 297 | 301 => Sort::SmallRocket,
        68 | 298 | 302 => Sort::LargeRocket,
        55 | 299 | 303 => Sort::SmallMissile,
        56 | 300 | 304 => Sort::LargeMissile,
        12 | 320..=324 => Sort::Bomb,
        _ => return None,
    })
}

impl Sort {
    /// MaxTurretRounds (global/world/dbcommodity.h:3326): what one load is.
    pub fn a_load(self) -> u32 {
        match self {
            Sort::Beam => 100,
            Sort::Shell => 300,
            Sort::SmallRocket => 50,
            Sort::SmallMissile => 30,
            Sort::LargeRocket => 25,
            Sort::LargeMissile => 15,
            Sort::Bomb => 0,
        }
    }
    /// Between two shots of a turret (AuOrdnance::CanFire, atom/systems/auordnance.cpp).
    pub fn between_ms(self) -> Ms {
        match self {
            Sort::Beam | Sort::SmallRocket => 400,
            Sort::Shell => 333,
            Sort::SmallMissile => 600,
            Sort::LargeRocket => 800,
            Sort::LargeMissile => 1_000,
            Sort::Bomb => 0,
        }
    }
    /// MuzzleExitVelocity, ft/s (atom/entities/vehicles/damissile.cpp:816-858). **A bomb has none:** it stays where it is dropped.
    pub fn leaves_at(self) -> f64 {
        let meters = match self {
            Sort::Shell => 500.0,
            Sort::SmallRocket | Sort::SmallMissile => 1_000.0,
            Sort::LargeRocket | Sort::LargeMissile => 800.0,
            Sort::Beam | Sort::Bomb => 0.0,
        };
        meters * FEET_PER_METER
    }
    /// Its engine, ft/s² along its own axis (:861-945): as many as its speed at the start; none for a shell.
    pub fn thrust(self) -> f64 {
        if self.is_missile() || self.is_rocket() { self.leaves_at() } else { 0.0 }
    }
    /// How long it flies (:622-669): 15 km at its speed at the start or 30 s, whichever is more, so 30 s for all of them. A bomb lies 15 s in space.
    pub fn lives_ms(self) -> Ms {
        if self == Sort::Bomb { 15_000 } else { 30_000 }
    }
    pub fn is_missile(self) -> bool {
        matches!(self, Sort::SmallMissile | Sort::LargeMissile)
    }
    pub fn is_rocket(self) -> bool {
        matches!(self, Sort::SmallRocket | Sort::LargeRocket)
    }
}

/// Which of a weapon's two effects a hit has.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Which {
    First,
    Second,
}

/// AuCombatWeapon (data/core/aucombat.cpp:136-222): a volley and its dice, count and quality in them. A blast changes one for its hits by `alone` and `halved`; the hit itself reads the effects from `volley.round` and
/// the dice from `dice`, never `damage_dice` again.
#[derive(Clone)]
pub struct Weapon {
    pub volley: Volley,
    pub dice: DamageDice,
    /// Of each effect, ft, the quality in it; 0 for one that meets only what it hits.
    pub radius_ft: [f64; 2],
    /// It is a turret's beam: then `CombatWeapon::m_CID` is the turret's module (davessel.cpp:5800), which sets no fire by itself (`sets_fire`).
    pub from_turret: bool,
}

impl Weapon {
    /// `range_ft`: a turret's beam goes by its lens (`lens_range_ft`), a bay's by its bay. What flies has 0 there, and its range plays no part.
    pub fn of(round: &Round, quality: u8, count: u32, range_ft: f64, from_turret: bool) -> Weapon {
        let q = f64::from(quality);
        let radius = |ft: f64| if ft > 0.0 { boosted(ft, q, 0.0) } else { 0.0 };
        let volley = Volley { round: round.clone(), quality: q, count: f64::from(count), range_m: range_ft / FEET_PER_METER, power_per_volley: 0.0 };
        Weapon { dice: damage_dice(&volley), radius_ft: [radius(round.first.radius_ft), round.second.as_ref().map_or(0.0, |p| radius(p.radius_ft))], volley, from_turret }
    }
    /// MaxRadius.
    pub fn reach_ft(&self) -> f64 {
        self.radius_ft[0].max(self.radius_ft[1])
    }
    /// One effect alone, as the first, and with no radius: SwapWeapons and what follows it. A round without a second has none to give, and stays as it is.
    pub fn alone(&self, which: Which) -> Weapon {
        let mut w = self.clone();
        if let (Which::Second, Some(part), Some(die)) = (which, &self.volley.round.second, &self.dice.second) {
            w.volley.round.first = part.clone();
            w.dice.first = die.clone();
        }
        w.volley.round.second = None;
        w.dice.second = None;
        w.radius_ft = [0.0; 2];
        w
    }
    /// Both effects with no radius: a piece of a burst that reaches with both.
    pub fn as_piece(&self) -> Weapon {
        Weapon { radius_ft: [0.0; 2], ..self.clone() }
    }
    /// Half the damage and half of what is added to it, in whole numbers (atom/entities/base/daatom.cpp:6080-6084). Armor pierce and strike-through stay whole.
    pub fn halved(&self) -> Weapon {
        let half = |d: &Die| Die { faces: (d.faces / 2.0).trunc(), mod_: (d.mod_ / 2.0).trunc() };
        Weapon { dice: DamageDice { first: half(&self.dice.first), second: self.dice.second.as_ref().map(half) }, ..self.clone() }
    }
    /// IsIncendiary1 and 2 (aucombat.cpp:438-500): all that ships fire can set a fire but a turret's beam, which has to be of electricity, heat or radiation.
    pub fn sets_fire(&self, which: Which) -> bool {
        let r = &self.volley.round;
        let effect = if which == Which::First { Some(r.first.effect) } else { r.second.as_ref().map(|p| p.effect) };
        effect.is_some_and(|e| !self.from_turret || matches!(e, WeaponEffect::Electric | WeaponEffect::Heat | WeaponEffect::Radiation))
    }
}

/// TurretRange of the **lens's** quality (util/audef.h:2470-2474), ft: how far a turret's beam goes. The crew go by the turret's own (guns.rs).
pub fn lens_range_ft(quality: u8) -> f64 {
    fround(fround(1000.0 * FEET_PER_METER) * quality_boost_f(f64::from(quality)))
}

/// AuOrdnance: what is in a turret.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Barrel {
    pub left: u32,
    /// When it fired last.
    pub fired: Option<Ms>,
}

/// What the user's guns fire. A bay's own rounds are `Works::bays`'.
#[derive(Clone, PartialEq, Debug)]
pub struct Loads {
    /// Of all that is in the hold. The ship's own, until the user says otherwise.
    pub quality: u8,
    /// The round for each turret and bay that takes any, and those it could take, in the crew's order.
    pub rounds: IdMap<u16>,
    pub turrets: IdMap<Barrel>,
}

/// The crew's order (davessel.cpp:2230-2250, :2430-2456). Bombs aren't in it: a bay for them has the first there is.
const FIRST_TAKEN: [u16; 26] = [314, 318, 317, 309, 315, 312, 316, 313, 310, 311, 304, 300, 56, 302, 298, 68, 303, 299, 55, 301, 297, 67, 306, 308, 307, 11];

/// The rounds a gun with this module takes, in the crew's order.
pub fn taken_by(module: u16) -> Vec<Round> {
    let takes = |r: &Round| r.bay == Some(module) || r.turret == Some(module);
    // For a bay the crew's own list ends before the small rockets and missiles (:2230-2250), which one may load all the same. They come last here too.
    let out: Vec<Round> = FIRST_TAKEN.iter().filter_map(|c| round_info(*c)).filter(takes).collect();
    if out.is_empty() { rounds().iter().filter(|r| takes(r)).cloned().collect() } else { out }
}

impl Loads {
    /// Every gun with the first round of its order, and every turret full.
    pub fn first(r: &ShipReport) -> Loads {
        let guns: BTreeMap<PartId, u16> = r.turrets.iter().map(|(id, t)| (*id, t.module)).chain(r.bays.iter().map(|(id, b)| (*id, b.module))).collect();
        let rounds: IdMap<u16> = guns.into_iter().filter_map(|(id, module)| Some((id, taken_by(module).first()?.cid))).collect();
        let full = |id: &PartId| rounds.get(id).and_then(|c| sort_of(*c)).map(|s| Barrel { left: s.a_load(), fired: None });
        let turrets = r.turrets.keys().filter_map(|id| Some((*id, full(id)?))).collect();
        Loads { quality: r.quality.clamp(1.0, 255.0) as u8, rounds, turrets }
    }
    pub fn round(&self, gun: PartId) -> Option<Round> {
        self.rounds.get(&gun).and_then(|c| round_info(*c))
    }
    /// Another round in a gun; one it can't take changes nothing. A turret is full again, as one just loaded.
    pub fn put(&mut self, gun: PartId, module: u16, cid: u16) {
        if !taken_by(module).iter().any(|r| r.cid == cid) {
            return;
        }
        self.rounds.insert(gun, cid);
        if let (Some(t), Some(s)) = (self.turrets.get_mut(&gun), sort_of(cid)) {
            t.left = s.a_load();
        }
    }
}

/// The system a gun is: SYS_Turret or SYS_Weapon, by where it stands in `Loads`.
pub fn system_of_gun(loads: &Loads, gun: PartId) -> u8 {
    if loads.turrets.contains_key(&gun) { sys::TURRET } else { sys::WEAPON }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::data::cid;

    #[test]
    fn every_round_has_a_sort_and_every_gun_a_first_round() {
        assert!(rounds().iter().all(|r| sort_of(r.cid).is_some()));
        let first = |module| taken_by(module).first().map(|r| r.cid);
        assert_eq!(first(cid::ENERGY_WEAPON_BAY_MODULE), Some(314));
        assert_eq!([first(cid::WEAPON_LAUNCHER_BAY_MODULE), first(cid::WEAPON_LAUNCHER_TURRET_MODULE)], [Some(304), Some(304)]);
        assert_eq!(first(cid::BALLISTIC_WEAPON_TURRET_MODULE), Some(306));
        assert_eq!(first(cid::WEAPON_DEPLOYMENT_BAY_MODULE).and_then(sort_of), Some(Sort::Bomb));
        assert_eq!(first(cid::TRACTOR_BEAM_BAY_MODULE), None);
    }

    #[test]
    fn a_blast_halves_in_whole_numbers_and_takes_the_second_alone() {
        // Quality 87 has a boost of 1.
        let w = Weapon::of(&round_info(306).unwrap(), 87, 1, 0.0, true);
        assert_eq!(w.radius_ft, [0.0, 10.0]);
        let second = w.alone(Which::Second);
        assert_eq!((second.volley.round.first.effect, second.dice.first.faces, second.dice.first.mod_), (WeaponEffect::Radiation, 61.0, 19.0));
        assert!(second.volley.round.second.is_none() && second.dice.second.is_none());
        assert_eq!((second.halved().dice.first.faces, second.halved().dice.first.mod_), (30.0, 9.0));
        assert!(!w.sets_fire(Which::First) && w.sets_fire(Which::Second));
    }
}
