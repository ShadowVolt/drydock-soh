// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The order Attack: the officer who hunts and breaks off, and the pilot who flies to another ship (VESSEL.md, job C1). For the crew of either ship. A line number alone is of
//! OpenShoresMain@063e763 src/lib/atom/entities/actors/dasentient.cpp.
//!
//! **In open space alone.** With either ship in a globe's sway both are left out in version 1: the officer finds no enemy there, and an order that stands has the pilot hold.
//!
//! **No die is thrown here,** nor is there one in the game's (wave-4 notes, combat.md section 3).

use super::asks::arc_tangent;
use super::crew::Thinking;
use super::fight::{bays, guns, Gunnery, Party};
use super::frames::Lies;
use super::given::{Ms, DEG2RAD};
use super::helm::Orders;
use super::orders::{belongs, Posture, ShipOrder, Word};
use super::outside::Outside;
use super::pilot::AtHelm;
use super::ship::Ship;
use super::works::Drive;
use super::world::Sway;
use crate::checks::data::sys;
use crate::format::units::FEET_PER_METER;
use crate::geometry::rasterise::fuzzy_zero;
use crate::render::game_screens::Alert;
use crate::js::jsmath::asin;
use crate::vec3::{add, cross, distance, length, scale, sub, unit_div_or_x, Vec3};
use std::f64::consts::PI;

/// FeetPerMoonOrbit (OpenShoresMain@063e763 src/lib/util/audef.h:1349-1352): as far as an officer sees without sensors (:19962-19964).
const EYES_FT: f64 = 15_800.0 * FEET_PER_METER;
/// ShieldCollisionSpeed (audef.h:1476-1479).
const MEETS_SHIELDS_FT_S: f64 = 150.0 * FEET_PER_METER;

/// The other ship as a pilot and an officer have it, at the moment of their thought.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Quarry {
    pub lies: Lies,
    /// ft/s, in the world's frame.
    pub way: Vec3,
    /// TargetLocation, in the world's frame: by it ranges are measured.
    pub aim: Vec3,
    /// RoughRadius, of the hull from its origin.
    pub radius_ft: f64,
    /// PilotAvoidRadius: how far off others pass (davessel.cpp:14114-14131). The larger of its rough radius and, with its shields up, its bubble's longest radius; and 50 m.
    pub avoid_ft: f64,
    /// Under a cloak it is seen from no farther than this (`guns::cloaked_from_ft`).
    pub cloaked_from_ft: Option<f64>,
}

/// None for one that isn't there or was destroyed. `ship`: of who asks.
pub fn quarry(g: &Gunnery<'_>, ship: &Ship, now: Ms) -> Option<Quarry> {
    const CLEAR_FT: f64 = 50.0 * FEET_PER_METER;
    let p = g.target()?;
    let shape = p.shape()?;
    let bubble = if p.sides(now).is_some() { shape.bubble.radii.into_iter().fold(0.0, f64::max) } else { 0.0 };
    Some(Quarry {
        lies: p.lies(),
        way: p.way(),
        aim: p.aimed_at(),
        radius_ft: shape.radius_ft,
        avoid_ft: shape.radius_ft.max(bubble) + CLEAR_FT,
        cloaked_from_ft: guns::cloaked_from_ft(p, ship.works.sensor_range()),
    })
}

impl Quarry {
    /// CloakHidesAt, of one who looks from `from`; `at` is what they look for.
    fn hides(&self, at: &Vec3, from: &Vec3) -> bool {
        self.cloaked_from_ft.is_some_and(|r| distance(at, from) > r)
    }
    /// In the system the ship belongs to.
    fn is_here(&self, ship: &Ship, outside: &Outside) -> bool {
        outside.world.star_of(&self.lies.place) == belongs(ship, outside)
    }
    /// Neither ship is in a globe's sway, and both are in one system.
    pub fn in_open_space(&self, ship: &Ship, outside: &Outside) -> bool {
        let free = |at: &Vec3| !matches!(outside.world.rules(at), Sway::Globe(_));
        self.is_here(ship, outside) && free(&self.lies.place) && free(&ship.works.motion.place)
    }
    /// Whether a gunner or an officer finds it within so many feet of the ship's origin (IsShipWeaponTarget, davessel.cpp:14440-14484).
    fn within(&self, ship: &Ship, range_ft: f64) -> bool {
        let from = &ship.works.motion.place;
        distance(&self.aim, from) <= range_ft && !self.hides(&self.aim, from)
    }
    /// Where PilotToUnit flies to, in the world's frame (:5302-5340): one at rest is met `near` feet before its bow, one that moves square to its way, on the side the ship is on already.
    fn meets_at(&self, from: &Vec3, near: f64) -> Vec3 {
        let at = &self.lies.place;
        if self.way.iter().all(|v| fuzzy_zero(*v)) {
            return self.lies.place_out(&[0.0, near, 0.0]);
        }
        let way = unit_div_or_x(&self.way);
        let to_ship = unit_div_or_x(&sub(from, at));
        let n = cross(&to_ship, &way);
        let n = if n.iter().all(|v| fuzzy_zero(*v)) { any_across(&way) } else { unit_div_or_x(&n) };
        let side = cross(&way, &n);
        add(at, &scale(&side, near / length(&side)))
    }
}

/// ArbitraryAxis (OpenShoresMain@063e763 src/lib/math/aupoint.h:259-277).
fn any_across(way: &Vec3) -> Vec3 {
    let level = way[0].abs() < 1.0 / 64.0 && way[1].abs() < 1.0 / 64.0;
    unit_div_or_x(&cross(&if level { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] }, way))
}

/// Clearance of PilotAttackUnit (:5058-5072), from middle to middle, ft: 160 m, or 89 for the berserk, with both ships' reach.
pub fn near_ft(posture: Posture, ship: &Ship, q: &Quarry) -> f64 {
    let gap = if posture == Posture::Berserk { 89.0 } else { 160.0 };
    gap * FEET_PER_METER + ship.works.of.rough_radius + q.avoid_ft
}

impl AtHelm<'_> {
    /// PilotToUnit in open space (:5296-5362): farther off than `near` or faster than ShieldCollisionSpeed they fly to the point before its bow, or square to its way on their side of it (`to_place`, with no name to call it by); there they turn the bow to it, and hold once it is within 5 degrees.
    /// A drive on hold is left so, wherever the target goes within `near`.
    ///
    /// In `round_them` the quarry is one more body to fly round (:6256-6409, `in_the_way`).
    pub fn to_ship(&mut self, q: &Quarry, near: f64) {
        const TURNS_FROM: f64 = 5.0 * DEG2RAD;
        let lies = self.ship.works.motion.lies();
        let going = self.ship.works.motion.speed;
        if distance(&lies.place, &q.lies.place) > near || length(&going) > MEETS_SHIELDS_FT_S {
            return self.to_place(lies.place_in(&q.meets_at(&lies.place, near)), None, 0.0);
        }
        let at = lies.place_in(&q.lies.place);
        let pitch = arc_tangent((at[0] * at[0] + at[1] * at[1]).sqrt(), at[2]);
        let yaw = arc_tangent(at[0], at[1]) - PI / 2.0;
        let yaw = if yaw < -PI { yaw + PI * 2.0 } else { yaw };
        let turns = pitch.abs() > TURNS_FROM || yaw.abs() > TURNS_FROM;
        if self.ship.works.drive != Drive::On || !self.ship.drive_works() || !turns {
            return self.hold();
        }
        let mut wants = Orders { to_turn: Some([pitch, 0.0, yaw]), ..Orders::default() };
        if self.ship.power.plant_on {
            self.ship.kill_throttles();
            wants.brakes = Some([going[1] != 0.0, going[0] != 0.0 || going[2] != 0.0]);
        } else {
            self.ship.turn_plant(true);
        }
        self.wants(&wants);
    }
}

named! {
    /// Why an attack is over (:19213-19285), with what they say of it (:20161, :20182-20191). Pirates break off for a target in the air as well.
    pub enum Over {
        Destroyed = "destroyed",
        /// In another system, or hidden by its cloak.
        NotHere = "notHere",
        /// The alert at which they break off: red for the berserk, yellow or red for the rest.
        Yellow = "yellow",
        Red = "red",
    }
}

/// The posture of who serves the ship: the user's switch to hold fire goes before what it is set to.
pub fn posture(g: &Gunnery<'_>, ship: &Ship) -> Posture {
    if g.guns.hold_fire { Posture::HoldFire } else { ship.works.posture }
}

/// The alert an officer goes by: AlertCondition (davessel.cpp:11434-11459), and for the berserk that of the structure and the systems alone, without fire and acid (:18424-18432, :19251-19259).
fn alert(ship: &Ship, posture: Posture) -> Alert {
    let harm = &ship.works.harm;
    let of = [harm.structure, ship.alert_of_systems()];
    if of.contains(&Alert::Red) || (harm.burns_or_corrodes && posture != Posture::Berserk) {
        Alert::Red
    } else if of.contains(&Alert::Yellow) {
        Alert::Yellow
    } else {
        Alert::Green
    }
}

/// Whether the officer calls the order Attack over, at each thought of theirs. `orders::command` strikes it off then and says so.
///
/// In the game the shot that destroys the target ends the order at once (davessel.cpp:5933, :17181); here it is the officer's next thought.
pub fn over(g: &Gunnery<'_>, ship: &Ship, outside: &Outside, now: Ms) -> Option<Over> {
    if g.other.as_ref().is_some_and(|p| p.is_gone(g.me.other())) {
        return Some(Over::Destroyed);
    }
    let q = quarry(g, ship, now).filter(|q| q.is_here(ship, outside) && !q.hides(&q.lies.place, &ship.works.motion.place));
    if q.is_none() {
        return Some(Over::NotHere);
    }
    breaks_off(ship, posture(g, ship))
}
fn breaks_off(ship: &Ship, posture: Posture) -> Option<Over> {
    match alert(ship, posture) {
        Alert::Red => Some(Over::Red),
        Alert::Yellow if posture != Posture::Berserk => Some(Over::Yellow),
        _ => None,
    }
}

/// Whether the officer looks for enemies to attack (:18407-18453). A mission that has orders and is on hold keeps them from it, and so does the attack they are at (:19215).
fn hunts(ship: &Ship, posture: Posture) -> bool {
    let m = &ship.works.mission;
    if (!m.active && !m.orders.is_empty()) || m.stands() == Some(ShipOrder::Attack) {
        return false;
    }
    if ship.works.of.station {
        // To bring its fire together on one; it never goes after it.
        return true;
    }
    match posture {
        Posture::Berserk => alert(ship, posture) != Alert::Red,
        Posture::Offensive => alert(ship, posture) == Alert::Green,
        Posture::DefendSelf | Posture::DefendArea | Posture::HoldFire => false,
    }
}

/// CommandShip's part without an order to attack (:18407-18453, :19957-20004): by the posture and the alert, whether an enemy is within the sensors' range or 15.8 km. `orders::command` puts `ShipOrder::Attack` before all other orders then. Nobody hunts while the fight stands still (`Fight::lost`), nor a target that has no crew.
pub fn hunt(t: &mut Thinking<'_, '_>) -> bool {
    let ship = &*t.w.ship;
    if !t.gunnery.against_a_crew() || t.gunnery.fight.lost.is_some() || !hunts(ship, posture(t.gunnery, ship)) {
        return false;
    }
    let range = f64::from(ship.works.sensor_range()).max(EYES_FT);
    let found = quarry(t.gunnery, ship, t.w.now).is_some_and(|q| q.in_open_space(ship, t.w.outside) && q.within(ship, range));
    if found {
        has_in_reach(t.gunnery, t.w.now);
    }
    found
}

// ------------------------------------------------------------------ the cloak

/// What a fight has the crew do with the cloak (OperateCloakAI, :13793-13845).
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Cloaks {
    /// There is an order to attack: they cloak at rest, too.
    pub attacks: bool,
    /// An enemy is near enough to fire at, or the ship is badly damaged: they uncloak, and stay so.
    pub shows: bool,
}

/// With an order to attack, or berserk, they show themselves within the farthest bay's range, half as far again for a ship that isn't cloaked yet; 5,000 ft without a bay. With a structure at red always.
pub fn cloaks(g: &Gunnery<'_>, ship: &Ship, now: Ms) -> Cloaks {
    let attacks = ship.works.mission.stands() == Some(ShipOrder::Attack);
    let fights = attacks || posture(g, ship) == Posture::Berserk;
    let range = Some(longest_bay_ft(ship)).filter(|r| *r > 0.0).unwrap_or(5_000.0) * if ship.works.cloaked { 1.0 } else { 1.5 };
    let near = || quarry(g, ship, now).is_some_and(|q| q.within(ship, range));
    Cloaks { attacks, shows: ship.works.harm.structure == Alert::Red || (fights && near()) }
}

/// MaxBayWeaponRange (dasc.cpp:8284-8296); 0 without a bay.
fn longest_bay_ft(ship: &Ship) -> f64 {
    ship.works.systems.iter().filter(|s| s.id.system == sys::WEAPON).map(|s| bays::range_ft(ship, s.id.which)).fold(0.0, f64::max)
}

// ------------------------------------------------------------------ what the crew say of the enemy

/// A blip under a cloak has no name (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:10280-10308).
pub const UNKNOWN: &str = "Unidentified Contact";

/// What the crew know of the other ship, and of who has theirs in reach. Another start is another world, and it begins anew with the mission.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Watch {
    /// When the sensors' operator last looked (m_tmLastScan), and whether the enemy was on the scope then (m_EnemyBlips).
    scanned: Option<Ms>,
    contact: bool,
    /// SetInEnemyRange: when an enemy last had this ship in reach.
    in_reach: Option<Ms>,
    /// m_InEnemyRange: the pilot knows.
    locked_on: bool,
}

/// SetInEnemyRange of the other ship (davessel.h:4035).
fn has_in_reach(g: &mut Gunnery<'_>, now: Ms) {
    if let Some(Party::Crewed(c)) = &mut g.other {
        c.ship.works.mission.watch.in_reach = Some(now);
    }
}

/// The sensors' operator looks, every three seconds at most, and tells of an enemy that wasn't there or is gone (:13618-13645, ReportEnemySensorContact, :9854-10261). Who is within reach of this ship's farthest bay hears of that on their side (dasc.cpp:10263-10272, :10345-10355).
pub fn scan(t: &mut Thinking<'_, '_>) {
    const EVERY_MS: Ms = 3_000;
    let now = t.w.now;
    let ship = &mut *t.w.ship;
    let range = f64::from(ship.works.sensor_range());
    if !ship.sensors_work() || range <= 0.0 || ship.works.mission.watch.scanned.is_some_and(|at| now.saturating_sub(at) < EVERY_MS) {
        return;
    }
    ship.works.mission.watch.scanned = Some(now);
    let name = t.gunnery.target().and_then(|p| Some(if p.is_cloaked() { UNKNOWN.to_owned() } else { p.known()?.screen_name() })).unwrap_or_default();
    let seen = quarry(t.gunnery, ship, now).filter(|q| q.is_here(ship, t.w.outside) && q.within(ship, range));
    if seen.is_some_and(|q| distance(&q.aim, &ship.works.motion.place) < longest_bay_ft(ship)) {
        has_in_reach(t.gunnery, now);
    }
    let m = &mut ship.works.mission;
    let had = std::mem::replace(&mut m.watch.contact, seen.is_some());
    if let Some(q) = seen.filter(|_| !had) {
        let lies = ship.works.motion.lies();
        let far = distance(&q.aim, &lies.place) / FEET_PER_METER;
        let at = lies.place_in(&q.aim);
        ship.works.mission.say(t.who, Word::Contact { name, range_m: far.round() as u32, clock: clock(&at), high: high(&at) }, now);
    } else if had && seen.is_none() {
        m.say(t.who, Word::ContactLost, now);
    }
}

/// The hour toward a place of the ship's frame, 12 ahead (:10178-10187).
fn clock(at: &Vec3) -> u8 {
    let around = (arc_tangent(at[0], at[1]) - PI / 2.0) / DEG2RAD;
    let around = if around > 0.0 { around - 360.0 } else { around };
    match (around.abs() / 30.0).round() as u8 {
        0 => 12,
        hour => hour,
    }
}

/// 1 for a place more than 30 degrees over the ship's own plane, -1 for one as far under it (:10188-10195).
fn high(at: &Vec3) -> i8 {
    let rises = asin((at[2] / length(at)).clamp(-1.0, 1.0));
    i8::from(rises > 30.0 * DEG2RAD) - i8::from(rises < -30.0 * DEG2RAD)
}

/// The pilot tells when an enemy has the ship in reach, and when none has anymore (ReportEnemyWeaponContact, :10313-10353): since eight seconds at most (davessel.h:1953-1957).
pub fn hears_lock_on(ship: &mut Ship, who: usize, now: Ms) {
    const LASTS_MS: Ms = 8_000;
    let m = &mut ship.works.mission;
    let is = m.watch.in_reach.is_some_and(|at| now.saturating_sub(at) < LASTS_MS);
    let was = std::mem::replace(&mut m.watch.locked_on, is);
    if is && !was {
        m.say(who, Word::LockedOn, now);
    } else if was && !is {
        m.say(who, Word::LockLost, now);
    }
}

#[cfg(test)]
mod replay;

// By hand from the lines cited above. The box has the game's own thoughts (attack/replay.rs).
#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview::flight;
    use crate::preview::given::PLAYER_TICK_MS;
    use crate::preview::orders::tests::{put, ship_order, HULL};

    const FAR_OFF: Vec3 = [0.0, -3.0e6, 0.0];

    fn at(place: Vec3) -> Quarry {
        Quarry { lies: Lies::at(place), way: [0.0; 3], aim: place, radius_ft: 100.0, avoid_ft: 300.0, cloaked_from_ft: None }
    }

    #[test]
    fn they_meet_one_at_rest_before_its_bow_and_one_that_moves_square_to_its_way_on_their_side() {
        let mut q = at([0.0; 3]);
        assert_eq!(q.meets_at(&[500.0, -900.0, 0.0], 200.0), [0.0, 200.0, 0.0]);
        q.way = [0.0, 50.0, 0.0];
        assert!(distance(&q.meets_at(&[500.0, -900.0, 0.0], 200.0), &[200.0, 0.0, 0.0]) < 1e-9);
        assert!(distance(&q.meets_at(&[-500.0, 900.0, 0.0], 200.0), &[-200.0, 0.0, 0.0]) < 1e-9);
        // Straight behind it any side will do, as long as it is square.
        let there = q.meets_at(&[0.0, -900.0, 0.0], 200.0);
        assert!(there[1].abs() < 1e-9 && (length(&there) - 200.0).abs() < 1e-9);
    }

    #[test]
    fn from_behind_they_fly_round_it_and_turn_the_bow_to_it_and_by_a_globe_they_hold() {
        let (mut s, mut o) = put(|_| FAR_OFF);
        s.works.mission.orders = vec![ship_order(ShipOrder::Attack)];
        let q = at(add(&FAR_OFF, &[0.0, 12_000.0, 0.0]));
        let near = near_ft(s.works.posture, &s, &q);
        let (mut now, mut thinks, mut nearest) = (0, 0, f64::MAX);
        while now < 90_000 {
            now += PLAYER_TICK_MS;
            let flown = flight::tick(&mut s, &o, &HULL, &|_| false, PLAYER_TICK_MS, now);
            s.works.motion.go(&flown.step);
            o = o.seen_from(s.works.motion.lies()).where_it_is(HULL.lowest);
            nearest = nearest.min(distance(&s.works.motion.place, &q.lies.place));
            if now >= thinks {
                thinks = now + 100;
                AtHelm { ship: &mut s, outside: &o, quarry: Some(q), who: 0, left_handed: false, may_leave: true, thinks_ms: 100, now, comes_round: false }.fly();
            }
        }
        let seen = s.works.motion.lies().place_in(&q.lies.place);
        assert!(length(&seen) <= near && nearest > q.radius_ft + s.works.of.rough_radius, "{seen:?}, {nearest} at the nearest");
        assert!(seen[1] / length(&seen) > (8.0 * DEG2RAD).cos() && s.works.drive == Drive::Hold, "{seen:?} {:?}", s.works.drive);

        let (s, o) = put(|w| w.start);
        assert!(!at(add(&o.world.start, &[0.0, 12_000.0, 0.0])).in_open_space(&s, &o));
    }

    /// The default of every ship (PortTowardGravity, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:124).
    #[test]
    fn in_space_the_port_side_goes_toward_the_pull() {
        use crate::preview::duty::lies;
        use crate::preview::pilot::CIRCLE_FT;
        use crate::preview::world::AIR_TOP_FT;
        use std::f64::consts::PI;
        let turns = |s: &mut Ship, o: &Outside, does: &dyn Fn(&mut AtHelm<'_>)| {
            // The plant, the drive, and then they fly.
            for now in [100, 200, 300] {
                does(&mut AtHelm { ship: s, outside: o, quarry: None, who: 0, left_handed: false, may_leave: true, thinks_ms: 100, now, comes_round: false });
            }
            s.works.controls.to_turn.map(f64::from)
        };
        let near = |a: f64, b: f64| (a - b).abs() < 1e-5;
        // To a place ahead and above, in open space.
        let (mut s, o) = put(|_| FAR_OFF);
        let [pitch, roll, yaw] = turns(&mut s, &o, &|h| h.to_place([0.0, 9_000.0, 9_000.0], None, 0.0));
        let wanted = lies(&o.up)[1] - PI / 2.0;
        assert!(near(pitch, PI / 4.0) && yaw == 0.0 && near(roll, if wanted < -PI { wanted + PI * 2.0 } else { wanted }), "{pitch} {roll} {yaw}");
        // Over the globe, level, to a place at its right.
        let (mut s, o) = put(|w| add(&w.start, &[0.0, 0.0, AIR_TOP_FT + CIRCLE_FT]));
        let Sway::Globe(of) = o.world.rules(&o.lies.place) else { panic!("no globe") };
        let off = add(&sub(&o.lies.place, &o.world.globes[of].middle), &[9_000.0, 9_000.0, 0.0]);
        let [pitch, roll, yaw] = turns(&mut s, &o, &|h| h.at_globe(of, off, false));
        assert!(pitch.abs() < 0.1 && near(roll, lies(&o.up)[1] - PI / 2.0) && near(yaw, -PI / 4.0), "{pitch} {roll} {yaw}");
    }

    #[test]
    fn the_berserk_go_on_until_red_and_through_fire_and_the_others_stop_at_yellow() {
        let (mut s, _) = put(|_| FAR_OFF);
        s.air.insert("Bridge".into(), 100);
        let mut asks = |structure: Alert, burns: bool| {
            (s.works.harm.structure, s.works.harm.burns_or_corrodes) = (structure, burns);
            [Posture::Offensive, Posture::Berserk].map(|p| (breaks_off(&s, p), hunts(&s, p)))
        };
        assert_eq!(asks(Alert::Green, false), [(None, true), (None, true)]);
        assert_eq!(asks(Alert::Yellow, false), [(Some(Over::Yellow), false), (None, true)]);
        assert_eq!(asks(Alert::Green, true), [(Some(Over::Red), false), (None, true)]);
        assert_eq!(asks(Alert::Red, false), [(Some(Over::Red), false); 2]);
        s.works.harm = Default::default();
        assert!(!hunts(&s, Posture::DefendArea));
        // On hold with orders in the list.
        s.works.mission.orders = vec![ship_order(ShipOrder::Stay)];
        s.works.mission.active = false;
        assert!(!hunts(&s, Posture::Berserk));
    }

    #[test]
    fn the_clock_goes_round_to_starboard() {
        let hours = [[0.0, 9.0, 0.0], [9.0, 0.0, 0.0], [0.0, -9.0, 1.0], [-9.0, 0.0, 0.0], [-0.1, 9.0, 0.0]].map(|p| clock(&p));
        assert_eq!(hours, [12, 3, 6, 9, 12]);
        assert_eq!([[0.0, 9.0, 4.0], [0.0, 9.0, 9.0], [0.0, 0.0, -9.0]].map(|p| high(&p)), [0, 1, -1]);
    }
}
