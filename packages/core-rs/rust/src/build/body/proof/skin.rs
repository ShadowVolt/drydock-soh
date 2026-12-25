// SPDX-License-Identifier: MIT
//! The curves, patches and faces of a body (curve.rs, patch.rs, skin.rs): Task 2.

use super::super::curve::{at, curve, is_straight};
use super::super::net::Net;
use super::super::patch::{kind_of, on_rim, patch, AreaKind};
use super::super::skin::{short_way, skin, spot_on, Skin, Surface};
use super::{area_of, box_of, line_of, made, rings, smooth_hull};
use crate::companion::body::BodyDrawing;
use crate::geometry::normals::fallback_min_dot;
use crate::geometry::voids::open_edges;
use crate::model::mat4::{apply_point, Mat4};
use crate::vec3::{add, cross, distance, dot, length, lerp, newell, scale, sub, unit_recip_or_zero as unit, Vec3};

const SHARES: [f64; 9] = [0.0, 0.13, 0.25, 0.4, 0.5, 0.61, 0.75, 0.9, 1.0];

fn net(b: &BodyDrawing) -> Net<'_> {
    Net::of(b).unwrap_or_else(|e| panic!("{}", e.message))
}

fn skinned(b: &BodyDrawing) -> Skin {
    skin(b).unwrap_or_else(|e| panic!("{}", e.message))
}

/// Each stored triangle with its area, its corners counterclockwise from outside, and their normals.
fn triangles(s: &Skin) -> Vec<(u32, [Vec3; 3], [Vec3; 3])> {
    let (pos, nrm) = (s.faces.shape.pos.view(), s.faces.nrm.view());
    let turned = |t: [&Vec3; 3]| [*t[0], *t[2], *t[1]];
    s.of.iter().enumerate().flat_map(|(f, of)| s.faces.tris(f as u32).map(move |t| (of.area, turned(pos.tri(t)), turned(nrm.tri(t))))).collect()
}

fn degrees(a: &Vec3, b: &Vec3) -> f64 {
    length(&cross(a, b)).atan2(dot(a, b)).to_degrees()
}

/// Closed, no face turned over as seen from a place inside, and every normal of length 1 and on its face's own side.
fn is_sound(s: &Skin, inside: Vec3, what: &str) {
    assert_eq!(s.of.len(), s.faces.faces() as usize, "{what}");
    assert!(open_edges(&s.faces).is_empty(), "{what}: open");
    for (area, t, lit) in triangles(s) {
        let n = unit(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0])));
        assert!(dot(&n, &sub(&t[0], &inside)) > 0.0, "{what}: a face of area {area} is turned over at {t:?}");
        assert!(lit.iter().all(|l| (length(l) - 1.0).abs() < 1e-9 && dot(l, &n) >= fallback_min_dot() - 1e-9), "{what}: {lit:?}");
    }
}

/// The two numbers on an area of the place at `t` of a line beside it, from the line's first end on.
fn on_line(n: &Net, area: u32, line: u32, t: f64) -> [f64; 2] {
    let sides = n.sides(area);
    let (k, i) = sides.iter().enumerate().find_map(|(k, s)| s.iter().position(|l| *l == line).map(|i| (k, i))).unwrap_or_else(|| panic!("line {line} isn't beside area {area}"));
    let shares = n.shares(&sides[k]);
    let t = if n.goes_along(area, line) { t } else { 1.0 - t };
    on_rim(k, shares[i] + t * (shares[i + 1] - shares[i]))
}

/// A box of three rings of four, its long edges hard, the middle ring as wide and as high as it is told.
fn box_with_a_ring(wide: f64, high: f64) -> BodyDrawing {
    let mut b = rings(4, &[[0.0, 6.0, 4.0], [12.0, wide, high], [24.0, 6.0, 4.0]]);
    b.lines.iter_mut().for_each(|l| l.hard |= l.ends[0].abs_diff(l.ends[1]) == 4);
    b
}

/// A round hull of two bays whose second has, on one side, a line more: it begins on the ring between them, `share` of the way from one point to the next, where the ring turns by
/// so many degrees.
fn split_bay(share: f64, turn: f64) -> BodyDrawing {
    let whole = rings(8, &[[0.0, 5.0, 5.0], [8.0, 6.0, 6.0], [16.0, 5.0, 5.0]]);
    let mut at: Vec<Vec3> = whole.points.iter().map(|p| p.at).collect();
    for (p, q) in [(8, 9), (16, 17)] {
        let (a, b) = (at[p], at[q]);
        let m = lerp(&a, &b, share);
        let out = unit(&[m[0], 0.0, m[2]]);
        at.push(add(&m, &scale(&out, turn.to_radians() * share * (1.0 - share) * distance(&a, &b))));
    }
    let mut all: Vec<Vec<u32>> = whole.areas.iter().map(|a| a.ring.iter().map(|p| p - 1).collect()).collect();
    all[0] = vec![1, 0, 8, 24, 9];
    all[8] = vec![24, 8, 16, 25];
    let i = all[17].iter().position(|p| *p == 17).unwrap();
    all[17].insert(i + 1, 25);
    all.push(vec![9, 24, 25, 17]);
    made(&at, &all.iter().map(|r| &r[..]).collect::<Vec<_>>(), |p, q| q < 8 || (p >= 16 && p != 24))
}

/// A dome on a round foot: five lines meet at its top, three at every second point of its rim.
fn dome() -> BodyDrawing {
    let ring = |z: f64| (0..10).map(move |k| {
        let (a, r) = (f64::from(k) * std::f64::consts::TAU / 10.0, if k % 2 == 0 { 5.0 } else { 4.6 });
        [r * a.cos(), r * a.sin(), z]
    });
    let mut at: Vec<Vec3> = ring(0.0).chain(ring(4.0)).collect();
    at.push([0.0, 0.0, 6.5]);
    let mut all: Vec<Vec<u32>> = (0..10).map(|k| vec![k, (k + 1) % 10, 10 + (k + 1) % 10, 10 + k]).collect();
    all.extend((0..5).map(|k| vec![20, 10 + (2 * k + 9) % 10, 10 + 2 * k, 11 + 2 * k]));
    all.push((0..10).rev().collect());
    made(&at, &all.iter().map(|r| &r[..]).collect::<Vec<_>>(), |_, q| q < 10)
}

// ------------------------------------------------------------------ flat, and straight across

#[test]
fn a_fresh_box_is_six_flat_faces() {
    // Also one that stands askew: turned by a third of a right angle about z, and moved.
    let (c, s) = (0.75f64.sqrt(), 0.5);
    let askew: Mat4 = [c, -s, 0.0, 40.0, s, c, 0.0, -7.0, 0.0, 0.0, 1.0, 3.0, 0.0, 0.0, 0.0, 1.0];
    for frame in [None, Some(askew)] {
        let mut b = box_of([-3.0, -8.0, 0.0], [3.0, 8.0, 5.0]);
        b.frame = frame.unwrap_or(b.frame);
        assert!(b.areas.iter().all(|a| kind_of(&net(&b), a.id) == AreaKind::Flat));
        let s = skinned(&b);
        is_sound(&s, apply_point(&b.frame, &[0.0, 0.0, 2.5]), "a box");
        assert_eq!((s.faces.faces(), s.faces.groups.is_none()), (6, true));
        for (area, t, lit) in triangles(&s) {
            let ring: Vec<Vec3> = b.areas.iter().find(|a| a.id == area).unwrap().ring.iter().map(|p| apply_point(&b.frame, &net(&b).at(*p))).collect();
            let n = unit(&newell(&ring));
            assert!(t.iter().all(|p| dot(&sub(p, &ring[0]), &n).abs() < 1e-9), "area {area}");
            assert!(lit.iter().all(|l| distance(l, &n) < 1e-9), "area {area}");
        }
        // Each line is drawn from point to point.
        assert!(s.lines.iter().all(|l| l.1.len() == 2));
    }
}

#[test]
fn straight_across_means_straight() {
    let b = box_with_a_ring(8.4, 5.2);
    let n = net(&b);
    let s = skinned(&b);
    is_sound(&s, [0.0, 12.0, 0.0], "a ring pulled out");
    let mut seen = 0;
    for a in b.areas.iter().filter(|a| kind_of(&n, a.id) == AreaKind::OneWay) {
        seen += 1;
        let across_u = n.sides(a.id)[0].iter().all(|l| is_straight(&n, *l));
        let surface = Surface::of(&n, a.id).unwrap();
        for t in SHARES {
            let place = |x: f64| surface.spot(if across_u { [x, t] } else { [t, x] }).at;
            let (p, q) = (place(0.0), place(1.0));
            let d = unit(&sub(&q, &p));
            for x in SHARES {
                let r = sub(&place(x), &p);
                assert!(distance(&r, &scale(&d, dot(&r, &d))) < 1e-6, "area {} at {t}, {x}", a.id);
            }
        }
        // One step across: no face has a corner between the two sides.
        for f in s.of.iter().filter(|f| f.area == a.id) {
            assert!(f.uv.iter().map(|uv| uv[usize::from(!across_u)]).all(|x| x == 0.0 || x == 1.0), "{f:?}");
        }
    }
    assert_eq!(seen, 8);
}

#[test]
fn an_outline_flat_to_a_thousandth_is_one_face() {
    // A wall with five corners, one of them a little out of its plane, and then too far.
    for (off, kind) in [(0.0009, AreaKind::Flat), (0.05, AreaKind::Smooth)] {
        let at = [[0.0, 0.0, 0.0], [6.0, 0.0, 0.0], [6.0, 0.0, 4.0], [3.0, -off, 6.0], [0.0, 0.0, 4.0]];
        let back = at.map(|p| [p[0], 5.0, p[2]]);
        let places: Vec<Vec3> = at.iter().chain(&back).copied().collect();
        let all: [&[u32]; 7] = [&[0, 1, 2, 3, 4], &[9, 8, 7, 6, 5], &[0, 5, 6, 1], &[1, 6, 7, 2], &[2, 7, 8, 3], &[3, 8, 9, 4], &[4, 9, 5, 0]];
        let b = made(&places, &all, |_, _| true);
        assert_eq!(kind_of(&net(&b), area_of(&b, 0)), kind, "{off}");
        let s = skinned(&b);
        is_sound(&s, [3.0, 2.5, 2.0], "a wall with five corners");
        // Its three triangles are one face, or none of them is another's.
        let mine: Vec<u32> = (0..s.faces.faces()).filter(|f| s.of[*f as usize].area == area_of(&b, 0)).collect();
        let one = s.faces.groups.as_ref().is_some_and(|g| mine.iter().all(|f| g.of[*f as usize] == mine[0]));
        assert_eq!((mine.len(), one), (3, kind == AreaKind::Flat), "{off}");
    }
}

// ------------------------------------------------------------------ curves

#[test]
fn a_cylinder_from_four_points_is_round() {
    let b = rings(4, &[[0.0, 3.0, 3.0], [5.0, 3.0, 3.0], [10.0, 3.0, 3.0]]);
    let n = net(&b);
    let ends = [area_of(&b, 8), area_of(&b, 9)];
    for a in b.areas.iter().filter(|a| !ends.contains(&a.id)) {
        assert_eq!(kind_of(&n, a.id), AreaKind::OneWay);
        let surface = Surface::of(&n, a.id).unwrap();
        for uv in SHARES.iter().flat_map(|u| SHARES.map(|v| [*u, v])) {
            let s = surface.spot(uv);
            let r = length(&[s.at[0], 0.0, s.at[2]]);
            assert!((r / 3.0 - 1.0).abs() < 5e-4, "{r} at {uv:?}");
            assert!(degrees(&s.normal, &unit(&[s.at[0], 0.0, s.at[2]])) < 1.0, "{uv:?}");
        }
    }
    // Twelve steps a quarter, each a flat face of four corners; each end one face.
    let s = skinned(&b);
    is_sound(&s, [0.0, 5.0, 0.0], "a cylinder");
    let of = |a: u32| (0..s.faces.faces()).filter(|f| s.of[*f as usize].area == a).collect::<Vec<_>>();
    for a in &b.areas {
        let mine = of(a.id);
        if ends.contains(&a.id) {
            let g = s.faces.groups.as_ref().unwrap();
            assert!(mine.len() == 46 && mine.iter().all(|f| g.of[*f as usize] == mine[0]));
        } else {
            assert!(mine.len() == 12 && mine.iter().all(|f| s.faces.kind(*f) == 2), "area {}: {}", a.id, mine.len());
        }
    }
}

#[test]
fn a_straight_run_before_a_bend_stays_straight() {
    let b = rings(4, &[[0.0, 3.0, 3.0], [10.0, 3.0, 3.0], [20.0, 3.0, 3.0], [30.0, 1.0, 1.0]]);
    let n = net(&b);
    let off = |p: u32| {
        let c = curve(&n, line_of(&b, p, p + 4), p + 1);
        let (long, d) = (distance(&c[0], &c[3]), unit(&sub(&c[3], &c[0])));
        SHARES.iter().map(|t| sub(&at(&c, *t), &c[0])).map(|r| distance(&r, &scale(&d, dot(&r, &d)))).fold(0.0, f64::max) / long
    };
    for p in 0..4 {
        assert!(off(p) < 1e-3, "the first stretch: {}", off(p));
        // The one before the bend gives way a little, and the bend itself is in the last.
        assert!(off(p + 4) < 1e-2 && off(p + 8) > off(p + 4), "{} {}", off(p + 4), off(p + 8));
    }
}

#[test]
fn a_line_goes_on_smoothly_from_one_with_handles() {
    let mut b = smooth_hull();
    let (l, next) = (line_of(&b, 16, 24), line_of(&b, 8, 16));
    let up = [0.3, 2.0, 1.5];
    b.lines.iter_mut().filter(|x| x.id == l).for_each(|x| x.handles = Some([up, [0.0, -2.0, 0.5]]));
    let n = net(&b);
    assert_eq!(curve(&n, l, 17)[1], add(&n.at(17), &up));
    let c = curve(&n, next, 17);
    assert!(degrees(&sub(&c[1], &c[0]), &scale(&up, -1.0)) < 1e-6);
    // The same curve from either end.
    let mut back = curve(&n, next, 9);
    back.reverse();
    assert_eq!(c, back);
}

// ------------------------------------------------------------------ no edge across a soft line

#[test]
fn no_edge_shows_across_a_soft_line() {
    let b = smooth_hull();
    let n = net(&b);
    let s = skinned(&b);
    is_sound(&s, [0.0, 18.0, 0.0], "a smooth hull");
    let tris = triangles(&s);
    let mut turns = vec![];
    for l in b.lines.iter().filter(|l| !n.is_hard(l.id)) {
        let beside = n.beside(l.id);
        for t in [0.15, 0.35, 0.5, 0.65, 0.85] {
            let [p, q] = [0, 1].map(|k| spot_on(&n, beside[k], on_line(&n, beside[k], l.id, t)).unwrap());
            assert!(distance(&p.at, &q.at) < 1e-9);
            turns.push(degrees(&p.normal, &q.normal));
        }
        // What is stored is the same on both sides, at the places between and at the points.
        for p in &s.lines.iter().find(|x| x.0 == l.id).unwrap().1 {
            let lit: Vec<Vec3> = tris.iter().filter(|t| beside.contains(&t.0)).flat_map(|t| (0..3).filter(|k| t.1[*k] == *p).map(|k| t.2[k])).collect();
            assert!(lit.len() >= 2 && lit.iter().all(|x| *x == lit[0]), "line {} at {p:?}: {lit:?}", l.id);
        }
    }
    turns.sort_by(f64::total_cmp);
    let (most, nine) = (turns[turns.len() - 1], turns[turns.len() * 9 / 10]);
    assert!(nine < 3.0 && most < 15.0, "nine tenths under {nine}, most {most}");
}

#[test]
fn a_box_made_smooth_is_even() {
    let mut b = box_of([-4.0, -12.0, -3.0], [4.0, 12.0, 3.0]);
    b.lines.iter_mut().for_each(|l| l.hard = false);
    let s = skinned(&b);
    is_sound(&s, [0.0; 3], "a box made smooth");
    let all: Vec<Vec3> = s.faces.shape.pos.view().iter().copied().collect();
    for k in 0..3 {
        for p in &all {
            let mut q = *p;
            q[k] = -q[k];
            assert!(all.iter().any(|r| distance(r, &q) < 1e-6), "{p:?} has no image across {k}");
        }
    }
    // It swells, and its points stay where they are.
    assert!(all.iter().any(|p| p[2] > 3.1) && b.points.iter().all(|p| all.contains(&p.at)));
}

// ------------------------------------------------------------------ what the proof page didn't have

#[test]
fn three_and_five_lines_at_a_point() {
    let b = dome();
    let n = net(&b);
    assert_eq!((n.lines_at(21).len(), n.lines_at(11).len(), n.lines_at(12).len()), (5, 3, 4));
    let s = skinned(&b);
    is_sound(&s, [0.0, 0.0, 1.0], "a dome");
    // All lines leave such a point in one plane, and the skin faces square to it.
    for p in [21, 11] {
        let ways: Vec<Vec3> = n.lines_at(p).iter().map(|l| curve(&n, *l, p)).map(|c| unit(&sub(&c[1], &c[0]))).collect();
        let square = unit(&cross(&ways[0], &ways[1]));
        assert!(ways.iter().all(|w| dot(w, &square).abs() < 1e-9), "{ways:?}");
        let lit: Vec<Vec3> = triangles(&s).iter().flat_map(|t| (0..3).filter(|k| t.1[*k] == n.at(p)).map(|k| t.2[k]).collect::<Vec<_>>()).collect();
        assert!(!lit.is_empty() && lit.iter().all(|l| 1.0 - dot(l, &square).abs() < 1e-9), "{lit:?}");
    }
}

#[test]
fn an_area_with_two_lines_on_one_side() {
    for share in [0.5, 0.2] {
        let b = split_bay(share, 6.0);
        let n = net(&b);
        let area = area_of(&b, 0);
        let sides = n.sides(area);
        assert_eq!((sides.len(), sides.iter().filter(|s| s.len() == 2).count()), (4, 1));
        is_sound(&skinned(&b), [0.0, 8.0, 0.0], "two lines on one side");
        // The skin lies on both of them.
        for l in [line_of(&b, 8, 24), line_of(&b, 9, 24)] {
            let c = curve(&n, l, n.line_by(l).unwrap().ends[0]);
            for t in SHARES {
                assert!(distance(&spot_on(&n, area, on_line(&n, area, l, t)).unwrap().at, &at(&c, t)) < 1e-9, "line {l} at {t}");
            }
        }
        // And leaves the side across from it alone.
        let l = line_of(&b, 0, 1);
        let c = curve(&n, l, n.line_by(l).unwrap().ends[0]);
        assert!(SHARES.iter().all(|t| distance(&spot_on(&n, area, on_line(&n, area, l, *t)).unwrap().at, &at(&c, *t)) < 1e-9));
    }
}

#[test]
fn crowded_points_do_not_fold() {
    // In line, as good as in line, and close to the next point.
    for (share, turn) in [(0.5, 0.0), (0.5, 5.0), (0.1, 0.0), (0.1, 5.0), (0.9, 5.0)] {
        let b = split_bay(share, turn);
        is_sound(&skinned(&b), [0.0, 8.0, 0.0], &format!("a corner of {} degrees, {share} of the way", 180.0 - turn));
    }
    // On the hard edge of a box: a face with a corner of 180 degrees, and one of 175.
    for down in [0.0, 6.0 * 2.5f64.to_radians().tan() / 2.0] {
        let whole = box_of([-3.0, -3.0, -3.0], [3.0; 3]);
        let mut at: Vec<Vec3> = whole.points.iter().map(|p| p.at).collect();
        at.push([0.0, -3.0, -3.0 - down]);
        let b = made(&at, &[&[0, 3, 2, 1, 8], &[4, 5, 6, 7], &[0, 8, 1, 5, 4], &[1, 2, 6, 5], &[2, 3, 7, 6], &[3, 0, 4, 7]], |_, _| true);
        is_sound(&skinned(&b), [0.0; 3], "a point on an edge");
    }
}

#[test]
fn steps_that_differ_stay_closed() {
    let mut b = smooth_hull();
    let (along, round) = (line_of(&b, 16, 24), line_of(&b, 17, 18));
    for l in &mut b.lines {
        l.steps = if l.id == along { Some(9) } else if l.id == round { Some(1) } else { None };
    }
    let n = net(&b);
    let s = skinned(&b);
    is_sound(&s, [0.0, 18.0, 0.0], "steps that differ");
    let steps = |l: u32| s.lines.iter().find(|x| x.0 == l).unwrap().1.len() - 1;
    // What was typed holds, and the lines across from it are divided no less.
    assert_eq!((steps(along), steps(round), steps(line_of(&b, 17, 25)), steps(line_of(&b, 23, 31))), (9, 1, 9, 9));
    assert!(n.beside(round).iter().all(|a| s.of.iter().any(|f| f.area == *a && f.uv[2] == f.uv[3])));
    // Also beside an area that is straight across, and beside a flat one.
    let mut b = box_with_a_ring(8.4, 5.2);
    let (rim, ring) = (line_of(&b, 0, 1), line_of(&b, 5, 6));
    b.lines.iter_mut().filter(|l| l.id == rim || l.id == ring).for_each(|l| l.steps = Some(4));
    is_sound(&skinned(&b), [0.0, 12.0, 0.0], "a straight side with steps");
}

#[test]
fn an_edge_fades_out_and_leaves_the_flat_sides_alone() {
    // A square hull with hard edges, whose nose is smooth from the third ring on.
    let mut b = rings(4, &[[0.0, 11.6, 9.3], [35.0, 14.0, 9.3], [70.0, 11.6, 9.3], [95.0, 6.0, 5.0]]);
    b.lines.iter_mut().for_each(|l| l.hard = l.ends[1] <= 4 || (l.ends[0].abs_diff(l.ends[1]) == 4 && l.ends[0] <= 8));
    let n = net(&b);
    let s = skinned(&b);
    is_sound(&s, [0.0, 45.0, 0.0], "a smooth nose");
    let all = triangles(&s);
    // The bay behind the nose is straight across still, and every corner of it is lit as it lies, at the ring too.
    for a in &b.areas[4..8] {
        assert!(kind_of(&n, a.id) != AreaKind::Smooth, "area {}", a.id);
        for (_, t, lit) in all.iter().filter(|t| t.0 == a.id) {
            let own = unit(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0])));
            assert!(lit.iter().all(|l| degrees(l, &own) < 5.0), "area {}: {lit:?} on {own:?}", a.id);
        }
    }
    // At the edge's end the two sides of the nose are lit apart, and farther on as one.
    let edge = line_of(&b, 8, 12);
    let places = &s.lines.iter().find(|l| l.0 == edge).unwrap().1;
    let apart = |p: &Vec3| {
        let lit: Vec<Vec3> = all.iter().filter(|t| n.beside(edge).contains(&t.0)).flat_map(|t| (0..3).filter(|k| t.1[*k] == *p).map(|k| t.2[k])).collect();
        lit.iter().map(|l| degrees(l, &lit[0])).fold(0.0, f64::max)
    };
    assert!(apart(&places[0]) > 80.0 && apart(&places[places.len() / 2]) < 1e-3, "{} {}", apart(&places[0]), apart(&places[places.len() / 2]));
}

/// A hull with sharp edges and a square end made smooth: its deck and side are straight across where the smooth part begins, and bulge right after.
fn square_nose() -> BodyDrawing {
    let at = [[-45.9, 13.1, 6.56], [0.0, 19.7, 6.56], [28.5, 16.9, 6.56], [45.9, 5.9, 2.95]];
    let places: Vec<Vec3> = at.iter().flat_map(|[y, w, h]| [[-w, *y, -h], [*w, *y, -h], [*w, *y, *h], [-w, *y, *h]]).collect();
    let mut faces: Vec<Vec<u32>> = vec![vec![0, 1, 2, 3], vec![15, 14, 13, 12]];
    faces.extend((0..3u32).flat_map(|i| (0..4u32).map(move |k| vec![4 * i + k, 4 * i + 4 + k, 4 * i + 4 + (k + 1) % 4, 4 * i + (k + 1) % 4])));
    let faces: Vec<&[u32]> = faces.iter().map(|f| &f[..]).collect();
    // Hard: the back's rim and the edges along the hull up to the last ring.
    made(&places, &faces, |p, q| p.max(q) < 4 || (p.max(q) < 12 && p % 4 == q % 4))
}

#[test]
fn faces_stay_near_the_curve_in_the_middle_of_an_area_too() {
    let b = square_nose();
    let (n, s) = (net(&b), skinned(&b));
    is_sound(&s, [0.0; 3], "a square nose");
    let mut worst = (0.0, 0);
    for (area, t, _) in triangles(&s) {
        if kind_of(&n, area) != AreaKind::Smooth {
            continue;
        }
        let surface = Surface::of(&n, area).unwrap();
        let mid: Vec3 = std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
        let far = super::building::off(&surface, &mid);
        if far > worst.0 {
            worst = (far, area);
        }
    }
    assert!(worst.0 < 0.25, "{worst:?}, {} faces", s.of.len());
}

#[test]
fn a_long_side_swells_and_does_not_fold() {
    // A box 28 m long, and wider by 2 m in its middle.
    let b = rings(4, &[[0.0, 18.6, 9.3], [46.0, 27.9, 9.3], [92.0, 18.6, 9.3]]);
    let n = net(&b);
    let s = skinned(&b);
    is_sound(&s, [0.0, 46.0, 0.0], "a long side");
    for (id, at_) in &s.lines {
        let l = n.line_by(*id).unwrap();
        let c = curve(&n, *id, l.ends[0]);
        let k = at_.len() - 1;
        for (i, w) in at_.windows(2).enumerate() {
            let off = distance(&at(&c, (i as f64 + 0.5) / k as f64), &lerp(&w[0], &w[1], 0.5));
            let long = distance(&w[0], &w[1]);
            assert!(off < 0.1 || long < 13.0, "line {id}: a piece of {long} is {off} off its curve");
        }
        if l.ends[0].abs_diff(l.ends[1]) == 4 {
            assert!(k >= 4, "line {id}: {k}");
        }
    }
}

#[test]
fn what_no_line_changed_for_stays_as_it_was_divided() {
    let was = smooth_hull();
    let mut b = was.clone();
    b.points[41].at[2] += 1.0;
    let (n, m, s, t) = (net(&was), net(&b), skinned(&was), skinned(&b));
    let far: Vec<u32> = was.areas.iter().map(|a| a.id).filter(|a| n.lines_of(*a).iter().all(|l| curve(&n, *l, n.line_by(*l).unwrap().ends[0]) == curve(&m, *l, m.line_by(*l).unwrap().ends[0]))).collect();
    // An area leans on those beside it, and its middle has a say in how its own lines are divided: so what changed reaches two areas far.
    let mut near: Vec<u32> = was.areas.iter().map(|a| a.id).filter(|a| !far.contains(a)).collect();
    for _ in 0..2 {
        near = near.iter().flat_map(|a| n.lines_of(*a)).flat_map(|l| n.beside(l).to_vec()).collect();
        near.sort_unstable();
        near.dedup();
    }
    let far: Vec<u32> = far.into_iter().filter(|a| !near.contains(a)).collect();
    assert!(far.len() >= 8, "{}", far.len());
    let of = |s: &Skin| triangles(s).into_iter().filter(|t| far.contains(&t.0)).map(|t| (t.0, t.1)).collect::<Vec<_>>();
    // Beside what changed a patch may lean on its neighbor; the places on the lines are the same.
    assert_eq!(of(&s).len(), of(&t).len());
    for (p, q) in s.lines.iter().zip(&t.lines) {
        assert!(!n.beside(p.0).iter().all(|a| far.contains(a)) || p == q, "line {}", p.0);
    }
    // Scaled as a whole it is divided as it was.
    let twice: Mat4 = [1.7, 0.0, 0.0, 0.0, 0.0, 1.7, 0.0, 0.0, 0.0, 0.0, 1.7, 0.0, 0.0, 0.0, 0.0, 1.0];
    assert!(skinned(&BodyDrawing { frame: twice, ..was }).lines.iter().zip(&s.lines).all(|(a, b)| a.1.len() == b.1.len()));
}

#[test]
fn a_cone_goes_to_its_tip() {
    let at = [[3.0, 0.0, 0.0], [0.0, 3.0, 0.0], [-3.0, 0.0, 0.0], [0.0, -3.0, 0.0], [0.0, 0.0, 5.0]];
    let mut b = made(&at, &[&[0, 1, 4], &[1, 2, 4], &[2, 3, 4], &[3, 0, 4], &[3, 2, 1, 0]], |_, q| q < 4);
    b.points[4].corner = true;
    for steps in [None, Some(3)] {
        b.lines.iter_mut().filter(|l| l.ends == [1, 5]).for_each(|l| l.steps = steps);
        let n = net(&b);
        for a in &b.areas[..4] {
            assert_eq!(kind_of(&n, a.id), AreaKind::OneWay);
            let surface = Surface::of(&n, a.id).unwrap();
            for uv in SHARES.iter().flat_map(|u| SHARES.map(|v| [*u, v])) {
                let p = surface.spot(uv);
                assert!((length(&[p.at[0], p.at[1], 0.0]) - 3.0 * (1.0 - uv[1])).abs() < 2e-3 && (p.at[2] - 5.0 * uv[1]).abs() < 1e-9, "{uv:?}: {:?}", p.at);
                // Square to the cone, at the tip too.
                assert!((p.normal[2] - 3.0 / 34.0f64.sqrt()).abs() < 0.02, "{uv:?}: {:?}", p.normal);
            }
        }
        let s = skinned(&b);
        is_sound(&s, [0.0, 0.0, 1.0], "a cone");
        if steps.is_none() {
            assert_eq!(s.of.iter().filter(|f| f.area != area_of(&b, 4)).count(), 48);
        }
    }
}

#[test]
fn a_flat_outline_that_crosses_itself_is_refused_in_words() {
    let mut b = split_bay(0.5, 0.0);
    // A point of the end, which has nine, pulled in its plane through the far side.
    let p = b.points.iter_mut().find(|p| p.id == 20).unwrap();
    p.at = [-p.at[0] * 1.5, p.at[1], -p.at[2] * 1.5];
    let said = skin(&b).err().map(|e| e.message).unwrap_or_default();
    assert!(said.contains("crosses itself") && said.contains("move its points"), "\"{said}\"");
}

// ------------------------------------------------------------------ patches

#[test]
fn a_patch_cut_in_two_is_the_same_surface() {
    let b = smooth_hull();
    let whole = patch(&net(&b), area_of(&b, 18)).unwrap();
    for t in [0.5, 0.2] {
        let ([left, right], [low, high]) = (whole.cut(true, t), whole.cut(false, t));
        for (u, v) in SHARES.iter().flat_map(|u| SHARES.map(|v| (*u, v))) {
            for (part, of) in [(left.spot(u, v), [u * t, v]), (right.spot(u, v), [t + u * (1.0 - t), v]), (low.spot(u, v), [u, v * t]), (high.spot(u, v), [u, t + v * (1.0 - t)])] {
                let there = whole.spot(of[0], of[1]);
                assert!(distance(&part.at, &there.at) < 1e-9 && degrees(&part.normal, &there.normal) < 1e-5, "{u} {v} at {t}");
            }
        }
    }
    // An end of the hull has one side, and is no patch.
    assert!(patch(&net(&b), area_of(&b, 40)).is_err_and(|e| e.message.contains("a patch takes four")));
}

#[test]
fn what_holds_one_area_moves_no_other() {
    let was = smooth_hull();
    let mut b = was.clone();
    let held = area_of(&b, 18);
    let by = [[0.0, 0.0, 0.4], [0.1, 0.0, 0.0], [0.0; 3], [0.0, -0.2, 0.0]];
    b.areas[18].inner = Some(by);
    let (n, m) = (net(&was), net(&b));
    for a in &was.areas[..40] {
        let (p, q) = (patch(&n, a.id).unwrap(), patch(&m, a.id).unwrap());
        if a.id != held {
            assert_eq!(p, q, "area {}", a.id);
            continue;
        }
        for ([r, c], by) in [[1, 1], [1, 2], [2, 2], [2, 1]].into_iter().zip(by) {
            assert!(distance(&q.at[r][c], &add(&p.at[r][c], &by)) < 1e-12);
        }
    }
}

#[test]
fn a_box_that_was_given_its_size_bends_in_its_own_proportions() {
    use super::super::net::{placed, unstretched};
    // Two meters each way, then 8 by 28 by 4: as Add and the size fields leave it.
    let frame: Mat4 = [4.0, 0.0, 0.0, 1.0, 0.0, 14.0, 0.0, 2.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 1.0];
    let b = BodyDrawing { frame, ..box_of([-3.28; 3], [3.28; 3]) };
    let own = unstretched(&b).unwrap().unwrap();
    assert_eq!(own.frame, [1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 2.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
    assert_eq!(placed(&own).unwrap().points, placed(&b).unwrap().points);
    // One that bends keeps the shape it was stretched to.
    assert!(unstretched(&BodyDrawing { frame, ..smooth_hull() }).unwrap().is_none());
}

#[test]
fn a_body_keeps_its_shape_in_any_frame() {
    // Longer, on the other side of the ship, and off to one side.
    let across: Mat4 = [-1.0, 0.0, 0.0, 7.0, 0.0, 3.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.1, 0.0, 0.0, 0.0, 1.0];
    let own = smooth_hull();
    let here = super::super::net::placed(&BodyDrawing { frame: across, ..own.clone() }).unwrap();
    let (n, m) = (net(&own), net(&here));
    for l in &own.lines {
        let (c, d) = (curve(&n, l.id, l.ends[0]), curve(&m, l.id, l.ends[0]));
        assert!(c.iter().zip(&d).all(|(p, q)| distance(&apply_point(&across, p), q) < 1e-9), "line {}", l.id);
    }
    for a in &own.areas[..40] {
        let (p, q) = (patch(&n, a.id).unwrap(), patch(&m, a.id).unwrap());
        let there: Vec<Vec3> = q.at.iter().flatten().copied().collect();
        assert!(p.at.iter().flatten().all(|p| there.iter().any(|q| distance(&apply_point(&across, p), q) < 1e-9)), "area {}", a.id);
    }
    // Its faces look outward, whether it is asked for as it is stored or as it is in the ship.
    let (s, t) = (skinned(&BodyDrawing { frame: across, ..own }), skinned(&here));
    is_sound(&s, apply_point(&across, &[0.0, 18.0, 0.0]), "a mirrored hull");
    same_bytes(&s, &t);
}

#[test]
fn the_shorter_way_and_the_lowest_id() {
    let square = [[0.0; 3], [2.0, 0.0, 0.0], [2.0, 2.0, 0.0], [0.0, 2.0, 0.0]];
    assert!(short_way(&square, &[4, 9, 7, 5]) && !short_way(&square, &[4, 9, 7, 3]));
    let mut wide = square;
    wide[2] = [3.0, 3.0, 0.0];
    assert!(!short_way(&wide, &[1, 9, 7, 5]));
}

#[test]
fn two_triangles_part_the_other_way_when_turned() {
    // A box with one corner pulled up: its top isn't level, and is two triangles of one face.
    let mut b = box_of([0.0; 3], [4.0, 6.0, 2.0]);
    b.points[6].at[2] = 3.0;
    let top = area_of(&b, 1);
    let mut cuts = vec![];
    for turned in [false, true] {
        b.areas[1].turned = turned;
        let s = skinned(&b);
        is_sound(&s, [2.0, 3.0, 1.0], "a corner pulled up");
        let t: Vec<[Vec3; 3]> = triangles(&s).into_iter().filter(|t| t.0 == top).map(|t| t.1).collect();
        assert_eq!(t.len(), 2);
        cuts.push(t[0].iter().filter(|p| t[1].contains(p)).copied().collect::<Vec<_>>());
    }
    // The shorter diagonal is the one that the pulled corner isn't on.
    assert!(!cuts[0].contains(&[4.0, 6.0, 3.0]) && cuts[1].contains(&[4.0, 6.0, 3.0]), "{cuts:?}");
}

// ------------------------------------------------------------------ the same again, and in time

fn same_bytes(a: &Skin, b: &Skin) {
    let bits = |s: &Skin| -> Vec<u64> {
        let uvs = (0..s.faces.corners_len() as u32).flat_map(|c| s.faces.uv.at(c));
        let of = s.of.iter().flat_map(|f| f.uv.into_iter().flatten());
        let lines = s.lines.iter().flat_map(|l| l.1.iter().flatten().copied());
        s.faces.shape.pos.view().iter().chain(s.faces.nrm.view().iter()).flatten().copied().chain(uvs).chain(of).chain(lines).map(f64::to_bits).collect()
    };
    assert_eq!(bits(a), bits(b));
    assert!(a.faces.shape.topo == b.faces.shape.topo && a.faces.groups == b.faces.groups);
    assert!(a.of.iter().zip(&b.of).all(|(a, b)| a.area == b.area));
}

#[test]
fn the_same_body_gives_the_same_bytes() {
    let one = smooth_hull();
    let mut other = one.clone();
    other.points[20].at[2] += 0.7;
    other.lines[30].hard = true;
    let (a, b, c) = (skinned(&one), skinned(&other), skinned(&one));
    same_bytes(&a, &c);
    // What was kept from the skin before doesn't show: another thread has nothing kept.
    let alone = std::thread::spawn(move || skinned(&other)).join().unwrap();
    same_bytes(&b, &alone);
}

#[test]
#[ignore = "a timing, for a release build"]
fn a_body_of_300_areas_in_a_frame() {
    let sections: Vec<[f64; 3]> = (0..16).map(|i| f64::from(i) / 15.0).map(|x| [60.0 * x, 3.0 + 6.0 * (x * 3.0).sin().abs(), 2.0 + 4.0 * (x * 3.0).sin().abs()]).collect();
    let mut b = rings(20, &sections);
    assert_eq!(b.areas.len(), 302);
    let mut times = vec![];
    for i in 0..60 {
        // Every third time all of it is new, else one point was dragged.
        if i % 3 == 0 {
            b.points.iter_mut().for_each(|p| p.at[1] *= 1.0001);
        } else {
            b.points[130].at[2] += 0.01;
        }
        let from = std::time::Instant::now();
        let s = skinned(&b);
        times.push((i % 3 == 0, from.elapsed().as_secs_f64() * 1000.0, s.of.len()));
    }
    for all in [true, false] {
        let mut l: Vec<f64> = times.iter().filter(|t| t.0 == all).map(|t| t.1).collect();
        l.sort_by(f64::total_cmp);
        println!("{}: {:.2} ms, {} faces", if all { "all of it" } else { "one point" }, l[l.len() / 2], times[0].2);
        assert!(l[l.len() / 2] < 8.0);
    }
}
