// SPDX-License-Identifier: MIT
//! What lies behind the surface under an edge, and how wide a strip may be for it. Nothing here is ported from the game. Units are feet.
//!
//! A hull is seldom solid: a wall's inner side lies a hand's breadth behind the outer one, and frames, tanks or another solid of the same
//! part may lie nearer still. No walk over the surface comes to them (room.rs). A strip takes the edge's corner off, though, and the wider
//! it is the deeper it goes. So each triangle that lies inside that corner says how wide a strip may be along the stretch of the edge it
//! lies under (`Under`), before any is made. A wall that runs along the edge gives one even width all the way.
//!
//! **The section** of a strip, over flat faces, is the same figure at every width, only larger: a line for a chamfer, else a row of
//! chords. The width at which one of its chords comes to a place grows evenly with that place's distance from the edge, so over a
//! triangle the least is at one of its corners, or where it leaves the space between the two faces.
//!
//! **What doesn't count:** the surface that the edge itself is of, as far as it goes on gently from there and from the edge's two
//! ends: that is for the walks. And a solid that went through that surface near the place before, as a mast through a deck does: it has to
//! go through the strip too (sound.rs has the same rule). Nor does a face that an edge just ends on, as a box's upright does on a deck,
//! nor what the surface itself hides from the edge (`Screen`): a second solid that touches the first from outside, face on face, at the
//! edge's end. Where that end leans back under the edge, such a face comes as near to it as one likes. An edge that ends on an open rim has
//! no end face, but what the rim stands on lies just as one would. And a face of another solid whose own beveled edge lies in the line of
//! this one is taken back from there by its own strip.

use crate::build::hull::bevel::common::DEG;
use crate::build::hull::bevel::one::graph::Graph;
use crate::build::hull::bevel::one::room::{Lid, segments_at};
use crate::build::hull::bevel::one::solids::bodies_of;
use crate::build::hull::bevel::one::sound::through;
use crate::build::hull::kernel::{HullMesh, Tri, TriGrid, center, segment_distance};
use crate::build::hull::surface_walk::{Around, key_of};
use crate::geometry::normals::SMOOTH_CREASE_DEG;
use crate::js::jsmath::{acos, cos, sin, tan};
use crate::vec3::{Vec3, add_scaled, cross, distance, dot, length as len, newell, sub, unit_recip_or_zero as unit};
use std::collections::{BTreeSet, HashMap, HashSet};

/// How far a strip stays off what lies behind the surface, about 4 mm as a line stays off what stops it, or this share of how deep that
/// lies where that is less.
const CLEAR_FT: f64 = 0.0125;
const CLEAR_SHARE: f64 = 0.25;
/// What lies this near the plane of one of the two faces lies on it.
const ON_FT: f64 = 1e-3;
/// How far beside a place a solid may have gone through the surface, in widths, for its rest there not to count.
const NEAR_WIDTHS: f64 = 2.0;
/// The most a section's step turns when no segment count is given, as in room.rs.
const SEGMENT_TURN_DEG: f64 = 20.0;
/// Widths this near each other, as a share of the one asked for, are one.
const SAME_SHARE: f64 = 1e-3;

/// A stretch of an edge, in feet from its end of the lower number, with something under it: the widest strip at its beginning and its end.
#[derive(Clone, Copy, Debug)]
struct Under {
    at: [f64; 2],
    ft: [f64; 2],
}

impl Under {
    fn on(&self, x: f64) -> f64 {
        let long = self.at[1] - self.at[0];
        if long > 0.0 { self.ft[0] + (self.ft[1] - self.ft[0]) * ((x - self.at[0]) / long).clamp(0.0, 1.0) } else { self.ft[0].min(self.ft[1]) }
    }
}

/// What lies under each picked edge.
#[derive(Default)]
pub(super) struct Depths {
    by: HashMap<(u32, u32), Vec<Under>>,
}

/// The two faces beside an edge as a frame: how far along it a place is, and how far from it along each face.
struct Frame {
    from: Vec3,
    along: Vec3,
    long: f64,
    /// The unit ways into the two faces, square to the edge.
    ways: [Vec3; 2],
    /// A place's share of each way is its product with these.
    by: [Vec3; 2],
    /// The angle between the ways, in radians.
    angle: f64,
}

impl Frame {
    fn of(m: &HullMesh, (a, b): (u32, u32), sides: [u32; 2]) -> Option<Frame> {
        let [p, q] = [a, b].map(|v| m.pos[v as usize]);
        let (long, along) = (distance(&p, &q), unit(&sub(&q, &p)));
        let ways = sides.map(|t| {
            let third = m.tris[t as usize].v.into_iter().find(|v| *v != a && *v != b).unwrap_or(a);
            let to = sub(&m.pos[third as usize], &p);
            unit(&add_scaled(&to, &along, -dot(&to, &along)))
        });
        let c = dot(&ways[0], &ways[1]).clamp(-1.0, 1.0);
        let s2 = 1.0 - c * c;
        if long <= 0.0 || s2 < 1e-6 || ways.contains(&[0.0; 3]) {
            return None;
        }
        let by = [0, 1].map(|k| add_scaled(&ways[k], &ways[1 - k], -c).map(|x| x / s2));
        Some(Frame { from: p, along, long, ways, by, angle: acos(c) })
    }

    /// A place as (along the edge, along the first face, along the second).
    fn at(&self, p: &Vec3) -> Vec3 {
        let to = sub(p, &self.from);
        [dot(&to, &self.along), dot(&to, &self.by[0]), dot(&to, &self.by[1])]
    }

    /// The chords of a strip's section in so many segments, at a width of 1: for each what a place's two shares count until they come to
    /// the width, and how far the chord's line is from the edge.
    fn chords(&self, segments: u32) -> Vec<([f64; 2], f64)> {
        let (bend, c, s) = (std::f64::consts::PI - self.angle, cos(self.angle), sin(self.angle));
        let radius = tan(self.angle / 2.0);
        // Round the point as far from both faces as that, from the one's touch to the other's, on the edge's side.
        let place = |k: u32| {
            let turn = bend * f64::from(k) / f64::from(segments);
            [1.0 - radius * sin(turn), radius * (1.0 - cos(turn))]
        };
        (0..segments).map(|k| {
            let ([ax, ay], [bx, by]) = (place(k), place(k + 1));
            let (nx, ny) = (by - ay, ax - bx);
            let one = nx * ax + ny * ay;
            // The first way is the first axis, and the second lies at the angle to it.
            ([nx / one, (nx * c + ny * s) / one], (one / (nx * nx + ny * ny).sqrt()).abs())
        }).collect()
    }
}

/// What a triangle of the edge's own surface hides from the edge: all that lies on it and behind it, seen square to the edge from there.
/// Told by planes, of which a hidden place lies on the far side of each: the triangle's own; one through each of its sides, that leads
/// away from the edge there; and one square to the edge, where the triangle's plane comes to it. As frames have places, lengths are shares.
struct Screen(Vec<(Vec3, f64)>);

impl Screen {
    /// `near`: places nearer than this to a plane are on its far side. None for a triangle that lies nowhere between the edge's two faces, or
    /// that is seen from its side.
    fn of(shape: &[Vec3; 3], long: f64, near: f64) -> Option<Screen> {
        let l = clipped(&clipped(shape, |p| p[1], 0.0), |p| p[2], 0.0);
        let l = clipped(&clipped(&l, |p| p[0], 0.0), |p| -p[0], -long);
        if !(l.iter().any(|p| p[1] > near) && l.iter().any(|p| p[2] > near)) {
            return None;
        }
        let normal = newell(&l);
        let (area2, middle) = (len(&normal), center(&l));
        let mut n = unit(&normal);
        let mut high = dot(&n, &l[0]);
        // The edge's side of its plane is the near one.
        if n[0] * middle[0] > high {
            (n, high) = (n.map(|x| -x), -high);
        }
        if area2 <= near * near || high - n[0] * middle[0] <= 1e-9 {
            return None;
        }
        let mut out = vec![(n, high - near), ([-n[0], 0.0, 0.0], -high)];
        for (i, p) in l.iter().enumerate() {
            let q = &l[(i + 1) % l.len()];
            let away = [0.0, p[1] + q[1], p[2] + q[2]];
            // One that leads straight away from the edge has that in its plane.
            let side = [cross(&sub(q, p), &away), cross(&[1.0, 0.0, 0.0], &away)].map(|n| unit(&n)).into_iter().find(|n| *n != [0.0; 3] && (dot(n, &middle) - dot(n, p)).abs() > 1e-9);
            let Some(side) = side else { continue };
            let side = if dot(&side, &middle) < dot(&side, p) { side.map(|x| -x) } else { side };
            out.push((side, dot(&side, p) - near));
        }
        Some(Screen(out))
    }

    /// The parts of a flat piece that it doesn't hide.
    fn past(&self, l: Vec<Vec3>) -> Vec<Vec<Vec3>> {
        let hides = |l: &[Vec3]| self.0.iter().all(|(n, far)| l.iter().any(|p| dot(n, p) > *far));
        if !hides(&l) {
            return vec![l];
        }
        let (mut out, mut left) = (vec![], l);
        for (n, far) in &self.0 {
            out.push(clipped(&left, |p| -dot(n, p), -far));
            left = clipped(&left, |p| dot(n, p), *far);
        }
        out.retain(|l| l.len() > 2);
        out
    }
}

/// The part of a flat piece where a value that is even over it is no less than `least`.
fn clipped(l: &[Vec3], of: impl Fn(&Vec3) -> f64, least: f64) -> Vec<Vec3> {
    let mut out = vec![];
    for (i, p) in l.iter().enumerate() {
        let q = &l[(i + 1) % l.len()];
        let (a, b) = (of(p) - least, of(q) - least);
        if a >= 0.0 {
            out.push(*p);
        }
        if (a > 0.0 && b < 0.0) || (a < 0.0 && b > 0.0) {
            out.push(add_scaled(p, &sub(q, p), a / (a - b)));
        }
    }
    out
}

/// The least of places over a line, each (how far along, how much), as stretches from one that counts to the next.
fn lowest(mut l: Vec<[f64; 2]>) -> Vec<Under> {
    l.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    l.dedup_by(|b, a| b[0] == a[0]);
    let mut low: Vec<[f64; 2]> = vec![];
    for p in l {
        while let [.., a, b] = low[..] {
            if (b[1] - a[1]) * (p[0] - a[0]) < (p[1] - a[1]) * (b[0] - a[0]) {
                break;
            }
            low.pop();
        }
        low.push(p);
    }
    match low[..] {
        [] => vec![],
        [[x, ft]] => vec![Under { at: [x; 2], ft: [ft; 2] }],
        _ => low.windows(2).map(|w| Under { at: [w[0][0], w[1][0]], ft: [w[0][1], w[1][1]] }).collect(),
    }
}

/// The least of all of these at every place, in as few stretches as tell it, none under another. `same`: widths no further apart are one.
fn least_of(mut all: Vec<Under>, same: f64) -> Vec<Under> {
    all.sort_by(|a, b| a.at[0].total_cmp(&b.at[0]));
    let mut ends: Vec<f64> = all.iter().flat_map(|u| u.at).collect();
    ends.sort_by(f64::total_cmp);
    ends.dedup_by(|b, a| *b - *a <= ON_FT);
    let mut out: Vec<Under> = vec![];
    let mut put = |u: Under| {
        if let Some(l) = out.last_mut() {
            let whole = Under { at: [l.at[0], u.at[1]], ft: [l.ft[0], u.ft[1]] };
            if u.at[0] - l.at[1] <= ON_FT && (u.ft[0] - l.ft[1]).abs() <= same && (whole.on(l.at[1]) - l.ft[1]).abs() <= same {
                *l = whole;
                return;
            }
        }
        out.push(u);
    };
    let (mut open, mut next): (Vec<Under>, usize) = (vec![], 0);
    for k in 0..ends.len() {
        let (a, b) = (ends[k], ends.get(k + 1).copied().unwrap_or(ends[k]));
        while let Some(u) = all.get(next).filter(|u| u.at[0] <= a + ON_FT) {
            open.push(*u);
            next += 1;
        }
        let least = |x: f64, l: &mut dyn Iterator<Item = &Under>| l.map(|u| u.on(x)).fold(f64::INFINITY, f64::min);
        // What lies at one place alone.
        let here = least(a, &mut open.iter().filter(|u| u.at[1] - u.at[0] <= ON_FT));
        open.retain(|u| u.at[1] > a + ON_FT);
        let over = |x: f64| least(x, &mut open.iter());
        if here < over(a) {
            put(Under { at: [a; 2], ft: [here; 2] });
        }
        if open.is_empty() {
            continue;
        }
        // Two may cross on the way.
        let halves = 4;
        for i in 0..halves {
            let [x, y] = [i, i + 1].map(|i| a + (b - a) * f64::from(i) / f64::from(halves));
            put(Under { at: [x, y], ft: [over(x), over(y)] });
        }
    }
    out
}

impl Depths {
    /// `segments`: how many were asked for, if any.
    pub(super) fn of(m: &HullMesh, around: &Around, edges: &[[u32; 2]], width: f64, segments: Option<f64>, round: bool) -> Depths {
        let shapes: Vec<Tri> = m.tris.iter().map(|t| t.v.map(|v| m.pos[v as usize])).collect();
        let picked = edges.iter().map(|e| key_of(e[0], e[1])).collect();
        let look = Look { m, around, picked, facing: shapes.iter().map(|[a, b, c]| unit(&cross(&sub(c, a), &sub(b, a)))).collect(), grid: TriGrid::new(&shapes), body: bodies_of(&m.tris.iter().map(|t| t.v).collect::<Vec<_>>(), &shapes), shapes, width, segments, round };
        let own = |e: &[u32; 2]| Some((key_of(e[0], e[1]), look.under(key_of(e[0], e[1]))?)).filter(|x| !x.1.is_empty());
        Depths { by: edges.iter().filter_map(own).collect() }
    }

    /// An edge now is two, with a new point so far from its first end.
    pub(super) fn part(&mut self, e: [u32; 2], far: f64, long: f64, v: u32) {
        let Some(l) = self.by.remove(&key_of(e[0], e[1])) else { return };
        let turned = |l: &[Under], long: f64| l.iter().rev().map(|u| Under { at: [long - u.at[1], long - u.at[0]], ft: [u.ft[1], u.ft[0]] }).collect::<Vec<_>>();
        let l = if e[0] > e[1] { turned(&l, long) } else { l };
        for (a, b, lo, hi) in [(e[0], v, 0.0, far), (v, e[1], far, long)] {
            let inside = l.iter().filter(|u| u.at[1] >= lo && u.at[0] <= hi);
            let own: Vec<Under> = inside.map(|u| { let at = u.at.map(|x| x.clamp(lo, hi)); Under { at: at.map(|x| x - lo), ft: at.map(|x| u.on(x)) } }).collect();
            self.by.insert(key_of(a, b), if a > b { turned(&own, hi - lo) } else { own });
        }
    }

    /// The same for some of the edges, under other numbers: each as it is numbered here and there, in one order.
    pub(super) fn of_edges(&self, edges: &[([u32; 2], [u32; 2])]) -> Depths {
        Depths { by: edges.iter().filter_map(|(was, is)| Some((key_of(is[0], is[1]), self.by.get(&key_of(was[0], was[1]))?.clone()))).collect() }
    }

    /// The same by the links of a graph.
    pub(super) fn lids(&self, m: &HullMesh, g: &Graph) -> Vec<Lid> {
        let mut out = vec![];
        for (link, l) in g.links.iter().enumerate() {
            let [a, b] = l.ends;
            let long = distance(&m.pos[a as usize], &m.pos[b as usize]);
            for u in self.by.get(&key_of(a, b)).into_iter().flatten() {
                out.push(if a < b { Lid { link, at: u.at, ft: u.ft } } else { Lid { link, at: [long - u.at[1], long - u.at[0]], ft: [u.ft[1], u.ft[0]] } });
            }
        }
        out
    }
}

struct Look<'a> {
    m: &'a HullMesh,
    around: &'a Around,
    /// All edges to bevel.
    picked: HashSet<(u32, u32)>,
    shapes: Vec<Tri>,
    facing: Vec<Vec3>,
    grid: TriGrid,
    /// By triangle the body of the part it is of.
    body: Vec<u32>,
    width: f64,
    segments: Option<f64>,
    round: bool,
}

impl Look<'_> {
    /// What lies under an edge; None where it isn't one between two faces.
    fn under(&self, e: (u32, u32)) -> Option<Vec<Under>> {
        let [t, u] = *self.around.on(e) else { return None };
        let f = Frame::of(self.m, e, [t, u])?;
        let ends = [f.from, self.m.pos[e.1 as usize]];
        let near = NEAR_WIDTHS * self.width;
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in ends.iter().flat_map(|p| [*p, add_scaled(p, &f.ways[0], near), add_scaled(p, &f.ways[1], near)]) {
            (0..3).for_each(|k| (lo[k], hi[k]) = (lo[k].min(p[k] - ON_FT), hi[k].max(p[k] + ON_FT)));
        }
        let own = self.own(e, [t, u], &ends, near);
        let others: Vec<(u32, [Vec3; 3])> = self.grid.near(&lo, &hi).into_iter().filter(|i| !own.contains(i)).map(|i| (i, self.shapes[i as usize].map(|p| f.at(&p)))).collect();
        if others.is_empty() {
            return Some(vec![]);
        }
        // Where bodies go through the surface: nothing of the same one counts there.
        let mut pierced: Vec<(u32, [f64; 2])> = vec![];
        for (i, s) in &others {
            let passes = |k: usize| s.iter().any(|p| p[k] < -ON_FT) && s.iter().any(|p| p[k] > ON_FT);
            if !(passes(1) || passes(2)) {
                continue;
            }
            let a = &self.shapes[*i as usize];
            for o in own.iter().map(|o| &self.shapes[*o as usize]) {
                pierced.extend(through(a, o).chain(through(o, a)).map(|p| (self.body[*i as usize], [f.at(&p)[0] - near, f.at(&p)[0] + near])));
            }
        }
        let steep = sin(f.angle);
        // The faces that come out of a beveled edge in the line of this one, by their bodies.
        let on_line = |p: &Vec3| p[1].abs() < ON_FT / steep && p[2].abs() < ON_FT / steep;
        let is_in_line = |(i, s): &&(u32, [Vec3; 3])| {
            let v = self.m.tris[*i as usize].v;
            (0..3).map(|k| (k, (k + 1) % 3)).any(|(j, k)| on_line(&s[j]) && on_line(&s[k]) && self.picked.contains(&key_of(v[j], v[k])))
        };
        let in_line: Vec<u32> = others.iter().filter(is_in_line).map(|x| x.0).collect();
        let taken_back = |i: u32| in_line.iter().any(|o| {
            let n = &self.facing[*o as usize];
            self.body[i as usize] == self.body[*o as usize] && dot(n, &self.facing[i as usize]) > cos(DEG) && self.shapes[i as usize].iter().all(|p| dot(n, &sub(p, &f.from)).abs() < ON_FT)
        });
        let mut flats: Vec<Vec<Vec3>> = vec![];
        for (i, s) in others.iter().filter(|x| !taken_back(x.0)) {
            let l = clipped(&clipped(s, |p| p[1], ON_FT / steep), |p| p[2], ON_FT / steep);
            let l = clipped(&clipped(&l, |p| p[0], ON_FT), |p| -p[0], ON_FT - f.long);
            let Some(from) = l.iter().map(|p| p[0]).reduce(f64::min) else { continue };
            let to = l.iter().fold(from, |x, p| x.max(p[0]));
            if !pierced.iter().any(|(body, [lo, hi])| *body == self.body[*i as usize] && *lo <= to && *hi >= from) {
                flats.push(l);
            }
        }
        if !flats.is_empty() {
            let rims = [e.0, e.1].into_iter().filter_map(|v| self.rim_at(v));
            for s in own.iter().map(|o| self.shapes[*o as usize]).chain(rims).filter_map(|t| Screen::of(&t.map(|p| f.at(&p)), f.long, ON_FT / steep)) {
                flats = flats.into_iter().flat_map(|l| s.past(l)).collect();
            }
        }
        let bend_deg = (std::f64::consts::PI - f.angle) / DEG;
        let asked = self.segments.unwrap_or_else(|| (bend_deg / SEGMENT_TURN_DEG - 1e-9).ceil().max(1.0)) as u32;
        let mut n = if self.round { asked.max(1) } else { 1 };
        loop {
            let mut all = vec![];
            for (by, deep) in f.chords(n) {
                for l in &flats {
                    let ft = |p: &Vec3| {
                        let w = by[0] * p[1] + by[1] * p[2];
                        [p[0], w - (CLEAR_FT / deep).min(CLEAR_SHARE * w)]
                    };
                    let places: Vec<[f64; 2]> = l.iter().map(ft).collect();
                    if places.iter().any(|p| p[1] < self.width) {
                        all.extend(lowest(places));
                    }
                }
            }
            let l = least_of(all, SAME_SHARE * self.width);
            // Narrower it may have fewer segments, and each goes deeper.
            let least = l.iter().flat_map(|u| u.ft).fold(self.width, f64::min);
            let has = segments_at(least, bend_deg, n, self.round).max(1);
            if has >= n {
                return Some(l.into_iter().filter(|u| u.ft.iter().any(|ft| *ft < self.width)).collect());
            }
            n = has;
        }
    }

    /// The triangle between the two open edges at a corner, if that is where a rim turns.
    fn rim_at(&self, v: u32) -> Option<Tri> {
        let mut far: Vec<u32> = self.around.round(v).iter().flat_map(|t| self.m.tris[*t as usize].v).filter(|w| *w != v && self.around.on(key_of(v, *w)).len() == 1).collect();
        far.sort_unstable();
        far.dedup();
        let [a, b] = far[..] else { return None };
        Some([v, a, b].map(|v| self.m.pos[v as usize]))
    }

    /// The surface that an edge is of, near it: all that goes on gently from its two faces and from those round its ends, and doesn't come to
    /// face the other way.
    fn own(&self, e: (u32, u32), sides: [u32; 2], ends: &[Vec3; 2], near: f64) -> BTreeSet<u32> {
        let most = cos(SMOOTH_CREASE_DEG * DEG);
        // In order: which triangle is reached first says what counts as gentle from there on, and the same bevel has to come out the same.
        let mut out: BTreeSet<u32> = sides.into_iter().chain(self.around.round(e.0).iter().copied()).chain(self.around.round(e.1).iter().copied()).collect();
        let mut todo: Vec<(u32, Vec3)> = out.iter().map(|t| (*t, self.facing[*t as usize])).collect();
        while let Some((t, first)) = todo.pop() {
            let v = self.m.tris[t as usize].v;
            for (a, b) in (0..3).map(|k| (v[k], v[(k + 1) % 3])) {
                let next = match *self.around.on(key_of(a, b)) {
                    [x, y] => if x == t { y } else { x },
                    _ => continue,
                };
                let (from, to) = (&self.facing[t as usize], &self.facing[next as usize]);
                // One without area faces nowhere, and the surface goes on past it.
                let gentle = len(from) == 0.0 || len(to) == 0.0 || (dot(from, to) >= most && dot(&first, to) >= 0.0);
                if !gentle || out.contains(&next) || segment_distance(&self.m.pos[a as usize], &self.m.pos[b as usize], &ends[0], &ends[1]).d > near {
                    continue;
                }
                out.insert(next);
                todo.push((next, if first == [0.0; 3] { *to } else { first }));
            }
        }
        out
    }
}
