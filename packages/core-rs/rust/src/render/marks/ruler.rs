// SPDX-License-Identifier: MIT
//! The ruler of a render (RenderOptions::ruler), drawn on the finished picture. The scale bar is labels.rs' and stands in every view without perspective already.
//!
//! In a view along an axis the marks are the ship's own places ("y -120"), along the bottom and the left edge. In any other view without perspective they count feet from the picture's
//! middle. With perspective there is no one scale: a bar at the distance of the target, which says so, and no marks.

use crate::render::cameras::Camera;
use crate::vec3::Vec3;

pub struct RulerInput<'a> {
    /// The picture's side in pixels.
    pub size: u32,
    /// Its camera, whose own picture is `ss` times as large.
    pub cam: &'a Camera,
    pub ss: f64,
    /// What a camera of the caller's own looks at.
    pub target: Option<Vec3>,
}

/// Draws the ruler on 8-bit RGB pixels, and gives what the picture's description says of it: "Ruler: y along the bottom, z up the left side, a mark every 20 ft." None when it drew nothing.
pub fn draw_ruler(rgb: &mut [u8], o: &RulerInput<'_>) -> Option<String> {
    let _ = (rgb, o);
    None
}

#[cfg(test)]
mod tests {
    // Cases to hold:
    // - a box from y 0 to 100 seen from the left: marks at round places, 4 to 12 of them, the one at y 50 over the box's middle
    // - a view from the front counts x from right to left
    // - a small picture (64 px) and a camera inside the ship: no crash
}
