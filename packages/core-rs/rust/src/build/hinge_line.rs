// SPDX-License-Identifier: MIT
//! The line something turns about, found on a shape: along an edge, through two points, or through the middle of a round loop. For
//! whatever turns: landing gear, turrets, doors. It knows no part type.

use crate::build::hull::elements::{resolve_points, topology, MeshElements};
use crate::build::hull::select::{edge_resolver, resolve_faces};
use crate::build::hull::welded_view::welded_view;
use crate::format::errors::SohError;
use crate::mesh::Mesh;
use crate::planned::Makers;
use crate::vec3::{add_scaled, cross, distance, dot, mid, newell, scale, sub, unit_div_over, length, Vec3};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct HingeLine {
    /// On the shape: the middle of the edge or of the loop.
    pub at: Vec3,
    /// Of length 1, its largest number over 0, so that one line always has one direction.
    pub axis: Vec3,
}

/// Points this far off a line, for its length, are still on it.
const STRAIGHT: f64 = 1e-3;
/// A loop is round when its points are this near one circle, for its radius: that of a file with few digits, or a rim somebody touched up.
const ROUND: f64 = 0.02;
/// The corners of a rectangle lie on a circle too, so a round loop has more.
const LEAST_ROUND: usize = 5;

/// The line that elements of a mesh name: along edges that lie in one line, through two points, or through the middle of a round loop of
/// edges, square to it. Faces name what is round them: a round cap its rim, the side of a cylinder both of its rims. `what` begins a
/// refusal, which comes where they name no line.
pub fn hinge_line(mesh: &Arc<Mesh>, on: &MeshElements, what: &str) -> Result<HingeLine, SohError> {
    let m = &welded_view(mesh).m;
    let pos = |i: u32| m.pos[i as usize];
    let edges: Vec<[u32; 2]> = match on {
        MeshElements::Points { .. } => {
            let at: Vec<Vec3> = resolve_points(m, mesh, on, what)?.into_iter().map(pos).collect();
            return straight(&at).ok_or_else(|| SohError::new(format!("{what}: select two points, or an edge, or the edges of a round end")));
        }
        MeshElements::Edges { edges } => {
            let r = edge_resolver(m, None);
            edges.iter().map(|e| r.edge(e, what)).collect::<Result<_, _>>()?
        }
        MeshElements::FaceSelector(s) => {
            let picked = resolve_faces(m, mesh, s, what)?;
            // The sides that one triangle alone of those picked has.
            let mut sides: BTreeMap<[u32; 2], u32> = BTreeMap::new();
            for t in m.tris.iter().filter(|t| picked.has(&t.face)) {
                (0..3).map(|k| (t.v[k], t.v[(k + 1) % 3])).for_each(|(a, b)| *sides.entry([a.min(b), a.max(b)]).or_default() += 1);
            }
            sides.into_iter().filter(|(_, n)| *n == 1).map(|(e, _)| e).collect()
        }
    };
    let ends: Vec<Vec3> = edges.iter().flatten().map(|i| pos(*i)).collect();
    if let Some(line) = straight(&ends) {
        return Ok(line);
    }
    let none = || SohError::new(format!("{what}: these edges are neither in one line nor a round loop: select one edge, two points, or all the edges of a round end"));
    let rims = loops_of(&edges).ok_or_else(none)?.iter().map(|l| rim(&l.iter().map(|i| pos(*i)).collect::<Vec<_>>())).collect::<Option<Vec<_>>>().ok_or_else(none)?;
    let Some((first, radius)) = rims.first().copied() else { return Err(none()) };
    // Several rims, as those of a cylinder, are round one line.
    let one_line = |(l, r): &(HingeLine, f64)| dot(&l.axis, &first.axis).abs() > 1.0 - ROUND * ROUND && off(&l.at, &first) <= ROUND * r.max(radius);
    if !rims.iter().all(one_line) {
        return Err(none());
    }
    let sum = rims.iter().fold([0.0; 3], |s, (l, _)| add_scaled(&s, &l.at, 1.0));
    Ok(HingeLine { at: scale(&sum, 1.0 / rims.len() as f64), axis: first.axis })
}

/// The line along the longest edge of a mesh, no hidden line inside a face; None for one without an edge.
pub fn longest_edge(mesh: &Arc<Mesh>) -> Option<HingeLine> {
    let t = topology(mesh);
    let ends = |e: &[u32; 2]| e.map(|i| t.points[i as usize]);
    let mut best: Option<([Vec3; 2], f64)> = None;
    for e in t.edges.iter().map(ends) {
        let long = distance(&e[0], &e[1]);
        if best.is_none_or(|b| long > b.1) {
            best = Some((e, long));
        }
    }
    straight(&best?.0)
}

/// How far a point is off a line.
fn off(p: &Vec3, l: &HingeLine) -> f64 {
    length(&cross(&sub(p, &l.at), &l.axis))
}

fn line(at: Vec3, way: &Vec3) -> Option<HingeLine> {
    let axis = unit_div_over(way, length(way), 1e-9)?;
    let most = axis.into_iter().fold(0.0, |m: f64, x| if x.abs() > m.abs() { x } else { m });
    // 0 - x, so that no 0 becomes -0.
    Some(HingeLine { at, axis: if most < 0.0 { axis.map(|x| 0.0 - x) } else { axis } })
}

/// The line these points are all on, its place in their middle; None when they aren't on one.
fn straight(points: &[Vec3]) -> Option<HingeLine> {
    let farthest = |from: &Vec3| points.iter().copied().fold(*from, |f, p| if distance(&p, from) > distance(&f, from) { p } else { f });
    let a = farthest(points.first()?);
    let b = farthest(&a);
    let l = line(mid(&a, &b), &sub(&b, &a))?;
    points.iter().all(|p| off(p, &l) <= STRAIGHT * distance(&a, &b)).then_some(l)
}

/// Edges as closed loops of points; None when some end is loose or a point has more than two.
fn loops_of(edges: &[[u32; 2]]) -> Option<Vec<Vec<u32>>> {
    let mut at: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for [a, b] in edges {
        for (p, q) in [(a, b), (b, a)] {
            let l = at.entry(*p).or_default();
            if !l.contains(q) {
                l.push(*q);
            }
        }
    }
    if at.values().any(|l| l.len() != 2) {
        return None;
    }
    let mut out = vec![];
    while let Some((&start, _)) = at.first_key_value() {
        let mut round = vec![];
        let mut p = start;
        while let Some(next) = at.remove(&p) {
            round.push(p);
            p = if at.contains_key(&next[0]) { next[0] } else { next[1] };
        }
        out.push(round);
    }
    Some(out)
}

/// The line through the middle of a round loop, square to it, and its radius. The middle is that of the circle, not of the points, which
/// may stand closer on one side.
fn rim(p: &[Vec3]) -> Option<(HingeLine, f64)> {
    if p.len() < LEAST_ROUND {
        return None;
    }
    let (a, b, c) = (p[0], p[p.len() / 3], p[p.len() * 2 / 3]);
    let (u, v) = (sub(&b, &a), sub(&c, &a));
    let n = cross(&u, &v);
    let nn = dot(&n, &n);
    if nn <= 0.0 {
        return None;
    }
    let to = scale(&add_scaled(&scale(&cross(&v, &n), dot(&u, &u)), &cross(&n, &u), dot(&v, &v)), 0.5 / nn);
    let r = length(&to);
    let l = line(add_scaled(&a, &to, 1.0), &newell(p))?;
    let on = |q: &Vec3| {
        let d = sub(q, &l.at);
        (length(&d) - r).abs() <= ROUND * r && dot(&d, &l.axis).abs() <= ROUND * r
    };
    (r.is_finite() && p.iter().all(on)).then_some((l, r))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::select::FaceSelector;
    use crate::format::build::box_faces;
    use crate::mesh::MeshBuilder;

    /// The side of a cylinder round (2, 3) from z = 0 to 5, its points closer on one side.
    fn tube() -> Arc<Mesh> {
        let turns = [0.0, 20.0, 40.0, 60.0, 90.0, 130.0, 180.0, 230.0, 280.0, 320.0_f64];
        let at = |k: usize, z: f64| {
            let a = turns[k % turns.len()].to_radians();
            [2.0 + 0.5 * crate::js::jsmath::cos(a), 3.0 + 0.5 * crate::js::jsmath::sin(a), z]
        };
        let mut b = MeshBuilder::new(20, 20);
        for k in 0..turns.len() {
            for t in [[at(k, 0.0), at(k + 1, 5.0), at(k + 1, 0.0)], [at(k, 0.0), at(k, 5.0), at(k + 1, 5.0)]] {
                t.into_iter().for_each(|p| b.corner(p, [0.0, 0.0, 1.0], [0.0; 2], &[0]));
                b.face(1, &[0], &[], None);
            }
        }
        b.finish(None)
    }

    #[test]
    fn a_line_is_found_along_an_edge_through_points_and_through_a_round_side() {
        let cube = box_faces(&[0.0; 3], &[1.0, 2.0, 6.0]);
        let long = longest_edge(&cube).unwrap();
        assert!(long.axis == [0.0, 0.0, 1.0] && long.at[2] == 3.0);
        let two = MeshElements::Points { points: vec![[0.0, 2.0, 0.0], [0.0; 3]] };
        assert_eq!(hinge_line(&cube, &two, "no").unwrap(), HingeLine { at: [0.0, 1.0, 0.0], axis: [0.0, 1.0, 0.0] });
        // The corners of a rectangle are on a circle, and aren't round.
        assert!(hinge_line(&cube, &MeshElements::FaceSelector(FaceSelector::Faces { faces: vec![0] }), "no").is_err());
        let l = hinge_line(&tube(), &MeshElements::FaceSelector(FaceSelector::Faces { faces: (0..20).collect() }), "no").unwrap();
        assert!(distance(&l.at, &[2.0, 3.0, 2.5]) < 1e-9 && distance(&l.axis, &[0.0, 0.0, 1.0]) < 1e-9);
    }
}
