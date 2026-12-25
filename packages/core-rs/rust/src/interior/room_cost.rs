// SPDX-License-Identifier: MIT
//! What each room costs of the ship's memory and drawing, by the game's own count of a part
//! (checks/memory.rs). A part counts for the one room it belongs to (contents.rs `owners`), so the rooms and the rest add up to the ship.

use super::contents::{owners, Why};
use super::work::rooms_locked;
use crate::build::kit::{faces_of, has_image, triangles_in};
use crate::build::rooms::group_text;
use crate::checks::data::MAX_MEMORY_BYTES;
use crate::checks::memory::{last_of_each_id, memory_breakdown, palette_image_bytes, part_memory_usage};
use crate::companion::{Companion, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::decode_face_attr;
use crate::format::header::shown_slot;
use crate::format::part_types::{MESH, ROOM};
use crate::format::parts::{Part, PartId, BIT_OMIT};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct HiddenCost {
    pub parts: f64,
    pub faces: f64,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ImageCost {
    pub slot: u8,
    /// Of the whole image, which the ship holds once however many rooms show it.
    pub bytes: f64,
    /// How many other rooms show it.
    pub shared_with: f64,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct RoomCost {
    /// None for the rest of the ship.
    pub room: Option<Text>,
    pub triangles: f64,
    /// Of its parts. Images are beside it, and in the figure of the rest.
    pub bytes: f64,
    /// Of the game's memory limit.
    pub share: f64,
    pub parts: f64,
    /// The parts Drydock keeps for it.
    pub hidden: HiddenCost,
    pub images: Vec<ImageCost>,
    /// How often the game draws its Mesh parts: once for each Room part that has their name.
    pub drawn_times: f64,
}

/// Every room's cost, in the record's order, then the rest of the ship. All `bytes` add up to memory_breakdown's total.
pub fn room_costs(d: &Arc<Design>, c: &Arc<Companion>) -> Result<Vec<RoomCost>, SohError> {
    let of = owners(d, c)?;
    let keys: Vec<Text> = if rooms_locked(c).is_some() { vec![] } else { c.rooms.iter().flat_map(|e| e.rooms.iter()).map(|(k, _)| k.clone()).collect() };
    let rest = keys.len();
    let place: HashMap<&Text, usize> = keys.iter().enumerate().map(|(i, k)| (k, i)).collect();
    let mut out: Vec<RoomCost> = keys.iter().map(|k| RoomCost { room: Some(k.clone()), ..RoomCost::default() }).chain([RoomCost::default()]).collect();
    // A joint's parts are hidden ones of the room it hangs in, but for its door.
    let of_joints: HashSet<PartId> = c.rooms.iter().flat_map(|e| e.links.values()).flat_map(|l| &l.parts).filter_map(|p| p.part).collect();
    let listed: HashSet<PartId> = c.rooms.iter().flat_map(|e| e.rooms.values()).flat_map(|r| &r.parts).filter_map(|p| p.part).collect();
    // The game draws the Meshes of a name again with every Room part of that name, into a list of its own
    // (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:3543-3561). An omitted part is no part of it.
    let mut walls: HashMap<String, f64> = HashMap::new();
    for p in last_of_each_id(&d.parts).filter(|p| p.ty == ROOM && p.header.bits & BIT_OMIT == 0) {
        *walls.entry(group_text(p)).or_default() += 1.0;
    }
    let mut slots: Vec<BTreeSet<u8>> = vec![BTreeSet::new(); rest + 1];
    let mut in_rooms = 0.0;
    for p in last_of_each_id(&d.parts) {
        let owner = of.get(&p.id);
        let at = owner.and_then(|(k, _)| place.get(k).copied()).unwrap_or(rest);
        // A part Finalize removes costs the game nothing.
        let Some(bytes) = part_memory_usage(p, None)? else { continue };
        let r = &mut out[at];
        r.parts += 1.0;
        r.triangles += triangles_in(p);
        // With its number in the game's table (checks/memory.rs `memory_breakdown`).
        r.bytes += 2.0 + bytes;
        if at < rest {
            in_rooms += 2.0 + bytes;
        }
        if listed.contains(&p.id) || (of_joints.contains(&p.id) && owner.is_some_and(|x| x.1 == Why::Wall)) {
            r.hidden.parts += 1.0;
            r.hidden.faces += p.meshes().map(|m| f64::from(m.faces())).sum::<f64>();
        }
        if p.ty == MESH {
            r.drawn_times = r.drawn_times.max(walls.get(&group_text(p)).copied().unwrap_or(1.0));
        }
        slots[at].extend(slots_of(p)?);
    }
    let head = &d.head.header.slots;
    let mut shown: BTreeMap<u8, f64> = BTreeMap::new();
    for s in slots[..rest].iter().flatten() {
        *shown.entry(*s).or_default() += 1.0;
    }
    for (i, r) in out.iter_mut().enumerate() {
        for s in &slots[i] {
            let slot = &head[usize::from(*s)];
            if has_image(slot) {
                let others = shown.get(s).copied().unwrap_or(0.0) - if i < rest { 1.0 } else { 0.0 };
                r.images.push(ImageCost { slot: *s, bytes: palette_image_bytes(slot.image.as_ref().map(|x| &*x.png.bytes)), shared_with: others });
            }
        }
    }
    // Whole bytes throughout, so nothing is lost by taking one from the other: images, the palette and the ship's own fields.
    out[rest].bytes = memory_breakdown(d, None)?.total - in_rooms;
    out.iter_mut().for_each(|r| r.share = r.bytes / MAX_MEMORY_BYTES);
    Ok(out)
}

pub fn room_cost(d: &Arc<Design>, c: &Arc<Companion>, key: &Text) -> Result<RoomCost, SohError> {
    let found = room_costs(d, c)?.into_iter().find(|r| r.room.as_ref() == Some(key));
    found.ok_or_else(|| SohError::new(format!("there is no room {key} in this ship. Nothing was changed.")))
}

fn slots_of(p: &Part) -> Result<BTreeSet<u8>, SohError> {
    let mut out = BTreeSet::new();
    for m in faces_of(p).into_iter().flatten().filter(|m| m.faces() > 0) {
        for b in 0..m.attrs.blocks() {
            out.insert(shown_slot(decode_face_attr(m.attrs.block(b))?.tex_index));
        }
    }
    Ok(out)
}
