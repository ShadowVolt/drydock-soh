// SPDX-License-Identifier: MIT
//! The ground's look by the game's own code (a recorder of the game code (not in this repository), `look.txt` and `*.ground`; its README has the form), held against ours. `DRYDOCK_PLANETS` names the folder.
//! The look is held with no `Wanted`, the game's id and GenSeed apart, and the game's own means of the pictures, so that the colors can be held to the float; our means are held on their own.
//! Left out: worlds Drydock can't be (`said::world`); the far views, whose sea picture is the page's; GetSeaTint, the air's color and the rows of families and schemes, which the recorder throws again itself.

use super::super::land::Params;
use super::super::said::{self, Said};
use super::*;
use crate::render::library_files::LIBRARY_FILES;
use std::collections::HashMap;

/// Colors and shares, which are floats on both sides.
const SHARE: f64 = 1e-6;
const COLOR: f64 = 1e-5;
/// Qt's mean of a picture may be a step of 255 off ours (notes/P3.md).
const MEAN: f64 = 1.0 / 255.0 + 1e-6;
const FEET: f64 = 1e-6;

/// The tiles by their number in the game (`mean` lines): file and mean color.
type Tiles = HashMap<usize, (String, Rgb)>;

fn look_file(name: &str, text: &str) -> Said {
    let mut said = Said::new(name);
    let mut tiles = Tiles::new();
    let mut now: Option<Rolled> = None;
    for (n, words) in said::lines(text) {
        let of = |from: usize, least: usize| said::numbers(name, n, &words[from..], least);
        let place = || format!("line {n}");
        match words[0] {
            "mean" => {
                let (tile, file) = (of_one(name, n, words[1]) as usize, words[2]);
                let c = of(3, 3);
                tiles.insert(tile, (file.to_owned(), [c[0] as f32, c[1] as f32, c[2] as f32]));
                if LIBRARY_FILES.contains(&file) || NEWER.iter().any(|f| f.0 == file) {
                    let ours = LIBRARY_FILES.iter().chain(NEWER.iter().map(|f| &f.0)).find(|f| **f == file).map_or([0.0; 3], |f| mean(f));
                    said.hold_all(place, "a picture's mean", &c, &ours, MEAN);
                }
            }
            "theme" => {
                let of = of(1, 11);
                let ours = Theme::of(of[0] as u32);
                said.hold(place, "a theme like Earth's", of[1], f64::from(u8::from(ours.earth)), 0.0);
                said.hold_all(place, "a theme's sea", &of[5..8], &ours.sea, SHARE);
                said.hold_all(place, "a theme's ground", &of[8..11], &ours.ground, SHARE);
            }
            "earths" => {
                let theirs: std::collections::HashSet<u32> = of(1, 1).iter().map(|g| *g as u32).collect();
                for gen in 1..=2000 {
                    said.hold(|| format!("line {n}, seed {gen}"), "which seeds are like Earth", f64::from(u8::from(theirs.contains(&gen))), f64::from(u8::from(Theme::of(gen).earth)), 0.0);
                }
            }
            "planet" => now = said::world(&of(2, 5)),
            "ground" | "sea" | "terrain" => {
                let Some(world) = now else { continue };
                let of = of(2, 2);
                let id = of[0] as u32;
                let k = Rolled { seed: of[1] as u32, ..world };
                let place = || format!("line {n}, {} {id} {}", words[1], k.seed);
                // Theirs where the recording has it, else ours.
                let means = |file: &'static str| tiles.values().find(|t| t.0 == file).map_or_else(|| mean(file), |t| t.1);
                let whole = |x: bool| f64::from(u8::from(x));
                match words[0] {
                    "ground" => {
                        assert!(of.len() >= 31, "{name} {}: a short ground line", place());
                        let ours = look_by(&k, id, &means);
                        said.hold(place, "like Earth", of[2], whole(Theme::of(k.seed).earth), 0.0);
                        said.hold(place, "the kind of world, its bit", of[7], f64::from(kind(&k)), 0.0);
                        said.hold(place, "the biome's row", of[3], roll_biome(&k, kind(&k), &mut LookRand::new(id)) as f64, 0.0);
                        for (tile, file) in of[8..13].iter().zip(ours.pictures) {
                            let same = tiles.get(&(*tile as usize)).is_some_and(|t| t.0 == file);
                            said.hold(place, "a band's picture", 1.0, whole(same), 0.0);
                        }
                        said.hold(place, "the strength", of[13], f64::from(ours.strength), SHARE);
                        said.hold_all(place, "the palette", &of[14..29], ours.palette.as_flattened(), COLOR);
                    }
                    "sea" => {
                        assert!(of.len() >= 7, "{name} {}: a short sea line", place());
                        let ours = sea_color(&k, id);
                        said.hold(place, "whether it has a sea", of[2], whole(ours.is_some()), 0.0);
                        if let Some((color, strength)) = ours {
                            said.hold_all(place, "the sea's color", &of[3..6], &color, COLOR);
                            said.hold(place, "the sea's strength", of[6], f64::from(strength), SHARE);
                        }
                    }
                    _ => {
                        assert!(of.len() >= 54, "{name} {}: a short terrain line", place());
                        let (least, far) = (of[3], of[4] != 0.0);
                        if far {
                            continue;
                        }
                        let ours = look_by(&k, id, &means);
                        said.hold_all(place, "the terrain's palette", &of[5..20], ours.palette.as_flattened(), COLOR);
                        said.hold(place, "the terrain's strength", of[35], f64::from(ours.strength), SHARE);
                        said.hold(place, "how far sand shows", of[53], f64::from(ours.dry), SHARE);
                        // Shallows are for a piece that goes under the sea's level, and never for a molten one.
                        let shore = ours.sea.filter(|_| least < 0.0 && k.zone != Zone::Inferno);
                        said.hold(place, "whether the piece has a shore", whole(of[44] > 0.0), whole(shore.is_some()), 0.0);
                        if let Some(sea) = shore {
                            said.hold(place, "the water over which it darkens, in feet", of[46], f64::from(sea.over_ft), 1e-3);
                            said.hold_all(place, "the shallows", &of[47..50], &sea.shallow, COLOR);
                            said.hold_all(place, "the deep", &of[50..53], &sea.deep, COLOR);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    said
}

fn of_one(file: &str, line: usize, word: &str) -> f64 {
    said::numbers(file, line, &[word], 1)[0]
}

/// A `.ground` file: places of one world with what grows there and what snow lies.
fn ground_file(name: &str, text: &str) -> Said {
    let mut said = Said::new(name);
    let mut now: Option<Rolled> = None;
    let mut gen = 0;
    let mut terrain: Option<Terrain> = None;
    for (n, words) in said::lines(text) {
        let of = |from: usize, least: usize| said::numbers(name, n, &words[from..], least);
        let place = || format!("line {n}");
        match (words[0], now, &terrain) {
            // ground <world> <id> <genseed> ...
            ("asked", ..) => gen = of_one(name, n, words[4]) as u32,
            ("planet", ..) => {
                now = Some(said::world(&of(2, 5)).map(|k| Rolled { seed: gen, ..k }).unwrap_or_else(|| panic!("{name} line {n}: a world Drydock can't be")));
            }
            ("land", Some(k), _) => {
                let of = of(1, 4);
                let [xoff, yoff, frequency, persistence] = [0, 1, 2, 3].map(|i| of[i] as f32);
                // Kept for the run, as `Terrain` wants its world to be.
                let k: &'static Rolled = Box::leak(Box::new(Rolled { xoff, yoff, frequency, persistence, ..k }));
                terrain = Some(Terrain { of: k, params: Params::make(k), craters: vec![], highest: 0.0, lowest: 0.0, deepest: 0.0 });
            }
            // Sea level's radius, altitude increment, tree line, alpine line, peak line, polar latitude, average foliage.
            ("feet", _, Some(t)) => {
                let (of, k) = (of(1, 7), t.of);
                said.hold_all(place, "a world's measures, in feet", &of[..3], &[k.radius_ft(), k.step(), k.tree_line()], FEET);
                said.hold(place, "the polar latitude", of[5], f64::from(polar(k)), SHARE);
                said.hold(place, "the average foliage", of[6], f64::from(foliage(k)), 0.0);
            }
            // latitude, longitude, height, VegetationAt in whole percents, SnowCoverage.
            ("at", _, Some(t)) => {
                let of = of(1, 5);
                let (latitude, longitude, high) = (of[0], of[1], of[2]);
                let own = [cos(latitude) * cos(longitude), cos(latitude) * sin(longitude), sin(latitude)];
                said.hold(place, "a height, in feet", high, t.params.altitude(&own) * t.of.tree_line(), FEET);
                let grown = f64::from(growth(t, &own, high)) * 100.0;
                if high < 0.0 {
                    // The game has its weeds there; we grow none on purpose.
                    said.hold(place, "growth under the sea", 0.0, grown, 0.0);
                } else {
                    // Theirs is cut to whole percents: ours is as near as it lies to the percent they name.
                    said.hold(place, "growth, in percents", grown.clamp(of[3], of[3] + 1.0), grown, 1e-4);
                }
                said.hold(place, "snow", of[4], f64::from(snow(t.of, &own, high)), COLOR);
            }
            _ => {}
        }
    }
    said
}

#[test]
fn the_look_is_the_games() {
    let read = |path: &std::path::PathBuf| std::fs::read_to_string(path).unwrap();
    let mut all: Vec<Said> = said::files("look.txt").iter().map(|(name, path)| look_file(name, &read(path))).collect();
    all.extend(said::files(".ground").iter().map(|(name, path)| ground_file(name, &read(path))));
    said::finish(&all);
}
