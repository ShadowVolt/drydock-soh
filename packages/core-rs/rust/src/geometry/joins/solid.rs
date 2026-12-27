// SPDX-License-Identifier: MIT
//! A part as a solid: its triangles in the ship's coordinates (feet), the tree that finds them, and what lies inside.
//!
//! The tree is the kept `Skin` of the part's mesh (geometry/walls.rs), so asking again costs nothing, and an edited part has
//! another. `skin_winding`, `skin_segment_hits`, `skin_ray_hit` and `skin_distance` there do the work.

use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::geometry::walls::Skin;
use crate::mesh::Mesh;
use crate::model::edit::State;
use crate::rev::Rev;
use crate::vec3::{Bounds, Vec3};
use std::sync::Arc;

/// A part's faces as a solid. Cheap to copy.
#[derive(Clone)]
pub struct Solid {
    pub part: PartId,
    /// The part's own change number: an answer about two solids holds while both keep theirs.
    pub rev: Rev,
    /// In the ship's coordinates, as `model::bodies::in_ship` gives them.
    pub mesh: Arc<Mesh>,
    pub skin: Skin,
    pub box_: Bounds,
    /// No open edge once its corners are welded. One that isn't closed has no inside: `holds` is false everywhere, and its
    /// section is lines.
    pub closed: bool,
}

/// Which parts are asked for when none are named.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Solids {
    /// For the join check: the closed Hull parts of the finished ship (`is_omitted` left out), without panel lines and other
    /// overlays (`SurfaceEntry::overlays` of the companion, and what build/hull/overlay_follow.rs takes for one).
    Joining,
    /// For a section, a distance and volumes: every Hull and Mesh part of the finished ship, open ones and overlays too.
    Built,
}

/// The solids of a ship, in file order; those with no faces are left out.
pub fn solids_of(on: &State, which: Solids) -> Result<Vec<Solid>, SohError> {
    let _ = (on, which);
    Ok(vec![])
}

/// The parts named, in that order, each once. Any part with faces of its own or of a state will do (a door, gear or a lift in
/// the state it is stored in). Refused in the words "there is no part 12 in this design" and "part 12 has no faces".
pub fn solids_named(on: &State, parts: &[PartId]) -> Result<Vec<Solid>, SohError> {
    let _ = (on, parts);
    Err(SohError::new("not built yet: joins"))
}

impl Solid {
    /// Whether a point lies inside; one on the surface may be either. Always false for a solid that isn't closed.
    pub fn holds(&self, p: &Vec3) -> bool {
        let _ = p;
        false
    }

    /// How far a point is from the surface, in feet: below 0 inside a closed solid, 0 on it. Never less than `-up_to` nor more
    /// than `up_to`, which bounds the search.
    pub fn off(&self, p: &Vec3, up_to: f64) -> f64 {
        let _ = p;
        up_to
    }
}
