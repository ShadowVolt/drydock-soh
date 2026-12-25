// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Lifts (build/lifts.ts): a car and the room void that rides with it, and the stops they stand at.

use crate::api::plain;
use crate::build::new_part::{new_part, NewPartOptions, PartGeometry};
use crate::format::design::{Design, DesignType};
use crate::format::part_types::LIFT;
use crate::format::parts::{part_type_name, Part, PartBody, StateId, StateMesh};
use crate::given::TypeOrName;
use crate::js::json::{stringify, Map};
use crate::js::jsstr::cmp_utf16;
use crate::model::args::Args;
use crate::model::change::ChangeEvent;
use crate::model::commands::{add_part, mesh_of_faces};
use crate::model::edit::Budget;
use crate::model::state_parts::{decode_lift, encode_lift, LiftBody, LiftStop, G_ARTIFICIAL, LIFT_CAR, LIFT_ROOM_VOID};
use crate::model::args::FromValue;
use crate::wire::Value;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::mesh::Mesh;
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::Mat4;
use crate::planned::Makers;
use crate::vec3::Vec3;
use std::collections::HashSet;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("addLift", |a, budget| Ok(Arc::new(AddLift { spec: read_lift(a, budget)?, opts: a.typed_or_default(1, "opts")? })));
    makers.add("setLiftStops", |a, _| Ok(Arc::new(SetLiftStops { lift_id: a.id(0)?, stops: a.value(1)?.unwrap_or(Value::Undef) })));
}

/// A stop of a lift: its name, and where the car goes for it.
#[derive(Clone)]
pub struct LiftStopSpec {
    pub name: String,
    pub place: LiftStopPlace,
}

#[derive(Clone)]
pub enum LiftStopPlace {
    Offset(Vec3),
    Matrix(Mat4),
}

/// addLift's lift: the car and the room void in the lift's own frame (where they stand at offset (0, 0, 0)), and its stops.
#[derive(Clone)]
pub struct LiftSpec {
    pub car: Arc<Mesh>,
    pub room_void: Arc<Mesh>,
    pub stops: Vec<LiftStopSpec>,
}

#[derive(Clone, Default)]
pub struct AddLiftOpts {
    pub group: Option<String>,
}

/// Adds a lift as one undoable step: a Lift part whose Car and RoomVoid state meshes (LIFT_STATES 0 and 3) are `spec.car`
/// and `spec.roomVoid` as they stand at offset (0, 0, 0), and one stop per entry of `spec.stops`, its matrix the
/// translation by the stop's offset, or the matrix given. The stops are stored in name order, as the game stores them.
/// The lift is in its Car state and at its first stop in name order (m_Stop; none without stops). A spacecraft's lift is
/// made with Artificial gravity and its up +z, as every lift in the community designs is; the game's own default is
/// Natural (AuScLift's constructor, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:12541-12544), which leaves
/// people floating in space. `opts.group` is its group name. Refuses, adding nothing: a spec or options with a name it
/// doesn't take, a car or room void without faces, more than 31 stops, a stop without a name, a name given twice, and an
/// offset that isn't a point.
#[derive(Clone)]
pub struct AddLift {
    pub spec: LiftSpec,
    pub opts: AddLiftOpts,
}

impl Op for AddLift {
    fn label(&self) -> String {
        "Add Lift".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (design, change) = add_lift(before.design(), &self.spec, self.opts.group.as_deref())?;
        Ok(Made::new(design, change))
    }
}

/// Replaces lift `liftId`'s stops with `stops` (as addLift takes them), as one undoable step.
#[derive(Clone)]
pub struct SetLiftStops {
    pub lift_id: PartId,
    /// As the caller gave them: a part that is no lift is refused before a stop that doesn't fit, so they are read in the run.
    pub stops: Value,
}

impl Op for SetLiftStops {
    fn label(&self) -> String {
        format!("Set the stops of lift {}", self.lift_id)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (design, change) = set_lift_stops(before.design(), self.lift_id, &self.stops)?;
        Ok(Made::new(design, change))
    }
}

impl FromValue for LiftSpec {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        read_spec(v, place, &mut Budget::default())
    }
}

impl FromValue for AddLiftOpts {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let _ = place;
        let Value::Obj(m) = v else { return Err(SohError::new(format!("{ADD_WHAT}: the options are {{ group }}"))) };
        only_names(m, &["group"], ADD_WHAT, "the options")?;
        Ok(AddLiftOpts { group: m.get("group").and_then(crate::build::rooms::text_of_value) })
    }
}

impl FromValue for LiftStopSpec {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        read_stop(v, place, 0, &mut HashSet::new())
    }
}

const ADD_WHAT: &str = "can't add a lift";

/// The most stops a lift can store: AuScLift::operator>> writes the count in the low 5 bits of its has-what byte
/// (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:12566). The game's own Add Stop allows 63 (CanAddStop and
/// AddStop, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:13231-13246), so a lift with 32 or more stops made
/// in the game saves a count that is wrong and reads back misaligned: a game bug these edits don't copy.
pub const MAX_LIFT_STOPS: usize = 0x1f;

/// Refuses names `o` has that aren't `known`.
fn only_names(o: &Map, known: &[&str], what: &str, bag: &str) -> Result<(), SohError> {
    match o.iter().find(|(k, _)| !known.iter().any(|n| **k == **n)) {
        Some((k, _)) => Err(SohError::new(format!("{what}: {bag} has no field \"{k}\"; it takes {}", known.join(", ")))),
        None => Ok(()),
    }
}

fn quote(name: &str) -> String {
    stringify(&Value::Str(name.to_owned()), None)
}

fn read_stop(v: &Value, what: &str, i: usize, seen: &mut HashSet<String>) -> Result<LiftStopSpec, SohError> {
    let no = |s: String| SohError::new(format!("{what}: {s}"));
    let Value::Obj(o) = v else { return Err(no(format!("stop {} must be {{ name, offset }} or {{ name, matrix }}", i + 1))) };
    only_names(o, &["name", "offset", "matrix"], what, &format!("stop {}", i + 1))?;
    let name = o.get("name").and_then(crate::build::rooms::text_of_value).unwrap_or_default();
    if name.is_empty() {
        return Err(no(format!("stop {} has no name; every stop needs one, for its door", i + 1)));
    }
    if !seen.insert(name.clone()) {
        return Err(given_twice(&name, what));
    }
    let given = |k: &str| o.get(k).filter(|v| **v != Value::Undef);
    let place = match (given("offset"), given("matrix")) {
        (Some(_), Some(_)) => return Err(no(format!("stop {} has either an offset or a matrix, not both", quote(&name)))),
        (None, None) => return Err(no(format!("stop {} needs an offset or a matrix to say where it stands", quote(&name)))),
        (_, Some(m)) => LiftStopPlace::Matrix(plain::matrix(m, "").map_err(|_| no(format!("stop {}'s matrix must be 16 finite numbers", quote(&name))))?),
        (Some(p), _) => LiftStopPlace::Offset(plain::point(p, "").map_err(|_| no(format!("stop {}'s offset must be a point [x, y, z] of 3 finite numbers", quote(&name))))?),
    };
    Ok(LiftStopSpec { name, place })
}

fn read_stops(v: &Value, what: &str) -> Result<Vec<LiftStopSpec>, SohError> {
    let Value::List(l) = v else { return Err(SohError::new(format!("{what}: the stops must be a list of {{ name, offset }} or {{ name, matrix }}"))) };
    check_count(l.len(), what)?;
    let mut seen = HashSet::new();
    l.iter().enumerate().map(|(i, s)| read_stop(s, what, i, &mut seen)).collect()
}

fn given_twice(name: &str, what: &str) -> SohError {
    SohError::new(format!("{what}: the stop name {} is given twice; each stop needs a name of its own", quote(name)))
}

fn check_count(n: usize, what: &str) -> Result<(), SohError> {
    if n > MAX_LIFT_STOPS {
        return Err(SohError::new(format!("{what}: {n} stops, and a lift can store at most {MAX_LIFT_STOPS} (the game keeps the count in 5 bits)")));
    }
    Ok(())
}

fn read_lift(a: &mut Args, budget: &mut Budget) -> Result<LiftSpec, SohError> {
    read_spec(&a.value(0)?.unwrap_or(Value::Undef), "addLift: spec", budget)
}

/// A lift as a caller gives it, its car and room void as faces or as shapes.
fn read_spec(v: &Value, place: &str, budget: &mut Budget) -> Result<LiftSpec, SohError> {
    let Value::Obj(o) = v else { return Err(SohError::new(format!("{ADD_WHAT}: the lift is {{ car, roomVoid, stops }}"))) };
    only_names(o, &["car", "roomVoid", "stops"], ADD_WHAT, "the lift")?;
    let mut faces = |k: &str| {
        let place = format!("{place}.{k}");
        match o.get(k) {
            Some(Value::Obj(m)) if m.get("shapes").is_some() => budget.shapes(m, &place),
            v => plain::faces(v.unwrap_or(&Value::Undef), &place),
        }
        .and_then(|f| mesh_of_faces(&f, false, false).map_err(|e| {
            let name = if k == "car" { "car" } else { "room void" };
            SohError::new(format!("{ADD_WHAT}: the {name}: {}", e.message))
        }))
    };
    Ok(LiftSpec { car: faces("car")?, room_void: faces("roomVoid")?, stops: read_stops(o.get("stops").unwrap_or(&Value::Undef), ADD_WHAT)? })
}

/// The stops as m_Stops holds and writes them: in name order (a QMap iterates by key; QString's operator< compares UTF-16
/// code units, as JS compares strings), each matrix the translation by its offset, column-major as decodeMatrix gives it
/// (AuMatrix4x4 C[12..14] the translation, OpenShoresMain@5972fc2 src/lib/math/aumatrix4x4.cpp:71-121), or a matrix given
/// whole, kept as it is. Refuses more than MAX_LIFT_STOPS stops, a stop without a name, a name given twice, a stop with
/// both an offset and a matrix or with neither, an offset that isn't a point and a matrix that isn't 16 finite numbers.
fn stops_of(stops: &[LiftStopSpec], what: &str) -> Result<Vec<LiftStop>, SohError> {
    check_count(stops.len(), what)?;
    for (i, s) in stops.iter().enumerate() {
        if s.name.is_empty() {
            return Err(SohError::new(format!("{what}: stop {} has no name; every stop needs one, for its door", i + 1)));
        }
        if stops[..i].iter().any(|t| t.name == s.name) {
            return Err(given_twice(&s.name, what));
        }
    }
    let mut sorted: Vec<&LiftStopSpec> = stops.iter().collect();
    sorted.sort_by(|a, b| cmp_utf16(&a.name, &b.name));
    let matrix = |s: &LiftStopSpec| match s.place {
        LiftStopPlace::Matrix(m) => m,
        LiftStopPlace::Offset([x, y, z]) => [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, x, y, z, 1.0],
    };
    Ok(sorted.into_iter().map(|s| LiftStop { name: s.name.encode_utf16().collect(), matrix: matrix(s) }).collect())
}

/// The lift's current stop (m_Stop) after its stops become `stops`: kept when a stop still has its name; otherwise the first
/// stop in name order, or none.
fn with_stops(b: &LiftBody, stops: Vec<LiftStop>) -> LiftBody {
    let kept = stops.iter().any(|s| s.name == b.current_stop);
    let current_stop = if kept { b.current_stop.clone() } else { stops.first().map_or_else(|| Arc::from([]), |s| s.name.clone()) };
    LiftBody { current_stop, stops, ..b.clone() }
}

/// A new lift part whose first state holds these faces, checked as new_part checks a part's faces; `name` says which.
fn lift_of(d: &Arc<Design>, faces: &Arc<Mesh>, name: &str, group: Option<&str>) -> Result<Arc<Part>, SohError> {
    let opts = NewPartOptions { group: group.map(str::to_owned), ..NewPartOptions::default() };
    new_part(d, &TypeOrName::Type(f64::from(LIFT)), &PartGeometry::Faces { faces: faces.clone() }, None, &opts).map_err(|e| {
        let why = match e.message.strip_prefix("can't make a ").and_then(|m| m.split_once(": ")) {
            Some((kind, why)) if !kind.contains(':') => why,
            _ => &e.message,
        };
        SohError::new(format!("{ADD_WHAT}: {name}{why}"))
    })
}

fn first_faces(p: &Part) -> Option<Arc<Mesh>> {
    if let PartBody::State(s) = &p.body { s.meshes.first().map(|m| m.mesh.clone()) } else { None }
}

/// `AddLift` on a design.
pub fn add_lift(d: &Arc<Design>, spec: &LiftSpec, group: Option<&str>) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    let stops = stops_of(&spec.stops, ADD_WHAT)?;
    let faces = |m: &Arc<Mesh>, name: &str| -> Result<Arc<Mesh>, SohError> { Ok(first_faces(&*lift_of(d, m, name, None)?).unwrap_or_else(|| m.clone())) };
    let car = faces(&spec.car, "the car: ")?;
    let room_void = faces(&spec.room_void, "the room void: ")?;
    let base = lift_of(d, &car, "", group)?;
    let b = with_stops(&LiftBody { current_stop: Arc::from([]), ..decode_lift(&base)?.clone() }, stops);
    let gravity = if d.head.design_type == DesignType::Spacecraft { G_ARTIFICIAL } else { b.gravity };
    // RoomVoid before Car: the order the game's files have them in (QHash order; every lift in the community designs).
    let meshes = Box::new([StateMesh { state: LIFT_ROOM_VOID, mesh: room_void }, StateMesh { state: LIFT_CAR, mesh: car }]);
    add_part(d, &Arc::new(encode_lift(&base, LIFT_CAR, meshes, &LiftBody { gravity, ..b })?))
}

/// `SetLiftStops` on a design.
pub fn set_lift_stops(d: &Arc<Design>, lift_id: PartId, stops: &Value) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    let (Some(p), Some(place)) = (d.parts.held(lift_id), d.parts.place_of(lift_id)) else {
        return Err(SohError::new(format!("can't set lift stops: there is no part {lift_id} in this design")));
    };
    let what = format!("can't set the stops of part {lift_id} ({}, type {})", part_type_name(p.ty), p.ty);
    let (LIFT, PartBody::State(s)) = (p.ty, &p.body) else { return Err(SohError::new(format!("{what}: it is not a lift"))) };
    let next = stops_of(&read_stops(stops, &what)?, &what)?;
    let b = decode_lift(p).map_err(|e| SohError::new(format!("{what}: its body doesn't read: {}", e.message)))?;
    let current: StateId = s.current;
    let lift = encode_lift(p, current, s.meshes.clone(), &with_stops(b, next))?;
    Ok((d.with_parts(d.parts.with_replaced(&[(place, Arc::new(lift))])), ChangeEvent::parts(vec![], vec![], vec![lift_id])))
}
