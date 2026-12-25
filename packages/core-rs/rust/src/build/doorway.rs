// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! What a door stands between (build/doorway.ts): the room voids or the hull on its two sides, the doorway and hull voids and
//! the walk path that join them, and where its switches go.

use crate::build::clearances::clearances_ft::{DOORWAY_INSET_FT, HULL_DOOR_OUTSIDE_FT, PATH_HEIGHT_FT, SWITCH_HEIGHT_FT, VOID_FLOOR_INSET_FT, VOID_OVERLAP_FT};
use crate::build::rooms::{list_mesh, num_setting, room_voids_of};
use crate::build::shapes::{faces_from_polygons, MIN_EDGE_FT};
use crate::format::part_types::{DOOR, HULL, MESH, ROOM, ROOM_VOID};
use crate::geometry::obstruction::{is_inside_hull, live_parts, obstruction_model};
use crate::geometry::rasterise::tri_normal;
use crate::geometry::rays::{face_normal, find_nearest_face};
use crate::geometry::state::flight_state;
use crate::geometry::voids::is_inside_faces;
use crate::js::jsmath::{hypot2, hypot3};
use crate::js::jsnum::{js_max, js_min, to_fixed, to_js_string};
use crate::mesh::MeshBuilder;
use crate::vec3::{add_scaled, box_of, dot, sub};
use crate::companion::DoorSide as CompanionDoorSide;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::{Part, PartId};
use crate::geometry::leaf_frame::LeafFrame;
use crate::mesh::Mesh;
use crate::planned::Makers;
use crate::vec3::{Moved, Vec3};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// How high above the floor a walk path through a door runs.
pub fn path_up_ft() -> f64 {
    VOID_FLOOR_INSET_FT + PATH_HEIGHT_FT
}

/// A door's level frame.
#[derive(Clone)]
pub struct WallFrame {
    pub o: Vec3,
    pub n: Vec3,
    pub t: Vec3,
}

/// A void a ray meets: the part, its faces, and how far along the ray it begins and ends, in feet.
#[derive(Clone)]
pub struct Reach {
    pub part: Arc<Part>,
    pub faces: Arc<Mesh>,
    pub entry: f64,
    pub exit: f64,
}

#[derive(Clone)]
pub struct PathEndInR {
    pub entry: f64,
    pub exit: f64,
}

/// One side of a door for readAcross: its room voids, where along n its rays start, and which way they run.
#[derive(Clone)]
pub struct AcrossSide {
    pub voids: Vec<Arc<Part>>,
    pub s0: f64,
    pub dir: f64,
    /// The farthest a void may begin along the ray and still count, in feet; no limit when left out.
    pub reach: Option<f64>,
}

#[derive(Clone)]
pub struct ReadAcrossResult {
    pub u: f64,
    pub reaches: Vec<Reach>,
}

/// What lies on one side of a door.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum FoundSide {
    /// A void, and how far from the door's plane its near and far faces are.
    Void { void: PartId, entry: f64, exit: f64 },
    /// The outside, through a hull whose skin is this far away.
    Outside { hull: PartId, skin: f64 },
}

#[derive(Clone)]
pub struct DoorSidesResult {
    pub sides: Sides,
    pub uncut_wall: bool,
}

#[derive(Clone)]
pub struct DoorwayHelpers {
    pub floor: f64,
    pub doorway_void: Arc<Mesh>,
    pub hull_void: Option<Arc<Mesh>>,
    pub path: Moved,
}

#[derive(Clone)]
pub struct SolidsNearF {
    pub center: Vec3,
}

/// A wall's level frame: `plane` is a point on it, `n` its level unit normal.
pub fn frame_of(plane: &Vec3, n: &Vec3) -> WallFrame {
    WallFrame { o: [plane[0], plane[1], 0.0], n: *n, t: [-n[1], n[0], 0.0] }
}

/// How far along the wall a point is.
pub fn u_of(f: &WallFrame, p: &Vec3) -> f64 {
    dot(&sub(p, &f.o), &f.t)
}

/// How far across the wall, along its normal, a point is.
pub fn s_of(f: &WallFrame, p: &Vec3) -> f64 {
    dot(&sub(p, &f.o), &f.n)
}

/// The point `u` along the wall, `v` high and `s` across it.
pub fn at(f: &WallFrame, u: f64, v: f64, s: f64) -> Vec3 {
    [f.o[0] + u * f.t[0] + s * f.n[0], f.o[1] + u * f.t[1] + s * f.n[1], v]
}

/// The tops of a room void in front of a door, read at its edge and CLEARANCES.voidOverlapFt in (or near its far side, when nearer), just over the floor `v0`, at `u` along the frame; `s0` is where `dir` (±1, along n) starts counting.
pub fn void_tops(f: &WallFrame, r: &Reach, u: f64, v0: f64, s0: f64, dir: f64) -> Option<Vec<f64>> {
    [r.entry + 1e-3, js_min(r.entry + VOID_OVERLAP_FT, r.exit - 1e-3)].iter().map(|k| top_above(&r.faces, &at(f, u, v0 + 1e-3, s0 + dir * k))).collect()
}

/// A box from u0 to u1 along the wall, v0 to `top` high, s0 to s1 across it, as faces seen from outside (a doorway or hull void).
pub fn slab_faces(f: &WallFrame, ua: f64, ub: f64, v0: f64, top: f64, s0: f64, s1: f64, what: &str) -> Result<Arc<Mesh>, SohError> {
    let lo = [at(f, ua, v0, s0), at(f, ub, v0, s0), at(f, ub, v0, s1), at(f, ua, v0, s1)];
    let hi = lo.map(|q| [q[0], q[1], top]);
    let mut polys: Vec<Vec<Vec3>> = vec![lo.to_vec(), hi.iter().rev().copied().collect()];
    polys.extend((0..4).map(|i| vec![lo[i], hi[i], hi[(i + 1) % 4], lo[(i + 1) % 4]]));
    let mean = |ps: &mut dyn Iterator<Item = &Vec3>, n: f64| -> Vec3 { ps.fold([0.0; 3], |s, q| [s[0] + q[0], s[1] + q[1], s[2] + q[2]]).map(|x| x / n) };
    // Each counter-clockwise seen from outside the box.
    let cz = mean(&mut lo.iter().chain(&hi), 8.0);
    for poly in &mut polys {
        let nn = tri_normal(&[poly[0], poly[1], poly[2]]); // against counter-clockwise
        let m = mean(&mut poly.iter(), poly.len() as f64);
        if dot(&nn, &sub(&m, &cz)) > 0.0 {
            poly.reverse();
        }
    }
    faces_from_polygons(&polys, Some(what))
}

/// Where a walk path through a door ends in a room void, along the ray that met it.
pub fn path_end_in(r: &PathEndInR) -> f64 {
    js_min(r.entry + 2.0 * VOID_OVERLAP_FT, (r.entry + r.exit) / 2.0)
}

/// Where along the wall a ray across it meets a room void on every side given, and those voids.
pub fn read_across(f: &WallFrame, uc: f64, half: f64, v: f64, sides: &[AcrossSide]) -> Option<ReadAcrossResult> {
    let ray = |s: &AcrossSide, u: f64, voids: &[Arc<Part>]| void_ahead(voids, &at(f, u, v, s.s0), &[s.dir * f.n[0], s.dir * f.n[1], 0.0]).filter(|r| s.reach.is_none_or(|m| r.entry <= m));
    let all = |u: f64| sides.iter().map(|s| ray(s, u, &s.voids)).collect::<Option<Vec<Reach>>>();
    if let Some(reaches) = all(uc) {
        return Some(ReadAcrossResult { u: uc, reaches });
    }
    let inner = half - DOORWAY_INSET_FT;
    if inner.is_nan() || inner <= 0.0 {
        return None;
    }
    for e in [-inner, inner] {
        let Some(rs) = all(uc + e) else { continue };
        let (mut lo, mut hi) = (uc - inner, uc + inner);
        for (r, s) in rs.iter().zip(sides) {
            let (a, b) = span_along(f, &r.faces, &at(f, uc + e, v, s.s0 + s.dir * (r.entry + 1e-3)));
            lo = js_max(lo, a);
            hi = js_min(hi, b);
        }
        if hi - lo > MIN_EDGE_FT {
            let u = (lo + hi) / 2.0;
            let again: Option<Vec<Reach>> = sides.iter().zip(&rs).map(|(s, r)| ray(s, u, std::slice::from_ref(&r.part))).collect();
            if let Some(reaches) = again {
                return Some(ReadAcrossResult { u, reaches });
            }
        }
    }
    None
}

/// A length in feet to two places, as the builders' refusals give it.
pub fn f2(x: f64) -> String {
    if x.abs() < 0.005 { "0.00".to_owned() } else { to_fixed(x, 2) }
}

/// The refusal for floors further apart than a walk path's height: the path through the door would pass under a sill.
pub fn floors_apart_error(what: &str, diff: f64) -> SohError {
    SohError::new(format!(
        "{what}: the floors differ by {} ft at the door, more than the walk path's height above the floor (pathHeightFt, {} ft), so a path through the door would pass under its sill; add a step or a ramp",
        f2(diff),
        f2(PATH_HEIGHT_FT)
    ))
}

/// The refusal for room voids whose path ends fall outside them.
pub fn voids_too_low_error(what: &str) -> SohError {
    SohError::new(format!("{what}: the room voids in front of the door don't reach path height ({} ft above the floor)", f2(PATH_HEIGHT_FT)))
}

/// The two sides of the leaf, front (+n) first, and whether a wall face facing along n lies between the leaf and either side's void (Defaults.
pub fn door_sides(d: &Arc<Design>, f: &LeafFrame) -> DoorSidesResult {
    let voids = free_room_voids(d);
    let front = across(f);
    let dirs = [front, front.map(|x| -x)];
    let sides = [find_side(d, f, &dirs[0], 1.0, &voids), find_side(d, f, &dirs[1], -1.0, &voids)];
    let uncut_wall = dirs.iter().zip(&sides).any(|(dir, s)| match s {
        None => false,
        Some(FoundSide::Void { entry, .. }) => wall_between(d, f, dir, *entry),
        Some(FoundSide::Outside { skin, .. }) => wall_between(d, f, dir, *skin + MIN_EDGE_FT),
    });
    DoorSidesResult { sides, uncut_wall }
}

/// `given` (null keeps the found side) resolved against `d` (a Room part to its room void ahead, roomVoidsOf); throws SohError naming a missing id or a room with no void ahead.
pub fn resolve_sides(d: &Arc<Design>, f: &LeafFrame, given: &[Option<CompanionDoorSide>; 2]) -> Result<Sides, SohError> {
    let what = "can't read the door's sides";
    let no = |s: String| SohError::new(format!("{what}: {s}"));
    let front = across(f);
    let dirs = [front, front.map(|x| -x)];
    let found = if given.iter().any(|g| g.is_none()) { door_sides(d, f).sides } else { [None, None] };
    let reach_ft = to_js_string(SIDE_REACH_FT);
    let one = |i: usize| -> Result<Option<FoundSide>, SohError> {
        let (dir, side) = (&dirs[i], SIDE_NAMES[i]);
        let g = match given[i] {
            None => return Ok(found[i]),
            // A hand pick is taken at its word: unlike door_sides, no check that the point past the hull is outside every Hull, so
            // a door in an inner skin can still be called a hatch.
            Some(CompanionDoorSide::Outside) => {
                let h = hull_skin(d, f, dir).ok_or_else(|| no(format!("there is no Hull face within {reach_ft} ft of the door's {side}, so that side can't be Outside")))?;
                return Ok(Some(FoundSide::Outside { hull: h.hull, skin: h.skin }));
            }
            Some(CompanionDoorSide::Part(g)) => g,
        };
        let p = d.parts.held(g).ok_or_else(|| no(format!("there is no part {g} for the door's {side}")))?;
        let ahead = |voids: &[Arc<Part>]| if f.level { void_ahead(voids, &f.center, dir) } else { void_beside(f, voids, if i == 0 { 1.0 } else { -1.0 }, None) };
        let r = match p.ty {
            ROOM => {
                let mut voids = room_voids_of(d, g)?;
                voids.retain(|v| !tied_to_door(d, v));
                ahead(&voids).ok_or_else(|| no(format!("room {g} has no room void in front of the door's {side}")))?
            }
            ROOM_VOID => ahead(std::slice::from_ref(p)).ok_or_else(|| no(format!("room void {g} isn't in front of the door's {side}")))?,
            _ => return Err(no(format!("part {g} is neither a room nor a room void, so it can't be the door's {side}"))),
        };
        if r.entry > SIDE_REACH_FT {
            return Err(no(format!("part {g}'s room void begins {} ft from the door's {side}, further than the {reach_ft} ft a side reaches", f2(r.entry))));
        }
        Ok(Some(FoundSide::Void { void: r.part.id, entry: r.entry, exit: r.exit }))
    };
    Ok([one(0)?, one(1)?])
}

/// The doorway void, hull void and walk path for an upright leaf between two known sides, on the floor read from the side
/// voids (Defaults); throws SohError as addDoorBetween does for floors too far apart or voids that don't reach path
/// height. - The path runs where rays across meet the room voids on both sides (readAcross): through the leaf's middle,
/// or, at   a wall's end, where the doorway void and both room voids overlap along the wall. - The door's floor is the
/// bottom of each side's room void straight down from its path end, the higher of the two;   a hull side's floor is the
/// room side's. - The doorway void stands CLEARANCES.doorwayInsetFt in from the leaf's side edges, from the floor to the
/// lower of   the room voids' tops in front, reaching CLEARANCES.voidOverlapFt into each side's room void, or out to the
/// hull's   face on an Outside side; there a hull void flush with the leaf's edges reaches from voidOverlapFt inside that
/// face   out past the path's end. - The walk path runs along n, from the front side to the back, each end PATH_UP_FT
/// above its own side's floor (an   Outside end above the door's floor): ending in each room void as addDoorBetween's do
/// (pathEndIn), or   CLEARANCES.hullDoorOutsideFt past the hull.
pub fn doorway_helpers(d: &Arc<Design>, f: &LeafFrame, sides: &[FoundSide; 2]) -> Result<DoorwayHelpers, SohError> {
    let what = "can't make the door's doorway void and path";
    let no = |s: String| SohError::new(format!("{what}: {s}"));
    if f.level {
        return Err(no("the leaf lies level, and a hatch in a floor or ceiling gets no doorway void or walk path".to_owned()));
    }
    if sides.iter().all(|s| matches!(s, FoundSide::Outside { .. })) {
        return Err(no("a door needs a room void on at least one side".to_owned()));
    }
    let wf = leaf_wall(f);
    let dirs = [1.0, -1.0];
    // Where along the leaf the path runs: through its middle, or where the room voids on both sides face each other across the
    // doorway (read_across), and each room void's reach there.
    let mut rooms = vec![];
    for (i, s) in sides.iter().enumerate() {
        if let FoundSide::Void { void, .. } = s {
            let p = d.parts.held(*void).filter(|p| list_mesh(p).is_some()).ok_or_else(|| no(format!("there is no room void {void} for the door's {}", SIDE_NAMES[i])))?;
            rooms.push(AcrossSide { voids: vec![p.clone()], s0: 0.0, dir: dirs[i], reach: None });
        }
    }
    let found = read_across(&wf, 0.0, f.width / 2.0, f.center[2], &rooms).ok_or_else(|| no("the room voids on the two sides don't face each other across the doorway".to_owned()))?;
    let u = found.u;
    /// A side's room void or hull face, where its path end is along n, and the floor under that end.
    struct Read {
        dir: f64,
        room: Option<Reach>,
        end: f64,
        reach: f64,
        floor: Option<f64>,
    }
    let mut reaches = found.reaches.into_iter();
    let mut read = vec![];
    for (s, dir) in sides.iter().zip(dirs) {
        read.push(match s {
            FoundSide::Outside { skin, .. } => Read { dir, room: None, end: dir * (skin + HULL_DOOR_OUTSIDE_FT), reach: *skin, floor: None },
            FoundSide::Void { .. } => {
                let r = reaches.next().ok_or_else(|| no("both sides must be known".to_owned()))?;
                let end = dir * path_end_in(&PathEndInR { entry: r.entry, exit: r.exit });
                let hit = find_nearest_face(&r.faces, &at(&wf, u, f.center[2], end), &[0.0, 0.0, -1.0]);
                let hit = hit.ok_or_else(|| no(format!("room void {} has no floor under the doorway", r.part.id)))?;
                Read { dir, end, reach: r.entry + VOID_OVERLAP_FT, floor: Some(hit.loc[2]), room: Some(r) }
            }
        });
    }
    let floors: Vec<f64> = read.iter().filter_map(|x| x.floor).collect();
    if let [a, b] = floors[..] {
        if (a - b).abs() > PATH_HEIGHT_FT {
            return Err(floors_apart_error(what, (a - b).abs()));
        }
    }
    let v0 = floors.iter().fold(f64::NEG_INFINITY, |m, x| js_max(m, *x));
    let mut top = f64::INFINITY;
    for x in &read {
        let Some(r) = &x.room else { continue };
        let tops = void_tops(&wf, r, u, v0, 0.0, x.dir).ok_or_else(|| no(format!("room void {} has no top in front of the door", r.part.id)))?;
        top = tops.iter().fold(top, |m, t| js_min(m, *t));
    }
    if top.is_nan() || top - v0 < MIN_EDGE_FT {
        return Err(no("the room voids in front of the door are no higher than its floor".to_owned()));
    }
    let (u0, u1) = (-f.width / 2.0, f.width / 2.0);
    let doorway_void = slab_faces(&wf, u0 + DOORWAY_INSET_FT, u1 - DOORWAY_INSET_FT, v0, top, -read[1].reach, read[0].reach, what)?;
    let hull_void = match read.iter().find(|x| x.room.is_none()) {
        None => None,
        Some(x) => {
            let (s0, s1) = if x.dir == 1.0 { (x.reach - VOID_OVERLAP_FT, x.end + VOID_OVERLAP_FT) } else { (x.end - VOID_OVERLAP_FT, -x.reach + VOID_OVERLAP_FT) };
            Some(slab_faces(&wf, u0, u1, v0, top, s0, s1, what)?)
        }
    };
    // Each end over its own side's floor; an Outside end over the door's sill, as addDoorBetween's hull door has it.
    let end = |x: &Read| at(&wf, u, x.floor.unwrap_or(v0) + path_up_ft(), x.end);
    if read.iter().any(|x| x.room.as_ref().is_some_and(|r| !is_inside_faces(&r.faces, &end(x)))) {
        return Err(voids_too_low_error(what));
    }
    Ok(DoorwayHelpers { floor: v0, doorway_void, hull_void, path: Moved { from: end(&read[0]), to: end(&read[1]) } })
}

/// The two switch points on the leaf's faces at switch height above `floor`, front first: at the leaf's center along `t`,
/// CLEARANCES.switchHeightFt above the floor, SWITCH_OFF_FACE_FT off its front and back faces (the frame's extent along
/// n). A level leaf's are at its center, that far above and below it.
pub fn door_switches(f: &LeafFrame, floor: f64) -> [Vec3; 2] {
    let k = f.thick / 2.0 + SWITCH_OFF_FACE_FT;
    [k, -k].map(|k| {
        let p = add_scaled(&f.center, &f.n, k);
        if f.level { p } else { [p[0], p[1], floor + SWITCH_HEIGHT_FT] }
    })
}

/// The faces of the Hull, Room and Mesh parts of `d` within `reach` of the frame's center: the pocket's and floor rays' solids (door-motion.ts defaultMotion).
pub fn solids_near(d: &Arc<Design>, f: &SolidsNearF, reach: f64) -> Arc<Mesh> {
    let mut near = vec![];
    for p in d.parts.iter().filter(|p| matches!(p.ty, HULL | ROOM | MESH)) {
        let Some(m) = list_mesh(p).filter(|m| m.faces() > 0) else { continue };
        let Some(b) = box_of(m.shape.pos.view().iter()) else { continue };
        let off = |i: usize| js_max(js_max(b.min[i] - f.center[i], 0.0), f.center[i] - b.max[i]);
        if hypot3(off(0), off(1), off(2)) <= reach {
            near.push(m.clone());
        }
    }
    crate::build::door_motion::joined(&near)
}

/// The two sides of a leaf as found, front (+n) first; None for one that isn't known.
pub type Sides = [Option<FoundSide>; 2];

/// The first of `voids` a ray from `from` along `dir` meets (or starts in), and where it leaves it.
pub fn void_ahead(voids: &[Arc<Part>], from: &Vec3, dir: &Vec3) -> Option<Reach> {
    let mut best: Option<Reach> = None;
    for v in voids {
        let Some(m) = list_mesh(v).filter(|m| m.faces() > 0) else { continue };
        let entry = if is_inside_faces(m, from) {
            0.0
        } else {
            let Some(hit) = find_nearest_face(m, from, dir) else { continue };
            dot(&sub(&hit.loc, from), dir)
        };
        if entry.is_nan() || entry < 0.0 || best.as_ref().is_some_and(|b| entry >= b.entry) {
            continue;
        }
        let k = entry + 1e-3;
        let Some(out) = find_nearest_face(m, &[from[0] + dir[0] * k, from[1] + dir[1] * k, from[2] + dir[2] * k], dir) else { continue };
        best = Some(Reach { part: v.clone(), faces: m.clone(), entry, exit: dot(&sub(&out.loc, from), dir) });
    }
    best
}

/// The height of the top of `faces` straight above `p`, or None.
pub fn top_above(faces: &Arc<Mesh>, p: &Vec3) -> Option<f64> {
    find_nearest_face(faces, p, &[0.0, 0.0, 1.0]).map(|h| h.loc[2])
}

/// Where a point inside `faces` can move along the wall before it leaves them: its least and most u.
fn span_along(f: &WallFrame, faces: &Arc<Mesh>, p: &Vec3) -> (f64, f64) {
    let to = |dir: &Vec3| find_nearest_face(faces, p, dir).map(|h| u_of(f, &h.loc));
    (to(&f.t.map(|x| -x)).unwrap_or(f64::NEG_INFINITY), to(&f.t).unwrap_or(f64::INFINITY))
}

// ------------------------------------------------------------------ the sides of a leaf

/// How far from the leaf's center a side's room void or hull face may be and still be that side: 6 ft, a wall and two
/// void insets with room to spare (a choice, not a game number).
pub const SIDE_REACH_FT: f64 = 6.0;
/// A face faces along the leaf's n when their directions are within about 8° (a wall the opening wasn't cut in).
const FACING_N: f64 = 0.99;
/// The hull rays beside the leaf start this far past its edges, outside an opening cut a little wider than the leaf.
const BESIDE_FT: f64 = 1.0;
/// The rays across the wall start this far past the leaf's face, so a leaf modeled as a Hull part doesn't meet itself.
const OFF_LEAF_FT: f64 = 1e-3;
const SIDE_NAMES: [&str; 2] = ["front", "back"];

/// The direction across the wall from the leaf toward its front: n made level for an upright leaf, n for a level one.
fn across(f: &LeafFrame) -> Vec3 {
    if f.level {
        return f.n;
    }
    let l = hypot2(f.n[0], f.n[1]);
    [f.n[0] / l, f.n[1] / l, 0.0]
}

/// The leaf's level frame across its wall: o under its center, n level toward its front, t the frame's t.
fn leaf_wall(f: &LeafFrame) -> WallFrame {
    frame_of(&f.center, &across(f))
}

/// The room void ahead of an upright leaf on one side (read_across: its middle, then the doorway void's edges).
fn void_beside(f: &LeafFrame, voids: &[Arc<Part>], dir: f64, reach: Option<f64>) -> Option<Reach> {
    let side = AcrossSide { voids: voids.to_vec(), s0: 0.0, dir, reach };
    read_across(&leaf_wall(f), 0.0, f.width / 2.0, f.center[2], &[side])?.reaches.pop()
}

/// The Door part a part's settings tie it to.
pub(crate) fn door_tied_to<'a>(d: &'a Design, p: &Part) -> Option<&'a Arc<Part>> {
    let id = num_setting(p, "assoc_part").filter(|x| *x != 0.0)?;
    d.parts.held(PartId(id as u16)).filter(|q| q.ty == DOOR)
}

fn tied_to_door(d: &Design, p: &Part) -> bool {
    door_tied_to(d, p).is_some()
}

/// The design's room voids no door is tied to.
fn free_room_voids(d: &Arc<Design>) -> Vec<Arc<Part>> {
    live_parts(d).into_iter().filter(|p| p.ty == ROOM_VOID && !tied_to_door(d, p)).collect()
}

#[derive(Clone, Copy)]
struct HullSkin {
    hull: PartId,
    skin: f64,
    nearest: f64,
}

/// The nearest Hull face along `dir` within SIDE_REACH_FT on the ray from the leaf's center, else the nearest on rays
/// just past each of its four edges (an opening cut through the hull leaves nothing on the center ray), as its part and
/// its distance from the leaf's center along `dir`, with the nearest hit of all five (`nearest`); or null.
fn hull_skin(d: &Arc<Design>, f: &LeafFrame, dir: &Vec3) -> Option<HullSkin> {
    let mut starts = vec![add_scaled(&f.center, dir, f.thick / 2.0 + OFF_LEAF_FT)];
    for (axis, half) in [(&f.t, f.width / 2.0), (&f.up, f.height / 2.0)] {
        starts.extend([-1.0, 1.0].map(|k| add_scaled(&f.center, axis, k * (half + BESIDE_FT))));
    }
    // The center ray's hit when it has one, so a hull reaching out beside the door doesn't shorten the doorway.
    let mut best: Vec<Option<(PartId, f64)>> = vec![None; starts.len()];
    for p in live_parts(d).iter().filter(|p| p.ty == HULL) {
        let Some(m) = list_mesh(p).filter(|m| m.faces() > 0) else { continue };
        for (s, best) in starts.iter().zip(&mut best) {
            let Some(hit) = find_nearest_face(m, s, dir) else { continue };
            let skin = dot(&sub(&hit.loc, &f.center), dir);
            if skin > 0.0 && skin <= SIDE_REACH_FT && best.is_none_or(|b| skin < b.1) {
                *best = Some((p.id, skin));
            }
        }
    }
    let nearest = best.iter().flatten().copied().reduce(|a, b| if b.1 < a.1 { b } else { a })?;
    let (hull, skin) = best[0].unwrap_or(nearest);
    Some(HullSkin { hull, skin, nearest: nearest.1 })
}

/// Whether the point is inside any Hull part; a design it can't read counts as inside.
fn inside_some_hull(d: &Arc<Design>, p: &Vec3) -> bool {
    obstruction_model(d, flight_state()).and_then(|m| is_inside_hull(&m, p)).unwrap_or(true)
}

/// The side along `dir`: the room void within reach, else Outside, else None.
fn find_side(d: &Arc<Design>, f: &LeafFrame, dir: &Vec3, k: f64, voids: &[Arc<Part>]) -> Option<FoundSide> {
    let r = if f.level { void_ahead(voids, &f.center, dir) } else { void_beside(f, voids, k, Some(SIDE_REACH_FT)) };
    if let Some(r) = r.filter(|r| r.entry <= SIDE_REACH_FT) {
        return Some(FoundSide::Void { void: r.part.id, entry: r.entry, exit: r.exit });
    }
    let h = hull_skin(d, f, dir)?;
    // Outside only when the points past both the door's own skin and the nearest skin beside it are outside every Hull: an
    // opening in an inner skin, with a second skin beyond, stays unknown.
    let past = |k: f64| !inside_some_hull(d, &add_scaled(&f.center, dir, k + HULL_DOOR_OUTSIDE_FT));
    (past(h.skin) && past(h.nearest)).then_some(FoundSide::Outside { hull: h.hull, skin: h.skin })
}

/// Whether a Room or Hull face facing along n lies across `dir` between the leaf and `limit` (from the leaf's center).
fn wall_between(d: &Arc<Design>, f: &LeafFrame, dir: &Vec3, limit: f64) -> bool {
    let from = add_scaled(&f.center, dir, f.thick / 2.0 + OFF_LEAF_FT);
    live_parts(d).iter().filter(|p| p.ty == ROOM || p.ty == HULL).filter_map(|p| list_mesh(p)).any(|m| {
        let facing: Vec<u32> = (0..m.faces()).filter(|x| dot(&face_normal((m, *x)), dir).abs() >= FACING_N).collect();
        if facing.is_empty() {
            return false;
        }
        let mut b = MeshBuilder::new(facing.len() * 2, facing.len());
        for x in facing {
            b.copy_face(m, x);
        }
        find_nearest_face(&b.finish(None), &from, dir).is_some_and(|hit| dot(&sub(&hit.loc, &f.center), dir) < limit)
    })
}

/// How far off each face of the leaf a switch stands: 0.1 ft ("Doors and switches").
pub const SWITCH_OFF_FACE_FT: f64 = 0.1;
