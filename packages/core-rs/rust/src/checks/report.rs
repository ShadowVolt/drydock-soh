// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The ship report (checks/report.ts): the figures the game's own report works out of a design (AuScReport, filled by
//! AuScDesign::ReportDesign, OpenShoresMain@5972fc2 src/lib/data/designs/auscdesign.cpp:1961-2181) that the checks, the
//! Systems panel and the fight figures read. The design is not changed: the parts are taken as Parts::Finalize leaves them.

use crate::checks::data::{cid, sc_module_system, sys, ScSystem};
use crate::checks::geometry_checks::{kept_by_id, number_setting, operator_loc, room_void_containing_loc, screen_center};
use crate::checks::memory::{last_of_each_id, recalc_normal};
use crate::companion::{DesignState, DoorsAre, GearIs};
use crate::format::binary::{QStr, Reader};
use crate::format::design::{design_state, Design, DesignType};
use crate::format::errors::{guarded, SohError};
use crate::format::old_plan::OldPlanRecord;
use crate::format::part_types::*;
use crate::format::parts::{part_type_name, station_layout, Part, PartBody, PartId, StateMesh};
use crate::format::props::{decode_props, Bay, DesignProps};
use crate::geometry::obstruction::solid_silhouette;
use crate::geometry::rasterise::{tri_collapsed, FUZZ};
use crate::geometry::silhouette::silhouette_path_blocked;
use crate::geometry::volume::hull_volume_parts;
use crate::js::jsnum::{js_max, js_min, js_sum};
use crate::js::map::JsMap;
use crate::mesh::Mesh;
use crate::model::bodies::{door_stop_name, kept_at_finalize, lift_stop_names, path_ends};
use crate::model::body_common::body_version;
use crate::model::old_plan::old_plan_record;
use crate::model::state_parts::{decode_door, is_decor_access};
use crate::vec3::{box_of, dot, each, sub, Bounds as Vec3Bounds, Vec3};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use crate::planned::Makers;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

#[derive(Clone)]
pub struct ShipReport {
    pub architect_id: f64,
    pub architect_name: Option<String>,
    pub design_desc: Option<String>,
    pub design_id: f64,
    pub design_name: Option<String>,
    pub part_architects: Vec<PartArchitect>,
    /// Design state (low nibble of the version/state byte): 0 Edit, 1 Final, 2 Deleted, 3 FinalAssembly.
    pub state: u8,
    pub landing_orient: Option<f64>,
    pub station_orient: Option<f64>,
    pub streamline: f64,
    pub structure: f64,
    pub hull: SysVol,
    /// The hull volume, m³, measured as Finalize measures it (AuScParts::HullVolume, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5252-5285; geometry/volume.ts), from the design's geometry rather than the stored property. 0 ...
    pub hull_volume: f64,
    /// The hull volume stored in the design's properties (the last HullVolume the game saved), for comparison.
    pub stored_hull_volume: f64,
    /// True when the hull volume isn't computed because a hull reaches past the game's size limit (800 m from the origin; the game refuses to finalize such a design).
    pub hull_volume_not_computed: bool,
    /// The hulls past that limit, in part order (empty when the volume is computed).
    pub hulls_out_of_bounds: Vec<PartId>,
    /// Box of the non-omitted Hull parts' vertices (HullExtents); null when there are none.
    pub hull_extents: Option<Vec3Bounds>,
    /// Box of every non-omitted part (ModelExtents); null when no part has extents.
    pub model_extents: Option<Vec3Bounds>,
    pub armor_volume: f64,
    pub bays: ByPart<SysVol>,
    pub capacitor: SysVol,
    pub cryo_berth_volume: f64,
    pub ftl_drives: ByPart<SysVol>,
    pub fuel_volume: f64,
    pub hold_volume: f64,
    pub life_support: SysVol,
    pub maneuver_drive: SysVol,
    pub power_plant: SysVol,
    pub sensor: SysVol,
    pub shield: SysVol,
    pub skeleton_volume: f64,
    pub turrets: ByPart<ReportTurret>,
    pub quality: f64,
    pub cnc_module: u16,
    pub cnc_q: f64,
    pub command_stations: ByPart<ReportStation>,
    pub crew_stations: ByPart<ReportStation>,
    pub transporters: ByPart<ReportTransporter>,
    pub designer_stations: ByPart<ReportStation>,
    pub service_panels: ByPart<ReportServicePanel>,
    pub status_displays: ByPart<ReportStatusDisplay>,
    pub lifts: ByPart<Vec<ReportLiftStop>>,
    pub game_tables: ByPart<ReportGameTable>,
    pub citizen_posts: Vec<PartId>,
    pub guard_posts: Vec<PartId>,
    pub livestock_posts: Vec<PartId>,
    pub vehicle_launchers: Vec<PartId>,
    pub vehicle_landing_systems: Vec<PartId>,
    pub capt_berths: f64,
    pub crew_berths: f64,
    pub officer_berths: f64,
    pub passenger_berths: f64,
    pub troop_berths: f64,
    pub park_ground: f64,
    pub park_rocket: f64,
    pub park_space: f64,
    pub park_spacecraft: f64,
    pub park_water: f64,
    pub has_bar: bool,
    pub has_pantry: bool,
    pub face_count: f64,
    pub triangle_count: f64,
}

/// A part architect who is not the design's architect.
#[derive(Clone)]
pub struct PartArchitect {
    pub id: String,
    pub name: String,
}

/// A system's module, the module quality and its volume in cubic meters (AuScReportSysVol).
#[derive(Clone)]
pub struct SysVol {
    pub module: u16,
    pub quality: f64,
    pub volume: f64,
}

/// Something for each part, by its id, ascending: how a JavaScript object with whole numbers for keys is walked.
pub type ByPart<T> = BTreeMap<PartId, T>;

/// AuScReportTurret.
#[derive(Clone)]
pub struct ReportTurret {
    pub module: u16,
    pub quality: f64,
    /// The room void holding the gunner.
    pub room_id: PartId,
}

/// AuScReportStation.
#[derive(Clone)]
pub struct ReportStation {
    pub module: u16,
    pub quality: f64,
    pub ty: u8,
    pub type_name: String,
    /// The room void holding the operator.
    pub room_id: PartId,
    /// WhichEffect: the effect index of engineer, fire control and transporter stations, else 0.
    pub effect: f64,
}

/// AuScReportTransporterStation: a station plus its number of pads.
#[derive(Clone)]
pub struct ReportTransporter {
    pub module: u16,
    pub quality: f64,
    pub ty: u8,
    pub type_name: String,
    /// The room void holding the operator.
    pub room_id: PartId,
    /// WhichEffect: the effect index of engineer, fire control and transporter stations, else 0.
    pub effect: f64,
    pub pads: f64,
}

/// AuScReportServicePanel.
#[derive(Clone)]
pub struct ReportServicePanel {
    pub ty: u8,
    pub type_name: String,
}

/// AuScReportStatusDisplay.
#[derive(Clone)]
pub struct ReportStatusDisplay {
    pub ty: u8,
    pub type_name: String,
    /// For a life support status: the group (room) name of the part it watches, else ''.
    pub room_name: String,
    pub associated_part_id: PartId,
}

/// One lift stop (AuLiftStop): its name and the door with the same stop name, 0 for none.
#[derive(Clone)]
pub struct ReportLiftStop {
    pub name: String,
    pub door_id: PartId,
}

/// AuScReportGameTable.
#[derive(Clone)]
pub struct ReportGameTable {
    /// The room void holding the table's center.
    pub room_id: PartId,
}

/// What the ship's systems make of one door, as AuScParts::DoorStates sorts it when a ship is built.
#[derive(Clone)]
pub struct DoorFact {
    pub part: PartId,
    /// IsHullDoor: access Hull or Hull Lift, opened from the command seat's Hull Doors.
    pub hull: bool,
    /// DOORBIT_RemoteSpacecraft: opened by a remote request from a spacecraft.
    pub remote_ship: bool,
    /// DOORBIT_RemoteVehicle: opened by a remote request from a vehicle.
    pub remote_vehicle: bool,
    /// The door's stop name when the game finds the lift it opens on (TurboLiftForDoor); null when it isn't a lift door.
    pub stop: Option<String>,
    /// True when a vehicle launcher's way out passes through the door shut (LauncherForDoor): a launch tube door.
    pub launcher: bool,
}

#[derive(Clone, Default)]
pub struct DesignExtentsResult {
    pub hull: Option<Vec3Bounds>,
    pub model: Option<Vec3Bounds>,
}

#[derive(Clone, Default)]
pub struct BuildShipReportO {
    pub quality: Option<f64>,
}

// ------------------------------------------------------------------ part facts

/// OpenShoresMain@5972fc2 src/lib/util/auid.h:145-148 (AuId::Silverwill)
const SILVERWILL_ID: u32 = 18;
/// OpenShoresMain@5972fc2 src/lib/util/audef.h:413-426 (HOLD_ACCESS)
const HOLD_BAR: u8 = 2;
const HOLD_PANTRY: u8 = 7;

/// Control stations: the other integrated stations (21-29) and consoles (31-39). Command stations are StationCommand and
/// ConsoleCommand (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:5442-5449 with
/// OpenShoresMain@5972fc2 src/lib/data/designs/austation.h:141-189), and StationDesigner is Integrated_Designer (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:6542).
fn is_control_station(ty: u8) -> bool {
    matches!(ty, STATION_ENGINEER..=STATION_TRANSPORTER | CONSOLE_ENGINEER..=CONSOLE_TRANSPORTER)
}
/// The IsServicePanel overrides, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:5811-6307.
fn is_service_panel(ty: u8) -> bool {
    matches!(ty, PANEL_FTL_DRIVE..=PANEL_WEAPON | PANEL_CAPACITOR)
}
/// The IsStatusDisplay overrides, from OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:5604, and BerthName's at 13849.
fn is_status_display(ty: u8) -> bool {
    matches!(ty, STATUS_ALERT | STATUS_LIFE_SUPPORT | STATUS_MISSION | STATUS_WORLD_MAP | EMPIRE_FLAG | EMPIRE_NAME | SHIP_NAME | CAPT_NAME | BERTH_NAME)
}

/// The system whose module a part of type `t` holds and a user picks (AuScPart::ModuleSystem by part type,
/// OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:330-439): engineer, fire control, medic, sensor, shield and
/// transporter stations and consoles, and the turret; `sys::COUNT` for every other type. The official part types 92-94 (item
/// spot, vehicle spot, old plan) give SYS_Count, as the default does here.
pub fn part_module_system(t: u8) -> ScSystem {
    match t {
        STATION_ENGINEER | CONSOLE_ENGINEER => sys::FTL_DRIVE,
        STATION_FIRE_CONTROL | CONSOLE_FIRE_CONTROL => sys::WEAPON,
        STATION_MEDIC | CONSOLE_MEDIC => sys::SURGERY_UNIT,
        STATION_SENSOR | CONSOLE_SENSOR => sys::SENSOR,
        STATION_SHIELD | CONSOLE_SHIELD => sys::SHIELD,
        STATION_TRANSPORTER | CONSOLE_TRANSPORTER => sys::TRANSPORTER,
        TURRET => sys::TURRET,
        _ => sys::COUNT,
    }
}

/// Module(): stations, consoles and turrets store one (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:6399, 7359,
/// 10152); other parts have CID_Invalid.
fn module_of(p: &Part) -> u16 {
    let holds = matches!(p.ty, STATION_COMMAND..=CONSOLE_TRANSPORTER | STATION_DESIGNER | TURRET);
    number_setting(p, "module").filter(|_| holds).map_or(cid::INVALID, |m| m as u16)
}

/// Whether the part is an equipment bay to AuScParts::BaysAndFTLDrives (OpenShoresMain@1c4a45c
/// src/lib/data/designs/auscparts.cpp:5429-5453), which skips omitted parts before it asks. For volumes.rs.
pub fn is_bay(p: &Arc<Part>) -> bool {
    part_module_system(p.ty) == sys::WEAPON
}

/// An FTL drive, as is_bay is a bay: a station of that system with no module isn't one.
pub fn is_ftl_drive(p: &Arc<Part>) -> Result<bool, SohError> {
    Ok(part_module_system(p.ty) == sys::FTL_DRIVE && module_of(p) != cid::INVALID)
}

/// The parts Parts::Finalize leaves: one a part id, the last of each in the file (AuScParts is a QHash filled by insert,
/// OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:810), and of those the ones it keeps.
pub(crate) fn live(d: &Design) -> impl Iterator<Item = &Arc<Part>> {
    last_of_each_id(&d.parts).filter(|p| kept_at_finalize(p))
}

/// The station or console whose module the ship uses for `system` when only one can count, by part id: the shield and sensor
/// modules are the first non-omitted part of that system's (AuScParts::ShieldModule and SensorModule, OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:6110-6134). The game walks its parts in a QHash, whose order is the process's own, so which
/// of two stations it meets first isn't fixed; Drydock takes the lowest part id, so the report, the Systems panel and the checks
/// agree. None when the design has none.
pub fn counting_station(d: &Arc<Design>, system: ScSystem) -> Result<Option<PartId>, SohError> {
    if system == sys::COUNT {
        return Ok(live(d).filter(|p| part_module_system(p.ty) == system).map(|p| p.id).min());
    }
    let index = d.parts.index();
    let of = (STATION_COMMAND..=TURRET).filter(|t| part_module_system(*t) == system).flat_map(|t| index.of_type(t));
    Ok(of.filter_map(|i| d.parts.get(*i as usize)).map(|p| p.id).min())
}

/// Number of transporter pads (PadLocs).
fn pad_count(p: &Part) -> f64 {
    let (PartBody::Quad { suffix, .. } | PartBody::List { suffix, .. }) = &p.body else { return 0.0 };
    station_layout(p.ty, body_version(p), suffix).map_or(0.0, |s| s.pads.len() as f64)
}

/// The RoomVoid suffix fields this report needs, hold access and, before part version 0x10, the room name (OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.cpp:23520-23541, AuScRoomVoid::operator<<); 0 and None for another part, or bytes that don't decode.
fn room_void_fields(p: &Part) -> (u8, Option<QStr>) {
    let read = |suffix: &[u8]| -> Result<(u8, Option<QStr>), SohError> {
        let mut r = Reader::new(suffix);
        if r.u8()? & 0x80 != 0 {
            r.u16()?;
        }
        let has = r.u8()?;
        if has & 0x10 != 0 {
            r.point()?;
        }
        let old_name = if body_version(p) < 0x10 && has & 0x20 != 0 { r.qstring()? } else { None };
        Ok((if has & 0x40 != 0 { r.u8()? } else { 0 }, old_name))
    };
    match &p.body {
        PartBody::List { suffix, .. } if p.ty == ROOM_VOID => read(suffix).unwrap_or((0, None)),
        _ => (0, None),
    }
}

/// A state part's meshes; None for a part that has none.
pub fn state_meshes_of(p: &Part) -> Option<&[StateMesh]> {
    if let PartBody::State(s) = &p.body { Some(&s.meshes) } else { None }
}

/// HoldAccess(): a RoomVoid's access low nibble (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:11877);
/// HOLD_Inaccessible for other parts.
fn hold_access_of(p: &Part) -> u8 {
    room_void_fields(p).0 & 0x0f
}

pub(crate) fn text(s: Option<&QStr>) -> Option<String> {
    s.map(|s| String::from_utf16_lossy(s))
}

/// GroupName(): a pre-0x10 RoomVoid's stored name, which the game sets after reading the base part (OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.cpp:23533-23537), else the part group.
pub fn group_name_of(p: &Part) -> Option<QStr> {
    room_void_fields(p).1.or_else(|| p.header.group.clone())
}
/// The group name as the texts say it.
pub(crate) fn group_text(p: &Part) -> String {
    text(group_name_of(p).as_ref()).unwrap_or_default()
}

// ------------------------------------------------------------------ geometry

/// The box round every corner of a mesh, kept on its shape: an edit that touches one part leaves every other part's as it was.
/// None for no corner.
pub(crate) fn box_of_faces(m: &Mesh) -> Option<Vec3Bounds> {
    *m.shape.memo.get_or_init(Box::default).bounds.get_or_init(|| box_of(m.shape.pos.view().iter()))
}

#[derive(Default)]
struct Extents(Vec<Vec3>);

impl Extents {
    fn add_faces(&mut self, m: &Mesh) {
        self.0.extend(box_of_faces(m).zip(m.shape.pos.view().iter().next()).into_iter().flat_map(|(b, first)| {
            let Vec3Bounds { min, max } = begun_at(b, first);
            [min, max]
        }));
    }
    fn bounds(&self) -> Option<Vec3Bounds> {
        Some(begun_at(box_of(&self.0)?, self.0.first()?))
    }
}

/// A box as the original grows it from its first point: a coordinate of that point that is no number stays, on both sides.
fn begun_at(mut b: Vec3Bounds, first: &Vec3) -> Vec3Bounds {
    for k in (0..3).filter(|k| first[*k].is_nan()) {
        (b.min[k], b.max[k]) = (f64::NAN, f64::NAN);
    }
    b
}

/// The design's hull and model extents, as the game's report gives them, with no check run: the hull's from its Hull parts and
/// the model's from every part, each over the parts Parts::Finalize keeps (one a part id, the last in the file); None when nothing
/// counts. design_report and measure_design both use it, so they give the same box.
pub fn design_extents(d: &Arc<Design>) -> Result<DesignExtentsResult, SohError> {
    // A compact Old Plan, unexpanded as Drydock takes it (model/old_plan.rs), gives its stored hull extents, and its stored model
    // extents in place of its icon's (AuScOldPlan::HullExtents and ModelExtents, OpenShoresMain@5972fc2
    // src/lib/data/designs/auscparts.cpp:28234-28258). Any plan part counts, not only the design's OldPlan().
    fn compact_plan(p: &Arc<Part>) -> Result<Option<OldPlanRecord<'_>>, SohError> {
        Ok(if p.ty == OLD_PLAN { old_plan_record(p)?.filter(|r| r.compact) } else { None })
    }
    let (mut hull, mut model) = (Extents::default(), Extents::default());
    for p in live(d) {
        let plan = compact_plan(p)?;
        // Hull extents (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5561-5585): AuScHull::HullExtents (9961) is the
        // only override of the two-argument HullExtents, so landing gear does not count here.
        if p.ty == HULL {
            p.meshes().for_each(|m| hull.add_faces(m));
        }
        // Model extents (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5651-5675).
        match (&p.body, plan) {
            (_, Some(r)) => {
                hull.0.extend([r.hull_min, r.hull_max]);
                model.0.extend([r.model_min, r.model_max]);
            }
            // AuScStatePart::ModelExtents (auscparts.cpp 11141-11190): every state's mesh; an empty mesh's extents are the origin
            // (OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:4459-4463).
            (PartBody::State(s), _) => {
                for m in &s.meshes {
                    if m.mesh.faces() > 0 {
                        model.add_faces(&m.mesh);
                    } else {
                        model.0.push([0.0; 3]);
                    }
                }
            }
            // AuScPath / AuScFence::ModelExtents (auscparts.cpp 24460, 27313)
            (PartBody::Path(_), _) => model.0.extend(path_ends(p).into_iter().flatten()),
            (PartBody::List { mesh, .. } | PartBody::Quad { mesh, .. }, _) => model.add_faces(mesh),
        }
    }
    Ok(DesignExtentsResult { hull: hull.bounds(), model: model.bounds() })
}

/// The triangles a face renders as (AuScFace*::RenderTriangles): a triangle is one, a polygon its stored triangles, and a quad
/// one when a half is collapsed (AuScTri::Collapsed, OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:487-499), two when planar, otherwise four
/// (OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:2495-2548, 2433-2441).
pub fn count_face_triangles(m: &Mesh, face: u32) -> u32 {
    let tris = m.tris(face);
    if m.kind(face) == 1 {
        return 1;
    }
    if m.kind(face) == 3 || tris.len() < 2 {
        return tris.len() as u32;
    }
    let pos = m.shape.pos.view();
    let [a, b] = each([tris.start, tris.start + 1], |t| each(pos.tri(t), |p| *p));
    if tri_collapsed(&a) || tri_collapsed(&b) {
        return 1;
    }
    if dot(&sub(&b[1], &a[0]), &recalc_normal(&a[0], &a[1], &a[2])).abs() <= FUZZ { 2 } else { 4 }
}

/// count_face_triangles summed over a mesh, kept on its shape.
fn triangles_of_faces(m: &Mesh) -> u32 {
    *m.shape.memo.get_or_init(Box::default).drawn.get_or_init(|| (0..m.faces()).map(|f| count_face_triangles(m, f)).sum())
}

/// The design's triangle count as the game's report gives it (OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.cpp:8515-8537), over the parts Parts::Finalize keeps: every state's mesh of a state part
/// (AuScStatePart::CountTriangles, auscparts.cpp 11141-11190), each face as count_face_triangles has it, and no path part. The
/// report's triangle_count is this.
pub fn design_triangle_count(d: &Arc<Design>) -> Result<f64, SohError> {
    Ok(js_sum(live(d).flat_map(|p| p.meshes()).map(|m| f64::from(triangles_of_faces(m)))))
}

// ------------------------------------------------------------------ builder

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:6848-6857 (PartArchitects), over the parts finalize keeps. For a part
/// at version 0x12 or later the game reads the stored id and drops it (492-498), so such a part has a null architect; at finalize a
/// null architect becomes the finalizer (OpenShoresMain@5972fc2
/// src/lib/designer/spacecraft/workflow/auscfinalizedlg.cpp:36-37), the design's own, so it is never listed.
fn part_architects(parts: &[&Arc<Part>], design_arch_id: u32) -> Vec<PartArchitect> {
    let mut out: Vec<(u32, PartArchitect)> = vec![];
    for p in parts {
        let h = &p.header;
        // Outside these versions no architect is stored, or one the game drops: a null id.
        let Some(name) = h.arch_name.as_ref().filter(|n| !n.is_empty() && (0x03..0x12).contains(&h.version)) else { continue };
        let name = String::from_utf16_lossy(name);
        // An architect named "Human" is cleared on load, for part versions 0x03 to 0x11 (OpenShoresMain@5972fc2
        // src/lib/data/designs/auscparts.cpp:504-509).
        let id = h.arch_id;
        if name == "Human" || id == design_arch_id || id == SILVERWILL_ID || id == 0 || out.iter().any(|a| a.0 == id) {
            continue;
        }
        out.push((id, PartArchitect { id: id.to_string(), name }));
    }
    out.into_iter().map(|a| a.1).collect()
}

/// The reports made of a design, by the quality asked for: the Systems tab asks for it six ways in one answer (the view, the crew,
/// the lines, the gap, the checks).
#[derive(Default)]
pub struct ReportsMade(Mutex<Vec<(Option<u64>, Option<Arc<ShipReport>>)>>);

/// The most reports a design keeps, the last ones made.
const REPORTS_KEPT: usize = 8;

/// The ship report for a spacecraft design, or None when the design isn't a spacecraft or its properties can't be decoded. Kept on
/// the design.
///
/// `quality` stands in for the design's minimum quality, for every module and for the report's own: what the ship does with parts
/// of that quality. It is held to the game's quint8 from 1 to 255.
pub fn build_ship_report(d: &Arc<Design>, o: &BuildShipReportO) -> Result<Option<Arc<ShipReport>>, SohError> {
    let key = o.quality.map(f64::to_bits);
    let made = || d.memo.get_or_init(Box::default).reports.0.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(r) = made().iter().find(|r| r.0 == key).map(|r| r.1.clone()) {
        return Ok(r);
    }
    let built = build_ship_report_of(d, o)?.map(Arc::new);
    let mut all = made();
    // A quality dragged through its range asks for up to 255 of them.
    if all.len() >= REPORTS_KEPT {
        all.remove(0);
    }
    all.push((key, built.clone()));
    Ok(built)
}

fn build_ship_report_of(d: &Arc<Design>, o: &BuildShipReportO) -> Result<Option<ShipReport>, SohError> {
    if d.head.design_type != DesignType::Spacecraft {
        return Ok(None);
    }
    let Some(DesignProps::Spacecraft(pre, tail)) = decode_props(&d.head)? else { return Ok(None) };

    // The game sets a stored minimum quality of 0 to 1 whenever it reads a design (OpenShoresMain@5972fc2
    // src/lib/data/designs/auscdesign.cpp:100-102, 785-787, 842-844, 1161-1163, 1231-1233).
    let q = o.quality.unwrap_or(f64::from(tail.min_quality)).trunc();
    let q = if q.is_nan() || q == 0.0 { 1.0 } else { js_min(js_max(q, 1.0), 255.0) };
    let sys_vol = |module: u16, volume: f64| SysVol { module, quality: q, volume };

    let live: Vec<&Arc<Part>> = live(d).collect();
    let ids = |t: u8| -> Vec<PartId> { live.iter().filter(|p| p.ty == t).map(|p| p.id).collect() };
    let count = |t: u8| live.iter().filter(|p| p.ty == t).count() as f64;

    // Bays and FTL drives as SyncBaysAndFTLDrives leaves them (OpenShoresMain@5972fc2
    // src/lib/data/designs/auscdesign.cpp:1852-1883): one entry for each non-omitted part that is a bay or FTL drive
    // (AuScParts::BaysAndFTLDrives, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5422-5444), with its stored volume
    // (the last stored entry for that id, as QHash::insert keeps it), 0 when none is stored. ReportDesign then copies them
    // (OpenShoresMain@5972fc2 src/lib/data/designs/auscdesign.cpp:1989-1999, 2004-2014).
    let synced = |list: &[Bay], member: &dyn Fn(&Arc<Part>) -> Result<bool, SohError>| -> Result<ByPart<SysVol>, SohError> {
        let mut out = ByPart::new();
        for p in &live {
            if member(p)? {
                let m3 = list.iter().rev().find(|b| b.part_id == p.id.0).map_or(0.0, |b| f64::from(b.m3));
                out.insert(p.id, sys_vol(module_of(p), m3));
            }
        }
        Ok(out)
    };

    // Sensor and shield modules: the module of the station that counts (counting_station).
    let first_module = |system: ScSystem| -> Result<u16, SohError> {
        Ok(counting_station(d, system)?.and_then(|id| kept_by_id(d, id)).map_or(cid::INVALID, |p| module_of(p)))
    };

    let extents = design_extents(d)?;

    // RoomVoidContainingLoc(loc, .5) (OpenShoresMain@5972fc2 src/lib/data/designs/auscdesign.cpp:2034, 2064, 2082, 2108;
    // OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5756). A part whose location can't be read is in no room.
    let room_of = |loc: Option<Vec3>| loc.map_or(Ok(PartId(0)), |loc| room_void_containing_loc(d, &loc, 0.5));

    // Stations (OpenShoresMain@5972fc2 src/lib/data/designs/auscdesign.cpp:2051-2117). WhichEffect(): engineer, fire control and
    // transporter stations and consoles (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:6647-8118); else 0.
    let station = |p: &Arc<Part>| -> Result<ReportStation, SohError> {
        Ok(ReportStation {
            module: module_of(p),
            quality: q,
            ty: p.ty,
            type_name: part_type_name(p.ty).to_owned(),
            room_id: room_of(operator_loc(p)?)?,
            effect: number_setting(p, "effect").unwrap_or(0.0),
        })
    };
    let (mut command_stations, mut crew_stations, mut transporters, mut designer_stations) = (ByPart::new(), ByPart::new(), ByPart::new(), ByPart::new());
    let (mut turrets, mut service_panels, mut status_displays) = (ByPart::new(), ByPart::new(), ByPart::new());
    let (mut lifts, mut game_tables) = (ByPart::new(), ByPart::new());
    let doors: Vec<(PartId, &[u16])> = live.iter().filter(|p| p.ty == DOOR).map(|p| (p.id, door_stop_name(p))).collect();
    for p in &live {
        let type_name = || part_type_name(p.ty).to_owned();
        match p.ty {
            STATION_COMMAND | CONSOLE_COMMAND => drop(command_stations.insert(p.id, station(p)?)),
            STATION_DESIGNER => drop(designer_stations.insert(p.id, station(p)?)),
            t if is_control_station(t) => {
                // Crew stations are split by the installed module's system (2085-2095).
                let s = station(p)?;
                if sc_module_system(s.module) != sys::TRANSPORTER {
                    crew_stations.insert(p.id, s);
                } else {
                    let ReportStation { module, quality, ty, type_name, room_id, effect } = s;
                    transporters.insert(p.id, ReportTransporter { module, quality, ty, type_name, room_id, effect, pads: pad_count(p) });
                }
            }
            TURRET => drop(turrets.insert(p.id, ReportTurret { module: module_of(p), quality: q, room_id: room_of(operator_loc(p)?)? })),
            // Service panels and status displays (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5713-5745).
            t if is_service_panel(t) => drop(service_panels.insert(p.id, ReportServicePanel { ty: t, type_name: type_name() })),
            t if is_status_display(t) => {
                // AssociatedPartId: StatusLifeSupport's room (v >= 0x0A) and BerthName's berth (OpenShoresMain@5972fc2
                // src/lib/data/designs/auscparts.h:13831). An omitted room was deleted at finalize, so it has no name.
                let associated_part_id = PartId(number_setting(p, "assoc_part").unwrap_or(0.0) as u16);
                let room = Some(associated_part_id).filter(|id| t == STATUS_LIFE_SUPPORT && *id != PartId(0)).and_then(|id| kept_by_id(d, id));
                let room_name = room.map_or_else(String::new, |p| group_text(p));
                status_displays.insert(p.id, ReportStatusDisplay { ty: t, type_name: type_name(), room_name, associated_part_id });
            }
            // Lifts (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:7084-7097, 7109-7137): each stop with the first
            // non-omitted door of the same stop name.
            LIFT => {
                let stops: JsMap<&QStr, PartId> = lift_stop_names(p).map(|n| (n, doors.iter().find(|x| *x.1 == **n).map_or(PartId(0), |x| x.0))).collect();
                lifts.insert(p.id, stops.iter().map(|(n, door_id)| ReportLiftStop { name: String::from_utf16_lossy(n), door_id: *door_id }).collect());
            }
            // Game tables (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5747-5773): only the tables whose center is
            // inside a room void. The game also tries eight points round the center when the design has an Old Plan (5757-5767),
            // through the plan's walk model, which Drydock doesn't build (model/old_plan.rs): a known limit.
            GAME_TABLE => {
                let room_id = room_of(screen_center(p))?;
                if room_id != PartId(0) {
                    game_tables.insert(p.id, ReportGameTable { room_id });
                }
            }
            _ => {}
        }
    }

    // Finalize measures the hull volume after deleting omitted parts and refreshing the obstruction model (OpenShoresMain@5972fc2
    // src/lib/data/designs/auscdesign.cpp:2801-2819); hull_volume_parts does the same from the design as it is.
    let volume = hull_volume_parts(d)?;
    let measured = volume.volume.unwrap_or(0.0);
    let (head, modules) = (&d.head, &pre.modules);

    Ok(Some(ShipReport {
        architect_id: f64::from(head.arch_id),
        architect_name: text(head.arch_name.as_ref()),
        design_desc: text(head.header.description.as_ref()),
        design_id: f64::from(head.id),
        design_name: text(head.name.as_ref()),
        part_architects: part_architects(&live, head.arch_id),
        state: design_state(d),

        landing_orient: pre.landing_orient.map(f64::from),
        station_orient: tail.station_orient.map(f64::from),
        streamline: f64::from(tail.streamline),
        structure: f64::from(tail.structure),

        hull: sys_vol(modules.hull, measured),
        hull_volume: measured,
        stored_hull_volume: f64::from(pre.hull_volume),
        hull_volume_not_computed: volume.volume.is_none(),
        hulls_out_of_bounds: volume.out_of_bounds.to_vec(),
        hull_extents: extents.hull,
        model_extents: extents.model,
        armor_volume: f64::from(tail.armor.unwrap_or(0)),
        bays: synced(&tail.bays, &|p| Ok(is_bay(p)))?,
        // A design without a stored capacitor module uses CID_CapacitorModule (OpenShoresMain@5972fc2
        // src/lib/data/designs/auscmodules.h:33).
        capacitor: sys_vol(modules.capacitor.unwrap_or(cid::CAPACITOR_MODULE), f64::from(tail.capacitor)),
        cryo_berth_volume: f64::from(tail.cryo_berths),
        ftl_drives: synced(&tail.ftl, &is_ftl_drive)?,
        fuel_volume: f64::from(tail.fuel),
        hold_volume: f64::from(tail.hold),
        life_support: sys_vol(modules.life_support, f64::from(tail.life_support)),
        maneuver_drive: sys_vol(modules.maneuver_drive, f64::from(tail.maneuver_drive)),
        power_plant: sys_vol(modules.power_plant, f64::from(tail.power_plant)),
        sensor: sys_vol(first_module(sys::SENSOR)?, f64::from(tail.sensors)),
        shield: sys_vol(first_module(sys::SHIELD)?, f64::from(tail.shields)),
        skeleton_volume: f64::from(tail.skeleton.unwrap_or(0)),
        turrets,

        quality: q,
        cnc_module: modules.cnc,
        cnc_q: q,

        command_stations,
        crew_stations,
        transporters,
        designer_stations,
        service_panels,
        status_displays,
        lifts,
        game_tables,
        citizen_posts: ids(CITIZEN_POST),
        guard_posts: ids(TROOP_POST),
        livestock_posts: ids(LIVESTOCK_POST),
        vehicle_launchers: ids(SPACE_VEHICLE_LAUNCHER),
        vehicle_landing_systems: ids(SPACE_VEHICLE_LANDING_SYSTEM),

        // Berths (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5324-5408): each Berth* part is one berth
        // (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:9017-9279).
        capt_berths: count(BERTH_CAPT),
        crew_berths: count(BERTH_CREW),
        officer_berths: count(BERTH_OFFICER),
        passenger_berths: count(BERTH_PASSENGER),
        troop_berths: count(BERTH_TROOP),

        // Parking (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5639-5711, 8277): each spot part is one spot
        // (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:8535, 8840, 12418, 12782, 13525).
        park_ground: count(GROUND_VEHICLE_PARKING_SPOT),
        park_rocket: count(ROCKET_PARKING_SPOT),
        park_space: count(SPACE_VEHICLE_PARKING_SPOT),
        park_spacecraft: count(SPACECRAFT_PARKING_SPOT),
        park_water: count(WATER_VEHICLE_PARKING_SPOT),

        // Amenities (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5876-5898).
        has_bar: live.iter().any(|p| hold_access_of(p) == HOLD_BAR),
        has_pantry: live.iter().any(|p| hold_access_of(p) == HOLD_PANTRY),

        // Face and triangle counts (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:8515-8537), every state's mesh
        // included (AuScStatePart::CountFaces, 11141-11190).
        face_count: js_sum(live.iter().flat_map(|p| p.meshes()).map(|m| f64::from(m.faces()))),
        triangle_count: design_triangle_count(d)?,
    }))
}

// ------------------------------------------------------------------ door facts

/// AuScDoor::DOOR_ACCESS Hull Lift and Hull (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:4520-4521).
const DOOR_HULL_LIFT: u8 = 3;
const DOOR_HULL: u8 = 4;
/// AuScDoor::DOOR_BIT (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:4527-4532).
const DOORBIT_REMOTE_SPACECRAFT: u8 = 0x02;
const DOORBIT_REMOTE_VEHICLE: u8 = 0x04;
const DOOR_FACT_CLOSED: DesignState = DesignState { doors: DoorsAre::Closed, gear: GearIs::Retracted, can_unlock_doors: true, apart: None };

/// The lift a door opens on (AuScParts::TurboLiftForDoor, OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:7104-7151): a one-segment walk or ladder path tied to the door with an end in a lift's room
/// void, or else the last lift met with a stop of the door's name. `movers` are the live paths and lifts, in part order.
fn lift_for_door(d: &Arc<Design>, movers: &[&Arc<Part>], door: PartId, stop: &[u16]) -> Result<Option<PartId>, SohError> {
    let mut lift = None;
    for p in movers {
        if p.ty == LIFT {
            if lift_stop_names(p).any(|n| **n == *stop) {
                lift = Some(p.id);
            }
        } else if number_setting(p, "assoc_part") == Some(f64::from(door.0)) {
            for end in path_ends(p).into_iter().flatten() {
                let room = room_void_containing_loc(d, end, 0.5)?;
                if kept_by_id(d, room).is_some_and(|q| room != PartId(0) && q.ty == LIFT) {
                    return Ok(Some(room));
                }
            }
        }
    }
    Ok(lift)
}

/// A launcher's pad and way out (AuScSpaceVehicleLauncher::LaunchPosition, OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:19460-19471): its face's location and m_ExitLoc.
pub(crate) fn launch_line(p: &Arc<Part>) -> Option<[Vec3; 2]> {
    let PartBody::Quad { suffix, .. } = &p.body else { return None };
    if p.ty != SPACE_VEHICLE_LAUNCHER || suffix.len() < 24 {
        return None;
    }
    Some([screen_center(p)?, Reader::new(suffix).point().ok()?])
}

/// Every door Finalize keeps, but the decor doors, with what the ship's systems make of it, by part id: AuScParts::DoorStates
/// (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:7177-7242) asks of each door whether it opens on a lift, and of one
/// that doesn't, whether a launcher's way out passes through it shut (LauncherForDoor, :7153-7174; the shut door's silhouette,
/// AuScDoor::IsPathBlocked, :11843-11867). A decor door is none of these. A door whose bytes don't decode is left out.
pub fn door_facts(d: &Arc<Design>) -> Result<Vec<DoorFact>, SohError> {
    Ok(door_facts_and_lifts(d)?.into_iter().map(|(fact, _)| fact).collect())
}

/// The same, each with the lift it opens on.
pub(crate) fn door_facts_and_lifts(d: &Arc<Design>) -> Result<Vec<(DoorFact, Option<PartId>)>, SohError> {
    let live: Vec<&Arc<Part>> = live(d).collect();
    let launchers: Vec<[Vec3; 2]> = live.iter().filter_map(|p| launch_line(p)).collect();
    let movers: Vec<&Arc<Part>> = live.iter().filter(|p| matches!(p.ty, PATH_WALK | PATH_LADDER | LIFT)).copied().collect();
    let mut doors: Vec<&Arc<Part>> = live.into_iter().filter(|p| p.ty == DOOR).collect();
    doors.sort_by_key(|p| p.id);
    let mut out = vec![];
    for p in doors {
        let Some(body) = guarded(|| decode_door(p).map(Some), None)?.filter(|b| !is_decor_access(b.access)) else { continue };
        // IsTurboLiftDoor: a stop name on a door that isn't decor (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:4670-4673).
        let stop = door_stop_name(p);
        let lift = if stop.is_empty() { None } else { lift_for_door(d, &movers, p.id, stop)? };
        let mut launcher = false;
        if lift.is_none() && !launchers.is_empty() {
            let sil = solid_silhouette(d, p, &DOOR_FACT_CLOSED)?;
            launcher = sil.is_some_and(|s| launchers.iter().any(|[pad, exit]| silhouette_path_blocked(&s, pad, exit)));
        }
        let fact = DoorFact {
            part: p.id,
            hull: matches!(body.access, DOOR_HULL | DOOR_HULL_LIFT),
            remote_ship: body.door_bits & DOORBIT_REMOTE_SPACECRAFT != 0,
            remote_vehicle: body.door_bits & DOORBIT_REMOTE_VEHICLE != 0,
            stop: lift.map(|_| String::from_utf16_lossy(stop)),
            launcher,
        };
        out.push((fact, lift));
    }
    Ok(out)
}
