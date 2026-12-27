// SPDX-License-Identifier: MIT
//! A loft's end rounded by a radius: the sections that make the rounding, put in before the loft is made, so that all that follows (the loft, the drawing it keeps, its cuts) sees plain sections.

use crate::build::hull::loft::SectionLoftSpec;
use crate::format::errors::SohError;
use std::borrow::Cow;

/// How far each end of a loft is rounded, in feet; None leaves it square.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LoftRound {
    pub start: Option<f64>,
    pub end: Option<f64>,
}

/// The spec with its rounding made into sections, and `round` taken out; the same spec when it has none. The rounding is a quarter circle: the loft keeps its length, and its last section shrinks
/// inward by the radius (`offset_profile`). Refused where the radius is more than the end's stretch or its section leaves room for ("the end can be rounded by 3.2 ft at the most"), on an end
/// that isn't capped, and on a loft along a path when it can't be done there.
pub fn rounded(spec: &SectionLoftSpec) -> Result<Cow<'_, SectionLoftSpec>, SohError> {
    if spec.common.round.is_none_or(|r| r == LoftRound::default()) {
        return Ok(Cow::Borrowed(spec));
    }
    Err(SohError::new("not built yet: rounded loft ends"))
}

#[cfg(test)]
mod tests {
    // Cases to hold:
    // - a square bar with its end rounded by 1 ft: as long as before, its last cap 2 ft narrower, closed
    // - both ends; an ellipse; sections of different sizes; descending sections, whose start stays the start
    // - too large a radius names the largest that fits; an open end is refused
    // - with `replace` the part keeps its cuts, and its drawing has the sections
}
