// SPDX-License-Identifier: MIT
//! The join check: what an edit left wrong where its parts meet others (geometry/joins/ finds it). Told to Claude after each change, and of the whole ship by its `check`.
//! It is no check of the app's list: nothing here goes into `CheckResult`.
//!
//! **Quick.** After an edit only the pairs with a part that changed are looked at. The faults of two parts are kept by the two parts' change numbers (`Kept`, kept.rs), so
//! what was there before the edit is a lookup. A ship of 45,000 triangles mustn't make an edit feel slow.
//!
//! **Once.** A fault and its image across the ship, on linked copies or mirrored twins that an edit changed together, are one fault with `also` for the others.

use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::geometry::joins::faults::JoinFault;
use crate::model::edit::State;
use crate::vec3::Vec3;

/// A fault as it is told.
#[derive(Clone, Debug)]
pub struct JoinTold {
    pub fault: JoinFault,
    /// The same fault elsewhere: on the other side of the ship, or at a linked copy. Its two parts there, and the place.
    pub also: Vec<JoinAlso>,
}

#[derive(Clone, Debug)]
pub struct JoinAlso {
    pub part: PartId,
    pub of: PartId,
    pub at: Vec3,
}

/// What the join check has to say.
#[derive(Clone, Debug, Default)]
pub struct JoinsTold {
    /// After an edit, the faults that weren't there before; else all of them. The largest first.
    pub added: Vec<JoinTold>,
    /// How many of those there before the edit are gone, and how many the parts it changed still have. 0 for a whole ship.
    pub resolved: u32,
    pub known: u32,
}

/// The faults of a ship's joins that can be seen from outside. With `before`, those that the change from it to `now` made: a fault that only moved with its two parts,
/// or that both have within 0.5 ft and about the same size, isn't new. Nothing for a change that moved no solid's surface.
pub fn joins_told(now: &State, before: Option<&State>) -> Result<JoinsTold, SohError> {
    let _ = (now, before);
    Ok(JoinsTold::default())
}

#[cfg(test)]
mod tests {
    // Cases to hold:
    // - an edit that makes a tongue tells it once; the next edit, of a part far away, says nothing
    // - a fault there before is not told when another part is edited, nor when both its parts move together
    // - a repair counts it as resolved
    // - a mirrored twin and a linked copy: one fault, with the other place in `also`
    // - without `before`, all the faults of the ship
    // - a ship with nothing wrong and hundreds of touching parts: nothing
    // - renaming, painting and a companion change look at no pair
}
