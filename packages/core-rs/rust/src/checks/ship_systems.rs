// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The ship's system checks (checks/ship-systems.ts): AuScReport::OkToManufacture (OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:440-1056),
//! from the design name to the station limits, ported in source order. Each check site has a stable id and cites its lines in that file. Messages copy the
//! game's tr() strings with the HTML stripped and the placeholders filled as the game's .arg() calls fill them; the title is the message's first sentence and
//! the detail the rest. Only messages that set isOk = false block finalize. The game walks QHash containers (FTL drives, turrets, bays, station types) in an
//! unspecified order; here they are walked in ascending part id (or part type) order.

use crate::checks::blueprint_v2::{compressed_caveat, compressed_size_check_of, old_figure, CompressedSizeCheck, CompressedSizeOptions, Compressor, DEFAULT_COMPRESSOR_NAME, QUICK_FIGURE_NOTE};
use crate::checks::calc::{is_solar_power_plant, nominal_power_output, truthy, CalculatedValues};
use crate::checks::combat::{bay_weapon_projectors, equipment_volume_hits};
use crate::checks::data::{
    cid, game_type_name, is_warp_ftl_drive_module, is_wormhole_ftl_drive_module, max_capacitor_ftl_setting, memory_percent, CUBIC_FEET_PER_CUBIC_METER, GROUND_SPAWN_SIZE_LIMIT,
    MAX_HULL_VOLUME, MAX_MEMORY_BYTES, MAX_STATIONS_PER_TYPE, MAX_TRANSPORTERS, MAX_TURRETS,
};
use crate::checks::memory::estimate_memory_usage;
use crate::checks::problem::{format_game_number, game_problem, NotCheckable, Problem, Severity};
use crate::checks::qt_text::{format_qt_double, tr};
use crate::checks::report::ShipReport;
use crate::format::design::{encode_design_with_parts, Design, Encoded};
use crate::format::errors::{guarded, SohError};
use crate::format::part_types::{CONSOLE_ENGINEER, CONSOLE_HELM, STATION_ENGINEER, STATION_HELM};
use crate::format::parts::PartId;
use crate::format::qt_name::is_name_valid;
use crate::format::units::{FEET_PER_METER, HULL_SIZE_LIMIT_FT};
use crate::js::jsnum::{to_js_string, to_uint32};
use crate::planned::Makers;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// source: OpenShoresMain@5972fc2 src/lib/global/core/auglobal.h:1504-1515 (CubedSymbol is QChar(0xb3) on Windows and "³" elsewhere)
const CUBED_SYM: &str = "³";

const MEMORY_CAVEAT: &str = "This is an estimate of the size of the blueprint in the game's memory, calculated the game's way from the parts, faces and images; it can differ \
                             slightly from the figure the game reports.";

#[derive(Default)]
pub struct SystemCheckOptions<'a> {
    /// The zlib compressor for the compressed-size estimate, and its name for the caveat; the default one (blueprint_v2.rs) when left out.
    pub compressor: Option<Compressor<'a>>,
    /// encode_design_with_parts(d) when the caller already has it, `Some(None)` when it refused; encoded here when left out.
    pub encoded: Option<Option<&'a Encoded>>,
    /// False on the edit path: the compressed-size check's figure past the bound is the quick level-3 one, marked not exact (compressed_size_check's
    /// `exact`). True by default.
    pub exact_compressed: Option<bool>,
    /// False skips the size checks (the memory and compressed sizes), which no quality changes. True by default.
    pub sizes: Option<bool>,
}

/// What check_ship_systems finds, and what it works out on the way.
#[derive(Clone, Default)]
pub struct ShipSystems {
    pub problems: Vec<Problem>,
    /// The checks that could not run (the size checks, when the design can't be written).
    pub not_checkable: Vec<NotCheckable>,
    /// The memory estimate the size checks work out (estimate_memory_usage); None when it can't be made or they didn't run.
    pub memory: Option<f64>,
    /// The compressed-size check the size checks make; None when the design can't be written or they didn't run.
    pub compressed: Option<CompressedSizeCheck>,
}

type Text = [String; 2];

impl ShipSystems {
    fn add(&mut self, id: &str, severity: Severity, [title, detail]: Text, fix: impl AsRef<str>, parts: &[PartId]) {
        let blocks = severity == Severity::Error;
        self.problems.push(game_problem(id, severity, blocks, &title, &detail, fix.as_ref(), Some(parts), None));
    }

    fn error(&mut self, id: &str, text: Text, fix: impl AsRef<str>) {
        self.add(id, Severity::Error, text, fix, &[]);
    }

    fn error_at(&mut self, id: &str, text: Text, fix: impl AsRef<str>, parts: &[PartId]) {
        self.add(id, Severity::Error, text, fix, parts);
    }

    fn warning(&mut self, id: &str, text: Text, fix: impl AsRef<str>) {
        self.add(id, Severity::Warning, text, fix, &[]);
    }

    fn warning_at(&mut self, id: &str, text: Text, fix: impl AsRef<str>, parts: &[PartId]) {
        self.add(id, Severity::Warning, text, fix, parts);
    }

    /// A check that could not run and might have blocked finalizing.
    fn not_run(&mut self, id: &str, reason: impl Into<String>) {
        self.not_checkable.push(NotCheckable { id: id.to_owned(), reason: reason.into(), blocks_finalize: true });
    }
}

/// MemoryUsage (estimate_memory_usage, a port of the game's; None when a part body or the header doesn't decode) and the game's compressed-size check
/// (compressed_size_check, as an exact-zstd client), its old figure the qCompress(design->Pack()) size: the 4-byte length prefix qCompress adds plus the zlib
/// stream. None when the design can't be written.
fn sizes(d: &Arc<Design>, opts: &SystemCheckOptions<'_>) -> Result<Option<(Option<f64>, CompressedSizeCheck)>, SohError> {
    let made;
    let encoded = match opts.encoded {
        Some(given) => given,
        None => {
            made = guarded(|| encode_design_with_parts(d).map(Some), None)?;
            made.as_ref()
        }
    };
    let Some(encoded) = encoded else { return Ok(None) };
    let memory = guarded(|| estimate_memory_usage(d).map(Some), None)?;
    let (zlib, name) = match &opts.compressor {
        None => (old_figure(d, &encoded.payload)?, DEFAULT_COMPRESSOR_NAME),
        Some(c) => (4.0 + (c.compress)(&encoded.payload).len() as f64, &c.name[..]),
    };
    let asked = CompressedSizeOptions { zlib: Some(zlib), exact: Some(opts.exact_compressed != Some(false)), ..Default::default() };
    let check = guarded(|| compressed_size_check_of(d, encoded, &asked).map(Some), None)?;
    Ok(check.map(|c| (memory, CompressedSizeCheck { caveat: compressed_caveat(name), ..c })))
}

/// source: OpenShoresMain@5972fc2 src/lib/util/audef.h:729-737 (SPACECRAFT_STRUCTURE).
const SC_STARSHIP: f64 = 1.0;
const SC_SPACESHIP: f64 = 2.0;
const SC_STATION: f64 = 4.0;

/// Ports AuScReport::OkToManufacture lines 454-1056 for a spacecraft: every problem the game reports there, in its order. The design is only read (to measure
/// its size). `c` is calculate(r).
pub fn check_ship_systems(d: &Arc<Design>, r: &ShipReport, c: &CalculatedValues, opts: &SystemCheckOptions<'_>) -> Result<ShipSystems, SohError> {
    let mut out = ShipSystems::default();

    // --- Name (454-463) ---
    let name = r.design_name.as_deref().unwrap_or("");
    if name.is_empty() {
        // 454-458
        out.error("name-blank", tr!("Design name is blank.", ""), "Give the design a name in its properties.");
    } else if !is_name_valid(&name.encode_utf16().collect::<Vec<_>>()) {
        // 459-463
        out.error(
            "name-invalid",
            tr!("Design name <b>%1</b> is invalid.", "", name),
            "Use a name of at most 30 characters without / \\ : ! | % < > &, with single spaces between words and none at the start or end.",
        );
    }

    // --- Size (467-513) ---
    if opts.sizes != Some(false) {
        match sizes(d, opts)? {
            Some((memory, compressed)) => {
                size_checks(&mut out, memory, &compressed);
                out.memory = memory;
                out.compressed = Some(compressed);
            }
            // Listed under the ids that can block (PROBLEM_IDS), since an unmeasured size might be over the limit.
            None => {
                for id in ["memory-size-exceeded", "compressed-size-exceeded"] {
                    out.not_run(id, "the blueprint can't be written, so its size can't be measured");
                }
            }
        }
    }

    // --- Required systems (515-578) ---
    let no_volume = r.hull_volume_not_computed;
    if no_volume {
        // Not a game check: the volume a hull past the size limit would have isn't measured (geometry/volume.rs), so the checks that rest on it can't be judged.
        // The game's own "out of bounds" errors still block finalizing.
        let hulls = r.hulls_out_of_bounds.iter().map(PartId::to_string).collect::<Vec<_>>().join(", ");
        out.not_run(
            "hull-volume",
            format!(
                "The hull volume was not computed: hull {hulls} reaches more than 800 m from the origin, past the game's size limit, and the game won't finalize \
                 the design until it fits. Checked once it fits: no hull, hull too big, vertical acceleration, and FTL drive and capacitor engage; the hull and \
                 total mass, accelerations, turn rate and FTL engage units are not computed."
            ),
        );
    } else if !truthy(r.hull_volume) {
        // 516-520
        out.error("no-hull", tr!("No hull.", "Add hull."), "Add hull parts around the design.");
    } else if r.hull_volume > MAX_HULL_VOLUME {
        // 521-525
        out.error("hull-too-big", tr!("Hull too big.", "Make the hull smaller."), "Shrink or remove hull parts.");
    }

    if !truthy(r.maneuver_drive.volume) {
        // 527-531
        out.error(
            "no-maneuver-drive",
            tr!("No maneuver drive.", "Allocate hull volume to maneuver drive."),
            "In the volume allocation, give some cubic meters to the maneuver drive.",
        );
    }
    if !truthy(r.power_plant.volume) {
        // 533-537
        out.error(
            "no-power-plant",
            tr!("No power plant.", "Allocate hull volume to power plant."),
            "In the volume allocation, give some cubic meters to the power plant.",
        );
    }
    if !truthy(r.capacitor.volume) {
        // 539-543
        out.error("no-capacitor", tr!("No capacitor.", "Allocate hull volume to capacitor."), "In the volume allocation, give some cubic meters to the capacitor.");
    }
    if !truthy(r.fuel_volume) && (!is_solar_power_plant(r) || r.maneuver_drive.module == cid::ROCKET_DRIVE_MODULE) {
        // 545-549: a solar array power plant (IsSolarPowerPlant, OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.h:377-380) needs no fuel unless the
        // maneuver drive is a rocket drive. In play a ship with a solar array runs on fuel only with a rocket drive (DaVessel::RunsOnFuel,
        // OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/davessel.h:1555-1563).
        out.error("no-fuel", tr!("No fuel.", "Allocate hull volume to fuel."), "In the volume allocation, give some cubic meters to fuel.");
    }
    if !truthy(r.life_support.volume) {
        // 551-555
        out.error(
            "no-life-support",
            tr!("No life support.", "Allocate hull volume to life support."),
            "In the volume allocation, give some cubic meters to life support (at least 1 m³ per berth).",
        );
    } else if c.life_support_needed > 0.0 {
        // 556-562: %1 is QString::arg(double), %2 the cubed symbol.
        out.error(
            "life-support-inadequate",
            tr!("Life support inadequate.", "Allocate at least %1m%2 to life support.", &format_qt_double(c.life_support_needed), CUBED_SYM),
            "Give life support more volume, or remove berths.",
        );
    }

    if !has_station(r, [STATION_HELM, CONSOLE_HELM]) {
        // 564-568 (HasHelm, OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:320-326)
        out.error("no-helm", tr!("No helm.", "Add a helm station."), "Add a helm station or helm console.");
    }

    if r.structure == SC_STARSHIP {
        // 570-578
        let hits = r.ftl_drives.values().fold(0, |hits: u32, f| to_uint32(f64::from(hits) + equipment_volume_hits(f.volume)));
        if hits == 0 {
            out.error(
                "starship-no-ftl",
                tr!("Starship has no FTL drives.", "Change the structure or add an engineer station. "),
                "Add an engineer station with an FTL drive module and give it volume, or change the structure to spaceship.",
            );
        }
    }

    bounds_checks(&mut out, r);

    // --- Ground spawn and vertical acceleration (754-807), for anything but a station. ---
    if r.structure != SC_STATION {
        ground_checks(&mut out, r);
        if truthy(r.maneuver_drive.volume) && !no_volume {
            // 799-806: vaccm = (int)ceil(ManeuverAccelerationVertical() / FeetPerMeter()).
            let vaccm = (c.acceleration_vert / FEET_PER_METER).ceil();
            if vaccm < 10.0 {
                out.warning(
                    "vertical-acceleration-weak",
                    tr!("Vertical acceleration is weak.", "Allocate hull volume to maneuver drives or reduce mass."),
                    "Give the maneuver drive more volume, or reduce armor, fuel or equipment to lower the mass.",
                );
            }
        }
    }

    // --- Power and capacitor (809-816) ---
    // powerOutput is NominalPowerOutput() (809; OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:5072-5077): the fuel burn rate times PowerPerFuel, or
    // for a solar array power plant the array's output in full sunlight.
    let power_output = nominal_power_output(r, c);
    if truthy(r.power_plant.volume) && c.idle_power_with_shields > power_output && c.fuel_burn_rate > 0.0 {
        // 810-812
        out.warning(
            "power-plant-inadequate",
            tr!("Power plant is inadequate.", "Allocate hull volume to power plant or reduce idle power demand."),
            "Give the power plant more volume, or reduce life support, maneuver drive, sensors or shields.",
        );
    }
    if truthy(r.capacitor.volume) && c.capacitor_max < c.idle_power_with_shields * 60.0 {
        // 814-816
        out.warning(
            "capacitor-inadequate",
            tr!("Capacitor is inadequate.", "Allocate hull volume to capacitor or reduce idle power demand."),
            "Give the capacitor more volume, or reduce life support, maneuver drive, sensors or shields.",
        );
    }

    ftl_checks(&mut out, r, c);

    // --- Engineer (863-867): EnginesRequireEngineer (5326-5329) and HasEngineerStation (328-334). ---
    if r.power_plant.volume + r.maneuver_drive.volume > 100.0 && !has_station(r, [STATION_ENGINEER, CONSOLE_ENGINEER]) {
        out.warning(
            "engineer-needed",
            tr!(
                "Power plant and maneuver drive combined volume exceeds 100m%1.",
                "Add an engineer station or reduce volume of power plant and maneuver drive.",
                CUBED_SYM
            ),
            "Add an engineer station or console, or keep power plant plus maneuver drive at 100 m³ or less.",
        );
    }

    // --- Turrets (869-881) ---
    for (&id, _) in r.turrets.iter().filter(|(_, t)| t.module == cid::INVALID) {
        out.error_at(
            "turret-no-module",
            tr!("No module for turret %1.", "Select the turret and create an integrated gunner station. ", id),
            format!("Select turret {id} and give it an integrated gunner station with a turret module."),
            &[id],
        );
    }

    // --- Sensors and shields (883-901) ---
    let has_sensor = r.sensor.module != cid::INVALID;
    if truthy(r.sensor.volume) && !has_sensor {
        // 883-888
        out.error(
            "sensor-no-station",
            tr!("No control station for sensors.", "Add a sensor station or reduce volume of sensors."),
            "Add a sensor station or console, or set the sensor volume to 0.",
        );
    } else if has_sensor && !truthy(r.sensor.volume) {
        // 889-891
        out.warning(
            "sensor-no-volume",
            tr!("No sensors for sensor control station.", "Sensor range limited unless hull volume is allocated to sensors."),
            "Give sensors some volume in the volume allocation.",
        );
    }
    let has_shield = r.shield.module != cid::INVALID;
    if truthy(r.shield.volume) && !has_shield {
        // 893-898
        out.error(
            "shield-no-station",
            tr!("No control station for shields.", "Add a shield station or reduce volume of shields."),
            "Add a shield station or console, or set the shield volume to 0.",
        );
    } else if has_shield && !truthy(r.shield.volume) {
        // 899-901
        out.warning(
            "shield-no-volume",
            tr!("No shields for shield control station.", "Shield strength limited unless hull volume is allocated to shields."),
            "Give shields some volume in the volume allocation.",
        );
    }

    bay_checks(&mut out, r, c);
    berth_checks(&mut out, r);
    station_limits(&mut out, r);
    Ok(out)
}

/// Whether a crew station is of one of these types.
fn has_station(r: &ShipReport, types: [u8; 2]) -> bool {
    r.crew_stations.values().any(|s| types.contains(&s.ty))
}

/// 467-513.
fn size_checks(out: &mut ShipSystems, memory: Option<f64>, compressed: &CompressedSizeCheck) {
    const FIX: &str = "Use fewer faces and fewer or smaller custom textures.";
    const WELL_WITHIN: &str = "Nothing to do: the blueprint is well within the size limit.";
    const EXCEEDED: &str = "Reduce the number of faces and custom textures.";
    const HIGH: &str = "Conserve the number of faces and custom textures.";
    let with = |[title, detail]: Text, caveat: &str| [title, format!("{detail} {caveat}")];
    if let Some(bytes) = memory {
        // perc = memSize / SizeLimitPerc(): integer division (469-470).
        const AT: &str = "%L1 bytes blueprint data is at %3% of the size limit of %L2 bytes.";
        let perc = memory_percent(bytes, None);
        if perc > 100.0 {
            // 471-477
            let text = tr!("%L1 bytes blueprint data exceeds the size limit of %L2 bytes.", EXCEEDED, bytes, MAX_MEMORY_BYTES);
            out.error("memory-size-exceeded", with(text, MEMORY_CAVEAT), FIX);
        } else if perc >= 90.0 {
            // 479-484
            out.warning("memory-size-high", with(tr!(AT, HIGH, bytes, MAX_MEMORY_BYTES, perc), MEMORY_CAVEAT), FIX);
        } else {
            // 485-489
            let [title, _] = tr!(AT, "", bytes, MAX_MEMORY_BYTES, perc);
            out.add("memory-size", Severity::Note, [title, MEMORY_CAVEAT.to_owned()], WELL_WITHIN, &[]);
        }
    } else {
        out.not_run("memory-size-exceeded", "a part or the header can't be read, so the blueprint's memory size can't be measured");
    }

    // AuBpV2::CheckSize, then its percent, ReportError and the figure shown against its limit (OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:492-513).
    const AT: &str = "When compressed, %L1 bytes blueprint data is at %3% of the compressed size limit of %L2 bytes.";
    let caveat = if compressed.exact { compressed.caveat.clone() } else { format!("{QUICK_FIGURE_NOTE} {}", compressed.caveat) };
    let (shown, limit, perc) = (compressed.shown, compressed.shown_limit, compressed.percent);
    if compressed.report_error {
        // OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:494-501
        let text = tr!("When compressed, %L1 bytes blueprint data exceeds the compressed size limit of %L2 bytes.", EXCEEDED, shown, limit);
        out.error("compressed-size-exceeded", with(text, &caveat), FIX);
    } else if perc >= 90.0 {
        // OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:502-507
        out.warning("compressed-size-high", with(tr!(AT, HIGH, shown, limit, perc), &caveat), FIX);
    } else {
        // OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:508-513
        let [title, _] = tr!(AT, "", shown, limit, perc);
        out.add("compressed-size", Severity::Note, [title, caveat], WELL_WITHIN, &[]);
    }
}

/// Model bounds (618-663): ModelExtents, the origin when nothing has extents. Then hull bounds and CG (666-744): the CG is the origin; HullExtents is the origin
/// without hull parts.
fn bounds_checks(out: &mut ShipSystems, r: &ShipReport) {
    const LIMIT: f64 = HULL_SIZE_LIMIT_FT;
    let ([min, max], fix) = (extents(r.model_extents.as_ref()), "Move or shrink the parts so the whole model fits within 800 m of the origin on every axis.");
    // 622-662 ("foreward" is the game's spelling)
    for (past, id, title, detail) in [
        (
            min[0] < -LIMIT,
            "model-out-of-bounds-port",
            "Model is out of bounds to port.",
            "Move the port side of the model to starboard or move the whole model starboard.",
        ),
        (
            max[0] > LIMIT,
            "model-out-of-bounds-starboard",
            "Model is out of bounds to starboard.",
            "Move the starboard side of the model to port or move the whole model to port.",
        ),
        (min[1] < -LIMIT, "model-out-of-bounds-aft", "Model is out of bounds aft.", "Move the aft side of the model forward or move the whole model forward."),
        (max[1] > LIMIT, "model-out-of-bounds-forward", "Model is out of bounds foreward.", "Move the forward side of the model aft or move the whole model aft."),
        (min[2] < -LIMIT, "model-out-of-bounds-below", "Model out of bounds below.", "Move the bottom of the model up or move the whole model up."),
        (max[2] > LIMIT, "model-out-of-bounds-aloft", "Model out of bounds aloft.", "Move the top of the model down or move the whole model down."),
    ] {
        if past {
            out.error(id, tr!(title, detail), fix);
        }
    }

    let [min, max] = extents(r.hull_extents.as_ref());
    // 667-743: on each side, past the limit, or else on the wrong side of the origin.
    for (past, beside, side, bounds, cg) in [
        (
            min[0] < -LIMIT,
            min[0] > 0.0,
            "port",
            ("Hull is out of bounds to port.", "Move the port side to starboard or move the whole design to starboard."),
            ("CG outside design extents to port.", "Move the port side to port or move the whole design to port."),
        ),
        (
            max[0] > LIMIT,
            max[0] < 0.0,
            "starboard",
            ("Hull is out of bounds to starboard.", "Move the starboard side to port or move the whole design to port."),
            ("CG outside design extents to starboard.", "Move the starboard side to starboard or move the whole design to starboard."),
        ),
        (
            min[1] < -LIMIT,
            min[1] > 0.0,
            "aft",
            ("Hull is out of bounds aft.", "Move the aft side forward or move the whole design forward."),
            ("CG outside design extents aft.", "Move the aft side aft or move the whole design aft."),
        ),
        (
            max[1] > LIMIT,
            max[1] < 0.0,
            "forward",
            ("Hull is out of bounds forward.", "Move the forward side aft or move the whole design aft."),
            ("CG outside design extents forward.", "Move the forward side forward or move the whole design forward."),
        ),
        (
            min[2] < -LIMIT,
            min[2] > 0.0,
            "below",
            ("Hull is out of bounds below.", "Move the bottom up or move the whole design up."),
            ("CG outside design extents below.", "Move the bottom down or move the whole design down."),
        ),
        (
            max[2] > LIMIT,
            max[2] < 0.0,
            "aloft",
            ("Hull is out of bounds aloft.", "Move the top down or move the whole design down."),
            ("CG outside design extents aloft.", "Move the top up or move the whole design up."),
        ),
    ] {
        if past {
            out.error(&format!("hull-out-of-bounds-{side}"), tr!(bounds.0, bounds.1), "Move or shrink the hull so it fits within 800 m of the origin on every axis.");
        } else if beside {
            out.error(
                &format!("cg-outside-{side}"),
                tr!(cg.0, cg.1),
                "The game treats the origin as the center of gravity, and the hull must surround it. Move the hull (or the whole design) so the origin is inside the \
                 hull.",
            );
        }
    }
}

fn extents(b: Option<&crate::vec3::Bounds>) -> [[f64; 3]; 2] {
    b.map_or([[0.0; 3]; 2], |b| [b.min, b.max])
}

/// 754-798.
fn ground_checks(out: &mut ShipSystems, r: &ShipReport) {
    const G: f64 = GROUND_SPAWN_SIZE_LIMIT;
    let [min, max] = extents(r.hull_extents.as_ref());
    let sides = [(min[0] < -G, "port"), (max[0] > G, "starboard"), (min[1] < -G, "aft"), (max[1] > G, "foreward"), (min[2] < -G, "below"), (max[2] > G, "aloft")];
    let over: Vec<&str> = sides.iter().filter(|s| s.0).map(|s| s.1).collect();
    let fix = format!("Keep the hull within {} ft of the origin on a side if the design should be buildable on the ground.", to_js_string(G));
    if over.len() == sides.len() {
        // 757-766
        out.warning("ground-spawn-all", tr!("The design must be built in space.", "All sides exceed the ground build size limit."), fix);
    } else if !over.is_empty() {
        // 767-798: the list ends in ", " and its last comma becomes a period.
        let text = format!("These sides exceed the ground build size limit: {}. ", over.join(", "));
        out.warning("ground-spawn-sides", tr!("The design must be built in space.", &text), fix);
    }
}

/// 818-861.
fn ftl_checks(out: &mut ShipSystems, r: &ShipReport, c: &CalculatedValues) {
    let needed = f64::from(to_uint32((c.ftl_drive_units_to_engage / CUBIC_FEET_PER_CUBIC_METER).ceil()));
    // The engage checks need the hull volume (CalcFTLDriveUnitsToEngage); the drives still count.
    for (&id, f) in r.ftl_drives.iter().filter(|_| !r.hull_volume_not_computed) {
        if f.volume < needed {
            // 826-831
            out.error_at(
                "ftl-drive-inadequate",
                tr!("FTL drive inadequate to engage.", "Allocate hull volume to FTL drive %1.", id),
                format!("Give FTL drive {id} at least {} m³ in the volume allocation.", format_game_number(needed)),
                &[id],
            );
        } else if f.volume == needed {
            // 832-834
            out.warning_at(
                "ftl-drive-barely-adequate",
                tr!("FTL drive barely adequate to engage.", "Allocate hull volume to FTL drive %1.", id),
                format!("Give FTL drive {id} a little more than {} m³ for some margin.", format_game_number(needed)),
                &[id],
            );
        }
        if max_capacitor_ftl_setting(f.module, f.quality, c.ftl_drive_units_to_engage, c.capacitor_max) < 0.0 {
            // 836-841
            out.error_at(
                "ftl-capacitor-inadequate",
                tr!("Capacitor inadequate to engage FTL drive %1.", "Allocate hull volume to capacitor.", id),
                "Give the capacitor more volume so it can hold the charge the FTL drive needs to engage.",
                &[id],
            );
        }
    }
    let with = |is: fn(u16) -> bool| r.ftl_drives.iter().filter(|(_, f)| is(f.module)).map(|(id, _)| *id).collect::<Vec<_>>();
    let (wormhole, warp) = (with(is_wormhole_ftl_drive_module), with(is_warp_ftl_drive_module));
    if wormhole.len() > 1 {
        // 849-854
        out.error_at(
            "multiple-wormhole-drives",
            tr!("Multiple wormhole FTL drives not allowed.", "Remove an engineer station that has a wormhole drive module."),
            "Keep only one engineer station with a wormhole drive module.",
            &wormhole,
        );
    }
    if warp.len() > 1 {
        // 856-861
        out.error_at(
            "multiple-warp-drives",
            tr!("Multiple warp FTL drives not allowed.", "Remove an engineer station that has a warp drive module."),
            "Keep only one engineer station with a warp drive module.",
            &warp,
        );
    }
}

/// 903-995.
fn bay_checks(out: &mut ShipSystems, r: &ShipReport, c: &CalculatedValues) {
    // HasSensor (OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.h:451-454)
    if (r.sensor.module == cid::INVALID || r.sensor.volume == 0.0) && !r.bays.is_empty() {
        // 903-908
        out.error_at(
            "bay-needs-sensor",
            tr!("Sensor needed to lock on weapon bay targets.", "Add sensors or remove weapon bays."),
            "Add a sensor station and give sensors some volume, or remove the weapon bays.",
            &r.bays.keys().copied().collect::<Vec<_>>(),
        );
    }
    const FIX: &str = "Give the capacitor more volume, or make the bay smaller.";
    const MORE: &str = "Allocate hull volume to capacitor.";
    for (&id, b) in &r.bays {
        if !truthy(b.volume) {
            // 988-993
            out.error_at(
                "weapon-bay-no-volume",
                tr!("Weapon size inadequate to fire.", "Allocate hull volume to weapon %1.", id),
                format!("Give weapon bay {id} some volume in the volume allocation, or remove its station."),
                &[id],
            );
            continue;
        }
        let cu_ft = b.volume * CUBIC_FEET_PER_CUBIC_METER;
        let units = cu_ft / 256.0;
        match b.module {
            // 921-939
            cid::ENERGY_WEAPON_BAY_MODULE => match to_uint32(c.capacitor_max / bay_weapon_projectors(cu_ft)) {
                0 => out.error_at("energy-bay-capacitor-inadequate", tr!("Capacitor inadequate to fire energy weapon bay %1 at full power.", MORE, id), FIX, &[id]),
                1 => out.warning_at(
                    "energy-bay-capacitor-once",
                    tr!("Capacitor adequate to fire energy weapon bay %1 only once at full power.", "Allocate hull volume to capacitor to increase.", id),
                    FIX,
                    &[id],
                ),
                _ => {}
            },
            // 946-968
            cid::ATMOSPHERE_CONDENSER_BAY_MODULE
            | cid::PARTICLE_COLLECTOR_BAY_MODULE
            | cid::PROSPECTOR_BAY_MODULE
            | cid::SIPHON_BAY_MODULE
            | cid::WILDCATTER_BAY_MODULE => match to_uint32(c.capacitor_max / units) {
                0 => out.error_at("harvester-bay-capacitor-inadequate", tr!("Capacitor inadequate to fire harvester bay %1 at full power.", MORE, id), FIX, &[id]),
                1 => out.warning_at("harvester-bay-capacitor-once", tr!("Capacitor adequate to fire harvester bay %1 only once at full power.", MORE, id), FIX, &[id]),
                _ => {}
            },
            // 970-982: (unsigned int)CapacitorMax() / wpnUnits, then truncated into shots.
            cid::TRACTOR_BEAM_BAY_MODULE if to_uint32(f64::from(to_uint32(c.capacitor_max)) / units) == 0 => {
                out.error_at("tractor-beam-capacitor-inadequate", tr!("Capacitor inadequate to attach tractor beam %1.", MORE, id), FIX, &[id]);
            }
            // Ballistic, deployment and launcher bays have no capacitor check (917-918, 941-943).
            _ => {}
        }
    }
}

/// 997-1013: warnings only.
fn berth_checks(out: &mut ShipSystems, r: &ShipReport) {
    if ![r.capt_berths, r.officer_berths, r.crew_berths, r.passenger_berths, r.troop_berths].into_iter().any(truthy) {
        return;
    }
    if !truthy(r.capt_berths) && r.structure != SC_SPACESHIP {
        // 999-1000
        out.warning("no-captain-berth", tr!("No captain berth for avatar.", "Add a captain berth."), "Add a captain berth.");
    }
    if !truthy(r.officer_berths) && r.structure != SC_SPACESHIP {
        // 1002-1003
        out.warning("no-officer-berth", tr!("No officer berth for NPC officer.", "Add an officer berth."), "Add an officer berth.");
    }
    // CrewStationCount (OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.h:237-240): crew stations plus transporters.
    let crew = (r.crew_stations.len() + r.transporters.len()) as f64;
    if crew > r.crew_berths {
        // 1005-1007
        out.warning(
            "crew-berths-short",
            tr!("Not enough crew berths for %L1 crew stations.", "Add crew berths or remove crew stations.", crew),
            // Drydock's words: the game's own advice is in the message. Fewer berths than stations is a design choice.
            format!(
                "The game warns when there are fewer crew berths than crew stations ({} berths and {} stations here). It is only a warning: each berth is where one \
                 crew member starts, and a ship can be built with fewer.",
                format_game_number(r.crew_berths),
                format_game_number(crew)
            ),
        );
    }
    let troops = (r.turrets.len() + r.guard_posts.len()) as f64;
    if troops > r.troop_berths {
        // 1009-1012
        out.warning(
            "troop-berths-short",
            tr!("Not enough troop berths for %L1 troop stations.", "Add troop berths or remove turrets or guard posts.", troops),
            format!(
                "The game warns when there are fewer troop berths than turrets and guard posts ({} berths and {} turrets and guard posts here). It is only a warning: \
                 each berth is where one troop starts, and a ship can be built with fewer.",
                format_game_number(r.troop_berths),
                format_game_number(troops)
            ),
        );
    }
}

/// 1016-1056.
fn station_limits(out: &mut ShipSystems, r: &ShipReport) {
    const LIMIT: f64 = MAX_STATIONS_PER_TYPE;
    let limit = to_js_string(LIMIT);
    let command: Vec<PartId> = r.command_stations.keys().copied().collect();
    if command.len() as f64 > LIMIT {
        // 1017-1021
        out.error_at(
            "too-many-command-stations",
            tr!("Too many command stations.", "Limit is %1.", LIMIT),
            format!("Remove command stations until there are at most {limit}."),
            &command,
        );
    }
    let transporters: Vec<PartId> = r.transporters.keys().copied().collect();
    if transporters.len() as f64 > MAX_TRANSPORTERS {
        // 1022-1026
        out.error_at(
            "too-many-transporters",
            tr!("Too many transporter stations.", "Limit is %1.", LIMIT),
            format!("Remove transporter stations until there are at most {limit}."),
            &transporters,
        );
    }
    let mut by_type: BTreeMap<u8, Vec<PartId>> = BTreeMap::new();
    for (&id, s) in &r.crew_stations {
        by_type.entry(s.ty).or_default().push(id);
    }
    for (ty, ids) in by_type.into_iter().filter(|(_, ids)| ids.len() as f64 > LIMIT) {
        // 1037-1049: AuScPart::Create(type)->TypeName(), else "Unknown Part Type %1".
        let name = game_type_name(ty).map_or_else(|| format!("Unknown Part Type {ty}"), str::to_owned);
        out.error_at(
            "too-many-stations-of-type",
            tr!("Too many %2.", "Limit is %1.", LIMIT, &name),
            format!("Remove {name} parts until there are at most {limit}."),
            &ids,
        );
    }
    let turrets: Vec<PartId> = r.turrets.keys().copied().collect();
    if turrets.len() as f64 > MAX_TURRETS {
        // 1051-1056
        out.error_at(
            "too-many-turrets",
            tr!("Too many turrets.", "Limit is %1.", MAX_TURRETS),
            format!("Remove turrets until there are at most {}.", to_js_string(MAX_TURRETS)),
            &turrets,
        );
    }
}
