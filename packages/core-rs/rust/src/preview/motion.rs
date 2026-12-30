// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! One tick of a body in motion. It is the same for the player and, in stage 2, the crew; only the length of the tick and the `Mind` differ.
//!
//! The order is the game's, and the walk depends on it. In `tick`, DaAtom::TickMovement (OpenShoresMain@063e763
//! src/lib/atom/entities/base/daatom.cpp:487-773):
//!  1. `turning::turn_upright`                        :512-577
//!  2. velocity + acceleration x dt; then drag + friction x dt off each axis, never past zero   :579-625
//!  3. `forces::before_the_move`                      :630
//!  4. feet under the floor: up by that much at once, nothing asked, and `fall` set to 0 with it   :634-665
//!  5. `move_by` (a move of nothing is made too)      :667-692
//!  6. blocked and still for two seconds: at rest   :693-706
//!  7. `forces::after_the_move`                       :720
//!  8. still for two seconds, weightless with no push or on the floor: at rest   :722-764
//!  9. the velocity is written back unless it came to rest   :766
//!
//! then DaCreature's end of a jump or a ladder (`after_tick`). A body at rest is skipped whole.

use super::around::{refresh, SHIP_UP};
use super::asks::{Asks, Hit};
use super::body::{Body, In, Pose};
use super::crew::Others;
use super::doors;
use super::forces::{self, Mind};
use super::given::Ms;
use super::outside::{move_outside, Outside};
use super::ship::Ship;
use super::turning::{self, into, moved_by, moved_within, out_of, place, placed};
use crate::format::errors::SohError;
use crate::geometry::rasterise::{fuzzy_eq, FUZZ};
use crate::js::jsmath::acos;
use crate::vec3::{add, cross, dot, length, same_point, scale, sub, unit_div_or_x, Vec3};
use std::f64::consts::PI;

/// A body comes to rest when its place hasn't changed for this long. The game asks `ElapsedSec() > 1`, and ElapsedSec is whole seconds with the rest cut off
/// (OpenShoresMain@063e763 src/lib/util/auelapsedtimer.h:156-161, :286-289), so it takes two.
pub const REST_AFTER_MS: Ms = 2_000;
/// A tick longer than this moves nobody (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:499-506).
pub const NO_MOVE_OVER_MS: Ms = 500;
/// PoundsPerKilogram, OpenShoresMain@063e763 src/lib/util/audef.h:923-926. The game weighs in pounds.
const POUNDS_PER_KG: f64 = 2.20462262;
const NONE: Vec3 = [0.0; 3];
/// A jump ends by itself after this (OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:1109).
pub const JUMP_ENDS_MS: Ms = 1_000;
/// Slower than this nothing is hurt by a wall: 15 m/s (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:4974).
pub const HARMLESS_FT_S: f64 = 15.0 * crate::format::units::FEET_PER_METER;

/// What came of a move.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Moved {
    Free,
    Blocked {
        by: Hit,
        /// The speed it hit a barrier at, when that is enough to hurt: Preview says so and hurts nobody before stage 4.
        hard: Option<f64>,
    },
    /// Aboard before, outside now (DaSc::CheckChildExit, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:1862-1890).
    Left,
    Joined,
}

/// The world a body moves in, for one tick. `ship` is changed by a move: automatic doors open before it is tested.
pub struct World<'a> {
    pub ask: &'a dyn Asks,
    pub ship: &'a mut Ship,
    pub outside: &'a Outside,
    pub now: Ms,
    /// Everyone else aboard, for what may move them too (`crew::gather`); empty where nothing can.
    pub others: Others,
}

fn fuzzy_none(v: &Vec3) -> bool {
    fuzzy_eq(v, &NONE)
}

/// One tick of `ms` (`PLAYER_TICK_MS`, `CREW_TICK_MS`). None for a body at rest.
pub fn tick(w: &mut World<'_>, b: &mut Body, mind: &Mind, ms: Ms) -> Result<Option<Moved>, SohError> {
    let moved = if b.at_rest || ms > NO_MOVE_OVER_MS { None } else { Some(tick_moving(w, b, mind, ms)?) };
    // The game asks this of a body at rest too.
    after_tick(w, b)?;
    Ok(moved)
}

/// DaAtom::TickMovement, OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:487-773.
fn tick_moving(w: &mut World<'_>, b: &mut Body, mind: &Mind, ms: Ms) -> Result<Moved, SohError> {
    let seconds = ms as f64 / 1000.0;
    refresh(w.ask, w.ship, w.outside, b)?;
    if turning::turn_upright(b, seconds) {
        b.moved = w.now;
    }

    // `b.velocity` stays the last tick's until the end, and a wall or a change of parent works on that one.
    let accel = forces::acceleration(w.ship, w.outside, b, mind);
    let slow = scale(&add(&forces::drag(b), &forces::friction(b, mind)), seconds);
    let mut v = add(&b.velocity, &scale(&accel, seconds));
    for k in 0..3 {
        if v[k] > 0.0 {
            v[k] -= slow[k];
            if v[k] < 0.0 {
                v[k] = 0.0;
            }
        } else if v[k] < 0.0 {
            v[k] += slow[k];
            if v[k] > 0.0 {
                v[k] = 0.0;
            }
        }
    }
    forces::before_the_move(b, &mut v);

    // Feet under the floor. The surroundings aren't asked again for it.
    if b.around.gravity && b.around.fall < -FUZZ {
        b.at = moved_within(&b.at, &scale(&b.around.up, -b.around.fall));
        b.moved = w.now;
        b.around.fall = 0.0;
    }

    let mut by = NONE;
    if fuzzy_none(&v) {
        v = NONE;
        b.velocity = NONE;
    } else {
        by = scale(&v, seconds);
    }
    let was = b.parent;
    let moved = move_by(w, b, &by)?;
    if matches!(moved, Moved::Blocked { .. }) {
        v = b.velocity;
        if fuzzy_none(&v) && still(w, b) {
            set_at_rest(b);
        }
    } else if b.parent != was {
        v = b.velocity;
    }

    refresh(w.ask, w.ship, w.outside, b)?;
    forces::after_the_move(b, &mut v);
    let done = if !b.around.gravity {
        same_point(&accel, &NONE) && fuzzy_none(&v)
    } else {
        // In water it is the same, on a floor or off it.
        (b.touching_ground() || b.around.in_water) && same_point(&v, &NONE)
    };
    if done && still(w, b) {
        set_at_rest(b);
    }
    if !b.at_rest {
        b.velocity = v;
    }
    Ok(moved)
}

fn still(w: &World<'_>, b: &Body) -> bool {
    w.now.saturating_sub(b.moved) >= REST_AFTER_MS
}

/// DaAtom::Move and DaSc::MoveSubatom (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:3150-3167; OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:8332-8432): `by` in the body's own frame, in feet. Opens the automatic doors
/// it passes, asks the way, and moves the body with its turn, or drops the move whole. There is no sliding along a wall. `body::In::World` goes to `outside::move_outside`.
/// A change of pose uses it too (player.rs). Afterwards `around` is stale, unless it was blocked.
///
/// A move of under `FUZZ` on every axis is free and moves nothing, as there. FilterDestinationLoc does nothing aboard but for an old plan (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:5202-5222).
pub fn move_by(w: &mut World<'_>, b: &mut Body, by: &Vec3) -> Result<Moved, SohError> {
    let by = out_of(&b.at, by);
    if b.parent == In::World {
        return move_outside(w, b, &by);
    }
    let from = place(&b.at);
    let to = add(&from, &by);
    let blocked = way_blocked(w, b, &from, &to)?;
    refresh(w.ask, w.ship, w.outside, b)?;
    if let Some(hit) = blocked {
        b.blocked = true;
        let hard = stopped_by(w.ship, w.outside, b, &hit);
        return Ok(Moved::Blocked { by: hit, hard });
    }
    b.blocked = false;
    let up = out_of(&b.at, &b.around.up);
    carry(w, b, &from, &to, &up);
    if !leaves_ship(w, &to)? {
        return Ok(Moved::Free);
    }
    // They keep the ship's own speed (daatom.cpp:3347-3357); the place is the same, as both are of the ship's frame. Its turning gives them none, there as here.
    b.parent = In::World;
    if w.ship.works.motion.speed != NONE {
        b.velocity = add(&b.velocity, &into(&b.at, &w.ship.works.motion.speed));
    }
    set_going(b, w.now);
    // "Immediately try moving into the next atom domain", and what comes of that isn't asked, though `blocked` shows it.
    move_outside(w, b, &NONE)?;
    Ok(Moved::Left)
}

/// DaSc::IsPathBlocked without shields and old plans, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:7377-7521: the automatic doors open first.
pub(super) fn way_blocked(w: &mut World<'_>, b: &Body, from: &Vec3, to: &Vec3) -> Result<Option<Hit>, SohError> {
    // OpensAutomaticDoors, OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:9279-9283.
    if !b.pose.is_locked() {
        doors::open_automatic(&mut w.ship.states, from, to, w.now);
    }
    w.ask.blocked(&w.ship.states, from, to)
}

/// A free move: a body at rest is turned upright and stood there, any other goes there as it is (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:8391-8411, OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldglobe.cpp:8405-8428).
pub(super) fn carry(w: &World<'_>, b: &mut Body, from: &Vec3, to: &Vec3, floor: &Vec3) {
    if turning::orient(b, to, floor) {
        b.moved = w.now;
    } else if !fuzzy_eq(to, from) {
        b.at = moved_by(&b.at, &sub(to, from));
        b.moved = w.now;
    }
    b.stale = true;
}

/// The velocity after a hit. Zero for a hit with no normal, so for every wall and door (DaPerson::MovementBlocked, OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:15601-15609);
/// off a barrier it is shared with the ship by mass and turned round the face (DaAtom::MovementBlocked, OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:4910-5005). Nothing when gravity works and the
/// face is square to it: that is a floor (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:8352-8360). Gives the speed when it is hard enough to hurt.
pub fn stopped_by(ship: &Ship, o: &Outside, b: &mut Body, by: &Hit) -> Option<f64> {
    // The game turns the ship's own way up by the body's turn there (its GravityNormal() is the ship's, not the body's), which gives the body's z.
    if ship.gravity(o) != 0.0 && fuzzy_eq(&by.normal, &out_of(&b.at, &SHIP_UP)) {
        return None;
    }
    bounced(ship, b, by)
}

/// The same without the question of a floor, which a world doesn't ask (OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldglobe.cpp:8307-8328).
pub(super) fn bounced(ship: &Ship, b: &mut Body, by: &Hit) -> Option<f64> {
    let normal = into(&b.at, &by.normal);
    if same_point(&normal, &NONE) {
        b.velocity = NONE;
        return None;
    }
    if fuzzy_none(&b.velocity) {
        return None;
    }
    let len = length(&normal);
    if len < 0.5 {
        b.velocity = NONE;
        return None;
    }
    let n = normal.map(|x| x / len);
    let speed = length(&b.velocity);
    let vec = b.velocity.map(|x| x / speed);
    let axis = unit_div_or_x(&cross(&vec, &n));
    // AngleTo, src/lib/math/aupoint.h.
    let d = dot(&vec, &n);
    let incidence = if d >= 1.0 {
        0.0
    } else if d <= -1.0 {
        PI
    } else if d == 0.0 {
        PI / 2.0
    } else {
        acos(d)
    };
    let turn = incidence * 2.0 - PI;

    // The momentum of both, shared; the ship counts as standing, as people aboard are measured against it. The masses are floats there, their sum too.
    let mine = (b.of.mass * POUNDS_PER_KG) as f32;
    let its = (ship.mass * POUNDS_PER_KG) as f32;
    let moment = scale(&out_of(&b.at, &b.velocity), mine as f64);
    let both = (mine + its) as f64;
    let result = if both != 0.0 { moment.map(|x| x / both) } else { NONE };
    b.velocity = turning::turned_about(&into(&b.at, &result), turn, &axis);
    (speed >= HARMLESS_FT_S).then_some(speed)
}

/// Neither a ladder in reach nor inside the hull: the ship lets go (DaSc::CheckChildExit, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:1862-1890).
/// A room doesn't hold a body by itself: one that stands out of the hull's collision shape is outside the ship there.
pub fn leaves_ship(w: &World<'_>, at: &Vec3) -> Result<bool, SohError> {
    Ok(w.ask.ladder(&w.ship.states, at)?.is_none() && !w.ask.in_hull(&w.ship.states, at)?)
}

/// DaCreature::TickMovement after the base's (OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:1072-1130): a jump over is a stand; so is a ladder let go by sliding off its end.
pub fn after_tick(w: &mut World<'_>, b: &mut Body) -> Result<(), SohError> {
    let stands = if b.pose == Pose::Jump {
        refresh(w.ask, w.ship, w.outside, b)?;
        b.touching_ground() || w.now.saturating_sub(b.posed) >= JUMP_ENDS_MS
    } else if b.pose.is_ladder() {
        refresh(w.ask, w.ship, w.outside, b)?;
        !b.around.ladder_in_reach
    } else {
        false
    };
    if stands {
        // Stand(), OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.h:1762-1766. The body stays where it is, and its feet find the floor in the next tick.
        b.pose = Pose::Stand;
        b.posed = w.now;
        set_going(b, w.now);
        b.stale = true;
    }
    Ok(())
}

/// Sets a body going (SetInMotion, OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:8804-8813) and stops it (DaCreature::SetAtRest, OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:5951-5956, which turns it upright at once,
/// prone along the floor). `around` must be fresh for the second.
pub fn set_going(b: &mut Body, now: Ms) {
    b.at_rest = false;
    b.moved = now;
}
pub fn set_at_rest(b: &mut Body) {
    b.at_rest = true;
    b.velocity = NONE;
    let floor = out_of(&b.at, &b.around.floor_normal);
    turning::orient(b, &place(&b.at), &floor);
}

/// A body taken over by the ship: the same place, with its matrix built anew from its angles (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:8371-8390, OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldglobe.cpp:8329-8345).
pub(super) fn joined(w: &World<'_>, b: &mut Body, to: &Vec3) {
    b.at = placed(to, &turning::rotation(&b.at));
    // From here on it is measured against the ship (OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldglobe.cpp:8341-8345).
    if w.ship.works.motion.speed != NONE {
        b.velocity = sub(&b.velocity, &into(&b.at, &w.ship.works.motion.speed));
    }
    b.parent = In::Ship;
    b.stale = true;
    set_going(b, w.now);
}

#[cfg(test)]
mod tests {
    //! A world of three planes: a deck at z 0, a wall at x 5 and, where a case has one, a ladder beside the origin.
    use super::super::asks::{Floor, Ladder, Where};
    use super::super::body::{Measures, PoseMeasures};
    use super::super::outside::{Flight, Setting};
    use super::super::player::{level, turn_and_look, You};
    use super::super::ship::Power;
    use super::super::states::ShipStates;
    use super::super::wish::{KeySet, Will};
    use super::*;
    use crate::format::parts::PartId;
    use crate::model::mat4::{identity, translation};
    use std::collections::BTreeMap;
    use std::sync::Arc;

    const MIDDLE: f32 = 3.0;

    struct Planes {
        ladder: bool,
        /// The normal the wall gives: none as a hull's, or a barrier's.
        wall: Vec3,
    }

    impl Asks for Planes {
        fn blocked(&self, _: &ShipStates, from: &Vec3, to: &Vec3) -> Result<Option<Hit>, SohError> {
            Ok((to[0] >= 5.0).then_some(Hit { at: *from, normal: self.wall, part: None }))
        }
        fn room_at(&self, _: &ShipStates, _: &Vec3) -> Result<Where, SohError> {
            Ok(Where::Room { id: PartId(1), name: "Deck".into() })
        }
        fn up_in(&self, _: &ShipStates, _: PartId, _: bool, _: &Vec3) -> Result<Vec3, SohError> {
            Ok([0.0, 0.0, 1.0])
        }
        fn floor(&self, _: &ShipStates, at: &Vec3, _: &Vec3) -> Result<Option<Floor>, SohError> {
            Ok(Some(Floor { height: at[2], normal: [0.0, 0.0, 1.0], gravity_well: false }))
        }
        fn ladder(&self, _: &ShipStates, _: &Vec3) -> Result<Option<Ladder>, SohError> {
            Ok(self.ladder.then_some(Ladder { path: PartId(2), stand: identity() }))
        }
        fn in_hull(&self, _: &ShipStates, _: &Vec3) -> Result<bool, SohError> {
            Ok(true)
        }
    }

    fn ship(gravity: bool) -> Ship {
        let power = Power { capacitor: 0.0, plant_on: false, is_new: false, assumed: false, life_support: gravity, gravity_module: gravity };
        Ship { states: ShipStates::default(), lifts: vec![], calls: vec![], lifts_moved: 0, lights: BTreeMap::new(), air: BTreeMap::new(), power, works: crate::preview::works::Works::none(), user_at: None, user_as: None, mass: 1e6, next_second: 0 }
    }

    fn space() -> Outside {
        Outside { sunlit: false, ..Outside::of(Setting::Space, None) }
    }

    /// A quarter turn to the left and a look up, adrift at 5 ft/s along the ship's y. Never against the game's own designer: by reading alone.
    #[test]
    fn weightless_in_the_designer_the_motion_turns_with_one_and_the_body_stays_upright() {
        for flight in [Flight::Designer, Flight::Play] {
            let o = Outside { flight, ..space() };
            let mut b = body(translation(&[0.0, 0.0, 50.0]));
            b.parent = In::World;
            b.velocity = [0.0, 5.0, 0.0];
            let mut you = You::new(b, KeySet::Classic);
            you.will.turn = -90 * 300;
            you.turning = true;
            let mut s = ship(false);
            let mut w = World { ask: &HULL, ship: &mut s, outside: &o, now: 10, others: Others::default() };
            for _ in 0..10 {
                turn_and_look(&mut w, &mut you, 10).unwrap();
            }
            you.will.look = 5 * 300;
            you.looking = true;
            turn_and_look(&mut w, &mut you, 10).unwrap();
            let going = out_of(&you.body.at, &you.body.velocity);
            let upright = you.body.at[10] > 1.0 - 1e-9;
            let along = if flight == Flight::Designer { [-5.0, 0.0, 0.0] } else { [0.0, 5.0, 0.0] };
            assert!((0..3).all(|k| (going[k] - along[k]).abs() < 0.01), "{flight:?} {going:?}");
            assert_eq!((upright, you.body.head != 0.0), (flight == Flight::Designer, flight == Flight::Designer), "{flight:?}");
        }
    }

    /// The leveling key: after a look up, a turn to the right and a look down, and then looking straight along the ship's up.
    #[test]
    fn adrift_the_key_levels_the_body_and_moves_nothing() {
        let o = Outside { flight: Flight::Play, ..space() };
        let mut s = ship(false);
        for looks in [&[(80, 0), (0, -70), (-60, 0)][..], &[(90, 0)]] {
            let mut b = body(translation(&[0.0, 0.0, 50.0]));
            b.parent = In::World;
            b.velocity = [1.0, 5.0, -2.0];
            let mut you = You::new(b, KeySet::Classic);
            let mut w = World { ask: &HULL, ship: &mut s, outside: &o, now: 10, others: Others::default() };
            for &(up, right) in looks {
                (you.will.look, you.will.turn) = (up * 300, right * 300);
                (you.looking, you.turning) = (true, true);
                for _ in 0..10 {
                    turn_and_look(&mut w, &mut you, 10).unwrap();
                }
            }
            let at = you.body.at;
            let going = out_of(&at, &you.body.velocity);
            let heading = |m: &Mat| {
                // Straight up has none of its own: then it is the way the top of the head points away from.
                let v = if m[1].hypot(m[5]) < 0.01 { [-m[2], -m[6]] } else { [m[1], m[5]] };
                [v[0] / v[0].hypot(v[1]), v[1] / v[0].hypot(v[1])]
            };
            let mut before = at[10];
            assert!(before < 0.9, "{looks:?}");
            for _ in 0..200 {
                level(&mut w, &mut you, 10).unwrap();
                assert!(you.body.at[10] >= before - 1e-12, "never past level");
                before = you.body.at[10];
            }
            let now = you.body.at;
            assert!(now[10] > 1.0 - 1e-12 && you.body.head == 0.0, "{looks:?}");
            assert_eq!([now[3], now[7], now[11]], [at[3], at[7], at[11]]);
            let still = out_of(&now, &you.body.velocity);
            assert!((0..3).all(|k| (still[k] - going[k]).abs() < 1e-9), "{still:?} {going:?}");
            let (was, is) = (heading(&at), heading(&now));
            assert!((was[0] - is[0]).abs() < 0.01 && (was[1] - is[1]).abs() < 0.01, "{was:?} {is:?}");
        }
    }

    #[test]
    fn adrift_one_looks_all_the_way_round_and_up_and_down_go_by_the_body() {
        let o = Outside { flight: Flight::Play, ..space() };
        let mut s = ship(false);
        let mut b = body(translation(&[0.0, 0.0, 50.0]));
        b.parent = In::World;
        let mut you = You::new(b, KeySet::Classic);
        let mut w = World { ask: &HULL, ship: &mut s, outside: &o, now: 10, others: Others::default() };
        // The angle of the way ahead in the ship's y and z.
        let pitch = |m: &Mat| m[9].atan2(m[5]);
        let (mut round, mut before) = (0.0, pitch(&you.body.at));
        for _ in 0..5 {
            (you.will.look, you.looking) = (100 * 300, true);
            for _ in 0..10 {
                turn_and_look(&mut w, &mut you, 10).unwrap();
                let by = (pitch(&you.body.at) - before).rem_euclid(std::f64::consts::TAU);
                assert!(by < std::f64::consts::PI, "it never goes back");
                (round, before) = (round + by, pitch(&you.body.at));
            }
        }
        assert!((round - 500.0_f64.to_radians()).abs() < 0.01 && you.body.head == 0.0, "{round}");

        // 500 degrees leaves the body 140 from where it began: its up points back and down.
        let up = [you.body.at[2], you.body.at[6], you.body.at[10]];
        assert!(up[1] < -0.5 && up[2] < -0.5, "{up:?}");
        for (will, way) in [(Will { up: true, power: 15, ..Will::default() }, 1.0), (Will { down: true, power: 15, ..Will::default() }, -1.0)] {
            // The suit's thrusters push, and nothing else out there.
            let mut b = you.body.clone();
            Arc::make_mut(&mut b.of).worn.suit = true;
            b.pose = Pose::StandWalk;
            run(&HULL, &mut s, &mut b, will, 0..100);
            let going = out_of(&b.at, &b.velocity);
            let along: f64 = (0..3).map(|k| going[k] * up[k]).sum();
            let long = going.iter().map(|v| v * v).sum::<f64>().sqrt();
            assert!(long > 0.1 && (along / long - way).abs() < 1e-6, "{going:?}");
        }
    }

    fn body(at: Mat) -> Body {
        let pose = PoseMeasures { middle_over_feet: MIDDLE, follows_head: 0.0, eye: NONE, head: NONE, cross_section: [2.0, 1.0, 2.0], neck: vec![], sway: 0.0 };
        Body::standing(
            Arc::new(Measures {
                name: "Three planes".into(),
                poses: vec![pose; Pose::ALL.len()],
                walk_ft_s: 8.0,
                turn_rad_s: 2.5,
                jump_force: 10.0,
                jump_under_ft_s: 20.0,
                jump_stamina: 1.0,
                stamina: 100,
                mass: 80.0,
                head_thickness: 0.5,
                head_tilt: [-1.5, 1.5],
                speed_mod: 1.0,
                cycle_s: 0.0,
                neck_leans: 0.0,
                lives_in_water: false,
                can_fly: false,
                can_hover: false,
                worn: Default::default(),
            }),
            at,
            0,
        )
    }
    type Mat = crate::model::mat4::Mat4;

    /// Ticks of 10 ms from `from` ms on, and what the last one gave.
    fn run(ask: &Planes, ship: &mut Ship, b: &mut Body, will: Will, ms: std::ops::Range<Ms>) -> Option<Moved> {
        let o = space();
        let mut last = None;
        for now in ms.step_by(10) {
            last = tick(&mut World { ask, ship, outside: &o, now: now + 10, others: Others::default() }, b, &Mind::Player(will), 10).unwrap();
        }
        last
    }

    const HULL: Planes = Planes { ladder: false, wall: NONE };
    const STANDING: f64 = MIDDLE as f64 + super::super::around::OVER_FLOOR_FT;

    #[test]
    fn a_wall_met_at_an_angle_stops_one_dead() {
        let mut b = body(translation(&[4.9, 0.0, STANDING]));
        b.pose = Pose::StandWalk;
        b.velocity = [5.0, 5.0, 0.0];
        let mut at_wall = None;
        for k in 0..20 {
            let y = b.at[7];
            let was = b.velocity;
            let will = Will { forward: true, right: true, power: 15, ..Will::default() };
            if let Some(Moved::Blocked { .. }) = run(&HULL, &mut ship(true), &mut b, will, k * 10..k * 10 + 10) {
                at_wall = Some((y, was));
                assert_eq!(b.at[7], y, "no sliding along it");
                break;
            }
        }
        assert!(at_wall.is_some());
        assert_eq!(b.velocity, NONE);
    }

    #[test]
    fn feet_come_up_to_the_floor_and_the_body_rests_after_two_whole_seconds() {
        let mut b = body(translation(&[0.0, 0.0, MIDDLE as f64 - 1.0]));
        let mut s = ship(true);
        run(&HULL, &mut s, &mut b, Will::default(), 0..2000);
        assert!((b.at[11] - STANDING).abs() < 1e-12);
        assert!(!b.at_rest);
        run(&HULL, &mut s, &mut b, Will::default(), 2000..2020);
        assert!(b.at_rest);
    }

    #[test]
    fn beside_a_ladder_and_in_a_ship_without_the_gravity_module_nobody_falls() {
        for (ladder, gravity, falls) in [(false, true, true), (true, true, false), (false, false, false)] {
            let mut b = body(translation(&[0.0, 0.0, 20.0]));
            run(&Planes { ladder, wall: NONE }, &mut ship(gravity), &mut b, Will::default(), 0..500);
            assert_eq!(b.at[11] < 20.0, falls, "ladder {ladder}, gravity {gravity}");
        }
    }

    #[test]
    fn a_barrier_shares_the_speed_with_the_ship_by_mass() {
        let mut b = body(translation(&[4.0, 0.0, STANDING]));
        b.velocity = [60.0, 10.0, 0.0];
        let hit = Hit { at: [5.0, 0.0, STANDING], normal: [-1.0, 0.0, 0.0], part: None };
        b.around.up = [0.0, 0.0, 1.0];
        assert!(stopped_by(&ship(true), &space(), &mut b, &hit).is_some_and(|v| (v - 3700f64.sqrt()).abs() < 1e-9));
        // 80 kg against 1,000,000: next to nothing is left, and it goes back from the wall and on along it.
        assert!(b.velocity[0] < 0.0 && b.velocity[0] > -0.01 && b.velocity[1] > 0.0, "{:?}", b.velocity);
        // Straight at it there is no axis to turn about, and the game's Unit then makes one of x: what is left still goes at the wall.
        b.velocity = [60.0, 0.0, 0.0];
        stopped_by(&ship(true), &space(), &mut b, &hit);
        assert!(b.velocity[0] > 0.0 && b.velocity[0] < 0.01, "{:?}", b.velocity);
    }
}
