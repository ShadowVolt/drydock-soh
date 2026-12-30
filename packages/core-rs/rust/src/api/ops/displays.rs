// SPDX-License-Identifier: MIT
//! The ops of mods' displays: the tagged faces of a design (interior/display_tags.rs), independent API 1.1
//! tagged parts (preview/mod_tags.rs), lit part mesh extraction (preview/mod_part_mesh.rs), and the running
//! ship as a mod sees it (preview/mod_ship.rs).

use super::preview::in_run_alone;
use super::{ops, On};
use crate::api::plain_out::{plain, plain_names};
use crate::format::parts::PartId;
use crate::interior::display_tags::{tagged, Asks, Kinds, Refused, Tagged};
use crate::ops::Ops;
use crate::preview::mod_part_mesh::{part_mesh, ModPartMesh, PartMaterialRef};
use crate::preview::mod_ship::{mod_hull, mod_ship, ModContact, ModHit, ModShip, ModStation, ModSystem};
use crate::preview::mod_tags::{tagged_parts, ModTaggedPartInfo};
use crate::preview::mod_walk::{mod_server_actors, mod_walk, ModServerActor, ModWalkSnapshot, WalkBarrier, WalkEdge, WalkFloor, WalkRoom, WalkRoomGrid, WalkSpot};
use crate::vec3::Vec3;
use crate::wire::SohError;
use std::sync::Arc;

pub fn register(ops: &mut Ops) {
    ops!(ops,
        "displays.tagged" => tagged_faces,
        "preview.modShip" => ship,
        "preview.modHull" => hull,
        "preview.modWalk" => walk,
        "preview.serverActors" => server_actors,
        "preview.taggedParts" => tagged_part_list,
        "preview.partMesh" => extract_part_mesh,
    );
}

plain_names!(Refused);

pub struct KindIn {
    pub kind: String,
    pub hologram: bool,
}
/// `kinds`: the displays that the mods here have.
pub struct TaggedAsk {
    pub on: On,
    pub kinds: Vec<KindIn>,
}
/// `TaggedFace` of ops.ts. `to_ship`: 16 numbers, row by row; empty, and the sides 0, where it is refused. `version` and what follows are as far as the tag could be read.
pub struct TaggedOut {
    pub part: PartId,
    pub version: u32,
    pub pack: Option<String>,
    pub kind: String,
    pub look: u32,
    pub high: bool,
    pub scale100: u32,
    pub raise_10: u32,
    pub holo: bool,
    pub up: bool,
    pub to_ship: Arc<[f64]>,
    pub width_ft: f64,
    pub height_ft: f64,
    pub level: bool,
    pub refused: Option<Refused>,
}
pub struct TaggedPartsAsk {
    pub on: On,
    pub prefix: String,
}
pub struct TaggedPartOut {
    pub part: PartId,
    pub part_type: u32,
    pub is_room: bool,
    pub min: Vec3,
    pub max: Vec3,
    pub group: String,
}
pub struct PartMeshAsk {
    pub on: On,
    pub part_id: PartId,
}
pub struct PartMaterialRefOut {
    pub tex_index: u8,
    pub color_theme: Option<u8>,
    pub opacity: f64,
    pub emissive: f64,
    pub rgba: [u8; 4],
}
pub struct PartMeshOut {
    pub positions: Arc<[f32]>,
    pub normals: Arc<[f32]>,
    pub uvs: Arc<[f32]>,
    pub indices: Arc<[u32]>,
    pub material_ref: PartMaterialRefOut,
}
pub struct ShipAsk {
    pub run: u32,
}
pub struct ModHitOut {
    pub at: Option<Vec3>,
    pub shield: bool,
    pub severity: f64,
    pub flags: u32,
}
/// `mod_ship::ModShip`; `PreviewModShip` of ops.ts.
pub struct ShipOut {
    pub has: u32,
    pub alert: u32,
    pub on: u32,
    pub fitted: u32,
    pub structure: f64,
    pub worst_system: f64,
    pub fuel: f64,
    pub capacitor: f64,
    pub shields: Vec<f64>,
    pub sensor_range_ft: f64,
    pub speed_fps: f64,
    pub name: String,
    pub design: String,
    pub forward: Vec3,
    pub up: Vec3,
    pub velocity_fps: Vec3,
    pub altitude_ft: f64,
    pub gravity_fps2: f64,
    pub in_atmosphere: bool,
    pub ftl_state: u32,
    pub ftl_charge: f64,
    pub ftl_power_need: f64,
    pub ftl_dest: String,
    pub target_id: u32,
    pub target_range_ft: f64,
    pub target_shield_avg: f64,
    pub target_stance: u32,
    pub bays_total: u32,
    pub bays_ready: u32,
    pub turrets_total: u32,
    pub turrets_ready: u32,
    pub incoming_missiles: u32,
    pub last_hit: Option<ModHitOut>,
    pub systems: Vec<SystemOut>,
    pub stations: Vec<StationOut>,
    pub contacts: Vec<ContactOut>,
    pub source: u32,
    pub aboard: bool,
    pub crew_capacity: u32,
    pub empire_id: u32,
    pub dominant_species: String,
    pub ship_structure: u32,
    pub ship_flags: u32,
    pub trade_range_ft: f64,
    pub park_spacecraft: u32,
    pub repair_secs: f64,
    pub cargo_used: f64,
    pub cargo_cap: f64,
    pub parent_ship: u32,
    pub to_parent: Arc<[f64]>,
}
pub struct WalkRoomOut {
    pub room_id: u32,
    pub name: String,
    pub room_type: u32,
    pub access: u32,
    pub gravity_type: u32,
    pub gravity_up: Vec3,
    pub air: f64,
    pub light_state: u32,
    pub sunlit: u32,
    pub bbox_min: Vec3,
    pub bbox_max: Vec3,
}
pub struct WalkFloorOut {
    pub room_id: u32,
    pub part_id: u32,
    pub kind: u32,
    pub normal: Vec3,
    pub plane_d: f64,
    pub min: Vec3,
    pub max: Vec3,
    pub vert_offset: u32,
    pub vert_count: u32,
}
pub struct WalkBarrierOut {
    pub part_id: u32,
    pub tied_part: u32,
    pub normal: Vec3,
    pub plane_d: f64,
    pub min: Vec3,
    pub max: Vec3,
    pub vert_offset: u32,
    pub vert_count: u32,
}
pub struct WalkEdgeOut {
    pub edge_id: u32,
    pub edge_kind: u32,
    pub from_room: u32,
    pub to_room: u32,
    pub part_id: u32,
    pub p0: Vec3,
    pub p1: Vec3,
    pub access: u32,
    pub open: u32,
    pub locked: u32,
    pub lift_id: u32,
    pub stop_index: u32,
    pub stop_name: String,
    pub gravity_up: Vec3,
}
pub struct WalkSpotOut {
    pub spot_id: u32,
    pub spot_kind: u32,
    pub room_id: u32,
    pub part_id: u32,
    pub pos: Vec3,
    pub facing: Vec3,
    pub posture: u32,
    pub occupied: u32,
    pub gravity_up: Vec3,
    pub berth_type: u32,
    pub flags: u32,
}
pub struct ServerActorOut {
    pub atom_id: u32,
    pub parent_kind: u32,
    pub parent_handle: u32,
    pub pos: Vec3,
    pub yaw: f64,
    pub speed: f64,
    pub npc_role: u32,
    pub station_id: u32,
    pub posture: u32,
    pub species_key: String,
    pub chroma: u32,
    pub flags: u32,
}
pub struct WalkRoomGridOut {
    pub room_id: u32,
    pub right: Vec3,
    pub forward: Vec3,
    pub up: Vec3,
    pub origin_u: f64,
    pub origin_v: f64,
    pub cell_size: f64,
    pub width: u32,
    pub height: u32,
    pub walkable: Vec<u8>,
    pub heights: Arc<[f32]>,
}
pub struct WalkSnapshotOut {
    pub ship_structure: u32,
    pub rooms: Vec<WalkRoomOut>,
    pub edges: Vec<WalkEdgeOut>,
    pub spots: Vec<WalkSpotOut>,
    pub floors: Vec<WalkFloorOut>,
    pub floor_verts: Arc<[f32]>,
    pub barriers: Vec<WalkBarrierOut>,
    pub barrier_verts: Arc<[f32]>,
    pub room_grids: Vec<WalkRoomGridOut>,
    pub server_actors: Vec<ServerActorOut>,
}
/// `at`: None where no part says where it sits.
pub struct SystemOut {
    pub kind: u32,
    pub part: u32,
    pub left: f64,
    pub at: Option<Vec3>,
}
pub struct StationOut {
    pub part: PartId,
    pub kind: u32,
    pub who: u32,
    pub at: Vec3,
}
pub struct ContactOut {
    pub id: u32,
    pub kind: u32,
    pub stance: u32,
    pub flags: u32,
    pub at: Vec3,
    pub name: String,
    pub line: String,
}
plain! {
    KindIn { kind, hologram }
    TaggedAsk { on, kinds }
    TaggedOut { part, version, pack, kind, look, high, scale100, raise_10, holo, up, to_ship, width_ft, height_ft, level, refused }
    TaggedPartsAsk { on, prefix }
    TaggedPartOut { part, part_type, is_room, min, max, group }
    PartMeshAsk { on, part_id }
    PartMaterialRefOut { tex_index, color_theme, opacity, emissive, rgba }
    PartMeshOut { positions, normals, uvs, indices, material_ref }
    ShipAsk { run }
    ModHitOut { at, shield, severity, flags }
    ShipOut {
        has, alert, on, fitted, structure, worst_system, fuel, capacitor, shields,
        sensor_range_ft, speed_fps, name, design,
        forward, up, velocity_fps, altitude_ft, gravity_fps2, in_atmosphere,
        ftl_state, ftl_charge, ftl_power_need, ftl_dest,
        target_id, target_range_ft, target_shield_avg, target_stance,
        bays_total, bays_ready, turrets_total, turrets_ready, incoming_missiles,
        last_hit, systems, stations, contacts, source, aboard,
        crew_capacity, empire_id, dominant_species, ship_structure, ship_flags,
        trade_range_ft, park_spacecraft, repair_secs, cargo_used, cargo_cap, parent_ship, to_parent
    }
    SystemOut { kind, part, left, at }
    StationOut { part, kind, who, at }
    ContactOut { id, kind, stance, flags, at, name, line }
    WalkRoomOut { room_id, name, room_type, access, gravity_type, gravity_up, air, light_state, sunlit, bbox_min, bbox_max }
    WalkFloorOut { room_id, part_id, kind, normal, plane_d, min, max, vert_offset, vert_count }
    WalkBarrierOut { part_id, tied_part, normal, plane_d, min, max, vert_offset, vert_count }
    WalkRoomGridOut { room_id, right, forward, up, origin_u, origin_v, cell_size, width, height, walkable, heights }
    WalkEdgeOut { edge_id, edge_kind, from_room, to_room, part_id, p0, p1, access, open, locked, lift_id, stop_index, stop_name, gravity_up }
    WalkSpotOut { spot_id, spot_kind, room_id, part_id, pos, facing, posture, occupied, gravity_up, berth_type, flags }
    ServerActorOut { atom_id, parent_kind, parent_handle, pos, yaw, speed, npc_role, station_id, posture, species_key, chroma, flags }
    WalkSnapshotOut { ship_structure, rooms, edges, spots, floors, floor_verts, barriers, barrier_verts, room_grids, server_actors }
}

fn tagged_faces(a: TaggedAsk) -> Result<Vec<TaggedOut>, SohError> {
    let kinds: Kinds = a.kinds.into_iter().map(|k| (k.kind, k.hologram)).collect();
    Ok(tagged(a.on.0.design(), &kinds)?.into_iter().map(face_out).collect())
}

fn tagged_part_list(a: TaggedPartsAsk) -> Result<Vec<TaggedPartOut>, SohError> {
    Ok(tagged_parts(a.on.0.design(), &a.prefix)
        .into_iter()
        .map(|ModTaggedPartInfo { part, part_type, is_room, min, max, group }| TaggedPartOut { part, part_type, is_room, min, max, group })
        .collect())
}

fn extract_part_mesh(a: PartMeshAsk) -> Result<Option<PartMeshOut>, SohError> {
    Ok(part_mesh(a.on.0.design(), a.part_id)?.map(|ModPartMesh { positions, normals, uvs, indices, material_ref }| {
        let PartMaterialRef { tex_index, color_theme, opacity, emissive, rgba } = material_ref;
        PartMeshOut {
            positions,
            normals,
            uvs,
            indices,
            material_ref: PartMaterialRefOut {
                tex_index,
                color_theme,
                opacity: f64::from(opacity),
                emissive: f64::from(emissive),
                rgba,
            },
        }
    }))
}

fn face_out(t: Tagged) -> TaggedOut {
    let (tag, refused) = match t.asks {
        Asks::Nothing => (None, None),
        Asks::For(tag) => (Some(tag), None),
        Asks::Refused(why, tag) => (tag, Some(why)),
    };
    let level = t.face.as_ref().is_some_and(|f| f.level);
    let (to_ship, width_ft, height_ft): (Arc<[f64]>, f64, f64) = t.face.map_or_else(|| (Arc::from([]), 0.0, 0.0), |f| (Arc::from(f.to_ship), f.width_ft, f.height_ft));
    let read = tag.as_ref();
    TaggedOut {
        part: t.part,
        version: read.map_or(0, |x| x.version),
        look: read.map_or(0, |x| x.look),
        high: read.is_some_and(|x| x.high),
        scale100: read.map_or(100, |x| x.scale100),
        raise_10: read.map_or(0, |x| x.raise_10),
        holo: read.is_some_and(|x| x.holo),
        up: read.is_some_and(|x| x.up),
        pack: read.and_then(|x| x.pack.clone()),
        kind: tag.map_or_else(String::new, |x| x.kind),
        to_ship,
        width_ft,
        height_ft,
        level,
        refused,
    }
}

fn ship(a: ShipAsk) -> Result<ShipOut, SohError> {
    in_run_alone(a.run, |run| Ok(ship_out(mod_ship(run)?)))
}

fn hull(a: ShipAsk) -> Result<Arc<[f32]>, SohError> {
    in_run_alone(a.run, |run| mod_hull(run))
}

fn walk(a: ShipAsk) -> Result<WalkSnapshotOut, SohError> {
    in_run_alone(a.run, |run| Ok(walk_out(mod_walk(run))))
}

fn server_actors(a: ShipAsk) -> Result<Vec<ServerActorOut>, SohError> {
    in_run_alone(a.run, |run| Ok(mod_server_actors(run).into_iter().map(actor_out).collect()))
}

fn v3(a: [f32; 3]) -> Vec3 {
    [f64::from(a[0]), f64::from(a[1]), f64::from(a[2])]
}

fn actor_out(a: ModServerActor) -> ServerActorOut {
    ServerActorOut {
        atom_id: a.atom_id,
        parent_kind: a.parent_kind,
        parent_handle: a.parent_handle,
        pos: v3(a.pos),
        yaw: f64::from(a.yaw),
        speed: f64::from(a.speed),
        npc_role: a.npc_role,
        station_id: a.station_id,
        posture: a.posture,
        species_key: a.species_key,
        chroma: a.chroma,
        flags: a.flags,
    }
}

fn walk_out(s: ModWalkSnapshot) -> WalkSnapshotOut {
    WalkSnapshotOut {
        ship_structure: s.ship_structure,
        rooms: s
            .rooms
            .into_iter()
            .map(|r: WalkRoom| WalkRoomOut {
                room_id: r.room_id,
                name: r.name,
                room_type: r.room_type,
                access: r.access,
                gravity_type: r.gravity_type,
                gravity_up: v3(r.gravity_up),
                air: f64::from(r.air),
                light_state: r.light_state,
                sunlit: r.sunlit,
                bbox_min: v3(r.bbox_min),
                bbox_max: v3(r.bbox_max),
            })
            .collect(),
        edges: s
            .edges
            .into_iter()
            .map(|e: WalkEdge| WalkEdgeOut {
                edge_id: e.edge_id,
                edge_kind: e.edge_kind,
                from_room: e.from_room,
                to_room: e.to_room,
                part_id: e.part_id,
                p0: v3(e.p0),
                p1: v3(e.p1),
                access: e.access,
                open: e.open,
                locked: e.locked,
                lift_id: e.lift_id,
                stop_index: e.stop_index,
                stop_name: e.stop_name,
                gravity_up: v3(e.gravity_up),
            })
            .collect(),
        spots: s
            .spots
            .into_iter()
            .map(|p: WalkSpot| WalkSpotOut {
                spot_id: p.spot_id,
                spot_kind: p.spot_kind,
                room_id: p.room_id,
                part_id: p.part_id,
                pos: v3(p.pos),
                facing: v3(p.facing),
                posture: p.posture,
                occupied: p.occupied,
                gravity_up: v3(p.gravity_up),
                berth_type: p.berth_type,
                flags: p.flags,
            })
            .collect(),
        floors: s
            .floors
            .into_iter()
            .map(|f: WalkFloor| WalkFloorOut {
                room_id: f.room_id,
                part_id: f.part_id,
                kind: f.kind,
                normal: v3(f.normal),
                plane_d: f64::from(f.plane_d),
                min: v3(f.min),
                max: v3(f.max),
                vert_offset: f.vert_offset,
                vert_count: f.vert_count,
            })
            .collect(),
        floor_verts: s.floor_verts,
        barriers: s
            .barriers
            .into_iter()
            .map(|b: WalkBarrier| WalkBarrierOut {
                part_id: b.part_id,
                tied_part: b.tied_part,
                normal: v3(b.normal),
                plane_d: f64::from(b.plane_d),
                min: v3(b.min),
                max: v3(b.max),
                vert_offset: b.vert_offset,
                vert_count: b.vert_count,
            })
            .collect(),
        barrier_verts: s.barrier_verts,
        room_grids: s
            .room_grids
            .into_iter()
            .map(|g: WalkRoomGrid| WalkRoomGridOut {
                room_id: g.room_id,
                right: v3(g.right),
                forward: v3(g.forward),
                up: v3(g.up),
                origin_u: f64::from(g.origin_u),
                origin_v: f64::from(g.origin_v),
                cell_size: f64::from(g.cell_size),
                width: g.width,
                height: g.height,
                walkable: g.walkable.to_vec(),
                heights: g.heights,
            })
            .collect(),
        server_actors: s.server_actors.into_iter().map(actor_out).collect(),
    }
}

fn hit_out(h: ModHit) -> ModHitOut {
    ModHitOut {
        at: h.at.map(|p| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]),
        shield: h.shield,
        severity: f64::from(h.severity),
        flags: h.flags,
    }
}

fn ship_out(s: ModShip) -> ShipOut {
    ShipOut {
        has: s.has,
        alert: s.alert,
        on: s.on,
        fitted: s.fitted,
        structure: s.structure,
        worst_system: s.worst_system,
        fuel: s.fuel,
        capacitor: s.capacitor,
        shields: s.shields.into(),
        sensor_range_ft: s.sensor_range_ft,
        speed_fps: s.speed_fps,
        name: s.name,
        design: s.design,
        forward: s.forward,
        up: s.up,
        velocity_fps: s.velocity_fps,
        altitude_ft: s.altitude_ft,
        gravity_fps2: s.gravity_fps2,
        in_atmosphere: s.in_atmosphere,
        ftl_state: s.ftl_state,
        ftl_charge: s.ftl_charge,
        ftl_power_need: s.ftl_power_need,
        ftl_dest: s.ftl_dest,
        target_id: s.target_id,
        target_range_ft: s.target_range_ft,
        target_shield_avg: s.target_shield_avg,
        target_stance: s.target_stance,
        bays_total: s.bays_total,
        bays_ready: s.bays_ready,
        turrets_total: s.turrets_total,
        turrets_ready: s.turrets_ready,
        incoming_missiles: s.incoming_missiles,
        last_hit: s.last_hit.map(hit_out),
        systems: s.systems.into_iter().map(|ModSystem { kind, part, left, at }| SystemOut { kind, part: part.map_or(0, |p| p.0.into()), left, at }).collect(),
        stations: s.stations.into_iter().map(|ModStation { part, kind, who, at }| StationOut { part, kind, who, at }).collect(),
        contacts: s.contacts.into_iter().map(|ModContact { id, kind, stance, flags, at, name, line }| ContactOut { id, kind, stance, flags, at, name, line }).collect(),
        source: s.source,
        aboard: s.aboard,
        crew_capacity: s.crew_capacity,
        empire_id: s.empire_id,
        dominant_species: s.dominant_species,
        ship_structure: s.ship_structure,
        ship_flags: s.ship_flags,
        trade_range_ft: s.trade_range_ft,
        park_spacecraft: s.park_spacecraft,
        repair_secs: s.repair_secs,
        cargo_used: s.cargo_used,
        cargo_cap: s.cargo_cap,
        parent_ship: s.parent_ship,
        to_parent: s.to_parent.into(),
    }
}
