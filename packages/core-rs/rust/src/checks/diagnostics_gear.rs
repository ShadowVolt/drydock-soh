// SPDX-License-Identifier: MIT
//! What is wrong with landing gear in play (build/GEAR.md, "The checks"): judged landed with the gear down and flying with it up,
//! and nothing else is warned of. Two lists, as checkDesign is given no companion.
//!
//! What the game does with gear (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp): the ship rests on the lowest point of its
//! hull and its gear alone (7373-7387, 12750-12765); each stored state is drawn as it is and blocks by an outline grown by 2 ft
//! (12606-12613); Finalize tests one state alone for touching the hull (auscreport.cpp:1332-1424). So the other pose and the steps between
//! are nobody's to check but ours. How a crossing is told from a snug fit is in gear_solid.rs.

use crate::build::gear_builder::{made_state, out_name};
use crate::build::pieces_motion::pieces_problem;
use crate::checks::diagnostics_collision::{live_of, once_each, told};
use crate::checks::diagnostics_door_motion::{at, bounds_of, faces_in, inches, list, meet, pieces};
use crate::checks::gear_solid::{carried, Body};
use crate::checks::geometry_checks::apart_from_hull;
use crate::checks::kept::{changed, Kept, WHOLE};
use crate::checks::problem::{Problem, Severity};
use crate::companion::folding::{Folding, OutAs, FLYING};
use crate::companion::Companion;
use crate::format::design::Design;
use crate::format::errors::{guarded, SohError};
use crate::format::part_types::{DOOR, HULL, LANDING_GEAR, MESH, PATH_LADDER, ROOM, ROOM_VOID, TURRET, WINDOW};
use crate::format::parts::{part_type_name, Part, PartBody, PartId, StateId};
use crate::geometry::ground::landed_ground;
use crate::geometry::leaf_frame::{extent, leaf_frame, points_of};
use crate::geometry::movement::path_blocker_in;
use crate::geometry::obstruction::{obstruction_model, ObstructionModel, Solid};
use crate::geometry::paths::{lands_on_tail, path_segment_ends};
use crate::geometry::rasterise::{each_tri, mesh_tris, part_faces, state_mesh, tri_normal, Tri};
use crate::geometry::rays::{face_intersect_ray, face_list_extents};
use crate::geometry::silhouette::is_inside_silhouette;
use crate::geometry::state::{flight_state, landed_state, GEAR_EXTENDED, GEAR_RETRACTED};
use crate::geometry::voids::{assoc_gate_open, is_inside_stored_faces, tie_of, void_containing, VoidKind};
use crate::js::jsnum::to_fixed;
use crate::mesh::Mesh;
use crate::model::index::{Box3, BoxTree, Kind, Reads};
use crate::model::state_parts::{decode_door, decode_landing_gear, DOOR_HULL, DOOR_OPEN};
use crate::planned::Makers;
use crate::vec3::{add_scaled, cross, distance, dot, length, mid, scale, sub, Bounds, Vec3};
use std::collections::BTreeSet;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The ids `gear_diagnostics` gives, in its order.
pub const GEAR_DIAGNOSTIC_IDS: &[&str] = &["gear-below-hull", "gear-uneven", "gear-flying-apart", "gear-through-hull", "gear-blocks-way", "gear-covers-opening", "gear-refused", "gear-no-obstruction"];
/// The ids `gear_record_problems` gives.
pub const GEAR_RECORD_IDS: &[&str] = &["gear-out", "gear-pieces-cross", "gear-step-old"];

/// How much lower than the gear something must hang to be told (a choice): panel lines and decals lie closer than this to what they are on.
const LOWER_FT: f64 = 1.0 / 12.0;
/// Legs that differ by more than this are uneven (a choice).
const UNEVEN_FT: f64 = 0.25;
/// Something that ends higher over the ground than this share of its own height is no short leg, but a cover, a pod or a wing (a choice).
const LEG_SHARE: f64 = 1.0 / 3.0;
/// More loose pieces than this in one gear are taken as one.
const MOST_PIECES: usize = 1000;
/// Hull this near to where a pose of the gear is counts as touched by that pose: a leg turns round where it is set into the hull.
const POSE_REACH_FT: f64 = 0.5;
/// A cover's pose spares nothing but what it lies on: in its bay, a leg lies right over its shut cover.
const COVER_REACH_FT: f64 = 0.02;
/// How far ahead of a way out the ground must be clear of gear, and how high over it a person's middle is.
const AHEAD_FT: f64 = 4.5;
const MIDDLE_FT: f64 = 3.0;
/// Gear this near to a window or door covers what is behind it, when it is before half of it (choices).
const COVER_FT: f64 = 3.0;
const COVERED_SHARE: f64 = 0.5;
/// A step of the user's fits while it is no further off the motion than the steps beside it, and this.
const FITS_FT: f64 = 1.0;

/// The kinds these checks don't read.
const NOT_READ: [Kind; 4] = [Kind::Station, Kind::Crew, Kind::Light, Kind::Other];

/// A length as a user says it: inches under 2 ft.
fn long(ft: f64) -> String {
    if ft < 2.0 { format!("{} in", inches(ft)) } else { format!("{} ft", to_fixed(ft, 1)) }
}

fn name(p: &Part) -> String {
    match p.ty {
        LANDING_GEAR => format!("landing gear {}", p.id),
        ty => format!("{} {}", part_type_name(ty), p.id),
    }
}

fn names(parts: &[&Arc<Part>]) -> String {
    const MOST: usize = 6;
    let mut all: Vec<String> = parts.iter().take(MOST).map(|p| name(p)).collect();
    if parts.len() > MOST {
        all.push(format!("{} more", parts.len() - MOST));
    }
    list(&all)
}

fn ids(parts: &[&Arc<Part>]) -> Vec<PartId> {
    once_each(parts.iter().map(|p| p.id))
}

/// A state's mesh, when it has faces.
fn drawn(p: &Part, state: u8) -> Option<&Arc<Mesh>> {
    state_mesh(p, StateId(state)).filter(|m| m.faces() > 0)
}

fn landed(p: &Part) -> Option<&Arc<Mesh>> {
    drawn(p, GEAR_EXTENDED.0)
}

fn flying(p: &Part) -> Option<&Arc<Mesh>> {
    drawn(p, GEAR_RETRACTED.0)
}

fn middle(m: &Mesh) -> Vec3 {
    let b = bounds_of(m.shape.pos.view().iter());
    mid(&b.min, &b.max)
}

/// The lowest point of a mesh along an axis: z, or y for a ship that lands on its tail.
fn lowest(m: &Mesh, down: usize) -> Option<Vec3> {
    m.shape.pos.view().iter().copied().min_by(|a, b| a[down].total_cmp(&b[down]))
}

// ------------------------------------------------------------------ by the design alone

/// What the design alone tells, for any landing gear, Drydock's or not.
pub fn gear_diagnostics(d: &Arc<Design>) -> Result<Vec<Problem>, SohError> {
    static KEPT: Kept<Arc<[Problem]>, (crate::rev::Rev, u64)> = Kept::new(4);
    if d.parts.index().of_type(LANDING_GEAR).is_empty() {
        return Ok(vec![]);
    }
    let tail = lands_on_tail(d)?;
    let all = KEPT.get_or((WHOLE, u64::from(tail)), changed(d, &NOT_READ), || {
        let gear: Vec<&Arc<Part>> = live_of(d, &[LANDING_GEAR]).into_iter().filter(|p| matches!(p.body, PartBody::State(_))).collect();
        let mut out = vec![];
        let down = if tail { 1 } else { 2 };
        below_hull(d, &gear, down, &mut out);
        out.extend(uneven(&gear, down));
        guarded(|| flying_apart(d, &gear, &mut out), ())?;
        for p in &gear {
            out.extend(guarded(|| through_hull(d, p), None)?);
        }
        // What stands on its tail has its doors and its ground another way round.
        if !tail {
            guarded(|| blocks_way(d, &mut out), ())?;
        }
        guarded(|| covers_opening(d, &gear, &mut out), ())?;
        guarded(|| refused(d, &gear, &mut out), ())?;
        for p in &gear {
            out.extend(guarded(|| no_obstruction(p), None)?);
        }
        Ok(out.into())
    })?;
    Ok(all.to_vec())
}

/// The ship stands on its hull, or something that isn't hull reaches into the ground.
fn below_hull(d: &Design, gear: &[&Arc<Part>], down: usize, out: &mut Vec<Problem>) {
    let Some(foot) = gear.iter().filter_map(|p| lowest(landed(p)?, down)).min_by(|a, b| a[down].total_cmp(&b[down])) else { return };
    let mut stands_at = foot[down];
    let low = |types: &[u8]| -> Vec<(&Arc<Part>, Vec3)> {
        let mut all: Vec<_> = live_of(d, types).into_iter().filter_map(|p| Some((p, p.meshes().filter_map(|m| lowest(m, down)).min_by(|a, b| a[down].total_cmp(&b[down]))?))).collect();
        all.sort_by(|a, b| a.1[down].total_cmp(&b.1[down]).then(a.0.id.cmp(&b.0.id)));
        all
    };
    if let Some((hull, p)) = low(&[HULL]).first().filter(|x| x.1[down] < foot[down] - LOWER_FT) {
        let by = long(foot[down] - p[down]);
        stands_at = p[down];
        out.push(told(
            "gear-below-hull",
            Severity::Warning,
            format!("The ship stands on its hull, not on its landing gear: {} hangs {by} lower.", name(hull)),
            format!("Landed, a ship rests on the lowest point of its hull and gear. That is {} at {}, so the gear ends {by} above the ground.", name(hull), at(p)),
            format!("Make the gear reach at least {by} further down when landed, or raise that part of the hull."),
            &[hull.id],
            vec![*p, foot],
        ));
    }
    // Only hull and gear hold the ship up.
    let sunk: Vec<_> = low(&[MESH, ROOM, WINDOW, TURRET]).into_iter().filter(|x| x.1[down] < stands_at - LOWER_FT).collect();
    if let Some((_, p)) = sunk.first() {
        let parts: Vec<&Arc<Part>> = sunk.iter().map(|x| x.0).collect();
        let by = long(stands_at - p[down]);
        out.push(told(
            "gear-below-hull",
            Severity::Warning,
            format!("Landed, {} would be in the ground, by up to {by}.", names(&parts)),
            format!("A landed ship rests on its hull and landing gear alone, and nothing else holds it up. The lowest point is at {}, {by} under the ground.", at(p)),
            format!("Make the gear reach at least {by} further down when landed, or raise those parts."),
            &ids(&parts),
            sunk.iter().take(6).map(|x| x.1).collect(),
        ));
    }
}

/// What of the landed gear stands over one place: a leg with its foot and whatever hangs beside it.
struct Column {
    lo: [f64; 2],
    hi: [f64; 2],
    foot: Vec3,
    top: f64,
    of: BTreeSet<usize>,
}

/// Legs that end above the ground, as another is longer. One part may hold several legs, and one leg several parts, so what overlaps as seen
/// from below is one.
fn uneven(gear: &[&Arc<Part>], down: usize) -> Option<Problem> {
    let across = if down == 2 { [0, 1] } else { [0, 2] };
    let mut columns: Vec<Column> = vec![];
    for (i, p) in gear.iter().enumerate() {
        let Some(m) = landed(p) else { continue };
        let mut loose = pieces(m);
        if loose.len() > MOST_PIECES {
            loose = vec![(0..m.faces()).collect()];
        }
        for piece in loose {
            let points: Vec<Vec3> = piece.iter().flat_map(|f| m.shape.pos.view().iter_of(m.corners(*f)).copied()).collect();
            let Some(foot) = points.iter().copied().min_by(|a, b| a[down].total_cmp(&b[down])) else { continue };
            let b = bounds_of(&points);
            let mut c = Column { lo: across.map(|k| b.min[k]), hi: across.map(|k| b.max[k]), foot, top: b.max[down], of: [i].into() };
            // It may join several that were apart until now, and be wider for it.
            while let Some(j) = columns.iter().position(|x| (0..2).all(|k| x.lo[k] <= c.hi[k] && c.lo[k] <= x.hi[k])) {
                let x = columns.swap_remove(j);
                for k in 0..2 {
                    (c.lo[k], c.hi[k]) = (c.lo[k].min(x.lo[k]), c.hi[k].max(x.hi[k]));
                }
                c.foot = if x.foot[down] < c.foot[down] { x.foot } else { c.foot };
                c.top = c.top.max(x.top);
                c.of.extend(x.of);
            }
            columns.push(c);
        }
    }
    let ground = columns.iter().map(|c| c.foot[down]).fold(f64::INFINITY, f64::min);
    // A leg comes down to land, or never moves; a wing or a pod goes up or aside.
    let comes_down = |i: &usize, foot: f64| match (landed(gear[*i]), flying(gear[*i])) {
        (Some(a), Some(b)) => a.shape.pos.same(&b.shape.pos) || lowest(b, down).is_some_and(|p| p[down] > foot + UNEVEN_FT),
        _ => true,
    };
    let mut short: Vec<&Column> = columns
        .iter()
        .filter(|c| {
            let up = c.foot[down] - ground;
            up > UNEVEN_FT && up <= (c.top - c.foot[down]) * LEG_SHARE && c.of.iter().any(|i| comes_down(i, c.foot[down]))
        })
        .collect();
    short.sort_by(|a, b| a.of.cmp(&b.of).then(a.foot[0].total_cmp(&b.foot[0])).then(a.foot[1].total_cmp(&b.foot[1])));
    let longest = columns.iter().min_by(|a, b| a.foot[down].total_cmp(&b.foot[down]))?;
    if short.is_empty() {
        return None;
    }
    let one = short.len() == 1;
    let up = short.iter().map(|c| c.foot[down] - ground).fold(0.0, f64::max);
    let places: Vec<String> = short.iter().take(6).map(|c| format!("the leg at {} ends {} above the ground", at(&c.foot), long(c.foot[down] - ground))).collect();
    let parts: Vec<&Arc<Part>> = short.iter().chain([&longest]).flat_map(|c| &c.of).map(|i| gear[*i]).collect();
    Some(told(
        "gear-uneven",
        Severity::Warning,
        if one { format!("One leg ends {} above the ground.", long(up)) } else { format!("{} legs end above the ground, by up to {}.", short.len(), long(up)) },
        format!("A landed ship stays level and rests on its longest leg, the one at {}. So {}.", at(&longest.foot), list(&places)),
        "Make the legs end at one height when landed.",
        &ids(&parts),
        short.iter().map(|c| c.foot).chain([longest.foot]).collect(),
    ))
}

/// The flying pose by the game's own test of the landed one.
fn flying_apart(d: &Arc<Design>, gear: &[&Arc<Part>], out: &mut Vec<Problem>) -> Result<(), SohError> {
    let apart = apart_from_hull(d, flight_state())?;
    for p in gear.iter().filter(|p| apart.contains(&p.id)) {
        let Some(m) = flying(p) else { continue };
        // Gear that never moves is told of by the check of the landed pose.
        if landed(p).is_some_and(|l| l.shape.pos.same(&m.shape.pos)) {
            continue;
        }
        let place = middle(m);
        out.push(told(
            "gear-flying-apart",
            Severity::Warning,
            format!("Flying, landing gear {} floats beside the ship.", p.id),
            format!("With the gear up, landing gear {} is at {}, more than 2 ft from the hull and from any gear that touches it. Finalize tests the landed pose alone, so it says nothing.", p.id, at(&place)),
            "Change how the gear folds so that it ends in or against the hull, or empty its flying pose so that it isn't drawn in flight.",
            &[p.id],
            vec![place],
        ));
    }
    Ok(())
}

/// The first step in which gear goes through a wall of the hull or of a room where neither pose does.
fn through_hull(d: &Arc<Design>, gear: &Arc<Part>) -> Result<Option<Problem>, SohError> {
    static KEPT: Kept<Option<Problem>> = Kept::new(256);
    // Asked again only when the hull, a room or the gear itself changes: voids and their ties are none of it.
    let walls = d.parts.index().newest(Reads::of(&[Kind::Hull, Kind::Room]));
    KEPT.get_or(gear.rev, walls, || {
        let steps: Vec<(u8, &Arc<Mesh>)> = (1..FLYING).filter_map(|s| Some((s, drawn(gear, s)?))).collect();
        if steps.is_empty() {
            return Ok(None);
        }
        let all = bounds_of(steps.iter().flat_map(|x| x.1.shape.pos.view().iter()));
        let parts: Vec<(&Arc<Part>, &Arc<Mesh>, Bounds)> =
            live_of(d, &[HULL, ROOM]).into_iter().filter_map(|p| part_faces(p).and_then(|m| Some((p, m, face_list_extents(m)?)))).filter(|x| meet(&x.2, &all)).collect();
        let mut walls: Vec<(usize, Tri)> = vec![];
        for (i, (_, m, _)) in parts.iter().enumerate() {
            let mut near = vec![];
            faces_in(m, &all, &mut near);
            walls.extend(near.iter().flat_map(|f| each_tri((f.mesh, f.face))).map(|t| (i, t)));
        }
        if walls.is_empty() {
            return Ok(None);
        }
        let tree = BoxTree::new(walls.iter().enumerate().map(|(i, x)| (Box3::around(&bounds_of(&x.1)), i as u32)).collect());
        let poses: Vec<Body> = [landed(gear), flying(gear)].into_iter().flatten().flat_map(|m| Body::of_mesh(m)).collect();
        let mut near = vec![];
        for (step, m) in steps {
            let mut hits: Vec<(usize, Vec3)> = vec![];
            for body in Body::of_mesh(m) {
                // A piece that stands as in one of the poses touches what that pose touches.
                if poses.iter().any(|p| p.tris == body.tris) {
                    continue;
                }
                tree.meeting(&Box3::around(&body.all), &mut near);
                for (i, t) in near.iter().map(|k| &walls[*k as usize]) {
                    if hits.iter().any(|h| h.0 == *i) {
                        continue;
                    }
                    // Hull inside another hull part is seen by nobody. A room is, by those in it.
                    let buried = |q: &Vec3| {
                        parts[*i].0.ty == HULL
                            && parts.iter().enumerate().any(|(j, (p, m, b))| j != *i && p.ty == HULL && (0..3).all(|k| q[k] >= b.min[k] && q[k] <= b.max[k]) && is_inside_stored_faces(m, q))
                    };
                    let hit = body.cut_by(t, &mut |q| poses.iter().any(|p| p.near(q, POSE_REACH_FT)) || buried(q));
                    hits.extend(hit.map(|q| (*i, q)));
                }
            }
            if hits.is_empty() {
                continue;
            }
            hits.sort_by_key(|h| h.0);
            let hit: Vec<&Arc<Part>> = hits.iter().map(|h| parts[h.0].0).collect();
            return Ok(Some(told(
                "gear-through-hull",
                Severity::Note,
                format!("Landing gear {} goes through {} as it folds.", gear.id, names(&hit)),
                format!(
                    "At step {step} of the way from landed to flying, it is drawn through {} at {}, where it is neither landed nor flying. The game stops it nowhere.",
                    names(&hit),
                    at(&hits[0].1)
                ),
                "Cut or widen the bay there, or change how the gear folds: another hinge or slide, or covers that open before the leg moves.",
                &once_each([gear.id].into_iter().chain(hit.iter().map(|p| p.id))),
                hits.iter().map(|h| h.1).collect(),
            )));
        }
        Ok(None)
    })
}

// ------------------------------------------------------------------ ways and openings

/// Where people come out, and the straight ways on from there.
struct WayOut {
    of: PartId,
    what: String,
    /// A way is from its first point to its second.
    ways: Vec<[Vec3; 2]>,
}

const TURNS: [[f64; 2]; 8] = [[1.0, 0.0], [0.707, 0.707], [0.0, 1.0], [-0.707, 0.707], [-1.0, 0.0], [-0.707, -0.707], [0.0, -1.0], [0.707, -0.707]];

/// Every way off a spot on the ground.
fn all_round(from: Vec3) -> Vec<[Vec3; 2]> {
    TURNS.iter().map(|[x, y]| [from, [from[0] + x * AHEAD_FT, from[1] + y * AHEAD_FT, from[2]]]).collect()
}

/// The ways out of a hull door: straight on past its ramp or the voids that hold it open, in three lanes; under a hatch, any way. None where
/// it can't be told which side is outside.
fn door_way(d: &Arc<Design>, door: &Arc<Part>, ground: f64) -> Result<Option<WayOut>, SohError> {
    let Some(shut) = drawn(door, 0).filter(|_| decode_door(door).is_ok_and(|b| b.access == DOOR_HULL)) else { return Ok(None) };
    let f = leaf_frame(shut, None, None, None)?;
    // Inside is where a room is that the door itself doesn't hold open.
    let room = |way: &Vec3| -> Result<bool, SohError> {
        for far in [1.0, 2.0, 3.0, 5.0] {
            let q = add_scaled(&f.center, way, f.thick / 2.0 + far);
            if void_containing(d, &q, landed_state(), Some(&[VoidKind::Room]), None)?.is_some_and(|v| tie_of(&v).0 != door.id) {
                return Ok(true);
            }
        }
        Ok(false)
    };
    let back = scale(&f.n, -1.0);
    let out = match (room(&f.n)?, room(&back)?) {
        (true, false) => back,
        (false, true) => f.n,
        _ => return Ok(None),
    };
    let what = format!("hull door {}", door.id);
    if f.level {
        let spot = [f.center[0], f.center[1], ground + MIDDLE_FT];
        return Ok((out[2] < 0.0 && f.center[2] > spot[2]).then(|| WayOut { of: door.id, what, ways: all_round(spot) }));
    }
    let l = length(&[out[0], out[1], 0.0]);
    let ahead = [out[0] / l, out[1] / l, 0.0];
    // The ramp and what is tied to the door while it is open: the way begins where they end.
    let mut points = points_of(shut);
    points.extend(drawn(door, DOOR_OPEN.0).iter().flat_map(|m| m.shape.pos.view().iter()));
    for v in live_of(d, &[ROOM_VOID]).into_iter().filter(|v| tie_of(v) == (door.id, DOOR_OPEN)) {
        points.extend(part_faces(v).iter().flat_map(|m| m.shape.pos.view().iter()));
    }
    let end = extent(&points, &ahead)[1];
    let floor = points.iter().filter(|p| dot(p, &ahead) > end - 0.5).map(|p| p[2]).fold(f64::INFINITY, f64::min).max(ground);
    let from = add_scaled(&f.center, &ahead, end - dot(&f.center, &ahead));
    let side = [-ahead[1], ahead[0], 0.0];
    let lanes = [-0.25, 0.0, 0.25].map(|k| {
        let mut a = add_scaled(&from, &side, k * f.width);
        a[2] = floor + MIDDLE_FT;
        [a, add_scaled(&a, &ahead, AHEAD_FT)]
    });
    Ok(Some(WayOut { of: door.id, what, ways: lanes.into() }))
}

/// The ways off the foot of a ladder that ends outside, near the ground, and is there when landed.
fn ladder_way(d: &Arc<Design>, m: &ObstructionModel, ladder: &Arc<Part>, ground: f64) -> Result<Option<WayOut>, SohError> {
    let (part, state) = tie_of(ladder);
    if part != PartId(0) && !assoc_gate_open(d, part, state, landed_state())? {
        return Ok(None);
    }
    let Some([a, b]) = path_segment_ends(ladder)? else { return Ok(None) };
    let foot = if a[2] < b[2] { a } else { b };
    let near_ground = foot[2] > ground - 1.0 && foot[2] < ground + 2.0 * MIDDLE_FT;
    // Gear counts as hull to the game, and it is what is asked about.
    let aboard = || m.solids.iter().any(|x| x.part.ty != LANDING_GEAR && is_inside_silhouette(&x.silhouette, &foot));
    if !near_ground || aboard() || void_containing(d, &foot, landed_state(), None, None)?.is_some() {
        return Ok(None);
    }
    Ok(Some(WayOut { of: ladder.id, what: format!("ladder {}", ladder.id), ways: all_round(foot) }))
}

/// Landed gear in the way of those who come out, or in. Walk paths that run into gear are told by path-through-solid.
fn blocks_way(d: &Arc<Design>, out: &mut Vec<Problem>) -> Result<(), SohError> {
    let Some(ground) = landed_ground(d)? else { return Ok(()) };
    let model = obstruction_model(d, landed_state())?;
    let mut found = vec![];
    for door in live_of(d, &[DOOR]) {
        found.extend(guarded(|| door_way(d, door, ground), None)?);
    }
    for ladder in live_of(d, &[PATH_LADDER]) {
        found.extend(guarded(|| ladder_way(d, &model, ladder, ground), None)?);
    }
    for w in found {
        let blocker = |[a, b]: &[Vec3; 2], gear: bool| path_blocker_in(&model, a, b, landed_state(), &|x: &Solid| Ok((x.part.ty == LANDING_GEAR) == gear));
        let (mut open, mut hits) = (0, vec![]);
        for way in &w.ways {
            // What is shut without the gear isn't the gear's doing.
            if blocker(way, false)?.is_none() {
                open += 1;
                hits.extend(blocker(way, true)?);
            }
        }
        if open == 0 || hits.len() < open {
            continue;
        }
        let gear: Vec<&Arc<Part>> = hits.iter().map(|h| &h.part).collect();
        let gear = once_each(ids(&gear));
        let named = list(&gear);
        out.push(told(
            "gear-blocks-way",
            Severity::Warning,
            format!("Landed, landing gear {named} blocks the way at {}.", w.what),
            format!(
                "Someone who leaves by {} walks into landing gear {named} at {}, within {} ft. Landed gear blocks people by its outline from the front, the side and the top, 2 ft wider all round than it looks, and one part with several legs blocks the space between them too.",
                w.what,
                at(&hits[0].at),
                to_fixed(AHEAD_FT, 1)
            ),
            "Move the gear or the way out, or split gear that holds several legs into a part for each. A room void over the way, tied to the door's Open state, lets people through as well.",
            &once_each([w.of].into_iter().chain(gear.iter().copied())),
            vec![hits[0].at],
        ));
    }
    Ok(())
}

/// Places spread over a mesh, some 1 ft apart, each with the way its triangle faces and the area it stands for.
fn spread(m: &Mesh) -> Vec<(Vec3, Vec3, f64)> {
    const MOST: usize = 400;
    let count = m.shape.pos.len() / 3;
    let mut out = vec![];
    for t in mesh_tris(m).step_by(count.div_ceil(MOST).max(1)) {
        let area = length(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]))) / 2.0;
        if !(area > 1e-6) {
            continue;
        }
        let long = (0..3).map(|k| distance(&t[k], &t[(k + 1) % 3])).fold(0.0, f64::max);
        let n = if count > 40 { 1 } else { (long.ceil() as usize).clamp(1, 6) };
        let normal = tri_normal(&t);
        // The middles of the triangle cut into n by n like itself.
        let place = |u: f64, v: f64| add_scaled(&add_scaled(&t[0], &sub(&t[1], &t[0]), u / n as f64), &sub(&t[2], &t[0]), v / n as f64);
        for i in 0..n {
            for j in 0..n - i {
                let (u, v) = (i as f64, j as f64);
                out.push((place(u + 1.0 / 3.0, v + 1.0 / 3.0), normal, area / (n * n) as f64));
                if i + j + 1 < n {
                    out.push((place(u + 2.0 / 3.0, v + 2.0 / 3.0), normal, area / (n * n) as f64));
                }
            }
        }
    }
    out
}

/// How far along a ray a mesh is first met, up to COVER_FT.
fn met(m: &Arc<Mesh>, from: &Vec3, dir: &Vec3) -> Option<f64> {
    let way = bounds_of([from, &add_scaled(from, dir, COVER_FT)]);
    let mut near = vec![];
    faces_in(m, &way, &mut near);
    near.iter().filter_map(|f| face_intersect_ray((f.mesh, f.face), from, dir)).map(|q| distance(&q, from)).filter(|x| *x <= COVER_FT).min_by(f64::total_cmp)
}

/// Flying gear close before a window or a shut hull door.
fn covers_opening(d: &Arc<Design>, gear: &[&Arc<Part>], out: &mut Vec<Problem>) -> Result<(), SohError> {
    let up: Vec<(&Arc<Part>, &Arc<Mesh>, Bounds)> = gear.iter().filter_map(|p| flying(p).and_then(|m| Some((*p, m, face_list_extents(m)?)))).collect();
    if up.is_empty() {
        return Ok(());
    }
    let walls: Vec<(&Arc<Mesh>, Bounds)> = live_of(d, &[HULL, ROOM, MESH]).into_iter().filter_map(|p| part_faces(p).and_then(|m| Some((m, face_list_extents(m)?)))).collect();
    for p in live_of(d, &[WINDOW, DOOR]) {
        let (mesh, what) = match p.ty {
            WINDOW => (part_faces(p).filter(|m| m.faces() > 0), "window"),
            _ => (drawn(p, 0).filter(|_| decode_door(p).is_ok_and(|b| b.access == DOOR_HULL)), "hull door"),
        };
        let Some(b) = mesh.and_then(face_list_extents) else { continue };
        let b = Bounds { min: b.min.map(|x| x - COVER_FT), max: b.max.map(|x| x + COVER_FT) };
        let close: Vec<_> = up.iter().filter(|g| meet(&g.2, &b)).collect();
        let Some(mesh) = mesh.filter(|_| !close.is_empty()) else { continue };
        let around: Vec<_> = walls.iter().filter(|w| meet(&w.1, &b)).collect();
        let places = spread(mesh);
        let whole: f64 = places.iter().map(|x| x.2).sum();
        let (mut covered, mut by, mut point) = (0.0, BTreeSet::new(), None);
        for (q, n, area) in &places {
            // Which side is outside isn't asked: whatever gear is close before either side is told.
            let hit = [1.0, -1.0].into_iter().find_map(|k| {
                let dir = scale(n, k);
                let (far, g) = close.iter().filter_map(|g| Some((met(g.1, q, &dir)?, g.0))).min_by(|a, b| a.0.total_cmp(&b.0))?;
                // A wall between them is what one sees. The rim that the pane is set in is in its own plane.
                let behind = around.iter().filter_map(|w| met(w.0, q, &dir)).any(|x| x > 0.01 && x < far - 0.01);
                (!behind).then(|| (add_scaled(q, &dir, far), g.id))
            });
            if let Some((place, id)) = hit {
                covered += area;
                by.insert(id);
                point = point.or(Some(place));
            }
        }
        if covered < whole * COVERED_SHARE {
            continue;
        }
        let Some(point) = point else { continue };
        let by: Vec<PartId> = by.into_iter().collect();
        let named = list(&by);
        let effect = if p.ty == WINDOW { "all one sees through it in flight is the gear" } else { "nobody can use it in flight" };
        out.push(told(
            "gear-covers-opening",
            Severity::Warning,
            format!("Flying, landing gear {named} covers {what} {}.", p.id),
            format!("With the gear up, landing gear {named} is before {}% of {what} {}, less than {} ft away, so {effect}.", to_fixed(100.0 * covered / whole, 0), p.id, to_fixed(COVER_FT, 0)),
            format!("Change where the gear ends when flying, or move the {what}."),
            &once_each([p.id].into_iter().chain(by.iter().copied())),
            vec![point],
        ));
    }
    Ok(())
}

// ------------------------------------------------------------------ how it is stored

/// Gear stored flying, which the game's report tests in that pose, though a new ship has all its gear down.
fn refused(d: &Arc<Design>, gear: &[&Arc<Part>], out: &mut Vec<Problem>) -> Result<(), SohError> {
    let stored_up: Vec<_> = gear.iter().filter(|p| matches!(&p.body, PartBody::State(s) if s.current == GEAR_RETRACTED)).collect();
    if stored_up.is_empty() {
        return Ok(());
    }
    let (up, down) = (apart_from_hull(d, flight_state())?, apart_from_hull(d, landed_state())?);
    for p in stored_up {
        let Some(m) = landed(p) else { continue };
        let empty = flying(p).is_none();
        if (!empty && !up.contains(&p.id)) || down.contains(&p.id) {
            continue;
        }
        let why = if empty { "that pose is empty" } else { "in that pose it stands apart from the hull" };
        out.push(told(
            "gear-refused",
            Severity::Warning,
            format!("Finalize will refuse landing gear {}, as it is stored flying.", p.id),
            format!("Finalize tests gear in the pose it is stored in, and {why}. Landed, it touches the hull. Every new ship starts with its gear down, so the stored pose changes nothing else."),
            format!("Set landing gear {} to its landed pose, which the game calls Extended.", p.id),
            &[p.id],
            vec![middle(m)],
        ));
    }
    Ok(())
}

/// The poses with faces and no collision shape, when the game won't make them (AuScLandingGear::RefreshObstructionsCacheIfNeeded,
/// OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:12615-12628: it makes all of them when one that is stored isn't valid, and
/// none otherwise).
pub(crate) fn poses_unblocked(p: &Part) -> Result<Vec<StateId>, SohError> {
    let b = decode_landing_gear(p)?;
    if b.silhouettes.iter().any(|x| !x.1.valid) {
        return Ok(vec![]);
    }
    Ok([GEAR_EXTENDED, GEAR_RETRACTED].into_iter().filter(|s| drawn(p, s.0).is_some() && !b.silhouettes.iter().any(|x| x.0 == *s)).collect())
}

fn no_obstruction(p: &Arc<Part>) -> Result<Option<Problem>, SohError> {
    let without = poses_unblocked(p)?;
    let when = match without[..] {
        [] => return Ok(None),
        [GEAR_EXTENDED] => "when landed",
        [GEAR_RETRACTED] => "when flying",
        _ => "in either pose",
    };
    Ok(Some(told(
        "gear-no-obstruction",
        Severity::Warning,
        format!("People walk through landing gear {} {when}.", p.id),
        format!("Landing gear {} has no collision shape {when}, so nothing stops people there. Finalize makes the shapes again only if one that is stored is out of date, and gear made in the game's designer is stored without any.", p.id),
        "Have its collision shapes made: Drydock's repair marks them, and Finalize then makes them. In the game's designer, Refresh Obstructions does it.",
        &[p.id],
        landed(p).or(flying(p)).map(|m| middle(m)).into_iter().collect(),
    )))
}

// ------------------------------------------------------------------ by the record

/// What takes the record: pieces or a step out (an error, and it blocks Finalize), pieces that go through each other, steps of the
/// user's that no longer fit the motion. The api's gearProblems.
pub fn gear_record_problems(d: &Arc<Design>, c: &Arc<Companion>) -> Result<Vec<Problem>, SohError> {
    let mut out = vec![];
    for (id, f) in c.folding.iter().flat_map(|all| all.iter()) {
        let Some(p) = d.parts.held(*id).filter(|p| p.ty == LANDING_GEAR) else { continue };
        let Some(mesh) = landed(p) else { continue };
        if f.is_out() {
            out.push(taken_out(p, f, mesh));
            continue;
        }
        // Changed by another program: whose its faces are isn't known until the next edit of it.
        if pieces_problem(&f.pieces, mesh.faces()).is_some() {
            continue;
        }
        out.extend(pieces_cross(p, f, mesh));
        out.extend(step_old(p, f, mesh)?);
    }
    Ok(out)
}

/// A piece's or a step's name, as the parts list has it.
fn called(f: &Folding, of: OutAs) -> String {
    String::from_utf16_lossy(&out_name(f, of).to_units())
}

fn taken_out(p: &Part, f: &Folding, mesh: &Mesh) -> Problem {
    let mut what: Vec<String> = vec![];
    for o in &f.out {
        let n = called(f, o.of);
        if !what.contains(&n) {
            what.push(n);
        }
    }
    let problem = told(
        "gear-out",
        Severity::Error,
        format!("Landing gear {} is taken apart, so it can't be finalized.", p.id),
        format!("Out as Mesh parts: {}. The ship still holds the gear as it was before, so both would be in it.", list(&what)),
        "Put the pieces back into the gear, or delete those parts to leave the gear as it was.",
        &once_each([p.id].into_iter().chain(f.out.iter().map(|o| o.part))),
        vec![middle(mesh)],
    );
    Problem { blocks_finalize: true, ..problem }
}

/// The gear in one state, by its pieces.
struct Posed {
    state: u8,
    bodies: Vec<Option<Body>>,
}

/// Whether piece `a` rides on `b`, itself or by way of others.
fn rides(f: &Folding, a: usize, b: usize) -> bool {
    let mut on = f.pieces[a].on;
    for _ in 0..f.pieces.len() {
        let Some(k) = on else { return false };
        if k == f.pieces[b].key {
            return true;
        }
        on = f.pieces.iter().find(|p| p.key == k).and_then(|p| p.on);
    }
    false
}

/// Two pieces that go through each other, the first found: landed, flying, then the steps.
///
/// Pieces of a leg are modeled into one another where they join, and a foot slides inside its strut, so a crossing is spared where the same
/// two places touch in a pose too. Between a piece and the one it rides on only the steps are asked: how they join in the poses is the
/// user's to model. A cover is spared least, as the leg lies right over it when flying, and a cover that shuts through the landed leg is what
/// this is for.
fn pieces_cross(p: &Part, f: &Folding, mesh: &Arc<Mesh>) -> Option<Problem> {
    let n = f.pieces.len();
    if n < 2 {
        return None;
    }
    // Only states whose faces are the landed ones moved: a piece is the same run of them in each.
    let posed: Vec<Posed> = [0, FLYING]
        .into_iter()
        .chain(1..FLYING)
        .filter(|s| *s == 0 || f.makes(*s))
        .filter_map(|state| {
            let m = drawn(p, state).filter(|m| m.faces() == mesh.faces() && (0..m.faces()).all(|i| m.tris(i) == mesh.tris(i)))?;
            let mut from = 0;
            let bodies = f.pieces.iter().map(|x| {
                from += x.faces;
                Body::of_faces(m, from - x.faces..from)
            });
            Some(Posed { state, bodies: bodies.collect() })
        })
        .collect();
    let cover = |i: usize| f.pieces[i].moves.iter().any(|m| m.back.is_some() || m.opens.is_some());
    let pose = |x: &Posed| x.state == 0 || x.state == FLYING;
    for now in &posed {
        let poses: Vec<&Posed> = posed.iter().filter(|x| pose(x) && x.state != now.state).collect();
        for (i, j) in (0..n).flat_map(|i| (i + 1..n).map(move |j| (i, j))) {
            let (Some(a), Some(b)) = (&now.bodies[i], &now.bodies[j]) else { continue };
            let one_leg = rides(f, i, j) || rides(f, j, i);
            let strict = !one_leg && (cover(i) || cover(j));
            if !meet(&a.all, &b.all) || (one_leg && pose(now)) || (poses.is_empty() && !strict) {
                continue;
            }
            let as_in = |x: &&Posed, k: usize, own: &Body| x.bodies[k].as_ref().is_some_and(|o| o.tris == own.tris);
            if poses.iter().any(|x| as_in(x, i, a) && as_in(x, j, b)) {
                continue;
            }
            let reach = if strict { COVER_REACH_FT } else { POSE_REACH_FT };
            // A place of one piece inside the other, found again on both in the poses.
            let into = |(a, i): (&Body, usize), (b, j): (&Body, usize)| {
                a.tris.iter().enumerate().find_map(|(k, t)| {
                    let mut spared = |q: &Vec3| {
                        poses.iter().any(|x| match (&x.bodies[i], &x.bodies[j]) {
                            (Some(own), Some(other)) => other.near(&carried(q, t, &own.tris[k]), reach),
                            _ => false,
                        })
                    };
                    b.cut_by(t, &mut spared)
                })
            };
            let Some(q) = into((a, i), (b, j)).or_else(|| into((b, j), (a, i))) else { continue };
            let (one, other) = (called(f, OutAs::Piece(f.pieces[i].key)), called(f, OutAs::Piece(f.pieces[j].key)));
            let when = match now.state {
                0 => "when landed".to_owned(),
                FLYING => "when flying".to_owned(),
                s => format!("at step {s} of the way from landed to flying"),
            };
            let fix = if now.state == 0 && strict {
                "Let the cover stay open when landed, make the opening in it wider, or move its hinge."
            } else if pose(now) {
                "Change the hinge, slide or angle of one of them so that they end beside each other."
            } else {
                "Let one of them move earlier or later, or change its hinge, slide or angle."
            };
            return Some(told(
                "gear-pieces-cross",
                Severity::Note,
                format!("In landing gear {}, {one} and {other} go through each other {when}.", p.id),
                format!("They meet at {}. The game draws both and stops neither.", at(&q)),
                fix,
                &[p.id],
                vec![q],
            ));
        }
    }
    None
}

/// How far apart the sides of two boxes are, at most.
fn off(a: &Bounds, b: &Bounds) -> f64 {
    (0..3).flat_map(|k| [(a.min[k] - b.min[k]).abs(), (a.max[k] - b.max[k]).abs()]).fold(0.0, f64::max)
}

/// The boxes of each piece where the faces are still the landed ones, else the box of the whole.
fn boxes(f: &Folding, m: &Mesh, whole: bool) -> Vec<Bounds> {
    if whole {
        return vec![bounds_of(m.shape.pos.view().iter())];
    }
    let mut from = 0;
    let of = |x: &crate::companion::folding::Piece| {
        from += x.faces;
        bounds_of((from - x.faces..from).flat_map(|i| m.shape.pos.view().iter_of(m.corners(i))))
    };
    f.pieces.iter().map(of).collect()
}

/// States the user modeled that are further off the motion than a step beside them is, and FITS_FT more.
fn step_old(p: &Part, f: &Folding, mesh: &Arc<Mesh>) -> Result<Option<Problem>, SohError> {
    if f.pieces.iter().all(|x| x.moves.is_empty()) {
        return Ok(None);
    }
    let mut old: Vec<(u8, f64, Vec3)> = vec![];
    for s in f.yours.iter().copied() {
        // One left empty is empty on purpose.
        let Some(m) = drawn(p, s) else { continue };
        let whole = m.faces() != mesh.faces() || (0..m.faces()).any(|i| m.tris(i) != mesh.tris(i));
        let theirs = boxes(f, m, whole);
        let made = |k: u8| -> Result<Vec<Bounds>, SohError> { Ok(boxes(f, &*made_state(mesh, f, k)?, whole)) };
        let (before, now, after) = (made(s - 1)?, made(s)?, made((s + 1).min(FLYING))?);
        let far = (0..now.len()).filter_map(|i| {
            let step = off(&before[i], &now[i]).max(off(&after[i], &now[i]));
            let by = off(&theirs[i], &now[i]);
            (by > step + FITS_FT).then(|| (by, mid(&theirs[i].min, &theirs[i].max)))
        });
        old.extend(far.max_by(|a, b| a.0.total_cmp(&b.0)).map(|(by, at)| (s, by, at)));
    }
    if old.is_empty() {
        return Ok(None);
    }
    let step = |s: u8| if s == FLYING { "the flying pose".to_owned() } else { format!("step {s}") };
    let named = list(&old.iter().map(|x| step(x.0)).collect::<Vec<_>>());
    let places: Vec<String> = old.iter().map(|x| format!("{} is up to {} off it", step(x.0), long(x.1))).collect();
    let (verb, them) = if old.len() == 1 { ("doesn't", "it") } else { ("don't", "them") };
    Ok(Some(told(
        "gear-step-old",
        Severity::Note,
        format!("In landing gear {}, {named} {verb} fit the motion any more.", p.id),
        format!("You modeled {them} yourself, so Drydock leaves {them} as {verb_be} when the hinges, slides or times change. By the motion as it is now, {}. The gear jumps there as it folds.", list(&places), verb_be = if old.len() == 1 { "it is" } else { "they are" }),
        format!("Let Drydock make {them} again, or take {them} out, move {them} to fit and put {them} back."),
        &[p.id],
        old.iter().map(|x| x.2).collect(),
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::companion::folding::{How, Move};
    use crate::format::build::box_faces;
    use crate::format::parts::{StateBody, StateMesh};
    use crate::mesh::MeshBuilder;
    use crate::model::testing::{design, plain};
    use std::sync::OnceLock;

    type Block = (Vec3, Vec3);

    fn blocks(all: &[Block]) -> Arc<Mesh> {
        let mut b = MeshBuilder::new(12 * all.len(), 12 * all.len());
        for (lo, hi) in all {
            let m = box_faces(lo, hi);
            b.copy_faces(&m, 0..m.faces());
        }
        b.finish(None)
    }

    fn gear(id: u16, current: u8, states: &[(u8, Vec<Block>)]) -> Arc<Part> {
        let meshes = states.iter().map(|(s, b)| StateMesh { state: StateId(*s), mesh: blocks(b) }).collect();
        Arc::new(plain(id, LANDING_GEAR, 0x11, PartBody::State(Arc::new(StateBody { current: StateId(current), meshes, rest: [0].into(), memo: OnceLock::new() }))))
    }

    /// A hull of plates, so that a bay is where none is.
    fn hull(plates: &[Block]) -> Arc<Part> {
        Arc::new(plain(1, HULL, 0x11, PartBody::List { mesh: blocks(plates), suffix: [].into() }))
    }

    fn leg(x: f64, low: f64) -> Block {
        ([x, 0.0, low], [x + 1.0, 1.0, 0.0])
    }

    #[test]
    fn the_ship_stands_on_what_hangs_lowest() {
        let told = |low: f64| {
            let d = design(vec![hull(&[([0.0; 3], [20.0, 10.0, 4.0]), ([8.0, 0.0, -5.0], [9.0, 1.0, 0.0])]), gear(2, 0, &[(0, vec![leg(0.0, low)])])]);
            let mut out = vec![];
            below_hull(&d, &live_of(&d, &[LANDING_GEAR]), 2, &mut out);
            out.len()
        };
        assert_eq!([told(-4.0), told(-4.95), told(-6.0)], [1, 0, 0]);
    }

    #[test]
    fn a_short_leg_is_told_and_a_cover_that_hangs_is_not() {
        let told = |second: Block| uneven(&[&gear(2, 0, &[(0, vec![leg(0.0, -6.0), second])])], 2).is_some();
        assert_eq!([told(leg(5.0, -6.0)), told(leg(5.0, -5.8)), told(leg(5.0, -5.5)), told(leg(5.0, -2.0))], [false, false, true, false]);
    }

    /// A leg of 1 by 1 by 6 ft that slides up through the bottom plate: through an opening, one cut to its size, and none.
    #[test]
    fn a_leg_fills_its_bay_or_goes_through_the_hull() {
        let (up, side) = (|z: f64| vec![([4.0, 0.0, z], [5.0, 1.0, z + 6.0])], |x: f64| vec![([x, 0.0, 1.0], [x + 1.0, 1.0, 7.0])]);
        let plate = |x0: f64, x1: f64| ([x0, -5.0, 3.0], [x1, 5.0, 3.2]);
        let told = |plates: &[Block], g: &Arc<Part>| through_hull(&design(vec![hull(plates), g.clone()]), g).unwrap().is_some();
        // Straight up, wholly under the plate and wholly over it.
        let slide = gear(2, 0, &[(0, up(-8.0)), (5, up(0.0)), (10, up(8.0))]);
        assert_eq!([told(&[plate(0.0, 4.0), plate(5.0, 9.0)], &slide), told(&[plate(0.0, 4.05), plate(4.95, 9.0)], &slide), told(&[plate(0.0, 9.0)], &slide)], [false, false, true]);
        // Along the plate it stands in: only the place between is new to it.
        let along = gear(2, 0, &[(0, side(1.0)), (5, side(4.0)), (10, side(7.0))]);
        assert!(told(&[plate(0.0, 9.0)], &along) && !told(&[plate(0.0, 2.0), plate(7.0, 9.0)], &along));
    }

    /// A cover shut under the bay when flying, and through the leg when landed, unless it stays open.
    #[test]
    fn a_cover_that_shuts_through_the_landed_leg_is_told() {
        let shut: Block = ([0.0, 0.0, 0.0], [3.0, 3.0, 0.1]);
        let open: Block = ([-0.1, 0.0, -3.0], [0.0, 3.0, 0.0]);
        let (down, up): (Block, Block) = (([1.0, 1.0, -5.0], [2.0, 2.0, 1.0]), ([1.0, 1.0, 0.15], [2.0, 2.0, 6.15]));
        let told = |cover: Block| {
            let p = gear(2, 0, &[(0, vec![down, cover]), (10, vec![up, shut])]);
            let mesh = landed(&p).unwrap();
            let mut f = Folding::of_one_piece(1, mesh.faces() / 2, &[]);
            let how = How::Hinge { at: [0.0; 3], axis: [0.0, 1.0, 0.0], angle_deg: 90.0 };
            f.pieces.push(crate::companion::folding::Piece { key: 2, moves: vec![Move { how, go: [0.0, 0.3], back: Some([0.7, 1.0]), opens: None }], ..f.pieces[0].clone() });
            pieces_cross(&p, &f, mesh).is_some()
        };
        assert_eq!([told(shut), told(open)], [true, false]);
    }

    #[test]
    fn gear_without_collision_shapes_is_told_for_each_pose_with_faces() {
        let of = |states: &[(u8, Vec<Block>)]| poses_unblocked(&gear(2, 0, states)).unwrap();
        assert_eq!(of(&[(0, vec![leg(0.0, -6.0)]), (10, vec![])]), vec![GEAR_EXTENDED]);
        assert_eq!(of(&[(0, vec![leg(0.0, -6.0)]), (10, vec![leg(0.0, -1.0)])]), vec![GEAR_EXTENDED, GEAR_RETRACTED]);
    }
}
