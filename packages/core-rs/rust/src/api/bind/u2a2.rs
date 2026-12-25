// SPDX-License-Identifier: MIT
//! Unit 2A-2's bindings (see harness.rs): moves, the ground, a door leaf's frame, walls, path networks and routes, and
//! what a shot can meet.

use super::Bindings;
use super::common::*;
use super::format::{at, each, field, float, int, list, map, word, wrong};
use super::{num, vec3};
use crate::format::design::Design;
use crate::format::parts::{Part, PartId};
use crate::format::view::{num as n, nums, object, or_null, text};
use crate::geometry::ground;
use crate::geometry::leaf_frame;
use crate::geometry::movement::{self as mv, FloorTrace, PathBlock};
use crate::geometry::obstruction::obstruction_model;
use crate::geometry::paths::{self, RouteTrace, RouteTraceStep};
use crate::geometry::sightable;
use crate::geometry::walls::{self, MeshWalls, MeshWallsData, SegmentTriRule, Shell, Skin, SkinData, WallSkin};
use crate::js::json::Map;
use crate::ops::Ops;
use crate::rev::Rev;
use crate::vec3::box_of;
use crate::wire::Value;
use std::sync::Arc;

fn figure(x: f64) -> Res<Value> {
    Ok(Value::Num(x))
}

// ------------------------------------------------------------------ moves

fn block(b: Option<PathBlock>) -> Res<Value> {
    b.map_or(Ok(Value::Null), |b| Ok(object([("at", vec(&b.at)), ("part", part_value(&b.part)?)])))
}
/// What a number of `path_deps` stands for: the original keeps the parts and silhouettes themselves.
fn near_value(d: &Arc<Design>, solids: &[crate::geometry::obstruction::Solid], r: &Rev) -> Res<Value> {
    if let Some(s) = solids.iter().find(|s| s.silhouette.rev == *r) {
        return Ok(silhouette(&s.silhouette));
    }
    part_or_null(d.parts.iter().find(|p| p.rev == *r))
}
fn trace_value(d: &Design, t: &FloorTrace) -> Res<Value> {
    let part = |r: &Rev| part_or_null(d.parts.iter().find(|p| p.rev == *r));
    Ok(object([
        ("h", n(t.h)),
        ("p", vec(&t.p)),
        ("barriers", Value::List(t.barriers.iter().map(part).collect::<Res<_>>()?)),
        ("rooms", Value::List(t.rooms.iter().map(|r| r.as_ref().map_or(Ok(Value::Null), part)).collect::<Res<_>>()?)),
        ("at", vecs(&t.at)),
    ]))
}
fn trace_of(d: &Design, v: &Value) -> Res<FloorTrace> {
    let m = map(v)?;
    let room = |v: &Value| if *v == Value::Null { Ok(None) } else { kept_part(d, v).map(|p| Some(p.rev)) };
    Ok(FloorTrace { h: float(field(m, "h"))?, p: point(field(m, "p"))?, barriers: each(field(m, "barriers"), |v| kept_part(d, v).map(|p| p.rev))?.into(), rooms: each(field(m, "rooms"), room)?, at: points(field(m, "at"))? })
}

// ------------------------------------------------------------------ walls

fn shell(s: &Shell) -> Res<Value> {
    Ok(object([
        ("part", part_value(&s.part)?),
        ("faces", mesh_value(&s.faces)),
        ("tris", each_of(&s.tris, tri_value)),
        ("box", bounds(&s.box_)),
        ("vertices", vecs(&s.vertices)),
        ("centroid", vec(&s.centroid)),
    ]))
}
fn shell_or_null(s: Option<Shell>) -> Res<Value> {
    s.map_or(Ok(Value::Null), |s| shell(&s))
}
/// A shell again from its part and its faces.
fn shell_of(v: &Value) -> Res<Shell> {
    let m = map(v)?;
    let p = super::format::part(field(m, "part")).map(Arc::new)?;
    walls::shell_from(&p, &mesh(field(m, "faces"))?).map_or_else(|| wrong("a shell"), Ok)
}
fn skin(s: &Skin) -> Value {
    object([
        ("tri", Value::F64s(s.tri.as_slice().into())),
        ("node", Value::F64s(s.node.as_slice().into())),
        ("kids", Value::I32s(s.kids.as_slice().into())),
        ("order", Value::I32s(s.order.as_slice().into())),
    ])
}
fn skin_of(v: &Value) -> Res<Skin> {
    let m = map(v)?;
    let f = |k: &str| if let Value::F64s(x) = field(m, k) { Ok(x.to_vec()) } else { wrong("a Float64Array") };
    let i = |k: &str| if let Value::I32s(x) = field(m, k) { Ok(x.to_vec()) } else { wrong("an Int32Array") };
    Ok(SkinData { tri: f("tri")?, node: f("node")?, kids: i("kids")?, order: i("order")? }.into())
}
fn mesh_walls(m: &MeshWalls) -> Res<Value> {
    let part_faces = m.part_faces.iter().map(|k| Ok(object([("part", part_value(&k.part)?), ("faces", mesh_value(&k.faces))]))).collect::<Res<_>>()?;
    let skins = m.skins.iter().map(|k| Ok(object([("part", part_value(&k.part)?), ("skin", skin(&k.skin)), ("facing", n(k.facing))]))).collect::<Res<_>>()?;
    Ok(object([
        ("shell", shell(&m.shell)?),
        ("parts", parts(&m.parts)?),
        ("faces", mesh_value(&m.faces)),
        ("partFaces", Value::List(part_faces)),
        ("share", n(m.share)),
        ("meshShare", n(m.mesh_share)),
        ("skins", Value::List(skins)),
    ]))
}
/// Mesh walls again from what the functions that take them read: the shell, the parts and the skins.
fn mesh_walls_of(v: &Value) -> Res<MeshWalls> {
    let m = map(v)?;
    let parts = each(field(m, "parts"), |p| super::format::part(p).map(Arc::new))?;
    let one = |k: &Value| {
        let k = map(k)?;
        Ok(WallSkin { part: wall(&parts, field(k, "part"))?, skin: skin_of(field(k, "skin"))?, facing: float(field(k, "facing"))? })
    };
    let skins = each(field(m, "skins"), one)?;
    Ok(MeshWallsData { shell: shell_of(field(m, "shell"))?, faces: mesh(field(m, "faces"))?, part_faces: vec![], share: float(field(m, "share"))?, mesh_share: float(field(m, "meshShare"))?, skins, parts }.into())
}
/// The one of these parts that a value is.
fn wall(parts: &[Arc<Part>], v: &Value) -> Res<Arc<Part>> {
    let id = PartId(int(field(map(v)?, "id"))?);
    parts.iter().find(|p| p.id == id).cloned().map_or_else(|| wrong("one of the walls"), Ok)
}
fn segment_hits(s: &Skin, a: &[Value]) -> Res<Value> {
    let mut out = vec![];
    let edges = matches!(at(a, 3), Value::Bool(true));
    walls::skin_segment_hits(s, &vec3(a, 1)?, &vec3(a, 2)?, edges, |t, m| out.push(object([("t", n(t)), ("n", vec(&m))])));
    Ok(Value::List(out))
}

// ------------------------------------------------------------------ paths

fn route_trace(t: &RouteTrace) -> Value {
    let step = |s: &RouteTraceStep| match s {
        RouteTraceStep::Seg { seg } => object([("seg", n(*seg))]),
        RouteTraceStep::Stage { stage } => object([("stage", text(stage.name()))]),
    };
    object([
        ("steps", each_of(&t.steps, step)),
        ("fromInside", or_null(t.from_inside, Value::Bool)),
        ("toInside", or_null(t.to_inside, Value::Bool)),
        ("fromNode", or_null(t.from_node, n)),
        ("toNode", or_null(t.to_node, n)),
        ("failed", or_null(t.failed, |f| text(f.name()))),
    ])
}

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:movement.pathBlocked" => |a| yes(mv::path_blocked(&design(a, 0)?, &vec3(a, 1)?, &vec3(a, 2)?, &state(a, 3)?)?),
        "h:movement.pathBlocker" => |a| block(mv::path_blocker(&design(a, 0)?, &vec3(a, 1)?, &vec3(a, 2)?, &state(a, 3)?)?),
        "h:movement.heightAboveFloor" => |a| figure(mv::height_above_floor(&design(a, 0)?, &vec3(a, 1)?, &state(a, 2)?, maybe(a, 3, point)?.as_ref())?),
        "h:movement.heightOfCeiling" => |a| figure(mv::height_of_ceiling(&design(a, 0)?, &vec3(a, 1)?, &state(a, 2)?, maybe(a, 3, point)?.as_ref())?),
        "h:leaf-frame.leafFrame" => |a| {
            let f = leaf_frame::leaf_frame(&faces(a, 0)?, maybe(a, 1, point)?.as_ref(), maybe(a, 2, point)?.as_ref(), maybe(a, 3, point)?.as_ref())?;
            Ok(object([
                ("center", vec(&f.center)),
                ("n", vec(&f.n)),
                ("t", vec(&f.t)),
                ("up", vec(&f.up)),
                ("width", n(f.width)),
                ("height", n(f.height)),
                ("thick", n(f.thick)),
                ("level", Value::Bool(f.level)),
            ]))
        },
        "h:walls.voidWalls" => |a| {
            let w = walls::void_walls(&design(a, 0)?, PartId(int(at(a, 1))?))?;
            Ok(object([("faces", mesh_value(&w.faces)), ("parts", each_of(&w.parts, |p| n(p.0)))]))
        },
        "h:paths.pathSegmentEnds" => |a| Ok(or_null(paths::path_segment_ends(&part_at(a, 0)?)?, |e| vecs(&e))),
        "h:paths.liftStops" => |a| {
            Ok(each_of(&paths::lift_stops(&design(a, 0)?)?, |s| {
                object([("liftId", n(s.lift_id.0)), ("stop", text(s.stop.clone())), ("linked", Value::Bool(s.linked)), ("reason", or_null(s.reason, |r| text(r.name())))])
            }))
        },
        "h:paths.pathGraph" => |a| {
            let g = paths::path_graph(&design(a, 0)?, &state(a, 1)?)?;
            let places = |l: &[u32]| each_of(l, |s| n(*s));
            let nodes = each_of(&g.nodes, |x| object([("id", n(x.id)), ("at", vec(&x.at)), ("segments", places(&x.segments))]));
            let segments = each_of(&g.segments, |x| {
                let assoc = or_null(x.assoc.as_ref(), |t| object([("partId", n(t.part_id.0)), ("state", n(t.state.0))]));
                object([("partId", n(x.part_id.0)), ("a", n(x.a)), ("b", n(x.b)), ("ladder", Value::Bool(x.ladder)), ("assoc", assoc)])
            });
            Ok(object([("nodes", nodes), ("segments", segments)]))
        },
        "h:paths.closestPathNode" => |a| Ok(or_null(paths::closest_path_node(&design(a, 0)?, &vec3(a, 1)?, maybe(a, 2, state_of)?.as_ref())?, n)),
        "h:paths.insideObstruction" => |a| yes(paths::inside_obstruction(&model(a, 0)?, &vec3(a, 1)?)),
        "h:paths.route" => |a| {
            let mut trace = (a.len() > 4).then(paths::new_route_trace);
            let r = paths::route(&design(a, 0)?, &vec3(a, 1)?, &vec3(a, 2)?, &state(a, 3)?, trace.as_mut())?;
            if let Some(t) = &trace {
                a[4] = route_trace(t);
            }
            Ok(object([("ok", Value::Bool(r.ok)), ("points", vecs(&r.points))]))
        },
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "h:movement.MAX_MOVE_FT" => |_| figure(mv::max_move_ft()),
        "h:movement.hullBox" => |a| Ok(bounds(&mv::hull_box(&design(a, 0)?, &state(a, 1)?)?)),
        "h:movement.pathDeps" => |a| {
            let (d, s) = (design(a, 0)?, state(a, 1)?);
            let x = mv::path_deps(&d, &s, &vec3(a, 2)?, &vec3(a, 3)?)?;
            let m = obstruction_model(&d, &s)?;
            let near = x.near.iter().map(|r| near_value(&d, &m.solids, r)).collect::<Res<_>>()?;
            Ok(object([("hull", bounds(&x.hull)), ("zones", parts(m.build_zones.iter())?), ("near", Value::List(near))]))
        },
        "h:movement.pathBlockerMemo" => |a| {
            let (d, s, p, q) = (design(a, 0)?, state(a, 3)?, vec3(a, 1)?, vec3(a, 2)?);
            // Asked twice, as the second answer is the kept one.
            mv::path_blocker_memo(&d, &p, &q, &s)?;
            block(mv::path_blocker_memo(&d, &p, &q, &s)?)
        },
        "h:movement.pathEverUnobstructed" => |a| yes(mv::path_ever_unobstructed(&design(a, 0)?, &vec3(a, 1)?)?),
        "h:movement.liftGravityUp" => |a| Ok(or_null(mv::lift_gravity_up(&part_at(a, 0)?)?.as_ref(), vec)),
        "h:movement.floorTrace" => |a| {
            let d = design(a, 0)?;
            trace_value(&d, &mv::floor_trace(&d, &vec3(a, 1)?, &state(a, 2)?, maybe(a, 3, point)?.as_ref())?)
        },
        "h:movement.floorTraceHolds" => |a| {
            let d = design(a, 0)?;
            yes(mv::floor_trace_holds(&d, &state(a, 1)?, &trace_of(&d, at(a, 2))?)?)
        },

        "h:ground.lowestHullPoint" => |a| Ok(or_null(ground::lowest_hull_point(&design(a, 0)?, gear_of(word(at(a, 1))?)?), n)),
        "h:ground.landedGround" => |a| Ok(or_null(ground::landed_ground(&design(a, 0)?)?, n)),
        "h:ground.joinsOntoAir" => |a| yes(ground::joins_onto_air(&design(a, 0)?, &state(a, 1)?, &vec3(a, 2)?, &vec3(a, 3)?)?),
        "h:ground.blockFloor" => |a| figure(ground::block_floor(&design(a, 0)?, &state(a, 1)?)?),

        "h:leaf-frame.SAME_FACING_COS" => |_| figure(leaf_frame::same_facing_cos()),
        "h:leaf-frame.pointsOf" => |a| Ok(vecs(&leaf_frame::points_of(&faces(a, 0)?))),
        "h:leaf-frame.extent" => |a| Ok(vec2(&leaf_frame::extent(&points(at(a, 0))?, &vec3(a, 1)?))),

        "h:walls.ON_WALL_FT" => |_| figure(walls::ON_WALL_FT),
        "h:walls.ROOM_MIN_VOLUME_FT3" => |_| figure(walls::ROOM_MIN_VOLUME_FT3),
        "h:walls.ROOM_MIN_THICKNESS_FT" => |_| figure(walls::ROOM_MIN_THICKNESS_FT),
        "h:walls.ROOM_MATCH_MIN" => |_| figure(walls::ROOM_MATCH_MIN),
        "h:walls.WALL_REACH_FT" => |_| figure(walls::WALL_REACH_FT),
        "h:walls.EXACT_BAND" => |_| figure(walls::EXACT_BAND),
        "h:walls.WALL_MIN_SHARE" => |_| figure(walls::WALL_MIN_SHARE),
        "h:walls.ENCLOSED_SHARE" => |_| figure(walls::ENCLOSED_SHARE),
        "h:walls.MESH_MIN_SHARE" => |_| figure(walls::MESH_MIN_SHARE),
        "h:walls.boxOf" => |a| Ok(or_null(box_of(&points(at(a, 0))?).as_ref(), bounds)),
        "h:walls.inBox" => |a| yes(walls::in_box(bounds_of(at(a, 0))?, &vec3(a, 1)?, maybe(a, 2, float)?)),
        "h:walls.boxesMeet" => |a| yes(walls::boxes_meet(bounds_of(at(a, 0))?, bounds_of(at(a, 1))?, maybe(a, 2, float)?)),
        "h:walls.boxVolume" => |a| figure(walls::box_volume(&bounds_of(at(a, 0))?)),
        "h:walls.pointTriDistance" => |a| figure(walls::point_tri_distance(&vec3(a, 0)?, &vec3(a, 1)?, &vec3(a, 2)?, &vec3(a, 3)?)),
        "h:walls.segmentTriHit" => |a| Ok(or_null(walls::segment_tri_hit(&vec3(a, 0)?, &vec3(a, 1)?, &tri(at(a, 2))?, maybe(a, 3, |v| named(v, SegmentTriRule::from_name))?), n)),
        "h:walls.shellFrom" => |a| shell_or_null(walls::shell_from(&part_at(a, 0)?, &faces(a, 1)?)),
        "h:walls.shellOf" => |a| shell_or_null(walls::shell_of(&part_at(a, 0)?)),
        "h:walls.nearShell" => |a| yes(walls::near_shell(&shell_of(at(a, 0))?, &vec3(a, 1)?, num(a, 2)?)),
        "h:walls.shellWinding" => |a| figure(walls::shell_winding(&shell_of(at(a, 0))?, &vec3(a, 1)?)),
        "h:walls.insideShell" => |a| yes(walls::inside_shell(&shell_of(at(a, 0))?, &vec3(a, 1)?, maybe(a, 2, float)?)),
        "h:walls.enclosesVolume" => |a| yes(walls::encloses_volume(&shell_of(at(a, 0))?)),
        "h:walls.matchRoom" => |a| {
            let rooms = list(at(a, 0))?.iter().map(shell_of).collect::<Res<Vec<_>>>()?;
            let found = walls::match_room(&rooms.iter().collect::<Vec<_>>(), &vec3(a, 1)?);
            found.map_or(Ok(Value::Null), |(i, w)| Ok(object([("room", shell(&rooms[i])?), ("w", n(w))])))
        },
        "h:walls.roomShells" => |a| walls::room_shells(&*design(a, 0)?).iter().map(shell).collect::<Res<_>>().map(Value::List),
        "h:walls.skinOfFaces" => |a| Ok(or_null(walls::skin_of_faces(&faces(a, 0)?).as_ref(), skin)),
        "h:walls.buildSkin" => |a| Ok(or_null(walls::build_skin(&faces(a, 0)?).as_ref(), skin)),
        "h:walls.skinBoxDist" => |a| figure(walls::skin_box_dist(&skin_of(at(a, 0))?, int(at(a, 1))?, &vec3(a, 2)?)),
        "h:walls.skinWithin" => |a| yes(walls::skin_within(&skin_of(at(a, 0))?, &vec3(a, 1)?, num(a, 2)?)),
        "h:walls.skinDistance" => |a| figure(walls::skin_distance(&skin_of(at(a, 0))?, &vec3(a, 1)?, maybe(a, 2, float)?.unwrap_or(f64::INFINITY))),
        "h:walls.skinSegmentHits" => |a| segment_hits(&skin_of(at(a, 0))?, a),
        "h:walls.skinWinding" => |a| figure(walls::skin_winding(&skin_of(at(a, 0))?, &vec3(a, 1)?, matches!(at(a, 2), Value::Bool(true)))),
        "h:walls.skinRayHit" => |a| {
            let hit = walls::skin_ray_hit(&skin_of(at(a, 0))?, &vec3(a, 1)?, &vec3(a, 2)?, num(a, 3)?);
            if let (Some((_, facing)), true) = (hit, a.len() > 4) {
                a[4] = nums(&[facing]);
            }
            figure(hit.map_or(f64::INFINITY, |h| h.0))
        },
        "h:walls.meshWalls" => |a| {
            let d = design(a, 0)?;
            // The void is the design's own part.
            let Some(v) = walls::shell_of(&part_like(&d, field(map(at(a, 1))?, "part"))?) else { return wrong("a shell") };
            walls::mesh_walls(&d, &v).map_or(Ok(Value::Null), |m| mesh_walls(&m))
        },
        "h:walls.meshWallDistance" => |a| {
            let m = mesh_walls_of(at(a, 0))?;
            figure(walls::mesh_wall_distance(&m, &vec3(a, 1)?, &wall(&m.parts, at(a, 2))?))
        },
        "h:walls.meshWallCrossing" => |a| {
            let m = mesh_walls_of(at(a, 0))?;
            let hit = walls::mesh_wall_crossing(&m, &vec3(a, 1)?, &vec3(a, 2)?, |_| true);
            hit.map_or(Ok(Value::Null), |h| Ok(object([("part", part_value(&m.skins[h.wall].part)?), ("t", n(h.t)), ("n", vec(&h.n))])))
        },
        "h:walls.inWalledVoid" => |a| yes(walls::in_walled_void(&mesh_walls_of(at(a, 0))?, &vec3(a, 1)?, num(a, 2)?)),
        "h:walls.cornersPastMeshWalls" => |a| {
            let one = |c: &walls::CornersPastMeshWallsResult| Ok(object([("p", vec(&c.p)), ("wall", part_value(&c.wall)?)]));
            walls::corners_past_mesh_walls(&mesh_walls_of(at(a, 0))?).iter().map(one).collect::<Res<_>>().map(Value::List)
        },
        "h:walls.meshWalledVoids" => |a| walls::mesh_walled_voids(&design(a, 0)?).iter().map(mesh_walls).collect::<Res<_>>().map(Value::List),

        "h:paths.newRouteTrace" => |_| Ok(route_trace(&paths::new_route_trace())),
        "h:paths.closestPathNodeInGraph" => |a| {
            let (d, s) = (design(a, 0)?, state(a, 3)?);
            Ok(or_null(paths::closest_path_node_in_graph(&d, &paths::path_graph(&d, &s)?, &vec3(a, 2)?, &s)?, n))
        },
        "h:paths.skippedPaths" => |a| {
            Ok(each_of(&paths::skipped_paths(&design(a, 0)?, &state(a, 1)?)?, |s| {
                object([("partId", n(s.part_id.0)), ("a", n(s.a)), ("b", n(s.b)), ("tiedTo", object([("partId", n(s.tied_to.part_id.0)), ("state", n(s.tied_to.state.0))]))])
            }))
        },

        "h:sightable.STOPS_SHOTS" => |_| {
            // Every type a part can have, by its number.
            let mut all = Map::new();
            for t in (1..=94u8).filter(|t| ![90, 91].contains(t)) {
                all.insert(t.to_string(), text(sightable::stops_shots(t).name()));
            }
            Ok(Value::Obj(all))
        },
        "h:sightable.sightTriangles" => |a| {
            let t = sightable::sight_triangles(&design(a, 0)?, &state(a, 1)?)?;
            Ok(object([("tris", Value::F64s(t.tris.into())), ("owner", Value::I32s(t.owner.into()))]))
        },
    );
}
