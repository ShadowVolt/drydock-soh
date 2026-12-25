// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The crew's pilot who carries out a mission (orders.rs): to a waypoint, into orbit, down and up again. Without an order it is duty.rs `hold_position`. They press no keys: all goes through `helm::obey` and the ship's switches, one thought at a
//! time (`duty::fast_ms`). Turns are what is still to go about x, y and z; places are worked out in the world's frame, and the course in the ship's: x right, y ahead, z up.
//!
//! A line number alone is of OpenShoresMain@063e763 src/lib/atom/entities/actors/dasentient.cpp. **In space they fly with the port side toward the nearest globe or star, in the air upright** (FlightAttitude, :25781-25802): that is every ship's policy until an order gives it another (PortTowardGravity, ../vehicles/davessel.cpp:124, :216), and Preview has no such order. So the other attitudes, upright in space, inverted and starboard (:8764, :8963, :9353), are left out, and hovering, stars, stations and wormholes.

use super::asks::arc_tangent;
use super::duty::{drive_to, end_warp, hold_position, lies, put_gear};
use super::flight::{DRAG_COEFFICIENT, LIGHT_FT_S, SHARES, WARP_FT_S};
use super::given::{Ms, DEG2RAD};
use super::helm::{self, drive_share, Orders};
use super::orders::{belongs, destination, radius_of_system, star_at, Destination, ShipOrder, WarpOff, Waypoint, Word, ORBIT_FT, WARPS_FROM_FT};
use super::outside::Outside;
use super::ship::Ship;
use super::works::Drive;
use super::world::{Goal, Sway, AIR_TOP_FT, SYSTEM_FT};
use crate::format::parts::PartId;
use crate::format::units::FEET_PER_METER;
use crate::geometry::rasterise::fuzzy_zero;
use crate::vec3::{add, add_scaled, distance, distance2_to_segment, dot, length, scale, sub, unit_div_or_x, Vec3};
use std::f64::consts::PI;

/// OrbitAltAboveAtm and ParkAltAboveAtm (OpenShoresMain@063e763 src/lib/util/audef.h:1298-1306), over the top of the shell of air.
pub const CIRCLE_FT: f64 = 2_000.0 * crate::format::units::FEET_PER_METER;
pub const PARK_FT: f64 = 1_500.0 * crate::format::units::FEET_PER_METER;

/// Whether the crew ask `can_come_round` before they warp and while they do. **Ours, and off:** the game asks whether the ship points at the place they steer for (:6757-6770, :6800-6829), which lies beside a planet that is in the way, not at the goal; at warp it turns at
/// a tenth of its rate (dasc.cpp:12189-12231), and so it can circle round the goal until its charge gives out. On, nothing changes on a way where that can't happen.
pub const COMES_ROUND: bool = false;

/// One thought at the helm.
pub struct AtHelm<'a> {
    pub ship: &'a mut Ship,
    pub outside: &'a Outside,
    /// The other ship of a fight, to attack and to fly round.
    pub quarry: Option<super::attack::Quarry>,
    /// By their place in `Crew::people`.
    pub who: usize,
    /// The way they turn before an obstacle dead ahead.
    pub left_handed: bool,
    /// The user is aboard, or an officer: without either the ship doesn't leave the system (IsOkToLeaveSolarSystem, :17844-17863).
    pub may_leave: bool,
    /// How long until the next thought.
    pub thinks_ms: Ms,
    pub now: Ms,
    /// `COMES_ROUND`; the cases set it.
    pub comes_round: bool,
}

/// What a pilot flies round, in the ship's frame.
struct InTheWay {
    at: Vec3,
    /// PilotAvoidRadius: how far off they like to pass.
    avoid: f64,
    /// ObstacleRadius.
    body: f64,
    /// PilotSpeedLimitRange: with ship and goal both nearer than this they go slowly. 0 for a ship: one that is too near already isn't flown round.
    slow: f64,
}

/// OrbitAltAboveSun (OpenShoresMain@063e763 src/lib/util/audef.h:1309-1311).
const BY_A_STAR_FT: f64 = 50_000.0 * FEET_PER_METER;
/// How often they move the goal aside before they are at a loss (:6305, :6500).
const TRIES: u32 = 100;
/// The cosine of 2.5 degrees: on course for warp (:6769).
const ON_COURSE: f64 = 0.999048222;
/// The distance warp 1 goes in 30 s: they choose the factor that has them there in about that time (:6813).
const A_WARP_FT: f64 = WARP_FT_S * 30.0;
/// The sine of 20 degrees: they dive to a site that is so high over their own horizon (:7301).
const DIVES_FROM: f64 = 0.342020143;
const KM_S: f64 = 1_000.0 * FEET_PER_METER;

impl AtHelm<'_> {
    pub(super) fn hold(&mut self) {
        hold_position(self.ship, self.outside, self.who, self.now);
    }
    pub(super) fn wants(&mut self, orders: &Orders) {
        helm::obey(self.ship, self.who, orders, self.now);
    }
    fn end_warp(&mut self, why: WarpOff, to: Option<Goal>) {
        end_warp(self.ship, self.who, why, to, self.now);
    }
    /// Plant and drive, one a thought, as each of their ways to fly begins (:6030-6044). Whether both are on.
    fn started(&mut self) -> bool {
        if !self.ship.power.plant_on {
            self.ship.turn_plant(true);
            return false;
        }
        if self.ship.works.drive != Drive::On {
            drive_to(self.ship, Drive::On);
            return false;
        }
        true
    }

    /// The end of OperatePilotConsole (:16822-16930), for a ship that isn't moored and is no station: by the waypoint, else by the order that stands, else it holds.
    pub fn fly(&mut self) {
        if let Some(to) = self.ship.works.mission.waypoint {
            return self.to_waypoint(&to);
        }
        if self.ship.works.mission.stands() == Some(ShipOrder::Attack) {
            // It has no waypoint (:16806-16868).
            return match self.quarry.filter(|q| q.in_open_space(self.ship, self.outside)) {
                Some(q) => {
                    self.end_warp(WarpOff::Arrived, None);
                    let near = super::attack::near_ft(self.ship.works.posture, self.ship, &q);
                    self.to_ship(&q, near)
                }
                None => self.hold(),
            };
        }
        // To a system it is the navigator who lays the course.
        let Some(Destination::Globe { of, off }) = destination(self.ship, self.outside) else { return self.hold() };
        self.end_warp(WarpOff::Arrived, None);
        if self.outside.world.rules(&self.outside.lies.place) == Sway::Globe(of) {
            let lands = self.ship.works.mission.stands() == Some(ShipOrder::LandOn(of));
            self.at_globe(of, off, lands);
        } else {
            self.hold();
        }
    }

    /// PilotToWaypoint, :5596-6013.
    pub fn to_waypoint(&mut self, to: &Waypoint) {
        self.ship.works.mission.on_approach = false;
        if self.outside.in_atmosphere {
            return self.go_up();
        }
        let w = &self.outside.world;
        let star = star_at(w, to.to);
        let at = self.outside.lies.place_in(&add(&w.place_of(to.to), &to.off));
        if star != belongs(self.ship, self.outside) {
            if self.may_leave { self.to_place(at, Some(to.to), radius_of_system(w, star)) } else { self.hold() }
            return;
        }
        // Beside it, so that nobody dives into it at speed: square to the course in the ship's own plane.
        let beside = |by: f64| {
            let flat = (at[0] * at[0] + at[1] * at[1]).sqrt();
            if flat > 0.0 { add_scaled(&at, &[-at[1], at[0], 0.0], by / flat) } else { at }
        };
        let hot = self.ship.any_ftl_hot();
        let (at, edge) = match to.to {
            // The one case that is ours: as if they came from another system (`Mission::from_own`).
            Goal::Star(k) => (beside(w.stars[k].radius * 2.0), if self.ship.works.mission.from_own { radius_of_system(w, k) } else { 0.0 }),
            Goal::Globe(k) if hot => (beside((w.globes[k].radius + AIR_TOP_FT) * 2.0), 0.0),
            _ => (at, 0.0),
        };
        self.to_place(at, Some(to.to), edge);
    }

    /// PilotToSystemLoc, :6015-6922: `at` in the ship's frame. `name`: what the announcements call it; None for a ship's side. `edge`: destRadius, 0 for a place in the system the ship belongs to.
    pub fn to_place(&mut self, at: Vec3, name: Option<Goal>, edge: f64) {
        if self.outside.in_atmosphere {
            return;
        }
        self.ship.works.mission.on_approach = false;
        if !self.started() {
            return;
        }
        put_gear(self.ship, false);
        let going = self.ship.works.motion.speed;
        let speed = length(&going);
        let accel = f64::from(acceleration(self.ship));

        let mut course = at;
        // By this they plan their speed, and it stays the straight way's length wherever they fly round.
        let mut plan = length(&course);
        if accel > 0.0 && !self.ship.any_ftl_hot() && !fuzzy_zero(speed) && speed / accel > plan / speed * 2.0 {
            // Far too fast to stop there: they aim over it or under it, whichever way they rise already.
            let lies = &self.outside.lies;
            let by = if lies.way_out(&going)[2] >= 0.0 { SYSTEM_FT / 2.0 } else { -SYSTEM_FT / 2.0 };
            course = add(&course, &lies.way_in(&[0.0, 0.0, by]));
        }
        let all = self.in_the_way();
        let round = self.round_them(&all, course, &mut plan);
        let course = round.course;

        let mut limit = round.limit;
        let [mut pitch, mut roll] = [0.0, lies(&self.outside.up)[1]];
        let mut yaw;
        if round.confused {
            yaw = if self.left_handed { 10.0 * DEG2RAD } else { -10.0 * DEG2RAD };
            limit = Some(100.0 * FEET_PER_METER);
        } else {
            pitch = arc_tangent((course[0] * course[0] + course[1] * course[1]).sqrt(), course[2]);
            yaw = arc_tangent(course[0], course[1]) - PI / 2.0;
            if yaw < -PI {
                yaw += PI * 2.0;
            }
            // Port side to the pull (:6551-6562); a confused one doesn't roll so.
            roll -= PI / 2.0;
            if roll < -PI {
                roll += PI * 2.0;
            }
        }
        if let Some(safe) = self.safe_by_the_star(&all[0], &going, speed, accel) {
            limit = Some(limit.map_or(safe, |l| l.min(safe)));
        }

        // No way sideways or up.
        let across = going[0] != 0.0 || going[2] != 0.0;
        let mut wants = Orders { brakes: Some([false, across]), ..Orders::default() };
        let stop = |ship: &mut Ship, wants: &mut Orders| {
            ship.kill_throttles();
            wants.brakes = Some([true, across]);
        };
        if limit.is_some_and(|l| speed > l) {
            self.end_warp(WarpOff::TooFast, name);
            stop(self.ship, &mut wants);
        } else {
            if let Some(drive) = self.ship.works.of.warp {
                self.mind_the_warp(drive, &course, &at, plan, name, edge);
            }
            // Half the way they gather speed, and then they brake: `stops` is how long that takes, `ete` how long until they are there.
            let (ete, stops) = (plan / speed, speed / accel);
            if fuzzy_zero(speed) {
                wants.throttle = Some(1);
            } else if accel > 0.0 {
                if stops > ete {
                    stop(self.ship, &mut wants);
                } else if ete > 3.0 && pitch.abs() < 5.0 * DEG2RAD && yaw.abs() < 5.0 * DEG2RAD {
                    wants.throttle = Some(if round.confused { 1 } else { 10 });
                } else {
                    self.ship.kill_throttles();
                }
            }
        }

        [pitch, yaw, roll] = [pitch, yaw, roll].map(small_to_none);
        if pitch == 0.0 {
            // The pitch goes by the ship's own up, the yaw doesn't.
            roll = 0.0;
        }
        wants.to_turn = Some([pitch, roll, yaw]);
        self.wants(&wants);
    }

    /// The bodies of the system the ship belongs to, its star first (ListNormalSubatomsRecursive; dastar.cpp:5864, dastar.h:286-307, daworldglobe.h:361-381), and the other ship of a fight, the target too (davessel.cpp:14114-14131, :14227; dasc.cpp:7362-7367).
    fn in_the_way(&self) -> Vec<InTheWay> {
        let (w, lies) = (&self.outside.world, &self.outside.lies);
        let own = belongs(self.ship, self.outside);
        let star = &w.stars[own];
        let mut all = vec![InTheWay { at: lies.place_in(&star.middle), avoid: star.radius + BY_A_STAR_FT, body: star.radius, slow: 1.0 }];
        all.extend(w.globes.iter().filter(|g| g.star == own).map(|g| {
            let body = g.radius + AIR_TOP_FT;
            InTheWay { at: lies.place_in(&g.middle), avoid: body + CIRCLE_FT, body, slow: g.rules }
        }));
        // Nobody is an obstacle to one on the other side of the air's top (dasc.cpp:7362-7367).
        all.extend(self.quarry.filter(|q| w.star_of(&q.lies.place) == own && !w.here(&q.lies.place).in_atmosphere).map(|q| InTheWay { at: lies.place_in(&q.lies.place), avoid: q.avoid_ft, body: q.radius_ft, slow: 0.0 }));
        all
    }

    /// The loop of :6071-6400: the goal is moved aside until nothing is in the way to it, a thousand meters farther each time the same body still is. `plan` is cut short, and the waypoint called good, where the goal is inside a body.
    fn round_them(&mut self, all: &[InTheWay], mut course: Vec3, plan: &mut f64) -> Round {
        let ship_ft = self.ship.works.of.rough_radius;
        let mut tried = vec![0_u32; all.len()];
        let (mut tries, mut confused, mut limit) = (0, false, None);
        loop {
            let mut again = false;
            let mut far = length(&course);
            if far == 0.0 {
                break;
            }
            let way = scale(&course, 1.0 / far);
            for (b, tried) in all.iter().zip(&mut tried) {
                let (wanted, needed) = (b.avoid + ship_ft, b.body + ship_ft);
                let along = dot(&b.at, &way);
                let away = length(&b.at);
                if along <= 0.0 || away >= far + needed {
                    continue;
                }
                let left = distance(&b.at, &course);
                if b.slow > 0.0 {
                    if away < b.slow && left < b.slow {
                        limit = Some(KM_S);
                    }
                } else if away < needed {
                    continue;
                }
                if left < needed {
                    // The goal lies in it: as far as its edge, on the same way.
                    if let Some(at) = meets(&course, &b.at, needed) {
                        course = at;
                        far = length(&course);
                    }
                    *plan = far;
                    if far < 1_000.0 * FEET_PER_METER {
                        self.ship.works.mission.waypoint = None;
                    }
                    continue;
                }
                let drop = sub(&scale(&way, along), &b.at);
                let off = length(&drop);
                if off >= wanted {
                    continue;
                }
                *tried += 1;
                if *tried > TRIES {
                    confused = true;
                    break;
                }
                let clear = wanted + 1_000.0 * FEET_PER_METER * f64::from(*tried);
                course = if off > 0.0 { add_scaled(&b.at, &drop, clear / off) } else { add(&b.at, &[if self.left_handed { -clear } else { clear }, 0.0, 0.0]) };
                again = true;
                break;
            }
            if !again || confused {
                break;
            }
            tries += 1;
            if tries > TRIES {
                break;
            }
        }
        Round { course, limit, confused: confused || tries >= TRIES }
    }

    /// The star's guard (:6540-6586): a speed at which they still stop short of it, where they are falling toward it.
    fn safe_by_the_star(&self, star: &InTheWay, going: &Vec3, speed: f64, accel: f64) -> Option<f64> {
        let least = 100.0 * FEET_PER_METER;
        if accel <= 0.0 || speed <= least || speed >= WARP_FT_S {
            return None;
        }
        let far = length(&star.at);
        let hits = star.body + self.ship.works.of.rough_radius + 1_000.0 * FEET_PER_METER;
        if far <= hits {
            return Some(least);
        }
        let closing = dot(&star.at, going) / far;
        let along = dot(&star.at, going) / speed;
        let gap = far - hits;
        if closing <= 0.0 || far * far - along * along >= hits * hits || closing * closing / (2.0 * accel) <= gap * 0.8 {
            return None;
        }
        Some((accel * gap).sqrt().max(least))
    }

    /// The warp drive on the way (:6757-6832). **Only an order of star travel has them engage it.** `course`: what they steer for; `goal`: what they fly to; `plan`: how far that is.
    ///
    /// The game means to keep them from it beside a planet and never does: what it asks for that (`altMode == 0`) is never so there. So they warp from right beside one, there and here.
    fn mind_the_warp(&mut self, drive: PartId, course: &Vec3, goal: &Vec3, plan: f64, name: Option<Goal>, edge: f64) {
        let travels = matches!(self.ship.works.mission.stands(), Some(ShipOrder::TravelDirect(_)));
        if travels && plan < SYSTEM_FT / 2.0 {
            if (edge == 0.0 && plan < SYSTEM_FT / 3.0) || plan < edge {
                self.end_warp(WarpOff::Arrived, name);
            } else if plan < edge + ORBIT_FT * 2.0 {
                self.end_warp(WarpOff::FullStop, name);
            }
        } else if !travels && plan < SYSTEM_FT / 4.0 {
            self.end_warp(WarpOff::Close, name);
        } else if plan >= WARPS_FROM_FT {
            let factor = self.ship.works.ftl.get(&drive).map_or(0, |f| f.setting);
            if self.comes_round && self.ship.ftl_hot(drive) && !can_come_round(self.ship, goal, factor, edge) {
                return self.end_warp(WarpOff::FullStop, name);
            }
            // It warms up on the way.
            self.ship.turn_ftl(drive, true, self.now);
            let long = length(course);
            if !travels || long == 0.0 || course[1] / long <= ON_COURSE {
                return;
            }
            let Some(most) = self.ship.warp_ready(drive) else { return };
            // A cast keeps to what a factor can be.
            let factor = ((plan / A_WARP_FT) as u8).min(most);
            if self.comes_round && !can_come_round(self.ship, goal, factor, edge) {
                return;
            }
            self.ship.set_ftl(drive, factor);
            if self.ship.can_engage(drive, self.now) {
                self.ship.engage_ftl(drive, self.now);
                let factor = self.ship.works.ftl.get(&drive).map_or(0, |f| f.setting) + 1;
                self.ship.works.mission.say(self.who, Word::WarpOn { factor, to: name }, self.now);
            }
        }
    }

    /// PilotToPlanet, :7658-7716, at the globe `of`: `off` from its middle.
    pub fn at_globe(&mut self, of: usize, off: Vec3, lands: bool) {
        if !lands {
            let near = distance(&self.from_middle(of), &off) <= 100.0 * FEET_PER_METER;
            if self.outside.in_atmosphere {
                self.go_up();
            } else if near {
                self.hold();
            } else {
                self.round_globe(of, off, LIGHT_FT_S, 10.0 * FEET_PER_METER, 0.0, false);
            }
        } else if self.in_water() {
            self.go_up();
        } else if self.ship.on_ground(self.outside) {
            self.hold();
        } else {
            self.to_landing(of, off);
        }
    }

    /// PilotToLandingSite, :7161-7341. Over the shell they fly round the globe until the site is less than 70 degrees off its up, then dive; within it they fly to 100 m over the site, and go down from there.
    ///
    /// The game's slip: its limits of 25 and 10 m/s nearer than 250 m are never reached, as it asks for the 250 first.
    pub fn to_landing(&mut self, of: usize, site: Vec3) {
        let g = &self.outside.world.globes[of];
        let up = unit_div_or_x(&site);
        let circle = g.radius + AIR_TOP_FT + CIRCLE_FT;
        let over_it = scale(&up, circle);
        let safe = air_speed(self.ship, self.outside, of) * 0.9;
        if self.outside.in_atmosphere {
            self.ship.works.mission.on_approach = false;
            let low = self.ship.reaches(self.outside);
            let base = sub(&self.outside.lies.place_out(&scale(&self.outside.up, low)), &g.middle);
            let aside = distance2_to_segment(&base, &over_it, &site).sqrt();
            let on_ground = self.ship.on_ground(self.outside);
            if aside < 10.0 * FEET_PER_METER {
                if on_ground { self.hold() } else { self.go_down() }
            } else if on_ground || dot(&sub(&base, &site), &up) < 0.0 {
                // Too far round to stay in the air: out of it, and round.
                self.go_up();
            } else {
                let clear = 100.0 * FEET_PER_METER - low;
                let limit = if aside < 250.0 * FEET_PER_METER { 50.0 * FEET_PER_METER } else { safe };
                self.round_globe(of, scale(&up, length(&site) + clear), limit, 5.0 * FEET_PER_METER, clear, true);
            }
            return;
        }
        let at = self.from_middle(of);
        let dives = self.ship.works.mission.on_approach || dot(&unit_div_or_x(&sub(&at, &site)), &up) > DIVES_FROM;
        self.ship.works.mission.on_approach = dives;
        if dives {
            self.round_globe(of, site, safe, 1.0, 0.0, false);
        } else {
            // Slower where the way passes close: 500 m/s by the planet, 310 by the moon.
            let close = distance2_to_segment(&[0.0; 3], &at, &over_it).sqrt() < circle;
            let limit = if close { (g.radius / FEET_PER_METER / 1_000.0).sqrt() * 200.0 * FEET_PER_METER } else { LIGHT_FT_S };
            self.round_globe(of, over_it, limit, 10.0 * FEET_PER_METER, 0.0, false);
        }
    }

    /// PilotToPlanetLocation, :8654-9549, upright in the air (:8764-8961) and port side down over it (:9158-9351): `off` from the globe's middle; speeds in ft/s, the rest in feet. `close`: near enough to the goal. `over_ground`: under this they climb, in the shell.
    ///
    /// Left out: other ships in the way (PilotObstacleAvoid asks for no star and no globe), and the way down or up by the thruster near the goal (:8705-8725), which only hovering comes to.
    pub fn round_globe(&mut self, of: usize, off: Vec3, limit: f64, close: f64, over_ground: f64, lands: bool) {
        if !self.started() {
            return;
        }
        let accel = f64::from(acceleration(self.ship));
        if accel == 0.0 {
            return;
        }
        let (w, in_air) = (&self.outside.world, self.outside.in_atmosphere);
        let g = &w.globes[of];
        let at = self.from_middle(of);
        let course = self.outside.lies.way_in(&sub(&off, &at));
        let [mut pitch, mut roll] = lies(&self.outside.up);
        let going = self.ship.works.motion.speed;
        let speed = length(&going);
        let altitude = w.here(&self.outside.lies.place).altitude;
        let (level, far) = ((course[0] * course[0] + course[1] * course[1]).sqrt(), length(&course));

        let mut to_altitude = w.here(&add(&g.middle, &off)).altitude;
        if !lands {
            if !self.ship.on_ground(self.outside) {
                put_gear(self.ship, false);
            }
            if in_air {
                to_altitude = to_altitude.max(-self.ship.reaches(self.outside));
            } else if if to_altitude > AIR_TOP_FT { far > 2_000.0 * FEET_PER_METER } else { dot(&at, &off) < 0.0 } {
                // A long way round goes at the usual height.
                to_altitude = AIR_TOP_FT + CIRCLE_FT;
            }
        }

        let to_pitch = arc_tangent(level, course[2]);
        let mut to_yaw = arc_tangent(course[0], course[1]) - PI / 2.0;
        if to_yaw < -PI {
            to_yaw += PI * 2.0;
        }
        // Level climbs, round a ball. The game divides feet a second by milliseconds here, so this is next to nothing.
        let round = going[1] / self.thinks_ms.max(1) as f64 / length(&at) / 2.0;
        let mut yaw;
        // A goal straight below isn't turned to, or they would spin in place. As it is, `pitch` is the turn that levels the ship.
        if in_air {
            yaw = if to_pitch < -89.0 * DEG2RAD && roll.abs() < 3.0 * DEG2RAD { 0.0 } else { to_yaw };
            if level > close {
                if self.over_ground().min(altitude) < over_ground {
                    pitch += 10.0 * DEG2RAD;
                } else if altitude > to_altitude + close || to_pitch > pitch {
                    pitch = to_pitch.min(pitch + 10.0 * DEG2RAD);
                } else if altitude > to_altitude - close {
                    pitch -= round;
                }
            }
        } else {
            // On its side the yaw is what the pitch is upright, and to the left is down.
            yaw = -pitch;
            roll -= PI / 2.0;
            pitch = if to_yaw > 89.0 * DEG2RAD && to_yaw < 91.0 * DEG2RAD && roll.abs() < 3.0 * DEG2RAD { 0.0 } else { to_pitch };
            if altitude > to_altitude + close || to_yaw < yaw {
                yaw = to_yaw;
            } else if altitude > to_altitude - close {
                yaw += round;
            }
        }

        let mut limit = limit;
        if self.in_water() && g.air > 0.0 {
            limit = limit.min(air_speed(self.ship, self.outside, of) * f64::from((g.air / 10.0 / 0.5).sqrt()) * 0.9);
        }
        if in_air && level < 100.0 * FEET_PER_METER && altitude < to_altitude + close {
            limit /= 2.0;
        }

        let across = going[0] != 0.0 || going[2] != 0.0;
        let mut wants = Orders { brakes: Some([false, across]), ..Orders::default() };
        let (ete, stops) = ((far - close) / speed, speed / accel);
        let [across_it, up_or_down] = if in_air { [yaw, pitch] } else { [pitch, yaw] };
        let turns = across_it.abs() > 3.0 * DEG2RAD || up_or_down.abs() > 20.0 * DEG2RAD;
        if speed > limit || turns || far < close {
            self.ship.kill_throttles();
            wants.brakes = Some([true, across]);
        } else if going[1] == 0.0 || fuzzy_zero(speed) {
            wants.throttle = Some(1);
        } else if stops > ete {
            self.ship.kill_throttles();
            wants.brakes = Some([true, across]);
            if stops > ete * 2.0 && !self.ship.any_ftl_hot() {
                // Far too fast to stop: a quarter turn away from it.
                let toward = arc_tangent(course[1], course[2]);
                let side = arc_tangent(-course[0], course[2]);
                if toward > 0.0 && !in_air {
                    (pitch, roll) = (toward - PI / 2.0, side);
                } else {
                    (pitch, roll) = (toward + PI / 2.0, side + PI);
                    if roll > PI {
                        roll -= PI * 2.0;
                    }
                }
                yaw = 0.0;
            }
        } else if ete > 3.0 {
            let mut throttle = if g.air > 0.0 { air_throttle(self.ship) } else { 10 };
            if speed + accel >= limit {
                while throttle > 1 && speed + accel * SHARES[throttle as usize] > limit {
                    throttle -= 1;
                }
            }
            wants.throttle = Some(throttle);
        } else {
            self.ship.kill_throttles();
        }

        [pitch, yaw, roll] = [pitch, yaw, roll].map(small_to_none);
        if yaw == 0.0 && !in_air {
            roll = 0.0;
        }
        wants.to_turn = Some([pitch, roll, yaw]);
        self.wants(&wants);
    }

    /// PilotVerticalLanding, :9552-9716: level, or upright on its tail, and down, so that it can stop at the ground; at 7.5 m/s at most in the last 100 m.
    ///
    /// It is flown over the order's site alone, which `orders::landing_site` chose by how uneven the ground is, so nothing of that is asked again here.
    pub fn go_down(&mut self) {
        self.ship.works.mission.on_approach = false;
        if !self.started() {
            return;
        }
        put_gear(self.ship, true);
        let tail = self.ship.works.of.lands_on_tail;
        let axis = if tail { 1 } else { 2 };
        let [pitch, roll] = lies(&self.outside.up);
        let pitch = small_to_none(if tail { pitch + PI / 2.0 } else { pitch });
        let mut wants = Orders { to_turn: Some([pitch, small_to_none(roll), 0.0]), ..Orders::default() };
        // Up they count on half of what the thruster gives (ManeuverAccelerationV, davessel.h:2515).
        let accel = f64::from(acceleration(self.ship) * if tail { 1.0 } else { 0.08 });
        if accel <= 0.0 {
            return self.wants(&wants);
        }
        let going = self.ship.works.motion.speed;
        let down = -going[axis];
        let aside = if tail { going[0].abs() > 1.0 || going[2].abs() > 1.0 } else { going[1].abs() > 1.0 };
        let most = air_throttle(self.ship);
        let mut push = [0; 3];
        push[axis] = self.ship.works.controls.thrust[axis];
        let belly = self.over_ground() + self.ship.reaches(self.outside);
        let mut brake = false;
        if fuzzy_zero(down) {
            push[axis] = (push[axis] - 2).max(-most);
        } else if belly < 100.0 * FEET_PER_METER && down > 7.5 * FEET_PER_METER {
            brake = true;
        } else if push[axis] > -most {
            if down / accel > belly / down {
                brake = true;
            } else {
                push[axis] = (push[axis] - 2).max(-most);
            }
        } else {
            brake = push[axis] < -most || length(&going) > self.air_speed_here() * 0.9;
        }
        wants.throttle = Some(0);
        wants.thrust = Some(push);
        wants.brakes = Some(if tail { [brake, aside] } else { [aside, brake] });
        self.wants(&wants);
    }

    /// PilotVerticalTakeOff, :9718-9850: level, and straight up by the thruster that points down, or, for a ship that lands on its tail, by its drive.
    pub fn go_up(&mut self) {
        self.ship.works.mission.on_approach = false;
        if !self.outside.in_atmosphere || !self.started() {
            return;
        }
        if !self.ship.on_ground(self.outside) {
            put_gear(self.ship, false);
        }
        let up = self.outside.up;
        let going = self.ship.works.motion.speed;
        let aground = self.over_ground() < 1.0;
        let too_fast = length(&going) > self.air_speed_here() * 0.9;
        let most = air_throttle(self.ship);
        let thrust = self.ship.works.controls.thrust;
        // Lengthwise on its tail, else up. Two steps a thought, no more than there are.
        let axis = if self.ship.works.of.lands_on_tail { 1 } else { 2 };
        let mut push = [0; 3];
        push[axis] = thrust[axis];
        let mut brake = false;
        if thrust[axis] < most {
            push[axis] = (thrust[axis] + 2).min(most);
        } else if thrust[axis] > most || too_fast {
            push[axis] = 0;
            brake = true;
        }
        let (to_turn, brakes) = if axis == 1 {
            let turns = if aground { [0.0; 2] } else { upright_on_tail(&up).map(small_to_none) };
            ([turns[0], 0.0, turns[1]], [brake, going[0].abs() > 1.0 || going[2].abs() > 1.0])
        } else {
            let turns = if aground { [0.0; 2] } else { lies(&up).map(small_to_none) };
            ([turns[0], turns[1], 0.0], [going[1].abs() > 1.0, brake])
        };
        self.wants(&Orders { to_turn: Some(to_turn), throttle: Some(0), thrust: Some(push), brakes: Some(brakes) });
    }

    /// Where the ship is, from a globe's middle.
    fn from_middle(&self, of: usize) -> Vec3 {
        sub(&self.outside.lies.place, &self.outside.world.globes[of].middle)
    }
    /// AltitudeAGL, **of the ship's middle,** over the ground or the sea (daatom.cpp:4040).
    fn over_ground(&self) -> f64 {
        self.outside.world.over(&self.outside.lies.place).unwrap_or(f64::INFINITY)
    }
    /// IsInVisibleWater: some of the ship is wet, and the sea there is more than a film.
    fn in_water(&self) -> bool {
        let at = &self.outside.lies.place;
        let h = self.outside.world.here(at);
        let low = dot(at, &h.up) + self.ship.reaches(self.outside);
        h.in_atmosphere && h.sea.is_some_and(|s| low <= s && h.ground.is_none_or(|g| s - g > 0.1))
    }
    /// The safe speed at the globe the ship is at.
    fn air_speed_here(&self) -> f64 {
        match self.outside.world.rules(&self.outside.lies.place) {
            Sway::Globe(of) => air_speed(self.ship, self.outside, of),
            _ => LIGHT_FT_S,
        }
    }
}

/// What came of `round_them`.
struct Round {
    course: Vec3,
    limit: Option<f64>,
    /// There is no way they can see: they turn slowly, at 100 m/s at most.
    confused: bool,
}

/// Whether a ship at warp comes to its goal from here: it passes well within where the warp ends, or the goal lies outside the circle it can turn in. `setting`: 0 for warp 1. Only with `COMES_ROUND`.
fn can_come_round(ship: &Ship, goal: &Vec3, setting: u8, edge: f64) -> bool {
    let way = length(goal);
    if way == 0.0 {
        return true;
    }
    let ahead = goal[1] / way;
    if ahead <= 0.0 {
        return false;
    }
    let aside = (1.0 - ahead * ahead).max(0.0).sqrt();
    let ends = if edge > 0.0 { edge } else { SYSTEM_FT / 3.0 };
    let speed = f64::from(setting + 1) * WARP_FT_S;
    // `helm::turn_rate` at more than light's speed.
    let turns = f64::from(ship.works.of.turn_rate * drive_share(ship)) * 0.1;
    way * aside < ends / 2.0 || 2.0 * speed * aside <= way * turns
}

/// AuSphere::Intersect from the ship to `to` (OpenShoresMain@063e763 src/lib/math/ausphere.h:50-120): the nearer point where that line enters or leaves the ball.
fn meets(to: &Vec3, middle: &Vec3, radius: f64) -> Option<Vec3> {
    let (a, b, c) = (dot(to, to), -2.0 * dot(to, middle), dot(middle, middle) - radius * radius);
    let under = b * b - 4.0 * a * c;
    if a == 0.0 || under < 0.0 {
        return None;
    }
    [-1.0, 1.0].map(|s| (-b + s * under.sqrt()) / (2.0 * a)).into_iter().find(|u| (0.0..=1.0).contains(u)).map(|u| scale(to, u))
}

/// They leave alone what is off by less than a degree.
fn small_to_none(angle: f64) -> f64 {
    if angle.abs() < DEG2RAD { 0.0 } else { angle }
}

/// Pitch and yaw that bring the ship's bow up, by the way up in its frame (XRotation and ArcTangent_2D of it, :9750-9772).
fn upright_on_tail(up: &Vec3) -> [f64; 2] {
    let turned = |a: f64| if a < -PI { a + PI * 2.0 } else { a };
    [turned(arc_tangent(up[1], up[2])), turned(arc_tangent(up[0], up[1]) - PI / 2.0)]
}

/// ManeuverAcceleration, ft/s² (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:8202-8227): without the skew.
pub fn acceleration(ship: &Ship) -> f32 {
    ship.works.of.acceleration * drive_share(ship).min(1.0)
}
/// MaxAtmosphereSpeed (dasc.cpp:8237-8255) at a globe; light's where it has no air.
pub fn air_speed(ship: &Ship, outside: &Outside, of: usize) -> f64 {
    let air = outside.world.globes[of].air;
    if air == 0.0 {
        return LIGHT_FT_S;
    }
    let density = (f64::from(air) / 10.0) as f32;
    f64::from(((f64::from(ship.works.of.max_drag) / (0.5 * f64::from(DRAG_COEFFICIENT) * f64::from(density))) as f32).sqrt())
}
/// MaxAtmosphereThrottle (dasc.cpp:8257-8284). It asks for no planet: by a moon without air as well.
pub fn air_throttle(ship: &Ship) -> i8 {
    let share = f64::from(ship.works.of.max_drag / acceleration(ship));
    let most = (2..=10_i8).rev().find(|k| SHARES[*k as usize] <= share).unwrap_or(1);
    (most - 1).max(1)
}
/// Whether the crew get the ship off the ground: straight up they use the seventh step at most, a sixth of what the drive gives, and in thick air less. The user has the same thrust, and others beside it.
pub fn can_lift(ship: &Ship, outside: &Outside) -> bool {
    let most = if ship.works.of.lands_on_tail { 10 } else { 7 };
    f64::from(acceleration(ship)) * SHARES[air_throttle(ship).min(most) as usize] > outside.gravity
}
