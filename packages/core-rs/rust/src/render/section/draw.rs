// SPDX-License-Identifier: MIT
//! A section as a picture: each part filled in its own color (`part_colors::part_color` by its place in the section), what two parts both cover hatched, a ruler in feet along the bottom and the
//! left side, a key of the parts, and, when one is given, a reference's outline as a line.
//!
//! The outline is what Measure Picture reads: `geometry/picture.rs` `picture_outline`, along rows, its pixels put in the ship by `fit/lay.rs`.

use crate::fit::lay::LaidPicture;
use crate::format::errors::SohError;
use crate::geometry::section::slice::Section;

pub struct SectionDrawing<'a> {
    pub section: &'a Section,
    /// What the key calls each part, in the section's order: "12 Nacelle".
    pub names: &'a [String],
    /// Its outline is drawn in. One that doesn't lie square to the plane is refused: "ref-2 is seen from above, and this section from starboard".
    pub reference: Option<&'a LaidPicture>,
    /// Pixels a side, 256 to 2048.
    pub size: u32,
}

/// The section as a PNG. Framed on the parts, and on the reference's outline when it is larger; one scale both ways. A section that cuts nothing is refused by the caller, not here: an empty one
/// gives the ruler alone.
pub fn draw_section(o: &SectionDrawing<'_>) -> Result<Vec<u8>, SohError> {
    let _ = o;
    Err(SohError::new("not built yet: a section's picture"))
}
