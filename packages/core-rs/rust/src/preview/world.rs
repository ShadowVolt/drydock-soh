// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The world the ship flies in: two stars a parsec apart. Home has a planet with a sea and its moon, the other star one planet. It can be asked, at any place, whose sway it is in, which way is up, how high the
//! ground and the sea are there, how thick the air is and how hard it pulls. FLIGHT.md has the worked numbers and what is ours in them.
//!
//! **The world's frame** is the one the ship began in: its origin on the ground, or for `Setting::Water` on the sea, under the ship's start; x to the ship's right, y ahead, which is north, z up. In feet.
//! It neither moves nor turns, so the home planet's middle is a fixed place some 21,000 ft under the origin, and nothing in it goes round anything. Another setting is another start and so another frame.
//!
//! **There is one frame for both stars,** where the game has one a system: a parsec is 3.5e8 ft, and a double still tells places 6e-8 ft apart there. So whose a place is, is an answer (`rules`), and passing from one star to
//! the other changes no number and hands nobody over.
//!
//! **The field.** Round the start the world is flat: within `FLAT_FT` the ground (or the sea) is the plane z = 0 to the bit and up is z, and out to `ROUND_FT` it goes over into the ball. So a ship at rest where
//! it began, and those beside it, have the numbers they had before there was a world.
//!
//! **Levels.** A height asked here is a level: how far along `up` from the frame's origin, `dot(place, up)`. Two of them at one place can be subtracted, and that is what a height over the ground is.

use super::given::GRAVITY;
use super::land::{Style, Terrain};
use super::land_look::Wanted;
use super::outside::Setting;
use crate::format::units::FEET_PER_METER;
use crate::model::mat4::{identity, Mat4};
use crate::vec3::{add, add_scaled, cross, dot, length, scale, sub, unit_div, Vec3};
use std::f64::consts::{FRAC_2_PI, FRAC_PI_2, PI};
use std::sync::OnceLock;

const UP: Vec3 = [0.0, 0.0, 1.0];

/// **The switch of the game's planets** (PLANET.md). Off, all is as it was: `hills`, five pictures by height, tiles from the run's own thread. On, the globes are `ROLLED`. The page has it as `PreviewWorld.planet`, and there is no other. It goes, and with it `hills`
/// and `Land`, once the testing phase is through.
pub const PLANET: bool = true;

named! {
    /// ORBITZONE (OpenShoresMain@063e763 src/lib/util/audef.h:529-538), in its order, which counts (PolarLatitude).
    pub enum Zone {
        Inferno = "inferno",
        Inner = "inner",
        Habitable = "habitable",
        Outer = "outer",
        Frigid = "frigid",
    }
}
named! {
    /// ATMTYPE, those of our worlds.
    pub enum AirKind {
        Standard = "standard",
        Tainted = "tainted",
    }
}

/// What the game rolls for a world as it is made, and we have chosen: all that its land, look and weather go by.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rolled {
    pub name: &'static str,
    /// m_Radius100km: 100 m each.
    pub radius: u32,
    pub zone: Zone,
    /// Percent at the sea's level, m_byAtmDensity; 0 for none.
    pub air: u32,
    pub air_kind: AirKind,
    /// AtmosphereColorStatic (OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworld.cpp:1007-1058): within its 225 or 205 and 30 or 50 more or less, chosen and not rolled.
    pub air_color: [u8; 3],
    /// Percent, m_byWater.
    pub water: u32,
    /// CreateTerrainData (OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldglobe.cpp:6994-7021): 0 to 99,999 and hundredths; at least one, two or three by the size and at most 7.4 for a planet, 1 for a moon; .46 to .85.
    pub xoff: f32,
    pub yoff: f32,
    pub frequency: f32,
    pub persistence: f32,
    /// None: the game's own choice for these numbers (GetStyle).
    pub style: Option<Style>,
    pub craters: u32,
    pub look: Wanted,
    /// For the game's rolls that stay rolls: its GenSeed and id.
    pub seed: u32,
}

impl Rolled {
    pub fn radius_ft(&self) -> f64 {
        f64::from(self.radius) * 100.0 * FEET_PER_METER
    }
    /// AltitudeIncrement (OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldsphere.h:37-40).
    pub fn step(&self) -> f64 {
        self.radius_ft() / 100.0
    }
    /// TreeLineMSL (daworldglobe.h:1034-1043; LayerAltitude, OpenShoresMain@063e763 src/lib/atom/core/auweather.cpp:1590-1613): between the cloud layers at .2 and .4 of the air's height, on a moon the lower. 1,476 ft and 984.
    /// Worked out in floats, as there: every height is a multiple of it.
    pub fn tree_line(&self) -> f64 {
        let air = AIR_TOP_FT as f32;
        let (low, middle) = (air * 2.0 / 10.0, air * 4.0 / 10.0);
        f64::from(if self.radius >= 30 { (low + middle) / 2.0 } else { low })
    }
}

/// The three worlds, by `HOME`, `MOON`, `OTHER`. **Fixed in version 1.** Home's land is the owner's pick by eye: candidate 44 of fifty the game's own code drew (a recorder of the game code (not in this repository)).
pub static ROLLED: [Rolled; 3] = [
    Rolled {
        name: "Example I",
        radius: 64,
        zone: Zone::Habitable,
        air: 50,
        air_kind: AirKind::Standard,
        air_color: [195, 225, 255],
        water: 60,
        xoff: 57_104.05,
        yoff: 86_439.87,
        frequency: 6.86,
        persistence: 0.49,
        style: Some(Style::Continental),
        craters: 0,
        look: Wanted { biome: Some(0), family: Some(2), like_earth: true },
        // One the game itself takes for Earth-like, under which .42 of the sky is clouded and .39 within 15 degrees of the start (weather/recorded.rs `how_clouded_each_seed_is`).
        seed: 12,
    },
    Rolled {
        name: "Example Ia",
        radius: 24,
        zone: Zone::Habitable,
        air: 0,
        air_kind: AirKind::Standard,
        air_color: [0, 0, 0],
        water: 0,
        xoff: 70_522.18,
        yoff: 23_904.77,
        // The game's for every moon: it divides by a radius in feet there and comes to its least (daworldglobe.cpp:7004-7012).
        frequency: 1.0,
        persistence: 0.55,
        style: Some(Style::Rolling),
        craters: 16,
        look: Wanted { biome: Some(12), family: Some(6), like_earth: true },
        seed: 2,
    },
    Rolled {
        name: "Neighbor I",
        radius: 64,
        zone: Zone::Habitable,
        air: 45,
        air_kind: AirKind::Tainted,
        air_color: [240, 205, 180],
        water: 25,
        xoff: 15_667.04,
        yoff: 92_148.51,
        frequency: 5.0,
        persistence: 0.65,
        style: Some(Style::Canyon),
        craters: 0,
        look: Wanted { biome: Some(6), family: None, like_earth: true },
        // A few clouds: .096 of the sky (the same table).
        seed: 33,
    },
];

/// Where the settings lie on Home with `PLANET` on, ways in its own frame. None: searched for at the first start (`Terrain::level_place`, `deep_place`).
/// On land: latitude 33.7 degrees north, the first flat place the recorder found on this world, for the sea 1,500 ft ahead and ground within 3,000 ft that stays between -6 and 30 ft.
pub(super) const START_ON_LAND: Option<Vec3> = Some([0.8279688810393722, -0.079221269431952, 0.55515]);
/// At sea: what `deep_place` found, 1,629 ft of water, so that nobody waits for the search.
pub(super) const START_AT_SEA: Option<Vec3> = Some([-0.09621528244606037, 0.9815725022522389, 0.16510009765625003]);
/// What was found instead, once a core: the ground's thread makes its world anew for every ask.
static FOUND: [OnceLock<Vec3>; 2] = [const { OnceLock::new() }; 2];

/// RadiusStandard: 6,400 m (OpenShoresMain@063e763 src/lib/util/audef.h:1371-1386).
pub const PLANET_RADIUS_FT: f64 = 6_400.0 * FEET_PER_METER;
/// AtmosphereTopMSL (:1288-1291). A world has this shell whether there is air in it or not: within it one counts as in its atmosphere, and it pulls.
pub const AIR_TOP_FT: f64 = 1_500.0 * FEET_PER_METER;
/// MSLAtmosphereDensity of a standard world ("We consider Earth to be about 50% atmosphere density", OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworld.cpp:1654).
pub const SEA_LEVEL_AIR: f32 = 0.5;
/// FeetPerAu: four orbits (:1354-1362).
pub const AU_FT: f64 = 4.0 * 214_800.0 * FEET_PER_METER;
/// FeetPerSolarSystem, 10,633 km across, and FeetPerParsec, ten of them (:1395-1403).
pub const SYSTEM_FT: f64 = 33.0 * 214_800.0 * 1.5 * FEET_PER_METER;
pub const PARSEC_FT: f64 = 10.0 * SYSTEM_FT;
/// The radius of a small star, .115 au: a G2 and a K0 of size V alike (OpenShoresMain@063e763 src/lib/atom/entities/celestial/dastar.cpp:3499-3511, :774-776).
const STAR_RADIUS_FT: f64 = 0.115 * AU_FT;
/// How far a globe that goes round a star rules: half of FeetPerOrbit (audef.h:1354-1357; DaWorldGlobe::ZoneRadius, OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldglobe.cpp:18162-18191).
const PLANET_RULES_FT: f64 = 214_800.0 * FEET_PER_METER / 2.0;

/// A larger moon, as most are: 2,000 to 2,800 m (DaWorldGlobe::CreateMoon, daworldglobe.cpp:2214-2222). Under 2,900 m a globe has no air (CanHaveAtmosphere, daworldglobe.h:520-523), and with it no sea.
pub const MOON_RADIUS_FT: f64 = 2_400.0 * FEET_PER_METER;
/// The second of the six orbits an earth-sized planet has for moons: 6,400 + 1,500 + 10,900 + 15,800 m from middle to middle (audef.h:1288-1291, :1349-1367, :1383-1386; DaWorldSphere::CreateMoons,
/// OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldsphere.cpp:916-975, which takes any of them alike).
pub const MOON_AWAY_FT: f64 = 34_600.0 * FEET_PER_METER;
/// Half of FeetPerMoonOrbit (ZoneRadius).
const MOON_RULES_FT: f64 = 7_900.0 * FEET_PER_METER;
/// Where the moon stands over the start: ahead, a little to the right, some 28 degrees up. A choice of ours. It stays there.
const TO_MOON: Vec3 = [0.25, 0.75, 0.6];
/// Where the other star stands, seen from home: ahead, to the left, 29 degrees up. **One parsec off,** the size of a cell the game strews its systems in (OpenShoresMain@063e763 src/lib/atom/entities/celestial/dasector.cpp:205-352): two
/// minutes at warp 1, twelve seconds at warp 10. And its planet, seen from it: .75 au, where a K0's habitable orbit is (dastar.cpp:774-790), a little to our side, so that one who comes sees its day.
const TO_OTHER: Vec3 = [-0.35, 0.8, 0.487];
const OTHER_PLANET: Vec3 = [0.9, -0.3, 0.3];
/// Where the sun stands at the start: a choice of ours, a morning ahead and to starboard, so that it comes in by a windscreen and by one side.
pub const TO_SUN: [f32; 3] = [0.48, 0.36, 0.8];

/// Where the settings lie on the planet, as ways from its middle in its own frame: on land with the coast 2 km to starboard, and far out at sea.
const ON_LAND: Vec3 = [0.3, 0.812, 0.5];
const AT_SEA: Vec3 = [-0.7, -0.648, 0.3];
/// How high the ship starts in the air, and in space: 5 km over the air.
pub const AIR_START_FT: f64 = 300.0 * FEET_PER_METER;
pub const SPACE_START_FT: f64 = 6_500.0 * FEET_PER_METER;
/// How deep a ship under water starts: deep enough for all but the largest to be under whole.
pub const SEA_START_FT: f64 = 100.0;

/// The field's edge, and where the ball begins.
pub const FLAT_FT: f64 = 1_000.0;
pub const ROUND_FT: f64 = 3_000.0;
/// So far over and under the field **people** have the sea level's air and pull, as they had before the world had a height to it. The ship itself never asks for this.
const FIELD_HIGH_FT: f64 = 1_500.0;

/// The shape of a globe's ground.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Land {
    /// Half land, half sea, with hills.
    Coast,
    /// Hills alone.
    Bare,
}

/// **The one place that says how high the ground is**, in feet over the sea's level (over `radius`), along `way`, a unit way from the globe's middle in its own frame, poles on z. Basic hills, a sum of a few
/// waves, not the game's terrain. Another shape goes in here and nothing else changes: it must be smooth, the same for the same way, and quick, since a tick asks it a few times and a picture thousands of times. `shift` makes one globe's hills others than the next one's.
/// With it, how it rises along each axis of `way`, in feet a radian: the normals come from that.
pub fn hills(land: Land, shift: f64, way: &Vec3) -> (f64, Vec3) {
    // How many waves a radian, how high, which way they run, and where they begin: 12,000 to 2,300 ft from crest to crest on the planet, none steeper than 4 degrees by itself.
    const WAVES: [(f64, f64, Vec3, f64); 5] = [
        (11.0, 90.0, [0.36, 0.48, 0.8], 0.4),
        (16.5, 70.0, [0.64, -0.6, 0.48], 1.7),
        (24.0, 45.0, [-0.6, 0.64, 0.48], 2.9),
        (35.7, 28.0, [0.8, 0.36, -0.48], 4.1),
        (57.4, 15.0, [0.48, 0.6, -0.64], 5.3),
    ];
    let (mut high, mut rises) = (0.0, [0.0; 3]);
    for (many, most, along, from) in &WAVES {
        let (sine, cosine) = sin_cos(many * dot(along, way) + from + shift * many);
        high += most * sine;
        rises = add_scaled(&rises, along, most * many * cosine);
    }
    match land {
        // Land where x is positive, some 670 ft at most with the waves on it; the sea's bottom goes down to 3,600 ft. Both leave the coast at 5 degrees.
        Land::Coast => {
            let x = way[0];
            let part = 1.0 + 3.5 * x;
            let (base, rise) = if x > 0.0 { (2_000.0 * x / part, 2_000.0 / (part * part)) } else { (2_000.0 * x - 1_500.0 * x * x, 2_000.0 - 3_000.0 * x) };
            rises[0] += rise;
            (base + high, rises)
        }
        Land::Bare => (high, rises),
    }
}

/// Sine and cosine for the hills, to some 1e-13: jsmath's are right to the last bit and take many times as long, and a picture asks for tens of thousands. Additions and products alone, so the same on every machine.
fn sin_cos(x: f64) -> (f64, f64) {
    let quarters = (x * FRAC_2_PI).round();
    let r = x - quarters * FRAC_PI_2;
    let q = r * r;
    let sine = r * (1.0 - q / 6.0 * (1.0 - q / 20.0 * (1.0 - q / 42.0 * (1.0 - q / 72.0 * (1.0 - q / 110.0 * (1.0 - q / 156.0))))));
    let cosine = 1.0 - q / 2.0 * (1.0 - q / 12.0 * (1.0 - q / 30.0 * (1.0 - q / 56.0 * (1.0 - q / 90.0 * (1.0 - q / 132.0 * (1.0 - q / 182.0))))));
    match quarters.rem_euclid(4.0) as u8 {
        0 => (sine, cosine),
        1 => (cosine, -sine),
        2 => (-sine, -cosine),
        _ => (-cosine, sine),
    }
}

/// A star. The one a place is nearest to has it in its system.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Star {
    pub name: &'static str,
    pub middle: Vec3,
    pub radius: f64,
    /// ChartColor, which is SunColor without the lot in it (dastar.cpp:6197-6220).
    pub color: [u8; 3],
}

/// A planet or a moon.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Globe {
    pub name: &'static str,
    /// Its place in `World::stars`.
    pub star: usize,
    /// For a moon, its planet's place in `World::globes`.
    pub round: Option<usize>,
    /// Its middle, in the world's frame.
    pub middle: Vec3,
    /// From the world's frame to its own, a turn alone: poles on z, longitude 0 on x.
    pub own: Mat4,
    /// To its sea's level, or what counts as that.
    pub radius: f64,
    /// The air's density at that level; 0 for none.
    pub air: f32,
    pub sea: bool,
    pub land: Land,
    /// `hills`' shift.
    pub shift: f64,
    /// Its land by the game, None with `PLANET` off: then `land` and `shift` hold.
    pub terrain: Option<&'static Terrain>,
    /// Within this of its middle, up is away from it.
    pub rules: f64,
}

impl Globe {
    /// Gravity, ft/s², `away` from its middle: the standard pull by its size (audef.h:1528-1531, OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldglobe.h:240-257). 12 on the moon's ground.
    pub fn gravity(&self, away: f64) -> f64 {
        if away == 0.0 {
            return 0.0;
        }
        GRAVITY * (self.radius / PLANET_RADIUS_FT) * (self.radius / away) * (self.radius / away)
    }
    /// AtmosphereDensity at a height over the sea: linear, and under the sea's level more than there (OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworld.h:329-346).
    pub fn air_at(&self, altitude: f64) -> f32 {
        if altitude >= AIR_TOP_FT { 0.0 } else { self.air * (1.0 - altitude as f32 / AIR_TOP_FT as f32) }
    }
    /// A way of the world's frame, in its own.
    pub fn in_own(&self, way: &Vec3) -> Vec3 {
        let m = &self.own;
        [0, 4, 8].map(|r| m[r] * way[0] + m[r + 1] * way[1] + m[r + 2] * way[2])
    }
    /// And back.
    pub fn out_of_own(&self, way: &Vec3) -> Vec3 {
        let m = &self.own;
        [0, 1, 2].map(|c| m[c] * way[0] + m[4 + c] * way[1] + m[8 + c] * way[2])
    }
    /// The normal of ground that is `high` along `way` and rises so, in feet a radian along each axis of the world.
    fn normal(&self, way: &Vec3, high: f64, rises: &Vec3) -> Vec3 {
        let along = add_scaled(rises, way, -dot(rises, way));
        unit_div(&add_scaled(way, &along, -1.0 / (self.radius + high)))
    }
}

/// The ground along one way from a globe's middle, `World::surface`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Surface {
    /// Feet over `Globe::radius`, both.
    pub ground: f64,
    pub sea: f64,
    /// Of the ground, in the world's frame.
    pub normal: Vec3,
}

/// The places of `World::globes` and `World::stars` that are always the same.
pub const HOME: usize = 0;
pub const MOON: usize = 1;
pub const OTHER: usize = 2;
pub const HOME_STAR: usize = 0;
pub const OTHER_STAR: usize = 1;

/// Whose sway a place is in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sway {
    /// A place in `World::globes`.
    Globe(usize),
    /// A place in `World::stars`: within half of `SYSTEM_FT` of it (m_ZoneOfControl, dastar.cpp:71, :3524-3544).
    Star(usize),
    /// Deep space, which still counts to the system of that star, the nearest.
    Between(usize),
}

/// What a place is like. Levels as at the top of this file.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Here {
    /// Where it is no globe's, up is away from the star, and nothing pulls that Preview knows of.
    pub of: Sway,
    pub up: Vec3,
    /// The ground's level, the sea's bottom among it, straight below or above. None in no globe's sway.
    pub ground: Option<f64>,
    /// The sea's level, where there is sea and not land.
    pub sea: Option<f64>,
    /// AltitudeMSL: over the sea's level, whether there is sea here or not. Over the star's surface in its sway or between (daatom.cpp:7082).
    pub altitude: f64,
    /// EB_InAtmosphere: under the top of the shell, whether there is air in it or not. Only there anything pulls at a person.
    pub in_atmosphere: bool,
    pub air_density: f32,
    /// ft/s² toward the middle, in the shell and outside it; who feels it is another matter.
    pub gravity: f64,
}

impl Here {
    /// How high the place it was asked for is over the ground or the sea there.
    fn over(&self, at: &Vec3) -> Option<f64> {
        let ground = self.ground?;
        Some(dot(at, &self.up) - self.sea.map_or(ground, |s| s.max(ground)))
    }
}

/// A place to land, for a pilot.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Landing {
    pub on: usize,
    /// In the world's frame: on the ground, or on the sea.
    pub at: Vec3,
    pub up: Vec3,
    /// The ground's normal; `up` on the sea.
    pub normal: Vec3,
    pub on_water: bool,
}

/// What of the start is flat.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Field {
    Ground,
    Sea,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct World {
    pub stars: [Star; 2],
    /// `HOME`, `MOON`, `OTHER`. Another globe is another row in here and in `of`; nothing asks how many there are.
    pub globes: [Globe; 3],
    /// Where the ship's origin was put.
    pub start: Vec3,
    /// What `of` was given: the ground's own thread makes the very same world of these two.
    pub made: (Setting, f64),
    field: Field,
}

impl World {
    /// The world as it lies for a ship that starts so. `lowest`: the height of its lowest point in its own frame, for one that starts on the ground.
    pub fn of(setting: Setting, lowest: f64) -> World {
        World::of_with(setting, lowest, PLANET)
    }

    /// `game`: the switch, apart from it so that a case can ask for the old land while that is there.
    pub(super) fn of_with(setting: Setting, lowest: f64, game: bool) -> World {
        let (field, spot) = if setting == Setting::Water { (Field::Sea, unit_div(&AT_SEA)) } else { (Field::Ground, unit_div(&ON_LAND)) };
        let terrain = |k: usize| game.then(|| Terrain::of(k));
        let spot = match (terrain(HOME), field) {
            (None, _) => spot,
            (Some(t), Field::Ground) => START_ON_LAND.unwrap_or_else(|| *FOUND[0].get_or_init(|| t.level_place())),
            (Some(t), Field::Sea) => START_AT_SEA.unwrap_or_else(|| *FOUND[1].get_or_init(|| t.deep_place())),
        };
        let natural = terrain(HOME).map_or_else(|| hills(Land::Coast, 0.0, &spot).0, |t| t.high(&spot));
        // How far the origin is from the planet's middle.
        let deep = PLANET_RADIUS_FT + if field == Field::Ground { natural } else { 0.0 };
        let middle = [0.0, 0.0, -deep];
        let north = unit_div(&add_scaled(&UP, &spot, -spot[2]));
        let east = cross(&north, &spot);
        let start = match setting {
            // The lowest point is on the ground to the bit.
            Setting::Ground => [0.0, 0.0, -lowest],
            Setting::Air => [0.0, 0.0, AIR_START_FT],
            Setting::Space => [0.0, 0.0, SPACE_START_FT],
            Setting::Water => [0.0, 0.0, -SEA_START_FT],
        };
        let sun = add_scaled(&start, &TO_SUN.map(f64::from), AU_FT);
        let other = add_scaled(&sun, &unit_div(&TO_OTHER), PARSEC_FT);
        let planet = Globe {
            name: "Example I",
            star: HOME_STAR,
            round: None,
            middle,
            own: [east[0], north[0], spot[0], 0.0, east[1], north[1], spot[1], 0.0, east[2], north[2], spot[2], 0.0, 0.0, 0.0, 0.0, 1.0],
            radius: PLANET_RADIUS_FT,
            air: SEA_LEVEL_AIR,
            sea: true,
            land: Land::Coast,
            shift: 0.0,
            terrain: terrain(HOME),
            rules: PLANET_RULES_FT,
        };
        World {
            stars: [
                Star { name: "Example", middle: sun, radius: STAR_RADIUS_FT, color: [255, 234, 214] },
                Star { name: "Neighbor", middle: other, radius: STAR_RADIUS_FT, color: [255, 165, 66] },
            ],
            globes: [
                planet,
                Globe {
                    name: "Example Ia",
                    round: Some(HOME),
                    middle: add_scaled(&middle, &unit_div(&TO_MOON), MOON_AWAY_FT),
                    own: identity(),
                    radius: MOON_RADIUS_FT,
                    air: 0.0,
                    sea: false,
                    land: Land::Bare,
                    shift: 0.7,
                    terrain: terrain(MOON),
                    rules: MOON_RULES_FT,
                    ..planet
                },
                Globe { name: "Neighbor I", star: OTHER_STAR, middle: add_scaled(&other, &unit_div(&OTHER_PLANET), 0.75 * AU_FT), own: identity(), air: if game { ROLLED[OTHER].air as f32 / 100.0 } else { SEA_LEVEL_AIR }, shift: 1.9, terrain: terrain(OTHER), ..planet },
            ],
            start,
            made: (setting, lowest),
            field,
        }
    }

    /// The star a place is nearest to: its system's (DaSolarSystem::CheckChildExit, OpenShoresMain@063e763 src/lib/atom/entities/celestial/dasolarsystem.cpp:3672-3737). So one passes over halfway.
    pub fn star_of(&self, at: &Vec3) -> usize {
        let far = |s: &Star| length(&sub(at, &s.middle));
        (1..self.stars.len()).fold(0, |best, k| if far(&self.stars[k]) < far(&self.stars[best]) { k } else { best })
    }
    /// The way to that star, of length 1.
    pub fn to_sun(&self, at: &Vec3) -> Vec3 {
        unit_div(&sub(&self.stars[self.star_of(at)].middle, at))
    }

    /// Whose sway a place is in: a moon's lies within its planet's and goes first.
    pub fn rules(&self, at: &Vec3) -> Sway {
        let within = |k: &usize| length(&sub(at, &self.globes[*k].middle)) < self.globes[*k].rules;
        let globe = (0..self.globes.len()).filter(within).min_by(|a, b| self.globes[*a].rules.total_cmp(&self.globes[*b].rules));
        if let Some(k) = globe {
            return Sway::Globe(k);
        }
        let star = self.star_of(at);
        if length(&sub(at, &self.stars[star].middle)) < SYSTEM_FT / 2.0 { Sway::Star(star) } else { Sway::Between(star) }
    }

    /// How far a place is from the flat field, 0 on it to 1 where the ball begins. The field is a column over the start.
    fn off_field(&self, of: usize, at: &Vec3) -> f64 {
        if of != HOME || at[2] <= self.globes[HOME].middle[2] {
            return 1.0;
        }
        let out = (at[0] * at[0] + at[1] * at[1]).sqrt();
        let t = ((out - FLAT_FT) / (ROUND_FT - FLAT_FT)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    /// How high the ground and the sea are over the sea's level along `way`, a unit way from the globe's middle, with the field in them: what the page draws.
    pub fn heights(&self, of: usize, way: &Vec3) -> (f64, f64) {
        if let Some(t) = self.globes[of].terrain {
            return self.heights_on(t, of, way);
        }
        let s = self.surface(of, way);
        (s.ground, s.sea)
    }

    /// The same with the ground's normal.
    pub fn surface(&self, of: usize, way: &Vec3) -> Surface {
        let g = &self.globes[of];
        if let Some(t) = g.terrain {
            return self.surface_on(t, of, way);
        }
        let (natural, rises) = hills(g.land, g.shift, &g.in_own(way));
        let rises = g.out_of_own(&rises);
        if of != HOME || way[2] <= 0.0 {
            return Surface { ground: natural, sea: 0.0, normal: g.normal(way, natural, &rises) };
        }
        // Where the way meets the plane of the field.
        let far = -g.middle[2] / way[2];
        let on = [way[0] * far, way[1] * far, 0.0];
        let t = self.off_field(of, &on);
        let mixed = |ball: f64| if t >= 1.0 { ball } else { (far - g.radius) * (1.0 - t) + ball * t };
        match self.field {
            Field::Sea => Surface { ground: natural, sea: mixed(0.0), normal: g.normal(way, natural, &rises) },
            Field::Ground => {
                let ground = mixed(natural);
                let normal = if t <= 0.0 {
                    UP
                } else if t >= 1.0 {
                    g.normal(way, natural, &rises)
                } else {
                    // How the plane rises, and how fast it gives way to the ball: `off_field`'s own slope. Between its edges `out` isn't 0.
                    let plane = [0.0, 0.0, -far / way[2]];
                    let out = (on[0] * on[0] + on[1] * on[1]).sqrt();
                    let outward = [on[0] * far / out, on[1] * far / out, -out / way[2]];
                    let share = (out - FLAT_FT) / (ROUND_FT - FLAT_FT);
                    let gives = 6.0 * share * (1.0 - share) / (ROUND_FT - FLAT_FT) * (natural - (far - g.radius));
                    let both = add(&scale(&plane, 1.0 - t), &scale(&rises, t));
                    g.normal(way, ground, &add_scaled(&both, &outward, gives))
                };
                Surface { ground, sea: 0.0, normal }
            }
        }
    }

    /// Where a way meets the plane of the field: how far that is from the globe's middle, and how much it is off the field (`off_field`). None where there is no field: that is the ball, as at 1.
    pub(super) fn on_field(&self, of: usize, way: &Vec3) -> Option<(f64, f64)> {
        if of != HOME || way[2] <= 0.0 {
            return None;
        }
        let far = -self.globes[of].middle[2] / way[2];
        let t = self.off_field(of, &[way[0] * far, way[1] * far, 0.0]);
        (t < 1.0).then_some((far, t))
    }
    /// Whether the ground is the field's plane there, and so faces up to the bit.
    pub(super) fn is_flat(&self, of: usize, way: &Vec3) -> bool {
        self.field == Field::Ground && self.on_field(of, way).is_some_and(|(_, t)| t <= 0.0)
    }

    /// `heights` on the game's land: one ask of it, or none where the field is flat. The field as in `surface`: a plane within `FLAT_FT`, to the bit, over into the land by `ROUND_FT`.
    fn heights_on(&self, t: &Terrain, of: usize, way: &Vec3) -> (f64, f64) {
        let g = &self.globes[of];
        let natural = || t.high(&g.in_own(way));
        let Some((far, off)) = self.on_field(of, way) else { return (natural(), 0.0) };
        let plane = far - g.radius;
        let mixed = |ball: f64| plane * (1.0 - off) + ball * off;
        match self.field {
            Field::Sea => (natural(), mixed(0.0)),
            Field::Ground if off <= 0.0 => (plane, 0.0),
            Field::Ground => (mixed(natural()), 0.0),
        }
    }
    /// `surface` on it: `heights_on`, and the normal by the game's way, of two more places a foot off (OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldll.cpp:3314-3353); UP on the field. Three asks: whoever needs no normal
    /// takes `heights`, and a tile's normals come from its own corners (ground.rs).
    fn surface_on(&self, t: &Terrain, of: usize, way: &Vec3) -> Surface {
        let (ground, sea) = self.heights_on(t, of, way);
        if self.is_flat(of, way) {
            return Surface { ground, sea, normal: UP };
        }
        let radius = self.globes[of].radius;
        let at = scale(way, radius + ground);
        // ArbitraryAxis there: any two ways along the ground do, as our frame isn't the game's.
        let x = unit_div(&cross(if way[2].abs() < 0.9 { &UP } else { &[1.0, 0.0, 0.0] }, way));
        let y = cross(way, &x);
        let to = |by: &Vec3| {
            let way = unit_div(&add(&at, by));
            sub(&scale(&way, radius + self.heights_on(t, of, &way).0), &at)
        };
        Surface { ground, sea, normal: unit_div(&cross(&to(&x), &to(&y))) }
    }

    /// How much the ground, or the sea over it, differs under a thing that reaches `reach` feet from a place: the highest less the lowest of its middle and eight places round it. For a pilot who looks for a place to land (orders.rs, pilot.rs):
    /// the game's land is level nowhere but at the start. None in no globe's sway. Levels over the plane the thing would stand on, so a globe's own roundness counts: 27 ft on the moon for a reach of 650. Nine asks.
    pub fn uneven(&self, at: &Vec3, reach: f64) -> Option<f64> {
        let Sway::Globe(of) = self.rules(at) else { return None };
        let g = &self.globes[of];
        let (_, _, up) = self.stands(of, at);
        let x = unit_div(&cross(if up[2].abs() < 0.9 { &UP } else { &[1.0, 0.0, 0.0] }, &up));
        let y = cross(&up, &x);
        const D: f64 = std::f64::consts::FRAC_1_SQRT_2;
        let round = [[0.0, 0.0], [1.0, 0.0], [D, D], [0.0, 1.0], [-D, D], [-1.0, 0.0], [-D, -D], [0.0, -1.0], [D, -D]];
        let levels = round.map(|[a, b]| {
            let from = sub(&add_scaled(&add_scaled(at, &x, a * reach), &y, b * reach), &g.middle);
            let way = if length(&from) > 0.0 { unit_div(&from) } else { UP };
            let (ground, sea) = self.heights(of, &way);
            dot(&scale(&way, g.radius + if g.sea { ground.max(sea) } else { ground }), &up)
        });
        Some(levels.iter().fold(f64::NEG_INFINITY, |a, b| a.max(*b)) - levels.iter().fold(f64::INFINITY, |a, b| a.min(*b)))
    }

    /// How a place lies to a globe that rules it: the way to it from the middle, how far it is off the field, and which way is up.
    fn stands(&self, of: usize, at: &Vec3) -> (Vec3, f64, Vec3) {
        let from = sub(at, &self.globes[of].middle);
        let away = length(&from);
        let way = if away > 0.0 { scale(&from, 1.0 / away) } else { UP };
        let t = self.off_field(of, at);
        let up = if t <= 0.0 {
            UP
        } else if t >= 1.0 {
            way
        } else {
            unit_div(&add(&scale(&UP, 1.0 - t), &scale(&way, t)))
        };
        (way, t, up)
    }

    /// What a place is like, by the game's rules: what the ship and its instruments ask.
    pub fn here(&self, at: &Vec3) -> Here {
        let sway = self.rules(at);
        let of = match sway {
            Sway::Globe(k) => k,
            Sway::Star(k) | Sway::Between(k) => {
                let from = sub(at, &self.stars[k].middle);
                let (away, up) = (length(&from), scale(&self.to_sun(at), -1.0));
                return Here { of: sway, up, ground: None, sea: None, altitude: away - self.stars[k].radius, in_atmosphere: false, air_density: 0.0, gravity: 0.0 };
            }
        };
        let g = &self.globes[of];
        let away = length(&sub(at, &g.middle));
        let (way, t, up) = self.stands(of, at);
        let (ground, sea) = self.heights(of, &way);
        let level = |high: f64| dot(&add_scaled(&g.middle, &way, g.radius + high), &up);
        // The field's plane is level 0 to the bit.
        let flat = |field: Field, high: f64| if t <= 0.0 && self.field == field { 0.0 } else { level(high) };
        let altitude = away - (g.radius + sea);
        let in_atmosphere = altitude < AIR_TOP_FT;
        Here {
            of: sway,
            up,
            ground: Some(flat(Field::Ground, ground)),
            sea: (g.sea && ground < sea).then(|| flat(Field::Sea, sea)),
            altitude,
            in_atmosphere,
            air_density: if in_atmosphere { g.air_at(altitude) } else { 0.0 },
            gravity: g.gravity(away),
        }
    }

    /// The same for a person outside: over the field, air and pull are the sea level's.
    pub fn here_on_foot(&self, at: &Vec3) -> Here {
        let h = self.here(at);
        if h.of == Sway::Globe(HOME) && h.in_atmosphere && at[2].abs() < FIELD_HIGH_FT && self.off_field(HOME, at) <= 0.0 {
            return Here { air_density: self.globes[HOME].air, gravity: GRAVITY, ..h };
        }
        h
    }

    /// TerrainNormal: which way the ground faces under a place. Up on the field and in no globe's sway.
    pub fn normal(&self, at: &Vec3) -> Vec3 {
        // `here` asks for no height but on a globe.
        let Sway::Globe(of) = self.rules(at) else { return self.here(at).up };
        let from = sub(at, &self.globes[of].middle);
        if from == [0.0; 3] || (self.field == Field::Ground && self.off_field(of, at) <= 0.0) {
            return UP;
        }
        self.surface(of, &unit_div(&from)).normal
    }

    /// Whether a star shines on a place: one is in its sway, and no globe stands before it. Hills throw no shadow.
    pub fn sun_reaches(&self, at: &Vec3) -> bool {
        if matches!(self.rules(at), Sway::Between(_)) {
            return false;
        }
        let to_sun = self.to_sun(at);
        self.globes.iter().all(|g| {
            let from = sub(at, &g.middle);
            let along = dot(&from, &to_sun);
            along >= 0.0 || dot(&from, &from) - along * along > g.radius * g.radius
        })
    }

    // ------------------------------------------------------------------ what a pilot asks

    /// Where to fly to: a globe's or a star's middle (its record has the size), and where the ship started.
    pub fn place_of(&self, what: Goal) -> Vec3 {
        match what {
            Goal::Globe(k) => self.globes[k].middle,
            Goal::Star(k) => self.stars[k].middle,
            Goal::Start => self.start,
        }
    }

    /// How high a place is over what is under it, the ground or the sea's surface; None in no globe's sway. The ship's lowest point is lower than its origin by `-lowest`.
    pub fn over(&self, at: &Vec3) -> Option<f64> {
        self.here(at).over(at)
    }

    /// Where one who goes straight down from a place comes to. Whether it is too steep, or water, is the pilot's to judge; `Goal::Start` has a field that is always level.
    pub fn landing_under(&self, at: &Vec3) -> Option<Landing> {
        let h = self.here(at);
        let Sway::Globe(on) = h.of else { return None };
        let over = h.over(at)?;
        let on_water = h.sea.is_some();
        Some(Landing { on, at: add_scaled(at, &h.up, -over), up: h.up, normal: if on_water { h.up } else { self.normal(at) }, on_water })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Goal {
    Globe(usize),
    Star(usize),
    Start,
}

/// Longitude and latitude of a way in a globe's own frame, radians: atan2(y, x), and up from the equator (LLOfLoc; the star's in daatom.cpp:7092-7093 are the same).
pub fn longitude_latitude(own: &Vec3) -> [f64; 2] {
    use crate::js::jsmath::{asin, atan2};
    [atan2(own[1], own[0]), if own[2] >= 1.0 { PI / 2.0 } else if own[2] <= -1.0 { -PI / 2.0 } else { asin(own[2]) }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_written_start_on_land_is_level_for_a_ship_of_1300_ft_and_has_the_sea_ahead() {
        let w = World::of_with(Setting::Ground, 0.0, true);
        let level = w.uneven(&[0.0; 3], 650.0).unwrap();
        // The ship's ahead is north. The first place that way where the sea stands over the ground, as the page draws it.
        let g = &w.globes[HOME];
        let shore = (1..=120).map(|k| f64::from(k) * 100.0).find(|out| {
            let (ground, sea) = w.heights(HOME, &unit_div(&sub(&[0.0, *out, 0.0], &g.middle)));
            sea > ground
        });
        println!("the start on land: {} ft over the sea, uneven by {level} ft for a reach of 650, the sea ahead from {shore:?} ft", -g.middle[2] - g.radius);
        assert!(level < 0.01, "{level}");
        assert!(shore.is_some_and(|out| out <= 6_000.0), "{shore:?}");
    }

    #[test]
    fn at_its_start_a_ship_has_the_numbers_it_had_before_there_was_a_world() {
        let w = World::of(Setting::Ground, -7.3);
        let h = w.here_on_foot(&w.start);
        assert_eq!((h.up, h.ground, h.sea, h.air_density, h.gravity), (UP, Some(0.0), None, 0.5, 32.0));
        assert_eq!(h.ground.map(|g| g - dot(&w.start, &h.up)), Some(-7.3));
        let h = World::of(Setting::Water, 0.0).here_on_foot(&[0.0, 0.0, -100.0]);
        assert_eq!((h.up, h.sea, h.air_density, h.gravity), (UP, Some(0.0), 0.5, 32.0));
        assert!(h.ground.is_some_and(|g| g < -1_500.0), "{h:?}");
        let w = World::of(Setting::Space, 0.0);
        let h = w.here(&w.start);
        assert_eq!((h.up, h.in_atmosphere, h.of), (UP, false, Sway::Globe(HOME)));
        assert!(w.sun_reaches(&w.start));
        assert_eq!(w.to_sun(&w.start).map(|x| x as f32), TO_SUN);
    }

    #[test]
    fn off_the_field_down_is_to_the_middle_and_nothing_jumps_on_the_way() {
        let w = World::of(Setting::Ground, 0.0);
        let at = |x: f64| w.here(&[x, 0.0, 200.0]);
        for x in [FLAT_FT, 1_500.0, 2_400.0, ROUND_FT] {
            let (a, b) = (at(x - 0.01), at(x + 0.01));
            assert!((a.ground.unwrap() - b.ground.unwrap()).abs() < 0.02 && dot(&a.up, &b.up) > 1.0 - 1e-9, "{x}");
        }
        // The other side: the planet's air is there too, and up is down.
        let h = w.here(&[0.0, 0.0, 2.0 * w.globes[HOME].middle[2] - 1_000.0]);
        assert_eq!((h.up, h.in_atmosphere), ([0.0, 0.0, -1.0], true));
        assert!(!w.sun_reaches(&[0.0, 0.0, 2.0 * w.globes[HOME].middle[2] - 1_000.0]));
    }

    #[test]
    fn the_normal_is_that_of_the_heights_on_the_field_on_its_edge_and_off_it() {
        // Of the old land: the game's own has its normal from places a foot off.
        let w = World::of_with(Setting::Ground, 0.0, false);
        for (of, at) in [(HOME, [300.0, 200.0, 0.0]), (HOME, [1_400.0, -900.0, 0.0]), (HOME, [-2_600.0, 400.0, 0.0]), (HOME, [9_000.0, 7_000.0, -2_000.0]), (MOON, add(&w.globes[MOON].middle, &[-5e3, 3e3, 4e3]))] {
            let g = &w.globes[of];
            let way = unit_div(&sub(&at, &g.middle));
            let x = unit_div(&cross(&way, &[0.6, 0.0, 0.8]));
            let y = cross(&way, &x);
            let point = |by: Vec3| {
                let way = unit_div(&add(&way, &by));
                scale(&way, g.radius + w.heights(of, &way).0)
            };
            let across = |v: &Vec3| sub(&point(scale(v, 1e-5)), &point(scale(v, -1e-5)));
            let by_points = unit_div(&cross(&across(&x), &across(&y)));
            assert!(length(&sub(&by_points, &w.surface(of, &way).normal)) < 1e-6, "{of} {at:?}");
        }
    }

    #[test]
    fn what_a_ship_would_stand_on_is_level_on_the_field_and_nowhere_else() {
        let w = World::of(Setting::Ground, 0.0);
        assert!(w.uneven(&[10.0, 20.0, 50.0], 650.0).is_some_and(|u| u < 1e-9));
        let at = add(&w.globes[MOON].middle, &[5e3, -3e3, 6e3]);
        // The moon's roundness alone is 27 ft.
        assert!(w.uneven(&at, 650.0).is_some_and(|u| u > 20.0));
        assert_eq!(w.uneven(&w.stars[1].middle, 650.0), None);
    }

    #[test]
    fn the_moon_pulls_by_its_size_and_has_no_air() {
        let w = World::of(Setting::Space, 0.0);
        let at = add(&w.globes[MOON].middle, &[0.0, 0.0, MOON_RADIUS_FT]);
        let h = w.here(&at);
        assert_eq!((h.of, h.air_density, h.in_atmosphere, h.sea), (Sway::Globe(MOON), 0.0, true, None));
        assert!((h.gravity - 12.0).abs() < 1e-9);
    }

    #[test]
    fn one_passes_from_star_to_star_halfway_and_a_place_by_the_other_is_as_exact_as_a_foot_needs() {
        let w = World::of(Setting::Space, 0.0);
        let way = unit_div(&sub(&w.stars[1].middle, &w.stars[0].middle));
        let at = |share: f64| w.rules(&add_scaled(&w.stars[0].middle, &way, PARSEC_FT * share));
        assert_eq!([at(0.04), at(0.4), at(0.6), at(0.96)], [Sway::Star(0), Sway::Between(0), Sway::Between(1), Sway::Star(1)]);
        let g = &w.globes[OTHER];
        let up = unit_div(&[0.3, -0.2, 0.9]);
        let h = w.here(&add_scaled(&g.middle, &up, g.radius + 5_000.0));
        assert_eq!((h.of, h.in_atmosphere), (Sway::Globe(OTHER), false));
        assert!((h.altitude - 5_000.0).abs() < 1e-6 && dot(&h.up, &up) > 1.0 - 1e-12);
    }
}
