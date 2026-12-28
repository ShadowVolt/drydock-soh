// SPDX-License-Identifier: MIT
//! Building out of a net (tools_build.rs): Task 6. What is right comes from geometry: a surface moved is the same surface, a width is a distance, a box has a volume.

use super::super::curve::curve;
use super::super::make::picked_on;
use super::super::net::{mirror_of, mirrored, Net, Picked};
use super::super::patch::{kind_of, AreaKind, Surfaces};
use super::super::skin::{skin, Surface};
use super::super::tools::{run, Tool};
use super::super::went::Changed;
use super::{area_of, box_of, line_of, made, middle, rings, smooth_hull, straight, BOX_RINGS};
use crate::build::hull::bevel::common::{BevelOptions, BevelOptionsProfile};
use crate::build::hull::bevel::select::EdgeSelector;
use crate::build::hull::bridge::{BridgeOptions, BridgeOptionsCurve};
use crate::build::hull::edits::BridgeEnd;
use crate::build::hull::inset::{InsetOptions, InsetOptionsMode};
use crate::build::hull::elements::MeshElements;
use crate::build::hull::kernel::{check_closed_solid, signed_volume};
use crate::build::hull::move_elements::{MoveElementsOptionsUv, MoveOptions};
use crate::build::hull::push_pull::{PushPullOptions, PushPullOptionsDirection};
use crate::build::hull::select::{EdgeRef, FaceSelector};
use crate::build::hull::symmetry::Symmetry;
use crate::companion::body::BodyDrawing;
use crate::format::errors::SohError;
use crate::model::mat4::apply_point;
use crate::vec3::{add, cross, distance, dot, lerp, newell, scale, sub, unit_recip_or_zero as unit, Vec3};

fn net(b: &BodyDrawing) -> Net<'_> {
    Net::of(b).unwrap_or_else(|e| panic!("{}", e.message))
}

/// What the tool makes, or its refusal: the way that the ship and the page go.
fn tried(b: &BodyDrawing, tool: &Tool, alike: Option<&Symmetry>) -> Result<Changed, SohError> {
    run(b, tool, &picked_on, alike)
}
fn done(b: &BodyDrawing, tool: &Tool) -> Changed {
    tried(b, tool, None).unwrap_or_else(|e| panic!("{}", e.message))
}

fn some(areas: &[u32]) -> FaceSelector {
    FaceSelector::Areas { areas: areas.to_vec() }
}
fn by(distance: f64) -> PushPullOptions {
    PushPullOptions { distance, direction: None, walls: None, segment: false }
}
fn segment(distance: f64) -> PushPullOptions {
    PushPullOptions { segment: true, ..by(distance) }
}
fn wide(width: f64) -> InsetOptions {
    InsetOptions { width, mode: None }
}
fn bevel(width: f64, round: bool) -> BevelOptions {
    BevelOptions { width, segments: None, profile: Some(if round { BevelOptionsProfile::Round } else { BevelOptionsProfile::Chamfer }) }
}
fn lines(b: &BodyDrawing, ids: &[u32]) -> EdgeSelector {
    let n = net(b);
    EdgeSelector::Edges { edges: ids.iter().map(|l| n.line_by(*l).unwrap().ends.map(|p| n.at(p))).map(|[a, b]| EdgeRef::AB { a, b }).collect() }
}

/// The volume of its skin, which has to be closed, with every face turned the way the true surface faces there.
fn sound(b: &BodyDrawing) -> f64 {
    let s = skin(b).unwrap_or_else(|e| panic!("{}", e.message));
    check_closed_solid("test", &s.faces, "the body").unwrap_or_else(|e| panic!("{}", e.message));
    let n = net(b);
    let all = Surfaces::of(&n);
    let pos = s.faces.shape.pos.view();
    for (f, of) in s.of.iter().enumerate() {
        let mid = [0, 1].map(|k| of.uv.iter().map(|uv| uv[k]).sum::<f64>() / 4.0);
        let faces = all.one(of.area).unwrap_or_else(|e| panic!("{}", e.message)).spot(mid).normal;
        for t in pos.tris_of(s.faces.tris(f as u32)) {
            // Stored clockwise from outside.
            let own = cross(&sub(t[2], t[0]), &sub(t[1], t[0]));
            assert!(dot(&own, &faces) > 0.0, "a face of area {} at {:?} is turned over", of.area, t[0]);
        }
    }
    signed_volume(&s.faces)
}

fn surface(b: &BodyDrawing, area: u32) -> Surface {
    Surface::of(&net(b), area).unwrap_or_else(|e| panic!("{}", e.message))
}

/// Places all over an area with four sides.
fn places(b: &BodyDrawing, area: u32) -> Vec<Vec3> {
    let s = surface(b, area);
    (0..25).map(|k| s.spot([f64::from(k % 5) / 4.0, f64::from(k / 5) / 4.0]).at).collect()
}

/// How far a place is from an area, by looking ever closer round the nearest place found.
pub(super) fn off(s: &Surface, p: &Vec3) -> f64 {
    let far = |uv: [f64; 2]| distance(&s.spot(uv).at, p);
    let mut best = [0.0; 2];
    for k in 0..121 {
        let uv = [f64::from(k % 11) / 10.0, f64::from(k / 11) / 10.0];
        if far(uv) < far(best) {
            best = uv;
        }
    }
    let mut step = 0.05;
    while step > 1e-7 {
        let next = [[step, 0.0], [-step, 0.0], [0.0, step], [0.0, -step], [step, step], [-step, -step], [step, -step], [-step, step]].map(|d| [best[0] + d[0], best[1] + d[1]]);
        match next.into_iter().find(|uv| uv.iter().all(|x| (0.0..=1.0).contains(x)) && far(*uv) < far(best)) {
            Some(uv) => best = uv,
            None => step /= 2.0,
        }
    }
    far(best)
}

/// How far a place is from a curve, straight through the air.
fn from_curve(c: &[Vec3; 4], p: &Vec3) -> f64 {
    (0..=400).map(|k| distance(&super::super::curve::at(c, f64::from(k) / 400.0), p)).fold(f64::INFINITY, f64::min)
}

/// The `k`th area round the hull behind its `i`th ring.
fn side(b: &BodyDrawing, i: usize, k: usize) -> u32 {
    area_of(b, 8 * i + k)
}

#[test]
fn a_pulled_area_has_straight_walls_and_keeps_its_curve() {
    let was = smooth_hull();
    let a = side(&was, 2, 1);
    for far in [1.2, -1.2] {
        let x = done(&was, &Tool::PushPull { region: &some(&[a]), o: &by(far) });
        let (n, old) = (net(&x.to), net(&was));
        let up = {
            let moved = sub(&n.at(n.corners(a)[0]), &old.at(old.corners(a)[0]));
            assert!((crate::vec3::length(&moved) - far.abs()).abs() < 1e-9);
            moved
        };
        for (p, q) in places(&was, a).iter().zip(places(&x.to, a)) {
            assert!(distance(&add(p, &up), &q) < 1e-6, "{p:?} went to {q:?}");
        }
        let walls: Vec<u32> = x.went.built.keys().copied().collect();
        assert_eq!((walls.len(), x.to.areas.len()), (4, was.areas.len() + 4));
        for w in walls {
            assert_eq!(kind_of(&n, w), AreaKind::OneWay);
            assert_eq!(x.went.built[&w], a);
            // Straight up from the old rim, everywhere.
            let s = surface(&x.to, w);
            for u in [0.0, 0.3, 0.8] {
                let straight = |f: &dyn Fn(f64) -> Vec3| (1..4).all(|k| distance(&f(f64::from(k) / 4.0), &lerp(&f(0.0), &f(1.0), f64::from(k) / 4.0)) < 1e-6);
                let up_the_wall = |f: &dyn Fn(f64) -> Vec3| (distance(&f(0.0), &f(1.0)) - far.abs()).abs() < 1e-6;
                let (one, other) = (|t: f64| s.spot([u, t]).at, |t: f64| s.spot([t, u]).at);
                assert!((straight(&one) && up_the_wall(&one)) || (straight(&other) && up_the_wall(&other)), "wall {w} at {u}");
            }
        }
        // Both rims are hard, and nobody else moved.
        assert!(old.lines_of(a).iter().chain(&n.lines_of(a)).all(|l| n.is_hard(*l)));
        assert!(was.points.iter().all(|p| x.to.points.iter().any(|q| q == p)));
        assert!((sound(&x.to) - sound(&was)).signum() == far.signum());
    }
}

#[test]
fn what_lies_in_the_way_of_a_push_slides_along() {
    // The top of a box, up and down: no wall, and the sides stretch.
    let was = box_of([0.0; 3], [4.0, 6.0, 2.0]);
    let top = area_of(&was, 1);
    for far in [1.0, -0.5] {
        let x = done(&was, &Tool::PushPull { region: &some(&[top]), o: &by(far) });
        assert_eq!((x.to.points.len(), x.to.lines.len(), x.to.areas.len()), (8, 12, 6));
        assert!((sound(&x.to) - 24.0 * (2.0 + far)).abs() < 1e-9);
    }
    // Past the bottom there is nothing left of it.
    let e = tried(&was, &Tool::PushPull { region: &some(&[top]), o: &by(-2.5) }, None).unwrap_err();
    assert!(e.message.contains("push less than"), "{}", e.message);

    // Half of a top: a step, whose sides stay one area each.
    let places = [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 6.0, 0.0], [0.0, 6.0, 0.0], [0.0, 0.0, 2.0], [4.0, 0.0, 2.0], [4.0, 6.0, 2.0], [0.0, 6.0, 2.0], [2.0, 0.0, 2.0], [2.0, 6.0, 2.0]];
    let split = made(&places, &[&[0, 3, 2, 1], &[4, 8, 9, 7], &[8, 5, 6, 9], &[0, 1, 5, 8, 4], &[1, 2, 6, 5], &[2, 3, 7, 9, 6], &[3, 0, 4, 7]], |p, q| [p, q] != [8, 9]);
    for far in [1.0, -0.5] {
        let x = done(&split, &Tool::PushPull { region: &some(&[area_of(&split, 1)]), o: &by(far) });
        assert_eq!((x.to.points.len(), x.to.areas.len(), x.went.built.len()), (12, 8, 1), "by {far}");
        assert!((sound(&x.to) - (48.0 + 12.0 * far)).abs() < 1e-9);
    }
}

/// The body with the points of some areas a share as far from `about` as they were, as Resize leaves it.
fn sized(b: &BodyDrawing, areas: &[u32], about: Vec3, share: f64) -> BodyDrawing {
    let n = net(b);
    let points = areas.iter().flat_map(|a| n.area(*a).unwrap().ring.clone()).map(|p| n.at(p)).collect();
    let k = 1.0 - share;
    let m = [share, 0.0, 0.0, k * about[0], 0.0, share, 0.0, k * about[1], 0.0, 0.0, share, k * about[2], 0.0, 0.0, 0.0, 1.0];
    let o = MoveOptions { clip: vec![], uv: MoveElementsOptionsUv::Keep, falloff: None };
    done(b, &Tool::Move { elements: &MeshElements::Points { points }, by: &m, o: &o }).to
}

#[test]
fn a_segment_grows_where_the_sides_run_straight_on() {
    // The end of a box, and of a cylinder whose sides are soft between its rims.
    let boxed = box_of([0.0; 3], [4.0, 6.0, 2.0]);
    let round = rings(8, &[[0.0, 3.0, 3.0], [10.0, 3.0, 3.0]]);
    for (was, end, about, ends) in [(&boxed, area_of(&boxed, 4), [2.0, 9.0, 1.0], 4), (&round, area_of(&round, 9), [0.0, 13.0, 0.0], 8)] {
        let full = sound(was);
        let x = done(was, &Tool::PushPull { region: &some(&[end]), o: &segment(3.0) });
        assert_eq!((x.to.areas.len(), x.went.built.len()), (was.areas.len() + ends, ends));
        let long = sound(&x.to);
        assert!((long / full - about[1] / (about[1] - 3.0)).abs() < 1e-6, "{full} {long}");
        // Made smaller, the new end draws its own sides in and leaves the old ones as they were.
        let nose = sized(&x.to, &[end], about, 0.5);
        for a in was.areas.iter().filter(|a| a.id != end && net(was).sides(a.id).len() == 4) {
            for (p, q) in places(was, a.id).iter().zip(places(&nose, a.id)) {
                assert!(distance(p, &q) < 1e-9, "area {} went from {p:?} to {q:?}", a.id);
            }
        }
        // A frustum between ends of 1 and 1/4: 7/12 of what is over the same length straight.
        assert!((sound(&nose) - full - (long - full) * 7.0 / 12.0).abs() < 1e-3 * full, "{}", sound(&nose) - full);
        // And once more from there.
        assert_eq!(done(&nose, &Tool::PushPull { region: &some(&[end]), o: &segment(1.0) }).to.areas.len(), x.to.areas.len() + ends);
        // Pushed in it only gets shorter.
        let short = done(was, &Tool::PushPull { region: &some(&[end]), o: &segment(-1.0) });
        assert_eq!((short.to.areas.len(), short.went.built.len()), (was.areas.len(), 0));
        assert!(sound(&short.to) < full);
    }
}

#[test]
fn a_step_slides_ahead_of_a_segment_and_gets_one_behind_it() {
    let places = [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 6.0, 0.0], [0.0, 6.0, 0.0], [0.0, 0.0, 2.0], [4.0, 0.0, 2.0], [4.0, 6.0, 2.0], [0.0, 6.0, 2.0], [2.0, 0.0, 2.0], [2.0, 6.0, 2.0]];
    let split = made(&places, &[&[0, 3, 2, 1], &[4, 8, 9, 7], &[8, 5, 6, 9], &[0, 1, 5, 8, 4], &[1, 2, 6, 5], &[2, 3, 7, 9, 6], &[3, 0, 4, 7]], |p, q| [p, q] != [8, 9]);
    let (left, right) = (area_of(&split, 1), area_of(&split, 2));
    let step = done(&split, &Tool::PushPull { region: &some(&[left]), o: &by(-1.0) }).to;
    let pull = |a: u32, o: &PushPullOptions| done(&step, &Tool::PushPull { region: &some(&[a]), o });
    // The low half: the step is ahead of it.
    let low = pull(left, &segment(0.5));
    assert_eq!(low.went.built.len(), 3);
    assert!((sound(&low.to) - 42.0).abs() < 1e-9);
    // The high half: all four sides are behind.
    let high = pull(right, &segment(0.5));
    assert_eq!(high.went.built.len(), 4);
    assert!((sound(&high.to) - 42.0).abs() < 1e-9);
    assert_eq!(pull(right, &by(0.5)).went.built.len(), 0);
}

#[test]
fn a_segment_goes_one_way_in_the_ship_and_on_both_sides() {
    let was = box_of([-4.0, 0.0, 0.0], [4.0, 6.0, 2.0]);
    let plane = middle();
    let right = area_of(&was, 3);
    let x = tried(&was, &Tool::PushPull { region: &some(&[right]), o: &segment(1.0) }, Some(&plane)).unwrap_or_else(|e| panic!("{}", e.message));
    assert_eq!(x.went.built.len(), 8);
    alike(&x.to);
    assert!((sound(&x.to) - 120.0).abs() < 1e-9);
    let along = PushPullOptions { direction: Some(PushPullOptionsDirection::Point([1.0, 0.0, 0.0])), ..segment(1.0) };
    let y = tried(&was, &Tool::PushPull { region: &some(&[right]), o: &along }, Some(&plane)).unwrap_or_else(|e| panic!("{}", e.message));
    assert_eq!(y.to, x.to);
}

#[test]
fn a_push_through_the_far_side_is_refused_with_how_far_it_can_go() {
    let was = smooth_hull();
    let e = tried(&was, &Tool::PushPull { region: &some(&[side(&was, 2, 1)]), o: &by(-40.0) }, None).unwrap_err();
    assert!(e.message.contains("another side of the body") && e.message.contains("push less than"), "{}", e.message);
}

#[test]
fn a_recess_in_a_bent_side_has_an_even_rim() {
    let was = smooth_hull();
    let a = side(&was, 2, 1);
    let old: Vec<[Vec3; 4]> = net(&was).lines_of(a).iter().map(|l| curve(&net(&was), *l, net(&was).line_by(*l).unwrap().ends[0])).collect();
    let even = |b: &BodyDrawing, up: &Vec3, w: f64| {
        let n = net(b);
        for l in n.lines_of(a) {
            let c = curve(&n, l, n.line_by(l).unwrap().ends[0]);
            for k in 0..=12 {
                let p = sub(&super::super::curve::at(&c, f64::from(k) / 12.0), up);
                let far = old.iter().map(|c| from_curve(c, &p)).fold(f64::INFINITY, f64::min);
                assert!((far - w).abs() < 0.01, "{far} from the rim, not {w}");
            }
        }
    };
    for w in [0.4, 1.0] {
        let x = done(&was, &Tool::Inset { region: &some(&[a]), o: &wide(w) });
        assert_eq!(x.to.areas.len(), was.areas.len() + 4);
        assert_eq!(x.went.areas[&a].len(), 5);
        even(&x.to, &[0.0; 3], w);
        // The same pick pushed in: its corners are still corners, though its lines are hard now.
        let y = done(&x.to, &Tool::PushPull { region: &some(&[a]), o: &by(-0.5) });
        let (p, q) = (net(&x.to).at(net(&x.to).corners(a)[0]), net(&y.to).at(net(&y.to).corners(a)[0]));
        even(&y.to, &sub(&q, &p), w);
        assert_eq!(net(&y.to).sides(a).len(), 4);
        assert!(sound(&y.to) < sound(&x.to));
    }
}

#[test]
fn an_inset_stays_on_the_skin() {
    let was = smooth_hull();
    let four = [side(&was, 1, 1), side(&was, 1, 2), side(&was, 2, 1), side(&was, 2, 2)];
    // A corner of the pick that turns inward has two lines to its inside.
    let bent = [four[0], four[1], four[2]];
    for (pick, mode, new) in [(&four[..1], InsetOptionsMode::Region, 4), (&four, InsetOptionsMode::Region, 8), (&four, InsetOptionsMode::Each, 16), (&bent, InsetOptionsMode::Region, 8)] {
        let x = done(&was, &Tool::Inset { region: &some(pick), o: &InsetOptions { width: 0.7, mode: Some(mode) } });
        assert_eq!(x.to.areas.len(), was.areas.len() + new, "{} areas, {}", pick.len(), mode.name());
        let on: Vec<Surface> = four.iter().map(|a| surface(&was, *a)).collect();
        let n = net(&x.to);
        for a in x.to.areas.iter().filter(|a| is_other(&was, a.id, &x.to)) {
            assert_eq!(n.sides(a.id).len(), 4);
            // One beside the pick may have got inner points that hold it: it lies where it lay.
            if !four.contains(&a.id) && was.areas.iter().any(|b| b.id == a.id) {
                for (p, q) in places(&was, a.id).iter().zip(places(&x.to, a.id)) {
                    assert!(distance(p, &q) < 1e-5, "area {} beside the pick moved by {}", a.id, distance(p, &q));
                }
                continue;
            }
            for p in places(&x.to, a.id) {
                let far = on.iter().map(|s| off(s, &p)).fold(f64::INFINITY, f64::min);
                assert!(far < 0.003, "{far} off the skin at {p:?}, {} areas, {}", pick.len(), mode.name());
            }
        }
        sound(&x.to);
    }
}

/// A long box with two rings, the stretch between them swollen: its edges hard, the rings soft. `nose`: the last stretch is soft all round.
fn swollen(nose: bool) -> BodyDrawing {
    let at = [[0.0, 7.0, 3.0], [30.0, 9.0, 4.0], [60.0, 8.0, 4.0], [90.0, 3.0, 1.5]];
    let mut b = rings(4, &at);
    let n = b.lines.len();
    for i in 0..n {
        let [p, q] = b.lines[i].ends.map(|p| (p - 1) / 4);
        b.lines[i].hard = (p != q && !(nose && p.max(q) == 3)) || (p == q && (p == 0 || p == 3));
    }
    b
}

#[test]
fn an_inset_beside_a_soft_ring_parts_nothing_else() {
    for nose in [false, true] {
        let was = swollen(nose);
        let before = sound(&was);
        for i in 0..3 {
            for k in 0..4 {
                let a = area_of(&was, 4 * i + k);
                let x = done(&was, &Tool::Inset { region: &some(&[a]), o: &wide(0.98) });
                assert_eq!((x.to.areas.len(), x.notes.len()), (was.areas.len() + 4, 1), "nose {nose}, stretch {i}, side {k}: {:?}", x.notes);
                for new in x.went.areas[&a].iter().map(|p| p.new) {
                    let s = surface(&was, a);
                    for p in places(&x.to, new) {
                        assert!(off(&s, &p) < 0.02, "{} off the skin, nose {nose}, stretch {i}, side {k}", off(&s, &p));
                    }
                }
                assert!((sound(&x.to) - before).abs() < 0.02 * before);
            }
        }
    }
}

/// Whether an area isn't what it was.
fn is_other(was: &BodyDrawing, id: u32, now: &BodyDrawing) -> bool {
    was.areas.iter().find(|a| a.id == id) != now.areas.iter().find(|a| a.id == id)
}

#[test]
fn an_inset_in_flat_areas_of_any_outline() {
    // The end of a six-sided bar, and the round end of a cylinder, whose rim has no corner.
    let bar = rings(6, &[[0.0, 3.0, 3.0], [5.0, 3.0, 3.0]]);
    let drum = rings(4, &[[0.0, 3.0, 3.0], [5.0, 3.0, 3.0]]);
    for (b, n) in [(&bar, 6), (&drum, 4)] {
        let end = area_of(b, n);
        let volume = sound(b);
        let x = done(b, &Tool::Inset { region: &some(&[end]), o: &wide(0.5) });
        assert_eq!(x.to.areas.len(), b.areas.len() + n);
        assert!((sound(&x.to) - volume).abs() < 0.02 * volume, "{} not {volume}", sound(&x.to));
        assert!(x.to.points.iter().all(|p| p.at[1].abs() < 1e-9 || (p.at[1] - 5.0).abs() < 1e-9));
    }
    // Round its rim the new one is a circle too.
    let x = done(&drum, &Tool::Inset { region: &some(&[area_of(&drum, 4)]), o: &wide(0.5) });
    let n = net(&x.to);
    for l in n.lines_of(area_of(&drum, 4)) {
        let c = curve(&n, l, n.line_by(l).unwrap().ends[0]);
        for k in 0..=8 {
            let p = super::super::curve::at(&c, f64::from(k) / 8.0);
            let r = p[0].hypot(p[2]);
            assert!((r - 2.5).abs() < 0.01, "{r}");
        }
    }
}

#[test]
fn an_inset_too_wide_names_one_that_fits() {
    let was = smooth_hull();
    let a = side(&was, 2, 1);
    let e = tried(&was, &Tool::Inset { region: &some(&[a]), o: &wide(9.0) }, None).unwrap_err();
    assert!(e.message.contains("the widest that fits is about"), "{}", e.message);
    let Some(crate::wire::Value::Obj(o)) = &e.suggest else { panic!("no width is suggested") };
    let Some(crate::wire::Value::Num(w)) = o.get("value") else { panic!("no number is suggested") };
    sound(&done(&was, &Tool::Inset { region: &some(&[a]), o: &wide(*w) }).to);
}

#[test]
fn a_width_that_is_named_is_never_refused() {
    // The sides are 6.5 mm high: 3 mm would go in, and is under the least a border may be across.
    let was = box_of([0.0; 3], [4.0, 6.0, 0.0215]);
    let mut without = 0;
    for a in was.areas.iter().map(|a| a.id) {
        let Err(e) = tried(&was, &Tool::Inset { region: &some(&[a]), o: &wide(2.5) }, None) else { panic!("2.5 ft fits") };
        let Some(crate::wire::Value::Obj(o)) = &e.suggest else {
            assert!(e.message.contains("inset fewer faces"), "{}", e.message);
            without += 1;
            continue;
        };
        let Some(crate::wire::Value::Num(w)) = o.get("value") else { panic!("no number is suggested") };
        sound(&done(&was, &Tool::Inset { region: &some(&[a]), o: &wide(*w) }).to);
    }
    assert_eq!(without, 4);
}

/// The smooth hull with an edge along it, from one end to the other over six areas, and the lines of that edge.
fn edged() -> (BodyDrawing, Vec<u32>) {
    let mut b = rings(8, &[[0.0, 3.0, 2.0], [6.0, 7.0, 4.5], [14.0, 9.0, 5.5], [24.0, 8.5, 5.0], [32.0, 6.0, 3.5], [38.0, 2.5, 1.5], [41.0, 1.8, 1.0]]);
    // On both sides, so that it has halves.
    let along = |b: &BodyDrawing, k: u32| -> Vec<u32> { (0..6).map(|i| line_of(b, 8 * i + k, 8 * (i + 1) + k)).collect() };
    let edges = [along(&b, 1), along(&b, 2)];
    b.lines.iter_mut().filter(|l| edges.iter().any(|e| e.contains(&l.id))).for_each(|l| l.hard = true);
    let [first, _] = edges;
    (b, first)
}

#[test]
fn a_slightly_twisted_face_of_a_straight_body_is_parted_by_straight_lines() {
    let mut was = straight(box_of([0.0; 3], [10.0, 20.0, 8.0]));
    was.points[6].at[2] += 1.5;
    let bent = |b: &BodyDrawing| b.lines.iter().filter(|l| !l.straight).count();
    let x = done(&was, &Tool::Inset { region: &some(&[area_of(&was, 1)]), o: &wide(1.0) }).to;
    assert_eq!((x.areas.len(), bent(&x)), (10, 0));
    assert!(x.areas.iter().all(|a| a.inner.is_none()));
    // Of a rounded edge the two ends alone bend, or the round between its rims would bend both ways and swell when a point beside it is pulled.
    let edge = line_of(&was, 4, 5);
    let x = done(&was, &Tool::Bevel { edges: &lines(&was, &[edge]), o: &bevel(1.0, true) });
    assert_eq!((x.to.areas.len(), bent(&x.to)), (7, 2));
    let strip = *x.went.built.keys().next().unwrap();
    assert_eq!(kind_of(&net(&x.to), strip), AreaKind::OneWay);
    sound(&x.to);
}

#[test]
fn a_hard_edge_along_a_curved_hull_bevels() {
    let (mut was, edge) = edged();
    // Fine steps, or the volume says more of the chords than of the bevel. The new rims take them on.
    was.lines.iter_mut().for_each(|l| l.steps = Some(24));
    let volume = sound(&was);
    for (w, round) in [(0.3, true), (0.3, false), (0.6, true)] {
        let x = done(&was, &Tool::Bevel { edges: &lines(&was, &edge), o: &bevel(w, round) });
        assert_eq!(x.went.built.len(), 6);
        assert_eq!(x.notes.len(), 1, "{:?}", x.notes);
        let n = net(&x.to);
        for strip in x.went.built.keys() {
            assert_eq!(n.sides(*strip).len(), 4);
            assert_eq!(n.lines_of(*strip).iter().filter(|l| n.line_by(**l).unwrap().steps == Some(24)).count(), 2);
        }
        // The edge stands out, so rounding it takes something off, and not much.
        let now = sound(&x.to);
        assert!(now < volume && now > 0.97 * volume, "{now} of {volume}");
    }
    // Two lines out of the middle: the strip is closed off at both ends, and the note says where.
    let x = done(&was, &Tool::Bevel { edges: &lines(&was, &edge[2..4]), o: &bevel(0.3, true) });
    assert!(x.notes.iter().any(|t| t.contains("where the edge goes on")), "{:?}", x.notes);
    // The skin round it is laid anew, and the chords of a curved one say more than so short a bevel.
    let now = sound(&x.to);
    assert!(now < 1.002 * volume && now > 0.99 * volume, "{now} of {volume}");
}

#[test]
fn a_bevel_that_ends_at_other_lines() {
    // One edge of a box, 6 long: both ends lie on the areas across.
    let was = box_of([0.0; 3], [4.0, 6.0, 2.0]);
    let edge = [line_of(&was, 5, 6)];
    let x = done(&was, &Tool::Bevel { edges: &lines(&was, &edge), o: &bevel(0.5, false) });
    assert_eq!((x.to.points.len(), x.to.areas.len()), (10, 7));
    assert!((sound(&x.to) - (48.0 - 0.5 * 0.5 * 0.5 * 6.0)).abs() < 1e-9);
    // Round, a quarter of a circle is left of the square.
    let x = done(&was, &Tool::Bevel { edges: &lines(&was, &edge), o: &bevel(0.5, true) });
    let gone = 0.25 * (1.0 - std::f64::consts::FRAC_PI_4) * 6.0;
    let got = 48.0 - sound(&x.to);
    assert!((got - gone).abs() < 0.1 * gone, "{got} went, not {gone}");
    let n = net(&x.to);
    let strip = *x.went.built.keys().next().unwrap();
    assert_eq!(kind_of(&n, strip), AreaKind::OneWay);
    assert_eq!(n.lines_of(strip).iter().filter(|l| n.is_hard(**l)).count(), 2, "its two ends alone are hard");
    // Too wide, it says how wide it can be.
    let e = tried(&was, &Tool::Bevel { edges: &lines(&was, &edge), o: &bevel(2.5, false) }, None).unwrap_err();
    assert!(e.message.contains("the widest that fits is about"), "{}", e.message);
    // Nothing to bevel, and an open rim.
    let flat = made(&[[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 1.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]], &[&[0, 1, 4, 5], &[1, 2, 3, 4]], |_, _| true);
    for (p, q, why) in [(1, 4, "nothing to bevel"), (0, 1, "open rim")] {
        let e = tried(&flat, &Tool::Bevel { edges: &lines(&flat, &[line_of(&flat, p, q)]), o: &bevel(0.1, false) }, None).unwrap_err();
        assert!(e.message.contains(why), "{}", e.message);
    }
}

#[test]
fn a_bevel_round_a_box_corner() {
    let was = box_of([0.0; 3], [4.0, 6.0, 2.0]);
    let corner = [line_of(&was, 5, 6), line_of(&was, 4, 5), line_of(&was, 1, 5)];
    for round in [false, true] {
        // Two of the three, then all three, then all of the box.
        let two = done(&was, &Tool::Bevel { edges: &lines(&was, &corner[..2]), o: &bevel(0.4, round) });
        assert_eq!(two.went.built.len(), 2);
        let three = done(&was, &Tool::Bevel { edges: &lines(&was, &corner), o: &bevel(0.4, round) });
        let every: Vec<u32> = was.lines.iter().map(|l| l.id).collect();
        let all = done(&was, &Tool::Bevel { edges: &lines(&was, &every), o: &bevel(0.4, round) });
        let volumes = [&was, &two.to, &three.to, &all.to].map(sound);
        assert!(volumes.windows(2).all(|v| v[1] < v[0]) && volumes[3] > 42.0, "{volumes:?}");
    }
    // Chamfered, the corner is one flat area with three sides.
    let x = done(&was, &Tool::Bevel { edges: &lines(&was, &corner), o: &bevel(0.4, false) });
    assert_eq!((x.to.areas.len(), x.to.points.len()), (6 + 3 + 1, 7 + 3 + 3));
    assert!(x.to.areas.iter().any(|a| a.ring.len() == 3 && kind_of(&net(&x.to), a.id) == AreaKind::Flat));
    // By the angle, and inside a box: the four upright ones.
    let sel = EdgeSelector::SharperThanDeg { sharper_than_deg: 60.0, within: None };
    assert_eq!(done(&was, &Tool::Bevel { edges: &sel, o: &bevel(0.2, false) }).to.areas.len(), 6 + 12 + 8);
    let sel = EdgeSelector::SharperThanDeg { sharper_than_deg: 60.0, within: Some([[-1.0, -1.0, 1.0], [5.0, 7.0, 3.0]]) };
    assert_eq!(done(&was, &Tool::Bevel { edges: &sel, o: &bevel(0.2, false) }).to.areas.len(), 6 + 4);
}

#[test]
fn a_cone_takes_a_bevel_round_its_foot() {
    // Its sides have three sides each, two of them straight to the tip.
    let mut was = made(&[[3.0, 0.0, 0.0], [0.0, 3.0, 0.0], [-3.0, 0.0, 0.0], [0.0, -3.0, 0.0], [0.0, 0.0, 4.0]], &[&[3, 2, 1, 0], &[0, 1, 4], &[1, 2, 4], &[2, 3, 4], &[3, 0, 4]], |_, q| q < 4);
    was.lines.iter_mut().filter(|l| l.ends.contains(&5)).for_each(|l| l.straight = true);
    let volume = sound(&was);
    let foot: Vec<u32> = [(0, 1), (1, 2), (2, 3), (3, 0)].map(|(p, q)| line_of(&was, p, q)).to_vec();
    for round in [false, true] {
        let x = done(&was, &Tool::Bevel { edges: &lines(&was, &foot), o: &bevel(0.4, round) });
        assert_eq!((x.went.built.len(), x.to.areas.len()), (4, 9));
        // The new rims are circles as the old one was.
        let n = net(&x.to);
        for p in &x.to.points {
            let r = p.at[0].hypot(p.at[1]);
            assert!(p.at[2] > 3.9 || (r - 2.6).abs() < 1e-3 || (r - 2.76).abs() < 1e-3, "{:?}", p.at);
            assert!(!p.corner && n.lines_at(p.id).len() < 5);
        }
        let now = sound(&x.to);
        assert!(now < volume && now > 0.9 * volume, "{now} of {volume}");
    }
}

/// Two boxes in one body, one over the other with a gap of 3, and the numbers of the areas that face each other. The upper one is a bar with `n` sides.
fn apart(n: u32) -> (BodyDrawing, [u32; 2]) {
    let low = box_of([-2.0, -2.0, 0.0], [2.0, 2.0, 1.0]);
    let turn = std::f64::consts::TAU / f64::from(n);
    let round = |z: f64| (0..n).map(move |k| (f64::from(k) + 0.5) * turn).map(move |a| [2.0 * crate::js::jsmath::cos(a), 2.0 * crate::js::jsmath::sin(a), z]);
    let places: Vec<Vec3> = low.points.iter().map(|p| p.at).chain(round(4.0)).chain(round(5.0)).collect();
    let mut all: Vec<Vec<u32>> = BOX_RINGS.iter().map(|r| r.to_vec()).collect();
    all.push((0..n).rev().map(|k| 8 + k).collect());
    all.push((0..n).map(|k| 8 + n + k).collect());
    all.extend((0..n).map(|k| (8 + k, 8 + (k + 1) % n)).map(|(a, b)| vec![a, b, b + n, a + n]));
    let b = made(&places, &all.iter().map(|r| &r[..]).collect::<Vec<_>>(), |_, _| true);
    let ends = [area_of(&b, 1), area_of(&b, 6)];
    (b, ends)
}

#[test]
fn bridging_two_rims() {
    let end = |a: u32| BridgeEnd::Region { part: None, region: some(&[a]) };
    for (n, put) in [(4, 0), (7, 3)] {
        let (was, [a, b]) = apart(n);
        let ends = [end(a), end(b)];
        for curve in [None, Some(BridgeOptionsCurve::Smooth)] {
            for rows in [None, Some(3.0)] {
                let o = BridgeOptions { curve, segments: rows, ..BridgeOptions::default() };
                let x = done(&was, &Tool::Bridge { ends: [&ends[0], &ends[1]], o: &o });
                let made = n as usize * rows.map_or(1, |r| r as usize);
                assert_eq!(x.went.built.len(), made);
                assert_eq!(x.to.areas.len(), was.areas.len() - 2 + made);
                assert!([a, b].iter().all(|e| x.went.areas[e].is_empty()));
                assert_eq!(x.notes.iter().any(|t| t.contains(&format!("got {put} more"))), put > 0, "{:?}", x.notes);
                sound(&x.to);
            }
        }
    }
    // The other way round, and an end that shares a corner.
    let (was, [a, b]) = apart(4);
    let (one, other) = (end(b), end(a));
    sound(&done(&was, &Tool::Bridge { ends: [&one, &other], o: &BridgeOptions::default() }).to);
    let beside = end(area_of(&was, 2));
    let e = tried(&was, &Tool::Bridge { ends: [&other, &beside], o: &BridgeOptions::default() }, None).unwrap_err();
    assert!(e.message.contains("share a point"), "{}", e.message);
}

/// Whether a body is its own mirror image in x = 0: its points, its lines' curves, and its areas.
fn alike(b: &BodyDrawing) {
    let (n, plane) = (net(b), middle());
    let m = mirror_of(&plane);
    let all = Picked { points: b.points.iter().map(|p| p.id).collect(), lines: b.lines.iter().map(|l| l.id).collect(), areas: b.areas.iter().map(|a| a.id).collect() };
    let image = mirrored(&n, &all, &plane);
    assert_eq!((image.points.len(), image.lines.len(), image.areas.len()), (b.points.len(), b.lines.len(), b.areas.len()));
    for (l, i) in all.lines.iter().zip(&image.lines) {
        let from = n.line_by(*l).unwrap().ends[0];
        let there = apply_point(&m, &n.at(from));
        let to = n.line_by(*i).unwrap().ends.into_iter().min_by(|p, q| distance(&n.at(*p), &there).total_cmp(&distance(&n.at(*q), &there))).unwrap();
        for (p, q) in curve(&n, *l, from).iter().zip(curve(&n, *i, to)) {
            assert!(distance(&apply_point(&m, p), &q) < 1e-5, "line {l} and its image {i}");
        }
        assert_eq!(n.is_hard(*l), n.is_hard(*i));
    }
    let v = b.areas.iter().fold([0.0; 3], |s, a| add(&s, &newell(&a.ring.iter().map(|p| n.at(*p)).collect::<Vec<_>>())));
    assert!(v[0].abs() < 1e-6);
}

#[test]
fn both_halves_stay_alike() {
    let (was, edge) = edged();
    alike(&was);
    let plane = middle();
    // One on a side, one beside it, and the one on top that lies across the middle.
    let across = was.areas.iter().map(|a| a.id).find(|a| mirrored(&net(&was), &Picked { areas: vec![*a], ..Picked::default() }, &plane).areas == [*a]).expect("an area across the middle");
    let picks: [&[u32]; 3] = [&[side(&was, 2, 0)], &[side(&was, 2, 0), side(&was, 3, 0)], &[across]];
    let slanted = PushPullOptions { distance: 0.4, direction: Some(PushPullOptionsDirection::Point(unit(&[1.0, 0.0, 2.0]))), walls: None, segment: false };
    for pick in picks {
        let region = some(pick);
        let sides = if pick[0] == across { 1 } else { 2 };
        for tool in [Tool::PushPull { region: &region, o: &by(0.4) }, Tool::PushPull { region: &region, o: &by(-0.4) }, Tool::Inset { region: &region, o: &wide(0.4) }] {
            let x = tried(&was, &tool, Some(&plane)).unwrap_or_else(|e| panic!("{}", e.message));
            alike(&x.to);
            sound(&x.to);
            assert!(x.to.areas.len() >= was.areas.len() + 4 * sides);
        }
        // One way in the ship: the other side goes the mirrored way.
        if sides == 2 {
            if let Ok(x) = tried(&was, &Tool::PushPull { region: &region, o: &slanted }, Some(&plane)) {
                alike(&x.to);
            }
        }
    }
    let x = tried(&was, &Tool::Bevel { edges: &lines(&was, &edge), o: &bevel(0.3, true) }, Some(&plane)).unwrap_or_else(|e| panic!("{}", e.message));
    alike(&x.to);
    assert_eq!(x.went.built.len(), 12);
    sound(&x.to);
}

#[test]
fn points_that_nobody_moved_are_the_same_bits() {
    let (was, edge) = edged();
    let region = some(&[side(&was, 2, 4)]);
    let edges = lines(&was, &edge);
    for tool in [Tool::PushPull { region: &region, o: &by(0.5) }, Tool::Inset { region: &region, o: &wide(0.5) }, Tool::Bevel { edges: &edges, o: &bevel(0.3, true) }] {
        let x = done(&was, &tool);
        let still = was.points.iter().filter(|p| x.to.points.iter().any(|q| q.id == p.id)).collect::<Vec<_>>();
        assert!(still.iter().all(|p| x.to.points.iter().any(|q| q.at == p.at)));
        // Areas away from it keep their shape, whatever their lines ran on into.
        for a in was.areas.iter().filter(|a| net(&was).sides(a.id).len() == 4 && !is_other(&was, a.id, &x.to)) {
            for (p, q) in places(&was, a.id).iter().zip(places(&x.to, a.id)) {
                assert!(distance(p, &q) < 1e-5, "area {} moved by {}", a.id, distance(p, &q));
            }
        }
    }
    // For what a mean of normals would hide: the middle of a pulled box side goes straight out.
    let b = box_of([0.0; 3], [2.0; 3]);
    let x = done(&b, &Tool::PushPull { region: &some(&[area_of(&b, 3)]), o: &by(1.0) });
    let ring = &x.to.areas.iter().find(|a| a.id == area_of(&b, 3)).unwrap().ring;
    let mid = scale(&ring.iter().fold([0.0; 3], |s, p| add(&s, &net(&x.to).at(*p))), 0.25);
    assert!(distance(&mid, &[3.0, 1.0, 1.0]) < 1e-12);
}
