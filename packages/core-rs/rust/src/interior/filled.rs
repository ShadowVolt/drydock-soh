// SPDX-License-Identifier: MIT
//! The space people have in a closed hull part: all of its inside, moved in by the step the game stops people at. It is worked out from the part as it is without the holes Drydock
//! cut into it, in the room's frame, before anything is cut out of it, and it is kept by the part's faces there, so a part that moved with its room costs nothing.
//!
//! A part of few flat faces has its own faces moved in. Any other has rings of one outline along its longest line, larger and smaller so that they stay inside. What comes out is
//! closed, crosses neither itself nor the hull, and lies nowhere outside the part; a part that gives no such space is refused with the reason (`NoSpace`).

use super::shape::Shell;
use super::work::Work;
use crate::companion::RoomRecord;
use crate::format::errors::SohError;
use crate::mesh::Mesh;
use crate::vec3::Vec3;
use std::sync::Arc;

named! {
    /// How a space was worked out: from the part's own faces, or by rings along it.
    pub enum Way { Faces = "faces", Rings = "rings" }
}

/// The space, in the room's frame.
#[derive(Clone)]
pub(super) struct FilledSpace {
    pub shells: Vec<Shell>,
    pub way: Way,
    /// The share of the part's inside that it is, 0 to 1.
    pub kept_share: f64,
    /// How far from the hull people stop at most.
    pub farthest_ft: f64,
    /// The roomiest place in it.
    pub at: Vec3,
}

/// Why a part gives no space.
pub(super) enum NoSpace {
    /// It has an open edge there.
    Open { at: Vec3 },
    InsideOut,
    Narrow { wide_ft: f64 },
    /// Neither way gives a sound space that is large enough.
    NoWay,
}

/// The space of a room whose walked space is `Space::Filled`.
pub(super) fn filled(_: &Work, _: &RoomRecord) -> Result<Result<Arc<FilledSpace>, NoSpace>, SohError> {
    Err(SohError::new("a room from a hull part isn't built yet. Nothing was changed."))
}

/// The same of a part's whole faces in the room's frame. `floors_at`: the down of a room with gravity, whose floor sides stay where they are; `at`: which shell of a part that has several.
#[allow(dead_code)]
pub(super) fn filled_of(_: &Arc<Mesh>, _inset_ft: f64, _floors_at: Option<Vec3>, _at: Option<&Vec3>) -> Result<Result<FilledSpace, NoSpace>, SohError> {
    Err(SohError::new("a room from a hull part isn't built yet. Nothing was changed."))
}

/// The reason in words, `part` being the part's name.
pub(super) fn refusal(why: &NoSpace, part: &str) -> String {
    match why {
        NoSpace::Open { at: [x, y, z] } => format!("{part} isn't closed: it has an open edge at ({x:.1}, {y:.1}, {z:.1})"),
        NoSpace::InsideOut => format!("{part} is inside out: its faces face inward"),
        NoSpace::Narrow { wide_ft } => format!("{part} is only {} wide inside, too narrow for a person", super::shape::long(*wide_ft)),
        NoSpace::NoWay => format!("{part} is too complex to fill in one piece. Draw a room in it"),
    }
}
