// SPDX-License-Identifier: MIT
//! New doors and landing gear built from faces, as the designer's Make Door and Make Landing Gear make them (model/build.ts).

use crate::api::plain::{self, FaceInput};
use crate::format::binary::QStr;
use crate::format::errors::SohError;
use crate::format::part_types::{DOOR, LANDING_GEAR};
use crate::format::parts::{Part, PartBody, PartHeader, PartId, StateBody, StateMesh, PART_WRITE_VERSION};
use crate::js::jsnum::to_js_string;
use crate::js::json::Map;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::args::{field, in_front, is_int, js_text, units_of, FromValue};
use crate::model::commands::{mesh_of_faces, not_finite_face};
use crate::model::names::{check_options, Meant};
use crate::model::state_parts::{
    decode_door, decode_landing_gear, encode_door, encode_landing_gear, invalid_silhouette, is_decor_access, silhouette_has_margin, DoorBody, LandingGearBody, DOOR_CLOSED, DOOR_DECOR_AUTOMATIC, DOOR_OPEN, GEAR_EXTENDED, GEAR_RETRACTED,
};
use crate::planned::Makers;
use crate::rev::Rev;
use crate::vec3::Vec3;
use crate::wire::Value;
use std::sync::{Arc, OnceLock};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The options of a new door; each left out takes the value a new AuScDoor has (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:11204-11208).
#[derive(Clone, Default)]
pub struct DoorOptions {
    /// The part's group name (Make Door keeps the group of the part it was made from).
    pub group: Option<String>,
    /// m_OpLoc1 and m_OpLoc2, the door's switch locations; (0, 0, 0) is none, as the game stores it (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:11237-11240).
    pub switch1: Option<Vec3>,
    pub switch2: Option<Vec3>,
    /// m_Access, a DOOR_ACCESS value (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:4482-4492): Automatic 0, Standard 1, Lift 2, Hull Lift 3, Hull 4, Decor 5, Decor Automatic 6.
    pub access: Option<f64>,
    /// m_StopName: the lift stop a lift door opens onto. A decor door (access 5 or 6) can't have one.
    pub stop: Option<String>,
    /// m_DoorBits (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:4494-4499): InitLocked 0x01, RemoteSpacecraft 0x02, RemoteVehicle 0x04.
    pub door_bits: Option<f64>,
}

#[derive(Clone, Default)]
pub struct MakeLandingGearOpts {
    pub group: Option<String>,
}

const NO_DOOR: &str = "can't build a door";
const NO_GEAR: &str = "can't build landing gear";

const DOOR_OPTION_NAMES: [&str; 6] = ["group", "switch1", "switch2", "access", "stop", "doorBits"];
/// What people may call them.
const DOOR_MEANT: Meant = &[("bits", "doorBits"), ("locked", "doorBits"), ("switch", "switch1"), ("switches", "switch1"), ("lift", "stop"), ("name", "group")];

const DOOR_BITS: u8 = 0x01 | 0x02 | 0x04;

fn no(what: &str, why: impl std::fmt::Display) -> SohError {
    SohError::new(format!("{what}: {why}"))
}

/// A new state part's shell: no body yet, written at PART_WRITE_VERSION with the long header.
fn shell(id: PartId, ty: u8, group: Option<QStr>) -> Part {
    let header = PartHeader { bits: 0, version: PART_WRITE_VERSION, long_bits: true, arch_id: 0, steam_id: 0, arch_name: None, group };
    let body = StateBody { current: DOOR_CLOSED, meshes: [].into(), rest: [].into(), memo: OnceLock::new() };
    Part { rev: Rev::mint(), id, ty, stored_ty: None, read_version: None, header, body: PartBody::State(Arc::new(body)), memo: OnceLock::new() }
}

fn units(s: &str) -> QStr {
    s.encode_utf16().collect()
}

/// Refuses faces the game would not build from (Make Door skips a part with none) or that hold a number that isn't finite.
fn check_faces(count: usize, not_finite: Option<usize>, what: &str) -> Result<(), SohError> {
    if count == 0 {
        return Err(no(what, "it needs at least one face"));
    }
    match not_finite {
        Some(i) => Err(no(what, format!("face {i} has a vertex with a coordinate that is not a finite number"))),
        None => Ok(()),
    }
}

fn check_input(faces: &[FaceInput], what: &str) -> Result<(), SohError> {
    let finite = |f: &FaceInput| f.tris.iter().flatten().all(|v| v.pos.iter().chain(&v.uv).chain(&v.nrm).all(|x| x.is_finite()));
    check_faces(faces.len(), faces.iter().position(|f| !finite(f)), what)
}

fn check_mesh(m: &Mesh, what: &str) -> Result<(), SohError> {
    check_faces(m.faces() as usize, not_finite_face(m).map(|f| f as usize), what)
}

/// A door's fields from its options.
fn door_body(opts: &DoorOptions) -> Result<DoorBody, SohError> {
    let access = opts.access.unwrap_or(0.0);
    let last = f64::from(DOOR_DECOR_AUTOMATIC);
    if access.fract() != 0.0 || !(0.0..=last).contains(&access) {
        return Err(no(NO_DOOR, format!("access is a DOOR_ACCESS value from 0 to {last}, not {}", to_js_string(access))));
    }
    let bits = opts.door_bits.unwrap_or(0.0);
    if bits.fract() != 0.0 || !(0.0..=f64::from(DOOR_BITS)).contains(&bits) {
        return Err(no(NO_DOOR, format!("door bits are 0x01 (locked), 0x02 (remote spacecraft) and 0x04 (remote vehicle), not {}", to_js_string(bits))));
    }
    let stop = opts.stop.as_deref().unwrap_or("");
    // A decor door has no stop name in the in-game designer (AuScDoor::SetDoorProperties and SetStopName,
    // OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:11682-11683, 11953-11961).
    if !stop.is_empty() && is_decor_access(access as u8) {
        return Err(no(NO_DOOR, "a door with Decor access can't have a stop name, as in the game's designer"));
    }
    let switch = |q: Option<Vec3>, name: &str| match q {
        Some(q) if !q.iter().all(|x| x.is_finite()) => Err(no(NO_DOOR, format!("{name} must be a point of 3 finite numbers"))),
        q => Ok(q.filter(|q| *q != [0.0; 3])),
    };
    Ok(DoorBody {
        silhouette: invalid_silhouette(silhouette_has_margin(PART_WRITE_VERSION)),
        hull_door: false,
        stop: units(stop),
        switches: [switch(opts.switch1, "switch1")?, switch(opts.switch2, "switch2")?],
        access: access as u8,
        door_bits: bits as u8,
        tail: None,
    })
}

fn no_faces() -> Arc<Mesh> {
    MeshBuilder::new(0, 0).finish(None)
}

fn door_with(id: PartId, group: Option<QStr>, b: &DoorBody, faces: Arc<Mesh>) -> Result<Arc<Part>, SohError> {
    let meshes = [StateMesh { state: DOOR_CLOSED, mesh: faces }, StateMesh { state: DOOR_OPEN, mesh: no_faces() }];
    let door = encode_door(&shell(id, DOOR, group), DOOR_OPEN, Box::new(meshes), b)?;
    decode_door(&door).map_err(|e| in_front(NO_DOOR, e))?;
    Ok(Arc::new(door))
}

/// A new door (AuScParts::MakeDoor, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:3296-3332): a Closed state with
/// `faces` and an empty Open state, Open current; an invalid silhouette (rebuilt at Finalize,
/// AuScDoor::RefreshObstructionsCacheIfNeeded); the options stored as AuScDoor::operator>> stores them
/// (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:11228-11261).
pub fn make_door(id: PartId, faces: &Arc<Mesh>, opts: &DoorOptions) -> Result<Arc<Part>, SohError> {
    make_door_in_group(id, faces, opts, None)
}

/// `make_door` in this group when the options name none.
pub fn make_door_in_group(id: PartId, faces: &Arc<Mesh>, opts: &DoorOptions, group: Option<QStr>) -> Result<Arc<Part>, SohError> {
    check_mesh(faces, NO_DOOR)?;
    door_with(id, opts.group.as_deref().map(units).or(group), &door_body(opts)?, faces.clone())
}

/// `make_door` from faces a caller gave.
pub fn door_of_faces(id: PartId, faces: &[FaceInput], opts: &DoorOptions) -> Result<Arc<Part>, SohError> {
    check_input(faces, NO_DOOR)?;
    let body = door_body(opts)?;
    door_with(id, opts.group.as_deref().map(units), &body, mesh_of_faces(faces, false, false)?)
}

fn gear_with(id: PartId, group: Option<QStr>, faces: Arc<Mesh>) -> Result<Arc<Part>, SohError> {
    let meshes = [StateMesh { state: GEAR_EXTENDED, mesh: faces }, StateMesh { state: GEAR_RETRACTED, mesh: no_faces() }];
    let silhouette = invalid_silhouette(silhouette_has_margin(PART_WRITE_VERSION));
    let body = LandingGearBody { silhouettes: [GEAR_EXTENDED, GEAR_RETRACTED].into_iter().map(|s| (s, silhouette.clone())).collect() };
    let gear = encode_landing_gear(&shell(id, LANDING_GEAR, group), GEAR_EXTENDED, Box::new(meshes), &body)?;
    decode_landing_gear(&gear).map_err(|e| in_front(NO_GEAR, e))?;
    Ok(Arc::new(gear))
}

/// New landing gear (AuScParts::MakeLandingGear, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:3453-3489): an
/// Extended state with `faces` and an empty Retracted state. The game makes Retracted current, and Finalize refuses that, as an empty
/// mesh touches no hull (OpenShoresMain@063e763 src/lib/data/designs/auscreport.cpp:1332-1424): here Extended is. The game's
/// new gear stores no silhouettes, and
/// RefreshObstructionsCacheIfNeeded (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:12357-12370) rebuilds none when
/// none are stored, so it would get none until Refresh Obstructions. Here each state gets an invalid one instead, which
/// Finalize rebuilds from the state meshes (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:12348-12355).
pub fn make_landing_gear(id: PartId, faces: &Arc<Mesh>, opts: &MakeLandingGearOpts) -> Result<Arc<Part>, SohError> {
    check_mesh(faces, NO_GEAR)?;
    gear_with(id, opts.group.as_deref().map(units), faces.clone())
}

/// `make_landing_gear` from faces and options a caller gave.
pub fn gear_of_faces(id: PartId, faces: &[FaceInput], opts: Option<&Value>) -> Result<Arc<Part>, SohError> {
    check_input(faces, NO_GEAR)?;
    let group = match opts {
        Some(Value::Obj(m)) => group_of(m, NO_GEAR)?,
        _ => None,
    };
    gear_with(id, group.as_deref().map(units), mesh_of_faces(faces, false, false)?)
}

fn group_of(m: &Map, what: &str) -> Result<Option<String>, SohError> {
    field(m, "group").map(|v| units_of(v).map(|u| String::from_utf16_lossy(&u)).ok_or_else(|| no(what, "a group name must be text"))).transpose()
}

/// A door's options as a caller gives them.
pub fn door_options(v: Option<&Value>) -> Result<DoorOptions, SohError> {
    check_options(v, &DOOR_OPTION_NAMES, "a door", NO_DOOR, DOOR_MEANT, None)?;
    let Some(Value::Obj(m)) = v else { return Ok(DoorOptions::default()) };
    let whole = |k: &str, words: &str, max: f64| field(m, k).map(|v| is_int(Some(v), 0.0, max).ok_or_else(|| no(NO_DOOR, format!("{words}, not {}", js_text(Some(v)))))).transpose();
    let point = |k: &str| field(m, k).map(|v| plain::point(v, k).map_err(|_| no(NO_DOOR, format!("{k} must be a point of 3 finite numbers")))).transpose();
    let group = group_of(m, NO_DOOR)?;
    let access = whole("access", "access is a DOOR_ACCESS value from 0 to 6", f64::from(DOOR_DECOR_AUTOMATIC))?;
    let door_bits = whole("doorBits", "door bits are 0x01 (locked), 0x02 (remote spacecraft) and 0x04 (remote vehicle)", f64::from(DOOR_BITS))?;
    let stop = field(m, "stop").map(|v| units_of(v).map(|u| String::from_utf16_lossy(&u)).ok_or_else(|| no(NO_DOOR, "a stop name must be text"))).transpose()?;
    Ok(DoorOptions { group, access, door_bits, stop, switch1: point("switch1")?, switch2: point("switch2")? })
}

impl FromValue for DoorOptions {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        door_options(Some(v))
    }
}
