// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The player over their body: what the keys make it want, its turn and look, power, poses and jumps.
//!
//! One tick of 10 ms, as the client has it (DaPerson::TickMovement, OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:7794-7837;
//! then the view's ProcessControls, OpenShoresMain@063e763 src/lib/client/core/aumodel.cpp:329-334):
//!  1. `motion::tick`, with the will the last tick left
//!  2. `turn_and_look`      ApplyMovement, :9705-10112
//!  3. `let_keys_lapse`     DecayMoveActions, :7839-8010
//!  4. `hear`               ProcessControlInput, :4942-7612, the keys of this tick
//!
//! `hear` turns the body once more (:7444-7446), by as much as a whole tick allows, so a quick flick turns up to 21.6 degrees a tick.
//!
//! Where a rule of the game hangs on the set of keys in use, it goes by `You::keys`.
//! Left out: flying, mounts, vehicles, riders, consoles, dying, the noise of a suit's thrusters, its visor (it stays closed), and items but the suit's light.

use super::body::{Body, In, Pose};
use super::camera::{turned_x, turned_z};
use super::doors::{press_door, press_lock};
use super::forces::Mind;
use super::given::{Ms, PLAYER_TICK_MS};
use super::ladders::{grab, Grabbed};
use super::lifts::call_lift;
use super::motion::{self, move_by, set_going, Moved, World};
use super::stations;
use super::prompts::{at_the_switch, door_in_sight, lift_of, station, within_press, Said};
use super::turning::{into, orient, out_of, place, rotation};
use super::wish::{Does, KeySet, Will, Wish};
use super::{around::refresh, asks::Where};
use crate::companion::InteriorLight;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::js::jsmath::{atan2, cos, hypot2, sin};
use crate::model::mat4::Mat4;
use crate::vec3::{add_scaled, Vec3};

/// Three turns a second at most (c_AvatarTurnRate, OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:70).
pub const TURN_RAD_S: f32 = std::f32::consts::PI * 2.0 * 3.0;
/// A gunner turns with the gun, once round a second at most (TurretTurnRate, OpenShoresMain@063e763 src/lib/atom/entities/actors/dasentient.h:3249-3252).
const TURRET_RAD_S: f32 = std::f32::consts::PI * 2.0;
/// A held key lapses when the client hasn't seen it for longer than this (ControlDecayMs, OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.h:808-820). In steps of 10 ms the push of a key goes on
/// for two ticks more after the last one it was held in would have ended.
pub const KEY_LAPSES_MS: Ms = 20;
/// The most a mouse movement can ask of one tick, in 1/300 degree (the ranges of CI_LookUp to CI_TurnRight, OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:99-120).
const MOST_TURN: i32 = 30_000;
/// How fast the leveling key turns (`level`): at most 2 s from upside down, and far under the look's `TURN_RAD_S`.
const LEVEL_RAD_S: f32 = std::f32::consts::FRAC_PI_2;
/// The level part of the way ahead under which one looks straight along the ship's up (`level`).
const STRAIGHT: f64 = 0.01;

const DEG2RAD_F: f32 = std::f32::consts::PI / 180.0;
const RAD2DEG_F: f32 = 180.0 / std::f32::consts::PI;

/// The one who walks.
#[derive(Clone, Debug)]
pub struct You {
    pub body: Body,
    pub will: Will,
    pub keys: KeySet,
    /// When each pair of keys was last seen: forward and back, left and right, up and down, the brake.
    pub seen: [Option<Ms>; 4],
    /// ACT_TurnMask and ACT_LookMask: they stay for the tick in which nothing is left to turn, and the body is asked upright in it all the same.
    pub turning: bool,
    pub looking: bool,
    /// The station E took them to in this tick (`stations::after` seats them).
    pub takes: Option<PartId>,
}

const FORWARD_BACK: usize = 0;
const LEFT_RIGHT: usize = 1;
const UP_DOWN: usize = 2;
const BRAKE: usize = 3;

impl You {
    pub fn new(body: Body, keys: KeySet) -> You {
        // One who has just come goes off at full power, and gathers it only from the second time on (m_PowerMove, OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:513, :569, :7927, :7966).
        You { body, will: Will { power: 15, ..Will::default() }, keys, seen: [None; 4], turning: false, looking: false, takes: None }
    }

    fn lapsed(&self, keys: usize, now: Ms) -> bool {
        self.seen[keys].is_none_or(|t| now.saturating_sub(t) > KEY_LAPSES_MS)
    }
}

/// The whole tick, in the order above. What it gives is what came of the tick's move, or of a change of pose that took the body out of the ship or into it.
/// A hard hit is said here. Leaving, coming back and bad air are the run's to say.
pub fn tick(w: &mut World<'_>, you: &mut You, wish: &Wish, said: &mut Vec<Said>) -> Result<Option<Moved>, SohError> {
    let mut moved = motion::tick(w, &mut you.body, &Mind::Player(you.will), PLAYER_TICK_MS)?;
    if let Some(Moved::Blocked { hard: Some(speed), .. }) = moved {
        said.push(Said::HardHit(speed));
    }
    turn_and_look(w, you, PLAYER_TICK_MS)?;
    let_keys_lapse(w, you)?;
    let posed = hear(w, you, wish, said)?;
    you.body.sway(w.now);
    if matches!(posed, Moved::Left | Moved::Joined) {
        // Out and in again within a tick is nothing.
        moved = match (moved, posed) {
            (Some(Moved::Left), Moved::Joined) | (Some(Moved::Joined), Moved::Left) => Some(Moved::Free),
            _ => Some(posed),
        };
    }
    Ok(moved)
}

/// How far to turn now, in radians, of what is left, and that much less left (OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:9761-9810).
fn take(left: &mut i32, most: f32) -> f32 {
    let size = left.unsigned_abs() as f32 / 300.0 * DEG2RAD_F;
    let size = if size > most {
        let used = (most * RAD2DEG_F * 300.0) as i32;
        let sign = left.signum();
        *left -= sign * used;
        return if sign < 0 { -most } else { most };
    } else {
        size
    };
    let now = if *left < 0 { -size } else { size };
    *left = 0;
    now
}

/// ApplyMovement, OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:9705-10112: the body turned about its up and the head tilted by what the will has left, each by the limit of the tick at
/// most; then the body asked upright anew. In the air out of control the velocity keeps its way in the ship. The client's control smoothing is a
/// setting, 0 unless the player sets it (OpenShoresMain@063e763 src/lib/global/core/auglobal.cpp:148), and is left out.
pub fn turn_and_look(w: &mut World<'_>, you: &mut You, ms: Ms) -> Result<(), SohError> {
    if !(you.looking || you.turning || you.will.moves()) {
        return Ok(());
    }
    refresh(w.ask, w.ship, w.outside, &mut you.body)?;
    let rate = if stations::is_gunner(&you.body) {
        TURRET_RAD_S
    } else {
        match you.body.pose {
            Pose::Glide | Pose::Hover => TURN_RAD_S / 2.0,
            Pose::Fly => TURN_RAD_S / 2.5,
            Pose::FlyFast => TURN_RAD_S / 3.0,
            _ => TURN_RAD_S,
        }
    };
    let most = rate * (ms.min(150) as f32 / 1000.0);
    // What a seat holds back is gone, and not kept for later.
    let (tilts, turns) = stations::may_turn(w.ask, w.ship, &you.body);
    let (mut look, mut turn) = (take(&mut you.will.look, most), take(&mut you.will.turn, most));
    if !tilts {
        look = 0.0;
    }
    // To the right is negative about z.
    turn = if turns { -turn } else { 0.0 };

    let b = &mut you.body;
    if look != 0.0 || turn != 0.0 {
        let velocity = (!b.in_control()).then(|| out_of(&b.at, &b.velocity));
        let floor_normal = out_of(&b.at, &b.around.floor_normal);
        let up = out_of(&b.at, &b.around.up);

        if look != 0.0 {
            if may_tilt_head(b) {
                tilt_head(b, b.head + look, w.now);
            } else {
                // Adrift outside: the whole body turns instead.
                tilt_head(b, 0.0, w.now);
                let at = turned_x(&b.at, look as f64);
                put(b, at, w.now);
            }
        }
        if turn != 0.0 {
            let at = turned_z(&b.at, turn as f64);
            put(b, at, w.now);
        }

        if let Some(v) = velocity {
            b.velocity = into(&b.at, &v);
        }
        b.around.up = into(&b.at, &up);
        b.around.floor_normal = into(&b.at, &floor_normal);
    }
    let at = place(&b.at);
    let floor = out_of(&b.at, &b.around.floor_normal);
    orient(b, &at, &floor);
    Ok(())
}

/// **Drydock's own key, which the game doesn't have:** while it is held, one adrift is turned until the body's up is the ship's, and the head with it until it isn't tilted. The way one faces is kept:
/// pitch and roll are taken back, the heading stays. Looking straight along the ship's up has no heading, so it is taken from the top of the head, and one pitches back the short way. Everything here is
/// in the ship's frame (frames.rs), so its up is z however it flies. Place and velocity in the world stay.
pub(super) fn level(w: &mut World<'_>, you: &mut You, ms: Ms) -> Result<(), SohError> {
    refresh(w.ask, w.ship, w.outside, &mut you.body)?;
    let b = &mut you.body;
    // Where something holds the body upright, or sits it down, there is nothing to do.
    let around = &b.around;
    if b.parent != In::World || around.gravity || around.in_water || around.steady || b.pose.is_locked() || b.pose.is_ladder() {
        return Ok(());
    }
    let ahead = [b.at[1], b.at[5], b.at[9]];
    let up = [b.at[2], b.at[6], b.at[10]];
    let flat = hypot2(ahead[0], ahead[1]);
    let heading = if flat < STRAIGHT {
        let back = if ahead[2] > 0.0 { -1.0 } else { 1.0 };
        [back * up[0], back * up[1]]
    } else {
        [ahead[0], ahead[1]]
    };
    let long = hypot2(heading[0], heading[1]);
    let [hx, hy] = [heading[0] / long, heading[1] / long];
    let pitch = atan2(ahead[2], flat);
    // The roll from the up one would have at this pitch, toward the right one would have.
    let (s, c) = (sin(pitch), cos(pitch));
    let roll = atan2(up[0] * hy - up[1] * hx, c * up[2] - s * (up[0] * hx + up[1] * hy));
    let far = pitch.abs().max(roll.abs()).max(f64::from(b.head.abs()));
    if far < 1e-9 {
        return Ok(());
    }
    // All three by one share, so that they arrive together and none goes past.
    let most = f64::from(LEVEL_RAD_S) * ms.min(150) as f64 / 1000.0;
    let keep = if far > most { 1.0 - most / far } else { 0.0 };

    let ((s, c), (sr, cr)) = ((sin(pitch * keep), cos(pitch * keep)), (sin(roll * keep), cos(roll * keep)));
    let y = [c * hx, c * hy, s];
    let z = [cr * -s * hx + sr * hy, cr * -s * hy - sr * hx, cr * c];
    let x = [y[1] * z[2] - y[2] * z[1], y[2] * z[0] - y[0] * z[2], y[0] * z[1] - y[1] * z[0]];
    let mut at = b.at;
    for k in 0..3 {
        (at[k * 4], at[k * 4 + 1], at[k * 4 + 2]) = (x[k], y[k], z[k]);
    }

    let velocity = out_of(&b.at, &b.velocity);
    let floor_normal = out_of(&b.at, &b.around.floor_normal);
    let around_up = out_of(&b.at, &b.around.up);
    tilt_head(b, (f64::from(b.head) * keep) as f32, w.now);
    put(b, at, w.now);
    b.velocity = into(&b.at, &velocity);
    b.around.floor_normal = into(&b.at, &floor_normal);
    b.around.up = into(&b.at, &around_up);
    Ok(())
}

/// ChangePosAndOrientNotParent, OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:9295-9317. It doesn't make the surroundings stale.
pub(super) fn put(b: &mut Body, at: Mat4, now: Ms) {
    b.at = at;
    b.toward = rotation(&b.at);
    b.moved = now;
}

/// OkToTiltHead, OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.h:1448-1455.
fn may_tilt_head(b: &Body) -> bool {
    b.parent == In::Ship || b.around.in_atmosphere || b.pose.is_locked() || b.in_control()
}

/// DaCreature::TiltHeadTo, OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:8875-8937, and TiltHeadsTo's limits (OpenShoresMain@063e763 src/lib/data/biology/dpbody.cpp:7035-7046). Looking up or down keeps a body from its
/// rest, turning doesn't.
pub(super) fn tilt_head(b: &mut Body, angle: f32, now: Ms) {
    if angle == b.head {
        return;
    }
    let [lo, hi] = b.of.head_tilt;
    b.head = if angle > hi {
        hi
    } else if angle < lo {
        lo
    } else {
        angle
    };
    if !b.pose.is_locked() && !b.pose.is_ladder() {
        set_going(b, now);
    }
}

/// SetGeneralPose, OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:8121-8153, for a pose that is only another: nothing moves and nothing is made stale by it. Whether it changed.
pub(super) fn set_pose(b: &mut Body, to: Pose, now: Ms) -> bool {
    if b.pose == to {
        return false;
    }
    b.pose = to;
    b.posed = now;
    true
}

/// DecayMoveActions, OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:7839-8010: keys not seen lately lapse; one more of power; the pose that goes with it.
/// Its jump (ACT_Jump, :7894) is left out, as nothing sets it.
pub fn let_keys_lapse(w: &mut World<'_>, you: &mut You) -> Result<(), SohError> {
    if you.will.look == 0 {
        you.looking = false;
    }
    if you.will.turn == 0 {
        you.turning = false;
    }
    if you.will.brake && you.lapsed(BRAKE, w.now) {
        you.will.brake = false;
        if you.body.pose == Pose::Hover && !you.body.can_hover() {
            set_pose(&mut you.body, Pose::Glide, w.now);
        }
    }
    if !you.will.moves() {
        return Ok(());
    }

    // So that one gathers speed and isn't at full speed at once.
    if you.will.power < you.will.power_max {
        you.will.power += 1;
    }
    if !you.will.keep_going && you.lapsed(FORWARD_BACK, w.now) {
        you.will.forward = false;
        you.will.back = false;
    }
    if you.lapsed(LEFT_RIGHT, w.now) {
        you.will.left = false;
        you.will.right = false;
    }
    if you.lapsed(UP_DOWN, w.now) {
        you.will.up = false;
        you.will.down = false;
    }
    if !you.will.moves() {
        you.will.power = 0;
    }

    refresh(w.ask, w.ship, w.outside, &mut you.body)?;
    // Also when it has just stopped. So a run is a walk once the stamina is gone, and a run again when there is some.
    let to = pose_for(you, you.body.pose);
    set_pose(&mut you.body, to, w.now);
    Ok(())
}

/// ProcessControlInput, OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:4942-7612: this tick's wish, then the pose. The controls are read in the order of the game's table (s_PersonDefaults, :97-330,
/// sampled by SampleKeyInput, OpenShoresMain@063e763 src/lib/atom/controls/dicontrolinput.cpp:1065-1080), then the mouse, then the stand of one who has let go of the crouch
/// (OpenShoresMain@063e763 src/lib/designer/core/audesignerview.cpp:5795, :5905, :5920-5950), whatever order the presses have in the wish.
/// Gives what came of the change of pose, which is a move.
pub fn hear(w: &mut World<'_>, you: &mut You, wish: &Wish, said: &mut Vec<Said>) -> Result<Moved, SohError> {
    let now = w.now;
    let held = &wish.held;
    let mut pose = you.body.pose;
    let was_crouched = pose.is_crouched();
    let was_running = pose.is_running();
    let mut keep_running = was_running;
    let mut run = held.run;
    let mut go_on = false;
    let (mut forward, mut back) = (false, false);
    let pressed = |what: fn(&Does) -> bool| wish.does.iter().any(what);

    if pressed(|d| matches!(d, Does::KeepGoing)) {
        keep_running = false;
        you.seen[FORWARD_BACK] = Some(now);
        go_on = true;
    }
    if held.forward {
        keep_running = false;
        you.seen[FORWARD_BACK] = Some(now);
        forward = true;
    }
    if held.back {
        keep_running = false;
        you.seen[FORWARD_BACK] = Some(now);
        forward = false;
        back = true;
    }
    // Of a pair the later one in the table wins.
    let sideways = held.left || held.right;
    if sideways {
        you.seen[LEFT_RIGHT] = Some(now);
    }
    let mut up_ok = false;
    let mut down_ok = false;
    let mut upright = false;
    if held.up || held.down {
        // With the Modern keys up and down are the jump's and the crouch's too, so they count only where one can go that way (:6897-6925).
        refresh(w.ask, w.ship, w.outside, &mut you.body)?;
        let b = &you.body;
        let base_ok = you.keys == KeySet::Classic || !b.around.gravity || b.around.gravity_well || b.around.in_water || b.pose.is_ladder();
        up_ok = held.up && (base_ok || b.pose.is_flying() || b.can_fly());
        down_ok = held.down && (base_ok || b.pose.is_flying());
        upright = up_ok || down_ok;
        if upright {
            you.seen[UP_DOWN] = Some(now);
        }
    }
    let mut braking = held.brake;
    let mut jumping = held.jump;
    if held.brake_or_jump {
        refresh(w.ask, w.ship, w.outside, &mut you.body)?;
        let jumps = you.body.around.gravity && may_jump(&you.body);
        jumping |= jumps;
        braking |= !jumps;
    }
    if braking {
        keep_running = false;
        you.will.brake = true;
        you.will.keep_going = false;
        you.seen[BRAKE] = Some(now);
    }
    if jumping {
        keep_running = false;
        refresh(w.ask, w.ship, w.outside, &mut you.body)?;
        let b = &mut you.body;
        if may_jump(b) {
            let way = b.pose.jump(b.of.jump_force);
            jump(b, (you.will.jump_power as f32 + 1.0) / 16.0, &way);
            pose = Pose::Jump;
            set_going(b, now);
        }
    }
    if held.crouch {
        keep_running = false;
        pose = Pose::Crouch;
    }
    if pressed(|d| matches!(d, Does::ProneOrStand)) {
        keep_running = false;
        pose = if you.body.pose.is_prone() { Pose::Stand } else { Pose::Prone };
    }
    if pressed(|d| matches!(d, Does::SitOrStand)) {
        keep_running = false;
        pose = if you.body.pose.is_sitting_on_ground() { Pose::Stand } else { Pose::SitOnGround };
    }
    if pressed(|d| matches!(d, Does::Use)) && use_what_is_there(w, you, said, &mut keep_running)? {
        pose = you.body.pose;
    }
    for does in &wish.does {
        match does {
            Does::SuitLight => you.body.light_on = !you.body.light_on,
            Does::Lights { brighter } => switch_lights(w, you, *brighter)?,
            // Not on a ship that is "nu" (dpstationhelm.cpp:1625).
            Does::Gear if !w.ship.power.is_new => said.push(Said::Gear(w.ship.states.gear_up_or_down())),
            _ => {}
        }
    }
    for does in &wish.does {
        match does {
            Does::Door(id) if in_reach(w, &you.body, *id)? => work_door(w, you, *id, said)?,
            Does::Lock(id) if in_reach(w, &you.body, *id)? => {
                let locked = press_lock(w.ship, *id)?;
                said.push(Said::Lock(*id, locked));
            }
            Does::Lift { lift, stop } => {
                refresh(w.ask, w.ship, w.outside, &mut you.body)?;
                // The list of stops hangs in the car alone.
                if lift_of(w.ship, &you.body) == Some(*lift) {
                    let now = w.now;
                    let called = w.with_everyone(&mut you.body, |ship, me| call_lift(ship, *lift, stop, me, now))?;
                    said.push(Said::Lift(*lift, called));
                }
            }
            _ => {}
        }
    }
    // A new movement of the mouse takes the place of what was left of the last one; none leaves it.
    if wish.look != 0 {
        you.will.look = wish.look.clamp(-MOST_TURN, MOST_TURN);
        you.looking = true;
    }
    if wish.turn != 0 {
        you.will.turn = wish.turn.clamp(-MOST_TURN, MOST_TURN);
        you.turning = true;
    }
    if was_crouched && !held.crouch {
        keep_running = false;
        pose = Pose::Stand;
    }

    turn_and_look(w, you, PLAYER_TICK_MS)?;
    if held.level {
        level(w, you, PLAYER_TICK_MS)?;
    }

    // One who runs and only turns, or goes sideways, runs on without the key.
    if !run && keep_running {
        you.will.run = true;
        run = true;
    }

    // It begins, or changes between walk and run. Pressing it once more doesn't end it, though the game's own remark there calls it a toggle: forward, back or the brake do.
    let mut keep_going = false;
    if go_on && (run != was_running || !you.will.keep_going) {
        forward = true;
        keep_going = true;
    }

    let lengthwise = forward || back;
    if lengthwise || sideways || upright {
        let will = &mut you.will;
        if lengthwise {
            will.forward = forward;
            will.back = back;
            will.keep_going = keep_going;
        }
        if sideways {
            will.left = !held.right;
            will.right = held.right;
        }
        if upright {
            will.up = up_ok && !down_ok;
            will.down = down_ok;
        }
        // Backward alone is never a run.
        will.run = (forward || sideways) && run;
    }

    refresh(w.ask, w.ship, w.outside, &mut you.body)?;
    let pose = pose_for(you, pose);
    if pose == you.body.pose {
        return Ok(Moved::Free);
    }
    if !you.body.pose.is_locked() {
        set_going(&mut you.body, now);
    }
    change_pose(w, &mut you.body, pose)
}

/// CI_EnterExit, OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:5675-6190, with the door in the crosshair before it (UpdateInteract, OpenShoresMain@063e763 src/lib/designer/core/audesignerview.cpp:8168-8257): lets go of a ladder; else
/// works the door looked at; else a station in reach; else a ladder. Whether the pose is now what this made it.
fn use_what_is_there(w: &mut World<'_>, you: &mut You, said: &mut Vec<Said>, keep_running: &mut bool) -> Result<bool, SohError> {
    if you.body.pose.is_ladder() {
        *keep_running = false;
        // Stand(), OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.h:1762-1766. The body stays where it hangs, and falls if there is nothing under it.
        set_pose(&mut you.body, Pose::Stand, w.now);
        set_going(&mut you.body, w.now);
        you.will.keep_going = false;
        return Ok(true);
    }
    // The game does this with its Modern keys alone (`modern`, OpenShoresMain@063e763 src/lib/designer/core/audesignerview.cpp:8184, :8253); with Classic doors have only their own key, O.
    // Left out on purpose: most who play with Classic put doors on this key themselves. So E works doors with both sets, and O does too.
    if let Some((id, at)) = door_in_sight(w.ask, &w.ship.states, &you.body)? {
        if within_press(&you.body, &at) {
            work_door(w, you, id, said)?;
        }
        return Ok(false);
    }
    *keep_running = false;
    refresh(w.ask, w.ship, w.outside, &mut you.body)?;
    if let Some(id) = station(w.ask, &w.ship.states, &you.body)? {
        if w.ask.station_type(id).is_some_and(stations::works) {
            you.takes = Some(id);
        } else {
            said.push(stations::not_yet(id));
        }
        return Ok(false);
    }
    Ok(match grab(w, &mut you.body)? {
        Grabbed::Held => true,
        Grabbed::Blocked => {
            said.push(Said::LadderBlocked);
            false
        }
        Grabbed::NoneInReach => false,
    })
}

/// Whether the body can work that door from where it is: by its leaf (CI_DoorOpen, OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:5401-5447) or by its switch.
fn in_reach(w: &World<'_>, b: &Body, door: PartId) -> Result<bool, SohError> {
    if at_the_switch(&w.ship.states, b, door) {
        return Ok(true);
    }
    Ok(door_in_sight(w.ask, &w.ship.states, b)?.is_some_and(|(id, at)| id == door && within_press(b, &at)))
}

fn work_door(w: &mut World<'_>, you: &mut You, door: PartId, said: &mut Vec<Said>) -> Result<(), SohError> {
    let now = w.now;
    let came = w.with_everyone(&mut you.body, |ship, me| press_door(ship, door, me, now))?;
    said.push(Said::Door(door, came));
    Ok(())
}

/// CI_RoomLightsBrighter and CI_RoomLightsDarker, OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:5185-5250. A room without a switch reads as Dark, and setting it does nothing
/// (OpenShoresMain@063e763 src/lib/atom/core/auschelpers.h:492-504). Rooms of one name share theirs.
fn switch_lights(w: &mut World<'_>, you: &mut You, brighter: bool) -> Result<(), SohError> {
    refresh(w.ask, w.ship, w.outside, &mut you.body)?;
    let Where::Room { name, .. } = &you.body.around.place else { return Ok(()) };
    if let Some((_, light)) = w.ship.lights.iter_mut().find(|(room, _)| *room == name) {
        *light = match (*light, brighter) {
            (InteriorLight::Dark, true) | (InteriorLight::Bright, false) => InteriorLight::Dim,
            (InteriorLight::Dim | InteriorLight::Bright, true) => InteriorLight::Bright,
            (InteriorLight::Dim | InteriorLight::Dark, false) => InteriorLight::Dark,
        };
    }
    Ok(())
}

/// SelectPoseForMeOrMount, OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:18402-18539, without wings and mounts: the pose for `asked` with the will as it is. Running needs stamina.
/// Under water one swims or treads water, whatever was asked; one who comes out of it onto a floor lies there. `around` must be fresh.
/// A ladder is asked of the pose the body has, not of `asked`, so only E or the ladder's end takes one off it. The
/// jump key doesn't: it is up as well (Space), its push goes into the climb, `before_the_move` drops the part away from the ladder, and it costs stamina each tick.
pub fn pose_for(you: &You, asked: Pose) -> Pose {
    let b = &you.body;
    if you.will.moves() {
        if b.pose.is_ladder() {
            return Pose::LadderClimb;
        }
        let runs = you.will.run && b.stamina != 0;
        if b.around.swims() {
            return if runs { Pose::SwimFast } else { Pose::Swim };
        }
        if b.can_fly() && !b.around.gravity_well && (you.will.up || (b.pose.is_flying() && !b.on_ground())) {
            if asked != Pose::Prone {
                return if runs { Pose::FlyFast } else { Pose::Fly };
            }
        }
        let base = if b.pose.is_swimming() && b.on_ground() {
            Pose::ProneCreep
        } else if b.pose.is_flying() {
            if asked == Pose::Prone { Pose::Prone } else { Pose::StandWalk }
        } else {
            asked
        };
        match base {
            Pose::Crouch => Pose::CrouchCreep,
            Pose::Prone => Pose::ProneCreep,
            Pose::SitOnGround => Pose::SitOnGroundCreep,
            Pose::Stand | Pose::StandWalk | Pose::StandRun if runs => Pose::StandRun,
            Pose::Stand | Pose::StandWalk | Pose::StandRun => Pose::StandWalk,
            // Out of the water and on no floor.
            Pose::Swim | Pose::SwimFast | Pose::TreadWater if runs => Pose::SwimFast,
            Pose::Swim | Pose::SwimFast | Pose::TreadWater => Pose::Swim,
            other => other,
        }
    } else if b.pose.is_locked() {
        asked
    } else if b.pose.is_ladder() {
        Pose::Ladder
    } else if b.around.swims() {
        Pose::TreadWater
    } else {
        if b.can_hover() && !b.around.gravity_well && b.pose.is_flying() && !b.on_ground() && asked != Pose::Prone {
            return Pose::Hover;
        }
        if b.can_fly() && !b.around.gravity_well && b.pose.is_flying() && !b.on_ground() && asked != Pose::Prone {
            return if you.will.brake { Pose::Hover } else { Pose::Glide };
        }
        let base = if b.pose.is_swimming() && b.on_ground() {
            Pose::Prone
        } else if b.pose.is_flying() {
            if asked == Pose::Prone { Pose::Prone } else { Pose::Stand }
        } else {
            asked
        };
        match base {
            Pose::CrouchCreep => Pose::Crouch,
            Pose::ProneCreep | Pose::Swim | Pose::SwimFast => Pose::Prone,
            Pose::SitOnGroundCreep => Pose::SitOnGround,
            Pose::StandRun | Pose::StandWalk | Pose::TreadWater | Pose::Fly | Pose::FlyFast | Pose::Glide | Pose::Hover => Pose::Stand,
            other => other,
        }
    }
}

/// Changes the pose, and moves the body by the difference in height as a move: blocked, the pose goes back; to prone, weightless and under water it
/// is never blocked, and isn't moved either (OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:7549-7611).
pub fn change_pose(w: &mut World<'_>, b: &mut Body, to: Pose) -> Result<Moved, SohError> {
    let was = b.pose;
    let old = b.middle_over_feet() as f64;
    if !set_pose(b, to, w.now) {
        return Ok(Moved::Free);
    }
    let new = b.middle_over_feet() as f64;
    refresh(w.ask, w.ship, w.outside, b)?;
    let mut moved = Moved::Free;
    if b.around.gravity && !b.around.submerged && !b.pose.is_prone() {
        moved = move_by(w, b, &[0.0, 0.0, new - old])?;
        if matches!(moved, Moved::Blocked { .. }) {
            // No room for it.
            set_pose(b, was, w.now);
            return Ok(moved);
        }
    }
    b.stale = true;
    if !b.pose.is_locked() {
        set_going(b, w.now);
    }
    Ok(moved)
}

/// CanJump, OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:10146-10178. `around` must be fresh. Under a foot off the floor is near enough, and so is weightlessness aboard with no floor
/// below, where the fall is 0.
pub fn may_jump(b: &Body) -> bool {
    if b.pose.is_locked() || b.pose == Pose::Jump || b.pose.is_flying() {
        return false;
    }
    if b.velocity[1].abs() > b.of.jump_under_ft_s as f64 {
        return false;
    }
    b.on_ground() || b.pose.is_ladder() || ((b.around.in_atmosphere || b.parent == In::Ship) && b.around.fall < 1.0)
}

/// Jump, OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:8197-8238: `way` is `Pose::jump`; its force is cut by power, stamina and burden, and by a quarter always.
pub fn jump(b: &mut Body, power: f32, way: &Vec3) {
    let burden = b.of.speed_mod;
    if burden <= 0.0 {
        return;
    }
    let costs = (b.of.jump_stamina * power) as i32;
    let mut force: f32;
    if b.stamina >= costs {
        force = 1.0;
        b.stamina -= costs;
    } else {
        force = b.stamina as f32 / costs as f32;
        b.stamina = 0;
    }
    force *= power;
    force *= burden;
    force *= 0.75;
    let going = [b.velocity[0], b.velocity[1], 0.0];
    b.velocity = add_scaled(&going, way, force as f64);
}

/// The body's own second: stamina (DaCreature::Tock, OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:1377-1420). It rests more in weightlessness, and a closed suit costs one. No one
/// regains any with no air to breathe under water. Left out: hunger.
pub fn second(b: &mut Body) {
    let mut trend = b.pose.stamina_trend();
    if !b.around.gravity {
        trend += 2;
    }
    if b.of.worn.suit && b.of.worn.helmet {
        trend -= 1;
    }
    if trend > 0 {
        if b.around.mouth_under && !b.of.worn.helmet && !b.of.lives_in_water {
            return;
        }
        if b.stamina < b.of.stamina {
            b.stamina = (b.stamina + (b.of.stamina * trend / 100).max(1)).min(b.of.stamina);
        }
    } else if trend < 0 {
        b.stamina = (b.stamina + trend).max(0);
    }
}

#[cfg(test)]
mod tests {
    use super::super::body::{Measures, PoseMeasures};
    use super::super::camera::eye;
    use super::super::wish::Held;
    use super::*;
    use std::sync::Arc;

    fn you() -> You {
        let measures = PoseMeasures { middle_over_feet: 3.0, follows_head: 0.0, eye: [0.0, 0.5, 2.5], head: [0.0, 0.0, 2.25], cross_section: [1.0; 3], neck: vec![[0.0, 0.0, 2.0], [0.0, 0.0, 2.125]], sway: 0.0 };
        let of = Measures {
            name: "Three planes".into(),
            poses: vec![measures; Pose::ALL.len()],
            walk_ft_s: 8.0,
            turn_rad_s: 2.5,
            jump_force: 20.0,
            jump_under_ft_s: 24.0,
            jump_stamina: 1.0,
            stamina: 50,
            mass: 70.0,
            head_thickness: 0.5,
            head_tilt: [-std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2],
            speed_mod: 1.0,
            cycle_s: 0.0,
            neck_leans: 0.0,
            lives_in_water: false,
            can_fly: false,
            can_hover: false,
            worn: Default::default(),
        };
        You::new(Body::standing(Arc::new(of), crate::model::mat4::identity(), 0), KeySet::Modern)
    }

    #[test]
    fn a_flick_is_taken_in_steps_and_to_the_last_unit() {
        let most = TURN_RAD_S * 0.01;
        let mut left = -10_000;
        let first = take(&mut left, most);
        assert_eq!(first, -most);
        // 10.8 degrees of 1/300 each, cut off.
        assert!((-6_761..=-6_760).contains(&left), "{left}");
        while left != 0 {
            assert!(take(&mut left, most) < 0.0);
        }
        assert_eq!(take(&mut left, most), 0.0);
    }

    #[test]
    fn running_needs_the_key_and_stamina_and_no_ladder() {
        let mut y = you();
        y.will.forward = true;
        assert_eq!(pose_for(&y, Pose::Stand), Pose::StandWalk);
        y.will.run = true;
        assert_eq!(pose_for(&y, Pose::Stand), Pose::StandRun);
        assert_eq!(pose_for(&y, Pose::Crouch), Pose::CrouchCreep);
        y.body.stamina = 0;
        assert_eq!(pose_for(&y, Pose::StandRun), Pose::StandWalk);
        y.body.pose = Pose::Ladder;
        assert_eq!(pose_for(&y, Pose::Crouch), Pose::LadderClimb);
        y.will.forward = false;
        assert_eq!(pose_for(&y, Pose::Crouch), Pose::Ladder);
    }

    #[test]
    fn a_running_jump_goes_forward_and_up_alike() {
        let mut y = you();
        y.body.velocity = [0.0, 20.0, -3.0];
        jump(&mut y.body, 1.0, &Pose::StandRun.jump(20.0));
        let push = 20.0 * 1.2 * 0.75 * std::f64::consts::FRAC_1_SQRT_2;
        assert!((y.body.velocity[1] - 20.0 - push).abs() < 1e-9);
        assert!((y.body.velocity[2] - push).abs() < 1e-9);
        assert_eq!(y.body.stamina, 49);
        assert!(Pose::Ladder.jump(20.0)[1] < 0.0, "off a ladder it goes backward");
    }

    #[test]
    fn looking_straight_up_takes_the_eye_back_and_up() {
        let mut y = you();
        let level = eye(&y.body);
        assert_eq!(level, [0.0, 0.5, 2.5]);
        y.body.head = std::f32::consts::FRAC_PI_2;
        let up = eye(&y.body);
        assert!(up[1] < level[1] && up[2] > level[2], "{up:?}");
    }

    #[test]
    fn the_bits_of_a_wish_are_its_keys() {
        assert_eq!(Held::of_bits(0), Held::default());
        assert_eq!(Held::of_bits(1 | 1 << 6 | 1 << 9), Held { forward: true, run: true, crouch: true, ..Held::default() });
        assert_eq!(Held::of_bits(0x7ff).bits(), 0x7ff);
        assert_eq!(Held { brake_or_jump: true, ..Held::default() }.bits(), 1 << 10);
    }

    #[test]
    fn winged_flyers_take_off_glide_hover_brake_and_land_while_humans_and_vacuum_cannot() {
        use super::super::asks::{Floor, Hit, Ladder, Where};
        use super::super::character::{Character, Dna};
        use super::super::figure::measures;
        use super::super::outside::{Outside, Setting};
        use super::super::ship::{Power, Ship};
        use super::super::states::ShipStates;
        use crate::format::parts::PartId;
        use std::collections::BTreeMap;

        struct Bay;
        impl super::super::asks::Asks for Bay {
            fn blocked(&self, _: &ShipStates, _: &Vec3, to: &Vec3) -> Result<Option<Hit>, SohError> {
                Ok((to[2] > 60.0).then_some(Hit { at: *to, normal: [0.0, 0.0, -1.0], part: None }))
            }
            fn room_at(&self, _: &ShipStates, _: &Vec3) -> Result<Where, SohError> {
                Ok(Where::Room { id: PartId(1), name: "Bay".into() })
            }
            fn up_in(&self, _: &ShipStates, _: PartId, _: bool, _: &Vec3) -> Result<Vec3, SohError> {
                Ok([0.0, 0.0, 1.0])
            }
            fn floor(&self, _: &ShipStates, at: &Vec3, _: &Vec3) -> Result<Option<Floor>, SohError> {
                Ok(Some(Floor { height: at[2], normal: [0.0, 0.0, 1.0], gravity_well: false }))
            }
            fn ladder(&self, _: &ShipStates, _: &Vec3) -> Result<Option<Ladder>, SohError> {
                Ok(None)
            }
            fn in_hull(&self, _: &ShipStates, _: &Vec3) -> Result<bool, SohError> {
                Ok(true)
            }
        }

        let flyer_dna = |arm_type: u8| Dna { lives_in_air: true, arm_pairs: 2, arm_type, ..Dna::DEFAULT_HUMAN };
        let run_case = |dna: Dna, keys: KeySet, air_pressure: u8| {
            let of = Arc::new(measures(&Character { dna, ..Character::DEFAULT_HUMAN }, true));
            let mut y = You::new(Body::standing(of, crate::model::mat4::translation(&[0.0, 0.0, 4.0]), 0), keys);
            let power = Power { capacitor: 0.0, plant_on: false, is_new: false, assumed: true, life_support: true, gravity_module: true };
            let mut ship = Ship {
                states: ShipStates::default(),
                lifts: vec![],
                calls: vec![],
                lifts_moved: 0,
                lights: BTreeMap::new(),
                air: [("Bay".into(), air_pressure)].into_iter().collect(),
                power,
                works: super::super::works::Works::none(),
                user_at: None,
                user_as: None,
                mass: 1e6,
                next_second: 0,
            };
            let outside = Outside::of(Setting::Space, Some(0.0));
            let ask = Bay;
            let mut said = vec![];
            let mut now = 0;
            let mut step_wish = |y: &mut You, wish: Wish| {
                now += PLAYER_TICK_MS;
                let mut w = World { ask: &ask, ship: &mut ship, outside: &outside, now, others: Default::default() };
                tick(&mut w, y, &wish, &mut said).unwrap();
            };
            // Let feet settle on deck first.
            for _ in 0..30 {
                step_wish(&mut y, Wish::default());
            }
            let up_held = if keys == KeySet::Modern {
                Held { up: true, jump: true, ..Held::default() }
            } else {
                Held { up: true, ..Held::default() }
            };
            y.body.head = 0.25;
            for _ in 0..120 {
                step_wish(&mut y, Wish { held: up_held, ..Wish::default() });
            }
            let after_up = (y.body.pose, y.body.around.fall, y.body.on_ground(), y.body.can_fly(), y.body.can_hover());
            y.body.head = 0.0;
            for _ in 0..20 {
                step_wish(&mut y, Wish::default());
            }
            let after_release = (y.body.pose, y.body.around.fall, y.body.on_ground());
            for _ in 0..10 {
                step_wish(&mut y, Wish { held: Held { brake: true, ..Held::default() }, ..Wish::default() });
            }
            let during_brake = y.body.pose;
            for _ in 0..10 {
                step_wish(&mut y, Wish::default());
            }
            let after_brake = y.body.pose;
            // Prone cancels flight and lands back on deck.
            step_wish(&mut y, Wish { does: vec![Does::ProneOrStand], ..Wish::default() });
            for _ in 0..200 {
                step_wish(&mut y, Wish::default());
            }
            let after_prone = (y.body.pose, y.body.around.fall, y.body.on_ground());
            (after_up, after_release, during_brake, after_brake, after_prone)
        };

        // Leathery wings (arm_type=6), Classic up: climbs, glides, brakes into Hover, resumes Glide, prone lands.
        let (up, rel, brk, abrk, prone) = run_case(flyer_dna(6), KeySet::Classic, 140);
        assert_eq!((up.0, up.3, up.4), (Pose::Fly, true, false));
        assert!(up.1 > 1.0 && !up.2, "expected leathery flyer to climb off deck, got fall={}, on_ground={}", up.1, up.2);
        assert_eq!(rel.0, Pose::Glide);
        assert!(rel.1 > 0.8 && !rel.2, "expected glider to remain aloft, got fall={}, on_ground={}", rel.1, rel.2);
        assert_eq!(brk, Pose::Hover);
        assert_eq!(abrk, Pose::Glide);
        assert!(prone.2 && !prone.0.is_flying(), "expected flyer to descend back to deck after prone, got pose={:?}, fall={}, on_ground={}", prone.0, prone.1, prone.2);

        // Modern up+jump also enters Fly immediately and climbs.
        let (mup, mrel, _, _, _) = run_case(flyer_dna(6), KeySet::Modern, 140);
        assert_eq!(mup.0, Pose::Fly);
        assert!(mup.1 > 1.0 && !mup.2, "expected Modern up+jump flyer to climb, got fall={}, on_ground={}", mup.1, mup.2);
        assert_eq!(mrel.0, Pose::Glide);

        // Fairy wings (arm_type=4) hover automatically on release.
        let (fup, frel, _, _, _) = run_case(flyer_dna(4), KeySet::Classic, 140);
        assert_eq!((fup.0, fup.4), (Pose::Fly, true));
        assert_eq!(frel.0, Pose::Hover);

        // Vacuum (air_density=0.0) and human cannot fly.
        let (vup, _, _, _, _) = run_case(flyer_dna(6), KeySet::Classic, 0);
        assert!(!vup.3 && !vup.0.is_flying(), "vacuum must forbid flying: {vup:?}");
        let (hup, _, _, _, _) = run_case(Dna::DEFAULT_HUMAN, KeySet::Classic, 140);
        assert!(!hup.3 && !hup.0.is_flying(), "default human must not fly: {hup:?}");
    }
}
