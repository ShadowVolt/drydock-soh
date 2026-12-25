// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, (c) 2026 OpenShores, Shores of Hazeron License (see NOTICE).
//! Where clouds stand over a globe: AuWeather's moisture and saturation (**wx** is OpenShoresMain@063e763 src/lib/atom/core/auweather.cpp, **wx.h** auweather.h beside it), as the volume's shaders read them (DaWorldGlobe::VolCloudsActive and VolCloudFill,
//! **globe** OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldglobe.cpp:4619-4708, :5216-5298). Clouds alone: no storm, rain, dust or wind. PLANET.md has what is shared; this is P5's.
//!
//! All of it is in floats and in the game's order of sums. Its cosf, expf, logf and powf are here the double's, rounded: right to the last bit but for a rare case, so a map agrees with the game's to a few millionths and not to the bit.

use super::world::{Rolled, Zone, AIR_TOP_FT};
use crate::js::jsmath::{cos, exp, log, pow};
use std::f32::consts::PI;

/// The weather of a world, which stands; only its two offsets go with time.
#[derive(Clone, PartialEq, Debug)]
pub struct WeatherMap {
    /// Cells round the equator, and from pole to pole: 10 and 5 for each 100 m of radius (auweather.h:241-254).
    pub wide: u32,
    pub tall: u32,
    /// Two a cell, the natural logarithm of the saturation pressure and of the vapor pressure at the low clouds' height. The south pole's row first and longitude 0 on the left edge, as the shader reads them (`wxRH`). 80 and -120 stand for none.
    pub logs: Vec<f32>,
    /// m_VolLogRh.
    pub log_rh: f32,
    /// VolCloudFill's, 0 to 1.
    pub cloud_scale: f32,
    pub color: [f32; 3],
    /// Feet over the sea's level: where the layer begins, and `liftFeet`, half the way to the middle clouds.
    pub low: f32,
    pub lift: f32,
    /// How the two offsets run, in turns of the globe a second, both with their sign (:7853-7889): that of the saturation and that of the vapor.
    pub runs: [f64; 2],
}

fn cosf(x: f32) -> f32 {
    cos(f64::from(x)) as f32
}
fn expf(x: f32) -> f32 {
    exp(f64::from(x)) as f32
}
fn logf(x: f32) -> f32 {
    log(f64::from(x)) as f32
}

/// AuDice (OpenShoresMain@063e763 src/lib/util/audice.h:14-190): what the game makes a world with, from its GenSeed.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct AuDice(pub u32);
impl AuDice {
    /// Random.
    pub fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        self.0
    }
    /// Roll(1, faces, add).
    pub fn roll(&mut self, faces: u32, add: i32) -> i32 {
        let by = (f64::from(faces) * f64::from(self.next()) / 4_294_967_296.0).min(2_147_483_646.0);
        match faces {
            0 => add,
            _ => 1 + by as i32 + add,
        }
    }
}

/// WxRand (wx:21-38).
struct WxRand(u32);
impl WxRand {
    fn new(seed: u32) -> WxRand {
        let s = seed.wrapping_mul(0x2c1b_3c6d) ^ 0x297a_2d39;
        let mut r = WxRand(if s == 0 { 0x9e37_79b9 } else { s });
        for _ in 0..4 {
            r.next();
        }
        r
    }
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 & 0xff_ffff) as f32 / 16_777_216.0
    }
}

/// AuWxProfile: what weather a world has.
struct Profile {
    cloud_scale: f32,
    cloud_color: [f32; 3],
}
impl Profile {
    /// AuWxProfile::Of (wx:84-199). Every roll is made in its place, also those for what we leave out, or the later ones would be others. Exotic air, of which ours has none, isn't asked for.
    fn of(of: &Rolled) -> Profile {
        let mut r = WxRand::new(of.seed ^ 0x5eed_f00d);
        let inferno = of.zone == Zone::Inferno;
        let frigid = of.zone == Zone::Frigid;
        let cold = frigid || of.zone == Zone::Outer;
        let wet = if inferno { 0.0 } else { of.water as f32 / 100.0 };

        let style = r.next();
        let mut cloud_scale: f32 = match style {
            s if s < 0.15 => 0.35,
            s if s < 0.35 => 0.7,
            s if s < 0.75 => 1.0,
            s if s < 0.92 => 1.5,
            _ => 2.2,
        };
        r.next(); // the wind
        let air = of.air_color.map(|c| f32::from(c) / 255.0);
        let luma = (air[0] * 0.299 + air[1] * 0.587 + air[2] * 0.114).max(0.05);
        let tint = 0.08 + r.next() * 0.3;
        let cloud_color = if inferno { [0.58, 0.52, 0.47] } else { air.map(|c| 1.0 + ((c / luma * 0.9).min(1.0) - 1.0) * tint) };

        r.next(); // fog
        r.next(); // storms
        if !cold && !inferno && wet > 0.2 && wet < 0.85 && r.next() < 0.5 {
            r.next(); // hail
        }
        if cold {
            r.next(); // blizzards
        }
        let dust = if wet < 0.35 { 0.4 + (0.35 - wet) * 1.5 + r.next() * 0.3 } else { 0.0 };
        let ash = if inferno { 0.5 + r.next() * 0.5 } else if r.next() < 0.06 { 0.5 } else { 0.0 };
        // DaWorldGlobe::CanHaveFlora (daworldglobe.h:543-559).
        let grows = (29..=128).contains(&of.radius) && of.air >= 10 && !inferno && !frigid;
        if grows && r.next() < 0.15 {
            r.next(); // what glows at night
        }
        if r.next() < 0.35 {
            r.next(); // northern lights
            r.next();
        }
        // The special weather, one among those the world can have: of it we take that it makes more clouds.
        if r.next() < 0.1 {
            let mut least: Vec<f32> = vec![];
            if wet > 0.4 {
                least.extend([2.2, 1.5]); // storms, fog
            }
            if dust > 0.0 {
                least.push(0.0);
            }
            if ash > 0.0 {
                least.push(0.0);
            }
            if cold {
                least.push(1.8);
            }
            if !least.is_empty() {
                let n = least.len();
                cloud_scale = cloud_scale.max(least[(r.next() * n as f32) as usize % n]);
            }
        }
        Profile { cloud_scale, cloud_color }
    }
}

/// AuNoiseF's primes for each octave (OpenShoresMain@063e763 src/lib/math/aunoise.cpp:11-73), the first seven.
const PRIMES: [[i32; 4]; 7] = [
    [13, 15_629, 754_907, 1_372_950_023],
    [17, 15_641, 754_921, 1_372_950_043],
    [19, 15_643, 754_931, 1_372_950_049],
    [23, 15_647, 754_937, 1_372_950_071],
    [29, 15_649, 754_939, 1_372_950_077],
    [31, 15_661, 754_967, 1_372_950_101],
    [37, 15_667, 754_969, 1_372_950_133],
];
/// AuNoiseF::IntegerNoise and Random (aunoise.cpp:109-121): -1 to 1 for a point of the octave's lattice. The ints wrap.
fn integer_noise([tiny, small, medium, big]: [i32; 4], x: i32, y: i32) -> f32 {
    let n = x.wrapping_add(y.wrapping_mul(tiny));
    let n = n.wrapping_shl(13) ^ n;
    let nn = n.wrapping_mul(n.wrapping_mul(n).wrapping_mul(small).wrapping_add(medium)).wrapping_add(big) & 0x7fff_ffff;
    1.0 - nn as f32 / 1_073_741_824.0
}
/// The share of the second in Cosine_Interpolate.
fn eased(x: f32) -> f32 {
    (1.0 - cosf(x * PI)) * 0.5
}
fn between(a: f32, b: f32, share: f32) -> f32 {
    a * (1.0 - share) + b * share
}
/// A place along one axis of an octave: the point of the lattice before it, and `eased` of what is over. The game works it out for each cell anew; a column and a row have the same all along.
fn along(at: f32, octave: usize) -> (i32, f32) {
    let x = at * (1u32 << octave) as f32;
    let i = x.floor() as i32;
    (i, eased(x - i as f32))
}

/// The noise of a map, some 0 to 100 and more, before it is made into pressures (wx:528-593, :668-732): four cells of it round and four from pole to pole, the last fifth of the way round led over into what lies before the first column.
/// `each`: what is made of a value before two are mixed.
fn noise_map(dice: &mut AuDice, octaves: usize, wide: usize, tall: usize, each: fn(f32) -> f32) -> Vec<f32> {
    // In the order written; C++ leaves it open which of the two rolls of a sum comes first.
    let mut offset = || {
        let whole = dice.roll(100_000, -1) as f32;
        whole + dice.roll(100, 0) as f32 / 100.0
    };
    let (xoff, yoff) = (offset(), offset());
    let persistence = dice.roll(30, 70) as f32 / 100.0;
    let (freqx, freqy) = (4.0 / wide as f32, 4.0 / tall as f32);
    let blend = wide * 20 / 100;
    let start = wide - blend;

    let heights: Vec<f32> = (0..octaves).map(|o| pow(f64::from(persistence), o as f64) as f32).collect();
    let line = |at: f32| -> Vec<(i32, f32)> { (0..octaves).map(|o| along(at, o)).collect() };
    let rows: Vec<Vec<(i32, f32)>> = (0..tall).map(|iy| line(iy as f32 * freqy + yoff)).collect();
    // AuNoiseF::PerlinNoise (aunoise.cpp:349-361).
    let noise = |column: &[(i32, f32)], row: &[(i32, f32)]| -> f32 {
        let mut total = 0.0;
        for (o, primes) in PRIMES.iter().enumerate().take(octaves) {
            let ((ix, fx), (iy, fy)) = (column[o], row[o]);
            let i1 = between(integer_noise(*primes, ix, iy), integer_noise(*primes, ix + 1, iy), fx);
            let i2 = between(integer_noise(*primes, ix, iy + 1), integer_noise(*primes, ix + 1, iy + 1), fx);
            total += between(i1, i2, fy) * heights[o];
        }
        each(total * 100.0)
    };

    let mut map = vec![0.0; wide * tall];
    for ix in 0..wide {
        let column = line(ix as f32 * freqx + xoff);
        let before = (ix >= start).then(|| {
            let back = (ix - start) as i32 - blend as i32;
            (line(back as f32 * freqx + xoff), eased((ix - start) as f32 / blend as f32))
        });
        for (iy, row) in rows.iter().enumerate() {
            let here = noise(&column, row);
            map[iy * wide + ix] = match &before {
                None => here,
                Some((column, share)) => between(here, noise(column, row), *share),
            };
        }
    }
    map
}

/// DaWorldGlobe::SeaLevelTempAt (globe:9936-9996), kelvin. By far zones the game divides by the sun's strength in their orbit, which `Rolled` doesn't have; none of our worlds lies in one.
fn sea_level_temp(of: &Rolled, lat: f32) -> f32 {
    let density = of.air as f32 / 100.0;
    let equator = 273.0 + 20.0 + 40.0 * density
        + match of.zone {
            Zone::Inner => 15.0,
            Zone::Outer => -20.0,
            _ => 0.0,
        };
    let pole = equator * density;
    pole + cosf(lat) * (equator - pole)
}

/// VaporPressureOverWater and OverIce (wx.h:298-333), bars at a temperature in kelvin; which of them, by the zone (wx:614-618).
fn vapor_pressure(of: &Rolled, t: f32) -> f32 {
    let e = match of.zone {
        Zone::Inner | Zone::Habitable => -6_094.464_2 * (1.0 / t) + 21.124_995_2 - 0.027_245_52 * t + 0.000_016_853_396 * t * t + 2.457_550_6 * logf(t),
        _ => -5_504.408_8 * (1.0 / t) - 3.570_462_8 - 0.017_337_458 * t + 0.000_006_520_420_9 * t * t + 6.129_502_7 * logf(t),
    };
    expf(e) * 0.000_01
}

/// InitMoisture (wx:510-647): bars of vapor in each cell, the south pole's row first.
fn moisture(of: &Rolled, dice: &mut AuDice, cloud_scale: f32, wide: usize, tall: usize) -> Vec<f32> {
    let mut map = noise_map(dice, 7, wide, tall, f32::abs);
    let peak = map.iter().fold(0.0f32, |a, b| a.max(*b));
    let cloudiness = (of.air as f32 / 100.0) * (of.water as f32 / 100.0) * 4.0 * cloud_scale;
    let at_equator = vapor_pressure(of, sea_level_temp(of, 0.0));
    let each = at_equator * cloudiness / peak;
    for (iy, row) in map.chunks_exact_mut(wide).enumerate() {
        let lat = (iy as f32 + 0.5) / tall as f32 * PI - PI / 2.0;
        let here = vapor_pressure(of, sea_level_temp(of, lat));
        let skew = if at_equator > 0.0 { here / at_equator } else { 0.0 };
        for v in row {
            *v = *v * skew * each;
        }
    }
    map
}

/// InitPressure (wx:650-774): bars over or under the usual. SeaLevelPressure: daworld.cpp:1646-1659.
fn pressures(of: &Rolled, dice: &mut AuDice, wide: usize, tall: usize) -> Vec<f32> {
    let mut map = noise_map(dice, 6, wide, tall, |v| v);
    let peak = map.iter().fold(0.0f32, |a, b| a.max(*b));
    let density = of.air as f32 / 100.0;
    let usual = (f64::from(density * density) * 4.053) as f32;
    let most = (f64::from(usual) * 0.032) as f32;
    let each = (most / peak).abs();
    for v in &mut map {
        *v *= each;
    }
    map
}

/// None for a globe without air or without water.
pub fn weather(of: &Rolled) -> Option<WeatherMap> {
    if of.air == 0 || of.water == 0 || of.zone == Zone::Inferno {
        return None;
    }
    let profile = Profile::of(of);
    // LongitudeDivisions, LatitudeDivisions.
    let wide = (2 * of.radius).min(240) as usize * 5;
    let tall = wide / 2;
    // InitSphere (wx:484-507): the pressure's dice are the moisture's own at the start, one throw on.
    let mut dice = AuDice(of.seed);
    let vapor = moisture(of, &mut dice.clone(), profile.cloud_scale, wide, tall);
    dice.next();
    let pressure = pressures(of, &mut dice, wide, tall);

    // ShaderData (wx:1480-1587) for the low clouds, 12 degrees colder than the sea's level: colder still under a high pressure. It turns no row over: the pressure's rows are read by the latitude from the north, the vapor's from the south, and so it is here.
    let mut saturation = vec![0.0f32; wide * tall];
    for (iy, row) in saturation.chunks_exact_mut(wide).enumerate() {
        let lat = PI / 2.0 - (iy as f32 + 0.5) / tall as f32 * PI;
        let usual = sea_level_temp(of, lat) - 12.0;
        for (s, p) in row.iter_mut().zip(&pressure[iy * wide..]) {
            *s = vapor_pressure(of, (usual - (p / 0.016_933_3) * 10.0).max(0.0));
        }
    }
    // It gives both as shares of their range, and VolCloudsActive makes pressures of them again.
    let there_and_back = |map: &mut [f32]| {
        let (lo, hi) = map.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
        let range = hi - lo;
        for v in map {
            let share = if range != 0.0 { (*v - lo) / range } else { *v };
            *v = lo + share * range;
        }
    };
    let mut vapor = vapor;
    there_and_back(&mut saturation);
    there_and_back(&mut vapor);

    let mut logs = Vec::with_capacity(wide * tall * 2);
    let mut inside = vec![];
    for iy in (0..tall).rev() {
        for (sp, vp) in saturation[iy * wide..][..wide].iter().zip(&vapor[iy * wide..][..wide]) {
            logs.push(if *sp > 0.0 { logf(*sp) } else { 80.0 });
            logs.push(if *vp > 0.0 { logf(*vp) } else { -120.0 });
            if *sp > 0.0 && vp > sp {
                inside.push(logf(vp / sp));
            }
        }
    }
    inside.sort_by(f32::total_cmp);
    let log_rh = inside.get(inside.len() * 85 / 100).map_or(1.0, |v| v.max(0.4));

    // LayerAltitude (wx:1590-1613).
    let air = AIR_TOP_FT as f32;
    let (low, middle) = (air * 2.0 / 10.0, air * 4.0 / 10.0);
    Some(WeatherMap {
        wide: wide as u32,
        tall: tall as u32,
        logs,
        log_rh,
        cloud_scale: ((profile.cloud_scale - 0.35) / 1.85).clamp(0.0, 1.0),
        color: profile.cloud_color,
        low,
        lift: (middle - low) * 0.5,
        runs: runs(of),
    })
}

/// "Weather movement" (globe:7853-7889): 28 of the game's days go by in one of ours (UDaysPerRealDay, audef.h:1548-1557), a day longer or shorter by the world's spin (RotationSpeedFactor, daworldsphere.h:217-224), and in one the saturation goes once round and the wind's way on.
fn runs(of: &Rolled) -> [f64; 2] {
    let days_a_second = 28.0 / 86_400.0;
    let part = f64::from(of.seed % 1_001);
    let spin = if of.seed & 1 == 1 { 1.0 + 2.0 * part / 1_000.0 } else { 0.1 + 0.9 * part / 1_000.0 };
    // PrevailingWindSpeed (wx.h:134-154).
    let wind = match of.zone {
        Zone::Inferno => 1.0,
        Zone::Inner => 4.0,
        Zone::Habitable => 16.0,
        Zone::Outer => 64.0,
        Zone::Frigid => 256.0,
    };
    let round = of.radius_ft() * f64::from(PI * 2.0);
    let saturation = (round + wind * 5.0 * 24.0) / round * days_a_second * spin;
    let way = if of.seed & 1 == 1 { 1.0 } else { -1.0 };
    [way * saturation, way * saturation / 2.0]
}

#[cfg(test)]
mod recorded;

#[cfg(test)]
mod tests {
    use super::super::world::{HOME, MOON, ROLLED};
    use super::*;

    #[test]
    fn no_water_or_no_air_is_no_weather() {
        assert_eq!(weather(&ROLLED[MOON]), None);
        assert_eq!(weather(&Rolled { water: 0, ..ROLLED[HOME] }), None);
    }

    /// The last column runs on into the first, which is what the blending is for: no step there larger than those beside it.
    #[test]
    fn a_map_meets_itself_behind_the_globe() {
        let w = weather(&ROLLED[HOME]).unwrap();
        assert_eq!((w.wide, w.tall, w.logs.len()), (640, 320, 640 * 320 * 2));
        let at = |x: usize, y: usize| w.logs[(y * 640 + x) * 2];
        let step = |a: usize, b: usize| (0..320).map(|y| (at(a, y) - at(b, y)).abs()).fold(0.0f32, f32::max);
        let usual = (100..200).map(|x| step(x, x + 1)).fold(0.0f32, f32::max);
        assert!(step(639, 0) <= usual * 1.5, "{} against {usual}", step(639, 0));
    }

    /// Clouds are what all of it is for: some of the sky has them and some hasn't. With the seeds and water of world.rs, which are ours to choose.
    #[test]
    fn both_living_worlds_have_clouds_and_clear_sky() {
        for of in ROLLED.iter().filter(|r| r.water > 0) {
            let w = weather(of).unwrap();
            let clouded = w.logs.chunks_exact(2).filter(|c| c[1] > c[0]).count() as f64 / f64::from(w.wide * w.tall);
            assert!((0.05..0.8).contains(&clouded), "{}: {clouded} of it", of.name);
        }
    }
}
