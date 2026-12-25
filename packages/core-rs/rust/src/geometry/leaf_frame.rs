// SPDX-License-Identifier: MIT
//! A door leaf's own frame, from its faces (geometry/leaf-frame.ts): the way it faces, its sides and its size.

// The comparisons are the original's, NaN and all.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::geometry::rasterise::{mesh_tris, Tri};
use crate::js::jsmath::cos;
use crate::js::jsnum::js_sign;
use crate::vec3::{add, cross, dot, length, scale, sub, unit_div as unit};
use crate::format::errors::SohError;
use crate::mesh::Mesh;
use crate::planned::Makers;
use crate::vec3::{Vec2, Vec3};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Two facings within this angle are one: the cosine of 1°.
pub fn same_facing_cos() -> f64 {
    cos(std::f64::consts::PI / 180.0)
}

/// A leaf's own frame.
#[derive(Clone)]
pub struct LeafFrame {
    pub center: Vec3,
    pub n: Vec3,
    pub t: Vec3,
    pub up: Vec3,
    pub width: f64,
    pub height: f64,
    pub thick: f64,
    pub level: bool,
}

pub fn points_of(faces: &Arc<Mesh>) -> Vec<Vec3> {
    faces.shape.pos.view().iter().copied().collect()
}

/// The least and most of `dot(p, axis)` over the points.
pub fn extent(points: &[Vec3], axis: &Vec3) -> Vec2 {
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in points {
        let d = dot(p, axis);
        lo = if d < lo { d } else { lo };
        hi = if d > hi { d } else { hi };
    }
    [lo, hi]
}

/// The leaf's frame from its faces.
pub fn leaf_frame(faces: &Arc<Mesh>, front: Option<&Vec3>, along: Option<&Vec3>, side: Option<&Vec3>) -> Result<LeafFrame, SohError> {
    let (facing, tris) = main_facing(faces)?;
    let main = along.map_or(facing, |a| folded(unit(a)));
    let points = points_of(faces);
    let given = |n: &Vec3| {
        let side = side?;
        let v = sub(side, &scale(n, dot(side, n)));
        (length(&v) > 1e-6 * length(side)).then(|| unit(&v))
    };
    let frame = |n: &Vec3| {
        let level = !(n[2].abs() < LEVEL_Z);
        let t = if level {
            given(n).unwrap_or_else(|| {
                let s = level_sides(&points, &tris, n);
                if n[2] >= 0.0 { s } else { scale(&s, -1.0) }
            })
        } else {
            unit(&cross(&[0.0, 0.0, 1.0], n))
        };
        let up = cross(n, &t);
        let ([t0, t1], [u0, u1], [n0, n1]) = (extent(&points, &t), extent(&points, &up), extent(&points, n));
        let center = add(&add(&scale(&t, (t0 + t1) / 2.0), &scale(&up, (u0 + u1) / 2.0)), &scale(n, (n0 + n1) / 2.0));
        // No -0 in what is stored.
        let tidy = |v: &Vec3| v.map(|x| x + 0.0);
        LeafFrame { center, n: tidy(n), t: tidy(&t), up: tidy(&up), width: t1 - t0, height: u1 - u0, thick: n1 - n0, level }
    };
    let f = frame(&main);
    Ok(match front {
        Some(p) if dot(&sub(p, &f.center), &f.n) < 0.0 => frame(&scale(&main, -1.0)),
        _ => f,
    })
}

/// A leaf whose facing has a z of this or more lies level: a hatch.
const LEVEL_Z: f64 = 0.9;

/// The direction or its opposite, whichever has its largest number above 0.
fn folded(v: Vec3) -> Vec3 {
    let k = (1..3).fold(0, |k, i| if v[i].abs() > v[k].abs() { i } else { k });
    if v[k] < 0.0 { scale(&v, -1.0) } else { v }
}

/// The facing with the most area, either way round, and its triangles.
fn main_facing(faces: &Mesh) -> Result<(Vec3, Vec<Tri>), SohError> {
    struct Group {
        rep: Vec3,
        sum: Vec3,
        area: f64,
        tris: Vec<Tri>,
    }
    let same = same_facing_cos();
    let mut groups: Vec<Group> = vec![];
    for t in mesh_tris(faces) {
        let c = cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]));
        let a2 = length(&c);
        if !(a2 > 0.0) || !a2.is_finite() {
            continue;
        }
        let u = folded(scale(&c, 1.0 / a2));
        match groups.iter_mut().find(|g| dot(&g.rep, &u).abs() >= same) {
            Some(g) => {
                g.sum = add(&g.sum, &scale(&u, js_sign(dot(&g.rep, &u)) * a2));
                g.area += a2;
                g.tris.push(t);
            }
            None => groups.push(Group { rep: u, sum: scale(&u, a2), area: a2, tris: vec![t] }),
        }
    }
    let best = groups.into_iter().reduce(|a, b| if b.area > a.area { b } else { a });
    let best = best.ok_or_else(|| SohError::new("can't read the door leaf: it has no faces with any area"))?;
    Ok((folded(unit(&best.sum)), best.tris))
}

/// A level leaf's long side: of the smallest rectangle round it with a side along one of its edges.
fn level_sides(points: &[Vec3], tris: &[Tri], n: &Vec3) -> Vec3 {
    let mut best: Option<(Vec3, f64)> = None;
    for (tri, i) in tris.iter().flat_map(|t| [(t, 0), (t, 1), (t, 2)]) {
        let e = sub(&tri[(i + 1) % 3], &tri[i]);
        let in_plane = sub(&e, &scale(n, dot(&e, n)));
        let len = length(&in_plane);
        if !(len > 0.0) {
            continue;
        }
        let a = scale(&in_plane, 1.0 / len);
        let b = cross(n, &a);
        let ([a0, a1], [b0, b1]) = (extent(points, &a), extent(points, &b));
        let area = (a1 - a0) * (b1 - b0);
        if best.is_none_or(|x| area < x.1 - 1e-12) {
            best = Some((if a1 - a0 >= b1 - b0 { a } else { b }, area));
        }
    }
    folded(best.map_or([1.0, 0.0, 0.0], |x| x.0))
}
