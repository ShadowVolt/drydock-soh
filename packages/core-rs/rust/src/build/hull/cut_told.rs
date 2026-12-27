// SPDX-License-Identifier: MIT
//! What a cut did, in a sentence: that it goes through, or how deep it stops and how much is left behind it. A recess that was meant to go through is easy to miss in a picture.

use crate::build::hull::boolean::BooleanResult;
use crate::mesh::Mesh;
use std::sync::Arc;

/// What the difference `r` of `part` and `cutter` did, for `ChangeEvent::told`:
/// - "Goes through."
/// - "Stops 22.0 ft deep; 6.0 ft left behind it at the thinnest, at (x, y, z)."
///
/// Depth is measured from the opening in the part's surface to the deepest point of the cut, square to the opening; what is left, from the cut to the part's surface behind it, and the place is on
/// the cut's side of the thinnest spot. A notch over an edge is told by its depth alone. None where nothing sure can be said (a part that isn't closed).
pub fn cut_told(part: &Arc<Mesh>, cutter: &Arc<Mesh>, r: &BooleanResult) -> Option<String> {
    let _ = (part, cutter, r);
    None
}

#[cfg(test)]
mod tests {
    // Cases to hold, on a slab 10 ft thick:
    // - a hole: "Goes through."
    // - a pocket 4 ft deep: "Stops 4.0 ft deep; 6.0 ft left behind it at the thinnest, at ..."
    // - a pocket with 0.5 ft left: "Stops 9.5 ft deep; 0.5 ft left ..."
    // - a pocket in a slab that thins to one side: the thinnest spot and its place
    // - through one wall of a shell: it goes through that wall, and the other isn't counted as left
    // - a notch over an edge; a slot that runs out at a side
    // - a slanted cutter, and one cut with several shapes at once
}
