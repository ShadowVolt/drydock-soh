// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The pilot's half of flying: what the user's hands and a crew pilot's wishes set in `Works::controls`, how it lapses, and how the ship turns by it. How it goes is in flight.rs, the panel's buttons in panels/helm.rs.

use super::flight::{Stands, LIGHT_FT_S, MOST_THRUST};
use super::given::{Ms, PLAYER_TICK_MS};
use super::ship::Ship;
use super::works::{Controls, Drive, OuterLights, Pilot};
use crate::checks::data::sys;
use crate::format::parts::PartId;
use crate::js::jsmath::{cos, exp, sin};
use crate::model::mat4::{identity, Mat4};
use crate::render::game_screens::Alert;
use crate::render::hull_states::ShipState;
use crate::vec3::{length, Vec3};

/// The helm's keys that work while they are held (s_PilotConsoleDefaults and s_PilotConsoleModern, OpenShoresMain@063e763 src/lib/atom/parts/dpstationhelm.cpp:264-316).
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Steer {
    pub pitch_up: bool,
    pub pitch_down: bool,
    pub turn_left: bool,
    pub turn_right: bool,
    pub roll_left: bool,
    pub roll_right: bool,
    /// CI_ThrustF and CI_ThrustB: momentary.
    pub ahead: bool,
    pub back: bool,
    pub left: bool,
    pub right: bool,
    pub up: bool,
    pub down: bool,
    /// CI_Brakes, and CI_BrakesLV for sideways and up alone.
    pub brakes: bool,
    pub brakes_across: bool,
    /// How far the mouse has gone since the last tick, right and down, in pixels times MouseLookSensitivity / 256. **With the Modern keys the mouse flies the ship** from the helm while the cursor isn't free, no
    /// remote camera is on and the key to look round isn't held; it is a stick then that goes back by itself: times e^(-ms / 250), then this added, 100 at most, and over 4 it pitches (down is up)
    /// and turns by its own length (OpenShoresMain@063e763 src/lib/designer/core/audesignerview.cpp:5857-5894; FlightStickIds, OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:4196-4233). Else, and with the Classic keys always, the mouse looks round and this is 0.
    pub stick: [f32; 2],
}

impl Steer {
    /// Bit 0 pitch up, then in the order above (ops.ts PREVIEW_STEER).
    pub fn of_bits(bits: u32) -> Steer {
        let on = |k: u32| bits >> k & 1 == 1;
        Steer {
            pitch_up: on(0),
            pitch_down: on(1),
            turn_left: on(2),
            turn_right: on(3),
            roll_left: on(4),
            roll_right: on(5),
            ahead: on(6),
            back: on(7),
            left: on(8),
            right: on(9),
            up: on(10),
            down: on(11),
            brakes: on(12),
            brakes_across: on(13),
            stick: [0.0; 2],
        }
    }
}

/// A key's strength grows for so long (dicontrolinput.cpp:295-309).
const GROWS_MS: Ms = 500;
/// What is held lapses after so long: ControlDecayMs (OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.h:808), and with nobody at the helm.
const USERS_LAPSE_MS: Ms = 20;
const LAPSE_MS: Ms = 250;
/// Under so much the stick is dead; and how long until it is back by all but a third.
const DEAD_STICK: f64 = 4.0;
const STICK_MS: f32 = 250.0;
/// On the ground the nose comes up from this speed on alone: 50 mph (PitchUp, davessel.h:3394-3411).
const ROTATES_FT_S: f64 = 50.0 * 5280.0 / 3600.0;

/// SetInMotion and ForceMotion (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:8804-8813, :9373-9386): it stays in motion for two seconds then, even if it doesn't move.
pub(super) fn set_in_motion(ship: &mut Ship, now: Ms) {
    ship.works.motion.at_rest = false;
    ship.works.motion.moved = now;
}

/// What thrusts now, -10 to 10: sideways, lengthwise and up (ThrustLateral, ThrustLongitudinal, ThrustVertical, davessel.h:4735-4755).
pub fn thrusts(c: &Controls) -> [i8; 3] {
    [c.thrust[0], if c.thrust[1] != 0 { c.thrust[1] } else { c.throttle }, c.thrust[2]]
}

/// **The user's way in.** What the held keys and the stick set in `Works::controls` (dpstationhelm.cpp:1344-2364, the cases of the names above; PitchUp and the others, davessel.h), each tick they sit at the helm. Nothing on a
/// ship that is new. Of two keys that mean the opposite both are heard, in the order of the game's table (dpstationhelm.cpp:18-94): of two turns the later has it, two thrusts undo each other.
///
/// `now` is the tick's end. The controls are heard at its beginning, and every time here is that.
pub fn hear(ship: &mut Ship, steer: &Steer, now: Ms) {
    let at = now.saturating_sub(PLAYER_TICK_MS);
    // Each key's strength, 0 to 100, in the order of `Controls::turning_since`: 0 in the tick it goes down.
    let keys = [steer.pitch_up, steer.pitch_down, steer.turn_left, steer.turn_right, steer.roll_left, steer.roll_right];
    let c = &mut ship.works.controls;
    let strong: [u8; 6] = std::array::from_fn(|k| {
        if !keys[k] {
            c.turning_since[k] = None;
            return 0;
        }
        let held = at.saturating_sub(*c.turning_since[k].get_or_insert(at));
        (100 * held.min(GROWS_MS) / GROWS_MS) as u8
    });
    // The mouse as a stick (audesignerview.cpp:5857-5894): it goes back by itself, then what the mouse did is added.
    let back = f64::from(exp(f64::from(-(PLAYER_TICK_MS as f32) / STICK_MS)) as f32);
    let mut stick: [f64; 2] = std::array::from_fn(|k| c.stick[k] * back + f64::from(steer.stick[k]));
    let [x, y] = stick.map(|v| f64::from(v as f32));
    let long = (x * x + y * y).sqrt() as f32;
    if long > 100.0 {
        stick = stick.map(|v| v * f64::from(100.0 / long));
    }
    c.stick = stick;
    if ship.power.is_new {
        return;
    }

    for (k, axis, way) in [(2, 2, 1), (3, 2, -1), (0, 0, 1), (1, 0, -1), (4, 1, -1), (5, 1, 1)] {
        if keys[k] {
            turn(ship, axis, way, strong[k], at);
        }
    }
    for (held, axis, way) in [(steer.ahead, 1, 1), (steer.back, 1, -1), (steer.left, 0, -1), (steer.right, 0, 1), (steer.up, 2, 1), (steer.down, 2, -1)] {
        if held {
            push(ship, axis, way, at);
        }
    }
    let c = &mut ship.works.controls;
    if steer.brakes {
        (c.brakes, c.brakes_heard) = (true, at);
    }
    if steer.brakes_across {
        (c.brakes_across, c.brakes_across_heard) = (true, at);
    }
    // After the keys, so it goes before them. qRound: a half goes up. Down on the mouse is the nose down.
    let whole = |v: f64| (v + 0.5).floor();
    for (v, axis, way) in [(whole(-stick[1]), 0, 1), (whole(stick[0]), 2, -1)] {
        if v.abs() > DEAD_STICK {
            turn(ship, axis, if v > 0.0 { way } else { -way }, v.abs().min(100.0) as u8, at);
        }
    }
}

/// PitchUp, PitchDown, TurnLeft, TurnRight, RollLeft, RollRight (davessel.h:3339-3411, :3761-3805, :4906-4920, :5001-5015): this turn takes the place of the one there was about that axis. **On the ground a ship only turns,** and pitches up
/// at speed or with its middle under water; the key then still ends a turn that was on.
fn turn(ship: &mut Ship, axis: usize, way: i8, strength: u8, at: Ms) {
    let m = &ship.works.motion;
    let can = match (axis, way) {
        (2, _) => true,
        (0, 1) => !m.on_ground || m.submerged || m.speed[1] > ROTATES_FT_S,
        _ => !m.on_ground,
    };
    let c = &mut ship.works.controls;
    c.turns[axis] = 0;
    if strength > 0 && can {
        (c.turns[axis], c.turn_speeds[axis], c.turned[axis]) = (way, strength, at);
        set_in_motion(ship, at);
    }
}

/// IncreaseThrustLongitudinal, DecreaseThrustLateral and the others (davessel.h:999-1060, :1776-1835): a step a tick.
///
/// **A key held at its most falls off it, as in the game:** there the key counts as heard only when it had a step to take, so at the most it lapses while it is held, and climbs again: 10, 10, 8, 9, and up and down 7, 7, 5, 6. Ahead comes to .82 of
/// the full thrust and up to .12 of it instead of .16. A crew pilot has none of this (`obey`), so they can lift a ship that the Up key can't. When the game's own is mended, the marked line goes before the `if`.
fn push(ship: &mut Ship, axis: usize, way: i8, at: Ms) {
    let c = &mut ship.works.controls;
    if c.thrust[axis] * way < MOST_THRUST[axis] {
        c.thrust[axis] += way;
        c.thrust_heard[axis] = at; // this one
        set_in_motion(ship, at);
    }
}

/// What a crew pilot wants of the ship. They press no keys: they set. What is None stays as it is.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Orders {
    /// RollPitchYaw (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:19489-19505): pitch, roll and yaw still to go, radians, about x, y and z as `Controls::turns` has them. It takes the place of what was left.
    pub to_turn: Option<Vec3>,
    pub throttle: Option<i8>,
    /// As `Controls::thrust`.
    pub thrust: Option<[i8; 3]>,
    /// Lengthwise, and across.
    pub brakes: Option<[bool; 2]>,
}

/// **A crew pilot's way in,** `who` by their place in `Crew::people`, whenever they have thought: RollPitchYaw, SetThrottle, SetThrustLateral and the like (davessel.h:4091-4197), Brake and BrakeStop (:596-620). It goes the same way as the
/// user's from there on: one record, one tick. While the user has the helm nobody else is heard.
pub fn obey(ship: &mut Ship, who: usize, orders: &Orders, now: Ms) {
    if ship.works.controls.pilot == Pilot::User {
        return;
    }
    let c = &mut ship.works.controls;
    c.pilot = Pilot::Crew(who);
    let mut wakes = false;
    if let Some(angles) = orders.to_turn {
        c.to_turn = angles.map(|a| a as f32);
        // A ship at rest wakes by this within the second (`flight::wakes`).
        c.to_turn_heard = Some(now);
    }
    if let Some(to) = orders.throttle.map(|t| t.clamp(-10, 10)).filter(|t| *t != c.throttle) {
        (c.throttle, c.throttle_heard) = (to, now);
        wakes |= to != 0;
    }
    if let Some(thrust) = orders.thrust {
        for k in 0..3 {
            let to = thrust[k].clamp(-MOST_THRUST[k], MOST_THRUST[k]);
            if to != c.thrust[k] {
                (c.thrust[k], c.thrust_heard[k]) = (to, now);
                wakes |= to != 0;
            }
        }
    }
    if let Some([ahead, across]) = orders.brakes {
        (c.brakes, c.brakes_across, c.brakes_heard, c.brakes_across_heard) = (ahead, across, now, now);
    }
    if wakes {
        set_in_motion(ship, now);
    }
}

/// Who has the helm now. **When one of the crew has it after the user,** straight away at a second helm or before all has lapsed, what the user held ends at once: nothing lapses for the crew (`lapse`, in the game neither), so the ship would
/// turn for good. Ours. The throttle stays.
pub fn takes(ship: &mut Ship, pilot: Pilot) {
    let crew = |p: Pilot| matches!(p, Pilot::Crew(_));
    if crew(pilot) && !crew(ship.works.controls.pilot) {
        let_go(ship);
        let c = &mut ship.works.controls;
        (c.turns, c.thrust, c.brakes, c.brakes_across) = ([0; 3], [0; 3], false, false);
    }
    ship.works.controls.pilot = pilot;
}

/// Nobody has the helm any longer. The throttle stays; what was held lapses by `lapse`.
pub fn let_go(ship: &mut Ship) {
    let c = &mut ship.works.controls;
    c.pilot = Pilot::Nobody;
    c.turning_since = [None; 6];
    c.stick = [0.0; 2];
}

/// ApplyRotation (davessel.cpp:16400-16569): the turn of a tick of `ms`, 150 at most, in the ship's frame, by the held turns or else by what a crew pilot has still to turn; about z, x, y for the first and
/// y, x, z for the second. None when moored, or with a drive that isn't on and working. The angles are floats, as there. A rocket's speed is turned back by as much in here.
pub fn turned(ship: &mut Ship, stands: &Stands, ms: Ms) -> Option<Mat4> {
    if ship.works.moored || ship.works.drive != Drive::On || !ship.drive_works() {
        return None;
    }
    let seconds = ms.min(150) as f32 / 1000.0;
    let most = turn_rate(ship, stands) * seconds;
    let c = &mut ship.works.controls;
    let mut m = identity();
    if c.turns != [0; 3] {
        for axis in [2, 0, 1] {
            if c.turns[axis] != 0 {
                let by = (f32::from(c.turn_speeds[axis]) * seconds / 100.0).min(most);
                about(&mut m, axis, f64::from(if c.turns[axis] < 0 { -by } else { by }));
            }
        }
        c.to_turn = [0.0; 3];
    } else {
        for axis in [1, 0, 2] {
            let left = c.to_turn[axis];
            let by = left.clamp(-most, most);
            c.to_turn[axis] = if left.abs() > most { left - by } else { 0.0 };
            if by != 0.0 {
                about(&mut m, axis, by.into());
            }
        }
    }
    if m == identity() {
        return None;
    }
    if ship.works.of.rocket {
        ship.works.motion.speed = super::frames::Step::turned(m).way(&ship.works.motion.speed);
    }
    Some(m)
}

/// RotateX, RotateY, RotateZ (OpenShoresMain@063e763 src/lib/math/aumatrix4x4.h:1280-1487), each on the right.
fn about(m: &mut Mat4, axis: usize, by: f64) {
    let (c, s) = (cos(by), sin(by));
    // The two columns that turn into each other.
    let (a, b) = [(1, 2), (2, 0), (0, 1)][axis];
    for r in 0..3 {
        let (p, q) = (m[r * 4 + a], m[r * 4 + b]);
        m[r * 4 + a] = p * c + q * s;
        m[r * 4 + b] = p * -s + q * c;
    }
}

/// DecayMoveActions (davessel.cpp:17311-17428), once: what hasn't been heard lately lapses, a thrust by a step, turns and brakes at once. **The pilot's client calls it twice a tick,** before the movement (dasc.cpp:11565) and after it (davessel.cpp:16599), and so
/// does `flight::tick`. By `Controls::pilot`: after 20 ms for the user, after 250 with nobody at the helm, never for the crew.
pub fn lapse(ship: &mut Ship, now: Ms) {
    let c = &mut ship.works.controls;
    let after = match c.pilot {
        Pilot::Crew(_) => return,
        Pilot::User => USERS_LAPSE_MS,
        Pilot::Nobody => LAPSE_MS,
    };
    let old = |heard: Ms| now.saturating_sub(heard) > after;
    for k in 0..3 {
        if old(c.thrust_heard[k]) {
            c.thrust[k] -= c.thrust[k].signum();
        }
        if old(c.turned[k]) {
            c.turns[k] = 0;
        }
    }
    c.brakes &= !old(c.brakes_heard);
    c.brakes_across &= !old(c.brakes_across_heard);
}

/// How much of the drive works: what it takes of its hits (`System::hits`); 0 without one.
pub(super) fn drive_share(ship: &Ship) -> f32 {
    ship.works.system(sys::MANEUVER_DRIVE).filter(|s| s.hits > 0).map_or(0.0, |s| s.takes as f32 / s.hits as f32)
}

/// TurnRate, rad/s: by what the drive takes, the skews, the water and the speed (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:12189-12231). Floats, as there.
pub fn turn_rate(ship: &Ship, stands: &Stands) -> f32 {
    let w = &ship.works;
    let mut rate = w.of.turn_rate * drive_share(ship);
    let [x, y] = w.turn_skew.map(f32::from);
    let skewed = (x * x + y * y).sqrt() / 39.597_98 * 0.2;
    rate *= 1.0 - skewed;
    // How deep the sea is there, not the ship.
    if stands.sea_ft as f32 > 2.0 {
        rate /= 2.0;
    }
    let speed = length(&w.motion.speed);
    if speed > 0.0 {
        rate *= (1.0 - (speed / LIGHT_FT_S) as f32).max(0.1);
    }
    rate
}

/// What is to be seen of the ship at work, from outside and on its screens.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Shows {
    /// Which glows, streaks and shields: one of the states the 3D view draws already.
    pub state: ShipState,
    /// The FTL effect, 1 to 4, of the drive that is hot (HullState::hot).
    pub hot: Option<u8>,
    pub alert: Alert,
    pub power: bool,
    pub lights: OuterLights,
}

/// AnimateEffectTextures (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:16264-16466), as one of the states the 3D view has. A ship can be in several at once: a hot drive goes before shields,
/// and shields before a drive that is merely on, whose streaks are then left out. A warp drive goes before a wormhole's.
pub fn shows(ship: &Ship, now: Ms) -> Shows {
    let w = &ship.works;
    let hot = |id: &PartId| ship.power.capacitor > 0.0 && ship.ftl_hot(*id);
    let drive = w.of.warp.filter(hot).or_else(|| w.ftl.keys().copied().find(hot));
    let state = match drive {
        Some(id) if Some(id) == w.of.warp => ShipState::Warp,
        Some(id) => match w.ftl.get(&id).map_or(0, |f| f.setting) {
            0 => ShipState::WormholePositive,
            1 => ShipState::WormholeNegative,
            _ => ShipState::WormholeNeutral,
        },
        None if ship.shields_up(now) => ShipState::Shields,
        None if w.drive == Drive::On && ship.drive_works() => ShipState::Flight,
        None => ShipState::Rest,
    };
    let power = ship.power.on();
    Shows {
        state,
        hot: drive.and_then(|id| w.of.ftl_effect.get(&id).copied()),
        alert: w.alert,
        power,
        // The switches stay as they are without power or under a cloak, and nothing shines. (In the game those aboard a cloaked ship still see its lights, dasc.cpp:9614-9623; here nobody does, as with the trail.)
        lights: if power && !w.cloaked { w.lights } else { OuterLights::default() },
    }
}
