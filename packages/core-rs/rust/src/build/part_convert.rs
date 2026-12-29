// SPDX-License-Identifier: MIT
//! Interchangeable part types: `changePartType` and `extractFaceToPart`.

use crate::build::clearances::clearances_ft as clearances;
use crate::build::new_part::{new_part, quad_face, NewPartOptions, PartGeometry};
use crate::companion::drawings::{drawing_of, with_drawing, Drawing};
use crate::companion::groups::joined_by_new;
use crate::companion::{Companion, RoomLink, RoomRecord, RoomsEntry, SurfaceEntry};
use crate::format::design::{Design, DesignType};
use crate::format::errors::SohError;
use crate::format::part_types::*;
use crate::format::parts::{
    part_family, part_kind_of, part_type_name, station_layout, Family, Part, PartBody, PartHeader,
    PartId, PartKind, StateBody, StateId, StateMesh, PART_WRITE_VERSION,
};
use crate::given::TypeOrName;
use crate::js::json::Map;
use crate::knowledge::fresh_part::{fence_body, fresh_part, path_body, turret_fields, TurretPoints};
use crate::knowledge::parts::reference_of;
use crate::mesh::{Columns, Mesh, MeshBuilder};
use crate::model::bodies::path_ends;
use crate::model::build::{make_door, make_landing_gear, DoorOptions, MakeLandingGearOpts};
use crate::model::change::ChangeEvent;
use crate::model::commands::{add_part, check_part_round_trip, free_part_id, with_mesh};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::settings::{setting_of, write_settings};
use crate::model::state_parts::{as_stored, decode_lift, encode_lift, DOOR_CLOSED, LIFT_CAR};
use crate::model::transform::clear_silhouette;
use crate::planned::Makers;
use crate::vec3::{add, box_of, cross, distance_hypot, dot, length, scale, sub, unit_recip_over, Vec3};
use crate::wire::Value;
use std::collections::BTreeSet;
use std::sync::{Arc, OnceLock};

/// The 9 building-only part types from `build/prop_part_types.rs` (`BUILDING`).
const BUILDING_TYPES: [u8; 9] = [
    SITE,
    TREE,
    SHRUB,
    FENCE,
    CITIZEN_POST,
    LIVESTOCK_POST,
    SPACECRAFT_PARKING_SPOT,
    STATION_DESIGNER,
    BUILD_ZONE,
];

/// Floating-point tolerance for matching shared diagonal vertices and coplanarity when merging two triangles into a quad.
const QUAD_TOL: f64 = 1e-4;
/// Minimum cosine between the two triangle normals for a coplanar quad merge.
const COPLANAR_DOT_MIN: f64 = 0.999;
/// Minimum normalized corner turn sine for a strictly convex quad.
const CONVEX_SIN_MIN: f64 = 1e-6;
/// Minimum vector length before a direction is treated as zero.
const TINY: f64 = 1e-5;
/// Small outward lift applied by `quadMode: 'addFront'` to avoid Z-fighting on the kept source mesh.
const ADD_FRONT_OFFSET_FT: f64 = 0.01;
/// Artificial gravity setting index (`model/settings.rs` GRAVITY).
const GRAVITY_ARTIFICIAL: f64 = 1.0;

const X: Vec3 = [1.0, 0.0, 0.0];
const Y: Vec3 = [0.0, 1.0, 0.0];
const Z: Vec3 = [0.0, 0.0, 1.0];

pub fn register(makers: &mut Makers) {
    makers.own("changePartType", |a, _| {
        let part = a.id(0)?;
        let target_type = a.typed(1, "changePartType: targetType")?;
        let opts = parse_opts(&a.object(2)?, "changePartType")?;
        Ok(Arc::new(ChangePartType { part, target_type, opts }))
    });
    makers.own("extractFaceToPart", |a, _| {
        let part = a.id(0)?;
        let faces = a.value(1)?.ok_or_else(|| SohError::new("extractFaceToPart: faces is required"))?;
        let target_type = a.typed(2, "extractFaceToPart: targetType")?;
        let opts = parse_opts(&a.object(3)?, "extractFaceToPart")?;
        Ok(Arc::new(ExtractFaceToPart { part, faces, target_type, opts }))
    });
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum QuadMode {
    Fit,
    AddFront,
}

#[derive(Clone, Copy, Default, Debug)]
struct ConvertOpts {
    quad_mode: Option<QuadMode>,
    state: Option<StateId>,
}

fn parse_opts(m: &Map, op: &str) -> Result<ConvertOpts, SohError> {
    let quad_mode = match m.get("quadMode") {
        None | Some(Value::Undef) | Some(Value::Null) => None,
        Some(Value::Str(s)) if s == "fit" => Some(QuadMode::Fit),
        Some(Value::Str(s)) if s == "addFront" => Some(QuadMode::AddFront),
        Some(_) => return Err(SohError::new(format!("{op}: opts.quadMode must be 'fit' or 'addFront'"))),
    };
    let state = match m.get("state") {
        None | Some(Value::Undef) | Some(Value::Null) => None,
        Some(Value::Num(n)) if n.is_finite() && n.fract() == 0.0 && (0.0..=255.0).contains(n) => Some(StateId(*n as u8)),
        Some(_) => return Err(SohError::new(format!("{op}: opts.state must be a whole number from 0 to 255"))),
    };
    Ok(ConvertOpts { quad_mode, state })
}

fn is_anchor(ty: u8) -> bool {
    matches!(part_family(ty), Some(Family::Station | Family::Console)) || ty == TURRET
}

fn is_room_ineligible(ty: u8) -> bool {
    matches!(ty, HULL | ROOM_VOID | ROOM)
}

fn check_target_legal(d: &Design, target_ty: u8, what: &str) -> Result<(), SohError> {
    if target_ty == OLD_PLAN {
        return Err(SohError::new(format!("{what}: an Old Plan carries a whole old ship design, which Drydock can read but not build")));
    }
    if d.head.design_type == DesignType::Spacecraft && BUILDING_TYPES.contains(&target_ty) {
        return Err(SohError::new(format!("{what}: {} is a building part and cannot be used in a spacecraft design", part_type_name(target_ty))));
    }
    Ok(())
}

fn header_for_new_body(source: &PartHeader) -> PartHeader {
    PartHeader {
        bits: source.bits,
        version: PART_WRITE_VERSION,
        long_bits: true,
        arch_id: source.arch_id,
        steam_id: source.steam_id,
        arch_name: source.arch_name.clone(),
        group: source.group.clone(),
    }
}

fn header_for_added_part(source: &PartHeader) -> PartHeader {
    PartHeader {
        bits: 0,
        version: PART_WRITE_VERSION,
        long_bits: true,
        arch_id: source.arch_id,
        steam_id: source.steam_id,
        arch_name: source.arch_name.clone(),
        group: source.group.clone(),
    }
}

#[derive(Clone)]
struct CornerData {
    pos: Vec3,
    nrm: Vec3,
    uv: [f64; 2],
    trailer: Vec<u8>,
}

fn read_tri_corners(m: &Mesh, tri: u32) -> [CornerData; 3] {
    let pos = m.shape.pos.view();
    let nrm = m.nrm.view();
    let base = tri * 3;
    std::array::from_fn(|k| {
        let c = base + k as u32;
        CornerData {
            pos: *pos.at(c),
            nrm: *nrm.at(c),
            uv: m.uv.at(c),
            trailer: m.trailer(c).to_vec(),
        }
    })
}

/// Normal of a triangle from its geometric winding.
fn tri_unit_normal(t: &[CornerData; 3]) -> Option<Vec3> {
    let g = cross(&sub(&t[1].pos, &t[0].pos), &sub(&t[2].pos, &t[0].pos));
    unit_recip_over(&g, length(&g), TINY)
}

/// Average stored corner normal of a quad mesh, or geometric normal inverted if stored normals are zero.
fn quad_outward_normal(m: &Mesh) -> Vec3 {
    let mut sum = [0.0; 3];
    for n in m.nrm.view().iter() {
        sum = add(&sum, n);
    }
    if let Some(u) = unit_recip_over(&sum, length(&sum), TINY) {
        return u;
    }
    if m.shape.pos.len() >= 3 {
        let pos = m.shape.pos.view();
        let g = cross(&sub(pos.at(1), pos.at(0)), &sub(pos.at(2), pos.at(0)));
        if let Some(u) = unit_recip_over(&g, length(&g), TINY) {
            return scale(&u, -1.0);
        }
    }
    Y
}

fn quad_center(m: &Mesh) -> Vec3 {
    if m.shape.pos.len() == 0 {
        return [0.0; 3];
    }
    let pos = m.shape.pos.view();
    let mut min_p = [f64::INFINITY; 3];
    let mut max_p = [f64::NEG_INFINITY; 3];
    for p in pos.iter() {
        for k in 0..3 {
            min_p[k] = min_p[k].min(p[k]);
            max_p[k] = max_p[k].max(p[k]);
        }
    }
    std::array::from_fn(|k| (min_p[k] + max_p[k]) * 0.5)
}

/// Attempts to extract a single `kind == 2` quad mesh from the selected faces of `m`:
/// either 1 quad face directly, or 2 coplanar triangles sharing a diagonal edge forming a convex 4-corner quad.
fn extract_quad_from_faces(m: &Mesh, faces: &[u32]) -> Result<Arc<Mesh>, String> {
    if faces.is_empty() {
        return Err("no faces selected".to_owned());
    }
    if faces.len() == 1 && m.kind(faces[0]) == 2 {
        let mut b = MeshBuilder::new(2, 1);
        b.copy_face(m, faces[0]);
        return Ok(b.finish(None));
    }
    let mut tris: Vec<[CornerData; 3]> = Vec::new();
    for &f in faces {
        let r = m.corners(f);
        let tri_start = r.start / 3;
        let tri_end = r.end / 3;
        for t in tri_start..tri_end {
            tris.push(read_tri_corners(m, t));
        }
    }
    if tris.len() != 2 {
        return Err(format!("expected 1 quad face or 2 coplanar triangles forming a convex quad, got {} triangles across {} face(s)", tris.len(), faces.len()));
    }
    let (a, b) = (&tris[0], &tris[1]);
    let Some(n0) = tri_unit_normal(a) else { return Err("first triangle is degenerate".to_owned()) };
    let Some(n1) = tri_unit_normal(b) else { return Err("second triangle is degenerate".to_owned()) };

    // Match shared vertices between triangle A and triangle B within QUAD_TOL.
    let mut match_a: [Option<usize>; 3] = [None; 3];
    let mut match_b: [Option<usize>; 3] = [None; 3];
    let mut shared = 0usize;
    for ia in 0..3 {
        for ib in 0..3 {
            if match_b[ib].is_some() {
                continue;
            }
            if distance_hypot(&a[ia].pos, &b[ib].pos) <= QUAD_TOL {
                match_a[ia] = Some(ib);
                match_b[ib] = Some(ia);
                shared += 1;
                break;
            }
        }
    }
    if shared != 2 {
        return Err("the two triangles do not share a single diagonal edge".to_owned());
    }
    let ka = match_a.iter().position(Option::is_none).ok_or_else(|| "the two triangles share all vertices".to_owned())?;
    let kb = match_b.iter().position(Option::is_none).ok_or_else(|| "the two triangles share all vertices".to_owned())?;

    // Check consistent winding across the shared diagonal: A traverses u -> v, so B must traverse v -> u.
    let p = &a[ka];
    let u = &a[(ka + 1) % 3];
    let v = &a[(ka + 2) % 3];
    let q = &b[kb];
    let b_v = &b[(kb + 1) % 3];
    let b_u = &b[(kb + 2) % 3];
    if distance_hypot(&b_v.pos, &v.pos) > QUAD_TOL || distance_hypot(&b_u.pos, &u.pos) > QUAD_TOL {
        return Err("the two triangles have opposite winding across their shared edge".to_owned());
    }

    // Check all 4 quad corners are distinct.
    let quad_pos = [v.pos, p.pos, u.pos, q.pos];
    for i in 0..4 {
        for j in (i + 1)..4 {
            if distance_hypot(&quad_pos[i], &quad_pos[j]) <= QUAD_TOL {
                return Err("the two triangles do not form four distinct corners".to_owned());
            }
        }
    }

    // Check coplanarity (normal agreement + plane distance within QUAD_TOL).
    if dot(&n0, &n1) < COPLANAR_DOT_MIN
        || dot(&sub(&q.pos, &v.pos), &n0).abs() > QUAD_TOL
        || dot(&sub(&p.pos, &q.pos), &n1).abs() > QUAD_TOL
    {
        return Err("the two triangles are not coplanar".to_owned());
    }

    // Check strict convexity around perimeter [v, p, u, q] relative to winding normal n0.
    for k in 0..4 {
        let e1 = sub(&quad_pos[(k + 1) % 4], &quad_pos[k]);
        let e2 = sub(&quad_pos[(k + 2) % 4], &quad_pos[(k + 1) % 4]);
        let denom = length(&e1) * length(&e2);
        if denom <= 0.0 || dot(&cross(&e1, &e2), &n0) <= CONVEX_SIN_MIN * denom {
            return Err("the two triangles do not form a convex quad".to_owned());
        }
    }

    // Build canonical 1-face kind=2 quad: Tri1 = (v, p, u), Tri2 = (u, q, v).
    // Align Tri2's shared diagonal positions with Tri1's while preserving each triangle's own UV, normal, and trailer.
    let mut mb = MeshBuilder::new(2, 1);
    for c in [v, p, u] {
        mb.corner(c.pos, c.nrm, c.uv, &c.trailer);
    }
    mb.corner(u.pos, b_u.nrm, b_u.uv, &b_u.trailer);
    mb.corner(q.pos, q.nrm, q.uv, &q.trailer);
    mb.corner(v.pos, b_v.nrm, b_v.uv, &b_v.trailer);
    mb.face(2, m.attr(faces[0]), &[], m.hint(faces[0]));
    Ok(mb.finish(None))
}

struct FittedQuad {
    mesh: Arc<Mesh>,
    at: Vec3,
    facing: Vec3,
    size: [f64; 2],
    up: Vec3,
}

/// Fits a single quad to the largest/primary face of `m`.
fn fit_quad_to_mesh(m: &Mesh, offset_along_normal: f64) -> Result<FittedQuad, SohError> {
    if m.faces() == 0 {
        return Err(SohError::new("the mesh has no faces to fit a quad to"));
    }
    let pos = m.shape.pos.view();
    let nrm = m.nrm.view();
    let mut best_face: Option<(u32, f64, Vec3)> = None;
    for f in 0..m.faces() {
        let r = m.corners(f);
        let mut area = 0.0;
        let mut n_sum = [0.0; 3];
        let mut g_sum = [0.0; 3];
        for t in (r.start / 3)..(r.end / 3) {
            let b = t * 3;
            let (p0, p1, p2) = (pos.at(b), pos.at(b + 1), pos.at(b + 2));
            let g = cross(&sub(p1, p0), &sub(p2, p0));
            area += length(&g) * 0.5;
            g_sum = add(&g_sum, &g);
            for k in 0..3 {
                n_sum = add(&n_sum, nrm.at(b + k));
            }
        }
        let n = unit_recip_over(&n_sum, length(&n_sum), TINY)
            .or_else(|| unit_recip_over(&g_sum, length(&g_sum), TINY).map(|u| scale(&u, -1.0)))
            .unwrap_or(Y);
        if best_face.is_none_or(|(_, best_area, _)| area > best_area + 1e-9) {
            best_face = Some((f, area, n));
        }
    }
    let (best_f, area, facing) = best_face.ok_or_else(|| SohError::new("the mesh has no valid face to fit a quad to"))?;
    if area <= 1e-9 {
        return Err(SohError::new("the mesh's largest face has zero area"));
    }
    let rz = sub(&Z, &scale(&facing, dot(&Z, &facing)));
    let ry = sub(&Y, &scale(&facing, dot(&Y, &facing)));
    let up = unit_recip_over(&rz, length(&rz), TINY)
        .or_else(|| unit_recip_over(&ry, length(&ry), TINY))
        .unwrap_or(Y);
    let right = cross(&up, &facing);
    let r = m.corners(best_f);
    let origin = *pos.at(r.start);
    let (mut min_r, mut max_r) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut min_u, mut max_u) = (f64::INFINITY, f64::NEG_INFINITY);
    let mut sum_n = 0.0;
    let mut count = 0.0;
    for c in r {
        let d = sub(pos.at(c), &origin);
        let pr = dot(&d, &right);
        let pu = dot(&d, &up);
        let pn = dot(&d, &facing);
        min_r = min_r.min(pr);
        max_r = max_r.max(pr);
        min_u = min_u.min(pu);
        max_u = max_u.max(pu);
        sum_n += pn;
        count += 1.0;
    }
    let w = max_r - min_r;
    let h = max_u - min_u;
    if w <= TINY || h <= TINY {
        return Err(SohError::new("the mesh's primary face is degenerate"));
    }
    let avg_n = if count > 0.0 { sum_n / count } else { 0.0 };
    let at = add(
        &origin,
        &add(
            &scale(&right, (min_r + max_r) * 0.5),
            &add(&scale(&up, (min_u + max_u) * 0.5), &scale(&facing, avg_n + offset_along_normal)),
        ),
    );
    let raw = quad_face(&at, &up, &right, [w, h]);
    let mut cols = Columns::of(&raw);
    cols.set_attrs([(0, m.attr(best_f))]);
    Ok(FittedQuad { mesh: cols.finish(None), at, facing, size: [w, h], up })
}

/// Initializes a `Quad` part body for `target_ty` with `mesh`. For `Station*` targets converted from a non-station,
/// initializes operator placement in front of the outward quad normal via `build/new_part.rs`.
fn build_quad_part(
    d: &Arc<Design>,
    id: PartId,
    target_ty: u8,
    header: PartHeader,
    mesh: Arc<Mesh>,
    source: Option<&Part>,
    at_facing: Option<(Vec3, Vec3, [f64; 2], Vec3)>,
) -> Result<Part, SohError> {
    let base = fresh_part(target_ty, Some(id))?;
    let mut suffix = if let PartBody::Quad { suffix, .. } = &base.body { suffix.to_vec() } else { vec![] };
    let target_is_station = part_family(target_ty) == Some(Family::Station);
    let source_is_station = source.is_some_and(|s| part_family(s.ty) == Some(Family::Station));

    if target_is_station && !source_is_station {
        let (at, facing, size, up) = at_facing.unwrap_or_else(|| {
            let facing = quad_outward_normal(&mesh);
            let rz = sub(&Z, &scale(&facing, dot(&Z, &facing)));
            let ry = sub(&Y, &scale(&facing, dot(&Y, &facing)));
            let up = unit_recip_over(&rz, length(&rz), TINY)
                .or_else(|| unit_recip_over(&ry, length(&ry), TINY))
                .unwrap_or(Y);
            (quad_center(&mesh), facing, [1.0, 1.0], up)
        });
        let upright_up = if dot(&facing, &up).abs() <= 1e-6 { Some(up) } else { None };
        let built = match upright_up {
            Some(up_vec) => new_part(
                d,
                &TypeOrName::Type(f64::from(target_ty)),
                &PartGeometry::AtFacing { at, facing, size: Some(size), up: Some(up_vec) },
                None,
                &NewPartOptions::default(),
            )
            .or_else(|_| {
                new_part(
                    d,
                    &TypeOrName::Type(f64::from(target_ty)),
                    &PartGeometry::AtFacing { at, facing, size: Some(size), up: None },
                    None,
                    &NewPartOptions::default(),
                )
            }),
            None => new_part(
                d,
                &TypeOrName::Type(f64::from(target_ty)),
                &PartGeometry::AtFacing { at, facing, size: Some(size), up: None },
                None,
                &NewPartOptions::default(),
            ),
        };
        let station = built.map_err(|e| {
            SohError::new(format!("could not initialize {} operator placement: {}", part_type_name(target_ty), e.message))
        })?;
        if let PartBody::Quad { suffix: s, .. } = &station.body {
            suffix = s.to_vec();
        }
    } else if target_is_station && source_is_station {
        if let Some(src) = source {
            if let PartBody::Quad { suffix: src_suffix, .. } = &src.body {
                if let (Some(sl), Some(tl)) = (
                    station_layout(src.ty, src.header.version, src_suffix),
                    station_layout(target_ty, PART_WRITE_VERSION, &suffix),
                ) {
                    if let (Some(sp), Some(tp)) = (sl.posture, tl.posture) {
                        if let Some(&b) = src_suffix.get(sp) {
                            suffix[tp] = b & 0x7f;
                        }
                    }
                    if let (Some(so), Some(to)) = (sl.operator, tl.operator) {
                        if so + 24 <= src_suffix.len() && to + 24 <= suffix.len() {
                            suffix[to..to + 24].copy_from_slice(&src_suffix[so..so + 24]);
                        }
                    }
                    // Preserve operator facing point if present on source station.
                    if let (Some(sf), Some(tp)) = (sl.facing, tl.posture) {
                        if sf + 24 <= src_suffix.len() {
                            if let Some(tf) = tl.facing {
                                if tf + 24 <= suffix.len() {
                                    suffix[tf..tf + 24].copy_from_slice(&src_suffix[sf..sf + 24]);
                                    suffix[tp] |= 0x80;
                                }
                            } else if tl.extras <= suffix.len() {
                                let mut next = Vec::with_capacity(suffix.len() + 24);
                                next.extend_from_slice(&suffix[..tl.extras]);
                                next.extend_from_slice(&src_suffix[sf..sf + 24]);
                                next.extend_from_slice(&suffix[tl.extras..]);
                                next[tp] |= 0x80;
                                suffix = next;
                            }
                        }
                    }
                }
            }
        }
    }

    let mut part = base.with_header(header).with_body(PartBody::Quad { mesh, suffix: suffix.into() });
    part.stored_ty = None;
    part.read_version = None;
    if let Some(src) = source {
        part = carry_shared_fields(src, part)?;
    }
    Ok(part)
}

fn build_list_part(d: &Design, id: PartId, target_ty: u8, header: PartHeader, mesh: Arc<Mesh>, source: &Part) -> Result<Part, SohError> {
    let base = fresh_part(target_ty, Some(id))?;
    let suffix = if let PartBody::List { suffix, .. } = &base.body { suffix.clone() } else { [].into() };
    let mut part = base.with_header(header).with_body(PartBody::List { mesh, suffix });
    part.stored_ty = None;
    part.read_version = None;
    if target_ty == ROOM_VOID && d.head.design_type == DesignType::Spacecraft {
        let mut settings = Map::new();
        settings.insert("gravity".to_owned(), Value::Num(GRAVITY_ARTIFICIAL));
        part = write_settings(&part, &settings)?;
    }
    carry_shared_fields(source, part)
}

fn build_state_part(id: PartId, target_ty: u8, header: PartHeader, mesh: Arc<Mesh>, source: &Part) -> Result<Part, SohError> {
    if mesh.faces() == 0 {
        return Err(SohError::new("cannot initialize a state part from an empty mesh"));
    }
    let mut part = match target_ty {
        DOOR => {
            let built = make_door(id, &mesh, &DoorOptions::default())?;
            let PartBody::State(s) = &built.body else {
                return Err(SohError::new("internal error: door builder did not produce a state body"));
            };
            // Keep Closed visible as the current state (not make_door's empty Open state).
            let body = StateBody { current: DOOR_CLOSED, meshes: s.meshes.clone(), rest: s.rest.clone(), memo: OnceLock::new() };
            built.with_header(header).with_body(PartBody::State(Arc::new(body)))
        }
        LANDING_GEAR => make_landing_gear(id, &mesh, &MakeLandingGearOpts::default())?.with_header(header),
        LIFT => {
            let base = fresh_part(LIFT, Some(id))?;
            let lift = encode_lift(&base, LIFT_CAR, Box::new([StateMesh { state: LIFT_CAR, mesh }]), decode_lift(&base)?)?;
            lift.with_header(header)
        }
        TURRET => {
            let base = fresh_part(TURRET, Some(id))?;
            let origin = box_of(mesh.shape.pos.view().iter()).map_or([0.0; 3], |b| std::array::from_fn(|i| (b.min[i] + b.max[i]) * 0.5));
            let rest = turret_fields(&TurretPoints {
                base_axis: Z,
                base_pivot: add(&origin, &clearances::TURRET_BASE_PIVOT_OFFSET_FT),
                gun_axis: X,
                gun_emit_loc: add(&origin, &clearances::TURRET_GUN_EMIT_OFFSET_FT),
                gun_emit_vec: Y,
                gunner_location: add(&origin, &clearances::TURRET_GUNNER_OFFSET_FT),
                gun_pivot: add(&origin, &clearances::TURRET_GUN_PIVOT_OFFSET_FT),
                ..TurretPoints::default()
            });
            let state = StateId(0);
            let meshes = Box::new([StateMesh { state, mesh: as_stored(&mesh) }]);
            base.with_header(header).with_body(PartBody::State(Arc::new(StateBody { current: state, meshes, rest: rest.into(), memo: OnceLock::new() })))
        }
        _ => return Err(SohError::new(format!("cannot build state part type {}", part_type_name(target_ty)))),
    };
    part.stored_ty = None;
    part.read_version = None;
    carry_shared_fields(source, part)
}

fn build_path_part(id: PartId, target_ty: u8, header: PartHeader, source: &Part, what: &str) -> Result<Part, SohError> {
    let ends = path_ends(source).copied().ok_or_else(|| SohError::new(format!("{what}: source path endpoints could not be read")))?;
    let body = match target_ty {
        PATH_WALK => path_body(false, &ends[0], &ends[1], &[0.0; 3]),
        PATH_LADDER => {
            let span = sub(&ends[1], &ends[0]);
            let dir = unit_recip_over(&span, length(&span), TINY).unwrap_or(Z);
            let ry = sub(&Y, &scale(&dir, dot(&Y, &dir)));
            let rx = sub(&X, &scale(&dir, dot(&X, &dir)));
            let facing = unit_recip_over(&ry, length(&ry), TINY)
                .or_else(|| unit_recip_over(&rx, length(&rx), TINY))
                .unwrap_or(X);
            path_body(true, &ends[0], &ends[1], &facing)
        }
        FENCE => fence_body(&ends[0], &ends[1]),
        _ => return Err(SohError::new(format!("{what}: {} is not a path part type", part_type_name(target_ty)))),
    };
    let base = fresh_part(target_ty, Some(id))?;
    let mut part = base.with_header(header).with_body(PartBody::Path(body.into()));
    part.stored_ty = None;
    part.read_version = None;
    Ok(part)
}

/// Copies shared settings (`m_Module` across Station/Console/Turret, `m_Color` across light lenses) when both support them.
fn carry_shared_fields(source: &Part, target: Part) -> Result<Part, SohError> {
    let mut map = Map::new();
    for key in ["module", "color"] {
        if let (Some(val), Some(_)) = (setting_of(source, key), setting_of(&target, key)) {
            map.insert(key.to_owned(), val.to_value());
        }
    }
    if map.is_empty() {
        Ok(target)
    } else {
        write_settings(&target, &map)
    }
}

/// Returns the mesh for a `State` part's selected state (`opts.state` or `current`).
fn state_mesh_of(source: &Part, requested: Option<StateId>, what: &str) -> Result<Arc<Mesh>, SohError> {
    let PartBody::State(s) = &source.body else {
        return Err(SohError::new(format!("{what}: source part is not a state part")));
    };
    let target_state = requested.unwrap_or(s.current);
    let found = s.meshes.iter().find(|m| m.state == target_state).ok_or_else(|| {
        SohError::new(format!("{what}: part {} has no state {}", source.id, target_state))
    })?;
    if found.mesh.faces() == 0 {
        return Err(SohError::new(format!("{what}: state {} of part {} has no faces", target_state, source.id)));
    }
    Ok(found.mesh.clone())
}

fn room_group_matches(d: &Design, r: &RoomRecord, group: &[u16]) -> bool {
    if r.name.to_units() == group {
        return true;
    }
    r.parts.iter().filter_map(|p| p.part).filter_map(|pid| d.parts.held(pid)).any(|p| {
        matches!(p.ty, ROOM | ROOM_VOID) && p.header.group.as_deref() == Some(group)
    })
}

fn should_clear_group_for_room(d: &Design, c: &Companion, source: &Part, target_ty: u8) -> bool {
    if target_ty != ROOM || source.ty == ROOM {
        return false;
    }
    let Some(group) = source.header.group.as_deref() else { return false };
    if group.is_empty() {
        return false;
    }
    if c.rooms.as_ref().is_some_and(|rooms| rooms.rooms.values().any(|r| room_group_matches(d, r, group))) {
        return true;
    }
    crate::model::commands::held_parts(d).any(|p| {
        p.id != source.id && matches!(p.ty, ROOM | ROOM_VOID) && p.header.group.as_deref() == Some(group)
    })
}

/// Reconciles companion state after converting `id` in place from `source_ty` to `target_ty`.
fn reconcile_companion(
    mut c: Arc<Companion>,
    id: PartId,
    source_ty: u8,
    target_ty: u8,
) -> Result<Arc<Companion>, SohError> {
    // 1. Detach room-owned part when converted to an ineligible type (Hull, RoomVoid, Room).
    if is_room_ineligible(target_ty) {
        if let Some(entry) = &c.rooms {
            let mut next_entry: Option<RoomsEntry> = None;
            for (k, r) in entry.rooms.iter() {
                let owns = r.parts.iter().any(|p| p.part == Some(id));
                let belongs = r.belongs.add.contains(&id) || r.belongs.remove.contains(&id);
                let uses = r.uses.iter().any(|u| u.part == id || u.to == id);
                if owns || belongs || uses {
                    let mut nr = (**r).clone();
                    nr.parts.retain(|p| p.part != Some(id));
                    nr.belongs.add.retain(|x| *x != id);
                    nr.belongs.remove.retain(|x| *x != id);
                    nr.uses.retain(|u| u.part != id && u.to != id);
                    next_entry.get_or_insert_with(|| (**entry).clone()).rooms.insert(k.clone(), Arc::new(nr));
                }
            }
            for (k, l) in entry.links.iter() {
                let is_part = l.part == Some(id);
                let owns = l.parts.iter().any(|p| p.part == Some(id));
                if is_part || owns {
                    let mut nl: RoomLink = (**l).clone();
                    if is_part {
                        nl.part = None;
                    }
                    nl.parts.retain(|p| p.part != Some(id));
                    next_entry.get_or_insert_with(|| (**entry).clone()).links.insert(k.clone(), Arc::new(nl));
                }
            }
            if let Some(updated) = next_entry {
                c = Arc::new(Companion { rooms: Some(Arc::new(updated)), ..(*c).clone() });
            }
        }
    }

    // 2. Remove orphaned stationSets anchor entry when converting anchor -> non-anchor,
    //    or remove from other stations' add lists when converting non-anchor -> anchor.
    if is_anchor(source_ty) && !is_anchor(target_ty) {
        if c.station_sets.contains_key(&id) {
            let mut sets = (*c.station_sets).clone();
            sets.remove(&id);
            c = Arc::new(Companion { station_sets: Arc::new(sets), ..(*c).clone() });
        }
    } else if !is_anchor(source_ty) && is_anchor(target_ty) {
        if c.station_sets.values().any(|s| s.add.contains(&id)) {
            let mut sets = (*c.station_sets).clone();
            sets.retain(|_, s| {
                s.add.retain(|x| *x != id);
                !(s.add.is_empty() && s.remove.is_empty() && s.extra.is_none())
            });
            c = Arc::new(Companion { station_sets: Arc::new(sets), ..(*c).clone() });
        }
    }

    // 3. Clean orphaned surface.overlays references when converting Hull -> non-hull.
    if source_ty == HULL && target_ty != HULL {
        if let Some(s) = &c.surface {
            if s.overlays.as_ref().is_some_and(|o| o.contains_key(&id)) {
                let mut overlays = (**s.overlays.as_ref().unwrap()).clone();
                overlays.remove(&id);
                let next_overlays = (!overlays.is_empty()).then(|| Arc::new(overlays));
                let next_surface = Arc::new(SurfaceEntry { overlays: next_overlays, ..(**s).clone() });
                c = Arc::new(Companion { surface: Some(next_surface), ..(*c).clone() });
            }
        }
    }

    // 4. Clear incompatible primitive body drawing metadata (keep compatible Hull <-> Mesh primitives).
    if !matches!((source_ty, target_ty), (HULL, MESH) | (MESH, HULL)) {
        if let Some(of) = drawing_of(&c, id) {
            if let Drawing::Body(mut b) = (*of.drawing).clone() {
                if b.primitive.is_some() {
                    b.primitive = None;
                    c = with_drawing(&c, of.part, Some(Drawing::Body(b)))?;
                }
            }
        }
    }

    Ok(c)
}

fn all_face_indices(m: &Mesh) -> Vec<u32> {
    (0..m.faces()).collect()
}

fn parse_face_indices(v: &Value, face_count: u32, what: &str) -> Result<Vec<u32>, SohError> {
    match v {
        Value::Str(s) if s == "all" => {
            if face_count == 0 {
                return Err(SohError::new(format!("{what}: part has no faces")));
            }
            Ok((0..face_count).collect())
        }
        Value::List(l) => {
            if l.is_empty() {
                return Err(SohError::new(format!("{what}: select at least one face")));
            }
            let mut out = BTreeSet::new();
            for x in l {
                let Value::Num(n) = x else {
                    return Err(SohError::new(format!("{what}: face indices must be whole numbers from 0")));
                };
                if !n.is_finite() || n.fract() != 0.0 || *n < 0.0 || *n >= f64::from(face_count) {
                    return Err(SohError::new(format!("{what}: face index {n} is out of range (part has {face_count} faces)")));
                }
                out.insert(*n as u32);
            }
            Ok(out.into_iter().collect())
        }
        _ => Err(SohError::new(format!("{what}: faces must be 'all' or a list of face numbers"))),
    }
}

/// Performs an in-place part type conversion for `changePartType` (or single-face `extractFaceToPart` fallback).
fn convert_in_place<'a>(
    before: &'a State,
    id: PartId,
    target_ty: u8,
    opts: ConvertOpts,
    what: &str,
) -> Result<Made<'a>, SohError> {
    let d = before.design();
    let source = d.parts.held(id).ok_or_else(|| SohError::new(format!("{what}: there is no part {id}")))?;
    let source_ty = source.ty;
    if source_ty == target_ty {
        return Ok(Made::unchanged(before));
    }
    let src_kind = source.kind();
    let dst_kind = part_kind_of(target_ty).ok_or_else(|| SohError::new(format!("{what}: unknown target part type {target_ty}")))?;
    let src_name = part_type_name(source_ty);
    let dst_name = part_type_name(target_ty);

    // Prepare header (clear group only if converting a room-owned part to Room would corrupt that room's light).
    let mut header = header_for_new_body(&source.header);
    let cleared_group = should_clear_group_for_room(d, before.companion(), source, target_ty);
    if cleared_group {
        header.group = None;
    }

    // Handle multi-face List/State -> Quad with quadMode: 'addFront' separately (leaves source untouched).
    if matches!((src_kind, dst_kind), (PartKind::List | PartKind::State, PartKind::Quad)) {
        let src_mesh = match src_kind {
            PartKind::List => match &source.body {
                PartBody::List { mesh, .. } => mesh.clone(),
                _ => unreachable!(),
            },
            PartKind::State => state_mesh_of(source, opts.state, what)?,
            _ => unreachable!(),
        };
        let all = all_face_indices(&src_mesh);
        let single_quad = extract_quad_from_faces(&src_mesh, &all).ok();
        let (quad_mesh, at_facing, add_front) = match single_quad {
            Some(qm) => (qm, None, false),
            None => match opts.quad_mode {
                None => {
                    return Err(SohError::new(format!(
                        "{what}: needsQuadMode — part {id} ({src_name}) has {} faces; pass opts.quadMode 'fit' to replace it with a fitted quad or 'addFront' to keep it and add a quad on its front face",
                        src_mesh.faces()
                    )));
                }
                Some(QuadMode::Fit) => {
                    let fitted = fit_quad_to_mesh(&src_mesh, 0.0)?;
                    (fitted.mesh, Some((fitted.at, fitted.facing, fitted.size, fitted.up)), false)
                }
                Some(QuadMode::AddFront) => {
                    let fitted = fit_quad_to_mesh(&src_mesh, ADD_FRONT_OFFSET_FT)?;
                    (fitted.mesh, Some((fitted.at, fitted.facing, fitted.size, fitted.up)), true)
                }
            },
        };

        if add_front {
            let new_id = free_part_id(d);
            let added_header = header_for_added_part(&source.header);
            let new_part = Arc::new(build_quad_part(d, new_id, target_ty, added_header, quad_mesh, None, at_facing)?);
            check_part_round_trip(&new_part)?;
            let (next_design, told) = add_part(d, &new_part)?;
            let before_comp = before.companion().clone();
            return Ok(Made::new(next_design, told).recording(move |c, _| {
                Ok(joined_by_new(&c, &before_comp, &[id], &[new_id]))
            }));
        }

        let next_part = Arc::new(build_quad_part(d, id, target_ty, header, quad_mesh, Some(source), at_facing)?);
        check_part_round_trip(&next_part)?;
        let place = d.parts.place_of(id).ok_or_else(|| SohError::new(format!("{what}: part {id} is missing from the part list")))?;
        let next_design = d.with_parts(d.parts.with_replaced(&[(place, next_part)]));
        let mut made = Made::new(next_design, ChangeEvent::parts(vec![], vec![], vec![id]));
        if cleared_group {
            made = made.telling([format!("Cleared group name on part {id} when converting it to Room so it does not affect the original room's light.")]);
        }
        return Ok(made.recording(move |c, _| reconcile_companion(c, id, source_ty, target_ty)));
    }

    let next_part = match (src_kind, dst_kind) {
        (PartKind::List, PartKind::List) => {
            let PartBody::List { mesh, .. } = &source.body else { unreachable!() };
            Arc::new(build_list_part(d, id, target_ty, header, mesh.clone(), source)?)
        }
        (PartKind::Quad, PartKind::Quad) => {
            let PartBody::Quad { mesh, .. } = &source.body else { unreachable!() };
            Arc::new(build_quad_part(d, id, target_ty, header, mesh.clone(), Some(source), None)?)
        }
        (PartKind::Quad, PartKind::List) => {
            let PartBody::Quad { mesh, .. } = &source.body else { unreachable!() };
            Arc::new(build_list_part(d, id, target_ty, header, mesh.clone(), source)?)
        }
        (PartKind::State, PartKind::List) => {
            let mesh = state_mesh_of(source, opts.state, what)?;
            Arc::new(build_list_part(d, id, target_ty, header, mesh, source)?)
        }
        (PartKind::State, PartKind::State) => {
            let mesh = state_mesh_of(source, opts.state, what)?;
            Arc::new(build_state_part(id, target_ty, header, mesh, source)?)
        }
        (PartKind::List, PartKind::State) => {
            let PartBody::List { mesh, .. } = &source.body else { unreachable!() };
            Arc::new(build_state_part(id, target_ty, header, mesh.clone(), source)?)
        }
        (PartKind::Quad, PartKind::State) => {
            let PartBody::Quad { mesh, .. } = &source.body else { unreachable!() };
            Arc::new(build_state_part(id, target_ty, header, mesh.clone(), source)?)
        }
        (PartKind::Path, PartKind::Path) => {
            Arc::new(build_path_part(id, target_ty, header, source, what)?)
        }
        _ => {
            return Err(SohError::new(format!(
                "{what}: cannot convert {src_name} ({}) to {dst_name} ({}) because their geometry kinds are incompatible",
                src_kind.name(),
                dst_kind.name()
            )));
        }
    };

    check_part_round_trip(&next_part)?;
    let place = d.parts.place_of(id).ok_or_else(|| SohError::new(format!("{what}: part {id} is missing from the part list")))?;
    let next_design = d.with_parts(d.parts.with_replaced(&[(place, next_part)]));
    let mut made = Made::new(next_design, ChangeEvent::parts(vec![], vec![], vec![id]));
    if cleared_group {
        made = made.telling([format!("Cleared group name on part {id} when converting it to Room so it does not affect the original room's light.")]);
    }
    Ok(made.recording(move |c, _| reconcile_companion(c, id, source_ty, target_ty)))
}

#[derive(Clone)]
struct ChangePartType {
    part: PartId,
    target_type: TypeOrName,
    opts: ConvertOpts,
}

impl Op for ChangePartType {
    fn label(&self) -> String {
        format!("Change type of part {}", self.part)
    }

    fn run<'a>(&'a self, before: &'a State, _cx: &mut Cx) -> Result<Made<'a>, SohError> {
        let what = format!("can't change part {}", self.part);
        let target = reference_of(&self.target_type)?;
        check_target_legal(before.design(), target.ty, &what)?;
        convert_in_place(before, self.part, target.ty, self.opts, &what)
    }
}

#[derive(Clone)]
struct ExtractFaceToPart {
    part: PartId,
    faces: Value,
    target_type: TypeOrName,
    opts: ConvertOpts,
}

impl Op for ExtractFaceToPart {
    fn label(&self) -> String {
        format!("Make face of part {} into part", self.part)
    }

    fn run<'a>(&'a self, before: &'a State, _cx: &mut Cx) -> Result<Made<'a>, SohError> {
        let d = before.design();
        let what = format!("can't extract faces from part {}", self.part);
        let source = d.parts.held(self.part).ok_or_else(|| SohError::new(format!("{what}: there is no part {}", self.part)))?;
        let PartBody::List { mesh, .. } = &source.body else {
            return Err(SohError::new(format!("{what}: only face-list parts can have faces extracted")));
        };
        let target = reference_of(&self.target_type)?;
        check_target_legal(d, target.ty, &what)?;
        if part_kind_of(target.ty) != Some(PartKind::Quad) {
            return Err(SohError::new(format!("{what}: target type {} must be a quad part type", part_type_name(target.ty))));
        }

        let face_indices = parse_face_indices(&self.faces, mesh.faces(), &what)?;
        let quad_mesh = extract_quad_from_faces(mesh, &face_indices).map_err(|why| SohError::new(format!("{what}: {why}")))?;

        // If removing the selected face(s) would leave 0 faces, convert in place via changePartType.
        if face_indices.len() == mesh.faces() as usize {
            return convert_in_place(before, self.part, target.ty, self.opts, &what);
        }

        // Remove extracted face(s) from the source part to avoid Z-fighting.
        let remove_set: BTreeSet<u32> = face_indices.iter().copied().collect();
        let mut mb = MeshBuilder::new(0, (mesh.faces() as usize).saturating_sub(remove_set.len()));
        for f in 0..mesh.faces() {
            if !remove_set.contains(&f) {
                mb.copy_face(mesh, f);
            }
        }
        let remaining = mb.finish(None);
        let updated_source = Arc::new(clear_silhouette(&with_mesh(source, remaining))?);
        check_part_round_trip(&updated_source)?;

        let new_id = free_part_id(d);
        let added_header = header_for_added_part(&source.header);
        let new_part = Arc::new(build_quad_part(d, new_id, target.ty, added_header, quad_mesh, None, None)?);
        check_part_round_trip(&new_part)?;

        let place = d.parts.place_of(self.part).ok_or_else(|| SohError::new(format!("{what}: part {} is missing from the part list", self.part)))?;
        let replaced = d.with_parts(d.parts.with_replaced(&[(place, updated_source)]));
        let (next_design, _) = add_part(&replaced, &new_part)?;

        let source_id = self.part;
        let before_comp = before.companion().clone();
        Ok(Made::new(next_design, ChangeEvent::parts(vec![new_id], vec![], vec![source_id])).recording(move |c, _| {
            Ok(joined_by_new(&c, &before_comp, &[source_id], &[new_id]))
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::companion::groups::PartGroup;
    use crate::companion::{Belongs, OwnedJob, OwnedPart, RoomRecord, RoomSurfaces, RoomsEntry, Space, StationSet, SurfaceEntry, Walked};
    use crate::format::build::box_faces;
    use crate::format::part_types::{
        BARRIER, BUILD_ZONE, CITIZEN_POST, CONSOLE_HELM, DECAL, DOOR, FENCE, HULL, LANDING_GEAR,
        LIFT, LIGHT_LENS, LIVESTOCK_POST, MESH, NAV_LIGHT_LENS, OLD_PLAN, PATH_LADDER, PATH_WALK,
        ROOM, ROOM_VOID, ROTATING_BEACON_LENS, SHRUB, SITE, SPACECRAFT_PARKING_SPOT,
        STATION_DESIGNER, STATION_HELM, STROBE_LENS, TREE, TURRET,
    };
    use crate::format::parts::{BIT_HIDE, BIT_LOCK};
    use crate::format::binary::{QStr, Reader};
    use crate::model::change::Who;
    use crate::model::document::DesignDocument;
    use crate::model::edit::{Budget, Command, Edit};
    use crate::model::mat4::identity;
    use crate::model::op_table::Side;
    use crate::model::testing::{design, plain};

    fn call(name: &str, args: Vec<Value>) -> Value {
        let mut m = Map::new();
        m.insert("op".to_owned(), Value::Str(name.to_owned()));
        m.insert("args".to_owned(), Value::List(args));
        Value::Obj(m)
    }

    fn cmd(name: &str, args: Vec<Value>) -> Command {
        Command::one(Edit::read(call(name, args), Side::Design, &mut Budget::default()).unwrap())
    }

    fn obj(entries: Vec<(&str, Value)>) -> Value {
        let mut m = Map::new();
        for (k, v) in entries {
            m.insert(k.to_owned(), v);
        }
        Value::Obj(m)
    }

    fn qstr(s: &str) -> QStr {
        s.encode_utf16().collect()
    }

    fn one_quad(at: Vec3, up: Vec3, right: Vec3, size: [f64; 2]) -> Arc<Mesh> {
        quad_face(&at, &up, &right, size)
    }

    fn two_tri_quad(jitter: f64) -> Arc<Mesh> {
        // Two coplanar triangles forming a 4x2 quad on plane y = 0 with outward normal [0, +1, 0].
        // CW winding seen from +y (matching Shores of Hazeron convention).
        let n = [0.0, 1.0, 0.0];
        let ll = [2.0, 0.0, 0.0];
        let ul = [2.0, 0.0, 2.0];
        let ur = [-2.0, jitter, 2.0];
        let lr = [-2.0, 0.0, 0.0];
        let attr = [0x01u8, 3]; // color theme 3
        let mut b = MeshBuilder::new(2, 2);
        // Tri 0: (ll, ul, ur)
        b.corner(ll, n, [0.0, 0.0], &[0]);
        b.corner(ul, n, [0.0, 1.0], &[0]);
        b.corner(ur, n, [1.0, 1.0], &[0]);
        b.face(1, &attr, &[], None);
        // Tri 1: (ur, lr, ll)
        b.corner(ur, n, [1.0, 1.0], &[0]);
        b.corner(lr, n, [1.0, 0.0], &[0]);
        b.corner(ll, n, [0.0, 0.0], &[0]);
        b.face(1, &attr, &[], None);
        b.finish(None)
    }

    fn list_part(id: u16, ty: u8, mesh: Arc<Mesh>) -> Arc<Part> {
        let base = fresh_part(ty, Some(PartId(id))).unwrap();
        Arc::new(with_mesh(&base, mesh))
    }

    fn station_operator_pos(p: &Part) -> Option<Vec3> {
        let PartBody::Quad { suffix, .. } = &p.body else { return None };
        let l = station_layout(p.ty, p.header.version, suffix)?;
        let at = l.operator?;
        Reader { data: suffix, pos: at }.point().ok()
    }

    #[test]
    fn change_part_type_matrix() {
        let box_m = box_faces(&[0.0; 3], &[2.0, 2.0, 2.0]);
        let quad_m = one_quad([0.0; 3], [0.0, 0.0, 1.0], [-1.0, 0.0, 0.0], [2.0, 2.0]);
        let walk_p = fresh_part(PATH_WALK, Some(PartId(4))).unwrap();
        let walk_p = Arc::new(walk_p.with_body(PartBody::Path(path_body(false, &[0.0, 0.0, 0.0], &[0.0, 0.0, 8.0], &[0.0; 3]).into())));

        let base = design(vec![
            list_part(1, MESH, box_m.clone()),
            Arc::new(fresh_part(STATION_HELM, Some(PartId(2))).unwrap().with_body(PartBody::Quad { mesh: quad_m.clone(), suffix: if let PartBody::Quad { suffix, .. } = &fresh_part(STATION_HELM, Some(PartId(2))).unwrap().body { suffix.clone() } else { [].into() } })),
            Arc::new(make_door(PartId(3), &box_m, &DoorOptions::default()).unwrap().with_body({
                let d = make_door(PartId(3), &box_m, &DoorOptions::default()).unwrap();
                let PartBody::State(s) = &d.body else { unreachable!() };
                PartBody::State(Arc::new(StateBody { current: DOOR_CLOSED, meshes: s.meshes.clone(), rest: s.rest.clone(), memo: OnceLock::new() }))
            })),
            walk_p,
        ]);
        let mut doc = DesignDocument::new(base, None).unwrap();

        // List -> List
        doc.apply(&cmd("changePartType", vec![Value::Num(1.0), Value::Str("Hull".to_owned())]), Who::USER, &mut Cx::default()).unwrap();
        assert_eq!(doc.part(PartId(1)).unwrap().ty, HULL);
        assert_eq!(doc.part(PartId(1)).unwrap().meshes().next().unwrap().faces(), 6);

        // List -> State (Door keeps Closed current!)
        doc.apply(&cmd("changePartType", vec![Value::Num(1.0), Value::Str("Door".to_owned())]), Who::USER, &mut Cx::default()).unwrap();
        let d_part = doc.part(PartId(1)).unwrap();
        assert_eq!(d_part.ty, DOOR);
        let PartBody::State(ds) = &d_part.body else { panic!("expected state") };
        assert_eq!(ds.current, DOOR_CLOSED);

        // State -> State (Door -> LandingGear)
        doc.apply(&cmd("changePartType", vec![Value::Num(1.0), Value::Str("LandingGear".to_owned())]), Who::USER, &mut Cx::default()).unwrap();
        assert_eq!(doc.part(PartId(1)).unwrap().ty, LANDING_GEAR);

        // State -> List (LandingGear -> Mesh)
        doc.apply(&cmd("changePartType", vec![Value::Num(1.0), Value::Str("Mesh".to_owned())]), Who::USER, &mut Cx::default()).unwrap();
        assert_eq!(doc.part(PartId(1)).unwrap().ty, MESH);
        assert_eq!(doc.part(PartId(1)).unwrap().meshes().next().unwrap().faces(), 6);

        // Quad -> Quad (StationHelm -> ConsoleHelm)
        doc.apply(&cmd("changePartType", vec![Value::Num(2.0), Value::Str("ConsoleHelm".to_owned())]), Who::USER, &mut Cx::default()).unwrap();
        assert_eq!(doc.part(PartId(2)).unwrap().ty, CONSOLE_HELM);

        // Quad -> State (ConsoleHelm -> Door keeps Closed current)
        doc.apply(&cmd("changePartType", vec![Value::Num(2.0), Value::Str("Door".to_owned())]), Who::USER, &mut Cx::default()).unwrap();
        let PartBody::State(qds) = &doc.part(PartId(2)).unwrap().body else { panic!("expected state") };
        assert_eq!(qds.current, DOOR_CLOSED);

        // State -> Quad (Door -> ConsoleHelm, 1 quad face in Closed state!)
        doc.apply(&cmd("changePartType", vec![Value::Num(2.0), Value::Str("ConsoleHelm".to_owned()), obj(vec![("state", Value::Num(0.0))])]), Who::USER, &mut Cx::default()).unwrap();
        assert_eq!(doc.part(PartId(2)).unwrap().ty, CONSOLE_HELM);

        // Quad -> List (ConsoleHelm -> Decal)
        doc.apply(&cmd("changePartType", vec![Value::Num(2.0), Value::Str("Decal".to_owned())]), Who::USER, &mut Cx::default()).unwrap();
        assert_eq!(doc.part(PartId(2)).unwrap().ty, DECAL);
        assert_eq!(doc.part(PartId(2)).unwrap().meshes().next().unwrap().faces(), 1);

        // List (1 quad) -> Quad (StationHelm)
        doc.apply(&cmd("changePartType", vec![Value::Num(2.0), Value::Str("StationHelm".to_owned())]), Who::USER, &mut Cx::default()).unwrap();
        assert_eq!(doc.part(PartId(2)).unwrap().ty, STATION_HELM);

        // Path -> Path (PathWalk -> PathLadder)
        doc.apply(&cmd("changePartType", vec![Value::Num(4.0), Value::Str("PathLadder".to_owned())]), Who::USER, &mut Cx::default()).unwrap();
        let lad = doc.part(PartId(4)).unwrap();
        assert_eq!(lad.ty, PATH_LADDER);
        assert_eq!(path_ends(lad), Some(&[[0.0, 0.0, 0.0], [0.0, 0.0, 8.0]]));

        // Path -> Path (PathLadder -> PathWalk)
        doc.apply(&cmd("changePartType", vec![Value::Num(4.0), Value::Str("PathWalk".to_owned())]), Who::USER, &mut Cx::default()).unwrap();
        assert_eq!(doc.part(PartId(4)).unwrap().ty, PATH_WALK);

        // Incompatible cross-kind swaps refused cleanly.
        assert!(doc.apply(&cmd("changePartType", vec![Value::Num(4.0), Value::Str("Mesh".to_owned())]), Who::USER, &mut Cx::default()).is_err());
        assert!(doc.apply(&cmd("changePartType", vec![Value::Num(1.0), Value::Str("PathWalk".to_owned())]), Who::USER, &mut Cx::default()).is_err());
        assert!(doc.apply(&cmd("changePartType", vec![Value::Num(2.0), Value::Str("PathWalk".to_owned())]), Who::USER, &mut Cx::default()).is_err());
        assert!(doc.apply(&cmd("changePartType", vec![Value::Num(3.0), Value::Str("PathWalk".to_owned())]), Who::USER, &mut Cx::default()).is_err());

        // List -> State (Lift, Turret)
        doc.apply(&cmd("changePartType", vec![Value::Num(1.0), Value::Num(f64::from(LIFT))]), Who::USER, &mut Cx::default()).unwrap();
        assert_eq!(doc.part(PartId(1)).unwrap().ty, LIFT);
        doc.apply(&cmd("changePartType", vec![Value::Num(1.0), Value::Num(f64::from(TURRET))]), Who::USER, &mut Cx::default()).unwrap();
        assert_eq!(doc.part(PartId(1)).unwrap().ty, TURRET);
        // Barrier is also valid List.
        doc.apply(&cmd("changePartType", vec![Value::Num(1.0), Value::Str("Barrier".to_owned())]), Who::USER, &mut Cx::default()).unwrap();
        assert_eq!(doc.part(PartId(1)).unwrap().ty, BARRIER);
    }

    #[test]
    fn change_part_type_coplanar_two_tri_to_helm() {
        // Slight float noise within ~1e-4 tolerance.
        let m = two_tri_quad(5e-5);
        let mut doc = DesignDocument::new(design(vec![list_part(1, MESH, m)]), None).unwrap();
        doc.apply(&cmd("changePartType", vec![Value::Num(1.0), Value::Str("StationHelm".to_owned())]), Who::USER, &mut Cx::default()).unwrap();
        let helm = doc.part(PartId(1)).unwrap();
        assert_eq!(helm.ty, STATION_HELM);
        assert_eq!(helm.kind(), PartKind::Quad);
        let qm = helm.meshes().next().unwrap();
        assert_eq!(qm.faces(), 1);
        assert_eq!(qm.kind(0), 2);
        // Material preserved.
        assert_eq!(qm.attr(0), &[0x01, 3]);
        // Outward normal preserved (+y).
        let n = qm.nrm.view().at(0);
        assert!((n[1] - 1.0).abs() < 1e-4, "expected +y normal, got {n:?}");
        // Operator placed in front of outward normal (+y side of screen at y = 0).
        let op_pos = station_operator_pos(helm).expect("operator position");
        assert!(op_pos[1] > 0.5, "expected operator in front of +y normal, got {op_pos:?}");
    }

    #[test]
    fn change_part_type_multi_face_quad_mode() {
        let box_m = box_faces(&[0.0, 0.0, 0.0], &[4.0, 1.0, 2.0]);
        let p = Arc::new(plain(1, MESH, 0, PartBody::List { mesh: box_m, suffix: [].into() }).with_header(PartHeader {
            group: Some(qstr("Bridge")),
            ..plain(1, MESH, 0, PartBody::List { mesh: MeshBuilder::new(0, 0).finish(None), suffix: [].into() }).header
        }));
        let comp = Arc::new(Companion {
            groups: Some(Arc::new([("group-1".into(), PartGroup { name: "Console".into(), parts: vec![PartId(1)], rooms: vec![], within: None, extra: None })].into_iter().collect())),
            ..Companion::default()
        });
        let mut doc = DesignDocument::new(design(vec![p]), Some(comp)).unwrap();

        // Missing quadMode refuses with needsQuadMode.
        let err = match doc.apply(&cmd("changePartType", vec![Value::Num(1.0), Value::Str("StationHelm".to_owned())]), Who::USER, &mut Cx::default()) {
            Err(e) => e,
            Ok(_) => panic!("expected needsQuadMode refusal"),
        };
        assert!(err.message.contains("needsQuadMode"), "unexpected error: {}", err.message);

        // quadMode: 'addFront' leaves source untouched and adds a new Quad part inheriting group & collection.
        let res = doc.apply(&cmd("changePartType", vec![Value::Num(1.0), Value::Str("StationHelm".to_owned()), obj(vec![("quadMode", Value::Str("addFront".to_owned()))])]), Who::USER, &mut Cx::default()).unwrap();
        let added = res.event.ids.as_ref().unwrap().added.clone();
        assert_eq!(added.len(), 1);
        let new_id = added[0];
        assert_eq!(doc.part(PartId(1)).unwrap().ty, MESH);
        assert_eq!(doc.part(PartId(1)).unwrap().meshes().next().unwrap().faces(), 6);
        let new_p = doc.part(new_id).unwrap();
        assert_eq!(new_p.ty, STATION_HELM);
        assert_eq!(new_p.header.group, Some(qstr("Bridge")));
        assert!(doc.companion().groups.as_ref().unwrap().get(&"group-1".into()).unwrap().parts.contains(&new_id));

        // quadMode: 'fit' replaces part 1 in place preserving PartId.
        doc.apply(&cmd("changePartType", vec![Value::Num(1.0), Value::Str("ConsoleHelm".to_owned()), obj(vec![("quadMode", Value::Str("fit".to_owned()))])]), Who::USER, &mut Cx::default()).unwrap();
        let fitted = doc.part(PartId(1)).unwrap();
        assert_eq!(fitted.ty, CONSOLE_HELM);
        assert_eq!(fitted.kind(), PartKind::Quad);
        assert_eq!(fitted.meshes().next().unwrap().faces(), 1);
    }

    #[test]
    fn change_part_type_preserves_metadata_and_fields() {
        let quad_m = one_quad([0.0; 3], [0.0, 0.0, 1.0], [-1.0, 0.0, 0.0], [2.0, 2.0]);
        let mut helm_base = fresh_part(STATION_HELM, Some(PartId(1))).unwrap().with_body(PartBody::Quad {
            mesh: quad_m,
            suffix: if let PartBody::Quad { suffix, .. } = &fresh_part(STATION_HELM, Some(PartId(1))).unwrap().body { suffix.clone() } else { [].into() },
        });
        helm_base = helm_base.with_header(PartHeader { bits: BIT_HIDE | BIT_LOCK, group: Some(qstr("#osd Helm")), ..helm_base.header.clone() });
        let mut mset = Map::new();
        mset.insert("module".to_owned(), Value::Num(42.0));
        let helm = Arc::new(write_settings(&helm_base, &mset).unwrap());

        let mut lens_base = list_part(2, LIGHT_LENS, box_faces(&[0.0; 3], &[1.0; 3]));
        let mut cset = Map::new();
        cset.insert("color".to_owned(), Value::List(vec![Value::Num(0.2), Value::Num(0.6), Value::Num(0.9)]));
        lens_base = Arc::new(write_settings(&lens_base, &cset).unwrap());

        let comp = Arc::new(Companion {
            names: Arc::new([(PartId(1), "Main Helm".into())].into()),
            groups: Some(Arc::new([("group-1".into(), PartGroup { name: "Flight".into(), parts: vec![PartId(1)], rooms: vec![], within: None, extra: None })].into_iter().collect())),
            ..Companion::default()
        });
        let mut doc = DesignDocument::new(design(vec![helm, lens_base]), Some(comp)).unwrap();

        // StationHelm -> ConsoleHelm preserves header, bits, group, name, collection, m_Module.
        doc.apply(&cmd("changePartType", vec![Value::Num(1.0), Value::Str("ConsoleHelm".to_owned())]), Who::USER, &mut Cx::default()).unwrap();
        let ch = doc.part(PartId(1)).unwrap();
        assert_eq!(ch.header.bits, BIT_HIDE | BIT_LOCK);
        assert_eq!(ch.header.group, Some(qstr("#osd Helm")));
        assert_eq!(doc.companion().names.get(&PartId(1)).map(|t| t.to_string()), Some("Main Helm".to_owned()));
        assert!(doc.companion().groups.as_ref().unwrap().get(&"group-1".into()).unwrap().parts.contains(&PartId(1)));
        assert_eq!(setting_of(ch, "module"), Some(&crate::model::settings::SettingValue::Num(42.0)));

        // Carry m_Color across all 4 lens types.
        for ty in [NAV_LIGHT_LENS, ROTATING_BEACON_LENS, STROBE_LENS, LIGHT_LENS] {
            doc.apply(&cmd("changePartType", vec![Value::Num(2.0), Value::Num(f64::from(ty))]), Who::USER, &mut Cx::default()).unwrap();
            let p = doc.part(PartId(2)).unwrap();
            assert_eq!(p.ty, ty);
            let Some(crate::model::settings::SettingValue::Vec3(rgb)) = setting_of(p, "color") else { panic!("color missing on type {ty}") };
            assert!((rgb[0] - 0.2).abs() < 0.01 && (rgb[1] - 0.6).abs() < 0.01 && (rgb[2] - 0.9).abs() < 0.01, "got {rgb:?} on type {ty}");
        }
    }

    #[test]
    fn change_part_type_reconciles_companions_and_undo() {
        let box_m = box_faces(&[0.0; 3], &[1.0; 3]);
        let mut owned_mesh = list_part(1, MESH, box_m.clone());
        owned_mesh = Arc::new(owned_mesh.with_header(PartHeader { group: Some(qstr("Bridge")), ..owned_mesh.header.clone() }));
        let quad_m = one_quad([0.0; 3], [0.0, 0.0, 1.0], [-1.0, 0.0, 0.0], [2.0, 2.0]);
        let station = Arc::new(fresh_part(STATION_HELM, Some(PartId(2))).unwrap().with_body(PartBody::Quad {
            mesh: quad_m,
            suffix: if let PartBody::Quad { suffix, .. } = &fresh_part(STATION_HELM, Some(PartId(2))).unwrap().body { suffix.clone() } else { [].into() },
        }));
        let hull = list_part(3, HULL, box_m);

        let room = RoomRecord {
            name: "Bridge".into(),
            frame: identity(),
            seen: Space::Pieces(vec![]),
            walked: Walked::Nowhere,
            surfaces: RoomSurfaces { floor: true, walls: true, ceiling: true },
            light: vec![],
            gravity: vec![],
            crew: false,
            access: 0,
            sight: false,
            corridor: false,
            inside: vec![],
            belongs: Belongs::default(),
            open_edges: vec![],
            note: None,
            uses: vec![],
            parts: vec![OwnedPart { part: Some(PartId(1)), job: OwnedJob::Surfaces, key: "k1".into(), users: true, written: None, settings: "".into(), surfaces: None }],
            crawl: false,
            extra: None,
        };
        let rooms = RoomsEntry { rooms: [("room-1".into(), Arc::new(room))].into_iter().collect(), links: Default::default(), next: 2.0, players: None, extra: None };
        let comp = Arc::new(Companion {
            rooms: Some(Arc::new(rooms)),
            station_sets: Arc::new([(PartId(2), StationSet { add: vec![PartId(1)], remove: vec![], extra: None })].into()),
            surface: Some(Arc::new(SurfaceEntry {
                overlays: Some(Arc::new([(PartId(3), crate::companion::OverlayMode::Follow)].into())),
                ..SurfaceEntry::default()
            })),
            ..Companion::default()
        });
        let mut doc = DesignDocument::new(design(vec![owned_mesh, station, hull]), Some(comp)).unwrap();
        let initial_comp = doc.companion().clone();

        // 1. Room-owned Mesh -> Room detaches from companion.rooms AND clears matching room group.
        doc.apply(&cmd("changePartType", vec![Value::Num(1.0), Value::Str("Room".to_owned())]), Who::USER, &mut Cx::default()).unwrap();
        assert_eq!(doc.part(PartId(1)).unwrap().ty, ROOM);
        assert_eq!(doc.part(PartId(1)).unwrap().header.group, None);
        assert!(doc.companion().rooms.as_ref().unwrap().rooms.get(&"room-1".into()).unwrap().parts.is_empty());
        doc.undo();
        assert_eq!(doc.part(PartId(1)).unwrap().ty, MESH);
        assert_eq!(doc.part(PartId(1)).unwrap().header.group, Some(qstr("Bridge")));
        assert!(Arc::ptr_eq(doc.companion(), &initial_comp));

        // 1b. Room-owned Mesh -> RoomVoid detaches from companion.rooms while keeping header.group untouched.
        doc.apply(&cmd("changePartType", vec![Value::Num(1.0), Value::Str("RoomVoid".to_owned())]), Who::USER, &mut Cx::default()).unwrap();
        assert_eq!(doc.part(PartId(1)).unwrap().ty, ROOM_VOID);
        assert_eq!(doc.part(PartId(1)).unwrap().header.group, Some(qstr("Bridge")));
        assert!(doc.companion().rooms.as_ref().unwrap().rooms.get(&"room-1".into()).unwrap().parts.is_empty());
        doc.undo();
        assert!(Arc::ptr_eq(doc.companion(), &initial_comp));

        // 2. StationHelm -> Screen (non-anchor) cleans stationSets anchor entry; single undo restores it.
        doc.apply(&cmd("changePartType", vec![Value::Num(2.0), Value::Str("StatusAlert".to_owned())]), Who::USER, &mut Cx::default()).unwrap();
        assert!(!doc.companion().station_sets.contains_key(&PartId(2)));
        doc.undo();
        assert_eq!(doc.part(PartId(2)).unwrap().ty, STATION_HELM);
        assert!(doc.companion().station_sets.contains_key(&PartId(2)));

        // 3. Hull -> Mesh cleans surface.overlays; single undo restores it.
        doc.apply(&cmd("changePartType", vec![Value::Num(3.0), Value::Str("Mesh".to_owned())]), Who::USER, &mut Cx::default()).unwrap();
        assert!(doc.companion().surface.as_ref().unwrap().overlays.is_none());
        doc.undo();
        assert_eq!(doc.part(PartId(3)).unwrap().ty, HULL);
        assert!(doc.companion().surface.as_ref().unwrap().overlays.as_ref().unwrap().contains_key(&PartId(3)));
    }

    #[test]
    fn change_part_type_refuses_building_and_old_plan() {
        let mut doc = DesignDocument::new(design(vec![list_part(1, MESH, box_faces(&[0.0; 3], &[1.0; 3]))]), None).unwrap();
        for forbidden in [SITE, TREE, SHRUB, FENCE, CITIZEN_POST, LIVESTOCK_POST, SPACECRAFT_PARKING_SPOT, STATION_DESIGNER, BUILD_ZONE, OLD_PLAN] {
            let res = doc.apply(&cmd("changePartType", vec![Value::Num(1.0), Value::Num(f64::from(forbidden))]), Who::USER, &mut Cx::default());
            assert!(res.is_err(), "expected refusal for part type {forbidden}");
        }
    }

    #[test]
    fn extract_face_to_part_multi_and_single() {
        let box_m = box_faces(&[0.0, 0.0, 0.0], &[4.0, 1.0, 2.0]);
        let mut p1 = list_part(1, MESH, box_m);
        p1 = Arc::new(p1.with_header(PartHeader { group: Some(qstr("Deck1")), ..p1.header.clone() }));
        let mut p2 = list_part(2, MESH, two_tri_quad(0.0));
        p2 = Arc::new(p2.with_header(PartHeader { group: Some(qstr("Deck2")), ..p2.header.clone() }));
        let comp = Arc::new(Companion {
            groups: Some(Arc::new([("group-1".into(), PartGroup { name: "Panels".into(), parts: vec![PartId(1)], rooms: vec![], within: None, extra: None })].into_iter().collect())),
            ..Companion::default()
        });
        let mut doc = DesignDocument::new(design(vec![p1, p2]), Some(comp)).unwrap();

        // Multi-face extraction removes face 2 (+y) and creates new StationHelm inheriting group & collection.
        let res = doc.apply(&cmd("extractFaceToPart", vec![Value::Num(1.0), Value::List(vec![Value::Num(2.0)]), Value::Str("StationHelm".to_owned())]), Who::USER, &mut Cx::default()).unwrap();
        let added = res.event.ids.as_ref().unwrap().added.clone();
        assert_eq!(added.len(), 1);
        let new_id = added[0];
        assert_eq!(doc.part(PartId(1)).unwrap().meshes().next().unwrap().faces(), 5);
        let extracted = doc.part(new_id).unwrap();
        assert_eq!(extracted.ty, STATION_HELM);
        assert_eq!(extracted.header.group, Some(qstr("Deck1")));
        assert!(doc.companion().groups.as_ref().unwrap().get(&"group-1".into()).unwrap().parts.contains(&new_id));
        let op_pos = station_operator_pos(extracted).expect("operator pos");
        assert!(op_pos[1] > 1.0, "expected operator in front of +y face at y=1, got {op_pos:?}");

        // Single 2-tri-only source delegates to in-place changePartType (no new ID minted).
        let res2 = doc.apply(&cmd("extractFaceToPart", vec![Value::Num(2.0), Value::List(vec![Value::Num(0.0), Value::Num(1.0)]), Value::Str("StationHelm".to_owned())]), Who::USER, &mut Cx::default()).unwrap();
        assert!(res2.event.ids.as_ref().unwrap().added.is_empty());
        assert_eq!(doc.part(PartId(2)).unwrap().ty, STATION_HELM);
        assert_eq!(doc.part(PartId(2)).unwrap().kind(), PartKind::Quad);
    }
}
