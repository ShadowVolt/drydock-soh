// SPDX-License-Identifier: MIT
//! The model layer's bindings (see harness.rs), and the api's guards. A part that no `Part` can hold (a state body that
//! doesn't decode, a quad part of two faces) is no input here: it is refused where a part comes in.

use super::Bindings;
use super::format::{at, each, field, float, int, kept, list, map, mesh, opt, part, part_list, raw, state_body, units, word, wrong, Res};
use super::{mat, num as number};
use crate::api::plain::{self, CornerInput, FaceInput, PartInput};
use crate::format::part_types::{DOOR, LANDING_GEAR, LIFT};
use crate::format::parts::{Part, PartBody, StateBody, StateId, StateMesh};
use crate::format::view::{self, bytes, num, nums, object, or_null, or_undef, text};
use crate::js::json::{string_value, Map};
use crate::model::bodies::{self, PathSegment};
use crate::model::body_common::{body_version, decode_matrix};
use crate::model::index::is_omitted;
use crate::model::names::{check_names, check_options, like_name};
use crate::model::settings::{self, SettingSpec};
use crate::model::state_parts::{self as sp, DoorBody, LandingGearBody, LiftBody, LiftStop, Silhouette, TurretBody};
use crate::model::transform::{self, PathOffsets, TurretPiece};
use crate::ops::Ops;
use crate::vec3::Vec3;
use crate::wire::Value;

// ------------------------------------------------------------------ to plain values

fn point(q: &Vec3) -> Value {
    nums(q)
}
fn string(u: &[u16]) -> Value {
    string_value(u)
}
fn silhouette(s: &Silhouette) -> Value {
    object([("bytes", bytes(&s.bytes)), ("valid", Value::Bool(s.valid))])
}
/// A state part's m_State and its meshes, then these fields.
fn state_fields(p: &Part, fields: impl IntoIterator<Item = (&'static str, Value)>) -> Value {
    let PartBody::State(s) = &p.body else { return Value::Null };
    let meshes = s.meshes.iter().map(|m| object([("state", num(m.state.0)), ("faces", view::faces(&m.mesh))])).collect();
    object([("current", num(s.current.0)), ("meshes", Value::List(meshes))].into_iter().chain(fields))
}
fn door(p: &Part) -> Res<Value> {
    let b = sp::decode_door(p)?;
    Ok(state_fields(p, [
        ("silhouette", silhouette(&b.silhouette)),
        ("hullDoor", Value::Bool(b.hull_door)),
        ("stop", string(&b.stop)),
        ("switch1", or_null(b.switches[0].as_ref(), point)),
        ("switch2", or_null(b.switches[1].as_ref(), point)),
        ("access", num(b.access)),
        ("doorBits", num(b.door_bits)),
        ("tail", bytes(b.tail.as_ref().map_or(&[], |t| &t[..]))),
    ]))
}
fn gear(p: &Part) -> Res<Value> {
    let b = sp::decode_landing_gear(p)?;
    let all = b.silhouettes.iter().map(|(state, s)| object([("state", num(state.0)), ("sil", silhouette(s))])).collect();
    Ok(state_fields(p, [("silhouettes", Value::List(all))]))
}
fn stops(b: &LiftBody) -> Value {
    Value::List(b.stops.iter().map(|s| object([("name", string(&s.name)), ("matrix", nums(&s.matrix))])).collect())
}
fn lift(p: &Part) -> Res<Value> {
    let b = sp::decode_lift(p)?;
    Ok(state_fields(p, [("currentStop", string(&b.current_stop)), ("stops", stops(b)), ("gravity", num(b.gravity)), ("up", point(&b.up)), ("extra", bytes(&b.extra))]))
}
fn turret(p: &Part) -> Res<Value> {
    let b = sp::decode_turret(p)?;
    Ok(state_fields(p, [
        ("baseAxis", point(&b.base_axis)),
        ("basePivot", point(&b.base_pivot)),
        ("basePivotMax", num(b.base_pivot_max)),
        ("basePivotMin", num(b.base_pivot_min)),
        ("gunAxis", point(&b.gun_axis)),
        ("gunEmitLoc", point(&b.gun_emit_loc)),
        ("gunEmitVec", point(&b.gun_emit_vec)),
        ("gunnerLocation", point(&b.gunner_location)),
        ("gunnerPosition", num(b.gunner_position)),
        ("gunPivot", point(&b.gun_pivot)),
        ("gunPivotMax", num(b.gun_pivot_max)),
        ("gunPivotMin", num(b.gun_pivot_min)),
        ("module", or_null(b.module, num)),
        ("gunnerFacing", or_null(b.gunner_facing.as_ref(), point)),
        ("gunSightLoc", or_null(b.gun_sight_loc.as_ref(), point)),
    ]))
}

fn spec(s: &SettingSpec) -> Value {
    let [min, max] = s.range.map_or([Value::Undef, Value::Undef], |r| r.map(num));
    object([("name", text(s.name)), ("kind", text(s.kind.name())), ("choices", or_undef(s.choices, |c| Value::List(c.iter().map(|c| text(*c)).collect()))), ("min", min), ("max", max)])
}
fn read_settings(p: &Part) -> Value {
    object(settings::read_settings(p).iter().map(|(s, v)| (s.name, v.to_value())))
}
fn offsets(o: PathOffsets) -> Value {
    object([("ends", nums(&o.ends.map(|x| x as f64))), ("facing", or_null(o.facing, |f| num(f as f64)))])
}
fn segment(s: &PathSegment) -> Value {
    let stops = or_null(s.stops.as_ref(), |s| Value::List(s.iter().map(view::qstr).collect()));
    object([("has", num(s.has)), ("ends", Value::List(s.ends.iter().map(point).collect())), ("stops", stops)])
}

// ------------------------------------------------------------------ from plain values

fn quad(v: &Value) -> Res<Vec3> {
    super::format::floats::<3>(v)
}
fn flag(v: &Value) -> Res<bool> {
    if let Value::Bool(b) = v { Ok(*b) } else { wrong("true or false") }
}
fn f32_of(v: &Value) -> Res<f32> {
    float(v).map(|x| x as f32)
}
fn silhouette_of(v: &Value) -> Res<Silhouette> {
    let m = map(v)?;
    Ok(Silhouette { bytes: kept(field(m, "bytes"))?, valid: flag(field(m, "valid"))? })
}
fn state(v: &Value) -> Res<StateId> {
    int(v).map(StateId)
}
fn state_meshes(v: &Value) -> Res<Box<[StateMesh]>> {
    each(v, |m| {
        let m = map(m)?;
        Ok(StateMesh { state: state(field(m, "state"))?, mesh: mesh(field(m, "faces"))? })
    })
    .map(Into::into)
}
fn door_of(m: &Map) -> Res<DoorBody> {
    let tail = raw(field(m, "tail"))?;
    Ok(DoorBody {
        silhouette: silhouette_of(field(m, "silhouette"))?,
        hull_door: flag(field(m, "hullDoor"))?,
        stop: units(field(m, "stop"))?,
        switches: [opt(field(m, "switch1"), quad)?, opt(field(m, "switch2"), quad)?],
        access: int(field(m, "access"))?,
        door_bits: int(field(m, "doorBits"))?,
        tail: if tail.is_empty() { None } else { Some(tail.try_into().or_else(|_| wrong("a tail of two bytes"))?) },
    })
}
fn gear_of(m: &Map) -> Res<LandingGearBody> {
    let one = |v: &Value| {
        let m = map(v)?;
        Ok((state(field(m, "state"))?, silhouette_of(field(m, "sil"))?))
    };
    Ok(LandingGearBody { silhouettes: each(field(m, "silhouettes"), one)? })
}
fn lift_of(m: &Map) -> Res<LiftBody> {
    let stop = |v: &Value| {
        let m = map(v)?;
        Ok(LiftStop { name: units(field(m, "name"))?, matrix: super::format::floats::<16>(field(m, "matrix"))? })
    };
    Ok(LiftBody { current_stop: units(field(m, "currentStop"))?, stops: each(field(m, "stops"), stop)?, gravity: int(field(m, "gravity"))?, up: quad(field(m, "up"))?, extra: kept(field(m, "extra"))? })
}
pub(super) fn turret_of(m: &Map) -> Res<TurretBody> {
    let q = |k: &str| quad(field(m, k));
    let f = |k: &str| f32_of(field(m, k));
    Ok(TurretBody {
        base_axis: q("baseAxis")?,
        base_pivot: q("basePivot")?,
        base_pivot_max: f("basePivotMax")?,
        base_pivot_min: f("basePivotMin")?,
        gun_axis: q("gunAxis")?,
        gun_emit_loc: q("gunEmitLoc")?,
        gun_emit_vec: q("gunEmitVec")?,
        gunner_location: q("gunnerLocation")?,
        gunner_position: int(field(m, "gunnerPosition"))?,
        gun_pivot: q("gunPivot")?,
        gun_pivot_max: f("gunPivotMax")?,
        gun_pivot_min: f("gunPivotMin")?,
        module: opt(field(m, "module"), int)?,
        gunner_facing: opt(field(m, "gunnerFacing"), quad)?,
        gun_sight_loc: opt(field(m, "gunSightLoc"), quad)?,
    })
}
type Encoder<B> = fn(&Part, StateId, Box<[StateMesh]>, &B) -> Res<Part>;
/// An encoder on a part and a body: its m_State, its meshes and its fields.
fn encode<B>(a: &[Value], of: fn(&Map) -> Res<B>, f: Encoder<B>) -> Res<Value> {
    let m = map(at(a, 1))?;
    view::part(&f(&part(at(a, 0))?, state(field(m, "current"))?, state_meshes(field(m, "meshes"))?, &of(m)?)?)
}
pub(super) fn piece_name(p: TurretPiece) -> &'static str {
    match p {
        TurretPiece::Base => "base",
        TurretPiece::Gun => "gun",
        TurretPiece::Screen => "screen",
        TurretPiece::Gunner => "gunner",
    }
}
/// A state body, and where its state meshes end in it.
pub(super) fn meshes_end(b: &[u8]) -> Res<(StateBody, usize)> {
    let s = state_body(b)?;
    let end = b.len() - s.rest.len();
    Ok((s, end))
}
fn piece(v: &Value) -> Res<TurretPiece> {
    Ok(match word(v)? {
        "base" => TurretPiece::Base,
        "gun" => TurretPiece::Gun,
        "screen" => TurretPiece::Screen,
        "gunner" => TurretPiece::Gunner,
        _ => return wrong("a turret's piece"),
    })
}
fn strings(v: &Value) -> Res<Vec<&str>> {
    list(v)?.iter().map(word).collect()
}
fn pairs(v: &Value) -> Res<Vec<(&str, &str)>> {
    match v {
        Value::Undef => Ok(vec![]),
        v => map(v)?.iter().map(|(k, v)| Ok((k.as_str().unwrap_or_default(), word(v)?))).collect(),
    }
}

fn done(r: Res<()>) -> Res<Value> {
    r.map(|()| Value::Undef)
}
/// A guard on a value, named by the text after it.
fn guard<T>(a: &[Value], f: impl Fn(&Value, &str) -> Res<T>) -> Res<Value> {
    done(f(at(a, 0), word(at(a, 1))?).map(|_| ()))
}
/// These names' states.
fn states(l: &[(&'static str, StateId)]) -> Value {
    object(l.iter().map(|(name, s)| (*name, num(s.0))))
}
/// A state part's fields as its type has them.
fn state_part(p: &Part) -> Res<Value> {
    match p.ty {
        DOOR => door(p),
        LANDING_GEAR => gear(p),
        LIFT => lift(p),
        _ => turret(p),
    }
}

fn face_input(f: &FaceInput) -> Value {
    let corner = |c: &CornerInput| object([("pos", point(&c.pos)), ("uv", nums(&c.uv)), ("normal", point(&c.nrm)), ("extra", bytes(&c.trailer))]);
    let tris = f.tris.iter().map(|t| Value::List(t.iter().map(corner).collect())).collect();
    object([("type", num(f.kind)), ("attr", bytes(&f.attr)), ("tris", Value::List(tris)), ("edges", Value::List(f.edges.iter().map(|e| bytes(e)).collect()))])
}
fn part_input(p: &PartInput) -> Value {
    let h = &p.header;
    let header = object([
        ("bits", num(h.bits)),
        ("version", num(h.version)),
        ("longBits", Value::Bool(h.long_bits)),
        ("archId", num(h.arch_id)),
        ("steamId", Value::Big(h.steam_id)),
        ("archName", or_null(h.arch_name.as_ref(), |s| string(s))),
        ("group", or_null(h.group.as_ref(), |s| string(s))),
    ]);
    object([
        ("id", num(p.id.0)),
        ("type", num(p.ty)),
        ("header", header),
        ("readVersion", or_undef(p.read_version, num)),
        ("kind", text(&*p.kind)),
        ("faces", Value::List(p.faces.iter().map(face_input).collect())),
        ("suffix", bytes(&p.suffix)),
        ("body", or_null(p.body.as_ref(), |b| bytes(b))),
    ])
}

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:state-parts.DOOR_STATES" => |_| Ok(states(&[("Closed", sp::DOOR_CLOSED), ("Open", sp::DOOR_OPEN)])),
        "h:state-parts.GEAR_STATES" => |_| Ok(states(&[("Extended", sp::GEAR_EXTENDED), ("Retracted", sp::GEAR_RETRACTED)])),
        "h:state-parts.LIFT_STATES" => |_| Ok(states(&[("Car", sp::LIFT_CAR), ("DoorJig", sp::LIFT_DOOR_JIG), ("CarOriginal", sp::LIFT_CAR_ORIGINAL), ("RoomVoid", sp::LIFT_ROOM_VOID)])),
        "h:state-parts.decodeStateMeshes" => |a| {
            let p = part(at(a, 0))?;
            if sp::decode_state_meshes(&p)?.is_some() { state_part(&p) } else { Ok(Value::Null) }
        },
        "h:transform.TURRET_PIECES" => |_| Ok(Value::List(transform::TURRET_PIECES.iter().map(|p| text(piece_name(*p))).collect())),
        "h:transform.transformFaces" => |a| Ok(view::faces(&*transform::transform_faces(&mesh(at(a, 0))?, &mat(a, 1)?)?)),
        "h:transform.canTransform" => |a| Ok(Value::Bool(transform::can_transform(&part(at(a, 0))?))),
        "h:settings.CHOICES" => |_| Ok(object(settings::CHOICES.iter().map(|(k, c)| (*k, Value::List(c.iter().map(|c| text(*c)).collect()))))),
        "h:settings.SETTING_ALIASES" => |_| Ok(object(settings::SETTING_ALIASES.iter().map(|(k, a)| (*k, text(*a))))),
        "h:settings.settingSpecs" => |a| Ok(Value::List(settings::read_settings(&part(at(a, 0))?).iter().map(|(s, _)| spec(s)).collect())),
        "h:settings.readSettings" => |a| Ok(read_settings(&part(at(a, 0))?)),
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "h:body-common.bodyVersion" => |a| Ok(num(body_version(&part(at(a, 0))?))),
        "h:body-common.decodeMatrix" => |a| Ok(nums(&decode_matrix(raw(at(a, 0))?)?)),
        "h:bodies.bodyVersion" => |a| Ok(num(body_version(&part(at(a, 0))?))),
        "h:bodies.decodeMatrix" => |a| Ok(nums(&decode_matrix(raw(at(a, 0))?)?)),
        "h:bodies.partsById" => |a| {
            // In the order a JavaScript Map has them: an id's first place.
            let l = part_list(field(map(at(a, 0))?, "parts"))?;
            let mut seen = std::collections::HashSet::new();
            let held = l.iter().filter(|p| seen.insert(p.id)).filter_map(|p| l.held(p.id));
            Ok(Value::Map(held.map(|p| Ok((num(p.id.0), view::part(p)?))).collect::<Res<_>>()?))
        },
        "h:bodies.heldParts" => |a| {
            let l = part_list(field(map(at(a, 0))?, "parts"))?;
            Ok(Value::List(l.iter().filter(|x| l.held(x.id).is_some_and(|h| h.rev == x.rev)).map(|p| view::part(p)).collect::<Res<_>>()?))
        },
        "h:bodies.isOmitted" => |a| Ok(Value::Bool(is_omitted(&part(at(a, 0))?))),
        "h:bodies.keptAtFinalize" => |a| Ok(Value::Bool(bodies::kept_at_finalize(&part(at(a, 0))?))),
        "h:bodies.doorFields" => |a| {
            let p = part(at(a, 0))?;
            let (stop, access) = bodies::door_fields(&p);
            Ok(object([("stop", string(stop)), ("access", num(access))]))
        },
        "h:bodies.doorStopName" => |a| Ok(string(bodies::door_stop_name(&part(at(a, 0))?))),
        "h:bodies.isDecorDoor" => |a| Ok(Value::Bool(bodies::is_decor_door(&part(at(a, 0))?))),
        "h:bodies.liftBody" => |a| Ok(or_null(bodies::lift_body(&part(at(a, 0))?), |b| object([("currentStop", string(&b.current_stop)), ("stops", stops(b)), ("gravity", num(b.gravity)), ("up", point(&b.up))]))),
        "h:bodies.liftStopNames" => |a| Ok(Value::List(bodies::lift_stop_names(&part(at(a, 0))?).map(|s| string(s)).collect())),
        "h:bodies.pathSegmentBody" => |a| Ok(or_null(bodies::path_segment(&part(at(a, 0))?), segment)),
        "h:bodies.pathEnds" => |a| Ok(or_null(bodies::path_ends(&part(at(a, 0))?), |e| Value::List(e.iter().map(point).collect()))),

        "h:state-parts.isDecorAccess" => |a| Ok(Value::Bool(sp::is_decor_access(int(at(a, 0))?))),
        "h:state-parts.invalidSilhouette" => |a| Ok(silhouette(&sp::invalid_silhouette(flag(at(a, 0))?))),
        "h:state-parts.silhouetteHasMargin" => |a| Ok(Value::Bool(sp::silhouette_has_margin(int(at(a, 0))?))),
        "h:state-parts.STATE_MESH_TYPES" => |_| Ok(nums(&sp::STATE_MESH_TYPES.map(f64::from))),
        "h:state-parts.SILHOUETTE_MARGIN_SINCE" => |_| Ok(num(sp::SILHOUETTE_MARGIN_SINCE)),
        // Both in the body whole, where the fields come after the state meshes.
        "h:state-parts.doorSilhouetteStart" => |a| {
            Ok(match sp::door_silhouette_start(int(at(a, 1))?) {
                Some(x) => num((x + meshes_end(raw(at(a, 0))?)?.1) as f64),
                None => Value::Null,
            })
        },
        "h:state-parts.gearSilhouetteStarts" => |a| {
            let (b, from) = meshes_end(raw(at(a, 0))?)?;
            let all = sp::gear_silhouette_starts(&b.rest, int(at(a, 1))?)?;
            let entries = all.entries.iter().map(|(state, x)| object([("state", num(state.0)), ("at", num((x + from) as f64))])).collect();
            Ok(object([("entries", Value::List(entries)), ("end", num((all.end + from) as f64))]))
        },
        "h:state-parts.liftSegmentPoints" => |a| Ok(nums(&sp::lift_segment_points(raw(at(a, 0))?, int(at(a, 1))?)?.iter().map(|x| *x as f64).collect::<Vec<_>>())),
        "h:state-parts.decodeDoor" => |a| door(&part(at(a, 0))?),
        "h:state-parts.decodeLandingGear" => |a| gear(&part(at(a, 0))?),
        "h:state-parts.decodeLift" => |a| lift(&part(at(a, 0))?),
        "h:state-parts.decodeTurret" => |a| turret(&part(at(a, 0))?),
        "h:state-parts.encodeDoor" => |a| encode(a, door_of, sp::encode_door),
        "h:state-parts.encodeLandingGear" => |a| encode(a, gear_of, sp::encode_landing_gear),
        "h:state-parts.encodeLift" => |a| encode(a, lift_of, sp::encode_lift),
        "h:state-parts.encodeTurret" => |a| encode(a, turret_of, sp::encode_turret),
        "h:state-parts.withStateMeshes" => |a| {
            let reshaped = opt(at(a, 2), |v| each(v, state))?.unwrap_or_default();
            view::part(&sp::with_state_meshes(&part(at(a, 0))?, state_meshes(at(a, 1))?, &reshaped)?)
        },

        "h:transform.isQuadLayout" => |a| Ok(Value::Bool(transform::is_quad_layout(&*mesh(&Value::List(vec![at(a, 0).clone()]))?, 0))),
        "h:transform.pathEndOffsets" => |a| Ok(or_null(transform::path_end_offsets(&part(at(a, 0))?), offsets)),
        "h:transform.movedMarkOffsets" => |a| Ok(nums(&transform::moved_mark_offsets(&part(at(a, 0))?).iter().map(|x| *x as f64).collect::<Vec<_>>())),
        "h:transform.silhouetteAt" => |a| Ok(or_null(transform::silhouette_at(&part(at(a, 0))?), |(at, new)| object([("at", num(at as f64)), ("isNew", Value::Bool(new))]))),
        "h:transform.clearSilhouette" => |a| view::part(&transform::clear_silhouette(&part(at(a, 0))?)?),
        "h:transform.turretPieceOfState" => |a| Ok(text(piece_name(transform::turret_piece_of_state(state(at(a, 0))?)))),
        "h:transform.transformTurret" => |a| view::part(&transform::transform_turret(&part(at(a, 0))?, &mat(a, 1)?)?),
        "h:transform.transformTurretPiece" => |a| view::part(&transform::transform_turret_piece(&part(at(a, 0))?, piece(at(a, 1))?, &mat(a, 2)?)?),
        "h:transform.transformPart" => |a| view::part(&transform::transform_part(&part(at(a, 0))?, &mat(a, 1)?)?),

        "h:settings.readStateMeshes" => |a| {
            let (s, end) = meshes_end(raw(at(a, 0))?)?;
            let meshes = s.meshes.iter().map(|m| object([("state", num(m.state.0)), ("faces", view::faces(&m.mesh))])).collect();
            Ok(object([("current", num(s.current.0)), ("meshes", Value::List(meshes)), ("end", num(end as f64))]))
        },
        "h:settings.refsReadable" => |a| Ok(Value::Bool(settings::refs_readable(&part(at(a, 0))?))),
        "h:settings.partRefs" => |a| Ok(Value::List(settings::part_refs(&part(at(a, 0))?).map(|(name, id)| object([("name", text(name)), ("id", num(id.0))])).collect())),
        "h:settings.settingError" => |a| Ok(text(settings::setting_error(&part(at(a, 0))?, word(at(a, 1))?))),
        "h:settings.settingValuesByName" => |a| settings::setting_values_by_name(&part(at(a, 0))?, map(at(a, 1))?).map(Value::Obj),
        "h:settings.writeSettings" => |a| view::part(&settings::write_settings(&part(at(a, 0))?, map(at(a, 1))?)?),

        "h:names.likeName" => |a| Ok(or_undef(like_name(word(at(a, 0))?, &strings(at(a, 1))?, &pairs(at(a, 2))?), text)),
        "h:names.checkNames" => |a| done(check_names(map(at(a, 0))?, &strings(at(a, 1))?, word(at(a, 2))?, word(at(a, 3))?, &pairs(at(a, 4))?, None)),
        "h:names.checkOptions" => |a| done(check_options(a.first(), &strings(at(a, 1))?, word(at(a, 2))?, word(at(a, 3))?, &pairs(at(a, 4))?, None)),

        "h:plain.plainCopy" => |a| plain::check_plain(at(a, 0), word(at(a, 1))?).map(|()| at(a, 0).clone()),
        "h:plain.checkPoint" => |a| guard(a, plain::point),
        "h:plain.checkId" => |a| guard(a, plain::id),
        "h:plain.checkIds" => |a| guard(a, plain::ids),
        "h:plain.checkWhole" => |a| guard(a, plain::whole_number),
        "h:plain.checkNumber" => |a| guard(a, plain::number),
        "h:plain.checkText" => |a| guard(a, plain::check_text),
        "h:plain.checkMatrix" => |a| guard(a, plain::matrix),
        "h:plain.checkTypeName" => |a| guard(a, plain::check_type_name),
        "h:plain.checkFaceIndices" => |a| guard(a, plain::check_face_indices),
        "h:plain.checkFace" => |a| guard(a, plain::face),
        "h:plain.checkFaces" => |a| guard(a, plain::faces),
        "h:plain.checkPart" => |a| guard(a, plain::part),
        "h:plain.checkState" => |a| guard(a, plain::check_state),
        "h:plain.checkVoidKinds" => |a| guard(a, plain::check_void_kinds),
        "h:plain.checkDesign" => |a| guard(a, plain::check_design),
        "h:plain.checkObject" => |a| guard(a, |v, w| plain::object(v, w).map(|_| ())),
        "h:plain.normalizePart" => |a| Ok(part_input(&plain::part(at(a, 0), "a part")?)),
        "h:plain.fail" => |a| Err(plain::must_be(word(at(a, 0))?, word(at(a, 1))?)),
        "h:plain.MAX_VALUES" => |_| Ok(num(plain::MAX_VALUES as f64)),
        "h:plain.MAX_BYTES" => |_| Ok(num(plain::MAX_BYTES as f64)),
        "h:plain.MAX_DEPTH" => |_| Ok(num(plain::MAX_DEPTH as f64)),
        "h:plain.NO_BUILDINGS" => |_| Ok(text(plain::NO_BUILDINGS)),
        "h:document.MAX_HISTORY_PIXELS" => |_| Ok(num(crate::model::history::MAX_HISTORY_PIXELS as f64)),
        "h:plain.refuseBuilding" => |a| {
            let kind = if number(a, 0)? == 2.0 { crate::format::design::DesignType::Building } else { crate::format::design::DesignType::Spacecraft };
            done(plain::refuse_building(kind, word(at(a, 1))?))
        },
    );
}
