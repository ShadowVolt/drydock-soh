// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! A new part of any type, correct by default: the part reference (knowledge/parts.rs) says how the type is placed, the
//! fresh part (knowledge/fresh_part.rs) holds the game constructor's values, and this puts the given geometry in: faces for
//! face parts and state parts, one quad laid out as the game lays one out for stations, consoles, screens and icons, and a
//! segment for paths and fences.

use crate::api::plain::FaceInput;
use crate::build::clearances::{clearances_ft as clearances, default_quad_size_ft, quad_size_by_type_ft, station_posture, QuadSize, DEFAULTQUADSIZEFTItemKey as QuadFamily};
use crate::build::fresh_look::{all_plain, bare_plain, on_hull_material};
use crate::checks::operators::is_seated_posture;
use crate::format::binary::{QStr, Reader, Writer};
use crate::format::design::{Design, DesignType};
use crate::format::errors::SohError;
use crate::format::geometry::{decode_face_attr, encode_face_attr, FaceAttr};
use crate::format::part_types::*;
use crate::format::parts::{part_family, part_room, read_part, station_layout, write_part, Family, Part, PartBody, PartHeader, StateBody, StateId, StateMesh};
use crate::geometry::movement::height_above_floor;
use crate::geometry::rays::find_nearest_face;
use crate::geometry::state::flight_state;
use crate::geometry::voids::{void_containing, VoidKind};
use crate::given::TypeOrName;
use crate::js::jsmath::hypot2;
use crate::js::jsnum::{js_max, to_js_string};
use crate::js::json::Map;
use crate::js::map::JsMap;
use crate::knowledge::fresh_part::{fence_body, fresh_part, path_body, turret_fields, TurretPoints};
use crate::knowledge::parts::{reference_of, PartReference, Placement, ReferenceFamily};
use crate::mesh::{Columns, Mesh, MeshBuilder};
use crate::model::args::{given_faces, units_of, GivenFaces};
use crate::model::build::{make_door, make_landing_gear, DoorOptions, MakeLandingGearOpts};
use crate::model::change::ChangeEvent;
use crate::model::commands::{add_part, free_part_id, mesh_of_faces, not_finite_face, settings_map, with_mesh};
use crate::model::edit::{Budget, Cx, Made, Op, State};
use crate::model::settings::{setting_of, setting_values_by_name, write_settings, SettingValue};
use crate::model::state_parts::{as_stored, decode_lift, encode_lift, LIFT_CAR};
use crate::planned::Makers;
use crate::vec3::{add, box_of, cross, dot, length, scale, sub, unit_recip_over, Vec2, Vec3};
use crate::wire::Value;
use std::sync::{Arc, OnceLock};

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("addPartOfType", |a, budget| {
        let ty = a.typed(0, "type")?;
        let geom = Geometry::read(&Value::Obj(a.object(1)?), "addPartOfType: geom", budget)?;
        Ok(Arc::new(AddPartOfType { ty, geom, settings: a.object(2)?, opts: a.object(3)? }))
    });
}

/// Where a new part goes, by its reference's placement:
/// - `Faces` for 'faces' and 'state-faces': the part's faces, or a state part's first state.
/// - `AtFacing` for 'floor-quad', 'wall-quad' and 'point': the quad's center, the way it faces, its [width, height] in feet
///   (`quad_size_by_type_ft` for its type, else `default_quad_size_ft`, when left out) and, optionally, its up (ul − ll).
///   See `new_part` for how each lies.
/// - `FromTo` for 'segment': a walk or ladder path's ends, or a fence's, stored exactly as given. A ladder's `from` is its
///   bottom and `to` its top (the climber goes from end 1 to end 2; a ladder given top first climbs down), and its `facing`
///   is the way its climber faces.
#[derive(Clone)]
pub enum PartGeometry {
    Faces { faces: Arc<Mesh> },
    AtFacing { at: Vec3, facing: Vec3, size: Option<Vec2>, up: Option<Vec3> },
    FromTo { from: Vec3, to: Vec3, facing: Option<Vec3> },
}

/// Where a station's operator is, when not where new_part puts them.
#[derive(Clone, Default)]
pub struct OperatorOptions {
    /// How far in front of the screen's center, along the floor, in feet.
    pub distance: Option<f64>,
    /// How far above the floor there, in feet: a seat's height, or 0 to stand, by default.
    pub height: Option<f64>,
    /// The place itself, the hips of a seated operator or the feet of a standing one; instead of distance and height.
    pub at: Option<Vec3>,
    /// A point they face instead of the screen (m_OperatorFacing).
    pub facing: Option<Vec3>,
}

#[derive(Clone, Default)]
pub struct NewPartOptions {
    pub group: Option<String>,
    /// Stations only.
    pub operator: Option<OperatorOptions>,
}

#[derive(Clone)]
pub struct QuadAxesResult {
    pub up: Vec3,
    pub right: Vec3,
}

// ------------------------------------------------------------------ geometry as a caller gives it

/// A value a caller gave, not refused before new_part knows the part it is for.
#[derive(Clone, Copy)]
enum Given<T> {
    LeftOut,
    Bad,
    Is(T),
}

impl<T> Given<T> {
    fn of(v: Option<T>) -> Given<T> {
        v.map_or(Given::LeftOut, Given::Is)
    }
}

/// `N` numbers; undefined goes for left out, null doesn't.
fn numbers<const N: usize>(v: Option<&Value>) -> Given<[f64; N]> {
    let l = match v {
        None | Some(Value::Undef) => return Given::LeftOut,
        Some(Value::List(l)) if l.len() == N => l,
        _ => return Given::Bad,
    };
    let mut out = [0.0; N];
    for (o, x) in out.iter_mut().zip(l) {
        let Value::Num(x) = x else { return Given::Bad };
        *o = *x;
    }
    Given::Is(out)
}

#[derive(Clone)]
enum Geometry {
    Faces(GivenFaces),
    Quad { at: Given<Vec3>, facing: Given<Vec3>, size: Given<Vec2>, up: Given<Vec3> },
    Segment { from: Given<Vec3>, to: Given<Vec3>, facing: Given<Vec3> },
    /// None of the three, and why.
    Refused(String),
}

#[derive(Clone, Copy, PartialEq)]
enum GeometryKind {
    Faces,
    Quad,
    Segment,
}

impl GeometryKind {
    fn of(p: Placement) -> GeometryKind {
        match p {
            Placement::Faces | Placement::StateFaces => GeometryKind::Faces,
            Placement::FloorQuad | Placement::WallQuad | Placement::Point => GeometryKind::Quad,
            Placement::Segment => GeometryKind::Segment,
        }
    }

    fn shape(self) -> &'static str {
        match self {
            GeometryKind::Faces => "{ faces }",
            GeometryKind::Quad => "{ at, facing, size?, up? }",
            GeometryKind::Segment => "{ from, to }",
        }
    }

    fn keys(self) -> &'static [&'static str] {
        match self {
            GeometryKind::Faces => &["faces"],
            GeometryKind::Quad => &["at", "facing", "size", "up"],
            GeometryKind::Segment => &["from", "to", "facing"],
        }
    }
}

impl Geometry {
    fn typed(g: &PartGeometry) -> Geometry {
        match g {
            PartGeometry::Faces { faces } => Geometry::Faces(GivenFaces::Built(faces.clone())),
            PartGeometry::AtFacing { at, facing, size, up } => Geometry::Quad { at: Given::Is(*at), facing: Given::Is(*facing), size: Given::of(*size), up: Given::of(*up) },
            PartGeometry::FromTo { from, to, facing } => Geometry::Segment { from: Given::Is(*from), to: Given::Is(*to), facing: Given::of(*facing) },
        }
    }

    /// Refuses only faces that aren't, as the api does before the part is made.
    fn read(v: &Value, place: &str, budget: &mut Budget) -> Result<Geometry, SohError> {
        let Value::Obj(m) = v else { return Ok(Geometry::Refused("the geometry must be an object".to_owned())) };
        let faces = m.get("faces").map(|f| given_faces(f, &format!("{place}.faces"), budget)).transpose()?;
        let kind = if faces.is_some() {
            GeometryKind::Faces
        } else if m.get("at").is_some() {
            GeometryKind::Quad
        } else if m.get("from").is_some() {
            GeometryKind::Segment
        } else {
            let [a, b, c] = [GeometryKind::Faces, GeometryKind::Quad, GeometryKind::Segment].map(GeometryKind::shape);
            return Ok(Geometry::Refused(format!("the geometry must be {a}, {b} or {c}")));
        };
        if let Some(extra) = extra_names(m, kind.keys()) {
            return Ok(Geometry::Refused(format!("{} geometry has no {extra}", kind.shape())));
        }
        Ok(match (kind, faces) {
            (GeometryKind::Faces, Some(faces)) => Geometry::Faces(faces),
            (GeometryKind::Segment, _) => Geometry::Segment { from: numbers(m.get("from")), to: numbers(m.get("to")), facing: numbers(m.get("facing")) },
            _ => Geometry::Quad { at: numbers(m.get("at")), facing: numbers(m.get("facing")), size: numbers(m.get("size")), up: numbers(m.get("up")) },
        })
    }

    fn kind(&self) -> Option<GeometryKind> {
        match self {
            Geometry::Faces(_) => Some(GeometryKind::Faces),
            Geometry::Quad { .. } => Some(GeometryKind::Quad),
            Geometry::Segment { .. } => Some(GeometryKind::Segment),
            Geometry::Refused(_) => None,
        }
    }
}

/// The names an object has besides these, quoted; None when there are none.
fn extra_names(m: &Map, names: &[&str]) -> Option<String> {
    let extra: Vec<String> = m.iter().filter(|(k, _)| !names.iter().any(|n| **k == **n)).map(|(k, _)| format!("'{k}'")).collect();
    (!extra.is_empty()).then(|| extra.join(", "))
}

fn refused<T>(what: &str, why: &str) -> Result<T, SohError> {
    Err(SohError::new(format!("{what}: {why}")))
}

/// Shorter than this, a direction or a segment has no length: the game's FUZZ, 1e-5 ft (OpenShoresMain@5972fc2
/// src/lib/math/aumath.h:151); MIN_EDGE_FT is ten of it.
const TINY: f64 = 1e-5;

// ------------------------------------------------------------------ vectors

/// `a` without its part along the unit vector `n`.
fn reject(a: &Vec3, n: &Vec3) -> Vec3 {
    sub(a, &scale(n, dot(a, n)))
}

/// `a` as a unit vector; None when it has no length.
fn unit_or_none(a: &Vec3) -> Option<Vec3> {
    unit_recip_over(a, length(a), TINY)
}

/// `a` scaled to its largest component's size first, so a tiny but real direction keeps its way.
fn direction(a: &Vec3) -> Option<Vec3> {
    let m = js_max(js_max(a[0].abs(), a[1].abs()), a[2].abs());
    if m > 0.0 && m.is_finite() { unit_or_none(&scale(a, 1.0 / m)) } else { None }
}

const Z: Vec3 = [0.0, 0.0, 1.0];
const Y: Vec3 = [0.0, 1.0, 0.0];
const X: Vec3 = [1.0, 0.0, 0.0];

fn point(v: &Given<Vec3>, name: &str, what: &str) -> Result<Vec3, SohError> {
    match v {
        Given::Is(q) if q.iter().all(|x| x.is_finite()) => Ok(*q),
        _ => refused(what, &format!("{name} must be a point [x, y, z] of 3 finite numbers")),
    }
}

/// The same for one that may be left out.
fn point_or_none(v: &Given<Vec3>, name: &str, what: &str) -> Result<Option<Vec3>, SohError> {
    if let Given::LeftOut = v { Ok(None) } else { point(v, name, what).map(Some) }
}

/// A part's frame: an origin and its right, forward and up axes (see clearances.rs).
struct Frame {
    origin: Vec3,
    right: Vec3,
    forward: Vec3,
    up: Vec3,
}

/// The point at offset [right, forward, up] in a frame.
fn in_frame(f: &Frame, o: &Vec3) -> Vec3 {
    add(&f.origin, &add(&scale(&f.right, o[0]), &add(&scale(&f.forward, o[1]), &scale(&f.up, o[2]))))
}

// ------------------------------------------------------------------ quads

/// A quad in the game's corner layout (AuScScreen::MakeScreen, OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.cpp:14386-14410): ll, ul, ur and lr, with UVs (0,0), (0,1), (1,1) and (1,0), stored as
/// Tri1 (ll, ul, ur) and Tri2 (ur, lr, ll) (AuScFaceQuad, OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:2392-2395). The
/// game's plane for the face takes lr − ll as its x and the face normal × x as its y, which on a rectangle is the direction
/// of ul − ll (AuScFaceQuad::FacePlane, OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:2977-2985), so ul − ll is the
/// part's up and lr − ll its right. Every vertex holds the unit normal right × up, which the winding opposes.
pub(crate) fn quad_face(at: &Vec3, up: &Vec3, right: &Vec3, [w, h]: QuadSize) -> Arc<Mesh> {
    let normal = cross(right, up);
    let ll = sub(at, &add(&scale(right, w / 2.0), &scale(up, h / 2.0)));
    let ul = add(&ll, &scale(up, h));
    let ur = add(&ul, &scale(right, w));
    let lr = add(&ll, &scale(right, w));
    let (ll, ul, ur, lr) = ((ll, [0.0, 0.0]), (ul, [0.0, 1.0]), (ur, [1.0, 1.0]), (lr, [1.0, 0.0]));
    let mut b = MeshBuilder::new(2, 1);
    for (pos, uv) in [ll, ul, ur, ur, lr, ll] {
        b.corner(pos, normal, uv, &[0]);
    }
    b.face(2, &[0], &[], None);
    b.finish(None)
}

/// How far from perpendicular `facing` and `up` may be: the cosine of the angle between them.
const PERPENDICULAR: f64 = 1e-6;

/// The quad's up (ul − ll) and right (lr − ll); its visible side, the stored normal, is right × up.
/// - Given `up`: ul − ll along it, the visible side toward `facing`, which must be perpendicular to it.
/// - Otherwise a screen (`upright`) stands upright: the visible side toward `facing`, ul − ll as near +z as that allows (+y
///   for a screen facing straight up or down).
/// - Otherwise ul − ll is along `facing` and right along facing × z, level with the floor: a console, icon or post lies flat
///   with its normal +z, and a station's screen leans back toward its operator when `facing` rises.
pub fn quad_axes(upright: bool, facing: &Vec3, up: Option<&Vec3>, what: &str) -> Result<QuadAxesResult, SohError> {
    let Some(f) = direction(facing) else { return refused(what, "facing must be a direction, not [0, 0, 0]") };
    if let Some(up) = up {
        let Some(u) = direction(up) else { return refused(what, "up must be a direction, not [0, 0, 0]") };
        if dot(&f, &u).abs() > PERPENDICULAR {
            return refused(what, "facing must be perpendicular to up");
        }
        return Ok(QuadAxesResult { up: u, right: cross(&u, &f) });
    }
    if upright {
        // One of the two has a length: f can't be along both.
        let u = unit_or_none(&reject(&Z, &f)).or_else(|| unit_or_none(&reject(&Y, &f))).unwrap_or(Y);
        return Ok(QuadAxesResult { up: u, right: cross(&u, &f) });
    }
    let Some(right) = unit_or_none(&cross(&f, &Z)) else { return refused(what, "facing must point along the floor, not straight up or down") };
    Ok(QuadAxesResult { up: f, right })
}

/// A quad part's frame (clearances.rs): its center, and forward the way its user looks along the floor: ul − ll, or, when
/// that is more upright than level, against the visible side, so the user stands on the side they can see.
fn quad_frame(at: &Vec3, up: &Vec3, right: &Vec3, what: &str) -> Result<Frame, SohError> {
    let normal = cross(right, up);
    let look = if up[2].abs() > hypot2(up[0], up[1]) { [-normal[0], -normal[1], 0.0] } else { [up[0], up[1], 0.0] };
    let Some(forward) = direction(&look) else { return refused(what, "a quad facing straight up or down has no floor direction for its user") };
    Ok(Frame { origin: *at, right: cross(&forward, &Z), forward, up: Z })
}

/// Writes a point at `at` in place of the 24 bytes there.
fn put_point(b: &mut [u8], at: usize, q: &Vec3) {
    crate::model::transform::put_point(b, at, q);
}

/// How far above a floor a location is tested for its room void: RoomVoidContainingLoc(OperatorLoc(), .5),
/// OpenShoresMain@5972fc2 src/lib/data/designs/auscdesign.cpp:2064.
const ROOM_TEST_RISE_FT: f64 = 0.5;

/// The floor under `front`, a point in front of a part at its height, or None when none of its own is found.
///
/// A floor is taken only when the point in front is in a room void, the drop is from 0 to OPERATOR_MAX_DROP_FT, and the
/// landing point (tested ROOM_TEST_RISE_FT above it) is in that room void or one of its group. The game's HeightAboveFloor
/// is tried first, since it stops at barriers; it can run on through a void that holds the landing point into a deck below,
/// or fall to the origin when its ray meets nothing, so when its floor is refused the room void's own faces are tried
/// straight down.
fn floor_under(d: &Arc<Design>, front: &Vec3) -> Result<Option<Vec3>, SohError> {
    let state = flight_state();
    let room_at = |p: &Vec3| void_containing(d, p, state, Some(&[VoidKind::Room]), None);
    let Some(room) = room_at(front)? else { return Ok(None) };
    let accept = |drop: f64| -> Result<Option<Vec3>, SohError> {
        if !drop.is_finite() || !(0.0..=clearances::OPERATOR_MAX_DROP_FT).contains(&drop) {
            return Ok(None);
        }
        let landing = sub(front, &scale(&Z, drop));
        let v = room_at(&add(&landing, &scale(&Z, ROOM_TEST_RISE_FT)))?;
        // '' is no group.
        let grouped = |v: &Part| room.header.group.as_ref().is_some_and(|g| !g.is_empty() && v.header.group.as_ref() == Some(g));
        Ok(v.filter(|v| v.rev == room.rev || grouped(v)).map(|_| landing))
    };
    if let Some(floor) = accept(height_above_floor(d, front, state, None)?)? {
        return Ok(Some(floor));
    }
    // The nearest of the room void's faces straight down.
    let hit = if let PartBody::List { mesh, .. } = &room.body { find_nearest_face(mesh, front, &[0.0, 0.0, -1.0]) } else { None };
    hit.map_or(Ok(None), |hit| accept(front[2] - hit.loc[2]))
}

impl OperatorOptions {
    fn to_value(&self) -> Value {
        let mut m = Map::new();
        let three = |q: &Vec3| Value::List(q.iter().map(|x| Value::Num(*x)).collect());
        for (k, v) in [("distance", self.distance.map(Value::Num)), ("height", self.height.map(Value::Num)), ("at", self.at.as_ref().map(three)), ("facing", self.facing.as_ref().map(three))] {
            if let Some(v) = v {
                m.insert(k.to_owned(), v);
            }
        }
        Value::Obj(m)
    }

    /// An operator's options, checked.
    fn read(v: &Value, what: &str) -> Result<OperatorOptions, SohError> {
        let Value::Obj(m) = v else { return refused(what, "operator must be { distance?, height?, at?, facing? }") };
        if let Some(extra) = extra_names(m, &["distance", "height", "at", "facing"]) {
            return refused(what, &format!("operator has no {extra}"));
        }
        let get = |k: &str| m.get(k).filter(|v| !matches!(v, Value::Null | Value::Undef));
        let num = |k: &str, ok: fn(f64) -> bool, says: &str| match get(k) {
            None => Ok(None),
            Some(Value::Num(x)) if x.is_finite() && ok(*x) => Ok(Some(*x)),
            Some(_) => refused(what, &format!("operator.{k} must be a number of feet {says}")),
        };
        let distance = num("distance", |x| x > 0.0, "greater than 0")?;
        let height = num("height", |x| x >= 0.0, "0 or more")?;
        let at = point_or_none(&numbers(get("at")), "operator.at", what)?;
        let facing = point_or_none(&numbers(get("facing")), "operator.facing", what)?;
        if at.is_some() && (distance.is_some() || height.is_some()) {
            return refused(what, "operator.at says where they are, so it takes no distance or height");
        }
        Ok(OperatorOptions { distance, height, at, facing })
    }
}

/// Where a station's operator (m_Location) is: `distance` back along the floor from its center and `height` above the floor
/// there; by default, a seated one OPERATOR_DISTANCE_FT back at a seat's height, a standing one OPERATOR_STAND_DISTANCE_FT
/// back on the floor. With no floor of its own found, OPERATOR_DROP_FT (or OPERATOR_STAND_DROP_FT) below the center. The game
/// draws a seated body's hips, and a standing one's feet, at the place (DaCreature::ConsolePoseOffset, OpenShoresMain@5972fc2
/// src/lib/atom/entities/actors/dacreature.cpp:6619-6627) and turns them to the screen (AuScStation::OperatorStation,
/// OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:15702-15719).
fn operator_at(d: &Arc<Design>, f: &Frame, seated: bool, o: &OperatorOptions, what: &str) -> Result<Vec3, SohError> {
    if let Some(at) = o.at {
        return Ok(at);
    }
    let back = -(o.distance.unwrap_or(if seated { clearances::OPERATOR_DISTANCE_FT } else { clearances::OPERATOR_STAND_DISTANCE_FT }));
    if let Some(floor) = floor_under(d, &in_frame(f, &[0.0, back, 0.0]))? {
        return Ok(add(&floor, &scale(&Z, o.height.unwrap_or(if seated { clearances::OPERATOR_SEAT_HEIGHT_FT } else { 0.0 }))));
    }
    if let Some(h) = o.height {
        return refused(what, &format!("there is no floor in front of it to put the operator {} ft above; say where they are with operator.at", to_js_string(h)));
    }
    Ok(in_frame(f, &[0.0, back, -(if seated { clearances::OPERATOR_DROP_FT } else { clearances::OPERATOR_STAND_DROP_FT })]))
}

/// PATIENT_POSITION (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:1401-1408): the last seated, and the lying one.
const PATIENT_LAST_SEATED: f64 = 1.0;
const PATIENT_PRONE: f64 = 4.0;

/// Where a medic's patient (m_PatientLoc) is: PATIENT_OFFSET_FT from the part, but on the floor there when they stand and at
/// a seat's height above it when they sit, where a floor is found: the game draws a patient as it draws an operator
/// (AuScStationMedic::PatientStation, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16375). Lying down, they are
/// on a bed whose height isn't known.
fn patient_at(d: &Arc<Design>, f: &Frame, posture: f64) -> Result<Vec3, SohError> {
    let o = &clearances::PATIENT_OFFSET_FT;
    let floor = if posture == PATIENT_PRONE { None } else { floor_under(d, &in_frame(f, &[o[0], o[1], 0.0]))? };
    let height = if posture <= PATIENT_LAST_SEATED { clearances::OPERATOR_SEAT_HEIGHT_FT } else { 0.0 };
    Ok(floor.map_or_else(|| in_frame(f, o), |floor| add(&floor, &scale(&Z, height))))
}

/// A station's bytes with the point its operator faces stored in them (AuScStation::operator>>, OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.cpp:15552-15565).
fn with_facing(suffix: &[u8], posture: usize, extras: usize, facing: &Vec3) -> Vec<u8> {
    let mut w = Writer::with_capacity(suffix.len() + 24);
    w.raw(&suffix[..extras]);
    w.point(facing);
    w.raw(&suffix[extras..]);
    w.buf[posture] |= 0x80;
    w.buf
}

/// The quad's size, checked.
fn size_of(size: &Given<Vec2>, fallback: QuadSize, what: &str) -> Result<QuadSize, SohError> {
    match size {
        Given::LeftOut => Ok(fallback),
        Given::Is(s) if s.iter().all(|x| x.is_finite() && *x > 0.0) => Ok(*s),
        _ => refused(what, "size must be [width, height], two numbers of feet greater than 0"),
    }
}

/// The suffix of a list's or a quad's body.
fn suffix_of(p: &Part) -> &[u8] {
    if let PartBody::List { suffix, .. } | PartBody::Quad { suffix, .. } = &p.body { suffix } else { &[] }
}

/// `at`, `facing`, `size` and `up` of a quad.
type QuadGiven<'a> = [&'a Given<Vec3>; 3];

fn quad_part(d: &Arc<Design>, base: &Part, r: &PartReference, [at, facing, up]: QuadGiven<'_>, size: &Given<Vec2>, settings: &Map, operator: &OperatorOptions, what: &str) -> Result<Part, SohError> {
    let at = point(at, "at", what)?;
    let facing = point(facing, "facing", what)?;
    let up_given = point_or_none(up, "up", what)?;
    let family = part_family(base.ty);
    let fallback = || {
        let of = match family {
            Some(Family::Screen) => QuadFamily::Screen,
            Some(Family::Station) => QuadFamily::Station,
            Some(Family::Console) => QuadFamily::Console,
            Some(Family::Post) => QuadFamily::Post,
            _ => QuadFamily::Icon,
        };
        quad_size_by_type_ft().get(&r.name).or_else(|| default_quad_size_ft().get(&of)).copied().unwrap_or([1.0; 2])
    };
    let size = size_of(size, fallback(), what)?;
    let QuadAxesResult { up, right } = quad_axes(r.family == ReferenceFamily::Screen, &facing, up_given.as_ref(), what)?;
    let mesh = quad_face(&at, &up, &right, size);
    let mut suffix = suffix_of(base).to_vec();
    let layout = station_layout(base.ty, base.header.version, &suffix);
    if layout.is_some() || base.ty == SPACE_VEHICLE_LAUNCHER {
        let f = quad_frame(&at, &up, &right, what)?;
        if base.ty == SPACE_VEHICLE_LAUNCHER {
            put_point(&mut suffix, 0, &in_frame(&f, &clearances::LAUNCHER_EXIT_OFFSET_FT));
        }
        if let Some(s) = layout {
            // The postures the part will have, which say how high its people are.
            let set = write_settings(base, settings)?;
            let posture = |name: &str| if let Some(SettingValue::Num(x)) = setting_of(&set, name) { *x } else { f64::NAN };
            if let (Some(Family::Station), Some(at)) = (family, s.operator) {
                put_point(&mut suffix, at, &operator_at(d, &f, is_seated_posture(posture("posture")), operator, what)?);
            }
            if let Some(at) = s.patient {
                put_point(&mut suffix, at, &patient_at(d, &f, posture("patient_posture"))?);
            }
            if let Some(at) = s.emit {
                put_point(&mut suffix, at, &in_frame(&f, &clearances::EMIT_OFFSET_FT));
            }
            // Last: it moves what follows it.
            if let (Some(facing), Some(posture)) = (&operator.facing, s.posture) {
                suffix = with_facing(&suffix, posture, s.extras, facing);
            }
        }
    }
    Ok(base.with_body(PartBody::Quad { mesh, suffix: suffix.into() }))
}

// ------------------------------------------------------------------ segments

fn segment_part(base: &Part, [from, to, facing]: [&Given<Vec3>; 3], what: &str) -> Result<Part, SohError> {
    let from = point(from, "from", what)?;
    let to = point(to, "to", what)?;
    let Some(dir) = unit_or_none(&sub(&to, &from)) else { return refused(what, "from and to are the same point; a segment needs a length") };
    let faces_some_way = !matches!(facing, Given::LeftOut);
    let with = |b: Vec<u8>| Ok(base.with_body(PartBody::Path(b.into())));
    if base.ty == FENCE {
        return if faces_some_way { refused(what, "a fence has no facing") } else { with(fence_body(&from, &to)) };
    }
    if base.ty != PATH_LADDER {
        return if faces_some_way { refused(what, "only a ladder path has a facing") } else { with(path_body(false, &from, &to, &[0.0; 3])) };
    }
    // End 1 is the bottom and end 2 the top: MakePath(m_Bottom, m_Top), and the climber's up is end 2 - end 1
    // (AuScPathLadder::FindLadder, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:24636-24651).
    // DdScLadderPath::MakePath (OpenShoresMain@5972fc2
    // src/lib/designer/commands/spacecraft/interiors/ddscladderpath.cpp:212-236): the climber's facing made perpendicular to
    // the segment and unit. Without one, +y (or +x for a segment along y) is the facing.
    let facing = if faces_some_way {
        let Some(f) = unit_or_none(&reject(&point(facing, "facing", what)?, &dir)) else { return refused(what, "a ladder's facing must point away from its segment, not along it") };
        f
    } else {
        unit_or_none(&reject(&Y, &dir)).or_else(|| unit_or_none(&reject(&X, &dir))).unwrap_or(X)
    };
    with(path_body(true, &from, &to, &facing))
}

// ------------------------------------------------------------------ face parts

/// The faces as a mesh. Refuses none and coordinates that aren't finite.
fn faces_of(g: &GivenFaces, what: &str) -> Result<Arc<Mesh>, SohError> {
    let (count, bad) = match g {
        GivenFaces::Built(m) => (m.faces() as usize, not_finite_face(m).map(|f| f as usize)),
        GivenFaces::Given(l) => {
            let finite = |f: &FaceInput| f.tris.iter().flatten().all(|v| v.pos.iter().chain(&v.uv).chain(&v.nrm).all(|x| x.is_finite()));
            (l.len(), l.iter().position(|f| !finite(f)))
        }
    };
    if count == 0 {
        return refused(what, "it needs at least one face");
    }
    if let Some(i) = bad {
        return refused(what, &format!("face {i} has a vertex with a coordinate that is not a finite number"));
    }
    match g {
        GivenFaces::Built(m) => Ok(m.clone()),
        GivenFaces::Given(l) => mesh_of_faces(l, false, false),
    }
}

/// A state part with these faces: doors and landing gear as Make Door and Make Landing Gear build them, a lift's car.
fn state_part(base: &Part, faces: &Arc<Mesh>, what: &str) -> Result<Arc<Part>, SohError> {
    match base.ty {
        DOOR => make_door(base.id, faces, &DoorOptions::default()),
        LANDING_GEAR => make_landing_gear(base.id, faces, &MakeLandingGearOpts::default()),
        // AddFaces on a part with no states makes state 0 (AuScStatePart::AddFaces, OpenShoresMain@5972fc2
        // src/lib/data/designs/auscparts.cpp:10321-10338).
        LIFT => Ok(Arc::new(encode_lift(base, LIFT_CAR, Box::new([StateMesh { state: LIFT_CAR, mesh: faces.clone() }]), decode_lift(base)?)?)),
        // The same for a turret: its Base state (AuScTurret::STATES, OpenShoresMain@5972fc2
        // src/lib/data/designs/auscparts.h:9984-10010), then its points, laid out about the center of the faces' bounds in
        // the archive's frame (clearances.rs): base axis +z, gun axis +x, firing along +y.
        TURRET => {
            // Faces with no corner have no box: the original's center is then NaN, from its infinite ends.
            let origin = box_of(faces.shape.pos.view().iter()).map_or([f64::NAN; 3], |b| std::array::from_fn(|i| (b.min[i] + b.max[i]) / 2.0));
            let f = Frame { origin, right: X, forward: Y, up: Z };
            let rest = turret_fields(&TurretPoints {
                base_axis: Z,
                base_pivot: in_frame(&f, &clearances::TURRET_BASE_PIVOT_OFFSET_FT),
                gun_axis: X,
                gun_emit_loc: in_frame(&f, &clearances::TURRET_GUN_EMIT_OFFSET_FT),
                gun_emit_vec: Y,
                gunner_location: in_frame(&f, &clearances::TURRET_GUNNER_OFFSET_FT),
                gun_pivot: in_frame(&f, &clearances::TURRET_GUN_PIVOT_OFFSET_FT),
                ..TurretPoints::default()
            });
            let base_state = StateId(0);
            let meshes = Box::new([StateMesh { state: base_state, mesh: as_stored(faces) }]);
            Ok(Arc::new(base.with_body(PartBody::State(Arc::new(StateBody { current: base_state, meshes, rest: rest.into(), memo: OnceLock::new() })))))
        }
        _ => refused(what, "this tool can't build its states"),
    }
}

/// Writes and re-reads the part, so a part that would not load again is refused here and not at save.
fn check_round_trip(p: &Part, what: &str) -> Result<(), SohError> {
    let mut w = Writer::with_capacity(part_room(p));
    write_part(&mut w, p)?;
    let mut r = Reader::new(&w.buf);
    read_part(&mut r, p.id, p.ty)?;
    if r.pos == w.buf.len() { Ok(()) } else { refused(what, "its bytes do not form a complete part") }
}

// ------------------------------------------------------------------ voids

/// Artificial, in GRAVITY (model/settings.rs): the gravity setting's index.
const GRAVITY_ARTIFICIAL: f64 = 1.0;

/// Void faces as the archive stores them: each face with no opacity of its own given VOID_OPACITY, so the designer draws the
/// void see-through in its editing view and not as an opaque box. Other attributes are kept.
pub fn void_faces(faces: &Arc<Mesh>) -> Result<Arc<Mesh>, SohError> {
    // Each block is changed once, whatever number of faces has it; None for one that has an opacity.
    let blocks = (0..faces.attrs.blocks())
        .map(|b| {
            let a = decode_face_attr(faces.attrs.block(b))?;
            Ok(a.opacity.is_none().then(|| encode_face_attr(&FaceAttr { opacity: Some(clearances::VOID_OPACITY as f32), ..a })))
        })
        .collect::<Result<Vec<_>, SohError>>()?;
    if blocks.iter().all(Option::is_none) {
        return Ok(faces.clone());
    }
    let changed = (0..faces.faces()).filter_map(|f| Some((f, blocks[faces.attrs.block_of(f)].as_deref()?)));
    let mut c = Columns::of(faces);
    // A changed face is a new one, with no hint.
    c.set_hints(changed.clone().map(|(f, _)| (f, None)));
    c.set_attrs(changed);
    Ok(c.finish(Some(faces)))
}

// ------------------------------------------------------------------ public

/// A new part of type `ty` (a number, or any name part_reference takes: 'StationHelm', 'Helm Station', 'WalkPath') under the
/// lowest free id in `d`, which is not changed. It holds the game constructor's values (the part reference's defaults), then
/// `geom`, then `settings` (write_settings' names and values) and `opts.group`.
///
/// Quads are laid out in the game's corner order (ll, ul, ur, lr) about `at`, their center:
/// - given `up`, ul − ll is along it and the visible side faces `facing`, which must be perpendicular to it (an upright
///   station: up +z, facing toward its operator);
/// - otherwise stations, consoles, icons and posts have ul − ll along `facing`, the way the person using them faces, and
///   right along facing × z, so with a level facing the quad lies flat;
/// - otherwise screens stand upright with their visible side toward `facing`, ul − ll as near +z as that allows.
///
/// A station's operator takes the posture `settings.posture` gives (`station_posture` for its type when left out) and is
/// placed by it, seated at a seat's height above the floor of the room void in front or standing on it (`operator_at`, which
/// `opts.operator` overrides). A medic's patient is on that floor too. The other points (a fire-control part's emit point, a
/// launcher's exit, a turret's pivots, emit point and gunner) are put at the offsets in clearances.rs.
///
/// Refuses, building nothing, an unknown type, a geometry of the wrong kind for the type's placement, bad coordinates, a
/// setting the type doesn't have or a value out of range, and a type it doesn't build (an Old Plan).
pub fn new_part(d: &Arc<Design>, ty: &TypeOrName, geom: &PartGeometry, settings: Option<&JsMap<String, SettingValue>>, opts: &NewPartOptions) -> Result<Arc<Part>, SohError> {
    let group = opts.group.as_deref().map(|g| g.encode_utf16().collect());
    let operator = opts.operator.as_ref().map(OperatorOptions::to_value);
    new_part_of(d, ty, &Geometry::typed(geom), settings.map(settings_map).unwrap_or_default(), Ok(group), operator.as_ref())
}

/// `group` is an error for one that isn't text.
fn new_part_of(d: &Arc<Design>, ty: &TypeOrName, geom: &Geometry, mut settings: Map, group: Result<Option<QStr>, ()>, operator: Option<&Value>) -> Result<Arc<Part>, SohError> {
    let r = reference_of(ty)?;
    let what = &format!("can't make a {} ({}, type {})", r.title, r.name, r.ty);
    // An Old Plan carries a whole pre-Starship ship design and figures worked out from it (AuScOldPlan::SetPlan and
    // SetCompact, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:28094-28125); Drydock only reads one.
    if r.ty == OLD_PLAN {
        return refused(what, "an Old Plan carries a whole old ship design, which Drydock can read but not build");
    }
    let Ok(group) = group else { return refused(what, "a group name must be text") };
    let want = GeometryKind::of(r.placement);
    if let Geometry::Refused(why) = geom {
        return refused(what, why);
    }
    if let Some(kind) = geom.kind().filter(|k| *k != want) {
        return refused(what, &format!("it is placed as '{}', which takes {} geometry, not {}", r.placement.name(), want.shape(), kind.shape()));
    }
    let base = fresh_part(r.ty, Some(free_part_id(d)))?;
    // A spacecraft's room voids have Artificial gravity unless told otherwise: in space Natural gravity (the constructor's)
    // is none, and people float. 127 of the archive's 144 spacecraft room voids (Scout's all) are Artificial; buildings keep
    // Natural, as 34 of their 44 do.
    if r.ty == ROOM_VOID && d.head.design_type == DesignType::Spacecraft && matches!(settings.get("gravity"), None | Some(Value::Undef)) {
        settings.insert("gravity".to_owned(), Value::Num(GRAVITY_ARTIFICIAL));
    }
    let station = part_family(r.ty) == Some(Family::Station);
    if operator.is_some() && !station {
        return refused(what, "it has no operator to place; only a station has");
    }
    let operator = operator.map(|o| OperatorOptions::read(o, what)).transpose()?.unwrap_or_default();
    let mut make = || -> Result<Part, SohError> {
        let part = match geom {
            Geometry::Faces(g) => {
                let mut faces = faces_of(g, what)?;
                if matches!(r.ty, ROOM_VOID | HULL_VOID | ENVIRONMENT_VOID) {
                    faces = void_faces(&faces)?;
                }
                match &base.body {
                    PartBody::State(_) => { let p = state_part(&base, &faces, what)?; p.with_body(p.body.clone()) },
                    _ => base.with_body(PartBody::List { mesh: faces, suffix: suffix_of(&base).into() }),
                }
            }
            Geometry::Quad { at, facing, size, up } => {
                if station {
                    let mut with_posture = Map::new();
                    let posture = station_posture::ALL.iter().find(|(n, _)| *n == r.name).map_or(Value::Undef, |(_, p)| Value::Num(*p));
                    with_posture.insert("posture".to_owned(), posture);
                    for (k, v) in setting_values_by_name(&base, &settings)?.into_entries() {
                        with_posture.insert_key(k, v);
                    }
                    settings = with_posture;
                }
                quad_part(d, &base, r, [at, facing, up], size, &settings, &operator, what)?
            }
            Geometry::Segment { from, to, facing } => segment_part(&base, [from, to, facing], what)?,
            Geometry::Refused(why) => return refused(what, why),
        };
        let part = part.with_header(PartHeader { group: group.clone(), ..part.header.clone() });
        if settings.is_empty() { Ok(part) } else { write_settings(&part, &settings) }
    };
    let part = make().map_err(|e| if e.message.starts_with(what.as_str()) { e } else { SohError::new(format!("{what}: {}", e.message)) })?;
    check_round_trip(&part, what)?;
    Ok(Arc::new(part))
}

/// Adds new_part(design, ...) to the open design under the lowest free id, as one undoable step. The geometry, settings and
/// options are kept as the caller gave them, since their refusals name the part.
#[derive(Clone)]
pub struct AddPartOfType {
    ty: TypeOrName,
    geom: Geometry,
    settings: Map,
    opts: Map,
}

impl Op for AddPartOfType {
    fn label(&self) -> String {
        reference_of(&self.ty).map_or_else(
            |_| match &self.ty {
                TypeOrName::Type(n) => format!("Add part type {}", to_js_string(*n)),
                TypeOrName::Name(s) => format!("Add part type {s}"),
            },
            |r| format!("Add {}", r.title),
        )
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let d = before.design();
        let group = match self.opts.get("group") {
            None | Some(Value::Undef) => Ok(None),
            Some(v) => units_of(v).map(|u| Some(u.into())).ok_or(()),
        };
        let operator = self.opts.get("operator").filter(|v| !matches!(v, Value::Null | Value::Undef));
        let mut part = new_part_of(d, &self.ty, &self.geom, self.settings.clone(), group, operator)?;
        let flat = match self.opts.get("flatColor") {
            Some(Value::Bool(b)) => Some(*b),
            _ => None,
        };
        if flat == Some(true) {
            let on = part.meshes().next().map(all_plain);
            if let Some(m) = on.filter(|_| matches!(part.ty, HULL | MESH)) {
                part = Arc::new(with_mesh(&part, m));
            }
        } else if part.ty == HULL {
            let on = part.meshes().next().map(|m| if flat == Some(false) { on_hull_material(d, m) } else { bare_plain(m) });
            if let Some(m) = on {
                part = Arc::new(with_mesh(&part, m));
            }
        }
        let (design, told) = add_part(d, &part)?;
        Ok(Made::new(design, told))
    }
}

/// `AddPartOfType` on a design, for the edits that build on it.
pub fn add_part_of_type(d: &Arc<Design>, ty: &TypeOrName, geom: &PartGeometry, settings: Option<&JsMap<String, SettingValue>>, opts: &NewPartOptions) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    add_part(d, &new_part(d, ty, geom, settings, opts)?)
}
