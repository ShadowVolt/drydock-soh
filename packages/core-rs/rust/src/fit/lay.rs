// SPDX-License-Identifier: MIT
//! How a reference picture lies in the ship: the one place that turns its pixels into the ship's coordinates and back. Fitting a ship by its place (reference.rs), a
//! reference beside the ship and a place marked on it (render/beside/), and a reference's outline in a section (render/section/) all ask here.
//!
//! A picture is centered on `origin`, its right along `u` and its up along `v`, `width_ft` wide and as tall as its pixels make it. Its top left corner is pixel (0, 0), and
//! pixel n covers n to n + 1, as geometry/picture.rs has it.

use crate::format::errors::SohError;
use crate::geometry::picture::picture_size;
use crate::js::jsmath::hypot3;
use crate::render::cameras::CustomView;
use crate::vec3::{add_scaled, cross, dot, sub, Vec2, Vec3};
use std::sync::Arc;

/// A reference picture with its place in the ship, as the companion's ReferencePlane has it.
#[derive(Clone)]
pub struct LaidPicture {
    /// A PNG or JPEG.
    pub png: Arc<[u8]>,
    pub origin: Vec3,
    pub u: Vec3,
    pub v: Vec3,
    pub width_ft: f64,
    /// What an answer calls it: 'ref-1'.
    pub name: String,
}

/// Where a picture lies, with its size in pixels.
#[derive(Clone, Debug)]
pub struct Lay {
    pub origin: Vec3,
    pub u: Vec3,
    pub v: Vec3,
    /// u × v: toward who looks at the picture's front.
    pub normal: Vec3,
    pub px: Vec2,
    pub ft_per_px: f64,
}

/// How far an eye stands from a picture it looks at square on, feet: past any ship.
const EYE_FT: f64 = 10_000.0;

impl Lay {
    /// Refused when the picture can't be read, when u and v aren't of length 1 and square to each other, or when it has no width.
    pub fn of(p: &LaidPicture) -> Result<Lay, SohError> {
        let refuse = |why: &str| Err(SohError::new(format!("{}: {why}", p.name)));
        let off = |a: &Vec3| (hypot3(a[0], a[1], a[2]) - 1.0).abs() > 1e-6;
        if !p.origin.iter().chain(&p.u).chain(&p.v).all(|x| x.is_finite()) || off(&p.u) || off(&p.v) || dot(&p.u, &p.v).abs() > 1e-6 {
            return refuse("its place needs an origin, and u and v of length 1 and square to each other");
        }
        if !(p.width_ft.is_finite() && p.width_ft > 0.0) {
            return refuse("its width is a number of feet above 0");
        }
        let px = picture_size(&p.png).map_err(|e| SohError::new(format!("{}: {}", p.name, e.message)))?;
        Ok(Lay { origin: p.origin, u: p.u, v: p.v, normal: cross(&p.u, &p.v), px, ft_per_px: p.width_ft / px[0] })
    }

    /// The ship's point at a place on the picture, in pixels.
    pub fn to_ship(&self, px: &Vec2) -> Vec3 {
        let right = add_scaled(&self.origin, &self.u, (px[0] - self.px[0] / 2.0) * self.ft_per_px);
        add_scaled(&right, &self.v, (self.px[1] / 2.0 - px[1]) * self.ft_per_px)
    }

    /// Where a point of the ship is on the picture, in pixels, seen square to it: it may lie outside the picture.
    pub fn to_picture(&self, p: &Vec3) -> Vec2 {
        let d = sub(p, &self.origin);
        [self.px[0] / 2.0 + dot(&d, &self.u) / self.ft_per_px, self.px[1] / 2.0 - dot(&d, &self.v) / self.ft_per_px]
    }

    /// Whether a place in pixels is on the picture.
    pub fn holds(&self, px: &Vec2) -> bool {
        (0.0..=self.px[0]).contains(&px[0]) && (0.0..=self.px[1]).contains(&px[1])
    }

    /// The camera that sees the ship as the picture shows it, without perspective: its picture is square and holds the whole reference, whose center is its own.
    pub fn camera(&self) -> CustomView {
        let side = if self.px[0] > self.px[1] { self.px[0] } else { self.px[1] };
        CustomView { eye: add_scaled(&self.origin, &self.normal, EYE_FT), target: self.origin, up: Some(self.v), fov_deg: None, ortho_height: Some(side * self.ft_per_px) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lay() -> Lay {
        // Seen from starboard, nose to the right: 200 x 100 pixels, half a foot each.
        Lay { origin: [0.0, 10.0, 5.0], u: [0.0, 1.0, 0.0], v: [0.0, 0.0, 1.0], normal: [1.0, 0.0, 0.0], px: [200.0, 100.0], ft_per_px: 0.5 }
    }

    #[test]
    fn a_place_goes_to_the_ship_and_back() {
        assert_eq!(lay().to_ship(&[0.0, 0.0]), [0.0, -40.0, 30.0]);
        assert_eq!(lay().to_ship(&[200.0, 100.0]), [0.0, 60.0, -20.0]);
        assert_eq!(lay().to_picture(&[7.0, 60.0, -20.0]), [200.0, 100.0]);
        assert!(lay().holds(&[200.0, 0.0]) && !lay().holds(&[200.1, 0.0]));
    }

    #[test]
    fn its_camera_looks_at_its_front_and_shows_all_of_it() {
        let c = lay().camera();
        assert_eq!((c.eye, c.target, c.up, c.ortho_height), ([10_000.0, 10.0, 5.0], [0.0, 10.0, 5.0], Some([0.0, 0.0, 1.0]), Some(100.0)));
    }
}
