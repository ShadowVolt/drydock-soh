// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Whether a straight move is blocked (geometry/movement.ts; AuScParts::IsPathBlocked, OpenShoresMain@5972fc2
//! src/lib/data/designs/auscparts.cpp:4966-5010), and how far the floor and the ceiling are from a point.
//!
//! The game walks a move in steps of at most a foot, and at each tests the barriers, then whether a void holds the step,
//! then every other solid. Here each solid near the move is first asked for the steps it could block at, by its box; no
//! other step is tested, and a void only where a solid would block. The step points are the game's running sums, so the
//! answers are the walk's.

// The comparisons are the original's, NaN and all.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use super::obstruction::{barrier_gate_open, barrier_tied_part, finalized_solid_list, in_build_zone, live_of, obstruction_model, ObstructionModel, Solid};
use super::rasterise::{each_tri, fuzzy_eq, part_faces, project3, state_mesh, tri_normal};
use super::rays::{face_intersect_ray, face_list_extents, face_normal, find_nearest_face, sight_hits};
use super::recent::once;
use super::silhouette::{is_inside_silhouette, point_on_segment, silhouette_path_blocked, OBSTRUCT_MARGIN_FT};
use super::state::{gear_state_in, PartStates};
use super::voids::{convex_void_holds, deep_inside, is_inside_any_void_ever, is_inside_stored_faces, is_inside_void, void_containing, void_containing_but, void_data, voids_meeting, voids_of};
use crate::format::part_types::{BARRIER, ENVIRONMENT_VOID, HULL, LANDING_GEAR, LIFT, ROOM_VOID};
use crate::format::parts::PartBody;
use crate::format::units::{FEET_PER_METER, HULL_SIZE_LIMIT_FT};
use crate::js::jsnum::{js_max, js_min};
use crate::mesh::Mesh;
use crate::model::bodies::lift_body;
use crate::model::index::{Box3, BoxTree};
use crate::model::settings::{setting_of, SettingValue};
use crate::model::state_parts::{G_ARTIFICIAL, G_NATURAL};
use crate::vec3::{add, box_of, distance, dot, each, scale, sub, unit_div_or_x as unit};
use crate::companion::DesignState;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::Part;
use crate::planned::Makers;
use crate::model::index::QuickMap;
use crate::rev::Rev;
use crate::vec3::{Bounds, Vec3};
use std::sync::{Arc, Mutex, PoisonError};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The longest move two points within the game's size bound can make: the diagonal of the box HULL_SIZE_LIMIT_FT around the origin (1600 m on a side), about 9,094 ft.
pub fn max_move_ft() -> f64 {
    2.0 * 3f64.sqrt() * HULL_SIZE_LIMIT_FT
}

/// Where a move is first blocked (see pathBlocker): the step point and the solid part that blocks it.
#[derive(Clone)]
pub struct PathBlock {
    /// The step point the game stopped at (`b` for a move of no length).
    pub at: Vec3,
    /// The barrier, hull, window, door or landing gear that blocked it.
    pub part: Arc<Part>,
}

/// What pathBlocker reads for a move in state `s` whose ends both lie in the box lo..hi: the grown hull extents (by value), the build zones, and, in part order, the barriers and other solids whose boxes meet the box (each part and ...
#[derive(Clone)]
pub struct PathDeps {
    pub hull: Bounds,
    /// The build zones' numbers.
    pub zones: Vec<Rev>,
    pub near: Vec<Rev>,
}

/// What heightAboveFloor read for one point (default gravity), so the answer can be confirmed after an edit (floorTraceHolds) without the floor and barrier ray tests.
/// Parts by their numbers: a trace is kept for longer than the design it was made on.
#[derive(Clone)]
pub struct FloorTrace {
    pub h: f64,
    pub p: Vec3,
    /// The barriers blockSegment tested, in order (barrierFaces); none when no void held p. One list for all the traces of a design.
    pub barriers: Arc<[Rev]>,
    /// The void holding p, then the void found at each landing point (null when none).
    pub rooms: Vec<Option<Rev>>,
    /// The landing points voidContaining was asked about: ati with roomsi excepted, answered by rooms[i + 1].
    pub at: Vec<Vec3>,
}

pub fn hull_box(d: &Arc<Design>, s: &DesignState) -> Result<Bounds, SohError> {
    let mut all: Option<Bounds> = None;
    for p in live_of(d, &[HULL, LANDING_GEAR]) {
        let mesh = match &p.body {
            PartBody::List { mesh, .. } if p.ty == HULL => Some(mesh),
            PartBody::State(_) if p.ty == LANDING_GEAR => state_mesh(p, gear_state_in(p, s)?),
            _ => None,
        };
        let Some(m) = mesh.filter(|m| m.faces() > 0) else { continue };
        let e = face_list_extents(m).unwrap_or(Bounds { min: [0.0; 3], max: [0.0; 3] });
        all = Some(all.map_or(e, |b| Bounds { min: std::array::from_fn(|k| js_min(b.min[k], e.min[k])), max: std::array::from_fn(|k| js_max(b.max[k], e.max[k])) }));
    }
    let b = all.unwrap_or(Bounds { min: [0.0; 3], max: [0.0; 3] });
    Ok(Bounds { min: b.min.map(|x| x - OBSTRUCT_MARGIN_FT), max: b.max.map(|x| x + OBSTRUCT_MARGIN_FT) })
}

pub fn path_deps(d: &Arc<Design>, s: &DesignState, lo: &Vec3, hi: &Vec3) -> Result<PathDeps, SohError> {
    let m = obstruction_model(d, s)?;
    let data = path_data(&m)?;
    let mut near = vec![];
    for barriers in [true, false] {
        for x in data.near(&m, lo, hi).filter(|x| x.0.barrier == barriers) {
            near.extend([x.0.part.rev, x.0.silhouette.rev]);
            if barriers {
                near.push(barrier_tied_part(d, &x.0.part).map_or(Rev(0), |p| p.rev));
            }
        }
    }
    voids_meeting(d, lo, hi, &mut near)?;
    Ok(PathDeps { hull: data.hull, zones: m.build_zones.iter().map(|z| z.rev).collect(), near })
}

/// Whether two PathDeps are the same: equal hull extents, and the same zones and near objects in the same order.
pub fn same_path_deps(a: &PathDeps, b: &PathDeps) -> bool {
    a.hull == b.hull && a.zones == b.zones && a.near == b.near
}

/// Whether moving from `a` to `b` is blocked in state `s`.
pub fn path_blocked(d: &Arc<Design>, a: &Vec3, b: &Vec3, s: &DesignState) -> Result<bool, SohError> {
    Ok(path_blocker(d, a, b, s)?.is_some())
}

/// The first step of the move from `a` to `b` that pathBlocked finds blocked in state `s`, with the part that blocks it (the first in part order, barriers before other solids, as IsPathBlocked tests them); null when the move isn't ...
pub fn path_blocker(d: &Arc<Design>, a: &Vec3, b: &Vec3, s: &DesignState) -> Result<Option<PathBlock>, SohError> {
    if !(distance(a, b) <= max_move_ft()) {
        return Ok(None);
    }
    path_blocker_in(&obstruction_model(d, s)?, a, b, s, &|_| Ok(true))
}

/// path_blocker in a model that is given, with the doors, gear and lifts as `s` has them: of the model's solids only those that `counts` says are
/// there. So one model with every door shut answers for all the ways the doors can stand. The hull's box is the model's.
pub(crate) fn path_blocker_in(m: &ObstructionModel, a: &Vec3, b: &Vec3, s: &dyn PartStates, counts: &dyn Fn(&Solid) -> Result<bool, SohError>) -> Result<Option<PathBlock>, SohError> {
    if !(distance(a, b) <= max_move_ft()) {
        return Ok(None);
    }
    let d = &m.design;
    let data = path_data(m)?;
    let lo = std::array::from_fn(|k| js_min(a[k], b[k]));
    let hi = std::array::from_fn(|k| js_max(a[k], b[k]));
    let in_zone = || m.build_zones.iter().any(|z| in_build_zone(z, b, None));
    let hit = |at: &Vec3, x: &Solid| Ok(Some(PathBlock { at: *at, part: x.part.clone() }));

    if fuzzy_eq(a, b) {
        if !(0..3).all(|k| b[k] >= data.hull.min[k] && b[k] <= data.hull.max[k]) {
            return Ok(None);
        }
        // Barriers first; a void that holds the point clears it of the rest.
        for barriers in [true, false] {
            for (x, _) in data.near(m, &lo, &hi).filter(|x| x.0.barrier == barriers) {
                if counts(x)? && solid_blocks(d, x, a, b) {
                    let clear = !barriers && (in_zone() || void_containing(d, b, s, None, None)?.is_some());
                    return if clear { Ok(None) } else { hit(b, x) };
                }
            }
        }
        return Ok(None);
    }

    if clip(&data.hull, a, b).is_none() {
        return Ok(None);
    }
    let steps = distance(a, b).ceil();
    let mut step_vec = sub(b, a);
    if steps > 1.0 {
        step_vec = each(step_vec, |x| x / steps);
    }
    // The steps each solid could block at, counted from 0, with a step to spare at both ends.
    let mut near: Vec<(&Solid, f64, f64)> = vec![];
    for (x, grown) in data.near(m, &lo, &hi) {
        let Some((from, to)) = clip(grown, a, b) else { continue };
        if !counts(x)? {
            continue;
        }
        // Past the point nearest the silhouette's center, every step also tests that point.
        let po = point_on_segment(&x.silhouette.center(), a, b);
        let to = if (0..3).all(|k| po[k] >= grown.min[k] && po[k] <= grown.max[k]) { 1.0 } else { to };
        near.push((x, (from * steps).floor() - 2.0, (to * steps).ceil() + 1.0));
    }
    // Barriers first, then the rest, each in part order.
    near.sort_by_key(|x| !x.0.barrier);
    let Some(&(_, mut first, _)) = near.first() else { return Ok(None) };
    let mut last = 0.0;
    for (_, from, to) in &near {
        (first, last) = (f64::min(first, *from), f64::max(last, *to));
    }
    let mut all_clear = None;
    let mut spans = None;
    let mut held: Option<Arc<Part>> = None;
    let mut step = *a;
    let mut i = 0.0;
    while i < steps && i <= last {
        step = add(&step, &step_vec);
        if i >= first {
            for &(x, from, to) in &near {
                if i < from || i > to || !solid_blocks(d, x, a, &step) {
                    continue;
                }
                if x.barrier {
                    return hit(&step, x);
                }
                // A solid would block here: unless a build zone or a void in force clears the step.
                let clear = match all_clear {
                    Some(c) => c,
                    None => *all_clear.insert(in_zone() || convex_void_holds(d, a, b, s, None)?),
                };
                if clear {
                    break;
                }
                let spans = match &spans {
                    Some(l) => l,
                    None => &*spans.insert(clear_spans(d, a, b, s)?),
                };
                let t = (i + 1.0) / steps;
                if spans.iter().any(|(from, to)| t >= *from && t <= *to) {
                    break;
                }
                if let Some(v) = &held {
                    if is_inside_void(d, v, &step, s)? {
                        break;
                    }
                }
                held = void_containing(d, &step, s, None, None)?;
                if held.is_none() {
                    return hit(&step, x);
                }
                break;
            }
            if all_clear == Some(true) && !near.iter().any(|x| x.0.barrier) {
                return Ok(None);
            }
        }
        i += 1.0;
    }
    Ok(None)
}

/// pathBlocker(d, a, b, s), remembered across designs: a move asked again keeps its answer while nothing it reads has changed since it was answered, and only re-tests the solids added near it when they are all that changed (see ...
pub fn path_blocker_memo(d: &Arc<Design>, a: &Vec3, b: &Vec3, s: &DesignState) -> Result<Option<PathBlock>, SohError> {
    // By the bits of the two ends: -0 and 0 are two moves, as they were to the original.
    let m = obstruction_model(d, s)?;
    let moves = &path_data(&m)?.moves;
    let bits = |p: &Vec3| (p[0].to_bits(), p[1].to_bits(), p[2].to_bits());
    let key = (bits(a), bits(b));
    if let Some(found) = moves.lock().unwrap_or_else(PoisonError::into_inner).get(&key) {
        return Ok(found.clone());
    }
    let found = path_blocker(d, a, b, s)?;
    let mut moves = moves.lock().unwrap_or_else(PoisonError::into_inner);
    if moves.len() >= MOVE_MEMO_MAX {
        moves.clear();
    }
    moves.insert(key, found.clone());
    Ok(found)
}

/// AuScParts::IsPathEverUnobstructed (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:4792-4829): whether `p` is free in some state.
pub fn path_ever_unobstructed(d: &Arc<Design>, p: &Vec3) -> Result<bool, SohError> {
    Ok(is_inside_any_void_ever(d, p)? || !finalized_solid_list(d)?.iter().any(|x| !x.barrier && is_inside_silhouette(&x.silhouette, p)))
}

/// A lift's m_GravityUp ((0, 0, 1) when absent or zero, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:12623-12630), or null when the body doesn't decode.
pub fn lift_gravity_up(p: &Arc<Part>) -> Result<Option<Vec3>, SohError> {
    Ok(lift_body(p).map(|b| b.up))
}

/// How far `p` is above the floor in state `s`, falling along -`gravityN` (default straight down). (`gravity_n` is [0, 0, 1] when left out.)
pub fn height_above_floor(d: &Arc<Design>, p: &Vec3, s: &DesignState, gravity_n: Option<&Vec3>) -> Result<f64, SohError> {
    Ok(floor_trace(d, p, s, gravity_n)?.h)
}

/// heightAboveFloor, with what it read (FloorTrace). (`gravity_n` is [0, 0, 1] when left out.)
pub fn floor_trace(d: &Arc<Design>, p: &Vec3, s: &DesignState, gravity_n: Option<&Vec3>) -> Result<FloorTrace, SohError> {
    let g = gravity_n.unwrap_or(&[0.0, 0.0, 1.0]);
    let mut t = FloorTrace { h: 0.0, p: *p, barriers: Arc::default(), rooms: vec![], at: vec![] };
    let (barriers, numbers) = barrier_parts(d);
    let fall = fall_from(d, p, s, g, barriers, room_at, |at, room| {
        t.at.extend(at);
        t.rooms.push(room.map(|v| v.rev));
    })?;
    if let Some(f) = fall {
        t.h = f.height;
        t.barriers = numbers.clone();
    }
    Ok(t)
}

/// Where a fall ends, with what floor_trace has no place for.
pub(crate) struct Fall {
    pub height: f64,
    /// `floorN` as AuScDesign::HeightAboveFloor leaves it (OpenShoresMain@063e763 src/lib/data/designs/auscdesign.cpp:2952-2998): of the last
    /// void's face, turned against the fall, or of a barrier's as it is stored. A face that isn't found leaves the one before; zero when
    /// none was found at all.
    pub normal: Vec3,
    /// The void the fall began in.
    pub first: Arc<Part>,
}

/// The floor under `p` as a running ship has it: floor_trace's fall, with each lift where `s` has it set and nowhere else (floor_trace takes the
/// first stop that holds the point). `barriers` is `barrier_parts` of the design. None where no void holds `p`.
pub(crate) fn floor_under(d: &Arc<Design>, p: &Vec3, s: &dyn PartStates, g: &Vec3, barriers: &[Arc<Part>]) -> Result<Option<Fall>, SohError> {
    fall_from(d, p, s, g, barriers, |v, q| room_set(v, s, q), |_, _| {})
}

/// The fall itself. `met` is told of the void holding `p`, then of each place the fall comes to and the void found there.
fn fall_from(
    d: &Arc<Design>,
    p: &Vec3,
    s: &dyn PartStates,
    g: &Vec3,
    barriers: &[Arc<Part>],
    room_of: impl for<'p> Fn(&'p Arc<Part>, &Vec3) -> Room<'p>,
    mut met: impl FnMut(Option<Vec3>, Option<&Arc<Part>>),
) -> Result<Option<Fall>, SohError> {
    let first = void_containing(d, p, s, None, None)?;
    met(None, first.as_ref());
    let Some(first) = first else { return Ok(None) };
    let mut room = first.clone();
    let mut normal = [0.0; 3];
    let mut floc = *p;
    let mut prev: Option<Arc<Part>> = None;
    for _ in 0..10 {
        let r = room_of(&room, &floc);
        let ht = if r.faces.is_some() { distance(&r.floor_loc(&floc, &scale(g, -1.0), &mut normal), &floc) } else { 0.0 };
        floc = sub(&floc, &scale(&r.up(g), ht));
        floc = block_segment(barriers, p, &floc, &mut normal);
        let next = void_containing(d, &floc, s, None, Some(&room))?;
        met(Some(floc), next.as_ref());
        let Some(next) = next.filter(|n| prev.as_ref().is_none_or(|p| p.rev != n.rev)) else { break };
        prev = Some(std::mem::replace(&mut room, next));
    }
    Ok(Some(Fall { height: distance(&floc, p), normal, first }))
}

/// Whether floorTrace(d, t.p, s) (default gravity) would give `t` again: the same barriers by identity and in order, and the same void at every point voidContaining was asked about.
pub fn floor_trace_holds(d: &Arc<Design>, s: &DesignState, t: &FloorTrace) -> Result<bool, SohError> {
    let holds = |p: &Vec3, but: Option<Rev>| Ok::<_, SohError>(void_containing_but(d, p, s, None, but)?.map(|v| v.rev));
    if holds(&t.p, None)? != t.rooms[0] {
        return Ok(false);
    }
    if t.at.is_empty() {
        return Ok(true);
    }
    let numbers = &barrier_parts(d).1;
    if !Arc::ptr_eq(numbers, &t.barriers) && *numbers != t.barriers {
        return Ok(false);
    }
    for (i, at) in t.at.iter().enumerate() {
        if holds(at, t.rooms[i])? != t.rooms[i + 1] {
            return Ok(false);
        }
    }
    Ok(true)
}

/// How far the ceiling is above `p` in state `s`, climbing along `gravityN` (default straight up). (`gravity_n` is [0, 0, 1] when left out.)
pub fn height_of_ceiling(d: &Arc<Design>, p: &Vec3, s: &DesignState, gravity_n: Option<&Vec3>) -> Result<f64, SohError> {
    let g = gravity_n.unwrap_or(&[0.0, 0.0, 1.0]);
    let Some(mut room) = void_containing(d, p, s, None, None)? else { return Ok(0.0) };
    let mut floc = *p;
    let mut prev: Option<Arc<Part>> = None;
    for _ in 0..10 {
        let r = room_at(&room, &floc);
        let ht = if r.faces.is_some() && r.ceiling { distance(&r.face_loc(&floc, g), &floc) } else { 0.0 };
        floc = add(&floc, &scale(&r.up(g), ht));
        let next = void_containing(d, &floc, s, None, Some(&room))?;
        let Some(next) = next.filter(|n| prev.as_ref().is_none_or(|p| p.rev != n.rev)) else { break };
        prev = Some(std::mem::replace(&mut room, next));
    }
    Ok(distance(&floc, p))
}

// ------------------------------------------------------------------ what a move is tested against

/// What movement keeps with an obstruction model: the hull's grown box (IsInsideHullBox), each solid's box and a tree of
/// them, and the moves asked for again (path_blocker_memo).
pub struct PathData {
    hull: Bounds,
    grown: Vec<Bounds>,
    tree: BoxTree,
    moves: Mutex<QuickMap<MoveKey, Option<PathBlock>>>,
}

type MoveKey = ((u64, u64, u64), (u64, u64, u64));

/// The most moves a model keeps.
const MOVE_MEMO_MAX: usize = 1 << 19;

fn path_data(m: &ObstructionModel) -> Result<&PathData, SohError> {
    once(&m.held.path, || {
        // Every point IsPathBlocked tests is within the extents, or margin + 0.1 m on from one that is.
        let grown: Vec<Bounds> = m
            .solids
            .iter()
            .map(|x| {
                let (e, g) = (x.silhouette.extents(), x.silhouette.margin.abs() + FEET_PER_METER / 10.0);
                Bounds { min: e.min.map(|v| v - g), max: e.max.map(|v| v + g) }
            })
            .collect();
        let tree = BoxTree::new(grown.iter().enumerate().map(|(i, b)| (Box3::around(b), i as u32)).collect());
        Ok(PathData { hull: hull_box(&m.design, &m.state)?, grown, tree, moves: Mutex::default() })
    })
}

impl PathData {
    /// The solids whose boxes meet the box lo..hi, in part order.
    fn near<'m>(&'m self, m: &'m ObstructionModel, lo: &Vec3, hi: &Vec3) -> impl Iterator<Item = (&'m Solid, &'m Bounds)> {
        let mut found = vec![];
        self.tree.meeting(&Box3::around(&Bounds { min: *lo, max: *hi }), &mut found);
        let (lo, hi) = (*lo, *hi);
        // By their places in the list: a vector's own iterator takes each step by a call that isn't inlined across codegen units.
        (0..found.len()).map(move |n| (&m.solids[found[n] as usize], &self.grown[found[n] as usize])).filter(move |(_, b)| !(0..3).any(|k| hi[k] < b.min[k] || lo[k] > b.max[k]))
    }
}

/// The solids whose collision shape holds `p`, in part order, by their boxes first (for checks/diagnostics_ramp.rs, 3A-3).
pub(crate) fn solids_at<'m>(m: &'m ObstructionModel, p: &'m Vec3) -> Result<impl Iterator<Item = &'m Solid>, SohError> {
    Ok(path_data(m)?.near(m, p, p).map(|x| x.0).filter(move |x| is_inside_silhouette(&x.silhouette, p)))
}

/// The share of the way from a to c at which the line enters a box and leaves it; None when it misses.
pub(crate) fn clip(b: &Bounds, a: &Vec3, c: &Vec3) -> Option<(f64, f64)> {
    let (mut t0, mut t1) = (0.0, 1.0);
    for i in 0..3 {
        let d = c[i] - a[i];
        if d == 0.0 {
            if a[i] < b.min[i] || a[i] > b.max[i] {
                return None;
            }
            continue;
        }
        let (mut u, mut v) = ((b.min[i] - a[i]) / d, (b.max[i] - a[i]) / d);
        if u > v {
            (u, v) = (v, u);
        }
        t0 = if u > t0 { u } else { t0 };
        t1 = if v < t1 { v } else { t1 };
        if t0 > t1 {
            return None;
        }
    }
    Some((t0, t1))
}

/// How far inside every plane of a convex void a step is clear for sure: twice what a point inside needs (voids.rs
/// CONVEX_INSET_FT), which is far more than the rounding of the summed steps.
const SPAN_INSET_FT: f64 = 0.002;

/// The stretches of the move, as shares of its way, that a convex void in force holds.
fn clear_spans(d: &Arc<Design>, a: &Vec3, b: &Vec3, s: &dyn PartStates) -> Result<Vec<(f64, f64)>, SohError> {
    let Some(all) = box_of([a, b]) else { return Ok(vec![]) };
    let mut out = vec![];
    for (_, _, v) in voids_of(d).meeting(&Box3::around(&all)) {
        let from = out.len();
        for (place, planes) in v.convex_places(s) {
            if clip(&place.bounds(), a, b).is_none() {
                continue;
            }
            let (mut t0, mut t1) = (0.0, 1.0);
            for q in planes {
                let far = |p: &Vec3| q[0] * p[0] + q[1] * p[1] + q[2] * p[2] - q[3] + SPAN_INSET_FT;
                let (ea, eb) = (far(a), far(b));
                if ea > 0.0 && eb > 0.0 {
                    t1 = -1.0;
                } else if ea > 0.0 {
                    t0 = f64::max(t0, ea / (ea - eb));
                } else if eb > 0.0 {
                    t1 = f64::min(t1, ea / (ea - eb));
                }
            }
            let mid = |t: f64| crate::vec3::lerp(a, b, t);
            if t0 < t1 && deep_inside(planes, &mid((t0 + t1) / 2.0), SPAN_INSET_FT / 2.0) {
                out.push((t0, t1));
            }
        }
        if out.len() > from && !v.gate_open(d, s)? {
            out.truncate(from);
        }
    }
    Ok(out)
}

/// Whether a solid blocks the move from `from` to `to`: a barrier that stops people (barrier_gate_open) by its silhouette and then its
/// faces (AuScBarrier::IsPathBlocked, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:25428-25451), another by its
/// silhouette alone.
fn solid_blocks(d: &Arc<Design>, x: &Solid, from: &Vec3, to: &Vec3) -> bool {
    if !silhouette_path_blocked(&x.silhouette, from, to) {
        return false;
    }
    !x.barrier || (barrier_gate_open(d, &x.part) && part_faces(&x.part).is_some_and(|m| sight_hits(m, from, to)))
}

// ------------------------------------------------------------------ floors and ceilings

/// A void as a fall or a climb through it reads it.
struct Room<'p> {
    faces: Option<&'p Arc<Mesh>>,
    /// Where a ray that meets no face is taken to end.
    miss: Vec3,
    /// Its own up, for a room with artificial gravity; None takes the caller's.
    own_up: Option<Vec3>,
    /// A lift's stop, which turns the way up with it.
    turned: Option<[f64; 16]>,
    ceiling: bool,
}

fn room_at<'p>(v: &'p Arc<Part>, p: &Vec3) -> Room<'p> {
    room_where(v, |places| places.iter().position(|m| is_inside_stored_faces(m, p)))
}

/// The same with a lift at the stop `s` has it set to, AuScLift::StopMatrixAt's (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:13891-13897).
fn room_set<'p>(v: &'p Arc<Part>, s: &dyn PartStates, p: &Vec3) -> Room<'p> {
    match void_data(v).and_then(|x| x.stop_set(s)) {
        Some(i) => room_where(v, |_| Some(i)),
        None => room_at(v, p),
    }
}

/// The way up in a void for one at `p`: its own when `own`, whatever its gravity type (AuScPart::GravityUp(stopM)), else its own only where
/// that is Artificial, and `g` otherwise (GravityUp(gravityN, stopM)); a lift's turns with its stop (OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:13911-13922, :24032-24045).
pub(crate) fn up_of(v: &Arc<Part>, s: &dyn PartStates, p: &Vec3, own: bool, g: &Vec3) -> Vec3 {
    let mut r = room_set(v, s, p);
    if own {
        r.own_up = Some(stored_up(v));
    }
    r.up(g)
}

/// m_GravityUp of a room void or a lift, whatever its gravity type; +z for any other part.
pub(crate) fn stored_up(v: &Arc<Part>) -> Vec3 {
    if v.ty == LIFT {
        return lift_body(v).map_or([0.0, 0.0, 1.0], |b| b.up);
    }
    // A stored up of zero reads as +z.
    match setting_of(v, "gravity_up") {
        Some(SettingValue::Vec3(u)) if v.ty == ROOM_VOID && *u != [0.0; 3] => *u,
        _ => [0.0, 0.0, 1.0],
    }
}

/// GravityType of a void: what a room void or a lift stores, Natural for any other.
pub(crate) fn gravity_type_of(v: &Arc<Part>) -> u8 {
    match (v.ty, setting_of(v, "gravity")) {
        (LIFT, _) => lift_body(v).map_or(G_NATURAL, |b| b.gravity),
        (ROOM_VOID, Some(SettingValue::Num(x))) => *x as u8,
        _ => G_NATURAL,
    }
}

/// `at` picks a lift's stop among its places; the first when it finds none.
fn room_where<'p>(v: &'p Arc<Part>, at: impl FnOnce(&[Arc<Mesh>]) -> Option<usize>) -> Room<'p> {
    let plain = |faces, ceiling, own_up| Room { faces, miss: [0.0; 3], own_up, turned: None, ceiling };
    match (v.ty, &v.body) {
        (ROOM_VOID, PartBody::List { mesh, .. }) => {
            let artificial = setting_of(v, "gravity") == Some(&SettingValue::Num(f64::from(G_ARTIFICIAL)));
            plain(Some(mesh), true, artificial.then(|| stored_up(v)))
        }
        (ENVIRONMENT_VOID, PartBody::List { mesh, .. }) => plain(Some(mesh), false, None),
        (LIFT, _) => {
            let Some(body) = lift_body(v).filter(|b| !b.stops.is_empty()) else { return plain(None, false, None) };
            let places = void_data(v).map_or(&[][..], |d| d.all_places());
            let i = at(places).unwrap_or(0);
            let m = &body.stops[i].matrix;
            Room { faces: places.get(i), miss: project3(m, &[0.0; 3]), own_up: (body.gravity == G_ARTIFICIAL).then_some(body.up), turned: Some(*m), ceiling: true }
        }
        _ => plain(None, false, None),
    }
}

impl Room<'_> {
    fn up(&self, g: &Vec3) -> Vec3 {
        let v = self.own_up.unwrap_or(*g);
        // AuMatrix4x4::ProjectVector.
        self.turned.map_or(v, |m| [0, 1, 2].map(|r| m[r] * v[0] + m[4 + r] * v[1] + m[8 + r] * v[2]))
    }

    /// face_loc with the face's normal, as FaceLoc's `terN` has it: turned against `dir`, and left as it is where no face is met. A lift's goes through
    /// its stop's matrix either way, so there the one before is turned with it, and a zero one becomes +x (AuScLift::FaceLoc, OpenShoresMain@063e763
    /// src/lib/data/designs/auscparts.cpp:13874-13889; AuPoint::Unit). The faces are at the stop already, so only what was left needs turning.
    fn floor_loc(&self, p: &Vec3, dir: &Vec3, normal: &mut Vec3) -> Vec3 {
        let hit = self.faces.and_then(|m| find_nearest_face(m, p, dir));
        match (&hit, self.turned) {
            (Some(f), Some(_)) => *normal = unit(&f.normal),
            (Some(f), None) => *normal = f.normal,
            (None, Some(m)) => *normal = unit(&[0, 1, 2].map(|r| m[r] * normal[0] + m[4 + r] * normal[1] + m[8 + r] * normal[2])),
            (None, None) => {}
        }
        hit.map_or(self.miss, |f| f.loc)
    }

    fn face_loc(&self, p: &Vec3, dir: &Vec3) -> Vec3 {
        self.faces.and_then(|m| find_nearest_face(m, p, dir)).map_or(self.miss, |f| f.loc)
    }
}

/// A design's barriers, and their numbers.
pub(crate) fn barrier_parts(d: &Design) -> &(Box<[Arc<Part>]>, Arc<[Rev]>) {
    d.parts.memo().barriers.get_or_init(|| {
        let parts: Box<[Arc<Part>]> = live_of(d, &[BARRIER]).into_iter().filter(|b| matches!(b.body, PartBody::List { .. })).cloned().collect();
        let numbers = parts.iter().map(|p| p.rev).collect();
        (parts, numbers)
    })
}

/// A barrier's face as a fall passes it over, kept with the mesh's shape: its box with some slack, and its triangles'
/// planes.
pub struct BarrierFace {
    bounds: Bounds,
    planes: Vec<[f64; 4]>,
}

const FACE_BOX_SLACK_FT: f64 = 1e-3;
/// A plane this close to the ray's start may be a hit wherever the face is (rays.rs tri_intersect_ray).
const PLANE_START_FT: f64 = 1e-4;

fn barrier_faces(m: &Mesh) -> &[BarrierFace] {
    m.shape.memo.get_or_init(Box::default).barrier_faces.get_or_init(|| {
        let of = |f: u32| {
            let mut bounds = Bounds { min: [f64::NEG_INFINITY; 3], max: [f64::INFINITY; 3] };
            for k in 0..3 {
                let (lo, hi) = each_tri((m, f)).flatten().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (js_min(lo, p[k]), js_max(hi, p[k])));
                if lo.is_finite() && hi.is_finite() {
                    (bounds.min[k], bounds.max[k]) = (lo - FACE_BOX_SLACK_FT, hi + FACE_BOX_SLACK_FT);
                }
            }
            let plane = |t: [Vec3; 3]| {
                let n = unit(&tri_normal(&t));
                [n[0], n[1], n[2], dot(&n, &t[0])]
            };
            BarrierFace { bounds, planes: each_tri((m, f)).map(plane).collect() }
        };
        (0..m.faces()).map(of).collect()
    })
}

/// Where a fall from `from` to `to` is stopped by a barrier's face, whatever state the barrier is tied to. `normal` becomes that face's, as it
/// is stored, and stays as it is when none stops it.
fn block_segment(barriers: &[Arc<Part>], from: &Vec3, to: &Vec3, normal: &mut Vec3) -> Vec3 {
    let mut end = *to;
    let lo: Vec3 = std::array::from_fn(|k| js_min(from[k], to[k]));
    let hi: Vec3 = std::array::from_fn(|k| js_max(from[k], to[k]));
    for m in barriers.iter().filter_map(|b| part_faces(b)) {
        if fuzzy_eq(from, &end) {
            continue;
        }
        let len = distance(from, &end);
        let vec = each(sub(&end, from), |x| x / len);
        let mut seg_len = len;
        for (k, f) in barrier_faces(m).iter().enumerate() {
            let off = (0..3).any(|k| hi[k] < f.bounds.min[k] || lo[k] > f.bounds.max[k]);
            let through = |q: &[f64; 4]| !((q[0] * from[0] + q[1] * from[1] + q[2] * from[2] - q[3]).abs() > PLANE_START_FT);
            if off && !f.planes.iter().any(through) {
                continue;
            }
            let Some(hit) = face_intersect_ray((m, k as u32), from, &vec) else { continue };
            let int_len = distance(from, &hit);
            if int_len < seg_len {
                (end, seg_len) = (hit, int_len);
                *normal = face_normal((m, k as u32));
            }
        }
    }
    end
}
