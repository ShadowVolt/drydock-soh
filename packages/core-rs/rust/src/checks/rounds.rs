// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! What the ship weapons fire, and what the four ship hulls' armor does to it (checks/rounds.ts): the game's commodity
//! table at quality boost 1, as deploy/server/postgres/schema/initstatic.sql of OpenShoresMain@063e763 stores it.

use crate::checks::data::cid;
use crate::js::jsnum::fround;
use crate::planned::Makers;
use std::sync::OnceLock;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

#[derive(Clone)]
pub struct Round {
    /// The game's commodity id.
    pub cid: u16,
    /// The game's commodity name.
    pub name: String,
    /// The bay module that fires it.
    pub bay: Option<u16>,
    /// The turret module that fires it; null for bombs, which no turret takes.
    pub turret: Option<u16>,
    pub first: RoundPart,
    pub second: Option<RoundPart>,
}

/// One of a round's effects. The damage roll is 1 to `damage`, plus `damage_mod`.
#[derive(Clone)]
pub struct RoundPart {
    pub effect: WeaponEffect,
    pub damage: f64,
    pub damage_mod: f64,
    /// Feet; 0 for an effect that meets only what it hits.
    pub radius_ft: f64,
    /// Percent, taken off the share the armor absorbs. Quality doesn't change it.
    pub armor_pierce: f64,
    /// Hit points, taken off the armor's block.
    pub strike_through: f64,
}

named! {
    /// What a weapon does, as WEAPONEFFECT names it (OpenShoresMain@063e763 src/lib/graphics/augleffects.h:123-155): the 15 that armor can meet.
    pub enum WeaponEffect {
        Acid = "acid",
        Suffocate = "suffocate",
        Stun = "stun",
        Poison = "poison",
        Radiation = "radiation",
        Disease = "disease",
        Electric = "electric",
        Bludgeon = "bludgeon",
        Cold = "cold",
        Crush = "crush",
        Sonic = "sonic",
        Heat = "heat",
        Pierce = "pierce",
        Implant = "implant",
        Slash = "slash",
    }
}

named! {
    pub enum ArmorAgainstMode {
        Projectile = "projectile",
        Area = "area",
    }
}

#[derive(Clone)]
pub struct ArmorAgainstResult {
    pub absorb: f64,
    pub block: f64,
}

/// The modules that fire each kind, a bay's and a turret's (DbCommodity::IsAmmunitionForWeapon, OpenShoresMain@063e763
/// src/lib/global/world/dbcommodity.h:1823-1855).
type Guns = (u16, Option<u16>);
const BALLISTIC: Guns = (cid::BALLISTIC_WEAPON_BAY_MODULE, Some(cid::BALLISTIC_WEAPON_TURRET_MODULE));
const ENERGY: Guns = (cid::ENERGY_WEAPON_BAY_MODULE, Some(cid::ENERGY_WEAPON_TURRET_MODULE));
const DEPLOY: Guns = (cid::WEAPON_DEPLOYMENT_BAY_MODULE, None);
const LAUNCHER: Guns = (cid::WEAPON_LAUNCHER_BAY_MODULE, Some(cid::WEAPON_LAUNCHER_TURRET_MODULE));

fn part(effect: WeaponEffect, damage: f64, damage_mod: f64, radius_ft: f64, armor_pierce: f64) -> RoundPart {
    RoundPart { effect, damage, damage_mod, radius_ft, armor_pierce, strike_through: 0.0 }
}

fn round(cid: u16, name: &str, (bay, turret): Guns, first: RoundPart, second: Option<RoundPart>) -> Round {
    Round { cid, name: name.to_owned(), bay: Some(bay), turret, first, second }
}

/// All ten lenses have the same figures and differ in their effect.
fn lens(cid: u16, name: &str, effect: WeaponEffect) -> Round {
    round(cid, name, ENERGY, part(effect, 151.0, 99.0, 0.0, 0.0), None)
}

/// The 10 lenses, 4 shells, 6 bombs, 6 rockets and 6 missiles a ship fires, by id. Lines 171 to 457 of initstatic.sql.
pub fn rounds() -> &'static [Round] {
    static ALL: OnceLock<Vec<Round>> = OnceLock::new();
    ALL.get_or_init(|| {
        vec![
            round(11, "Heavy Arms Ammunition Pi", BALLISTIC, part(WeaponEffect::Pierce, 71.0, 29.0, 10.0, 1.0), None),
            round(12, "Bomb Bl Black Cat", DEPLOY, part(WeaponEffect::Bludgeon, 751.0, 249.0, 100.0, 0.0), None),
            round(55, "Small Missile Bl Zipper", LAUNCHER, part(WeaponEffect::Bludgeon, 126.0, 24.0, 15.0, 0.0), None),
            round(56, "Large Missile Bl Thumper", LAUNCHER, part(WeaponEffect::Bludgeon, 701.0, 199.0, 90.0, 0.0), None),
            round(67, "Small Rocket Bl Partypopper", LAUNCHER, part(WeaponEffect::Bludgeon, 151.0, 49.0, 20.0, 0.0), None),
            round(68, "Large Rocket Bl Thud", LAUNCHER, part(WeaponEffect::Bludgeon, 751.0, 249.0, 100.0, 0.0), None),
            round(297, "Small Rocket BlBu Firecracker", LAUNCHER, part(WeaponEffect::Bludgeon, 151.0, 49.0, 20.0, 0.0), Some(part(WeaponEffect::Heat, 131.0, 39.0, 18.0, 0.0))),
            round(298, "Large Rocket BlBu Molotov", LAUNCHER, part(WeaponEffect::Bludgeon, 751.0, 249.0, 100.0, 0.0), Some(part(WeaponEffect::Heat, 731.0, 239.0, 90.0, 0.0))),
            round(299, "Small Missile BlBu Barnburner", LAUNCHER, part(WeaponEffect::Bludgeon, 126.0, 24.0, 15.0, 0.0), Some(part(WeaponEffect::Heat, 106.0, 14.0, 13.0, 0.0))),
            round(300, "Large Missile BlBu Fireball", LAUNCHER, part(WeaponEffect::Bludgeon, 701.0, 199.0, 90.0, 0.0), Some(part(WeaponEffect::Heat, 681.0, 189.0, 89.0, 0.0))),
            round(301, "Small Rocket SlPi Meathook", LAUNCHER, part(WeaponEffect::Slash, 151.0, 49.0, 20.0, 0.0), Some(part(WeaponEffect::Pierce, 131.0, 39.0, 18.0, 0.0))),
            round(302, "Large Rocket BuDi Scudpox", LAUNCHER, part(WeaponEffect::Heat, 751.0, 249.0, 100.0, 0.0), Some(part(WeaponEffect::Disease, 731.0, 239.0, 90.0, 0.0))),
            round(303, "Small Missile CrFr Snowball", LAUNCHER, part(WeaponEffect::Crush, 126.0, 24.0, 15.0, 0.0), Some(part(WeaponEffect::Cold, 106.0, 14.0, 13.0, 0.0))),
            round(304, "Large Missile SlPo Sideviper", LAUNCHER, part(WeaponEffect::Slash, 701.0, 199.0, 90.0, 0.0), Some(part(WeaponEffect::Poison, 681.0, 189.0, 89.0, 0.0))),
            round(306, "Heavy Arms Ammunition PiRa", BALLISTIC, part(WeaponEffect::Pierce, 71.0, 29.0, 0.0, 1.0), Some(part(WeaponEffect::Radiation, 61.0, 19.0, 10.0, 0.0))),
            round(307, "Heavy Arms Ammunition PiBl", BALLISTIC, part(WeaponEffect::Pierce, 71.0, 29.0, 0.0, 1.0), Some(part(WeaponEffect::Bludgeon, 61.0, 19.0, 10.0, 0.0))),
            round(308, "Heavy Arms Ammunition PiAc", BALLISTIC, part(WeaponEffect::Pierce, 71.0, 29.0, 0.0, 1.0), Some(part(WeaponEffect::Acid, 61.0, 19.0, 10.0, 0.0))),
            lens(309, "Stasis Beam Lens", WeaponEffect::Stun),
            lens(310, "Neutron Beam Lens", WeaponEffect::Radiation),
            lens(311, "Electron Beam Lens", WeaponEffect::Electric),
            lens(312, "Erg Ray Lens", WeaponEffect::Bludgeon),
            lens(313, "Freeze Ray Lens", WeaponEffect::Cold),
            lens(314, "Compressor Beam Lens", WeaponEffect::Crush),
            lens(315, "Disruptor Beam Lens", WeaponEffect::Sonic),
            lens(316, "Heat Ray Lens", WeaponEffect::Heat),
            lens(317, "Proton Beam Lens", WeaponEffect::Pierce),
            lens(318, "Disintegrator Ray Lens", WeaponEffect::Slash),
            round(320, "Bomb BlRa Los Alamos", DEPLOY, part(WeaponEffect::Bludgeon, 751.0, 249.0, 100.0, 0.0), Some(part(WeaponEffect::Radiation, 151.0, 99.0, 250.0, 0.0))),
            round(321, "Bomb BlPi Porcupine", DEPLOY, part(WeaponEffect::Bludgeon, 751.0, 249.0, 100.0, 0.0), Some(part(WeaponEffect::Pierce, 251.0, 199.0, 120.0, 0.0))),
            round(322, "Bomb ElSt Tesla", DEPLOY, part(WeaponEffect::Electric, 751.0, 249.0, 200.0, 0.0), Some(part(WeaponEffect::Stun, 151.0, 99.0, 100.0, 0.0))),
            round(323, "Bomb SuPo Muffler", DEPLOY, part(WeaponEffect::Suffocate, 651.0, 249.0, 100.0, 0.0), Some(part(WeaponEffect::Poison, 151.0, 199.0, 150.0, 0.0))),
            round(324, "Bomb SlCr Meat Slicer", DEPLOY, part(WeaponEffect::Slash, 351.0, 249.0, 100.0, 0.0), Some(part(WeaponEffect::Crush, 251.0, 249.0, 100.0, 0.0))),
        ]
    })
}

/// The round with this commodity id, or None when no ship weapon fires it.
pub fn round_info(cid: u16) -> Option<Round> {
    rounds().iter().find(|r| r.cid == cid).cloned()
}

/// What a hull's armor does to one effect, before quality and armor level: the share of a hit it absorbs (a C++ float)
/// and the hit points it blocks. An unknown hull gives 0 and 0.
/// source: OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:11524-11525 (mode plus effect), with the
/// percents over 100.f (OpenShoresMain@063e763 src/lib/global/world/dbcommodity.cpp:908-945). The figures are the armorMode
/// and armorEffect columns of the four ship hulls, lines 2126 to 2281 of initstatic.sql: a hull's two modes are the same.
pub fn armor_against(hull: u16, _mode: ArmorAgainstMode, effect: WeaponEffect) -> ArmorAgainstResult {
    use WeaponEffect::*;
    let mode = match hull {
        cid::METAL_HULL_MODULE => 10.0,
        cid::MAGMIUM_HULL_MODULE => 15.0,
        cid::VULCIUM_HULL_MODULE => 25.0,
        cid::ADAMANTINE_HULL_MODULE => 30.0,
        _ => return ArmorAgainstResult { absorb: 0.0, block: 0.0 },
    };
    // What the effect adds to each.
    let (absorb, block) = if hull == cid::METAL_HULL_MODULE {
        (matches!(effect, Crush | Pierce | Radiation | Slash), matches!(effect, Crush | Pierce | Radiation))
    } else {
        let block = matches!(effect, Bludgeon | Cold | Crush | Heat | Radiation | Slash);
        (block || effect == Pierce, block)
    };
    ArmorAgainstResult {
        absorb: fround(fround(mode / 100.0) + fround(f64::from(u8::from(absorb)) / 100.0)),
        block: mode + f64::from(u8::from(block)),
    }
}
