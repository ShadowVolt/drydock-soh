// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The calculated values as the game shows them (checks/display.ts): its units (m/s², terawatts, terajoules, m³, meters) and its rounding, from
//! the design statistics the designer shows (AuScReport::ReportAnalysis, OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1675 on). Each
//! line cites the statement it follows; bare numbers in the comments are lines of that file.

use crate::checks::calc::{fround, is_solar_power_plant, nominal_power_output, truthy, CalculatedValues};
use crate::checks::data::{CUBIC_FEET_PER_CUBIC_METER, POWER_PER_FUEL};
use crate::checks::problem::M3;
use crate::checks::qt_text::format_qt_double;
use crate::checks::report::ShipReport;
use crate::format::units::FEET_PER_METER;
use crate::js::jsnum::{parse_js_number, to_js_string, to_locale_en_us, to_precision};
use crate::planned::Makers;
use std::f64::consts::PI;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// One calculated value, ready to show.
#[derive(Clone)]
pub struct DisplayedValue {
    /// The CalculatedValues field (or fields) it shows.
    pub key: String,
    pub label: String,
    /// The value with its unit, as the game prints it.
    pub text: String,
    /// Where the game prints it (OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:line), or 'designer' for a value the game doesn't show.
    pub source: String,
}

fn grouped(n: f64, digits: u32) -> String {
    to_locale_en_us(n, digits, digits)
}

/// Three significant figures, for the values the game doesn't print.
fn sig3(n: f64) -> String {
    if n == 0.0 { "0".into() } else { to_js_string(parse_js_number(&to_precision(n, 3))) }
}

const DAY: f64 = 86400.0;

/// The calculated values in the game's units and rounding, only where the game's design statistics show them (ReportAnalysis's section conditions,
/// cited per group). The game rounds both accelerations up to a whole m/s² (`(int)ceil(m_Acceleration / FeetPerMeter())`, lines 1921 and 1938),
/// which is why a vertical acceleration of 64.0 m/s² shows as 65; power is printed to 0.0001 TW with FROUND and %1 (1955-1978). The two values the
/// game doesn't show at all (turn rate, extra life support needed) come last, marked 'designer'.
pub fn display_calculated(c: &CalculatedValues, r: &ShipReport) -> Vec<DisplayedValue> {
    let mut out = vec![];
    // A value that rests on a hull volume that wasn't computed (CalculatedValues.not_computed) says so instead. `line` is of the game's file.
    let mut add = |key: &str, label: &str, text: String, line: Option<u32>| {
        out.push(DisplayedValue {
            key: key.to_owned(),
            label: label.to_owned(),
            text: if c.not_computed.iter().any(|k| k == key) { "not computed".into() } else { text },
            source: line.map_or_else(|| "designer".into(), |n| format!("OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:{n}")),
        });
    };
    // HULL, always (1832-1896). Mass: %L1kg with 'f', 0 (1891-1895).
    let kg = |x: f64| format!("{} kg", grouped(x, 0));
    add("massKg", "Mass", kg(c.mass_kg), Some(1891));
    add("massEquipmentKg", "Equipment mass", kg(c.mass_equipment_kg), Some(1893));
    add("massFuelKg", "Fuel mass", kg(c.mass_fuel_kg), Some(1894));
    add("massHullKg", "Hull mass", kg(c.mass_hull_kg), Some(1895));
    // ENGINEERING, when there is a capacitor, power plant, maneuver drive or FTL drive (1910).
    let ftl = !r.ftl_drives.is_empty();
    if truthy(r.capacitor.volume) || truthy(r.power_plant.volume) || truthy(r.maneuver_drive.volume) || ftl {
        // The accelerations, inside `if(m_ManeuverDrive.Volume())` (1913): int accm = (int)ceil(...), %L1m/sec² (1921-1943).
        if truthy(r.maneuver_drive.volume) {
            let ms2 = |x: f64| format!("{} m/s²", grouped((x / FEET_PER_METER).ceil(), 0));
            add("acceleration", "Acceleration", ms2(c.acceleration), Some(1921));
            add("accelerationVert", "Vertical acceleration", ms2(c.acceleration_vert), Some(1938));
        }
        // %1 Terawatts with FROUND(x, .0001) (1955-1978): QString::arg(double), so %g with six significant digits. The shields-up lines only with a
        // shield (`if(m_Shield.Volume())`, 1953).
        let tw = |x: f64| format!("{} TW", format_qt_double(fround(x, 0.0001)));
        if truthy(r.shield.volume) {
            add("idlePowerNoShields", "Power idling", tw(c.idle_power_no_shields), Some(1955));
            add("idlePowerWithShields", "Power idling, shields up", tw(c.idle_power_with_shields), Some(1959));
            add("holdPowerNoShields", "Power holding", tw(c.hold_power_no_shields), Some(1963));
            add("holdPowerWithShields", "Power holding, shields up", tw(c.hold_power_with_shields), Some(1967));
        } else {
            add("idlePowerNoShields", "Power idling", tw(c.idle_power_no_shields), Some(1973));
            add("holdPowerNoShields", "Power holding", tw(c.hold_power_no_shields), Some(1976));
        }
        // Storage %L2 Terajoules, 'f', 2: in both capacitor branches (1984-2017).
        add("capacitorMax", "Capacitor", format!("{} TJ", grouped(c.capacitor_max, 2)), Some(1991));
        // powerOutput = NominalPowerOutput() (5072-5077: m_FuelBurnRate * PowerPerFuel(), or the solar array's output in full sunlight for a solar
        // plant), Ouput %L5 Terawatts 'f', 2: in every power plant branch (2019-2095). A solar plant adds the line "Output depends on starlight"
        // (2097-2102).
        let solar = if is_solar_power_plant(r) { " (output depends on starlight)" } else { "" };
        add("fuelBurnRate", "Power plant output", format!("{} TW{solar}", grouped(nominal_power_output(r, c), 2)), Some(2020));
        // (quint32)ceil(m_FTLDriveUnitsToEngage / CubicFeetPerCubicMeter()), shown per FTL drive (2105-2106).
        if ftl {
            let needed = (c.ftl_drive_units_to_engage / CUBIC_FEET_PER_CUBIC_METER).ceil();
            add("ftlDriveUnitsToEngage", "FTL drive needed to engage", format!("{} {M3}", grouped(needed, 0)), Some(2105));
        }
    }
    // FUEL, `if(m_FuelVolume)` (2232).
    if truthy(r.fuel_volume) {
        add("fuelCapacity", "Fuel", format!("{} units of hydrogen", grouped(c.fuel_capacity, 0)), Some(2236));
        // Per real day idling: idle power / PowerPerFuel plus maneuver fuel, per day, FROUND 0.01 ('f', 2) (2243-2259). For a solar array power plant
        // the game leaves out the idle power term (2245) and shows the line only when the burn is above 0 (2258).
        let solar = is_solar_power_plant(r);
        let idle_burn = (if solar { 0.0 } else { (c.idle_power_no_shields * DAY) / POWER_PER_FUEL }) + c.maneuver_fuel_rate * DAY;
        let rate = fround(idle_burn, 0.01);
        let burn = if rate < 0.0 { idle_burn.ceil() } else { rate };
        let days = if burn > 0.0 { fround(c.fuel_capacity / burn, 0.1) } else { 0.0 };
        if !solar || burn > 0.0 {
            add("maneuverFuelRate", "Fuel use idling", format!("{} units per real day ({} days)", grouped(burn, 2), grouped(days, 1)), Some(2259));
        }
    }
    // AVIONICS sensor, `if(m_Sensor.Volume())` (2480): double meters = ceil(m_SensorRange / FeetPerMeter()) (2491).
    if truthy(r.sensor.volume) {
        add("sensorRange", "Sensor coverage radius", format!("{} m", grouped((c.sensor_range / FEET_PER_METER).ceil(), 0)), Some(2491));
    }
    // HOLD, `if(m_HoldVolume)` (2983).
    if truthy(r.hold_volume) {
        add("holdCapacity", "Cargo hold", format!("room for {} commodities", grouped(c.hold_capacity, 0)), Some(2988));
    }
    add("turnRate", "Turn rate", format!("{} °/s", sig3((c.turn_rate * 180.0) / PI)), None);
    if c.life_support_needed > 0.0 {
        add("lifeSupportNeeded", "Life support needed", format!("{} {M3} more", grouped(c.life_support_needed, 0)), None);
    }
    out
}
