// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The copy that runs: the design as the game's designer has it before it builds a ship for its own preview.
//!
//! This is AuScParts::Finalize and no more, as AuScDesign::FinalizePreview calls it (OpenShoresMain@063e763
//! src/lib/data/designs/auscdesign.cpp:2864-2872). It is not `build/finalize.rs` finalize_pass, which is File > Finalize: that one
//! moves the ship to gain hull volume, checks the exact size for seconds, and refuses a ship that isn't ready.
//! A ship half built has to run here too.

use crate::checks::report::live;
use crate::format::design::{Design, DesignType};
use crate::format::errors::SohError;
use crate::format::part_types::{DOOR, HULL, LANDING_GEAR, LIFT, OLD_PLAN, ROOM_VOID};
use crate::format::parts::{Part, PartBody, PartId, StateBody, StateMesh};
use crate::geometry::state::finalized_state;
use crate::model::state_parts::{LIFT_CAR_ORIGINAL, LIFT_DOOR_JIG};
use std::collections::HashSet;
use std::sync::{Arc, OnceLock};

#[derive(Clone)]
pub struct RunningCopy {
    pub design: Arc<Design>,
    /// The parts Finalize drops: omitted, jigs, sketches, lifts with no room void (model/bodies.rs `kept_at_finalize`). The page
    /// hides these; every other part keeps its id and its place, so the page draws the design it has.
    pub dropped: Vec<PartId>,
}

/// The copy. The given design is left as it is and shares every part that stays the same with it.
///
/// Doors: Open stays, any other becomes Closed (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:11885-11919). Gear: Retracted stays, any other Extended (:12703). A
/// turret, window and hull as :21220, :12423 and :10250 have them, where a walk can tell. Lifts lose the jig and get the paths
/// between their stops (:13579-13680), which `geometry/paths.rs` works out by itself. `geometry/state.rs` `finalized_state` has the rule for states.
///
/// Refuses a design with an Old Plan (part type 94), whose rooms the game walks by other code (the OldWalk branches), and one with no hull and no room.
pub fn running_copy(d: &Arc<Design>) -> Result<RunningCopy, SohError> {
    if d.head.design_type != DesignType::Spacecraft {
        return Err(SohError::new("Preview runs spacecraft, and this design is a building."));
    }
    let kept: Vec<&Arc<Part>> = live(d).collect();
    if kept.iter().any(|p| p.ty == OLD_PLAN) {
        return Err(SohError::new("This ship still has an old plan part, which Preview can't walk through yet. Delete it and add rooms in its place, then start Preview again."));
    }
    if !kept.iter().any(|p| matches!(p.ty, HULL | ROOM_VOID | LIFT)) {
        return Err(SohError::new("The ship has no hull and no room yet. Add a room, then start Preview again."));
    }
    let ids: HashSet<PartId> = kept.iter().map(|p| p.id).collect();
    let mut dropped: Vec<PartId> = d.parts.iter().map(|p| p.id).filter(|id| !ids.contains(id)).collect();
    dropped.dedup();
    let parts = kept.iter().map(|p| finalized(p)).collect::<Result<Vec<_>, SohError>>()?;
    let same = parts.len() == d.parts.len() && parts.iter().zip(d.parts.iter()).all(|(a, b)| Arc::ptr_eq(a, b));
    let design = if same { d.clone() } else { Design::made((*d.head).clone(), d.parts.after(parts.into())) };
    Ok(RunningCopy { design, dropped })
}

/// A part as its Finalize leaves it: the same one when nothing about it changes. EffectHullFTL (hulls, windows, hull doors) lays the UVs of
/// the damage and FTL effects anew, which a walk can't tell, and is left out.
fn finalized(p: &Arc<Part>) -> Result<Arc<Part>, SohError> {
    let PartBody::State(s) = &p.body else { return Ok(p.clone()) };
    let current = match p.ty {
        DOOR | LANDING_GEAR => finalized_state(p)?.unwrap_or(s.current),
        _ => s.current,
    };
    let design_only = |m: &StateMesh| p.ty == LIFT && matches!(m.state, LIFT_DOOR_JIG | LIFT_CAR_ORIGINAL);
    if current == s.current && !s.meshes.iter().any(design_only) {
        return Ok(p.clone());
    }
    let meshes = s.meshes.iter().filter(|m| !design_only(m)).cloned().collect();
    let body = StateBody { current, meshes, rest: s.rest.clone(), memo: OnceLock::new() };
    Ok(Arc::new(p.with_body(PartBody::State(Arc::new(body)))))
}
