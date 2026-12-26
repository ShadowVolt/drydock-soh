// SPDX-License-Identifier: MIT
//! The way from one drawing of a form to the next: where each place of the old skin is on the new one, and which old face a new one is, or is a
//! part of. forms.rs tells the first to what follows a hull, and takes the paint over by the second.
//!
//! - **Sections and corners are known again by their ids.** What lies between two that are in both goes by its share of the way between them: along the
//!   form by where the sections stand on it, round a section by length. So a section or a corner that was added parts a stretch where it was
//!   added, and where one was taken out the stretches beside it are one.
//! - **A face takes its look from one old face:** the one it is a part of, or of several the largest. The texture goes over by its corners' old places,
//!   on past the edge of that face where the new one is larger.
//! - **A rounding that is new takes the side before it,** also on a half's image, whose side before it is the image of the half's.

use super::kernel::{bary_corner, corner_of, Corner};
use super::rings::{weights, Built, FaceOf, HoleSkin, Layout, Piece, Skin};
use crate::companion::drawings::FormDrawing;
use crate::geometry::rasterise::tri_normal;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::mat4::{apply_point, invert_affine, multiply};
use crate::vec3::{cross, distance, dot, length, scale, sub, Vec3};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// This near to the drawn skin a part's face is one of the form's.
const ON_SKIN_FT: f64 = 0.02;
/// A corner of the part this near to a drawn place is that place.
const SAME_FT: f64 = 1e-5;
/// What is further than this off the skin, a pocket's floor or what was added by hand, doesn't go along with it.
const REACH_FT: f64 = 10.0;
/// Less overlap than this is none.
const LEAST: f64 = 1e-9;

/// A place along the form in both drawings, counted in sections. `shared`: a section that is in both.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Knot {
    from: f64,
    to: f64,
    shared: bool,
}

/// The places along `a` that are known in `b`, ascending in both.
fn knots(a: &FormDrawing, b: &FormDrawing) -> Vec<Knot> {
    let mut met: Vec<(usize, usize, bool)> = vec![];
    for (i, s) in a.sections.iter().enumerate() {
        if let Some(j) = b.sections.iter().position(|x| x.id == s.id).filter(|j| met.last().is_none_or(|l| *j > l.1)) {
            met.push((i, j, true));
        }
    }
    let ends = (a.sections.len() - 1, b.sections.len() - 1);
    if met.first().is_none_or(|x| (x.0, x.1) != (0, 0)) {
        met.insert(0, (0, 0, false));
    }
    if met.last().is_none_or(|x| (x.0, x.1) != ends) {
        met.push((ends.0, ends.1, false));
    }
    let mut out = vec![];
    for w in met.windows(2) {
        let (one, two) = (w[0], w[1]);
        out.push(Knot { from: one.0 as f64, to: one.1 as f64, shared: one.2 });
        let (l, m) = (shares(a, one.0, two.0), shares(b, one.1, two.1));
        let mut all: Vec<f64> = l.iter().chain(&m).map(|x| x.0).filter(|x| *x > 0.0 && *x < 1.0).collect();
        all.sort_by(f64::total_cmp);
        all.dedup();
        out.extend(all.into_iter().map(|x| Knot { from: read(&l, x), to: read(&m, x), shared: false }));
    }
    out.push(Knot { from: ends.0 as f64, to: ends.1 as f64, shared: met[met.len() - 1].2 });
    out
}

/// How far on from section `from` to section `to` each of those from one to the other stands, 0 to 1, and its number.
fn shares(f: &FormDrawing, from: usize, to: usize) -> Vec<(f64, f64)> {
    let at = |i: usize| f.sections[i].at;
    let long = at(to) - at(from);
    let mut last = 0.0;
    (from..=to)
        .map(|i| {
            let by_number = if to > from { (i - from) as f64 / (to - from) as f64 } else { 0.0 };
            let x = if i == to && to > from { 1.0 } else if long.abs() > 1e-9 { ((at(i) - at(from)) / long).clamp(last, 1.0) } else { by_number };
            last = x;
            (x, i as f64)
        })
        .collect()
}

/// The section number at share `x`.
fn read(l: &[(f64, f64)], x: f64) -> f64 {
    let k = l.iter().position(|p| p.0 >= x).unwrap_or(l.len() - 1);
    let (Some(a), b) = (k.checked_sub(1).map(|k| l[k]), l[k]) else { return l[k].1 };
    if b.0 > a.0 { a.1 + (b.1 - a.1) * (x - a.0) / (b.0 - a.0) } else { b.1 }
}

/// The way from the skin `from` to the skin `to`.
pub(super) struct Ways<'a> {
    from: &'a Skin,
    to: &'a Skin,
    knots: Vec<Knot>,
    /// For each stop of `from` the one of `to` with its corner's id.
    stops: Vec<Option<usize>>,
}

/// A place between place `j` of a ring and the next, `r` of the way, on the stretch after ring `s`, `t` of the way.
#[derive(Clone, Copy, Debug)]
struct Spot {
    s: usize,
    t: f64,
    j: usize,
    r: f64,
}

impl Skin {
    fn at(&self, x: &Spot) -> Vec3 {
        let (a, b) = (self.between(x.s, x.t, x.j), self.between(x.s, x.t, x.j + 1));
        crate::vec3::lerp(&a, &b, x.r)
    }

    /// Where place `k` would be if its corner were sharp.
    fn sharp(&self, s: usize, t: f64, k: usize) -> Vec3 {
        let next = (s + 1).min(self.rings.len() - 1);
        crate::vec3::lerp(&self.rings[s].sharp[k], &self.rings[next].sharp[k], t)
    }

    /// The length of a side, from its stop to the next.
    fn long(&self, s: usize, t: f64, side: usize) -> f64 {
        let n = self.layout.stops.len();
        let (a, b) = (self.layout.stops[side % n].mid, self.layout.stops[(side + 1) % n].mid);
        let steps = if b > a { b - a } else { b + self.layout.n - a };
        (0..steps).map(|k| distance(&self.between(s, t, a + k), &self.between(s, t, a + k + 1))).sum()
    }
}

impl<'a> Ways<'a> {
    pub fn new((a, from): (&FormDrawing, &'a Skin), (b, to): (&FormDrawing, &'a Skin)) -> Ways<'a> {
        let stops = from.layout.stops.iter().map(|s| to.layout.stops.iter().position(|x| x.key == s.key)).collect();
        Ways { from, to, knots: knots(a, b), stops }
    }

    /// Where a place along `from` is along `to`, both in sections.
    fn along(&self, x: f64) -> f64 {
        if let Some(k) = self.knots.iter().find(|k| k.shared && (k.from - x).abs() < LEAST) {
            return k.to;
        }
        let over = self.knots.windows(2).find(|w| w[0].from <= x && x <= w[1].from && w[1].from > w[0].from);
        over.map_or(self.knots[self.knots.len() - 1].to, |w| w[0].to + (w[1].to - w[0].to) * (x - w[0].from) / (w[1].from - w[0].from))
    }

    /// The nearest stop that is in both, from `stop` on by `step`, and how many steps away; None when none is.
    fn known(&self, stop: usize, step: usize) -> Option<(usize, usize, usize)> {
        let n = self.stops.len();
        (0..n).map(|k| (k, (stop + k * step) % n)).find_map(|(k, i)| Some((k, i, self.stops[i]?)))
    }

    /// Where a place on side `side` is on `to`, `across` of the way to the next stop: by the length round the ring from the last stop that is in both to the
    /// next one that is.
    fn round(&self, s: usize, t: f64, side: usize, across: f64) -> Spot {
        let (n, m) = (self.stops.len(), self.to.layout.stops.len());
        let (s2, t2) = self.to.ring_at(self.along(self.from.station(s, t)));
        // With no corner in both, once round from the first of each.
        let (back, first, first2) = self.known(side, n - 1).unwrap_or((side, 0, 0));
        let (on, _, last2) = self.known((side + 1) % n, 1).unwrap_or((n - 1 - side, 0, 0));
        let before: f64 = (0..back).map(|k| self.from.long(s, t, first + k)).sum();
        let here = self.from.long(s, t, side);
        let after: f64 = (0..on).map(|k| self.from.long(s, t, side + 1 + k)).sum();
        let all = before + here + after;
        let share = if all > 0.0 { (before + here * across) / all } else { 0.0 };
        let sides = if last2 > first2 { last2 - first2 } else { last2 + m - first2 };
        let long: Vec<f64> = (0..sides).map(|k| self.to.long(s2, t2, first2 + k)).collect();
        let mut want = share * long.iter().sum::<f64>();
        let mut k = 0;
        while k + 1 < sides && want > long[k] {
            want -= long[k];
            k += 1;
        }
        let across = if long[k] > 0.0 { (want / long[k]).clamp(0.0, 1.0) } else { 0.0 };
        let (j, r) = self.to.along_side(s2, t2, (first2 + k) % m, across);
        Spot { s: s2, t: t2, j, r }
    }

    /// Where place `k` of ring `s` is on `to`. A round corner that is sharp there, and the other way round, goes to the middle of the other.
    fn place(&self, s: usize, k: usize) -> Vec3 {
        let (a, b) = (&self.from.layout, &self.to.layout);
        let (stop, point) = a.spots[k];
        let Some(stop2) = self.stops[stop] else {
            let (side, across) = self.from.across(s, 0.0, k, 0.0);
            return self.to.at(&self.round(s, 0.0, side, across));
        };
        let (s2, t2) = self.to.ring_at(self.along(self.from.station(s, 0.0)));
        let k2 = if is_round(a, stop) == is_round(b, stop2) { b.place(stop2, point) } else { None };
        self.to.between(s2, t2, k2.unwrap_or(b.stops[stop2].mid))
    }

    /// Where a point on the old skin is, or one off it, which keeps its place over the skin under it. None for one too far off to belong to it.
    fn point(&self, p: &Vec3) -> Option<Vec3> {
        let near = self.from.nearest(p, REACH_FT)?;
        let (was, now) = match near.on {
            FaceOf::Side { ring, side } => {
                let (s, j) = (ring as usize, side as usize);
                let (side, across) = self.from.across(s, near.t, j, near.r);
                let to = self.round(s, near.t, side, across);
                if near.far < SAME_FT {
                    return Some(self.to.frame_on(to.s, to.t, to.j, to.r).map_or_else(|| self.to.at(&to), |m| [m[3], m[7], m[11]]));
                }
                (self.from.frame_on(s, near.t, j, near.r)?, self.to.frame_on(to.s, to.t, to.j, to.r)?)
            }
            FaceOf::HoleSide { .. } | FaceOf::HoleBack { .. } => return None,
            on => {
                let end = usize::from(on == FaceOf::End);
                (self.from.frame_on_end(end, near.t, near.r)?, self.to.frame_on_end(end, near.t, near.r)?)
            }
        };
        Some(apply_point(&multiply(&now, &invert_affine(&was).ok()?), p))
    }

    /// Where every corner of some meshes of the part went, each once: a drawn place to where it was drawn now, any other with the skin under it. Those that
    /// stayed aren't among them.
    pub fn moves(&self, meshes: &[&Mesh]) -> Vec<[Vec3; 2]> {
        let mut seen: HashSet<[u64; 3]> = HashSet::new();
        let mut out = vec![];
        for p in meshes.iter().flat_map(|m| m.shape.pos.view().iter()) {
            if !seen.insert(p.map(|x| (x + 0.0).to_bits())) {
                continue;
            }
            let to = self.drawn(p).map_or_else(|| self.point(p), |(s, k)| Some(self.place(s, k)));
            out.extend(to.filter(|q| distance(p, q) > LEAST).map(|q| [*p, q]));
        }
        out
    }

    /// The drawn place that a corner of the part is. Of a round corner that is sharp there the middle one.
    fn drawn(&self, p: &Vec3) -> Option<(usize, usize)> {
        let near = self.from.nearest(p, SAME_FT)?;
        let rings = &self.from.rings;
        let around: Vec<usize> = match near.on {
            FaceOf::Side { ring, .. } => vec![ring as usize, ring as usize + 1],
            FaceOf::Start => vec![0],
            FaceOf::End => vec![rings.len() - 1],
            FaceOf::HoleSide { .. } | FaceOf::HoleBack { .. } => return None,
        };
        let layout = &self.from.layout;
        around.into_iter().find_map(|s| {
            let is = |k: &usize| distance(&rings[s].places[*k], p) < SAME_FT;
            let k = (0..layout.n).find(is)?;
            let mid = layout.stops[layout.spots[k].0].mid;
            Some((s, if is(&mid) { mid } else { k }))
        })
    }

    // -------------------------------------------------------------- what a face's look is taken from: `from` is the new skin and `to` the old one

    /// The old place of place `k` of ring `s`, for the look of a face beside it: where the texture was that belongs there. `round`: the face is a piece of a
    /// rounding that was one before.
    fn was(&self, s: usize, k: usize, round: bool) -> Vec3 {
        let (a, b) = (&self.from.layout, &self.to.layout);
        let (stop, point) = a.spots[k];
        let Some(stop2) = self.stops[stop] else { return self.place(s, k) };
        let (s2, t2) = self.to.ring_at(self.along(self.from.station(s, 0.0)));
        let (at, corner) = (self.from.rings[s].places[k], self.from.rings[s].sharp[k]);
        let same = b.place(stop2, point).filter(|_| is_round(a, stop) == is_round(b, stop2)).map(|k2| self.to.between(s2, t2, k2));
        let corner2 = self.to.sharp(s2, t2, b.stops[stop2].mid);
        // One that was rounded as much, or is a piece of that rounding, has the very place it had.
        if let Some(at2) = same.filter(|at2| round || (distance(&at, &corner) - distance(at2, &corner2)).abs() < 1e-6) {
            return at2;
        }
        // Else by the corner as if it were sharp, and its two sides: so the texture of a side stays where it is while the corner is rounded.
        let n = self.stops.len();
        let beside = |i: usize| {
            let i = i % n;
            let mid = a.stops[i].mid;
            let old = self.stops[i].map_or_else(|| self.place(s, mid), |x| self.to.sharp(s2, t2, b.stops[x].mid));
            (self.from.rings[s].sharp[mid], old)
        };
        let ((p, p2), (q, q2)) = (beside(stop + n - 1), beside(stop + 1));
        let w = weights(&[corner, p, q], &at);
        std::array::from_fn(|i| w[0] * corner2[i] + w[1] * p2[i] + w[2] * q2[i])
    }

    /// Maps a point on a hole skin in `self.from` to the corresponding old point in `self.to`.
    fn hole_old_point(&self, hole_id: &crate::companion::Text, side_copy: u8, p: &Vec3) -> Option<Vec3> {
        let new_h = self.from.holes.iter().find(|h| &h.id == hole_id && h.side_copy == side_copy)?;
        let old_h = find_matching_hole(&self.to.holes, new_h)?;
        // Check exact ring vertex match first.
        for ring in &new_h.rings {
            if let Some(k) = (0..new_h.n).find(|&k| distance(&ring.places[k], p) < SAME_FT) {
                let station = f64::from(ring.section) + ring.on;
                return Some(hole_sample(old_h, self.along(station), k, new_h.n));
            }
        }
        None
    }

    /// Maps a corner of an open end rim (`FaceOf::Start` / `FaceOf::End`) belonging to a hole loop back to the old hole ring.
    fn rim_hole_point(&self, is_end: bool, p: &Vec3) -> Option<Vec3> {
        for new_h in &self.from.holes {
            let nr = if is_end { new_h.rings.len() - 1 } else { 0 };
            if let Some(k) = (0..new_h.n).find(|&k| distance(&new_h.rings[nr].places[k], p) < SAME_FT) {
                let old_h = find_matching_hole(&self.to.holes, new_h)?;
                let or = if is_end { old_h.rings.len() - 1 } else { 0 };
                let ok = if old_h.n == new_h.n { k } else { ((k as f64 / new_h.n as f64) * old_h.n as f64).round() as usize % old_h.n };
                return Some(old_h.rings[or].places[ok]);
            }
        }
        None
    }

    /// The old faces of which the one on side `i` after ring `s` may be a part, the largest first.
    fn sources(&self, s: usize, i: usize) -> Vec<FaceOf> {
        let (a, b) = (&self.from.layout, &self.to.layout);
        let n = self.stops.len();
        let flat_of = |side: usize| -> Vec<usize> {
            let between = self.known(side, n - 1).zip(self.known((side + 1) % n, 1)).filter(|(a, b)| a.1 != b.1);
            // With fewer than two corners in both, the one that lies there.
            let Some(((_, _, first), (_, _, last))) = between else { return vec![self.round(s, 0.5, side, 0.5).j] };
            let m = b.stops.len();
            let sides = if last > first { last - first } else { last + m - first };
            (0..sides).map(|k| b.flat((first + k) % m)).collect()
        };
        let pieces = match a.piece(i) {
            Piece::Flat { side } => flat_of(side),
            Piece::Round { stop, point } => match self.stops[stop].filter(|x| is_round(b, *x)) {
                Some(x) => (0..b.n).filter(|j| b.piece(*j) == Piece::Round { stop: x, point }).collect(),
                // The side before it: in the ring's order the one that ends there, and on a half's image the one that begins there.
                None => flat_of(if a.stops[stop].image { stop } else { (stop + n - 1) % n }),
            },
        };
        let (x, y) = (self.along(self.from.station(s, 0.0)), self.along(self.from.station(s, 1.0)));
        let (lo, hi) = (x.min(y), x.max(y));
        let mut rings: Vec<(usize, f64)> = (0..self.to.rings.len() - 1)
            .filter_map(|q| {
                let (from, to) = (self.to.station(q, 0.0), self.to.station(q, 1.0));
                let over = hi.min(to) - lo.max(from);
                (over > LEAST).then(|| (q, over / (to - from)))
            })
            .collect();
        if rings.is_empty() {
            rings.push((self.to.ring_at(lo).0, 1.0));
        }
        let area = |q: usize, j: usize| {
            let [p, u, v, w] = [(0.0, j), (0.0, j + 1), (1.0, j + 1), (1.0, j)].map(|(t, k)| self.to.between(q, t, k));
            length(&cross(&sub(&v, &p), &sub(&w, &u))) / 2.0
        };
        let mut all: Vec<(f64, FaceOf)> = rings.iter().flat_map(|(q, share)| pieces.iter().map(move |j| (*q, *j, *share))).map(|(q, j, share)| (area(q, j) * share, FaceOf::Side { ring: q as u32, side: j as u32 })).collect();
        all.sort_by(|a, b| b.0.total_cmp(&a.0));
        all.into_iter().map(|x| x.1).collect()
    }
}

fn is_round(l: &Layout, stop: usize) -> bool {
    l.round[l.stops[stop].corner]
}

fn find_matching_hole<'a>(holes: &'a [HoleSkin], target: &HoleSkin) -> Option<&'a HoleSkin> {
    holes
        .iter()
        .find(|h| h.id == target.id && h.side_copy == target.side_copy)
        .or_else(|| holes.iter().find(|h| h.id == target.id))
        .or_else(|| holes.iter().find(|h| h.hole == target.hole && h.side_copy == target.side_copy))
}

fn hole_station(h: &HoleSkin, r: usize) -> f64 {
    let ring = &h.rings[r.min(h.rings.len() - 1)];
    f64::from(ring.section) + ring.on
}

/// Samples a corner position on `h` at section station `station` and corner index `k` (scaled when corner count changed).
fn hole_sample(h: &HoleSkin, station: f64, k: usize, from_n: usize) -> Vec3 {
    let last = h.rings.len().saturating_sub(2);
    let s = (0..=last).rev().find(|&r| hole_station(h, r) <= station + 1e-12).unwrap_or(0);
    let a = hole_station(h, s);
    let b = hole_station(h, s + 1);
    let t = if b > a + 1e-12 { ((station - a) / (b - a)).clamp(0.0, 1.0) } else { 0.0 };
    let hk = if h.n == from_n { k % h.n } else { ((k as f64 / from_n as f64) * h.n as f64).round() as usize % h.n };
    crate::vec3::lerp(&h.rings[s].places[hk], &h.rings[(s + 1).min(h.rings.len() - 1)].places[hk], t)
}

/// Maps a point `p` on `new_h`'s back-wall cap into `old_h`'s back-wall cap by relative position in the cap's bbox.
fn hole_back_old_point(new_h: &HoleSkin, old_h: &HoleSkin, p: &Vec3) -> Vec3 {
    let (Some(nr), Some(or)) = (new_h.back_end, old_h.back_end) else { return *p };
    let bounds = |pts: &[Vec3]| -> (Vec3, Vec3) {
        let lo = [0, 1, 2].map(|k| pts.iter().map(|v| v[k]).fold(f64::INFINITY, f64::min));
        let hi = [0, 1, 2].map(|k| pts.iter().map(|v| v[k]).fold(f64::NEG_INFINITY, f64::max));
        (lo, hi)
    };
    let (nlo, nhi) = bounds(&new_h.rings[nr].places);
    let (olo, ohi) = bounds(&old_h.rings[or].places);
    std::array::from_fn(|k| {
        let nspan = nhi[k] - nlo[k];
        if nspan > 1e-9 {
            olo[k] + ((p[k] - nlo[k]) / nspan) * (ohi[k] - olo[k])
        } else {
            0.5 * (olo[k] + ohi[k])
        }
    })
}

// ------------------------------------------------------------------ the looks

/// What the faces of a part look like, by the drawn face each lies on.
pub(super) struct Looks<'a> {
    mesh: &'a Mesh,
    /// The triangles on a drawn face, each with its stored face.
    on: HashMap<FaceOf, Vec<(u32, u32)>>,
    /// The drawn faces that were lit flat by hand, where the drawing has them round.
    flat: HashSet<FaceOf>,
}

impl<'a> Looks<'a> {
    /// `mesh`: the part as it is; `drawn`: as its sections have it.
    pub fn of(mesh: &'a Mesh, drawn: &Built, skin: &Skin) -> Looks<'a> {
        let mut on: HashMap<FaceOf, Vec<(u32, u32)>> = HashMap::new();
        for f in 0..mesh.faces() {
            for t in mesh.tris(f) {
                let p = mesh.shape.pos.view().tri(t);
                let middle = std::array::from_fn(|k| (p[0][k] + p[1][k] + p[2][k]) / 3.0);
                if let Some(near) = skin.nearest(&middle, ON_SKIN_FT) {
                    on.entry(near.on).or_default().push((t, f));
                }
            }
        }
        let is_flat = |m: &Mesh, t: u32| {
            let own = tri_normal(&m.shape.pos.view().tri(t).map(|p| *p));
            (0..3).all(|k| dot(m.nrm.view().at(t * 3 + k), &own) > 0.9999)
        };
        let of = &drawn.mesh.of;
        let round = (0..of.len()).filter(|f| drawn.mesh.faces.tris(*f as u32).any(|t| !is_flat(&drawn.mesh.faces, t))).map(|f| of[f]);
        let flat = round.filter(|f| on.get(f).is_some_and(|l| l.iter().all(|(t, _)| is_flat(mesh, *t)))).collect();
        Looks { mesh, on, flat }
    }

    /// The triangles that the look of a face comes from. Where the part has nothing left on that drawn face, those of the nearest one of the same side.
    fn at(&self, sources: &[FaceOf]) -> Option<(FaceOf, &[(u32, u32)])> {
        if let Some((f, l)) = sources.iter().find_map(|f| self.on.get(f).map(|l| (*f, &l[..]))) {
            return Some((f, l));
        }
        match *sources.first()? {
            FaceOf::Side { ring, side } => {
                let beside = |f: &FaceOf| if let FaceOf::Side { ring: r, side: s } = f { (*s == side).then(|| (r.abs_diff(ring), *r)) } else { None };
                self.on.iter().filter_map(|(f, l)| Some((beside(f)?, *f, &l[..]))).min_by_key(|x| x.0).map(|x| (x.1, x.2))
            }
            FaceOf::HoleSide { hole, side_copy, ring, side } => {
                let same_side = |f: &FaceOf| {
                    if let FaceOf::HoleSide { hole: h, side_copy: sc, ring: r, side: s } = f {
                        (*h == hole && *sc == side_copy && *s == side).then(|| (r.abs_diff(ring), *r))
                    } else {
                        None
                    }
                };
                if let Some(hit) = self.on.iter().filter_map(|(f, l)| Some((same_side(f)?, *f, &l[..]))).min_by_key(|x| x.0) {
                    return Some((hit.1, hit.2));
                }
                let same_hole = |f: &FaceOf| {
                    if let FaceOf::HoleSide { hole: h, side_copy: sc, ring: r, .. } = f {
                        (*h == hole && *sc == side_copy).then(|| (r.abs_diff(ring), *r))
                    } else {
                        None
                    }
                };
                self.on.iter().filter_map(|(f, l)| Some((same_hole(f)?, *f, &l[..]))).min_by_key(|x| x.0).map(|x| (x.1, x.2))
            }
            FaceOf::HoleBack { hole, .. } => self
                .on
                .iter()
                .find(|(f, _)| matches!(f, FaceOf::HoleBack { hole: h, .. } if *h == hole))
                .map(|(f, l)| (*f, &l[..])),
            FaceOf::Start | FaceOf::End => None,
        }
    }
}

/// The faces of `made`, a form's new ones, in the looks their old ones had: the texture and its place, the paint, the finish and the glow. `fresh`: the same
/// faces as a new form has them, for those that weren't there. `back`: the way from the new skin to the old one. `flat`: whether all of it is to be
/// lit flat, None to leave that as it was.
pub(super) fn in_old_looks(made: &Built, fresh: &Arc<Mesh>, back: &Ways, looks: &Looks, flat: Option<bool>) -> Arc<Mesh> {
    let (rings, n) = (&made.mesh.rings, made.layout.n);
    let mut out = MeshBuilder::new(fresh.corners_len() / 3, fresh.faces() as usize);
    let (pos, nrm) = (fresh.shape.pos.view(), fresh.nrm.view());
    for f in 0..fresh.faces() {
        let of = made.mesh.of[f as usize];
        let (sources, around, round, hole_map) = match of {
            FaceOf::Side { ring, side } => {
                let (s, i) = (ring as usize, side as usize);
                let sources = back.sources(s, i);
                let round = matches!((made.layout.piece(i), sources.first()), (Piece::Round { .. }, Some(FaceOf::Side { side, .. })) if matches!(back.to.layout.piece(*side as usize), Piece::Round { .. }));
                (sources, vec![(s, i), (s, (i + 1) % n), (s + 1, (i + 1) % n), (s + 1, i)], round, None)
            }
            FaceOf::Start => (vec![of], (0..n).map(|k| (0, k)).collect(), false, Some((false, None))),
            FaceOf::End => (vec![of], (0..n).map(|k| (rings.len() - 1, k)).collect(), false, Some((true, None))),
            FaceOf::HoleSide { hole, side_copy, ring, side } => {
                let new_h = back.from.holes.iter().find(|h| h.hole == hole && h.side_copy == side_copy);
                let old_h = new_h.and_then(|nh| find_matching_hole(&back.to.holes, nh));
                let sources = match (new_h, old_h) {
                    (Some(nh), Some(oh)) => {
                        let st = hole_station(nh, ring as usize);
                        let mapped_st = back.along(st);
                        let old_ring = (0..oh.rings.len().saturating_sub(1))
                            .min_by(|&a, &b| (hole_station(oh, a) - mapped_st).abs().total_cmp(&(hole_station(oh, b) - mapped_st).abs()))
                            .unwrap_or(0);
                        let old_side = if oh.n == nh.n { side as usize } else { ((side as f64 / nh.n as f64) * oh.n as f64).round() as usize % oh.n };
                        vec![FaceOf::HoleSide { hole: oh.hole, side_copy: oh.side_copy, ring: old_ring as u32, side: old_side as u32 }]
                    }
                    _ => vec![of],
                };
                (sources, vec![], false, Some((false, new_h.map(|nh| (nh.id.clone(), nh.side_copy, false)))))
            }
            FaceOf::HoleBack { hole, side_copy } => {
                let new_h = back.from.holes.iter().find(|h| h.hole == hole && h.side_copy == side_copy);
                let old_h = new_h.and_then(|nh| find_matching_hole(&back.to.holes, nh));
                let sources = match old_h {
                    Some(oh) => vec![FaceOf::HoleBack { hole: oh.hole, side_copy: oh.side_copy }],
                    None => vec![of],
                };
                (sources, vec![], false, Some((false, new_h.map(|nh| (nh.id.clone(), nh.side_copy, true)))))
            }
        };
        let Some((source, tris)) = looks.at(&sources) else {
            out.copy_face(fresh, f);
            continue;
        };
        let was = |p: &Vec3| {
            if let Some((s, k)) = around.iter().find(|(s, k)| rings[*s].places[*k] == *p) {
                return back.was(*s, *k, round);
            }
            if let Some((is_end, h_info)) = &hole_map {
                match h_info {
                    Some((hid, sc, false)) => {
                        if let Some(q) = back.hole_old_point(hid, *sc, p) {
                            return q;
                        }
                    }
                    Some((hid, sc, true)) => {
                        if let Some(nh) = back.from.holes.iter().find(|h| &h.id == hid && h.side_copy == *sc) {
                            if let Some(oh) = find_matching_hole(&back.to.holes, nh) {
                                return hole_back_old_point(nh, oh, p);
                            }
                        }
                    }
                    None => {
                        if let Some(q) = back.rim_hole_point(*is_end, p) {
                            return q;
                        }
                    }
                }
            }
            back.point(p).unwrap_or(*p)
        };
        let old: Vec<Vec3> = pos.iter_of(fresh.corners(f)).map(was).collect();
        let middle = scale(&old.iter().fold([0.0; 3], |s, p| crate::vec3::add(&s, p)), 1.0 / old.len() as f64);
        // Of the pieces a cut left of the old face, the one under the new one's middle.
        let m = looks.mesh;
        let corners = |t: u32| m.shape.pos.view().tri(t).map(|p| *p);
        let off = |t: u32| distance(&middle, &super::kernel::closest_on_tri(&middle, &corners(t)));
        let has_area = |t: u32| {
            let [a, b, c] = corners(t);
            length(&cross(&sub(&b, &a), &sub(&c, &a))) > 1e-7
        };
        let best = tris.iter().filter(|(t, _)| has_area(*t)).map(|(t, f)| (off(*t), *t, *f)).min_by(|a, b| a.0.total_cmp(&b.0));
        let Some((_, t, face)) = best else {
            out.copy_face(fresh, f);
            continue;
        };
        let from: [Corner; 3] = [0, 1, 2].map(|k| corner_of(m, t * 3 + k));
        let place = corners(t);
        let lit_flat = flat.unwrap_or_else(|| looks.flat.contains(&source));
        for ((c, old), tri) in fresh.corners(f).zip(&old).zip(fresh.tris(f).flat_map(|t| [t; 3])) {
            let look = bary_corner(&from, &weights(&place, old));
            let normal = if lit_flat { tri_normal(&pos.tri(tri).map(|p| *p)).map(|x| x + 0.0) } else { *nrm.at(c) };
            out.corner(*pos.at(c), normal, look.uv, &look.extra);
        }
        out.face(fresh.kind(f), m.attr(face), fresh.face_edges(f), None);
        out.as_in(fresh, f);
    }
    out.finish(Some(fresh))
}
