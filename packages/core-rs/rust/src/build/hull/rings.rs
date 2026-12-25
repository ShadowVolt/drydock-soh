// SPDX-License-Identifier: MIT
//! A form's faces from rings of places: what a loft along an axis, on frames or along a path (loft.rs) can't take. Its sections needn't be flat, corners
//! may stand in one place, two sections may stand on one spot (a step), and a section may go back inside the form (a dish).
//!
//! - **Every ring has the same places in the same order:** a corner that is round in one section has its five points in all, in one place where it is sharp
//!   (companion/outline.rs `points`). A half's ring is its own places from the bottom up and then their images from the top down, those on the
//!   middle too.
//! - A side is a quad where it is flat, else two triangles, else a triangle or nothing, by how many of its places differ.
//! - **A side is parted along the diagonal that its light runs over best** (`Frame::turned`), never by which place comes first: a half's image goes round the
//!   other way, and both sides of the ship have to catch the light alike. Whoever reads the skin (`Skin`) asks the same answer.
//! - `smooth` adds three rings to every stretch of 0.25 m or more: a curve through all sections whose slope never takes it past a neighbor.
//! - The solid is closed and outward (`check_closed_solid`) when both ends are, or Cut and Plates refuse it.
//!
//! `Skin` finds places on a form again after it changed, for form_ways.rs.
//!
//! Prior art: the slopes of the curve are limited as in Fritsch and Carlson's monotone cubic interpolation (SIAM J. Numer. Anal. 17, 1980): a slope of
//! at most three times that of either stretch beside it keeps the curve between their ends.

use super::frames::MAX_SWEEP_PAIRS;
use super::kernel::{closest_on_tri, faces_of_polys, Corner, Poly, Tri, TriGrid};
use crate::build::clean::clean_faces;
use crate::build::fresh_look::{laid_polygon, tiles_round, TILE_FT};
use crate::build::shapes::{MAX_LOFT_POINTS, MAX_PROFILE_POINTS, MIN_EDGE_FT};
use crate::checks::triangle_budget::{max_shape_triangles, over_budget, triangles};
use crate::companion::drawings::{section_axes, FormDrawing, FormEnds, FormSection, IMAGE};
use crate::companion::outline::{Outline, OutlineCorner, WhyNot, ROUND_POINTS};
use crate::companion::Text;
use crate::format::errors::SohError;
use crate::format::units::FEET_PER_METER;
use crate::geometry::normals::{fallback_min_dot, SMOOTH_CREASE_DEG};
use crate::geometry::rasterise::{tri_collapsed, tri_normal};
use crate::js::jsmath::cos;
use crate::js::jsnum::{fround, js_round};
use crate::mesh::{Columns, Mesh};
use crate::model::index::QuickMap;
use crate::model::mat4::{apply_vector, invert_affine, Mat4, PointMap};
use crate::vec3::{add, area_twice, box_of, cross, distance, dot, length, lerp, newell, scale, sub, unit_div_over, Vec2, Vec3};
use std::sync::Arc;

/// A form's faces, and what each is of.
#[derive(Clone)]
pub struct FormMesh {
    /// In the ship.
    pub faces: Arc<Mesh>,
    /// For each stored face, in their order.
    pub of: Vec<FaceOf>,
    /// The rings it was made from, those of the curve among them.
    pub rings: Vec<Ring>,
    /// The corner each place of a ring is of, by its id; under a half's image with a "-" before it. As many as a ring has places.
    pub sides: Vec<Text>,
}

/// What a face is of. The texture, its place, the glow and the marks on it are carried over a change by this.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum FaceOf {
    /// Between ring `ring` and the next, on the side from place `side` to the next.
    Side { ring: u32, side: u32 },
    Start,
    End,
}

/// The places of one ring, in the ship, and where along the form it is: `on` of the way from section `section` to the next, 0 for the section itself.
#[derive(Clone, PartialEq, Debug)]
pub struct Ring {
    pub section: u32,
    pub on: f64,
    pub places: Vec<Vec3>,
    /// For each place, where its corner would be if it were sharp.
    pub sharp: Vec<Vec3>,
}

/// A stretch shorter than this gets no rings of the curve.
const CURVED_FT: f64 = 0.25 * FEET_PER_METER;
/// Where along such a stretch they are.
const BETWEEN: [f64; 3] = [0.25, 0.5, 0.75];
/// Two sections nearer than this along the form are on one spot.
const STEP_FT: f64 = 1e-6;
/// Two ways to part a side whose light or whose length differ by less than this are alike.
const ALIKE: f64 = 1e-6;
/// A side whose fourth corner is nearer than this to the plane of the others looks the same whichever way it is parted.
const FLAT_FT: f64 = 1e-3;
/// This near to a part's faces a place is on them.
const ON_PART_FT: f64 = 0.005;
/// Two triangles that go through each other by less than this only touch.
const THROUGH_FT: f64 = 1e-3;

fn refused<T>(text: impl std::fmt::Display) -> Result<T, SohError> {
    Err(SohError::new(format!("can't make this form: {text}")))
}

/// A cross-section as the user counts them, from 1.
fn section_name(i: usize) -> String {
    format!("section {}", i + 1)
}

// ------------------------------------------------------------------ how a ring's places follow one another

/// A corner in a ring's order, or the image of one. Its key is the corner's id, with a "-" before it for an image.
#[derive(Clone, PartialEq, Debug)]
pub(super) struct Stop {
    pub key: Text,
    /// Its number in the form's corners.
    pub corner: usize,
    pub image: bool,
    /// Its place in a ring; the middle one of a round corner's.
    pub mid: usize,
}

/// A stretch from one place of a ring to the next: a piece of a rounding, or what is flat of the side after a stop.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Piece {
    /// From point `point` of a corner to the next, counted as the corner's own side counts them.
    Round { stop: usize, point: usize },
    Flat { side: usize },
}

/// The order of a ring's places, the same for all rings of a form.
#[derive(Clone)]
pub(super) struct Layout {
    /// How many places a ring has.
    pub n: usize,
    /// Each place's stop and point.
    pub spots: Vec<(usize, usize)>,
    /// In the ring's order. Side `i` runs from stop `i` to the next.
    pub stops: Vec<Stop>,
    /// Which corners are round in some section.
    pub round: Vec<bool>,
}

impl Layout {
    pub fn of(f: &FormDrawing) -> Layout {
        let corners = f.corners.len();
        let round: Vec<bool> = (0..corners).map(|i| f.sections.iter().any(|s| s.radii[i] > 0.0)).collect();
        let order: Vec<(usize, bool)> = (0..corners).map(|i| (i, false)).chain((0..if f.half { corners } else { 0 }).rev().map(|i| (i, true))).collect();
        let (mut stops, mut spots) = (vec![], vec![]);
        for (i, (corner, image)) in order.iter().enumerate() {
            let points = if round[*corner] { ROUND_POINTS } else { 1 };
            let id = &f.corners[*corner];
            stops.push(Stop { key: if *image { image_of(id) } else { id.clone() }, corner: *corner, image: *image, mid: spots.len() + (points - 1) / 2 });
            spots.extend((0..points).map(|k| (i, if *image { points - 1 - k } else { k })));
        }
        Layout { n: spots.len(), spots, stops, round }
    }

    pub fn piece(&self, j: usize) -> Piece {
        let ((a, p), (b, q)) = (self.spots[j % self.n], self.spots[(j + 1) % self.n]);
        if a == b && p != q { Piece::Round { stop: a, point: p.min(q) } } else { Piece::Flat { side: a } }
    }

    /// The place that the flat piece of a side begins at.
    pub fn flat(&self, side: usize) -> usize {
        self.spots.iter().rposition(|s| s.0 == side).unwrap_or(0)
    }

    /// The place that is point `point` of a stop.
    pub fn place(&self, stop: usize, point: usize) -> Option<usize> {
        self.spots.iter().position(|s| *s == (stop, point))
    }

    /// How many places on from the middle of side `side`'s stop to that of the next.
    fn steps(&self, side: usize) -> usize {
        let (a, b) = (self.stops[side].mid, self.stops[(side + 1) % self.stops.len()].mid);
        // One corner alone would run all the way round to itself.
        if b > a { b - a } else { b + self.n - a }
    }
}

fn image_of(id: &Text) -> Text {
    Text::from(format!("{IMAGE}{id}"))
}

// ------------------------------------------------------------------ the rings

/// A section's own places, and those its corners would have if they were sharp: each across, up and along the form.
fn section_places(f: &FormDrawing, s: &FormSection, round: &[bool]) -> [Vec<Vec3>; 2] {
    let (axes, n) = (section_axes(f.axis), s.places.len());
    let seen: Vec<Vec3> = s.places.iter().map(|p| axes.map(|k| p[k])).map(|[u, v, w]| [if f.half { u.max(0.0) } else { u }, v, w]).collect();
    let corners = f.corners.iter().zip(&seen).zip(&s.radii).map(|((id, p), r)| OutlineCorner { id: id.clone(), at: [p[0], p[1]], radius: *r }).collect();
    let line = Outline { corners, closed: true, half: f.half, extra: None };
    let is_round = |id: &Text| f.corners.iter().position(|c| c == id).is_some_and(|i| round[i]);
    let mut of: Vec<Vec<Vec3>> = vec![vec![]; n];
    let image = |p: &Vec3| -> Vec3 { [0.0 - p[0], p[1], p[2]] };
    for (at, i) in line.points(&is_round) {
        let p = &seen[i];
        // Past a half's end is the image of the corner itself, or of its other neighbor when it stands on the middle.
        let on_middle = p[0] <= STEP_FT;
        let past = |inward: usize| if on_middle { image(&seen[inward]) } else { image(p) };
        let before = if i > 0 { seen[i - 1] } else if f.half { past(1) } else { seen[n - 1] };
        let after = if i + 1 < n { seen[i + 1] } else if f.half { past(n - 2) } else { seen[0] };
        of[i].push([at[0], at[1], along_at(&at, p, &before, &after)]);
    }
    for (i, l) in of.iter_mut().enumerate() {
        // Of a round corner on a half's middle only this half's points were given: the others are where the middle one is.
        let missing = if round[i] { ROUND_POINTS } else { 1 } - l.len();
        let (first, last) = (l[0], l[l.len() - 1]);
        if i == 0 { drop(l.splice(0..0, vec![first; missing])) } else { l.extend(vec![last; missing]) }
    }
    let sharp = of.iter().zip(&seen).flat_map(|(l, p)| vec![*p; l.len()]).collect();
    [of.concat(), sharp]
}

/// How far along the form a point of corner `p`'s rounding is: on the plane of the corner and its two neighbors, as a section may lean.
fn along_at(at: &Vec2, p: &Vec3, before: &Vec3, after: &Vec3) -> f64 {
    let (a, b, d) = (sub(before, p), sub(after, p), [at[0] - p[0], at[1] - p[1]]);
    let det = a[0] * b[1] - a[1] * b[0];
    if det.abs() < 1e-12 || d == [0.0; 2] {
        return p[2];
    }
    p[2] + a[2] * (d[0] * b[1] - d[1] * b[0]) / det + b[2] * (a[0] * d[1] - a[1] * d[0]) / det
}

/// The slope at section `s`, of a value over the length along the form: the way from its neighbors' values, but never so steep that the curve would go past
/// one. `own`: the stretch it is asked for, which begins or ends there.
fn slope(value: &dyn Fn(usize) -> f64, at: &[f64], s: usize, own: usize) -> f64 {
    let long = |k: usize| at[k + 1] - at[k];
    let of = |k: usize| (value(k + 1) - value(k)) / long(k);
    let other = if own == s { s.checked_sub(1) } else { (s + 1 < at.len()).then_some(s) };
    // Nothing runs on over a step, nor where the form turns back.
    let Some(other) = other.filter(|k| long(*k).abs() > STEP_FT && (long(*k) > 0.0) == (long(own) > 0.0)) else { return of(own) };
    let (a, b) = (of(own), of(other));
    if a * b <= 0.0 {
        return 0.0;
    }
    let mean = (a * long(own) + b * long(other)) / (long(own) + long(other));
    mean.signum() * mean.abs().min(3.0 * a.abs().min(b.abs()))
}

/// A value `t` of the way from section `s` to the next: straight between the two, or on the curve through all of them.
pub fn between(at: &[f64], value: &dyn Fn(usize) -> f64, s: usize, t: f64, smooth: bool) -> f64 {
    let (a, b) = (value(s), value(s + 1));
    if !smooth {
        return a + (b - a) * t;
    }
    let (h, t2, t3) = (at[s + 1] - at[s], t * t, t * t * t);
    let [from, to] = [s, s + 1].map(|x| slope(value, at, x, s));
    (2.0 * t3 - 3.0 * t2 + 1.0) * a + (t3 - 2.0 * t2 + t) * h * from + (3.0 * t2 - 2.0 * t3) * b + (t3 - t2) * h * to
}

/// The places of each section, across and up, roundings and a half's images included: as many for each, in one order.
pub fn section_points(f: &FormDrawing) -> Vec<Vec<Vec2>> {
    let layout = Layout::of(f);
    let of = |s: &FormSection| -> Vec<Vec2> {
        let [own, _] = section_places(f, s, &layout.round);
        let images = own.iter().rev().filter(|_| f.half).map(|p| [0.0 - p[0], p[1]]);
        own.iter().map(|p| [p[0], p[1]]).chain(images).collect()
    };
    f.sections.iter().map(of).collect()
}

/// The rings of a form in the ship: its sections, and between them those of the curve.
pub(super) fn form_rings(f: &FormDrawing, layout: &Layout) -> Vec<Ring> {
    let axes = section_axes(f.axis);
    let own = layout.n / if f.half { 2 } else { 1 };
    // Each section's places, and after them the sharp ones.
    let sections: Vec<Vec<Vec3>> = f.sections.iter().map(|s| section_places(f, s, &layout.round).concat()).collect();
    let at: Vec<f64> = f.sections.iter().map(|s| s.at).collect();
    let map = PointMap::new(&f.frame);
    let ship = |p: &Vec3| {
        let mut q = [0.0; 3];
        axes.iter().zip(p).for_each(|(k, x)| q[*k] = *x);
        map.at(&q)
    };
    let whole = |l: &[Vec3]| -> Vec<Vec3> {
        let images = l.iter().rev().filter(|_| f.half).map(|p| [0.0 - p[0], p[1], p[2]]);
        l.iter().copied().chain(images).map(|p| ship(&p)).collect()
    };
    let ring = |section: usize, on: f64, l: &[Vec3]| Ring { section: section as u32, on, places: whole(&l[..own]), sharp: whole(&l[own..]) };
    let mut out = vec![];
    for s in 0..sections.len() {
        out.push(ring(s, 0.0, &sections[s]));
        if !f.smooth || sections.len() < 3 || s + 1 == sections.len() || (at[s + 1] - at[s]).abs() < CURVED_FT {
            continue;
        }
        let h = at[s + 1] - at[s];
        let slopes: Vec<[[f64; 2]; 2]> = (0..sections[s].len()).map(|j| [0, 1].map(|k| [s, s + 1].map(|x| slope(&|i| sections[i][j][k], &at, x, s)))).collect();
        for t in BETWEEN {
            let (t2, t3) = (t * t, t * t * t);
            let l: Vec<Vec3> = (0..sections[s].len())
                .map(|j| {
                    let (a, b) = (&sections[s][j], &sections[s + 1][j]);
                    let curve = |k: usize| {
                        let [from, to] = slopes[j][k];
                        (2.0 * t3 - 3.0 * t2 + 1.0) * a[k] + (t3 - 2.0 * t2 + t) * h * from + (3.0 * t2 - 2.0 * t3) * b[k] + (t3 - t2) * h * to
                    };
                    [curve(0), curve(1), a[2] + (b[2] - a[2]) * t]
                })
                .collect();
            out.push(ring(s, t, &l));
        }
    }
    out
}

/// The places in the ship of a form's sections, roundings included.
pub fn drawn_places(f: &FormDrawing) -> Vec<Vec3> {
    form_rings(f, &Layout::of(f)).into_iter().filter(|r| r.on == 0.0).flat_map(|r| r.places).collect()
}

/// Refuses a form that nothing can be made of, before anything is.
fn check_sections(f: &FormDrawing, layout: &Layout) -> Result<(), SohError> {
    let rings = f.sections.len() * if f.smooth { 1 + BETWEEN.len() } else { 1 };
    let tris = 2 * rings * layout.n;
    if tris as f64 > max_shape_triangles() {
        return Err(over_budget("can't make this form", &format!("its sections make up to {}", triangles(tris as f64)), Some(". Use fewer sections or fewer corners"), None));
    }
    if layout.n as f64 > MAX_PROFILE_POINTS || (rings * layout.n) as f64 > MAX_LOFT_POINTS {
        return refused(format!("its {} sections of {} points each are too many. Use fewer sections or fewer corners", f.sections.len(), layout.n));
    }
    let [across, up, _] = section_axes(f.axis);
    for (i, s) in f.sections.iter().enumerate() {
        let corners = f.corners.iter().zip(&s.places).map(|(id, p)| OutlineCorner { id: id.clone(), at: [if f.half { p[across].max(0.0) } else { p[across] }, p[up]], radius: 0.0 }).collect();
        let line = Outline { corners, closed: true, half: f.half, extra: None };
        let all: Vec<Vec2> = line.round(&|_| false).into_iter().map(|p| p.0).collect();
        // One that closed up to an edge or a point is an end like any other.
        let spread: f64 = all.windows(2).map(|w| area_twice(&[all[0], w[0], w[1]]).abs()).sum();
        if spread > 1e-5 && line.why_not() == Some(WhyNot::Crosses) {
            return refused(format!("{} crosses itself. Move its corners apart", section_name(i)));
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ the faces

/// Gives places nearer to each other than the game keeps apart one place, and each its number.
fn weld(rings: &mut [Ring]) -> Vec<Vec<u32>> {
    const CELL: f64 = 1e-3;
    let mut known: Vec<Vec3> = vec![];
    let mut cells: QuickMap<u64, Vec<u32>> = QuickMap::default();
    let key = |c: [i64; 3]| c.iter().fold(0u64, |h, x| h.rotate_left(21).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ *x as u64);
    let cell = |x: f64| (x / CELL).floor() as i64;
    let mut id = |p: &mut Vec3| {
        let (lo, hi) = (p.map(|x| cell(x - MIN_EDGE_FT)), p.map(|x| cell(x + MIN_EDGE_FT)));
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    if let Some(i) = cells.get(&key([x, y, z])).into_iter().flatten().find(|i| distance(&known[**i as usize], p) < MIN_EDGE_FT) {
                        *p = known[*i as usize];
                        return *i;
                    }
                }
            }
        }
        known.push(*p);
        cells.entry(key(p.map(cell))).or_default().push(known.len() as u32 - 1);
        known.len() as u32 - 1
    };
    rings.iter_mut().map(|r| r.places.iter_mut().map(&mut id).collect()).collect()
}

/// A form's rings with what its faces are made from.
struct Frame<'a> {
    rings: &'a [Ring],
    ids: &'a [Vec<u32>],
    n: usize,
    /// 1 where the rings' own way round is outward, else -1.
    out: f64,
}

impl Frame<'_> {
    fn at(&self, r: usize, k: usize) -> &Vec3 {
        &self.rings[r].places[k % self.n]
    }

    fn id(&self, r: usize, k: usize) -> u32 {
        self.ids[r][k % self.n]
    }

    /// The way from one place to another; None between two in one place.
    fn way(&self, (r, k): (usize, usize), (s, j): (usize, usize)) -> Option<Vec3> {
        let d = sub(self.at(s, j), self.at(r, k));
        if self.id(r, k) == self.id(s, j) { None } else { unit_div_over(&d, length(&d), 0.0) }
    }

    /// The smooth normal of side `i` between ring `s` and the next at its corner on ring `a`, place `k`: square to the ways round the ring and
    /// along the form, each the mean with the next one's where the two bend by less than SMOOTH_CREASE_DEG (build/shapes.rs `loft_normal`), and
    /// each looked for past places that stand in one. None where neither is known.
    fn normal(&self, s: usize, i: usize, a: usize, k: usize, crease: f64) -> Option<Vec3> {
        let mean = |own: Vec3, next: Option<Vec3>| match next {
            Some(next) if dot(&own, &next) > crease => unit(&add(&own, &next)),
            _ => own,
        };
        let far = if a == s { s + 1 } else { s };
        let round = match self.way((a, i), (a, i + 1)) {
            // A turn further round, so that there is a place before place 0.
            Some(own) => {
                let k = k + self.n;
                let next = if k == i + self.n { (1..self.n).find_map(|j| self.way((a, k - j), (a, k))) } else { (1..self.n).find_map(|j| self.way((a, k), (a, k + j))) };
                mean(own, next)
            }
            None => self.way((far, i), (far, i + 1))?,
        };
        let along = match self.way((s, k), (s + 1, k)) {
            Some(own) => {
                let next = if a == s { (0..s).rev().find_map(|r| self.way((r, k), (s, k))) } else { (s + 2..self.rings.len()).find_map(|r| self.way((s + 1, k), (r, k))) };
                mean(own, next)
            }
            None => {
                let other = if k == i { i + 1 } else { i };
                self.way((s, other), (s + 1, other))?
            }
        };
        let n = cross(&round, &along);
        unit_div_over(&n, length(&n), 1e-9).map(|n| scale(&n, self.out))
    }

    /// The numbers of a side's four places, without those in the place of the one before.
    fn side(&self, s: usize, i: usize) -> Vec<(usize, usize)> {
        let mut l = vec![(s, i), (s, i + 1), (s + 1, i + 1), (s + 1, i)];
        l.dedup_by_key(|(r, k)| self.id(*r, *k));
        while l.len() > 1 && self.id(l[0].0, l[0].1) == self.id(l[l.len() - 1].0, l[l.len() - 1].1) {
            l.pop();
        }
        l
    }

    /// Whether side `i` between ring `s` and the next is parted from its second corner to its fourth, and not from its first to its third. First the way that the
    /// core can store, then the one whose triangles look most as the light on their corners says, then the shorter diagonal, then the one from the
    /// corner that `place` has lower, or further out. None of these hangs on which way round the corners come.
    fn turned(&self, s: usize, i: usize, crease: f64, place: &dyn Fn(&Vec3) -> Vec2) -> bool {
        let l = self.side(s, i);
        let Ok(l) = <[(usize, usize); 4]>::try_from(l) else { return false };
        let p = l.map(|(r, k)| *self.at(r, k));
        let sound = [0, 1].map(|way| soundness(&p, way));
        if sound[0] != sound[1] {
            return sound[1] > sound[0];
        }
        let lit = l.map(|(r, k)| self.normal(s, i, r, k, crease));
        let agrees = |t: &[usize; 3]| {
            let own = cross(&sub(&p[t[1]], &p[t[0]]), &sub(&p[t[2]], &p[t[0]]));
            let Some(own) = unit_div_over(&own, length(&own), 1e-9) else { return -1.0 };
            t.iter().filter_map(|x| lit[*x]).map(|n| self.out * dot(&n, &own)).fold(1.0, f64::min)
        };
        let light = WAYS.map(|w| agrees(&w[0]).min(agrees(&w[1])));
        if (light[0] - light[1]).abs() > ALIKE {
            return light[1] > light[0];
        }
        let long = [distance(&p[0], &p[2]), distance(&p[1], &p[3])];
        if (long[0] - long[1]).abs() > ALIKE {
            return long[1] < long[0];
        }
        let (a, b) = (place(&p[0]), place(&p[1]));
        if (a[0] - b[0]).abs() > ALIKE { b[0] < a[0] } else { b[1] > a[1] + ALIKE }
    }

    /// `turned` for every side, but as `part` has it where one of the two ways lies on its faces and the other doesn't, or less.
    fn as_on(&self, part: &Mesh, turned: &mut [bool]) {
        let tris: Vec<Tri> = part.shape.pos.view().tris().map(|t| t.map(|p| *p)).collect();
        let grid = TriGrid::new(&tris);
        let on = |p: &Vec3| grid.near(&p.map(|x| x - ON_PART_FT), &p.map(|x| x + ON_PART_FT)).iter().any(|i| distance(p, &closest_on_tri(p, &tris[*i as usize])) <= ON_PART_FT);
        // The middle of each triangle and three places round it: a cut may have taken some.
        const SPOTS: [Vec3; 4] = [[1.0 / 3.0; 3], [2.0 / 3.0, 1.0 / 6.0, 1.0 / 6.0], [1.0 / 6.0, 2.0 / 3.0, 1.0 / 6.0], [1.0 / 6.0, 1.0 / 6.0, 2.0 / 3.0]];
        for (x, turned) in turned.iter_mut().enumerate() {
            let Ok(l) = <[(usize, usize); 4]>::try_from(self.side(x / self.n, x % self.n)) else { continue };
            let p = l.map(|(r, k)| *self.at(r, k));
            let n = unit(&cross(&sub(&p[1], &p[0]), &sub(&p[2], &p[0])));
            if dot(&sub(&p[3], &p[0]), &n).abs() < FLAT_FT || soundness(&p, 0) != soundness(&p, 1) {
                continue;
            }
            let lies = |way: usize| {
                let at = |t: &[usize; 3], w: &Vec3| -> Vec3 { std::array::from_fn(|k| (0..3).map(|j| w[j] * p[t[j]][k]).sum()) };
                WAYS[way].iter().flat_map(|t| SPOTS.iter().map(move |w| at(t, w))).filter(|q| on(q)).count()
            };
            let own = usize::from(*turned);
            if lies(1 - own) > lies(own) {
                *turned = !*turned;
            }
        }
    }

    /// The places of an end, each once.
    fn end(&self, r: usize) -> Vec<Vec3> {
        let mut l: Vec<usize> = (0..self.n).collect();
        l.dedup_by_key(|k| self.id(r, *k));
        while l.len() > 1 && self.id(r, l[0]) == self.id(r, l[l.len() - 1]) {
            l.pop();
        }
        l.into_iter().map(|k| *self.at(r, k)).collect()
    }
}

fn unit(a: &Vec3) -> Vec3 {
    unit_div_over(a, length(a), 0.0).unwrap_or(*a)
}

fn no_area(t: &Tri) -> bool {
    let n = cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]));
    tri_collapsed(t) || !(length(&n) > 1e-9)
}

/// The triangles of a side's places: two of four where the first way to part them gives none without an area, else the other way.
fn parted<T: Copy>(l: &[T], at: impl Fn(&T) -> Vec3) -> Vec<[T; 3]> {
    let good = |t: &[T; 3]| !no_area(&t.each_ref().map(&at));
    match l {
        [a, b, c] => [[*a, *b, *c]].into_iter().filter(good).collect(),
        [a, b, c, d] => {
            let ways = [[[*a, *b, *c], [*a, *c, *d]], [[*b, *c, *d], [*b, *d, *a]]];
            let best = ways.iter().find(|w| w.iter().all(good)).unwrap_or(&ways[0]);
            best.iter().copied().filter(good).collect()
        }
        _ => vec![],
    }
}

/// The two ways to part four corners into triangles: from the first to the third, and from the second to the fourth.
const WAYS: [[[usize; 3]; 2]; 2] = [[[0, 1, 2], [0, 2, 3]], [[1, 2, 3], [1, 3, 0]]];

/// How good a way to part four places is, as faces_from_corners judges it: 0 with a triangle without an area, 1 with one too thin to store or that looks
/// the wrong way, 2 where the two fold back on each other, else 3.
fn soundness(p: &[Vec3; 4], way: usize) -> u8 {
    let nn = newell(p);
    let tris = WAYS[way].map(|t| t.map(|x| p[x]));
    let [n, m] = tris.each_ref().map(|t| cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0])));
    let stands = |t: &Tri, n: &Vec3| {
        let longest = (0..3).map(|i| distance(&t[i], &t[(i + 1) % 3])).fold(0.0, f64::max);
        length(n) / longest > MIN_EDGE_FT && dot(n, &nn) > 0.0
    };
    if tris.iter().any(no_area) {
        0
    } else if !(length(&nn) > 0.0 && stands(&tris[0], &n) && stands(&tris[1], &m)) {
        1
    } else if dot(&n, &m) < 0.0 {
        2
    } else {
        3
    }
}

/// Whether the core can store four places as one face, told before it refuses.
fn holds_a_face(p: &[Vec3; 4]) -> bool {
    (0..2).any(|way| soundness(p, way) >= 2)
}

/// A UV value as the file holds it; one within 1e-9 of a whole number snaps to it, as in loft.rs.
fn stored_uv(x: f64) -> f64 {
    let r = js_round(x);
    if (x - r).abs() < 1e-9 { r + 0.0 } else { fround(x) }
}

/// A form made, with what form_ways.rs reads of it.
pub(super) struct Built {
    pub mesh: FormMesh,
    pub layout: Layout,
    out: f64,
    /// For each side of each stretch, ring by ring, whether it is parted from its second corner to its fourth (`Frame::turned`).
    turned: Vec<bool>,
}

/// The rings of a form with every place in the place of the game's, their numbers, and which way round is out.
fn framed(f: &FormDrawing, layout: &Layout) -> Result<(Vec<Ring>, Vec<Vec<u32>>, f64), SohError> {
    check_sections(f, layout)?;
    let mut rings = form_rings(f, layout);
    let ids = weld(&mut rings);
    let frame = Frame { rings: &rings, ids: &ids, n: layout.n, out: 1.0 };
    // Six times the volume, both ends closed.
    let from = rings[0].places[0];
    let vol = |a: &Vec3, b: &Vec3, c: &Vec3| dot(&sub(a, &from), &cross(&sub(b, &from), &sub(c, &from)));
    let fan = |l: &[Vec3]| (1..l.len().max(2) - 1).map(|k| vol(&l[0], &l[k], &l[k + 1])).sum::<f64>();
    let sides: f64 = (0..rings.len() - 1).flat_map(|s| (0..layout.n).map(move |i| (s, i))).map(|(s, i)| fan(&[(s, i), (s, i + 1), (s + 1, i + 1), (s + 1, i)].map(|(r, k)| *frame.at(r, k)))).sum();
    let volume = sides + fan(&rings[rings.len() - 1].places) - fan(&rings[0].places);
    if !(volume.abs() > 1e-6) {
        return refused("it holds no volume. Move its sections apart, or give them some width and height");
    }
    let out = volume.signum();
    Ok((rings, ids, out))
}

/// The faces of a form.
pub(super) fn build(f: &FormDrawing) -> Result<Built, SohError> {
    parted_as(f, None)
}

/// The same with its bent sides parted as `part` has them, which was made from these sections: a loft's faces, and those of a form in a ship saved before
/// 2026-12-24, are parted by which corner comes first. What was cut into them, or stands on them, is where those triangles are.
pub(super) fn build_like(f: &FormDrawing, part: &Mesh) -> Result<Built, SohError> {
    parted_as(f, Some(part))
}

fn parted_as(f: &FormDrawing, part: Option<&Mesh>) -> Result<Built, SohError> {
    let layout = Layout::of(f);
    let (rings, ids, out) = framed(f, &layout)?;
    let n = layout.n;
    let frame = Frame { rings: &rings, ids: &ids, n, out };
    let crease = cos(SMOOTH_CREASE_DEG * std::f64::consts::PI / 180.0);

    // How far up each place is and how far from the form's middle, in the form's own frame.
    let (axes, back) = (section_axes(f.axis), PointMap::new(&invert_affine(&f.frame)?));
    let across = |p: &Vec3| back.at(p)[axes[0]];
    let (lo, hi) = rings.iter().flat_map(|r| &r.places).map(across).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| (lo.min(x), hi.max(x)));
    let place = |p: &Vec3| -> Vec2 { [back.at(p)[axes[1]], (across(p) - (lo + hi) / 2.0).abs()] };
    let mut turned: Vec<bool> = (0..(rings.len() - 1) * n).map(|x| frame.turned(x / n, x % n, crease, &place)).collect();
    if let Some(part) = part {
        frame.as_on(part, &mut turned);
    }

    // The texture runs round by the length from place 0, with whole tiles, and along by the way from section to section (loft.rs).
    let girths: Vec<Vec<f64>> = rings.iter().map(|r| (0..n).scan(0.0, |sum, k| Some(std::mem::replace(sum, *sum + distance(&r.places[k], &r.places[(k + 1) % n])))).collect()).collect();
    let girth: Vec<f64> = (0..rings.len()).map(|r| girths[r][n - 1] + distance(&rings[r].places[n - 1], &rings[r].places[0])).collect();
    // A ring that closed up to a point has the shares of the nearest one that didn't.
    let whole: Vec<usize> = (0..rings.len()).map(|r| (0..rings.len()).filter(|q| girth[*q] > MIN_EDGE_FT).min_by_key(|q| q.abs_diff(r)).unwrap_or(r)).collect();
    let share = |r: usize, k: usize| if k == n { 1.0 } else { girths[whole[r]][k] / girth[whole[r]] };
    let tiles = tiles_round(girth.iter().sum::<f64>() / rings.len() as f64);
    let centers: Vec<Vec3> = rings.iter().map(|r| middle_of(&r.places)).collect();
    let mut along = vec![0.0];
    for s in 1..rings.len() {
        let mean = (0..n).map(|k| distance(frame.at(s - 1, k), frame.at(s, k))).sum::<f64>() / n as f64;
        let far = distance(&centers[s - 1], &centers[s]);
        // Over a step the middles stay where they are, and the texture still runs on.
        along.push(along[s - 1] + if far * 2.0 < mean { mean } else { far });
    }

    let (mut polys, mut of): (Vec<Poly>, Vec<FaceOf>) = (vec![], vec![]);
    for s in 0..rings.len() - 1 {
        for i in 0..n {
            let mut l = frame.side(s, i);
            if turned[s * n + i] {
                l.rotate_left(1);
            }
            let at = |x: &(usize, usize)| *frame.at(x.0, x.1);
            let whole = <[(usize, usize); 4]>::try_from(l.clone()).is_ok_and(|l| holds_a_face(&l.each_ref().map(at)));
            let pieces: Vec<Vec<(usize, usize)>> = if whole { vec![l] } else { parted(&l, at).into_iter().map(|t| t.to_vec()).collect() };
            for l in pieces {
                let pos: Vec<Vec3> = l.iter().map(at).collect();
                let own = scale(&unit(&newell(&pos)), out);
                let mut corners: Vec<Corner> = l
                    .iter()
                    .zip(&pos)
                    .map(|((r, k), pos)| {
                        let normal = frame.normal(s, i, *r, *k, crease).unwrap_or(own);
                        Corner { pos: *pos, uv: [stored_uv(share(*r, *k) * tiles), stored_uv(along[*r] / TILE_FT)], normal: normal.map(|x| x + 0.0), extra: vec![0] }
                    })
                    .collect();
                if out < 0.0 {
                    // The first stays the first, as a face is parted from there.
                    corners[1..].reverse();
                }
                polys.push(Poly { corners, attr: vec![0] });
                of.push(FaceOf::Side { ring: s as u32, side: i as u32 });
            }
        }
    }
    let has = |end: FormEnds| f.ends == FormEnds::Both || f.ends == end;
    for (end, r, is) in [(FormEnds::Start, 0, FaceOf::Start), (FormEnds::End, rings.len() - 1, FaceOf::End)] {
        let mut l = frame.end(r);
        // One that closed up to an edge or a point needs no face.
        if !has(end) || l.len() < 3 || !(length(&newell(&l)) > 1e-5) {
            continue;
        }
        if (is == FaceOf::Start) == (out > 0.0) {
            l.reverse();
        }
        let normal = unit(&newell(&l)).map(|x| x + 0.0);
        let uvs = laid_polygon(&l, &normal);
        polys.push(Poly { corners: l.iter().zip(uvs).map(|(p, uv)| Corner { pos: *p, uv, normal, extra: vec![0] }).collect(), attr: vec![0] });
        of.push(is);
    }
    let (made, poly) = faces_of_polys(&polys, "can't make this form")?;
    let of: Vec<FaceOf> = poly.iter().map(|p| of[*p as usize]).collect();

    // Smooth normals that look away from the triangle they are on are its own, as in loft.rs: a bent side is two triangles.
    let least = fallback_min_dot();
    let (pos, nrm) = (made.shape.pos.view(), made.nrm.view());
    let relit = (0..made.faces()).flat_map(|f| made.tris(f)).flat_map(|t| {
        let own = tri_normal(&pos.tri(t).map(|p| *p)).map(|x| x + 0.0);
        (t * 3..t * 3 + 3).filter(move |c| !(dot(nrm.at(*c), &own) >= least)).map(move |c| (c, own))
    });
    let mut columns = Columns::of(&made);
    columns.nrm = made.nrm.set(relit.collect::<Vec<_>>());
    let faces = clean_faces(&columns.finish(Some(&made))).faces;
    if faces.faces() as usize != of.len() {
        return refused("one of its sides is too narrow for the game to keep. Move its corners apart");
    }
    let sides = layout.spots.iter().map(|(stop, _)| layout.stops[*stop].key.clone()).collect();
    Ok(Built { mesh: FormMesh { faces, of, rings, sides }, layout, out, turned })
}

/// The middle of the area inside a ring; of one that has none, of its places.
fn middle_of(l: &[Vec3]) -> Vec3 {
    let n = newell(l);
    let whole = length(&n);
    let mean = scale(&l.iter().fold([0.0; 3], |s, p| add(&s, p)), 1.0 / l.len() as f64);
    let Some(n) = unit_div_over(&n, whole, 1e-6) else { return mean };
    let part = |k: usize| {
        let t = [&l[0], &l[k], &l[k + 1]];
        let a = dot(&cross(&sub(t[1], t[0]), &sub(t[2], t[0])), &n);
        scale(&add(&add(t[0], t[1]), t[2]), a / 3.0)
    };
    scale(&(1..l.len() - 1).fold([0.0; 3], |s, k| add(&s, &part(k))), 1.0 / whole)
}

/// Refuses a form whose faces go through each other. Faces that touch may: a step where half of the outline stays put has some on both of its sides that do.
fn check_clear(m: &FormMesh) -> Result<(), SohError> {
    let tris: Vec<Tri> = m.faces.shape.pos.view().tris().map(|t| t.map(|p| *p)).collect();
    let face_of: Vec<u32> = (0..m.faces.faces()).flat_map(|f| m.faces.tris(f).map(move |_| f)).collect();
    let grid = TriGrid::new(&tris);
    let mut pairs = 0;
    for (i, t) in tris.iter().enumerate() {
        let Some(b) = box_of(t.iter()) else { continue };
        for j in grid.near(&b.min, &b.max).into_iter().map(|j| j as usize).filter(|j| *j > i) {
            pairs += 1;
            if pairs > MAX_SWEEP_PAIRS {
                return refused("it is too fine to tell whether it runs through itself. Use fewer sections or fewer corners");
            }
            if goes_through(t, &tris[j]) || goes_through(&tris[j], t) {
                let near = [i, j].iter().find_map(|i| if let FaceOf::Side { ring, .. } = m.of[face_of[*i] as usize] { Some(m.rings[ring as usize].section as usize) } else { None });
                let near = near.map_or_else(|| "its ends".to_owned(), section_name);
                return refused(format!("it runs through itself near {near}. Move the corners there, or the sections beside it"));
            }
        }
    }
    Ok(())
}

/// Whether an edge of `a` goes through the inside of `b`.
fn goes_through(a: &Tri, b: &Tri) -> bool {
    let n = cross(&sub(&b[1], &b[0]), &sub(&b[2], &b[0]));
    let Some(n) = unit_div_over(&n, length(&n), 1e-9) else { return false };
    let far = a.each_ref().map(|p| dot(&sub(p, &b[0]), &n));
    (0..3).any(|k| {
        let (d, e) = (far[k], far[(k + 1) % 3]);
        if !(d > THROUGH_FT && e < -THROUGH_FT || d < -THROUGH_FT && e > THROUGH_FT) {
            return false;
        }
        let p = lerp(&a[k], &a[(k + 1) % 3], d / (d - e));
        (0..3).all(|j| {
            let edge = sub(&b[(j + 1) % 3], &b[j]);
            dot(&cross(&n, &edge), &sub(&p, &b[j])) > THROUGH_FT * length(&edge)
        })
    })
}

/// The faces of a form, plain and with textures laid as a new loft has them. Refused, with the section or the place named, for one that nothing can be made
/// of: sections with other corners than the form's, a section whose line crosses itself, a form that runs through itself.
pub fn form_mesh(f: &FormDrawing) -> Result<FormMesh, SohError> {
    Ok(clear_build(f)?.mesh)
}

/// `build`, refused where the form runs through itself.
pub(super) fn clear_build(f: &FormDrawing) -> Result<Built, SohError> {
    let made = build(f)?;
    check_clear(&made.mesh)?;
    Ok(made)
}

// ------------------------------------------------------------------ places on the skin

/// A triangle of the skin, with how far along the stretch between its rings and how far on to the next place each of its corners is; on an end, how far up
/// and across the end's box.
struct SkinTri {
    p: Tri,
    on: FaceOf,
    at: [Vec2; 3],
}

/// The place on a form's skin nearest to a point.
#[derive(Clone, Copy, Debug)]
pub(super) struct Near {
    pub on: FaceOf,
    pub t: f64,
    pub r: f64,
    pub far: f64,
}

/// An end's box, across and up in the form's own frame, and how far along the form its plane is there.
struct EndBox {
    lo: Vec2,
    hi: Vec2,
    middle: Vec3,
    normal: Vec3,
}

/// A form's skin, to find many places on.
pub(super) struct Skin {
    pub(super) rings: Vec<Ring>,
    pub(super) layout: Layout,
    axes: [usize; 3],
    frame: Mat4,
    ends: [EndBox; 2],
    tris: Vec<SkinTri>,
    grid: TriGrid,
    out: f64,
    /// As `Built` has it.
    turned: Vec<bool>,
}

impl Skin {
    #[cfg(test)]
    pub fn of(f: &FormDrawing) -> Result<Skin, SohError> {
        Skin::on_built(f, &build(f)?)
    }

    pub(super) fn on_built(f: &FormDrawing, b: &Built) -> Result<Skin, SohError> {
        let (layout, rings) = (b.layout.clone(), b.mesh.rings.clone());
        let (axes, back, n) = (section_axes(f.axis), PointMap::new(&invert_affine(&f.frame)?), layout.n);
        let seen = |p: &Vec3| -> Vec3 {
            let q = back.at(p);
            axes.map(|k| q[k])
        };
        let end = |r: &Ring| {
            let l: Vec<Vec3> = r.places.iter().map(seen).collect();
            let fold = |k: usize, from: f64, f: fn(f64, f64) -> f64| l.iter().fold(from, |m, p| f(m, p[k]));
            EndBox { lo: [0, 1].map(|k| fold(k, f64::INFINITY, f64::min)), hi: [0, 1].map(|k| fold(k, f64::NEG_INFINITY, f64::max)), middle: middle_of(&l), normal: newell(&l) }
        };
        let ends = [end(&rings[0]), end(&rings[rings.len() - 1])];
        let mut tris = vec![];
        for s in 0..rings.len() - 1 {
            for i in 0..n {
                let on = FaceOf::Side { ring: s as u32, side: i as u32 };
                let l = [(s, i, [0.0, 0.0]), (s, i + 1, [0.0, 1.0]), (s + 1, i + 1, [1.0, 1.0]), (s + 1, i, [1.0, 0.0])].map(|(r, k, at)| (rings[r].places[k % n], at));
                for t in WAYS[usize::from(b.turned[s * n + i])].map(|t| t.map(|x| l[x])) {
                    let p = t.map(|x| x.0);
                    if !no_area(&p) {
                        tris.push(SkinTri { p, on, at: t.map(|x| x.1) });
                    }
                }
            }
        }
        let faces = &b.mesh.faces;
        for (f, on) in b.mesh.of.iter().enumerate().filter(|(_, on)| !matches!(on, FaceOf::Side { .. })) {
            let e = &ends[usize::from(*on == FaceOf::End)];
            for t in faces.tris(f as u32) {
                let p = faces.shape.pos.view().tri(t).map(|p| *p);
                tris.push(SkinTri { p, on: *on, at: p.map(|p| e.share(&seen(&p))) });
            }
        }
        let grid = TriGrid::new(&tris.iter().map(|t| t.p).collect::<Vec<_>>());
        Ok(Skin { rings, layout, axes, frame: f.frame, ends, tris, grid, out: b.out, turned: b.turned.clone() })
    }

    /// The nearest place on the skin, None when that is further off than `reach_ft`.
    pub(super) fn nearest(&self, p: &Vec3, reach_ft: f64) -> Option<Near> {
        let mut best: Option<(f64, usize, Vec3)> = None;
        // In a small box first: most of what is asked for lies on the skin.
        for reach in [reach_ft.min(0.1), reach_ft] {
            for i in self.grid.near(&p.map(|x| x - reach), &p.map(|x| x + reach)) {
                let at = closest_on_tri(p, &self.tris[i as usize].p);
                let far = distance(p, &at);
                if far <= reach && best.as_ref().is_none_or(|b| far < b.0 - 1e-9) {
                    best = Some((far, i as usize, at));
                }
            }
            if best.is_some() {
                break;
            }
        }
        let (far, i, at) = best?;
        let t = &self.tris[i];
        let w = weights(&t.p, &at);
        let mix = |k: usize| (0..3).map(|j| w[j] * t.at[j][k]).sum::<f64>().clamp(0.0, 1.0);
        Some(Near { on: t.on, t: mix(0), r: mix(1), far })
    }

    /// The lengths from the middle of side `side`'s stop to each place on to the next stop, `t` of the way from ring `s` to the next.
    fn lengths(&self, s: usize, t: f64, side: usize) -> Vec<f64> {
        let from = self.layout.stops[side].mid;
        let at = |k: usize| self.between(s, t, from + k);
        let mut out = vec![0.0];
        for k in 0..self.layout.steps(side) {
            out.push(out[k] + distance(&at(k), &at(k + 1)));
        }
        out
    }

    /// Place `k` of a ring, `t` of the way from ring `s` to the next.
    pub(super) fn between(&self, s: usize, t: f64, k: usize) -> Vec3 {
        let k = k % self.layout.n;
        if t == 0.0 { self.rings[s].places[k] } else { lerp(&self.rings[s].places[k], &self.rings[(s + 1).min(self.rings.len() - 1)].places[k], t) }
    }

    /// Which side a place between place `j` of a ring and the next is on, and how far from its stop to the next, both in the ring's order.
    pub(super) fn across(&self, s: usize, t: f64, j: usize, r: f64) -> (usize, f64) {
        let n = self.layout.n;
        // The last stop whose middle is at or before it.
        let side = self.layout.stops.iter().rposition(|x| x.mid <= j).unwrap_or(self.layout.stops.len() - 1);
        let k = (j + n - self.layout.stops[side].mid) % n;
        let l = self.lengths(s, t, side);
        let all = l[l.len() - 1];
        (side, if all > 0.0 { ((l[k] + (l[k + 1] - l[k]) * r) / all).clamp(0.0, 1.0) } else { 0.0 })
    }

    /// The other way: the place of a ring that lies before it, and how far on to the next.
    pub(super) fn along_side(&self, s: usize, t: f64, side: usize, across: f64) -> (usize, f64) {
        let l = self.lengths(s, t, side);
        let want = across * l[l.len() - 1];
        let k = (1..l.len() - 1).find(|k| l[*k] >= want).unwrap_or(l.len() - 1) - 1;
        let long = l[k + 1] - l[k];
        ((self.layout.stops[side].mid + k) % self.layout.n, if long > 0.0 { ((want - l[k]) / long).clamp(0.0, 1.0) } else { 0.0 })
    }

    /// A place on side `j` of the stretch after ring `s`: x along the form, z out of the skin. None where the side has no area there.
    pub(super) fn frame_on(&self, s: usize, t: f64, j: usize, r: f64) -> Option<Mat4> {
        let n = self.layout.n;
        let [a, b, c, d] = [(s, j), (s, j + 1), (s + 1, j + 1), (s + 1, j)].map(|(q, k)| self.rings[q].places[k % n]);
        // The triangle it is on and the other one, and the place from a corner of the first along two of its edges.
        let from = |o: &Vec3, p: &Vec3, x: f64, q: &Vec3, y: f64| add(o, &add(&scale(&sub(p, o), x), &scale(&sub(q, o), y)));
        let (tris, at) = match self.turned[s * n + j] {
            false if r >= t => ([[a, b, c], [a, c, d]], from(&b, &a, 1.0 - r, &c, t)),
            false => ([[a, c, d], [a, b, c]], from(&d, &a, 1.0 - t, &c, r)),
            true if r + t <= 1.0 => ([[a, b, d], [b, c, d]], from(&a, &b, r, &d, t)),
            true => ([[b, c, d], [a, b, d]], from(&c, &d, 1.0 - r, &b, 1.0 - t)),
        };
        let tri = tris.into_iter().find(|x| !no_area(x))?;
        let z = unit(&scale(&cross(&sub(&tri[1], &tri[0]), &sub(&tri[2], &tri[0])), self.out));
        let ways = [lerp(&sub(&d, &a), &sub(&c, &b), r), cross(&lerp(&sub(&b, &a), &sub(&c, &d), t), &z)];
        framed_at(&at, &ways, &z)
    }

    /// The same on an end, by the shares of its box: x up the section.
    pub(super) fn frame_on_end(&self, end: usize, up: f64, across: f64) -> Option<Mat4> {
        let e = &self.ends[end];
        let (u, v) = (e.lo[0] + (e.hi[0] - e.lo[0]) * across, e.lo[1] + (e.hi[1] - e.lo[1]) * up);
        let n = &e.normal;
        let w = if n[2].abs() > 1e-9 { e.middle[2] - (n[0] * (u - e.middle[0]) + n[1] * (v - e.middle[1])) / n[2] } else { e.middle[2] };
        let put = |p: [f64; 3]| {
            let mut q = [0.0; 3];
            self.axes.iter().zip(p).for_each(|(k, x)| q[*k] = x);
            q
        };
        let ring = &self.rings[if end == 0 { 0 } else { self.rings.len() - 1 }];
        let way = if end == 0 { -self.out } else { self.out };
        let z = newell(&ring.places);
        let z = unit_div_over(&z, length(&z), 1e-9)?;
        let map = PointMap::new(&self.frame);
        framed_at(&map.at(&put([u, v, w])), &[apply_vector(&self.frame, &put([0.0, 1.0, 0.0])), apply_vector(&self.frame, &put([1.0, 0.0, 0.0]))], &scale(&z, way))
    }

    /// Where along the form a place after ring `s` is, in sections: 2.5 is halfway from the third to the fourth.
    pub(super) fn station(&self, s: usize, t: f64) -> f64 {
        let on = |r: usize| self.rings.get(r).map_or(0.0, |r| f64::from(r.section) + r.on);
        if s + 1 >= self.rings.len() { on(self.rings.len() - 1) } else { on(s) + (on(s + 1) - on(s)) * t }
    }

    /// The other way: the ring before it, and how far on to the next. The last section's is the end of the last stretch.
    pub(super) fn ring_at(&self, station: f64) -> (usize, f64) {
        let last = self.rings.len() - 2;
        let s = (0..=last).rev().find(|s| self.station(*s, 0.0) <= station + 1e-12).unwrap_or(0);
        let (a, b) = (self.station(s, 0.0), self.station(s, 1.0));
        (s, ((station - a) / (b - a)).clamp(0.0, 1.0))
    }
}

impl EndBox {
    /// How far up and how far across the box a place in the form's own frame is.
    fn share(&self, p: &Vec3) -> Vec2 {
        [1, 0].map(|k| if self.hi[k] > self.lo[k] { (p[k] - self.lo[k]) / (self.hi[k] - self.lo[k]) } else { 0.0 })
    }
}

/// How much of each corner of a triangle a place in its plane has; of one beside it too. All of the first where it has no area.
pub(super) fn weights(t: &Tri, p: &Vec3) -> Vec3 {
    let (e, g, d) = (sub(&t[1], &t[0]), sub(&t[2], &t[0]), sub(p, &t[0]));
    let (ee, eg, gg, de, dg) = (dot(&e, &e), dot(&e, &g), dot(&g, &g), dot(&d, &e), dot(&d, &g));
    let det = ee * gg - eg * eg;
    if !(det > 1e-12 * ee * gg) {
        return [1.0, 0.0, 0.0];
    }
    let (b, c) = ((gg * de - eg * dg) / det, (ee * dg - eg * de) / det);
    [1.0 - b - c, b, c]
}

/// The frame at `at` with z along `z` and x along the first of `ways` that isn't.
fn framed_at(at: &Vec3, ways: &[Vec3], z: &Vec3) -> Option<Mat4> {
    let x = ways.iter().find_map(|w| {
        let flat = sub(w, &scale(z, dot(w, z)));
        unit_div_over(&flat, length(&flat), 1e-9)
    })?;
    let y = cross(z, &x);
    Some([x[0], y[0], z[0], at[0], x[1], y[1], z[1], at[1], x[2], y[2], z[2], at[2], 0.0, 0.0, 0.0, 1.0])
}
