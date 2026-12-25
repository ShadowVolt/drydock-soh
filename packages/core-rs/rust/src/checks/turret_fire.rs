// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Where a turret points and what its shot meets on its own ship (checks/turret-fire.ts). Units are feet and radians.
//!
//! As the game does it, number for number: the muzzle and its direction, which faces stop a line of sight (geometry/sightable.rs), the sight test
//! and the path test of a shot, and which way a crew gunner looks for targets. Drydock's own: the sweep and its shares, and aiming the muzzle's own
//! line at a point.
//!
//! It sits in checks, not in geometry with the two files under it, because it reads the module catalog and the quality table, and geometry imports
//! nothing from checks.

use crate::checks::calc::c_round;
use crate::checks::data::{cid, quality_boost_f};
use crate::checks::modules::{module_info, ModuleSlot};
use crate::companion::DesignState;
use crate::format::design::Design;
use crate::format::errors::{guarded, SohError};
use crate::format::part_types::{MESH, TURRET};
use crate::format::parts::{Part, PartBody, PartId};
use crate::format::units::FEET_PER_METER;
use crate::geometry::movement::path_blocked;
use crate::geometry::obstruction::{live_parts, solid_silhouette};
use crate::geometry::ray_index::{build_ray_index, first_hits, owners_along, RayIndex};
use crate::geometry::sightable::sight_triangles;
use crate::given::stopped;
use crate::js::jsmath::{acos, asin, atan2, cos, hypot2, sin};
use crate::js::jsnum::{fround, js_max, js_min, js_round};
use crate::js::map::JsMap;
use crate::model::mat4::{identity, Mat4};
use crate::model::old_plan::compact_old_plan;
use crate::model::state_parts::{decode_turret, TurretBody};
use crate::planned::Makers;
use crate::rev::Rev;
use crate::vec3::{add, cross, distance, dot, length, scale, sub, unit_div_or_x as unit, Vec3};
use std::f64::consts::PI;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Where a turret is turned, in radians. `turn` is the gunner's own turn in the ship, free all the way round. `tilt` is the tilt of the gunner's
/// head, from -π/2 to π/2 (OpenShoresMain@063e763 src/lib/data/biology/dpbody.cpp:7035-7047). The stored pivot limits play no part: the game never
/// reads them.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pose {
    pub turn: f64,
    pub tilt: f64,
}

#[derive(Clone)]
pub struct TurretFacts {
    pub part: PartId,
    /// The module's commodity id, or None when the turret has none Drydock knows.
    pub module: Option<u16>,
    /// The range the game's report works out at the given quality, whole meters; 0 without a module.
    pub range_m: f64,
    /// Whether the gunner sees the ship upside down, as from a turret under the belly. Aiming and turning still work.
    pub view_upside_down: bool,
    /// Why its shots can't be worked out, for the user to read, or None when they can.
    pub problem: Option<String>,
}

named! {
    /// What becomes of a shot: `clear` meets nothing of its own ship; `hits` hits it; `held` has a part in the way that stops a crew gunner from
    /// shooting and lets a player's shot pass.
    pub enum ShotResult {
        Clear = "clear",
        Hits = "hits",
        Held = "held",
    }
}

#[derive(Clone)]
pub struct Shot {
    /// Where the game starts the line: 3 ft past the muzzle.
    pub from: Vec3,
    pub dir: Vec3,
    pub result: ShotResult,
    /// The first part in the way and where the line meets it, or None when there is none.
    pub part: Option<PartId>,
    pub at: Option<Vec3>,
    /// The Mesh parts the line crosses before it ends, nearest first. They stop nothing.
    pub through_mesh: Vec<PartId>,
}

#[derive(Clone)]
pub struct Sweep {
    pub part: PartId,
    pub step_deg: f64,
    /// The map's size: `turns` cells round and `tilts` from one end of the tilt to the other. sweep_pose gives a cell's middle.
    pub turns: f64,
    pub tilts: f64,
    /// 0 clear, 1 hits, 2 held; by tilt, then turn: cells[tilt * turns + turn].
    pub cells: Vec<u8>,
    /// The first part in the way in each cell, or -1.
    pub parts: Vec<i32>,
    /// How far each cell's line goes from the muzzle, ft: to the first part in the way, or to the turret's farthest range.
    pub far: Vec<f32>,
    /// Shares of the poses, each weighed by the solid angle it covers; they add to 1. Held cells are clear for a player. A direction that two poses
    /// reach counts twice: a gun drawn raised passes straight up and comes down the other side, and one drawn 30° up counts about 7% of the whole
    /// twice. A gun whose axis runs along its base axis covers no solid angle, only a circle, and its shares are parts of that circle.
    pub player: SweepPlayer,
    /// Shares of where a crew gunner looks for targets: the base axis's side of the muzzle (OpenShoresMain@063e763
    /// src/lib/atom/entities/units/daunit.cpp:1179). They add to 1, or are both 0 when the gun never points there. Directions square to the base axis
    /// count, as they do in the game.
    pub crew: SweepCrew,
    /// Every part that is the first in the way somewhere, for a player or a crew, with its share of the whole; largest first.
    pub blockers: Vec<SweepBlocker>,
}

#[derive(Clone)]
pub struct SweepPlayer {
    pub clear: f64,
    pub hits: f64,
}

#[derive(Clone)]
pub struct SweepCrew {
    pub clear: f64,
    pub stopped: f64,
}

#[derive(Clone)]
pub struct SweepBlocker {
    pub part: PartId,
    pub share: f64,
}

/// The pose that puts a muzzle's line through a point (aim_at).
#[derive(Clone)]
pub struct Aim {
    pub pose: Pose,
    /// How far the line still passes from the point.
    pub miss_ft: f64,
    /// Whether the gun tilts far enough.
    pub in_tilt: bool,
}

/// Where a shot leaves a turret and which way, in the ship's space.
#[derive(Clone, Copy)]
pub struct Muzzle {
    pub at: Vec3,
    pub dir: Vec3,
}

const HALF_PI: f64 = PI / 2.0;
/// A shot's line starts this far past the muzzle, ft (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:5799).
const START_FT: f64 = 3.0;
/// The path test runs this far past the face that was met, ft (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:5823-5826).
const PAST_HIT_FT: f64 = 1.0;

/// TurretRange at quality 255, the farthest (OpenShoresMain@063e763 src/lib/util/audef.h:2470-2474), ft: 2,500 m. A design doesn't hold its turrets'
/// quality, so a shot called clear is clear at every quality.
fn farthest_ft() -> f64 {
    static FT: OnceLock<f64> = OnceLock::new();
    *FT.get_or_init(|| fround(fround(1000.0 * FEET_PER_METER) * quality_boost_f(255.0)))
}

// ------------------------------------------------------------------ the pose

/// A rotation's rows.
type Rot = [Vec3; 3];

/// AuMatrix4x4::RotateAxis's rotation (OpenShoresMain@063e763 src/lib/math/aumatrix4x4.h:1147-1203): right-handed about `axis`, which it takes to be
/// of unit length. The angle comes from a C++ float.
fn turned(angle: f64, &[x, y, z]: &Vec3) -> Rot {
    let a = fround(angle);
    let (c, s) = (cos(a), sin(a));
    let k = 1.0 - c;
    [
        [x * x * k + c, x * y * k - z * s, x * z * k + y * s],
        [y * x * k + z * s, y * y * k + c, y * z * k - x * s],
        [z * x * k - y * s, z * y * k + x * s, z * z * k + c],
    ]
}

fn apply(r: &Rot, v: &Vec3) -> Vec3 {
    [dot(&r[0], v), dot(&r[1], v), dot(&r[2], v)]
}

/// The gun's pivot, carried round by the base.
fn gun_pivot_at(t: &TurretBody, base: &Rot) -> Vec3 {
    add(&t.base_pivot, &apply(base, &sub(&t.gun_pivot, &t.base_pivot)))
}

/// Where a shot leaves turret `t` and which way, in the ship's space: the place and the z of AuScTurret::TurretMuzzleMatrix (OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:21445-21466). The base turns about its axis through its pivot and carries the gun, which turns about its own
/// axis through its own. The direction is the stored one made square to the gun axis, since RotateToPlane takes x from the gun axis and z from
/// x × (z × x) (OpenShoresMain@063e763 src/lib/math/aumatrix4x4.cpp:54-70).
pub fn muzzle_at(t: &TurretBody, p: &Pose) -> Muzzle {
    let base = turned(p.turn, &t.base_axis);
    let gun = turned(p.tilt, &t.gun_axis);
    let at = add(&gun_pivot_at(t, &base), &apply(&base, &apply(&gun, &sub(&t.gun_emit_loc, &t.gun_pivot))));
    let z = unit(&apply(&base, &apply(&gun, &t.gun_emit_vec)));
    let x = unit(&apply(&base, &apply(&gun, &t.gun_axis)));
    Muzzle { at, dir: unit(&cross(&x, &unit(&cross(&z, &x)))) }
}

/// A turn as a matrix that brings `from` to `to`.
fn about(r: &Rot, from: &Vec3, to: &Vec3) -> Mat4 {
    let t = sub(to, &apply(r, from));
    let mut m = identity();
    for k in 0..3 {
        m[k * 4..k * 4 + 3].copy_from_slice(&r[k]);
        m[k * 4 + 3] = t[k];
    }
    m
}

/// Where the game draws the base and the gun of turret `t` (AuScTurret::TurretBaseMatrix and TurretGunMatrix, OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:21383-21399). The identity itself for a piece nothing turns, and for one whose axis is zero.
pub fn piece_matrices(t: &TurretBody, p: &Pose) -> [Mat4; 2] {
    const STILL: Rot = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let by = |angle: f64, axis: &Vec3| if angle == 0.0 || length(axis) == 0.0 { STILL } else { turned(angle, axis) };
    let (base, gun) = (by(p.turn, &t.base_axis), by(p.tilt, &t.gun_axis));
    let both: Rot = std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|k| base[r][k] * gun[k][c]).sum()));
    let still = |m: Mat4, moves: bool| if moves { m } else { identity() };
    let turns = base != STILL;
    [still(about(&base, &t.base_pivot, &t.base_pivot), turns), still(about(&both, &t.gun_pivot, &gun_pivot_at(t, &base)), turns || gun != STILL)]
}

// ------------------------------------------------------------------ what is known of a turret

/// When the sine between two axes is smaller than this, they lie along each other.
const ALONG: f64 = 1e-6;
/// How far down the view's up must point to call the view upside down. From a turret on the ship's side it is neither.
const UPSIDE_DOWN: f64 = -0.1;

/// Draft for the owner's text pass: this sentence and those in `problem_of`.
const UNREADABLE: &str = "This turret's data can't be read, so its shots can't be worked out.";

fn turret_part(d: &Design, id: PartId) -> Result<&Arc<Part>, SohError> {
    let p = d.parts.held(id).ok_or_else(|| SohError::new(format!("There is no part {id} in this design.")))?;
    if p.ty == TURRET { Ok(p) } else { Err(SohError::new(format!("Part {id} is not a turret."))) }
}

/// The turret's body, and the reason its shots can't be worked out, if there is one.
fn read_turret<'a>(d: &Arc<Design>, p: &'a Part) -> Result<(Option<&'a TurretBody>, Option<&'static str>), SohError> {
    let body = guarded(|| decode_turret(p).map(Some), None)?;
    Ok((body, problem_of(d, body)?))
}

/// A missing Base or Gun shape is no problem: the muzzle comes from the stored points and axes alone, and the game skips a shape that isn't there when
/// it draws the turret and when it tests a line of sight (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:21299-21309). Nor is a gun axis
/// along the base axis: see `circles`.
fn problem_of(d: &Arc<Design>, t: Option<&TurretBody>) -> Result<Option<&'static str>, SohError> {
    // The game tests a shot against a compact plan's own model (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:28558-28567).
    if compact_old_plan(d)?.is_some() {
        return Ok(Some("This ship still uses its old floor plan, and the game tests shots against that plan. Drydock can't work out what they hit."));
    }
    Ok(t.map_or(Some(UNREADABLE), points_problem))
}

/// What is wrong with a turret's own points and axes: `problem_of` without the ship.
pub fn points_problem(t: &TurretBody) -> Option<&'static str> {
    if ![t.base_axis, t.gun_axis, t.gun_emit_vec, t.base_pivot, t.gun_pivot, t.gun_emit_loc].as_flattened().iter().all(|x| x.is_finite()) {
        Some(UNREADABLE)
    } else if length(&t.base_axis) == 0.0 {
        Some("This turret's base axis is zero, so the base has nothing to turn about. Set the axis to see where its shots go.")
    } else if length(&t.gun_axis) == 0.0 {
        Some("This turret's gun axis is zero, so the gun has nothing to tilt about. Set the axis to see where its shots go.")
    } else if length(&t.gun_emit_vec) == 0.0 {
        Some("This turret's firing direction is zero, so its shots point nowhere. Set the direction to see where they go.")
    } else if length(&cross(&unit(&t.gun_emit_vec), &unit(&t.gun_axis))) < ALONG {
        // The muzzle's frame is then made from two vectors along each other, so its direction is what rounding leaves.
        Some(
            "This turret's gun axis runs along its barrel. The game still fires it, but Drydock can't tell where its shots go. To see that, turn the gun \
             axis across the barrel.",
        )
    } else {
        None
    }
}

/// The up of the gunner's view as drawn: y = z × x, with z against the firing direction and x the gun axis (AuScTurret::TurretSightMatrix,
/// OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:21401-21422).
fn view_up(t: &TurretBody) -> Vec3 {
    unit(&cross(&unit(&scale(&t.gun_emit_vec, -1.0)), &unit(&t.gun_axis)))
}

/// What Drydock can say of turret `id` with its module at quality `quality`. Refuses when `id` isn't a turret.
pub fn turret_facts(d: &Arc<Design>, id: PartId, quality: f64) -> Result<TurretFacts, SohError> {
    let (body, problem) = read_turret(d, turret_part(d, id)?)?;
    let module = body.and_then(|b| module_info(b.module?)).filter(|m| m.slot == ModuleSlot::Turret).map(|m| m.cid);
    Ok(TurretFacts {
        part: id,
        module,
        // As combat.rs works out the report's turret range.
        range_m: if module.is_some() { c_round(1000.0 * quality_boost_f(quality)) } else { 0.0 },
        view_upside_down: problem.is_none() && body.is_some_and(|b| view_up(b)[2] < UPSIDE_DOWN),
        problem: problem.map(str::to_owned),
    })
}

/// Turret `id`'s body. Refuses with the problem's words when its shots can't be worked out.
fn firing_turret(d: &Arc<Design>, id: PartId) -> Result<&TurretBody, SohError> {
    match read_turret(d, turret_part(d, id)?)? {
        (Some(body), None) => Ok(body),
        (_, problem) => Err(SohError::new(problem.unwrap_or(UNREADABLE))),
    }
}

// ------------------------------------------------------------------ a shot

/// Triangles, 9 numbers each, and whose each is.
struct Triangles {
    tris: Vec<f64>,
    owner: Vec<i32>,
}

/// What is built once for a design and a state.
struct Sightable {
    index: RayIndex,
    mesh: OnceLock<Triangles>,
}

/// Only the design asked about last keeps its trees: an undo history must not hold a tree for each of its designs.
fn sightable_of(d: &Arc<Design>, s: &DesignState) -> Result<Arc<Sightable>, SohError> {
    type Trees = (Rev, Vec<(DesignState, Arc<Sightable>)>);
    static KEPT: Mutex<Option<Trees>> = Mutex::new(None);
    let kept = || KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    let found = match &*kept() {
        Some((of, states)) if *of == d.rev => states.iter().find(|x| x.0 == *s).map(|x| x.1.clone()),
        _ => None,
    };
    if let Some(x) = found {
        return Ok(x);
    }
    let t = sight_triangles(d, s)?;
    let x = Arc::new(Sightable { index: build_ray_index(&t.tris, &t.owner), mesh: OnceLock::new() });
    let mut kept = kept();
    if kept.as_ref().is_none_or(|k| k.0 != d.rev) {
        *kept = Some((d.rev, vec![]));
    }
    if let Some((_, states)) = &mut *kept {
        states.push((*s, x.clone()));
    }
    Ok(x)
}

fn mesh_triangles(d: &Design) -> Triangles {
    let mut out = Triangles { tris: vec![], owner: vec![] };
    for p in d.parts.index().of_type(MESH).iter().filter_map(|i| d.parts.get(*i as usize)) {
        let PartBody::List { mesh, .. } = &p.body else { continue };
        for t in mesh.shape.pos.view().tris() {
            t.iter().for_each(|c| out.tris.extend_from_slice(&c[..]));
            out.owner.push(i32::from(p.id.0));
        }
    }
    out
}

/// Whether the turret's rounds ignore the ship that fired them. Launchers and cannons fire a missile that is told to (OpenShoresMain@063e763
/// src/lib/atom/entities/vehicles/davessel.cpp:6002), so it never meets that ship (OpenShoresMain@063e763
/// src/lib/atom/entities/vehicles/damissile.cpp:1580-1590, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:7362-7375). A turret without a
/// module Drydock knows is taken as an energy turret, the only kind that can hit its ship.
fn ignores_own_ship(t: &TurretBody) -> bool {
    matches!(t.module, Some(cid::WEAPON_LAUNCHER_TURRET_MODULE | cid::BALLISTIC_WEAPON_TURRET_MODULE))
}

/// The line of a shot (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:5796-5810): from 3 ft past the muzzle to the turret's range,
/// which counts from the muzzle.
fn shot_line(m: &Muzzle) -> [Vec3; 2] {
    [add(&m.at, &scale(&m.dir, START_FT)), add(&m.at, &scale(&m.dir, farthest_ft()))]
}

/// What becomes of a shot from `from` that meets its own ship at `at` (DaVessel::FireTurret, OpenShoresMain@063e763
/// src/lib/atom/entities/vehicles/davessel.cpp:5815-5838): when a person could walk from the start to 1 ft past the place, the game looks again without
/// the ship, and the shot goes on. A crew gunner shoots only when the first look reaches the target, whatever the turret fires (OpenShoresMain@063e763
/// src/lib/atom/entities/actors/dasentient.cpp:4793-4806).
fn result_at(d: &Arc<Design>, s: &DesignState, t: &TurretBody, from: &Vec3, at: &Vec3) -> Result<ShotResult, SohError> {
    if ignores_own_ship(t) {
        return Ok(ShotResult::Held);
    }
    let way = sub(at, from);
    let far = length(&way);
    let to = if far > 0.0 { add(at, &scale(&way, PAST_HIT_FT / far)) } else { *at };
    Ok(if path_blocked(d, from, &to, s)? { ShotResult::Hits } else { ShotResult::Held })
}

/// The shot turret `id` fires at pose `p`, with the design in state `s`. Refuses, with words for the user, when `id` isn't a turret or its shots can't be
/// worked out (turret_facts gives the same words).
pub fn shot_at(d: &Arc<Design>, id: PartId, p: &Pose, s: &DesignState) -> Result<Shot, SohError> {
    let t = firing_turret(d, id)?;
    let m = muzzle_at(t, p);
    let [from, to] = shot_line(&m);
    let x = sightable_of(d, s)?;
    let (mut owner, mut at) = (vec![0; 1], vec![0.0; 3]);
    first_hits(&x.index, &from, &to, &mut owner, &mut at);
    let hit: Option<Vec3> = (owner[0] >= 0).then(|| [at[0], at[1], at[2]]);
    let result = match &hit {
        Some(hit) => result_at(d, s, t, &from, hit)?,
        None => ShotResult::Clear,
    };
    let mesh = x.mesh.get_or_init(|| mesh_triangles(d));
    let end = hit.filter(|_| result == ShotResult::Hits).unwrap_or(to);
    Ok(Shot {
        from,
        dir: m.dir,
        result,
        part: hit.map(|_| PartId(owner[0] as u16)),
        at: hit,
        through_mesh: owners_along(&mesh.tris, &mesh.owner, &from, &end).into_iter().map(|id| PartId(id as u16)).collect(),
    })
}

// ------------------------------------------------------------------ aiming

/// The muzzle's direction at no turn: `level` cos tilt + `raised` sin tilt, since it is square to the gun axis.
struct Barrel {
    axis: Vec3,
    level: Vec3,
    raised: Vec3,
}

impl Barrel {
    fn of(t: &TurretBody) -> Barrel {
        let level = muzzle_at(t, &Pose { turn: 0.0, tilt: 0.0 }).dir;
        Barrel { axis: unit(&t.base_axis), level, raised: cross(&unit(&t.gun_axis), &level) }
    }

    /// Whether the gun axis runs along the base axis. Turn and tilt then swing the barrel round one circle, square to both, and it never leaves the
    /// circle's height. (The barrel's heights along the base axis reach as far as the sine between the two axes.)
    fn circles(&self) -> bool {
        hypot2(dot(&self.level, &self.axis), dot(&self.raised, &self.axis)) < ALONG
    }

    fn at(&self, tilt: f64) -> Vec3 {
        add(&scale(&self.level, cos(tilt)), &scale(&self.raised, sin(tilt)))
    }
}

/// An angle less than a turn past either end of -π to π, brought into it.
fn wrapped(a: f64) -> f64 {
    if a > PI {
        a - 2.0 * PI
    } else if a < -PI {
        a + 2.0 * PI
    } else {
        a
    }
}

fn clamp_tilt(a: f64) -> f64 {
    js_max(-HALF_PI, js_min(HALF_PI, a))
}

/// How far past a quarter turn a tilt may come out and still count as reached: more than a C++ float's rounding.
const TILT_SLACK: f64 = 1e-6;

/// The pose that points the muzzle along the unit vector `u`, or the nearest when no tilt in the range does, and whether one does. Not for a barrel that
/// `circles`.
fn pose_along(b: &Barrel, u: &Vec3, turn_now: f64) -> (Pose, bool) {
    // Turning keeps the barrel's height along the base axis, so the tilt must give it: reach cos(tilt - top) = wanted.
    let (up, rise) = (dot(&b.level, &b.axis), dot(&b.raised, &b.axis));
    let reach = (up * up + rise * rise).sqrt();
    let top = atan2(rise, up);
    let wanted = dot(u, &b.axis);
    let off = acos(js_max(-1.0, js_min(1.0, wanted / reach)));
    let in_range = |a: &f64| a.abs() <= HALF_PI + TILT_SLACK;
    let facing = |tilt: f64| {
        let v = b.at(tilt);
        let a = sub(&v, &scale(&b.axis, dot(&v, &b.axis)));
        let c = sub(u, &scale(&b.axis, wanted));
        // Straight along the base axis every turn is the same.
        let turn = if length(&a) < ALONG || length(&c) < ALONG { turn_now } else { atan2(dot(&b.axis, &cross(&a, &c)), dot(&a, &c)) };
        (Pose { turn: fround(turn), tilt: fround(tilt) }, (dot(&v, &b.axis) - wanted).abs())
    };
    if wanted.abs() <= reach * (1.0 + TILT_SLACK) {
        let mut exact: Vec<f64> = [wrapped(top - off), wrapped(top + off)].into_iter().filter(in_range).map(clamp_tilt).collect();
        exact.sort_by(|p, q| p.abs().total_cmp(&q.abs()));
        if let Some(tilt) = exact.first() {
            return (facing(*tilt).0, true);
        }
    }
    // The nearest is at an end of the range, or where the barrel comes closest to the base axis.
    let mut best = facing(-HALF_PI);
    for tilt in [HALF_PI].into_iter().chain([top, wrapped(top + PI)].into_iter().filter(in_range).map(clamp_tilt)) {
        let q = facing(tilt);
        if q.1 < best.1 {
            best = q;
        }
    }
    (best.0, false)
}

/// Aiming stops when the muzzle's line passes this near the point, ft, or after this many rounds.
const AIM_FT: f64 = 0.001;
const AIM_ROUNDS: usize = 20;

/// A muzzle's line and a point: how far along the line it is, and what is left beside it (or all, when it is behind).
struct OffLine {
    m: Muzzle,
    ahead: f64,
    beside: Vec3,
    miss_ft: f64,
}

fn off_line(t: &TurretBody, p: &Pose, point: &Vec3) -> OffLine {
    let m = muzzle_at(t, p);
    let way = sub(point, &m.at);
    let ahead = js_max(0.0, dot(&way, &m.dir));
    let beside = sub(&way, &scale(&m.dir, ahead));
    OffLine { m, ahead, beside, miss_ft: length(&beside) }
}

/// Aims by turns: from the gun's pivot first, as a crew gunner does, then with the aim moved by the muzzle's offset.
fn aim_by_offset(t: &TurretBody, b: &Barrel, point: &Vec3) -> Aim {
    let mut best = Aim { pose: Pose { turn: 0.0, tilt: 0.0 }, miss_ft: f64::NAN, in_tilt: false };
    let mut aim = sub(point, &t.gun_pivot);
    let mut turn = 0.0;
    for i in 0..AIM_ROUNDS {
        let (pose, in_tilt) = pose_along(b, &unit(&aim), turn);
        turn = pose.turn;
        let x = off_line(t, &pose, point);
        if i == 0 || x.miss_ft < best.miss_ft {
            best = Aim { pose, miss_ft: x.miss_ft, in_tilt };
        }
        if x.miss_ft < AIM_FT {
            break;
        }
        // Aim next from the place on the muzzle's line beside the pivot.
        let pivot = gun_pivot_at(t, &turned(pose.turn, &t.base_axis));
        aim = sub(point, &add(&x.m.at, &scale(&x.m.dir, dot(&sub(&pivot, &x.m.at), &x.m.dir))));
    }
    best
}

/// Aims a barrel that `circles`, by its turn alone: the muzzle's line passes the base axis at a fixed distance, which gives the turn. In tilt only when
/// the point is at the circle's height.
fn aim_round(t: &TurretBody, b: &Barrel, point: &Vec3) -> Aim {
    let side = cross(&b.axis, &b.level);
    let way = sub(point, &t.base_pivot);
    let (x, y) = (dot(&way, &b.level), dot(&way, &side));
    let far = (x * x + y * y).sqrt();
    let offset = dot(&sub(&t.gun_emit_loc, &t.base_pivot), &side);
    // Nearer to the axis than the line ever passes, the nearest is with the point square to the side of the axis.
    let turn = if far > 0.0 { atan2(y, x) - asin(js_max(-1.0, js_min(1.0, offset / far))) } else { 0.0 };
    let pose = Pose { turn: fround(wrapped(turn)), tilt: 0.0 };
    Aim { pose, miss_ft: off_line(t, &pose, point).miss_ft, in_tilt: dot(&sub(point, &t.gun_emit_loc), &b.axis).abs() < AIM_FT }
}

/// Refining stops after this many steps, or when the step is lost in a C++ float's rounding.
const REFINE_STEPS: usize = 40;
const REFINE_LEAST: f64 = 1e-7;

/// Lowers the miss from pose `p` on, turn and tilt together: damped least squares (Levenberg and Marquardt) on the offset beside the line. A step is taken
/// only when it lowers the miss, and the damping grows until one does. Gives the pose and its miss.
fn refined(t: &TurretBody, p: &Pose, point: &Vec3) -> (Pose, f64) {
    let mut pose = *p;
    let mut x = off_line(t, &pose, point);
    let mut damping = 1e-3;
    for _ in 0..REFINE_STEPS {
        if x.miss_ft.is_nan() || x.miss_ft <= AIM_FT / 10.0 {
            break;
        }
        let base = turned(pose.turn, &t.base_axis);
        // How the offset moves with a small swing about `axis` through `pivot`.
        let moves = |axis: &Vec3, pivot: &Vec3| {
            let v = scale(&add(&cross(axis, &sub(&x.m.at, pivot)), &scale(&cross(axis, &x.m.dir), x.ahead)), -1.0);
            if x.ahead > 0.0 { sub(&v, &scale(&x.m.dir, dot(&v, &x.m.dir))) } else { v }
        };
        let a = moves(&t.base_axis, &t.base_pivot);
        let c = moves(&apply(&base, &t.gun_axis), &gun_pivot_at(t, &base));
        let (ar, cr) = (dot(&a, &x.beside), dot(&c, &x.beside));
        // At an end of the tilt, with the way down past it, only the turn can move.
        let held = pose.tilt.abs() >= HALF_PI && -cr * pose.tilt > 0.0;
        let aa = dot(&a, &a) * (1.0 + damping) + damping;
        let cc = dot(&c, &c) * (1.0 + damping) + damping;
        let ac = if held { 0.0 } else { dot(&a, &c) };
        let det = aa * cc - ac * ac;
        let turn = (ac * cr - cc * ar) / det;
        let tilt = if held { 0.0 } else { (ac * ar - aa * cr) / det };
        if turn.abs() + tilt.abs() < REFINE_LEAST {
            break;
        }
        let next = Pose { turn: fround(wrapped(pose.turn + turn)), tilt: fround(clamp_tilt(pose.tilt + tilt)) };
        let n = off_line(t, &next, point);
        if n.miss_ft < x.miss_ft {
            pose = next;
            x = n;
            damping /= 10.0;
        } else {
            damping *= 10.0;
        }
    }
    (pose, x.miss_ft)
}

/// The pose that puts the muzzle's own line through `point`, how far that line still passes from it, and whether the gun tilts far enough (when it doesn't,
/// the pose is the nearest found). Drydock's own: a crew gunner aims from the gun's pivot and misses by the muzzle's offset. This starts as they do and
/// moves the aim by that offset. That settles for points well away from the turret, and may not for near ones, above all near the base axis, when the muzzle
/// stands off the pivot's line; turn and tilt are then refined together. No pose reaches some near points, such as one closer to the base axis than the
/// muzzle's line ever passes: miss_ft then says by how much, with in_tilt true or false. `t` must have no problem (turret_facts).
pub fn aim_at(t: &TurretBody, point: &Vec3) -> Aim {
    let b = Barrel::of(t);
    let round = b.circles();
    let first = if round { aim_round(t, &b, point) } else { aim_by_offset(t, &b, point) };
    // Off the circle's height a miss by that height is the least there is.
    let least = if round { dot(&sub(point, &t.gun_emit_loc), &b.axis) } else { 0.0 };
    if first.miss_ft <= hypot2(least, AIM_FT) {
        return first;
    }
    let (pose, miss_ft) = refined(t, &first.pose, point);
    if miss_ft >= first.miss_ft {
        return first;
    }
    Aim { pose, miss_ft, in_tilt: first.in_tilt || miss_ft < AIM_FT }
}

// ------------------------------------------------------------------ the sweep

/// The middle of a sweep's cell. Turns count from -π, tilts from -π/2.
pub fn sweep_pose(turns: f64, tilts: f64, turn: f64, tilt: f64) -> Pose {
    Pose { turn: ((2.0 * turn + 1.0) / turns - 1.0) * PI, tilt: ((2.0 * tilt + 1.0) / tilts - 1.0) * HALF_PI }
}

/// The solid angle the barrel sweeps in one whole turn between two tilts: 2π times how far its height along the base axis moves. The height is a cosine of
/// the tilt, so a row in which the barrel passes nearest to the axis is cut there. For a barrel that `circles`, every row goes round the circle once, so all
/// weigh the same.
fn row_weight(b: &Barrel, from: f64, to: f64) -> f64 {
    if b.circles() {
        return 2.0 * PI;
    }
    let (up, rise) = (dot(&b.level, &b.axis), dot(&b.raised, &b.axis));
    let height = |a: f64| up * cos(a) + rise * sin(a);
    let top = atan2(rise, up);
    let cuts = [top - PI, top, top + PI].into_iter().filter(|a| *a > from && *a < to);
    let mut sum = 0.0;
    let mut last = from;
    for cut in cuts.chain([to]) {
        sum += (height(cut) - height(last)).abs();
        last = cut;
    }
    2.0 * PI * sum
}

/// Builds the silhouettes the path test of a shot needs (path_blocked), one solid part at a time, and calls `on_step` with 0 after each. On a ship reshaped
/// in Drydock they are most of the time of its first sweep. A sweep runs this itself; run beforehand, when a turret is selected say, it leaves the sweep none
/// to build. They are kept by part and by the parts folded into it (geometry/obstruction.rs), not by this run, so it can be stopped anywhere, and one that
/// goes on after an edit only builds for the design it was given.
pub fn build_silhouettes(d: &Arc<Design>, s: &DesignState, on_step: &mut dyn FnMut(f64) -> bool) -> Result<(), SohError> {
    for p in &live_parts(d) {
        if solid_silhouette(d, p, s)?.is_some() && !on_step(0.0) {
            return Err(stopped());
        }
    }
    Ok(())
}

/// Every way turret `id` can point, in cells of `step_deg` degrees (or the nearest size that divides the circle), with what becomes of a shot through each
/// cell's middle. `on_step` gets how many rows are done: 0 after each silhouette it builds first (build_silhouettes; none for a turret whose rounds ignore the
/// ship), then after each row; false stops the sweep. Refuses as shot_at does, and for a step outside 0.5 to 45.
pub fn sweep_turret(d: &Arc<Design>, id: PartId, s: &DesignState, step_deg: f64, on_step: &mut dyn FnMut(f64) -> bool) -> Result<Sweep, SohError> {
    if !(0.5..=45.0).contains(&step_deg) {
        return Err(SohError::new("The step of a sweep must be from 0.5 to 45 degrees."));
    }
    let t = firing_turret(d, id)?;
    let sightable = sightable_of(d, s)?;
    let b = Barrel::of(t);
    let round = b.circles();
    let (turns, tilts) = (js_round(360.0 / step_deg), js_round(180.0 / step_deg));
    let (across, rows) = (turns as usize, tilts as usize);
    let mut cells = vec![0u8; across * rows];
    let mut parts = vec![-1i32; across * rows];
    let mut far = vec![farthest_ft() as f32; across * rows];
    let (mut from, mut to, mut crew_side) = (vec![], vec![], vec![]);
    let (mut owner, mut at) = (vec![0; across], vec![0.0; across * 3]);
    let (mut all, mut hits, mut crew, mut stopped_crew) = (0.0, 0.0, 0.0, 0.0);
    let mut blocked: JsMap<i32, f64> = JsMap::new();
    if !ignores_own_ship(t) {
        build_silhouettes(d, s, on_step)?;
    }
    for j in 0..rows {
        let row = j as f64;
        from.clear();
        to.clear();
        crew_side.clear();
        for i in 0..across {
            let m = muzzle_at(t, &sweep_pose(turns, tilts, i as f64, row));
            let line = shot_line(&m);
            from.extend_from_slice(&line[0]);
            to.extend_from_slice(&line[1]);
            // Round the circle every direction is square to the base axis, whatever rounding makes of it.
            crew_side.push(round || dot(&m.dir, &t.base_axis) >= 0.0);
        }
        first_hits(&sightable.index, &from, &to, &mut owner, &mut at);
        let weight = row_weight(&b, (row / tilts) * PI - HALF_PI, ((row + 1.0) / tilts) * PI - HALF_PI) / turns;
        for i in 0..across {
            all += weight;
            if crew_side[i] {
                crew += weight;
            }
            let part = owner[i];
            if part < 0 {
                continue;
            }
            let point = |of: &[f64]| [of[i * 3], of[i * 3 + 1], of[i * 3 + 2]];
            let result = result_at(d, s, t, &point(&from), &point(&at))?;
            cells[j * across + i] = match result {
                ShotResult::Clear => 0,
                ShotResult::Hits => 1,
                ShotResult::Held => 2,
            };
            parts[j * across + i] = part;
            far[j * across + i] = (START_FT + distance(&point(&from), &point(&at))) as f32;
            if result == ShotResult::Hits {
                hits += weight;
            }
            if crew_side[i] {
                stopped_crew += weight;
            }
            *blocked.get_or_set(part, || 0.0) += weight;
        }
        if !on_step(row + 1.0) {
            return Err(stopped());
        }
    }
    let mut blockers: Vec<SweepBlocker> = blocked.iter().map(|(part, w)| SweepBlocker { part: PartId(*part as u16), share: w / all }).collect();
    blockers.sort_by(|p, q| q.share.total_cmp(&p.share).then(p.part.cmp(&q.part)));
    Ok(Sweep {
        part: id,
        step_deg,
        turns,
        tilts,
        cells,
        parts,
        far,
        player: SweepPlayer { clear: 1.0 - hits / all, hits: hits / all },
        crew: if crew > 0.0 { SweepCrew { clear: 1.0 - stopped_crew / crew, stopped: stopped_crew / crew } } else { SweepCrew { clear: 0.0, stopped: 0.0 } },
        blockers,
    })
}
