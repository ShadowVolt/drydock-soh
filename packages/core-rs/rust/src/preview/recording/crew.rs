// SPDX-License-Identifier: MIT
//! The game's own crew, tick by tick (a recorder of the game code (not in this repository) says what that stands on), and ours played beside them. The lines it has beside those of a walk:
//! ```text
//! wearing suit                           whose `person` and `measure` lines follow: suit or uniform
//! crew <role> <berth> <suit|uniform> <acuity> <matrix> <order> <at 3>     one each, in berth order: where they boarded, and what they want first
//! tock 33                                a tick of the crew, by when it was due; in it:
//! throw <who> <n> <file>:<line>          a throw of the game's dice, and where
//! went <who> <matrix> <velocity 3> <head tilt> <left to turn> <pose> <bits> <room id> <order> <station> <joints left> <strategy>     those whose state isn't what it was; bits as in `saw`
//! ```
//! `order`: station, goTo, goToExactly, closeDoor, nap, stay, other. Nobody who sits thinks again, on either side.

use super::{numbers, plain_name, read, Parted, Recording, Saw, Words, SAME_WALK};
use crate::figure::Outfit;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::model::mat4::Mat4;
use crate::preview::around::refresh;
use crate::preview::body::{In, Measures};
use crate::preview::crew::dice::Dice;
use crate::preview::crew::mind::Order;
use crate::preview::crew::walk::Strategy;
use crate::preview::crew::{Goal, Person, Role};
use crate::preview::given::Ms;
use crate::preview::run::Run;
use crate::preview::turning::{place, rotation};
use crate::preview::wish::Wish;
use crate::vec3::{distance, Vec3};
use std::sync::Arc;

pub struct Boarded {
    pub role: Role,
    pub berth: PartId,
    pub wears: Outfit,
    pub acuity: u8,
    pub at: Mat4,
    pub order: String,
    pub bound: Vec3,
}

#[derive(Clone, Debug)]
pub struct Went {
    pub saw: Saw,
    pub turn: f64,
    pub order: String,
    pub station: PartId,
    pub joints: usize,
    pub strategy: u8,
}

/// One step of the run, 10 ms, and what of the crew was in it.
#[derive(Default)]
pub struct Step {
    pub line: usize,
    /// Where each was made, and what fell.
    pub throws: Vec<(String, i32)>,
    pub went: Vec<(usize, usize, Went)>,
}

pub struct CrewWalk {
    /// The ship, its doors and lifts at the start. No steps.
    pub of: Recording,
    pub bodies: Vec<(Outfit, Arc<Measures>)>,
    pub people: Vec<Boarded>,
    pub steps: Vec<Step>,
}

/// Throws of the game that ours has no use for, by where they are made. Empty until a comparison shows one.
const NOT_OURS: [&str; 0] = [];

pub fn read_crew(text: &str) -> Result<CrewWalk, SohError> {
    let mut common = String::new();
    let mut bodies: Vec<(Outfit, String)> = vec![];
    let (mut people, mut steps): (Vec<Boarded>, Vec<Step>) = (vec![], vec![]);
    for (i, whole) in text.lines().enumerate() {
        let l = whole.split('#').next().unwrap_or_default().trim();
        let mut w = Words { line: i + 1, of: l.split_ascii_whitespace() };
        match w.of.next() {
            None => continue,
            Some("wearing") => {
                bodies.push((outfit(&mut w)?, "walk 1\n".to_owned()));
                continue;
            }
            Some("person" | "measure") => {
                let Some(b) = bodies.last_mut() else { return Err(w.wrong("nobody is said to wear this body")) };
                b.1.push_str(l);
                b.1.push('\n');
                continue;
            }
            Some("crew") => {
                let role = w.word()?;
                let role = Role::from_name(role).ok_or_else(|| w.wrong(&format!("there is no \"{role}\" in a crew")))?;
                people.push(Boarded { role, berth: w.part()?, wears: outfit(&mut w)?, acuity: w.whole()?, at: w.matrix()?, order: w.word()?.to_owned(), bound: w.three()? });
            }
            Some("step") => {
                steps.push(Step { line: i + 1, ..Step::default() });
                continue;
            }
            Some("tock") => {
                w.whole::<Ms>()?;
            }
            Some("throw") => {
                w.whole::<usize>()?;
                let n = w.whole()?;
                let at = w.word()?.to_owned();
                steps.last_mut().ok_or_else(|| w.wrong("a throw before the first step"))?.throws.push((at, n));
            }
            Some("went") => {
                let who = w.whole::<usize>()?;
                if who >= people.len() {
                    return Err(w.wrong(&format!("there is nobody with the number {who}")));
                }
                let (at, velocity, head, turn, pose, bits, room) = (w.matrix()?, w.three()?, w.number()?, w.number()?, w.pose()?, w.whole::<u32>()?, w.part()?);
                let on = |k: u32| bits >> k & 1 == 1;
                let saw = Saw { at, velocity, head, pose, at_rest: on(0), blocked: on(1), on_ground: on(2), ladder_in_reach: on(3), gravity_well: on(4), outside: false, fall: 0.0, room };
                let went = Went { saw, turn, order: w.word()?.to_owned(), station: w.part()?, joints: w.whole()?, strategy: w.whole()? };
                steps.last_mut().ok_or_else(|| w.wrong("somebody went before the first step"))?.went.push((i + 1, who, went));
            }
            Some(_) => {
                common.push_str(l);
                common.push('\n');
                continue;
            }
        }
        w.end()?;
    }
    let bodies = bodies.into_iter().map(|(o, t)| Ok((o, Arc::new(read(&t)?.body)))).collect::<Result<Vec<_>, SohError>>()?;
    Ok(CrewWalk { of: read(&common)?, bodies, people, steps })
}

fn outfit(w: &mut Words) -> Result<Outfit, SohError> {
    let s = w.word()?;
    Outfit::from_name(s).ok_or_else(|| w.wrong(&format!("nobody wears \"{s}\"")))
}

fn order_name(o: Option<&Order>) -> &'static str {
    match o {
        Some(Order::Station) => "station",
        Some(Order::GoTo { exactly: false, .. }) => "goTo",
        Some(Order::GoTo { exactly: true, .. }) => "goToExactly",
        Some(Order::CloseDoor(_)) => "closeDoor",
        Some(Order::Nap) => "nap",
        Some(Order::Stay) => "stay",
        None => "none",
        // No recording has an officer who takes the con.
        Some(Order::TakeCon | Order::ReleaseCon) => "con",
    }
}

fn here(p: &Person) -> Went {
    let b = &p.body;
    let saw = Saw {
        at: b.at,
        velocity: b.velocity,
        head: f64::from(b.head),
        pose: b.pose,
        at_rest: b.at_rest,
        blocked: b.blocked,
        on_ground: b.on_ground(),
        ladder_in_reach: b.around.ladder_in_reach,
        gravity_well: b.around.gravity_well,
        outside: b.parent == In::World,
        fall: 0.0,
        room: b.room().unwrap_or(PartId(0)),
    };
    let strategy = match p.feet.strategy {
        Strategy::Route => 0,
        Strategy::AnyWay => 1,
        Strategy::TurningAway => 2,
        Strategy::Ahead => 3,
        Strategy::TurningFirst => 4,
    };
    Went { saw, turn: f64::from(p.feet.turn), order: order_name(p.wants.now()).to_owned(), station: p.wants.bound_for().or(p.wants.seat).unwrap_or(PartId(0)), joints: p.feet.route.len(), strategy }
}

/// The first thing that isn't the same, what they want before where they are.
fn parted(theirs: &Went, ours: &Went) -> Option<(String, f64, f64)> {
    if theirs.order != ours.order {
        return Some((format!("order, theirs {} and ours {}", theirs.order, ours.order), 0.0, 1.0));
    }
    let all = |w: &Went| {
        let mut out = vec![("station", f64::from(w.station.0)), ("joints left", w.joints as f64), ("strategy", f64::from(w.strategy))];
        out.extend(numbers(&w.saw));
        out.push(("left to turn", w.turn));
        out
    };
    all(theirs).into_iter().zip(all(ours)).find(|(a, b)| (a.1 - b.1).abs() > SAME_WALK).map(|(a, b)| (a.0.to_owned(), a.1, b.1))
}

/// One of the crew on both sides, theirs first: every order and station they had, in turn and with the second it began, and where they were at the end.
pub struct Came {
    pub who: String,
    pub did: [Vec<(f64, String, PartId)>; 2],
    pub ends: [Option<Went>; 2],
}

impl Came {
    /// The same in the same order, and in the same seat at the end or none.
    pub fn alike(&self) -> bool {
        let [a, b] = &self.did;
        let sits = |w: &Option<Went>| w.as_ref().filter(|w| w.saw.pose.is_locked()).map(|w| (w.saw.pose, w.station));
        a.iter().map(|x| (&x.1, x.2)).eq(b.iter().map(|x| (&x.1, x.2))) && sits(&self.ends[0]) == sits(&self.ends[1])
    }
}

impl std::fmt::Display for Came {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [a, b] = &self.did;
        let late = a.iter().zip(b).map(|(a, b)| (a.0 - b.0).abs()).fold(0.0, f64::max);
        let far = if let [Some(a), Some(b)] = &self.ends { distance(&place(&a.saw.at), &place(&b.saw.at)) } else { f64::NAN };
        write!(f, "{}: {}, {} orders, at most {late:.2} s apart, {far:.3} ft at the end", self.who, if self.alike() { "the same" } else { "DIFFERS" }, a.len())?;
        if !self.alike() {
            let told = |x: &Vec<(f64, String, PartId)>| x.iter().map(|(s, o, p)| format!("{s:.2} {o} {p}")).collect::<Vec<_>>().join(", ");
            let end = |w: &Option<Went>| w.as_ref().map_or_else(String::new, |w| format!("{} at {:?}", w.saw.pose.name(), place(&w.saw.at)));
            write!(f, "\n    theirs {}; {}\n    ours   {}; {}", told(a), end(&self.ends[0]), told(b), end(&self.ends[1]))?;
        }
        Ok(())
    }
}

/// The recording's crew in `run`, which has just been entered, each compared up to where they first part; after that they go on uncompared, as the others meet them. Whose number it is, is in `what`.
/// The user is outside, out of everybody's way.
///
/// Second, what each came to do on both sides, for how much a difference matters: a body sways as it walks, and in the game the eye goes with it, posed at each thought; so one who is nearly there is there a thought sooner or later.
pub fn compare_crew(r: &CrewWalk, run: &mut Run) -> Result<(Vec<Parted>, Vec<Came>), SohError> {
    // There somebody is on line, so nobody goes to their place in no time for being new. Here the user is outside, and the first 15 s have gone by.
    let old = 15_000;
    run.now += old;
    run.next_crew += old;
    run.next_body_second += old;
    run.own.ship.next_second += old;
    let now = run.now;
    run.you.body.parent = In::World;
    run.you.body.at_rest = true;
    for (line, l) in &r.of.lines {
        super::play_line(run, *line, l)?;
    }
    #[cfg(test)]
    {
        run.own.crew.ways.at_once = true;
    }
    let mut out = vec![];
    let mut order = vec![];
    for b in &r.people {
        let i = run.own.crew.people.iter().position(|p| p.berth == b.berth).ok_or_else(|| SohError::new(format!("Nobody of ours has berth {}.", b.berth)))?;
        let mut p = run.own.crew.people.remove(i);
        let (theirs, ours) = (place(&b.at), place(&p.body.at));
        if let Some(k) = (0..3).find(|&k| (theirs[k] - ours[k]).abs() > SAME_WALK) {
            out.push(Parted { line: 0, tick: None, what: format!("berth {}: the place, number {k}", b.berth), theirs: theirs[k], ours: ours[k], all_of_ours: format!("{ours:?}") });
        }
        if p.role != b.role || p.wants.acuity != b.acuity || order_name(p.wants.now()) != b.order {
            let ours = format!("{} {} {}", p.role.name(), p.wants.acuity, order_name(p.wants.now()));
            out.push(Parted { line: 0, tick: None, what: format!("berth {}: {} {} {}", b.berth, b.role.name(), b.acuity, b.order), theirs: 0.0, ours: 1.0, all_of_ours: ours });
        }
        if let Some((_, of)) = r.bodies.iter().find(|x| x.0 == b.wears) {
            p.body.becomes(of.clone());
        }
        p.body.at = b.at;
        p.body.toward = rotation(&b.at);
        (p.body.posed, p.body.moved) = (now, now);
        p.body.stale = true;
        // A passenger's place is thrown for where nobody is told of it.
        if let Some((Order::GoTo { to: Goal::Room(_), at, .. }, _)) = p.wants.orders.last_mut() {
            *at = b.bound;
        }
        p.wants.orders.iter_mut().for_each(|o| o.1 = now);
        p.wants.soon();
        refresh(&run.own.asks, &run.own.ship, &run.own.outside, &mut p.body)?;
        order.push(p);
    }
    if !run.own.crew.people.is_empty() {
        return Err(SohError::new(format!("{} of ours have a berth nobody of theirs has.", run.own.crew.people.len())));
    }
    run.own.crew.people = order;

    let mut last: Vec<Option<(usize, Went)>> = r.people.iter().map(|_| None).collect();
    let mut apart = vec![false; r.people.len()];
    let mut counted = true;
    let mut came: Vec<Came> = run.own.crew.people.iter().enumerate().map(|(i, p)| Came { who: format!("{} {i} of berth {}", p.role.name(), p.berth), did: Default::default(), ends: [None, None] }).collect();
    for (tick, step) in r.steps.iter().enumerate() {
        let mut throws: Vec<i32> = step.throws.iter().filter(|t| !NOT_OURS.contains(&t.0.as_str())).map(|t| t.1).collect();
        throws.push(i32::MIN);
        run.own.crew.dice = Dice::given(throws);
        run.tick(&Wish::default())?;
        let left = run.own.crew.dice.roll(0, 1, 0);
        if counted && left != i32::MIN {
            // From here on the dice are no measure, so this is told once.
            counted = false;
            let what = format!("throws at {} s: theirs {:?}", (run.now - now) as f64 / 1000.0, step.throws);
            out.push(Parted { line: step.line, tick: Some(tick as u32), what, theirs: 0.0, ours: 0.0, all_of_ours: if left == 0 { "ours threw more".into() } else { "ours threw less".into() } });
        }
        for (line, who, went) in &step.went {
            last[*who] = Some((*line, went.clone()));
        }
        // Between two ticks of theirs nobody moves.
        if step.went.is_empty() && step.throws.is_empty() {
            continue;
        }
        for (who, p) in run.own.crew.people.iter_mut().enumerate() {
            let Some((line, theirs)) = &last[who] else { continue };
            let ours = here(p);
            let at = (run.now - now) as f64 / 1000.0;
            // Of two stations at one place (Pelican's 248 and 287) the game takes its hash's last and ours the lower number: neither is nearer.
            let same_place = |id: PartId| run.own.crew.places.station(id).and_then(|s| run.own.crew.places.stations.iter().find(|o| distance(&o.near, &s.near) < 1e-6)).map_or(id, |s| s.part);
            let both = [theirs, &ours].map(|w| Went { station: same_place(w.station), ..w.clone() });
            for (did, w) in came[who].did.iter_mut().zip(&both) {
                if did.last().is_none_or(|x| (&x.1, x.2) != (&w.order, w.station)) {
                    did.push((at, w.order.clone(), w.station));
                }
            }
            came[who].ends = both.map(Some);
            if ours.saw.pose.is_locked() && theirs.saw.pose.is_locked() {
                p.wants.think_at = Ms::MAX;
            }
            if apart[who] {
                continue;
            }
            if let Some((what, t, o)) = parted(theirs, &ours) {
                apart[who] = true;
                let near = |id: PartId| run.own.crew.places.station(id).map(|s| (s.work, distance(&s.near, &place(&theirs.saw.at)), s.near));
                let what = if what == "station" { format!("{what}, theirs {:?}, ours {:?}", near(theirs.station), near(ours.station)) } else { what };
                let what = format!("{} {who} of berth {}: {what}", p.role.name(), p.berth);
                out.push(Parted { line: *line, tick: Some(tick as u32), what, theirs: t, ours: o, all_of_ours: format!("{}, {ours:?}", ours.saw) });
            }
        }
    }
    Ok((out, came))
}

/// The ship's file name, plain.
pub fn ship_of(r: &CrewWalk) -> String {
    plain_name(&r.of.ship_name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview::body::Pose;

    #[test]
    fn a_crew_is_read() {
        let m = "1 0 0 0 0 1 0 0 0 0 1 0 5 6 7 1";
        let text = format!(
            "walk 1\nsetting space 1\nwearing suit\nperson 5 15 15 37 111 90 1 -1.5 1.5 0.9 1.8 0 0\ncrew crew 12 suit 0 {m} station 0 0 0\ntick 10\nlift 3 Deck%201\nstep 0 0 0 0\nstep 1 0 0 0\ntock 33\nthrow 0 4 dasentient.cpp:17088\nwent 0 {m} 0 1 0 0 0.5 standWalk 4 9 goToExactly 44 2 0\nend\n"
        );
        let r = read_crew(&text).unwrap();
        assert_eq!((r.people.len(), r.steps.len(), r.of.lines.len(), r.bodies[0].1.stamina), (1, 2, 1, 111));
        assert_eq!(r.steps[1].throws, [("dasentient.cpp:17088".to_owned(), 4)]);
        let went = &r.steps[1].went[0].2;
        assert_eq!((went.saw.pose, went.station, went.joints, place(&went.saw.at)), (Pose::StandWalk, PartId(44), 2, [5.0, 6.0, 7.0]));
        assert!(read_crew("walk 1\nstep 0 0 0 0\nwent 3\n").is_err());
    }
}
