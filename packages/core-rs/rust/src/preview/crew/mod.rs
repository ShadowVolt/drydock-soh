// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The crew: a person at every berth, who thinks and walks by the game's rules. CREW.md, one folder up, has the decisions.
//!
//! **The clock** (`tick`): every 33 ms of the run, after the player's tick. In berth order each body moves, then turns (DaAtom::Tick, then DaSentient::Tick, OpenShoresMain@063e763
//! src/lib/atom/entities/actors/dasentient.cpp:2089-2108); when all have, those whose time has come think, in the same order (Tock, :23464).

pub mod board;
pub mod dice;
pub mod list;
pub mod mind;
pub mod names;
pub mod places;
pub mod route;
pub mod walk;

use super::around::refresh;
use super::asks::Where;
use super::body::{Body, In};
use super::character::Character;
use super::doors::Aboard;
use super::fight::Gunnery;
use super::figure::crew_measures;
use super::forces::Mind;
use super::given::{Ms, CREW_TICK_MS};
use super::lifts::Called;
use super::motion::{self, set_going, Moved, World};
use super::ship::Ship;
use super::turning::place;
use crate::companion::Text;
use crate::figure::bones::{turned_in_seat, Posed, Shown, Skeleton};
use crate::figure::{Bone, Outfit};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::model::mat4::Mat4;
use crate::vec3::Vec3;
use dice::Dice;
use mind::{Order, Wants};
use places::{closest_free, Places, Turns};
use route::Ways;
use std::collections::VecDeque;
use std::sync::Arc;
use walk::Feet;

named! {
    pub enum Role { Officer = "officer", Crew = "crew", Troop = "troop", Passenger = "passenger" }
}

#[derive(Clone, Debug)]
pub struct Person {
    pub body: Body,
    pub role: Role,
    /// From 1, among those of the role, in berth order.
    pub number: u32,
    pub named: names::Named,
    pub berth: PartId,
    pub wears: Outfit,
    pub skeleton: Arc<Skeleton>,
    pub wants: Wants,
    pub feet: Feet,
    pub log: Vec<Told>,
    /// Put elsewhere since the last picture (a lift, a seat): nothing is drawn between.
    pub jumped: bool,
    pub shown: Shown,
}

/// Where they are bound.
#[derive(Clone, PartialEq, Debug)]
pub enum Goal {
    Station(PartId),
    Bunk(PartId),
    Room(Text),
    Door(PartId),
}

/// Each way the game's code gives up or waits, never guessed from one who stands still.
#[derive(Clone, PartialEq, Debug)]
pub enum Trouble {
    Stuck { on: Option<PartId>, at: Vec3 },
    /// `near`: the path or part the search ended at.
    NoWay { to: Goal, near: Option<PartId> },
    LiftWaits(PartId),
    LiftFailed(PartId, Called),
    DoorShut(PartId),
    TooLong { to: Goal },
    StationTaken(PartId),
    NoStation,
    LeftShip,
}

/// A trouble, however often it came.
#[derive(Clone, PartialEq, Debug)]
pub struct Told {
    pub what: Trouble,
    pub first: Ms,
    pub last: Ms,
    pub times: u32,
    /// They got past it.
    pub over: bool,
}

impl Person {
    pub fn meets(&mut self, what: Trouble, now: Ms) {
        let same = |t: &Told| match (&t.what, &what) {
            (Trouble::Stuck { on: a, .. }, Trouble::Stuck { on: b, .. }) => a == b,
            (a, b) => a == b,
        };
        match self.log.iter_mut().find(|t| same(t)) {
            Some(t) => *t = Told { what, first: t.first, last: now, times: t.times + 1, over: false },
            None => self.log.push(Told { what, first: now, last: now, times: 1, over: false }),
        }
    }
    /// They sit, or came a joint further.
    pub fn is_past_it(&mut self) {
        self.log.iter_mut().for_each(|t| t.over = true);
    }
}

/// Everyone aboard but the one whose turn it is, as doors and lifts see them.
#[derive(Default)]
pub struct Others {
    pub aboard: Vec<Aboard>,
    /// By the same place: the number in `Crew::people`, None for the user.
    who: Vec<Option<usize>>,
}

impl World<'_> {
    /// Does what may move those aboard (`call_lift`, `press_door`) for `b`, who comes first, with all the others.
    pub fn with_everyone<R>(&mut self, b: &mut Body, f: impl FnOnce(&mut Ship, &mut [Aboard]) -> Result<R, SohError>) -> Result<R, SohError> {
        refresh(self.ask, self.ship, self.outside, b)?;
        let mut all = std::mem::take(&mut self.others.aboard);
        let me = b.parent == In::Ship;
        if me {
            all.insert(0, Aboard::of(b));
        }
        let out = f(self.ship, &mut all);
        if me {
            all.remove(0).carry(b, self.now);
        }
        self.others.aboard = all;
        out
    }
}

/// Fills `w.others`. `you`: None when it is the user's turn.
pub fn gather(w: &mut World<'_>, you: Option<&mut Body>, people: &mut [Person], but: Option<usize>) -> Result<(), SohError> {
    w.others = Others::default();
    let crew = people.iter_mut().enumerate().filter(|(i, _)| Some(*i) != but).map(|(i, p)| (Some(i), &mut p.body));
    for (who, b) in you.into_iter().map(|b| (None, b)).chain(crew).filter(|(_, b)| b.parent == In::Ship) {
        refresh(w.ask, w.ship, w.outside, b)?;
        w.others.aboard.push(Aboard::of(b));
        w.others.who.push(who);
    }
    Ok(())
}

/// Those a lift took along are where it took them, and the crew among them hear of it.
pub fn put_back(w: &mut World<'_>, mut you: Option<&mut Body>, people: &mut [Person]) -> Result<(), SohError> {
    let Others { aboard, who } = std::mem::take(&mut w.others);
    for (a, who) in aboard.iter().zip(who) {
        match who {
            None => {
                if let Some(b) = you.as_deref_mut() {
                    a.carry(b, w.now);
                }
            }
            Some(i) => {
                if a.carry(&mut people[i].body, w.now) {
                    people[i].jumped = true;
                    walk::carried(w, &mut people[i])?;
                }
            }
        }
    }
    Ok(())
}

/// The stations the others sit at, and those they are on their way to.
#[derive(Default)]
pub struct Taken {
    /// In berth order; the first `ahead` of them are of those before the one who thinks. Of several at one kind of station the first has the duty.
    /// The user's seat is the last: nobody takes it, and the user has none of the crew's duties.
    pub seated: Vec<PartId>,
    pub ahead: usize,
    pub bound: Vec<PartId>,
}

/// What one has at hand who thinks.
pub struct Thinking<'t, 'w> {
    /// Their place in `Crew::people`.
    pub who: usize,
    pub w: &'t mut World<'w>,
    pub dice: &'t mut Dice,
    pub places: &'t Places,
    pub ways: &'t mut Ways,
    pub taken: &'t Taken,
    /// The ship has an officer (HasFirstOfficer).
    pub officers: bool,
    /// For who fires, and who locks on.
    pub gunnery: &'t mut Gunnery<'w>,
}

/// IsOkToLeaveSolarSystem (:17844-17863): the crew leave a system only with an officer or the user aboard.
pub(super) fn may_leave(t: &Thinking<'_, '_>) -> bool {
    t.w.others.who.contains(&None) || t.officers
}

/// A person at the end of a tick, before the bones are worked out.
#[derive(Clone, Debug)]
struct Stood {
    at: Mat4,
    outside: bool,
    room: Option<Text>,
    posed: Posed,
    jumped: bool,
}
/// The same, to be drawn.
#[derive(Clone, Debug)]
pub struct Seen {
    /// In the ship's frame as it lay then.
    pub at: Mat4,
    /// Not aboard: they stand in the world, and the page draws them between two moments there.
    pub outside: bool,
    /// Whose light falls on them; None outside every room.
    pub room: Option<Text>,
    pub wears: Outfit,
    pub jumped: bool,
    pub bones: Vec<Bone>,
}
/// The whole crew at one of their ticks, in the order of `Crew::people`, which never changes. `now` is when the tick was due, so that they go on evenly.
#[derive(Clone, Debug)]
pub struct CrewAt {
    pub now: Ms,
    /// How the ship lay then (`Lies::matrix`).
    pub ship: Mat4,
    pub people: Vec<Seen>,
}
/// A frame has at most the last so many ticks.
const TICKS_KEPT: usize = 2;

pub struct Crew {
    pub people: Vec<Person>,
    pub dice: Dice,
    pub places: Places,
    pub ways: Ways,
    stood: VecDeque<(Ms, Mat4, Vec<Stood>)>,
    /// Nobody draws them: the other ship's, whose people aren't seen through its windows.
    pub unseen: bool,
}

pub fn posed(b: &Body, now: Ms) -> Posed {
    Posed { pose: b.pose, seconds: now as f64 / 1000.0, burden: b.of.speed_mod, head: b.head, turn: 0.0 }
}
pub fn room_of(b: &Body) -> Option<Text> {
    match &b.around.place {
        Where::Room { name, .. } => Some(name.clone()),
        _ => None,
    }
}

impl Crew {
    /// `ship`: how it lies (`Lies::matrix`).
    pub fn aboard(copy: &Arc<Design>, who: &Character, ship: Mat4) -> Result<Crew, SohError> {
        let mut crew = Crew::boarded(copy, Places::of(copy)?, who, Dice::seeded(1))?;
        crew.stand(0, ship);
        Ok(crew)
    }
    /// A crew nobody draws, with dice of its own. **Its passengers stay away:** they do nothing for the ship, and would only walk about unseen.
    pub fn unseen(copy: &Arc<Design>, dice: Dice) -> Result<Crew, SohError> {
        let mut places = Places::of(copy)?;
        places.berths.retain(|b| b.role != Role::Passenger);
        // Of the default stature, so that a fight doesn't go by whom the user walks as.
        Ok(Crew { unseen: true, ..Crew::boarded(copy, places, &Character::DEFAULT_HUMAN, dice)? })
    }
    fn boarded(copy: &Arc<Design>, places: Places, who: &Character, mut dice: Dice) -> Result<Crew, SohError> {
        let people = board::board(&places, who, &mut dice)?;
        Ok(Crew { people, dice, places, ways: Ways::new(copy), stood: VecDeque::new(), unseen: false })
    }

    /// All of them at their stations at once, from their berths, as those of a new ship with no person aboard (OkToTeleportToStation, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:3505-3515): each takes the nearest free one (`mind::station`),
    /// in the order in which they would have thought for the first time. Who finds none stays at their berth. What they were at before is forgotten.
    pub fn at_stations(&mut self, now: Ms) {
        let Crew { people, places, .. } = self;
        let mut order: Vec<usize> = (0..people.len()).filter(|i| people[*i].role != Role::Passenger).collect();
        order.sort_by_key(|i| people[*i].wants.acuity);
        for i in &order {
            let p = &mut people[*i];
            places.stand_at_berth(p, now);
            p.feet.forget(now);
            p.wants.set(Order::Station, now);
            p.jumped = true;
        }
        let mut taken = Taken::default();
        for i in order {
            let p = &mut people[i];
            if let Some(s) = closest_free(&places.stations, p.role, &place(&p.body.at), &taken, &|_| true) {
                mind::sit(p, s, now);
                taken.seated.push(s.part);
            }
            p.wants.think_at = now + mind::rests_ms(p);
        }
    }

    fn stand(&mut self, now: Ms, ship: Mat4) {
        let places = &self.places;
        let stood = |p: &mut Person| {
            // In a seat that doesn't turn one looks round with the head alone.
            let still = p.wants.seat.and_then(|id| places.station(id)).filter(|s| s.turns == Turns::Not);
            let posed = Posed { turn: still.map_or(0.0, |s| turned_in_seat(&p.body.at, &s.at)), ..posed(&p.body, now) };
            Stood { at: p.body.at, outside: p.body.parent == In::World, room: room_of(&p.body), posed, jumped: std::mem::take(&mut p.jumped) }
        };
        let mut all: Vec<Stood> = self.people.iter_mut().map(stood).collect();
        if self.stood.len() == TICKS_KEPT {
            // What was put elsewhere in a tick nobody sees is so in the next.
            if let Some((.., gone)) = self.stood.pop_front() {
                let next = self.stood.front_mut().map_or(&mut all, |x| &mut x.2);
                next.iter_mut().zip(gone).for_each(|(a, b)| a.jumped |= b.jumped);
            }
        }
        self.stood.push_back((now, ship, all));
    }

    /// The ticks since the last call, for a frame. The bones are worked out here, so a walk played at once costs none.
    pub fn seen(&mut self) -> Vec<CrewAt> {
        let people = &mut self.people;
        let one = |p: &mut Person, s: Stood| {
            let bones = p.shown.next(&s.posed, p.skeleton.bones(&s.posed), s.jumped);
            Seen { at: s.at, outside: s.outside, room: s.room, wears: p.wears, jumped: s.jumped, bones }
        };
        self.stood.drain(..).map(|(now, ship, all)| CrewAt { now, ship, people: people.iter_mut().zip(all).map(|(p, s)| one(p, s)).collect() }).collect()
    }

    /// Those outside are back at their berths: the ship they left was put somewhere else.
    pub fn call_aboard(&mut self, now: Ms) {
        for p in self.people.iter_mut().filter(|p| p.body.parent == In::World) {
            self.places.stand_at_berth(p, now);
            p.feet.forget(now);
            p.jumped = true;
        }
    }

    /// The user walks in another body, and the crew are of their kind. Who sits is seated anew.
    pub fn become_kind(&mut self, who: &Character, now: Ms) {
        for p in &mut self.people {
            p.skeleton = Arc::new(Skeleton::of(who, p.wears));
            p.body.becomes(Arc::new(crew_measures(who, p.wears)));
            p.jumped = true;
            match p.wants.seat.and_then(|id| self.places.station(id)) {
                Some(s) => p.body.at = s.taken_by(&p.body.of),
                None => set_going(&mut p.body, now),
            }
        }
    }
}

/// The crew's tick, due at `due`. `you`: the user, on the ship they are on or beside. `gunnery` is of the same ship as `w`; `w.now` is the run's time, which is a little later and the one clock everything is written by.
pub fn tick<'w>(w: &mut World<'w>, crew: &mut Crew, mut you: Option<&mut Body>, gunnery: &mut Gunnery<'w>, due: Ms) -> Result<(), SohError> {
    let now = w.now;
    crew.ways.new_tick();
    for p in &mut crew.people {
        p.body.turning = p.feet.turn != 0.0;
        let moved = motion::tick(w, &mut p.body, &Mind::Crew { distance_left: p.feet.limit }, CREW_TICK_MS)?;
        if let Some(Moved::Blocked { by, .. }) = moved {
            walk::blocked(p, &by, now);
        }
        walk::turn(w, p, CREW_TICK_MS)?;
        if p.body.parent == In::World && !w.outside.holds(&p.body) {
            // As the user is: nothing carries them there, and nobody dies of it here.
            p.meets(Trouble::LeftShip, now);
            crew.places.stand_at_berth(p, now);
            p.feet.forget(now);
            p.jumped = true;
        }
    }
    for who in 0..crew.people.len() {
        if crew.people[who].wants.think_at > now {
            continue;
        }
        let others = || crew.people.iter().enumerate().filter(|(i, _)| *i != who).map(|x| &x.1.wants);
        let ahead = crew.people[..who].iter().filter(|p| p.wants.seat.is_some()).count();
        let taken = Taken { seated: others().filter_map(|x| x.seat).chain(w.ship.user_at).collect(), ahead, bound: others().filter_map(Wants::bound_for).collect() };
        gather(w, you.as_deref_mut(), &mut crew.people, Some(who))?;
        let Crew { people, dice, places, ways, .. } = crew;
        let officers = people.iter().any(|p| p.role == Role::Officer);
        let p = &mut people[who];
        // `Wants::soon` within the thought sets it back.
        p.wants.think_at = Ms::MAX;
        mind::think(&mut Thinking { who, w, dice, places, ways, taken: &taken, officers, gunnery: &mut *gunnery }, p)?;
        if p.wants.think_at == Ms::MAX {
            p.wants.think_at = now + mind::rests_ms(p);
        }
        put_back(w, you.as_deref_mut(), people)?;
    }
    for p in &mut crew.people {
        refresh(w.ask, w.ship, w.outside, &mut p.body)?;
    }
    if !crew.unseen {
        crew.stand(due, w.ship.works.motion.lies().matrix());
    }
    Ok(())
}
