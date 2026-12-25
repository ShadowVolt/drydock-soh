// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! What the helm's needles and its head-up display read: DaAtom::FlightInstruments (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:6940-7183) and the few the ship adds. Job 3.6; the panel and the display both show this one
//! record and work nothing out.

use super::asks::arc_tangent;
use super::frames::Lies;
use super::outside::Outside;
use super::ship::Ship;
use super::works::Drive;
use super::world::{longitude_latitude, Sway, World};
use crate::js::jsmath::asin;
use crate::vec3::{cross, dot, length, sub, unit_div_or_x, Vec3};
use std::f64::consts::{PI, TAU};

/// What the needles go by (m_Mode, in the order the button goes through them). By itself it is the globe whose sway the ship is in, else the star, else the system (`World::rules`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Reference {
    #[default]
    Auto,
    Planet,
    Star,
    System,
    /// The galaxy's plane, which in Preview is the system's.
    Sector,
}

/// Every item of the head-up display and the panel's needles: ft/s, feet, radians. The display shows m/s and m, rounded up, and whole degrees.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Instruments {
    /// What was really gone by; never `Auto`.
    pub by: Reference,
    /// The length of the speed (left of the display).
    pub speed: f64,
    /// Forward, right and up, **all in the ship's frame,** as `Motion::speed` has them. Right stands under the speed and up under the height; each is gone at 0.
    pub speeds: [f64; 3],
    /// Over the sea's level (`Here::altitude`), over the star's surface, or over the plane z = 0 of the system: the world's frame moved to the star.
    pub altitude: f64,
    /// The ladder. The game's pitch is minus the arcsine: negative with the nose up. Roll is negative with the right wing down.
    pub pitch: f64,
    pub roll: f64,
    /// 0 to 2 pi from north (CompassVectors, OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldglobe.cpp:14655-14692), the globe's own poles being z (`Globe::own`).
    pub heading: f64,
    /// Longitude and latitude (`world::longitude_latitude` of the way from the globe's middle, in its own frame); None by the system.
    pub place: Option<[f64; 2]>,
    /// Speed by safe speed; at 1.2 its needle is at its end. None out of a globe's shell, and then the needle isn't there (OpenShoresMain@063e763 src/lib/atom/parts/dpstationhelm.cpp:1278-1281).
    pub stress: Option<f32>,
    /// -10 to 10: the throttle as it is set, not W's thrust.
    pub throttle: i8,
    /// The dot: the drive is on Hold.
    pub holding: bool,
    /// The capacitor isn't empty: without that there is no display.
    pub powered: bool,
}

/// None where the reference has nothing to give (Planet in no globe's sway, Star between the stars): the needles then jump about by dice, as in the game (OpenShoresMain@063e763 src/lib/atom/parts/dpstationhelm.cpp:532-541);
/// what doesn't hang on it is in `plain`.
///
/// `middle`: of the box round the ship, in its own frame, whose height is the one that shows (DesignCenterOffset, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:4802-4809).
///
/// Left out: the red circle of an enemy's reach, as nobody fires back, which is hidden in the game too then. The time to a waypoint is `arrives_in`.
pub fn instruments(ship: &Ship, outside: &Outside, middle: &Vec3, by: Reference) -> Option<Instruments> {
    let lies = ship.works.motion.lies();
    let stands = Stands::to(&outside.world, &lies.place_out(middle), by)?;
    Some(stands.read(&lies, plain(ship, outside)))
}

/// Seconds to the next waypoint at this speed, for the top of the head-up display (DaVessel::ETE, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.h:1153-1159); 0 for none, and then nothing shows. It is the lower
/// display's Dest and ETE too (`orders::arrives`).
pub fn arrives_in(ship: &Ship, outside: &Outside) -> u32 {
    super::orders::arrives(ship, outside).map_or(0, |a| a.seconds)
}

/// What needs no reference: the speeds and what the ship itself knows. The rest is 0.
pub fn plain(ship: &Ship, outside: &Outside) -> Instruments {
    let w = &ship.works;
    let [right, forward, up] = w.motion.speed;
    Instruments {
        speed: length(&w.motion.speed),
        speeds: [forward, right, up],
        stress: outside.in_atmosphere.then_some(w.motion.strain.stress),
        throttle: w.controls.throttle,
        holding: w.drive == Drive::Hold,
        powered: ship.power.on(),
        ..Instruments::default()
    }
}

/// What a place is, seen from a reference. The ways are in the world's frame.
struct Stands {
    by: Reference,
    altitude: f64,
    place: Option<[f64; 2]>,
    north: Vec3,
    east: Vec3,
    up: Vec3,
}

impl Stands {
    /// Which it is (daatom.cpp:6956-7019): a planet is in its star's sway as well, and every place counts to a system.
    fn to(world: &World, at: &Vec3, by: Reference) -> Option<Stands> {
        let here = world.here(at);
        let by = match (by, here.of) {
            (Reference::Auto, Sway::Globe(_)) => Reference::Planet,
            (Reference::Auto, Sway::Star(_)) => Reference::Star,
            (Reference::Auto, Sway::Between(_)) => Reference::System,
            _ => by,
        };
        let star = &world.stars[world.star_of(at)];
        Some(match (by, here.of) {
            (Reference::Planet, Sway::Globe(k)) => {
                let globe = &world.globes[k];
                let own = globe.in_own(&unit_div_or_x(&sub(at, &globe.middle)));
                // The pole in the world's frame is the last row of the turn into its own.
                let (north, east) = compass(&[globe.own[8], globe.own[9], globe.own[10]], &here.up);
                Stands { by, altitude: here.altitude, place: Some(longitude_latitude(&own)), north, east, up: here.up }
            }
            (Reference::Star, Sway::Globe(_) | Sway::Star(_)) => {
                let from = sub(at, &star.middle);
                let up = unit_div_or_x(&from);
                let (north, east) = compass(&[0.0, 0.0, 1.0], &up);
                Stands { by, altitude: length(&from) - star.radius, place: Some(longitude_latitude(&up)), north, east, up }
            }
            // The star is the middle of its system, and its plane is the world's own.
            (Reference::System | Reference::Sector, _) => {
                Stands { by, altitude: at[2] - star.middle[2], place: None, north: [0.0, 1.0, 0.0], east: [1.0, 0.0, 0.0], up: [0.0, 0.0, 1.0] }
            }
            _ => return None,
        })
    }

    /// The angles of a ship that lies so (daatom.cpp:7054-7069, :7158-7181).
    fn read(&self, lies: &Lies, plain: Instruments) -> Instruments {
        let bow = lies.way_out(&[0.0, 1.0, 0.0]);
        let rise = dot(&bow, &self.up);
        let turned = PI / 2.0 - arc_tangent(dot(&bow, &self.east), dot(&bow, &self.north));
        let up = lies.way_in(&self.up);
        let roll = PI / 2.0 - arc_tangent(up[0], up[2]);
        Instruments {
            by: self.by,
            altitude: self.altitude,
            // Straight up and straight down have the other sign than all beside them, there as here.
            pitch: if rise >= 1.0 {
                PI / 2.0
            } else if rise <= -1.0 {
                -PI / 2.0
            } else {
                -asin(rise)
            },
            roll: if roll > PI { roll - TAU } else { roll },
            heading: if turned < 0.0 { turned + TAU } else { turned },
            place: self.place,
            ..plain
        }
    }
}

/// North and east along the ground (CompassVectors, OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldglobe.cpp:14655-14692 and dastar.cpp:5229-5259): both of its ways to them come to the pole's own, laid down on the
/// ground.
fn compass(pole: &Vec3, up: &Vec3) -> (Vec3, Vec3) {
    let east = unit_div_or_x(&cross(pole, up));
    (unit_div_or_x(&cross(up, &east)), east)
}

#[cfg(test)]
mod tests {
    use super::super::frames::Lies;
    use super::super::outside::Setting;
    use super::super::world::{HOME, PARSEC_FT};
    use super::*;
    use crate::model::mat4::{identity, rotation, Mat4};
    use crate::vec3::{add_scaled, unit_div};

    fn seen(world: &World, place: Vec3, attitude: Mat4, by: Reference) -> Option<Instruments> {
        Some(Stands::to(world, &place, by)?.read(&Lies { attitude, place }, Instruments::default()))
    }
    fn degrees(i: Option<Instruments>) -> [f64; 3] {
        i.map(|i| [i.pitch, i.roll, i.heading].map(|a| (a.to_degrees() * 1e6).round() / 1e6 + 0.0)).unwrap()
    }

    #[test]
    fn the_needles_at_0_90_and_minus_45_degrees() {
        let w = World::of(Setting::Ground, 0.0);
        let at = |axis: Vec3, by: f64| degrees(seen(&w, [0.0, 0.0, 10.0], rotation(&axis, by).unwrap(), Reference::Auto));
        let (x, y, z) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
        assert_eq!(at(x, 0.0), [0.0, 0.0, 0.0]);
        // The nose up 45 degrees and down 45: the game's pitch is negative for up.
        assert_eq!([at(x, 45.0)[0], at(x, -45.0)[0]], [-45.0, 45.0]);
        // A turn to the right is clockwise, so it is less than none about z.
        assert_eq!([at(z, -90.0), at(z, 45.0)], [[0.0, 0.0, 90.0], [0.0, 0.0, 315.0]]);
        // About y the right wing goes down.
        assert_eq!([at(y, 90.0), at(y, -45.0)], [[0.0, -90.0, 0.0], [0.0, 45.0, 0.0]]);
    }

    #[test]
    fn who_is_gone_by() {
        let w = World::of(Setting::Space, 0.0);
        let by = |at: Vec3, by| seen(&w, at, identity(), by).map(|i| i.by);
        let (sun, other) = (w.stars[0].middle, w.stars[1].middle);
        let by_planet = w.start;
        let by_star = add_scaled(&w.globes[HOME].middle, &[0.0, 0.0, 1.0], 2.0 * w.globes[HOME].rules);
        let between = add_scaled(&sun, &unit_div(&sub(&other, &sun)), PARSEC_FT * 0.4);
        use Reference::*;
        assert_eq!([by_planet, by_star, between].map(|p| by(p, Auto)), [Some(Planet), Some(Star), Some(System)]);
        assert_eq!([by_planet, by_star, between].map(|p| by(p, Planet)), [Some(Planet), None, None]);
        assert_eq!([by_planet, by_star, between].map(|p| by(p, Star)), [Some(Star), Some(Star), None]);
        assert_eq!([by_planet, by_star, between].map(|p| by(p, Sector)), [Some(Sector); 3]);
        assert_eq!(seen(&w, between, identity(), Auto).unwrap().place, None);
    }
}
