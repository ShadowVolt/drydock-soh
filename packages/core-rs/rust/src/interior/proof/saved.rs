// SPDX-License-Identifier: MIT
//! What an edit writes can be read again: a room cut through a curve, moves by rounded numbers, a blank name, the user's own walked part cut
//! into several, and a record that a newer Drydock made.

use super::kept_rooms::refused;
use super::room_edits::{is_sound, made, named, then};
use super::rooms::{at, hull, rect, room};
use super::bytes;
use crate::companion::index::read_companion;
use crate::companion::{Companion, OwnedJob, Space, Walked};
use crate::interior::read::room_list;
use crate::interior::shape::{pieces_of, straight_outline};
use crate::model::edit::State;
use crate::vec3::area_twice;
use std::sync::Arc;

/// The ship with its record saved and read again: nothing of the rooms is kept aside, and saved once more it is the same.
#[track_caller]
pub(super) fn read_again(what: &str, s: &State) -> State {
    let text = bytes(s).unwrap().1;
    let read = read_companion(&text, &Default::default());
    assert_eq!(read.warnings, Vec::<String>::new(), "{what}");
    let next = State::new(s.design().clone(), read.companion);
    assert!(bytes(&next).unwrap().1 == text, "{what}: saved again it is the same");
    next
}

fn area(s: &State, name: &str) -> f64 {
    pieces_of(&named(s, name).seen).iter().map(|p| area_twice(&straight_outline(&p.outline, 0.001).0).abs() / 2.0).sum()
}

fn hall(size: &str, looks: bool) -> State {
    let s = made(&[hull("[-40,-40,-6]", "[40,40,30]"), format!(r#"{{"op":"makeRoom","args":[{{"starter":"round","size":{size},"frame":{}}},{{"name":"Hall"}}]}}"#, at(0.0, 0.0, 0.0))]);
    if !looks {
        return s;
    }
    let key = super::room_edits::key(&s, "Hall");
    let mut e = (**s.companion().rooms.as_ref().unwrap()).clone();
    e.rooms.insert(key.as_str().into(), Arc::new(crate::companion::RoomRecord { walked: Walked::Nowhere, ..(*named(&s, "Hall")).clone() }));
    let s = State::new(s.design().clone(), Arc::new(Companion { rooms: Some(Arc::new(e)), ..(**s.companion()).clone() }));
    then(&s, &format!(r#"{{"op":"setRoom","args":["{key}",{{"access":1}}]}}"#))
}

/// A hall with two half circles for ends (at x 12), and one that is a whole circle: each cut so that a half is one arc and the cut.
#[test]
fn a_room_cut_across_a_curve_is_read_again() {
    for looks in [false, true] {
        for (size, x) in [("[40,16,10]", 16.0), ("[40,16,10]", 12.0), ("[40,16,10]", 14.0), ("[40,16,10]", 0.0), ("[36,36,10]", 13.0), ("[36,36,10]", 0.0)] {
            let s = hall(size, looks);
            let whole = area(&s, "Hall");
            for line in [format!("[[{x},-30],[{x},30]]"), format!("[[{x},30],[{x},-30]]"), format!("[[30,{x}],[-30,{x}]]")] {
                let what = format!("{size} cut along {line}, looks only {looks}");
                let edit = format!(r#"{{"op":"splitRoom","args":["@Hall",{line}]}}"#);
                if line.starts_with("[[30,") && x > 7.0 && size.starts_with("[40") {
                    continue;
                }
                let two = then(&s, &edit);
                if !looks {
                    is_sound(&what, &two);
                }
                let two = read_again(&what, &two);
                let (a, b) = (area(&two, "Hall"), area(&two, "Hall 2"));
                assert!((a + b - whole).abs() < 0.6 && a.min(b) > 1.0, "{what}: {a} and {b} of {whole}");
            }
        }
    }
    // A quarter circle cut off through its own two ends.
    let s = hall("[36,36,10]", false);
    let two = read_again("a quarter", &then(&s, r#"{"op":"splitRoom","args":["@Hall",[[18,0],[0,18]]]}"#));
    let (a, b) = (area(&two, "Hall"), area(&two, "Hall 2"));
    let circle = std::f64::consts::PI * 18.0 * 18.0;
    assert!((a.min(b) - (circle / 4.0 - 162.0)).abs() < 0.6 && (a + b - circle).abs() < 0.6, "{a} and {b}");
}

/// 45 degrees to six digits is 6e-7 off a turn, within what is taken for one; the error must not add up in the record.
#[test]
fn a_room_turned_by_rounded_numbers_is_read_again() {
    let mut s = made(&super::joints::cabin_door());
    let turn = "[0.707107,-0.707107,0,0,0.707107,0.707107,0,0,0,0,1,0,0,0,0,1]";
    for i in 0..5 {
        s = then(&s, &format!(r#"{{"op":"moveRooms","args":[["@Cabin","@Corridor"],{turn}]}}"#));
        s = read_again(&format!("turned {} times", i + 1), &s);
    }
    is_sound("turned", &s);
    // The Model tools' own move of the same parts.
    let ids: Vec<String> = s.design().parts.iter().filter(|p| p.ty != crate::format::part_types::HULL).map(|p| p.id.to_string()).collect();
    for m in [turn, "[0.8660254,-0.5,0,0,0.5,0.8660254,0,0,0,0,1,0,0,0,0,1]"] {
        let s = then(&s, &format!(r#"{{"op":"transformParts","args":[[{}],{m}]}}"#, ids.join(",")));
        read_again("turned as parts", &then(&s, &format!(r#"{{"op":"transformParts","args":[[{}],{m}]}}"#, ids.join(","))));
    }
    // One that isn't a turn is refused.
    assert!(refused_as(&s, r#"{"op":"moveRooms","args":[["@Cabin"],[0.707,-0.707,0,0,0.707,0.707,0,0,0,0,1,0,0,0,0,1]]}"#).contains("a turn and a move"));
    assert!(refused_as(&s, r#"{"op":"makeRoom","args":[{"starter":"box","size":[9,9,9],"frame":[-1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1]}]}"#).contains("a turn and a move"));
}

/// The refusal of an edit whose arguments are of the wrong shape: before it runs.
fn refused_as(s: &State, edit: &str) -> String {
    super::joints::sent(s, &[edit.to_owned()]).err().unwrap_or_else(|| panic!("not refused: {edit}")).message
}

#[test]
fn a_blank_name_is_refused() {
    let one = |name: &str, x: f64| room(name, &at(0.0, 0.0, 0.0), &[rect("p1", [x, 0.0, x + 12.0, 12.0], 0.0, 10.0)]);
    let s = made(&[hull("[-20,-20,-6]", "[60,40,30]"), one("Cabin", 0.0), one("Store", 12.0)]);
    for blank in ["", "  "] {
        for e in [
            format!(r#"{{"op":"setRoom","args":["@Cabin",{{"name":"{blank}"}}]}}"#),
            one(blank, 30.0),
            format!(r#"{{"op":"mergeRooms","args":[["@Cabin","@Store"],"{blank}"]}}"#),
        ] {
            assert!(refused(&s, &e).contains("a room needs a name"), "{e}");
        }
    }
}

/// A walked part of the user's shaped as a U, cut across both arms, whichever side of the line they are on.
#[test]
fn a_kept_u_shaped_room_cut_across_both_arms_is_read_again() {
    let u = room("U", &at(0.0, 0.0, 0.0), &[rect("p1", [0.0, 0.0, 30.0, 10.0], 0.0, 10.0), rect("p2", [0.0, 10.0, 10.0, 30.0], 0.0, 10.0), rect("p3", [20.0, 10.0, 30.0, 30.0], 0.0, 10.0)]);
    let s = made(&[hull("[-20,-20,-6]", "[50,50,30]"), u]);
    let id = super::room_edits::part(&named(&s, "U"), OwnedJob::Walked);
    let s = State::new(s.design().clone(), Arc::new(Companion::default()));
    let s = then(&s, &format!(r#"{{"op":"adoptRoom","args":[[{id}]]}}"#));
    // Across the arms, in the room's own frame, whichever way that is turned.
    let to_room = crate::model::mat4::invert_affine(&named(&s, "U").frame).unwrap();
    let [a, b] = [[-5.0, 20.0, 0.0], [35.0, 20.0, 0.0]].map(|p| crate::model::mat4::apply_point(&to_room, &p)).map(|p| [p[0], p[1]]);
    for line in [format!("{:?}", [a, b]), format!("{:?}", [b, a])] {
        let two = read_again(&line, &then(&s, &format!(r#"{{"op":"splitRoom","args":["@U",{line}]}}"#)));
        let walked = |n: &str| named(&two, n).parts.iter().filter(|p| p.job == OwnedJob::Walked && p.users).count();
        assert_eq!(walked("U") + walked("U 2"), 3, "{line}");
    }
}

/// Another version's rooms: no edit of the interior writes over them, and everything else works.
#[test]
fn a_newer_drydocks_rooms_are_never_written_over() {
    let s = made(&super::joints::cabin_door());
    let newer = bytes(&s).unwrap().1.replace("\"v\": 1", "\"v\": 2");
    let read = read_companion(&newer, &Default::default());
    assert!(read.companion.rooms.is_none() && read.warnings.len() == 1, "{:?}", read.warnings);
    let s = State::new(s.design().clone(), read.companion);
    let saved = |s: &State| -> String { bytes(s).unwrap().1.split("\"rooms\": {").nth(1).unwrap().to_owned() };
    let was = saved(&s);
    let voids: Vec<_> = room_list(s.design(), s.companion()).unwrap().iter().map(|r| r.parts[0]).collect();
    for e in [
        room("Store", &at(30.0, 20.0, 0.0), &[rect("p1", [0.0, 0.0, 9.0, 9.0], 0.0, 9.0)]),
        format!(r#"{{"op":"adoptRoom","args":[[{}]]}}"#, voids[0]),
    ] {
        let why = refused(&s, &e);
        assert!(why.contains("made by a newer Drydock"), "{why}");
    }
    let all: Vec<String> = s.design().parts.iter().map(|p| p.id.to_string()).collect();
    for e in [
        r#"{"op":"addPartOfType","args":["Mesh",{"faces":{"shapes":[{"shape":"box","args":[[0,0,0],[1,1,1]]}]}}]}"#.to_owned(),
        format!(r#"{{"op":"transformParts","args":[[{}],[1,0,0,3,0,1,0,0,0,0,1,0,0,0,0,1]]}}"#, all.join(",")),
        format!(r#"{{"op":"deletePart","args":[{}]}}"#, voids[0]),
    ] {
        assert!(saved(&then(&s, &e)) == was, "{e}");
    }
    // A header no version has is no newer Drydock's, and is kept the same way.
    let odd = read_companion(&newer.replace("\"v\": 2", "\"v\": \"two\""), &Default::default());
    let s = State::new(s.design().clone(), odd.companion);
    assert!(refused(&s, &format!(r#"{{"op":"adoptRoom","args":[[{}]]}}"#, voids[0])).contains("can't be read"));
}

/// The guard behind all of these: a record its reader would refuse is never written, whatever edit made it.
#[test]
fn a_record_that_cannot_be_read_again_is_refused() {
    use crate::companion::rooms::unreadable;
    let s = made(&super::joints::cabin_door());
    let e = s.companion().rooms.clone().unwrap();
    assert_eq!(unreadable(&e, None), None);
    let (k, r) = e.rooms.iter().next().map(|(k, r)| (k.clone(), (**r).clone())).unwrap();
    let with = |r: crate::companion::RoomRecord| {
        let mut e = (*e).clone();
        e.rooms.insert(k.clone(), Arc::new(r));
        Arc::new(e)
    };
    let mut flat = r.clone();
    if let Space::Pieces(l) = &mut flat.seen {
        l[0].outline.truncate(2);
    } else {
        flat.name = "".into();
    }
    let bad = with(flat);
    assert!(unreadable(&bad, Some(&e)).is_some());
    assert_eq!(unreadable(&bad, Some(&bad)), None, "only what changed is read");
    assert!(unreadable(&with(crate::companion::RoomRecord { frame: r.frame.map(|x| x * 1.001), ..r }), Some(&e)).unwrap().contains("proper turn"));
}
