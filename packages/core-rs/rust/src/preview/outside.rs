// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! What is outside the ship, as the ship and its people have it: the world (world.rs), asked from where the ship lies in it. The numbers of the ship's own place are worked out once a step of the ship; a person outside
//! asks for their own (`Outside::at`).

use super::around::{refresh, Around, ON_GROUND_FT};
use super::asks::Asks;
use super::body::{Body, Pose};
use super::camera::eye;
use super::frames::Lies;
use super::motion::{bounced, carry, joined, way_blocked, Moved, World};
use super::ship::Ship;
use super::turning::{into, out_of, place, place_into, place_out_of};
use super::works::Motion;
use super::world::{World as Worlds, AIR_TOP_FT};
use crate::format::errors::SohError;
use crate::geometry::rasterise::{fuzzy_zero, FUZZ};
use crate::vec3::{add, add_scaled, dot, same_point, Vec3};

const UP: Vec3 = [0.0, 0.0, 1.0];

/// Ground farther below than this isn't there yet for a person, nor for the ship's `ground_z`; no one falls that far in a tick.
const GROUND_SEEN_FT: f64 = 500.0;
/// The bottom where none is seen: farther than anyone gets.
const NO_BOTTOM_FT: f64 = 1e6;
/// One who leaves a flying ship this near the ground or the sea goes on outside; from higher they are put back.
const HOLDS_FT: f64 = 100.0;
/// A ship whose lowest point is this near the ground is there, and not in the air: it keeps the setting from flickering while it stands on its gear or skims.
const BY_THE_GROUND_FT: f64 = 30.0;
/// An eye or a middle counts as under water from this deep on, and a mouth from the second (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:77, :4055).
const UNDER_FT: f64 = 0.083;
const MOUTH_UNDER_FT: f64 = 0.5;

named! {
    /// Where the ship is: the start the user chose, and once it flies, where it has come to (`Outside::where_it_is`).
    pub enum Setting {
        Space = "space",
        /// Landed on a planet.
        Ground = "ground",
        Air = "air",
        Water = "water",
    }
}

/// By whose rules a weightless person flies. The game has two, as one in its designer always counts as in control of their movement (CanControlMovement,
/// OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.h:1155-1168), in its preview as well.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Flight {
    /// The designer's preview, in its Empty Space. Looking up tilts the head and the body stays upright, one's motion turns with one, and there is a little air
    /// (DaDesigner::GetAtomEnvironment, OpenShoresMain@063e763 src/lib/atom/entities/design/dadesigner.cpp:5405-5437).
    Designer,
    /// Near a star in play. Outside the whole body turns with the look, and one's motion keeps its way whichever way one turns.
    Play,
}

/// The one Preview has. The recorded walks are of play, and say so (recording.rs).
const FLIGHT: Flight = Flight::Play;
/// The air of the designer's Empty Space, on a person outside the ship: a slight drag and nothing more, since it isn't an atmosphere's (EB_InAtmosphere).
const DESIGNER_AIR: f32 = 0.5;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Outside {
    pub setting: Setting,
    pub world: Worlds,
    /// Where the ship lies in it: `Motion::lies`, kept here too so that whoever has the outside can turn a place of the ship's frame into the world's.
    pub lies: Lies,
    /// The local way up at the ship, in its frame: how it pitches and rolls against the world. z for one that lies level.
    pub up: Vec3,
    /// IsInAtmosphere of the ship: with it the ship has gravity inside whatever its modules are (OpenShoresMain@063e763
    /// src/lib/atom/entities/vehicles/dasc.cpp:5620-5625). True for all but Space, and by a moon without air too.
    pub in_atmosphere: bool,
    /// The globe's pull at the ship, ft/s²; 0 out of its shell. A person outside has their own (`Around::pull`).
    pub gravity: f64,
    /// At the ship, by its height: 0 to 1, the game's scale: 0.5 is the standard one, breathable from 0.15 to 0.85 (OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworld.cpp:1646-1654; OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:1052-1071).
    pub air_density: f32,
    /// Of the ship's origin over the sea's level, or what counts as that (`Here::altitude`).
    pub altitude: f64,
    /// Of the ship's origin under the surface; 0 when not in water. Past 2 ft the turn rate is half (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:12215).
    pub water_depth_ft: f64,
    /// The ground right under the ship's origin, as a level: how far along the local up from the origin. For a ship that lies level that is its z. None where it is farther than `GROUND_SEEN_FT`, or there is none.
    pub ground_z: Option<f64>,
    /// Whether a sun shines on the ship, for the rooms that let it in (light.rs).
    pub sunlit: bool,
    /// The way to the nearest star in the ship's frame, and how high it stands over the local horizon: the sine, 0 below it.
    pub to_sun: Vec3,
    pub sun_height: f32,
    /// The light of the stars round the place in space (`Choices::starlight`); None where the place isn't known. Low over a globe it isn't asked (light.rs).
    pub starlight: Option<f32>,
    pub flight: Flight,
}

/// What is round a place outside, in the ship's frame. Heights are levels along `up` from the ship's origin: a body's is `dot(at, up)`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Spot {
    pub up: Vec3,
    pub ground: Option<f64>,
    pub sea: Option<f64>,
    pub in_atmosphere: bool,
    /// ft/s²; 0 where nothing pulls at a person.
    pub gravity: f64,
    pub air_density: f32,
}

impl Spot {
    /// A place put at another level, straight up or down. Where up is z the other two numbers stay to the bit, and the level is the z.
    pub fn at_level(&self, p: &Vec3, level: f64) -> Vec3 {
        if self.up == UP { [p[0], p[1], level] } else { add_scaled(p, &self.up, level - dot(p, &self.up)) }
    }
}

impl Outside {
    /// A setting's start: the world as it lies for it, and the ship at rest in it (`rests`). `lowest` is the height of its lowest point as its gear stands.
    /// A ship with nothing to stand on (no hull, no gear) is in the air instead of on the ground, where its rooms have gravity and can be walked at once: the setting has a key only while Preview
    /// runs, so a refusal would leave the user with nothing to choose (`Said::NoGround` tells them).
    pub fn of(setting: Setting, lowest: Option<f64>) -> Outside {
        let setting = if setting == Setting::Ground && lowest.is_none() { Setting::Air } else { setting };
        let world = Worlds::of(setting, lowest.unwrap_or(0.0));
        let lies = Lies::at(world.start);
        let blank = Outside {
            setting,
            world,
            lies,
            up: UP,
            in_atmosphere: false,
            gravity: 0.0,
            air_density: 0.0,
            altitude: 0.0,
            water_depth_ft: 0.0,
            ground_z: None,
            sunlit: true,
            to_sun: UP,
            sun_height: 0.0,
            starlight: None,
            flight: FLIGHT,
        };
        blank.seen_from(lies)
    }

    /// The motion of a ship that was just put here.
    pub fn rests(&self) -> Motion {
        Motion::resting(self.world.start)
    }

    /// The same world from where the ship lies now. The setting stays: `where_it_is`.
    pub fn seen_from(self, lies: Lies) -> Outside {
        let h = self.world.here(&lies.place);
        let own = dot(&lies.place, &h.up);
        let to_sun = self.world.to_sun(&lies.place);
        Outside {
            lies,
            up: lies.way_in(&h.up),
            in_atmosphere: h.in_atmosphere,
            gravity: if h.in_atmosphere { h.gravity } else { 0.0 },
            air_density: h.air_density,
            altitude: h.altitude,
            water_depth_ft: h.sea.map_or(0.0, |s| (s - own).max(0.0)),
            ground_z: h.ground.map(|g| g - own).filter(|g| h.in_atmosphere && *g > -GROUND_SEEN_FT),
            sunlit: self.world.sun_reaches(&lies.place),
            to_sun: lies.way_in(&to_sun),
            sun_height: dot(&h.up, &to_sun).max(0.0) as f32,
            ..self
        }
    }

    /// The setting it has come to, once it has flown. `lowest` as in `of`.
    pub fn where_it_is(self, lowest: f64) -> Outside {
        let setting = if !self.in_atmosphere {
            Setting::Space
        } else if self.water_depth_ft > 0.0 {
            Setting::Water
        } else if self.ground_z.is_some_and(|g| lowest - g < BY_THE_GROUND_FT) {
            Setting::Ground
        } else {
            Setting::Air
        };
        Outside { setting, ..self }
    }

    /// The same with a place's starlight.
    pub fn lit_by_stars(self, starlight: Option<f32>) -> Outside {
        Outside { starlight, ..self }
    }

    /// How much of a globe's daylight is round the ship: all of it up to 500 m, and from there evenly less, to nothing at the top of its shell, where space's own light has come in its place. In the game it changes at the top in one
    /// step, which in a sunlit room would be a flash; the even way is ours. It goes by the shell and not by the air, as there: the moon has daylight too.
    pub fn day_share(&self) -> f64 {
        const WHOLE_UNTIL: f64 = 1.0 / 3.0;
        if self.in_atmosphere { ((1.0 - self.altitude / AIR_TOP_FT) / (1.0 - WHOLE_UNTIL)).clamp(0.0, 1.0) } else { 0.0 }
    }

    /// What the rooms' light depends on (light.rs), the sun's height and the day's share to a hundredth, the depth to a foot: so a ship that flies has its light worked out now and then, and not for every picture. The way to the
    /// sun isn't in it, which goes round with every turn of the ship and changes no room's light; the page has it of the world and of how the ship lies, for each picture.
    pub fn light_key(&self) -> LightFrom {
        let hundredths = |x: f64| (x * 100.0).round() as i16;
        LightFrom {
            setting: self.setting,
            sunlit: self.sunlit,
            star: self.world.star_of(&self.lies.place),
            sun_height: hundredths(self.sun_height.into()),
            day: hundredths(self.day_share()),
            air: self.air_density > 0.0,
            deep_ft: self.water_depth_ft.round() as i64,
            ground: self.ground_z.is_some(),
            starlight: self.starlight.filter(|_| self.day_share() < 1.0),
        }
    }

    /// What is round a place of the ship's frame, for a person there.
    pub fn at(&self, p: &Vec3) -> Spot {
        let h = self.world.here_on_foot(&self.lies.place_out(p));
        let own = dot(&self.lies.place, &h.up);
        let up = self.lies.way_in(&h.up);
        let level = dot(p, &up);
        Spot {
            up,
            ground: h.ground.map(|g| g - own).filter(|g| h.in_atmosphere && level - g < GROUND_SEEN_FT),
            sea: h.sea.map(|s| s - own).filter(|_| h.in_atmosphere),
            in_atmosphere: h.in_atmosphere,
            gravity: if h.in_atmosphere { h.gravity } else { 0.0 },
            air_density: h.air_density,
        }
    }

    /// Which way the ground faces under a place, in the ship's frame. Up where it is too far below to be there for a person.
    pub fn normal_at(&self, p: &Vec3) -> Vec3 {
        let s = self.at(p);
        if s.ground.is_none() {
            return s.up;
        }
        self.lies.way_in(&self.world.normal(&self.lies.place_out(p)))
    }

    /// Whether one who leaves the ship goes on outside: from a ship on the ground or in the water, anywhere low over either, and in space with a suit. Nothing carries a person through the air.
    pub fn holds(&self, b: &Body) -> bool {
        if matches!(self.setting, Setting::Ground | Setting::Water) {
            return true;
        }
        let at = place(&b.at);
        let s = self.at(&at);
        if !s.in_atmosphere {
            return b.of.worn.suit;
        }
        let level = dot(&at, &s.up);
        s.sea.is_some_and(|x| level - x < HOLDS_FT) || s.ground.is_some_and(|x| level - x < HOLDS_FT)
    }
}

/// `Outside::light_key`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct LightFrom {
    setting: Setting,
    sunlit: bool,
    star: usize,
    sun_height: i16,
    day: i16,
    air: bool,
    deep_ft: i64,
    ground: bool,
    starlight: Option<f32>,
}

/// The sea round a body that is in no room (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:4038-4090). Its waves are left out.
pub fn into_the_sea(s: &Spot, b: &Body, a: &mut Around) {
    let Some(surface) = s.sea else { return };
    let middle = dot(&place(&b.at), &s.up);
    // The heights are taken in the body's own frame, however it lies.
    let eye_over_middle = eye(b)[2];
    let eye_at = middle + eye_over_middle;
    let deep = surface - eye_at;
    a.sea_depth = if deep <= UNDER_FT || fuzzy_zero(deep - UNDER_FT) { 0.0 } else { deep };
    a.over_sea = middle - surface;
    a.in_water = surface >= middle - b.middle_over_feet() as f64;
    if a.in_water {
        a.water_depth = surface - s.ground.unwrap_or(surface - GROUND_SEEN_FT);
        a.deep_enough = a.water_depth >= f64::from(b.of.poses[Pose::Stand as usize].middle_over_feet);
    }
    // An eye less than 2 ft over the middle: the middle counts as 2 ft under the eye.
    let counted = if eye_over_middle < 2.0 { eye_at - 2.0 } else { middle };
    a.submerged = a.in_water && surface - counted > UNDER_FT;
    a.mouth_under = a.in_water && surface - (middle + b.measures().head[2]) > MOUTH_UNDER_FT;
}

/// What is round a body that has left the ship: the ground or the sea, the planet's pull, its air (DaAtom::CreateEnvironmentQuery's part for a world,
/// OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:3915-4325). Off the ground, what is just below the feet counts too, and the ship is all there is: so one stands on its hull and on a ramp's outside.
/// There is no ladder in reach, as that is asked of one's own ship alone (:3727).
///
/// People stand on the ground itself, without the inch they stand over a deck. Left out: plants, buildings, roads, and that the middle of one
/// lying on a slope isn't under their head.
///
/// In space there is a way up and nothing that pulls (:3893-3900): away from the globe or the star. The floor's normal stays the body's z,
/// so nothing turns the body upright; in the designer's Empty Space it is the way up, and the body is turned.
pub fn around_outside(ask: &dyn Asks, ship: &Ship, o: &Outside, b: &Body) -> Result<Around, SohError> {
    let at = place(&b.at);
    let s = o.at(&at);
    let mut a = Around { up: into(&b.at, &s.up), pull: s.gravity, ..Around::default() };
    if !s.in_atmosphere {
        if o.flight == Flight::Designer {
            a.steady = true;
            a.floor_normal = a.up;
            a.air_density = DESIGNER_AIR;
        }
        return Ok(a);
    }
    a.gravity = true;
    a.in_atmosphere = true;
    a.air_density = s.air_density;
    let middle = b.middle_over_feet() as f64;
    a.fall = dot(&at, &s.up) - middle - s.ground.unwrap_or(-NO_BOTTOM_FT);
    a.on_ground = a.fall < ON_GROUND_FT;
    if !a.on_ground {
        // :4204-4231, along the body and not along gravity.
        let below = place_out_of(&b.at, &[0.0, 0.0, -(middle + ON_GROUND_FT)]);
        if let Some(hit) = ask.sight(&ship.states, &at, &below)? {
            a.fall = -place_into(&b.at, &hit.at)[2] - middle;
            a.on_ground = a.fall < ON_GROUND_FT;
            a.on_metal = a.on_ground;
        }
    }
    // The ground's own on it, and on the ship's outside as well, where the game first takes the way up and at the end puts the ground's in its place again (:4256, :4305-4323). In the air the way up.
    a.floor_normal = if a.on_ground { into(&b.at, &o.normal_at(&at)) } else { a.up };
    into_the_sea(&s, b, &mut a);
    Ok(a)
}

/// Keeps feet on the ground while a body outside moves (DaWorldGlobe::FilterDestinationLoc, OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldglobe.cpp:8449-8558). Both ends are measured along the way up at the
/// second, where the game takes each one's distance from the middle: in a step that differs by a millionth of a foot. `around` must be fresh.
///
/// It brings feet *down* to the ground as well, from a ramp too, when the body counts as on the ground and isn't rising: the move then meets the ramp and is blocked,
/// and the one after it, which counts as blocked, is let be. That is the game's, not a slip here.
pub fn onto_ground(o: &Outside, b: &Body, from: &Vec3, to: &Vec3) -> Vec3 {
    let s = o.at(to);
    let Some(ground) = s.ground else { return *to };
    let (was, will) = (dot(from, &s.up), dot(to, &s.up));
    let mut level = None;
    let falls = will <= was;
    if falls && was - will > b.around.fall {
        level = Some(was - b.around.fall);
    }
    let middle = b.middle_over_feet() as f64;
    // By where the move was to go, not by where the line above has put it.
    let up = ground - (will - middle);
    if up.abs() > FUZZ {
        let sinks = || dot(&out_of(&b.at, &b.velocity), &s.up) < 0.0;
        if up > 0.0 || (b.on_ground() && !b.around.in_water && !b.blocked && (same_point(&b.velocity, &[0.0; 3]) || (falls && sinks()))) {
            level = Some(ground + middle);
        }
    }
    level.map_or(*to, |x| s.at_level(to, x))
}

/// A move of a body outside the ship, `by` in the ship's frame (DaWorldGlobe::MoveSubatom, OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldglobe.cpp:8283-8444; DaAtom::CheckCollisionRelativeToAtom,
/// OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:2624-2715): joins the ship when the move takes it from outside its hull's shape into it with nothing in the way (DaSc::CheckPeerJoin, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:1930-2008;
/// geometry/ground.rs `joins_onto_air` has the same rule for the ramp check), else is blocked by the ship or free.
///
/// In space the star does the same (DaAtom::MoveSubatom), and in the water the same world does.
///
/// The game asks the ship for the way only when the box round the body touches the box round the ship. Here it is asked always, so an automatic door in the outer
/// hull may open from up to 2 m away where the game waits until one is beside the hull. The answer to the move is the same.
pub fn move_outside(w: &mut World<'_>, b: &mut Body, by: &Vec3) -> Result<Moved, SohError> {
    refresh(w.ask, w.ship, w.outside, b)?;
    let from = place(&b.at);
    let to = onto_ground(w.outside, b, &from, &add(&from, by));
    let blocked = way_blocked(w, b, &from, &to)?;
    if let Some(hit) = blocked {
        b.blocked = true;
        let hard = bounced(w.ship, b, &hit);
        return Ok(Moved::Blocked { by: hit, hard });
    }
    b.blocked = false;
    if w.ask.in_hull(&w.ship.states, &to)? && !w.ask.in_hull(&w.ship.states, &from)? {
        joined(w, b, &to);
        return Ok(Moved::Joined);
    }
    let floor = w.outside.normal_at(&to);
    carry(w, b, &from, &to, &floor);
    Ok(Moved::Free)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_start_has_the_whole_day_or_none_of_it_and_a_turn_asks_for_no_new_light() {
        let share = |s: Setting| Outside::of(s, Some(-7.0)).day_share();
        assert_eq!([Setting::Ground, Setting::Air, Setting::Water, Setting::Space].map(share), [1.0, 1.0, 1.0, 0.0]);
        let o = Outside::of(Setting::Air, None);
        let turned = Lies { attitude: crate::model::mat4::rotation(&[0.2, 0.3, 1.0], 70.0).unwrap(), ..o.lies };
        assert_eq!(o.seen_from(turned).light_key(), o.light_key());
        let high = Lies::at([0.0, 0.0, 4_000.0]);
        assert_ne!(o.seen_from(high).light_key(), o.light_key());
    }
}
