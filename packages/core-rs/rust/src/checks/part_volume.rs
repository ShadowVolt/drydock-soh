// SPDX-License-Identifier: MIT
//! The volume of each part, and what is counted twice where parts lie in each other. By the shapes themselves, not by the game's way (geometry/volume.rs, which
//! sets the ship's hull volume and has totals alone).

use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::geometry::joins::solid::Solid;

#[derive(Clone, Debug)]
pub struct PartVolume {
    pub part: PartId,
    /// Cubic meters, as the hull volume is given in the game. None for a part that isn't closed.
    pub m3: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct SharedVolume {
    pub a: PartId,
    pub b: PartId,
    /// What both hold, cubic meters.
    pub m3: f64,
}

#[derive(Clone, Debug, Default)]
pub struct PartVolumes {
    /// In the order given.
    pub parts: Vec<PartVolume>,
    /// Every two that share more than 0.1 m³, the most first.
    pub shared: Vec<SharedVolume>,
    /// The volume of all of them together, each place counted once.
    pub together_m3: f64,
    /// The parts' volumes summed, less `together_m3`.
    pub twice_m3: f64,
}

/// The volumes of some solids, to 1 % or 0.1 m³, whichever is more.
pub fn part_volumes(solids: &[Solid]) -> Result<PartVolumes, SohError> {
    let _ = solids;
    Err(SohError::new("not built yet: volume by part"))
}

#[cfg(test)]
mod tests {
    // Cases to hold:
    // - a box of 1,000 ft³ is 28.317 m³; a shelled box has its walls alone
    // - two boxes that share a corner: the corner is shared, together is the sum less it, and twice is it
    // - three boxes in one place: twice is two of them
    // - a box inside another; an open box, which has no volume and shares none
}
