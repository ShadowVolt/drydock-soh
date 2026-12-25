// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The bodies of the state parts (model/state-parts.ts): doors, landing gear, lifts and turrets, decoded field by field
//! and encoded back at the part's own version. The layouts follow AuScStatePart, AuScDoor, AuScLandingGear, AuScLift and
//! AuScTurret's operator<< and operator>> (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:10536-10555). An
//! unchanged body encodes to the bytes it was decoded from.
//!
//! The state meshes are the part's own, already decoded (`StateBody`); what is decoded here are the fields after them.
//! They are kept on the part. A decoder refuses fields that don't decode, an encoder a value the part's version can't
//! hold.

use crate::format::binary::{Bytes, QStr, Reader, Writer};
use crate::format::errors::SohError;
use crate::format::part_types::{DOOR, LANDING_GEAR, LIFT, TURRET};
use crate::format::parts::{part_type_name, silhouette3d, Part, PartBody, StateBody, StateId, StateMesh};
use crate::js::json::{string_value, stringify};
use crate::mesh::{Columns, Edges, Mesh, Uvs};
use crate::model::body_common::{body_version, decode_matrix, describe_part, kept_bytes};
use crate::model::mat4::Vec3;
use std::sync::{Arc, OnceLock};

/// Every part type whose body holds state meshes: the classes derived from AuScStatePart (OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.h:4229), whose operator<< starts with AuScStatePart::operator<<. They are AuScDoor,
/// AuScLandingGear, AuScLift and AuScTurret (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:4513, 4854, 5031,
/// 9972); no other class reads face lists after its header.
pub const STATE_MESH_TYPES: [u8; 4] = [DOOR, LANDING_GEAR, LIFT, TURRET];

/// AuScDoor::STATES (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:4535-4553): closed, and fully open.
pub const DOOR_CLOSED: StateId = StateId(0);
pub const DOOR_OPEN: StateId = StateId(10);
/// AuScLandingGear::STATES (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:4857-4873): extended, and fully
/// retracted.
pub const GEAR_EXTENDED: StateId = StateId(0);
pub const GEAR_RETRACTED: StateId = StateId(10);
/// AuScLift::STATES (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:5034-5041).
pub const LIFT_CAR: StateId = StateId(0);
pub const LIFT_DOOR_JIG: StateId = StateId(1);
pub const LIFT_CAR_ORIGINAL: StateId = StateId(2);
pub const LIFT_ROOM_VOID: StateId = StateId(3);

/// AuScDoor::DOOR_ACCESS (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:4516-4526). The reader turns any value
/// from DOOR_ACCESS_Count up into DOOR_Standard (OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:11553-11554, 11595-11596).
pub const DOOR_AUTOMATIC: u8 = 0;
pub const DOOR_STANDARD: u8 = 1;
pub const DOOR_LIFT: u8 = 2;
pub const DOOR_HULL_LIFT: u8 = 3;
pub const DOOR_HULL: u8 = 4;
pub const DOOR_DECOR: u8 = 5;
pub const DOOR_DECOR_AUTOMATIC: u8 = 6;
const DOOR_ACCESS_COUNT: u8 = 7;

/// AuScDoor::IsDecorDoor (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:4623-4626).
pub fn is_decor_access(access: u8) -> bool {
    matches!(access, DOOR_DECOR | DOOR_DECOR_AUTOMATIC)
}

/// AuScDoor::DOOR_BIT (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:4528-4533).
const DOORBIT_INIT_LOCKED: u8 = 0x01;
/// DOORBIT_RemoteSpacecraft and DOORBIT_RemoteVehicle.
const DOORBIT_REMOTE: u8 = 0x02 | 0x04;

/// GRAVITY (OpenShoresMain@063e763 src/lib/util/audef.h:378-379).
pub const G_NATURAL: u8 = 0;
pub const G_ARTIFICIAL: u8 = 1;

/// Part version from which a silhouette has its margin (AuScSilhouette3d::operator<<, not ReadOld).
pub const SILHOUETTE_MARGIN_SINCE: u8 = 0x0d;
/// Part version from which a door stores its silhouette (AuScDoor::operator<<, OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:11599-11613).
const DOOR_SILHOUETTE_SINCE: u8 = 0x02;
/// Part version from which a lift stores the settings byte after m_Stop, kept first in `LiftBody::extra`.
const LIFT_LEAD_SINCE: u8 = 0x13;
/// Part version from which a turret stores m_Module (AuScTurret::operator<<, OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:20823-20826).
const TURRET_MODULE_SINCE: u8 = 0x01;

/// Whether a door's or landing gear's silhouette at part version `v` has its margin.
pub fn silhouette_has_margin(v: u8) -> bool {
    v >= SILHOUETTE_MARGIN_SINCE
}

/// How many bytes a lift's `extra` starts with before its path segments: the settings byte, from 0x13.
fn lift_lead(v: u8) -> usize {
    usize::from(v >= LIFT_LEAD_SINCE)
}

// ------------------------------------------------------------------ shapes

/// An AuScSilhouette3d as stored (OpenShoresMain@063e763 src/lib/math/auscsilhouette.cpp:305-331): the margin (from part
/// version 0x0D), then for the XY, XZ and YZ planes the max, the min and the image, in the layout of the part's version.
/// `valid` is IsValid (OpenShoresMain@063e763 src/lib/math/auscsilhouette.cpp:16-19): all three images are there.
#[derive(Clone, PartialEq, Debug)]
pub struct Silhouette {
    pub bytes: Bytes,
    pub valid: bool,
}

/// AuScDoor's fields (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:11486-11630). `access` and `door_bits` are
/// the values the game holds after reading: before part version 0x0E they are partly implied by the hull-door flag, the
/// stop name and the locked bit.
#[derive(Clone, PartialEq, Debug)]
pub struct DoorBody {
    /// Empty (and not valid) before part version 0x02, which stored none.
    pub silhouette: Silhouette,
    /// The hull-door flag of the encodings before 0x0E; false from there on.
    pub hull_door: bool,
    /// m_StopName; empty when none.
    pub stop: QStr,
    /// m_OpLoc1 and m_OpLoc2; None when not stored (before 0x06, when stored as zero).
    pub switches: [Option<Vec3>; 2],
    pub access: u8,
    /// m_DoorBits, DOORBIT_*.
    pub door_bits: u8,
    /// The u16 part id after m_Access that the game reads and drops (has-what 0x20, from part version 0x12,
    /// OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:11547-11551).
    pub tail: Option<[u8; 2]>,
}

/// AuScLandingGear (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:12455-12487): a silhouette per state, in file
/// order.
#[derive(Clone, PartialEq, Debug)]
pub struct LandingGearBody {
    pub silhouettes: Vec<(StateId, Silhouette)>,
}

/// A lift's stop: its name and its matrix, column-major.
#[derive(Clone, PartialEq, Debug)]
pub struct LiftStop {
    pub name: QStr,
    pub matrix: [f64; 16],
}

/// AuScLift (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:12819-12894).
#[derive(Clone, PartialEq, Debug)]
pub struct LiftBody {
    /// m_Stop: the stop the lift is at; empty when none.
    pub current_stop: QStr,
    pub stops: Vec<LiftStop>,
    /// m_GravityType; artificial for every lift before part version 0x0F ("broken gravity type", OpenShoresMain@063e763
    /// src/lib/data/designs/auscparts.cpp:12878-12879).
    pub gravity: u8,
    /// m_GravityUp: (0, 0, 1) when not stored or stored as zero (OpenShoresMain@063e763
    /// src/lib/data/designs/auscparts.cpp:12881-12888).
    pub up: Vec3,
    /// Kept as they are: the settings byte after m_Stop (from part version 0x13), then m_PathSegments (has-what 0x20: a
    /// u16 count and each AuScPathSeg), which Finalize rebuilds.
    pub extra: Bytes,
}

/// AuScTurret (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:10006-10062; operator<< at OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:20804-20836).
#[derive(Clone, PartialEq, Debug)]
pub struct TurretBody {
    pub base_axis: Vec3,
    pub base_pivot: Vec3,
    pub base_pivot_max: f32,
    pub base_pivot_min: f32,
    pub gun_axis: Vec3,
    pub gun_emit_loc: Vec3,
    pub gun_emit_vec: Vec3,
    pub gunner_location: Vec3,
    /// The has-what byte without its 0x80 and 0x40 bits: m_GunnerPosition in its low 3 bits (the game keeps only those,
    /// OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:20818), and the others as read.
    pub gunner_position: u8,
    pub gun_pivot: Vec3,
    pub gun_pivot_max: f32,
    pub gun_pivot_min: f32,
    /// m_Module, a COMMODITYID; None before part version 0x01, which stored none.
    pub module: Option<u16>,
    /// m_GunnerFacing (0x80); None when not stored, which the game reads as m_GunnerLocation.
    pub gunner_facing: Option<Vec3>,
    /// m_GunSightLoc (0x40); None when not stored, which the game reads as m_GunEmitLoc.
    pub gun_sight_loc: Option<Vec3>,
}

/// The fields after a state part's meshes, by its type.
pub enum StateFields {
    Door(DoorBody),
    Gear(LandingGearBody),
    Lift(LiftBody),
    Turret(TurretBody),
}

// ------------------------------------------------------------------ shared pieces

fn is_zero(q: &Vec3) -> bool {
    *q == [0.0; 3]
}

/// The empty silhouette a default-constructed AuScSilhouette3d holds (OpenShoresMain@063e763
/// src/lib/math/auscsilhouette.h:34-43: margin and every extent 0, every QImage null), as the layout with or without a
/// margin writes it. IsValid is false for it.
///
/// The game rebuilds an invalid door or gear silhouette from the part's state meshes:
/// - at Finalize: AuScDesign::FinalizeDesign (OpenShoresMain@063e763 src/lib/data/designs/auscdesign.cpp:2814-2837) calls
///   AuScParts::RefreshObstructionsCacheForFinalize (OpenShoresMain@063e763
///   src/lib/data/designs/auscparts.cpp:4771-4784), and with it each part's RefreshObstructionsCacheIfNeeded. AuScDoor's
///   (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:11815-11821) rebuilds when its silhouette isn't valid;
///   AuScLandingGear's (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:12615-12628) rebuilds every state when any
///   stored one isn't (with none stored, nothing is rebuilt);
/// - at Refresh Obstructions, the designer bar's action (OpenShoresMain@063e763
///   src/lib/designer/core/audesignerbar.cpp:90-98): every part, whatever it holds. A door from its Closed mesh
///   (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:11805-11813), one without a Closed state keeping what it
///   has, and landing gear from every state mesh (OpenShoresMain@063e763
///   src/lib/data/designs/auscparts.cpp:12606-12613).
pub fn invalid_silhouette(with_margin: bool) -> Silhouette {
    let mut w = Writer::new();
    if with_margin {
        w.f32(0.0);
    }
    for _plane in 0..3 {
        w.f64(0.0);
        w.f64(0.0);
        w.qimage(None);
    }
    Silhouette { bytes: w.buf.into(), valid: false }
}

fn read_silhouette(r: &mut Reader, with_margin: bool) -> Result<Silhouette, SohError> {
    let start = r.pos;
    if with_margin {
        r.f32()?;
    }
    let mut valid = true;
    for _plane in 0..3 {
        r.f64()?;
        r.f64()?;
        valid &= r.qimage()?.is_some();
    }
    Ok(Silhouette { bytes: r.since(start).into(), valid })
}

/// Where a door's silhouette starts in the bytes after its state meshes; None before part version 0x02, which stored none.
pub fn door_silhouette_start(v: u8) -> Option<usize> {
    (v >= DOOR_SILHOUETTE_SINCE).then_some(0)
}

/// Where landing gear keeps its silhouettes: each one's state and start, and where the last ends.
pub struct GearSilhouettes {
    pub entries: Vec<(StateId, usize)>,
    pub end: usize,
}

/// Where each silhouette of landing gear starts in the bytes after its state meshes, with its state, in file order
/// (AuScLandingGear::operator<<, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:12467-12487).
pub fn gear_silhouette_starts(rest: &[u8], v: u8) -> Result<GearSilhouettes, SohError> {
    let mut r = Reader::new(rest);
    let n = r.u8()?;
    let entries = (0..n)
        .map(|_| {
            let state = StateId(r.u8()?);
            let at = r.pos;
            silhouette3d(&mut r, silhouette_has_margin(v))?;
            Ok((state, at))
        })
        .collect::<Result<_, SohError>>()?;
    Ok(GearSilhouettes { entries, end: r.pos })
}

/// Writes a silhouette's bytes once they are checked to be one whole silhouette in the layout asked for.
fn write_silhouette(w: &mut Writer, s: &Silhouette, with_margin: bool, what: &str) -> Result<(), SohError> {
    let mut r = Reader::new(&s.bytes);
    silhouette3d(&mut r, with_margin).map_err(|e| SohError::new(format!("{what}: the silhouette's bytes don't decode ({})", e.message)))?;
    if r.pos != s.bytes.len() {
        return Err(SohError::new(format!("{what}: {} bytes follow the silhouette in its bytes", s.bytes.len() - r.pos)));
    }
    w.raw(&s.bytes);
    Ok(())
}

/// Refuses bytes after the fields a layout defines.
fn at_end(r: &Reader, what: &str) -> Result<(), SohError> {
    match r.data.len() - r.pos {
        0 => Ok(()),
        n => Err(SohError::new(format!("{n} bytes follow the {what}'s fields"))),
    }
}

/// A part's state body, refused by name when it isn't of this type or has none.
fn state_body(p: &Part, ty: u8) -> Result<&Arc<StateBody>, SohError> {
    if p.ty != ty {
        return Err(SohError::new(format!("{} is not a {}", describe_part(p), part_type_name(ty))));
    }
    match &p.body {
        PartBody::State(s) => Ok(s),
        _ => Err(SohError::new(format!("{} has no state-part body", describe_part(p)))),
    }
}

/// The part's fields, decoded once.
fn decoded(p: &Part, ty: u8, f: fn(&[u8], u8) -> Result<StateFields, SohError>) -> Result<&StateFields, SohError> {
    let s = state_body(p, ty)?;
    let memo = &p.memo.get_or_init(Box::default).state;
    if let Some(x) = memo.get() {
        return Ok(x);
    }
    let x = f(&s.rest, body_version(p)).map_err(|e| SohError { message: format!("{}: {}", describe_part(p), e.message), ..e })?;
    Ok(memo.get_or_init(|| x))
}

/// The part with these state meshes and the fields `f` writes after them, at its own version. Its fields are kept as
/// they were given only when they are asked for again: what a version doesn't hold is gone.
fn encoded(p: &Part, ty: u8, current: StateId, meshes: Box<[StateMesh]>, f: impl FnOnce(&mut Writer, u8, &str) -> Result<(), SohError>) -> Result<Part, SohError> {
    let old = state_body(p, ty)?;
    let what = describe_part(p);
    if meshes.len() > 0xff {
        return Err(SohError::new(format!("{what}: {} state meshes (at most 255)", meshes.len())));
    }
    let meshes = meshes.into_vec().into_iter().map(|m| StateMesh { mesh: as_stored(&m.mesh), ..m }).collect();
    let mut w = Writer::new();
    f(&mut w, body_version(p), &what)?;
    Ok(p.with_body(PartBody::State(Arc::new(StateBody { current, meshes, rest: kept_bytes(&old.rest, w.buf), memo: OnceLock::new() }))))
}

/// A mesh as a state part's body gives it back, since the TypeScript core keeps that body as its bytes: UVs as the
/// file's f32s, an empty trailer or attribute block as the byte 0, no edges on a triangle or a quad, no hints. The very
/// mesh when it is so already, as every one read from a file is.
pub fn as_stored(m: &Arc<Mesh>) -> Arc<Mesh> {
    let empty_trailer = m.trail.as_ref().is_some_and(|t| t.at.windows(2).any(|w| w[0] == w[1]));
    let empty_block = m.attrs.at.windows(2).any(|w| w[0] == w[1]);
    let stray_edges = m.edges.is_some() && (0..m.faces()).any(|f| m.kind(f) != 3 && !m.face_edges(f).is_empty());
    let wide = matches!(m.uv, Uvs::F64(_));
    if !(empty_trailer || empty_block || stray_edges || wide || m.hints.is_some()) {
        return m.clone();
    }
    let mut c = Columns::of(m);
    c.hints = None;
    if wide {
        c.uv = m.uv.map(|uv| uv.map(|x| f64::from(x as f32)));
    }
    if empty_trailer {
        c.set_trailers((0..m.corners_len() as u32).filter(|&k| m.trailer(k).is_empty()).map(|k| (k, &[0][..])));
    }
    if empty_block {
        c.set_attrs((0..m.faces()).filter(|&f| m.attr(f).is_empty()).map(|f| (f, &[0][..])));
    }
    if stray_edges {
        let (mut start, mut seg) = (vec![0], Vec::new());
        for f in 0..m.faces() {
            if m.kind(f) == 3 {
                seg.extend_from_slice(m.face_edges(f));
            }
            start.push(seg.len() as u32);
        }
        c.edges = (!seg.is_empty()).then(|| Arc::new(Edges { start: start.into(), seg: seg.into() }));
    }
    c.finish(Some(m))
}

fn hex(v: u8) -> String {
    format!("0x{v:02x}")
}

// ------------------------------------------------------------------ doors

/// An access the game keeps: from DOOR_ACCESS_Count up it reads DOOR_Standard (OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:11553-11554, 11595-11596).
fn known_access(access: u8) -> u8 {
    if access >= DOOR_ACCESS_COUNT { DOOR_STANDARD } else { access }
}

/// A door's access as the 0x06 to 0x0D layout implies it from the hull-door flag and the stop name
/// (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:11559-11572).
fn implied_access(hull_door: bool, stop: &[u16]) -> u8 {
    match (hull_door, stop.is_empty()) {
        (true, false) => DOOR_HULL_LIFT,
        (true, true) => DOOR_HULL,
        (false, false) => DOOR_LIFT,
        (false, true) => DOOR_AUTOMATIC,
    }
}

/// The remote bits a hull door gets when read from a layout before 0x0E (OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:11601-11602, 11627-11628).
fn implied_remote(access: u8) -> u8 {
    if matches!(access, DOOR_HULL | DOOR_HULL_LIFT) { DOORBIT_REMOTE } else { 0 }
}

fn point_at(r: &mut Reader, there: bool) -> Result<Option<Vec3>, SohError> {
    there.then(|| r.point()).transpose()
}

fn name_at(r: &mut Reader, there: bool) -> Result<QStr, SohError> {
    Ok(if there { r.qstring()?.unwrap_or_default() } else { QStr::default() })
}

/// AuScDoor::operator<< (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:11521-11630), after the state meshes:
/// - from 0x0E: the silhouette, has-what, then m_DoorBits (0x01), m_StopName (0x02), m_OpLoc1 (0x04), m_OpLoc2 (0x08) and
///   m_Access (0x10); from 0x12 a u16 part id at 0x20, which the game reads and drops;
/// - 0x06 to 0x0D: the silhouette (its old layout before 0x0D), has-what with the hull-door flag (0x01), the stop name
///   (0x02), the two locations (0x04, 0x08), the access byte (0x10) and the locked flag (0x20, no data); a hull door gets
///   both remote bits, and a stop name makes it a lift door unless the access byte says otherwise;
/// - before 0x06: the old silhouette from 0x02, a hull-door byte from 0x03, both locations from 0x04.
fn read_door(rest: &[u8], v: u8) -> Result<StateFields, SohError> {
    let mut r = Reader::new(rest);
    let silhouette = if v >= DOOR_SILHOUETTE_SINCE { read_silhouette(&mut r, silhouette_has_margin(v))? } else { Silhouette { bytes: Bytes::default(), valid: false } };
    let mut b = DoorBody { silhouette, hull_door: false, stop: QStr::default(), switches: [None; 2], access: DOOR_AUTOMATIC, door_bits: 0, tail: None };
    if v >= 0x0e {
        let has = r.u8()?;
        if has & 0x01 != 0 {
            b.door_bits = r.u8()?;
        }
        b.stop = name_at(&mut r, has & 0x02 != 0)?;
        b.switches = [point_at(&mut r, has & 0x04 != 0)?, point_at(&mut r, has & 0x08 != 0)?];
        if has & 0x10 != 0 {
            b.access = known_access(r.u8()?);
        }
        if v >= 0x12 && has & 0x20 != 0 {
            b.tail = Some([r.u8()?, r.u8()?]);
        }
    } else if v >= 0x06 {
        let has = r.u8()?;
        b.hull_door = has & 0x01 != 0;
        b.stop = name_at(&mut r, has & 0x02 != 0)?;
        b.access = implied_access(b.hull_door, &b.stop);
        b.switches = [point_at(&mut r, has & 0x04 != 0)?, point_at(&mut r, has & 0x08 != 0)?];
        if has & 0x10 != 0 {
            b.access = known_access(r.u8()?);
        }
        if has & 0x20 != 0 {
            b.door_bits |= DOORBIT_INIT_LOCKED;
        }
        b.door_bits |= implied_remote(b.access);
    } else {
        if v >= 0x03 {
            b.hull_door = r.u8()? != 0;
            b.access = implied_access(b.hull_door, &[]);
        }
        if v >= 0x04 {
            // Always stored here; a zero location is the "none" the later layouts leave out.
            b.switches = [r.point()?, r.point()?].map(|q| (!is_zero(&q)).then_some(q));
        }
        b.door_bits |= implied_remote(b.access);
    }
    at_end(&r, "door")?;
    Ok(StateFields::Door(b))
}

pub fn decode_door(p: &Part) -> Result<&DoorBody, SohError> {
    match decoded(p, DOOR, read_door)? {
        StateFields::Door(b) => Ok(b),
        _ => Err(SohError::arg("a door's fields are a door's")),
    }
}

/// The door with these state meshes and fields, at its part version. From 0x0E this is AuScDoor::operator>>
/// (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:11486-11519): each field is stored when it differs from its
/// default, and `tail`, which the game's writer never writes, follows m_Access. Before 0x0E the older layouts are
/// written, with the access byte only when the hull-door flag and stop name don't imply it; what an older layout can't
/// hold is refused.
pub fn encode_door(p: &Part, current: StateId, meshes: Box<[StateMesh]>, b: &DoorBody) -> Result<Part, SohError> {
    encoded(p, DOOR, current, meshes, |w, v, what| {
        let refuse = |why: String| Err(SohError::new(format!("{what}: {why}")));
        let has_names = u8::from(!b.stop.is_empty()) << 1 | u8::from(b.switches[0].is_some()) << 2 | u8::from(b.switches[1].is_some()) << 3;
        let fields = |w: &mut Writer| {
            if !b.stop.is_empty() {
                w.qstring(Some(&b.stop));
            }
            b.switches.iter().flatten().for_each(|q| w.point(q));
        };
        if v >= 0x0e {
            if b.hull_door {
                return refuse("the hull-door flag is stored only before part version 0x0e (set access)".to_owned());
            }
            if b.tail.is_some() && v < 0x12 {
                return refuse(format!("a door tail is 2 bytes, from part version 0x12 (got 2 at {})", hex(v)));
            }
            write_silhouette(w, &b.silhouette, true, what)?;
            w.u8(has_names | u8::from(b.door_bits != 0) | u8::from(b.access != DOOR_AUTOMATIC) << 4 | u8::from(b.tail.is_some()) << 5);
            if b.door_bits != 0 {
                w.u8(b.door_bits);
            }
            fields(w);
            if b.access != DOOR_AUTOMATIC {
                w.u8(b.access);
            }
            w.raw(b.tail.as_ref().map_or(&[], |t| &t[..]));
            return Ok(());
        }
        if b.tail.is_some() {
            return refuse(format!("a door has no tail at part version {}", hex(v)));
        }
        let remote = implied_remote(b.access);
        if v >= 0x06 {
            if b.door_bits & !DOORBIT_INIT_LOCKED != remote {
                return refuse(format!("door bits {} can't be stored at part version {} with access {}", hex(b.door_bits), hex(v), b.access));
            }
            write_silhouette(w, &b.silhouette, silhouette_has_margin(v), what)?;
            let own_access = b.access != implied_access(b.hull_door, &b.stop);
            w.u8(has_names | u8::from(b.hull_door) | u8::from(own_access) << 4 | u8::from(b.door_bits & DOORBIT_INIT_LOCKED != 0) << 5);
            fields(w);
            if own_access {
                w.u8(b.access);
            }
            return Ok(());
        }
        if !b.stop.is_empty() {
            return refuse("a stop name is stored from part version 0x06".to_owned());
        }
        if b.hull_door && v < 0x03 {
            return refuse("the hull-door flag is stored from part version 0x03".to_owned());
        }
        if b.access != implied_access(b.hull_door, &[]) {
            return refuse(format!("access {} can't be stored at part version {}", b.access, hex(v)));
        }
        if b.door_bits != remote {
            return refuse(format!("door bits {} can't be stored at part version {}", hex(b.door_bits), hex(v)));
        }
        if v >= DOOR_SILHOUETTE_SINCE {
            write_silhouette(w, &b.silhouette, false, what)?;
        } else if !b.silhouette.bytes.is_empty() {
            return refuse("a silhouette is stored from part version 0x02".to_owned());
        }
        if v >= 0x03 {
            w.u8(u8::from(b.hull_door));
        }
        if v >= 0x04 {
            b.switches.iter().for_each(|q| w.point(&q.unwrap_or_default()));
        } else if b.switches.iter().any(Option::is_some) {
            return refuse("switch locations are stored from part version 0x04".to_owned());
        }
        Ok(())
    })
}

// ------------------------------------------------------------------ landing gear

/// AuScLandingGear::operator<< (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:12467-12487), after the state
/// meshes: a count, then each state's id and its silhouette.
fn read_landing_gear(rest: &[u8], v: u8) -> Result<StateFields, SohError> {
    let mut r = Reader::new(rest);
    let silhouettes = (0..r.u8()?).map(|_| Ok((StateId(r.u8()?), read_silhouette(&mut r, silhouette_has_margin(v))?))).collect::<Result<_, SohError>>()?;
    at_end(&r, "landing gear")?;
    Ok(StateFields::Gear(LandingGearBody { silhouettes }))
}

pub fn decode_landing_gear(p: &Part) -> Result<&LandingGearBody, SohError> {
    match decoded(p, LANDING_GEAR, read_landing_gear)? {
        StateFields::Gear(b) => Ok(b),
        _ => Err(SohError::arg("landing gear's fields are landing gear's")),
    }
}

/// AuScLandingGear::operator>> (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:12455-12465).
pub fn encode_landing_gear(p: &Part, current: StateId, meshes: Box<[StateMesh]>, b: &LandingGearBody) -> Result<Part, SohError> {
    encoded(p, LANDING_GEAR, current, meshes, |w, v, what| {
        let n = u8::try_from(b.silhouettes.len()).map_err(|_| SohError::new(format!("{what}: {} silhouettes (at most 255)", b.silhouettes.len())))?;
        w.u8(n);
        for (state, s) in &b.silhouettes {
            w.u8(state.0);
            write_silhouette(w, s, silhouette_has_margin(v), what)?;
        }
        Ok(())
    })
}

// ------------------------------------------------------------------ lifts

/// AuMatrix4x4::operator>> (OpenShoresMain@063e763 src/lib/math/aumatrix4x4.cpp:71-121): 0 for the identity; otherwise
/// has-what (a bit for each of C[3], C[7] and C[11] to C[15] that isn't zero), then C[0] to C[15] with those left out that
/// aren't stored.
fn write_matrix(w: &mut Writer, m: &[f64; 16], what: impl FnOnce() -> String) -> Result<(), SohError> {
    if *m == crate::model::mat4::identity() {
        w.u8(0);
        return Ok(());
    }
    const OPTIONAL: [usize; 7] = [3, 7, 11, 12, 13, 14, 15];
    let has = OPTIONAL.iter().enumerate().fold(0u8, |has, (bit, &i)| has | u8::from(m[i] != 0.0) << bit);
    // The game would write a 0 here and then the elements, which it reads back as the identity and a misaligned stream.
    if has == 0 {
        return Err(SohError::new(format!("{}: a matrix whose fourth row and translation are all zero can't be stored", what())));
    }
    w.u8(has);
    for (i, x) in m.iter().enumerate() {
        if OPTIONAL.iter().position(|&o| o == i).is_none_or(|bit| has >> bit & 1 == 1) {
            w.f64(*x);
        }
    }
    Ok(())
}

/// AuScPathSegList (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:299-325): a u16 count, then each AuScPathSeg
/// (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:113-159): has-what, m_Cost (0x01), m_LiftId (0x02), m_Seg (its
/// two points), m_Stop1 (0x04) and m_Stop2 (0x08). Gives where each segment's two points start.
fn skip_path_segments(r: &mut Reader) -> Result<Vec<usize>, SohError> {
    (0..r.u16()?)
        .map(|_| {
            let has = r.u8()?;
            for _ in 0..(has & 0x03).count_ones() {
                r.u16()?;
            }
            let at = r.pos;
            // A number at a time, so a refusal names the one that is cut off.
            r.point()?;
            r.point()?;
            for _ in 0..(has & 0x0c).count_ones() {
                r.qstring()?;
            }
            Ok(at)
        })
        .collect()
}

/// Where the path segments in a lift's `extra` keep their points: the place of each segment's two points (48 bytes, start
/// then end). `v` is the lift's part version.
pub fn lift_segment_points(extra: &[u8], v: u8) -> Result<Vec<usize>, SohError> {
    let lead = lift_lead(v);
    if extra.len() <= lead {
        return Ok(vec![]);
    }
    let mut r = Reader { data: extra, pos: lead };
    let at = skip_path_segments(&mut r)?;
    if r.pos != extra.len() {
        return Err(SohError::new(format!("{} bytes follow the lift's path segments", extra.len() - r.pos)));
    }
    Ok(at)
}

/// AuScLift::operator<< (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:12849-12894), after the state meshes:
/// m_Stop, a settings byte the game reads and drops (from part version 0x13), has-what (the stop count in its low 5
/// bits), each stop's name and matrix, then m_GravityType (0x80), m_GravityUp (0x40) and m_PathSegments (0x20).
fn read_lift(rest: &[u8], v: u8) -> Result<StateFields, SohError> {
    let mut r = Reader::new(rest);
    let current_stop = r.qstring()?.unwrap_or_default();
    let mut extra = r.bytes(lift_lead(v))?.to_vec();
    let has = r.u8()?;
    let stops = (0..has & 0x1f)
        .map(|_| Ok(LiftStop { name: r.qstring()?.unwrap_or_default(), matrix: decode_matrix(r.matrix()?)? }))
        .collect::<Result<_, SohError>>()?;
    let stored = if has & 0x80 != 0 { r.u8()? } else { G_NATURAL };
    let gravity = if v < 0x0f { G_ARTIFICIAL } else { stored };
    let up = point_at(&mut r, has & 0x40 != 0)?.filter(|u| !is_zero(u)).unwrap_or([0.0, 0.0, 1.0]);
    let at = r.pos;
    if has & 0x20 != 0 {
        skip_path_segments(&mut r)?;
    }
    extra.extend_from_slice(r.since(at));
    at_end(&r, "lift")?;
    Ok(StateFields::Lift(LiftBody { current_stop, stops, gravity, up, extra: extra.into() }))
}

pub fn decode_lift(p: &Part) -> Result<&LiftBody, SohError> {
    match decoded(p, LIFT, read_lift)? {
        StateFields::Lift(b) => Ok(b),
        _ => Err(SohError::arg("a lift's fields are a lift's")),
    }
}

/// The lift with these state meshes and fields, at its part version (AuScLift::operator>>, OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:12819-12847): m_Stop (none as a null QString), the byte `extra` starts with from
/// 0x13 (which the game reads and its writer leaves out), the stops, m_GravityType when not natural (from 0x0F; before,
/// every lift reads as artificial and none is stored), m_GravityUp when not (0, 0, 1), and the rest of `extra` (the path
/// segments) at 0x20.
pub fn encode_lift(p: &Part, current: StateId, meshes: Box<[StateMesh]>, b: &LiftBody) -> Result<Part, SohError> {
    encoded(p, LIFT, current, meshes, |w, v, what| {
        if b.stops.len() > 0x1f {
            return Err(SohError::new(format!("{what}: {} lift stops (at most 31)", b.stops.len())));
        }
        if v < 0x0f && b.gravity != G_ARTIFICIAL {
            return Err(SohError::new(format!("{what}: a lift's gravity type is stored from part version 0x0f (before, it reads as artificial)")));
        }
        let Some((lead, segments)) = b.extra.split_at_checked(lift_lead(v)) else {
            return Err(SohError::new(format!("{what}: a lift at part version {} needs its byte after m_Stop in extra", hex(v))));
        };
        w.qstring((!b.current_stop.is_empty()).then_some(&b.current_stop[..]));
        w.raw(lead);
        let gravity = v >= 0x0f && b.gravity != G_NATURAL;
        let up = b.up != [0.0, 0.0, 1.0];
        w.u8(b.stops.len() as u8 | u8::from(gravity) << 7 | u8::from(up) << 6 | u8::from(!segments.is_empty()) << 5);
        for s in &b.stops {
            w.qstring(Some(&s.name));
            write_matrix(w, &s.matrix, || format!("{what}, stop {}", stringify(&string_value(&s.name), None)))?;
        }
        if gravity {
            w.u8(b.gravity);
        }
        if up {
            w.point(&b.up);
        }
        if !segments.is_empty() {
            let mut r = Reader::new(segments);
            skip_path_segments(&mut r)?;
            if r.pos != segments.len() {
                return Err(SohError::new(format!("{what}: {} bytes follow the lift's path segments in extra", segments.len() - r.pos)));
            }
            w.raw(segments);
        }
        Ok(())
    })
}

// ------------------------------------------------------------------ turrets

/// AuScTurret::operator<< (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:20804-20836), after the state meshes:
/// m_BaseAxis, m_BasePivot, the base pivot max and min, m_GunAxis, m_GunEmitLoc, m_GunEmitVec, m_GunnerLocation, has-what
/// (m_GunnerPosition in its low bits), m_GunPivot, the gun pivot max and min, m_Module (from part version 0x01),
/// m_GunnerFacing (0x80) and m_GunSightLoc (0x40).
fn read_turret(rest: &[u8], v: u8) -> Result<StateFields, SohError> {
    let mut r = Reader::new(rest);
    let (base_axis, base_pivot, base_pivot_max, base_pivot_min) = (r.point()?, r.point()?, r.f32()?, r.f32()?);
    let (gun_axis, gun_emit_loc, gun_emit_vec, gunner_location) = (r.point()?, r.point()?, r.point()?, r.point()?);
    let has = r.u8()?;
    let (gun_pivot, gun_pivot_max, gun_pivot_min) = (r.point()?, r.f32()?, r.f32()?);
    let module = (v >= TURRET_MODULE_SINCE).then(|| r.u16()).transpose()?;
    let gunner_facing = point_at(&mut r, has & 0x80 != 0)?;
    let gun_sight_loc = point_at(&mut r, has & 0x40 != 0)?;
    at_end(&r, "turret")?;
    Ok(StateFields::Turret(TurretBody {
        base_axis,
        base_pivot,
        base_pivot_max,
        base_pivot_min,
        gun_axis,
        gun_emit_loc,
        gun_emit_vec,
        gunner_location,
        gunner_position: has & 0x3f,
        gun_pivot,
        gun_pivot_max,
        gun_pivot_min,
        module,
        gunner_facing,
        gun_sight_loc,
    }))
}

pub fn decode_turret(p: &Part) -> Result<&TurretBody, SohError> {
    match decoded(p, TURRET, read_turret)? {
        StateFields::Turret(b) => Ok(b),
        _ => Err(SohError::arg("a turret's fields are a turret's")),
    }
}

/// The turret with these state meshes and fields, at its part version (AuScTurret::operator>>, OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:20775-20802): m_Module is written from part version 0x01 (the game's writer always
/// stores it, at its own version).
pub fn encode_turret(p: &Part, current: StateId, meshes: Box<[StateMesh]>, b: &TurretBody) -> Result<Part, SohError> {
    encoded(p, TURRET, current, meshes, |w, v, what| {
        if b.gunner_position > 0x3f {
            return Err(SohError::new(format!("{what}: gunner position {} doesn't fit has-what's low 6 bits", b.gunner_position)));
        }
        if (v >= TURRET_MODULE_SINCE) != b.module.is_some() {
            let got = if b.module.is_some() { "one" } else { "none" };
            return Err(SohError::new(format!("{what}: a turret stores m_Module from part version 0x01 (got {got} at {})", hex(v))));
        }
        w.point(&b.base_axis);
        w.point(&b.base_pivot);
        w.f32(b.base_pivot_max);
        w.f32(b.base_pivot_min);
        w.point(&b.gun_axis);
        w.point(&b.gun_emit_loc);
        w.point(&b.gun_emit_vec);
        w.point(&b.gunner_location);
        w.u8(b.gunner_position | u8::from(b.gunner_facing.is_some()) << 7 | u8::from(b.gun_sight_loc.is_some()) << 6);
        w.point(&b.gun_pivot);
        w.f32(b.gun_pivot_max);
        w.f32(b.gun_pivot_min);
        if let Some(m) = b.module {
            w.u16(m);
        }
        b.gunner_facing.iter().chain(&b.gun_sight_loc).for_each(|q| w.point(q));
        Ok(())
    })
}

// ------------------------------------------------------------------ any state part

/// The state body of a part whose fields decode as its type has them; None for every other type and for a part without
/// a state body.
pub fn decode_state_meshes(p: &Part) -> Result<Option<&Arc<StateBody>>, SohError> {
    let PartBody::State(s) = &p.body else { return Ok(None) };
    match p.ty {
        DOOR => decode_door(p).map(|_| Some(s)),
        LANDING_GEAR => decode_landing_gear(p).map(|_| Some(s)),
        LIFT => decode_lift(p).map(|_| Some(s)),
        TURRET => decode_turret(p).map(|_| Some(s)),
        _ => Ok(None),
    }
}

/// The part with its state meshes replaced by `meshes` (same states, same order) and every other field as it was.
/// `reshaped` names the states whose geometry changed (not only face attributes): a door's silhouette is built from its
/// Closed mesh (AuScDoor::RefreshObstructionsCache, OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:11805-11813), so a reshaped Closed state gets an invalid one (from part version
/// 0x02; before, a door stores none); landing gear's are built from every state mesh (OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:12606-12613), so a reshaped state's stored silhouette is made invalid. The game
/// rebuilds an invalid one (see `invalid_silhouette`). Lifts and turrets store none.
pub fn with_state_meshes(p: &Part, meshes: Box<[StateMesh]>, reshaped: &[StateId]) -> Result<Part, SohError> {
    let v = body_version(p);
    let current = |ty| state_body(p, ty).map(|s| s.current);
    match p.ty {
        DOOR => {
            let mut b = decode_door(p)?.clone();
            if reshaped.contains(&DOOR_CLOSED) && v >= DOOR_SILHOUETTE_SINCE {
                b.silhouette = invalid_silhouette(silhouette_has_margin(v));
            }
            encode_door(p, current(DOOR)?, meshes, &b)
        }
        LANDING_GEAR => {
            let mut b = decode_landing_gear(p)?.clone();
            for (_, s) in b.silhouettes.iter_mut().filter(|(state, _)| reshaped.contains(state)) {
                *s = invalid_silhouette(silhouette_has_margin(v));
            }
            encode_landing_gear(p, current(LANDING_GEAR)?, meshes, &b)
        }
        LIFT => encode_lift(p, current(LIFT)?, meshes, decode_lift(p)?),
        TURRET => encode_turret(p, current(TURRET)?, meshes, decode_turret(p)?),
        _ => Err(SohError::new(format!("{} has no state meshes", describe_part(p)))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::bodies::{door_fields, lift_body};
    use crate::model::testing::*;

    const PNG: [u8; 20] = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82];
    const S1: Vec3 = [1.5, -2.25, 4.0];
    const S2: Vec3 = [-3.0, 0.5, 6.125];

    /// A silhouette with or without its images.
    fn sil(w: &mut Writer, margin: bool, valid: bool) {
        if margin {
            w.f32(3.25);
        }
        for i in 0..3 {
            w.f64(10.0 + f64::from(i));
            w.f64(-10.0 - f64::from(i));
            if valid { w.raw(&[0, 0, 0, 1]); w.raw(&PNG) } else { w.raw(&[0; 4]) }
        }
    }
    fn u16s(s: &str) -> QStr {
        s.encode_utf16().collect()
    }
    fn door(v: u8, f: impl FnOnce(&mut Writer)) -> Part {
        let p = state_part(DOOR, v, 0, &[0, 10], &wrote(f));
        assert_eq!(fields(&reread(&p)), fields(&p), "the format's reader slices a door 0x{v:x} alike");
        p
    }
    /// The body with its own fields written again.
    fn again(p: &Part) -> Part {
        let PartBody::State(s) = &p.body else { panic!("no state part") };
        let m = s.meshes.clone();
        match p.ty {
            DOOR => encode_door(p, s.current, m, decode_door(p).unwrap()),
            LANDING_GEAR => encode_landing_gear(p, s.current, m, decode_landing_gear(p).unwrap()),
            LIFT => encode_lift(p, s.current, m, decode_lift(p).unwrap()),
            _ => encode_turret(p, s.current, m, decode_turret(p).unwrap()),
        }
        .unwrap()
    }
    fn round_trips(p: &Part) {
        assert!(part_bytes(&again(p)) == part_bytes(p), "{} at version 0x{:x}", p.ty, body_version(p));
    }

    #[test]
    fn a_door_is_read_at_every_version_the_game_wrote() {
        // Version, its bytes, then: hull door, stop, switches, access, door bits.
        type Case = (Part, bool, &'static str, [Option<Vec3>; 2], u8, u8);
        let cases: [Case; 7] = [
            (door(0x02, |w| sil(w, false, true)), false, "", [None, None], 0, 0),
            (door(0x03, |w| { sil(w, false, false); w.u8(1) }), true, "", [None, None], 4, 6),
            (door(0x05, |w| { sil(w, false, true); w.u8(0); w.point(&S1); w.point(&[0.0; 3]) }), false, "", [Some(S1), None], 0, 0),
            // Hull flag, stop name, first switch and the locked flag: a hull lift door, locked, answering remotes.
            (door(0x06, |w| { sil(w, false, true); w.u8(0x27); w.qstring(Some(&u16s("Deck 2"))); w.point(&S1) }), true, "Deck 2", [Some(S1), None], 3, 7),
            // An access byte that overrides what the name implies.
            (door(0x0d, |w| { sil(w, true, true); w.u8(0x1a); w.qstring(Some(&u16s("Top"))); w.point(&S2); w.u8(1) }), false, "Top", [None, Some(S2)], 1, 0),
            (door(0x0e, |w| { sil(w, true, false); w.u8(0x1f); w.u8(5); w.qstring(Some(&u16s("Bay"))); w.point(&S1); w.point(&S2); w.u8(2) }), false, "Bay", [Some(S1), Some(S2)], 2, 5),
            (door(0x12, |w| { sil(w, true, true); w.u8(0x20); w.u16(0x1234) }), false, "", [None, None], 0, 0),
        ];
        for (p, hull, stop, switches, access, bits) in &cases {
            let b = decode_door(p).unwrap();
            assert_eq!((b.hull_door, &b.stop, &b.switches, b.access, b.door_bits), (*hull, &u16s(stop), switches, *access, *bits), "0x{:x}", body_version(p));
            assert_eq!(door_fields(p), (&b.stop[..], b.access));
            round_trips(p);
        }
        assert_eq!(cases.each_ref().map(|c| decode_door(&c.0).unwrap().silhouette.valid), [true, false, true, true, true, false, true]);
        assert_eq!(decode_door(&cases[6].0).unwrap().tail, Some([0x12, 0x34]));
        // Before 0x02 a door stores no silhouette.
        assert!(decode_door(&door(0x01, |_| ())).unwrap().silhouette.bytes.is_empty());
    }

    #[test]
    fn an_access_of_7_or_more_reads_as_standard() {
        let at = |v: u8, access: u8, has: u8| door(v, |w| { sil(w, v >= 0x0d, true); w.u8(has); w.u8(access) });
        assert_eq!(decode_door(&at(0x11, 6, 0x10)).unwrap().access, DOOR_DECOR_AUTOMATIC);
        for v in [0x0c, 0x0d, 0x11] {
            for a in [7, 9, 255] {
                assert_eq!(decode_door(&at(v, a, 0x10)).unwrap().access, DOOR_STANDARD);
            }
        }
        // Before 0x0E a hull flag gives the remote bits only when the access, once read, is a hull's.
        let b = decode_door(&at(0x0d, 9, 0x11)).unwrap().clone();
        assert_eq!((b.access, b.door_bits), (DOOR_STANDARD, 0));
    }

    #[test]
    fn a_body_cut_short_or_too_long_is_refused_by_name() {
        let p = door(0x0e, |w| { sil(w, true, true); w.u8(2); w.qstring(Some(&u16s("Bay"))) });
        let of = |ty: u8, rest: &[u8]| state_part(ty, 0x0e, 0, &[0, 10], rest);
        let b = fields(&p).to_vec();
        for n in 0..b.len() {
            assert!(said(decode_door(&of(DOOR, &b[..n]))).starts_with("part 9 (Door, type 6): "), "{n} bytes");
        }
        assert_eq!(said(decode_door(&of(DOOR, &[&b[..], &[0]].concat()))), "part 9 (Door, type 6): 1 bytes follow the door's fields");
        assert!(said(decode_door(&of(LIFT, &b))).contains("is not a Door"));
        assert!(said(decode_turret(&listed(4, 0x11, &[]))).contains("is not a"));
    }

    #[test]
    fn a_door_refuses_what_its_version_cannot_hold() {
        let m = || state_boxes(&[0, 10]);
        let p = door(0x11, |w| { sil(w, true, true); w.u8(0) });
        let b = decode_door(&p).unwrap().clone();
        let put = |p: &Part, b: DoorBody| encode_door(p, DOOR_CLOSED, m(), &b);
        let q = put(&p, DoorBody { switches: [Some(S1), None], access: 1, stop: u16s("Deck"), ..b.clone() }).unwrap();
        let back = decode_door(&q).unwrap();
        assert_eq!((back.switches, back.access, &back.stop), ([Some(S1), None], 1, &u16s("Deck")));
        assert!(put(&p, DoorBody { hull_door: true, ..b.clone() }).is_err());
        let short = Silhouette { bytes: wrote(|w| sil(w, false, true)).into(), valid: true };
        assert!(put(&p, DoorBody { silhouette: short, ..b }).is_err());
        let old = door(0x05, |w| { sil(w, false, true); w.u8(0); w.point(&[0.0; 3]); w.point(&[0.0; 3]) });
        let o = decode_door(&old).unwrap().clone();
        assert!(put(&old, DoorBody { stop: u16s("Deck"), ..o.clone() }).is_err() && put(&old, DoorBody { access: 1, ..o.clone() }).is_err());
        assert_eq!(decode_door(&put(&old, DoorBody { switches: [None, Some(S2)], ..o }).unwrap()).unwrap().switches, [None, Some(S2)]);
    }

    #[test]
    fn landing_gear_holds_a_silhouette_a_state() {
        for v in [0x0c, 0x0e] {
            let rest = wrote(|w| { w.u8(2); w.u8(0); sil(w, v >= 0x0d, true); w.u8(10); sil(w, v >= 0x0d, false) });
            let p = state_part(LANDING_GEAR, v, 10, &[0, 10], &rest);
            assert_eq!(fields(&reread(&p)), rest);
            let b = decode_landing_gear(&p).unwrap();
            assert_eq!(b.silhouettes.iter().map(|(s, x)| (s.0, x.valid)).collect::<Vec<_>>(), [(0, true), (10, false)]);
            assert_eq!(b.silhouettes[0].1.bytes[..], wrote(|w| sil(w, v >= 0x0d, true)));
            round_trips(&p);
            // A state whose shape changed has its silhouette made invalid, and no other.
            let q = with_state_meshes(&p, state_boxes(&[0, 10]), &[GEAR_EXTENDED]).unwrap();
            let c = decode_landing_gear(&q).unwrap();
            assert!(c.silhouettes[0].1 == invalid_silhouette(v >= 0x0d) && c.silhouettes[1] == b.silhouettes[1]);
        }
        round_trips(&state_part(LANDING_GEAR, 0x11, 0, &[], &[0]));
    }

    #[test]
    fn a_doors_silhouette_goes_with_its_closed_shape_alone() {
        let p = door(0x11, |w| { sil(w, true, true); w.u8(0) });
        let valid = |reshaped: &[StateId]| decode_door(&with_state_meshes(&p, state_boxes(&[0, 10]), reshaped).unwrap()).unwrap().silhouette.valid;
        assert_eq!((valid(&[]), valid(&[DOOR_OPEN]), valid(&[DOOR_CLOSED])), (true, true, false));
        // Before 0x02 a door has none to make invalid.
        let old = door(0x01, |_| ());
        assert!(fields(&with_state_meshes(&old, state_boxes(&[0, 10]), &[DOOR_CLOSED]).unwrap()).is_empty());
        assert!(said(with_state_meshes(&listed(4, 0x11, &[]), [].into(), &[])).ends_with("has no state meshes"));
    }

    #[test]
    fn a_lift_is_read_at_every_version_the_game_wrote() {
        let ident = |w: &mut Writer, t: &Vec3| {
            // As AuMatrix4x4::operator>> stores it: 0 for the identity; else C[12] to C[14] only where they aren't zero,
            // and C[15].
            if *t == [0.0; 3] {
                return w.u8(0);
            }
            w.u8(0x40 | u8::from(t[0] != 0.0) << 3 | u8::from(t[1] != 0.0) << 4 | u8::from(t[2] != 0.0) << 5);
            [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0].into_iter().chain(t.iter().copied().filter(|x| *x != 0.0)).chain([1.0]).for_each(|x| w.f64(x));
        };
        let lift = |v: u8, f: &dyn Fn(&mut Writer)| {
            let p = state_part(LIFT, v, 0, &[0, 1, 3], &wrote(f));
            assert_eq!(fields(&reread(&p)), fields(&p));
            round_trips(&p);
            p
        };
        let p = lift(0x0e, &|w| { w.qstring(Some(&u16s("Lower"))); w.u8(0x42); w.qstring(Some(&u16s("Lower"))); ident(w, &[0.0; 3]); w.qstring(Some(&u16s("Upper"))); ident(w, &[0.0, 0.0, 12.0]); w.point(&[0.0, 1.0, 0.0]) });
        let b = decode_lift(&p).unwrap();
        // Before 0x0F every lift's gravity reads as artificial.
        assert_eq!((&b.current_stop, b.gravity, b.up, b.extra.len()), (&u16s("Lower"), G_ARTIFICIAL, [0.0, 1.0, 0.0], 0));
        assert_eq!(b.stops[1].name, u16s("Upper"));
        assert_eq!(b.stops[1].matrix, [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 12.0, 1.0]);
        assert!(lift_body(&p).is_some_and(|x| x == b));
        // Another gravity can't be stored there.
        assert!(encode_lift(&p, LIFT_CAR, state_boxes(&[0]), &LiftBody { gravity: G_NATURAL, ..b.clone() }).is_err());

        let segments = |w: &mut Writer| { w.u16(1); w.u8(5); w.u16(7); w.point(&[0.0; 3]); w.point(&[0.0, 0.0, 12.0]); w.qstring(Some(&u16s("Only"))) };
        let p = lift(0x0f, &|w| { w.qstring(None); w.u8(0xa1); w.qstring(Some(&u16s("Only"))); ident(w, &[2.0, 3.0, 4.0]); w.u8(1); segments(w) });
        let b = decode_lift(&p).unwrap();
        assert_eq!((b.current_stop.len(), b.gravity, b.up, &b.stops[0].matrix[12..]), (0, G_ARTIFICIAL, [0.0, 0.0, 1.0], &[2.0, 3.0, 4.0, 1.0][..]));
        // The segment's points come after the count, its has-what byte and its cost.
        assert_eq!(lift_segment_points(&b.extra, 0x0f), Ok(vec![5]));
        assert_eq!(said(lift_segment_points(&b.extra[..40], 0x0f)), "the data ends early, at offset 37");
        assert_eq!(said(lift_segment_points(&[&b.extra[..], &[0; 3]].concat(), 0x0f)), "3 bytes follow the lift's path segments");

        let p = lift(0x13, &|w| { w.qstring(Some(&u16s("A"))); w.u8(0x5a); w.u8(0) });
        let b = decode_lift(&p).unwrap();
        assert_eq!((&b.extra[..], b.gravity), (&[0x5a][..], G_NATURAL));
        // The game takes no matrix without a corner scale, and no lift a byte short.
        let flat = LiftStop { name: u16s("Z"), matrix: [0.0; 16] };
        assert!(encode_lift(&p, LIFT_CAR, state_boxes(&[0]), &LiftBody { stops: vec![flat], ..b.clone() }).is_err());
        assert!(encode_lift(&p, LIFT_CAR, state_boxes(&[0]), &LiftBody { extra: [].into(), ..b.clone() }).is_err());
        assert!(said(encode_lift(&p, LIFT_CAR, state_boxes(&[0]), &LiftBody { stops: vec![LiftStop { name: u16s("Z"), matrix: decode_lift(&p).map(|_| crate::model::mat4::identity()).unwrap() }; 32], ..b.clone() })).ends_with("32 lift stops (at most 31)"));
        let q = encode_lift(&p, LIFT_CAR, state_boxes(&[0]), &LiftBody { gravity: G_ARTIFICIAL, up: [1.0, 0.0, 0.0], ..b.clone() }).unwrap();
        assert_eq!(decode_lift(&q).map(|b| (b.gravity, b.up)), Ok((G_ARTIFICIAL, [1.0, 0.0, 0.0])));
    }

    fn turret() -> Part {
        let rest = wrote(|w| {
            [[0.0, 0.0, 1.0], [12.0, 22.0, 5.0]].iter().for_each(|q| w.point(q));
            w.f32(1.5);
            w.f32(-0.25);
            [[1.0, 0.0, 0.0], [12.25, 29.0, 8.5], [0.0, 1.0, 0.0], [3.0, -4.0, 2.0]].iter().for_each(|q| w.point(q));
            w.u8(2);
            w.point(&[12.0, 22.5, 8.0]);
            w.f32(0.75);
            w.f32(-0.5);
            w.u16(247);
        });
        state_part(TURRET, 0x11, 1, &[0, 1, 2, 3], &rest)
    }
    fn put(p: &Part, b: TurretBody) -> Result<Part, SohError> {
        encode_turret(p, StateId(1), state_boxes(&[0, 1, 2, 3]), &b)
    }

    #[test]
    fn a_turrets_facing_and_sight_are_each_stored_only_when_given() {
        let p = turret();
        round_trips(&p);
        let b = decode_turret(&p).unwrap().clone();
        assert_eq!((b.gunner_facing, b.gun_sight_loc, b.gunner_position, b.module), (None, None, 2, Some(247)));
        for (facing, sight) in [(Some(S1), None), (None, Some(S2)), (Some(S1), Some(S2))] {
            let q = put(&p, TurretBody { gunner_facing: facing, gun_sight_loc: sight, ..b.clone() }).unwrap();
            assert_eq!(fields(&q).len() - fields(&p).len(), 24 * (facing.iter().count() + sight.iter().count()));
            let c = decode_turret(&reread(&q)).unwrap().clone();
            assert_eq!((c.gunner_facing, c.gun_sight_loc, c.gunner_position), (facing, sight, 2));
        }
        for n in [0, 3, 0x3f] {
            let q = put(&p, TurretBody { gunner_position: n, gunner_facing: Some(S1), ..b.clone() }).unwrap();
            assert_eq!(decode_turret(&q).unwrap().gunner_position, n);
        }
        assert!(said(put(&p, TurretBody { gunner_position: 0x40, ..b })).contains("doesn't fit has-what's low 6 bits"));
    }

    #[test]
    fn a_turret_stores_its_module_from_part_version_1() {
        let p = turret();
        let b = decode_turret(&p).unwrap().clone();
        assert!(said(put(&p, TurretBody { module: None, ..b.clone() })).contains("stores m_Module from part version 0x01 (got none at 0x"));
        let mut old = turret();
        (old.header.version, old.read_version) = (0, Some(0));
        let o = put(&old, TurretBody { module: None, ..b.clone() }).unwrap();
        assert_eq!((decode_turret(&o).unwrap().module, fields(&o).len()), (None, fields(&p).len() - 2));
        assert!(said(put(&old, b)).contains("(got one at 0x00)"));
    }

    #[test]
    fn a_turrets_new_meshes_leave_its_fields_as_they_were() {
        let p = turret();
        let q = with_state_meshes(&p, state_boxes(&[5]), &[StateId(0)]).unwrap();
        assert_eq!(fields(&q), fields(&p));
        assert!(decode_state_meshes(&q).unwrap().is_some_and(|s| s.current == StateId(1) && s.meshes.len() == 1 && s.meshes[0].state == StateId(5)));
        assert!(decode_state_meshes(&listed(4, 0x11, &[])).unwrap().is_none());
    }
}
