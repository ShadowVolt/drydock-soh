// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The game's ship report as lines of plain text (checks/report-text.ts; AuScReport::ReportAnalysis, OpenShoresMain@1c4a45c
//! src/lib/data/designs/auscreport.cpp:1675-3222), for the sections Drydock shows, in the report's order, words and number formats. Bare line numbers in the
//! comments are of that file. Left out: the game's headings, the summary and its build notes, the vehicle facilities, the manufacturing process and the part
//! list. One change: the game misspells "Output" as "Ouput" on all three lines that print it (2035, 2062, 2082). A line that rests on a hull volume or a
//! module Drydock can't work with says "not computed" and why, in Drydock's words.

use crate::checks::calc::{calculate, fround as rounded_to, is_solar_power_plant, nominal_power_output, to_int, truthy, CalculatedValues, FEET_PER_MOON_ORBIT};
use crate::checks::combat::{drive_gap, hull_gap, module_gap, plant_gap, CombatValues, CombatValuesHitsKey, DamageRange};
use crate::checks::data::{
    cid, game_type_name, is_warp_ftl_drive_module, max_capacitor_ftl_setting, power_needed_to_engage_ftl_drive, quality_boost_f, sys, ScSystem, CUBIC_FEET_PER_CUBIC_METER,
    GROUND_SPAWN_SIZE_LIMIT, POWER_PER_FUEL,
};
use crate::checks::delta::problem_key;
use crate::checks::modules::module_info;
use crate::checks::problem::{Problem, M3};
use crate::checks::qt_text::format_qt_double;
use crate::checks::report::{build_ship_report, BuildShipReportO, ReportStation, ShipReport, SysVol};
use crate::checks::ship_systems::{check_ship_systems, SystemCheckOptions};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::*;
use crate::format::parts::PartId;
use crate::format::units::FEET_PER_METER;
use crate::js::jsnum::{fround, js_min, js_round, to_fixed, to_int32, to_js_string};
use crate::js::jsstr::cmp_utf16;
use crate::planned::Makers;
use std::collections::HashSet;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

named! {
    pub enum ReportSection {
        Hull = "hull",
        Engineering = "engineering",
        Fuel = "fuel",
        Sensors = "sensors",
        Shields = "shields",
        Weapons = "weapons",
        Crew = "crew",
        Damage = "damage",
        Quarters = "quarters",
    }
}

#[derive(Clone)]
pub struct ReportLine {
    /// What the line shows, with a part id where several parts print it ('weapons.bay.263.count').
    pub key: String,
    pub text: String,
    /// How deep the report nests it under its heading; the report's fourth level is shown at 2.
    pub indent: f64,
    /// The report's red and yellow.
    pub tone: Option<ReportLineTone>,
    /// 'drydock' marks a line the game's report doesn't have.
    pub from: ReportLineFrom,
}

named! {
    pub enum ReportLineTone {
        Bad = "bad",
        Warn = "warn",
    }
}

named! {
    pub enum ReportLineFrom {
        Game = "game",
        Drydock = "drydock",
    }
}

#[derive(Clone)]
pub struct ReportLinesResult {
    pub section: ReportSection,
    pub lines: Vec<ReportLine>,
}

// ------------------------------------------------------------------ the report's number formats

/// The digits a text starts with, after its minus sign, grouped by threes.
fn group(s: &str) -> String {
    let (sign, rest) = s.strip_prefix('-').map_or(("", s), |rest| ("-", rest));
    let n = rest.bytes().take_while(u8::is_ascii_digit).count();
    let mut out = String::with_capacity(s.len() + n / 3);
    out.push_str(sign);
    for (i, c) in rest[..n].char_indices() {
        if i > 0 && (n - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out + &rest[n..]
}

/// %L1 of an integer, and of a double with 'f' and this many digits.
fn num_to(x: f64, digits: u32) -> String {
    group(&to_fixed(x, digits))
}

fn num(x: f64) -> String {
    num_to(x, 0)
}

/// %L1 of a double with no format given: six significant digits, grouped, or an exponent from a million up.
fn num_g(x: f64) -> String {
    let s = format_qt_double(x);
    if s.contains('e') { s } else { group(&s) }
}

/// source: OpenShoresMain@1c4a45c src/lib/global/world/dbcommodity.h:3390-3426 (DbCommodity::QualityDesc).
fn quality_word(q: f64) -> &'static str {
    const WORDS: [(f64, &str); 9] =
        [(255.0, "Perfect"), (247.0, "Excellent"), (231.0, "Superb"), (207.0, "Fine"), (175.0, "Good"), (135.0, "Fair"), (87.0, "Poor"), (31.0, "Bad"), (1.0, "Flawed")];
    WORDS.iter().find(|w| q >= w.0).map_or("?Qual", |w| w.1)
}

fn module_name(cid: u16) -> String {
    module_info(cid).map_or_else(|| format!("module {cid}"), |m| m.name)
}

// ------------------------------------------------------------------ sections

/// One section's lines as they are written.
struct Lines {
    section: ReportSection,
    lines: Vec<ReportLine>,
}

const BAD: Option<ReportLineTone> = Some(ReportLineTone::Bad);
const WARN: Option<ReportLineTone> = Some(ReportLineTone::Warn);

impl Lines {
    fn line(&mut self, indent: u8, key: &str, text: impl Into<String>, tone: Option<ReportLineTone>, from: ReportLineFrom) {
        self.lines.push(ReportLine { key: format!("{}.{key}", self.section.name()), text: text.into(), indent: f64::from(indent), tone, from });
    }

    fn add(&mut self, indent: u8, key: &str, text: impl Into<String>) {
        self.line(indent, key, text, None, ReportLineFrom::Game);
    }

    fn toned(&mut self, indent: u8, key: &str, text: impl Into<String>, tone: Option<ReportLineTone>) {
        self.line(indent, key, text, tone, ReportLineFrom::Game);
    }

    /// Drydock's line saying what isn't computed and why.
    fn missing(&mut self, why: &str, indent: u8, key: &str, what: &str) {
        self.line(indent, key, format!("{what} not computed: {why}"), None, ReportLineFrom::Drydock);
    }

    /// The line, or why it isn't computed.
    fn unless(&mut self, why: Option<&String>, indent: u8, key: &str, what: &str, text: impl FnOnce() -> String) {
        self.unless_toned(why, indent, key, what, text, None);
    }

    fn unless_toned(&mut self, why: Option<&String>, indent: u8, key: &str, what: &str, text: impl FnOnce() -> String, tone: Option<ReportLineTone>) {
        match why {
            Some(why) => self.missing(why, indent, key, what),
            None => self.toned(indent, key, text(), tone),
        }
    }

    /// "<module> Q<quality>", and whether the module is one Drydock knows for that system.
    fn module(&mut self, indent: u8, key: &str, what: &str, (module, quality): (u16, f64), system: ScSystem, after: &str) -> bool {
        let why = module_gap(module, &system);
        self.unless(why.as_ref(), indent, key, what, || format!("{} Q{}{after}", module_name(module), to_js_string(quality)));
        why.is_none()
    }
}

fn of(s: &SysVol) -> (u16, f64) {
    (s.module, s.quality)
}

/// What every section reads.
struct Figures<'a> {
    r: &'a ShipReport,
    c: &'a CalculatedValues,
    v: &'a CombatValues,
    /// hull_gap(r).
    no_hull: Option<String>,
    /// A final design prints no "slow", "weak" or shortage marks.
    is_final: bool,
    station: bool,
}

/// source: OpenShoresMain@1c4a45c src/lib/util/audef.h:729-737 (SC_Station).
const SC_STATION: f64 = 4.0;
/// AuDesign::Final, as ShipReport.state has it.
const FINAL: u8 = 1;

/// 1832-1907.
fn hull_lines(o: &mut Lines, f: &Figures) {
    let Figures { r, c, v, no_hull, station, .. } = f;
    let no_hull = no_hull.as_ref();
    let no_module = module_gap(r.hull.module, &sys::HULL);
    // The material's name: the hull module's without " Hull" (HullMaterial, 1836).
    o.unless(no_module.as_ref(), 0, "construction", "Hull module", || {
        let name = module_name(r.hull.module);
        format!("{} Q{} Construction", name.strip_suffix(" Hull").unwrap_or(&name), to_js_string(r.hull.quality))
    });
    // FormatArmorFactors takes floats and rounds both up (OpenShoresMain@1c4a45c src/lib/global/core/auglobal.cpp:2135-2148).
    o.unless(no_hull.or(no_module.as_ref()), 0, "armor", "Armor", || {
        let absorb = js_min(fround(fround(v.absorb) * 100.0).ceil(), 100.0);
        let factors = format!("{}%+{}hp Damage", to_js_string(absorb), to_js_string(fround(v.block).ceil()));
        if truthy(v.armor_level) { format!("Armor {} Absorbs {factors}", format_qt_double(rounded_to(v.armor_level, 0.01))) } else { format!("Unarmored Absorbs {factors}") }
    });
    // float frame = round(SkeletonLevel() * 100) (1853).
    o.unless(no_hull, 0, "framework", "Framework", || format!("Framework {}% of Structure", format_qt_double(js_round(fround(v.framework_share * 100.0)))));
    o.unless(no_hull, 0, "volume", "Volume", || format!("{}{M3} Volume", num(r.hull_volume)));
    // The game's quirk: GroundSpawnSizeLimit is feet where the build notes use it (757), and here it is held against meters (1874-1887).
    let ground_limit = GROUND_SPAWN_SIZE_LIMIT * 2.0;
    for (axis, key, name) in [(1, "length", "Length"), (0, "width", "Width"), (2, "height", "Height")] {
        let meters = r.hull_extents.as_ref().map_or(0.0, |b| rounded_to((b.max[axis] - b.min[axis]) / FEET_PER_METER, 0.01));
        let mark = if !station && meters > ground_limit { ", Must be Built at Station" } else { "" };
        o.add(1, key, format!("{}m {name}{mark}", num(meters)));
    }
    o.unless(no_hull, 0, "mass", "Mass", || format!("{}kg Mass", num(c.mass_kg)));
    o.add(1, "massEquipment", format!("{}kg Equipment", num(c.mass_equipment_kg)));
    o.add(1, "massFuel", format!("{}kg Fuel", num(c.mass_fuel_kg)));
    o.unless(no_hull, 1, "massHull", "Hull mass", || format!("{}kg Hull", num(c.mass_hull_kg)));
    o.add(0, "model", "Model Size");
    o.add(1, "faces", format!("{} Faces", num(r.face_count)));
    o.add(1, "triangles", format!("{} Triangles", num(r.triangle_count)));
}

/// 1910-2230.
fn engineering_lines(o: &mut Lines, f: &Figures) {
    let Figures { r, c, v, no_hull, is_final, station } = f;
    let no_hull = no_hull.as_ref();
    let shielded = truthy(r.shield.volume);
    if !truthy(r.capacitor.volume) && !truthy(r.power_plant.volume) && !truthy(r.maneuver_drive.volume) && r.ftl_drives.is_empty() {
        return;
    }
    let no_drive = drive_gap(r);

    if truthy(r.maneuver_drive.volume) {
        o.add(0, "maneuver", format!("{}{M3} Maneuver Drive", num(r.maneuver_drive.volume)));
        if o.module(1, "maneuver.module", "Maneuver drive module", of(&r.maneuver_drive), sys::MANEUVER_DRIVE, "") {
            // Both rounded up to whole meters (1921-1946).
            let accm = to_int((c.acceleration / FEET_PER_METER).ceil());
            let vaccm = to_int((c.acceleration_vert / FEET_PER_METER).ceil());
            let slow = !is_final && !station && accm < 200.0;
            let mark = match () {
                () if *is_final => "",
                () if *station => " STATION",
                () if slow => " SLOW",
                () if accm >= 500.0 => " FAST",
                () => "",
            };
            let weak = !is_final && !station && vaccm < 10.0;
            let warn = |x: bool| if x { WARN } else { None };
            o.unless_toned(no_hull, 1, "acceleration", "Acceleration", || format!("{}m/sec² Acceleration{mark}", num(accm)), warn(slow));
            let mark = if weak { " WEAK" } else { "" };
            o.unless_toned(no_hull, 1, "accelerationVert", "Vertical Acceleration", || format!("{}m/sec² Vertical Acceleration{mark}", num(vaccm)), warn(weak));
        }
    }

    // 1949-1981.
    if let Some(why) = &no_drive {
        o.missing(why, 0, "power", "Power Consumption");
    } else {
        let shields = r.shield.volume > 0.0;
        let tw = |x: f64| format!("{} Terawatts", format_qt_double(rounded_to(x, 0.0001)));
        let idling = "Life Support, Maneuver Drive, Sensor Powered On.";
        let holding = "Life Support, Sensor Powered On. Maneuver Drive Holding.";
        let down = if shields { " Shields Down." } else { "" };
        o.add(0, "power", "Power Consumption");
        o.add(1, "power.idle", format!("{} Idling: {idling}{down}", tw(c.idle_power_no_shields)));
        if shields {
            o.add(1, "power.idleShields", format!("{} Idling with Shields Up: {idling} Shields Up.", tw(c.idle_power_with_shields)));
        }
        o.add(1, "power.hold", format!("{} Holding: {holding}{down}", tw(c.hold_power_no_shields)));
        if shields {
            o.add(1, "power.holdShields", format!("{} Holding with Shields Up: {holding} Shields Up.", tw(c.hold_power_with_shields)));
        }
    }

    // 1984-2019.
    let no_capacitor = module_gap(r.capacitor.module, &sys::CAPACITOR);
    o.add(0, "capacitor", format!("{}{M3} Capacitor", num(r.capacitor.volume)));
    if o.module(1, "capacitor.module", "Capacitor module", of(&r.capacitor), sys::CAPACITOR, "") {
        o.add(1, "capacitor.storage", format!("Storage {} Terajoules.", num_to(c.capacitor_max, 2)));
        if !is_final && no_drive.is_none() && c.capacitor_max < c.idle_power_with_shields * 60.0 {
            o.toned(1, "capacitor.short", "Less Than 60 sec. Capacitor While Idling", WARN);
        }
    }

    // 2022-2103.
    o.add(0, "plant", format!("{}{M3} Power Plant", num(r.power_plant.volume)));
    if o.module(1, "plant.module", "Power plant module", of(&r.power_plant), sys::POWER_PLANT, "") {
        let output = nominal_power_output(r, c);
        let with_shields = if shielded { " With Shields Up" } else { "" };
        o.add(1, "plant.output", format!("Output {} Terawatts", num_to(output, 2)));
        if let Some(why) = &no_drive {
            o.missing(why, 1, "plant.idle", "Idle demand");
        } else if !is_final && c.idle_power_with_shields > output && truthy(r.power_plant.volume) && c.fuel_burn_rate > 0.0 {
            let needs = (c.idle_power_with_shields - output) / output;
            let volume = num(to_int((needs * r.power_plant.volume).ceil()));
            o.toned(1, "plant.needed", format!("{volume}{M3} NEEDED to Meet Idle Demand{with_shields}"), BAD);
        } else if output > c.idle_power_with_shields {
            o.unless(no_capacitor.as_ref(), 1, "plant.fill", "Capacitor Fill Time", || {
                format!("Capacitor Fill Time {} sec While Idling{with_shields}", num_g(v.capacitor_fill_sec.unwrap_or(0.0)))
            });
        } else {
            o.toned(1, "plant.insufficient", format!("Insufficient Power for Idle Demand{with_shields}"), BAD);
        }
        if is_solar_power_plant(r) {
            o.add(1, "plant.starlight", "Output depends on starlight");
        }
    }

    for (id, d) in &r.ftl_drives {
        ftl_lines(o, f, *id, d, no_capacitor.as_ref());
    }
}

/// 2105-2228.
fn ftl_lines(o: &mut Lines, f: &Figures, id: PartId, d: &SysVol, no_capacitor: Option<&String>) {
    let c = f.c;
    let key = |k: &str| format!("ftl.{id}{k}");
    o.add(0, &key(""), format!("{}{M3} FTL Drive", num(d.volume)));
    if !o.module(1, &key(".module"), "FTL drive module", of(d), sys::FTL_DRIVE, &format!(", Part Id {id}")) {
        return;
    }
    if let Some(why) = &f.no_hull {
        o.missing(why, 1, &key(".engage"), "Volume to engage");
        return;
    }
    let needed = (c.ftl_drive_units_to_engage / CUBIC_FEET_PER_CUBIC_METER).ceil();
    let short = d.volume < needed;
    let warp = is_warp_ftl_drive_module(d.module);
    let max = max_capacitor_ftl_setting(d.module, d.quality, c.ftl_drive_units_to_engage, c.capacitor_max);
    // PowerNeededToEngageFTLDrive (4592-4623): a warp setting takes 2 x setting + 1 times the power of the first.
    let power = |setting: f64| {
        let units = (power_needed_to_engage_ftl_drive(c.ftl_drive_units_to_engage) * (setting * 2.0 + 1.0)) / quality_boost_f(d.quality);
        format!("{} Terajoules to Engage", num_to(units, 2))
    };

    o.toned(1, &key(".engage"), format!("{}{M3} {} to Engage", num(needed), if short { "NEEDED" } else { "Sufficient" }), if short { BAD } else { None });
    if !short {
        // "Maximum Warp Factor 0" beside INADEQUATE CAPACITOR is the game's own output (max is -1 there and the line adds 1): OpenShoresMain@1c4a45c
        // src/lib/data/designs/auscreport.cpp:2163, 2166.
        if warp {
            o.unless(no_capacitor, 1, &key(".max"), "Maximum Warp Factor", || format!("Maximum Warp Factor {}", to_js_string(max + 1.0)));
        } else {
            let (negative, neutral) = (if max >= 1.0 { ", Negative" } else { "" }, if max >= 2.0 { ", Neutral" } else { "" });
            o.unless(no_capacitor, 1, &key(".max"), "Polarities", || format!("Polarities: Positive{negative}{neutral}"));
        }
    }
    o.add(1, &key(".power"), power(0.0) + if warp { " at Warp 1" } else { "" });
    if no_capacitor.is_some() {
        return;
    }
    if warp && !short && max > 0.0 {
        o.add(1, &key(".powerMax"), format!("{} at Warp {}", power(max), to_js_string(max + 1.0)));
    }
    if max < 0.0 {
        o.toned(1, &key(".capacitor"), "INADEQUATE CAPACITOR to Engage", BAD);
    }
}

const DAY: f64 = 24.0 * 3600.0;

/// 2231-2340.
fn fuel_lines(o: &mut Lines, f: &Figures) {
    let Figures { r, c, .. } = f;
    let solar = is_solar_power_plant(r);
    if !truthy(r.fuel_volume) {
        let needs_fuel = !solar || r.maneuver_drive.module == cid::ROCKET_DRIVE_MODULE;
        o.toned(0, "none", "NO FUEL", if needs_fuel { BAD } else { None });
        return;
    }
    o.add(0, "volume", format!("{}{M3} Fuel Cell", num(r.fuel_volume)));
    o.add(0, "capacity", format!("{} Units of Hydrogen (H²)", num(c.fuel_capacity)));
    if let Some(why) = plant_gap(r).or_else(|| drive_gap(r)) {
        o.missing(&why, 1, "idle", "Fuel use");
        return;
    }
    let per_day = |power: f64| (power * DAY) / POWER_PER_FUEL;
    let mut line = |key: &str, burn: f64, when: &str| {
        let days = if burn > 0.0 { rounded_to(c.fuel_capacity / burn, 0.1) } else { 0.0 };
        o.add(1, key, format!("{} days at {} Units H² per Real Day {when}", num_to(days, 1), num_to(burn, 2)));
    };
    // Idling falls back to a whole number when FROUND's int overflows (2246-2250, 2269-2273); holding doesn't (2291, 2314).
    let idling = |burn: f64| {
        let rounded = rounded_to(burn, 0.01);
        if rounded < 0.0 { burn.ceil() } else { rounded }
    };
    let idle = idling((if solar { 0.0 } else { per_day(c.idle_power_no_shields) }) + c.maneuver_fuel_rate * DAY);
    if !solar || idle > 0.0 {
        line("idle", idle, "Idling");
    }
    if solar {
        return;
    }
    let shielded = truthy(r.shield.volume);
    if shielded {
        line("idleShields", idling(per_day(c.idle_power_with_shields)), "Idling with Shields Up");
    }
    line("hold", rounded_to(per_day(c.hold_power_no_shields), 0.01), "Holding");
    if shielded {
        line("holdShields", rounded_to(per_day(c.hold_power_with_shields), 0.01), "Holding with Shields Up");
    }
}

fn type_name(ty: u8) -> String {
    game_type_name(ty).map_or_else(|| format!("Part type {ty}"), str::to_owned)
}

/// source: OpenShoresMain@1c4a45c src/lib/data/designs/auscparts.cpp:15663-15671, 17012-17020 (ReportDesc). Some stations' names end in their effect's number:
/// PartName's overrides (OpenShoresMain@1c4a45c src/lib/data/designs/auscparts.cpp:15988-18047).
fn station_name(ty: u8, effect: f64, module: u16) -> String {
    let mut name = type_name(ty);
    if matches!(ty, STATION_ENGINEER | STATION_FIRE_CONTROL | STATION_TRANSPORTER | CONSOLE_ENGINEER | CONSOLE_FIRE_CONTROL | CONSOLE_TRANSPORTER) {
        name = format!("{name} {}", to_js_string(effect + 1.0));
    }
    if module == cid::INVALID { name } else { format!("{name}, {}", module_name(module)) }
}

/// A list the game sorts through a QMultiMap keyed by the line itself: by UTF-16 code unit, so id 10 comes before id 9.
fn sorted_list(o: &mut Lines, key: &str, mut items: Vec<(PartId, String)>) {
    items.sort_by(|a, b| cmp_utf16(&a.1, &b.1));
    for (id, text) in items {
        o.add(1, &format!("{key}.{id}"), text);
    }
}

/// source: OpenShoresMain@1c4a45c src/lib/util/audef.h:1349-1357 (FeetPerMoonOrbit, FeetPerOrbit).
const FEET_PER_ORBIT: f64 = 214800.0 * FEET_PER_METER;

/// The avionics up to the shields (2342-2507).
fn sensor_lines(o: &mut Lines, f: &Figures) {
    let Figures { r, c, v, station, .. } = f;
    let stations: Vec<(&PartId, &ReportStation)> = r.command_stations.iter().chain(&r.crew_stations).chain(&r.designer_stations).collect();
    if !stations.is_empty() || !r.transporters.is_empty() {
        o.module(0, "stations", "Command module", (r.cnc_module, r.cnc_q), sys::COMMAND_AND_CONTROL, "");
        // TradeRangeM (OpenShoresMain@1c4a45c src/lib/util/audef.h:2720-2724).
        if *station {
            o.add(1, "serviceRange", format!("Station Service Range {}m", format_qt_double(50.0 + 4.0 * r.cnc_q)));
        }
        let mut items: Vec<(PartId, String)> = stations.iter().map(|(id, s)| (**id, format!("{}, Part Id {id}", station_name(s.ty, s.effect, s.module)))).collect();
        items.extend(r.transporters.iter().map(|(id, s)| (*id, format!("{}, {} Pads, Part Id {id}", station_name(s.ty, s.effect, s.module), to_js_string(s.pads)))));
        sorted_list(o, "station", items);
    }
    if !r.service_panels.is_empty() {
        o.add(0, "panels", "Service Panels");
        sorted_list(o, "panel", r.service_panels.iter().map(|(id, p)| (*id, format!("{}, Part Id {id}", type_name(p.ty)))).collect());
    }
    if !r.status_displays.is_empty() {
        // The game's quirk: a ship with decal displays only (its name, a flag) gets the title and no list. Which ones are decals: OpenShoresMain@1c4a45c
        // src/lib/data/designs/auscreporthelpers.cpp:1131-1138 (IsDecal).
        o.add(0, "displays", "Status Displays");
        let shown = r.status_displays.iter().filter(|(_, d)| !matches!(d.ty, BERTH_NAME | CAPT_NAME | EMPIRE_FLAG | EMPIRE_NAME | SHIP_NAME));
        sorted_list(o, "display", shown.map(|(id, d)| (*id, format!("{}, Part Id {id}", type_name(d.ty)))).collect());
    }
    if !r.game_tables.is_empty() {
        o.add(0, "gameTables", format!("{} Game Tables", num(r.game_tables.len() as f64)));
    }
    if truthy(r.life_support.volume) {
        o.add(0, "lifeSupport", format!("{}{M3} Life Support", num(r.life_support.volume)));
        o.module(1, "lifeSupport.module", "Life support module", of(&r.life_support), sys::LIFE_SUPPORT, "");
    }
    if truthy(r.sensor.volume) {
        o.add(0, "sensor", format!("{}{M3} Sensor", num(r.sensor.volume)));
        if o.module(1, "sensor.module", "Sensor range", of(&r.sensor), sys::SENSOR, "") {
            let ft = c.sensor_range;
            let reach = if ft > FEET_PER_ORBIT * 15.0 {
                "System Range"
            } else if ft > FEET_PER_ORBIT / 2.0 {
                "Planetary Range"
            } else if ft > FEET_PER_MOON_ORBIT {
                "Orbital Range"
            } else {
                "Short Range"
            };
            o.add(1, "sensor.range", format!("{reach} {}m Coverage Radius", num((ft / FEET_PER_METER).ceil())));
            let pc = num_to(v.warp_signature_pc.unwrap_or(0.0), 1);
            o.add(1, "sensor.warp", format!("{pc}pc Warp Signature Detection Range if Equipped with Warp FTL Drive"));
        }
    }
}

/// 2509-2523.
fn shield_lines(o: &mut Lines, f: &Figures) {
    let s = &f.r.shield;
    if !truthy(s.volume) {
        return;
    }
    o.add(0, "volume", format!("{}{M3} Shield", num(s.volume)));
    if o.module(1, "module", "Shield strength", of(s), sys::SHIELD, "") {
        o.add(1, "absorbs", format!("Absorbs {}hp per Side: Above, Below, Port, Starboard, Fore, Aft", num(f.v.shield_per_side.unwrap_or(0.0))));
    }
}

/// A firing bay's words: what it has, how it fires, one round, all of them.
struct BayWords {
    count: &'static str,
    verb: &'static str,
    one: &'static [&'static str],
    all: &'static str,
}

fn bay_words(module: u16) -> Option<BayWords> {
    match module {
        cid::BALLISTIC_WEAPON_BAY_MODULE => Some(BayWords { count: "Cannon Barrels", verb: "Firing", one: &["One Round"], all: "Full Barrage" }),
        cid::ENERGY_WEAPON_BAY_MODULE => Some(BayWords { count: "Beam Projectors", verb: "Firing", one: &["One Beam"], all: "Full Bundle" }),
        cid::WEAPON_DEPLOYMENT_BAY_MODULE => Some(BayWords { count: "Ejector Racks", verb: "Dropping", one: &["One Bomb"], all: "Full Load" }),
        cid::WEAPON_LAUNCHER_BAY_MODULE => Some(BayWords { count: "Launchers", verb: "Launching", one: &["One Rocket", "One Missile"], all: "Full Volley" }),
        _ => None,
    }
}

fn damage(min: f64, max: f64, x: &DamageRange) -> String {
    let radius = x.radius_m.map_or_else(String::new, |m| format!(", {}m Radius", num_g(m)));
    format!("Damage {}-{}hp{radius}", num(min), num(max))
}

/// AuItem::ListDesc of a new item: name, quality word, quality (OpenShoresMain@1c4a45c src/lib/data/economy/auitem.cpp:1421-1457).
fn example(verb: &str, x: &DamageRange, quality: f64) -> String {
    format!("Example {verb} {} {} Q{}", x.name, quality_word(quality), to_js_string(quality))
}

/// 2525-2925.
fn weapon_lines(o: &mut Lines, f: &Figures) {
    let Figures { r, v, no_hull, .. } = f;
    for b in &v.bays {
        let Some(s) = r.bays.get(&b.part) else { continue };
        let key = |k: &str| format!("bay.{}{k}", b.part);
        o.add(0, &key(""), format!("Bay {}, {}{M3}", b.part, num(s.volume)));
        if !o.module(1, &key(".module"), "Bay figures", of(s), sys::WEAPON, "") || !truthy(s.volume) {
            continue;
        }
        if let Some(words) = bay_words(b.module) {
            o.add(1, &key(".count"), format!("{} {}", num(b.count), words.count));
            o.add(1, &key(".range"), format!("Targeting Range {}m", num(b.range_m)));
            if let Some(shots) = b.shots {
                let shots = if shots == 1.0 { "One Shot of Energy Weapon".into() } else { format!("{} Consecutive Shots of Energy Weapons", num(shots)) };
                o.add(2, &key(".shots"), format!("Capacitor Adequate for {shots} at Full Power"));
            }
            for (i, (x, one)) in b.rounds.iter().zip(words.one).enumerate() {
                o.add(1, &key(&format!(".example.{i}")), example(words.verb, x, s.quality));
                o.add(2, &key(&format!(".one.{i}")), format!("{one} {}", damage(x.min, x.max, x)));
                o.add(2, &key(&format!(".all.{i}")), format!("{} of {} {}", words.all, num(b.count), damage(x.all_min, x.all_max, x)));
            }
            continue;
        }
        o.add(1, &key(".range"), format!("Range {}m", num(b.range_m)));
        if let Some(h) = &b.harvest {
            o.add(1, &key(".harvest"), format!("Harvest {}u at {}m", to_js_string(h.units), num(h.at_m)));
            let shots = if b.shots == Some(1.0) { "One Shot".into() } else { format!("{} Consecutive Shots", num(b.shots.unwrap_or(0.0))) };
            o.add(1, &key(".shots"), format!("Capacitor Adequate for {shots} at Full Power"));
        } else {
            let force = b.tractor.as_ref().map_or(0.0, |t| t.force_ms2);
            o.unless(no_hull.as_ref(), 1, &key(".force"), "Force", || format!("Force {}m/sec² vs Ship of Equal Mass", num_g(force)));
        }
    }

    if v.turrets.is_empty() {
        return;
    }
    o.add(0, "turrets", format!("{} Turrets", num(v.turrets.len() as f64)));
    for t in &v.turrets {
        let Some(s) = r.turrets.get(&t.part) else { continue };
        let key = |k: &str| format!("turret.{}{k}", t.part);
        let verb = if t.module == cid::WEAPON_LAUNCHER_TURRET_MODULE { "Launching" } else { "Firing" };
        o.add(1, &key(""), format!("Turret - {}", t.part));
        if !o.module(2, &key(".module"), "Turret figures", (s.module, s.quality), sys::TURRET, "") {
            continue;
        }
        o.line(2, &key(".range"), format!("Range {}m", num(t.range_m)), None, ReportLineFrom::Drydock);
        for (i, x) in t.rounds.iter().enumerate() {
            o.add(2, &key(&format!(".example.{i}")), example(verb, x, s.quality));
            o.add(2, &key(&format!(".one.{i}")), damage(x.min, x.max, x));
        }
    }
}

/// The crew (OpenShoresMain@063e763 src/lib/data/designs/auscreport.cpp:2939-2959): the crew stations with the transporters (CrewStationCount,
/// OpenShoresMain@063e763 src/lib/data/designs/auscreport.h:237-240), then drivers, pilots, boatmen, turret gunners and guards, each only when there is one.
fn crew_lines(o: &mut Lines, f: &Figures) {
    let r = f.r;
    for (key, n, name) in [
        ("stations", (r.crew_stations.len() + r.transporters.len()) as f64, "Crew Stations"),
        ("drivers", r.park_ground, "Drivers"),
        ("pilots", r.park_space + r.park_rocket, "Pilots"),
        ("boatmen", r.park_water, "Boatmen"),
        ("gunners", r.turrets.len() as f64, "Turret Gunners"),
        ("guards", r.guard_posts.len() as f64, "Guards"),
    ] {
        if truthy(n) {
            o.add(0, key, format!("{} {name}", num(n)));
        }
    }
}

/// The quarters and the hold (2948-2994).
fn quarters_lines(o: &mut Lines, f: &Figures) {
    let Figures { r, c, v, .. } = f;
    // IsFirstClass and IsSecondClass (OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.h:555-571).
    let passengers = match (r.has_bar, r.has_pantry) {
        (true, _) => "1st Class Passenger Berths",
        (false, true) => "2nd Class Passenger Berths",
        (false, false) => "3rd Class Passenger Berths",
    };
    for (key, n, name) in [
        ("capt", r.capt_berths, "Capt Berths"),
        ("officer", r.officer_berths, "Officer Berths"),
        ("crew", r.crew_berths, "Crew Berths"),
        ("troop", r.troop_berths, "Troop Berths"),
        ("passenger", r.passenger_berths, passengers),
    ] {
        if truthy(n) {
            o.add(0, key, format!("{} {name}", num(n)));
        }
    }
    if truthy(r.cryo_berth_volume) {
        o.add(0, "cryo", format!("{} Cryo Berths", num(v.cryo_berths)));
    }
    if truthy(r.hold_volume) {
        o.add(0, "hold", format!("{}{M3} Storage Space", num(r.hold_volume)));
        o.add(0, "hold.commodities", format!("Room for {} Commodities", num(c.hold_capacity)));
        o.add(0, "hold.teu", format!("Room for {} TEUs", num(v.teu)));
    }
}

/// 3038-3111.
fn damage_lines(o: &mut Lines, f: &Figures) {
    use CombatValuesHitsKey::*;
    let hits = |k: CombatValuesHitsKey| f.v.hits.get(&k).copied().unwrap_or(0.0);
    let why = f.no_hull.clone().or_else(|| module_gap(f.r.hull.module, &sys::HULL));
    if why.is_none() && !truthy(hits(Total)) {
        return;
    }
    let list = |o: &mut Lines, items: &[(CombatValuesHitsKey, &str)]| {
        for (key, name) in items.iter().filter(|x| truthy(hits(x.0))) {
            o.add(2, key.name(), format!("{} {name}", num(hits(*key))));
        }
    };
    o.unless(why.as_ref(), 0, "total", "Total Hit Points", || format!("{} Total Hit Points", num(hits(Total))));
    if why.is_some() || truthy(hits(Structure)) {
        o.unless(why.as_ref(), 1, "structure", "Structure Hit Points", || format!("{} Structure Hit Points", num(hits(Structure))));
        list(o, &[(Framework, "Framework"), (Fuel, "Fuel Cell"), (Hold, "Hold"), (Hull, "Hull")]);
    }
    if !truthy(hits(Equipment)) {
        return;
    }
    // int systems = NonStructureHits() (3071): past 2,147,483,647 it prints below 0.
    o.add(1, "equipment", format!("{} Equipment Hit Points", num(f64::from(to_int32(hits(Equipment))))));
    list(
        o,
        &[
            (Capacitor, "Capacitor"),
            (Command, "Command and Control"),
            (Ftl, "FTL Drive"),
            (LifeSupport, "Life Support"),
            (Maneuver, "Maneuver Drive"),
            (Medical, "Medical"),
            (PowerPlant, "Power Plant"),
            (Sensor, "Sensor"),
            (Shield, "Shield"),
            (Launcher, "Space Vehicle Launch"),
            (Runway, "Runway"),
            (Transporter, "Transporter"),
            (Turret, "Turret"),
            (Weapon, "Weapon"),
        ],
    );
}

type Writes = fn(&mut Lines, &Figures);

/// The sections in the report's order.
const SECTIONS: [(ReportSection, Writes); 9] = [
    (ReportSection::Hull, hull_lines),
    (ReportSection::Engineering, engineering_lines),
    (ReportSection::Fuel, fuel_lines),
    (ReportSection::Sensors, sensor_lines),
    (ReportSection::Shields, shield_lines),
    (ReportSection::Weapons, weapon_lines),
    (ReportSection::Crew, crew_lines),
    (ReportSection::Quarters, quarters_lines),
    (ReportSection::Damage, damage_lines),
];

/// The report's lines by section, in the report's order; `only` picks sections, and one with nothing to print is left out. The avionics are in two sections,
/// 'sensors' (with the stations, the displays and the life support) and 'shields', and the quarters and the hold in one. `c` is calculate(r) and `v`
/// combat_report(r, c).
pub fn report_lines(r: &ShipReport, c: &CalculatedValues, v: &CombatValues, only: Option<&[ReportSection]>) -> Vec<ReportLinesResult> {
    let f = Figures { r, c, v, no_hull: hull_gap(r), is_final: r.state == FINAL, station: r.structure == SC_STATION };
    let written = SECTIONS.into_iter().filter(|(section, _)| only.is_none_or(|o| o.contains(section))).map(|(section, write)| {
        let mut o = Lines { section, lines: vec![] };
        write(&mut o, &f);
        ReportLinesResult { section, lines: o.lines }
    });
    written.filter(|x| !x.lines.is_empty()).collect()
}

/// The system checks that block finalizing at the design's Min Quality and pass at `quality`: the ship works with the parts the user expects, and the game still
/// refuses it. `at_min` is the design's problems (check_design's); the answer is the ones of those that differ. The size checks don't run, since no quality
/// changes them.
pub fn quality_gap(d: &Arc<Design>, quality: f64, at_min: &[Problem]) -> Result<Vec<Problem>, SohError> {
    let blocking = |quality: Option<f64>| -> Result<HashSet<String>, SohError> {
        let Some(r) = build_ship_report(d, &BuildShipReportO { quality })? else { return Ok(HashSet::new()) };
        let found = check_ship_systems(d, &r, &calculate(&r), &SystemCheckOptions { sizes: Some(false), ..Default::default() })?;
        Ok(found.problems.iter().filter(|p| p.blocks_finalize).map(problem_key).collect())
    };
    let (low, high) = (blocking(None)?, blocking(Some(quality))?);
    let differs = |p: &&Problem| {
        let key = problem_key(p);
        p.blocks_finalize && low.contains(&key) && !high.contains(&key)
    };
    Ok(at_min.iter().filter(differs).cloned().collect())
}
