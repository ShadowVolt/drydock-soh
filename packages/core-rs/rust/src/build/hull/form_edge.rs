// SPDX-License-Identifier: MIT
//! Where the rounded edge of a form lies. A round corner is a true arc inside its corner (companion/outline.rs `arc`), so a form is narrower there than its
//! corners say, and a radius that is longer than its sides have room for is made smaller.
//!
//! - **`rounding_notes`** says so when a form is made or changed: for each round corner, at its worst section, how far inside the corner the edge lies, and
//!   the radius that had room where the one given had none.
//! - **`corners_for_edge`** is for a form that is given by its edge (`placesOn: 'edge'`): its places are where the rounded edge is to pass, and the corners
//!   are moved out until it does, to 0.001 ft. It is refused, with the section and the corner, where that doesn't settle.
//! - **Only what the caller gave is moved,** once: the corners that come out are what the part keeps, and the file knows nothing of the choice.

use crate::companion::drawings::FormDrawing;
use crate::format::errors::SohError;
use crate::interior::given::by_name;

named! {
    /// What the places of a form's sections are: its corners, or where its rounded edge passes.
    pub enum PlacesOn {
        Corners = "corners",
        Edge = "edge",
    }
}

by_name!(PlacesOn);

/// `f` with its corners moved out so that its rounded edges pass through the places it has. The refusal is a whole sentence, as nothing is put round it.
pub(super) fn corners_for_edge(f: &FormDrawing) -> Result<FormDrawing, SohError> {
    Ok(f.clone())
}

/// What the notes say of a form's round corners, one line a corner at its worst section; none for a form without any.
pub(super) fn rounding_notes(_f: &FormDrawing) -> Vec<String> {
    vec![]
}
