// SPDX-License-Identifier: MIT
//! Where to look at a join from: a place on it, how much of it to show, and a way to it from either side.

use crate::format::errors::SohError;
use crate::geometry::joins::solid::Solid;
use crate::vec3::{Bounds, Vec3};

/// A join as two close pictures show it.
#[derive(Clone, Debug)]
pub struct JoinPlace {
    /// On a line where the two cross: the point nearest the one asked for, else on the worst fault, else the middle of the longest line.
    pub at: Vec3,
    /// How many feet of the ship a picture should show, from its bottom to its top.
    pub show_ft: f64,
    /// Of length 1, from the place out to an eye, one for each side: from both the place can be seen past the other parts of the ship.
    pub from: [Vec3; 2],
    /// Round every line where the two cross.
    pub box_: Bounds,
}

/// The place of the join of `a` and `b`, near `near` when given. `all`: the ship's solids, which may stand in the way. Refused when the two
/// don't meet: "parts 12 and 14 don't meet; they are 3.2 ft apart at the nearest, at (x, y, z)".
pub fn join_place(a: &Solid, b: &Solid, near: Option<&Vec3>, all: &[Solid]) -> Result<JoinPlace, SohError> {
    let _ = (a, b, near, all);
    Err(SohError::new("not built yet: joins"))
}
