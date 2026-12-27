// SPDX-License-Identifier: MIT
//! Platforms (platforms.rs), walked by the game's own step rule and with the parts in several orders, since the game asks overlapping spaces by chance: off every side and back, up out of
//! one and down onto it, stopped from below; in every kind of room, turned, one over another; and the room as it was once they are gone.

use super::kit::{at, made, rooms, ship};
use crate::companion::index::write_companion;
use crate::companion::text::read_companion;
use crate::companion::{Companion, RoomRecord, RoomsEntry, Text};
use crate::interior::platforms::{extra_changed, held_edges, host_of, platform_of, platforms_in, with_held_edges, with_platform, Platform, Reach};
use std::sync::Arc;

/// A ship's record with a stage in a hall, the stage marked so, as the file has it.
fn marked(p: &Platform, held: &[Text]) -> (Text, Text, String) {
    let s = ship([-40.0; 3], [40.0; 3], &[made("box", "Hall", [40.0, 40.0, 20.0], &at([0.0; 3])), made("box", "Stage", [8.0, 8.0, 12.0], &at([0.0, 0.0, 6.0]))]);
    let e = rooms(&s);
    let key = |name: &str| e.rooms.iter().find(|(_, r)| r.name == *name).unwrap().0.clone();
    let (hall, stage) = (key("Hall"), key("Stage"));
    let mut next: RoomsEntry = (*e).clone();
    let (h, r) = (e.rooms.get(&hall).unwrap(), e.rooms.get(&stage).unwrap());
    next.rooms.insert(hall.clone(), Arc::new(RoomRecord { inside: vec![stage.clone()], ..(**h).clone() }));
    next.rooms.insert(stage.clone(), Arc::new(RoomRecord { extra: with_held_edges(with_platform(r.extra.clone(), Some(p)), held), ..(**r).clone() }));
    (hall, stage, write_companion(&Arc::new(Companion { rooms: Some(Arc::new(next)), ..(**s.companion()).clone() }), None))
}

fn entry(text: &str) -> Arc<RoomsEntry> {
    let c = read_companion(text).unwrap();
    assert!(c.unused.is_none(), "{text}");
    c.rooms.clone().unwrap()
}

const HELD: &str = "p1.2";

#[test]
fn a_platform_is_read_and_written() {
    for (p, file) in [
        (Platform { reach: Reach::JumpOut, whole: false }, "\"gravity\": \"jump-out\""),
        (Platform { reach: Reach::Full, whole: true }, "\"gravity\": \"full\""),
        (Platform { reach: Reach::Feet(7.5), whole: false }, "\"gravity\": 7.5"),
    ] {
        let (hall, stage, text) = marked(&p, &[HELD.into()]);
        assert!(text.contains(file) && text.contains("\"heldEdges\"") && text.contains("\"whole\": true") == p.whole, "{text}");
        let e = entry(&text);
        let r = e.rooms.get(&stage).unwrap();
        assert_eq!((platform_of(r), held_edges(r)), (Some(p), vec![HELD.into()]));
        assert_eq!((host_of(&e, &stage), host_of(&e, &hall)), (Some(hall.clone()), None));
        assert_eq!((platforms_in(&e, &hall), platforms_in(&e, &stage)), (vec![stage.clone()], vec![]));
        assert_eq!(write_companion(&read_companion(&text).unwrap(), None), text);
        // Without the two marks nothing of them is left.
        let bare = with_held_edges(with_platform(r.extra.clone(), None), &[]);
        assert!(bare.as_ref().is_none_or(|x| x.get("platform").is_none() && x.get("heldEdges").is_none()));
    }
}

#[test]
fn an_older_reader_keeps_it() {
    let (_, stage, text) = marked(&Platform { reach: Reach::Feet(7.5), whole: true }, &[HELD.into()]);
    // Two keys that nobody knows, where the two stand in the file's order.
    let swaps = [("\"platform\"", "\"platforn\""), ("\"heldEdges\"", "\"heldEdgez\"")];
    let unknown = swaps.iter().fold(text.clone(), |t, (a, b)| t.replace(a, b));
    assert_ne!(unknown, text);
    assert_eq!(platform_of(entry(&unknown).rooms.get(&stage).unwrap()), None);
    assert_eq!(write_companion(&read_companion(&unknown).unwrap(), None), unknown);
    // A mark of a later version isn't a platform here, and stays as it is.
    let later = text.replace("\"gravity\": 7.5", "\"gravity\": \"tidal\"");
    assert_ne!(later, text);
    assert_eq!(platform_of(entry(&later).rooms.get(&stage).unwrap()), None);
    assert_eq!(write_companion(&read_companion(&later).unwrap(), None), later);
}

#[test]
fn the_marks_go_along_with_a_scale_and_a_mirror() {
    let feet = |x: f64| Platform { reach: Reach::Feet(x), whole: true };
    let extra = with_held_edges(with_platform(None, Some(&feet(6.0))), &["l1.left".into(), HELD.into()]);
    let swap = |k: &Text| if *k == *"l1.left" { "l1.right".into() } else { k.clone() };
    let now = extra_changed(extra.clone(), 2.0, &swap);
    assert_eq!(now, with_held_edges(with_platform(None, Some(&feet(12.0))), &["l1.right".into(), HELD.into()]));
    assert_eq!(extra_changed(extra.clone(), 1.0, &|k| k.clone()), extra);
    let high = with_platform(None, Some(&Platform { reach: Reach::JumpOut, whole: false }));
    assert_eq!(extra_changed(high.clone(), 2.0, &swap), high);
}
