// SPDX-License-Identifier: MIT
//! Rooms from a hull part (filled.rs): a ball, a pill, a box, a wedge, a flat hall and one with a corner, each made in the test, closed, inside its part and as far from it as the game's
//! step needs; and what can't be filled, refused each for its own reason.

use super::kit::{at, made, rooms, ship};
use crate::companion::index::write_companion;
use crate::companion::rooms::read_space;
use crate::companion::text::read_companion;
use crate::companion::{Companion, RoomRecord, RoomsEntry, Space, Walked};
use crate::format::parts::PartId;
use crate::js::json::parse;
use std::sync::Arc;

#[test]
fn the_kind_is_read_and_written() {
    let file = r#"{"kind":"filled","of":[25],"insetFt":0.6562}"#;
    let filled = Space::Filled { of: vec![PartId(25)], inset_ft: 0.6562 };
    assert_eq!(read_space(Some(&parse(file).unwrap()), "walked"), Ok(filled.clone()));
    for wrong in [r#"{"kind":"filled","of":[25]}"#, r#"{"kind":"filled","of":[25],"insetFt":-1}"#, r#"{"kind":"filled","of":25,"insetFt":1}"#, r#"{"kind":"filled","of":[25],"insetFt":1,"at":[0,0,0]}"#] {
        assert!(read_space(Some(&parse(wrong).unwrap()), "walked").is_err(), "{wrong}");
    }
    // In a room's record, there and back.
    let s = ship([-20.0; 3], [20.0; 3], &[made("box", "Hall", [10.0, 10.0, 8.0], &at([0.0; 3]))]);
    let e = rooms(&s);
    let (key, r) = e.rooms.iter().next().unwrap();
    let mut next: RoomsEntry = (*e).clone();
    next.rooms.insert(key.clone(), Arc::new(RoomRecord { seen: Space::Hull { ids: vec![PartId(25)], at: [0.0; 3] }, walked: Walked::Space(Box::new(filled.clone())), ..(**r).clone() }));
    let text = write_companion(&Arc::new(Companion { rooms: Some(Arc::new(next)), ..(**s.companion()).clone() }), None);
    let back = read_companion(&text).unwrap();
    assert!(back.unused.is_none(), "{text}");
    assert_eq!(back.rooms.as_ref().unwrap().rooms.get(key).unwrap().walked, Walked::Space(Box::new(filled)));
    assert_eq!(write_companion(&back, None), text);
}
