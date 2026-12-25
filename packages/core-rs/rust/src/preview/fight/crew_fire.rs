// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The crew who fire: gunners at turrets and at fire control, and who locks on at the sensors (OpenShoresMain@063e763 src/lib/atom/entities/actors/dasentient.cpp, of which a line number alone is). crew/mind.rs and duty.rs bring them to it, a thought at a time.
//! And what the page tells of it: who holds fire (`held`), and which guns bear on the target (`bears`), each with the reason. Both ask what the gunners ask, by the same functions.
//!
//! The same for the crew of either ship: `Gunnery` says whose they are, and what their target is, which is an enemy. Whether they may fire at it goes by the user's switch, by who commands them, by the mission and by their posture (`may_fire`); before a target without a crew by the switch alone
//! (`order_in_force`). The user aboard counts as the officer without whom no crew fires.
//!
//! **Energy turrets shoot at what flies in before any ship** (`incoming`), whatever the posture but Hold fire. In the game a turret can be told to let them pass (TurretIgnoresMissiles); here none is.

use super::arms::{lens_range_ft, Loads, Sort};
use super::bays::{self, crew_range_ft, emit_loc};
use super::guns::{self, beam_meets, cloak_stops, hidden, load, round_in, sees, sees_body, with_flying, Beam, Gun};
use super::party::Party;
use super::thrown::Thrown;
use super::told::{By, ShotId, Told, Why};
use super::{Field, Gunnery, Who};
use crate::checks::data::{cid, sys};
use crate::checks::turret_fire::{aim_at, muzzle_at, piece_matrices, Muzzle, Pose};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::js::jsmath::{cos, sin};
use crate::model::mat4::{apply_point, apply_vector};
use crate::model::state_parts::TurretBody;
use crate::preview::asks::arc_tangent;
use crate::preview::crew::mind::stay_idle;
use crate::preview::crew::places::{Places, Work};
use crate::preview::crew::{may_leave, Person, Thinking};
use crate::preview::duty;
use crate::preview::frames::Lies;
use crate::preview::given::{Ms, DEG2RAD};
use crate::preview::gunners;
use crate::preview::orders::{Posture, ShipOrder};
use crate::preview::ship::Ship;
use crate::preview::turning::place;
use crate::vec3::{cross, distance, dot, sub, unit_div_or_x, Vec3};
use std::f64::consts::PI;
use std::sync::Arc;

// ------------------------------------------------------------------ orders

/// What the crew are told about the target.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FireOrder {
    /// POSTURE_HoldFire: nobody fires or locks on.
    Hold,
    /// They fire at any enemy they can reach, and a ship that is cloaked stays so.
    AtWill,
    /// AuMissionOrder::Attack: they uncloak to fire, too.
    Attack,
}

/// What holds the whole crew back at once: the user's switch, and a fight that stands still (`Fight::lost`). Against a crew it says no more than that, and `may_fire` the rest; before a target that stands still this is all there is, and they are to attack it.
pub fn order_in_force(g: &Gunnery<'_>) -> FireOrder {
    if g.guns.hold_fire || g.fight.lost.is_some() {
        FireOrder::Hold
    } else if g.against_a_crew() {
        FireOrder::AtWill
    } else if g.target().is_some() {
        FireOrder::Attack
    } else {
        FireOrder::AtWill
    }
}

/// For the cloak (CloakAIFightsInRange and OperateCloakAI, :13793-13845): None without an order to attack; else whether the target is within the farthest bay's range, half as far again for a ship that isn't cloaked yet. Without a bay it is 5,000 ft. Not asked against a crew: there it is `attack::cloaks`.
pub fn attacks_in_range(g: &Gunnery<'_>, ship: &Ship) -> Option<bool> {
    let foe = g.other.as_ref().filter(|_| order_in_force(g) == FireOrder::Attack)?;
    let bays = ship.works.systems.iter().filter(|s| s.id.system == sys::WEAPON).map(|s| bays::range_ft(ship, s.id.which));
    let range = bays.reduce(f64::max).filter(|r| *r > 0.0).unwrap_or(5_000.0);
    let range = if ship.works.cloaked { range } else { range * 1.5 };
    Some(distance(&foe.aimed_at(), &ship.works.motion.place) <= range)
}

/// What a gunner aims at.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Aimed {
    Ship,
    /// One that flies, by its place in `Fight::thrown` now and its shot.
    Flying { which: usize, shot: ShotId },
}

/// **Whether a gunner may fire at the other ship** by posture and mission (:4583, :4649-4724, :13393-13494), in place of `order_in_force` against a crew: an order to attack before all; else by the posture, where Defend self asks `Hittable::was_harmed`; nobody without an officer or the user aboard (:4592, :13157); nobody
/// while `Fight::lost`. `Why` is for `held`.
///
/// `commanded`: an officer or the user is aboard. **`Why::Unhurt` is of ships alone:** what flies in is still shot at.
pub fn may_fire(g: &Gunnery<'_>, ship: &Ship, commanded: bool, now: Ms) -> Result<FireOrder, Why> {
    let harmed = g.can.as_ref().is_some_and(|c| c.was_harmed(now));
    allowed(order_in_force(g) == FireOrder::Hold, ship.works.posture, ship.works.mission.stands(), commanded, harmed)
}

fn allowed(holds: bool, posture: Posture, order: Option<ShipOrder>, commanded: bool, harmed: bool) -> Result<FireOrder, Why> {
    if holds || posture == Posture::HoldFire {
        Err(Why::HoldFire)
    } else if !commanded {
        Err(Why::NoOfficer)
    } else if order == Some(ShipOrder::Attack) {
        Ok(FireOrder::Attack)
    } else if posture == Posture::DefendSelf && !harmed {
        Err(Why::Unhurt)
    } else {
        Ok(FireOrder::AtWill)
    }
}

/// The same for whoever thinks now, whatever the target is. `station`: a station's turrets fire with nobody in command (:4592); its bays don't (:13140-13154).
fn orders(t: &Thinking<'_, '_>, station: bool) -> Result<FireOrder, Why> {
    if t.gunnery.against_a_crew() {
        may_fire(t.gunnery, t.w.ship, station || may_leave(t), t.w.now)
    } else {
        Some(order_in_force(t.gunnery)).filter(|o| *o != FireOrder::Hold).ok_or(Why::HoldFire)
    }
}

/// FindIncomingMissile (:4727-4736; vehicles/davessel.cpp:4590-4624, :4558) for an energy turret: the nearest that flies, of the other ship, within `range_ft` of the muzzle and on the turret's side, and where it is, in the world's frame. It takes the place of any ship. Shells, rockets and bombs count as missiles do.
/// `lies`: their own ship.
pub fn incoming(flying: &[Thrown], me: Who, lies: &Lies, gun: &Gun<'_>, muzzle: &Vec3, range_ft: f64) -> Option<(Aimed, Vec3)> {
    let (from, side) = (lies.place_out(muzzle), lies.way_out(&gun.body.base_axis));
    // (double)gunRange * gunRange.
    let mut nearest = range_ft * range_ft;
    let mut out = None;
    for (which, t) in flying.iter().enumerate().filter(|(_, t)| t.by.ship() != me) {
        let way = sub(&t.lies.place, &from);
        let far2 = dot(&way, &way);
        // Of two as near the later one stays.
        if far2 <= nearest && dot(&way, &side) >= 0.0 {
            nearest = far2;
            out = Some((Aimed::Flying { which, shot: t.shot }, t.lies.place));
        }
    }
    out
}

// ------------------------------------------------------------------ what a gunner asks

/// The place a turret or a bay of `me` is to fire at, in the world's frame.
fn target(field: &Field<'_>, me: Who) -> Result<Vec3, Why> {
    match field.party(me.other()) {
        None => Err(Why::NoTarget),
        Some(f) if f.is_gone(me.other()) => Err(Why::Destroyed),
        Some(f) => Ok(f.aimed_at()),
    }
}

/// IsShipTurretTarget (vehicles/davessel.cpp:14384-14420): within `range_ft` of the muzzle, and not behind the plane through it that is square to the base axis.
fn in_reach(field: &Field<'_>, me: Who, gun: &Gun<'_>, muzzle: &Vec3, range_ft: Option<f64>, any_side: bool) -> Result<Vec3, Why> {
    let aim = target(field, me)?;
    let lies = field.lies(me);
    let way = sub(&aim, &lies.place_out(muzzle));
    let far2 = dot(&way, &way);
    if range_ft.is_some_and(|r| far2 > squared(r)) {
        Err(Why::OutOfRange)
    } else if !any_side && is_hidden(field, me, far2) {
        Err(Why::Hidden)
    } else if !any_side && dot(&way, &lies.way_out(&gun.body.base_axis)) < 0.0 {
        Err(Why::BehindBase)
    } else {
        Ok(aim)
    }
}

/// Whether the other ship's cloak hides it from the crew of `me`, so far off, ft².
fn is_hidden(field: &Field<'_>, me: Who, far2: f64) -> bool {
    field.party(me.other()).zip(field.crewed(me)).is_some_and(|(p, (ship, _))| hidden(p, far2, ship.works.sensor_range()))
}

/// gunRange*gunRange, two floats.
fn squared(range_ft: f64) -> f64 {
    let r = range_ft as f32;
    f64::from(r * r)
}

/// How a gunner has to turn, and the tilt their head has to have, to point the gun at a place of the ship's frame (:4744-4785, with MoveInDirection's turn, :4348-4378). They aim from the gun's **pivot**, by TurretAimMatrix at the turn they have now (data/designs/auscparts.cpp:21424-21443), so the
/// muzzle's own line passes beside the place by as much as it stands off the pivot (turret_fire's `aim_at` is ours and allows for that). From far off the turn comes right in one or two thoughts.
fn turn_toward(t: &TurretBody, turn_now: f64, to: &Vec3) -> (f32, f64) {
    const QUARTER: f64 = PI / 2.0;
    let level = Pose { turn: turn_now, tilt: 0.0 };
    let [_, gun] = piece_matrices(t, &level);
    // RotateToPlane: x the gun's axis, z against the barrel and square to it.
    let x = unit_div_or_x(&apply_vector(&gun, &t.gun_axis));
    let ahead = muzzle_at(t, &level).dir;
    let z = [-ahead[0], -ahead[1], -ahead[2]];
    let y = cross(&z, &x);
    let way = sub(to, &apply_point(&gun, &t.gun_pivot));
    let [vx, vy, vz] = [dot(&x, &way), dot(&y, &way), dot(&z, &way)];
    let wrapped = |a: f64| if a > PI { a - PI * 2.0 } else if a < -PI { a + PI * 2.0 } else { a };
    // YRotation and XRotation (math/aupoint.h:515-525).
    let base = wrapped(arc_tangent(-vx, vz) + QUARTER);
    let tilt = wrapped(arc_tangent(vy, vz) + QUARTER).clamp(-QUARTER, QUARTER);
    // (0,1,0).RotateX(tilt).RotateZ(base)
    let (ahead, up) = (cos(tilt), sin(tilt));
    let v = [-sin(base) * ahead, cos(base) * ahead, up];
    let head = arc_tangent((v[0] * v[0] + v[1] * v[1]).sqrt(), v[2]);
    const HALF: f32 = std::f32::consts::PI;
    let turn = (arc_tangent(v[0], v[1]) - f64::from(HALF / 2.0)) as f32;
    (if turn < -HALF { turn + HALF * 2.0 } else { turn }, head)
}

/// They fire when the gun is no farther off than this: 5 degrees less their rank, which is 1 (:4788).
const NEAR_ENOUGH: f64 = DEG2RAD * (5.0 - 1.0);

// ------------------------------------------------------------------ at a turret

/// Of one of the crew: when they fired last, by the list, which keeps the last 400 shots. The clock of who never fired isn't running (`mind::rate_ms`).
fn last_shot(told: &Told, who: By) -> Option<Ms> {
    told.shots.iter().rev().find(|s| s.by == who).map(|s| s.at)
}

/// UpdateThinkRate at the start of OperateTurret (:4546, :10510-10515): one who hasn't fired for 2.5 s thinks as slowly as the crew at any station, until they fire again. Before every other question, so that it goes for one who still turns, too.
pub fn pace(t: &Thinking<'_, '_>, p: &mut Person) {
    // 2000 + Rank()*500.
    const FAST_FOR_MS: Ms = 2_500;
    let now = t.w.now;
    if last_shot(&t.gunnery.fight.told, By::Crew(t.gunnery.me, t.who)).is_some_and(|at| now.saturating_sub(at) >= FAST_FOR_MS) {
        // ORDER_BattleStation, :10551, and one more as in `mind::rests_ms`.
        p.wants.think_at = now + Ms::from(p.wants.acuity) * 100 + 3_300 + 1;
    }
}

/// OperateTurret (:4535-4819) from where the gunner has power and has finished turning. False when they have nothing to do there, and then the caller has them look round (`stay_idle`).
///
/// Their own rate first (TurretFireMs, :27641-27656: `Guns::skill_ms` for all of them), an empty gun loaded, their orders, the gun's rate; then whether the target is in reach, the turn toward it, and when they are near enough the line from the muzzle to it: only if the target is the first thing on it do they fire (`guns::fire_at`).
/// A beam's gunner takes what flies in before the ship (`incoming`), and aims at where it is, as at a ship.
///
/// **The head tilts at once and the seat turns after the thought:** so the shot goes by the old turn and the new tilt, up to 4 degrees off.
pub fn at_turret(t: &mut Thinking<'_, '_>, p: &mut Person, turret: PartId) -> Result<bool, SohError> {
    let (now, who, in_air, asks) = (t.w.now, By::Crew(t.gunnery.me, t.who), t.w.outside.in_atmosphere, t.w.ask);
    if last_shot(&t.gunnery.fight.told, who).is_some_and(|at| now.saturating_sub(at) < t.gunnery.guns.skill_ms) {
        return Ok(true);
    }
    let told = orders(t, t.w.ship.works.of.station);
    let g = &mut *t.gunnery;
    let ship = &mut *t.w.ship;
    let (copy, me) = (g.guns.copy.clone(), g.me);
    let Some(gun) = Gun::of(&copy, ship, turret)?.filter(|g| g.readable) else { return Ok(false) };
    let Some((_, sort, barrel)) = round_in(&g.guns.loads, turret) else { return Ok(false) };
    if barrel.left == 0 {
        // Without the power for it they try again at the next thought.
        let _ = load(&mut g.guns.loads, ship, turret, sort, now);
        return Ok(false);
    }
    // Those who only fire back have no ship to fire at yet, and still shoot down what comes.
    let no_ship = match told {
        Err(why) if why != Why::Unhurt => return Ok(false),
        told => told.is_err(),
    };
    if ship.works.cloaked {
        return Ok(false);
    }
    if !barrel.is_ready(sort, now) {
        return Ok(true);
    }

    let was = gunners::pose_of(&p.body);
    let muzzle = muzzle_at(gun.body, &was).at;
    let (range, lies) = (gun.crew_range_ft(in_air), ship.works.motion.lies());
    let at_ship = if no_ship { None } else { in_reach(&g.field(ship, asks, None, now), me, &gun, &muzzle, Some(range), false).ok().map(|aim| (Aimed::Ship, aim)) };
    let flies_in = if gun.is_beam() { with_flying(g, |_, flying| incoming(flying, me, &lies, &gun, &muzzle, range)) } else { None };
    let Some((aimed, aim)) = flies_in.or(at_ship) else { return Ok(false) };
    let (turn, tilt) = turn_toward(gun.body, was.turn, &lies.place_in(&aim));
    p.feet.turn = turn;
    let [lo, hi] = p.body.of.head_tilt;
    p.body.head = (tilt as f32).clamp(lo, hi);
    if f64::from(turn.abs()) > NEAR_ENOUGH || (f64::from(p.body.head) - tilt).abs() > NEAR_ENOUGH {
        return Ok(false);
    }
    let line = Muzzle { at: muzzle, dir: muzzle_at(gun.body, &gunners::pose_of(&p.body)).dir };
    let at_body = if let Aimed::Flying { which, .. } = aimed { Some(which) } else { None };
    let clear = with_flying(g, |g, flying| {
        let field = g.field(ship, asks, None, now);
        match at_body {
            Some(which) => sees_body(&field, me, &line, which, flying),
            None => Ok(sees(&field, me, &line, &aim, flying)?.is_ok()),
        }
    })?;
    if clear {
        // PositionTurret.
        gunners::follow(ship, turret, &p.body);
        // Why it didn't fire after all is in `held`.
        if let Ok(Some(_)) = guns::fire_at(g, ship, asks, turret, who, at_body, now)? {
            // UpdateThinkRate again: the quick one, which is what `mind::rests_ms` has.
            p.wants.think_at = Ms::MAX;
        }
    }
    Ok(true)
}

// ------------------------------------------------------------------ at fire control and at the sensors

/// OperateFireControlConsole (:13069-13541) from where the bay is ready and its power isn't 0. The target is in range of the ship's origin; then they look along a line **from their own place** in the ship to it (:13512), on which **the ship itself is never asked**, so its hull blocks no bay. The same answer as `at_turret`'s.
pub fn at_fire_control(t: &mut Thinking<'_, '_>, p: &mut Person, bay: PartId) -> Result<bool, SohError> {
    let (now, in_air, asks) = (t.w.now, t.w.outside.in_atmosphere, t.w.ask);
    if orders(t, false).is_err() {
        return Ok(false);
    }
    let g = &mut *t.gunnery;
    let who = By::Crew(g.me, t.who);
    let me = g.me;
    let field = g.field(t.w.ship, asks, None, now);
    match bay_reaches(&field, me, bay, in_air, Some(&place(&p.body.at)))? {
        Ok(()) => {
            // Refused, they try again at the next thought (AuSDShipWeaponFire, :1575-1600). The game's crew first take a thought to choose the rounds; here they are chosen.
            let _ = bays::pull(g, t.w.ship, bay, who, now)?;
            Ok(true)
        }
        Err(Why::Blocked(_)) => {
            // They look round, but don't nap.
            stay_idle(t, p)?;
            Ok(true)
        }
        Err(_) => Ok(false),
    }
}

/// Whether one of the crew of `me` at `from`, a place of their ship's frame, would fire a bay at the target. `None`: nobody sits there, and only the range is asked.
fn bay_reaches(field: &Field<'_>, me: Who, bay: PartId, in_air: bool, from: Option<&Vec3>) -> Result<Result<(), Why>, SohError> {
    let (aim, ship) = match (target(field, me), field.crewed(me)) {
        (Ok(aim), Some((ship, _))) => (aim, ship),
        (Err(why), _) => return Ok(Err(why)),
        (_, None) => return Ok(Err(Why::NoWeapon)),
    };
    let lies = field.lies(me);
    let way = sub(&aim, &lies.place);
    let far2 = dot(&way, &way);
    let [all, most] = crew_range_ft(ship, bay, in_air);
    if far2 > squared(most) {
        return Ok(Err(if far2 > squared(all) { Why::OutOfRange } else { Why::PastSensors }));
    }
    if is_hidden(field, me, far2) {
        return Ok(Err(Why::Hidden));
    }
    let Some(from) = from else { return Ok(Ok(())) };
    Ok(match field.meets(&lies.place_out(from), &aim, Some(me))? {
        Some(_) => Ok(()),
        _ => Err(Why::Blocked(None)),
    })
}

/// OperateSensorConsole's end (:13598-13790): lock on to the target when it is within the sensors' range, by its origin (vehicles/davessel.cpp:14526-14529), and no person has locked on. Told to hold fire, they take the lock off. A cloak hides it from them (:14534 there), but not once they are to attack it (:13696-13716).
pub fn at_sensors(t: &mut Thinking<'_, '_>) -> Result<(), SohError> {
    let ship = &mut *t.w.ship;
    let range = ship.works.sensor_range();
    if !ship.sensors_work() || range <= 0.0 || ship.works.locked_by_person {
        return Ok(());
    }
    if order_in_force(t.gunnery) == FireOrder::Hold || (t.gunnery.against_a_crew() && ship.works.posture == Posture::HoldFire) {
        ship.unlock();
        return Ok(());
    }
    if let Some(foe) = t.gunnery.target() {
        let way = sub(&foe.lies().place, &ship.works.motion.place);
        let far2 = dot(&way, &way);
        if far2 <= f64::from(range * range) && (ship.works.mission.stands() == Some(ShipOrder::Attack) || !hidden(foe, far2, range)) {
            ship.lock_on(false);
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ for the page

/// The ships and guns as they stand, for the questions below.
pub struct Look<'a> {
    /// The ship whose guns and people these are, and itself as it works.
    pub me: Who,
    pub copy: &'a Arc<Design>,
    pub loads: &'a Loads,
    pub order: FireOrder,
    pub stunned: bool,
    pub in_air: bool,
    /// An officer or the user is aboard, without whom no crew fires (`may_fire`).
    pub commanded: bool,
    pub places: &'a Places,
    pub people: &'a [Person],
}

/// One gun of the user's ship against the target.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Bears {
    pub gun: PartId,
    /// Who sits at it; None: nobody.
    pub manned: Option<By>,
    /// What keeps its shots from the target, whoever sits there and wherever it points now; None: it bears. **It is asked as if somebody were there,** so that a gun nobody mans says what it could do. The order to hold fire isn't a gun's.
    pub why: Option<Why>,
}

impl Look<'_> {
    /// By their place in `Crew::people`, and where they are.
    fn crew_at(&self, station: PartId) -> Option<(usize, &Person)> {
        self.people.iter().enumerate().find(|(_, p)| p.wants.seat == Some(station))
    }

    /// What stops a turret before anybody aims it.
    fn turret_stops(&self, ship: &Ship, turret: PartId, gun: Option<&Gun<'_>>, now: Ms) -> Option<Why> {
        let Some(gun) = gun else { return Some(Why::Dead) };
        let round = round_in(self.loads, turret);
        let empty = |(_, sort, barrel): &(_, Sort, super::arms::Barrel)| *sort == Sort::Beam && barrel.left == 0 && ship.power.capacitor <= 1.0;
        if !gun.works {
            Some(Why::Dead)
        } else if !gun.readable {
            Some(Why::CantTell)
        } else if round.is_none() {
            Some(Why::NoRounds)
        } else if !ship.power.on() || round.as_ref().is_some_and(empty) {
            Some(Why::NoCharge)
        } else if self.stunned {
            Some(Why::Stunned)
        } else {
            cloak_stops(ship, now).then_some(Why::Cloaked)
        }
    }

    /// What stops a bay; `crew`: for one of them.
    fn bay_stops(&self, ship: &Ship, bay: PartId, crew: bool, now: Ms) -> Option<Why> {
        let Some(s) = bays::system_of(ship, bay) else { return Some(Why::NoWeapon) };
        let Some(count) = bays::salvo(ship, bay) else { return Some(Why::NoWeapon) };
        if s.takes == 0 {
            Some(Why::Dead)
        } else if crew && s.module == cid::WEAPON_DEPLOYMENT_BAY_MODULE {
            Some(Why::Bombs)
        } else if !self.loads.rounds.contains_key(&bay) {
            Some(Why::NoRounds)
        } else if !ship.power.on() || (s.module == cid::ENERGY_WEAPON_BAY_MODULE && count as f32 >= ship.power.capacitor) {
            Some(Why::NoCharge)
        } else if !ship.sensors_work() {
            // The user chooses the target on the scope, which shows nothing without them (panels/fire.rs `follow`).
            Some(Why::SensorsOff)
        } else if self.stunned {
            Some(Why::Stunned)
        } else {
            cloak_stops(ship, now).then_some(Why::Cloaked)
        }
    }

    fn ship<'f>(&self, field: &'f Field<'_>) -> Result<&'f Ship, SohError> {
        field.crewed(self.me).map(|x| x.0).ok_or_else(|| SohError::new("Nobody works that ship."))
    }

    /// The gun turned to the target by a crew gunner: whether that can be, and what is in the way then. The pose is `aim_at`'s, by the muzzle's own line, which theirs comes to within its offset from the pivot.
    fn turned_to(&self, field: &Field<'_>, gun: &Gun<'_>, aim: &Vec3) -> Result<Result<Muzzle, Why>, SohError> {
        let best = aim_at(gun.body, &field.lies(self.me).place_in(aim));
        if !best.in_tilt {
            // It doesn't tilt that far: with a barrel drawn level the same as behind the base's plane.
            return Ok(Err(Why::BehindBase));
        }
        Ok(Ok(muzzle_at(gun.body, &best.pose)))
    }

    /// Why one of the crew at a turret doesn't fire.
    fn turret_held(&self, field: &Field<'_>, turret: PartId, p: &Person) -> Result<Option<Why>, SohError> {
        let gun = Gun::of(self.copy, self.ship(field)?, turret)?;
        if let Some(why) = self.turret_stops(self.ship(field)?, turret, gun.as_ref(), field.now).or(self.holds(field, true)) {
            return Ok(Some(why));
        }
        let Some(gun) = gun else { return Ok(None) };
        let pose = gunners::pose_of(&p.body);
        let muzzle = muzzle_at(gun.body, &pose);
        let aim = match in_reach(field, self.me, &gun, &muzzle.at, Some(gun.crew_range_ft(self.in_air)), false) {
            Ok(aim) => aim,
            Err(why) => return Ok(Some(why)),
        };
        let (turn, tilt) = turn_toward(gun.body, pose.turn, &field.lies(self.me).place_in(&aim));
        let turns = p.feet.turn != 0.0 || f64::from(turn.abs()) > NEAR_ENOUGH || (pose.tilt - tilt).abs() > NEAR_ENOUGH;
        // While it turns, what will be in the way at its end is the better answer.
        let end = if turns { self.turned_to(field, &gun, &aim)? } else { Ok(muzzle) };
        Ok(match end {
            Err(why) => Some(why),
            Ok(m) => match sees(field, self.me, &m, &aim, &[])? {
                Err(part) => Some(Why::Blocked(part)),
                Ok(()) => turns.then_some(Why::Turning),
            },
        })
    }

    /// `may_fire` for all of them.
    fn holds(&self, field: &Field<'_>, turret: bool) -> Option<Why> {
        let holds = self.order == FireOrder::Hold;
        let Some(Party::Crewed(c)) = field.party(self.me).filter(|_| matches!(field.party(self.me.other()), Some(Party::Crewed(_)))) else { return holds.then_some(Why::HoldFire) };
        let works = &c.ship.works;
        let commanded = self.commanded || (turret && works.of.station);
        allowed(holds, works.posture, works.mission.stands(), commanded, c.can.as_ref().is_some_and(|c| c.was_harmed(field.now))).err()
    }

    fn bay_held(&self, field: &Field<'_>, bay: PartId, p: &Person) -> Result<Option<Why>, SohError> {
        if let Some(why) = self.bay_stops(self.ship(field)?, bay, true, field.now).or(self.holds(field, false)) {
            return Ok(Some(why));
        }
        let ship = self.ship(field)?;
        let only = ship.works.systems.iter().filter(|s| s.id.system == sys::WEAPON).count() == 1;
        if only && duty::user_at(ship, self.places, Work::FireControl) {
            return Ok(Some(Why::UserHasIt));
        }
        Ok(bay_reaches(field, self.me, bay, self.in_air, Some(&place(&p.body.at)))?.err())
    }

    /// `Bears::why` of a turret. By the user's hands it goes otherwise than by the crew's: they fire to any side, what flies has no range, and it passes through their own ship.
    fn turret_bears(&self, field: &Field<'_>, turret: PartId, by_user: bool) -> Result<Option<Why>, SohError> {
        let gun = Gun::of(self.copy, self.ship(field)?, turret)?;
        if let Some(why) = self.turret_stops(self.ship(field)?, turret, gun.as_ref(), field.now) {
            return Ok(Some(why));
        }
        let Some((gun, (_, sort, _))) = gun.zip(round_in(self.loads, turret)) else { return Ok(None) };
        let aim = match target(field, self.me) {
            Ok(aim) => aim,
            Err(why) => return Ok(Some(why)),
        };
        let muzzle = match self.turned_to(field, &gun, &aim)? {
            Ok(m) => m,
            Err(why) => return Ok(Some(why)),
        };
        let lens = lens_range_ft(self.loads.quality);
        // What a beam reaches, and not what the crew fire at.
        let range = if sort == Sort::Beam { Some(lens.min(if by_user { f64::INFINITY } else { gun.crew_range_ft(self.in_air) })) } else { Some(gun.crew_range_ft(self.in_air)).filter(|_| !by_user) };
        // A beam is stopped by the hull, which is nearer than the aim point: a beam that ends between the two still hits. So for one the range is asked of what it meets.
        let asked = if sort == Sort::Beam { None } else { range };
        if let Err(why) = in_reach(field, self.me, &gun, &muzzle.at, asked, by_user) {
            return Ok(Some(why));
        }
        if !by_user {
            if let Err(part) = sees(field, self.me, &muzzle, &aim, &[])? {
                return Ok(Some(Why::Blocked(part)));
            }
        }
        if let (Sort::Beam, Some(range)) = (sort, range) {
            let Beam { ship: met, .. } = beam_meets(field, self.me, &muzzle, range, &[])?;
            return Ok(match met {
                Some((who, _)) if who != self.me => None,
                Some((_, m)) => Some(Why::Blocked(if let super::meet::On::Part(part) = m.on { Some(part) } else { None })),
                None => Some(Why::OutOfRange),
            });
        }
        Ok(None)
    }

    /// The same of a bay. No hull of its own ship is ever in its way. A beam's range is asked again when the shot leaves, from the bay to what it meets.
    fn bay_bears(&self, field: &Field<'_>, bay: PartId, manned: Option<By>) -> Result<Option<Why>, SohError> {
        let by_user = manned == Some(By::User);
        if let Some(why) = self.bay_stops(self.ship(field)?, bay, !by_user, field.now) {
            return Ok(Some(why));
        }
        if !by_user {
            let from = self.crew_at(bay).map(|(_, p)| place(&p.body.at)).or(self.places.station(bay).map(|s| place(&s.at)));
            return Ok(bay_reaches(field, self.me, bay, self.in_air, from.as_ref())?.err());
        }
        let aim = match target(field, self.me) {
            Ok(aim) => aim,
            Err(why) => return Ok(Some(why)),
        };
        if bays::system_of(self.ship(field)?, bay).is_none_or(|s| s.module != cid::ENERGY_WEAPON_BAY_MODULE) {
            return Ok(None);
        }
        let from = field.lies(self.me).place_out(&emit_loc(self.copy, bay)?);
        let end = field.meets(&from, &aim, Some(self.me))?.map_or(aim, |x| x.2);
        Ok((distance(&from, &end) > bays::range_ft(self.ship(field)?, bay)).then_some(Why::OutOfRange))
    }

    /// Why those at a gun don't fire now, by their place in `Crew::people`; nobody who fires or waits for the next shot.
    pub fn held(&self, field: &Field<'_>) -> Result<Vec<(usize, Why)>, SohError> {
        let mut out = vec![];
        for (who, p) in self.people.iter().enumerate() {
            let Some(s) = p.wants.seat.and_then(|id| self.places.station(id)) else { continue };
            let why = match s.work {
                Work::Turret => self.turret_held(field, s.part, p)?,
                Work::FireControl => self.bay_held(field, s.part, p)?,
                _ => None,
            };
            out.extend(why.map(|w| (who, w)));
        }
        Ok(out)
    }

    /// Every turret and bay, in the order of the ship's systems.
    pub fn bears(&self, field: &Field<'_>) -> Result<Vec<Bears>, SohError> {
        let ship = self.ship(field)?;
        let guns: Vec<_> = ship.works.systems.iter().map(|s| s.id).filter(|id| matches!(id.system, sys::WEAPON | sys::TURRET)).collect();
        guns.into_iter()
            .map(|id| {
                let gun = id.which;
                let manned = if ship.user_at == Some(gun) { Some(By::User) } else { self.crew_at(gun).map(|(who, _)| By::Crew(self.me, who)) };
                let why = if id.system == sys::TURRET { self.turret_bears(field, gun, manned == Some(By::User))? } else { self.bay_bears(field, gun, manned)? };
                Ok(Bears { gun, manned, why })
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "crew_fire_recorded.rs"]
mod recorded;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview::fight::thrown;

    /// As drawn it points forward: on top of the hull, or hung below it.
    fn turret(base_axis: Vec3) -> TurretBody {
        TurretBody {
            base_axis,
            base_pivot: [0.0; 3],
            base_pivot_max: 0.0,
            base_pivot_min: 0.0,
            gun_axis: cross(&[0.0, 1.0, 0.0], &base_axis),
            gun_emit_loc: [0.0, 10.0, 0.0],
            gun_emit_vec: [0.0, 1.0, 0.0],
            gunner_location: [0.0; 3],
            gunner_position: 0,
            gun_pivot: [0.0; 3],
            gun_pivot_max: 0.0,
            gun_pivot_min: 0.0,
            module: None,
            gunner_facing: None,
            gun_sight_loc: None,
        }
    }

    /// Turned until there is no more to turn; how many thoughts it took.
    fn settled(t: &TurretBody, to: &Vec3) -> (Pose, usize) {
        let mut pose = Pose { turn: 0.0, tilt: 0.0 };
        for n in 0..20 {
            let (turn, tilt) = turn_toward(t, pose.turn, to);
            if f64::from(turn).abs() < 1e-5 && (tilt - pose.tilt).abs() < 1e-5 {
                return (pose, n);
            }
            pose = Pose { turn: pose.turn + f64::from(turn), tilt };
        }
        panic!("it never settles on {to:?}: {pose:?}");
    }

    #[test]
    fn a_gunner_turns_until_the_gun_points_at_the_target() {
        for (axis, to) in [([0.0, 0.0, 1.0], [-3000.0, 100.0, 500.0]), ([0.0, 0.0, 1.0], [2000.0, 2000.0, 50.0]), ([0.0, 0.0, -1.0], [2000.0, 1000.0, -700.0])] {
            let t = turret(axis);
            let (pose, _) = settled(&t, &to);
            let m = muzzle_at(&t, &pose);
            assert!(dot(&m.dir, &unit_div_or_x(&to)) > 0.999_999, "{to:?}: {pose:?} {:?}", m.dir);
        }
    }

    #[test]
    fn an_order_goes_before_the_posture_and_those_who_fire_back_wait_for_harm() {
        let ask = |posture, order, commanded, harmed| allowed(false, posture, order, commanded, harmed);
        let attack = Some(ShipOrder::Attack);
        assert_eq!(ask(Posture::DefendSelf, None, true, false), Err(Why::Unhurt));
        assert_eq!(ask(Posture::DefendSelf, None, true, true), Ok(FireOrder::AtWill));
        assert_eq!(ask(Posture::DefendSelf, attack, true, false), Ok(FireOrder::Attack));
        assert_eq!(ask(Posture::Berserk, Some(ShipOrder::Stay), true, false), Ok(FireOrder::AtWill));
        assert_eq!(ask(Posture::HoldFire, attack, true, true), Err(Why::HoldFire));
        assert_eq!(ask(Posture::Offensive, attack, false, true), Err(Why::NoOfficer));
    }

    #[test]
    fn of_what_flies_in_the_nearest_on_the_turrets_side_is_taken_and_never_their_own() {
        let t = turret([0.0, 0.0, 1.0]);
        let gun = Gun { id: PartId(1), body: &t, module: cid::ENERGY_WEAPON_TURRET_MODULE, quality: 87, works: true, readable: true };
        let flying = [(Who::Own, 100.0), (Who::Foe, 900.0), (Who::Foe, 600.0), (Who::Foe, -50.0)].map(|(who, up)| thrown::tests::flying(who, 1, [0.0, 300.0, 1_000.0 + up]));
        let ask = |range| incoming(&flying, Who::Own, &Lies::at([0.0, 0.0, 1_000.0]), &gun, &[0.0; 3], range);
        assert_eq!(ask(5_000.0), Some((Aimed::Flying { which: 2, shot: 1 }, [0.0, 300.0, 1_600.0])));
        assert_eq!(ask(500.0), None);
    }

    #[test]
    fn straight_ahead_there_is_nothing_to_turn() {
        let (turn, tilt) = turn_toward(&turret([0.0, 0.0, 1.0]), 0.0, &[0.0, 1000.0, 0.0]);
        assert!(turn.abs() < 1e-6 && tilt.abs() < 1e-6, "{turn} {tilt}");
    }
}
