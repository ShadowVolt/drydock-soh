// SPDX-License-Identifier: MIT
//! The model layer (the document, its parts and its edits). `edit` (what an
//! edit is and how it runs), `op_table` and `args` (every op's row, and its arguments), `change` (what an edit says),
//! `history` (the undo steps), and `index` (what a part list knows).

pub mod args;
pub mod bodies;
pub mod body_common;
pub mod change;
pub mod commands;
pub mod document;
pub mod edit;
pub mod faces_kept;
pub mod gear_kept;
pub mod history;
pub mod hull_motion;
pub mod index;
pub mod layer_files;
pub mod mat4;
pub mod names;
pub mod op_table;
mod packed;
pub mod patch;
pub mod settings;
pub mod state_parts;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
pub mod transform;
pub mod build;
pub mod old_plan;
pub mod pads;
pub mod symmetry_follow;
