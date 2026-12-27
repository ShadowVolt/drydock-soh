// SPDX-License-Identifier: MIT
//! Bodies: Hull and Mesh parts that keep the points, lines and areas they were shaped with (companion/body.rs), so that a hull whose lines are straight or curved
//! and soft or hard stays open to change.
//!
//! - net.rs: the record with its neighbors, and the rules of how lines run on. Read this one first.
//! - curve.rs, patch.rs, skin.rs: the curves through the points, the patches between them, and the faces the game gets.
//! - went.rs, draft.rs: what a tool gives back, and what it writes with. cubic.rs and surface.rs: curves and areas as the tools reckon with them.
//! - make.rs: a body made, changed in place, picked on, and followed by what stands on it. lies.rs: where a place lies on its faces, looks.rs: what they wear, drape.rs: panel lines on
//!   a skin that was bent.
//! - ways.rs, shapes.rs, from_mesh.rs, view.rs: what points, lines and areas are, the shapes of Add as nets, a net for a part that has none, and what the page draws.
//! - tools.rs: the one way from an edit to a tool, in the ship and in the page. tools_move.rs, tools_cut.rs and tools_build.rs are the tools, carve.rs is what
//!   rings and knife lines part areas with.
//! - folds.rs: where an area with a straight rim folds when it loses its plane.
//! - print.rs: by what a body's faces are known when the rules that made them have changed.
//! - in_room.rs: a net that is a room's: made of its faces, its skin, and where a place on its walls went.
//! - cutters.rs: the bodies that a body was cut with, which stay open to change.

pub mod carve;
pub mod cubic;
pub mod curve;
pub mod cutters;
pub mod draft;
pub mod from_mesh;
pub(crate) mod in_room;
pub(crate) mod lies;
mod drape;
mod folds;
mod looks;
pub mod make;
pub mod net;
pub mod patch;
mod print;
#[cfg(test)]
pub(crate) mod proof;
pub mod shapes;
pub mod skin;
pub mod surface;
pub mod tools;
pub mod tools_build;
pub mod tools_cut;
pub mod tools_move;
pub mod view;
pub mod ways;
pub mod went;
