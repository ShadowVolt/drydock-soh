// SPDX-License-Identifier: MIT
//! Every check in one call (checks/index.ts): the game's own checks first, in the game's order, then Drydock's diagnostics.

use crate::checks::blueprint_v2::{CompressedSizeCheck, Compressor};
use crate::checks::calc::{calculate, CalculatedValues};
use crate::checks::catalogue::repair_of;
use crate::checks::data::MAX_MEMORY_BYTES;
use crate::checks::diagnostics_collision::collision_diagnostics;
use crate::checks::diagnostics_pathing::pathing_diagnostics;
use crate::checks::diagnostics_play::play_diagnostics;
use crate::checks::diagnostics_shape::shape_diagnostics;
use crate::checks::operators::operator_notes;
use crate::checks::problem::{CheckResult, CheckResultMemory, NotCheckable, Problem};
use crate::checks::report::{build_ship_report, BuildShipReportO, ShipReport};
use crate::checks::ship_parts::{check_ship_parts, PartCheckOptions};
use crate::checks::ship_systems::{check_ship_systems, SystemCheckOptions};
use crate::checks::textures::{compressed_near_limit, texture_diagnostics};
use crate::checks::volumes::volumes_over_hull;
use crate::format::design::{encode_design_with_parts, Design, DesignType};
use crate::format::errors::{guarded, SohError};
use crate::format::props::decode_props;
use crate::planned::Makers;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

#[derive(Default)]
pub struct CheckOptions<'a> {
    /// The zlib compressor for the compressed-size estimate, with its name for the caveat (see SystemCheckOptions).
    pub compressor: Option<Compressor<'a>>,
    /// Whether to give the shape notes (diagnostics_shape.rs: lit from behind, collapsed faces, T-junctions, slivers, void shells the inside test
    /// misreads, the triangle budget). Off by default: on a cold check they cost about a tenth of the Lancer's time budget, so a caller asks for them,
    /// for example once the first check is back.
    pub shape_notes: Option<bool>,
    /// False on the edit path: a design whose v2 payload passes the compressed-size bound gets the quick level-3 figure, marked not exact
    /// (CheckResult.compressed.exact), instead of the level-19 one, which takes seconds on a large payload. True by default; the check host asks for the
    /// exact figure once edits settle.
    pub exact_compressed: Option<bool>,
}

/// Checked by the server on upload, not by Finalize, so they never block finalize.
pub fn server_only_checks() -> Vec<NotCheckable> {
    let check = |id: &str, reason: &str| NotCheckable { id: id.to_owned(), reason: reason.to_owned(), blocks_finalize: false };
    vec![
        check("architect-id", "The architect id must match the uploader; only the server knows who uploads."),
        check("thumbnail-size", "The thumbnail must be at most 256 px; only the server checks this."),
    ]
}

/// What the checks found, before what follows from it.
struct Found {
    problems: Vec<Problem>,
    not_checkable: Vec<NotCheckable>,
    ship: Option<(Arc<ShipReport>, CalculatedValues)>,
    memory: Option<CheckResultMemory>,
    compressed: Option<CompressedSizeCheck>,
}

fn result(found: Found) -> CheckResult {
    let (report, calculated) = found.ship.unzip();
    CheckResult {
        finalize_blocked: found.problems.iter().any(|p| p.blocks_finalize),
        complete: !found.not_checkable.iter().any(|n| n.blocks_finalize),
        problems: found.problems,
        report,
        calculated,
        not_checkable: found.not_checkable,
        memory: found.memory,
        compressed: found.compressed,
    }
}

/// Runs every ship check the designer ports.
pub fn check_design(d: &Arc<Design>, opts: &CheckOptions<'_>) -> Result<CheckResult, SohError> {
    let mut not_checkable = server_only_checks();
    let mut skipped = |reason: String| not_checkable.push(NotCheckable { id: "ship-checks".to_owned(), reason, blocks_finalize: true });
    let report = if d.head.design_type == DesignType::Spacecraft {
        let report = build_ship_report(d, &BuildShipReportO::default())?;
        if report.is_none() {
            let why = if decode_props(&d.head)?.is_none() { "its properties cannot be read (unsupported design version)" } else { "its properties are not spacecraft properties" };
            skipped(format!("Ship checks were skipped: {why}."));
        }
        report
    } else {
        skipped("Ship checks apply to spacecraft; this design is a building.".to_owned());
        None
    };
    // The texture and shape diagnostics need no ship report: they run on buildings too (triangle-budget is a spacecraft's).
    let shape = || if opts.shape_notes == Some(true) { shape_diagnostics(d) } else { Ok(vec![]) };
    let Some(report) = report else {
        let mut problems = texture_diagnostics(d)?;
        problems.extend(shape()?);
        return Ok(result(Found { problems, not_checkable, ship: None, memory: None, compressed: None }));
    };

    // One encode serves both size estimates and the duplicate check.
    let encoded = guarded(|| encode_design_with_parts(d).map(Some), None)?;
    let calculated = calculate(&report);
    let compressor = opts.compressor.as_ref().map(|c| Compressor { compress: Box::new(|b| (c.compress)(b)), name: c.name.clone() });
    let systems = check_ship_systems(
        d,
        &report,
        &calculated,
        &SystemCheckOptions { compressor, encoded: Some(encoded.as_ref()), exact_compressed: Some(opts.exact_compressed != Some(false)), sizes: None },
    )?;
    not_checkable.extend(systems.not_checkable);
    let mut problems = systems.problems;
    let reaches = !problems.iter().any(|p| p.blocks_finalize);
    problems.extend(check_ship_parts(d, &report, reaches, &PartCheckOptions { encoded: encoded.as_ref() })?.problems);
    drop(encoded);
    // Drydock's own rule, after the game's: the volumes fit the hull volume measured now (volumes.rs). It never gates the game's part checks above.
    if !report.hull_volume_not_computed {
        problems.extend(volumes_over_hull(d, Some(report.hull_volume))?);
    }
    // The designer diagnostics come after every game problem (spec §5.5b): source 'designer', never blocking.
    problems.extend(collision_diagnostics(d)?);
    problems.extend(pathing_diagnostics(d)?);
    problems.extend(play_diagnostics(d, &report, &calculated)?);
    problems.extend(texture_diagnostics(d)?);
    problems.extend(systems.compressed.as_ref().and_then(compressed_near_limit));
    problems.extend(shape()?);
    // Each problem with a repair names it, so a caller can offer the fix.
    for p in &mut problems {
        if let Some(repair) = repair_of(&p.id) {
            p.repair = Some(repair.to_owned());
        }
    }
    let memory = Some(CheckResultMemory { bytes: systems.memory, limit: MAX_MEMORY_BYTES });
    Ok(result(Found { problems, not_checkable, ship: Some((report, calculated)), memory, compressed: systems.compressed }))
}

/// check_design with the operator notes after its problems, for a caller that wants every check in one call. The notes are severity 'note' and never block
/// finalize, so finalize_blocked and complete are check_design's.
pub fn all_checks(d: &Arc<Design>, opts: &CheckOptions<'_>) -> Result<CheckResult, SohError> {
    let mut checked = check_design(d, opts)?;
    checked.problems.extend(operator_notes(d)?);
    Ok(checked)
}

/// A problem as plain text: title, detail, then what to do.
pub fn explain_problem(p: &Problem) -> String {
    format!("{}\n{}\nWhat to do: {}", p.title, p.detail, p.fix)
}
