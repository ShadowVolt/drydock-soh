// SPDX-License-Identifier: MIT
//! What stands on a drawn form goes along with it (build/hull/bodies.rs): each row of the design's table, a row of ribs round a waist that opens like a fan, a rib round the
//! hull that gets longer, a form moved whole. The form is a hull 20 ft long, 10 wide and 6 high with sections at 0, 10 and 20, and what became of it is
//! told as `setForm` tells it, so that these cases ask the follow alone.

use crate::build::hull::bodies::{stands_on_form, SetStandsOn, StandsOnForm};
use crate::build::hull::overlay_follow::{follow_overlays, with_follow, FollowOverlaysO, Followed};
use crate::build::shapes::mesh;
use crate::companion::drawings::{with_drawing, with_stands_on, Drawing, FormDrawing, FormEnds, FormSection, StandsOn};
use crate::companion::{Axis, Companion, LinkGroup, LinkMember, OverlayMode, SurfaceEntry, Text};
use crate::format::build::box_faces;
use crate::format::design::Design;
use crate::format::part_types::{HULL, MESH};
use crate::format::parts::{Part, PartBody, PartId};
use crate::geometry::rasterise::part_faces;
use crate::interior::proof::edits_of;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::change::ChangeEvent;
use crate::model::commands::{replace_geometry, transform_parts, ReplaceGeometryOpts};
use crate::model::edit::{read_list, run, run_list, Budget, Cx, Edit, State};
use crate::model::hull_motion::HullMotion;
use crate::model::mat4::{apply_point, identity, multiply, rotation, scaling, translation, Mat4};
use crate::model::testing::{design, plain, said};
use crate::model::transform::transform_faces;
use crate::vec3::{cross, dot, length, sub, unit_div, Vec3};
use std::sync::Arc;

pub(super) type Section = [Vec3; 4];

/// A cross-section `y` feet along, from `x[0]` to `x[1]` and from the floor to `z`, counter-clockwise seen from the front.
pub(super) fn section(y: f64, x: [f64; 2], z: f64) -> Section {
    [[x[0], y, 0.0], [x[1], y, 0.0], [x[1], y, z], [x[0], y, z]]
}

/// The hull that most cases begin with.
pub(super) fn plain_hull() -> Vec<Section> {
    [0.0, 10.0, 20.0].map(|y| section(y, [-5.0, 5.0], 6.0)).to_vec()
}

/// The faces through sections, closed at both ends.
pub(super) fn skin(sections: &[Section]) -> Arc<Mesh> {
    let at = |r: usize, j: usize| (4 * r + j % 4) as u32;
    let last = sections.len() - 1;
    let mut polys = vec![vec![at(0, 0), at(0, 1), at(0, 2), at(0, 3)], vec![at(last, 3), at(last, 2), at(last, 1), at(last, 0)]];
    for r in 0..last {
        polys.extend((0..4).map(|j| vec![at(r, j), at(r + 1, j), at(r + 1, j + 1), at(r, j + 1)]));
    }
    mesh(sections.as_flattened(), &polys).unwrap()
}

/// The same as a drawing.
pub(super) fn drawn(sections: &[Section]) -> FormDrawing {
    let one = |(i, s): (usize, &Section)| FormSection { id: Text::from(&*format!("s{i}")), at: s[0][1], places: s.to_vec(), radii: vec![0.0; 4], extra: None };
    FormDrawing {
        axis: Axis::Y,
        frame: identity(),
        corners: ["a", "b", "c", "d"].map(Text::from).to_vec(),
        half: false,
        sections: sections.iter().enumerate().map(one).collect(),
        smooth: false,
        ends: FormEnds::Both,
        holes: vec![],
        steps: vec![],
        print: Default::default(),
        extra: None,
    }
}

/// Where each drawn place went.
pub(super) fn ways(from: &[Section], to: &[Section]) -> Vec<[Vec3; 2]> {
    from.as_flattened().iter().zip(to.as_flattened()).map(|(a, b)| [*a, *b]).collect()
}

pub(super) fn part(id: u16, ty: u8, mesh: Arc<Mesh>) -> Arc<Part> {
    Arc::new(plain(id, ty, 0, PartBody::List { mesh, suffix: Arc::default() }))
}

fn cuboid(id: u16, lo: Vec3, hi: Vec3) -> Arc<Part> {
    part(id, HULL, box_faces(&lo, &hi))
}

fn boxes(id: u16, all: &[[Vec3; 2]]) -> Arc<Part> {
    let mut b = MeshBuilder::new(0, 0);
    for [lo, hi] in all {
        let m = box_faces(lo, hi);
        b.copy_faces(&m, 0..m.faces());
    }
    part(id, HULL, b.finish(None))
}

pub(super) fn companion(forms: &[(u16, FormDrawing)]) -> Arc<Companion> {
    forms.iter().fold(Arc::new(Companion::default()), |c, (id, f)| with_drawing(&c, PartId(*id), Some(Drawing::Form(f.clone()))).unwrap())
}

pub(super) fn mesh_in(d: &Design, id: u16) -> Arc<Mesh> {
    part_faces(d.parts.held(PartId(id)).unwrap()).unwrap().clone()
}

fn corners(d: &Design, id: u16) -> Vec<Vec3> {
    mesh_in(d, id).shape.pos.view().iter().copied().collect()
}

/// Part 1 drawn as a hull, with `others` beside it.
struct Case {
    d: Arc<Design>,
    c: Arc<Companion>,
    from: Vec<Section>,
}

impl Case {
    fn new(others: Vec<Arc<Part>>) -> Case {
        let from = plain_hull();
        let parts = [vec![part(1, HULL, skin(&from))], others].concat();
        Case { d: design(parts), c: companion(&[(1, drawn(&from))]), from }
    }

    fn to(&self, sections: &[Section]) -> Followed {
        self.onto(sections, &skin(sections))
    }

    /// With another skin than the sections alone give.
    fn onto(&self, sections: &[Section], now: &Arc<Mesh>) -> Followed {
        let after = replace_geometry(&self.d, PartId(1), now, &ReplaceGeometryOpts::default()).unwrap().0;
        let moved = HullMotion::Moved { part: PartId(1), points: ways(&self.from, sections) };
        follow_overlays(&self.d, &after, &self.c, &[moved], &FollowOverlaysO::default()).unwrap()
    }

    /// Parts moved whole.
    fn whole(&self, ids: &[u16], m: &Mat4) -> Followed {
        let ids: Vec<PartId> = ids.iter().map(|x| PartId(*x)).collect();
        let after = transform_parts(&self.d, &ids, m).unwrap().0;
        let motions: Vec<HullMotion> = ids.iter().map(|part| HullMotion::Rigid { part: *part, m: *m }).collect();
        follow_overlays(&self.d, &after, &self.c, &motions, &FollowOverlaysO::default()).unwrap()
    }

    /// How far each corner of a part went.
    fn went(&self, f: &Followed, id: u16) -> Vec<Vec3> {
        corners(&f.design, id).iter().zip(corners(&self.d, id)).map(|(a, b)| sub(a, &b)).collect()
    }
}

fn close(a: &Vec3, b: &Vec3) -> bool {
    length(&sub(a, b)) < 1e-6
}

fn all_went(l: &[Vec3], by: Vec3) -> bool {
    !l.is_empty() && l.iter().all(|x| close(x, &by))
}

/// Whether two sets of points are one shape: every two of them as far from each other as before.
fn same_shape(a: &[Vec3], b: &[Vec3]) -> bool {
    a.len() == b.len() && (0..a.len()).all(|i| (0..i).all(|k| (length(&sub(&a[i], &a[k])) - length(&sub(&b[i], &b[k]))).abs() < 1e-6))
}

/// How far a point is over the plane through three corners of a face, counter-clockwise from outside.
fn over(plane: [Vec3; 3], p: &Vec3) -> f64 {
    let n = unit_div(&cross(&sub(&plane[1], &plane[0]), &sub(&plane[2], &plane[0])));
    dot(&sub(p, &plane[0]), &n)
}

fn moved_ids(f: &Followed) -> Vec<u16> {
    f.moved.iter().map(|m| m.part.0).collect()
}

/// A plate on the roof, sunk by 0.05 and 0.15 high.
fn roof_plate(id: u16, y: f64) -> Arc<Part> {
    cuboid(id, [1.0, y, 5.95], [2.0, y + 1.0, 6.15])
}

#[test]
fn a_roof_raised_by_three_meters_takes_its_plate_along_as_it_is() {
    let case = Case::new(vec![roof_plate(2, 4.0)]);
    let up = 3.0 / 0.3048;
    let f = case.to(&[0.0, 10.0, 20.0].map(|y| section(y, [-5.0, 5.0], 6.0 + up)));
    assert!(all_went(&case.went(&f, 2), [0.0, 0.0, up]));
    // Whole, so that its links, its mirror plane and its marks go by the same matrix.
    let [(PartId(2), by)] = &f.rigid[..] else { panic!("{} parts went whole", f.rigid.len()) };
    // Nothing is left of the rounding but in the shift itself.
    let lift = translation(&[0.0, 0.0, by[11]]);
    assert!(*by == lift && (by[11] - up).abs() < 1e-9, "{by:?}");
    assert_eq!(moved_ids(&f), [2]);
    assert!(f.notes.is_empty() && f.warnings.is_empty(), "{:?}", f.notes);
}

#[test]
fn a_hull_made_half_as_wide_takes_the_block_on_its_side_along() {
    let case = Case::new(vec![cuboid(2, [4.9, 4.0, 2.0], [6.0, 5.0, 3.0]), cuboid(3, [-6.0, 4.0, 2.0], [-4.9, 5.0, 3.0])]);
    let f = case.to(&[0.0, 10.0, 20.0].map(|y| section(y, [-2.5, 2.5], 6.0)));
    assert!(all_went(&case.went(&f, 2), [-2.5, 0.0, 0.0]) && all_went(&case.went(&f, 3), [2.5, 0.0, 0.0]));
}

#[test]
fn a_plate_turns_with_the_roof_under_it_and_keeps_its_shape() {
    let case = Case::new(vec![roof_plate(2, 4.0)]);
    let mut to = plain_hull();
    to[1] = section(10.0, [-5.0, 5.0], 9.0);
    let f = case.to(&to);
    let (was, is) = (corners(&case.d, 2), corners(&f.design, 2));
    assert!(same_shape(&was, &is));
    let roof = [to[0][3], to[0][2], to[1][2]];
    for (a, b) in was.iter().zip(&is) {
        assert!((over(roof, b) - (a[2] - 6.0)).abs() < 1e-3, "{a:?} went to {b:?}");
    }
    assert!(!f.rigid.is_empty() && f.warnings.is_empty());
}

#[test]
fn a_row_of_ribs_round_a_waist_opens_like_a_fan() {
    let at = [2.0, 5.0, 8.0, 12.0, 15.0, 18.0];
    let case = Case::new(vec![boxes(2, &at.map(|y| [[4.9, y - 0.1, 1.0], [5.3, y + 0.1, 5.0]]))]);
    let mut to = plain_hull();
    to[1] = section(10.0, [-3.0, 3.0], 6.0);
    let f = case.to(&to);
    let (was, is) = (corners(&case.d, 2), corners(&f.design, 2));
    let per = was.len() / at.len();
    for (i, y) in at.iter().enumerate() {
        let (a, b) = (&was[per * i..per * (i + 1)], &is[per * i..per * (i + 1)]);
        assert!(same_shape(a, b), "rib {i} was bent");
        let side = if *y < 10.0 { [to[0][1], to[1][1], to[1][2]] } else { [to[1][1], to[2][1], to[2][2]] };
        for (p, q) in a.iter().zip(b) {
            assert!((over(side, q) - (p[0] - 5.0)).abs() < 1e-3, "rib {i}: {p:?} went to {q:?}");
        }
    }
    // One part still, its faces in their order, and not moved whole.
    assert_eq!((moved_ids(&f), f.rigid.len()), (vec![2], 0));
    assert!(f.notes.is_empty(), "{:?}", f.notes);
}

/// A band round the hull from `y` on, half a foot wide and high, sunk by 0.1.
fn band(id: u16, y: f64) -> Arc<Part> {
    let ring = |y: f64, out: f64| [[-5.0 - out, y, -out], [5.0 + out, y, -out], [5.0 + out, y, 6.0 + out], [-5.0 - out, y, 6.0 + out]];
    let points = [ring(y, 0.5), ring(y + 0.5, 0.5), ring(y, -0.1), ring(y + 0.5, -0.1)].concat();
    let at = |r: u32, j: u32| 4 * r + j % 4;
    let polys: Vec<Vec<u32>> = (0..4)
        .flat_map(|j| {
            [
                vec![at(0, j), at(1, j), at(1, j + 1), at(0, j + 1)],
                vec![at(2, j), at(2, j + 1), at(3, j + 1), at(3, j)],
                vec![at(0, j), at(0, j + 1), at(2, j + 1), at(2, j)],
                vec![at(1, j), at(3, j), at(3, j + 1), at(1, j + 1)],
            ]
        })
        .collect();
    part(id, HULL, mesh(&points, &polys).unwrap())
}

#[test]
fn a_rib_round_the_hull_gets_longer_with_it_and_keeps_its_height() {
    let case = Case::new(vec![band(2, 4.0)]);
    let f = case.to(&[0.0, 10.0, 20.0].map(|y| section(y, [-5.0, 5.0], 16.0)));
    for (a, b) in corners(&case.d, 2).iter().zip(corners(&f.design, 2)) {
        let want = [a[0], a[1], if a[2] > 3.0 { a[2] + 10.0 } else { a[2] }];
        assert!(close(&b, &want), "{a:?} went to {b:?}");
    }
    assert!(f.rigid.is_empty() && f.warnings.is_empty());
    assert!(f.notes.iter().any(|n| n.contains("1 piece of part 2") && n.contains("more than 2 cm")), "{:?}", f.notes);
}

#[test]
fn a_mitre_over_an_edge_stays_one_when_the_angle_changes() {
    let case = Case::new(vec![band(2, 4.0)]);
    // The sides lean in: 1 ft at the roof.
    let lean = |y: f64| [[-5.0, y, 0.0], [5.0, y, 0.0], [4.0, y, 6.0], [-4.0, y, 6.0]];
    let to = [0.0, 10.0, 20.0].map(lean);
    let f = case.to(&to);
    let sides = [0, 1, 2, 3].map(|j| [to[0][j], to[1][j], to[1][(j + 1) % 4]]);
    for (a, b) in corners(&case.d, 2).iter().zip(corners(&f.design, 2)) {
        let high = if a[0].abs() > 5.0 { 0.5 } else { -0.1 };
        let near = sides.iter().filter(|s| (over(**s, &b) - high).abs() < 1e-3).count();
        assert_eq!(near, 2, "{a:?} went to {b:?}");
    }
}

#[test]
fn a_form_moved_whole_takes_along_what_stands_on_it() {
    let case = Case::new(vec![roof_plate(2, 4.0), cuboid(3, [30.0, 0.0, 0.0], [31.0, 1.0, 1.0])]);
    let turn = rotation(&[0.0, 0.0, 1.0], 90.0).unwrap();
    for m in [multiply(&translation(&[3.0, 4.0, 5.0]), &turn), scaling(&[2.0, 2.0, 2.0]), scaling(&[-1.0, 1.0, 1.0])] {
        let f = case.whole(&[1], &m);
        let want = transform_faces(&mesh_in(&case.d, 2), &m).unwrap();
        assert!(corners(&f.design, 2).iter().zip(want.shape.pos.view().iter()).all(|(a, b)| close(a, b)));
        assert_eq!((moved_ids(&f), &f.rigid[..]), (vec![2], &[(PartId(2), m)][..]));
        // Picked with its form it is where the same move puts it, and not twice as far.
        let both = case.whole(&[1, 2], &m);
        assert!(both.moved.is_empty());
        assert!(corners(&both.design, 2).iter().zip(corners(&f.design, 2)).all(|(a, b)| close(a, &b)));
    }
}

#[test]
fn parts_turned_about_their_own_origins_each_go_once() {
    // The hull, a plate and a line on it are picked and turned each about its own middle; another plate and another line aren't picked.
    let line = |id: u16, y: f64| part(id, MESH, mesh(&[[-2.0, y, 6.02], [-1.0, y, 6.02], [-1.0, y + 0.2, 6.02], [-2.0, y + 0.2, 6.02]], &[vec![0, 1, 2, 3]]).unwrap());
    let mut case = Case::new(vec![roof_plate(2, 4.0), line(3, 4.0), roof_plate(4, 14.0), line(5, 14.0)]);
    let marks = SurfaceEntry { overlays: Some(Arc::new([(PartId(3), OverlayMode::Follow), (PartId(5), OverlayMode::Follow)].into())), ..Default::default() };
    case.c = Arc::new(Companion { surface: Some(Arc::new(marks)), ..(*case.c).clone() });
    let about = |p: Vec3| multiply(&multiply(&translation(&p), &rotation(&[0.0, 0.0, 1.0], 90.0).unwrap()), &translation(&p.map(|x| -x)));
    let ways = [about([0.0, 10.0, 3.0]), about([1.5, 4.5, 6.05]), about([-1.5, 4.1, 6.02])];
    let moves: Vec<String> = ways.iter().zip(1..).map(|(m, id)| format!(r#"{{"op":"transformParts","args":[[{id}],{m:?}]}}"#)).collect();
    let after = |edits: &str| {
        let edits = read_list(edits_of(edits), &mut Budget::default()).unwrap();
        run_list(&edits, &State::new(case.d.clone(), case.c.clone()), &mut Cx::default()).unwrap().state
    };
    let there = |s: &State, id: u16, m: &Mat4| {
        corners(s.design(), id).iter().zip(corners(&case.d, id)).all(|(a, b)| close(a, &apply_point(m, &b)))
    };
    let together = after(&format!(r#"[{{"op":"withLinked","args":[[],[{}]]}}]"#, moves.join(",")));
    for (id, m) in [(1, 0), (2, 1), (3, 2), (4, 0), (5, 0)] {
        assert!(there(&together, id, &ways[m]), "part {id}");
    }
    // In a plain list each edit is on its own, and what was picked goes with the hull first.
    let apart = after(&format!("[{}]", moves.join(",")));
    assert!(there(&apart, 4, &ways[0]) && !there(&apart, 2, &ways[1]) && !there(&apart, 3, &ways[2]));
}

#[test]
fn what_is_inside_or_away_or_larger_stays() {
    let others = vec![
        // A bulkhead that touches the side and the roof from inside, a lamp half a foot over the roof, and the ship's body behind the form.
        cuboid(2, [0.0, 4.0, 1.0], [5.0, 4.5, 6.0]),
        cuboid(3, [0.0, 4.0, 6.5], [1.0, 5.0, 7.0]),
        cuboid(4, [-20.0, 20.0, 0.0], [20.0, 90.0, 20.0]),
    ];
    let case = Case::new(others);
    let f = case.to(&[0.0, 10.0, 20.0].map(|y| section(y, [-5.0, 5.0], 9.0)));
    assert!(f.moved.is_empty() && f.warnings.is_empty(), "{:?}", moved_ids(&f));
    assert_eq!(stands_on_form(&case.d, &case.c, PartId(1)).unwrap(), StandsOnForm::default());
}

#[test]
fn a_change_elsewhere_on_the_form_leaves_a_plate_as_it_is() {
    let case = Case::new(vec![roof_plate(2, 4.0)]);
    let mut to = plain_hull();
    to[2] = section(20.0, [-5.0, 5.0], 9.0);
    let f = case.to(&to);
    assert!(f.moved.is_empty() && Arc::ptr_eq(&mesh_in(&f.design, 2), &mesh_in(&case.d, 2)));
}

#[test]
fn lines_on_a_plate_go_with_the_plate() {
    let sheet = mesh(&[[1.2, 4.2, 6.17], [1.8, 4.2, 6.17], [1.8, 4.4, 6.17], [1.2, 4.4, 6.17]], &[vec![0, 1, 2, 3]]).unwrap();
    let mut case = Case::new(vec![roof_plate(2, 4.0), part(3, MESH, sheet)]);
    let marks = SurfaceEntry { overlays: Some(Arc::new([(PartId(3), OverlayMode::Follow)].into())), ..Default::default() };
    case.c = Arc::new(Companion { surface: Some(Arc::new(marks)), ..(*case.c).clone() });
    let mut to = plain_hull();
    to[1] = section(10.0, [-5.0, 5.0], 9.0);
    let f = case.to(&to);
    let (plate, line) = (corners(&f.design, 2), corners(&f.design, 3));
    // As far from the plate's corners as it was.
    let (was_plate, was_line) = (corners(&case.d, 2), corners(&case.d, 3));
    assert!(same_shape(&[was_plate, was_line].concat(), &[plate, line].concat()));
    assert_eq!(moved_ids(&f), [2, 3]);
}

#[test]
fn a_plate_whose_hull_is_gone_stays_and_is_named() {
    let case = Case::new(vec![roof_plate(2, 4.0)]);
    let to = [0.0, 10.0, 20.0].map(|y| section(y, [-5.0, 5.0], 9.0));
    // The new skin without the front half of its roof.
    let whole = skin(&to);
    let mut b = MeshBuilder::new(0, 0);
    for f in 0..whole.faces() {
        if !whole.shape.pos.view().iter_of(whole.corners(f)).all(|p| p[2] == 9.0 && p[1] <= 10.0) {
            b.copy_face(&whole, f);
        }
    }
    let f = case.onto(&to, &b.finish(None));
    assert!(f.moved.is_empty());
    let [w] = &f.warnings[..] else { panic!("{} warnings", f.warnings.len()) };
    assert_eq!(w.parts.as_deref(), Some(&[PartId(2)][..]));
    assert!(w.note.contains("1 piece of part 2 stayed where it was"), "{}", w.note);
    // In the answer of an edit that moved nothing else, too.
    let told = with_follow(&ChangeEvent::parts(vec![], vec![], vec![PartId(1)]), &f);
    assert!(told.notes.contains(&w.note) && told.warnings == f.warnings);
}

/// An edit as the user makes it.
fn done(s: &State, on: SetStandsOn) -> Result<State, crate::format::errors::SohError> {
    run(&Edit::internal(Arc::new(on)), s, &mut Cx::default()).map(|d| d.state)
}

fn stand(part: u16, on: Option<StandsOn>) -> SetStandsOn {
    SetStandsOn { part: PartId(part), on }
}

#[test]
fn stands_on_is_what_the_user_says() {
    let mut case = Case::new(vec![roof_plate(2, 4.0), cuboid(3, [1.0, 4.0, 8.0], [2.0, 5.0, 9.0])]);
    let to = [0.0, 10.0, 20.0].map(|y| section(y, [-5.0, 5.0], 9.0));
    let s = State::new(case.d.clone(), case.c.clone());
    let set = done(&s, stand(2, Some(StandsOn::Nothing))).unwrap();
    let set = done(&set, stand(3, Some(StandsOn::Form(PartId(1))))).unwrap();
    case.c = set.companion().clone();
    let f = case.to(&to);
    assert_eq!(moved_ids(&f), [3]);
    assert!(all_went(&case.went(&f, 3), [0.0, 0.0, 3.0]));
    // And what it touches again.
    let back = done(&set, stand(2, None)).unwrap();
    case.c = done(&back, stand(3, None)).unwrap().companion().clone();
    assert_eq!(moved_ids(&case.to(&to)), [2]);
}

#[test]
fn a_form_stands_on_a_form_only_when_it_is_set_and_takes_what_is_on_it() {
    let small = [4.0, 6.0].map(|y| [[-1.0, y, 6.0], [1.0, y, 6.0], [1.0, y, 8.0], [-1.0, y, 8.0]]);
    let mut case = Case::new(vec![part(2, HULL, skin(&small)), cuboid(3, [-0.5, 4.5, 7.95], [0.5, 5.5, 8.1])]);
    case.c = companion(&[(1, drawn(&case.from)), (2, drawn(&small))]);
    let to = [0.0, 10.0, 20.0].map(|y| section(y, [-5.0, 5.0], 9.0));
    assert!(case.to(&to).moved.is_empty());
    let s = State::new(case.d.clone(), case.c.clone());
    let set = done(&s, stand(2, Some(StandsOn::Form(PartId(1))))).unwrap();
    case.c = set.companion().clone();
    let f = case.to(&to);
    assert_eq!(moved_ids(&f), [2, 3]);
    assert!(all_went(&case.went(&f, 2), [0.0, 0.0, 3.0]) && all_went(&case.went(&f, 3), [0.0, 0.0, 3.0]));
    // A circle, and what can't be.
    let why = |on: SetStandsOn| said(done(&set, on));
    assert!(why(stand(1, Some(StandsOn::Form(PartId(2))))).contains("part 2 stands on part 1 already"));
    assert!(why(stand(1, Some(StandsOn::Form(PartId(1))))).contains("can't stand on itself"));
    assert!(why(stand(3, Some(StandsOn::Form(PartId(3))))).contains("can't stand on itself"));
    assert!(why(stand(2, Some(StandsOn::Form(PartId(3))))).contains("neither sections nor points and edges"));
    assert!(why(stand(9, Some(StandsOn::Form(PartId(1))))).contains("there is no part 9"));
}

#[test]
fn linked_copies_stand_on_the_copy_of_the_form_on_their_side() {
    let far = translation(&[40.0, 0.0, 0.0]);
    let copy = |p: &Arc<Part>, id: u16| part(id, HULL, transform_faces(part_faces(p).unwrap(), &far).unwrap());
    let (hull, plate) = (part(1, HULL, skin(&plain_hull())), roof_plate(2, 4.0));
    let d = design(vec![hull.clone(), plate.clone(), copy(&hull, 3), copy(&plate, 4)]);
    let group = |a: u16, b: u16| LinkGroup { parts: vec![LinkMember { id: PartId(a), matrix: identity() }, LinkMember { id: PartId(b), matrix: far }] };
    let links = [(Text::from("link-1"), group(1, 3)), (Text::from("link-2"), group(2, 4))].into_iter().collect();
    let c = companion(&[(1, drawn(&plain_hull()))]);
    let s = State::new(d, Arc::new(Companion { links: Arc::new(links), ..(*c).clone() }));
    let set = done(&s, stand(4, Some(StandsOn::Form(PartId(3))))).unwrap();
    let on = |id: u16| set.companion().drawings.as_ref().unwrap().stands_on.get(&PartId(id)).copied();
    assert_eq!([on(4), on(2)], [Some(StandsOn::Form(PartId(3))), Some(StandsOn::Form(PartId(1)))]);
}

#[test]
fn the_card_counts_plates_ribs_and_the_rest() {
    let ribs = [12.0, 14.0, 16.0].map(|y| [[4.9, y, 1.0], [5.3, y + 0.2, 5.0]]);
    // A box without its bottom isn't closed.
    let whole = box_faces(&[-3.0, 2.0, 6.0], &[-2.0, 3.0, 7.0]);
    let mut open = MeshBuilder::new(0, 0);
    for f in 0..whole.faces() {
        if !whole.shape.pos.view().iter_of(whole.corners(f)).all(|p| p[2] == 6.0) {
            open.copy_face(&whole, f);
        }
    }
    let case = Case::new(vec![roof_plate(2, 4.0), boxes(3, &ribs), part(4, HULL, open.finish(None))]);
    let on = stands_on_form(&case.d, &case.c, PartId(1)).unwrap();
    assert_eq!(on, StandsOnForm { plates: 1, ribs: 3, others: 1, parts: vec![PartId(2), PartId(3), PartId(4)] });
    // A form that was set to stand on it is one of the rest.
    let c = with_stands_on(&companion(&[(1, drawn(&plain_hull())), (2, drawn(&plain_hull()))]), PartId(2), Some(StandsOn::Form(PartId(1)))).unwrap();
    assert_eq!(stands_on_form(&case.d, &c, PartId(1)).unwrap().others, 2);
}
