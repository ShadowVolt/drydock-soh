// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, (c) 2026 OpenShores, Shores of Hazeron License (see NOTICE).
//! The weather maps by the game's own code (a recorder of the game code (not in this repository), `*.weather`; its README has the form), held against ours. `DRYDOCK_PLANETS` names the folder.
//! Not held, as ours keeps none of it: the other numbers of the profile, the sea level's pressure, the ranges and the wind.

use super::super::said::{self, Said};
use super::super::world::{AirKind, HOME, OTHER, ROLLED, START_ON_LAND};
use super::*;

/// As near as the port can be without the C library's float functions: bars, and natural logarithms of them.
const BARS: f64 = 1e-6;
const LOGS: f64 = 1e-5;
const SHARE: f64 = 1e-6;

/// AtmosphereColorStatic (OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworld.cpp:1007-1090), for the two airs ours may have. A globe seeds it with its id (daworldglobe.cpp:7446). Drydock's worlds have a chosen color, so this is the reader's alone.
fn air_color(kind: AirKind, density: u32, id: u32) -> [u8; 3] {
    if density == 0 {
        return [160, 80, 0];
    }
    let (middle, faces, down) = match kind {
        AirKind::Standard => (225, 61, -31),
        AirKind::Tainted => (205, 101, -51),
    };
    let mut dice = AuDice(id);
    std::array::from_fn(|_| (middle + dice.roll(faces, down)).clamp(0, 255) as u8)
}

/// A `moisture`, `pressure` or `logs` line: its row, then the row's numbers.
fn row<T: Copy + Into<f64>>(said: &mut Said, line: usize, what: &'static str, of: &[f64], ours: &[T], wide: usize, within: f64) {
    let y = of[0] as usize;
    let mine = ours.chunks_exact(wide).nth(y).unwrap_or_default();
    said.hold_all(|| format!("line {line}, row {y}"), what, &of[1..], mine, within);
}

fn compare(name: &str, text: &str) -> Said {
    let mut said = Said::new(name);
    let mut id = 0;
    let mut gen = 0;
    let mut of_world: Option<Rolled> = None;
    let mut map: Option<WeatherMap> = None;
    let (mut vapor, mut pressure) = (vec![], vec![]);
    for (n, words) in said::lines(text) {
        let word = words[0];
        let of = |from: usize, least: usize| said::numbers(name, n, &words[from..], least);
        match (word, &of_world, &map) {
            // weather <world> <id> <genseed>
            ("asked", ..) => [id, gen] = [3, 4].map(|k| said::numbers(name, n, &words[k..=k], 1)[0] as u32),
            ("planet", ..) => {
                let k = said::world(&of(2, 5)).unwrap_or_else(|| panic!("{name} line {n}: a world Drydock can't be"));
                let k = Rolled { seed: gen, air_color: air_color(k.air_kind, k.air, id), ..k };
                map = weather(&k);
                if k.air > 0 && k.water > 0 {
                    let wide = (2 * k.radius).min(240) as usize * 5;
                    let tall = wide / 2;
                    let mut dice = AuDice(k.seed);
                    vapor = moisture(&k, &mut dice.clone(), Profile::of(&k).cloud_scale, wide, tall);
                    dice.next();
                    pressure = pressures(&k, &mut dice, wide, tall);
                }
                of_world = Some(k);
            }
            // A world without air has a profile of the game's defaults, and no weather.
            ("profile", Some(k), _) if k.air > 0 => {
                let (theirs, ours) = (of(1, 5), Profile::of(k));
                said.hold(|| format!("line {n}"), "cloudScale", theirs[0], f64::from(ours.cloud_scale), SHARE);
                said.hold_all(|| format!("line {n}"), "cloudColor", &theirs[2..5], &ours.cloud_color, SHARE);
            }
            ("layers", _, Some(m)) => {
                let theirs = of(1, 2);
                said.hold(|| format!("line {n}"), "the low clouds' height", theirs[0], f64::from(m.low), 1e-3);
                said.hold(|| format!("line {n}"), "the middle clouds' height", theirs[1], f64::from(m.low + m.lift * 2.0), 1e-3);
            }
            ("size", _, Some(m)) => said.hold_all(|| format!("line {n}"), "the map's size", &of(1, 2), &[m.wide, m.tall], 0.0),
            ("none", ..) => said.hold(|| format!("line {n}"), "a world without weather has a map", 0.0, f64::from(u8::from(map.is_some())), 0.0),
            ("volume", _, Some(m)) => said.hold(|| format!("line {n}"), "m_VolLogRh", of(1, 1)[0], f64::from(m.log_rh), LOGS),
            ("moisture", _, Some(m)) => row(&mut said, n, "moisture", &of(1, 1), &vapor, m.wide as usize, BARS),
            ("pressure", _, Some(m)) => row(&mut said, n, "pressure", &of(1, 1), &pressure, m.wide as usize, BARS),
            ("logs", _, Some(m)) => row(&mut said, n, "the volume's logarithms", &of(1, 1), &m.logs, m.wide as usize * 2, LOGS),
            // Rows of a world we found no weather for.
            ("moisture" | "pressure" | "logs" | "volume", Some(_), None) => said.hold(|| format!("line {n}"), "a map where we have none", 1.0, 0.0, 0.0),
            _ => {}
        }
    }
    said
}

#[test]
fn the_weather_is_the_games() {
    let all: Vec<Said> = said::files(".weather").iter().map(|(name, path)| compare(name, &std::fs::read_to_string(path).unwrap())).collect();
    said::finish(&all);
}

/// A tool to pick `ROLLED`'s seeds with, not a check: how much of the sky of Home and of the other star's planet is clouded under each of the first 64 seeds, as cells whose vapor is over saturation.
/// The picks it is read with: 25 to 45 percent at Home, 5 to 15 at the other. `drift`: an odd seed's clouds go the other way, and 1 to 3 times the speed against .1 to 1.
#[test]
#[ignore = "a tool to pick seeds with: run it by name, with --ignored --nocapture"]
fn how_clouded_each_seed_is() {
    let share = |k: usize, seed: u32| {
        let w = weather(&Rolled { seed, ..ROLLED[k] });
        w.map_or((0.0, 0.0), |w| {
            // Of the whole map, and of the cells within 15 degrees of the start on land, as they stand before any drift.
            let start = START_ON_LAND.unwrap_or([1.0, 0.0, 0.0]);
            let (wide, tall) = (w.wide as usize, w.tall as usize);
            let (mut all, mut near, mut of_near) = (0, 0, 0);
            for (i, c) in w.logs.chunks_exact(2).enumerate() {
                let longitude = (i % wide) as f64 / wide as f64 * std::f64::consts::TAU;
                let latitude = ((i / wide) as f64 + 0.5) / tall as f64 * std::f64::consts::PI - std::f64::consts::FRAC_PI_2;
                let way = [cos(latitude) * cos(longitude), cos(latitude) * crate::js::jsmath::sin(longitude), crate::js::jsmath::sin(latitude)];
                let close = way[0] * start[0] + way[1] * start[1] + way[2] * start[2] > cos(15.0 * std::f64::consts::PI / 180.0);
                let clouded = c[1] > c[0];
                all += usize::from(clouded);
                of_near += usize::from(close);
                near += usize::from(close && clouded);
            }
            (100.0 * all as f64 / (wide * tall) as f64, 100.0 * near as f64 / of_near.max(1) as f64)
        })
    };
    println!("seed  {:>12}  near start  {:>12}  drift", ROLLED[HOME].name, ROLLED[OTHER].name);
    for seed in 0..64 {
        let part = f64::from(seed % 1_001) / 1_000.0;
        let drift = if seed & 1 == 1 { 1.0 + 2.0 * part } else { -(0.1 + 0.9 * part) };
        let (home, near) = share(HOME, seed);
        println!("{seed:4}  {home:11.1}%  {near:9.1}%  {:11.1}%  {drift:5.2}", share(OTHER, seed).0);
    }
}
