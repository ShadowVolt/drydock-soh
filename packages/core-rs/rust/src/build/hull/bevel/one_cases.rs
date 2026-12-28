// SPDX-License-Identifier: MIT
//! The plain shapes of the bevel's tests, and twenty corners with hard places.

use crate::build::hull::bevel::common::{BevelOptionsResult, DEG};
use crate::build::hull::bevel::one::{One, bevel_one};
use crate::build::hull::bevel::one::sound::Skin;
use crate::build::hull::bevel::{EdgeSelector, select_edges};
use crate::build::hull::kernel::{Corner, HullMesh, MeshTri, NEW_FACE, NO_GROUP, Poly, closest_on_tri, edge_uses, face_faults, faces_from_corners, mesh_faces, signed_volume, to_mesh};
use crate::build::hull::loft::{LoftCommon, LoftForm, LoftSection, SectionLoftSpec, section_loft};
use crate::build::hull::profiles::{ProfileSpec, ProfileSpecRoundedRect};
use crate::build::hull::select::EdgeRef;
use crate::build::hull::thin::faults_by_face;
use crate::build::hull::welded_view::welded_view;
use crate::companion::Axis;
use crate::format::errors::SohError;
use crate::given::OneOrFour;
use crate::geometry::normals::with_normals;
use crate::js::jsmath::{acos, cos, sin, tan};
use crate::mesh::{Mesh, MeshBuilder};
use crate::vec3::{Vec3, distance, dot, length, lerp, newell, sub, unit_recip};
use std::sync::Arc;
use std::time::Instant;

/// Flat faces, each counter-clockwise seen from outside.
pub(super) fn solid(faces: &[Vec<Vec3>]) -> Arc<Mesh> {
    let poly = |ps: &Vec<Vec3>| {
        let normal = unit_recip(&newell(ps));
        Poly { corners: ps.iter().map(|p| Corner { pos: *p, uv: [p[0] / 8.0, p[2] / 8.0], normal, extra: vec![0] }).collect(), attr: vec![0] }
    };
    faces_from_corners(&faces.iter().map(poly).collect::<Vec<_>>(), "test").unwrap()
}

/// The six faces of a block: bottom, top, then front, right, back and left.
pub(super) fn block([x, y, z]: Vec3, [a, b, c]: Vec3) -> Vec<Vec<Vec3>> {
    let ring = [[x, y], [a, y], [a, b], [x, b]];
    let at = |p: &[f64; 2], z: f64| [p[0], p[1], z];
    let mut out: Vec<Vec<Vec3>> = vec![ring.iter().rev().map(|p| at(p, z)).collect(), ring.iter().map(|p| at(p, c)).collect()];
    out.extend((0..4).map(|k| (ring[k], ring[(k + 1) % 4])).map(|(p, q)| vec![at(&p, z), at(&q, z), at(&q, c), at(&p, c)]));
    out
}

/// A pyramid over `base` (counter-clockwise from above, at z = 0).
pub(super) fn pyramid(apex: Vec3, base: &[Vec3]) -> Arc<Mesh> {
    let mut faces = vec![base.iter().rev().copied().collect::<Vec<_>>()];
    faces.extend((0..base.len()).map(|i| vec![base[i], base[(i + 1) % base.len()], apex]));
    solid(&faces)
}

/// An outline stood up, its corners counter-clockwise from above.
pub(super) fn prism(outline: &[[f64; 2]], low: f64, high: f64) -> Arc<Mesh> {
    let at = |p: &[f64; 2], z: f64| [p[0], p[1], z];
    let mut faces: Vec<Vec<Vec3>> = vec![outline.iter().rev().map(|p| at(p, low)).collect(), outline.iter().map(|p| at(p, high)).collect()];
    for (i, p) in outline.iter().enumerate() {
        let q = &outline[(i + 1) % outline.len()];
        faces.push(vec![at(p, low), at(q, low), at(q, high), at(p, high)]);
    }
    solid(&faces)
}

/// 10 by 8 by 4 ft with a corner cut out.
pub(super) fn l_block() -> Arc<Mesh> {
    prism(&[[0.0, 0.0], [10.0, 0.0], [10.0, 5.0], [6.0, 5.0], [6.0, 8.0], [0.0, 8.0]], 0.0, 4.0)
}

/// A box form with rounded corners along y, 24 by 12 ft and narrowing over 30 ft, of `n` sections.
pub(super) fn form(n: usize) -> Arc<Mesh> {
    let section = |i: usize| {
        let t = i as f64 / (n - 1) as f64;
        let rounded_rect = ProfileSpecRoundedRect { width: 24.0 * (1.0 - 0.6 * t * t), height: 12.0 * (1.0 - 0.5 * t * t), radius: OneOrFour::One(2.0), segments: Some(6.0) };
        LoftSection { profile: ProfileSpec::RoundedRect { rounded_rect }, at: 30.0 * t }
    };
    section_loft(&SectionLoftSpec { common: LoftCommon::default(), form: LoftForm::Axis { axis: Axis::Y, sections: (0..n).map(section).collect() } }).unwrap()
}

/// The corners of a rectangle from `lo` to `hi` at the height `z`, counter-clockwise from above.
fn ring(lo: [f64; 2], hi: [f64; 2], z: f64) -> [Vec3; 4] {
    [[lo[0], lo[1], z], [hi[0], lo[1], z], [hi[0], hi[1], z], [lo[0], hi[1], z]]
}

/// What lies between two rings of four at one height, as four faces.
pub(super) fn frame(outer: [Vec3; 4], inner: [Vec3; 4]) -> impl Iterator<Item = Vec<Vec3>> {
    (0..4).map(move |k| vec![outer[k], outer[(k + 1) % 4], inner[(k + 1) % 4], inner[k]])
}

/// The walls from one ring of four up to another, facing away from the middle of a ring counter-clockwise from above.
pub(super) fn walls(low: [Vec3; 4], high: [Vec3; 4]) -> impl Iterator<Item = Vec<Vec3>> {
    (0..4).map(move |k| vec![low[k], low[(k + 1) % 4], high[(k + 1) % 4], high[k]])
}

/// A plate of `size` with a window through it from `lo` to `hi`.
pub(super) fn windowed([x, y, z]: Vec3, lo: [f64; 2], hi: [f64; 2]) -> Arc<Mesh> {
    let (a, b) = (ring([0.0; 2], [x, y], 0.0), ring([0.0; 2], [x, y], z));
    let (c, d) = (ring(lo, hi, 0.0), ring(lo, hi, z));
    let mut faces: Vec<Vec<Vec3>> = frame(b, d).chain(walls(a, b)).collect();
    faces.extend(frame(a, c).map(|f| f.into_iter().rev().collect()));
    faces.extend(walls(c, d).map(|f| f.into_iter().rev().collect()));
    solid(&faces)
}

/// A block of this size with an upright from `lo` to `hi` that stands `up` ft high on it.
fn stood_on([x, y, z]: Vec3, lo: [f64; 2], hi: [f64; 2], up: f64) -> Arc<Mesh> {
    let (a, b) = (ring([0.0; 2], [x, y], 0.0), ring([0.0; 2], [x, y], z));
    let (c, d) = (ring(lo, hi, z), ring(lo, hi, z + up));
    let mut faces = vec![a.iter().rev().copied().collect(), d.to_vec()];
    faces.extend(walls(a, b).chain(frame(b, c)).chain(walls(c, d)));
    solid(&faces)
}

/// A deck 10 by 8 by 1 ft with a wall 1 by 4 ft standing 3 ft high in it.
fn wall_on_deck() -> Arc<Mesh> {
    stood_on([10.0, 8.0, 1.0], [4.0, 2.0], [5.0, 6.0], 3.0)
}

/// A cube of 4 ft less a cube of 2 ft at its far upper corner: three edges that turn inwards meet.
fn step_block() -> Arc<Mesh> {
    // The notched sides, each as its outline in the two other directions.
    let l = [[0.0, 0.0], [4.0, 0.0], [4.0, 2.0], [2.0, 2.0], [2.0, 4.0], [0.0, 4.0]];
    let mut faces: Vec<Vec<Vec3>> = vec![
        l.iter().map(|p| [p[0], p[1], 4.0]).collect(),
        l.iter().map(|p| [4.0, p[0], p[1]]).collect(),
        l.iter().map(|p| [p[1], 4.0, p[0]]).collect(),
    ];
    let whole = block([0.0; 3], [4.0; 3]);
    faces.extend([0, 2, 5].map(|i| whole[i].clone()));
    faces.push(vec![[2.0, 2.0, 2.0], [4.0, 2.0, 2.0], [4.0, 4.0, 2.0], [2.0, 4.0, 2.0]]);
    faces.push(vec![[2.0, 2.0, 2.0], [2.0, 4.0, 2.0], [2.0, 4.0, 4.0], [2.0, 2.0, 4.0]]);
    faces.push(vec![[2.0, 2.0, 2.0], [2.0, 2.0, 4.0], [4.0, 2.0, 4.0], [4.0, 2.0, 2.0]]);
    solid(&faces)
}

/// A block of 40 by 4 by 4 ft whose top has needles running to a point on its front edge, every other one a little askew.
fn needles() -> Arc<Mesh> {
    let tip = [20.0, 0.0, 4.0];
    let far: Vec<Vec3> = (0..5).map(|i| [19.8 + 0.1 * f64::from(i), 4.0, if i % 2 == 1 { 4.02 } else { 4.0 }]).collect();
    let (a, b, c, d) = ([0.0, 0.0, 4.0], [40.0, 0.0, 4.0], [40.0, 4.0, 4.0], [0.0, 4.0, 4.0]);
    let low = |p: Vec3| [p[0], p[1], 0.0];
    let mut faces = vec![vec![low(a), low(d), low(c), low(b)], vec![low(a), low(b), b, tip, a], vec![low(b), low(c), c, b], vec![low(d), low(a), a, d]];
    let mut back = vec![low(c), low(d), d];
    back.extend(far.iter().copied());
    back.push(c);
    faces.push(back);
    faces.push(vec![a, tip, far[0]]);
    faces.push(vec![a, far[0], d]);
    faces.extend(far.windows(2).map(|w| vec![tip, w[1], w[0]]));
    faces.push(vec![tip, b, far[4]]);
    faces.push(vec![b, c, far[4]]);
    solid(&faces)
}

/// Every edge that bends more than 30 degrees, of those inside `within`.
fn sharp(within: Option<[Vec3; 2]>) -> EdgeSelector {
    EdgeSelector::SharperThanDeg { sharper_than_deg: 30.0, within }
}

fn edges(list: &[[Vec3; 2]]) -> EdgeSelector {
    EdgeSelector::Edges { edges: list.iter().map(|[a, b]| EdgeRef::AB { a: *a, b: *b }).collect() }
}

/// Twenty corners as plain shapes, each with its name, the edges to bevel and the width.
pub(super) fn corners20() -> Vec<(&'static str, Arc<Mesh>, EdgeSelector, f64)> {
    let cube = || block([0.0; 3], [4.0; 3]);
    let square = [[-2.0, -2.0, 0.0], [2.0, -2.0, 0.0], [2.0, 2.0, 0.0], [-2.0, 2.0, 0.0]];
    let five = [[3.0, 0.0, 0.0], [1.0, 3.0, 0.0], [-2.0, 2.0, 0.0], [-2.5, -1.5, 0.0], [1.0, -2.5, 0.0]];
    let six = [[3.0, 0.0, 0.0], [1.5, 2.6, 0.0], [-1.5, 2.4, 0.0], [-3.0, 0.2, 0.0], [-1.4, -2.6, 0.0], [1.6, -2.4, 0.0]];
    let top = [0.0, 0.0, 4.0];
    let box_top = Some([[0.0, 0.0, 4.0], [4.0, 4.0, 4.0]]);
    let notch = prism(&[[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [7.0, 6.0], [5.5, 3.0], [3.0, 6.0], [0.0, 6.0]], 0.0, 3.0);
    // A sheet on the upper right edge of a block: that edge has three faces.
    let mut wing = cube();
    wing.push(vec![[4.0, 0.0, 4.0], [4.0, 4.0, 4.0], [7.0, 3.0, 5.0], [7.0, 1.0, 5.0]]);
    // A block whose upper front edge is in two.
    let mut half = cube();
    half[1] = vec![[0.0, 0.0, 4.0], [2.0, 0.0, 4.0], [4.0, 0.0, 4.0], [4.0, 4.0, 4.0], [0.0, 4.0, 4.0]];
    half[2] = vec![[0.0; 3], [4.0, 0.0, 0.0], [4.0, 0.0, 4.0], [2.0, 0.0, 4.0], [0.0, 0.0, 4.0]];
    vec![
        ("box_all", solid(&cube()), sharp(None), 0.25),
        ("box_one", solid(&cube()), edges(&[[[0.0, 0.0, 4.0], [4.0, 0.0, 4.0]]]), 0.25),
        ("box_top_rim", solid(&cube()), sharp(box_top), 0.25),
        ("pyramid4_all", pyramid(top, &square), sharp(None), 0.3),
        ("pyramid4_three", pyramid(top, &square), edges(&[[top, square[0]], [top, square[1]], [top, square[2]]]), 0.3),
        ("pyramid5", pyramid(top, &five), sharp(None), 0.3),
        ("pyramid6", pyramid(top, &six), sharp(None), 0.3),
        ("l_block", l_block(), sharp(None), 0.3),
        ("notch_slanted", notch, sharp(None), 0.25),
        ("wall_on_deck", wall_on_deck(), sharp(None), 0.2),
        ("step_block", step_block(), sharp(None), 0.3),
        ("plate_thin", solid(&block([0.0; 3], [4.0, 3.0, 0.1])), sharp(None), 0.25),
        // The two rims of the upper face are 1 ft apart.
        ("plate_both_rims", windowed([4.0, 4.0, 1.0], [1.0, 1.0], [3.0, 3.0]), sharp(Some([[0.0, 0.0, 1.0], [4.0, 4.0, 1.0]])), 0.6),
        ("open_box", solid(&[0, 2, 3, 4, 5].map(|i| cube()[i].clone())), sharp(None), 0.3),
        ("open_plate_corner", solid(&[0, 2, 5].map(|i| cube()[i].clone())), sharp(None), 0.3),
        ("wing_on_hull", solid(&wing), sharp(None), 0.3),
        // A window through a plate a quarter foot from its front edge.
        ("cut_beside_edge", windowed([8.0, 4.0, 1.0], [3.0, 0.25], [5.0, 1.5]), edges(&[[[0.0, 0.0, 1.0], [8.0, 0.0, 1.0]]]), 0.5),
        ("needles_beside_edge", needles(), sharp(Some([[0.0, 0.0, 4.0], [40.0, 0.0, 4.0]])), 0.5),
        ("loft_end", form(40), sharp(Some([[-20.0, 29.99, -20.0], [20.0, 30.01, 20.0]])), 0.5),
        ("half_an_edge", solid(&half), edges(&[[[0.0, 0.0, 4.0], [2.0, 0.0, 4.0]]]), 0.3),
    ]
}

#[test]
fn twenty_corners_are_sound_shapes() {
    let all = corners20();
    assert_eq!(all.len(), 20);
    let mut names: Vec<&str> = all.iter().map(|c| c.0).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), 20, "two share a name");
    for (name, m, sel, width) in &all {
        assert!(*width > 0.0, "{name}");
        // How many edges have one face, two, and three.
        let mut uses = [0usize; 4];
        for l in edge_uses(&welded_view(m).m).values() {
            uses[l.len().min(3)] += 1;
        }
        match *name {
            "open_box" | "open_plate_corner" => assert!(uses[1] > 0 && uses[3] == 0, "{name}: {uses:?}"),
            // The sheet's own three sides are its rim.
            "wing_on_hull" => assert_eq!((uses[1], uses[3]), (3, 1), "{name}: {uses:?}"),
            _ => {
                assert!(uses[1] == 0 && uses[3] == 0, "{name}: {uses:?}");
                assert!(signed_volume(m) > 0.0, "{name} is inside out");
            }
        }
        let f = face_faults(m);
        assert_eq!((f.t_junctions, f.degenerate), (0.0, 0.0), "{name}");
        let picked = select_edges(&to_mesh(m), sel, "test").map(|l| l.len()).unwrap_or(0);
        assert!(picked > 0, "{name}: no edge picked");
    }
}

/// Edges of a part beveled in the one way, or the words in which it is refused.
fn beveled(m: &Arc<Mesh>, sel: &EdgeSelector, o: &BevelOptionsResult) -> Result<One, String> {
    let h = to_mesh(m);
    let picked = select_edges(&h, sel, "test").map_err(|e| e.message)?;
    match bevel_one(m, &h, &picked, o, "test") {
        Ok(Some(x)) => Ok(x),
        Ok(None) => Err("nothing is made".into()),
        Err(e) => Err(SohError::from(e).message),
    }
}

pub(super) fn asked(width: f64, round: bool) -> BevelOptionsResult {
    BevelOptionsResult { width, segments: None, round, more: false }
}

/// The edges of a mesh with a triangle on one side alone, by their places.
fn rim(m: &HullMesh) -> Vec<[Vec3; 2]> {
    edge_uses(m).iter().filter(|(_, l)| l.len() == 1).map(|(k, _)| [k.0, k.1].map(|v| m.pos[v as usize])).collect()
}

/// What is wrong with a bevel made of `old`, None where it is sound: nothing folded, nothing open that wasn't, no light from behind.
/// `on_rim` tells of an open edge whether it may be there.
fn unsound(old: &Arc<Mesh>, new: &Arc<Mesh>, width: f64, on_rim: impl Fn(&[Vec3; 2]) -> bool) -> Option<String> {
    let (was, now) = (to_mesh(old), to_mesh(new));
    if let Some(p) = Skin::of(&was).fold(&now, 2.0 * width) {
        return Some(format!("folded at {p:?}"));
    }
    if let Some(e) = rim(&now).iter().find(|e| !on_rim(e)) {
        return Some(format!("open at {e:?}"));
    }
    let (f, was) = (faults_by_face(new), faults_by_face(old));
    // Solids that touch share the outline of where they do, in as many pieces as a bevel has cut it.
    let odd = if was.odd_edges > 0.0 { f64::INFINITY } else { 0.0 };
    let told = [("t-junctions", f.t_junctions, was.t_junctions), ("without area", f.degenerate, 0.0), ("odd edges", f.odd_edges, odd), ("lit from behind", f.lit_behind, was.lit_behind)];
    told.iter().find(|x| x.1 > x.2).map(|x| format!("{} {} at {:?}", x.1, x.0, f.points.first()))
}

/// Which open edges a shape of the twenty may have, before and after.
fn rim_of(name: &str) -> impl Fn(&[Vec3; 2]) -> bool + '_ {
    let off = |e: &[Vec3; 2], k: usize| e.iter().all(|p| (p[k] - 4.0).abs() < 1e-6);
    move |e| match name {
        "open_box" => off(e, 2),
        "open_plate_corner" => (0..3).any(|k| off(e, k)),
        "wing_on_hull" => e.iter().any(|p| p[0] > 6.9),
        _ => false,
    }
}

#[test]
fn every_edge_of_the_twenty_is_beveled() {
    let mut wrong = vec![];
    for (name, m, sel, width) in corners20() {
        let h = to_mesh(&m);
        let picked = select_edges(&h, &sel, "test").unwrap();
        for round in [true, false] {
            let how = if round { "round" } else { "as a chamfer" };
            let x = match beveled(&m, &sel, &asked(width, round)) {
                Ok(x) => x,
                Err(e) => {
                    wrong.push(format!("{name} {how}: {e}"));
                    continue;
                }
            };
            if (x.edges as usize, x.crisp.len()) != (picked.len(), 0) {
                wrong.push(format!("{name} {how}: {} of {} edges, left {:?}", x.edges, picked.len(), x.crisp));
            }
            wrong.extend(unsound(&m, &x.faces, width, rim_of(name)).map(|e| format!("{name} {how}: {e}")));
            let thin = faults_by_face(&x.faces);
            if thin.slivers > 0.0 {
                wrong.push(format!("{name} {how}: {} slivers at {:?}", thin.slivers, thin.points.first()));
            }
            // Nothing is left of any edge at its middle.
            let now: Vec<[Vec3; 3]> = x.faces.shape.pos.view().tris().map(|t| t.map(|p| *p)).collect();
            for e in &picked {
                let [a, b] = e.map(|v| h.pos[v as usize]);
                let p = lerp(&a, &b, 0.5);
                let off = now.iter().fold(f64::INFINITY, |d, t| d.min(distance(&closest_on_tri(&p, t), &p)));
                if off < 2e-3 {
                    wrong.push(format!("{name} {how}: still an edge at {p:?}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_box_loses_twelve_edges_and_eight_corners() {
    let m = solid(&block([0.0; 3], [4.0; 3]));
    let x = beveled(&m, &sharp(None), &asked(0.5, false)).unwrap();
    // Each edge a wedge of an eighth of a square foot over 3 ft, each corner closed by one flat triangle.
    let left = 64.0 - 12.0 * 3.0 * 0.125 - 8.0 * 0.625 / 6.0;
    assert!((signed_volume(&x.faces) - left).abs() < 1e-6, "{} for {left}", signed_volume(&x.faces));
    assert_eq!((x.edges, x.narrowed.len(), x.crisp.len(), x.flat.len()), (12, 0, 0, 0));
    assert!(x.least.is_none());
}

/// How far a place is from a mesh.
fn off(m: &Arc<Mesh>, p: &Vec3) -> f64 {
    m.shape.pos.view().tris().fold(f64::INFINITY, |d, t| d.min(distance(&closest_on_tri(p, &t.map(|p| *p)), p)))
}

/// Whether the bevel of the edge along x at the front of a top at the height `z` has the width `w` at `x`: the top goes on to there, and
/// no further.
fn is_wide(m: &Arc<Mesh>, x: f64, z: f64, w: f64) -> bool {
    off(m, &[x, w + 1e-3, z]) < 1e-6 && off(m, &[x, 0.9 * w, z]) > 1e-4
}

#[test]
fn a_bevel_over_a_bevel() {
    let m = solid(&block([0.0; 3], [4.0; 3]));
    for round in [true, false] {
        let first = beveled(&m, &sharp(None), &asked(0.5, round)).unwrap();
        // Between the segments of a strip as well, and all over the corners.
        let sel = EdgeSelector::SharperThanDeg { sharper_than_deg: 10.0, within: None };
        let picked = select_edges(&to_mesh(&first.faces), &sel, "test").unwrap().len();
        assert!(picked >= if round { 12 * 6 } else { 48 }, "{picked}");
        let x = beveled(&first.faces, &sel, &asked(0.05, round)).unwrap();
        assert_eq!(unsound(&first.faces, &x.faces, 0.05, |_| false), None, "{round}");
        assert_eq!((x.edges as usize, x.crisp.len()), (picked, 0), "{round}: {:?}", x.crisp);
    }
}

/// A mesh so many times as large.
fn scaled(m: &Arc<Mesh>, k: f64) -> Arc<Mesh> {
    let mut h = to_mesh(m);
    h.pos.iter_mut().for_each(|p| *p = p.map(|x| x * k));
    mesh_faces(&h, Some(m), None).unwrap()
}

#[test]
fn a_part_scaled_to_a_thousandth_is_refused_in_words() {
    for (name, m, _, width) in corners20() {
        let m = scaled(&m, 1e-3);
        let sel = EdgeSelector::SharperThanDeg { sharper_than_deg: 30.0, within: None };
        for round in [true, false] {
            let said = beveled(&m, &sel, &asked(width, round)).err().unwrap_or_else(|| panic!("{name} is beveled"));
            assert!(said.starts_with("test: ") && (said.contains("too short") || said.contains("no width that fits") || said.contains("the widest that fits")), "{name}: {said}");
        }
    }
}

#[test]
fn a_bevel_far_too_wide_is_refused_with_the_width_that_fits() {
    let m = solid(&block([0.0; 3], [4.0, 3.0, 0.6]));
    let said = beveled(&m, &sharp(None), &asked(9.0, false)).err().unwrap();
    // Half of its thickness less what a line keeps clear: 0.29375 ft.
    assert!(said.starts_with("test: a 2.74 m bevel is wider than") && said.ends_with("the widest that fits is 8.9 cm"), "{said}");
    // An open edge has nothing to bevel to.
    let sheet = solid(&[vec![[0.0; 3], [4.0, 0.0, 0.0], [4.0, 4.0, 0.0], [0.0, 4.0, 0.0]]]);
    let said = beveled(&sheet, &edges(&[[[0.0; 3], [4.0, 0.0, 0.0]]]), &asked(0.25, true)).err().unwrap();
    assert!(said.contains("on an open rim"), "{said}");
}

#[test]
fn needles_of_no_height_end_in_an_answer() {
    // A block whose front has 200 points on its upper edge that the top hasn't, closed by triangles without height, and one alone.
    let n = 200;
    let on = |i: usize| [4.0 * i as f64 / n as f64, 0.0, 4.0];
    let mut faces = block([0.0; 3], [4.0; 3]);
    faces[2] = vec![[0.0; 3], [4.0, 0.0, 0.0]];
    faces[2].extend((0..=n).rev().map(on));
    let whole = solid(&faces);
    let flat = |of: Option<&Arc<Mesh>>, tris: Vec<[Vec3; 3]>| {
        let mut b = MeshBuilder::new(0, 0);
        of.into_iter().for_each(|m| {
            b.copy_faces(m, 0..m.faces());
        });
        for t in tris {
            t.iter().for_each(|p| b.corner(*p, [0.0, 0.0, 1.0], [p[0] / 8.0, p[2] / 8.0], &[0]));
            b.face(1, &[0], &[], None);
        }
        b.finish(None)
    };
    // From the first corner of the edge over each two points: stored clockwise seen from above.
    let m = flat(Some(&whole), (1..n).map(|i| [on(0), on(i + 1), on(i)]).collect());
    let began = Instant::now();
    for (sel, width) in [(sharp(None), 0.5), (sharp(Some([[0.0, 0.0, 4.0], [4.0, 0.0, 4.0]])), 0.25)] {
        match beveled(&m, &sel, &asked(width, true)) {
            Ok(x) => assert_eq!(unsound(&m, &x.faces, width, |_| false), None),
            Err(said) => assert!(said.starts_with("test: "), "{said}"),
        }
    }
    // Nothing but such triangles.
    let m = flat(None, (1..n).map(|i| [on(0), on(i + 1), on(i)]).collect());
    let h = to_mesh(&m);
    let picked: Vec<[u32; 2]> = h.tris.iter().flat_map(|t| [[t.v[0], t.v[1]], [t.v[1], t.v[2]]]).collect();
    let said = bevel_one(&m, &h, &picked, &asked(0.25, true), "test").err().map(|e| SohError::from(e).message);
    assert!(said.is_some_and(|s| s.starts_with("test: ")));
    assert!(began.elapsed().as_secs_f64() < 2.0, "{:?}", began.elapsed());
}

#[test]
fn a_short_piece_in_a_straight_run_is_no_stop() {
    // An edge of 10 ft with a piece of 2 mm in its middle.
    let piece = 2.0 / 304.8;
    let (a, b) = (5.0 - piece / 2.0, 5.0 + piece / 2.0);
    let mut faces = block([0.0; 3], [10.0, 4.0, 4.0]);
    let on = |x: f64| [x, 0.0, 4.0];
    faces[1] = vec![on(0.0), on(a), on(b), on(10.0), [10.0, 4.0, 4.0], [0.0, 4.0, 4.0]];
    faces[2] = vec![[0.0; 3], [10.0, 0.0, 0.0], on(10.0), on(b), on(a), on(0.0)];
    let m = solid(&faces);
    let plain = solid(&block([0.0; 3], [10.0, 4.0, 4.0]));
    for round in [true, false] {
        let x = beveled(&m, &edges(&[[on(0.0), on(a)], [on(a), on(b)], [on(b), on(10.0)]]), &asked(0.5, round)).unwrap();
        let y = beveled(&plain, &edges(&[[on(0.0), on(10.0)]]), &asked(0.5, round)).unwrap();
        assert_eq!(unsound(&m, &x.faces, 0.5, |_| false), None);
        assert!(x.edges == 3 && x.crisp.is_empty() && x.narrowed.is_empty() && x.least.is_none());
        assert!((signed_volume(&x.faces) - signed_volume(&y.faces)).abs() < 1e-6);
        assert!((1..40).all(|i| is_wide(&x.faces, 0.25 * f64::from(i) + 0.01, 4.0, 0.5)));
    }
}

#[test]
fn one_tight_place_narrows_only_there() {
    // A block of 40 ft with an upright on it, 1 ft wide and 0.1 ft from the edge.
    let m = stood_on([40.0, 4.0, 4.0], [19.5, 0.1], [20.5, 1.0], 1.0);
    let x = beveled(&m, &edges(&[[[0.0, 0.0, 4.0], [40.0, 0.0, 4.0]]]), &asked(0.5, true)).unwrap();
    assert_eq!(unsound(&m, &x.faces, 0.5, |_| false), None);
    assert!(x.crisp.is_empty() && x.narrowed.is_empty());
    let (ft, at) = x.least.unwrap();
    assert!((ft - 0.0875).abs() < 1e-6 && (19.4..20.6).contains(&at[0]), "{ft} at {at:?}");
    for at in [0.5, 5.0, 12.0, 17.4, 22.6, 30.0, 39.5] {
        assert!(is_wide(&x.faces, at, 4.0, 0.5), "{at}");
    }
    assert!(is_wide(&x.faces, 20.0, 4.0, 0.0875));
}

/// A block of 12 ft whose upper front edge is in pieces that meet at these places, and those pieces.
fn in_pieces(at: &[f64]) -> (Arc<Mesh>, Vec<[Vec3; 2]>) {
    let on = |x: &f64| [*x, 0.0, 4.0];
    let all: Vec<Vec3> = [&[0.0], at, &[12.0]].concat().iter().map(on).collect();
    let mut faces = block([0.0; 3], [12.0, 4.0, 4.0]);
    faces[1] = [&all[..], &[[12.0, 4.0, 4.0], [0.0, 4.0, 4.0]]].concat();
    faces[2] = [&[[0.0; 3], [12.0, 0.0, 0.0]], &all.iter().rev().copied().collect::<Vec<_>>()[..]].concat();
    (solid(&faces), all.windows(2).map(|w| [w[0], w[1]]).collect())
}

#[test]
fn a_run_out_is_no_narrowing() {
    // The middle one of three pieces runs out at both ends; so does one so short that it is never as wide as asked.
    for (at, round) in [([4.0, 8.0], true), ([4.0, 8.0], false), ([5.0, 6.0], true)] {
        let (m, pieces) = in_pieces(&at);
        let x = beveled(&m, &edges(&pieces[1..2]), &asked(0.3, round)).unwrap();
        assert_eq!(unsound(&m, &x.faces, 0.3, |_| false), None);
        assert!(x.edges == 1 && x.least.is_none() && x.narrowed.is_empty() && x.crisp.is_empty(), "{:?} {:?} {:?}", x.least, x.narrowed, x.crisp);
    }
}

#[test]
fn every_narrow_place_is_told_and_only_what_stands_in_the_way() {
    // Three uprights in a row beside one edge, at several distances.
    let (mut top, mut faces) = (vec![], vec![]);
    for (x, y) in [(9.5, 0.1), (29.5, 0.2), (49.5, 0.3)] {
        let (lo, hi) = ([x, y], [x + 1.0, 1.5]);
        faces.extend(walls(ring(lo, hi, 4.0), ring(lo, hi, 6.0)));
        faces.push(ring(lo, hi, 6.0).to_vec());
        top.push((lo, hi));
    }
    for (k, (lo, hi)) in top.iter().enumerate() {
        faces.extend(frame(ring([20.0 * k as f64, 0.0], [20.0 * (k + 1) as f64, 8.0], 4.0), ring(*lo, *hi, 4.0)));
    }
    let on = |x: f64, y: f64, z: f64| [x, y, z];
    let along: Vec<f64> = vec![0.0, 20.0, 40.0, 60.0];
    faces.push(along.iter().rev().map(|x| on(*x, 0.0, 4.0)).chain([on(0.0, 0.0, 0.0), on(60.0, 0.0, 0.0)]).collect());
    faces.push(along.iter().map(|x| on(*x, 8.0, 4.0)).chain([on(60.0, 8.0, 0.0), on(0.0, 8.0, 0.0)]).collect());
    let whole = block([0.0; 3], [60.0, 8.0, 4.0]);
    faces.extend([0, 3, 5].map(|k| whole[k].clone()));
    let picked: Vec<[Vec3; 2]> = along.windows(2).map(|w| [on(w[0], 0.0, 4.0), on(w[1], 0.0, 4.0)]).collect();
    let x = beveled(&solid(&faces), &edges(&picked), &asked(0.5, true)).unwrap();
    assert!(x.edges == 3 && x.crisp.is_empty() && x.narrowed.is_empty() && x.narrow == 3, "{:?} {:?} {} {:?}", x.crisp, x.narrowed, x.narrow, x.least);
    assert!(x.least.is_some_and(|(ft, at)| (ft - 0.0875).abs() < 1e-6 && (9.4..10.6).contains(&at[0])), "{:?}", x.least);
    // A short piece that runs out at both ends has all it can, or an upright so near that it hasn't.
    for (off, told) in [(3.0, false), (0.35, false), (0.15, true)] {
        let (lo, hi) = ([5.9, off], [6.1, off + 1.0]);
        let mut faces = block([0.0; 3], [12.0, 8.0, 4.0]);
        faces.remove(1);
        faces[1] = vec![on(0.0, 0.0, 0.0), on(12.0, 0.0, 0.0), on(12.0, 0.0, 4.0), on(6.6, 0.0, 4.0), on(5.4, 0.0, 4.0), on(0.0, 0.0, 4.0)];
        let [a, b, c, d] = ring([0.0; 2], [12.0, 8.0], 4.0);
        let [p, q, r, s] = ring(lo, hi, 4.0);
        faces.extend([vec![a, on(5.4, 0.0, 4.0), on(6.6, 0.0, 4.0), b, q, p], vec![b, c, r, q], vec![c, d, s, r], vec![d, a, p, s]]);
        faces.extend(walls([p, q, r, s], ring(lo, hi, 6.0)));
        faces.push(ring(lo, hi, 6.0).to_vec());
        let x = beveled(&solid(&faces), &edges(&[[on(5.4, 0.0, 4.0), on(6.6, 0.0, 4.0)]]), &asked(0.5, true)).unwrap();
        assert!(x.edges == 1 && x.crisp.is_empty() && (x.least.is_some() || !x.narrowed.is_empty()) == told, "{off}: {:?} {:?} {:?}", x.crisp, x.narrowed, x.least);
    }
}

#[test]
fn an_edge_in_a_flat_face_is_no_edge_left() {
    let mut faces = block([0.0; 3], [8.0, 4.0, 4.0]);
    faces[1] = vec![[0.0, 0.0, 4.0], [8.0, 0.0, 4.0], [8.0, 2.0, 4.0], [0.0, 2.0, 4.0]];
    faces.push(vec![[0.0, 2.0, 4.0], [8.0, 2.0, 4.0], [8.0, 4.0, 4.0], [0.0, 4.0, 4.0]]);
    faces[3] = vec![[8.0, 0.0, 0.0], [8.0, 4.0, 0.0], [8.0, 4.0, 4.0], [8.0, 2.0, 4.0], [8.0, 0.0, 4.0]];
    faces[5] = vec![[0.0, 4.0, 0.0], [0.0; 3], [0.0, 0.0, 4.0], [0.0, 2.0, 4.0], [0.0, 4.0, 4.0]];
    let m = solid(&faces);
    let x = beveled(&m, &edges(&[[[0.0, 0.0, 4.0], [8.0, 0.0, 4.0]], [[0.0, 2.0, 4.0], [8.0, 2.0, 4.0]]]), &asked(0.3, true)).unwrap();
    assert!(x.edges == 1 && x.crisp.is_empty(), "{} {:?}", x.edges, x.crisp);
}

#[test]
fn solids_that_touch_are_beveled_like_any_other() {
    // Two blocks side by side in one part: the two faces between them lie on each other, and four triangles are at each edge round these.
    let m = solid(&[block([0.0; 3], [4.0; 3]), block([4.0, 0.0, 0.0], [8.0, 4.0, 4.0])].concat());
    for (edge, width) in [([[0.0, 0.0, 4.0], [0.0, 4.0, 4.0]], 0.5), ([[8.0, 0.0, 0.0], [8.0, 0.0, 4.0]], 0.5), ([[0.0, 0.0, 4.0], [4.0, 0.0, 4.0]], 0.3)] {
        let x = beveled(&m, &edges(&[edge]), &asked(width, true)).unwrap();
        assert_eq!(unsound(&m, &x.faces, width, |_| false), None, "{edge:?}");
        assert!(x.edges == 1 && x.narrowed.is_empty() && x.crisp.is_empty(), "{edge:?}: {:?} {:?}", x.narrowed, x.crisp);
    }
}

#[test]
fn a_solid_with_an_edge_in_the_line_of_another_costs_it_nothing_where_both_are_beveled() {
    // Two wedges, one partly in the other, with their edges in one line: the faces of the one come out of the other's edge, but its own strip
    // takes them back from there. Where only one is beveled the other's face stands in its way.
    let wedge = |from: f64, to: f64, [a, b]: [f64; 2]| {
        let at = |deg: f64, x: f64| [x, 3.0 * cos(deg * DEG), 3.0 * sin(deg * DEG)];
        let (p, q) = ([[from, 0.0, 0.0], at(a, from), at(b, from)], [[to, 0.0, 0.0], at(a, to), at(b, to)]);
        vec![vec![p[2], p[1], p[0]], q.to_vec(), vec![p[0], p[1], q[1], q[0]], vec![p[1], p[2], q[2], q[1]], vec![p[2], p[0], q[0], q[2]]]
    };
    let m = solid(&[wedge(0.0, 6.0, [0.0, 70.0]), wedge(-1.0, 7.0, [30.0, 95.0])].concat());
    let (inner, outer) = ([[0.0; 3], [6.0, 0.0, 0.0]], [[-1.0, 0.0, 0.0], [7.0, 0.0, 0.0]]);
    let x = beveled(&m, &edges(&[inner, outer]), &asked(0.3, true)).unwrap();
    assert!(x.edges == 2 && x.crisp.is_empty(), "{:?} {:?} {:?}", x.crisp, x.narrowed, x.least);
    if let Ok(x) = beveled(&m, &edges(&[inner]), &asked(0.3, true)) {
        assert!(!x.crisp.is_empty(), "{:?} {:?}", x.narrowed, x.least);
    }
}

#[test]
fn an_edge_goes_on_evenly_over_solids_in_a_row() {
    // Slabs of unlike length face on face, the middle one thin: one edge to the eye. Each strip goes up to the next solid as wide as it is.
    let at = [0.0, 3.0, 3.4, 8.0];
    let m = solid(&at.windows(2).flat_map(|x| block([x[0], 0.0, 0.0], [x[1], 3.0, 2.0])).collect::<Vec<_>>());
    let line: Vec<[Vec3; 2]> = at.windows(2).map(|x| [[x[0], 0.0, 2.0], [x[1], 0.0, 2.0]]).collect();
    for round in [true, false] {
        let x = beveled(&m, &edges(&line), &asked(0.3, round)).unwrap();
        assert_eq!(unsound(&m, &x.faces, 0.3, |_| false), None, "{round}");
        assert!(x.edges == 3 && x.crisp.is_empty() && x.least.is_none() && x.narrowed.is_empty(), "{round}: {:?} {:?} {:?}", x.crisp, x.narrowed, x.least);
        assert!((1..80).filter(|k| ![30, 34].contains(k)).all(|k| is_wide(&x.faces, 0.1 * f64::from(k), 2.0, 0.3)), "{round}");
        // The edges between the solids, which nobody sees, stay as they are and are told.
        let x = beveled(&m, &edges(&[line[0], [[3.0, 0.0, 2.0], [3.0, 3.0, 2.0]]]), &asked(0.3, round)).unwrap();
        assert!(x.edges == 1 && x.crisp.len() == 1 && x.crisp[0].at == [3.0, 1.5, 2.0], "{round}: {} {:?}", x.edges, x.crisp);
        assert_eq!(unsound(&m, &x.faces, 0.3, |_| false), None, "{round}");
    }
}

#[test]
fn solids_in_a_row_that_go_through_each_other_may_do_so_still() {
    // Two bars side by side that go through each other all along, each of two solids end to end. The first two are beveled: where the next
    // begin, faces of both solids share an edge, and none of them may be taken for the other's.
    let bars = |x: f64| [block([x, 0.0, 0.0], [x + 5.0, 2.0, 1.0]), block([x, 1.0, 0.3], [x + 5.0, 3.0, 1.6])].concat();
    let m = solid(&[bars(0.0), bars(5.0)].concat());
    let long = |y: f64, z: f64| [[0.0, y, z], [5.0, y, z]];
    let picked = [long(0.0, 0.0), long(0.0, 1.0), long(2.0, 0.0), long(2.0, 1.0), long(1.0, 0.3), long(1.0, 1.6), long(3.0, 0.3), long(3.0, 1.6)];
    for (width, round) in [(0.2, true), (0.2, false), (0.1, true)] {
        let x = beveled(&m, &edges(&picked), &asked(width, round)).unwrap();
        assert!(x.edges == 8 && x.crisp.is_empty() && x.least.is_none() && x.narrowed.is_empty(), "{width}, {round}: {:?} {:?} {:?}", x.crisp, x.narrowed, x.least);
        assert_eq!(unsound(&m, &x.faces, width, |_| false), None, "{width}, {round}");
    }
}

#[test]
fn a_solid_that_ends_open_on_a_slanting_deck_is_beveled_down_to_it() {
    // An open tube of four walls stands on a deck that leans, each a solid of its own: the walls end in a rim on the deck.
    let on = |x: f64, y: f64| 0.4 * x + 0.3 * y;
    let ring = [[0.0, 0.0], [3.0, 0.0], [3.0, 2.0], [0.0, 2.0]];
    let mut faces: Vec<Vec<Vec3>> = (0..4).map(|k| (ring[k], ring[(k + 1) % 4])).map(|(p, q)| vec![[p[0], p[1], on(p[0], p[1])], [q[0], q[1], on(q[0], q[1])], [q[0], q[1], 5.0], [p[0], p[1], 5.0]]).collect();
    faces.push(ring.iter().map(|p| [p[0], p[1], 5.0]).collect());
    let mut deck = block([-4.0, -4.0, -8.0], [8.0, 8.0, 0.0]);
    deck.iter_mut().flatten().filter(|p| p[2] == 0.0).for_each(|p| p[2] = on(p[0], p[1]));
    let m = solid(&[faces, deck].concat());
    let uprights: Vec<[Vec3; 2]> = ring.iter().map(|p| [[p[0], p[1], on(p[0], p[1])], [p[0], p[1], 5.0]]).collect();
    for round in [true, false] {
        let x = beveled(&m, &edges(&uprights), &asked(0.3, round)).unwrap();
        assert!(x.edges == 4 && x.crisp.is_empty() && x.least.is_none() && x.narrowed.is_empty(), "{round}: {:?} {:?} {:?}", x.crisp, x.narrowed, x.least);
    }
}

#[test]
fn edges_of_two_solids_in_one_line_are_each_beveled() {
    // Two blocks that touch, the one higher than the other: an upright of each lies in the line of the other's, and they end in one corner at
    // the floor, where an edge has four faces and both strips run out.
    let m = solid(&[block([0.0; 3], [6.0, 0.7, 1.6]), block([0.0, 0.7, 0.0], [6.0, 1.4, 1.0])].concat());
    let two = [[[6.0, 0.7, 0.0], [6.0, 0.7, 1.6]], [[6.0, 0.7, 0.0], [6.0, 0.7, 1.0]]];
    for (picked, round) in [(edges(&two), true), (edges(&two), false), (sharp(None), true)] {
        let x = beveled(&m, &picked, &asked(0.12, round)).unwrap();
        assert!(x.crisp.is_empty() && x.least.is_none() && x.narrowed.is_empty(), "{round}: {:?} {:?} {:?}", x.crisp, x.narrowed, x.least);
        let f = Skin::of(&to_mesh(&m)).folds(&to_mesh(&x.faces), 0.36, &|_| true);
        assert!(f.is_empty(), "{round}: {f:?}");
    }
}

/// A solid as it is seen from inside: the wall of a hollow one.
fn hollow(lo: Vec3, hi: Vec3) -> Vec<Vec<Vec3>> {
    block(lo, hi).into_iter().map(|f| f.into_iter().rev().collect()).collect()
}

#[test]
fn a_wall_close_behind_the_surface_costs_width_and_no_edge() {
    let top = sharp(Some([[0.0, 0.0, 8.0], [40.0, 12.0, 8.0]]));
    for (wall, width, round) in [(0.2, 0.8, true), (0.2, 0.8, false), (0.1, 0.8, true), (0.1, 1.5, false), (0.1, 2.0, true), (0.2, 3.0, true), (0.05, 0.8, true), (0.03, 0.8, true)] {
        let case = format!("wall {wall}, {width}, {round}");
        let inner = hollow([wall; 3], [40.0 - wall, 12.0 - wall, 8.0 - wall]);
        let m = solid(&[block([0.0; 3], [40.0, 12.0, 8.0]), inner].concat());
        let x = beveled(&m, &top, &asked(width, round)).unwrap_or_else(|e| panic!("{case}: {e}"));
        assert_eq!(unsound(&m, &x.faces, width, |_| false), None, "{case}");
        assert!(x.edges == 4 && x.crisp.is_empty() && x.narrowed.len() == 1 && x.narrowed[0].edges == 4 && x.least.is_none(), "{case}: {} {:?} {:?} {:?}", x.edges, x.narrowed, x.crisp, x.least);
        // As wide as the wall allows, less a little to stay off it: a line passes the inner edge at twice as wide as the wall is thick, a
        // round at 3.4 times. And as wide at every place, in no more faces than an even strip needs.
        let wide: Vec<f64> = (0..75).map(|k| from_edge(&x.faces, 1.5 + 0.5 * f64::from(k), 8.0)).collect();
        let (lo, hi) = wide.iter().fold((f64::INFINITY, 0.0_f64), |(lo, hi), w| (lo.min(*w), hi.max(*w)));
        assert!(hi - lo < 1e-3 && lo > if round { 2.4 } else { 1.7 } * wall, "{case}: {lo} to {hi}");
        assert!(to_mesh(&x.faces).tris.len() <= 100, "{case}: {} triangles", to_mesh(&x.faces).tris.len());
    }
}

#[test]
fn what_an_edge_ends_on_costs_it_nothing() {
    // A box on a deck, each a solid of its own: its uprights come down onto the deck's top.
    let m = solid(&[block([0.0, 0.0, -1.0], [20.0, 20.0, 0.0]), block([4.0, 4.0, 0.0], [10.0, 9.0, 5.0])].concat());
    let x = beveled(&m, &edges(&[[[4.0, 4.0, 0.0], [4.0, 4.0, 5.0]]]), &asked(0.5, true)).unwrap();
    assert!(x.edges == 1 && x.crisp.is_empty() && x.narrowed.is_empty() && x.least.is_none(), "{:?} {:?} {:?}", x.crisp, x.narrowed, x.least);
}

/// A block between two planes that rise or fall along y: at the front and the back so high each.
fn slanted([x, y]: [f64; 2], [a, b]: [f64; 2], low: [f64; 2], high: [f64; 2]) -> Vec<Vec<Vec3>> {
    let mut out = block([x, y, 0.0], [a, b, 1.0]);
    let to = |p: &mut Vec3| {
        let ends = if p[2] == 0.0 { low } else { high };
        p[2] = ends[usize::from(p[1] == b)];
    };
    out.iter_mut().flatten().for_each(to);
    out
}

#[test]
fn a_solid_that_touches_the_end_of_an_edge_costs_it_nothing() {
    // The top leans back under the upright edge's end, and a second solid stands on all of it: wider all round, just as wide, in part, or with
    // its corner at the edge's end and slanting away from there. What lies inside still counts, up to the top.
    let under = slanted([0.0; 2], [4.0; 2], [-6.0; 2], [4.0, 2.0]);
    let on = |lo: [f64; 2], hi: [f64; 2]| slanted(lo, hi, [4.0 - lo[1] / 2.0, 4.0 - hi[1] / 2.0], [7.0; 2]);
    let mut askew = on([0.0; 2], [3.0; 2]);
    askew.iter_mut().flatten().filter(|p| p[1] == 3.0 || p[0] == 3.0).for_each(|p| (p[0], p[1]) = if p[1] == 0.0 { (3.0, 1.0) } else if p[0] == 0.0 { (1.0, 3.0) } else { (3.5, 3.5) });
    askew.iter_mut().flatten().filter(|p| p[2] < 5.0).for_each(|p| p[2] = 4.0 - p[1] / 2.0);
    let edge = edges(&[[[0.0, 0.0, -6.0], [0.0, 0.0, 4.0]]]);
    for (what, second) in [("wider", on([-2.0; 2], [6.0; 2])), ("alike", on([0.0; 2], [4.0; 2])), ("a part", on([0.0; 2], [2.0; 2])), ("off", on([0.0, 1.0], [2.0, 3.0])), ("askew", askew)] {
        for round in [true, false] {
            let m = solid(&[under.clone(), second.clone()].concat());
            let x = beveled(&m, &edge, &asked(0.5, round)).unwrap_or_else(|e| panic!("{what}: {e}"));
            assert!(x.edges == 1 && x.crisp.is_empty() && x.narrowed.is_empty() && x.least.is_none(), "{what}, {round}: {:?} {:?} {:?}", x.crisp, x.narrowed, x.least);
            assert_eq!(unsound(&m, &x.faces, 0.5, |_| false), None, "{what}, {round}");
        }
    }
    let bar = slanted([0.1; 2], [0.5; 2], [-5.0; 2], [3.95, 3.75]);
    let m = solid(&[under, bar, on([-2.0; 2], [6.0; 2])].concat());
    let x = beveled(&m, &edge, &asked(0.5, true)).unwrap();
    assert_eq!(unsound(&m, &x.faces, 0.5, |_| false), None);
    let least = x.least.map(|l| l.0).or(x.narrowed.first().map(|n| n.ft));
    assert!(x.crisp.is_empty() && least.is_some_and(|ft| ft > 0.2 && ft < 0.36), "{:?} {:?} {:?}", x.crisp, x.narrowed, x.least);
}

/// How far from the plane y = 0 the flat face at a height begins, at a place along x.
fn from_edge(m: &Arc<Mesh>, x: f64, high: f64) -> f64 {
    let h = to_mesh(m);
    let mut out = f64::INFINITY;
    for t in &h.tris {
        let p = t.v.map(|v| h.pos[v as usize]);
        if p.iter().any(|p| (p[2] - high).abs() > 1e-6) {
            continue;
        }
        for [a, b] in [[p[0], p[1]], [p[1], p[2]], [p[2], p[0]]] {
            if a[0] != b[0] && (a[0] - x) * (b[0] - x) <= 0.0 {
                out = out.min(a[1] + (b[1] - a[1]) * (x - a[0]) / (b[0] - a[0]));
            }
        }
    }
    out
}

#[test]
fn what_went_through_the_surface_before_excuses_nothing_else() {
    // A bar inside a block, close under the edge; and a mast through its top beside that.
    let (hull, bar) = (block([0.0; 3], [10.0, 6.0, 4.0]), block([1.0, 0.1, 3.5], [9.0, 0.5, 3.9]));
    let mast = block([4.0, 0.7, 3.0], [4.3, 1.0, 6.0]);
    let edge = edges(&[[[0.0, 0.0, 4.0], [10.0, 0.0, 4.0]]]);
    for m in [solid(&[hull.clone(), bar.clone()].concat()), solid(&[hull, bar, mast].concat())] {
        let x = beveled(&m, &edge, &asked(0.5, true)).unwrap();
        let (ft, at) = x.least.or_else(|| x.narrowed.first().map(|n| (n.ft, n.at))).unwrap();
        assert!(ft < 0.36 && (0.0..10.0).contains(&at[0]) && x.crisp.is_empty(), "{ft} at {at:?}");
        assert_eq!(unsound(&m, &x.faces, 0.5, |_| false), None);
    }
}

#[test]
fn a_short_piece_of_a_rim_spoils_nothing_else() {
    // An open box whose rim has a piece of 1.5 mm at a corner and slopes from there, and a cube far off.
    for short in [0.005, 0.009] {
        let up = |x: f64, y: f64, z: f64| [x, y, z];
        let mut faces = block([0.0; 3], [4.0; 3]);
        faces.remove(1);
        faces[1] = vec![up(0.0, 0.0, 0.0), up(4.0, 0.0, 0.0), up(4.0, 0.0, 3.8), up(short, 0.0, 4.0), up(0.0, 0.0, 4.0)];
        faces[2] = vec![up(4.0, 0.0, 0.0), up(4.0, 4.0, 0.0), up(4.0, 4.0, 4.0), up(4.0, 0.0, 3.8)];
        faces.extend(block([20.0, 0.0, 0.0], [24.0, 4.0, 4.0]));
        let x = beveled(&solid(&faces), &sharp(None), &asked(0.3, true)).unwrap();
        let far = x.crisp.iter().filter(|c| c.at[0] > 10.0).count();
        assert!(x.edges >= 19 && far == 0, "{} edges, {:?}", x.edges, x.crisp);
    }
}

#[test]
fn an_edge_that_ends_in_a_narrow_facet_is_beveled_up_to_it() {
    // An upright edge that parts into two at half its height, with a facet between them that is 0.7 ft wide at the top.
    let mut faces = block([0.0; 3], [4.0, 4.0, 6.0]);
    let (tip, right, left) = ([0.0, 0.0, 2.0], [0.5, 0.0, 6.0], [0.0, 0.5, 6.0]);
    faces[1] = vec![right, [4.0, 0.0, 6.0], [4.0, 4.0, 6.0], [0.0, 4.0, 6.0], left];
    faces[2] = vec![[0.0; 3], [4.0, 0.0, 0.0], [4.0, 0.0, 6.0], right, tip];
    faces[5] = vec![[0.0, 4.0, 0.0], [0.0; 3], tip, left, [0.0, 4.0, 6.0]];
    faces.push(vec![tip, right, left]);
    let m = solid(&faces);
    for round in [true, false] {
        let x = beveled(&m, &edges(&[[[0.0; 3], tip]]), &asked(0.3, round)).unwrap();
        assert_eq!(unsound(&m, &x.faces, 0.3, |_| false), None, "{round}");
        assert!(x.edges == 1 && x.crisp.is_empty() && x.least.is_none() && x.narrowed.is_empty(), "{round}: {:?} {:?} {:?}", x.crisp, x.least, x.narrowed);
    }
}

#[test]
fn a_line_that_passes_a_corner_close_by_leaves_no_thin_face() {
    // The top is four triangles about a point that lies just behind the strip's line, in one paint or each in its own; and a cube far from
    // there, which may have one face lit from behind.
    let cases = [(1, None), (4, None), (4, Some(1.0)), (4, Some(-1.0))];
    for (off, width, (paints, far)) in [0.002, 0.005].into_iter().flat_map(|off| [0.3, 0.6].into_iter().flat_map(move |w| cases.map(|c| (off, w, c)))) {
        let corner = [5.0, width + off, 4.0];
        let mut faces = block([0.0; 3], [10.0, 4.0, 4.0]);
        faces[1] = vec![[0.0, 0.0, 4.0], [10.0, 0.0, 4.0], corner];
        faces.push(vec![[10.0, 0.0, 4.0], [10.0, 4.0, 4.0], corner]);
        faces.push(vec![[10.0, 4.0, 4.0], [0.0, 4.0, 4.0], [5.0, width + off, 4.0]]);
        faces.push(vec![[0.0, 4.0, 4.0], [0.0, 0.0, 4.0], corner]);
        let tops = faces.len();
        faces.extend(far.map_or(vec![], |_| block([40.0, 0.0, 0.0], [44.0, 4.0, 4.0])));
        let poly = |(i, ps): (usize, &Vec<Vec3>)| {
            let paint = if (6..tops).contains(&i) || i == 1 { (i % paints) as u8 } else { 9 };
            let light = if i == tops + 1 { far.unwrap_or(1.0) } else { 1.0 };
            let normal = unit_recip(&newell(ps)).map(|x| light * x);
            Poly { corners: ps.iter().map(|p| Corner { pos: *p, uv: [p[0] / 8.0, p[2] / 8.0], normal, extra: vec![0] }).collect(), attr: vec![2, paint] }
        };
        let m = faces_from_corners(&faces.iter().enumerate().map(poly).collect::<Vec<_>>(), "test").unwrap();
        let x = beveled(&m, &edges(&[[[0.0, 0.0, 4.0], [10.0, 0.0, 4.0]]]), &asked(width, true)).unwrap();
        assert_eq!(unsound(&m, &x.faces, width, |_| false), None, "{off} {width} {paints} {far:?}");
        let thin = faults_by_face(&x.faces);
        assert!(thin.slivers == 0.0 && x.crisp.is_empty(), "{off} {width} {paints} {far:?}: {} at {:?}", thin.slivers, thin.points.first());
    }
}

#[test]
fn a_triangle_that_is_a_line_stands_in_no_ones_way() {
    // An open box, and a triangle with two corners at one point that lies on an edge of it: on the rim an upright ends on, on the upright, on
    // another edge at its foot, and far off.
    let m = solid(&[0, 2, 3, 4, 5].map(|i| block([0.0; 3], [4.0; 3])[i].clone()));
    let h = to_mesh(&m);
    let picked = select_edges(&h, &edges(&[[[4.0, 0.0, 0.0], [4.0, 0.0, 4.0]]]), "test").unwrap();
    let made = |h: &HullMesh| bevel_one(&m, h, &picked, &asked(0.3, true), "test").map_err(|e| SohError::from(e).message);
    let whole = made(&h).unwrap().unwrap();
    for [a, b] in [[[4.0, 0.0, 4.0], [4.0, 4.0, 4.0]], [[4.0, 0.0, 0.0], [4.0, 0.0, 4.0]], [[0.0; 3], [4.0, 0.0, 0.0]], [[0.0, 4.0, 4.0], [0.0, 0.0, 4.0]]] {
        for ends in [[a, b, a], [a, b, b]] {
            let mut h = h.clone();
            let v = ends.map(|p| h.pos.iter().position(|q| distance(q, &p) < 1e-6).unwrap() as u32);
            let c = ends.map(|pos| Corner { pos, ..h.tris[0].c[0].clone() });
            h.tris.push(MeshTri { v, c, face: NEW_FACE, quad_of: None, group: NO_GROUP, ..h.tris[0].clone() });
            let x = made(&h).unwrap_or_else(|e| panic!("{ends:?}: {e}")).unwrap();
            assert!(x.edges == 1 && x.crisp.is_empty() && x.least.is_none() && x.narrowed.is_empty(), "{ends:?}: {:?} {:?} {:?}", x.crisp, x.least, x.narrowed);
            assert_eq!(x.faces.corners_len(), whole.faces.corners_len(), "{ends:?}");
        }
    }
}

#[test]
fn a_crack_in_the_rim_ends_in_no_thin_face() {
    // Three faces about a corner. The front and the floor are open towards each other, and part by a hair from the corner on.
    let mut wrong = vec![];
    for part in [0.004, 0.0075, 0.02] {
        let m = solid(&[
            vec![[0.0; 3], [4.0, 0.0, 4.0 * part], [4.0, 0.0, 4.0], [0.0, 0.0, 4.0]],
            vec![[0.0, 4.0, 0.0], [0.0; 3], [0.0, 0.0, 4.0], [0.0, 4.0, 4.0]],
            vec![[0.0, 4.0, 0.0], [4.0, 4.0, 0.0], [4.0, 0.0, 0.0], [0.0; 3]],
        ]);
        let (up, back) = ([[0.0; 3], [0.0, 0.0, 4.0]], [[0.0; 3], [0.0, 4.0, 0.0]]);
        for (picked, round) in [vec![up, back], vec![up], vec![back]].into_iter().flat_map(|l| [(l.clone(), true), (l, false)]) {
            let what = format!("{part}, {} edges, {round}", picked.len());
            let x = beveled(&m, &edges(&picked), &asked(0.3, round)).unwrap_or_else(|e| panic!("{what}: {e}"));
            let on_rim = |e: &[Vec3; 2]| (0..3).any(|k| e.iter().all(|p| (p[k] - 4.0).abs() < 1e-6)) || e.iter().all(|p| p[1] < 0.31 && p[2] < 4.0 * part + 0.31);
            assert_eq!(unsound(&m, &x.faces, 0.3, on_rim), None, "{what}");
            let thin = faults_by_face(&x.faces);
            // A strip that comes to the crack alone has nothing across it to end on, and runs out to a point there.
            let whole = x.crisp.is_empty() || picked.len() == 1;
            if thin.slivers > 0.0 || x.edges as usize != picked.len() || !whole {
                wrong.push(format!("{what}: {} at {:?}, {:?}", thin.slivers, thin.points.first(), x.crisp));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_stretch_that_stays_sharp_is_named() {
    // An upright so near the edge that the strip has to stop before it, and begins again after it.
    let m = stood_on([40.0, 4.0, 4.0], [19.5, 0.02], [20.5, 1.0], 1.0);
    let x = beveled(&m, &edges(&[[[0.0, 0.0, 4.0], [40.0, 0.0, 4.0]]]), &asked(0.5, true)).unwrap();
    assert_eq!(unsound(&m, &x.faces, 0.5, |_| false), None);
    assert!(x.edges == 1 && x.least.is_none() && x.narrowed.is_empty(), "{:?} {:?}", x.least, x.narrowed);
    let [c] = &x.crisp[..] else { panic!("{:?}", x.crisp) };
    assert!(distance(&c.at, &[20.0, 0.0, 4.0]) < 0.1 && (1.0..1.4).contains(&c.length_ft), "{c:?}");
    for at in [5.0, 17.0, 23.0, 35.0] {
        assert!(is_wide(&x.faces, at, 4.0, 0.5), "{at}");
    }
}

#[test]
fn each_edge_is_told_once() {
    // An edge between two corners that are cut off, the one more than the other: its strip is even, and it is told by the narrow end alone.
    let m = prism(&[[0.1, 0.0], [4.1, 0.0], [4.5, 0.4], [4.5, 4.0], [0.0, 4.0], [0.0, 0.1]], 0.0, 4.0);
    let x = beveled(&m, &edges(&[[[0.1, 0.0, 4.0], [4.1, 0.0, 4.0]]]), &asked(0.5, true)).unwrap();
    assert!(x.edges == 1 && x.crisp.is_empty() && x.least.is_none() && x.narrow == 0, "{:?} {:?} {}", x.crisp, x.least, x.narrow);
    let [n] = &x.narrowed[..] else { panic!("{:?}", x.narrowed) };
    assert!(n.edges == 1 && n.segments.is_none() && (0.05..0.1).contains(&n.ft) && distance(&n.at, &[0.1, 0.0, 4.0]) < 0.2, "{n:?}");
    // Two slots from behind come near an edge: beside the one its strip has some room, beside the other none, and it stays sharp there.
    let slots = |near: f64| prism(&[[0.0, 0.0], [12.0, 0.0], [12.0, 4.0], [9.2, 4.0], [9.2, near], [8.8, near], [8.8, 4.0], [3.2, 4.0], [3.2, 0.15], [2.8, 0.15], [2.8, 4.0], [0.0, 4.0]], 0.0, 4.0);
    let front = edges(&[[[0.0, 0.0, 4.0], [12.0, 0.0, 4.0]]]);
    let x = beveled(&slots(0.03), &front, &asked(0.5, true)).unwrap();
    assert!(x.edges == 1 && x.crisp.len() == 1 && x.least.is_none() && x.narrow == 0 && x.narrowed.is_empty(), "{:?} {:?} {:?}", x.crisp, x.least, x.narrowed);
    assert!(distance(&x.crisp[0].at, &[9.0, 0.0, 4.0]) < 0.3, "{:?}", x.crisp);
    // Where both leave it some room it narrows at two places.
    let x = beveled(&slots(0.12), &front, &asked(0.5, true)).unwrap();
    assert!(x.edges == 1 && x.crisp.is_empty() && x.narrow == 2 && x.narrowed.is_empty(), "{:?} {} {:?}", x.crisp, x.narrow, x.narrowed);
    assert!(x.least.is_some_and(|(_, at)| (8.7..9.3).contains(&at[0])), "{:?}", x.least);
}

#[test]
fn a_small_hole_or_post_beside_an_edge_is_kept_clear_of() {
    // Narrower than the strip is wide, at any place along the edge.
    let edge = edges(&[[[0.0, 0.0, 1.0], [8.0, 0.0, 1.0]]]);
    for k in 0..12 {
        let at = 2.0 + 0.23 * f64::from(k);
        let (lo, hi) = ([at, 0.2], [at + 0.06, 0.26]);
        for (what, m) in [("hole", windowed([8.0, 4.0, 1.0], lo, hi)), ("post", stood_on([8.0, 4.0, 1.0], lo, hi, 0.5))] {
            let x = beveled(&m, &edge, &asked(0.5, true)).unwrap_or_else(|e| panic!("{what} at {at}: {e}"));
            assert_eq!(unsound(&m, &x.faces, 0.5, |_| false), None, "{what} at {at}");
            assert!(x.edges == 1 && x.crisp.is_empty(), "{what} at {at}: {:?}", x.crisp);
            // Its nearest side is where it was, and far from it the strip is whole.
            assert!(off(&x.faces, &[at + 0.03, 0.2, 1.0]) < 1e-6 && is_wide(&x.faces, at + 2.5, 1.0, 0.5) && is_wide(&x.faces, 0.1, 1.0, 0.5), "{what} at {at}");
        }
    }
}

#[test]
fn a_hole_with_a_rounded_mouth_beside_an_edge_is_kept_clear_of() {
    // A window whose rim is rounded, so that no sharp edge lies between the plate's top and the wall of the hole.
    for off in [0.12, 0.2] {
        let (lo, hi) = ([3.0, off], [3.4, off + 0.4]);
        let m = windowed([8.0, 4.0, 1.0], lo, hi);
        let mouth: Vec<[Vec3; 2]> = { let r = ring(lo, hi, 1.0); (0..4).map(|k| [r[k], r[(k + 1) % 4]]).collect() };
        let m = rounded(&m, &mouth, 0.05, 5.0);
        let x = beveled(&m, &edges(&[[[0.0, 0.0, 1.0], [8.0, 0.0, 1.0]]]), &asked(0.5, true)).unwrap_or_else(|e| panic!("{off}: {e}"));
        assert_eq!(unsound(&m, &x.faces, 0.5, |_| false), None, "{off}");
        assert!(x.edges == 1 && x.crisp.is_empty() && x.least.is_some_and(|l| (l.1[0] - 3.2).abs() < 1.0), "{off}: {:?} {:?}", x.crisp, x.least);
        // The hole's wall is where it was, and far from it the strip is whole.
        assert!(super::one_cases::off(&x.faces, &[3.2, off, 0.5]) < 1e-6 && is_wide(&x.faces, 6.5, 1.0, 0.5) && is_wide(&x.faces, 0.1, 1.0, 0.5), "{off}");
    }
}

#[test]
fn a_sharp_tooth_beside_an_edge_is_kept_clear_of() {
    // A notch in the plate's far side that comes to a point close by the edge, at so many degrees.
    for (deg, off) in [(4.0, 0.05), (10.0, 0.05), (20.0, 0.1), (34.0, 0.05)] {
        let half = (4.0 - off) * tan(deg / 2.0 * DEG);
        let m = prism(&[[0.0, 0.0], [8.0, 0.0], [8.0, 4.0], [4.0 + half, 4.0], [4.0, off], [4.0 - half, 4.0], [0.0, 4.0]], 0.0, 1.0);
        let x = beveled(&m, &edges(&[[[0.0, 0.0, 1.0], [8.0, 0.0, 1.0]]]), &asked(0.5, true)).unwrap_or_else(|e| panic!("{deg}: {e}"));
        assert_eq!(unsound(&m, &x.faces, 0.5, |_| false), None, "{deg}");
        assert!(x.edges == 1 && x.crisp.is_empty() && super::one_cases::off(&x.faces, &[4.0, off, 1.0]) < 1e-6, "{deg}: {:?} {:?}", x.crisp, x.least);
        assert!(is_wide(&x.faces, 1.0, 1.0, 0.5) && is_wide(&x.faces, 7.0, 1.0, 0.5), "{deg}");
    }
}

#[test]
fn far_groups_dont_wait() {
    // A cube, and far from it a plate as thin as a sheet of tin.
    let mut faces = block([0.0; 3], [4.0; 3]);
    faces.extend(block([20.0, 0.0, 0.0], [24.0, 4.0, 0.012]));
    let m = solid(&faces);
    let alone = beveled(&solid(&block([0.0; 3], [4.0; 3])), &sharp(None), &asked(0.5, true)).unwrap();
    let x = beveled(&m, &sharp(None), &asked(0.5, true)).unwrap();
    assert_eq!(unsound(&m, &x.faces, 0.5, |_| false), None);
    assert_eq!(x.edges, 12);
    assert!((signed_volume(&x.faces) - signed_volume(&alone.faces) - 16.0 * 0.012).abs() < 1e-9);
    assert!(!x.crisp.is_empty() && x.crisp.iter().all(|c| c.at[0] > 19.0), "{:?}", x.crisp);
}

#[test]
fn the_twenty_are_sound_at_any_width() {
    let (mut wrong, mut sharp_ones) = (vec![], vec![]);
    for (name, m, sel, width) in corners20() {
        let h = to_mesh(&m);
        let picked = select_edges(&h, &sel, "test").unwrap();
        for (k, segments) in [(0.15, None), (0.4, Some(3.0)), (2.5, None), (6.0, Some(8.0)), (15.0, Some(1.0))] {
            let o = BevelOptionsResult { segments, ..asked(k * width, segments != Some(1.0)) };
            match beveled(&m, &sel, &o) {
                Err(e) => sharp_ones.push(format!("{name} at {}: {e}", o.width)),
                Ok(x) => {
                    wrong.extend(unsound(&m, &x.faces, o.width, rim_of(name)).map(|e| format!("{name} at {}: {e}", o.width)));
                    if x.edges as usize != picked.len() || !x.crisp.is_empty() {
                        sharp_ones.push(format!("{name} at {}: {} of {}, {:?}", o.width, x.edges, picked.len(), x.crisp));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    // Only where a part holds less than a twentieth of the width: the plate at the widest two, and beside the window at the widest.
    let plate = |e: &&String| e.starts_with("plate_thin at") && e.contains("the widest that fits is 1.3 cm");
    let window = |e: &&String| e.starts_with("cut_beside_edge at 7.5: 1 of 1") && e.contains("NoRoom");
    assert_eq!((sharp_ones.len(), sharp_ones.iter().filter(plate).count(), sharp_ones.iter().filter(window).count()), (3, 2, 1), "{}", sharp_ones.join("\n"));
}

/// Numbers by chance, the same every time.
pub(super) struct Chance(pub(super) u32);

impl Chance {
    pub(super) fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(self.0) / 4_294_967_296.0
    }

    pub(super) fn within(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.next()
    }
}

#[test]
fn shapes_by_chance_come_out_sound() {
    let mut any = Chance(20_261_227);
    let (mut wrong, mut left, mut edges_left, mut edges_all) = (vec![], vec![], 0, 0);
    for i in 0..160 {
        // A plate with a window, some of its edges picked; and a peak over an outline of three to seven sides, all of them.
        let m = if i % 2 == 0 {
            let (x, y) = (any.within(3.0, 9.0), any.within(3.0, 9.0));
            let (a, b) = (any.within(0.1, 0.5 * x), any.within(0.1, 0.5 * y));
            windowed([x, y, any.within(0.2, 3.0)], [a, b], [any.within(a + 0.2, x - 0.1), any.within(b + 0.2, y - 0.1)])
        } else {
            let n = 3 + (any.next() * 5.0) as usize;
            let at = |k: usize, any: &mut Chance| {
                let (turn, r) = ((k as f64 + any.within(0.0, 0.7)) * 360.0 / n as f64, any.within(1.5, 4.0));
                [r * cos(turn * DEG), r * sin(turn * DEG), 0.0]
            };
            let base: Vec<Vec3> = (0..n).map(|k| at(k, &mut any)).collect();
            pyramid([any.within(-0.7, 0.7), any.within(-0.7, 0.7), any.within(0.5, 6.0)], &base)
        };
        let h = to_mesh(&m);
        let all = select_edges(&h, &sharp(None), "test").unwrap();
        let share = if i % 4 == 0 { 0.5 } else { 1.0 };
        let some: Vec<[Vec3; 2]> = all.iter().filter(|_| any.next() < share).map(|e| e.map(|v| h.pos[v as usize])).collect();
        let width = any.within(0.03, 0.9);
        let round = i % 3 > 0;
        if some.is_empty() {
            continue;
        }
        edges_all += some.len();
        match beveled(&m, &edges(&some), &asked(width, round)) {
            Err(e) => {
                edges_left += some.len();
                left.push(format!("{i} at {width:.3}: {e}"));
            }
            Ok(x) => {
                wrong.extend(unsound(&m, &x.faces, width, |_| false).map(|e| format!("{i} at {width:.3}, {round}: {e}")));
                if !x.crisp.is_empty() {
                    edges_left += some.len() - x.edges as usize;
                    left.push(format!("{i} at {width:.3}, {round}: {} of {}, {:?}", x.edges, some.len(), x.crisp));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    // Nearly every edge of over 2,000, and all that isn't made is told.
    assert!(edges_all > 2000 && edges_left <= 5 && left.len() <= 3, "{edges_left} of {edges_all} left, in {}:\n{}", left.len(), left.join("\n"));
}

/// A round bevel of some edges, sound, in so many segments.
fn rounded(m: &Arc<Mesh>, picked: &[[Vec3; 2]], width: f64, segments: f64) -> Arc<Mesh> {
    let x = beveled(m, &edges(picked), &BevelOptionsResult { segments: Some(segments), ..asked(width, true) }).unwrap();
    assert_eq!(unsound(m, &x.faces, width, |_| false), None);
    assert!(x.edges as usize == picked.len() && x.crisp.is_empty(), "{:?}", x.crisp);
    x.faces
}

/// How far a place of an edge between two flat faces is from a mesh, over how far a round so wide in an even number of segments has it.
fn as_deep(m: &Arc<Mesh>, new: &Arc<Mesh>, [a, b]: &[Vec3; 2], share: f64, width: f64) -> f64 {
    let h = to_mesh(m);
    let on = |p: &Vec3| h.pos.iter().position(|q| distance(p, q) < 1e-6).unwrap() as u32;
    let uses = edge_uses(&h);
    let (i, j) = (on(a), on(b));
    let facing: Vec<Vec3> = uses.get(&(i.min(j), i.max(j))).unwrap().iter().map(|t| unit_recip(&newell(&h.tris[*t as usize].v.map(|v| h.pos[v as usize])))).collect();
    let bend = acos(dot(&facing[0], &facing[1]));
    off(new, &lerp(a, b, share)) / (width * tan(bend / 4.0))
}

/// A cone of `n` sides, 4 ft from its middle to its corners, with the edges from its top.
fn cone(n: usize, high: f64) -> (Arc<Mesh>, Vec<[Vec3; 2]>) {
    let base: Vec<Vec3> = (0..n).map(|k| (360.0 * k as f64 / n as f64 + 10.0) * DEG).map(|a| [4.0 * cos(a), 4.0 * sin(a), 0.0]).collect();
    let top = [0.0, 0.0, high];
    (pyramid(top, &base), base.iter().map(|p| [top, *p]).collect())
}

#[test]
fn a_strip_is_as_deep_as_its_round_beside_a_corner_that_isnt() {
    // Two edges of a cone's top and the plain ones between them: the lines meet two faces on, far under both edges.
    for (n, high, other) in [(5, 4.0, 1), (6, 3.0, 2), (8, 1.2, 1), (8, 1.2, 2), (8, 1.2, 3)] {
        let (m, l) = cone(n, high);
        let two = [l[0], l[other]];
        let new = rounded(&m, &two, 0.3, 4.0);
        for e in &two {
            for share in [0.25, 0.4, 0.55, 0.7] {
                let deep = as_deep(&m, &new, e, share, 0.3);
                assert!((deep - 1.0).abs() < 0.1, "{n} sides, {other} on: {deep} times as deep at {share}");
            }
        }
        // At the top it is no hole either.
        let deep = as_deep(&m, &new, &two[0], 0.0, 0.3);
        assert!(deep < 2.5, "{n} sides, {other} on: {deep} times as deep at the top");
    }
}

#[test]
fn strips_that_part_at_a_plain_edge_have_their_width_up_to_it() {
    // An upright of a post that bends by 45 degrees, inwards or outwards, and the edge of the top on one side of it. The one on the other side
    // stays plain, and the two strips come to it from its two faces.
    for (y, beside) in [(-2.0, 0.0), (-2.0, 6.0), (2.0, 0.0), (2.0, 6.0)] {
        let m = prism(&[[0.0, 0.0], [4.0, 0.0], [6.0, y], [6.0, 7.0], [0.0, 7.0]], 0.0, 4.0);
        let corner = [4.0, 0.0, 4.0];
        let two = [[corner, [4.0, 0.0, 0.0]], [corner, [beside, if beside > 0.0 { y } else { 0.0 }, 4.0]]];
        for (width, segments) in [(0.5, 2.0), (0.5, 4.0), (0.2, 3.0), (0.5, 1.0)] {
            let x = beveled(&m, &edges(&two), &BevelOptionsResult { segments: Some(segments), ..asked(width, segments > 1.0) }).unwrap();
            let what = format!("{y} {beside}, {width} in {segments}");
            assert_eq!(unsound(&m, &x.faces, width, |_| false), None, "{what}");
            assert!(x.crisp.is_empty() && x.narrowed.is_empty() && x.least.is_none(), "{what}: {:?} {:?} {:?}", x.crisp, x.narrowed, x.least);
            assert_eq!(faults_by_face(&x.faces).slivers, 0.0, "{what}");
            for (e, share) in two.iter().flat_map(|e| [0.3, 0.5, 0.7].map(|s| (e, s))).filter(|_| segments % 2.0 == 0.0) {
                let deep = as_deep(&m, &x.faces, e, share, width);
                assert!((deep - 1.0).abs() < 0.05, "{what}: {deep} times as deep at {share} of {e:?}");
            }
        }
    }
}

#[test]
fn strips_meet_on_a_plain_edge_that_runs_close_to_one_of_them() {
    // An upright of a wedge, and one edge of the top beside it; the other, at so many degrees from that, stays plain.
    for deg in [20.0, 30.0, 45.0, 60.0, 120.0, 150.0] {
        let far = [12.0 * cos(deg * DEG), 12.0 * sin(deg * DEG)];
        let m = prism(&[[0.0, 0.0], [12.0, 0.0], far], 0.0, 4.0);
        let top = [0.0, 0.0, 4.0];
        for other in [[12.0, 0.0, 4.0], [far[0], far[1], 4.0]] {
            let two = [[top, [0.0; 3]], [top, other]];
            for (width, segments) in [(0.3, 4.0), (0.3, 1.0), (0.1, 3.0)] {
                let x = beveled(&m, &edges(&two), &BevelOptionsResult { segments: Some(segments), ..asked(width, segments > 1.0) }).unwrap();
                let what = format!("{deg} degrees, {other:?}, {width} in {segments}");
                assert_eq!(unsound(&m, &x.faces, width, |_| false), None, "{what}");
                assert!(x.crisp.is_empty() && x.narrowed.is_empty() && x.least.is_none(), "{what}: {:?} {:?} {:?}", x.crisp, x.narrowed, x.least);
                for (e, share) in two.iter().flat_map(|e| [0.5, 0.7].map(|s| (e, s))).filter(|_| segments == 4.0) {
                    let deep = as_deep(&m, &x.faces, e, share, width);
                    assert!((deep - 1.0).abs() < 0.05, "{what}: {deep} times as deep at {share} of {e:?}");
                }
            }
        }
    }
}

#[test]
fn a_corner_on_a_rim_that_winds_is_closed() {
    // A slab, and a part that leans on its side up to its upper edge from (4, 2) on, whose front goes on into the slab without being joined
    // to it. There the slab's edge goes on straight, but over other faces, and the front's edge comes up into it.
    for (out, down) in [(4.25, 0.0), (4.6, 0.2)] {
        let c = [4.0, 2.0, 1.0];
        let m = solid(&[
            vec![[0.0, 0.0, 1.0], [4.0, 0.0, 1.0], c, [0.0, 2.0, 1.0]],
            vec![[0.0, 2.0, 1.0], c, [4.0, 6.0, 1.0], [0.0, 6.0, 1.0]],
            vec![[4.0, 0.0, 0.0], [4.0, 2.0, 0.0], c, [4.0, 0.0, 1.0]],
            vec![c, [out, 2.0, down], [out, 6.0, down], [4.0, 6.0, 1.0]],
            vec![c, [3.3, 2.0, 0.65], [3.6, 2.0, -0.4], [out, 2.0, down]],
        ]);
        let three = [[[4.0, 0.0, 1.0], c], [c, [4.0, 6.0, 1.0]], [c, [out, 2.0, down]]];
        for (width, segments) in [(0.2, 4.0), (0.1, 2.0)] {
            let x = beveled(&m, &edges(&three), &BevelOptionsResult { segments: Some(segments), ..asked(width, true) }).unwrap();
            assert_eq!(unsound(&m, &x.faces, width, |_| true), None, "{out} {width}");
            assert!(x.edges == 3 && x.crisp.is_empty(), "{out} {width}: {:?}", x.crisp);
        }
    }
}

/// A gable roof of two wings, 1.2 ft high and 4 ft wide, that meet at a right angle: its ridge turns at the place it gives first, where a
/// valley and a hip come up. After it the far ends of the ridge to the left, of the valley and of the hip.
fn roof() -> (Arc<Mesh>, [Vec3; 4]) {
    let (top, left, back) = ([0.0, 0.0, 1.2], [-10.0, 0.0, 1.2], [0.0, 10.0, 1.2]);
    let foot = [[-10.0, -2.0, 0.0], [2.0, -2.0, 0.0], [2.0, 10.0, 0.0], [-2.0, 10.0, 0.0], [-2.0, 2.0, 0.0], [-10.0, 2.0, 0.0]];
    let [a, b, c, d, e, f] = foot;
    let m = solid(&[vec![a, b, top, left], vec![left, top, e, f], vec![top, back, d, e], vec![b, c, back, top], vec![a, left, f], vec![c, d, back], foot.iter().rev().copied().collect()]);
    (m, [top, left, e, b])
}

#[test]
fn a_strip_that_goes_on_in_one_turned_inwards_is_as_deep_as_its_round() {
    let (m, [top, ridge, valley, hip]) = roof();
    for picked in [vec![ridge, valley], vec![ridge, hip], vec![ridge, valley, hip], vec![valley, hip]] {
        let picked: Vec<[Vec3; 2]> = picked.iter().map(|p| [top, *p]).collect();
        let new = rounded(&m, &picked, 0.3, 4.0);
        for e in &picked {
            for share in [0.3, 0.5, 0.7] {
                let deep = as_deep(&m, &new, e, share, 0.3);
                assert!((deep - 1.0).abs() < 0.1, "{deep} times as deep at {share} of {e:?} with {} edges", picked.len());
            }
        }
    }
}

#[test]
fn a_plain_edge_comes_up_into_a_corner_without_a_nose() {
    let (_, m, sel, width) = corners20().into_iter().find(|c| c.0 == "pyramid4_three").unwrap();
    let x = beveled(&m, &sel, &BevelOptionsResult { segments: Some(5.0), ..asked(width, true) }).unwrap();
    assert_eq!(unsound(&m, &x.faces, width, |_| false), None);
    let h = to_mesh(&x.faces);
    // The end of the plain edge, which runs from the far corner straight up to the top.
    let end = h.pos.iter().filter(|p| (p[0] + p[1]).abs() < 1e-6 && p[1] > 0.1 && p[1] < 1.9).max_by(|p, q| p[2].total_cmp(&q[2])).unwrap();
    let high = h.pos.iter().map(|p| p[2]).fold(0.0, f64::max);
    assert!(high > end[2] + 0.02, "the edge ends at {end:?}, and nothing is higher than {high}");
}

/// A slab whose top and front both bend at one place of the edge between them, there given first, and then the far ends of the four edges
/// that meet in it: to the left and to the right along that edge, over the top, and down the front.
fn bent_slab(down: f64, back: f64) -> (Arc<Mesh>, Vec3, [Vec3; 4]) {
    let (p, q, r, s, u, v) = ([4.0, 0.0, 3.0], [0.0, 0.0, 3.0], [0.0, 4.0, 3.0], [4.0, 4.0, 3.0], [8.0, back, down], [8.0, 4.0, down]);
    let foot = |p: Vec3| [p[0], p[1], 0.0];
    let wall = |a: Vec3, b: Vec3| vec![foot(a), foot(b), b, a];
    let mut faces = vec![vec![q, p, s, r], vec![p, u, s], vec![u, v, s], [q, r, s, v, u, p].map(foot).to_vec()];
    faces.extend([(q, p), (p, u), (u, v), (v, s), (s, r), (r, q)].map(|(a, b)| wall(a, b)));
    (solid(&faces), p, [q, u, s, foot(p)])
}

#[test]
fn a_plain_edge_fades_out_into_a_corner_that_is_lit_as_the_faces_beside_it() {
    // Every choice of two edges or more at a corner that leaves one plain: at the end of a plain one the light is that of the faces there.
    let square = [[-2.0, -2.0, 0.0], [2.0, -2.0, 0.0], [2.0, 2.0, 0.0], [-2.0, 2.0, 0.0]];
    let five = [[3.0, 0.0, 0.0], [1.0, 3.0, 0.0], [-2.0, 2.0, 0.0], [-2.5, -1.5, 0.0], [1.0, -2.5, 0.0]];
    let peak = [0.3, 0.1, 4.0];
    let mut all = vec![(pyramid(peak, &square), peak, square.to_vec()), (pyramid([0.0, 0.0, 4.0], &five), [0.0, 0.0, 4.0], five.to_vec())];
    all.extend([(2.0, 1.0), (2.0, -1.0), (4.0, 1.0), (4.0, -1.0)].map(|(down, back)| bent_slab(down, back)).map(|(m, p, l)| (m, p, l.to_vec())));
    let mut wrong = vec![];
    for (m, corner, legs) in &all {
        for choice in 1..(1 << legs.len()) - 1 {
            let (on, off): (Vec<usize>, Vec<usize>) = (0..legs.len()).partition(|k| choice >> k & 1 == 1);
            if on.len() < 2 {
                continue;
            }
            let picked: Vec<[Vec3; 2]> = on.iter().map(|k| [*corner, legs[*k]]).collect();
            let new = beveled(m, &edges(&picked), &BevelOptionsResult { segments: Some(4.0), ..asked(0.3, true) }).unwrap().faces;
            let (pos, light) = (new.shape.pos.view(), new.nrm.view());
            let tris = 0..new.corners_len() as u32 / 3;
            for k in off {
                let way = unit_recip(&sub(&legs[k], corner));
                let far = |p: &Vec3| dot(&sub(p, corner), &way);
                let ends = tris.clone().flat_map(|t| pos.tri(t)).copied().filter(|p| distance(p, &lerp(corner, &legs[k], far(p) / distance(&legs[k], corner))) < 1e-4);
                let end = ends.min_by(|a, b| far(a).total_cmp(&far(b))).unwrap();
                for t in tris.clone() {
                    let [a, b, c] = pos.tri(t).map(|p| *p);
                    // Stored clockwise seen from outside. One as low as a hair says nothing.
                    let area = newell(&[a, c, b]);
                    if length(&area) <= 0.01 * distance(&a, &b).max(distance(&b, &c)).max(distance(&c, &a)) {
                        continue;
                    }
                    for (p, n) in [a, b, c].iter().zip(light.tri(t)).filter(|x| distance(x.0, &end) < 1e-6) {
                        let deg = acos(dot(&unit_recip(&area), n).clamp(-1.0, 1.0)) / DEG;
                        if deg > 61.0 {
                            wrong.push(format!("{} edges at {corner:?}, {on:?} beveled, {k} plain: {deg:.0} degrees off at {p:?}", legs.len()));
                        }
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{} of them:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn a_flat_face_round_an_inner_corner_stays_flat_and_is_lit_so() {
    // The upright inner edge of a step, and one edge of the top that comes to it; the other stays plain. The top goes round the corner.
    let m = prism(&[[0.0, 0.0], [4.0, 0.0], [4.0, 1.0], [1.0, 1.0], [1.0, 4.0], [0.0, 4.0]], 0.0, 3.0);
    let corner = [1.0, 1.0, 3.0];
    for other in [[4.0, 1.0, 3.0], [1.0, 4.0, 3.0]] {
        for (width, segments) in [(0.5, 4.0), (0.5, 2.0), (0.2, 3.0)] {
            let new = rounded(&m, &[[corner, [1.0, 1.0, 0.0]], [corner, other]], width, segments);
            let (pos, light) = (new.shape.pos.view(), new.nrm.view());
            for t in (0..new.corners_len() as u32 / 3).filter(|t| pos.tri(*t).iter().all(|p| (p[2] - 3.0).abs() < 1e-4)) {
                for (p, n) in pos.tri(t).iter().zip(light.tri(t)) {
                    assert!(n[2] > 0.99, "{width} in {segments}, {other:?}: lit by {n:?} at {p:?}");
                }
            }
        }
    }
}

#[test]
fn two_strips_over_a_crack_between_them_meet_as_without_it() {
    // A box whose lower front edge has a corner more on one of its two faces, so that they share no edge. The two others at that corner are
    // beveled.
    let mut faces = block([0.0; 3], [8.0, 4.0, 4.0]);
    let whole = solid(&faces);
    faces[2] = vec![[0.0; 3], [0.5, 0.0, 0.0], [8.0, 0.0, 0.0], [8.0, 0.0, 4.0], [0.0, 0.0, 4.0]];
    let cracked = solid(&faces);
    let two = [[[0.0; 3], [0.0, 0.0, 4.0]], [[0.0; 3], [0.0, 4.0, 0.0]]];
    for (width, segments) in [(0.487, 4.0), (0.3, 2.0), (0.3, 5.0)] {
        let [a, b] = [&whole, &cracked].map(|m| beveled(m, &edges(&two), &BevelOptionsResult { segments: Some(segments), ..asked(width, true) }).unwrap().faces);
        let places = |m: &Arc<Mesh>| {
            let mut l: Vec<[i64; 3]> = to_mesh(m).pos.iter().filter(|p| p.iter().all(|x| *x < 1.0)).map(|p| p.map(|x| (x * 1e5).round() as i64)).collect();
            l.sort_unstable();
            l.dedup();
            l
        };
        let mut at = places(&b);
        at.retain(|p| *p != [50_000, 0, 0]);
        assert_eq!(places(&a), at, "{width} in {segments}");
    }
}

/// The upper half of a ball of 4 ft in flat faces, lit as the ball is, and its edges between the rim and the last ring under the top.
fn faceted_ball(rings: usize, n: usize) -> (Arc<Mesh>, Vec<[Vec3; 2]>) {
    let at = |i: usize, k: usize| {
        let (up, round) = (90.0 * i as f64 / rings as f64 * DEG, 360.0 * (k % n) as f64 / n as f64 * DEG);
        [4.0 * cos(up) * cos(round), 4.0 * cos(up) * sin(round), 4.0 * sin(up)]
    };
    let lit = |ps: Vec<Vec3>| Poly { corners: ps.iter().map(|p| Corner { pos: *p, uv: [p[0] / 8.0, p[2] / 8.0], normal: unit_recip(p), extra: vec![0] }).collect(), attr: vec![0] };
    let top = [0.0, 0.0, 4.0];
    let mut faces: Vec<Poly> = (0..rings - 1).flat_map(|i| (0..n).map(move |k| (i, k))).map(|(i, k)| lit(vec![at(i, k), at(i, k + 1), at(i + 1, k + 1), at(i + 1, k)])).collect();
    faces.extend((0..n).map(|k| lit(vec![at(rings - 1, k), at(rings - 1, k + 1), top])));
    let mut foot = lit((0..n).rev().map(|k| at(0, k)).collect());
    foot.corners.iter_mut().for_each(|c| c.normal = [0.0, 0.0, -1.0]);
    faces.push(foot);
    let level = (1..rings).flat_map(|i| (0..n).map(move |k| (i, k))).map(|(i, k)| [at(i, k), at(i, k + 1)]);
    let up = (1..rings - 1).flat_map(|i| (0..n).map(move |k| (i, k))).map(|(i, k)| [at(i, k), at(i + 1, k)]);
    (faces_from_corners(&faces, "test").unwrap(), level.chain(up).collect())
}

#[test]
fn a_hull_lit_from_behind_is_beveled_like_any_other() {
    // As a ship may have it whose normals were turned round once.
    let (m, picked) = faceted_ball(5, 14);
    let light = m.nrm.view();
    let behind = with_normals(&m, (0..m.corners_len() as u32 / 3).flat_map(|t| light.tri(t).map(|n| n.map(|x| -x))).collect());
    let [a, b] = [&m, &behind].map(|m| beveled(m, &edges(&picked), &BevelOptionsResult { segments: Some(3.0), ..asked(0.25, true) }).unwrap());
    assert_eq!((a.edges, a.crisp.len(), a.narrowed.len(), a.least.map(|l| l.0)), (b.edges, b.crisp.len(), b.narrowed.len(), b.least.map(|l| l.0)));
}

#[test]
fn a_hull_lit_smooth_stays_smooth() {
    for (rings, n, segments) in [(5, 14, 2.0), (5, 14, 5.0), (4, 9, 4.0)] {
        let (m, picked) = faceted_ball(rings, n);
        let x = beveled(&m, &edges(&picked), &BevelOptionsResult { segments: Some(segments), ..asked(0.25, true) }).unwrap();
        assert_eq!(unsound(&m, &x.faces, 0.25, |_| false), None);
        assert!(x.edges as usize > picked.len() / 2, "{} of {}", x.edges, picked.len());
        let (pos, light) = (x.faces.shape.pos.view(), x.faces.nrm.view());
        let mut most = (0.0, [0.0; 3]);
        for t in 0..x.faces.corners_len() as u32 / 3 {
            for (p, l) in pos.tri(t).iter().zip(light.tri(t)).filter(|x| x.0[2] > 1e-6) {
                let deg = acos(dot(&unit_recip(p), l).min(1.0)) / DEG;
                if deg > most.0 {
                    most = (deg, **p);
                }
            }
        }
        assert!(most.0 < 1.5, "{rings} rings of {n}: the light is {} degrees off the ball's at {:?}", most.0, most.1);
    }
}
