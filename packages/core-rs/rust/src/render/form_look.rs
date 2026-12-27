// SPDX-License-Identifier: MIT
//! The look 'form': one gray for everything, light from the upper left that goes with the eye, and a dark line where the surface bends. It is the app's Form look
//! (packages/app/src/renderer/view/form-look.ts), whose numbers it has, so that undersides and edges read from everywhere. It isn't the game's.
//!
//! The lines are found in the picture, not in the meshes: where the pixels side by side are of faces that turn away from each other, and round the outside. So a line
//! also stands where two parts run into each other.

use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::js::jsmath::{cos, hypot3, pow};
use crate::js::jsnum::{js_max, js_min};
use crate::js::map::JsSet;
use crate::render::cameras::{to_camera, Camera};
use crate::render::game_draw::GameDrawResult;
use crate::render::raster::{clip_project, outlines, scan_tri, ClipPlane, Frame, OutlineOptions};
use crate::render::scene::Scene;
use crate::vec3::{cross, dot, sub, Vec3};
use std::f64::consts::PI;

/// A line stands where two faces turn away from each other by more than this.
pub const BEND_DEG: f64 = 32.0;

/// The app's formGray and formLine (packages/app/src/renderer/theme.ts), and how solid the line is.
const GRAY: Vec3 = [168.0 / 255.0, 173.0 / 255.0, 181.0 / 255.0];
const LINE: Vec3 = [20.0 / 255.0, 23.0 / 255.0, 26.0 / 255.0];
const LINE_ALPHA: f64 = 0.6;
/// The ways to the two lights in the eye's own directions: x right, y up, z toward the eye.
const KEY: Vec3 = [-0.45, 0.62, 0.64];
const FILL: Vec3 = [0.8, 0.1, 0.35];
/// The share the faces seen from behind in a ship cut open keep of their light, as in the other looks.
const INSIDE: f64 = 0.6;
const HIGHLIGHT_MIX: f64 = 0.65;
/// Faces less solid than this aren't there to be seen.
const CLEAR: f64 = 0.003;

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

fn unit(v: Vec3) -> Vec3 {
    let l = hypot3(v[0], v[1], v[2]);
    if l > 0.0 { v.map(|x| x / l) } else { v }
}

/// The gray at a point: `n` its normal and `eye` the way to the eye, both in the eye's directions and of length 1; `up` the normal's share of the world's up.
fn lit(n: &Vec3, eye: &Vec3, up: f64) -> Vec3 {
    let (key, fill) = (unit(KEY), unit(FILL));
    let facing = dot(n, &key);
    let back: Vec3 = std::array::from_fn(|k| 2.0 * facing * n[k] - key[k]);
    let shine = pow(js_max(0.0, dot(&back, eye)), 24.0);
    let light = 0.2 + 0.62 * js_max(0.0, facing) + 0.18 * js_max(0.0, dot(n, &fill)) + 0.1 * (js_max(-1.0, js_min(1.0, up)) * 0.5 + 0.5);
    GRAY.map(|c| js_min(1.0, c * light + 0.09 * shine))
}

/// Draws the scene in the look 'form'. It fills `f` as `draw_game` does (color, depth, and in `f.id` the triangle at each pixel) and answers the same.
/// Every face is solid, glass too, which shows from both sides. Stored normals that are none are taken from the triangle. It doesn't fail.
pub fn draw_form(f: &mut Frame, scene: &Scene, cam: &Camera, o: &FormDrawOptions<'_>) -> Result<GameDrawResult, SohError> {
    let n = scene.n as usize;
    let mut normals = vec![0f32; 3 * n];
    let mut is_hl = vec![0u8; n];
    let (w, h) = (f.w, f.h);
    for i in 0..n {
        let opacity = f64::from(scene.opacity[i]);
        if opacity <= CLEAR {
            continue;
        }
        let at = &scene.pos[9 * i..9 * i + 9];
        let c: [Vec3; 3] = std::array::from_fn(|k| to_camera(cam, &[at[3 * k], at[3 * k + 1], at[3 * k + 2]]));
        // Outward in camera space, as in game_draw's Painter::new.
        let m = cross(&sub(&c[1], &c[0]), &sub(&c[2], &c[0]));
        let len = hypot3(m[0], m[1], m[2]);
        if len.is_nan() || len <= 0.0 {
            continue;
        }
        let facing = if cam.ortho { m[2] < 0.0 } else { dot(&m, &c[0]) < 0.0 };
        let glass = opacity < 0.999;
        if !facing && !glass && (!o.opened || scene.room[i] != 0) {
            continue;
        }
        let side = if facing { 1.0 } else { -1.0 };
        let share = if facing || glass { 1.0 } else { INSIDE };
        let toward = m.map(|x| x * side / len);
        (0..3).for_each(|k| normals[3 * i + k] = toward[k] as f32);
        is_hl[i] = u8::from(o.highlight.has(&PartId(scene.part[i] as u16)));
        for t in clip_project(cam, &c[0], &c[1], &c[2], o.planes) {
            scan_tri(w, h, &t, |p, k, b0, b1| {
                let k = k as f32;
                if !(k > f.depth[p]) {
                    return;
                }
                f.depth[p] = k;
                f.id[p] = i as i32;
                let b = [b0, b1, 1.0 - b0 - b1];
                let stored: Vec3 = std::array::from_fn(|a| (0..3).map(|j| b[j] * f64::from(scene.normal[9 * i + 3 * j + a])).sum());
                let l = hypot3(stored[0], stored[1], stored[2]);
                // Camera space has its third axis away from the eye; the eye's has it toward.
                let (normal, up) = if l > 1e-6 {
                    let s = stored.map(|x| x / l);
                    ([dot(&s, &cam.right) * side, dot(&s, &cam.up) * side, -dot(&s, &cam.fwd) * side], s[2])
                } else {
                    let up = toward[0] * cam.right[2] + toward[1] * cam.up[2] + toward[2] * cam.fwd[2];
                    ([toward[0], toward[1], -toward[2]], up)
                };
                let eye = if cam.ortho {
                    [0.0, 0.0, 1.0]
                } else {
                    let q: Vec3 = std::array::from_fn(|a| (0..3).map(|j| b[j] * c[j][a]).sum());
                    unit([-q[0], -q[1], q[2]])
                };
                let mut color = lit(&normal, &eye, up).map(|x| x * share);
                if is_hl[i] != 0 {
                    let s = (color[0] + color[1] + color[2]) / 3.0;
                    color = std::array::from_fn(|a| color[a] + (o.highlight_color[a] * s - color[a]) * HIGHLIGHT_MIX);
                }
                for a in 0..3 {
                    f.rgb[3 * p + a] = color[a] as f32;
                }
            });
        }
    }
    if o.outlines {
        // A step in depth of more than this is one surface in front of another, as in the other looks.
        let depth_tol = if cam.ortho { 2.5 / cam.scale } else { 0.01 };
        let marks = outlines(f, &OutlineOptions { normals: normals.clone(), depth_tol, ortho: cam.ortho, crease_cos: cos((BEND_DEG * PI) / 180.0) });
        for (px, m) in f.rgb.as_chunks_mut::<3>().0.iter_mut().zip(marks) {
            if m != 0 {
                *px = std::array::from_fn(|a| (f64::from(px[a]) + (LINE[a] - f64::from(px[a])) * LINE_ALPHA) as f32);
            }
        }
    }
    Ok(GameDrawResult { normals, is_hl, blend_top: vec![-1; f.id.len()], notes: vec![] })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::build::box_faces;
    use crate::render::cameras::{custom_camera, CustomView};

    const SIZE: u32 = 64;

    /// A scene of the faces of boxes, each a part, every corner with its triangle's normal.
    fn boxes(of: &[(Vec3, Vec3)], opacity: f32) -> Scene {
        let mut s = Scene::default();
        for (part, (lo, hi)) in of.iter().enumerate() {
            let m = box_faces(lo, hi);
            for [a, b, c] in m.shape.pos.view().tris() {
                // Stored clockwise seen from outside: outward is (c - a) × (b - a).
                let out = unit(cross(&sub(c, a), &sub(b, a)));
                s.pos.extend(a.iter().chain(b).chain(c));
                (0..3).for_each(|_| s.normal.extend(out.map(|x| x as f32)));
                s.opacity.push(opacity);
                s.part.push(part as i32 + 1);
                s.room.push(0);
                s.n += 1.0;
            }
        }
        s
    }

    fn cube() -> Scene {
        boxes(&[([-4.0; 3], [4.0; 3])], 1.0)
    }

    fn camera(eye: Vec3, up: Vec3) -> Camera {
        custom_camera(&CustomView { eye, target: [0.0; 3], up: Some(up), fov_deg: None, ortho_height: Some(16.0) }, f64::from(SIZE)).unwrap()
    }

    fn drawn(scene: &Scene, cam: &Camera, outlines: bool) -> Frame {
        let mut f = Frame::new(SIZE, SIZE);
        let none = JsSet::new();
        draw_form(&mut f, scene, cam, &FormDrawOptions { opened: false, planes: &[], highlight: &none, highlight_color: [1.0, 0.5, 0.05], outlines, ss: 1.0 }).unwrap();
        f
    }

    fn at(f: &Frame, x: u32, y: u32) -> f32 {
        f.rgb[3 * (y * f.w + x) as usize]
    }

    #[test]
    fn an_underside_is_nearly_as_bright_as_a_top() {
        let top = drawn(&cube(), &camera([0.0, 0.0, 30.0], [0.0, 1.0, 0.0]), true);
        let under = drawn(&cube(), &camera([0.0, 0.0, -30.0], [0.0, 1.0, 0.0]), true);
        // The light goes with the eye; only the share for what looks up is missing.
        assert!(at(&under, 32, 32) > 0.3 && at(&top, 32, 32) - at(&under, 32, 32) < 0.1);
    }

    #[test]
    fn a_box_has_lines_at_its_edges_and_none_across_a_face() {
        let cam = camera([0.0, -30.0, 0.0], [0.0, 0.0, 1.0]);
        let (with, without) = (drawn(&cube(), &cam, true), drawn(&cube(), &cam, false));
        // The face is 8 of 16 feet: pixels 16 to 48. Its diagonal, between two triangles, has no line.
        assert!(at(&with, 16, 32) < at(&without, 16, 32));
        assert!((20..44).all(|x| at(&with, x, x) == at(&without, x, x)));
    }

    #[test]
    fn two_parts_that_meet_at_an_angle_have_a_line_between_them() {
        let s = boxes(&[([-4.0, -4.0, -4.0], [4.0, 4.0, 0.0]), ([-2.0, -2.0, -1.0], [2.0, 2.0, 3.0])], 1.0);
        let cam = camera([0.0, -30.0, 20.0], [0.0, 0.0, 1.0]);
        let (with, without) = (drawn(&s, &cam, true), drawn(&s, &cam, false));
        // Where the small one's front face comes out of the big one's top.
        assert!((20..44).any(|y| at(&with, 32, y) < at(&without, 32, y)));
    }

    #[test]
    fn the_picture_turns_with_the_camera() {
        let front = drawn(&cube(), &camera([0.0, -30.0, 0.0], [0.0, 0.0, 1.0]), true);
        let side = drawn(&cube(), &camera([30.0, 0.0, 0.0], [0.0, 0.0, 1.0]), true);
        assert!(front.rgb.iter().zip(&side.rgb).all(|(a, b)| (a - b).abs() < 1e-3));
    }

    #[test]
    fn glass_is_drawn_as_the_rest() {
        let cam = camera([0.0, -30.0, 10.0], [0.0, 0.0, 1.0]);
        let glass = boxes(&[([-4.0; 3], [4.0; 3])], 0.5);
        assert_eq!(drawn(&glass, &cam, true).rgb, drawn(&cube(), &cam, true).rgb);
    }
}
