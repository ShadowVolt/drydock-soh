// SPDX-License-Identifier: MIT
//! The shapes of Add as nets: box 8 points, wedge 6, cylinder two rings of 4, cone a ring of 4 and a tip, sphere 8, capsule four rings of 4, torus 4 rings of 4. Their
//! lines are curved, as those of a new shape are.
//!
//! - **Where the rules alone are round enough** there is nothing but points: four points round a circle make it round to 0.03 % (curve.rs), and between straight sides
//!   a patch follows them exactly. So a cylinder and the sides of a cone have nothing of their own.
//! - **Else the net has handles and inner points of its own:** a sphere's patches would stand out by 6 % by the rules, and are moved until the skin lies on the true
//!   surface (`laid_on`). It is off by less than 0.05 % then, and faces the right way to half a degree.
//! - **A capsule has no point at its ends.** The areas round one would have three sides and bend, and be parted again. Each end is one area, as each side of the sphere is.
//! - **With a number of sides** a cylinder is a prism and a cone a pyramid: as many points a ring, straight lines, and the edges between the sides hard where those meet at
//!   more than 40 degrees, so up to eight sides of a prism. New lines of one are straight too, or a ring pulled out of it would be round.
//! - **A ring's points lie on the axes,** so a width or a height is a number of a point, and the line along the middle of the ship is a line of the body.

use super::net::Net;
use super::patch::patch;
use super::ways::settle_new;
use crate::build::shape_args::three;
use crate::build::shapes::{check_box, check_capsule, check_count, check_positive, check_tube, check_vec3, refused, WedgeSlope, MIN_EDGE_FT, MIN_SEGMENTS};
use crate::companion::body::{BodyArea, BodyDrawing, BodyLine, BodyPoint, BodyPrimitive, PrimitiveKind};
use crate::companion::Axis;
use crate::format::errors::SohError;
use crate::js::jsmath::{acos, cos, sin, tan};
use crate::model::args::js_text;
use crate::model::index::QuickMap;
use crate::vec3::{add, add_scaled, cross, dot, length, scale, sub, unit_recip_or_zero as unit, Vec3};
use crate::wire::Value;
use std::collections::HashMap;
use std::f64::consts::{FRAC_1_SQRT_2, PI, TAU};

/// The kinds, by the names `shapeFaces` has them under.
pub const KINDS: [&str; 7] = ["box", "wedge", "cylinder", "cone", "sphere", "capsule", "torus"];

/// The most flat sides a cylinder or a cone can be told to have.
pub const MOST_SIDES: f64 = 64.0;

/// The net of a shape. `args`: those of the shape of that name in `shapeFaces` (build/shape_args.rs), so that one size makes one shape; how finely a round one is
/// divided there says nothing here. Round primitives (`cylinder`, `cone`, `sphere`, `capsule`, `torus`) take an optional number of sides, 3 to `MOST_SIDES`:
/// without one they are smooth curved nets, and with one they are crisp straight-edged solids.
pub fn shape_body(kind: &str, args: &[Value]) -> Result<BodyDrawing, SohError> {
    if !KINDS.contains(&kind) {
        return Err(SohError::new(format!("shapeBody: there is no shape named \"{kind}\"; the shapes are {}", KINDS.join(", "))));
    }
    // Null is an argument left out, as in shapeFaces.
    let at = |i: usize| args.get(i).filter(|v| **v != Value::Null).unwrap_or(&Value::Undef);
    let opt_sides = |what: &str, v: &Value| -> Result<Option<u32>, SohError> {
        match v {
            Value::Undef => Ok(None),
            v => Ok(Some(check_count(what, "the number of sides", v, MIN_SEGMENTS, Some(MOST_SIDES))? as u32)),
        }
    };
    let prim = |k: PrimitiveKind| BodyPrimitive {
        kind: k,
        size_ft: None,
        radius_ft: None,
        height_ft: None,
        ring_radius_ft: None,
        tube_radius_ft: None,
        sides: None,
        axis: None,
        slope: None,
    };
    let make = || -> Result<BodyDrawing, SohError> {
        match kind {
            "box" => {
                let [lo, hi] = corners("can't make a box", at(0), at(1))?;
                let mut b = box_net(&lo, &hi);
                b.primitive = Some(BodyPrimitive {
                    size_ft: Some([hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]]),
                    ..prim(PrimitiveKind::Box)
                });
                Ok(b)
            }
            "wedge" => {
                const WHAT: &str = "can't make a wedge";
                let [lo, hi] = corners(WHAT, at(0), at(1))?;
                let slope = if let Value::Str(s) = at(2) { WedgeSlope::from_name(s) } else { None };
                let Some(slope) = slope else { return refused(WHAT, &format!("the slope must be 'x+', 'x-', 'y+' or 'y-', got {}", js_text(Some(at(2))))) };
                let mut b = wedge_net(&lo, &hi, slope);
                b.primitive = Some(BodyPrimitive {
                    size_ft: Some([hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]]),
                    axis: Some(Axis::Z),
                    slope: Some(slope),
                    ..prim(PrimitiveKind::Wedge)
                });
                Ok(b)
            }
            "cylinder" | "cone" | "capsule" => {
                let what = match kind {
                    "cylinder" => "can't make a cylinder",
                    "cone" => "can't make a cone",
                    _ => "can't make a capsule",
                };
                let (c, r, h) = (check_vec3(what, "the center", three(at(0)).as_ref())?, check_positive(what, "the radius", at(1))?, check_positive(what, "the height", at(2))?);
                let sides = opt_sides(what, at(3))?;
                let mut b = match (kind, sides) {
                    ("capsule", Some(n)) => {
                        check_capsule(what, h, r)?;
                        capsule_sided(&c, r, h, n)?
                    }
                    (_, Some(n)) => flat_sided(&c, r, h, n, kind == "cone")?,
                    ("cylinder", None) => cylinder_net(&c, r, h),
                    ("cone", None) => cone_net(&c, r, h),
                    _ => {
                        check_capsule(what, h, r)?;
                        capsule_net(&c, r, h)?
                    }
                };
                let pk = match kind {
                    "cylinder" => PrimitiveKind::Cylinder,
                    "cone" => PrimitiveKind::Cone,
                    _ => PrimitiveKind::Capsule,
                };
                b.primitive = Some(BodyPrimitive {
                    radius_ft: Some(r),
                    height_ft: Some(h),
                    sides,
                    axis: Some(Axis::Z),
                    ..prim(pk)
                });
                Ok(b)
            }
            "sphere" => {
                const WHAT: &str = "can't make a sphere";
                let (c, r) = (check_vec3(WHAT, "the center", three(at(0)).as_ref())?, check_positive(WHAT, "the radius", at(1))?);
                let sides = opt_sides(WHAT, at(2))?;
                let mut b = match sides {
                    Some(n) => sphere_sided(&c, r, n)?,
                    None => sphere_net(&c, r)?,
                };
                b.primitive = Some(BodyPrimitive {
                    radius_ft: Some(r),
                    sides,
                    axis: Some(Axis::Z),
                    ..prim(PrimitiveKind::Sphere)
                });
                Ok(b)
            }
            _ => {
                const WHAT: &str = "can't make a torus";
                let (c, big_r, r) = (check_vec3(WHAT, "the center", three(at(0)).as_ref())?, check_positive(WHAT, "the ring radius", at(1))?, check_positive(WHAT, "the tube radius", at(2))?);
                check_tube(WHAT, r, big_r)?;
                let sides = opt_sides(WHAT, at(3))?;
                let mut b = match sides {
                    Some(n) => torus_sided(&c, big_r, r, n)?,
                    None => torus_net(&c, big_r, r)?,
                };
                b.primitive = Some(BodyPrimitive {
                    ring_radius_ft: Some(big_r),
                    tube_radius_ft: Some(r),
                    sides,
                    axis: Some(Axis::Z),
                    ..prim(PrimitiveKind::Torus)
                });
                Ok(b)
            }
        }
    };
    let made = make().and_then(|b| {
        // One too small or too large for its points to be told apart.
        Net::of(&b)?;
        Ok(b)
    });
    made.map_err(|e| SohError { message: format!("shapeBody ({kind}): {}", e.message), ..e })
}

fn corners(what: &str, lo: &Value, hi: &Value) -> Result<[Vec3; 2], SohError> {
    let (lo, hi) = (check_vec3(what, "min", three(lo).as_ref())?, check_vec3(what, "max", three(hi).as_ref())?);
    check_box(what, &lo, &hi)?;
    Ok([lo, hi])
}

// ------------------------------------------------------------------ put together

/// A net of these places and rings, each ring by the places' numbers and counterclockwise from outside. Points have the ids 1 and on in the order given, then come the
/// lines in the order the rings meet them, then the areas. `hard`: of a line by its two places, the lower first.
pub(super) fn net_from(places: &[Vec3], rings: &[Vec<u32>], straight: bool, hard: impl Fn(u32, u32) -> bool) -> BodyDrawing {
    let mut b = BodyDrawing::empty();
    for at in places {
        let id = b.new_id();
        b.points.push(BodyPoint { id, at: *at, corner: false });
    }
    let mut there: QuickMap<u64, ()> = QuickMap::default();
    for r in rings {
        for (k, p) in r.iter().enumerate() {
            let q = r[(k + 1) % r.len()];
            let [p, q] = super::net::pair(*p, q);
            if there.insert(u64::from(p) << 32 | u64::from(q), ()).is_none() {
                let id = b.new_id();
                b.lines.push(BodyLine { id, ends: [p + 1, q + 1], straight, hard: hard(p, q), handles: None, held: false, steps: None });
            }
        }
    }
    for r in rings {
        let id = b.new_id();
        b.areas.push(BodyArea { id, ring: r.iter().map(|p| p + 1).collect(), inner: None, turned: false });
    }
    b
}

/// The rings of a box: bottom, top, front (−y), right (+x), back, left. Its places are the bottom's four counterclockwise from above, then the top's.
fn box_rings() -> Vec<Vec<u32>> {
    [[0, 3, 2, 1], [4, 5, 6, 7], [0, 1, 5, 4], [1, 2, 6, 5], [2, 3, 7, 6], [3, 0, 4, 7]].map(|r| r.to_vec()).to_vec()
}

fn box_net(lo: &Vec3, hi: &Vec3) -> BodyDrawing {
    let level = |z: f64| [[lo[0], lo[1], z], [hi[0], lo[1], z], [hi[0], hi[1], z], [lo[0], hi[1], z]];
    net_from(&[level(lo[2]), level(hi[2])].concat(), &box_rings(), false, |_, _| true)
}

fn wedge_net(lo: &Vec3, hi: &Vec3, slope: WedgeSlope) -> BodyDrawing {
    // Seen from the low side toward the tall one: `u` counts that way, and `v` to the left of it.
    let (k, up) = match slope {
        WedgeSlope::PosX => (0, true),
        WedgeSlope::NegX => (0, false),
        WedgeSlope::PosY => (1, true),
        WedgeSlope::NegY => (1, false),
    };
    let pick = |k: usize, high: bool| if high { hi[k] } else { lo[k] };
    let at = |u: bool, v: bool, z: f64| {
        let mut p = [0.0, 0.0, z];
        p[k] = pick(k, u == up);
        // The left of +x is +y, that of +y is −x.
        p[1 - k] = pick(1 - k, v == (up == (k == 0)));
        p
    };
    let places = [at(false, false, lo[2]), at(true, false, lo[2]), at(true, true, lo[2]), at(false, true, lo[2]), at(true, false, hi[2]), at(true, true, hi[2])];
    // The floor, the tall end, the slope, and the two sides.
    let rings = [vec![0, 3, 2, 1], vec![1, 2, 5, 4], vec![0, 4, 5, 3], vec![0, 1, 4], vec![2, 3, 5]];
    net_from(&places, &rings, false, |_, _| true)
}

// ------------------------------------------------------------------ round

/// The way from the axis to a ring's `k`th point.
fn way(k: u32) -> Vec3 {
    // Whole numbers, so that a ring's points lie on the axes to the bit.
    [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]][k as usize % 4]
}

/// Rings of four points about +z through `c`, each at its radius and height.
fn ring_places(c: &Vec3, at: &[[f64; 2]]) -> Vec<Vec3> {
    at.iter().flat_map(|[r, z]| (0..4).map(move |k| add_scaled(&[c[0], c[1], c[2] + z], &way(k), *r))).collect()
}

/// The areas between ring `i` and the one above it.
fn band(i: u32) -> impl Iterator<Item = Vec<u32>> {
    (0..4).map(move |k| {
        let (a, b) = (4 * i + k, 4 * i + (k + 1) % 4);
        vec![a, b, b + 4, a + 4]
    })
}

fn cylinder_net(c: &Vec3, r: f64, h: f64) -> BodyDrawing {
    let rings: Vec<Vec<u32>> = band(0).chain([vec![3, 2, 1, 0], vec![4, 5, 6, 7]]).collect();
    // Hard round both ends.
    net_from(&ring_places(c, &[[r, 0.0], [r, h]]), &rings, false, |p, q| p / 4 == q / 4)
}

fn cone_net(c: &Vec3, r: f64, h: f64) -> BodyDrawing {
    let mut places = ring_places(c, &[[r, 0.0]]);
    places.push([c[0], c[1], c[2] + h]);
    let rings: Vec<Vec<u32>> = (0..4).map(|k| vec![k, (k + 1) % 4, 4]).chain([vec![3, 2, 1, 0]]).collect();
    let mut b = net_from(&places, &rings, false, |_, q| q < 4);
    // Else its lines would run on into each other over the tip and round it.
    b.points[4].corner = true;
    b
}

/// A prism, or with `tip` a pyramid, on a floor of `n` corners.
fn flat_sided(c: &Vec3, r: f64, h: f64, n: u32, tip: bool) -> Result<BodyDrawing, SohError> {
    let out = |k: u32| {
        if (4 * k).is_multiple_of(n) {
            return way(4 * k / n);
        }
        let a = TAU * f64::from(k) / f64::from(n);
        [cos(a), sin(a), 0.0]
    };
    let ring = |z: f64| (0..n).map(move |k| add_scaled(&[c[0], c[1], c[2] + z], &out(k), r));
    let next = |k: u32| (k + 1) % n;
    let mut places: Vec<Vec3> = ring(0.0).collect();
    let mut rings: Vec<Vec<u32>> = vec![(0..n).rev().collect()];
    if tip {
        places.push([c[0], c[1], c[2] + h]);
        rings.extend((0..n).map(|k| vec![k, next(k), n]));
    } else {
        places.extend(ring(h));
        rings.push((n..2 * n).collect());
        rings.extend((0..n).map(|k| vec![k, next(k), n + next(k), n + k]));
    }
    let mut b = net_from(&places, &rings, true, |_, _| true);
    b.plain_lines = true;
    let lines: Vec<u32> = b.lines.iter().map(|l| l.id).collect();
    settle_new(b, &lines)
}

fn sphere_net(c: &Vec3, r: f64) -> Result<BodyDrawing, SohError> {
    let s = r / 3f64.sqrt();
    let mut b = box_net(&c.map(|x| x - s), &c.map(|x| x + s));
    b.lines.iter_mut().for_each(|l| l.hard = false);
    let all: Vec<u32> = b.areas.iter().map(|a| a.id).collect();
    laid_on(b, &all, &|p| from_round(c, r, p))
}

fn capsule_net(c: &Vec3, r: f64, h: f64) -> Result<BodyDrawing, SohError> {
    // The end's corners are halfway from its rim to its pole.
    let (w, up) = (r * FRAC_1_SQRT_2, r * (1.0 - FRAC_1_SQRT_2));
    let long = h - 2.0 * r >= MIN_EDGE_FT;
    let mut rings = vec![[w, up], [r, r]];
    if long {
        rings.push([r, h - r]);
    }
    rings.push([w, h - up]);
    let n = rings.len() as u32;
    let areas: Vec<Vec<u32>> = (0..n - 1).flat_map(band).chain([vec![3, 2, 1, 0], (0..4).map(|k| 4 * (n - 1) + k).collect()]).collect();
    let mut b = net_from(&ring_places(c, &rings), &areas, false, |_, _| false);
    // The middles of the two ends' balls. One that is as long as it is wide has one.
    let middle = |z: f64| [c[0], c[1], c[2] + if z < h / 2.0 { r } else { h - r }];
    let at: HashMap<u32, Vec3> = b.points.iter().map(|p| (p.id, p.at)).collect();
    let ring_of = |id: u32| (id - 1) / 4;
    for l in &mut b.lines {
        let [p, q] = l.ends.map(|p| at[&p]);
        let [i, j] = l.ends.map(ring_of);
        l.handles = match (i == j, i == 0 || j == n - 1) {
            // Round the end's area, and from there to the rim.
            (_, true) => Some(on_a_ball(&middle(if i == 0 { 0.0 } else { h }), &p, &q)),
            // Straight between the ends until somebody pulls at it, and then a curve that goes on into both.
            (false, false) => Some([scale(&sub(&q, &p), 1.0 / 3.0), scale(&sub(&p, &q), 1.0 / 3.0)]),
            // Round the rim the rules do it.
            (true, false) => None,
        };
        l.held = i != j && i != 0 && j != n - 1;
    }
    let straight = 4..if long { 8 } else { 4 };
    let ends: Vec<u32> = b.areas.iter().enumerate().filter(|(i, _)| !straight.contains(i)).map(|(_, a)| a.id).collect();
    laid_on(b, &ends, &|p| from_round(&middle(p[2] - c[2]), r, p))
}

fn torus_net(c: &Vec3, big_r: f64, r: f64) -> Result<BodyDrawing, SohError> {
    // Ring `i` goes round the tube, from its outside over the top.
    let places: Vec<Vec3> = (0..4)
        .flat_map(|i| (0..4).map(move |k| (way(i), [[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [0.0, -1.0]][k])))
        .map(|(out, [x, z])| add(&add_scaled(c, &out, big_r + r * x), &[0.0, 0.0, r * z]))
        .collect();
    let rings: Vec<Vec<u32>> = (0..4).flat_map(|i| (0..4).map(move |k| (4 * i, 4 * ((i + 1) % 4), k, (k + 1) % 4))).map(|(i, j, k, l)| vec![i + k, j + k, j + l, i + l]).collect();
    let b = net_from(&places, &rings, false, |_, _| false);
    let all: Vec<u32> = b.areas.iter().map(|a| a.id).collect();
    laid_on(b, &all, &|p| {
        let out = unit(&[p[0] - c[0], p[1] - c[1], 0.0]);
        from_round(&add_scaled(c, &out, big_r), r, p)
    })
}

/// Unit direction in the XY plane for corner `k` of an `n`-sided ring, exact on the four axes.
fn radial_dir(k: u32, n: u32) -> Vec3 {
    if (4 * k).is_multiple_of(n) {
        return way(4 * k / n);
    }
    let a = TAU * f64::from(k) / f64::from(n);
    [cos(a), sin(a), 0.0]
}

/// Builds a closed straight-edged solid from latitude rings `[radius, z]` between `south` and `north` poles.
fn polar_sided(c: &Vec3, n: u32, south_z: f64, north_z: f64, lat_rings: &[[f64; 2]]) -> Result<BodyDrawing, SohError> {
    let mut places: Vec<Vec3> = Vec::with_capacity(2 + lat_rings.len() * n as usize);
    places.push([c[0], c[1], south_z]);
    for &[rj, zj] in lat_rings {
        for k in 0..n {
            places.push(add_scaled(&[c[0], c[1], zj], &radial_dir(k, n), rj));
        }
    }
    let north = places.len() as u32;
    places.push([c[0], c[1], north_z]);
    let next = |k: u32| (k + 1) % n;
    let ring_count = lat_rings.len() as u32;
    let mut rings: Vec<Vec<u32>> = Vec::new();
    // Bottom fan (CCW seen from outside / below).
    for k in 0..n {
        rings.push(vec![0, 1 + next(k), 1 + k]);
    }
    // Middle quad bands.
    for j in 0..ring_count - 1 {
        let base = 1 + j * n;
        for k in 0..n {
            let (a, b) = (base + k, base + next(k));
            rings.push(vec![a, b, b + n, a + n]);
        }
    }
    // Top fan (CCW seen from outside / above).
    let top_base = 1 + (ring_count - 1) * n;
    for k in 0..n {
        rings.push(vec![top_base + k, top_base + next(k), north]);
    }
    let mut b = net_from(&places, &rings, true, |_, _| true);
    b.plain_lines = true;
    let lines: Vec<u32> = b.lines.iter().map(|l| l.id).collect();
    settle_new(b, &lines)
}

/// Low-poly sphere with `n` sides around +z (`n` in `3..=64`), straight lines.
fn sphere_sided(c: &Vec3, r: f64, n: u32) -> Result<BodyDrawing, SohError> {
    let lat_count = (n / 2).max(2);
    let lat_rings: Vec<[f64; 2]> = (1..lat_count)
        .map(|j| {
            let phi = -PI / 2.0 + PI * f64::from(j) / f64::from(lat_count);
            [r * cos(phi), c[2] + r * sin(phi)]
        })
        .collect();
    polar_sided(c, n, c[2] - r, c[2] + r, &lat_rings)
}

/// Low-poly capsule with `n` sides around +z (`n` in `3..=64`), straight lines.
fn capsule_sided(c: &Vec3, r: f64, h: f64, n: u32) -> Result<BodyDrawing, SohError> {
    let cap_rings = (n / 4).max(1);
    let long = h - 2.0 * r >= MIN_EDGE_FT;
    let mut lat_rings: Vec<[f64; 2]> = Vec::new();
    for j in 1..=cap_rings {
        let phi = -PI / 2.0 + (PI / 2.0) * f64::from(j) / f64::from(cap_rings);
        lat_rings.push([r * cos(phi), c[2] + r + r * sin(phi)]);
    }
    let start_top = if long { 0 } else { 1 };
    for j in start_top..cap_rings {
        let phi = (PI / 2.0) * f64::from(j) / f64::from(cap_rings);
        lat_rings.push([r * cos(phi), c[2] + h - r + r * sin(phi)]);
    }
    polar_sided(c, n, c[2], c[2] + h, &lat_rings)
}

/// Low-poly torus with `n` major and `n` minor sides around +z (`n` in `3..=64`), straight lines.
fn torus_sided(c: &Vec3, big_r: f64, r: f64, n: u32) -> Result<BodyDrawing, SohError> {
    let mut places: Vec<Vec3> = Vec::with_capacity((n * n) as usize);
    for i in 0..n {
        let out = radial_dir(i, n);
        for k in 0..n {
            let b = TAU * f64::from(k) / f64::from(n);
            places.push(add(&add_scaled(c, &out, big_r + r * cos(b)), &[0.0, 0.0, r * sin(b)]));
        }
    }
    let mut rings: Vec<Vec<u32>> = Vec::with_capacity((n * n) as usize);
    for i in 0..n {
        let i0 = i * n;
        let j0 = ((i + 1) % n) * n;
        for k in 0..n {
            let l = (k + 1) % n;
            rings.push(vec![i0 + k, j0 + k, j0 + l, i0 + l]);
        }
    }
    let mut b = net_from(&places, &rings, true, |_, _| true);
    b.plain_lines = true;
    let lines: Vec<u32> = b.lines.iter().map(|l| l.id).collect();
    settle_new(b, &lines)
}

/// How far a place is off a ball, and the way out there.
fn from_round(middle: &Vec3, r: f64, p: &Vec3) -> (f64, Vec3) {
    let out = sub(p, middle);
    (length(&out) - r, unit(&out))
}

/// The handles of the shortest way from `p` to `q` on the ball about `middle` that both lie on.
fn on_a_ball(middle: &Vec3, p: &Vec3, q: &Vec3) -> [Vec3; 2] {
    let (a, b) = (sub(p, middle), sub(q, middle));
    let turn = acos((dot(&a, &b) / (length(&a) * length(&b))).clamp(-1.0, 1.0));
    let k = 4.0 / 3.0 * tan(turn / 4.0);
    let n = unit(&cross(&a, &b));
    [scale(&cross(&n, &a), k), scale(&cross(&b, &n), k)]
}

/// How many places a patch is looked at along each of its ways, without those on its rim; and how often it is moved.
const LOOKS: usize = 7;
const TURNS: usize = 6;

/// `b` with the inner points of these areas moved as little as it takes for their patches to lie on a surface, by least squares over a grid of places. `off` says
/// how far a place is off the surface, and the way out of it there. Which way a patch runs along the surface doesn't matter, so nothing is said of it.
fn laid_on(b: BodyDrawing, areas: &[u32], off: &dyn Fn(&Vec3) -> (f64, Vec3)) -> Result<BodyDrawing, SohError> {
    /// The inner points, in the order of `Net::corners`: row and column.
    const INNER: [[usize; 2]; 4] = [[1, 1], [1, 2], [2, 2], [2, 1]];
    let mut inner: HashMap<u32, [Vec3; 4]> = HashMap::new();
    let net = Net::of(&b)?;
    for area in areas {
        let mut p = patch(&net, *area)?.at;
        let from = INNER.map(|[r, c]| p[r][c]);
        for _ in 0..TURNS {
            let mut m = [[0.0; 13]; 12];
            (0..12).for_each(|k| m[k][k] = 1e-6);
            for i in 1..=LOOKS {
                for j in 1..=LOOKS {
                    let [u, v] = [i, j].map(|i| weights(i as f64 / (LOOKS + 1) as f64));
                    let at = (0..16).fold([0.0; 3], |s, k| add_scaled(&s, &p[k / 4][k % 4], v[k / 4] * u[k % 4]));
                    let (far, out) = off(&at);
                    let row: [f64; 12] = std::array::from_fn(|k| v[INNER[k / 3][0]] * u[INNER[k / 3][1]] * out[k % 3]);
                    for (sums, x) in m.iter_mut().zip(&row) {
                        sums.iter_mut().zip(&row).for_each(|(s, y)| *s += x * y);
                        sums[12] -= x * far;
                    }
                }
            }
            let by = solved(m);
            INNER.iter().enumerate().for_each(|(k, [r, c])| p[*r][*c] = add(&p[*r][*c], &[by[3 * k], by[3 * k + 1], by[3 * k + 2]]));
        }
        inner.insert(*area, std::array::from_fn(|k| sub(&p[INNER[k][0]][INNER[k][1]], &from[k])));
    }
    drop(net);
    let mut b = b;
    b.areas.iter_mut().for_each(|a| a.inner = inner.get(&a.id).copied());
    Ok(b)
}

/// How much of each of its four points a cubic has at `t`.
fn weights(t: f64) -> [f64; 4] {
    let s = 1.0 - t;
    [s * s * s, 3.0 * t * s * s, 3.0 * t * t * s, t * t * t]
}

/// Twelve equations with their right sides, symmetric and with a diagonal above nothing, so that none needs changing places.
fn solved(mut m: [[f64; 13]; 12]) -> [f64; 12] {
    for c in 0..12 {
        for r in (0..12).filter(|r| *r != c) {
            let f = m[r][c] / m[c][c];
            for x in c..13 {
                m[r][x] -= f * m[c][x];
            }
        }
    }
    std::array::from_fn(|k| m[k][12] / m[k][k])
}
