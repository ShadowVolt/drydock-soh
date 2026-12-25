// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The catalog of ship modules (checks/modules.ts): every module ScModuleSystem gives a ship system (OpenShoresMain@063e763
//! src/lib/global/world/dbcommodity.h:1427-1497), with the figures and rules that depend on which module it is. Left out:
//! the wood, lumber and stone hulls and the building power plants (that switch doesn't name them), and ElectronicPart and
//! MechanicalPart, which it names but a user doesn't pick.

use crate::checks::data::{cid, commodity_name, is_warp_ftl_drive_module, is_wormhole_ftl_drive_module, max_capacitor_ftl_setting, sc_module_system, ScSystem};
use crate::checks::rounds::round_info;
use crate::js::map::JsMap;
use std::sync::OnceLock;
use crate::planned::Makers;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

#[derive(Clone)]
pub struct ModuleInfo {
    /// The game's commodity id.
    pub cid: u16,
    /// The game's commodity name.
    pub name: String,
    pub system: ScSystem,
    pub slot: ModuleSlot,
    /// A hull's armor figures at quality boost 1, Contact plus Generic as the report adds them (OpenShoresMain@063e763 src/lib/data/designs/auscreport.cpp:1854-1855), and its factor in HullHitPointsPerUnit, a C++ float ...
    pub hull: Option<ModuleInfoHull>,
    /// An FTL drive's type and its highest setting, as maxCapacitorFTLSetting counts: a warp drive's setting 0 is warp factor 1; a wormhole drive's 0, 1 and 2 add the positive, negative and neutral polarities.
    pub ftl: Option<ModuleInfoFtl>,
    /// What the module's own performance grows with.
    pub scales: Vec<ModuleInfoScale>,
    pub rules: Vec<ModuleRule>,
}

named! {
    /// Where a design holds the module: one of the six in its properties (OpenShoresMain@063e763 src/lib/data/designs/auscmodules.h:23-28), on a station or console part, or on a turret (AuScPart::ModuleSystem, OpenShoresMain@063e763 ...
    pub enum ModuleSlot {
        Cnc = "cnc",
        Hull = "hull",
        LifeSupport = "lifeSupport",
        ManeuverDrive = "maneuverDrive",
        PowerPlant = "powerPlant",
        Capacitor = "capacitor",
        Station = "station",
        Turret = "turret",
    }
}

#[derive(Clone)]
pub struct ModuleInfoHull {
    pub absorb: f64,
    pub block: f64,
    pub hit_factor: f64,
}

#[derive(Clone)]
pub struct ModuleInfoFtl {
    pub kind: ModuleInfoFtlKind,
    pub max: f64,
}

named! {
    pub enum ModuleInfoFtlKind {
        Warp = "warp",
        Wormhole = "wormhole",
    }
}

named! {
    pub enum ModuleInfoScale {
        Quality = "quality",
        Volume = "volume",
        Pads = "pads",
    }
}

named! {
    /// A rule only some modules follow: - solar-off-while-ftl-hot: no output while an FTL drive is hot (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:4120-4123) - rocket-burns-fuel: burns hydrogen and takes no power ...
    pub enum ModuleRule {
        SolarOffWhileFtlHot = "solar-off-while-ftl-hot",
        RocketBurnsFuel = "rocket-burns-fuel",
        ShieldKinetic = "shield-kinetic",
        ShieldEnergy = "shield-energy",
        ShieldCloaking = "shield-cloaking",
    }
}

/// A round the game's report works out as its example.
#[derive(Clone)]
pub struct ExampleRound {
    pub cid: u16,
    pub name: String,
    pub damage: f64,
    pub damage_mod: f64,
    pub radius_ft: f64,
}

named! {
    pub enum ExampleRoundKey {
        Cannon = "cannon",
        Beam = "beam",
        Bomb = "bomb",
        RocketLarge = "rocketLarge",
        MissileLarge = "missileLarge",
        RocketSmall = "rocketSmall",
        MissileSmall = "missileSmall",
    }
}

use ModuleInfoScale::{Pads, Quality, Volume};
const BOTH: &[ModuleInfoScale] = &[Quality, Volume];

const PLACES: &[(ModuleSlot, &[ModuleInfoScale], &[u16])] = &[
    (ModuleSlot::Cnc, &[Quality], &[cid::COMMAND_AND_CONTROL_MODULE]),
    (ModuleSlot::Hull, BOTH, &[cid::METAL_HULL_MODULE, cid::MAGMIUM_HULL_MODULE, cid::VULCIUM_HULL_MODULE, cid::ADAMANTINE_HULL_MODULE]),
    (ModuleSlot::LifeSupport, BOTH, &[cid::LIFE_SUPPORT_MODULE, cid::LIFE_SUPPORT_GRAVITY_MODULE]),
    (ModuleSlot::ManeuverDrive, BOTH, &[cid::GRAVITY_DRIVE_MODULE, cid::ROCKET_DRIVE_MODULE]),
    // The hydrogen plant's output takes no quality (OpenShoresMain@063e763 src/lib/data/designs/auscreport.cpp:5086-5103).
    (ModuleSlot::PowerPlant, &[Volume], &[cid::HYDROGEN_POWER_PLANT_MODULE]),
    (ModuleSlot::PowerPlant, BOTH, &[cid::SOLAR_ARRAY_MODULE]),
    (ModuleSlot::Capacitor, BOTH, &[cid::CAPACITOR_MODULE]),
    (ModuleSlot::Station, BOTH, &[cid::SENSOR_MODULE, cid::ENERGY_SHIELD_MODULE, cid::KINETIC_SHIELD_MODULE, cid::CLOAKING_SHIELD_MODULE]),
    (ModuleSlot::Station, &[], &[cid::SURGERY_MEDICAL_MODULE, cid::GENETICS_MEDICAL_MODULE, cid::CYBERNETICS_MEDICAL_MODULE]),
    (ModuleSlot::Station, &[Quality, Pads], &[cid::PERSONNEL_TRANSPORTER_MODULE, cid::VEHICLE_TRANSPORTER_MODULE]),
    (
        ModuleSlot::Station,
        &[Quality],
        &[
            cid::WORMHOLE_PFTL_DRIVE_MODULE,
            cid::WORMHOLE_PNFTL_DRIVE_MODULE,
            cid::WORMHOLE_PNNFTL_DRIVE_MODULE,
            cid::WARP1_FTL_DRIVE_MODULE,
            cid::WARP2_FTL_DRIVE_MODULE,
            cid::WARP3_FTL_DRIVE_MODULE,
            cid::WARP4_FTL_DRIVE_MODULE,
            cid::WARP5_FTL_DRIVE_MODULE,
            cid::WARP6_FTL_DRIVE_MODULE,
            cid::WARP7_FTL_DRIVE_MODULE,
            cid::WARP8_FTL_DRIVE_MODULE,
            cid::WARP9_FTL_DRIVE_MODULE,
        ],
    ),
    (
        ModuleSlot::Station,
        BOTH,
        &[
            cid::ENERGY_WEAPON_BAY_MODULE,
            cid::WEAPON_LAUNCHER_BAY_MODULE,
            cid::BALLISTIC_WEAPON_BAY_MODULE,
            cid::WEAPON_DEPLOYMENT_BAY_MODULE,
            cid::ATMOSPHERE_CONDENSER_BAY_MODULE,
            cid::PROSPECTOR_BAY_MODULE,
            cid::PARTICLE_COLLECTOR_BAY_MODULE,
            cid::SIPHON_BAY_MODULE,
            cid::WILDCATTER_BAY_MODULE,
            cid::TRACTOR_BEAM_BAY_MODULE,
        ],
    ),
    (ModuleSlot::Turret, &[Quality], &[cid::ENERGY_WEAPON_TURRET_MODULE, cid::WEAPON_LAUNCHER_TURRET_MODULE, cid::BALLISTIC_WEAPON_TURRET_MODULE]),
];

/// source: deploy/server/postgres/schema/initstatic.sql of OpenShoresMain@063e763, lines 2126-2281 (armorModeAbsorbContact
/// and armorModeBlockContact; Generic adds 0, OpenShoresMain@063e763 src/lib/global/world/dbcommodity.h:1656-1657,
/// 1706-1707), and OpenShoresMain@063e763 src/lib/data/designs/auscreport.cpp:3905-3927 (the hit factors).
fn hull_of(cid: u16) -> Option<ModuleInfoHull> {
    let (armor, hit_factor) = match cid {
        cid::METAL_HULL_MODULE => (10.0, 1.0),
        cid::MAGMIUM_HULL_MODULE => (15.0, 1.25),
        cid::VULCIUM_HULL_MODULE => (25.0, 1.5),
        cid::ADAMANTINE_HULL_MODULE => (30.0, 1.6),
        _ => return None,
    };
    Some(ModuleInfoHull { absorb: armor, block: armor, hit_factor })
}

fn rules_of(cid: u16) -> Vec<ModuleRule> {
    vec![match cid {
        cid::SOLAR_ARRAY_MODULE => ModuleRule::SolarOffWhileFtlHot,
        cid::ROCKET_DRIVE_MODULE => ModuleRule::RocketBurnsFuel,
        cid::KINETIC_SHIELD_MODULE => ModuleRule::ShieldKinetic,
        cid::ENERGY_SHIELD_MODULE => ModuleRule::ShieldEnergy,
        cid::CLOAKING_SHIELD_MODULE => ModuleRule::ShieldCloaking,
        _ => return vec![],
    }]
}

/// The drive's type and highest setting: what max_capacitor_ftl_setting gives with a capacitor that never limits it.
fn ftl_of(cid: u16) -> Option<ModuleInfoFtl> {
    let kind = if is_warp_ftl_drive_module(cid) {
        ModuleInfoFtlKind::Warp
    } else if is_wormhole_ftl_drive_module(cid) {
        ModuleInfoFtlKind::Wormhole
    } else {
        return None;
    };
    Some(ModuleInfoFtl { kind, max: max_capacitor_ftl_setting(cid, 255.0, 256.0, 1e9) })
}

/// Every ship module, by id.
pub fn modules() -> &'static [ModuleInfo] {
    static ALL: OnceLock<Vec<ModuleInfo>> = OnceLock::new();
    ALL.get_or_init(|| {
        let of = |(slot, scales, cids): &(ModuleSlot, &[ModuleInfoScale], &[u16])| {
            let (slot, scales) = (*slot, scales.to_vec());
            cids.iter().map(move |&cid| ModuleInfo {
                cid,
                name: commodity_name(cid),
                system: sc_module_system(cid),
                slot,
                hull: hull_of(cid),
                ftl: ftl_of(cid),
                scales: scales.clone(),
                rules: rules_of(cid),
            }).collect::<Vec<_>>()
        };
        let mut all: Vec<ModuleInfo> = PLACES.iter().flat_map(of).collect();
        all.sort_by_key(|m| m.cid);
        all
    })
}

/// The module with this commodity id, or None when it isn't a ship module a user picks.
pub fn module_info(cid: u16) -> Option<ModuleInfo> {
    modules().iter().find(|m| m.cid == cid).cloned()
}

/// The modules a system takes, by id; none for a system without modules (fuel, hold, the vehicle systems).
pub fn modules_for(system: &ScSystem) -> Vec<ModuleInfo> {
    modules().iter().filter(|m| m.system == *system).cloned().collect()
}

/// The rounds the report works its example damage out with: bays at OpenShoresMain@063e763
/// src/lib/data/designs/auscreport.cpp:2560-2756, turrets at OpenShoresMain@063e763
/// src/lib/data/designs/auscreport.cpp:2817-2935. Figures at quality boost 1, a round's first effect's, from rounds.rs.
pub fn example_rounds() -> &'static JsMap<ExampleRoundKey, ExampleRound> {
    static ALL: OnceLock<JsMap<ExampleRoundKey, ExampleRound>> = OnceLock::new();
    ALL.get_or_init(|| {
        use ExampleRoundKey::*;
        let of = |(key, cid)| {
            let r = round_info(cid)?;
            Some((key, ExampleRound { cid, name: r.name, damage: r.first.damage, damage_mod: r.first.damage_mod, radius_ft: r.first.radius_ft }))
        };
        [(Cannon, 11), (Beam, 311), (Bomb, 12), (RocketLarge, 68), (MissileLarge, 56), (RocketSmall, 67), (MissileSmall, 55)].into_iter().filter_map(of).collect()
    })
}
