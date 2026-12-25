// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! What the report's geometric checks and room ids ask of the collision model (checks/geometry-checks.ts), as the game asks
//! it once Parts::Finalize has run (OpenShoresMain@5972fc2 src/lib/data/designs/auscdesign.cpp:2801-2836): each part's
//! vertices (VertexIds / VertexLoc), the void planarity test (CheckVoidFacesPlanar), hull extents, the stateless
//! IsInsideObstructionModel, the hull continuity flood fill (OpenShoresMain@5972fc2
//! src/lib/data/designs/auscreport.cpp:1318-1409), RoomVoidContainingLoc(loc, elevate) (OpenShoresMain@5972fc2
//! src/lib/data/designs/auscparts.cpp:6165-6177) with the parts it calls, and the operator locations ReportDesign feeds it
//! (OpenShoresMain@5972fc2 src/lib/data/designs/auscdesign.cpp:2024-2112). Line numbers with no file named are of
//! auscparts.cpp. ship_parts.rs runs the checks; this file only answers the questions. Units are feet; z is up.

pub(crate) use crate::build::rooms::num_setting as number_setting;
use crate::checks::qt_text::format_qt_double;
use crate::companion::DesignState;
use crate::format::binary::Reader;
use crate::format::design::Design;
use crate::format::errors::{guarded, SohError};
use crate::format::part_types::*;
use crate::format::parts::{station_layout, Part, PartBody, PartId, StateId};
use crate::format::units::FEET_PER_METER;
use crate::geometry::movement::lift_gravity_up;
use crate::geometry::obstruction::{finalized_silhouette, finalized_solid_list, live_of, solid_silhouette};
use crate::geometry::rasterise::{build_silhouette, lift_stop_meshes, project3, state_faces, state_mesh};
use crate::geometry::silhouette::{is_inside_silhouette, Silhouette, OBSTRUCT_MARGIN_FT};
use crate::geometry::state::{finalized_state, gear_state_in};
use crate::geometry::voids::{is_inside_stored_faces, non_planar_faces};
use crate::js::jsmath::pow;
use crate::js::map::{JsMap, JsSet};
use crate::mesh::Mesh;
use crate::model::bodies::{kept_at_finalize, lift_body};
use crate::model::body_common::body_version;
use crate::model::old_plan::plan_answers_room_lookups;
use crate::model::settings::{setting_of, SettingValue};
use crate::model::state_parts::LIFT_ROOM_VOID;
use crate::rev::Rev;
use crate::vec3::{add_scaled, box_of, Bounds, Vec3};
use std::collections::HashSet;
use std::sync::Arc;
use crate::planned::Makers;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// AuScLift::STATES (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:5000-5006): Finalize removes DoorJig (1) and
/// CarOriginal (2) (13332-13336).
const LIFT_REMOVED: [StateId; 2] = [StateId(1), StateId(2)];

/// The hull parts contiguous with the biggest: their `Rev`s, in the order they joined.
#[derive(Clone)]
pub struct ContiguousHullResult {
    pub joined: JsSet<Rev>,
    pub size: f64,
}

// ------------------------------------------------------------------ vertices

/// AuScFace::Vertex(i) for i < VertexCount(): a triangle's three corners, a quad's Tri1 corners then Tri2's V1
/// (OpenShoresMain@5972fc2 src/lib/math/auscface.h:2428-2434), a polygon's triangles' corners in order (OpenShoresMain@5972fc2
/// src/lib/math/auscface.cpp:3426-3454).
fn vertices_of(m: &Mesh) -> Arc<[Vec3]> {
    let pos = m.shape.pos.view();
    let mut out = Vec::with_capacity(m.corners_len());
    for f in 0..m.faces() {
        let c = m.corners(f);
        if m.kind(f) == 2 && c.len() >= 6 {
            out.extend(pos.iter_of(c.start..c.start + 3).chain([pos.at(c.start + 4)]));
        } else {
            out.extend(pos.iter_of(c));
        }
    }
    out.into()
}

/// The part's vertices in vertex id order, as VertexIds and VertexLoc give them after Parts::Finalize: a mesh's or void's
/// faces (AuScMeshBase, AuScVoid, OpenShoresMain@5972fc2 src/lib/math/auscface.h:4054), a state part's mesh for its current
/// state (AuScStatePart, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:10791-10805) in its finalized state (a lift
/// whose current state Finalize removed has none). Other parts have none here (the checks never ask them). Kept on the part.
pub fn part_vertex_locs(p: &Arc<Part>) -> Result<Arc<[Vec3]>, SohError> {
    let held = &p.memo.get_or_init(Box::default).vertices;
    if let Some(v) = held.get() {
        return Ok(v.clone());
    }
    let made = guarded(
        || {
            let mesh = match &p.body {
                PartBody::List { mesh, .. } | PartBody::Quad { mesh, .. } => Some(mesh.clone()),
                PartBody::State(_) => match finalized_state(p)? {
                    Some(st) if p.ty != LIFT || !LIFT_REMOVED.contains(&st) => state_faces(p, st)?,
                    _ => None,
                },
                PartBody::Path(_) => None,
            };
            Ok(mesh.map_or_else(|| [].into(), |m| vertices_of(&m)))
        },
        [].into(),
    )?;
    Ok(held.get_or_init(|| made).clone())
}

/// CheckVoidFacesPlanar: every face of a void is planar (AuScVoid, OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.cpp:23403-23407), and of a lift's RoomVoid state (AuScLift, 13666-13674, true without one);
/// true for every other part (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:1657).
pub fn void_faces_planar(p: &Arc<Part>) -> Result<bool, SohError> {
    let faces = match (&p.body, p.ty) {
        (PartBody::List { mesh, .. }, ENVIRONMENT_VOID | HULL_VOID | ROOM_VOID) => Some(mesh.clone()),
        (PartBody::State(_), LIFT) => guarded(|| state_faces(p, LIFT_ROOM_VOID), None)?,
        _ => None,
    };
    Ok(faces.is_none_or(|m| non_planar_faces(&m).is_empty()))
}

/// min.Distance2(max) of AuScPart::HullExtents(min, max) (OpenShoresMain@5972fc2
/// src/lib/data/designs/auscreport.cpp:1119-1121): a hull's face extents (AuScHull::HullExtents, OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.cpp:9961-9968); the base HullExtents leaves both points at the origin, so landing gear and a
/// hull without faces measure 0.
pub fn hull_extents_size(p: &Arc<Part>) -> f64 {
    let PartBody::List { mesh, .. } = &p.body else { return 0.0 };
    match box_of(mesh.shape.pos.view().iter()) {
        Some(b) if p.ty == HULL => pow(b.max[0] - b.min[0], 2.0) + pow(b.max[1] - b.min[1], 2.0) + pow(b.max[2] - b.min[2], 2.0),
        _ => 0.0,
    }
}

// ------------------------------------------------------------------ vertices in the obstruction model

/// Whether the box can hold a point inside `s` (is_inside_silhouette's open extents on each axis).
fn box_meets(b: &Bounds, s: &Silhouette) -> bool {
    b.max[0] > s.yz.min && b.min[0] < s.yz.max && b.max[1] > s.xz.min && b.min[1] < s.xz.max && b.max[2] > s.xy.min && b.min[2] < s.xy.max
}

/// A test of AuScParts::IsInsideObstructionModel(loc) after Parts::Finalize (obstruction.ts isInsideObstructionModel) for the
/// vertices of one part: the same answer, from only the solids whose silhouette boxes meet the vertices' box, the one that
/// held the last vertex tested first.
struct Inside {
    near: Vec<Arc<Silhouette>>,
    last: usize,
}

impl Inside {
    fn new(d: &Arc<Design>, verts: &[Vec3]) -> Result<Inside, SohError> {
        let Some(b) = box_of(verts) else { return Ok(Inside { near: vec![], last: 0 }) };
        Ok(Inside { near: finalized_solid_list(d)?.iter().map(|x| &x.silhouette).filter(|s| box_meets(&b, s)).cloned().collect(), last: 0 })
    }

    fn holds(&mut self, v: &Vec3) -> bool {
        if self.near.get(self.last).is_some_and(|s| is_inside_silhouette(s, v)) {
            return true;
        }
        let found = (0..self.near.len()).find(|i| *i != self.last && is_inside_silhouette(&self.near[*i], v));
        self.last = found.unwrap_or(self.last);
        found.is_some()
    }
}

/// Whether one of the part's vertices is inside the obstruction model (OpenShoresMain@5972fc2
/// src/lib/data/designs/auscreport.cpp:1138-1148, 1237-1248).
pub fn any_vertex_inside_model(d: &Arc<Design>, p: &Arc<Part>) -> Result<bool, SohError> {
    let verts = part_vertex_locs(p)?;
    let mut inside = Inside::new(d, &verts)?;
    Ok(verts.iter().any(|v| inside.holds(v)))
}

/// Whether a lift has a vertex inside the obstruction model when it is placed at one of its stops (OpenShoresMain@6d747b4
/// src/lib/data/designs/auscreport.cpp:1150-1162). The stops are a QMap, so a repeated name counts with its last matrix. False
/// for any other part, which has no stops.
pub fn any_vertex_inside_model_at_a_stop(d: &Arc<Design>, p: &Arc<Part>) -> Result<bool, SohError> {
    let Some(b) = lift_body(p) else { return Ok(false) };
    let stops: JsMap<_, _> = b.stops.iter().map(|s| (s.name.clone(), &s.matrix)).collect();
    let verts = part_vertex_locs(p)?;
    for m in stops.values() {
        let at: Vec<Vec3> = verts.iter().map(|v| project3(m, v)).collect();
        let mut inside = Inside::new(d, &at)?;
        if at.iter().any(|v| inside.holds(v)) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The first of the part's vertices, in vertex id order, outside the obstruction model (auscreport.cpp 1264-1269), or None.
pub fn first_vertex_outside_model(d: &Arc<Design>, p: &Arc<Part>) -> Result<Option<Vec3>, SohError> {
    let verts = part_vertex_locs(p)?;
    let mut inside = Inside::new(d, &verts)?;
    Ok(verts.iter().find(|v| !inside.holds(v)).copied())
}

// ------------------------------------------------------------------ hull continuity

struct HullMember {
    rev: Rev,
    verts: Arc<[Vec3]>,
    /// The vertices' box, for a quick miss against a silhouette's box.
    bounds: Option<Bounds>,
    sil: Option<Arc<Silhouette>>,
}

fn member(d: &Arc<Design>, p: &Arc<Part>) -> Result<HullMember, SohError> {
    let verts = part_vertex_locs(p)?;
    Ok(HullMember { rev: p.rev, bounds: box_of(verts.iter()), verts, sil: finalized_silhouette(d, p)? })
}

/// Whether a vertex of `a` is inside `b`'s silhouette (b.IsInsideObstructionModel).
fn any_vertex_inside(a: &HullMember, b: &HullMember) -> bool {
    let (Some(s), Some(bounds)) = (&b.sil, &a.bounds) else { return false };
    box_meets(bounds, s) && a.verts.iter().any(|v| is_inside_silhouette(s, v))
}

/// The hull and landing gear parts contiguous with `seed` (OpenShoresMain@5972fc2
/// src/lib/data/designs/auscreport.cpp:1318-1393): a part joins when one of its vertices is inside the obstruction model of a
/// part already joined, or one of a joined part's vertices is inside its own. The game repeats passes until nothing joins,
/// which reaches the connected set this walk reaches, whatever the order. `parts` are the design's kept hull and landing gear
/// parts; `seed` the biggest one the part loop found. A null seed (no hull part with extents) crashes the game (it
/// dereferences the null part); here it joins nothing and, as in the game's set, counts as one member.
pub fn contiguous_hull(d: &Arc<Design>, parts: &[Arc<Part>], seed: Option<&Arc<Part>>) -> Result<ContiguousHullResult, SohError> {
    let mut joined = JsSet::new();
    let Some(seed) = seed else { return Ok(ContiguousHullResult { joined, size: 1.0 }) };
    joined.add(seed.rev);
    let mut left = parts.iter().map(|p| member(d, p)).collect::<Result<Vec<_>, _>>()?;
    left.retain(|m| m.rev != seed.rev);
    let mut queue = std::collections::VecDeque::from([member(d, seed)?]);
    while let Some(m) = queue.pop_front() {
        let mut still = Vec::with_capacity(left.len());
        for c in left {
            if any_vertex_inside(&c, &m) || any_vertex_inside(&m, &c) {
                joined.add(c.rev);
                queue.push_back(c);
            } else {
                still.push(c);
            }
        }
        left = still;
    }
    let size = joined.len() as f64;
    Ok(ContiguousHullResult { joined, size })
}

/// The landing gear with faces that touches neither a hull part nor gear that does, with all gear as `s` has it: the test of
/// contiguous_hull, which the game makes of the stored pose alone. Gear without a collision shape is asked by the one it would get.
pub(crate) fn apart_from_hull(d: &Arc<Design>, s: &DesignState) -> Result<HashSet<PartId>, SohError> {
    let mut queue = live_of(d, &[HULL]).into_iter().map(|p| member(d, p)).collect::<Result<Vec<_>, _>>()?;
    let mut left = vec![];
    for p in live_of(d, &[LANDING_GEAR]) {
        let Some(mesh) = state_mesh(p, gear_state_in(p, s)?).filter(|m| m.faces() > 0) else { continue };
        let verts = vertices_of(mesh);
        let sil = solid_silhouette(d, p, s)?.or_else(|| build_silhouette(mesh, OBSTRUCT_MARGIN_FT));
        left.push((p.id, HullMember { rev: p.rev, bounds: box_of(verts.iter()), verts, sil }));
    }
    while let Some(m) = queue.pop() {
        let mut still = Vec::with_capacity(left.len());
        for (id, c) in left {
            if any_vertex_inside(&c, &m) || any_vertex_inside(&m, &c) {
                queue.push(c);
            } else {
                still.push((id, c));
            }
        }
        left = still;
    }
    Ok(left.into_iter().map(|x| x.0).collect())
}

// ------------------------------------------------------------------ room ids

/// The part the game holds under an id after finalize: the last part of that id in the file (AuScParts is a QHash filled by
/// insert, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:810, and ignored types are never created), and none when
/// Finalize doesn't keep it (kept_at_finalize: omitted, a jig or sketch, or a lift with no room void state). An earlier part of
/// the same id was already replaced, so it doesn't come back. A tied void looks its part up in these (AuScVoid::IsInsideVoid,
/// OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:23293-23305).
pub(crate) fn kept_by_id(d: &Design, id: PartId) -> Option<&Arc<Part>> {
    d.parts.held(id).filter(|p| kept_at_finalize(p))
}

/// State() after Parts::Finalize: a state part's finalized state, 0 for any other part (OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.h:3190).
fn final_state_of(p: &Arc<Part>) -> Result<StateId, SohError> {
    let state = if matches!(p.body, PartBody::State(_)) { guarded(|| finalized_state(p), None)? } else { None };
    Ok(state.unwrap_or(StateId(0)))
}

/// What a room lookup asks of a room void, or of a lift's.
pub(crate) struct RoomVoidData {
    /// The faces tested: a room void's own, a lift's room void at the stop it is at.
    faces: Arc<Mesh>,
    /// m_GravityUp, (0, 0, 1) when absent or zero.
    up: Vec3,
    /// A room void's associated part and state (0: none); a lift's room void has none.
    assoc_part: PartId,
    assoc_state: f64,
}

fn read_room_void(p: &Arc<Part>) -> Result<Option<RoomVoidData>, SohError> {
    match (&p.body, p.ty) {
        (PartBody::List { mesh, .. }, ROOM_VOID) => {
            let up = match setting_of(p, "gravity_up") {
                Some(SettingValue::Vec3(g)) if *g != [0.0; 3] => *g,
                _ => [0.0, 0.0, 1.0],
            };
            let assoc_part = PartId(number_setting(p, "assoc_part").unwrap_or(0.0) as u16);
            Ok(Some(RoomVoidData { faces: mesh.clone(), up, assoc_part, assoc_state: number_setting(p, "assoc_state").unwrap_or(0.0) }))
        }
        (PartBody::State(_), LIFT) => {
            let Some(mesh) = state_faces(p, LIFT_ROOM_VOID)? else { return Ok(None) };
            // IsAtDesignStop (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:5120): no current stop, or one that isn't a
            // stop; then the mesh is where it is. Otherwise the mesh at the current stop (StopMatrixDesign; QMap::insert keeps a
            // repeated name's last matrix).
            let at = lift_body(p).filter(|b| !b.current_stop.is_empty()).and_then(|b| b.stops.iter().rposition(|s| s.name == b.current_stop));
            let moved = match at {
                Some(at) => lift_stop_meshes(p, Some(LIFT_ROOM_VOID))?.get(at).cloned(),
                None => None,
            };
            let up = lift_gravity_up(p)?.unwrap_or([0.0, 0.0, 1.0]);
            Ok(Some(RoomVoidData { faces: moved.unwrap_or(mesh), up, assoc_part: PartId(0), assoc_state: 0.0 }))
        }
        _ => Ok(None),
    }
}

/// Kept on the part.
fn room_void_data(p: &Arc<Part>) -> Result<Option<&RoomVoidData>, SohError> {
    let held = &p.memo.get_or_init(Box::default).room;
    if held.get().is_none() {
        let made = guarded(|| read_room_void(p), None)?;
        held.get_or_init(|| made);
    }
    Ok(held.get().and_then(Option::as_ref))
}

/// AuScParts::RoomVoidContainingLoc(loc, elevate) (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:6165-6177): the id
/// of the first room void, in part order, that contains `loc` raised by `elevate` feet along the void's gravity up, or 0. When
/// the design has an Old Plan whose design parses, the game asks the plan's walk model instead (6167-6168), which Drydock
/// doesn't build (model/old_plan.rs): a known limit.
///
/// - A room void (AuScRoomVoid::IsInsideRoomVoid, 23659-23663, with the stateless AuScVoid::IsInsideVoid, 23293-23310): tied to
///   a part that finalize kept, it counts only when that part's State() is exactly the tied state; then
///   TestInside(loc + up * elevate) != 1.
/// - A lift's room void (AuScLift::IsInsideRoomVoid, 13544-13561): at its current stop, tested at loc + up * elevate (the game
///   moves the point into the stop's space instead, which differs only in rounding).
///
/// Only the parts the game holds and Finalize keeps are asked. The game walks AuScParts, a QHash, in its per-process order; this
/// goes by the file's part order.
pub fn room_void_containing_loc(d: &Arc<Design>, loc: &Vec3, elevate: f64) -> Result<PartId, SohError> {
    let index = d.parts.index();
    // The room voids and the lifts, each by place: the two lists taken as one, in part order.
    let (mut voids, mut lifts) = (index.of_type(ROOM_VOID).iter().peekable(), index.of_type(LIFT).iter().peekable());
    loop {
        let next = match (voids.peek(), lifts.peek()) {
            (Some(a), Some(b)) if a < b => voids.next(),
            (_, Some(_)) => lifts.next(),
            _ => voids.next(),
        };
        let Some(p) = next.and_then(|i| d.parts.get(*i as usize)) else { return Ok(PartId(0)) };
        let Some(v) = room_void_data(p)? else { continue };
        if v.assoc_part != PartId(0) {
            if let Some(a) = kept_by_id(d, v.assoc_part) {
                if f64::from(final_state_of(a)?.0) != v.assoc_state {
                    continue;
                }
            }
        }
        if is_inside_stored_faces(&v.faces, &add_scaled(loc, &v.up, elevate)) {
            return Ok(p.id);
        }
    }
}

/// AuScParts::RoomVoidGravityUp(roomId) (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:6234-6245): (0, 0, 1) for a
/// plan's room or an id the design doesn't hold (0 among them), else the room void's gravity up (a stored zero reads as
/// (0, 0, 1)), or a lift's at the stop it is at (lift_gravity_up). A part of any other kind gives (0, 0, 1) (AuScPart::GravityUp,
/// OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:1996-2000).
pub fn room_void_gravity_up(d: &Arc<Design>, room_id: PartId) -> Result<Vec3, SohError> {
    if plan_answers_room_lookups(d)? {
        return Ok([0.0, 0.0, 1.0]);
    }
    let v = match kept_by_id(d, room_id) {
        Some(p) => room_void_data(p)?,
        None => None,
    };
    Ok(v.map_or([0.0, 0.0, 1.0], |v| v.up))
}

/// AuScFaceQuad::FaceLocation (OpenShoresMain@5972fc2 src/lib/math/auscface.h:2262-2265): (Tri1.V0 + Tri1.V1 + Tri2.V0 +
/// Tri2.V1) / 4, of a part's first face. A triangle's or polygon's FaceLocation is its triangles' center; screens and stations
/// are always quads.
fn face_location(p: &Part) -> Option<Vec3> {
    let (PartBody::List { mesh, .. } | PartBody::Quad { mesh, .. }) = &p.body else { return None };
    if mesh.faces() == 0 {
        return None;
    }
    let (c, pos) = (mesh.corners(0), mesh.shape.pos.view());
    if mesh.kind(0) == 2 && c.len() >= 6 {
        let [a, b, d, e] = [0, 1, 3, 4].map(|i| pos.at(c.start + i));
        return Some(std::array::from_fn(|k| (a[k] + b[k] + d[k] + e[k]) / 4.0));
    }
    let n = c.len() as f64;
    (n > 0.0).then(|| std::array::from_fn(|k| pos.iter_of(c.clone()).fold(0.0, |s, v| s + v[k]) / n))
}

/// OperatorLoc (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:2693): a station's m_Location (auscparts.h 6404), a
/// console's face location (AuScConsole, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:17026), a turret's gunner
/// location (auscparts.h 10157, read after its state meshes, auscparts.cpp 20546-20556). None when it can't be read.
pub fn operator_loc(p: &Arc<Part>) -> Result<Option<Vec3>, SohError> {
    match (&p.body, p.ty) {
        // Base axis, base pivot, base pivot max and min, gun axis, gun emit location and vector, then the gunner.
        (PartBody::State(s), TURRET) => guarded(
            || {
                let mut r = Reader::new(&s.rest);
                r.skip(24 * 2 + 4 * 2 + 24 * 3)?;
                r.point().map(Some)
            },
            None,
        ),
        (_, CONSOLE_COMMAND..=CONSOLE_TRANSPORTER) => Ok(face_location(p)),
        (PartBody::Quad { suffix, .. } | PartBody::List { suffix, .. }, _) => {
            let at = station_layout(p.ty, body_version(p), suffix).and_then(|s| s.operator);
            Ok(at.and_then(|at| Reader::new(suffix.get(at..)?).point().ok()))
        }
        _ => Ok(None),
    }
}

/// Center() of a screen or icon (AuScScreen::Center, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:14644): its face
/// location.
pub fn screen_center(p: &Arc<Part>) -> Option<Vec3> {
    face_location(p)
}

// ------------------------------------------------------------------ message points

/// A point as the game prints it in a message: feet to meters, FROUND to the millimeter (OpenShoresMain@5972fc2
/// src/lib/math/aumath.h:46), then %L.
pub fn meters_text(p: &Vec3) -> [String; 3] {
    p.map(|x| {
        let m = x / FEET_PER_METER;
        let mm = ((m + if m > 0.0 { 0.5 * 0.001 } else { -0.5 * 0.001 }) / 0.001).trunc();
        if mm.abs() < 1e6 { millimeters_text(mm as i32) } else { qt_double_l(mm * 0.001) }
    })
}

/// qt_double_l of fewer than a million whole millimeters times 0.001, from the digits of the number: they are at most six,
/// which is what %g prints, and there is no thousand to group. A design full of parts has a problem with such a point for
/// most of them, and the general way took a tenth of its check.
fn millimeters_text(mm: i32) -> String {
    let n = mm.unsigned_abs();
    let (whole, part) = (n / 1000, format!("{:03}", n % 1000));
    let (sign, part) = (if mm < 0 { "-" } else { "" }, part.trim_end_matches('0'));
    if part.is_empty() { format!("{sign}{whole}") } else { format!("{sign}{whole}.{part}") }
}

/// QString::arg(double) under %L in en-US: format_qt_double with the integer digits grouped by commas.
pub fn qt_double_l(x: f64) -> String {
    let s = format_qt_double(x);
    if s.contains('e') {
        return s;
    }
    let (int, frac) = s.split_once('.').map_or((&s[..], None), |(a, b)| (a, Some(b)));
    let (sign, digits) = int.strip_prefix('-').map_or(("", int), |d| ("-", d));
    let mut out = sign.to_owned();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if let Some(f) = frac {
        out.push('.');
        out.push_str(f);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_millimeters_print_as_percent_g_prints_them() {
        for mm in (-999_999..1_000_000).step_by(37).chain([-999_999, -1000, -10, -1, 0, 1, 10, 100, 1000, 999_999]) {
            assert_eq!(millimeters_text(mm), qt_double_l(f64::from(mm) * 0.001));
        }
    }
}
