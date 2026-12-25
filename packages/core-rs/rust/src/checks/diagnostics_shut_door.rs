// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! A play note for any design (checks/diagnostics-shut-door.ts): a void tied to a door's Closed state that lets a person walk through the shut
//! door. The game tests a step against the solids other than barriers (a shut door among them) only when the step point is in no void active in
//! the current door states (AuScParts::IsPathBlocked, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5049-5082, and 4983-5014 for a
//! move of no length; a void tied to a door counts only while the door is in its state, AuScVoid::IsInsideVoid 23312-23339 and
//! CompareAssociatedDoorState 614-624). A shut door blocks a step only where the step point is in its collision shape and so is the point 2 ft +
//! 0.1 m on (AuScDoor::IsPathBlocked, 11585-11609; AuScSilhouette3d::IsPathBlocked, OpenShoresMain@5972fc2
//! src/lib/math/auscsilhouette.cpp:114-148). So a void that is active while the door is shut, and reaches into the door's collision shape, can open
//! a way through the shut door. A boarding ramp's shut-state void must stop short of the door for this reason.
//!
//! The notes are kept (kept.rs) until a part of a kind they read changes.

use crate::checks::diagnostics_collision::{live_of, told};
use crate::checks::kept::{changed, Kept, WHOLE};
use crate::checks::problem::{Problem, Severity};
use crate::companion::types::{DoorsAre, GearIs};
use crate::companion::DesignState;
use crate::format::design::Design;
use crate::format::errors::{guarded, SohError};
use crate::format::part_types::{DOOR, ENVIRONMENT_VOID, HULL_VOID, ROOM_VOID};
use crate::format::parts::{Part, PartBody, PartId};
use crate::geometry::leaf_frame::{extent, points_of};
use crate::geometry::movement::path_blocked;
use crate::geometry::obstruction::solid_silhouette;
use crate::geometry::rasterise::{part_faces, state_mesh};
use crate::geometry::rays::face_list_extents;
use crate::geometry::silhouette::{silhouette_path_blocked, Silhouette, OBSTRUCT_MARGIN_FT};
use crate::geometry::state::{compare_associated_door_state, flight_state, landed_state};
use crate::geometry::voids::{is_inside_void, tie_of, void_containing};
use crate::js::jsnum::{js_max, js_round, to_fixed};
use crate::js::map::JsSet;
use crate::model::index::Kind;
use crate::model::state_parts::DOOR_CLOSED;
use crate::planned::Makers;
use crate::vec3::{cross, dot, length_hypot, sub, Vec3};
use std::collections::HashMap;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Every id this file emits.
pub const SHUT_DOOR_DIAGNOSTIC_IDS: &[&str] = &["door-shut-void-passes"];

/// The walk through the door starts and ends this far past its mesh on each side: past its 2 ft collision padding (d_ObstructMargin,
/// OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:46) and a 0.5 m silhouette pixel (a choice).
const WALK_PAST_FT: f64 = OBSTRUCT_MARGIN_FT + 2.0;
/// The walker's step, and how far apart the walks through the door are across its face (choices).
const STEP_FT: f64 = 0.1;
const GRID_FT: f64 = 0.5;
/// The most walks tried through one door (a bound on check_design's time, a choice: a big cargo door's are spread wider).
const MAX_WALKS: f64 = 120.0;
/// The most passages found when no number is given.
const MAX_PASSAGES: usize = 8;

/// A walk through a shut door that a void tied to its Closed state opens: the door, the void, the walk's ends and the state.
#[derive(Clone)]
pub struct ShutDoorPassage {
    pub door: Arc<Part>,
    pub void: Arc<Part>,
    pub from: Vec3,
    pub to: Vec3,
    pub state: DesignState,
}

/// The ways through a door: square to its largest face, and two ways across that.
struct Through {
    u: Vec3,
    w: Vec3,
    n: Vec3,
    /// The door's extent along n.
    n0: f64,
    n1: f64,
    /// Where the walks cross the face.
    across: Vec<(f64, f64)>,
}

impl Through {
    /// None for a door with no face to walk through.
    fn new(points: &[Vec3]) -> Option<Through> {
        // The walk's way: square to the door's largest face.
        let (mut best, mut n) = (0.0, [0.0, 0.0, 1.0]);
        for [a, b, c] in points.as_chunks::<3>().0 {
            let x = cross(&sub(b, a), &sub(c, a));
            let area = length_hypot(&x);
            if area > best {
                best = area;
                n = x.map(|v| v / area);
            }
        }
        if best <= 1e-9 {
            return None;
        }
        // Two ways across the face, square to n.
        let across = cross(&n, if n[2].abs() < 0.9 { &[0.0, 0.0, 1.0] } else { &[1.0, 0.0, 0.0] });
        let l = length_hypot(&across);
        let u = across.map(|v| v / l);
        let w = cross(&n, &u);
        let ([u0, u1], [w0, w1], [n0, n1]) = (extent(points, &u), extent(points, &w), extent(points, &n));
        // GRID_FT apart, or wider on a big door, so that at most MAX_WALKS walks are tried.
        let grid = js_max(GRID_FT, (((u1 - u0) * (w1 - w0)) / MAX_WALKS).sqrt());
        let nu = js_max(1.0, js_round((u1 - u0) / grid));
        let nw = js_max(1.0, js_round((w1 - w0) / grid));
        let place = |lo: f64, hi: f64, i: u32, n: f64| lo + ((hi - lo) * (f64::from(i) + 0.5)) / n;
        let across = (0..nu as u32).flat_map(|i| (0..nw as u32).map(move |j| (place(u0, u1, i, nu), place(w0, w1, j, nw)))).collect();
        Some(Through { u, w, n, n0, n1, across })
    }

    fn at(&self, a: f64, b: f64, c: f64) -> Vec3 {
        std::array::from_fn(|k| self.u[k] * a + self.w[k] * b + self.n[k] * c)
    }

    /// Whether a point is within the door's thickness.
    fn in_slab(&self, q: &Vec3) -> bool {
        let c = dot(q, &self.n);
        c >= self.n0 - 0.05 && c <= self.n1 + 0.05
    }
}

/// The points of a walk from `a` to `b` in STEP_FT steps, both ends included.
fn steps(a: Vec3, b: Vec3) -> impl Iterator<Item = Vec3> + Clone {
    let k = js_max(1.0, (length_hypot(&sub(&b, &a)) / STEP_FT).ceil());
    (0..=k as u32).map(move |i| std::array::from_fn(|x| a[x] + ((b[x] - a[x]) * f64::from(i)) / k))
}

/// Whether the void lets the walk from `a` to `b` through the door: at a step within the door's thickness the point is in the void and in no other
/// active void, and the shut door's collision shape would block that step.
fn opens(d: &Arc<Design>, x: &Through, v: &Arc<Part>, s: &DesignState, shape: &Arc<Silhouette>, a: Vec3, b: Vec3) -> Result<bool, SohError> {
    for (p, q) in steps(a, b).zip(steps(a, b).skip(1)) {
        if x.in_slab(&q) && is_inside_void(d, v, &q, s)? && void_containing(d, &q, s, None, Some(v))?.is_none() && silhouette_path_blocked(shape, &p, &q) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether nothing stops a walker going from `a` to `b` in STEP_FT steps.
fn clear(d: &Arc<Design>, s: &DesignState, a: Vec3, b: Vec3) -> Result<bool, SohError> {
    let mut p = a;
    for q in steps(a, b).skip(1) {
        if path_blocked(d, &p, &q, s)? {
            return Ok(false);
        }
        p = q;
    }
    Ok(true)
}

/// The first walk through a shut door that void `v` opens. The walks are tested with every door shut, landed and in flight (the gear moves the hull's
/// extents, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:4961-4965).
fn passage(d: &Arc<Design>, door: &Arc<Part>, x: &Through, v: &Arc<Part>) -> Result<Option<ShutDoorPassage>, SohError> {
    for s in [landed_state(), flight_state()].map(|s| DesignState { doors: DoorsAre::Closed, ..*s }) {
        let Some(shape) = guarded(|| solid_silhouette(d, door, &s), None)? else { continue };
        for &(a, b) in &x.across {
            // Only a walk that meets the void within the door's thickness can be let through by it.
            let mut meets = false;
            let mut c = x.n0;
            while c <= x.n1 + 1e-9 && !meets {
                meets = guarded(|| is_inside_void(d, v, &x.at(a, b, c), &s), false)?;
                c += STEP_FT;
            }
            if !meets {
                continue;
            }
            let (lo, hi) = (x.at(a, b, x.n0 - WALK_PAST_FT), x.at(a, b, x.n1 + WALK_PAST_FT));
            for (from, to) in [(lo, hi), (hi, lo)] {
                if guarded(|| Ok(opens(d, x, v, &s, &shape, from, to)? && clear(d, &s, from, to)?), false)? {
                    return Ok(Some(ShutDoorPassage { door: door.clone(), void: v.clone(), from, to, state: s }));
                }
            }
        }
    }
    Ok(None)
}

/// The walks through each shut door of `d` that a void tied to its Closed state opens. Walks run straight through the door, square to its largest face,
/// GRID_FT apart over it (at most MAX_WALKS of them), from WALK_PAST_FT outside its mesh to WALK_PAST_FT inside, in STEP_FT steps, with every door shut,
/// landed and in flight. A walk counts when nothing stops it and, at some step whose point is within the door's own thickness, the point is in the void
/// (and in no other active void) and the shut door's collision shape would block the step there: the void is what let it through. Only voids whose box
/// meets the door's mesh are tried: a void that stops short of the door leaves the door blocking at the steps through it. At most `max` passages (8 when
/// left out), one per door and void; `doors` limits the doors tried (all when left out).
pub fn shut_door_passages(d: &Arc<Design>, max: Option<f64>, doors: Option<&JsSet<u32>>) -> Result<Vec<ShutDoorPassage>, SohError> {
    let max = max.map_or(MAX_PASSAGES, |m| m as usize);
    let mut out = vec![];
    let mut ties: HashMap<PartId, Vec<&Arc<Part>>> = HashMap::new();
    for v in live_of(d, &[HULL_VOID, ENVIRONMENT_VOID, ROOM_VOID]) {
        let (door, state) = tie_of(v);
        if compare_associated_door_state(state, DOOR_CLOSED) {
            ties.entry(door).or_default().push(v);
        }
    }
    for door in live_of(d, &[DOOR]) {
        if !matches!(door.body, PartBody::State(_)) || doors.is_some_and(|l| !l.has(&u32::from(door.id.0))) {
            continue;
        }
        let (Some(tied), Some(mesh)) = (ties.get(&door.id), state_mesh(door, DOOR_CLOSED)) else { continue };
        let Some(db) = face_list_extents(mesh) else { continue };
        let reaches = |v: &&&Arc<Part>| part_faces(v).and_then(face_list_extents).is_some_and(|vb| (0..3).all(|k| vb.min[k] <= db.max[k] + 0.1 && vb.max[k] >= db.min[k] - 0.1));
        let voids: Vec<_> = tied.iter().filter(reaches).collect();
        if voids.is_empty() {
            continue;
        }
        let Some(x) = Through::new(&points_of(mesh)) else { continue };
        for v in voids {
            if out.len() >= max {
                return Ok(out);
            }
            out.extend(passage(d, door, &x, v)?);
        }
    }
    Ok(out)
}

/// The kinds the notes don't read: they read the solids, the voids, what folds into a hull's collision images, lifts and build zones (as
/// diagnostics_ramp.rs).
const NOT_READ: [Kind; 7] = [Kind::Mesh, Kind::Path, Kind::Station, Kind::Crew, Kind::Turret, Kind::Light, Kind::Other];

/// The note for each passage shut_door_passages finds (see the file header).
pub fn shut_door_diagnostics(d: &Arc<Design>) -> Result<Vec<Problem>, SohError> {
    static KEPT: Kept<Arc<[Problem]>> = Kept::new(4);
    let out = KEPT.get_or(WHOLE, changed(d, &NOT_READ), || Ok(shut_door_passages(d, None, None)?.iter().map(note).collect()))?;
    Ok(out.to_vec())
}

fn at(p: &Vec3) -> String {
    let [x, y, z] = p.map(|x| to_fixed(x, 1));
    format!("({x}, {y}, {z})")
}

fn note(x: &ShutDoorPassage) -> Problem {
    let (door, void) = (x.door.id, x.void.id);
    told(
        "door-shut-void-passes",
        Severity::Note,
        format!("With door {door} shut, a person can walk through it: void {void}, tied to its Closed state, reaches into the shut door."),
        format!(
            "Void {void} is tied to door {door}'s Closed state, so the game counts it while the door is shut, and it reaches into the shut \
             door. The game tests a step against the door (and every solid but a barrier) only where the step is in no void, so inside the door's \
             thickness, where the door would stop a walker, this void lets them on: a walk from {} to {} goes through the shut door \
             ({}).",
            at(&x.from),
            at(&x.to),
            if x.state.gear == GearIs::Extended { "landed" } else { "in flight" }
        ),
        format!("Stop void {void} short of the shut door's mesh."),
        &[door, void],
        vec![x.from, x.to],
    )
}
