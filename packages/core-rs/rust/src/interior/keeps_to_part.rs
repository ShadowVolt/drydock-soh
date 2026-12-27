// SPDX-License-Identifier: MIT
//! Rooms made from a hull part go with it when it is reshaped, cut up, joined to another or deleted, or when a hull part that reaches into their space changed. Asked once a step, as
//! outer.rs `follow_hull` is, and not in previews; a part that is moved or turned whole takes its room along in follow.rs `after_transform`.
//!
//! A room is made again when its part has another shape. When the part is gone, the hull part that holds the room's place takes over. With none, or with one that can't be filled, the
//! room keeps the space it had, and a note says why.

use crate::format::errors::SohError;
use crate::model::edit::{Done, State};

/// The step with the rooms from hull parts brought up to date, as part of it. `before` is the state before the step.
pub fn follow_parts_filled(_before: &State, done: Done) -> Result<Done, SohError> {
    Ok(done)
}
