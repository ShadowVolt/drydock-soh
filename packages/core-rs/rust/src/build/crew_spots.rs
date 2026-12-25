// SPDX-License-Identifier: MIT
//! Where the game puts people (build/crew-spots.ts): a station's operator, a console's seated user, a turret's gunner, a
//! berth's sleeper, a post's occupant, a medic's patient. A spot's `facing` is the y axis of the frame the game builds for
//! the body (the way it looks): the frame's RotateZ turns y towards a stored facing point, so y ends up along that point's
//! direction in the frame's plane.

use crate::build::rooms::list_mesh;
use crate::build::turret_builder::{gunner_placed, GunnerChange};
use crate::checks::geometry_checks::{operator_loc, screen_center};
use crate::checks::operators::SEAT_HEIGHT_FT;
use crate::format::binary::Reader;
use crate::format::errors::guarded;
use crate::format::part_types::{BERTH_CAPT, BERTH_CREW, BERTH_OFFICER, BERTH_PASSENGER, BERTH_TROOP, TURRET};
use crate::format::parts::{part_family, part_type_name, station_layout, station_role, Family, Part, PartBody, PartKind, Role, StateId};
use crate::geometry::normals::face_facing;
use crate::geometry::obstruction::live_parts;
use crate::geometry::rasterise::state_faces;
use crate::geometry::state::flight_state;
use crate::geometry::voids::{void_containing, VoidKind};
use crate::given::TypeOrName;
use crate::js::jsmath::{atan2, cos, sin};
use crate::knowledge::parts::part_reference;
use crate::mesh::Mesh;
use crate::model::body_common::body_version;
use crate::model::args::FromValue;
use crate::model::commands;
use crate::model::old_plan::plan_answers_room_lookups;
use crate::model::settings::{setting_of, SettingValue, CHOICES};
use crate::model::state_parts::decode_turret;
use crate::vec3::{add, box_of, cross, dot, same_point, scale, sub, unit_div_or_x};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use crate::vec3::Vec3;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("setOperatorPlace", |a, _| Ok(Arc::new(SetOperatorPlace { id: a.id(0)?, place: a.value(1)?.unwrap_or(crate::wire::Value::Undef) })));
}

named! {
    /// What a spot is: a station's operator, a console's seated user, a turret's gunner, a berth's sleeper, a post's occupant (troop, citizen or livestock post), or the patient at a medic station or console.
    pub enum CrewSpotKind {
        Operator = "operator",
        Console = "console",
        Gunner = "gunner",
        Berth = "berth",
        Post = "post",
        Patient = "patient",
    }
}

#[derive(Clone)]
pub struct CrewSpot {
    /// The part whose spot it is.
    pub part_id: PartId,
    pub kind: CrewSpotKind,
    /// Where the body's origin is: a seated body's hips, a standing one's feet (DaCreature::ConsolePoseOffset).
    pub at: Vec3,
    /// The way the body faces, a unit vector.
    pub facing: Vec3,
    /// The posture by its name (CHOICES); null when the stored value names none.
    pub posture: Option<String>,
    /// True when the body faces its screen because no other facing is stored: a station's operator (m_OperatorFacing
    /// equal to m_Location, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:6371-6373), a medic station's
    /// patient, and a turret's gunner facing its gunner screen. False for a console, berth or post, whose frame comes
    /// from the face alone, and for a medic console's patient.
    pub faces_screen: bool,
}

/// The edit that moves station `id`'s operator or turret `id`'s gunner, or turns them (model/commands.ts setOperatorPlace), a facing levelled against the gravity up where they end up (gravityUpAt).
#[derive(Clone)]
pub struct SetOperatorPlace {
    pub id: PartId,
    pub place: crate::wire::Value,
}

impl Op for SetOperatorPlace {
    fn label(&self) -> String {
        format!("Move the operator of part {}", self.id)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let turret = before.design().parts.held(self.id).is_some_and(|p| p.ty == TURRET);
        let (design, change) = if turret {
            let place = commands::OperatorPlace::from_value(&self.place, &format!("can't place the gunner of turret {}", self.id))?;
            gunner_placed(before.design(), self.id, &GunnerChange { on: None, at: place.at, facing: place.facing, posture: None, screen: None })?
        } else {
            commands::set_operator_place(before.design(), self.id, &self.place, &gravity_up_at, &title_of)?
        };
        // The light area made for the seat goes to where people sit now.
        if crate::interior::dim_fixes::any(before.companion()) {
            let mut w = crate::interior::work::Work::begin(before)?;
            w.after(design.clone(), &change)?;
            if crate::interior::dim_fixes::go_along(&mut w, &[self.id].into())? {
                return Ok(w.finish(before));
            }
        }
        Ok(Made::new(design, change))
    }
}

/// Every crew spot in `d`, part by part in part order (the parts the game holds, omitted ones left out), or part `id`'s only (a medic station or console has two: its operator's and its patient's).
pub fn crew_spots(d: &Arc<Design>, id: Option<PartId>) -> Result<Vec<CrewSpot>, SohError> {
    let mut out = vec![];
    for p in live_parts(d).iter().filter(|p| id.is_none_or(|id| p.id == id)) {
        out.extend(guarded(|| spots_of(d, p), vec![])?);
    }
    Ok(out)
}

/// How far above a place its room is looked for (RoomVoidContainingLoc(OperatorLoc(), .5)).
const ROOM_TEST_RISE_FT: f64 = 0.5;
const Z: Vec3 = [0.0, 0.0, 1.0];
const POINT: usize = 24;

/// The bytes after a list's or a quad's faces.
pub(crate) fn suffix_of(p: &Part) -> &[u8] {
    match &p.body {
        PartBody::List { suffix, .. } | PartBody::Quad { suffix, .. } => suffix,
        _ => &[],
    }
}

/// A list's or a quad's faces.
pub(crate) fn own_mesh(p: &Part) -> Option<&Arc<Mesh>> {
    match &p.body {
        PartBody::Quad { mesh, .. } => Some(mesh),
        _ => list_mesh(p),
    }
}

/// The gravity up at `at`: the gravity_up of the room void holding it (looked for half a foot above it, as the game finds
/// a station's room), else (0, 0, 1). The game passes RoomVoidGravityUp of the station's room
/// (AuScParts::RoomVoidGravityUp, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:6024-6035;
/// OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:1978). A stored zero up reads as (0, 0, 1)
/// (AuScRoomVoid::operator<<, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:23527-23528). With an Old Plan
/// whose design parses, the game finds rooms through the plan's walk model, which gives a plan room or none, and
/// RoomVoidGravityUp gives (0, 0, 1) for either (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5995-6009,
/// 6024-6035; model/old-plan.ts planAnswersRoomLookups).
pub fn gravity_up_at(d: &Arc<Design>, at: &Vec3) -> Result<Vec3, SohError> {
    if plan_answers_room_lookups(d)? {
        return Ok(Z);
    }
    let v = void_containing(d, &add(at, &[0.0, 0.0, ROOM_TEST_RISE_FT]), flight_state(), Some(&[VoidKind::Room]), None)?;
    Ok(match v.as_ref().and_then(|v| setting_of(v, "gravity_up")) {
        Some(SettingValue::Vec3(u)) if u.iter().all(|x| x.is_finite()) && !same_point(u, &[0.0; 3]) => *u,
        _ => Z,
    })
}

/// The y axis of a body at `o` turned towards `facingPoint` in the plane of x and y, as OperatorStation's RotateZ by
/// atan2(fy, fx) - PI/2 turns it (AuScStation::OperatorStation, OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.cpp:15717-15726); y as it is when the point is `o` itself (the game stores no facing
/// then).
fn turned(o: &Vec3, x: &Vec3, y: &Vec3, facing_point: Option<&Vec3>) -> Vec3 {
    let Some(p) = facing_point.filter(|p| !same_point(p, o)) else { return *y };
    let f = unit_div_or_x(&sub(p, o));
    let a = atan2(dot(&f, y), dot(&f, x));
    add(&scale(x, cos(a)), &scale(y, sin(a)))
}

/// The x and y of a body at `o` looking at `target`, made level with `up`: y towards the target, x = y × up, then y = up × x.
pub(crate) fn level_frame(o: &Vec3, target: &Vec3, up: &Vec3) -> (Vec3, Vec3) {
    let y0 = unit_div_or_x(&sub(target, o));
    let x = unit_div_or_x(&cross(&y0, up));
    (x, unit_div_or_x(&cross(up, &x)))
}

pub(crate) struct QuadFrame {
    pub o: Vec3,
    pub x: Vec3,
    pub y: Vec3,
    pub z: Vec3,
}

/// The frame of a quad: at its FaceLocation, x = V3 − V0, y = n × x, z = x × y (AuScConsole::PositionMatrix,
/// OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:17050-17058; AuScBerth::OperatorStation
/// OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:19293-19304; AuScPost's OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.cpp:18133-18142). V0 is Tri1's first corner and V3 Tri2's second (AuScFaceQuad::Vertex,
/// OpenShoresMain@5972fc2 src/lib/math/auscface.h:2428-2434); n is the face's facing (AuScFaceQuad::FaceNormal,
/// OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:2425-2431). Null for a face that isn't a quad.
pub(crate) fn quad_frame(p: &Part) -> Option<QuadFrame> {
    let m = own_mesh(p).filter(|m| m.faces() > 0 && m.kind(0) == 2)?;
    let mut tris = m.shape.pos.view().tris_of(m.tris(0));
    let ([a, b, _], [c, e, _]) = (tris.next()?, tris.next()?);
    let o = std::array::from_fn(|k| (a[k] + b[k] + c[k] + e[k]) / 4.0);
    let x = unit_div_or_x(&sub(e, a));
    let y = unit_div_or_x(&cross(&face_facing((m, 0)), &x));
    // AuMatrix4x4(o, x, y) is Translate(o) then RotateToPlane(x, y), whose z is unit(x × y) (OpenShoresMain@5972fc2 src/lib/math/aumatrix4x4.cpp:54-69).
    Some(QuadFrame { o, x, y, z: unit_div_or_x(&cross(&x, &y)) })
}

/// A choice's name by its number.
fn named_choice(setting: &str, v: u8) -> Option<String> {
    let (_, names) = CHOICES.iter().find(|(n, _)| *n == setting)?;
    names.get(usize::from(v)).map(|s| (*s).to_owned())
}

/// The low 7 bits of a has-what byte.
fn posture_at(b: &[u8], at: usize) -> u8 {
    b.get(at).copied().unwrap_or(0) & 0x7f
}

pub(crate) fn point_at(b: &[u8], off: Option<usize>) -> Result<Option<Vec3>, SohError> {
    match off {
        Some(pos) if pos + POINT <= b.len() => Reader { data: b, pos }.point().map(Some),
        _ => Ok(None),
    }
}

/// A station's operator and, for a medic station, its patient.
fn station_spots(d: &Arc<Design>, p: &Arc<Part>) -> Result<Vec<CrewSpot>, SohError> {
    let b = suffix_of(p);
    let s = station_layout(p.ty, body_version(p), b);
    let at = operator_loc(p)?;
    let (Some(s), Some(at), Some(screen)) = (s, at, screen_center(p)) else { return Ok(vec![]) };
    let Some(posture) = s.posture else { return Ok(vec![]) };
    let up = gravity_up_at(d, &at)?;
    let (x, y) = level_frame(&at, &screen, &up);
    let facing_point = point_at(b, s.facing)?;
    let mut out = vec![CrewSpot {
        part_id: p.id,
        kind: CrewSpotKind::Operator,
        at,
        facing: turned(&at, &x, &y, facing_point.as_ref()),
        posture: named_choice("posture", posture_at(b, posture)),
        faces_screen: facing_point.is_none_or(|f| same_point(&f, &at)),
    }];
    if let (Some(patient), Some(posture)) = (point_at(b, s.patient)?, s.patient_posture) {
        // AuScStationMedic::PatientStation (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16375-16398): the operator's frame, from
        // the patient's place. The game passes the gravity up of the station's room (CrewStations' RoomId, OpenShoresMain@5972fc2
        // src/lib/atom/entities/structures/dabd.cpp:3920-3927).
        let (x, y) = level_frame(&patient, &screen, &up);
        let facing_point = point_at(b, s.patient_facing)?;
        out.push(CrewSpot {
            part_id: p.id,
            kind: CrewSpotKind::Patient,
            at: patient,
            facing: turned(&patient, &x, &y, facing_point.as_ref()),
            posture: named_choice("patient_posture", posture_at(b, posture)),
            faces_screen: facing_point.is_none_or(|f| same_point(&f, &patient)),
        });
    }
    Ok(out)
}

/// A console's seated user and, for a medic console, its patient.
fn console_spots(p: &Part) -> Result<Vec<CrewSpot>, SohError> {
    let Some(q) = quad_frame(p) else { return Ok(vec![]) };
    // AuScConsole::OperatorStation (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:17085-17090): PositionMatrix, then
    // Translate(0, 0, SeatHeight), which moves along the frame's own z (AuMatrix4x4::Translate, OpenShoresMain@5972fc2
    // src/lib/math/aumatrix4x4.h:1572-1579): the face's normal.
    let mut out = vec![CrewSpot {
        part_id: p.id,
        kind: CrewSpotKind::Console,
        at: add(&q.o, &scale(&q.z, SEAT_HEIGHT_FT)),
        facing: q.y,
        posture: Some("Sit".to_owned()),
        faces_screen: false,
    }];
    if station_role(p.ty) == Some(Role::Medic) {
        let b = suffix_of(p);
        if let Some(s) = station_layout(p.ty, body_version(p), b) {
            if let Some(patient) = point_at(b, s.patient)? {
                // AuScConsoleMedic::PatientStation (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:17600-17623): the face's
                // frame, at the patient's place.
                let facing_point = point_at(b, s.patient_facing)?;
                out.push(CrewSpot {
                    part_id: p.id,
                    kind: CrewSpotKind::Patient,
                    at: patient,
                    facing: turned(&patient, &q.x, &q.y, facing_point.as_ref()),
                    posture: named_choice("patient_posture", s.patient_posture.map_or(0, |at| posture_at(b, at))),
                    faces_screen: false,
                });
            }
        }
    }
    Ok(out)
}

/// GunnerScreen, the turret state the gunner looks at (AuScTurret's STATES).
const GUNNER_SCREEN: StateId = StateId(2);

/// The center of a turret's gunner screen's box; None when it has none.
pub(crate) fn gunner_screen(p: &Arc<Part>) -> Result<Option<Vec3>, SohError> {
    let m = state_faces(p, GUNNER_SCREEN)?;
    let b = m.as_ref().and_then(|m| box_of(m.shape.pos.view().iter()));
    Ok(b.map(|b| std::array::from_fn(|k| (b.min[k] + b.max[k]) / 2.0)))
}

/// A turret's gunner (AuScTurret::OperatorStation, OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.cpp:21062-21099): at m_GunnerLocation (OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.h:10157-10160), looking at the center of the gunner screen's box, levelled with gravity
/// up and turned towards m_GunnerFacing. The game gives no station for a turret without a gunner screen
/// (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:21064-21066), and nor does this.
fn turret_spots(d: &Arc<Design>, p: &Arc<Part>) -> Result<Vec<CrewSpot>, SohError> {
    let b = decode_turret(p)?;
    let Some(c) = gunner_screen(p)? else { return Ok(vec![]) };
    let o = b.gunner_location;
    let (x, y) = level_frame(&o, &c, &gravity_up_at(d, &o)?);
    // The gunner's postures have the station's names (GUNNER_POSITION, OpenShoresMain@5972fc2
    // src/lib/data/designs/auscparts.h:9975-9981); the game keeps the low 3 bits.
    Ok(vec![CrewSpot {
        part_id: p.id,
        kind: CrewSpotKind::Gunner,
        at: o,
        facing: turned(&o, &x, &y, b.gunner_facing.as_ref()),
        posture: named_choice("posture", b.gunner_position & 0x07),
        faces_screen: b.gunner_facing.is_none_or(|f| same_point(&f, &o)),
    }])
}

pub(crate) const BERTHS: [u8; 5] = [BERTH_CAPT, BERTH_CREW, BERTH_OFFICER, BERTH_PASSENGER, BERTH_TROOP];

/// A berth's sleeper, prone at its face (AuScBerth::OperatorStation, OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.cpp:19293-19304), or a post's occupant (AuScPost's, OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.cpp:18133-18166).
fn face_spots(p: &Part, kind: CrewSpotKind) -> Vec<CrewSpot> {
    let Some(q) = quad_frame(p) else { return vec![] };
    let posture = if kind == CrewSpotKind::Berth { Some("Prone".to_owned()) } else { suffix_of(p).first().and_then(|v| named_choice("post_posture", *v)) };
    vec![CrewSpot { part_id: p.id, kind, at: q.o, facing: q.y, posture, faces_screen: false }]
}

fn spots_of(d: &Arc<Design>, p: &Arc<Part>) -> Result<Vec<CrewSpot>, SohError> {
    match part_family(p.ty) {
        Some(Family::Station) => station_spots(d, p),
        Some(Family::Console) => console_spots(p),
        Some(Family::Post) => Ok(face_spots(p, CrewSpotKind::Post)),
        _ if BERTHS.contains(&p.ty) => Ok(face_spots(p, CrewSpotKind::Berth)),
        _ if p.ty == TURRET && p.kind() == PartKind::State => turret_spots(d, p),
        _ => Ok(vec![]),
    }
}

/// The game's title for a part type ('Helm Console'), or its type name when the reference has none.
pub(crate) fn title_of(ty: u8) -> String {
    part_reference(&TypeOrName::Type(f64::from(ty))).map_or_else(|_| part_type_name(ty).to_owned(), |r| r.title)
}
