// SPDX-License-Identifier: MIT
//! What a room or the ship costs the game to run. It counts; it never claims a time.

use super::contents::owners;
use super::costs::MOST_PARTS;
use super::paths::plan_room;
use crate::checks::data::MAX_MEMORY_BYTES;
use crate::checks::memory::{estimate_memory_usage, last_of_each_id, part_memory_usage};
use crate::companion::{Companion, RoomRecord, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{PATH_LADDER, PATH_WALK, ROOM_VOID};
use crate::format::parts::{Part, PartId};
use std::sync::Arc;

#[derive(Clone, PartialEq, Debug)]
pub enum LoadOf {
    Ship,
    Room(Text),
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct GameLoad {
    pub walked_parts: f64,
    pub walked_faces: f64,
    pub path_segments: f64,
    pub parts: f64,
    /// As the memory check counts them (checks/memory.rs).
    pub bytes: f64,
    /// Shares of costs.rs MOST_PARTS and of the game's memory limit.
    pub parts_share: f64,
    pub bytes_share: f64,
}

/// What a room or the ship adds. A part counts for the one room it belongs to (contents.rs `owners`), so the rooms and what
/// is in none add up to the ship.
pub fn game_load(d: &Arc<Design>, c: &Arc<Companion>, of: &LoadOf) -> Result<GameLoad, SohError> {
    let mut l = GameLoad::default();
    match of {
        LoadOf::Ship => {
            for p in last_of_each_id(&d.parts) {
                count(&mut l, p)?;
            }
            // The palette's images and the ship's own fields too.
            l.bytes = estimate_memory_usage(d)?;
        }
        LoadOf::Room(k) => {
            if !c.rooms.as_ref().is_some_and(|e| e.rooms.get(k).is_some()) {
                return Err(SohError::new(format!("there is no room {k} in this ship. Nothing was changed.")));
            }
            let mine: Vec<PartId> = owners(d, c)?.iter().filter(|(_, (x, _))| x == k).map(|(id, _)| *id).collect();
            for id in mine {
                if let Some(p) = d.parts.held(id) {
                    count(&mut l, p)?;
                }
            }
        }
    }
    l.parts_share = l.parts / MOST_PARTS;
    l.bytes_share = l.bytes / MAX_MEMORY_BYTES;
    Ok(l)
}

fn count(l: &mut GameLoad, p: &Arc<Part>) -> Result<(), SohError> {
    // A part Finalize removes costs the game nothing.
    let Some(bytes) = part_memory_usage(p, None)? else { return Ok(()) };
    l.parts += 1.0;
    // With its number in the game's table (checks/memory.rs `memory_breakdown`).
    l.bytes += 2.0 + bytes;
    match p.ty {
        ROOM_VOID => {
            l.walked_parts += 1.0;
            l.walked_faces += p.meshes().map(|m| f64::from(m.faces())).sum::<f64>();
        }
        PATH_WALK | PATH_LADDER => l.path_segments += 1.0,
        _ => {}
    }
    Ok(())
}

/// The path segments a room would add if crew used it: what "Crew use this" says before it is turned on.
pub fn crew_segments(d: &Arc<Design>, c: &Arc<Companion>, room: &Text) -> Result<f64, SohError> {
    let r = c.rooms.as_ref().and_then(|e| e.rooms.get(room)).ok_or_else(|| SohError::new(format!("there is no room {room} in this ship. Nothing was changed.")))?;
    let asked = if r.crew {
        c.clone()
    } else {
        let mut e = (**c.rooms.as_ref().unwrap_or(&Arc::default())).clone();
        e.rooms.insert(room.clone(), Arc::new(RoomRecord { crew: true, ..(**r).clone() }));
        Arc::new(Companion { rooms: Some(Arc::new(e)), ..(**c).clone() })
    };
    Ok(plan_room(d, &asked, room)?.legs.len() as f64)
}
