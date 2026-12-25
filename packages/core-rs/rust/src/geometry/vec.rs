// SPDX-License-Identifier: MIT
//! The vector arithmetic every layer from geometry up shares (geometry/vec.ts). It is in vec3.rs; this file keeps the
//! names the original gives it here.

use crate::planned::Makers;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

pub use crate::vec3::{add, cross, distance, dot, length, lerp, lerp_weighted, scale, sub};
