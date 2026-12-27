// SPDX-License-Identifier: MIT
//! The kinds of form that a hull is drawn from, each closed and outward, with a volume that can be worked out by hand where it is flat-sided; a dish, a step
//! where half the outline stays put, and what is refused (build/hull/rings.rs). The shapes are made up.

use super::super::kernel::{check_closed_solid, signed_volume};
use super::super::form_ways::Ways;
use super::super::forms::FormState;
use super::super::rings::{between, clear_build, drawn_places, form_mesh, FaceOf, FormMesh, Rounds, Skin};
use super::forms::{form, mesh, n, shape, ship, state, then, with_faces};
use crate::build::shapes::faces_from_polygons;
use crate::companion::drawings::{section_axes, FormDrawing, FormEnds, FormHole, FormSection, HoleMode};
use crate::companion::{Axis, Text};
use crate::model::mat4::{identity, Mat4};
use crate::geometry::rasterise::tri_normal;
use crate::js::jsmath::{cos, sin};
use crate::vec3::{add, distance, scale, sub, Vec3};
use std::collections::BTreeSet;
use std::f64::consts::PI;

/// A section: where it is along the form, and its corners across and up, each with a radius.
pub(super) type Section<'a> = (f64, &'a [[f64; 3]]);

/// Sections s1, s2, ... with corners c1, c2, ..., straight from one to the next and closed at both ends.
pub(super) fn drawn(axis: Axis, half: bool, sections: &[Section]) -> FormDrawing {
    let [across, up, along] = section_axes(axis);
    let section = |(i, (at, corners)): (usize, &Section)| FormSection {
        id: Text::from(format!("s{}", i + 1)),
        at: *at,
        places: corners
            .iter()
            .map(|c| {
                let mut p = [0.0; 3];
                (p[across], p[up], p[along]) = (c[0], c[1], *at);
                p
            })
            .collect(),
        radii: corners.iter().map(|c| c[2]).collect(),
        extra: None,
    };
    FormDrawing {
        axis,
        frame: identity(),
        corners: (0..sections[0].1.len()).map(|i| Text::from(format!("c{}", i + 1))).collect(),
        half,
        sections: sections.iter().enumerate().map(section).collect(),
        smooth: false,
        ends: FormEnds::Both,
        holes: vec![],
        steps: vec![],
        print: Default::default(),
        extra: None,
    }
}

#[track_caller]
fn closed(f: &FormDrawing) -> FormMesh {
    let m = form_mesh(f).unwrap_or_else(|e| panic!("{}", e.message));
    check_closed_solid("the form", &m.faces, "it").unwrap_or_else(|e| panic!("{}", e.message));
    assert_eq!(m.of.len(), m.faces.faces() as usize);
    assert!(m.rings.iter().all(|r| r.places.len() == m.sides.len()));
    m
}

#[track_caller]
fn holds(f: &FormDrawing, volume: f64) {
    let is = signed_volume(&closed(f).faces);
    assert!((is - volume).abs() < 1e-6 * volume, "{is} and not {volume}");
}

const BOX: [[f64; 3]; 2] = [[5.0, 0.0, 0.0], [5.0, 10.0, 0.0]];

#[test]
fn a_block_is_six_faces() {
    let f = drawn(Axis::Y, true, &[(0.0, &BOX), (30.0, &BOX)]);
    holds(&f, 3000.0);
    let m = closed(&f);
    assert_eq!(m.faces.faces(), 6);
    assert_eq!(m.sides.iter().map(Text::to_string).collect::<Vec<_>>(), ["c1", "c2", "-c2", "-c1"]);
    assert_eq!(m.of.iter().filter(|x| matches!(x, FaceOf::Side { .. })).count(), 4);
    // Its sections one before the other in the other order, and in a frame that is mirrored: outward all the same.
    let back = drawn(Axis::Y, true, &[(30.0, &BOX), (0.0, &BOX)]);
    holds(&back, 3000.0);
    let mut mirrored = f;
    mirrored.frame[0] = -1.0;
    holds(&mirrored, 3000.0);
}

#[test]
fn the_kinds_of_form_are_closed_and_outward() {
    // A cockpit: a keel, a waist and a sloped shoulder, wider in the middle.
    let nose: [[f64; 3]; 5] = [[1.0, 2.0, 0.0], [3.0, 3.0, 0.0], [2.5, 5.0, 0.0], [3.0, 7.0, 0.0], [1.0, 8.0, 0.0]];
    let middle: [[f64; 3]; 5] = [[3.0, 0.0, 0.5], [7.0, 2.0, 0.5], [5.5, 5.0, 0.0], [7.0, 8.0, 1.0], [3.0, 11.0, 0.0]];
    let cockpit = [(0.0, &nose[..]), (12.0, &middle[..]), (30.0, &middle[..]), (40.0, &nose[..])];
    closed(&drawn(Axis::Y, true, &cockpit));
    closed(&FormDrawing { smooth: true, ..drawn(Axis::Y, true, &cockpit) });
    // A keel and a ridge on the middle, the ridge round.
    let ridged: [[f64; 3]; 3] = [[0.0, 0.0, 0.0], [6.0, 4.0, 1.0], [0.0, 9.0, 1.5]];
    let sharp: [[f64; 3]; 3] = [[0.0, 0.0, 0.0], [6.0, 4.0, 0.0], [0.0, 9.0, 0.0]];
    closed(&drawn(Axis::Y, true, &[(0.0, &ridged), (20.0, &sharp), (25.0, &ridged)]));
    // A ridge on the middle here and off it there.
    closed(&drawn(Axis::Y, true, &[(0.0, &ridged), (20.0, &[[2.0, 0.0, 0.0], [6.0, 4.0, 0.0], [2.0, 9.0, 0.5]])]));
    // A round nacelle that ends in a point.
    let ring = |r: f64| -> Vec<[f64; 3]> { (0..16).map(|i| f64::from(i) * PI / 8.0).map(|a| [12.0 + r * a.cos(), 3.0 + r * a.sin(), 0.0]).collect() };
    let (thin, thick, tip) = (ring(1.5), ring(3.0), ring(0.0));
    closed(&drawn(Axis::Y, false, &[(0.0, &thin), (4.0, &thick), (30.0, &thick), (38.0, &tip)]));
    // A pylon out to the side that ends in an edge.
    let root: [[f64; 3]; 4] = [[0.0, 0.0, 0.0], [12.0, 0.0, 0.0], [12.0, 2.0, 0.0], [0.0, 2.0, 0.0]];
    let edge: [[f64; 3]; 4] = [[4.0, 1.0, 0.0], [10.0, 1.0, 0.0], [10.0, 1.0, 0.0], [4.0, 1.0, 0.0]];
    closed(&drawn(Axis::X, false, &[(5.0, &root), (15.0, &edge)]));
    // A dome that lies flat.
    let floor: [[f64; 3]; 2] = [[8.0, -8.0, 3.0], [8.0, 8.0, 3.0]];
    let top: [[f64; 3]; 2] = [[2.0, -2.0, 1.0], [2.0, 2.0, 1.0]];
    closed(&FormDrawing { smooth: true, ..drawn(Axis::Z, true, &[(0.0, &floor), (3.0, &[[7.0, -7.0, 3.0], [7.0, 7.0, 3.0]]), (5.0, &top)]) });
    // A stern that leans, its round corner on the plane of its section.
    let mut leaning = drawn(Axis::Y, true, &[(0.0, &BOX), (30.0, &[[5.0, 0.0, 0.0], [5.0, 10.0, 2.0]])]);
    leaning.sections[1].places[1][1] = 25.0;
    let m = closed(&leaning);
    assert!(m.rings[1].places.iter().all(|p| (p[1] - (30.0 - p[2] / 2.0)).abs() < 1e-9), "{:?}", m.rings[1].places);
    // One corner out of the plane of its section.
    let mut bent = drawn(Axis::Y, false, &[(0.0, &root), (30.0, &root)]);
    bent.sections[1].places[2][1] = 33.0;
    closed(&bent);
}

#[test]
fn sections_go_back_and_step() {
    const INNER: [[f64; 3]; 2] = [[4.0, 1.0, 0.0], [4.0, 9.0, 0.0]];
    const LOW: [[f64; 3]; 2] = [[5.0, 0.0, 0.0], [5.0, 6.0, 0.0]];
    // A dish 5 ft deep.
    holds(&drawn(Axis::Y, true, &[(0.0, &BOX), (30.0, &BOX), (30.0, &INNER), (25.0, &INNER)]), 3000.0 - 320.0);
    // A step in which the floor and the foot of the side stay put.
    holds(&drawn(Axis::Y, true, &[(0.0, &BOX), (20.0, &BOX), (20.0, &LOW), (40.0, &LOW)]), 2000.0 + 1200.0);
    // One that gets wider here and lower there.
    closed(&drawn(Axis::Y, true, &[(0.0, &BOX), (20.0, &BOX), (20.0, &[[7.0, 0.0, 0.0], [7.0, 6.0, 0.0]]), (40.0, &[[7.0, 0.0, 0.0], [7.0, 6.0, 0.0]])]));
    // Two sections that are one and the same.
    holds(&drawn(Axis::Y, true, &[(0.0, &BOX), (20.0, &BOX), (20.0, &BOX), (30.0, &BOX)]), 3000.0);
    // The texture runs on over a step.
    let m = closed(&drawn(Axis::Y, true, &[(0.0, &BOX), (20.0, &BOX), (20.0, &INNER), (40.0, &INNER)]));
    let step = m.of.iter().position(|x| matches!(x, FaceOf::Side { ring: 1, .. })).unwrap() as u32;
    let v: Vec<f64> = m.faces.corners(step).map(|c| m.faces.uv.at(c)[1]).collect();
    assert!(v.iter().fold(0.0, |a: f64, b| a.max(*b)) - v.iter().fold(f64::MAX, |a: f64, b| a.min(*b)) > 0.05, "{v:?}");
}

#[test]
fn a_curve_goes_through_all_sections_and_past_none() {
    let wide = |w: f64| [[w, 0.0, 0.0], [w, 10.0, 0.0]];
    let (a, b, c) = (wide(4.0), wide(8.0), wide(5.0));
    let f = FormDrawing { smooth: true, ..drawn(Axis::Y, true, &[(0.0, &a), (10.0, &b), (30.0, &b), (30.5, &c), (50.0, &c)]) };
    let m = closed(&f);
    // Three rings a stretch, and none in the one of half a foot.
    assert_eq!(m.rings.len(), 5 + 9);
    let across = |r: usize| m.rings[r].places[0][0];
    let through: Vec<f64> = m.rings.iter().filter(|r| r.on == 0.0).map(|r| r.places[0][0]).collect();
    assert_eq!(through, [4.0, 8.0, 8.0, 5.0, 5.0]);
    assert!((0..m.rings.len()).all(|r| (4.0..=8.0).contains(&across(r))));
    // It never turns back between two of them.
    assert!((0..4).all(|r| across(r + 1) > across(r)) && (4..8).all(|r| across(r) == 8.0));
    // With two sections there is nothing to bend by.
    assert_eq!(closed(&FormDrawing { smooth: true, ..drawn(Axis::Y, true, &[(0.0, &a), (10.0, &b)]) }).rings.len(), 2);
}

#[test]
fn a_corner_that_is_round_in_one_section_has_its_points_in_all() {
    let m = closed(&drawn(Axis::Y, true, &[(0.0, &BOX), (30.0, &[[5.0, 0.0, 0.0], [5.0, 10.0, 2.0]])]));
    assert_eq!(m.sides.len(), 12);
    assert!(m.rings[0].places[1..6].iter().all(|p| *p == [5.0, 0.0, 10.0]));
    assert_eq!(m.rings[1].sharp[3], [5.0, 30.0, 10.0]);
    let round = &m.rings[1].places[1..6];
    assert!(distance(&round[0], &[5.0, 30.0, 8.0]) < 1e-9 && distance(&round[4], &[3.0, 30.0, 10.0]) < 1e-9);
}

#[test]
fn what_cant_be_made_is_refused_with_its_place() {
    let why = |f: &FormDrawing| form_mesh(f).err().unwrap_or_else(|| panic!("not refused")).message;
    let crossed: [[f64; 3]; 4] = [[0.0, 0.0, 0.0], [5.0, 5.0, 0.0], [5.0, 0.0, 0.0], [0.0, 5.0, 0.0]];
    let square: [[f64; 3]; 4] = [[0.0, 0.0, 0.0], [5.0, 0.0, 0.0], [5.0, 5.0, 0.0], [0.0, 5.0, 0.0]];
    let e = why(&drawn(Axis::Y, false, &[(0.0, &square), (10.0, &crossed)]));
    assert!(e.contains("section 2 crosses itself"), "{e}");
    // The back of a dish wider than the form round it.
    let wide: [[f64; 3]; 2] = [[7.0, 1.0, 0.0], [7.0, 9.0, 0.0]];
    let e = why(&drawn(Axis::Y, true, &[(0.0, &BOX), (30.0, &BOX), (30.0, &[[4.0, 1.0, 0.0], [4.0, 9.0, 0.0]]), (20.0, &wide)]));
    assert!(e.contains("runs through itself"), "{e}");
    let e = why(&drawn(Axis::Y, true, &[(5.0, &BOX), (5.0, &BOX)]));
    assert!(e.contains("holds no volume"), "{e}");
}

#[test]
fn a_place_on_the_skin_is_found_again_after_a_change() {
    let was = drawn(Axis::Y, true, &[(0.0, &BOX), (20.0, &BOX), (40.0, &BOX)]);
    let mut now = was.clone();
    now.sections.iter_mut().for_each(|s| s.places[1][2] = 13.0);
    // Halfway up the starboard side, a third across the roof, on the port side, on the stern, a hair over the roof, and on the floor, which stays.
    let from: [Vec3; 6] = [[5.0, 25.0, 5.0], [2.0, 10.0, 10.0], [-5.0, 25.0, 2.0], [1.0, 40.0, 5.0], [2.0, 10.0, 10.4], [1.0, 5.0, 0.0]];
    let to: [Vec3; 6] = [[5.0, 25.0, 6.5], [2.0, 10.0, 13.0], [-5.0, 25.0, 2.6], [1.0, 40.0, 6.5], [2.0, 10.0, 13.4], [1.0, 5.0, 0.0]];
    let points = faces_from_polygons(&from.as_chunks::<3>().0.iter().map(|t| t.to_vec()).collect::<Vec<_>>(), None).unwrap();
    let went = |a: &FormDrawing, b: &FormDrawing| {
        let (x, y) = (Skin::of(a).unwrap(), Skin::of(b).unwrap());
        Ways::new((a, &x), (b, &y)).moves(&[&points])
    };
    let moves = went(&was, &now);
    assert_eq!(moves.len(), 5, "{moves:?}");
    for (from, to) in from.iter().zip(&to).take(5) {
        let is = moves.iter().find(|m| m[0] == *from).unwrap()[1];
        assert!(distance(&is, to) < 1e-9, "{from:?}: {is:?}");
    }
    // A section more, where it changes nothing, moves nothing.
    let mut more = was.clone();
    more.sections.insert(1, FormSection { id: Text::from("s9"), at: 5.0, places: vec![[5.0, 5.0, 0.0], [5.0, 5.0, 10.0]], ..more.sections[0].clone() });
    assert!(went(&was, &more).is_empty(), "{:?}", went(&was, &more));
}

/// A hull that narrows and sinks to its bow, as pulled by hand.
fn sinking() -> FormDrawing {
    let wide = [[16.4, -4.9, 5.0], [16.4, 14.8, 5.0]];
    let high = [[16.4, -4.9, 5.0], [16.4, 19.2, 5.0]];
    let bow = [[12.8, -3.9, 5.0], [10.5, 4.3, 5.0]];
    drawn(Axis::Y, true, &[(-46.0, &wide), (-11.0, &high), (46.0, &bow)])
}

/// A half with the other half drawn too.
fn whole(f: &FormDrawing) -> FormDrawing {
    let mut f = FormDrawing { half: false, ..f.clone() };
    f.corners.extend(f.corners.clone().iter().rev().map(|id| Text::from(format!("-{id}"))));
    for s in &mut f.sections {
        s.places.extend(s.places.clone().iter().rev().map(|p| [-p[0], p[1], p[2]]));
        s.radii.extend(s.radii.clone().iter().rev());
    }
    f
}

/// The triangles of a form's sides, `x` counted by `side`. Without those that cross the middle: such a face is its own image, and neither way to part it is.
fn side_tris(m: &FormMesh, side: f64) -> BTreeSet<[[i64; 3]; 3]> {
    let pos = m.faces.shape.pos.view();
    let of = |t: u32| {
        let mut l = pos.tri(t).map(|p| [side * p[0], p[1], p[2]].map(|v| (v * 1e4).round() as i64));
        l.sort_unstable();
        l
    };
    let crosses = |t: &[[i64; 3]; 3]| t.iter().any(|p| p[0] > 0) && t.iter().any(|p| p[0] < 0);
    let sides = (0..m.faces.faces()).filter(|f| matches!(m.of[*f as usize], FaceOf::Side { .. }));
    sides.flat_map(|f| m.faces.tris(f)).map(of).filter(|t| !crosses(t)).collect()
}

/// In the ship as drawn, and in a frame that is mirrored, where the rings go round the other way.
const FRAMES: [Mat4; 2] = [
    [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0],
    [-1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0],
];

#[test]
fn both_sides_of_a_half_are_parted_alike() {
    for (smooth, frame) in [false, true].into_iter().flat_map(|s| FRAMES.map(|f| (s, f))) {
        let f = FormDrawing { smooth, frame, ..sinking() };
        let m = closed(&f);
        let own = side_tris(&m, 1.0);
        assert!(own.len() > 40, "{}", own.len());
        assert_eq!(own, side_tris(&m, -1.0), "smooth: {smooth}, frame: {frame:?}");
        assert_eq!(own, side_tris(&closed(&whole(&f)), 1.0), "drawn whole, smooth: {smooth}, frame: {frame:?}");
    }
}

/// Every place on a form's sides is found on the face it is on, and stands there with its z out of the form.
#[track_caller]
fn found_on_its_faces(f: &FormDrawing) {
    let (m, skin) = (closed(f), Skin::of(f).unwrap());
    let pos = m.faces.shape.pos.view();
    for (i, of) in m.of.iter().enumerate() {
        let FaceOf::Side { .. } = of else { continue };
        for t in m.faces.tris(i as u32) {
            let p = pos.tri(t);
            let middle: Vec3 = std::array::from_fn(|k| (p[0][k] + p[1][k] + p[2][k]) / 3.0);
            let near = skin.nearest(&middle, 1.0).unwrap();
            assert!(near.far < 1e-5 && near.on == *of, "{middle:?}: {near:?}, smooth: {}", f.smooth);
            let FaceOf::Side { ring, side } = near.on else { panic!("{near:?}") };
            let on = skin.frame_on(ring as usize, near.t, side as usize, near.r).unwrap();
            assert!(distance(&[on[3], on[7], on[11]], &middle) < 1e-5, "{middle:?}: {on:?}");
            let out = tri_normal(&p.map(|p| *p));
            assert!(crate::vec3::dot(&[on[2], on[6], on[10]], &out) > 1.0 - 1e-6, "{middle:?}: {on:?}, {out:?}");
        }
    }
}

#[test]
fn a_place_on_a_form_is_found_on_the_faces_it_is_made_of() {
    for (smooth, frame) in [false, true].into_iter().flat_map(|s| FRAMES.map(|f| (s, f))) {
        found_on_its_faces(&FormDrawing { smooth, frame, ..sinking() });
    }
}

// ------------------------------------------------------------------ round corners between the sections

/// A smooth half with corners top, side, foot and keel. Each section: where it is, how high its top is, where its side is, and the radii of side and foot.
fn four(sections: [(f64, f64, [f64; 2], [f64; 2]); 3]) -> FormDrawing {
    let of = |(at, top, [w, z], [side, foot]): (f64, f64, [f64; 2], [f64; 2])| (at, [[0.0, top, 0.0], [w, z, side], [w - 2.0, -3.0, foot], [0.0, -5.0, 0.0]]);
    let all = sections.map(of);
    let mut f = drawn(Axis::Y, true, &all.each_ref().map(|(at, l)| (*at, &l[..])));
    f.corners = ["top", "side", "foot", "keel"].map(Text::from).to_vec();
    FormDrawing { smooth: true, ..f }
}
/// Its side is round in the first section, sharp in the next and round again.
fn round_and_sharp() -> FormDrawing {
    four([(0.0, 7.0, [10.0, 0.0], [1.0, 0.0]), (11.0, 9.0, [16.0, 2.0], [0.0, 0.0]), (16.0, 8.0, [14.0, 2.0], [1.0, 0.0])])
}
/// The radius of its foot in the second section is longer than the side it is on.
fn long_radius() -> FormDrawing {
    four([(0.0, 6.0, [14.0, -1.0], [0.5, 0.5]), (12.0, 7.0, [10.0, 1.0], [0.5, 9.0]), (14.0, 9.0, [11.0, 2.0], [0.5, 0.5])])
}

fn rounds(f: &FormDrawing) -> Rounds {
    clear_build(f).unwrap_or_else(|e| panic!("{}", e.message)).rounds
}

/// It is closed, its sections are where they were drawn, and between them every corner is on its curve.
#[track_caller]
fn clear_by_its_corners(f: &FormDrawing) {
    let m = closed(f);
    assert_eq!(rounds(f), Rounds::ByCorner);
    let (own, was) = (m.rings.iter().filter(|r| r.on == 0.0).flat_map(|r| &r.places), drawn_places(f));
    assert_eq!(own.clone().count(), was.len());
    assert!(own.zip(&was).all(|(p, q)| distance(p, q) < 1e-4));
    let at: Vec<f64> = f.sections.iter().map(|s| s.at).collect();
    let side = m.sides.iter().position(|id| *id == *"side").unwrap();
    for r in m.rings.iter().filter(|r| r.on > 0.0) {
        let on = [0, 2].map(|k| between(&at, &|i| f.sections[i].places[1][k], r.section as usize, r.on, true));
        assert!((r.sharp[side][0] - on[0]).abs() < 1e-9 && (r.sharp[side][2] - on[1]).abs() < 1e-9, "{r:?}");
    }
}

#[test]
fn a_corner_round_in_one_section_and_sharp_in_the_next_is_clear() {
    clear_by_its_corners(&round_and_sharp());
}

#[test]
fn a_radius_longer_than_its_side_is_clear() {
    clear_by_its_corners(&long_radius());
}

#[test]
fn a_hole_goes_by_its_corners_too() {
    let follow = FormHole { id: Text::from("bore"), mode: HoleMode::Follow, thickness: 0.1, corners: vec![], half: false, sections: vec![], extra: None };
    let around = FormDrawing { ends: FormEnds::None, holes: vec![follow.clone()], ..round_and_sharp() };
    clear_by_its_corners(&around);
    // A hole whose own corner is round here and sharp there, in a plain form.
    let plain: [[f64; 3]; 2] = [[20.0, -12.0, 0.0], [20.0, 12.0, 0.0]];
    let own = round_and_sharp();
    let hole = FormHole { mode: HoleMode::Custom, thickness: 0.5, corners: own.corners.clone(), half: true, sections: own.sections.clone(), ..follow };
    let f = FormDrawing { smooth: true, ends: FormEnds::None, holes: vec![hole], ..drawn(Axis::Y, true, &[(0.0, &plain), (11.0, &plain), (16.0, &plain)]) };
    assert!(closed(&f).of.iter().any(|x| matches!(x, FaceOf::HoleSide { .. })));
    assert_eq!(rounds(&f), Rounds::ByCorner);
}

#[test]
fn a_form_through_itself_names_its_corner() {
    // The back of a dish goes out through the side, low down, whatever its foot's radius is.
    let outer = |r: f64| [[5.0, 0.0, r], [5.0, 10.0, 0.0]];
    let (rim, back) = (|r: f64| [[4.0, 1.0, r], [2.0, 3.0, 0.0]], |r: f64| [[12.0, 1.0, r], [2.0, 3.0, 0.0]]);
    for (smooth, r) in [(false, 0.0), (true, 0.0), (true, 0.5)] {
        let mut f = FormDrawing { smooth, ..drawn(Axis::Y, true, &[(0.0, &outer(r)), (30.0, &outer(r)), (30.0, &rim(r)), (20.0, &back(r))]) };
        f.corners = ["foot", "roof"].map(Text::from).to_vec();
        let e = form_mesh(&f).err().unwrap_or_else(|| panic!("not refused")).message;
        assert!(e.contains("runs through itself near section 1, at corner 'foot', around (") && !e.contains("roof"), "{e}");
    }
}

#[test]
fn what_builds_today_is_the_same() {
    // A cockpit with a corner that is round in the middle alone, and a hull that narrows, with what they held before there was a second way to make them.
    let nose: [[f64; 3]; 5] = [[1.0, 2.0, 0.0], [3.0, 3.0, 0.0], [2.5, 5.0, 0.0], [3.0, 7.0, 0.0], [1.0, 8.0, 0.0]];
    let middle: [[f64; 3]; 5] = [[3.0, 0.0, 0.5], [7.0, 2.0, 0.5], [5.5, 5.0, 0.0], [7.0, 8.0, 1.0], [3.0, 11.0, 0.0]];
    let cockpit = drawn(Axis::Y, true, &[(0.0, &nose), (12.0, &middle), (30.0, &middle), (40.0, &nose)]);
    for (f, volume, tris) in [(cockpit, 4003.407214263522, 784), (sinking(), 52800.58441466022, 352)] {
        let f = FormDrawing { smooth: true, ..f };
        let m = closed(&f);
        assert_eq!((rounds(&f), m.faces.corners_len() / 3), (Rounds::ByPoint, tris));
        let is = signed_volume(&m.faces);
        assert!((is - volume).abs() < 1e-9 * volume, "{is} and not {volume}");
        // Each place between two sections is on the curve through its own places in all of them.
        let sections: Vec<&Vec<Vec3>> = m.rings.iter().filter(|r| r.on == 0.0).map(|r| &r.places).collect();
        let at: Vec<f64> = f.sections.iter().map(|s| s.at).collect();
        for r in m.rings.iter().filter(|r| r.on > 0.0) {
            for (j, p) in r.places.iter().enumerate() {
                let on = [0, 2].map(|k| between(&at, &|i| sections[i][j][k], r.section as usize, r.on, true));
                assert!((p[0] - on[0]).abs() < 1e-9 && (p[2] - on[1]).abs() < 1e-9, "place {j}: {p:?} and not {on:?}");
            }
        }
    }
}

#[test]
fn what_stands_on_the_form_stands_on_the_new_rings() {
    for f in [round_and_sharp(), long_radius()] {
        found_on_its_faces(&f);
        let (s, id) = ship(&f);
        assert_eq!((state(&s, id), rounds(&f)), (Some(FormState::Drawn), Rounds::ByCorner));
        // A small plate a hair over a side between two of the new rings.
        let m = closed(&f);
        let face = m.of.iter().position(|x| *x == FaceOf::Side { ring: 1, side: 0 }).unwrap() as u32;
        let t = m.faces.shape.pos.view().tri(m.faces.tris(face).start).map(|p| *p);
        let middle = scale(&add(&add(&t[0], &t[1]), &t[2]), 1.0 / 3.0);
        let over = scale(&tri_normal(&t), 0.02);
        let plate = t.map(|p| add(&add(&middle, &scale(&sub(&p, &middle), 0.5)), &over));
        // A polygon goes round the other way than a stored triangle.
        let (s, on) = with_faces(&s, &[vec![plate[0], plate[2], plate[1]]]);
        // The form two feet higher takes it along.
        let mut up = form(&s, id);
        up.sections.iter_mut().flat_map(|x| &mut x.places).for_each(|p| p[2] += 2.0);
        let now = then(&s, "setForm", vec![n(id.0), shape(&up)]);
        assert_eq!((state(&now, id), rounds(&up)), (Some(FormState::Drawn), Rounds::ByCorner));
        let (was, is) = (mesh(&s, on), mesh(&now, on));
        assert_eq!(was.corners_len(), is.corners_len());
        for (p, q) in was.shape.pos.view().iter().zip(is.shape.pos.view().iter()) {
            assert!(distance(&add(p, &[0.0, 0.0, 2.0]), q) < 1e-5, "{p:?}: {q:?}");
        }
    }
}

// ------------------------------------------------------------------ the point limit

/// Sections 4 ft apart, all alike and about round, the first `round` of their corners with a radius.
fn many(sections: usize, corners: usize, round: usize, half: bool, smooth: bool) -> FormDrawing {
    let turn = if half { PI } else { 2.0 * PI };
    let angle = |i: usize| turn * (i as f64 + 0.5) / corners as f64 - PI / 2.0;
    let l: Vec<[f64; 3]> = (0..corners).map(|i| [10.0 * cos(angle(i)), 10.0 * sin(angle(i)), if i < round { 0.2 } else { 0.0 }]).collect();
    let all: Vec<Section> = (0..sections).map(|s| (4.0 * s as f64, &l[..])).collect();
    FormDrawing { smooth, ..drawn(Axis::Y, half, &all) }
}

#[test]
fn too_many_points_says_how_many_fit() {
    let why = |f: &FormDrawing| form_mesh(f).err().unwrap_or_else(|| panic!("not refused")).message;
    let e = why(&many(30, 24, 5, true, true));
    let said = "its 30 sections of 88 points each make 10,560 points with the rings between them, and a form can have 8,192. 23 such sections fit, or these 30 with 2 round corners a side in place of 5";
    assert!(e.ends_with(said), "{e}");
    closed(&many(23, 24, 5, true, true));
    closed(&many(30, 24, 2, true, true));
    // No more than that would.
    why(&many(24, 24, 5, true, true));
    why(&many(30, 24, 3, true, true));

    // With no round corner to give up.
    let e = why(&many(60, 40, 0, false, true));
    assert!(e.ends_with("make 9,600 points with the rings between them, and a form can have 8,192. 51 such sections fit, or these 60 with 34 corners in place of 40"), "{e}");
    closed(&many(51, 40, 0, false, true));
    closed(&many(60, 34, 0, false, true));

    // Too many in one section, however few sections there are.
    let e = why(&many(2, 200, 20, true, false));
    assert!(e.ends_with("its 2 sections have 560 points each, and a section can have 512. These 2 fit with 14 round corners a side in place of 20"), "{e}");
    closed(&many(2, 200, 14, true, false));
}
