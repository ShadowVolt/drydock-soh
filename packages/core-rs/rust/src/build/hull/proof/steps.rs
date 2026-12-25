// SPDX-License-Identifier: MIT
//! What was done to a form is played again after a change (build/hull/steps.rs): cuts, slices and plates into the form, and one that finds no skin. The hull is the
//! one of bodies.rs beside this, and the change is told as `setForm` tells it.

use super::bodies::{companion, drawn, mesh_in, part, plain_hull, section, skin, ways, Section};
use crate::build::hull::steps::{play_again, Played};
use crate::companion::drawings::{drawing_of, Drawing, FormDrawing};
use crate::companion::{Companion, LinkGroup, LinkMember, Text};
use crate::format::build::box_faces;
use crate::format::part_types::HULL;
use crate::format::parts::PartId;
use crate::interior::proof::edits_of;
use crate::js::json::stringify;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::commands::{replace_geometry, transform_parts, ReplaceGeometryOpts};
use crate::model::edit::{read_list, run_list, Budget, Cx, State};
use crate::model::mat4::{identity, scaling, translation, Mat4};
use crate::model::testing::design;
use crate::model::transform::transform_faces;
use crate::vec3::{box_of, Vec3};
use crate::wire::Value;
use std::sync::Arc;

/// A dent in the roof, 2 ft square and 1 ft deep, on the starboard side of the front half.
const DENT: &str = r#"{"op":"cutPart","args":[1,{"shapes":[{"shape":"box","args":[[1,4,5],[3,6,7]]}]},{"mode":"pocket"}]}"#;

fn hull() -> State {
    let from = plain_hull();
    State::new(design(vec![part(1, HULL, skin(&from))]), companion(&[(1, drawn(&from))]))
}

fn after(s: &State, edits: &str) -> State {
    let edits = read_list(edits_of(edits), &mut Budget::default()).unwrap_or_else(|e| panic!("{}", e.message));
    run_list(&edits, s, &mut Cx::default()).unwrap_or_else(|e| panic!("{}", e.message)).state
}

fn form(s: &State, id: u16) -> FormDrawing {
    let of = drawing_of(s.companion(), PartId(id)).unwrap();
    let Drawing::Form(f) = &*of.drawing else { panic!("part {id} is no form") };
    f.clone()
}

/// The form of `s` with other sections, its steps played.
fn changed(s: &State, to: &[Section]) -> Played {
    let from = form(s, 1);
    let next = FormDrawing { sections: drawn(to).sections, ..from.clone() };
    let bare = replace_geometry(s.design(), PartId(1), &skin(to), &ReplaceGeometryOpts::default()).unwrap().0;
    let now = State::new(bare, s.companion().clone());
    play_again(now, PartId(1), &mesh_in(s.design(), 1), &ways(&plain_hull(), to), &from, &next).unwrap_or_else(|e| panic!("{}", e.message))
}

fn raised(z: f64) -> Vec<Section> {
    [0.0, 10.0, 20.0].map(|y| section(y, [-5.0, 5.0], z)).to_vec()
}

/// Whether the mesh has a corner here.
fn has(m: &Mesh, p: Vec3) -> bool {
    m.shape.pos.view().iter().any(|q| (0..3).all(|k| (q[k] - p[k]).abs() < 1e-6))
}

fn of(p: &Played) -> Arc<Mesh> {
    mesh_in(p.state.design(), 1)
}

#[test]
fn a_cut_is_kept_with_the_form_and_goes_up_with_its_roof() {
    let s = after(&hull(), &format!("[{DENT}]"));
    let f = form(&s, 1);
    assert_eq!((f.steps.len(), &f.steps[0].op[..], &f.steps[0].args[0]), (1, "cutPart", &Value::Null));
    assert!(has(&mesh_in(s.design(), 1), [1.0, 4.0, 5.0]));
    let p = changed(&s, &raised(9.0));
    assert!(p.notes.is_empty(), "{:?}", p.notes);
    for q in [[1.0, 4.0, 8.0], [3.0, 6.0, 8.0], [1.0, 4.0, 9.0]] {
        assert!(has(&of(&p), q), "{q:?}");
    }
    assert!(!has(&of(&p), [1.0, 4.0, 5.0]));
    // Kept where it is now: with the sections as they were it comes down again.
    let again = State::new(p.state.design().clone(), companion(&[(1, FormDrawing { sections: drawn(&raised(9.0)).sections, steps: p.steps, ..f })]));
    let from = form(&again, 1);
    let to = FormDrawing { sections: drawn(&plain_hull()).sections, ..from.clone() };
    let bare = State::new(hull().design().clone(), again.companion().clone());
    let down = play_again(bare, PartId(1), &mesh_in(again.design(), 1), &ways(&raised(9.0), &plain_hull()), &from, &to).unwrap();
    assert!(has(&of(&down), [1.0, 4.0, 5.0]) && down.notes.is_empty());
}

#[test]
fn with_the_same_sections_the_steps_give_the_same_form() {
    let s = after(&hull(), &format!(r#"[{DENT},{{"op":"slicePart","args":[1,{{"point":[0,18,0],"normal":[0,1,0]}}]}}]"#));
    let f = form(&s, 1);
    assert_eq!(f.steps.len(), 2);
    let was = mesh_in(s.design(), 1);
    let p = play_again(hull(), PartId(1), &was, &[], &f, &f).unwrap();
    // As they were, to the letter.
    assert!(p.steps == f.steps && p.notes.is_empty());
    super::outlines::same_outlines(&of(&p), &was).unwrap();
}

#[test]
fn a_slice_keeps_its_plane_in_the_ship() {
    let s = after(&hull(), r#"[{"op":"slicePart","args":[1,{"point":[0,18,0],"normal":[0,1,0]}]}]"#);
    let to = [0.0, 20.0, 40.0].map(|y| section(y, [-5.0, 5.0], 9.0));
    let p = changed(&s, &to);
    let m = of(&p);
    let b = box_of(m.shape.pos.view().iter()).unwrap();
    assert!((b.max[1] - 18.0).abs() < 1e-6 && (b.max[2] - 9.0).abs() < 1e-6, "{:?}", b.max);
    // One that misses the form is left out and named.
    let short = changed(&s, &[0.0, 5.0, 10.0].map(|y| section(y, [-5.0, 5.0], 6.0)));
    assert!(short.steps.is_empty());
    assert!(short.notes[0].starts_with("The slice at (0.00, 5.49, 0.00) m was left out"), "{:?}", short.notes);
}

#[test]
fn a_cut_that_no_longer_fits_is_left_out_and_named_and_the_others_stay() {
    let deep = r#"{"op":"cutPart","args":[1,{"shapes":[{"shape":"box","args":[[-3,12,2],[-1,14,7]]}]},{"mode":"pocket"}]}"#;
    let s = after(&hull(), &format!("[{deep},{DENT}]"));
    // 3 ft high, the hull is less than the deep one goes in.
    let p = changed(&s, &raised(3.0));
    assert_eq!((p.steps.len(), p.notes.len()), (1, 1), "{:?}", p.notes);
    assert!(p.notes[0].starts_with("The cut at (") && p.notes[0].contains("no longer fits") && !p.notes[0].contains("can't cut part"), "{}", p.notes[0]);
    assert!(has(&of(&p), [1.0, 4.0, 2.0]));
}

#[test]
fn a_cutter_that_was_a_part_is_kept_as_its_faces() {
    let from = plain_hull();
    let d = design(vec![part(1, HULL, skin(&from)), part(2, HULL, box_faces(&[1.0, 4.0, 5.0], &[3.0, 6.0, 7.0]))]);
    let s = State::new(d, companion(&[(1, drawn(&from))]));
    let s = after(&s, r#"[{"op":"cutPart","args":[1,{"part":2},{"mode":"pocket","keepCutter":false}]}]"#);
    assert!(s.design().parts.held(PartId(2)).is_none());
    let p = changed(&s, &raised(9.0));
    assert!(p.notes.is_empty() && has(&of(&p), [3.0, 6.0, 8.0]), "{:?}", p.notes);
}

#[test]
fn a_row_of_plates_in_the_form_goes_along_plate_by_plate() {
    let plate = |y: f64| format!(r#"{{"outline":[[-0.5,-0.5],[0.5,-0.5],[0.5,0.5],[-0.5,0.5]],"frame":{{"origin":[0,{y},6],"u":[1,0,0],"v":[0,1,0]}},"lift":0.2}}"#);
    let one = |y: f64| format!(r#"{{"op":"addPlates","args":[1,[{}],{{"into":1}}]}}"#, plate(y));
    let s = after(&hull(), &format!("[{},{},{}]", one(3.0), one(6.0), one(15.0)));
    assert_eq!(form(&s, 1).steps.len(), 3);
    let p = changed(&s, &raised(9.0));
    assert_eq!((p.steps.len(), p.notes.len()), (3, 0), "{:?}", p.notes);
    // Its top is as high over the new roof.
    let b = box_of(of(&p).shape.pos.view().iter()).unwrap();
    assert!((b.max[2] - 9.2).abs() < 1e-6);
    // Plates in a part of their own stand on the form as any body does.
    let apart = after(&hull(), &format!(r#"[{{"op":"addPlates","args":[1,[{}]]}}]"#, plate(3.0)));
    assert!(form(&apart, 1).steps.is_empty());
}

#[test]
fn the_walls_of_a_dent_keep_what_the_user_painted_on_them() {
    let s = after(&hull(), &format!("[{DENT}]"));
    // The floor of the dent, by its height.
    let floor = |m: &Mesh, z: f64| -> Vec<u32> { (0..m.faces()).filter(|f| m.shape.pos.view().iter_of(m.corners(*f)).all(|p| (p[2] - z).abs() < 1e-6 && p[0] > 0.0)).collect() };
    let s = after(&s, &format!(r#"[{{"op":"setFaceAttributes","args":[1,{:?},{{"selfIllumination":0.5}}]}}]"#, floor(&mesh_in(s.design(), 1), 5.0)));
    let was = mesh_in(s.design(), 1);
    let painted = was.attr(floor(&was, 5.0)[0]);
    let m = of(&changed(&s, &raised(9.0)));
    let now = floor(&m, 8.0);
    assert!(!now.is_empty() && now.iter().all(|f| m.attr(*f) == painted));
    assert_ne!(m.attr(0), painted);
}

#[test]
fn a_form_that_was_moved_scaled_or_mirrored_needs_nothing_done_to_its_steps() {
    let s = after(&hull(), &format!("[{DENT}]"));
    let f = form(&s, 1);
    for m in [translation(&[100.0, 0.0, 0.0]), scaling(&[2.0, 2.0, 2.0]), scaling(&[-1.0, 1.0, 1.0])] {
        let there = |x: &Mat4| transform_faces(&skin(&plain_hull()), x).unwrap();
        let moved = FormDrawing { frame: m, ..f.clone() };
        let d = transform_parts(s.design(), &[PartId(1)], &m).unwrap().0;
        let bare = replace_geometry(&d, PartId(1), &there(&m), &ReplaceGeometryOpts::default()).unwrap().0;
        let p = play_again(State::new(bare, s.companion().clone()), PartId(1), &mesh_in(&d, 1), &[], &moved, &moved).unwrap();
        assert!(p.notes.is_empty(), "{:?}", p.notes);
        super::outlines::same_outlines(&of(&p), &mesh_in(&d, 1)).unwrap();
    }
}

#[test]
fn linked_copies_share_what_was_done_to_one_of_them() {
    let (s, far) = (hull(), translation(&[40.0, 0.0, 0.0]));
    let d = design(vec![part(1, HULL, mesh_in(s.design(), 1)), part(2, HULL, transform_faces(&mesh_in(s.design(), 1), &far).unwrap())]);
    let group = LinkGroup { parts: vec![LinkMember { id: PartId(1), matrix: identity() }, LinkMember { id: PartId(2), matrix: far }] };
    let c = Companion { links: Arc::new([(Text::from("link-1"), group)].into_iter().collect()), ..(**s.companion()).clone() };
    let s = State::new(d, Arc::new(c));
    // Done to the copy, as the hand does it.
    let there = DENT.replace(r#""args":[1,"#, r#""args":[2,"#).replace("[[1,4,5],[3,6,7]]", "[[41,4,5],[43,6,7]]");
    let links = r#"[{"parts":[{"id":1,"matrix":[1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1]},{"id":2,"matrix":[1,0,0,40,0,1,0,0,0,0,1,0,0,0,0,1]}]}]"#;
    let s = after(&s, &format!(r#"[{{"op":"withLinked","args":[{links},[{there}]]}}]"#));
    let own = after(&hull(), &format!("[{DENT}]"));
    let text = |s: &State| form(s, 1).steps.iter().map(|x| stringify(&Value::List(x.args.clone()), None)).collect::<Vec<_>>();
    assert_eq!(form(&s, 1).steps.len(), 1);
    assert_eq!(text(&s), text(&own));
}

#[test]
fn a_cut_made_with_symmetry_is_made_on_both_sides_again() {
    let s = after(&hull(), &format!(r#"[{{"op":"withSymmetry","args":[[{{"part":1,"axis":"x","at":0,"keep":"positive"}}],[{DENT}]]}}]"#));
    assert_eq!(form(&s, 1).steps[0].op, "withSymmetry");
    let p = changed(&s, &raised(9.0));
    assert!(p.notes.is_empty(), "{:?}", p.notes);
    assert!(has(&of(&p), [1.0, 4.0, 8.0]) && has(&of(&p), [-1.0, 4.0, 8.0]));
}

#[test]
fn a_dent_in_a_form_that_is_open_now_is_left_out_and_named() {
    let s = after(&hull(), &format!("[{DENT}]"));
    // The sections as they were, without the roof: nothing can be cut from what isn't closed.
    let from = form(&s, 1);
    let whole = skin(&plain_hull());
    let mut b = MeshBuilder::new(0, 0);
    for f in (0..whole.faces()).filter(|f| !whole.shape.pos.view().iter_of(whole.corners(*f)).all(|p| p[2] == 6.0)) {
        b.copy_face(&whole, f);
    }
    let bare = replace_geometry(s.design(), PartId(1), &b.finish(None), &ReplaceGeometryOpts::default()).unwrap().0;
    let p = play_again(State::new(bare, s.companion().clone()), PartId(1), &mesh_in(s.design(), 1), &ways(&plain_hull(), &plain_hull()), &from, &from).unwrap();
    assert!(p.steps.is_empty());
    assert!(p.notes[0].starts_with("The cut at (0.61, 1.52, 1.83) m was left out"), "{:?}", p.notes);
}
