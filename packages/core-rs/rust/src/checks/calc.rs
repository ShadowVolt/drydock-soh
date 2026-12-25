// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The report's calculated values: AuScReport::UpdateCalculatedValues and the Calc* functions
//! (OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:4952-5204), ported operation for operation. Every member
//! they set is a C++ double or quint32, so only the float-typed helpers (QualityBoostF, AuScDesign::ArmorLevel) are
//! rounded to a float. The solar array's output (SolarArrayOutput and NominalPowerOutput, 5065-5077) is a method, not a
//! member, so it sits beside `calculate` rather than in CalculatedValues. The fuel and hold capacities cap at the quint32
//! limit as the game's SatU32 does (5098 and 5115).

use crate::checks::data::*;
use crate::checks::report::{ByPart, ShipReport, SysVol};
use crate::js::jsmath::pow;
use crate::js::jsnum::{fround as f32_of, js_sign, to_int32, to_uint32};
use crate::planned::Makers;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

// The values UpdateCalculatedValues sets, in the units the game keeps them in (OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.h:89-114).
#[derive(Clone)]
pub struct CalculatedValues {
    /// kg, rounded (m_MassEquipmentKg).
    pub mass_equipment_kg: f64,
    /// kg, rounded (m_MassFuelKg).
    pub mass_fuel_kg: f64,
    /// kg, rounded (m_MassHullKg).
    pub mass_hull_kg: f64,
    /// kg: the sum of the three masses (m_MassKg).
    pub mass_kg: f64,
    /// ft/s² (m_Acceleration).
    pub acceleration: f64,
    /// ft/s² at full vertical throttle (m_AccelerationVert).
    pub acceleration_vert: f64,
    /// Power units (m_CapacitorMax).
    pub capacitor_max: f64,
    /// Cubic feet of FTL drive needed to engage (m_FTLDriveUnitsToEngage).
    pub ftl_drive_units_to_engage: f64,
    /// ft³ of fuel per real second (m_FuelBurnRate).
    pub fuel_burn_rate: f64,
    /// Commodity units (m_FuelCapacity, quint32).
    pub fuel_capacity: f64,
    /// Commodity units (m_HoldCapacity, quint32).
    pub hold_capacity: f64,
    /// Power units per real second (m_HoldPowerNoShields).
    pub hold_power_no_shields: f64,
    /// Power units per real second (m_HoldPowerWithShields).
    pub hold_power_with_shields: f64,
    /// Power units per real second (m_IdlePowerNoShields).
    pub idle_power_no_shields: f64,
    /// Power units per real second (m_IdlePowerWithShields).
    pub idle_power_with_shields: f64,
    /// Extra m³ of life support needed, rounded; 0 when enough (m_LifeSupportNeeded).
    pub life_support_needed: f64,
    /// ft³ of fuel per real second (m_ManeuverFuelRate).
    pub maneuver_fuel_rate: f64,
    /// ft (m_SensorRange).
    pub sensor_range: f64,
    /// rad/s (m_TurnRate).
    pub turn_rate: f64,
    /// Names of the values above that couldn't be computed: the ones that depend on the hull volume when it isn't computed (ShipReport.hullVolumeNotComputed: a hull past the game's size limit); otherwise none.
    pub not_computed: Vec<String>,
}

/// The values that depend on the hull volume (CalcHullMass, CalcManeuverAcceleration, CalcFTLDriveUnitsToEngage).
pub const HULL_VOLUME_VALUES: [&str; 6] = ["massHullKg", "massKg", "acceleration", "accelerationVert", "turnRate", "ftlDriveUnitsToEngage"];

/// A C++ (int) cast as the game's x64 builds do it: a value an int can't hold gives -2,147,483,648. The game's quirk, seen
/// on a ship that burns more than 21,474,836 units of fuel a day.
pub fn to_int(x: f64) -> f64 {
    // + 0: the int is never -0
    if x.abs() < 2147483648.0 { x.trunc() + 0.0 } else { -2147483648.0 }
}

/// FROUND(val, rndval) with its int cast (OpenShoresMain@1c4a45c src/lib/math/aumath.h:46): half away from zero to a multiple of rndval.
pub fn fround(val: f64, rndval: f64) -> f64 {
    to_int((val + if val > 0.0 { 0.5 * rndval } else { -0.5 * rndval }) / rndval) * rndval
}

/// C round(): halves round away from zero.
pub fn c_round(x: f64) -> f64 {
    let t = x.trunc();
    if (x - t).abs() >= 0.5 { t + js_sign(x) } else { t }
}

const CF: f64 = CUBIC_FEET_PER_CUBIC_METER;
/// OpenShoresMain@5972fc2 src/lib/util/audef.h:891-894 (CubicMetersPerCubicFoot)
const CUBIC_METERS_PER_CUBIC_FOOT: f64 = 0.0283168466;
/// OpenShoresMain@5972fc2 src/lib/math/aumath.h:40-41 (PI, DEG2RAD)
const PI: f64 = std::f64::consts::PI;
const DEG2RAD: f64 = PI / 180.0;
/// OpenShoresMain@5972fc2 src/lib/util/audef.h:1349-1352 (FeetPerMoonOrbit)
pub const FEET_PER_MOON_ORBIT: f64 = 15800.0 * FEET_PER_METER;

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:5206-5220 (BayVolume, FTLDriveVolume): quint32 sums.
fn sum(vols: &ByPart<SysVol>) -> f64 {
    vols.values().fold(0.0, |v, s| f64::from(to_uint32(v + s.volume)))
}

/// JavaScript's truth of a number: neither 0 nor NaN.
pub(crate) fn truthy(x: f64) -> bool {
    x != 0.0 && !x.is_nan()
}

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscdesign.h:91-99 (AuScDesign::ArmorLevel, float).
pub fn armor_level(armor_vol: f64, hull_vol: f64) -> f64 {
    if !truthy(hull_vol) || !truthy(armor_vol) {
        return 0.0;
    }
    let armor = f32_of(f32_of(armor_vol) / f32_of(hull_vol));
    if armor >= 0.5 { 10.0 } else { f32_of(armor * 20.0) }
}

/// Unit counts (OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:4286-4334): volume in cubic feet / 256.
fn units(volume_m3: f64) -> f64 {
    (volume_m3 * CF) / 256.0
}

/// rUnitRate, (double)UDaysPerRealDay() / (double)(24 * 3600), of OpenShoresMain@5972fc2
/// src/lib/data/designs/auscreport.cpp:4469-4476 (LifeSupportPowerRate), 4504-4515 (ManeuverPowerRate), 4518-4525
/// (ShieldPowerRate) and 4528-4535 (SensorPowerRate).
const POWER_UNIT_RATE: f64 = U_DAYS_PER_REAL_DAY / (24.0 * 3600.0);
pub(crate) fn power_rate(s: &SysVol) -> f64 {
    units(s.volume) * POWER_UNIT_RATE
}
pub(crate) fn maneuver_power_rate(r: &ShipReport) -> f64 {
    if r.maneuver_drive.module == cid::ROCKET_DRIVE_MODULE { 0.0 } else { power_rate(&r.maneuver_drive) }
}

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:4985-5037 (CalcEquipmentMass), in pounds.
fn calc_equipment_mass(r: &ShipReport) -> f64 {
    let mut mass = 0.0;
    for (kg, volume) in [
        (2250.0, r.maneuver_drive.volume),
        (800.0, r.power_plant.volume),
        (800.0, r.capacitor.volume),
        (1800.0, sum(&r.bays)),
        (700.0, sum(&r.ftl_drives)),
        (450.0, r.sensor.volume),
        (450.0, r.shield.volume),
    ] {
        if truthy(volume) {
            let mu = (kg * POUNDS_PER_KILOGRAM) / 256.0;
            mass += mu * volume * CF;
        }
    }
    mass
}

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:5039-5042 (CalcFuelMass), in pounds.
fn calc_fuel_mass(r: &ShipReport) -> f64 {
    FUEL_DENSITY * r.fuel_volume * CF
}

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:5044-5047 (CalcHullMass), in pounds; ArmorLevel at 3820-3823.
fn calc_hull_mass(r: &ShipReport) -> f64 {
    hull_density(armor_level(r.armor_volume, r.hull_volume), r.streamline) * r.hull_volume * CF
}

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:5049-5055 (CalcCapacitorMax).
fn calc_capacitor_max(r: &ShipReport) -> f64 {
    ((r.capacitor.volume * CF) / 256.0) * quality_boost_f(r.capacitor.quality)
}

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:5057-5063 (CalcFTLDriveUnitsToEngage).
fn calc_ftl_drive_units_to_engage(r: &ShipReport) -> f64 {
    pow(0.75 * r.hull_volume * CF * PI, 0.33333333) * 256.0
}

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.h:377-380 (IsSolarPowerPlant): the power plant module is
/// CID_SolarArrayModule (644), which the report stores (OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:4757-4761).
pub fn is_solar_power_plant(r: &ShipReport) -> bool {
    r.power_plant.module == cid::SOLAR_ARRAY_MODULE
}

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:5065-5070 (AuScReport::SolarArrayOutput): the fuel burn rate
/// x PowerPerFuel x SolarArrayEfficiency (0.10) x the square root of the quality boost (1 at quality 0) x the sunlight. The
/// quality is a quint8. In play the sunlight runs from 0 to 2 (DaSc::CalcSolarArraySunlight, OpenShoresMain@5972fc2
/// src/lib/atom/entities/vehicles/dasc.cpp:3936-3974); the report uses 1.
pub fn solar_array_output(fuel_burn_rate: f64, quality: f64, sunlight: f64) -> f64 {
    let q = to_int32(quality) & 0xff;
    let q_boost = if q != 0 { quality_boost_f(f64::from(q)).sqrt() } else { 1.0 };
    fuel_burn_rate * POWER_PER_FUEL * SOLAR_ARRAY_EFFICIENCY * q_boost * sunlight
}

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:5072-5077 (AuScReport::NominalPowerOutput): the solar array's
/// output in full sunlight for a solar plant, else the fuel burn rate x PowerPerFuel.
pub fn nominal_power_output(r: &ShipReport, c: &CalculatedValues) -> f64 {
    if is_solar_power_plant(r) {
        return solar_array_output(c.fuel_burn_rate, r.power_plant.quality, 1.0);
    }
    c.fuel_burn_rate * POWER_PER_FUEL
}

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:5079-5089 (CalcFuelBurnRate).
fn calc_fuel_burn_rate(r: &ShipReport) -> f64 {
    let fpuday = 24.0;
    let r_unit_rate = U_DAYS_PER_REAL_DAY / ((24.0 * 3600.0) / fpuday) / 256.0;
    r.power_plant.volume * CF * r_unit_rate
}

/// OpenShoresMain@5972fc2 src/lib/util/audef.h:2782-2789 (SatU32(double)): 0 for anything not above 0 (NaN too),
/// 4,294,967,295 at or above it, else the value truncated to a quint32. The game caps rather than wrapping.
pub fn sat_u32(v: f64) -> f64 {
    // `as` caps and gives 0 for a NaN, just so.
    f64::from(v as u32)
}

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:5091-5103 (CalcFuelCapacity), quint32, capped by SatU32 (5098).
fn calc_fuel_capacity(r: &ShipReport) -> f64 {
    if !truthy(r.fuel_volume) {
        return 0.0;
    }
    let fuel_vol = sat_u32(r.fuel_volume * CF);
    if fuel_vol < 1.0 { 1.0 } else { fuel_vol }
}

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:5105-5117 (CalcHoldCapacity), quint32: the cubic feet floored
/// as a double, 1 below 3, else a third of them capped by SatU32 (5112-5115).
fn calc_hold_capacity(r: &ShipReport) -> f64 {
    if !truthy(r.hold_volume) {
        return 0.0;
    }
    let hold_vol = (r.hold_volume * CF).floor();
    if hold_vol < 3.0 { 1.0 } else { sat_u32(hold_vol / 3.0) }
}

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:5119-5147 (CalcPowerUsageHolding, CalcPowerUsageIdling);
/// ManeuverPowerRateHolding at OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.h:653-656.
fn calc_power_usage(r: &ShipReport, holding: bool, shields_up: bool) -> f64 {
    let life = power_rate(&r.life_support);
    let maneuver = if holding { maneuver_power_rate(r) / 10.0 } else { maneuver_power_rate(r) };
    let sensor = power_rate(&r.sensor);
    let shield = if shields_up { power_rate(&r.shield) } else { 0.0 };
    life + maneuver + sensor + shield
}

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:5149-5159 (CalcLifeSupportNeeded), in cubic feet.
fn calc_life_support_needed(r: &ShipReport) -> f64 {
    let berths = r.capt_berths + r.crew_berths + r.officer_berths + r.passenger_berths + r.troop_berths;
    let needed = (berths * CF) / quality_boost_f(r.life_support.quality);
    if needed < CF { CF } else { needed }
}

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:5161-5168 (CalcManeuverAcceleration). The hull volume guard
/// also keeps the mass above 0: with any hull volume the hull mass is positive, so the division never gives NaN or Infinity.
fn calc_maneuver_acceleration(r: &ShipReport) -> f64 {
    if !truthy(r.hull_volume) {
        return 0.0;
    }
    let mass = calc_equipment_mass(r) + calc_fuel_mass(r) + calc_hull_mass(r);
    ((r.maneuver_drive.volume * CF * MANEUVER_DRIVE_FORCE) / mass) * quality_boost_f(r.maneuver_drive.quality)
}

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:5170-5184 (CalcManeuverFuelRate).
fn calc_maneuver_fuel_rate(r: &ShipReport) -> f64 {
    if r.maneuver_drive.module != cid::ROCKET_DRIVE_MODULE {
        return 0.0;
    }
    let r_unit_rate = U_DAYS_PER_REAL_DAY / (24.0 * 3600.0) / 256.0;
    (r.maneuver_drive.volume * CF * r_unit_rate) / POWER_PER_FUEL
}

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:5186-5194 (CalcSensorRange).
fn calc_sensor_range(r: &ShipReport) -> f64 {
    if r.sensor.volume <= 0.0 {
        return 0.0;
    }
    ((((r.sensor.volume * CF) / 256.0) * FEET_PER_MOON_ORBIT) / 2.0) * quality_boost_f(r.sensor.quality)
}

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:4952-4984 (UpdateCalculatedValues).
pub fn calculate(r: &ShipReport) -> CalculatedValues {
    let mass_equipment_kg = c_round(calc_equipment_mass(r) * KILOGRAMS_PER_POUND);
    let mass_fuel_kg = c_round(calc_fuel_mass(r) * KILOGRAMS_PER_POUND);
    let mass_hull_kg = c_round(calc_hull_mass(r) * KILOGRAMS_PER_POUND);
    let acceleration = calc_maneuver_acceleration(r);
    let needed = calc_life_support_needed(r);
    let lscuft = r.life_support.volume * CF;
    CalculatedValues {
        mass_equipment_kg,
        mass_fuel_kg,
        mass_hull_kg,
        mass_kg: mass_equipment_kg + mass_fuel_kg + mass_hull_kg,
        acceleration,
        acceleration_vert: acceleration * 0.16, // see DaSc::Acceleration
        capacitor_max: calc_capacitor_max(r),
        ftl_drive_units_to_engage: calc_ftl_drive_units_to_engage(r),
        fuel_burn_rate: calc_fuel_burn_rate(r),
        fuel_capacity: calc_fuel_capacity(r),
        hold_capacity: calc_hold_capacity(r),
        hold_power_no_shields: calc_power_usage(r, true, false),
        hold_power_with_shields: calc_power_usage(r, true, true),
        idle_power_no_shields: calc_power_usage(r, false, false),
        idle_power_with_shields: calc_power_usage(r, false, true),
        life_support_needed: if lscuft < needed { c_round((needed - lscuft) * CUBIC_METERS_PER_CUBIC_FOOT) } else { 0.0 },
        maneuver_fuel_rate: calc_maneuver_fuel_rate(r),
        sensor_range: calc_sensor_range(r),
        // CalcTurnRate (5196-5204) reads m_Acceleration, set earlier in UpdateCalculatedValues.
        turn_rate: (acceleration / 25.0) * DEG2RAD,
        not_computed: if r.hull_volume_not_computed { HULL_VOLUME_VALUES.map(str::to_owned).into() } else { vec![] },
    }
}
