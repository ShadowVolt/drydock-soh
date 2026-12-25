// SPDX-License-Identifier: MIT
//! The shape of something that moves, asked how far another surface goes into it: what the landing gear checks (diagnostics_gear.rs) tell a
//! leg that fills its bay from one that cuts through the hull by.
//!
//! The game shows the stored states and nothing between them, so each state is asked by itself and no swept shape is needed. Two triangles
//! that cross say little: a leg modeled to the size of its bay crosses the bay's walls by a hair all the way round. So a crossing counts only
//! where the other surface lies deeper in the shape than its slack, an eighth of a bar's thickness and at most 3 in. The inside is asked by
//! the winding number, as parts often lack the faces nobody sees.

use crate::checks::diagnostics_door_motion::{bounds_of, meet, pieces};
use crate::geometry::rasterise::{each_tri, Tri};
use crate::geometry::walls::{point_tri_distance, segment_tri_hit, SegmentTriRule};
use crate::interior::winding::Winding;
use crate::mesh::Mesh;
use crate::model::index::{Box3, BoxTree};
use crate::planned::Makers;
use crate::vec3::{add, add_scaled, cross, distance, dot, length, lerp, mid, scale, sub, Bounds, Vec3};
use std::ops::Range;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The most that something may lie in a solid and still count as touching it: 3 in.
const SLACK_MAX_FT: f64 = 0.25;
/// Of a shape's volume over its surface, how much is slack: an eighth of a square or round bar's thickness, a quarter of a plate's.
const SLACK_SHARE: f64 = 0.5;
/// A shape whose faces' areas along their normals add up to more than this share of its surface is a sheet: the sum is 0 for a closed one,
/// and small for a long one that lacks an end.
const OPEN_SHARE: f64 = 0.2;
/// A shape with less volume than this over its surface (ft) is a sheet with two sides.
const THIN_FT: f64 = 0.002;
/// A sheet has no thickness: it goes through a face where it reaches this far past it on both sides, along a line at least as long.
const SHEET_FT: f64 = 0.25;
/// The longest crossings of one face looked at from both sides.
const LINES: usize = 8;

/// One shape: a piece of gear in one state.
pub(crate) struct Body {
    pub tris: Vec<Tri>,
    pub all: Bounds,
    tree: BoxTree,
    turns: Winding,
    /// None for a sheet.
    slack: Option<f64>,
}

fn grown(p: &Vec3, by: f64) -> Box3 {
    Box3::around(&Bounds { min: p.map(|x| x - by), max: p.map(|x| x + by) })
}

/// Where a point of one triangle is on another with the same corners, moved.
pub(crate) fn carried(q: &Vec3, from: &Tri, to: &Tri) -> Vec3 {
    let [_, v, w] = weights(q, from);
    add(&to[0], &add(&scale(&sub(&to[1], &to[0]), v), &scale(&sub(&to[2], &to[0]), w)))
}

/// The weights of a triangle's corners at a point of its plane; the first corner alone for one without area.
fn weights(q: &Vec3, t: &Tri) -> [f64; 3] {
    let (a, b, p) = (sub(&t[1], &t[0]), sub(&t[2], &t[0]), sub(q, &t[0]));
    let (aa, ab, bb, pa, pb) = (dot(&a, &a), dot(&a, &b), dot(&b, &b), dot(&p, &a), dot(&p, &b));
    let det = aa * bb - ab * ab;
    if !(det > 0.0) {
        return [1.0, 0.0, 0.0];
    }
    let (v, w) = ((bb * pa - ab * pb) / det, (aa * pb - ab * pa) / det);
    [1.0 - v - w, v, w]
}

impl Body {
    /// None without a triangle.
    pub fn new(tris: Vec<Tri>) -> Option<Body> {
        if tris.is_empty() {
            return None;
        }
        let all = bounds_of(tris.iter().flatten());
        let c = mid(&all.min, &all.max);
        let (mut volume, mut area, mut along) = (0.0, 0.0, [0.0; 3]);
        for t in &tris {
            let n = scale(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0])), 0.5);
            volume += dot(&sub(&t[0], &c), &n) / 3.0;
            area += length(&n);
            along = add(&along, &n);
        }
        let deep = volume.abs() / area;
        let solid = length(&along) <= OPEN_SHARE * area && deep > THIN_FT;
        let tree = BoxTree::new(tris.iter().enumerate().map(|(i, t)| (Box3::around(&bounds_of(t)), i as u32)).collect());
        Some(Body { all, tree, turns: Winding::new(tris.clone()), slack: solid.then_some((deep * SLACK_SHARE).min(SLACK_MAX_FT)), tris })
    }

    /// Each loose piece of a mesh.
    pub fn of_mesh(m: &Mesh) -> Vec<Body> {
        pieces(m).iter().filter_map(|p| Body::new(p.iter().flat_map(|f| each_tri((m, *f))).collect())).collect()
    }

    /// A run of a mesh's faces.
    pub fn of_faces(m: &Mesh, faces: Range<u32>) -> Option<Body> {
        Body::new(faces.flat_map(|f| each_tri((m, f))).collect())
    }

    /// Whether the shape's surface is within `by` of a point.
    fn beside(&self, q: &Vec3, by: f64) -> bool {
        let mut found = vec![];
        self.tree.meeting(&grown(q, by), &mut found);
        found.iter().any(|i| {
            let [a, b, c] = &self.tris[*i as usize];
            point_tri_distance(q, a, b, c) <= by
        })
    }

    fn holds(&self, q: &Vec3) -> bool {
        self.slack.is_some() && (0..3).all(|k| q[k] >= self.all.min[k] && q[k] <= self.all.max[k]) && self.turns.at(q).abs() > 0.5
    }

    /// Whether a point is in the shape or within `by` of it.
    pub fn near(&self, q: &Vec3, by: f64) -> bool {
        (0..3).all(|k| q[k] >= self.all.min[k] - by && q[k] <= self.all.max[k] + by) && (self.beside(q, by) || self.holds(q))
    }

    /// A place where triangle `t` goes into the shape by more than its slack, or through a sheet, and that `spared` doesn't let pass; None
    /// where they are apart or only touch.
    pub fn cut_by(&self, t: &Tri, spared: &mut dyn FnMut(&Vec3) -> bool) -> Option<Vec3> {
        let box_ = bounds_of(t);
        if !meet(&box_, &self.all) {
            return None;
        }
        // Where it crosses each triangle of the shape: a line, by its two ends.
        let mut near = vec![];
        self.tree.meeting(&Box3::around(&box_), &mut near);
        let mut lines: Vec<(Vec3, Vec3, u32)> = vec![];
        for i in near {
            let own = &self.tris[i as usize];
            let mut ends: Vec<Vec3> = vec![];
            for (a, b) in [(t, own), (own, t)] {
                for k in 0..3 {
                    let (p, q) = (&a[k], &a[(k + 1) % 3]);
                    ends.extend(segment_tri_hit(p, q, b, Some(SegmentTriRule::Closed)).map(|s| lerp(p, q, s)));
                }
            }
            let Some(first) = ends.first().copied() else { continue };
            let last = ends.iter().copied().max_by(|p, q| distance(p, &first).total_cmp(&distance(q, &first))).unwrap_or(first);
            lines.push((first, last, i));
        }
        lines.sort_by(|a, b| distance(&b.0, &b.1).total_cmp(&distance(&a.0, &a.1)).then(a.2.cmp(&b.2)));
        let n = cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]));
        let l = length(&n);
        if !(l > 0.0) {
            return None;
        }
        let n = scale(&n, 1.0 / l);
        let Some(slack) = self.slack else {
            let through = |(a, b, i): &&(Vec3, Vec3, u32)| {
                let past = self.tris[*i as usize].map(|q| dot(&sub(&q, &t[0]), &n));
                let (lo, hi) = past.iter().fold((0.0_f64, 0.0_f64), |(lo, hi), x| (lo.min(*x), hi.max(*x)));
                distance(a, b) > SHEET_FT && hi.min(-lo) > SHEET_FT
            };
            return lines.iter().filter(through).map(|(a, b, _)| mid(a, b)).find(|q| !spared(q));
        };
        // Places of the triangle that are likely the deepest: its corners and its middle, the middle of the crossings, and off the longest of
        // them to both sides.
        let mut places: Vec<Vec3> = vec![];
        if !lines.is_empty() {
            let sum = lines.iter().fold([0.0; 3], |s, (a, b, _)| add(&s, &add(a, b)));
            places.push(scale(&sum, 0.5 / lines.len() as f64));
        }
        places.push(scale(&add(&t[0], &add(&t[1], &t[2])), 1.0 / 3.0));
        places.extend(t);
        for (a, b, _) in lines.iter().take(LINES) {
            let way = cross(&n, &sub(b, a));
            let l = length(&way);
            if l > 1e-6 {
                places.extend([2.0, -2.0, 3.0, -3.0].map(|k| add_scaled(&mid(a, b), &way, k * slack / l)));
            }
        }
        let on = |q: &Vec3| weights(q, t).iter().all(|w| *w >= -1e-6);
        places.into_iter().find(|q| on(q) && self.holds(q) && !self.beside(q, slack) && !spared(q))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::build::box_faces;

    fn bar() -> Body {
        // 1 by 1 by 8 ft: 1/8 ft of slack, less a little for its ends.
        Body::of_mesh(&box_faces(&[0.0; 3], &[1.0, 1.0, 8.0])).remove(0)
    }

    /// A wall square to x, much larger than the bar.
    fn wall(x: f64) -> Tri {
        [[x, -40.0, -40.0], [x, 80.0, -40.0], [x, -40.0, 80.0]]
    }

    #[test]
    fn a_bar_fills_its_bay_until_a_wall_is_an_eighth_into_it() {
        let hit = |x: f64| bar().cut_by(&wall(x), &mut |_| false).is_some();
        assert_eq!([-0.1, 0.0, 0.05, 0.1, 0.2, 0.5, 0.95, 1.0].map(hit), [false, false, false, false, true, true, false, false]);
        assert!(bar().cut_by(&wall(0.5), &mut |_| true).is_none());
    }

    #[test]
    fn a_sheet_goes_through_a_wall_when_it_is_past_it_on_both_sides() {
        let sheet = Body::new(vec![[[0.0; 3], [2.0, 0.0, 0.0], [0.0, 0.0, 2.0]]]).unwrap();
        let hit = |x: f64| sheet.cut_by(&wall(x), &mut |_| false).is_some();
        assert_eq!([0.1, 1.0, 1.9].map(hit), [false, true, false]);
    }

    #[test]
    fn a_place_goes_along_with_its_triangle() {
        let (a, b) = ([[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], [[5.0, 0.0, 0.0], [5.0, 0.0, 1.0], [5.0, 1.0, 0.0]]);
        let q = carried(&[0.25, 0.5, 0.0], &a, &b);
        assert!(distance(&q, &[5.0, 0.5, 0.25]) < 1e-12);
    }
}
