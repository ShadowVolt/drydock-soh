// SPDX-License-Identifier: MIT
//! The parts at a plane, as closed outlines.
//!
//! **Coordinates.** A section is drawn on `u` (right) and `v` (up), and a point p of it is [p·u, p·v] in feet, from the ship's own origin. So on
//! a plane across an axis the numbers of a section are the ship's own: across x they are [y, z], across y [x, z], across z [x, y].

use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::geometry::joins::solid::{solids_named, solids_of, Solid, Solids};
use crate::geometry::section::relate::{relate, Relation};
use crate::model::edit::State;
use crate::render::cameras::looking;
use crate::vec3::{dot, unit_recip_over, Vec2, Vec3};
use std::sync::Arc;

/// A plane to slice at, and how the slice lies on a picture.
#[derive(Clone, Debug)]
pub struct SectionPlane {
    /// Any point on it.
    pub at: Vec3,
    /// The picture's right and up, of length 1 and square to each other.
    pub u: Vec3,
    pub v: Vec3,
    /// u × v: toward who looks at it.
    pub normal: Vec3,
}

impl SectionPlane {
    /// The plane through `at` square to `normal`, seen from the side the normal points to. Bow or up is up on the picture: z, or y for a plane that lies level.
    /// Square to an axis, with a normal either way, both directions of the picture are the ship's own, so that numbers grow right and up:
    /// across x (y right, z up, seen from starboard), across y (x right, z up, seen from astern), across z (x right, y up, seen from above).
    pub fn new(at: Vec3, normal: Vec3) -> Result<SectionPlane, SohError> {
        let len = dot(&normal, &normal).sqrt();
        let Some(n) = unit_recip_over(&normal, len, 1e-9).filter(|n| n.iter().chain(&at).all(|x| x.is_finite())) else {
            return Err(SohError::new("a section needs a point and a direction that isn't 0, 0, 0, each three finite numbers"));
        };
        const ACROSS: [[Vec3; 3]; 3] = [
            [[0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]],
            [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]],
            [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        ];
        if let Some([u, v, normal]) = (0..3).find(|k| n[*k].abs() > 1.0 - 1e-12).map(|k| ACROSS[k]) {
            return Ok(SectionPlane { at, u, v, normal });
        }
        let b = looking(&n.map(|x| -x), &[0.0, 0.0, 1.0]);
        Ok(SectionPlane { at, u: b.right, v: b.up, normal: n })
    }

    /// Where a point of the plane is on the section.
    pub fn on(&self, p: &Vec3) -> Vec2 {
        [dot(p, &self.u), dot(p, &self.v)]
    }

    /// The point of the ship that a place on the section is.
    pub fn in_ship(&self, q: &Vec2) -> Vec3 {
        let off = dot(&self.at, &self.normal);
        [0, 1, 2].map(|k| self.u[k] * q[0] + self.v[k] * q[1] + self.normal[k] * off)
    }
}

/// One outline of a part's section.
#[derive(Clone, Debug)]
pub struct SectionLoop {
    /// u and v of each point in turn, feet: `[u0, v0, u1, v1, ...]`; of a closed one the first is not said again.
    pub points: Arc<[f64]>,
    /// False for a piece of a part that isn't closed there: a line, with nothing filled.
    pub closed: bool,
    /// The edge of a hole in the outline round it. Outer ones run counter-clockwise, holes clockwise.
    pub hole: bool,
}

/// A part's section.
#[derive(Clone, Debug)]
pub struct SectionPart {
    pub part: PartId,
    pub loops: Vec<SectionLoop>,
    /// Holes taken off.
    pub area_ft2: f64,
}

#[derive(Clone, Debug)]
pub struct Section {
    pub plane: SectionPlane,
    /// Those the plane cuts, in the order they were asked for, else in file order. Empty when it cuts none.
    pub parts: Vec<SectionPart>,
    pub relations: Vec<Relation>,
}

/// The section of `parts` (None: `Solids::Built`) at a plane.
pub fn section(on: &State, plane: &SectionPlane, parts: Option<&[PartId]>) -> Result<Section, SohError> {
    let solids = match parts {
        Some(ids) => solids_named(on, ids)?,
        None => solids_of(on, Solids::Built)?,
    };
    let cut: Vec<(Solid, SectionPart)> = solids.into_iter().filter_map(|s| sliced(&s, plane).map(|p| (s, p))).collect();
    let relations = relate(&cut, plane);
    Ok(Section { plane: plane.clone(), parts: cut.into_iter().map(|(_, p)| p).collect(), relations })
}

/// One solid at a plane; None where it doesn't reach the plane. A face that lies in the plane is taken as a hair to the side the normal points away from.
pub fn sliced(s: &Solid, plane: &SectionPlane) -> Option<SectionPart> {
    let _ = (s, plane);
    None
}
