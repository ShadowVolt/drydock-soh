// SPDX-License-Identifier: MIT
//! Repairs named after the checks' problems (build/repairs.ts): each takes a problem check_design reported and gives the one
//! undoable edit that fixes it. checks/catalogue.rs's `repair_for` maps each problem id to its repair id (the checks don't call
//! into build); this file holds the repairs, keyed by those ids. Units are feet; z is up.

use crate::build::clearances::clearances_ft::{VOID_CEILING_INSET_FT, VOID_FLOOR_INSET_FT, VOID_INSET_FT, VOID_MIN_THICKNESS_FT};
use crate::build::door_motion::joined;
use crate::build::hull::bevel::common::{pos_key, PosKey};
use crate::build::paths::{generate_walk_paths, GenerateWalkPathsOpts};
use crate::build::rooms::{generate_room_void, group_units, in_turn, room_voids_of, Step};
use crate::build::shapes::{faces_from_polygons, triangulate_profile, MAX_PROFILE_POINTS};
use crate::checks::catalogue::{repair_for, repair_of};
use crate::checks::diagnostics_collision::{collision_diagnostics, f2, void_past_wall, COLLISION_DIAGNOSTIC_IDS};
use crate::checks::diagnostics_gear::{gear_diagnostics, poses_unblocked, GEAR_DIAGNOSTIC_IDS};
use crate::checks::diagnostics_on_edge::{laid_flat, on_edge, ON_EDGE};
use crate::checks::diagnostics_inside_out::{inside_out, turned_outward, INSIDE_OUT};
use crate::checks::diagnostics_pathing::{pathing_diagnostics, tie_of};
use crate::checks::diagnostics_play::turret_view_turned;
use crate::checks::diagnostics_turret::{turret_diagnostics, TURRET_DIAGNOSTIC_IDS};
use crate::checks::diagnostics_streamline::{unstreamlined, UNSTREAMLINED};
use crate::checks::geometry_checks::number_setting;
use crate::checks::problem::{Problem, Severity};
use crate::checks::ship_parts::NAMELESS_ROOM;
use crate::format::build::box_faces;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{DOOR, ENVIRONMENT_VOID, HULL_VOID, LANDING_GEAR, LIFT, PATH_LADDER, PATH_WALK, ROOM, ROOM_VOID, TURRET};
use crate::format::parts::{Part, PartBody, PartHeader, PartId, PartKind};
use crate::geometry::obstruction::live_parts;
use crate::geometry::rasterise::{each_tri, fuzzy_eq, part_faces, tri_collapsed, tri_normal, Tri};
use crate::geometry::voids::{non_planar_faces, open_edges};
use crate::geometry::walls::{point_tri_distance, segment_tri_hit};
use crate::js::jsnum::{js_max, js_sign};
use crate::interior::make::unused_group;
use crate::js::map::JsMap;
use crate::mesh::{Columns, Mesh, MeshBuilder};
use crate::model::args::quoted;
use crate::model::bodies::{path_ends, path_segment};
use crate::model::change::{ChangeEvent, ChangeKind};
use crate::model::commands::{replace_geometry, replace_parts, set_design_properties, set_part_settings, set_part_state, set_path_ends, transform_parts, ReplaceGeometryOpts, SetDesignPropertiesPatch};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::Mat4;
use crate::model::settings::SettingValue;
use crate::model::symmetry_follow::follow_parts;
use crate::model::body_common::body_version;
use crate::model::state_parts::{decode_landing_gear, decode_turret, encode_landing_gear, encode_turret, invalid_silhouette, silhouette_has_margin, TurretBody, DOOR_OPEN, GEAR_EXTENDED};
use crate::planned::Makers;
use crate::vec3::{add, box_of, cross, dot, length, newell, scale, sub, Segment, Vec2, Vec3};
use crate::wire::Value;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("repair", |a, _| {
        let repair_id: String = a.typed(0, "repairId")?;
        let what = kind_of(&repair_id)?;
        Ok(Arc::new(Repair::new(what, a.typed(1, "repair: problem")?)?))
    });
}

type Result2 = (Arc<Design>, ChangeEvent);

/// Why a repair stopped.
enum Stopped {
    /// It isn't applicable, and why: another way may be tried.
    Not(String),
    /// A refusal of the work itself, which goes to the caller as it is.
    Refused(SohError),
}

impl From<SohError> for Stopped {
    fn from(e: SohError) -> Stopped {
        Stopped::Refused(e)
    }
}

type Tried<T> = Result<T, Stopped>;

fn no<T>(why: impl Into<String>) -> Tried<T> {
    Err(Stopped::Not(why.into()))
}

/// The same, a refusal of the work being a reason too.
fn or_not<T>(r: Result<T, SohError>) -> Tried<T> {
    r.map_err(|e| Stopped::Not(e.message))
}

/// One way a repair may fix the problem, tried in turn: `how` names it in a refusal.
struct Attempt<'a> {
    how: String,
    make: Box<dyn FnOnce() -> Tried<Result2> + 'a>,
}

/// What a repair gives: its result, or the ways to try, in order, until one passes the guards.
enum Ways<'a> {
    Done(Result2),
    Try(Vec<Attempt<'a>>),
}

/// The part the game holds under `id` (the last of that id in the file).
fn part_of(d: &Design, id: Option<PartId>) -> Option<&Arc<Part>> {
    d.parts.held(id?)
}

/// A part id of a problem in text: undefined for one it doesn't have.
fn id_text(id: Option<PartId>) -> String {
    id.map_or_else(|| "undefined".to_owned(), |i| i.to_string())
}

fn listed(ids: &[PartId]) -> String {
    ids.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(", ")
}

fn at(p: &Vec3) -> String {
    format!("({}, {}, {})", f2(p[0]), f2(p[1]), f2(p[2]))
}

fn is_path(p: &Part) -> bool {
    matches!(p.ty, PATH_WALK | PATH_LADDER) && p.kind() == PartKind::Path
}

/// How many designer warnings of each id the design has.
fn warning_counts(d: &Arc<Design>) -> Result<JsMap<String, usize>, SohError> {
    let mut m = JsMap::new();
    for p in collision_diagnostics(d)?.into_iter().chain(pathing_diagnostics(d)?) {
        if p.severity == Severity::Warning {
            *m.get_or_set(p.id, || 0) += 1;
        }
    }
    Ok(m)
}

fn same_parts(q: &Problem, problem: &Problem) -> bool {
    let sorted = |p: &Problem| {
        let mut l = p.parts.clone();
        l.sort();
        l
    };
    sorted(q) == sorted(problem)
}

fn same_first(q: &Problem, problem: &Problem) -> bool {
    q.parts.first() == problem.parts.first()
}

fn shares_a_part(q: &Problem, problem: &Problem) -> bool {
    q.parts.iter().any(|id| problem.parts.contains(id))
}

/// Whether the design has `problem`: one of the same id that `same` matches.
fn still_has(d: &Arc<Design>, problem: &Problem, same: fn(&Problem, &Problem) -> bool) -> Result<bool, SohError> {
    if problem.id == NAMELESS_ROOM {
        return Ok(nameless(d, problem).is_some());
    }
    let all = if problem.id == "turret-view-turned" {
        turret_view_turned(d)?
    } else if GEAR_DIAGNOSTIC_IDS.contains(&&problem.id[..]) {
        gear_diagnostics(d)?
    } else if TURRET_DIAGNOSTIC_IDS.contains(&&problem.id[..]) {
        turret_diagnostics(d)?
    } else if problem.id == UNSTREAMLINED {
        unstreamlined(d)?.into_iter().collect()
    } else if problem.id == INSIDE_OUT {
        inside_out(d)
    } else if problem.id == ON_EDGE {
        on_edge(d)?
    } else if COLLISION_DIAGNOSTIC_IDS.contains(&&problem.id[..]) {
        collision_diagnostics(d)?
    } else {
        pathing_diagnostics(d)?
    };
    Ok(all.iter().any(|q| q.id == problem.id && same(q, problem)))
}

// ------------------------------------------------------------------ snap-path-ends

/// A walk or ladder path, its two ends, and which of them is meant.
struct PathEnd {
    part: Arc<Part>,
    ends: [Vec3; 2],
    which: usize,
}

/// Each live walk or ladder path end at `pos` (within FUZZ on every axis, as the game joins them).
fn ends_at(d: &Arc<Design>, pos: &Vec3) -> Vec<PathEnd> {
    // The parts the game holds, omitted ones skipped, as the diagnostics see them.
    let mut out = vec![];
    for p in live_parts(d).into_iter().filter(|p| is_path(p)) {
        let Some(ends) = path_ends(&p).copied() else { continue };
        out.extend((0..2).filter(|w| fuzzy_eq(&ends[*w], pos)).map(|which| PathEnd { part: p.clone(), ends, which }));
    }
    out
}

/// The two path ends that nearly meet become one node. The node with fewer path ends moves onto the other (with every path
/// end at it, so no junction there comes apart); at a tie, one with no ladder or lift path end moves, else the second path's.
/// A move that would leave a path with no length is refused.
fn snap_path_ends<'a>(d: &'a Arc<Design>, problem: &'a Problem) -> Tried<Ways<'a>> {
    let (a, b) = (problem.parts.first().copied(), problem.parts.get(1).copied());
    let (an, bn) = (id_text(a), id_text(b));
    if ![a, b].into_iter().all(|id| part_of(d, id).is_some_and(|p| is_path(p))) {
        return no(format!("parts {an} and {bn} aren't both walk or ladder paths"));
    }
    let Some([pa, pb, ..]) = problem.points.as_deref() else { return no("the problem gives no path ends to join") };
    let (at_a, at_b) = (ends_at(d, pa), ends_at(d, pb));
    if !at_a.iter().any(|e| Some(e.part.id) == a) || !at_b.iter().any(|e| Some(e.part.id) == b) {
        return no(format!("paths {an} and {bn} no longer end there"));
    }
    let awkward = |es: &[PathEnd]| es.iter().any(|e| e.part.ty == PATH_LADDER || path_segment(&e.part).is_some_and(|s| s.has & 0x02 != 0));
    let move_a = at_a.len() < at_b.len() || (at_a.len() == at_b.len() && awkward(&at_b) && !awkward(&at_a));
    let (moving, target) = if move_a { (at_a, *pb) } else { (at_b, *pa) };
    let mut steps: Vec<Step<'_>> = vec![];
    for e in moving {
        let (id, mut ends) = (e.part.id, e.ends);
        if fuzzy_eq(&ends[1 - e.which], &target) {
            return no(format!("path {id} would have no length once its end moved"));
        }
        ends[e.which] = target;
        steps.push(Box::new(move |d| set_path_ends(d, id, &ends)));
    }
    let r = or_not(in_turn(d, steps))?;
    Ok(Ways::Done((r.design, r.change)))
}

// ------------------------------------------------------------------ tie-path-to-door

/// Ties each path through the door that isn't tied to it to its Open state (associated part the door, state Open). Refused
/// when one is tied to another part that exists (a gear, another door): retying it would break that tie.
fn tie_path_to_door<'a>(d: &'a Arc<Design>, problem: &'a Problem) -> Tried<Ways<'a>> {
    let door = problem.parts.first().copied();
    let Some(door) = part_of(d, door).filter(|p| p.ty == DOOR).map(|p| p.id) else { return no(format!("part {} is not a door", id_text(door))) };
    let (mut tie, mut not_paths, mut elsewhere) = (vec![], vec![], vec![]);
    for id in problem.parts[1..].iter().copied() {
        let Some(p) = part_of(d, Some(id)).filter(|p| is_path(p)) else {
            not_paths.push(id);
            continue;
        };
        let t = tie_of(p)?;
        if t.part == door && t.state == DOOR_OPEN {
            continue;
        }
        let other = if t.part != PartId(0) && t.part != door { part_of(d, Some(t.part)) } else { None };
        match other {
            Some(other) => {
                // The kinds of part a path may be tied to.
                let kind = match other.ty {
                    DOOR => "a door".to_owned(),
                    LIFT => "a lift".to_owned(),
                    LANDING_GEAR => "landing gear".to_owned(),
                    ty => format!("type {ty}"),
                };
                elsewhere.push(format!("path {id} is tied to part {} ({kind})", t.part));
            }
            None => tie.push(id),
        }
    }
    let mut why = vec![];
    if !not_paths.is_empty() {
        let who = if let [one] = not_paths[..] { format!("part {one} isn't a walk or ladder path") } else { format!("parts {} aren't walk or ladder paths", listed(&not_paths)) };
        why.push(format!("{who}, so there is nothing to tie"));
    }
    if !elsewhere.is_empty() {
        why.push(format!("{}; retying it would break that tie", elsewhere.join("; ")));
    }
    if !why.is_empty() {
        return no(why.join(". "));
    }
    if tie.is_empty() {
        return no("every path is tied already");
    }
    let mut values: JsMap<String, SettingValue> = JsMap::new();
    values.set("assoc_part".to_owned(), SettingValue::Num(f64::from(door.0)));
    values.set("assoc_state".to_owned(), SettingValue::Num(f64::from(DOOR_OPEN.0)));
    let values = &values;
    let r = in_turn(d, tie.into_iter().map(|id| -> Step<'_> { Box::new(move |d| set_part_settings(d, id, values)) }))?;
    Ok(Ways::Done((r.design, r.change)))
}

// ------------------------------------------------------------------ the room voids

/// Rebuilding the room's void with generate_room_void, as an attempt: its refusal (a room that isn't a prism, say) is the
/// attempt's.
fn rebuild_attempt(d: &Arc<Design>, room: PartId) -> Attempt<'_> {
    Attempt { how: format!("rebuilding it from room {room}"), make: Box::new(move || or_not(generate_room_void(d, room))) }
}

/// Whether `v` is one of the room's own room voids (room_voids_of); false when they can't be found.
fn owns_void(d: &Arc<Design>, room: PartId, v: &Arc<Part>) -> bool {
    room_voids_of(d, room).is_ok_and(|own| own.iter().any(|p| Arc::ptr_eq(p, v)))
}

/// Refuses a part that isn't a void with faces of its own: a lift's room void moves with the lift.
fn void_part(d: &Design, id: Option<PartId>) -> Tried<(&Arc<Part>, &Arc<Mesh>)> {
    let n = id_text(id);
    let Some(v) = part_of(d, id) else { return no(format!("there is no part {n}")) };
    if v.ty == LIFT {
        return no(format!("part {n} is a lift, whose room void is a state of the lift; edit the lift's own mesh"));
    }
    match &v.body {
        PartBody::List { mesh, .. } if matches!(v.ty, ROOM_VOID | HULL_VOID | ENVIRONMENT_VOID) => Ok((v, mesh)),
        _ => no(format!("part {n} is not a void (type {})", v.ty)),
    }
}

/// The part it is tied to; None when it has no tie.
fn tied_to(p: &Part) -> Option<f64> {
    number_setting(p, "assoc_part").filter(|t| *t != 0.0)
}

fn tris_of(m: &Mesh) -> impl Iterator<Item = Tri> + '_ {
    m.shape.pos.view().tris().map(|t| t.map(|p| *p))
}

/// Six times the signed volume the faces enclose.
fn volume6(m: &Mesh) -> f64 {
    tris_of(m).fold(0.0, |v, t| v + dot(&t[0], &cross(&t[1], &t[2])))
}

/// The sign of the volume of a void wound outward, as a box is.
fn outward() -> f64 {
    js_sign(volume6(&box_faces(&[0.0; 3], &[1.0; 3])))
}

type Moves = HashMap<PosKey, Vec3>;

/// The faces with each corner whose position is a key of `moves` moved there.
fn move_corners(m: &Arc<Mesh>, moves: &Moves) -> Arc<Mesh> {
    Columns { pos: m.shape.pos.map(|p| moves.get(&pos_key(p)).copied().unwrap_or(*p)), hints: None, ..Columns::of(m) }.finish(Some(m))
}

/// `moves` grown so the moves bend no face that can be kept flat: a face the moves would bend, whose moved corners all move
/// the same way, has its other corners moved that way too (the whole face moves together). Repeated while that bends another
/// face; a face whose corners move different ways is left for split_bent.
fn whole_faces(m: &Arc<Mesh>, moves: &Moves) -> Moves {
    let mut out = moves.clone();
    for _ in 0..m.faces() {
        let mut grown = false;
        for f in non_planar_faces(&move_corners(m, &out)) {
            let corners = || m.shape.pos.view().iter_of(m.corners(f));
            let mut ways = corners().filter_map(|p| out.get(&pos_key(p)).map(|to| sub(to, p)));
            let Some(way) = ways.next() else { continue };
            if !ways.all(|w| pos_key(&w) == pos_key(&way)) {
                continue;
            }
            for p in corners() {
                out.entry(pos_key(p)).or_insert_with(|| {
                    grown = true;
                    add(p, &way)
                });
            }
        }
        if !grown {
            break;
        }
    }
    out
}

/// A corner of a mesh, put into another.
fn copy_corner(b: &mut MeshBuilder, m: &Mesh, c: u32) {
    b.corner(*m.shape.pos.view().at(c), *m.nrm.view().at(c), m.uv.at(c), m.trailer(c));
}

/// Each face that isn't planar (the game's IsPlane) split into its triangles, each a face of its own.
fn split_bent(m: &Arc<Mesh>) -> Arc<Mesh> {
    let bent: HashSet<u32> = non_planar_faces(m).into_iter().collect();
    if bent.is_empty() {
        return m.clone();
    }
    let mut b = MeshBuilder::new(m.corners_len() / 3, m.faces() as usize);
    for f in 0..m.faces() {
        if !bent.contains(&f) {
            b.copy_face(m, f);
            continue;
        }
        for t in m.tris(f) {
            (t * 3..t * 3 + 3).for_each(|c| copy_corner(&mut b, m, c));
            b.face(1, m.attr(f), &[], None);
        }
    }
    b.finish(Some(m))
}

/// Refuses a void shell that isn't closed, is inside out (`sign` is its winding's) or is too thin.
fn check_shell(m: &Arc<Mesh>, sign: f64, what: &str) -> Tried<()> {
    if tris_of(m).any(|t| tri_collapsed(&t)) {
        return no(format!("{what} would leave a face with no area"));
    }
    if !open_edges(m).is_empty() {
        return no(format!("{what} would leave the void open"));
    }
    if js_sign(volume6(m)) != sign {
        return no(format!("{what} would turn the void inside out"));
    }
    let Some(b) = box_of(m.shape.pos.view().iter()) else { return Ok(()) };
    for (i, axis) in ["x", "y", "z"].into_iter().enumerate() {
        let thick = b.max[i] - b.min[i];
        if thick < VOID_MIN_THICKNESS_FT {
            return no(format!("{what} would leave the void too thin: {} ft on {axis}, under {} ft", f2(thick), f2(VOID_MIN_THICKNESS_FT)));
        }
    }
    Ok(())
}

/// Whether two stored corners are the same one: position, UV, normal and trailer.
fn same_corner(m: &Mesh, a: u32, b: u32) -> bool {
    m.shape.pos.view().at(a) == m.shape.pos.view().at(b) && m.uv.at(a) == m.uv.at(b) && m.nrm.view().at(a) == m.nrm.view().at(b) && m.trailer(a) == m.trailer(b)
}

/// The moved faces (`moved`, `m` moved), with a quad whose stored diagonal now runs outside it (one of its triangles turned
/// over, though its corners still lie in one plane and bound a convex quad) stored across its other diagonal: corners
/// relabelled so Tri1 = (ll, ul, ur) and Tri2 = (ur, lr, ll) still hold, UVs and normals going with their corners. Also the
/// normal each of the result's triangles had before the move (None for one collapsed then), for check_folds: a relabelled
/// quad's two take its first triangle's. A quad whose triangles don't share corners the standard way is left as it is.
fn rediagonal(m: &Arc<Mesh>, moved: &Arc<Mesh>) -> (Arc<Mesh>, Vec<Option<Vec3>>) {
    let mut normals: Vec<Option<Vec3>> = tris_of(m).map(|t| (!tri_collapsed(&t)).then(|| tri_normal(&t))).collect();
    // The quad across its other diagonal.
    let turned = |b: &mut MeshBuilder, f: u32| {
        let c = moved.corners(f).start;
        [1, 2, 4, 4, 0, 1].into_iter().for_each(|k| copy_corner(b, moved, c + k));
        b.face(2, moved.attr(f), moved.face_edges(f), None);
        b.as_in(moved, f);
    };
    let mut other: HashSet<u32> = HashSet::new();
    for f in 0..moved.faces() {
        let (first, c) = (moved.tris(f).start as usize, moved.corners(f).start);
        // Only a quad stored the standard way: Tri2 = (ur, lr, ll) shares ur and ll with Tri1 = (ll, ul, ur), exactly.
        if moved.kind(f) != 2 || moved.tris(f).len() != 2 {
            continue;
        }
        let was = &normals[first..first + 2];
        let flips = each_tri((moved, f)).zip(was).any(|(t, was)| !tri_collapsed(&t) && was.is_some_and(|w| dot(&w, &tri_normal(&t)) < 0.0));
        let Some(n) = was[0].filter(|_| flips && same_corner(moved, c + 3, c + 2) && same_corner(moved, c + 5, c)) else { continue };
        let mut b = MeshBuilder::new(2, 1);
        turned(&mut b, f);
        let alt = b.finish(None);
        if tris_of(&alt).all(|t| !tri_collapsed(&t) && dot(&n, &tri_normal(&t)) > 0.0) && non_planar_faces(&alt).is_empty() {
            other.insert(f);
            normals[first + 1] = Some(n);
        }
    }
    if other.is_empty() {
        return (moved.clone(), normals);
    }
    let mut b = MeshBuilder::new(moved.corners_len() / 3, moved.faces() as usize);
    for f in 0..moved.faces() {
        if other.contains(&f) {
            turned(&mut b, f);
        } else {
            b.copy_face(moved, f);
        }
    }
    (b.finish(Some(moved)), normals)
}

/// Refuses corner moves that fold the void (`before` holds the normal each of the triangles `after` had before the move, None
/// for one collapsed then; `moved` the keys of the corners that moved): a triangle whose normal turns more than 90°, which
/// puts that part of the void inside out, or an edge from a moved corner that crosses another of the void's triangles, which
/// makes it cross itself. Neither changes the void's total volume or box, which is all check_shell sees.
fn folds(before: &[Option<Vec3>], after: &[Tri], moved: &HashSet<PosKey>) -> Option<String> {
    let flipped = after.iter().zip(before).find(|(t, o)| o.is_some_and(|o| !tri_collapsed(t) && dot(&o, &tri_normal(t)) < 0.0));
    if let Some((t, _)) = flipped {
        return Some(format!("pulling the corners back would turn part of the void inside out: the face near {} flips over", at(&t[0])));
    }
    for t in after {
        for k in 0..3 {
            let (a, b) = (&t[k], &t[(k + 1) % 3]);
            if !moved.contains(&pos_key(a)) && !moved.contains(&pos_key(b)) {
                continue;
            }
            let apart = |u: &&Tri| !u.iter().any(|x| fuzzy_eq(x, a) || fuzzy_eq(x, b));
            if after.iter().filter(apart).any(|u| segment_tri_hit(a, b, u, None).is_some()) {
                return Some(format!("pulling the corners back would make the void cross itself near {}", at(a)));
            }
        }
    }
    None
}

/// `folds` as a refusal, for a caller outside.
pub fn check_folds(before: &[Option<Vec3>], after: &[Tri], moved: &[Vec3]) -> Result<(), SohError> {
    folds(before, after, &moved.iter().map(pos_key).collect()).map_or(Ok(()), |why| Err(SohError::new(why)))
}

/// The walls a void is pulled back inside: their triangles, each with its normal into the room, and their name in text.
struct WallsToPull {
    tris: Vec<(Tri, Vec3)>,
    name: String,
}

fn standing_tris(p: &Part) -> impl Iterator<Item = Tri> + '_ {
    part_faces(p).into_iter().flat_map(|m| tris_of(m)).filter(|t| !tri_collapsed(t))
}

/// A Room part's walls: its stored normals point into the room.
fn room_walls(room: &Part) -> WallsToPull {
    WallsToPull { tris: standing_tris(room).map(|t| (t, tri_normal(&t))).collect(), name: format!("room {}", room.id) }
}

/// Mesh walls (geometry/walls.rs mesh_walls): a Mesh part's faces may face either way, so each triangle's normal is turned
/// towards the void's centroid, the room side of the wall.
fn mesh_walls_to_pull(walls: &[Arc<Part>], void: &Mesh) -> WallsToPull {
    let sum = void.shape.pos.view().iter().fold([0.0; 3], |t, p| add(&t, p));
    let c = scale(&sum, 1.0 / void.corners_len() as f64);
    let inward = |t: Tri| {
        let n = tri_normal(&t);
        (t, if dot(&n, &sub(&c, &t[0])) < 0.0 { scale(&n, -1.0) } else { n })
    };
    let ids: Vec<PartId> = walls.iter().map(|w| w.id).collect();
    WallsToPull { tris: walls.iter().flat_map(|w| standing_tris(w)).map(inward).collect(), name: format!("wall{} {}", if ids.len() == 1 { "" } else { "s" }, listed(&ids)) }
}

/// How many times the corners past the wall are found again and pulled back: one corner may sit past two walls.
const PULL_ROUNDS: usize = 4;

/// The fallback for a room generate_room_void can't rebuild: each corner void_past_wall finds past the room's walls is pulled
/// back along the inward normal of the nearest room face it is behind, to stand VOID_INSET_FT inside a wall
/// (VOID_FLOOR_INSET_FT above a floor, VOID_CEILING_INSET_FT below a ceiling). Every copy of a corner moves together. A face
/// the moves would bend moves whole when its moved corners all move the same way (whole_faces), and is split into its triangles
/// otherwise (split_bent), so every face stays planar. Refused when the void would be left open, inside out or too thin.
fn pull_back(d: &Arc<Design>, v: PartId, void: &Arc<Mesh>, walls: &WallsToPull) -> Tried<Result2> {
    let sign = js_sign(volume6(void));
    let replaced = |d: &Arc<Design>, faces: &Arc<Mesh>| replace_geometry(d, v, faces, &ReplaceGeometryOpts::default());
    let mut faces = void.clone();
    let mut cur = d.clone();
    for _ in 0..PULL_ROUNDS {
        let Some(found) = void_past_wall(&cur, v)?.filter(|f| !f.corners.is_empty()) else { break };
        let mut moves = Moves::new();
        for p in found.corners.iter().map(|c| &c.p) {
            let mut best: Option<(&Vec3, f64, f64)> = None;
            for (t, n) in &walls.tris {
                let s = dot(&sub(p, &t[0]), n);
                if s < 0.0 {
                    let dist = point_tri_distance(p, &t[0], &t[1], &t[2]);
                    if best.is_none_or(|b| dist < b.2) {
                        best = Some((n, s, dist));
                    }
                }
            }
            let Some((n, s, _)) = best else { return no(format!("corner {} of room void {v} is behind none of {}'s faces", at(p), walls.name)) };
            let inset = if n[2] > 0.7 {
                VOID_FLOOR_INSET_FT
            } else if n[2] < -0.7 {
                VOID_CEILING_INSET_FT
            } else {
                VOID_INSET_FT
            };
            // Along the normal only: a coordinate the normal doesn't move (to rounding) keeps its value exactly.
            let to = add(p, &scale(n, inset - s));
            moves.insert(pos_key(p), std::array::from_fn(|i| if n[i].abs() < 1e-12 { p[i] } else { to[i] }));
        }
        let grown = whole_faces(&faces, &moves);
        let (after, normals) = rediagonal(&faces, &move_corners(&faces, &grown));
        // The moved corners by where they are now: `folds` looks at the moved triangles.
        if let Some(why) = folds(&normals, &tris_of(&after).collect::<Vec<_>>(), &grown.values().map(pos_key).collect()) {
            return no(why);
        }
        faces = split_bent(&after);
        check_shell(&faces, sign, "pulling the corners back")?;
        cur = replaced(&cur, &faces)?.0;
    }
    Ok(replaced(d, &faces)?)
}

/// The room's void rebuilt (generate_room_void), so it sits inside the walls again by the inset addRoom uses. When the room
/// can't rebuild it (a room that isn't a prism, one with no group, a void that isn't the room's own), the corners past the
/// walls are pulled back instead (pull_back).
fn shrink_void_inside_room<'a>(d: &'a Arc<Design>, problem: &'a Problem) -> Tried<Ways<'a>> {
    let room_id = problem.parts.get(1).copied();
    let (v, mesh) = void_part(d, problem.parts.first().copied())?;
    let id = v.id;
    if v.ty != ROOM_VOID {
        return no(format!("part {id} is not a room void"));
    }
    if let Some(tie) = tied_to(v) {
        return no(format!("room void {id} is tied to part {tie} (a doorway or state void): it belongs to that part, not the room"));
    }
    let pull = |walls: WallsToPull| Attempt { how: "pulling its corners back inside the walls".to_owned(), make: Box::new(move || pull_back(d, id, mesh, &walls)) };
    if let Some(found) = void_past_wall(d, id)?.filter(|f| f.room.is_none()) {
        // A room walled by Mesh parts (no Room part): pull the corners back inside its walls.
        if !found.walls.iter().any(|w| Some(w.id) == room_id) {
            return no(format!("part {} is not one of room void {id}'s walls", id_text(room_id)));
        }
        return Ok(Ways::Try(vec![pull(mesh_walls_to_pull(&found.walls, mesh))]));
    }
    let Some(room) = part_of(d, room_id).filter(|r| r.ty == ROOM && r.kind() == PartKind::List) else { return no(format!("part {} is not a Room", id_text(room_id))) };
    let mut attempts = vec![];
    if owns_void(d, room.id, v) {
        attempts.push(rebuild_attempt(d, room.id));
    }
    attempts.push(pull(room_walls(room)));
    Ok(Ways::Try(attempts))
}

/// How far a hole's rim may stand off one plane and still be filled flat.
const RIM_PLANE_FT: f64 = 1e-3;

/// The most open edges a void's holes may have for fill_holes to close them: eight holes at the corner cap. The voids in the
/// community samples and the archive's designs have at most 12.
const MAX_HOLE_EDGES: f64 = 8.0 * MAX_PROFILE_POINTS;

/// The void's holes as loops of corners, each counter-clockwise seen from outside the void: open_edges (T-junctions paired)
/// gives each open edge as its triangle has it, clockwise seen from outside (the game's winding), so the face that closes the
/// hole runs each edge the other way, and its corners in edge order run counter-clockwise.
fn hole_loops(faces: &Arc<Mesh>) -> Tried<Vec<Vec<Vec3>>> {
    let mut left: Vec<Segment> = open_edges(faces);
    // Walking the rims looks each edge up among those left, so the work grows with the square of the open edges.
    if left.len() as f64 > MAX_HOLE_EDGES {
        return no(format!("its holes have {} open edges in all, and holes are filled only up to {MAX_HOLE_EDGES} edges", left.len()));
    }
    let mut loops = vec![];
    while !left.is_empty() {
        let first = left.remove(0);
        let (mut rim, mut end) = (vec![first.a], first.b);
        while !fuzzy_eq(&end, &rim[0]) {
            let Some(i) = left.iter().position(|e| fuzzy_eq(&e.a, &end)) else {
                return no(format!("the hole's rim near {} is not one closed loop of edges", at(&end)));
            };
            let e = left.remove(i);
            rim.push(e.a);
            end = e.b;
        }
        loops.push(rim);
    }
    Ok(loops)
}

/// Faces closing one planar hole (corners counter-clockwise seen from outside), ear-clipped when it has over 4.
fn fill_loop(rim: &[Vec3], what: &str) -> Tried<Arc<Mesh>> {
    let near = at(&rim[0]);
    let nn = newell(rim);
    let l = length(&nn);
    if l.is_nan() || l <= 0.0 {
        return no(format!("the hole near {near} has no area"));
    }
    let n = scale(&nn, 1.0 / l);
    let off = rim.iter().fold(f64::NEG_INFINITY, |m, p| js_max(m, dot(&sub(p, &rim[0]), &n).abs()));
    if off > RIM_PLANE_FT {
        return no(format!("the hole near {near} isn't planar: its rim stands up to {} ft off one plane, so no flat face can close it", f2(off)));
    }
    // Ear clipping grows with the square of the corners: a hole is held to the cap a footprint or a profile has.
    if rim.len() as f64 > MAX_PROFILE_POINTS {
        return no(format!("the hole near {near} has {} corners, and a hole is filled only up to {MAX_PROFILE_POINTS}", rim.len()));
    }
    if rim.len() <= 4 {
        return or_not(faces_from_polygons(&[rim.to_vec()], Some(what)));
    }
    // In the plane, (e1, e2, n) right-handed, so the loop is counter-clockwise and ear clipping keeps its order.
    let along = sub(&rim[1], &rim[0]);
    let e1 = scale(&along, 1.0 / length(&along));
    let e2 = cross(&n, &e1);
    let flat: Vec<Vec2> = rim.iter().map(|p| sub(p, &rim[0])).map(|p| [dot(&p, &e1), dot(&p, &e2)]).collect();
    let cut = or_not(triangulate_profile(what, &flat))?;
    let corner = |k: u32| flat.iter().position(|f| *f == cut.profile[k as usize]).map(|i| rim[i]);
    let polys: Option<Vec<Vec<Vec3>>> = cut.tris.iter().map(|t| t.iter().map(|k| corner(*k)).collect()).collect();
    let Some(polys) = polys else { return Err(Stopped::Refused(SohError::arg("a profile's corners are the ones it was given"))) };
    or_not(faces_from_polygons(&polys, Some(what)))
}

/// The fallback for a void no room can rebuild: each hole in its shell (its open boundary loops) is closed with flat faces
/// wound outward for the void. Refused when a hole's rim isn't one planar loop.
fn fill_holes(d: &Arc<Design>, v: PartId, mesh: &Arc<Mesh>) -> Tried<Result2> {
    let what = format!("filling the holes of void {v}");
    let mut all = vec![mesh.clone()];
    for rim in hole_loops(mesh)? {
        all.push(fill_loop(&rim, &what)?);
    }
    let faces = joined(&all);
    check_shell(&faces, outward(), "filling the holes")?;
    Ok(replace_geometry(d, v, &faces, &ReplaceGeometryOpts::default())?)
}

/// The room void rebuilt from its room (generate_room_void): a closed, flat-faced shell. A void no room can rebuild (a room
/// that isn't a prism, a hull or doorway void, a void in no room) has its holes filled instead (fill_holes).
fn close_void_shell<'a>(d: &'a Arc<Design>, problem: &'a Problem) -> Tried<Ways<'a>> {
    let (v, mesh) = void_part(d, problem.parts.first().copied())?;
    let mut ways = vec![];
    if v.ty == ROOM_VOID && tied_to(v).is_none() {
        let rooms = d.parts.iter().filter(|p| p.ty == ROOM && p.kind() == PartKind::List);
        ways.extend(rooms.map(|r| r.id).find(|r| owns_void(d, *r, v)).map(|r| rebuild_attempt(d, r)));
    }
    ways.push(Attempt { how: "filling its holes".to_owned(), make: Box::new(move || fill_holes(d, v.id, mesh)) });
    Ok(Ways::Try(ways))
}

// ------------------------------------------------------------------ join-network

/// generate_walk_paths without replace: the existing paths are kept and joined.
fn join_network<'a>(d: &'a Arc<Design>, _: &'a Problem) -> Tried<Ways<'a>> {
    let (design, change) = generate_walk_paths(d, &GenerateWalkPathsOpts { replace: Some(false) })?;
    let nothing = change.kind == ChangeKind::Parts && change.ids.as_ref().is_some_and(|i| i.added.is_empty() && i.removed.is_empty() && i.changed.is_empty());
    if Arc::ptr_eq(&design, d) || nothing {
        return no("the walk-path generator finds no way to join it (no room in sight of the main network leads there)");
    }
    Ok(Ways::Done((design, change)))
}

// ------------------------------------------------------------------ turn-turret-view

/// The turret with its gun axis turned over and its base limits swapped and turned over: what a mirror in model/transform.rs
/// gives where the game's plain Transform gave the rest, so a turret mirrored by the game's Symmetrical Copy becomes the one
/// Drydock's mirror makes. The gun's limits stay, since the axis turned over reads a gun angle the same way again. Drydock's
/// own repair, from the source; not yet tried in the game. A zero keeps its bytes.
fn turn_turret_view<'a>(d: &'a Arc<Design>, problem: &'a Problem) -> Tried<Ways<'a>> {
    let id = problem.parts.first().copied();
    let (Some(p), Some(place)) = (part_of(d, id), id.and_then(|id| d.parts.place_of(id))) else { return no(format!("part {} isn't a turret", id_text(id))) };
    let PartBody::State(s) = &p.body else { return no(format!("part {} isn't a turret", p.id)) };
    if p.ty != TURRET {
        return no(format!("part {} isn't a turret", p.id));
    }
    let b = decode_turret(p)?;
    let flip = |n: f32| if n == 0.0 { n } else { -n };
    let body = TurretBody { gun_axis: b.gun_axis.map(|n| if n == 0.0 { n } else { -n }), base_pivot_max: flip(b.base_pivot_min), base_pivot_min: flip(b.base_pivot_max), ..b.clone() };
    let turned = encode_turret(p, s.current, s.meshes.clone(), &body)?;
    Ok(Ways::Done((d.with_parts(d.parts.with_replaced(&[(place, Arc::new(turned))])), ChangeEvent::parts(vec![], vec![], vec![p.id]))))
}

// ------------------------------------------------------------------ clear-turret-frames

/// The turret without the firing and reloading frames, which the game never shows on a ship.
fn clear_turret_frames<'a>(d: &'a Arc<Design>, problem: &'a Problem) -> Tried<Ways<'a>> {
    let id = problem.parts.first().copied();
    let Some(p) = part_of(d, id).filter(|p| p.ty == TURRET) else { return no(format!("part {} isn't a turret", id_text(id))) };
    Ok(Ways::Done(or_not(crate::build::turret_builder::frames_cleared(d, p.id))?))
}

// ------------------------------------------------------------------ store-gear-landed, make-gear-solid

fn gear_of<'a>(d: &'a Design, problem: &Problem) -> Tried<&'a Arc<Part>> {
    let id = problem.parts.first().copied();
    part_of(d, id).filter(|p| p.ty == LANDING_GEAR).map_or_else(|| no(format!("part {} isn't landing gear", id_text(id))), Ok)
}

/// The gear stored Extended, the pose Finalize then tests and every new ship starts in.
fn store_gear_landed<'a>(d: &'a Arc<Design>, problem: &'a Problem) -> Tried<Ways<'a>> {
    let p = gear_of(d, problem)?;
    Ok(Ways::Done(or_not(set_part_state(d, p.id, f64::from(GEAR_EXTENDED.0)))?))
}

/// An invalid collision shape for each state that has none: with one there, the game makes the shapes of all states at Finalize
/// (`invalid_silhouette`).
fn make_gear_solid<'a>(d: &'a Arc<Design>, problem: &'a Problem) -> Tried<Ways<'a>> {
    let p = gear_of(d, problem)?;
    let (PartBody::State(s), Some(place)) = (&p.body, d.parts.place_of(p.id)) else { return no(format!("part {} isn't landing gear", p.id)) };
    if or_not(poses_unblocked(p))?.is_empty() {
        return no(format!("landing gear {} has its collision shapes", p.id));
    }
    let mut body = decode_landing_gear(p)?.clone();
    for m in &s.meshes {
        if !body.silhouettes.iter().any(|x| x.0 == m.state) {
            body.silhouettes.push((m.state, invalid_silhouette(silhouette_has_margin(body_version(p)))));
        }
    }
    let solid = encode_landing_gear(p, s.current, s.meshes.clone(), &body)?;
    Ok(Ways::Done((d.with_parts(d.parts.with_replaced(&[(place, Arc::new(solid))])), ChangeEvent::parts(vec![], vec![], vec![p.id]))))
}

// ------------------------------------------------------------------ streamline-hull

/// The hull made Atmospheric, the least the game's dense air leaves alone (checks/diagnostics_streamline.rs).
fn streamline_hull<'a>(d: &'a Arc<Design>, _: &'a Problem) -> Tried<Ways<'a>> {
    let patch = SetDesignPropertiesPatch { streamlining: Some(Value::Str("Atmospheric".to_owned())), ..Default::default() };
    Ok(Ways::Done(set_design_properties(d, &patch)?))
}

// ------------------------------------------------------------------ turn-piece-outward

/// Every piece of the problem's parts that is inside out, turned round (checks/diagnostics_inside_out.rs).
fn turn_piece_outward<'a>(d: &'a Arc<Design>, problem: &'a Problem) -> Tried<Ways<'a>> {
    let turned = turned_outward(d, &problem.parts);
    if turned.is_empty() {
        return no(format!("no piece of parts {} is inside out", listed(&problem.parts)));
    }
    let mut now = d.clone();
    for (id, faces) in &turned {
        now = replace_geometry(&now, *id, faces, &ReplaceGeometryOpts::default())?.0;
    }
    Ok(Ways::Done((now, ChangeEvent::parts(vec![], vec![], turned.iter().map(|t| t.0).collect()))))
}

// ------------------------------------------------------------------ lay-flat

/// The turn that lays the problem's part flat, and the part.
fn flat_turn(d: &Arc<Design>, problem: &Problem) -> Result<Option<(PartId, Mat4)>, SohError> {
    let Some(p) = part_of(d, problem.parts.first().copied()) else { return Ok(None) };
    Ok(laid_flat(d, p)?.map(|m| (p.id, m)))
}

/// The part turned flat on the floor under its middle, facing the way its face did (checks/diagnostics_on_edge.rs).
fn lay_flat<'a>(d: &'a Arc<Design>, problem: &'a Problem) -> Tried<Ways<'a>> {
    match flat_turn(d, problem)? {
        Some((id, m)) => Ok(Ways::Done(transform_parts(d, &[id], &m)?)),
        None => no(format!("part {} doesn't stand on edge in the floor", listed(&problem.parts))),
    }
}

// ------------------------------------------------------------------ name-room

fn nameless<'a>(d: &'a Design, problem: &Problem) -> Option<&'a Arc<Part>> {
    part_of(d, problem.parts.first().copied()).filter(|p| p.ty == ROOM_VOID && group_units(p).is_empty())
}

/// The room void named as the app lists it, "Room 12" by its part, or with a number when that is taken.
fn name_room<'a>(d: &'a Arc<Design>, problem: &'a Problem) -> Tried<Ways<'a>> {
    let Some(p) = nameless(d, problem) else { return no(format!("part {} isn't a room void without a name", listed(&problem.parts))) };
    let name = unused_group(d, std::iter::empty(), &format!("Room {}", p.id));
    let next = p.with_header(PartHeader { group: Some(name.encode_utf16().collect::<Vec<u16>>().into()), ..p.header.clone() });
    Ok(Ways::Done((replace_parts(d, &[Arc::new(next)]), ChangeEvent::parts(vec![], vec![], vec![p.id]))))
}

// ------------------------------------------------------------------ the repairs

struct Kind {
    id: &'static str,
    /// What the repair does, in a few words: the undo step's name.
    label: &'static str,
    run: for<'a> fn(&'a Arc<Design>, &'a Problem) -> Tried<Ways<'a>>,
    /// Whether `q`, found after the repair, is the problem it was meant to fix. Most are by the same id and parts; a
    /// network-split piece or a door's untied paths may shrink without going away.
    same: fn(&Problem, &Problem) -> bool,
    /// Why the problem can be left after the repair: said when it is.
    unfixed: &'static str,
}

static KINDS: [Kind; 13] = [
    Kind { id: repair_for::PATH_NEAR_MISS, label: "Snap the path ends together", run: snap_path_ends, same: same_parts, unfixed: "the ends still miss" },
    Kind {
        id: repair_for::DOOR_PATH_UNTIED,
        label: "Tie the door's paths to its Open state",
        run: tie_path_to_door,
        same: same_first,
        unfixed: "a path through the door still isn't tied to the door",
    },
    Kind {
        id: repair_for::VOID_PAST_WALL,
        label: "Set the room void back inside its room",
        run: shrink_void_inside_room,
        // The same void past its walls, whichever walls the corners left now pass through.
        same: same_first,
        unfixed: "the rebuilt void still reaches past the room's walls",
    },
    Kind { id: repair_for::VOID_NOT_CLOSED, label: "Rebuild the room void as a closed shell", run: close_void_shell, same: same_parts, unfixed: "the rebuilt void is still open" },
    Kind {
        id: repair_for::NETWORK_SPLIT,
        label: "Join the walk-path network",
        run: join_network,
        same: shares_a_part,
        unfixed: "the walk-path generator can't join this piece to the main network (no room in sight of it leads there: a deck reached only by a lift or ladder that isn't wired, or a room with no door)",
    },
    Kind {
        id: repair_for::TURRET_VIEW_TURNED,
        label: "Turn the turret's view the right way up",
        run: turn_turret_view,
        same: same_parts,
        unfixed: "the turret's view is still turned over",
    },
    Kind { id: repair_for::GEAR_REFUSED, label: "Store the landing gear landed", run: store_gear_landed, same: same_first, unfixed: "the landing gear is still stored flying" },
    Kind {
        id: repair_for::GEAR_NO_OBSTRUCTION,
        label: "Have the landing gear's collision shapes made",
        run: make_gear_solid,
        same: same_first,
        unfixed: "the landing gear still lacks a collision shape",
    },
    Kind { id: repair_for::HULL_UNSTREAMLINED, label: "Make the hull Atmospheric", run: streamline_hull, same: same_parts, unfixed: "the hull is still Unstreamlined" },
    Kind { id: repair_for::PIECE_INSIDE_OUT, label: "Turn the faces to look outward", run: turn_piece_outward, same: shares_a_part, unfixed: "a piece still looks inward" },
    Kind { id: repair_for::TURRET_UNUSED_FRAMES, label: "Remove the turret's unused frames", run: clear_turret_frames, same: same_first, unfixed: "the turret still stores frames" },
    Kind { id: repair_for::LAID_ON_EDGE, label: "Lay it flat on the floor", run: lay_flat, same: same_parts, unfixed: "it still stands on edge" },
    Kind { id: repair_for::ROOM_VOID_NO_GROUP, label: "Give the room a name", run: name_room, same: same_first, unfixed: "the room still has no name" },
];

/// The repairs by id, each with its label: every one `repair_for` names is there.
pub fn repairs() -> impl ExactSizeIterator<Item = (&'static str, &'static str)> {
    KINDS.iter().map(|k| (k.id, k.label))
}

fn kind_of(id: &str) -> Result<&'static Kind, SohError> {
    KINDS.iter().find(|k| k.id == id).ok_or_else(|| SohError::new(format!("there is no repair named {}", quoted(Some(&Value::Str(id.to_owned()))))))
}

/// The edit that fixes `problem` (from check_design) with a repair (the problem's `repair`), as one undoable step:
/// - snap-path-ends (path-near-miss): the two ends meet exactly;
/// - tie-path-to-door (door-path-untied): the paths through the door that aren't tied to it, tied to its Open state;
/// - shrink-void-inside-room (void-past-wall): the room's void rebuilt with generate_room_void, or, for a room that can't
///   rebuild it, the corners past the walls pulled back inside them;
/// - close-void-shell (void-not-closed): the room's void rebuilt with generate_room_void, or, for a void no room can rebuild,
///   its holes filled with flat faces;
/// - join-network (network-split): generate_walk_paths with replace false;
/// - turn-turret-view (turret-view-turned): the turret's gun axis turned over and its base limits swapped and turned over;
/// - store-gear-landed (gear-refused): the gear stored in its Extended state;
/// - make-gear-solid (gear-no-obstruction): each state without a collision shape gets one that Finalize makes again;
/// - streamline-hull (hull-unstreamlined): the streamlining set to Atmospheric;
/// - turn-piece-outward (piece-inside-out): the pieces turned to look outward;
/// - clear-turret-frames (turret-unused-frames): the turret's firing and reloading frames dropped;
/// - lay-flat (laid-on-edge): the part turned flat on the floor under its middle;
/// - name-room (room-void-no-group): the room void given a name, that of its room in the app.
///
/// `new` refuses an unknown repair and one that doesn't repair that problem. `run` refuses, saying it is "not applicable" and
/// why, and leaves the design unchanged: when the design no longer has the problem (so a second application refuses), when the
/// repair can't fix it there (a hole whose rim isn't planar, say) or would leave it, and when it would make some designer
/// warning more common. A void repair tries the room's rebuild first and its geometric fallback when the rebuild refuses or
/// fails those guards (a void rebuilt back from a doorway it reached through leaves a void-gap there); refused only when both
/// fail, naming why each did.
#[derive(Clone)]
pub struct Repair {
    kind: &'static Kind,
    problem: Problem,
}

impl Repair {
    fn new(kind: &'static Kind, problem: Problem) -> Result<Repair, SohError> {
        if repair_of(&problem.id) != Some(kind.id) {
            return Err(SohError::new(format!("{} doesn't repair {}", kind.id, problem.id)));
        }
        Ok(Repair { kind, problem })
    }

    /// The repair of that id for that problem.
    pub fn of(repair_id: &str, problem: Problem) -> Result<Repair, SohError> {
        Repair::new(kind_of(repair_id)?, problem)
    }

    /// Why the result doesn't pass the guards, or None when it does.
    fn fails(&self, d: &Arc<Design>, after: &Arc<Design>) -> Result<Option<String>, SohError> {
        if still_has(after, &self.problem, self.kind.same)? {
            return Ok(Some(format!("it would not fix it: {}", self.kind.unfixed)));
        }
        // A repair never makes the design worse: no designer warning may become more common.
        let before = warning_counts(d)?;
        let mut worse = vec![];
        for (id, n) in warning_counts(after)?.iter() {
            match n.saturating_sub(before.get(id).copied().unwrap_or(0)) {
                0 => {}
                1 => worse.push(id.clone()),
                k => worse.push(format!("{k} {id}")),
            }
        }
        Ok((!worse.is_empty()).then(|| format!("it would raise new warnings ({})", worse.join(", "))))
    }

    /// The repair's work on a design.
    pub fn apply(&self, d: &Arc<Design>) -> Result<(Arc<Design>, ChangeEvent), SohError> {
        let refused = |why: String| Err(SohError::new(format!("{} is not applicable: {why}", self.kind.id)));
        if !still_has(d, &self.problem, same_parts)? {
            return refused(format!("the design no longer has this {} problem", self.problem.id));
        }
        let ways = match (self.kind.run)(d, &self.problem) {
            Ok(Ways::Done(r)) => return self.fails(d, &r.0)?.map_or(Ok(r), refused),
            Ok(Ways::Try(ways)) => ways,
            Err(Stopped::Not(why)) => return refused(why),
            Err(Stopped::Refused(e)) => return Err(e),
        };
        // Each way in turn; refused only when every one fails, naming why each did.
        let one = ways.len() == 1;
        let mut whys = vec![];
        for w in ways {
            let why = match (w.make)() {
                Ok(r) => match self.fails(d, &r.0)? {
                    None => return Ok(r),
                    Some(why) => why,
                },
                Err(Stopped::Not(why)) => why,
                Err(Stopped::Refused(e)) => return Err(e),
            };
            whys.push(if one { why } else { format!("{}: {why}", w.how) });
        }
        refused(whys.join("; "))
    }
}

impl Op for Repair {
    fn label(&self) -> String {
        self.kind.label.to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (design, told) = self.apply(before.design())?;
        if let (NAMELESS_ROOM, Some(id)) = (&self.problem.id[..], self.problem.parts.first()) {
            // A room Drydock keeps track of has a name, which its parts and its record take.
            if let Some(made) = crate::interior::rename::name_kept(before, *id)? {
                return Ok(made);
            }
        }
        if self.kind.id == repair_for::LAID_ON_EDGE {
            // A part moved whole: its record goes along, as with any other move.
            if let Some((id, m)) = flat_turn(before.design(), &self.problem)? {
                return Ok(Made::new(design, told).recording(move |c, _| follow_parts(&c, &[id], &m)));
            }
        }
        Ok(Made::new(design, told))
    }
}
