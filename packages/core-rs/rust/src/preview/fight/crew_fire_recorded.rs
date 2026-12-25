// SPDX-License-Identifier: MIT
//! Gunners at turrets beside the game's own (a recorder of the game code (not in this repository), `duel`; the form is in duels.rs): at each shot of theirs, whom ours would aim at from the same place in the same moment, how they turn to it, and the line the shot leaves by.
//!
//! It goes by their shots alone. When ours fires at all hangs on the rate of each and on idle looks round, which have dice of their own.

use super::*;
use crate::checks::report::build_ship_report;
use crate::format::container::unpack_file;
use crate::format::design::decode_design;
use crate::preview::fight::arms::{sort_of, Weapon};
use crate::preview::fight::duels::{read, Line};
use crate::preview::fight::party::Hittable;
use crate::preview::fight::thrown;
use crate::preview::finalized::running_copy;
use std::collections::BTreeMap;

/// The recorder's numbers for its two ships.
const OWN: u32 = 1_001;
const OTHER: u32 = 1_002;

/// A shot as the moment had it, until the gunner's own line after the thought says how they sat.
struct Fired {
    line: usize,
    turret: PartId,
    whom: u32,
    muzzle: Vec3,
    way: Vec3,
    lies: Lies,
    aim: Vec3,
    flying: Vec<(u32, Thrown)>,
    /// Whether they might fire at the ship.
    ship: Result<FireOrder, Why>,
}

fn body(round: u16, by: Who) -> Thrown {
    let w = Weapon::of(&crate::checks::rounds::round_info(round).unwrap(), 125, 1, 0.0, false);
    thrown::leave(1, By::Crew(by, 0), w, sort_of(round).unwrap(), &Lies::at([0.0; 3]), &[0.0; 3], &[0.0; 3], &[0.0, 1.0, 0.0], None, 0).unwrap()
}

fn posture(name: &str) -> Posture {
    match name {
        "offensive" => Posture::Offensive,
        "self" => Posture::DefendSelf,
        "area" => Posture::DefendArea,
        "berserk" => Posture::Berserk,
        _ => Posture::HoldFire,
    }
}

/// Every `gunners/*.fight` in the folder `DRYDOCK_DUELS` names (the box's), the ships in `DRYDOCK_SAMPLES`. Of a duel with two crews ship 0's are asked.
#[test]
#[ignore = "needs DRYDOCK_DUELS and DRYDOCK_SAMPLES"]
fn the_gunners_aim_as_the_games_do() {
    let folder = |name: &str| std::path::PathBuf::from(std::env::var(name).unwrap_or_else(|_| panic!("{name} names no folder, so nothing was compared")));
    let there = folder("DRYDOCK_DUELS").join("gunners");
    let mut files: Vec<_> = std::fs::read_dir(&there).into_iter().flatten().map(|f| f.unwrap().path()).filter(|f| f.extension().is_some_and(|x| x == "fight")).collect();
    files.sort();
    assert!(!files.is_empty(), "{} has no recordings of gunners, so nothing was compared", there.display());
    let (mut compared, mut apart) = (0, 0);
    for f in files {
        let r = read(&std::fs::read_to_string(&f).unwrap()).unwrap_or_else(|e| panic!("{}: {}", f.display(), e.message));
        let (data, _) = unpack_file(&std::fs::read(folder("DRYDOCK_SAMPLES").join(&r.ships[0].1)).unwrap()).unwrap();
        let copy = running_copy(&decode_design(&data).unwrap()).unwrap().design;
        let ship = Ship::cold(&copy, &build_ship_report(&copy, &Default::default()).unwrap().unwrap()).unwrap();
        let officers = r.crew.iter().any(|c| c.ship == 0 && c.role == "officer");
        let mut lies = [Lies::at([0.0; 3]); 2];
        let mut flying: Vec<(u32, Thrown)> = vec![];
        let (mut postures, mut heads): (BTreeMap<usize, Posture>, BTreeMap<usize, f64>) = Default::default();
        let (mut order, mut harmed, mut waits) = (None, None::<i64>, None::<Fired>);
        let (mut shots, mut at_bodies, mut wrong) = (0, 0, vec![]);
        for (line, now, l) in &r.lines {
            let may = |who: usize, postures: &BTreeMap<usize, Posture>| {
                let harmed = harmed.is_some_and(|t| now - t < Hittable::REMEMBERS_MS as i64);
                allowed(false, postures.get(&who).copied().unwrap_or(Posture::HoldFire), order, officers, harmed)
            };
            match l {
                Line::Lies { ship, matrix: m, .. } => {
                    let (mut attitude, place) = (*m, [m[3], m[7], m[11]]);
                    (attitude[3], attitude[7], attitude[11]) = (0.0, 0.0, 0.0);
                    lies[usize::from(*ship)] = Lies { attitude, place };
                }
                Line::Mission(m) if m.ship == 0 => order = Some(ShipOrder::Attack).filter(|_| m.active && m.whom == OTHER),
                Line::Seat(s) => _ = postures.insert(s.who, posture(&s.posture)),
                Line::Flies { body: id, round, armed_by, .. } => flying.push((*id, body(*round, if *armed_by == OWN { Who::Own } else { Who::Foe }))),
                Line::Body { body: id, place, .. } => {
                    if let Some((_, t)) = flying.iter_mut().find(|x| x.0 == *id) {
                        t.lies.place = *place;
                    }
                }
                Line::Gone(id) => flying.retain(|x| x.0 != *id),
                // What got through shield and armor, of either effect.
                Line::Struck { ship: 0, hit } if hit.got.iter().any(|g| g[2] > 0) => harmed = Some(*now),
                Line::Bay { who, whom, fired: true, .. } if r.crew.get(*who).is_some_and(|c| c.ship == 0) => {
                    shots += 1;
                    if let Err(why) = may(*who, &postures) {
                        wrong.push(format!("line {line}: a bay fires at {whom}, and ours wouldn't: {why:?}"));
                    }
                }
                Line::Gun { who, station, whom, muzzle, way, .. } if r.crew.get(*who).is_some_and(|c| c.ship == 0) => {
                    let aim = lies[1].place_out(&r.about[1].aim);
                    waits = Some(Fired { line: *line, turret: PartId(*station as u16), whom: *whom, muzzle: *muzzle, way: *way, lies: lies[0], aim, flying: flying.clone(), ship: may(*who, &postures) });
                }
                Line::Aims { who, turned, head, to_turn } => {
                    let before = heads.insert(*who, *head);
                    let (Some(g), Some(tilt)) = (waits.take(), before) else { continue };
                    // A body put there by hand right before the thought is told of only after its tick (duel.cpp `missile`): ours can't know it yet.
                    if g.whom != OTHER && !g.flying.iter().any(|x| x.0 == g.whom) {
                        continue;
                    }
                    shots += 1;
                    let mut say = |what: &str, game: String, ours: String| wrong.push(format!("line {}: {what}: the game's {game}, ours {ours}", g.line));
                    let Some(gun) = Gun::of(&copy, &ship, g.turret).unwrap() else {
                        say("the turret", format!("{:?}", g.turret), "none".into());
                        continue;
                    };
                    let was = Pose { turn: *turned, tilt };
                    let bodies: Vec<_> = g.flying.iter().map(|x| x.1.clone()).collect();
                    let flies_in = if gun.is_beam() { incoming(&bodies, Who::Own, &g.lies, &gun, &muzzle_at(gun.body, &was).at, gun.crew_range_ft(false)) } else { None };
                    let (whom, aim) = match flies_in {
                        Some((Aimed::Flying { which, .. }, at)) => (g.flying[which].0, at),
                        _ => (OTHER, g.aim),
                    };
                    at_bodies += usize::from(whom != OTHER);
                    if whom != g.whom {
                        say("whom", g.whom.to_string(), whom.to_string());
                        continue;
                    }
                    if let (OTHER, Err(why)) = (whom, g.ship) {
                        say("whether at the ship", "yes".into(), format!("{why:?}"));
                    }
                    let (turn, head_to) = turn_toward(gun.body, *turned, &g.lies.place_in(&aim));
                    if (f64::from(turn) - to_turn).abs() > 1e-5 || (head_to - head).abs() > 1e-5 {
                        say("the turn left and the head", format!("{to_turn} {head}"), format!("{turn} {head_to}"));
                    }
                    let m = muzzle_at(gun.body, &Pose { turn: *turned, tilt: *head });
                    if distance(&g.lies.place_out(&m.at), &g.muzzle) > 1e-3 || distance(&g.lies.way_out(&m.dir), &g.way) > 1e-5 {
                        say("the muzzle and its way", format!("{:?} {:?}", g.lies.place_in(&g.muzzle), g.lies.way_in(&g.way)), format!("{:?} {:?}", m.at, m.dir));
                    }
                }
                _ => {}
            }
        }
        println!("{}: {shots} shots, {at_bodies} at what flew, {} apart", f.display(), wrong.len());
        wrong.iter().take(12).for_each(|w| println!("  {w}"));
        (compared, apart) = (compared + shots, apart + wrong.len());
    }
    assert!(compared > 0, "there are no recorded shots");
    assert_eq!(apart, 0);
}
