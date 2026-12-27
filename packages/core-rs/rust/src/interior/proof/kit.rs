// SPDX-License-Identifier: MIT
//! What the cases of nested rooms, corridors and following build their ships with.

use super::{after, edits_of, empty_ship};
use crate::companion::{Companion, GapReason, LinkEnd, RoomLink, RoomRecord, RoomsEntry};
use crate::format::part_types::ROOM_VOID;
use crate::geometry::state::flight_state;
use crate::geometry::voids::is_inside_void;
use crate::model::edit::{read_list, Budget, Command, Cx, Edit, State};
use crate::model::mat4::Mat4;
use crate::vec3::Vec3;
use std::sync::Arc;

pub const UPRIGHT: Mat4 = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

/// A place in the ship with no turn.
pub fn at(p: Vec3) -> Mat4 {
    [1.0, 0.0, 0.0, p[0], 0.0, 1.0, 0.0, p[1], 0.0, 0.0, 1.0, p[2], 0.0, 0.0, 0.0, 1.0]
}

/// A frame by its three axes and its origin.
pub fn axes(x: Vec3, y: Vec3, z: Vec3, o: Vec3) -> Mat4 {
    [x[0], y[0], z[0], o[0], x[1], y[1], z[1], o[1], x[2], y[2], z[2], o[2], 0.0, 0.0, 0.0, 1.0]
}

/// A door's place: +z along `out`, +y along `up`, on the middle of its sill.
pub fn door(sill: Vec3, out: Vec3, up: Vec3) -> Mat4 {
    axes(crate::vec3::cross(&up, &out), up, out, sill)
}

/// A room of a starter shape, its floor's middle on `frame`.
pub fn made(kind: &str, name: &str, size: Vec3, frame: &Mat4) -> String {
    format!(r#"{{"op":"makeRoom","args":[{{"starter":"{kind}","size":{size:?},"frame":{frame:?}}},{{"name":"{name}"}}]}}"#)
}

/// An edit on a ship; rooms in it are written $Name and links #0, #1.
pub fn also(s: &State, edit: &str) -> State {
    let e = edit_on(s, edit);
    Command::one(e).run(s, &mut Cx::default()).unwrap_or_else(|why| panic!("{edit}: {}", why.message)).state
}

/// What an edit says, or why it refused.
pub fn says(s: &State, edit: &str) -> Result<(State, Vec<String>), String> {
    Command::one(edit_on(s, edit)).run(s, &mut Cx::default()).map(|d| (d.state, d.told.notes)).map_err(|e| e.message)
}

pub fn edit_on(s: &State, edit: &str) -> Edit {
    read_on(s, edit).unwrap_or_else(|why| panic!("{edit}: {why}"))
}

/// An edit with the names of rooms and joints put in, or why its arguments aren't taken.
pub fn read_on(s: &State, edit: &str) -> Result<Edit, String> {
    let mut text = edit.to_owned();
    for (i, (k, _)) in rooms(s).links.iter().enumerate() {
        text = text.replace(&format!("#{i}\""), &format!("{k}\""));
    }
    for (k, r) in rooms(s).rooms.iter() {
        text = text.replace(&format!("${}\"", r.name), &format!("{k}\""));
    }
    read_list(edits_of(&format!("[{text}]")), &mut Budget::default()).map(|mut l| l.remove(0)).map_err(|e| e.message)
}

/// A ship in a closed Hull box, after some edits.
pub fn ship(min: Vec3, max: Vec3, edits: &[String]) -> State {
    let hull = format!(r#"[{{"op":"addPartOfType","args":["Hull",{{"faces":{{"shapes":[{{"shape":"box","args":[{min:?},{max:?}]}}]}}}}]}}]"#);
    edits.iter().fold(after(&empty_ship().unwrap(), edits_of(&hull)).unwrap(), |s, e| also(&s, e))
}

pub fn rooms(s: &State) -> Arc<crate::companion::RoomsEntry> {
    s.companion().rooms.clone().unwrap_or_default()
}

pub fn room(s: &State, name: &str) -> Arc<RoomRecord> {
    rooms(s).rooms.values().find(|r| r.name == *name).unwrap_or_else(|| panic!("no room {name}")).clone()
}

pub fn links(s: &State) -> Vec<Arc<RoomLink>> {
    rooms(s).links.values().cloned().collect()
}

pub fn gaps(s: &State) -> Vec<Option<GapReason>> {
    links(s).iter().map(|l| l.gap.map(|g| g.why)).collect()
}

/// Where the ends of a link are in the ship.
pub fn ends(s: &State, l: &RoomLink) -> Vec<Mat4> {
    let e = rooms(s);
    l.ends.iter().map(|x| match x {
        LinkEnd::Outside { at } => *at,
        LinkEnd::Room { room, at, .. } => crate::model::mat4::multiply(&e.rooms.get(room).unwrap().frame, at),
    }).collect()
}

pub fn moves(name: &str, by: Vec3) -> String {
    format!(r#"{{"op":"moveRooms","args":[["${name}"],{:?}]}}"#, at(by))
}

/// `bytes` but for the number the next room or joint gets, which is never given twice: one that came and went leaves the ship as it was, and its number used.
pub fn bytes_but_next(s: &State) -> (Vec<u8>, String) {
    let e = RoomsEntry { next: 0.0, ..(*rooms(s)).clone() };
    super::bytes(&State::new(s.design().clone(), Arc::new(Companion { rooms: Some(Arc::new(e)), ..(**s.companion()).clone() }))).unwrap()
}

/// The rooms whose walked parts hold a place, by the game's own test: a name for each part.
pub fn holding(s: &State, p: &Vec3) -> Vec<String> {
    let (d, e) = (s.design(), rooms(s));
    let name = |id| e.rooms.values().find(|r| r.parts.iter().any(|p| p.part == Some(id))).map(|r| r.name.to_string());
    d.parts.iter().filter(|v| v.ty == ROOM_VOID && is_inside_void(d, v, p, flight_state()).unwrap()).filter_map(|v| name(v.id)).collect()
}

/// A straight corridor along x between two box rooms, West and East, 14 by 16 and 10 high, their walls 30 ft apart at x 0 and 30, with a
/// door at each end: links 0 (West) and 1 (East).
pub fn two_rooms() -> State {
    let up = [0.0, 0.0, 1.0];
    let places = [door([0.0; 3], [-1.0, 0.0, 0.0], up), door([30.0, 0.0, 0.0], [1.0, 0.0, 0.0], up)];
    // The corridor leaves its ends open: a door goes in the place of each opening.
    let shut = |room: &str, at: &Mat4| format!(r#"{{"op":"addRoomLink","args":[{{"kind":"door","from":"${room}","to":"$Hallway","at":{at:?},"outline":[{{"at":[-2.3,0]}},{{"at":[2.3,0]}},{{"at":[2.3,7.5]}},{{"at":[-2.3,7.5]}}]}}]}}"#);
    let open = r##"{"op":"removeRoomLink","args":["#0"]}"##.to_owned();
    ship(
        [-40.0, -80.0, -30.0],
        [160.0, 80.0, 50.0],
        &[
            made("box", "West", [14.0, 16.0, 10.0], &at([-7.0, 0.0, 0.0])),
            made("box", "East", [14.0, 16.0, 10.0], &at([37.0, 0.0, 0.0])),
            format!(r#"{{"op":"addCorridor","args":[{{"join":[{:?},{:?}],"rooms":["$West","$East"],"name":"Hallway"}}]}}"#, places[0], places[1]),
            open.clone(),
            open,
            shut("West", &places[0]),
            shut("East", &places[1]),
        ],
    )
}
