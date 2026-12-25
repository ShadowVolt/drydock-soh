// SPDX-License-Identifier: MIT
//! Floors first (look-ups §1.3): columns down through a model, the places people can stand, floors of few flat facets, raised into
//! closed shells with upright sides and flat tops. Down is -z here. fit.rs has what is asked of it.
//!
//! Prior art: Recast's columns and walkable cells; the generalized winding number where a model leaks (Jacobson and others, 2013);
//! greedy insertion for few facets (Garland and Heckbert, "Fast Polygonal Approximation of Terrains", 1995).
//! What the look-ups' prototype taught: a slope isn't a step, so two cells are one floor when their own slopes explain the rise
//! between them; rough rock is smoothed before it is fitted; small holes are closed before anything is traced.

use super::costs::WALKED_FACES;
use super::fit::{Air, FitTrouble};
use super::gravity::MIDDLE_FROM_FT;
use super::solid::{inside, Build, Solid};
use crate::build::cdt::{triangulate, MAX_CDT_POINTS};
use crate::companion::FitOptions;
use crate::format::errors::SohError;
use crate::format::units::FEET_PER_METER;
use super::winding::Winding;
use crate::js::jsmath::{cos, hypot2};
use crate::vec3::{area_twice, cross, length, sub, Vec2, Vec3};
use std::cell::OnceCell;
use std::collections::HashMap;

/// A rise people step up without noticing: floors that far apart are one level.
const STEP_FT: f64 = 0.5 * FEET_PER_METER;
/// How far around a place its floor is smoothed.
const SMOOTH_FT: f64 = 0.45 * FEET_PER_METER;
/// A floor smaller than this is a scrap.
const SCRAP_FT2: f64 = FEET_PER_METER * FEET_PER_METER;
/// Past this the floor is rough: 15 cm.
pub(super) const ROUGH_FT: f64 = 0.15 * FEET_PER_METER;
/// The loosest a floor is ever fitted.
const LOOSEST_FT: f64 = 0.25 * FEET_PER_METER;
/// Heights nearer than this where floors meet are one.
const MEET_FT: f64 = 0.1;
/// Holes in the plan this many cells wide are closed.
const HOLE_CELLS: usize = 3;
/// How far under the floor above a space stops.
const UNDER_FT: f64 = 0.1 * FEET_PER_METER;
/// More cells than this, and they are made larger.
const MOST_CELLS: f64 = 4e6;

const ROUND: [(i32, i32); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];

/// A place people can stand: its cell, its floor and what is over it.
#[derive(Clone, Copy)]
struct Spot {
    i: i32,
    j: i32,
    z: f64,
    /// The floor smoothed.
    fair: f64,
    top: f64,
    nz: f64,
    floor: u32,
    /// Whether another floor is over it.
    under: bool,
}

const NONE: u32 = u32::MAX;

/// Hears how far a fit is; an error stops it.
type On<'a> = dyn FnMut(f64) -> Result<(), SohError> + 'a;

struct Field {
    lo: Vec2,
    cell: f64,
    nx: i32,
    ny: i32,
    /// Each cell's spots, as places in `spots`.
    of: Vec<Vec<u32>>,
    spots: Vec<Spot>,
}

impl Field {
    /// The middle of a cell. Off the round numbers, where a model's own edges are.
    fn mid(&self, i: i32, j: i32) -> Vec2 {
        [self.lo[0] + (f64::from(i) - 0.5) * self.cell + 3.1e-4, self.lo[1] + (f64::from(j) - 0.5) * self.cell + 5.3e-4]
    }

    /// A corner of the grid.
    fn corner(&self, k: (i32, i32)) -> Vec2 {
        [self.lo[0] + f64::from(k.0 - 1) * self.cell, self.lo[1] + f64::from(k.1 - 1) * self.cell]
    }

    fn at(&self, i: i32, j: i32) -> &[u32] {
        if i < 0 || j < 0 || i >= self.nx || j >= self.ny { &[] } else { &self.of[(j * self.nx + i) as usize] }
    }

    /// The spot beside one, nearest in height and within `dz` of it.
    fn beside(&self, s: &Spot, (a, b): (i32, i32), dz: f64) -> Option<u32> {
        let near = self.at(s.i + a, s.j + b).iter().copied().filter(|o| (self.spots[*o as usize].z - s.z).abs() <= dz);
        near.min_by(|p, q| (self.spots[*p as usize].z - s.z).abs().total_cmp(&(self.spots[*q as usize].z - s.z).abs()))
    }

    /// Keeps the spots `keep` says of, by their places.
    fn retain(&mut self, keep: &[bool]) {
        let mut new = vec![NONE; self.spots.len()];
        let mut spots = Vec::with_capacity(self.spots.len());
        for (k, s) in self.spots.iter().enumerate() {
            if keep[k] {
                new[k] = spots.len() as u32;
                spots.push(*s);
            }
        }
        for c in &mut self.of {
            c.retain(|k| keep[*k as usize]);
            c.iter_mut().for_each(|k| *k = new[*k as usize]);
        }
        self.spots = spots;
    }
}

/// One floor: cells whose own slopes explain the rise between them.
#[derive(Clone)]
struct Floor {
    spots: Vec<u32>,
    level: u32,
    under: bool,
    /// The floor's plane, when it is one: height, and rise along x and y.
    plane: Option<[f64; 3]>,
    /// Its border's straight pieces, itself on their left, and the floor across each.
    border: Vec<([Vec2; 2], u32)>,
    /// The line each border piece is of.
    lines: Vec<Line>,
    points: Vec<Vec2>,
    heights: Vec<f64>,
    tris: Vec<[u32; 3]>,
    /// The border alone, cut into triangles: its flat top.
    lid: Vec<[u32; 3]>,
    top: f64,
}

/// A level: floors that steps join, as one closed shell.
pub(super) struct Level {
    pub solid: Solid,
    /// Its floors' outlines, planes and tops when every one of them is a plane without a hole.
    pub flat: Option<Vec<(Vec<Vec2>, [f64; 3], f64)>>,
}

#[derive(Default)]
pub(super) struct Fitted {
    pub levels: Vec<Level>,
    pub error_ft: f64,
    pub kept_share: f64,
    pub mended: f64,
    pub poor: Vec<FitTrouble>,
}

/// Fits floors to a model given as triangles counterclockwise seen from the air. `sky`: a floor with nothing over it counts.
/// `within`: only places in this box in plan, and floors between these heights.
pub(super) fn fit_columns(tris: &[[Vec3; 3]], air: Air, sky: bool, within: Option<([Vec2; 2], [f64; 2])>, o: &FitOptions, cell_ft: f64, step: &mut dyn FnMut(f64) -> bool) -> Result<Fitted, SohError> {
    let mut on = |done: f64| if step(done) { Ok(()) } else { Err(crate::given::stopped()) };
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in tris.iter().flatten() {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    if let Some(([a, b], _)) = within {
        for k in 0..2 {
            lo[k] = lo[k].max(a[k]);
            hi[k] = hi[k].min(b[k]);
        }
    }
    let none = || Fitted { poor: vec![FitTrouble::NoFloor], ..Fitted::default() };
    if !(lo[0] < hi[0] && lo[1] < hi[1]) {
        return Ok(none());
    }
    let mut cell = cell_ft;
    while (hi[0] - lo[0]) / cell * ((hi[1] - lo[1]) / cell) > MOST_CELLS {
        cell *= 1.5;
    }
    on(0.0)?;
    // Most models have no use for it.
    let tree = OnceCell::new();
    let round = |p: &Vec3| tree.get_or_init(|| Winding::new(tris.to_vec())).at(p);
    let (mut f, columns, mended, leaks) = spots_of(tris, &round, air, sky, [lo, hi], within.map_or([f64::NEG_INFINITY, f64::INFINITY], |w| w.1), cell, o, &mut on)?;
    on(1.0)?;
    let mut filled = close_holes(&mut f);
    if air == Air::Inside && !leaks.is_empty() {
        filled += mend_floor(&mut f, &round, &leaks, o.headroom_ft, &mut on)?;
    }
    draw_in(&mut f, (o.inset_ft / cell).round() as usize);
    let standable = f.spots.len();
    if standable == 0 {
        return Ok(none());
    }
    on(2.0)?;

    let mut split = false;
    let (mut floors, mut levels);
    loop {
        (floors, levels) = floors_of(&mut f, split);
        if floors.is_empty() {
            return Ok(none());
        }
        // In a turned cell the top is the cell's to say (fit.rs `raise_cell`).
        let tight = tops(&f, &mut floors, levels, o.headroom_ft, within.is_none());
        if split || !tight {
            break;
        }
        split = true;
    }
    smooth(&mut f, &floors);
    on(3.0)?;

    let kept: usize = floors.iter().map(|x| x.spots.len()).sum();
    let (mut floor_ft, mut side_ft) = (o.floor_ft, o.side_ft);
    // The one with the fewest faces so far: a looser one may have more.
    let mut best: Option<(usize, Vec<Level>, Vec<Floor>)> = None;
    let mut turn = 0.0;
    loop {
        let made = shaped(&f, &mut floors, levels, floor_ft, side_ft);
        turn += 1.0;
        on(3.0 + 4.0 * (1.0 - 1.0 / (turn + 1.0)))?;
        let made = match made {
            Ok(x) => x,
            // Too many corners for one floor: with its sides followed less closely there are fewer.
            Err(_) if floor_ft < LOOSEST_FT => {
                floor_ft *= 1.25;
                side_ft = (side_ft * 1.15).min(0.35 * FEET_PER_METER);
                continue;
            }
            Err(_) if best.is_some() => break,
            Err(_) => return Err(SohError::new("this model's floor has too many corners for a walkable space to be fitted to it. Draw where people can walk instead. Nothing was changed.")),
        };
        let faces: usize = made.iter().map(|l| l.solid.faces.len()).max().unwrap_or(0);
        if best.as_ref().is_none_or(|b| faces < b.0) {
            best = Some((faces, made, floors.clone()));
        }
        // Loosened up to 15 cm to come under what nothing is said of, and past it only to come under what the game notes.
        let most = if floor_ft < ROUGH_FT { o.max_faces } else { o.max_faces.max(WALKED_FACES.note) };
        if faces as f64 <= most || floor_ft >= LOOSEST_FT {
            break;
        }
        floor_ft *= 1.25;
        side_ft = (side_ft * 1.15).min(0.35 * FEET_PER_METER);
    }
    let Some((_, out, floors)) = best else { return Ok(none()) };
    let (error_ft, off_share) = errors(&f, &floors, o.floor_ft);
    let kept_share = kept as f64 / standable as f64;
    let mended = mended + filled;
    let mut poor = vec![];
    if kept_share < 0.85 {
        poor.push(FitTrouble::LittleFloor);
    }
    if out.len() > 1 {
        poor.push(FitTrouble::SplitFloors);
    }
    if error_ft > ROUGH_FT || off_share > 0.1 {
        poor.push(FitTrouble::RoughFloor);
    }
    if mended > 0.05 * columns {
        poor.push(FitTrouble::Leaky);
    }
    on(8.0)?;
    Ok(Fitted { levels: out, error_ft, kept_share, mended, poor })
}

/// Steps 1 and 2: the columns, and in each the floors with room over them. Also how many columns met the model, and how many of them it
/// leaked into.
#[allow(clippy::too_many_arguments)]
fn spots_of(tris: &[[Vec3; 3]], round: &dyn Fn(&Vec3) -> f64, air: Air, sky: bool, [lo, hi]: [Vec2; 2], between: [f64; 2], cell: f64, o: &FitOptions, on: &mut On) -> Result<(Field, f64, f64, Vec<Key>), SohError> {
    let count = |k: usize| ((hi[k] - lo[k]) / cell).ceil() as i32 + 2;
    let mut f = Field { lo, cell, nx: count(0), ny: count(1), of: vec![], spots: vec![] };
    let size = (f.nx * f.ny) as usize;
    f.of = vec![vec![]; size];
    let mut met: Vec<Vec<[f64; 2]>> = vec![vec![]; size];
    for (k, t) in tris.iter().enumerate() {
        if k % 4096 == 0 {
            on(0.5 * k as f64 / tris.len() as f64)?;
        }
        let n = cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]));
        let l = length(&n);
        if n[2].abs() < 1e-9 * l || l < 1e-12 {
            continue;
        }
        let span = |k: usize, most: i32| {
            let (a, b) = (t[0][k].min(t[1][k]).min(t[2][k]), t[0][k].max(t[1][k]).max(t[2][k]));
            // Held in range first, so a far corner can't run past a whole number's reach.
            let place = |x: f64| ((x - lo[k]) / cell).clamp(-2.0, f64::from(most) + 2.0);
            (place(a).floor() as i32).max(0)..=(place(b).ceil() as i32 + 1).min(most - 1)
        };
        for j in span(1, f.ny) {
            for i in span(0, f.nx) {
                let p = f.mid(i, j);
                let side = |a: &Vec3, b: &Vec3| (a[0] - p[0]) * (b[1] - p[1]) - (a[1] - p[1]) * (b[0] - p[0]);
                let q = [side(&t[0], &t[1]), side(&t[1], &t[2]), side(&t[2], &t[0])];
                if q.iter().all(|x| *x <= 0.0) || q.iter().all(|x| *x >= 0.0) {
                    met[(j * f.nx + i) as usize].push([t[0][2] - ((p[0] - t[0][0]) * n[0] + (p[1] - t[0][1]) * n[1]) / n[2], n[2] / l]);
                }
            }
        }
    }
    let least = cos(o.max_slope_deg.to_radians());
    let (mut columns, mut mended) = (0.0, 0.0);
    let mut leaks = vec![];
    for (k, c) in met.iter_mut().enumerate() {
        if k % f.nx as usize == 0 {
            on(0.5 + 0.5 * k as f64 / size as f64)?;
        }
        if c.is_empty() {
            continue;
        }
        columns += 1.0;
        c.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let (i, j) = (k as i32 % f.nx, k as i32 / f.nx);
        // In a space the column meets floor, ceiling, floor, ..; through a body underside, top, underside, ..
        let first = air == Air::Inside;
        let whole = c.len() % 2 == 0 && c.iter().enumerate().all(|(m, x)| (x[1] > 0.0) == ((m % 2 == 0) == first));
        mended += f64::from(u8::from(!whole));
        if !whole {
            leaks.push((i, j));
        }
        for m in 0..c.len() {
            let [z, nz] = c[m];
            if nz < least || z < between[0] || z > between[1] {
                continue;
            }
            let top = c.get(m + 1).map_or(f64::INFINITY, |x| x[0]);
            // In a space a floor with nothing over it has lost its ceiling: the winding number says whether that is so.
            if top - z < o.headroom_ft || (top == f64::INFINITY && !sky && air == Air::Round) {
                continue;
            }
            if !whole {
                let p = f.mid(i, j);
                let up = if top.is_finite() { (z + top) / 2.0 } else { z + o.headroom_ft };
                let w = round(&[p[0], p[1], up]);
                if !(if air == Air::Inside { w < -0.5 } else { w < 0.5 }) {
                    continue;
                }
            }
            f.of[k].push(f.spots.len() as u32);
            f.spots.push(Spot { i, j, z, fair: z, top, nz, floor: NONE, under: false });
        }
    }
    Ok((f, columns, mended, leaks))
}

/// Gives a cell without a floor its neighbors' where three of them have one at the same height.
fn close_holes(f: &mut Field) -> f64 {
    let mut filled = 0.0;
    for _ in 0..HOLE_CELLS {
        let mut new: Vec<Spot> = vec![];
        for j in 1..f.ny - 1 {
            for i in 1..f.nx - 1 {
                let round: Vec<u32> = ROUND.iter().flat_map(|(a, b)| f.at(i + a, j + b)).copied().collect();
                let mut here: Vec<f64> = f.at(i, j).iter().map(|k| f.spots[*k as usize].z).collect();
                for k in &round {
                    let z = f.spots[*k as usize].z;
                    if here.iter().any(|h| (h - z).abs() < 2.0) {
                        continue;
                    }
                    let near: Vec<&Spot> = round.iter().map(|k| &f.spots[*k as usize]).filter(|s| (s.z - z).abs() < 1.0).collect();
                    if near.len() >= 3 {
                        let mean = near.iter().map(|s| s.z).sum::<f64>() / near.len() as f64;
                        let nz = near.iter().map(|s| s.nz).fold(1.0, f64::min);
                        new.push(Spot { i, j, z: mean, fair: mean, top: near.iter().map(|s| s.top).fold(f64::INFINITY, f64::min), nz, floor: NONE, under: false });
                        here.push(mean);
                    }
                }
            }
        }
        filled += new.len() as f64;
        for s in new {
            f.of[(s.j * f.nx + s.i) as usize].push(f.spots.len() as u32);
            f.spots.push(s);
        }
    }
    filled
}

/// Lays floor where the model has lost some: columns that leak, with air at a body's height over the floor beside them (the winding number
/// says), so nothing stands there. From the hole's border inward, each cell at the mean of its neighbors.
fn mend_floor(f: &mut Field, at: &dyn Fn(&Vec3) -> f64, leaks: &[Key], headroom: f64, on: &mut On) -> Result<f64, SohError> {
    let mut left: Vec<Key> = leaks.iter().copied().filter(|(i, j)| *i > 0 && *j > 0 && *i < f.nx - 1 && *j < f.ny - 1).collect();
    let (mut filled, all) = (0.0, left.len().max(1) as f64);
    loop {
        on(2.0 - left.len() as f64 / all)?;
        let mut new: Vec<Spot> = vec![];
        left.retain(|&(i, j)| {
            let round: Vec<Spot> = ROUND.iter().flat_map(|(a, b)| f.at(i + a, j + b)).map(|k| f.spots[*k as usize]).collect();
            let free = |s: &&Spot| f.at(i, j).iter().all(|k| (f.spots[*k as usize].z - s.z).abs() >= 2.0);
            let Some(first) = round.iter().find(free) else { return true };
            let near: Vec<&Spot> = round.iter().filter(|s| (s.z - first.z).abs() < 1.0).collect();
            if near.len() < 2 {
                return true;
            }
            let z = near.iter().map(|s| s.z).sum::<f64>() / near.len() as f64;
            let p = f.mid(i, j);
            // Asked once: a place in the rock stays there.
            if [0.25, 0.75].iter().all(|h| at(&[p[0], p[1], z + headroom * h]) < -0.5) {
                let (top, nz) = near.iter().fold((f64::INFINITY, 1.0), |(t, n): (f64, f64), s| (t.min(s.top), n.min(s.nz)));
                new.push(Spot { i, j, z, fair: z, top, nz, floor: NONE, under: false });
            }
            false
        });
        if new.is_empty() {
            return Ok(filled);
        }
        filled += new.len() as f64;
        for s in new {
            f.of[(s.j * f.nx + s.i) as usize].push(f.spots.len() as u32);
            f.spots.push(s);
        }
    }
}

/// Takes the cells along every edge away, a ledge's too, so many times.
fn draw_in(f: &mut Field, times: usize) {
    for _ in 0..times {
        let keep: Vec<bool> = f.spots.iter().map(|s| ROUND.iter().all(|r| f.beside(s, *r, STEP_FT).is_some())).collect();
        f.retain(&keep);
    }
}

/// Step 3: the floors, and how many levels steps join them into. Scraps are left out.
fn floors_of(f: &mut Field, split: bool) -> (Vec<Floor>, u32) {
    // What has another floor over it.
    for c in &f.of {
        for k in c {
            let z = f.spots[*k as usize].z;
            f.spots[*k as usize].under = c.iter().any(|o| f.spots[*o as usize].z > z + 1.0);
        }
    }
    f.spots.iter_mut().for_each(|s| s.floor = NONE);
    let climb = |s: &Spot| f.cell * (1.0 - s.nz * s.nz).max(0.0).sqrt() / s.nz;
    let links: Vec<[u32; 4]> = f
        .spots
        .iter()
        .map(|s| {
            ROUND.map(|r| {
                let Some(o) = f.beside(s, r, 2.0) else { return NONE };
                let t = &f.spots[o as usize];
                let near = (t.z - s.z).abs() <= 0.2 + 1.3 * climb(s).max(climb(t));
                if near && !(split && s.under != t.under) { o } else { NONE }
            })
        })
        .collect();
    let mut floors: Vec<Floor> = vec![];
    for s in 0..f.spots.len() {
        if f.spots[s].floor != NONE {
            continue;
        }
        let id = floors.len() as u32;
        let mut mine = vec![s as u32];
        // One spot a cell, so a ramp that winds over itself is cut where it does.
        let mut cells = std::collections::HashSet::from([(f.spots[s].i, f.spots[s].j)]);
        f.spots[s].floor = id;
        let mut at = 0;
        while at < mine.len() {
            for o in links[mine[at] as usize] {
                if o != NONE && f.spots[o as usize].floor == NONE && cells.insert((f.spots[o as usize].i, f.spots[o as usize].j)) {
                    f.spots[o as usize].floor = id;
                    mine.push(o);
                }
            }
            at += 1;
        }
        let under = f.spots[s].under;
        floors.push(Floor { spots: mine, level: NONE, under, plane: None, border: vec![], lines: vec![], points: vec![], heights: vec![], tris: vec![], lid: vec![], top: 0.0 });
    }
    // Floors with a step between them are one level.
    let mut uf: Vec<u32> = (0..floors.len() as u32).collect();
    fn find(uf: &mut [u32], mut x: u32) -> u32 {
        while uf[x as usize] != x {
            uf[x as usize] = uf[uf[x as usize] as usize];
            x = uf[x as usize];
        }
        x
    }
    let big = |x: &Floor| x.spots.len() >= 4;
    for s in &f.spots {
        for r in ROUND {
            if let Some(o) = f.beside(s, r, STEP_FT) {
                let (a, b) = (s.floor, f.spots[o as usize].floor);
                if big(&floors[a as usize]) && big(&floors[b as usize]) {
                    let (a, b) = (find(&mut uf, a), find(&mut uf, b));
                    uf[a.max(b) as usize] = a.min(b);
                }
            }
        }
    }
    let mut size: HashMap<u32, usize> = HashMap::new();
    for (i, x) in floors.iter().enumerate() {
        *size.entry(find(&mut uf, i as u32)).or_default() += x.spots.len();
    }
    let mut kept: Vec<Floor> = vec![];
    let mut level_of: HashMap<u32, u32> = HashMap::new();
    f.spots.iter_mut().for_each(|s| s.floor = NONE);
    for (i, mut x) in floors.into_iter().enumerate() {
        let root = find(&mut uf, i as u32);
        if !big(&x) || (size[&root] as f64) * f.cell * f.cell < SCRAP_FT2 {
            continue;
        }
        let next = level_of.len() as u32;
        x.level = *level_of.entry(root).or_insert(next);
        x.spots.iter().for_each(|s| f.spots[*s as usize].floor = kept.len() as u32);
        kept.push(x);
    }
    (kept, level_of.len() as u32)
}

/// How high each floor's space goes: 3.2 m over the highest floor of its level, and under any floor above. With `roofed` it stays under the model's
/// highest ceiling over the level too: what stands out of the model is walked space in whatever lies over it, and people there fall through their floor. True when a level can't have one
/// top for all of it.
fn tops(f: &Field, floors: &mut [Floor], levels: u32, headroom: f64, roofed: bool) -> bool {
    let mut tight = false;
    for l in 0..levels {
        let mine = |x: &&Floor| x.level == l;
        let high = floors.iter().filter(mine).flat_map(|x| x.spots.iter()).map(|s| f.spots[*s as usize].z).fold(f64::NEG_INFINITY, f64::max);
        let roof = floors.iter().filter(mine).flat_map(|x| x.spots.iter()).map(|s| f.spots[*s as usize].top).fold(f64::NEG_INFINITY, f64::max);
        let free = (high + MIDDLE_FROM_FT).min(if roofed { roof - UNDER_FT } else { f64::INFINITY });
        // Only what a kept floor stands over holds a top down.
        let covered = |s: &Spot| s.under && f.at(s.i, s.j).iter().any(|o| f.spots[*o as usize].floor != NONE && f.spots[*o as usize].z > s.z + 1.0);
        let low = |x: &Floor| x.spots.iter().map(|s| &f.spots[*s as usize]).filter(|s| covered(s)).map(|s| s.top - UNDER_FT).fold(f64::INFINITY, f64::min);
        let least = floors.iter().filter(mine).map(low).fold(f64::INFINITY, f64::min);
        let one = free.min(least);
        let crowded = one < high + headroom * 0.9;
        tight = tight || crowded;
        for x in floors.iter_mut().filter(|x| x.level == l) {
            let highest = x.spots.iter().map(|s| f.spots[*s as usize].z).fold(f64::NEG_INFINITY, f64::max);
            let own = if !crowded { one } else if x.under { free.min(low(x)) } else { free };
            x.top = own.max(highest + 3.3);
        }
    }
    tight
}

/// A plane through some places: height at `at`, and its rise along x and y.
fn plane_through(at: &Vec2, places: &[Vec3]) -> [f64; 3] {
    let n = places.len() as f64;
    let m: Vec3 = std::array::from_fn(|k| places.iter().map(|p| p[k]).sum::<f64>() / n);
    let (mut a, mut b, mut d, mut e, mut g) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for p in places {
        let [x, y, z] = [p[0] - m[0], p[1] - m[1], p[2] - m[2]];
        a += x * x;
        b += x * y;
        d += y * y;
        e += x * z;
        g += y * z;
    }
    let det = a * d - b * b;
    if det.abs() < 1e-9 * (a + d) * (a + d) {
        return [m[2], 0.0, 0.0];
    }
    let (sx, sy) = ((d * e - b * g) / det, (a * g - b * e) / det);
    [m[2] + sx * (at[0] - m[0]) + sy * (at[1] - m[1]), sx, sy]
}

/// Smooths each floor by itself, and finds those that are planes.
fn smooth(f: &mut Field, floors: &[Floor]) {
    let w = (SMOOTH_FT / f.cell).round().max(1.0) as i32;
    let mut fair: Vec<f64> = f.spots.iter().map(|s| s.z).collect();
    for (id, x) in floors.iter().enumerate() {
        for k in &x.spots {
            let s = &f.spots[*k as usize];
            let mut near = vec![];
            for b in -w..=w {
                for a in -w..=w {
                    if let Some(o) = f.at(s.i + a, s.j + b).iter().find(|o| f.spots[**o as usize].floor == id as u32) {
                        let p = f.mid(s.i + a, s.j + b);
                        near.push([p[0], p[1], f.spots[*o as usize].z]);
                    }
                }
            }
            if near.len() >= 6 {
                fair[*k as usize] = plane_through(&f.mid(s.i, s.j), &near)[0];
            }
        }
    }
    f.spots.iter_mut().zip(fair).for_each(|(s, z)| s.fair = z);
}

type Key = (i32, i32);
/// A line of the border between two places where what lies across it changes, by its first step seen from its lesser end: the same from
/// both its sides.
type Line = (Key, Key);

/// Steps 4 to 6 at some tolerances: outlines, facets, shells.
fn shaped(f: &Field, floors: &mut [Floor], levels: u32, floor_ft: f64, side_ft: f64) -> Result<Vec<Level>, SohError> {
    // Where a simplified border would cross itself, the lines that cross are followed closer, and no others.
    let mut closer: HashMap<Line, i32> = HashMap::new();
    for _ in 0..24 {
        outlines(f, floors, &|l| match closer.get(l) {
            None => side_ft,
            Some(n) if *n <= 3 => side_ft / f64::from(1 << n),
            _ => 0.0,
        });
        let mut crossed: Vec<Line> = floors.iter().flat_map(crossing).filter(|l| closer.get(l).is_none_or(|n| *n <= 3)).collect();
        crossed.sort_unstable();
        crossed.dedup();
        if crossed.is_empty() {
            break;
        }
        crossed.into_iter().for_each(|l| *closer.entry(l).or_default() += 1);
    }
    for x in floors.iter_mut() {
        let mine: Vec<Vec3> = x.spots.iter().map(|k| &f.spots[*k as usize]).map(|s| f.mid(s.i, s.j)).zip(x.spots.iter()).map(|(p, k)| [p[0], p[1], f.spots[*k as usize].z]).collect();
        let mut p = plane_through(&[0.0, 0.0], &mine);
        if p[1].abs() < 1e-5 && p[2].abs() < 1e-5 {
            // Level: the height most of it has.
            let mut z: Vec<f64> = mine.iter().map(|q| q[2]).collect();
            z.sort_by(f64::total_cmp);
            p = [z[z.len() / 2], 0.0, 0.0];
        }
        x.plane = mine.iter().all(|q| (p[0] + p[1] * q[0] + p[2] * q[1] - q[2]).abs() < 0.015).then_some(p);
        put_points(f, x);
    }
    // Where floors of one level nearly meet at a corner, they meet.
    let mut at: HashMap<[u64; 2], Vec<(usize, usize)>> = HashMap::new();
    for (i, x) in floors.iter().enumerate() {
        for (k, p) in x.points.iter().enumerate() {
            at.entry([p[0].to_bits(), p[1].to_bits()]).or_default().push((i, k));
        }
    }
    let mut meet: Vec<Vec<(usize, usize)>> = at.into_values().filter(|l| l.len() > 1).collect();
    meet.sort();
    for l in meet {
        let mut l = l;
        l.sort_by(|a, b| floors[a.0].heights[a.1].total_cmp(&floors[b.0].heights[b.1]));
        let mut from = 0;
        for k in 1..=l.len() {
            let z = |m: usize| floors[l[m].0].heights[l[m].1];
            if k < l.len() && z(k) - z(from) < MEET_FT && floors[l[k].0].level == floors[l[from].0].level {
                continue;
            }
            let run = &l[from..k];
            // A plane keeps its own height; others come to it.
            let own = run.iter().find(|x| floors[x.0].plane.is_some());
            let mean = own.map_or_else(|| run.iter().map(|x| floors[x.0].heights[x.1]).sum::<f64>() / run.len() as f64, |x| floors[x.0].heights[x.1]);
            if run.len() > 1 {
                for (i, k) in run {
                    if floors[*i].plane.is_none() {
                        floors[*i].heights[*k] = mean;
                    }
                }
            }
            from = k;
        }
    }
    for x in floors.iter_mut() {
        facets(f, x, floor_ft)?;
    }
    (0..levels).map(|l| raised(floors, l)).collect()
}

/// Step 4: every floor's border along the grid, cut where what lies across it changes, and each piece simplified once for both sides.
fn outlines(f: &Field, floors: &mut [Floor], by: &dyn Fn(&Line) -> f64) {
    let mut arcs: HashMap<Vec<Key>, Vec<Key>> = HashMap::new();
    for (id, x) in floors.iter_mut().enumerate() {
        x.border.clear();
        x.lines.clear();
        let id = id as u32;
        let mut edges: Vec<(Key, Key, u32)> = vec![];
        for k in &x.spots {
            let s = &f.spots[*k as usize];
            for (r, (a, b)) in ROUND.iter().enumerate() {
                if f.at(s.i + a, s.j + b).iter().any(|o| f.spots[*o as usize].floor == id) {
                    continue;
                }
                let side = f.beside(s, (*a, *b), STEP_FT).map_or(NONE, |o| f.spots[o as usize].floor);
                let c = [(1, 0), (1, 1), (0, 1), (0, 0)].map(|(p, q)| (s.i + p, s.j + q));
                edges.push((c[r], c[(r + 1) % 4], side));
            }
        }
        let mut from: HashMap<Key, Vec<usize>> = HashMap::new();
        edges.iter().enumerate().for_each(|(i, e)| from.entry(e.0).or_default().push(i));
        let mut done = vec![false; edges.len()];
        for s in 0..edges.len() {
            let (mut ring, mut e) = (vec![], s);
            while !done[e] {
                done[e] = true;
                ring.push(e);
                let (a, b, _) = edges[e];
                let way = (b.0 - a.0, b.1 - a.1);
                let next = from[&b].iter().copied().filter(|i| !done[*i]);
                // Where two cells touch at a corner alone, each keeps its own side: the turn to the left.
                let turn = |i: &usize| {
                    let (p, q, _) = edges[*i];
                    way.0 * (q.1 - p.1) - way.1 * (q.0 - p.0)
                };
                let Some(n) = next.max_by_key(turn) else { break };
                e = n;
            }
            if ring.len() < 4 {
                continue;
            }
            let n = ring.len();
            let mut fixed: Vec<bool> = (0..n).map(|i| edges[ring[i]].2 != edges[ring[(i + n - 1) % n]].2).collect();
            if !fixed.contains(&true) {
                // Nothing changes along it: its least corner and the one farthest from that, the same from both sides.
                let least = (0..n).min_by_key(|i| edges[ring[*i]].0).unwrap_or(0);
                let far = |i: &usize| {
                    let (p, q) = (edges[ring[*i]].0, edges[ring[least]].0);
                    ((p.0 - q.0).pow(2) + (p.1 - q.1).pow(2), p)
                };
                fixed[least] = true;
                fixed[(0..n).max_by_key(far).unwrap_or(0)] = true;
            }
            let start = fixed.iter().position(|x| *x).unwrap_or(0);
            let mut run: Vec<Key> = vec![];
            for i in 0..=n {
                let k = ring[(start + i) % n];
                if fixed[(start + i) % n] && !run.is_empty() {
                    run.push(edges[k].0);
                    let side = edges[ring[(start + i + n - 1) % n]].2;
                    let back: Vec<Key> = run.iter().rev().copied().collect();
                    let name = (run[0], run[1]).min((back[0], back[1]));
                    let line = arcs.get(&back).map(|l| l.iter().rev().copied().collect()).unwrap_or_else(|| {
                        let l = simpler(f, &run, by(&name));
                        arcs.insert(run.clone(), l.clone());
                        l
                    });
                    x.border.extend(line.windows(2).map(|w| ([f.corner(w[0]), f.corner(w[1])], side)));
                    x.lines.resize(x.border.len(), name);
                    run.clear();
                }
                run.push(edges[k].0);
            }
        }
    }
}

/// A line of grid corners with those left out that are within `by` of what is left (Douglas and Peucker).
fn simpler(f: &Field, line: &[Key], by: f64) -> Vec<Key> {
    let (a, b) = (f.corner(line[0]), f.corner(line[line.len() - 1]));
    let l = hypot2(b[0] - a[0], b[1] - a[1]);
    let off = |k: &Key| {
        let p = f.corner(*k);
        if l > 1e-9 { ((b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])).abs() / l } else { hypot2(p[0] - a[0], p[1] - a[1]) }
    };
    let (mut far, mut most) = (0, 1e-6);
    for (i, k) in line.iter().enumerate().take(line.len().saturating_sub(1)).skip(1) {
        if off(k) > most {
            (far, most) = (i, off(k));
        }
    }
    if far == 0 || most <= by {
        return vec![line[0], line[line.len() - 1]];
    }
    let mut out = simpler(f, &line[..=far], by);
    out.pop();
    out.extend(simpler(f, &line[far..], by));
    out
}

/// The lines of a floor's border that cross one another or lie on one another; all of them when it holds no area.
fn crossing(x: &Floor) -> Vec<Line> {
    let turn = |a: &Vec2, b: &Vec2, c: &Vec2| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let area: f64 = x.border.iter().map(|([a, b], _)| a[0] * b[1] - b[0] * a[1]).sum();
    if area <= 0.0 {
        return x.lines.clone();
    }
    let mut out = vec![];
    for (i, ([a, b], _)) in x.border.iter().enumerate() {
        for (j, ([c, d], _)) in x.border.iter().enumerate().skip(i + 1) {
            let crossed = turn(a, b, c) * turn(a, b, d) < 0.0 && turn(c, d, a) * turn(c, d, b) < 0.0;
            if crossed || (a == d && b == c) || (a == c && b == d) {
                out.extend([x.lines[i], x.lines[j]]);
            }
        }
    }
    out
}

/// A floor's border corners as points, each with its height.
fn put_points(f: &Field, x: &mut Floor) {
    (x.points, x.heights) = (vec![], vec![]);
    let mut seen = std::collections::HashSet::new();
    for ([a, _], _) in &x.border {
        if !seen.insert([a[0].to_bits(), a[1].to_bits()]) {
            continue;
        }
        x.points.push(*a);
        x.heights.push(match x.plane {
            Some(p) => p[0] + p[1] * a[0] + p[2] * a[1],
            None => height_near(f, &x.spots, a),
        });
    }
}

/// A floor's height at a place, by a plane through the cells nearest it.
fn height_near(f: &Field, spots: &[u32], a: &Vec2) -> f64 {
    let mut near: Vec<(f64, Vec3)> = spots
        .iter()
        .map(|k| {
            let s = &f.spots[*k as usize];
            let p = f.mid(s.i, s.j);
            (hypot2(p[0] - a[0], p[1] - a[1]), [p[0], p[1], s.fair])
        })
        .collect();
    let k = 6.min(near.len());
    if near.len() > k {
        near.select_nth_unstable_by(k, |p, q| p.0.total_cmp(&q.0));
    }
    plane_through(a, &near[..k].iter().map(|p| p.1).collect::<Vec<_>>())[0]
}

/// The triangles of some points inside a border.
fn cut(points: &[Vec2], border: &[([Vec2; 2], u32)]) -> Result<Vec<[u32; 3]>, SohError> {
    let place: HashMap<[u64; 2], u32> = points.iter().enumerate().map(|(i, p)| ([p[0].to_bits(), p[1].to_bits()], i as u32)).collect();
    let of = |p: &Vec2| place.get(&[p[0].to_bits(), p[1].to_bits()]).copied().unwrap_or(0);
    let segments: Vec<[u32; 2]> = border.iter().map(|([a, b], _)| [of(a), of(b)]).collect();
    let t = triangulate(points, &segments, "the walked floor")?;
    let keep = |t: &[u32; 3]| {
        let c = t.map(|i| points[i as usize]);
        area_twice(&c) > 1e-7 && inside(&[(c[0][0] + c[1][0] + c[2][0]) / 3.0, (c[0][1] + c[1][1] + c[2][1]) / 3.0], points, &segments)
    };
    Ok(t.tris.into_iter().filter(keep).collect())
}

/// How far the facets of a floor are from its cells' heights, by `height`: told of every cell some facet covers.
fn each_error(f: &Field, x: &Floor, height: &dyn Fn(&Spot) -> f64, tell: &mut dyn FnMut(u32, f64)) {
    let of: HashMap<Key, u32> = x.spots.iter().map(|k| ((f.spots[*k as usize].i, f.spots[*k as usize].j), *k)).collect();
    for t in &x.tris {
        let c = t.map(|i| x.points[i as usize]);
        let z = t.map(|i| x.heights[i as usize]);
        let area = area_twice(&c);
        let range = |k: usize| {
            let place = |v: f64| ((v - f.lo[k]) / f.cell).floor() as i32;
            place(c[0][k].min(c[1][k]).min(c[2][k]))..=place(c[0][k].max(c[1][k]).max(c[2][k])) + 2
        };
        for j in range(1) {
            for i in range(0) {
                let Some(k) = of.get(&(i, j)) else { continue };
                let p = f.mid(i, j);
                let w = [area_twice(&[c[1], c[2], p]) / area, area_twice(&[c[2], c[0], p]) / area, area_twice(&[c[0], c[1], p]) / area];
                if w.iter().all(|w| *w >= -1e-9) {
                    tell(*k, (w[0] * z[0] + w[1] * z[1] + w[2] * z[2] - height(&f.spots[*k as usize])).abs());
                }
            }
        }
    }
}

/// Step 5: a floor's facets, the farthest cell added as a corner until every one is within `by`.
fn facets(f: &Field, x: &mut Floor, by: f64) -> Result<(), SohError> {
    x.lid = cut(&x.points, &x.border)?;
    x.tris = x.lid.clone();
    if x.plane.is_some() {
        return Ok(());
    }
    // Enough for any floor that is asked for; the tolerance is loosened long before.
    let first = x.points.len();
    let most = (first + 400).min(MAX_CDT_POINTS);
    while x.points.len() < most {
        let mut worst = (by, NONE);
        each_error(f, x, &|s| s.fair, &mut |k, e| {
            if e > worst.0 || (e == worst.0 && k < worst.1) {
                worst = (e, k);
            }
        });
        let Some(s) = f.spots.get(worst.1 as usize) else { break };
        let at = f.mid(s.i, s.j);
        // Along a wall the floor bends at the wall itself: a corner a hair inside would leave a sliver there. A floor that bends one way
        // alone, as a lying tube's does, bends at both walls its line runs to, and nowhere between them.
        let mut walls: Vec<(usize, Vec2)> = match beside_wall(x, &at, f.cell) {
            Some((k, q)) => {
                let [a, b] = x.border[k].0;
                [Some((k, q)), wall_on(x, Some(k), &q, &[a[1] - b[1], b[0] - a[0]], f.cell)].into_iter().flatten().collect()
            }
            None => {
                let long = |b: &([Vec2; 2], u32)| [b.0[1][0] - b.0[0][0], b.0[1][1] - b.0[0][1]];
                let way = x.border.iter().map(long).max_by(|p, q| hypot2(p[0], p[1]).total_cmp(&hypot2(q[0], q[1]))).unwrap_or([1.0, 0.0]);
                let both = [way, [-way[0], -way[1]]].map(|w| wall_on(x, None, &at, &w, f.cell));
                let level = |w: &(usize, Vec2)| (height_near(f, &x.spots, &w.1) - s.fair).abs() < by / 4.0;
                if both.iter().all(|w| w.as_ref().is_some_and(level)) { both.into_iter().flatten().collect() } else { vec![] }
            }
        };
        if walls.is_empty() {
            x.points.push(at);
            x.heights.push(s.fair);
        }
        walls.sort_by_key(|w| std::cmp::Reverse(w.0));
        for (k, q) in walls {
            let ([a, b], side) = x.border[k];
            x.heights.push(height_near(f, &x.spots, &q));
            x.points.push(q);
            x.border[k].0 = [a, q];
            x.border.insert(k + 1, ([q, b], side));
            x.lines.insert(k + 1, x.lines[k]);
        }
        x.tris = cut(&x.points, &x.border)?;
    }
    // Corners that later ones made needless go again.
    let worst = |x: &Floor| {
        let mut most = 0.0_f64;
        each_error(f, x, &|s| s.fair, &mut |_, e| most = most.max(e));
        most
    };
    let by = by.max(worst(x));
    let mut i = first;
    while i < x.points.len() {
        let mut less = x.clone();
        let q = less.points.remove(i);
        less.heights.remove(i);
        if let Some(k) = less.border.iter().position(|b| b.0[1] == q) {
            let Some(next) = less.border.iter().position(|b| b.0[0] == q) else { break };
            less.border[k].0[1] = less.border[next].0[1];
            less.border.remove(next);
            less.lines.remove(next);
        }
        less.tris = cut(&less.points, &less.border)?;
        if worst(&less) <= by { *x = less } else { i += 1 }
    }
    // The top has the border's corners alone.
    let rim: Vec<Vec2> = x.border.iter().map(|b| b.0[0]).collect();
    if x.points.iter().skip(first).any(|p| rim.contains(p)) {
        let lid = cut(&rim, &x.border)?;
        let place = |i: u32| x.points.iter().position(|p| *p == rim[i as usize]).map_or(0, |k| k as u32);
        x.lid = lid.iter().map(|t| t.map(place)).collect();
    }
    Ok(())
}

/// The border piece with nothing beyond that a place is right beside, and the place on it.
fn beside_wall(x: &Floor, at: &Vec2, cell: f64) -> Option<(usize, Vec2)> {
    let near = |(k, ([a, b], side)): (usize, &([Vec2; 2], u32))| {
        let (d, l) = ([b[0] - a[0], b[1] - a[1]], hypot2(b[0] - a[0], b[1] - a[1]));
        let t = ((at[0] - a[0]) * d[0] + (at[1] - a[1]) * d[1]) / (l * l);
        let q = [a[0] + d[0] * t, a[1] + d[1] * t];
        let off = hypot2(q[0] - at[0], q[1] - at[1]);
        (*side == NONE && t * l > 2.0 * cell && (1.0 - t) * l > 2.0 * cell && off < 1.5 * cell).then_some((off, k, q))
    };
    x.border.iter().enumerate().filter_map(near).min_by(|p, q| p.0.total_cmp(&q.0)).map(|n| (n.1, n.2))
}

/// The first border on the way from a place on the floor, and where, when that is a wall and not near one of its ends. `from`: the border the
/// place is on.
fn wall_on(x: &Floor, from: Option<usize>, q: &Vec2, way: &Vec2, cell: f64) -> Option<(usize, Vec2)> {
    let l = hypot2(way[0], way[1]);
    let way = [way[0] / l, way[1] / l];
    let meets = |(j, ([c, d], side)): (usize, &([Vec2; 2], u32))| {
        let e = [d[0] - c[0], d[1] - c[1]];
        let det = way[0] * e[1] - way[1] * e[0];
        let r = [c[0] - q[0], c[1] - q[1]];
        let (far, t) = ((r[0] * e[1] - r[1] * e[0]) / det, (r[0] * way[1] - r[1] * way[0]) / det);
        (Some(j) != from && (0.0..=1.0).contains(&t) && far > 0.0).then(|| (far, j, [c[0] + e[0] * t, c[1] + e[1] * t], *side, t * hypot2(e[0], e[1]), (1.0 - t) * hypot2(e[0], e[1])))
    };
    let (_, j, p, side, before, after) = x.border.iter().enumerate().filter_map(meets).min_by(|p, q| p.0.total_cmp(&q.0))?;
    (side == NONE && before > 2.0 * cell && after > 2.0 * cell).then_some((j, p))
}

/// The farthest a floor is from the model's own, and the share of cells past `by`.
fn errors(f: &Field, floors: &[Floor], by: f64) -> (f64, f64) {
    let (mut most, mut off, mut all) = (0.0_f64, 0.0, 0.0);
    for x in floors {
        each_error(f, x, &|s| s.z, &mut |_, e| {
            most = most.max(e);
            off += f64::from(u8::from(e > by));
            all += 1.0;
        });
    }
    (most, if all > 0.0 { off / all } else { 0.0 })
}

/// Step 6: a level's shell. Floors below, a flat top, upright sides, and between floors only what one has and the other hasn't.
fn raised(floors: &[Floor], level: u32) -> Result<Level, SohError> {
    let mut b = Build::default();
    let mine: Vec<&Floor> = floors.iter().filter(|x| x.level == level).collect();
    let height = |x: &Floor, p: &Vec2| x.points.iter().position(|q| q == p).map_or(0.0, |k| x.heights[k]);
    for x in &mine {
        for t in &x.tris {
            let [p, q, r] = t.map(|i| [x.points[i as usize][0], x.points[i as usize][1], x.heights[i as usize]]);
            b.add(&[r, q, p]);
        }
        for t in &x.lid {
            b.add(&t.map(|i| [x.points[i as usize][0], x.points[i as usize][1], x.top]));
        }
        for ([p, q], side) in &x.border {
            let (zp, zq) = (height(x, p), height(x, q));
            // Joined only where the other floor's border runs back along this one.
            let over = floors.get(*side as usize).filter(|o| o.level == level && o.border.iter().any(|(s, _)| s[0] == *q && s[1] == *p));
            let mut wall = |a: [f64; 2], c: [f64; 2]| {
                // From the heights `a` at both ends up to `c`, where that is up.
                let (dp, dq) = (c[0] - a[0], c[1] - a[1]);
                let at = |p: &Vec2, z: f64| [p[0], p[1], z];
                if dp <= 1e-6 && dq <= 1e-6 {
                    return;
                }
                if dp >= -1e-6 && dq >= -1e-6 {
                    b.add(&[at(p, a[0]), at(q, a[1]), at(q, c[1].max(a[1])), at(p, c[0].max(a[0]))]);
                    return;
                }
                let t = dp / (dp - dq);
                let m = [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t, a[0] + (a[1] - a[0]) * t];
                if dp > 0.0 {
                    b.add(&[at(p, a[0]), m, at(p, c[0])]);
                } else {
                    b.add(&[m, at(q, a[1]), at(q, c[1])]);
                }
            };
            match over {
                None => wall([zp, zq], [x.top; 2]),
                Some(o) => {
                    wall([zp, zq], [height(o, p), height(o, q)]);
                    wall([o.top; 2], [x.top; 2]);
                }
            }
        }
    }
    let flat = mine
        .iter()
        .map(|x| {
            let mut ring: Vec<Vec2> = vec![x.border.first()?.0[0]];
            while ring.len() <= x.border.len() {
                let next = x.border.iter().find(|s| Some(&s.0[0]) == ring.last())?.0[1];
                if next == ring[0] {
                    break;
                }
                ring.push(next);
            }
            // One loop, or a hole would be lost.
            (ring.len() == x.border.len()).then_some((ring, x.plane?, x.top))
        })
        .collect();
    Ok(Level { solid: b.done().tidy()?, flat })
}
