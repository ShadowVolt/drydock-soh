// SPDX-License-Identifier: MIT
//! What was done to a form is played again after a change (build/hull/steps.rs): cuts, slices and plates into the form, and one that finds no skin. The hull is the
//! one of bodies.rs beside this, and the change is told as `setForm` tells it. What a form keeps through whole edits, its cuts that don't fit, the light of its walls and
//! its print, is asked of the hull of forms.rs, 16 ft wide, 10 high and 40 long.

use super::bodies::{companion, drawn, mesh_in, part, plain_hull, section, skin, ways, Section};
use super::forms::{body, call, form as form_of, mesh, n, sent, shape, ship, state, with_faces};
use super::rings::drawn as drawn_along;
use crate::build::body::cutters::{cuts_of, looks_on_slots, CutRow};
use crate::build::body::shapes::shape_body;
use crate::build::finalize::finalize_refusals;
use crate::build::hull::forms::FormState;
use crate::build::hull::kernel::{check_closed_solid, closest_on_tri};
use crate::build::hull::steps::{not_made, play_again, Played};
use crate::companion::drawings::{drawing_of, with_drawing, write_drawing, Drawing, FormDrawing, FormEnds, FormPrint, FormStep};
use crate::companion::index::ReadCompanionO;
use crate::companion::text::{read, write};
use crate::checks::blueprint_v2::Compressor;
use crate::checks::index::{check_design, CheckOptions};
use crate::companion::{Axis, Companion, LinkGroup, LinkMember, Text};
use crate::build::fresh_look::{plain_attr, HULL_SLOT};
use crate::format::build::box_faces;
use crate::format::geometry::decode_face_attr;
use crate::format::part_types::HULL;
use crate::format::parts::PartId;
use crate::format::view::nums;
use crate::interior::proof::{edits_of, empty_ship};
use crate::js::jsmath::{cos, sin};
use crate::js::json::stringify;
use crate::mesh::{Columns, Mesh, MeshBuilder};
use crate::model::commands::{replace_geometry, transform_parts, ReplaceGeometryOpts};
use crate::model::edit::{read_list, run_list, Budget, Cx, Done, State};
use crate::model::mat4::{identity, scaling, translation, Mat4};
use crate::model::testing::design;
use crate::model::transform::transform_faces;
use crate::geometry::rasterise::tri_normal;
use crate::vec3::{add, box_of, cross, dot, length, mid, scale, sub, unit_div_hypot, Vec3};
use crate::wire::Value;
use std::collections::{HashMap, HashSet};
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
    assert!(short.notes[0].starts_with("The slice at (0.0, 18.0, 0.0) was left out"), "{:?}", short.notes);
}

#[test]
fn a_cut_that_no_longer_fits_stays_in_the_list_and_is_named_and_the_others_are_made() {
    let deep = r#"{"op":"cutPart","args":[1,{"shapes":[{"shape":"box","args":[[-3,12,2],[-1,14,7]]}]},{"mode":"pocket"}]}"#;
    let s = after(&hull(), &format!("[{deep},{DENT}]"));
    // 3 ft high, the hull is less than the deep one goes in.
    let p = changed(&s, &raised(3.0));
    assert_eq!((p.steps.len(), p.notes.len(), p.refused.len()), (2, 1, 1), "{:?}", p.notes);
    assert!(p.notes[0].starts_with("The cut at (") && p.notes[0].contains("wasn't made") && p.notes[0].contains("stays in the list") && !p.notes[0].contains("can't cut part"), "{}", p.notes[0]);
    // A change that all cuts have to fit is refused for the first of them.
    assert!(p.refused[0].0 == 0 && p.refused[0].1.contains("no longer fits"), "{:?}", p.refused);
    assert_eq!([0, 1].map(|k| not_made(&p.steps[k].extra)), [Some(false), None]);
    assert!(has(&of(&p), [1.0, 4.0, 2.0]) && !has(&of(&p), [-3.0, 12.0, 0.0]));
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
fn a_dent_in_a_form_that_is_open_now_is_not_made_and_named() {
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
    assert_eq!((p.steps.len(), not_made(&p.steps[0].extra)), (1, Some(false)));
    assert!(p.notes[0].starts_with("The cut at (2.0, 5.0, 6.0) doesn't fit there now"), "{:?}", p.notes);
}

// ------------------------------------------------------------------ through whole edits

/// Edits as a caller with JSON has them, the form's number in place of ID.
#[track_caller]
fn done(s: &State, id: PartId, edits: &str) -> Done {
    sent(s, edits_of(&format!("[{}]", edits.replace("ID", &id.to_string())))).unwrap_or_else(|e| panic!("{edits}: {}", e.message))
}

/// The form with a corner of each section changed.
#[track_caller]
fn set(s: &State, id: PartId, corner: usize, change: impl Fn(&mut Vec3)) -> Done {
    let mut f = form_of(s, id);
    f.sections.iter_mut().for_each(|s| change(&mut s.places[corner]));
    sent(s, vec![call("setForm", vec![n(id.0), shape(&f)])]).unwrap_or_else(|e| panic!("{}", e.message))
}

/// The hull of forms.rs with its roof at another height.
#[track_caller]
fn with_roof(s: &State, id: PartId, z: f64) -> Done {
    set(s, id, 1, |p| p[2] = z)
}

fn rows(s: &State, id: PartId) -> Vec<CutRow> {
    cuts_of(s.design(), s.companion(), id).unwrap()
}

fn by_hand(d: &Done) -> Option<&String> {
    d.told.notes.iter().find(|x| x.contains("shaped by hand"))
}

/// A pocket 4 ft deep in the roof.
const WELL: &str = r#"{"op":"cutPart","args":[ID,{"shapes":[{"shape":"box","args":[[1,4,6],[4,9,13]]}]},{"mode":"pocket"}]}"#;
/// One of 2 ft, further back.
const TRAY: &str = r#"{"op":"cutPart","args":[ID,{"shapes":[{"shape":"box","args":[[1,24,8],[4,29,13]]}]},{"mode":"pocket"}]}"#;

#[test]
fn a_cut_that_doesnt_fit_stays_and_comes_back() {
    let (bare, id) = ship(&body());
    let s = done(&bare, id, WELL).state;
    // 3 ft high, the well would come out below.
    let low = with_roof(&s, id, 3.0);
    let note = low.told.notes.iter().find(|x| x.contains("The cut at (")).expect("nothing is said of the cut");
    assert!(note.contains("wasn't made") && note.contains("stays in the list"), "{note}");
    assert_eq!((rows(&low.state, id).len(), rows(&low.state, id)[0].fits, state(&low.state, id)), (1, false, Some(FormState::Drawn)));
    super::outlines::same_outlines(&mesh(&low.state, id), &mesh(&with_roof(&bare, id, 3.0).state, id)).unwrap();
    // Changed otherwise meanwhile, it waits on.
    let wider = set(&low.state, id, 0, |p| p[0] = 9.0);
    assert!(!rows(&wider.state, id)[0].fits);
    // High enough again it is where it was, and nothing is left of the wait.
    let back = with_roof(&low.state, id, 10.0);
    assert!(rows(&back.state, id)[0].fits && form_of(&back.state, id).steps[0].extra.is_none(), "{:?}", back.told.notes);
    super::outlines::same_outlines(&mesh(&back.state, id), &mesh(&s, id)).unwrap();
    assert_eq!(state(&back.state, id), Some(FormState::Drawn));
}

/// The faces of `m` all of whose corners `on` holds of.
fn faces_on(m: &Mesh, on: impl Fn(&Vec3) -> bool) -> Vec<u32> {
    (0..m.faces()).filter(|f| m.shape.pos.view().iter_of(m.corners(*f)).all(&on)).collect()
}

/// The form open at its ends, where nothing can be cut, or closed again.
#[track_caller]
fn with_ends(s: &State, id: PartId, ends: FormEnds) -> Done {
    let f = FormDrawing { ends, ..form_of(s, id) };
    sent(s, vec![call("setForm", vec![n(id.0), shape(&f)])]).unwrap_or_else(|e| panic!("{}", e.message))
}

#[test]
fn a_cut_that_comes_back_has_all_that_its_walls_wore() {
    let (bare, id) = ship(&body());
    let both = format!(r#"{{"op":"withSymmetry","args":[[{{"part":ID,"axis":"x","at":0,"keep":"positive"}}],[{WELL}]]}}"#);
    let round = r#"{"op":"cutPart","args":[ID,{"shapes":[{"shape":"cylinder","args":[[0,10,6],3,9,48]}]},{"mode":"union"}]}"#;
    for (what, cut) in [("a well", WELL.to_owned()), ("one on each side", both), ("a round one", round_pocket()), ("a round part united", round.to_owned())] {
        let s = done(&bare, id, &cut).state;
        let m = mesh(&s, id);
        // Of the cut, all that is off the hull's own six sides; of that the flat end, and the half of the walls toward the stern.
        let own = faces_on(&m, |p| p[0].abs() < 7.99 && p[1] > 0.01 && p[1] < 39.99 && p[2] > 0.01);
        let walls: Vec<u32> = own.into_iter().filter(|f| !faces_on(&m, |p| (p[2] - 10.0).abs() < 1e-6).contains(f)).collect();
        let level = |f: &u32| m.shape.pos.view().iter_of(m.corners(*f)).map(|p| p[2]).fold([f64::MAX, f64::MIN], |[a, b], z| [a.min(z), b.max(z)]);
        let floor: Vec<u32> = walls.iter().copied().filter(|f| level(f)[1] - level(f)[0] < 1e-6).collect();
        let half: Vec<u32> = walls.iter().copied().filter(|f| !floor.contains(f) && faces_on(&m, |p| p[1] < 10.01).contains(f)).collect();
        assert!(!floor.is_empty() && !half.is_empty() && half.len() < walls.len(), "{what}: {floor:?} {half:?} {walls:?}");
        // The end glows, on a picture that lies askew; the half has another, and is lit flat.
        let worn = format!(
            r#"{{"op":"setFaceAttributes","args":[ID,{floor:?},{{"selfIllumination":0.5,"texIndex":3}}]}},{{"op":"transformUV","args":[[{{"part":ID,"faces":{floor:?}}}],{{"scale":[1.7,0.6],"rotateDeg":20}}]}},
            {{"op":"setFaceAttributes","args":[ID,{half:?},{{"texIndex":4}}]}},{{"op":"shadeFaces","args":[ID,{{"faces":{half:?}}},{{"how":"flat"}}]}}"#
        );
        let s = done(&s, id, &worn).state;
        let away = with_ends(&s, id, FormEnds::None).state;
        assert!(!rows(&away, id)[0].fits && not_made(&form_of(&away, id).steps[0].extra).is_some(), "{what}");
        // As it is in the file meanwhile, and after a change that has nothing to do with it.
        let text = write(away.companion(), None);
        let read = State::new(away.design().clone(), read(&text, &ReadCompanionO::default()).companion);
        assert!(write(read.companion(), None) == text, "{what}: the notes differ when they are read and written again");
        let twice = with_ends(&away, id, FormEnds::Start).state;
        for away in [away, read, twice] {
            let back = with_ends(&away, id, FormEnds::Both);
            assert!(rows(&back.state, id)[0].fits && form_of(&back.state, id).steps[0].extra.is_none(), "{what}: {:?}", back.told.notes);
            super::outlines::same_outlines(&mesh(&back.state, id), &mesh(&s, id)).unwrap_or_else(|e| panic!("{what}: {e}"));
            assert!(!back.told.notes.iter().any(|n| n.contains("paint")), "{what}: {:?}", back.told.notes);
        }
    }
    // The way it was met first: a section moved away and back.
    let s = done(&bare, id, WELL).state;
    let floor = faces_on(&mesh(&s, id), |p| (p[2] - 6.0).abs() < 1e-6);
    let s = done(&s, id, &format!(r#"{{"op":"setFaceAttributes","args":[ID,{floor:?},{{"selfIllumination":0.5}}]}}"#)).state;
    let low = with_roof(&s, id, 3.0).state;
    assert!(!rows(&low, id)[0].fits);
    super::outlines::same_outlines(&mesh(&with_roof(&low, id, 10.0).state, id), &mesh(&s, id)).unwrap();
}

#[test]
fn paint_without_a_wall_to_go_back_to_is_told() {
    let (s, id) = ship(&body());
    let s = done(&s, id, WELL).state;
    let m = mesh(&s, id);
    let floor = faces_on(&m, |p| (p[2] - 6.0).abs() < 1e-6);
    let sides: Vec<u32> = faces_on(&m, |p| p[2] > 5.99 && p[0] > 0.99 && p[0] < 4.01 && p[1] > 3.99 && p[1] < 9.01).into_iter().filter(|f| !floor.contains(f)).collect();
    assert_eq!((floor.len(), sides.len()), (1, 4));
    let s = done(&s, id, &format!(r#"{{"op":"setFaceAttributes","args":[ID,{floor:?},{{"selfIllumination":0.5}}]}},{{"op":"setFaceAttributes","args":[ID,{sides:?},{{"texIndex":4}}]}}"#)).state;
    let side = mesh(&s, id).attr(sides[0]).to_vec();
    // While it isn't made its cutter gets another shape, all the way through: there is no floor now, and more of each side than there was.
    let away = with_ends(&s, id, FormEnds::None).state;
    let given = form_of(&done(&ship(&body()).0, id, &WELL.replace("[1,4,6]", "[1,4,-3]").replace("pocket", "subtract")).state, id);
    let mut f = form_of(&away, id);
    f.steps[0].args = given.steps[0].args.clone();
    let through = State::new(away.design().clone(), with_drawing(away.companion(), id, Some(Drawing::Form(f))).unwrap());
    let back = with_ends(&through, id, FormEnds::Both);
    assert!(rows(&back.state, id)[0].fits);
    let note = back.told.notes.iter().find(|n| n.contains("paint")).expect("nothing is said of the floor");
    assert!(note.contains("without the paint of 15.0 sq ft of its walls near (") && note.contains(", 6.0)"), "{note}");
    let m = mesh(&back.state, id);
    let walls = faces_on(&m, |p| p[0] > 0.99 && p[0] < 4.01 && p[1] > 3.99 && p[1] < 9.01);
    assert!(walls.len() >= 4 && walls.iter().all(|f| m.attr(*f) == &side[..]), "a wall wears something else");
}

#[test]
fn walls_that_wait_go_with_the_pictures_to_other_slots() {
    let (s, id) = ship(&body());
    let s = done(&s, id, WELL).state;
    let floor = faces_on(&mesh(&s, id), |p| (p[2] - 6.0).abs() < 1e-6);
    let s = done(&s, id, &format!(r#"{{"op":"setFaceAttributes","args":[ID,{floor:?},{{"texIndex":3}}]}}"#)).state;
    let away = with_ends(&s, id, FormEnds::None).state;
    for (to, slot) in [(Some(7), Some(7)), (None, None)] {
        let c = looks_on_slots(away.companion(), |x| if x == 3 { to } else { Some(x) }).unwrap();
        let back = with_ends(&State::new(away.design().clone(), c), id, FormEnds::Both).state;
        let m = mesh(&back, id);
        let now = faces_on(&m, |p| (p[2] - 6.0).abs() < 1e-6);
        // Without its picture the floor takes the look of the wall beside it.
        assert_eq!(decode_face_attr(m.attr(now[0])).unwrap().tex_index, slot);
    }
}

#[test]
fn a_seam_from_before_is_nobodys_hand() {
    let (s, id) = ship(&twisted());
    // On a picture whose place breaks at every triangle, a seam keeps its points on the diagonals, as all seams did once.
    let m = mesh(&s, id);
    let (mut c, hull) = (Columns::of(&m), plain_attr(HULL_SLOT));
    c.set_attrs((0..m.faces()).map(|f| (f, &hull[..])));
    c.uv = m.uv.set((0..m.corners_len() as u32).map(|k| (k, [f64::from(k / 3), f64::from(k % 3)])));
    let broken = replace_geometry(s.design(), id, &c.finish(Some(&m)), &ReplaceGeometryOpts::default()).unwrap().0;
    let cut = done(&State::new(broken, s.companion().clone()), id, WALL).state;
    let before = |s: &State| {
        let old = Drawing::Form(FormDrawing { print: FormPrint::None, ..form_of(s, id) });
        State::new(s.design().clone(), with_drawing(s.companion(), id, Some(old)).unwrap())
    };
    let old = before(&cut);
    let points = |s: &State| mesh(s, id).shape.pos.view().iter().filter(|p| (p[0] - 4.0).abs() < 1e-6).map(|p| p.map(|x| (x * 1e4).round() as i64)).collect::<HashSet<_>>().len();
    assert_eq!(state(&old, id), Some(FormState::Drawn));
    assert_eq!(by_hand(&set(&old, id, 1, |p| p[2] *= 1.02)), None);
    // Going back to the sections still makes it again, and says nothing of a hand.
    let again = done(&old, id, r#"{"op":"redraw","args":[ID]}"#);
    assert!(by_hand(&again).is_none() && !Arc::ptr_eq(again.state.design(), old.design()));
    // Whether a hand did something to such a form nobody can tell, and the note says that; to one with a print it is told: a corner moved, a line cut.
    let moved = r#"{"op":"moveElements","args":[ID,{"points":[[-8,0,-5]]},[1,0,0,-0.5,0,1,0,0,0,0,1,0,0,0,0,1]]}"#;
    let line = r#"{"op":"knifeCut","args":[ID,{"lines":[{"points":[[-8,0,1],[4,0,1]],"along":[0,1,0]}]}]}"#;
    for (edit, says) in [(moved, "1 corner moved by 0.5 ft"), (line, "a line cut into it near (")] {
        let by = done(&cut, id, edit).state;
        for (by, says, not) in [(by.clone(), says, "earlier version"), (before(&by), "was last cut by an earlier version of Drydock", says)] {
            assert_eq!(state(&by, id), Some(FormState::ByHand), "{edit}");
            let next = set(&by, id, 1, |p| p[2] *= 1.02);
            assert!(by_hand(&next).is_some_and(|n| n.contains(says) && !n.contains(not)), "{edit}: {:?}", next.told.notes);
        }
    }
    assert!(points(&cut) > points(&done(&ship(&twisted()).0, id, WALL).state));
}

/// The floor of the well, as painted by an older Drydock that made the cut again while the step still said that it waits, stays as it was painted.
#[test]
fn what_an_older_version_painted_on_a_cut_that_it_made_again_stays() {
    let (s, id) = ship(&body());
    let s = done(&s, id, WELL).state;
    let floor = faces_on(&mesh(&s, id), |p| (p[2] - 6.0).abs() < 1e-6);
    let painted = |slot: u8| done(&s, id, &format!(r#"{{"op":"setFaceAttributes","args":[ID,{floor:?},{{"texIndex":{slot}}}]}}"#)).state;
    let low = with_roof(&painted(3), id, 3.0).state;
    let waits = form_of(&low, id).steps[0].clone();
    assert!(not_made(&waits.extra).is_some());
    // Its step with the mark and the walls, but where the roof has it again, the faces with the cut in another paint, and no print.
    let made = painted(4);
    let step = FormStep { extra: waits.extra, ..form_of(&made, id).steps[0].clone() };
    let old = Drawing::Form(FormDrawing { print: FormPrint::None, steps: vec![step], ..form_of(&made, id) });
    let old = State::new(made.design().clone(), with_drawing(made.companion(), id, Some(old)).unwrap());
    assert!(rows(&old, id)[0].fits);
    let slot = |s: &State, z: f64| {
        let m = mesh(s, id);
        decode_face_attr(m.attr(faces_on(&m, |p| (p[2] - z).abs() < 1e-6 && p[0] > 0.0 && p[1] < 10.0)[0])).unwrap().tex_index
    };
    let next = with_roof(&old, id, 11.0);
    assert_eq!((slot(&next.state, 7.0), by_hand(&next)), (Some(4), None));
    assert!(form_of(&next.state, id).steps[0].extra.is_none());
    // One that does wait has what it kept.
    assert_eq!(slot(&with_roof(&low, id, 10.0).state, 6.0), Some(3));
}

// ------------------------------------------------------------------ what lies on a form that is cut

/// How far the places of part `of`, its corners and the middles of its edges, are over the skin of part `on`, but for those that `out` holds of.
fn heights(s: &State, on: PartId, of: PartId, out: impl Fn(&Vec3) -> bool) -> Vec<f64> {
    let hull: Vec<[Vec3; 3]> = mesh(s, on).shape.pos.view().tris().map(|t| t.map(|p| *p)).collect();
    let all = mesh(s, of);
    let places = all.shape.pos.view().tris().flat_map(|t| (0..3).flat_map(move |k| [*t[k], mid(t[k], t[(k + 1) % 3])])).collect::<Vec<_>>();
    let over = |p: &Vec3| {
        let near = hull.iter().map(|t| (sub(p, &closest_on_tri(p, t)), tri_normal(t))).min_by(|a, b| length(&a.0).total_cmp(&length(&b.0))).unwrap();
        length(&near.0) * dot(&near.0, &near.1).signum()
    };
    places.iter().filter(|p| !out(p)).map(over).collect()
}

/// The ship with a sheet of loose strips 0.03 ft over the skin of a form, one on the middle of each of its triangles that `on` holds of (its middle and its normal).
fn with_strips(s: &State, id: PartId, on: impl Fn(&Vec3, &Vec3) -> bool) -> (State, PartId) {
    let m = mesh(s, id);
    let strips: Vec<Vec<Vec3>> = m
        .shape
        .pos
        .view()
        .tris()
        .map(|t| t.map(|p| *p))
        .map(|t| (t, scale(&add(&add(&t[0], &t[1]), &t[2]), 1.0 / 3.0), tri_normal(&t)))
        .filter(|(_, c, n)| on(c, n))
        .map(|(t, c, n)| [t[2], t[1], t[0]].iter().map(|p| add(&add(&c, &scale(&sub(p, &c), 0.6)), &scale(&n, 0.03))).collect())
        .collect();
    assert!(strips.len() > 4);
    with_faces(s, &strips)
}

#[track_caller]
fn all_lie(what: &str, l: &[f64], within: f64) {
    let [lo, hi] = l.iter().fold([f64::MAX, f64::MIN], |[a, b], x| [a.min(*x), b.max(*x)]);
    assert!(!l.is_empty() && lo > 0.03 - within && hi < 0.03 + within, "{what}: {lo} to {hi} ft over the skin");
}

/// A form alike on both sides whose shoulders are bent.
fn shoulders() -> FormDrawing {
    let ring = |k: u32| [[8.0, 0.0, 0.0], [8.0, if k % 2 == 0 { 5.0 } else { 6.5 }, 0.0], [3.0, 10.0, 0.0]];
    let rings: Vec<(f64, [Vec3; 3])> = (0..7).map(|k| (6.0 * f64::from(k), ring(k))).collect();
    drawn_along(Axis::Y, true, &rings.iter().map(|(at, r)| (*at, &r[..])).collect::<Vec<_>>())
}

#[test]
fn what_lies_on_a_form_lies_on_it_after_a_cut() {
    let level = |_: &Vec3, n: &Vec3| n[2].abs() > 0.5;
    let gone = |p: &Vec3| p[0] > 3.9;
    let (s, id) = ship(&twisted());
    let seam = |s: &State| mesh(s, id).shape.pos.view().iter().filter(|p| (p[0] - 4.0).abs() < 1e-6).map(|p| p.map(|x| (x * 1e4).round() as i64)).collect::<HashSet<_>>().len();
    let bare = done(&s, id, WALL).state;
    let (lined, strips) = with_strips(&s, id, level);
    let united = WALL.replace("[4,-10,-30],[30,60,30]", "[4,3,-20],[20,37,20]").replace("subtract", "union");
    let port = WALL.replace("[4,-10,-30],[30,60,30]", "[-30,-10,-30],[-5,60,30]");
    let cuts: [(&str, String, &dyn Fn(&Vec3) -> bool); 3] = [("cut", WALL.to_owned(), &gone), ("cut to port", port, &|p| p[0] < -4.9), ("united", united, &gone)];
    for (what, cut, gone) in cuts {
        let now = done(&lined, id, &cut).state;
        all_lie(what, &heights(&now, id, strips, gone), 0.004);
    }
    // The points that stay for them are those alone: without them the seam is as clean as it was. A change of the sections takes them along, there and back. These strips end before the
    // seam: a corner past it lies on nothing, and stays where it is.
    let (lined, strips) = with_strips(&s, id, |c, n| n[2] > 0.5 && c[0] < 0.0);
    let cut = done(&lined, id, WALL).state;
    assert!(seam(&cut) > seam(&bare));
    let there = set(&cut, id, 1, |p| p[2] *= 1.02).state;
    all_lie("a corner went up", &heights(&there, id, strips, gone), 0.01);
    let back = set(&there, id, 1, |p| p[2] /= 1.02).state;
    all_lie("and down", &heights(&back, id, strips, gone), 0.01);
    // Not one point more with each change. Made again, the seam has a point more on each flat end of the bar, with or without anything on it.
    let and_back = |s: &State| set(&set(s, id, 1, |p| p[2] *= 1.02).state, id, 1, |p| p[2] /= 1.02).state;
    let (again, bare_back) = (and_back(&back), and_back(&bare));
    assert!(seam(&back) > seam(&bare_back));
    assert_eq!((seam(&again), state(&again, id)), (seam(&back), Some(FormState::Drawn)));

    // Laid over the clean seam, they have that again.
    let (late, strips) = with_strips(&bare, id, |c, n| level(c, n) && c[0] < 3.0);
    let there = set(&late, id, 1, |p| p[2] *= 1.02).state;
    all_lie("laid on later", &heights(&there, id, strips, gone), 0.01);
    let back = set(&there, id, 1, |p| p[2] /= 1.02).state;
    all_lie("laid on later, and back", &heights(&back, id, strips, gone), 0.01);
    assert_eq!(seam(&back), seam(&bare_back));

    // To port, of a cut that is made to starboard and mirrored.
    let (s, id) = ship(&shoulders());
    let (s, strips) = with_strips(&s, id, |c, n| c[0] < -3.0 && n[2] > 0.3);
    let both = r#"{"op":"withSymmetry","args":[[{"part":ID,"axis":"x","at":0,"keep":"positive"}],[{"op":"cutPart","args":[ID,{"shapes":[{"shape":"box","args":[[5,-10,-30],[30,60,30]]}]},{"mode":"subtract"}]}]]}"#;
    all_lie("mirrored", &heights(&done(&s, id, both).state, id, strips, |p| p[0] < -4.9), 0.004);
}

#[test]
fn a_plate_stands_on_a_form_after_a_cut_as_before() {
    let (s, id) = ship(&twisted());
    let m = mesh(&s, id);
    // On the middle of one half of a bent side.
    let t = m.shape.pos.view().tris().map(|t| t.map(|p| *p)).find(|t| tri_normal(t)[2] > 0.5 && t.iter().all(|p| p[1] > 11.0 && p[1] < 17.0)).unwrap();
    let (c, n) = (scale(&add(&add(&t[0], &t[1]), &t[2]), 1.0 / 3.0), tri_normal(&t));
    let u = unit_div_hypot(&sub(&t[1], &t[0]));
    let v = cross(&n, &u);
    let s = done(&s, id, &format!(r#"{{"op":"addPlates","args":[ID,[{{"outline":[[-0.4,-0.4],[0.4,-0.4],[0.4,0.4],[-0.4,0.4]],"frame":{{"origin":{c:?},"u":{u:?},"v":{v:?}}},"lift":0.2}}]]}}"#)).state;
    let plate = s.design().parts.iter().last().unwrap().id;
    assert!(plate != id);
    let was = heights(&s, id, plate, |_| false);
    let now = heights(&done(&s, id, WALL).state, id, plate, |_| false);
    assert!(was.iter().zip(&now).all(|(a, b)| (a - b).abs() < 0.004), "{was:?}\n{now:?}");
}

/// A pocket that a round body with a net was cut with keeps the light of that body when the part it is in is changed.
#[test]
fn the_walls_of_a_round_cutter_with_a_net_keep_their_light() {
    let net = |kind: &str, args: Vec<Value>| call("addBody", vec![write_drawing(&Drawing::Body(shape_body(kind, &args).unwrap()))]);
    let s = sent(&empty_ship().unwrap(), vec![net("box", vec![nums(&[-12.0, -20.0, -8.0]), nums(&[12.0, 20.0, 8.0])])]).unwrap_or_else(|e| panic!("{}", e.message)).state;
    let s = sent(&s, vec![net("cylinder", vec![nums(&[-5.0, 2.0, 2.0]), n(3.0), n(14.0), Value::Null])]).unwrap_or_else(|e| panic!("{}", e.message)).state;
    let ids: Vec<PartId> = s.design().parts.iter().map(|p| p.id).collect();
    let (id, by) = (ids[0], ids[1]);
    let s = done(&s, id, &format!(r#"{{"op":"cutPart","args":[ID,{{"part":{by}}},{{"mode":"pocket"}}]}}"#)).state;
    let walls = |s: &State| faces_on(&mesh(s, id), |p| (length(&[p[0] + 5.0, p[1] - 2.0, 0.0]) - 3.0).abs() < 0.05);
    // The most that a corner's light leans from its triangle's normal.
    let leans = |s: &State| {
        let m = mesh(s, id);
        let of = |t: u32| m.nrm.view().tri(t).map(|l| dot(l, &tri_normal(&m.shape.pos.view().tri(t).map(|p| *p)))).into_iter().fold(1.0, f64::min);
        walls(s).iter().flat_map(|f| m.tris(*f)).map(of).filter(|x| x.is_finite()).fold(1.0, f64::min)
    };
    // The whole roof, so that the pocket stays where it is seen from above.
    let up = |s: &State| done(s, id, r#"{"op":"moveElements","args":[ID,{"points":[[12,20,8],[-12,20,8],[12,-20,8],[-12,-20,8]]},[1,0,0,0,0,1,0,0,0,0,1,2,0,0,0,1]]}"#).state;
    assert!(leans(&s) < 0.9999 && walls(&s).len() > 8 && walls(&up(&s)).len() > 8);
    assert!((leans(&up(&s)) - leans(&s)).abs() < 1e-4, "{} and then {}", leans(&s), leans(&up(&s)));
    // An earlier version left them flat with the first change.
    let flat = done(&s, id, r#"{"op":"flattenParts","args":[[ID]]}"#).state;
    assert!(leans(&flat) > 0.9999 && (leans(&up(&flat)) - leans(&s)).abs() < 1e-4, "{} and then {}", leans(&flat), leans(&up(&flat)));
}

#[test]
fn a_changed_cut_has_to_fit_and_one_that_waits_is_not_in_its_way() {
    let (s, id) = ship(&body());
    let s = with_roof(&done(&s, id, &format!("{WELL},{TRAY}")).state, id, 3.0).state;
    assert_eq!(rows(&s, id).iter().map(|r| r.fits).collect::<Vec<_>>(), [false, true]);
    let with = |step: u16, lo: Vec3, hi: Vec3| {
        let by = write_drawing(&Drawing::Body(shape_body("box", &[nums(&lo), nums(&hi)]).unwrap()));
        sent(&s, vec![call("setCutter", vec![n(id.0), n(step), by])])
    };
    let now = with(2, [1.0, 24.0, 0.5], [4.0, 29.0, 6.0]).unwrap_or_else(|e| panic!("{}", e.message)).state;
    assert!(mesh(&now, id).shape.pos.view().iter().any(|p| *p == [1.0, 24.0, 0.5]));
    assert_eq!(rows(&now, id).iter().map(|r| r.fits).collect::<Vec<_>>(), [false, true]);
    // Off the hull, the one that is changed is refused, and so is the one that waits.
    for step in [1, 2] {
        let e = with(step, [1.0, 24.0, 20.0], [4.0, 29.0, 26.0]).err().expect("not refused");
        assert!(e.message.contains("no longer fits"), "{}", e.message);
    }
    // One that is given a shape that fits is made.
    let made = with(1, [1.0, 4.0, 1.0], [4.0, 9.0, 6.0]).unwrap_or_else(|e| panic!("{}", e.message)).state;
    assert!(rows(&made, id).iter().all(|r| r.fits));
}

#[test]
fn finalize_leaves_it_out() {
    let (bare, id) = ship(&body());
    let low = with_roof(&done(&bare, id, WELL).state, id, 3.0).state;
    let never = with_roof(&bare, id, 3.0).state;
    // Finalize is handed the design alone, refuses by what the check finds there, and hands its faces on. The check's compressor is the host's of the module; the one here
    // finds everything small.
    let why = |s: &State| {
        let compressor = Some(Compressor { compress: Box::new(|_| vec![0; 64]), name: "none".into() });
        let found = check_design(s.design(), &CheckOptions { compressor, ..CheckOptions::default() }).unwrap_or_else(|e| panic!("{}", e.message));
        finalize_refusals(&found).into_iter().map(|p| (p.id, p.detail)).collect::<Vec<_>>()
    };
    // It is refused for nothing more than the form that never had the cut, and the game gets the same faces.
    assert_eq!(why(&low), why(&never));
    super::outlines::same_outlines(&mesh(&low, id), &mesh(&never, id)).unwrap();
    // The ship's own notes have it still.
    assert_eq!(form_of(&low, id).steps.len(), 1);
}

/// Of the edges that bend by 1.5 to 15 degrees, how many are lit smooth and how many aren't.
fn round_edges(m: &Mesh) -> [usize; 2] {
    let key = |p: &Vec3| p.map(|x| (x + 0.0).to_bits());
    let near = |a: &Vec3, b: &Vec3, deg: f64| dot(a, b) > cos(deg.to_radians());
    let mut seen: HashMap<[[u64; 3]; 2], [Vec3; 3]> = HashMap::new();
    let mut out = [0, 0];
    for (t, light) in m.shape.pos.view().tris().zip(m.nrm.view().tris()) {
        let own = unit_div_hypot(&cross(&sub(t[2], t[0]), &sub(t[1], t[0])));
        for (i, j) in [(0, 1), (1, 2), (2, 0)] {
            let (i, j) = if key(t[i]) < key(t[j]) { (i, j) } else { (j, i) };
            let Some([n, a, b]) = seen.insert([key(t[i]), key(t[j])], [own, *light[i], *light[j]]) else { continue };
            if near(&own, &n, 15.0) && !near(&own, &n, 1.5) {
                out[usize::from(!(near(&a, light[i], 1.0) && near(&b, light[j], 1.0)))] += 1;
            }
        }
    }
    out
}

/// A round pocket with 48 sides, 4 ft deep, cut with an outline.
fn round_pocket() -> String {
    let at = |k: u32| f64::from(k) * std::f64::consts::TAU / 48.0;
    let ring: Vec<[f64; 2]> = (0..48).map(|k| [3.0 * cos(at(k)), 3.0 * sin(at(k))]).collect();
    format!(r#"{{"op":"cutPart","args":[ID,{{"profile":{ring:?},"frame":{{"origin":[0,10,10],"u":[1,0,0],"v":[0,1,0]}},"depth":4}},{{"mode":"pocket"}}]}}"#)
}

#[test]
fn a_round_wall_stays_smooth_when_its_form_is_made_again() {
    let (s, id) = ship(&body());
    let united = r#"{"op":"addPartOfType","args":["Hull",{"faces":{"shapes":[{"shape":"cylinder","args":[[0,10,8],3,9,48]}]}}]},{"op":"cutPart","args":[ID,{"part":OTHER},{"mode":"union"}]}"#;
    let united = united.replace("OTHER", &(id.0 + 1).to_string());
    for (what, edits) in [("a pocket", round_pocket()), ("a round part united", united)] {
        let mut now = done(&s, id, &edits).state;
        assert_eq!(round_edges(&mesh(&now, id)), [48, 0], "{what}");
        for z in [11.0, 10.5] {
            now = with_roof(&now, id, z).state;
            assert_eq!(round_edges(&mesh(&now, id)), [48, 0], "{what}, the roof at {z}");
            check_closed_solid("the hull", &mesh(&now, id), "it").unwrap();
        }
    }
    // It is smooth as well when it comes back after a while in which it didn't fit.
    let low = with_roof(&done(&s, id, &round_pocket()).state, id, 3.5).state;
    assert_eq!((rows(&low, id)[0].fits, round_edges(&mesh(&low, id))), (false, [0, 0]));
    assert_eq!(round_edges(&mesh(&with_roof(&low, id, 10.0).state, id)), [48, 0]);
}

#[test]
fn a_flat_wall_stays_flat() {
    let (s, id) = ship(&body());
    let s = done(&s, id, &format!(r#"{},{{"op":"flattenParts","args":[[ID]]}}"#, round_pocket())).state;
    assert_eq!(round_edges(&mesh(&s, id)), [0, 48]);
    assert_eq!(round_edges(&mesh(&with_roof(&s, id, 11.0).state, id)), [0, 48]);
    let low = with_roof(&s, id, 3.5).state;
    assert_eq!(round_edges(&mesh(&with_roof(&low, id, 10.0).state, id)), [0, 48]);
}

/// A bar 16 by 10 ft and 40 long that turns by 3 degrees every 4 ft, so that all its sides are bent.
fn twisted() -> FormDrawing {
    let ring = |k: u32| {
        let (c, s) = (cos((3.0 * f64::from(k)).to_radians()), sin((3.0 * f64::from(k)).to_radians()));
        [[8.0, -5.0], [8.0, 5.0], [-8.0, 5.0], [-8.0, -5.0]].map(|[x, z]| [c * x - s * z, s * x + c * z, 0.0])
    };
    let rings: Vec<(f64, [Vec3; 4])> = (0..11).map(|k| (4.0 * f64::from(k), ring(k))).collect();
    drawn_along(Axis::Y, false, &rings.iter().map(|(at, r)| (*at, &r[..])).collect::<Vec<_>>())
}

/// All of it past x 4 taken off.
const WALL: &str = r#"{"op":"cutPart","args":[ID,{"shapes":[{"shape":"box","args":[[4,-10,-30],[30,60,30]]}]},{"mode":"subtract"}]}"#;

#[test]
fn a_cut_through_a_twisted_side_is_not_shaped_by_hand() {
    let (s, id) = ship(&twisted());
    let cut = done(&s, id, WALL).state;
    assert!(form_of(&cut, id).print != FormPrint::None && state(&cut, id) == Some(FormState::Drawn));
    let next = set(&cut, id, 1, |p| p[2] *= 1.02);
    assert_eq!((by_hand(&next), state(&next.state, id)), (None, Some(FormState::Drawn)));
    // Nor is one that was turned, scaled or mirrored whole, or copied.
    for m in [[0.0, -2.0, 0.0, 30.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 2.0, 5.0, 0.0, 0.0, 0.0, 1.0], scaling(&[-1.0, 1.0, 1.0])] {
        let moved = done(&next.state, id, &format!(r#"{{"op":"transformParts","args":[[ID],{m:?}]}}"#)).state;
        assert_eq!(state(&moved, id), Some(FormState::Drawn), "{m:?}");
        assert_eq!(by_hand(&set(&moved, id, 1, |p| p[2] *= 1.01)), None, "{m:?}");
    }
    let two = done(&next.state, id, r#"{"op":"duplicatePart","args":[ID,[1,0,0,90,0,1,0,0,0,0,1,0,0,0,0,1]]}"#).state;
    let copy = two.design().parts.iter().map(|p| p.id).find(|x| *x != id).unwrap();
    assert_eq!(state(&two, copy), Some(FormState::Drawn));
}

#[test]
fn a_line_cut_by_hand_still_is() {
    // Over the end of each, across what the wall left.
    let line = |x: f64| format!(r#"{{"op":"knifeCut","args":[ID,{{"lines":[{{"points":[[-8,0,{x}],[4,0,{x}]],"along":[0,1,0]}}]}}]}}"#);
    for (f, z) in [(twisted(), 1.0), (body(), 3.0)] {
        let (s, id) = ship(&f);
        let lined = done(&done(&s, id, WALL).state, id, &line(z)).state;
        assert_eq!(state(&lined, id), Some(FormState::ByHand));
        assert!(by_hand(&set(&lined, id, 1, |p| p[2] *= 1.02)).is_some());
        // Neither a cut nor a slice after it hides it.
        let more = done(&lined, id, r#"{"op":"slicePart","args":[ID,{"point":[0,38,0],"normal":[0,1,0]}]}"#).state;
        assert_eq!(state(&more, id), Some(FormState::ByHand));
    }
    // Told by its place, where the surface is as it was drawn.
    let (s, id) = ship(&body());
    let told = done(&s, id, &format!(r#"{},{{"op":"redraw","args":[ID]}}"#, line(3.0).replace("[4,0", "[8,0")));
    let note = by_hand(&told).expect("nothing is said of the line");
    assert!(note.contains("a line cut into it near (") && note.contains(", 0.0, 3.0)"), "{note}");
}

#[test]
fn a_moved_corner_still_is() {
    let (s, id) = ship(&body());
    let s = done(&s, id, WELL).state;
    // Pulled out of the hull, and pushed into it along its side.
    for (by, z) in [(1.4, "11.4"), (-1.4, "8.6")] {
        let moved = format!(r#"{{"op":"moveElements","args":[ID,{{"points":[[8,20,10]]}},[1,0,0,0,0,1,0,0,0,0,1,{by},0,0,0,1]]}}"#);
        let shaped = done(&s, id, &moved).state;
        assert_eq!(state(&shaped, id), Some(FormState::ByHand));
        let next = set(&shaped, id, 0, |p| p[0] = 9.0);
        let note = by_hand(&next).expect("nothing is said of the corner");
        assert!(note.contains(&format!("1 corner moved by 1.4 ft, near (8.0, 20.0, {z})")), "{note}");
        assert_eq!(state(&next.state, id), Some(FormState::Drawn));
        // A cut after it, or in one edit with it, doesn't make it Drydock's own, nor one of an earlier version: what was done to it is known.
        let bare = done(&ship(&body()).0, id, &moved).state;
        let unprinted = Drawing::Form(FormDrawing { print: FormPrint::None, ..form_of(&bare, id) });
        let unprinted = State::new(bare.design().clone(), with_drawing(bare.companion(), id, Some(unprinted)).unwrap());
        for (s, edits, steps) in [(&s, format!("{moved},{TRAY}"), 2), (&s, format!(r#"{{"op":"withLinked","args":[[],[{moved},{TRAY}]]}}"#), 2), (&unprinted, TRAY.to_owned(), 1)] {
            let cut = done(s, id, &edits).state;
            assert_eq!((form_of(&cut, id).steps.len(), state(&cut, id)), (steps, Some(FormState::ByHand)), "{edits}");
            let next = set(&cut, id, 0, |p| p[0] = 9.0);
            // The rim of the cut beside it moved with it.
            assert!(by_hand(&next).is_some_and(|n| n.contains(&format!("1.4 ft, near (8.0, 20.0, {z})"))), "{edits}: {:?}", next.told.notes);
        }
    }
}

#[test]
fn a_ship_without_prints_opens_and_saves_the_same() {
    let (s, id) = ship(&body());
    let s = done(&s, id, WELL).state;
    let old = Drawing::Form(FormDrawing { print: FormPrint::None, ..form_of(&s, id) });
    let text = write(&with_drawing(s.companion(), id, Some(old)).unwrap(), None);
    assert!(!text.contains("\"print\""));
    let back = State::new(s.design().clone(), read(&text, &ReadCompanionO::default()).companion);
    // Looked at the old way, which writes nothing down.
    assert_eq!((state(&back, id), rows(&back, id)[0].fits), (Some(FormState::Drawn), true));
    assert_eq!(write(back.companion(), None), text);
    // Its next change gives it one.
    let next = with_roof(&back, id, 11.0);
    assert!(by_hand(&next).is_none() && form_of(&next.state, id).print != FormPrint::None);
}
