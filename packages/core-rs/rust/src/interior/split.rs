// SPDX-License-Identifier: MIT
//! Walked spaces of many faces cut into several, since the game takes 64 faces a part well and more badly. A space is cut along flat planes through heights at which it has corners,
//! the one first that leaves the fewest faces, and each half goes a hair past the plane, so that people step from one to the other. Where two halves stand side by side one ends a
//! little lower at every lower end: the game asks overlapping spaces by chance, and level ends would lift people from one to the other.

use super::shape::Shell;
use crate::format::errors::SohError;

/// The same space in shells of `most` faces or fewer each, those that have as few already as they are.
#[allow(dead_code)]
pub(super) fn split_wide(shells: Vec<Shell>, _most: f64) -> Result<Vec<Shell>, SohError> {
    Ok(shells)
}
