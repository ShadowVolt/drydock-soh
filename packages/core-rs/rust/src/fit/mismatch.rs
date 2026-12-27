// SPDX-License-Identifier: MIT
//! Where a ship's outline leaves its reference's, in feet and in the ship's coordinates: "14.0 ft lower than the reference from x 20 to 60".

use crate::companion::Axis;
use crate::fit::outline::Mask;
use crate::fit::reference::FitView;
use crate::vec3::Vec2;

/// Two outlines at one scale laid over each other, and what their pixels are in the ship.
pub struct LaidOutlines<'a> {
    /// The reference's and the ship's, at the same `ft_per_px`.
    pub reference: &'a Mask,
    pub design: &'a Mask,
    /// The top left corner of each, in feet right and up on the view, from the ship's origin: [p·right, p·up] (`cameras::view_basis`). Laid center on center, the
    /// reference's follows from the ship's.
    pub reference_at: Vec2,
    pub design_at: Vec2,
    pub view: FitView,
}

/// A stretch along which one edge of the ship's outline is off.
#[derive(Clone, Debug)]
pub struct Mismatch {
    /// The ship's axis the stretch runs along, and from where to where, the smaller first.
    pub along: Axis,
    pub from: f64,
    pub to: f64,
    /// The ship's axis it is off by, and the most it is off there: above 0, the ship's edge lies further that way than the reference's (higher, further forward, further to starboard).
    pub off: Axis,
    pub by_ft: f64,
    /// Which edge of the outline: the one toward the greater end of `off`, or toward the lesser.
    pub upper: bool,
}

/// The stretches where an edge is off by `least_ft` or more over at least 2 % of the outline's length, the worst first, at most 8. Only the outer edges are compared: the
/// inside of an outline says nothing, so a floor and an opening look alike.
pub fn mismatches(o: &LaidOutlines<'_>, least_ft: f64) -> Vec<Mismatch> {
    let _ = (o, least_ft);
    vec![]
}

/// What the fit's text says of them, a sentence each, and last, always, that the inside of an outline isn't compared. Empty while there is nothing to compare.
pub fn mismatch_lines(found: &[Mismatch]) -> Vec<String> {
    let _ = found;
    vec![]
}

#[cfg(test)]
mod tests {
    // Cases to hold:
    // - a box 100 x 20 ft against a drawing of itself: nothing
    // - the same with a step 14 ft lower from y 20 to 60: told once, "14.0 ft lower than the reference from y 20 to 60"
    // - each view's axes and signs: left, right, front, back, top
    // - laid by place, a ship moved 5 ft forward is 5 ft too far forward at both ends; center on center it isn't
    // - a mirrored drawing (`flipped`) gives the ship's own places
    // - one part against a reference, before the rest is there
}
