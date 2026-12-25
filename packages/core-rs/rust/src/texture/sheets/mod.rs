// SPDX-License-Identifier: MIT
//! Sheets: trim strips, texts and displays drawn from recipes, and the edits that make them. SHEETS.md has the decisions.

pub mod bands;
pub mod best;
pub mod draw;
mod face_islands;
pub mod given;
pub mod map_strip;
pub mod new_sheet;
pub mod picture_bands;
pub mod propose;
pub mod render_texture;
pub mod steps;
pub mod strips_edit;
#[cfg(test)]
pub mod testing;
pub mod trim;
pub mod trim_use;
