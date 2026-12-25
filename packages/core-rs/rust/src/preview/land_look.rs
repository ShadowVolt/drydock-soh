// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, (c) 2026 OpenShores, Shores of Hazeron License (see NOTICE).
//! What a globe's ground is colored by, the game's way: the five pictures and the colors they are turned to (GetGroundLook), the bands by height, the sea's color, and for each corner of a tile how much grows there and
//! how much snow lies. The shader has the rest (renderer/preview/ground-look.ts). PLANET.md has what is shared; this is P3's. **globe** is OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldglobe.cpp.

use super::land::Terrain;
use super::world::{Rolled, Zone};
use crate::js::jsmath::{asin, cos, sin};
use crate::render::library_files::LIBRARY_FILES;
use crate::render::textures::LIBRARY_COLORS;
use crate::vec3::{add_scaled, cross, unit_div, Vec3};
use std::f32::consts::{FRAC_PI_2, PI};

/// What we choose of a look instead of rolling it. The game's rolls are made all the same and in its order, so that with nothing chosen the answer is the game's for that id.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Wanted {
    /// A row of s_GroundBiomes (globe:155-232).
    pub biome: Option<usize>,
    /// A row of s_EarthFamilies (globe:238-254). It counts only for a biome without colors of its own.
    pub family: Option<usize>,
    /// Ours never look alien: `theme` counts as Earth's, and the blend toward a scheme (globe:422-430) as 0.
    pub like_earth: bool,
}

pub type Rgb = [f32; 3];

/// Heights over the sea's level, feet (TerrainElevationType, OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldll.cpp:4075-4150): which picture lies up to where. Beneath 0 the fifth, on a globe with a sea.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Bands {
    pub coast: f32,
    pub lowland: f32,
    /// Over it the first, the rock. The tree line, or without a sea six steps.
    pub midland: f32,
}

/// GetSeaColor and the shallows of GetTerrainLook (globe:463-581, :676-688).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SeaLook {
    /// GetSeaTint: what the sea's picture is turned to, and how far (`TINT` in flying-look.ts today).
    pub tint: [f32; 4],
    pub shallow: Rgb,
    pub deep: Rgb,
    /// From pale to dark over so many feet of water (`terSea.w`).
    pub over_ft: f32,
}

/// GroundLook and AuTerrainLook in one. Colors 0 to 1, as stored.
#[derive(Clone, PartialEq, Debug)]
pub struct GroundLook {
    /// By their files in the texture library: heights (rock), midland, lowland, coast, the sea's bottom.
    pub pictures: [&'static str; 5],
    /// Their means (GroundTileMean, globe:595-606) and what they are turned to.
    pub mean: [Rgb; 5],
    pub palette: [Rgb; 5],
    /// `terLook.x`.
    pub strength: f32,
    /// `terDry`: how far bare sand shows where little grows; 0 where nothing can.
    pub dry: f32,
    pub bands: Bands,
    pub sea: Option<SeaLook>,
}

/// LOOKKIND (globe:122-130), as the bits `Biome::kinds` has.
const FLORA: u8 = 1;
const BARREN: u8 = 2;
const MOON: u8 = 4;
const INFERNO: u8 = 8;
const FRIGID: u8 = 16;
const PENUMBRAL: u8 = 32;

/// LOOKFLAG (globe:132-141).
const DRY: u8 = 1;
const WET: u8 = 2;
const EXOTIC: u8 = 4;
const INFERNO_ZONE: u8 = 8;
const FRIGID_ZONE: u8 = 16;
const TEMPERATE_ZONE: u8 = 32;
const COLD_ZONE: u8 = 64;

/// GroundBiome.
struct Biome {
    kinds: u8,
    flags: u8,
    weight: f32,
    tiles: [&'static str; 5],
    /// How far its pictures are turned to its own colors; none: an earth family has them.
    own: Option<(f32, [Rgb; 5])>,
}
const fn biome(kinds: u8, flags: u8, weight: f32, tiles: [&'static str; 5], own: Option<(f32, [Rgb; 5])>) -> Biome {
    Biome { kinds, flags, weight, tiles, own }
}

/// s_GroundBiomes (globe:155-210). No world of ours is penumbral; its rows stay, so that a row's number is the game's.
const BIOMES: [Biome; 27] = [
    biome(FLORA | BARREN, 0, 30.0, ["RockGrayHeavy.png", "DirtModerate.png", "DirtCoarse.png", "DirtHeavy.png", "SandSmooth.png"], None),
    biome(FLORA, WET, 14.0, ["RockGrayModerate.png", "GroundHumus.png", "DirtModerate.png", "DirtHeavy.png", "SandSmooth.png"], None),
    biome(FLORA | BARREN, 0, 10.0, ["RockShale.png", "DirtGray.png", "DirtModerate.png", "Pebbles.png", "SandSmooth.png"], None),
    biome(FLORA | BARREN, DRY, 10.0, ["RockDesertCliff.png", "DirtCoarse.png", "GroundCrackedCrust.png", "SandSmooth.png", "SandSmooth.png"], Some((0.15, [[0.55, 0.36, 0.24], [0.62, 0.46, 0.30], [0.70, 0.58, 0.42], [0.78, 0.66, 0.48], [0.80, 0.68, 0.50]]))),
    biome(FLORA | BARREN, DRY, 8.0, ["RockStrata.png", "RockDesertCliff.png", "GroundCrackedCrust.png", "GroundDunes.png", "SandSmooth.png"], None),
    biome(FLORA | BARREN, 0, 8.0, ["RockBasalt.png", "GravelCinder.png", "GroundHumus.png", "GravelCinder.png", "GravelCinder.png"], None),
    biome(FLORA | BARREN, 0, 6.0, ["RockRedHeavy.png", "RockRedModerate.png", "DirtCoarse.png", "DirtHeavy.png", "SandSmooth.png"], Some((0.55, [[0.42, 0.26, 0.20], [0.62, 0.36, 0.22], [0.68, 0.42, 0.27], [0.74, 0.50, 0.34], [0.82, 0.64, 0.47]]))),
    biome(FLORA | BARREN, 0, 5.0, ["RockGraySmooth.png", "DirtGray.png", "DirtCrackedSmooth.png", "SandSmooth.png", "SandSmooth.png"], Some((0.5, [[0.74, 0.73, 0.70], [0.80, 0.78, 0.72], [0.84, 0.82, 0.76], [0.88, 0.86, 0.80], [0.90, 0.88, 0.82]]))),
    biome(FLORA, EXOTIC, 4.0, ["RockMineral.png", "MossAlien.png", "MossAlien.png", "GroundHumus.png", "SandSmooth.png"], None),
    biome(FLORA | BARREN, DRY, 4.0, ["RockGraySmooth.png", "GroundCrackedCrust.png", "GroundCrackedCrust.png", "GroundCrackedCrust.png", "SandSmooth.png"], Some((0.45, [[0.70, 0.70, 0.70], [0.88, 0.87, 0.84], [0.90, 0.89, 0.86], [0.86, 0.84, 0.80], [0.82, 0.78, 0.70]]))),
    biome(MOON, INFERNO_ZONE, 20.0, ["RockGrayCoarse.png", "RockBrownModerate.png", "RockBrown.png", "RockBrown.png", "RockBrown.png"], None),
    biome(MOON, FRIGID_ZONE, 20.0, ["IceModerate.png", "DirtGray.png", "RockGrayHeavy.png", "RockGrayHeavy.png", "RockGrayHeavy.png"], None),
    biome(MOON, TEMPERATE_ZONE, 20.0, ["RockGraySmooth.png", "DirtGray.png", "RockGrayHeavy.png", "RockGrayHeavy.png", "RockGrayHeavy.png"], None),
    biome(MOON, 0, 10.0, ["RockBasalt.png", "GravelCinder.png", "GravelCinder.png", "GravelCinder.png", "GravelCinder.png"], None),
    biome(MOON, 0, 6.0, ["RockRedSmooth.png", "RockBrownModerate.png", "RockBrown.png", "RockBrown.png", "RockBrown.png"], Some((0.3, [[0.50, 0.32, 0.24], [0.56, 0.36, 0.26], [0.46, 0.30, 0.22], [0.46, 0.30, 0.22], [0.46, 0.30, 0.22]]))),
    biome(MOON, 0, 6.0, ["RockGraySmooth.png", "DirtGray.png", "RockGraySmooth.png", "RockGraySmooth.png", "RockGraySmooth.png"], Some((0.5, [[0.80, 0.80, 0.78], [0.74, 0.74, 0.72], [0.84, 0.84, 0.82], [0.84, 0.84, 0.82], [0.84, 0.84, 0.82]]))),
    biome(MOON, COLD_ZONE, 10.0, ["IceModerate.png", "SnowTundra.png", "IceCracked.png", "IceCracked.png", "IceCracked.png"], None),
    biome(INFERNO, 0, 14.0, ["RockGrayHeavy.png", "RockGrayCoarse.png", "RockRedModerate.png", "RockRedHeavy.png", "RockGrayCoarse.png"], None),
    biome(INFERNO, 0, 12.0, ["RockBasalt.png", "GravelCinder.png", "LavaCrust.png", "LavaCrust.png", "RockBasalt.png"], None),
    biome(INFERNO, 0, 5.0, ["RockGrayCoarse.png", "DirtGray.png", "GroundCrackedCrust.png", "DirtGray.png", "RockGrayCoarse.png"], Some((0.7, [[0.52, 0.48, 0.22], [0.78, 0.70, 0.26], [0.86, 0.78, 0.30], [0.74, 0.66, 0.24], [0.50, 0.46, 0.20]]))),
    biome(INFERNO, 0, 5.0, ["RockBasalt.png", "RockBasalt.png", "GravelCinder.png", "RockBasalt.png", "GravelCinder.png"], Some((0.4, [[0.08, 0.09, 0.13], [0.10, 0.11, 0.16], [0.14, 0.14, 0.18], [0.09, 0.10, 0.14], [0.12, 0.12, 0.16]]))),
    biome(FRIGID, 0, 14.0, ["IceModerate.png", "RockGrayModerate.png", "DirtModerate.png", "Pebbles.png", "RockGrayHeavy.png"], None),
    biome(FRIGID, 0, 10.0, ["IceModerate.png", "SnowTundra.png", "RockShale.png", "Pebbles.png", "RockGrayHeavy.png"], None),
    biome(FRIGID, 0, 8.0, ["IceModerate.png", "IceCracked.png", "IceCracked.png", "SnowTundra.png", "RockGrayHeavy.png"], None),
    biome(PENUMBRAL, 0, 14.0, ["IceModerate.png", "RockGrayHeavy.png", "RockShale.png", "RockGrayModerate.png", "IceCracked.png"], Some((0.55, [[0.70, 0.76, 0.84], [0.18, 0.19, 0.24], [0.22, 0.24, 0.30], [0.26, 0.29, 0.35], [0.06, 0.08, 0.13]]))),
    biome(PENUMBRAL, DRY, 10.0, ["RockGrayHeavy.png", "RockBasalt.png", "GravelCinder.png", "RockBasalt.png", "IceCracked.png"], Some((0.6, [[0.16, 0.15, 0.20], [0.12, 0.11, 0.16], [0.14, 0.13, 0.18], [0.11, 0.10, 0.15], [0.05, 0.05, 0.08]]))),
    biome(PENUMBRAL, WET, 10.0, ["RockGrayHeavy.png", "RockShale.png", "IceModerate.png", "SnowTundra.png", "IceCracked.png"], Some((0.45, [[0.20, 0.20, 0.27], [0.30, 0.30, 0.38], [0.62, 0.64, 0.76], [0.84, 0.82, 0.92], [0.08, 0.09, 0.15]]))),
];

/// s_AlienSchemes (globe:219-234): hue, saturation, light.
const SCHEMES: [Rgb; 20] = [
    [0.78, 0.40, 1.0], [0.88, 0.38, 1.0], [0.98, 0.42, 0.95], [0.06, 0.50, 1.0], [0.15, 0.48, 1.05], [0.25, 0.36, 1.0], [0.42, 0.34, 0.95], [0.50, 0.36, 1.0], [0.60, 0.38, 0.95], [0.68, 0.34, 0.90],
    [0.10, 0.06, 1.25], [0.62, 0.18, 0.45], [0.55, 0.45, 1.0], [0.33, 0.40, 1.0], [0.92, 0.45, 1.0], [0.02, 0.50, 0.90], [0.72, 0.45, 0.95], [0.12, 0.55, 1.05], [0.45, 0.42, 1.0], [0.83, 0.40, 1.0],
];

/// s_EarthFamilies (globe:236-262): whether a gray world may have it, and its five colors.
const FAMILIES: [(bool, [Rgb; 5]); 14] = [
    (false, [[0.52, 0.45, 0.36], [0.66, 0.50, 0.30], [0.72, 0.55, 0.30], [0.68, 0.50, 0.28], [0.84, 0.74, 0.52]]),
    (false, [[0.48, 0.36, 0.32], [0.66, 0.38, 0.26], [0.72, 0.42, 0.28], [0.62, 0.36, 0.24], [0.86, 0.66, 0.50]]),
    (true, [[0.36, 0.32, 0.28], [0.42, 0.32, 0.24], [0.46, 0.35, 0.25], [0.40, 0.30, 0.22], [0.70, 0.60, 0.46]]),
    (true, [[0.80, 0.79, 0.74], [0.78, 0.76, 0.68], [0.82, 0.80, 0.72], [0.76, 0.73, 0.64], [0.92, 0.90, 0.84]]),
    (true, [[0.40, 0.44, 0.50], [0.46, 0.48, 0.50], [0.50, 0.50, 0.50], [0.44, 0.45, 0.46], [0.72, 0.72, 0.70]]),
    (false, [[0.46, 0.46, 0.38], [0.52, 0.52, 0.36], [0.56, 0.55, 0.38], [0.50, 0.50, 0.34], [0.78, 0.74, 0.56]]),
    (true, [[0.50, 0.50, 0.50], [0.56, 0.55, 0.53], [0.60, 0.59, 0.56], [0.52, 0.51, 0.49], [0.78, 0.77, 0.74]]),
    (true, [[0.66, 0.54, 0.52], [0.70, 0.56, 0.52], [0.74, 0.60, 0.54], [0.66, 0.54, 0.50], [0.90, 0.80, 0.72]]),
    (true, [[0.20, 0.20, 0.22], [0.46, 0.30, 0.24], [0.50, 0.34, 0.26], [0.34, 0.26, 0.22], [0.40, 0.38, 0.36]]),
    (false, [[0.60, 0.58, 0.44], [0.72, 0.68, 0.40], [0.78, 0.72, 0.40], [0.70, 0.64, 0.36], [0.88, 0.84, 0.60]]),
    (false, [[0.38, 0.46, 0.40], [0.46, 0.52, 0.42], [0.50, 0.54, 0.44], [0.44, 0.48, 0.40], [0.74, 0.76, 0.66]]),
    (true, [[0.42, 0.38, 0.46], [0.50, 0.42, 0.48], [0.54, 0.46, 0.50], [0.48, 0.40, 0.44], [0.76, 0.70, 0.72]]),
    (false, [[0.56, 0.30, 0.22], [0.70, 0.38, 0.24], [0.76, 0.44, 0.28], [0.66, 0.36, 0.22], [0.86, 0.58, 0.40]]),
    (false, [[0.45, 0.44, 0.42], [0.55, 0.48, 0.36], [0.60, 0.52, 0.38], [0.52, 0.46, 0.34], [0.94, 0.92, 0.86]]),
];

/// The means of the thirteen pictures that aren't in the texture library (s_GroundTileFile, globe:114-118), worked out from the game's files (resources/atoms/shards/01/data) as the library's are. The pictures themselves aren't bundled: no world of ours has them.
const NEWER: [(&str, [f64; 3]); 13] = [
    ("GroundDunes.png", [194.0, 161.0, 119.0]),
    ("GroundCrackedCrust.png", [140.0, 135.0, 128.0]),
    ("RockStrata.png", [92.0, 80.0, 73.0]),
    ("RockDesertCliff.png", [122.0, 84.0, 55.0]),
    ("RockShale.png", [102.0, 98.0, 89.0]),
    ("GroundHumus.png", [84.0, 62.0, 51.0]),
    ("RockBasalt.png", [16.0, 26.0, 29.0]),
    ("GravelCinder.png", [75.0, 74.0, 70.0]),
    ("LavaCrust.png", [74.0, 56.0, 59.0]),
    ("IceCracked.png", [98.0, 123.0, 112.0]),
    ("SnowTundra.png", [168.0, 171.0, 181.0]),
    ("RockMineral.png", [73.0, 83.0, 77.0]),
    ("MossAlien.png", [131.0, 130.0, 94.0]),
];

/// GroundTileMean (globe:595-606), 0 to 1 in steps of 255.
pub(super) fn mean(file: &str) -> Rgb {
    let in_library = LIBRARY_FILES.iter().position(|f| *f == file).and_then(|k| LIBRARY_COLORS.get(k));
    let c = in_library.or_else(|| NEWER.iter().find(|n| n.0 == file).map(|n| &n.1)).unwrap_or(&[128.0; 3]);
    c.map(|x| (x / 255.0) as f32)
}

/// LookRand (globe:275-299).
struct LookRand(u32);

impl LookRand {
    fn new(seed: u32) -> LookRand {
        let s = seed.wrapping_mul(0x9e37_79b1) ^ 0x85eb_ca6b;
        let mut r = LookRand(if s == 0 { 0x9e37_79b9 } else { s });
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
    /// One of so many.
    fn one_of(&mut self, many: usize) -> usize {
        (self.next() * many as f32) as usize % many
    }
}

/// HslToRgb (globe:301-319).
fn hsl_to_rgb(h: f32, s: f32, l: f32) -> Rgb {
    let h = h - h.floor();
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    [h + 1.0 / 3.0, h, h - 1.0 / 3.0].map(|t| {
        let x = t - t.floor();
        if x < 1.0 / 6.0 {
            p + (q - p) * 6.0 * x
        } else if x < 0.5 {
            q
        } else if x < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - x) * 6.0
        } else {
            p
        }
    })
}

fn luma(c: &Rgb) -> f32 {
    c[0] * 0.299 + c[1] * 0.587 + c[2] * 0.114
}

/// LookKind (globe:321-334), without the penumbral.
fn kind(of: &Rolled) -> u8 {
    if grows(of) {
        FLORA
    } else if !has_air(of) {
        MOON
    } else {
        match of.zone {
            Zone::Inferno => INFERNO,
            Zone::Frigid => FRIGID,
            _ => BARREN,
        }
    }
}

/// FloraGen::Theme, what of it colors the ground and the sea (OpenShoresMain@063e763 src/lib/data/biology/floragen.cpp:17-26, :44-83, :138-194).
struct Theme {
    earth: bool,
    sea: Rgb,
    /// Hue, saturation, light.
    ground: Rgb,
}

impl Theme {
    fn of(seed: u32) -> Theme {
        // The sea, the ground, the weight. The leaves are the plants'.
        const THEMES: [(Rgb, Rgb, f32); 18] = [
            ([0.04, 0.40, 0.42], [0.99, 0.50, 0.95], 1.0),
            ([0.05, 0.48, 0.52], [0.88, 0.38, 1.1], 1.0),
            ([0.60, 0.20, 0.40], [0.80, 0.32, 1.0], 1.0),
            ([0.60, 0.45, 0.08], [0.12, 0.55, 1.15], 1.0),
            ([0.72, 0.32, 0.04], [0.48, 0.45, 1.0], 1.0),
            ([0.18, 0.10, 0.50], [0.09, 0.55, 1.05], 1.0),
            ([0.08, 0.44, 0.22], [0.03, 0.55, 0.85], 1.0),
            ([0.03, 0.04, 0.07], [0.10, 0.06, 1.6], 0.8),
            ([0.06, 0.55, 0.60], [0.75, 0.10, 0.45], 1.0),
            ([0.40, 0.44, 0.50], [0.68, 0.30, 0.8], 0.8),
            ([0.36, 0.08, 0.40], [0.15, 0.45, 1.0], 0.8),
            ([0.45, 0.12, 0.08], [0.0, 0.12, 0.5], 0.7),
            ([0.10, 0.55, 0.50], [0.97, 0.40, 1.2], 1.0),
            ([0.75, 0.36, 0.06], [0.47, 0.50, 1.0], 1.0),
            ([0.55, 0.06, 0.14], [0.58, 0.25, 0.9], 0.9),
            ([0.05, 0.40, 0.42], [0.80, 0.45, 0.85], 1.0),
            ([0.30, 0.62, 0.48], [0.95, 0.30, 1.25], 0.8),
            ([0.58, 0.30, 0.12], [0.06, 0.45, 0.9], 0.8),
        ];
        fn mix(a: u64, b: u64) -> u64 {
            let z = a.wrapping_add(0x9E37_79B9_7F4A_7C15).wrapping_add(b << 6).wrapping_add(b >> 2) ^ b.wrapping_mul(0xBF58_476D_1CE4_E5B9);
            let z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            let z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }
        let mut state = mix(mix(u64::from(seed), 0x7E3E), 0x6A09_E667_F3BC_C909);
        let mut unit = || {
            let old = state;
            state = old.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            let next = ((((old >> 18) ^ old) >> 27) as u32).rotate_right((old >> 59) as u32);
            (next >> 8) as f32 * (1.0 / 16_777_216.0)
        };
        let earth = unit() < 0.08;
        let mut pick = unit() * THEMES.iter().fold(0.0, |sum, t| sum + t.2);
        let mut chosen = &THEMES[THEMES.len() - 1];
        for t in &THEMES {
            if pick < t.2 {
                chosen = t;
                break;
            }
            pick -= t.2;
        }
        // The leaves' hue, saturation and value.
        for _ in 0..3 {
            unit();
        }
        let sea = chosen.0.map(|x| (x * (0.85 + (1.15 - 0.85) * unit())).clamp(0.0, 1.0));
        let [hue, saturation, light] = chosen.1;
        Theme { earth, sea, ground: [(hue + (unit() * 2.0 - 1.0) * 0.03 + 1.0) % 1.0, saturation, light] }
    }
    fn wanted(of: &Rolled) -> Theme {
        let t = Theme::of(of.seed);
        Theme { earth: t.earth || of.look.like_earth, ..t }
    }
}

/// The biome's choice in GetGroundLook (:350-392). No air of ours is exotic, corrosive or insidious.
fn roll_biome(of: &Rolled, kind: u8, rand: &mut LookRand) -> usize {
    let weights = BIOMES.map(|b| {
        let has = |flag: u8| b.flags & flag != 0;
        let mut w = if b.kinds & kind != 0 { b.weight } else { 0.0 };
        if has(DRY) {
            w *= if of.water < 35 { 2.5 } else { 0.5 };
        }
        if has(WET) {
            w *= if of.water > 55 { 2.0 } else { 0.6 };
        }
        if has(EXOTIC) {
            w *= 0.6;
        }
        let elsewhere = (has(INFERNO_ZONE) && of.zone != Zone::Inferno)
            || (has(FRIGID_ZONE) && of.zone != Zone::Frigid)
            || (has(TEMPERATE_ZONE) && matches!(of.zone, Zone::Inferno | Zone::Frigid))
            || (has(COLD_ZONE) && !matches!(of.zone, Zone::Outer | Zone::Frigid));
        if elsewhere { 0.0 } else { w }
    });
    let mut r = rand.next() * weights.iter().fold(0.0, |sum, w| sum + w);
    let mut pick = 0;
    for (i, w) in weights.iter().enumerate() {
        if r < *w || i == weights.len() - 1 {
            pick = i;
            if *w > 0.0 {
                break;
            }
        }
        r -= w;
    }
    pick
}

/// GetGroundLook, GetTerrainLook (globe:342-461, :644-691).
pub fn ground_look(of: &Rolled) -> GroundLook {
    look_by(of, of.seed, &mean)
}

/// The game rolls a look by the world's id and takes its theme by its GenSeed (`of.seed` here). Ours have one number for both; the recordings have two, and their own means of the pictures.
fn look_by(of: &Rolled, id: u32, mean_of: &dyn Fn(&'static str) -> Rgb) -> GroundLook {
    let kind = kind(of);
    let mut rand = LookRand::new(id);
    let rolled = roll_biome(of, kind, &mut rand);
    let biome = &BIOMES[of.look.biome.unwrap_or(rolled)];
    let mean = biome.tiles.map(mean_of);

    let (strength, natural) = biome.own.unwrap_or_else(|| {
        let gray_only = kind == MOON || kind == FRIGID;
        let allowed: Vec<usize> = (0..FAMILIES.len()).filter(|k| !gray_only || FAMILIES[*k].0).collect();
        let rolled = allowed[rand.one_of(allowed.len())];
        let family = &FAMILIES[of.look.family.unwrap_or(rolled)].1;
        let amount = 0.45 + rand.next() * 0.5;
        let warm = (rand.next() - 0.5) * 0.14;
        let bright = 1.0 + (rand.next() - 0.5) * 0.2;
        let turned = std::array::from_fn(|i| {
            let (from, to) = (&mean[i], &family[i]);
            let (l, fl) = (luma(from), luma(to).max(0.02));
            let c: Rgb = std::array::from_fn(|c| from[c] + (to[c] * l / fl * 0.6 + to[c] * 0.4 - from[c]) * amount);
            [c[0] * (bright * (1.0 + warm)), c[1] * bright, c[2] * (bright * (1.0 - warm))]
        });
        (0.3 + amount * 0.45, turned)
    });

    let theme = Theme::wanted(of);
    let themed = kind == FLORA && !theme.earth;
    let (a, b) = (rand.next(), rand.next());
    let alien = if of.look.like_earth {
        0.0
    } else if themed {
        0.78 + b * 0.17
    } else if kind == FLORA {
        if a < 0.5 { 0.0 } else { 0.15 + b * 0.3 }
    } else if a < 0.35 {
        0.0
    } else {
        0.15 + b * 0.7
    };
    let scheme = SCHEMES[rand.one_of(SCHEMES.len())];
    let [hue, saturation, light] = if themed { theme.ground } else { scheme };
    let shift = (rand.next() - 0.5) * 0.08;
    let spread = rand.next() * 0.12;
    let palette = std::array::from_fn(|i| {
        let own_hue = (i as f32 - 2.0) * spread * 0.5 + (rand.next() - 0.5) * 0.04;
        let to = hsl_to_rgb(hue + shift + own_hue, saturation, (luma(&natural[i]) * light).min(0.92).max(0.06));
        std::array::from_fn(|c| (natural[i][c] + (to[c] - natural[i][c]) * alien).clamp(0.0, 1.0))
    });

    GroundLook { pictures: biome.tiles, mean, palette, strength: (alien * 0.92).max(strength), dry: if kind == FLORA { 0.85 } else { 0.0 }, bands: bands(of), sea: sea_look(of, id) }
}

/// TerrainElevationType: where it goes from one of its kinds to the next, as the lookup tables of globe:6111-6400 take them, the three highest for one.
fn bands(of: &Rolled) -> Bands {
    let (step, trees) = (of.step() as f32, of.tree_line() as f32);
    if of.water > 0 {
        Bands { coast: step / 2.0, lowland: step, midland: trees }
    } else {
        Bands { coast: step / 2.0, lowland: step * 3.0, midland: trees.min(step * 6.0) }
    }
}

/// GetSeaColor (globe:463-566): the color, and how far the sea's picture is turned to it.
fn sea_color(of: &Rolled, id: u32) -> Option<(Rgb, f32)> {
    /// The kinds: 1 any, 2 warm, 4 green, 8 cold, 16 dry, 32 strange, 64 molten, 128 frozen.
    const SEAS: [(Rgb, f32, u32); 28] = [
        ([0.08, 0.22, 0.48], 6.0, 1), ([0.06, 0.34, 0.52], 6.0, 1), ([0.05, 0.36, 0.38], 5.0, 1), ([0.08, 0.46, 0.46], 3.0, 2), ([0.06, 0.36, 0.24], 3.0, 2), ([0.18, 0.34, 0.14], 2.0, 4), ([0.18, 0.24, 0.30], 3.0, 8),
        ([0.10, 0.12, 0.40], 2.0, 8), ([0.30, 0.28, 0.16], 2.0, 16), ([0.24, 0.42, 0.36], 2.0, 1), ([0.30, 0.10, 0.30], 3.0, 32), ([0.40, 0.16, 0.10], 3.0, 32), ([0.38, 0.36, 0.08], 3.0, 32), ([0.22, 0.12, 0.40], 2.0, 32),
        ([0.10, 0.40, 0.18], 3.0, 32), ([0.46, 0.30, 0.06], 2.0, 32), ([0.36, 0.40, 0.44], 2.0, 32), ([0.04, 0.05, 0.08], 2.0, 32), ([0.48, 0.12, 0.26], 2.0, 32), ([0.16, 0.46, 0.40], 2.0, 32),
        ([1.0, 0.10, 0.0], 4.0, 64), ([1.0, 0.35, 0.0], 3.0, 64), ([0.95, 0.05, 0.05], 2.0, 64), ([1.0, 0.55, 0.05], 2.0, 64),
        ([0.78, 1.0, 1.0], 4.0, 128), ([0.80, 0.88, 1.0], 3.0, 128), ([0.86, 0.80, 1.0], 2.0, 128), ([0.80, 1.0, 0.88], 2.0, 128),
    ];
    if of.water == 0 {
        return None;
    }
    let liquid = match of.zone {
        Zone::Inferno => 64,
        Zone::Frigid => 128,
        _ => 0,
    };
    let mut rand = LookRand::new(id ^ 0x5eac_0105);
    let flora = liquid == 0 && kind(of) == FLORA;
    let theme = Theme::wanted(of);
    // Its brightness first, then a little of its own for each of the three.
    let varied = |c: &Rgb, rand: &mut LookRand| {
        let bright = 1.0 + (rand.next() - 0.5) * 0.2;
        c.map(|x| (x * bright + (rand.next() - 0.5) * 0.04).clamp(0.0, 1.0))
    };
    if flora && !theme.earth {
        return Some((varied(&theme.sea, &mut rand), 0.92));
    }
    let weights = SEAS.map(|(_, weight, kind)| {
        if liquid != 0 {
            return if kind == liquid { weight } else { 0.0 };
        }
        if kind >= 64 || (flora && kind > 2) {
            return 0.0;
        }
        weight
            * match kind {
                2 if of.zone == Zone::Inner => 2.0,
                4 => if foliage(of) > 50 { 2.0 } else { 0.5 },
                8 => if of.zone == Zone::Outer { 2.0 } else { 0.7 },
                16 => if of.water < 35 { 2.0 } else { 0.5 },
                32 => 1.1,
                _ => 1.0,
            }
    });
    let mut r = rand.next() * weights.iter().fold(0.0, |sum, w| sum + w);
    let mut pick = 0;
    for (i, w) in weights.iter().enumerate() {
        if *w > 0.0 {
            pick = i;
            if r < *w {
                break;
            }
        }
        r -= w;
    }
    let mut c = varied(&SEAS[pick].0, &mut rand);
    match of.zone {
        Zone::Inner => c[1] = (c[1] * 1.08).min(1.0),
        Zone::Outer => c = c.map(|x| x * 0.88),
        _ => {}
    }
    Some((c, if liquid != 0 { 0.6 } else { 0.85 }))
}

/// GetSeaTint (globe:568-579), by DaWorld::SeaColor (OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworld.cpp:569-618), and the shallows of GetTerrainLook. A molten sea has none: `over_ft` is 0.
fn sea_look(of: &Rolled, id: u32) -> Option<SeaLook> {
    let (c, strength) = sea_color(of, id)?;
    let base: [f64; 3] = match of.zone {
        Zone::Inferno => [255.0, 25.0, 0.0],
        Zone::Inner => [25.0, 91.0, 107.0],
        Zone::Habitable => [25.0, 79.0, 110.0],
        Zone::Outer => [25.0, 66.0, 114.0],
        Zone::Frigid => [200.0, 255.0, 255.0],
    };
    let light = ((base[0] / 255.0 * 0.299 + base[1] / 255.0 * 0.587 + base[2] / 255.0 * 0.114) as f32).max(0.02);
    let [r, g, b] = c.map(|x| x * 0.27 / light);
    Some(SeaLook {
        tint: [r, g, b, strength],
        shallow: std::array::from_fn(|k| (c[k] * 0.7 + if k == 0 { 0.22 } else { 0.34 }).min(1.0)),
        deep: c.map(|x| x * 0.42),
        over_ft: if of.zone == Zone::Inferno { 0.0 } else { (of.step() * 0.6) as f32 },
    })
}

/// How high a globe's highest ground is, feet over the sea's level (AuVolClouds::LandPeak, globe:11309): frost lies on what comes near it. 1 for a globe without frost (OpenShoresMain@063e763 src/lib/atom/entities/celestial/dasolarsystem.cpp:2694).
/// The game has it from the corners of its coarse globe, some 48,000 heights. Here 3,000 places strewn evenly, then uphill from the eight highest: some 15 ms, reasoned, asked once a start.
pub fn peak(on: &Terrain) -> f32 {
    const PLACES: u32 = 3_000;
    const LEAST_FT: f64 = 200.0;
    if on.of.air == 0 || matches!(on.of.zone, Zone::Inferno | Zone::Inner) {
        return 1.0;
    }
    let mut found: Vec<(f64, Vec3)> = (0..PLACES)
        .map(|k| {
            let z = 1.0 - (f64::from(k) + 0.5) * 2.0 / f64::from(PLACES);
            let (round, out) = (f64::from(k) * 2.399_963_229_728_653, (1.0 - z * z).sqrt());
            let own = [cos(round) * out, sin(round) * out, z];
            (on.high(&own), own)
        })
        .collect();
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut best = 1.0f64;
    for (mut high, mut at) in found.into_iter().take(8) {
        let mut stride = 0.03;
        while stride * on.of.radius_ft() > LEAST_FT {
            let side = unit_div(&cross(if at[2].abs() < 0.9 { &[0.0, 0.0, 1.0] } else { &[1.0, 0.0, 0.0] }, &at));
            let ahead = cross(&at, &side);
            let beside = [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)].map(|(a, b)| {
                let own = unit_div(&add_scaled(&add_scaled(&at, &side, a * stride), &ahead, b * stride));
                (on.high(&own), own)
            });
            match beside.iter().max_by(|a, b| a.0.total_cmp(&b.0)) {
                Some(b) if b.0 > high => (high, at) = *b,
                _ => stride /= 2.0,
            }
        }
        best = best.max(high);
    }
    best as f32
}

/// CanHaveFlora (OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldglobe.h:520-560). Both kinds of air we have let plants grow.
fn grows(of: &Rolled) -> bool {
    has_air(of) && of.air >= 10 && matches!(of.zone, Zone::Inner | Zone::Habitable | Zone::Outer)
}
/// CanHaveAtmosphere: the globe is large enough for air, not that it has any.
fn has_air(of: &Rolled) -> bool {
    (29..=128).contains(&of.radius)
}

/// AverageFoliage (OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldll.cpp:4748-4768), 0 to 100.
fn foliage(of: &Rolled) -> u32 {
    if !grows(of) {
        return 0;
    }
    let all = (of.air as f32 / 100.0 * 100.0 * of.water as f32 * 100.0 / 50.0) as u32;
    let here = match of.zone {
        Zone::Inner => all * 3 / 4,
        Zone::Outer => all * 2 / 3,
        _ => all,
    };
    here.min(100)
}

/// How much grows at a place, 0 to 1: VegetationAt by 100 (globe:10571-10645), outside of every enclosure, before its cut to whole percents. `high`: feet over the sea's level, the place's own height.
/// Under the sea's level it is 0, as the game has it for what it draws (globe:10383-10386); its weeds under water are plants, and we have none.
pub fn growth(on: &Terrain, own: &Vec3, high: f64) -> f32 {
    let of = on.of;
    let average = foliage(of);
    // CanHaveFloraAtAltitude (globe:10511-10568).
    let above = high as f32;
    let ends = if of.zone == Zone::Habitable { of.tree_line() } else { of.step() };
    if average == 0 || above < 0.0 || (of.water > 0 && above <= 0.0) || f64::from(above) >= ends {
        return 0.0;
    }
    let moisture = on.params.moisture(own, f64::from(above) / of.tree_line());
    let all = (on.params.vegetation(moisture) as f32 * average as f32 * 2.0).min(100.0);
    // The floor is at most .41: a globe with some growth has that much in each of its zones.
    all.max((on.params.growth_floor(own, moisture) * 100.0) as f32) / 100.0
}

/// CanHaveSnow (OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldll.h:2344-2351).
fn snows(of: &Rolled) -> bool {
    of.zone != Zone::Inferno && of.water > 15 && of.air as f32 / 100.0 >= 0.4
}

/// PolarLatitude (OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldll.cpp:3937-3948), radians: 68 degrees at Home.
fn polar(of: &Rolled) -> f32 {
    FRAC_PI_2 * (1.0 - of.water as f32 / 100.0 * ((of.zone as u32).min(Zone::Frigid as u32) as f32 / 5.0))
}

/// SnowCoverage, 0 to 1 (OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldglobe.h:1298-1339).
pub fn snow(of: &Rolled, own: &Vec3, high: f64) -> f32 {
    if !snows(of) {
        return 0.0;
    }
    let high = high as f32;
    // PeakAltitudeMSL, AlpineAltitudeMSL (:1019-1029).
    let over_trees = |steps: f32| (of.tree_line() + of.step() * f64::from(steps)) as f32;
    let (alpine, peak) = (over_trees(0.4), over_trees(0.75));
    if high >= peak {
        return 1.0;
    }
    let latitude = asin(own[2].clamp(-1.0, 1.0)) as f32;
    let at_pole = if latitude.abs() + high / 100.0 * (PI / 180.0) <= polar(of) {
        0.0
    } else if high <= 0.0 {
        0.3
    } else {
        0.8 + 0.2 * high / peak
    };
    if high > alpine { at_pole.max((high - alpine) / (peak - alpine)) } else { at_pole }
}

#[cfg(test)]
mod recorded;

#[cfg(test)]
mod tests {
    use super::super::world::{HOME, MOON as THE_MOON, OTHER, ROLLED};
    use super::*;

    const EQUATOR: Vec3 = [1.0, 0.0, 0.0];
    const POLE: Vec3 = [0.0, 0.0, 1.0];

    #[test]
    fn snow_lies_at_the_poles_and_on_the_peaks_and_never_without_air() {
        let home = &ROLLED[HOME];
        // The alpine height is 1,560 ft, the peaks' 1,634.
        assert_eq!(snow(home, &EQUATOR, 1_500.0), 0.0);
        assert!((snow(home, &EQUATOR, 1_597.0) - 0.5).abs() < 0.02);
        assert_eq!(snow(home, &EQUATOR, 1_700.0), 1.0);
        assert_eq!(snow(home, &POLE, -100.0), 0.3);
        assert!((snow(home, &POLE, 100.0) - 0.812).abs() < 0.001);
        // Polar from 68.4 degrees on, and by a degree less for each 100 ft.
        let at = |degrees: f64| [cos(degrees.to_radians()), 0.0, sin(degrees.to_radians())];
        assert_eq!((snow(home, &at(68.0), 0.0), snow(home, &at(-69.0), 0.0)), (0.0, 0.3));
        assert!(snow(home, &at(66.0), 300.0) > 0.8);
        assert_eq!(snow(&ROLLED[THE_MOON], &POLE, 2_000.0), 0.0);
    }

    #[test]
    fn the_three_worlds_have_the_look_we_chose() {
        let [home, moon, other] = [HOME, THE_MOON, OTHER].map(|k| ground_look(&ROLLED[k]));
        assert_eq!(home.pictures, ["RockGrayHeavy.png", "DirtModerate.png", "DirtCoarse.png", "DirtHeavy.png", "SandSmooth.png"]);
        assert_eq!([home.dry, moon.dry, other.dry], [0.85, 0.0, 0.85]);
        // A biome's own colors stand as they are; a family's strength goes by how far it is mixed in.
        assert_eq!((other.strength, other.palette[0]), (0.55, [0.42, 0.26, 0.20]));
        assert!(home.strength >= 0.3 + 0.45 * 0.45 && home.strength <= 0.3 + 0.95 * 0.45);
        // Red over green over blue: earth.
        assert!(home.palette.iter().all(|c| c[0] > c[1] && c[1] > c[2]));
        let near = |b: Bands, want: [f32; 3]| [b.coast - want[0], b.lowland - want[1], b.midland - want[2]].iter().all(|x| x.abs() < 1.0);
        assert!(near(home.bands, [105.0, 210.0, 1_476.4]) && near(moon.bands, [39.4, 236.2, 472.4]));
        assert!(moon.sea.is_none());
        // Of an earth-like sea's six colors all have less red than blue.
        assert!([home.sea, other.sea].iter().flatten().filter(|s| s.deep[0] < s.deep[2] && (s.over_ft - 126.0).abs() < 1.0).count() == 2);
    }

    #[test]
    fn every_picture_has_a_mean() {
        for file in BIOMES.iter().flat_map(|b| b.tiles) {
            assert!(LIBRARY_FILES.contains(&file) || NEWER.iter().any(|n| n.0 == file), "{file}");
        }
    }
}
