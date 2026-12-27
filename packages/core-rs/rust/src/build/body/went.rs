// SPDX-License-Identifier: MIT
//! What a tool made of a body, and what became of its areas: so that paint, texture, panel lines, plates and pins find their place on the new skin
//! (make.rs `remade`).

use super::curve::is_straight;
use super::lies::{out_of, uv_at, Lies, On, SAME_FT};
use super::net::Net;
use super::patch::{kind_of, AreaKind, Surfaces};
use super::skin::Skin;
use crate::build::hull::kernel::inside2;
use crate::companion::body::BodyDrawing;
use crate::js::jsmath::hypot2;
use crate::mesh::Mesh;
use crate::vec3::{add_scaled, area_twice, cross, cross2, distance, distance2_to_segment, dot, length, newell, scale, sub, unit_div_over, unit_recip_or_zero as unit, Vec2, Vec3};
use std::collections::{HashMap, HashSet};

/// A new area that is a piece of an old one.
#[derive(Clone, PartialEq, Debug)]
pub struct Piece {
    pub new: u32,
    /// For each corner of the new area, in the order of `Net::corners` (of its ring where it hasn't four), the place on the old one: the two numbers that
    /// `skin::spot_on` takes. Under 0 or over 1 where several areas became one.
    pub from: Vec<[f64; 2]>,
}

/// What became of the areas. One that isn't named here is itself still, whatever happened to its lines and points.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Went {
    /// By the old area: the pieces of it. An empty list for one that is gone.
    pub areas: HashMap<u32, Vec<Piece>>,
    /// By the new area, a wall that a tool built: the old one that it was pulled from, whose paint and texture it takes.
    pub built: HashMap<u32, u32>,
}

/// What a tool gives back. It works on a body as it is in the ship (`net::placed`), and so are `to` and the places in `went`.
#[derive(Clone, PartialEq, Debug)]
pub struct Changed {
    pub to: BodyDrawing,
    pub went: Went,
    /// What it did, and what the user may not have meant, a sentence each without the part's number.
    pub notes: Vec<String>,
}

impl Changed {
    /// Nothing happened to it, or nothing that parts or joins its areas.
    pub fn plain(to: BodyDrawing, notes: Vec<String>) -> Changed {
        Changed { to, went: Went::default(), notes }
    }
}

// ------------------------------------------------------------------ the numbers of an area

/// The tip of a cone's side, as its place in the ring: an area with three sides that is straight from the bent one to the point across from it. It has the numbers of a
/// four-sided area whose third side has no length.
fn tip_of(net: &Net, area: u32) -> Option<u32> {
    let sides = net.sides(area);
    if sides.len() != 3 || kind_of(net, area) != AreaKind::OneWay {
        return None;
    }
    let bent = sides.iter().position(|s| s.iter().any(|l| !is_straight(net, *l)))?;
    net.corners(area).get((bent + 2) % 3).copied()
}

/// The points that an area's two numbers go by, in the order of `SQUARE` where they are those of a square: its corners where it has four sides, a cone's side with its tip
/// twice; else all points of its ring.
fn posts(net: &Net, area: u32) -> Vec<u32> {
    let corners = net.corners(area);
    if corners.len() == 4 {
        return corners;
    }
    if let Some(k) = tip_of(net, area).and_then(|tip| corners.iter().position(|p| *p == tip)) {
        return [k + 1, k + 2, k, k].map(|i| corners[i % 3]).to_vec();
    }
    net.area(area).map_or(vec![], |a| a.ring.clone())
}

/// Whether an area's numbers run from 0 to 1.
fn is_square(net: &Net, area: u32) -> bool {
    net.corners(area).len() == 4 || tip_of(net, area).is_some()
}

/// What the posts of the new area `new` are in the numbers of the old area `old`, by what its points are there. At the tip of an old cone's side all first numbers are
/// one place, so there each side goes straight up to it.
fn posts_in(was: &Net, now: &Net, old: u32, new: u32, known: &HashMap<u32, Vec2>) -> Option<Vec<Vec2>> {
    let mut out: Vec<Vec2> = posts(now, new).iter().map(|p| known.get(p).copied()).collect::<Option<_>>()?;
    if tip_of(now, new).is_some() && tip_of(was, old).is_some() && out[2][1] == 1.0 {
        (out[2][0], out[3][0]) = (out[1][0], out[0][0]);
    }
    Some(out)
}

/// Every point of an area's ring with its two numbers there (skin.rs `FaceOf::uv`): along its sides by the lines' shares where it has four, else the place in its
/// plane, in feet from its first point, the first number along its first line and the second counterclockwise from that.
pub(super) fn numbers_of(net: &Net, area: u32) -> Vec<(u32, Vec2)> {
    let Some(a) = net.area(area) else { return vec![] };
    let sides = net.sides(area);
    if sides.len() == 4 {
        let corners = net.corners(area);
        let first = a.ring.iter().position(|p| *p == corners[0]).unwrap_or(0);
        let mut out = vec![];
        for (k, side) in sides.iter().enumerate() {
            let shares = net.shares(side);
            for t in &shares[..side.len()] {
                let p = a.ring[(first + out.len()) % a.ring.len()];
                out.push((p, [[*t, 0.0], [1.0, *t], [1.0 - t, 1.0], [0.0, 1.0 - t]][k]));
            }
        }
        return out;
    }
    if let Some(tip) = tip_of(net, area) {
        return numbers_to_tip(net, area, tip);
    }
    let places: Vec<Vec3> = a.ring.iter().map(|p| net.at(*p)).collect();
    let n = unit(&newell(&places));
    let along = sub(&places[1], &places[0]);
    let x = unit(&sub(&along, &scale(&n, dot(&along, &n))));
    let y = cross(&n, &x);
    a.ring.iter().zip(&places).map(|(p, q)| (*p, [dot(&sub(q, &places[0]), &x), dot(&sub(q, &places[0]), &y)])).collect()
}

/// A cone's side by its ring: along the bent side, up to the tip, and down again.
fn numbers_to_tip(net: &Net, area: u32, tip: u32) -> Vec<(u32, Vec2)> {
    let (corners, sides) = (net.corners(area), net.sides(area));
    let k = corners.iter().position(|p| *p == tip).unwrap_or(0);
    let ring = net.area(area).map_or(&[][..], |a| &a.ring);
    let mut out = vec![];
    for (i, j) in [k + 1, k + 2, k].map(|i| i % 3).into_iter().enumerate() {
        let first = ring.iter().position(|p| *p == corners[j]).unwrap_or(0);
        for (n, t) in net.shares(&sides[j])[..sides[j].len()].iter().enumerate() {
            let p = ring[(first + n) % ring.len()];
            out.push((p, if p == tip { [0.5, 1.0] } else { [[*t, 0.0], [1.0, *t], [0.0, 1.0 - t]][i] }));
        }
    }
    out
}

/// The numbers of all points of a ring from those that are known: one between two of them by the way along the ring. None where none is known.
pub(super) fn filled(ring: &[u32], at: impl Fn(u32) -> Vec3, known: &HashMap<u32, Vec2>) -> Option<Vec<Vec2>> {
    let n = ring.len();
    let first = ring.iter().position(|p| known.contains_key(p))?;
    let mut out = vec![[0.0; 2]; n];
    let (mut from, mut k) = (first, 0);
    while k < n {
        let steps = (1..=n).find(|s| known.contains_key(&ring[(from + s) % n]))?;
        let (a, b) = (known[&ring[from]], known[&ring[(from + steps) % n]]);
        let long: Vec<f64> = (0..steps).map(|s| distance(&at(ring[(from + s) % n]), &at(ring[(from + s + 1) % n]))).collect();
        let whole: f64 = long.iter().sum();
        let mut gone = 0.0;
        for (s, l) in long.iter().enumerate() {
            let t = if whole > 0.0 { gone / whole } else { 0.0 };
            out[(from + s) % n] = std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t);
            gone += l;
        }
        k += steps;
        from = (from + steps) % n;
    }
    Some(out)
}

const SQUARE: [Vec2; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];

/// How much of each corner of a polygon a place in it has: mean value coordinates (Floater, "Mean value coordinates", 2003), which are the corners' own at the
/// corners, straight along the edges, and even between.
fn shares_in(poly: &[Vec2], p: &Vec2) -> Vec<f64> {
    let n = poly.len();
    let mut out = vec![0.0; n];
    let way: Vec<Vec2> = poly.iter().map(|q| [q[0] - p[0], q[1] - p[1]]).collect();
    let far: Vec<f64> = way.iter().map(|w| hypot2(w[0], w[1])).collect();
    let size = far.iter().fold(0.0, |a: f64, b| a.max(*b));
    if let Some(i) = far.iter().position(|l| *l <= 1e-12 * size) {
        out[i] = 1.0;
        return out;
    }
    // Half the tangent of the angle at `p` between each corner and the next.
    let mut half = vec![0.0; n];
    for i in 0..n {
        let j = (i + 1) % n;
        let (over, along) = (cross2(&way[i], &way[j]), way[i][0] * way[j][0] + way[i][1] * way[j][1]);
        if over.abs() <= 1e-12 * size * size {
            if along < 0.0 {
                // On the edge between the two.
                (out[i], out[j]) = (far[j] / (far[i] + far[j]), far[i] / (far[i] + far[j]));
                return out;
            }
            continue;
        }
        half[i] = (far[i] * far[j] - along) / over;
    }
    for i in 0..n {
        out[i] = (half[(i + n - 1) % n] + half[i]) / far[i];
    }
    let all: f64 = out.iter().sum();
    out.iter_mut().for_each(|w| *w /= all);
    out
}

fn mixed(w: &[f64], of: &[Vec2]) -> Vec2 {
    std::array::from_fn(|k| w.iter().zip(of).map(|(w, p)| w * p[k]).sum())
}

fn on_four(q: &[Vec2], [s, t]: Vec2) -> Vec2 {
    mixed(&[(1.0 - s) * (1.0 - t), s * (1.0 - t), s * t, (1.0 - s) * t], q)
}

/// The two numbers in a four-sided piece of a place given in the numbers of the area it is of. None where its corners lie on one line.
fn into_four(q: &[Vec2], p: &Vec2) -> Option<Vec2> {
    let mut at = [0.5, 0.5];
    for _ in 0..32 {
        let is = on_four(q, at);
        let off = [p[0] - is[0], p[1] - is[1]];
        let ds: Vec2 = std::array::from_fn(|k| (q[1][k] - q[0][k]) * (1.0 - at[1]) + (q[2][k] - q[3][k]) * at[1]);
        let dt: Vec2 = std::array::from_fn(|k| (q[3][k] - q[0][k]) * (1.0 - at[0]) + (q[2][k] - q[1][k]) * at[0]);
        let det = cross2(&ds, &dt);
        if det.abs() <= 1e-14 * (hypot2(ds[0], ds[1]) * hypot2(dt[0], dt[1])).max(1e-300) {
            return None;
        }
        let step = [cross2(&off, &dt) / det, cross2(&ds, &off) / det];
        at = [at[0] + step[0], at[1] + step[1]];
        if step[0].abs() + step[1].abs() < 1e-14 {
            break;
        }
    }
    at.iter().all(|x| x.is_finite() && x.abs() < 1e3).then_some(at)
}

/// How far inside of a polygon a place is, as a share of its size; under 0 outside.
fn depth(poly: &[Vec2], p: &Vec2) -> f64 {
    let flat = |q: &Vec2| [q[0], q[1], 0.0];
    let n = poly.len();
    let far = (0..n).map(|i| distance2_to_segment(&flat(p), &flat(&poly[i]), &flat(&poly[(i + 1) % n]))).fold(f64::INFINITY, f64::min).sqrt();
    let size = area_twice(poly).abs().sqrt().max(1e-12);
    if inside2(p, poly) { far / size } else { -far / size }
}

// ------------------------------------------------------------------ from the old skin to the new one, and back

/// The way of all places from one body to the next, both as they are in the ship.
pub(super) struct Ways<'a> {
    pub was: &'a Net<'a>,
    pub now: &'a Net<'a>,
    /// The surfaces of both, each made when a place on it is first asked for.
    skins: [Surfaces<'a, 'a>; 2],
    /// By the area: what its posts are in its own numbers, in the old body and in the new one.
    own: [HashMap<u32, Vec<Vec2>>; 2],
    /// By the old area: the new ones that have a piece of it. An area that is itself still is one piece of itself.
    to: HashMap<u32, Vec<Piece>>,
    /// By the new area: the old ones that it has a piece of, each with that piece's numbers.
    back: HashMap<u32, Vec<(u32, Vec<Vec2>)>>,
    built: &'a HashMap<u32, u32>,
}

impl<'a> Ways<'a> {
    pub fn new(was: &'a Net<'a>, now: &'a Net<'a>, went: &'a Went) -> Ways<'a> {
        let mut to: HashMap<u32, Vec<Piece>> = HashMap::new();
        let mut back: HashMap<u32, Vec<(u32, Vec<Vec2>)>> = HashMap::new();
        for a in &was.body.areas {
            let pieces: Vec<Piece> = match went.areas.get(&a.id) {
                // One whose corners aren't told one for one is found by its place.
                Some(l) => l.iter().filter_map(|p| Some(Piece { from: told(was, now, a.id, p)?, ..p.clone() })).collect(),
                None => itself(was, now, a.id).into_iter().collect(),
            };
            for p in &pieces {
                back.entry(p.new).or_default().push((a.id, p.from.clone()));
            }
            to.insert(a.id, pieces);
        }
        let own = [was, now].map(|n| n.body.areas.iter().map(|a| (a.id, posts_numbers(n, a.id))).collect());
        Ways { was, now, skins: [Surfaces::of(was), Surfaces::of(now)], own, to, back, built: &went.built }
    }

    /// The old area that a wall was pulled from.
    pub fn built_from(&self, area: u32) -> Option<u32> {
        self.built.get(&area).copied()
    }

    /// Whether an area is itself still, the whole of it and nothing else, round the same points. Those may have moved.
    pub fn is_itself(&self, area: u32) -> bool {
        let alone = |l: Option<usize>| l == Some(1);
        self.back.get(&area).is_some_and(|l| l.len() == 1 && l[0].0 == area)
            && alone(self.to.get(&area).map(Vec::len))
            && self.was.area(area).zip(self.now.area(area)).is_some_and(|(a, b)| a.ring == b.ring)
    }

    /// Where a place of an old area is: a new one and its two numbers. None where the area is gone.
    pub fn on(&self, area: u32, uv: Vec2) -> Option<(u32, Vec2)> {
        let pieces = self.to.get(&area)?;
        let p = pieces.iter().max_by(|a, b| depth(&a.from, &uv).total_cmp(&depth(&b.from, &uv)))?;
        Some((p.new, over(&p.from, self.own[1].get(&p.new)?, uv)?))
    }

    /// Where a place of a new area was: an old one and its two numbers. `of`: in the numbers of this old one. None for a new area that is a piece of none.
    pub fn back(&self, area: u32, uv: Vec2, of: Option<u32>) -> Option<(u32, Vec2)> {
        let own = self.own[1].get(&area)?;
        let there = |(old, from): &(u32, Vec<Vec2>)| Some((*old, over(own, from, uv)?));
        let mut all = self.back.get(&area)?.iter().filter(|x| of.is_none_or(|of| x.0 == of)).filter_map(there);
        let first = all.next()?;
        // Of several that became one, the one that the place was in.
        let deep = |x: &(u32, Vec2)| self.own[0].get(&x.0).map_or(f64::NEG_INFINITY, |own| depth(own, &x.1));
        Some(all.fold(first, |a, b| if deep(&b) > deep(&a) { b } else { a }))
    }

    /// The new place of a place on the old skin.
    pub fn place(&self, area: u32, uv: Vec2) -> Option<Vec3> {
        let (new, uv) = self.on(area, uv)?;
        self.spot(1, new, uv)
    }

    /// A place of an old area, in the old body.
    pub fn old_place(&self, area: u32, uv: Vec2) -> Option<Vec3> {
        self.spot(0, area, uv)
    }

    fn spot(&self, which: usize, area: u32, uv: Vec2) -> Option<Vec3> {
        self.skins[which].one(area).ok().map(|s| s.spot(uv).at).filter(|p| p.iter().all(|x| x.is_finite()))
    }
}

fn posts_numbers(net: &Net, area: u32) -> Vec<Vec2> {
    if is_square(net, area) { SQUARE.to_vec() } else { numbers_of(net, area).into_iter().map(|x| x.1).collect() }
}

/// A piece's numbers for its area's posts. A tool gives them for the corners of an area with four sides, and for the ring of any other.
fn told(was: &Net, now: &Net, old: u32, p: &Piece) -> Option<Vec<Vec2>> {
    let corners = now.corners(p.new);
    let named = if corners.len() == 4 { corners } else { now.area(p.new)?.ring.clone() };
    if named.len() != p.from.len() {
        return None;
    }
    posts_in(was, now, old, p.new, &named.into_iter().zip(p.from.iter().copied()).collect())
}

/// A place given in the numbers of one polygon, in those of another whose corners are the same.
fn over(from: &[Vec2], to: &[Vec2], p: Vec2) -> Option<Vec2> {
    if from == to {
        return Some(p);
    }
    if from.len() != to.len() || from.len() < 3 {
        return None;
    }
    if from == SQUARE {
        return Some(on_four(to, p));
    }
    if to == SQUARE {
        if let Some(q) = into_four(from, &p) {
            return Some(q);
        }
    }
    Some(mixed(&shares_in(from, &p), to))
}

/// An area that no tool said anything of, as a piece of itself: what its corners were, by its points. With as many points as it had, some of them new, it is taken
/// corner for corner, as one that was pulled out is; a point more in its ring lies between its neighbors.
fn itself(was: &Net, now: &Net, area: u32) -> Option<Piece> {
    Some(Piece { new: area, from: posts_in(was, now, area, area, &still_known(was, now, area)?)? })
}

/// What the points of the ring of an area that is there still were in its old numbers.
pub(super) fn still_known(was: &Net, now: &Net, area: u32) -> Option<HashMap<u32, Vec2>> {
    let (old, ring) = (&was.area(area)?.ring, &now.area(area)?.ring);
    let numbers = numbers_of(was, area);
    let mut known: HashMap<u32, Vec2> = numbers.iter().copied().collect();
    let in_step = old.len() == ring.len() && old.iter().enumerate().all(|(k, p)| ring[k] == *p || !ring.contains(p) && !old.contains(&ring[k]));
    if in_step {
        known = old.iter().zip(ring).filter_map(|(p, q)| Some((*q, *known.get(p)?))).collect();
    }
    Some(ring.iter().copied().zip(filled(ring, |p| now.at(p), &known)?).collect())
}

// ------------------------------------------------------------------ where the corners of the old faces went

/// What is further than this off the skin doesn't go along with it.
const REACH_FT: f64 = 10.0;
/// A corner of the part this near to its skin is on it.
const ON_FT: f64 = 1e-4;
/// Nothing went anywhere under this: a cut that parts a bent area exactly leaves so much by its rounding.
const LEAST_FT: f64 = 1e-6;

/// The faces of a cutter as they were, where a pocket's walls lie, and where each place of them went.
pub(super) struct CutWent<'a> {
    pub was: Lies,
    pub place: Box<dyn Fn(&On, &Vec3) -> Option<Vec3> + 'a>,
}

/// The faces a part had by other rules than today's. What stands and lies on it was put on those, and not on the old skin as it is made today.
pub(super) struct Older {
    pub lies: Lies,
    /// How far the two may be apart.
    pub reach: f64,
}

/// The old skin, to ask where a place on it, or near it, is on the new one.
pub(super) struct Moves<'a> {
    pub ways: &'a Ways<'a>,
    pub was: &'a Skin,
    pub lies: &'a Lies,
    /// The areas that are to the bit as they were.
    pub kept: &'a HashSet<u32>,
    pub cuts: Vec<CutWent<'a>>,
    /// Then every area is made anew, and none is as it was.
    older: Option<&'a Older>,
    /// The points of the new body by where they are.
    points: HashMap<[i64; 3], Vec<Vec3>>,
}

/// The cells that new points are found in.
const CELL_FT: f64 = 1e-6;

impl<'a> Moves<'a> {
    pub fn new(ways: &'a Ways<'a>, was: &'a Skin, lies: &'a Lies, kept: &'a HashSet<u32>, cuts: Vec<CutWent<'a>>) -> Moves<'a> {
        let mut points: HashMap<[i64; 3], Vec<Vec3>> = HashMap::new();
        ways.now.body.points.iter().for_each(|p| points.entry(p.at.map(|x| (x / CELL_FT).floor() as i64)).or_default().push(p.at));
        Moves { ways, was, lies, kept, cuts, older: None, points }
    }

    /// The same for a part whose faces other rules made.
    pub fn of_older(self, older: Option<&'a Older>) -> Moves<'a> {
        Moves { older, ..self }
    }

    pub fn is_older(&self) -> bool {
        self.older.is_some()
    }

    fn stays(&self, area: u32) -> bool {
        self.older.is_none() && self.kept.contains(&area)
    }

    /// How high a place lies over the faces the part had, `on` its foot on the old skin.
    pub fn height(&self, p: &Vec3, on: &On, up_to: f64) -> Option<f64> {
        let (at, normal) = match self.older {
            Some(o) => o.lies.near(p, None, up_to).map(|x| (x.at, x.normal))?,
            None => (on.at, on.normal),
        };
        Some(dot(&sub(p, &at), &normal))
    }

    /// A place as the net has it, where one of its points is there but for rounding.
    fn exact(&self, p: Vec3) -> Vec3 {
        let c = p.map(|x| (x / CELL_FT).floor() as i64);
        let near = (0..27).filter_map(|i| self.points.get(&[c[0] + i % 3 - 1, c[1] + i / 3 % 3 - 1, c[2] + i / 9 - 1])).flatten();
        near.map(|q| (distance(q, &p), *q)).filter(|x| x.0 < CELL_FT).min_by(|a, b| a.0.total_cmp(&b.0)).map_or(p, |x| x.1)
    }

    /// Where a place on a face of the old skin is.
    fn on_face(&self, on: &On, p: &Vec3) -> Option<Vec3> {
        let (area, uv) = uv_at(self.was, on);
        if self.stays(area) {
            return Some(*p);
        }
        self.ways.place(area, uv).map(|q| self.exact(q))
    }

    /// The place on the old skin nearest to one that lies over it, no further off than `up_to`, and where that place is.
    pub fn foot(&self, p: &Vec3, up_to: f64) -> Option<(On, Vec3)> {
        let on = self.lies.near(p, None, up_to + self.older.map_or(0.0, |o| o.reach))?;
        Some((on, self.on_face(&on, &on.at)?))
    }

    /// The new place of one on the old skin or near it. Where two areas that meet there went apart, as at the rim of one that was pulled out, it is the one that went
    /// furthest: what lies on the other finds its triangle where it was.
    pub fn place(&self, p: &Vec3) -> Option<Vec3> {
        let near = self.lies.all_near(p, ON_FT);
        if !near.is_empty() {
            let mut seen = HashSet::new();
            let areas = near.iter().filter(|on| seen.insert(self.was.of[on.face as usize].area));
            return areas.filter_map(|on| self.on_face(on, p)).max_by(|a, b| distance(a, p).total_cmp(&distance(b, p)));
        }
        for cut in &self.cuts {
            if let Some(on) = cut.was.near(p, None, SAME_FT) {
                return (cut.place)(&on, p);
            }
        }
        // A corner of the faces that other rules made is on the new skin, as it was on theirs.
        if let Some(o) = self.older.filter(|o| !o.lies.all_near(p, ON_FT).is_empty()) {
            if let Some(on) = self.lies.near(p, None, o.reach) {
                return self.on_face(&on, &on.at);
            }
        }
        // Over the skin, or under it: by the turn of the triangle there.
        let on = self.lies.near(p, None, REACH_FT)?;
        if self.stays(self.was.of[on.face as usize].area) {
            return Some(*p);
        }
        // By the skin right round its foot: a large face may be bent a great deal.
        const STEP_FT: f64 = 0.01;
        let a = axes(&self.was.faces.shape.pos.view().tri(on.tri).map(|q| *q))?;
        let y = cross(&a[2], &a[0]);
        let round = [on.at, add_scaled(&on.at, &a[0], STEP_FT), add_scaled(&on.at, &y, STEP_FT)];
        let there = round.map(|q| self.on_face(&On { at: q, ..on }, &q));
        let (foot, b) = (there[0]?, axes_of(&[there[0]?, there[1]?, there[2]?])?);
        let off = sub(p, &on.at);
        let parts = a.map(|x| dot(&off, &x));
        Some(std::array::from_fn(|k| foot[k] + parts[0] * b[0][k] + parts[1] * b[1][k] + parts[2] * b[2][k]))
    }

    /// Where every corner of some meshes went, each once. Those that stayed aren't among them.
    pub fn of(&self, meshes: &[&Mesh]) -> Vec<[Vec3; 2]> {
        let mut seen: HashSet<[u64; 3]> = HashSet::new();
        let all = meshes.iter().flat_map(|m| m.shape.pos.view().iter()).filter(|p| seen.insert(p.map(|x| (x + 0.0).to_bits())));
        all.filter_map(|p| Some([*p, self.place(p)?])).filter(|[p, q]| distance(p, q) > LEAST_FT).collect()
    }
}

/// The axes of a corner whose first side goes along x and whose second counterclockwise from that, seen from outside.
fn axes_of([o, x, y]: &[Vec3; 3]) -> Option<[Vec3; 3]> {
    let (x, y) = (sub(x, o), sub(y, o));
    let (n, x) = (cross(&x, &y), unit_div_over(&x, length(&x), 1e-9)?);
    let n = unit_div_over(&n, length(&n), 1e-12)?;
    Some([x, cross(&n, &x), n])
}

/// A triangle's axes: along its first side, square to that in it, and out of it.
fn axes(t: &[Vec3; 3]) -> Option<[Vec3; 3]> {
    let side = sub(&t[1], &t[0]);
    let x = unit_div_over(&side, length(&side), 1e-9)?;
    let n = out_of(t)?;
    Some([x, cross(&n, &x), n])
}
