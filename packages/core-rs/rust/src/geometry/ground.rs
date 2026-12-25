// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Where the ground is under a landed ship, and whether a step onto the ship would end in air (geometry/ground.ts).

use super::movement::{hull_box, path_blocked};
use super::obstruction::{is_inside_hull, live_of, obstruction_model};
use super::rasterise::state_mesh;
use super::rays::face_list_extents;
use super::state::{GEAR_EXTENDED, GEAR_RETRACTED};
use super::voids::{void_containing, VoidKind};
use crate::companion::GearIs;
use crate::format::part_types::{HULL, LANDING_GEAR};
use crate::format::parts::PartBody;
use crate::companion::DesignState;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::planned::Makers;
use crate::vec3::Vec3;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The ground under the landed ship, in the design's frame: a landed ship stands on its lowest point with the gear extended (AuScParts::GroundHeightAboveCG, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:7163-7176, is ...
pub fn landed_ground(d: &Arc<Design>) -> Result<Option<f64>, SohError> {
    Ok(lowest_hull_point(d, GearIs::Extended))
}

/// Whether a walker stepping from `p` (outside the ship) to `q` joins the ship onto air.
pub fn joins_onto_air(d: &Arc<Design>, s: &DesignState, p: &Vec3, q: &Vec3) -> Result<bool, SohError> {
    let m = obstruction_model(d, s)?;
    Ok(is_inside_hull(&m, q)? && void_containing(d, q, s, Some(&[VoidKind::Room]), None)?.is_none() && !path_blocked(d, p, q, s)?)
}

/// The lowest z at which a step can be blocked in state `s`.
pub fn block_floor(d: &Arc<Design>, s: &DesignState) -> Result<f64, SohError> {
    Ok(hull_box(d, s)?.min[2])
}

/// The lowest z of the hulls and of the landing gear in a state (anything but Extended is Retracted); None without any.
pub fn lowest_hull_point(d: &Arc<Design>, gear: GearIs) -> Option<f64> {
    let state = if gear == GearIs::Extended { GEAR_EXTENDED } else { GEAR_RETRACTED };
    let mut z = f64::INFINITY;
    for p in live_of(d, &[HULL, LANDING_GEAR]) {
        let mesh = match &p.body {
            PartBody::List { mesh, .. } if p.ty == HULL => Some(mesh),
            _ if p.ty == LANDING_GEAR => state_mesh(p, state),
            _ => None,
        };
        if let Some(b) = mesh.and_then(face_list_extents) {
            z = if b.min[2] < z { b.min[2] } else { z };
        }
    }
    z.is_finite().then_some(z)
}
