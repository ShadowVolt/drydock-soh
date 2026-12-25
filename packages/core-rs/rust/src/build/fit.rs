// SPDX-License-Identifier: MIT
//! Whether a design's rooms fit inside its hull (build/fit.ts): each room's corners against the hull's skin, its headroom
//! and its doors against the builders' clearances, and the scale that would clear every shortfall.

use crate::build::clearances::clearances_ft::{DOOR_MIN_HEIGHT_FT, DOOR_MIN_WIDTH_FT, HEADROOM_FT, VOID_CEILING_INSET_FT, VOID_FLOOR_INSET_FT, VOID_MIN_THICKNESS_FT};
use crate::build::rooms::{group_text, is_tied, list_mesh};
use crate::checks::diagnostics_collision::{door_of, mesh_walls, room_void_rooms, PAST_WALL_TOLERANCE_FT};
use crate::format::errors::guarded;
use crate::format::part_types::{DOOR, HULL, MESH, ROOM, WINDOW};
use crate::format::parts::{Part, PartKind};
use crate::geometry::obstruction::live_parts;
use crate::geometry::rasterise::state_faces;
use crate::geometry::walls::{build_skin, mesh_walled_voids, skin_box_dist, skin_of_faces, skin_segment_hits, skin_winding, skin_within, MeshWalls, Skin, EXACT_BAND};
use crate::js::jsmath::hypot2;
use crate::js::jsnum::{js_max, js_min, js_round, to_js_string};
use crate::js::map::JsMap;
use crate::mesh::Mesh;
use crate::model::state_parts::DOOR_CLOSED;
use crate::vec3::{box_of, Bounds};
use std::collections::HashSet;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::planned::Makers;
use crate::vec3::Vec3;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

#[derive(Clone)]
pub struct RoomFit {
    pub room_id: PartId,
    /// The room's group name, or "Room `<id>`" when it has none.
    pub name: String,
    /// The room's vertices outside the hull, each once, in face order (the set must stay inside).
    pub outside_hull: Vec<Vec3>,
    /// The room's headroom: the tallest of its own room voids (each measured at its tallest floor-to-top column, the height the low-headroom check measures), so a low nook beside the room's main void (a bunk alcove, a crawlway) doesn't ...
    pub headroom_ft: f64,
    /// How far headroomFt is under CLEARANCES.headroomFt; 0 when it isn't (or can't be measured).
    pub headroom_short_ft: f64,
    /// Clearances under the builders' minimums, e.g.
    pub tight: Vec<String>,
    /// Only for a room walled by Mesh parts, with no Room part (geometry/walls.ts meshWalls): its wall parts, in part order (roomId is its first Mesh wall), and its room voids.
    pub walls: Option<Vec<PartId>>,
    pub voids: Option<Vec<PartId>>,
}

#[derive(Clone)]
pub struct FitReport {
    pub rooms: Vec<RoomFit>,
    /// Every room vertex inside the hull, and no headroom shortfall or tight clearance.
    pub fits: bool,
    /// The smallest uniform scale (at least 1, rounded up to 4 decimals) that clears every headroom shortfall and tight clearance; null when the design fits.
    pub scale_to_fit: Option<f64>,
}

/// The fit report of `d` (see FitReport).
pub fn fit_report(d: &Arc<Design>) -> Result<FitReport, SohError> {
    let live = live_parts(d);
    let mut voids_of: JsMap<PartId, Vec<Arc<Part>>> = JsMap::new();
    for r in room_void_rooms(d)? {
        // A doorway void is tied to its door.
        if !is_tied(&r.void_part) {
            voids_of.get_or_set(r.room.id, Vec::new).push(r.void_part);
        }
    }
    let mut doors = vec![];
    for p in live.iter().filter(|p| p.ty == DOOR) {
        doors.extend(measure_door(p)?);
    }
    let mut m = Measuring { doors, scale: 1.0, fits: true };
    let mut rooms = vec![];
    for (room, faces) in live.iter().filter(|p| p.ty == ROOM).filter_map(|p| Some((p, list_mesh(p).filter(|m| m.faces() > 0)?))) {
        let voids: Vec<&Arc<Mesh>> = voids_of.get(&room.id).into_iter().flatten().filter_map(|v| list_mesh(v)).collect();
        let outside = unique_vertices(faces).into_iter().filter(|v| !inside_hull_skin(d, v, false)).collect();
        let group = group_text(room);
        let name = if group.is_empty() { format!("Room {}", room.id) } else { group };
        rooms.push(m.measure(room.id, name, outside, &voids, Some(faces), box_of(faces.shape.pos.view().iter())));
    }
    // Rooms walled by Mesh parts, with no Room part: one per set of walls, after the Room parts. Their Mesh walls are skin, as
    // every Mesh part is, and may close the hull themselves (a dome's floor), so their own vertices can't be tested against it:
    // their voids' corners are.
    let mut groups: JsMap<Vec<PartId>, Vec<MeshWalls>> = JsMap::new();
    for w in if mesh_walls().enabled { mesh_walled_voids(d) } else { vec![] } {
        if !is_tied(&w.shell.part) {
            groups.get_or_set(w.parts.iter().map(|p| p.id).collect(), Vec::new).push(w);
        }
    }
    for (walls, ms) in groups.into_entries() {
        let Some(room_id) = ms[0].parts.iter().find(|p| p.ty == MESH).map(|p| p.id) else { continue };
        let outside = ms.iter().flat_map(|w| &w.shell.vertices).filter(|v| !inside_hull_skin(d, v, false)).copied().collect();
        let voids: Vec<&Arc<Mesh>> = ms.iter().map(|w| &w.shell.faces).collect();
        let name = ms.iter().map(|w| group_text(&w.shell.part)).find(|g| !g.is_empty()).unwrap_or_else(|| format!("Mesh room {room_id}"));
        let around = box_of(voids.iter().flat_map(|v| v.shape.pos.view().iter()));
        let r = m.measure(room_id, name, outside, &voids, None, around);
        rooms.push(RoomFit { walls: Some(walls), voids: Some(ms.iter().map(|w| w.shell.part.id).collect()), ..r });
    }
    // Rounded up to 4 decimals; the small offset keeps an exact ratio (2.8/2.5 is 1.1200000000000001 in doubles) from rounding
    // up a step, so the scale can fall short by at most ~1e-10, which SHORT_TOL_FT absorbs.
    let scale_to_fit = (!m.fits).then(|| js_max(1.0, (m.scale * 1e4 - 1e-6).ceil() / 1e4));
    Ok(FitReport { rooms, fits: m.fits, scale_to_fit })
}

/// A room vertex this close to the hull's skin is on it, so inside: the checks' tolerance for a void corner past its
/// room's wall (PAST_WALL_TOLERANCE_FT, 0.25 ft). Canon rooms built flush with the hull stand up to 0.02 ft past it
/// (Atlantis's Sick Bay and Captain's Lounge), from rounding far from the origin.
const ON_SKIN_FT: f64 = PAST_WALL_TOLERANCE_FT;
/// A column shorter than this is a plate, not a room: the collision checks' ROOM_MIN_THICKNESS_FT.
const MIN_COLUMN_FT: f64 = VOID_MIN_THICKNESS_FT;
/// Shortfalls this small are rounding (positions are stored as 32-bit floats), not short.
const SHORT_TOL_FT: f64 = 1e-3;

/// What the rooms measured so far come to.
struct Measuring {
    doors: Vec<WallDoor>,
    scale: f64,
    fits: bool,
}

impl Measuring {
    /// One room's fit: its vertices outside the hull, its headroom (the tallest of its voids' columns, or, with none, its
    /// own shell's less the insets a void would stand in by, which don't scale: its void clears the minimum once the room
    /// is (minimum + insets) high), and the doors within 1 ft of its box that are too small (both rooms of a door between
    /// two, the one room of a hull door). Raises the scale and clears fits as it finds shortfalls.
    fn measure(&mut self, room_id: PartId, name: String, outside: Vec<Vec3>, voids: &[&Arc<Mesh>], shell: Option<&Arc<Mesh>>, around: Option<Bounds>) -> RoomFit {
        let heights: Vec<f64> = voids.iter().map(|v| tallest_column(v)).filter(|h| !h.is_nan()).collect();
        let insets = if heights.is_empty() { VOID_FLOOR_INSET_FT + VOID_CEILING_INSET_FT } else { 0.0 };
        let headroom_ft = if heights.is_empty() { shell.map_or(f64::NAN, |s| tallest_column(s)) - insets } else { heights.iter().fold(f64::NEG_INFINITY, |m, h| js_max(m, *h)) };
        let short = HEADROOM_FT - headroom_ft;
        let headroom_short_ft = if short > SHORT_TOL_FT { short } else { 0.0 };
        if headroom_short_ft > 0.0 {
            self.scale = js_max(self.scale, (HEADROOM_FT + insets) / (headroom_ft + insets));
        }
        let mut tight = vec![];
        for door in &self.doors {
            if !around.as_ref().is_some_and(|b| (0..3).all(|k| door.middle[k] >= b.min[k] - 1.0 && door.middle[k] <= b.max[k] + 1.0)) {
                continue;
            }
            for (size, least, how) in [(door.width, DOOR_MIN_WIDTH_FT, "narrower"), (door.height, DOOR_MIN_HEIGHT_FT, "lower")] {
                if size < least - SHORT_TOL_FT {
                    tight.push(format!("door {} {how} than {} ft ({} ft)", door.id, hundredths(least), hundredths(size)));
                    self.scale = js_max(self.scale, least / size);
                }
            }
        }
        if !outside.is_empty() || headroom_short_ft > 0.0 || !tight.is_empty() {
            self.fits = false;
        }
        RoomFit { room_id, name, outside_hull: outside, headroom_ft, headroom_short_ft, tight, walls: None, voids: None }
    }
}

fn hundredths(x: f64) -> String {
    to_js_string(js_round(x * 100.0) / 100.0)
}

// ------------------------------------------------------------------ the rooms

/// Each corner's place once, in face order.
fn unique_vertices(m: &Mesh) -> Vec<Vec3> {
    let mut seen = HashSet::new();
    // By value, so 0 and -0 are one place.
    m.shape.pos.view().iter().filter(|p| seen.insert(p.map(|x| (x + 0.0).to_bits()))).copied().collect()
}

/// The tallest of a shell's vertical columns: the height between the lowest and highest faces a vertical line crosses,
/// along lines through the middle of its vertices (in plan) and through each vertex pulled a tenth of the way towards it,
/// so a sloped ceiling is measured where it is highest. NaN when no line crosses two faces at least MIN_COLUMN_FT apart.
fn tallest_column(faces: &Mesh) -> f64 {
    let vs = unique_vertices(faces);
    let mut best = f64::NAN;
    if vs.is_empty() {
        return best;
    }
    let n = vs.len() as f64;
    let cx = vs.iter().fold(0.0, |s, v| s + v[0]) / n;
    let cy = vs.iter().fold(0.0, |s, v| s + v[1]) / n;
    let near = vs.iter().map(|v| [v[0] + (cx - v[0]) * 0.1, v[1] + (cy - v[1]) * 0.1]);
    for [x, y] in std::iter::once([cx, cy]).chain(near) {
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for z in faces.shape.pos.view().tris().filter_map(|t| vertical_hit(t, x, y)) {
            lo = js_min(lo, z);
            hi = js_max(hi, z);
        }
        if hi - lo >= MIN_COLUMN_FT && (best.is_nan() || hi - lo > best) {
            best = hi - lo;
        }
    }
    best
}

/// Where the vertical line through (x, y) crosses triangle abc, or None when it misses or the triangle is upright.
fn vertical_hit([a, b, c]: [&Vec3; 3], x: f64, y: f64) -> Option<f64> {
    let det = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
    if det.abs() < 1e-12 {
        return None;
    }
    let u = ((x - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (y - a[1])) / det;
    let v = ((b[0] - a[0]) * (y - a[1]) - (x - a[0]) * (b[1] - a[1])) / det;
    if u < -1e-9 || v < -1e-9 || u + v > 1.0 + 1e-9 {
        return None;
    }
    Some(a[2] + u * (b[2] - a[2]) + v * (c[2] - a[2]))
}

// ------------------------------------------------------------------ the doors

struct WallDoor {
    id: PartId,
    /// The middle of its Closed mesh.
    middle: Vec3,
    /// Across the opening: the Closed mesh's extent level and along the slab.
    width: f64,
    height: f64,
}

/// A door whose Closed slab stands upright (checks/diagnostics_collision.rs door_of), with its size; None otherwise.
fn measure_door(p: &Arc<Part>) -> Result<Option<WallDoor>, SohError> {
    let Some(info) = door_of(p)? else { return Ok(None) };
    let Some(n) = info.opening.as_ref().map(|o| o.normal).filter(|n| n[2].abs() < 0.5) else { return Ok(None) };
    let Some(faces) = guarded(|| state_faces(p, DOOR_CLOSED), None)?.filter(|m| m.faces() > 0) else { return Ok(None) };
    let h = hypot2(n[0], n[1]);
    let across = [-n[1] / h, n[0] / h];
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for v in faces.shape.pos.view().iter() {
        let s = v[0] * across[0] + v[1] * across[1];
        lo = js_min(lo, s);
        hi = js_max(hi, s);
    }
    let Bounds { min, max } = info.box_;
    Ok(Some(WallDoor { id: p.id, middle: std::array::from_fn(|k| (min[k] + max[k]) / 2.0), width: hi - lo, height: max[2] - min[2] }))
}

// ------------------------------------------------------------------ the hull's skin

/// A skin part's winding-number tree (geometry/walls.rs Skin): a door's Closed mesh, another part's own faces.
fn skin_of(p: &Arc<Part>) -> Option<Skin> {
    if ![HULL, WINDOW, DOOR, MESH].contains(&p.ty) {
        return None;
    }
    let make = || {
        if p.ty == DOOR {
            let faces = if p.kind() == PartKind::State { state_faces(p, DOOR_CLOSED).ok().flatten() } else { None };
            build_skin(&faces.filter(|m| m.faces() > 0)?)
        } else {
            skin_of_faces(list_mesh(p).filter(|m| m.faces() > 0)?)
        }
    };
    p.memo.get_or_init(Box::default).fit_skin.get_or_init(make).clone()
}

/// The skin parts of `d` (see fit_report).
fn skin_parts(d: &Arc<Design>) -> &[Skin] {
    d.parts.memo().fit_skins.get_or_init(|| live_parts(d).iter().filter_map(skin_of).collect())
}

/// The skin of `d` about `p` (see fitReport): whether `p` is on it (within ON_SKIN_FT of its faces) and its summed
/// winding number (each part's as a magnitude, over the parts whose box is within ON_SKIN_FT of `p`). `exact` sums every
/// triangle's solid angle, with no far-field approximation and no early stop.
pub fn hull_skin_winding(d: &Arc<Design>, p: &Vec3, exact: bool) -> (bool, f64) {
    let near: Vec<&Skin> = skin_parts(d).iter().filter(|s| skin_box_dist(s, 0, p) <= ON_SKIN_FT).collect();
    if near.iter().any(|s| skin_within(s, p, ON_SKIN_FT)) {
        return (true, f64::NAN);
    }
    let mut w = 0.0;
    for s in near {
        w += skin_winding(s, p, exact).abs();
        // Far enough over one half that the approximation can't have tipped it.
        if !exact && w >= 0.5 + EXACT_BAND {
            return (false, w);
        }
    }
    if !exact && (w - 0.5).abs() < EXACT_BAND {
        return hull_skin_winding(d, p, true);
    }
    (false, w)
}

/// Whether the hull stands round `p` on every side: a hull part with an inner skin of its own (Shell makes one) winds to nothing in
/// its hollow, where the rooms are.
pub fn closed_in_by_hull(d: &Arc<Design>, p: &Vec3) -> bool {
    const FAR_FT: f64 = 20_000.0;
    let hulls: Vec<Skin> = live_parts(d).iter().filter(|x| x.ty == HULL).filter_map(skin_of).collect();
    (0..6).all(|i| {
        let mut to = *p;
        to[i / 2] += if i % 2 == 0 { FAR_FT } else { -FAR_FT };
        hulls.iter().any(|s| {
            let mut hit = false;
            skin_segment_hits(s, p, &to, true, |_, _| hit = true);
            hit
        })
    })
}

/// Whether `p` is inside the skin of `d`: on it, or a summed winding number of at least one half (see fitReport). `exact`
/// uses the exact winding number throughout; the default is exact within EXACT_BAND of one half.
pub fn inside_hull_skin(d: &Arc<Design>, p: &Vec3, exact: bool) -> bool {
    let (on, w) = hull_skin_winding(d, p, exact);
    on || w >= 0.5
}
