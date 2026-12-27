// SPDX-License-Identifier: MIT
//! The parts at a plane, as closed outlines.
//!
//! **Coordinates.** A section is drawn on `u` (right) and `v` (up), and a point p of it is [p·u, p·v] in feet, from the ship's own origin. So on
//! a plane across an axis the numbers of a section are the ship's own: across x they are [y, z], across y [x, z], across z [x, y].

use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::geometry::joins::solid::{solids_named, solids_of, Solid, Solids};
use crate::geometry::section::flat::{area_of_cell, border};
use crate::geometry::section::relate::{relate, Relation};
use crate::geometry::section::Welded;
use crate::interior::plan::{arrange, PlanArea, PlanOutline, STEPS_PER_FT};
use crate::js::jsmath::hypot2;
use crate::js::jsnum::{js_max, js_min};
use crate::model::edit::State;
use crate::model::index::QuickMap;
use crate::render::cameras::looking;
use crate::vec3::{add_scaled, area_twice, cross, cross2, dot, length, lerp, sub, unit_recip_over, Vec2, Vec3};
use std::sync::Arc;

/// A plane to slice at, and how the slice lies on a picture.
#[derive(Clone, Debug)]
pub struct SectionPlane {
    /// Any point on it.
    pub at: Vec3,
    /// The picture's right and up, of length 1 and square to each other.
    pub u: Vec3,
    pub v: Vec3,
    /// u × v: toward who looks at it.
    pub normal: Vec3,
}

impl SectionPlane {
    /// The plane through `at` square to `normal`, seen from the side the normal points to. Bow or up is up on the picture: z, or y for a plane that lies level.
    /// Square to an axis, with a normal either way, both directions of the picture are the ship's own, so that numbers grow right and up:
    /// across x (y right, z up, seen from starboard), across y (x right, z up, seen from astern), across z (x right, y up, seen from above).
    pub fn new(at: Vec3, normal: Vec3) -> Result<SectionPlane, SohError> {
        let len = dot(&normal, &normal).sqrt();
        let Some(n) = unit_recip_over(&normal, len, 1e-9).filter(|n| n.iter().chain(&at).all(|x| x.is_finite())) else {
            return Err(SohError::new("a section needs a point and a direction that isn't 0, 0, 0, each three finite numbers"));
        };
        const ACROSS: [[Vec3; 3]; 3] = [
            [[0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]],
            [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]],
            [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        ];
        if let Some([u, v, normal]) = (0..3).find(|k| n[*k].abs() > 1.0 - 1e-12).map(|k| ACROSS[k]) {
            return Ok(SectionPlane { at, u, v, normal });
        }
        let b = looking(&n.map(|x| -x), &[0.0, 0.0, 1.0]);
        Ok(SectionPlane { at, u: b.right, v: b.up, normal: n })
    }

    /// Where a point of the plane is on the section.
    pub fn on(&self, p: &Vec3) -> Vec2 {
        [dot(p, &self.u), dot(p, &self.v)]
    }

    /// The point of the ship that a place on the section is.
    pub fn in_ship(&self, q: &Vec2) -> Vec3 {
        let off = dot(&self.at, &self.normal);
        [0, 1, 2].map(|k| self.u[k] * q[0] + self.v[k] * q[1] + self.normal[k] * off)
    }
}

/// One outline of a part's section.
#[derive(Clone, Debug)]
pub struct SectionLoop {
    /// u and v of each point in turn, feet: `[u0, v0, u1, v1, ...]`; of a closed one the first is not said again. A line that isn't closed but runs round to
    /// its start says it again.
    pub points: Arc<[f64]>,
    /// False for a piece of a part that isn't closed there: a line, with nothing filled.
    pub closed: bool,
    /// The edge of a hole in the outline round it. Outer ones run counter-clockwise, holes clockwise.
    pub hole: bool,
}

/// A part's section.
#[derive(Clone, Debug)]
pub struct SectionPart {
    pub part: PartId,
    pub loops: Vec<SectionLoop>,
    /// Holes taken off.
    pub area_ft2: f64,
}

#[derive(Clone, Debug)]
pub struct Section {
    /// The plane asked for. When a face lies in it, `at` is `HAIR_FT` further along the normal, which is how the words know: the outlines are those a hair to that
    /// side, in the numbers of the plane asked for.
    pub plane: SectionPlane,
    /// Those the plane cuts, in the order they were asked for, else in file order. Empty when it cuts none.
    pub parts: Vec<SectionPart>,
    pub relations: Vec<Relation>,
    /// Pairs of parts near each other that weren't looked at, as there are too many.
    pub left: u32,
}

/// A corner this near the plane lies on it.
const ON_FT: f64 = 1e-4;
/// How far past the plane asked for a section is said to be when a face lies in that plane.
pub const HAIR_FT: f64 = 1e-4;
/// How far off a straight side a point between its ends may be and be left out.
const STRAIGHT_FT: f64 = 1e-6;

/// The section of `parts` (None: `Solids::Built`) at a plane.
pub fn section(on: &State, plane: &SectionPlane, parts: Option<&[PartId]>) -> Result<Section, SohError> {
    let solids = match parts {
        Some(ids) => solids_named(on, ids)?,
        None => solids_of(on, Solids::Built)?,
    };
    let (mut cut, mut in_plane) = (vec![], false);
    for s in solids {
        let (part, lies) = slice(&s, plane);
        in_plane |= lies;
        cut.extend(part.map(|p| (s, p)));
    }
    let (relations, left) = relate(&cut, plane);
    let at = if in_plane { add_scaled(&plane.at, &plane.normal, HAIR_FT) } else { plane.at };
    Ok(Section { plane: SectionPlane { at, ..plane.clone() }, parts: cut.into_iter().map(|(_, p)| p).collect(), relations, left })
}

/// One solid at a plane; None where it doesn't reach the plane. A face that lies in the plane is taken as a hair to the side the normal points away from.
pub fn sliced(s: &Solid, plane: &SectionPlane) -> Option<SectionPart> {
    slice(s, plane).0
}

/// `sliced`, and whether a face of the solid lies in the plane.
///
/// Every corner is above the plane or not, and one on it is not. So each triangle the plane cuts gives one piece, from one of its edges to another, and
/// two triangles on an edge give the same point there: a closed solid gives closed outlines, whatever lies in the plane.
pub(super) fn slice(s: &Solid, plane: &SectionPlane) -> (Option<SectionPart>, bool) {
    let n = &plane.normal;
    let off = dot(&plane.at, n);
    let reach = |pick: fn(f64, f64) -> f64| (0..3).fold(-off, |h, k| h + pick(s.box_.min[k] * n[k], s.box_.max[k] * n[k]));
    if !(reach(js_min) <= ON_FT && reach(js_max) >= -ON_FT) {
        return (None, false);
    }
    let w = Welded::of(&s.mesh);
    let height: Vec<f64> = w.at.iter().map(|p| dot(p, n) - off).map(|h| if h.abs() <= ON_FT { 0.0 } else { h }).collect();
    let h = |i: u32| height[i as usize];
    let mut nodes = Nodes { by_edge: QuickMap::default(), at: vec![] };
    let mut pieces: Vec<[u32; 2]> = vec![];
    let mut in_plane = false;
    for t in &w.tris {
        if t.iter().all(|i| h(*i) == 0.0) {
            let [a, b, c] = t.map(|i| w.at[i as usize]);
            in_plane |= length(&cross(&sub(&b, &a), &sub(&c, &a))) > STRAIGHT_FT;
            continue;
        }
        // Stored clockwise as seen from outside: from the edge that goes up to the one that goes down, the solid is on the left.
        let [mut from, mut to] = [None; 2];
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            match (h(a) > 0.0, h(b) > 0.0) {
                (false, true) => from = Some((a, b)),
                (true, false) => to = Some((a, b)),
                _ => {}
            }
        }
        if let (Some(from), Some(to)) = (from, to) {
            let ends = [from, to].map(|(a, b)| {
                let (a, b) = (a.min(b), a.max(b));
                nodes.on_edge((a, b), || {
                    let (p, q, x, y) = (&w.at[a as usize], &w.at[b as usize], h(a), h(b));
                    // One on the plane is the place itself, to the last bit.
                    plane.on(&if x == 0.0 {
                        *p
                    } else if y == 0.0 {
                        *q
                    } else {
                        lerp(p, q, x / (x - y))
                    })
                })
            });
            if ends[0] != ends[1] {
                pieces.push(ends);
            }
        }
    }
    let chains = chained(&pieces, &nodes.at).into_iter().map(|(c, round)| (c.iter().map(|i| nodes.at[*i as usize]).collect::<Vec<Vec2>>(), round));
    let mut loops: Vec<SectionLoop> = if s.closed {
        // Its chains all come round; a stray one, of a mesh that isn't what it says, bounds nothing.
        settled(chains.filter(|c| c.1).map(|c| tidy(c.0, true)).filter(|l| l.len() > 2 && area_twice(l).abs() > 1e-9).collect()).iter().map(|l| SectionLoop::round(l)).collect()
    } else {
        let open = |(mut points, round): (Vec<Vec2>, bool)| {
            points.extend(points.first().copied().filter(|_| round));
            let points = tidy(points, false);
            (points.len() > 1).then(|| SectionLoop { points: points.concat().into(), closed: false, hole: false })
        };
        chains.filter_map(open).collect()
    };
    if loops.is_empty() {
        return (None, in_plane);
    }
    let size = |l: &SectionLoop| area_twice(&l.corners()).abs();
    loops.sort_by(|a, b| size(b).total_cmp(&size(a)));
    let area_ft2 = if s.closed { loops.iter().map(|l| area_twice(&l.corners()) / 2.0).sum() } else { 0.0 };
    (Some(SectionPart { part: s.part, loops, area_ft2 }), in_plane)
}

impl SectionLoop {
    /// A closed outline: a hole when it runs clockwise.
    pub(super) fn round(points: &[Vec2]) -> SectionLoop {
        SectionLoop { points: points.concat().into(), closed: true, hole: area_twice(points) < 0.0 }
    }

    /// Its points in turn.
    pub(super) fn corners(&self) -> Vec<Vec2> {
        self.points.as_chunks::<2>().0.to_vec()
    }
}

/// The places where the plane cuts the edges of a mesh, each once.
struct Nodes {
    by_edge: QuickMap<u64, u32>,
    at: Vec<Vec2>,
}

impl Nodes {
    fn on_edge(&mut self, (a, b): (u32, u32), place: impl FnOnce() -> Vec2) -> u32 {
        let at = &mut self.at;
        *self.by_edge.entry(u64::from(a) << 32 | u64::from(b)).or_insert_with(|| {
            at.push(place());
            at.len() as u32 - 1
        })
    }
}

/// Pieces put end to end, each way as most of their length runs; true for one that comes back to its start, which isn't said again.
fn chained(pieces: &[[u32; 2]], at: &[Vec2]) -> Vec<(Vec<u32>, bool)> {
    let mut by_node: Vec<Vec<u32>> = vec![vec![]; at.len()];
    for (i, p) in pieces.iter().enumerate() {
        p.iter().for_each(|n| by_node[*n as usize].push(i as u32));
    }
    let mut used = vec![false; pieces.len()];
    let mut out = vec![];
    // From the open ends first, so that an open line is one line.
    let ends = (0..at.len() as u32).filter(|n| by_node[*n as usize].len() % 2 == 1);
    let starts: Vec<u32> = ends.chain(pieces.iter().map(|p| p[0])).collect();
    for start in starts {
        let (mut chain, mut here, mut along, mut round) = (vec![start], start, 0.0, false);
        loop {
            let free = |way: usize| by_node[here as usize].iter().copied().find(|i| !used[*i as usize] && pieces[*i as usize][way] == here);
            let Some((i, way)) = free(0).map(|i| (i, 0)).or_else(|| free(1).map(|i| (i, 1))) else { break };
            used[i as usize] = true;
            let next = pieces[i as usize][1 - way];
            let (p, q) = (&at[here as usize], &at[next as usize]);
            along += hypot2(q[0] - p[0], q[1] - p[1]) * if way == 0 { 1.0 } else { -1.0 };
            here = next;
            if here == start {
                round = true;
                break;
            }
            chain.push(here);
        }
        if chain.len() < 2 {
            continue;
        }
        if along < 0.0 {
            chain.reverse();
        }
        out.push((chain, round));
    }
    out
}

/// Points without those that are twice there or lie on the straight way between their neighbors.
fn tidy(points: Vec<Vec2>, round: bool) -> Vec<Vec2> {
    let same = |a: &Vec2, b: &Vec2| (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9;
    let between = |a: &Vec2, b: &Vec2, c: &Vec2| {
        let (ab, bc, ac) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]], [c[0] - a[0], c[1] - a[1]]);
        ab[0] * bc[0] + ab[1] * bc[1] > 0.0 && cross2(&ab, &ac).abs() <= STRAIGHT_FT * hypot2(ac[0], ac[1])
    };
    let mut out: Vec<Vec2> = Vec::with_capacity(points.len());
    for p in &points {
        if out.last().is_some_and(|l| same(l, p)) {
            continue;
        }
        while matches!(&out[..], [.., a, b] if between(a, b, p)) {
            out.pop();
        }
        out.push(*p);
    }
    if round {
        while matches!(&out[..], [a, _, .., b] if same(a, b)) || matches!(&out[..], [c, .., a, b] if between(a, b, c)) {
            out.pop();
        }
        while matches!(&out[..], [b, c, .., a] if between(a, b, c)) {
            out.remove(0);
        }
    }
    out
}

/// A closed solid's outlines so that each place in it is in once: as they are where none lies over another, else the outline round all of them. One
/// that is inside out is turned.
fn settled(mut loops: Vec<Vec<Vec2>>) -> Vec<Vec<Vec2>> {
    if loops.iter().map(|l| area_twice(l)).sum::<f64>() < 0.0 {
        loops.iter_mut().for_each(|l| l.reverse());
    }
    let areas: Vec<f64> = loops.iter().map(|l| area_twice(l) / 2.0).collect();
    let around: f64 = loops.iter().map(|l| l.iter().zip(l.iter().cycle().skip(1)).map(|(a, b)| hypot2(b[0] - a[0], b[1] - a[1])).sum::<f64>()).sum();
    let named: Vec<PlanOutline> = loops.iter().zip(0..).map(|(l, id)| PlanOutline { id, points: l.clone() }).collect();
    let Ok(map) = arrange(&named) else { return loops };
    let holds = |c: &PlanArea| c.over.iter().map(|i| if areas[*i as usize] < 0.0 { -1 } else { 1 }).sum::<i32>() != 0;
    let filled: f64 = map.cells.iter().filter(|c| holds(c)).map(|c| area_of_cell(&map, c)).sum();
    // The map is in thousandths of a foot.
    if (filled - areas.iter().sum::<f64>()).abs() <= around / STEPS_PER_FT + 1e-6 {
        return loops;
    }
    let border = border(&map, |c| u8::from(holds(c)));
    border.iter().map(|ring| tidy(ring.iter().map(|(p, _)| map.points[*p as usize]).collect(), true)).filter(|l| l.len() > 2).collect()
}
