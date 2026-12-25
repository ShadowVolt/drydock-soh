// SPDX-License-Identifier: MIT
//! Which room a point of the ship is in (build/room-at.ts), a doorway's point being in the room on its side of the leaf. The
//! leaf is read by the door's stored facing.

use crate::build::door_builder::room_of_void;
use crate::build::doorway::{door_sides, door_tied_to};
use crate::build::rooms::{group_text, list_mesh};
use crate::companion::doors::door_record_of;
use crate::format::part_types::ROOM_VOID;
use crate::format::parts::PartBody;
use crate::geometry::leaf_frame::leaf_frame;
use crate::geometry::rasterise::FUZZ;
use crate::geometry::voids::is_inside_stored_faces;
use crate::mesh::Mesh;
use crate::model::state_parts::{decode_door, DOOR_CLOSED};
use crate::vec3::{add, box_of, dot, sub};
use crate::build::doorway::FoundSide;
use crate::companion::{Companion, DoorRecord};
use crate::format::design::Design;
use crate::format::parts::Part;
use crate::geometry::leaf_frame::LeafFrame;
use crate::planned::Makers;
use crate::vec3::Vec3;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Door part `door` and its record read as the door builder reads a door with a stored facing: its Closed mesh's frame from the record's normal and along-direction, front toward the normal (F7).
pub fn door_leaf_of(door: &Arc<Part>, rec: Option<&DoorRecord>) -> Option<LeafFrame> {
    decode_door(door).ok()?;
    let PartBody::State(s) = &door.body else { return None };
    let closed = &s.meshes.iter().find(|m| m.state == DOOR_CLOSED).filter(|m| m.mesh.faces() > 0)?.mesh;
    let (n, along) = (rec.and_then(|r| r.normal), rec.and_then(|r| r.along));
    let f = leaf_frame(closed, None, n.as_ref(), along.as_ref()).ok()?;
    match &n {
        Some(m) if dot(&f.n, m) < 0.0 => leaf_frame(closed, Some(&add(&f.center, m)), n.as_ref(), along.as_ref()).ok(),
        _ => Some(f),
    }
}

/// A found side as its room's group: the Room part the void belongs to (roomOfVoid) and that part's group, or null.
pub fn group_of_side(d: &Arc<Design>, s: &FoundSide) -> Option<String> {
    let FoundSide::Void { void, .. } = s else { return None };
    Some(group_text(d.parts.held(room_of_void(d, *void)?)?)).filter(|g| !g.is_empty())
}

/// The group of the Room part whose room void holds `at` (inside or on its faces, as the game tests a void), the innermost when nested (the smallest void's box, then the lower void id), or null.
pub fn room_group_at(d: &Arc<Design>, at: &Vec3, c: Option<&Arc<Companion>>) -> Option<String> {
    /// What holds the point: a room's group, or a door's doorway.
    enum In<'a> {
        Room(String),
        Doorway(&'a Arc<Part>),
    }
    let mut found: Vec<(f64, u16, In)> = vec![];
    for v in d.parts.iter().filter(|v| v.ty == ROOM_VOID && d.parts.held(v.id).is_some_and(|h| h.rev == v.rev)) {
        let Some(m) = list_mesh(v).filter(|m| is_inside_stored_faces(m, at)) else { continue };
        let held = match door_tied_to(d, v) {
            Some(door) => In::Doorway(door),
            None => match room_of_void(d, v.id).and_then(|r| d.parts.held(r)).map(|r| group_text(r)).filter(|g| !g.is_empty()) {
                Some(g) => In::Room(g),
                None => continue,
            },
        };
        found.push((box_volume(m), v.id.0, held));
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    match found.into_iter().next()?.2 {
        In::Room(g) => Some(g),
        In::Doorway(door) => doorway_room(d, door, at, c),
    }
}

/// The volume of the box round a part's faces; 0 for none.
fn box_volume(m: &Mesh) -> f64 {
    box_of(m.shape.pos.view().iter()).map_or(0.0, |b| (b.max[0] - b.min[0]) * (b.max[1] - b.min[1]) * (b.max[2] - b.min[2]))
}

/// The room a point in door `door`'s doorway belongs to: the group of the room on the side of the leaf `at` stands on,
/// the leaf read as doorLeafOf reads it with the door's record in `c` (its stored front; with no companion or no record,
/// the leaf's own facing); on the leaf's middle plane, within FUZZ, the front. Null when that side has no room, or the
/// door's leaf can't be read.
fn doorway_room(d: &Arc<Design>, door: &Arc<Part>, at: &Vec3, c: Option<&Arc<Companion>>) -> Option<String> {
    let rec = c.and_then(|c| door_record_of(c, door.id));
    let leaf = door_leaf_of(door, rec.as_ref())?;
    let [front, back] = door_sides(d, &leaf).sides;
    let along = dot(&sub(at, &leaf.center), &leaf.n);
    group_of_side(d, &if along >= -FUZZ { front } else { back }?)
}
