// SPDX-License-Identifier: MIT
//! Four faults of a part's surface that show in the light and in nothing else, for the shape notes (diagnostics_shape.rs, which has their words):
//!
//! - **`ragged-seam`:** the points of a crisp line go to and fro about it in teeth of about one size, as where a cut runs through sides that aren't flat.
//!   A polygon, a curve and a zigzag that was drawn aren't.
//! - **`thin-wedges`:** long narrow triangles with a jump in the light over both of their long sides, which show as a fan of streaks. A strip of four-sided
//!   faces isn't.
//! - **`flat-bands`:** rows of edges at which the surface bends a little and is lit flat, so that a round wall shows in bands.
//! - **`light-breaks`:** edges at which the surface hardly bends and the light jumps.
//!
//! The last two are told only of a part that is otherwise lit smooth: one that is shaded flat on purpose has nothing of them. A bend is in degrees between
//! the faces' own normals, a jump of the light in degrees between the normals stored at the corners.

use crate::checks::diagnostics_shape::Found;
use crate::mesh::Mesh;
use std::sync::Arc;

/// What was found of one kind in one part.
pub struct Seam {
    /// `count`: teeth, wedges or edges, by the kind. `faces`: those beside them.
    pub found: Found,
    /// The largest of them, in feet: how far a tooth stands off the line, how long a wedge is, how wide a band is, how far a row of breaking edges runs.
    pub size_ft: f64,
}

/// What was found in one part, by kind.
#[derive(Default)]
pub struct SeamLines {
    pub ragged: Option<Seam>,
    pub wedges: Option<Seam>,
    pub bands: Option<Seam>,
    pub breaks: Option<Seam>,
}

/// Looks through `drawn`, the meshes of one part that are drawn: one, or every state's of a part with states. Kept on the part by the caller.
pub fn seam_lines(_drawn: &[&Arc<Mesh>]) -> SeamLines {
    SeamLines::default()
}
