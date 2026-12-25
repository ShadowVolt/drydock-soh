// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The landed ship finds its ground after its gear went up or down. Everything is in the ship's frame, so to those outside it is the ground that moves
//! (`Outside::ground_z`), and they with it (run.rs `find_the_ground`, `ship_went`).
//!
//! A ship in motion on a world has a body's tick (DaAtom::TickMovement, OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:487-773), with
//! the filters of a ship. **Longer gear lifts it at once, whatever is over it** (:634-665). **Shorter gear leaves it hanging, and it falls,**
//! with the pull and the air against it, onto its lowest point.
//!
//! Three things are otherwise here.
//! **This is the ship nobody can fly.** Once the stations work (`stations::OPEN`), flight.rs has its way down as well, by the game's own rules, and of this file only `in_the_way` is asked.
//!
//! - **It is always awake.**
//!   In the game a ship at rest isn't moved (:489), and the gear's switch neither wakes it nor has its surroundings asked anew (DaSc::LandingGearToggle,
//!   OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:16515-16524): one that has rested keeps its height until the pilot touches a control
//!   (DaVessel::StartMoving, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:16229-16327). Nobody can fly this one, so the switch
//!   counts as that touch.
//! - **It falls without a maneuver drive too.** The game's ship has no acceleration then, not even the planet's (ThrustAcceleration, :10961-10962), and would hang there for good.
//!   A ship is walked long before it has all its systems.
//! - **Someone under it holds it up.** In the game they are in its way (DaCreature::IsObstacle, OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:7109-7124),
//!   and it bounces off them by the way from them to its origin (daatom.cpp:2700-2712, :4910-4977), which would send it off sideways. Here it waits until they are gone.

use super::around::ON_GROUND_FT;
use super::given::{Ms, GRAVITY};
use crate::geometry::rasterise::FUZZ;
use crate::vec3::{dot, sub, Vec3};

/// Nearer than this is touching: half an inch (IsTouchingGround, OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.h:3391-3399).
const TOUCHING_FT: f64 = 0.083 / 2.0;

/// The ship's own way down.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Settling {
    /// ft/s, down.
    pub speed: f64,
    /// Someone is in its way.
    pub held: bool,
}

impl Settling {
    /// A tick of `ms` for a ship whose lowest point is `hang` over the ground, negative under it: how far it rises, negative for down. `air` is the density outside. `in_the_way`: whether someone stops
    /// a move down by so many feet.
    pub fn tick(&mut self, hang: f64, air: f32, ms: Ms, in_the_way: impl Fn(f64) -> bool) -> f64 {
        let seconds = ms as f64 / 1000.0;
        // The planet's pull, then the drag of the speed it had, never past zero. A ship has the cross section and the drag of any atom, 1 ft² (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.h:2808-2811,
        // :2833-2849; daatom.cpp:4473-4500). Off the ground there is no friction up or down (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:11274-11312).
        let c: f32 = (GRAVITY * 2.0) as f32 / (0.05f32 * 1.0 * 176.0 * 176.0);
        let drag = 0.5 * c as f64 * (air / 10.0) as f64 * self.speed * self.speed;
        let mut speed = (self.speed + GRAVITY * seconds - drag * seconds).max(0.0);
        // FilterFinalMoveVector, davessel.cpp:14833-14849.
        if hang < TOUCHING_FT {
            speed = 0.0;
        }
        let (mut rise, mut hang) = (0.0, hang);
        if hang < -FUZZ {
            rise = -hang;
            hang = 0.0;
        }
        // DaWorldGlobe::FilterDestinationLoc, OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldglobe.cpp:8493-8558: no further than the ground, and all the way to it from close by.
        let mut drop = (speed * seconds).min(hang.max(0.0));
        if hang < ON_GROUND_FT {
            drop = hang.max(0.0);
        }
        self.held = drop > FUZZ && in_the_way(drop);
        if self.held {
            self.speed = 0.0;
            return rise;
        }
        // FilterPostMoveVector, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davehicle.cpp:9348-9374.
        self.speed = if hang - drop < TOUCHING_FT { 0.0 } else { speed };
        rise -= drop;
        rise
    }
}

/// Whether someone whose middle is at `at` stops the ship from going by `by`, all in its own frame: they are in the box round all of it as it is then, and it would come no farther from them (DaAtom::CheckCollisionRelativeToAtom,
/// OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:2688-2714). So going down one beside the hull and under a wing counts, and one on the roof doesn't. `reach`: half of their own box.
///
/// As there, one whom a fast ship passes whole within a tick isn't met.
pub fn in_the_way(lo: &Vec3, hi: &Vec3, at: &Vec3, reach: &Vec3, by: &Vec3) -> bool {
    let within = (0..3).all(|k| at[k] + reach[k] >= lo[k] + by[k] && at[k] - reach[k] <= hi[k] + by[k]);
    // From them to the ship's origin, after and before.
    let after = sub(at, by);
    within && dot(&after, &after) <= dot(at, at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn longer_gear_lifts_the_ship_at_once_and_shorter_lets_it_fall_to_the_ground() {
        let mut s = Settling::default();
        assert_eq!((s.tick(-6.0, 0.5, 10, |_| true), s), (6.0, Settling::default()), "whoever is there");
        let (mut hang, mut ticks) = (8.0, 0);
        while hang > 0.0 && ticks < 1000 {
            hang += s.tick(hang, 0.5, 10, |_| false);
            ticks += 1;
        }
        // 8 ft at 32 ft/s²: 0.71 s, and next to no drag.
        assert!((68..=73).contains(&ticks), "{ticks}");
        assert_eq!((hang, s), (0.0, Settling::default()));
    }

    #[test]
    fn one_under_it_holds_it_and_one_on_the_roof_or_beside_it_does_not() {
        let (lo, hi, reach) = ([-10.0, -20.0, -8.0], [10.0, 20.0, 5.0], [1.0, 1.0, 3.0]);
        let stops = |at: Vec3| in_the_way(&lo, &hi, &at, &reach, &[0.0, 0.0, -0.01]);
        assert_eq!([stops([3.0, 3.0, -6.0]), stops([0.0, 0.0, 7.0]), stops([30.0, 0.0, -6.0])], [true, false, false]);
        // Ahead of the origin it stops one from flying on, behind it doesn't.
        let ahead = |at: Vec3| in_the_way(&lo, &hi, &at, &reach, &[0.0, 0.5, 0.0]);
        assert_eq!([ahead([0.0, 21.0, 0.0]), ahead([0.0, -15.0, 0.0])], [true, false]);
        let mut s = Settling { speed: 4.0, held: false };
        assert_eq!((s.tick(5.0, 0.5, 10, |_| true), s), (0.0, Settling { speed: 0.0, held: true }));
    }
}
