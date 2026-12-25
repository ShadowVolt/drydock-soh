// SPDX-License-Identifier: MIT
//! A crater's rim is a true edge: the land goes up to it on both sides and turns over there (land.rs `Crater::dug`, as in the game). Corners on a grid meet it only by chance, so that straight faces between them cut a tooth into it in every cell.
//! Here the faces a rim crosses are cut along it: where a rim crosses a face's side there is a point on the rim itself, and nothing else is moved.
//!
//! **A shore** is no edge, but the land begins far flatter than the sea's floor, so that between a corner on land and one in the sea the straight line comes to the sea's level nearly at one of them: a tooth again, in the colors and in the water's
//! edge. It is cut the same way, last of all; its points lie at the sea's level.
//!
//! **Still no gaps.** Such a point comes of the two ends of its side alone (`crossing`), with the same numbers from whichever tile and in whichever order. Beside a coarser tile it comes of the coarser one's ends, as the point between them is left out there.
//!
//! **Two normals.** A point on a rim is there once for each side of it, each with the normal of that side, and a corner's normal takes nothing from beyond a rim. So light breaks along the rim as well, and not from cell to cell.

use super::*;

/// A place the land was asked at.
pub(super) struct Asked {
    pub own: Vec3,
    pub way: Vec3,
    pub ground: f64,
    pub sea: f64,
    /// From the globe's middle.
    pub from: Vec3,
    /// For one on a rim: the side it lies on, by its ends, and the line's place in `Creases::lines`.
    of: Option<([usize; 2], usize)>,
    /// The lines it lies on, as bits.
    on: u32,
}

impl World {
    pub(super) fn asked(&self, of: usize, own: Vec3) -> Asked {
        let g = &self.globes[of];
        let way = g.out_of_own(&own);
        let (ground, sea) = self.heights(of, &way);
        Asked { own, way, ground, sea, from: scale(&way, g.radius + ground), of: None, on: 0 }
    }
}

/// Some of a tile's faces: they count when the tile's cut, of the sides in `sides`, has those of `cut` and no other.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Part {
    pub sides: u8,
    pub cut: u8,
    /// How many numbers of `Patch::faces`.
    pub long: u32,
}

#[derive(Clone, Copy)]
enum Line {
    /// Its middle, and the cosine of how far it is from there.
    Rim(Vec3, f64),
    Shore,
}

/// The rims and the shore that cross a tile, and the places asked for it: first those of its grid, with the row outside, then the ones on rims.
pub(super) struct Creases<'a> {
    world: &'a World,
    of: usize,
    land: &'a Terrain,
    lines: Vec<Line>,
    pub places: Vec<Option<Asked>>,
    found: BTreeMap<(usize, usize, usize), usize>,
}

impl<'a> Creases<'a> {
    pub fn of(world: &'a World, of: usize, land: &'a Terrain, places: Vec<Option<Asked>>) -> Creases<'a> {
        let sea_level = land.of.radius_ft();
        let mut lines: Vec<Line> = land
            .craters
            .iter()
            .map(|c| {
                // As far as `Crater::dug` measures it: straight through a globe up to the crater's floor.
                let half = f64::from(c.radius) / 2.0 / (sea_level + f64::from(c.bottom));
                Line::Rim(c.at, 1.0 - 2.0 * half * half)
            })
            .chain(world.globes[of].sea.then_some(Line::Shore))
            .filter(|line| {
                let mut inside = places.iter().flatten().map(|p| within(line, p));
                let first = inside.next();
                inside.any(|i| Some(i) != first)
            })
            .collect();
        lines.truncate(u32::BITS as usize);
        Creases { world, of, land, lines, places, found: BTreeMap::new() }
    }
    pub fn any(&self) -> bool {
        !self.lines.is_empty()
    }
    pub fn place(&self, k: usize) -> &Asked {
        // The grid's four outermost corners alone are nothing, and nobody's neighbor.
        self.places[k].as_ref().expect("a place that was asked")
    }
    /// 1 within a rim or on land, -1 outside, 0 on the line.
    fn side(&self, k: usize, line: usize) -> i32 {
        let p = self.place(k);
        match p.on >> line & 1 {
            1 => 0,
            _ if within(&self.lines[line], p) => 1,
            _ => -1,
        }
    }
    fn is_rim(&self, line: usize) -> bool {
        matches!(self.lines[line], Line::Rim(..))
    }
    /// The place where the straight way between two places, one on each side of a line, meets it.
    fn crossing(&mut self, a: usize, b: usize, line: usize) -> usize {
        let key = (a.min(b), a.max(b), line);
        if let Some(k) = self.found.get(&key) {
            return *k;
        }
        // One order for both tiles that have this side.
        let (first, last) = if self.place(a).own <= self.place(b).own { (a, b) } else { (b, a) };
        let (from, to) = (self.place(first).own, self.place(last).own);
        let own = |t: f64| unit_div(&add_scaled(&from, &sub(&to, &from), t));
        let g = &self.world.globes[self.of];
        let on_field = |own: &Vec3| self.world.on_field(self.of, &g.out_of_own(own)).is_some();
        // The land before it is made flat along a shore, where nothing else has a say in it. Each ask of a height costs much, so few are made.
        let bare = self.land.craters.is_empty() && !on_field(&from) && !on_field(&to);
        let (tries, near_enough) = match self.lines[line] {
            Line::Rim(..) => (12, 1e-14),
            Line::Shore if bare => (3, 1e-5),
            Line::Shore => (12, 1e-3),
        };
        let off = |t: f64| match self.lines[line] {
            Line::Rim(at, cosine) => dot(&own(t), &at) - cosine,
            Line::Shore if bare => self.land.params.over_sea(&own(t)),
            Line::Shore => {
                let (ground, sea) = self.world.heights(self.of, &g.out_of_own(&own(t)));
                ground - sea
            }
        };
        // False position, the end that stays being halved (Illinois): the way over a cell is all but straight.
        let (mut low, mut high) = ((0.0, off(0.0)), (1.0, off(1.0)));
        for _ in 0..tries {
            if high.1 == low.1 {
                break;
            }
            let t = low.0 - low.1 * (high.0 - low.0) / (high.1 - low.1);
            let here = off(t);
            if here.abs() < near_enough {
                (low, high) = ((t, here), (t, here));
                break;
            }
            if (here > 0.0) == (high.1 > 0.0) {
                (high, low.1) = ((t, here), low.1 / 2.0);
            } else {
                (low, high.1) = ((t, here), high.1 / 2.0);
            }
        }
        // Where it hasn't come down to one place: the one a last step would take.
        let t = if high.1 == low.1 { (low.0 + high.0) / 2.0 } else { low.0 - low.1 * (high.0 - low.0) / (high.1 - low.1) };
        let on = self.place(a).on & self.place(b).on | 1 << line;
        let mut asked = Asked { of: Some(([a, b], line)), on, ..self.world.asked(self.of, own(t)) };
        if !self.is_rim(line) {
            asked.ground = asked.sea;
            asked.from = scale(&asked.way, g.radius + asked.sea);
        }
        self.places.push(Some(asked));
        self.found.insert(key, self.places.len() - 1);
        self.places.len() - 1
    }
    /// From a corner toward the next one, but no farther than the first rim.
    pub fn toward(&mut self, from: usize, to: usize) -> Vec3 {
        let mut to = to;
        for line in 0..self.lines.len() {
            if self.is_rim(line) && self.side(from, line) * self.side(to, line) < 0 {
                to = self.crossing(from, to, line);
            }
        }
        self.place(to).from
    }
    /// Faces cut along every line. They keep the way they turn.
    pub fn cut(&mut self, mut faces: Vec<[usize; 3]>) -> Vec<[usize; 3]> {
        for line in 0..self.lines.len() {
            let mut out = Vec::with_capacity(faces.len() + 64);
            for f in faces {
                let s = f.map(|k| self.side(k, line));
                if !(s.contains(&1) && s.contains(&-1)) {
                    out.push(f);
                    continue;
                }
                // Turned so that the first is alone on its side, or on the line with one on each side after it.
                let turn = (0..3).find(|k| s[*k] == 0 || s[(k + 1) % 3] != s[*k] && s[(k + 2) % 3] != s[*k] && !s.contains(&0)).unwrap_or(0);
                let [a, b, c] = [0, 1, 2].map(|k| f[(turn + k) % 3]);
                if s[turn] == 0 {
                    let x = self.crossing(b, c, line);
                    out.extend([[a, b, x], [a, x, c]]);
                } else {
                    let (x, y) = (self.crossing(a, b, line), self.crossing(c, a, line));
                    out.push([a, x, y]);
                    // The four-sided rest along its shorter diagonal.
                    let far = |p: usize, q: usize| distance(&self.place(p).from, &self.place(q).from);
                    out.extend(if far(x, c) <= far(b, y) { [[x, b, c], [x, c, y]] } else { [[x, b, y], [b, c, y]] });
                }
            }
            faces = out;
        }
        faces
    }
    /// Which rims a cut face is within, as bits.
    pub fn within(&self, face: &[usize; 3]) -> u32 {
        (0..self.lines.len()).filter(|line| self.is_rim(*line) && face.iter().any(|k| self.side(*k, *line) > 0)).map(|line| 1 << line).sum()
    }
    /// The lines a place is on, as bits.
    pub fn on(&self, k: usize) -> u32 {
        self.place(k).on
    }
    /// The normal of a place on a line, from those of the grid's corners: on a rim that of the end of its own way that lies on the side the face is on, on a shore between those of both ends.
    pub fn normal(&self, k: usize, within: u32, of: &impl Fn(usize) -> Vec3) -> Vec3 {
        let Some((ends, line)) = self.place(k).of else { return of(k) };
        if self.is_rim(line) {
            let inside = within >> line & 1 == 1;
            return self.normal(if (self.side(ends[0], line) > 0) == inside { ends[0] } else { ends[1] }, within, of);
        }
        let [a, b] = ends.map(|k| self.normal(k, within, of));
        unit_div(&add_scaled(&a, &sub(&b, &a), self.share(k, ends)))
    }
    /// What goes evenly over a cell, at a place on a line.
    pub fn evenly(&self, k: usize, of: &impl Fn(usize) -> [f64; 2]) -> [f64; 2] {
        let Some((ends, _)) = self.place(k).of else { return of(k) };
        let t = self.share(k, ends);
        let [p, q] = ends.map(|k| self.evenly(k, of));
        [0, 1].map(|n| p[n] + (q[n] - p[n]) * t)
    }
    /// How far a place is from the first to the second end of its way.
    fn share(&self, k: usize, [a, b]: [usize; 2]) -> f64 {
        let (from, to) = (self.place(a).own, self.place(b).own);
        let long = sub(&to, &from);
        dot(&sub(&self.place(k).own, &from), &long) / dot(&long, &long)
    }
}

/// Within a rim, or on land.
fn within(line: &Line, p: &Asked) -> bool {
    match line {
        Line::Rim(at, cosine) => dot(&p.own, at) > *cosine,
        Line::Shore => p.ground >= p.sea,
    }
}
