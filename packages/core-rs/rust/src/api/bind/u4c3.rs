// SPDX-License-Identifier: MIT
//! Unit 4C-3's bindings (see harness.rs).

use super::Bindings;
use super::u4c2::*;
use crate::build::doorway::{AcrossSide, FoundSide, PathEndInR, Reach, SolidsNearF, WallFrame};
use crate::build::{door_builder as db, door_motion, doors, doorway, lifts, paths, ramp, room_at};
use crate::companion::doors::read_door_record;
use crate::companion::types::{DoorMotion, DoorPreset, DoorSide, Edge};
use crate::format::parts::PartId;
use crate::format::view::{num, nums, object, or_null, text};
use crate::geometry::leaf_frame::{leaf_frame, LeafFrame};
use crate::js::json::Map;
use crate::js::map::JsMap;
use crate::model::args::FromValue;
use crate::ops::Ops;
use crate::vec3::Vec3;
use crate::wire::{SohError, Value};
use std::sync::Arc;

fn point_of(m: &Map, k: &str) -> Res<Vec3> {
    super::format::floats::<3>(field(m, k))
}
fn number_of(m: &Map, k: &str) -> Res<f64> {
    float(field(m, k))
}
fn leaf_of(v: &Value) -> Res<LeafFrame> {
    let m = map(v)?;
    Ok(LeafFrame {
        center: point_of(m, "center")?,
        n: point_of(m, "n")?,
        t: point_of(m, "t")?,
        up: point_of(m, "up")?,
        width: number_of(m, "width")?,
        height: number_of(m, "height")?,
        thick: number_of(m, "thick")?,
        level: *field(m, "level") == Value::Bool(true),
    })
}
fn leaf(f: &LeafFrame) -> Value {
    object([
        ("center", point(&f.center)),
        ("n", point(&f.n)),
        ("t", point(&f.t)),
        ("up", point(&f.up)),
        ("width", num(f.width)),
        ("height", num(f.height)),
        ("thick", num(f.thick)),
        ("level", Value::Bool(f.level)),
    ])
}
fn wall_of(v: &Value) -> Res<WallFrame> {
    let m = map(v)?;
    Ok(WallFrame { o: point_of(m, "o")?, n: point_of(m, "n")?, t: point_of(m, "t")? })
}
fn reach_of(v: &Value) -> Res<Reach> {
    let m = map(v)?;
    Ok(Reach { part: Arc::new(part(field(m, "part"))?), faces: mesh(field(m, "faces"))?, entry: number_of(m, "entry")?, exit: number_of(m, "exit")? })
}
fn reach(r: &Reach) -> Res<Value> {
    Ok(object([("part", crate::format::view::part(&r.part)?), ("faces", faces(&r.faces)), ("entry", num(r.entry)), ("exit", num(r.exit))]))
}
fn found_of(v: &Value) -> Res<Option<FoundSide>> {
    opt(v, |v| {
        let m = map(v)?;
        if let Some(void) = opt(field(m, "void"), |v| int(v).map(PartId))? {
            return Ok(FoundSide::Void { void, entry: number_of(m, "entry")?, exit: number_of(m, "exit")? });
        }
        Ok(FoundSide::Outside { hull: PartId(int(field(m, "hull"))?), skin: number_of(m, "skin")? })
    })
}
fn found(s: &Option<FoundSide>) -> Value {
    or_null(s.as_ref(), |s| match s {
        FoundSide::Void { void, entry, exit } => object([("void", id_value(*void)), ("entry", num(*entry)), ("exit", num(*exit))]),
        FoundSide::Outside { hull, skin } => object([("outside", Value::Bool(true)), ("hull", id_value(*hull)), ("skin", num(*skin))]),
    })
}
fn side_of(v: &Value) -> Res<Option<DoorSide>> {
    match v {
        Value::Str(_) => Ok(Some(DoorSide::Outside)),
        v => opt(v, |v| int(v).map(|id| DoorSide::Part(PartId(id)))),
    }
}
fn names_of(v: &Value) -> Res<db::DoorSideNames> {
    JsMap::from_value(v, "names")
}
fn motion(m: &DoorMotion) -> Value {
    let edge = |e: Edge, up: &'static str, down: &'static str| text(match e { Edge::Left => "left", Edge::Right => "right", Edge::Top => up, Edge::Bottom => down });
    match *m {
        DoorMotion::Slide { direction, distance_ft } => object([("kind", text("slide")), ("direction", edge(direction, "up", "down")), ("distanceFt", num(distance_ft))]),
        DoorMotion::Swing { hinge, angle_deg, opens_to_front } => object([("kind", text("swing")), ("hinge", edge(hinge, "top", "bottom")), ("angleDeg", num(angle_deg)), ("opensTo", text(if opens_to_front { "front" } else { "back" }))]),
        DoorMotion::Split { distance_ft } => object([("kind", text("split")), ("distanceFt", crate::format::view::or_undef(distance_ft, num))]),
    }
}
fn swapped(a: &[Value], f: fn(Option<DoorSide>, Option<DoorSide>, Option<&db::DoorSideNames>) -> String) -> Res<Value> {
    Ok(text(f(side_of(at(a, 0))?, side_of(at(a, 1))?, opt(at(a, 2), names_of)?.as_ref())))
}
fn door_defaults(a: &mut [Value]) -> Res<Value> {
    let d = db::door_defaults(&design(a, 0)?, &companion(a, 1)?, &ids(a, 2)?)?;
    let side = |s: &Option<db::FoundSideSummary>| or_null(s.as_ref(), |s| match s {
        db::FoundSideSummary::VoidRoom { void, room } => object([("void", id_value(*void)), ("room", or_null(*room, id_value))]),
        db::FoundSideSummary::Outside => text("outside"),
    });
    Ok(object([
        ("motion", motion(&d.motion)),
        ("preset", text(if d.preset == DoorPreset::Hatch { "hatch" } else { "interior" })),
        ("access", num(d.access)),
        ("sides", all(&d.sides, side)),
        ("frame", leaf(&d.frame)),
        ("notes", texts(&d.notes)),
    ]))
}
fn motion_states(a: &mut [Value]) -> Res<Value> {
    let m = door_motion::read_motion(at(a, 2)).map_err(SohError::arg)?;
    let l = door_motion::motion_states(&each(at(a, 0), mesh)?, &leaf_of(at(a, 1))?, &m)?;
    Ok(all(&l, |s| object([("state", num(s.state.0)), ("faces", faces(&s.faces))])))
}
fn read_across(a: &mut [Value]) -> Res<Value> {
    let side = |v: &Value| {
        let m = map(v)?;
        Ok(AcrossSide { voids: each(field(m, "voids"), |p| part(p).map(Arc::new))?, s0: number_of(m, "s0")?, dir: number_of(m, "dir")?, reach: opt(field(m, "reach"), float)? })
    };
    match doorway::read_across(&wall_of(at(a, 0))?, number(a, 1)?, number(a, 2)?, number(a, 3)?, &each(at(a, 4), side)?) {
        None => Ok(Value::Null),
        Some(r) => Ok(object([("u", num(r.u)), ("reaches", Value::List(r.reaches.iter().map(reach).collect::<Res<_>>()?))])),
    }
}
fn doorway_helpers(a: &mut [Value]) -> Res<Value> {
    let [Some(one), Some(two)] = [found_of(&list(at(a, 2))?[0])?, found_of(&list(at(a, 2))?[1])?] else { return wrong("two sides") };
    let h = doorway::doorway_helpers(&design(a, 0)?, &leaf_of(at(a, 1))?, &[one, two])?;
    let path = object([("from", point(&h.path.from)), ("to", point(&h.path.to))]);
    Ok(object([("floor", num(h.floor)), ("doorwayVoid", faces(&h.doorway_void)), ("hullVoid", or_null(h.hull_void.as_ref(), |m| faces(m))), ("path", path)]))
}
fn ramp_plan(a: &mut [Value]) -> Res<Value> {
    let p = ramp::plan_boarding_ramp(&design(a, 0)?, id(a, 1)?, at(a, 2))?;
    let line = |l: &Vec<[f64; 2]>| all(l, |q| nums(q));
    let piece = |v: &ramp::VoidPiece| object([("from", num(v.from)), ("to", num(v.to)), ("across", nums(&v.across)), ("profile", line(&v.profile))]);
    Ok(object([
        ("ground", num(p.ground)),
        ("footAt", num(p.foot_at)),
        ("joinAt", num(p.join_at)),
        ("across", nums(&p.across)),
        ("barrier", line(&p.barrier)),
        ("room", line(&p.room)),
        ("roomAcross", nums(&p.room_across)),
        ("sides", all(&p.sides, piece)),
        ("heel", all(&p.heel, piece)),
        ("shutHeel", or_null(p.shut_heel.as_ref(), piece)),
        ("mouth", all(&p.mouth, piece)),
        ("shut", all(&p.shut, piece)),
        ("switches", object([("inside", or_null(p.switches.inside.as_ref(), point)), ("outside", or_null(p.switches.outside.as_ref(), point))])),
        ("path", all(&p.path, point)),
        ("log", texts(&p.log)),
        ("clean", Value::Bool(p.clean)),
        ("remaining", all(&p.remaining, point)),
        ("sideSteps", all(&p.side_steps, point)),
    ]))
}
fn ramp_figures() -> Value {
    use ramp::ramp_ft as R;
    object([
        ("belowGroundFt", num(R::BELOW_GROUND_FT)),
        ("roomFloorBelowFt", num(R::ROOM_FLOOR_BELOW_FT)),
        ("roomSideInsetFt", num(R::ROOM_SIDE_INSET_FT)),
        ("joinPastGroundFt", num(R::JOIN_PAST_GROUND_FT)),
        ("crewEndPastJoinFt", num(R::CREW_END_PAST_JOIN_FT)),
        ("roomPastGroundFt", num(R::ROOM_PAST_GROUND_FT)),
        ("marginFt", num(R::MARGIN_FT)),
        ("slackFt", num(R::SLACK_FT)),
        ("stepFt", num(R::STEP_FT)),
        ("sampleFt", num(R::SAMPLE_FT)),
        ("bandFt", num(R::BAND_FT)),
        ("pieceFt", num(R::PIECE_FT)),
        ("maxGrowFt", num(R::MAX_GROW_FT)),
        ("pathInsideMouthFt", num(R::PATH_INSIDE_MOUTH_FT)),
        ("sideOverlapFt", num(R::SIDE_OVERLAP_FT)),
    ])
}
fn play_sizes() -> Value {
    let s = crate::checks::diagnostics_door_motion::door_play_sizes();
    let one = |w: f64, h: f64| object([("widthFt", num(w)), ("heightFt", num(h))]);
    object([("hatch", one(s.hatch.width_ft, s.hatch.height_ft)), ("interior", one(s.interior.width_ft, s.interior.height_ft))])
}

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:door-builder.DOOR_SIDES_NOTE" => |_| Ok(text(db::DOOR_SIDES_NOTE)),
        "h:door-builder.DOOR_LEVEL_NOTE" => |_| Ok(text(db::DOOR_LEVEL_NOTE)),
        "h:door-builder.DOOR_WALL_NOTE" => |_| Ok(text(db::DOOR_WALL_NOTE)),
        "h:door-builder.DOOR_NO_POCKET_NOTE" => |_| Ok(text(db::DOOR_NO_POCKET_NOTE)),
        "h:door-builder.DOOR_MOTION_WITH_KEPT_STATES" => |_| Ok(text(db::DOOR_MOTION_WITH_KEPT_STATES)),
        "h:door-builder.nameDoorSides" => |a| Ok(text(db::name_door_sides(&string(a, 0)?, &names_of(at(a, 1))?))),
        "h:door-builder.doorAddedNote" => |a| Ok(text(db::door_added_note(&each(at(a, 0), |v| match String::from_value(v, "a part")?.as_str() {
            "doorwayVoid" => Ok(db::DoorAddedPart::DoorwayVoid),
            "hullVoid" => Ok(db::DoorAddedPart::HullVoid),
            "walkPath" => Ok(db::DoorAddedPart::WalkPath),
            _ => Ok(db::DoorAddedPart::Switches),
        })?))),
        "h:door-builder.doorNarrowNote" => |a| {
            let m = map(at(a, 0))?;
            let size = db::DoorNarrowNoteSize { width_ft: number_of(m, "widthFt")?, height_ft: number_of(m, "heightFt")? };
            let preset = if string(a, 1)? == "hatch" { DoorPreset::Hatch } else { DoorPreset::Interior };
            Ok(or_null(db::door_narrow_note(&size, &preset), text))
        },
        "h:door-builder.doorDefaults" => door_defaults,
        "h:door-builder.doorSideChoices" => |a| Ok(all(&db::door_side_choices(&design(a, 0)?, &companion(a, 1)?), |c| object([("void", id_value(c.void)), ("room", or_null(c.room, id_value)), ("name", or_null(c.name.as_deref(), text))]))),
        "h:room-at.roomGroupAt" => |a| Ok(or_null(room_at::room_group_at(&design(a, 0)?, &vec3(a, 1)?, given_companion(a, 2)?.as_ref()), text)),
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "h:door-builder.DOOR_NORMAL_STALE_NOTE" => |_| Ok(text(db::DOOR_NORMAL_STALE_NOTE)),
        "h:door-builder.DOOR_ALONG_STALE_NOTE" => |_| Ok(text(db::DOOR_ALONG_STALE_NOTE)),
        "h:door-builder.doorSidesSwappedNote" => |a| swapped(a, db::door_sides_swapped_note),
        "h:door-builder.doorSidesSwappedRefusal" => |a| swapped(a, db::door_sides_swapped_refusal),
        "h:door-builder.roomOfVoid" => |a| Ok(or_null(db::room_of_void(&design(a, 0)?, id(a, 1)?), id_value)),
        "h:door-motion.DOOR_PLAY_SIZES" => |_| Ok(play_sizes()),
        "h:door-motion.leafFrame" => |a| Ok(leaf(&leaf_frame(&mesh(at(a, 0))?, opt(at(a, 1), super::format::floats::<3>)?.as_ref(), None, None)?)),
        "h:door-motion.motionProblem" => |a| Ok(or_null(door_motion::motion_problem(at(a, 0), &each(at(a, 1), mesh)?, &leaf_of(at(a, 2))?)?, text)),
        "h:door-motion.motionStates" => motion_states,
        "h:door-motion.defaultMotion" => |a| {
            let r = door_motion::default_motion(&each(at(a, 0), mesh)?, &leaf_of(at(a, 1))?, &mesh(at(a, 2))?)?;
            Ok(object([("motion", motion(&r.motion)), ("noPocket", Value::Bool(r.no_pocket))]))
        },
        "h:doors.doorTooNarrow" => |a| Ok(text(doors::door_too_narrow(number(a, 0)?))),
        "h:doors.doorTooLow" => |a| Ok(text(doors::door_too_low(number(a, 0)?))),
        "h:doorway.PATH_UP_FT" => |_| Ok(num(doorway::path_up_ft())),
        "h:doorway.SIDE_REACH_FT" => |_| Ok(num(doorway::SIDE_REACH_FT)),
        "h:doorway.SWITCH_OFF_FACE_FT" => |_| Ok(num(doorway::SWITCH_OFF_FACE_FT)),
        "h:doorway.frameOf" => |a| { let f = doorway::frame_of(&vec3(a, 0)?, &vec3(a, 1)?); Ok(object([("o", point(&f.o)), ("n", point(&f.n)), ("t", point(&f.t))])) },
        "h:doorway.uOf" => |a| Ok(num(doorway::u_of(&wall_of(at(a, 0))?, &vec3(a, 1)?))),
        "h:doorway.sOf" => |a| Ok(num(doorway::s_of(&wall_of(at(a, 0))?, &vec3(a, 1)?))),
        "h:doorway.at" => |a| Ok(point(&doorway::at(&wall_of(at(a, 0))?, number(a, 1)?, number(a, 2)?, number(a, 3)?))),
        "h:doorway.voidAhead" => |a| doorway::void_ahead(&each(at(a, 0), |p| part(p).map(Arc::new))?, &vec3(a, 1)?, &vec3(a, 2)?).as_ref().map_or(Ok(Value::Null), reach),
        "h:doorway.topAbove" => |a| Ok(or_null(doorway::top_above(&mesh(at(a, 0))?, &vec3(a, 1)?), num)),
        "h:doorway.voidTops" => |a| Ok(or_null(doorway::void_tops(&wall_of(at(a, 0))?, &reach_of(at(a, 1))?, number(a, 2)?, number(a, 3)?, number(a, 4)?, number(a, 5)?), |l| nums(&l))),
        "h:doorway.slabFaces" => |a| Ok(faces(&*doorway::slab_faces(&wall_of(at(a, 0))?, number(a, 1)?, number(a, 2)?, number(a, 3)?, number(a, 4)?, number(a, 5)?, number(a, 6)?, &string(a, 7)?)?)),
        "h:doorway.pathEndIn" => |a| { let m = map(at(a, 0))?; Ok(num(doorway::path_end_in(&PathEndInR { entry: number_of(m, "entry")?, exit: number_of(m, "exit")? }))) },
        "h:doorway.readAcross" => read_across,
        "h:doorway.f2" => |a| Ok(text(doorway::f2(number(a, 0)?))),
        "h:doorway.doorSides" => |a| { let s = doorway::door_sides(&design(a, 0)?, &leaf_of(at(a, 1))?); Ok(object([("sides", all(&s.sides, found)), ("uncutWall", Value::Bool(s.uncut_wall))])) },
        "h:doorway.resolveSides" => |a| {
            let given = list(at(a, 2))?;
            Ok(all(&doorway::resolve_sides(&design(a, 0)?, &leaf_of(at(a, 1))?, &[side_of(&given[0])?, side_of(&given[1])?])?, found))
        },
        "h:doorway.doorwayHelpers" => doorway_helpers,
        "h:doorway.doorSwitches" => |a| Ok(all(&doorway::door_switches(&leaf_of(at(a, 0))?, number(a, 1)?), point)),
        "h:doorway.solidsNear" => |a| Ok(faces(&doorway::solids_near(&design(a, 0)?, &SolidsNearF { center: point_of(map(at(a, 1))?, "center")? }, number(a, 2)?))),
        "h:lifts.MAX_LIFT_STOPS" => |_| Ok(num(lifts::MAX_LIFT_STOPS as f64)),
        "h:paths.MAX_ROOM_NODES" => |_| Ok(num(paths::MAX_ROOM_NODES as f64)),
        "h:paths.GENERATED_PATH_GROUP" => |_| Ok(text(paths::GENERATED_PATH_GROUP)),
        "h:paths.roomWalkPaths" => |a| parts(&paths::room_walk_paths(&design(a, 0)?)?),
        "h:ramp.RAMP" => |_| Ok(ramp_figures()),
        "h:ramp.planBoardingRamp" => ramp_plan,
        "h:room-at.doorLeafOf" => |a| Ok(or_null(room_at::door_leaf_of(&Arc::new(part(at(a, 0))?), read_door_record(at(a, 1)).as_ref()).as_ref(), leaf)),
        "h:room-at.groupOfSide" => |a| { let Some(s) = found_of(at(a, 1))? else { return Ok(Value::Null) }; Ok(or_null(room_at::group_of_side(&design(a, 0)?, &s), text)) },
    );
}
