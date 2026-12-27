// SPDX-License-Identifier: MIT
//! The look 'form': one gray for everything, light from above and the left that goes with the eye, and dark lines where the surface bends and where one surface ends in front of another. The app's
//! Form look (packages/app/src/renderer/view/form-look.ts) has the same gray and bends but a light of its own: there the user moves round the ship, and here one still picture has to carry the shape.
//! So this light has no floor that faces go dark on: each way a face can turn has its own brightness, from behind the light to square to it. It isn't the game's.
//!
//! The lines at bends are the meshes' edges, so that a wall under a pixel wide has a whole line too. Those round the outside, and where two parts run into each other, are found in the picture.

use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::js::jsmath::{cos, hypot2, hypot3};
use crate::js::jsnum::{js_max, js_min};
use crate::js::map::JsSet;
use crate::render::cameras::{to_camera, Camera};
use crate::render::game_draw::GameDrawResult;
use crate::render::lighting::DISCARD_ALPHA;
use crate::render::part_colors::{bend_edges, BendEdge};
use crate::render::raster::{clip_project, clip_segment_to, line_pixels, scan_tri_over, to_screen, ClipPlane, Frame};
use crate::render::sampler::{sample_filtered_f32, Texture};
use crate::render::scene::{layers, Scene};
use crate::vec3::{cross, dot, sub, Vec3};
use std::f64::consts::PI;

/// A line stands where two faces turn away from each other by more than this.
pub const BEND_DEG: f64 = 32.0;

/// The app's formGray and formLine (packages/app/src/renderer/theme.ts), and how solid the line is here.
const GRAY: Vec3 = [168.0 / 255.0, 173.0 / 255.0, 181.0 / 255.0];
const LINE: Vec3 = [20.0 / 255.0, 23.0 / 255.0, 26.0 / 255.0];
const LINE_ALPHA: f64 = 0.7;
/// The way to the light in the eye's own directions: x right, y up, z toward the eye. High and to the side, so that the faces of a box differ from nearly every side.
const KEY: Vec3 = [-0.45, 0.8, 0.3];
/// The gray's share on a face seen edge-on from behind the light, and on one square to it. The brightest stays under the background's, so that a hole isn't taken for a lit face.
const DARK: f64 = 0.4;
const BRIGHT: f64 = 1.1;
/// The share the faces seen from behind in a ship cut open keep of their light.
const INSIDE: f64 = 0.75;
const HIGHLIGHT_MIX: f64 = 0.65;
/// Faces less solid than this aren't there to be seen.
const CLEAR: f64 = 0.003;
/// Glass: how much of what is behind it it takes, and its tint.
const GLASS_ALPHA: f64 = 0.3;
const GLASS: Vec3 = [0.75, 1.0, 1.15];
/// How far a triangle reaches over its edges, in the frame's pixels, so that no crack stays between two of them.
const OVER_PX: f64 = 0.02;
/// The lines' width in the frame's pixels.
const LINE_PX: f64 = 2.0;

pub struct FormDrawOptions<'a> {
    /// Cut open, by a cutaway or clip planes: back faces show, lit as fronts are and darker.
    pub opened: bool,
    pub planes: &'a [ClipPlane],
    pub highlight: &'a JsSet<PartId>,
    /// 0 to 1, mixed in as the other looks do.
    pub highlight_color: [f64; 3],
    /// False for no lines at the bends and round the outside.
    pub outlines: bool,
    /// Windows drawn solid, as nothing of the inside is drawn behind them.
    pub solid_windows: bool,
}

fn unit(v: Vec3) -> Vec3 {
    let l = hypot3(v[0], v[1], v[2]);
    if l > 0.0 { v.map(|x| x / l) } else { v }
}

/// The gray's share at a point whose normal, in the eye's directions and of length 1, is `n`: even steps for even turns toward the light, over all that an eye can see.
fn lit(n: &Vec3) -> f64 {
    let key = unit(KEY);
    let least = -hypot2(key[0], key[1]);
    DARK + (BRIGHT - DARK) * js_max(0.0, js_min(1.0, (dot(n, &key) - least) / (1.0 - least)))
}

/// A triangle as this camera sees it.
struct Seen {
    /// Its corners in camera space.
    c: [Vec3; 3],
    /// Its unit normal there, turned toward the eye, and 1, or -1 where that is its back.
    toward: Vec3,
    side: f64,
    /// How its depth key changes over a pixel to the right and one down.
    slope: [f64; 2],
}

fn seen(scene: &Scene, cam: &Camera, i: usize) -> Option<Seen> {
    let at = scene.pos[9 * i..9 * i + 9].as_chunks::<3>().0;
    let c: [Vec3; 3] = std::array::from_fn(|k| to_camera(cam, &at[k]));
    // Outward in camera space, as in game_draw's Painter::new.
    let m = cross(&sub(&c[1], &c[0]), &sub(&c[2], &c[0]));
    let len = hypot3(m[0], m[1], m[2]);
    if len.is_nan() || len <= 0.0 {
        return None;
    }
    let far = dot(&m, &c[0]);
    let side = if (if cam.ortho { m[2] } else { far }) < 0.0 { 1.0 } else { -1.0 };
    // The key is 1/t, or -t without perspective: both even over the picture.
    let by = (if cam.ortho { m[2] } else { far }) * cam.scale;
    let slope = if by == 0.0 { [0.0; 2] } else { [m[0] / by, -m[1] / by] };
    Some(Seen { c, toward: m.map(|x| x * side / len), side, slope })
}

fn picture(scene: &Scene, i: usize) -> Option<&Texture> {
    match usize::try_from(scene.own_index.get(i).copied().unwrap_or(-1)) {
        Ok(own) => scene.own.get(own).map(|t| &**t),
        Err(_) => scene.tex.slots.get(usize::from(*scene.slot.get(i)?)).map(|t| &**t),
    }
}

/// What is drawn of a frame's pixels, whichever of the two passes.
struct Buffers<'a> {
    depth: &'a mut [f32],
    id: &'a mut [i32],
}

/// Draws the scene in the look 'form'. It fills `f` as `draw_game` does (color, depth, and in `f.id` the triangle at each pixel) and answers the same.
/// What the game doesn't draw isn't drawn: clear faces, clear spots of a picture, faces with an effect there is none of. Glass is a light tint with its edges, from both sides, over all that is
/// behind it. Stored normals that are none are taken from the triangle. It doesn't fail.
pub fn draw_form(f: &mut Frame, scene: &Scene, cam: &Camera, o: &FormDrawOptions<'_>) -> Result<GameDrawResult, SohError> {
    let n = scene.n as usize;
    let mut normals = vec![0f32; 3 * n];
    let mut slopes = vec![[0f64; 2]; n];
    let mut is_hl = vec![0u8; n];
    let (w, h) = (f.w, f.h);
    let is_glass = |i: usize| scene.opacity[i] < 0.999 && !(o.solid_windows && f64::from(scene.layer[i]) == layers::WINDOW);
    // Decals lie on a surface and are no form of their own.
    let shaped = |i: usize| !(layers::DECAL..=layers::OWN_DECAL).contains(&f64::from(scene.layer[i]));
    let order: Vec<usize> = scene.order.iter().map(|i| *i as usize).filter(|i| f64::from(scene.opacity[*i]) > CLEAR && (shaped(*i) || !is_glass(*i))).collect();

    // One triangle into the buffers, and its gray at each pixel it wins.
    let mut draw = |i: usize, b: Buffers<'_>, behind: Option<&[f32]>, paint: &mut dyn FnMut(usize, Vec3)| {
        let glass = is_glass(i);
        let Some(t) = seen(scene, cam, i) else { return };
        if t.side < 0.0 && !glass && (!o.opened || scene.room[i] != 0) {
            return;
        }
        let share = if t.side > 0.0 || glass { 1.0 } else { INSIDE };
        (0..3).for_each(|k| normals[3 * i + k] = t.toward[k] as f32);
        slopes[i] = t.slope;
        is_hl[i] = u8::from(o.highlight.has(&PartId(scene.part[i] as u16)));
        let cut = picture(scene, i).filter(|p| p.cut);
        for s in clip_project(cam, &t.c[0], &t.c[1], &t.c[2], o.planes) {
            scan_tri_over(w, h, &s, OVER_PX, |p, k, b0, b1| {
                let k = k as f32;
                if !(k > b.depth[p]) || behind.is_some_and(|d| !(k > d[p])) {
                    return;
                }
                let at = [b0, b1, 1.0 - b0 - b1];
                if let Some(tex) = cut {
                    let [u, v] = [0, 1].map(|a| (0..3).map(|j| at[j] * f64::from(scene.uv[6 * i + 2 * j + a])).sum());
                    if f64::from(sample_filtered_f32(tex, u, v, 0.0)[3]) <= DISCARD_ALPHA {
                        return;
                    }
                }
                b.depth[p] = k;
                b.id[p] = i as i32;
                let stored: Vec3 = std::array::from_fn(|a| (0..3).map(|j| at[j] * f64::from(scene.normal[9 * i + 3 * j + a])).sum());
                let l = hypot3(stored[0], stored[1], stored[2]);
                // Camera space has its third axis away from the eye; the eye's has it toward.
                let normal = if l > 1e-6 {
                    let s = stored.map(|x| x * t.side / l);
                    [dot(&s, &cam.right), dot(&s, &cam.up), -dot(&s, &cam.fwd)]
                } else {
                    [t.toward[0], t.toward[1], -t.toward[2]]
                };
                let gray = lit(&normal) * share;
                let mut color = GRAY.map(|c| c * gray);
                if is_hl[i] != 0 {
                    let s = (color[0] + color[1] + color[2]) / 3.0;
                    color = std::array::from_fn(|a| color[a] + (o.highlight_color[a] * s - color[a]) * HIGHLIGHT_MIX);
                }
                paint(p, color);
            });
        }
    };
    let Frame { depth, id, rgb, .. } = &mut *f;
    for i in order.iter().copied().filter(|i| !is_glass(*i)) {
        draw(i, Buffers { depth, id }, None, &mut |p, c| (0..3).for_each(|a| rgb[3 * p + a] = c[a] as f32));
    }
    // The nearest glass at each pixel, in front of all that is solid.
    let size = f.id.len();
    let (mut glass_at, mut glass_depth, mut tint) = (vec![-1i32; size], vec![f32::NEG_INFINITY; size], vec![]);
    let glass: Vec<usize> = order.iter().copied().filter(|i| is_glass(*i)).collect();
    if !glass.is_empty() {
        tint = vec![[0f64; 3]; size];
        for i in &glass {
            draw(*i, Buffers { depth: &mut glass_depth, id: &mut glass_at }, Some(&f.depth), &mut |p, c| tint[p] = c);
        }
    }

    let darken = |rgb: &mut [f32], marks: &[bool]| {
        for (px, _) in rgb.as_chunks_mut::<3>().0.iter_mut().zip(marks).filter(|(_, m)| **m) {
            *px = std::array::from_fn(|a| (f64::from(px[a]) + (LINE[a] - f64::from(px[a])) * LINE_ALPHA) as f32);
        }
    };
    if o.outlines {
        let mut marks = ends(f, scene, cam, &normals, &slopes);
        // Where a solid sheet ends on another surface nothing bends: a strip laid on a hull has no line.
        let edges = edges_of(scene, order.iter().copied().filter(|i| shaped(*i) && !is_glass(*i)), false);
        bends(&mut marks, w, h, &f.depth, cam, o.planes, o.opened, &edges);
        darken(&mut f.rgb, &marks);
    }
    if !glass.is_empty() {
        for (p, _) in glass_at.iter().enumerate().filter(|(_, i)| **i >= 0) {
            for a in 0..3 {
                let was = f64::from(f.rgb[3 * p + a]);
                f.rgb[3 * p + a] = (was + (js_min(1.0, tint[p][a] * GLASS[a]) - was) * GLASS_ALPHA) as f32;
            }
        }
        if o.outlines {
            let mut marks = vec![false; size];
            bends(&mut marks, w, h, &nearer(&glass_depth, &f.depth), cam, o.planes, true, &edges_of(scene, glass.iter().copied(), true));
            darken(&mut f.rgb, &marks);
        }
    }
    Ok(GameDrawResult { normals, is_hl, blend_top: glass_at, notes: vec![] })
}

/// Whichever of two is nearer at each pixel.
fn nearer(a: &[f32], b: &[f32]) -> Vec<f32> {
    a.iter().zip(b).map(|(a, b)| a.max(*b)).collect()
}

/// Where the parts of these triangles bend; with `open`, where they end too.
fn edges_of(scene: &Scene, tris: impl Iterator<Item = usize>, open: bool) -> Vec<BendEdge> {
    let mut of: std::collections::BTreeMap<i32, Vec<usize>> = std::collections::BTreeMap::new();
    tris.filter(|i| !is_clear(scene, *i)).for_each(|i| of.entry(scene.part[i]).or_default().push(i));
    let lit = |i: &usize| -> ([Vec3; 3], [Vec3; 3]) {
        (corners(scene, *i), std::array::from_fn(|k| std::array::from_fn(|a| f64::from(scene.normal[9 * i + 3 * k + a]))))
    };
    of.values().flat_map(|l| bend_edges(l.iter().map(lit))).filter(|e| open || !e.open).collect()
}

fn corners(scene: &Scene, i: usize) -> [Vec3; 3] {
    std::array::from_fn(|k| std::array::from_fn(|a| scene.pos[9 * i + 3 * k + a]))
}

/// Whether two triangles of one part have a side in common: `edges_of` says whether it has a line.
fn share_a_side(scene: &Scene, a: usize, b: usize) -> bool {
    let near = |p: &Vec3, q: &Vec3| (0..3).all(|k| (p[k] - q[k]).abs() < 1.0 / 1024.0);
    let other = corners(scene, b);
    scene.part[a] == scene.part[b] && corners(scene, a).iter().filter(|p| other.iter().any(|q| near(p, q))).count() >= 2
}

/// Whether a triangle's picture is clear at its corners and its middle.
fn is_clear(scene: &Scene, i: usize) -> bool {
    let Some(tex) = picture(scene, i).filter(|p| p.cut) else { return false };
    let uv = |k: usize, a: usize| f64::from(scene.uv[6 * i + 2 * k + a]);
    let middle = [0, 1].map(|a| (uv(0, a) + uv(1, a) + uv(2, a)) / 3.0);
    let at = |q: [f64; 2]| f64::from(sample_filtered_f32(tex, q[0], q[1], 0.0)[3]) <= DISCARD_ALPHA;
    at(middle) && (0..3).all(|k| at([uv(k, 0), uv(k, 1)]))
}

/// Marks the pixels of the edges that show: where nothing at the pixel or one beside it is in front of them. `both`: edges whose triangles all look away show too.
#[allow(clippy::too_many_arguments)]
fn bends(marks: &mut [bool], w: u32, h: u32, depth: &[f32], cam: &Camera, planes: &[ClipPlane], both: bool, edges: &[BendEdge]) {
    let (across, down) = (w as usize, h as usize);
    for e in edges {
        let way = if cam.ortho { cam.fwd } else { sub(&e.ends[0], &cam.origin) };
        // The game's corners go clockwise, so a triangle's way as bend_edges has it is inward.
        let turned = |n: &Vec3| dot(n, &way) > 0.0;
        let back = !e.ways.is_empty() && !e.ways.iter().any(turned);
        if back && !both {
            continue;
        }
        let Some([a, b]) = planes.iter().try_fold(e.ends.map(|p| to_camera(cam, &p)), |s, q| clip_segment_to(s, |p| dot(&q.n, p) - q.d)) else { continue };
        let Some([a, b]) = on_picture([to_screen(cam, &a), to_screen(cam, &b)], f64::from(w), f64::from(h)) else { continue };
        line_pixels(w, h, &a, &b, LINE_PX, |p, k| {
            let (x, y) = (p % across, p / across);
            // A quarter of a pixel's own size, or as much of the distance.
            let slack = if cam.ortho { 0.25 / cam.scale } else { 2e-4 * k.abs() };
            let shows = |q: usize| k >= f64::from(depth[q]) - slack;
            marks[p] |= (y.saturating_sub(1)..(y + 2).min(down)).any(|y| (x.saturating_sub(1)..(x + 2).min(across)).any(|x| shows(y * across + x)));
        });
    }
}

/// A segment on the screen cut to the picture and a little round it: a near one can be very long.
fn on_picture(s: [Vec3; 2], w: f64, h: f64) -> Option<[Vec3; 2]> {
    let sides: [&dyn Fn(&Vec3) -> f64; 4] = [&|p| p[0] + 4.0, &|p| w + 4.0 - p[0], &|p| p[1] + 4.0, &|p| h + 4.0 - p[1]];
    sides.iter().try_fold(s, |s, side| clip_segment_to(s, side))
}

/// The lines found in the picture: round the outside, where a surface ends in front of another, and where two that turn away from each other meet, each at least two pixels wide there. The bends between triangles of one part with a side in common are `edges_of`'s.
fn ends(f: &Frame, scene: &Scene, cam: &Camera, normals: &[f32], slopes: &[[f64; 2]]) -> Vec<bool> {
    let (w, h) = (f.w as usize, f.h as usize);
    let most = cos((BEND_DEG * PI) / 180.0);
    let mut marks = vec![false; w * h];
    let turns = |a: i32, b: i32| {
        let n = |t: i32, k: usize| f64::from(normals[3 * t as usize + k]);
        (0..3).map(|k| n(a, k) * n(b, k)).sum::<f64>() < most
    };
    // Whether two neighbors, one `axis` further, belong to surfaces that don't meet between them: each is carried on to the other's pixel. Where they meet, both come out on the same side.
    let apart = |i: usize, j: usize, axis: usize| {
        let (di, dj) = (f64::from(f.depth[i]), f64::from(f.depth[j]));
        let tol = if cam.ortho { 2.5 / cam.scale } else { 0.01 * js_max(di.abs(), dj.abs()) };
        let (on, back) = (di + slopes[f.id[i] as usize][axis] - dj, dj - slopes[f.id[j] as usize][axis] - di);
        on * back < 0.0 && js_min(on.abs(), back.abs()) > tol
    };
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            for (axis, at, long, by) in [(0, x, w, 1), (1, y, h, w)] {
                if at + 1 >= long {
                    continue;
                }
                let j = i + by;
                let (a, b) = (f.id[i], f.id[j]);
                if a == b {
                    continue;
                }
                let line = a < 0 || b < 0 || apart(i, j, axis) || {
                    let same = |p: usize, t: i32| f.id[p] >= 0 && !turns(f.id[p], t);
                    turns(a, b) && at > 0 && at + 2 < long && same(i - by, a) && same(j + by, b) && !share_a_side(scene, a as usize, b as usize)
                };
                if line {
                    (marks[i], marks[j]) = (true, true);
                }
            }
        }
    }
    marks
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
                s.layer.push(layers::HULL as u8);
                s.order.push(s.n as i32);
                s.n += 1.0;
            }
        }
        s
    }

    fn clear_picture() -> Texture {
        use crate::texture::image::{Image, PngOptions, Rgba};
        let mut img = Image::new(2.0, 2.0, None).unwrap();
        img.fill(&Rgba { rgb: [90.0; 3], a: Some(0.0) });
        let t = crate::render::sampler::decode_texture(&img.to_png(&PngOptions::default()).unwrap()).unwrap();
        assert!(t.cut);
        t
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
        draw_form(&mut f, scene, cam, &FormDrawOptions { opened: false, planes: &[], highlight: &none, highlight_color: [1.0, 0.5, 0.05], outlines, solid_windows: false }).unwrap();
        f
    }

    fn at(f: &Frame, x: u32, y: u32) -> f32 {
        f.rgb[3 * (y * f.w + x) as usize]
    }

    /// The gray of each side of a box that shows as more than a sliver, from an eye that way.
    fn sides(eye: Vec3) -> Vec<f64> {
        let cam = camera(eye, [0.0, 0.0, 1.0]);
        let ways = (0..3).flat_map(|k| [1.0, -1.0].map(|s| std::array::from_fn(|a| if a == k { s } else { 0.0 })));
        ways.map(|n: Vec3| [dot(&n, &cam.right), dot(&n, &cam.up), -dot(&n, &cam.fwd)]).filter(|n| n[2] > 0.2).map(|n| lit(&n) * GRAY[1]).collect()
    }

    #[test]
    fn every_side_of_a_box_can_be_read_from_everywhere() {
        let (mut pairs, mut alike) = (0, 0);
        for high in (-80..=80).step_by(10) {
            for round in (0..360).step_by(10) {
                let (e, a) = (f64::from(high) * PI / 180.0, f64::from(round) * PI / 180.0);
                let l = sides([30.0 * cos(e) * cos(a), 30.0 * cos(e) * crate::js::jsmath::sin(a), 30.0 * crate::js::jsmath::sin(e)]);
                // Lighter than the lines, and darker than the background.
                assert!(l.iter().all(|x| (0.26..0.8).contains(x)), "{high} {round}: {l:?}");
                for (i, x) in l.iter().enumerate() {
                    pairs += l.len() - 1 - i;
                    alike += l[i + 1..].iter().filter(|y| (*y - x).abs() < 0.03).count();
                }
            }
        }
        assert!(alike * 25 < pairs, "{alike} of {pairs}");
    }

    #[test]
    fn from_below_at_a_slant_the_sides_of_a_box_are_far_apart() {
        for eye in [[50.0, -60.0, -50.0], [900.0, -900.0, -700.0], [-700.0, 900.0, -600.0]] {
            let l = sides(eye);
            assert_eq!(l.len(), 3);
            assert!((0..3).all(|i| (l[i] - l[(i + 1) % 3]).abs() > 0.06), "{l:?}");
        }
    }

    #[test]
    fn what_the_game_does_not_draw_hides_nothing() {
        let cam = camera([0.0, -30.0, 10.0], [0.0, 0.0, 1.0]);
        let mut s = boxes(&[([-2.0; 3], [2.0; 3]), ([-6.0; 3], [6.0; 3])], 1.0);
        let alone = drawn(&boxes(&[([-2.0; 3], [2.0; 3])], 1.0), &cam, true);
        // Not among those the game draws.
        let all = s.order.clone();
        s.order.truncate(12);
        assert_eq!(drawn(&s, &cam, true).rgb, alone.rgb);
        // Opacity 0.
        s.order = all;
        (12..24).for_each(|i| s.opacity[i] = 0.0);
        assert_eq!(drawn(&s, &cam, true).rgb, alone.rgb);
        // A clear picture.
        (12..24).for_each(|i| s.opacity[i] = 1.0);
        s.own_index = (0..24).map(|i| if i < 12 { -1 } else { 0 }).collect();
        s.uv = vec![0.5; 6 * 24];
        s.own = vec![clear_picture().into()];
        assert_eq!(drawn(&s, &cam, true).rgb, alone.rgb);
    }

    #[test]
    fn a_wall_under_a_pixel_wide_has_a_whole_line() {
        // A plate a tenth of a pixel high, its edges slanted across the pixels, on a wide floor.
        let cam = camera([10.0, -13.0, 30.0], [0.0, 1.0, 0.2]);
        let s = boxes(&[([-40.0, -40.0, -1.0], [40.0, 40.0, 0.0]), ([-5.0, -5.0, 0.0], [5.0, 5.0, 0.025])], 1.0);
        let (with, without) = (drawn(&s, &cam, true), drawn(&s, &cam, false));
        let front = [-4.5, 4.5].map(|x| to_screen(&cam, &to_camera(&cam, &[x, -5.0, 0.025])));
        for i in 0..=100 {
            let q: Vec3 = std::array::from_fn(|k| front[0][k] + (front[1][k] - front[0][k]) * f64::from(i) / 100.0);
            let (x, y) = (q[0] as u32, q[1] as u32);
            assert!(at(&with, x, y) < at(&without, x, y), "{i}");
        }
    }

    #[test]
    fn a_flat_face_has_no_crack_and_no_line_on_it() {
        // Squares whose diagonals run through the middles of pixels.
        for size in [8.0, 7.75, 6.5, 5.3] {
            let s = boxes(&[([-size; 3], [size; 3])], 1.0);
            let cam = camera([0.0, 0.0, 30.0], [0.0, 1.0, 0.0]);
            let (with, without) = (drawn(&s, &cam, true), drawn(&s, &cam, false));
            assert!((16..48).all(|x| (16..48).all(|y| at(&with, x, y) == at(&without, x, y) && at(&with, x, y) == at(&with, 32, 32))), "{size}");
        }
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
    fn what_is_behind_glass_reads_through_it() {
        let cam = camera([0.0, -30.0, 0.0], [0.0, 0.0, 1.0]);
        let mut s = boxes(&[([-2.0; 3], [2.0; 3]), ([-6.0; 3], [6.0; 3])], 1.0);
        (12..24).for_each(|i| s.opacity[i] = 0.5);
        let (with, alone) = (drawn(&s, &cam, true), drawn(&boxes(&[([-6.0; 3], [6.0; 3])], 0.5), &cam, true));
        // The box in it, its outline, and the glass's own edge, which nothing at all is behind.
        assert!((at(&with, 32, 32) - at(&alone, 32, 32)).abs() > 0.1);
        assert!(at(&with, 24, 32) < at(&with, 32, 32));
        assert!(at(&alone, 8, 32) < at(&alone, 32, 32));
        // The solid box is what the pixel has; the glass is told beside it.
        assert!(with.id[32 * 64 + 32] < 12);
    }

    #[test]
    fn a_strip_laid_on_a_face_has_no_line() {
        let cam = camera([0.0, -30.0, 0.0], [0.0, 0.0, 1.0]);
        let mut s = boxes(&[([-6.0; 3], [6.0; 3]), ([-3.0, -6.01, -0.3], [3.0, -6.0, 0.3])], 1.0);
        // Of the second box the front alone, an open sheet.
        let front = |i: &i32| *i < 12 || (0..3).all(|k| s.pos[9 * *i as usize + 3 * k + 1] < -6.005);
        let order: Vec<i32> = s.order.iter().copied().filter(front).collect();
        assert_eq!(order.len(), 14);
        s.order = order;
        let with = drawn(&s, &cam, true);
        assert!((16..48).all(|y| at(&with, 32, y) == at(&with, 32, 20)));
    }
}
