// SPDX-License-Identifier: MIT
//! One ship of a run with all that is about it alone: its copy, how it works, its people, and what lies round it. A run has the user's (`Run::own`), and may have a second with a crew of its own (`Run::other`). VESSEL.md beside this has the decisions.
//!
//! **What is about both** is the run's: the user, the clock, the fight's dice, what flies and the list. Whoever acts for a vessel gets it borrowed apart from the rest.

use super::asks::ShipAsks;
use super::body::{Body, In};
use super::crew::places::Work;
use super::crew::{self, Crew};
use super::doors::Aboard;
use super::fight::party::{Crewed, Hittable, Known, Party};
use super::fight::hit::carry as carry_hurt;
use super::fight::hurt::Hurt;
use super::fight::meet::Shape;
use super::fight::Guns;
use super::finalized::RunningCopy;
use super::flight::{self, Hull};
use super::frames::{carry, Gone, Lies, Stayed, Step};
use super::given::Ms;
use super::asks::Where;
use super::motion::{set_going, World};
use super::outside::Outside;
use super::sees::Sees;
use super::settle::{in_the_way, Settling};
use super::ship::Ship;
use super::tune::Kept;
use super::turning::place;
use super::works::Shields;
use crate::checks::data::sys;
use crate::checks::report::{design_extents, ShipReport};
use crate::companion::GearIs;
use crate::format::errors::SohError;
use crate::geometry::ground::lowest_hull_point;
use crate::vec3::Vec3;
use std::sync::Arc;

pub struct Vessel {
    /// Its parts as they run. **Its volumes and quality are those of the start:** what it flies with is in `report`.
    pub copy: RunningCopy,
    /// What all its figures are worked out from, new when it is tuned (tune.rs).
    pub report: Arc<ShipReport>,
    pub(super) kept: Kept,
    pub asks: ShipAsks,
    pub ship: Ship,
    /// Where it lies in the world. **The world in it is the run's one:** made at a start for the user's ship, and copied from there.
    pub outside: Outside,
    /// What its instruments see outside: the fight puts the other ship there.
    pub sees: Sees,
    pub crew: Crew,
    /// What it fires, and how its crew do.
    pub guns: Guns,
    /// It as something that can be hit; None when its hit points can't be worked out, and then nothing hurts it.
    pub can: Option<Hittable>,
    /// What there is to know of it for others. The user's ship has it from the moment that somebody else has eyes.
    pub known: Option<Known>,
    /// How it lay before this tick.
    pub(super) lay: Lies,
    pub(super) settling: Settling,
    /// What its flight asks of its shape and design; `hull` adds the gear.
    pub(super) shape: Hull,
    /// Where those outside stand while it flies.
    pub(super) stayed: Stayed,
}

/// The user's bodies, for the ship they are on or beside: the one they have, and the one they last had aboard.
pub struct Riders<'a> {
    pub you: &'a mut Body,
    pub last_aboard: &'a mut Body,
}

/// What a tick of flight did, for whoever tells of it.
#[derive(Default)]
pub struct Flew {
    /// Somebody in its way holds it, since this tick.
    pub held_up: bool,
    /// How it went, and how it lay before and after; None when it stayed where it was.
    pub gone: Option<(Step, [Lies; 2])>,
}

impl Vessel {
    /// The ship of a copy, cold, with how far it reaches; and its box, which `of` wants.
    pub(super) fn cold(copy: &RunningCopy, r: &ShipReport) -> Result<(Ship, Option<[Vec3; 2]>), SohError> {
        // Gear is out as a ship is made, so it stands on the first.
        let lowest = [GearIs::Extended, GearIs::Retracted].map(|gear| lowest_hull_point(&copy.design, gear));
        let extents = design_extents(&copy.design)?.model.map(|b| [b.min, b.max]);
        let mut ship = Ship::cold(&copy.design, r)?;
        ship.works.of.lowest = lowest;
        ship.works.of.hindmost = extents.map(|[lo, _]| lo[1]);
        Ok((ship, extents))
    }
    /// All that is about it in one, once its ship, its people and its place are there. `r` and `extents` are those of `cold`.
    pub(super) fn of(copy: RunningCopy, asks: ShipAsks, ship: Ship, outside: Outside, crew: Crew, r: &Arc<ShipReport>, extents: Option<[Vec3; 2]>) -> Result<Vessel, SohError> {
        let can = Hurt::whole(r)?.ok().map(|hurt| {
            let shape = Shape::of(r, &hurt);
            Hittable::new(hurt, shape)
        });
        let guns = Guns::new(&copy.design, r);
        Ok(Vessel { copy, report: r.clone(), kept: Kept::default(), asks, ship, outside, sees: Sees::default(), crew, guns, can, known: None, lay: outside.lies, settling: Settling::default(), shape: Hull::of(r, extents), stayed: Stayed::default() })
    }

    /// It was destroyed. Never asked of the user's own, which flies on (`Party::is_gone`).
    pub fn is_destroyed(&self) -> bool {
        self.can.as_ref().is_some_and(|c| c.hurt.ended.is_some())
    }

    pub fn party(&mut self) -> Party<'_> {
        Party::Crewed(Crewed { ship: &mut self.ship, asks: &self.asks, can: self.can.as_mut(), known: self.known.as_ref() })
    }

    /// The height of its lowest point as its gear stands. With nothing at all to stand on it is the origin's, as in the game, where HullExtents leaves its answer as it was
    /// (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:5797-5821, :7373-7387).
    pub(super) fn lowest(&self) -> Option<f64> {
        self.ship.lowest()
    }

    /// What of its shape its flight asks for.
    pub(super) fn hull(&self) -> Hull {
        // One that lands on its tail stands on its hindmost point, whatever its gear does.
        let lowest = match self.shape.extents {
            Some([lo, _]) if self.shape.lands_on_tail => lo[1],
            _ => self.lowest().unwrap_or(0.0),
        };
        Hull { lowest, ..self.shape }
    }

    /// Where those outside are, the user among them, and how far each reaches: they may be in the ship's way. **Not who stands on the hull:** it lifts them, or goes away under them (`went`). Ours: in the game the ship bounces off them too
    /// (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:2714-2726), and here it would never lift off.
    pub(super) fn those_outside(&self, you: Option<&Body>) -> Vec<(Vec3, Vec3)> {
        let outside = |b: &&Body| b.parent == In::World && !b.around.on_metal;
        you.into_iter().chain(self.crew.people.iter().map(|p| &p.body)).filter(outside).map(|b| (place(&b.at), [1.0, 1.0, f64::from(b.middle_over_feet())])).collect()
    }

    /// A tick of its flight, and all that follows from it. `riders`: None for a ship the user isn't on.
    pub(super) fn fly(&mut self, mut riders: Option<Riders<'_>>, starlight: Option<f32>, ms: Ms, now: Ms) -> Flew {
        let (hull, there) = (self.hull(), self.those_outside(riders.as_ref().map(|r| &*r.you)));
        let stops = |by: &Vec3| hull.extents.is_some_and(|[lo, hi]| there.iter().any(|(at, reach)| in_the_way(&lo, &hi, at, reach, by)));
        let flown = flight::tick(&mut self.ship, &self.outside, &hull, &stops, ms, now);
        let mut out = Flew { held_up: flown.held_up && !self.settling.held, gone: None };
        self.settling.held = flown.held_up;
        if !flown.step.is_none() {
            let was_in_air = self.outside.in_atmosphere;
            out.gone = Some((flown.step, self.went(riders.as_mut(), &flown.step, true, now)));
            self.outside = self.outside.where_it_is(hull.lowest).lit_by_stars(starlight);
            if self.outside.in_atmosphere != was_in_air {
                self.pull_changed(riders.map(|r| r.you), now);
            }
        }
        // In the tick that has the ship's second.
        if now >= self.ship.next_second {
            let stands = flight::stands(&self.ship, &self.outside, &hull);
            flight::strain_second(&mut self.ship, &hull, &stands, now);
        }
        out
    }

    /// **The one way a ship moves.** It goes on in the world, and whoever is outside goes back by as much in its frame: the user and the crew; the camera is the run's to carry (`Run::seen_from_gone`). Those aboard keep their places, and
    /// their surroundings, which hang on the ship alone; only who is on its outside but still held by it has theirs asked anew. `told`: those outside too, as when it flies. How it lay before and after.
    ///
    /// **Nobody on the hull is held by it,** there as here: they are in the world, a rising hull lifts their feet and one that goes sideways slides away under them. But the game tells no one that the ship moves, so there one at rest
    /// on a hull that left hangs in the air until they stir (nothing in davessel.cpp sets another in motion). That is of no use to anyone; here they are set going.
    pub(super) fn went(&mut self, riders: Option<&mut Riders<'_>>, step: &Step, told: bool, now: Ms) -> [Lies; 2] {
        let was = self.ship.works.motion.lies();
        self.ship.works.motion.go(step);
        let gone = Gone { step, was, is: self.ship.works.motion.lies() };
        self.outside = self.outside.seen_from(gone.is);
        let user = riders.map(|r| [&mut *r.you, &mut *r.last_aboard]);
        // The user's are 0 and 1 for `Stayed`, whether they are there or not.
        let all = user.into_iter().flatten().enumerate().chain(self.crew.people.iter_mut().enumerate().map(|(i, p)| (i + 2, &mut p.body)));
        for (who, b) in all {
            if b.parent == In::Ship {
                b.stale |= told && b.around.place == Where::Outside;
                continue;
            }
            if !told {
                carry(b, step);
            } else {
                self.stayed.carry(who, b, &gone);
                b.stale = true;
                if b.at_rest && b.around.on_metal {
                    set_going(b, now);
                }
            }
        }
        [gone.was, gone.is]
    }

    /// Whole again, with every side of its shields full.
    pub(super) fn mend(&mut self, now: Ms) -> Result<(), SohError> {
        self.kept.mended(now);
        if let Some(can) = &mut self.can {
            let hurt = can.hurt.structural() > 0 || can.hurt.systems.iter().any(|s| s.hurt > 0);
            can.hurt.mend(now);
            can.harmed_at = None;
            if hurt {
                carry_hurt(&mut self.ship, &can.hurt)?;
            }
        }
        // As they are now: a mended shield takes its power again.
        let works = &mut self.ship.works;
        works.shield_charge = [works.shield_units(); 6];
        Ok(())
    }

    /// Ready to fight: charged (`Ship::ready`), and all of the crew at their stations. An enemy is so from the first, and the user's ship where the fight begins with the run.
    ///
    /// **The shields are up and the sensors on if somebody sits at them.** In the game that comes with that one's first thought, up to 4 s later, and a fight there doesn't begin so soon. Here a fire control gunner would find the sensors off
    /// at their first thought, and sleep through the next 30 s (OpenShoresMain@063e763 src/lib/atom/entities/actors/dasentient.cpp:13538).
    pub fn make_ready(&mut self, now: Ms) {
        let Vessel { ship, crew, .. } = self;
        ship.ready();
        crew.at_stations(now);
        let mans = |work: Work| crew.people.iter().filter_map(|p| crew.places.station(p.wants.seat?)).any(|s| s.work == work);
        if ship.works.takes(sys::SHIELD) > 0 && mans(Work::Shield) {
            ship.set_shields(Shields::Up);
        }
        if mans(Work::Sensor) {
            ship.turn_sensors(true);
        }
        ship.next_second = now + ship.second_ms();
    }

    /// The pull may have changed, for those at rest too.
    pub(super) fn pull_changed(&mut self, you: Option<&mut Body>, now: Ms) {
        for b in you.into_iter().chain(self.crew.people.iter_mut().map(|p| &mut p.body)) {
            b.stale = true;
            // One at a station rests there whatever pulls.
            if !b.pose.is_locked() {
                set_going(b, now);
            }
        }
    }

    /// Everyone aboard as doors and lifts see them, and their places written back when a lift took them along (stopped, at rest, `stale`).
    pub fn with_people<R>(&mut self, mut you: Option<&mut Body>, now: Ms, f: impl FnOnce(&mut Ship, &mut [Aboard]) -> Result<R, SohError>) -> Result<R, SohError> {
        let Vessel { asks, ship, outside, crew, .. } = self;
        let mut w = World { ask: &*asks, ship, outside, now, others: Default::default() };
        crew::gather(&mut w, you.as_deref_mut(), &mut crew.people, None)?;
        let out = f(w.ship, &mut w.others.aboard)?;
        crew::put_back(&mut w, you, &mut crew.people)?;
        Ok(out)
    }

    /// InvalidateEnvironmentRecursive at the end of BalanceRoomAirPressures (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:16921-16926): once any pressure changed, all aboard ask anew, those who sit or stand still too.
    pub(super) fn air_changed(&mut self, you: Option<&mut Body>) {
        for b in you.into_iter().chain(self.crew.people.iter_mut().map(|p| &mut p.body)) {
            b.stale |= b.parent == In::Ship;
        }
    }
}
