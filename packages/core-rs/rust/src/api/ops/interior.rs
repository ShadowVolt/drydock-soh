// SPDX-License-Identifier: MIT
//! The interior's questions that a drag asks at every move of the pointer, asked of a document, a trial or a design with its
//! companion, and answered in columns. api/interior.rs answers the same three as plain lists for a caller who asks once.

use super::{ops, On};
use crate::api::interior::{moves_of, plan, room_of, snaps};
use crate::api::plain_out::plain;
use crate::companion::Text;
use crate::interior::{follow, place};
use crate::ops::Ops;
use crate::wire::{SohError, Value};
use std::sync::Arc;

pub fn register(ops: &mut Ops) {
    ops!(ops,
        "interior.snapPoints" => snap_points,
        "interior.roomPlaced" => room_placed,
        "interior.dragFigures" => drag_figures,
        "interior.planFollow" => plan_follow,
    );
}

pub struct SnapAsk {
    pub on: On,
    pub near: Value,
}
/// `at`: x, y, z of each. `kind`: its place in place.rs `SnapKind`, which SNAP_KINDS in ops.ts has in the same order.
pub struct SnapPoints {
    pub at: Arc<[f64]>,
    pub kind: Arc<[u8]>,
}
pub struct PlacedAsk {
    pub on: On,
    pub room: Value,
}
/// `holds`: its place in edges.rs `Holds` (EDGE_HOLDS). `by`: -1 for none. `ends`: six numbers each.
pub struct EdgeColumns {
    pub key: Vec<String>,
    pub holds: Arc<[u8]>,
    pub by: Arc<[i32]>,
    pub ends: Arc<[f64]>,
}
pub struct PlacedRoom {
    pub room: Text,
    pub outside_hull: Arc<[f64]>,
    pub lowest_ft: Option<f64>,
    pub overlaps: Vec<Text>,
    pub edges: EdgeColumns,
}
pub struct DragAsk {
    /// The state at the drag's start, and the trial made of it by the drag's own edit.
    pub start: On,
    pub shown: On,
    pub rooms: Vec<Value>,
}
pub struct DragFigures {
    pub placed: Vec<PlacedRoom>,
    pub follow: Value,
    pub too_near: Vec<Text>,
}
pub struct FollowAsk {
    pub on: On,
    pub moves: Value,
}
plain! {
    SnapAsk { on, near }
    SnapPoints { at, kind }
    PlacedAsk { on, room }
    EdgeColumns { key, holds, by, ends }
    PlacedRoom { room, outside_hull, lowest_ft, overlaps, edges }
    DragAsk { start, shown, rooms }
    DragFigures { placed, follow, too_near }
    FollowAsk { on, moves }
}

fn columns(room: Text, p: place::RoomPlaced) -> PlacedRoom {
    PlacedRoom {
        room,
        outside_hull: p.outside_hull.concat().into(),
        lowest_ft: p.lowest_ft,
        overlaps: p.overlaps,
        edges: EdgeColumns {
            holds: p.edges.iter().map(|e| e.holds as u8).collect(),
            by: p.edges.iter().map(|e| e.by.map_or(-1, |id| i32::from(id.0))).collect(),
            ends: p.edges.iter().flat_map(|e| e.a.into_iter().chain(e.b)).collect(),
            key: p.edges.into_iter().map(|e| e.key).collect(),
        },
    }
}

fn snap_points(a: SnapAsk) -> Result<SnapPoints, SohError> {
    let l = snaps(a.on.0.design(), a.on.0.companion(), &a.near)?;
    Ok(SnapPoints { at: l.iter().flat_map(|s| s.at).collect(), kind: l.iter().map(|s| s.kind as u8).collect() })
}
fn room_placed(a: PlacedAsk) -> Result<PlacedRoom, SohError> {
    let key = room_of(a.on.0.companion(), &a.room, "roomPlaced: room")?;
    let p = place::room_placed(a.on.0.design(), a.on.0.companion(), &key)?;
    Ok(columns(key, p))
}
fn drag_figures(a: DragAsk) -> Result<DragFigures, SohError> {
    let rooms: Vec<Text> = a.rooms.iter().enumerate().map(|(i, r)| room_of(a.start.0.companion(), r, &format!("dragFigures: rooms[{i}]"))).collect::<Result<_, _>>()?;
    let f = place::drag_figures(&a.start.0, &a.shown.0, &rooms)?;
    Ok(DragFigures { placed: f.placed.into_iter().map(|(k, p)| columns(k, p)).collect(), follow: plan(&f.follow), too_near: f.too_near })
}
fn plan_follow(a: FollowAsk) -> Result<Value, SohError> {
    let c = a.on.0.companion();
    Ok(plan(&follow::plan_follow(a.on.0.design(), c, &moves_of(c, &a.moves)?)?))
}
