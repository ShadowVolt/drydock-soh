// SPDX-License-Identifier: MIT
//! Parts in colors of their own, and parts drawn alone with the others as faint outlines. The colors, in their order, are for everything that tells parts apart by color: a
//! render, a section, the two pictures of a join.

use crate::build::kit::held_parts;
use crate::format::design::Design;
use crate::format::parts::PartId;
use crate::js::jsmath::{cos, hypot3};
use crate::js::jsnum::{js_max, js_min, js_round};
use crate::render::cameras::{to_camera, Camera};
use crate::render::form_look::BEND_DEG;
use crate::render::index::RenderClip;
use crate::render::raster::{clip_segment_to, line_pixels, to_screen, Frame};
use crate::render::scene::{preview_state, solid_faces, DoorsShown, Scene};
use crate::vec3::{cross, dot, sub, Vec3};
use std::f64::consts::PI;
use std::collections::BTreeMap;
use std::sync::Arc;

/// A color and what a text calls it.
#[derive(Clone, Copy, Debug)]
pub struct PartColor {
    pub name: &'static str,
    /// 0 to 1.
    pub rgb: Vec3,
}

/// How many colors there are before they come round again.
pub const PART_COLORS: usize = 8;

/// Told apart by a reader who sees red and green alike too (after Okabe and Ito), and none like the highlight's orange or the outlines' ink.
const COLORS: [PartColor; PART_COLORS] = [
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
/// where there is one, else `f.id`'s (triangle numbers of `scene`); with `through`, a part behind a translucent one that isn't of `parts` gets its color too. Lines drawn already stay dark.
pub fn tint(f: &mut Frame, scene: &Scene, blend_top: Option<&[i32]>, parts: &[PartId], through: bool) {
    let place = |t: i32| usize::try_from(t).ok().and_then(|t| parts.iter().position(|id| i32::from(id.0) == scene.part[t]));
    for (p, px) in f.rgb.as_chunks_mut::<3>().0.iter_mut().enumerate() {
        let top = blend_top.map_or(-1, |b| b[p]);
        let Some(i) = place(top).or_else(|| if top < 0 || through { place(f.id[p]) } else { None }) else { continue };
        let light = 0.299 * f64::from(px[0]) + 0.587 * f64::from(px[1]) + 0.114 * f64::from(px[2]);
        let share = LEAST + (1.0 - LEAST) * light / PLAIN;
        *px = part_color(i).rgb.map(|c| js_max(0.0, js_min(1.0, c * share)) as f32);
    }
}

/// The faint outlines' gray, which reads on the light background and on the dark one, and how solid it is.
const FAINT: Vec3 = [0.47, 0.49, 0.54];
const SHOWN: f64 = 0.4;

/// A triangle lower than this share of its longest side has no surface to speak of, and says nothing of a bend.
const SLIVER: f64 = 2e-4;

pub struct BendEdge {
    pub ends: [Vec3; 2],
    /// The ways its triangles look, (b - a) x (c - a), of those that have a surface.
    pub ways: Vec<Vec3>,
    /// Only one triangle has it: the sheet ends there.
    pub open: bool,
}

/// A line that has started goes on over bends of more than this, in degrees.
const GOES_ON_DEG: f64 = 20.0;
/// An edge goes on from another where it turns from its direction by less than this, in degrees.
const TURN_DEG: f64 = 45.0;
/// Light breaks at an edge where the two sides' corner normals differ by more than this, in degrees.
const LIGHT_BREAK_DEG: f64 = 3.0;
/// A line shorter than this, in feet, shows only where the light breaks on it.
const SHORT_FT: f64 = 2.0;

/// An edge as its triangles are read.
struct Edge {
    ends: [Vec3; 2],
    /// Each triangle's corner normals at the two ends, of the first that had the edge.
    light: [Vec3; 2],
    count: usize,
    ways: Vec<Vec3>,
    /// The light on one side isn't the light on the other, or there is no other.
    breaks: bool,
}

/// The lines of a part's triangles, as the app's Form look finds them (view/form-look.ts bendLines): the edges that only one of them has, and where they bend. A line starts where they
/// bend by more than BEND_DEG and goes on, edge to edge in one direction, while the bend stays over GOES_ON_DEG. One shorter than SHORT_FT whose light doesn't break is left out. Each triangle
/// comes with its corners' normals. Corners within 1/1024 ft are one.
pub fn bend_edges(tris: impl Iterator<Item = ([Vec3; 3], [Vec3; 3])>) -> Vec<BendEdge> {
    let place = |p: &Vec3| p.map(|x| js_round(x * 1024.0) as i64);
    let same_light = cos((LIGHT_BREAK_DEG * PI) / 180.0);
    let alike = |a: &Vec3, b: &Vec3| dot(a, b) > same_light * hypot3(a[0], a[1], a[2]) * hypot3(b[0], b[1], b[2]);
    let mut edges: BTreeMap<[[i64; 3]; 2], Edge> = BTreeMap::new();
    for ([a, b, c], [na, nb, nc]) in tris {
        let n = cross(&sub(&b, &a), &sub(&c, &a));
        let len = hypot3(n[0], n[1], n[2]);
        let (pa, pb, pc) = (place(&a), place(&b), place(&c));
        if !len.is_finite() || pa == pb || pb == pc || pc == pa {
            continue;
        }
        let longest = [sub(&b, &a), sub(&c, &b), sub(&a, &c)].iter().map(|e| dot(e, e)).fold(0.0, js_max);
        let way = (len > SLIVER * longest).then(|| n.map(|x| x / len));
        for (p, q, u, v, nu, nv) in [(pa, pb, a, b, na, nb), (pb, pc, b, c, nb, nc), (pc, pa, c, a, nc, na)] {
            let (key, light) = if p < q { ([p, q], [nu, nv]) } else { ([q, p], [nv, nu]) };
            let e = edges.entry(key).or_insert_with(|| Edge { ends: [u, v], light, count: 0, ways: vec![], breaks: false });
            e.breaks |= e.count > 0 && !(alike(&e.light[0], &light[0]) && alike(&e.light[1], &light[1]));
            e.count += 1;
            e.ways.extend(way);
        }
    }
    let (starts, goes_on) = (cos((BEND_DEG * PI) / 180.0), cos((GOES_ON_DEG * PI) / 180.0));
    // 2 where a line starts, 1 where one can go on, 0 for no line.
    let strength = |e: &Edge| {
        let least = match (e.count, e.ways.as_slice()) {
            (1, _) => return 2,
            (2, [a, b]) => dot(a, b),
            // More than two: a sheet with a front and a back has four at each edge, and is as flat as one.
            _ => e.ways.iter().enumerate().flat_map(|(i, a)| e.ways[..i].iter().map(move |b| dot(a, b).abs())).fold(1.0, js_min),
        };
        if least < starts { 2 } else { u8::from(least < goes_on) }
    };
    let found: Vec<([[i64; 3]; 2], Edge, u8)> = edges.into_iter().filter_map(|(key, e)| Some(strength(&e)).filter(|s| *s > 0).map(|s| (key, e, s))).collect();
    // The edges at each place, each with its direction away from there.
    let mut at: BTreeMap<[i64; 3], Vec<(usize, Vec3)>> = BTreeMap::new();
    for (i, (key, e, _)) in found.iter().enumerate() {
        // `ends` is in its first triangle's order, the key sorted.
        let ends = if place(&e.ends[0]) == key[0] { e.ends } else { [e.ends[1], e.ends[0]] };
        let d = sub(&ends[1], &ends[0]);
        let l = hypot3(d[0], d[1], d[2]);
        let d = d.map(|x| x / l);
        at.entry(key[0]).or_default().push((i, d));
        at.entry(key[1]).or_default().push((i, d.map(|x| -x)));
    }
    // Edges that go on from one another are one line, known by the root of its edges.
    fn root(up: &mut [usize], mut i: usize) -> usize {
        while up[i] != i {
            up[i] = up[up[i]];
            i = up[i];
        }
        i
    }
    let mut up: Vec<usize> = (0..found.len()).collect();
    let straight = -cos((TURN_DEG * PI) / 180.0);
    for list in at.values() {
        for (k, (i, a)) in list.iter().enumerate() {
            for (j, b) in &list[k + 1..] {
                if dot(a, b) < straight {
                    let (i, j) = (root(&mut up, *i), root(&mut up, *j));
                    up[i] = j;
                }
            }
        }
    }
    // Each line's: whether it starts anywhere, how long it is, whether the light breaks on it.
    let mut lines = vec![(false, 0.0, false); found.len()];
    for (i, (_, e, s)) in found.iter().enumerate() {
        let d = sub(&e.ends[1], &e.ends[0]);
        let l = &mut lines[root(&mut up, i)];
        l.0 |= *s == 2;
        l.1 += hypot3(d[0], d[1], d[2]);
        l.2 |= e.breaks || e.count != 2;
    }
    let shown = |(i, (_, e, _)): (usize, ([[i64; 3]; 2], Edge, u8))| {
        let (starts, long, breaks) = lines[root(&mut up, i)];
        (starts && (long >= SHORT_FT || breaks)).then(|| BendEdge { ends: e.ends, ways: e.ways, open: e.count == 1 })
    };
    found.into_iter().enumerate().filter_map(shown).collect()
}

/// The outlines of `others`, faint, over a picture that is drawn without them: their edges and the lines where they bend (`bend_edges`). None crosses what is drawn, and where
/// many lie on one pixel it is no darker for it. Cut by `clip`; `ss` is the frame's pixels for each of the picture's. Doors and gear are as the Preview has them.
pub fn draw_faint(f: &mut Frame, d: &Arc<Design>, others: &[PartId], cam: &Camera, clip: &[RenderClip], ss: f64, blend_top: Option<&[i32]>) {
    let doors = DoorsShown::new();
    let mut lines = vec![false; f.id.len()];
    for p in held_parts(d).filter(|p| others.contains(&p.id)) {
        // A part whose faces can't be read has no outline; the rest of the picture stands.
        let Ok(Some(m)) = solid_faces(p, preview_state(), true, &doors) else { continue };
        let tris = m.shape.pos.view().tris().zip(m.nrm.view().tris()).map(|(t, n)| (t.map(|p| *p), n.map(|x| *x)));
        for BendEdge { ends, .. } in bend_edges(tris) {
            let cut = clip.iter().try_fold(ends, |s, c| clip_segment_to(s, |p| c.offset - dot(&c.normal, p)));
            let Some(s) = cut else { continue };
            let mut s = s.map(|p| to_camera(cam, &p));
            if !cam.ortho {
                let Some(near) = clip_segment_to(s, |p| p[2] - cam.near - 1e-6) else { continue };
                s = near;
            }
            line_pixels(f.w, f.h, &to_screen(cam, &s[0]), &to_screen(cam, &s[1]), ss, |p, _| lines[p] = true);
        }
    }
    let drawn = |p: usize| f.id[p] >= 0 || blend_top.is_some_and(|b| b[p] >= 0);
    for p in (0..lines.len()).filter(|p| lines[*p] && !drawn(*p)) {
        for (px, c) in f.rgb[3 * p..3 * p + 3].iter_mut().zip(FAINT) {
            *px = (f64::from(*px) + (c - f64::from(*px)) * SHOWN) as f32;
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
        tint(&mut f, &scene, None, &[PartId(4), PartId(9)], false);
        // Blue, then yellow.
        assert!(f.rgb[2] > f.rgb[0] && f.rgb[6] > f.rgb[8]);
        assert_eq!(f.rgb[9..], [0.9, 0.9, 0.9]);
        let (mut f, scene) = row();
        tint(&mut f, &scene, None, &[PartId(9)], false);
        assert_eq!(f.rgb[..6], [0.6, 0.6, 0.6, 0.2, 0.2, 0.2]);
    }

    #[test]
    fn shade_changes_brightness_and_not_hue() {
        let (mut f, scene) = row();
        tint(&mut f, &scene, None, &[PartId(4)], false);
        assert!(f.rgb[5] < f.rgb[2]);
        assert!((f.rgb[1] / f.rgb[2] - f.rgb[4] / f.rgb[5]).abs() < 1e-4);
    }

    #[test]
    fn a_part_left_out_has_its_edges_there_and_no_faces() {
        let boxed = |id, lo, hi| Arc::new(plain(id, crate::format::part_types::MESH, 0, PartBody::List { mesh: box_faces(&lo, &hi), suffix: Arc::default() }));
        let d = design(vec![boxed(1, [-4.0; 3], [4.0; 3])]);
        let cam = custom_camera(&CustomView { eye: [0.0, -30.0, 0.0], target: [0.0; 3], up: None, fov_deg: None, ortho_height: Some(16.0) }, 64.0).unwrap();
        let mut f = Frame::new(64, 64);
        draw_faint(&mut f, &d, &[PartId(1)], &cam, &[], 1.0, None);
        let at = |x: usize, y: usize| f.rgb[3 * (y * 64 + x) + 2];
        assert!((14..19).any(|x| at(x, 32) > 0.0));
        // The diagonal across the face is no edge.
        assert!((24..40).all(|x| at(x, x) == 0.0));
    }

    #[test]
    fn the_others_do_not_cross_the_part_that_is_shown() {
        let boxed = |id, lo, hi| Arc::new(plain(id, crate::format::part_types::MESH, 0, PartBody::List { mesh: box_faces(&lo, &hi), suffix: Arc::default() }));
        let d = design(vec![boxed(1, [-4.0; 3], [4.0; 3])]);
        let cam = custom_camera(&CustomView { eye: [0.0, -30.0, 0.0], target: [0.0; 3], up: None, fov_deg: None, ortho_height: Some(16.0) }, 64.0).unwrap();
        // The lower half of the picture shows a part, far behind the box.
        let mut f = Frame::new(64, 64);
        f.id[32 * 64..].fill(0);
        draw_faint(&mut f, &d, &[PartId(1)], &cam, &[], 1.0, None);
        assert!(f.rgb[..32 * 64 * 3].iter().any(|x| *x > 0.0));
        assert!(f.rgb[32 * 64 * 3..].iter().all(|x| *x == 0.0));
    }

    /// Faces side by side along y, each bent on from the one before by the next of `bends`, degrees; `long` is each one's length along y. Every triangle is lit by `light`, or by its own way.
    fn folds(bends: &[f64], long: f64, light: Option<Vec3>) -> Vec<BendEdge> {
        let (mut x, mut z, mut turn) = (0.0, 0.0, 0.0);
        let mut tris = vec![];
        for bend in std::iter::once(&0.0).chain(bends) {
            turn += bend * PI / 180.0;
            let (x1, z1) = (x + cos(turn), z - crate::js::jsmath::sin(turn));
            let (a, b, c, d) = ([x, 0.0, z], [x1, 0.0, z1], [x1, long, z1], [x, long, z]);
            for t in [[a, b, c], [a, c, d]] {
                let way = cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]));
                tris.push((t, [light.unwrap_or(way); 3]));
            }
            (x, z) = (x1, z1);
        }
        bend_edges(tris.into_iter())
    }

    /// The lines between two faces.
    fn inner(edges: &[BendEdge]) -> usize {
        edges.iter().filter(|e| !e.open).count()
    }

    #[test]
    fn a_line_whose_bend_wavers_about_the_limit_is_drawn_whole() {
        // A rail of stations along x, the fold along it 33, 31, 33 degrees: each stretch bends one face away from the flat one.
        let mut tris = vec![];
        for (i, bend) in [33.0f64, 31.0, 33.0].into_iter().enumerate() {
            let (x, x1) = (i as f64, i as f64 + 1.0);
            let (s, c) = (crate::js::jsmath::sin(bend * PI / 180.0), cos(bend * PI / 180.0));
            let quads = [[[x, -1.0, 0.0], [x1, -1.0, 0.0], [x1, 0.0, 0.0], [x, 0.0, 0.0]], [[x, 0.0, 0.0], [x1, 0.0, 0.0], [x1, c, -s], [x, c, -s]]];
            for [a, b, c, d] in quads {
                tris.extend([[a, b, c], [a, c, d]].map(|t| (t, [[0.0, 0.0, 1.0]; 3])));
            }
        }
        let on_the_fold = |e: &&BendEdge| e.ends.iter().all(|p| p[1] == 0.0 && p[2] == 0.0) && e.ends[0][0] != e.ends[1][0];
        assert_eq!(bend_edges(tris.iter().copied()).iter().filter(on_the_fold).count(), 3);
        // The same bend with nothing over the limit starts no line.
        assert_eq!(inner(&folds(&[31.0], 3.0, Some([0.0, 0.0, 1.0]))), 0);
    }

    #[test]
    fn no_dots() {
        let up = Some([0.0, 0.0, 1.0]);
        // Shorter than 2 ft and lit as one surface: nothing. Longer, or with the light broken there, a line.
        assert_eq!(inner(&folds(&[33.0], 1.5, up)), 0);
        assert_eq!(inner(&folds(&[33.0], 2.5, up)), 1);
        assert_eq!(inner(&folds(&[33.0], 1.5, None)), 1);
    }
}
