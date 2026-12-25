// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, (c) 2026 OpenShores, Shores of Hazeron License (see NOTICE).
//! The map of a globe, which a World Map on a ship's wall shows while the ship is in the globe's zone (DaSc::AnimateWorldMap, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:15993-16030; DaWorldGlobe::CreatePlanetTexture,
//! OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldglobe.cpp:6596-6795, and its shader GlobeFlora.f.glsl). Longitude goes from west to east over the whole width with 0 in the middle, latitude over the height, north
//! up. No light falls on it, and nothing marks where the ship is: the game has no such mark either.
//!
//! The colors are those of the ground outside (land_look.rs), a picture of the ground by its mean: at some 800 ft a texel its grain isn't to be seen. The bottom of the sea shows through less the deeper it is, as in the game.
//!
//! A map is 131,000 heights, some tenths of a second, so a thread of its own makes it (the app's worker/map-worker.ts).

use super::land::Terrain;
use super::land_look::{ground_look, growth, mean, snow, GroundLook, Rgb};
use super::world::ROLLED;
use crate::js::jsmath::{cos, sin};
use crate::vec3::Vec3;
use std::f64::consts::PI;

pub const WIDE: usize = 512;
pub const TALL: usize = WIDE / 2;

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t)
}
fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
fn luma(c: Rgb) -> f32 {
    c[0] * 0.299 + c[1] * 0.587 + c[2] * 0.114
}

/// What the maps of all globes have in common.
struct Paints {
    grass: Rgb,
    snow: Rgb,
}

/// The color of a place `high` ft over the sea's level.
fn color(look: &GroundLook, paints: &Paints, high: f32, grown: f32, snowed: f32) -> Rgb {
    let turned = |k: usize| mix(look.mean[k], look.palette[k], look.strength.min(1.0));
    let band = |h: f32| match h {
        h if look.sea.is_some() && h <= 0.0 => 4,
        h if h <= look.bands.coast => 3,
        h if h <= look.bands.lowland => 2,
        h if h <= look.bands.midland => 1,
        _ => 0,
    };
    // Five places round the height, .15 of an altitude step apart.
    let step = look.bands.coast * 2.0;
    let mut c = [0.0; 3];
    for k in -2i32..=2 {
        let share = (3 - k.abs()) as f32 / 9.0;
        let of = turned(band(high + k as f32 * step * 0.15));
        c = std::array::from_fn(|i| c[i] + of[i] * share);
    }
    if let Some(sea) = look.sea.as_ref().filter(|_| high < 0.0) {
        let [r, g, b, far] = sea.tint;
        c = mix(c, [r, g, b], far);
        if sea.over_ft > 0.0 {
            let lit = 0.6 + 0.8 * luma(c);
            let shoal = mix(c, sea.shallow.map(|x| x * lit), 0.55);
            c = mix(c, mix(shoal, sea.deep, smooth(0.0, 1.0, (-high / sea.over_ft).sqrt())), 0.85);
        }
    }
    let c = mix(c, paints.grass, smooth(0.08, 0.22, grown));
    mix(c, paints.snow, snowed)
}

/// `WIDE` x `TALL` x RGBA, the northmost row first. `of`: a globe's place in `ROLLED`.
pub fn globe_map(of: usize) -> Vec<u8> {
    let (rolled, on) = (&ROLLED[of], Terrain::of(of));
    let look = ground_look(rolled);
    let paints = Paints { grass: mean("Grass.png"), snow: mean("SnowModerate.png") };
    let mut px = Vec::with_capacity(WIDE * TALL * 4);
    for y in 0..TALL {
        let latitude = (0.5 - (y as f64 + 0.5) / TALL as f64) * PI;
        for x in 0..WIDE {
            let longitude = ((x as f64 + 0.5) / WIDE as f64 - 0.5) * 2.0 * PI;
            let own: Vec3 = [cos(latitude) * cos(longitude), cos(latitude) * sin(longitude), sin(latitude)];
            let high = on.high(&own);
            let c = color(&look, &paints, high as f32, growth(on, &own, high), snow(rolled, &own, high));
            px.extend(c.map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8));
            px.push(255);
        }
    }
    px
}

#[cfg(test)]
mod tests {
    use super::super::world::{longitude_latitude, HOME, MOON, START_AT_SEA, START_ON_LAND};
    use super::*;

    fn at(px: &[u8], own: &Vec3) -> [u8; 3] {
        let [lon, lat] = longitude_latitude(own);
        let x = ((lon / (2.0 * PI) + 0.5) * WIDE as f64) as usize;
        let y = ((0.5 - lat / PI) * TALL as f64) as usize;
        let i = 4 * (y.min(TALL - 1) * WIDE + x.min(WIDE - 1));
        [px[i], px[i + 1], px[i + 2]]
    }

    /// Sea where the globe's own land says that it is deep, and none where one can land; the poles are white. As the eye finds them on the map: by longitude from the middle and latitude from the top.
    #[test]
    fn homes_map_has_its_sea_its_land_and_its_ice_where_they_are() {
        let px = globe_map(HOME);
        assert_eq!(px.len(), WIDE * TALL * 4);
        let sea = at(&px, &START_AT_SEA.unwrap());
        assert!(sea[2] > sea[0] && sea[2] > 40, "{sea:?}");
        let land = at(&px, &START_ON_LAND.unwrap());
        assert!(land[0] >= land[2], "{land:?}");
        let pole = at(&px, &[0.0, 0.0, 1.0]);
        assert!(pole.iter().zip(sea).all(|(p, s)| *p > s), "{pole:?} {sea:?}");
        // 60 percent of it is under water.
        let wet = (0..TALL).flat_map(|y| (0..WIDE).map(move |x| (x, y))).fold((0.0, 0.0), |(wet, all), (x, y)| {
            let by = cos((0.5 - (y as f64 + 0.5) / TALL as f64) * PI);
            let i = 4 * (y * WIDE + x);
            (wet + if px[i + 2] > px[i] { by } else { 0.0 }, all + by)
        });
        assert!((0.45..0.75).contains(&(wet.0 / wet.1)), "{}", wet.0 / wet.1);
    }

    #[test]
    fn the_moons_is_gray_and_bare() {
        let px = globe_map(MOON);
        let far = px.as_chunks::<4>().0.iter().map(|p| p[..3].iter().max().unwrap() - p[..3].iter().min().unwrap()).max().unwrap();
        assert!(far < 40, "{far}");
    }

    /// Prints the three as PNGs in hex, for the eye, and how long each took.
    #[test]
    #[ignore = "for the eye"]
    fn maps_for_the_eye() {
        for of in 0..ROLLED.len() {
            let began = std::time::Instant::now();
            let px = globe_map(of);
            let took = began.elapsed().as_millis();
            let rgb: Vec<u8> = px.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
            let png = crate::geometry::png_encode::encode_png(WIDE as u32, TALL as u32, &rgb).unwrap();
            println!("map {of} {took} ms {}", png.iter().map(|b| format!("{b:02x}")).collect::<String>());
        }
    }
}
