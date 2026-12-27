// SPDX-License-Identifier: MIT
//! A place of the ship on a reference picture: the lines through it that run across the picture, along the ship's axes.

use crate::fit::lay::LaidPicture;
use crate::format::errors::SohError;
use crate::vec3::{Vec2, Vec3};
use std::sync::Arc;

pub struct MarkedPicture {
    /// The picture, at most `max_side` pixels, with the lines.
    pub png: Arc<[u8]>,
    /// Where the place is, in the reference's own pixels.
    pub px: Vec2,
    /// False when it lies outside the picture: the line that still crosses it is drawn, and px says how far off it is.
    pub on_picture: bool,
}

/// Marks `at` on a reference: a line up and a line across through it, red with a light edge, so that they show on any ground, a small gap left at the place itself, and at the picture's edge
/// what each line is ("y 112.0").
pub fn mark_place(picture: &LaidPicture, at: &Vec3, max_side: u32) -> Result<MarkedPicture, SohError> {
    let _ = (picture, at, max_side);
    Err(SohError::new("not built yet: a place marked on a reference"))
}

#[cfg(test)]
mod tests {
    // Cases to hold:
    // - a place in the middle, at a corner, and outside a side view's picture
    // - a top view: lines at x and y; a chosen plane: lines along the picture
}
