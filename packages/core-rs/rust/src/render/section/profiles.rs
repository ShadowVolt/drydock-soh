// SPDX-License-Identifier: MIT
//! The profiles of a loft as a drawing, before it is made: every section over one another in the plane they are drawn in (u right, v up, feet), each in a color of its own, its points numbered as the
//! loft joins them, with a ruler and a key that gives each section's place.

use crate::build::hull::loft::SectionLoftSpec;
use crate::format::errors::SohError;

pub struct ProfilesDrawn {
    pub png: Vec<u8>,
    /// A line for each section: "section 0, at 12.0: 16 points, 8.0 x 6.5 ft". Those alike are told as one: "sections 2 to 5".
    pub lines: Vec<String>,
}

/// Draws the profiles of `spec`. Its sections are read as the loft reads them (`profile_of`, `match_counts` with 'arc-length'), so a profile the loft refuses is refused in the same words. Where
/// more than 40 points stand in a section every fifth has its number, and the first always.
/// `size`: pixels a side, 256 to 2048.
pub fn draw_profiles(spec: &SectionLoftSpec, size: u32) -> Result<ProfilesDrawn, SohError> {
    let _ = (spec, size);
    Err(SohError::new("not built yet: a loft's profiles as a drawing"))
}
