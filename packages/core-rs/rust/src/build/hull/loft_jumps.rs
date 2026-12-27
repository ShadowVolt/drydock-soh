// SPDX-License-Identifier: MIT
//! What a loft tells of a point that jumps: one that moves far sideways between two sections close together, which leaves a spike or a fold in the skin.

use crate::build::hull::loft::SectionLoftSpec;

/// For `ChangeEvent::told`, the worst first, at most 3: "Point 7 moves 30.0 ft sideways between section 2 and section 3, which are 3.0 ft apart, at (x, y, z)." Sideways is square to the way the
/// sections' centers go. A step (two sections in one place) is meant and isn't told, nor a loft whose every point goes along, as a flare does. `spec` is as it was given, before `rounded`.
pub fn loft_jumps(spec: &SectionLoftSpec) -> Vec<String> {
    let _ = spec;
    vec![]
}

#[cfg(test)]
mod tests {
    // Cases to hold:
    // - 30 ft within 2 ft: told, with the point, both sections and the place
    // - a flare, a taper, a nose that closes to a small cap, a step: nothing
    // - sections on frames and along a path; a spec the loft refuses: nothing, and no crash
}
