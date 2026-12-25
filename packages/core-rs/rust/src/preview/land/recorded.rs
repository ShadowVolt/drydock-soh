// SPDX-License-Identifier: MIT
//! The land by the game's own code, as a recorder of the game code (not in this repository) recorded it (its README has the form: a word, then numbers), held against ours. `DRYDOCK_PLANETS` names the folder of the answers; without it nothing would be compared, and the case says so.
//! Every file is read through before anything is said, so that one run shows all there is.

use super::*;
use crate::format::errors::SohError;

/// A line: its word, a name that may follow it, and its numbers.
struct Line {
    at: usize,
    word: String,
    name: Option<String>,
    of: Vec<f64>,
}

fn read(text: &str) -> Result<Vec<Line>, SohError> {
    let lines = text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty() && !["asked", "by"].contains(&l.split(' ').next().unwrap_or_default()));
    lines
        .map(|(k, l)| {
            let mut words = l.split_ascii_whitespace().peekable();
            let word = words.next().unwrap_or_default().to_owned();
            let name = words.next_if(|w| w.parse::<f64>().is_err()).map(str::to_owned);
            let of = words.map(|w| w.parse::<f64>().map_err(|_| SohError::new(format!("Line {} of the recorded land: \"{w}\" isn't a number.", k + 1)))).collect::<Result<_, _>>()?;
            Ok(Line { at: k + 1, word, name, of })
        })
        .collect()
}

/// What of a file isn't the game's.
struct Said {
    file: String,
    compared: usize,
    /// By what it was: how often, and the farthest off, with its line.
    off: std::collections::BTreeMap<&'static str, (usize, f64, usize)>,
}

impl Said {
    fn hold(&mut self, line: usize, what: &'static str, theirs: f64, ours: f64, within: f64) {
        self.compared += 1;
        let off = (theirs - ours).abs();
        // Not a number is off as well.
        if !(off <= within) {
            let worst = self.off.entry(what).or_insert((0, 0.0, line));
            worst.0 += 1;
            if !(off <= worst.1) {
                (worst.1, worst.2) = (off, line);
            }
        }
    }
    fn hold_all(&mut self, line: usize, what: &'static str, theirs: &[f64], ours: &[f64], within: f64) {
        assert_eq!(theirs.len(), ours.len(), "{} line {line}: {what}", self.file);
        for (a, b) in theirs.iter().zip(ours) {
            self.hold(line, what, *a, *b, within);
        }
    }
}

fn own(latitude: f64, longitude: f64) -> Vec3 {
    let round = cos(latitude);
    [round * cos(longitude), round * sin(longitude), sin(latitude)]
}
fn style(n: f64) -> Option<Style> {
    Style::ALL.get(n as usize).copied().filter(|_| n >= 0.0)
}
fn place(l: &Line, from: usize) -> Vec3 {
    [l.of[from], l.of[from + 1], l.of[from + 2]]
}

/// A thousandth of what a height is held to, as a share of the tree line.
const SHARE: f64 = 1e-12;
const FEET: f64 = 1e-6;
/// AuGeoCrater counts in floats: the last bit of one of some hundred feet, four times as large on the steepest wall.
const CRATER_FEET: f64 = 1e-3;

/// TreeLineMSL of a globe of that radius.
fn tree_line(radius: u32) -> f64 {
    Rolled { radius, ..super::super::world::ROLLED[0] }.tree_line()
}

fn compare(file: String, lines: &[Line]) -> Said {
    let mut said = Said { file, compared: 0, off: Default::default() };
    let (mut p, mut radius): (Option<Params>, u32) = (None, 0);
    let mut crater: Option<Crater> = None;
    // Every crater of the file, in its order: a whole moon's. And how far its other landforms reach, which Drydock hasn't: from one end to the other, so many feet.
    let mut all = vec![];
    let mut others: Vec<(Vec3, Vec3, f64)> = vec![];
    let (mut clear, mut reached, mut shown) = (0, 0, false);
    for l in lines {
        let (n, of) = (l.at, &l.of);
        match (l.word.as_str(), &p) {
            ("world", _) => {
                radius = of[4] as u32;
                p = Some(Params::from_numbers([of[0], of[1], of[2], of[3]], radius, of[5] as u32, style(of[6])));
            }
            ("made", Some(p)) => {
                said.hold(n, "the style", of[0], Style::ALL.iter().position(|s| *s == p.style).map_or(-1.0, |k| k as f64), 0.0);
                said.hold_all(n, "the levels", &of[1..], &[p.sea_shift, p.land_top, p.sea_bottom, p.veg_mean, p.zones as f64], SHARE);
            }
            ("moistures", Some(p)) => said.hold_all(n, "the spread of moisture", of, &p.moisture_cdf, SHARE),
            ("zone", Some(p)) => said.hold_all(n, "a zone's spread of moisture", &of[1..], &p.zone_cdf[of[0] as usize], SHARE),
            ("step", Some(p)) => {
                let unit = own(of[0], of[1]);
                let (at, seed) = p.domain(&unit);
                said.hold_all(n, "Domain", &of[2..5], &at, 1e-10);
                said.hold(n, "its seed", of[5], f64::from(seed), 0.0);
                let shaped = p.shape(&at, seed);
                said.hold(n, "Shape", of[6], shaped.high, SHARE);
                let slope = p.shape_slope(&shaped);
                said.hold_all(n, "ShapeGradient", &of[7..10], &slope, 1e-11);
                said.hold(n, "Gullies", of[10], gullies(&at, &slope, &unit, seed.wrapping_add(211), 11.0), 1e-9);
                said.hold_all(n, "Relief", &of[11..], &[0.1, 0.5, 1.1].map(|land| p.relief(&at, seed, land)), SHARE);
            }
            // A place of a world: seven numbers. Those of the craters' files have others.
            ("at", Some(p)) if of.len() == 7 && crater.is_none() => {
                let unit = own(of[0], of[1]);
                let altitude = p.altitude(&unit);
                said.hold(n, "a height, in feet", of[2] * tree_line(radius), altitude * tree_line(radius), FEET);
                let moist = p.moisture(&unit, of[2]);
                said.hold(n, "Moisture", of[3], moist, SHARE);
                // Of the game's own moisture, as between two steps a hair of it counts for much more.
                said.hold(n, "VegetationFactor", of[4], p.vegetation(of[3]), 1e-9);
                said.hold(n, "VegetationRank", of[5], rank(&p.moisture_cdf, of[3]), 1e-9);
                // By the game's longitude: some of the places lie on the very line between two zones.
                said.hold(n, "GrowthFloor", of[6], p.growth_in(p.zone(of[1]), of[3]), 1e-9);
            }
            ("style", _) => said.hold(n, "GetStyle", of[4], Style::ALL.iter().position(|s| *s == style_of(of[0], of[1], of[2] as u32, of[3])).map_or(-1.0, |k| k as f64), 0.0),
            ("noise", _) if of.len() == 19 => {
                let (at, seed) = (place(l, 0), of[3] as u32);
                let [x, y, z] = at.map(|x| x.floor() as i32);
                said.hold(n, "Hash", of[4], f64::from(hash(x, y, z, seed)), 0.0);
                let c = Cell::at(spot(&at), seed);
                said.hold(n, "Noise", of[5], c.value(), 0.0);
                said.hold_all(n, "its derivative", &of[6..9], &c.slope(), 0.0);
                let (octaves, gain) = (of[9] as u32, of[10]);
                said.hold(n, "Fbm", of[11], fbm(at, seed, octaves, gain), 0.0);
                let (mut q, mut slopes) = (scale(&at, 1.2), vec![]);
                for i in 0..octaves {
                    slopes.push(Cell::at(spot(&q), seed.wrapping_add(i * 101)).slope());
                    q = turned(&q);
                }
                said.hold_all(n, "FbmGradient", &of[12..15], &slope_of(&slopes, gain, 1.2), 0.0);
                said.hold(n, "ErodedFbm", of[15], eroded_fbm(at, seed, octaves, gain).0, 0.0);
                said.hold(n, "Ridged", of[16], ridged(at, seed, octaves, gain), 0.0);
                said.hold(n, "Terrace", of[18], terrace(of[17], 4.0, 1.6), 0.0);
            }
            ("planet", _) => radius = of[0] as u32,
            // A moon's, without water.
            ("land", _) if of.len() == 4 && radius > 0 => p = Some(Params::from_numbers([of[0], of[1], of[2], of[3]], radius, 0, None)),
            // Nine digits bring a float back to its bits, so it is held as one.
            ("feet", _) => said.hold(n, "the tree line", f64::from(of[2] as f32), tree_line(radius), 0.0),
            ("is", _) => {
                crater = (l.name.as_deref() == Some("Crater")).then(|| Crater { at: own(of[0], of[1]), radius: of[2] as f32, debris: of[3] as f32, bottom: of[4] as f32 });
                all.extend(crater);
                // AuGeoLandform::Extent (augeolandform.cpp:377-449); a quarter more and 10 m is what OutOfReach leaves it (:459).
                if let (Some(kind), 9) = (l.name.as_deref(), of.len()) {
                    let extent = match kind {
                        "CraterChain" => of[5] * 2.0,
                        "Basin" => of[4] * 1.3,
                        "RayCrater" => of[4] * 4.3,
                        "GreatCrater" => of[4] * 2.0,
                        _ => panic!("line {n}: how far does a {kind} reach?"),
                    };
                    let from = own(of[0], of[1]);
                    let to = if kind == "CraterChain" { own(of[2], of[3]) } else { from };
                    others.push((from, to, extent * 1.25 + 10.0 * FEET_PER_METER));
                }
            }
            ("at", Some(p)) if of.len() <= 5 => {
                let unit = own(of[0], of[1]);
                said.hold(n, "a moon's height, in feet", of[2], p.altitude(&unit) * tree_line(radius), FEET);
                // Whole moons have four numbers, after landforms of other kinds as well: the last is the height with every crater dug, one into the other (AuGeologicalFeatures::AdjustAltMSLUndeveloped, augeologicalfeature.cpp:506-512). Dug here into the game's own bare height.
                // Held where no other landform reaches.
                if of.len() == 4 && !all.is_empty() {
                    let sea_level = f64::from(radius) * 100.0 * FEET_PER_METER;
                    let near = others.iter().any(|(from, to, reach)| {
                        (0..=256).any(|k| {
                            let share = f64::from(k) / 256.0;
                            let at = unit_div(&add_scaled(&scale(from, 1.0 - share), to, share));
                            length(&sub(&at, &unit)) * sea_level < *reach
                        })
                    });
                    if near {
                        reached += 1;
                    } else {
                        clear += 1;
                        let dug = all.iter().fold(of[2], |high, c: &Crater| c.dug(sea_level, &unit, high));
                        if !shown && !((of[3] - dug).abs() <= CRATER_FEET) {
                            shown = true;
                            println!("{}: under its craters, line {n}: theirs {}, ours {dug}", said.file, of[3]);
                        }
                        said.hold(n, "a moon's height under its craters, in feet", of[3], dug, CRATER_FEET);
                    }
                }
                if let (Some(c), 5) = (&crater, of.len()) {
                    let sea_level = f64::from(radius) * 100.0 * FEET_PER_METER;
                    said.hold_all(n, "a crater, in feet", &of[3..], &[c.dug(sea_level, &unit, of[2]), c.dug(sea_level, &unit, 0.0)], CRATER_FEET);
                }
            }
            _ => {}
        }
    }
    if clear + reached > 0 {
        println!("{}: under its craters, {clear} places held and {reached} passed over, as another landform reaches them", said.file);
    }
    said
}

#[test]
fn the_land_is_the_games() {
    let folder = std::path::PathBuf::from(std::env::var("DRYDOCK_PLANETS").expect("DRYDOCK_PLANETS names no folder, so nothing was compared"));
    // Colors, weather and candidates are others'.
    let ours = |name: &str| name.ends_with(".land") || (name.ends_with(".txt") && ["styles", "noise", "crater", "moon-"].iter().any(|w| name.starts_with(w)));
    let mut files: Vec<_> = std::fs::read_dir(&folder).unwrap().map(|e| e.unwrap().path()).filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(ours)).collect();
    files.sort();
    let lands = files.iter().filter(|p| p.extension().is_some_and(|e| e == "land")).count();
    assert!(lands >= 6, "{lands} recorded lands in {}", folder.display());
    let mut wrong = vec![];
    for f in &files {
        let name = f.file_name().unwrap().to_string_lossy().into_owned();
        let said = compare(name, &read(&std::fs::read_to_string(f).unwrap()).unwrap());
        assert!(said.compared > 100, "{} has next to nothing in it", said.file);
        println!("{}: {} numbers compared", said.file, said.compared);
        wrong.extend(said.off.iter().map(|(what, (many, far, line))| format!("{}: {what} is off {many} times, by {far:e} at most, line {line}", said.file)));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
