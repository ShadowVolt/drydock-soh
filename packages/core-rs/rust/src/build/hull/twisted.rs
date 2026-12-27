// SPDX-License-Identifier: MIT
//! A twisted face between two edges in space, as a solid: the shape 'twisted', to build with and to cut with. The face is ruled, straight from a place on one edge to the same share of the other,
//! as between a wing's root and its turned tip.

use crate::format::errors::SohError;
use crate::mesh::Mesh;
use crate::vec3::Vec3;
use std::sync::Arc;

/// What a twisted solid is made from.
#[derive(Clone, Debug)]
pub struct Twisted {
    /// Each from its first end to its second. `a[0]` is joined to `b[0]`, `a[1]` to `b[1]`.
    pub a: [Vec3; 2],
    pub b: [Vec3; 2],
    /// Feet from the face to the solid's back, along the face's middle normal: (a[1] - a[0]) × (b[0] - a[0]) points out of the front, and the solid lies behind it. Below 0 it lies in front.
    pub depth: f64,
    /// Strips each way the face is made of, 1 to 64; None: as many as keep it within 0.01 ft of the true one.
    pub steps: Option<f64>,
}

/// The closed solid. An edge may have no length (a corner), not both. Refused: ends that cross, so that the face runs through itself ("give one edge's ends the other way round"), a face with no area, a
/// depth under MIN_EDGE_FT.
pub fn twisted(o: &Twisted) -> Result<Arc<Mesh>, SohError> {
    let _ = o;
    Err(SohError::new("not built yet: twisted faces"))
}

#[cfg(test)]
mod tests {
    // Cases to hold:
    // - two parallel edges: a box, its volume known
    // - one edge turned by 30 degrees: closed, outward, and every point of the face within 0.01 ft of the ruled one
    // - an edge that is a corner
    // - crossed ends, no area, no depth: refused
    // - as a cutter it takes the corner off a box, which stays closed
}
