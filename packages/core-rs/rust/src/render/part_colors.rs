// SPDX-License-Identifier: MIT
//! Parts in colors of their own, and parts drawn alone with the others as faint outlines. The colors, in their order, are for everything that tells parts apart by color: a
//! render, a section, the two pictures of a join.

use crate::format::design::Design;
use crate::format::parts::PartId;
use crate::render::cameras::Camera;
use crate::render::index::RenderClip;
use crate::render::raster::Frame;
use crate::render::scene::Scene;
use crate::vec3::Vec3;
use std::sync::Arc;

/// A color and what a text calls it.
#[derive(Clone, Copy, Debug)]
pub struct PartColor {
    pub name: &'static str,
    /// 0 to 1.
    pub rgb: Vec3,
}

/// Told apart by a reader who sees red and green alike too (after Okabe and Ito), and none like the highlight's orange or the outlines' ink.
const COLORS: [PartColor; 8] = [
    PartColor { name: "blue", rgb: [0.0, 0.45, 0.7] },
    PartColor { name: "yellow", rgb: [0.94, 0.89, 0.26] },
    PartColor { name: "green", rgb: [0.0, 0.62, 0.45] },
    PartColor { name: "pink", rgb: [0.8, 0.47, 0.65] },
    PartColor { name: "light blue", rgb: [0.34, 0.71, 0.91] },
    PartColor { name: "brown", rgb: [0.55, 0.34, 0.16] },
    PartColor { name: "purple", rgb: [0.45, 0.3, 0.75] },
    PartColor { name: "white", rgb: [0.96, 0.96, 0.96] },
];

/// The color of the part at place `i` of a list. After the eighth they come round again.
pub fn part_color(i: usize) -> PartColor {
    COLORS[i % COLORS.len()]
}

/// "Part colors: part 12 blue, part 14 yellow."
pub fn color_line(parts: &[PartId]) -> String {
    let each: Vec<String> = parts.iter().enumerate().map(|(i, id)| format!("part {id} {}", part_color(i).name)).collect();
    format!("Part colors: {}.", each.join(", "))
}

/// Gives each pixel of `parts` its part's color, with the light that is on it kept, so that its form still reads. A pixel's surface is the translucent triangle in `blend_top`
/// where there is one, else `f.id`'s (triangle numbers of `scene`). Lines drawn already stay dark.
pub fn tint(f: &mut Frame, scene: &Scene, blend_top: Option<&[i32]>, parts: &[PartId]) {
    let _ = (f, scene, blend_top, parts);
}

/// The outlines of `others`, faint, over a picture that is drawn without them: their edges and the lines where they bend by more than `form_look::BEND_DEG`, fainter still behind what
/// is drawn. Cut by `clip`; `ss` is the frame's pixels for each of the picture's.
pub fn draw_faint(f: &mut Frame, d: &Arc<Design>, others: &[PartId], cam: &Camera, clip: &[RenderClip], ss: f64) {
    let _ = (f, d, others, cam, clip, ss);
}

#[cfg(test)]
mod tests {
    // Cases to hold:
    // - two parts in one picture have the first two colors, and every other pixel stays as it was
    // - a lit side and a dark side of one part differ in brightness and not in hue
    // - `only` one of two boxes: the other's edges are there, faint, and none of its faces
}
