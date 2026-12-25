// SPDX-License-Identifier: MIT
//! How an edit moved a part's points (model/hull-motion.ts), for the overlays that follow their hull and the UV pins on
//! the points that moved.

use crate::companion::MeshRef;
use crate::format::parts::PartId;
use crate::model::mat4::Mat4;
use crate::vec3::Vec3;

#[derive(Clone, Debug, PartialEq)]
pub enum HullMotion {
    /// The whole part moved by one matrix (a Parts-level move, turn or scale).
    Rigid { part: PartId, m: Mat4 },
    /// Some of its points moved: each from where it was to where it is now. Points not named stayed.
    Moved { part: PartId, points: Vec<[Vec3; 2]> },
    /// Its faces kept their places and their corners may all have moved: a corner's old and new place are read from the
    /// part before and after. `reversed`: each triangle was turned round, as a mirror does.
    ByPlace { part: PartId, reversed: bool },
    /// Its faces were made again (a cut, a bevel, a merge, the part deleted): read the surface where a point was. A merge
    /// also names where its points went, for the UV pins on them: None when that isn't known, and an empty list when it is
    /// and none is left to name (the pins on the part are still looked at).
    Reseat { part: PartId, points: Option<Vec<[Vec3; 2]>> },
}

/// A part an edit made from the faces of another: a copy, a piece, a door of its leaves, a union that took the other in. The faces of `of` as they were before the
/// edit, moved by `m`, are where the new part's lie, all of them or some. What the user marked on them, and on the part as a
/// whole, goes with them (companion/face_marks.rs).
#[derive(Clone, Debug, PartialEq)]
pub struct MadeFrom {
    pub new: PartId,
    pub of: PartId,
    pub m: Mat4,
}

/// Stored faces that an edit took over one by one: `faces` of them, from `first` on in mesh `from` as it was before the edit, stand from
/// `at` on in mesh `to` after it, in the same order. For an edit that knows, where MadeFrom has to look by place: a face may have turned,
/// and what is marked on it goes along all the same (companion/face_marks.rs `marks_by_face`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaceRun {
    pub from: MeshRef,
    pub first: u32,
    pub to: MeshRef,
    pub at: u32,
    pub faces: u32,
}

impl HullMotion {
    pub fn part(&self) -> PartId {
        match self {
            HullMotion::Rigid { part, .. } | HullMotion::Moved { part, .. } | HullMotion::ByPlace { part, .. } | HullMotion::Reseat { part, .. } => *part,
        }
    }
}
