// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Orders to the crew. The ship's mission is a list of orders that moves the ship; unit orders move people. Here are both, the navigator's part of a mission, the part of the officer who has the con, and what they say.
//! How the ship is flown by it is pilot.rs. The words are the page's: `Word` has facts alone, and ops.ts the game's sentences.
//!
//! A line number alone is of OpenShoresMain@063e763 src/lib/atom/entities/actors/dasentient.cpp.

use super::crew::mind::{rests_ms, stand_still, Order};
use super::crew::places::{Places, Work};
use super::crew::{Crew, Goal as Bound, Person, Role, Thinking};
use super::fight;
use super::duty::{moves, user_at};
use super::fight::arms::Sort;
use super::flight::{Warns, WARP_FT_S};
use super::given::{Ms, DEG2RAD};
use super::attack::{self, Over, Watch};
use super::outside::Outside;
use super::pilot::{self, CIRCLE_FT, PARK_FT};
use super::ship::Ship;
use super::world::{Goal, Sway, World, AIR_TOP_FT, AU_FT, HOME, SYSTEM_FT};
use crate::checks::data::sys;
use crate::checks::rounds::WeaponEffect;
use crate::companion::Text;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::format::units::FEET_PER_METER;
use crate::js::jsmath::{cos, sin};
use crate::vec3::{add, distance, dot, length, scale, sub, unit_div_or_x, Vec3};
use std::collections::BTreeMap;
use std::f64::consts::PI;

/// FeetPerOrbit, 214.8 km (OpenShoresMain@063e763 src/lib/util/audef.h:1354-1362).
pub const ORBIT_FT: f64 = AU_FT / 4.0;

/// A mission order (OpenShoresMain@063e763 src/lib/global/missions/aumission.h). Stars and globes by their places in `World`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ShipOrder {
    /// GoToSystemDirect: the one order on which the crew warp.
    TravelDirect(usize),
    /// GoToOrbit, round a planet or a moon.
    Orbit(usize),
    /// GoToLand.
    LandOn(usize),
    /// Stay, without an end.
    Stay,
    /// AuMissionOrderAttack: the other ship of the fight, the only one there is (attack.rs). Refused while `fight::ENEMY` is off.
    Attack,
}

named! {
    /// CITIZEN_POSTURE (OpenShoresMain@063e763 src/lib/util/audef.h:213-220): what a crew does unasked. One for all aboard, as the officer who takes the con gives them their own (danpc.cpp:4617-4620, :6594-6598). It is in `Works::posture`.
    pub enum Posture {
        Offensive = "offensive",
        DefendSelf = "defendSelf",
        DefendArea = "defendArea",
        Berserk = "berserk",
        HoldFire = "holdFire",
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Listed {
    /// Its own for the run, never given again.
    pub id: u32,
    pub order: ShipOrder,
}

/// DeWaypoint: `off` from the middle of `to`, in the world's frame, ft. A star's has none.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Waypoint {
    pub to: Goal,
    pub off: Vec3,
}

/// Where the order that stands leads (DaVessel::MissionDestination, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:1552-1729, :10083-10365).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Destination {
    System(usize),
    /// `off` from the globe's middle, in the world's frame.
    Globe { of: usize, off: Vec3 },
}

/// AuMission, and what the crew keep in mind of it. It is in `Works::mission`.
#[derive(Clone, PartialEq, Debug)]
pub struct Mission {
    /// The first is the one that stands.
    pub orders: Vec<Listed>,
    pub active: bool,
    /// m_OrderStart: when the first came to stand.
    pub began: Ms,
    pub waypoint: Option<Waypoint>,
    /// Who has the con, by their place in `Crew::people`.
    pub con: Option<usize>,
    /// The order that stands was read out.
    pub read_out: bool,
    /// m_OnApproach: the pilot has begun to dive in to the landing place.
    pub on_approach: bool,
    /// The star whose system the ship belonged to when its drive was last cold (`belongs`).
    pub belonged: Option<usize>,
    /// **The one case in which the crew do otherwise than the game's:** Travel Direct, ordered to the system the ship belongs to, from outside `edge`. The game's navigator lays no course then (:15084-15130). Asked in three places alone:
    /// `navigate` lays the course, `AtHelm::to_waypoint` ends the warp at the planets' edge as if from another system, and `command` calls it done within `edge`. When the game's own order is mended, the field and those three go.
    pub from_own: bool,
    /// The landing place chosen for the order that stands, from the globe's middle (`landing_site`).
    pub site: Option<(usize, Vec3)>,
    /// The world all this was said in: another start is another world, and the mission is over.
    pub world: Option<World>,
    /// Of the other ship of a fight (attack.rs).
    pub watch: Watch,
    /// What each said last of what nobody says twice running (`Word::said_once`), by their place in `Crew::people`.
    said_last: BTreeMap<usize, Word>,
    /// What was said and hasn't gone to the page.
    pub said: Vec<Line>,
    pub next_id: u32,
}

impl Default for Mission {
    fn default() -> Mission {
        Mission { orders: vec![], active: true, began: 0, waypoint: None, con: None, read_out: false, on_approach: false, belonged: None, from_own: false, site: None, world: None, watch: Watch::default(), said_last: BTreeMap::new(), said: vec![], next_id: 1 }
    }
}

impl Mission {
    /// CurrentOrder of a mission that is active; None too when it is on hold (IsOnAMission).
    pub fn stands(&self) -> Option<ShipOrder> {
        self.orders.first().filter(|_| self.active).map(|l| l.order)
    }
    /// Ours: the user chose a start, the one there was too (`Run::choose`). Who has the con keeps it, and what was said still goes to the page.
    pub fn end(&mut self) {
        *self = Mission { con: self.con, next_id: self.next_id, said: std::mem::take(&mut self.said), ..Mission::default() };
    }
    /// SayNoRepeat (:2239-2255) for what is said once, and Say for the rest.
    pub fn say(&mut self, who: usize, what: Word, now: Ms) {
        if what.said_once() && self.said_last.insert(who, what.clone()).as_ref() == Some(&what) {
            return;
        }
        self.said.push(Line { at: now, who: Some(who), what });
    }
    /// What the ship itself tells its crew, by its own name (SendAtomChat with the ship's id).
    pub fn ship_says(&mut self, what: Word, now: Ms) {
        self.said.push(Line { at: now, who: None, what });
    }
}

/// Something said on the Crew channel. **All of the game's lines that can come about in Preview are here** (wave 5's notes CHAT.md have the others, and why). The game's crew say nothing of a departure, a wait, want of fuel or
/// power, an empty station or one shot out, fire, bad air and doors: neither do they here, and the mission window says what is in the way (`Lacks`).
#[derive(Clone, PartialEq, Debug)]
pub struct Line {
    pub at: Ms,
    /// By their place in `Crew::people`; None: the ship.
    pub who: Option<usize>,
    pub what: Word,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Word {
    /// The answer of the first of the group to a unit order (OpenShoresMain@063e763 src/lib/atom/entities/actors/danpc.cpp:1130-1610): by their role, and whether there are more.
    Answers { order: UnitOrder, many: bool },
    /// The officer reads the order out (:20025-20095).
    Reads(ShipOrder),
    /// The officer strikes it off (:20097-20237). `found`: false for "Destination world not here, sir."
    Done { order: ShipOrder, found: bool },
    /// The navigator: "Course laid direct to X." (:15563-15575)
    CourseDirect(usize),
    /// "Plotting course to planet X." (:16094)
    CourseTo(usize),
    /// "We are approaching the outer reaches of the destination system." (:15112)
    OuterReaches,
    /// "We are orbiting X." (:16004)
    Orbiting(usize),
    /// "We are in orbital proximity of X." (:15959)
    Near(usize),
    /// The pilot: "Warp drive engaged, warp factor 2, destination X." (:23970-23985)
    WarpOn { factor: u8, to: Option<Goal> },
    /// (:24002-24070)
    WarpOff { why: WarpOff, to: Option<Goal> },
    /// "Yellow alert! Breaking off the attack, sir.", and the other three ends (:19213-19285, :20188).
    AttackOver(Over),
    /// "Sensor contact! Tracking enemy unit X. Range is 4,200m 3 o'clock high." (:10170-10261). `high`: 1, 0 or -1 for low.
    Contact { name: String, range_m: u32, clock: u8, high: i8 },
    /// "Sensor contact lost. Scope is clear."
    ContactLost,
    /// "Enemy weapon lock-on detected!" (:10313-10353)
    LockedOn,
    /// "Enemy weapon lock signal lost."
    LockLost,
    /// Who sits at the shields: "Ship is low on fuel. Switching shields off, sir." (:13925-13953, :24207-24252)
    Shields { up: bool, why: ShieldsWhy },
    /// The ship: "Damaged by excess hull stress.", "Hull buckling due to atmospheric pressure." (`flight::strain_second`)
    Strained(Warns),
    /// The ship, of what left a bay: "Large Missile Bl Thumper away, locked on X." (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:17258-17308)
    Away { target: String, round: u16, count: u32, sort: Sort },
    /// The ship, of what a shot did: "Critical Hit X! Inflicted 120 hits of Burning damage. 40 hits of Burning damage absorbed." (OpenShoresMain@063e763 src/lib/data/core/aucommpacket.cpp:5199-5258)
    Hit { target: String, crits: u8, did: Vec<Did>, destroyed: bool },
}

impl Word {
    /// What the game says by SayNoRepeat: the officer with the con, and who is at the sensors.
    fn said_once(&self) -> bool {
        matches!(self, Word::Reads(_) | Word::Done { .. } | Word::AttackOver(_) | Word::Contact { .. } | Word::ContactLost)
    }
}

/// What one effect of a shot did, in hit points.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Did {
    pub effect: WeaponEffect,
    pub damage: f64,
    pub absorbed: f64,
}

named! {
    /// Why the shields are set (ShieldStateDesired): "Ship is low on fuel.", "Shields are inoperative.", "Captain ordered shields up at all times."
    pub enum ShieldsWhy {
        LowOnFuel = "lowOnFuel",
        Inoperative = "inoperative",
        Ordered = "ordered",
    }
}

named! {
    /// The five ways in which it is said; `announce` of DoShipDisengageFTLDrive in brackets.
    pub enum WarpOff {
        /// 1: "Switching to manoeuvre drive."
        Arrived = "arrived",
        /// 2 and 4: "Make ready for full stop."
        FullStop = "fullStop",
        /// 3: "This could get bumpy."
        TooFast = "tooFast",
        /// 5: "in proximity to destination [in X]. Plotting approach."
        Close = "close",
    }
}

/// What the user does with the mission's list (OpenShoresMain@063e763 src/lib/client/missions/AuMissionTool.cpp:228-398).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Change {
    /// It takes the place of the whole list. A mission on hold stays so, as in the game.
    New(ShipOrder),
    Add(ShipOrder),
    Delete(u32),
    Clear,
    Activate,
    Hold,
    /// The one that stands is struck off, and nobody says so.
    Complete,
}

/// CITIZEN_ORDER, the five of the Unit Orders window.
#[derive(Clone, PartialEq, Debug)]
pub enum UnitOrder {
    Stations,
    GoToRoom(Text),
    Stay,
    TakeCon,
    ReleaseCon,
}

named! {
    /// Why the order that stands isn't carried out, or not as one may think. The page has the words.
    pub enum Lacks {
        /// Nobody at the helm; the user is, and the crew's pilot waits.
        NoPilot = "noPilot",
        UserFlies = "userFlies",
        /// The order leads to another body, and nobody is at navigation: the ship stays. Or the user is, and the crew's navigator waits.
        NoNavigator = "noNavigator",
        UserNavigates = "userNavigates",
        OnHold = "onHold",
        NoFuel = "noFuel",
        NotCharged = "notCharged",
        /// The maneuver drive isn't there or gets no power.
        NoDrive = "noDrive",
        /// Travel Direct without a warp drive goes at the maneuver drive's speed; with a capacitor that can't engage it, too.
        NoWarp = "noWarp",
        WarpTooWeak = "warpTooWeak",
        /// The crew take off straight up, by a sixth of the ship's acceleration at most, and that is less than the pull here.
        TooWeakToLift = "tooWeakToLift",
        /// Orbit or Land on, far off: without warp it takes many minutes. Travel Direct first.
        Far = "far",
        /// Travel Direct to another system: the crew leave one with an officer or the user aboard alone (`crew::may_leave`).
        MayNotLeave = "mayNotLeave",
        /// Nobody has the con: no order is read out or struck off by itself.
        NoCon = "noCon",
        /// Attack, and there is no other ship.
        NoTarget = "noTarget",
        /// Attack, and one of the two ships is in a globe's sway: the pilot holds (`Quarry::in_open_space`).
        ByAPlanet = "byAPlanet",
    }
}

/// The way to the next waypoint, for the lower display's Dest and ETE and the head-up display's time to arrive.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Arrives {
    pub to: Goal,
    /// The game writes "Nav Point" for a place by a globe, and a system's name for a system (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:15560-15610).
    pub nav_point: bool,
    /// In another system than the ship: Dest is blue then.
    pub elsewhere: bool,
    /// The way by the speed, rounded up; 0 at rest, and nothing is shown for that (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:18222-18235).
    pub seconds: u32,
}

// ------------------------------------------------------------------ where things are

/// The star whose system the ship belongs to: the nearest, but while an FTL drive is hot the one it was in before (`Mission::belonged`).
pub fn belongs(ship: &Ship, outside: &Outside) -> usize {
    ship.works.mission.belonged.unwrap_or_else(|| outside.world.star_of(&outside.lies.place))
}

/// ActualRadius: how far the outermost planet of a star is from it (OpenShoresMain@063e763 src/lib/atom/entities/celestial/dasolarsystem.cpp:5884-5920).
pub(super) fn radius_of_system(world: &World, star: usize) -> f64 {
    let s = &world.stars[star];
    world.globes.iter().filter(|g| g.star == star).map(|g| distance(&g.middle, &s.middle)).fold(s.radius * 2.2, f64::max)
}
/// Within this of its star Travel Direct's warp ends: the outermost planet's distance and two orbits, 430 km (:6792-6795).
pub fn edge(world: &World, star: usize) -> f64 {
    radius_of_system(world, star) + ORBIT_FT * 2.0
}
/// How far the ship is from a star's middle.
fn from_star(outside: &Outside, star: usize) -> f64 {
    distance(&outside.lies.place, &outside.world.stars[star].middle)
}
/// The globe whose zone the ship is in (FindParentPlanetInEnv).
pub(super) fn at_globe(outside: &Outside) -> Option<usize> {
    match outside.world.rules(&outside.lies.place) {
        Sway::Globe(k) => Some(k),
        _ => None,
    }
}
/// The star of the system a course leads to.
pub(super) fn star_at(world: &World, to: Goal) -> usize {
    match to {
        Goal::Star(k) => k,
        Goal::Globe(k) => world.globes[k].star,
        Goal::Start => world.globes[HOME].star,
    }
}

/// None too for a globe of another system: "Destination world not here."
pub fn destination(ship: &mut Ship, outside: &Outside) -> Option<Destination> {
    let order = ship.works.mission.stands()?;
    let of = match order {
        // Attack leads to a ship: `attack::quarry` has where it is.
        ShipOrder::Stay | ShipOrder::Attack => return None,
        ShipOrder::TravelDirect(k) => return Some(Destination::System(k)),
        ShipOrder::Orbit(k) | ShipOrder::LandOn(k) => k,
    };
    let g = &outside.world.globes[of];
    if g.star != belongs(ship, outside) {
        return None;
    }
    let from = sub(&outside.lies.place, &g.middle);
    let away = length(&from);
    let up = unit_div_or_x(&from);
    let air_ends = g.radius + AIR_TOP_FT;
    if at_globe(outside) != Some(of) {
        // From afar both are an orbit, so that the globe itself is never in the way (davessel.cpp:10122-10142).
        return Some(Destination::Globe { of, off: scale(&up, air_ends + CIRCLE_FT) });
    }
    let off = if order == ShipOrder::Orbit(of) {
        // FindOrbitSpawnLoc's nearest, or here where it is near enough (:10298-10350).
        let high = air_ends + PARK_FT;
        if (away - high).abs() < NEAR_ENOUGH_FT { from } else { scale(&up, high) }
    } else {
        match ship.works.mission.site.filter(|(on, _)| *on == of) {
            Some((_, at)) => at,
            None => {
                let at = landing_site(&outside.world, of, ship.works.of.rough_radius, ship.gear_takes()).unwrap_or(from);
                ship.works.mission.site = Some((of, at));
                at
            }
        }
    };
    Some(Destination::Globe { of, off })
}
/// An orbit counts within 100 m (davessel.cpp:10298-10350).
const NEAR_ENOUGH_FT: f64 = 100.0 * FEET_PER_METER;

/// Where to land on a globe, from its middle: level, dry and in daylight (RandomLandingSite, OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldll.cpp:3880-3935; ResourceZoneLandingSite, daworldglobe.cpp:15197-15330 beside it). None where all is sea.
///
/// One site for each of the globe's zones, side by side round it: the first found from the zone's middle outward, two degrees at a time, that is less than 5 degrees off level, else the flattest. Of these the brightest now.
///
/// **On the game's land that isn't enough** (ours; the game asks for the slope alone): a place may face up in the middle of a slope that a large hull reaches far into. So of those less than 5 degrees off it is the first whose ground differs by no more than `takes` under a ship that reaches `reach` ft (`World::uneven`), else the least
/// uneven. A zone is given up after so many places, as all this is asked in one thought.
pub fn landing_site(world: &World, of: usize, reach: f64, takes: f64) -> Option<Vec3> {
    /// Level places whose unevenness is asked, at nine heights each, and dry places at all, at four.
    const MOST_LEVEL: u32 = 64;
    const MOST_DRY: u32 = 400;
    let g = &world.globes[of];
    // ResourceZones, by the radius in units of 100 m.
    let zones = match (g.radius / FEET_PER_METER / 100.0).round() as u32 {
        100.. => 4,
        50.. => 3,
        30.. => 2,
        _ => 1,
    };
    let arc = PI / f64::from(zones);
    // PolarLatitude: where there is a sea there is ice from here on.
    let polar = PI / 2.0 * if g.sea { 0.8 } else { 1.0 };
    let steps = |to: f64| (0..90).map(|k| f64::from(2 * k + 1) * DEG2RAD).take_while(move |a| *a < to);
    let place = |lon: f64, lat: f64| -> Option<(Vec3, f64)> {
        let own = [cos(lat) * cos(lon), cos(lat) * sin(lon), sin(lat)];
        let m = &g.own;
        // Back by the turn's other way round.
        let way: Vec3 = std::array::from_fn(|k| m[k] * own[0] + m[k + 4] * own[1] + m[k + 8] * own[2]);
        let high = world.heights(of, &way).0;
        if high < 1.0 {
            return None;
        }
        let at = scale(&way, g.radius + high);
        Some((at, dot(&world.normal(&add(&g.middle, &at)), &way)))
    };
    let level = cos(5.0 * DEG2RAD);
    let in_zone = |zone: u32| -> Option<Vec3> {
        let middle = f64::from(zone) / f64::from(zones) * PI * 2.0 - PI + arc;
        let mut best: Option<(Vec3, f64)> = None;
        let mut least: Option<(Vec3, f64)> = None;
        let [mut dry, mut flat] = [0; 2];
        'zone: for lat in steps(polar) {
            for lon in steps(arc) {
                for (x, y) in [(lon, lat), (lon, -lat), (-lon, lat), (-lon, -lat)] {
                    let Some(found) = place(middle + x, y) else { continue };
                    if found.1 > level {
                        let differs = if g.terrain.is_some() { world.uneven(&add(&g.middle, &found.0), reach).unwrap_or(0.0) } else { 0.0 };
                        if differs <= takes {
                            return Some(found.0);
                        }
                        if least.is_none_or(|b| differs < b.1) {
                            least = Some((found.0, differs));
                        }
                        flat += 1;
                    } else if best.is_none_or(|b| found.1 > b.1) {
                        best = Some(found);
                    }
                    dry += 1;
                    if g.terrain.is_some() && (flat == MOST_LEVEL || dry == MOST_DRY) {
                        break 'zone;
                    }
                }
            }
        }
        least.or(best).map(|b| b.0)
    };
    let bright = |at: &Vec3| dot(&unit_div_or_x(at), &unit_div_or_x(&sub(&world.stars[g.star].middle, &add(&g.middle, at)))).max(0.0);
    let mut best: Option<(Vec3, f64)> = None;
    for at in (0..zones).filter_map(in_zone) {
        let light = bright(&at);
        if best.is_none_or(|b| light > b.1) {
            best = Some((at, light));
        }
    }
    best.map(|b| b.0)
}

/// **The one value for the lower display's Dest and ETE and for the head-up display.** None without a waypoint.
pub fn arrives(ship: &Ship, outside: &Outside) -> Option<Arrives> {
    let to = ship.works.mission.waypoint?;
    let w = &outside.world;
    let way = distance(&add(&w.place_of(to.to), &to.off), &outside.lies.place);
    let speed = length(&ship.works.motion.speed);
    Some(Arrives {
        to: to.to,
        nav_point: matches!(to.to, Goal::Globe(_)),
        elsewhere: star_at(w, to.to) != belongs(ship, outside),
        // A cast to a whole number keeps to what there is of them.
        seconds: if speed > 0.0 { (way / speed).ceil() as u32 } else { 0 },
    })
}

/// Who of the crew is where, for what an order's end and a hold set off (IsNavigatorMannedByAI and the like).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
struct Mans {
    helm: bool,
    navigation: bool,
    engineering: bool,
}
impl Mans {
    fn of(crew: &dyn Fn(Work) -> bool) -> Mans {
        Mans { helm: crew(Work::Helm), navigation: crew(Work::Navigator), engineering: crew(Work::Engineer) }
    }
}
fn seated(people: &[Person], places: &Places, work: Work) -> bool {
    people.iter().filter_map(|p| p.wants.seat).filter_map(|id| places.station(id)).any(|s| s.work == work)
}

/// What keeps the crew from the order that stands. Without one, what would keep them from any: a course to another body, warp and a take-off among them. Then it doesn't say how far off something is.
pub fn lacks(ship: &Ship, outside: &Outside, places: &Places, people: &[Person], user_aboard: bool) -> Result<Vec<Lacks>, SohError> {
    let (w, m) = (&ship.works, &ship.works.mission);
    let mut out = vec![];
    let order = m.orders.first().map(|l| l.order);
    let place = &outside.lies.place;
    let here = belongs(ship, outside);
    // To which body it leads, away from the one the ship is at, and how far; and whether it leads up from where the ship is.
    let (leaves, far) = match order {
        None => (true, false),
        Some(ShipOrder::Stay | ShipOrder::Attack) => (false, false),
        Some(ShipOrder::TravelDirect(k)) => (here != k || from_star(outside, k) >= edge(&outside.world, k), false),
        Some(ShipOrder::Orbit(k) | ShipOrder::LandOn(k)) => {
            let g = &outside.world.globes[k];
            (at_globe(outside) != Some(k), g.star != here || distance(place, &g.middle) >= WARPS_FROM_FT)
        }
    };
    if !m.active {
        out.push(Lacks::OnHold);
    }
    if user_at(ship, places, Work::Helm) {
        out.push(Lacks::UserFlies);
    } else if !seated(people, places, Work::Helm) {
        out.push(Lacks::NoPilot);
    }
    // A course that is laid is flown with nobody at navigation as well.
    let laid = m.waypoint.is_some_and(|p| match order {
        Some(ShipOrder::TravelDirect(k)) => p.to == Goal::Star(k),
        Some(ShipOrder::Orbit(k) | ShipOrder::LandOn(k)) => p.to == Goal::Globe(k),
        Some(ShipOrder::Stay | ShipOrder::Attack) | None => false,
    });
    if leaves && !laid {
        if user_at(ship, places, Work::Navigator) {
            out.push(Lacks::UserNavigates);
        } else if !seated(people, places, Work::Navigator) {
            out.push(Lacks::NoNavigator);
        }
    }
    if order != Some(ShipOrder::Stay) {
        if w.fuel <= 0.0 && (!w.of.solar || w.of.rocket) {
            out.push(Lacks::NoFuel);
        } else if !ship.power.on() {
            out.push(Lacks::NotCharged);
        }
        if w.takes(sys::MANEUVER_DRIVE) == 0 {
            out.push(Lacks::NoDrive);
        } else if outside.in_atmosphere && (leaves || matches!(order, Some(ShipOrder::Orbit(_))) || ship.on_ground(outside)) && !pilot::can_lift(ship, outside) {
            out.push(Lacks::TooWeakToLift);
        }
    }
    if leaves && matches!(order, None | Some(ShipOrder::TravelDirect(_))) {
        match w.of.warp {
            None => out.push(Lacks::NoWarp),
            Some(id) if !ship.ftl_has_units(id) => out.push(Lacks::NoWarp),
            Some(id) if w.of.ftl_most.get(&id).is_none_or(|most| *most == u8::MAX) => out.push(Lacks::WarpTooWeak),
            _ => {}
        }
    }
    if far {
        out.push(Lacks::Far);
    }
    if matches!(order, Some(ShipOrder::TravelDirect(k)) if k != here) && !user_aboard && !people.iter().any(|p| p.role == Role::Officer) {
        out.push(Lacks::MayNotLeave);
    }
    if m.con.is_none() {
        out.push(Lacks::NoCon);
    }
    Ok(out)
}
/// Ten seconds at warp 1, 8,900 km: from here on the crew warp (:6805).
pub(super) const WARPS_FROM_FT: f64 = WARP_FT_S * 10.0;

// ------------------------------------------------------------------ who does what

/// At each thought of anybody, and before the mission is asked or changed: `Mission::belonged`, and another world ends the mission.
pub fn keep_up(ship: &mut Ship, outside: &Outside) {
    let hot = ship.any_ftl_hot();
    let m = &mut ship.works.mission;
    if m.world != Some(outside.world) {
        if m.world.is_some() {
            m.end();
        }
        m.world = Some(outside.world);
    }
    if !hot || m.belonged.is_none() {
        m.belonged = Some(outside.world.star_of(&outside.lies.place));
    }
}

/// The user works the list.
pub fn change(ship: &mut Ship, outside: &Outside, crew: &Crew, change: &Change, now: Ms) -> Result<(), SohError> {
    if !fight::ENEMY && matches!(change, Change::New(ShipOrder::Attack) | Change::Add(ShipOrder::Attack)) {
        return Err(SohError::arg("there is no order to attack yet"));
    }
    keep_up(ship, outside);
    let mans = Mans::of(&|work| seated(&crew.people, &crew.places, work));
    let user = [Work::Helm, Work::Navigator].map(|work| user_at(ship, &crew.places, work));
    let was = ship.works.mission.orders.first().copied();
    let m = &mut ship.works.mission;
    let mut anew = false;
    match change {
        Change::New(order) => {
            m.orders.clear();
            m.append(*order);
        }
        Change::Add(order) => m.append(*order),
        Change::Delete(id) => m.orders.retain(|l| l.id != *id),
        Change::Clear => m.orders.clear(),
        Change::Activate => {
            anew = !m.active;
            m.active = true;
        }
        Change::Hold => {
            m.active = false;
            // MissionSetActive (davessel.h:3065-3080).
            if mans.navigation && !user[1] {
                m.waypoint = None;
            }
            if mans.helm && !user[0] {
                ship.works.controls.throttle = 0;
            }
        }
        Change::Complete => {
            strike_off(ship, outside, mans, now);
            return Ok(());
        }
    }
    if anew || was != ship.works.mission.orders.first().copied() {
        comes_to_stand(ship, outside, was.map(|l| l.order), mans, now);
    }
    Ok(())
}

impl Mission {
    fn append(&mut self, order: ShipOrder) {
        self.orders.push(Listed { id: self.next_id, order });
        self.next_id += 1;
    }
}

/// MissionOrderComplete (davessel.cpp:1843-1865): the first goes, and with it its course.
fn strike_off(ship: &mut Ship, outside: &Outside, mans: Mans, now: Ms) {
    let m = &mut ship.works.mission;
    if m.orders.is_empty() {
        return;
    }
    let was = m.orders.remove(0).order;
    if was != ShipOrder::Stay && mans.navigation {
        m.waypoint = None;
    }
    comes_to_stand(ship, outside, Some(was), mans, now);
}

/// MissionOrderChanged (davessel.cpp:1729-1782): another order is the first now, or none.
fn comes_to_stand(ship: &mut Ship, outside: &Outside, was: Option<ShipOrder>, mans: Mans, now: Ms) {
    let own = belongs(ship, outside);
    let m = &mut ship.works.mission;
    (m.began, m.read_out, m.on_approach, m.site) = (now, false, false, None);
    let travels = |o: Option<ShipOrder>| matches!(o, Some(ShipOrder::TravelDirect(_)));
    let is = m.orders.first().map(|l| l.order);
    m.from_own = is == Some(ShipOrder::TravelDirect(own)) && from_star(outside, own) >= edge(&outside.world, own);
    if travels(was) && !travels(is) && mans.engineering && ship.any_ftl_hot() {
        // TurnAllFTLDrivesOff: the engineer lets no warp drive stay hot.
        let all: Vec<PartId> = ship.works.ftl.keys().copied().collect();
        all.into_iter().for_each(|id| ship.turn_ftl(id, false, now));
    }
}

/// The user orders some of the crew, `who` by their places in `Crew::people` (TakeOrder, OpenShoresMain@063e763 src/lib/atom/entities/actors/danpc.cpp:1130-1610; SetOrder, :10381-10427). The first of them answers.
///
/// All they had in mind goes, but for an officer told to take or release the con, who does that first. Passengers told to man stations stay where they are.
pub fn order_units(ship: &mut Ship, outside: &Outside, crew: &mut Crew, who: &[usize], order: &UnitOrder, now: Ms) -> Result<(), SohError> {
    keep_up(ship, outside);
    let Crew { people, places, dice, .. } = crew;
    let Some(first) = who.first() else { return Ok(()) };
    // All places before anybody has an order: one who finds none, which the dice can do in a narrow room, goes to another's, and with none at all nothing changes.
    let mut places_there = vec![];
    if let UnitOrder::GoToRoom(room) = order {
        let thrown = who.iter().map(|_| places.place_in(room, dice)).collect::<Result<Vec<_>, _>>()?;
        let any = thrown.iter().flatten().next().copied().ok_or_else(|| SohError::arg("there is no place to stand in that room"))?;
        places_there = thrown.into_iter().map(|at| at.unwrap_or(any)).collect();
    }
    for (n, &i) in who.iter().enumerate() {
        let p = &mut people[i];
        let wants = match order {
            UnitOrder::Stations if p.role == Role::Passenger => Order::Stay,
            UnitOrder::Stations => Order::Station,
            UnitOrder::GoToRoom(room) => Order::GoTo { to: Bound::Room(room.clone()), at: places_there[n], exactly: false },
            UnitOrder::Stay => Order::Stay,
            UnitOrder::TakeCon => Order::TakeCon,
            UnitOrder::ReleaseCon => Order::ReleaseCon,
        };
        if p.role == Role::Officer && matches!(order, UnitOrder::TakeCon | UnitOrder::ReleaseCon) {
            p.wants.first(wants, now);
        } else {
            p.wants.set(wants, now);
        }
        p.feet.forget(now);
        if matches!(p.wants.now(), Some(Order::Stay)) {
            stand_still(p, now);
        }
        // Outside a thought nobody else says when they think again.
        p.wants.think_at = now + rests_ms(p);
    }
    ship.works.mission.say(*first, Word::Answers { order: order.clone(), many: who.len() > 1 }, now);
    Ok(())
}

/// OperateNavigatorConsole with a mission on (:14890-16598): lays the course and clears it. duty.rs `navigator` calls it, with nobody else at navigation, and then idles.
///
/// **So long as an order to travel stands, a ship that isn't there has a course, or gets one at the next thought.** That is what brings one home whose warp ended somewhere on the way.
pub fn navigate(t: &mut Thinking<'_, '_>) {
    lay_or_clear(t.w.ship, t.w.outside, t.who, t.w.now);
}
fn lay_or_clear(ship: &mut Ship, outside: &Outside, who: usize, now: Ms) {
    let to = destination(ship, outside);
    let own = belongs(ship, outside);
    let order = ship.works.mission.stands();
    let m = &mut ship.works.mission;
    match to {
        None => m.waypoint = None,
        // :15084-15130, and :15140-15575 for another system.
        Some(Destination::System(k)) => {
            let away = from_star(outside, k);
            let there = own == k;
            if m.waypoint.is_some_and(|p| p.to != Goal::Star(k)) {
                // Another is laid at the next thought.
                m.waypoint = None;
            } else if m.waypoint.is_some() {
                if there && away < edge(&outside.world, k) - ORBIT_FT {
                    m.waypoint = None;
                    m.say(who, Word::OuterReaches, now);
                }
            } else {
                // One who was flown past halfway by hand, or whose course was cleared on the way, is as far out in the system they are bound for as one who was ordered back to it. The officer would never call it done there, and the game's navigator never lay a course.
                m.from_own |= there && away >= SYSTEM_FT / 2.0;
                if !there || (m.from_own && away >= edge(&outside.world, k)) {
                    m.waypoint = Some(Waypoint { to: Goal::Star(k), off: [0.0; 3] });
                    m.say(who, Word::CourseDirect(k), now);
                }
            }
        }
        // :15919-16094.
        Some(Destination::Globe { of, .. }) if at_globe(outside) == Some(of) => {
            if m.waypoint.is_none() {
                return;
            }
            let g = &outside.world.globes[of];
            if outside.in_atmosphere {
                m.waypoint = None;
            } else if order != Some(ShipOrder::Orbit(of)) {
                m.waypoint = None;
                m.say(who, Word::Near(of), now);
            } else if distance(&outside.lies.place, &g.middle) < g.radius + AIR_TOP_FT + CIRCLE_FT + 1_000.0 * FEET_PER_METER {
                m.waypoint = None;
                m.say(who, Word::Orbiting(of), now);
            }
        }
        Some(Destination::Globe { of, off }) => match m.waypoint {
            None => {
                m.waypoint = Some(Waypoint { to: Goal::Globe(of), off });
                m.say(who, Word::CourseTo(of), now);
            }
            Some(p) if p.to != Goal::Globe(of) => m.waypoint = None,
            // The place creeps as the ship goes on. Laid anew at once, or the pilot would stop and go.
            Some(p) if distance(&p.off, &off) > 100.0 => m.waypoint = Some(Waypoint { to: Goal::Globe(of), off }),
            Some(_) => {}
        },
    }
}

/// CommandShip (:18333-20004), for the officer who has the con, at each thought of theirs with `Order::Station`, seated or not. mind.rs `station` calls it.
pub fn command(t: &mut Thinking<'_, '_>) {
    let user = t.w.ship.user_at;
    let mans = Mans::of(&|work| t.taken.seated.iter().filter(|id| Some(**id) != user).filter_map(|id| t.places.station(*id)).any(|s| s.work == work));
    let (outside, now) = (t.w.outside, t.w.now);
    let g = &*t.gunnery;
    let may_hunt = read_and_strike(t.w.ship, outside, t.who, mans, now, |ship| attack::over(g, ship, outside, now));
    if fight::ENEMY && may_hunt && attack::hunt(t) {
        attack_first(t.w.ship, outside, mans, now);
    }
}
/// `over`: whether an order to attack is, by the other ship. True when they have the con and nothing keeps them from an order of their own: none is struck off at this thought, and the one that stands isn't new.
fn read_and_strike(ship: &mut Ship, outside: &Outside, who: usize, mans: Mans, now: Ms, over: impl FnOnce(&Ship) -> Option<Over>) -> bool {
    let m = &mut ship.works.mission;
    if m.con != Some(who) {
        return false;
    }
    let Some(order) = m.stands() else { return true };
    // IsReadyToStartMissionOrder (:20008): a second or two for each of the five ranks that one of rank 1 lacks.
    let waits_s = if matches!(order, ShipOrder::Stay | ShipOrder::Attack) { 5 } else { 10 };
    if now.saturating_sub(m.began) / 1000 < waits_s {
        return false;
    }
    if !m.read_out {
        m.read_out = true;
        m.say(who, Word::Reads(order), now);
    }
    let done = if order == ShipOrder::Attack { over(ship).map(Word::AttackOver) } else { is_done(ship, outside, order).map(|found| Word::Done { order, found }) };
    let Some(word) = done else { return true };
    ship.works.mission.say(who, word, now);
    strike_off(ship, outside, mans, now);
    false
}

/// AuSDShipMissionAttack (:440-458): the officer puts the order to attack before all others. A course that was laid stays until the navigator clears it, and the pilot flies it until then.
///
/// With an empty list on hold the game goes back to the hold after it; here the mission stays on, as an empty list holds nothing.
fn attack_first(ship: &mut Ship, outside: &Outside, mans: Mans, now: Ms) {
    let m = &mut ship.works.mission;
    let was = m.stands();
    m.active = true;
    let id = m.next_id;
    m.next_id += 1;
    m.orders.insert(0, Listed { id, order: ShipOrder::Attack });
    comes_to_stand(ship, outside, was, mans, now);
}

/// What an order to attack lacks: `there` is where the other ship is, None for one that isn't there or was destroyed. The rest is in `lacks`, which knows of no fight.
pub fn attack_lacks(ship: &Ship, world: &World, there: Option<Vec3>) -> Option<Lacks> {
    if ship.works.mission.orders.first().is_none_or(|l| l.order != ShipOrder::Attack) {
        return None;
    }
    let Some(there) = there else { return Some(Lacks::NoTarget) };
    [there, ship.works.motion.place].iter().any(|at| matches!(world.rules(at), Sway::Globe(_))).then_some(Lacks::ByAPlanet)
}

/// Whether the order that stands is carried out; `Some(false)`: it can't be, as the globe isn't in this system.
fn is_done(ship: &mut Ship, outside: &Outside, order: ShipOrder) -> Option<bool> {
    let on = match order {
        // Attack is asked with the other ship at hand, by `command` and not here (`attack::over`).
        ShipOrder::Stay | ShipOrder::Attack => return None,
        // :19160-19195.
        ShipOrder::TravelDirect(k) => {
            if belongs(ship, outside) != k {
                return None;
            }
            let (away, cold, edge) = (from_star(outside, k), !ship.any_ftl_hot(), edge(&outside.world, k));
            let done = if ship.works.mission.from_own { cold && away < edge } else { away < SYSTEM_FT / 2.0 && (cold || away < edge - ORBIT_FT) };
            return done.then_some(true);
        }
        ShipOrder::Orbit(k) | ShipOrder::LandOn(k) => k,
    };
    if destination(ship, outside).is_none() {
        return Some(false);
    }
    if moves(&ship.works.motion) || ship.works.mission.waypoint.is_some() || at_globe(outside) != Some(on) {
        return None;
    }
    let g = &outside.world.globes[on];
    let done = if order == ShipOrder::Orbit(on) {
        !outside.in_atmosphere && (distance(&outside.lies.place, &g.middle) - (g.radius + AIR_TOP_FT + PARK_FT)).abs() < NEAR_ENOUGH_FT
    } else {
        outside.in_atmosphere && ship.on_ground(outside) && outside.water_depth_ft <= 0.0
    };
    done.then_some(true)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::checks::data::cid;
    use crate::preview::flight::{self, Hull};
    use crate::preview::given::{CREW_TICK_MS, PLAYER_TICK_MS};
    use crate::preview::outside::Setting;
    use crate::preview::pilot::{AtHelm, COMES_ROUND};
    use crate::preview::ship::Power;
    use crate::preview::states::ShipStates;
    use crate::preview::works::{Drive, Figures, Ftl, FtlPower, Pilot, SysId, System, Works};
    use crate::preview::world::{HOME_STAR, MOON, OTHER, OTHER_STAR, PARSEC_FT};
    use crate::vec3::{add_scaled, unit_div};

    const WARP: PartId = PartId(7);
    pub(in crate::preview) const HULL: Hull = Hull { lowest: -10.0, extents: None, lands_on_tail: false, max_drag: 640.0, unstreamlined: false, mass_lbs: 200_000.0, density: 100.0, hits: 4_000, structure_hits: 1_000 };
    const MANS: Mans = Mans { helm: true, navigation: true, engineering: true };
    const MINUTE: Ms = 60_000;

    /// 100 m/s² and a warp 9 drive the capacitor can engage at its most.
    fn ship(outside: &Outside) -> Ship {
        let system = |place: usize, system: u8, which: PartId, module: u16| System { id: SysId { system, which }, module, quality: 128, hits: 100, health: 100, health_max: 100, feeds: Some(place), overclocked: false, takes: 100 };
        let of = Figures {
            capacitor_max: 1_000.0,
            fuel_max: 1_000.0,
            plant_hits: 5,
            warp: Some(WARP),
            ftl_units: 4.0,
            ftl_base: 5.0,
            ftl_most: [(WARP, 8)].into(),
            acceleration: 328.0,
            turn_rate: 0.23,
            max_drag: HULL.max_drag,
            rough_radius: 60.0,
            lowest: [Some(HULL.lowest); 2],
            ..Figures::default()
        };
        let mut works = Works {
            systems: vec![system(0, sys::MANEUVER_DRIVE, PartId(0), cid::GRAVITY_DRIVE_MODULE), system(1, sys::FTL_DRIVE, WARP, cid::WARP9_FTL_DRIVE_MODULE)],
            fuel: 1_000.0,
            ftl: [(WARP, Ftl::default())].into(),
            of,
            ..Works::none()
        };
        works.motion = outside.rests();
        works.controls.pilot = Pilot::Crew(0);
        works.mission.con = Some(2);
        let power = Power { capacitor: 1_000.0, plant_on: true, is_new: false, assumed: true, life_support: true, gravity_module: true };
        Ship { states: ShipStates::default(), lifts: vec![], calls: vec![], lifts_moved: 0, lights: Default::default(), air: Default::default(), power, works, user_at: None, user_as: None, mass: 90_000.0, next_second: 1_000 }
    }
    pub(in crate::preview) fn ship_order(order: ShipOrder) -> Listed {
        Listed { id: 1, order }
    }
    /// In space, at a place of the world, lying as at the start.
    pub(in crate::preview) fn put(at: impl Fn(&World) -> Vec3) -> (Ship, Outside) {
        let o = Outside::of(Setting::Space, None);
        let mut s = ship(&o);
        s.works.motion.place = at(&o.world);
        let o = o.seen_from(s.works.motion.lies()).where_it_is(HULL.lowest);
        (s, o)
    }
    fn give(s: &mut Ship, o: &Outside, order: ShipOrder, now: Ms) {
        keep_up(s, o);
        let was = s.works.mission.orders.first().map(|l| l.order);
        s.works.mission.orders.clear();
        s.works.mission.append(order);
        comes_to_stand(s, o, was, MANS, now);
    }
    /// The ship with its pilot, its navigator and an officer, until the order that stands is struck off. How long it took; None when it isn't done by then.
    fn carried_out(s: &mut Ship, o: &mut Outside, now: &mut Ms, by: Ms) -> Option<Ms> {
        carried_out_by(s, o, now, by, COMES_ROUND)
    }
    fn carried_out_by(s: &mut Ship, o: &mut Outside, now: &mut Ms, by: Ms, comes_round: bool) -> Option<Ms> {
        let (from, mut crew, mut pilot, mut others) = (*now, *now, *now, *now);
        while *now - from < by {
            *now += PLAYER_TICK_MS;
            let flown = flight::tick(s, o, &HULL, &|_| false, PLAYER_TICK_MS, *now);
            s.works.motion.go(&flown.step);
            *o = o.seen_from(s.works.motion.lies()).where_it_is(HULL.lowest);
            if *now >= crew + CREW_TICK_MS {
                crew += CREW_TICK_MS;
                if crew >= others {
                    others = crew + 4_000;
                    keep_up(s, o);
                    lay_or_clear(s, o, 1, *now);
                    read_and_strike(s, o, 2, MANS, *now, |_| None);
                    if s.works.mission.orders.is_empty() {
                        return Some(*now - from);
                    }
                }
                if crew >= pilot {
                    let thinks_ms = if s.works.motion.at_rest { 3_301 } else { 141 };
                    pilot = crew + thinks_ms;
                    keep_up(s, o);
                    AtHelm { ship: s, outside: o, quarry: None, who: 0, left_handed: false, may_leave: true, thinks_ms, now: *now, comes_round }.fly();
                }
            }
            if *now >= s.next_second {
                s.next_second += 1_000;
                crate::preview::works::second(s, o, *now).unwrap();
            }
        }
        None
    }
    fn arrives_at(s: &mut Ship, o: &mut Outside, now: &mut Ms, star: usize, by: Ms) {
        give(s, o, ShipOrder::TravelDirect(star), *now);
        let took = carried_out(s, o, now, by);
        let far = from_star(o, star) / edge(&o.world, star);
        assert!(took.is_some() && far < 1.0 && !s.any_ftl_hot(), "to {star}: {took:?}, {far} of the way to the edge, {:?}", s.works.mission);
    }

    #[test]
    fn travel_direct_goes_there_and_back_between_the_systems() {
        let (mut s, mut o) = put(|w| w.start);
        let mut now = 0;
        arrives_at(&mut s, &mut o, &mut now, OTHER_STAR, 15 * MINUTE);
        assert_eq!(belongs(&s, &o), OTHER_STAR);
        arrives_at(&mut s, &mut o, &mut now, HOME_STAR, 15 * MINUTE);
        assert_eq!(belongs(&s, &o), HOME_STAR);
    }

    #[test]
    fn from_far_out_in_their_own_system_they_come_back_as_from_another() {
        const KM: f64 = 1_000.0 * FEET_PER_METER;
        let toward = |w: &World| unit_div(&sub(&w.stars[OTHER_STAR].middle, &w.stars[HOME_STAR].middle));
        for far in [10_000.0 * KM, 50_000.0 * KM, -10_000.0 * KM, -50_000.0 * KM, PARSEC_FT * 0.499] {
            let (mut s, mut o) = put(|w| add_scaled(&w.stars[HOME_STAR].middle, &toward(w), far));
            let mut now = 0;
            give(&mut s, &o, ShipOrder::TravelDirect(HOME_STAR), now);
            assert!(s.works.mission.from_own, "{far}");
            arrives_at(&mut s, &mut o, &mut now, HOME_STAR, 15 * MINUTE);
        }
        // Past halfway it is the other system, and the game's own rule.
        let (mut s, mut o) = put(|w| add_scaled(&w.stars[HOME_STAR].middle, &toward(w), PARSEC_FT * 0.501));
        let mut now = 0;
        give(&mut s, &o, ShipOrder::TravelDirect(HOME_STAR), now);
        assert!(!s.works.mission.from_own);
        arrives_at(&mut s, &mut o, &mut now, HOME_STAR, 15 * MINUTE);
    }

    /// Flown past halfway by hand, or stopped there: the ship belongs to the system it is bound for, and no course is laid.
    #[test]
    fn one_who_lost_their_course_on_the_way_gets_it_again() {
        let (mut s, mut o) = put(|w| w.start);
        let mut now = 0;
        give(&mut s, &o, ShipOrder::TravelDirect(OTHER_STAR), now);
        assert!(carried_out(&mut s, &mut o, &mut now, 1_000).is_none());
        let (a, b) = (o.world.stars[HOME_STAR].middle, o.world.stars[OTHER_STAR].middle);
        s.works.motion = crate::preview::works::Motion { drive_has_worked: true, ..crate::preview::works::Motion::resting(add_scaled(&a, &sub(&b, &a), 0.7)) };
        s.works.mission.waypoint = None;
        o = o.seen_from(s.works.motion.lies());
        assert!(carried_out(&mut s, &mut o, &mut now, 15 * MINUTE).is_some_and(|_| from_star(&o, OTHER_STAR) < edge(&o.world, OTHER_STAR)));
    }

    /// From orbit on the far side, with a warm drive: the planet stands in the way, and they turn aside for it. With our rule they come home; how the game's does here is printed, as nobody has measured it: it may circle.
    #[test]
    fn a_planet_in_the_way_sends_nobody_astray_at_warp() {
        let took = [true, false].map(|comes_round| {
            let (mut s, mut o) = put(|w| {
                let (g, home) = (&w.globes[OTHER], w.stars[HOME_STAR].middle);
                add_scaled(&g.middle, &unit_div(&sub(&home, &g.middle)), -(g.radius + AIR_TOP_FT + PARK_FT))
            });
            s.works.drive = Drive::On;
            s.works.ftl.insert(WARP, Ftl { power: FtlPower::On, ..Ftl::default() });
            let mut now = 0;
            give(&mut s, &o, ShipOrder::TravelDirect(HOME_STAR), now);
            let took = carried_out_by(&mut s, &mut o, &mut now, 30 * MINUTE, comes_round);
            println!("ours {comes_round}: {took:?} ms, {} parsecs from home", from_star(&o, HOME_STAR) / PARSEC_FT);
            took
        });
        let ours = took[0].expect("home by our rule");
        assert!(took[1].is_none_or(|game| ours <= game + MINUTE), "{took:?}");
    }

    #[test]
    fn they_orbit_and_land_and_the_officer_strikes_it_off() {
        let (mut s, mut o) = put(|w| w.start);
        let mut now = 0;
        for order in [ShipOrder::Orbit(MOON), ShipOrder::LandOn(MOON), ShipOrder::Orbit(HOME), ShipOrder::LandOn(HOME), ShipOrder::Orbit(HOME)] {
            give(&mut s, &o, order, now);
            assert!(carried_out(&mut s, &mut o, &mut now, 20 * MINUTE).is_some(), "{order:?}: {:?} {:?}", s.works.mission, o.setting);
        }
        give(&mut s, &o, ShipOrder::Orbit(OTHER), now);
        assert!(carried_out(&mut s, &mut o, &mut now, MINUTE).is_some());
        assert_eq!(s.works.mission.said.last().map(|l| l.what.clone()), Some(Word::Done { order: ShipOrder::Orbit(OTHER), found: false }));
    }

    /// What was said since the last call, and by whom: 0 is the pilot, 1 the navigator, 2 the officer.
    fn told(s: &mut Ship) -> Vec<(Option<usize>, Word)> {
        std::mem::take(&mut s.works.mission.said).into_iter().map(|l| (l.who, l.what)).collect()
    }
    fn reads_to_done(order: ShipOrder, between: &[(usize, Word)]) -> Vec<(Option<usize>, Word)> {
        [(2, Word::Reads(order))].iter().chain(between).cloned().chain([(2, Word::Done { order, found: true })]).map(|(who, w)| (Some(who), w)).collect()
    }

    #[test]
    fn a_mission_to_the_moon_and_back_is_told_from_the_order_to_the_arrival() {
        let (mut s, mut o) = put(|w| w.start);
        let mut now = 0;
        for (order, between) in [
            (ShipOrder::Orbit(HOME), vec![]),
            (ShipOrder::LandOn(MOON), vec![(1, Word::CourseTo(MOON)), (1, Word::Near(MOON))]),
            (ShipOrder::Orbit(HOME), vec![(1, Word::CourseTo(HOME)), (1, Word::Orbiting(HOME))]),
            (ShipOrder::LandOn(HOME), vec![]),
        ] {
            give(&mut s, &o, order, now);
            assert!(carried_out(&mut s, &mut o, &mut now, 20 * MINUTE).is_some(), "{order:?}");
            let mut told = told(&mut s);
            // Who thinks first says it first: the course may be laid before the order is read out.
            told.sort_by_key(|(_, w)| !matches!(w, Word::Reads(_)));
            assert_eq!(told, reads_to_done(order, &between), "{order:?}");
        }
    }

    #[test]
    fn a_mission_to_the_other_star_is_told_with_its_warp() {
        let (mut s, mut o) = put(|w| w.start);
        let mut now = 0;
        arrives_at(&mut s, &mut o, &mut now, OTHER_STAR, 15 * MINUTE);
        let told = told(&mut s);
        let at = |is: &dyn Fn(&Word) -> bool| told.iter().position(|(_, w)| is(w)).unwrap_or_else(|| panic!("{told:?}"));
        let order = [
            at(&|w| *w == Word::CourseDirect(OTHER_STAR)),
            at(&|w| matches!(w, Word::WarpOn { to: Some(Goal::Star(OTHER_STAR)), .. })),
            at(&|w| matches!(w, Word::WarpOff { .. })),
            at(&|w| *w == Word::Done { order: ShipOrder::TravelDirect(OTHER_STAR), found: true }),
        ];
        assert!(order.is_sorted(), "{told:?}");
    }

    /// The game says nothing of what keeps a ship: the order is read out, and that is all there is to hear.
    #[test]
    fn a_ship_without_a_working_drive_is_ordered_off_and_no_arrival_is_told() {
        let (mut s, mut o) = put(|w| w.start);
        s.works.systems[0].takes = 0;
        let mut now = 0;
        give(&mut s, &o, ShipOrder::LandOn(MOON), now);
        assert!(carried_out(&mut s, &mut o, &mut now, 3 * MINUTE).is_none());
        let mut said = told(&mut s);
        said.sort_by_key(|(_, w)| !matches!(w, Word::Reads(_)));
        assert_eq!(said, [(Some(2), Word::Reads(ShipOrder::LandOn(MOON))), (Some(1), Word::CourseTo(MOON))]);
        // A world of another system is given up at once, and that they do say.
        give(&mut s, &o, ShipOrder::LandOn(OTHER), now);
        assert!(carried_out(&mut s, &mut o, &mut now, MINUTE).is_some());
        assert_eq!(told(&mut s).last(), Some(&(Some(2), Word::Done { order: ShipOrder::LandOn(OTHER), found: false })));
    }

    #[test]
    fn who_says_the_same_twice_running_is_heard_once() {
        let mut m = Mission::default();
        for word in [Word::ContactLost, Word::ContactLost, Word::LockedOn, Word::LockedOn] {
            m.say(3, word, 0);
        }
        m.say(4, Word::ContactLost, 0);
        assert_eq!(m.said.iter().map(|l| (l.who, l.what == Word::ContactLost)).collect::<Vec<_>>(), [(Some(3), true), (Some(3), false), (Some(3), false), (Some(4), true)]);
    }

    #[test]
    fn a_site_is_dry_and_level_and_in_the_sun() {
        let w = World::of(Setting::Space, 0.0);
        for of in [HOME, MOON, OTHER] {
            let at = landing_site(&w, of, 100.0, 10.0).expect("a site");
            let place = add(&w.globes[of].middle, &at);
            let under = w.landing_under(&add_scaled(&place, &unit_div(&at), 10.0)).expect("ground");
            assert!(!under.on_water && dot(&under.normal, &under.up) > 0.99, "{under:?}");
            assert!(dot(&w.to_sun(&place), &under.up) > 0.0);
        }
    }

    #[test]
    fn the_officers_attack_goes_before_the_other_orders_and_they_come_back_after_it() {
        let (mut s, o) = put(|w| w.start);
        give(&mut s, &o, ShipOrder::Stay, 0);
        attack_first(&mut s, &o, MANS, 1_000);
        // Five seconds before they say a word of it.
        assert!(!read_and_strike(&mut s, &o, 2, MANS, 5_900, |_| Some(Over::Yellow)) && s.works.mission.said.is_empty());
        assert!(read_and_strike(&mut s, &o, 2, MANS, 6_000, |_| None));
        assert!(!read_and_strike(&mut s, &o, 2, MANS, 7_000, |_| Some(Over::Yellow)));
        let said: Vec<_> = s.works.mission.said.iter().map(|l| l.what.clone()).collect();
        assert_eq!(said, [Word::Reads(ShipOrder::Attack), Word::AttackOver(Over::Yellow)]);
        assert_eq!(s.works.mission.stands(), Some(ShipOrder::Stay));
    }

    #[test]
    fn a_hold_clears_the_course_and_another_world_the_mission() {
        let (mut s, o) = put(|w| w.start);
        give(&mut s, &o, ShipOrder::Orbit(MOON), 0);
        lay_or_clear(&mut s, &o, 1, 0);
        assert_eq!(s.works.mission.waypoint.map(|p| p.to), Some(Goal::Globe(MOON)));
        let waits = arrives(&s, &o).expect("a course");
        assert_eq!((waits.nav_point, waits.elsewhere, waits.seconds), (true, false, 0));
        keep_up(&mut s, &Outside::of(Setting::Air, None));
        assert_eq!((s.works.mission.orders.len(), s.works.mission.waypoint, s.works.mission.con), (0, None, Some(2)));
    }
}
