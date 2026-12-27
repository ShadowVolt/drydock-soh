// SPDX-License-Identifier: MIT
//! Finished pictures side by side in one, each with a title: a reference beside the ship, a part before and after a change.

use crate::format::errors::SohError;
use std::sync::Arc;

pub struct Tile {
    /// A PNG or JPEG.
    pub png: Arc<[u8]>,
    /// Over it, in capitals as a render's caption is; empty for none.
    pub title: String,
}

/// The pictures from left to right with a thin rule between, as a PNG. All are drawn as high as the highest, at most 1024 pixels, their shapes kept. Refused for fewer than 2 or more than 4,
/// and for one that can't be read.
pub fn side_by_side(tiles: &[Tile]) -> Result<Vec<u8>, SohError> {
    let _ = tiles;
    Err(SohError::new("not built yet: pictures side by side"))
}

#[cfg(test)]
mod tests {
    // Cases to hold:
    // - two pictures of one size: twice as wide and the rule, each pixel in its place
    // - a high and a wide one: both as high as the highest
    // - one picture, five, and bytes that are no picture: refused
}
