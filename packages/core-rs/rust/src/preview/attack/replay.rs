// SPDX-License-Identifier: MIT
//! The pilot and the officer against recorded duels (fight/duels.rs has the form), thought by thought: before each the ships are put as they lay and worked in the game, so that no difference grows into the next. Folder: DRYDOCK_DUELS, with `pilot` and `officer` in it.

use super::*;
use crate::format::parts::PartId;
use crate::preview::duty::hold_position;
use crate::preview::fight::duels::{read, Duel, Helm, Line, Mission};
use crate::preview::orders::tests::{put, ship_order};
use crate::preview::works::{SysId, System};
use crate::vec3::add;

/// The duels are flown in space without a star. Here they lie so far from every globe that none has a part in it.
const FAR_OFF: Vec3 = [0.0, -3.0e6, 0.0];

/// The two ships as the last lines had them.
struct Scene<'a> {
    of: &'a Duel,
    ship: Ship,
    outside: Outside,
    /// None once it is gone.
    other: Option<(Lies, Vec3)>,
    others_shields: bool,
    order_since: i64,
    changed: i64,
}

fn posture_of(word: &str) -> Posture {
    match word {
        "offensive" => Posture::Offensive,
        "berserk" => Posture::Berserk,
        "self" => Posture::DefendSelf,
        "area" => Posture::DefendArea,
        "hold" => Posture::HoldFire,
        other => panic!("no posture is called {other}"),
    }
}
fn alert_of(word: &str) -> Alert {
    Alert::from_name(word).unwrap_or_else(|| panic!("no alert is called {word}"))
}

impl Scene<'_> {
    fn of(of: &Duel) -> Scene<'_> {
        let (mut ship, outside) = put(|_| FAR_OFF);
        // Their first thought turns it on and does no more, in all runs: why the recorder.s ship has it off by then was not found.
        ship.works.drive = Drive::Off;
        ship.works.of.rough_radius = of.about[0].radius_ft;
        ship.works.of.sensor_range = of.about[0].sensors_ft as f32;
        ship.works.systems.push(System { id: SysId { system: sys::SENSOR, which: PartId(0) }, module: 0, quality: 128, hits: 100, health: 100, health_max: 100, feeds: Some(2), overclocked: false, takes: 100 });
        ship.air.insert("Bridge".into(), 100);
        Scene { of, ship, outside, other: None, others_shields: true, order_since: 0, changed: i64::MIN / 2 }
    }
    fn attacks(&self) -> bool {
        self.ship.works.mission.stands() == Some(ShipOrder::Attack)
    }
    fn quarry(&self) -> Option<Quarry> {
        const CLEAR_FT: f64 = 50.0 * FEET_PER_METER;
        let (lies, way) = self.other?;
        let of = &self.of.about[1];
        let avoid_ft = if self.others_shields { of.avoid_ft } else { of.radius_ft + CLEAR_FT };
        Some(Quarry { lies, way, aim: lies.place_out(&of.aim), radius_ft: of.radius_ft, avoid_ft, cloaked_from_ft: None })
    }
    fn mission(&mut self, m: &Mission, at: i64) {
        if m.ship == 1 {
            self.others_shields = m.shields == 1;
            return;
        }
        let harm = &mut self.ship.works.harm;
        (harm.structure, harm.systems) = (alert_of(&m.of_structure), alert_of(&m.of_systems));
        harm.burns_or_corrodes = m.alert == "red" && harm.structure != Alert::Red && harm.systems != Alert::Red;
        let (was, is) = (self.attacks(), m.order == "attack");
        self.ship.works.mission.active = m.active;
        self.ship.works.mission.orders = if is { vec![ship_order(ShipOrder::Attack)] } else { vec![] };
        if was != is {
            (self.order_since, self.changed) = (at, at);
        }
    }
    fn take(&mut self, line: &Line, at: i64) {
        match line {
            Line::Lies { ship, matrix, speed, at_rest } => {
                let mut attitude = *matrix;
                let place = add(&[attitude[3], attitude[7], attitude[11]], &FAR_OFF);
                (attitude[3], attitude[7], attitude[11]) = (0.0, 0.0, 0.0);
                let lies = Lies { attitude, place };
                if *ship == 0 {
                    let m = &mut self.ship.works.motion;
                    (m.attitude, m.place, m.speed, m.at_rest) = (attitude, place, *speed, *at_rest);
                    self.outside = self.outside.seen_from(lies);
                    // No star there: up is the system's (daatom.cpp FlightInstruments, system mode).
                    self.outside.up = lies.way_in(&[0.0, 0.0, 1.0]);
                } else {
                    self.other = Some((lies, if *at_rest { [0.0; 3] } else { lies.way_out(speed) }));
                }
            }
            Line::Mission(m) => self.mission(m, at),
            Line::Harm { ship: 0, kind, hits, left, .. } if *kind == sys::SENSOR => {
                let s = self.ship.works.systems.iter_mut().find(|s| s.id.system == sys::SENSOR).unwrap();
                (s.hits, s.takes) = (*hits, *left);
            }
            Line::Done(words) if words.first().is_some_and(|w| w == "leave") => self.other = None,
            _ => {}
        }
    }
    /// The helm as a thought left it.
    fn set(&mut self, h: &Helm) {
        let w = &mut self.ship.works;
        self.ship.power.plant_on = h.plant;
        w.drive = [Drive::Off, Drive::On, Drive::Hold][usize::from(h.drive)];
        (w.controls.throttle, w.controls.thrust) = (h.throttle, h.thrust);
        (w.controls.brakes, w.controls.brakes_across) = (h.brakes[0], h.brakes[1]);
    }
}

fn duels(folder: &str) -> Vec<(String, Duel)> {
    let at = std::path::PathBuf::from(std::env::var("DRYDOCK_DUELS").expect("DRYDOCK_DUELS names no folder, so nothing was compared")).join(folder);
    let mut files: Vec<_> = std::fs::read_dir(&at).unwrap().map(|f| f.unwrap().path()).filter(|f| f.extension().is_some_and(|e| e == "fight")).collect();
    files.sort();
    assert!(!files.is_empty(), "there are no recorded duels in {}", at.display());
    let one = |f: std::path::PathBuf| {
        let name = f.file_stem().unwrap().to_string_lossy().into_owned();
        let d = read(&std::fs::read_to_string(&f).unwrap()).unwrap_or_else(|e| panic!("{name}: {}", e.message));
        (name, d)
    };
    files.into_iter().map(one).collect()
}

/// What of a thought came out otherwise than in the game.
fn thought(s: &mut Scene<'_>, who: usize, h: &Helm, now: Ms) -> Option<String> {
    /// No turn is as large: still there, the thought asked for none.
    const NONE: [f32; 3] = [9.0; 3];
    const TURN_RAD: f64 = 1e-5;
    s.ship.works.of.acceleration = h.acceleration as f32;
    s.ship.works.controls.to_turn = NONE;
    s.ship.works.controls.pilot = crate::preview::works::Pilot::Crew(who);
    let quarry = s.quarry();
    if s.attacks() {
        let left_handed = s.of.crew[who].left_handed;
        AtHelm { ship: &mut s.ship, outside: &s.outside, quarry, who, left_handed, may_leave: true, thinks_ms: 100, now, comes_round: false }.fly();
    } else {
        hold_position(&mut s.ship, &s.outside, who, now);
    }
    let (w, c) = (&s.ship.works, &s.ship.works.controls);
    let drive = match w.drive {
        Drive::Off => 0,
        Drive::On => 1,
        Drive::Hold => 2,
    };
    let ours = (s.ship.power.plant_on, drive, c.throttle, c.thrust, [c.brakes, c.brakes_across]);
    let theirs = (h.plant, h.drive, h.throttle, h.thrust, h.brakes);
    let [roll, pitch, yaw] = h.to_turn;
    // Half round one way is half round the other.
    let rolled = |ours: f64| [0.0, std::f64::consts::TAU, -std::f64::consts::TAU].iter().any(|t| (ours - roll + t).abs() < TURN_RAD);
    let turned = c.to_turn == NONE || ((f64::from(c.to_turn[0]) - pitch).abs() < TURN_RAD && rolled(c.to_turn[1].into()) && (f64::from(c.to_turn[2]) - yaw).abs() < TURN_RAD);
    // With the other ship right on the line to the goal, which side they pass it on is a matter of the last bits (pilot.rs `round_them`: `off`).
    let in_line = quarry.filter(|_| s.attacks()).is_some_and(|q| {
        let lies = s.ship.works.motion.lies();
        let way = unit_div_or_x(&sub(&q.meets_at(&lies.place, near_ft(s.ship.works.posture, &s.ship, &q)), &lies.place));
        length(&cross(&way, &sub(&q.lies.place, &lies.place))) < 1e-3
    });
    let turned = turned || in_line;
    (ours != theirs || !turned).then(|| format!("ours {ours:?} turning {:?}, the game's {theirs:?} turning {:?}", c.to_turn, [pitch, roll, yaw]))
}

#[test]
#[ignore = "needs DRYDOCK_DUELS, the recorded duels"]
fn each_thought_at_the_helm_is_the_games() {
    // An order that comes or goes is written after the tick, so a thought beside it may still have had the other.
    const BESIDE_MS: i64 = 40;
    let (mut asked, mut wrong) = (0, vec![]);
    for (name, d) in duels("pilot") {
        let mut s = Scene::of(&d);
        // The other ship's pilot, where it has one, isn't asked.
        let ours = |who: usize| d.crew[who].ship == 0;
        let pilot = d.lines.iter().find_map(|l| if let Line::Helm { who, .. } = &l.2 { Some(*who).filter(|w| ours(*w)) } else { None });
        let before = (asked, wrong.len());
        let mut waits: Option<(usize, i64, String)> = None;
        for (at, ms, line) in &d.lines {
            s.take(line, *ms);
            if let Line::Seat(seat) = line {
                if Some(seat.who) == pilot {
                    s.ship.works.posture = posture_of(&seat.posture);
                }
            }
            // One that goes otherwise counts unless the order changes right after it.
            if let Some((line, then, what)) = waits.take_if(|w| ms - w.1 > BESIDE_MS || s.changed >= w.1) {
                if s.changed < then {
                    wrong.push(format!("{name} line {line}, {then} ms: {what}"));
                }
            }
            if let Some((who, helm)) = if let Line::Helm { who, helm } = line { Some((who, helm)).filter(|h| ours(*h.0)) } else { None } {
                asked += 1;
                if let Some(what) = thought(&mut s, *who, helm, *ms as Ms).filter(|_| ms - s.changed > BESIDE_MS) {
                    if let Some((line, then, what)) = waits.replace((*at, *ms, what)) {
                        wrong.push(format!("{name} line {line}, {then} ms: {what}"));
                    }
                }
                s.set(helm);
            }
        }
        wrong.extend(waits.map(|(line, then, what)| format!("{name} line {line}, {then} ms: {what}")));
        let parted = &wrong[before.1..];
        println!("{name}: {} thoughts, {} otherwise{}", asked - before.0, parted.len(), parted.first().map_or(String::new(), |w| format!(", the first: {w}")));
    }
    println!("{asked} thoughts at the helm, {} otherwise", wrong.len());
    assert!(asked > 0 && wrong.is_empty(), "{} of {asked}, the first:\n{}", wrong.len(), wrong.iter().take(20).cloned().collect::<Vec<_>>().join("\n"));
}

/// Whether the order to attack stands once the officer has thought.
fn decides(s: &Scene<'_>, posture: Posture, now: i64) -> bool {
    let (ship, outside) = (&s.ship, &s.outside);
    let q = s.quarry();
    if s.attacks() {
        return now - s.order_since < 5_000 || (q.is_some() && breaks_off(ship, posture).is_none());
    }
    let range = f64::from(ship.works.sensor_range()).max(EYES_FT);
    hunts(ship, posture) && q.is_some_and(|q| q.in_open_space(ship, outside) && q.within(ship, range))
}

#[test]
#[ignore = "needs DRYDOCK_DUELS, the recorded duels"]
fn the_officer_hunts_and_breaks_off_when_the_games_does() {
    let (mut asked, mut wrong) = (0, vec![]);
    for (name, d) in duels("officer") {
        let mut s = Scene::of(&d);
        let first = d.lines.iter().filter_map(|l| if let Line::Seat(seat) = &l.2 { Some(seat).filter(|x| x.con).map(|x| x.who) } else { None }).min();
        let Some(officer) = first else { panic!("{name}: nobody has the con") };
        let (mut posture, mut naps) = (Posture::Offensive, false);
        // What they were to decide, and at which line and time.
        let mut waits: Option<(usize, i64, bool)> = None;
        let mut settle = |waits: &mut Option<(usize, i64, bool)>, stands: bool| {
            if let Some((line, then, ours)) = waits.take() {
                asked += 1;
                if ours != stands {
                    wrong.push(format!("{name} line {line}, {then} ms: the order to attack stands after it, ours {ours}, the game's {stands}"));
                }
            }
        };
        for (at, ms, line) in &d.lines {
            // By hand from here on: what was decided before has shown by now.
            if matches!(line, Line::Done(_)) {
                settle(&mut waits, s.attacks());
            }
            match line {
                Line::Seat(seat) if seat.who == officer => (posture, naps) = (posture_of(&seat.posture), seat.does == "nap"),
                Line::Thought { who, .. } if *who == officer => {
                    settle(&mut waits, s.attacks());
                    if !naps {
                        waits = Some((*at, *ms, decides(&s, posture, *ms)));
                    }
                }
                _ => {}
            }
            s.take(line, *ms);
        }
        // The last has nothing after it that would show it.
    }
    println!("{asked} thoughts of officers, {} otherwise", wrong.len());
    assert!(asked > 0 && wrong.is_empty(), "{} of {asked}, the first:\n{}", wrong.len(), wrong.iter().take(20).cloned().collect::<Vec<_>>().join("\n"));
}
