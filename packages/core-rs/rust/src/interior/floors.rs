// SPDX-License-Identifier: MIT
//! The heights the floors of a ship's rooms are at: what the cut goes to, and what Page Up and Page Down go through. The game knows no decks,
//! and nothing of this is kept: it is read from the rooms each time.

use super::extent::walked_space;
use super::read::{found_key, room_list};
use super::shape::pieces_of;
use crate::build::path_frames::col;
use crate::build::rooms::{list_mesh, num_setting};
use crate::checks::diagnostics_pathing::TILTED_UP_Z;
use crate::checks::geometry_checks::room_void_gravity_up;
use crate::companion::{Companion, RoomRecord, Space, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::{Part, PartId};
use crate::model::mat4::apply_point;
use crate::vec3::{box_of, dot, unit_div_hypot, Vec3};
use std::sync::Arc;

/// Floors this close are one: the game's "on the ground" distance (d_GroundTolerance, .25, OpenShoresMain@5972fc2 src/lib/atom/entities/base/daatom.h:94).
pub const SAME_FLOOR_FT: f64 = 0.25;
/// GRAVITY G_Zero.
pub(super) const G_ZERO: f64 = 2.0;

/// A height that rooms' floors are at, with the rooms there: by key, a found one by its lowest part, and by name.
#[derive(Clone, Debug)]
pub struct RoomFloor {
    pub z: f64,
    pub rooms: Vec<Text>,
    pub names: Vec<Text>,
}

/// The heights of the ship's floors, the lowest first. A room that leans, is weightless or is for looks only is on none.
pub fn room_floors(d: &Arc<Design>, c: &Arc<Companion>) -> Result<Vec<RoomFloor>, SohError> {
    let mut rows: Vec<(f64, Text, Text)> = room_list(d, c)?.into_iter().filter_map(|r| Some((r.floor_ft?, r.key.unwrap_or_else(|| found_key(r.parts[0])), r.name))).collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<RoomFloor> = vec![];
    for (z, key, name) in rows {
        match out.last_mut().filter(|f| z - f.z <= SAME_FLOOR_FT) {
            Some(f) => {
                f.rooms.push(key);
                f.names.push(name);
            }
            None => out.push(RoomFloor { z, rooms: vec![key], names: vec![name] }),
        }
    }
    Ok(out)
}

/// The height of a recorded room's lowest walked floor in the ship; None for one that leans, has no down, or that nobody walks in.
pub(super) fn floor_of_record(d: &Arc<Design>, r: &RoomRecord, walked: &[PartId]) -> Result<Option<f64>, SohError> {
    let Some(space) = walked_space(r) else { return Ok(None) };
    if col(&r.frame, 2)[2] <= TILTED_UP_Z || !(r.gravity.is_empty() || r.gravity.iter().any(|g| g.on)) {
        return Ok(None);
    }
    let low = |l: &mut dyn Iterator<Item = Vec3>| l.map(|p| apply_point(&r.frame, &p)[2]).reduce(f64::min);
    Ok(match space {
        Space::Run(run) => low(&mut std::iter::once(run.start).chain(run.legs.iter().map(|l| l.to))),
        // By its walked parts, as a model's is.
        s => match pieces_of(s) {
            [] => floor_of_parts(d, walked)?,
            l => low(&mut l.iter().flat_map(|p| p.outline.iter().map(|c| [c.at[0], c.at[1], super::shape::floor_at(&p.floor, &c.at)]))),
        },
    })
}

/// The same for walked parts nobody keeps a record of: the lowest of those that stand upright and have gravity.
pub(super) fn floor_of_parts(d: &Arc<Design>, parts: &[PartId]) -> Result<Option<f64>, SohError> {
    let mut out: Option<f64> = None;
    for id in parts {
        let Some(p) = d.parts.held(*id).filter(|p| num_setting(p, "gravity") != Some(G_ZERO)) else { continue };
        let up = unit_div_hypot(&room_void_gravity_up(d, *id)?);
        if up[2] <= TILTED_UP_Z {
            continue;
        }
        if let Some(at) = floor_point(p, &up) {
            out = Some(out.map_or(at[2], |z| z.min(at[2])));
        }
    }
    Ok(out)
}

/// The floor point of a room void whose up is `up`: the middle of its box, taken along the up to the plane through its lowest corner along it.
/// None for one without faces.
pub(super) fn floor_point(p: &Part, up: &Vec3) -> Option<Vec3> {
    let pos = list_mesh(p)?.shape.pos.view();
    let low = pos.iter().map(|c| dot(c, up)).fold(f64::INFINITY, f64::min);
    let b = box_of(pos.iter()).filter(|_| low.is_finite())?;
    let c: Vec3 = std::array::from_fn(|k| (b.min[k] + b.max[k]) / 2.0);
    // Straight up, its height is the lowest corner's itself (no rounding through the middle).
    let k = low - dot(&c, up);
    Some(if up[0] == 0.0 && up[1] == 0.0 { [c[0], c[1], low] } else { [c[0] + k * up[0], c[1] + k * up[1], c[2] + k * up[2]] })
}
