// SPDX-License-Identifier: MIT
//! The distance between two parts at points in space, and which of them stands out there.

use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::geometry::joins::solid::Solid;
use crate::vec3::Vec3;

/// Two parts at one point.
#[derive(Clone, Debug)]
pub struct Apart {
    /// The point asked for; without one, halfway between the two nearest places.
    pub at: Vec3,
    /// The nearest place on each part's surface: to the point asked for, or, without one, to the other part.
    pub on_a: Vec3,
    pub on_b: Vec3,
    /// The gap in feet; below 0, how deep the two lie in each other there; 0 where they touch. Right to 0.05 ft.
    pub ft: f64,
    /// Which one stands out beyond the other there, along the way the surfaces face, and by how much. None where they are level (0.01 ft) or don't face the same way.
    pub stands_out: Option<PartId>,
    pub out_ft: f64,
}

/// `a` against `b` at each point, in that order; with no points, once, where they are nearest to each other or lie deepest in each other.
pub fn apart(a: &Solid, b: &Solid, points: &[Vec3]) -> Result<Vec<Apart>, SohError> {
    let _ = (a, b, points);
    Err(SohError::new("not built yet: distance between parts"))
}
