// SPDX-License-Identifier: MIT
//! What a part was drawn with, through what edits do to parts, the file, and a Drydock that doesn't know it (companion/drawings.rs).

use super::super::forms::FormState;
use super::forms::{body, form, mesh, n, ship, state, then, whole_of_half, with_faces};
use crate::build::paste::{clip_of, clip_sheets, PasteParts};
use crate::companion::drawings::{carry_drawings, drawing_of, forget_strangers, read_drawing, with_drawing, with_stands_on, write_drawing, Drawing, FormDrawing, FormPrint, FormStep, StandsOn};
use crate::companion::game_textures::GameImages;
use crate::companion::index::ReadCompanionO;
use crate::companion::text::{read, write};
use crate::companion::{Companion, Text};
use crate::format::parts::PartId;
use crate::format::view::{nums, object, text};
use crate::js::json::{parse, stringify};
use crate::model::args::FromValue;
use crate::model::edit::{run, Cx, Edit, State};
use crate::model::mat4::{translation, Mat4};
use crate::wire::Value;
use std::collections::BTreeMap;
use std::sync::Arc;

const DRAWN: Option<FormState> = Some(FormState::Drawn);

fn matrix(m: &Mat4) -> Value {
    Value::List(m.iter().map(|x| n(*x)).collect())
}
fn drawn_parts(c: &Companion) -> Vec<u16> {
    c.drawings.iter().flat_map(|x| x.parts.keys()).map(|id| id.0).collect()
}
/// A quarter turn about z, twice as large, and off to the side.
const MOVE: Mat4 = [0.0, -2.0, 0.0, 30.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 2.0, 5.0, 0.0, 0.0, 0.0, 1.0];

/// The companion's text without a space or a line break between its values.
fn compact(c: &Companion) -> String {
    stringify(&parse(&write(c, None)).unwrap(), None)
}

#[test]
fn it_goes_along_with_a_move_and_a_copy_has_its_own() {
    let (s, id) = ship(&body());
    let moved = then(&s, "transformParts", vec![Value::List(vec![n(id.0)]), matrix(&MOVE)]);
    assert_eq!((form(&moved, id).frame, state(&moved, id)), (MOVE, DRAWN));
    let copied = then(&moved, "duplicatePart", vec![n(id.0), matrix(&translation(&[0.0, 100.0, 0.0]))]);
    let copy = copied.design().parts.iter().map(|p| p.id).find(|x| *x != id).unwrap();
    assert_eq!((drawn_parts(copied.companion()).len(), state(&copied, copy), state(&copied, id)), (2, DRAWN, DRAWN));
    // Each its own: the first may go.
    let one = then(&copied, "deletePart", vec![n(id.0)]);
    assert_eq!((drawn_parts(one.companion()), state(&one, copy)), (vec![copy.0], DRAWN));
}

#[test]
fn linked_copies_share_one_until_they_are_parted() {
    let (s, id) = ship(&body());
    let mirror: Mat4 = [-1.0, 0.0, 0.0, 60.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
    let s = then(&s, "duplicateLinked", vec![n(id.0), matrix(&mirror)]);
    let copy = s.design().parts.iter().map(|p| p.id).find(|x| *x != id).unwrap();
    assert_eq!((drawn_parts(s.companion()), drawing_of(s.companion(), copy).map(|x| (x.part, x.matrix))), (vec![id.0], Some((id, mirror))));
    assert_eq!(state(&s, copy), DRAWN);
    // One moved alone is drawn where it is now.
    let moved = then(&s, "transformParts", vec![Value::List(vec![n(id.0)]), matrix(&MOVE)]);
    assert_eq!((state(&moved, id), state(&moved, copy)), (DRAWN, DRAWN));
    // The one that has it goes, and the other one has it.
    let left = then(&moved, "deletePart", vec![n(id.0)]);
    assert_eq!((drawn_parts(left.companion()), state(&left, copy)), (vec![copy.0], DRAWN));
    let parted = then(&s, "unlinkPart", vec![n(id.0)]);
    assert_eq!((drawn_parts(parted.companion()).len(), state(&parted, id), state(&parted, copy)), (2, DRAWN, DRAWN));
}

#[test]
fn it_comes_along_in_a_paste_and_with_a_placed_prop() {
    let (s, id) = ship(&body());
    let c = with_stands_on(s.companion(), id, Some(StandsOn::Nothing)).unwrap();
    let s = State::new(s.design().clone(), c);
    let clip = clip_of(s.design(), &[id]).unwrap();
    let sheets = clip_sheets(s.design(), s.companion(), &[id]).unwrap().expect("nothing taken along");
    let sheets = Some(read(&sheets, &ReadCompanionO::default()).companion);
    let paste = PasteParts { clip, matrix: MOVE, game: GameImages::default(), sheets };
    let now = run(&Edit::internal(Arc::new(paste)), &s, &mut Cx::default()).unwrap_or_else(|e| panic!("{}", e.message)).state;
    let new = now.design().parts.iter().map(|p| p.id).find(|x| *x != id).unwrap();
    assert_eq!((state(&now, new), form(&now, new).frame), (DRAWN, MOVE));
    assert_eq!(now.companion().drawings.as_ref().unwrap().stands_on.get(&new), Some(&StandsOn::Nothing));

    // A placed prop's parts: a form comes along, and what a part had that has none there goes.
    let one = |c: &Arc<Companion>, id: u16| with_drawing(c, PartId(id), Some(Drawing::Form(body()))).unwrap();
    let library = one(&one(&Arc::default(), 7), 8);
    let library = with_stands_on(&library, PartId(7), Some(StandsOn::Form(PartId(3)))).unwrap();
    let here = one(&Arc::default(), 22);
    let parts: BTreeMap<PartId, PartId> = [(7, 20), (8, 21), (9, 22)].map(|(a, b)| (PartId(a), PartId(b))).into();
    let c = carry_drawings(here, &library, &parts, &translation(&[4.0, 0.0, 0.0]));
    assert_eq!(drawn_parts(&c), [20, 21]);
    let Drawing::Form(f) = &**c.drawings.as_ref().unwrap().parts.get(&PartId(20)).unwrap() else { panic!("not a form") };
    assert_eq!(f.frame[3], body().frame[3] + 4.0);
    assert!(c.drawings.as_ref().unwrap().stands_on.is_empty());
}

#[test]
fn a_part_taken_off_has_none_and_a_joined_one_counts_as_shaped_by_hand() {
    let (s, id) = ship(&body());
    let faces = mesh(&s, id).faces();
    let how = object([("elements", object([("faces", Value::List((0..faces / 2).map(n).collect()))]))]);
    let parted = then(&s, "separateParts", vec![n(id.0), how]);
    let piece = parted.design().parts.iter().map(|p| p.id).find(|x| *x != id).unwrap();
    assert_eq!((drawn_parts(parted.companion()), state(&parted, id), state(&parted, piece)), (vec![id.0], Some(FormState::ByHand), None));
    let (more, other) = with_faces(&s, &[vec![[0.0, 0.0, 30.0], [1.0, 0.0, 30.0], [1.0, 1.0, 30.0]]]);
    let joined = then(&more, "joinParts", vec![n(id.0), Value::List(vec![n(other.0)])]);
    assert_eq!(state(&joined, id), Some(FormState::ByHand));
    let gone = then(&more, "joinParts", vec![n(other.0), Value::List(vec![n(id.0)])]);
    assert!(gone.companion().drawings.is_none());
}

#[test]
fn it_is_written_as_it_was_read_and_an_older_drydock_keeps_it() {
    let mut f = body();
    f.steps = vec![FormStep { op: "slicePart".to_owned(), args: vec![Value::Null, object([("offset", n(3.0))])], extra: None }];
    f.print = FormPrint::Of { surface: std::array::from_fn(|k| k as f64 / 3.0), triangles: 40, joined: 18, edges: 812.25 };
    let x = Drawing::Form(f.clone());
    assert_eq!(read_drawing(&write_drawing(&x)), Ok(x));
    let c = with_drawing(&Arc::default(), PartId(3), Some(Drawing::Form(f))).unwrap();
    let c = with_stands_on(&c, PartId(4), Some(StandsOn::Form(PartId(3)))).unwrap();
    let whole = compact(&c);
    let back = read(&whole, &ReadCompanionO::default());
    assert!(back.warnings.is_empty() && back.companion.drawings == c.drawings, "{:?}", back.warnings);
    assert!(!write(&Companion::default(), None).contains("drawings"));
    // To an older one the key is one it doesn't know.
    let older = compact(&read(&whole.replace("\"drawings\"", "\"sketchbook\""), &ReadCompanionO::default()).companion);
    assert_eq!(read(&older.replace("\"sketchbook\"", "\"drawings\""), &ReadCompanionO::default()).companion.drawings, c.drawings);
    // One of a newer version stays whole, and nothing is put beside it.
    let newer = read(&whole.replace("\"version\":1", "\"version\":2"), &ReadCompanionO::default());
    assert!(newer.companion.drawings.is_none() && newer.warnings.len() == 1, "{:?}", newer.warnings);
    assert!(compact(&newer.companion).contains("\"version\":2"));
    assert!(with_drawing(&newer.companion, PartId(9), Some(Drawing::Form(body()))).is_err());
    // One record that can't be read is told and kept, and the others are there.
    let broken = read(&whole.replace("\"parts\":{", "\"parts\":{\"5\":{\"kind\":\"cloud\"},"), &ReadCompanionO::default());
    assert_eq!((drawn_parts(&broken.companion), broken.warnings.len()), (vec![3], 1));
    assert!(compact(&broken.companion).contains("cloud"));
}

#[test]
fn a_form_without_a_print_has_no_key_for_it_and_a_caller_cant_give_one() {
    let bare = write_drawing(&Drawing::Form(body()));
    assert!(matches!(&bare, Value::Obj(m) if m.get("print").is_none()));
    let printed = FormDrawing { print: FormPrint::Of { surface: [0.5; 11], triangles: 12, joined: 6, edges: 90.0 }, ..body() };
    let given = write_drawing(&Drawing::Form(printed));
    assert!(matches!(&given, Value::Obj(m) if m.get("print").is_some()));
    assert_eq!(FormDrawing::from_value(&given, "shape").unwrap(), body());
}

#[test]
fn what_cant_be_a_drawing_is_refused() {
    let no = |change: &dyn Fn(&mut crate::companion::drawings::FormDrawing)| {
        let mut f = body();
        change(&mut f);
        read_drawing(&write_drawing(&Drawing::Form(f))).err().expect("not refused")
    };
    assert!(no(&|f| f.corners[1] = f.corners[0].clone()).contains("id of its own"));
    assert!(no(&|f| f.corners[1] = Text::from("-c1")).contains("id of its own"));
    // Of a form that isn't a half it is a corner like any other.
    let whole = Drawing::Form(whole_of_half(&body()));
    assert_eq!(read_drawing(&write_drawing(&whole)), Ok(whole));
    assert!(no(&|f| f.sections[1].id = f.sections[0].id.clone()).contains("id of its own"));
    assert!(no(&|f| f.sections.truncate(1)).contains("sections"));
    assert!(no(&|f| f.sections[2].places[0][0] = -1.0).contains("past the middle"));
    assert!(no(&|f| f.sections[2].radii.truncate(1)).contains("1 radii"));
}

#[test]
fn a_number_that_was_given_again_isnt_the_form() {
    let (s, id) = ship(&body());
    let kept = forget_strangers(s.companion(), s.design());
    assert!(Arc::ptr_eq(&kept, s.companion()));
    // Shaped by hand in one place it is still the form.
    let (other, _) = with_faces(&crate::interior::proof::empty_ship().unwrap(), &[vec![[0.0, 0.0, 30.0], [1.0, 0.0, 30.0], [1.0, 1.0, 30.0]]]);
    assert_eq!(other.design().parts.iter().last().unwrap().id, id);
    assert!(forget_strangers(s.companion(), other.design()).drawings.is_none());
    // One that is all inside a box united with it is still the form, and so is one that an intersection left only a box of. Neither has a corner or a face of its own left.
    for (low, high, mode) in [([-20.0, -10.0, -10.0], [20.0, 50.0, 20.0], "union"), ([-3.0, 5.0, 2.0], [3.0, 10.0, 6.0], "intersect")] {
        let one = object([("shape", text("box")), ("args", Value::List(vec![nums(&low), nums(&high)]))]);
        let s = then(&s, "cutPart", vec![n(id.0), object([("shapes", Value::List(vec![one]))]), object([("mode", text(mode))])]);
        assert_eq!((mesh(&s, id).shape.pos.view().iter().all(|p| (0..3).all(|k| p[k] == low[k] || p[k] == high[k])), form(&s, id).steps.len()), (true, 1), "{mode}");
        assert!(Arc::ptr_eq(&forget_strangers(s.companion(), s.design()), s.companion()), "{mode}");
        assert!(forget_strangers(s.companion(), other.design()).drawings.is_none(), "{mode}");
    }
    // One whose part isn't there at all is a stale entry, which the user is asked about.
    let none = crate::interior::proof::empty_ship().unwrap();
    assert!(Arc::ptr_eq(&forget_strangers(s.companion(), none.design()), s.companion()));
}
