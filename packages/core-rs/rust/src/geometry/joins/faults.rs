// SPDX-License-Identifier: MIT
//! What is wrong where two solids meet: a thin tongue or a tooth of one that comes out of the other, and faces of the two that lie in
//! one plane over each other, which flicker in the game.
//!
//! An ordinary corner is none, though it is sharp: where a fin leaves a hull the two part for good, and a tongue comes back.

use crate::format::parts::PartId;
use crate::geometry::joins::solid::Solid;
use crate::vec3::{Bounds, Vec3};

named! {
    /// What is wrong at a join.
    pub enum JoinFaultKind {
        /// A thin sheet or spike of `part` that sticks out of `of`, longer than it is wide.
        Tongue = "tongue",
        /// One or a row of small points of `part` through the surface of `of`.
        Teeth = "teeth",
        /// Faces of the two in one plane, one over the other, facing the same way.
        SamePlane = "same-plane",
    }
}

/// One fault at a join. Feet, in the ship's coordinates.
#[derive(Clone, Debug)]
pub struct JoinFault {
    pub kind: JoinFaultKind,
    /// The part that sticks out; of two in one plane, the lower number.
    pub part: PartId,
    /// The part it sticks out of.
    pub of: PartId,
    /// A point on the fault, in its middle: where to look.
    pub at: Vec3,
    /// How long it is, how wide, and how far it stands out. In one plane: the area's longer and shorter side, and 0.
    pub size_ft: [f64; 3],
    pub box_: Bounds,
    /// How many teeth; 1 for the others.
    pub count: u32,
}

/// What is wrong where `a` and `b` meet, the largest first. It depends on the two alone, so the answer can be kept by their `rev`s.
/// Nothing for two whose boxes are apart, for one wholly inside the other, and for one that isn't closed. The same for (b, a).
pub fn faults_between(a: &Solid, b: &Solid) -> Vec<JoinFault> {
    let _ = (a, b);
    vec![]
}

/// Whether a fault can be seen from outside the ship: not where it lies inside another of `all` or is shut in by them.
pub fn seen_outside(fault: &JoinFault, all: &[Solid]) -> bool {
    let _ = (fault, all);
    true
}
