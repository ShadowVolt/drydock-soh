// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The report's combat figures (checks/combat.ts): hit points, armor, shields, weapon bays and turrets, with the few other figures the report
//! works out as it prints (the capacitor's fill time, the warp signature range, TEUs, cryo berths). Each follows its statement in the game;
//! `fround` stands where the game holds a C++ float. report_text.rs prints them.

use crate::checks::calc::{armor_level, c_round, nominal_power_output, sat_u32, truthy, CalculatedValues, FEET_PER_MOON_ORBIT};
use crate::checks::data::{cid, hull_density_factor, quality_boost_f, sc_module_system, sys, ScSystem, CUBIC_FEET_PER_CUBIC_METER as CF, MANEUVER_DRIVE_FORCE};
use crate::checks::modules::{example_rounds, module_info, ExampleRound, ExampleRoundKey};
use crate::checks::report::{ShipReport, SysVol};
use crate::format::parts::PartId;
use crate::format::units::FEET_PER_METER;
use crate::js::jsmath::cbrt;
use crate::js::jsnum::{fround, imul, js_max, js_min, to_int32, to_uint32};
use crate::js::map::JsMap;
use crate::planned::Makers;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// What the report's example round does: one round (min to max hp), and everything the bay fires at once (allMin to allMax).
#[derive(Clone)]
pub struct DamageRange {
    pub name: String,
    pub min: f64,
    pub max: f64,
    /// Meters, or None for a round without a blast.
    pub radius_m: Option<f64>,
    pub all_min: f64,
    pub all_max: f64,
}

#[derive(Clone)]
pub struct BayFigures {
    pub part: PartId,
    pub module: u16,
    /// Barrels, projectors, racks or launchers; 0 for a harvester, a tractor beam and a bay of 0 m³.
    pub count: f64,
    pub range_m: f64,
    /// Full-power shots one full capacitor gives; None where the report gives none.
    pub shots: Option<f64>,
    pub rounds: Vec<DamageRange>,
    pub harvest: Option<BayFiguresHarvest>,
    pub tractor: Option<BayFiguresTractor>,
}

#[derive(Clone)]
pub struct BayFiguresHarvest {
    pub units: f64,
    pub at_m: f64,
}

#[derive(Clone)]
pub struct BayFiguresTractor {
    pub force_ms2: f64,
}

#[derive(Clone)]
pub struct CombatValues {
    /// 0 to 10.
    pub armor_level: f64,
    /// The share of each hit the armor absorbs: 1 is all of it.
    pub absorb: f64,
    /// Hit points the armor takes off what is left.
    pub block: f64,
    /// Framework volume over hull volume, 0 to 1.
    pub framework_share: f64,
    pub hits: JsMap<CombatValuesHitsKey, f64>,
    /// Hit points each of the six sides absorbs; None without shields.
    pub shield_per_side: Option<f64>,
    /// Parsecs; None without sensors.
    pub warp_signature_pc: Option<f64>,
    /// Whole seconds, idling with the shields up; None when the plant has nothing to spare.
    pub capacitor_fill_sec: Option<f64>,
    pub teu: f64,
    pub cryo_berths: f64,
    pub bays: Vec<BayFigures>,
    /// rangeM isn't in the game's report.
    pub turrets: Vec<CombatValuesTurret>,
    /// The figures that could not be computed, which read 0 or None above: a field's name, 'hits.`<name>`', 'bays.`<part>`',
    /// 'bays.`<part>`.tractor' or 'turrets.`<part>`'. hull_gap and module_gap say why.
    pub not_computed: Vec<String>,
}

named! {
    pub enum CombatValuesHitsKey {
        Total = "total",
        Structure = "structure",
        Framework = "framework",
        Fuel = "fuel",
        Hold = "hold",
        Hull = "hull",
        Equipment = "equipment",
        Capacitor = "capacitor",
        Command = "command",
        Ftl = "ftl",
        LifeSupport = "lifeSupport",
        Maneuver = "maneuver",
        Medical = "medical",
        PowerPlant = "powerPlant",
        Sensor = "sensor",
        Shield = "shield",
        Launcher = "launcher",
        Runway = "runway",
        Transporter = "transporter",
        Turret = "turret",
        Weapon = "weapon",
    }
}

#[derive(Clone)]
pub struct CombatValuesTurret {
    pub part: PartId,
    pub module: u16,
    pub range_m: f64,
    pub rounds: Vec<DamageRange>,
}

// ------------------------------------------------------------------ what can't be computed, and why

/// Why the figures that rest on the hull volume can't be computed, or None when they can.
pub fn hull_gap(r: &ShipReport) -> Option<String> {
    if r.hull_volume_not_computed {
        return Some("a hull reaches more than 800 m from the origin".into());
    }
    (!truthy(r.hull_volume)).then(|| "the design has no hull".into())
}

/// Why the figures that rest on this module can't be computed, or None when the catalog has it for that system.
pub fn module_gap(module: u16, system: &ScSystem) -> Option<String> {
    if module == cid::INVALID {
        return Some("no module is installed".into());
    }
    (module_info(module).map(|m| m.system) != Some(*system)).then(|| format!("Drydock has no figures for module {module}"))
}

/// The maneuver drive's module decides the idle load (a rocket drive takes no power), and the power plant's the output.
pub fn drive_gap(r: &ShipReport) -> Option<String> {
    truthy(r.maneuver_drive.volume).then(|| module_gap(r.maneuver_drive.module, &sys::MANEUVER_DRIVE)).flatten()
}

/// Why the power plant's output can't be computed (see drive_gap).
pub fn plant_gap(r: &ShipReport) -> Option<String> {
    module_gap(r.power_plant.module, &sys::POWER_PLANT)
}

// ------------------------------------------------------------------ hit points

/// A quint32 sum that stops at the limit (SatAddU32, OpenShoresMain@1c4a45c src/lib/util/audef.h:2808-2811).
fn sat_add(a: f64, b: f64) -> f64 {
    js_min(a + b, 4294967295.0)
}

/// A quint32 sum that wraps (+).
fn wrap_add(a: f64, b: f64) -> f64 {
    f64::from(to_uint32(a + b))
}

/// source: OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:3927-3943 (EquipmentHitPointsPerUnit, 1.f, and EquipmentVolumeHits): a hit
/// point for each 256 cubic feet, at least 1 for any volume.
pub fn equipment_volume_hits(volume_cu_m: f64) -> f64 {
    if volume_cu_m == 0.0 { 0.0 } else { js_max(sat_u32((volume_cu_m * CF) / 256.0), 1.0) }
}

/// source: OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:3892-3914 (HullHitPointsPerUnit, a float).
fn hull_hit_points_per_unit(r: &ShipReport) -> f64 {
    let factor = fround(module_info(r.hull.module).and_then(|m| m.hull).map_or(0.0, |h| h.hit_factor));
    fround(hull_density_factor(armor_level(r.armor_volume, r.hull_volume), r.streamline) * quality_boost_f(r.hull.quality) * factor)
}

/// source: OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:3916-3925 (HullVolumeHits).
fn hull_volume_hits(volume_cu_m: f64, per_unit: f64) -> f64 {
    if volume_cu_m == 0.0 { 0.0 } else { js_max(sat_u32((volume_cu_m * CF * per_unit) / 256.0), 1.0) }
}

fn hit_points(r: &ShipReport, structure_known: bool) -> JsMap<CombatValuesHitsKey, f64> {
    use CombatValuesHitsKey::*;
    // Structure. SkeletonHits at 3887-3890, HullHits at 3945-3951, HullSystemHits (SatSubMin1) at OpenShoresMain@1c4a45c
    // src/lib/data/designs/auscreport.cpp:5807-5812.
    let per_unit = if structure_known { hull_hit_points_per_unit(r) } else { 0.0 };
    let of = |volume: f64| if structure_known { hull_volume_hits(volume, per_unit) } else { 0.0 };
    let framework = sat_u32(of(r.skeleton_volume) * 4.0);
    let structure = if truthy(r.skeleton_volume) { sat_add(of(js_max(r.hull_volume - r.skeleton_volume, 0.0)), framework) } else { of(r.hull_volume) };
    let fuel = of(r.fuel_volume);
    let hold = of(r.hold_volume);
    let others = sat_add(sat_add(fuel, hold), framework);
    let hull = match (structure_known, structure > others) {
        (false, _) => 0.0,
        (true, true) => structure - others,
        (true, false) => 1.0,
    };

    // Equipment (OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:3812-3855, 3953-3990, 4012-4018): the FTL drives' sum saturates, the
    // others wrap. 4 hits a launcher and 3 a runway (OpenShoresMain@1c4a45c src/lib/data/designs/auscreporthelpers.h:18-19); one a pad.
    let parts = [
        (Capacitor, equipment_volume_hits(r.capacitor.volume)),
        (Command, (r.command_stations.len() + r.crew_stations.len() + r.transporters.len()) as f64),
        (Ftl, r.ftl_drives.values().fold(0.0, |v, f| sat_add(v, equipment_volume_hits(f.volume)))),
        (LifeSupport, wrap_add(equipment_volume_hits(r.life_support.volume), equipment_volume_hits(r.cryo_berth_volume))),
        (Maneuver, equipment_volume_hits(r.maneuver_drive.volume)),
        (Medical, r.crew_stations.values().filter(|s| sc_module_system(s.module) == sys::SURGERY_UNIT).count() as f64),
        (PowerPlant, equipment_volume_hits(r.power_plant.volume)),
        (Sensor, equipment_volume_hits(r.sensor.volume)),
        (Shield, equipment_volume_hits(r.shield.volume)),
        (Launcher, r.vehicle_launchers.len() as f64 * 4.0),
        (Runway, r.vehicle_landing_systems.len() as f64 * 3.0),
        (Transporter, r.transporters.values().fold(0.0, |v, t| wrap_add(v, t.pads))),
        (Turret, r.turrets.len() as f64),
        (Weapon, r.bays.values().fold(0.0, |v, b| wrap_add(v, equipment_volume_hits(b.volume)))),
    ];
    // NonStructureHits and TotalHits (OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.h:689-713, 1069-1078).
    let equipment = parts.iter().fold(0.0, |v, p| wrap_add(v, p.1));
    let total = if structure_known { sat_add(equipment, structure) } else { 0.0 };
    [(Total, total), (Structure, structure), (Framework, framework), (Fuel, fuel), (Hold, hold), (Hull, hull), (Equipment, equipment)].into_iter().chain(parts).collect()
}

// ------------------------------------------------------------------ weapons

/// (quint32)round(units / per) + 1, the form all four bay counts share.
fn one_and(cu_ft: f64, per: f64) -> f64 {
    if truthy(cu_ft) { f64::from(to_uint32(c_round(cu_ft / 256.0 / per) + 1.0)) } else { 0.0 }
}

/// How many weapons a bay holds (OpenShoresMain@1c4a45c src/lib/data/designs/auscdesign.h:124-160). Projectors and launchers floor the cubic feet
/// first; cannons and ejector racks don't.
pub fn bay_weapon_projectors(weapon_cu_ft: f64) -> f64 {
    one_and(weapon_cu_ft.floor(), 25.0)
}

/// source: OpenShoresMain@1c4a45c src/lib/util/audef.h:2459-2468 (QualityBoosted: roundf of a float product).
fn quality_boosted(val: f64, quality: f64) -> f64 {
    c_round(fround(val * quality_boost_f(quality)))
}

/// A round at a quality, alone and `count` at once. The damage and its modifier are held to a quint16, the damage to at least 1
/// (OpenShoresMain@1c4a45c src/lib/data/economy/auitem.h:3677-3730), before the count multiplies them as ints (OpenShoresMain@1c4a45c
/// src/lib/data/core/aucombat.cpp:214-222). The report prints 1 + modifier to damage + modifier.
fn damage_range(round: &ExampleRound, quality: f64, count: f64) -> DamageRange {
    let damage = js_min(js_max(quality_boosted(round.damage, quality), 1.0), 65535.0);
    let modifier = js_min(js_max(quality_boosted(round.damage_mod, quality), 0.0), 65535.0);
    let radius_ft = quality_boosted(round.radius_ft, quality);
    let n = js_max(count, 1.0);
    let all_mod = f64::from(imul(modifier, n));
    DamageRange {
        name: round.name.clone(),
        min: 1.0 + modifier,
        max: damage + modifier,
        radius_m: (radius_ft > 0.0).then(|| c_round(radius_ft / FEET_PER_METER)),
        all_min: f64::from(to_int32(1.0 + all_mod)),
        all_max: f64::from(to_int32(f64::from(imul(damage, n)) + all_mod)),
    }
}

fn damage_ranges(rounds: &[ExampleRoundKey], quality: f64, count: f64) -> Vec<DamageRange> {
    rounds.iter().filter_map(|k| example_rounds().get(k)).map(|x| damage_range(x, quality, count)).collect()
}

/// The bays that fire rounds: how many at once, and the report's examples (OpenShoresMain@1c4a45c
/// src/lib/data/designs/auscreport.cpp:2547-2743).
fn firing_bay(module: u16, cu_ft: f64) -> Option<(f64, &'static [ExampleRoundKey])> {
    use ExampleRoundKey::*;
    match module {
        cid::BALLISTIC_WEAPON_BAY_MODULE => Some((one_and(cu_ft, 10.0), &[Cannon])),
        cid::ENERGY_WEAPON_BAY_MODULE => Some((bay_weapon_projectors(cu_ft), &[Beam])),
        cid::WEAPON_DEPLOYMENT_BAY_MODULE => Some((one_and(cu_ft, 100.0), &[Bomb])),
        cid::WEAPON_LAUNCHER_BAY_MODULE => Some((one_and(cu_ft.floor(), 90.0), &[RocketLarge, MissileLarge])),
        _ => None,
    }
}

/// source: OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:2815-2916.
fn turret_rounds(module: u16) -> &'static [ExampleRoundKey] {
    use ExampleRoundKey::*;
    match module {
        cid::BALLISTIC_WEAPON_TURRET_MODULE => &[Cannon],
        cid::ENERGY_WEAPON_TURRET_MODULE => &[Beam],
        cid::WEAPON_LAUNCHER_TURRET_MODULE => &[RocketSmall, MissileSmall],
        _ => &[],
    }
}

/// source: OpenShoresMain@1c4a45c src/lib/util/audef.h:1349-1352, 1457-1460 (FeetPerMoonOrbit, AttackRange).
const ATTACK_RANGE_FT: f64 = FEET_PER_MOON_ORBIT * 2.0;

fn no_figures(part: PartId, module: u16) -> BayFigures {
    BayFigures { part, module, count: 0.0, range_m: 0.0, shots: None, rounds: vec![], harvest: None, tractor: None }
}

/// A module known to the catalog, in a bay of any volume.
fn bay_figures(part: PartId, b: &SysVol, c: &CalculatedValues, mass_known: bool) -> BayFigures {
    let base = no_figures(part, b.module);
    if !truthy(b.volume) {
        return base; // `if(wpns)`, OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:2541
    }
    let cu_ft = b.volume * CF;
    let units = cu_ft / 256.0;
    let boost = quality_boost_f(b.quality);
    if let Some((count, rounds)) = firing_bay(b.module, cu_ft) {
        return BayFigures {
            count,
            // BayWeaponRange (OpenShoresMain@1c4a45c src/lib/data/designs/auscdesign.h:170-173), cut to whole meters.
            range_m: sat_u32((ATTACK_RANGE_FT * boost) / FEET_PER_METER),
            // OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:2592
            shots: (b.module == cid::ENERGY_WEAPON_BAY_MODULE).then(|| sat_u32(c.capacitor_max / count)),
            rounds: damage_ranges(rounds, b.quality, count),
            ..base
        };
    }

    // HarvesterBayRange and TractorBeamRange, half of it (OpenShoresMain@1c4a45c src/lib/data/designs/auscdesign.h:310-329, 910-913).
    let range_ft = (units * 10.0).sqrt() * 100.0 * FEET_PER_METER * boost;
    if b.module == cid::TRACTOR_BEAM_BAY_MODULE {
        // The game's quirk: pounds of force over the mass in kilograms, where the ship's own acceleration divides by pounds
        // (OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:2777-2780).
        let force = || BayFiguresTractor { force_ms2: c_round((((cu_ft * MANEUVER_DRIVE_FORCE) / c.mass_kg) * boost) / FEET_PER_METER) };
        return BayFigures { range_m: sat_u32(range_ft / 2.0 / FEET_PER_METER), tractor: mass_known.then(force), ..base };
    }
    // The five harvesters (OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:2750-2768): half of BayWeaponPower (OpenShoresMain@1c4a45c
    // src/lib/data/designs/auscdesign.h:163-167), at half the range, 10 energy a unit.
    let range_m = sat_u32(range_ft / FEET_PER_METER);
    BayFigures {
        range_m,
        shots: Some(sat_u32(c.capacitor_max / units)),
        harvest: Some(BayFiguresHarvest { units: (c_round(units * 10.0 * boost * 0.5) / 10.0).trunc(), at_m: (range_m / 2.0).trunc() }),
        ..base
    }
}

// ------------------------------------------------------------------ the report's figures

/// source: OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:2511 (a float) over ShieldDissipatePerDamagePoint (OpenShoresMain@1c4a45c
/// src/lib/data/designs/auscreport.h:960-968, a float from floats).
fn shield_per_side(r: &ShipReport) -> f64 {
    let q = r.shield.quality;
    let dissipate = fround(1.0 / fround(10.0 * if truthy(q) { quality_boost_f(q) } else { 1.0 }));
    c_round(fround((r.shield.volume * CF) / 256.0 / dissipate))
}

/// The report's combat figures. `c` is calculate(r). The order of bays and turrets is part id order.
pub fn combat_report(r: &ShipReport, c: &CalculatedValues) -> CombatValues {
    let mut not_computed: Vec<String> = vec![];
    let no_hull = hull_gap(r).is_some();
    let no_hull_module = module_gap(r.hull.module, &sys::HULL).is_some();
    if no_hull {
        not_computed.extend(["armorLevel", "frameworkShare"].map(String::from));
    }
    if no_hull_module {
        not_computed.push("absorb".into());
    }
    if no_hull || no_hull_module {
        not_computed.push("block".into());
        not_computed.extend(["total", "structure", "framework", "fuel", "hold", "hull"].map(|k| format!("hits.{k}")));
    }

    // Armor (OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:1838-1843). The absorb figure is a float share of 1 (OpenShoresMain@1c4a45c
    // src/lib/global/world/dbcommodity.cpp:943); the sums are doubles.
    let level = if no_hull { 0.0 } else { armor_level(r.armor_volume, r.hull_volume) };
    let armor = module_info(r.hull.module).and_then(|m| m.hull);
    let boost = quality_boost_f(r.hull.quality);

    // ShieldCapacitor, SensorRangeDeepSpace (OpenShoresMain@1c4a45c src/lib/data/designs/audesign.cpp:2723-2728).
    let shield_known = r.shield.volume > 0.0 && module_gap(r.shield.module, &sys::SHIELD).is_none();
    if truthy(r.shield.volume) && !shield_known {
        not_computed.push("shieldPerSide".into());
    }
    let sensor_known = r.sensor.volume > 0.0 && module_gap(r.sensor.module, &sys::SENSOR).is_none();
    if truthy(r.sensor.volume) && !sensor_known {
        not_computed.push("warpSignaturePc".into());
    }

    // Capacitor charge time (OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:2050-2053, 2073).
    let mut capacitor_fill_sec = None;
    if plant_gap(r).is_some() || drive_gap(r).is_some() || module_gap(r.capacitor.module, &sys::CAPACITOR).is_some() {
        not_computed.push("capacitorFillSec".into());
    } else {
        let spare = nominal_power_output(r, c) - c.idle_power_with_shields;
        capacitor_fill_sec = (spare > 0.0).then(|| c_round(c.capacitor_max / spare));
    }

    let mut bays = vec![];
    for (&part, b) in &r.bays {
        if module_gap(b.module, &sys::WEAPON).is_some() {
            not_computed.push(format!("bays.{part}"));
            bays.push(no_figures(part, b.module));
            continue;
        }
        if no_hull && truthy(b.volume) && b.module == cid::TRACTOR_BEAM_BAY_MODULE {
            not_computed.push(format!("bays.{part}.tractor"));
        }
        bays.push(bay_figures(part, b, c, !no_hull));
    }
    let mut turrets = vec![];
    for (&part, t) in &r.turrets {
        let known = module_gap(t.module, &sys::TURRET).is_none();
        if !known {
            not_computed.push(format!("turrets.{part}"));
        }
        turrets.push(CombatValuesTurret {
            part,
            module: t.module,
            // TurretRange (OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:4043-4050): 1,000 m times the boost.
            range_m: if known { c_round(1000.0 * quality_boost_f(t.quality)) } else { 0.0 },
            rounds: damage_ranges(turret_rounds(t.module), t.quality, 1.0),
        });
    }

    CombatValues {
        armor_level: level,
        absorb: armor.as_ref().map_or(0.0, |a| fround(a.absorb / 100.0) * boost),
        block: armor.as_ref().filter(|_| !no_hull).map_or(0.0, |a| a.block * boost * (level + 1.0)),
        // SkeletonLevel (OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:5553-5558).
        framework_share: if no_hull { 0.0 } else { fround(fround(r.skeleton_volume) / fround(r.hull_volume)) },
        hits: hit_points(r, !no_hull && !no_hull_module),
        shield_per_side: shield_known.then(|| shield_per_side(r)),
        warp_signature_pc: sensor_known.then(|| cbrt(c.sensor_range / FEET_PER_METER) / 10.0),
        capacitor_fill_sec,
        // OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:2991, OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.h:252-256
        teu: (c.hold_capacity / 1360.0).trunc(),
        cryo_berths: (r.cryo_berth_volume / 4.0).trunc(),
        bays,
        turrets,
        not_computed,
    }
}
