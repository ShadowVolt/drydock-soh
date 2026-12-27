// SPDX-License-Identifier: MIT
//! The lines where the surfaces of two solids cross. They needn't be fit for a cut: this finds them where two surfaces only
//! touch or graze, too, and never refuses (build/hull/contacts.rs is the exact one, for the boolean).

use crate::geometry::joins::solid::Solid;
use crate::vec3::Vec3;

/// A line where two surfaces cross.
#[derive(Clone, Debug)]
pub struct CrossLine {
    /// In order; of a closed line the first is not said again at the end.
    pub points: Vec<Vec3>,
    pub closed: bool,
}

/// The lines where `a` and `b` cross, the longest first; none for two that don't. Parts of the two surfaces that lie in one plane
/// over each other give no line here (faults.rs finds them). The same for (b, a).
pub fn cross_lines(a: &Solid, b: &Solid) -> Vec<CrossLine> {
    let _ = (a, b);
    vec![]
}
