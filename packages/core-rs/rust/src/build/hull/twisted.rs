// SPDX-License-Identifier: MIT
//! A twisted face between two edges in space, as a solid: the shape 'twisted', to build with and to cut with. The face is ruled, straight from a place on one edge to the same share of the other,
//! as between a wing's root and its turned tip.
//!
//! The solid is the face moved straight back by the depth, so its back is the same face again and its sides are flat. That holds a
//! volume as long as the whole face looks the one way more or less, along its middle normal: a face that turns past that is refused.
//!
//! How fine it is made: a strip for each 7.5 degrees it turns, as a body's curves have (build/body/skin.rs), and as many more as keep it
//! within a hundredth of a foot of the true face. A flat one is one strip. Its normals run on over the strips, and the solid's edges are sharp.

use crate::build::hull::kernel::plane_axes;
use crate::build::hull::rim::is_simple_polygon;
use crate::build::shapes::{faces_from_polygons, MIN_EDGE_FT};
use crate::format::errors::SohError;
use crate::geometry::normals::{smooth_normals, SmoothNormalsOpts};
use crate::js::jsmath::atan2;
use crate::js::jsnum::{js_max, js_min, to_js_string};
use crate::mesh::Mesh;
use crate::vec3::{add, clamp, cross, distance, dot, length, lerp_weighted, newell, same_point, scale, sub, Vec3};
use std::sync::Arc;

const WHAT: &str = "can't make a twisted face";
/// How far the strips may be off the true face, in feet.
const OFF_FT: f64 = 0.01;
/// How far the face turns over one strip at most, in radians: 7.5 degrees.
const TURN: f64 = std::f64::consts::PI / 24.0;
/// The most strips each way, between two points of an edge.
const MOST_STEPS: f64 = 64.0;
/// The most points an edge may have.
const MOST_POINTS: usize = 64;
const CROSSED: &str = "the face would run through itself; give one edge's ends the other way round";

/// What a twisted solid is made from.
#[derive(Clone, Debug)]
pub struct Twisted {
    /// Each from its first end to its second. `a[0]` is joined to `b[0]`, `a[1]` to `b[1]`.
    pub a: [Vec3; 2],
    pub b: [Vec3; 2],
    /// Feet from the face to the solid's back, along the face's middle normal: (a[1] - a[0]) × (b[0] - a[0]) points out of the front, and the solid lies behind it. Below 0 it lies in front.
    pub depth: f64,
    /// Strips each way the face is made of, 1 to 64; None: as many as keep it within 0.01 ft of the true one.
    pub steps: Option<f64>,
}

/// The closed solid. An edge may have no length (a corner), not both. Refused: ends that cross, so that the face runs through itself ("give one edge's ends the other way round"), a face with no area, a
/// depth under MIN_EDGE_FT.
pub fn twisted(o: &Twisted) -> Result<Arc<Mesh>, SohError> {
    ruled(&o.a, &o.b, o.depth, o.steps)
}

fn refused<T>(why: &str) -> Result<T, SohError> {
    Err(SohError::new(format!("{WHAT}: {why}")))
}

/// The same between two edges of several points, 2 to 64 and as many on each: a point is joined to the other edge's point of the same
/// number. `steps` are then the strips from point to point.
pub fn ruled(a: &[Vec3], b: &[Vec3], depth: f64, steps: Option<f64>) -> Result<Arc<Mesh>, SohError> {
    if a.len() != b.len() || !(2..=MOST_POINTS).contains(&a.len()) {
        return refused(&format!("both edges need the same number of points, 2 to {MOST_POINTS}; got {} and {}", a.len(), b.len()));
    }
    if !a.iter().chain(b).flatten().all(|x| x.is_finite()) {
        return refused("each end must be three finite numbers");
    }
    if !(depth.is_finite() && depth.abs() >= MIN_EDGE_FT) {
        return refused(&format!("the depth must be at least {} ft, above 0 for behind the face or below 0 for in front of it, got {}", to_js_string(MIN_EDGE_FT), to_js_string(depth)));
    }
    if let Some(s) = steps.filter(|s| !(s.trunc() == *s && (1.0..=MOST_STEPS).contains(s))) {
        return refused(&format!("steps must be a whole number from 1 to {}, got {}", to_js_string(MOST_STEPS), to_js_string(s)));
    }
    let (a, mut b) = (whole(a), whole(b));
    // Ends that lie together are one corner.
    for (p, q) in a.iter().zip(&mut b) {
        if distance(p, q) < MIN_EDGE_FT {
            *q = *p;
        }
    }
    let turned: Vec<Vec3> = b.iter().rev().copied().collect();
    let other_way = || middle_normal(&a, &turned).is_ok() && !turns_over(&a, &turned);
    let normal = match middle_normal(&a, &b) {
        Ok(n) if !(turns_over(&a, &b) && other_way()) => n,
        said => return refused(if other_way() { CROSSED } else { said.err().unwrap_or(CROSSED) }),
    };

    let spans: Vec<Span> = spans_of(&a, &b).collect();
    let (across, along) = strips(&spans, steps);
    // The face's points, a row for each line from edge to edge.
    let mut rows: Vec<Vec<Vec3>> = vec![];
    let mut row = |p: &Vec3, q: &Vec3| rows.push((0..=across).map(|j| between(p, q, j as f64 / across as f64)).collect());
    for (s, m) in spans.iter().zip(&along) {
        for i in 0..*m {
            let f = i as f64 / *m as f64;
            row(&between(&s.a[0], &s.a[1], f), &between(&s.b[0], &s.b[1], f));
        }
    }
    row(&a[a.len() - 1], &b[b.len() - 1]);

    let last = rows.len() - 1;
    let (up, down) = (scale(&normal, js_max(0.0, -depth)), scale(&normal, js_min(0.0, -depth)));
    let front = |[i, j]: [usize; 2]| add(&rows[i][j], &up);
    let back = |[i, j]: [usize; 2]| add(&rows[i][j], &down);
    let mut polys: Vec<Vec<Vec3>> = vec![];
    // A strip that runs to a corner loses the side that has no length there.
    let mut put = |p: [Vec3; 4]| {
        let ring: Vec<Vec3> = (0..4).filter(|k| !same_point(&p[*k], &p[(k + 1) % 4])).map(|k| p[k]).collect();
        if ring.len() > 2 {
            polys.push(ring);
        }
    };
    for i in 0..last {
        for j in 0..across {
            let c = [[i, j], [i + 1, j], [i + 1, j + 1], [i, j + 1]];
            put(c.map(front));
            put([c[0], c[3], c[2], c[1]].map(back));
        }
    }
    // Round the face, counter-clockwise from its front.
    let round = (0..last).map(|i| [i, 0]).chain((0..across).map(|j| [last, j])).chain((1..=last).rev().map(|i| [i, across])).chain((1..=across).rev().map(|j| [0, j]));
    let round: Vec<[usize; 2]> = round.collect();
    let mut sharp: Vec<[Vec3; 2]> = vec![];
    for (k, p) in round.iter().enumerate() {
        let q = round[(k + 1) % round.len()];
        let side = [back(*p), back(q), front(q), front(*p)];
        sharp.extend([[side[0], side[1]], [side[2], side[3]]].into_iter().filter(|[p, q]| !same_point(p, q)));
        put(side);
    }
    let faces = faces_from_polygons(&polys, Some(WHAT))?;
    smooth_normals(&faces, &SmoothNormalsOpts { sharp_edges: Some(sharp), ..SmoothNormalsOpts::default() })
}

/// An edge as it is used: one of no length is one place.
fn whole(edge: &[Vec3]) -> Vec<Vec3> {
    let none = edge.iter().all(|p| distance(p, &edge[0]) < MIN_EDGE_FT);
    edge.iter().map(|p| if none { edge[0] } else { *p }).collect()
}

/// The point a share of the way from `p` to `q`, exactly the one at either end, and where the two are the same.
fn between(p: &Vec3, q: &Vec3, f: f64) -> Vec3 {
    if same_point(p, q) { *p } else { lerp_weighted(p, q, f) }
}

/// The normal of the face as a whole, out of its front, when the solid behind it is sound: no part of the face looks away from it, and seen along it the outline doesn't cross itself. Else why not.
fn middle_normal(a: &[Vec3], b: &[Vec3]) -> Result<Vec3, &'static str> {
    let ring: Vec<Vec3> = a.iter().chain(b.iter().rev()).copied().collect();
    // From its first point, so that a place far from the ship's middle keeps its digits.
    let n = newell(&ring.iter().map(|p| sub(p, &ring[0])).collect::<Vec<_>>());
    let l = length(&n);
    if !(l > MIN_EDGE_FT * MIN_EDGE_FT) {
        return Err("the face has no area; move its ends off one line");
    }
    let n = scale(&n, 1.0 / l);
    // Over a span the normal changes evenly along each edge and from edge to edge, so its corners tell for all of it.
    let looks_away = |s: Span| s.normals().iter().any(|c| dot(c, &n) < -1e-9 * l);
    let mut spans = spans_of(a, b);
    let [e1, e2] = plane_axes(&n);
    // With two ends on each edge the corners have told already.
    let crosses = || a.len() > 2 && !is_simple_polygon(&ring.iter().map(|p| sub(p, &ring[0])).map(|p| [dot(&p, &e1), dot(&p, &e2)]).collect::<Vec<_>>());
    if spans.any(looks_away) || crosses() {
        return Err("the face would fold over itself; make it of two faces, each between edges that are turned less from each other");
    }
    Ok(n)
}

/// Whether the face turns by more than a right angle between two points of the edges, as it does where the ends cross: seen from the
/// side such a face is a sliver whose outline is still sound.
fn turns_over(a: &[Vec3], b: &[Vec3]) -> bool {
    let over = |s: Span| {
        let n = s.normals();
        n.iter().any(|x| n.iter().any(|y| dot(x, y) < -1e-9 * length(x) * length(y)))
    };
    spans_of(a, b).any(over)
}

/// The face between two points of one edge and the two they are joined to on the other.
struct Span {
    a: [Vec3; 2],
    b: [Vec3; 2],
}

fn spans_of<'a>(a: &'a [Vec3], b: &'a [Vec3]) -> impl Iterator<Item = Span> + 'a {
    a.windows(2).zip(b.windows(2)).map(|(a, b)| Span { a: [a[0], a[1]], b: [b[0], b[1]] })
}

/// How many strips a span needs.
struct Need {
    /// Those along it times those across it, to be near enough to the true face.
    cells: f64,
    along: f64,
    across: f64,
    /// Its length along the edges over that across.
    shape: f64,
}

impl Span {
    /// The normal at its corners, as long as the face is stretched there: at a's first and second point, then b's.
    fn normals(&self) -> [Vec3; 4] {
        let (on_a, on_b) = (sub(&self.a[1], &self.a[0]), sub(&self.b[1], &self.b[0]));
        let (first, second) = (sub(&self.b[0], &self.a[0]), sub(&self.b[1], &self.a[1]));
        [cross(&on_a, &first), cross(&on_a, &second), cross(&on_b, &first), cross(&on_b, &second)]
    }

    fn need(&self) -> Need {
        let (on_a, on_b) = (sub(&self.a[1], &self.a[0]), sub(&self.b[1], &self.b[0]));
        let n = self.normals();
        // What the normals have of this along them is the same all over the face: a cell cut into two triangles is off by a quarter of
        // it over the normal's length, and over the number of cells.
        let twist = dot(&sub(&on_b, &on_a), &n[0]).abs();
        let mean = scale(&n.iter().fold([0.0; 3], |s, x| add(&s, x)), 0.25);
        let least = n.iter().chain([&mean]).fold(f64::INFINITY, |m, x| js_min(m, length(x)));
        let shape = (length(&on_a) + length(&on_b)) / (distance(&self.a[0], &self.b[0]) + distance(&self.a[1], &self.b[1]));
        // Flat to a millionth of a foot. One with a corner that has no normal is flat too.
        if !(least > 0.0 && twist / length(&mean) / 4.0 > 1e-6) {
            return Need { cells: 0.0, along: 1.0, across: 1.0, shape };
        }
        let turn = |i: usize, j: usize| atan2(length(&cross(&n[i], &n[j])), dot(&n[i], &n[j])) / TURN;
        Need { cells: twist / least / 4.0 / OFF_FT, along: js_max(turn(0, 1), turn(2, 3)), across: js_max(turn(0, 2), turn(1, 3)), shape }
    }
}

/// The strips from edge to edge, the same for every span, and those along each span.
fn strips(spans: &[Span], steps: Option<f64>) -> (usize, Vec<usize>) {
    if let Some(s) = steps {
        return (s as usize, vec![s as usize; spans.len()]);
    }
    let count = |x: f64| clamp(x.ceil(), 1.0, MOST_STEPS);
    let needs: Vec<Need> = spans.iter().map(Span::need).collect();
    // Cells about as wide as they are long.
    let across = needs.iter().fold(1.0, |m, x| js_max(m, count(js_max(x.across, if x.cells > 0.0 { (x.cells / x.shape).sqrt() } else { 1.0 }))));
    (across as usize, needs.iter().map(|x| count(js_max(x.along, x.cells / across)) as usize).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::boolean::{boolean_joined, BooleanMode, BooleanOptions};
    use crate::build::hull::kernel::{check_closed_solid, face_faults, signed_volume};
    use crate::build::shapes::box_;
    use crate::geometry::rasterise::{mesh_tris, tri_normal};
    use crate::js::jsmath::{cos, sin};

    fn ok(m: Result<Arc<Mesh>, SohError>) -> Arc<Mesh> {
        m.unwrap_or_else(|e| panic!("{}", e.message))
    }

    /// Closed, outward, and with no fault a cut would be refused for.
    fn sound(m: &Arc<Mesh>) {
        check_closed_solid("test", m, "the solid").unwrap_or_else(|e| panic!("{}", e.message));
        let f = face_faults(m);
        assert_eq!((f.open, f.t_junctions, f.degenerate, f.lit_behind, f.odd_edges), (0.0, 0.0, 0.0, 0.0, 0.0));
    }

    /// An edge 10 ft long about the middle, turned by `deg` from x toward y, at a height.
    fn edge(deg: f64, z: f64) -> [Vec3; 2] {
        let a = deg.to_radians();
        [-5.0, 5.0].map(|r| [r * cos(a), r * sin(a), z])
    }

    fn face(a: [Vec3; 2], b: [Vec3; 2], depth: f64, steps: Option<f64>) -> Result<Arc<Mesh>, SohError> {
        twisted(&Twisted { a, b, depth, steps })
    }

    #[test]
    fn between_two_parallel_edges_it_is_a_box() {
        for (depth, y) in [(3.0, [0.0, 3.0]), (-3.0, [-3.0, 0.0])] {
            // x × z points to -y: behind the face is +y.
            let m = ok(face(edge(0.0, 0.0), edge(0.0, 8.0), depth, None));
            sound(&m);
            assert_eq!(m.corners_len() / 3, 12);
            assert!((signed_volume(&m) - 240.0).abs() < 1e-9);
            let ys: Vec<f64> = m.shape.pos.view().iter().map(|p| p[1]).collect();
            assert!(ys.iter().all(|v| y.iter().any(|w| (v - w).abs() < 1e-9)), "{ys:?}");
        }
    }

    #[test]
    fn a_turned_edge_gives_a_face_within_a_hundredth_of_a_foot() {
        let (a, b) = (edge(0.0, 0.0), edge(30.0, 12.0));
        let m = ok(face(a, b, 2.0, None));
        sound(&m);
        let n = middle_normal(&a, &b).unwrap();
        // At a height the true face is one straight line, so each point's way off it is known.
        let off = |p: &Vec3| {
            let t = p[2] / 12.0;
            let (u, v) = (lerp_weighted(&a[0], &b[0], t), lerp_weighted(&a[1], &b[1], t));
            let d = sub(&v, &u);
            length(&cross(&sub(p, &u), &d)) / length(&d)
        };
        let mut seen = 0;
        for t in mesh_tris(&m).filter(|t| dot(&tri_normal(t), &n) > 0.5 && t.iter().all(|p| off(p) < 1e-9)) {
            seen += 1;
            for (i, j) in [(0, 1), (1, 2), (2, 0)] {
                assert!(off(&lerp_weighted(&t[i], &t[j], 0.5)) <= 0.0101);
            }
            assert!(off(&scale(&add(&add(&t[0], &t[1]), &t[2]), 1.0 / 3.0)) <= 0.0101);
        }
        assert!((100..2000).contains(&seen), "{seen}");
        // Each point is there once, however many faces meet in it: the sides and the back are the front's, moved.
        let (few, many) = (ok(face(a, b, 2.0, Some(1.0))), ok(face(a, b, 2.0, Some(8.0))));
        assert_eq!((few.corners_len() / 3, many.corners_len() / 3), (12, 4 * 64 + 4 * 16));
        sound(&few);
        sound(&many);
    }

    #[test]
    fn an_edge_may_be_a_corner() {
        let m = ok(face([[0.0; 3]; 2], [[0.0, 0.0, 6.0], [4.0, 0.0, 6.0]], 5.0, None));
        sound(&m);
        assert_eq!(m.corners_len() / 3, 8);
        assert!((signed_volume(&m) - 60.0).abs() < 1e-9);
        // Two edges that begin in one point.
        let m = ok(face([[0.0; 3], [4.0, 0.0, 0.0]], [[0.0; 3], [0.0, 0.0, 6.0]], 5.0, Some(3.0)));
        sound(&m);
        assert!((signed_volume(&m) - 60.0).abs() < 1e-9);
    }

    #[test]
    fn what_makes_no_solid_is_refused() {
        let why = |r: Result<Arc<Mesh>, SohError>| r.err().map(|e| e.message).unwrap_or_default();
        let (a, [p, q]) = (edge(0.0, 0.0), edge(10.0, 8.0));
        assert!(why(face(a, [q, p], 2.0, None)).ends_with("give one edge's ends the other way round"));
        assert!(why(face(a, [[7.0, 0.0, 0.0], [9.0, 0.0, 0.0]], 2.0, None)).contains("no area"));
        assert!(why(face([[1.0; 3]; 2], [[2.0; 3]; 2], 2.0, None)).contains("no area"));
        assert!(why(face(a, [p, q], 0.0, None)).contains("the depth must be at least 0.0001 ft"));
        assert!(why(face(a, [p, q], f64::NAN, None)).contains("depth"));
        assert!(why(face(a, [p, [f64::INFINITY, 0.0, 0.0]], 1.0, None)).contains("finite"));
        assert!(why(face(a, [p, q], 1.0, Some(65.0))).contains("steps must be a whole number from 1 to 64"));
        // One end pulled in past the line between its neighbors.
        assert!(why(face([[0.0; 3], [10.0, 0.0, 0.0]], [[0.0, 0.0, 10.0], [2.0, 0.0, 2.0]], 1.0, None)).contains("fold over itself"));
        assert!(why(ruled(&a, &[p], 1.0, None)).contains("the same number of points"));
    }

    #[test]
    fn edges_of_several_points_are_joined_point_to_point() {
        // A quarter of a ring's edge, and the same turned and smaller above it.
        let ring = |r: f64, z: f64, from: f64| -> Vec<Vec3> { (0..=6).map(|i| (from + 15.0 * f64::from(i)).to_radians()).map(|a| [r * cos(a), r * sin(a), z]).collect() };
        let (a, b) = (ring(10.0, 0.0, -45.0), ring(7.0, 9.0, -35.0));
        let m = ok(ruled(&a, &b, 1.5, None));
        sound(&m);
        let has = |p: &Vec3| m.shape.pos.view().iter().any(|q| distance(p, q) < 1e-9);
        assert!(a.iter().chain(&b).all(has));
    }

    #[test]
    fn it_takes_the_corner_off_a_box() {
        // Over the box's upper edge at x = 10, turned from end to end. The face looks into the box, and what is behind it goes.
        let block = ok(box_(&[-10.0, 0.0, 0.0], &[10.0, 30.0, 10.0]));
        let cutter = ok(face([[12.0, -2.0, 4.0], [4.0, -2.0, 12.0]], [[12.0, 32.0, 7.0], [7.0, 32.0, 13.0]], 8.0, None));
        sound(&cutter);
        let r = boolean_joined(&block, &cutter, BooleanMode::Difference, &BooleanOptions::default()).unwrap_or_else(|e| panic!("{}", e.message));
        check_closed_solid("test", &r.faces, "the box").unwrap_or_else(|e| panic!("{}", e.message));
        let left = signed_volume(&r.faces);
        assert!(left < 5999.0 && left > 5000.0, "{left}");
        // The corner is gone and the opposite one stands.
        let has = |p: Vec3| r.faces.shape.pos.view().iter().any(|q| distance(&p, q) < 1e-6);
        assert!(!has([10.0, 0.0, 10.0]) && has([-10.0, 0.0, 10.0]));
    }
}
