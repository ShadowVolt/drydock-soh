// SPDX-License-Identifier: MIT
//! A corridor's cross-section where it isn't a box: the record's sections (companion `RunShape`) as rings of places, and what the section is anywhere between two of them.
//!
//! In the record a corner is to the right of the middle, looking the way on, in the corridor's widths, and over its floor in its heights, so Width and Height stretch the shape.
//! Here a place is as `Path::place` takes it: feet to the left, and feet up from the path. A ring goes round as a box's does: over the floor to the left, up, back over the
//! ceiling, down. Every ring has as many places as any other, roundings and a half's images included (build/hull/rings.rs `section_points`).

use crate::build::hull::rings::{between, section_points};
use crate::companion::drawings::{FormDrawing, FormEnds, FormSection};
use crate::companion::outline::{Outline, OutlineCorner, WhyNot};
use crate::companion::{Axis, Run, RunSection, RunShape, Text};
use crate::format::errors::SohError;
use crate::model::mat4::identity;
use crate::vec3::{area_twice, Vec2};

/// Two places of a ring nearer than this are one.
const ONE_FT: f64 = 1e-3;
/// Two sections nearer than this along the way have no curve between them.
const CURVED_FT: f64 = 0.8;

/// What a side of a section is, by the way it faces: floor and ceiling within 45 degrees of level, else the wall on that side.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Side {
    Floor,
    Left,
    Ceiling,
    Right,
}

/// The side from one place of a ring to the next.
pub(super) fn side_of(way: &Vec2) -> Side {
    let level = way[1].abs() * (1.0 - 1e-9) <= way[0].abs();
    match (level, way[0] > 0.0, way[1] > 0.0) {
        (true, true, _) => Side::Floor,
        (true, false, _) => Side::Ceiling,
        (false, _, true) => Side::Left,
        (false, _, false) => Side::Right,
    }
}

/// The sections of a run as rings, each at its feet along the way.
pub(super) struct Profile {
    at: Vec<f64>,
    rings: Vec<Vec<Vec2>>,
    smooth: bool,
}

impl Profile {
    /// None for a box. `len`: how long the run is.
    pub fn of(run: &Run, len: f64) -> Option<Profile> {
        let shape = run.shape.as_deref()?;
        let mut rings: Vec<Vec<Vec2>> = section_points(&as_form(run, shape));
        // Drawn from the front the first place is to the right; a ring goes on to the left.
        let turned = rings.iter().map(|r| area_twice(r)).sum::<f64>() < 0.0;
        for r in &mut rings {
            r.iter_mut().for_each(|p| p[0] = 0.0 - p[0]);
            if !turned {
                r.reverse();
            }
        }
        let mut at: Vec<f64> = shape.sections.iter().map(|s| s.at * len).collect();
        if run.closed {
            // Round the seam the last goes on to the first.
            let (first, last) = ((at[0] + len, rings[0].clone()), (at[at.len() - 1] - len, rings[rings.len() - 1].clone()));
            at.insert(0, last.0);
            rings.insert(0, last.1);
            at.push(first.0);
            rings.push(first.1);
        }
        Some(Profile { at, rings, smooth: shape.smooth })
    }

    /// Where along the run it needs a cut: at its sections, and along the curves between them.
    pub fn stops(&self) -> Vec<f64> {
        let mut out = self.at.clone();
        if self.smooth && self.at.len() > 2 {
            for s in self.at.windows(2).filter(|s| s[1] - s[0] >= CURVED_FT) {
                out.extend([0.25, 0.5, 0.75].map(|t| s[0] + (s[1] - s[0]) * t));
            }
        }
        out.sort_by(f64::total_cmp);
        out
    }

    /// The section `along` feet from the start.
    pub fn ring(&self, along: f64) -> Vec<Vec2> {
        let last = self.at.len() - 1;
        if along <= self.at[0] {
            return self.rings[0].clone();
        }
        if along >= self.at[last] {
            return self.rings[last].clone();
        }
        let s = self.at.partition_point(|x| *x <= along) - 1;
        let long = self.at[s + 1] - self.at[s];
        let t = (along - self.at[s]) / long;
        let smooth = self.smooth && self.at.len() > 2 && long >= CURVED_FT;
        (0..self.rings[s].len()).map(|j| [0, 1].map(|k| between(&self.at, &|i| self.rings[i][j][k], s, t, smooth))).collect()
    }
}

/// The section people walk in: every place `set_in` nearer to the middle, and the upper ones down by up to `lower`, so that no two change places.
pub(super) fn drawn_in(ring: &mut [Vec2], set_in: f64, lower: f64, height: f64) {
    let half = height / 2.0;
    for p in ring {
        let far = p[0].abs();
        p[0] = p[0].signum() * if far >= 2.0 * set_in { far - set_in } else { far / 2.0 };
        p[1] -= lower * ((p[1] - half) / half).clamp(0.0, 1.0);
    }
}

/// A ring without the places that are one with the one before.
pub(super) fn parted<T: Copy>(ring: &[T], far: impl Fn(&T, &T) -> f64) -> Vec<T> {
    let mut out: Vec<T> = vec![];
    for p in ring {
        if out.last().is_none_or(|q| far(q, p) > ONE_FT) {
            out.push(*p);
        }
    }
    while out.len() > 1 && far(&out[0], &out[out.len() - 1]) <= ONE_FT {
        out.pop();
    }
    out
}

fn as_form(run: &Run, shape: &RunShape) -> FormDrawing {
    let section = |s: &RunSection| FormSection {
        id: s.id.clone(),
        at: s.at,
        places: s.places.iter().map(|p| [p[0] * run.width, s.at, p[1] * run.height]).collect(),
        radii: s.radii.iter().map(|r| r * run.height).collect(),
        extra: None,
    };
    FormDrawing { axis: Axis::Y, frame: identity(), corners: shape.corners.clone(), half: shape.half, sections: shape.sections.iter().map(section).collect(), smooth: false, ends: FormEnds::None, holes: vec![], steps: vec![], print: Default::default(), extra: None }
}

/// Refuses a section whose line crosses itself.
pub(super) fn check_shape(run: &Run) -> Result<(), SohError> {
    let Some(shape) = run.shape.as_deref() else { return Ok(()) };
    for (i, s) in as_form(run, shape).sections.iter().enumerate() {
        let corners = shape.corners.iter().zip(&s.places).zip(&s.radii).map(|((id, p), r)| OutlineCorner { id: id.clone(), at: [p[0], p[2]], radius: *r }).collect();
        if (Outline { corners, closed: true, half: shape.half, extra: None }).why_not() == Some(WhyNot::Crosses) {
            return Err(SohError::new(format!("the outline of section {} of the hallway crosses itself. Nothing was changed.", i + 1)));
        }
    }
    Ok(())
}

impl RunShape {
    /// The shape seen in a mirror that changes left and right.
    pub fn mirrored(&self) -> RunShape {
        if self.half {
            return self.clone();
        }
        let mut out = self.clone();
        // The way round stays the same one.
        out.corners.reverse();
        for s in &mut out.sections {
            s.places.reverse();
            s.radii.reverse();
            s.places.iter_mut().for_each(|p| p[0] = 0.0 - p[0]);
        }
        out
    }

    /// The same shape for one who comes from the other end.
    pub fn backward(&self) -> RunShape {
        let mut out = self.mirrored();
        out.sections.reverse();
        out.sections.iter_mut().for_each(|s| s.at = 1.0 - s.at);
        out
    }

    /// Each corner's place, and its radius, at a share of the way.
    fn at(&self, share: f64) -> (Vec<Vec2>, Vec<f64>) {
        let at: Vec<f64> = self.sections.iter().map(|s| s.at).collect();
        let last = at.len() - 1;
        let whole = |s: &RunSection| (s.places.clone(), s.radii.clone());
        if share <= at[0] {
            return whole(&self.sections[0]);
        }
        if share >= at[last] {
            return whole(&self.sections[last]);
        }
        let s = at.partition_point(|x| *x <= share) - 1;
        let t = (share - at[s]) / (at[s + 1] - at[s]);
        let smooth = self.smooth && at.len() > 2;
        let of = |value: &dyn Fn(&RunSection) -> f64| between(&at, &|i| value(&self.sections[i]), s, t, smooth);
        let n = 0..self.corners.len();
        (n.clone().map(|j| [0, 1].map(|k| of(&|x| x.places[j][k]))).collect(), n.map(|j| of(&|x| x.radii[j])).collect())
    }

    /// The shape of the stretch between two shares of the way, as a corridor of its own has it.
    pub fn part(&self, from: f64, to: f64) -> RunShape {
        let long = (to - from).max(1e-9);
        let end = |share: f64, name: &str| {
            let (places, radii) = self.at(share);
            RunSection { id: Text::from(name.to_owned()), at: ((share - from) / long).clamp(0.0, 1.0), places, radii }
        };
        let inner = self.sections.iter().filter(|s| s.at > from + 1e-6 && s.at < to - 1e-6).map(|s| RunSection { at: (s.at - from) / long, ..s.clone() });
        let mut sections: Vec<RunSection> = std::iter::once(end(from, "from")).chain(inner).chain([end(to, "to")]).collect();
        for (i, s) in sections.iter_mut().enumerate() {
            s.id = Text::from(format!("s{}", i + 1));
        }
        RunShape { sections, ..self.clone() }
    }
}
