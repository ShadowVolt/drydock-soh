// SPDX-License-Identifier: MIT
//! Where a thing goes when it is put on a surface: geometry alone, on points and triangles in the ship (the I2 plan's Task 1; the rules are
//! Drydock's own, none is the game's).
//!
//! The base is the side of the thing's box toward the surface, and it lies on the surface, moved along the surface's normal. The turn comes
//! from the room: on a floor or under a ceiling the heading about the room's up stays, on a wall the thing's up stays the room's. A
//! triangle's own direction in its plane is never used, since nobody can tell what it is. Where something rises under a part of the base (a
//! step, a rug, the next facet of a round floor) the highest place holds, so nothing sinks in.

use super::extent::turned;
use super::solids::clipped;
use crate::build::path_frames::col;
use crate::model::mat4::{identity, Mat4};
use crate::vec3::{add, add_scaled, box_of, cross, dot, length, scale, sub, unit_across, Bounds, Vec3};

pub type Tri = [Vec3; 3];

/// What rises this far or less over a floor is something to stand on (a step, a dais); what is taller stands beside. Less on a wall or a
/// ceiling, where only trim is flat enough to be a base.
pub const STEP_FT: f64 = 1.5;
pub const TRIM_FT: f64 = 0.5;
/// How near a face has to be to the lowest place of a thing for the thing to stand on it.
const SITS_FT: f64 = 0.005;
/// How far in from its border a base is tried: what only touches it isn't under it.
const BORDER_FT: f64 = 0.005;
/// A slope up to 45 degrees is a floor, or a ceiling.
const FLAT: f64 = std::f64::consts::FRAC_1_SQRT_2;

/// A place on a surface, and the way the surface faces there.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Spot {
    pub at: Vec3,
    pub normal: Vec3,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Floor,
    Wall,
    Ceiling,
}

pub fn kind_of(normal: &Vec3, up: &Vec3) -> Kind {
    match dot(normal, up) {
        x if x > FLAT => Kind::Floor,
        x if x < -FLAT => Kind::Ceiling,
        _ => Kind::Wall,
    }
}

/// A thing to be put somewhere, as it stands now.
pub struct Body<'a> {
    pub points: &'a [Vec3],
    pub tris: &'a [Tri],
    /// The room's up where it stands now.
    pub up: Vec3,
    /// The way its back faces, when it has a screen or a station that says so.
    pub back: Option<Vec3>,
    /// The frame it says it stands by, +z out of its base; its box is not asked then.
    pub foot: Option<Mat4>,
}

pub struct Rest {
    /// Ship to ship: a turn and a move.
    pub matrix: Mat4,
    /// How far over the place its base is, for what rises beside that.
    pub gap_ft: f64,
}

/// Numbers that are 0, 1 or -1 but for rounding, exactly that: a square turn stays one.
fn tidy(mut m: Mat4) -> Mat4 {
    for (_, x) in m.iter_mut().enumerate().filter(|(i, _)| i % 4 != 3) {
        let whole = x.round();
        if (*x - whole).abs() < 1e-12 {
            *x = whole + 0.0;
        }
    }
    m
}

fn unit(v: &Vec3) -> Option<Vec3> {
    let l = length(v);
    (l > 1e-9).then(|| scale(v, 1.0 / l))
}

/// What of a direction lies in the plane square to `n`.
pub fn level(v: &Vec3, n: &Vec3) -> Option<Vec3> {
    unit(&add_scaled(v, n, -dot(v, n)))
}

/// Three axes with `z`, and x as near `x` as that allows.
pub fn axes(z: &Vec3, x: &Vec3) -> [Vec3; 3] {
    let x = level(x, z).unwrap_or_else(|| unit_across(z));
    [x, cross(z, &x), *z]
}

/// The turn that takes three axes to three others.
pub(super) fn turn_from(a: &[Vec3; 3], b: &[Vec3; 3]) -> Mat4 {
    let mut m = identity();
    for i in 0..3 {
        for j in 0..3 {
            m[4 * i + j] = (0..3).map(|k| b[k][i] * a[k][j]).sum();
        }
    }
    tidy(m)
}

/// The least turn that takes one direction to another.
pub(super) fn least_turn(a: &Vec3, b: &Vec3) -> Mat4 {
    if dot(a, b) > 1.0 - 1e-14 {
        return identity();
    }
    let about = unit(&cross(a, b)).unwrap_or_else(|| unit_across(a));
    turn_from(&axes(a, &about), &axes(b, &about))
}

/// The way a triangle faces, and its area; None for one of no size. The game stores them clockwise as one looks at their front
/// (geometry/rasterise.rs `tri_normal`), so it is the other way from a right hand's.
pub fn face_of(t: &Tri) -> Option<(Vec3, f64)> {
    let n = cross(&sub(&t[2], &t[0]), &sub(&t[1], &t[0]));
    let l = length(&n);
    (l > 1e-9).then(|| (scale(&n, 1.0 / l), l / 2.0))
}

/// A thing's own up. It is the room's, unless the thing stands on a slope now: then it is square to the flat side it stands by, or it would
/// keep that lean wherever it went next. A side it stands by holds up everything else and spans a good part of it, so four feet count and
/// one facet of a ball doesn't.
fn own_up(b: &Body, hangs: bool) -> Vec3 {
    let down = if hangs { b.up } else { scale(&b.up, -1.0) };
    let mut ways: Vec<(Vec3, Vec<Vec3>)> = vec![];
    for t in b.tris {
        let Some((n, _)) = face_of(t).filter(|(n, _)| dot(n, &down) > FLAT) else { continue };
        match ways.iter().position(|w| dot(&w.0, &n) > 1.0 - 1e-7) {
            Some(i) => ways[i].1.extend(t),
            None if ways.len() < 256 => ways.push((n, t.to_vec())),
            None => {}
        }
    }
    ways.sort_by(|a, b| dot(&b.0, &down).total_cmp(&dot(&a.0, &down)));
    for (n, corners) in &ways {
        let far = b.points.iter().map(|p| dot(p, n)).fold(f64::NEG_INFINITY, f64::max);
        let on: Vec<Vec3> = corners.iter().filter(|p| dot(p, n) > far - SITS_FT).copied().collect();
        if on.is_empty() {
            continue;
        }
        if dot(n, &down) > 1.0 - 1e-6 {
            return b.up;
        }
        let e = axes(n, &unit_across(n));
        let span = |l: &[Vec3], k: usize| l.iter().map(|p| dot(p, &e[k])).fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], x| [a.min(x), b.max(x)]);
        let wide = |k: usize| {
            let ([a, b], [c, d]) = (span(&on, k), span(b.points, k));
            b - a >= 0.4 * (d - c)
        };
        if wide(0) && wide(1) {
            return if hangs { *n } else { scale(n, -1.0) };
        }
    }
    b.up
}

/// The way a thing's sides face, square to its up `o`: its back when it has one (true), else the side with the most surface.
fn front(b: &Body, o: &Vec3) -> (Vec3, bool) {
    if let Some(x) = b.back.filter(|x| length(&add_scaled(x, o, -dot(x, o))) > 0.3).and_then(|x| level(&x, o)) {
        return (x, true);
    }
    let mut sides: Vec<(Vec3, f64)> = vec![];
    for t in b.tris {
        let Some((n, area)) = face_of(t).filter(|(n, _)| dot(n, o).abs() < 0.2) else { continue };
        let Some(h) = level(&n, o) else { continue };
        // The four sides of a box are one way of being turned.
        let same = |s: &Vec3| dot(s, &h).abs() > 0.99996 || dot(s, &h).abs() < 0.009;
        match sides.iter().position(|s| same(&s.0)) {
            Some(i) => sides[i].1 += area,
            None if sides.len() < 256 => sides.push((h, area)),
            None => {}
        }
    }
    let best = sides.iter().fold(None, |a: Option<&(Vec3, f64)>, s| if a.is_none_or(|a| s.1 > a.1 * (1.0 + 1e-9)) { Some(s) } else { a });
    (best.map_or_else(|| unit_across(o), |s| s.0), false)
}

/// A direction carried onto a slope whose own up is `on`, its heading about `up` kept.
fn heading(v: &Vec3, up: &Vec3, on: &Vec3) -> Vec3 {
    let h = level(v, up).unwrap_or(*v);
    let steep = dot(up, on);
    if steep.abs() < 1e-6 { h } else { add_scaled(&h, up, -dot(&h, on) / steep) }
}

/// The turn a thing takes on a surface, and which way the box round its base lies then.
fn turn_onto(b: &Body, normal: &Vec3, up: &Vec3) -> (Mat4, Vec3) {
    let kind = kind_of(normal, up);
    // From one room's up to another's first, so that a heading means the same in both.
    let carry = least_turn(&b.up, up);
    let wall_up = level(up, normal).unwrap_or_else(|| unit_across(normal));
    let (from, to, lies) = if let Some(f) = &b.foot {
        let (z, y) = (turned(&carry, &col(f, 2)), turned(&carry, &col(f, 1)));
        let y_to = if kind == Kind::Wall { wall_up } else { heading(&y, up, normal) };
        (axes(&z, &y), axes(normal, &y_to), y_to)
    } else {
        let own = own_up(b, kind == Kind::Ceiling);
        let (f, is_back) = front(b, &own);
        let (o, f) = (turned(&carry, &own), turned(&carry, &f));
        if kind == Kind::Wall {
            let into = scale(normal, -1.0);
            let g = cross(&o, &f);
            let sides = [f, scale(&f, -1.0), g, scale(&g, -1.0)];
            let side = if is_back { f } else { sides.into_iter().fold(f, |a, s| if dot(&s, &into) > dot(&a, &into) + 1e-9 { s } else { a }) };
            (axes(&o, &side), axes(&wall_up, &into), wall_up)
        } else {
            let on = if kind == Kind::Floor { *normal } else { scale(normal, -1.0) };
            let f_to = heading(&f, up, &on);
            (axes(&o, &f), axes(&on, &f_to), f_to)
        }
    };
    let turn = turn_from(&from, &to);
    (tidy(crate::model::mat4::multiply(&turn, &carry)), lies)
}

/// How high what faces up reaches under a base from `lo` to `hi`, in the surface's own frame, z out of it; None when nothing does.
/// Anything that goes on past `most_ft` stands beside.
pub fn highest_under(tris: &[Tri], lo: [f64; 2], hi: [f64; 2], most_ft: f64) -> Option<f64> {
    let mut best: Option<f64> = None;
    for t in tris {
        if !face_of(t).is_some_and(|(n, _)| n[2] > 0.1) || t.iter().all(|p| p[2] <= best.unwrap_or(f64::NEG_INFINITY)) {
            continue;
        }
        let mut poly = t.to_vec();
        for k in 0..2 {
            poly = clipped(&clipped(&poly, k, lo[k] + BORDER_FT, true), k, hi[k] - BORDER_FT, false);
        }
        let top = poly.iter().map(|p| p[2]).fold(f64::NEG_INFINITY, f64::max);
        if poly.len() > 2 && top <= most_ft && best.is_none_or(|b| top > b) {
            best = Some(top);
        }
    }
    best
}

/// Where a thing goes on a spot of a surface: the middle of its base there, on the highest of what is under the base. `up` is the room's up
/// there; `keep_turn` moves the thing and turns nothing. `round` gives the triangles that meet a box in the ship, the thing's own left
/// out. None for a thing without a point.
pub fn rest(b: &Body, on: &Spot, up: &Vec3, keep_turn: bool, round: &dyn Fn(&Bounds) -> Vec<Tri>) -> Option<Rest> {
    let (turn, lies) = if keep_turn { (identity(), front(b, &b.up).0) } else { turn_onto(b, &on.normal, up) };
    let e = axes(&on.normal, &lies);
    let flat = |p: &Vec3| -> Vec3 { e.map(|a| dot(&a, p)) };
    let tall = |p: &Vec3| -> Vec3 { std::array::from_fn(|k| e[0][k] * p[0] + e[1][k] * p[1] + e[2][k] * p[2]) };
    let own: Vec<Vec3> = b.points.iter().map(|p| flat(&turned(&turn, p))).collect();
    let size = box_of(&own)?;
    let base = match &b.foot {
        Some(f) => flat(&turned(&turn, &col(f, 3))),
        None => [(size.min[0] + size.max[0]) / 2.0, (size.min[1] + size.max[1]) / 2.0, size.min[2]],
    };
    let (lo, hi) = ([size.min[0] - base[0], size.min[1] - base[1]], [size.max[0] - base[0], size.max[1] - base[1]]);
    let most = if kind_of(&on.normal, up) == Kind::Floor { STEP_FT } else { TRIM_FT };
    let corners: Vec<Vec3> = (0..8).map(|i| add(&on.at, &tall(&[if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { -0.05 } else { most }]))).collect();
    let near: Vec<Tri> = round(&box_of(&corners)?).iter().map(|t| t.map(|p| flat(&sub(&p, &on.at)))).collect();
    let gap_ft = highest_under(&near, lo, hi, most).map_or(0.0, |x| if x > 1e-9 { x } else { 0.0 });
    let to = sub(&add_scaled(&on.at, &on.normal, gap_ft), &tall(&base));
    let mut matrix = turn;
    (0..3).for_each(|k| matrix[4 * k + 3] = to[k]);
    Some(Rest { matrix, gap_ft })
}

/// Where a line from a place first meets some triangles, from either side; when it meets none that way, the nearest behind.
pub fn hit(tris: &[Tri], from: &Vec3, way: &Vec3) -> Option<Spot> {
    let mut best: Option<(f64, Spot)> = None;
    for t in tris {
        let Some((n, area)) = face_of(t) else { continue };
        let along = dot(&n, way);
        if along.abs() < 1e-9 {
            continue;
        }
        let far = dot(&n, &sub(&t[0], from)) / along;
        let at = add_scaled(from, way, far);
        // On its border counts, or a line through a seam would miss both.
        let inside = (0..3).all(|k| dot(&n, &cross(&sub(&at, &t[k]), &sub(&t[(k + 1) % 3], &t[k]))) >= -1e-9 * (1.0 + area));
        let nearer = |b: f64| if (far >= 0.0) == (b >= 0.0) { far.abs() < b.abs() } else { far >= 0.0 };
        if inside && best.is_none_or(|b| nearer(b.0)) {
            best = Some((far, Spot { at, normal: n }));
        }
    }
    best.map(|b| b.1)
}

/// The place on some triangles nearest a point.
pub fn nearest(tris: &[Tri], p: &Vec3) -> Option<Spot> {
    let mut best: Option<(f64, Spot)> = None;
    for t in tris {
        let Some((normal, _)) = face_of(t) else { continue };
        let at = crate::build::hull::kernel::closest_on_tri(p, t);
        let far = length(&sub(&at, p));
        if best.is_none_or(|b| far < b.0 - 1e-9) {
            best = Some((far, Spot { at, normal }));
        }
    }
    best.map(|b| b.1)
}
