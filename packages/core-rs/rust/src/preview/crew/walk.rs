// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! How they get there (OpenShoresMain@063e763 src/lib/atom/entities/actors/dasentient.cpp:3740-4395, a line number alone is that file's).
//!
//! `go` is a thought: it picks the pose, the turn and the distance they may still go, and `crew::tick` moves them by these until the next. **What goes into the log here** is what stops
//! one on the way: Stuck, NoWay, LiftWaits, LiftFailed, DoorShut, LeftShip. TooLong, StationTaken and NoStation are the orders' (mind.rs).
//!
//! **Crew who run do tire, and it changes nothing.** Their stamina falls by 4 a second, and by 1 more in a suit, as every creature's does (dacreature.cpp:1377-1420, `player::second`). But
//! only the player's keys ask for it before a run (daperson.cpp:18418-18447), and neither a crewman's thought (:4257-4268) nor MovementSpeed (dacreature.cpp:10653-10675) does.

use super::mind::Order;
use super::{Goal, Person, Role, Thinking, Trouble};
use crate::companion::Text;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::format::units::FEET_PER_METER;
use crate::geometry::rasterise::fuzzy_eq;
use crate::preview::around::refresh;
use crate::preview::asks::{arc_tangent, Hit, Where};
use crate::preview::body::{Body, In, Pose};
use crate::preview::camera::{eye, turned_z};
use crate::preview::crew::route::Found;
use crate::preview::doors::Aboard;
use crate::preview::given::Ms;
use crate::preview::ladders::{grab_at, Grabbed};
use crate::preview::lifts::{call_lift, Called, LIFTS_WAIT_MS};
use crate::preview::motion::{set_going, World};
use crate::preview::player::{put, set_pose, tilt_head};
use crate::preview::ship::Ship;
use crate::preview::states::ShipStates;
use crate::preview::turning::{out_of, place, place_into};
use crate::vec3::{add_scaled, distance, distance2_to_segment, length, same_point, sub, Vec3};
use std::collections::VecDeque;
use std::f32::consts::PI;

/// RUN_FAR_ENOUGH (:47): nearer to the next joint than this they walk.
const RUN_FT: f32 = 15.0;
/// DEG2RADf, as the game rounds it.
const DEG: f32 = PI / 180.0;
/// With more than this to turn they stand and turn first (:4378).
const TURN_STANDING: f32 = 10.0 * DEG;
/// So much is a turn that is waited for (:3815).
const TURN_FIRST: f32 = PI * 3.0 / 8.0;
/// TurretTurnRate (dasentient.h:3249).
const TURRET_RAD_S: f32 = PI * 2.0;
/// Turned or not, they go on after this (:3866, :3932).
const TURN_WAIT_MS: Ms = 2_000;
/// How long they go straight ahead to get away (:3924).
const AHEAD_MS: Ms = 1_000;
/// m_AIRecentPath's length, and how little of it is no progress: less than a foot from two thoughts before (:3768-3790).
const RECENT: usize = 30;
const NO_PROGRESS_FT: f64 = 1.0;
/// Further than this from where they were stuck they are past it. Ours, for the log alone: after a new route the first joint is often right beside them.
const PAST_IT_FT: f64 = 6.0;
/// Longer than any time between two thoughts.
const GOES_ON_MS: Ms = 5_000;
const AHEAD: Vec3 = [0.0, 1.0, 0.0];
const UP: Vec3 = [0.0, 0.0, 1.0];

/// AuScRouteLoc: a joint has the door, the ladder or the lift of the leg that begins there.
#[derive(Clone, PartialEq, Debug)]
pub struct Joint {
    pub at: Vec3,
    pub door: Option<PartId>,
    pub ladder: bool,
    pub lift: Option<(PartId, Text)>,
}

impl Joint {
    /// A place to walk to, with nothing beginning there.
    pub fn at(at: Vec3) -> Joint {
        Joint { at, door: None, ladder: false, lift: None }
    }

    /// HasArrived (OpenShoresMain@063e763 src/lib/data/designs/auscroute.cpp:21-51): in the lift, and it is at the stop; on or before a ladder within a foot; else within two feet of
    /// the line from the feet to a meter over the middle.
    fn reached(&self, b: &Body, s: &ShipStates) -> bool {
        if let Some((lift, stop)) = &self.lift {
            return b.room() == Some(*lift) && s.lifts.get(lift) == Some(stop);
        }
        let at = place(&b.at);
        if self.ladder || b.pose.is_ladder() {
            let v = sub(&self.at, &at);
            return v[0] * v[0] + v[1] * v[1] + v[2] * v[2] < 1.0;
        }
        let up = out_of(&b.at, &UP);
        let feet = add_scaled(&at, &up, -f64::from(b.middle_over_feet()));
        distance2_to_segment(&self.at, &feet, &add_scaled(&at, &up, FEET_PER_METER)) < 4.0
    }
}

/// m_AIStrategy, 0 to 4; the game never sets 5 and 6.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Strategy {
    #[default]
    Route,
    /// Stuck: turn a random way, wait for the turn, then a second straight ahead.
    AnyWay,
    TurningAway,
    Ahead,
    /// Over 67.5 degrees to turn: stand until it is done.
    TurningFirst,
}

#[derive(Clone, Default, Debug)]
pub struct Feet {
    /// The next one first.
    pub route: VecDeque<Joint>,
    /// m_TurnZ: what is left to turn, radians, left is positive.
    pub turn: f32,
    /// m_MoveDistLimit, ft.
    pub limit: Option<f32>,
    pub strategy: Strategy,
    /// m_AIStrategyTime.
    pub since: Ms,
    /// m_AIRecentPath: the last 30 places, one a thought.
    pub recent: VecDeque<Vec3>,
    /// What the last blocked move met, for `Trouble::Stuck`.
    pub met: Option<PartId>,
    /// The lift they wait for, in it or at its door.
    pub waits: Option<PartId>,
}

impl Feet {
    /// ResetStrategy(true) (dasentient.h:3152): no route, no memory of the way. The turn and the distance they may go stay.
    pub fn forget(&mut self, now: Ms) {
        *self = Feet { turn: self.turn, limit: self.limit, since: now, ..Feet::default() };
    }

    /// UpdateRoute (AuScRoute::Update, OpenShoresMain@063e763 src/lib/data/designs/auscroute.cpp:85-125): whether the first joint is reached, and then it is gone. A closed door is not
    /// passed over, nor a ladder before one is on it, or nobody would open the one or climb the other.
    fn comes_on(&mut self, b: &Body, s: &ShipStates) -> bool {
        let Some(j) = self.route.front() else { return false };
        if j.door.and_then(|id| s.doors.get(&id)).is_some_and(|d| d.is_closed()) || (j.ladder && !b.pose.is_ladder()) || !j.reached(b, s) {
            return false;
        }
        self.route.pop_front();
        true
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Went {
    Going,
    There,
    NoWay,
}

/// MoveToOrderLoc aboard, one thought of it (:2881-3990). `There`: within `close_ft` in plan and in the same room, by the eye's place and not the middle's, as every order looks at its
/// target. `NoWay` is in the log already.
pub fn go(t: &mut Thinking<'_, '_>, p: &mut Person, to: &Vec3, close_ft: f64) -> Result<Went, SohError> {
    let now = t.w.now;
    if p.body.parent == In::World {
        // On the ground beside the ship the game walks them to its nearest entrance, where a hull door that is shut stops them for good: it is asked for by the number of its path
        // (auscparts.cpp:8242). Here they are put back, and the log has it.
        p.meets(Trouble::LeftShip, now);
        t.places.stand_at_berth(p, now);
        p.feet.forget(now);
        p.jumped = true;
        return Ok(Went::Going);
    }
    refresh(t.w.ask, t.w.ship, t.w.outside, &mut p.body)?;
    p.feet.limit = None;
    if p.feet.strategy != Strategy::Route {
        p.feet.waits = None;
    }
    let turned = p.feet.turn == 0.0 || now.saturating_sub(p.feet.since) > TURN_WAIT_MS;

    match p.feet.strategy {
        Strategy::Route => return on_the_way(t, p, to, close_ft),
        Strategy::AnyWay => {
            p.feet.turn = t.dice.roll(1, 361, -181) as f32 * DEG;
            tilt_head(&mut p.body, 0.0, now);
            take_pose(&mut p.body, Pose::Stand, now);
            (p.feet.strategy, p.feet.since) = (Strategy::TurningAway, now);
        }
        Strategy::TurningAway if turned => {
            let pose = if t.dice.roll(1, 3, 0) == 1 { Pose::StandRun } else { Pose::StandWalk };
            head_for(p, &AHEAD, 0.0, pose, now);
            (p.feet.strategy, p.feet.since) = (Strategy::Ahead, now);
        }
        Strategy::Ahead if now.saturating_sub(p.feet.since) > AHEAD_MS => {
            // ResetStrategy(false).
            p.feet.recent.clear();
            (p.feet.strategy, p.feet.since) = (Strategy::Route, now);
        }
        // `since` stays: it is the time of the last joint, so a run that was longer than two seconds waits for one thought alone.
        Strategy::TurningFirst if turned => p.feet.strategy = Strategy::Route,
        _ => {}
    }
    Ok(Went::Going)
}

/// The first strategy, 0 (:2914-2965), and what decides on another (:3757-3841).
fn on_the_way(t: &mut Thinking<'_, '_>, p: &mut Person, to: &Vec3, close_ft: f64) -> Result<Went, SohError> {
    let now = t.w.now;
    let room = match t.w.ask.room_at(&t.w.ship.states, to)? {
        Where::Room { id, .. } => Some(id),
        _ => None,
    };
    let v = sub(&place_into(&p.body.at, to), &eye(&p.body));
    if room == p.body.room() && (v[0] * v[0] + v[1] * v[1]).sqrt() < close_ft {
        head_for(p, &v, 0.0, Pose::Stand, now);
        p.feet.route.clear();
        p.feet.waits = None;
        return Ok(Went::There);
    }

    if p.feet.route.is_empty() {
        match t.ways.route(&t.w.ship.states, &place(&p.body.at), to, p.role != Role::Passenger)? {
            Found::Later => {
                // Not a thought of the game's: nothing else of it is done, and they don't run on meanwhile.
                p.feet.limit = Some(0.0);
                p.wants.soon();
                return Ok(Went::Going);
            }
            Found::None { near } => {
                p.feet.waits = None;
                if let Some(to) = goal(p) {
                    p.meets(Trouble::NoWay { to, near }, now);
                }
                return Ok(Went::NoWay);
            }
            Found::Way(way) => {
                over(p, |x| matches!(x, Trouble::NoWay { .. }));
                p.feet.route = way.into();
                p.feet.since = now;
                // On a ladder that isn't theirs they would stay for good.
                if p.body.pose.is_ladder() && p.feet.route.front().is_some_and(|j| !j.ladder) {
                    stand(&mut p.body, now);
                }
            }
        }
    }
    follow(t.w, p)?;

    let at = place(&p.body.at);
    p.feet.recent.push_back(at);
    if p.feet.recent.len() > RECENT {
        p.feet.recent.pop_front();
    }
    let n = p.feet.recent.len();
    if p.body.blocked && n > 2 && distance(&at, &p.feet.recent[n - 3]) < NO_PROGRESS_FT {
        p.feet.route.clear();
        p.feet.waits = None;
        (p.feet.strategy, p.feet.since) = (Strategy::AnyWay, now);
        p.meets(Trouble::Stuck { on: p.feet.met, at }, now);
    } else if p.feet.turn.abs() > TURN_FIRST {
        p.feet.strategy = Strategy::TurningFirst;
        if !p.body.pose.is_ladder() {
            take_pose(&mut p.body, Pose::Stand, now);
        }
    }
    Ok(Went::Going)
}

/// MoveInsideCapsule (:4069-4353): to the next joint, and what is to be done there. `around` is fresh and the route isn't empty.
fn follow(w: &mut World<'_>, p: &mut Person) -> Result<(), SohError> {
    let now = w.now;
    p.feet.waits = None;
    let Some(first) = p.feet.route.front() else { return Ok(()) };
    let stop_here = p.body.room().and_then(|id| w.ship.states.lifts.get(&id).cloned());

    let mut for_ladder = first.ladder;
    if for_ladder && p.body.pose.is_ladder() && w.ask.ladder_to(&w.ship.states, &place(&p.body.at), &first.at, false)?.is_none() {
        // One ladder's end and the next one's beginning: off the first, to take hold of the second.
        for_ladder = false;
        stand(&mut p.body, now);
    }
    if p.feet.comes_on(&p.body, &w.ship.states) {
        p.feet.since = now;
        got_on(p);
        if p.feet.route.is_empty() {
            p.wants.soon();
            return Ok(());
        }
        if p.body.pose.is_ladder() && !for_ladder {
            p.wants.soon();
            stand(&mut p.body, now);
            return Ok(());
        }
    }
    let Some(j) = p.feet.route.front().cloned() else { return Ok(()) };

    let v = place_into(&p.body.at, &j.at);
    let far = length(&v);
    let mut pose;
    let mut tilt = 0.0;
    if p.body.pose.is_ladder() && far > 0.5 && (!p.body.touching_ground() || v[2] > 0.0) {
        pose = Pose::LadderClimb;
        p.feet.turn = 0.0;
        // They look where the ladder goes, and climb where they look (forces.rs).
        tilt = incline(&v);
        p.feet.limit = Some((far as f32).min(FEET_PER_METER as f32));
        at_joint(w, p, &j, stop_here.as_ref(), &mut pose, &mut tilt)?;
    } else {
        let left = far as f32;
        p.feet.limit = Some(left);
        if left < RUN_FT {
            p.wants.soon();
            pose = Pose::StandWalk;
        } else {
            pose = Pose::StandRun;
        }
        if f64::from(left) < FEET_PER_METER {
            at_joint(w, p, &j, stop_here.as_ref(), &mut pose, &mut tilt)?;
        }
        if j.ladder && !p.body.pose.is_ladder() && grab_at(w, &mut p.body, &j.at)? == Grabbed::Held {
            pose = p.body.pose;
        }
    }
    head_for(p, &v, tilt, pose, now);
    Ok(())
}

/// Opens the door at a joint, and sends the lift on that they stand in (:4195-4245, :4276-4326). `stop_here` is where the lift was as the thought began.
fn at_joint(w: &mut World<'_>, p: &mut Person, j: &Joint, stop_here: Option<&Text>, pose: &mut Pose, tilt: &mut f32) -> Result<(), SohError> {
    let now = w.now;
    if let Some((id, d)) = j.door.and_then(|id| Some((id, w.ship.states.doors.get(&id)?))).filter(|x| !x.1.is_open()) {
        // CrewDoorLocked, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:4112-4118: a hull door is never locked from the inside.
        if p.role == Role::Passenger && d.is_locked() && !d.hull {
            *pose = Pose::Stand;
            *tilt = 0.0;
            p.feet.route.clear();
            p.meets(Trouble::DoorShut(id), now);
        } else {
            open_door(w, p, id)?;
        }
    }

    let Some((lift, stop)) = j.lift.as_ref().filter(|x| x.1 != Text::from("")) else { return Ok(()) };
    refresh(w.ask, w.ship, w.outside, &mut p.body)?;
    if p.body.room() != Some(*lift) {
        return Ok(());
    }
    *pose = Pose::Stand;
    *tilt = 0.0;
    if stop_here == Some(stop) {
        p.feet.route.pop_front();
        return Ok(());
    }
    match send_lift(w, p, *lift, stop)? {
        Called::Moved => {}
        Called::Waits | Called::DoorStuck | Called::DoorBlocked => waits_for(p, *lift, now),
        no @ (Called::There | Called::NoDoorAtStop | Called::Broken | Called::Opened) => {
            p.feet.forget(now);
            says(p, Trouble::LiftFailed(*lift, no), now);
        }
    }
    Ok(())
}

/// DaSc::OpenDoor (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:8448-8512). A lift's door calls the lift; within ten seconds of any lift's move, or with somebody in one of
/// its doors, it does nothing, and nobody keeps the call: they stand there and try again at the next thought.
///
/// **A lift that is at their stop already doesn't open for them.** OpenDoor shuts all of its doors, and MoveLift has nothing to do and leaves without opening one (:17272-17282). The button the
/// user presses goes by CallTurboLift, which opens it. So a lift whose door is shut where it stands, as on a ship just made, or one with a locked door, holds the crew up until somebody else
/// calls it away or opens it. As in the game, and said as DoorShut.
fn open_door(w: &mut World<'_>, p: &mut Person, id: PartId) -> Result<(), SohError> {
    let now = w.now;
    let Some(d) = w.ship.states.doors.get_mut(&id) else { return Ok(()) };
    let Some(lift) = d.lift else {
        d.open();
        d.opened = Some(now);
        let shut = !d.is_open();
        w.ship.states.changes += 1;
        if shut {
            says(p, Trouble::DoorShut(id), now);
        }
        return Ok(());
    };
    let stop = d.stop.clone();
    let ready = now.saturating_sub(w.ship.lifts_moved) >= LIFTS_WAIT_MS;
    let held = |ship: &mut Ship, all: &mut [Aboard]| Ok(ship.states.doors.values().any(|d| d.lift == Some(lift) && d.is_open() && d.is_held(all)));
    if !ready || w.with_everyone(&mut p.body, held)? {
        waits_for(p, lift, now);
        return Ok(());
    }
    let states = &mut w.ship.states;
    if states.lifts.get(&lift) == Some(&stop) {
        for d in states.doors.values_mut().filter(|d| d.lift == Some(lift) && d.is_open() && !d.is_jammed()) {
            d.close();
            states.changes += 1;
        }
        says(p, Trouble::DoorShut(id), now);
        return Ok(());
    }
    match send_lift(w, p, lift, &stop)? {
        Called::Moved | Called::Opened | Called::There => {}
        Called::Waits | Called::DoorStuck | Called::DoorBlocked => waits_for(p, lift, now),
        no @ (Called::NoDoorAtStop | Called::Broken) => says(p, Trouble::LiftFailed(lift, no), now),
    }
    Ok(())
}

/// CallTurboLift with everyone aboard. Those it takes along hear of it from `crew::put_back`, the one who calls here and now, as in the game.
fn send_lift(w: &mut World<'_>, p: &mut Person, lift: PartId, stop: &Text) -> Result<Called, SohError> {
    let (was, now) = (p.body.at, w.now);
    let came = w.with_everyone(&mut p.body, |ship, all| call_lift(ship, lift, stop, all, now))?;
    if p.body.at != was {
        p.jumped = true;
        carried(w, p)?;
    }
    Ok(came)
}

fn waits_for(p: &mut Person, lift: PartId, now: Ms) {
    p.feet.waits = Some(lift);
    says(p, Trouble::LiftWaits(lift), now);
}

/// What holds one up for many thoughts on end is one trouble that goes on, not a new one at each.
fn says(p: &mut Person, what: Trouble, now: Ms) {
    match p.log.iter_mut().find(|t| t.what == what && !t.over && now.saturating_sub(t.last) < GOES_ON_MS) {
        Some(t) => t.last = now,
        None => p.meets(what, now),
    }
}

/// MoveInDirection aboard (:4355-4395): turn that way, stand for it when it is more than 10 degrees, and take the pose. `v` is in the body's own frame.
fn head_for(p: &mut Person, v: &Vec3, tilt: f32, pose: Pose, now: Ms) {
    let mut pose = pose;
    let turn = if pose.is_ladder() {
        0.0
    } else {
        let a = (arc_tangent(v[0], v[1]) - f64::from(PI / 2.0)) as f32;
        if a < -PI { a + PI * 2.0 } else { a }
    };
    if turn != p.feet.turn {
        if turn.abs() > TURN_STANDING {
            pose = pose.stationary();
        }
        p.feet.turn = turn;
    }
    tilt_head(&mut p.body, tilt, now);
    take_pose(&mut p.body, pose, now);
}

/// PolarIncline, OpenShoresMain@063e763 src/lib/math/aupoint.h:577-581.
fn incline(v: &Vec3) -> f32 {
    arc_tangent((v[0] * v[0] + v[1] * v[1]).sqrt(), v[2]) as f32
}

/// DoPose (:23679-23691): a new pose that moves sets the body going. The surroundings stay as they were asked.
fn take_pose(b: &mut Body, pose: Pose, now: Ms) {
    if set_pose(b, pose, now) && pose.stationary() != pose {
        set_going(b, now);
    }
}

/// Stand (OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.h:1762-1766), which sets it going too: off a ladder they have to fall.
fn stand(b: &mut Body, now: Ms) {
    if set_pose(b, Pose::Stand, now) {
        set_going(b, now);
    }
}

/// Where the order of the moment leads.
fn goal(p: &Person) -> Option<Goal> {
    match p.wants.now()? {
        Order::GoTo { to, .. } => Some(to.clone()),
        Order::CloseDoor(id) => Some(Goal::Door(*id)),
        _ => None,
    }
}

fn over(p: &mut Person, which: impl Fn(&Trouble) -> bool) {
    p.log.iter_mut().filter(|t| which(&t.what)).for_each(|t| t.over = true);
}

/// A joint further: what kept them on the way is behind them. That they were too long, or found no station, isn't.
fn got_on(p: &mut Person) {
    let here = place(&p.body.at);
    over(p, |x| match x {
        Trouble::Stuck { at, .. } => distance(at, &here) > PAST_IT_FT,
        Trouble::LiftWaits(_) | Trouble::LiftFailed(..) | Trouble::DoorShut(_) | Trouble::LeftShip => true,
        Trouble::NoWay { .. } | Trouble::TooLong { .. } | Trouble::StationTaken(_) | Trouble::NoStation => false,
    });
}

/// AnimateTurn (:2421-2605), by TurnRate, a turret's by its own. The velocity turns with them. The limits of a wall turret there are the old plans' alone, and `places::Turns` is the
/// player's rule: the crew turn at every station.
pub fn turn(w: &mut World<'_>, p: &mut Person, ms: Ms) -> Result<(), SohError> {
    if p.feet.turn == 0.0 || p.body.pose.is_ladder() {
        return Ok(());
    }
    let rate = if matches!(p.body.pose, Pose::TurretSit | Pose::TurretStand) { TURRET_RAD_S } else { p.body.of.turn_rad_s };
    let most = rate * (ms as f32 / 1000.0);
    let by = if p.feet.turn > most {
        most
    } else if p.feet.turn < -most {
        -most
    } else {
        p.feet.turn
    };
    // What is left is none at the end, and not a rounding.
    p.feet.turn = if by == p.feet.turn { 0.0 } else { p.feet.turn - by };
    let at = turned_z(&p.body.at, f64::from(by));
    put(&mut p.body, at, w.now);
    Ok(())
}

/// MovementBlocked (:4397-4530): with a normal, so off a barrier alone, the route goes and they stand; any other wall only stops them (motion.rs did), and `met` is kept. A barrier underfoot is
/// a floor and isn't told to them (dasc.cpp:8352-8360).
///
/// One who runs into a barrier again and again never has the three thoughts in one place that count as stuck, since each touch makes them forget the last; so each touch is told as that.
pub fn blocked(p: &mut Person, by: &Hit, now: Ms) {
    p.feet.met = by.part;
    if same_point(&by.normal, &[0.0; 3]) || (p.body.around.gravity && fuzzy_eq(&by.normal, &out_of(&p.body.at, &UP))) {
        return;
    }
    if !p.feet.route.is_empty() {
        p.meets(Trouble::Stuck { on: by.part, at: place(&p.body.at) }, now);
    }
    p.feet.forget(now);
    p.feet.met = by.part;
    let still = p.body.pose.stationary();
    set_pose(&mut p.body, still, now);
}

/// MovedByTurboLift (:26123-26180): they stand, think soon, and drop the route unless its next joint is this stop. One who sat in the car stands up too.
pub fn carried(w: &mut World<'_>, p: &mut Person) -> Result<(), SohError> {
    let now = w.now;
    p.wants.soon();
    p.wants.seat = None;
    stand(&mut p.body, now);
    refresh(w.ask, w.ship, w.outside, &mut p.body)?;
    p.feet.recent.clear();
    if p.feet.comes_on(&p.body, &w.ship.states) {
        got_on(p);
    } else {
        p.feet.route.clear();
    }
    p.feet.waits = None;
    (p.feet.strategy, p.feet.since) = (Strategy::Route, now);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::parts::StateId;
    use crate::geometry::state::{DOOR_CLOSED, DOOR_OPEN};
    use crate::model::mat4::translation;
    use crate::preview::character::Character;
    use crate::preview::doors::Door;
    use crate::preview::figure::measures;
    use std::sync::Arc;

    fn body(at: Vec3) -> Body {
        Body::standing(Arc::new(measures(&Character::DEFAULT_HUMAN, true)), translation(&at), 0)
    }
    fn feet(j: Joint) -> Feet {
        Feet { route: [j].into(), ..Feet::default() }
    }

    #[test]
    fn a_joint_is_passed_over_near_the_line_of_the_body_and_not_at_a_closed_door() {
        let b = body([0.0; 3]);
        let mut s = ShipStates::default();
        let low = [1.9, 0.0, -f64::from(b.middle_over_feet())];
        assert!(feet(Joint::at(low)).comes_on(&b, &s));
        assert!(!feet(Joint::at([2.1, 0.0, 0.0])).comes_on(&b, &s));
        let id = PartId(7);
        for (state, passes) in [(DOOR_CLOSED, false), (DOOR_OPEN, true)] {
            s.doors.insert(id, door(state));
            assert_eq!(feet(Joint { door: Some(id), ..Joint::at(low) }).comes_on(&b, &s), passes, "{state:?}");
        }
    }

    #[test]
    fn a_ladder_is_passed_over_only_from_a_ladder_and_from_nearer() {
        let mut b = body([0.0; 3]);
        let s = ShipStates::default();
        let ladder = |x| feet(Joint { ladder: true, ..Joint::at([x, 0.0, 0.0]) });
        assert!(!ladder(0.5).comes_on(&b, &s));
        b.pose = Pose::Ladder;
        assert!(ladder(0.5).comes_on(&b, &s));
        assert!(!ladder(1.5).comes_on(&b, &s));
    }

    #[test]
    fn a_lift_is_reached_in_its_car_at_the_stop_and_nowhere_else() {
        let mut b = body([0.0; 3]);
        let mut s = ShipStates::default();
        let lift = PartId(3);
        let joint = || feet(Joint { lift: Some((lift, "High".into())), ..Joint::at([0.0; 3]) });
        s.lifts.insert(lift, "High".into());
        assert!(!joint().comes_on(&b, &s));
        b.around.place = Where::Room { id: lift, name: "Lift".into() };
        assert!(joint().comes_on(&b, &s));
        s.lifts.insert(lift, "Low".into());
        assert!(!joint().comes_on(&b, &s));
    }

    fn door(state: StateId) -> Door {
        Door { state, hull: false, doorway: [].into(), decor: false, manual: false, lift: None, stop: "".into(), switches: [[0.0; 3]; 2], opened: None }
    }
}
