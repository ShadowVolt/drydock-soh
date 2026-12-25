// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) 2026 OpenShores, Shores of Hazeron License (see NOTICE).
//! The land of a globe, the game's own: how high it is and how moist, along a way from the middle (AuTerrainGen, OpenShoresMain@063e763 src/lib/math/auterraingen.h, called **gen** below), with the craters
//! of a moon laid on it. PLANET.md beside this file has what is shared; this is P1's.
//!
//! Places come as ways in the globe's own frame, where gen takes latitude and longitude and makes the same way of them. No ring's half of it is here (`ringScale`).

use super::crew::dice::Dice;
use super::world::{Rolled, FLAT_FT, ROUND_FT};
use crate::format::units::FEET_PER_METER;
use crate::js::jsmath::{asin, atan2, cos, pow, sin};
use crate::vec3::{add, add_scaled, cross, dot, length, scale, sub, unit_div, Vec3};
use std::f64::consts::{PI, TAU};
use std::sync::OnceLock;

named! {
    /// STYLE (gen:18-27), in its order.
    pub enum Style {
        Rolling = "rolling",
        Ridged = "ridged",
        Mesa = "mesa",
        Archipelago = "archipelago",
        Continental = "continental",
        Canyon = "canyon",
    }
}

/// AuTerrainGen::Params (gen:29-55): what `make` works out once for a world.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Params {
    pub xoff: f64,
    pub yoff: f64,
    pub frequency: f64,
    pub persistence: f64,
    pub style: Style,
    pub sea_shift: f64,
    pub land_top: f64,
    pub sea_bottom: f64,
    pub veg_mean: f64,
    pub moisture_cdf: [f64; 33],
    pub zones: usize,
    pub zone_cdf: [[f64; 17]; 4],
}

// ------------------------------------------------------------------ noise
// The operations stand in gen's order, so that every bit is as there but for the last ones of sine, cosine and power. What is done otherwise changes no bit: a hash is made in three steps, of which neighbors share the first two; a slope is worked
// out only where it is used; and where a noise comes up twice at one place, it is asked once.

/// The 12 ways a corner of the noise's lattice can lean (gen:92-98).
const LEANS: [Vec3; 12] = [
    [1.0, 1.0, 0.0],
    [-1.0, 1.0, 0.0],
    [1.0, -1.0, 0.0],
    [-1.0, -1.0, 0.0],
    [1.0, 0.0, 1.0],
    [-1.0, 0.0, 1.0],
    [1.0, 0.0, -1.0],
    [-1.0, 0.0, -1.0],
    [0.0, 1.0, 1.0],
    [0.0, -1.0, 1.0],
    [0.0, 1.0, -1.0],
    [0.0, -1.0, -1.0],
];

/// Hash (gen:81-90) in its three steps, and Mix (:71-79) in the last.
#[inline(always)]
fn hash_x(seed: u32, x: i32) -> u32 {
    (seed ^ 0x9e37_79b9 ^ (x as u32).wrapping_mul(0x85eb_ca6b)).rotate_left(13)
}
#[inline(always)]
fn hash_y(h: u32, y: i32) -> u32 {
    (h ^ (y as u32).wrapping_mul(0xc2b2_ae35)).rotate_left(17)
}
#[inline(always)]
fn hash_z(h: u32, z: i32) -> u32 {
    let mut h = h ^ (z as u32).wrapping_mul(0x27d4_eb2f);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb_352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846c_a68b);
    h ^ (h >> 16)
}
fn hash(x: i32, y: i32, z: i32, seed: u32) -> u32 {
    hash_z(hash_y(hash_x(seed, x), y), z)
}

/// Where a place lies in the noise's lattice: the same for every seed.
#[derive(Clone, Copy)]
struct Spot {
    cell: [i32; 3],
    /// In its cell, 0 to 1, and the same eased.
    off: Vec3,
    ease: Vec3,
}

#[inline(always)]
fn spot(p: &Vec3) -> Spot {
    let floor = p.map(f64::floor);
    let off = sub(p, &floor);
    Spot { cell: floor.map(|x| x as i32), off, ease: off.map(|x| x * x * x * (x * (x * 6.0 - 15.0) + 10.0)) }
}

/// The noise round a place: how the eight corners of its cell lean, x first, and what each gives there.
#[derive(Clone, Copy)]
struct Cell {
    spot: Spot,
    leans: [u8; 8],
    gives: [f64; 8],
}

impl Cell {
    const NONE: Cell = Cell { spot: Spot { cell: [0; 3], off: [0.0; 3], ease: [0.0; 3] }, leans: [0; 8], gives: [0.0; 8] };

    #[inline(always)]
    fn at(s: Spot, seed: u32) -> Cell {
        let [x, y, z] = s.cell;
        let (x1, y1, z1) = (x.wrapping_add(1), y.wrapping_add(1), z.wrapping_add(1));
        let (h0, h1) = (hash_x(seed, x), hash_x(seed, x1));
        let rows = [hash_y(h0, y), hash_y(h1, y), hash_y(h0, y1), hash_y(h1, y1)];
        let mut c = Cell { spot: s, leans: [0; 8], gives: [0.0; 8] };
        let [x, y, z] = s.off;
        for k in 0..8 {
            let lean = hash_z(rows[k & 3], if k < 4 { s.cell[2] } else { z1 }) % 12;
            let from = [if k & 1 == 0 { x } else { x - 1.0 }, if k & 2 == 0 { y } else { y - 1.0 }, if k < 4 { z } else { z - 1.0 }];
            c.leans[k] = lean as u8;
            c.gives[k] = dot(&LEANS[lean as usize], &from);
        }
        c
    }
    /// k1 to k7 (gen:113-114).
    #[inline(always)]
    fn parts(&self) -> [f64; 7] {
        let [a, b, c, d, e, f, g, h] = self.gives;
        [b - a, c - a, e - a, a - b - c + d, a - c - e + g, a - b - e + f, -a + b + c - d + e - f - g + h]
    }
    /// Noise (gen:100-121).
    #[inline(always)]
    fn value(&self) -> f64 {
        let [x, y, z] = self.spot.ease;
        let [k1, k2, k3, k4, k5, k6, k7] = self.parts();
        self.gives[0] + k1 * x + k2 * y + k3 * z + k4 * x * y + k5 * y * z + k6 * z * x + k7 * x * y * z
    }
    /// Its derivative there.
    #[inline(always)]
    fn slope(&self) -> Vec3 {
        let [x, y, z] = self.spot.ease;
        let [k1, k2, k3, k4, k5, k6, k7] = self.parts();
        let d = self.spot.off.map(|x| 30.0 * x * x * (x * (x - 2.0) + 1.0));
        // The leans are whole numbers, so their sums are exact.
        let along = |i: usize| {
            let [a, b, c, d, e, f, g, h] = self.leans.map(|l| LEANS[usize::from(l)][i]);
            a + (b - a) * x + (c - a) * y + (e - a) * z + (a - b - c + d) * (x * y) + (a - c - e + g) * (y * z) + (a - b - e + f) * (z * x) + (b + c + e + h - a - d - f - g) * (x * y * z)
        };
        [along(0) + d[0] * (k1 + k4 * y + k6 * z + k7 * y * z), along(1) + d[1] * (k2 + k5 * z + k4 * x + k7 * z * x), along(2) + d[2] * (k3 + k6 * x + k5 * y + k7 * x * y)]
    }
}

#[inline(always)]
fn noise(p: &Vec3, seed: u32) -> f64 {
    Cell::at(spot(p), seed).value()
}

/// Rotate and RotateT (gen:129-132, :147-150): from an octave to the next, and a slope of it back.
#[inline(always)]
fn turned(p: &Vec3) -> Vec3 {
    let [x, y, z] = *p;
    [(0.80 * y + 0.60 * z) * 2.03, (-0.80 * x + 0.36 * y - 0.48 * z) * 2.03, (-0.60 * x - 0.48 * y + 0.64 * z) * 2.03]
}
#[inline(always)]
fn turned_back(v: &Vec3) -> Vec3 {
    let [x, y, z] = *v;
    [(-0.80 * y + -0.60 * z) * 2.03, (0.80 * x + 0.36 * y + -0.48 * z) * 2.03, (0.60 * x + -0.48 * y + 0.64 * z) * 2.03]
}

/// Fbm (gen:134-145), with the cells of its first `KEPT` octaves for `slope_of`.
#[inline]
fn fbm_kept<const KEPT: usize>(p: Vec3, seed: u32, octaves: u32, gain: f64) -> (f64, [Cell; KEPT]) {
    let mut kept = [Cell::NONE; KEPT];
    let (mut p, mut sum, mut amp, mut norm) = (p, 0.0, 1.0, 0.0);
    for i in 0..octaves {
        if i > 0 {
            amp *= gain;
            p = turned(&p);
        }
        let c = Cell::at(spot(&p), seed.wrapping_add(i * 101));
        sum += c.value() * amp;
        norm += amp;
        if let Some(k) = kept.get_mut(i as usize) {
            *k = c;
        }
    }
    (sum / norm, kept)
}
fn fbm(p: Vec3, seed: u32, octaves: u32, gain: f64) -> f64 {
    fbm_kept::<0>(p, seed, octaves, gain).0
}

/// FbmGradient (gen:152-168) out of the slopes its octaves have, each in its own turn. `wide`: its `scale`.
fn slope_of(octaves: &[Vec3], gain: f64, wide: f64) -> Vec3 {
    let (mut sum, mut amp, mut norm) = ([0.0; 3], 1.0, 0.0);
    for (i, d) in octaves.iter().enumerate() {
        let d = (0..i).fold(*d, |d, _| turned_back(&d));
        sum = add_scaled(&sum, &d, amp);
        norm += amp;
        amp *= gain;
    }
    scale(&sum, wide / norm)
}

/// ErodedFbm (gen:200-217), with the slopes of its first three octaves.
fn eroded_fbm(p: Vec3, seed: u32, octaves: u32, gain: f64) -> (f64, [Vec3; 3]) {
    let mut kept = [[0.0; 3]; 3];
    let (mut p, mut sum, mut amp, mut norm, mut slope, mut wide) = (p, 0.0, 1.0, 0.0, [0.0; 3], 1.0);
    for i in 0..octaves {
        if i > 0 {
            amp *= gain;
            wide *= 2.03;
            p = turned(&p);
        }
        let c = Cell::at(spot(&p), seed.wrapping_add(i * 101));
        let d = c.slope();
        slope = add_scaled(&slope, &d, amp * wide);
        sum += amp * c.value() / (1.0 + 0.9 * dot(&slope, &slope));
        norm += amp;
        if let Some(k) = kept.get_mut(i as usize) {
            *k = d;
        }
    }
    (sum / norm, kept)
}

/// Ridged (gen:219-235).
fn ridged(p: Vec3, seed: u32, octaves: u32, gain: f64) -> f64 {
    let (mut p, mut sum, mut amp, mut norm, mut weight) = (p, 0.0, 1.0, 0.0, 1.0);
    for i in 0..octaves {
        if i > 0 {
            amp *= gain;
            p = turned(&p);
        }
        let r = noise(&p, seed.wrapping_add(i * 131)) * 1.6;
        let mut n = 1.0 - (r * r + 0.03).sqrt();
        n *= n;
        n *= weight;
        weight = if n * 1.4 < 1.0 { if n * 1.4 > 0.0 { n * 1.4 } else { 0.0 } } else { 1.0 };
        sum += n * amp;
        norm += amp;
    }
    sum / norm
}

/// `.6*k/255.` for each byte (gen:186-187).
const STREWN: [f64; 256] = {
    let mut out = [0.0; 256];
    let mut k = 0;
    while k < 256 {
        out[k] = 0.6 * k as f64 / 255.0;
        k += 1;
    }
    out
};

/// Gullies (gen:170-198): waves that run down a slope, about a point strewn in each cell round the place.
fn gullies(p: &Vec3, rises: &Vec3, unit: &Vec3, seed: u32, freq: f64) -> f64 {
    let g = sub(rises, &scale(unit, dot(rises, unit)));
    let steep = dot(&g, &g).sqrt();
    if steep < 0.000000001 {
        return 0.0;
    }
    let across = scale(&cross(&g, unit), 1.0 / steep);
    let q = scale(p, freq);
    let cell = q.map(|x| x.floor() as i32);
    let beside = |k: usize| [-1, 0, 1].map(|d| cell[k].wrapping_add(d));
    let (xs, ys, zs) = (beside(0), beside(1), beside(2));
    let rows = xs.map(|x| hash_x(seed, x)).map(|h| ys.map(|y| hash_y(h, y)));
    let (mut sum, mut all) = (0.0, 0.0);
    for z in zs {
        for (j, y) in ys.iter().enumerate() {
            for (i, x) in xs.iter().enumerate() {
                let h = hash_z(rows[i][j], z);
                let at = |cell: i32, byte: u32| f64::from(cell) + 0.2 + STREWN[(byte & 255) as usize];
                let d = sub(&q, &[at(*x, h), at(*y, h >> 8), at(z, h >> 16)]);
                let far2 = dot(&d, &d);
                if far2 >= 2.25 {
                    continue;
                }
                let w = 1.0 - far2 / 2.25;
                let w = w * w * w;
                sum += cos(dot(&d, &across) * TAU) * w;
                all += w;
            }
        }
    }
    if all > 0.0 { sum / all } else { 0.0 }
}

/// SmoothStep (gen:237-242).
#[inline(always)]
fn smooth_step(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Terrace (gen:244-250).
fn terrace(h: f64, steps: f64, sharp: f64) -> f64 {
    let s = h * steps;
    let f = s.floor();
    (f + smooth_step(0.5 - 0.5 / sharp, 0.5 + 0.5 / sharp, s - f)) / steps
}

/// `(int32_t)(x*100.)`: cut, not rounded.
fn hundredths(x: f64) -> i32 {
    (x * 100.0) as i32
}

/// GetStyle (gen:252-282).
fn style_of(xoff: f64, yoff: f64, radius: u32, water: f64) -> Style {
    let h = hash(hundredths(xoff), hundredths(yoff), radius as i32, 0x0051_ed27);
    if radius < 30 {
        return [Style::Rolling, Style::Ridged, Style::Mesa, Style::Canyon][(h % 4) as usize];
    }
    let shares = [
        (Style::Rolling, 30),
        (Style::Ridged, 20),
        (Style::Mesa, 12),
        (Style::Archipelago, if water < 45.0 { 2 } else { 14 }),
        (Style::Continental, if water < 25.0 { 6 } else { 14 }),
        (Style::Canyon, if water > 60.0 { 3 } else { 10 }),
    ];
    let mut r = h % shares.iter().map(|s| s.1).sum::<u32>();
    for (style, share) in shares {
        if r < share {
            return style;
        }
        r -= share;
    }
    Style::Rolling
}

/// How far up a list of `cdf` a number stands, 0 to 1 (gen:473-483, :495-505, the same but for their lengths).
fn rank(cdf: &[f64], x: f64) -> f64 {
    if x <= cdf[0] {
        return 0.0;
    }
    let Some(i) = (1..cdf.len()).find(|i| x < cdf[*i]) else { return 1.0 };
    let d = cdf[i] - cdf[i - 1];
    ((i - 1) as f64 + if d > 0.000000000001 { (x - cdf[i - 1]) / d } else { 0.0 }) / (cdf.len() - 1) as f64
}

/// std::remainder(x, 2 pi), exact: `%` is, and so is what is taken off after it. `x` isn't negative.
fn remainder_tau(x: f64) -> f64 {
    let r = x % TAU;
    if r > PI { r - TAU } else { r }
}

/// What Shape and Domain work out at a place, kept for ShapeGradient, which asks the very same noises again (gen:299-325).
struct Shaped {
    high: f64,
    continent: [Cell; 2],
    body: Body,
}
enum Body {
    /// Of an ErodedFbm, which needs them itself.
    Slopes([Vec3; 3]),
    /// Of an Fbm: their slopes are wanted on land alone.
    Cells([Cell; 3]),
}

impl Params {
    /// Make (gen:380-443). `Rolled::style` is its `forcedStyle`. The four numbers are floats made doubles: `(int32_t)(xoff*100.)` counts on it.
    pub fn make(of: &Rolled) -> Params {
        let [xoff, yoff, frequency, persistence] = [of.xoff, of.yoff, of.frequency, of.persistence].map(f64::from);
        Params::from_numbers([xoff, yoff, frequency, persistence], of.radius, of.water, of.style)
    }

    /// The same of its bare numbers: x and y offset, frequency, persistence.
    fn from_numbers([xoff, yoff, frequency, persistence]: [f64; 4], radius: u32, water: u32, style: Option<Style>) -> Params {
        const PLACES: usize = 1024;
        let water = f64::from(water);
        let mut p = Params {
            xoff,
            yoff,
            frequency,
            persistence,
            style: style.unwrap_or_else(|| style_of(xoff, yoff, radius, water)),
            sea_shift: 0.0,
            land_top: 1.0,
            sea_bottom: -1.0,
            veg_mean: (0.24 - 0.28 * (persistence - 0.5)).clamp(0.12, 0.3),
            moisture_cdf: std::array::from_fn(|i| i as f64 / 32.0),
            zones: match radius {
                100.. => 4,
                50.. => 3,
                30.. => 2,
                _ => 1,
            },
            zone_cdf: [std::array::from_fn(|i| i as f64 / 16.0); 4],
        };
        let golden = PI * (3.0 - 5.0f64.sqrt());
        let level = |i: usize| 1.0 - (i as f64 + 0.5) * 2.0 / PLACES as f64;

        let mut highs: Vec<f64> = (0..PLACES)
            .map(|i| {
                let z = level(i);
                let (r, a) = ((1.0 - z * z).sqrt(), golden * i as f64);
                let (at, seed) = p.domain(&[r * cos(a), r * sin(a), z]);
                p.shape(&at, seed).high
            })
            .collect();
        highs.sort_unstable_by(f64::total_cmp);
        let k = ((water / 100.0 * PLACES as f64) as usize).min(PLACES - 1);
        p.sea_shift = if water > 0.0 { highs[k] } else { highs[0] - 0.02 };
        p.land_top = (p.sea_shift + 0.05).max(highs[k + ((PLACES - 1 - k) as f64 * 0.97) as usize]);
        p.sea_bottom = (p.sea_shift - 0.05).min(highs[(k as f64 * 0.03) as usize]);

        // By latitude and longitude, as there: one of these places lies at the sea's very level, and whether it counts as land hangs on the last bit.
        let mut all = Vec::with_capacity(PLACES);
        let mut by_zone: [Vec<f64>; 4] = Default::default();
        for i in 0..PLACES {
            let (latitude, longitude) = (asin(level(i)), remainder_tau(golden * i as f64));
            let round = cos(latitude);
            let own = [round * cos(longitude), round * sin(longitude), sin(latitude)];
            let altitude = p.altitude(&own);
            if altitude >= 0.0 {
                let moist = p.moisture_by(&own, altitude, round, || cos(latitude * 6.0));
                all.push(moist);
                by_zone[p.zone(longitude)].push(moist);
            }
        }
        // Each of `N` steps of a sorted list.
        fn steps<const N: usize>(of: &[f64]) -> [f64; N] {
            std::array::from_fn(|i| of[(i as f64 / (N - 1) as f64 * (of.len() - 1) as f64) as usize])
        }
        all.sort_unstable_by(f64::total_cmp);
        if all.len() >= 33 {
            p.moisture_cdf = steps(&all);
        }
        for (k, own) in by_zone.iter_mut().enumerate().take(p.zones) {
            own.sort_unstable_by(f64::total_cmp);
            let of = if own.len() >= 17 { &*own } else { &all };
            if of.len() >= 17 {
                p.zone_cdf[k] = steps(of);
            }
        }
        p
    }

    /// Domain (gen:284-292): the place bent, and the seed.
    fn domain(&self, unit: &Vec3) -> (Vec3, u32) {
        let seed = hash(hundredths(self.xoff), hundredths(self.yoff), 7, 0x2545_f491);
        let p = add(&scale(unit, self.frequency / PI), &[self.xoff * 0.0137, self.yoff * 0.0137, (self.xoff - self.yoff) * 0.0091]);
        let wide = scale(&p, 0.55);
        let warp = [
            fbm(add(&wide, &[3.1, 7.7, 1.3]), seed.wrapping_add(11), 3, 0.5),
            fbm(add(&wide, &[9.2, 2.4, 5.8]), seed.wrapping_add(23), 3, 0.5),
            fbm(add(&wide, &[4.6, 8.9, 6.1]), seed.wrapping_add(37), 3, 0.5),
        ];
        (add_scaled(&p, &warp, 0.55), seed)
    }
    /// Gain (gen:294-297).
    fn gain(&self) -> f64 {
        0.45 + (self.persistence - 0.45) * 0.4
    }
    /// Shape (gen:299-311).
    fn shape(&self, p: &Vec3, seed: u32) -> Shaped {
        let (continent, kept) = fbm_kept(scale(p, 0.32), seed.wrapping_add(53), 3, 0.5);
        let (high, body) = match self.style {
            Style::Archipelago => {
                let (f, cells) = fbm_kept(scale(p, 1.3), seed, 5, self.gain() * 0.85);
                (f * 0.7 + continent * 0.4, Body::Cells(cells))
            }
            Style::Continental => {
                let (f, slopes) = eroded_fbm(scale(p, 1.2), seed, 6, self.gain());
                ((smooth_step(-0.2, 0.3, continent) * 2.0 - 1.0) * 0.55 + f * 0.45, Body::Slopes(slopes))
            }
            Style::Rolling | Style::Ridged | Style::Mesa | Style::Canyon => {
                let (f, slopes) = eroded_fbm(*p, seed, 7, self.gain());
                (f + continent * 0.25, Body::Slopes(slopes))
            }
        };
        Shaped { high, continent: kept, body }
    }
    /// ShapeGradient (gen:313-325), out of `shape`'s own octaves: its places, seeds and gains are the same ones.
    fn shape_slope(&self, s: &Shaped) -> Vec3 {
        let continent = slope_of(&s.continent.map(|c| c.slope()), 0.5, 0.32);
        let body = match &s.body {
            Body::Slopes(d) => *d,
            Body::Cells(c) => c.map(|c| c.slope()),
        };
        match self.style {
            Style::Archipelago => add_scaled(&scale(&slope_of(&body, self.gain() * 0.85, 1.3), 0.7), &continent, 0.4),
            Style::Continental => add_scaled(&scale(&continent, 0.6), &slope_of(&body, self.gain(), 1.2), 0.45),
            Style::Rolling | Style::Ridged | Style::Mesa | Style::Canyon => add_scaled(&slope_of(&body, self.gain(), 1.0), &continent, 0.25),
        }
    }
    /// Relief (gen:334-362). A noise that would be multiplied by 0 isn't asked.
    fn relief(&self, p: &Vec3, seed: u32, land: f64) -> f64 {
        match self.style {
            Style::Ridged => {
                let share = smooth_step(0.05, 0.5, land);
                let ridges = if share > 0.0 { ridged(scale(p, 0.9), seed.wrapping_add(71), 6, self.gain()) } else { 0.0 };
                land * land * 0.45 + share * ridges * 0.62
            }
            Style::Mesa => {
                let t = terrace(land * 1.15, 4.0, 1.6);
                (0.015 + (t * 0.6 + land * 0.4) * 0.5) * smooth_step(0.0, 0.05, land)
            }
            Style::Canyon => {
                let plateau = 0.04 + 0.2 * smooth_step(0.0, 0.5, land) + 0.12 * land;
                let share = smooth_step(0.05, 0.25, land);
                let cut = if share > 0.0 { 1.0 - smooth_step(0.0, 0.45, fbm(add(&scale(p, 1.2), &[5.5, 1.1, 2.2]), seed.wrapping_add(97), 4, 0.5).abs()) } else { 0.0 };
                (0.015 + (plateau - 0.015) * (1.0 - 0.5 * (cut * share))) * smooth_step(0.0, 0.2, land)
            }
            Style::Continental => {
                if land < 0.7 {
                    land * land * 0.6
                } else {
                    0.294 + (land - 0.7) * 1.1
                }
            }
            Style::Archipelago => land * land * 0.35,
            Style::Rolling => land * land * 0.65,
        }
    }

    /// AltitudeFactor (gen:509-552): 1 at the tree line, under 0 beneath the sea.
    pub fn altitude(&self, own: &Vec3) -> f64 {
        let (p, seed) = self.domain(own);
        let shaped = self.shape(&p, seed);
        let h = shaped.high - self.sea_shift;
        if h > 0.0 {
            let mut land = h / (self.land_top - self.sea_shift).max(0.000001);
            if land > 1.0 {
                land = 1.0 + (land - 1.0) / land;
            }
            let rises = self.shape_slope(&shaped);
            let tangent = sub(&rises, &scale(own, dot(&rises, own)));
            let slope = dot(&tangent, &tangent).sqrt();
            let steep = smooth_step(0.1, 0.7, slope);
            // On gentle ground the gullies would come to nothing.
            if steep > 0.0 {
                let s = spot(&scale(&p, 9.0));
                let rises = add_scaled(&rises, &[401, 409, 419].map(|k| Cell::at(s, seed.wrapping_add(k)).value()), slope * 1.2);
                let gullies = gullies(&p, &rises, own, seed.wrapping_add(211), 11.0) + 0.5 * gullies(&p, &rises, own, seed.wrapping_add(223), 23.3);
                land += 0.06 * gullies * steep * smooth_step(0.0, 0.12, land);
                if land < 0.0 {
                    land = 0.0;
                }
            }
            let relief = self.relief(&p, seed, land);
            let micro = fbm(add(&scale(&p, 64.0), &[1.7, 9.2, 4.4]), seed.wrapping_add(307), 3, 0.5);
            return relief + micro * (0.003 + 0.005 * smooth_step(0.05, 0.6, land)) * smooth_step(0.0, 0.03, relief);
        }
        let mut a = h / (self.sea_shift - self.sea_bottom).max(0.000001);
        if a < -1.0 {
            a = -1.0 + (a + 1.0) / -a;
        }
        -pow(-a, (2.0 + a).max(1.0))
    }

    /// Whether a place is land, by its sign, and nearly evenly on both sides of a shore, as `altitude` isn't: what that works from.
    pub fn over_sea(&self, own: &Vec3) -> f64 {
        let (p, seed) = self.domain(own);
        self.shape(&p, seed).high - self.sea_shift
    }

    /// Moisture (gen:445-460), 0 to 1. `altitude`: as `altitude` counts it, by the height the place has in the end.
    pub fn moisture(&self, own: &Vec3, altitude: f64) -> f64 {
        // cos(6 a) = 1 - 2 sin(3 a)^2 and sin(3 a) = 3 sin(a) - 4 sin(a)^3: the latitude's sine is there, and no angle has to be found.
        self.moisture_by(own, altitude, (own[0] * own[0] + own[1] * own[1]).sqrt(), || {
            let s = own[2] * (3.0 - 4.0 * own[2] * own[2]);
            1.0 - 2.0 * s * s
        })
    }
    /// `round`: the latitude's cosine; `belts`: the cosine of six times the latitude.
    fn moisture_by(&self, own: &Vec3, altitude: f64, round: f64, belts: impl FnOnce() -> f64) -> f64 {
        let seed = hash(hundredths(self.yoff), hundredths(self.xoff), 11, 0x6a09_e667);
        let p = add(&scale(own, self.frequency / PI * 0.45), &[self.yoff * 0.0113, self.xoff * 0.0151, (self.xoff + self.yoff) * 0.0071]);
        let weather = fbm(p, seed, 5, 0.55);
        if altitude < 0.0 {
            return smooth_step(-0.35, 0.35, weather);
        }
        let band = belts() * (0.4 + 0.6 * round);
        let coast = 1.0 - smooth_step(0.0, 0.3, altitude);
        let m = 0.42 + band * 0.2 + weather * 1.1 + coast * 0.16 - smooth_step(0.6, 1.3, altitude) * 0.12;
        m.clamp(0.0, 1.0)
    }

    /// GetZone (gen:462-468).
    fn zone(&self, longitude: f64) -> usize {
        let l = (longitude + PI) % TAU;
        let l = if l < 0.0 { l + TAU } else { l };
        (l * self.zones as f64 / TAU) as usize % self.zones
    }
    /// GrowthFloor (gen:470-485), by the longitude's zone.
    pub fn growth_floor(&self, own: &Vec3, moisture: f64) -> f64 {
        self.growth_in(if self.zones == 1 { 0 } else { self.zone(atan2(own[1], own[0])) }, moisture)
    }
    fn growth_in(&self, zone: usize, moisture: f64) -> f64 {
        let u = rank(&self.zone_cdf[zone], moisture);
        0.27 * smooth_step(0.45, 0.55, u) + 0.14 * smooth_step(0.68, 0.78, u)
    }
    /// VegetationFactor and VegetationRank (gen:487-507).
    pub fn vegetation(&self, moisture: f64) -> f64 {
        (self.veg_mean * 2.3 * pow(rank(&self.moisture_cdf, moisture), 1.3)).max(0.03)
    }

    /// As high as `altitude` can come, or somewhat more: every noise at its most at once.
    fn most(&self) -> f64 {
        /// No noise of this kind passes 1.0364.
        const NOISE: f64 = 1.04;
        let shape = match self.style {
            Style::Archipelago => NOISE * 1.1,
            Style::Continental => 0.55 + NOISE * 0.45,
            _ => NOISE * 1.25,
        };
        let land = ((shape - self.sea_shift) / (self.land_top - self.sea_shift).max(0.000001)).max(0.0);
        let land = if land > 1.0 { 1.0 + (land - 1.0) / land } else { land } + 0.06 * 1.5;
        let relief = match self.style {
            Style::Ridged => land * land * 0.45 + 0.7 * 0.62,
            // A terrace ends less than a step, .25, over what it is made of.
            Style::Mesa => 0.015 + ((land * 1.15 + 0.25) * 0.6 + land * 0.4) * 0.5,
            Style::Canyon => 0.24 + 0.12 * land,
            Style::Continental => (land * land * 0.6).max(0.294 + (land - 0.7) * 1.1),
            Style::Archipelago => land * land * 0.35,
            Style::Rolling => land * land * 0.65,
        };
        relief + NOISE * 0.008
    }
}

/// AuGeoCrater (OpenShoresMain@063e763 src/lib/atom/core/augeologicalfeature.cpp:1070-1272). Feet.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Crater {
    /// Its middle, in the globe's own frame, of length 1.
    pub at: Vec3,
    pub radius: f32,
    /// Its rim stands so much over the land.
    pub debris: f32,
    /// Its floor, over the sea's level.
    pub bottom: f32,
}

impl Crater {
    /// AdjustAltMSLUndeveloped (:1234-1272): the height there, of `high` before it. Past 1.2 radii `high` itself, to the bit, and by one product: a height is asked thousands of times a picture.
    pub fn dug(&self, sea_level: f64, own: &Vec3, high: f64) -> f64 {
        let from_middle = sea_level + f64::from(self.bottom);
        // Straight through the globe, squared; a little more than the 1.2 radii there, so that the float's own rounding is left to what follows.
        let radius = f64::from(self.radius);
        if 2.0 * (1.0 - dot(own, &self.at)) * (from_middle * from_middle) > 1.45 * (radius * radius) {
            return high;
        }
        let far = length(&sub(&scale(own, from_middle), &scale(&self.at, from_middle))) as f32;
        // ExponentialCurve is powf, and Linear_Interpolate a (1 - x) + b x, in floats (OpenShoresMain@063e763 src/lib/math/aunoise.cpp:88-91, :140-143).
        if far < self.radius {
            let share = far / self.radius;
            let squared = f64::from(share) * f64::from(share);
            let eased = (squared * squared) as f32;
            let debris = self.debris * eased;
            let rim = (high + f64::from(self.debris)) as f32;
            let mut high = f64::from(self.bottom * (1.0 - eased) + ((high + f64::from(debris)) as f32) * eased);
            if radius >= 250.0 * FEET_PER_METER && share < 0.2 {
                let peak = cos(f64::from(share / 0.2 * std::f32::consts::PI / 2.0)) as f32;
                high += f64::from((rim - self.bottom) * 0.3 * peak * peak);
            }
            return high;
        }
        let ends = self.radius * 1.2;
        if far >= ends {
            return high;
        }
        let share = (1.0 - f64::from((far - self.radius) / (ends - self.radius))) as f32;
        high + f64::from(self.debris * (share * share))
    }
}

/// The land of one globe.
#[derive(Clone, PartialEq, Debug)]
pub struct Terrain {
    pub of: &'static Rolled,
    pub params: Params,
    /// `Rolled::craters` of them, strewn as RandomInit does (:1132-1147), each dug into what those before it left. Our own dice (crew/dice.rs) from `Rolled::seed`.
    pub craters: Vec<Crater>,
    /// The highest there may be, or somewhat more, and a height that hides what is behind it: the sea, or the lowest there may be. For ground.rs `highest_and_lowest`: worked out here from the style's limits (gen:334-362, :527-551) and the craters.
    pub highest: f64,
    pub lowest: f64,
    /// No ground is lower. `lowest` isn't that: on a dry globe a few pits go below it, and hide what is behind them all the same.
    pub deepest: f64,
}

/// The net of places the starts are looked for on, some 600 ft apart on Home, without what is nearer to a pole than 40 degrees: there snow may lie.
const NET: usize = 16_384;
const FURTHEST_NORTH: f64 = 50.0 * PI / 180.0;
/// How high the start on land may lie, and how far off its height the ground within `FLAT_FT`.
const START_HIGH_FT: [f64; 2] = [30.0, 200.0];
const START_OFF_FT: f64 = 25.0;
/// Two miles, and how broad the water must be there.
const COAST_WITHIN_FT: f64 = 10_560.0;
const COAST_STEP_FT: f64 = 300.0;
const COAST_STEPS: usize = 3;

/// So many globes as `world::ROLLED` has.
static ALL: [OnceLock<Terrain>; 3] = [const { OnceLock::new() }; 3];

impl Terrain {
    /// The land of `world::ROLLED[k]`, made when it is first asked for and kept: some 10 ms each, reasoned, and a start (`World::of`) asks for all three. The ground's worker has an instance of the core of its own and so makes its own, the same.
    pub fn of(k: usize) -> &'static Terrain {
        ALL[k].get_or_init(|| Terrain::make(&super::world::ROLLED[k]))
    }
    fn make(of: &'static Rolled) -> Terrain {
        let mut t = Terrain { of, params: Params::make(of), craters: vec![], highest: 0.0, lowest: 0.0, deepest: 0.0 };
        t.craters = t.strewn();
        // Where craters overlap, their rims stand on one another.
        let sea_level = of.radius_ft();
        let rims = t.craters.iter().map(|c| {
            let near = |o: &&Crater| length(&sub(&c.at, &o.at)) * (sea_level + t.params.most() * of.tree_line()) < f64::from(c.radius + o.radius) * 1.3;
            t.craters.iter().filter(near).map(|o| f64::from(o.debris)).sum::<f64>()
        });
        t.highest = t.params.most() * of.tree_line() + rims.fold(0.0, f64::max);
        let floor = t.craters.iter().map(|c| f64::from(c.bottom)).fold(0.0, f64::min);
        t.lowest = floor;
        // AltitudeFactor never comes to -2 (gen:544-551).
        t.deepest = floor.min(-2.0 * of.tree_line());
        t
    }
    /// RandomInit and what it asks (augeologicalfeature.cpp:111-127, :1132-1147; RandomLandLocation, OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldll.cpp:3572-3591; RandomLL, daworldsphere.cpp:203-209).
    /// A crater's floor goes by the land without those before it.
    fn strewn(&self) -> Vec<Crater> {
        let mut dice = Dice::seeded(u64::from(self.of.seed));
        (0..self.of.craters)
            .map(|_| {
                let at = self.dry_place(&mut dice);
                let high = (self.params.altitude(&at) * self.of.tree_line()) as f32;
                let bottom = (f64::from(high) - f64::from(dice.roll(1, 100, 50)) * FEET_PER_METER) as f32;
                let radius = (f64::from(dice.roll(1, 400, 100)) * FEET_PER_METER) as f32;
                let radius = if self.of.radius <= 28 { radius * 2.0 / 3.0 } else { radius };
                Crater { at, radius, debris: dice.roll(1, (radius / 5.0) as u32, 1) as f32, bottom }
            })
            .collect()
    }
    fn dry_place(&self, dice: &mut Dice) -> Vec3 {
        let degrees = |x: i32| f64::from(x as f32 * (std::f32::consts::PI / 180.0));
        let mut at = [1.0, 0.0, 0.0];
        for _ in 0..1000 {
            let (longitude, latitude) = (degrees(dice.roll(1, 361, -181)), degrees(dice.roll(2, 91, -92)));
            let round = cos(latitude);
            at = [round * cos(longitude), round * sin(longitude), sin(latitude)];
            if latitude.abs() <= degrees(89) && self.params.altitude(&at) * self.of.tree_line() >= FEET_PER_METER {
                break;
            }
        }
        at
    }
    /// How high the ground is along a way in the globe's own frame, in feet over the sea's level: altitude times `Rolled::tree_line`, then the craters (GeologicalTerrainAltitudeMSL,
    /// OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldglobe.cpp:9905-9923). **The one height there is:** what people stand on and the page draws.
    pub fn high(&self, own: &Vec3) -> f64 {
        let sea_level = self.of.radius_ft();
        self.craters.iter().fold(self.params.altitude(own) * self.of.tree_line(), |high, c| c.dug(sea_level, own, high))
    }

    /// Where the ship starts on land, a way in its own frame: `START_HIGH_FT` over the sea, the ground within `FLAT_FT` no more than `START_OFF_FT` off the middle's, sea within two miles to the east (starboard), latitude under 50 degrees so
    /// that no snow lies; the most level of a fixed net of places. Where none has all of it, the most level that has the height. The testing phase runs it once and writes the answer into `world::START_ON_LAND`, so that no start waits for it.
    pub fn level_place(&self) -> Vec3 {
        // Whether it lacks something, how far off its height the ground is, and where.
        let mut best = (true, f64::INFINITY, [1.0, 0.0, 0.0]);
        for at in net() {
            let high = self.high(&at);
            if !(START_HIGH_FT[0]..=START_HIGH_FT[1]).contains(&high) {
                continue;
            }
            // More than this and it can't be the best.
            let most = if best.0 { best.1.max(START_OFF_FT) } else { best.1 };
            let mut off = 0.0f64;
            // From without inward: there most places fail.
            for at in (1..=4).rev().flat_map(|k| self.ring(&at, high, FLAT_FT * f64::from(k) / 4.0)) {
                off = off.max((self.high(&at) - high).abs());
                if off > most {
                    break;
                }
            }
            if off > most {
                continue;
            }
            let lacks = off > START_OFF_FT || !self.sea_to_the_east(&at);
            if (lacks, off) < (best.0, best.1) {
                best = (lacks, off, at);
            }
        }
        best.2
    }
    /// Where it starts in the sea: at least 1,000 ft of water within `ROUND_FT`, as nobody aboard may have ground less than 500 ft below; the deepest of the same net. Into `world::START_AT_SEA`.
    pub fn deep_place(&self) -> Vec3 {
        let mut best = (f64::INFINITY, [1.0, 0.0, 0.0]);
        for at in net() {
            let mut highest = self.high(&at);
            for at in (1..=3).rev().flat_map(|k| self.ring(&at, 0.0, ROUND_FT * f64::from(k) / 3.0)) {
                if highest >= best.0 {
                    break;
                }
                highest = highest.max(self.high(&at));
            }
            if highest < best.0 {
                best = (highest, at);
            }
        }
        best.1
    }

    /// Twelve places round one, so many feet from it on the plane that touches it at `high`.
    fn ring(&self, at: &Vec3, high: f64, out: f64) -> impl Iterator<Item = Vec3> {
        let (east, north) = east_north(at);
        let middle = scale(at, self.of.radius_ft() + high);
        (0..12).map(move |k| {
            let a = f64::from(k) * TAU / 12.0;
            unit_div(&add_scaled(&add_scaled(&middle, &east, cos(a) * out), &north, sin(a) * out))
        })
    }
    fn sea_to_the_east(&self, at: &Vec3) -> bool {
        let (east, _) = east_north(at);
        let mut wet = 0;
        (1..=(COAST_WITHIN_FT / COAST_STEP_FT) as u32).any(|k| {
            let a = f64::from(k) * COAST_STEP_FT / self.of.radius_ft();
            wet = if self.high(&add_scaled(&scale(at, cos(a)), &east, sin(a))) < 0.0 { wet + 1 } else { 0 };
            wet == COAST_STEPS
        })
    }
}

/// As `World::of` lays them.
fn east_north(at: &Vec3) -> (Vec3, Vec3) {
    let north = unit_div(&add_scaled(&[0.0, 0.0, 1.0], at, -at[2]));
    (cross(&north, at), north)
}

/// A spiral from near one pole to near the other.
fn net() -> impl Iterator<Item = Vec3> {
    let (golden, furthest) = (PI * (3.0 - 5.0f64.sqrt()), sin(FURTHEST_NORTH));
    (0..NET).filter_map(move |i| {
        let z = 1.0 - (i as f64 + 0.5) * 2.0 / NET as f64;
        let (r, a) = ((1.0 - z * z).sqrt(), golden * i as f64);
        (z.abs() < furthest).then(|| unit_div(&[r * cos(a), r * sin(a), z]))
    })
}

#[cfg(test)]
mod recorded;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crater_has_its_floor_its_peak_its_rim_and_what_it_threw_out() {
        let c = Crater { at: [0.0, 0.0, 1.0], radius: 1_000.0, debris: 50.0, bottom: -100.0 };
        // By hand from AdjustAltMSLUndeveloped, on land 300 ft high: the peak is .3 of the way from floor to rim, and half of that at a tenth of the radius.
        for (radii, high) in [(0.0, 35.0), (0.1, -32.46), (1.0, 350.0), (1.1, 312.5), (1.21, 300.0)] {
            // Straight through a globe of 7,900 ft, on whose floor it is measured.
            let half = radii * 1_000.0 / 2.0 / 7_900.0;
            let own = [2.0 * half * (1.0f64 - half * half).sqrt(), 0.0, 1.0 - 2.0 * half * half];
            assert!((c.dug(8_000.0, &own, 300.0) - high).abs() < 0.01, "{radii}: {}", c.dug(8_000.0, &own, 300.0));
        }
        assert_eq!(c.dug(8_000.0, &[0.6, 0.0, 0.8], 300.1), 300.1);
    }

    #[test]
    fn each_world_has_land_within_its_bounds_and_as_much_sea_as_was_rolled() {
        for k in 0..ALL.len() {
            let t = Terrain::of(k);
            assert_eq!(t.craters.len(), t.of.craters as usize);
            let highs: Vec<f64> = net().step_by(8).map(|at| t.high(&at)).collect();
            assert!(highs.iter().all(|h| (t.deepest..=t.highest).contains(h)), "{}", t.of.name);
            let wet = 100.0 * highs.iter().filter(|h| **h < 0.0).count() as f64 / highs.len() as f64;
            assert!((wet - f64::from(t.of.water)).abs() < 12.0, "{}: {wet}", t.of.name);
        }
    }

    /// Slow: it looks for both starts. It prints what goes into `world::START_ON_LAND` and `START_AT_SEA`.
    #[test]
    fn the_two_starts_are_as_a_ship_needs_them() {
        let t = Terrain::of(super::super::world::HOME);
        let (land, sea) = (t.level_place(), t.deep_place());
        let high = t.high(&land);
        println!("START_ON_LAND {land:?}, {high} ft; START_AT_SEA {sea:?}, {} ft", t.high(&sea));
        assert!((START_HIGH_FT[0]..=START_HIGH_FT[1]).contains(&high) && t.sea_to_the_east(&land));
        assert!((1..=10).flat_map(|k| t.ring(&land, high, f64::from(k) * FLAT_FT / 10.0)).all(|at| (t.high(&at) - high).abs() < START_OFF_FT + 5.0));
        assert!((0..=6).flat_map(|k| t.ring(&sea, 0.0, f64::from(k) * ROUND_FT / 6.0)).all(|at| t.high(&at) < -1_000.0));
    }
}
