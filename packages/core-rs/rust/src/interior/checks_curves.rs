// SPDX-License-Identifier: MIT
//! Lane 2's check: a place in a turned room that no patch holds. The game takes a body whose middle is in no room for one outside
//! the ship, for as long as it is there.

use super::checks_shape::interior_problem;
use super::shape::{pieces_of, walked_from, MIDDLE_FT};
use super::solid::Solid;
use crate::checks::geometry_checks::room_void_gravity_up;
use crate::checks::problem::Problem;
use crate::companion::{Companion, GravityDown, OwnedJob, RoomRecord, Space};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::ROOM_VOID;
use crate::format::parts::{Part, PartId};
use crate::geometry::voids::is_inside_stored_faces;
use crate::vec3::{add_scaled, box_of, dot, mid, sub, Bounds, Vec3};
use std::sync::Arc;

/// Neighbors this close to a place that neither holds leave a gap there.
const NEAR_FT: f64 = 0.1;
/// So far past a seam the next patch goes on. Beside a wall it ends as this one does, though the two may be cut a hair apart there.
const GOES_ON_FT: f64 = 0.5;
/// The game raises a point this far along each room's own up before it asks whether the room holds it
/// (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:23917-23928).
const RAISED_FT: f64 = 0.1;

struct Patch {
    id: PartId,
    solid: Solid,
    part: Arc<Part>,
    up: Vec3,
    bounds: Bounds,
}

impl Patch {
    fn holds(&self, p: &Vec3) -> bool {
        let q = add_scaled(p, &self.up, RAISED_FT);
        (0..3).all(|k| q[k] >= self.bounds.min[k] && q[k] <= self.bounds.max[k]) && self.part.meshes().any(|m| is_inside_stored_faces(m, &q))
    }
}

/// Whether a room is walked in several patches by its record.
fn turns(r: &RoomRecord) -> bool {
    let sloped = match walked_from(r).map(|w| w.0) {
        Some(Space::Run(run)) => run.down.is_some() || run.legs.iter().any(|l| l.roll.is_some_and(|x| x != 0.0)),
        Some(s) => pieces_of(s).iter().any(|p| p.floor.x != 0.0 || p.floor.y != 0.0),
        None => false,
    };
    r.gravity.iter().any(|g| g.on && !matches!(g.down, GravityDown::Flat { .. }) && (sloped || !matches!(g.down, GravityDown::Floor)))
}

pub fn patch_problems(d: &Arc<Design>, c: &Arc<Companion>) -> Result<Vec<Problem>, SohError> {
    let mut out = vec![];
    for (_, r) in c.rooms.iter().flat_map(|e| e.rooms.iter()).filter(|(_, r)| turns(r)) {
        let name = &r.name;
        let mut patches = vec![];
        for p in r.parts.iter().filter(|p| p.job == OwnedJob::Walked) {
            let Some(id) = p.part else {
                out.push(interior_problem(
                    "patch-gap",
                    format!("A patch of the walkable space of {name} is gone."),
                    "Down turns within this room, so its walkable space is made of patches. Nobody can stand where one of them was deleted; the game takes them to be outside the ship.".to_owned(),
                    "Have the walkable space fitted to the room again.",
                    vec![],
                    vec![],
                ));
                continue;
            };
            let Some(part) = d.parts.held(id).filter(|q| q.ty == ROOM_VOID) else { continue };
            let Some(m) = part.meshes().next() else { continue };
            let Some(bounds) = box_of(m.shape.pos.view().iter()) else { continue };
            patches.push(Patch { id, solid: Solid::of_mesh(m), part: part.clone(), up: room_void_gravity_up(d, id)?, bounds });
        }
        if patches.len() < 2 {
            continue;
        }
        let mut found: Option<(usize, Vec<PartId>, Vec3)> = None;
        for (i, v) in patches.iter().enumerate() {
            let floor = |f: &super::solid::Flat| dot(&f.n, &v.up) < -0.7;
            for (at, n) in side_places(&v.solid, &v.up, &floor) {
                let near: Vec<&Patch> = patches.iter().enumerate().filter(|(j, o)| *j != i && (0..3).all(|k| at[k] >= o.bounds.min[k] - 1.0 && at[k] <= o.bounds.max[k] + 1.0)).map(|x| x.1).collect();
                let Some(other) = near.iter().find(|o| [0.25, 0.5, 1.0].iter().any(|s| o.holds(&add_scaled(&at, &n, NEAR_FT * s))) && o.holds(&add_scaled(&at, &n, GOES_ON_FT))) else { continue };
                let open = [0.0, 0.1, 0.25, 0.5, 0.75].iter().map(|s| add_scaled(&at, &n, NEAR_FT * s)).find(|p| !v.holds(p) && !near.iter().any(|o| o.holds(p)));
                if let Some(p) = open {
                    let one = found.get_or_insert((0, vec![v.id, other.id], p));
                    one.0 += 1;
                }
            }
        }
        if let Some((_, parts, at)) = found {
            out.push(interior_problem(
                "patch-gap",
                format!("Two patches of the walkable space of {name} don't meet."),
                "Someone walking over the seam is in neither for a moment, and the game takes them to be outside the ship.".to_owned(),
                "Have the walkable space fitted to the room again, or pull the two parts together until they overlap a little.",
                parts,
                vec![at],
            ));
        }
    }
    Ok(out)
}

/// Places on a patch's sides at the height of a body's middle, each with the way out.
fn side_places(s: &Solid, up: &Vec3, floor: &dyn Fn(&super::solid::Flat) -> bool) -> Vec<(Vec3, Vec3)> {
    let mut on_side: std::collections::HashMap<(u32, u32), Vec3> = std::collections::HashMap::new();
    for f in s.faces.iter().filter(|f| dot(&f.n, up).abs() < 0.7) {
        (0..f.ring.len()).for_each(|i| _ = on_side.insert((f.ring[i], f.ring[(i + 1) % f.ring.len()]), f.n));
    }
    let mut out = vec![];
    for f in s.faces.iter().filter(|f| floor(f)) {
        for i in 0..f.ring.len() {
            let (a, b) = (f.ring[i], f.ring[(i + 1) % f.ring.len()]);
            let Some(n) = on_side.get(&(b, a)) else { continue };
            let foot = mid(&s.at[a as usize], &s.at[b as usize]);
            // Up along the side itself, which may lean.
            let p = add_scaled(&foot, up, MIDDLE_FT);
            out.push((add_scaled(&p, n, -dot(&sub(&p, &foot), n)), *n));
        }
    }
    out
}
