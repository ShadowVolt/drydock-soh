// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Navigation: a chart of the system the ship is in, seen from above, with the world's own star, planet and moon on it (OpenShoresMain@063e763 src/lib/atom/parts/dpstationnav.cpp, painting :347-1145, controls :2060-2605). The view
//! of the sector is black, as in the game's arena (:1159-1161), and so are its buttons without effect but for how they look. Courses and waypoints are left out, on the panel and before the eye: their buttons are drawn as in the
//! game while a ship has none, and do nothing.
//!
//! **The chart's plane** is z = 0 of the world's frame, as the needles have it for the system (preview/instruments.rs): x to the right, y up. In the game orbits lie in that plane; Preview's planets stand over or under it, so
//! an orbit's ring is drawn as far out as its planet is seen from above.

use super::hits::{area, Area, Hit};
use super::marks::Mark;
use super::{scope, Desk, Panel};
use crate::format::errors::SohError;
use crate::preview::given::Ms;
use crate::preview::world::{World, HOME, MOON};
use crate::render::pane::{cut, solid, Across, At, Down, Lies, Pane, Rect, Rgb8, Screen, Type};
use crate::vec3::{sub, Vec3};

/// Its controls, by the game's names (CI_...).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Press {
    RingsToggle,
    WormholeToggle,
    NeighborsToggle,
    NamesToggle,
    WaypointsToggle,
    ZoomSolarSystem0,
    ZoomSolarSystem1,
    ZoomSolarSystem2,
    ZoomSolarSystem3,
    ZoomSolarSystem4,
    ZoomSolarSystem5,
    ZoomSector0,
    ZoomSector1,
    ZoomSector2,
    ZoomSector3,
    ZoomSector4,
    ZoomSector5,
    TopViewCenter,
    PanDown,
    PanLeft,
    PanLeftDown,
    PanLeftUp,
    PanRight,
    PanRightDown,
    PanRightUp,
    PanUp,
    FrontView,
    BackView,
    LeftView,
    RightView,
    AddRouteToSelected,
    AddWaypointAtSelected,
    AddWaypoint,
    InsertWaypoint,
    DeleteWaypointAtSelected,
    DeleteAllWaypoints,
    DisplayScreen,
    PanToSelection,
    PanToShip,
    ZoomIn,
    ZoomOut,
}

/// OpenShoresMain@063e763 src/lib/atom/parts/dpstationnav.cpp:3135-3175.
const AREAS: &[Area<Press>] = &[
    area(Press::RingsToggle, [236, 91, 16, 16]),
    area(Press::WormholeToggle, [236, 73, 16, 16]),
    area(Press::NeighborsToggle, [236, 55, 16, 16]),
    area(Press::NamesToggle, [224, 55, 9, 9]),
    area(Press::WaypointsToggle, [236, 37, 16, 16]),
    area(Press::ZoomSolarSystem0, [225, 104, 9, 3]),
    area(Press::ZoomSolarSystem1, [225, 101, 9, 3]),
    area(Press::ZoomSolarSystem2, [225, 98, 9, 3]),
    area(Press::ZoomSolarSystem3, [225, 95, 9, 3]),
    area(Press::ZoomSolarSystem4, [225, 92, 9, 3]),
    area(Press::ZoomSolarSystem5, [225, 89, 9, 3]),
    area(Press::ZoomSector0, [225, 83, 9, 3]),
    area(Press::ZoomSector1, [225, 80, 9, 3]),
    area(Press::ZoomSector2, [225, 77, 9, 3]),
    area(Press::ZoomSector3, [225, 74, 9, 3]),
    area(Press::ZoomSector4, [225, 71, 9, 3]),
    area(Press::ZoomSector5, [225, 68, 9, 3]),
    area(Press::TopViewCenter, [231, 115, 3, 3]),
    area(Press::PanDown, [231, 109, 3, 3]).repeats(),
    area(Press::PanLeft, [225, 115, 3, 3]).repeats(),
    area(Press::PanLeftDown, [227, 111, 3, 3]).repeats(),
    area(Press::PanLeftUp, [227, 119, 3, 3]).repeats(),
    area(Press::PanRight, [237, 115, 3, 3]).repeats(),
    area(Press::PanRightDown, [235, 111, 3, 3]).repeats(),
    area(Press::PanRightUp, [235, 119, 3, 3]).repeats(),
    area(Press::PanUp, [231, 121, 3, 3]).repeats(),
    area(Press::FrontView, [231, 112, 3, 3]),
    area(Press::BackView, [231, 118, 3, 3]),
    area(Press::LeftView, [228, 115, 3, 3]),
    area(Press::RightView, [234, 115, 3, 3]),
    area(Press::AddRouteToSelected, [224, 23, 9, 9]),
    area(Press::AddWaypointAtSelected, [224, 13, 9, 9]),
    area(Press::AddWaypoint, [234, 13, 9, 9]),
    area(Press::InsertWaypoint, [244, 13, 9, 9]),
    area(Press::DeleteWaypointAtSelected, [234, 3, 9, 9]),
    area(Press::DeleteAllWaypoints, [244, 3, 9, 9]),
    area(Press::DisplayScreen, [4, 4, 218, 120]).wants_place(),
    area(Press::PanToSelection, [241, 112, 9, 9]),
    area(Press::PanToShip, [243, 121, 5, 4]),
];

/// What is chosen on the chart, by its place in the world's lists.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Chosen {
    Star(usize),
    /// A planet or a moon.
    Globe(usize),
}

/// The panel of one station.
#[derive(Clone, PartialEq, Debug)]
pub struct Navigation {
    /// m_idSystem: the system on the chart, by its star.
    pub system: usize,
    pub rings: bool,
    /// It changes its button alone: the game draws no moon's ring.
    pub moon_rings: bool,
    pub wormholes: bool,
    pub neighbors: bool,
    /// 0 none, 1 systems, 2 all.
    pub names: u8,
    pub follows_ship: bool,
    /// ZOOMSETTING, 0 to 11: from `SECTOR` on the sector.
    pub zoom: u8,
    /// What the middle shows, in feet from the star.
    pub pan: [f64; 2],
    pub chosen: Option<Chosen>,
    /// The second at which it last looked where the ship is.
    looked: Option<Ms>,
    /// What the chart was last painted of.
    painted: Option<Plot>,
}

const SECTOR: u8 = 6;
const LEVELS: u8 = 12;
/// FeetPerOrbit (OpenShoresMain@063e763 src/lib/util/audef.h:1354-1357).
const ORBIT_FT: f64 = scope::FEET_PER_ORBIT;
/// The chart's size, and how near a click has to be to choose something.
const CHART_PX: [i32; 2] = [218, 120];
const NEAR_PX: f64 = 5.0;

/// A place on the chart from the star, in pixels.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Spot {
    what: Chosen,
    at: At,
    /// How far out its orbit is, for a planet.
    ring: Option<i32>,
}

/// All that a painting of the chart hangs on.
#[derive(Clone, PartialEq, Debug)]
struct Plot {
    system: usize,
    zoom: u8,
    rings: bool,
    chosen: Option<Chosen>,
    middle: At,
    /// The ship, when it is in this system, and whether it is over the plane.
    ship: Option<(At, bool)>,
}

/// iPixelsPerOrbit at a zoom of the system: 2 to 64.
fn px_per_orbit(zoom: u8) -> f64 {
    const MOST_ORBITS: i32 = 16 + 15 / 2;
    f64::from(CHART_PX[1] / 2 / MOST_ORBITS * (1 << (SECTOR - 1 - zoom.min(SECTOR - 1))))
}

/// Everything here is cut to whole pixels toward zero, as there.
fn placed(middle: At, from_star: &Vec3, zoom: u8) -> At {
    let px = |feet: f64| feet / ORBIT_FT * px_per_orbit(zoom);
    [cut(f64::from(middle[0]) + px(from_star[0])), cut(f64::from(middle[1]) - px(from_star[1]))]
}

impl Navigation {
    /// Where the star is on the chart.
    fn middle(&self) -> At {
        let px = self.pan.map(|p| cut(p / ORBIT_FT * px_per_orbit(self.zoom)));
        [CHART_PX[0] / 2 - px[0], CHART_PX[1] / 2 + px[1]]
    }

    /// The star, its planets and their moons, in the order they are drawn and asked: each moon after its planet.
    fn spots(&self, world: &World) -> Vec<Spot> {
        let (middle, star) = (self.middle(), &world.stars[self.system].middle);
        let mut out = vec![Spot { what: Chosen::Star(self.system), at: middle, ring: None }];
        let globes = || world.globes.iter().enumerate().filter(|(_, g)| g.star == self.system);
        for (k, planet) in globes().filter(|(_, g)| g.round.is_none()) {
            let from = sub(&planet.middle, star);
            let ring = cut(from[0].hypot(from[1]) / ORBIT_FT * px_per_orbit(self.zoom));
            out.push(Spot { what: Chosen::Globe(k), at: placed(middle, &from, self.zoom), ring: Some(ring) });
            for (m, moon) in globes().filter(|(_, g)| g.round == Some(k)) {
                out.push(Spot { what: Chosen::Globe(m), at: placed(middle, &sub(&moon.middle, star), self.zoom), ring: None });
            }
        }
        out
    }

    fn plot(&self, d: &Desk<'_>) -> Plot {
        let (world, place) = (&d.outside.world, &d.ship.works.motion.place);
        let ship = (world.star_of(place) == self.system).then(|| {
            let from = sub(place, &world.stars[self.system].middle);
            (placed(self.middle(), &from, self.zoom), from[2] >= 0.0)
        });
        Plot { system: self.system, zoom: self.zoom, rings: self.rings, chosen: self.chosen, middle: self.middle(), ship }
    }

    /// The ship's system on the chart, with the ship in its middle.
    fn look(&mut self, d: &Desk<'_>) {
        let (world, place) = (&d.outside.world, &d.ship.works.motion.place);
        self.system = world.star_of(place);
        let from = sub(place, &world.stars[self.system].middle);
        self.pan = [from[0], from[1]];
    }

    /// PanToSelection (:3203-3235).
    fn pan_to_chosen(&mut self, world: &World) {
        let at = match self.chosen {
            None => return,
            _ if self.sector() => return,
            Some(Chosen::Star(k)) => (k == self.system).then(|| world.stars[k].middle),
            Some(Chosen::Globe(k)) => (world.globes[k].star == self.system).then(|| world.globes[k].middle),
        };
        if let Some(at) = at {
            let from = sub(&at, &world.stars[self.system].middle);
            self.pan = [from[0], from[1]];
        }
        self.follows_ship = false;
    }

    /// SelectNearest (:2722-2805): what is nearest to a click, within 5 pixels of it; the same once more goes to the middle.
    fn choose(&mut self, at: At, world: &World) {
        let far = |s: &Spot| f64::from(s.at[0] - at[0]).hypot(f64::from(s.at[1] - at[1]));
        let spots = if self.sector() { vec![] } else { self.spots(world) };
        // Of two as near the first counts.
        let chosen = spots.iter().min_by(|a, b| far(a).total_cmp(&far(b))).filter(|s| far(s) <= NEAR_PX).map(|s| s.what);
        if chosen.is_some() && chosen == self.chosen {
            self.pan_to_chosen(world);
        }
        self.chosen = chosen;
    }

    fn sector(&self) -> bool {
        self.zoom >= SECTOR
    }

    /// A quarter of an orbit at the nearest zoom, 8 at the farthest. The game takes what it goes by off the pan, so the chart's things go the way of the arrow and not the view.
    fn pan_by(&mut self, way: [f64; 2]) {
        if !self.sector() {
            let far = ORBIT_FT * f64::from(1_u32 << self.zoom) / 4.0;
            self.pan = [self.pan[0] - way[0] * far, self.pan[1] - way[1] * far];
            self.follows_ship = false;
        }
    }

    /// DrawSolarSystemDisplay (:590-1145).
    fn chart(&self, world: &World, plot: &Plot) -> Pane {
        const HABITABLE: Rgb8 = [0, 96, 0];
        let mut p = Pane::new(CHART_PX[0], CHART_PX[1], [0; 3]);
        if self.sector() {
            return p;
        }
        let star = &world.stars[self.system];
        let round = |at: At, r: i32| Rect::new(at[0].saturating_sub(r), at[1].saturating_sub(r), r * 2 + 1, r * 2 + 1);
        let px = |feet: f64| cut(feet / ORBIT_FT * px_per_orbit(self.zoom)).max(1);
        let spots = self.spots(world);
        // The star, then every ring, then the planets with their moons.
        p.ellipse(round(plot.middle, px(star.radius)), Some(solid(star.color)), solid(star.color));
        for r in spots.iter().filter_map(|s| s.ring).filter(|_| self.rings) {
            p.ellipse(round(plot.middle, r), None, solid(HABITABLE));
        }
        for s in &spots {
            let Chosen::Globe(k) = s.what else { continue };
            let color = solid(color_of(k));
            match s.ring {
                Some(_) => p.ellipse(round(s.at, px(world.globes[k].radius)), Some(color), color),
                None => p.dot(s.at, color),
            }
        }
        if let Some(([x, y], over)) = plot.ship {
            // A small arrow, up over the plane and down under it.
            for at in [[x, y], [x + 1, y], [x, if over { y - 1 } else { y + 1 }], [x - 1, y]] {
                p.dot(at, [0, 255, 0, 255]);
            }
        }
        let chosen = spots.iter().find(|s| Some(s.what) == self.chosen);
        if let Some(Spot { at: [x, y], .. }) = chosen {
            for side in [1, -1] {
                let corner = |out: i32, down: i32| [x + side * out, y + down];
                for (a, b) in [(corner(2, -3), corner(4, -3)), (corner(4, -3), corner(4, 3)), (corner(4, 3), corner(2, 3))] {
                    p.line(a, b, 1, [0, 255, 255, 255]);
                }
            }
        }

        let all = Rect::new(2, 0, CHART_PX[0] - 2, CHART_PX[1]);
        p.text(all, Lies::TOP_LEFT, star.name, Type::points(8.0), [0, 200, 100]);
        const KEY: Type = Type::points(7.0);
        if self.rings {
            // The key of the rings' colors has one line: both suns' planets are in the habitable orbit.
            p.fill(Rect::new(1, 105, 4, 1), solid(HABITABLE));
            p.text(Rect::new(5, 0, CHART_PX[0] - 5, 112), Lies { across: Across::Left, down: Down::Bottom, wrap: false, out: true }, "Habitable", KEY, HABITABLE);
        }
        if let Some(s) = chosen {
            let name = match s.what {
                Chosen::Star(k) => world.stars[k].name,
                Chosen::Globe(k) => world.globes[k].name,
            };
            p.text(all, Lies::BOTTOM_RIGHT, name, KEY, [0, 200, 200]);
        }
        p
    }
}

/// AtmosphereColor (OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworld.cpp:1007-1086): standard air is 225 with up to 30 more or less by the planet's own dice, for which these are ours; a globe without air is brown.
fn color_of(globe: usize) -> Rgb8 {
    match globe {
        HOME => [204, 226, 250],
        MOON => [160, 80, 0],
        _ => [244, 224, 200],
    }
}

impl Panel for Navigation {
    type Press = Press;
    const BASE: &'static str = "txConsoleNav.bmp";

    /// The game begins with the sector, which is black here; this begins with the ship in the middle of its system, and the star in view.
    fn new(d: &Desk<'_>) -> Navigation {
        let system = d.outside.world.star_of(&d.ship.works.motion.place);
        Navigation { system, rings: false, moon_rings: false, wormholes: false, neighbors: false, names: 0, follows_ship: true, zoom: 3, pan: [0.0; 2], chosen: None, looked: None, painted: None }
    }
    fn areas(&self) -> Vec<&'static [Area<Press>]> {
        vec![AREAS]
    }
    fn keys() -> &'static [(&'static str, Press)] {
        // s_NavConsoleDefaults, dpstationnav.cpp:40-104. The names begin with chart, as other panels' keys pan and zoom too.
        &[
            ("chartNeighbors", Press::NeighborsToggle),
            ("chartNames", Press::NamesToggle),
            ("chartRings", Press::RingsToggle),
            ("chartWormholes", Press::WormholeToggle),
            ("chartLeft", Press::PanLeft),
            ("chartRight", Press::PanRight),
            ("chartUp", Press::PanUp),
            ("chartDown", Press::PanDown),
            ("chartCenter", Press::TopViewCenter),
            ("chartToShip", Press::PanToShip),
            ("chartZoomIn", Press::ZoomIn),
            ("chartZoomOut", Press::ZoomOut),
        ]
    }

    fn press(&mut self, d: &mut Desk<'_>, hit: Hit<Press>) -> Result<(), SohError> {
        const ASLANT: f64 = std::f64::consts::FRAC_1_SQRT_2;
        if d.ship.power.is_new {
            return Ok(());
        }
        match hit.does {
            Press::RingsToggle => (self.rings, self.moon_rings) = match (self.rings, self.moon_rings) {
                (true, true) => (false, false),
                (true, false) => (true, true),
                (false, _) => (true, false),
            },
            Press::WormholeToggle => self.wormholes = !self.wormholes,
            Press::NeighborsToggle if self.sector() => self.neighbors = !self.neighbors,
            Press::NamesToggle if self.sector() => self.names = (self.names + 1) % 3,
            Press::ZoomSolarSystem0 => self.zoom = 0,
            Press::ZoomSolarSystem1 => self.zoom = 1,
            Press::ZoomSolarSystem2 => self.zoom = 2,
            Press::ZoomSolarSystem3 => self.zoom = 3,
            Press::ZoomSolarSystem4 => self.zoom = 4,
            Press::ZoomSolarSystem5 => self.zoom = 5,
            Press::ZoomSector0 => self.zoom = SECTOR,
            Press::ZoomSector1 => self.zoom = SECTOR + 1,
            Press::ZoomSector2 => self.zoom = SECTOR + 2,
            Press::ZoomSector3 => self.zoom = SECTOR + 3,
            Press::ZoomSector4 => self.zoom = SECTOR + 4,
            Press::ZoomSector5 => self.zoom = SECTOR + 5,
            Press::ZoomIn => self.zoom = self.zoom.saturating_sub(1),
            Press::ZoomOut => self.zoom = (self.zoom + 1).min(LEVELS - 1),
            Press::TopViewCenter if !self.sector() => (self.pan, self.follows_ship) = ([0.0; 2], false),
            Press::PanToShip if self.sector() => self.system = d.outside.world.star_of(&d.ship.works.motion.place),
            Press::PanToShip => {
                self.look(d);
                self.follows_ship = true;
            }
            Press::PanToSelection => self.pan_to_chosen(&d.outside.world),
            Press::PanRight => self.pan_by([1.0, 0.0]),
            Press::PanLeft => self.pan_by([-1.0, 0.0]),
            Press::PanUp => self.pan_by([0.0, 1.0]),
            Press::PanDown => self.pan_by([0.0, -1.0]),
            Press::PanRightUp => self.pan_by([ASLANT, ASLANT]),
            Press::PanRightDown => self.pan_by([ASLANT, -ASLANT]),
            Press::PanLeftUp => self.pan_by([-ASLANT, ASLANT]),
            Press::PanLeftDown => self.pan_by([-ASLANT, -ASLANT]),
            Press::DisplayScreen => {
                if let Some(at) = hit.place {
                    self.choose(at, &d.outside.world);
                }
            }
            // The sector's, seen from its sides; and courses, of which there are none.
            Press::NeighborsToggle
            | Press::NamesToggle
            | Press::TopViewCenter
            | Press::FrontView
            | Press::BackView
            | Press::LeftView
            | Press::RightView
            | Press::WaypointsToggle
            | Press::AddRouteToSelected
            | Press::AddWaypointAtSelected
            | Press::AddWaypoint
            | Press::InsertWaypoint
            | Press::DeleteWaypointAtSelected
            | Press::DeleteAllWaypoints => {}
        }
        Ok(())
    }

    /// dpstationnav.cpp:347-588, and what Tick does once a second (:3274-3310).
    fn paint(&mut self, d: &Desk<'_>, to: &mut Screen) -> Result<(), SohError> {
        let second = Some(d.now / 1_000);
        if self.looked != second {
            self.looked = second;
            if self.follows_ship {
                self.look(d);
            }
        }
        const BLANK: &str = "ac_Blank16x16.bmp";
        const BLANK_9: &str = "ac_Blank9x9.bmp";
        let (sector, chosen) = (self.sector(), self.chosen.is_some());
        to.put_picture(236, 55, match (sector, self.neighbors) {
            (false, _) => BLANK,
            (_, true) => "ac_NeighborsOn.bmp",
            (_, false) => "ac_NeighborsOff.bmp",
        });
        to.put_picture(224, 55, match (sector, self.names) {
            (false, _) => BLANK_9,
            (_, 1) => "ac_NamesOn.bmp",
            (_, 2) => "ac_NamesFull.bmp",
            _ => "ac_NamesOff.bmp",
        });
        to.put_picture(236, 73, if self.wormholes { "ac_WormholesOn.bmp" } else { "ac_WormholesOff.bmp" });
        to.put_picture(236, 91, match (self.rings, self.moon_rings) {
            (true, true) => "pc_RingsBoth.bmp",
            (true, false) => "pc_RingsOn.bmp",
            _ => "pc_RingsOff.bmp",
        });

        let plot = self.plot(d);
        if self.painted.as_ref() != Some(&plot) {
            to.put(4, 4, &self.chart(&d.outside.world, &plot));
            self.painted = Some(plot);
        }

        const BUG_AT: [i32; LEVELS as usize] = [0, 3, 6, 9, 12, 15, 21, 24, 27, 30, 33, 36];
        let mut zoom = Pane::of_picture("ac_Zoom.bmp");
        zoom.game_picture([0, BUG_AT[usize::from(self.zoom)]], "ac_ZoomBug.png");
        to.put(225, 68, &zoom);

        // Without a course: its own switch, inserting and deleting are blank.
        for (x, y, picture) in [
            (236, 37, BLANK),
            (241, 112, if chosen { "ac_PanToSelect.bmp" } else { BLANK_9 }),
            (224, 23, if chosen { "ac_AddRouteToSelect.bmp" } else { BLANK_9 }),
            (224, 13, if chosen { "ac_AddWaypointAtSelect.bmp" } else { BLANK_9 }),
            (234, 13, if sector { BLANK_9 } else { "ac_AddWaypoint.bmp" }),
            (244, 13, BLANK_9),
            (234, 3, BLANK_9),
            (244, 3, BLANK_9),
        ] {
            to.put_picture(x, y, picture);
        }
        Ok(())
    }

    fn marks(&self, d: &Desk<'_>) -> Vec<Mark> {
        if scope::target_seen(d.ship, d.sees, d.ship.works.sensor_range()) { super::marks::lock(d) } else { vec![] }
    }

    /// Another station may have painted the picture by the time this one is sat at again.
    fn left(&mut self) {
        (self.looked, self.painted) = (None, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview::outside::Setting;
    use crate::preview::world::{HOME_STAR, OTHER_STAR};

    fn chart(system: usize, zoom: u8) -> Navigation {
        Navigation { system, rings: true, moon_rings: false, wormholes: false, neighbors: false, names: 0, follows_ship: false, zoom, pan: [0.0; 2], chosen: None, looked: None, painted: None }
    }

    #[test]
    fn an_orbit_is_2_pixels_at_the_farthest_and_64_at_the_nearest() {
        assert_eq!([0, 3, 5].map(px_per_orbit), [64.0, 8.0, 2.0]);
        // Rounded toward zero, on both sides of it.
        assert_eq!(placed([109, 60], &[-0.9 * ORBIT_FT / 2.0, 0.9 * ORBIT_FT / 2.0, 0.0], 5), [108, 59]);
    }

    #[test]
    fn each_system_has_its_own_globes_and_a_planet_is_on_its_ring() {
        let w = World::of(Setting::Space, 0.0);
        let what = |n: &Navigation| n.spots(&w).iter().map(|s| s.what).collect::<Vec<_>>();
        assert_eq!(what(&chart(HOME_STAR, 3)), [Chosen::Star(0), Chosen::Globe(HOME), Chosen::Globe(MOON)]);
        assert_eq!(what(&chart(OTHER_STAR, 3)).len(), 2);
        // The sun is .48 to the right and .36 ahead of the planet, of 4 orbits: 122.9 and 92.2 pixels, and .6 of them out.
        let home = chart(HOME_STAR, 0).spots(&w)[1];
        assert_eq!((home.at, home.ring), ([109 - 122, 60 + 92], Some(153)));
    }

    #[test]
    fn a_second_click_on_the_same_goes_there() {
        let w = World::of(Setting::Space, 0.0);
        let mut n = Navigation { follows_ship: true, ..chart(HOME_STAR, 3) };
        let at = n.spots(&w)[1].at;
        n.choose([at[0] + 4, at[1]], &w);
        assert!(matches!(n.chosen, Some(Chosen::Globe(_))) && n.follows_ship);
        n.choose([at[0] + 4, at[1]], &w);
        assert!(!n.follows_ship && n.pan != [0.0; 2]);
        n.choose([0, 0], &w);
        assert_eq!(n.chosen, None);
    }
}
