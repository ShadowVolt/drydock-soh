// SPDX-License-Identifier: MIT
//! The volume of each part, and what is counted twice where parts lie in each other. By the shapes themselves, not by the game's way (geometry/volume.rs, which
//! sets the ship's hull volume and has totals alone).
//!
//! **Beside the game's hull volume**, which stays what counts. The game takes the least of three figures: the outlines of each hull from above, the side and the front
//! multiplied together and summed over the hulls; the points of a 1 m grid inside any hull's three outlines; the box round them all. An outline sees no hollow
//! and no hole that another part of the hull covers, so a shelled hull is full there and holds its walls alone here. For solid shapes without hollows `together_m3` goes with
//! the grid's figure, which has each place once, and the parts' sum with the first figure, which has shared places as often as there are parts.
//! So `twice_m3` is what comes on top in the game too where the first is the least.
//!
//! **How.** A closed part's own volume is exact, from its triangles. What two share is found with lines through both, side by side in one direction: along each the
//! stretches inside both are exact, and between the lines they change evenly, but for the corners. The direction is slanted so that hardly a face runs along it.
//! Two that are convex, as most small parts are, are cut to what they share instead, which is exact and quicker. All answers are kept by the parts' shapes.

use crate::build::hull::kernel::plane_axes;
use crate::checks::data::CUBIC_FEET_PER_CUBIC_METER;
use crate::checks::kept::{Kept, ALWAYS};
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::geometry::joins::solid::Solid;
use crate::geometry::section::Welded;
use crate::geometry::walls::boxes_meet;
use crate::js::jsnum::{js_max, js_min};
use crate::rev::Rev;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use crate::vec3::{cross, dot, sub, unit_div, Bounds, Vec2, Vec3};

#[derive(Clone, Debug)]
pub struct PartVolume {
    pub part: PartId,
    /// Cubic meters, as the hull volume is given in the game. None for a part that isn't closed.
    pub m3: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct SharedVolume {
    pub a: PartId,
    pub b: PartId,
    /// What both hold, cubic meters.
    pub m3: f64,
}

#[derive(Clone, Debug, Default)]
pub struct PartVolumes {
    /// In the order given.
    pub parts: Vec<PartVolume>,
    /// Every two that share more than 0.1 m³, the most first.
    pub shared: Vec<SharedVolume>,
    /// The volume of all of them together, each place counted once.
    pub together_m3: f64,
    /// The parts' volumes summed, less `together_m3`.
    pub twice_m3: f64,
}

/// Two that share no more are left out of `PartVolumes::shared`. They count in the totals.
const LEAST_SHARED_M3: f64 = 0.1;
/// Which way the lines run (made a unit vector): along no axis and on no diagonal.
const ALONG: Vec3 = [0.4817, 0.6129, 0.6263];
/// Lines through a region: this many, and `LINES_A_FT3` for each cubic foot of the box round it, up to `LINES`, as what counts is a tenth of a cubic meter or a hundredth of
/// the volume; more in a large one so that they are a foot apart, up to the most; and through what they found `FINER` times as many.
const LEAST_LINES: f64 = 600.0;
const LINES_A_FT3: f64 = 2.0;
const LINES: f64 = 10_000.0;
const MOST_LINES: f64 = 90_000.0;
const FINER: f64 = 4.0;
/// A part with more triangles isn't tried for being convex.
const CONVEX_TRIS: usize = 300;
/// A corner this far past a face's plane is on it.
const FLAT_FT: f64 = 1e-6;

/// The volumes of some solids, to 1 % or 0.1 m³, whichever is more.
pub fn part_volumes(solids: &[Solid]) -> Result<PartVolumes, SohError> {
    let bodies: Vec<Option<Arc<Body>>> = solids.iter().map(|s| s.closed.then(|| Body::kept(s))).collect();
    let parts: Vec<PartId> = solids.iter().filter(|s| s.closed).map(|s| s.part).collect();
    let closed: Vec<&Body> = bodies.iter().flatten().map(|b| &**b).collect();
    let cubic_meters = |ft3: f64| ft3 / CUBIC_FEET_PER_CUBIC_METER;
    // Every two whose boxes meet, by their places in `closed`, and what they share. Those of one part in several others are what can be in three at once.
    let mut pairs: Vec<(usize, usize, f64)> = vec![];
    for (j, b) in closed.iter().enumerate() {
        for (i, a) in closed[..j].iter().enumerate().filter(|(_, a)| boxes_meet(a.box_, b.box_, None)) {
            let ft3 = shared_by(a, b);
            if ft3 > 0.0 {
                pairs.push((i, j, ft3));
            }
        }
    }
    let several: Vec<&Body> = thrice_met(&closed, &pairs).into_iter().map(|k| closed[k]).collect();
    // A place in m parts is in m (m - 1) / 2 pairs and counted m - 1 times too often: this is the difference.
    let over = |held: usize| if held > 2 { ((held - 1) * (held - 2) / 2) as f64 } else { 0.0 };
    let thrice = || {
        let all = several.iter().fold([[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]], |r, b| round_both(&r, &seen(&b.box_)));
        through(&several, all, LINES, |_, held| over(held))
    };
    let thrice = if several.len() > 2 { SHARED.get_or(together(several.iter().map(|b| b.shape)), ALWAYS, || Ok(thrice()))? } else { 0.0 };

    let twice_ft3 = js_max(pairs.iter().map(|p| p.2).sum::<f64>() - thrice, 0.0);
    let own_ft3: f64 = closed.iter().map(|b| b.ft3).sum();
    let mut shared: Vec<SharedVolume> = pairs
        .iter()
        .map(|(i, j, ft3)| SharedVolume { a: parts[*i], b: parts[*j], m3: cubic_meters(*ft3) })
        .filter(|s| s.m3 > LEAST_SHARED_M3)
        .collect();
    shared.sort_by(|x, y| y.m3.total_cmp(&x.m3));
    Ok(PartVolumes {
        parts: solids.iter().zip(&bodies).map(|(s, b)| PartVolume { part: s.part, m3: b.as_ref().map(|b| cubic_meters(b.ft3)) }).collect(),
        shared,
        together_m3: cubic_meters(js_max(own_ft3 - twice_ft3, 0.0)),
        twice_m3: cubic_meters(twice_ft3),
    })
}

type Rect = [Vec2; 2];

fn round_both(a: &Rect, b: &Rect) -> Rect {
    [[0, 1].map(|k| js_min(a[0][k], b[0][k])), [0, 1].map(|k| js_max(a[1][k], b[1][k]))]
}

/// Two ways across the lines and the way along them.
fn axes() -> [Vec3; 3] {
    let along = unit_div(&ALONG);
    let [u, v] = plane_axes(&along);
    [u, v, along]
}

/// A box as the lines see it.
fn seen(b: &Bounds) -> Rect {
    let [u, v, _] = axes();
    let corners = (0..8).map(|c| [0, 1, 2].map(|k| if c >> k & 1 == 1 { b.max[k] } else { b.min[k] }));
    corners.map(|p| [dot(&p, &u), dot(&p, &v)]).fold([[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]], |r, p| round_both(&r, &[p, p]))
}

/// What some shapes share, by the last made of them and a number for all.
static SHARED: Kept<f64, (Rev, u64)> = Kept::new(20_000);

fn together(shapes: impl Iterator<Item = Rev>) -> (Rev, u64) {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let mut last = Rev(0);
    for s in shapes {
        s.0.hash(&mut h);
        last = last.max(s);
    }
    (last, h.finish())
}

/// The cubic feet two bodies share, whose boxes meet.
fn shared_by(a: &Body, b: &Body) -> f64 {
    let both = Bounds { min: [0, 1, 2].map(|k| js_max(a.box_.min[k], b.box_.min[k])), max: [0, 1, 2].map(|k| js_min(a.box_.max[k], b.box_.max[k])) };
    let size = (0..3).map(|k| both.max[k] - both.min[k]).product::<f64>();
    if !(size > 0.0) {
        return 0.0;
    }
    let find = || match (&a.planes, &b.planes) {
        (Some(p), Some(q)) => convex_shared(a, p, b, q),
        _ => through(&[a, b], seen(&both), lines_for(size), |_, held| if held == 2 { 1.0 } else { 0.0 }),
    };
    SHARED.get_or(together([a.shape, b.shape].into_iter()), ALWAYS, || Ok(find())).unwrap_or(0.0)
}

fn lines_for(ft3: f64) -> f64 {
    js_min(LEAST_LINES + LINES_A_FT3 * ft3, LINES)
}

/// Of two convex bodies: the surface of what they share is what of each one's lies behind the other's planes, and its volume is summed from there. Of faces of the
/// two in one plane that look the same way the second's are left out.
fn convex_shared(a: &Body, of_a: &[Plane], b: &Body, of_b: &[Plane]) -> f64 {
    let o = [0, 1, 2].map(|k| (js_max(a.box_.min[k], b.box_.min[k]) + js_min(a.box_.max[k], b.box_.max[k])) / 2.0);
    let axes = axes();
    let o = axes.map(|x| dot(&o, &x));
    let mut six = 0.0;
    for (body, own, other, first) in [(a, of_a, of_b, true), (b, of_b, of_a, false)] {
        for (t, k) in body.tris.iter().zip(&body.on) {
            let Some(n) = own.get(*k) else { continue };
            let mut poly = vec![t[0], t[1], t[2]];
            for m in other {
                let level = poly.iter().all(|p| (dot(p, &m.n) - m.d).abs() <= FLAT_FT);
                if level {
                    if !first || dot(&m.n, &n.n) < 0.0 {
                        poly.clear();
                    }
                } else {
                    poly = behind(poly, m);
                }
                if poly.len() < 3 {
                    break;
                }
            }
            for k in 1..poly.len().max(1) - 1 {
                let [p, q, r] = [poly[0], poly[k], poly[k + 1]].map(|p| sub(&p, &o));
                six -= dot(&p, &cross(&q, &r)) * body.turn;
            }
        }
    }
    js_max(six / 6.0, 0.0)
}

/// What of a flat outline lies behind a plane.
fn behind(poly: Vec<Vec3>, m: &Plane) -> Vec<Vec3> {
    let off = |p: &Vec3| dot(p, &m.n) - m.d;
    let mut out = Vec::with_capacity(poly.len() + 1);
    for (i, p) in poly.iter().enumerate() {
        let q = &poly[(i + 1) % poly.len()];
        let (x, y) = (off(p), off(q));
        if x <= 0.0 {
            out.push(*p);
        }
        if (x <= 0.0) != (y <= 0.0) {
            out.push(crate::vec3::lerp(p, q, x / (x - y)));
        }
    }
    out
}

/// The bodies that may be in one place with two others: those of any three whose boxes have a place in common.
fn thrice_met(closed: &[&Body], pairs: &[(usize, usize, f64)]) -> Vec<usize> {
    let mut met: Vec<HashSet<usize>> = vec![HashSet::new(); closed.len()];
    for (i, j, _) in pairs {
        met[*i].insert(*j);
        met[*j].insert(*i);
    }
    let meet = |i: usize, j: usize, k: usize| {
        let three = [i, j, k].map(|x| closed[x].box_);
        (0..3).all(|c| three.iter().fold(f64::NEG_INFINITY, |m, b| js_max(m, b.min[c])) < three.iter().fold(f64::INFINITY, |m, b| js_min(m, b.max[c])))
    };
    let mut out = vec![false; closed.len()];
    for (i, j, _) in pairs {
        for k in met[*i].iter().copied().filter(|k| met[*j].contains(k)) {
            if !(out[*i] && out[*j] && out[k]) && meet(*i, *j, k) {
                [*i, *j, k].iter().for_each(|x| out[*x] = true);
            }
        }
    }
    (0..closed.len()).filter(|k| out[*k]).collect()
}

/// A face's plane as the lines see it: the way out of the body, and how far along that it is.
struct Plane {
    n: Vec3,
    d: f64,
}

/// A closed part's shape.
struct Body {
    shape: Rev,
    box_: Bounds,
    /// Its triangles' corners as the lines see them: across, across, along. Welded, so that two triangles on an edge have the same numbers there.
    tris: Vec<[Vec3; 3]>,
    /// 1, or -1 for one that is inside out.
    turn: f64,
    /// Its own volume, each place once.
    ft3: f64,
    /// Of a convex one its planes, each once, and for each triangle which it is in; one with no area is in none.
    planes: Option<Vec<Plane>>,
    on: Vec<usize>,
}

static BODIES: Kept<Arc<Body>> = Kept::new(4000);

impl Body {
    fn kept(s: &Solid) -> Arc<Body> {
        let shape = s.mesh.shape.rev;
        BODIES.get(shape, ALWAYS).unwrap_or_else(|| {
            let b = Arc::new(Body::of(s));
            BODIES.put(shape, ALWAYS, b.clone());
            b
        })
    }

    /// Finds the planes of one that is convex.
    fn look_convex(&mut self, corners: &[Vec3]) {
        if self.tris.len() > CONVEX_TRIS {
            return;
        }
        let mut planes: Vec<Plane> = vec![];
        let mut on = Vec::with_capacity(self.tris.len());
        for [a, b, c] in &self.tris {
            // Stored clockwise as seen from outside.
            let n = cross(&sub(c, a), &sub(b, a)).map(|x| x * self.turn);
            let l = dot(&n, &n).sqrt();
            if !(l > 1e-9) {
                on.push(usize::MAX);
                continue;
            }
            let n = n.map(|x| x / l);
            let d = dot(a, &n);
            let known = planes.iter().position(|p| [a, b, c].iter().all(|q| (dot(q, &p.n) - p.d).abs() <= FLAT_FT) && dot(&p.n, &n) > 0.0);
            on.push(known.unwrap_or(planes.len()));
            if known.is_none() {
                if corners.iter().any(|p| dot(p, &n) - d > FLAT_FT) {
                    return;
                }
                planes.push(Plane { n, d });
            }
        }
        (self.planes, self.on) = (Some(planes), on);
    }

    fn of(s: &Solid) -> Body {
        let w = Welded::of(&s.mesh);
        let ways = axes();
        let at: Vec<Vec3> = w.at.iter().map(|p| ways.map(|a| dot(p, &a))).collect();
        let o = w.at.first().copied().unwrap_or([0.0; 3]);
        // Stored clockwise as seen from outside, so the sum is the volume's opposite.
        let six = w.tris.iter().map(|t| t.map(|i| sub(&w.at[i as usize], &o))).map(|[a, b, c]| -dot(&a, &cross(&b, &c))).sum::<f64>();
        let turn = if six < 0.0 { -1.0 } else { 1.0 };
        let mut body = Body { shape: s.mesh.shape.rev, box_: s.box_, tris: w.tris.iter().map(|t| t.map(|i| at[i as usize])).collect(), turn, ft3: six.abs() / 6.0, planes: None, on: vec![] };
        body.look_convex(&at);
        // One plane for each face, as many pieces as there are: a convex one of two pieces is two in one place, and the sum shows it.
        if body.planes.is_some() && body.ft3 <= around(&s.box_) * (1.0 + 1e-9) && in_one_piece(&w.tris, w.at.len()) {
            return body;
        }
        body.planes = None;
        // A part of several pieces that lie in each other has that place twice in the sum.
        let again = through(&[&body], seen(&s.box_), lines_for(around(&s.box_)), |w, held| f64::from(w[0]) * turn - held as f64);
        body.ft3 = js_max(body.ft3 - again, 0.0);
        body
    }
}

fn around(b: &Bounds) -> f64 {
    (0..3).map(|k| b.max[k] - b.min[k]).product()
}

/// Whether all triangles hang together by their corners.
fn in_one_piece(tris: &[[u32; 3]], corners: usize) -> bool {
    let mut up: Vec<u32> = (0..corners as u32).collect();
    fn top(up: &mut [u32], mut i: u32) -> u32 {
        while up[i as usize] != i {
            up[i as usize] = up[up[i as usize] as usize];
            i = up[i as usize];
        }
        i
    }
    for t in tris {
        for k in 0..2 {
            let (a, b) = (top(&mut up, t[k]), top(&mut up, t[k + 1]));
            up[a as usize] = b;
        }
    }
    let first = tris.first().map_or(0, |t| top(&mut up, t[0]));
    tris.iter().all(|t| top(&mut up, t[0]) == first)
}

/// `value` of the places in some bodies, summed over the space the lines of a region go through, in cubic feet. `value` is given how often each body is round a
/// place, and how many are at all.
fn through(bodies: &[&Body], over: Rect, least: f64, value: impl Fn(&[i32], usize) -> f64) -> f64 {
    let size = |r: &Rect| (r[1][0] - r[0][0]) * (r[1][1] - r[0][1]);
    let lines = js_min(js_max(js_min(size(&over), MOST_LINES * least / LINES), least), MOST_LINES);
    let (first, found) = lines_through(bodies, &over, lines, &value);
    match found {
        // Once more, closer together, where there is something.
        Some(r) => lines_through(bodies, &r, FINER * least, &value).0,
        None => first,
    }
}

/// Where a line goes into a body or out of it.
struct Pass {
    line: u32,
    along: f64,
    body: u32,
    turn: i32,
}

/// The same with about so many lines, and the region round those that found something, a line's width wider.
fn lines_through(bodies: &[&Body], over: &Rect, lines: f64, value: &impl Fn(&[i32], usize) -> f64) -> (f64, Option<Rect>) {
    let [w, h] = [0, 1].map(|k| over[1][k] - over[0][k]);
    let step = (w * h / lines).sqrt();
    if !(step > 0.0 && step.is_finite()) {
        return (0.0, None);
    }
    let [columns, rows] = [w, h].map(|x| js_max((x / step).ceil(), 1.0));
    if columns * rows > 4.0 * MOST_LINES {
        // A region as good as flat: nothing to speak of is in it.
        return (0.0, None);
    }
    let middle = |i: f64, k: usize| over[0][k] + (i + 0.5) * step;
    // The first line at or past a place, and never past the end.
    let from = |x: f64, k: usize, end: f64| js_min(js_max(((x - over[0][k]) / step - 0.5).ceil(), 0.0), end) as u32;
    let mut passes: Vec<Pass> = vec![];
    for (body, b) in (0..).zip(bodies) {
        for t in &b.tris {
            let low = js_min(js_min(t[0][1], t[1][1]), t[2][1]);
            let high = js_max(js_max(t[0][1], t[1][1]), t[2][1]);
            // A row to either side too: whether an edge crosses one is settled by the edge alone, below.
            for row in from(low, 1, rows).saturating_sub(1)..(from(high, 1, rows) + 1).min(rows as u32) {
                let v = middle(f64::from(row), 1);
                // Where its edges cross the row: the one that goes up and the one that goes down. An edge gives the same place to both its triangles.
                let [mut up, mut down] = [None; 2];
                for k in 0..3 {
                    let (p, q) = (&t[k], &t[(k + 1) % 3]);
                    if (p[1] > v) == (q[1] > v) {
                        continue;
                    }
                    let (lo, hi) = if p[1] > q[1] { (q, p) } else { (p, q) };
                    let s = (v - lo[1]) / (hi[1] - lo[1]);
                    let at = [lo[0] + (hi[0] - lo[0]) * s, lo[2] + (hi[2] - lo[2]) * s];
                    *(if q[1] > p[1] { &mut up } else { &mut down }) = Some(at);
                }
                let (Some(up), Some(down)) = (up, down) else { continue };
                let (l, r, turn) = if up[0] > down[0] { (down, up, 1) } else { (up, down, -1) };
                for column in from(l[0], 0, columns)..from(r[0], 0, columns) {
                    let share = (middle(f64::from(column), 0) - l[0]) / (r[0] - l[0]);
                    passes.push(Pass { line: row * columns as u32 + column, along: l[1] + (r[1] - l[1]) * share, body, turn });
                }
            }
        }
    }
    passes.sort_unstable_by(|a, b| a.line.cmp(&b.line).then(a.along.total_cmp(&b.along)));
    let mut sum = 0.0;
    let mut found: Option<Rect> = None;
    let mut round = vec![0; bodies.len()];
    for line in passes.chunk_by(|a, b| a.line == b.line) {
        let (mut here, mut held) = (0.0, 0);
        for (p, next) in line.iter().zip(line[1..].iter().map(Some).chain([None])) {
            let n = &mut round[p.body as usize];
            held -= usize::from(*n != 0);
            *n += p.turn;
            held += usize::from(*n != 0);
            here += next.map_or(0.0, |x| value(&round, held) * (x.along - p.along));
        }
        // It ends outside everything, but for a mesh that isn't closed after all.
        line.iter().for_each(|p| round[p.body as usize] = 0);
        if here != 0.0 {
            sum += here;
            let at = [middle(f64::from(line[0].line % columns as u32), 0), middle(f64::from(line[0].line / columns as u32), 1)];
            let cell = [at.map(|x| x - 1.5 * step), at.map(|x| x + 1.5 * step)];
            found = Some(found.map_or(cell, |r| round_both(&r, &cell)));
        }
    }
    (sum * step * step, found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::build::box_faces;
    use crate::geometry::section::tests::{joined, open, shelled, solid, solid_of};

    const M3: f64 = 0.028_316_846_6;

    /// To 1 % or 0.1 m³, whichever is more; the volumes here are given in cubic feet.
    fn near(m3: f64, ft3: f64) {
        let want = ft3 * M3;
        assert!((m3 - want).abs() <= f64::max(want * 0.01, 0.1), "{m3} m³ is not {want}");
    }

    fn of(solids: &[Solid]) -> PartVolumes {
        part_volumes(solids).unwrap_or_else(|e| panic!("{}", e.message))
    }

    /// The parts' sum less what is twice there is what they hold together.
    fn adds_up(v: &PartVolumes) {
        let sum: f64 = v.parts.iter().filter_map(|p| p.m3).sum();
        assert!((sum - v.twice_m3 - v.together_m3).abs() < 1e-6);
    }

    #[test]
    fn a_box_has_its_volume_and_a_shelled_one_its_walls() {
        let v = of(&[solid(1, [0.0; 3], [10.0; 3])]);
        assert!((v.parts[0].m3.unwrap() - 28.3168466).abs() < 1e-6);
        assert!((v.together_m3 - 28.3168466).abs() < 1e-6 && v.twice_m3 == 0.0 && v.shared.is_empty());
        let v = of(&[solid_of(1, shelled([0.0; 3], [10.0; 3], 1.0))]);
        assert!((v.parts[0].m3.unwrap() - (1000.0 - 512.0) * M3).abs() < 1e-6);
        assert!(of(&[]).parts.is_empty());
    }

    #[test]
    fn a_corner_two_boxes_share_is_counted_twice() {
        // 4 x 5 x 6 ft of each, 120 ft³.
        let v = of(&[solid(3, [0.0; 3], [10.0; 3]), solid(7, [6.0, 5.0, 4.0], [20.0, 20.0, 20.0])]);
        assert_eq!((v.shared.len(), v.shared[0].a, v.shared[0].b), (1, PartId(3), PartId(7)));
        near(v.shared[0].m3, 120.0);
        assert!((v.twice_m3 - v.shared[0].m3).abs() < 1e-9);
        near(v.together_m3, 1000.0 + 14.0 * 15.0 * 16.0 - 120.0);
        adds_up(&v);
    }

    #[test]
    fn a_thin_plate_in_a_long_hull_shares_what_lies_in_it() {
        // 40 x 60 ft of a plate 0.5 ft thick, 0.2 ft of it in the hull.
        let v = of(&[solid(1, [-50.0, -150.0, -20.0], [50.0, 150.0, 0.0]), solid(2, [-20.0, -30.0, -0.2], [20.0, 30.0, 0.3])]);
        near(v.shared[0].m3, 480.0);
        near(v.parts[1].m3.unwrap(), 1200.0);
        adds_up(&v);
    }

    #[test]
    fn three_boxes_in_one_place_are_two_too_many() {
        let v = of(&[1, 2, 3].map(|id| solid(id, [0.0; 3], [10.0; 3])));
        assert_eq!(v.shared.len(), 3);
        v.shared.iter().for_each(|s| near(s.m3, 1000.0));
        near(v.twice_m3, 2000.0);
        near(v.together_m3, 1000.0);
        adds_up(&v);
    }

    #[test]
    fn a_box_inside_another_is_shared_whole_and_one_in_its_hollow_not_at_all() {
        let inner = || solid(2, [3.0; 3], [7.0; 3]);
        let v = of(&[solid(1, [0.0; 3], [10.0; 3]), inner()]);
        near(v.shared[0].m3, 64.0);
        near(v.together_m3, 1000.0);
        let v = of(&[solid_of(1, shelled([0.0; 3], [10.0; 3], 1.0)), inner()]);
        assert!(v.shared.is_empty() && v.twice_m3 < 0.01);
    }

    #[test]
    fn two_pieces_of_one_part_that_lie_in_each_other_count_once() {
        let two = joined(&[(&box_faces(&[0.0; 3], &[10.0; 3]), false), (&box_faces(&[5.0, 0.0, 0.0], &[15.0, 10.0, 10.0]), false)]);
        let v = of(&[solid_of(1, two)]);
        near(v.parts[0].m3.unwrap(), 1500.0);
        assert!(v.shared.is_empty());
    }

    #[test]
    fn many_small_boxes_in_a_row_are_quick_and_right() {
        let row: Vec<Solid> = (0..500).map(|i| solid(i + 1, [f64::from(i) * 6.0, 0.0, 0.0], [f64::from(i) * 6.0 + 10.0, 10.0, 10.0])).collect();
        let t = std::time::Instant::now();
        let v = of(&row);
        assert!(t.elapsed().as_secs_f64() < 1.0, "{:?}", t.elapsed());
        assert_eq!(v.shared.len(), 499);
        v.shared.iter().for_each(|s| assert!((s.m3 - 400.0 * M3).abs() < 1e-6, "{}", s.m3));
        near(v.together_m3, (499.0 * 6.0 + 10.0) * 100.0);
        adds_up(&v);
    }

    #[test]
    fn convex_parts_share_the_same_by_planes_and_by_lines() {
        let (a, b) = (solid(1, [0.0; 3], [10.0; 3]), solid(2, [4.0, 0.0, -3.0], [13.0, 10.0, 6.0]));
        let (x, y) = (Body::of(&a), Body::of(&b));
        assert!(x.planes.as_ref().is_some_and(|p| p.len() == 6) && y.planes.is_some());
        let by_lines = through(&[&x, &y], seen(&a.box_), LINES, |_, held| if held == 2 { 1.0 } else { 0.0 });
        assert!((shared_by(&x, &y) - 360.0).abs() < 1e-6 && (by_lines - 360.0).abs() < 3.6, "{} {by_lines}", shared_by(&x, &y));
    }

    #[test]
    fn an_open_part_has_no_volume_and_shares_none() {
        let v = of(&[solid(1, [0.0; 3], [10.0; 3]), open(2, [5.0; 3], [15.0; 3])]);
        assert!(v.parts[1].m3.is_none() && v.shared.is_empty() && v.twice_m3 == 0.0);
        near(v.together_m3, 1000.0);
    }
}
