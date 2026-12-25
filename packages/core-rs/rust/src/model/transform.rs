// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Moving, turning, scaling and mirroring a part (model/transform.ts). Geometry is transformed, and so are the points
//! and directions stored in the part's own type-specific bytes (a station's seat, a path's ends, a ladder's facing, a
//! launcher's exit, a void's gravity "up", a door's switches, a lift's stops and path segments, a turret's pivots and
//! axes), so nothing is left behind. Which fields move, and how, follows each part's ::Transform in the game
//! (auscparts.cpp): points by t.Project, directions by t.ProjectVector then Unit. Silhouettes are reset for the game to
//! rebuild.
//!
//! What a move leaves alone is shared with the part before: UVs, attributes, trailers and faces, and bytes that come out
//! the same. A moved face has no mapping hint (data-layout.md, section 5, rule 9).

use crate::format::binary::{Reader, Writer};
use crate::format::errors::SohError;
use crate::format::part_types::{BARRIER, CONSOLE_COMMAND, CONSOLE_TRANSPORTER, DOOR, FENCE, HULL, LANDING_GEAR, LIFT, PATH_LADDER, PATH_WALK, ROOM_VOID, ROTATING_BEACON_LENS, SPACE_VEHICLE_LAUNCHER, TURRET, WINDOW};
use crate::format::parts::{part_family, part_type_name, station_layout, Family, Part, PartBody, PartHeader, PartKind, StateBody, StateId, StateMesh};
use crate::js::json::{string_value, stringify};
use crate::js::jsmath::hypot3;
use crate::mesh::{Col, Columns, Edges, Mesh, Uvs, V3};
use crate::model::body_common::{body_version, describe_part, kept_bytes};
use crate::model::mat4::{apply_vector, determinant3, invert_affine, multiply, DirectionMap, Mat4, PointMap, Vec3};
use crate::model::state_parts::*;
use std::cell::Cell;
use std::sync::Arc;

const UP_DEFAULT: Vec3 = [0.0, 0.0, 1.0];
const POINT: usize = 24;

fn not_finite() -> SohError {
    SohError::new("the transform would move a coordinate to a value that is not a finite number")
}

/// Whether the transform took a finite coordinate of `from` to Infinity or NaN.
#[inline(always)]
fn lost(out: &Vec3, from: &Vec3) -> bool {
    (0..3).fold(false, |bad, k| bad | (!out[k].is_finite() & from[k].is_finite()))
}

fn finite(out: Vec3, from: &Vec3) -> Result<Vec3, SohError> {
    if lost(&out, from) { Err(not_finite()) } else { Ok(out) }
}

// ------------------------------------------------------------------ the points and directions in a part's bytes

/// Offsets of the stored points and directions in a region of bytes.
#[derive(Default)]
struct Marks {
    points: Vec<usize>,
    dirs: Vec<usize>,
}

/// Where a walk path's, ladder path's or fence's body stores its two ends, and a ladder's facing.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct PathOffsets {
    pub ends: [usize; 2],
    pub facing: Option<usize>,
}

/// The parts with a segment in their body.
fn is_path(ty: u8) -> bool {
    matches!(ty, PATH_WALK | PATH_LADDER | FENCE)
}

/// A walk or ladder path at version 0x09 and later starts with the has-what byte and the optional cost (0x01) and lift id
/// (0x02), then the ends (AuScPath::operator<<); before 0x09, and for a fence's AuSegment, the ends come first. A ladder's
/// facing is its last point (AuScPathLadder::Transform). The places may lie past a short body, or before one.
fn path_offsets(ty: u8, v: u8, b: &[u8]) -> PathOffsets {
    let at = match b.first() {
        Some(has) if ty != FENCE && v >= 0x09 => 1 + 2 * (has & 0x03).count_ones() as usize,
        _ => 0,
    };
    PathOffsets { ends: [at, at + POINT], facing: (ty == PATH_LADDER).then(|| b.len().wrapping_sub(POINT)) }
}

fn fits(b: &[u8], at: usize) -> bool {
    at.checked_add(POINT).is_some_and(|end| end <= b.len())
}

/// The body offsets of a path's or fence's two ends and a ladder's facing; None for any other part, or a body too short to
/// hold them.
pub fn path_end_offsets(p: &Part) -> Option<PathOffsets> {
    let PartBody::Path(b) = &p.body else { return None };
    let o = is_path(p.ty).then(|| path_offsets(p.ty, body_version(p), b))?;
    let facing = o.facing.is_none_or(|f| fits(b, f) && f >= o.ends[1] + POINT);
    (fits(b, o.ends[0]) && fits(b, o.ends[1]) && facing).then_some(o)
}

/// Points and directions in a part's suffix or path body.
fn marks_of(kind: PartKind, ty: u8, v: u8, b: &[u8]) -> Marks {
    let mut out = Marks::default();
    match (kind, ty) {
        (PartKind::Quad, SPACE_VEHICLE_LAUNCHER) => out.points.push(0), // exit location (AuScSpaceVehicleLauncher::Transform)
        (PartKind::Quad, _) if part_family(ty) == Some(Family::Station) || (CONSOLE_COMMAND..=CONSOLE_TRANSPORTER).contains(&ty) => {
            // Facings here are points the operator looks at, moved by t.Project.
            if let Some(s) = station_layout(ty, v, b) {
                out.points.extend([s.operator, s.facing, s.emit, s.patient, s.patient_facing].into_iter().flatten().chain(s.pads));
            }
        }
        (PartKind::List, ROOM_VOID) => {
            if let Some(at) = void_record(b).filter(|&at| b[at] & 0x10 != 0) {
                out.dirs.push(at + 1); // gravity_up
            }
        }
        // The rotation axis, after the color from 0x0E.
        (PartKind::List, ROTATING_BEACON_LENS) if v >= 0x0a => out.dirs.push(if v >= 0x0e { 11 } else { 0 }),
        (PartKind::Path, _) if is_path(ty) => {
            let o = path_offsets(ty, v, b);
            out.points.extend(o.ends);
            out.dirs.extend(o.facing);
        }
        _ => {}
    }
    out.points.retain(|&at| fits(b, at));
    out.dirs.retain(|&at| fits(b, at));
    out
}

/// Where a room void's own has-what byte is: after its tie. None for an empty suffix.
fn void_record(b: &[u8]) -> Option<usize> {
    let at = 1 + 2 * usize::from(b.first()? & 0x80 != 0);
    (at < b.len()).then_some(at)
}

/// The byte offsets of the points and directions `transform_part` moves in a part's suffix or path body, ascending, each
/// three big-endian doubles; none for a state part (its fields are decoded instead).
pub fn moved_mark_offsets(p: &Part) -> Vec<usize> {
    let b = match &p.body {
        PartBody::List { suffix, .. } | PartBody::Quad { suffix, .. } => suffix,
        PartBody::Path(b) => b,
        PartBody::State(_) => return vec![],
    };
    let m = marks_of(p.kind(), p.ty, body_version(p), b);
    let mut all = [m.points, m.dirs].concat();
    all.sort_unstable();
    all
}

/// The point stored at `at`, which must fit.
pub fn point_of(b: &[u8], at: usize) -> Vec3 {
    std::array::from_fn(|k| f64::from_be_bytes(std::array::from_fn(|i| b[at + 8 * k + i])))
}

/// Whether JavaScript's Object.is says two numbers are the same: -0 is not 0, and any NaN is NaN.
pub fn same_number(a: f64, b: f64) -> bool {
    a.to_bits() == b.to_bits() || a.is_nan() && b.is_nan()
}

/// Stores a point at `at`; a coordinate whose value doesn't change keeps its bytes.
pub fn put_point(b: &mut [u8], at: usize, new: &Vec3) {
    let old = point_of(b, at);
    for k in 0..3 {
        if !same_number(new[k], old[k]) {
            b[at + 8 * k..at + 8 * k + 8].copy_from_slice(&new[k].to_be_bytes());
        }
    }
}

/// The matrix of a move, looked at once for all the points it moves.
struct Move<'m> {
    m: &'m Mat4,
    points: PointMap,
    mirror: bool,
}

impl<'m> Move<'m> {
    fn new(m: &'m Mat4) -> Move<'m> {
        Move { m, points: PointMap::new(m), mirror: determinant3(m) < 0.0 }
    }

    fn point(&self, q: &Vec3) -> Result<Vec3, SohError> {
        finite(self.points.at(q), q)
    }

    fn direction(&self, q: &Vec3) -> Result<Vec3, SohError> {
        finite(apply_vector(self.m, q), q)
    }

    /// A region with its stored points and directions moved.
    fn marks(&self, b: &mut [u8], marks: &Marks) -> Result<(), SohError> {
        for &at in &marks.points {
            put_point(b, at, &self.point(&point_of(b, at))?);
        }
        for &at in &marks.dirs {
            put_point(b, at, &self.direction(&point_of(b, at))?);
        }
        Ok(())
    }
}

// ------------------------------------------------------------------ silhouettes

/// Where a silhouette is in a suffix, by type and version; None when there is none.
fn silhouette_offset(ty: u8, v: u8, b: &[u8]) -> Option<usize> {
    match (ty, b.first()) {
        (HULL | WINDOW, Some(_)) if v >= 0x02 => Some(0),
        (BARRIER, Some(has)) if has & 0x40 != 0 => Some(1 + 2 * usize::from(has & 0x80 != 0)),
        _ => None,
    }
}

/// Where a hull, window or barrier keeps its silhouette in its suffix, and whether it has the leading f32 margin (part
/// version 0x0D and later); None when the part has none.
pub fn silhouette_at(p: &Part) -> Option<(usize, bool)> {
    let PartBody::List { suffix, .. } = &p.body else { return None };
    let v = body_version(p);
    Some((silhouette_offset(p.ty, v, suffix)?, v >= SILHOUETTE_MARGIN_SINCE))
}

/// The region with the silhouette's three images set to null; margin and bounds kept.
fn null_silhouette(b: &[u8], at: usize, with_margin: bool) -> Result<Vec<u8>, SohError> {
    let mut r = Reader { data: b, pos: at };
    if with_margin {
        r.f32()?;
    }
    let mut out = b[..r.pos].to_vec();
    for _plane in 0..3 {
        out.extend_from_slice(r.bytes(16)?);
        out.extend_from_slice(&[0; 4]); // an i32 0: a null image
        r.qimage()?;
    }
    out.extend_from_slice(&b[r.pos..]);
    Ok(out)
}

/// A hull, window or barrier with its silhouette images cleared, so the game rebuilds them for new geometry. Other parts
/// come back as a new part all the same.
pub fn clear_silhouette(p: &Part) -> Result<Part, SohError> {
    if let (Some((at, with_margin)), PartBody::List { mesh, suffix }) = (silhouette_at(p), &p.body) {
        if at < suffix.len() {
            let suffix = kept_bytes(suffix, null_silhouette(suffix, at, with_margin)?);
            return Ok(p.with_body(PartBody::List { mesh: mesh.clone(), suffix }));
        }
    }
    Ok(p.with_body(p.body.clone()))
}

/// A RoomVoid that stores no gravity "up" uses [0, 0, 1]. When the transform turns that default into a different
/// direction, the turned vector is stored (flag 0x10 set), as for voids that store [0, 0, 1] explicitly.
fn store_turned_up(b: Vec<u8>, mv: &Move) -> Result<Vec<u8>, SohError> {
    let Some(at) = void_record(&b).filter(|&at| b[at] & 0x10 == 0) else { return Ok(b) };
    let up = mv.direction(&UP_DEFAULT)?;
    if hypot3(up[0] - UP_DEFAULT[0], up[1] - UP_DEFAULT[1], up[2] - UP_DEFAULT[2]) <= 1e-12 {
        return Ok(b);
    }
    let mut w = Writer::with_capacity(b.len() + POINT);
    w.raw(&b[..at]);
    w.u8(b[at] | 0x10);
    w.point(&up);
    w.raw(&b[at + 1..]);
    Ok(w.buf)
}

// ------------------------------------------------------------------ meshes

/// Whether this part's vertex normals are points. Some screen and station quads in the shipped blueprints hold a world
/// point (a corner plus the unit normal) in every normal slot instead of a unit vector; no part mixes the two. Decided
/// once per part, by its first corner; every other part type's normals are directions.
fn has_point_normals(p: &Part) -> bool {
    let PartBody::Quad { mesh, .. } = &p.body else { return false };
    if !matches!(part_family(p.ty), Some(Family::Screen | Family::Station)) || mesh.faces() == 0 || mesh.tris(0).is_empty() {
        return false;
    }
    let n = mesh.nrm.view().at(0);
    (hypot3(n[0], n[1], n[2]) - 1.0).abs() > 1e-6
}

/// The refusal of a matrix that gives normals no direction, or of the coordinate before the first normal that leaves the
/// finite numbers: whichever a walk of the faces in order meets first. None when no face has a corner. `pos`: where the
/// corners are.
fn first_refusal(m: &Mesh, pos: &Col<V3>, mv: &Move, why: SohError) -> Option<SohError> {
    for f in 0..m.faces() {
        if let Some(c) = m.corners(f).next() {
            return Some(mv.point(pos.view().at(c)).err().unwrap_or(why));
        }
        for e in m.face_edges(f) {
            if let Err(e) = mv.point(&point_of(e, 0)).and_then(|_| mv.point(&point_of(e, POINT))) {
                return Some(e);
            }
        }
    }
    None
}

/// Every value through `f`, and whether one lost a finite coordinate to it.
fn moved(c: &Col<V3>, f: impl Fn(&V3) -> V3) -> Result<Col<V3>, SohError> {
    let bad = Cell::new(false);
    let out = c.map(|q| {
        let to = f(q);
        bad.set(bad.get() | lost(&to, q));
        to
    });
    if bad.get() { Err(not_finite()) } else { Ok(out) }
}

/// Which corner of a mirrored face comes to a place. A mirror turns the winding inside out, so each triangle is reversed,
/// which restores the winding and keeps a quad face's Tri1(A, B, C), Tri2(C, D, A).
pub(crate) fn reversed(corner: u32) -> u32 {
    corner / 3 * 3 + 2 - corner % 3
}

/// The same for a quad part's face. The game holds a quad's corners in a fixed order, Tri1 = (ll, ul, ur) and Tri2 =
/// (ur, lr, ll) (AuScFaceQuad::Transform, OpenShoresMain@063e763 src/lib/math/auscface.cpp:2913-2940), and takes ul - ll
/// as the part's up and lr - ll as its right. Reversing each triangle would make the new ll the image of the old ur and
/// turn the part 90°; instead left and right swap: new ll = M(lr), ul = M(ur), ur = M(ul), lr = M(ll). Up stays the image
/// of up, the winding keeps its side of the stored normal, and each place keeps its UV, so a screen's image isn't
/// mirrored. Normals and trailers go with the corner they belong to.
pub(crate) fn quad_swapped(corner: u32) -> u32 {
    [4, 2, 1, 1, 0, 4][corner as usize]
}

/// A mesh moved. `quad`: a quad part's one face. `point_normals`: its normals are points.
fn transform_mesh(m: &Arc<Mesh>, mv: &Move, quad: bool, point_normals: bool) -> Result<Arc<Mesh>, SohError> {
    let mut c = Columns::of(m);
    let n = m.corners_len() as u32;
    // Which corner comes to each place, with its position, normal and trailer.
    let swap = |c: &mut Columns, from: fn(u32) -> u32| {
        c.pos = c.pos.set((0..n).map(|k| (k, *c.pos.view().at(from(k)))));
        c.nrm = c.nrm.set((0..n).map(|k| (k, *c.nrm.view().at(from(k)))));
        if m.trail.is_some() {
            c.set_trailers((0..n).map(|k| (k, m.trailer(from(k)))));
        }
    };
    // Before the move: two corners of a quad go nowhere, so where they would land refuses nothing.
    if mv.mirror && quad {
        swap(&mut c, quad_swapped);
    }
    if point_normals {
        c.pos = moved(&c.pos, |q| mv.points.at(q))?;
        c.nrm = moved(&c.nrm, |q| mv.points.at(q))?;
    } else {
        match DirectionMap::new(mv.m) {
            Ok(d) => {
                c.pos = moved(&c.pos, |q| mv.points.at(q))?;
                c.nrm = moved(&c.nrm, |q| d.at(q))?;
            }
            Err(why) => {
                if let Some(e) = first_refusal(m, &c.pos, mv, why) {
                    return Err(e);
                }
            }
        }
    }
    if let Some(e) = &m.edges {
        let marks = Marks { points: vec![0, POINT], dirs: vec![] };
        let mut seg = e.seg.clone();
        seg.iter_mut().try_for_each(|s| mv.marks(s, &marks))?;
        c.edges = Some(Arc::new(Edges { start: e.start.clone(), seg }));
    }
    c.hints = None;
    if mv.mirror && !quad {
        swap(&mut c, reversed);
        c.uv = match &m.uv {
            Uvs::F32(v) => Uvs::F32(v.set((0..n).map(|k| (k, *v.view().at(reversed(k)))))),
            Uvs::F64(v) => Uvs::F64(v.set((0..n).map(|k| (k, *v.view().at(reversed(k)))))),
        };
    }
    Ok(c.finish(Some(m)))
}

/// Whether a face is laid out as a quad part's one quad: two triangles.
pub fn is_quad_layout(m: &Mesh, face: u32) -> bool {
    m.tris(face).len() == 2
}

/// Loose faces (a mesh part's, not a quad part's) moved by `m`, as `transform_part` moves a part's faces: positions as
/// points, normals as directions, polygon edges with them, and under a mirror each triangle reversed.
pub fn transform_faces(mesh: &Arc<Mesh>, m: &Mat4) -> Result<Arc<Mesh>, SohError> {
    transform_mesh(mesh, &Move::new(m), false, false)
}

/// AuScStatePart::Transform (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:11015-11019): every state mesh
/// moves, not only the current state's.
fn transform_meshes(meshes: &[StateMesh], mv: &Move, moves: impl Fn(StateId) -> bool) -> Result<Box<[StateMesh]>, SohError> {
    meshes.iter().map(|x| if moves(x.state) { Ok(StateMesh { state: x.state, mesh: transform_mesh(&x.mesh, mv, false, false)? }) } else { Ok(x.clone()) }).collect()
}

/// Whether `transform_part` can move this part: every kind it has a rule for.
pub fn can_transform(p: &Part) -> bool {
    p.kind() != PartKind::State || STATE_MESH_TYPES.contains(&p.ty)
}

/// A row-major matrix from AuMatrix4x4's column-major C[], or back.
fn transpose(c: &[f64; 16]) -> Mat4 {
    std::array::from_fn(|i| c[(i % 4) * 4 + i / 4])
}

// ------------------------------------------------------------------ turrets

/// The four pieces of a turret Drydock moves on their own (Drydock's own editing rule; the game's designer moves a turret
/// only whole). Each stored field belongs to the piece the game moves or reads it with in play:
/// - Base: the Base shape, m_BaseAxis, m_BasePivot and the base's limits. The ship draws state Base by TurretBaseMatrix, a
///   turn about m_BaseAxis through m_BasePivot (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:21383-21389,
///   OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:3946-3964 and OpenShoresMain@063e763
///   src/lib/atom/entities/vehicles/dasc.cpp:13984-14006);
/// - Gun: the Gun shape and its firing and reloading frames, m_GunAxis, m_GunPivot, the gun's limits, m_GunEmitLoc,
///   m_GunEmitVec and m_GunSightLoc. The ship draws the turret's current gun state by TurretGunMatrix
///   (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:21391-21399, OpenShoresMain@063e763
///   src/lib/atom/entities/vehicles/dasc.cpp:3998-4040 and OpenShoresMain@063e763
///   src/lib/atom/entities/vehicles/dasc.cpp:14008-14031), and STATES lists GunFire1 to GunReload10 as frames of the gun
///   (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:10018-10043). The sight and the muzzle are carried by the
///   same two turns (TurretSightMatrix and TurretMuzzleMatrix, OpenShoresMain@063e763
///   src/lib/data/designs/auscparts.cpp:21401-21466), so they ride on the gun. The gun owns the pivot that ties it to the
///   base: TurretGunMatrix is T(basePivot) R(base) T(gunPivot - basePivot) R(gun) T(-gunPivot), so m_GunPivot is only the
///   gun's hinge, and the base carries it wherever it lies;
/// - Screen: the GunnerScreen shape. The ship draws it with its own texture and neither turn (OpenShoresMain@063e763
///   src/lib/atom/entities/vehicles/dasc.cpp:3966-3995), and OperatorStation reads only its extents (OpenShoresMain@063e763
///   src/lib/data/designs/auscparts.cpp:21320-21374);
/// - Gunner: m_GunnerLocation and m_GunnerFacing, the gunner's place and where they look. m_GunnerPosition (how they sit
///   or stand) stays as stored.
///
/// A facing or sight the file doesn't store reads as the gunner's place or the muzzle (AuScTurret::operator<<,
/// OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:20804-20836), which belong to the same piece, so it stays
/// unstored and still reads right.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum TurretPiece {
    Base,
    Gun,
    Screen,
    Gunner,
}

/// The pieces in the order `transform_turret` moves them.
pub const TURRET_PIECES: [TurretPiece; 4] = [TurretPiece::Base, TurretPiece::Gun, TurretPiece::Screen, TurretPiece::Gunner];

/// The piece a turret state's shape belongs to: AuScTurret's Base (0) and GunnerScreen (2) states
/// (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:10018-10022), and every other one the gun's.
pub fn turret_piece_of_state(state: StateId) -> TurretPiece {
    match state.0 {
        0 => TurretPiece::Base,
        2 => TurretPiece::Screen,
        _ => TurretPiece::Gun,
    }
}

/// `n` with its sign turned over; a zero keeps its bytes.
fn flip(n: f64) -> f64 {
    if n == 0.0 { n } else { -n }
}

/// A turret's fields with one piece moved.
fn move_turret_fields(b: &mut TurretBody, piece: TurretPiece, mv: &Move) -> Result<(), SohError> {
    match piece {
        TurretPiece::Base => {
            b.base_axis = mv.direction(&b.base_axis)?;
            b.base_pivot = mv.point(&b.base_pivot)?;
            if mv.mirror {
                let turned = |n: f32| if n == 0.0 { n } else { -n };
                (b.base_pivot_max, b.base_pivot_min) = (turned(b.base_pivot_min), turned(b.base_pivot_max));
            }
        }
        TurretPiece::Gun => {
            b.gun_axis = mv.direction(&b.gun_axis)?;
            if mv.mirror {
                b.gun_axis = b.gun_axis.map(flip);
            }
            b.gun_emit_loc = mv.point(&b.gun_emit_loc)?;
            b.gun_emit_vec = mv.direction(&b.gun_emit_vec)?;
            b.gun_pivot = mv.point(&b.gun_pivot)?;
            b.gun_sight_loc = b.gun_sight_loc.map(|q| mv.point(&q)).transpose()?;
        }
        TurretPiece::Screen => {}
        TurretPiece::Gunner => {
            b.gunner_location = mv.point(&b.gunner_location)?;
            b.gunner_facing = b.gunner_facing.map(|q| mv.point(&q)).transpose()?;
        }
    }
    Ok(())
}

/// The turret with these pieces moved, one after the other, each piece's shapes before its fields, so a refusal is the
/// first of that order.
fn turret_moved(p: &Part, pieces: &[TurretPiece], mv: &Move) -> Result<Part, SohError> {
    let mut b = decode_turret(p)?.clone();
    let PartBody::State(s) = &p.body else { return Err(SohError::arg("a turret has a state body")) };
    let mut meshes = s.meshes.clone();
    for piece in pieces {
        meshes = transform_meshes(&meshes, mv, |state| turret_piece_of_state(state) == *piece)?;
        move_turret_fields(&mut b, *piece, mv)?;
    }
    encode_turret(p, s.current, meshes, &b)
}

/// A turret moved by `m` (AuScTurret::Transform, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:20895-20910):
/// every state mesh; the pivots, the muzzle, the gunner's place, where the gunner looks and the sight as points; the two
/// axes and the firing direction as directions, made unit length. Without a mirror the pivot limits stay as they are.
///
/// Under a mirror Drydock differs from the game on purpose, so the turret is the true mirror image of the first and works
/// in play. The game's Symmetrical Copy (OpenShoresMain@063e763 src/lib/data/designs/audesign.cpp:1399-1431) sends a turret
/// through its plain Transform. The sight and the aim take up as -emit × gun axis (OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:21401-21443), which a mirror turns over: the gunner's view ends upside down, and an
/// NPC gunner, who measures the base's turn about that up and makes it about the base axis (OpenShoresMain@063e763
/// src/lib/atom/entities/actors/dasentient.cpp:4744-4787), turns the base the wrong way. So here:
/// - the gun axis is mirrored and then turned over. It is an axis of rotation and the sight's right, and both change sides
///   in a mirror. A gun angle then means the same tilt on both turrets, and the gun's limits stay;
/// - the base axis is mirrored as a direction and not turned over, since it is also the middle of the field of fire
///   (DaSc::TurretHemiVector, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:15385-15394). A base angle of
///   the first turret then answers to its negative on the mirrored one, so the base's limits swap and change sign. The
///   game stores the limits and reads them nowhere in play.
///
/// Each state's winding is reversed, as for a door. The game's ReverseFaces turns only the state shown
/// (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:10794-10802) and leaves the others inside out. This was
/// worked out from the source and has not been tried in the game yet.
pub fn transform_turret(p: &Part, m: &Mat4) -> Result<Part, SohError> {
    turret_moved(p, &TURRET_PIECES, &Move::new(m))
}

/// A turret with one piece alone moved, by the same rule for its own fields.
pub fn transform_turret_piece(p: &Part, piece: TurretPiece, m: &Mat4) -> Result<Part, SohError> {
    turret_moved(p, &[piece], &Move::new(m))
}

// ------------------------------------------------------------------ whole parts

/// A door, landing gear, lift or turret moved, at its part version:
/// - every state mesh moves, and a mirror flips the winding of each;
/// - a door's switches move as points when set and not (0, 0, 0) (AuScDoor::Transform, OpenShoresMain@063e763
///   src/lib/data/designs/auscparts.cpp:12154-12161, skips a location that IsZero);
/// - a lift's gravity "up" turns as a direction and is made unit length, and each stop matrix becomes t · stop · t⁻¹
///   (AuScLift::Transform, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:12968-12975: the stops map the car's
///   world-space mesh to its place at each stop, so they are re-expressed in the moved space). The path segments move
///   their points too: the game's Transform leaves them for Finalize to rebuild, but stale ones would point at the old
///   place until then;
/// - the door's silhouette and each of the gear's stored ones are replaced with an invalid one, which the game rebuilds
///   (see `invalid_silhouette`). A door before part version 0x02 stores none; gear that stores none gets none;
/// - a turret as `transform_turret` says.
fn transform_state_part(p: &Part, s: &StateBody, mv: &Move) -> Result<Part, SohError> {
    let v = body_version(p);
    let every = |mv| transform_meshes(&s.meshes, mv, |_| true);
    match p.ty {
        DOOR => {
            let mut b = decode_door(p)?.clone();
            let meshes = every(mv)?;
            if v >= 0x02 {
                b.silhouette = invalid_silhouette(silhouette_has_margin(v));
            }
            for q in b.switches.iter_mut().flatten().filter(|q| **q != [0.0; 3]) {
                *q = mv.point(q)?;
            }
            encode_door(p, s.current, meshes, &b)
        }
        LANDING_GEAR => {
            let mut b = decode_landing_gear(p)?.clone();
            b.silhouettes.iter_mut().for_each(|(_, sil)| *sil = invalid_silhouette(silhouette_has_margin(v)));
            encode_landing_gear(p, s.current, every(mv)?, &b)
        }
        LIFT => {
            let mut b = decode_lift(p)?.clone();
            let mut t = *mv.m;
            t[12..].copy_from_slice(&[0.0, 0.0, 0.0, 1.0]);
            let inv = invert_affine(&t)?;
            for stop in &mut b.stops {
                stop.matrix = transpose(&multiply(&multiply(&t, &transpose(&stop.matrix)), &inv));
            }
            if let Some(stop) = b.stops.iter().find(|s| s.matrix.iter().any(|x| !x.is_finite())) {
                return Err(SohError::new(format!("the transform would move lift stop {} to a matrix that is not finite", stringify(&string_value(&stop.name), None))));
            }
            let points = lift_segment_points(&b.extra, v)?.into_iter().flat_map(|at| [at, at + POINT]).collect();
            let meshes = every(mv)?;
            b.up = mv.direction(&b.up)?;
            let mut extra = b.extra.to_vec();
            mv.marks(&mut extra, &Marks { points, dirs: vec![] })?;
            b.extra = extra.into();
            encode_lift(p, s.current, meshes, &b)
        }
        TURRET => turret_moved(p, &TURRET_PIECES, mv),
        _ => Err(cannot_move(p)),
    }
}

fn cannot_move(p: &Part) -> SohError {
    SohError::new(format!("{} parts can't be moved yet", part_type_name(p.ty)))
}

fn moved_part(p: &Part, mv: &Move) -> Result<Part, SohError> {
    let v = body_version(p);
    // A region of bytes with its points and directions moved.
    let bytes = |b: &[u8]| {
        let mut out = b.to_vec();
        mv.marks(&mut out, &marks_of(p.kind(), p.ty, v, b)).map(|()| out)
    };
    let header: PartHeader = p.header.clone();
    Ok(match &p.body {
        PartBody::State(s) => transform_state_part(p, s, mv)?,
        PartBody::Path(b) => p.with(header, PartBody::Path(kept_bytes(b, bytes(b)?))),
        PartBody::Quad { mesh, suffix } => {
            let mesh = transform_mesh(mesh, mv, true, has_point_normals(p))?;
            p.with(header, PartBody::Quad { mesh, suffix: kept_bytes(suffix, bytes(suffix)?) })
        }
        PartBody::List { mesh, suffix } => {
            let mesh = transform_mesh(mesh, mv, false, false)?;
            let mut next = bytes(suffix)?;
            if p.ty == ROOM_VOID {
                next = store_turned_up(next, mv)?;
            }
            if let Some(at) = silhouette_offset(p.ty, v, &next).filter(|&at| at < next.len()) {
                next = null_silhouette(&next, at, v >= SILHOUETTE_MARGIN_SINCE)?;
            }
            p.with(header, PartBody::List { mesh, suffix: kept_bytes(suffix, next) })
        }
    })
}

/// A new part moved by `m`: its faces, polygon edges and the points and directions stored in its own bytes. A hull,
/// window or barrier silhouette has its images cleared, and a door's or landing gear's silhouettes are made invalid, so
/// the game rebuilds them. A door, landing gear, lift or turret moves as `transform_state_part` says.
pub fn transform_part(p: &Part, m: &Mat4) -> Result<Part, SohError> {
    if !can_transform(p) {
        return Err(cannot_move(p));
    }
    moved_part(p, &Move::new(m)).map_err(|e| {
        let what = describe_part(p);
        // The state-part decoders and encoders already name the part.
        let why = e.message.strip_prefix(&what).and_then(|s| s.strip_prefix(": ")).unwrap_or(&e.message);
        SohError::new(format!("{what} can't be moved: {why}"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::build::{box_faces, tri_normal_agrees_with_stored};
    use crate::mesh::MeshBuilder;
    use crate::model::mat4::{apply_point, multiply, rotation, scaling, translation};
    use crate::model::testing::*;
    use crate::vec3::{cross, dot};

    fn turn(axis: Vec3, degrees: f64) -> Mat4 {
        rotation(&axis, degrees).unwrap()
    }
    fn moved_by(p: &Part, m: &Mat4) -> Part {
        transform_part(p, m).unwrap_or_else(|e| panic!("{}", e.message))
    }
    /// A quad with corners ll (0, 0), ul (0, 2), ur (3, 2) and lr (3, 0) at z = 1, in the game's order, with this normal.
    fn quad(ty: u8, v: u8, normal: Vec3, suffix: &[u8]) -> Part {
        let mut b = MeshBuilder::new(2, 1);
        let c = [([0.0, 0.0, 1.0], [0.0, 0.0]), ([0.0, 2.0, 1.0], [0.0, 1.0]), ([3.0, 2.0, 1.0], [1.0, 1.0]), ([3.0, 0.0, 1.0], [1.0, 0.0])];
        for i in [0, 1, 2, 2, 3, 0] {
            b.corner(c[i].0, normal, c[i].1, &[0]);
        }
        b.face(2, &[], &[], None);
        plain(7, ty, v, PartBody::Quad { mesh: b.finish(None), suffix: suffix.into() })
    }
    fn at(p: &Part, corner: u32) -> Vec3 {
        *mesh_of(p).shape.pos.view().at(corner)
    }
    /// A point whose numbers tell where it is stored.
    fn mark(w: &mut Writer, n: f64) {
        w.point(&[n, n + 0.25, -n]);
    }

    #[test]
    fn each_types_stored_points_move_as_points_and_its_directions_turn() {
        const UP: f64 = 3.0;
        let part = |ty: u8, v: u8, b: Vec<u8>| match crate::format::parts::part_kind_of(ty) {
            Some(PartKind::Quad) => quad(ty, v, [0.0, 0.0, 1.0], &b),
            Some(PartKind::Path) => plain(3, ty, v, PartBody::Path(b.into())),
            _ => listed(ty, v, &b),
        };
        // Type, version, the bytes, the places of its points, the places of its directions; the layouts are the game's
        // operator<<s, counted by hand.
        type Case = (u8, u8, Vec<u8>, &'static [usize], &'static [usize]);
        let cases: [Case; 19] = [
            // Stations: has-what, the operator, the module (from version 1), the facing point.
            (23, 0x11, wrote(|w| { w.u8(0x83); mark(w, 1.0); w.u16(0x1234); mark(w, 2.0) }), &[1, 27], &[]),
            (23, 0x00, wrote(|w| { w.u8(0x80); mark(w, 1.0); mark(w, 2.0) }), &[1, 25], &[]),
            (27, 0x11, wrote(|w| { w.u8(2); mark(w, 1.0); w.u16(9) }), &[1], &[]),
            // The medic's patient, and where they look.
            (24, 0x11, wrote(|w| { w.u8(0x80); mark(w, 1.0); w.u16(0); mark(w, 2.0); w.u8(0x81); mark(w, 3.0); mark(w, 4.0) }), &[1, 27, 52, 76], &[]),
            (34, 0x11, wrote(|w| { w.u16(0); w.u8(1); mark(w, 3.0) }), &[3], &[]),
            // Fire control: where the weapon fires from.
            (32, 0x11, wrote(|w| { w.u16(5); mark(w, 1.0); w.u8(4) }), &[2], &[]),
            (22, 0x11, wrote(|w| { w.u8(0); mark(w, 1.0); w.u16(5); mark(w, 2.0); w.u8(2) }), &[1, 27], &[]),
            // Transporter pads.
            (39, 0x11, wrote(|w| { w.u16(0); w.u8(3); (1..4).for_each(|i| mark(w, f64::from(i))); w.u8(3) }), &[3, 27, 51], &[]),
            (29, 0x11, wrote(|w| { w.u8(0x80); mark(w, 5.0); w.u16(0); mark(w, 6.0); w.u8(1); mark(w, 7.0); w.u8(0) }), &[1, 27, 52], &[]),
            // A launcher's exit is a point.
            (45, 0x11, wrote(|w| mark(w, 4.0)), &[0], &[]),
            // A fence, then paths: after has-what, cost and lift id from version 9 on. A ladder's last point is a direction.
            (82, 0x11, wrote(|w| { mark(w, 1.0); mark(w, 4.0); w.u8(0x83); w.u32(99) }), &[0, 24], &[]),
            (73, 0x08, wrote(|w| { mark(w, 1.0); mark(w, 2.0); w.u8(0) }), &[0, 24], &[]),
            (73, 0x11, wrote(|w| { w.u8(0x01); w.u16(11); mark(w, 1.0); mark(w, 2.0); w.u8(0) }), &[3, 27], &[]),
            (74, 0x11, wrote(|w| { w.u8(0x07); w.u16(11); w.u16(12); mark(w, 1.0); mark(w, 2.0); w.qstring(Some(&[65])); w.u8(0x82); w.u16(40); mark(w, UP) }), &[5, 29], &[62]),
            // A room void's gravity up, after its tie; a beacon's axis, after the color from 0x0E and not before 0x0A.
            (72, 0x11, wrote(|w| { w.u8(0x80); w.u16(77); w.u8(0x51); mark(w, UP); w.u8(5) }), &[], &[4]),
            (55, 0x11, wrote(|w| { w.raw(&[1, 0xff, 0xff, 0x12, 0x34, 0, 0, 0, 0, 0, 0]); mark(w, UP) }), &[], &[11]),
            (55, 0x0a, wrote(|w| mark(w, UP)), &[], &[0]),
            (55, 0x09, vec![], &[], &[]),
            // A console with no place of its own.
            (33, 0x11, vec![0, 7], &[], &[]),
        ];
        // Unequal scales tell the game's way (M v, then unit) from a normal's.
        let m = multiply(&translation(&[10.0, 20.0, 30.0]), &multiply(&turn([0.0, 0.0, 1.0], 90.0), &scaling(&[2.0, 1.0, 1.0])));
        for (ty, v, b, points, dirs) in cases {
            let p = part(ty, v, b.clone());
            let q = moved_by(&p, &m);
            let mut want = b.clone();
            points.iter().for_each(|&i| put_point(&mut want, i, &apply_point(&m, &stored(&b, i))));
            dirs.iter().for_each(|&i| {
                let d = stored(&b, i);
                // By hand: x' = -y, y' = 2 x, then unit length.
                let len = (d[1] * d[1] + 4.0 * d[0] * d[0] + d[2] * d[2]).sqrt();
                assert!(near(&stored(fields(&q), i), &[-d[1] / len, 2.0 * d[0] / len, d[2] / len]), "type {ty}");
                put_point(&mut want, i, &stored(fields(&q), i));
            });
            assert_eq!(fields(&q), want, "type {ty} at version 0x{v:x}");
            let mut all = [points, dirs].concat();
            all.sort_unstable();
            assert_eq!(moved_mark_offsets(&p), all, "type {ty}");
            assert_eq!((q.id, q.ty, &q.header), (p.id, p.ty, &p.header));
            assert!(q.rev != p.rev);
            reread(&q);
        }
    }

    #[test]
    fn a_mirrored_quad_keeps_its_up_and_its_right() {
        let p = quad(23, 0x11, [0.0, 0.0, 1.0], &wrote(|w| { w.u8(0x83); w.point(&[1.5, 0.5, 1.0]); w.u16(9); w.point(&[1.5, 3.0, 1.0]) }));
        let m = scaling(&[-1.0, 1.0, 1.0]);
        let q = moved_by(&p, &m);
        // ll, ul, ur, then ur, lr, ll.
        assert_eq!([0, 1, 2, 3, 4, 5].map(|k| at(&q, k)), [[-3.0, 0.0, 1.0], [-3.0, 2.0, 1.0], [0.0, 2.0, 1.0], [0.0, 2.0, 1.0], [0.0, 0.0, 1.0], [-3.0, 0.0, 1.0]]);
        assert!(mesh_of(&q).uv.same_bits(&mesh_of(&p).uv), "each place keeps its UV");
        assert_eq!([stored(fields(&q), 1), stored(fields(&q), 27)], [[-1.5, 0.5, 1.0], [-1.5, 3.0, 1.0]]);
        assert!(part_bytes(&moved_by(&q, &m)) == part_bytes(&p), "twice is the first");
        // The two corners that go nowhere are not asked after: only the four that stay can leave the numbers.
        let mut c = Columns::of(mesh_of(&p));
        c.pos = c.pos.set([(3, [1e308, 0.0, 0.0])]);
        let far = p.with_body(PartBody::Quad { mesh: c.finish(Some(mesh_of(&p))), suffix: fields(&p).into() });
        assert!(transform_part(&far, &scaling(&[-10.0, 10.0, 10.0])).is_ok() && transform_part(&far, &scaling(&[10.0, 10.0, 10.0])).is_err());
    }

    #[test]
    fn a_mirrored_box_keeps_its_faces_right_side_out() {
        let mesh = box_faces(&[-1.0, 2.0, 3.0], &[4.0, 5.0, 9.0]);
        let agrees = |m: &Mesh| (0..m.corners_len() as u32 / 3).filter(|t| tri_normal_agrees_with_stored(m.shape.pos.view().tri(*t), m.nrm.view().tri(*t))).count();
        assert_eq!(agrees(&mesh), 0);
        for m in [scaling(&[-1.0, 1.0, 1.0]), multiply(&turn([1.0, 1.0, 0.0], 33.0), &scaling(&[1.0, -2.0, 1.0]))] {
            let q = transform_faces(&mesh, &m).unwrap();
            assert_eq!(agrees(&q), 0);
            // Tri1 (A, B, C) and Tri2 (C, D, A) still share their corners.
            let pos = q.shape.pos.view();
            assert!((0..6).all(|f| pos.at(f * 6 + 2) == pos.at(f * 6 + 3) && pos.at(f * 6) == pos.at(f * 6 + 5)));
        }
    }

    #[test]
    fn normals_that_are_points_move_as_points() {
        let m = translation(&[3.25, -2.5, 5.0]);
        let normal = |p: &Part| *mesh_of(p).nrm.view().at(4);
        // A screen's and a station's, but no other quad's, and only when they aren't of unit length.
        for (ty, stored, want) in [(10, [5.0, 6.0, 8.0], [8.25, 3.5, 13.0]), (23, [5.0, 6.0, 8.0], [8.25, 3.5, 13.0]), (10, [0.0, 0.0, 1.0], [0.0, 0.0, 1.0]), (33, [0.0, 0.0, 1.5], [0.0, 0.0, 1.0])] {
            assert_eq!(normal(&moved_by(&quad(ty, 0x11, stored, &[0; 27]), &m)), want, "type {ty}");
        }
    }

    #[test]
    fn a_void_that_stores_no_up_gets_the_turned_one() {
        let b = wrote(|w| { w.u8(0x80); w.u16(77); w.u8(0x42); w.u8(5) });
        let p = listed(72, 0x11, &b);
        let q = moved_by(&p, &multiply(&translation(&[9.0; 3]), &turn([1.0, 0.0, 0.0], 90.0)));
        assert_eq!((fields(&q).len(), fields(&q)[3], fields(&q)[28]), (b.len() + 24, 0x52, 5));
        assert!(near(&stored(fields(&q), 4), &[0.0, -1.0, 0.0]));
        reread(&q);
        // A turn about it, a move, or nothing stores nothing.
        for m in [translation(&[3.0; 3]), turn([0.0, 0.0, 1.0], 37.0), crate::model::mat4::identity()] {
            assert_eq!(fields(&moved_by(&p, &m)), b);
        }
        assert_eq!(stored(fields(&moved_by(&p, &scaling(&[1.0, 1.0, -1.0]))), 4), [0.0, 0.0, -1.0]);
    }

    #[test]
    fn the_silhouettes_images_go_and_its_extents_stay() {
        let png = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82];
        let sil = |margin: bool, image: bool| {
            wrote(|w| {
                if margin {
                    w.f32(0.5);
                }
                for i in 1..4 {
                    w.f64(f64::from(i));
                    w.f64(-f64::from(i));
                    w.raw(&[0, 0, 0, u8::from(image)]);
                    w.raw(if image { &png } else { &[] });
                }
            })
        };
        // A hull and a window from version 2, the margin from 0x0D; a barrier's after its tie, when it says it has one.
        for (ty, v, before, after) in [(4, 0x11, &[][..], &[][..]), (4, 0x02, &[], &[]), (7, 0x05, &[], &[0, 0, 0, 2, 0, 65]), (77, 0x11, &[0xc1, 0, 3], &[])] {
            let of = |image| [before, &sil(v >= 0x0d, image), after].concat();
            let p = listed(ty, v, &of(true));
            assert_eq!(silhouette_at(&p), Some((before.len(), v >= 0x0d)));
            assert_eq!(fields(&moved_by(&p, &translation(&[1.0; 3]))), of(false), "type {ty} at 0x{v:x}");
            assert_eq!(fields(&clear_silhouette(&p).unwrap()), of(false));
            reread(&moved_by(&p, &translation(&[1.0; 3])));
        }
        for p in [listed(77, 0x11, &[1]), listed(4, 0x01, &[]), listed(4, 0x11, &[])] {
            assert_eq!(silhouette_at(&p), None);
            assert_eq!(fields(&moved_by(&p, &translation(&[1.0; 3]))), fields(&p));
        }
    }

    #[test]
    fn a_polygons_edges_move_with_it() {
        let mut b = MeshBuilder::new(1, 1);
        [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].iter().for_each(|q| { b.corner(*q, [0.0, 0.0, 1.0], [0.0; 2], &[0]); });
        let edge: [u8; 48] = wrote(|w| { w.point(&[1.0, 2.0, 3.0]); w.point(&[4.0, 5.0, 6.0]) }).try_into().unwrap();
        b.face(3, &[0], &[edge], None);
        let m = turn([0.0, 0.0, 1.0], 90.0);
        let q = transform_faces(&b.finish(None), &m).unwrap();
        let e = &q.face_edges(0)[0];
        assert_eq!([point_of(e, 0), point_of(e, 24)], [[-2.0, 1.0, 3.0], [-5.0, 4.0, 6.0]]);
    }

    #[test]
    fn a_part_that_cannot_move_is_refused_by_name() {
        let flat = scaling(&[0.0, 1.0, 1.0]);
        assert_eq!(said(transform_part(&listed(4, 0x11, &[]), &flat)), "part 8 (Hull, type 4) can't be moved: this transform flattens the part (a scale of zero), so its surfaces would have no direction");
        // A state part whose fields don't decode is named once, though its decoder names it too.
        for ty in STATE_MESH_TYPES {
            let p = state_part(ty, 0x11, 0, &[0], &[]);
            let why = said(transform_part(&p, &translation(&[1.0; 3])));
            assert!(can_transform(&p) && why.contains(" can't be moved: the data ends early") && why.matches("part 9").count() == 1, "{why}");
        }
        assert_eq!(said(transform_part(&listed(4, 0x11, &[]), &translation(&[f64::MAX, 0.0, 0.0]))), "taken");
        let far = scaling(&[1e100, 1e100, 1e100]);
        assert_eq!(said(transform_part(&moved_by(&listed(4, 0x11, &[]), &translation(&[1e250, 0.0, 0.0])), &far)), "part 8 (Hull, type 4) can't be moved: the transform would move a coordinate to a value that is not a finite number");
    }

    fn invalid(margin: bool) -> Vec<u8> {
        vec![0; 60 + if margin { 4 } else { 0 }]
    }

    #[test]
    fn a_door_and_landing_gear_move_whole_and_their_silhouettes_are_made_again() {
        let some = |margin: bool| [vec![1; if margin { 4 } else { 0 }], [&[1; 16][..], &[0; 4]].concat().repeat(3)].concat();
        let m = multiply(&translation(&[1.0, 2.0, 3.0]), &scaling(&[-1.0, 1.0, 1.0]));
        let rest = |s: Vec<u8>, a: Vec3, b: Vec3| wrote(|w| { w.raw(&s); w.u8(0x0c); w.point(&a); w.point(&b) });
        // The second switch is stored as zero: not set, so it stays.
        let p = state_part(DOOR, 0x11, 10, &[0, 10], &rest(some(true), [1.0, 5.0, 4.0], [0.0; 3]));
        let q = moved_by(&p, &m);
        assert_eq!(fields(&q), rest(invalid(true), [0.0, 7.0, 7.0], [0.0; 3]));
        let PartBody::State(s) = &q.body else { panic!("no state part") };
        assert_eq!(s.current, StateId(10));
        // Every state's shape moves, each with its winding turned back.
        for (mesh, was) in q.meshes().zip(p.meshes()) {
            assert!((0..36).all(|k| *mesh.shape.pos.view().at(k) == apply_point(&m, was.shape.pos.view().at(k / 3 * 3 + 2 - k % 3))));
        }
        // Before version 2 a door has no silhouette, and gets none.
        assert!(fields(&moved_by(&state_part(DOOR, 0x01, 0, &[0], &[]), &m)).is_empty());
        for v in [0x0c, 0x11] {
            let gear = |s: Vec<u8>| [&[2, 0][..], &s, &[10], &s].concat();
            assert_eq!(fields(&moved_by(&state_part(LANDING_GEAR, v, 0, &[0, 10], &gear(some(v >= 0x0d))), &m)), gear(invalid(v >= 0x0d)));
        }
    }

    #[test]
    fn a_lifts_stops_are_said_again_in_the_moved_space() {
        use crate::model::state_parts::{G_ARTIFICIAL, LIFT_CAR};
        let empty = state_part(LIFT, 0x13, 0, &[0, 1], &[0xff, 0xff, 0xff, 0xff, 0, 0]);
        let segments = wrote(|w| { w.raw(&[0x5a, 0, 1, 0]); w.point(&[1.0, 0.0, 0.0]); w.point(&[1.0, 0.0, 12.0]) });
        let up12 = transpose(&translation(&[0.0, 0.0, 12.0]));
        let b = crate::model::state_parts::LiftBody { current_stop: [65].into(), stops: vec![crate::model::state_parts::LiftStop { name: [65].into(), matrix: up12 }], gravity: G_ARTIFICIAL, up: [0.0, 0.6, 0.8], extra: segments.into() };
        let p = encode_lift(&empty, LIFT_CAR, state_boxes(&[0, 1]), &b).unwrap();
        // Turned a quarter about x, up is -y: the stop 12 ft up is 12 ft along -y, wherever the lift was moved to.
        let q = moved_by(&p, &multiply(&translation(&[7.0, 8.0, 9.0]), &turn([1.0, 0.0, 0.0], 90.0)));
        let c = decode_lift(&q).unwrap();
        assert!(near(&[c.stops[0].matrix[12], c.stops[0].matrix[13], c.stops[0].matrix[14]], &[0.0, -12.0, 0.0]));
        assert!((0..12).all(|i| (c.stops[0].matrix[i] - crate::model::mat4::identity()[i]).abs() < 1e-12));
        assert!(near(&c.up, &[0.0, -0.8, 0.6]) && c.extra[..4] == [0x5a, 0, 1, 0] && c.current_stop == b.current_stop);
        assert!(near(&stored(&c.extra, 4), &[8.0, 8.0, 9.0]) && near(&stored(&c.extra, 28), &[8.0, -4.0, 9.0]));
        assert!(said(transform_part(&p, &scaling(&[1.0, 0.0, 1.0]))).ends_with("this transform flattens the part (a scale of zero), so it has no inverse"));
    }

    /// An upright turret, its gun along +y, off the origin, with uneven limits and nothing on a shared axis.
    fn turret() -> (Part, TurretBody) {
        let b = TurretBody {
            base_axis: [0.0, 0.0, 1.0], base_pivot: [12.0, 22.0, 5.0], base_pivot_max: 1.5, base_pivot_min: -0.25,
            gun_axis: [1.0, 0.0, 0.0], gun_emit_loc: [12.25, 29.0, 8.5], gun_emit_vec: [0.0, 1.0, 0.0],
            gunner_location: [3.0, -4.0, 2.0], gunner_position: 2, gun_pivot: [12.0, 22.5, 8.0], gun_pivot_max: 0.75, gun_pivot_min: -0.5,
            module: Some(247), gunner_facing: Some([4.0, -2.0, 2.5]), gun_sight_loc: Some([12.5, 23.0, 9.0]),
        };
        let bare = state_part(TURRET, 0x11, 1, &[], &[0; 187]);
        (encode_turret(&bare, StateId(1), state_boxes(&[0, 1, 2, 3]), &b).unwrap(), b)
    }
    /// The gun's place in play at two angles: TurretGunMatrix (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:21391-21399).
    fn gun_at(b: &TurretBody, base: f64, gun: f64) -> Mat4 {
        let back = |q: &Vec3| translation(&q.map(|x| -x));
        let r = |a: Vec3, x: f64| rotation(&a, x.to_degrees()).unwrap();
        let hinge = std::array::from_fn(|k| b.gun_pivot[k] - b.base_pivot[k]);
        [r(b.base_axis, base), translation(&hinge), r(b.gun_axis, gun), back(&b.gun_pivot)].iter().fold(translation(&b.base_pivot), |m, n| multiply(&m, n))
    }

    #[test]
    fn a_mirrored_turret_is_the_mirror_image_in_play() {
        let (p, _) = turret();
        let slant = {
            let [x, y, z] = [0.6, -0.48, 0.64];
            [1.0 - 2.0 * x * x, -2.0 * x * y, -2.0 * x * z, 0.0, -2.0 * x * y, 1.0 - 2.0 * y * y, -2.0 * y * z, 0.0, -2.0 * x * z, -2.0 * y * z, 1.0 - 2.0 * z * z, 0.0, 0.0, 0.0, 0.0, 1.0]
        };
        let grown = multiply(&turn([0.2, 1.0, 0.4], 50.0), &scaling(&[-1.5, 1.5, 1.5]));
        for mount in [crate::model::mat4::identity(), turn([0.0, 1.0, 0.0], 180.0), turn([0.0, 1.0, 0.0], 90.0), turn([0.4, 0.1, 1.0], 33.0)] {
            let first = moved_by(&p, &mount);
            let b = decode_turret(&first).unwrap();
            for m in [scaling(&[-1.0, 1.0, 1.0]), scaling(&[1.0, -1.0, 1.0]), scaling(&[1.0, 1.0, -1.0]), scaling(&[-1.0; 3]), slant, grown] {
                let q = moved_by(&first, &m);
                let c = decode_turret(&q).unwrap();
                // At the opposite base angle and the same gun angle, what the gun carries is in the mirrored place.
                for (base, gun) in [(0.0, 0.0), (0.9, 0.4), (-2.2, -0.3)] {
                    for (mine, other) in [(b.gun_emit_loc, c.gun_emit_loc), (b.gun_sight_loc.unwrap(), c.gun_sight_loc.unwrap()), ([1.0, 2.0, 3.0], apply_point(&m, &[1.0, 2.0, 3.0]))] {
                        let want = apply_point(&m, &apply_point(&gun_at(b, base, gun), &mine));
                        let got = apply_point(&gun_at(c, -base, gun), &other);
                        assert!((0..3).all(|k| (want[k] - got[k]).abs() < 1e-9), "{want:?} {got:?}");
                    }
                }
                // The sight's up, -emit × gun axis, stays on the base axis's side: the gunner sees nothing upside down.
                let up = |t: &TurretBody| -dot(&cross(&t.gun_emit_vec, &t.gun_axis), &t.base_axis);
                assert!((up(b) - 1.0).abs() < 1e-9 && (up(c) - 1.0).abs() < 1e-9);
                assert_eq!([c.base_pivot_min, c.base_pivot_max, c.gun_pivot_min, c.gun_pivot_max], [-1.5, 0.25, -0.5, 0.75]);
                assert_eq!((c.module, c.gunner_position), (Some(247), 2));
                assert!((0..3).all(|k| (c.gunner_location[k] - apply_point(&m, &b.gunner_location)[k]).abs() < 1e-9));
            }
        }
        // Across an axis, twice is the first byte for byte.
        for m in [scaling(&[-1.0, 1.0, 1.0]), scaling(&[1.0, -1.0, 1.0]), scaling(&[1.0, 1.0, -1.0])] {
            let once = moved_by(&p, &m);
            assert!(part_bytes(&once) != part_bytes(&p) && part_bytes(&moved_by(&once, &m)) == part_bytes(&p));
        }
        // Without a mirror the limits stay.
        let c = decode_turret(&moved_by(&p, &turn([0.0, 0.0, 1.0], 90.0))).unwrap().clone();
        assert_eq!([c.base_pivot_min, c.base_pivot_max], [-0.25, 1.5]);
    }

    #[test]
    fn limits_of_zero_keep_their_bytes_under_a_mirror_and_what_is_not_stored_stays_so() {
        let (p, b) = turret();
        let bare = TurretBody { base_pivot_max: 0.0, base_pivot_min: 0.0, gunner_facing: None, gun_sight_loc: None, ..b };
        let q = moved_by(&encode_turret(&p, StateId(1), state_boxes(&[0]), &bare).unwrap(), &scaling(&[-1.0, 1.0, 1.0]));
        let c = decode_turret(&q).unwrap();
        assert_eq!([c.base_pivot_max.to_bits(), c.base_pivot_min.to_bits()], [0, 0]);
        assert!(c.gunner_facing.is_none() && c.gun_sight_loc.is_none());
    }

    #[test]
    fn a_turrets_piece_moves_with_its_own_fields_alone() {
        let (p, b) = turret();
        let m = translation(&[1.0, 0.0, 0.0]);
        let on = |q: Vec3| [q[0] + 1.0, q[1], q[2]];
        // Each piece, the states whose shapes are its own, and its fields moved.
        let cases = [
            (TurretPiece::Base, &[0][..], TurretBody { base_pivot: on(b.base_pivot), ..b.clone() }),
            (TurretPiece::Gun, &[1, 3], TurretBody { gun_pivot: on(b.gun_pivot), gun_emit_loc: on(b.gun_emit_loc), gun_sight_loc: b.gun_sight_loc.map(on), ..b.clone() }),
            (TurretPiece::Screen, &[2], b.clone()),
            (TurretPiece::Gunner, &[], TurretBody { gunner_location: on(b.gunner_location), gunner_facing: b.gunner_facing.map(on), ..b.clone() }),
        ];
        for (piece, states, want) in cases {
            let q = transform_turret_piece(&p, piece, &m).unwrap();
            assert_eq!(decode_turret(&q).unwrap(), &want, "{piece:?}");
            let PartBody::State(s) = &q.body else { panic!("no state part") };
            for (x, was) in s.meshes.iter().zip(p.meshes()) {
                assert_eq!(x.mesh.rev != was.rev, states.contains(&x.state.0), "{piece:?}, state {}", x.state.0);
            }
        }
    }
}
