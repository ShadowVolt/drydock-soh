// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The other ship with a crew of its own: how it is made, what it does in a tick beside the user's, how the fight ends, and what the page has of it. ../VESSEL.md has the decisions. Job C3.
//!
//! **It goes by the same code as the user's ship** (`Vessel`): its people think in `crew::tick`, its power is `works::second`, its flight `flight::tick`, its shots `guns` and `bays`. Here is only who calls them and when.

use super::told::Came;
use super::{foe, second, Other, Who};
use crate::checks::turret_fire::Pose as Aim;
use crate::companion::IdMap;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::{PartId, StateId};
use crate::format::units::FEET_PER_METER;
use crate::preview::asks::ShipAsks;
use crate::preview::crew::dice::Dice;
use crate::preview::crew::places::{Station, Work};
use crate::preview::flight::{self, Flying};
use crate::preview::helm;
use crate::preview::crew::{Crew, Role};
use crate::preview::frames::Lies;
use crate::preview::given::{Ms, PLAYER_TICK_MS};
use crate::preview::orders::{Posture, ShipOrder};
use crate::preview::outside::Outside;
use crate::preview::player;
use crate::preview::run::Run;
use crate::preview::stations;
use crate::preview::vessel::Vessel;
use crate::preview::works::Motion;
use crate::preview::world::World;
use crate::render::game_screens::Alert;
use crate::vec3::{add_scaled, cross, dot, unit_div_or_x};
use std::sync::Arc;

named! {
    /// What the user has the other ship do, by the game's own postures.
    pub enum Behaves {
        /// Berserk: it hunts until it is red.
        FightsOn = "fightsOn",
        /// Offensive: it hunts, and breaks off when it is hurt.
        Attacks = "attacks",
        /// Defend self: it fires at who did it harm.
        FiresBack = "firesBack",
        /// Nobody is aboard, and nothing of it moves (foe.rs).
        StandsStill = "standsStill",
    }
}

impl Behaves {
    /// None for one without a crew.
    pub fn posture(self) -> Option<Posture> {
        match self {
            Behaves::FightsOn => Some(Posture::Berserk),
            Behaves::Attacks => Some(Posture::Offensive),
            Behaves::FiresBack => Some(Posture::DefendSelf),
            Behaves::StandsStill => None,
        }
    }
}

/// Not the user's ship's, which are 1 and 2, nor the hits', 3.
const CREW_SEED: u64 = 4;
const WORKS_SEED: u64 = 5;

pub struct Enemy {
    pub vessel: Vessel,
    pub told: ToldEnemy,
}

impl Enemy {
    /// A ship of a design with its crew at their stations (OkToTeleportToStation, davessel.cpp:3505-3515), charged and with its plant and drive on, its shields full (SetupArena, dasc.cpp:10484-10510). The inner refusal is in words for the user, as `Foe::of_design` has them.
    ///
    /// Its world is the run's (`Outside` of the user's ship, copied), and the user's ship is `known` from now on. `Run::place_target` puts it at its place after this.
    ///
    /// Its crew and its works have dice of their own (VESSEL.md).
    pub fn of_design(d: &Arc<Design>, name: String, quality: Option<u8>, posture: Posture, run: &mut Run) -> Result<Result<Enemy, String>, SohError> {
        let (copy, r) = match foe::copy_of(d, quality)? {
            Ok((copy, r, _)) => (copy, r),
            Err(why) => return Ok(Err(why)),
        };
        let (mut ship, extents) = Vessel::cold(&copy, &r)?;
        ship.works.dice = Dice::seeded(WORKS_SEED);
        ship.works.posture = posture;
        let known = foe::known_of(name, &copy.design, &r)?;
        let (asks, crew) = (ShipAsks::new(&copy.design)?, Crew::unseen(&copy.design, Dice::seeded(CREW_SEED))?);
        if run.own.known.is_none() {
            // Nobody has a name for the user's ship here but its design's own.
            let (own, r) = (&run.own.copy.design, &run.own.report);
            run.own.known = Some(foe::known_of(r.design_name.clone().unwrap_or_default(), own, r)?);
        }
        let mut vessel = Vessel::of(copy, asks, ship, run.own.outside, crew, &r, extents)?;
        vessel.known = Some(known);
        let mut e = Enemy { vessel, told: ToldEnemy::default() };
        e.make_ready(run.now);
        Ok(Ok(e))
    }

    /// `Vessel::make_ready`: as it is made, and again when both ships are mended. The first officer has the con, as an AI officer takes it with their berth (danpc.cpp:4617-4620).
    pub(super) fn make_ready(&mut self, now: Ms) {
        self.vessel.make_ready(now);
        let Vessel { ship, crew, .. } = &mut self.vessel;
        ship.works.mission.end();
        ship.works.mission.con = crew.people.iter().position(|p| p.role == Role::Officer);
    }

    /// Put elsewhere by the user, or by a start of their ship: at rest there, with nothing thrusting. `world`: the user's outside, whose world is the run's.
    pub fn put(&mut self, lies: Lies, world: &Outside) {
        let v = &mut self.vessel;
        v.ship.works.motion = Motion { attitude: lies.attitude, place: lies.place, drive_has_worked: v.ship.works.motion.drive_has_worked, ..Motion::default() };
        v.ship.works.controls = Default::default();
        v.outside = world.seen_from(lies).where_it_is(v.hull().lowest);
        v.lay = lies;
    }
}

/// How far past a globe's sway a fight begins, besides the two ships' distance: they drift, and turn back for each other. Ours.
const CLEAR_FT: f64 = 25_000.0 * FEET_PER_METER;

/// Where a fight begins out of the sway of a globe (a moon's planet's): to its side as the sun has it, so that ships and globe are in the light, and the globe to port, half lit. The ship lies level by the way up there, which is away from the star.
/// `range_ft`: how far off the other ship is to be; past 100 km it may be in a sway again.
pub fn open_space(world: &World, globe: usize, range_ft: f64) -> Lies {
    let of = &world.globes[world.globes[globe].round.unwrap_or(globe)];
    let sun = world.to_sun(&of.middle);
    // Of the two sides the one away from Home's moon.
    let aside = unit_div_or_x(&cross(&sun, &[0.0, 0.0, 1.0]));
    let place = add_scaled(&of.middle, &aside, of.rules + CLEAR_FT + range_ft.min(100_000.0 * FEET_PER_METER));
    let up = world.here(&place).up;
    let x = unit_div_or_x(&add_scaled(&aside, &up, -dot(&aside, &up)));
    let y = cross(&up, &x);
    Lies { attitude: [x[0], y[0], up[0], 0.0, x[1], y[1], up[1], 0.0, x[2], y[2], up[2], 0.0, 0.0, 0.0, 0.0, 1.0], place }
}

/// Its part of a tick of 10 ms, after all of the user's ship: who has its helm, its turrets, its flight.
pub fn fly(run: &mut Run) {
    let Run { other: Some(Other::Crewed(e)), fight, choices, now, .. } = run else { return };
    let v = &mut e.vessel;
    v.lay = v.outside.lies;
    // A fight that stands still holds it where it is (`lost`).
    if v.is_destroyed() || fight.lost.is_some() {
        return;
    }
    stations::who_has_the_helm(v, false);
    stations::turrets_follow(v);
    v.fly(None, choices.starlight, PLAYER_TICK_MS, *now);
    run.look();
}

/// Its second, when it is due by its own clock.
pub fn tock(run: &mut Run) -> Result<(), SohError> {
    let now = run.now;
    let Some(Other::Crewed(e)) = &mut run.other else { return Ok(()) };
    let v = &mut e.vessel;
    if v.is_destroyed() {
        // Bays that waited went with it.
        for p in std::mem::take(&mut v.guns.waiting) {
            run.fight.told.ended(p.shot, Came::Nothing, vec![], now);
        }
        return Ok(());
    }
    if now < v.ship.next_second {
        return Ok(());
    }
    let (outside, air) = (v.outside, v.ship.air.clone());
    v.with_people(None, now, |ship, people| ship.second(people, &outside, now))?;
    if v.ship.air != air {
        v.air_changed(None);
    }
    v.crew.people.iter_mut().for_each(|p| player::second(&mut p.body));
    // Nobody hears them.
    v.ship.works.mission.said.clear();
    v.ship.next_second = now + v.ship.second_ms();
    second(run, Who::Foe)
}

/// After a hit that would have ended the user's ship (`Hurt::ended`), with a crewed enemy there: `Fight::lost` is set, bays that wait and what flies end as `Came::Nothing`, and both crews hold their fire until `Run::mend_ships`. The enemy's order to attack ends, and it is held at rest where it is. Asked after all that can hit: `fight::tick`, `fight::fly`, `fight::second`.
///
/// Ours: in the game the ship is gone, and the fight with it. Whoever may fire asks `Fight::lost` (`crew_fire::may_fire`), and so does the officer before they hunt again.
pub fn lost(run: &mut Run) {
    let Some(Other::Crewed(e)) = &mut run.other else { return };
    if run.fight.lost.is_some() || !run.own.is_destroyed() {
        return;
    }
    e.vessel.ship.works.mission.end();
    e.put(e.vessel.ship.works.motion.lies(), &run.own.outside);
    run.fight.lost = Some(run.now);
    run.leave_behind();
}

/// How the enemy is manned, for the panel: it stays as its design has it, and the page says what is missing.
#[derive(Clone, PartialEq, Debug)]
pub struct Report {
    pub posture: Posture,
    pub alert: Alert,
    /// Without one nobody aboard fires (:4592, :13157).
    pub officer: bool,
    /// What nobody mans, each with how many: every gun without its gunner, and of the other stations those kinds of which nobody is at any. Sick bay, transporters and troop posts have no part in a fight and aren't among them.
    pub unmanned: Vec<(Work, u32)>,
    /// Its own order to attack stands.
    pub attacks: bool,
    /// Its cloak hides it from the user's ship (`Run::is_enemy_hidden`).
    pub hidden: bool,
    /// Its cloak is on, seen or not: its shields are down for as long (`Ship::cloak_blocks_shields`).
    pub cloaked: bool,
}

pub fn report(e: &Enemy, hidden: bool) -> Report {
    const KINDS: [Work; 9] = [Work::Command, Work::Helm, Work::Navigator, Work::Engineer, Work::PowerRelay, Work::Shield, Work::Sensor, Work::FireControl, Work::Turret];
    let Vessel { ship, crew, .. } = &e.vessel;
    // One on their way there counts.
    let has_one = |s: &Station| crew.people.iter().any(|p| p.wants.seat.or(p.wants.bound_for()) == Some(s.part));
    let unmanned = |work: Work| {
        let of = || crew.places.stations.iter().filter(move |s| s.work == work);
        let empty = of().filter(|s| !has_one(s)).count();
        let counts = matches!(work, Work::FireControl | Work::Turret) || empty == of().count();
        (work, if counts { empty as u32 } else { 0 })
    };
    Report {
        posture: ship.works.posture,
        alert: ship.works.alert,
        officer: crew.people.iter().any(|p| p.role == Role::Officer),
        unmanned: KINDS.into_iter().map(unmanned).filter(|(_, n)| *n > 0).collect(),
        attacks: ship.works.mission.stands() == Some(ShipOrder::Attack),
        hidden,
        cloaked: ship.works.cloaked,
    }
}

// ------------------------------------------------------------------ what a frame has of it

/// The enemy as the page draws it. **It moves at every tick,** so this comes with each frame, and what of it seldom changes only when it did. How it stands to be hit is `Picture::stands`, as of a target that stands still.
#[derive(Clone, Debug)]
pub struct EnemyAt {
    pub flying: Flying,
    /// As the user's: those that turned.
    pub turrets: Vec<(PartId, Aim)>,
    pub gear: Vec<(PartId, StateId)>,
    /// Its glows, lights and alert.
    pub shows: Option<helm::Shows>,
    /// Its cloak hides it from the user's ship: the game draws nothing of it then.
    pub hidden: bool,
}

/// What of it the last frame had. A new enemy has a new one, so its first frame has all.
#[derive(Default)]
pub struct ToldEnemy {
    turrets: IdMap<Aim>,
    gear: IdMap<StateId>,
    shows: Option<helm::Shows>,
}

pub fn seen(run: &mut Run) -> Option<EnemyAt> {
    let hidden = run.is_enemy_hidden();
    let Some(Other::Crewed(e)) = &mut run.other else { return None };
    let (Enemy { vessel, told }, now) = (&mut **e, run.now);
    let ship = &vessel.ship;
    let turrets = ship.works.turrets.iter().filter(|(id, pose)| told.turrets.insert(**id, **pose) != Some(**pose)).map(|(id, pose)| (*id, *pose)).collect();
    let gear = ship.states.gear.iter().filter(|(id, state)| told.gear.insert(**id, **state) != Some(**state)).map(|(id, state)| (*id, *state)).collect();
    let shows = helm::shows(ship, now);
    Some(EnemyAt { flying: flight::flying(vessel, now), turrets, gear, shows: Some(shows).filter(|s| told.shows.replace(*s) != Some(*s)), hidden })
}
