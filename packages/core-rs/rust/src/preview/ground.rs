// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The ground and the sea as the page draws them, from under one's feet to a globe seen from space. Every height is `World::surface`'s, which is what people and the ship stand on.
//!
//! **Tiles.** A cube is laid round each globe, turned with it, and each of its six faces is halved both ways again and again. A tile is one such square, always of `CELLS` x `CELLS` cells: so a tile twice as wide is
//! twice as coarse. The finest have cells of some 8 ft, where the straight faces are within half an inch of the hills; on the flat field they are the plane itself.
//!
//! **No gaps.** All points lie on one grid of 1/512 ft in the world's frame and are counted from a middle that lies on it too, so nothing is lost in the floats and two tiles have the very same points along their common edge,
//! round the cube's corners as well. Beside a tile twice as coarse, every other point of the edge is left out (`cuts`), and `ground_for` never puts tiles together that differ by more. So nothing needs skirts, and the sea,
//! which one sees through, meets as well.
//!
//! **Rims and shores.** Where a crater's rim or a shore crosses a tile, its faces are cut along it (creases.rs), and the tile has a list of faces of its own: `Patch::faces`.
//!
//! **Pictures.** UVs go by the cube's face, so they hang on the ground. A square of the picture is some 6% off its size at most, and leans only near the cube's eight corners. They count as the game's do, which lays its pictures
//! once in 30 and once more, large, in 900 (OpenShoresMain@063e763 src/lib/graphics/resources/shaders/H_TerrainLook.glsl:159). So every face has a whole number of 900s, and nothing of it breaks off at a tile's edge or a face's.

use super::land::Terrain;
use super::land_look::{growth, snow};
use super::world::{Globe, Land, World};
use crate::format::units::FEET_PER_METER;
use crate::js::jsmath::{acos, cos};
use crate::vec3::{add_scaled, cross, distance, dot, length, scale, sub, unit_div, Vec3};
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::{FRAC_PI_2, PI};

mod creases;
pub use creases::Part;
use creases::{Asked, Creases};

/// Along a tile's side.
pub const CELLS: u32 = 32;
const POINTS: u32 = CELLS + 1;
/// The largest pattern laid over the ground, in UV.
const LARGEST_PATTERN: f64 = 900.0;
/// No globe's finest cells are wider.
const FINEST_FT: f64 = 8.5;
/// A tile is halved for an eye nearer than so many of its widths. At 1 a tile's faces are off by a pixel or two of a common screen at most.
const HALVED_WITHIN: f64 = 1.0;
/// The same for one with a crater's rim on it, whose cells are too wide to show the rim whole: there a cell is still some 3 pixels.
const RIM_WITHIN: f64 = 10.0;
/// A rim falls off within so much of its crater's radius (land.rs `Crater::dug`), and so many cells across it leave no teeth.
const RIM_WIDE: f64 = 0.2;
const CELLS_A_RIM: f64 = 3.0;
/// From a tile's middle to its corners, in its widths, or somewhat more.
const TO_CORNER: f64 = 0.71;
/// Points lie on multiples of this. 24 bits of it reach 32,768 ft, more than from the middle of a planet's face to its corner.
const GRID_FT: f64 = 1.0 / 512.0;
/// A globe that looks smaller than this, in radians across, has no ground to draw.
const SMALLEST: f64 = 0.001;

/// A face of the cube: its outward way, and the ways u and v go. North is up on the four round the equator; v runs on from the first onto the two at the poles.
const FACES: [[Vec3; 3]; 6] = [
    [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    [[0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
    [[-1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0]],
    [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
    [[0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]],
    [[0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]],
];

/// The sides of a tile, as the bits of its cut: that of -v, of u, of v, of -u.
const SIDES: [(f64, f64); 4] = [(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)];

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Tile {
    /// A globe's place in `World::globes`.
    pub of: u8,
    /// How often its face was halved to come to it.
    pub level: u8,
    pub face: u8,
    pub x: u16,
    pub y: u16,
}

impl Tile {
    /// As one number, for the page. The globe is `key >> 28`.
    pub fn key(&self) -> u32 {
        u32::from(self.of) << 28 | u32::from(self.face) << 24 | u32::from(self.level) << 20 | u32::from(self.x) << 10 | u32::from(self.y)
    }
    pub fn from_key(key: u32) -> Tile {
        Tile { of: (key >> 28) as u8, face: (key >> 24 & 15) as u8, level: (key >> 20 & 15) as u8, x: (key >> 10 & 1023) as u16, y: (key & 1023) as u16 }
    }
    fn parent(&self) -> Tile {
        Tile { level: self.level - 1, x: self.x / 2, y: self.y / 2, ..*self }
    }
    fn children(&self) -> [Tile; 4] {
        [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(i, j)| Tile { level: self.level + 1, x: self.x * 2 + i, y: self.y * 2 + j, ..*self })
    }
    /// Where a place in it, counted in cells, is on its face: -1 to 1 both ways, and exact, as only halves are in it.
    fn on_face(&self, i: f64, j: f64) -> [f64; 2] {
        let cells = f64::from((1u32 << self.level) * CELLS);
        let along = |tile: u16, k: f64| (f64::from(tile) * f64::from(CELLS) + k) * 2.0 / cells - 1.0;
        [along(self.x, i), along(self.y, j)]
    }
    /// The way there from the globe's middle, in its own frame. A place past one edge of the face is the very one the next face has there: as far in from the edge, and with the same numbers, so that the way is the same to the bit.
    fn way(&self, i: f64, j: f64) -> Vec3 {
        let [n, u, v] = &FACES[usize::from(self.face)];
        // Past the edge the next face's outward way is the one this one runs along, and what it runs along is this one's outward way.
        let along = |a: f64| if a.abs() > 1.0 { (evened(2.0 - a.abs()), a.signum()) } else { (1.0, evened(a)) };
        let [(over_u, a), (over_v, b)] = self.on_face(i, j).map(along);
        unit_div(&add_scaled(&add_scaled(&scale(n, over_u * over_v), u, a), v, b))
    }
    /// The tile as large as this one that lies along a side of it, on another face too.
    fn beside(&self, side: (f64, f64)) -> Tile {
        let last = (1i32 << self.level) - 1;
        let (x, y) = (i32::from(self.x) + side.0 as i32, i32::from(self.y) + side.1 as i32);
        if (0..=last).contains(&x) && (0..=last).contains(&y) {
            return Tile { x: x as u16, y: y as u16, ..*self };
        }
        // Over the cube's edge. The middle of the side lies on both faces, and the other's outward way is the one this one ran along.
        let half = f64::from(CELLS) / 2.0;
        let [n, u, v] = &FACES[usize::from(self.face)];
        let [a, b] = self.on_face(half + side.0 * half, half + side.1 * half);
        let on = add_scaled(&add_scaled(n, u, a), v, b);
        let out = add_scaled(&scale(u, side.0), v, side.1);
        let face = FACES.iter().position(|f| dot(&f[0], &out) > 0.5).unwrap_or(0);
        let cell = |along: &Vec3| (((dot(&on, along) + 1.0) / 2.0 * f64::from(last + 1)) as i32).clamp(0, last) as u16;
        Tile { face: face as u8, x: cell(&FACES[face][1]), y: cell(&FACES[face][2]), ..*self }
    }
}

/// tan(a pi / 4), nearly: with it the cells of a face are of nearly one size, where straight lines would have them five times as large in the middle as in a corner. Exactly 1 at 1, and the same for -a, so that
/// two faces have the same points on the edge between them.
fn evened(a: f64) -> f64 {
    let q = a * a;
    a * (201.0 / 256.0 + q * (42.0 / 256.0 + q * (13.0 / 256.0)))
}

/// A tile's points, row by row: v upward, and in each row u. After them those on craters' rims and shores, which `faces` alone has.
#[derive(Clone, Debug)]
pub struct Patch {
    /// In the world's frame: the point the others are counted from.
    pub at: Vec3,
    pub ground: Vec<[f32; 3]>,
    pub normal: Vec<[f32; 3]>,
    /// The game's texture coordinate, less a whole number of `LARGEST_PATTERN`: a pattern that goes into 900 a whole number of times runs on from tile to tile.
    pub uv: Vec<[f32; 2]>,
    /// Which picture lies there: a place in `Globe::pictures`, or between two. Empty on the game's land.
    pub lies: Vec<f32>,
    /// On the game's land alone: feet over the sea's level, how much grows there and how much snow lies, 0 to 1 both (land_look.rs `growth`, `snow`). Heights above the sea are the place's own, not those of the straight faces between.
    pub corners: Vec<[f32; 3]>,
    /// The sea's surface over the same points and how deep the water is there, less than 0 over land. Empty where all of it is land.
    pub sea: Vec<[f32; 4]>,
    /// The faces of a tile with a rim or a shore on it, in the parts that a cut is put together of; both empty where the lists of `cuts` do.
    pub faces: Vec<u16>,
    pub parts: Vec<Part>,
}

/// What to draw for an eye.
#[derive(Clone, Debug, Default)]
pub struct Drawn {
    /// Each with its cut: the bits of `SIDES` where its neighbor is twice as coarse.
    pub show: Vec<(Tile, u8)>,
    /// Those of them, and of their parents, that weren't there yet.
    pub made: Vec<(Tile, Patch)>,
    /// It would be finer, had more been allowed.
    pub more: bool,
}

/// The two faces of a cell with a cut, as places in the tile's points, counterclockwise from outside. A point left out of an edge goes to the one before it, so some faces have no size.
fn cell_faces(i: u32, j: u32, cut: u8) -> [[u32; 3]; 2] {
    let cut_at = |side: u8| cut & 1 << side != 0;
    let point = |i: u32, j: u32| {
        let i = if (j == 0 && cut_at(0)) || (j == CELLS && cut_at(2)) { i & !1 } else { i };
        let j = if (i == CELLS && cut_at(1)) || (i == 0 && cut_at(3)) { j & !1 } else { j };
        j * POINTS + i
    };
    let (a, b, c, d) = (point(i, j), point(i + 1, j), point(i + 1, j + 1), point(i, j + 1));
    [[a, b, c], [a, c, d]]
}
fn cells() -> impl Iterator<Item = (u32, u32)> {
    (0..CELLS).flat_map(|j| (0..CELLS).map(move |i| (i, j)))
}

/// The faces of a tile for each of the 16 cuts; every list is of one length.
pub fn cuts() -> Vec<u16> {
    (0..16u8).flat_map(|cut| cells().flat_map(move |(i, j)| cell_faces(i, j, cut)).flatten()).map(|k| k as u16).collect()
}

impl Globe {
    /// How wide a face of the cube is on the ground.
    fn face_ft(&self) -> f64 {
        self.radius * FRAC_PI_2
    }
    fn finest(&self) -> u8 {
        (0..10).find(|l| self.face_ft() / f64::from(CELLS << l) <= FINEST_FT).unwrap_or(10)
    }
    /// How often the ground's picture goes into a face: 150 times in each of the parts the game has round the equator, two for each 100 m of radius (TERRAIN_TEXTURE_REPS, OpenShoresMain@063e763
    /// src/lib/atom/entities/celestial/daworldglobe.cpp:76; EquatorDivisions100km, OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldsphere.h:56-83), put to the nearest 900. On the moon 6.87 ft each as there, on a planet 7.33 for 6.87.
    fn pictures_across(&self) -> f64 {
        let as_there = (self.radius / (100.0 * FEET_PER_METER)).round() * 2.0 * 150.0 / 4.0;
        (as_there / LARGEST_PATTERN).round().max(1.0) * LARGEST_PATTERN
    }
    /// The ground's pictures, by their files in the texture library, in the game's order: heights, midland, lowland, coast, the sea's bottom (CreateAtVegetationLookupTable and CreateAtMoonLookupTable,
    /// OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldglobe.cpp:6143-6210).
    pub fn pictures(&self) -> [&'static str; 5] {
        match self.land {
            Land::Coast => ["RockGrayHeavy.png", "DirtModerate.png", "DirtCoarse.png", "DirtHeavy.png", "SandSmooth.png"],
            Land::Bare => ["RockGraySmooth.png", "DirtGray.png", "RockGrayHeavy.png", "RockGrayHeavy.png", "RockGrayHeavy.png"],
        }
    }
    /// Which of them lies at a height. The bands are ours, as our hills are lower than the game's; each number is where a picture is alone, and halfway to the next they change over.
    fn lies(&self, high: f64) -> f32 {
        let alone: [f64; 5] = match self.land {
            Land::Coast => [620.0, 340.0, 130.0, 30.0, -30.0],
            Land::Bare => [190.0, 60.0, -60.0, -400.0, -500.0],
        };
        let Some(k) = alone.iter().position(|from| high >= *from) else { return 4.0 };
        if k == 0 { 0.0 } else { (k as f64 - (high - alone[k]) / (alone[k - 1] - alone[k])) as f32 }
    }
    /// The highest ground there is, or somewhat more, and a height that hides what is behind it: the sea, or the lowest valley.
    fn highest_and_lowest(&self) -> (f64, f64) {
        if let Some(t) = self.terrain {
            return (t.highest, t.lowest);
        }
        match self.land {
            Land::Coast => (700.0, 0.0),
            Land::Bare => (250.0, -250.0),
        }
    }
}

impl Patch {
    /// Its faces with a cut, as the page puts them together: `shared` are all of `cuts`.
    #[cfg(test)]
    fn faces_for(&self, cut: u8, shared: &[u16]) -> Vec<u16> {
        if !self.parts.is_empty() {
            let mut rest = &self.faces[..];
            let mut out = vec![];
            for part in &self.parts {
                let (own, after) = rest.split_at(part.long as usize);
                rest = after;
                if cut & part.sides == part.cut {
                    out.extend(own);
                }
            }
            return out;
        }
        let long = shared.len() / 16;
        shared[usize::from(cut) * long..][..long].to_vec()
    }
}

fn on_grid(p: &Vec3) -> Vec3 {
    // Adding 0 makes a -0 a 0.
    p.map(|x| (x / GRID_FT).round() * GRID_FT + 0.0)
}

impl World {
    pub fn patch(&self, t: &Tile) -> Patch {
        let g = &self.globes[usize::from(t.of)];
        if let Some(land) = g.terrain {
            return self.patch_on(land, t);
        }
        let point = |way: &Vec3, high: f64| on_grid(&add_scaled(&g.middle, way, g.radius + high));
        let half = f64::from(CELLS) / 2.0;
        let middle = g.out_of_own(&t.way(half, half));
        let at = point(&middle, self.heights(usize::from(t.of), &middle).0);
        let near = |p: Vec3| sub(&p, &at).map(|x| x as f32);

        let pictures = |a: f64| (a + 1.0) / 2.0 * g.pictures_across();
        let corner = t.on_face(0.0, 0.0).map(|a| (pictures(a) / LARGEST_PATTERN).floor() * LARGEST_PATTERN);

        let many = (POINTS * POINTS) as usize;
        let mut p = Patch { at, ground: Vec::with_capacity(many), normal: Vec::with_capacity(many), uv: Vec::with_capacity(many), lies: Vec::with_capacity(many), corners: vec![], sea: vec![], faces: vec![], parts: vec![] };
        let mut sea = Vec::with_capacity(if g.sea { many } else { 0 });
        let mut shallowest = f64::NEG_INFINITY;
        for j in 0..POINTS {
            for i in 0..POINTS {
                let (i, j) = (f64::from(i), f64::from(j));
                let way = g.out_of_own(&t.way(i, j));
                let s = self.surface(usize::from(t.of), &way);
                p.ground.push(near(point(&way, s.ground)));
                p.normal.push(s.normal.map(|x| x as f32));
                let [a, b] = t.on_face(i, j);
                p.uv.push([(pictures(a) - corner[0]) as f32, (pictures(b) - corner[1]) as f32]);
                p.lies.push(g.lies(s.ground - s.sea));
                if g.sea {
                    let [x, y, z] = near(point(&way, s.sea));
                    sea.push([x, y, z, (s.sea - s.ground) as f32]);
                    shallowest = shallowest.max(s.sea - s.ground);
                }
            }
        }
        // A pool between the points of a coarse tile counts as well: ground less than a hundredth of a cell over the sea.
        if g.sea && shallowest > -0.01 * g.face_ft() / f64::from(CELLS << t.level) {
            p.sea = sea;
        }
        p
    }

    /// `patch` on the game's land. Heights by `World::heights`, the field in them, at the tile's points and at one row more on each side: 33 x 33 and 4 x 33 asks. The normals come from those, each by its four neighbors on the ball, and not by `World::surface`,
    /// which asks thrice as much. **Two tiles have the same normal along their edge** at one level: the row outside is asked at the very places the neighbor has, over a cube's edge too (`Tile::way`). Between levels they differ, as they do in the game between its
    /// patch and its globe. At the cube's corners three edges meet and not four; there both rows outside are the third one, from any of the three faces. The field's own normal is z, to the bit.
    fn patch_on(&self, land: &Terrain, t: &Tile) -> Patch {
        const ROW: usize = POINTS as usize + 2;
        let of = usize::from(t.of);
        let g = &self.globes[of];
        let asked = (0..ROW * ROW)
            .map(|k| {
                let (i, j) = (k % ROW, k / ROW);
                let out = |i: usize| i == 0 || i == ROW - 1;
                // Nobody's neighbor.
                (!(out(i) && out(j))).then(|| self.asked(of, t.way(i as f64 - 1.0, j as f64 - 1.0)))
            })
            .collect();
        let mut asked = Creases::of(self, of, land, asked);
        let half = CELLS as usize / 2 + 1;
        let point = |way: &Vec3, high: f64| on_grid(&add_scaled(&g.middle, way, g.radius + high));
        let m = asked.place(half * ROW + half);
        let at = point(&m.way, m.ground);
        let near = |p: Vec3| sub(&p, &at).map(|x| x as f32);

        let pictures = |a: f64| (a + 1.0) / 2.0 * g.pictures_across();
        let corner = t.on_face(0.0, 0.0).map(|a| (pictures(a) / LARGEST_PATTERN).floor() * LARGEST_PATTERN);

        let many = (POINTS * POINTS) as usize;
        let mut p = Patch { at, ground: Vec::with_capacity(many), normal: Vec::with_capacity(many), uv: Vec::with_capacity(many), lies: vec![], corners: Vec::with_capacity(many), sea: vec![], faces: vec![], parts: vec![] };
        let mut sea = Vec::with_capacity(if g.sea { many } else { 0 });
        let mut shallowest = f64::NEG_INFINITY;
        // All of a point but its normal.
        let mut lay = |p: &mut Patch, s: &Asked, on_face: [f64; 2]| {
            p.ground.push(near(point(&s.way, s.ground)));
            let [a, b] = on_face;
            p.uv.push([(pictures(a) - corner[0]) as f32, (pictures(b) - corner[1]) as f32]);
            let high = s.ground - s.sea;
            // On the shoreline itself as much grows as just over it: under water, where nothing does, begins beyond.
            let grown = if high == 0.0 { growth(land, &s.own, 0.001) } else { growth(land, &s.own, high) };
            p.corners.push([high as f32, grown, snow(land.of, &s.own, high)]);
            if g.sea {
                let [x, y, z] = near(point(&s.way, s.sea));
                sea.push([x, y, z, -high as f32]);
                shallowest = shallowest.max(-high);
            }
        };
        let on_face = |k: usize| t.on_face((k % ROW) as f64 - 1.0, (k / ROW) as f64 - 1.0);
        for j in 1..ROW - 1 {
            for i in 1..ROW - 1 {
                let k = j * ROW + i;
                let flat = self.is_flat(of, &asked.place(k).way);
                let normal = if flat {
                    [0.0, 0.0, 1.0]
                } else {
                    let [west, east, south, north] = [k - 1, k + 1, k - ROW, k + ROW].map(|to| asked.toward(k, to));
                    unit_div(&cross(&sub(&east, &west), &sub(&north, &south)))
                };
                p.normal.push(normal.map(|x| x as f32));
                lay(&mut p, asked.place(k), on_face(k));
            }
        }
        if asked.any() {
            let points = POINTS as usize;
            let on_grid = |k: u32| (k as usize / points + 1) * ROW + k as usize % points + 1;
            let in_patch = |k: usize| (k / ROW - 1) * points + k % ROW - 1;
            // A place on a rim is a point for each side of it; one on a shore is one.
            let mut laid: BTreeMap<(usize, u32), u16> = BTreeMap::new();
            let sides_of = |(i, j): (u32, u32)| u8::from(j == 0) | u8::from(i == CELLS - 1) << 1 | u8::from(j == CELLS - 1) << 2 | u8::from(i == 0) << 3;
            for (sides, cut) in (0..16u8).flat_map(|sides| (0..16u8).filter(move |cut| cut & !sides == 0).map(move |cut| (sides, cut))) {
                let own = cells().filter(|c| sides_of(*c) == sides).flat_map(|(i, j)| cell_faces(i, j, cut));
                let own: Vec<[usize; 3]> = own.filter(|f| f[0] != f[1] && f[1] != f[2] && f[2] != f[0]).map(|f| f.map(on_grid)).collect();
                if own.is_empty() {
                    continue;
                }
                let before = p.faces.len();
                for f in asked.cut(own) {
                    let within = asked.within(&f);
                    for k in f {
                        let on = asked.on(k);
                        let point = if on == 0 {
                            in_patch(k) as u16
                        } else {
                            *laid.entry((k, within & on)).or_insert_with(|| {
                                let normal = asked.normal(k, within, &|k| p.normal[in_patch(k)].map(f64::from));
                                p.normal.push(normal.map(|x| x as f32));
                                lay(&mut p, asked.place(k), asked.evenly(k, &on_face));
                                p.ground.len() as u16 - 1
                            })
                        };
                        p.faces.push(point);
                    }
                }
                p.parts.push(Part { sides, cut, long: (p.faces.len() - before) as u32 });
            }
        }
        // As in `patch`: a pool between the points of a coarse tile counts as well.
        if g.sea && shallowest > -0.01 * g.face_ft() / f64::from(CELLS << t.level) {
            p.sea = sea;
        }
        p
    }

    /// The tiles to draw for an eye at a place of the world's frame, finer the nearer, on every globe that isn't too small to see. `have`: those there are already, by their keys. At most `most` are made, the coarse ones and the
    /// nearest first, and the six of a globe's faces in any case; what is to be shown is always whole, and made of those alone that there are. What the globe itself hides is left out.
    pub fn ground_for(&self, eye: &Vec3, have: &[u32], most: usize) -> Drawn {
        let mut out = Drawn::default();
        let mut left = most;
        for (of, g) in self.globes.iter().enumerate() {
            let away = distance(eye, &g.middle);
            if 2.0 * g.radius < SMALLEST * away {
                continue;
            }
            let mut p = Picking { world: self, g, of, eye, seen: seen_from(g, eye), have: have.iter().copied().collect(), halved: BTreeSet::new(), left, out: &mut out };
            let faces: Vec<Tile> = (0..6).map(|face| Tile { of: of as u8, level: 0, face, x: 0, y: 0 }).collect();
            for t in &faces {
                if p.sees(t) {
                    p.make(t);
                }
            }
            let mut there = faces.clone();
            while !there.is_empty() {
                let mut wants: Vec<(f64, Tile)> = there.iter().filter_map(|t| p.wants(t).map(|far| (far, *t))).collect();
                wants.sort_by(|a, b| a.0.total_cmp(&b.0));
                for (_, t) in &wants {
                    p.halve(t);
                }
                // One halved for a neighbor's sake alone has children that want nothing: they are farther off than their own width, as it is, and a rim on them is on it too.
                there = there.iter().filter(|t| p.halved.contains(*t)).flat_map(Tile::children).collect();
            }
            p.show(&faces);
            left = p.left;
        }
        out
    }
}

/// The cosines of how far from the eye's own way a tile's middle may be and still be seen, by level.
fn seen_from(g: &Globe, eye: &Vec3) -> (Vec3, [f64; 11]) {
    let from = sub(eye, &g.middle);
    let away = length(&from);
    let (highest, lowest) = g.highest_and_lowest();
    let hides = g.radius + lowest;
    let horizon = acos((hides / away.max(hides)).min(1.0)) + acos(hides / (g.radius + highest));
    let way = if away > 0.0 { scale(&from, 1.0 / away) } else { [0.0, 0.0, 1.0] };
    (way, std::array::from_fn(|level| cos((horizon + TO_CORNER * FRAC_PI_2 / f64::from(1u32 << level)).min(PI))))
}

struct Picking<'a> {
    world: &'a World,
    g: &'a Globe,
    of: usize,
    eye: &'a Vec3,
    seen: (Vec3, [f64; 11]),
    have: BTreeSet<u32>,
    halved: BTreeSet<Tile>,
    left: usize,
    out: &'a mut Drawn,
}

impl Picking<'_> {
    fn middle(&self, t: &Tile) -> Vec3 {
        let half = f64::from(CELLS) / 2.0;
        self.g.out_of_own(&t.way(half, half))
    }
    /// Whether the globe doesn't hide it.
    fn sees(&self, t: &Tile) -> bool {
        dot(&self.middle(t), &self.seen.0) >= self.seen.1[usize::from(t.level)]
    }
    /// Whether a crater's rim crosses it on cells too wide for the rim: one point would meet it and the next miss it, a row of teeth at the horizon.
    /// Finer tiles and no lower rim, as tiles of two levels share the points of their edge.
    fn cuts_a_rim(&self, t: &Tile) -> bool {
        let Some(land) = self.g.terrain else { return false };
        let wide = self.g.face_ft() / f64::from(1u32 << t.level);
        let half = f64::from(CELLS) / 2.0;
        let own = t.way(half, half);
        land.craters.iter().any(|c| {
            let radius = f64::from(c.radius);
            let rim = radius * RIM_WIDE;
            wide / f64::from(CELLS) * CELLS_A_RIM > rim && (length(&sub(&own, &c.at)) * self.g.radius - radius).abs() < rim + TO_CORNER * wide
        })
    }
    /// How far it is, in its own widths, if it should be halved.
    fn wants(&self, t: &Tile) -> Option<f64> {
        if t.level >= self.g.finest() || !self.sees(t) {
            return None;
        }
        let within = if self.cuts_a_rim(t) { RIM_WITHIN } else { HALVED_WITHIN };
        let way = self.middle(t);
        let widths = |ft: f64| ft / (self.g.face_ft() / f64::from(1u32 << t.level)) - TO_CORNER;
        // Most are too far off at any height there may be, and a height of the game's land costs much.
        if let Some(land) = self.g.terrain {
            let eye = sub(self.eye, &self.g.middle);
            let nearest = dot(&eye, &way).clamp(self.g.radius + land.deepest, self.g.radius + land.highest);
            if widths(distance(&eye, &scale(&way, nearest))) >= within {
                return None;
            }
        }
        let middle = add_scaled(&self.g.middle, &way, self.g.radius + self.world.heights(self.of, &way).0);
        let far = widths(distance(self.eye, &middle));
        (far < within).then_some(far)
    }
    fn make(&mut self, t: &Tile) {
        if self.have.insert(t.key()) {
            self.left = self.left.saturating_sub(1);
            self.out.made.push((*t, self.world.patch(t)));
        }
    }
    /// Halves a tile that is there, and before it the coarser ones beside it, so that no two neighbors differ by more than one. False when that would make too many; what was halved till then stays, and is sound.
    fn halve(&mut self, t: &Tile) -> bool {
        if self.halved.contains(t) {
            return true;
        }
        if t.level > 0 && !SIDES.iter().all(|side| self.halve(&t.beside(*side).parent())) {
            return false;
        }
        let lacking: Vec<Tile> = t.children().into_iter().filter(|c| self.sees(c) && !self.have.contains(&c.key())).collect();
        if lacking.len() > self.left {
            self.out.more = true;
            return false;
        }
        for c in &lacking {
            self.make(c);
        }
        self.halved.insert(*t);
        true
    }
    fn show(&mut self, tiles: &[Tile]) {
        for t in tiles {
            if self.halved.contains(t) {
                self.show(&t.children());
            } else if self.sees(t) {
                let coarser = |side: &(f64, f64)| t.level > 0 && !self.halved.contains(&t.beside(*side).parent());
                let cut = SIDES.iter().enumerate().map(|(k, side)| u8::from(coarser(side)) << k).sum();
                self.out.show.push((*t, cut));
            }
        }
    }
}

#[cfg(test)]
mod teeth;

#[cfg(test)]
mod tests {
    use super::super::outside::Setting;
    use super::super::world::{HOME, MOON};
    use super::*;
    use crate::vec3::add;

    fn on(p: &Patch, k: usize) -> Vec3 {
        add(&p.at, &p.ground[k].map(f64::from))
    }

    #[test]
    fn tiles_meet_in_the_same_points_at_every_eye_and_over_the_cubes_edges() {
        let w = World::of(Setting::Ground, 0.0);
        let cuts = cuts();
        let moon = add(&w.globes[MOON].middle, &[6_000.0, 6_000.0, 100.0]);
        let edge = add_scaled(&w.globes[HOME].middle, &w.globes[HOME].out_of_own(&unit_div(&[1.0, 1.0, 1.0])), w.globes[HOME].radius + 900.0);
        // On two rims and high over a third, so that tiles of every width have a rim across their edges.
        let rim = |k: usize, over: f64| {
            let c = Terrain::of(MOON).craters[k];
            let own = unit_div(&add_scaled(&c.at, &unit_div(&cross(&c.at, &[0.3, 0.5, 0.8])), f64::from(c.radius) / w.globes[MOON].radius));
            add_scaled(&w.globes[MOON].middle, &w.globes[MOON].out_of_own(&own), w.globes[MOON].radius + Terrain::of(MOON).high(&own) + over)
        };
        for eye in [[0.0, 0.0, 6.0], [0.0, 0.0, 20_000.0], moon, edge, rim(0, 6.0), rim(5, 60.0), rim(9, 2_500.0)] {
            let d = w.ground_for(&eye, &[], 10_000);
            assert!(!d.more && d.show.len() < 700, "{}", d.show.len());
            let made: BTreeMap<Tile, &Patch> = d.made.iter().map(|(t, p)| (*t, p)).collect();
            // Each edge of a face is met by one that runs the other way, but where the globe hides the neighbor: there the edge is far from the eye's side.
            let mut edges: BTreeMap<[[i64; 3]; 2], (i32, Tile)> = BTreeMap::new();
            for (t, cut) in &d.show {
                let faces = made[t].faces_for(*cut, &cuts);
                for f in faces.chunks(3) {
                    let at: Vec<[i64; 3]> = f.iter().map(|k| on(made[t], usize::from(*k)).map(|x| (x / GRID_FT) as i64)).collect();
                    if at[0] == at[1] || at[1] == at[2] || at[2] == at[0] {
                        continue;
                    }
                    for (a, b) in [(at[0], at[1]), (at[1], at[2]), (at[2], at[0])] {
                        let (key, way) = if a < b { ([a, b], 1) } else { ([b, a], -1) };
                        edges.entry(key).or_insert((0, *t)).0 += way;
                    }
                }
            }
            for (e, (open, t)) in &edges {
                if *open != 0 {
                    let g = &w.globes[usize::from(t.of)];
                    let (way, seen) = seen_from(g, &eye);
                    let at = unit_div(&sub(&e[0].map(|x| x as f64 * GRID_FT), &g.middle));
                    assert!(dot(&at, &way) < seen[10], "a gap in {t:?} for {eye:?}");
                }
            }
        }
    }

    #[test]
    fn the_finest_faces_are_within_an_inch_of_what_one_stands_on_and_the_field_is_flat() {
        // Of the old land, which is smooth.
        let w = World::of_with(Setting::Ground, 0.0, false);
        for (of, at) in [(HOME, [40.0, 25.0, 0.0]), (HOME, [1_700.0, -900.0, 0.0]), (HOME, [2_500.0, 1_200.0, 0.0]), (HOME, [9_000.0, 4_000.0, 0.0]), (MOON, add(&w.globes[MOON].middle, &[5e3, 3e3, 5e3]))] {
            let g = &w.globes[of];
            let way = unit_div(&sub(&at, &g.middle));
            let eye = add_scaled(&g.middle, &way, g.radius + w.heights(of, &way).0 + 6.0);
            let d = w.ground_for(&eye, &[], 10_000);
            // Of those shown, the one whose middle is nearest has the eye over it.
            let shown: BTreeSet<Tile> = d.show.iter().map(|s| s.0).collect();
            let (t, p) = d.made.iter().filter(|m| shown.contains(&m.0)).min_by(|a, b| distance(&a.1.at, &eye).total_cmp(&distance(&b.1.at, &eye))).unwrap();
            assert_eq!(t.level, g.finest());
            for (j, i) in (0..CELLS).flat_map(|j| (0..CELLS).map(move |i| (j, i))) {
                let k = (j * POINTS + i) as usize;
                let far = |a: usize, b: usize| {
                    let m = scale(&add(&on(p, a), &on(p, b)), 0.5);
                    let from = sub(&m, &g.middle);
                    length(&from) - g.radius - w.heights(of, &unit_div(&from)).0
                };
                // Halfway along the diagonal, where the two faces are farthest off.
                assert!(far(k, k + POINTS as usize + 1).abs() < 1.0 / 12.0, "{at:?}");
                if length(&[on(p, k)[0], on(p, k)[1], 0.0]) < 1_000.0 && of == HOME {
                    assert_eq!((on(p, k)[2], p.normal[k]), (0.0, [0.0, 0.0, 1.0]));
                }
            }
        }
    }

    #[test]
    fn on_the_games_land_neighbors_have_one_normal_along_their_edge_over_the_cubes_edges_too() {
        let mut w = World::of(Setting::Ground, 0.0);
        w.globes[MOON].terrain = Some(Terrain::of(MOON));
        // A place on a rim has two, one for each side.
        let points = |t: &Tile| -> BTreeMap<[i64; 3], Vec<[f32; 3]>> {
            let p = w.patch(t);
            let mut out: BTreeMap<_, Vec<_>> = BTreeMap::new();
            for k in 0..p.ground.len() {
                out.entry(on(&p, k).map(|x| (x / GRID_FT) as i64)).or_default().push(p.normal[k]);
            }
            out
        };
        let mut on_rims = 0;
        for (face, x, y) in [(0, 0, 0), (0, 3, 1), (4, 3, 3), (5, 0, 2)] {
            let t = Tile { of: MOON as u8, level: 2, face, x, y };
            let here = points(&t);
            for side in SIDES {
                let there = points(&t.beside(side));
                let both: Vec<_> = here.iter().filter_map(|(at, n)| there.get(at).map(|m| (n, m))).collect();
                let rims = both.iter().filter(|(n, _)| n.len() == 2).count();
                on_rims += rims;
                assert_eq!(both.len(), POINTS as usize + rims, "{t:?} {side:?}");
                let same = |n: &[f32; 3], m: &[f32; 3]| (0..3).all(|k| (n[k] - m[k]).abs() < 1e-5);
                assert!(both.iter().all(|(n, m)| n.len() == m.len() && n.iter().all(|n| m.iter().any(|m| same(n, m)))), "{t:?} {side:?}");
            }
        }
        assert!(on_rims > 0);
    }

    /// 900 ft over the moon, half a horizon from each crater in turn: no rim near enough to be seen lies on cells wider than a third of it, and there aren't many more tiles for that.
    #[test]
    fn a_craters_rim_has_cells_that_show_it_whole() {
        let mut w = World::of(Setting::Ground, 0.0);
        let land = Terrain::of(MOON);
        w.globes[MOON].terrain = Some(land);
        let g = &w.globes[MOON];
        let mut most = 0;
        for c in &land.craters {
            let own = unit_div(&add_scaled(&c.at, &unit_div(&cross(&c.at, &[0.3, 0.5, 0.8])), 0.25));
            let eye = add_scaled(&g.middle, &g.out_of_own(&own), g.radius + 900.0);
            let d = w.ground_for(&eye, &[], 10_000);
            most = most.max(d.show.len());
            for (t, _) in d.show.iter().filter(|s| usize::from(s.0.of) == MOON && s.0.level < g.finest()) {
                let cell = g.face_ft() / f64::from(CELLS << t.level);
                let half = f64::from(CELLS) / 2.0;
                let on_it = (length(&sub(&t.way(half, half), &c.at)) * g.radius - f64::from(c.radius)).abs() < 0.5 * f64::from(CELLS) * cell;
                assert!(!on_it || cell * CELLS_A_RIM <= RIM_WIDE * f64::from(c.radius), "{t:?}");
            }
        }
        println!("{most} tiles at most");
        assert!(most < 700, "{most}");
    }

    #[test]
    fn with_few_allowed_what_is_shown_is_whole_and_comes_to_the_same_in_the_end() {
        let w = World::of(Setting::Water, 0.0);
        let eye = [0.0, 0.0, 300.0];
        let whole: BTreeSet<Tile> = w.ground_for(&eye, &[], 10_000).show.iter().map(|s| s.0).collect();
        let mut have: Vec<u32> = vec![];
        for _ in 0..1_000 {
            let d = w.ground_for(&eye, &have, 8);
            have.extend(d.made.iter().map(|m| m.0.key()));
            assert!(d.show.iter().all(|s| have.contains(&s.0.key()) && Tile::from_key(s.0.key()) == s.0));
            if !d.more {
                assert_eq!(d.show.iter().map(|s| s.0).collect::<BTreeSet<_>>(), whole);
                return;
            }
            assert!(!d.made.is_empty());
        }
        panic!("it never came to an end");
    }
}
