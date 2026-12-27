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
//! - **A round corner between two sections** is five points with a curve each. Where the round changes quickly they overtake one another and the skin folds.
//!   A form that can't be made so has the places and the radii of its corners on the curve, and the rounds drawn from them (`Rounds`, `clear_build`).
//! - The solid is closed and outward (`check_closed_solid`) when both ends are, or Cut and Plates refuse it.
//!
//! `Skin` finds places on a form again after it changed, for form_ways.rs.
//!
//! Prior art: the slopes of the curve are limited as in Fritsch and Carlson's monotone cubic interpolation (SIAM J. Numer. Anal. 17, 1980): a slope of
//! at most three times that of either stretch beside it keeps the curve between their ends.

use super::frames::{point_text, MAX_SWEEP_PAIRS};
use super::kernel::{closest_on_tri, faces_of_polys, lerp_corner, planar_uv, Corner, Poly, Tri, TriGrid};
use super::rim::{hole_inside_outer, holes_disjoint, inset_polygon, is_simple_polygon, signed_area2, triangulate_with_holes};
use crate::build::clean::clean_faces;
use crate::build::fresh_look::{laid_polygon, tiles_round, TILE_FT};
use crate::build::shapes::{MAX_LOFT_POINTS, MAX_PROFILE_POINTS, MIN_EDGE_FT};
use crate::companion::drawings::{section_axes, FormDrawing, FormEnds, FormHole, FormSection, HoleMode, IMAGE};
use crate::companion::outline::{Outline, OutlineCorner, WhyNot, ROUND_POINTS};
use crate::companion::Text;
use crate::format::errors::SohError;
use crate::format::units::FEET_PER_METER;
use crate::geometry::normals::{fallback_min_dot, SMOOTH_CREASE_DEG};
use crate::geometry::rasterise::{tri_collapsed, tri_normal};
use crate::js::jsmath::cos;
use crate::js::jsnum::{fround, js_round, to_locale_en_us};
use crate::mesh::{Columns, Mesh};
use crate::model::index::QuickMap;
use crate::model::mat4::{apply_vector, invert_affine, Mat4, PointMap};
use crate::vec3::{add, area_twice, box_of, cross, distance, distance2_to_segment, dot, length, lerp, newell, scale, sub, unit_div_over, Vec2, Vec3};
use std::collections::HashSet;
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
    /// Inner wall of hole `hole` (`side_copy`: 0 or 1 for a twin-bore mirror pair).
    HoleSide { hole: u32, side_copy: u8, ring: u32, side: u32 },
    Start,
    End,
    /// Recessed back-wall cap of hole `hole` when one end of the form is closed.
    HoleBack { hole: u32, side_copy: u8 },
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
/// Minimum clearance in feet between a hole and the outer wall, or between two holes.
const HOLE_CLEARANCE_FT: f64 = 0.01;
/// Minimum back-wall thickness in feet for recessed pockets (`Ends: Start` / `Ends: End`).
const MIN_BACK_WALL_FT: f64 = 0.25;
/// Maximum share of the end section span consumed by a recessed pocket's back wall.
const MAX_BACK_WALL_SHARE: f64 = 0.4;
/// Distance from u = 0 considered anchored on the centerline plane.
const ON_MIDDLE_FT: f64 = 1e-6;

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
        Layout::of_parts(&f.corners, &f.sections, f.half)
    }

    pub fn of_parts(corners: &[Text], sections: &[FormSection], half: bool) -> Layout {
        let count = corners.len();
        let round: Vec<bool> = (0..count).map(|i| sections.iter().any(|s| s.radii[i] > 0.0)).collect();
        let order: Vec<(usize, bool)> = (0..count).map(|i| (i, false)).chain((0..if half { count } else { 0 }).rev().map(|i| (i, true))).collect();
        let (mut stops, mut spots) = (vec![], vec![]);
        for (i, (corner, image)) in order.iter().enumerate() {
            let points = if round[*corner] { ROUND_POINTS } else { 1 };
            let id = &corners[*corner];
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
    section_places_of(f.axis, &f.corners, f.half, s, round)
}

fn section_places_of(axis: crate::companion::Axis, corners_ids: &[Text], half: bool, s: &FormSection, round: &[bool]) -> [Vec<Vec3>; 2] {
    let (axes, n) = (section_axes(axis), s.places.len());
    let seen: Vec<Vec3> = s.places.iter().map(|p| axes.map(|k| p[k])).map(|[u, v, w]| [if half { u.max(0.0) } else { u }, v, w]).collect();
    let corners = corners_ids.iter().zip(&seen).zip(&s.radii).map(|((id, p), r)| OutlineCorner { id: id.clone(), at: [p[0], p[1]], radius: *r }).collect();
    let line = Outline { corners, closed: true, half, extra: None };
    let is_round = |id: &Text| corners_ids.iter().position(|c| c == id).is_some_and(|i| round[i]);
    let mut of: Vec<Vec<Vec3>> = vec![vec![]; n];
    let image = |p: &Vec3| -> Vec3 { [0.0 - p[0], p[1], p[2]] };
    for (at, i) in line.points(&is_round) {
        let p = &seen[i];
        // Past a half's end is the image of the corner itself, or of its other neighbor when it stands on the middle.
        let on_middle = p[0] <= STEP_FT;
        let past = |inward: usize| if on_middle { image(&seen[inward]) } else { image(p) };
        let before = if i > 0 { seen[i - 1] } else if half { past(1) } else { seen[n - 1] };
        let after = if i + 1 < n { seen[i + 1] } else if half { past(n - 2) } else { seen[0] };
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

/// What of a round corner is on the curve between two sections.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Rounds {
    /// Each of its five points.
    ByPoint,
    /// The corner's place and its radius: the round is drawn from them.
    ByCorner,
}

/// A line of a form through all of its sections: its outline, or that of a hole.
struct Line<'a> {
    axis: crate::companion::Axis,
    corners: &'a [Text],
    sections: &'a [FormSection],
    half: bool,
    /// Which corners are round in some section.
    round: &'a [bool],
    /// Where each section is along the form.
    at: &'a [f64],
    smooth: bool,
    rounds: Rounds,
    /// Each section's places, and after them those its corners would have if they were sharp.
    drawn: Vec<Vec<Vec3>>,
}

impl<'a> Line<'a> {
    fn outline(f: &'a FormDrawing, layout: &'a Layout, at: &'a [f64], rounds: Rounds) -> Line<'a> {
        Line::of(f, (&f.corners, &f.sections, f.half), layout, at, rounds)
    }

    fn of(f: &FormDrawing, (corners, sections, half): (&'a [Text], &'a [FormSection], bool), layout: &'a Layout, at: &'a [f64], rounds: Rounds) -> Line<'a> {
        let drawn = sections.iter().map(|s| section_places_of(f.axis, corners, half, s, &layout.round).concat()).collect();
        Line { axis: f.axis, corners, sections, half, round: &layout.round, at, smooth: f.smooth, rounds, drawn }
    }

    /// The ring `t` of the way from section `s` to the next, a half's images included: its places, and where they would be if its corners were sharp. Each across,
    /// up and along the form. All that is made between two sections, the outline and the holes, comes from here.
    fn ring(&self, (s, t): (usize, f64)) -> (Vec<Vec3>, Vec<Vec3>) {
        let raw: Vec<Vec3> = if t == 0.0 || s + 1 >= self.sections.len() {
            self.drawn[s].clone()
        } else if !is_curved(self.at, self.smooth, s) {
            self.drawn[s].iter().zip(&self.drawn[s + 1]).map(|(a, b)| lerp(a, b, t)).collect()
        } else {
            match self.rounds {
                Rounds::ByPoint => {
                    let on = |j: usize, k: usize| between(self.at, &|i| self.drawn[i][j][k], s, t, true);
                    let along = |j: usize| self.drawn[s][j][2] + (self.drawn[s + 1][j][2] - self.drawn[s][j][2]) * t;
                    (0..self.drawn[s].len()).map(|j| [on(j, 0), on(j, 1), along(j)]).collect()
                }
                Rounds::ByCorner => section_places_of(self.axis, self.corners, self.half, &self.section_between(s, t), self.round).concat(),
            }
        };
        let expand = |l: &[Vec3]| -> Vec<Vec3> {
            let images = l.iter().rev().filter(|_| self.half).map(|p| [0.0 - p[0], p[1], p[2]]);
            l.iter().copied().chain(images).collect()
        };
        let (places, sharp) = raw.split_at(raw.len() / 2);
        (expand(places), expand(sharp))
    }

    /// A section on the curve: the place of each corner and its radius.
    fn section_between(&self, s: usize, t: f64) -> FormSection {
        let [across, up, along] = section_axes(self.axis);
        let on = |value: &dyn Fn(&FormSection) -> f64| between(self.at, &|i| value(&self.sections[i]), s, t, true);
        let (a, b) = (&self.sections[s], &self.sections[s + 1]);
        let place = |j: usize| {
            let mut p = [0.0; 3];
            (p[across], p[up]) = (on(&|x| x.places[j][across]), on(&|x| x.places[j][up]));
            p[along] = a.places[j][along] + (b.places[j][along] - a.places[j][along]) * t;
            p
        };
        FormSection {
            id: a.id.clone(),
            at: a.at + (b.at - a.at) * t,
            places: (0..a.places.len()).map(place).collect(),
            radii: (0..a.radii.len()).map(|j| on(&|x| x.radii[j])).collect(),
            extra: None,
        }
    }
}

/// Whether the stretch after section `s` has rings of the curve.
fn is_curved(at: &[f64], smooth: bool, s: usize) -> bool {
    smooth && at.len() >= 3 && s + 1 < at.len() && !((at[s + 1] - at[s]).abs() < CURVED_FT)
}

/// The ring stations `[(section, t)]` emitted for a form with `at` section stations.
fn form_stations(at: &[f64], smooth: bool) -> Vec<(usize, f64)> {
    let mut out = vec![];
    for s in 0..at.len() {
        out.push((s, 0.0));
        out.extend(BETWEEN.iter().filter(|_| is_curved(at, smooth, s)).map(|t| (s, *t)));
    }
    out
}

/// Maps local `(across, up, along)` coordinates into ship coordinates via `frame` and `axes`.
fn to_ship_ring(section: usize, on: f64, places: &[Vec3], sharp: &[Vec3], axes: [usize; 3], map: &PointMap) -> Ring {
    let ship = |p: &Vec3| {
        let mut q = [0.0; 3];
        axes.iter().zip(p).for_each(|(k, x)| q[*k] = *x);
        map.at(&q)
    };
    Ring {
        section: section as u32,
        on,
        places: places.iter().map(ship).collect(),
        sharp: sharp.iter().map(ship).collect(),
    }
}

/// The rings of a form's sections alone, in the ship, roundings included: without those of the curve between them.
pub(super) fn section_rings(f: &FormDrawing, layout: &Layout) -> Vec<Ring> {
    let (axes, map) = (section_axes(f.axis), PointMap::new(&f.frame));
    let at: Vec<f64> = f.sections.iter().map(|s| s.at).collect();
    let line = Line::outline(f, layout, &at, Rounds::ByPoint);
    (0..f.sections.len())
        .map(|s| {
            let (places, sharp) = line.ring((s, 0.0));
            to_ship_ring(s, 0.0, &places, &sharp, axes, &map)
        })
        .collect()
}

/// The places in the ship of a form's sections, roundings included.
pub fn drawn_places(f: &FormDrawing) -> Vec<Vec3> {
    section_rings(f, &Layout::of(f)).into_iter().flat_map(|r| r.places).collect()
}

/// Why a form has more points than one can have, with what of it would fit; None for one that hasn't.
fn too_many_points(f: &FormDrawing, layout: &Layout) -> Option<String> {
    let (most, most_each) = (MAX_LOFT_POINTS as usize, MAX_PROFILE_POINTS as usize);
    // A smooth form's rings between its sections count, those of its last one and of its short stretches too.
    let (count, n, rings) = (f.sections.len(), layout.n, if f.smooth { 1 + BETWEEN.len() } else { 1 });
    let all = count * rings * n;
    if n <= most_each && all <= most {
        return None;
    }
    let number = |x: usize| to_locale_en_us(x as f64, 0, 0);
    let why = if n > most_each {
        format!("its {count} sections have {n} points each, and a section can have {most_each}")
    } else {
        let with = if f.smooth { " with the rings between them" } else { "" };
        format!("its {count} sections of {n} points each make {} points{with}, and a form can have {}", number(all), number(most))
    };
    // As many sections of these corners, and as many corners in these sections. A half's image has as many points as the half.
    let sections = Some(most / (rings * n)).filter(|k| n <= most_each && *k >= 2);
    let (sides, least, a_side) = if f.half { (2, 2, " a side") } else { (1, 3, "") };
    let room = most_each.min(most / (rings * count).max(1)) / sides;
    let (corners, round) = (f.corners.len(), layout.round.iter().filter(|r| **r).count());
    let fewer = if corners <= room {
        let k = (room - corners) / (ROUND_POINTS - 1);
        let k = if k == 0 { "no".to_owned() } else { k.to_string() };
        Some(format!("{k} round corner{}{a_side} in place of {round}", if k == "1" { "" } else { "s" }))
    } else {
        let sharp = if round > 0 { ", all of them sharp" } else { "" };
        (room >= least).then(|| format!("{room} corners{a_side} in place of {corners}{sharp}"))
    };
    Some(match (sections, fewer) {
        (Some(k), Some(fewer)) => format!("{why}. {k} such sections fit, or these {count} with {fewer}"),
        (Some(k), None) => format!("{why}. {k} such sections fit"),
        (None, Some(fewer)) => format!("{why}. These {count} fit with {fewer}"),
        (None, None) => format!("{why}. Use fewer sections and fewer corners"),
    })
}

/// Refuses a form that nothing can be made of, before anything is.
fn check_sections(f: &FormDrawing, layout: &Layout) -> Result<(), SohError> {
    if let Some(why) = too_many_points(f, layout) {
        return refused(why);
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

/// A weld table that merges vertices closer than `MIN_EDGE_FT` into shared positions and integer IDs.
struct WeldTable {
    known: Vec<Vec3>,
    cells: QuickMap<u64, Vec<u32>>,
}

impl WeldTable {
    const CELL: f64 = 1e-3;

    fn new() -> Self {
        Self { known: vec![], cells: QuickMap::default() }
    }

    fn key(c: [i64; 3]) -> u64 {
        c.iter().fold(0u64, |h, x| h.rotate_left(21).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ *x as u64)
    }

    fn cell(x: f64) -> i64 {
        (x / Self::CELL).floor() as i64
    }

    fn id(&mut self, p: &mut Vec3) -> u32 {
        let (lo, hi) = (p.map(|x| Self::cell(x - MIN_EDGE_FT)), p.map(|x| Self::cell(x + MIN_EDGE_FT)));
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    if let Some(i) = self.cells.get(&Self::key([x, y, z])).into_iter().flatten().find(|i| distance(&self.known[**i as usize], p) < MIN_EDGE_FT) {
                        *p = self.known[*i as usize];
                        return *i;
                    }
                }
            }
        }
        self.known.push(*p);
        let idx = self.known.len() as u32 - 1;
        self.cells.entry(Self::key(p.map(Self::cell))).or_default().push(idx);
        idx
    }

    fn weld_rings(&mut self, rings: &mut [Ring]) -> Vec<Vec<u32>> {
        rings.iter_mut().map(|r| r.places.iter_mut().map(|p| self.id(p)).collect()).collect()
    }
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

/// One built inner hole loop (twin-bore holes produce two entries with `side_copy = 0, 1`).
#[allow(dead_code)]
#[derive(Clone)]
pub(super) struct HoleBuilt {
    pub hole: u32,
    pub side_copy: u8,
    pub id: Text,
    pub mode: HoleMode,
    pub layout: Layout,
    pub rings: Vec<Ring>,
    pub ids: Vec<Vec<u32>>,
    pub n: usize,
    /// Inward-facing sign for the inner bore wall (`-volume_sign`).
    pub out: f64,
    pub turned: Vec<bool>,
    /// Index of the ring capped with `FaceOf::HoleBack` when one end is closed (`0` for `Ends::Start`, `last` for `Ends::End`).
    pub back_end: Option<usize>,
}

/// Option B symmetry classification for a `Custom` hole with `half: true`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum HoleSym {
    Single,
    Centerline { flip_u: bool },
    TwinBore,
}

fn hole_label(hole_idx: usize, h: &FormHole) -> String {
    match h.id.as_str() {
        Some(s) if !s.is_empty() => format!("hole \"{s}\""),
        _ => format!("hole {}", hole_idx + 1),
    }
}

/// Classifies a `Custom` hole's symmetry under Option B rules.
fn classify_hole_half(h: &FormHole, across: usize, label: &str) -> Result<HoleSym, SohError> {
    if !h.half {
        return Ok(HoleSym::Single);
    }
    let mut all_ends_mid = true;
    let mut all_nonneg = true;
    let mut all_nonpos = true;
    let mut all_pos_strict = true;
    let mut all_neg_strict = true;
    for s in &h.sections {
        if s.places.is_empty() {
            return refused(format!("{label}: a hole section has no corners"));
        }
        let u0 = s.places[0][across];
        let u_last = s.places[s.places.len() - 1][across];
        if u0.abs() > ON_MIDDLE_FT || u_last.abs() > ON_MIDDLE_FT {
            all_ends_mid = false;
        }
        for p in &s.places {
            let u = p[across];
            if u < -ON_MIDDLE_FT {
                all_nonneg = false;
            }
            if u > ON_MIDDLE_FT {
                all_nonpos = false;
            }
            if u < HOLE_CLEARANCE_FT {
                all_pos_strict = false;
            }
            if u > -HOLE_CLEARANCE_FT {
                all_neg_strict = false;
            }
        }
    }
    if all_pos_strict || all_neg_strict {
        if h.corners.len() < 3 {
            return refused(format!("{label}: an off-center symmetric (twin-bore) hole needs at least 3 corners"));
        }
        return Ok(HoleSym::TwinBore);
    }
    if all_ends_mid && (all_nonneg || all_nonpos) {
        return Ok(HoleSym::Centerline { flip_u: all_nonpos && !all_nonneg });
    }
    // Report the first offending section clearly.
    for (si, s) in h.sections.iter().enumerate() {
        let has_pos = s.places.iter().any(|p| p[across] > ON_MIDDLE_FT);
        let has_neg = s.places.iter().any(|p| p[across] < -ON_MIDDLE_FT);
        let u0 = s.places[0][across];
        let u_last = s.places[s.places.len() - 1][across];
        let ends_mid = u0.abs() <= ON_MIDDLE_FT && u_last.abs() <= ON_MIDDLE_FT;
        if has_pos && has_neg {
            return refused(format!(
                "{label} at {}: a symmetric hole can't partially cross the centerline (u = 0). Anchor its start and end on u = 0 or move it cleanly to one side",
                section_name(si)
            ));
        }
        if !ends_mid && s.places.iter().any(|p| p[across].abs() < HOLE_CLEARANCE_FT) {
            return refused(format!(
                "{label} at {}: a symmetric hole is too close to the centerline (u = 0) and would collide with its twin. Move it at least {HOLE_CLEARANCE_FT:.2} ft away or anchor both ends on u = 0",
                section_name(si)
            ));
        }
    }
    refused(format!(
        "{label}: a symmetric hole must stay cleanly on one side of u = 0 across all sections, or keep both ends anchored on u = 0"
    ))
}

/// Computes the axial station `(s_back, t_back)` for a recessed pocket's back-wall cap.
fn back_wall_station(at: &[f64], ends: FormEnds, thickness: f64, label: &str) -> Result<(usize, f64), SohError> {
    let n = at.len();
    match ends {
        FormEnds::Start => {
            let Some(k) = (1..n).find(|&k| (at[k] - at[0]).abs() > STEP_FT) else {
                return refused(format!("{label}: the form has no axial length at its closed start end"));
            };
            let span = (at[k] - at[0]).abs();
            let d = thickness.max(MIN_BACK_WALL_FT).min(MAX_BACK_WALL_SHARE * span);
            let t = (d / span).clamp(1e-6, 1.0 - 1e-6);
            Ok((k - 1, t))
        }
        FormEnds::End => {
            let Some(k) = (0..n - 1).rev().find(|&k| (at[n - 1] - at[k]).abs() > STEP_FT) else {
                return refused(format!("{label}: the form has no axial length at its closed end"));
            };
            let span = (at[n - 1] - at[k]).abs();
            let d = thickness.max(MIN_BACK_WALL_FT).min(MAX_BACK_WALL_SHARE * span);
            let t = (1.0 - d / span).clamp(1e-6, 1.0 - 1e-6);
            Ok((k, t))
        }
        FormEnds::None | FormEnds::Both => Err(SohError::new("internal: back_wall_station called on non-recessed ends")),
    }
}

/// Converts a station `(s, t)` to a monotone scalar `s + t` for ordering along the loft.
fn station_pos((s, t): (usize, f64)) -> f64 {
    s as f64 + t
}

/// Local-frame data for one expanded hole loop (before welding and normal calculation).
struct LocalHoleLoop {
    hole: u32,
    side_copy: u8,
    id: Text,
    label: String,
    mode: HoleMode,
    layout: Layout,
    stations: Vec<(usize, f64)>,
    local_places: Vec<Vec<Vec3>>,
    local_sharp: Vec<Vec<Vec3>>,
    back_end: Option<usize>,
}

/// Computes signed tube volume (times 6) for a closed sequence of rings.
fn tube_volume(rings: &[Ring], ids: &[Vec<u32>], n: usize) -> f64 {
    let from = rings[0].places[0];
    let vol = |a: &Vec3, b: &Vec3, c: &Vec3| dot(&sub(a, &from), &cross(&sub(b, &from), &sub(c, &from)));
    let fan = |l: &[Vec3]| (1..l.len().max(2) - 1).map(|k| vol(&l[0], &l[k], &l[k + 1])).sum::<f64>();
    let frame = Frame { rings, ids, n, out: 1.0 };
    let sides: f64 = (0..rings.len() - 1)
        .flat_map(|s| (0..n).map(move |i| (s, i)))
        .map(|(s, i)| fan(&[(s, i), (s, i + 1), (s + 1, i + 1), (s + 1, i)].map(|(r, k)| *frame.at(r, k))))
        .sum();
    sides + fan(&rings[rings.len() - 1].places) - fan(&rings[0].places)
}

/// Builds an orthonormal 2D basis `(e1, e2)` whose cross product equals unit vector `n`.
fn basis_for_normal(n: Vec3) -> (Vec3, Vec3) {
    let ref_v = if n[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let e1 = unit(&cross(&ref_v, &n));
    let e2 = cross(&n, &e1);
    (e1, e2)
}

/// Deduplicates a ring's vertices by welded ID while preserving loop order.
fn dedup_ring(ring: &Ring, ids: &[u32]) -> Vec<Vec3> {
    let mut out: Vec<(u32, Vec3)> = Vec::with_capacity(ids.len());
    for (&id, &p) in ids.iter().zip(&ring.places) {
        if out.last().is_none_or(|(prev, _)| *prev != id) {
            out.push((id, p));
        }
    }
    while out.len() > 1 && out[0].0 == out[out.len() - 1].0 {
        out.pop();
    }
    out.into_iter().map(|(_, p)| p).collect()
}

/// Validates and expands all `FormDrawing.holes` in local coordinates, checking containment and pairwise clearance.
fn build_local_holes(
    f: &FormDrawing,
    outer_layout: &Layout,
    outer: &Line,
    base_stations: &[(usize, f64)],
) -> Result<Vec<LocalHoleLoop>, SohError> {
    if f.holes.is_empty() {
        return Ok(vec![]);
    }
    if f.ends == FormEnds::Both {
        return refused("open at least one end (Start, End, or None) for a form with holes");
    }
    let (across, at) = (section_axes(f.axis)[0], outer.at);
    let outer_uv_of = |places: &[Vec3]| -> Vec<Vec2> { places.iter().map(|p| [p[0], p[1]]).collect() };

    let mut follow_count = 0usize;
    let mut loops: Vec<LocalHoleLoop> = vec![];

    for (hi, h) in f.holes.iter().enumerate() {
        let label = hole_label(hi, h);
        if !h.thickness.is_finite() || h.thickness < 0.0 {
            return refused(format!("{label}: thickness must be a finite number 0 or greater"));
        }
        // Build the hole's station list (possibly truncated at the recessed pocket back wall).
        let (stations, back_end) = match f.ends {
            FormEnds::None => (base_stations.to_vec(), None),
            FormEnds::Start => {
                let back = back_wall_station(at, f.ends, h.thickness, &label)?;
                let back_pos = station_pos(back);
                let mut sts = vec![back];
                sts.extend(base_stations.iter().copied().filter(|&st| station_pos(st) > back_pos + 1e-6));
                (sts, Some(0))
            }
            FormEnds::End => {
                let back = back_wall_station(at, f.ends, h.thickness, &label)?;
                let back_pos = station_pos(back);
                let mut sts: Vec<(usize, f64)> = base_stations.iter().copied().filter(|&st| station_pos(st) < back_pos - 1e-6).collect();
                let idx = sts.len();
                sts.push(back);
                (sts, Some(idx))
            }
            FormEnds::Both => unreachable!(),
        };

        match h.mode {
            HoleMode::Follow => {
                follow_count += 1;
                if follow_count > 1 {
                    return refused(format!("{label}: a form can only have one Follow hole. Switch extra holes to Custom"));
                }
                if h.thickness < HOLE_CLEARANCE_FT {
                    return refused(format!("{label}: wall thickness must be at least {HOLE_CLEARANCE_FT:.2} ft"));
                }
                let mut local_places = Vec::with_capacity(stations.len());
                let mut local_sharp = Vec::with_capacity(stations.len());
                for &st in &stations {
                    let (o_places, o_sharp) = outer.ring(st);
                    let o_uv = outer_uv_of(&o_places);
                    let inset_uv = inset_polygon(&o_uv, h.thickness)
                        .map_err(|why| SohError::new(format!("can't make this form: {label} at {}: {why}", section_name(st.0))))?;
                    let inner_p: Vec<Vec3> = inset_uv.iter().zip(&o_places).map(|(uv, op)| [uv[0], uv[1], op[2]]).collect();
                    let inner_s: Vec<Vec3> = inset_uv.iter().zip(&o_sharp).map(|(uv, os)| [uv[0], uv[1], os[2]]).collect();
                    local_places.push(inner_p);
                    local_sharp.push(inner_s);
                }
                loops.push(LocalHoleLoop {
                    hole: hi as u32,
                    side_copy: 0,
                    id: h.id.clone(),
                    label,
                    mode: HoleMode::Follow,
                    layout: outer_layout.clone(),
                    stations,
                    local_places,
                    local_sharp,
                    back_end,
                });
            }
            HoleMode::Custom => {
                if h.sections.len() != f.sections.len() {
                    return refused(format!(
                        "{label}: has {} sections, expected {} to match the outer form",
                        h.sections.len(),
                        f.sections.len()
                    ));
                }
                for (si, (hs, os)) in h.sections.iter().zip(&f.sections).enumerate() {
                    if (hs.at - os.at).abs() > STEP_FT {
                        return refused(format!(
                            "{label} at {}: section station {:.4} doesn't match outer station {:.4}",
                            section_name(si),
                            hs.at,
                            os.at
                        ));
                    }
                    if hs.places.len() != h.corners.len() || hs.radii.len() != h.corners.len() {
                        return refused(format!(
                            "{label} at {}: corner count mismatch (has {} places and {} radii, expected {})",
                            section_name(si),
                            hs.places.len(),
                            hs.radii.len(),
                            h.corners.len()
                        ));
                    }
                    if !hs.places.iter().flatten().all(|x| x.is_finite()) || !hs.radii.iter().all(|r| r.is_finite() && *r >= 0.0) {
                        return refused(format!("{label} at {}: places must be finite numbers and radii 0 or greater", section_name(si)));
                    }
                }
                let sym = classify_hole_half(h, across, &label)?;
                let min_corners = match sym {
                    HoleSym::Centerline { .. } => 2,
                    HoleSym::Single | HoleSym::TwinBore => 3,
                };
                if h.corners.len() < min_corners {
                    return refused(format!("{label}: needs at least {min_corners} corners"));
                }
                let use_half = matches!(sym, HoleSym::Centerline { .. });
                let flip_u = matches!(sym, HoleSym::Centerline { flip_u: true });
                let work_sections: Vec<FormSection> = if flip_u {
                    h.sections
                        .iter()
                        .map(|s| FormSection {
                            places: s.places.iter().map(|p| {
                                let mut q = *p;
                                q[across] = -q[across];
                                q
                            }).collect(),
                            ..s.clone()
                        })
                        .collect()
                } else {
                    h.sections.clone()
                };
                let h_layout = Layout::of_parts(&h.corners, &work_sections, use_half);
                let line = Line::of(f, (&h.corners, &work_sections, use_half), &h_layout, at, outer.rounds);

                let mut places_0 = Vec::with_capacity(stations.len());
                let mut sharp_0 = Vec::with_capacity(stations.len());
                for &st in &stations {
                    let (mut p, mut sh) = line.ring(st);
                    if flip_u {
                        p.iter_mut().for_each(|v| v[0] = -v[0]);
                        sh.iter_mut().for_each(|v| v[0] = -v[0]);
                        p.reverse();
                        sh.reverse();
                    }
                    places_0.push(p);
                    sharp_0.push(sh);
                }

                if sym == HoleSym::TwinBore {
                    let places_1: Vec<Vec<Vec3>> = places_0
                        .iter()
                        .map(|ring| ring.iter().rev().map(|v| [-v[0], v[1], v[2]]).collect())
                        .collect();
                    let sharp_1: Vec<Vec<Vec3>> = sharp_0
                        .iter()
                        .map(|ring| ring.iter().rev().map(|v| [-v[0], v[1], v[2]]).collect())
                        .collect();
                    loops.push(LocalHoleLoop {
                        hole: hi as u32,
                        side_copy: 0,
                        id: h.id.clone(),
                        label: label.clone(),
                        mode: HoleMode::Custom,
                        layout: h_layout.clone(),
                        stations: stations.clone(),
                        local_places: places_0,
                        local_sharp: sharp_0,
                        back_end,
                    });
                    loops.push(LocalHoleLoop {
                        hole: hi as u32,
                        side_copy: 1,
                        id: h.id.clone(),
                        label: format!("{label} (mirror twin)"),
                        mode: HoleMode::Custom,
                        layout: h_layout,
                        stations,
                        local_places: places_1,
                        local_sharp: sharp_1,
                        back_end,
                    });
                } else {
                    loops.push(LocalHoleLoop {
                        hole: hi as u32,
                        side_copy: 0,
                        id: h.id.clone(),
                        label,
                        mode: HoleMode::Custom,
                        layout: h_layout,
                        stations,
                        local_places: places_0,
                        local_sharp: sharp_0,
                        back_end,
                    });
                }
            }
        }
    }

    // Validate every hole loop on every ring: simplicity, non-zero area, containment with clearance.
    for lp in &loops {
        for (ri, &st) in lp.stations.iter().enumerate() {
            let h_uv = outer_uv_of(&lp.local_places[ri]);
            if !is_simple_polygon(&h_uv) {
                return refused(format!("{} at {}: the hole outline crosses itself or collapses", lp.label, section_name(st.0)));
            }
            if signed_area2(&h_uv).abs() <= 1e-6 {
                return refused(format!("{} at {}: the hole has no area", lp.label, section_name(st.0)));
            }
            let (o_places, _) = outer.ring(st);
            let o_uv = outer_uv_of(&o_places);
            if let Err(why) = hole_inside_outer(&h_uv, &o_uv, HOLE_CLEARANCE_FT) {
                return refused(format!("{} at {}: {why}", lp.label, section_name(st.0)));
            }
        }
    }

    // Validate pairwise disjointness between every pair of hole loops (including twin-bore halves across u = 0).
    let loop_uv_at = |lp: &LocalHoleLoop, target: (usize, f64)| -> Option<Vec<Vec2>> {
        let pos = station_pos(target);
        let first = station_pos(lp.stations[0]);
        let last = station_pos(*lp.stations.last()?);
        if pos + 1e-6 < first || pos - 1e-6 > last {
            return None;
        }
        if let Some(ri) = lp.stations.iter().position(|&st| (station_pos(st) - pos).abs() <= 1e-6) {
            return Some(outer_uv_of(&lp.local_places[ri]));
        }
        // Linearly interpolate between bracketing rings of this hole.
        let ri = lp.stations.windows(2).position(|w| station_pos(w[0]) <= pos && pos <= station_pos(w[1]))?;
        let p0 = station_pos(lp.stations[ri]);
        let p1 = station_pos(lp.stations[ri + 1]);
        let u = if p1 > p0 { ((pos - p0) / (p1 - p0)).clamp(0.0, 1.0) } else { 0.0 };
        Some(
            lp.local_places[ri]
                .iter()
                .zip(&lp.local_places[ri + 1])
                .map(|(a, b)| [a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u])
                .collect(),
        )
    };

    for i in 0..loops.len() {
        for j in (i + 1)..loops.len() {
            let (a, b) = (&loops[i], &loops[j]);
            let mut check_stations: Vec<(usize, f64)> = a.stations.iter().copied().collect();
            for &st in &b.stations {
                if !check_stations.iter().any(|&x| (station_pos(x) - station_pos(st)).abs() <= 1e-6) {
                    check_stations.push(st);
                }
            }
            for st in check_stations {
                let (Some(ua), Some(ub)) = (loop_uv_at(a, st), loop_uv_at(b, st)) else { continue };
                if let Err(why) = holes_disjoint(&ua, &ub, HOLE_CLEARANCE_FT) {
                    let pair_msg = if a.hole == b.hole {
                        format!("{} collides with its mirror twin across the centerline (u = 0)", a.label)
                    } else {
                        format!("{} and {}: {why}", a.label, b.label)
                    };
                    return refused(format!("{pair_msg} at {}", section_name(st.0)));
                }
            }
        }
    }

    Ok(loops)
}

/// A form made, with what form_ways.rs reads of it.
pub(super) struct Built {
    pub mesh: FormMesh,
    pub layout: Layout,
    /// How its rounds were made between the sections.
    pub rounds: Rounds,
    out: f64,
    /// For each side of each stretch, ring by ring, whether it is parted from its second corner to its fourth (`Frame::turned`).
    turned: Vec<bool>,
    /// Built inner hole loops (empty when the form has no holes).
    pub holes: Vec<HoleBuilt>,
}

/// The rings of a form with every place in the place of the game's, their numbers, and which way round is out.
fn framed(f: &FormDrawing, layout: &Layout, rounds: Rounds) -> Result<(Vec<Ring>, Vec<Vec<u32>>, f64, WeldTable, Vec<LocalHoleLoop>), SohError> {
    check_sections(f, layout)?;
    let axes = section_axes(f.axis);
    let at: Vec<f64> = f.sections.iter().map(|s| s.at).collect();
    let line = Line::outline(f, layout, &at, rounds);
    let stations = form_stations(&at, f.smooth);
    let local_holes = build_local_holes(f, layout, &line, &stations)?;
    let map = PointMap::new(&f.frame);
    let mut rings: Vec<Ring> = stations
        .iter()
        .map(|&(s, t)| {
            let (places, sharp) = line.ring((s, t));
            to_ship_ring(s, t, &places, &sharp, axes, &map)
        })
        .collect();
    let mut welder = WeldTable::new();
    let ids = welder.weld_rings(&mut rings);
    let volume = tube_volume(&rings, &ids, layout.n);
    if !(volume.abs() > 1e-6) {
        return refused("it holds no volume. Move its sections apart, or give them some width and height");
    }
    let out = volume.signum();
    Ok((rings, ids, out, welder, local_holes))
}

/// How a form's faces are lit and laid on their texture where a loft's options say so (loft.rs). A drawn form's own way: smooth, whole tiles round it, and the same feet along.
#[derive(Clone, Copy, Default)]
pub(super) struct Dress {
    /// Each triangle by its own normal.
    pub flat: bool,
    /// One tile round the form, and one each so many feet along it.
    pub tile: Option<f64>,
    /// Each face laid by itself.
    pub planar: bool,
}

/// The faces of a form, whether it is clear of itself or not.
pub(super) fn build(f: &FormDrawing) -> Result<Built, SohError> {
    parted_as(f, None, &Dress::default(), rounds_of(f))
}

/// The faces of a form in the light and on the texture that a loft's options ask for.
pub(super) fn build_dressed(f: &FormDrawing, dress: &Dress) -> Result<Built, SohError> {
    parted_as(f, None, dress, rounds_of(f))
}

/// The same with its bent sides parted as `part` has them, which was made from these sections: a loft's faces, and those of a form in a ship saved before
/// 2026-12-24, are parted by which corner comes first. What was cut into them, or stands on them, is where those triangles are.
pub(super) fn build_like(f: &FormDrawing, part: &Mesh) -> Result<Built, SohError> {
    parted_as(f, Some(part), &Dress::default(), rounds_of(f))
}

fn emit_tube_sides(
    frame: &Frame,
    turned: &[bool],
    crease: f64,
    dress: &Dress,
    polys: &mut Vec<Poly>,
    of: &mut Vec<FaceOf>,
    make_of: impl Fn(usize, usize) -> FaceOf,
) {
    let n = frame.n;
    let rings = frame.rings;
    let out = frame.out;
    let girths: Vec<Vec<f64>> = rings.iter().map(|r| (0..n).scan(0.0, |sum, k| Some(std::mem::replace(sum, *sum + distance(&r.places[k], &r.places[(k + 1) % n])))).collect()).collect();
    let girth: Vec<f64> = (0..rings.len()).map(|r| girths[r][n - 1] + distance(&rings[r].places[n - 1], &rings[r].places[0])).collect();
    let whole: Vec<usize> = (0..rings.len()).map(|r| (0..rings.len()).filter(|q| girth[*q] > MIN_EDGE_FT).min_by_key(|q| q.abs_diff(r)).unwrap_or(r)).collect();
    let share = |r: usize, k: usize| if k == n { 1.0 } else { girths[whole[r]][k] / girth[whole[r]] };
    let (tiles, tile_ft) = dress.tile.map_or_else(|| (tiles_round(girth.iter().sum::<f64>() / rings.len() as f64), TILE_FT), |t| (1.0, t));
    let centers: Vec<Vec3> = rings.iter().map(|r| middle_of(&r.places)).collect();
    let mut along = vec![0.0];
    for s in 1..rings.len() {
        let mean = (0..n).map(|k| distance(frame.at(s - 1, k), frame.at(s, k))).sum::<f64>() / n as f64;
        let far = distance(&centers[s - 1], &centers[s]);
        along.push(along[s - 1] + if far * 2.0 < mean { mean } else { far });
    }
    for s in 0..rings.len() - 1 {
        for i in 0..n {
            let mut l = frame.side(s, i);
            if turned[s * n + i] {
                l.rotate_left(1);
            }
            let at = |x: &(usize, usize)| *frame.at(x.0, x.1);
            let whole_quad = <[(usize, usize); 4]>::try_from(l.clone()).is_ok_and(|l| holds_a_face(&l.each_ref().map(at)));
            let pieces: Vec<Vec<(usize, usize)>> = if whole_quad { vec![l] } else { parted(&l, at).into_iter().map(|t| t.to_vec()).collect() };
            for l in pieces {
                let pos: Vec<Vec3> = l.iter().map(at).collect();
                let own = scale(&unit(&newell(&pos)), out);
                let uvs: Vec<Vec2> = if dress.planar { planar_uv(&pos, None) } else { l.iter().map(|(r, k)| [stored_uv(share(*r, *k) * tiles), stored_uv(along[*r] / tile_ft)]).collect() };
                let mut corners: Vec<Corner> = l
                    .iter()
                    .zip(pos.iter().zip(uvs))
                    .map(|((r, k), (pos, uv))| {
                        let normal = frame.normal(s, i, *r, *k, crease).unwrap_or(own);
                        Corner { pos: *pos, uv, normal: normal.map(|x| x + 0.0), extra: vec![0] }
                    })
                    .collect();
                if out < 0.0 {
                    corners[1..].reverse();
                }
                polys.push(Poly { corners, attr: vec![0] });
                of.push(make_of(s, i));
            }
        }
    }
}

fn parted_as(f: &FormDrawing, part: Option<&Mesh>, dress: &Dress, rounds: Rounds) -> Result<Built, SohError> {
    let layout = Layout::of(f);
    let (rings, ids, out, mut welder, local_holes) = framed(f, &layout, rounds)?;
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

    let (mut polys, mut of): (Vec<Poly>, Vec<FaceOf>) = (vec![], vec![]);
    emit_tube_sides(&frame, &turned, crease, dress, &mut polys, &mut of, |s, i| FaceOf::Side { ring: s as u32, side: i as u32 });

    // Build and emit inner hole skins + optional recessed back-wall caps.
    let ship_map = PointMap::new(&f.frame);
    let mut hole_builts: Vec<HoleBuilt> = Vec::with_capacity(local_holes.len());
    for lh in local_holes {
        let mut h_rings: Vec<Ring> = lh
            .stations
            .iter()
            .zip(lh.local_places.iter().zip(&lh.local_sharp))
            .map(|(&(sec, on), (pl, sh))| to_ship_ring(sec, on, pl, sh, axes, &ship_map))
            .collect();
        let h_ids = welder.weld_rings(&mut h_rings);
        let h_n = lh.layout.n;
        let h_vol = tube_volume(&h_rings, &h_ids, h_n);
        if !(h_vol.abs() > 1e-6) {
            return refused(format!("{}: it holds no volume", lh.label));
        }
        // Outward-from-solid normal points INTO the bore.
        let h_out = -h_vol.signum();
        let h_frame = Frame { rings: &h_rings, ids: &h_ids, n: h_n, out: h_out };
        let h_lo_hi = h_rings.iter().flat_map(|r| &r.places).map(across).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| (a.min(x), b.max(x)));
        let h_place = |p: &Vec3| -> Vec2 { [back.at(p)[axes[1]], (across(p) - (h_lo_hi.0 + h_lo_hi.1) / 2.0).abs()] };
        let h_turned: Vec<bool> = (0..(h_rings.len() - 1) * h_n).map(|x| h_frame.turned(x / h_n, x % h_n, crease, &h_place)).collect();
        emit_tube_sides(&h_frame, &h_turned, crease, dress, &mut polys, &mut of, |s, i| FaceOf::HoleSide {
            hole: lh.hole,
            side_copy: lh.side_copy,
            ring: s as u32,
            side: i as u32,
        });
        if let Some(back_r) = lh.back_end {
            let cap_pts = dedup_ring(&h_rings[back_r], &h_ids[back_r]);
            if cap_pts.len() >= 3 && length(&newell(&cap_pts)) > 1e-5 {
                let adj_r = if back_r == 0 { 1 } else { h_rings.len() - 2 };
                let dir_in = sub(&middle_of(&h_rings[adj_r].places), &middle_of(&cap_pts));
                let mut n_cap = unit(&newell(&cap_pts));
                if dot(&n_cap, &dir_in) < 0.0 {
                    n_cap = scale(&n_cap, -1.0);
                }
                n_cap = n_cap.map(|x| x + 0.0);
                let (e1, e2) = basis_for_normal(n_cap);
                let origin = cap_pts[0];
                let cap_2d: Vec<Vec2> = cap_pts.iter().map(|p| {
                    let d = sub(p, &origin);
                    [dot(&d, &e1), dot(&d, &e2)]
                }).collect();
                let tris = triangulate_with_holes(&cap_2d, &[])?;
                for [a, b, c] in tris {
                    let mut p = [cap_pts[a], cap_pts[b], cap_pts[c]];
                    if dot(&cross(&sub(&p[1], &p[0]), &sub(&p[2], &p[0])), &n_cap) < 0.0 {
                        p.swap(1, 2);
                    }
                    if no_area(&p) {
                        continue;
                    }
                    let uvs: Vec<Vec2> = p.iter().map(|v| {
                        let d = sub(v, &origin);
                        [stored_uv(dot(&d, &e1) / TILE_FT), stored_uv(dot(&d, &e2) / TILE_FT)]
                    }).collect();
                    polys.push(Poly {
                        corners: p.iter().zip(uvs).map(|(pos, uv)| Corner { pos: *pos, uv, normal: n_cap, extra: vec![0] }).collect(),
                        attr: vec![0],
                    });
                    of.push(FaceOf::HoleBack { hole: lh.hole, side_copy: lh.side_copy });
                }
            }
        }
        hole_builts.push(HoleBuilt {
            hole: lh.hole,
            side_copy: lh.side_copy,
            id: lh.id,
            mode: lh.mode,
            layout: lh.layout,
            rings: h_rings,
            ids: h_ids,
            n: h_n,
            out: h_out,
            turned: h_turned,
            back_end: lh.back_end,
        });
    }

    // End caps (solid) and open-end annular rims (when holes exist).
    let has_cap = |end: FormEnds| f.ends == FormEnds::Both || f.ends == end;
    for (end, r, is) in [(FormEnds::Start, 0, FaceOf::Start), (FormEnds::End, rings.len() - 1, FaceOf::End)] {
        if has_cap(end) {
            let mut l = frame.end(r);
            // One that closed up to an edge or a point needs no face.
            if l.len() < 3 || !(length(&newell(&l)) > 1e-5) {
                continue;
            }
            if (is == FaceOf::Start) == (out > 0.0) {
                l.reverse();
            }
            let normal = unit(&newell(&l)).map(|x| x + 0.0);
            let uvs = if dress.planar || dress.tile.is_some() { planar_uv(&l, None) } else { laid_polygon(&l, &normal) };
            polys.push(Poly { corners: l.iter().zip(uvs).map(|(p, uv)| Corner { pos: *p, uv, normal, extra: vec![0] }).collect(), attr: vec![0] });
            of.push(is);
        } else if !hole_builts.is_empty() {
            let outer_pts = dedup_ring(&rings[r], &ids[r]);
            if outer_pts.len() < 3 || !(length(&newell(&outer_pts)) > 1e-5) {
                continue;
            }
            let mut n_out = unit(&newell(&outer_pts));
            if (is == FaceOf::Start) == (out > 0.0) {
                n_out = scale(&n_out, -1.0);
            }
            n_out = n_out.map(|x| x + 0.0);
            let (e1, e2) = basis_for_normal(n_out);
            let origin = outer_pts[0];
            let proj = |p: &Vec3| -> Vec2 {
                let d = sub(p, &origin);
                [dot(&d, &e1), dot(&d, &e2)]
            };
            let outer_2d: Vec<Vec2> = outer_pts.iter().map(proj).collect();
            let mut all_pos: Vec<Vec3> = outer_pts.clone();
            let mut holes_2d: Vec<Vec<Vec2>> = Vec::with_capacity(hole_builts.len());
            for hb in &hole_builts {
                let hr = if is == FaceOf::Start { 0 } else { hb.rings.len() - 1 };
                let h_pts = dedup_ring(&hb.rings[hr], &hb.ids[hr]);
                holes_2d.push(h_pts.iter().map(proj).collect());
                all_pos.extend(h_pts);
            }
            let tris = triangulate_with_holes(&outer_2d, &holes_2d)?;
            for [a, b, c] in tris {
                let mut p = [all_pos[a], all_pos[b], all_pos[c]];
                if dot(&cross(&sub(&p[1], &p[0]), &sub(&p[2], &p[0])), &n_out) < 0.0 {
                    p.swap(1, 2);
                }
                if no_area(&p) {
                    continue;
                }
                let uvs: Vec<Vec2> = p.iter().map(|v| {
                    let q = proj(v);
                    [stored_uv(q[0] / TILE_FT), stored_uv(q[1] / TILE_FT)]
                }).collect();
                polys.push(Poly {
                    corners: p.iter().zip(uvs).map(|(pos, uv)| Corner { pos: *pos, uv, normal: n_out, extra: vec![0] }).collect(),
                    attr: vec![0],
                });
                of.push(is);
            }
        }
    }
    let (polys, of) = split_at_steps(&rings, polys, of);
    let (made, poly) = faces_of_polys(&polys, "can't make this form")?;
    let of: Vec<FaceOf> = poly.iter().map(|p| of[*p as usize]).collect();

    // Smooth normals that look away from the triangle they are on are its own, as in loft.rs: a bent side is two triangles.
    let (least, flat) = (fallback_min_dot(), dress.flat);
    let (pos, nrm) = (made.shape.pos.view(), made.nrm.view());
    let relit = (0..made.faces()).flat_map(|f| made.tris(f)).flat_map(|t| {
        let own = tri_normal(&pos.tri(t).map(|p| *p)).map(|x| x + 0.0);
        (t * 3..t * 3 + 3).filter(move |c| flat || !(dot(nrm.at(*c), &own) >= least)).map(move |c| (c, own))
    });
    let mut columns = Columns::of(&made);
    columns.nrm = made.nrm.set(relit.collect::<Vec<_>>());
    let faces = clean_faces(&columns.finish(Some(&made))).faces;
    if faces.faces() as usize != of.len() {
        return refused("one of its sides is too narrow for the game to keep. Move its corners apart");
    }
    let sides = layout.spots.iter().map(|(stop, _)| layout.stops[*stop].key.clone()).collect();
    Ok(Built { mesh: FormMesh { faces, of, rings, sides }, layout, rounds, out, turned, holes: hole_builts })
}

/// The faces beside a step with their edges split where a corner of the step's other section lies on them: where the two share a side in part, the faces before
/// and behind the step would meet there without a corner in common, and no cut goes over that.
fn split_at_steps(rings: &[Ring], polys: Vec<Poly>, of: Vec<FaceOf>) -> (Vec<Poly>, Vec<FaceOf>) {
    let key = |p: &Vec3| p.map(|x| (x + 0.0).to_bits());
    let at_step = |w: &[Ring]| w[0].on == 0.0 && w[1].on == 0.0 && w[1].section == w[0].section + 1;
    let level = |w: &[Ring]| {
        // Both in one plane, the first's: no place of the second is off it.
        let n = newell(&w[0].places);
        let l = length(&n);
        l > 0.0 && w[1].places.iter().all(|p| dot(&sub(p, &w[0].places[0]), &n).abs() < MIN_EDGE_FT * l)
    };
    let mut known: HashSet<[u64; 3]> = HashSet::new();
    let places: Vec<Vec3> = rings.windows(2).filter(|w| at_step(w) && level(w)).flat_map(|w| w[0].places.iter().chain(&w[1].places)).filter(|p| known.insert(key(p))).copied().collect();
    if places.is_empty() {
        return (polys, of);
    }
    // Those inside an edge, as shares of the way along it.
    let inside = |a: &Vec3, b: &Vec3| -> Vec<(f64, Vec3)> {
        if !known.contains(&key(a)) || !known.contains(&key(b)) {
            return vec![];
        }
        let (e, long) = (sub(b, a), distance(a, b));
        let on = |p: &&Vec3| distance(p, a) > MIN_EDGE_FT && distance(p, b) > MIN_EDGE_FT && distance2_to_segment(p, a, b) < MIN_EDGE_FT * MIN_EDGE_FT;
        let mut l: Vec<(f64, Vec3)> = places.iter().filter(on).map(|p| (dot(&sub(p, a), &e) / (long * long), *p)).collect();
        l.sort_by(|x, y| x.0.total_cmp(&y.0));
        l
    };
    let outline = |c: &[Corner]| -> Vec<Corner> {
        let with = |k: usize| {
            let (a, b) = (&c[k], &c[(k + 1) % c.len()]);
            std::iter::once(a.clone()).chain(inside(&a.pos, &b.pos).into_iter().map(|(t, pos)| {
                let mid = lerp_corner(a, b, t);
                Corner { pos, uv: mid.uv.map(stored_uv), ..mid }
            })).collect::<Vec<_>>()
        };
        (0..c.len()).flat_map(with).collect()
    };
    let (mut out, mut out_of) = (Vec::with_capacity(polys.len()), Vec::with_capacity(of.len()));
    for (p, is) in polys.into_iter().zip(of) {
        let whole = outline(&p.corners);
        if whole.len() == p.corners.len() {
            out.push(p);
            out_of.push(is);
            continue;
        }
        let c = &p.corners;
        let bent = c.len() == 4 && {
            let n = unit(&cross(&sub(&c[1].pos, &c[0].pos), &sub(&c[2].pos, &c[0].pos)));
            dot(&sub(&c[3].pos, &c[0].pos), &n).abs() >= MIN_EDGE_FT
        };
        // A bent side is parted as it would have been.
        let pieces: Vec<Vec<Corner>> = if bent { parted(&[0, 1, 2, 3], |k: &usize| c[*k].pos).into_iter().map(|t| outline(&t.map(|k| c[k].clone()))).collect() } else { vec![whole] };
        for corners in pieces {
            out.push(Poly { corners, attr: p.attr.clone() });
            out_of.push(is);
        }
    }
    (out, out_of)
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
fn check_clear(f: &FormDrawing, b: &Built) -> Result<(), SohError> {
    let m = &b.mesh;
    let Some((pair, at)) = crossed(m)? else { return Ok(()) };
    let face_of: Vec<u32> = (0..m.faces.faces()).flat_map(|f| m.faces.tris(f).map(move |_| f)).collect();
    // Of the two corners that a side goes from and to, the nearer one.
    let corner = |ring: usize, side: usize| {
        let far = |k: usize| distance2_to_segment(&at, &m.rings[ring].sharp[k], &m.rings[ring + 1].sharp[k]);
        let next = (side + 1) % b.layout.n;
        let k = if far(next) < far(side) { next } else { side };
        &f.corners[b.layout.stops[b.layout.spots[k].0].corner]
    };
    let near = pair.iter().find_map(|i| match m.of[face_of[*i] as usize] {
        FaceOf::Side { ring, side } => Some(format!("{}, at corner '{}'", section_name(m.rings[ring as usize].section as usize), corner(ring as usize, side as usize))),
        FaceOf::HoleSide { hole, .. } => Some(format!("hole {}", hole + 1)),
        FaceOf::HoleBack { hole, .. } => Some(format!("the back wall of hole {}", hole + 1)),
        FaceOf::Start | FaceOf::End => None,
    });
    let near = near.unwrap_or_else(|| "its ends".to_owned());
    refused(format!("it runs through itself near {near}, around {}. Move the corners there, or the sections beside it", point_text(&at)))
}

/// A triangle of a form that goes through another one, by its number in the mesh; None for a form that is clear.
pub(super) fn through_itself(m: &FormMesh) -> Result<Option<u32>, SohError> {
    Ok(crossed(m)?.map(|([i, _], _)| i as u32))
}

/// The first two triangles of a form that go through each other, and where.
fn crossed(m: &FormMesh) -> Result<Option<([usize; 2], Vec3)>, SohError> {
    let tris: Vec<Tri> = m.faces.shape.pos.view().tris().map(|t| t.map(|p| *p)).collect();
    let grid = TriGrid::new(&tris);
    let mut pairs = 0;
    for (i, t) in tris.iter().enumerate() {
        let Some(b) = box_of(t.iter()) else { continue };
        for j in grid.near(&b.min, &b.max).into_iter().map(|j| j as usize).filter(|j| *j > i) {
            pairs += 1;
            if pairs > MAX_SWEEP_PAIRS {
                return refused("it is too fine to tell whether it runs through itself. Use fewer sections or fewer corners");
            }
            if let Some(at) = goes_through(t, &tris[j]).or_else(|| goes_through(&tris[j], t)) {
                return Ok(Some(([i, j], at)));
            }
        }
    }
    Ok(None)
}

/// Where an edge of `a` goes through the inside of `b`, if one does.
pub(crate) fn goes_through(a: &Tri, b: &Tri) -> Option<Vec3> {
    let n = cross(&sub(&b[1], &b[0]), &sub(&b[2], &b[0]));
    let n = unit_div_over(&n, length(&n), 1e-9)?;
    let far = a.each_ref().map(|p| dot(&sub(p, &b[0]), &n));
    (0..3).find_map(|k| {
        let (d, e) = (far[k], far[(k + 1) % 3]);
        if !(d > THROUGH_FT && e < -THROUGH_FT || d < -THROUGH_FT && e > THROUGH_FT) {
            return None;
        }
        let p = lerp(&a[k], &a[(k + 1) % 3], d / (d - e));
        let inside = (0..3).all(|j| {
            let edge = sub(&b[(j + 1) % 3], &b[j]);
            dot(&cross(&n, &edge), &sub(&p, &b[j])) > THROUGH_FT * length(&edge)
        });
        inside.then_some(p)
    })
}

/// The faces of a form, plain and with textures laid as a new loft has them. Refused, with the section or the place named, for one that nothing can be made
/// of: sections with other corners than the form's, a section whose line crosses itself, a form that runs through itself.
pub fn form_mesh(f: &FormDrawing) -> Result<FormMesh, SohError> {
    Ok(clear_build(f)?.mesh)
}

/// `build`, refused where the form runs through itself. A round corner's points have a curve each, as in every form made before there was another way; only one
/// that can't be made so is tried with its corners and radii on the curve, and refused in the words of that.
pub(super) fn clear_build(f: &FormDrawing) -> Result<Built, SohError> {
    let made = |rounds: Rounds| {
        let made = parted_as(f, None, &Dress::default(), rounds)?;
        check_clear(f, &made)?;
        Ok(made)
    };
    match made(Rounds::ByPoint) {
        Err(_) if curves_a_round(f) => made(Rounds::ByCorner),
        first => first,
    }
}

/// The way that `clear_build` makes a form, for whoever makes it again. One that is clear in neither is as it always was.
fn rounds_of(f: &FormDrawing) -> Rounds {
    if curves_a_round(f) { clear_build(f).map_or(Rounds::ByPoint, |b| b.rounds) } else { Rounds::ByPoint }
}

/// Whether a form has a round corner, in its outline or in a hole's, and a curve that it is on.
fn curves_a_round(f: &FormDrawing) -> bool {
    let mut all = f.sections.iter().chain(f.holes.iter().flat_map(|h| &h.sections));
    f.smooth && f.sections.len() >= 3 && all.any(|s| s.radii.iter().any(|r| *r > 0.0))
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

/// Lightweight snapshot of a built hole loop kept on `Skin` for `form_ways.rs`.
pub(super) struct HoleSkin {
    pub hole: u32,
    pub side_copy: u8,
    pub id: Text,
    pub rings: Vec<Ring>,
    pub n: usize,
    pub back_end: Option<usize>,
}

/// A form's skin, to find many places on.
pub(super) struct Skin {
    pub(super) rings: Vec<Ring>,
    pub(super) layout: Layout,
    pub(super) holes: Vec<HoleSkin>,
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
        let mut holes: Vec<HoleSkin> = Vec::with_capacity(b.holes.len());
        for hb in &b.holes {
            let hn = hb.n;
            for s in 0..hb.rings.len() - 1 {
                for i in 0..hn {
                    let on = FaceOf::HoleSide { hole: hb.hole, side_copy: hb.side_copy, ring: s as u32, side: i as u32 };
                    let l = [(s, i, [0.0, 0.0]), (s, i + 1, [0.0, 1.0]), (s + 1, i + 1, [1.0, 1.0]), (s + 1, i, [1.0, 0.0])].map(|(r, k, at)| (hb.rings[r].places[k % hn], at));
                    for t in WAYS[usize::from(hb.turned[s * hn + i])].map(|t| t.map(|x| l[x])) {
                        let p = t.map(|x| x.0);
                        if !no_area(&p) {
                            tris.push(SkinTri { p, on, at: t.map(|x| x.1) });
                        }
                    }
                }
            }
            holes.push(HoleSkin {
                hole: hb.hole,
                side_copy: hb.side_copy,
                id: hb.id.clone(),
                rings: hb.rings.clone(),
                n: hn,
                back_end: hb.back_end,
            });
        }
        let faces = &b.mesh.faces;
        for (f_idx, on) in b.mesh.of.iter().enumerate() {
            match *on {
                FaceOf::Start | FaceOf::End => {
                    let e = &ends[usize::from(*on == FaceOf::End)];
                    for t in faces.tris(f_idx as u32) {
                        let p = faces.shape.pos.view().tri(t).map(|p| *p);
                        tris.push(SkinTri { p, on: *on, at: p.map(|p| e.share(&seen(&p))) });
                    }
                }
                FaceOf::HoleBack { hole, side_copy } => {
                    let cap_box = b.holes.iter().find(|h| h.hole == hole && h.side_copy == side_copy).and_then(|h| h.back_end.map(|r| end(&h.rings[r])));
                    for t in faces.tris(f_idx as u32) {
                        let p = faces.shape.pos.view().tri(t).map(|p| *p);
                        let at = cap_box.as_ref().map_or([[0.0; 2]; 3], |e| p.map(|v| e.share(&seen(&v))));
                        tris.push(SkinTri { p, on: *on, at });
                    }
                }
                FaceOf::Side { .. } | FaceOf::HoleSide { .. } => {}
            }
        }
        let grid = TriGrid::new(&tris.iter().map(|t| t.p).collect::<Vec<_>>());
        Ok(Skin { rings, layout, holes, axes, frame: f.frame, ends, tris, grid, out: b.out, turned: b.turned.clone() })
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

#[cfg(test)]
mod hole_tests {
    use super::*;
    use crate::build::hull::kernel::{check_closed_solid, signed_volume};
    use crate::model::mat4::identity;
    use std::f64::consts::PI;

    fn make_section(id: &str, at: f64, axis: crate::companion::Axis, pts: &[(f64, f64, f64)]) -> FormSection {
        let [across, up, along] = section_axes(axis);
        FormSection {
            id: Text::from(id),
            at,
            places: pts
                .iter()
                .map(|&(u, v, _)| {
                    let mut p = [0.0; 3];
                    p[across] = u;
                    p[up] = v;
                    p[along] = at;
                    p
                })
                .collect(),
            radii: pts.iter().map(|&(_, _, r)| r).collect(),
            extra: None,
        }
    }

    fn make_form(axis: crate::companion::Axis, half: bool, ends: FormEnds, smooth: bool, sections: Vec<FormSection>, holes: Vec<FormHole>) -> FormDrawing {
        let n = sections[0].places.len();
        FormDrawing {
            axis,
            frame: identity(),
            corners: (0..n).map(|i| Text::from(format!("c{}", i + 1))).collect(),
            half,
            sections,
            smooth,
            ends,
            holes,
            steps: vec![],
            print: Default::default(),
            extra: None,
        }
    }

    fn circle_pts(cx: f64, cy: f64, r: f64, n: usize) -> Vec<(f64, f64, f64)> {
        (0..n)
            .map(|i| {
                let a = 2.0 * PI * (i as f64) / (n as f64);
                (cx + r * a.cos(), cy + r * a.sin(), 0.0)
            })
            .collect()
    }

    fn follow_hole(id: &str, thickness: f64) -> FormHole {
        FormHole { id: Text::from(id), mode: HoleMode::Follow, thickness, corners: vec![], half: false, sections: vec![], extra: None }
    }

    fn custom_hole(id: &str, _axis: crate::companion::Axis, half: bool, thickness: f64, sections: Vec<FormSection>) -> FormHole {
        let n = sections[0].places.len();
        FormHole {
            id: Text::from(id),
            mode: HoleMode::Custom,
            thickness,
            corners: (0..n).map(|i| Text::from(format!("h{}", i + 1))).collect(),
            half,
            sections,
            extra: None,
        }
    }

    fn check_watertight(f: &FormDrawing) -> FormMesh {
        let m = form_mesh(f).unwrap_or_else(|e| panic!("{}", e.message));
        check_closed_solid("hollow form", &m.faces, "it").unwrap_or_else(|e| panic!("{}", e.message));
        let v = signed_volume(&m.faces);
        assert!(v > 0.0, "expected positive signed volume, got {v}");
        m
    }

    #[test]
    fn follow_through_tube_is_watertight() {
        let ax = crate::companion::Axis::Y;
        let s0 = make_section("s1", 0.0, ax, &circle_pts(0.0, 0.0, 4.0, 12));
        let s1 = make_section("s2", 10.0, ax, &circle_pts(0.0, 0.0, 5.0, 12));
        let s2 = make_section("s3", 20.0, ax, &circle_pts(0.0, 0.0, 3.5, 12));
        let f = make_form(ax, false, FormEnds::None, false, vec![s0, s1, s2], vec![follow_hole("bore-1", 0.5)]);
        let m = check_watertight(&f);
        assert!(m.of.iter().any(|x| matches!(x, FaceOf::HoleSide { hole: 0, side_copy: 0, .. })));
    }

    #[test]
    fn custom_square_outer_circle_bore_is_watertight() {
        let ax = crate::companion::Axis::Z;
        let sq = [(-5.0, -5.0, 0.0), (5.0, -5.0, 0.0), (5.0, 5.0, 0.0), (-5.0, 5.0, 0.0)];
        let outer = vec![make_section("s1", 0.0, ax, &sq), make_section("s2", 12.0, ax, &sq)];
        let bore = vec![make_section("s1", 0.0, ax, &circle_pts(0.0, 0.0, 2.5, 16)), make_section("s2", 12.0, ax, &circle_pts(0.0, 0.0, 2.5, 16))];
        let f = make_form(ax, false, FormEnds::None, false, outer, vec![custom_hole("inner", ax, false, 0.5, bore)]);
        let m = check_watertight(&f);
        let vol = signed_volume(&m.faces);
        let outer_vol = 10.0 * 10.0 * 12.0;
        let inner_vol = 16.0 * 0.5 * 2.5 * 2.5 * (2.0 * PI / 16.0).sin() * 12.0;
        assert!((vol - (outer_vol - inner_vol)).abs() < 1e-2, "got {vol}, want {}", outer_vol - inner_vol);
    }

    #[test]
    fn half_centerline_and_twin_bore_holes() {
        let ax = crate::companion::Axis::Y;
        let half_outer = [(10.0, -5.0, 0.0), (10.0, 5.0, 0.0)];
        let outer = vec![make_section("s1", 0.0, ax, &half_outer), make_section("s2", 15.0, ax, &half_outer)];
        // Centerline-anchored symmetric hole -> 1 mirrored loop.
        let mid_pts = [(0.0, -2.0, 0.0), (3.0, -2.0, 0.0), (3.0, 2.0, 0.0), (0.0, 2.0, 0.0)];
        let mid_hole = custom_hole("mid", ax, true, 0.5, vec![make_section("s1", 0.0, ax, &mid_pts), make_section("s2", 15.0, ax, &mid_pts)]);
        let f_mid = make_form(ax, true, FormEnds::None, false, outer.clone(), vec![mid_hole]);
        let m_mid = check_watertight(&f_mid);
        assert!(m_mid.of.iter().any(|x| matches!(x, FaceOf::HoleSide { hole: 0, side_copy: 0, .. })));
        assert!(!m_mid.of.iter().any(|x| matches!(x, FaceOf::HoleSide { hole: 0, side_copy: 1, .. })));

        // Off-center closed hole (u >= 0.01) -> twin-bore pair (side_copy = 0, 1).
        let twin_pts = [(2.0, -2.0, 0.0), (6.0, -2.0, 0.0), (6.0, 2.0, 0.0), (2.0, 2.0, 0.0)];
        let twin_hole = custom_hole("twin", ax, true, 0.5, vec![make_section("s1", 0.0, ax, &twin_pts), make_section("s2", 15.0, ax, &twin_pts)]);
        let f_twin = make_form(ax, true, FormEnds::None, false, outer, vec![twin_hole]);
        let m_twin = check_watertight(&f_twin);
        assert!(m_twin.of.iter().any(|x| matches!(x, FaceOf::HoleSide { hole: 0, side_copy: 0, .. })));
        assert!(m_twin.of.iter().any(|x| matches!(x, FaceOf::HoleSide { hole: 0, side_copy: 1, .. })));
        let vol = signed_volume(&m_twin.faces);
        let want = (20.0 * 10.0 - 2.0 * 4.0 * 4.0) * 15.0;
        assert!((vol - want).abs() < 1e-2, "got {vol}, want {want}");
    }

    #[test]
    fn half_crossing_and_colliding_twins_refused() {
        let ax = crate::companion::Axis::Y;
        let outer_pts = [(-10.0, -5.0, 0.0), (10.0, -5.0, 0.0), (10.0, 5.0, 0.0), (-10.0, 5.0, 0.0)];
        let outer = vec![make_section("s1", 0.0, ax, &outer_pts), make_section("s2", 10.0, ax, &outer_pts)];
        // Partially crosses u = 0 without start/end anchored.
        let cross_pts = [(-1.0, -2.0, 0.0), (4.0, -2.0, 0.0), (4.0, 2.0, 0.0), (-1.0, 2.0, 0.0)];
        let h_cross = custom_hole("bad-cross", ax, true, 0.5, vec![make_section("s1", 0.0, ax, &cross_pts), make_section("s2", 10.0, ax, &cross_pts)]);
        let err = form_mesh(&make_form(ax, false, FormEnds::None, false, outer.clone(), vec![h_cross])).err().unwrap();
        assert!(err.message.contains("bad-cross") && err.message.contains("section 1"), "{}", err.message);

        // Too close to u = 0 (collides with twin across u = 0).
        let near_pts = [(0.002, -2.0, 0.0), (3.0, -2.0, 0.0), (3.0, 2.0, 0.0), (0.002, 2.0, 0.0)];
        let h_near = custom_hole("bad-twin", ax, true, 0.5, vec![make_section("s1", 0.0, ax, &near_pts), make_section("s2", 10.0, ax, &near_pts)]);
        let err = form_mesh(&make_form(ax, false, FormEnds::None, false, outer, vec![h_near])).err().unwrap();
        assert!(err.message.contains("bad-twin") && err.message.contains("section 1"), "{}", err.message);
    }

    #[test]
    fn recessed_pockets_start_end_and_thin_clamp() {
        let ax = crate::companion::Axis::Z;
        let sq = [(-4.0, -4.0, 0.0), (4.0, -4.0, 0.0), (4.0, 4.0, 0.0), (-4.0, 4.0, 0.0)];
        let outer = vec![make_section("s1", 0.0, ax, &sq), make_section("s2", 10.0, ax, &sq)];
        for ends in [FormEnds::Start, FormEnds::End] {
            let f = make_form(ax, false, ends, false, outer.clone(), vec![follow_hole("pocket", 1.0)]);
            let m = check_watertight(&f);
            assert!(m.of.iter().any(|x| matches!(x, FaceOf::HoleBack { hole: 0, side_copy: 0 })));
            // Outer 8*8*10 = 640, inner 6*6*9 = 324, solid = 316.
            let vol = signed_volume(&m.faces);
            assert!((vol - 316.0).abs() < 1e-2, "ends={ends:?}: got {vol}, want 316");
        }
        // Thin end section (span = 0.4 ft): back wall clamps to 0.4 * 0.4 = 0.16 ft (< 0.25 ft).
        let thin = vec![make_section("s1", 0.0, ax, &sq), make_section("s2", 0.4, ax, &sq), make_section("s3", 10.0, ax, &sq)];
        let f_thin = make_form(ax, false, FormEnds::Start, false, thin, vec![follow_hole("thin-pocket", 1.0)]);
        let m_thin = check_watertight(&f_thin);
        let vol = signed_volume(&m_thin.faces);
        let want = 640.0 - 36.0 * (10.0 - 0.16);
        assert!((vol - want).abs() < 1e-2, "got {vol}, want {want}");
    }

    #[test]
    fn ends_both_containment_and_overlap_refused() {
        let ax = crate::companion::Axis::Z;
        let sq = [(-5.0, -5.0, 0.0), (5.0, -5.0, 0.0), (5.0, 5.0, 0.0), (-5.0, 5.0, 0.0)];
        let outer = vec![make_section("s1", 0.0, ax, &sq), make_section("s2", 10.0, ax, &sq)];
        // Ends: Both refused.
        let err = form_mesh(&make_form(ax, false, FormEnds::Both, false, outer.clone(), vec![follow_hole("h1", 0.5)])).err().unwrap();
        assert!(err.message.to_lowercase().contains("open at least one end"), "{}", err.message);

        // Hole outside outer wall refused naming hole & section.
        let out_pts = [(2.0, -2.0, 0.0), (7.0, -2.0, 0.0), (7.0, 2.0, 0.0), (2.0, 2.0, 0.0)];
        let h_out = custom_hole("escape", ax, false, 0.5, vec![make_section("s1", 0.0, ax, &out_pts), make_section("s2", 10.0, ax, &out_pts)]);
        let err = form_mesh(&make_form(ax, false, FormEnds::None, false, outer.clone(), vec![h_out])).err().unwrap();
        assert!(err.message.contains("escape") && err.message.contains("section 1"), "{}", err.message);

        // Overlapping pair of holes refused naming both holes & section.
        let a_pts = [(-3.0, -2.0, 0.0), (1.0, -2.0, 0.0), (1.0, 2.0, 0.0), (-3.0, 2.0, 0.0)];
        let b_pts = [(-1.0, -2.0, 0.0), (3.0, -2.0, 0.0), (3.0, 2.0, 0.0), (-1.0, 2.0, 0.0)];
        let ha = custom_hole("h-a", ax, false, 0.5, vec![make_section("s1", 0.0, ax, &a_pts), make_section("s2", 10.0, ax, &a_pts)]);
        let hb = custom_hole("h-b", ax, false, 0.5, vec![make_section("s1", 0.0, ax, &b_pts), make_section("s2", 10.0, ax, &b_pts)]);
        let err = form_mesh(&make_form(ax, false, FormEnds::None, false, outer, vec![ha, hb])).err().unwrap();
        assert!(err.message.contains("h-a") && err.message.contains("h-b") && err.message.contains("section 1"), "{}", err.message);
    }
}
