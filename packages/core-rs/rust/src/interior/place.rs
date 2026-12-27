// SPDX-License-Identifier: MIT
//! Figures beside a drag: where a room fits, what it snaps to, and what a preview shows. A preview is
//! the edit itself run on the state at the start of the drag, with no undo step (model/edit.rs); these read its result.

use super::body_room::air_in;
use super::floors::room_floors;
use super::edges::{room_edges, RoomEdge};
use super::extent::{holds, meets, middle_of, room_bounds, space_corners, walked_bounds, walked_space};
use super::follow::{plan_follow, FollowPlan};
use super::paths::{standing_places, walked_ids};
use super::platforms::{out_of_room, platform_of};
use super::shape::LEAST_SET_IN_FT;
use super::work::Work;
use crate::companion::body::BodyDrawing;
use crate::companion::{Companion, RoomBox, RoomRecord, Space, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::HULL;
use crate::build::fit::{closed_in_by_hull, inside_hull_skin};
use crate::geometry::obstruction::live_of;
use crate::geometry::state::flight_state;
use crate::geometry::voids::is_inside_void;
use crate::model::edit::State;
use crate::model::mat4::{apply_point, invert_affine, multiply, Mat4};
use crate::vec3::{add_scaled, box_of, sub, unit_div_or_x, Bounds, Vec3};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Clone, Default)]
pub struct RoomPlaced {
    pub outside_hull: Vec<Vec3>,
    /// The lowest place of its walked space, floor to top; None for a look-only room.
    pub lowest_ft: Option<f64>,
    /// Rooms it shares a place with, by name.
    pub overlaps: Vec<Text>,
    pub edges: Vec<RoomEdge>,
}

pub fn room_placed(d: &Arc<Design>, c: &Arc<Companion>, key: &Text) -> Result<RoomPlaced, SohError> {
    let Some(e) = &c.rooms else { return Ok(RoomPlaced::default()) };
    let Some(r) = e.rooms.get(key) else { return Ok(RoomPlaced::default()) };
    let mut out = RoomPlaced { edges: room_edges(d, c, key)?, ..RoomPlaced::default() };
    let middle = r.frame;
    let middle = [middle[3], middle[7], middle[11]];
    if platform_of(r).is_some() {
        // One that goes on into its room's wall ends there, whatever its record says, and what is over it is the room's.
        out.outside_hull = out_of_room(&Work::reading(&State::new(d.clone(), c.clone()))?, key)?;
    }
    // A drawn room's corners alone. Of a model its box is all there is to ask of, and its corners are no place of the room: a torus that is the
    // hull itself would be out at every one.
    let corners = match &r.seen {
        _ if platform_of(r).is_some() => vec![],
        Space::Pieces(_) | Space::Run(_) => space_corners(Some(d), &r.frame, &r.seen),
        Space::Body(b) => skin_places(b, &r.frame)?,
        _ => vec![],
    };
    for p in corners {
        // A hair toward the middle: a corner on the hull's own skin isn't outside.
        let q = add_scaled(&p, &unit_div_or_x(&sub(&middle, &p)), 0.05);
        // By the hull's own faces: to the game a room that reaches out of a hull makes that hull larger (obstruction.rs `is_inside_hull`).
        if !inside_hull_skin(d, &q, false) && !closed_in_by_hull(d, &q) {
            out.outside_hull.push(p);
        }
    }
    out.lowest_ft = lowest(r);
    out.overlaps = overlaps(d, c, key, &mut HashMap::new())?;
    Ok(out)
}

/// Places on the walls of a room shaped by its points: they may bow out far past those points, as a ball's do. No more than somebody can look at.
fn skin_places(b: &Arc<BodyDrawing>, frame: &Mat4) -> Result<Vec<Vec3>, SohError> {
    const MOST: usize = 64;
    let mut seen = HashSet::new();
    let all: Vec<Vec3> = air_in(b)?.shape.pos.view().iter().filter(|p| seen.insert(p.map(|x| (x * 100.0).round() as i64))).map(|p| apply_point(frame, p)).collect();
    Ok(all.iter().step_by(all.len().div_ceil(MOST).max(1)).copied().collect())
}

/// The rooms that a room shares a place with, by name. `stand`: where people stand in the rooms asked about so far, which is dear to find in a large one; for several rooms of one ship.
pub(super) fn overlaps(d: &Arc<Design>, c: &Arc<Companion>, key: &Text, stand: &mut HashMap<Text, Vec<Vec3>>) -> Result<Vec<Text>, SohError> {
    let mut out = vec![];
    let Some(e) = &c.rooms else { return Ok(out) };
    let Some(r) = e.rooms.get(key) else { return Ok(out) };
    let own: Vec<_> = walked_ids(r).into_iter().filter_map(|id| d.parts.held(id)).collect();
    if let Some(b) = walked_bounds(Some(d), r) {
        for (k, o) in e.rooms.iter().filter(|(k, o)| *k != key && !r.inside.contains(k) && !o.inside.contains(key)) {
            if !walked_bounds(Some(d), o).is_some_and(|x| meets(&x, &b)) {
                continue;
            }
            let theirs: Vec<_> = walked_ids(o).into_iter().filter_map(|id| d.parts.held(id)).collect();
            for (k, r) in [(key, r), (k, o)] {
                if !stand.contains_key(k) {
                    stand.insert(k.clone(), standing_places(d, r)?);
                }
            }
            let mut shares = false;
            for (places, parts) in [(&stand[key], &theirs), (&stand[k], &own)] {
                for (p, v) in places.iter().flat_map(|p| parts.iter().map(move |v| (p, v))) {
                    shares = shares || is_inside_void(d, v, p, flight_state())?;
                }
            }
            if shares {
                out.push(o.name.clone());
            }
        }
    }
    Ok(out)
}

/// The least height between floor and top over the corners of a room's pieces; a run's is its section's.
fn lowest(r: &RoomRecord) -> Option<f64> {
    let s = walked_space(r)?;
    if let Space::Run(run) = s {
        return Some(run.height);
    }
    let all = super::shape::pieces_of(s).iter().flat_map(|p| p.outline.iter().map(move |c| super::shape::ceiling_at(p, &c.at) - super::shape::floor_at(&p.floor, &c.at)));
    all.reduce(f64::min)
}

/// What a drag shows, from the state at its start and the one the preview made.
#[derive(Clone, Default)]
pub struct DragFigures {
    pub placed: Vec<(Text, RoomPlaced)>,
    /// Every stretch and gap, before release.
    pub follow: FollowPlan,
    /// Rooms left in place that a moved one now comes too near.
    pub too_near: Vec<Text>,
}

pub fn drag_figures(start: &State, preview: &State, rooms: &[Text]) -> Result<DragFigures, SohError> {
    let (Some(was), Some(is)) = (&start.companion().rooms, &preview.companion().rooms) else { return Ok(DragFigures::default()) };
    let mut out = DragFigures::default();
    let mut moves = vec![];
    for k in rooms {
        let (Some(a), Some(b)) = (was.rooms.get(k), is.rooms.get(k)) else { continue };
        moves.push((k.clone(), multiply(&b.frame, &invert_affine(&a.frame)?)));
        out.placed.push((k.clone(), room_placed(preview.design(), preview.companion(), k)?));
    }
    out.follow = plan_follow(start.design(), start.companion(), &moves)?;
    // Told by name; the moved ones among themselves are as they were.
    let w = super::work::Work::reading(preview)?;
    out.too_near = super::moves::now_too_near(&w, rooms)?;
    Ok(out)
}

named! {
    pub enum SnapKind { Corner = "corner", Wall = "wall", Center = "center", Floor = "floor", Hull = "hull" }
}

#[derive(Clone, Copy)]
pub struct SnapPoint {
    pub at: Vec3,
    pub kind: SnapKind,
}

/// What a room dragged in a box can snap to: the rooms, the heights of their floors, and the hull. It places, and never resizes.
pub fn snap_points(d: &Arc<Design>, c: &Arc<Companion>, near: &RoomBox) -> Result<Vec<SnapPoint>, SohError> {
    let near = Bounds { min: near.min, max: near.max };
    let mut out: Vec<SnapPoint> = vec![];
    let mut put = |at: Vec3, kind: SnapKind| {
        if holds(&near, &at) && !out.iter().any(|o| o.kind == kind && crate::vec3::distance(&o.at, &at) < LEAST_SET_IN_FT / 10.0) {
            out.push(SnapPoint { at, kind });
        }
    };
    let Some(e) = &c.rooms else { return Ok(out) };
    for (_, r) in e.rooms.iter() {
        let Some(b) = room_bounds(Some(d), r).filter(|b| meets(b, &near)) else { continue };
        for p in super::shape::pieces_of(&r.seen) {
            let floor = |at: &[f64; 2]| crate::model::mat4::apply_point(&r.frame, &[at[0], at[1], super::shape::floor_at(&p.floor, at)]);
            for (i, a) in p.outline.iter().enumerate() {
                let z = p.outline[(i + 1) % p.outline.len()].at;
                put(floor(&a.at), SnapKind::Corner);
                put(floor(&[(a.at[0] + z[0]) / 2.0, (a.at[1] + z[1]) / 2.0]), SnapKind::Wall);
            }
        }
        put(middle_of(&b), SnapKind::Center);
    }
    for p in live_of(d, &[HULL]) {
        if let Some(m) = crate::build::rooms::list_mesh(p).filter(|m| box_of(m.shape.pos.view().iter()).is_some_and(|b| meets(&b, &near))) {
            m.shape.pos.view().iter().for_each(|q| put(*q, SnapKind::Hull));
        }
    }
    let middle = middle_of(&near);
    for f in room_floors(d, c)? {
        put([middle[0], middle[1], f.z], SnapKind::Floor);
    }
    Ok(out)
}

