// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Play notes on how each door moves and where it stands (checks/diagnostics-door-motion.ts), for any design: empty and missing motion
//! states, leaves sliding out of their wall or passing through something as they move, doors in walls nobody cut, doors narrower or lower than
//! people play well with, and switches the game puts somewhere odd. A door's only collision is its Closed mesh's silhouette
//! (AuScDoor::RefreshObstructionsCache, OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:11550-11558); every other state is only
//! drawn, mesh as stored (AuScDoor::RenderTrianglesState, OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:11850-11861), so a leaf
//! moving through a wall or a console goes straight through it on screen. Lift doors (access 2 and 3) belong to their lift and are left out;
//! doors with bodies Drydock can't decode are skipped. Notes and warnings only: none blocks finalize. The leaf's frame is geometry's
//! (geometry/leaf_frame.rs), as the door builder reads it.
//!
//! What stands round the doors is in two trees of boxes, made once for all doors, so no door goes through every part. The answer is kept
//! (kept.rs) until a part of a kind it reads changes, and what a door's own meshes give until the door does.

// The comparisons are the original's, NaN and all.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::checks::diagnostics_collision::{live_of, once_each, told};
use crate::checks::diagnostics_pathing::SWITCH_REACH_FT;
use crate::checks::kept::{changed, Kept, ALWAYS, WHOLE};
use crate::checks::problem::{Problem, Severity, Weight};
use crate::companion::types::{DoorPreset, DoorsAre};
use crate::companion::DesignState;
use crate::format::design::Design;
use crate::format::errors::{guarded, SohError};
use crate::format::part_types::*;
use crate::format::parts::{part_type_name, Part, PartBody, PartId, StateId};
use crate::format::units::FEET_PER_METER;
use crate::geometry::leaf_frame::{extent, leaf_frame, points_of, LeafFrame};
use crate::geometry::obstruction::solid_silhouette;
use crate::geometry::paths::path_segment_ends;
use crate::geometry::rasterise::{each_tri, fuzzy_eq, part_faces, state_mesh, Tri};
use crate::geometry::rays::{face_intersect_ray, face_list_extents, face_normal, find_nearest_face};
use crate::geometry::silhouette::silhouette_box;
use crate::geometry::state::flight_state;
use crate::geometry::voids::{is_inside_stored_faces, tie_of};
use crate::js::jsmath::{cos, hypot2, sin};
use crate::js::jsnum::{js_max, js_min, js_round, to_fixed, to_js_string};
use crate::mesh::Mesh;
use crate::model::index::{Box3, BoxTree, Kind};
use crate::model::state_parts::{decode_door, decode_state_meshes, is_decor_access, DoorBody, DOOR_AUTOMATIC, DOOR_CLOSED, DOOR_HULL, DOOR_HULL_LIFT, DOOR_LIFT, DOOR_OPEN};
use crate::planned::Makers;
use crate::vec3::{add_scaled, cross, distance, dot, length_hypot, scale, sub, Bounds, Vec2, Vec3};
use std::collections::HashMap;
use std::f64::consts::PI;
use std::fmt::Display;
use std::sync::{Arc, OnceLock};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Every id this file emits.
pub const DOOR_MOTION_DIAGNOSTIC_IDS: &[&str] = &["door-state-empty", "door-states-missing", "door-leaf-outside-wall", "door-leaf-hits", "door-wall-uncut", "door-narrow", "door-switch-unset", "door-switch-origin", "door-switch-far"];

/// The play-tested door sizes: hatches 40 × 80 in, interior doors 38 × 80 in.
/// The checks compare a door with the one for its kind (a hull door the hatch, any other the interior door); the builders start from them.
pub fn door_play_sizes() -> &'static DoorPlaySizes {
    const HEIGHT_FT: f64 = 80.0 / 12.0;
    &DoorPlaySizes { hatch: DoorShortfallSize { width_ft: 40.0 / 12.0, height_ft: HEIGHT_FT }, interior: DoorShortfallSize { width_ft: 38.0 / 12.0, height_ft: HEIGHT_FT } }
}

/// The least height of a door the builders make, 2 m (the archive's tenth percentile; CLEARANCES.doorMinHeightFt).
pub const DOOR_MIN_HEIGHT_FT: f64 = 2.0 * FEET_PER_METER;

/// How far a room void stands in from its walls, 0.5 m (CLEARANCES.voidInsetFt).
pub const VOID_INSET_FT: f64 = 0.5 * FEET_PER_METER;

/// How much narrower than its preset a door may be before it counts as narrow: 0.5 in.
pub const DOOR_NARROW_SLACK_FT: f64 = 0.5 / 12.0;

/// door-narrow's advice: what the user can change. Make Door keeps the leaf's size, and the check compares by the door's kind, so the leaf or the
/// opening is what has to grow.
pub const DOOR_NARROW_FIX: &str = "Make the leaf wider or taller, or remodel the opening for a larger leaf, then make the door again (Moving Parts › Make Door, or make_door).";

#[derive(Clone)]
pub struct DoorPlaySizes {
    pub hatch: DoorShortfallSize,
    pub interior: DoorShortfallSize,
}

#[derive(Clone)]
pub struct DoorShortfallSize {
    pub width_ft: f64,
    pub height_ft: f64,
}

#[derive(Clone)]
pub struct DoorShortfallResult {
    pub narrow: bool,
    pub low: bool,
}

/// What the view and the panel need to know about one door (door_info).
#[derive(Clone)]
pub struct DoorInfo {
    /// The stored states 0-14, in order, and whether each has no faces.
    pub states: Vec<DoorInfoState>,
    pub current: f64,
    pub access: f64,
    /// Hull (4) or Hull Lift (3) access.
    pub hull: bool,
    /// As stored; None when unset (not stored, or stored at the origin, which the game reads as unset).
    pub switches: [Option<Vec3>; 2],
    /// Where the game puts them: both unset, the Closed mesh's center; one unset, that one at the origin.
    pub switches_drawn: [Vec3; 2],
    /// The collision silhouette's box (the stored one, or one built from Closed with the 2 ft margin); None when none.
    pub blocking: Option<Bounds>,
    /// The room and hull voids tied to its Open state, by id.
    pub open_voids: Vec<PartId>,
    /// The walk paths tied to it, in any state, by id.
    pub paths: Vec<PartId>,
    /// The walk paths tied to its Open state, by id: the doorway's own.
    pub open_paths: Vec<PartId>,
}

#[derive(Clone)]
pub struct DoorInfoState {
    pub state: StateId,
    pub empty: bool,
}

/// Whether a door of this size is narrower than its preset by more than DOOR_NARROW_SLACK_FT, and whether it is lower than 2 m.
pub fn door_shortfall(size: &DoorShortfallSize, preset: &DoorPreset) -> DoorShortfallResult {
    DoorShortfallResult { narrow: size.width_ft < preset_size(*preset).width_ft - DOOR_NARROW_SLACK_FT, low: size.height_ft < DOOR_MIN_HEIGHT_FT }
}

fn preset_size(preset: DoorPreset) -> &'static DoorShortfallSize {
    let sizes = door_play_sizes();
    match preset {
        DoorPreset::Hatch => &sizes.hatch,
        DoorPreset::Interior => &sizes.interior,
    }
}

// ------------------------------------------------------------------ small helpers

/// The leaves are shrunk this far toward their own centers before the hit test, so a leaf resting on a floor or a jamb doesn't hit it.
const SHRINK_FT: f64 = 0.05;
/// A leaf that goes into something by less than this at its rim isn't seen to: 3 in (a choice).
const SEEN_FT: f64 = 0.25;
/// A move this small along n is still in the leaf's plane; a move this small at all is no move (door-leaf-outside-wall).
const IN_PLANE_FT: f64 = 0.01;
/// The open leaf's mid-plane is sampled this far apart, at most MAX_SAMPLES points a door (wider apart on a big leaf).
const GRID_FT: f64 = 0.5;
const MAX_SAMPLES: usize = 64;
/// How far past the shut leaf's leading edge a pocket's face may reach: 0.1 ft.
const EDGE_FT: f64 = 0.1;
/// How far past the shut leaf's thickness a sliding leaf's states may reach and still be in its plane: 0.1 ft.
const PLANE_BAND_FT: f64 = 0.1;
/// door-wall-uncut's rays start this far off the leaf's center (1e-3 ft).
const OFF_CENTER_FT: f64 = 1e-3;
/// With no room void ahead, door-wall-uncut looks this far along n.
const UNCUT_REACH_FT: f64 = 2.0;

/// The angles the checks compare with.
struct Angles {
    /// A wall face facing along n within 15° stands across the door's way (door-wall-uncut).
    across_cos: f64,
    /// door-leaf-hits' pocket faces: at right angles to the leaf within 15°, facing along the slide within 60° (a chamfered jamb is at 45°).
    across_sin: f64,
    along_edge_cos: f64,
    /// A walk path tied to the door turns the frame to its own way when the faces' largest-area facing is further off it than this (45°).
    along_cos: f64,
}

fn angles() -> &'static Angles {
    static ANGLES: OnceLock<Angles> = OnceLock::new();
    ANGLES.get_or_init(|| {
        let fifteen = (15.0 * PI) / 180.0;
        Angles { across_cos: cos(fifteen), across_sin: sin(fifteen), along_edge_cos: cos(PI / 3.0), along_cos: cos(PI / 4.0) }
    })
}

pub(crate) fn at(p: &Vec3) -> String {
    let [x, y, z] = p.map(|x| to_fixed(x, 1));
    format!("({x}, {y}, {z})")
}

pub(crate) fn inches(ft: f64) -> String {
    to_js_string(js_round(ft * 12.0 * 10.0) / 10.0)
}

/// "a, b and c".
pub(crate) fn list<T: Display>(xs: &[T]) -> String {
    match xs {
        [rest @ .., last] if !rest.is_empty() => format!("{} and {last}", rest.iter().map(T::to_string).collect::<Vec<_>>().join(", ")),
        _ => xs.iter().map(T::to_string).collect(),
    }
}

fn is_station(ty: u8) -> bool {
    let name = part_type_name(ty);
    name.starts_with("Station") || name.starts_with("Console")
}

fn is_wall(ty: u8) -> bool {
    matches!(ty, HULL | ROOM | MESH)
}

const NOWHERE: Bounds = Bounds { min: [f64::INFINITY; 3], max: [f64::NEG_INFINITY; 3] };

/// The box of some points; NOWHERE for none.
pub(crate) fn bounds_of<'a>(points: impl IntoIterator<Item = &'a Vec3>) -> Bounds {
    points.into_iter().fold(NOWHERE, |b, p| Bounds { min: std::array::from_fn(|k| js_min(b.min[k], p[k])), max: std::array::from_fn(|k| js_max(b.max[k], p[k])) })
}

fn middle<'a>(points: impl IntoIterator<Item = &'a Vec3>) -> Vec3 {
    let Bounds { min, max } = bounds_of(points);
    std::array::from_fn(|k| (min[k] + max[k]) / 2.0)
}

pub(crate) fn meet(a: &Bounds, b: &Bounds) -> bool {
    (0..3).all(|k| a.min[k] <= b.max[k] && b.min[k] <= a.max[k])
}

// ------------------------------------------------------------------ reading a door

/// A part tied to a door, and the door's state it is tied to.
struct Tied<'d> {
    part: &'d Arc<Part>,
    state: StateId,
}

/// A door as the checks read it: its body, its Closed mesh when it has faces, and its tied parts. Its meshes are asked of the part.
struct Door<'d> {
    part: &'d Arc<Part>,
    body: &'d DoorBody,
    closed: Option<&'d Arc<Mesh>>,
    tied: Vec<Tied<'d>>,
}

fn read_door<'d>(p: &'d Arc<Part>, tied: Vec<Tied<'d>>) -> Result<Option<Door<'d>>, SohError> {
    if p.ty != DOOR || !matches!(p.body, PartBody::State(_)) {
        return Ok(None);
    }
    let body = guarded(|| decode_door(p).map(Some), None)?;
    Ok(body.map(|body| Door { part: p, body, closed: state_mesh(p, DOOR_CLOSED).filter(|m| m.faces() > 0), tied }))
}

/// Every live void and walk path tied to a door, by the door's id.
fn ties_by_door(d: &Design) -> HashMap<PartId, Vec<Tied<'_>>> {
    let mut out: HashMap<PartId, Vec<Tied<'_>>> = HashMap::new();
    for part in live_of(d, &[ROOM_VOID, HULL_VOID, PATH_WALK]) {
        let (door, state) = tie_of(part);
        if door != PartId(0) {
            out.entry(door).or_default().push(Tied { part, state });
        }
    }
    out
}

impl Door<'_> {
    fn mesh(&self, state: u8) -> Option<&Arc<Mesh>> {
        state_mesh(self.part, StateId(state))
    }

    /// The Closed leaf's frame (leaf_frame), or None when it can't be read. A walk path tied to the door runs through it along its facing, so when
    /// the faces' largest-area facing is more than 45° off a path's level way (a slab thicker than it is wide, read turned a quarter round), the
    /// path's way is taken instead, as the builders take the wall's normal.
    fn frame(&self) -> Result<Option<LeafFrame>, SohError> {
        static KEPT: Kept<Option<LeafFrame>> = Kept::new(2048);
        let Some(closed) = self.closed else { return Ok(None) };
        let own = KEPT.get_or(closed.shape.rev, ALWAYS, || guarded(|| leaf_frame(closed, None, None, None).map(Some), None))?;
        let f = match own {
            Some(f) if !f.level => f,
            _ => return Ok(own),
        };
        for t in self.tied.iter().filter(|t| t.part.ty == PATH_WALK) {
            let Some([a, b]) = guarded(|| path_segment_ends(t.part), None)? else { continue };
            let way = [b[0] - a[0], b[1] - a[1], 0.0];
            let l = length_hypot(&way);
            if !(l > 1e-6) {
                continue;
            }
            let way = [way[0] / l, way[1] / l, 0.0];
            if dot(&way, &f.n).abs() >= angles().along_cos {
                return Ok(Some(f));
            }
            return guarded(|| leaf_frame(closed, None, Some(&way), None).map(Some), Some(f));
        }
        Ok(Some(f))
    }

    /// A stored switch, None when unset: not stored, or stored at the origin (the game's unset, AuScDoor::DoorOpLocs).
    fn switches(&self) -> [Option<Vec3>; 2] {
        self.body.switches.map(|s| s.filter(|v| *v != [0.0; 3]))
    }

    /// Where the game puts a door's switches (AuScDoor::DoorOpLocs, OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:11820-11847): both
    /// unset, both at the middle of the Closed mesh's extents (at the origin when there is no Closed mesh); otherwise as stored, so one unset is
    /// at the origin.
    fn switches_drawn(&self) -> [Vec3; 2] {
        match self.switches() {
            [None, None] => [self.closed.map_or([0.0; 3], |m| middle(m.shape.pos.view().iter())); 2],
            s => s.map(|v| v.unwrap_or([0.0; 3])),
        }
    }
}

// ------------------------------------------------------------------ door_info

/// What the view and the door panel show of door `id`: its stored states (and which are empty), its stored state and access, its switches as stored
/// and where the game puts them, the box of its collision silhouette (the stored one, else built from its Closed mesh with the game's 2 ft margin,
/// AuScDoor::RefreshObstructionsCache), and the voids tied to its Open state and the walk paths tied to it. None for a part that isn't a door, or
/// whose body doesn't decode.
pub fn door_info(d: &Arc<Design>, id: PartId) -> Result<Option<DoorInfo>, SohError> {
    let Some(p) = d.parts.held(id) else { return Ok(None) };
    let tied = live_of(d, &[ROOM_VOID, HULL_VOID, PATH_WALK]).into_iter().filter_map(|part| Some(tie_of(part)).filter(|t| t.0 == id && id != PartId(0)).map(|t| Tied { part, state: t.1 }));
    let Some(door) = read_door(p, tied.collect())? else { return Ok(None) };
    let Some(body) = decode_state_meshes(p)? else { return Ok(None) };
    let shut = DesignState { doors: DoorsAre::Closed, ..*flight_state() };
    let mut states: Vec<DoorInfoState> = body.meshes.iter().map(|m| DoorInfoState { state: m.state, empty: m.mesh.faces() == 0 }).collect();
    states.sort_by_key(|x| x.state);
    let ids = |path: bool, any: bool| door.tied.iter().filter(|t| (t.part.ty == PATH_WALK) == path && (any || t.state == DOOR_OPEN)).map(|t| t.part.id).collect();
    Ok(Some(DoorInfo {
        states,
        current: f64::from(body.current.0),
        access: f64::from(door.body.access),
        hull: matches!(door.body.access, DOOR_HULL | DOOR_HULL_LIFT),
        switches: door.switches(),
        switches_drawn: door.switches_drawn(),
        blocking: guarded(|| solid_silhouette(d, p, &shut), None)?.and_then(|s| silhouette_box(&s)),
        open_voids: ids(false, false),
        paths: ids(true, true),
        open_paths: ids(true, false),
    }))
}

// ------------------------------------------------------------------ triangles

/// Triangles with their boxes and the box of them all.
struct TriSet {
    tris: Vec<Tri>,
    boxes: Vec<Bounds>,
    all: Bounds,
}

impl TriSet {
    fn new(tris: Vec<Tri>) -> TriSet {
        let boxes: Vec<Bounds> = tris.iter().map(bounds_of).collect();
        let mut all = NOWHERE;
        for b in &boxes {
            for k in 0..3 {
                all.min[k] = if b.min[k] < all.min[k] { b.min[k] } else { all.min[k] };
                all.max[k] = if b.max[k] > all.max[k] { b.max[k] } else { all.max[k] };
            }
        }
        TriSet { tris, boxes, all }
    }

    /// The first triangle crossing one of `b` (boxes first), as its middle; None when none does.
    fn crossing(&self, b: &TriSet) -> Option<Vec3> {
        if !meet(&self.all, &b.all) {
            return None;
        }
        let own = self.tris.iter().zip(&self.boxes).filter(|x| meet(x.1, &b.all));
        own.into_iter().find(|(t, x)| b.tris.iter().zip(&b.boxes).any(|(u, y)| meet(x, y) && triangles_cross(t, u))).map(|(t, _)| middle(t))
    }
}

/// Whether the segment p-q crosses triangle t (Möller and Trumbore, the segment's ends included); a segment in the triangle's plane never does.
fn segment_crosses(p: &Vec3, q: &Vec3, t: &Tri) -> bool {
    let dir = sub(q, p);
    let (e1, e2) = (sub(&t[1], &t[0]), sub(&t[2], &t[0]));
    let h = cross(&dir, &e2);
    let a = dot(&e1, &h);
    if a.abs() < 1e-12 {
        return false;
    }
    let f = 1.0 / a;
    let s = sub(p, &t[0]);
    let u = f * dot(&s, &h);
    if u < 0.0 || u > 1.0 {
        return false;
    }
    let qv = cross(&s, &e1);
    let v = f * dot(&dir, &qv);
    if v < 0.0 || u + v > 1.0 {
        return false;
    }
    let k = f * dot(&e2, &qv);
    (0.0..=1.0).contains(&k)
}

/// Whether two triangles cross: an edge of either passes through the other.
fn triangles_cross(a: &Tri, b: &Tri) -> bool {
    (0..3).any(|i| segment_crosses(&a[i], &a[(i + 1) % 3], b) || segment_crosses(&b[i], &b[(i + 1) % 3], a))
}

// ------------------------------------------------------------------ faces in a box

/// A face of a part near a door, and its box.
pub(crate) struct NearFace<'d> {
    pub mesh: &'d Arc<Mesh>,
    pub face: u32,
    box_: Bounds,
}

/// A mesh with more faces than this is asked by a tree of their boxes.
const TREE_FACES: u32 = 32;

fn face_box(m: &Mesh, f: u32) -> Bounds {
    bounds_of(m.shape.pos.view().iter_of(m.corners(f)))
}

/// The faces of a mesh whose own boxes meet the box, in order.
pub(crate) fn faces_in<'d>(mesh: &'d Arc<Mesh>, b: &Bounds, out: &mut Vec<NearFace<'d>>) {
    let near = |face: u32| Some(NearFace { mesh, face, box_: face_box(mesh, face) }).filter(|f| meet(&f.box_, b));
    if mesh.faces() <= TREE_FACES {
        out.extend((0..mesh.faces()).filter_map(near));
        return;
    }
    let tree = mesh.shape.memo.get_or_init(Box::default).face_tree.get_or_init(|| BoxTree::new((0..mesh.faces()).map(|f| (Box3::around(&face_box(mesh, f)), f)).collect()));
    let mut found = vec![];
    tree.meeting(&Box3::around(b), &mut found);
    out.extend(found.into_iter().filter_map(near));
}

/// The nearest point where a ray meets some faces: at the start, it ends the search.
fn nearest_hit<'a>(faces: impl IntoIterator<Item = &'a NearFace<'a>>, from: &Vec3, dir: &Vec3) -> Option<Vec3> {
    let mut best: Option<(Vec3, f64)> = None;
    for f in faces {
        let Some(hit) = face_intersect_ray((f.mesh, f.face), from, dir) else { continue };
        if fuzzy_eq(from, &hit) {
            return Some(hit);
        }
        let off = sub(from, &hit);
        let far = dot(&off, &off);
        if best.is_none_or(|b| far < b.1) {
            best = Some((hit, far));
        }
    }
    best.map(|b| b.0)
}

// ------------------------------------------------------------------ the leaf as it moves

/// The loose pieces of a door state's faces: faces sharing a corner position are one piece. A door's states are rigid copies of one mesh, so corners
/// shared in one are shared exactly in every other (build's loose pieces weld at the game's FUZZ for meshes as the user left them).
pub(crate) fn pieces(m: &Mesh) -> Vec<Vec<u32>> {
    fn root(parent: &mut [u32], mut i: u32) -> u32 {
        while parent[i as usize] != i {
            parent[i as usize] = parent[parent[i as usize] as usize];
            i = parent[i as usize];
        }
        i
    }
    let mut parent: Vec<u32> = (0..m.faces()).collect();
    let mut owner: HashMap<[u64; 3], u32> = HashMap::new();
    let pos = m.shape.pos.view();
    for f in 0..m.faces() {
        for v in pos.iter_of(m.corners(f)) {
            // -0 and 0 are one place.
            let o = *owner.entry(v.map(|x| (x + 0.0).to_bits())).or_insert(f);
            let (a, b) = (root(&mut parent, o), root(&mut parent, f));
            if a != b {
                parent[a.max(b) as usize] = a.min(b);
            }
        }
    }
    let mut out: Vec<Vec<u32>> = vec![];
    let mut place = vec![usize::MAX; parent.len()];
    for f in 0..m.faces() {
        let r = root(&mut parent, f) as usize;
        if place[r] == usize::MAX {
            place[r] = out.len();
            out.push(vec![]);
        }
        out[place[r]].push(f);
    }
    out
}

/// A state's triangles, each loose piece shrunk by `by` toward the middle of its box along each axis: one thinner than that becomes its own middle plane.
fn shrunk(m: &Mesh, by: f64) -> Vec<Tri> {
    let mut out = vec![];
    for piece in pieces(m) {
        let from = out.len();
        out.extend(piece.iter().flat_map(|f| each_tri((m, *f))));
        let b = bounds_of(out[from..].iter().flatten());
        let c: Vec3 = std::array::from_fn(|k| (b.min[k] + b.max[k]) / 2.0);
        let s: Vec3 = std::array::from_fn(|k| {
            let half = (b.max[k] - b.min[k]) / 2.0;
            if half > by { (half - by) / half } else { 0.0 }
        });
        out[from..].iter_mut().flatten().for_each(|q| *q = std::array::from_fn(|k| c[k] + (q[k] - c[k]) * s[k]));
    }
    out
}

/// A door's states 1-10 with the leaf shrunk, and the box it sweeps.
struct Sweep {
    states: Vec<(u8, TriSet)>,
    all: Bounds,
}

/// Kept by the door; None when no state has a triangle.
fn sweep_of(door: &Door<'_>) -> Result<Option<Arc<Sweep>>, SohError> {
    static KEPT: Kept<Option<Arc<Sweep>>> = Kept::new(1024);
    KEPT.get_or(door.part.rev, ALWAYS, || {
        let tris = (1..=DOOR_OPEN.0).filter_map(|k| Some((k, shrunk(door.mesh(k)?, SHRINK_FT))));
        let states: Vec<_> = tris.filter(|x| !x.1.is_empty()).map(|(k, t)| (k, TriSet::new(t))).collect();
        let all = bounds_of(states.iter().flat_map(|x| [&x.1.all.min, &x.1.all.max]));
        Ok((!states.is_empty()).then(|| Arc::new(Sweep { states, all })))
    })
}

// ------------------------------------------------------------------ what a leaf can hit

#[derive(Clone, Copy, PartialEq)]
enum What {
    Solid,
    /// A void tied to a door's Open state (a leaf point inside it is a hit too).
    Doorway,
    DoorShut,
    DoorOpen,
}

/// Something a moving leaf can hit: a solid's triangles, or a void tied to another door's Open state.
struct Obstacle<'d> {
    part: &'d Arc<Part>,
    /// The door it belongs to (a door's own mesh, or a void tied to a door).
    door: Option<PartId>,
    what: What,
    mesh: &'d Arc<Mesh>,
    /// The box of its faces.
    box_: Bounds,
}

impl Obstacle<'_> {
    /// How the problem names it.
    fn name(&self) -> String {
        let id = self.part.id;
        match self.what {
            What::Solid => format!("{} {id}", part_type_name(self.part.ty)),
            What::Doorway => format!("the doorway void {id} of door {}", self.door.unwrap_or(PartId(0))),
            What::DoorShut => format!("door {id} (shut)"),
            What::DoorOpen => format!("door {id} (open)"),
        }
    }

    fn is_wall(&self) -> bool {
        self.door.is_none() && is_wall(self.part.ty)
    }
}

/// What stands round the doors, once for all of them: what the leaves can hit, and every room void.
struct Around<'d> {
    all: Vec<Obstacle<'d>>,
    tree: BoxTree,
    rooms: Vec<(&'d Arc<Mesh>, Bounds)>,
    room_tree: BoxTree,
}

fn tree_of<'a>(boxes: impl Iterator<Item = &'a Bounds>) -> BoxTree {
    BoxTree::new(boxes.enumerate().map(|(i, b)| (Box3::around(b), i as u32)).collect())
}

impl<'d> Around<'d> {
    /// What the leaves can hit: Hull, Room and Mesh parts, stations and consoles, every door's Closed and Open meshes, and the room voids tied to a
    /// door's Open state.
    fn new(d: &'d Design, doors: &[Door<'d>]) -> Around<'d> {
        let types: Vec<u8> = (0..=u8::MAX).filter(|t| is_wall(*t) || is_station(*t) || *t == ROOM_VOID).collect();
        let (mut all, mut rooms) = (vec![], vec![]);
        let mut add = |part, door, what, mesh: &'d Arc<Mesh>| {
            let box_ = face_list_extents(mesh).filter(|b| b.min[0] <= b.max[0]);
            all.extend(box_.map(|box_| Obstacle { part, door, what, mesh, box_ }));
        };
        for p in live_of(d, &types) {
            let Some(mesh) = part_faces(p) else { continue };
            if p.ty != ROOM_VOID {
                add(p, None, What::Solid, mesh);
                continue;
            }
            rooms.extend(face_list_extents(mesh).map(|b| (mesh, b)));
            let (door, state) = tie_of(p);
            if door != PartId(0) && state == DOOR_OPEN {
                add(p, Some(door), What::Doorway, mesh);
            }
        }
        for door in doors {
            for (state, what) in [(DOOR_CLOSED, What::DoorShut), (DOOR_OPEN, What::DoorOpen)] {
                if let Some(m) = state_mesh(door.part, state) {
                    add(door.part, Some(door.part.id), what, m);
                }
            }
        }
        Around { tree: tree_of(all.iter().map(|o| &o.box_)), room_tree: tree_of(rooms.iter().map(|r| &r.1)), all, rooms }
    }

    /// What can be hit with a box that meets this one, in order.
    fn near<'a>(&'a self, b: &Bounds) -> impl Iterator<Item = &'a Obstacle<'d>> + use<'a, 'd> {
        let b = *b;
        let mut found = vec![];
        self.tree.meeting(&Box3::around(&b), &mut found);
        found.into_iter().map(|i| &self.all[i as usize]).filter(move |o| meet(&o.box_, &b))
    }

    /// The faces in the box of the walls of some types.
    fn wall_faces(&self, b: &Bounds, of: impl Fn(u8) -> bool) -> Vec<NearFace<'d>> {
        let mut out = vec![];
        for o in self.near(b).filter(|o| o.is_wall() && of(o.part.ty)) {
            faces_in(o.mesh, b, &mut out);
        }
        out
    }
}

/// A shut leaf's edge it moves out across: the axis pointing out of the leaf (±t or ±up) and where the edge is along it.
struct LeadingEdge {
    axis: Vec3,
    at: f64,
}

/// Where a leaf that stays in its own plane leaves its shut place: the shut leaf's frame, its extent along n, and each edge it moves out across. A leaf
/// stays in its plane when every corner of states 1-10 lies within the Closed leaf's extent along n (± PLANE_BAND_FT, as states modeled apart differ a
/// little in thickness): a slide or a split, however its states are modeled (the game's designer stores states modeled one by one, with more faces than
/// the shut leaf). An edge is led across when the states' extent along ±t or ±up passes the Closed extent there by more than IN_PLANE_FT.
struct Pocket {
    n: Vec3,
    n0: f64,
    n1: f64,
    edges: Vec<LeadingEdge>,
    /// All four of the shut leaf's edges along ±t and ±up: a leaf slides along the jamb (or head and sill) at the ones it doesn't cross.
    sides: Vec<LeadingEdge>,
    /// The shut leaf's outline: its extents along t and along up.
    outline: [(Vec3, [f64; 2]); 2],
}

/// None for any motion out of the leaf's plane.
fn pocket_of(door: &Door<'_>, f: &LeafFrame) -> Option<Pocket> {
    let shut = points_of(door.closed?);
    let [n0, n1] = extent(&shut, &f.n);
    let moving: Vec<Vec3> = (1..=DOOR_OPEN.0).filter_map(|k| door.mesh(k)).flat_map(|m| m.shape.pos.view().iter().copied()).collect();
    if moving.is_empty() {
        return None;
    }
    let [m0, m1] = extent(&moving, &f.n);
    if m0 < n0 - PLANE_BAND_FT || m1 > n1 + PLANE_BAND_FT {
        return None;
    }
    let (mut edges, mut sides) = (vec![], vec![]);
    let outline = [f.t, f.up].map(|axis| (axis, extent(&shut, &axis)));
    for (axis, [c0, c1]) in outline {
        let [o0, o1] = extent(&moving, &axis);
        let back = axis.map(|x| -x);
        if o1 > c1 + IN_PLANE_FT {
            edges.push(LeadingEdge { axis, at: c1 });
        }
        if o0 < c0 - IN_PLANE_FT {
            edges.push(LeadingEdge { axis: back, at: -c0 });
        }
        sides.extend([LeadingEdge { axis, at: c1 }, LeadingEdge { axis: back, at: -c0 }]);
    }
    (!edges.is_empty()).then_some(Pocket { n: f.n, n0, n1, edges, sides, outline })
}

impl Pocket {
    /// Whether a wall triangle is a pocket's jamb (or head or sill) for a leaf leaving its shut place: it stands at right angles to the leaf (its normal
    /// within 15° of the leaf's plane) and faces along the way the leaf moves out across an edge (its normal within 60° of that edge's axis, so a
    /// chamfered jamb counts), and it lies at that edge of the shut leaf: no corner further on than EDGE_FT past the edge, none further back into the
    /// opening than a void inset. It also lies within the wall's depth (every corner within two void insets of the shut leaf's extent along n). A leaf
    /// sliding out through such a face goes into the wall behind it, which hides the leaf there as a slot in the jamb would. A face further on, a fitting
    /// beside the door or a hull skin across the pocket, is not one. A face in the plane of any of the shut leaf's edges (within EDGE_FT, facing along it
    /// within 15°) is one too: the jamb or sill the leaf slides along. So is a face lying wholly inside the shut leaf's outline along t and up (within
    /// EDGE_FT): a shaped opening's sloped or chamfered jamb, which the leaf stands behind when shut, so moving on behind it shows nothing new.
    fn has(&self, t: &Tri) -> bool {
        let c = cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]));
        let l = length_hypot(&c);
        if !(l > 0.0) || dot(&c, &self.n).abs() / l >= angles().across_sin {
            return false;
        }
        if !t.iter().all(|q| dot(q, &self.n) >= self.n0 - 2.0 * VOID_INSET_FT && dot(q, &self.n) <= self.n1 + 2.0 * VOID_INSET_FT) {
            return false;
        }
        let faces = |e: &LeadingEdge, least: f64| dot(&c, &e.axis).abs() / l >= least;
        let ahead = |e: &LeadingEdge, q: &Vec3| dot(q, &e.axis) - e.at;
        self.edges.iter().any(|e| faces(e, angles().along_edge_cos) && t.iter().all(|q| (-VOID_INSET_FT..=EDGE_FT).contains(&ahead(e, q))))
            || self.sides.iter().any(|e| faces(e, angles().across_cos) && t.iter().all(|q| ahead(e, q).abs() <= EDGE_FT))
            || self.outline.iter().all(|(axis, [lo, hi])| t.iter().all(|q| dot(q, axis) >= lo - EDGE_FT && dot(q, axis) <= hi + EDGE_FT))
    }
}

/// The first of states 1-10 in which a shrunk leaf crosses an obstacle (or has a point in a tied void), what it hits there and where.
struct LeafHits<'a, 'd> {
    state: u8,
    hits: Vec<&'a Obstacle<'d>>,
    point: Vec3,
    /// Whether anyone sees it: in some state it goes more than SEEN_FT into something other than another door's open leaf. The game shows two
    /// leaves in one place only while both doors stand open, and neither stops the other or anybody.
    seen: bool,
}

/// `pocket`, for a leaf that stays in its own plane (pocket_of), passes over Hull, Room and Mesh triangles that are its pocket's jamb, head or sill.
/// Every other crossing counts, a swing's always.
fn leaf_hits<'a, 'd>(door: &Door<'d>, around: &'a Around<'d>, pocket: Option<&Pocket>) -> Result<Option<LeafHits<'a, 'd>>, SohError> {
    let Some(sweep) = sweep_of(door)? else { return Ok(None) };
    // Only the faces within the box the leaf sweeps are tried (a hull's thousands are mostly far away).
    let mut near = vec![];
    let mut faces = vec![];
    for o in around.near(&sweep.all).filter(|o| o.door != Some(door.part.id)) {
        faces.clear();
        faces_in(o.mesh, &sweep.all, &mut faces);
        let mut tris: Vec<Tri> = faces.iter().flat_map(|f| each_tri((f.mesh, f.face))).collect();
        if let Some(p) = pocket.filter(|_| o.is_wall()) {
            tris.retain(|t| !p.has(t));
        }
        if !tris.is_empty() {
            near.push((o, TriSet::new(tris)));
        }
    }
    for (state, set) in &sweep.states {
        let mut hits: Vec<&Obstacle<'_>> = vec![];
        let mut point = None;
        for (o, other) in near.iter().filter(|x| meet(&set.all, &x.1.all)) {
            let inside = || set.tris.iter().flatten().find(|q| is_inside_stored_faces(o.mesh, q)).copied();
            let Some(p) = set.crossing(other).or_else(|| if o.what == What::Doorway { inside() } else { None }) else { continue };
            if !hits.iter().any(|h| h.part.rev == o.part.rev) {
                hits.push(o);
            }
            point = point.or(Some(p));
        }
        if let Some(point) = point {
            let seen = (1..=DOOR_OPEN.0).filter_map(|k| door.mesh(k)).map(|m| TriSet::new(shrunk(m, SEEN_FT))).any(|deep| {
                near.iter().filter(|(o, other)| o.what != What::DoorOpen && meet(&deep.all, &other.all)).any(|(_, other)| deep.crossing(other).is_some())
            });
            return Ok(Some(LeafHits { state: *state, hits, point, seen }));
        }
    }
    Ok(None)
}

// ------------------------------------------------------------------ the leaf in its wall

/// The Closed mesh's faces grouped by how they move, when the Open mesh is the Closed one with every face moved rigidly in the leaf's plane (by more
/// than IN_PLANE_FT, less than IN_PLANE_FT along n): a slide or a split. Faces are matched in order and grouped by their move, not by the pieces they
/// touch, as a split's two leaves often meet in the middle. None for any other motion.
fn moved_in_plane(closed: &Mesh, open: &Mesh, f: &LeafFrame) -> Option<Vec<Vec<u32>>> {
    if open.faces() != closed.faces() {
        return None;
    }
    let mut groups: Vec<([u64; 3], Vec<u32>)> = vec![];
    let (from, to) = (closed.shape.pos.view(), open.shape.pos.view());
    for i in 0..closed.faces() {
        let (a, b) = (from.iter_of(closed.corners(i)), to.iter_of(open.corners(i)));
        if a.len() != b.len() {
            return None;
        }
        let d = sub(b.clone().next()?, a.clone().next()?);
        if !(length_hypot(&d) > IN_PLANE_FT) || !(dot(&d, &f.n).abs() < IN_PLANE_FT) {
            return None;
        }
        if !a.zip(b).all(|(q, r)| length_hypot(&sub(&sub(r, q), &d)) < 1e-4) {
            return None;
        }
        let key = d.map(|x| (js_round(x * 1e3) + 0.0).to_bits());
        match groups.iter_mut().find(|g| g.0 == key) {
            Some(g) => g.1.push(i),
            None => groups.push((key, vec![i])),
        }
    }
    Some(groups.into_iter().map(|g| g.1).collect())
}

/// For a door whose Open mesh is its Closed mesh with each group of faces moved in the leaf's plane (moved_in_plane), the first point of the open leaf's
/// mid-plane, outside the Closed leaf's box, with no wall face on both sides of it at the wall's depth: beyond the leaf's half thickness (plus
/// 0.01 ft), within two void insets of it. None when every sample has its wall, or the door doesn't move that way.
fn outside_wall(door: &Door<'_>, f: &LeafFrame, around: &Around<'_>) -> Option<Vec3> {
    let (closed, open) = (door.closed?, door.mesh(DOOR_OPEN.0)?);
    let moved = moved_in_plane(closed, open, f)?;
    // The Closed leaf's box in its frame.
    let cp = points_of(closed);
    let ([ct0, ct1], [cu0, cu1]) = (extent(&cp, &f.t), extent(&cp, &f.up));
    let mid = dot(&f.center, &f.n);
    // The samples: over each moved piece's open extent, on the mid-plane, outside the Closed box.
    let reach = |piece: &Vec<u32>| {
        let points: Vec<Vec3> = piece.iter().flat_map(|i| open.shape.pos.view().iter_of(open.corners(*i)).copied()).collect();
        // Its triangles as seen along n: a leaf with cut corners, or pieces that move together with a gap between them, leaves places in its
        // box where there is no leaf to hide.
        let flat: Vec<[Vec2; 3]> = points.as_chunks::<3>().0.iter().map(|t| t.map(|p| [dot(&p, &f.t), dot(&p, &f.up)])).collect();
        (extent(&points, &f.t), extent(&points, &f.up), flat)
    };
    let extents: Vec<_> = moved.iter().map(reach).collect();
    let area = extents.iter().fold(0.0, |n, ([t0, t1], [u0, u1], _)| n + (t1 - t0) * (u1 - u0));
    let grid = js_max(GRID_FT, (area / MAX_SAMPLES as f64).sqrt());
    let mut samples: Vec<Vec3> = vec![];
    for ([t0, t1], [u0, u1], flat) in extents {
        let nt = js_max(1.0, js_round((t1 - t0) / grid));
        let nu = js_max(1.0, js_round((u1 - u0) / grid));
        let mut i = 0.0;
        while i < nt {
            let mut j = 0.0;
            while j < nu {
                let t = t0 + ((t1 - t0) * (i + 0.5)) / nt;
                let u = u0 + ((u1 - u0) * (j + 0.5)) / nu;
                if !(t > ct0 && t < ct1 && u > cu0 && u < cu1) && samples.len() < MAX_SAMPLES && flat.iter().any(|x| holds_flat(x, &[t, u])) {
                    samples.push(add_scaled(&add_scaled(&add_scaled(&[0.0; 3], &f.t, t), &f.up, u), &f.n, mid));
                }
                j += 1.0;
            }
            i += 1.0;
        }
    }
    if samples.is_empty() {
        return None;
    }
    let near = f.thick / 2.0 + IN_PLANE_FT;
    let far = f.thick / 2.0 + 2.0 * VOID_INSET_FT;
    let b = bounds_of(&samples);
    let faces = around.wall_faces(&Bounds { min: b.min.map(|x| x - far), max: b.max.map(|x| x + far) }, is_wall);
    // Each ray meets only the faces whose boxes meet its first `far` feet: a hit beyond that fails the sample either way.
    let side = |p: &Vec3, k: f64| {
        let dir = scale(&f.n, k);
        let way = bounds_of([p, &add_scaled(p, &dir, far)]);
        let mut best: Option<(Vec3, f64)> = None;
        for x in faces.iter().filter(|x| meet(&x.box_, &way)) {
            let Some(hit) = face_intersect_ray((x.mesh, x.face), p, &dir) else { continue };
            let to = distance(&hit, p);
            if best.is_none_or(|b| b.1 > to) {
                best = Some((hit, to));
            }
        }
        best.is_some_and(|(hit, _)| {
            let dist = length_hypot(&sub(&hit, p));
            dist > near && dist < far
        })
    };
    samples.into_iter().find(|p| !(side(p, 1.0) && side(p, -1.0)))
}

/// Whether a triangle in a plane holds a point, whichever way round it is.
fn holds_flat([a, b, c]: &[Vec2; 3], p: &Vec2) -> bool {
    let turn = |a: &Vec2, b: &Vec2| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
    let w = [turn(a, b), turn(b, c), turn(c, a)];
    w.iter().all(|x| *x >= 0.0) || w.iter().all(|x| *x <= 0.0)
}

/// Whether the level ray from `p` along `dir` (z 0) passes through the box (the slab test, in x and y at p's height).
fn ray_meets_box(p: &Vec3, dir: &Vec3, b: &Bounds) -> bool {
    if p[2] < b.min[2] || p[2] > b.max[2] {
        return false;
    }
    let (mut t0, mut t1) = (0.0, f64::INFINITY);
    for k in 0..2 {
        if dir[k].abs() < 1e-12 {
            if p[k] < b.min[k] || p[k] > b.max[k] {
                return false;
            }
            continue;
        }
        let (a, c) = ((b.min[k] - p[k]) / dir[k], (b.max[k] - p[k]) / dir[k]);
        t0 = js_max(t0, js_min(a, c));
        t1 = js_min(t1, js_max(a, c));
    }
    t0 <= t1
}

/// Whether a level ray from the Closed leaf's center along ±n meets a Room or Hull face facing along n (within 15°) before the first room void it enters
/// on that side (a void it starts in, such as the door's own doorway void, doesn't count), or within UNCUT_REACH_FT when it enters none: the wall there
/// was never cut. The point of the face it meets, or None.
fn uncut_wall(f: &LeafFrame, around: &Around<'_>) -> Option<Vec3> {
    let l = hypot2(f.n[0], f.n[1]);
    if !(l > 1e-9) {
        return None;
    }
    let mut found = vec![];
    for k in [1.0, -1.0] {
        let dir = [f.n[0] / l * k, f.n[1] / l * k, 0.0];
        // From just off the center: a ray starting in a face's plane meets that face at once, inside it or not (AuScTri::IntersectRay,
        // geometry/rays.rs), and walls that touch lie in the leaf's mid-plane.
        let from = add_scaled(&f.center, &dir, OFF_CENTER_FT);
        let c = &f.center;
        let end = |k: usize, sign: f64| if dir[k].abs() < 1e-12 || dir[k] * sign < 0.0 { c[k] } else { sign * f64::INFINITY };
        let way = Bounds { min: [end(0, -1.0), end(1, -1.0), c[2]], max: [end(0, 1.0), end(1, 1.0), c[2]] };
        around.room_tree.meeting(&Box3::around(&way), &mut found);
        let mut limit = f64::INFINITY;
        for (mesh, box_) in found.iter().map(|i| &around.rooms[*i as usize]).filter(|r| ray_meets_box(c, &dir, &r.1)) {
            if (0..3).all(|k| c[k] >= box_.min[k] && c[k] <= box_.max[k]) && is_inside_stored_faces(mesh, c) {
                continue;
            }
            if let Some(hit) = find_nearest_face(mesh, &from, &dir) {
                limit = js_min(limit, dot(&sub(&hit.loc, c), &dir));
            }
        }
        if limit == f64::INFINITY {
            limit = UNCUT_REACH_FT;
        }
        let reach = add_scaled(c, &dir, limit);
        let mut b = bounds_of([c, &reach]);
        (b.min[2], b.max[2]) = (c[2], c[2]);
        let mut across = around.wall_faces(&b, |ty| matches!(ty, ROOM | HULL));
        across.retain(|x| dot(&face_normal((x.mesh, x.face)), &dir).abs() >= angles().across_cos);
        if let Some(hit) = nearest_hit(&across, &from, &dir).filter(|hit| dot(&sub(hit, c), &dir) < limit) {
            return Some(hit);
        }
    }
    None
}

// ------------------------------------------------------------------ the problems

const EDIT_MOTION: &str = "Rebuild the door's motion: Moving Parts › Edit Motion, or make_door with the door's id.";

/// The kinds the checks don't read: they read doors, walls, the voids and walk paths tied to a door, and stations.
const NOT_READ: [Kind; 9] = [Kind::Window, Kind::Gear, Kind::Lift, Kind::Barrier, Kind::Zone, Kind::Crew, Kind::Turret, Kind::Light, Kind::Other];

/// The door checks (see the file header and the catalogue's 'play:' rows), for every live door that isn't a lift door.
pub fn door_motion_diagnostics(d: &Arc<Design>) -> Result<Vec<Problem>, SohError> {
    static KEPT: Kept<Arc<[Problem]>> = Kept::new(4);
    let out = KEPT.get_or(WHOLE, changed(d, &NOT_READ), || {
        let mut ties = ties_by_door(d);
        let mut doors = vec![];
        for p in live_of(d, &[DOOR]) {
            doors.extend(read_door(p, ties.remove(&p.id).unwrap_or_default())?.filter(|r| !matches!(r.body.access, DOOR_LIFT | DOOR_HULL_LIFT)));
        }
        let mut out = vec![];
        if !doors.is_empty() {
            let around = Around::new(d, &doors);
            for door in &doors {
                guarded(|| check_door(door, &around, &mut out), ())?;
            }
        }
        Ok(out.into())
    })?;
    Ok(out.to_vec())
}

fn check_door(door: &Door<'_>, around: &Around<'_>, out: &mut Vec<Problem>) -> Result<(), SohError> {
    use Severity::{Note, Warning};
    let id = door.part.id;
    let b = door.body;
    let decor = is_decor_access(b.access);
    let mark = door.closed.map_or_else(|| door.switches_drawn()[0], |m| middle(m.shape.pos.view().iter()));
    state_problems(door, &mark, out);

    let f = door.frame()?;
    // A leaf moved along its own plane out of the wall's cavity.
    if let Some(p) = f.as_ref().and_then(|f| outside_wall(door, f, around)) {
        out.push(told(
            "door-leaf-outside-wall",
            Note,
            format!("Door {id} slides out of its wall."),
            format!(
                "Open, door {id}'s leaf at {} has no wall face on both sides of it, so it slides out across a room or along a wall's face \
                 instead of into a pocket. An open leaf on a wall's face reads as a missing back side.",
                at(&p)
            ),
            "Give the wall a pocket for the leaf (two faces, one each side of it), or change the door's motion: Moving Parts › Edit Motion, or make_door with the door's id.",
            &[id],
            vec![p],
        ));
    }

    // A moving leaf passing through something.
    let pocket = f.as_ref().and_then(|f| pocket_of(door, f));
    if let Some(hit) = leaf_hits(door, around, pocket.as_ref())? {
        let pct = js_round((f64::from(hit.state) / f64::from(DOOR_OPEN.0)) * 100.0);
        let names = list(&hit.hits.iter().map(|o| o.name()).collect::<Vec<_>>());
        out.push(told(
            "door-leaf-hits",
            if hit.seen { Warning } else { Note },
            format!("Door {id} passes through {names} at {pct}% open."),
            format!(
                "In state {} ({pct}% open), door {id}'s leaf passes through {names}. The game moves a door's leaf without \
                 stopping it, so it is drawn through whatever is in its way.",
                hit.state
            ),
            "Change the door's motion (Moving Parts › Edit Motion, or make_door with the door's id), or move what it passes through.",
            &once_each([id].into_iter().chain(hit.hits.iter().map(|o| o.part.id))),
            vec![hit.point],
        ).weighing(if hit.seen { Weight::Shows } else { Weight::Detail }));
    }

    // A door in a wall nobody cut.
    let open_room_void = door.tied.iter().any(|t| t.part.ty == ROOM_VOID && t.state == DOOR_OPEN);
    let upright = f.as_ref().filter(|f| !f.level && !decor);
    if let Some(p) = upright.filter(|_| open_room_void).and_then(|f| uncut_wall(f, around)) {
        out.push(told(
            "door-wall-uncut",
            Warning,
            format!("Door {id} stands in a wall with no opening."),
            format!(
                "A wall face at {} stands across door {id}'s way between the door and the room in front, so its doorway void and walk path \
                 run through what looks like solid wall.",
                at(&p)
            ),
            "Cut the opening in the wall (adding a door between rooms cuts one), or move the door to an opening.",
            &[id],
            vec![p],
        ));
    }

    // Too narrow or too low for its kind.
    if let Some(f) = upright {
        out.extend(narrow_note(id, b.access, f, mark));
    }

    // Switches the game puts somewhere odd (AuScDoor::DoorOpLocs, OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:11820-11847; the automatic
    // close measures from them, OpenShoresMain@ae5f268 src/lib/atom/entities/vehicles/dasc.cpp:12088-12100).
    if !decor {
        out.extend(switch_problem(door, f.as_ref(), mark));
        out.extend(upright.and_then(|f| far_switches(door, f, mark)));
    }
    Ok(())
}

/// Empty and missing stored states.
fn state_problems(door: &Door<'_>, mark: &Vec3, out: &mut Vec<Problem>) {
    use Severity::{Note, Warning};
    let id = door.part.id;
    let mut tell = |name, severity, title, detail, fix: &str| out.push(told(name, severity, title, detail, fix, &[id], vec![*mark]));
    let open = DOOR_OPEN.0;
    // Empty stored states 0-10: counted as there, drawn as nothing (AuScDoor::AddState stores a new state empty, OpenShoresMain@ae5f268
    // src/lib/data/designs/auscparts.cpp:11521-11533).
    let empty: Vec<u8> = (0..=open).filter(|s| door.mesh(*s).is_some_and(|m| m.faces() == 0)).collect();
    if empty.contains(&DOOR_CLOSED.0) {
        tell(
            "door-state-empty",
            Warning,
            format!("Door {id} can't be seen when shut."),
            format!("Door {id} stores its Closed state with no faces, so the game draws nothing where the shut door is."),
            EDIT_MOTION,
        );
    } else if empty.iter().any(|s| *s != open) {
        let named = if let [one] = empty[..] { format!("state {one}") } else { format!("states {}", list(&empty)) };
        // For a state on the way that draws nothing the game draws the one before it (DaSc::RenderDoorVAOs, OpenShoresMain@063e763
        // src/lib/atom/entities/vehicles/dasc.cpp:13768-13784, and 13872-13886 for the doors in rooms).
        tell(
            "door-state-empty",
            Note,
            format!("Door {id} stores {named} with no faces."),
            format!("The game draws nothing for such a state and shows the one before it instead, so door {id} stands still for that moment of its way."),
            EDIT_MOTION,
        );
    } else if !empty.is_empty() {
        // Only Open empty: the game's own stock door (its designer's Make Door leaves Open empty), which vanishes when open.
        tell(
            "door-state-empty",
            Note,
            format!("Door {id} vanishes when open: state 10 is empty."),
            format!(
                "Door {id} stores its Open state (10) with no faces, as the game's designer leaves a door it makes. The game draws \
                 nothing for it, so the door disappears while it is open."
            ),
            "To show the leaf open, give the door its motion: Moving Parts › Edit Motion, or make_door with the door's id.",
        );
    }

    // Missing states between Closed and Open: the client steps through stored states only (OpenShoresMain@063e763
    // src/lib/atom/entities/vehicles/dasc.cpp:17553-17581), and shows the one before for a state that has nothing to draw (13768-13784). So
    // a door with some of them moves in bigger steps, and that is all.
    if door.mesh(DOOR_CLOSED.0).is_none() || door.mesh(open).is_none() {
        return;
    }
    let missing: Vec<u8> = (1..open).filter(|s| door.mesh(*s).is_none()).collect();
    let all = missing.len() == usize::from(open) - 1;
    // A door whose Open state is empty vanishes rather than snaps (door-state-empty says so): no snap note for it.
    if all && !empty.contains(&open) {
        tell(
            "door-states-missing",
            Note,
            format!("Door {id} snaps open and shut."),
            format!(
                "Door {id} stores only Closed and Open, so the game shows it one way and then the other with nothing between, as most doors \
                 made in the game's designer do."
            ),
            "To show it moving, give it states 1 to 9: Moving Parts › Edit Motion, or make_door with the door's id.",
        );
    } else if !missing.is_empty() && !all {
        let named = if let [one] = missing[..] { format!("state {one} is") } else { format!("states {} are", list(&missing)) };
        tell(
            "door-states-missing",
            Note,
            format!("Door {id} moves in bigger steps: {named} missing."),
            format!("Door {id} stores some of states 1 to 9 but not {}. The game goes from one stored state to the next, so the door moves faster and less smoothly.", list(&missing)),
            EDIT_MOTION,
        );
    }
}

fn narrow_note(id: PartId, access: u8, f: &LeafFrame, mark: Vec3) -> Option<Problem> {
    let (preset, kind) = if access == DOOR_HULL { (DoorPreset::Hatch, "a hatch") } else { (DoorPreset::Interior, "an interior door") };
    let s = door_shortfall(&DoorShortfallSize { width_ft: f.width, height_ft: f.height }, &preset);
    let mut why = vec![];
    if s.narrow {
        why.push(format!("{} in wide, narrower than the {} in {kind} is play-tested at", inches(f.width), inches(preset_size(preset).width_ft)));
    }
    if s.low {
        why.push(format!("{} in high, lower than 2 m ({} in)", inches(f.height), inches(DOOR_MIN_HEIGHT_FT)));
    }
    (!why.is_empty()).then(|| {
        told(
            "door-narrow",
            Severity::Note,
            format!("Door {id} is {}{}.", if s.narrow { "narrow" } else { "low" }, if s.narrow && s.low { " and low" } else { "" }),
            format!("Door {id} is {}. Crew may get stuck in it. The play-tested sizes are 40 by 80 in for a hatch and 38 by 80 in for an interior door.", why.join(", and ")),
            DOOR_NARROW_FIX,
            &[id],
            vec![mark],
        )
    })
}

/// How high over a floor a body's middle is.
const MIDDLE_FT: f64 = 3.0;

/// An automatic door opens when someone moves within 2 m of one of its switches (AuDoorStateHash::OpenAutomaticDoors, OpenShoresMain@063e763
/// src/lib/data/designs/auscreporthelpers.cpp:724-750, asked with 2 m at src/lib/atom/entities/vehicles/dasc.cpp:7421-7434).
const OPENS_WITHIN_FT: f64 = 2.0 * FEET_PER_METER;

/// An automatic door that nobody opens by walking straight up to it: both its switches are further than that from the whole way to its middle.
fn far_switches(door: &Door<'_>, f: &LeafFrame, mark: Vec3) -> Option<Problem> {
    let ([Some(_), Some(_)], DOOR_AUTOMATIC) = (door.switches(), door.body.access) else { return None };
    let mut middle = f.center;
    middle[2] += js_min(MIDDLE_FT, f.height / 2.0) - f.height / 2.0;
    let switches = door.switches_drawn();
    let nearest = switches.iter().map(|s| {
        // The way through: a line along n, 6 ft to each side.
        let along = dot(&sub(s, &middle), &f.n).clamp(-6.0, 6.0);
        distance(s, &add_scaled(&middle, &f.n, along))
    });
    let nearest = nearest.fold(f64::INFINITY, f64::min);
    let id = door.part.id;
    (nearest > OPENS_WITHIN_FT).then(|| {
        told(
            "door-switch-far",
            Severity::Warning,
            format!("Door {id} doesn't open by itself: its switches are too far from the way through."),
            format!("An automatic door opens for someone within 2 m of one of its switches. Door {id}'s nearer one is {} in from the way straight through it.", inches(nearest)),
            "Move a switch nearer to the middle of the doorway.",
            &[id],
            [mark].into_iter().chain(switches).collect(),
        )
        .by(nearest)
    })
}

fn switch_problem(door: &Door<'_>, f: Option<&LeafFrame>, mark: Vec3) -> Option<Problem> {
    let id = door.part.id;
    let (unset, set) = match door.switches() {
        [Some(_), Some(_)] => return None,
        // The middle of the leaf is as good a place as any while someone standing at the door reaches it: every door the game's designer
        // makes has its switches there.
        [None, None] if f.is_some_and(|f| f.level || f.height / 2.0 - MIDDLE_FT <= SWITCH_REACH_FT) => return None,
        [None, None] => {
            return Some(told(
                "door-switch-unset",
                Severity::Note,
                format!("Door {id} has no switches set."),
                format!("Door {id}'s switches are unset, so the game puts both at the middle of its Closed mesh, {}, more than 3 m over anyone standing at the door.", at(&mark)),
                "Set a switch on each side of the door at hand height.",
                &[id],
                vec![mark],
            ))
        }
        [None, Some(p)] => ("first", p),
        [Some(p), None] => ("second", p),
    };
    Some(told(
        "door-switch-origin",
        Severity::Warning,
        format!("Door {id}'s {unset} switch is at the ship's origin."),
        format!(
            "Door {id} has one switch set and one unset. The game leaves the unset one at the ship's origin, (0.0, 0.0, 0.0), usually out of \
             reach, and the door's automatic close also measures from it."
        ),
        "Set the other switch on its side of the door at hand height.",
        &[id],
        vec![[0.0; 3], set],
    ))
}
