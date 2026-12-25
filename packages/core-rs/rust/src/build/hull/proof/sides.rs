// SPDX-License-Identifier: MIT
//! Any Hull or Mesh part on both sides of the ship, and that the two stay across from each other when one is moved (build/hull/both_sides.rs).

use super::forms::{call, is_mirror_of, lit, mesh, n, nacelle, ship, stepped, then};
use crate::build::hull::both_sides::copy_across;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::format::view::{object, text};
use crate::interior::proof::{after, edits_of, empty_ship};
use crate::model::edit::{read_list, Budget, Edit, State};
use crate::wire::Value;

/// A ship with one box of a type, from `x0` to `x1` across.
fn a_box(ty: &str, x0: f64, x1: f64) -> (State, PartId) {
    let e = format!(r#"[{{"op":"addPartOfType","args":["{ty}",{{"faces":{{"shapes":[{{"shape":"box","args":[[{x0},0,0],[{x1},4,2]]}}]}}}}]}}]"#);
    let s = after(&empty_ship().unwrap(), edits_of(&e)).unwrap_or_else(|e| panic!("{}", e.message));
    let id = s.design().parts.iter().last().unwrap().id;
    (s, id)
}
fn both(s: &State, id: PartId, on: bool) -> State {
    then(s, "setBothSides", vec![n(id.0), Value::Bool(on)])
}
fn refused(s: &State, id: PartId) -> SohError {
    super::forms::sent(s, vec![call("setBothSides", vec![n(id.0), Value::Bool(true)])]).err().unwrap()
}
fn other_of(s: &State, id: PartId) -> PartId {
    copy_across(s.companion(), id).expect("a copy across")
}
fn shifted(by: [f64; 3]) -> Value {
    Value::List([1.0, 0.0, 0.0, by[0], 0.0, 1.0, 0.0, by[1], 0.0, 0.0, 1.0, by[2], 0.0, 0.0, 0.0, 1.0].map(n).to_vec())
}
fn move_of(ids: &[PartId], m: Value) -> Vec<Edit> {
    read_list(vec![call("transformParts", vec![Value::List(ids.iter().map(|id| n(id.0)).collect()), m])], &mut Budget::default()).unwrap()
}
fn least_x(s: &State, id: PartId) -> f64 {
    mesh(s, id).shape.pos.view().iter().map(|p| p[0]).fold(f64::INFINITY, f64::min)
}

#[test]
fn any_part_gets_its_linked_mirror_image_and_loses_it_again() {
    for ty in ["Hull", "Mesh"] {
        let (s, id) = a_box(ty, 10.0, 14.0);
        let two = both(&s, id, true);
        let port = other_of(&two, id);
        assert!(is_mirror_of(&mesh(&two, id), &mesh(&two, port)));
        // It follows, whichever is changed.
        for one in [id, port] {
            let glows = then(&two, "setFaceAttributes", vec![n(one.0), Value::List(vec![n(0)]), object([("selfIllumination", n(0.5))])]);
            assert_eq!((lit(&glows, id).len(), lit(&glows, port).len()), (1, 1));
        }
        // Again is nothing; off, the picked one is left, whichever that is.
        assert!(both(&two, id, true).same(&two));
        for one in [id, port] {
            let off = both(&two, one, false);
            assert_eq!(off.design().parts.iter().map(|p| p.id).collect::<Vec<_>>(), [one]);
            assert!(off.companion().links.is_empty() && both(&off, one, false).same(&off));
        }
    }
}

#[test]
fn symmetry_about_its_own_middle_goes_off_and_other_symmetry_stays() {
    let (s, id) = a_box("Hull", 10.0, 14.0);
    for (axis, at, stays) in [("x", 12.0, false), ("z", 1.0, true)] {
        let kept = then(&s, "setLiveSymmetry", vec![n(id.0), object([("axis", text(axis)), ("at", n(at)), ("keep", text("positive"))])]);
        let two = both(&kept, id, true);
        let port = other_of(&two, id);
        assert_eq!([id, port].map(|p| two.companion().symmetry.contains_key(&p)), [stays; 2], "{axis}");
    }
}

#[test]
fn one_over_the_middle_or_of_another_type_is_refused() {
    let (s, id) = a_box("Hull", -2.0, 2.0);
    assert!(refused(&s, id).message.contains("middle"));
    let (s, id) = a_box("Decal", 10.0, 14.0);
    assert!(refused(&s, id).message.contains("Hull or Mesh"));
}

#[test]
fn moving_one_moves_the_other() {
    let (b, id) = a_box("Mesh", 10.0, 14.0);
    let (f, form) = ship(&nacelle());
    for (s, id) in [(both(&b, id, true), id), (both(&f, form, true), form)] {
        let port = other_of(&s, id);
        let (from, turn) = (least_x(&s, id), Value::List([0.8, -0.6, 0.0, 0.0, 0.6, 0.8, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0].map(n).to_vec()));
        for (m, out) in [(shifted([3.0, 5.0, 1.0]), Some(3.0)), (turn, None)] {
            for one in [id, port] {
                let (now, notes) = stepped(&s, move_of(&[one], m.clone()));
                assert_eq!(copy_across(now.companion(), id), Some(port));
                assert!(is_mirror_of(&mesh(&now, id), &mesh(&now, port)));
                assert!(notes.iter().any(|x| x.contains("both sides of the ship")), "{notes:?}");
                if let Some(out) = out {
                    // To starboard: the starboard one goes out, the port one in, and each takes the other along.
                    assert!((least_x(&now, id) - from - if one == id { out } else { -out }).abs() < 1e-9);
                }
            }
        }
        // Both picked go as they are told, and one that stood elsewhere goes by itself.
        let (now, _) = stepped(&s, move_of(&[id, port], shifted([1.0, 0.0, 0.0])));
        assert!((least_x(&now, id) - from - 1.0).abs() < 1e-9 && copy_across(now.companion(), id).is_none());
        let (alone, _) = stepped(&now, move_of(&[id], shifted([0.0, 2.0, 0.0])));
        assert!(is_same(&now, &alone, port));
        // The box again puts the other one back across, in place of a second.
        let back = both(&now, id, true);
        assert_eq!((back.design().parts.iter().count(), copy_across(back.companion(), id)), (2, Some(port)));
        assert!(is_mirror_of(&mesh(&back, id), &mesh(&back, port)));
    }
}
fn is_same(a: &State, b: &State, id: PartId) -> bool {
    mesh(a, id).shape.pos.view().iter().eq(mesh(b, id).shape.pos.view().iter())
}

#[test]
fn what_stands_on_a_moved_form_goes_once_on_each_side() {
    let (s, id) = ship(&nacelle());
    let s = both(&s, id, true);
    let (s, _) = stepped(&s, edits(r#"[{"op":"addPartOfType","args":["Mesh",{"faces":{"shapes":[{"shape":"box","args":[[13,9,3],[15,11,4]]}]}}]}]"#));
    let block = s.design().parts.iter().map(|p| p.id).filter(|p| copy_across(s.companion(), *p).is_some()).nth(2).unwrap();
    let there = other_of(&s, block);
    let (now, _) = stepped(&s, move_of(&[id], shifted([2.0, 0.0, 0.0])));
    assert!((least_x(&now, block) - least_x(&s, block) - 2.0).abs() < 1e-9);
    assert!(is_mirror_of(&mesh(&now, block), &mesh(&now, there)));
    assert!(is_mirror_of(&mesh(&now, id), &mesh(&now, other_of(&s, id))));
}
fn edits(json: &str) -> Vec<Edit> {
    read_list(edits_of(json), &mut Budget::default()).unwrap()
}
