// SPDX-License-Identifier: MIT
//! Notes on where nobody gets to, and what is dark: `room-no-way-in` and `room-dark-ceiling`. Ways are read
//! from the links that are no gap, never from the crew's paths, or a ship without paths would have the notes everywhere.

use super::checks_shape::interior_problem;
use super::contents::RoomSpace;
use super::extent::{grown, meets, room_bounds};
use super::links::rooms_of;
use super::make::{came_along, is_ceiling, light_of_surface};
use super::paths::walked_ids;
use super::platforms::{host_of, platform_of};
use super::room_light::lit_from_above;
use super::shape::listed;
use super::slabs::{slab_between, walked_now, Walk, SHARED_FT};
use super::theirs::{is_users, leaf_of, walked_beside};
use crate::build::path_frames::col;
use crate::build::room_owned::{held_surfaces, owner_of};
use crate::build::rooms::list_mesh;
use crate::checks::problem::Problem;
use crate::companion::{Companion, InteriorLight, OwnedJob, RoomLinkKind, RoomRecord, RoomsEntry, Text, Walked};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::decode_face_attr;
use crate::format::part_types::{DOOR, LIFT, ROOM_VOID};
use crate::format::parts::{PartId, BIT_OMIT};
use crate::geometry::rasterise::{mesh_tris, tri_normal};
use crate::geometry::voids::{is_inside_stored_faces, void_data};
use crate::mesh::Mesh;
use crate::model::bodies::path_ends;
use crate::model::commands::glow_of;
use crate::vec3::{add_scaled, dot, mid, sub, Vec3};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Both, in the list's order. The page asks for them after every step: they are read from the record and the ceilings' own faces.
pub fn way_problems(d: &Arc<Design>, c: &Arc<Companion>) -> Result<Vec<Problem>, SohError> {
    let Some(e) = c.rooms.clone().filter(|e| e.rooms.iter().next().is_some()) else { return Ok(vec![]) };
    let mut out = no_way_in(d, &e)?;
    out.extend(dark_ceilings(d, c, &e)?);
    Ok(out)
}

/// A room people are meant to be in, and need a way into: a platform is reached from its room. One whose walked space came with the ship had its
/// ways before Drydock kept track of it, and the record may not know them.
fn for_people(r: &RoomRecord) -> bool {
    r.walked != Walked::Nowhere && !r.crawl && platform_of(r).is_none() && !r.parts.iter().any(|p| p.job == OwnedJob::Walked && is_users(p))
}

/// The rooms each link lets people through between, or into from outside: all but windows, places that are only marked, and gaps. One onto a platform leads into the room it stands in too,
/// as people step off it there.
fn ways(e: &RoomsEntry) -> Vec<Vec<Text>> {
    let with_hosts = |mut l: Vec<Text>| {
        let hosts: Vec<Text> = l.iter().filter_map(|k| host_of(e, k)).collect();
        l.extend(hosts);
        l
    };
    e.links.values().filter(|l| l.kind != RoomLinkKind::Window && !l.planned && l.gap.is_none()).map(|l| with_hosts(rooms_of(l))).collect()
}

/// Whether a room has a way in by the game's own rules, whatever the record says: a walked space, a doorway or a lift that meets its walked
/// space, a door in its wall, or a path that leads out of it. What a joint with a gap has left there leads nowhere.
fn has_ways(d: &Arc<Design>, e: &RoomsEntry, r: &RoomRecord) -> Result<bool, SohError> {
    let own = walked_now(d, r);
    let shut = e.links.values().filter(|l| l.kind == RoomLinkKind::Window || l.planned || l.gap.is_some());
    let but: HashSet<PartId> = own.iter().copied().chain(shut.flat_map(|l| l.parts.iter().filter_map(|p| p.part).chain(l.part).collect::<Vec<_>>())).collect();
    let up = col(&r.frame, 2);
    let mine: Vec<&Arc<Mesh>> = own.iter().filter_map(|id| list_mesh(d.parts.held(*id)?)).collect();
    let space = RoomSpace::new(d, r)?;
    for p in d.parts.iter().filter(|p| p.header.bits & BIT_OMIT == 0 && !but.contains(&p.id)) {
        let leads = match p.ty {
            DOOR => leaf_of(p).is_some_and(|l| walked_beside(&l, 1.0, &space) != walked_beside(&l, -1.0, &space)),
            ROOM_VOID | LIFT => {
                let mut meets = false;
                for m in void_data(p).iter().flat_map(|v| v.all_places()) {
                    for o in &mine {
                        meets = meets || opens_into(o, m, &up)?;
                    }
                }
                meets
            }
            _ => path_ends(p).is_some_and(|[a, b]| space.in_walked(a) != space.in_walked(b)),
        };
        if leads {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Walls of two walked spaces this near each other meet.
const TOUCH_FT: f64 = 0.05;

/// Whether people get from one walked space into another: they share a place, or meet at their sides. One that only lies on the other's ceiling is no way.
fn opens_into(a: &Arc<Mesh>, b: &Arc<Mesh>, up: &Vec3) -> Result<bool, SohError> {
    let (Some(x), Some(y)) = (Walk::new(vec![a.clone()], *up), Walk::new(vec![b.clone()], *up)) else { return Ok(false) };
    if !meets(&grown(&x.bounds, TOUCH_FT), &y.bounds) {
        return Ok(false);
    }
    // A little to either side of a wall, in its middle and near its corners.
    let beside = |of: &Arc<Mesh>, other: &Arc<Mesh>| {
        mesh_tris(of).any(|t| {
            let (n, c) = (tri_normal(&t), std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0));
            let at = |q: &Vec3| [TOUCH_FT, -TOUCH_FT].iter().any(|s| is_inside_stored_faces(other, &add_scaled(q, &n, *s)));
            dot(&n, up).abs() < 0.7 && (at(&c) || t.iter().any(|q| at(&add_scaled(&c, &sub(q, &c), 0.8))))
        })
    };
    Ok(beside(a, b) || beside(b, a) || slab_between(&x, &y, 0.0)?.is_some_and(|s| s.ft < -SHARED_FT))
}

fn middle(d: &Arc<Design>, r: &RoomRecord) -> Vec<Vec3> {
    room_bounds(Some(d), r).map(|b| mid(&b.min, &b.max)).into_iter().collect()
}

/// room-no-way-in.
fn no_way_in(d: &Arc<Design>, e: &RoomsEntry) -> Result<Vec<Problem>, SohError> {
    let ways = ways(e);
    let mut shut = vec![];
    for (_, r) in e.rooms.iter().filter(|(k, r)| for_people(r) && !ways.iter().any(|l| l.contains(k))) {
        if !(came_along(r) && has_ways(d, e, r)?) {
            shut.push(r);
        }
    }
    Ok(shut.into_iter().map(|r| {
        interior_problem(
            "room-no-way-in",
            format!("Nobody can get into {}.", r.name),
            "No door, opening, stairs, ladder, ramp or lift leads into it. People can only be there if they start there.".to_owned(),
            "Put a door in a wall that it shares with another room.",
            walked_ids(r),
            middle(d, r),
        )
    })
    .collect())
}

/// room-dark-ceiling: one note for all of them, so that Make It Glow is one step.
fn dark_ceilings(d: &Arc<Design>, c: &Arc<Companion>, e: &RoomsEntry) -> Result<Vec<Problem>, SohError> {
    let mut dark: Vec<(Text, Vec<PartId>)> = vec![];
    let mut ceilings: HashMap<PartId, HashSet<u32>> = HashMap::new();
    for (k, r) in e.rooms.iter().filter(|(_, r)| r.surfaces.ceiling && r.light.iter().any(|l| l.light != InteriorLight::Dark)) {
        let (mut parts, mut glows): (Vec<PartId>, bool) = (vec![], false);
        for h in held_surfaces(d, &owner_of(c, &k.to_string())?)?.into_iter().filter(|h| is_ceiling(&h.key.to_string()) && light_of_surface(r, &h.key.to_string()) != InteriorLight::Dark) {
            let Some(m) = d.parts.held(h.part).and_then(|p| p.meshes().next()) else { continue };
            let own = |f: u32| decode_face_attr(m.attr(f)).is_ok_and(|a| a.self_illumination.is_some_and(|s| s > 0.0)) || m.corners(f).any(|q| glow_of(m.trailer(q)).iter().any(|x| *x > 0.0));
            if h.faces.is_empty() {
                continue;
            }
            glows = glows || h.faces.iter().any(|f| own(*f));
            ceilings.entry(h.part).or_default().extend(&h.faces);
            if !parts.contains(&h.part) {
                parts.push(h.part);
            }
        }
        if !parts.is_empty() && !glows {
            dark.push((k.clone(), parts));
        }
    }
    let lit = lit_from_above(d, c, &dark.iter().map(|x| x.0.clone()).collect::<Vec<_>>(), &ceilings)?;
    dark.retain(|x| !lit.contains(&x.0));
    if dark.is_empty() {
        return Ok(vec![]);
    }
    let rooms: Vec<&Arc<RoomRecord>> = dark.iter().filter_map(|x| e.rooms.get(&x.0)).collect();
    let names: Vec<String> = rooms.iter().map(|r| r.name.to_string()).collect();
    Ok(vec![interior_problem(
        "room-dark-ceiling",
        format!("The {} of {} {} black.", if names.len() == 1 { "ceiling" } else { "ceilings" }, listed(&names), if names.len() == 1 { "is" } else { "are" }),
        "The game's room light comes from above only. A ceiling gets none of it, so it is black unless it glows by itself, or a lamp there shows.".to_owned(),
        "Have the ceilings glow as those of new rooms do, or hang a lamp in each room.",
        dark.iter().flat_map(|x| x.1.clone()).collect(),
        rooms.first().map_or(vec![], |r| middle(d, r)),
    )])
}
