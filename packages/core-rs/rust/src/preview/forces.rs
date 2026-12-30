// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! What pushes a body and what slows it, in ft/s², in the body's own frame. Ported line for line, f32 where the game has float.
//! `around` must be fresh in all of them (motion.rs sees to it).
//!
//! Left out: flying, hovering and digging (no human does), riding, dying, and the designer's own movement.

use super::around::Around;
use super::body::{Body, In, Pose};
use super::given::GRAVITY;
use super::camera::eye;
use super::figure::WATER_LB;
use super::outside::Outside;
use super::ship::Ship;
use super::turning::{made_long, turned_about_x};
use super::wish::Will;
use crate::js::jsmath::asin;
use crate::vec3::{add, dot, same_point, scale, Vec3};

/// The brake's part on each axis (OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:15221).
pub const BRAKE: f64 = 15.0;

/// IsInVisibleWater: shallower water isn't there for the feet (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:11902-11917).
const SEEN_WATER_FT: f64 = 0.1;

const NONE: Vec3 = [0.0; 3];

/// Gravity alone: DaCreature::Acceleration over DaAtom::Acceleration (OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:5181-5186, IsAffectedByGravity :2152-2200; OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:4385-4462).
/// None on a ladder, none merely in reach of one, none in a Zero gravity void.
pub fn gravity_on(ship: &Ship, o: &Outside, b: &Body) -> Vec3 {
    if b.pose.is_locked() || b.around.ladder_in_reach || b.pose.is_ladder() {
        return NONE;
    }
    if b.around.gravity_well {
        return NONE;
    }
    // One who lives in water holds their depth once their middle is under: nothing pulls or lifts them there (DaCreature::IsAffectedByGravity, OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:2181-2199).
    if b.around.submerged && b.of.lives_in_water {
        return NONE;
    }
    if b.pose.is_flying() && b.can_fly() {
        return NONE;
    }
    let gees = match b.parent {
        In::Ship => ship.gravity(o),
        In::World => b.around.pull,
    };
    let gees = if gees.is_finite() { gees.clamp(-50.0 * GRAVITY, 50.0 * GRAVITY) } else { 0.0 };
    if gees == 0.0 {
        return NONE;
    }
    if b.around.in_water {
        // Upward at a third, and down against the water. 0 for a suit that is under.
        let floats = f64::from(buoyancy(b));
        return if floats == 0.0 { NONE } else { scale(&b.around.up, if floats > 0.0 { gees / 3.0 * floats } else { gees * floats }) };
    }
    scale(&b.around.up, -gees)
}

/// DaCreature::Buoyancy (OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:5172-5220): 1 floats most, -1 sinks most. At the surface it is by how much of the body is out of the water;
/// under it by the density, which a suit makes the water's own (:10352-10357) and which is .98 of it else, but for those who live in it (DpBody::Density).
fn buoyancy(b: &Body) -> f32 {
    let Around { sea_depth, over_sea, .. } = b.around;
    if sea_depth == 0.0 {
        if over_sea > 0.0 {
            let middle = b.middle_over_feet() as f64;
            return if over_sea >= middle { -1.0 } else { (-over_sea / middle) as f32 };
        }
        let eye_over_middle = eye(b)[2];
        if eye_over_middle > 0.0 {
            let eye_over_sea = over_sea + eye_over_middle;
            if eye_over_sea >= 0.0 {
                // Half the neck may be out of the water before one sinks.
                let out = eye_over_sea / eye_over_middle;
                return if out < 0.5 { 0.0 } else { (1.0 - out * 2.0) as f32 };
            }
        }
    }
    let mut density = WATER_LB as f32;
    if !b.of.worn.suit && !b.of.lives_in_water {
        density *= 0.98;
    }
    // Not quite 0 with a suit: the game holds the one in a float and the other in a double, and what is left moves one who swims by a millionth of a foot.
    (WATER_LB / f64::from(density) - 1.0) as f32
}

/// Out in space, where a suit's thrusters alone push and brake: nothing to hold on to, and no suit on.
fn adrift(b: &Body) -> bool {
    b.parent == In::World && !b.around.in_atmosphere && !b.of.worn.suit
}

/// DaPerson::Acceleration (OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:14830-15121): the push of the wish, held back past the speed limits, and gravity.
/// Forward goes along the look, but on a floor along that floor, and slower uphill. `Mind::Crew` is DaCitizen's (OpenShoresMain@063e763 src/lib/atom/entities/actors/dacitizen.cpp:625-780), which is the same as this one's AI half (:14903-14937, :15065-15114).
pub fn acceleration(ship: &Ship, o: &Outside, b: &Body, mind: &Mind) -> Vec3 {
    let will = match mind {
        Mind::Player(will) => will,
        Mind::Crew { distance_left } => return crew_acceleration(ship, o, b, *distance_left),
    };
    let around = &b.around;
    if around.gravity {
        if !b.in_control() {
            return gravity_on(ship, o, b);
        }
    } else if adrift(b) {
        return gravity_on(ship, o, b);
    }

    let vec = b.velocity;
    let speed = speed(b, will.power as f32 / 15.0);

    // Forward and back.
    let mut fmove = NONE;
    let mut hill: f32 = 1.0;
    let move_forward = !will.brake && (will.forward || (b.pose.is_flying() && !b.can_hover()));
    let move_back = !will.brake && !move_forward && will.back;
    if move_forward || move_back {
        fmove = if move_forward { [0.0, 1.0, 0.0] } else { [0.0, -1.0, 0.0] };
        if b.on_ground() && around.gravity && !around.gravity_well && !around.in_water && b.pose != Pose::Jump && !b.pose.is_flying() && !b.pose.is_ladder() {
            // Along the floor, and weaker uphill.
            let along = dot(&fmove, &around.floor_normal);
            fmove = turned_about_x(&fmove, -asin(along));
            if along < 0.0 {
                hill = (1.0 + along) as f32;
            }
        } else {
            fmove = turned_about_x(&fmove, b.head as f64);
        }
    }

    // Sideways.
    let lmove = if will.left {
        [-0.75, 0.0, 0.0]
    } else if will.right {
        [0.75, 0.0, 0.0]
    } else {
        NONE
    };

    // Up and down.
    let vmove = if will.down {
        [0.0, 0.0, -1.0]
    } else if will.up && (!around.gravity || around.gravity_well || around.in_water || b.pose.is_flying() || b.pose.is_ladder()) {
        [0.0, 0.0, 0.5]
    } else {
        NONE
    };

    let mut force = 0.0;
    if speed != 0.0 {
        force = if (around.gravity && (b.on_ground() || around.ladder_in_reach)) || b.pose.is_ladder() {
            // More, to get past the floor's friction.
            (speed as f64 + GRAVITY) * 2.0
        } else {
            speed as f64
        };
    }
    if force > 0.0 {
        force *= hill as f64;
    }

    let mut push = add(&add(&fmove, &lmove), &vmove);
    if !same_point(&push, &NONE) {
        push = made_long(&push, force);
    }

    // Past a speed limit, only what slows. The limits stop the pushing, not the going, so the real speed ripples just over them.
    if around.gravity {
        let faster: [bool; 3] = std::array::from_fn(|k| (vec[k] + push[k]).abs() > vec[k].abs());
        if vec[0].abs() > (speed / 2.0) as f64 && faster[0] {
            push[0] = 0.0;
        }
        if vec[1].abs() > speed as f64 && faster[1] {
            push[1] = 0.0;
        }
        if (vec[2] > (speed / 2.0) as f64 || vec[2] < -speed as f64) && faster[2] {
            push[2] = 0.0;
        }
        if b.pose.is_flying() && push[2] > 0.0 {
            let fd = (around.air_density - 0.15).max(0.0);
            push[2] *= f64::from(fd * 2.0);
        }
        push = add(&push, &gravity_on(ship, o, b));
    }
    push
}

/// Whether one of the crew moves by their own will: DaCitizen's first questions, in both of the functions below. They are the player's too.
fn has_a_say(b: &Body) -> bool {
    if b.around.gravity { b.in_control() } else { !adrift(b) }
}

/// DaCitizen::Acceleration, OpenShoresMain@063e763 src/lib/atom/entities/actors/dacitizen.cpp:625-800. The pose alone says how fast; they push straight ahead, along the look and not along the floor.
/// Where the push would take them over the distance left, it is less. The game compares feet a second with feet there, so they slow down long before: right as it is.
fn crew_acceleration(ship: &Ship, o: &Outside, b: &Body, distance_left: Option<f32>) -> Vec3 {
    if !has_a_say(b) {
        return gravity_on(ship, o, b);
    }
    let around = &b.around;
    let speed = f64::from(speed(b, 1.0));
    let force = if speed == 0.0 {
        0.0
    } else if b.on_ground() || b.pose.is_ladder() || (around.ladder_in_reach && around.gravity) {
        (speed + GRAVITY) * 2.0
    } else {
        speed
    };
    let mut push = if speed == 0.0 { NONE } else { made_long(&turned_about_x(&[0.0, 1.0, 0.0], f64::from(b.head)), force) };

    let v = b.velocity;
    let left = distance_left.map(f64::from);
    if let Some(left) = left {
        let slows = crew_friction(b, distance_left)[1];
        if v[1] + push[1] - slows > left {
            push[1] = left - v[1] + slows;
        }
    }

    if around.gravity {
        for (k, most, least) in [(0, speed / 2.0, -speed / 2.0), (1, speed, -speed), (2, speed / 2.0, -speed)] {
            if (v[k] > most || v[k] < least) && (v[k] + push[k]).abs() > v[k].abs() {
                push[k] = 0.0;
            }
        }
        return add(&push, &gravity_on(ship, o, b));
    }
    let Some(left) = going_somewhere(b, distance_left) else { return NONE };
    let fast = too_fast(&v, left);
    std::array::from_fn(|k| if fast[k] { 0.0 } else { push[k] })
}

/// DaCitizen::Friction, OpenShoresMain@063e763 src/lib/atom/entities/actors/dacitizen.cpp:785-852: weightless, they brake unless they go somewhere and can still stop there.
fn crew_friction(b: &Body, distance_left: Option<f32>) -> Vec3 {
    let from_around = friction_around(b);
    if b.around.gravity || !has_a_say(b) {
        return from_around;
    }
    match going_somewhere(b, distance_left) {
        Some(left) if !too_fast(&b.velocity, left).contains(&true) => from_around,
        _ => add(&from_around, &[BRAKE, BRAKE, BRAKE]),
    }
}

/// The distance left of one who moves and has any.
fn going_somewhere(b: &Body, distance_left: Option<f32>) -> Option<f32> {
    distance_left.filter(|left| *left > 0.0 && b.pose.stationary() != b.pose)
}

/// On which axes they couldn't stop within `left` any more.
fn too_fast(v: &Vec3, left: f32) -> [bool; 3] {
    v.map(|x| {
        let x = x.abs();
        x != 0.0 && (x / f64::from(BRAKE as f32)) as f32 >= (f64::from(left) / x) as f32
    })
}

/// DaCreature::Friction by what is underfoot (OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:5259-5468), and the brake over it (DaPerson::Friction, OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:15123-15222).
/// The bare ground beside a ship is OG_Sand: what the game gives ground with no plants on it and no mountain (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:4013-4034).
pub fn friction(b: &Body, mind: &Mind) -> Vec3 {
    let will = match mind {
        Mind::Player(will) => will,
        Mind::Crew { distance_left } => return crew_friction(b, *distance_left),
    };
    let from_around = friction_around(b);
    if !will.brake {
        return from_around;
    }
    // Braking takes the same control as pushing does.
    let around = &b.around;
    if if around.gravity { !b.in_control() } else { adrift(b) } {
        return from_around;
    }
    if !b.on_ground() && b.can_fly() && b.pose.is_flying() {
        return add(&from_around, &[30.0, 30.0, 30.0]);
    }
    add(&from_around, &[BRAKE, BRAKE, BRAKE])
}

fn friction_around(b: &Body) -> Vec3 {
    // A third of the walk, so that it never holds the body where it is, and at most `most`.
    let no_more_than = |most: f64| {
        let third = (speed(b, 1.0) / 3.0) as f64;
        if third != 0.0 && third < most { [third; 3] } else { [most; 3] }
    };
    // OnGround() is what is underfoot alone: a blocked move doesn't count here, though it does in `Body::on_ground`.
    let Around { on_ground, on_metal, gravity_well, ladder_in_reach, in_water, water_depth, .. } = b.around;
    if on_ground {
        // Side, forward, up.
        return if on_metal { [31.0, 21.0, 31.0] } else { [36.0, 26.0, 26.0] };
    }
    if b.can_hover() && b.pose == Pose::Hover {
        return [15.0, 15.0, 5.0];
    }
    if b.can_fly() && b.pose.is_flying() {
        return [15.0, 0.0, 5.0];
    }
    if b.pose == Pose::Ladder {
        [31.0, 21.0, 50.0]
    } else if b.pose.is_ladder() {
        [31.0, 21.0, 31.0]
    } else if in_water && water_depth > SEEN_WATER_FT {
        let half = (speed(b, 1.0) / 2.0) as f64;
        if half != 0.0 && half < 5.0 { [half, half, half / 5.0] } else { [5.0, 5.0, 1.0] }
    } else if gravity_well || ladder_in_reach {
        no_more_than(5.0)
    } else if b.parent == In::Ship {
        no_more_than(3.0)
    } else {
        NONE
    }
}

/// DaAtom::Drag, OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:4473-4500, with DaCreature::Drag's cross section and a drag coefficient of its own.
pub fn drag(b: &Body) -> Vec3 {
    let p: f32 = if b.around.in_water { 0.5 } else { b.around.air_density / 10.0 };
    if p == 0.0 {
        return NONE;
    }
    let vxv = dot(&b.velocity, &b.velocity);
    if vxv == 0.0 {
        return NONE;
    }
    // DragCoefficient, OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.h:2833-2849.
    let c: f32 = (GRAVITY * 2.0) as f32 / (0.05f32 * 1.0 * 176.0 * 176.0);
    let df = 0.5 * c as f64 * p as f64 * vxv;
    // DaCreature::CrossSectionalArea, OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:5247-5257: with the head level one keeps one's depth.
    let area = if (b.pose.is_flying() || b.around.in_water) && b.head == 0.0 { [2.0, 1.0, 25.0] } else { b.measures().cross_section };
    scale(&area, df)
}

/// DaCreature::MovementSpeed at a share of full power, ft/s (OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:10653-10675): the pose's share of the walk; the burden slows it only in gravity.
pub fn speed(b: &Body, power: f32) -> f32 {
    let mut speed = b.pose.speed_share() * b.of.walk_ft_s;
    speed *= power;
    if b.around.gravity && !b.around.gravity_well && speed > 0.0 {
        speed *= b.of.speed_mod;
    }
    speed
}

/// FilterFinalMoveVector, OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:5958-5981: no creeping downhill, no sideways on a ladder. Its limit, the speed of light, is left out.
pub fn before_the_move(b: &Body, v: &mut Vec3) {
    if b.around.gravity && b.touching_ground() && v[2] < 0.0 && (b.pose.is_prone() || (!b.pose.is_ladder() && v[0] * v[0] + v[1] * v[1] <= 1.0)) {
        v[2] = 0.0;
    }
    if b.pose.is_ladder() {
        v[0] = 0.0;
        v[1] = 0.0;
    }
}

/// FilterPostMoveVector, OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:5983-6012: nothing of the fall is left on a floor.
pub fn after_the_move(b: &Body, v: &mut Vec3) {
    if v[2] >= 0.0 || !b.around.gravity || !b.touching_ground() {
        return;
    }
    if b.blocked {
        v[2] = 0.0;
    } else if b.parent == In::Ship {
        if !b.pose.is_ladder() {
            v[2] = 0.0;
        }
    } else if v[2] < -GRAVITY {
        v[2] = -GRAVITY;
    }
}

/// Who moves the body: the one place where a player's body and a crewman's part ways.
#[derive(Clone, Debug)]
pub enum Mind {
    /// The keys, as player.rs has made them: `Will.power` of 15 ramps the push up.
    Player(Will),
    /// The pose says whether it moves, and it slows for the distance left (MoveDistLimit, `crew::walk::Feet::limit`); None: nothing limits it.
    Crew { distance_left: Option<f32> },
}
