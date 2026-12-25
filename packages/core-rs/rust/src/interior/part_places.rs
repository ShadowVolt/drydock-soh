// SPDX-License-Identifier: MIT
//! Where each part is, for the names the app shows it by ("Hull, port, aft", "Door, Corridor"): the room it stands in or joins,
//! and its place on the ship. One answer for the whole ship, so that a list of thousands of parts asks once.
//!
//! A kept room's parts are those that move with it (contents.rs). A found room has no contents of its own, so what stands inside
//! its walked parts is its, and a door beside them. A found room that nothing names is left out: the number core calls it by
//! tells a user nothing.

use super::contents::{can_belong, owners, reference_point};
use super::extent::{grown, holds, part_bounds};
use super::read::found_rooms;
use crate::build::rooms::list_mesh;
use crate::companion::{Companion, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{DOOR, HULL, ROOM_VOID};
use crate::format::parts::{Part, PartId};
use crate::geometry::voids::is_inside_stored_faces;
use crate::mesh::Mesh;
use crate::vec3::{add_scaled, mid, Bounds, Vec3};
use std::collections::HashMap;
use std::sync::Arc;

pub struct Placed {
    pub part: PartId,
    pub room: Option<Text>,
    /// -1 port or aft or bottom, 0 the middle, 1 starboard or fore or top; all 0 for a part with no place.
    pub side: i8,
    pub long: i8,
    pub high: i8,
}

/// How far a door's middle may be from the walked space it opens into, and how far over a floor a point is looked for as well.
const WALL_FT: f64 = 1.0;
const RISE_FT: f64 = 0.5;
/// Nearer the middle line than this share of the beam, or this many feet, is the middle.
const CENTER_SHARE: f64 = 0.08;
const CENTER_FT: f64 = 1.0;

fn union(all: impl Iterator<Item = Bounds>) -> Option<Bounds> {
    all.reduce(|mut a, b| {
        for k in 0..3 {
            a.min[k] = a.min[k].min(b.min[k]);
            a.max[k] = a.max[k].max(b.max[k]);
        }
        a
    })
}

/// Which third of `lo..hi` a coordinate is in, by `share` of the length each side of the middle.
fn third(x: f64, lo: f64, hi: f64, share: f64, least: f64) -> i8 {
    beside(x - (lo + hi) / 2.0, hi - lo, share, least)
}

/// The same by how far it is off the middle.
fn beside(off: f64, long: f64, share: f64, least: f64) -> i8 {
    let near = (long * share).max(least);
    if off > near {
        1
    } else if off < -near {
        -1
    } else {
        0
    }
}

struct Space<'a> {
    mesh: &'a Arc<Mesh>,
    bounds: Bounds,
    size: f64,
    name: Text,
}

pub fn part_places(d: &Arc<Design>, c: &Arc<Companion>) -> Result<Vec<Placed>, SohError> {
    let owned = owners(d, c)?;
    let kept = |id: PartId| owned.get(&id).and_then(|(key, _)| Some(c.rooms.as_ref()?.rooms.get(key)?.name.clone()));

    // The found rooms: their own parts by number, and their walked parts as places, the smallest first.
    let mut own: HashMap<PartId, Text> = HashMap::new();
    let mut spaces: Vec<Space> = vec![];
    for f in found_rooms(d, c) {
        if f.parts.first().is_none_or(|p| f.name == Text::from(format!("Room {p}"))) {
            continue;
        }
        for id in &f.parts {
            own.insert(*id, f.name.clone());
            let Some(p) = d.parts.held(*id).filter(|p| p.ty == ROOM_VOID) else { continue };
            let (Some(mesh), Some(bounds)) = (list_mesh(p), part_bounds(p)) else { continue };
            let size = (0..3).map(|k| bounds.max[k] - bounds.min[k]).product();
            spaces.push(Space { mesh, bounds, size, name: f.name.clone() });
        }
    }
    spaces.sort_by(|a, b| a.size.total_cmp(&b.size));
    let room_at = |at: &Vec3, slack: f64| {
        spaces.iter().find(|s| {
            holds(&grown(&s.bounds, slack + RISE_FT), at) && {
                let inside = |q: &Vec3| is_inside_stored_faces(s.mesh, q);
                inside(at) || inside(&add_scaled(at, &[0.0, 0.0, 1.0], RISE_FT)) || (slack > 0.0 && [[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0]].iter().any(|v| inside(&add_scaled(at, v, slack))))
            }
        })
    };

    let bounds: Vec<Option<Bounds>> = d.parts.iter().map(|p: &Arc<Part>| part_bounds(p)).collect();
    let of_hull = d.parts.iter().zip(&bounds).filter(|(p, _)| p.ty == HULL).filter_map(|(_, b)| *b);
    let ship = union(of_hull).or_else(|| union(bounds.iter().flatten().copied()));

    let mut out = Vec::with_capacity(bounds.len());
    for (p, b) in d.parts.iter().zip(&bounds) {
        let mut room = kept(p.id).or_else(|| own.get(&p.id).cloned());
        if room.is_none() && !spaces.is_empty() && can_belong(p) {
            let at = if p.ty == DOOR { b.map(|b| mid(&b.min, &b.max)) } else { reference_point(d, p)? };
            room = at.and_then(|at| room_at(&at, if p.ty == DOOR { WALL_FT } else { 0.0 })).map(|s| s.name.clone());
        }
        let (side, long, high) = match (b, &ship) {
            (Some(b), Some(s)) => {
                let m = mid(&b.min, &b.max);
                // Port and starboard are by the ship's middle line, x = 0: what is built on to one side makes the rest no other side.
                (beside(m[0], s.max[0] - s.min[0], CENTER_SHARE, CENTER_FT), third(m[1], s.min[1], s.max[1], 1.0 / 6.0, CENTER_FT), third(m[2], s.min[2], s.max[2], 1.0 / 6.0, CENTER_FT))
            }
            _ => (0, 0, 0),
        };
        out.push(Placed { part: p.id, room, side, long, high });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::build::box_faces;
    use crate::format::parts::PartBody;
    use crate::model::testing::{design, plain};

    #[test]
    fn a_hull_on_the_middle_line_is_in_the_middle_whatever_stands_to_starboard() {
        let hull = |id: u16, lo: Vec3, hi: Vec3| Arc::new(plain(id, HULL, 0, PartBody::List { mesh: box_faces(&lo, &hi), suffix: Arc::default() }));
        let d = design(vec![hull(1, [-10.0, 0.0, 0.0], [10.0, 60.0, 10.0]), hull(2, [14.0, 0.0, 0.0], [30.0, 20.0, 10.0]), hull(3, [-14.0, 0.0, 0.0], [-10.0, 20.0, 10.0])]);
        let sides: Vec<i8> = part_places(&d, &Arc::new(Companion::default())).unwrap().iter().map(|p| p.side).collect();
        assert_eq!(sides, [0, 1, -1]);
    }
}
