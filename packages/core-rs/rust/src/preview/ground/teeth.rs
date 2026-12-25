// SPDX-License-Identifier: MIT
//! How far the drawn ground is off the true one where it breaks: along a crater's rim, in height, and along a shore, sideways. In feet, and in pixels of a picture 1,087 high that shows 60 degrees.

use super::super::outside::Setting;
use super::super::world::{HOME, MOON};
use super::*;
use crate::vec3::add;
use std::f64::consts::TAU;
use std::time::Instant;

const PIXELS_A_RADIAN: f64 = 941.0;

/// The faces shown for an eye on one globe, by tile: the tile's middle way, how far it reaches as a cosine, and each face's corners.
struct Shown {
    tiles: Vec<(Vec3, f64, Vec<[Corner; 3]>)>,
    points: usize,
}
#[derive(Clone, Copy)]
struct Corner {
    /// From the globe's middle, in the world's frame.
    from: Vec3,
    high: f64,
}

fn shown(w: &World, of: usize, eye: &Vec3) -> Shown {
    let g = &w.globes[of];
    let d = w.ground_for(eye, &[], 10_000);
    assert!(!d.more);
    let made: BTreeMap<Tile, &Patch> = d.made.iter().map(|(t, p)| (*t, p)).collect();
    let mut points = 0;
    let shared = cuts();
    let tiles = d
        .show
        .iter()
        .filter(|(t, _)| usize::from(t.of) == of)
        .map(|(t, cut)| {
            let p = made[t];
            points += p.ground.len();
            let corners: Vec<Corner> = p.ground.iter().zip(&p.corners).map(|(at, c)| Corner { from: sub(&add(&p.at, &at.map(f64::from)), &g.middle), high: f64::from(c[0]) }).collect();
            let half = f64::from(CELLS) / 2.0;
            let middle = g.out_of_own(&t.way(half, half));
            let reach = corners.iter().map(|c| dot(&unit_div(&c.from), &middle)).fold(1.0, f64::min);
            let faces = p.faces_for(*cut, &shared).chunks(3).filter(|f| f[0] != f[1] && f[1] != f[2] && f[2] != f[0]).map(|f| [0, 1, 2].map(|k| corners[usize::from(f[k])])).collect();
            (middle, reach, faces)
        })
        .collect();
    Shown { tiles, points }
}

impl Shown {
    /// How far from the globe's middle the drawn ground is along a way.
    fn far(&self, way: &Vec3) -> Option<f64> {
        for (middle, reach, faces) in &self.tiles {
            if dot(middle, way) < reach - 1e-9 {
                continue;
            }
            for f in faces {
                let [a, b, c] = f.map(|c| c.from);
                let sides = [cross(&a, &b), cross(&b, &c), cross(&c, &a)].map(|n| dot(&n, way));
                if sides.iter().all(|s| *s >= -1e-3) {
                    let n = cross(&sub(&b, &a), &sub(&c, &a));
                    let along = dot(&n, way);
                    if along > 0.0 {
                        return Some(dot(&n, &a) / along);
                    }
                }
            }
        }
        None
    }
}

/// The largest and the middling of a list of misses.
fn said(mut of: Vec<f64>) -> String {
    of.sort_unstable_by(f64::total_cmp);
    match of.last() {
        Some(most) => format!("{:.2} at most, {:.2} in the middle", most, of[of.len() / 2]),
        None => "none".into(),
    }
}

/// Of a rim that is seen `far` from its crest: every `1/many` of the way round, how far the drawn ground is off, in feet and pixels.
fn rim(w: &World, k: usize, s: &Shown, eye: &Vec3, radii: f64, within: f64) -> [Vec<f64>; 2] {
    let g = &w.globes[MOON];
    let c = g.terrain.unwrap().craters[k];
    let x = unit_div(&cross(&c.at, &[0.3, 0.5, 0.8]));
    let y = cross(&c.at, &x);
    let floor = g.radius + f64::from(c.bottom);
    let half = f64::from(c.radius) * radii / 2.0 / floor;
    let (out, up) = (2.0 * half * (1.0 - half * half).sqrt(), 1.0 - 2.0 * half * half);
    let mut all = [vec![], vec![]];
    for a in (0..1_440).map(|n| f64::from(n) * TAU / 1_440.0) {
        let own = add_scaled(&add_scaled(&scale(&c.at, up), &x, a.cos() * out), &y, a.sin() * out);
        let way = g.out_of_own(&own);
        let high = g.radius + w.heights(MOON, &way).0;
        let away = distance(eye, &add_scaled(&g.middle, &way, high));
        if away > within {
            continue;
        }
        if let Some(drawn) = s.far(&way) {
            all[0].push((drawn - high).abs());
            all[1].push((drawn - high).abs() / away.max(3.0) * PIXELS_A_RADIAN);
        }
    }
    all
}

#[test]
#[ignore = "prints how far off rims are; slow"]
fn how_far_off_the_rims_are() {
    let w = World::of(Setting::Ground, 0.0);
    let g = &w.globes[MOON];
    let land = g.terrain.unwrap();
    for (name, over, out) in [("115 m over the middle", 377.0, 0.0), ("115 m over the rim", 377.0, 1.0), ("1,300 m over the middle", 4_265.0, 0.0), ("on the rim", 5.5, 1.0)] {
        let mut feet = [vec![], vec![]];
        let mut pixels = [vec![], vec![]];
        let (mut points, mut tiles) = (0, 0);
        for (k, c) in land.craters.iter().enumerate() {
            let x = unit_div(&cross(&c.at, &[0.3, 0.5, 0.8]));
            let y = cross(&c.at, &x);
            let radius = f64::from(c.radius);
            let on = |far: f64| g.out_of_own(&unit_div(&add_scaled(&add_scaled(&c.at, &x, 0.8 * far * radius / g.radius), &y, 0.6 * far * radius / g.radius)));
            let high = g.radius + w.heights(MOON, &on(1.0)).0 + over;
            let eye = add_scaled(&g.middle, &on(out), high);
            let s = shown(&w, MOON, &eye);
            points += s.points;
            tiles += s.tiles.len();
            for (radii, to) in [(1.0, 0), (0.9, 1), (0.97, 1), (1.03, 1), (1.1, 1)] {
                let [a, b] = rim(&w, k, &s, &eye, radii, f64::INFINITY);
                feet[to].extend(a);
                pixels[to].extend(b);
            }
        }
        let n = land.craters.len();
        let [a, b] = feet.map(said);
        let [c, d] = pixels.map(said);
        println!("RIM {name}: crest {a} ft, {c} px; beside it {b} ft, {d} px; {} points in {} tiles", points / n, tiles / n);
    }
}

/// How far a place, counted from the globe's middle, is from where the ground is at a height, to a `step`.
fn sideways(high: &impl Fn(&Vec3) -> f64, p: &Vec3, level: f64, step: f64) -> f64 {
    let way = unit_div(p);
    let under = high(&way) < level;
    let x = unit_div(&cross(&way, &[0.6, 0.0, 0.8]));
    let y = cross(&way, &x);
    let same = |r: f64| {
        (0..24).all(|k| {
            let a = f64::from(k) * TAU / 24.0;
            (high(&unit_div(&add_scaled(&add_scaled(p, &x, a.cos() * r), &y, a.sin() * r))) < level) == under
        })
    };
    (0..).map(|k| f64::from(k) * step).find(|r| *r >= 80.0 || !same(*r)).unwrap_or(80.0)
}

/// Before faces were cut along them, a rim was up to 35 ft too low and the shore 5 ft off, of cells of 8 ft (`how_far_off_...` below).
#[test]
fn a_rim_and_a_shore_are_drawn_without_teeth() {
    let w = World::of(Setting::Ground, 0.0);
    let g = &w.globes[MOON];
    let c = g.terrain.unwrap().craters[0];
    let own = unit_div(&add_scaled(&c.at, &unit_div(&cross(&c.at, &[0.3, 0.5, 0.8])), f64::from(c.radius) / g.radius));
    let eye = add_scaled(&g.middle, &g.out_of_own(&own), g.radius + w.heights(MOON, &g.out_of_own(&own)).0 + 5.5);
    let [feet, _] = rim(&w, 0, &shown(&w, MOON, &eye), &eye, 1.0, f64::INFINITY);
    assert!(feet.len() > 1_000 && feet.iter().all(|off| *off < 0.5), "{}", said(feet));

    let g = &w.globes[HOME];
    let (eye, high) = (add_scaled(&g.middle, &shore_way(&w), g.radius + 6.0), |way: &Vec3| w.heights(HOME, way).0 - w.heights(HOME, way).1);
    let s = shown(&w, HOME, &eye);
    // The ends of the faces' sides that lie at the sea's level.
    let on: Vec<Vec3> = s.tiles.iter().flat_map(|t| &t.2).flatten().filter(|c| c.high == 0.0 && distance(&add(&c.from, &g.middle), &eye) < 300.0).map(|c| c.from).collect();
    assert!(on.len() > 100, "{}", on.len());
    let feet: Vec<f64> = on.iter().step_by(on.len() / 100).map(|p| sideways(&high, p, 0.0, 0.1)).collect();
    assert!(feet.iter().all(|off| *off < 0.5), "{}", said(feet));
}

/// A shore at 44 degrees north, 14.6 west, in the world's frame.
fn shore_way(w: &World) -> Vec3 {
    let (lat, lon) = (44.0f64.to_radians(), (-14.6f64).to_radians());
    w.globes[HOME].out_of_own(&[lat.cos() * lon.cos(), lat.cos() * lon.sin(), lat.sin()])
}

#[test]
#[ignore = "prints how far off a shore is; slow"]
fn how_far_off_the_shore_is() {
    let w = World::of(Setting::Ground, 0.0);
    let g = &w.globes[HOME];
    let way = shore_way(&w);
    let high = |way: &Vec3| {
        let (ground, sea) = w.heights(HOME, way);
        ground - sea
    };
    for (name, over, within) in [("standing", 5.5, 300.0), ("115 m", 377.0, 1_500.0), ("1,300 m", 4_265.0, 6_000.0)] {
        let eye = add_scaled(&g.middle, &way, g.radius + high(&way).max(0.0) + over);
        let s = shown(&w, HOME, &eye);
        for level in [0.0, -1.0, -5.0, 2.0] {
            for (by, bend) in [("straight", 1.0), ("by roots", 0.5)] {
                let bent = |h: f64| h.signum() * h.abs().powf(bend);
                let mut places = vec![];
                for f in s.tiles.iter().flat_map(|t| &t.2) {
                    let v = f.map(|c| bent(c.high) - bent(level));
                    for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                        if (v[a] < 0.0) != (v[b] < 0.0) {
                            let t = v[a] / (v[a] - v[b]);
                            places.push(add_scaled(&scale(&f[a].from, 1.0 - t), &f[b].from, t));
                        }
                    }
                }
                places.retain(|p| distance(&add(p, &g.middle), &eye) < within);
                let step = (places.len() / 600).max(1);
                let (mut feet, mut pixels) = (vec![], vec![]);
                for p in places.iter().step_by(step) {
                    let r = sideways(&high, p, level, if over < 1_000.0 { 0.25 } else { 0.5 });
                    feet.push(r);
                    pixels.push(r / distance(&add(p, &g.middle), &eye).max(3.0) * PIXELS_A_RADIAN);
                }
                println!("SHORE {name}, {level} ft, {by}: {} of {} places: {} ft, {} px", feet.len(), places.len(), said(feet), said(pixels));
            }
        }
        println!("SHORE {name}: {} points in {} tiles", s.points, s.tiles.len());
    }
}

#[test]
#[ignore = "prints how long tiles take"]
fn how_long_a_tile_takes() {
    let w = World::of(Setting::Ground, 0.0);
    let g = &w.globes[MOON];
    let mut tiles = vec![];
    for c in &g.terrain.unwrap().craters {
        let eye = add_scaled(&g.middle, &g.out_of_own(&c.at), g.radius + 900.0);
        tiles.extend(w.ground_for(&eye, &[], 10_000).show.iter().filter(|s| usize::from(s.0.of) == MOON).map(|s| s.0));
    }
    let (rims, plain): (Vec<Tile>, Vec<Tile>) = tiles.iter().partition(|t| {
        let own = |i: f64, j: f64| t.way(i, j);
        g.terrain.unwrap().craters.iter().any(|c| {
            let inside = |i, j| length(&sub(&own(i, j), &c.at)) * g.radius < f64::from(c.radius);
            let all = f64::from(CELLS);
            let first = inside(0.0, 0.0);
            [(all, 0.0), (0.0, all), (all, all)].iter().any(|(i, j)| inside(*i, *j) != first)
        })
    });
    let home = &w.globes[HOME];
    let eye = add_scaled(&home.middle, &shore_way(&w), home.radius + 377.0);
    let shores = w.ground_for(&eye, &[], 10_000).made.iter().filter(|(t, p)| usize::from(t.of) == HOME && p.corners.iter().any(|c| c[0] < 0.0) && p.corners.iter().any(|c| c[0] > 0.0)).map(|m| m.0).collect();
    for (name, of) in [("with a rim", rims), ("without", plain), ("with a shore", shores)] {
        let from = Instant::now();
        let points: usize = of.iter().map(|t| w.patch(t).ground.len()).sum();
        println!("TIME {name}: {} tiles, {:.2} ms each, {} points each", of.len(), from.elapsed().as_secs_f64() * 1e3 / of.len() as f64, points / of.len());
    }
}
