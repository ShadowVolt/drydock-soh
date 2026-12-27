// SPDX-License-Identifier: MIT
//! A slice through the ship's parts at a plane, and how two parts sit against each other: the outlines (slice.rs), what they say of gaps, depths and
//! heights (relate.rs), and the distance of two parts at a point in space (apart.rs). The solids and what is inside one: geometry/joins/solid.rs.
//! Nothing is drawn here (render/section/) and nothing is put in words (packages/tools/src/tools/see/section-words.ts).

pub mod apart;
mod flat;
pub mod relate;
pub mod slice;
#[cfg(test)]
pub(crate) mod tests;

use crate::geometry::normals::Welder;
use crate::mesh::Mesh;
use crate::vec3::Vec3;

/// Two surfaces no farther apart than this touch, and are level.
pub const TOUCH_FT: f64 = 0.01;

/// A mesh's triangles by their welded corners, so that two triangles on one edge are cut in the same place.
pub(crate) struct Welded {
    pub at: Vec<Vec3>,
    pub tris: Vec<[u32; 3]>,
}

impl Welded {
    pub fn of(m: &Mesh) -> Welded {
        let mut w = Welder::new();
        let pos = m.shape.pos.view();
        let mut tris = Vec::with_capacity(m.corners_len() / 3);
        for f in 0..m.faces() {
            for t in pos.tris_of(m.tris(f)) {
                tris.push(t.map(|p| w.id(p)));
            }
        }
        Welded { at: (0..w.count() as u32).map(|i| w.at(i)).collect(), tris }
    }
}
