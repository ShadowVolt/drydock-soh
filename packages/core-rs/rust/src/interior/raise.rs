// SPDX-License-Identifier: MIT
//! Outlines with floors and ceilings raised once into closed shells. shape.rs calls it for walked spaces, surfaces.rs for what is
//! seen, edges.rs for the sides.
//!
//! The outlines are mapped in plan, with the lines where two floors or ceilings cross drawn in, so over each cell of the map every
//! height keeps its order. A cell's open spaces are then the heights its outlines hold, joined where they meet: a gallery over a
//! hall is two spaces of one cell, so nothing has to be joined as a solid. Two spaces of neighboring cells that share some height are one
//! room; a wall stands where one of them goes on and the other doesn't. All faces are built on the map's corners and on heights
//! that are one number at a corner, so they share their corners and the shell closes by itself.

use super::plan::{arrange, way, PlanMap, PlanOutline};
use crate::build::cdt::triangulate;
use crate::companion::Slope;
use crate::format::errors::SohError;
use crate::geometry::rasterise::tri_collapsed;
use crate::js::jsmath::hypot2;
use crate::vec3::{cross2, Vec2, Vec3};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;

/// Two heights over one place closer than this are one: about 3 mm. Corners are rounded to a thousandth of a foot, which moves a
/// height on a steep dome by some thousandths.
const SAME_HEIGHT_FT: f64 = 0.01;
/// A corner this close to the line between its neighbors is on a straight run. Corners are rounded to half a thousandth each way.
const STRAIGHT_FT: f64 = 0.002;

/// A part of a piece in plan with one floor and one ceiling: the piece's outline, or a facet of its dome. The ceiling is the lowest of
/// `ceilings` at each place.
#[derive(Clone)]
pub(super) struct Foot {
    pub piece: usize,
    pub points: Vec<Vec2>,
    pub floor: Slope,
    pub ceilings: Vec<Slope>,
}

pub(super) struct Job<'a> {
    pub feet: &'a [Foot],
    /// Each piece's straight outline, counterclockwise or not, and the side each stretch of it is from.
    pub outlines: &'a [(Vec<Vec2>, Vec<u32>)],
    /// Where a piece isn't walked although its outline covers it: the strips along its walls, by piece.
    pub strips: &'a [Vec<Vec<Vec2>>],
    /// Whether each piece keeps a floor and a ceiling of its own, and each side a wall.
    pub apart: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub(super) enum Of {
    Floor(usize),
    Ceiling(usize),
    /// The piece, and the side of its outline.
    Wall(usize, u32),
}

/// A flat face of three or four corners, counterclockwise seen from outside.
pub(super) struct Side {
    pub of: Of,
    pub corners: Vec<Vec3>,
}

/// One straight stretch of wall, the space on its left going from `a` to `b`: its bottom and top at each end.
#[derive(Clone, Copy, Debug)]
pub(super) struct Stretch {
    pub of: Of,
    pub a: Vec2,
    pub b: Vec2,
    pub low: [f64; 2],
    pub high: [f64; 2],
    /// The floor of the space it is a wall of.
    pub floor: [f64; 2],
}

pub(super) struct Body {
    /// The pieces in it, ascending.
    pub pieces: Vec<usize>,
    pub sides: Vec<Side>,
    pub walls: Vec<Stretch>,
}

#[derive(Default)]
pub(super) struct Raised {
    pub bodies: Vec<Body>,
    /// Pieces that share some space or open into each other, the lower number first.
    pub joined: BTreeSet<(usize, usize)>,
    /// Two pieces whose floors meet at a rise, and the least height of it along the longest of their borders.
    pub rises: BTreeMap<(usize, usize), f64>,
}

pub(super) fn z_of(s: &Slope, p: &Vec2) -> f64 {
    s.z + s.x * p[0] + s.y * p[1]
}

/// An open space over one cell.
struct Node {
    floor: u32,
    top: u32,
    /// The pieces its floor and its ceiling are from.
    floor_of: usize,
    top_of: usize,
    feet: Vec<usize>,
}

struct Net {
    map: PlanMap,
    /// The height of a surface at a corner of the map.
    heights: HashMap<(u32, u32), f64>,
    /// Each foot's floor and ceilings as surfaces.
    surfaces: Vec<(u32, Vec<u32>)>,
    nodes: Vec<Node>,
    of_cell: Vec<Range<usize>>,
}

fn find(uf: &mut [usize], mut x: usize) -> usize {
    while uf[x] != x {
        uf[x] = uf[uf[x]];
        x = uf[x];
    }
    x
}

fn join(uf: &mut [usize], a: usize, b: usize) {
    let (a, b) = (find(uf, a), find(uf, b));
    uf[a.max(b)] = a.min(b);
}

fn plan_box(p: &[Vec2]) -> [Vec2; 2] {
    let mut out = [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]];
    for q in p {
        for k in 0..2 {
            out[0][k] = out[0][k].min(q[k]);
            out[1][k] = out[1][k].max(q[k]);
        }
    }
    out
}

/// The part of a box on one side of the line where two surfaces cross, when the line runs through it.
fn crossing(a: &Slope, b: &Slope, [lo, hi]: &[Vec2; 2]) -> Option<Vec<Vec2>> {
    let d = Slope { z: a.z - b.z, x: a.x - b.x, y: a.y - b.y };
    let slope = hypot2(d.x, d.y);
    if slope < 1e-9 || lo[0] >= hi[0] || lo[1] >= hi[1] {
        return None;
    }
    let ring = [*lo, [hi[0], lo[1]], *hi, [lo[0], hi[1]]];
    let over = ring.map(|p| z_of(&d, &p) / slope);
    if !(over.iter().any(|x| *x > STRAIGHT_FT) && over.iter().any(|x| *x < -STRAIGHT_FT)) {
        return None;
    }
    let mut out = vec![];
    for i in 0..4 {
        let j = (i + 1) % 4;
        if over[i] >= 0.0 {
            out.push(ring[i]);
        }
        if (over[i] >= 0.0) != (over[j] >= 0.0) {
            let t = over[i] / (over[i] - over[j]);
            out.push([ring[i][0] + (ring[j][0] - ring[i][0]) * t, ring[i][1] + (ring[j][1] - ring[i][1]) * t]);
        }
    }
    Some(out)
}

/// The two ends of what two outlines share that share no more than a side or a corner; None where they lie over each other or apart. Told by a side of either that has all of
/// the one on its one hand and all of the other on its other.
pub(super) fn common_side(f: &[Vec2], g: &[Vec2]) -> Option<[Vec2; 2]> {
    const ON_FT: f64 = 1e-6;
    let parts = |f: &[Vec2], g: &[Vec2]| {
        (0..f.len()).find_map(|i| {
            let d = way(&f[i], &f[(i + 1) % f.len()])?;
            let off = |p: &Vec2| cross2(&d, &[p[0] - f[i][0], p[1] - f[i][1]]);
            let ends = |l: &[Vec2]| l.iter().map(off).fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], x| [a.min(x), b.max(x)]);
            let ([a, b], [c, e]) = (ends(f), ends(g));
            (a >= -ON_FT && e <= ON_FT || b <= ON_FT && c >= -ON_FT).then_some((f[i], d))
        })
    };
    let (p, d) = parts(f, g).or_else(|| parts(g, f))?;
    let on = |l: &[Vec2]| {
        let from = |q: &Vec2| [q[0] - p[0], q[1] - p[1]];
        l.iter().map(from).filter(|q| cross2(&d, q).abs() < 1e-3).map(|q| q[0] * d[0] + q[1] * d[1]).fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], x| [a.min(x), b.max(x)])
    };
    let ([a, b], [c, e]) = (on(f), on(g));
    let (lo, hi) = (a.max(c), b.min(e));
    (lo <= hi + ON_FT).then(|| [lo, hi].map(|t| [p[0] + d[0] * t, p[1] + d[1] * t]))
}

fn surface(all: &mut Vec<Slope>, s: &Slope) -> u32 {
    let at = all.iter().position(|x| x == s).unwrap_or_else(|| {
        all.push(*s);
        all.len() - 1
    });
    at as u32
}

/// How far apart the planes of two pieces may be along their common side to go on in each other: a step.
const GO_ON_FT: f64 = 1.64;

impl Net {
    fn new(job: &Job) -> Result<Net, SohError> {
        let (feet, pieces) = (job.feet, job.outlines.len());
        let mut plan: Vec<PlanOutline> = feet.iter().zip(0..).map(|(f, id)| PlanOutline { id, points: f.points.clone() }).collect();
        let strip = |piece: usize| (feet.len() + piece) as u32;
        for (piece, l) in job.strips.iter().enumerate() {
            plan.extend(l.iter().map(|s| PlanOutline { id: strip(piece), points: s.clone() }));
        }
        let mut mark = (feet.len() + pieces) as u32;
        let boxes: Vec<[Vec2; 2]> = feet.iter().map(|f| plan_box(&f.points)).collect();
        for (i, f) in feet.iter().enumerate() {
            for (j, g) in feet.iter().enumerate().skip(i) {
                // A dome's facets meet along their own sides.
                if i != j && f.piece == g.piece && f.points != g.points {
                    continue;
                }
                // Two pieces that lie side by side and go on in each other, within a step, part at their common side anyhow: a line where their planes cross on it or near it leaves slivers.
                let side = if i == j { None } else { common_side(&f.points, &g.points) };
                let go_on = |a: &Slope, b: &Slope| side.is_some_and(|ends| ends.iter().all(|q| (z_of(a, q) - z_of(b, q)).abs() <= GO_ON_FT));
                let (a, b) = (&boxes[i], &boxes[j]);
                let both = [std::array::from_fn(|k| a[0][k].max(b[0][k]) - 0.01), std::array::from_fn(|k| a[1][k].min(b[1][k]) + 0.01)];
                let all = |f: &'_ Foot| -> Vec<Slope> { std::iter::once(f.floor).chain(f.ceilings.iter().copied()).collect() };
                let (of_f, of_g) = (all(f), all(g));
                for (m, s) in of_f.iter().enumerate() {
                    for t in of_g.iter().skip(if i == j { m + 1 } else { 0 }) {
                        if let Some(points) = crossing(s, t, &both).filter(|_| !go_on(s, t)) {
                            plan.push(PlanOutline { id: mark, points });
                            mark += 1;
                        }
                    }
                }
            }
        }
        let map = arrange(&plan)?;
        let mut slopes = vec![];
        let surfaces: Vec<(u32, Vec<u32>)> = feet.iter().map(|f| (surface(&mut slopes, &f.floor), f.ceilings.iter().map(|c| surface(&mut slopes, c)).collect())).collect();
        let active: Vec<Vec<usize>> = map
            .cells
            .iter()
            .map(|c| c.over.iter().map(|i| *i as usize).filter(|i| *i < feet.len() && !c.over.contains(&strip(feet[*i].piece))).collect())
            .collect();
        let mut net = Net { map, heights: HashMap::new(), surfaces, nodes: vec![], of_cell: vec![] };
        net.level(&slopes, &active);
        for (cell, active) in active.iter().enumerate() {
            let from = net.nodes.len();
            let made = net.spaces(cell, active, feet);
            net.nodes.extend(made);
            net.of_cell.push(from..net.nodes.len());
        }
        Ok(net)
    }

    /// Works out each surface's height at the corners it is used at. Those that nearly meet there get one number.
    fn level(&mut self, slopes: &[Slope], active: &[Vec<usize>]) {
        let mut at: Vec<BTreeSet<u32>> = vec![BTreeSet::new(); self.map.points.len()];
        for (cell, active) in self.map.cells.iter().zip(active) {
            for v in cell.loops.iter().flatten() {
                for f in active {
                    let (floor, tops) = &self.surfaces[*f];
                    at[*v as usize].insert(*floor);
                    at[*v as usize].extend(tops);
                }
            }
        }
        for (v, l) in at.iter().enumerate() {
            let mut zs: Vec<(f64, u32)> = l.iter().map(|s| (z_of(&slopes[*s as usize], &self.map.points[v]), *s)).collect();
            zs.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            for near in zs.chunk_by(|a, b| b.0 - a.0 <= SAME_HEIGHT_FT) {
                // The one of the lowest number, so the same surface wins at each of its corners.
                let z = near.iter().min_by_key(|x| x.1).map_or(0.0, |x| x.0) + 0.0;
                self.heights.extend(near.iter().map(|(_, s)| ((v as u32, *s), z)));
            }
        }
    }

    fn h(&self, v: u32, s: u32) -> f64 {
        self.heights.get(&(v, s)).copied().unwrap_or(f64::NAN)
    }

    /// The open spaces over a cell, lowest first.
    fn spaces(&self, cell: usize, active: &[usize], feet: &[Foot]) -> Vec<Node> {
        let corners: Vec<u32> = self.map.cells[cell].loops.iter().flatten().copied().collect();
        // Over one cell two surfaces keep their order, so the sum of their heights at its corners has it.
        let sum = |s: u32| corners.iter().map(|v| self.h(*v, s)).sum::<f64>();
        let mut held: Vec<(f64, f64, Node)> = vec![];
        for i in active {
            let (floor, tops) = &self.surfaces[*i];
            let Some((high, top)) = tops.iter().map(|s| (sum(*s), *s)).min_by(|a, b| a.0.total_cmp(&b.0)) else { continue };
            if corners.iter().any(|v| self.h(*v, top) > self.h(*v, *floor)) {
                let piece = feet[*i].piece;
                held.push((sum(*floor), high, Node { floor: *floor, top, floor_of: piece, top_of: piece, feet: vec![*i] }));
            }
        }
        held.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.2.floor_of.cmp(&b.2.floor_of)));
        let mut out: Vec<(f64, f64, Node)> = vec![];
        for (low, high, n) in held {
            match out.last_mut().filter(|o| corners.iter().all(|v| self.h(*v, n.floor) <= self.h(*v, o.2.top))) {
                Some(o) => {
                    if high > o.1 || (high == o.1 && n.top_of < o.2.top_of) {
                        (o.1, o.2.top, o.2.top_of) = (high, n.top, n.top_of);
                    }
                    o.2.feet.extend(n.feet);
                }
                None => out.push((low, high, n)),
            }
        }
        out.into_iter().map(|x| x.2).collect()
    }

    /// Whether the heights from `f` to `t` and from `g` to `u` share some at an end of the edge.
    fn meet(&self, (a, b): (u32, u32), (f, t): (u32, u32), (g, u): (u32, u32)) -> bool {
        [a, b].iter().any(|v| self.h(*v, f).max(self.h(*v, g)) < self.h(*v, t).min(self.h(*v, u)))
    }

    fn open(&self, e: (u32, u32), n: usize, m: usize) -> bool {
        let (n, m) = (&self.nodes[n], &self.nodes[m]);
        self.meet(e, (n.floor, n.top), (m.floor, m.top))
    }

    /// The spaces of a cell that space `n` opens into over an edge, lowest first.
    fn beyond(&self, e: (u32, u32), n: usize, cell: Option<usize>) -> Vec<usize> {
        cell.map_or(0..0, |c| self.of_cell[c].clone()).filter(|m| self.open(e, n, *m)).collect()
    }

    /// The walls of space `n` along an edge from a to b, where the spaces beyond it don't go on: bottoms and tops at both ends.
    fn walls(&self, (a, b): (u32, u32), n: usize, beyond: &[usize]) -> Vec<[[f64; 2]; 2]> {
        let at = |s: u32| [self.h(a, s), self.h(b, s)];
        let (mut low, top) = (at(self.nodes[n].floor), at(self.nodes[n].top));
        let mut out = vec![];
        let mut put = |low: [f64; 2], high: [f64; 2]| {
            let high = [high[0].max(low[0]), high[1].max(low[1])];
            if high != low {
                out.push([low, high]);
            }
        };
        for m in beyond {
            let (f, t) = (at(self.nodes[*m].floor), at(self.nodes[*m].top));
            put(low, [f[0].min(top[0]), f[1].min(top[1])]);
            low = [low[0].max(t[0].min(top[0])), low[1].max(t[1].min(top[1]))];
        }
        put(low, top);
        out
    }
}

/// A border of the map that something changes across: the cell on each side, and what stands there.
struct Border {
    a: u32,
    b: u32,
    /// The cells left and right of a to b.
    cells: [Option<usize>; 2],
    /// The walls' names, by side, space and height.
    names: [Vec<Vec<Of>>; 2],
    /// Corners taken out of its middle.
    passed: Vec<u32>,
    gone: bool,
}

fn off_line(p: &Vec2, a: &Vec2, d: &Vec2) -> f64 {
    cross2(d, &[p[0] - a[0], p[1] - a[1]]).abs()
}

/// How far a place is from a stretch.
pub(super) fn beside(p: &Vec2, a: &Vec2, b: &Vec2) -> f64 {
    let (d, e) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
    let l2 = d[0] * d[0] + d[1] * d[1];
    let t = if l2 > 0.0 { ((e[0] * d[0] + e[1] * d[1]) / l2).clamp(0.0, 1.0) } else { 0.0 };
    hypot2(e[0] - d[0] * t, e[1] - d[1] * t)
}

/// The side of a piece's outline that runs along a to b: the nearest of those with its direction.
fn side_along((points, sides): &(Vec<Vec2>, Vec<u32>), a: &Vec2, b: &Vec2) -> u32 {
    let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    let along = way(a, b).unwrap_or([1.0, 0.0]);
    let mut best = (f64::INFINITY, 0);
    for (i, p) in points.iter().enumerate() {
        let q = &points[(i + 1) % points.len()];
        let Some(d) = way(p, q) else { continue };
        let far = beside(&mid, p, q) + 10.0 * cross2(&d, &along).abs();
        if far < best.0 {
            best = (far, sides[i]);
        }
    }
    best.1
}

pub(super) fn raise(job: &Job) -> Result<Raised, SohError> {
    let net = Net::new(job)?;
    let points = &net.map.points;
    let mut left: HashMap<(u32, u32), usize> = HashMap::new();
    let mut edges = vec![];
    for (c, cell) in net.map.cells.iter().enumerate() {
        for l in &cell.loops {
            for (i, a) in l.iter().enumerate() {
                let e = (*a, l[(i + 1) % l.len()]);
                left.insert(e, c);
                edges.push((e, c));
            }
        }
    }
    let count = net.nodes.len();
    let [mut bodies, mut floors, mut tops]: [Vec<usize>; 3] = std::array::from_fn(|_| (0..count).collect());
    let mut out = Raised::default();
    let mut longest: BTreeMap<(usize, usize), f64> = BTreeMap::new();
    let mut borders: Vec<Border> = vec![];
    let pair = |a: usize, b: usize| (a.min(b), a.max(b));
    let piece = |f: &usize| job.feet[*f].piece;
    for n in &net.nodes {
        for a in &n.feet {
            out.joined.extend(n.feet.iter().filter(|b| piece(a) < piece(b)).map(|b| (piece(a), piece(b))));
        }
    }
    let same_floor = |n: usize, m: usize| net.nodes[n].floor == net.nodes[m].floor && (!job.apart || net.nodes[n].floor_of == net.nodes[m].floor_of);
    let same_top = |n: usize, m: usize| net.nodes[n].top == net.nodes[m].top && (!job.apart || net.nodes[n].top_of == net.nodes[m].top_of);
    for (e, c) in edges {
        let back = left.get(&(e.1, e.0)).copied();
        if back.is_some() && e.0 > e.1 {
            continue;
        }
        let mut changes = false;
        let mut names: [Vec<Vec<Of>>; 2] = [vec![], vec![]];
        for (k, (mine, other)) in [(Some(c), back), (back, Some(c))].into_iter().enumerate() {
            let e = if k == 0 { e } else { (e.1, e.0) };
            for n in mine.map_or(0..0, |c| net.of_cell[c].clone()) {
                let beyond = net.beyond(e, n, other);
                let walls = net.walls(e, n, &beyond);
                changes |= !walls.is_empty() || !beyond.iter().any(|m| same_floor(n, *m)) || !beyond.iter().any(|m| same_top(n, *m));
                names[k].push(if job.apart { walls.iter().map(|w| name_of(job, &net, e, n, other, w)).collect() } else { vec![Of::Wall(0, 0); walls.len()] });
                if k == 1 {
                    continue;
                }
                for m in beyond {
                    join(&mut bodies, n, m);
                    if same_floor(n, m) {
                        join(&mut floors, n, m);
                    }
                    if same_top(n, m) {
                        join(&mut tops, n, m);
                    }
                    for a in &net.nodes[n].feet {
                        for b in net.nodes[m].feet.iter().filter(|b| piece(a) != piece(b)) {
                            let ((f, tops), (g, others)) = (&net.surfaces[*a], &net.surfaces[*b]);
                            if tops.iter().all(|t| others.iter().all(|u| net.meet(e, (*f, *t), (*g, *u)))) {
                                out.joined.insert(pair(piece(a), piece(b)));
                            }
                        }
                    }
                    let (x, y) = (&net.nodes[n], &net.nodes[m]);
                    let rise = [e.0, e.1].map(|v| (net.h(v, x.floor) - net.h(v, y.floor)).abs());
                    let (p, q) = (&points[e.0 as usize], &points[e.1 as usize]);
                    let long = hypot2(p[0] - q[0], p[1] - q[1]);
                    let of = pair(x.floor_of, y.floor_of);
                    if x.floor_of != y.floor_of && long > longest.get(&of).copied().unwrap_or(0.0) {
                        longest.insert(of, long);
                        out.rises.insert(of, rise[0].min(rise[1]));
                    }
                }
            }
        }
        if changes {
            borders.push(Border { a: e.0, b: e.1, cells: [Some(c), back], names, passed: vec![], gone: false });
        }
    }
    straighten(&mut borders, points);

    // Where each group's floor and ceiling end, as edges with the group on their left; and the walls.
    let mut floor_ends: BTreeMap<usize, Vec<(u32, u32)>> = BTreeMap::new();
    let mut top_ends: BTreeMap<usize, Vec<(u32, u32)>> = BTreeMap::new();
    let mut walls: BTreeMap<usize, Vec<(u32, u32, Stretch)>> = BTreeMap::new();
    // Each body's heights at a corner.
    let mut used: HashMap<(usize, u32), Vec<f64>> = HashMap::new();
    for b in borders.iter().filter(|b| !b.gone) {
        for k in 0..2 {
            let e = if k == 0 { (b.a, b.b) } else { (b.b, b.a) };
            for (i, n) in b.cells[k].map_or(0..0, |c| net.of_cell[c].clone()).enumerate() {
                let beyond = net.beyond(e, n, b.cells[1 - k]);
                if !beyond.iter().any(|m| same_floor(n, *m)) {
                    floor_ends.entry(find(&mut floors, n)).or_default().push(e);
                }
                if !beyond.iter().any(|m| same_top(n, *m)) {
                    top_ends.entry(find(&mut tops, n)).or_default().push(e);
                }
                for v in [e.0, e.1] {
                    used.entry((find(&mut bodies, n), v)).or_default().extend([net.nodes[n].floor, net.nodes[n].top].map(|s| net.h(v, s)));
                }
                for (j, [low, high]) in net.walls(e, n, &beyond).into_iter().enumerate() {
                    let names = &b.names[k][i];
                    let of = names.get(j).or(names.last()).copied().unwrap_or(Of::Wall(net.nodes[n].floor_of, 0));
                    let floor = [net.h(e.0, net.nodes[n].floor), net.h(e.1, net.nodes[n].floor)];
                    let (a, b) = (points[e.0 as usize], points[e.1 as usize]);
                    walls.entry(find(&mut bodies, n)).or_default().push((e.0, e.1, Stretch { of, a, b, low, high, floor }));
                }
            }
        }
    }
    for root in 0..count {
        if find(&mut bodies, root) != root {
            continue;
        }
        let mine: Vec<usize> = (0..count).filter(|n| find(&mut bodies, *n) == root).collect();
        let pieces: BTreeSet<usize> = mine.iter().flat_map(|n| &net.nodes[*n].feet).map(piece).collect();
        let mut sides = vec![];
        for n in &mine {
            let node = &net.nodes[*n];
            if let Some(ends) = floor_ends.get(n) {
                flat(&mut sides, points, ends, Of::Floor(node.floor_of), &|v| net.h(v, node.floor), true)?;
            }
            if let Some(ends) = top_ends.get(n) {
                flat(&mut sides, points, ends, Of::Ceiling(node.top_of), &|v| net.h(v, node.top), false)?;
            }
        }
        let walls = walls.remove(&root).unwrap_or_default();
        for (a, b, s) in &walls {
            let up = |v: u32, k: usize| -> Vec<f64> {
                let (low, high) = (s.low[k], s.high[k]);
                let mut out: Vec<f64> = used.get(&(root, v)).into_iter().flatten().copied().filter(|z| *z > low && *z < high).collect();
                out.push(low);
                out.push(high);
                out.sort_by(f64::total_cmp);
                out.dedup();
                out
            };
            upright(&mut sides, s, &up(*a, 0), &up(*b, 1));
        }
        out.bodies.push(Body { pieces: pieces.into_iter().collect(), sides, walls: walls.into_iter().map(|w| w.2).collect() });
    }
    Ok(out)
}

/// The side a wall is of: of the pieces in the space that end there, the first the wall is as high as.
fn name_of(job: &Job, net: &Net, e: (u32, u32), n: usize, other: Option<usize>, [low, high]: &[[f64; 2]; 2]) -> Of {
    let node = &net.nodes[n];
    let on: HashSet<usize> = other.into_iter().flat_map(|c| net.of_cell[c].clone()).flat_map(|m| net.nodes[m].feet.iter().map(|f| job.feet[*f].piece)).collect();
    let mut ends: Vec<usize> = node.feet.iter().copied().filter(|f| !on.contains(&job.feet[*f].piece)).collect();
    ends.sort_by_key(|f| job.feet[*f].piece);
    let reaches = |f: &&usize| {
        let (floor, tops) = &net.surfaces[**f];
        [e.0, e.1].iter().enumerate().any(|(k, v)| {
            let top = tops.iter().map(|t| net.h(*v, *t)).fold(f64::INFINITY, f64::min);
            net.h(*v, *floor).max(low[k]) < top.min(high[k])
        })
    };
    let piece = ends.iter().find(reaches).or(ends.first()).map_or(node.floor_of, |f| job.feet[*f].piece);
    Of::Wall(piece, side_along(&job.outlines[piece], &net.map.points[e.0 as usize], &net.map.points[e.1 as usize]))
}

/// Takes out the corners on a straight run where nothing else ends, for every face at once.
fn straighten(borders: &mut [Border], points: &[Vec2]) {
    let mut at: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (i, b) in borders.iter().enumerate() {
        at.entry(b.a).or_default().push(i);
        at.entry(b.b).or_default().push(i);
    }
    let corners: Vec<u32> = at.iter().filter(|x| x.1.len() == 2).map(|x| *x.0).collect();
    for v in corners {
        let [i, j] = at[&v][..] else { continue };
        if i == j {
            continue;
        }
        // Both run u to v to w; the second is turned round when it runs the other way.
        let turned = |b: &Border, from: bool| (b.a == v) == from;
        let (flip_i, flip_j) = (!turned(&borders[i], false), !turned(&borders[j], true));
        let names = |b: &Border, flip: bool| if flip { [b.names[1].clone(), b.names[0].clone()] } else { b.names.clone() };
        let (ni, nj) = (names(&borders[i], flip_i), names(&borders[j], flip_j));
        let u = if flip_i { borders[i].b } else { borders[i].a };
        let w = if flip_j { borders[j].a } else { borders[j].b };
        let (p, q) = (&points[u as usize], &points[w as usize]);
        let Some(d) = way(p, q) else { continue };
        let mut passed: Vec<u32> = borders[i].passed.iter().chain(&borders[j].passed).copied().collect();
        passed.push(v);
        let here = &points[v as usize];
        let on = |x: &Vec2| (x[0] - p[0]) * d[0] + (x[1] - p[1]) * d[1];
        let between = on(here) > 0.0 && on(here) < on(q);
        if ni != nj || !between || !passed.iter().all(|x| off_line(&points[*x as usize], p, &d) <= STRAIGHT_FT) {
            continue;
        }
        // Two borders between the same two corners would leave a face with no width.
        if at[&u].iter().any(|k| *k != i && *k != j && !borders[*k].gone && [(u, w), (w, u)].contains(&(borders[*k].a, borders[*k].b))) {
            continue;
        }
        let cells = if flip_i { [borders[i].cells[1], borders[i].cells[0]] } else { borders[i].cells };
        borders[i] = Border { a: u, b: w, cells, names: ni, passed, gone: false };
        borders[j].gone = true;
        if let Some(l) = at.get_mut(&w) {
            l.iter_mut().filter(|k| **k == j).for_each(|k| *k = i);
        }
    }
}

/// A floor or a ceiling: the flat area whose border runs along `ends`, itself on their left, cut into faces.
pub(super) fn flat(out: &mut Vec<Side>, points: &[Vec2], ends: &[(u32, u32)], of: Of, height: &dyn Fn(u32) -> f64, down: bool) -> Result<(), SohError> {
    let mut seen: BTreeMap<u32, u32> = BTreeMap::new();
    let mut corners: Vec<u32> = vec![];
    let mut place = |v: u32| {
        *seen.entry(v).or_insert_with(|| {
            corners.push(v);
            corners.len() as u32 - 1
        })
    };
    let segments: Vec<[u32; 2]> = ends.iter().map(|e| [place(e.0), place(e.1)]).collect();
    let at: Vec<Vec2> = corners.iter().map(|v| points[*v as usize]).collect();
    let tall: Vec<Vec3> = corners.iter().zip(&at).map(|(v, p)| [p[0], p[1], height(*v)]).collect();
    let inside = |p: &Vec2| {
        let mut odd = false;
        for [i, j] in &segments {
            let (a, b) = (&at[*i as usize], &at[*j as usize]);
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
                odd = !odd;
            }
        }
        odd
    };
    let mut tris: Vec<[u32; 3]> = triangulate(&at, &segments, "the room's floor")?.tris;
    tris.retain(|t| {
        let p = t.map(|i| at[i as usize]);
        inside(&[(p[0][0] + p[1][0] + p[2][0]) / 3.0, (p[0][1] + p[1][1] + p[2][1]) / 3.0]) && !tri_collapsed(&t.map(|i| tall[i as usize]))
    });
    for q in paired(&tris, &tall) {
        let mut corners: Vec<Vec3> = q.iter().map(|i| tall[*i as usize]).collect();
        if down {
            corners.reverse();
        }
        out.push(Side { of, corners });
    }
    Ok(())
}

/// Triangles joined two by two into flat four-sided faces that bulge at each corner, where they can be.
fn paired(tris: &[[u32; 3]], at: &[Vec3]) -> Vec<Vec<u32>> {
    let mut by: HashMap<(u32, u32), usize> = HashMap::new();
    for (i, t) in tris.iter().enumerate() {
        by.extend((0..3).map(|k| ((t[k], t[(k + 1) % 3]), i)));
    }
    let bulges = |q: &[u32; 4]| {
        (0..4).all(|k| {
            let [a, b, c] = [q[k], q[(k + 1) % 4], q[(k + 2) % 4]].map(|i| &at[i as usize]);
            let (d, e) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
            cross2(&d, &e) > 1e-3 * hypot2(d[0], d[1]) * hypot2(e[0], e[1])
        })
    };
    let level = |q: &[u32; 4]| {
        let [a, b, c, d] = q.map(|i| at[i as usize]);
        let n = crate::vec3::cross(&crate::vec3::sub(&b, &a), &crate::vec3::sub(&c, &a));
        let l = crate::vec3::length(&n);
        l > 0.0 && (crate::vec3::dot(&n, &crate::vec3::sub(&d, &a)) / l).abs() <= 1e-7
    };
    let mut done = vec![false; tris.len()];
    let mut out = vec![];
    for (i, t) in tris.iter().enumerate() {
        if std::mem::replace(&mut done[i], true) {
            continue;
        }
        // The longest side first: it is a diagonal most often.
        let long = |k: usize| {
            let (a, b) = (&at[t[k] as usize], &at[t[(k + 1) % 3] as usize]);
            hypot2(a[0] - b[0], a[1] - b[1])
        };
        let mut sides = [0, 1, 2];
        sides.sort_by(|a, b| long(*b).total_cmp(&long(*a)));
        let found = sides.iter().find_map(|k| {
            let (a, b, c) = (t[*k], t[(k + 1) % 3], t[(k + 2) % 3]);
            let j = *by.get(&(b, a)).filter(|j| !done[**j])?;
            let d = *tris[j].iter().find(|x| **x != a && **x != b)?;
            let q = [a, d, b, c];
            (bulges(&q) && level(&q)).then_some((j, q))
        });
        match found {
            Some((j, q)) => {
                done[j] = true;
                out.push(q.to_vec());
            }
            None => out.push(t.to_vec()),
        }
    }
    out
}

/// A wall between its heights at both ends, `at_a` and `at_b` from the bottom up, every one a corner of its faces.
fn upright(out: &mut Vec<Side>, s: &Stretch, at_a: &[f64], at_b: &[f64]) {
    let (a, b) = (|z: f64| [s.a[0], s.a[1], z], |z: f64| [s.b[0], s.b[1], z]);
    let (mut i, mut j) = (0, 0);
    while i + 1 < at_a.len() || j + 1 < at_b.len() {
        let (up_a, up_b) = (i + 1 < at_a.len(), j + 1 < at_b.len());
        // Both sides as many steps from the top: a four-sided face; else a triangle on the side with more.
        let (more_a, more_b) = (at_a.len() - i, at_b.len() - j);
        let corners = if up_a && up_b && more_a == more_b {
            (i, j) = (i + 1, j + 1);
            vec![a(at_a[i - 1]), b(at_b[j - 1]), b(at_b[j]), a(at_a[i])]
        } else if more_a > more_b {
            i += 1;
            vec![a(at_a[i - 1]), b(at_b[j]), a(at_a[i])]
        } else {
            j += 1;
            vec![a(at_a[i]), b(at_b[j - 1]), b(at_b[j])]
        };
        out.push(Side { of: s.of, corners });
    }
}
