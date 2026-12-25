// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! How the ship flies: its own tick, as the pilot's client has it (`vessel` is OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp, `dasc` is dasc.cpp beside it, `atom` is
//! src/lib/atom/entities/base/daatom.cpp). FLIGHT.md first.
//!
//! Everything is in the ship's frame but what `World::here` gives. The numbers are kept as the game has them: places, speeds and accelerations in doubles, what comes out of a design in floats.

use super::around::ON_GROUND_FT;
use super::frames::{Lies, Step};
use super::given::{Ms, GRAVITY};
use super::helm;
use super::orders::Word;
use super::outside::{Outside, Setting};
use super::vessel::Vessel;
use super::ship::Ship;
use super::turning::{made_long, placed, rotation, rotation_of_plane};
use super::works::{Drive, Pilot};
use super::world::{Here, Sway, World, PARSEC_FT, SYSTEM_FT};
use crate::checks::calc::calculate;
use crate::checks::combat::{combat_report, CombatValuesHitsKey};
use crate::checks::data::{streamline, CUBIC_FEET_PER_CUBIC_METER, KILOGRAMS_PER_POUND, POUNDS_PER_KILOGRAM};
use crate::checks::report::ShipReport;
use crate::geometry::rasterise::{fuzzy_eq, fuzzy_zero, FUZZ};
use crate::model::mat4::{multiply, Mat4};
use crate::vec3::{add, add_scaled, cross, dot, length, scale, sub, unit_div_or_x, Vec3};

/// SpeedOfLight: a parsec in ten minutes, 177 km/s (OpenShoresMain@063e763 src/lib/util/audef.h:1500-1504), and what each step of warp adds, five times that (:1511-1514). An FTL setting of 0 is warp 1.
pub const LIGHT_FT_S: f64 = PARSEC_FT / 600.0;
pub const WARP_FT_S: f64 = LIGHT_FT_S * 5.0;
/// The share of the ship's acceleration by a setting of 0 to 10 (vessel:11029).
pub const SHARES: [f64; 11] = [0.0, 0.0025, 0.005, 0.01, 0.02, 0.04, 0.08, 0.16, 0.32, 0.64, 1.0];
/// The most a thrust key gets to: sideways, lengthwise, up (davessel.h:999-1060, :1776-1835).
pub const MOST_THRUST: [i8; 3] = [5, 10, 7];

/// DragCoefficient: such that a body of 1 ft² falls at 176 ft/s in standard air (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.h:2833-2849). A ship has it too, and 1 ft² on every side, whatever its size (:2808-2811; davehicle.cpp:8075-8138 names none).
pub(super) const DRAG_COEFFICIENT: f32 = (GRAVITY * 2.0) as f32 / (0.05f32 * 1.0 * 176.0 * 176.0);
/// DensityOfWater, pounds a cubic foot (audef.h:1109-1112).
const WATER_LBS_FT3: f64 = 998.2071 * 0.0283168466 * POUNDS_PER_KILOGRAM;
/// IsTouchingGround: half an inch (daatom.h:3391-3399).
const TOUCHING_FT: f64 = 0.083 / 2.0;
/// d_WaterTolerance, by which the origin has to be under to count (atom:77), and the sea's depth from which water is seen to be there (IsInVisibleWater, atom:11902-11917).
const UNDER_FT: f64 = 0.083;
const SEEN_FT: f64 = 0.1;
/// OrientationSpeed (dasc:8536), radians a second about each axis.
const LEVELS_RAD_S: f64 = std::f64::consts::PI / 5.0;
/// `PosChangeTime().ElapsedSec() > 1`, which counts whole seconds (atom:687, :710-740).
const RESTS_AFTER_MS: Ms = 2_000;
const UP: Vec3 = [0.0, 0.0, 1.0];

/// What of the ship's shape and design flying asks for.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Hull {
    /// The height of its lowest point in its own frame, with its gear as it stands; of one that lands on its tail, its hindmost point. **The ground is met by this alone, right under the origin and however the ship lies**
    /// (GroundHeightAboveCG, auscparts.cpp:7373-7387): wings go through hills.
    pub lowest: f64,
    /// The box round all of it, gear in every state too.
    pub extents: Option<[Vec3; 2]>,
    /// LORI_Tail: it lands with y up.
    pub lands_on_tail: bool,
    /// MaxDrag, by the streamlining alone (auscreport.cpp:4359-4370), and whether it has none.
    pub max_drag: f32,
    pub unstreamlined: bool,
    pub mass_lbs: f32,
    /// Pounds a cubic foot: the water's own for a submersible (dasc:4782).
    pub density: f32,
    /// DesignHitsTotal and DesignHitsStructural, for `strain_second`.
    pub hits: u32,
    pub structure_hits: u32,
}

pub fn max_drag(r: &ShipReport) -> f32 {
    [256.0, 512.0, 640.0, 768.0, 832.0][(r.streamline.max(0.0) as usize).min(4)]
}

impl Hull {
    /// All of it but the lowest point, which goes by the gear.
    pub fn of(r: &ShipReport, extents: Option<[Vec3; 2]>) -> Hull {
        let c = calculate(r);
        let fight = combat_report(r, &c);
        let hits = |k| fight.hits.get(&k).map_or(0, |h| *h as u32);
        let mass_lbs = (c.mass_kg * POUNDS_PER_KILOGRAM) as f32;
        let density = if r.streamline == streamline::SUBMERSIBLE {
            WATER_LBS_FT3 as f32
        } else if r.hull_volume > 0.0 {
            mass_lbs / (r.hull_volume * CUBIC_FEET_PER_CUBIC_METER) as f32
        } else {
            0.0
        };
        Hull {
            lowest: 0.0,
            extents,
            lands_on_tail: r.landing_orient == Some(1.0),
            max_drag: max_drag(r),
            unstreamlined: r.streamline < streamline::ATMOSPHERIC,
            mass_lbs,
            density,
            hits: hits(CombatValuesHitsKey::Total),
            structure_hits: hits(CombatValuesHitsKey::Structure),
        }
    }
}

/// What the flight asks of the world it is in: Preview's own, or the smooth one of the box's recordings.
pub trait Around {
    fn here(&self, at: &Vec3) -> Here;
    /// TerrainNormal under a place.
    fn normal(&self, at: &Vec3) -> Vec3;
    /// MSLAtmosphereDensity.
    fn sea_level_air(&self, of: Sway) -> f32;
}

impl Around for World {
    fn here(&self, at: &Vec3) -> Here {
        World::here(self, at)
    }
    fn normal(&self, at: &Vec3) -> Vec3 {
        World::normal(self, at)
    }
    fn sea_level_air(&self, of: Sway) -> f32 {
        if let Sway::Globe(k) = of { self.globes[k].air } else { 0.0 }
    }
}

/// How the ship stands to what is under it, asked at the start of a tick and again after the move.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Stands {
    pub here: Here,
    /// The air's density at the level of that world's sea.
    pub sea_level_air: f32,
    /// The local up, and which way the ground faces (up when the ship isn't on it), in the ship's frame.
    pub up: Vec3,
    pub normal: Vec3,
    /// m_FallDist: of the lowest point over the ground, negative under it; None where there is no ground, or it is under the top of no shell of air.
    pub hangs: Option<f64>,
    /// IsOnGround (under 3 inches) and IsTouchingGround (half an inch).
    pub on_ground: bool,
    pub touching: bool,
    /// IsInWater: some of the ship is wet. IsInVisibleWater: the same, and the sea there isn't a mere film.
    pub wet: bool,
    pub in_water: bool,
    /// IsOnWater: the origin is within 3 inches of the surface. IsCGSubmerged: it is under it.
    pub on_water: bool,
    pub submerged: bool,
    /// How deep the origin is.
    pub deep_ft: f64,
    /// m_WaterDepth: **how deep the sea is there, from its surface to its bottom** (atom:4078). The turn rate goes by this, not by how deep the ship is.
    pub sea_ft: f64,
}

/// What came of a tick.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Flown {
    /// `Run::ship_went` applies it, and carries all that is outside.
    pub step: Step,
    pub held_up: bool,
}

/// A tick of `ms` of the ship, with a pilot or without: DaVessel::TickMovement (vessel:16576-16600) over DaAtom::TickMovement (atom:487-773). `in_the_way`: whether someone stops a move by so much, in the ship's frame.
///
/// 1. what isn't heard any longer lapses by a step: the client does that before its movement too (dasc:11565);
/// 2. held where it was put, until its drive has worked once (ours);
/// 3. woken (`wakes`);
/// 4. on the ground, leveled to it (`leveled`);
/// 5. the speed: `v += acceleration t`, then drag and friction off each axis, never past 0 (`sped`);
/// 6. the speed's limits: warp, safe speed, light (`limited`);
/// 7. out of the ground at once, then the move, onto it and no farther (`moved`);
/// 8. on the ground no speed downward is left; at rest after two seconds without a change of place (`rests`);
/// 9. the turn (`helm::turned`);
/// 10. what isn't heard lapses by its second step (vessel:16599). So a thrust that was let go still moves the ship at one less than it was, and is two less after the tick.
///
/// Whoever has the helm set `Works::controls` before it: the user by `helm::hear` in this same tick, a crew pilot by `helm::obey` at their last thought.
pub fn tick(ship: &mut Ship, outside: &Outside, hull: &Hull, in_the_way: &dyn Fn(&Vec3) -> bool, ms: Ms, now: Ms) -> Flown {
    if held_at_start(ship, outside, hull) {
        helm::lapse(ship, now);
        helm::lapse(ship, now);
        return Flown::default();
    }
    tick_in(ship, &outside.world, hull, in_the_way, ms, now)
}

/// The same in any world. The ship's place isn't changed yet: that is for whoever applies the step.
fn tick_in(ship: &mut Ship, world: &dyn Around, hull: &Hull, in_the_way: &dyn Fn(&Vec3) -> bool, ms: Ms, now: Ms) -> Flown {
    helm::lapse(ship, now);
    let mut out = Flown::default();
    // Where the ship is by now in this tick.
    let mut lies = ship.works.motion.lies();
    let mut stands = stands_in(world, &lies, hull);
    if ship.works.motion.at_rest && wakes(ship, hull, &stands, now) {
        helm::set_in_motion(ship, now);
    }
    if !ship.works.motion.at_rest && ms <= super::motion::NO_MOVE_OVER_MS {
        let seconds = ms as f64 / 1000.0;
        if let Some(turn) = leveled(&lies, hull, &stands, seconds * LEVELS_RAD_S) {
            let step = Step::turned(turn);
            // Whatever drive it has, the speed keeps its way in this (atom:555-572).
            ship.works.motion.speed = step.way(&ship.works.motion.speed);
            ship.works.motion.moved = now;
            lies.go(&step);
            out.step = out.step.then(&step);
            stands = stands_in(world, &lies, hull);
        }
        let thrust = acceleration(ship, hull, &stands, now);
        let mut speed = sped(ship, hull, &stands, &thrust, seconds);
        limited(ship, hull, &stands, &mut speed);
        let went = moved(world, &lies, hull, &stands, &ship.works.motion.speed, &mut speed, in_the_way, seconds);
        lies.go(&went.step);
        out.step = out.step.then(&went.step);
        out.held_up = went.held_up;
        let m = &mut ship.works.motion;
        if !went.step.is_none() {
            m.moved = now;
        }
        if let Some(kept) = went.kept {
            m.speed = kept;
        }
        stands = stands_in(world, &lies, hull);
        if rests(m, hull, &stands, &thrust, speed, went.done, now) {
            // SetAtRest (vessel:11668-11672): it stands as the ground does at once.
            m.at_rest = true;
            m.speed = [0.0; 3];
            if let Some(turn) = leveled(&lies, hull, &stands, f64::INFINITY) {
                let step = Step::turned(turn);
                m.moved = now;
                lies.go(&step);
                out.step = out.step.then(&step);
                stands = stands_in(world, &lies, hull);
            }
        }
    }
    if let Some(turn) = helm::turned(ship, &stands, ms) {
        let step = Step::turned(turn);
        ship.works.motion.moved = now;
        lies.go(&step);
        out.step = out.step.then(&step);
    }
    tell(ship, hull, &stands);
    helm::lapse(ship, now);
    out
}

/// What the needles and the helm's keys go by until the next tick.
fn tell(ship: &mut Ship, hull: &Hull, stands: &Stands) {
    let on_ground = on_ground(ship, hull, stands);
    let stress = safe_speed(hull, stands).map_or(0.0, |safe| (length(&ship.works.motion.speed) / f64::from(safe)) as f32);
    let m = &mut ship.works.motion;
    (m.on_ground, m.submerged, m.strain.stress) = (on_ground, stands.submerged, stress);
}

/// Whether the ship is still held where it was put: with nothing under it, and a drive that hasn't worked since. It lets go for good the first time the drive works,
/// and never holds one that stands on the ground or floats. **Ours:** in the game it falls at once (vessel:16249-16261). One that was put on the ground is on it by its setting, so that it still finds it after its gear moved.
fn held_at_start(ship: &mut Ship, outside: &Outside, hull: &Hull) -> bool {
    if ship.drive_works() {
        ship.works.motion.drive_has_worked = true;
    }
    if ship.works.motion.drive_has_worked || outside.setting == Setting::Ground {
        return false;
    }
    let stands = stands(ship, outside, hull);
    if stands.on_ground || stands.on_water {
        return false;
    }
    let m = &mut ship.works.motion;
    m.speed = [0.0; 3];
    m.at_rest = true;
    tell(ship, hull, &stands);
    true
}

/// How the ship stands to the world, by `Outside::world` at its place.
pub fn stands(ship: &Ship, outside: &Outside, hull: &Hull) -> Stands {
    stands_in(&outside.world, &ship.works.motion.lies(), hull)
}

/// CreateEnvironmentQuery's part for a ship (atom:3862-4325). The game's surroundings go stale when the ship moves and are asked anew when next wanted, so there is one answer before the move and one after.
fn stands_in(world: &dyn Around, lies: &Lies, hull: &Hull) -> Stands {
    let here = world.here(&lies.place);
    let own = dot(&lies.place, &here.up);
    let up = lies.way_in(&here.up);
    let hangs = here.ground.filter(|_| here.in_atmosphere).map(|g| own + hull.lowest - g);
    let on_ground = hangs.is_some_and(|h| h < ON_GROUND_FT);
    // There is only water over a bottom that the origin isn't under (:4040).
    let sea = here.sea.filter(|_| here.in_atmosphere && here.ground.is_none_or(|g| own - g >= -SEEN_FT));
    let wet = sea.is_some_and(|s| s - (own + hull.lowest) >= -FUZZ);
    let sea_ft = sea.zip(here.ground).map_or(0.0, |(s, g)| s - g);
    let deep_ft = sea.map_or(0.0, |s| (s - own).max(0.0));
    Stands {
        here,
        sea_level_air: world.sea_level_air(here.of),
        up,
        normal: if on_ground { lies.way_in(&world.normal(&lies.place)) } else { up },
        hangs,
        on_ground,
        touching: hangs.is_some_and(|h| h < TOUCHING_FT),
        wet,
        in_water: wet && sea_ft > SEEN_FT,
        on_water: sea.is_some_and(|s| (own - s).abs() < ON_GROUND_FT),
        submerged: wet && deep_ft - UNDER_FT > FUZZ,
        deep_ft,
        sea_ft: if wet { sea_ft } else { 0.0 },
    }
}

/// IsOnGround, for one at rest too: **after its gear moved it still counts as on the ground**, as nothing has asked anew (`Ship::on_ground`).
fn on_ground(ship: &Ship, hull: &Hull, stands: &Stands) -> bool {
    let by = |lowest: f64| stands.hangs.is_some_and(|h| h - hull.lowest + lowest < ON_GROUND_FT);
    stands.on_ground || (ship.works.motion.at_rest && ship.works.of.lowest.into_iter().flatten().any(by))
}

/// StartMoving (vessel:16229-16327): whether a ship at rest is set in motion now. With a drive that works it is the pilot's touch on throttle or thrust, or a crew pilot's turn, for a second after it (the user's keys wake it by themselves,
/// `helm::set_in_motion`); without one, only having nothing under it. **So a landed ship whose gear changed keeps its height until then.** Moored, or new, never.
///
/// Left out: tractor beams, black holes, and the ten feet round a system's middle where nothing moves (IsInSunSafeZone, davessel.h:1963). A star holds nobody up: one flies through it, there as here.
pub fn wakes(ship: &Ship, hull: &Hull, stands: &Stands, now: Ms) -> bool {
    let w = &ship.works;
    let c = &w.controls;
    if ship.power.is_new {
        return false;
    }
    let lies_there = on_ground(ship, hull, stands) || stands.on_water || w.moored;
    if !ship.drive_works() {
        return !lies_there;
    }
    if w.drive == Drive::Hold {
        return stands.here.in_atmosphere && !lies_there;
    }
    if c.throttle != 0 || c.thrust != [0; 3] || c.to_turn_heard.is_some_and(|t| now.saturating_sub(t) < 1_000) {
        return true;
    }
    // A gravity drive holds its place by itself, in the air too, until somebody touches the helm.
    w.of.rocket && !lies_there && !matches!(c.pilot, Pilot::Crew(_))
}

/// Orient (vessel:14133-14225, atom:3509-3565) and the first step of a tick (atom:510-575): on the ground alone, to how that faces (`World::normal`), by `most` about each of the three angles. Off it nothing levels a ship.
/// The turn in its own frame.
fn leveled(lies: &Lies, hull: &Hull, stands: &Stands, most: f64) -> Option<Mat4> {
    if !stands.on_ground {
        return None;
    }
    let normal = lies.way_out(&stands.normal);
    let to = if hull.lands_on_tail {
        let z = unit_div_or_x(&lies.way_out(&UP));
        rotation_of_plane(&unit_div_or_x(&cross(&normal, &z)), &normal)
    } else {
        if fuzzy_eq(&stands.normal, &UP) {
            return None;
        }
        let ahead = unit_div_or_x(&lies.way_out(&[0.0, 1.0, 0.0]));
        let x = if dot(&ahead, &normal).abs() > 0.9 { unit_div_or_x(&lies.way_out(&[1.0, 0.0, 0.0])) } else { unit_div_or_x(&cross(&ahead, &normal)) };
        rotation_of_plane(&x, &unit_div_or_x(&cross(&normal, &x)))
    };
    let is = rotation(&lies.attitude);
    if fuzzy_eq(&is, &to) {
        return None;
    }
    let angles: Vec3 = std::array::from_fn(|k| {
        let mut by = to[k] - is[k];
        if by > std::f64::consts::PI {
            by -= std::f64::consts::TAU;
        } else if by < -std::f64::consts::PI {
            by += std::f64::consts::TAU;
        }
        is[k] + by.clamp(-most, most)
    });
    // A turn alone, so its inverse is the matrix the other way round.
    let back: Mat4 = std::array::from_fn(|i| lies.attitude[(i % 4) * 4 + i / 4]);
    Some(multiply(&back, &placed(&[0.0; 3], &angles)))
}

/// The speed after a tick of acceleration, drag and friction (atom:577-625).
fn sped(ship: &Ship, hull: &Hull, stands: &Stands, acceleration: &Vec3, seconds: f64) -> Vec3 {
    let was = ship.works.motion.speed;
    let slows = add(&drag(&was, stands), &friction(ship, hull, stands));
    std::array::from_fn(|k| {
        let v = was[k] + acceleration[k] * seconds;
        let less = slows[k] * seconds;
        if v > 0.0 {
            (v - less).max(0.0)
        } else if v < 0.0 {
            (v + less).min(0.0)
        } else {
            v
        }
    })
}

/// Acceleration (vessel:10914-10924), ft/s²: ThrustAcceleration, and the braking of a ship too fast for the air.
pub fn acceleration(ship: &Ship, hull: &Hull, stands: &Stands, now: Ms) -> Vec3 {
    let accel = thrust_and_gravity(ship, hull, stands, now);
    let speed = ship.works.motion.speed;
    match air_safe_speed(hull, stands) {
        Some(safe) if length(&speed) > f64::from(safe) => {
            // AtmosphereBrake (:10946-10950).
            let kg = f64::from(hull.mass_lbs) * KILOGRAMS_PER_POUND;
            let brake = (if kg <= 500_000.0 { 2_000.0 } else { 2_000.0 * 500_000.0 / kg }).max(100.0) as f32;
            sub(&accel, &made_long(&speed, brake.into()))
        }
        _ => accel,
    }
}

/// ThrustAcceleration (vessel:10953-11272): thrust by `SHARES` and the drive's skew, gravity where it holds, brakes in their place. Unpiloted in the air with nothing thrusting, or on Hold, the ship brakes on all axes by itself.
/// **The numbers are floats and doubles as there**, as a flight is compared bit for bit.
///
/// Otherwise than there: a ship without a drive falls like one whose drive is off, where the game's hangs for good (:10961). No tractor beams, no black holes, no waypoints.
fn thrust_and_gravity(ship: &Ship, hull: &Hull, stands: &Stands, now: Ms) -> Vec3 {
    let w = &ship.works;
    let c = &w.controls;
    let in_air = stands.here.in_atmosphere;
    let works = ship.drive_works();
    // ManeuverAcceleration (dasc:8202-8227): never more than whole, and none while the ship is stunned, neither to thrust nor to brake. It turns as before.
    let whole = if w.harm.stun.is_on(now) { 0.0 } else { helm::drive_share(ship).min(1.0) };
    let most: f32 = w.of.acceleration * whole * (1.0 - f32::from(w.acceleration_skew.at.unsigned_abs()) / 40.0);
    // Outside a world's reach mooring overcomes gravity, and so does a gravity drive; a rocket on Hold alone.
    let pulls = in_air || !(w.moored || (works && (!w.of.rocket || w.drive == Drive::Hold)));
    let push = helm::thrusts(c);
    let mut accel = [0.0; 3];
    // Sideways, lengthwise, up.
    let mut brakes = [false; 3];
    if works && w.of.station {
        brakes = [!in_air; 3];
    } else if works && !w.moored {
        brakes = [c.brakes_across, c.brakes, c.brakes_across];
        let aloft = pulls && !stands.on_ground && !stands.on_water;
        if w.drive == Drive::On {
            if aloft && brakes == [false; 3] && push == [0; 3] && c.pilot == Pilot::Nobody {
                brakes = [true; 3];
            }
            for k in 0..3 {
                if !brakes[k] && push[k] != 0 {
                    let by = f64::from(most) * SHARES[usize::from(push[k].unsigned_abs()).min(10)];
                    accel[k] = if push[k] < 0 { -by } else { by };
                }
            }
        } else if aloft {
            brakes = [true; 3];
        }
    }
    if pulls {
        accel = add(&accel, &gravity(hull, stands));
    }
    let speed = w.motion.speed;
    for k in 0..3 {
        if !brakes[k] {
            continue;
        }
        if w.of.rocket {
            // It brakes against what already accelerates it.
            let going = (accel[k] + speed[k]) as f32;
            let brake = f64::from(most.min(going.abs()));
            accel[k] += if going > 0.0 { -brake } else { brake };
        } else {
            accel[k] = (-speed[k] * 2.0).clamp(-f64::from(most), f64::from(most));
        }
    }
    accel
}

/// DaAtom::Acceleration (atom:4385-4462), with a ship's Buoyancy (:8181-8215): the pull, or in water how it rises to its middle or sinks.
fn gravity(hull: &Hull, stands: &Stands) -> Vec3 {
    let pull = stands.here.gravity.clamp(-50.0 * GRAVITY, 50.0 * GRAVITY);
    if !stands.wet {
        return scale(&stands.up, -pull);
    }
    let floats = buoyancy(hull, stands.here.altitude);
    if floats == 0.0 {
        [0.0; 3]
    } else if floats > 0.0 {
        scale(&scale(&stands.up, pull / 3.0), f64::from(floats))
    } else {
        scale(&scale(&stands.up, pull), f64::from(floats))
    }
}

/// `altitude`: of the origin over the sea.
fn buoyancy(hull: &Hull, altitude: f64) -> f32 {
    if hull.density == 0.0 {
        return 0.0;
    }
    let floats = (WATER_LBS_FT3 / f64::from(hull.density) - 1.0) as f32;
    if floats < 0.0 {
        return floats;
    }
    if altitude > 0.0 {
        let height = -hull.lowest;
        return if altitude >= height { -1.0 } else { (-altitude / height) as f32 };
    }
    if altitude >= -1.0 { (f64::from(floats) * -altitude) as f32 } else { floats }
}

/// Drag (atom:4473-4508): the same on every axis that moves, whatever the ship's size.
pub fn drag(speed: &Vec3, stands: &Stands) -> Vec3 {
    let density: f32 = if stands.in_water { 0.5 } else { stands.here.air_density / 10.0 };
    [0.5 * f64::from(DRAG_COEFFICIENT) * f64::from(density) * dot(speed, speed); 3]
}

/// Friction (vessel:11274-11405), sideways, lengthwise, up. All of Preview's ground is what the game calls sand, savanna or rock: no snow, no forest.
pub fn friction(ship: &Ship, hull: &Hull, stands: &Stands) -> Vec3 {
    let mut out = [0.0; 3];
    if stands.here.in_atmosphere {
        if stands.in_water {
            out = [20.0; 3];
        }
    } else if ship.drive_works() {
        // It grinds to a halt with nothing thrusting.
        let push = helm::thrusts(&ship.works.controls);
        out = std::array::from_fn(|k| if push[k] == 0 && ship.works.motion.speed[k].abs() < 2.0 { 0.5 } else { 0.0 });
    }
    if stands.on_ground {
        out[0] += 95.0;
        if hull.lands_on_tail { out[2] += 95.0 } else { out[1] += 25.0 }
    }
    out
}

/// FilterFinalMoveVector (vessel:14758-14866): straight ahead at `WARP_FT_S` a step while the warp drive is hot (`Ship::ftl_hot`), else no faster than the safe speed in air, or than light. That the ship stops dead as the drive goes cold is
/// CycleFTLDrive's (`works::second`). The game's stop at a system's edge (WarpStop, :14577-14757) is off there and left out.
fn limited(ship: &Ship, hull: &Hull, stands: &Stands, speed: &mut Vec3) {
    let w = &ship.works;
    if let Some(drive) = w.of.warp.filter(|d| ship.ftl_hot(*d)) {
        let factor = w.ftl.get(&drive).map_or(0, |f| f.setting).saturating_add(1);
        *speed = [0.0, f64::from(factor) * WARP_FT_S, 0.0];
        return;
    }
    if stands.here.in_atmosphere && stands.touching {
        // Else it creeps on hills.
        let [x, y, z] = *speed;
        if hull.lands_on_tail {
            if y < 0.0 && x.abs() < 1.0 && z.abs() < 1.0 {
                speed[1] = 0.0;
            }
        } else if z < 0.0 && x * x + y * y <= 1.0 {
            speed[2] = 0.0;
        }
    }
    if *speed == [0.0; 3] {
        return;
    }
    if let Some(safe) = air_safe_speed(hull, stands) {
        let limit = length(&w.motion.speed).max(f64::from(safe));
        if length(speed) > limit {
            *speed = made_long(speed, limit);
        }
    }
    if dot(speed, speed) > LIGHT_FT_S * LIGHT_FT_S {
        *speed = made_long(speed, LIGHT_FT_S);
    }
}

/// MaxAtmosphereSpeed (dasc:8237-8255), ft/s: by the design's most drag and the air **at sea level,** whatever the height. None by a globe without air, or where light is slower.
fn sea_level_safe_speed(hull: &Hull, stands: &Stands) -> Option<f32> {
    if stands.sea_level_air == 0.0 {
        return None;
    }
    let density = (f64::from(stands.sea_level_air) / 10.0) as f32;
    let safe = ((f64::from(hull.max_drag) / (0.5 * f64::from(DRAG_COEFFICIENT) * f64::from(density))) as f32).sqrt();
    (f64::from(safe) < LIGHT_FT_S).then_some(safe)
}

/// AtmosphereSafeSpeed (vessel:10926-10932): the one that the drive can't pass.
fn air_safe_speed(hull: &Hull, stands: &Stands) -> Option<f32> {
    if stands.here.in_atmosphere && !stands.in_water { sea_level_safe_speed(hull, stands) } else { None }
}

/// The safe speed where the ship is, ft/s: AtmosphereSafeSpeed, or WaterSafeSpeed (vessel:10934-10944), which nothing holds a ship to. None where nothing limits it: in space, and by a globe without air.
pub fn safe_speed(hull: &Hull, stands: &Stands) -> Option<f32> {
    if !stands.here.in_atmosphere {
        return None;
    }
    let safe = sea_level_safe_speed(hull, stands)?;
    Some(if stands.in_water { safe * (stands.sea_level_air / 10.0 / 0.5).sqrt() } else { safe })
}

/// What a move came to.
struct Went {
    step: Step,
    held_up: bool,
    /// The speed the ship is left with whatever the tick made of it: none, when it was next to none or someone was in the way.
    kept: Option<Vec3>,
    /// What Move answers; without it the tick's new speed is forgotten.
    done: bool,
}

/// The move (atom:634-692): up out of the ground at once, with nobody asked; then by the speed, no farther down than the ground, and down with it when it falls away under a landed ship (`onto_the_ground`).
/// Someone in the way holds the ship where it is, and the speed is gone (settle.rs says how the game has it). Nothing is damaged by a landing, at any speed, there or here (Fell returns at once, atom:9047-9049).
///
/// `was`: the speed before this tick, which some of the game's questions still go by.
#[allow(clippy::too_many_arguments)]
fn moved(world: &dyn Around, lies: &Lies, hull: &Hull, stands: &Stands, was: &Vec3, speed: &mut Vec3, in_the_way: &dyn Fn(&Vec3) -> bool, seconds: f64) -> Went {
    let (mut was, mut kept) = (*was, None);
    let mut hangs = stands.hangs;
    let mut lift = [0.0; 3];
    if let Some(under) = hangs.filter(|h| *h < -FUZZ) {
        lift = scale(&stands.up, -under);
        hangs = Some(0.0);
    }
    if speed.iter().all(|v| fuzzy_zero(*v)) {
        *speed = [0.0; 3];
        was = [0.0; 3];
        kept = Some(was);
    }
    let from = lies.place_out(&lift);
    let by = scale(speed, seconds);
    let from_there = Lies { place: from, ..*lies };
    let to = from_there.place_out(&by);
    let dest = onto_the_ground(world, lies, hull, stands, &from, &to, hangs, &was);
    let way = dest.map_or(by, |d| lies.way_in(&sub(&d, &from)));
    let to = dest.unwrap_or(to);
    if way != [0.0; 3] && !fuzzy_eq(&to, &from) && in_the_way(&way) {
        return Went { step: Step::moved(lift), held_up: true, kept: Some([0.0; 3]), done: false };
    }
    // DaAtom::MoveSubatom (atom:3305-3320), which a star has, goes no step under a hundred-thousandth of a foot, and says so; a globe (daworldglobe.cpp:8400-8446) goes none and says it did; a system goes any (dasolarsystem.cpp:3840-3882).
    let small = fuzzy_eq(&to, &from);
    let (goes, done) = match stands.here.of {
        Sway::Star(_) => (!small, !small),
        Sway::Globe(_) => (!small, true),
        Sway::Between(_) => (true, true),
    };
    let step = Step::moved(if !goes {
        lift
    } else if lift == [0.0; 3] {
        way
    } else {
        add(&lift, &way)
    });
    Went { step, held_up: false, kept, done }
}

/// FilterDestinationLoc (daworldglobe.cpp:8449-8558): where a move within the shell of air ends, when it isn't where the speed takes it. `hangs`: over the ground at `from`.
#[allow(clippy::too_many_arguments)]
fn onto_the_ground(world: &dyn Around, lies: &Lies, hull: &Hull, stands: &Stands, from: &Vec3, to: &Vec3, hangs: Option<f64>, was: &Vec3) -> Option<Vec3> {
    let (a, b) = (world.here(from), world.here(to));
    let (true, true, Some(hangs), Some(ground)) = (a.in_atmosphere, b.in_atmosphere, hangs, b.ground) else { return None };
    // Over the flat field the height is the level: the ball would have it rise as one goes outward.
    let sinks = if a.up == b.up { dot(from, &a.up) - dot(to, &b.up) } else { a.altitude - b.altitude };
    let mut end = *to;
    if sinks >= 0.0 && sinks > hangs {
        end = add_scaled(&end, &b.up, sinks - hangs);
    }
    let over = dot(&end, &b.up) + hull.lowest - ground;
    if !fuzzy_zero(over) {
        let adheres = stands.on_ground && !stands.wet && (*was == [0.0; 3] || (sinks >= 0.0 && dot(&lies.way_out(was), &b.up) < 0.0));
        if over < 0.0 || adheres {
            end = add_scaled(&end, &b.up, -over);
        }
    }
    (end != *to).then_some(end)
}

/// FilterPostMoveVector (vessel:14868-14892) and what sets a ship at rest (atom:675-766), with the speed written back. Whether it rests now.
fn rests(m: &mut super::works::Motion, hull: &Hull, stands: &Stands, thrust: &Vec3, speed: Vec3, done: bool, now: Ms) -> bool {
    let long = now.saturating_sub(m.moved) >= RESTS_AFTER_MS;
    let next_to_none = |v: &Vec3| v.iter().all(|x| fuzzy_zero(*x));
    let mut speed = speed;
    if !done {
        speed = m.speed;
        if next_to_none(&speed) && long {
            return true;
        }
    }
    let in_air = stands.here.in_atmosphere;
    if in_air && stands.touching {
        let down = if hull.lands_on_tail { 1 } else { 2 };
        speed[down] = speed[down].max(0.0);
    }
    let still = if !in_air { *thrust == [0.0; 3] && next_to_none(&speed) } else { (stands.touching || stands.wet) && speed == [0.0; 3] };
    if !(still && long) {
        m.speed = speed;
    }
    still && long
}

// ------------------------------------------------------------------ mooring

/// Why the ship can't be moored now, or that it is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Moored {
    Yes,
    /// Something thrusts, or it goes at 2 ft/s or more.
    Moving,
    /// Not on the ground. In space it would take a station, and there is none.
    NothingToMoorTo,
}

impl Ship {
    /// Moor (vessel:3960-4025). Moored it neither thrusts nor turns.
    pub fn moor(&mut self, outside: &Outside, hull: &Hull) -> Moored {
        if self.works.moored {
            return Moored::Yes;
        }
        if helm::thrusts(&self.works.controls) != [0; 3] || self.works.motion.speed.iter().any(|v| v.abs() >= 2.0) {
            return Moored::Moving;
        }
        let stands = stands(self, outside, hull);
        if !stands.here.in_atmosphere || !on_ground(self, hull, &stands) {
            return Moored::NothingToMoorTo;
        }
        self.works.moored = true;
        Moored::Yes
    }
    /// Unmoor (vessel:4027-4053): it is new no longer, and kicked loose. On the ground it comes to rest again within the tick.
    pub fn unmoor(&mut self) {
        if self.works.moored {
            self.power.is_new = false;
            self.works.moored = false;
            self.works.motion.at_rest = false;
        }
    }
}

// ------------------------------------------------------------------ too fast

/// AuHullHeat (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/auhullheat.h:10-50), and what it has cost.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Strain {
    /// HullStress (dasc:5779-5786): speed by safe speed, for the needle, **new in every tick** (`tick`); 0 where nothing limits it.
    pub stress: f32,
    /// 0 to 1 as it was at `at`: at 1 the hull is damaged. A frame has it as it is by then (`now`).
    pub heat: f32,
    /// When it was last reckoned.
    pub at: Option<Ms>,
    /// The hits the game would have taken off so far. **They are only counted.**
    pub hits: u32,
    pub warns: Option<Warns>,
}

impl Strain {
    /// From full to none, in seconds.
    const COOLS_S: f32 = 15.0;

    /// Update: `fills` is how many seconds it takes from none to full, else it goes by the stress.
    fn update(&mut self, stress: f32, fills: Option<f32>, now: Ms) -> f32 {
        let s = self.at.map_or(0.0, |t| now.saturating_sub(t) as f32 / 1000.0);
        self.at = Some(now);
        let by = if stress > 1.0 { s.min(5.0) / fills.unwrap_or((10.0 - (stress - 1.0) * 20.0).max(2.0)) } else { -(s / Self::COOLS_S) };
        self.heat = (self.heat + by).clamp(0.0, 1.0);
        self.heat
    }
    /// LevelNow: it cools on its own when nobody reckons it, as out of the air.
    pub fn now(&self, now: Ms) -> f32 {
        let idle = self.at.map_or(0.0, |t| now.saturating_sub(t) as f32 / 1000.0);
        if idle > 1.5 { (self.heat - idle / Self::COOLS_S).max(0.0) } else { self.heat }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Warns {
    /// Faster than is safe, and getting hot.
    TooFast,
    /// "Damaged by excess hull stress."
    Damaged,
    /// The water would have torn it apart: "Disintegrated by extreme hull stress."
    Disintegrated,
    /// "Hull buckling due to atmospheric pressure.": a hull that isn't streamlined in air over .95.
    Buckling,
}

/// **The one place that says what too great a speed costs** (TestHullStress, vessel:11572-11637), once a second. The game's rule is to be reworked there, so all of it stays in this function, with `Strain` its only record and `Works::dice` its dice. The ship is
/// never damaged, slowed or lost by it in Preview: it warns and counts, and the chat has the game's two lines each time it would have been (:11590-11626).
pub fn strain_second(ship: &mut Ship, hull: &Hull, stands: &Stands, now: Ms) {
    let w = &mut ship.works;
    let s = &mut w.motion.strain;
    // Every body in a world's reach is asked, and no other (atom:857-863).
    if !stands.here.in_atmosphere {
        s.warns = None;
        return;
    }
    let too_fast = s.stress > 1.0;
    s.warns = too_fast.then_some(Warns::TooFast);
    if stands.in_water {
        if s.update(s.stress, Some(2.9), now) >= 1.0 && too_fast {
            // The end of the ship: all its hits, and once.
            s.hits = s.hits.max(hull.hits);
            s.warns = Some(Warns::Disintegrated);
        }
    } else if s.update(if too_fast { 1.0001 } else { s.stress }, None, now) >= 1.0 && too_fast {
        let most = hull.hits / 200 + 1;
        s.hits = s.hits.saturating_add((w.dice.roll(1, most, 0) + w.dice.roll(1, most, 0)).max(0) as u32);
        s.warns = Some(Warns::Damaged);
        w.mission.ship_says(Word::Strained(Warns::Damaged), now);
    }
    if !stands.submerged && hull.unstreamlined && stands.here.air_density > 0.95 {
        s.hits = s.hits.saturating_add(hull.structure_hits / 10);
        s.warns = Some(Warns::Buckling);
        w.mission.ship_says(Word::Strained(Warns::Buckling), now);
    }
}

// ------------------------------------------------------------------ what a frame has of it

/// What the page draws the flight by, in every frame. Matrices are `Lies::matrix`: from the ship's frame to the world's.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Flying {
    /// How the ship lies at the frame's tick, and at the one before: the page draws somewhere between.
    pub ship: Mat4,
    pub ship_before: Mat4,
    /// ft/s in the ship's frame.
    pub speed: Vec3,
    /// 0 to 10,000 specks' share: how thickly rocks lie here (`specks`); 0 for none.
    pub specks: f32,
    /// How strongly the warp tunnel shows, 0 to .9, and how far it has turned, radians.
    pub tunnel: f32,
    pub tunnel_turn: f32,
    /// The emitters give off a trail: the drive is on and works, and there is no tunnel.
    pub trail: bool,
    pub strain: Strain,
    /// Its drive hasn't worked yet. In the air, in space and in water the ship is held at its start for so long (`held_at_start`); on the ground it stands by itself, and this is true there too. Never while the stations are shut, as no drive can work then.
    pub held: bool,
    /// Its moorings hold it: it neither thrusts nor turns.
    pub moored: bool,
    /// Its drive works and is set to Hold: it stays where it is, whatever the throttle says.
    pub on_hold: bool,
}

/// RenderWarpTunnel (OpenShoresMain@063e763 src/lib/atom/entities/units/daunit.cpp:1574-1629): it comes up from nine tenths of light on.
pub fn tunnel(speed: f64) -> f32 {
    let over = speed - LIGHT_FT_S * 0.9;
    if over <= 0.0 { 0.0 } else { ((over / (LIGHT_FT_S * 0.2)).sqrt() as f32).min(0.9) }
}
/// How far the tunnel has turned, once round in five systems' lengths of the way.
pub fn tunnel_turn(place: &Vec3, way: &Vec3) -> f32 {
    let round = SYSTEM_FT * 5.0;
    ((crate::vec3::dot(place, way) % round) / round * std::f64::consts::TAU) as f32
}
/// RenderGravel (:1704-1751): a tenth, as Preview has no belts. None in a tunnel, in a world's shell of air, or in water. The gas of a nebula would add to it; the page knows that.
pub fn specks(speed: f64, in_atmosphere: bool) -> f32 {
    if in_atmosphere || tunnel(speed) > 0.0 { 0.0 } else { 0.1 }
}
/// GravityDriveWorking and On, and no cloak to hide it (dasc:9630-9645), by `Ship::drive_works`.
pub fn leaves_trail(ship: &Ship) -> bool {
    ship.works.drive == super::works::Drive::On && ship.drive_works() && !ship.works.cloaked
}

pub fn flying(v: &Vessel, now: Ms) -> Flying {
    let m = &v.ship.works.motion;
    let speed = length(&m.speed);
    let way = if speed > 0.0 { m.lies().way_out(&scale(&m.speed, 1.0 / speed)) } else { [0.0; 3] };
    let tunnel = tunnel(speed);
    Flying {
        ship: m.lies().matrix(),
        ship_before: v.lay.matrix(),
        speed: m.speed,
        specks: specks(speed, v.outside.in_atmosphere),
        tunnel,
        tunnel_turn: tunnel_turn(&m.place, &way),
        trail: super::stations::OPEN && tunnel <= 0.0 && leaves_trail(&v.ship),
        strain: Strain { heat: m.strain.now(now), ..m.strain },
        held: super::stations::OPEN && !m.drive_has_worked,
        moored: v.ship.works.moored,
        on_hold: v.ship.works.drive == super::works::Drive::Hold && v.ship.drive_works(),
    }
}

// ------------------------------------------------------------------ beside the game

/// Flies the box's recordings (preview/seconds.rs `Pilot`), by the same functions as Preview, over the smooth world they were made in, or in none. `hull`: `Hull::of` the recording's ship.
pub mod recorded {
    use super::*;
    use crate::format::errors::SohError;
    use crate::preview::given::PLAYER_TICK_MS;
    use crate::preview::seconds::{self, Fly, Globe, Recorded};
    use crate::preview::works::{Controls, Motion};

    /// Places are from its middle, or in space from the system's.
    struct Smooth(Option<Globe>);

    impl Around for Smooth {
        fn here(&self, at: &Vec3) -> Here {
            let away = length(at);
            let up = if away > 0.0 { scale(at, 1.0 / away) } else { UP };
            let Some(g) = &self.0 else {
                return Here { of: Sway::Between(0), up, ground: None, sea: None, altitude: away, in_atmosphere: false, air_density: 0.0, gravity: 0.0 };
            };
            let altitude = away - g.radius;
            // Land where the longitude is 0 or more.
            let ground = if at[1] >= 0.0 { g.land } else { g.bed };
            let in_atmosphere = altitude < g.air_ft;
            Here {
                of: Sway::Globe(0),
                up,
                ground: Some(g.radius + ground),
                sea: (ground < 0.0).then_some(g.radius),
                altitude,
                in_atmosphere,
                air_density: if in_atmosphere { g.density as f32 * (1.0 - altitude as f32 / g.air_ft as f32) } else { 0.0 },
                gravity: g.pull * (g.radius / away) * (g.radius / away),
            }
        }
        fn normal(&self, at: &Vec3) -> Vec3 {
            self.here(at).up
        }
        fn sea_level_air(&self, _: Sway) -> f32 {
            self.0.map_or(0.0, |g| g.density as f32)
        }
    }

    pub fn pilot(hull: Hull) -> impl FnMut(&mut Ship, &Recorded, Fly) -> Result<seconds::Flown, SohError> {
        move |ship, r, fly| {
            let world = Smooth(r.world);
            let hull = Hull { lowest: r.figure("ground_height").map_or(hull.lowest, |h| -h), ..hull };
            match fly {
                Fly::Lies(m) => {
                    let mut attitude = m;
                    (attitude[3], attitude[7], attitude[11]) = (0.0, 0.0, 0.0);
                    ship.works.motion = Motion { attitude, drive_has_worked: true, strain: ship.works.motion.strain, ..Motion::resting([m[3], m[7], m[11]]) };
                    ship.works.controls = Controls { pilot: Pilot::User, ..Controls::default() };
                    let stands = stands_in(&world, &ship.works.motion.lies(), &hull);
                    tell(ship, &hull, &stands);
                }
                Fly::Tick { steer, now } => {
                    ship.works.controls.pilot = Pilot::User;
                    helm::hear(ship, &steer, now);
                    let flown = tick_in(ship, &world, &hull, &|_| false, PLAYER_TICK_MS, now);
                    ship.works.motion.go(&flown.step);
                }
                Fly::Turn { ways, speeds, ms } => {
                    (ship.works.controls.turns, ship.works.controls.turn_speeds) = (ways, speeds);
                    let stands = stands_in(&world, &ship.works.motion.lies(), &hull);
                    if let Some(turn) = helm::turned(ship, &stands, ms) {
                        ship.works.motion.go(&Step::turned(turn));
                    }
                    ship.works.controls.turns = [0; 3];
                }
                Fly::Rate(speed) => {
                    let was = std::mem::replace(&mut ship.works.motion.speed, speed);
                    let rate = helm::turn_rate(ship, &stands_in(&world, &ship.works.motion.lies(), &hull));
                    ship.works.motion.speed = was;
                    return Ok(told(ship, &world, &hull, [rate.into(), 0.0, 0.0]));
                }
            }
            Ok(told(ship, &world, &hull, ship.works.motion.speed))
        }
    }

    fn told(ship: &Ship, world: &Smooth, hull: &Hull, speed: Vec3) -> seconds::Flown {
        let (m, c) = (&ship.works.motion, &ship.works.controls);
        let s = stands_in(world, &m.lies(), hull);
        seconds::Flown {
            at: m.lies().matrix(),
            speed,
            at_rest: m.at_rest,
            brakes: c.brakes,
            brakes_across: c.brakes_across,
            on_ground: s.on_ground,
            in_air: s.here.in_atmosphere,
            in_water: s.wet,
            under: s.in_water,
            blocked: false,
            throttle: c.throttle,
            thrust: c.thrust,
            turns: c.turns,
            turn_speeds: c.turn_speeds,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::data::sys;
    use crate::format::parts::PartId;
    use crate::preview::given::PLAYER_TICK_MS;
    use crate::preview::helm::Steer;
    use crate::preview::ship::Power;
    use crate::preview::states::ShipStates;
    use crate::preview::works::{Ftl, FtlPower, SysId, System, Works};
    use std::collections::BTreeMap;

    const HULL: Hull = Hull {
        lowest: -10.0,
        extents: None,
        lands_on_tail: false,
        max_drag: 512.0,
        unstreamlined: false,
        mass_lbs: 200_000.0,
        density: 30.0,
        hits: 4_000,
        structure_hits: 1_000,
    };

    /// 100 ft/s², a whole drive, on.
    fn ship(outside: &Outside) -> Ship {
        let power = Power { capacitor: 50.0, plant_on: true, is_new: false, assumed: false, life_support: true, gravity_module: true };
        let mut s = Ship {
            states: ShipStates { doors: Default::default(), gear: Default::default(), lifts: Default::default(), changes: 0 },
            lifts: vec![],
            calls: vec![],
            lifts_moved: 0,
            lights: BTreeMap::new(),
            air: BTreeMap::new(),
            power,
            works: Works::none(),
            user_at: None,
            user_as: None,
            mass: 90_000.0,
            next_second: 1_000,
        };
        s.works.systems = vec![System {
            id: SysId { system: sys::MANEUVER_DRIVE, which: PartId(0) },
            module: 0,
            quality: 100,
            hits: 100,
            health: 100,
            health_max: 100,
            feeds: Some(0),
            overclocked: false,
            takes: 100,
        }];
        (s.works.of.acceleration, s.works.of.turn_rate) = (100.0, 0.5);
        s.works.of.lowest = [Some(HULL.lowest); 2];
        s.works.drive = Drive::On;
        s.works.motion = outside.rests();
        s
    }

    /// So many ticks with these keys held; what the ship did goes into its place, as `Run::ship_went` has it.
    fn fly(s: &mut Ship, o: &mut Outside, now: &mut Ms, ticks: u32, steer: Steer) {
        for _ in 0..ticks {
            *now += PLAYER_TICK_MS;
            if s.works.controls.pilot == Pilot::User {
                helm::hear(s, &steer, *now);
            }
            let flown = tick(s, o, &HULL, &|_| false, PLAYER_TICK_MS, *now);
            s.works.motion.go(&flown.step);
            *o = o.seen_from(s.works.motion.lies()).where_it_is(HULL.lowest);
        }
    }

    #[test]
    fn a_thrust_key_climbs_to_its_most_falls_off_it_and_lapses_two_a_tick() {
        let mut o = Outside::of(Setting::Space, None);
        let (mut s, mut now) = (ship(&o), 0);
        s.works.controls.pilot = Pilot::User;
        let ahead = Steer { ahead: true, ..Steer::default() };
        fly(&mut s, &mut o, &mut now, 10, ahead);
        let mut seen = vec![s.works.controls.thrust[1]];
        for _ in 0..5 {
            fly(&mut s, &mut o, &mut now, 1, ahead);
            seen.push(s.works.controls.thrust[1]);
        }
        assert_eq!(seen, [10, 10, 8, 9, 10, 10]);
        assert!(s.works.motion.speed[1] > 0.0 && o.lies.place[1] > 0.0);
        fly(&mut s, &mut o, &mut now, 20, Steer::default());
        assert_eq!(s.works.controls.thrust, [0; 3]);
    }

    #[test]
    fn a_stunned_ship_neither_thrusts_nor_brakes_until_the_stun_is_over() {
        let mut o = Outside::of(Setting::Space, None);
        let (mut s, mut now) = (ship(&o), 0);
        s.works.controls.pilot = Pilot::User;
        s.works.harm.stun.add(3.0, now);
        fly(&mut s, &mut o, &mut now, 200, Steer { ahead: true, ..Steer::default() });
        assert_eq!(s.works.motion.speed, [0.0; 3]);
        fly(&mut s, &mut o, &mut now, 200, Steer { ahead: true, ..Steer::default() });
        assert!(s.works.motion.speed[1] > 0.0);
    }

    #[test]
    fn it_lifts_off_the_ground_falls_without_its_drive_and_rests_on_its_lowest_point() {
        let mut o = Outside::of(Setting::Ground, Some(HULL.lowest));
        let (mut s, mut now) = (ship(&o), 0);
        s.works.of.acceleration = 400.0;
        fly(&mut s, &mut o, &mut now, 10, Steer::default());
        assert!(s.works.motion.at_rest && s.works.motion.on_ground && s.works.motion.place == o.world.start);
        s.works.controls.pilot = Pilot::User;
        fly(&mut s, &mut o, &mut now, 400, Steer { up: true, ..Steer::default() });
        assert!(s.works.motion.place[2] > 50.0 && !s.works.motion.on_ground, "{:?}", s.works.motion);
        s.works.drive = Drive::Off;
        fly(&mut s, &mut o, &mut now, 1_500, Steer::default());
        assert!(s.works.motion.at_rest && (s.works.motion.place[2] - 10.0).abs() < 1e-6, "{:?}", s.works.motion);
    }

    #[test]
    fn a_cold_ship_is_held_until_its_drive_has_worked_and_with_nobody_at_the_helm_it_holds_itself() {
        let mut o = Outside::of(Setting::Air, None);
        let (mut s, mut now) = (ship(&o), 0);
        s.works.drive = Drive::Off;
        fly(&mut s, &mut o, &mut now, 300, Steer::default());
        assert_eq!(s.works.motion.place, o.world.start);
        s.works.drive = Drive::On;
        fly(&mut s, &mut o, &mut now, 1, Steer::default());
        s.works.motion.at_rest = false;
        s.works.motion.moved = now;
        fly(&mut s, &mut o, &mut now, 100, Steer::default());
        assert_eq!(s.works.motion.place, o.world.start, "by its brakes");
        s.works.drive = Drive::Off;
        fly(&mut s, &mut o, &mut now, 100, Steer::default());
        assert!(s.works.motion.speed[2] < -25.0, "it falls for good: {:?}", s.works.motion.speed);
    }

    #[test]
    fn it_lies_as_the_hill_it_lands_on() {
        let mut o = Outside::of(Setting::Ground, Some(HULL.lowest));
        let (mut s, mut now) = (ship(&o), 0);
        // Dry, and neither level nor steep.
        let leans = |p: &Vec3| {
            let h = o.world.here(p);
            h.sea.is_none() && (0.99..1.0 - 1e-5).contains(&dot(&o.world.normal(p), &h.up))
        };
        let place = (0..400).map(|k| [f64::from(k % 20 - 10) * 800.0, -4_000.0 - f64::from(k / 20) * 300.0, 0.0]).find(leans).expect("a hill");
        let over = o.world.over(&place).unwrap();
        s.works.motion.place = add_scaled(&place, &o.world.here(&place).up, 12.0 - over);
        s.works.motion.drive_has_worked = true;
        s.works.drive = Drive::Off;
        o = o.seen_from(s.works.motion.lies());
        fly(&mut s, &mut o, &mut now, 1_500, Steer::default());
        let st = stands(&s, &o, &HULL);
        assert!(s.works.motion.at_rest && st.hangs.unwrap().abs() < 1e-3, "{:?}", st.hangs);
        assert!(st.normal[2] > 1.0 - 1e-9 && st.up[2] < 1.0 - 1e-6, "{:?} {:?}", st.normal, st.up);
    }

    #[test]
    fn a_crew_pilots_turn_ends_where_they_wanted_and_their_thrust_stays() {
        let mut o = Outside::of(Setting::Space, None);
        let (mut s, mut now) = (ship(&o), 0);
        helm::obey(&mut s, 0, &helm::Orders { to_turn: Some([0.0, 0.0, 0.4]), thrust: Some([0, 0, 9]), ..Default::default() }, now);
        fly(&mut s, &mut o, &mut now, 200, Steer::default());
        assert_eq!((s.works.controls.thrust, s.works.controls.to_turn), ([0, 0, 7], [0.0; 3]));
        assert!((o.lies.attitude[4] - 0.4_f64.sin()).abs() < 1e-5, "{:?}", o.lies.attitude);
        // Two feet of sea under a wet keel halve the turn rate, however deep the ship is.
        let st = stands(&s, &o, &HULL);
        s.works.motion.speed = [0.0; 3];
        assert_eq!((helm::turn_rate(&s, &st), helm::turn_rate(&s, &Stands { sea_ft: 3.0, ..st })), (0.5, 0.25));
    }

    /// Two helms: the user turns, thrusts and gets up, and one of the crew sits at the other.
    #[test]
    fn what_the_user_held_ends_when_one_of_the_crew_has_the_helm_after_them() {
        let mut o = Outside::of(Setting::Space, None);
        let (mut s, mut now) = (ship(&o), 0);
        helm::takes(&mut s, Pilot::User);
        s.works.controls.throttle = 3;
        fly(&mut s, &mut o, &mut now, 100, Steer { turn_left: true, up: true, brakes: true, ..Steer::default() });
        let c = &s.works.controls;
        assert!(c.turns != [0; 3] && c.thrust != [0; 3] && c.brakes);
        helm::takes(&mut s, Pilot::Crew(0));
        let c = &s.works.controls;
        assert_eq!((c.pilot, c.turns, c.thrust, c.brakes, c.throttle), (Pilot::Crew(0), [0; 3], [0; 3], false, 3));
        // And the pilot's own turn is made, which a held one would wipe.
        let was = o.lies.attitude[4];
        helm::obey(&mut s, 0, &helm::Orders { to_turn: Some([0.0, 0.0, -0.2]), ..Default::default() }, now);
        fly(&mut s, &mut o, &mut now, 100, Steer::default());
        assert!(o.lies.attitude[4] < was - 0.1 && s.works.controls.to_turn == [0.0; 3]);
        // What the crew set stays when they still have it a tick later.
        helm::obey(&mut s, 0, &helm::Orders { thrust: Some([0, 0, 5]), ..Default::default() }, now);
        helm::takes(&mut s, Pilot::Crew(0));
        assert_eq!(s.works.controls.thrust, [0, 0, 5]);
    }

    #[test]
    fn a_hot_warp_drive_flies_it_straight_ahead_and_the_light_holds_it_after() {
        let mut o = Outside::of(Setting::Space, None);
        let (mut s, mut now) = (ship(&o), 0);
        let id = PartId(9);
        s.works.of.warp = Some(id);
        s.works.ftl.insert(id, Ftl { power: FtlPower::On, commit: 10, setting: 1 });
        s.works.motion.at_rest = false;
        fly(&mut s, &mut o, &mut now, 1, Steer::default());
        assert_eq!(s.works.motion.speed, [0.0, 2.0 * WARP_FT_S, 0.0]);
        s.works.ftl.insert(id, Ftl { power: FtlPower::On, commit: 60, setting: 1 });
        fly(&mut s, &mut o, &mut now, 1, Steer::default());
        assert!((s.works.motion.speed[1] / LIGHT_FT_S - 1.0).abs() < 1e-9);
    }

    #[test]
    fn a_hull_that_is_not_streamlined_buckles_in_thick_air_and_the_ship_says_so() {
        let o = Outside::of(Setting::Ground, None);
        let mut s = ship(&o);
        let hull = Hull { unstreamlined: true, ..HULL };
        // The planet of the start has thinner air than that.
        let mut st = stands(&s, &o, &hull);
        st.here.air_density = 1.0;
        tell(&mut s, &hull, &st);
        (1..=2).for_each(|k| strain_second(&mut s, &hull, &st, k * 1_000));
        let said: Vec<_> = s.works.mission.said.iter().map(|l| l.what.clone()).collect();
        assert_eq!(said, [Word::Strained(Warns::Buckling), Word::Strained(Warns::Buckling)]);
    }

    #[test]
    fn too_fast_warns_heats_and_counts_and_the_ship_goes_on() {
        let o = Outside::of(Setting::Air, None);
        let mut s = ship(&o);
        s.works.motion.speed = [0.0, 900.0, 0.0];
        let st = stands(&s, &o, &HULL);
        tell(&mut s, &HULL, &st);
        assert!(s.works.motion.strain.stress > 1.2);
        for k in 1..=10 {
            strain_second(&mut s, &HULL, &st, k * 1_000);
        }
        assert_eq!((s.works.motion.strain.hits, s.works.motion.strain.warns), (0, Some(Warns::TooFast)));
        (11..=13).for_each(|k| strain_second(&mut s, &HULL, &st, k * 1_000));
        assert!(s.works.motion.strain.hits >= 4 && s.works.motion.strain.warns == Some(Warns::Damaged));
        // The ship tells its crew, each time it would have been damaged.
        let said = &s.works.mission.said;
        assert!(!said.is_empty() && said.iter().all(|l| l.who.is_none() && l.what == Word::Strained(Warns::Damaged)), "{said:?}");
        assert_eq!(s.works.motion.speed, [0.0, 900.0, 0.0]);
    }

    /// The game's own flights (a recorder of the game code (not in this repository), "The ship at work"): every `seconds/*.walk` in the folder `DRYDOCK_WALKS` names, whole, with the ships in `DRYDOCK_SAMPLES`.
    #[test]
    #[ignore = "needs DRYDOCK_WALKS and DRYDOCK_SAMPLES"]
    fn the_ships_flights_go_as_the_games_do() {
        use crate::format::container::unpack_file;
        use crate::format::design::decode_design;
        use crate::preview::finalized::running_copy;
        use crate::preview::seconds::{play, read, Line};
        let folder = |name: &str| std::path::PathBuf::from(std::env::var(name).unwrap_or_else(|_| panic!("{name} names no folder, so nothing was compared")));
        let mut files: Vec<_> = std::fs::read_dir(folder("DRYDOCK_WALKS").join("seconds")).unwrap().map(|f| f.unwrap().path()).filter(|f| f.extension().is_some_and(|x| x == "walk")).collect();
        files.sort();
        let (mut ticks, mut wrong) = (0, 0);
        for f in files {
            let r = read(&std::fs::read_to_string(&f).unwrap()).unwrap_or_else(|e| panic!("{}: {}", f.display(), e.message));
            let (data, _) = unpack_file(&std::fs::read(folder("DRYDOCK_SAMPLES").join(&r.ship_name)).unwrap()).unwrap();
            let copy = running_copy(&decode_design(&data).unwrap()).unwrap().design;
            let report = crate::checks::report::build_ship_report(&copy, &Default::default()).unwrap().unwrap();
            let mut pilot = recorded::pilot(Hull::of(&report, None));
            let played = play(&r, &mut Ship::cold(&copy, &report).unwrap(), Some(&mut pilot)).unwrap();
            let flew = r.lines.iter().filter(|l| matches!(l.1, Line::Flew { .. })).count();
            println!("{}: {flew} ticks, {} parted\n{played}", f.display(), played.parted.len());
            (ticks, wrong) = (ticks + flew, wrong + played.parted.len());
        }
        assert!(ticks > 0, "there are no recorded flights");
        assert_eq!(wrong, 0);
    }
}
