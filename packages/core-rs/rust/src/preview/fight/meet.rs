// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! What a line meets first: a ship's bubble or a ship. It is the one question of all that is fired: a beam asks it once, what flies at each of its ticks, a burst thirteen times (blast.rs). Cites are OpenShoresMain@063e763
//! src/lib/.
//!
//! **Exact, and it has to be.** A line that begins on a plane meets it there, wherever the triangle is, and one that ends on a plane doesn't (AuScTri::SightP, math/auscface.cpp:567-612). Blasts live by that, so the
//! lines go through `asks.rs Seen`, which has the game's own test, and not through geometry/ray_index.rs, which hasn't.

use super::hurt::{side_of, Hurt, Sides};
use crate::checks::report::ShipReport;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::preview::asks::Hit;
use crate::preview::works::Side;
use crate::vec3::{add_scaled, distance2_to_segment, dot, scale, sub, Vec3};

/// The ellipsoid of a ship's shield: its middle and radii. **The radii are the ship's whole length, width and height,** so it stands half of each off the hull (ShieldRadii, DesignCenterOffset,
/// atom/entities/vehicles/dasc.cpp:11383-11390, :4802-4809).
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Bubble {
    pub middle: Vec3,
    pub radii: Vec3,
}

impl Bubble {
    pub fn of(r: &ShipReport) -> Bubble {
        let Some(b) = &r.hull_extents else { return Bubble::default() };
        Bubble { middle: scale(&crate::vec3::add(&b.min, &b.max), 0.5), radii: sub(&b.max, &b.min) }
    }
    fn squeezed(&self, p: &Vec3) -> Vec3 {
        let v = sub(p, &self.middle);
        [v[0] / self.radii[0], v[1] / self.radii[1], v[2] / self.radii[2]]
    }
    /// InEllipsoid (math/aupoint.cpp:708-717): on it is in it.
    pub fn holds(&self, p: &Vec3) -> bool {
        if self.radii.iter().any(|r| *r <= 0.0) {
            return false;
        }
        let v = self.squeezed(p);
        dot(&v, &v) <= 1.0
    }
    /// Where a line first goes through it (IntersectEllipsoid, :742-770, by AuSphere::Intersect, math/ausphere.h:50-120, with a sphere of 1 about nothing).
    pub fn met(&self, from: &Vec3, to: &Vec3) -> Option<Vec3> {
        let (a, b) = (self.squeezed(from), self.squeezed(to));
        let way = sub(&b, &a);
        let (aa, bb, cc) = (dot(&way, &way), 2.0 * dot(&way, &a), dot(&a, &a) - 1.0);
        let under = bb * bb - 4.0 * aa * cc;
        let at = if crate::geometry::rasterise::fuzzy_zero(under) {
            Some(-bb / (2.0 * aa))
        } else if under > 0.0 {
            let root = under.sqrt();
            // The nearer of the two that is on the line: with one end inside there is one alone.
            [(-bb - root) / (2.0 * aa), (-bb + root) / (2.0 * aa)].into_iter().find(|u| (0.0..=1.0).contains(u))
        } else {
            None
        };
        let p = add_scaled(&a, &way, at.filter(|u| (0.0..=1.0).contains(u))?);
        Some([0, 1, 2].map(|k| p[k] * self.radii[k] + self.middle[k]))
    }
}

/// What of a ship a line met.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum On {
    /// Its bubble, on this side.
    Side(Side),
    /// The ship itself: this part.
    Part(PartId),
}

/// Where, in that ship's own frame.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Met {
    pub at: Vec3,
    pub on: On,
}

/// What of a ship's shape a line asks first.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Shape {
    pub bubble: Bubble,
    /// RoughHullRadius, from the ship's origin.
    pub radius_ft: f64,
}

impl Shape {
    pub fn of(r: &ShipReport, hurt: &Hurt) -> Shape {
        Shape { bubble: Bubble::of(r), radius_ft: hurt.of.radius_ft }
    }
}

/// DaSc::SightTarget for one ship (dasc.cpp:11345-11376, with SightTargetDetails, :11417-11462), in its own frame: a rough look, then the bubble, then the ship.
///
/// The bubble is met from outside alone, so that shots get out; and only where its side holds. Through a side that is down a line goes on to the hull. `sides`: None while the shields aren't up and working. `hull`: the
/// first face between two places.
pub fn met(shape: &Shape, sides: Option<&Sides>, from: &Vec3, to: &Vec3, hull: impl FnOnce(&Vec3, &Vec3) -> Result<Option<Hit>, SohError>) -> Result<Option<Met>, SohError> {
    let far = |p: &Vec3, ft: f64| distance2_to_segment(p, from, to).sqrt() > ft;
    if let Some(s) = sides.filter(|s| s.any_holds()) {
        let b = &shape.bubble;
        if far(&b.middle, shape.radius_ft * 2.0) {
            return Ok(None);
        }
        if !b.holds(from) {
            if let Some(at) = b.met(from, to) {
                let side = side_of(&at, &b.middle);
                if s.holds(side) {
                    return Ok(Some(Met { at, on: On::Side(side) }));
                }
            }
        }
    } else if far(&[0.0; 3], shape.radius_ft) {
        return Ok(None);
    }
    Ok(hull(from, to)?.and_then(|h| Some(Met { at: h.at, on: On::Part(h.part?) })))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 200 ft long, 100 wide, 40 high, its middle 20 ft ahead of the origin.
    fn shape() -> Shape {
        Shape { bubble: Bubble { middle: [0.0, 20.0, 0.0], radii: [100.0, 200.0, 40.0] }, radius_ft: 135.0 }
    }

    fn at_the_hull(_: &Vec3, _: &Vec3) -> Result<Option<Hit>, SohError> {
        Ok(Some(Hit { at: [50.0, 20.0, 0.0], normal: [1.0, 0.0, 0.0], part: Some(PartId(7)) }))
    }

    #[test]
    fn a_shot_from_starboard_stops_at_the_bubble_until_that_side_is_down() {
        let mut s = Sides { charge: [100.0; 6], down: [0; 6] };
        let ask = |s: &Sides, from: [f64; 3], to: [f64; 3]| met(&shape(), Some(s), &from, &to, at_the_hull).unwrap();
        let hit = ask(&s, [900.0, 20.0, 0.0], [0.0, 20.0, 0.0]).unwrap();
        assert!(hit.on == On::Side(Side::Right) && (hit.at[0] - 100.0).abs() < 1e-9);
        // From inside it isn't there.
        assert_eq!(ask(&s, [90.0, 20.0, 0.0], [0.0, 20.0, 0.0]).unwrap().on, On::Part(PartId(7)));
        s.charge[Side::Right as usize] = 0.0;
        assert_eq!(ask(&s, [900.0, 20.0, 0.0], [0.0, 20.0, 0.0]).unwrap().on, On::Part(PartId(7)));
        // Past it.
        assert_eq!(ask(&s, [900.0, 20.0, 0.0], [900.0, 900.0, 0.0]), None);
    }
}
