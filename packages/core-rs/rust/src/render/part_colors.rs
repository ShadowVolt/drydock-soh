// SPDX-License-Identifier: MIT
//! Parts in colors of their own, and parts drawn alone with the others as faint outlines. The colors, in their order, are for everything that tells parts apart by color: a
//! render, a section, the two pictures of a join.

use crate::build::kit::held_parts;
use crate::format::design::Design;
use crate::mesh::Mesh;
use crate::format::parts::PartId;
use crate::js::jsmath::{cos, hypot3};
use crate::js::jsnum::{js_max, js_min, js_round};
use crate::js::map::JsMap;
use crate::render::cameras::{to_camera, Camera};
use crate::render::form_look::BEND_DEG;
use crate::render::index::RenderClip;
use crate::render::raster::{draw_line, to_screen, Frame};
use crate::render::scene::{preview_state, solid_faces, DoorsShown, Scene};
use crate::vec3::{cross, dot, sub, Vec3};
use std::f64::consts::PI;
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

/// The brightness a part's color stands for: the Form look's gray in full light. A brighter or darker pixel makes the color so.
const PLAIN: f64 = 0.676;
/// A pixel in the dark still shows some of its part's color.
const LEAST: f64 = 0.15;

/// Gives each pixel of `parts` its part's color, with the light that is on it kept, so that its form still reads. A pixel's surface is the translucent triangle in `blend_top`
/// where there is one, else `f.id`'s (triangle numbers of `scene`). Lines drawn already stay dark.
pub fn tint(f: &mut Frame, scene: &Scene, blend_top: Option<&[i32]>, parts: &[PartId]) {
    for (p, px) in f.rgb.as_chunks_mut::<3>().0.iter_mut().enumerate() {
        let top = blend_top.and_then(|b| usize::try_from(b[p]).ok());
        let Some(t) = top.or_else(|| usize::try_from(f.id[p]).ok()) else { continue };
        let Some(i) = parts.iter().position(|id| i32::from(id.0) == scene.part[t]) else { continue };
        let light = 0.299 * f64::from(px[0]) + 0.587 * f64::from(px[1]) + 0.114 * f64::from(px[2]);
        let share = LEAST + (1.0 - LEAST) * light / PLAIN;
        *px = part_color(i).rgb.map(|c| js_max(0.0, js_min(1.0, c * share)) as f32);
    }
}

/// The faint outlines' gray, which reads on the light background and on the dark one, and how solid it is where it shows and where something drawn is in front.
const FAINT: Vec3 = [0.47, 0.49, 0.54];
const SHOWN: f64 = 0.6;
const BEHIND: f64 = 0.25;

/// The edges of a mesh that only one triangle has, or where its triangles bend by more than BEND_DEG, as the app's Form look finds them (view/form-look.ts
/// bendLines). Corners within 1/1024 ft are one.
fn bend_edges(m: &Mesh) -> Vec<[Vec3; 2]> {
    let place = |p: &Vec3| p.map(|x| js_round(x * 1024.0) as i64);
    // Each edge's ends, and the way of each triangle that has it.
    let mut edges: JsMap<[[i64; 3]; 2], ([Vec3; 2], Vec<Vec3>)> = JsMap::new();
    for [a, b, c] in m.shape.pos.view().tris() {
        let n = cross(&sub(b, a), &sub(c, a));
        let len = hypot3(n[0], n[1], n[2]);
        let (pa, pb, pc) = (place(a), place(b), place(c));
        if !(len > 0.0 && len.is_finite()) || pa == pb || pb == pc || pc == pa {
            continue;
        }
        let way = n.map(|x| x / len);
        for (p, q, u, v) in [(pa, pb, a, b), (pb, pc, b, c), (pc, pa, c, a)] {
            let key = if p < q { [p, q] } else { [q, p] };
            edges.get_or_set(key, || ([*u, *v], vec![])).1.push(way);
        }
    }
    let most = cos((BEND_DEG * PI) / 180.0);
    let bends = |ways: &[Vec3]| match ways {
        [_] => true,
        [a, b] => dot(a, b) < most,
        // More than two: a sheet with a front and a back has four at each edge, and is as flat as one.
        _ => ways.iter().enumerate().any(|(i, a)| ways[..i].iter().any(|b| dot(a, b).abs() < most)),
    };
    edges.iter().filter(|(_, (_, ways))| bends(ways)).map(|(_, (ends, _))| *ends).collect()
}

/// The part of the segment from `a` to `b` where `of` is 0 or more; `of` is a plane's distance.
fn kept(a: Vec3, b: Vec3, of: impl Fn(&Vec3) -> f64) -> Option<[Vec3; 2]> {
    let (da, db) = (of(&a), of(&b));
    if da < 0.0 && db < 0.0 {
        return None;
    }
    let cut = |s: f64| -> Vec3 { std::array::from_fn(|k| a[k] + s * (b[k] - a[k])) };
    let at = da / (da - db);
    Some([if da < 0.0 { cut(at) } else { a }, if db < 0.0 { cut(at) } else { b }])
}

/// The outlines of `others`, faint, over a picture that is drawn without them: their edges and the lines where they bend by more than `form_look::BEND_DEG`, fainter still behind what
/// is drawn. Cut by `clip`; `ss` is the frame's pixels for each of the picture's. Doors and gear are as the Preview has them.
pub fn draw_faint(f: &mut Frame, d: &Arc<Design>, others: &[PartId], cam: &Camera, clip: &[RenderClip], ss: f64) {
    let doors = DoorsShown::new();
    for p in held_parts(d).filter(|p| others.contains(&p.id)) {
        // A part whose faces can't be read has no outline; the rest of the picture stands.
        let Ok(Some(m)) = solid_faces(p, preview_state(), true, &doors) else { continue };
        for [a, b] in bend_edges(&m) {
            let cut = clip.iter().try_fold([a, b], |[a, b], c| kept(a, b, |p| c.offset - dot(&c.normal, p)));
            let Some([a, b]) = cut else { continue };
            let (mut a, mut b) = (to_camera(cam, &a), to_camera(cam, &b));
            if !cam.ortho {
                let Some(near) = kept(a, b, |p| p[2] - cam.near - 1e-6) else { continue };
                [a, b] = near;
            }
            let (a, b) = (to_screen(cam, &a), to_screen(cam, &b));
            draw_line(f, a[0], a[1], a[2], b[0], b[1], b[2], &FAINT, ss, SHOWN, BEHIND);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::build::box_faces;
    use crate::format::parts::PartBody;
    use crate::model::testing::{design, plain};
    use crate::render::cameras::{custom_camera, CustomView};

    /// Three pixels: part 4 lit, part 4 in shade, part 9, and a fourth of no part.
    fn row() -> (Frame, Scene) {
        let mut f = Frame::new(4, 1);
        f.id = vec![0, 0, 1, -1];
        f.rgb = vec![0.6, 0.6, 0.6, 0.2, 0.2, 0.2, 0.6, 0.6, 0.6, 0.9, 0.9, 0.9];
        (f, Scene { part: vec![4, 9], n: 2.0, ..Scene::default() })
    }

    #[test]
    fn parts_get_their_colors_and_the_rest_stays() {
        let (mut f, scene) = row();
        tint(&mut f, &scene, None, &[PartId(4), PartId(9)]);
        // Blue, then yellow.
        assert!(f.rgb[2] > f.rgb[0] && f.rgb[6] > f.rgb[8]);
        assert_eq!(f.rgb[9..], [0.9, 0.9, 0.9]);
        let (mut f, scene) = row();
        tint(&mut f, &scene, None, &[PartId(9)]);
        assert_eq!(f.rgb[..6], [0.6, 0.6, 0.6, 0.2, 0.2, 0.2]);
    }

    #[test]
    fn shade_changes_brightness_and_not_hue() {
        let (mut f, scene) = row();
        tint(&mut f, &scene, None, &[PartId(4)]);
        assert!(f.rgb[5] < f.rgb[2]);
        assert!((f.rgb[1] / f.rgb[2] - f.rgb[4] / f.rgb[5]).abs() < 1e-4);
    }

    #[test]
    fn a_part_left_out_has_its_edges_there_and_no_faces() {
        let boxed = |id, lo, hi| Arc::new(plain(id, crate::format::part_types::MESH, 0, PartBody::List { mesh: box_faces(&lo, &hi), suffix: Arc::default() }));
        let d = design(vec![boxed(1, [-4.0; 3], [4.0; 3])]);
        let cam = custom_camera(&CustomView { eye: [0.0, -30.0, 0.0], target: [0.0; 3], up: None, fov_deg: None, ortho_height: Some(16.0) }, 64.0).unwrap();
        let mut f = Frame::new(64, 64);
        draw_faint(&mut f, &d, &[PartId(1)], &cam, &[], 1.0);
        let at = |x: usize, y: usize| f.rgb[3 * (y * 64 + x) + 2];
        assert!((14..19).any(|x| at(x, 32) > 0.0));
        // The diagonal across the face is no edge.
        assert!((24..40).all(|x| at(x, x) == 0.0));
    }
}
