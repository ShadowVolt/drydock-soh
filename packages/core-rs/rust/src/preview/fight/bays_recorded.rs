// SPDX-License-Identifier: MIT
//! A bay's beams beside the game's own (a recorder of the game code (not in this repository), `beams`; the form is in recorded.rs): the target moved, or the ship turned, between the trigger and the beam.

use super::*;
use crate::checks::fight::Target;
use crate::checks::report::build_ship_report;
use crate::format::container::unpack_file;
use crate::format::design::decode_design;
use crate::model::mat4::Mat4;
use crate::preview::asks::ShipAsks;
use crate::preview::crew::dice::Dice;
use crate::preview::finalized::running_copy;
use crate::preview::fight::hurt::{is_structural, Harmable, Hurt, Stun, CONDITIONS_MS, SIDES};
use crate::preview::fight::meet::{Bubble, Shape};
use crate::preview::fight::party::{Crewed, Hittable};
use crate::preview::fight::recorded::{read, Fitted, Line};
use crate::preview::frames::Lies;
use crate::preview::works::{Motion, Shields};

fn whole(f: &Fitted, radius_ft: f64) -> Hurt {
    let of = Target {
        hull: f.hull,
        hull_q: f.hull_q.into(),
        armor_level: f.armor_level,
        structure: f.structure.into(),
        systems: None,
        shield: f.shield,
        shield_q: f.shield_q.into(),
        side_units: f.side_units,
        radius_ft,
    };
    let mut systems: Vec<_> = f.systems.iter().map(|s| Harmable { id: SysId { system: s.kind, which: PartId(s.part as u16) }, most: s.hits, hurt: 0, burned: 0 }).collect();
    systems.sort_by_key(|s| !is_structural(s.id));
    Hurt { of, systems, down: [0; 6], stun: Stun::default(), on_fire: false, acid: None, conditions_at: CONDITIONS_MS, ended: None }
}

/// A ship that lies so and goes that way in space.
fn goes(m: &Mat4, way: &Vec3) -> Motion {
    let (mut attitude, place) = (*m, [m[3], m[7], m[11]]);
    (attitude[3], attitude[7], attitude[11]) = (0.0, 0.0, 0.0);
    Motion { place, attitude, speed: Lies { attitude, place }.way_in(way), at_rest: *way == [0.0; 3], ..Motion::default() }
}

/// What a beam met as the recording has it: a side, -1 the hull, -6 nothing.
fn met(e: &Beamed, aim: &Vec3) -> i8 {
    match e.came {
        Came::Met { on: On::Side(s), .. } => SIDES.iter().position(|x| *x == s).map_or(-9, |k| k as i8),
        _ if e.to == *aim => -6,
        _ => -1,
    }
}

/// Every `beams/*.fight` in the folder `DRYDOCK_DUELS` names (the box's), the ships in `DRYDOCK_SAMPLES`: where the beam's line ends, on what, whether it hits by the game's die, and what shield, armor and hull take of it.
#[test]
#[ignore = "needs DRYDOCK_DUELS and DRYDOCK_SAMPLES"]
fn the_beams_go_as_the_games_do() {
    let folder = |name: &str| std::path::PathBuf::from(std::env::var(name).unwrap_or_else(|_| panic!("{name} names no folder, so nothing was compared")));
    let there = folder("DRYDOCK_DUELS").join("beams");
    let mut files: Vec<_> = std::fs::read_dir(&there).into_iter().flatten().map(|f| f.unwrap().path()).filter(|f| f.extension().is_some_and(|x| x == "fight")).collect();
    files.sort();
    assert!(!files.is_empty(), "{} has no recordings of beams, so nothing was compared", there.display());
    let (mut compared, mut apart) = (0, 0);
    for f in files {
        let r = read(&std::fs::read_to_string(&f).unwrap()).unwrap_or_else(|e| panic!("{}: {}", f.display(), e.message));
        let (data, _) = unpack_file(&std::fs::read(folder("DRYDOCK_SAMPLES").join(&r.ship_name)).unwrap()).unwrap();
        let copy = running_copy(&decode_design(&data).unwrap()).unwrap().design;
        let report = build_ship_report(&copy, &Default::default()).unwrap().unwrap();
        let asks = ShipAsks::new(&copy).unwrap();
        // The ship that fires is only asked how it lies and goes, so it is another of the same.
        let mut ships = [0, 1].map(|_| Ship::cold(&copy, &report).unwrap());
        let shape = Shape { bubble: Bubble { middle: r.middle, radii: r.radii }, radius_ft: r.radius_ft };
        let (mut fitted, mut bay, mut sides) = (Fitted::default(), None, None);
        let (mut beams, mut wrong) = (0, vec![]);
        for (line, l) in &r.lines {
            match l {
                Line::Ship(f) => fitted = f.clone(),
                Line::Bay { range_ft, sensor_q, .. } => bay = Some((*range_ft, *sensor_q)),
                Line::Sides(s) => sides = Some(*s),
                Line::Beam(b) => {
                    let ((range, sensors), sides) = bay.zip(sides).unwrap_or_else(|| panic!("line {line}: a beam before its bay and the sides"));
                    beams += 1;
                    let mut hurt = whole(&fitted, r.radius_ft);
                    let mut sides = sides;
                    // Full as its other sides are: a shield too small to stop anything is given 500 units a side there.
                    let full = sides.charge.into_iter().fold(0.0, f64::max);
                    // The recorder writes the sides once the beam has gone (fight.cpp Beams), so the one that took a hit gets back what it had: each side began full or down, and one that stops a beam was not down.
                    if let Some(k) = usize::try_from(b.what).ok().filter(|_| !b.hits.is_empty()) {
                        (sides.charge[k], sides.down[k]) = (full, 0);
                    }
                    hurt.down = sides.down;
                    let mut can = Hittable::new(hurt, shape);
                    let [target, shooter] = &mut ships;
                    (target.works.shields, target.works.shield_charge, target.power.capacitor) = (Shields::Up, sides.charge, 1e6);
                    target.works.systems.iter_mut().filter(|s| s.id.system == sys::SHIELD).for_each(|s| s.takes = s.hits.max(1));
                    target.works.motion = goes(&b.then[0], &b.first[0].1);
                    shooter.works.motion = goes(&b.then[1], &b.first[1].1);
                    let mut dice = Dice::given(b.chance.iter().take(if b.hits.is_empty() { 1 } else { 0 }).chain(b.hits.iter().flat_map(|h| &h.dice)).map(|t| t.result).chain([i32::MIN]).collect());
                    // (int) of the units is what the weapon has of them.
                    let p = Pulled { shot: 1, bay: PartId(0), by: By::Crew(Who::Own, 0), round: b.lens, count: b.units as u32, quality: b.quality, from: b.emitter, aim: b.aim, on_target: r.aim, at: 0 };
                    let mut field = Field {
                        own: Some(Party::Crewed(Crewed { ship: shooter, asks: &asks, can: None, known: None })),
                        foe: Some(Party::Crewed(Crewed { ship: target, asks: &asks, can: Some(&mut can), known: None })),
                        dice: &mut dice,
                        by: None,
                        now: 1_000,
                    };
                    let e = strike(&mut field, Who::Own, &p, &round_info(b.lens).unwrap(), range, sensors).unwrap();
                    let lies = field.lies(Who::Own);
                    let mut say = |what: &str, game: String, ours: String| wrong.push(format!("line {line}, lens {}: {what}: the game's {game}, ours {ours}", b.lens));
                    if distance(&lies.place_out(&b.ended), &e.to) > 1e-3 {
                        say("where the line ends", format!("{:?}", b.ended), format!("{:?}", lies.place_in(&e.to)));
                    }
                    let hit = !b.hits.is_empty();
                    if hit == e.hits.is_empty() {
                        say("whether it hit", hit.to_string(), format!("{:?}", e.came));
                        continue;
                    }
                    // Of a miss only whether it ended at the aim is known.
                    let what = met(&e, &lies.place_out(&b.aim));
                    if hit && b.what != what {
                        say("what it met", b.what.to_string(), what.to_string());
                    }
                    let theirs = b.hits.iter().flat_map(|h| h.got).fold([0.0; 3], |s, g| std::array::from_fn(|k| s[k] + f64::from(g[k])));
                    let ours = e.hits.iter().fold([0.0; 3], |s: [f64; 3], h| [s[0] + h.shield[0] + h.shield[1], s[1] + h.armor[0] + h.armor[1], s[2] + h.damage[0] + h.damage[1]]);
                    // Of a stun the game tells what got through before it is quartered.
                    let share = if b.lens == 309 { 4.0 } else { 1.0 };
                    if (theirs[0] - ours[0]).abs() >= 2.0 || (theirs[1] - ours[1]).abs() >= 2.0 || (theirs[2] - ours[2] * share).abs() >= 2.0 * share {
                        say("shield, armor, through", format!("{theirs:?}"), format!("{ours:?}"));
                    }
                    let left = field.dice.roll(0, 1, 0);
                    if left != i32::MIN {
                        say("throws left", "none".into(), left.to_string());
                    }
                }
                _ => {}
            }
        }
        println!("{}: {beams} beams, {} apart", f.display(), wrong.len());
        wrong.iter().take(12).for_each(|w| println!("  {w}"));
        (compared, apart) = (compared + beams, apart + wrong.len());
    }
    assert!(compared > 0, "there are no recorded beams");
    assert_eq!(apart, 0);
}
