// SPDX-License-Identifier: MIT
//! What the tools ask of an area's true surface beyond a place on it (`skin::Surface`): the place nearest to a point, and the inner points that let a new area lie on an old
//! one.
//!
//! **Places here are `u`, `v` as in `skin::FaceOf`,** but on a cone's side, whose tip is all one place: there they lie in the triangle (0, 0), (1, 0), (1/2, 1), so that every
//! place has one pair of numbers and lines to the tip are straight. `named` gives those of `FaceOf`.

use super::cubic::weights;
use super::net::Net;
use super::patch::{AreaKind, Surfaces};
use super::skin;
use crate::format::errors::SohError;
use crate::vec3::{add, add_scaled, distance, dot, length, scale, sub, Vec2, Vec3};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Shape {
    Four,
    /// A cone's side: its bent side runs along `u`.
    Tip,
    /// Without four sides, in one plane, by feet.
    Plane,
}

pub struct Surface {
    on: skin::Surface,
    shape: Shape,
    pub flat: bool,
}

impl Surface {
    pub fn of(net: &Net, area: u32) -> Result<Surface, SohError> {
        Surface::one(&Surfaces::of(net), area)
    }

    /// The same for whoever asks for several areas of a net.
    pub fn one(all: &Surfaces, area: u32) -> Result<Surface, SohError> {
        let on = all.one(area)?;
        let own = all.own(area);
        let shape = match &own.sides[..] {
            [_, _, third, _] if third.lines.is_empty() => Shape::Tip,
            [_, _, _, _] => Shape::Four,
            _ => Shape::Plane,
        };
        Ok(Surface { on, shape, flat: all.kind(area) == AreaKind::Flat })
    }

    pub fn is_plane(&self) -> bool {
        self.shape == Shape::Plane
    }

    /// Whether it is a cone's side.
    pub fn has_tip(&self) -> bool {
        self.shape == Shape::Tip
    }

    /// The numbers of `FaceOf` for a place. At a cone's tip `u` is in the middle.
    pub fn named(&self, [x, y]: Vec2) -> Vec2 {
        match self.shape {
            Shape::Tip if 1.0 - y > 1e-12 => [(x - y / 2.0) / (1.0 - y), y],
            Shape::Tip => [0.5, y],
            _ => [x, y],
        }
    }

    /// The place for the numbers of `FaceOf`.
    pub fn place(&self, [u, v]: Vec2) -> Vec2 {
        if self.shape == Shape::Tip { [u * (1.0 - v) + v / 2.0, v] } else { [u, v] }
    }

    pub fn at(&self, at: Vec2) -> Vec3 {
        self.on.spot(self.named(at)).at
    }

    /// The way it faces at a place.
    pub fn normal(&self, at: Vec2) -> Vec3 {
        self.on.spot(self.named(at)).normal
    }

    /// The two ways along a place's numbers.
    fn ways(&self, [x, y]: Vec2) -> [Vec3; 2] {
        const BY: f64 = 1e-5;
        let along = |a: Vec2, b: Vec2| scale(&sub(&self.at(b), &self.at(a)), 0.5 / BY);
        [along([x - BY, y], [x + BY, y]), along([x, y - BY], [x, y + BY])]
    }

    /// The place on it nearest to `p`, looked for from `near` on. It may lie past the rim.
    pub fn nearest(&self, p: &Vec3, near: Vec2) -> Vec2 {
        let mut at = near;
        for _ in 0..16 {
            let d = sub(p, &self.at(at));
            let [a, b] = self.ways(at);
            let (aa, ab, bb) = (dot(&a, &a), dot(&a, &b), dot(&b, &b));
            let by = aa * bb - ab * ab;
            if by.is_nan() || by <= 1e-12 * aa * bb {
                break;
            }
            let (x, y) = (dot(&d, &a), dot(&d, &b));
            let go = [(bb * x - ab * y) / by, (aa * y - ab * x) / by];
            at = [at[0] + go[0], at[1] + go[1]];
            if go[0].abs() + go[1].abs() < 1e-13 {
                break;
            }
        }
        // Lost: the surface folds or ends there.
        let there = at.iter().all(|x| x.is_finite() && (self.is_plane() || (-2.0..=3.0).contains(x)));
        if there && distance(&self.at(at), p) <= distance(&self.at(near), p) { at } else { near }
    }

    /// The same without a guess.
    pub fn found(&self, p: &Vec3) -> Vec2 {
        if self.is_plane() {
            return self.nearest(p, [0.0; 2]);
        }
        let mut best = (f64::INFINITY, [0.5; 2]);
        for i in 0..=6 {
            for j in 0..=6 {
                let at = self.place([f64::from(i) / 6.0, f64::from(j) / 6.0]);
                let far = distance(&self.at(at), p);
                if far < best.0 {
                    best = (far, at);
                }
            }
        }
        self.nearest(p, best.1)
    }
}

/// The inner points that an area needs to lie on `to`, which gives a place for each `u`, `v` of the area: those it has, and as much as is missing. Those it has for one without
/// four sides, and where nothing more than `least` is missing.
pub fn inner_for(all: &Surfaces, area: u32, to: &dyn Fn(Vec2) -> Vec3, least: f64) -> Result<Option<[Vec3; 4]>, SohError> {
    const N: usize = 4;
    let has = all.net.area(area).and_then(|a| a.inner);
    let now = Surface::one(all, area)?;
    if now.shape != Shape::Four {
        return Ok(has);
    }
    let at: [f64; N] = std::array::from_fn(|k| (k + 1) as f64 / (N + 1) as f64);
    // The two inner weights of a cubic at those places, and what takes places back to the points: least squares, each way by itself.
    let w: [[f64; 2]; N] = at.map(|t| {
        let w = weights(t);
        [w[1], w[2]]
    });
    let sum = |i: usize, j: usize| w.iter().map(|x| x[i] * x[j]).sum::<f64>();
    let (aa, ab, bb) = (sum(0, 0), sum(0, 1), sum(1, 1));
    let by = aa * bb - ab * ab;
    let back: [[f64; N]; 2] = [std::array::from_fn(|k| (bb * w[k][0] - ab * w[k][1]) / by), std::array::from_fn(|k| (aa * w[k][1] - ab * w[k][0]) / by)];
    // Within a flat area nothing is to be seen of where its places lie: only what leaves the plane counts.
    let plane = now.flat.then(|| now.normal([0.5; 2]));
    let mut more = [[0.0; 3]; 4];
    for (i, u) in at.iter().enumerate() {
        for (j, v) in at.iter().enumerate() {
            let mut off = sub(&to([*u, *v]), &now.at([*u, *v]));
            if let Some(n) = &plane {
                off = scale(n, dot(&off, n));
            }
            // By the corner that each lies beside.
            for (k, [x, y]) in [[0, 0], [1, 0], [1, 1], [0, 1]].into_iter().enumerate() {
                more[k] = add_scaled(&more[k], &off, back[x][i] * back[y][j]);
            }
        }
    }
    if more.iter().all(|m| length(m) <= least) {
        return Ok(has);
    }
    let sum: [Vec3; 4] = std::array::from_fn(|k| has.map_or(more[k], |h| add(&h[k], &more[k])));
    Ok(sum.iter().any(|m| length(m) > least).then_some(sum))
}
