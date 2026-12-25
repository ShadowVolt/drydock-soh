// SPDX-License-Identifier: MIT
//! What is wrong with a turret in play (build/TURRET.md, "The checks"), by the design alone. Its module and the number of turrets are the
//! game's own checks (report.rs), and a gunner's view that is turned over is in diagnostics_play.rs. None of these blocks Finalize.
//!
//! What the game does (OpenShoresMain@063e763 src/lib): a turret without a gunner screen gives no station
//! (data/designs/auscparts.cpp:21320-21324); a piece without faces isn't drawn; the gun shown on a ship is always the state Gun
//! (atom/core/auschelpers.cpp:315-318), so the firing and reloading frames only cost size.

use crate::build::turret_builder::{frames_of, pieces_out, TurretShape, GUN, SCREEN};
use crate::checks::diagnostics_collision::{live_of, told};
use crate::checks::problem::{Problem, Severity};
use crate::checks::turret_fire::points_problem;
use crate::format::design::Design;
use crate::format::errors::{guarded, SohError};
use crate::format::part_types::TURRET;
use crate::format::parts::Part;
use crate::geometry::rasterise::state_mesh;
use crate::js::jsnum::to_fixed;
use crate::model::state_parts::decode_turret;
use crate::planned::Makers;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The ids `turret_diagnostics` gives, in its order for one turret.
pub const TURRET_DIAGNOSTIC_IDS: &[&str] = &["turret-piece-out", "turret-no-screen", "turret-shots-unknown", "turret-unused-frames"];

/// A size as a user reads it.
fn size(bytes: f64) -> String {
    if bytes >= 1024.0 * 1024.0 { format!("{} MB", to_fixed(bytes / (1024.0 * 1024.0), 1)) } else { format!("{} KB", to_fixed((bytes / 1024.0).max(1.0), 0)) }
}

/// Whether a turret has no gunner screen, so that the game gives nobody a place at it (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:21320-21324).
pub(crate) fn has_no_place(turret: &Part) -> bool {
    state_mesh(turret, SCREEN).is_none_or(|m| m.faces() == 0)
}

/// Drafts for the owner's text pass: titles, details and fixes.
pub fn turret_diagnostics(d: &Arc<Design>) -> Result<Vec<Problem>, SohError> {
    let mut out = vec![];
    for p in live_of(d, &[TURRET]) {
        let Some(t) = guarded(|| decode_turret(p).map(Some), None)? else { continue };
        let id = p.id;
        let mut tell = |what: &str, severity, title: String, detail: String, fix: &str| out.push(told(what, severity, title, detail, fix, &[id], vec![t.base_pivot]));

        for piece in pieces_out(p) {
            let (name, other) = if piece == TurretShape::Base { ("base", "Base") } else { ("gun", "Gun") };
            tell(
                "turret-piece-out",
                Severity::Warning,
                format!("Turret {id}'s {name} has no shape."),
                format!("The {name} of turret {id} was taken out, or was never made, so the game draws none. The turret still fires from its muzzle."),
                &format!("Select the parts of the {name} and the turret, then choose Use as {other}. If you deleted the {name}, make a new one or delete the turret."),
            );
        }
        if has_no_place(p) {
            // One that is all base may be decor.
            let severity = if state_mesh(p, GUN).is_none() { Severity::Note } else { Severity::Warning };
            tell(
                "turret-no-screen",
                severity,
                format!("Nobody can man turret {id}."),
                format!("Turret {id} has no gunner screen, and without one the game gives nobody a place at it. It never turns and never fires."),
                "Place its gunner in the Turret panel. The screen comes with them. If the turret is only decor, make it from Mesh parts instead: it counts toward the limit of 30 turrets.",
            );
        }
        if let Some(why) = points_problem(t) {
            tell("turret-shots-unknown", Severity::Warning, format!("Drydock can't tell where turret {id} shoots."), why.to_owned(), "Set the turret's points in the Turret panel: the lines it turns and tilts about, and its muzzle.");
        }
        let frames = guarded(|| frames_of(p).map(Some), None)?.filter(|f| f.count > 0);
        if let Some(f) = frames {
            let (them, cost) = if f.count == 1 { ("one frame".to_owned(), "It costs") } else { (format!("{} frames", f.count), "They cost") };
            tell(
                "turret-unused-frames",
                Severity::Note,
                format!("The game never shows {them} of turret {id}."),
                format!("On a ship the game always draws a turret's Gun shape. Turret {id} also stores {them} for firing or reloading. {cost} {} of the ship's size.", size(f.bytes)),
                "Remove them if you need the room. Keep them if you hope for a later version of the game to show them.",
            );
        }
    }
    Ok(out)
}
