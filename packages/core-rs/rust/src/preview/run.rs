// SPDX-License-Identifier: MIT
//! A run: the finalized copy, the ship made of it, the one who walks, and the clock. It holds all there is, nothing outside it is
//! changed by it, and dropping it ends it.
//!
//! **The clock.** `step` goes on by whole ticks of 10 ms, whatever the caller's timer does; each tick has exactly that length. In a tick, in this order:
//! 1. the player's tick (player.rs);
//! 2. the crew's, when theirs is due: every 33 ms of the run's time, each with 33 ms as its length (`crew::tick`);
//! 3. the ship's second, when it is due (`Ship::second`), and the bodies' own;
//!    the fight has a part in each of these three (fight/mod.rs);
//! 4. the ship's own way to its ground, when its gear has left it over or under it (settle.rs); once the stations work, the ship's flight has it instead, right after the player's tick (flight.rs).
//!
//! Whenever the ship moves, `ship_went` carries all that is outside, and everything after it in the tick has the new places.
//!
//! A tick reads what the ones before it wrote, as the client's threads mostly do; there is one order here where the game has several.
//! So the same start and the same wishes give the same walk, on every machine.
//!
//! **A second ship with a crew** (`Run::other`) has its turn after the user's in each of these, by the same functions (VESSEL.md, fight/enemy.rs).

use crate::checks::data::sys;
use super::around::{refresh, OVER_FLOOR_FT};
use super::asks::{Asks, ShipAsks, Where};
use super::body::{Body, In, Measures, Pose};
use super::camera::{camera, eye as eye_of, Camera, Spring, View, Views};
use super::character::Character;
use super::crew::{self, Crew, CrewAt, Seen};
use super::crew::list::{in_sight, row, Row};
use super::crew::places::station_of;
use super::fight::enemy;
use super::fight::{self, manned, Fight, Other, Who};
use super::figure::measures;
use super::helm::Steer;
use super::finalized::running_copy;
use super::flight::{self, Flying};
use super::vessel::{Riders, Vessel};
use super::frames::{Gone, Lies, Stayed, Step};
use super::given::{Ms, CREW_TICK_MS, PLAYER_TICK_MS};
use super::lifts::Called;
use super::light::{rooms_lit, suit_light, Fittings, Lamp, RoomLit};
use super::motion::{set_going, World};
use super::outside::{Flight, LightFrom, Outside, Setting};
use super::player::{self, You};
use super::prompts::{prompts, Prompt, Said};
use super::panels::Panels;
use super::settle::{in_the_way, Settling};
use super::ship::Ship;
use super::stations::{self, Hands, Picture, Seat, ToldStations};
use super::turning::{out_of, place, place_out_of};
use super::wish::{KeySet, Wish};
use super::works::Motion;
use super::world::World as Worlds;
use crate::build::doorway::SIDE_REACH_FT;
use crate::checks::geometry_checks::operator_loc;
use crate::checks::report::{build_ship_report, live, BuildShipReportO, ShipReport};
use crate::companion::{Companion, IdMap, InteriorLight, LinkEnd, Text};
use crate::figure::bones::{Shown, Skeleton};
use crate::figure::Outfit;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{DOOR, LIFT, ROOM_VOID};
use crate::format::parts::{Part, PartId, StateId};
use crate::geometry::leaf_frame::{leaf_frame, LeafFrame};
use crate::geometry::rasterise::{state_mesh, FUZZ};
use crate::geometry::rays::find_nearest_face;
use crate::geometry::state::DOOR_CLOSED;
use crate::geometry::voids::{is_inside_faces, tie_of, void_data};
use crate::interior::slabs::walked_now;
use crate::js::jsmath::asin;
use crate::model::mat4::Mat4;
use crate::vec3::{add, add_scaled, box_of, clamp, cross, distance, dot, length, scale, sub, Vec3};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The bodies' own second (DaCreature::IsTocker, OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:1136-1150).
const BODY_SECOND_MS: Ms = 1_000;
/// Further than this in a tick is no walk: a lift, or put back.
const JUMP_FT: f64 = 3.0;
/// Whether rooms overlap is asked in each new room, and again after this long in the same one, since it costs as much as finding the room.
const OVERLAP_AGAIN_MS: Ms = 500;
/// Air is breathable between these (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:3763).
const BREATHABLE: std::ops::RangeInclusive<f32> = 0.15..=0.85;
/// So many of the body's seconds in bad air before it is said: a step through the hull between two rooms has no air of its own and is no matter.
const BAD_AIR_S: u32 = 2;
const UP: Vec3 = [0.0, 0.0, 1.0];

/// What the user chooses before and while they walk.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Choices {
    /// Where the ship starts. Where it is now is `Outside::setting`.
    pub setting: Setting,
    /// Drydock's switch, `Power::assumed`.
    pub power_on: bool,
    pub view: View,
    /// How far off each view is, as the user left it.
    pub views: Views,
    /// Who walks: the default human, or the user's own character.
    pub body: Character,
    pub keys: KeySet,
    /// The ambient light the stars round the ship's place in the galaxy give (DaSolarSystem::StarLight, OpenShoresMain@063e763 src/lib/atom/entities/celestial/dasolarsystem.cpp:1284-1327),
    /// worked out by whoever knows the place; None until it is known.
    pub starlight: Option<f32>,
}

/// Where the user looks from as they enter, in the ship's frame.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Entry {
    pub eye: Vec3,
    /// The way the view looks: a direction, not a place.
    pub toward: Vec3,
    /// What the middle of the view meets, when it meets something.
    pub looked_at: Option<Vec3>,
    /// Never outside the ship, wherever the eye is: they start over, which is the way back for one who is lost.
    pub aboard: bool,
}

/// Where the walk began, for the line the page says it in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Began {
    /// In the room the view was in.
    Here,
    /// In the room the view looked into.
    LookedInto,
    /// At the command station, or the first station there is.
    AtStation(PartId),
    /// In the first room there is.
    FirstRoom(PartId),
    /// Outside the ship, where the view was.
    Outside,
}

/// The state and the picture after a step.
#[derive(Clone, Debug)]
pub struct Frame {
    /// The time of the last tick, and of the one before it: the page draws somewhere between.
    pub now: Ms,
    /// At the last tick and the one before, **both in the ship's frame as it lies now for one outside**: so the way between them is the way in the world. For one aboard each is in the ship's frame, which is the same thing
    /// to them. After a lift both are the same: nobody slides through the ship.
    pub camera: Camera,
    pub camera_before: Camera,
    pub body: Body,
    /// The doors and lifts whose state isn't what the last frame had; all of them in the first.
    pub doors: Vec<(PartId, StateId)>,
    pub lifts: Vec<(PartId, Text)>,
    /// The gear, in the same way.
    pub gear: Vec<(PartId, StateId)>,
    /// Whether the gear is down; None for a ship without any.
    pub gear_down: Option<bool>,
    /// The ground's height in the ship's frame, right under its origin; None where there is none near (`Outside::ground_z`).
    pub ground: Option<f64>,
    /// How the ship lies and goes, and what shows of it.
    pub flying: Flying,
    /// The world, in the first frame and when another start has put it elsewhere.
    pub world: Option<Worlds>,
    /// The rooms' light when any of it changed.
    pub rooms: Option<Vec<RoomLit>>,
    pub light: Option<Lamp>,
    /// The crew at each of their ticks since the last frame: none, one or two. The page draws them one such tick behind the eye, so always between two it has.
    pub crew: Vec<CrewAt>,
    /// The user's own body at `now`, unless they man a turret.
    pub you: Option<Seen>,
    /// The person in the crosshair.
    pub person: Option<Row>,
    /// The station they sit at, its panel, and what shows of the ship at work.
    pub stations: Picture,
    pub fight: fight::Picture,
    pub prompts: Vec<Prompt>,
    pub said: Vec<Said>,
}

pub struct Run {
    /// The user's ship and its crew.
    pub own: Vessel,
    /// The ship they fight.
    pub other: Option<Other>,
    pub fight: Fight,
    pub seat: Option<Seat>,
    pub panels: Panels,
    pub(super) told_stations: ToldStations,
    /// Where the user was then, in the ship's frame as it lies now.
    stood: Vec3,
    told_world: Option<Worlds>,
    pub choices: Choices,
    pub you: You,
    /// The user, drawn: they were put elsewhere since the last frame, and what it showed.
    jumped: bool,
    shown: Shown,
    /// The names of the lights, as the frame that has them lists them.
    pub lit: Vec<Text>,
    pub now: Ms,
    pub next_crew: Ms,
    pub next_body_second: Ms,
    pub spring: Spring,
    /// Where the body last stood in a room, for one who falls out into the air.
    pub last_aboard: Body,
    /// What the last frame said of doors and lifts (`ShipStates.changes`), and each as it was then.
    pub told: Option<u64>,
    told_doors: IdMap<StateId>,
    told_lifts: IdMap<Text>,
    told_gear: IdMap<StateId>,
    /// What the rooms' light depends on, as the last frame had it.
    told_light: Option<LightKey>,
    fittings: Fittings,
    /// Whether the ship was said to be weightless in this setting, and the rooms that were.
    told_weightless: bool,
    told_weightless_rooms: Vec<Text>,
    /// The names of rooms already said to overlap, and the room and the time that was asked last.
    told_overlaps: Vec<[Text; 2]>,
    passages: Passages,
    overlap_asked: Option<(PartId, Ms)>,
    /// The body's seconds in air nobody can breathe, on end.
    bad_air: u32,
    camera: Camera,
    camera_before: Camera,
    /// What happened since the last frame.
    pub(super) said: Vec<Said>,
    /// Where the systems and stations are for mods' displays, once somebody has asked (mod_ship.rs).
    pub(super) mod_places: Option<super::mod_ship::Places>,
}

type LightKey = (BTreeMap<Text, InteriorLight>, bool, LightFrom);

impl Run {
    /// Makes the copy and the ship, and stands the character chosen in it, in an environment suit: their eye at the view's where that is outside the ship and something carries them there
    /// (`Start::outside`), or in a room with a floor under it, else the first of `Began`'s that there is. With no room to stand in one begins outside, even to start over, and in space where the
    /// setting asked for has no place for them (`Said::NoRoom`). Refuses, in words a user can act on, a ship with no room that the view is inside of, and what `running_copy` refuses.
    pub fn enter(d: &Arc<Design>, choices: Choices, entry: &Entry) -> Result<(Run, Began, Frame), SohError> {
        Run::enter_at(d, &Companion::default(), None, choices, entry)
    }

    /// `enter` with a ship whose parts, fuel and rounds are all of one quality, as the other ship's can be (`Run::pick_target`); None for the design's minimum quality.
    /// `c` tells which of its parts join two rooms (`Passages`).
    pub fn enter_at(d: &Arc<Design>, c: &Companion, quality: Option<u8>, choices: Choices, entry: &Entry) -> Result<(Run, Began, Frame), SohError> {
        let copy = running_copy(d)?;
        let report = build_ship_report(&copy.design, &BuildShipReportO { quality: quality.map(f64::from) })?.ok_or_else(|| SohError::new("The ship's properties can't be read."))?;
        let (mut ship, extents) = Vessel::cold(&copy, &report)?;
        let lowest = ship.works.of.lowest;
        let mut outside = Outside::of(choices.setting, lowest[0]).lit_by_stars(choices.starlight);
        ship.power.assumed = choices.power_on;
        ship.works.motion = outside.rests();
        let asks = ShipAsks::new(&copy.design)?;
        let passages = Passages::of(&copy.design, c);
        let of = Arc::new(measures(&choices.body, true));

        let start = Start { copy: &copy.design, asks: &asks, ship: &ship, outside: &outside, of: &of, way: entry.toward };
        let found = start.found(entry, &report)?;
        let mut out = if entry.aboard && found.is_some() { None } else { start.outside(entry)? };
        // The air carries nobody, and a ship with no room has no place aboard to put them: space does.
        let mut instead = None;
        if found.is_none() && out.is_none() && outside.setting != Setting::Space {
            let space = Outside::of(Setting::Space, lowest[0]).lit_by_stars(choices.starlight);
            ship.works.motion = space.rests();
            out = Start { copy: &copy.design, asks: &asks, ship: &ship, outside: &space, of: &of, way: entry.toward }.outside(entry)?;
            if out.is_some() {
                instead = Some(outside.setting);
                outside = space;
            }
        }
        let crew = Crew::aboard(&copy.design, &choices.body, outside.lies.matrix())?;
        let aboard = match found {
            Some((began, at, head)) => {
                let mut body = Body::standing(of.clone(), at, 0);
                body.head = head;
                refresh(&asks, &ship, &outside, &mut body)?;
                Some((began, body))
            }
            // A bare hull can be flown round.
            None if out.is_some() => None,
            None => return Err(SohError::new("There is no room with a floor to stand on. Add a room, or start Preview from outside the ship.")),
        };
        // One who begins outside has a place aboard as well, for when nothing carries them out there anymore; with no room to stand in, it is where they began.
        let last_aboard = aboard.as_ref().map(|a| &a.1).or(out.as_ref()).cloned().ok_or_else(|| SohError::new("There is no place to begin."))?;
        let (began, body) = match (out, aboard) {
            (Some(b), _) => (Began::Outside, b),
            (None, Some(a)) => a,
            (None, None) => return Err(SohError::new("There is no place to begin.")),
        };

        let fittings = Fittings::of(&copy.design);
        let mut spring = Spring::default();
        let eye = camera(&body, choices.view, &choices.views, &mut spring, 0.0);
        let you = You::new(body.clone(), choices.keys);
        let mut run = Run {
            own: Vessel::of(copy, asks, ship, outside, crew, &report, extents)?,
            other: None,
            fight: Fight::new(),
            seat: None,
            panels: Panels::default(),
            told_stations: ToldStations::default(),
            stood: [0.0; 3],
            told_world: None,
            choices,
            you,
            jumped: true,
            shown: Shown::default(),
            lit: vec![],
            now: 0,
            next_crew: CREW_TICK_MS,
            next_body_second: BODY_SECOND_MS,
            spring,
            last_aboard,
            told: None,
            told_doors: IdMap::new(),
            told_lifts: IdMap::new(),
            told_gear: IdMap::new(),
            told_light: None,
            fittings,
            told_weightless: false,
            told_weightless_rooms: vec![],
            told_overlaps: vec![],
            passages,
            overlap_asked: None,
            bad_air: 0,
            camera: eye,
            camera_before: eye,
            said: vec![],
            mod_places: None,
        };
        match instead {
            Some(asked) => run.said.push(Said::NoRoom { asked, now: run.own.outside.setting }),
            None => run.ground_or_not(choices.setting),
        }
        run.choices.setting = run.own.outside.setting;
        let frame = run.frame()?;
        Ok((run, began, frame))
    }

    /// Goes on by one tick for each wish, and gives the picture after the last. No wish: the picture as it is.
    pub fn step(&mut self, wishes: &[Wish]) -> Result<Frame, SohError> {
        self.step_with(wishes, &Hands::default())
    }

    /// The same for one who may sit at a station: what they do at its panel comes before the ticks, and the helm's keys are held in each of them.
    pub fn step_with(&mut self, wishes: &[Wish], hands: &Hands) -> Result<Frame, SohError> {
        stations::work(self, &hands.panel)?;
        if let Some(kind) = hands.becomes {
            stations::become_station(self, kind)?;
        }
        let mut steer = hands.steer;
        for wish in wishes {
            self.tick_with(wish, &steer, hands.fire)?;
            // The mouse's way is all in the first of them, as a turn is.
            steer.stick = [0.0; 2];
        }
        self.frame()
    }

    /// One tick, in the order at the top of this file.
    pub(super) fn tick(&mut self, wish: &Wish) -> Result<(), SohError> {
        self.tick_with(wish, &Steer::default(), false)
    }

    fn tick_with(&mut self, wish: &Wish, steer: &Steer, trigger: bool) -> Result<(), SohError> {
        self.now += PLAYER_TICK_MS;
        let wish = stations::before(self, wish)?;
        let wish = &*wish;
        let was = self.you.body.parent;
        self.stood = place(&self.you.body.at);
        self.own.lay = self.own.outside.lies;

        let mut w = World { ask: &self.own.asks, ship: &mut self.own.ship, outside: &self.own.outside, now: self.now, others: Default::default() };
        // Doors and lifts are worked by a press alone.
        if !wish.does.is_empty() {
            crew::gather(&mut w, None, &mut self.own.crew.people, None)?;
        }
        player::tick(&mut w, &mut self.you, wish, &mut self.said)?;
        crew::put_back(&mut w, None, &mut self.own.crew.people)?;
        if stations::OPEN {
            stations::after(self, steer)?;
            fight::tick(self, trigger)?;
            enemy::fly(self);
        }
        // By the parent, which is what is so at the tick's end, whatever moved them.
        match (was, self.you.body.parent) {
            (In::Ship, In::World) => self.left()?,
            (In::World, In::Ship) => self.said.push(Said::BackAboard),
            _ => {}
        }

        while self.now >= self.next_crew {
            for who in [Who::Own, Who::Foe] {
                // Nobody is left on a ship that was destroyed.
                if who == Who::Foe && self.other.as_ref().is_some_and(Other::is_gone) {
                    continue;
                }
                let Run { own, other, fight, you, now, next_crew, .. } = self;
                let Some(mut m) = manned(who, own, other, fight) else { continue };
                let mut w = World { ask: m.asks, ship: m.ship, outside: m.outside, now: *now, others: Default::default() };
                crew::tick(&mut w, m.crew, Some(&mut you.body).filter(|_| who == Who::Own), &mut m.gunnery, *next_crew)?;
            }
            fight::fly(self)?;
            self.next_crew += CREW_TICK_MS;
        }

        if self.now >= self.own.ship.next_second {
            let (now, outside) = (self.now, self.own.outside);
            let air = self.own.ship.air.clone();
            let came = self.own.with_people(Some(&mut self.you.body), now, |ship, people| ship.second(people, &outside, now))?;
            if self.own.ship.air != air {
                self.own.air_changed(Some(&mut self.you.body));
            }
            // Only that it came: what else a waiting call meets was said when it was made, and would come every second.
            self.said.extend(came.into_iter().filter(|(_, what)| matches!(what, Called::Moved | Called::Opened)).map(|(lift, what)| Said::Lift(lift, what)));
            fight::second(self, Who::Own)?;
            self.own.ship.next_second = now + self.own.ship.second_ms();
        }
        enemy::tock(self)?;
        if self.now >= self.next_body_second {
            self.next_body_second += BODY_SECOND_MS;
            player::second(&mut self.you.body);
            self.own.crew.people.iter_mut().for_each(|p| player::second(&mut p.body));
            self.breathe()?;
        }
        self.find_the_ground();

        self.camera_before = self.camera;
        self.camera = camera(&self.you.body, self.choices.view, &self.choices.views, &mut self.spring, PLAYER_TICK_MS as f64 / 1000.0);
        if distance(&self.stood, &place(&self.you.body.at)) > JUMP_FT {
            self.camera_before = self.camera;
            self.jumped = true;
        }
        Ok(())
    }

    /// A tick of the ship's flight, and all that follows from it.
    pub(super) fn fly(&mut self, ms: Ms) -> Result<(), SohError> {
        let riders = Riders { you: &mut self.you.body, last_aboard: &mut self.last_aboard };
        let flew = self.own.fly(Some(riders), self.choices.starlight, ms, self.now);
        if flew.held_up {
            self.said.push(Said::HeldUp);
        }
        if let Some((step, [was, is])) = &flew.gone {
            self.seen_from_gone(&Gone { step, was: *was, is: *is });
        }
        Ok(())
    }

    /// `Vessel::went` for the user's ship: they, their last camera and place go along.
    fn ship_went(&mut self, step: &Step, told: bool) {
        let mut riders = Riders { you: &mut self.you.body, last_aboard: &mut self.last_aboard };
        let [was, is] = self.own.went(Some(&mut riders), step, told, self.now);
        self.seen_from_gone(&Gone { step, was, is });
    }

    /// The place they had and the camera they were last seen by stay in the world, for one outside.
    fn seen_from_gone(&mut self, gone: &Gone<'_>) {
        if self.you.body.parent == In::World {
            self.stood = gone.place(&self.stood);
            self.camera.at = gone.matrix(&self.camera.at);
        }
    }

    /// A tick of the ship's own way up or down to the ground after its gear moved, for as long as nobody can fly it (settle.rs). It stands level on the field then, and up is its z.
    fn find_the_ground(&mut self) {
        if stations::OPEN {
            return;
        }
        let Some(ground) = self.own.outside.ground_z.filter(|_| self.own.outside.setting == Setting::Ground) else { return };
        let lowest = self.own.lowest().unwrap_or(0.0);
        let hang = lowest - ground;
        if hang == 0.0 {
            self.own.settling = Settling::default();
            return;
        }
        let was_held = self.own.settling.held;
        let (there, extents) = (self.own.those_outside(Some(&self.you.body)), self.own.shape.extents);
        let stops = |drop: f64| extents.is_some_and(|[lo, hi]| there.iter().any(|(at, reach)| in_the_way(&lo, &hi, at, reach, &[0.0, 0.0, -drop])));
        let rise = self.own.settling.tick(hang, self.own.outside.at(&[0.0; 3]).air_density, PLAYER_TICK_MS, stops);
        if self.own.settling.held && !was_held {
            self.said.push(Said::HeldUp);
        }
        if rise == 0.0 {
            return;
        }
        self.own.ship.works.motion.moved = self.now;
        self.ship_went(&Step::moved([0.0, 0.0, rise]), false);
        // Where it stands to the bit, or it would never be done.
        if self.own.settling == Settling::default() && (hang + rise).abs() <= FUZZ {
            self.own.ship.works.motion.place[2] = -lowest;
            self.own.outside = self.own.outside.seen_from(self.own.ship.works.motion.lies());
        }
        // A fall is a move, and those aboard have their surroundings asked anew for it (OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldglobe.cpp:8405-8416). A lift isn't one
        // (ChangePosNotParent, daatom.cpp:664), and nobody outside is told of either.
        if rise < 0.0 {
            for b in std::iter::once(&mut self.you.body).chain(self.own.crew.people.iter_mut().map(|p| &mut p.body)).chain([&mut self.last_aboard]) {
                b.stale |= b.parent == In::Ship;
            }
        }
    }

    /// The ship has let go of them, and they go on outside, in the air as well: there they fall, as in the game.
    fn left(&mut self) -> Result<(), SohError> {
        let at = place(&self.you.body.at);
        let outside_hull = named_past_hull(&self.own.copy.design, self.own.asks.room_at(&self.own.ship.states, &at)?);
        let hull_void = if outside_hull.is_some() { self.own.asks.hull_void_at(&self.own.ship.states, &at)? } else { None };
        self.said.push(Said::LeftShip { into: self.own.outside.setting, outside_hull, hull_void });
        Ok(())
    }

    /// The body where it last stood aboard, still. What it carries and how tired it is stay.
    fn back_aboard(&mut self) {
        let b = &mut self.you.body;
        *b = Body { velocity: [0.0; 3], posed: self.now, stamina: b.stamina, blocked: false, stale: true, light_on: b.light_on, ..self.last_aboard.clone() };
        set_going(b, self.now);
    }

    fn breathe(&mut self) -> Result<(), SohError> {
        refresh(&self.own.asks, &self.own.ship, &self.own.outside, &mut self.you.body)?;
        // Outside, one breathes from the suit, and that says nothing of the ship.
        if self.you.body.parent == In::World || BREATHABLE.contains(&self.you.body.around.air_density) {
            self.bad_air = 0;
            return Ok(());
        }
        self.bad_air = self.bad_air.saturating_add(1);
        if self.bad_air == BAD_AIR_S {
            self.said.push(Said::NoAir);
        }
        Ok(())
    }

    /// Another setting, body, view, the power or the stars' light, while running: the ship stays as it is, doors, lifts and all. One who is outside comes back aboard when nothing carries them
    /// there anymore.
    ///
    /// `again`: the setting was chosen, so the ship goes to that start even if it is the same one; else the setting they last chose is a start long left, and nothing happens for it.
    pub fn choose(&mut self, mut choices: Choices, again: bool) -> Result<Frame, SohError> {
        // With no place aboard, nothing holds one in the air and nobody can be put back: the key's next setting instead.
        if self.last_aboard.parent == In::World && Outside::of(choices.setting, self.own.lowest()).setting == Setting::Air {
            choices.setting = Setting::Water;
            self.said.push(Said::NoRoom { asked: Setting::Air, now: Setting::Water });
        }
        let mut start = self.choices.setting;
        // By its drive: its gear lifts and lowers it as well, and those beside it stay then.
        let has_flown = self.own.ship.works.motion.drive_has_worked && self.own.ship.works.motion.place != self.own.outside.world.start;
        if again || choices.setting != start {
            self.own.outside = Outside::of(choices.setting, self.own.lowest());
            start = self.own.outside.setting;
            self.own.ship.works.motion = self.own.outside.rests();
            self.own.lay = self.own.outside.lies;
            // Nothing thrusts at a start, it isn't at warp or moored, and it has no orders: the crew would fly off with the ship just put back.
            self.own.ship.works.controls = Default::default();
            self.own.ship.works.cool_ftl();
            self.own.ship.works.moored = false;
            self.own.ship.works.mission.end();
            self.own.settling = Settling::default();
            self.own.stayed = Stayed::default();
            self.ground_or_not(choices.setting);
            self.told_weightless = false;
            self.told_weightless_rooms.clear();
            // One left behind by a ship that flew is anywhere in its frame, and that place in the new world may be in a hill.
            if self.you.body.parent == In::World && (has_flown || !self.own.outside.holds(&self.you.body)) {
                self.back_aboard();
                self.said.push(Said::BackAboard);
            }
            if has_flown {
                self.own.crew.call_aboard(self.now);
            }
            self.fight_moved();
            self.own.pull_changed(Some(&mut self.you.body), self.now);
        }
        self.own.outside = self.own.outside.lit_by_stars(choices.starlight);
        if choices.body != self.choices.body {
            let of = Arc::new(measures(&choices.body, true));
            for b in [&mut self.you.body, &mut self.last_aboard] {
                b.becomes(of.clone());
                set_going(b, self.now);
            }
            self.spring = Spring::default();
            self.jumped = true;
            self.own.crew.become_kind(&choices.body, self.now);
        }
        self.own.ship.power.assumed = choices.power_on;
        self.you.keys = choices.keys;
        if choices.view != self.choices.view {
            self.spring = Spring::default();
        }
        // The start they got, wherever the ship has flown since: another view must not put it back.
        self.choices = Choices { setting: start, ..choices };
        // The picture's two ends are one: nothing slides from the old view to the new.
        self.camera = camera(&self.you.body, choices.view, &choices.views, &mut self.spring, 0.0);
        self.camera_before = self.camera;
        self.frame()
    }

    /// The ship put elsewhere in the world it is in, at rest, for a fight (`fight::enemy::open_space`). **Its works, crew and orders stay as they are,** where another start (`choose`) ends the orders; only the course is laid anew. Whoever is outside comes back aboard, but one with no place aboard stays beside it.
    pub(super) fn put_ship(&mut self, lies: Lies) {
        let v = &mut self.own;
        let works = &mut v.ship.works;
        works.motion = Motion { attitude: lies.attitude, place: lies.place, drive_has_worked: works.motion.drive_has_worked, moved: self.now, ..Motion::default() };
        works.controls = Default::default();
        works.cool_ftl();
        works.moored = false;
        (works.mission.waypoint, works.mission.on_approach) = (None, false);
        v.outside = v.outside.seen_from(lies).where_it_is(v.hull().lowest);
        v.lay = lies;
        v.settling = Settling::default();
        v.stayed = Stayed::default();
        self.told_weightless = false;
        self.told_weightless_rooms.clear();
        if self.you.body.parent == In::World && self.last_aboard.parent == In::Ship {
            self.back_aboard();
            self.said.push(Said::BackAboard);
        }
        self.own.crew.call_aboard(self.now);
        self.own.pull_changed(Some(&mut self.you.body), self.now);
        // Nothing slides there from the old place.
        self.jumped = true;
        self.camera = camera(&self.you.body, self.choices.view, &self.choices.views, &mut self.spring, 0.0);
        self.camera_before = self.camera;
    }

    /// The next picture's eye is another than the body's, at the last tick and the one before; the body's own is back at the next tick. None: it is their own again, and nothing slides there from the other.
    pub(super) fn look_through(&mut self, eyes: Option<[Camera; 2]>) {
        match eyes {
            Some([before, now]) => (self.camera_before, self.camera) = (before, now),
            None => self.camera_before = self.camera,
        }
    }

    /// What is round the body, brought up to date.
    pub(super) fn look_round(&mut self) -> Result<(), SohError> {
        refresh(&self.own.asks, &self.own.ship, &self.own.outside, &mut self.you.body)
    }

    /// The picture now. It takes what was said, so each thing is told once.
    fn frame(&mut self) -> Result<Frame, SohError> {
        refresh(&self.own.asks, &self.own.ship, &self.own.outside, &mut self.you.body)?;
        let b = &self.you.body;
        if b.parent == In::Ship && b.room().is_some() && (!b.around.gravity || b.around.gravity_well || b.on_ground() || b.pose.is_ladder()) {
            self.last_aboard = b.clone();
        }
        self.weightless();
        self.overlap()?;
        let stations = stations::picture(self)?;
        let fight = fight::picture(self);

        let (mut doors, mut lifts, mut gear) = (vec![], vec![], vec![]);
        if self.told != Some(self.own.ship.states.changes) {
            self.told = Some(self.own.ship.states.changes);
            for (id, d) in &self.own.ship.states.doors {
                if self.told_doors.insert(*id, d.state) != Some(d.state) {
                    doors.push((*id, d.state));
                }
            }
            for (id, stop) in &self.own.ship.states.lifts {
                if self.told_lifts.get(id) != Some(stop) {
                    self.told_lifts.insert(*id, stop.clone());
                    lifts.push((*id, stop.clone()));
                }
            }
            for (id, state) in &self.own.ship.states.gear {
                if self.told_gear.insert(*id, *state) != Some(*state) {
                    gear.push((*id, *state));
                }
            }
        }
        let power = self.own.ship.power.on();
        let lit_from = self.own.outside.light_key();
        let lit_as_told = self.told_light.as_ref().is_some_and(|(l, p, o)| *l == self.own.ship.lights && *p == power && *o == lit_from);
        let rooms = if lit_as_told {
            None
        } else {
            self.told_light = Some((self.own.ship.lights.clone(), power, lit_from));
            Some(rooms_lit(&self.own.ship, &self.fittings, &self.own.outside))
        };
        if let Some(rooms) = &rooms {
            self.lit = rooms.iter().map(|r| r.room.clone()).collect();
        }
        let posed = stations::posed(self);
        let b = &self.you.body;
        let jumped = std::mem::take(&mut self.jumped);
        let you = (!stations::is_gunner(b)).then(|| {
            let bones = self.shown.next(&posed, Skeleton::of(&self.choices.body, Outfit::Suit).bones(&posed), jumped);
            Seen { at: b.at, outside: b.parent == In::World, room: crew::room_of(b), wears: Outfit::Suit, jumped, bones }
        });
        let person = in_sight(&self.own.asks, &self.own.ship.states, b, &self.own.crew.people)?.map(|i| row(i, &self.own.crew.people[i]));
        Ok(Frame {
            now: self.now,
            camera: self.camera,
            camera_before: self.camera_before,
            body: b.clone(),
            doors,
            lifts,
            gear,
            gear_down: (!self.own.ship.states.gear.is_empty()).then(|| self.own.ship.states.gear_down()),
            ground: self.own.outside.ground_z,
            flying: flight::flying(&self.own, self.now),
            world: Some(self.own.outside.world).filter(|w| self.told_world.replace(*w) != Some(*w)),
            rooms,
            light: suit_light(b),
            crew: self.own.crew.seen(),
            you,
            person,
            stations,
            fight,
            prompts: prompts(&self.own.asks, &self.own.ship, &self.own.outside, b, &self.camera, self.choices.view == View::Above)?,
            said: std::mem::take(&mut self.said),
        })
    }

    /// Says that the ship is in the air when the ground was asked for and it can't stand there.
    fn ground_or_not(&mut self, asked: Setting) {
        if asked != self.own.outside.setting {
            self.said.push(Said::NoGround);
        }
    }

    /// Says it when they begin to float, and why. Not on or beside a ladder, where nobody falls either: its own line is there.
    fn weightless(&mut self) {
        let b = &self.you.body;
        if b.parent != In::Ship || b.pose.is_ladder() {
            return;
        }
        if !b.around.gravity {
            if !std::mem::replace(&mut self.told_weightless, true) {
                let ship = &self.own.ship;
                self.said.push(match ship.works.system(sys::LIFE_SUPPORT) {
                    _ if !ship.power.gravity_module => Said::Weightless(None),
                    None => Said::LifeSupportEmpty,
                    Some(_) => Said::LifeSupportOut,
                });
            }
        } else if let (true, Where::Room { name, .. }) = (b.around.gravity_well, &b.around.place) {
            if !self.told_weightless_rooms.contains(name) {
                self.told_weightless_rooms.push(name.clone());
                self.said.push(Said::Weightless(Some(name.clone())));
            }
        }
    }

    /// Says it once a pair of names when two rooms hold the body: the game takes the first its hash gives, which can differ from run to run. Voids of one name are one room, and a room of
    /// several voids is said once with each neighbor, not once a void. A doorway's own space lies in the rooms it joins on purpose (`Passages`).
    fn overlap(&mut self) -> Result<(), SohError> {
        let b = &self.you.body;
        let at = place(&b.at);
        let Where::Room { id, .. } = &b.around.place else { return Ok(()) };
        if self.overlap_asked.is_some_and(|(room, t)| room == *id && self.now - t < OVERLAP_AGAIN_MS) {
            return Ok(());
        }
        self.overlap_asked = Some((*id, self.now));
        let here = self.own.asks.rooms_at(&self.own.ship.states, &at)?;
        for (i, (p, name)) in here.iter().enumerate() {
            for (q, other) in &here[i + 1..] {
                if name == other || self.passages.join(*p, *q, &at) || self.told_overlaps.iter().any(|[a, b]| (a == name && b == other) || (a == other && b == name)) {
                    continue;
                }
                self.told_overlaps.push([name.clone(), other.clone()]);
                self.said.push(Said::RoomsOverlap(name.clone(), other.clone()));
            }
        }
        Ok(())
    }
}

/// How far into a room the space of a doorway goes at most, from the room's edge on the door's side. Drydock's own goes 1 ft, and of some 240 in
/// players' designs all that end at their door go under 3.6 ft (measured); a void that goes further is a room of its own.
const DOORWAY_INTO_FT: f64 = 4.0;

/// The voids that are the way from one room to another. Each reaches a little into both (interior/passage.rs), so that people get across: whichever of the
/// two the game takes there, one is on the way from the one to the other, and its name, light, air and down change within a step anyway.
struct Passages {
    design: Arc<Design>,
    /// Those Drydock made for its links, with the link's other parts and the walked parts of the rooms it joins.
    of_links: IdMap<Arc<BTreeSet<PartId>>>,
    /// The other voids that are tied to a door or the gear, with the shut leaf, or the gear as it stands. The tie alone makes no doorway: a whole room can have one.
    tied: IdMap<LeafFrame>,
}

impl Passages {
    fn of(d: &Arc<Design>, c: &Companion) -> Passages {
        let mut of_links = IdMap::new();
        for (e, l) in c.rooms.iter().flat_map(|e| e.links.values().map(move |l| (e, l))) {
            let own = || l.parts.iter().filter(|p| !p.users).filter_map(|p| p.part);
            let mut joined: BTreeSet<PartId> = l.part.into_iter().chain(own()).collect();
            for end in &l.ends {
                if let LinkEnd::Room { room, .. } = end {
                    joined.extend(e.rooms.get(room).iter().flat_map(|r| walked_now(d, r)));
                }
            }
            let joined = Arc::new(joined);
            of_links.extend(own().map(|id| (id, joined.clone())));
        }
        let leaf = |p: &Part| {
            let (to, state) = tie_of(p);
            let to = d.parts.held(to)?;
            let stands = if to.ty == DOOR { DOOR_CLOSED } else { state };
            leaf_frame(state_mesh(to, stands)?, None, None, None).ok()
        };
        let tied = d.parts.iter().filter(|p| p.ty == ROOM_VOID && !of_links.contains_key(&p.id)).filter_map(|p| Some((p.id, leaf(p)?))).collect();
        Passages { design: d.clone(), of_links, tied }
    }

    /// Whether two voids share the place only because one is a way into the other, or both lead into the same room.
    fn join(&self, a: PartId, b: PartId, at: &Vec3) -> bool {
        let (p, q) = (self.of_links.get(&a), self.of_links.get(&b));
        self.doorway_into(a, b, at)
            || self.doorway_into(b, a, at)
            || p.is_some_and(|p| p.contains(&b))
            || q.is_some_and(|q| q.contains(&a))
            || p.zip(q).is_some_and(|(p, q)| !p.is_disjoint(q))
    }

    /// Whether tied void `a` is at `at` no more than a doorway's space in room `b`: straight to the door one is soon out of the room, and then soon at the door.
    fn doorway_into(&self, a: PartId, b: PartId, at: &Vec3) -> bool {
        let (Some(leaf), Some(room)) = (self.tied.get(&a), self.design.parts.held(b).and_then(void_data)) else { return false };
        let from = sub(at, &leaf.center);
        let near = [(leaf.n, leaf.thick), (leaf.t, leaf.width), (leaf.up, leaf.height)].iter().fold(leaf.center, |p, (axis, size)| add_scaled(&p, axis, clamp(dot(&from, axis), -size / 2.0, size / 2.0)));
        let way = sub(&near, at);
        let far = length(&way);
        if far < FUZZ {
            return true;
        }
        let way = scale(&way, 1.0 / far);
        // Of a lift's stops the one that holds the place. A door inside the room ends the way there.
        let out = room.all_places().iter().filter(|m| is_inside_faces(m, at)).filter_map(|m| find_nearest_face(m, at, &way)).map(|h| distance(at, &h.loc)).fold(0.0, f64::max).min(far);
        out <= DOORWAY_INTO_FT && far - out <= SIDE_REACH_FT
    }
}

/// Looks for where to stand the body as the user enters.
struct Start<'a> {
    copy: &'a Arc<Design>,
    asks: &'a ShipAsks,
    ship: &'a Ship,
    outside: &'a Outside,
    of: &'a Arc<Measures>,
    /// The way the view looks.
    way: Vec3,
}

/// The room to name to one the ship has let go of while still in it, as it reaches past the hull. A space that comes and goes with a door or the gear (a ramp's walk, a doorway) is
/// meant to, though it bears a room's name.
fn named_past_hull(d: &Design, at: Where) -> Option<Text> {
    match at {
        Where::Room { id, name } if d.parts.held(id).is_none_or(|p| tie_of(p).0 == PartId(0)) => Some(name),
        _ => None,
    }
}

/// How far back from the view's place one is put when the body has no room there: the view may be right at the hull.
const BACK_FT: [f64; 7] = [0.0, 1.0, 2.0, 3.0, 4.0, 6.0, 8.0];
/// Where going back along a hull finds no room: off it, over it first.
const OFF_HULL: [Vec3; 6] = [[0.0, 0.0, 1.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [-1.0, 0.0, 0.0]];

/// Where one is put at a station: to the right and behind of its operator, ft. A seat can be solid, so their own place comes last.
const BY_STATION_FT: [[f64; 2]; 8] = [[0.0, -2.0], [0.0, -3.0], [0.0, -4.0], [2.0, 0.0], [-2.0, 0.0], [3.0, 0.0], [-3.0, 0.0], [0.0, 0.0]];
/// How far over the operator's place the floor is looked for from: for some it lies on the floor itself.
const STATION_UP_FT: [f64; 2] = [0.5, 2.0];

/// A place to stand: the body's matrix and the tilt of its head.
type Stand = (Mat4, f32);

impl Start<'_> {
    /// The first of `Began`'s there is. A place in the hull's shape comes before one outside it, where the ship lets go of them at the first step.
    fn found(&self, entry: &Entry, report: &ShipReport) -> Result<Option<(Began, Mat4, f32)>, SohError> {
        for inside in [true, false] {
            let at = |p: &Vec3| self.stand(p, inside);
            if let Some((m, head)) = at(&entry.eye)? {
                return Ok(Some((Began::Here, m, head)));
            }
            // From what the view meets: a little before it, for a room seen into, then behind it, for a hull seen from outside.
            let far = length(&self.way);
            if let Some(met) = entry.looked_at.filter(|_| far > 0.0) {
                for ft in [-0.5, -2.0, 1.0, 2.0, 3.0, 4.0, 6.0, 8.0, 10.0] {
                    if let Some((m, head)) = at(&add_scaled(&met, &self.way, ft / far))? {
                        return Ok(Some((Began::LookedInto, m, head)));
                    }
                }
            }
            let stations = || [report.command_stations.keys(), report.crew_stations.keys()].into_iter().flatten().chain(report.transporters.keys()).chain(report.designer_stations.keys());
            // One that E takes from where they stand, of all of them; else the first there is room by.
            let mut other = None;
            for id in stations() {
                if let Some(((m, head), takes)) = self.at_station(*id, inside)? {
                    if takes {
                        return Ok(Some((Began::AtStation(*id), m, head)));
                    }
                    other = other.or(Some((Began::AtStation(*id), m, head)));
                }
            }
            if other.is_some() {
                return Ok(other);
            }
            for p in live(self.copy).filter(|p| matches!(p.ty, ROOM_VOID | LIFT)) {
                for m in void_data(p).map_or(&[][..], |v| v.all_places()) {
                    let Some(b) = box_of(m.shape.pos.view().iter()) else { continue };
                    // The middle first, then round it, since a room can be bent about its own middle.
                    for (x, y) in [(0.5, 0.5), (0.25, 0.5), (0.75, 0.5), (0.5, 0.25), (0.5, 0.75), (0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                        let share = [x, y, 0.5];
                        let q = [0, 1, 2].map(|k| b.min[k] + (b.max[k] - b.min[k]) * share[k]);
                        if !matches!(self.asks.room_at(&self.ship.states, &q)?, Where::Room { id, .. } if id == p.id) {
                            continue;
                        }
                        if let Some((m, head)) = at(&q)? {
                            return Ok(Some((Began::FirstRoom(p.id), m, head)));
                        }
                    }
                }
            }
            // Better at a station with the head in something than not in the ship.
            for id in stations() {
                let Some(loc) = self.copy.parts.held(*id).map(operator_loc).transpose()?.flatten() else { continue };
                for up in STATION_UP_FT {
                    if let Some((m, head)) = at(&[loc[0], loc[1], loc[2] + up])? {
                        return Ok(Some((Began::AtStation(*id), m, head)));
                    }
                }
            }
        }
        Ok(None)
    }

    /// Behind a station or beside it, facing the way it faces, the head level and with room: of `BY_STATION_FT` the first from which E takes the station, else the first there is. With it, whether E does.
    fn at_station(&self, id: PartId, inside: bool) -> Result<Option<(Stand, bool)>, SohError> {
        let Some(p) = self.copy.parts.held(id) else { return Ok(None) };
        let Some(loc) = operator_loc(p)? else { return Ok(None) };
        // The designer's station has no operator among the crew's: the way of the view does.
        let frame = station_of(self.copy, p)?.map(|s| s.at);
        let level = Start { way: frame.map_or(self.way, |m| out_of(&m, &[0.0, 1.0, 0.0])), ..*self };
        let mut other = None;
        for [right, ahead] in BY_STATION_FT {
            for up in STATION_UP_FT {
                let off = frame.map_or([right, ahead, up], |m| out_of(&m, &[right, ahead, up]));
                let Some((m, head)) = level.stand(&add(&loc, &off), inside)? else { continue };
                let stand = (m, if frame.is_some() { 0.0 } else { head });
                let mut b = Body::standing(self.of.clone(), stand.0, 0);
                b.head = stand.1;
                let (s, eye, middle) = (&self.ship.states, place_out_of(&b.at, &eye_of(&b)), place(&b.at));
                if !matches!(self.asks.room_at(s, &eye)?, Where::Room { .. }) || self.asks.blocked(s, &middle, &eye)?.is_some() {
                    continue;
                }
                let Where::Room { id: room, .. } = self.asks.room_at(s, &middle)? else { continue };
                if self.asks.station(s, Some(room), &middle, &[m[2], m[6], m[10]])? == Some(id) {
                    return Ok(Some((stand, true)));
                }
                other = other.or(Some((stand, false)));
            }
        }
        Ok(other)
    }

    /// The body outside the ship with its eye where the view's is, looking the same way, still: afloat in space and in the water, and on the ground on what is under that place, the ship's hull
    /// or the ground. None where the view is in a room or in the hull, where there is no room for the body, and in the air, which carries nobody.
    ///
    /// The hull's collision shape reaches 2 ft past what one sees (silhouette.rs `OBSTRUCT_MARGIN_FT`), so a view just over a roof is in it. It is told from one inside the ship by the
    /// hull's faces: nobody is put on the other side of one.
    fn outside(&self, entry: &Entry) -> Result<Option<Body>, SohError> {
        let far = length(&self.way);
        if far <= 0.0 || matches!(self.asks.room_at(&self.ship.states, &entry.eye)?, Where::Room { .. }) {
            return Ok(None);
        }
        let back = scale(&self.way, -1.0 / far);
        let off = BACK_FT.iter().skip(1).flat_map(|ft| OFF_HULL.iter().map(|way| scale(way, *ft)));
        for by in BACK_FT.iter().map(|ft| scale(&back, *ft)).chain(off) {
            let eye = add(&entry.eye, &by);
            if length(&by) > 0.0 && self.asks.sight(&self.ship.states, &entry.eye, &eye)?.is_some() {
                continue;
            }
            let b = match self.outside.ground_z {
                Some(ground) => self.on_the_ground(&eye, ground)?,
                None => self.afloat(&eye)?,
            };
            if !self.outside.holds(&b) {
                return Ok(None);
            }
            // The eye that stands on the ground isn't the view's.
            let eye = place_out_of(&b.at, &eye_of(&b));
            let middle = place(&b.at);
            if self.free(&eye)? && self.free(&middle)? && self.asks.blocked(&self.ship.states, &eye, &middle)?.is_none() {
                return Ok(Some(b));
            }
        }
        Ok(None)
    }

    /// Whether a place is in no room and not in the hull.
    fn free(&self, p: &Vec3) -> Result<bool, SohError> {
        Ok(self.asks.room_at(&self.ship.states, p)? == Where::Outside)
    }

    fn afloat(&self, eye: &Vec3) -> Result<Body, SohError> {
        if self.outside.in_atmosphere || self.outside.flight == Flight::Designer {
            // Upright with the head tilted: afloat in the designer's space, treading water, or falling into it from above.
            let mut b = self.out_there(self.turned(eye, &UP), eye, Pose::Stand);
            refresh(self.asks, self.ship, self.outside, &mut b)?;
            return Ok(if b.around.submerged { self.out_there(self.turned(eye, &UP), eye, Pose::TreadWater) } else { b });
        }
        // Adrift, the whole body lies along the look and the head isn't tilted (player.rs `turn_and_look`).
        let (level, _) = self.turned(eye, &UP);
        let ahead = scale(&self.way, 1.0 / length(&self.way));
        let x = [level[0], level[4], level[8]];
        let m = facing(eye, &x, &ahead, &cross(&x, &ahead));
        Ok(self.out_there((m, 0.0), eye, Pose::Stand))
    }

    fn on_the_ground(&self, eye: &Vec3, ground: f64) -> Result<Body, SohError> {
        let under = [eye[0], eye[1], ground];
        let hull = if eye[2] > ground { self.asks.sight(&self.ship.states, eye, &under)? } else { None };
        let feet = hull.map_or(ground, |h| h.at[2]);
        let middle = f64::from(self.of.poses[Pose::Stand as usize].middle_over_feet);
        let (at, head) = self.turned(&[eye[0], eye[1], feet + middle], &UP);
        let mut b = Body::standing(self.of.clone(), at, 0);
        b.parent = In::World;
        b.head = head;
        Ok(b)
    }

    /// A body in the world turned as `stand` is, its eye at `eye`.
    fn out_there(&self, (at, head): Stand, eye: &Vec3, pose: Pose) -> Body {
        let mut b = Body::standing(self.of.clone(), at, 0);
        b.parent = In::World;
        b.pose = pose;
        b.head = head;
        let off = out_of(&b.at, &eye_of(&b));
        for k in 0..3 {
            b.at[k * 4 + 3] = eye[k] - off[k];
        }
        b
    }

    /// The body on the floor under `p`, looking the way the view does, when `p` is in a room and nothing is between the two. `inside`: only where the ship
    /// would hold them (motion.rs `leaves_ship`).
    fn stand(&self, p: &Vec3, inside: bool) -> Result<Option<Stand>, SohError> {
        let s = &self.ship.states;
        let Where::Room { id, .. } = self.asks.room_at(s, p)? else { return Ok(None) };
        let up = self.asks.up_in(s, id, self.ship.gravity(self.outside) != 0.0, &[0.0, 0.0, 1.0])?;
        let Some(floor) = self.asks.floor(s, p, &up)? else { return Ok(None) };
        let middle = f64::from(self.of.poses[Pose::Stand as usize].middle_over_feet) + OVER_FLOOR_FT;
        let at = add_scaled(p, &up, middle - floor.height);
        if !matches!(self.asks.room_at(s, &at)?, Where::Room { .. }) || self.asks.blocked(s, p, &at)?.is_some() {
            return Ok(None);
        }
        if inside && !self.asks.in_hull(s, &at)? && self.asks.ladder(s, &at)?.is_none() {
            return Ok(None);
        }
        Ok(Some(self.turned(&at, &up)))
    }

    /// A body at `at`, upright along `up`, turned the way the view looks, and its head tilted for the rest.
    fn turned(&self, at: &Vec3, up: &Vec3) -> Stand {
        let way = length(&self.way);
        let rise = if way > 0.0 { clamp(dot(&self.way, up) / way, -1.0, 1.0) } else { 0.0 };
        // Level, along the view; for one looking straight up or down, any level way will do.
        let level = |v: &Vec3| add_scaled(v, up, -dot(v, up));
        let ahead = [self.way, [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]].iter().map(level).find(|v| length(v) > 1e-6 * way.max(1.0)).unwrap_or([0.0, 1.0, 0.0]);
        let y = scale(&ahead, 1.0 / length(&ahead));
        let x = cross(&y, up);
        let m = facing(at, &x, &y, up);
        let [lo, hi] = self.of.head_tilt.map(f64::from);
        (m, clamp(asin(rise), lo, hi) as f32)
    }
}

/// A body's matrix from its place and its three ways.
fn facing(at: &Vec3, x: &Vec3, y: &Vec3, z: &Vec3) -> Mat4 {
    [x[0], y[0], z[0], at[0], x[1], y[1], z[1], at[1], x[2], y[2], z[2], at[2], 0.0, 0.0, 0.0, 1.0]
}

/// What Preview doesn't do yet, by stage: the page has a line for each (TEXT.preview.notYet), and shows the ones that matter where the user is.
pub const NOT_YET: &[(&str, u8)] = &[("fallDamage", 0)];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::new_part::{new_part, PartGeometry};
    use crate::build::lifts::{add_lift, LiftSpec, LiftStopPlace, LiftStopSpec};
    use crate::preview::prompts::Prompt;
    use crate::model::commands::set_part_settings;
    use crate::model::settings::SettingValue;
    use crate::build::rooms::{add_room, RoomOptions, RoomSpec};
    use crate::checks::data::sys;
    use crate::format::build::box_faces;
    use crate::format::design::DesignType;
    use crate::format::new_design::new_design;
    use crate::given::TypeOrName;
    use crate::model::commands::add_part;
    use crate::preview::orders::{Listed, ShipOrder, Waypoint};
    use crate::preview::works::{ftl, Ftl, FtlPower, SysId, System};
    use crate::preview::world::{Goal, OTHER_STAR};

    /// A hull from -2 to 14 high with one room in it, its floor at 0, and the user's eye at `eye`, looking along x.
    fn run(setting: Setting, eye: Vec3) -> (Run, Began) {
        let d = new_design(DesignType::Spacecraft, None).unwrap();
        let hull = new_part(&d, &TypeOrName::Name("Hull".into()), &PartGeometry::Faces { faces: box_faces(&[-2.0, -2.0, -2.0], &[22.0, 18.0, 14.0]) }, None, &Default::default()).unwrap();
        let d = add_part(&d, &hull).unwrap().0;
        let bridge = RoomOptions { name: Some("Bridge".into()), ..RoomOptions::default() };
        let d = add_room(&d, Ok(&RoomSpec::Box { min: [0.0; 3], max: [20.0, 16.0, 12.0] }), &bridge).unwrap().design;
        let choices = Choices { setting, power_on: false, view: View::First, views: Views::default(), body: Character::DEFAULT_HUMAN, keys: KeySet::Classic, starlight: None };
        let (run, began, _) = Run::enter(&d, choices, &Entry { eye, toward: [1.0, 0.0, 0.0], looked_at: None, aboard: false }).unwrap();
        (run, began)
    }
    fn go(run: &mut Run, ticks: u32) {
        (0..ticks).for_each(|_| run.tick(&Wish::default()).unwrap());
    }

    #[test]
    fn a_ramps_walk_is_not_a_room_that_reaches_past_the_hull() {
        let d = new_design(DesignType::Spacecraft, None).unwrap();
        let cabin = RoomOptions { name: Some("Cabin".into()), ..RoomOptions::default() };
        let d = add_room(&d, Ok(&RoomSpec::Box { min: [0.0; 3], max: [20.0, 16.0, 12.0] }), &cabin).unwrap().design;
        // Any part will do for a door.
        let block = new_part(&d, &TypeOrName::Name("Hull".into()), &PartGeometry::Faces { faces: box_faces(&[30.0, 0.0, 0.0], &[34.0, 4.0, 4.0]) }, None, &Default::default()).unwrap();
        let (tied, d) = (block.id, add_part(&d, &block).unwrap().0);
        let id = d.parts.iter().find(|p| p.ty == ROOM_VOID).unwrap().id;
        let at = || Where::Room { id, name: "Cabin".into() };
        assert_eq!(named_past_hull(&d, at()), Some("Cabin".into()));
        let tie = [("assoc_part".to_owned(), SettingValue::Num(f64::from(tied.0))), ("assoc_state".to_owned(), SettingValue::Num(10.0))].into_iter().collect();
        let d = set_part_settings(&d, id, &tie).unwrap().0;
        assert_eq!(named_past_hull(&d, at()), None);
    }

    /// From above the view's middle meets no panel, and the keys of the stops still work in the car.
    #[test]
    fn a_lifts_stops_are_offered_from_above_to_whoever_is_in_the_car() {
        let d = new_design(DesignType::Spacecraft, None).unwrap();
        let hull = new_part(&d, &TypeOrName::Name("Hull".into()), &PartGeometry::Faces { faces: box_faces(&[-2.0, -2.0, -2.0], &[42.0, 18.0, 34.0]) }, None, &Default::default()).unwrap();
        let d = add_part(&d, &hull).unwrap().0;
        let bridge = RoomOptions { name: Some("Bridge".into()), ..RoomOptions::default() };
        let d = add_room(&d, Ok(&RoomSpec::Box { min: [20.0, 0.0, 0.0], max: [40.0, 16.0, 12.0] }), &bridge).unwrap().design;
        let cabin = box_faces(&[0.0, 0.0, 0.0], &[10.0, 10.0, 10.0]);
        let stop = |name: &str, z: f64| LiftStopSpec { name: name.into(), place: LiftStopPlace::Offset([0.0, 0.0, z]) };
        let d = add_lift(&d, &LiftSpec { car: cabin.clone(), room_void: cabin, stops: vec![stop("Low", 0.0), stop("High", 20.0)] }, None).unwrap().0;
        let offered = |view: View, eye: Vec3, toward: Vec3| {
            let choices = Choices { setting: Setting::Space, power_on: false, view, views: Views::default(), body: Character::DEFAULT_HUMAN, keys: KeySet::Classic, starlight: None };
            let (_, _, frame) = Run::enter(&d, choices, &Entry { eye, toward, looked_at: None, aboard: true }).unwrap();
            frame.prompts.iter().any(|p| matches!(p, Prompt::Lift { .. }))
        };
        // The car stands at the first of its stops by name (build/lifts.rs, with_stops): High.
        let (car, down) = ([5.0, 5.0, 26.0], [1.0, 0.0, -10.0]);
        assert!(offered(View::Above, car, down));
        assert!(!offered(View::Above, [30.0, 8.0, 6.0], down));
        // Through one's own eyes as before: the panel before the face, not while looking away from it.
        assert!(offered(View::First, car, [1.0, 0.0, 0.0]) && !offered(View::First, car, down));
    }

    #[test]
    fn one_who_stands_still_breathes_the_air_there_is_now() {
        let (mut run, began) = run(Setting::Space, [6.0, 8.0, 6.0]);
        assert_eq!(began, Began::Here);
        go(&mut run, 10);
        let air = |run: &Run| (run.own.ship.air[&Text::from("Bridge")], run.you.body.around.air_density);
        assert_eq!(air(&run), (100, 0.5));
        // Life support that works fills the room by 8 a second.
        run.own.ship.works.systems = vec![System { id: SysId { system: sys::LIFE_SUPPORT, which: PartId(0) }, module: 0, quality: 128, hits: 10, health: 10, health_max: 10, feeds: Some(0), overclocked: false, takes: 10 }];
        run.own.ship.works.of.capacitor_max = 100.0;
        (run.own.ship.power.capacitor, run.own.ship.power.is_new) = (50.0, false);
        run.own.ship.air.insert("Bridge".into(), 60);
        run.own.ship.next_second = run.now + PLAYER_TICK_MS;
        go(&mut run, 2);
        run.look_round().unwrap();
        assert_eq!(air(&run), (68, 0.34));
        go(&mut run, 100);
        run.look_round().unwrap();
        assert_eq!(air(&run), (76, 0.38));
    }

    /// The rows by the source's own bounds, a display tied to no room as in no air, and told only when one changes.
    #[test]
    fn a_life_support_display_reads_its_rooms_air_and_whether_life_support_works() {
        use crate::preview::panels::lower::Reading;
        let (mut run, _) = run(Setting::Space, [6.0, 8.0, 6.0]);
        run.own.ship.works.air_displays = [(PartId(7), "Bridge".into()), (PartId(8), "".into())].into();
        let mut read = |air: u8, takes: bool, charge: f32| {
            let ship = &mut run.own.ship;
            ship.works.systems = if takes { vec![System { id: SysId { system: sys::LIFE_SUPPORT, which: PartId(0) }, module: 0, quality: 128, hits: 10, health: 10, health_max: 10, feeds: Some(0), overclocked: false, takes: 10 }] } else { vec![] };
            ship.power.capacitor = charge;
            ship.air.insert("Bridge".into(), air);
            stations::picture(&mut run).unwrap().readings
        };
        for (air, row) in [(29, 0), (30, 1), (89, 1), (90, 2), (109, 2), (110, 3), (170, 3), (171, 4)] {
            assert_eq!(read(air, true, 5.0), Some(vec![Reading { display: PartId(7), column: 1, row }, Reading { display: PartId(8), column: 1, row: 0 }]).filter(|_| ![89, 109, 170].contains(&air)), "{air}");
        }
        assert_eq!(read(100, true, 0.0).unwrap()[0], Reading { display: PartId(7), column: 5, row: 2 });
        assert_eq!(read(100, false, 5.0).unwrap()[0], Reading { display: PartId(7), column: 0, row: 2 });
    }

    /// The seat blocks as a barrier does, its top under one who stood at the operator's place, and the ceiling is too low for them there.
    #[test]
    fn a_start_at_a_station_is_behind_its_seat_facing_as_it_does_and_can_take_it() {
        let d = new_design(DesignType::Spacecraft, None).unwrap();
        let with = |d: &Arc<Design>, ty: &str, geometry: PartGeometry| add_part(d, &new_part(d, &TypeOrName::Name(ty.into()), &geometry, None, &Default::default()).unwrap()).unwrap().0;
        let d = with(&d, "Hull", PartGeometry::Faces { faces: box_faces(&[-2.0, -2.0, -2.0], &[22.0, 18.0, 9.0]) });
        let bridge = RoomOptions { name: Some("Bridge".into()), ..RoomOptions::default() };
        let d = add_room(&d, Ok(&RoomSpec::Box { min: [0.0; 3], max: [20.0, 16.0, 7.0] }), &bridge).unwrap().design;
        // The operator sits on the side of +x and looks along -x.
        let d = with(&d, "StationCommand", PartGeometry::AtFacing { at: [14.0, 8.0, 3.0], facing: [-1.0, 0.0, 0.0], size: None, up: None });
        let id = d.parts.iter().last().unwrap().id;
        let seat = operator_loc(d.parts.held(id).unwrap()).unwrap().unwrap();
        let d = with(&d, "Barrier", PartGeometry::Faces { faces: box_faces(&[seat[0] - 1.0, seat[1] - 1.0, 0.0], &[seat[0] + 1.0, seat[1] + 1.0, seat[2]]) });
        let choices = Choices { setting: Setting::Space, power_on: false, view: View::First, views: Views::default(), body: Character::DEFAULT_HUMAN, keys: KeySet::Classic, starlight: None };
        let (run, began, frame) = Run::enter(&d, choices, &Entry { eye: [-90.0, 8.0, 40.0], toward: [0.0, 1.0, -1.0], looked_at: None, aboard: true }).unwrap();
        assert_eq!(began, Began::AtStation(id));
        let b = &run.you.body;
        let (at, ahead) = (place(&b.at), out_of(&b.at, &[0.0, 1.0, 0.0]));
        assert!((at[0] - (seat[0] + 2.0)).abs() < 1e-6 && (at[1] - seat[1]).abs() < 1e-6 && at[2] < 4.0, "{at:?} by {seat:?}");
        assert!(distance(&ahead, &[-1.0, 0.0, 0.0]) < 1e-6 && b.head == 0.0, "{ahead:?}");
        assert!(frame.prompts.iter().any(|p| matches!(p, Prompt::Station(p) if *p == id)), "{:?}", frame.prompts);
    }

    /// Painted when they say something else and not before: nothing in a second of peace, all of it anew with a course, and the blinking every second once the air is bad.
    #[test]
    fn a_mission_screen_is_painted_when_it_says_something_else() {
        use crate::render::library::{give_from_tree, Bundled};
        give_from_tree(Bundled::Pictures, "pictures", &["txConsole_Lower.bmp", "MissionStatus.bmp"]);
        crate::texture::font::give_panel_font(false, std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../assets/fonts/LiberationSans-Regular.ttf")).unwrap().into()).unwrap();
        let start = |screen: bool| {
            let (mut run, _) = run(Setting::Space, [6.0, 8.0, 6.0]);
            if screen {
                let d = run.own.copy.design.clone();
                let wall = new_part(&d, &TypeOrName::Name("StatusMission".into()), &PartGeometry::AtFacing { at: [19.0, 8.0, 5.0], facing: [-1.0, 0.0, 0.0], size: None, up: None }, None, &Default::default()).unwrap();
                run.own.copy.design = add_part(&d, &wall).unwrap().0;
            }
            // The start has painted once, and looked for the screens then.
            run.panels = Default::default();
            run
        };
        let mut run = start(true);
        let second = |run: &mut Run, change: &dyn Fn(&mut Run)| {
            change(run);
            run.now += 1_000;
            let p = stations::picture(run).unwrap();
            (p.lower.is_some(), p.mission)
        };
        let first = second(&mut run, &|_| ());
        assert!(first.0 && first.1.is_some());
        assert_eq!(second(&mut run, &|_| ()), (false, None));
        let to_the_other = |run: &mut Run| {
            run.own.ship.works.mission.waypoint = Some(Waypoint { to: Goal::Star(OTHER_STAR), off: [0.0; 3] });
        };
        let (lower, mission) = second(&mut run, &to_the_other);
        assert!(lower && mission.is_some() && mission != first.1);
        assert_eq!(second(&mut run, &|_| ()), (false, None));
        for _ in 0..2 {
            assert!(second(&mut run, &|run| run.own.ship.air.values_mut().for_each(|p| *p = 0)).1.is_some());
        }
        let mut without = start(false);
        let shown = second(&mut without, &|_| ());
        assert!(shown.0 && shown.1.is_none());
    }

    #[test]
    fn one_on_the_roof_is_not_in_the_ships_way_and_one_beside_it_is_asked_for() {
        let (mut roof, began) = run(Setting::Ground, [10.0, 8.0, 20.0]);
        go(&mut roof, 100);
        assert_eq!((began, roof.you.body.parent, roof.you.body.around.on_metal), (Began::Outside, In::World, true));
        assert!(roof.own.those_outside(Some(&roof.you.body)).is_empty());
        let (mut beside, _) = run(Setting::Ground, [-30.0, 8.0, 5.0]);
        go(&mut beside, 100);
        assert_eq!((beside.you.body.parent, beside.own.those_outside(Some(&beside.you.body)).len()), (In::World, 1));
    }

    #[test]
    fn a_chosen_start_ends_the_warp_and_the_mission_even_where_it_is_the_same_start() {
        let (mut run, _) = run(Setting::Space, [6.0, 8.0, 6.0]);
        for (setting, commit) in [(Setting::Space, ftl::CHARGED_BEGIN), (Setting::Ground, ftl::PRECHARGE_1)] {
            run.own.ship.works.ftl.insert(PartId(7), Ftl { power: FtlPower::On, commit, setting: 3 });
            run.own.ship.works.ftl.insert(PartId(8), Ftl { power: FtlPower::Warming, commit: 9, setting: 0 });
            let m = &mut run.own.ship.works.mission;
            m.orders = vec![Listed { id: 4, order: ShipOrder::TravelDirect(OTHER_STAR) }];
            (m.con, m.next_id, m.world) = (Some(1), 5, Some(run.own.outside.world));
            run.choose(Choices { setting, ..run.choices }, true).unwrap();
            let w = &run.own.ship.works;
            // Warm, so it needn't warm up again; one that still warms up goes on.
            assert_eq!([w.ftl[&PartId(7)], w.ftl[&PartId(8)]], [Ftl { power: FtlPower::On, commit: ftl::DORMANT, setting: 3 }, Ftl { power: FtlPower::Warming, commit: 9, setting: 0 }]);
            assert_eq!(w.mission.orders.len(), 0);
            assert_eq!((w.mission.con, w.mission.next_id), (Some(1), 5));
        }
    }

    #[test]
    fn player_body_is_shown_in_first_and_third_person_and_hidden_in_turret() {
        let (mut r, _) = run(Setting::Space, [6.0, 8.0, 6.0]);
        let first = r.frame().unwrap();
        assert!(first.you.is_some(), "player body must be emitted in View::First");
        let third = r.choose(Choices { view: View::Third, ..r.choices }, false).unwrap();
        assert!(third.you.is_some(), "player body must be emitted in View::Third");
        r.choices.view = View::First;
        r.you.body.pose = Pose::TurretSit;
        assert!(r.frame().unwrap().you.is_none(), "player body must be hidden in TurretSit");
        r.you.body.pose = Pose::TurretStand;
        assert!(r.frame().unwrap().you.is_none(), "player body must be hidden in TurretStand");
    }
}
