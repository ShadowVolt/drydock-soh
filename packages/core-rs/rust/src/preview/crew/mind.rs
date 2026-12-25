// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Job 1: what they want. A stack of orders, the last the current one (m_AIOrders). A line number alone is of OpenShoresMain@063e763 src/lib/atom/entities/actors/dasentient.cpp, and one with
//! `danpc` of danpc.cpp beside it.
//!
//! What is done at a station is in preview/duty.rs, and only while `stations::OPEN`. Left out, as nothing in Preview brings it about yet: threats, wounds, talk.

use super::places::{closest_free, middle_standing, Station, Work};
use super::walk::{self, Went};
use super::{Goal, Person, Role, Thinking, Trouble};
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::geometry::rasterise::fuzzy_zero;
use crate::preview::around::refresh;
use crate::preview::asks::Where;
use crate::preview::body::{Body, In, Pose};
use crate::preview::doors::close_door;
use crate::preview::duty;
use crate::preview::fight::{self, crew_fire};
use crate::preview::given::{Ms, DEG2RAD};
use crate::preview::motion::{move_by, set_at_rest, set_going, Moved};
use crate::preview::orders;
use crate::preview::stations;
use crate::preview::turning::{place, place_into, rotation};
use crate::vec3::{distance, Vec3};

#[derive(Clone, PartialEq, Debug)]
pub enum Order {
    /// ORDER_BattleStation.
    Station,
    /// ORDER_GoToTarget, or `exactly` ORDER_GoToTargetExactly: given up after 240 s and 120 s.
    GoTo { to: Goal, at: Vec3, exactly: bool },
    CloseDoor(PartId),
    /// 30 s of sleep.
    Nap,
    /// ORDER_TakeCommand and ORDER_ReleaseCommand: done where they are, seated or not.
    TakeCon,
    ReleaseCon,
    Stay,
}

#[derive(Clone, Debug)]
pub struct Wants {
    /// Each with the time it began, or came to be the current one again.
    pub orders: Vec<(Order, Ms)>,
    pub think_at: Ms,
    /// Acuity: the game's id mod 8, here the place among the crew mod 8. 0 thinks quickest.
    pub acuity: u8,
    pub seat: Option<PartId>,
    /// Which side they get out of a seat on.
    pub left_handed: bool,
}

impl Wants {
    pub fn now(&self) -> Option<&Order> {
        self.orders.last().map(|x| &x.0)
    }
    /// NextOrder: what comes after the current one.
    pub fn next(&self) -> Option<&Order> {
        self.orders.iter().rev().nth(1).map(|x| &x.0)
    }
    /// AmendOrder's stack and clock: a rest from now, whatever `soon` said before (:10376-10378).
    pub fn first(&mut self, order: Order, now: Ms) {
        self.orders.push((order, now));
        self.think_at = Ms::MAX;
    }
    /// SetOrder's stack: all else goes, and Stay lies under it.
    pub fn set(&mut self, order: Order, now: Ms) {
        self.orders = vec![(Order::Stay, now)];
        if order != Order::Stay {
            self.orders.push((order, now));
        }
        self.think_at = Ms::MAX;
    }
    /// RequestOrder's stack: the current one goes, unless it is the only one, and the one before it begins anew. `next_order` is the whole of it.
    pub fn done(&mut self, now: Ms) {
        if self.orders.len() > 1 {
            self.orders.pop();
            if let Some(x) = self.orders.last_mut() {
                x.1 = now;
            }
        }
    }
    /// ThinkSoon: at the next tick.
    pub fn soon(&mut self) {
        self.think_at = 0;
    }
    /// The station they are on their way to (ListDestinationConsoles).
    pub fn bound_for(&self) -> Option<PartId> {
        match self.now() {
            Some(Order::GoTo { to: Goal::Station(id), .. }) => Some(*id),
            _ => None,
        }
    }
}

/// One is there within this many feet: of a room (MOVE_CLOSE), of a place (MOVE_EXACT), of a station (MOVE_STATION), :42-45.
const CLOSE_FT: f64 = 7.0;
const EXACT_FT: f64 = 1.5;
const STATION_FT: f64 = 2.5;
/// Nearer than this in the station's own plan one sits down at once (danpc:3587).
const SITS_WITHIN_FT: f64 = 4.0;
/// Going somewhere is given up after this many whole seconds, and going exactly after these (:11725, :11800).
const GIVES_UP_S: Ms = 240;
const GIVES_UP_EXACTLY_S: Ms = 120;
/// DoSleep, :11997.
const NAP_S: Ms = 30;
/// Naps where there is no way, so that nobody asks for one all the time (:11705-11776).
const NAPS_NO_WAY: u32 = 4;
/// In their first seconds they go straight to their place while no person is aboard (DaVessel::OkToTeleportToStation, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:3513).
const NEW_S: Ms = 15;
/// StayIdle lets the head go no further than this (:2814-2817).
const HEAD_DEG: f32 = 40.0;

/// DoAI for the current order (:2312, danpc:3275-3780). It walks by `walk::go`, which tells of a way it doesn't find (`Trouble::NoWay`).
pub fn think(t: &mut Thinking<'_, '_>, p: &mut Person) -> Result<(), SohError> {
    refresh(t.w.ask, t.w.ship, t.w.outside, &mut p.body)?;
    if stations::OPEN {
        orders::keep_up(t.w.ship, t.w.outside);
    }
    let now = t.w.now;
    let Some((order, began)) = p.wants.orders.last().cloned() else { return Ok(()) };
    let seconds = now.saturating_sub(began) / 1000;
    match order {
        Order::Station => station(t, p),
        // DoSleep, :11997.
        Order::Nap if seconds >= NAP_S => next_order(t, p),
        Order::Nap => stay_idle(t, p),
        // DoTakeCommand and DoReleaseCommand, :17384-17416. An officer alone has it: of the others the game says that they take it, and nothing comes of it.
        Order::TakeCon | Order::ReleaseCon => {
            let con = &mut t.w.ship.works.mission.con;
            if order == Order::TakeCon && p.role == Role::Officer {
                *con = Some(t.who);
            } else if *con == Some(t.who) {
                *con = None;
            }
            next_order(t, p)
        }
        // Of these none is done from a seat: the thought goes into getting up.
        _ if p.body.pose.is_locked() => leave_station(t, p),
        // DoStayHere, :11963.
        Order::Stay => {
            nap(t, p);
            stay_idle(t, p)
        }
        Order::GoTo { to, at, exactly } => go_to(t, p, to, &at, exactly, seconds),
        Order::CloseDoor(_) => {
            close_nearest_door(t, p)?;
            next_order(t, p)
        }
    }
}

/// AmendOrder, :10358: this first, and then what they were at.
fn amend(p: &mut Person, order: Order, now: Ms) {
    p.wants.first(order, now);
    p.feet.forget(now);
}

/// RequestOrder, :10458: back to what they were at before. It doesn't stop their feet but for Stay; `Feet::limit` does.
fn next_order(t: &mut Thinking<'_, '_>, p: &mut Person) -> Result<(), SohError> {
    p.wants.done(t.w.now);
    if matches!(p.wants.now(), Some(Order::Stay)) {
        stay_idle(t, p)?;
    }
    p.feet.route.clear();
    p.feet.waits = None;
    Ok(())
}

/// TakeANap, :17068: the throw is for what they dream of, of 14 things.
pub(in crate::preview) fn nap(t: &mut Thinking<'_, '_>, p: &mut Person) {
    t.dice.roll(1, 14, -1);
    amend(p, Order::Nap, t.w.now);
}

/// Passengers' part of DaNpc::StayIdle (danpc:10072-10090): one thought in 200, and every one in a sick bay, has them go elsewhere. Whether it did.
fn wanders(t: &mut Thinking<'_, '_>, p: &mut Person) -> Result<bool, SohError> {
    if p.role != Role::Passenger || p.body.parent != In::Ship {
        return Ok(false);
    }
    let sick_bay = p.body.room().is_some_and(|id| t.places.is_sick_bay(id));
    if !sick_bay && t.dice.roll(1, 200, 0) != 1 {
        return Ok(false);
    }
    // GoToWork, danpc:4640-4652.
    if let Some((room, at)) = t.places.room_at_random(t.dice)? {
        amend(p, Order::GoTo { to: Goal::Room(room), at, exactly: false }, t.w.now);
    }
    Ok(true)
}

/// StayIdle, :2726: they stop, look a little up or down and, once in three, turn somewhere.
pub(in crate::preview) fn stay_idle(t: &mut Thinking<'_, '_>, p: &mut Person) -> Result<(), SohError> {
    if wanders(t, p)? {
        return Ok(());
    }
    let now = t.w.now;
    p.feet.forget(now);

    let deg = DEG2RAD as f32;
    let by = t.dice.roll(1, 11, -6) as f32 * deg;
    if by != 0.0 {
        let to = p.body.head + by;
        tilt_head(&mut p.body, if to.abs() > HEAD_DEG * deg { 0.0 } else { to }, now);
    }
    if p.body.pose.is_ladder() {
        p.feet.turn = 0.0;
    } else if t.dice.roll(1, 3, 0) == 1 {
        let at_helm = p.wants.seat.and_then(|id| t.places.station(id)).is_some_and(|s| s.work == Work::Helm);
        // A pilot who looks aside looks ahead again next, which is along the ship.
        let aside = rotation(&p.body.at)[2];
        p.feet.turn = if at_helm && !fuzzy_zero(aside) { -aside as f32 } else { t.dice.roll(1, 361, -181) as f32 * deg };
    }

    if !p.body.pose.is_locked() {
        let to = match p.body.parent {
            In::Ship => Pose::Stand,
            In::World if p.body.around.swims() => Pose::TreadWater,
            In::World if p.body.pose.is_sitting_on_ground() => Pose::SitOnGround,
            In::World => Pose::Stand,
        };
        take_pose(&mut p.body, to, now);
    }
    Ok(())
}

/// DaCreature::TiltHeadTo, OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:8875-8937.
fn tilt_head(b: &mut Body, to: f32, now: Ms) {
    if to == b.head {
        return;
    }
    let [lo, hi] = b.of.head_tilt;
    b.head = to.clamp(lo, hi);
    if !b.pose.is_locked() && !b.pose.is_ladder() {
        set_going(b, now);
    }
}

/// Told to stay, the body stops at once (TakeOrder, :10429-10440). One in a seat gets up at the next thought.
pub(in crate::preview) fn stand_still(p: &mut Person, now: Ms) {
    if p.body.parent == In::Ship && !p.body.pose.is_locked() && !p.body.pose.is_ladder() {
        take_pose(&mut p.body, Pose::Stand, now);
    }
}

/// SetGeneralPose: nothing moves by it.
fn take_pose(b: &mut Body, to: Pose, now: Ms) {
    if b.pose != to {
        b.pose = to;
        b.posed = now;
    }
}

/// DoGoToTarget and DoGoToTargetExactly, :11705 and :11780.
fn go_to(t: &mut Thinking<'_, '_>, p: &mut Person, to: Goal, at: &Vec3, exactly: bool, seconds: Ms) -> Result<(), SohError> {
    let now = t.w.now;
    if seconds > if exactly { GIVES_UP_EXACTLY_S } else { GIVES_UP_S } {
        p.meets(Trouble::TooLong { to }, now);
        next_order(t, p)?;
        if matches!(p.wants.now(), Some(Order::Station)) {
            for _ in 0..if exactly { 1 } else { NAPS_NO_WAY } {
                nap(t, p);
            }
        }
        return Ok(());
    }
    let mut close = if exactly { EXACT_FT } else { CLOSE_FT };
    if exactly && matches!(p.wants.next(), Some(Order::Station)) {
        // Every few seconds they see whether somebody has come first.
        if let Goal::Station(id) = &to {
            if seconds % 3 == 0 && t.taken.seated.contains(id) {
                p.meets(Trouble::StationTaken(*id), now);
                return next_order(t, p);
            }
        }
        close = STATION_FT;
    }
    // One outside the ship is put back at their berth by it, with a line in the log.
    let went = walk::go(t, p, at, close)?;
    if went == Went::Going {
        return Ok(());
    }
    next_order(t, p)?;
    if went == Went::NoWay {
        let (naps, deep) = (matches!(p.wants.now(), Some(Order::Nap)), p.wants.orders.len());
        for _ in 0..NAPS_NO_WAY {
            nap(t, p);
        }
        // Ours: one who was at a nap already has no more of them than before. A passenger in a sick bay with no way out would pile them up without end. The throws stay the game's.
        if naps {
            p.wants.orders.truncate(deep);
        }
    }
    Ok(())
}

/// DoCloseDoor, :11056: the open door nearest to them, whichever they came for and however far off it is (ClosestOpenDoor, OpenShoresMain@063e763
/// src/lib/data/designs/auscreporthelpers.cpp:650-677).
fn close_nearest_door(t: &mut Thinking<'_, '_>, p: &mut Person) -> Result<(), SohError> {
    if p.body.parent != In::Ship {
        return Ok(());
    }
    let from = place(&p.body.at);
    let mut best: Option<(PartId, f64)> = None;
    for (id, d) in t.w.ship.states.doors.iter().filter(|(_, d)| d.is_open() && !d.decor) {
        for switch in &d.switches {
            let far = distance(&from, switch);
            if best.is_none_or(|b| far < b.1) {
                best = Some((*id, far));
            }
        }
    }
    if let Some((id, _)) = best {
        let now = t.w.now;
        t.w.with_everyone(&mut p.body, |ship, all| Ok(close_door(ship, id, all, now)))?;
    }
    Ok(())
}

/// Whether they may go to their place in no time: in the hull outside every room, or new aboard with no person there (OkToTeleportToStation, davessel.cpp:3505-3516).
fn may_teleport(t: &Thinking<'_, '_>, p: &Person) -> bool {
    let user_aboard = t.w.others.who.contains(&None);
    p.body.around.place == Where::Hull || (t.w.now / 1000 < NEW_S && !user_aboard)
}

/// DoBattleStation (danpc:3275-3780): at a station they do its work; else they take the nearest free one, or go to their bunk and nap there. It is the same for officers, crew and troops but
/// for which stations are theirs.
fn station(t: &mut Thinking<'_, '_>, p: &mut Person) -> Result<(), SohError> {
    if p.role == Role::Passenger {
        return next_order(t, p);
    }
    if p.body.parent != In::Ship {
        // The way out of a seat can end outside the hull's shape. Ours: back at their berth, as from every walk (`walk::go`), and to their station from there. In the game the order goes, and with it their duty for good.
        let now = t.w.now;
        p.meets(Trouble::LeftShip, now);
        t.places.stand_at_berth(p, now);
        p.feet.forget(now);
        p.jumped = true;
        return Ok(());
    }
    // Troops look to a jammed door before all else, seated or not (danpc:3657-3664).
    if stations::OPEN && p.role == Role::Troop && duty::goes_to_jammed_door(t, p)? {
        return Ok(());
    }
    // Who has the con commands from wherever they are (danpc:3345-3352).
    if stations::OPEN && p.role == Role::Officer {
        orders::command(t);
    }
    let places = t.places;
    if p.body.pose.is_locked() {
        return match p.wants.seat.and_then(|id| places.station(id)) {
            Some(s) => at_station(t, p, s),
            None => leave_station(t, p),
        };
    }
    let now = t.w.now;
    let from = place(&p.body.at);
    let works = &t.w.ship.works;
    if let Some(s) = closest_free(&places.stations, p.role, &from, t.taken, &|id| works.station_works(id)) {
        let [x, y, _] = place_into(&s.at, &from);
        if x * x + y * y < SITS_WITHIN_FT * SITS_WITHIN_FT || may_teleport(t, p) {
            sit(p, s, now);
        } else {
            amend(p, Order::GoTo { to: Goal::Station(s.part), at: place(&s.at), exactly: true }, now);
        }
        return Ok(());
    }

    p.meets(Trouble::NoStation, now);
    let bunk = places.berth(p.berth);
    let room = match bunk {
        Some(b) => match t.w.ask.room_at(&t.w.ship.states, &b.at)? {
            Where::Room { id, .. } => Some(id),
            _ => None,
        },
        None => None,
    };
    match bunk {
        // By the void and not by the room's name, so in a room of several voids they go to the one with the bunk.
        Some(b) if room != p.body.room() => {
            let to = [b.at[0], b.at[1], b.at[2] + middle_standing(&p.body.of)];
            if may_teleport(t, p) {
                teleport(t, p, &to)?;
            } else {
                amend(p, Order::GoTo { to: Goal::Bunk(b.part), at: to, exactly: false }, now);
            }
        }
        _ => {
            stay_idle(t, p)?;
            nap(t, p);
        }
    }
    Ok(())
}

/// The Operate...Console functions of a ship with nobody to fire at, no patient and no transport, as far as the one at them moves. Without power no seat turns, but in
/// a nap they turn all the same: DoSleep doesn't ask for power.
///
/// Of several at one kind of station the game's first in its list has the duty (AIPilot, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:8086), here the first in berth
/// order; the others nap.
fn at_station(t: &mut Thinking<'_, '_>, p: &mut Person, s: &Station) -> Result<(), SohError> {
    let power = t.w.ship.power.on();
    let ahead = &t.taken.seated[..t.taken.ahead.min(t.taken.seated.len())];
    let on_duty = !ahead.iter().filter_map(|id| t.places.station(*id)).any(|x| x.work == s.work);
    // In the same seat with somebody else, the user among them: they get up.
    if stations::OPEN && t.taken.seated.contains(&s.part) {
        return leave_station(t, p);
    }
    if stations::OPEN && !matches!(s.work, Work::Command | Work::Turret | Work::Guard) {
        return duty::work(t, p, s, on_duty);
    }
    match s.work {
        // An officer without the con, or without a mission, has nothing to do (danpc:3355-3363).
        Work::Command => {
            stay_idle(t, p)?;
            let mission = &t.w.ship.works.mission;
            if mission.con != Some(t.who) || mission.stands().is_none() {
                nap(t, p);
            }
        }
        // :14342. The plant is stage 3's.
        Work::Engineer => {
            if power {
                stay_idle(t, p)?;
            }
        }
        // :13069: with power but no sensors they look alive and nap.
        Work::FireControl => {
            if power {
                stay_idle(t, p)?;
            }
            nap(t, p);
        }
        // danpc:3454-3536.
        Work::Navigator | Work::Helm | Work::PowerRelay | Work::Sensor | Work::Shield if !on_duty => nap(t, p),
        Work::Navigator | Work::Helm | Work::Sensor | Work::Shield => {
            if power {
                stay_idle(t, p)?;
            }
        }
        // :16950.
        Work::PowerRelay => {
            if power {
                stay_idle(t, p)?;
                nap(t, p);
            }
        }
        // :13958.
        Work::Medic => {
            nap(t, p);
            stay_idle(t, p)?;
        }
        // :17013: the transporter is off.
        Work::Transporter => {
            for _ in 0..4 {
                nap(t, p);
            }
            stay_idle(t, p)?;
        }
        // :4535. A gunner finishes a turn first.
        Work::Turret => {
            if fight::OPEN {
                crew_fire::pace(t, p);
            }
            if power && p.feet.turn == 0.0 && !t.w.ship.works.station_works(s.part) {
                return leave_station(t, p);
            }
            if power && p.feet.turn == 0.0 && !(fight::OPEN && crew_fire::at_turret(t, p, s.part)?) {
                stay_idle(t, p)?;
            }
        }
        // danpc:3692.
        Work::Guard => nap(t, p),
    }
    Ok(())
}

/// DoSitAtConsole, :23711: they are there, in no time. What was left of a turn goes on in the seat.
pub(in crate::preview) fn sit(p: &mut Person, s: &Station, now: Ms) {
    let b = &mut p.body;
    b.at = s.taken_by(&b.of);
    b.toward = rotation(&b.at);
    b.velocity = [0.0; 3];
    b.at_rest = true;
    b.moved = now;
    take_pose(b, s.pose, now);
    b.stale = true;
    p.wants.seat = Some(s.part);
    p.jumped = true;
    p.is_past_it();
}

/// ExitConsole, OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:2104-2156: up on the spot, or beside the seat on their own side, on the other, before it or behind it.
pub(in crate::preview) fn leave_station(t: &mut Thinking<'_, '_>, p: &mut Person) -> Result<(), SohError> {
    let now = t.w.now;
    let b = &mut p.body;
    let was = f64::from(b.middle_over_feet());
    take_pose(b, Pose::Stand, now);
    p.wants.seat = None;
    let up = f64::from(b.middle_over_feet()) - was;
    let side = if p.wants.left_handed { -2.0 } else { 2.0 };
    for by in [[0.0, 0.0, up], [side, 0.0, up], [-side, 0.0, up], [0.0, 2.0, up], [0.0, -2.0, up]] {
        if !matches!(move_by(t.w, b, &by)?, Moved::Blocked { .. }) {
            break;
        }
    }
    set_going(b, now);
    b.stale = true;
    Ok(())
}

/// DoTeleport, :23730: turned as they were, and still.
fn teleport(t: &mut Thinking<'_, '_>, p: &mut Person, to: &Vec3) -> Result<(), SohError> {
    let b = &mut p.body;
    for k in 0..3 {
        b.at[k * 4 + 3] = to[k];
    }
    b.moved = t.w.now;
    b.stale = true;
    refresh(t.w.ask, t.w.ship, t.w.outside, b)?;
    set_at_rest(b);
    p.jumped = true;
    Ok(())
}

/// How long until the next thought, ms (UpdateThinkRate, :2611, and ThinkRateForPose, :10483-10572). More than the rate has to have gone (IsTimeToThink, dasentient.h:2980), so one more.
pub fn rests_ms(p: &Person) -> Ms {
    rate_ms(p.wants.now(), p.body.pose, p.wants.acuity) + 1
}

/// New crew are of rank 1: their training is topped up to just that (DaNpc::InitTraining, danpc:11189-11296), and a rank takes 500 ms off a thought at a station.
///
/// A gunner who never fired thinks as quickly as one who just did: the clock of their last shot was never started, and Qt's time since then comes out as less than any. That is reasoned from
/// Qt 5's code, whose papers leave it open; it shows only in how often a gunner with power looks round.
fn rate_ms(order: Option<&Order>, pose: Pose, acuity: u8) -> Ms {
    let a = Ms::from(acuity);
    match order {
        None | Some(Order::Stay) => a * 300 + 3000,
        Some(Order::TakeCon | Order::ReleaseCon) => a * 100 + 3300,
        Some(Order::Station) => match pose {
            Pose::TurretSit | Pose::TurretStand => a * 25 + 280,
            _ if pose.is_locked() => a * 100 + 3300,
            // Waiting for a place, as in Stay.
            _ => a * 300 + 3000,
        },
        Some(Order::GoTo { exactly: true, .. }) => a * 30 + 150,
        Some(Order::GoTo { .. }) => a * 50 + 250,
        Some(Order::CloseDoor(_)) => a * 50 + 300,
        Some(Order::Nap) => 10_000,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn go(exactly: bool) -> Order {
        Order::GoTo { to: Goal::Station(PartId(7)), at: [0.0; 3], exactly }
    }

    #[test]
    fn the_stack_goes_back_an_order_at_a_time_and_never_runs_out() {
        let mut w = Wants { orders: vec![(Order::Stay, 0)], think_at: 0, acuity: 0, seat: None, left_handed: false };
        w.first(Order::Station, 0);
        w.soon();
        w.first(go(true), 100);
        assert_eq!((w.bound_for(), w.next(), w.think_at), (Some(PartId(7)), Some(&Order::Station), Ms::MAX));
        w.done(900);
        assert_eq!((w.orders.last(), w.bound_for()), (Some(&(Order::Station, 900)), None));
        for _ in 0..3 {
            w.done(1000);
        }
        assert_eq!(w.orders, [(Order::Stay, 1000)]);
    }

    #[test]
    fn a_seat_changes_how_often_one_at_their_station_thinks() {
        let at = |order: &Order, pose, acuity| rate_ms(Some(order), pose, acuity);
        assert_eq!([at(&Order::Station, Pose::Stand, 7), at(&Order::Station, Pose::StationSit, 7), at(&Order::Station, Pose::TurretSit, 7)], [5100, 4000, 455]);
        assert_eq!([at(&go(true), Pose::StandWalk, 7), at(&go(false), Pose::StandWalk, 7), at(&Order::Nap, Pose::StationSit, 7)], [360, 600, 10_000]);
    }
}
