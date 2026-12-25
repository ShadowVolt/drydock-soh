// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Designer collision diagnostics (checks/diagnostics-collision.ts; spec §5.5b, "Popping out of the interior", and the calls made after the
//! reviewer's questions): room voids past their room's walls, room voids in no room, gaps between voids along walk paths and through
//! doorways, void shells that aren't closed or planar, and voids that exist only in a door or gear state; and, with the rooms, kit pieces
//! (Mesh parts in a room's group) that no Room part lights. Also the void-shape helpers the void-shape survey uses, and the room-void
//! coverage sampler (≤ 200 points per void) the pathing diagnostics use. None of these is a game check: every problem is source 'designer',
//! shownByGame false and never blocks finalize. Units are feet; z is up.
//!
//! Each of the six diagnostics is kept (kept.rs) until a part of a kind it reads changes.

use crate::checks::geometry_checks::number_setting;
use crate::checks::kept::{changed, Kept, Subject, ALWAYS, WHOLE};
use crate::checks::problem::{designer, Problem, Severity, Weight};
use crate::checks::report::text;
use crate::companion::DesignState;
use crate::format::design::Design;
use crate::format::errors::{guarded, SohError};
use crate::format::part_types::*;
use crate::format::parts::{part_type_name, Part, PartBody, PartId, StateId, BIT_OMIT};
use crate::geometry::movement::{floor_trace, floor_trace_holds, hull_box, max_move_ft, FloorTrace};
use crate::geometry::obstruction::is_solid;
use crate::geometry::paths::{path_graph, path_segment_ends};
use crate::geometry::rasterise::{lift_stop_meshes, state_faces};
use crate::geometry::state::{flight_state, landed_state};
use crate::format::units::FEET_PER_METER;
use crate::geometry::voids::{is_inside_stored_faces, is_inside_void, non_planar_faces, open_edges, tie_of, void_containing};
use crate::geometry::walls::{
    boxes_meet, corners_past_mesh_walls, encloses_volume, in_box, inside_shell, match_room, mesh_wall_distance, mesh_walls as walls_of_meshes, near_shell, point_tri_distance, shell_from, MeshWalls,
    Shell,
};
use crate::js::jsnum::{js_max, js_min, js_round, to_fixed};
use crate::js::map::{JsMap, JsSet};
use crate::mesh::Mesh;
use crate::model::bodies::lift_stop_names;
use crate::model::index::Kind;
use crate::model::state_parts::{decode_state_meshes, LIFT_ROOM_VOID};
use crate::planned::Makers;
use crate::rev::Rev;
use crate::vec3::{add, add_scaled, box_of, cross, dot, length, lerp, scale, sub, Bounds, Segment, Vec2, Vec3};
use std::cell::LazyCell;
use std::collections::HashSet;
use std::sync::{Arc, OnceLock};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Every id this file emits.
pub const COLLISION_DIAGNOSTIC_IDS: &[&str] = &["void-past-wall", "void-without-room", "void-gap", "void-not-closed", "void-not-planar", "void-state-only", "kit-unlit", "barrier-past-hull"];

/// How far a room void's vertex may sit outside its room before it counts as past the wall (spec §5.5b).
pub const PAST_WALL_TOLERANCE_FT: f64 = 0.25;
/// A doorway void (one tied to a door) passes through the wall at its door by design: its vertices within this far of the door's closed
/// mesh, and no more than this plus the tolerance outside the room, are not past the wall. The game's obstruction margin is the same 2 ft
/// (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:46).
const DOORWAY_ALLOWANCE_FT: f64 = 2.0;
/// Walk paths are sampled at most this far apart (spec §5.5b).
const PATH_STEP_FT: f64 = 1.0;
/// Doorways are sampled this far apart, this far each side of the door's middle, along the door's normal.
const DOOR_STEP_FT: f64 = 0.25;
const DOOR_REACH_FT: f64 = 6.0;
/// Hip height above the floor, where doorways and room coverage are sampled (spec §5.5b).
const HIP_FT: f64 = 3.0;
/// Coverage sampling: a 2 ft grid, at most 200 points per void, the spacing widened when needed (spec §5.5b).
pub const SAMPLE_CAP: usize = 200;
const SAMPLE_SPACING_FT: f64 = 2.0;
/// At most this many points per problem, spread evenly, so a broken void doesn't flood the app.
pub(crate) const MAX_POINTS: usize = 24;
/// A room void this far past its wall or more lets people into the gap behind it; one less far lets them see through the wall, as a person is
/// a point for the game. Half a meter, the inset the wiki asks for (a choice).
const INTO_THE_GAP_FT: f64 = 0.5 * FEET_PER_METER;
/// A face bent less than this moves the edge of a void by less than anyone would notice (a choice). The game's own test refuses a bend of a
/// hundred-thousandth of a foot.
const BENT_FT: f64 = 0.1;

/// What a room void `ft` past its wall does.
fn past_weight(ft: f64) -> Weight {
    if ft >= INTO_THE_GAP_FT { Weight::Breaks } else { Weight::Shows }
}

/// Whether the room-based diagnostics look for walls in Mesh parts (geometry/walls.ts meshWalls) for room voids with no Room part. Always on:
/// the original's tests turn it off.
pub fn mesh_walls() -> &'static MESHWALLSItem {
    &MESHWALLSItem { enabled: true }
}

/// Mesh groups the game lights like the hull on purpose: d_GroupHull, d_GroupPost, d_GroupSection (OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.cpp:38-40, 9496-9505).
pub fn hull_lit_groups() -> &'static JsSet<String> {
    static GROUPS: OnceLock<JsSet<String>> = OnceLock::new();
    GROUPS.get_or_init(|| ["Hull", "Post", "Section"].map(String::from).into_iter().collect())
}

#[derive(Clone)]
pub struct DoorInfo {
    pub part: Arc<Part>,
    /// The box of the door's closed mesh (its slab in the wall).
    pub box_: Bounds,
    /// The door's opening: the middle of its closed mesh at hip height, and that mesh's normal.
    pub opening: Option<DoorInfoOpening>,
}

#[derive(Clone)]
pub struct DoorInfoOpening {
    pub middle: Vec3,
    pub normal: Vec3,
}

#[derive(Clone)]
pub struct VoidShape {
    /// Open edges after T-junction pairing (see shellGaps).
    pub gaps: Vec<Segment>,
    /// The numbers of the faces that aren't planar (CheckFacesPlanar).
    pub non_planar: Vec<u32>,
}

#[derive(Clone)]
pub struct MESHWALLSItem {
    pub enabled: bool,
}

#[derive(Clone)]
pub struct VoidPastWallResult {
    pub room: Option<Arc<Part>>,
    pub walls: Vec<Arc<Part>>,
    pub corners: Vec<VoidPastWallResultCorner>,
}

#[derive(Clone)]
pub struct VoidPastWallResultCorner {
    pub p: Vec3,
    pub dist: f64,
}

#[derive(Clone)]
pub struct RoomVoidRoomsResult {
    pub void_part: Arc<Part>,
    pub room: Arc<Part>,
}

/// Per walk path, the stretches void-gap reported on it, as [from, to] fractions of the way from its first end to its second: each run of
/// samples in no void, out to the in-void samples either side. path-through-solid stands down on these (one flaw, one warning; Task 9 ruling).
pub type GapRanges = JsMap<PartId, Vec<Vec2>>;

#[derive(Clone)]
pub struct RoomVoidSamples {
    /// The grid spacing used, in feet: 2, or wider when 2 would give more than SAMPLE_CAP points.
    pub spacing: f64,
    /// Points at hip height (3 ft above the floor under them), inside the void, at most SAMPLE_CAP.
    pub points: Vec<Vec3>,
}

// ------------------------------------------------------------------ small helpers

fn distance_to_tris(p: &Vec3, tris: &[[Vec3; 3]]) -> f64 {
    let mut best = f64::INFINITY;
    for [a, b, c] in tris {
        let d = point_tri_distance(p, a, b, c);
        if d < best {
            best = d;
        }
    }
    best
}

pub(crate) fn f1(x: f64) -> String {
    to_fixed(js_round(x * 10.0) / 10.0 + 0.0, 1)
}

pub(crate) fn f2(x: f64) -> String {
    to_fixed(js_round(x * 100.0) / 100.0 + 0.0, 2)
}

/// A point in text, to a tenth of a foot.
pub(crate) fn at(p: &Vec3) -> String {
    format!("({}, {}, {})", f1(p[0]), f1(p[1]), f1(p[2]))
}

/// At most `n` of `points`, spread evenly.
pub(crate) fn spread(points: &[Vec3], n: usize) -> Vec<Vec3> {
    if points.len() <= n {
        return points.to_vec();
    }
    (0..n).map(|i| points[i * points.len() / n]).collect()
}

/// "s" but for one.
pub(crate) fn s_of(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// A problem of these diagnostics: Drydock's own, with points.
pub(crate) fn told(id: &str, severity: Severity, title: String, detail: String, fix: impl Into<String>, parts: &[PartId], points: Vec<Vec3>) -> Problem {
    Problem { points: Some(points), ..designer(id, severity, title, detail, fix.into(), parts) }
}

/// Each number once, in the order given.
pub(crate) fn once_each(ids: impl IntoIterator<Item = PartId>) -> Vec<PartId> {
    ids.into_iter().collect::<JsSet<_>>().iter().copied().collect()
}

/// The part's group, empty when it has none.
fn group_of(p: &Part) -> &[u16] {
    p.header.group.as_deref().unwrap_or_default()
}

/// The live parts of these types, in part order.
pub(crate) fn live_of<'a>(d: &'a Design, types: &[u8]) -> Vec<&'a Arc<Part>> {
    let index = d.parts.index();
    let mut places: Vec<u32> = types.iter().flat_map(|t| index.of_type(*t).iter().copied()).collect();
    if types.len() > 1 {
        places.sort_unstable();
    }
    places.into_iter().filter_map(|i| d.parts.get(i as usize)).collect()
}

// ------------------------------------------------------------------ parts

fn kind_label(ty: u8) -> Option<&'static str> {
    match ty {
        ENVIRONMENT_VOID => Some("Environment void"),
        HULL_VOID => Some("Hull void"),
        ROOM_VOID => Some("Room void"),
        _ => None,
    }
}

/// "Room void 20" or 'Room void 20 ("Bridge")'.
pub fn label(p: &Part, lower: bool) -> String {
    let kind = kind_label(p.ty).unwrap_or(match p.ty {
        ROOM => "Room",
        DOOR => "Door",
        LIFT => "Lift",
        _ => "Part",
    });
    let kind = if lower { kind.to_ascii_lowercase() } else { kind.to_owned() };
    match text(p.header.group.as_ref()).filter(|g| !g.is_empty()) {
        Some(g) => format!("{kind} {} (\"{g}\")", p.id),
        None => format!("{kind} {}", p.id),
    }
}

/// A part's faces with its tie.
struct Shape {
    shell: Shell,
    /// The part and state the part is tied to (assoc_part, assoc_state); 0 when none.
    assoc_part: PartId,
    assoc_state: StateId,
    /// For a lift's room void: the name of the stop this copy of it is at.
    stop: Option<String>,
}

impl Shape {
    fn part(&self) -> &Arc<Part> {
        &self.shell.part
    }

    fn id(&self) -> PartId {
        self.shell.part.id
    }

    /// A void's name in text: its label, or for a lift's room void 'Lift 631's room void at stop "Flight Deck"'.
    fn name(&self) -> String {
        match &self.stop {
            None => label(self.part(), false),
            Some(s) => format!("Lift {}'s room void at stop \"{s}\"", self.id()),
        }
    }
}

fn shape_from(p: &Arc<Part>, faces: &Arc<Mesh>, stop: Option<String>) -> Option<Arc<Shape>> {
    let set = |name| number_setting(p, name).unwrap_or(0.0);
    let shell = shell_from(p, faces)?;
    Some(Arc::new(Shape { shell, assoc_part: PartId(set("assoc_part") as u16), assoc_state: StateId(set("assoc_state") as u8), stop }))
}

/// A list part's faces, triangles, box, vertices and tie; None when it has no triangles. Kept by the part.
fn shape_of(p: &Arc<Part>) -> Result<Option<Arc<Shape>>, SohError> {
    static KEPT: Kept<Option<Arc<Shape>>> = Kept::new(2048);
    let PartBody::List { mesh, .. } = &p.body else { return Ok(None) };
    KEPT.get_or(p.rev, ALWAYS, || Ok(shape_from(p, mesh, None)))
}

/// A lift's room void at each of its stops (AuScLift::IsInsideVoid, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:13493-13516);
/// none for other parts.
fn lift_shapes(p: &Arc<Part>) -> Result<Arc<[Arc<Shape>]>, SohError> {
    static KEPT: Kept<Arc<[Arc<Shape>]>> = Kept::new(256);
    KEPT.get_or(p.rev, ALWAYS, || {
        let made = || {
            if p.ty != LIFT || !matches!(p.body, PartBody::State(_)) || state_faces(p, LIFT_ROOM_VOID)?.is_none() {
                return Ok([].into());
            }
            let names: Vec<_> = lift_stop_names(p).collect();
            let name = |i: usize| names.get(i).and_then(|n| text(Some(*n))).unwrap_or_else(|| (i + 1).to_string());
            let at_stops = lift_stop_meshes(p, Some(LIFT_ROOM_VOID))?;
            Ok(at_stops.iter().enumerate().filter_map(|(index, m)| shape_from(p, m, Some(name(index)))).collect())
        };
        guarded(made, [].into())
    })
}

/// Where a door is, from its Closed state's mesh; None for another part, and for a door with none.
pub fn door_of(p: &Arc<Part>) -> Result<Option<DoorInfo>, SohError> {
    static KEPT: Kept<Option<DoorInfo>> = Kept::new(2048);
    if p.ty != DOOR {
        return Ok(None);
    }
    KEPT.get_or(p.rev, ALWAYS, || guarded(|| read_door(p), None))
}

fn read_door(p: &Arc<Part>) -> Result<Option<DoorInfo>, SohError> {
    let Some(body) = decode_state_meshes(p)? else { return Ok(None) };
    let Some(closed) = state_faces(p, StateId(0))?.or_else(|| body.meshes.first().map(|m| m.mesh.clone())) else { return Ok(None) };
    let pos = closed.shape.pos.view();
    let Some(cb) = box_of(pos.iter()) else { return Ok(None) };
    // The normal of the closed mesh's largest triangle: a door is a slab, whose two big sides face either way. A door that isn't a slab (a
    // curved or folded door) gets a poorer line.
    let mut best = 0.0;
    let mut normal: Vec3 = [0.0, 0.0, 1.0];
    for [a, b, c] in pos.tris() {
        let n = cross(&sub(b, a), &sub(c, a));
        let area = length(&n);
        if area > best {
            best = area;
            normal = scale(&n, 1.0 / area);
        }
    }
    let mut middle: Vec3 = std::array::from_fn(|k| (cb.min[k] + cb.max[k]) / 2.0);
    // A wall door is sampled at hip height (or half way up a short door); a hatch at its middle.
    if normal[2].abs() < 0.7 {
        middle[2] = cb.min[2] + js_min(HIP_FT, (cb.max[2] - cb.min[2]) / 2.0);
    }
    Ok(Some(DoorInfo { part: p.clone(), box_: cb, opening: (best > 0.0).then_some(DoorInfoOpening { middle, normal }) }))
}

// ------------------------------------------------------------------ closed shells (with T-junctions)

/// The open edges of a shell once T-junctions are paired (geometry/voids.ts openEdges).
pub fn shell_gaps(faces: &Arc<Mesh>) -> Vec<Segment> {
    open_edges(faces)
}

/// A void part's shell defects: open edges (T-junctions paired) and bent faces. For a lift, its RoomVoid state mesh where it is stored.
pub fn void_shape(p: &Arc<Part>) -> Result<Arc<VoidShape>, SohError> {
    let faces = match &p.body {
        PartBody::List { mesh, .. } => Some(mesh.clone()),
        PartBody::State(_) if p.ty == LIFT => guarded(|| state_faces(p, LIFT_ROOM_VOID), None)?,
        _ => None,
    };
    faces.map_or_else(|| Ok(Arc::new(VoidShape { gaps: vec![], non_planar: vec![] })), |m| shape_of_faces(&m))
}

/// Kept by the faces' shape, so a repaint keeps it.
fn shape_of_faces(faces: &Arc<Mesh>) -> Result<Arc<VoidShape>, SohError> {
    static KEPT: Kept<Arc<VoidShape>> = Kept::new(2048);
    KEPT.get_or(faces.shape.rev, ALWAYS, || Ok(Arc::new(VoidShape { gaps: shell_gaps(faces), non_planar: non_planar_faces(faces) })))
}

// ------------------------------------------------------------------ the design's parts

struct Scene {
    /// Voids (40, 71, 72) that aren't omitted and have triangles, in part order.
    voids: Vec<Arc<Shape>>,
    /// Each lift's room void at each of its stops, lifts in part order.
    lift_voids: Vec<Arc<Shape>>,
    /// Room parts that enclose some volume (geometry/walls.ts enclosesVolume).
    rooms: Vec<Arc<Shape>>,
    doors: Vec<DoorInfo>,
    has_gear: bool,
}

/// Every kind but the ones a scene is made of.
const NOT_IN_SCENE: [Kind; 11] =
    [Kind::Hull, Kind::Window, Kind::Barrier, Kind::Zone, Kind::Mesh, Kind::Path, Kind::Station, Kind::Crew, Kind::Turret, Kind::Light, Kind::Other];

fn scene_of(d: &Arc<Design>) -> Result<Arc<Scene>, SohError> {
    static KEPT: Kept<Arc<Scene>> = Kept::new(4);
    KEPT.get_or(WHOLE, changed(d, &NOT_IN_SCENE), || {
        let shapes = |types: &[u8]| live_of(d, types).into_iter().filter_map(|p| shape_of(p).transpose()).collect::<Result<Vec<_>, _>>();
        let mut lift_voids = vec![];
        for p in live_of(d, &[LIFT]) {
            lift_voids.extend(lift_shapes(p)?.iter().cloned());
        }
        let mut rooms = shapes(&[ROOM])?;
        rooms.retain(|r| encloses_volume(&r.shell));
        Ok(Arc::new(Scene {
            voids: shapes(&[ENVIRONMENT_VOID, HULL_VOID, ROOM_VOID])?,
            lift_voids,
            rooms,
            doors: live_of(d, &[DOOR]).into_iter().filter_map(|p| door_of(p).transpose()).collect::<Result<_, _>>()?,
            has_gear: !d.parts.index().of_type(LANDING_GEAR).is_empty(),
        }))
    })
}

/// The states the walking checks run in: flight, and landed when the design has landing gear (spec §5.5b).
pub(crate) fn states_of(has_gear: bool) -> &'static [(fn() -> &'static DesignState, &'static str)] {
    const STATES: [(fn() -> &'static DesignState, &str); 2] = [(flight_state, "in flight"), (landed_state, "landed")];
    if has_gear { &STATES } else { &STATES[..1] }
}

// ------------------------------------------------------------------ problems

/// What a room void's corners are looked up in: the scene's voids and rooms that reach near it.
struct Near<'a> {
    voids: Vec<&'a Arc<Shape>>,
    rooms: Vec<&'a Arc<Shape>>,
}

/// More than any distance a corner's lookups look past a box.
const NEAR_FT: f64 = 1.0;

impl<'a> Near<'a> {
    fn of(sc: &'a Scene, v: &Arc<Shape>) -> Near<'a> {
        let meets = |o: &&Arc<Shape>| boxes_meet(o.shell.box_, v.shell.box_, Some(NEAR_FT));
        Near { voids: sc.voids.iter().chain(&sc.lift_voids).filter(meets).filter(|o| !Arc::ptr_eq(o, v)).collect(), rooms: sc.rooms.iter().filter(meets).collect() }
    }

    /// Whether `p` is inside another void (a lift's room void at any stop included), or within the tolerance of one.
    fn in_void(&self, p: &Vec3) -> bool {
        self.voids.iter().any(|o| {
            in_box(o.shell.box_, p, Some(PAST_WALL_TOLERANCE_FT)) && (is_inside_stored_faces(&o.shell.faces, p) || near_shell(&o.shell, p, PAST_WALL_TOLERANCE_FT))
        })
    }

    /// Whether `p` is inside a Room part other than `room`: then it reaches into a neighboring room, not the hull gap.
    fn in_room(&self, p: &Vec3, room: Option<&Arc<Shape>>) -> bool {
        self.rooms.iter().any(|r| !room.is_some_and(|o| Arc::ptr_eq(o, r)) && inside_shell(&r.shell, p, None))
    }
}

/// The room a room void belongs to (geometry/walls.ts matchRoom: the smallest enclosing Room part), with its winding number.
fn room_of<'a>(sc: &'a Scene, v: &Shape) -> Option<(&'a Arc<Shape>, f64)> {
    let rooms: Vec<&Shell> = sc.rooms.iter().map(|r| &r.shell).collect();
    match_room(&rooms, &v.shell.centroid).map(|(i, w)| (&sc.rooms[i], w))
}

/// The door a void is tied to, when it is tied to one.
fn tied_door(d: &Design, v: &Shape) -> Result<Option<DoorInfo>, SohError> {
    match d.parts.held(v.assoc_part).filter(|p| v.assoc_part != PartId(0) && p.header.bits & BIT_OMIT == 0) {
        Some(p) => door_of(p),
        None => Ok(None),
    }
}

/// A doorway void passing through its own door: near the door's slab, and not much more than the allowance out.
fn through_its_door(door: Option<&DoorInfo>, p: &Vec3, dist: f64) -> bool {
    door.is_some_and(|door| in_box(door.box_, p, Some(DOORWAY_ALLOWANCE_FT)) && dist <= DOORWAY_ALLOWANCE_FT + PAST_WALL_TOLERANCE_FT)
}

/// The corners of room void `v` past the walls of its room `room` (winding number `w` about its centroid), with how far.
fn corners_past(d: &Design, sc: &Scene, v: &Arc<Shape>, room: &Arc<Shape>, w: f64) -> Result<Vec<VoidPastWallResultCorner>, SohError> {
    let door = tied_door(d, v)?;
    // Made for the first corner that asks: it goes through every void and room of the design, and few voids have one.
    let near = LazyCell::new(|| Near::of(sc, v));
    // Outside when the winding number there is under half the centroid's, at most one half: for a closed room that is the usual one half, and
    // a room that is open around the void is measured against how enclosed its middle is.
    let threshold = js_min(0.5, w / 2.0);
    let mut found = vec![];
    for p in &v.shell.vertices {
        if inside_shell(&room.shell, p, Some(threshold)) {
            continue;
        }
        let dist = distance_to_tris(p, &room.shell.tris);
        // The last two: it reaches into another void, or a neighboring room, not into the hull gap.
        if dist <= PAST_WALL_TOLERANCE_FT || through_its_door(door.as_ref(), p, dist) || near.in_void(p) || near.in_room(p, Some(room)) {
            continue;
        }
        found.push(VoidPastWallResultCorner { p: *p, dist });
    }
    Ok(found)
}

/// The Mesh walls of a room void with no Room part (None for a lift's stop, or when it has none).
fn walls_of(d: &Arc<Design>, v: &Shape) -> Option<MeshWalls> {
    (mesh_walls().enabled && v.stop.is_none() && v.part().ty == ROOM_VOID).then(|| walls_of_meshes(d, &v.shell)).flatten()
}

/// A wall part in text: "Mesh wall 435", "Hull wall 3".
fn wall_name(p: &Part) -> String {
    format!("{} wall {}", part_type_name(p.ty), p.id)
}

struct PastWall {
    p: Vec3,
    dist: f64,
    wall: Arc<Part>,
}

/// The corners of room void `v` past its Mesh walls `m` (geometry/walls.ts cornersPastMeshWalls), with how far past the wall each passes
/// through (its distance from that wall's faces) and the wall. The same exceptions as corners_past: within the tolerance, a doorway void at
/// its own door, and a corner in another void or in a Room part. The hull is no wall here: a corner reaching the hull gap is past the Mesh
/// wall it went through, however near the hull is.
fn corners_past_walls(d: &Design, sc: &Scene, v: &Arc<Shape>, m: &MeshWalls) -> Result<Vec<PastWall>, SohError> {
    let door = tied_door(d, v)?;
    // Made for the first corner that asks: it goes through every void and room of the design, and few voids have one.
    let near = LazyCell::new(|| Near::of(sc, v));
    let mut found = vec![];
    for x in corners_past_mesh_walls(m) {
        let dist = mesh_wall_distance(m, &x.p, &x.wall);
        if dist <= PAST_WALL_TOLERANCE_FT || through_its_door(door.as_ref(), &x.p, dist) || near.in_void(&x.p) || near.in_room(&x.p, None) {
            continue;
        }
        found.push(PastWall { p: x.p, dist, wall: x.wall });
    }
    Ok(found)
}

/// The corners of room void `void_id` that void-past-wall finds past its walls (each with how far), and the walls: its Room part, or its Mesh
/// walls (geometry/walls.ts meshWalls) when it has none. What the shrink-void-inside-room repair pulls back. None when the part is no room
/// void of `d` (live, with triangles) or has no walls.
pub fn void_past_wall(d: &Arc<Design>, void_id: PartId) -> Result<Option<VoidPastWallResult>, SohError> {
    let sc = scene_of(d)?;
    let Some(v) = sc.voids.iter().find(|m| m.id() == void_id && m.part().ty == ROOM_VOID) else { return Ok(None) };
    if let Some((room, w)) = room_of(&sc, v) {
        return Ok(Some(VoidPastWallResult { room: Some(room.part().clone()), walls: vec![room.part().clone()], corners: corners_past(d, &sc, v, room, w)? }));
    }
    let Some(m) = walls_of(d, v) else { return Ok(None) };
    let corners = corners_past_walls(d, &sc, v, &m)?.into_iter().map(|x| VoidPastWallResultCorner { p: x.p, dist: x.dist }).collect();
    Ok(Some(VoidPastWallResult { room: None, walls: m.skins.iter().map(|k| k.part.clone()).collect(), corners }))
}

/// "Mesh wall 1, Mesh wall 2 and Window wall 3".
fn walls_named(ps: &[Arc<Part>]) -> String {
    let names: Vec<String> = ps.iter().map(|p| wall_name(p)).collect();
    match names.split_last() {
        Some((last, rest)) if rest.len() > 1 => format!("{} and {last}", rest.join(", ")),
        _ => names.join(" and "),
    }
}

/// " (and 2 more corners)", for the ones beside the worst.
fn more_corners(found: usize) -> String {
    match found - 1 {
        0 => String::new(),
        k => format!(" (and {k} more corner{})", s_of(k)),
    }
}

/// void-past-wall for room void `v`, which has Mesh walls `m`, when a corner is past them.
fn past_mesh_walls(d: &Design, sc: &Scene, v: &Arc<Shape>, m: &MeshWalls, out: &mut Vec<Problem>) -> Result<(), SohError> {
    let mut found = corners_past_walls(d, sc, v, m)?;
    found.sort_by(|x, y| y.dist.total_cmp(&x.dist));
    let Some(worst) = found.first() else { return Ok(()) };
    let mut crossed: Vec<Arc<Part>> = vec![];
    for x in &found {
        if !crossed.iter().any(|p| Arc::ptr_eq(p, &x.wall)) {
            crossed.push(x.wall.clone());
        }
    }
    let (far, place, wall) = (f1(worst.dist), at(&worst.p), wall_name(&worst.wall));
    let past = if crossed.len() == 1 { wall.clone() } else { format!("the walls ({})", walls_named(&crossed)) };
    let parts: Vec<PartId> = [v.id()].into_iter().chain(crossed.iter().map(|p| p.id)).collect();
    out.push(told(
        "void-past-wall",
        Severity::Warning,
        format!("Room void {} pokes {far} ft through {wall} at {place}.", v.id()),
        format!(
            "{} has no Room part: its walls are {}. Its corner at {place}{} is {far} ft past {past}. Walls have no collision of their own: a void \
             is where players can walk, so players can walk into the hull gap there.",
            v.name(),
            walls_named(&m.parts),
            more_corners(found.len())
        ),
        "Shrink the void so it sits about 1.6 ft (0.5 m) inside the walls. The game tests a person as a point, so that gap keeps their body out of the wall.",
        &parts,
        spread(&found.iter().map(|x| x.p).collect::<Vec<_>>(), MAX_POINTS),
    ).weighing(past_weight(worst.dist)).by(worst.dist));
    Ok(())
}

/// Each live room void of `d` with triangles that is in a room, with the Room part it belongs to, as void-past-wall matches them (room_of: the
/// smallest enclosing room), in part order. Lifts' room voids are not included.
pub fn room_void_rooms(d: &Arc<Design>) -> Result<Vec<RoomVoidRoomsResult>, SohError> {
    let sc = scene_of(d)?;
    let voids = sc.voids.iter().filter(|v| v.part().ty == ROOM_VOID);
    Ok(voids.filter_map(|v| Some(RoomVoidRoomsResult { void_part: v.part().clone(), room: room_of(&sc, v)?.0.part().clone() })).collect())
}

/// Groups whose live Room parts all enclose no volume: rooms built with `walls: 'none'`, whose one Room part is a small hidden triangle, there
/// only to carry the light, and whose look comes from kit Mesh parts. The game ties a room void to its Room part by group name alone (the light
/// seeding, OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:13663-13672; AuScParts::RoomLight, OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.cpp:6072-6081), so a room void in such a group has its Room part. There are no room walls to check it against;
/// Mesh walls round it are still checked (walls_of).
fn kit_room_groups<'a>(d: &'a Design, sc: &Scene) -> HashSet<&'a [u16]> {
    let walled: HashSet<&[u16]> = sc.rooms.iter().map(|r| group_of(r.part())).collect();
    live_of(d, &[ROOM]).into_iter().map(|p| group_of(p)).filter(|g| !g.is_empty() && !walled.contains(g)).collect()
}

fn past_wall(d: &Arc<Design>, sc: &Scene, out: &mut Vec<Problem>) -> Result<(), SohError> {
    let room_voids: Vec<&Arc<Shape>> = sc.voids.iter().filter(|v| v.part().ty == ROOM_VOID).chain(&sc.lift_voids).collect();
    let kit_groups = kit_room_groups(d, sc);
    // A room void of a kit room (not a lift's): its Room part is the light triangle, which no void can be inside.
    let in_kit_room = |v: &Shape| v.stop.is_none() && kit_groups.contains(group_of(v.part()));
    if sc.rooms.is_empty() {
        let walled: Vec<Option<MeshWalls>> = room_voids.iter().map(|v| walls_of(d, v)).collect();
        let rest: Vec<&Arc<Shape>> = room_voids.iter().zip(&walled).filter(|(v, m)| m.is_none() && !in_kit_room(v)).map(|(v, _)| *v).collect();
        if !rest.is_empty() {
            let n = rest.len();
            let (s, one) = (s_of(n), n == 1);
            let it = if one { "it" } else { "they" };
            let title = if !d.parts.index().of_type(ROOM).is_empty() {
                format!("{n} room void{s} {} inside a Room part or Mesh walls, so {it} can't be checked against walls.", if one { "isn't" } else { "aren't" })
            } else if n == room_voids.len() {
                format!("This design has no Room parts, so its {n} room void{s} can't be checked against walls.")
            } else {
                format!(
                    "This design has no Room parts, and {n} of its room voids {} no Mesh walls around {} either, so {it} can't be checked against walls.",
                    if one { "has" } else { "have" },
                    if one { "it" } else { "them" }
                )
            };
            out.push(told(
                "void-without-room",
                Severity::Note,
                title,
                "Room parts are the visible walls, floor and ceiling of a room. Without them this tool cannot tell whether a room void stays inside \
                 the room, which is how players end up walking into the gap between the interior and the hull."
                    .into(),
                "Add a Room part for each room, with its room voids inside it, about 1.6 ft (0.5 m) in from its walls.",
                &once_each(rest.iter().map(|v| v.id())),
                spread(&rest.iter().map(|v| v.shell.centroid).collect::<Vec<_>>(), MAX_POINTS),
            ));
        }
        for (v, m) in room_voids.iter().zip(&walled) {
            if let Some(m) = m {
                past_mesh_walls(d, sc, v, m, out)?;
            }
        }
        return Ok(());
    }
    // A lift's stops in no room make one note per lift, not one per stop.
    let mut roomless: JsMap<Rev, Vec<&Arc<Shape>>> = JsMap::new();
    for v in room_voids {
        let Some((room, w)) = room_of(sc, v) else {
            if v.stop.is_some() {
                roomless.get_or_set(v.part().rev, Vec::new).push(v);
            } else if let Some(walls) = walls_of(d, v) {
                past_mesh_walls(d, sc, v, &walls, out)?;
            } else if !in_kit_room(v) {
                out.push(told(
                    "void-without-room",
                    Severity::Note,
                    format!("{} isn't inside any Room part.", v.name()),
                    format!(
                        "Its middle {} is inside no Room part, so this tool can't check it against any room's walls. A room void outside every room \
                         may have been moved or left behind, and players can walk wherever it reaches, walls or not. Airlock and doorway voids \
                         between rooms are often like this on purpose.",
                        at(&v.shell.centroid)
                    ),
                    "If the void belongs to a room, move it inside that room, about 1.6 ft (0.5 m) in from the walls. If it is a doorway or airlock \
                     void that is meant to sit between rooms, you can leave it.",
                    &[v.id()],
                    vec![v.shell.centroid],
                ));
            }
            continue;
        };
        let mut found = corners_past(d, sc, v, room, w)?;
        found.sort_by(|x, y| y.dist.total_cmp(&x.dist));
        let Some(worst) = found.first() else { continue };
        let (far, place) = (f1(worst.dist), at(&worst.p));
        let name = if v.stop.is_some() { v.name() } else { format!("Room void {}", v.id()) };
        out.push(told(
            "void-past-wall",
            Severity::Warning,
            format!("{name} pokes {far} ft through the wall of room {} at {place}.", room.id()),
            format!(
                "{} belongs to {}, but its corner at {place}{} is {far} ft outside the room's walls. Room walls have no collision of their own: a \
                 void is where players can walk, so players can walk into the hull gap there.",
                v.name(),
                label(room.part(), true),
                more_corners(found.len())
            ),
            "Shrink the void so it sits about 1.6 ft (0.5 m) inside the room's walls. The game tests a person as a point, so that gap keeps their body out of the wall.",
            &[v.id(), room.id()],
            spread(&found.iter().map(|x| x.p).collect::<Vec<_>>(), MAX_POINTS),
        ).weighing(past_weight(worst.dist)).by(worst.dist));
    }
    for stops in roomless.values() {
        let lift = stops[0].part();
        let names = stops.iter().filter_map(|v| v.stop.as_ref()).map(|s| format!("\"{s}\"")).collect::<Vec<_>>().join(", ");
        let s = s_of(stops.len());
        let all = stops.len() == lift_shapes(lift)?.len();
        let which = if all { "any of its stops".to_owned() } else { format!("stop{s} {names}") };
        out.push(told(
            "void-without-room",
            Severity::Note,
            format!("Lift {}'s room void is inside no Room part at {which}.", lift.id),
            format!(
                "At stop{s} {names} the middle of lift {}'s room void is inside no Room part, so this tool can't check it against any room's walls \
                 there. A lift shaft often has no Room part of its own.",
                lift.id
            ),
            "If the lift opens into a room at that stop, check that the lift's room void sits inside the room, about 1.6 ft (0.5 m) in from its \
             walls. Otherwise you can leave it.",
            &[lift.id],
            spread(&stops.iter().map(|v| v.shell.centroid).collect::<Vec<_>>(), MAX_POINTS),
        ));
    }
    Ok(())
}

// ------------------------------------------------------------------ kit pieces no room lights

/// kit-unlit: Mesh parts in a room's group (a group some live room void has) with no live Room part in that group. The game draws a group's Mesh
/// parts with the room's light only through a Room part of that group (DaSc's VAO build, OpenShoresMain@5972fc2
/// src/lib/atom/entities/vehicles/dasc.cpp:3347-3361). Every Mesh part also goes in the hull's buffer (OpenShoresMain@5972fc2
/// src/lib/atom/entities/vehicles/dasc.cpp:3402-3407, no group test), drawn (17701) after the outside light is restored (17651, 17676, 17694).
/// With a Room part the room-lit copy is drawn first and wins the GL_LESS depth test (OpenShoresMain@5972fc2
/// src/lib/atom/entities/vehicles/dasc.cpp:17762); without one only the hull copy is left, so they ignore the room's light switch. A Mesh part is
/// never tied to another part (AuScMesh keeps AuScPart's AssociatedPartId of 0, OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.h:1478-1481, 3708-3736), so every live one is drawn. Left out: the hull-lit groups above, and groups that name
/// no room (exterior details lit like the hull on purpose; a choice: requiring the room void keeps the note to interiors). One note per group, in
/// group order of the first Mesh part.
fn kit_unlit(d: &Arc<Design>, out: &mut Vec<Problem>) -> Result<(), SohError> {
    let groups = |ty| live_of(d, &[ty]).into_iter().map(|p| group_of(p)).collect::<HashSet<&[u16]>>();
    let (room_groups, lit) = (groups(ROOM_VOID), groups(ROOM));
    let mut by_group: JsMap<&[u16], Vec<&Arc<Part>>> = JsMap::new();
    for p in live_of(d, &[MESH]) {
        let g = group_of(p);
        if !g.is_empty() && room_groups.contains(g) && !lit.contains(g) && !hull_lit_groups().has(&String::from_utf16_lossy(g)) {
            by_group.get_or_set(g, Vec::new).push(p);
        }
    }
    for (g, meshes) in by_group.iter() {
        let (g, n) = (String::from_utf16_lossy(g), meshes.len());
        let pick = |one: &'static str, many: &'static str| if n == 1 { one } else { many };
        let (what, these) = if n == 1 {
            (format!("Mesh part {}", meshes[0].id), "this Mesh part".to_owned())
        } else {
            (format!("{n} Mesh parts"), format!("these {n} Mesh parts"))
        };
        let mut points = vec![];
        for p in meshes {
            points.extend(shape_of(p)?.map(|m| m.shell.centroid));
        }
        out.push(told(
            "kit-unlit",
            Severity::Note,
            format!("{what} in \"{g}\" won't be lit by the room's lights."),
            format!(
                "There's no Room part in group \"{g}\", so the game draws {these} with the hull, in the light outside the ship. {} follow the room's \
                 light switch: {} the same whether the room is Bright, Dim or Dark.",
                pick("It doesn't", "They don't"),
                pick("it looks", "they look")
            ),
            format!(
                "If {} should follow the room's light, add a Room part with the group name \"{g}\". It can be a small one hidden under the floor; the \
                 light comes from its settings, not its size.",
                pick("it", "they")
            ),
            &meshes.iter().map(|p| p.id).collect::<Vec<_>>(),
            spread(&points, MAX_POINTS),
        ));
    }
    Ok(())
}

/// How far past the box a barrier must reach to be noted: a choice, so a barrier drawn flush with the box's edge is left out.
const PAST_HULL_TOLERANCE_FT: f64 = 0.01;

/// barrier-past-hull: barriers reaching past the hull's box. AuScParts::IsPathBlocked tests a step against barriers, and against everything else,
/// only inside the Hull parts' extents (landing gear in its state included) grown by d_ObstructMargin, 2 ft (OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.cpp:46, 4833-4842, 4890-4895; with the gear's states, 4963-5023; geometry/movement.ts hullBox). The part of a
/// barrier past that box, in every state the walking checks run in, only stops steps that cross into the box (they're tested along their whole
/// length); the box taken is the one holding each state's box. Left out: a barrier's reach below the box (a choice, see below), and designs with
/// no Hull part (a kit library, say), whose box is the origin's. One note per barrier, in part order.
fn barrier_past_hull(d: &Arc<Design>, sc: &Scene, out: &mut Vec<Problem>) -> Result<(), SohError> {
    if !live_of(d, &[HULL]).iter().any(|p| matches!(&p.body, PartBody::List { mesh, .. } if mesh.faces() > 0)) {
        return Ok(());
    }
    let (mut min, mut max) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for (s, _) in states_of(sc.has_gear) {
        let b = hull_box(d, s())?;
        for a in 0..3 {
            min[a] = js_min(min[a], b.min[a]);
            max[a] = js_max(max[a], b.max[a]);
        }
    }
    for p in live_of(d, &[BARRIER]) {
        let Some(m) = shape_of(p)? else { continue };
        let b = &m.shell.box_;
        // The box's bottom is 2 ft under the ship's lowest point (the hull, or landed, the gear's feet), so below it is where nobody walks: only
        // the sides and top count for a barrier reaching past (a ramp's side barrier run into the ground, say). One wholly outside the box, below
        // included, is said all the same.
        let reach = [0, 1].into_iter().flat_map(|a| [min[a] - b.min[a], b.max[a] - max[a]]).fold(b.max[2] - max[2], js_max);
        let outside = (0..3).any(|a| b.min[a] > max[a] || b.max[a] < min[a]);
        if !outside && reach <= PAST_HULL_TOLERANCE_FT {
            continue;
        }
        let id = p.id;
        let (title, how) = if outside {
            (
                format!("Barrier {id} is outside the hull's box."),
                format!("Barrier {id} is wholly outside that box, so it only stops someone stepping in across it."),
            )
        } else {
            (
                format!("Barrier {id} reaches past the hull's box."),
                format!("Barrier {id} reaches {} ft past that box, and the part past it only stops someone stepping in across it.", f1(reach)),
            )
        };
        out.push(told(
            "barrier-past-hull",
            Severity::Note,
            title,
            format!("The game only checks walking against barriers (and anything else) inside the box around the ship's Hull parts and landing gear, plus 2 ft. {how}"),
            "Move the barrier inside the hull, or make a Hull part reach far enough to take it in.",
            &[id],
            vec![m.shell.centroid],
        ).weighing(if outside { Weight::Breaks } else { Weight::Detail }));
    }
    Ok(())
}

/// Wording for a gap point: solid (crew get stuck) or not (players step out of the interior).
fn gap_effect(d: &Arc<Design>, s: &DesignState, p: &Vec3, on_path: bool) -> Result<&'static str, SohError> {
    Ok(match (guarded(|| is_solid(d, p, Some(s)), true)?, on_path) {
        (true, true) => {
            "Outside every void the interior is solid, so players are blocked there, and crew walking the path bump into the hull (or whatever is \
             solid) there and stop; that is this gap, so it isn't reported again as a path through solid."
        }
        (true, false) => "Outside every void the interior is solid, so players are blocked there and crew walking the path get stuck.",
        (false, _) => "That stretch is outside the hull's collision shape as well, so players who step there leave the interior (the hull gap).",
    })
}

/// A path this near a door's shut leaf goes through the door.
const PASSES_WITHIN_FT: f64 = 0.25;

fn grown_box(b: &Bounds, by: f64) -> Bounds {
    Bounds { min: b.min.map(|x| x - by), max: b.max.map(|x| x + by) }
}

/// Whether a straight line from `a` to `b` meets a box.
fn crosses_box(a: &Vec3, b: &Vec3, box_: &Bounds) -> bool {
    let (mut from, mut to) = (0.0, 1.0);
    for k in 0..3 {
        let way = b[k] - a[k];
        if way.abs() < 1e-12 {
            if a[k] < box_.min[k] || a[k] > box_.max[k] {
                return false;
            }
            continue;
        }
        let (x, y) = ((box_.min[k] - a[k]) / way, (box_.max[k] - a[k]) / way);
        from = js_max(from, js_min(x, y));
        to = js_min(to, js_max(x, y));
    }
    from <= to
}

/// How far a face's corners lie off the plane through its middle, at most.
fn bend_of(corners: &[Vec3]) -> f64 {
    let Some(n) = plane_normal(corners) else { return 0.0 };
    let off = |p: &Vec3| dot(p, &n);
    let (lo, hi) = corners.iter().map(off).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| (js_min(lo, x), js_max(hi, x)));
    hi - lo
}

fn walk_gaps(d: &Arc<Design>, sc: &Scene, out: &mut Vec<Problem>, ranges: &mut GapRanges) -> Result<(), SohError> {
    let mut done_doors: HashSet<PartId> = HashSet::new();
    // The walk paths with a void all along: a door one of them goes through can be walked through.
    let mut clear: Vec<(PartId, [Vec3; 2])> = vec![];
    for (s, name) in states_of(sc.has_gear) {
        let s = s();
        let void_at = |p: &Vec3| void_containing(d, p, s, None, None);
        let state = if sc.has_gear { format!(" ({name})") } else { String::new() };
        for seg in &path_graph(d, s)?.segments {
            if ranges.has(&seg.part_id) {
                continue;
            }
            let Some(part) = d.parts.held(seg.part_id).filter(|p| p.ty == PATH_WALK) else { continue };
            let Some([a, b]) = path_segment_ends(part)? else { continue };
            let (Some(va), Some(vb)) = (void_at(&a)?, void_at(&b)?) else { continue };
            let l = length(&sub(&b, &a));
            if l.is_nan() || l > max_move_ft() {
                continue; // an end past the game's size bound: not sampled (it would never end)
            }
            let n = js_max(1.0, (l / PATH_STEP_FT).ceil());
            let mut gaps: Vec<Vec3> = vec![];
            let mut runs: Vec<[f64; 2]> = vec![]; // sample numbers: first and last of each run in no void
            for k in 1..n as u32 {
                let k = f64::from(k);
                let p = lerp(&a, &b, k / n);
                if void_at(&p)?.is_some() {
                    continue;
                }
                gaps.push(p);
                match runs.last_mut() {
                    Some(last) if last[1] == k - 1.0 => last[1] = k,
                    _ => runs.push([k, k]),
                }
            }
            let Some(first) = gaps.first() else {
                clear.push((tie_of(part).0, [a, b]));
                continue;
            };
            ranges.set(seg.part_id, runs.iter().map(|[i, j]| [(i - 1.0) / n, (j + 1.0) / n]).collect());
            let step = l / n;
            let gap = f1(js_max(step, gaps.len() as f64 * step));
            let (id, place) = (seg.part_id, at(first));
            let parts: Vec<PartId> = [id].into_iter().chain(once_each([va.id, vb.id])).collect();
            out.push(told(
                "void-gap",
                Severity::Warning,
                format!("Walk path {id} crosses about {gap} ft with no void at {place}{state}."),
                format!(
                    "Walk path {id} runs from {} to {}, but about {gap} ft of it, starting at {place}, is inside no void. {}",
                    label(&va, true),
                    label(&vb, true),
                    gap_effect(d, s, first, true)?
                ),
                "Make the voids overlap where they meet, by about 1 ft (0.3 m), so every point along the path is inside one void or another.",
                &parts,
                spread(&gaps, MAX_POINTS),
            ).by(js_max(step, gaps.len() as f64 * step)));
        }
        for door in &sc.doors {
            let id = door.part.id;
            let Some(o) = door.opening.as_ref().filter(|_| !done_doors.contains(&id)) else { continue };
            let steps = (DOOR_REACH_FT / DOOR_STEP_FT) as i32;
            let mut line: Vec<(Vec3, Option<Arc<Part>>)> = vec![];
            for k in -steps..=steps {
                let p = add_scaled(&o.middle, &o.normal, f64::from(k) * DOOR_STEP_FT);
                line.push((p, void_at(&p)?));
            }
            // The stretches in no void with a void on both sides of them along the line through the door.
            let held = || line.iter().enumerate().filter_map(|(i, x)| Some((i, x.1.as_ref()?)));
            let (Some((first, one)), Some((last, other))) = (held().next(), held().next_back()) else { continue };
            let gaps: Vec<Vec3> = line[first..=last].iter().filter(|x| x.1.is_none()).map(|x| x.0).collect();
            let Some(start) = gaps.first() else { continue };
            done_doors.insert(id);
            let sides = once_each([one.id, other.id]);
            let gap = f1(gaps.len() as f64 * DOOR_STEP_FT);
            let voids: Vec<String> = sides.iter().filter_map(|id| d.parts.held(*id)).map(|p| label(p, true)).collect();
            let parts: Vec<PartId> = [id].into_iter().chain(sides).collect();
            let place = at(start);
            // People get through where a path does, though not on the line through the door's middle.
            let passed = clear.iter().any(|(tie, [a, b])| *tie == id || crosses_box(a, b, &grown_box(&door.box_, PASSES_WITHIN_FT)));
            out.push(told(
                "void-gap",
                if passed { Severity::Note } else { Severity::Warning },
                format!("Door {id} has a gap of about {gap} ft with no void in its doorway at {place}{state}."),
                format!(
                    "Walking straight through door {id} at hip height, from {}, about {gap} ft of the way, starting at {place}, is inside no void while \
                     the door is open. {}",
                    voids.join(" and "),
                    gap_effect(d, s, start, false)?
                ),
                "Add a doorway void through the door's opening, tied to the door's Open state, that overlaps the voids on both sides by about 1 ft \
                 (0.3 m); or stretch those voids to meet in the doorway.",
                &parts,
                spread(&gaps, MAX_POINTS),
            ).weighing(if passed { Weight::Detail } else { Weight::Breaks }).by(gaps.len() as f64 * DOOR_STEP_FT));
        }
    }
    Ok(())
}

/// The unit normal of the plane through `points` (farthest pair, then the point farthest from that line); None if they're collinear.
fn plane_normal(points: &[Vec3]) -> Option<Vec3> {
    if points.len() < 3 {
        return None;
    }
    let (mut a, mut b, mut best) = (&points[0], &points[0], -1.0);
    for p in points {
        for q in points {
            let d = length(&sub(p, q));
            if d > best {
                (best, a, b) = (d, p, q);
            }
        }
    }
    let u = sub(b, a);
    if length(&u).is_nan() || length(&u) <= 0.0 {
        return None;
    }
    let (mut c, mut far) = (a, -1.0);
    for p in points {
        let d = length(&cross(&u, &sub(p, a)));
        if d > far {
            (far, c) = (d, p);
        }
    }
    let n = cross(&u, &sub(c, a));
    let l = length(&n);
    (l > 1e-9).then(|| scale(&n, 1.0 / l))
}

/// How far from the void's top or bottom a hole may lie and still count as in the top or the floor, in feet.
const HOLE_LEVEL_FT: f64 = 0.05;

/// What our model predicts a hole does, from where it is. The game tests whether a point is inside a void by looking straight down from it, within
/// the void's bounding box (TestInside: a -Z ray counting the faces below the point):
/// - a sideways hole is never crossed by a straight-down look: no effect predicted;
/// - a hole in the top has nothing of the void above it: no effect predicted;
/// - a hole in the floor, or a flat hole partway up, takes a face out of the count for the points above it: those points count as outside the void
///   (or inside where they shouldn't), which does matter.
///
/// With it, whether it does anything. Where the model predicts no effect, the text says the in-game effect is unconfirmed.
fn hole_effect(n: Option<Vec3>, ends: &[Vec3], faces: &Mesh) -> (String, Weight) {
    const RULE: &str = "The game tests whether a point is inside a void by looking straight down from it (counting the void faces below the point, \
                        within the void's bounding box).";
    const FRAGILE: &str = "It is still worth closing: an edit that tilts or reshapes the void can turn it into a hole the test does see.";
    let Some(n) = n else {
        let said = format!(
            "{RULE} The open edges don't lie in one plane, so the hole may face several ways; where it lies under part of the void, our model predicts \
             that the points above it count wrongly, so players can be blocked there or let through where it should be solid."
        );
        return (said, Weight::Breaks);
    };
    if n[2].abs() <= 0.2 {
        let said = format!(
            "The hole faces sideways. {RULE} A straight-down look never passes through a sideways hole, so our model predicts no effect in game; that is \
             unconfirmed. {FRAGILE}"
        );
        return (said, Weight::Detail);
    }
    let zs = || faces.shape.pos.view().iter().map(|p| p[2]);
    let (top, bottom) = (zs().fold(f64::NEG_INFINITY, js_max), zs().fold(f64::INFINITY, js_min));
    if ends.iter().all(|p| p[2] >= top - HOLE_LEVEL_FT) {
        let said = format!(
            "The hole is in the void's top. {RULE} Nothing of the void is above the hole, so our model predicts no effect on where players can walk; that \
             is unconfirmed in game. {FRAGILE}"
        );
        return (said, Weight::Detail);
    }
    if ends.iter().all(|p| p[2] <= bottom + HOLE_LEVEL_FT) {
        let said = format!(
            "The hole is in the void's floor. {RULE} For every point above the hole the floor face is missing from the count, so our model predicts \
             those points count as outside the void: that part of the room is solid, and players there are blocked or pushed out, and crew can't walk it."
        );
        return (said, Weight::Breaks);
    }
    let said = format!(
        "The hole is flat, partway up the void. {RULE} For the points above it a face is missing from the count, so our model predicts they count \
         wrongly: players can be blocked there, or let through where it should be solid."
    );
    (said, Weight::Breaks)
}

fn shells(sc: &Scene, out: &mut Vec<Problem>) -> Result<(), SohError> {
    // A lift's room void has one shape at every stop: check it once, at its first stop, where the points are drawn.
    let mut seen: HashSet<Rev> = HashSet::new();
    let lifts = sc.lift_voids.iter().filter(|v| seen.insert(v.part().rev));
    for v in sc.voids.iter().chain(lifts) {
        let faces = &v.shell.faces;
        let shape = shape_of_faces(faces)?;
        let id = v.id();
        let lift = v.stop.is_some();
        let name = if lift { format!("Lift {id}'s room void") } else { label(v.part(), false) };
        if !shape.gaps.is_empty() {
            let mut ends: Vec<Vec3> = vec![];
            let mut seen = HashSet::new();
            for p in shape.gaps.iter().flat_map(|g| [g.a, g.b]) {
                // As the original's text key has it, with -0 as 0.
                if seen.insert(p.map(|x| (x + 0.0).to_bits())) {
                    ends.push(p);
                }
            }
            let total = shape.gaps.iter().fold(0.0, |s, g| s + length(&sub(&g.b, &g.a)));
            let n = plane_normal(&spread(&ends, SAMPLE_CAP)); // a quadratic search: a few hundred points are plenty
            let e = shape.gaps.len();
            let (effect, weight) = hole_effect(n, &ends, faces);
            out.push(told(
                "void-not-closed",
                Severity::Warning,
                format!("{name} is not a closed shell: {e} open edge{} near {}.", s_of(e), at(&ends[0])),
                format!(
                    "{name} has a hole: {e} edge{} used by only one face ({} ft of edge in all, edges split at T-junctions already paired). {}",
                    if e == 1 { " is" } else { "s are" },
                    f2(total),
                    effect
                ),
                "Close the hole: add the missing face, or weld its corners so every edge is shared by two faces.",
                &[id],
                spread(&ends, MAX_POINTS),
            ).weighing(weight));
        }
        if !shape.non_planar.is_empty() {
            let k = shape.non_planar.len();
            let pos = faces.shape.pos.view();
            let centers: Vec<Vec3> = shape
                .non_planar
                .iter()
                .map(|f| {
                    let corners = faces.corners(*f);
                    scale(&pos.iter_of(corners.clone()).fold([0.0; 3], |s, p| add(&s, p)), 1.0 / js_max(1.0, corners.len() as f64))
                })
                .collect();
            let bend = shape.non_planar.iter().map(|f| bend_of(&pos.iter_of(faces.corners(*f)).copied().collect::<Vec<_>>())).fold(0.0, js_max);
            let lname = if lift { format!("lift {id}'s room void") } else { label(v.part(), true) };
            let kind = match v.part().ty {
                ENVIRONMENT_VOID => "Environment Void",
                HULL_VOID => "Hull Void",
                ROOM_VOID => "Room Void",
                _ => "Lift",
            };
            let bent = shape.non_planar.iter().map(u32::to_string).collect::<Vec<_>>().join(", ");
            out.push(told(
                "void-not-planar",
                Severity::Warning,
                format!("{name} has {k} bent face{} near {}.", s_of(k), at(&centers[0])),
                format!(
                    "Face{} {bent} of {lname} {} not flat. The inside test counts the faces a straight-down ray crosses, and a bent face can be counted \
                     wrongly, so players may be blocked, or let through, around the bend. The game also flags this void, as \"{kind} {id} has one or \
                     more faces that are not planar.\", but it still lets you finalize.",
                    s_of(k),
                    if k == 1 { "is" } else { "are" }
                ),
                "Split each bent face into triangles, or move its corners so they lie in one plane.",
                &[id],
                spread(&centers, MAX_POINTS),
            ).weighing(if bend < BENT_FT { Weight::Detail } else { Weight::Breaks }).by(bend));
        }
    }
    Ok(())
}

fn state_only(d: &Design, sc: &Scene, out: &mut Vec<Problem>) -> Result<(), SohError> {
    for v in sc.voids.iter().filter(|v| v.assoc_part != PartId(0)) {
        let Some(a) = d.parts.held(v.assoc_part).filter(|a| a.header.bits & BIT_OMIT == 0 && matches!(a.ty, DOOR | LANDING_GEAR)) else { continue };
        // A doorway void, bridging its own door's opening, is meant to be tied to the door.
        if door_of(a)?.is_some_and(|door| boxes_meet(v.shell.box_, door.box_, Some(DOORWAY_ALLOWANCE_FT))) {
            continue;
        }
        let what = format!("{} {}", if a.ty == DOOR { "door" } else { "landing gear" }, a.id);
        let st = match (a.ty, v.assoc_state.0) {
            (DOOR, 0) => "closed".to_owned(),
            (DOOR, 10) => "open".to_owned(),
            (DOOR, 12) => "stuck open".to_owned(),
            (DOOR, 13) => "locked closed".to_owned(),
            (DOOR, 14) => "locked open".to_owned(),
            (LANDING_GEAR, 0) => "extended".to_owned(),
            (LANDING_GEAR, 10) => "retracted".to_owned(),
            (LANDING_GEAR, 11) => "stuck extended".to_owned(),
            (_, n) => format!("in state {n}"),
        };
        let name = label(v.part(), false);
        out.push(told(
            "void-state-only",
            Severity::Note,
            format!("{name} exists only while {what} is {st}."),
            format!(
                "{name} is tied to {what}'s {st} state, but it isn't a doorway void (it is away from {what}). While {what} is in any other state the space \
                 is solid: anyone standing in it is stuck, and crew can't walk through it."
            ),
            format!(
                "If this is the room's own space, clear the void's link to {what} so it is always there. Only voids that bridge a door's opening need to \
                 be tied to the door's Open state."
            ),
            &[v.id(), a.id],
            vec![v.shell.centroid],
        ));
    }
    Ok(())
}

// ------------------------------------------------------------------ entry points

/// One of the diagnostics.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Which {
    PastWall,
    Shells,
    StateOnly,
    KitUnlit,
    BarrierPastHull,
}

impl Subject for Which {
    fn rev(&self) -> Rev {
        WHOLE
    }
}

impl Which {
    /// The kinds of part it doesn't read. Doors and gear count for each: most voids that are tied are tied to one, and a tie to a kind left out
    /// makes every kind count.
    fn unread(self) -> &'static [Kind] {
        use Kind::*;
        match self {
            // The walls are Room parts, or Mesh and Window parts with the Hull parts behind them.
            Which::PastWall => &[Barrier, Zone, Path, Station, Crew, Turret, Light, Other],
            Which::Shells | Which::StateOnly => &[Hull, Room, Window, Barrier, Zone, Mesh, Path, Station, Crew, Turret, Light, Other],
            Which::KitUnlit => &[Hull, Window, Lift, Barrier, Zone, Path, Station, Crew, Turret, Light, Other],
            Which::BarrierPastHull => &[Room, Window, Lift, Void, Zone, Mesh, Path, Station, Crew, Turret, Light, Other],
        }
    }

    fn problems(self, d: &Arc<Design>) -> Result<Arc<Vec<Problem>>, SohError> {
        static KEPT: Kept<Arc<Vec<Problem>>, Which> = Kept::new(32);
        KEPT.get_or(self, changed(d, self.unread()), || {
            let (sc, mut out) = (scene_of(d)?, vec![]);
            match self {
                Which::PastWall => past_wall(d, &sc, &mut out)?,
                Which::Shells => shells(&sc, &mut out)?,
                Which::StateOnly => state_only(d, &sc, &mut out)?,
                Which::KitUnlit => kit_unlit(d, &mut out)?,
                Which::BarrierPastHull => barrier_past_hull(d, &sc, &mut out)?,
            }
            Ok(Arc::new(out))
        })
    }
}

/// void-gap's problems and the stretches they name.
type Gaps = Arc<(Vec<Problem>, Arc<GapRanges>)>;

fn gaps_of(d: &Arc<Design>) -> Result<Gaps, SohError> {
    static KEPT: Kept<Gaps> = Kept::new(4);
    // Everything solid counts, and what folds into a hull's silhouette.
    KEPT.get_or(WHOLE, changed(d, &[Kind::Mesh, Kind::Station, Kind::Crew, Kind::Turret, Kind::Light]), || {
        let (mut out, mut ranges) = (vec![], JsMap::new());
        walk_gaps(d, &*scene_of(d)?, &mut out, &mut ranges)?;
        Ok(Arc::new((out, Arc::new(ranges))))
    })
}

/// The designer collision diagnostics for `d`, in this order: void-past-wall and void-without-room (room voids against their rooms), void-gap
/// (walk paths and doorways, in flight and, with landing gear, landed), void-not-closed and void-not-planar (void shells), void-state-only,
/// kit-unlit and barrier-past-hull (notes).
pub fn collision_diagnostics(d: &Arc<Design>) -> Result<Vec<Problem>, SohError> {
    let mut out = Which::PastWall.problems(d)?.to_vec();
    out.extend_from_slice(&gaps_of(d)?.0);
    for x in [Which::Shells, Which::StateOnly, Which::KitUnlit, Which::BarrierPastHull] {
        out.extend_from_slice(&x.problems(d)?);
    }
    Ok(out)
}

/// The void-gap stretches of `d`'s walk paths (see GapRanges).
pub fn void_gap_ranges(d: &Arc<Design>) -> Result<Arc<GapRanges>, SohError> {
    Ok(gaps_of(d)?.1.clone())
}

// ------------------------------------------------------------------ coverage samples

/// A void's samples in one state, with each column's fall (None where it refused, so it is redone), for the next edit.
struct Sampled {
    out: RoomVoidSamples,
    falls: Vec<Option<FloorTrace>>,
}

/// A design's state as a number. A set of doors and lifts apart is held once (`StatesApart::kept`), so its address tells it.
pub(crate) fn state_key(s: &DesignState) -> u64 {
    let apart = s.apart.map_or(0, |a| std::ptr::from_ref(a) as usize as u64);
    apart * 32 + s.doors as u64 * 8 + s.gear as u64 * 2 + u64::from(s.can_unlock_doors)
}

/// The kinds the samples don't depend on: the falls go through voids and lifts (void_containing) and stop at barriers (BlockSegment), and
/// is_inside_void and void_containing gate each void on the door or landing gear it is tied to.
const NOT_SAMPLED: [Kind; 11] =
    [Kind::Hull, Kind::Room, Kind::Window, Kind::Zone, Kind::Mesh, Kind::Path, Kind::Station, Kind::Crew, Kind::Turret, Kind::Light, Kind::Other];

/// Coverage sample points for a room void (spec §5.5b): a grid over the void's box at 2 ft spacing, each column's point 3 ft above the floor
/// (heightAboveFloor from a start 3 ft above the void's bottom), kept when it is inside the void in state `s`. More than SAMPLE_CAP points widen
/// the spacing until they fit. Empty for a part that isn't a void.
///
/// Kept per void and state while the kinds it depends on are unchanged: an edit to a hull, a berth or a path keeps every void's samples. After an
/// edit to a void, lift, barrier, door or gear, each column's fall is confirmed against its trace (floor_trace_holds) and redone only where it
/// changed.
pub fn room_void_samples(d: &Arc<Design>, void_part: &Arc<Part>, s: &DesignState) -> Result<RoomVoidSamples, SohError> {
    static KEPT: Kept<Arc<Sampled>, (Rev, u64)> = Kept::new(2048);
    let key = (void_part.rev, state_key(s));
    let now = changed(d, &NOT_SAMPLED);
    if let Some(x) = KEPT.get(key, now) {
        return Ok(x.out.clone());
    }
    // The last answer in this state, whatever it was made for, is kept beside them.
    let made = Arc::new(sample_void(d, void_part, s, KEPT.get(key, ALWAYS).as_deref())?);
    KEPT.put(key, now, made.clone());
    KEPT.put(key, ALWAYS, made.clone());
    Ok(made.out.clone())
}

fn sample_void(d: &Arc<Design>, void_part: &Arc<Part>, s: &DesignState, before: Option<&Sampled>) -> Result<Sampled, SohError> {
    let none = Sampled { out: RoomVoidSamples { spacing: SAMPLE_SPACING_FT, points: vec![] }, falls: vec![] };
    if kind_label(void_part.ty).is_none() {
        return Ok(none);
    }
    let Some(m) = shape_of(void_part)? else { return Ok(none) };
    let columns = sample_columns(&m)?;
    let (mut points, mut falls) = (vec![], vec![]);
    for (i, p) in columns.points.iter().enumerate() {
        // The columns are the mesh's alone, so the fall of this number is this column's.
        let old = before.and_then(|b| b.falls.get(i)?.as_ref());
        let fall = match old {
            Some(f) if guarded(|| floor_trace_holds(d, s, f), false)? => Some(f.clone()),
            _ => guarded(|| floor_trace(d, p, s, None).map(Some), None)?,
        };
        let h = fall.as_ref().map_or(0.0, |f| f.h);
        falls.push(fall);
        let q = [p[0], p[1], p[2] - h + HIP_FT];
        points.push(if is_inside_void(d, void_part, &q, s)? { q } else { *p });
    }
    Ok(Sampled { out: RoomVoidSamples { spacing: columns.spacing, points }, falls })
}

struct Columns {
    spacing: f64,
    points: Vec<Vec3>,
}

/// The columns inside a void at one spacing.
enum Scan {
    /// In grid order.
    All(Vec<Vec3>),
    /// How many there may be, once past the cap.
    About(f64),
}

/// A void's sample columns (room_void_samples): the 2 ft grid over its box at the starting height, kept where inside the void, widened only when
/// the columns inside would pass SAMPLE_CAP. They depend on the void's faces alone, so they are kept by its part. The count stops once it passes
/// the cap and estimates the rest from the share inside so far, with the columns visited in a stride order that spreads them over the box (a 500 ft
/// dome needn't be walked column by column only to be thinned out); a grid that fits is the one kept.
fn sample_columns(m: &Shape) -> Result<Arc<Columns>, SohError> {
    static KEPT: Kept<Arc<Columns>> = Kept::new(2048);
    KEPT.get_or(m.part().rev, ALWAYS, || {
        let mut sp = SAMPLE_SPACING_FT;
        let mut got = scan(m, sp, SAMPLE_CAP);
        for _ in 0..40 {
            let Scan::About(n) = got else { break };
            sp *= js_max(1.05, 0.97 * (n / SAMPLE_CAP as f64).sqrt());
            got = scan(m, sp, SAMPLE_CAP);
        }
        // Never in practice: the widening didn't settle, so take every column at the last spacing, spread to the cap.
        if matches!(got, Scan::About(_)) {
            got = scan(m, sp, usize::MAX);
        }
        let Scan::All(points) = got else { return Ok(Arc::new(Columns { spacing: sp, points: vec![] })) };
        Ok(Arc::new(Columns { spacing: sp, points: spread(&points, SAMPLE_CAP) }))
    })
}

fn scan(m: &Shape, sp: f64, cap: usize) -> Scan {
    let Bounds { min, max } = m.shell.box_;
    let z0 = js_min(min[2] + HIP_FT, (min[2] + max[2]) / 2.0);
    let nx = js_max(1.0, ((max[0] - min[0]) / sp).floor() + 1.0);
    let ny = js_max(1.0, ((max[1] - min[1]) / sp).floor() + 1.0);
    // Center the grid in the box, so a narrow void still gets its middle sampled.
    let ox = min[0] + (max[0] - min[0] - (nx - 1.0) * sp) / 2.0;
    let oy = min[1] + (max[1] - min[1] - (ny - 1.0) * sp) / 2.0;
    let n = nx * ny;
    let mut stride = js_max(1.0, js_round(n * 0.618034));
    while gcd(stride, n) != 1.0 {
        stride += 1.0;
    }
    let column = |idx: f64| [ox + (idx / ny).floor() * sp, oy + (idx % ny) * sp, z0];
    let mut inside: Vec<f64> = vec![];
    let mut k = 0.0;
    while k < n {
        let idx = (k * stride) % n;
        if is_inside_stored_faces(&m.shell.faces, &column(idx)) {
            inside.push(idx);
            if inside.len() > cap {
                return Scan::About(inside.len() as f64 / (k + 1.0) * n);
            }
        }
        k += 1.0;
    }
    inside.sort_by(f64::total_cmp);
    Scan::All(inside.into_iter().map(column).collect())
}

fn gcd(mut a: f64, mut b: f64) -> f64 {
    while b != 0.0 {
        (a, b) = (b, a % b);
    }
    a
}
