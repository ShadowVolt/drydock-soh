// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! A fresh part of any type: the least a part of that type holds, at PART_WRITE_VERSION with the long header, with the
//! values the game's constructor gives each field, streamed as that class's operator>> streams them. Bare line numbers
//! below are of the official src/lib/data/designs/auscparts.cpp (OpenShoresMain@5972fc2) unless a file is named. It is the
//! part the part reference reads its settings from, so the reference lists exactly the settings the edits accept. Geometry
//! is a placeholder: one 1 ft quad at the origin for quad parts, no faces for face-list parts, a zero-length segment for
//! paths. build/new_part.rs builds on it.

use crate::format::binary::{QColor, Writer};
use crate::format::build::box_faces;
use crate::format::errors::SohError;
use crate::format::part_types::*;
use crate::format::parts::{part_family, part_type_name, station_role, Family, Part, PartBody, PartHeader, PartId, Role, StateBody, PART_WRITE_VERSION};
use crate::js::jsnum::fround;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::build::{make_door, make_landing_gear, DoorOptions, MakeLandingGearOpts};
use crate::model::state_parts::{encode_lift, invalid_silhouette, silhouette_has_margin, LiftBody, LIFT_CAR};
use crate::planned::Makers;
use crate::rev::Rev;
use crate::vec3::Vec3;
use std::sync::{Arc, OnceLock};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

const ZERO: Vec3 = [0.0; 3];

/// The light colors the constructors use, each number from 0 to 255.
pub struct LightColors {
    pub sodium_vapor: [u8; 3],
    pub carbon_arc: [u8; 3],
    pub xenon_strobe: [u8; 3],
    pub red: [u8; 3],
}

/// The light colors the constructors use (OpenShoresMain@5972fc2 src/lib/graphics/augllight.cpp:26-44, s_Lights): High
/// Pressure Sodium Lamp (4, which ColorSodiumVapor returns, 170-173), Carbon Arc (12, ColorCarbonArc, 55-58) and Xenon
/// Strobe (13, ColorXenonStrobe, 200-203).
pub const LIGHT_COLORS: LightColors = LightColors { sodium_vapor: [255, 180, 112], carbon_arc: [255, 250, 244], xenon_strobe: [255, 253, 250], red: [255, 0, 0] };

/// How a light bulb's light fades, by the distance and by its square.
pub struct LightBulbFade {
    pub linear: f64,
    pub square: f64,
}

/// AuScLightBulb's m_kL and m_kQ (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:21721-21722), as the f32s it
/// stores. The square is of d_SpacecraftLight (:44), 200 m in feet (FeetPerMeter, OpenShoresMain@5972fc2
/// src/lib/util/audef.h:896-899).
pub fn light_bulb_fade() -> LightBulbFade {
    let far = 200.0 * 3.28083989501312;
    LightBulbFade { linear: fround(0.005), square: fround(1.0 / fround(far * far)) }
}

/// AuScFence::STYLE WireT (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:13184-13201), the fence constructor's
/// style (26502-26506).
const FENCE_WIRE_T: u8 = 3;
/// AuScSite::GRADE Level (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:12825-12831), the site constructor's grade
/// (25664-25673).
const GRADE_LEVEL: u8 = 1;
/// INTERIOR_LIGHT Bright (OpenShoresMain@5972fc2 src/lib/util/audef.h:428-434), the room constructor's light (10021-10025).
const INTLIGHT_BRIGHT: u8 = 1;
/// AuScPart::PATIENT_POSITION Patient_Stand (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:1401-1408), the medic
/// constructors' (16196-16199, 17430-17433).
const PATIENT_STAND: u8 = 2;
/// A placement spot's switch: 'None', what all but one of the Lancer's spots hold.
const SWITCH_NONE: i8 = 2;
/// The tie every void, barrier and path streams first: has-what m_PartState (0), no m_PartId (AuScVoid 22741-22745).
const NO_TIE: u8 = 0;

fn bytes(f: impl FnOnce(&mut Writer)) -> Vec<u8> {
    let mut w = Writer::new();
    f(&mut w);
    w.buf
}

/// QColor(r, g, b) as the game streams it: spec 1 (RGB), each 8-bit value times 0x101, opaque.
fn rgb([r, g, b]: [u8; 3]) -> QColor {
    let wide = |x: u8| u16::from(x) * 0x101;
    QColor { spec: 1, a: 0xffff, r: wide(r), g: wide(g), b: wide(b), pad: 0 }
}

/// One 1 ft quad at the origin: on the floor (normal up) for icons, on a wall (normal -y, toward an operator) else.
fn quad(floor: bool) -> Arc<Mesh> {
    static QUADS: OnceLock<[Arc<Mesh>; 2]> = OnceLock::new();
    let quads = QUADS.get_or_init(|| {
        let faces = box_faces(&[0.0; 3], &[1.0; 3]);
        [3, 4].map(|f| {
            let mut b = MeshBuilder::new(2, 1);
            b.copy_face(&faces, f);
            b.finish(None)
        })
    });
    quads[usize::from(floor)].clone()
}

/// The role fields of a station or console after the module (AuScStationEngineer::operator>> and the others): an engineer's
/// m_WhichEffect; fire control's m_EmitLoc and m_WhichEffect; a medic's has-what (Patient_Stand, no facing) and
/// m_PatientLoc; a transporter's pad count (none) and m_WhichEffect. Each constructor sets m_WhichEffect to 0 (15908-15911,
/// 15995-15998, 16713-16716; consoles 17163-17166, 17243-17246, 17911-17914).
fn role_fields(w: &mut Writer, ty: u8) {
    match station_role(ty) {
        Some(Role::Engineer) => w.u8(0),
        Some(Role::FireControl) => {
            w.point(&ZERO);
            w.u8(0);
        }
        Some(Role::Medic) => {
            w.u8(PATIENT_STAND);
            w.point(&ZERO);
        }
        Some(Role::Transporter) => w.raw(&[0, 0]),
        None => {}
    }
}

/// The bytes after the face list or quad, by type; none for the types that have none.
fn suffix(ty: u8) -> Vec<u8> {
    let silhouette = || invalid_silhouette(silhouette_has_margin(PART_WRITE_VERSION)).bytes.to_vec();
    match ty {
        // AuScHull::operator>>: m_Silhouette, left invalid (the game rebuilds it at Finalize).
        HULL | WINDOW => silhouette(),
        // AuScRoom::operator>> (10039-10046): m_InitLight Bright, with 0x80 for m_IsSunlit true (constructor 10021-10025).
        ROOM => vec![INTLIGHT_BRIGHT | 0x80],
        // AuScStatusLifeSupport, AuScPanelFTLDrive, AuScPanelWeapon, AuScBerthName: m_PartId 0 (14739, 14971, 15438, 28354).
        // AuScTree, AuScShrub: m_PlantCID CID_Invalid (0, OpenShoresMain@5972fc2 src/lib/global/world/dbcommodity.h:258), a
        // random plant (26218, 26360).
        STATUS_LIFE_SUPPORT | PANEL_FTL_DRIVE | PANEL_WEAPON | BERTH_NAME | TREE | SHRUB => vec![0, 0],
        // AuScSpaceVehicleLauncher: m_ExitLoc, (0, 0, 0) as AuPoint() leaves it (19071-19073).
        SPACE_VEHICLE_LAUNCHER => bytes(|w| w.point(&ZERO)),
        // AuScNavLightLens (20122-20125) and AuScRotatingBeaconLens (20235-20239): red; the beacon turns about +z.
        NAV_LIGHT_LENS => bytes(|w| w.qcolor(&rgb(LIGHT_COLORS.red))),
        ROTATING_BEACON_LENS => bytes(|w| {
            w.qcolor(&rgb(LIGHT_COLORS.red));
            w.point(&[0.0, 0.0, 1.0]);
        }),
        // AuScStrobeLens (20361-20364): Xenon Strobe. AuScLightLens (20006-20009): Sodium Vapor.
        STROBE_LENS => bytes(|w| w.qcolor(&rgb(LIGHT_COLORS.xenon_strobe))),
        LIGHT_LENS => bytes(|w| w.qcolor(&rgb(LIGHT_COLORS.sodium_vapor))),
        // AuScSketch: m_FilePath, a null QString.
        SKETCH => bytes(|w| w.qstring(None)),
        // AuScLightBulb (21718-21725): Carbon Arc, m_kL .005, m_kQ 1/d_SpacecraftLight², both cones -1 (180 degrees).
        LIGHT_BULB => bytes(|w| {
            let fade = light_bulb_fade();
            w.qcolor(&rgb(LIGHT_COLORS.carbon_arc));
            w.f32(fade.linear as f32);
            w.f32(fade.square as f32);
            w.f32(-1.0);
            w.f32(-1.0);
        }),
        // AuScVoid ties (22741-22745): nothing tied. A room void (23476-23480, 23497-23513) adds has-what m_GravityType
        // Natural with no up vector and no access: the constructor leaves m_GravityUp zero, which the reader takes as
        // (0, 0, 1) (23525-23532), so (0, 0, 1) is stored as "not stored".
        ENVIRONMENT_VOID | HULL_VOID => vec![NO_TIE],
        ROOM_VOID => vec![NO_TIE, 0],
        // AuScBarrier::operator>> (24811-24826): the tie, always with 0x40, then m_Silhouette (invalid).
        BARRIER => bytes(|w| {
            w.u8(NO_TIE | 0x40);
            w.raw(&silhouette());
        }),
        // AuScSite::operator>> (25697-25731): has-what 0x01 and m_Grade Level; every other field is 0 and not stored.
        SITE => vec![0x01, GRADE_LEVEL],
        // AuScPost (18052-18055): m_Position Occupant_Stand (0).
        TROOP_POST | CITIZEN_POST | LIVESTOCK_POST => vec![0],
        // Placement spots (AuScItemSpot and AuScVehicleSpot, 18610-18638 and 18783-18806): commodity 0, rotation 0 and, on
        // the item spot, the switch (Switch_None).
        ITEM_SPOT => bytes(|w| {
            w.i16(0);
            w.f64(0.0);
            w.i8(SWITCH_NONE);
        }),
        VEHICLE_SPOT => bytes(|w| {
            w.i16(0);
            w.f64(0.0);
        }),
        // AuScOldPlan (27986-27992, written as 28010-28025): record version 3, a null ship, offset 0, no door parts, no room
        // names, a null room access, not compact, volume 0, four zero points, null sunlit and light, not looks-only.
        // new_part never builds one.
        OLD_PLAN => bytes(|w| {
            w.u8(3);
            w.u32(0xffff_ffff);
            w.point(&ZERO);
            w.u32(0);
            w.u32(0);
            w.u32(0xffff_ffff);
            w.u8(0);
            w.u32(0);
            for _ in 0..4 {
                w.point(&ZERO);
            }
            w.u32(0xffff_ffff);
            w.u32(0xffff_ffff);
            w.u8(0);
        }),
        _ => vec![],
    }
}

/// A station's suffix (AuScStation::operator>>, 15552-15565): has-what m_Position Operator_Sit (0) with no facing (the
/// facing equals the location), m_Location, m_Module CID_Invalid (0) (constructor 15530-15534), then the role's fields.
fn station_suffix(ty: u8) -> Vec<u8> {
    bytes(|w| {
        w.u8(0);
        w.point(&ZERO);
        w.u16(0);
        role_fields(w, ty);
    })
}

/// A console's suffix (AuScConsole, 16936-16939): m_Module CID_Invalid (0), then the role's fields.
fn console_suffix(ty: u8) -> Vec<u8> {
    bytes(|w| {
        w.u16(0);
        role_fields(w, ty);
    })
}

/// A turret's points and pivot limits, as AuScTurret holds them (OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.h:9984-10054). A new turret's (20469-20477) are the default: every point (0, 0, 0), as
/// AuPoint() leaves it, and the pivot limits 0.
#[derive(Clone, Default)]
pub struct TurretPoints {
    pub base_axis: Vec3,
    pub base_pivot: Vec3,
    pub base_pivot_max: f64,
    pub base_pivot_min: f64,
    pub gun_axis: Vec3,
    pub gun_emit_loc: Vec3,
    pub gun_emit_vec: Vec3,
    pub gunner_location: Vec3,
    pub gun_pivot: Vec3,
    pub gun_pivot_max: f64,
    pub gun_pivot_min: f64,
}

/// AuScTurret::operator>> (20517-20544) after the state meshes: the axes, pivots and locations, has-what Gunner_Sit (0) with
/// neither the facing nor the sight stored (the reader takes them to be the gunner location and the emit point,
/// 20571-20580), then m_Module CID_Invalid (0).
pub fn turret_fields(t: &TurretPoints) -> Vec<u8> {
    bytes(|w| {
        w.point(&t.base_axis);
        w.point(&t.base_pivot);
        w.f32(t.base_pivot_max as f32);
        w.f32(t.base_pivot_min as f32);
        w.point(&t.gun_axis);
        w.point(&t.gun_emit_loc);
        w.point(&t.gun_emit_vec);
        w.point(&t.gunner_location);
        w.u8(0);
        w.point(&t.gun_pivot);
        w.f32(t.gun_pivot_max as f32);
        w.f32(t.gun_pivot_min as f32);
        w.u16(0); // m_Module
    })
}

/// A path's body (AuScPath::operator>>, 23812-23825): m_Segment as an AuScPathSeg (OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.h:111-134; a ladder's m_Ladder, set by its constructor at 24541-24544, is bit 0x10), from
/// `from` to `to`, then the tie. A ladder adds m_Facing. A fresh path has zeros for all three, as AuPoint() leaves them.
pub fn path_body(ladder: bool, from: &Vec3, to: &Vec3, facing: &Vec3) -> Vec<u8> {
    bytes(|w| {
        w.u8(if ladder { 0x10 } else { 0 });
        w.point(from);
        w.point(to);
        w.u8(NO_TIE);
        if ladder {
            w.point(facing);
        }
    })
}

/// AuScFence::operator>> (26523-26536): m_Segment from `from` to `to` (zeros for a fresh fence), then has-what Wire T with no
/// m_DesignId (constructor 26502-26506).
pub fn fence_body(from: &Vec3, to: &Vec3) -> Vec<u8> {
    bytes(|w| {
        w.point(from);
        w.point(to);
        w.u8(FENCE_WIRE_T);
    })
}

/// A new part of type `ty` holding the game constructor's values. (`id` is 1 when left out.)
pub fn fresh_part(ty: u8, id: Option<PartId>) -> Result<Arc<Part>, SohError> {
    let id = id.unwrap_or(PartId(1));
    let Some(family) = part_family(ty) else { return Err(SohError::new(format!("there is no part type {ty}"))) };
    let body = match family {
        Family::MeshBase | Family::Void | Family::Barrier => PartBody::List { mesh: MeshBuilder::new(0, 0).finish(None), suffix: suffix(ty).into() },
        Family::Screen | Family::Icon | Family::Post => PartBody::Quad { mesh: quad(family != Family::Screen), suffix: suffix(ty).into() },
        Family::Station => PartBody::Quad { mesh: quad(false), suffix: station_suffix(ty).into() },
        Family::Console => PartBody::Quad { mesh: quad(true), suffix: console_suffix(ty).into() },
        Family::StatePart => return fresh_state_part(ty, id),
        Family::Path => PartBody::Path(path_body(ty == PATH_LADDER, &ZERO, &ZERO, &ZERO).into()),
        Family::Fence => PartBody::Path(fence_body(&ZERO, &ZERO).into()),
    };
    Ok(Arc::new(part_of(ty, id, body)))
}

fn part_of(ty: u8, id: PartId, body: PartBody) -> Part {
    let header = PartHeader { bits: 0, version: PART_WRITE_VERSION, long_bits: true, arch_id: 0, steam_id: 0, arch_name: None, group: None };
    Part { rev: Rev::mint(), id, ty, stored_ty: None, read_version: None, header, body, memo: OnceLock::new() }
}

/// Doors and landing gear as Make Door and Make Landing Gear build them (model/build.rs), from one quad; a lift with no
/// states, stops or path segments, natural gravity and +z up (AuScLift constructor 12541-12544); a turret with no states yet.
fn fresh_state_part(ty: u8, id: PartId) -> Result<Arc<Part>, SohError> {
    // m_State 0 (AuScStatePart, 10218-10221), no states.
    let states = |rest: Vec<u8>| PartBody::State(Arc::new(StateBody { current: LIFT_CAR, meshes: [].into(), rest: rest.into(), memo: OnceLock::new() }));
    match ty {
        DOOR => make_door(id, &quad(false), &DoorOptions::default()),
        LANDING_GEAR => make_landing_gear(id, &quad(false), &MakeLandingGearOpts::default()),
        LIFT => {
            let b = LiftBody { current_stop: [].into(), stops: vec![], gravity: 0, up: [0.0, 0.0, 1.0], extra: [].into() };
            Ok(Arc::new(encode_lift(&part_of(ty, id, states(vec![])), LIFT_CAR, [].into(), &b)?))
        }
        TURRET => Ok(Arc::new(part_of(ty, id, states(turret_fields(&TurretPoints::default()))))),
        _ => Err(SohError::new(format!("part type {ty} ({}) is a state part this tool can't build", part_type_name(ty)))),
    }
}
