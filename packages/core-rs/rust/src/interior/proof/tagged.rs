// SPDX-License-Identifier: MIT
//! A part whose group name asks for a mod's display (`interior/display_tags.rs`) keeps that name, whatever happens to the room it stands in.

use super::joints::{facing, joint, standing};
use super::room_edits::{made, then};
use super::rooms::{at, hull, rect, room};
use super::saved::read_again;
use crate::build::rooms::{group_text, in_group};
use crate::format::design::{decode_design, encode_design};
use crate::format::geometry::FaceListMode;
use crate::format::part_types::MESH;
use crate::format::parts::PartId;
use crate::model::commands::replace_parts;
use crate::model::edit::State;

const TAG: &str = "Bridge wall #osd1-status";

/// Two rooms side by side and a plate in the first, with a tag.
fn tagged() -> (State, PartId) {
    let one = |name: &str, x: f64| room(name, &at(x, 0.0, 0.0), &[rect("p1", [0.0, 0.0, 16.0, 12.0], 0.0, 10.0)]);
    let plate = r#"{"op":"addPartOfType","args":["Mesh",{"faces":{"shapes":[{"shape":"box","args":[[4,11,4],[8,11.5,6]]}]}}]}"#.to_owned();
    let s = made(&[hull("[-4,-4,-4]", "[40,16,16]"), one("Cabin", 0.0), one("Store", 16.5), plate]);
    let p = s.design().parts.iter().find(|p| p.ty == MESH && group_text(p).is_empty()).unwrap();
    let id = p.id;
    (State::new(replace_parts(s.design(), &[in_group(p, TAG)]), s.companion().clone()), id)
}

#[test]
fn a_tag_stays_through_every_edit_of_its_room() {
    let (s, id) = tagged();
    let keeps = |what: &str, s: &State| assert_eq!(s.design().parts.held(id).map(|p| group_text(p)).as_deref(), Some(TAG), "{what}");
    let again = read_again("a tagged part", &s);
    let bytes = encode_design(again.design(), FaceListMode::V2).unwrap();
    keeps("saved and opened", &State::new(decode_design(&bytes).unwrap(), again.companion().clone()));
    let renamed = then(&s, r#"{"op":"setRoom","args":["@Cabin",{"name":"Bridge"}]}"#);
    keeps("its room renamed", &renamed);
    keeps("joined by a doorway", &then(&renamed, &joint("opening", "Bridge", "Store", &facing([-1.0, 0.0], [16.0, 6.0, 0.0]), &standing(4.0, 7.0))));
    keeps("made one with the next", &then(&renamed, r#"{"op":"mergeRooms","args":[["@Bridge","@Store"]]}"#));
    keeps("in a group", &then(&renamed, &format!(r#"{{"op":"groupParts","args":[[{id}],"Displays"]}}"#)));
}
