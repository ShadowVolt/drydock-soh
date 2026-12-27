// SPDX-License-Identifier: MIT
//! The look 'form': one gray for everything, light from the upper left that goes with the eye, and a dark line where the surface bends. It is the app's Form look
//! (packages/app/src/renderer/view/form-look.ts), whose numbers it has, so that undersides and edges read from everywhere. It isn't the game's.

use crate::format::errors::SohError;
use crate::render::cameras::Camera;
use crate::render::game_draw::GameDrawResult;
use crate::render::raster::{ClipPlane, Frame};
use crate::render::scene::Scene;
use crate::format::parts::PartId;
use crate::js::map::JsSet;

/// A line stands where two faces turn away from each other by more than this.
pub const BEND_DEG: f64 = 32.0;

pub struct FormDrawOptions<'a> {
    /// Cut open, by a cutaway or clip planes: back faces show, lit as fronts are and darker.
    pub opened: bool,
    pub planes: &'a [ClipPlane],
    pub highlight: &'a JsSet<PartId>,
    /// 0 to 1, mixed in as the other looks do.
    pub highlight_color: [f64; 3],
    /// False for no lines at the bends and round the outside.
    pub outlines: bool,
    /// The frame's pixels for each of the picture's.
    pub ss: f64,
}

/// Draws the scene in the look 'form'. It fills `f` as `draw_game` does (color, depth, and in `f.id` the triangle at each pixel) and answers the same.
pub fn draw_form(f: &mut Frame, scene: &Scene, cam: &Camera, o: &FormDrawOptions<'_>) -> Result<GameDrawResult, SohError> {
    let _ = (f, scene, cam, o);
    Err(SohError::new("not built yet: the look 'form'"))
}

#[cfg(test)]
mod tests {
    // Cases to hold:
    // - the underside of a box seen from below is as bright as its top seen from above
    // - a box shows lines at its edges, a smooth cylinder none along its side
    // - the picture turns with the camera: the same box from two sides, turned alike, gives the same pixels
    // - glass, a texture and a glow change nothing
}
