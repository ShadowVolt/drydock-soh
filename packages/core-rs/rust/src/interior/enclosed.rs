// SPDX-License-Identifier: MIT
//! A closed space that several parts enclose, as the pieces of a room: the floors in it, straight up to where the ceiling comes down. read.rs `propose_room` asks for it where the faces
//! over and under a place, drawn on, would leave the space.
//!
//! **What encloses it needn't be closed itself.** The space is taken as heights over a grid of places, each up and down to the nearest face, and made one closed solid of those. Its floors are
//! found and laid as those in a hull part are (stand.rs), so people stand on the floor there is, and the space ends where there is no room over their heads.
//!
//! **It goes near the walls** (`LEAST_SET_IN_FT`), nearer than people get: a hull stops them on their way, and a space that ended before that would let them out of it.
//!
//! **Its top** is a net on the floor's own corners, with as many more as pay for themselves in height. Every corner is lowered until nothing of the net is over the ceiling.

use super::costs::WALKED_FACES;
use super::fit::FIT_DEFAULTS;
use super::shape::{LEAST_SET_IN_FT, MIDDLE_FT};
use super::stand::{floors_in, long_way};
use crate::build::shapes::faces_from_polygons;
use crate::companion::{Ceiling, Corner, Piece, Slope};
use crate::format::errors::SohError;
use crate::geometry::walls::{skin_of_faces, skin_segment_hits, Skin};
use crate::js::jsmath::hypot2;
use crate::mesh::Mesh;
use crate::model::transform::transform_faces;
use crate::vec3::{box_of, cross2, Vec2, Vec3};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

/// A cell of the grid, by its number each way.
pub(super) type Cell = [i32; 2];

/// More places than this one way, and only every second one is taken, or every third.
const MOST_PLACES: i32 = 80;
/// The least heights over a floor that are asked for, one after the other: a lower one only where nobody could stand otherwise, or hardly anywhere.
const HEADS_FT: [f64; 4] = [FIT_DEFAULTS.headroom_ft, 5.0, 4.0, 3.6];
/// How much more floor a lower room has to give than a higher one, and how much of the space one floor may have to look no further.
const MUCH_MORE: f64 = 1.25;
const NEARLY_ALL: f64 = 0.8;
/// How far under the ceiling the space ends. Over a floor with just room to stand it is higher than anybody's middle gets by a jump.
const UNDER_FT: f64 = 0.4;
/// And how far over the floor it begins, so that it doesn't go through that by a hair.
const OVER_FLOOR_FT: f64 = 0.02;
/// A floor under this share of the largest, or under this many square feet, is a scrap: a room is where people go, and not every ledge that one could stand on.
const SCRAP: f64 = 0.2;
const SCRAP_FT2: f64 = 12.0;
/// Places along and across a floor at which its net is held to the floor and the ceiling.
const ALONG: usize = 48;
const ACROSS: usize = 16;
/// Another line of the net has to give the space this much more, as a share.
const WORTH: f64 = 0.03;
/// Corners off a plane by less than this lie in it.
const FLAT_FT: f64 = 2e-3;

/// More floors than this, or more pieces in all, and nobody could work with them; and of what one can stand on there at least so much has to be in them.
const MOST_FLOORS: usize = 3;
const MOST_PIECES: usize = 40;
const LEAST_KEPT: f64 = 0.6;

/// The space as pieces. `from`: the cell somebody asked about; `place`: where a cell is, in the frame of the pieces; `heights`: the floor and the ceiling there. Empty where nobody could stand, and where
/// too many pieces would come of it or they would leave too much out.
pub(super) fn pieces_in(cells: &BTreeSet<Cell>, from: Cell, place: &dyn Fn(Cell) -> Vec2, heights: &dyn Fn(Cell) -> Option<Vec2>) -> Result<Vec<Piece>, SohError> {
    let Some((space, plan_ft2)) = solid(cells, from, place, heights)? else { return Ok(vec![]) };
    let Some(b) = box_of(space.shape.pos.view().iter()) else { return Ok(vec![]) };
    // The floors go along x there.
    let [c, s] = way_along(&space);
    let to = [c, s, 0.0, 0.0, -s, c, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
    let turned = transform_faces(&space, &to)?;
    let Some(skin) = skin_of_faces(&turned) else { return Ok(vec![]) };
    // Where somebody asked, on the floor under that place.
    let [x, y] = place(from);
    let asked = [c * x + s * y, c * y - s * x, heights(from).map_or(0.0, |h| h[0])];
    let mut best: Option<(f64, f64, usize, Vec<Net>)> = None;
    for head in HEADS_FT {
        // One floor that is most of what there is can't get better by less room over people's heads.
        if best.as_ref().is_some_and(|b| b.2 == 1 && b.0 > NEARLY_ALL * plan_ft2) {
            break;
        }
        let (l, all, parts) = reached(floors_in(&turned, LEAST_SET_IN_FT, head)?, &asked);
        let area = l.iter().map(Net::area).sum::<f64>();
        // People walk on through a waist where they can't stand upright: a lower room goes before one that ends there, or falls apart.
        let better = |b: &(f64, f64, usize, Vec<Net>)| area > MUCH_MORE * b.0 || (parts < b.2 && area > 0.9 * b.0);
        if area > SCRAP_FT2 && best.as_ref().is_none_or(better) {
            best = Some((area, all, parts, l));
        }
    }
    let ends = [b.min[2] - 1.0, b.max[2] + 1.0];
    let size = box_of(turned.shape.pos.view().iter()).map_or([0.0; 2], |b| [b.max[0] - b.min[0], b.max[1] - b.min[1]]);
    // A net of floors as pieces, and how much of the floor they have.
    let drawn = |floors: &[Net]| -> (Vec<Piece>, f64) {
        let (mut out, mut kept) = (vec![], 0.0);
        for n in floors {
            let l = facets(n, &skin, ends);
            kept += if l.is_empty() { 0.0 } else { n.area() };
            for (ring, floor, top) in l {
                let back = |p: &Vec3| [c * p[0] - s * p[1], s * p[0] + c * p[1]];
                let at: Vec<Vec2> = ring.iter().map(back).collect();
                let plane = |z: &[f64]| slope_of(&at, z);
                let outline = at.iter().map(|at| Corner { at: *at, bulge: None }).collect();
                out.push(Piece { id: format!("p{}", out.len() + 1).into(), outline, floor: plane(&floor), ceiling: Ceiling::Slope(plane(&top)) });
            }
        }
        (out, kept)
    };
    let mut found = vec![];
    if let Some((_, all, _, mut floors)) = best {
        let most = floors.iter().map(Net::area).fold(0.0, f64::max);
        floors.retain(|n| n.area() > (SCRAP * most).max(SCRAP_FT2));
        let (out, kept) = drawn(&floors);
        if floors.len() <= MOST_FLOORS && out.len() <= MOST_PIECES && kept >= LEAST_KEPT * all {
            found = out;
        }
    }
    // Floors laid each by itself may end short of one another, where the hull changes from one shape to another. Then one that is followed from the place that was asked for goes before them.
    let mut has = linked(&found, &[x, y]);
    for head in HEADS_FT {
        // Nothing can be so much more than what has nearly all of it.
        if MUCH_MORE * has >= plan_ft2 {
            break;
        }
        let Some(n) = along_floor(&skin, size, ends, &asked, head) else { continue };
        let (out, _) = drawn(&[n]);
        let area = linked(&out, &[x, y]);
        if out.len() <= MOST_PIECES && area > SCRAP_FT2 && area > if found.is_empty() { 0.0 } else { MUCH_MORE * has } {
            (found, has) = (out, area);
        }
    }
    Ok(found)
}

/// How much floor people get at from a place, over pieces that touch along a side or lie over each other.
fn linked(pieces: &[Piece], from: &Vec2) -> f64 {
    const LEAST_SIDE_FT: f64 = 1.0;
    let l: Vec<Vec<Vec2>> = pieces.iter().map(|p| p.outline.iter().map(|c| c.at).collect()).collect();
    let area = |i: usize| crate::vec3::area_twice(&l[i]).abs() / 2.0;
    let inside = |p: &Vec2, i: usize| crate::build::hull::kernel::inside2(p, &l[i]);
    let level = |i: usize, k: usize, p: &Vec2| (super::shape::floor_at(&pieces[i].floor, p) - super::shape::floor_at(&pieces[k].floor, p)).abs() < 0.5 * crate::format::units::FEET_PER_METER;
    let touch = |i: usize, k: usize| match super::raise::common_side(&l[i], &l[k]) {
        Some([a, b]) => hypot2(a[0] - b[0], a[1] - b[1]) > LEAST_SIDE_FT.min(0.5 * area(i).min(area(k)).sqrt()) && level(i, k, &a) && level(i, k, &b),
        None => l[i].iter().any(|p| inside(p, k) && level(i, k, p)) || l[k].iter().any(|p| inside(p, i) && level(i, k, p)),
    };
    let Some(first) = (0..l.len()).find(|i| inside(from, *i)).or_else(|| (0..l.len()).max_by(|a, b| area(*a).total_cmp(&area(*b)))) else { return 0.0 };
    let mut there = vec![first];
    let mut i = 0;
    while i < there.len() {
        let more: Vec<usize> = (0..l.len()).filter(|k| !there.contains(k) && touch(there[i], *k)).collect();
        there.extend(more);
        i += 1;
    }
    there.into_iter().map(area).sum()
}

/// One section of a floor: where it lies along x, its two edges, and its heights from the one to the other.
struct Across {
    x: f64,
    y: Vec2,
    floor: Vec<Vec2>,
}

impl Across {
    fn height(&self, y: f64) -> f64 {
        self.floor.iter().min_by(|a, b| (a[0] - y).abs().total_cmp(&(b[0] - y).abs())).map_or(0.0, |p| p[1])
    }
}

/// The floor under a place, followed both ways along x: a strip that hangs together, as wide in each section as people have room of `head` over them and no wall or steep side in their way.
fn along_floor(skin: &Skin, size: Vec2, ends: Vec2, from: &Vec3, head: f64) -> Option<Net> {
    /// Places so far apart across it and along it, and in a large space no more of them than this; the steepest it may go, and what a small ledge adds.
    const DY: f64 = 0.25;
    const DX: f64 = 1.0;
    const MOST_ALONG: f64 = 60.0;
    const MOST_OVER: f64 = 80.0;
    const STEEP: f64 = 1.0;
    const LEDGE_FT: f64 = 0.3;
    const LONGEST: usize = 2000;
    const MOST_ROWS: usize = 9;
    let step = [(size[0] / MOST_ALONG).max(DX), (size[1] / MOST_OVER).max(DY)];
    let at = |x: f64, y: f64, near: f64, by: f64| -> Option<f64> {
        // From as high as people's knees, so that a floor that goes up is seen.
        let [low, high] = met(skin, [x, y], near + 1.5, ends)?;
        ((low - near).abs() <= by && high - low >= head).then_some(low)
    };
    let across = |x: f64, y: f64, near: f64, by: f64| -> Option<Across> {
        let first = at(x, y, near, by)?;
        let mut floor = VecDeque::from([[y, first]]);
        for way in [-1.0, 1.0] {
            let mut last = [y, first];
            while floor.len() < LONGEST {
                let y = last[0] + way * step[1];
                let Some(z) = at(x, y, last[1], STEEP * step[1] + LEDGE_FT) else { break };
                last = [y, z];
                if way < 0.0 { floor.push_front(last) } else { floor.push_back(last) }
            }
        }
        let y = [floor.front()?[0] + LEAST_SET_IN_FT, floor.back()?[0] - LEAST_SET_IN_FT];
        (y[1] - y[0] >= 1.0).then(|| Across { x, y, floor: floor.into_iter().collect() })
    };
    // Over the middle of the last section. Where there is none, or much less than there was, nearer to its edges too: the widest.
    let next = |s: &Across, x: f64| -> Option<Across> {
        const AS_WIDE: f64 = 0.75;
        let by = STEEP * (x - s.x).abs() + LEDGE_FT;
        let over = |t: f64| {
            let y = s.y[0] + (s.y[1] - s.y[0]) * t;
            across(x, y, s.height(y), by).filter(|n| n.y[1].min(s.y[1]) - n.y[0].max(s.y[0]) >= 1.0)
        };
        let wide = |n: &Across| n.y[1] - n.y[0];
        let middle = over(0.5);
        if middle.as_ref().is_some_and(|n| wide(n) >= AS_WIDE * wide(s)) {
            return middle;
        }
        middle.into_iter().chain([0.35, 0.65, 0.2, 0.8].into_iter().filter_map(over)).max_by(|a, b| wide(a).total_cmp(&wide(b)))
    };
    let mut l = VecDeque::from([across(from[0], from[1], from[2], LEDGE_FT)?]);
    for way in [-1.0, 1.0] {
        while l.len() < LONGEST {
            let s = if way < 0.0 { l.front()? } else { l.back()? };
            // Up to where it ends, by smaller and smaller steps.
            let Some(n) = [1.0, 0.5, 0.25].iter().find_map(|d| next(s, s.x + way * d * step[0])) else { break };
            if way < 0.0 { l.push_front(n) } else { l.push_back(n) }
        }
    }
    let l: Vec<Across> = l.into_iter().collect();
    let (x0, x1) = (l.first()?.x + LEAST_SET_IN_FT, l.last()?.x - LEAST_SET_IN_FT);
    let l: Vec<&Across> = l.iter().filter(|s| (x0..=x1).contains(&s.x)).collect();
    if l.len() < 3 {
        return None;
    }
    // Between as few sections as show how it goes.
    let part = |i: usize, j: usize, k: usize| { let t = (l[k].x - l[i].x) / (l[j].x - l[i].x); move |a: f64, b: f64| a + (b - a) * t };
    let middle = |k: usize| l[k].height((l[k].y[0] + l[k].y[1]) / 2.0);
    let mut rows: Vec<usize> = vec![];
    for off in [0.4, 0.8, 1.5, 3.0, 6.0, f64::INFINITY] {
        let holds = |i: usize, j: usize| (i + 1..j).all(|k| {
            let on = part(i, j, k);
            (0..2).all(|e| (on(l[i].y[e], l[j].y[e]) - l[k].y[e]).abs() <= off) && (on(middle(i), middle(j)) - middle(k)).abs() <= off
        });
        rows = vec![0];
        while let Some(i) = rows.last().copied().filter(|i| *i + 1 < l.len()) {
            rows.push((i + 1..l.len()).rev().find(|j| holds(i, *j)).unwrap_or(i + 1));
        }
        if rows.len() <= MOST_ROWS {
            break;
        }
    }
    let mut sides: Vec<Vec2> = rows.iter().map(|k| l[*k].y).collect();
    // In as far as the sections between two of them ask.
    for _ in 0..8 {
        for (n, w) in rows.windows(2).enumerate() {
            for k in w[0] + 1..w[1] {
                let on = part(w[0], w[1], k);
                let out = [l[k].y[0] - on(sides[n][0], sides[n + 1][0]), on(sides[n][1], sides[n + 1][1]) - l[k].y[1]].map(|x| x.max(0.0));
                for s in &mut sides[n..n + 2] {
                    (s[0], s[1]) = (s[0] + out[0], s[1] - out[1]);
                }
            }
        }
    }
    if sides.iter().any(|s| s[1] - s[0] < 1.0) {
        return None;
    }
    let ts = vec![0.0, 0.5, 1.0];
    let z = rows.iter().zip(&sides).map(|(k, s)| ts.iter().map(|t| l[*k].height(s[0] + (s[1] - s[0]) * t)).collect()).collect();
    Some(Net { xs: rows.iter().map(|k| l[*k].x).collect(), ts, sides, z })
}

/// Of some floors, each with how large it is, those that people get to from a place by a step or a slope, how much floor that is in all, laid or not, and how many floors. From the largest where nobody can stand at
/// the place itself.
fn reached(floors: Vec<(f64, Vec<Net>)>, from: &Vec3) -> (Vec<Net>, f64, usize) {
    /// People step up so far, and over a gap in the net so far.
    const STEP_FT: f64 = 0.5 * crate::format::units::FEET_PER_METER;
    const GAP_FT: f64 = 2.0;
    let spots = |n: &Net| -> Vec<Vec3> {
        let along = (0..=24).map(|i| n.xs[0] + (n.xs[n.xs.len() - 1] - n.xs[0]) * f64::from(i) / 24.0);
        along.flat_map(|x| (0..=12).map(move |k| (x, f64::from(k) / 12.0))).map(|(x, t)| { let (at, z) = n.place(x, t); [at[0], at[1], z] }).collect()
    };
    let near = |p: &Vec3, q: &Vec3| hypot2(p[0] - q[0], p[1] - q[1]);
    let of: Vec<Vec<Vec3>> = floors.iter().map(|f| f.1.iter().flat_map(spots).collect()).collect();
    // How far the place is from a floor that is as high as the one under it.
    let off = |l: &Vec<Vec3>| l.iter().filter(|q| (q[2] - from[2]).abs() < STEP_FT).map(|q| near(from, q)).fold(f64::INFINITY, f64::min);
    let nearest = (0..of.len()).map(|i| (off(&of[i]), i)).filter(|x| x.0 < 3.0 * GAP_FT).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1);
    let Some(first) = nearest.or_else(|| (0..of.len()).filter(|i| !of[*i].is_empty()).max_by(|a, b| floors[*a].0.total_cmp(&floors[*b].0))) else { return (vec![], 0.0, 0) };
    let mut there = vec![first];
    let mut i = 0;
    while i < there.len() {
        for k in 0..of.len() {
            if !there.contains(&k) && of[there[i]].iter().any(|p| of[k].iter().any(|q| (p[2] - q[2]).abs() < STEP_FT && near(p, q) < GAP_FT)) {
                there.push(k);
            }
        }
        i += 1;
    }
    let all = there.iter().map(|k| floors[*k].0).sum();
    (floors.into_iter().enumerate().filter(|(k, _)| there.contains(k)).flat_map(|x| x.1 .1).collect(), all, there.len())
}

/// Along x or y where the space is about as long that way as in any other.
fn way_along(space: &Arc<Mesh>) -> Vec2 {
    const NEAR: f64 = 0.985;
    let [c, s] = long_way(space, &[[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]);
    if c.abs() > NEAR { [1.0, 0.0] } else if s.abs() > NEAR { [0.0, 1.0] } else { [c, s] }
}

/// The plane through the first three of these corners, of which three aren't in line.
fn slope_of(at: &[Vec2], z: &[f64]) -> Slope {
    let (u, v) = ([at[1][0] - at[0][0], at[1][1] - at[0][1]], [at[2][0] - at[0][0], at[2][1] - at[0][1]]);
    let (p, q) = (z[1] - z[0], z[2] - z[0]);
    let det = cross2(&u, &v);
    // What is level but for rounding is level.
    let round = |x: f64| if x.abs() < 1e-9 { 0.0 } else { x };
    let (x, y) = (round((p * v[1] - q * u[1]) / det), round((q * u[0] - p * v[0]) / det));
    Slope { z: z[0] - x * at[0][0] - y * at[0][1], x, y }
}

// ------------------------------------------------------------------ the space as a solid

/// The space over the grid, closed, its faces facing out, and how large it is in plan.
fn solid(cells: &BTreeSet<Cell>, from: Cell, place: &dyn Fn(Cell) -> Vec2, heights: &dyn Fn(Cell) -> Option<Vec2>) -> Result<Option<(Arc<Mesh>, f64)>, SohError> {
    let across = |k: usize| cells.iter().map(|c| c[k]).max().unwrap_or(0) - cells.iter().map(|c| c[k]).min().unwrap_or(0);
    let step = (across(0).max(across(1)) + MOST_PLACES - 1) / MOST_PLACES;
    let step = step.max(1);
    let mut at: BTreeMap<Cell, [Vec3; 2]> = BTreeMap::new();
    for c in cells.iter().filter(|c| c[0].rem_euclid(step) == 0 && c[1].rem_euclid(step) == 0) {
        if let Some([low, high]) = heights(*c).filter(|h| h[1] - h[0] > 0.05) {
            let [x, y] = place(*c);
            at.insert(*c, [[x, y, low], [x, y, high]]);
        }
    }
    let corners = |q: &Cell| [*q, [q[0], q[1] + step], [q[0] + step, q[1] + step], [q[0] + step, q[1]]];
    // Four places with all the cells between them.
    let whole = |q: &Cell| corners(q).iter().all(|c| at.contains_key(c)) && (0..=step).all(|i| (0..=step).all(|j| cells.contains(&[q[0] + i, q[1] + j])));
    let mut squares: BTreeSet<Cell> = at.keys().filter(|q| whole(q)).copied().collect();
    let beside = |q: &Cell| [[q[0] + step, q[1]], [q[0], q[1] + step], [q[0] - step, q[1]], [q[0], q[1] - step]];
    // The ones that hang together round the place that was asked for.
    let near = |q: &Cell| (2 * (q[0] - from[0]) + step).pow(2) + (2 * (q[1] - from[1]) + step).pow(2);
    let Some(first) = squares.iter().min_by_key(|q| (near(q), **q)).copied() else { return Ok(None) };
    let (mut kept, mut next) = (BTreeSet::from([first]), VecDeque::from([first]));
    while let Some(q) = next.pop_front() {
        for o in beside(&q) {
            if squares.contains(&o) && kept.insert(o) {
                next.push_back(o);
            }
        }
    }
    // Two that touch at a corner alone would have four sides on one line.
    loop {
        let touch = |q: &&Cell| [1, -1].iter().any(|k| { let [x, y] = [q[0] + step, q[1] + k * step]; kept.contains(&[x, y]) && !kept.contains(&[x, q[1]]) && !kept.contains(&[q[0], y]) });
        let Some(q) = kept.iter().find(touch).copied() else { break };
        kept.remove(&q);
    }
    squares = kept;
    if squares.is_empty() {
        return Ok(None);
    }
    let mut polys: Vec<Vec<Vec3>> = vec![];
    for q in &squares {
        let [a, b, c, d] = corners(q).map(|c| at[&c]);
        for t in [[&a, &b, &c], [&a, &c, &d]] {
            polys.push(t.iter().map(|p| p[0]).collect());
            polys.push(t.iter().rev().map(|p| p[1]).collect());
        }
        // Its sides, each with what lies past it.
        let past = [[q[0] - step, q[1]], [q[0], q[1] + step], [q[0] + step, q[1]], [q[0], q[1] - step]];
        for ((p, r), o) in [(a, b), (b, c), (c, d), (d, a)].iter().zip(past) {
            if !squares.contains(&o) {
                polys.push(vec![p[0], p[1], r[1]]);
                polys.push(vec![p[0], r[1], r[0]]);
            }
        }
    }
    let far = place([step, 0]);
    let near = place([0, 0]);
    let step_ft = hypot2(far[0] - near[0], far[1] - near[1]);
    Ok(Some((faces_from_polygons(&polys, Some("the walkable space"))?, squares.len() as f64 * step_ft * step_ft)))
}

// ------------------------------------------------------------------ a floor and the space over it

/// A floor in facets between lines across it and lines along it, x going along.
#[derive(Clone)]
pub(super) struct Net {
    pub xs: Vec<f64>,
    /// Where the lines along it are, as shares of its width.
    pub ts: Vec<f64>,
    /// Its two edges at each line across.
    pub sides: Vec<Vec2>,
    /// The height of the floor where two lines cross, row by row.
    pub z: Heights,
}

/// Two numbers of a corner: its line across, and its line along.
type At = [usize; 2];

impl Net {
    fn area(&self) -> f64 {
        (1..self.xs.len()).map(|i| (self.xs[i] - self.xs[i - 1]) * (self.sides[i][1] - self.sides[i][0] + self.sides[i - 1][1] - self.sides[i - 1][0]) / 2.0).sum()
    }

    fn corner(&self, i: usize, k: usize) -> Vec2 {
        let [a, b] = self.sides[i];
        [self.xs[i], a + (b - a) * self.ts[k]]
    }

    /// Two for each four corners, the first corner of both being the same.
    fn triangles(&self) -> Vec<[At; 3]> {
        (1..self.xs.len()).flat_map(|i| (1..self.ts.len()).flat_map(move |k| [[[i - 1, k - 1], [i - 1, k], [i, k]], [[i - 1, k - 1], [i, k], [i, k - 1]]])).collect()
    }

    /// The stretch of some lines that a number lies in, by its later end.
    fn stretch(l: &[f64], x: f64) -> usize {
        l.partition_point(|a| *a < x).clamp(1, l.len() - 1)
    }

    /// The triangle over a place in plan, and the share of each of its corners there.
    fn under(&self, x: f64, t: f64, at: &Vec2) -> ([At; 3], Vec3) {
        let (i, k) = (Net::stretch(&self.xs, x), Net::stretch(&self.ts, t));
        let shares = |c: &[At; 3]| -> Vec3 {
            let [a, b, c] = c.map(|[i, k]| self.corner(i, k));
            let (u, v, w) = ([b[0] - a[0], b[1] - a[1]], [c[0] - a[0], c[1] - a[1]], [at[0] - a[0], at[1] - a[1]]);
            let all = cross2(&u, &v);
            let (p, q) = (cross2(&w, &v) / all, cross2(&u, &w) / all);
            [1.0 - p - q, p, q]
        };
        let two = [[[i - 1, k - 1], [i - 1, k], [i, k]], [[i - 1, k - 1], [i, k], [i, k - 1]]].map(|c| (c, shares(&c)));
        let least = |w: &Vec3| w.iter().copied().fold(f64::INFINITY, f64::min);
        let [a, b] = two;
        let (c, w) = if least(&a.1) >= least(&b.1) { a } else { b };
        (c, w.map(|x| x.clamp(0.0, 1.0)))
    }

    /// A place in plan, by how far along it is and its share of the width, and the floor there.
    fn place(&self, x: f64, t: f64) -> (Vec2, f64) {
        let i = Net::stretch(&self.xs, x);
        let u = (x - self.xs[i - 1]) / (self.xs[i] - self.xs[i - 1]);
        let side = |s: usize| self.sides[i - 1][s] + (self.sides[i][s] - self.sides[i - 1][s]) * u;
        let at = [x, side(0) + (side(1) - side(0)) * t];
        let (c, w) = self.under(x, t, &at);
        (at, c.iter().zip(w).map(|([i, k], w)| self.z[*i][*k] * w).sum())
    }

    /// The same floor with a line more across it, or some along it.
    fn with(&self, x: Option<f64>, ts: &[f64]) -> Net {
        let more = |l: &[f64], new: &[f64]| {
            let mut l: Vec<f64> = l.iter().chain(new).copied().collect();
            l.sort_by(f64::total_cmp);
            l.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
            l
        };
        let (xs, ts) = (more(&self.xs, x.as_slice()), more(&self.ts, ts));
        let sides = xs.iter().map(|x| [0.0, 1.0].map(|t| self.place(*x, t).0[1])).collect();
        let z = xs.iter().map(|x| ts.iter().map(|t| self.place(*x, *t).1).collect()).collect();
        Net { xs, ts, sides, z }
    }
}

/// Where a net is held to the floor and the ceiling: a place, and the heights of both there.
struct Sample {
    x: f64,
    t: f64,
    at: Vec2,
    low: f64,
    high: f64,
}

/// The heights of a net's corners, row by row.
type Heights = Vec<Vec<f64>>;

/// A flat facet: its corners, and over each the floor and the top.
type Facet = (Vec<Vec3>, Vec<f64>, Vec<f64>);

/// The nearest faces under and over a place, seen from a little over a floor.
fn met(skin: &Skin, [x, y]: Vec2, z: f64, ends: Vec2) -> Option<Vec2> {
    let first = |to: f64| {
        let mut w = f64::INFINITY;
        skin_segment_hits(skin, &[x, y, z], &[x, y, to], true, |t, _| w = w.min(t));
        w.is_finite().then(|| z + (to - z) * w)
    };
    Some([first(ends[0])?, first(ends[1])?])
}

/// The space over one floor, in facets that share their corners.
fn facets(laid: &Net, skin: &Skin, ends: Vec2) -> Vec<Facet> {
    let samples: Vec<Sample> = (0..=ALONG)
        .flat_map(|i| (0..=ACROSS).map(move |k| [i as f64 / ALONG as f64, k as f64 / ACROSS as f64]))
        .filter_map(|[u, t]| {
            let x = laid.xs[0] + (laid.xs[laid.xs.len() - 1] - laid.xs[0]) * u;
            let (at, z) = laid.place(x, t);
            let [low, high] = met(skin, at, z + 1.0, ends)?;
            Some(Sample { x, t, at, low, high })
        })
        .collect();
    let roofed = |n: &Net| -> Option<Heights> {
        let mut h: Heights = vec![];
        for x in &n.xs {
            let row = n.ts.iter().map(|t| { let (at, z) = n.place(*x, *t); met(skin, at, z + 1.0, ends).map(|m| m[1] - UNDER_FT) });
            h.push(row.collect::<Option<Vec<f64>>>()?);
        }
        held(n, &mut h, &samples, &|s| s.high - UNDER_FT, -1.0);
        Some(h)
    };
    let Some(mut top) = roofed(laid) else { return vec![] };
    let mut net = laid.clone();
    let mut size = volume(&net, &top);
    // One line more at a time, the one that lets the space go up the most.
    loop {
        let halves = |l: &[f64]| l.windows(2).map(|w| (w[0] + w[1]) / 2.0).collect::<Vec<_>>();
        let rows = halves(&net.xs).into_iter().map(|x| net.with(Some(x), &[]));
        // Both sides alike.
        let columns = halves(&net.ts).into_iter().filter(|t| *t <= 0.5).map(|t| net.with(None, &[t, 1.0 - t]));
        let mut best: Option<(f64, Net, Heights, f64)> = None;
        for n in rows.chain(columns) {
            let Some(h) = roofed(&n) else { continue };
            if shell_faces(&n, &h) > WALKED_FACES.quiet as usize {
                continue;
            }
            let v = volume(&n, &h);
            let gain = (v - size) / (n.xs.len() * n.ts.len() - net.xs.len() * net.ts.len()) as f64;
            if v > (1.0 + WORTH) * size && best.as_ref().is_none_or(|b| gain > b.0) {
                best = Some((gain, n, h, v));
            }
        }
        let Some((_, n, h, v)) = best else { break };
        (net, top, size) = (n, h, v);
    }
    // Every corner on the floor itself, and from there up as far as the floor between them asks.
    let on = |i: usize, k: usize| met(skin, net.corner(i, k), net.z[i][k] + 1.0, ends).map_or(net.z[i][k], |m| m[0] + OVER_FLOOR_FT);
    let mut low: Heights = (0..net.xs.len()).map(|i| (0..net.ts.len()).map(|k| on(i, k)).collect()).collect();
    held(&net, &mut low, &samples, &|s| s.low + OVER_FLOOR_FT / 2.0, 1.0);
    if low.iter().flatten().zip(top.iter().flatten()).any(|(a, b)| b - a < MIDDLE_FT) {
        return vec![];
    }
    facets_of(&net, &low, &top)
}

/// Moves the corners of a net until none of these places is on the wrong side of it: with `way` 1 the net goes up over them, with -1 down under them.
fn held(n: &Net, h: &mut Heights, samples: &[Sample], limit: &dyn Fn(&Sample) -> f64, way: f64) {
    const ROUNDS: usize = 4;
    for round in 0..ROUNDS {
        for s in samples {
            let (corners, w) = n.under(s.x, s.t, &s.at);
            let now: f64 = corners.iter().zip(w).map(|([i, k], w)| h[*i][*k] * w).sum();
            let off = (limit(s) - now) * way;
            if off <= 0.0 {
                continue;
            }
            // Each by its share in the place, and in the end all alike, so that nothing is left over.
            let all: f64 = w.iter().map(|w| w * w).sum();
            for ([i, k], w) in corners.iter().zip(w) {
                h[*i][*k] += way * off * if round + 1 == ROUNDS { 1.0 } else { w / all };
            }
        }
    }
}

fn volume(n: &Net, top: &Heights) -> f64 {
    let over = |[i, k]: [usize; 2]| top[i][k] - n.z[i][k];
    n.triangles().iter().map(|t| { let [a, b, c] = t.map(|[i, k]| n.corner(i, k)); cross2(&[b[0] - a[0], b[1] - a[1]], &[c[0] - a[0], c[1] - a[1]]).abs() / 2.0 * t.map(over).iter().sum::<f64>() / 3.0 }).sum()
}

/// How many faces the closed space has.
fn shell_faces(n: &Net, top: &Heights) -> usize {
    2 * facets_of(n, &n.z, top).len() + 2 * (n.xs.len() + n.ts.len() - 2)
}

/// Each four corners as one facet where floor and top are flat there, else as two.
fn facets_of(n: &Net, low: &Heights, top: &Heights) -> Vec<Facet> {
    let mut out: Vec<Facet> = vec![];
    let facet = |l: &[[usize; 2]]| -> Facet {
        let at = l.iter().map(|[i, k]| { let [x, y] = n.corner(*i, *k); [x, y, 0.0] }).collect();
        (at, l.iter().map(|[i, k]| low[*i][*k]).collect(), l.iter().map(|[i, k]| top[*i][*k]).collect())
    };
    for pair in n.triangles().chunks_exact(2) {
        let q = facet(&[pair[0][0], pair[0][1], pair[0][2], pair[1][2]]);
        let at: Vec<Vec2> = q.0.iter().map(|p| [p[0], p[1]]).collect();
        let flat = |z: &[f64]| { let s = slope_of(&at, z); (s.z + s.x * at[3][0] + s.y * at[3][1] - z[3]).abs() < FLAT_FT };
        if flat(&q.1) && flat(&q.2) {
            out.push(q);
        } else {
            out.extend(pair.iter().map(|t| facet(t)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A tent over a level floor: the net gets a line under the ridge, and nothing of the space is over the tent.
    #[test]
    fn a_space_under_a_ridge_goes_up_into_it() {
        let cells: BTreeSet<Cell> = (0..=60).flat_map(|i| (0..=40).map(move |j| [i, j])).collect();
        let place = |c: Cell| [f64::from(c[0]) * 0.5, f64::from(c[1]) * 0.5 - 10.0];
        let roof = |y: f64| 16.0 - y.abs();
        let l = pieces_in(&cells, [30, 20], &place, &|c| Some([1.0, roof(place(c)[1])])).unwrap();
        assert!(!l.is_empty() && l.iter().all(|p| (p.floor.z - 1.0).abs() < 0.05 && p.floor.x == 0.0 && p.floor.y == 0.0), "{l:?}");
        let mut high: HashMap<bool, f64> = HashMap::new();
        for p in &l {
            for c in &p.outline {
                let z = super::super::shape::ceiling_at(p, &c.at);
                assert!(z < roof(c.at[1]), "{z} at {:?}", c.at);
                let h = high.entry(c.at[1].abs() < 1.0).or_insert(0.0);
                *h = h.max(z);
            }
        }
        assert!(high[&true] > 14.5, "{high:?}");
    }
}
