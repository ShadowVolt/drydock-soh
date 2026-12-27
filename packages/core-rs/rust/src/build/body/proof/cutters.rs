// SPDX-License-Identifier: MIT
//! Cuts that keep the body they were made with (cutters.rs, build/hull/steps.rs): Task 7.

use super::super::cutters::{body_faces, cuts_of, shape_of, CutRow};
use super::super::lies::one_surface;
use super::super::net::{placed, Net};
use super::make::{body, face_at, glow, hull, mesh, move_points, sent, shape, ship, state, then, up, with_body, DRAWN, TOP};
use super::{area_of, box_of, rings};
use crate::build::hull::kernel::{check_closed_solid, signed_volume};
use crate::companion::body::BodyDrawing;
use crate::companion::index::{read_companion, write_companion};
use crate::format::parts::PartId;
use crate::mesh::Mesh;
use crate::model::edit::State;
use crate::model::mat4::{multiply, translation, Mat4};
use crate::vec3::Vec3;

/// The well: 4 ft wide, 6 long and 3 deep in the roof of the hull, off to starboard.
fn well() -> BodyDrawing {
    box_of([1.0, 10.0, 7.0], [5.0, 16.0, 12.0])
}

/// The hull with a well cut in it by a body, and the step's number.
#[track_caller]
fn cut(b: &BodyDrawing, cutter: &BodyDrawing) -> (State, PartId, u32) {
    let (s, id) = ship(b);
    let (s, by) = with_body(&s, cutter, "{}");
    let s = then(&s, &format!(r#"{{"op":"cutPart","args":[{id},{{"part":{by}}},{{"mode":"pocket","keepCutter":false}}]}}"#));
    assert!(s.design().parts.held(by).is_none());
    let step = body(&s, id).steps.last().unwrap().id;
    (s, id, step)
}

fn rows(s: &State, id: PartId) -> Vec<CutRow> {
    cuts_of(s.design(), s.companion(), id).unwrap()
}
#[track_caller]
fn cutter(s: &State, id: PartId, step: u32) -> BodyDrawing {
    shape_of(s.companion(), id, step).unwrap()
}
fn set_cutter(id: PartId, step: u32, to: Option<&BodyDrawing>) -> String {
    format!(r#"{{"op":"setCutter","args":[{id},{step},{}]}}"#, to.map_or("null".to_owned(), shape))
}
fn moved(b: &BodyDrawing, m: &Mat4) -> BodyDrawing {
    BodyDrawing { frame: multiply(m, &b.frame), ..b.clone() }
}

/// Whether the mesh has a corner here.
fn has(m: &Mesh, p: Vec3) -> bool {
    m.shape.pos.view().iter().any(|q| (0..3).all(|k| (q[k] - p[k]).abs() < 1e-6))
}
/// What a hull with a well holds: 6400 less what was taken out of it.
#[track_caller]
fn holds(s: &State, id: PartId, volume: f64) {
    let m = mesh(s, id);
    check_closed_solid("the hull", &m, "it").unwrap();
    assert!((signed_volume(&m) - volume).abs() < 1e-3, "{} {volume}", signed_volume(&m));
}

#[test]
fn a_well_cut_with_a_body_can_be_moved_and_reshaped() {
    let (s, id, step) = cut(&hull(), &well());
    assert_eq!(rows(&s, id), [CutRow { step, op: "cutPart".to_owned(), mode: Some("pocket".to_owned()), open: true, fits: true }]);
    assert_eq!(state(&s, id), DRAWN);
    holds(&s, id, 6400.0 - 4.0 * 6.0 * 3.0);
    // The shape it gives is the one it takes: nothing happens, to the very same ship.
    let own = cutter(&s, id, step);
    let same = then(&s, &set_cutter(id, step, Some(&own)));
    assert!(std::sync::Arc::ptr_eq(same.design(), s.design()) && std::sync::Arc::ptr_eq(same.companion(), s.companion()));
    // Moved aft by 12 ft: the old place is whole again.
    let aft = then(&s, &set_cutter(id, step, Some(&moved(&own, &translation(&[0.0, 12.0, 0.0])))));
    let m = mesh(&aft, id);
    assert!(has(&m, [1.0, 22.0, 7.0]) && has(&m, [5.0, 28.0, 10.0]) && !has(&m, [1.0, 10.0, 7.0]));
    holds(&aft, id, 6400.0 - 4.0 * 6.0 * 3.0);
    // Reshaped: the fore edge of its floor a foot deeper.
    let mut deep = cutter(&aft, id, step);
    let low: Vec<usize> = (0..deep.points.len()).filter(|k| deep.points[*k].at[2] == 7.0 && deep.points[*k].at[1] == 10.0).collect();
    low.iter().for_each(|k| deep.points[*k].at[2] = 6.0);
    let deep = then(&aft, &set_cutter(id, step, Some(&deep)));
    assert!(low.len() == 2 && has(&mesh(&deep, id), [1.0, 22.0, 6.0]) && has(&mesh(&deep, id), [1.0, 28.0, 7.0]));
    holds(&deep, id, 6400.0 - 4.0 * 6.0 * 3.5);
    assert_eq!((state(&deep, id), rows(&deep, id).len()), (DRAWN, 1));
    // One that no net can be is refused, and nothing is changed; so is a number that no cut has.
    let mut twice = well();
    twice.points[1].at = twice.points[0].at;
    assert!(sent(&s, &set_cutter(id, step, Some(&twice))).err().unwrap().message.contains("one place"));
    assert!(sent(&s, &set_cutter(id, 9999, None)).err().unwrap().message.contains("no cut with the number"));
}

#[test]
fn the_hull_pulled_under_its_cut_is_cut_again() {
    let (s, id, step) = cut(&hull(), &well());
    let now = then(&s, &move_points(id, &TOP, &up(2.0)));
    // It goes up with the roof it is in.
    assert!(has(&mesh(&now, id), [1.0, 10.0, 9.0]) && has(&mesh(&now, id), [1.0, 10.0, 12.0]) && !has(&mesh(&now, id), [1.0, 10.0, 7.0]));
    holds(&now, id, 16.0 * 40.0 * 12.0 - 72.0);
    assert_eq!((state(&now, id), rows(&now, id)[0].fits), (DRAWN, true));
    assert!(placed(&cutter(&now, id, step)).unwrap().points.iter().any(|p| crate::vec3::distance(&p.at, &[1.0, 10.0, 9.0]) < 1e-9));
    // A tool that parts the roof under it leaves it where it is.
    let ring = then(&s, &format!(r#"{{"op":"loopCut","args":[{id},{{"near":[8,20,10]}},{{"at":0.3}}]}}"#));
    assert!(one_surface(&mesh(&ring, id), &mesh(&s, id)));
    assert_eq!((state(&ring, id), body(&ring, id).areas.len()), (DRAWN, 10));
}

#[test]
fn a_cut_taken_out_leaves_the_body_whole() {
    let b = rings(8, &[[0.0, 6.0, 5.0], [15.0, 8.0, 6.0], [30.0, 7.0, 5.0]]);
    let (s, id, step) = cut(&b, &box_of([-1.0, 12.0, 4.0], [1.0, 16.0, 9.0]));
    let whole = mesh(&ship(&b).0, id);
    assert!(!one_surface(&mesh(&s, id), &whole));
    let out = then(&s, &set_cutter(id, step, None));
    let m = mesh(&out, id);
    assert!(m.corners_len() == whole.corners_len() && m.shape.pos.view().iter().zip(whole.shape.pos.view().iter()).all(|(p, q)| (0..3).all(|k| (p[k] - q[k]).abs() < 1e-9)));
    assert!(rows(&out, id).is_empty() && body(&out, id).steps.is_empty() && state(&out, id) == DRAWN);
}

#[test]
fn a_cut_that_no_longer_meets_is_named_and_comes_back() {
    let (s, id, step) = cut(&hull(), &well());
    // Its floor glows.
    let floor = [3.0, 13.0, 7.0];
    let s = glow(&s, id, floor);
    let painted = mesh(&s, id).attr(face_at(&mesh(&s, id), floor)).to_vec();
    let own = cutter(&s, id, step);
    let done = sent(&s, &set_cutter(id, step, Some(&moved(&own, &up(50.0))))).unwrap();
    assert!(done.told.notes.iter().any(|n| n.starts_with("The cut at (") && n.contains("stays in the list")), "{:?}", done.told.notes);
    assert_eq!(done.told.warnings.last().and_then(|w| w.parts.clone()), Some(vec![id]));
    let away = done.state;
    assert_eq!((rows(&away, id).iter().map(|r| r.fits).collect::<Vec<_>>(), state(&away, id)), (vec![false], DRAWN));
    holds(&away, id, 6400.0);
    // The hull still changes, with the cut in the list, and the cut comes back with its paint.
    let longer = then(&away, &move_points(id, &[[-8.0, 40.0, 0.0], [8.0, 40.0, 0.0], TOP[2], TOP[3]], &translation(&[0.0, 5.0, 0.0])));
    assert_eq!((rows(&longer, id).len(), state(&longer, id)), (1, DRAWN));
    let back = then(&longer, &set_cutter(id, step, Some(&own)));
    holds(&back, id, 16.0 * 45.0 * 10.0 - 72.0);
    let m = mesh(&back, id);
    assert_eq!((rows(&back, id)[0].fits, m.attr(face_at(&m, floor))), (true, &painted[..]));
    assert!(body(&back, id).steps[0].extra.is_none());
}

#[test]
fn a_wall_of_a_cut_knows_its_area() {
    let (s, id, step) = cut(&hull(), &well());
    let m = mesh(&s, id);
    let of = body_faces(s.design(), s.companion(), id).unwrap().unwrap();
    assert_eq!((of.area.len(), of.cut.len(), of.cut_area.len()), (m.faces() as usize, m.faces() as usize, m.faces() as usize));
    let at = |p: Vec3| {
        let f = face_at(&m, p) as usize;
        (of.area[f], of.cut[f], of.cut_area[f])
    };
    // Its floor is the cutter's bottom, its fore wall the cutter's front.
    assert_eq!(at([3.0, 13.0, 7.0]), (0, step, area_of(&well(), 0)));
    assert_eq!(at([3.0, 10.0, 8.5]), (0, step, area_of(&well(), 2)));
    assert_eq!(at([0.0, 0.0, 5.0]), (area_of(&hull(), 2), 0, 0));
    // Every face is of one of the two, and of one alone.
    assert!((0..of.area.len()).all(|f| (of.area[f] == 0) != (of.cut[f] == 0)));
    // A part without a net has none.
    let (plain, other) = (then(&s, r#"{"op":"addPartOfType","args":["Hull",{"faces":{"shapes":[{"shape":"box","args":[[50,0,0],[52,2,2]]}]}}]}"#), PartId(id.0 + 1));
    assert!(plain.design().parts.held(other).is_none_or(|_| body_faces(plain.design(), plain.companion(), other).unwrap().is_none()));
}

#[test]
fn cuts_survive_saving_and_opening() {
    let (s, id, step) = cut(&hull(), &well());
    let text = write_companion(s.companion(), None);
    let read = State::new(s.design().clone(), read_companion(&text, &Default::default()).companion);
    assert_eq!((body(&read, id), rows(&read, id), state(&read, id)), (body(&s, id), rows(&s, id), DRAWN));
    assert_eq!(write_companion(read.companion(), None), text);
    // It opens again: the well is moved.
    let aft = moved(&cutter(&read, id, step), &translation(&[0.0, 12.0, 0.0]));
    holds(&then(&read, &set_cutter(id, step, Some(&aft))), id, 6400.0 - 72.0);
}

#[test]
fn a_well_on_both_sides_of_the_middle_is_one_cut() {
    let (s, id) = with_body(&crate::interior::proof::empty_ship().unwrap(), &hull(), r#"{"alike":true}"#);
    let (s, by) = with_body(&s, &well(), "{}");
    let s = then(&s, &format!(r#"{{"op":"cutPart","args":[{id},{{"part":{by}}},{{"mode":"pocket","keepCutter":false}}]}}"#));
    holds(&s, id, 6400.0 - 144.0);
    assert_eq!((rows(&s, id).len(), rows(&s, id)[0].open, state(&s, id)), (1, true, DRAWN));
    let step = rows(&s, id)[0].step;
    let of = body_faces(s.design(), s.companion(), id).unwrap().unwrap();
    let m = mesh(&s, id);
    let floor = area_of(&well(), 0);
    assert!([3.0, -3.0].iter().all(|x| of.cut_area[face_at(&m, [*x, 13.0, 7.0]) as usize] == floor));
    let aft = moved(&cutter(&s, id, step), &translation(&[0.0, 12.0, 0.0]));
    let now = then(&s, &set_cutter(id, step, Some(&aft)));
    assert!([1.0, -1.0].iter().all(|x| has(&mesh(&now, id), [*x, 22.0, 7.0]) && !has(&mesh(&now, id), [*x, 10.0, 7.0])));
    holds(&now, id, 6400.0 - 144.0);
}

#[test]
fn a_slice_of_a_body_with_symmetry_comes_to_an_end() {
    let (s, id) = with_body(&crate::interior::proof::empty_ship().unwrap(), &hull(), r#"{"alike":true}"#);
    let s = then(&s, &format!(r#"{{"op":"slicePart","args":[{id},{{"point":[0,30,0],"normal":[0,1,0]}}]}}"#));
    // As the ship is after it was opened: nothing is known of it yet.
    let fresh = State::new(s.design().clone(), read_companion(&write_companion(s.companion(), None), &Default::default()).companion);
    assert_eq!((state(&fresh, id), rows(&fresh, id).len()), (DRAWN, 1));
}

#[test]
fn a_body_all_of_whose_corners_are_cut_away_is_known_on_opening() {
    let (s, id) = ship(&hull());
    let (s, by) = with_body(&s, &rings(8, &[[-5.0, 3.0, 3.0], [45.0, 3.0, 3.0]].map(|[y, w, h]| [y, w, h])), "{}");
    let s = then(&s, &format!(r#"{{"op":"transformParts","args":[[{by}],{:?}]}}"#, up(5.0)));
    let s = then(&s, &format!(r#"{{"op":"cutPart","args":[{id},{{"part":{by}}},{{"mode":"intersect","keepCutter":false}}]}}"#));
    assert!(!TOP.iter().any(|p| has(&mesh(&s, id), *p)));
    let kept = crate::companion::drawings::forget_strangers(s.companion(), s.design());
    assert!(std::sync::Arc::ptr_eq(&kept, s.companion()));
    // So is one that is all inside a box united with it.
    let inside = then(&ship(&hull()).0, &format!(r#"{{"op":"cutPart","args":[{id},{{"shapes":[{{"shape":"box","args":[[-50,-50,-50],[50,90,50]]}}]}},{{"mode":"union"}}]}}"#));
    assert_eq!((mesh(&inside, id).faces(), rows(&inside, id).len()), (6, 1));
    assert!(std::sync::Arc::ptr_eq(&crate::companion::drawings::forget_strangers(inside.companion(), inside.design()), inside.companion()));
    // Another part under its number is a stranger still.
    let other = then(&crate::interior::proof::empty_ship().unwrap(), r#"{"op":"addPartOfType","args":["Hull",{"faces":{"shapes":[{"shape":"box","args":[[50,50,50],[52,52,52]]}]}}]}"#);
    assert_eq!(other.design().parts.iter().last().unwrap().id, id);
    assert!(crate::companion::drawings::forget_strangers(s.companion(), other.design()).drawings.is_none());
}

#[test]
fn the_walls_of_a_cut_keep_their_picture_through_a_ring_and_a_move_of_slots() {
    let (s, id, step) = cut(&hull(), &well());
    let floor = [3.0, 13.0, 7.0];
    let slot = |s: &State, at: Vec3| {
        let m = mesh(s, id);
        crate::format::geometry::decode_face_attr(m.attr(face_at(&m, at))).unwrap().tex_index
    };
    let f = face_at(&mesh(&s, id), floor);
    let s = then(&s, &format!(r#"{{"op":"setFaceAttributes","args":[{id},[{f}],{{"texIndex":3}}]}}"#));
    assert_eq!(slot(&s, floor), Some(3));
    // A ring in the cutter, by the very edit the page runs on it.
    let own = cutter(&s, id, step);
    let edit = crate::interior::proof::edits_of(r#"[{"op":"loopCut","args":[1,{"near":[3,10,7]},{"at":0.5}]}]"#).remove(0);
    let ringed = super::super::tools::after(&own, edit).unwrap();
    assert!(ringed.areas.len() > own.areas.len());
    let now = then(&s, &set_cutter(id, step, Some(&ringed)));
    assert_eq!((slot(&now, [2.0, 13.0, 7.0]), slot(&now, [4.0, 13.0, 7.0])), (Some(3), Some(3)));
    // Off the hull while its picture goes to another slot, and back.
    let away = then(&s, &set_cutter(id, step, Some(&moved(&own, &up(50.0)))));
    let other = then(&away, r#"{"op":"moveSlot","args":[3,7]}"#);
    assert_eq!(slot(&then(&other, &set_cutter(id, step, Some(&own))), floor), Some(7));
}

#[test]
fn a_cutter_without_a_net_is_kept_and_does_not_open() {
    let (s, id) = ship(&hull());
    let s = then(&s, &format!(r#"{{"op":"cutPart","args":[{id},{{"shapes":[{{"shape":"box","args":[[1,10,7],[5,16,12]]}}]}},{{"mode":"pocket"}}]}}"#));
    let row = rows(&s, id).remove(0);
    assert!(!row.open && row.fits && shape_of(s.companion(), id, row.step).is_none());
    assert!(sent(&s, &set_cutter(id, row.step, Some(&well()))).err().unwrap().message.contains("can't be opened"));
    // It still can be taken out, and goes along.
    holds(&then(&s, &move_points(id, &TOP, &up(2.0))), id, 16.0 * 40.0 * 12.0 - 72.0);
    holds(&then(&s, &set_cutter(id, row.step, None)), id, 6400.0);
    // A cutter that was cut itself is faces too.
    let (s, by, _) = cut(&hull(), &well());
    let (s, big) = with_body(&s, &box_of([-20.0, 30.0, -5.0], [20.0, 80.0, 30.0]), "{}");
    let s = then(&s, &format!(r#"{{"op":"cutPart","args":[{big},{{"part":{by}}},{{"mode":"pocket","keepCutter":true}}]}}"#));
    assert!(!rows(&s, big)[0].open);
    let net = body(&s, by);
    assert!(Net::of(&net).is_ok() && net.steps.len() == 1);
}
