// SPDX-License-Identifier: MIT
//! What a section says of two parts beside each other: the gap between them, how deep one lies in the other, and how far one stands above the other.

use crate::format::parts::PartId;
use crate::geometry::joins::solid::Solid;
use crate::geometry::section::slice::{SectionLoop, SectionPart, SectionPlane};
use crate::vec3::Vec3;

named! {
    pub enum RelationKind {
        /// The two don't meet at this plane.
        Gap = "gap",
        /// They touch, to 0.01 ft.
        Touch = "touch",
        /// One lies in the other.
        Overlap = "overlap",
    }
}

/// How two parts of a section sit against each other. Told of neighbors alone: of two that overlap or touch, and of two with a gap under
/// 10 ft and nothing else in it.
#[derive(Clone, Debug)]
pub struct Relation {
    pub kind: RelationKind,
    /// `a` is before `b` in the section's parts.
    pub a: PartId,
    pub b: PartId,
    /// Feet: the narrowest gap; how deep the overlap goes at the most, square to the surface; 0 where they touch.
    pub ft: f64,
    /// Where that is, from `a`'s surface to `b`'s, in the ship's coordinates.
    pub from: Vec3,
    pub to: Vec3,
    /// Of an overlap: the area both cover, as outlines like a part's. Empty for the others.
    pub loops: Vec<SectionLoop>,
    pub area_ft2: f64,
    /// Which one stands out beyond the other beside the place where they meet, and by how much there: a plate on a hull stands out by what is seen of it.
    /// None where the two surfaces are level (0.01 ft), and for a gap.
    pub stands_out: Option<PartId>,
    pub out_ft: f64,
}

/// Every two parts of a section that are neighbors, the overlaps first, the deepest first, then those that touch, then the gaps, the narrowest first.
pub fn relate(parts: &[(Solid, SectionPart)], plane: &SectionPlane) -> Vec<Relation> {
    let _ = (parts, plane);
    vec![]
}
