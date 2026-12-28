// SPDX-License-Identifier: MIT
//! What a bevel leaves alone: every old face it leaves in its plane shows the same picture at the same place, in the paint and the light it
//! had. And the same bevel gives the same faces, however often it is made.

use crate::build::hull::bevel::one::bevel_one;
use crate::build::hull::bevel::one_cases::{asked, solid};
use crate::build::hull::bevel::{EdgeSelector, select_edges};
use crate::build::hull::kernel::{Corner, HullMesh, SNAP_FT, Tri, center, closest_on_tri, mesh_faces, new_group, to_mesh};
use crate::build::hull::regions::field_weights;
use crate::build::hull::select::EdgeRef;
use crate::format::errors::SohError;
use crate::mesh::Mesh;
use crate::vec3::{Vec3, add_scaled, cross, distance, dot, length, lerp, scale, sub};
use std::collections::HashMap;
use std::sync::Arc;

/// No triangle smaller than this is looked at: nobody sees what picture it shows.
const SEEN_SQFT: f64 = 1e-3;
/// How far a UV may be off: a texel of an image of 512.
const OFF_UV: f64 = 1.0 / 512.0;

/// The mesh with each corner's UV by the two axes its triangle lies along the most, 5 ft to a picture, `on` further for each face.
fn dressed(m: &Arc<Mesh>, on: impl Fn(u32, &Vec3) -> [f64; 2]) -> Arc<Mesh> {
    let mut h = to_mesh(m);
    let pos = h.pos.clone();
    for t in &mut h.tris {
        let n = wound(&t.v.map(|v| pos[v as usize]));
        let k = (0..3).fold(0, |b, k| if n[k].abs() > n[b].abs() { k } else { b });
        let more = on(t.face, &n);
        for (v, c) in t.v.iter().zip(&mut t.c) {
            let p = pos[*v as usize];
            c.uv = [0, 1].map(|j| f64::from((p[if j < k { j } else { j + 1 }] / 5.0 + more[j]) as f32));
        }
    }
    mesh_faces(&h, Some(m), None).unwrap()
}

/// Which way a stored triangle faces, as long as twice its area.
fn wound([a, b, c]: &Tri) -> Vec3 {
    cross(&sub(c, a), &sub(b, a))
}

fn unit(v: &Vec3) -> Vec3 {
    scale(v, 1.0 / length(v))
}

/// Every place of `new` that lies in an old face, with the way it looked: a triangle whose middle lies on an old one that faces the same way
/// has to have its paint, and its picture and light at places all over it. Gives the area of those that don't, and the first.
fn lost(old: &HullMesh, new: &HullMesh) -> Option<(f64, String)> {
    let shapes = |m: &HullMesh| m.tris.iter().map(|t| t.v.map(|v| m.pos[v as usize])).collect::<Vec<Tri>>();
    let (was, now) = (shapes(old), shapes(new));
    let (mut area, mut first) = (0.0, None);
    for (t, s) in new.tris.iter().zip(&now) {
        let n = wound(s);
        if length(&n) < 2.0 * SEEN_SQFT {
            continue;
        }
        let on = |p: &Vec3| -> Vec<usize> {
            (0..was.len()).filter(|i| { let w = wound(&was[*i]); length(&w) > 0.0 && dot(&unit(&w), &unit(&n)) > 0.99999 && distance(&closest_on_tri(p, &was[*i]), p) <= SNAP_FT }).collect()
        };
        if on(&center(s)).is_empty() {
            continue;
        }
        // Its middle, and places near its corners.
        for q in [center(s)].into_iter().chain(s.iter().map(|p| lerp(p, &center(s), 0.02))) {
            let of = |c: &[Corner; 3], s: &Tri| {
                let [a, b] = field_weights(s, &q);
                let w = [a, b, 1.0 - a - b];
                let uv = [0, 1].map(|k| (0..3).map(|j| w[j] * c[j].uv[k]).sum::<f64>());
                let light = (0..3).fold([0.0; 3], |l, j| add_scaled(&l, &c[j].normal, w[j]));
                (uv, light)
            };
            let (uv, light) = of(&t.c, s);
            let same = |i: &usize| {
                let o = &old.tris[*i];
                let (uv0, light0) = of(&o.c, &was[*i]);
                o.attr == t.attr && o.c[0].extra == t.c[0].extra && (0..2).all(|k| (uv[k] - uv0[k]).abs() < OFF_UV) && distance(&light, &light0) < 0.01
            };
            if !on(&q).iter().any(same) {
                area += length(&n) / 2.0;
                let there: Vec<_> = on(&q).iter().map(|i| of(&old.tris[*i].c, &was[*i])).collect();
                first.get_or_insert(format!("at {q:?} {uv:?} lit {light:?} for {there:?}, in {s:?}"));
                break;
            }
        }
    }
    first.map(|f| (area, f))
}

/// Triangles over numbered places, counter-clockwise seen from outside, each with the number of its face and its paint.
fn made(pos: &[Vec3], tris: &[([usize; 3], u32, u8)]) -> Arc<Mesh> {
    let mut h = to_mesh(&solid(&tris.iter().map(|t| t.0.map(|v| pos[v]).to_vec()).collect::<Vec<_>>()));
    let mut names: HashMap<u32, u32> = HashMap::new();
    for (t, (_, face, paint)) in h.tris.iter_mut().zip(tris) {
        t.attr = vec![*paint];
        t.group = *names.entry(*face).or_insert_with(new_group);
    }
    mesh_faces(&h, None, None).unwrap()
}

fn near(list: &[[Vec3; 2]]) -> EdgeSelector {
    EdgeSelector::Edges { edges: list.iter().map(|[a, b]| EdgeRef::AB { a: *a, b: *b }).collect() }
}

fn plain(_: u32, _: &Vec3) -> [f64; 2] {
    [0.0; 2]
}

#[test]
fn faces_beside_a_bevel_keep_their_picture() {
    for (name, m, e, width) in [
        ("sliced", dressed(&made(&SLICED_POS, &SLICED_TRIS), plain), vec![[SLICED_POS[9], SLICED_POS[11]]], 0.3),
        ("plate", dressed(&made(&PLATE_POS, &PLATE_TRIS), plain), vec![[PLATE_POS[0], PLATE_POS[3]], [PLATE_POS[4], PLATE_POS[7]]], 0.11),
    ] {
        let h = to_mesh(&m);
        let picked = select_edges(&h, &near(&e), "test").unwrap();
        let bytes = || {
            let x = bevel_one(&m, &h, &picked, &asked(width, false), "test").map_err(|e| SohError::from(e).message).unwrap().unwrap();
            let l = to_mesh(&x.faces);
            assert!(lost(&h, &l).is_none(), "{name}: {:?}", lost(&h, &l));
            l.pos.iter().flatten().map(|x| x.to_bits()).collect::<Vec<u64>>()
        };
        // And the same bevel comes out the same.
        assert_eq!(bytes(), bytes(), "{name}");
    }
}

const SLICED_POS: [Vec3; 16] = [[3.5390625, -4.489199818240691, -3.96875], [3.5390625, -5.84375, 1.7719629259053038], [3.5390625, -5.84375, -2.5400119236939958], [3.5390625000000004, -3.103891191119115, 3.96875], [3.5390625, 0.4998264567194233, 3.96875], [3.5390625, 5.84375, -2.009030419688407], [3.5390625, 5.84375, -3.96875], [-3.5390625, 1.484742667548884, -3.96875], [-3.5390625, -5.84375, -0.4497690019655227], [-3.5390625, -5.84375, 3.96875], [-3.5390625, -2.5074937403367366, -3.96875], [-3.5445893191707274, 5.849339756448239, 3.9656713154330143], [2.131450514018719, 5.84375, -0.2166810244127737], [0.8695835207605793, 5.84375, -3.96875], [-1.1572079242680413, 5.847455858017425, 3.966708915027634], [1.4296334226775866, -5.84375, 3.96875]];
const SLICED_TRIS: [([usize; 3], u32, u8); 28] = [([0, 1, 2], 0, 2), ([3, 0, 4], 0, 2), ([0, 3, 1], 0, 2), ([0, 5, 4], 0, 2), ([5, 0, 6], 0, 2), ([7, 8, 9], 105, 8), ([8, 7, 10], 105, 8), ([7, 9, 11], 106, 8), ([11, 12, 13], 7, 2), ([13, 5, 6], 7, 2), ([12, 11, 14], 7, 2), ([5, 13, 12], 7, 2), ([8, 1, 15], 11, 2), ([8, 15, 9], 11, 2), ([1, 8, 2], 11, 2), ([11, 4, 14], 14, 2), ([11, 3, 4], 14, 2), ([11, 15, 3], 14, 2), ([15, 11, 9], 14, 2), ([0, 7, 13], 18, 2), ([7, 0, 10], 18, 2), ([6, 0, 13], 18, 2), ([1, 3, 15], 121, 8), ([11, 13, 7], 122, 8), ([4, 12, 14], 23, 2), ([4, 5, 12], 23, 2), ([10, 2, 8], 125, 2), ([2, 10, 0], 125, 2)];

const PLATE_POS: [Vec3; 26] = [[15.21875, 0.0, 0.0], [15.21875, 8.453125, 0.53125], [15.21875, 0.0, 0.53125], [15.21875, 8.453125, 0.0], [0.0, 8.453125, 0.0], [0.0, 0.0, 0.53125], [0.0, 8.453125, 0.53125], [0.0, 0.0, 0.0], [6.171875, 5.109375, 0.53125], [6.171875, 6.9336419753086425, 0.53125], [1.6875, 6.3007330246913575, 0.53125], [1.6875, 8.125, 0.53125], [6.171875, 8.125, 0.53125], [1.6875, 5.109375, 0.53125], [3.459104938271605, 8.125, 0.53125], [4.400270061728396, 5.109375, 0.53125], [1.6874999999999996, 7.51581750513347, 0.0], [1.6875, 6.9336419753086425, 0.0], [6.019986136783734, 5.109375, 0.0], [1.6875, 5.109375, 0.0], [3.459104938271605, 5.109375, 0.0], [6.171875, 5.109375, 0.0], [6.171875, 6.3007330246913575, 0.0], [6.171875, 8.125, 0.0], [1.6875, 8.125, 0.0], [4.400270061728396, 8.125, 0.0]];
const PLATE_TRIS: [([usize; 3], u32, u8); 52] = [([0, 1, 2], 100, 2), ([1, 0, 3], 100, 2), ([4, 5, 6], 101, 2), ([5, 4, 7], 101, 2), ([3, 6, 1], 102, 8), ([6, 3, 4], 102, 8), ([7, 2, 5], 103, 8), ([2, 7, 0], 103, 8), ([5, 1, 8], 4, 2), ([8, 1, 9], 4, 2), ([10, 11, 6], 4, 2), ([9, 1, 12], 4, 2), ([1, 6, 12], 4, 2), ([6, 5, 13], 4, 2), ([13, 10, 6], 4, 2), ([12, 6, 14], 4, 2), ([6, 11, 14], 4, 2), ([13, 5, 15], 4, 2), ([5, 8, 15], 4, 2), ([1, 5, 2], 4, 2), ([4, 16, 17], 16, 2), ([0, 7, 18], 16, 2), ([4, 17, 19], 16, 2), ([19, 7, 4], 16, 2), ([18, 7, 20], 16, 2), ([7, 19, 20], 16, 2), ([3, 0, 21], 16, 2), ([0, 18, 21], 16, 2), ([3, 21, 22], 16, 2), ([4, 3, 23], 16, 2), ([3, 22, 23], 16, 2), ([16, 4, 24], 16, 2), ([24, 4, 25], 16, 2), ([4, 23, 25], 16, 2), ([22, 8, 9], 30, 2), ([8, 22, 21], 30, 2), ([9, 23, 22], 30, 2), ([23, 9, 12], 30, 2), ([17, 11, 10], 34, 2), ([24, 11, 16], 34, 2), ([11, 17, 16], 34, 2), ([10, 19, 17], 34, 2), ([19, 10, 13], 34, 2), ([25, 12, 14], 39, 2), ([12, 25, 23], 39, 2), ([14, 24, 25], 39, 2), ([24, 14, 11], 39, 2), ([20, 13, 15], 43, 2), ([13, 20, 19], 43, 2), ([21, 18, 8], 43, 2), ([15, 8, 18], 43, 2), ([15, 18, 20], 43, 2)];
