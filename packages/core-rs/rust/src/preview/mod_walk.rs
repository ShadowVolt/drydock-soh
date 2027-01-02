// SPDX-License-Identifier: MIT
//! Compact static walk-geometry snapshot & Preview stock crew `server_actors` export (OSM API 1.3).

use super::asks::{Asks, Where};
use super::body::In;
use super::crew::Role;
use super::run::Run;
use crate::checks::geometry_checks::{operator_loc, screen_center};
use crate::checks::report::{group_name_of, live};
use crate::companion::{InteriorLight, Text};
use crate::format::part_types::*;
use crate::format::parts::{Part, PartId, BIT_HIDE};
use crate::geometry::movement::{gravity_type_of, stored_up};
use crate::geometry::paths::path_segment_ends;
use crate::geometry::rasterise::state_mesh;
use crate::geometry::voids::{face_list_data, is_inside_stored_faces, tie_of, void_data};
use crate::js::jsmath::atan2;
use crate::mesh::Mesh;
use crate::model::bodies::lift_body;
use crate::model::mat4::apply_point;
use crate::model::settings::{setting_of, SettingValue};
use crate::model::state_parts::{LIFT_CAR, LIFT_ROOM_VOID};
use crate::vec3::{add_scaled, box_of, cross, dot, length, mid, sub, unit_div, Vec3};
use std::sync::Arc;

/// API 1.3 `OsmWalkEdge.edge_kind` constants matching `api/osm.h` (`OSM_EDGE_*`).
pub mod edge_kind {
    pub const WALK_PATH: u32 = 0;
    pub const DOOR: u32 = 1;
    pub const LADDER: u32 = 2;
    pub const LIFT_STOP: u32 = 3;
    pub const AIRLOCK: u32 = 4;
    pub const STAIR: u32 = 5;
}

/// API 1.3 `OsmWalkSpot.spot_kind` constants matching `api/osm.h` (`OSM_SPOT_*`).
pub mod spot_kind {
    pub const BERTH: u32 = 1;
    pub const STATION: u32 = 2;
    pub const GAME_TABLE: u32 = 7;
    pub const CITIZEN_POST: u32 = 8;
    pub const TROOP_POST: u32 = 9;
    pub const LIVESTOCK_POST: u32 = 10;
    pub const STATION_DESIGNER: u32 = 11;
    pub const SPACECRAFT_PARKING_SPOT: u32 = 12;
    pub const VEHICLE_BAY: u32 = 13;
}

const OSM_FRAME_SHIP: u32 = 1;
const OSM_FRAME_WORLD: u32 = 3;
const OSM_SA_IS_ALIVE: u32 = 2;

/// API 1.3 `OsmWalkRoom` snapshot entry.
#[derive(Clone, PartialEq, Debug)]
pub struct WalkRoom {
    pub room_id: u32,
    pub name: String,
    pub room_type: u32,
    pub access: u32,
    pub gravity_type: u32,
    pub gravity_up: [f32; 3],
    pub air: f32,
    pub light_state: u32,
    pub sunlit: u32,
    pub bbox_min: [f32; 3],
    pub bbox_max: [f32; 3],
}

/// Walkable floor plane/polygon/stair triangle range in `ModWalkSnapshot::floor_verts`.
#[derive(Clone, PartialEq, Debug)]
pub struct WalkFloor {
    pub room_id: u32,
    pub part_id: u32,
    /// `0` = flat floor, `1` = sloped ramp/stair.
    pub kind: u32,
    pub normal: [f32; 3],
    pub plane_d: f32,
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub vert_offset: u32,
    pub vert_count: u32,
}

/// Solid barrier triangle range in `ModWalkSnapshot::barrier_verts`.
#[derive(Clone, PartialEq, Debug)]
pub struct WalkBarrier {
    pub part_id: u32,
    pub tied_part: u32,
    pub normal: [f32; 3],
    pub plane_d: f32,
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub vert_offset: u32,
    pub vert_count: u32,
}

/// API 1.3 `OsmWalkEdge` snapshot entry (doors, ladders, lift stops, walk paths/stairs).
#[derive(Clone, PartialEq, Debug)]
pub struct WalkEdge {
    pub edge_id: u32,
    pub edge_kind: u32,
    pub from_room: u32,
    pub to_room: u32,
    pub part_id: u32,
    pub p0: [f32; 3],
    pub p1: [f32; 3],
    pub access: u32,
    pub open: u32,
    pub locked: u32,
    pub lift_id: u32,
    pub stop_index: u32,
    pub stop_name: String,
    pub gravity_up: [f32; 3],
}

/// API 1.3 `OsmWalkSpot` snapshot entry.
#[derive(Clone, PartialEq, Debug)]
pub struct WalkSpot {
    pub spot_id: u32,
    pub spot_kind: u32,
    pub room_id: u32,
    pub part_id: u32,
    pub pos: [f32; 3],
    pub facing: [f32; 3],
    pub posture: u32,
    pub occupied: u32,
    pub gravity_up: [f32; 3],
    pub berth_type: u32,
    pub flags: u32,
}

/// API 1.3 `OsmServerActor` snapshot entry for stock Preview crew (`run.own.crew.people`).
#[derive(Clone, PartialEq, Debug)]
pub struct ModServerActor {
    pub atom_id: u32,
    pub parent_kind: u32,
    pub parent_handle: u32,
    pub pos: [f32; 3],
    pub yaw: f32,
    pub speed: f32,
    pub npc_role: u32,
    pub station_id: u32,
    pub posture: u32,
    pub species_key: String,
    pub chroma: u32,
    pub flags: u32,
}

/// Baked tangent-plane walkability grid for a room, computed from `ShipAsks` room voids & collision.
#[derive(Clone, PartialEq, Debug)]
pub struct WalkRoomGrid {
    pub room_id: u32,
    pub right: [f32; 3],
    pub forward: [f32; 3],
    pub up: [f32; 3],
    pub origin_u: f32,
    pub origin_v: f32,
    pub cell_size: f32,
    pub width: u32,
    pub height: u32,
    /// `0` = blocked / outside room void / wall / barrier, `1` = walkable floor.
    pub walkable: Arc<[u8]>,
    /// Floor height along `up`.
    pub heights: Arc<[f32]>,
}

/// Compact static walk-geometry snapshot emitted once per Preview run.
#[derive(Clone, PartialEq, Debug)]
pub struct ModWalkSnapshot {
    pub ship_structure: u32,
    pub rooms: Vec<WalkRoom>,
    pub edges: Vec<WalkEdge>,
    pub spots: Vec<WalkSpot>,
    pub floors: Vec<WalkFloor>,
    pub floor_verts: Arc<[f32]>,
    pub barriers: Vec<WalkBarrier>,
    pub barrier_verts: Arc<[f32]>,
    pub room_grids: Vec<WalkRoomGrid>,
    pub server_actors: Vec<ModServerActor>,
}

fn f32_3(v: Vec3) -> [f32; 3] {
    [v[0] as f32, v[1] as f32, v[2] as f32]
}

fn rotate_up(mat: &[f64; 16], up: Vec3) -> Vec3 {
    let v = [
        mat[0] * up[0] + mat[1] * up[1] + mat[2] * up[2],
        mat[4] * up[0] + mat[5] * up[1] + mat[6] * up[2],
        mat[8] * up[0] + mat[9] * up[1] + mat[10] * up[2],
    ];
    let l = length(&v);
    if l.is_finite() && l > 1e-6 { unit_div(&v) } else { [0.0, 0.0, 1.0] }
}

fn name_of(p: &Part) -> Text {
    group_name_of(p).map_or_else(|| "".into(), |n| Text::from_units(&n))
}

fn access_of(p: &Part) -> u32 {
    match setting_of(p, "access") {
        Some(SettingValue::Num(x)) => (*x).max(0.0) as u32,
        _ => 0,
    }
}

fn room_at_point(room_meshes: &[(u32, bool, Arc<Mesh>, Vec3)], pt: &Vec3) -> (u32, Vec3) {
    for (id, _, mesh, up) in room_meshes {
        if is_inside_stored_faces(mesh, pt) {
            return (*id, *up);
        }
    }
    (0, [0.0, 0.0, 1.0])
}

fn non_lift_room_at(room_meshes: &[(u32, bool, Arc<Mesh>, Vec3)], pt: &Vec3) -> (u32, Vec3) {
    for (id, is_lift, mesh, up) in room_meshes {
        if !*is_lift && is_inside_stored_faces(mesh, pt) {
            return (*id, *up);
        }
    }
    (0, [0.0, 0.0, 1.0])
}

fn room_mesh_by_id(room_meshes: &[(u32, bool, Arc<Mesh>, Vec3)], id: u32) -> Option<&Arc<Mesh>> {
    room_meshes.iter().find(|(rid, _, _, _)| *rid == id).map(|(_, _, mesh, _)| mesh)
}

fn part_center(p: &Arc<Part>) -> Option<Vec3> {
    if let Some(c) = screen_center(p) {
        return Some(c);
    }
    let corners: Vec<Vec3> = p.meshes().flat_map(|m| m.shape.pos.view().iter().copied().collect::<Vec<_>>()).collect();
    box_of(&corners).map(|b| mid(&b.min, &b.max))
}

fn tri_bounds(a: Vec3, b: Vec3, c: Vec3) -> ([f32; 3], [f32; 3]) {
    let min = std::array::from_fn(|k| a[k].min(b[k]).min(c[k]) as f32);
    let max = std::array::from_fn(|k| a[k].max(b[k]).max(c[k]) as f32);
    (min, max)
}

fn tangent_basis(up_in: &Vec3) -> (Vec3, Vec3, Vec3) {
    let ul = length(up_in);
    let up = if ul.is_finite() && ul > 1e-6 { unit_div(up_in) } else { [0.0, 0.0, 1.0] };
    let alt: Vec3 = if up[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    let proj = add_scaled(&alt, &up, -dot(&alt, &up));
    let pl = length(&proj);
    let fwd0 = if pl.is_finite() && pl > 1e-6 { [proj[0] / pl, proj[1] / pl, proj[2] / pl] } else { [0.0, 1.0, 0.0] };
    let r = cross(&fwd0, &up);
    let rl = length(&r);
    let right = if rl.is_finite() && rl > 1e-6 { [r[0] / rl, r[1] / rl, r[2] / rl] } else { [1.0, 0.0, 0.0] };
    let forward = cross(&up, &right);
    (right, forward, up)
}

/// Collisionless interior `MESH` prop geometry collected for walk-grid obstacle avoidance.
struct PropObstacle {
    min: [f64; 3],
    max: [f64; 3],
    tris: Vec<[Vec3; 3]>,
    footprint_area: f64,
    max_span: f64,
}

fn aabb_overlaps(amin: &[f64; 3], amax: &[f64; 3], bmin: &[f64; 3], bmax: &[f64; 3]) -> bool {
    amin[0] <= bmax[0] && amax[0] >= bmin[0] &&
    amin[1] <= bmax[1] && amax[1] >= bmin[1] &&
    amin[2] <= bmax[2] && amax[2] >= bmin[2]
}

/// Möller–Trumbore segment-triangle intersection (`t in [0, 1]`).
fn seg_hits_tri(p0: &Vec3, p1: &Vec3, a: &Vec3, b: &Vec3, c: &Vec3) -> bool {
    let dir = sub(p1, p0);
    let e1 = sub(b, a);
    let e2 = sub(c, a);
    let pvec = cross(&dir, &e2);
    let det = dot(&e1, &pvec);
    if det.abs() < 1e-9 {
        return false;
    }
    let inv_det = 1.0 / det;
    let tvec = sub(p0, a);
    let u = dot(&tvec, &pvec) * inv_det;
    if !(-1e-6..=1.0 + 1e-6).contains(&u) {
        return false;
    }
    let qvec = cross(&tvec, &e1);
    let v = dot(&dir, &qvec) * inv_det;
    if v < -1e-6 || u + v > 1.0 + 1e-6 {
        return false;
    }
    let t = dot(&e2, &qvec) * inv_det;
    (0.0..=1.0).contains(&t)
}

/// Positive-ray triangle hit (`t > 0`) for odd-even inside-solid checks on compact closed mesh props.
fn ray_hits_tri_pos(orig: &Vec3, dir: &Vec3, a: &Vec3, b: &Vec3, c: &Vec3) -> bool {
    let e1 = sub(b, a);
    let e2 = sub(c, a);
    let pvec = cross(dir, &e2);
    let det = dot(&e1, &pvec);
    if det.abs() < 1e-9 {
        return false;
    }
    let inv_det = 1.0 / det;
    let tvec = sub(orig, a);
    let u = dot(&tvec, &pvec) * inv_det;
    if !(0.0..=1.0).contains(&u) {
        return false;
    }
    let qvec = cross(&tvec, &e1);
    let v = dot(dir, &qvec) * inv_det;
    if v < 0.0 || u + v > 1.0 {
        return false;
    }
    dot(&e2, &qvec) * inv_det > 1e-5
}

fn prop_blocks_segment(props: &[&PropObstacle], p0: &Vec3, p1: &Vec3) -> bool {
    let smin = [p0[0].min(p1[0]) - 1e-3, p0[1].min(p1[1]) - 1e-3, p0[2].min(p1[2]) - 1e-3];
    let smax = [p0[0].max(p1[0]) + 1e-3, p0[1].max(p1[1]) + 1e-3, p0[2].max(p1[2]) + 1e-3];
    for prop in props {
        if !aabb_overlaps(&prop.min, &prop.max, &smin, &smax) {
            continue;
        }
        for [a, b, c] in &prop.tris {
            if seg_hits_tri(p0, p1, a, b, c) {
                return true;
            }
        }
    }
    false
}

fn prop_blocks_column(
    props: &[&PropObstacle],
    room_area: f64,
    foot: &Vec3,
    right: &Vec3,
    forward: &Vec3,
    up: &Vec3,
) -> bool {
    if props.is_empty() {
        return false;
    }
    // Check 5 vertical body-height probes [0.9..6.0 ft] (center + 0.65 ft shoulder ring)
    // so rugs (< 0.9 ft) and ceiling fixtures (> 6.0 ft) never block, while tables/consoles/chairs/pillars do.
    let offsets: [(f64, f64); 5] = [(0.0, 0.0), (0.65, 0.0), (-0.65, 0.0), (0.0, 0.65), (0.0, -0.65)];
    let chest = add_scaled(foot, up, 2.5);
    let mut cmin = [f64::INFINITY; 3];
    let mut cmax = [f64::NEG_INFINITY; 3];
    let lo = add_scaled(foot, up, 0.9);
    let hi = add_scaled(foot, up, 6.0);
    for k in 0..3 {
        cmin[k] = lo[k].min(hi[k]) - 0.75;
        cmax[k] = lo[k].max(hi[k]) + 0.75;
    }

    for prop in props {
        if !aabb_overlaps(&prop.min, &prop.max, &cmin, &cmax) {
            continue;
        }
        for &(du, dv) in &offsets {
            let base = [
                foot[0] + right[0] * du + forward[0] * dv,
                foot[1] + right[1] * du + forward[1] * dv,
                foot[2] + right[2] * du + forward[2] * dv,
            ];
            let p0 = add_scaled(&base, up, 0.9);
            let p1 = add_scaled(&base, up, 6.0);
            for [a, b, c] in &prop.tris {
                if seg_hits_tri(&p0, &p1, a, b, c) {
                    return true;
                }
            }
        }
        // For interior solids (consoles, tables, crates, pillars whose top/bottom lie outside [0.9..6.0]),
        // test odd-even horizontal ray containment at chest height.
        if prop.max_span <= 60.0
            && prop.footprint_area < room_area * 0.45
            && chest[0] >= prop.min[0] && chest[0] <= prop.max[0]
            && chest[1] >= prop.min[1] && chest[1] <= prop.max[1]
            && chest[2] >= prop.min[2] && chest[2] <= prop.max[2]
        {
            // Slight skew ray avoids grazing axis-aligned coplanar box edges.
            let rdir = [0.9961947, 0.0697565, 0.0523360];
            let mut hits = 0u32;
            for [a, b, c] in &prop.tris {
                if ray_hits_tri_pos(&chest, &rdir, a, b, c) {
                    hits += 1;
                }
            }
            if (hits & 1) == 1 {
                return true;
            }
        }
    }
    false
}

fn bake_room_grid(
    run: &Run,
    room: &WalkRoom,
    spots: &[WalkSpot],
    edges: &[WalkEdge],
    room_props: &[&PropObstacle],
) -> Option<WalkRoomGrid> {
    use std::collections::VecDeque;

    let up_in = [f64::from(room.gravity_up[0]), f64::from(room.gravity_up[1]), f64::from(room.gravity_up[2])];
    let (right, forward, up) = tangent_basis(&up_in);
    let mut u_min = f64::INFINITY;
    let mut u_max = f64::NEG_INFINITY;
    let mut v_min = f64::INFINITY;
    let mut v_max = f64::NEG_INFINITY;
    let mut h_min = f64::INFINITY;
    let mut h_max = f64::NEG_INFINITY;
    for ix in 0..2 {
        for iy in 0..2 {
            for iz in 0..2 {
                let c = [
                    f64::from(if ix == 0 { room.bbox_min[0] } else { room.bbox_max[0] }),
                    f64::from(if iy == 0 { room.bbox_min[1] } else { room.bbox_max[1] }),
                    f64::from(if iz == 0 { room.bbox_min[2] } else { room.bbox_max[2] }),
                ];
                u_min = u_min.min(dot(&c, &right));
                u_max = u_max.max(dot(&c, &right));
                v_min = v_min.min(dot(&c, &forward));
                v_max = v_max.max(dot(&c, &forward));
                h_min = h_min.min(dot(&c, &up));
                h_max = h_max.max(dot(&c, &up));
            }
        }
    }
    if !u_min.is_finite() || !v_min.is_finite() || !h_min.is_finite() {
        return None;
    }
    let span_u = (u_max - u_min).max(1.0);
    let span_v = (v_max - v_min).max(1.0);
    let room_area = span_u * span_v;
    let cell_size = (span_u.max(span_v) / 64.0).max(2.5);
    let width = ((span_u / cell_size).ceil() as usize).clamp(1, 64);
    let height = ((span_v / cell_size).ceil() as usize).clamp(1, 64);
    let origin_u = u_min;
    let origin_v = v_min;
    let max_step_dh = (cell_size * 1.05).clamp(2.2, 4.0);
    let states = &run.own.ship.states;
    let asks = &run.own.asks;
    let rid = room.room_id;

    let cell_center = |gx: usize, gy: usize| -> (f64, f64) {
        (origin_u + (gx as f64 + 0.5) * cell_size, origin_v + (gy as f64 + 0.5) * cell_size)
    };
    let pos_of = |u: f64, v: f64, h: f64| -> Vec3 {
        [
            right[0] * u + forward[0] * v + up[0] * h,
            right[1] * u + forward[1] * v + up[1] * h,
            right[2] * u + forward[2] * v + up[2] * h,
        ]
    };

    let probe_cell = |u: f64, v: f64, ref_h: f64, max_delta: f64| -> Option<f64> {
        for lift in [2.0f64, 0.5] {
            let probe = pos_of(u, v, ref_h + lift);
            let Ok(Some(fl)) = asks.floor(states, &probe, &up) else { continue };
            if !fl.height.is_finite() || dot(&fl.normal, &up).abs() <= 0.65 {
                continue;
            }
            let floor_h = dot(&probe, &up) - fl.height;
            if !floor_h.is_finite() || (floor_h - ref_h).abs() > max_delta {
                continue;
            }
            let foot = pos_of(u, v, floor_h);
            let in_room = matches!(
                asks.room_at(states, &add_scaled(&foot, &up, 0.25)),
                Ok(Where::Room { id, .. }) if u32::from(id.0) == rid
            );
            if !in_room {
                continue;
            }
            let col0 = add_scaled(&foot, &up, 0.5);
            let col1 = add_scaled(&foot, &up, 5.2);
            if !matches!(asks.blocked(states, &col0, &col1), Ok(None)) {
                continue;
            }
            if prop_blocks_column(room_props, room_area, &foot, &right, &forward, &up) {
                continue;
            }
            return Some(floor_h);
        }
        None
    };

    let mut walkable = vec![0u8; width * height];
    let mut heights = vec![0.0f32; width * height];
    let mut queue: VecDeque<(usize, usize)> = VecDeque::new();

    let mut try_seed = |pt: &Vec3, max_delta: f64| {
        let u = dot(pt, &right);
        let v = dot(pt, &forward);
        let h = dot(pt, &up);
        let gx_i = ((u - origin_u) / cell_size).floor() as isize;
        let gy_i = ((v - origin_v) / cell_size).floor() as isize;
        if gx_i < 0 || gy_i < 0 || gx_i >= width as isize || gy_i >= height as isize {
            return;
        }
        let (gx, gy) = (gx_i as usize, gy_i as usize);
        let idx = gy * width + gx;
        if walkable[idx] != 0 {
            return;
        }
        let (cu, cv) = cell_center(gx, gy);
        if let Some(fh) = probe_cell(cu, cv, h, max_delta) {
            walkable[idx] = 1;
            heights[idx] = fh as f32;
            queue.push_back((gx, gy));
        }
    };

    for sp in spots {
        if sp.room_id != rid {
            continue;
        }
        let pt = [f64::from(sp.pos[0]), f64::from(sp.pos[1]), f64::from(sp.pos[2])];
        try_seed(&pt, 8.0);
    }
    for e in edges {
        if e.from_room == rid {
            let pt = [f64::from(e.p0[0]), f64::from(e.p0[1]), f64::from(e.p0[2])];
            try_seed(&pt, 8.0);
        }
        if e.to_room == rid {
            let pt = [f64::from(e.p1[0]), f64::from(e.p1[1]), f64::from(e.p1[2])];
            try_seed(&pt, 8.0);
        }
    }

    if queue.is_empty() {
        let mut best: Option<(usize, usize, f64)> = None;
        let span_h = (h_max - h_min).max(1.0);
        for band_frac in [0.15f64, 0.5] {
            let ref_h = h_min + span_h * band_frac;
            for iy in 0..9 {
                let gy = (iy * height.saturating_sub(1)) / 8;
                for ix in 0..9 {
                    let gx = (ix * width.saturating_sub(1)) / 8;
                    let (cu, cv) = cell_center(gx, gy);
                    if let Some(fh) = probe_cell(cu, cv, ref_h, span_h) {
                        if best.is_none_or(|(_, _, bh)| fh < bh) {
                            best = Some((gx, gy, fh));
                        }
                    }
                }
            }
        }
        if let Some((gx, gy, fh)) = best {
            let idx = gy * width + gx;
            walkable[idx] = 1;
            heights[idx] = fh as f32;
            queue.push_back((gx, gy));
        }
    }

    if queue.is_empty() {
        return None;
    }

    const DIRS: [(isize, isize); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
    while let Some((gx, gy)) = queue.pop_front() {
        let cur_idx = gy * width + gx;
        let cur_h = f64::from(heights[cur_idx]);
        let (cu, cv) = cell_center(gx, gy);
        let cur_chest = pos_of(cu, cv, cur_h + 2.5);
        for (dx, dy) in DIRS {
            let nx_i = gx as isize + dx;
            let ny_i = gy as isize + dy;
            if nx_i < 0 || ny_i < 0 || nx_i >= width as isize || ny_i >= height as isize {
                continue;
            }
            let (nx, ny) = (nx_i as usize, ny_i as usize);
            let nidx = ny * width + nx;
            if walkable[nidx] != 0 {
                continue;
            }
            let (nu, nv) = cell_center(nx, ny);
            let Some(nh) = probe_cell(nu, nv, cur_h, max_step_dh) else { continue };
            let next_chest = pos_of(nu, nv, nh + 2.5);
            if !matches!(asks.blocked(states, &cur_chest, &next_chest), Ok(None)) {
                continue;
            }
            if prop_blocks_segment(room_props, &cur_chest, &next_chest) {
                continue;
            }
            walkable[nidx] = 1;
            heights[nidx] = nh as f32;
            queue.push_back((nx, ny));
        }
    }

    Some(WalkRoomGrid {
        room_id: rid,
        right: f32_3(right),
        forward: f32_3(forward),
        up: f32_3(up),
        origin_u: origin_u as f32,
        origin_v: origin_v as f32,
        cell_size: cell_size as f32,
        width: width as u32,
        height: height as u32,
        walkable: walkable.into(),
        heights: heights.into(),
    })
}

/// Build the static walk-geometry snapshot for a Preview run.
pub fn mod_walk(run: &Run) -> ModWalkSnapshot {
    let design = &run.own.copy.design;
    let ship_structure = run.own.report.structure as u32;

    let mut rooms = Vec::new();
    let mut room_meshes: Vec<(u32, bool, Arc<Mesh>, Vec3)> = Vec::new();
    let mut floors = Vec::new();
    let mut floor_verts: Vec<f32> = Vec::new();
    let mut barriers = Vec::new();
    let mut barrier_verts: Vec<f32> = Vec::new();

    // 1. Rooms, gravity frames, and walkable floor/ramp polygons.
    for p in live(design) {
        if !(p.ty == LIFT || (p.ty == ROOM_VOID && tie_of(p).0 == PartId(0))) {
            continue;
        }
        let Some(void) = void_data(p) else { continue };
        let Some(mesh) = void.all_places().first() else { continue };
        let bounds = face_list_data(mesh).bounds();
        let name = name_of(p);
        let raw_up = stored_up(p);
        let up_len = length(&raw_up);
        let up = if up_len.is_finite() && up_len > 1e-6 { unit_div(&raw_up) } else { [0.0, 0.0, 1.0] };
        let gravity_type = u32::from(gravity_type_of(p));
        let air = run.own.ship.air.get(&name).map_or(0.5, |v| f32::from(*v) / 200.0);
        let light_state = match run.own.ship.lights.get(&name) {
            Some(InteriorLight::Dark) => 0,
            Some(InteriorLight::Dim) => 2,
            _ => 1,
        };
        let sunlit = u32::from(matches!(setting_of(p, "sunlit"), Some(SettingValue::Bool(true)) | None));
        let room_id = u32::from(p.id.0);

        rooms.push(WalkRoom {
            room_id,
            name: name.to_string(),
            room_type: u32::from(p.ty),
            access: access_of(p),
            gravity_type,
            gravity_up: f32_3(up),
            air,
            light_state,
            sunlit,
            bbox_min: f32_3(bounds.min),
            bbox_max: f32_3(bounds.max),
        });
        room_meshes.push((room_id, p.ty == LIFT, mesh.clone(), up));

        let center = mid(&bounds.min, &bounds.max);
        let pos = mesh.shape.pos.view();
        for [a, b, c] in pos.tris() {
            let tri_c = [(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0, (a[2] + b[2] + c[2]) / 3.0];
            let mut n = cross(&sub(b, a), &sub(c, a));
            let nl = length(&n);
            if !nl.is_finite() || nl <= 1e-6 {
                continue;
            }
            n = [n[0] / nl, n[1] / nl, n[2] / nl];
            // Orient face normal inward using inside/outside containment probes (handles non-convex/terraced rooms).
            let eps = 0.05;
            let plus_in = is_inside_stored_faces(mesh, &[tri_c[0] + n[0] * eps, tri_c[1] + n[1] * eps, tri_c[2] + n[2] * eps]);
            let minus_in = is_inside_stored_faces(mesh, &[tri_c[0] - n[0] * eps, tri_c[1] - n[1] * eps, tri_c[2] - n[2] * eps]);
            let flip = match (plus_in, minus_in) {
                (true, false) => false,
                (false, true) => true,
                _ => dot(&n, &sub(&center, &tri_c)) < 0.0,
            };
            if flip {
                n = [-n[0], -n[1], -n[2]];
            }
            let align = dot(&n, &up);
            if align <= 0.65 {
                continue;
            }
            let vert_offset = (floor_verts.len() / 3) as u32;
            floor_verts.extend(f32_3(*a));
            floor_verts.extend(f32_3(*b));
            floor_verts.extend(f32_3(*c));
            let (min, max) = tri_bounds(*a, *b, *c);
            floors.push(WalkFloor {
                room_id,
                part_id: room_id,
                kind: u32::from(align < 0.99),
                normal: f32_3(n),
                plane_d: dot(&n, a) as f32,
                min,
                max,
                vert_offset,
                vert_count: 3,
            });
        }
    }

    // 2. Barriers.
    for p in live(design).filter(|p| p.ty == BARRIER) {
        let tied_part = u32::from(tie_of(p).0.0);
        let part_id = u32::from(p.id.0);
        for m in p.meshes() {
            for [a, b, c] in m.shape.pos.view().tris() {
                let raw_n = cross(&sub(b, a), &sub(c, a));
                let nl = length(&raw_n);
                if !nl.is_finite() || nl <= 1e-6 {
                    continue;
                }
                let n = [raw_n[0] / nl, raw_n[1] / nl, raw_n[2] / nl];
                let vert_offset = (barrier_verts.len() / 3) as u32;
                barrier_verts.extend(f32_3(*a));
                barrier_verts.extend(f32_3(*b));
                barrier_verts.extend(f32_3(*c));
                let (min, max) = tri_bounds(*a, *b, *c);
                barriers.push(WalkBarrier {
                    part_id,
                    tied_part,
                    normal: f32_3(n),
                    plane_d: dot(&n, a) as f32,
                    min,
                    max,
                    vert_offset,
                    vert_count: 3,
                });
            }
        }
    }

    // 3. Walk edges: doors, lifts (per-stop gravity_up), ladders, walk paths/stairs.
    let mut edges = Vec::new();
    let mut next_edge_id = 1u32;

    let walk_path_ends: Vec<[Vec3; 2]> = live(design)
        .filter(|p| p.ty == PATH_WALK)
        .filter_map(|p| path_segment_ends(p).ok().flatten())
        .collect();

    for (door_id, door) in &run.own.ship.states.doors {
        let mut p0 = door.switches[0];
        let mut p1 = door.switches[1];
        let (mut from_room, mut up0) = room_at_point(&room_meshes, &p0);
        let (mut to_room, _) = room_at_point(&room_meshes, &p1);
        if door.lift.is_none() && (from_room == 0 || to_room == 0) {
            let center = mid(&door.switches[0], &door.switches[1]);
            let mut axes: Vec<Vec3> = vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
            if let Some(dp) = design.parts.held(*door_id) {
                let pts: Vec<Vec3> = dp.meshes().flat_map(|m| m.shape.pos.view().iter().copied().collect::<Vec<_>>()).collect();
                if let Some(b) = box_of(&pts) {
                    let dx = (b.max[0] - b.min[0]).abs();
                    let dy = (b.max[1] - b.min[1]).abs();
                    if dy < dx {
                        axes = vec![[0.0, 1.0, 0.0], [1.0, 0.0, 0.0]];
                    }
                }
            }
            for axis in axes {
                let mut side_a: Option<(u32, Vec3, Vec3)> = None;
                let mut side_b: Option<(u32, Vec3, Vec3)> = None;
                for dist in [2.0f64, 3.5, 5.0] {
                    if side_a.is_none() {
                        let pa = add_scaled(&center, &axis, dist);
                        let (ra, ua) = non_lift_room_at(&room_meshes, &pa);
                        if ra != 0 {
                            side_a = Some((ra, pa, ua));
                        }
                    }
                    if side_b.is_none() {
                        let pb = add_scaled(&center, &axis, -dist);
                        let (rb, ub) = non_lift_room_at(&room_meshes, &pb);
                        if rb != 0 {
                            side_b = Some((rb, pb, ub));
                        }
                    }
                }
                if let (Some((ra, pa, ua)), Some((rb, pb, _))) = (side_a, side_b) {
                    if ra != rb {
                        from_room = ra;
                        to_room = rb;
                        p0 = pa;
                        p1 = pb;
                        up0 = ua;
                        break;
                    }
                }
            }
        }
        let lift_id = door.lift.map_or(0, |id| u32::from(id.0));
        let stop_index = door
            .lift
            .and_then(|lid| run.own.ship.lifts.iter().find(|l| l.id == lid))
            .and_then(|l| l.stops.iter().position(|s| s.door == Some(*door_id)))
            .unwrap_or(0) as u32;
        let access = if door.decor {
            4
        } else if door.lift.is_some() {
            3
        } else if door.hull {
            2
        } else if door.manual {
            1
        } else {
            0
        };
        edges.push(WalkEdge {
            edge_id: next_edge_id,
            edge_kind: edge_kind::DOOR,
            from_room,
            to_room,
            part_id: u32::from(door_id.0),
            p0: f32_3(p0),
            p1: f32_3(p1),
            access,
            open: u32::from(door.is_open()),
            locked: u32::from(door.is_locked()),
            lift_id,
            stop_index,
            stop_name: door.stop.to_string(),
            gravity_up: f32_3(up0),
        });
        next_edge_id += 1;
    }

    for lift in &run.own.ship.lifts {
        let lift_part = design.parts.held(lift.id);
        let lift_base_up = lift_part.and_then(|p| lift_body(p)).map_or([0.0, 0.0, 1.0], |b| {
            let l = length(&b.up);
            if l.is_finite() && l > 1e-6 { unit_div(&b.up) } else { [0.0, 0.0, 1.0] }
        });
        let base_mesh = lift_part.and_then(|p| state_mesh(p, LIFT_ROOM_VOID).or_else(|| state_mesh(p, LIFT_CAR)));
        let (base_center, base_floor) = if let Some(m) = base_mesh {
            let bounds = face_list_data(m).bounds();
            let bc = mid(&bounds.min, &bounds.max);
            let mut min_h = f64::INFINITY;
            for v in m.shape.pos.view().iter() {
                let h = dot(v, &lift_base_up);
                if h.is_finite() && h < min_h {
                    min_h = h;
                }
            }
            let bf = if min_h.is_finite() {
                add_scaled(&bc, &lift_base_up, min_h - dot(&bc, &lift_base_up))
            } else {
                bc
            };
            (bc, bf)
        } else {
            ([0.0; 3], [0.0; 3])
        };
        let lift_id = u32::from(lift.id.0);
        for (stop_idx, stop) in lift.stops.iter().enumerate() {
            let stop_up = rotate_up(&stop.place, lift_base_up);
            let car_center = apply_point(&stop.place, &base_center);
            let car_floor = apply_point(&stop.place, &base_floor);
            let mut vestibule_pt = car_floor;
            let mut part_id = lift_id;
            let mut to_room = 0u32;
            let mut door_locked = 0u32;

            if let Some(door_id) = stop.door {
                part_id = u32::from(door_id.0);
                if let Some(door) = run.own.ship.states.doors.get(&door_id) {
                    door_locked = u32::from(door.is_locked());
                    let door_mid = mid(&door.switches[0], &door.switches[1]);
                    vestibule_pt = door_mid;

                    let mut found: Option<(Vec3, u32, Vec3)> = None;
                    for sw in &door.switches {
                        let (r, up) = non_lift_room_at(&room_meshes, sw);
                        if r != 0 {
                            found = Some((*sw, r, up));
                            break;
                        }
                    }
                    if found.is_none() {
                        let raw = sub(&door_mid, &car_center);
                        let proj = add_scaled(&raw, &stop_up, -dot(&raw, &stop_up));
                        let plen = length(&proj);
                        if plen.is_finite() && plen > 1e-4 {
                            let out_dir = [proj[0] / plen, proj[1] / plen, proj[2] / plen];
                            'probe: for d in [1.5f64, 2.5, 3.5, 5.0, 7.0] {
                                let cand = add_scaled(&door_mid, &out_dir, d);
                                let (r, up) = non_lift_room_at(&room_meshes, &cand);
                                if r != 0 {
                                    found = Some((cand, r, up));
                                    break 'probe;
                                }
                                let cand_dn = add_scaled(&cand, &stop_up, -1.5);
                                let (rd, upd) = non_lift_room_at(&room_meshes, &cand_dn);
                                if rd != 0 {
                                    found = Some((cand_dn, rd, upd));
                                    break 'probe;
                                }
                            }
                            if found.is_none() {
                                for d in [2.0f64, 3.5, 5.0] {
                                    let cand = add_scaled(&door_mid, &out_dir, -d);
                                    let (r, up) = non_lift_room_at(&room_meshes, &cand);
                                    if r != 0 {
                                        found = Some((cand, r, up));
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    if found.is_none() {
                        let mut best_d = 8.0f64;
                        for seg in &walk_path_ends {
                            for ep in seg {
                                let dist = length(&sub(ep, &door_mid));
                                if dist < best_d {
                                    let (r, up) = non_lift_room_at(&room_meshes, ep);
                                    if r != 0 {
                                        best_d = dist;
                                        found = Some((*ep, r, up));
                                    }
                                }
                            }
                        }
                    }
                    if let Some((mut vpt, r, r_up)) = found {
                        let probe = add_scaled(&vpt, &r_up, 2.0);
                        let mut snapped = false;
                        if let Ok(Some(fl)) = run.own.asks.floor(&run.own.ship.states, &probe, &r_up) {
                            let floor_h = dot(&probe, &r_up) - fl.height;
                            if fl.height.is_finite()
                                && dot(&fl.normal, &r_up).abs() > 0.65
                                && (floor_h - dot(&vpt, &r_up)).abs() <= 10.0
                            {
                                vpt = add_scaled(&vpt, &r_up, floor_h - dot(&vpt, &r_up));
                                snapped = true;
                            }
                        }
                        if !snapped {
                            if let Some(rmesh) = room_mesh_by_id(&room_meshes, r) {
                                let target_h = dot(&car_floor, &r_up);
                                let lowered = add_scaled(&vpt, &r_up, target_h - dot(&vpt, &r_up));
                                if is_inside_stored_faces(rmesh, &add_scaled(&lowered, &r_up, 0.25)) {
                                    vpt = lowered;
                                }
                            }
                        }
                        vestibule_pt = vpt;
                        to_room = r;
                    }
                }
            }
            edges.push(WalkEdge {
                edge_id: next_edge_id,
                edge_kind: edge_kind::LIFT_STOP,
                from_room: lift_id,
                to_room,
                part_id,
                p0: f32_3(car_floor),
                p1: f32_3(vestibule_pt),
                access: 3,
                open: 1,
                locked: door_locked,
                lift_id,
                stop_index: stop_idx as u32,
                stop_name: stop.name.to_string(),
                gravity_up: f32_3(stop_up),
            });
            next_edge_id += 1;
        }
    }

    for p in live(design).filter(|p| matches!(p.ty, PATH_LADDER | PATH_WALK)) {
        let Ok(Some([p0, p1])) = path_segment_ends(p) else { continue };
        let (from_room, up) = room_at_point(&room_meshes, &p0);
        let (to_room, _) = room_at_point(&room_meshes, &p1);
        let kind = if p.ty == PATH_LADDER {
            edge_kind::LADDER
        } else {
            let dz = dot(&sub(&p1, &p0), &up).abs();
            if dz > 0.5 { edge_kind::STAIR } else { edge_kind::WALK_PATH }
        };
        edges.push(WalkEdge {
            edge_id: next_edge_id,
            edge_kind: kind,
            from_room,
            to_room,
            part_id: u32::from(p.id.0),
            p0: f32_3(p0),
            p1: f32_3(p1),
            access: 0,
            open: 1,
            locked: 0,
            lift_id: 0,
            stop_index: 0,
            stop_name: String::new(),
            gravity_up: f32_3(up),
        });
        next_edge_id += 1;
    }

    // 4. Walk spots: berths, stations, game tables, citizen/troop/livestock posts, designer station, parking spots & vehicle bays.
    let mut spots = Vec::new();
    let mut next_spot_id = 1u32;
    let player_seat = run.seat.as_ref().map(|s| s.station);

    for p in live(design) {
        let kind = match p.ty {
            BERTH_CAPT | BERTH_CREW | BERTH_OFFICER | BERTH_PASSENGER | BERTH_TROOP => spot_kind::BERTH,
            STATION_COMMAND..=CONSOLE_TRANSPORTER | TURRET => spot_kind::STATION,
            GAME_TABLE => spot_kind::GAME_TABLE,
            CITIZEN_POST => spot_kind::CITIZEN_POST,
            TROOP_POST => spot_kind::TROOP_POST,
            LIVESTOCK_POST => spot_kind::LIVESTOCK_POST,
            STATION_DESIGNER => spot_kind::STATION_DESIGNER,
            SPACECRAFT_PARKING_SPOT => spot_kind::SPACECRAFT_PARKING_SPOT,
            GROUND_VEHICLE_PARKING_SPOT | SPACE_VEHICLE_PARKING_SPOT | WATER_VEHICLE_PARKING_SPOT | ROCKET_PARKING_SPOT => {
                spot_kind::VEHICLE_BAY
            }
            _ => continue,
        };
        let station = run.own.crew.places.station(p.id);
        let pos = station
            .map(|s| [s.at[3], s.at[7], s.at[11]])
            .or_else(|| operator_loc(p).ok().flatten())
            .or_else(|| part_center(p))
            .unwrap_or([0.0; 3]);
        let facing = station
            .map(|s| {
                let v = [s.at[1], s.at[5], s.at[9]];
                let l = length(&v);
                if l.is_finite() && l > 1e-6 { unit_div(&v) } else { [0.0, 0.0, 1.0] }
            })
            .unwrap_or([0.0, 1.0, 0.0]);
        let (room_id, gravity_up) = room_at_point(&room_meshes, &pos);
        let occupied = player_seat == Some(p.id)
            || run.own.crew.people.iter().any(|c| c.wants.seat == Some(p.id) || c.berth == p.id);
        let posture = match kind {
            spot_kind::GAME_TABLE => 1,
            spot_kind::STATION => station.map_or(0, |s| u32::from(matches!(s.pose, super::body::Pose::StationSit | super::body::Pose::TurretSit))),
            _ => 0,
        };
        let berth_type = if kind == spot_kind::BERTH { u32::from(p.ty) } else { 0 };
        spots.push(WalkSpot {
            spot_id: next_spot_id,
            spot_kind: kind,
            room_id,
            part_id: u32::from(p.id.0),
            pos: f32_3(pos),
            facing: f32_3(facing),
            posture,
            occupied: u32::from(occupied),
            gravity_up: f32_3(gravity_up),
            berth_type,
            flags: 0,
        });
        next_spot_id += 1;
    }

    // Collect collisionless interior `MESH` props (excluding hidden parts and `#osm1-` mod markers)
    // so NPC walk grids carve around decorative furniture, consoles, pillars, and crates.
    let mut prop_obstacles: Vec<PropObstacle> = Vec::new();
    for p in live(design).filter(|p| p.ty == MESH && (p.header.bits & BIT_HIDE) == 0) {
        let gname = name_of(p).to_string();
        if gname.starts_with("#osm1-") || gname.contains("#osm1-x-immersive-npcs-") {
            continue;
        }
        let mut tris: Vec<[Vec3; 3]> = Vec::new();
        let mut pmin = [f64::INFINITY; 3];
        let mut pmax = [f64::NEG_INFINITY; 3];
        for m in p.meshes() {
            for [a, b, c] in m.shape.pos.view().tris() {
                if tris.len() >= 2048 {
                    break;
                }
                for v in [a, b, c] {
                    for k in 0..3 {
                        if v[k] < pmin[k] { pmin[k] = v[k]; }
                        if v[k] > pmax[k] { pmax[k] = v[k]; }
                    }
                }
                tris.push([*a, *b, *c]);
            }
        }
        if tris.is_empty() || !pmin[0].is_finite() {
            continue;
        }
        let dx = (pmax[0] - pmin[0]).abs();
        let dy = (pmax[1] - pmin[1]).abs();
        let dz = (pmax[2] - pmin[2]).abs();
        // Skip tiny decorative details smaller than 0.4 ft in every dimension;
        // flat rugs and high ceilings are filtered per-room along the room's gravity up axis.
        if dx.max(dy).max(dz) < 0.4 {
            continue;
        }
        prop_obstacles.push(PropObstacle {
            min: pmin,
            max: pmax,
            tris,
            footprint_area: dx * dy,
            max_span: dx.max(dy),
        });
    }

    let mut room_grids = Vec::new();
    for room in &rooms {
        if room.room_type == u32::from(LIFT) {
            continue;
        }
        let rmin = [f64::from(room.bbox_min[0]), f64::from(room.bbox_min[1]), f64::from(room.bbox_min[2])];
        let rmax = [f64::from(room.bbox_max[0]), f64::from(room.bbox_max[1]), f64::from(room.bbox_max[2])];
        let room_props: Vec<&PropObstacle> = prop_obstacles
            .iter()
            .filter(|pr| aabb_overlaps(&pr.min, &pr.max, &rmin, &rmax))
            .collect();
        let grid = bake_room_grid(run, room, &spots, &edges, &room_props)
            .or_else(|| if !room_props.is_empty() { bake_room_grid(run, room, &spots, &edges, &[]) } else { None });
        if let Some(grid) = grid {
            room_grids.push(grid);
        }
    }

    let server_actors = mod_server_actors(run);

    ModWalkSnapshot {
        ship_structure,
        rooms,
        edges,
        spots,
        floors,
        floor_verts: floor_verts.into(),
        barriers,
        barrier_verts: barrier_verts.into(),
        room_grids,
        server_actors,
    }
}

/// Build the current `OsmServerActor` list from `run.own.crew.people`.
pub fn mod_server_actors(run: &Run) -> Vec<ModServerActor> {
    run.own
        .crew
        .people
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let aboard = p.body.parent == In::Ship;
            let at = p.body.at;
            let npc_role = match p.role {
                Role::Officer => 1,
                Role::Crew => 2,
                Role::Troop => 3,
                Role::Passenger => 4,
            };
            ModServerActor {
                atom_id: (i + 1) as u32,
                parent_kind: if aboard { OSM_FRAME_SHIP } else { OSM_FRAME_WORLD },
                parent_handle: u32::from(aboard),
                pos: [at[3] as f32, at[7] as f32, at[11] as f32],
                yaw: atan2(at[4], at[0]) as f32,
                speed: length(&p.body.velocity) as f32,
                npc_role,
                station_id: p.wants.seat.map_or(0, |id| u32::from(id.0)),
                posture: p.body.pose as u32,
                species_key: "human".to_owned(),
                chroma: 0,
                flags: OSM_SA_IS_ALIVE,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::new_part::{new_part, PartGeometry};
    use crate::build::rooms::{add_room, RoomOptions, RoomSpec};
    use crate::format::build::box_faces;
    use crate::format::design::{Design, DesignType};
    use crate::format::new_design::new_design;
    use crate::format::part_types::{CITIZEN_POST, GAME_TABLE, SPACECRAFT_PARKING_SPOT, TROOP_POST};
    use crate::format::parts::PartId;
    use crate::format::props::{decode_props, with_props, DesignProps, ScTail};
    use crate::given::TypeOrName;
    use crate::model::commands::add_part;
    use crate::preview::camera::View;
    use crate::preview::character::Character;
    use crate::preview::outside::Setting;
    use crate::preview::run::{Choices, Entry};
    use crate::preview::wish::KeySet;
    use std::sync::Arc;

    fn add_ty(d: &Arc<Design>, ty: &str, geom: PartGeometry) -> (Arc<Design>, PartId) {
        let p = new_part(d, &TypeOrName::Name(ty.into()), &geom, None, &Default::default()).unwrap();
        (add_part(d, &p).unwrap().0, p.id)
    }

    fn station_fixture() -> Arc<Design> {
        let d = new_design(DesignType::Spacecraft, None).unwrap();
        let (d, _) = add_ty(&d, "Hull", PartGeometry::Faces { faces: box_faces(&[-4.0, -4.0, -4.0], &[84.0, 54.0, 20.0]) });
        let opts = RoomOptions { name: Some("Concourse".into()), gravity: Some("Artificial".into()), ..RoomOptions::default() };
        let mut d = add_room(&d, Ok(&RoomSpec::Box { min: [0.0, 0.0, 0.0], max: [80.0, 50.0, 14.0] }), &opts).unwrap().design;
        let facing = |x: f64, y: f64| PartGeometry::AtFacing { at: [x, y, 2.0], facing: [0.0, 1.0, 0.0], size: None, up: None };

        d = add_ty(&d, "StationCommand", facing(10.0, 10.0)).0;
        d = add_ty(&d, "BerthOfficer", facing(20.0, 10.0)).0;
        d = add_ty(&d, "BerthCrew", facing(30.0, 10.0)).0;
        d = add_ty(&d, "GameTable", facing(40.0, 10.0)).0;
        d = add_ty(&d, "CitizenPost", facing(50.0, 10.0)).0;
        d = add_ty(&d, "TroopPost", facing(60.0, 10.0)).0;
        d = add_ty(&d, "SpacecraftParkingSpot", PartGeometry::AtFacing { at: [40.0, 35.0, 2.0], facing: [1.0, 0.0, 0.0], size: None, up: None }).0;
        d = add_ty(&d, "Barrier", PartGeometry::Faces { faces: box_faces(&[15.0, 20.0, 0.0], &[25.0, 21.0, 8.0]) }).0;
        d = add_ty(&d, "Ladder", PartGeometry::FromTo { from: [5.0, 5.0, 0.0], to: [5.0, 5.0, 12.0], facing: Some([1.0, 0.0, 0.0]) }).0;
        d = add_ty(&d, "WalkPath", PartGeometry::FromTo { from: [5.0, 25.0, 0.0], to: [15.0, 25.0, 4.0], facing: None }).0;

        let Some(DesignProps::Spacecraft(pre, tail)) = decode_props(&d.head).unwrap() else { panic!("expected spacecraft") };
        let tail = ScTail { structure: 4, power_plant: 300, capacitor: 200, ..tail };
        with_props(&d, &DesignProps::Spacecraft(pre, tail)).unwrap()
    }

    fn start_run(d: &Arc<Design>) -> Run {
        let choices = Choices {
            setting: Setting::Space,
            power_on: true,
            view: View::First,
            views: Default::default(),
            body: Character::DEFAULT_HUMAN,
            keys: KeySet::Classic,
            starlight: None,
        };
        Run::enter(d, choices, &Entry { eye: [10.0, 10.0, 6.0], toward: [0.0, 1.0, 0.0], looked_at: None, aboard: true }).unwrap().0
    }

    #[test]
    fn static_walk_snapshot_exports_station_rooms_floors_edges_spots_and_crew() {
        let mut run = start_run(&station_fixture());
        let ship = crate::preview::mod_ship::mod_ship(&mut run).unwrap();
        assert_eq!(ship.ship_structure, 4, "SC_Station must report ship_structure == 4");
        assert_ne!(ship.has & crate::preview::mod_ship::has::CREW_META, 0);
        assert_ne!(ship.ship_flags & crate::preview::mod_ship::ship_flags::IS_STATION, 0);
        assert_ne!(ship.ship_flags & crate::preview::mod_ship::ship_flags::DIRECTLY_ABOARD, 0);
        assert_eq!(ship.park_spacecraft, 1);
        assert_eq!(ship.crew_capacity, 2);
        assert!((0.0..=1.0).contains(&ship.structure), "float structure stays distinct from ship_structure");

        let snap = mod_walk(&run);
        assert_eq!(snap.ship_structure, 4, "SC_Station must report ship_structure == 4");

        assert!(!snap.rooms.is_empty());
        let room = snap.rooms.iter().find(|r| r.name == "Concourse").expect("Concourse room");
        assert_eq!(room.gravity_type, 1);
        assert!((room.gravity_up[2] - 1.0).abs() < 1e-4);

        assert!(!snap.floors.is_empty(), "expected floor polygons");
        assert!(!snap.floor_verts.is_empty());
        assert!(!snap.barriers.is_empty(), "expected barriers");
        assert!(!snap.barrier_verts.is_empty());
        let grid = snap.room_grids.iter().find(|g| g.room_id == room.room_id).expect("Concourse room grid");
        let mut saw_walkable = false;
        let mut saw_barrier_blocked = false;
        for gy in 0..grid.height as usize {
            for gx in 0..grid.width as usize {
                let u = f64::from(grid.origin_u) + (gx as f64 + 0.5) * f64::from(grid.cell_size);
                let v = f64::from(grid.origin_v) + (gy as f64 + 0.5) * f64::from(grid.cell_size);
                let px = f64::from(grid.right[0]) * u + f64::from(grid.forward[0]) * v;
                let py = f64::from(grid.right[1]) * u + f64::from(grid.forward[1]) * v;
                let cell = grid.walkable[gy * grid.width as usize + gx];
                if cell != 0 {
                    saw_walkable = true;
                }
                if px > 15.5 && px < 24.5 && py > 19.5 && py < 21.5 {
                    assert_eq!(cell, 0, "cell inside barrier at ({px}, {py}) must be blocked");
                    saw_barrier_blocked = true;
                }
            }
        }
        assert!(saw_walkable, "expected walkable cells in Concourse grid");
        assert!(saw_barrier_blocked, "expected barrier cell assertion to run");

        assert!(snap.edges.iter().any(|e| e.edge_kind == edge_kind::LADDER), "expected ladder edge");
        assert!(snap.edges.iter().any(|e| e.edge_kind == edge_kind::STAIR), "expected stair walk edge");

        let has_kind = |k: u32| snap.spots.iter().any(|s| s.spot_kind == k);
        assert!(has_kind(spot_kind::BERTH), "expected berth spot");
        assert!(has_kind(spot_kind::STATION), "expected station spot");
        assert!(has_kind(spot_kind::GAME_TABLE), "expected GAME_TABLE spot ({GAME_TABLE})");
        assert!(has_kind(spot_kind::CITIZEN_POST), "expected CITIZEN_POST spot ({CITIZEN_POST})");
        assert!(has_kind(spot_kind::TROOP_POST), "expected TROOP_POST spot ({TROOP_POST})");
        assert!(has_kind(spot_kind::SPACECRAFT_PARKING_SPOT), "expected SPACECRAFT_PARKING_SPOT spot ({SPACECRAFT_PARKING_SPOT})");

        assert_eq!(snap.server_actors.len(), run.own.crew.people.len());
        assert!(snap.server_actors.len() >= 2, "expected officer + crew from berths");
        assert!(snap.server_actors.iter().all(|a| a.flags & OSM_SA_IS_ALIVE != 0 && a.parent_kind == OSM_FRAME_SHIP && a.species_key == "human"));
        assert_eq!(mod_server_actors(&run), snap.server_actors);
    }

    #[test]
    fn non_convex_terraced_room_preserves_upward_floor_normals_above_bbox_center() {
        use crate::mesh::MeshBuilder;

        // Closed L-shaped terraced room void extruded along y in [0, 20]:
        //   main bay: x in [0, 20], z in [-4, 20]
        //   upper terrace: x in [20, 40], z in [10, 20]
        // BBox center is at z = 8 < terrace floor z = 10, so a bbox-center normal flip
        // would invert the terrace floor downward and drop it.
        let profile = [
            [0.0, -4.0],
            [20.0, -4.0],
            [20.0, 10.0],
            [40.0, 10.0],
            [40.0, 20.0],
            [0.0, 20.0],
        ];
        let push_quad = |b: &mut MeshBuilder, q: [Vec3; 4]| {
            let n = cross(&sub(&q[1], &q[0]), &sub(&q[2], &q[0]));
            let nl = length(&n);
            let n = if nl > 1e-9 { [n[0] / nl, n[1] / nl, n[2] / nl] } else { [0.0, 0.0, 1.0] };
            const UVS: [[f64; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
            for i in [0, 1, 2, 2, 3, 0] {
                b.corner(q[i], n, UVS[i], &[0]);
            }
            b.face(2, &[0], &[], None);
        };
        let mut b = MeshBuilder::new(20, 10);
        let n = profile.len();
        for i in 0..n {
            let [x0, z0] = profile[i];
            let [x1, z1] = profile[(i + 1) % n];
            push_quad(&mut b, [[x0, 0.0, z0], [x1, 0.0, z1], [x1, 20.0, z1], [x0, 20.0, z0]]);
        }
        // End caps (y = 0 and y = 20) decomposed into two quads each: [0,20]x[-4,20] and [20,40]x[10,20].
        for (y, rev) in [(0.0, false), (20.0, true)] {
            for [x0, z0, x1, z1] in [[0.0, -4.0, 20.0, 20.0], [20.0, 10.0, 40.0, 20.0]] {
                let mut q = [[x0, y, z0], [x1, y, z0], [x1, y, z1], [x0, y, z1]];
                if rev {
                    q.reverse();
                }
                push_quad(&mut b, q);
            }
        }
        let mesh = b.finish(None);
        let d = new_design(DesignType::Spacecraft, None).unwrap();
        let (d, _) = add_ty(&d, "Hull", PartGeometry::Faces { faces: box_faces(&[-4.0, -4.0, -8.0], &[44.0, 24.0, 24.0]) });
        let (d, _) = add_ty(&d, "RoomVoid", PartGeometry::Faces { faces: mesh });
        let Some(DesignProps::Spacecraft(pre, tail)) = decode_props(&d.head).unwrap() else { panic!("expected spacecraft") };
        let d = with_props(&d, &DesignProps::Spacecraft(pre, ScTail { structure: 2, power_plant: 300, capacitor: 200, ..tail })).unwrap();

        let run = start_run(&d);
        let snap = mod_walk(&run);
        let terrace_floor = snap.floors.iter().find(|f| (f.min[2] - 10.0).abs() < 0.1 && (f.max[2] - 10.0).abs() < 0.1 && f.max[0] > 30.0);
        let terrace_floor = terrace_floor.expect("upper terrace floor at z=10 above bbox center z=8 must be kept");
        assert!(terrace_floor.normal[2] > 0.99, "expected upward normal on terrace floor, got {:?}", terrace_floor.normal);
        assert!(snap.floors.iter().any(|f| (f.min[2] + 4.0).abs() < 0.1 && f.normal[2] > 0.99), "expected lower floor at z=-4");
    }

    #[test]
    fn non_collinear_lift_stops_resolve_vestibule_rooms_and_stop_gravity() {
        use crate::build::lifts::{add_lift, LiftSpec, LiftStopPlace, LiftStopSpec};
        use crate::model::build::{make_door, DoorOptions};
        use crate::model::commands::free_part_id;

        let d = new_design(DesignType::Spacecraft, None).unwrap();
        let (d, _) = add_ty(&d, "Hull", PartGeometry::Faces { faces: box_faces(&[-10.0, -10.0, -10.0], &[170.0, 80.0, 120.0]) });
        let opts_a = RoomOptions { name: Some("Bridge".into()), gravity: Some("Artificial".into()), ..RoomOptions::default() };
        let d = add_room(&d, Ok(&RoomSpec::Box { min: [14.0, 0.0, 100.0], max: [40.0, 20.0, 112.0] }), &opts_a).unwrap().design;
        let opts_b = RoomOptions { name: Some("Cupola".into()), gravity: Some("Artificial".into()), ..RoomOptions::default() };
        let d = add_room(&d, Ok(&RoomSpec::Box { min: [124.0, 30.0, 12.0], max: [160.0, 70.0, 24.0] }), &opts_b).unwrap().design;

        // Add lift car/void modeled at [-4,-4,0]..[4,4,9] with two non-collinear teleport stops:
        // Stop A ("Bridge") offset to (10,10,100), +Z up.
        // Stop B ("Cupola") rotated 180 deg around X and translated to (120,50,24), -Z up!
        let car_mesh = box_faces(&[-4.0, -4.0, 0.0], &[4.0, 4.0, 9.0]);
        let lift_spec = LiftSpec {
            car: car_mesh.clone(),
            room_void: car_mesh,
            stops: vec![
                LiftStopSpec { name: "Bridge".into(), place: LiftStopPlace::Offset([10.0, 10.0, 100.0]) },
                LiftStopSpec {
                    name: "Cupola".into(),
                    place: LiftStopPlace::Matrix([
                        1.0, 0.0, 0.0, 0.0,
                        0.0, -1.0, 0.0, 0.0,
                        0.0, 0.0, -1.0, 0.0,
                        120.0, 50.0, 24.0, 1.0,
                    ]),
                },
            ],
        };
        let d = add_lift(&d, &lift_spec, Some("Turbo Lift")).unwrap().0;

        // Add lift doors right on the shared walls (switches inside the wall plane, testing outward room probing!).
        let door_a = make_door(
            free_part_id(&d),
            &box_faces(&[13.8, 8.0, 100.0], &[14.2, 12.0, 107.0]),
            &DoorOptions {
                group: Some("Bridge Lift Door".into()),
                switch1: Some([14.0, 10.0, 104.0]),
                switch2: Some([14.0, 10.0, 104.0]),
                access: Some(2.0),
                stop: Some("Bridge".into()),
                door_bits: None,
            },
        ).unwrap();
        let d = add_part(&d, &door_a).unwrap().0;
        let door_b = make_door(
            free_part_id(&d),
            &box_faces(&[123.8, 48.0, 17.0], &[124.2, 52.0, 24.0]),
            &DoorOptions {
                group: Some("Cupola Lift Door".into()),
                switch1: Some([124.0, 50.0, 20.0]),
                switch2: Some([124.0, 50.0, 20.0]),
                access: Some(2.0),
                stop: Some("Cupola".into()),
                door_bits: None,
            },
        ).unwrap();
        let d = add_part(&d, &door_b).unwrap().0;

        let Some(DesignProps::Spacecraft(pre, tail)) = decode_props(&d.head).unwrap() else { panic!("expected spacecraft") };
        let d = with_props(&d, &DesignProps::Spacecraft(pre, ScTail { structure: 2, power_plant: 300, capacitor: 200, ..tail })).unwrap();

        let run = start_run(&d);
        let snap = mod_walk(&run);
        assert_eq!(edge_kind::WALK_PATH, 0);
        assert_eq!(edge_kind::DOOR, 1);
        assert_eq!(edge_kind::LADDER, 2);
        assert_eq!(edge_kind::LIFT_STOP, 3);
        assert_eq!(edge_kind::AIRLOCK, 4);
        assert_eq!(edge_kind::STAIR, 5);
        assert_eq!(spot_kind::BERTH, 1);
        assert_eq!(spot_kind::STATION, 2);
        assert_eq!(spot_kind::GAME_TABLE, 7);
        assert_eq!(spot_kind::CITIZEN_POST, 8);
        assert_eq!(spot_kind::TROOP_POST, 9);
        assert_eq!(spot_kind::LIVESTOCK_POST, 10);
        assert_eq!(spot_kind::STATION_DESIGNER, 11);
        assert_eq!(spot_kind::SPACECRAFT_PARKING_SPOT, 12);
        assert_eq!(spot_kind::VEHICLE_BAY, 13);

        let lift_edges: Vec<_> = snap.edges.iter().filter(|e| e.edge_kind == edge_kind::LIFT_STOP).collect();
        assert_eq!(lift_edges.len(), 2, "expected 2 LIFT_STOP edges");
        let bridge_stop = lift_edges.iter().find(|e| e.stop_name == "Bridge").expect("Bridge stop");
        let cupola_stop = lift_edges.iter().find(|e| e.stop_name == "Cupola").expect("Cupola stop");
        assert_ne!(bridge_stop.to_room, 0, "Bridge stop must resolve to Bridge room");
        assert_ne!(cupola_stop.to_room, 0, "Cupola stop must resolve to Cupola room");
        assert_ne!(bridge_stop.to_room, cupola_stop.to_room);
        assert!((bridge_stop.p0[0] - 10.0).abs() < 0.2 && (bridge_stop.p0[2] - 100.0).abs() < 0.2, "Bridge p0={:?}", bridge_stop.p0);
        assert!((cupola_stop.p0[0] - 120.0).abs() < 0.2 && (cupola_stop.p0[2] - 24.0).abs() < 0.2, "Cupola p0={:?}", cupola_stop.p0);
        assert!(bridge_stop.gravity_up[2] > 0.99, "Bridge up={:?}", bridge_stop.gravity_up);
        assert!(cupola_stop.gravity_up[2] < -0.99, "Cupola up={:?}", cupola_stop.gravity_up);
    }

    #[test]
    fn steep_sloped_walls_excluded_from_floors_while_walkable_ramps_kept() {
        use crate::mesh::MeshBuilder;

        // Closed room extruded along y in [0, 20]:
        //  - flat floor: (0,0) -> (12,0)           normal (0, 0, +1) -> kept
        //  - ~37 deg ramp: (12,0) -> (20,6)        normal (-0.6, 0, +0.8) -> kept (align 0.80 > 0.65)
        //  - ~63 deg dome wall: (20,6) -> (24,14)  normal (-0.8944, 0, +0.4472) -> rejected (align 0.45 <= 0.65)
        //  - vertical back wall: (24,14) -> (24,20)
        //  - ceiling: (24,20) -> (0,20)
        //  - vertical front wall: (0,20) -> (0,0)
        let profile = [
            [0.0, 0.0],
            [12.0, 0.0],
            [20.0, 6.0],
            [24.0, 14.0],
            [24.0, 20.0],
            [0.0, 20.0],
        ];
        let push_quad = |b: &mut MeshBuilder, q: [Vec3; 4]| {
            let n = cross(&sub(&q[1], &q[0]), &sub(&q[2], &q[0]));
            let nl = length(&n);
            let n = if nl > 1e-9 { [n[0] / nl, n[1] / nl, n[2] / nl] } else { [0.0, 0.0, 1.0] };
            const UVS: [[f64; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
            for i in [0, 1, 2, 2, 3, 0] {
                b.corner(q[i], n, UVS[i], &[0]);
            }
            b.face(2, &[0], &[], None);
        };
        let mut b = MeshBuilder::new(24, 12);
        let n = profile.len();
        for i in 0..n {
            let [x0, z0] = profile[i];
            let [x1, z1] = profile[(i + 1) % n];
            push_quad(&mut b, [[x0, 0.0, z0], [x1, 0.0, z1], [x1, 20.0, z1], [x0, 20.0, z0]]);
        }
        // End caps triangulated as a fan from (0, 20).
        for (y, rev) in [(0.0, false), (20.0, true)] {
            for i in 1..(n - 1) {
                let mut tri = [
                    [profile[0][0], y, profile[0][1]],
                    [profile[i][0], y, profile[i][1]],
                    [profile[i + 1][0], y, profile[i + 1][1]],
                ];
                if rev {
                    tri.reverse();
                }
                let tn = cross(&sub(&tri[1], &tri[0]), &sub(&tri[2], &tri[0]));
                let tnl = length(&tn);
                let tn = if tnl > 1e-9 { [tn[0] / tnl, tn[1] / tnl, tn[2] / tnl] } else { [0.0, 1.0, 0.0] };
                for p in tri {
                    b.corner(p, tn, [0.0, 0.0], &[0]);
                }
                b.face(1, &[0], &[], None);
            }
        }
        let mesh = b.finish(None);
        let d = new_design(DesignType::Spacecraft, None).unwrap();
        let (d, _) = add_ty(&d, "Hull", PartGeometry::Faces { faces: box_faces(&[-4.0, -4.0, -4.0], &[28.0, 24.0, 24.0]) });
        let (d, _) = add_ty(&d, "RoomVoid", PartGeometry::Faces { faces: mesh });
        let Some(DesignProps::Spacecraft(pre, tail)) = decode_props(&d.head).unwrap() else { panic!("expected spacecraft") };
        let d = with_props(&d, &DesignProps::Spacecraft(pre, ScTail { structure: 2, power_plant: 300, capacitor: 200, ..tail })).unwrap();

        let run = start_run(&d);
        let snap = mod_walk(&run);
        assert!(snap.floors.iter().all(|f| f.normal[2] > 0.65), "all exported floor tris must have normal.z > 0.65");
        assert!(snap.floors.iter().any(|f| f.normal[2] > 0.99), "flat floor must be kept");
        assert!(snap.floors.iter().any(|f| f.normal[2] > 0.75 && f.normal[2] < 0.85), "37 deg ramp must be kept");
        assert!(!snap.floors.iter().any(|f| f.max[2] > 6.5), "63 deg sloped wall above z=6 must be excluded");
        if let Some(grid) = snap.room_grids.first() {
            for i in 0..grid.walkable.len() {
                if grid.walkable[i] != 0 {
                    assert!(grid.heights[i] <= 6.5, "walkable grid cell must not climb 63 deg wall (got {})", grid.heights[i]);
                }
            }
        }
    }

    #[test]
    fn collisionless_mesh_props_carve_walk_grid_while_rugs_stay_walkable() {
        let d = new_design(DesignType::Spacecraft, None).unwrap();
        let (d, _) = add_ty(&d, "Hull", PartGeometry::Faces { faces: box_faces(&[-4.0, -4.0, -4.0], &[34.0, 34.0, 16.0]) });
        let opts = RoomOptions { name: Some("Lounge".into()), gravity: Some("Artificial".into()), ..RoomOptions::default() };
        let d = add_room(&d, Ok(&RoomSpec::Box { min: [0.0, 0.0, 0.0], max: [30.0, 30.0, 12.0] }), &opts).unwrap().design;
        // Solid table/console MESH in the center [12..18, 12..18, 0..3.5] (collisionless in stock ShipAsks).
        let (d, _) = add_ty(&d, "Mesh", PartGeometry::Faces { faces: box_faces(&[12.0, 12.0, 0.0], &[18.0, 18.0, 3.5]) });
        // Flat floor rug MESH [4..10, 4..10, 0..0.15] — must remain walkable!
        let (d, _) = add_ty(&d, "Mesh", PartGeometry::Faces { faces: box_faces(&[4.0, 4.0, 0.0], &[10.0, 10.0, 0.15]) });
        let Some(DesignProps::Spacecraft(pre, tail)) = decode_props(&d.head).unwrap() else { panic!("expected spacecraft") };
        let d = with_props(&d, &DesignProps::Spacecraft(pre, ScTail { structure: 2, power_plant: 300, capacitor: 200, ..tail })).unwrap();

        let run = start_run(&d);
        let snap = mod_walk(&run);
        let grid = snap.room_grids.first().expect("Lounge room grid");
        let is_walkable = |wx: f32, wy: f32| -> bool {
            let ix = ((wx - grid.origin_u) / grid.cell_size).floor() as isize;
            let iy = ((wy - grid.origin_v) / grid.cell_size).floor() as isize;
            if ix < 0 || iy < 0 || ix >= grid.width as isize || iy >= grid.height as isize {
                return false;
            }
            grid.walkable[(iy as usize) * (grid.width as usize) + (ix as usize)] != 0
        };
        assert!(!is_walkable(15.0, 15.0), "center of collisionless 3.5 ft tall MESH table must be blocked");
        assert!(is_walkable(7.0, 7.0), "flat 0.15 ft MESH rug must remain walkable");
        assert!(is_walkable(24.0, 24.0), "open floor away from props must remain walkable");
    }
}
