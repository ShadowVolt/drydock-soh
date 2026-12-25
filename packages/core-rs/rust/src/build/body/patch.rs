// SPDX-License-Identifier: MIT
//! The patch of a four-sided area: bicubic, its rim the curves of its four sides (curve.rs). `Surfaces` makes them for a net, each once, and says which way the skin
//! faces along a line.
//!
//! - **Its two numbers:** `u` runs along the area's first side, from its first corner (`Net::corners`), `v` along the last side, from the same corner. Both are 0 to 1.
//! - **Its four inner points,** with a pair of straight sides opposite each other: from those, evenly between what crosses at their ends, so it is exactly straight
//!   across, and flat where all is level. Else the mean of what the two pairs say, then moved as little as possible until the skin faces, at a third and two thirds
//!   of each soft side, where that line says (`Surfaces::line_faces`).
//! - **A side of several lines** is one curve to the patch, by the lines' shares (`Net::shares`), and each point of the skin gets the side's distance from that curve,
//!   fading to nothing at the side across as `1 − 3v² + 2v³`; between two straight sides evenly, or it wouldn't be straight across.
//! - **`BodyArea::inner`** is added at the end: four ways, each to the inner point beside the corner of the same number. What an area is by the rules, and which way it
//!   makes its neighbors face, doesn't hang on it: one area can be held without its neighbors moving.
//! - **An area with three sides, two of them straight,** as a cone's side has, is a patch too: `u` along the bent side in the ring's direction, `v` 0 there and 1 at the
//!   tip, where the side across has no length. It is straight across, from the bent side to the tip.
//!
//! All of it is reckoned where the curves are made, as in curve.rs.

use super::curve::{at as place_on, cut, given, is_plain, made_curve, plain, slopes, turned, way, weights};
use super::net::Net;
use crate::build::hull::fold::{fitted_plane, FACE_FLAT_FT};
use crate::companion::body::BodyLine;
use crate::format::errors::SohError;
use crate::model::index::QuickMap;
use crate::vec3::{add, add_scaled, cross, distance, dot, length, lerp, newell, scale, sub, unit_recip_or_zero as unit, unit_recip_over, Vec3};
use std::cell::RefCell;
use std::rc::Rc;

/// On the diagonal of the equations for the inner points: where two sides want different things, each gives way a little.
const GIVE: f64 = 3e-3;
/// Where a patch has no direction of its own, it is asked this share of the way to its middle.
const ASIDE: f64 = 1e-3;

/// A place on the skin and the way it faces there.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Spot {
    pub at: Vec3,
    pub normal: Vec3,
}

named! {
    /// What an area's lines make it.
    pub enum AreaKind {
        Flat = "flat",
        OneWay = "oneWay",
        Smooth = "smooth",
    }
}

/// Sixteen control points: `at[row][column]`, the columns along `u` and the rows along `v`.
#[derive(Clone, PartialEq, Debug)]
pub struct Patch {
    pub at: [[Vec3; 4]; 4],
}

impl Patch {
    /// The place at `u`, `v`, by the patch alone: what a side of several lines adds is the skin's (`skin::spot_on`).
    pub fn spot(&self, u: f64, v: f64) -> Spot {
        let normal = facing(|u, v| self.reach(u, v), u, v).unwrap_or_else(|| {
            let c = &self.at;
            unit(&newell(&[c[0][0], c[0][1], c[0][2], c[0][3], c[1][3], c[2][3], c[3][3], c[3][2], c[3][1], c[3][0], c[2][0], c[1][0]]))
        });
        Spot { at: self.reach(u, v)[0], normal }
    }

    /// The two patches a cut leaves, exactly the same surface: across at `u = t`, or along at `v = t`.
    pub fn cut(&self, across: bool, t: f64) -> [Patch; 2] {
        let mut out = [self.clone(), self.clone()];
        for i in 0..4 {
            let whole = if across { self.at[i] } else { self.at.map(|row| row[i]) };
            for (part, c) in out.iter_mut().zip(cut(&whole, t)) {
                for (k, p) in c.into_iter().enumerate() {
                    if across {
                        part.at[i][k] = p;
                    } else {
                        part.at[k][i] = p;
                    }
                }
            }
        }
        out
    }

    /// The curve through it along `u` at `v = t`, or along `v` at `u = t`.
    pub(super) fn along(&self, u: bool, t: f64) -> [Vec3; 4] {
        std::array::from_fn(|i| place_on(&if u { self.at.map(|row| row[i]) } else { self.at[i] }, t))
    }

    /// The place, and how it moves for one of `u` and one of `v`.
    fn reach(&self, u: f64, v: f64) -> [Vec3; 3] {
        let (wu, wv, su, sv) = (weights(u), weights(v), slopes(u), slopes(v));
        let mut o = [[0.0; 3]; 3];
        for (r, row) in self.at.iter().enumerate() {
            for (c, p) in row.iter().enumerate() {
                let w = [wv[r] * wu[c], wv[r] * su[c], sv[r] * wu[c]];
                for (o, w) in o.iter_mut().zip(w) {
                    (0..3).for_each(|k| o[k] += w * p[k]);
                }
            }
        }
        o
    }
}

/// The unit way square to a surface at a place, or right beside it where the surface has none there. None where it has none there either.
fn facing(reach: impl Fn(f64, f64) -> [Vec3; 3], u: f64, v: f64) -> Option<Vec3> {
    [(0.0, 0.0), (0.0, ASIDE), (ASIDE, 0.0), (ASIDE, ASIDE)].into_iter().find_map(|(a, b)| {
        let [_, du, dv] = reach(u + (0.5 - u) * a, v + (0.5 - v) * b);
        let (n, a, b) = (cross(&du, &dv), length(&du), length(&dv));
        // At a tip one of the two is nothing but rounding.
        unit_recip_over(&n, length(&n), 1e-6 * a * b).filter(|_| a.min(b) > 1e-7 * a.max(b))
    })
}

/// The patch of an area. Refused for one without four sides, but for a cone's side.
pub fn patch(net: &Net, area: u32) -> Result<Patch, SohError> {
    let all = Surfaces::of(net);
    let Some(p) = all.patch(area) else {
        return Err(SohError::new(format!("face {area} has {} sides, and a patch takes four", net.sides(area).len())));
    };
    let mut out = Patch { at: p.at.map(|row| row.map(|p| net.out(&p))) };
    // Its corners are the net's points, to the bit.
    let own = all.own(area);
    let first = |k: usize| own.sides[k].from.first().map(|p| net.at(*p));
    let corners = [first(0), first(1), first(2).or(first(3)), first(3)];
    for ([r, c], p) in [[0, 0], [0, 3], [3, 3], [3, 0]].into_iter().zip(corners) {
        out.at[r][c] = p.unwrap_or(out.at[r][c]);
    }
    Ok(out)
}

/// What an area is by its lines: in one plane, straight across one way, or neither. One without four sides is flat or it isn't, but for a cone's side.
pub fn kind_of(net: &Net, area: u32) -> AreaKind {
    Surfaces::of(net).kind(area)
}

// ------------------------------------------------------------------ an area by its own lines

/// A side of an area, in the direction of its ring. The one at a cone's tip has no lines.
#[derive(Clone, Debug)]
pub(super) struct Side {
    pub lines: Vec<u32>,
    /// The point at which each of them begins.
    pub from: Vec<u32>,
    pub curves: Vec<[Vec3; 4]>,
    /// Where each begins along the side, and 1 at the end.
    pub shares: Vec<f64>,
    /// All of it as one curve. It leaves its two ends as the side does.
    pub whole: [Vec3; 4],
    pub straight: bool,
}

impl Side {
    fn tip(at: Vec3) -> Side {
        Side { lines: vec![], from: vec![], curves: vec![], shares: vec![0.0, 1.0], whole: [at; 4], straight: true }
    }

    fn of(lines: Vec<u32>, from: Vec<u32>, curves: Vec<[Vec3; 4]>, shares: Vec<f64>) -> Side {
        let (one, last) = (curves[0], curves[curves.len() - 1]);
        let (a, b, n) = (one[0], last[3], curves.len());
        if n == 1 {
            let straight = is_plain(&one);
            return Side { lines, from, curves, shares, whole: one, straight };
        }
        let long: f64 = curves.iter().map(|c| distance(&c[0], &c[3])).sum();
        let near = |i: &usize| distance(&curves[*i][0], &lerp(&a, &b, shares[*i])) <= 1e-9 * long + 1e-9;
        let straight = curves.iter().all(is_plain) && (1..n).all(|i| near(&i));
        // The handles of the first line and the last, as long as they are for the whole side; no longer than it.
        let grown = |h: Vec3, share: f64| {
            let by = (1.0 / share.max(1e-9)).min(long / length(&h).max(1e-12));
            scale(&h, by)
        };
        let whole = if straight { plain(a, b) } else { [a, add(&a, &grown(sub(&one[1], &a), shares[1])), add(&b, &grown(sub(&last[2], &b), 1.0 - shares[n - 1])), b] };
        Side { lines, from, curves, shares, whole, straight }
    }

    /// The line at a share of the side, and the share of the way along it, in the side's direction.
    pub fn place(&self, s: f64) -> (usize, f64) {
        let n = self.curves.len();
        let i = (1..n).find(|i| s < self.shares[*i]).unwrap_or(n.max(1)) - 1;
        (i, (s - self.shares[i]) / (self.shares[i + 1] - self.shares[i]))
    }

    /// How far a side of several lines is from its one curve at a share of it, and how that changes.
    fn off(&self, s: f64) -> [Vec3; 2] {
        let s = s.clamp(0.0, 1.0);
        let (i, t) = self.place(s);
        let by = 1.0 / (self.shares[i + 1] - self.shares[i]);
        [sub(&place_on(&self.curves[i], t), &place_on(&self.whole, s)), sub(&scale(&way(&self.curves[i], t), by), &way(&self.whole, s))]
    }
}

/// What an area is by its own lines, before its neighbors have their say.
#[derive(Clone, Debug)]
pub(super) struct Own {
    /// Four for a patch; the third has no lines at a cone's tip.
    pub sides: Vec<Side>,
    pub kind: AreaKind,
    /// None without four sides.
    pub plain: Option<Patch>,
    /// The way it faces as a whole, where the curves are made.
    pub normal: Vec3,
}

/// Where a share of a side of a patch lies on the patch.
pub(super) fn on_rim(side: usize, s: f64) -> [f64; 2] {
    match side {
        0 => [s, 0.0],
        1 => [1.0, s],
        2 => [1.0 - s, 1.0],
        _ => [0.0, 1.0 - s],
    }
}

/// How much of a side's distance from its curve is left at `x` of the way to the side across, and how that changes.
pub(super) fn fade(x: f64, evenly: bool) -> [f64; 2] {
    let x = x.clamp(0.0, 1.0);
    if evenly { [1.0 - x, -1.0] } else { [1.0 - 3.0 * x * x + 2.0 * x * x * x, 6.0 * x * x - 6.0 * x] }
}

impl Own {
    /// Whether the two sides that cross `u` are straight, so that every line along `v` is; and the same the other way.
    pub fn straight(&self) -> [bool; 2] {
        let both = |a: usize, b: usize| self.plain.is_some() && self.sides[a].straight && self.sides[b].straight;
        [both(1, 3), both(0, 2)]
    }

    /// The place on the true surface, with what sides of several lines add, and how it moves for one of `u` and one of `v`.
    pub fn reach(&self, patch: &Patch, u: f64, v: f64) -> [Vec3; 3] {
        let mut o = patch.reach(u, v);
        let [along_v, along_u] = self.straight();
        // The side, the share of it, its direction, the way to the side across, which of the two numbers runs along it, and whether it fades evenly.
        for (side, s, turn, x, along, evenly) in [(0, u, 1.0, v, 1, along_v), (1, v, 1.0, 1.0 - u, 2, along_u), (2, 1.0 - u, -1.0, 1.0 - v, 1, along_v), (3, 1.0 - v, -1.0, u, 2, along_u)] {
            if self.sides[side].curves.len() < 2 {
                continue;
            }
            let ([p, w], [f, df]) = (self.sides[side].off(s), fade(x, evenly));
            let inward = if side == 0 || side == 3 { 1.0 } else { -1.0 };
            o[0] = add_scaled(&o[0], &p, f);
            o[along] = add_scaled(&o[along], &w, turn * f);
            o[3 - along] = add_scaled(&o[3 - along], &p, df * inward);
        }
        o
    }

    /// The way it faces at a place, by `patch`.
    pub fn faces(&self, patch: &Patch, [u, v]: [f64; 2]) -> Vec3 {
        facing(|u, v| self.reach(patch, u, v), u, v).unwrap_or(self.normal)
    }

    /// The same by its own lines alone.
    fn faces_plain(&self, uv: [f64; 2]) -> Vec3 {
        match &self.plain {
            Some(p) if self.kind != AreaKind::Flat => self.faces(p, uv),
            _ => self.normal,
        }
    }

    /// The side and the line in it that begin at a point.
    fn begins(&self, point: u32) -> Option<(usize, usize)> {
        self.sides.iter().enumerate().find_map(|(k, s)| s.from.iter().position(|p| *p == point).map(|i| (k, i)))
    }

    /// The side and the place in it of a line.
    pub fn holds(&self, line: u32) -> Option<(usize, usize)> {
        self.sides.iter().enumerate().find_map(|(k, s)| s.lines.iter().position(|l| *l == line).map(|i| (k, i)))
    }

    /// The way it faces at one of its points, by its own lines: at a corner square to the two that meet there.
    pub fn faces_at(&self, point: u32) -> Vec3 {
        let Some((k, i)) = self.begins(point).filter(|_| self.kind != AreaKind::Flat) else { return self.normal };
        if i > 0 && self.plain.is_some() {
            return self.faces_plain(on_rim(k, self.sides[k].shares[i]));
        }
        let all: Vec<&[Vec3; 4]> = self.sides.iter().flat_map(|s| &s.curves).collect();
        let n = all.len();
        let m = self.sides[..k].iter().map(|s| s.curves.len()).sum::<usize>() + i;
        let (on, back) = (all[m], turned(*all[(m + n - 1) % n]));
        // By the straight ways between the points, where the curves leave in one line or fold over.
        let by_points = cross(&unit(&sub(&on[3], &on[0])), &unit(&sub(&back[3], &back[0])));
        let found = cross(&first_way(on), &first_way(&back));
        unit_recip_over(&found, length(&found), 1e-2).filter(|f| dot(f, &by_points) >= 0.0).or(unit_recip_over(&by_points, length(&by_points), 1e-2)).unwrap_or(self.normal)
    }
}

/// The unit way in which a curve leaves its first end.
fn first_way(c: &[Vec3; 4]) -> Vec3 {
    let least = 1e-9 * distance(&c[0], &c[3]);
    (1..4).find_map(|k| unit_recip_over(&sub(&c[k], &c[0]), distance(&c[k], &c[0]), least)).unwrap_or([0.0; 3])
}

/// The patch by the four sides alone, with the pairs of straight ones deciding where there are any.
fn by_sides(sides: &[Side; 4]) -> Patch {
    let (c, b, d, a) = (sides[0].whole, sides[1].whole, turned(sides[2].whole), turned(sides[3].whole));
    let mix = |p: Vec3, q: Vec3, t: f64| lerp(&p, &q, t);
    let (third, rest) = (1.0 / 3.0, 2.0 / 3.0);
    let (up, down) = ([sub(&c[1], &c[0]), sub(&d[1], &d[0])], [sub(&c[2], &c[3]), sub(&d[2], &d[3])]);
    let (left, right) = ([sub(&a[1], &a[0]), sub(&b[1], &b[0])], [sub(&a[2], &a[3]), sub(&b[2], &b[3])]);
    // Beside the corners 0 to 3. From the sides that cross `u`: what crosses them, evenly from one end to the other; and the same from the two others.
    let by_v = [add(&a[1], &mix(up[0], up[1], third)), add(&b[1], &mix(down[0], down[1], third)), add(&b[2], &mix(down[0], down[1], rest)), add(&a[2], &mix(up[0], up[1], rest))];
    let by_u = [add(&c[1], &mix(left[0], left[1], third)), add(&c[2], &mix(left[0], left[1], rest)), add(&d[2], &mix(right[0], right[1], rest)), add(&d[1], &mix(right[0], right[1], third))];
    let inner: [Vec3; 4] = if sides[1].straight && sides[3].straight {
        by_v
    } else if sides[0].straight && sides[2].straight {
        by_u
    } else {
        std::array::from_fn(|k| lerp(&by_v[k], &by_u[k], 0.5))
    };
    Patch { at: [c, [a[1], inner[0], inner[1], b[1]], [a[2], inner[3], inner[2], b[2]], d] }
}

/// The row and the column of the inner point beside each corner.
const INNER: [[usize; 2]; 4] = [[1, 1], [1, 2], [2, 2], [2, 1]];

// ------------------------------------------------------------------ all of a net's

/// The curves and patches of a net, each made when it is first asked for. Whoever asks for more than one keeps it.
pub struct Surfaces<'n, 'b> {
    pub(super) net: &'n Net<'b>,
    curves: RefCell<QuickMap<u32, [Vec3; 4]>>,
    own: RefCell<QuickMap<u32, Rc<Own>>>,
    patches: RefCell<QuickMap<u32, Rc<Patch>>>,
}

/// One equation for the inner points of a side: the two it bears on with their shares, the way they are to move along, and by how much.
struct Row {
    on: [usize; 2],
    share: [f64; 2],
    way: Vec3,
    by: f64,
}

impl<'n, 'b> Surfaces<'n, 'b> {
    pub fn of(net: &'n Net<'b>) -> Surfaces<'n, 'b> {
        Surfaces { net, curves: RefCell::default(), own: RefCell::default(), patches: RefCell::default() }
    }

    /// `curve::curve`, kept.
    pub fn curve(&self, line: u32, from: u32) -> [Vec3; 4] {
        let Some(l) = self.net.line_by(line) else { return [self.net.at(from); 4] };
        let c = given(self.net, l, &self.made(l));
        if l.ends[0] == from { c } else { turned(c) }
    }

    /// The curve of a line from its first end on, where the curves are made.
    pub(super) fn made(&self, l: &BodyLine) -> [Vec3; 4] {
        if let Some(c) = self.curves.borrow().get(&l.id) {
            return *c;
        }
        let c = made_curve(self.net, l);
        self.curves.borrow_mut().insert(l.id, c);
        c
    }

    /// What an area is by its own lines.
    pub(super) fn own(&self, area: u32) -> Rc<Own> {
        if let Some(x) = self.own.borrow().get(&area) {
            return x.clone();
        }
        let x = Rc::new(self.find_own(area));
        self.own.borrow_mut().insert(area, x.clone());
        x
    }

    fn side(&self, area: u32, lines: Vec<u32>) -> Side {
        let (mut from, mut curves) = (vec![], vec![]);
        for l in lines.iter().filter_map(|l| self.net.line_by(*l)) {
            let with = self.net.goes_along(area, l.id);
            from.push(l.ends[usize::from(!with)]);
            curves.push(if with { self.made(l) } else { turned(self.made(l)) });
        }
        let shares = self.net.shares(&lines);
        Side::of(lines, from, curves, shares)
    }

    fn find_own(&self, area: u32) -> Own {
        let mut sides: Vec<Side> = self.net.sides(area).into_iter().filter(|l| !l.is_empty()).map(|l| self.side(area, l)).collect();
        // Its points, and of its bent lines the control points between: in the body's coordinates, where a length is one.
        let (mut here, mut made) = (vec![], vec![]);
        for (p, c) in sides.iter().flat_map(|s| s.from.iter().zip(&s.curves)) {
            here.push(self.net.at(*p));
            made.push(c[0]);
            if !is_plain(c) {
                here.extend([self.net.out(&c[1]), self.net.out(&c[2])]);
                made.extend([c[1], c[2]]);
            }
        }
        let flat = fitted_plane(&here).is_some_and(|p| p.off <= FACE_FLAT_FT + 1e-9);
        let n = newell(&made);
        let normal = unit_recip_over(&n, length(&n), 0.0).unwrap_or([0.0, 0.0, 1.0]);
        if !flat && sides.len() == 3 && sides.iter().filter(|s| s.straight).count() == 2 {
            // A cone's side: the bent one first, and one without a length at the tip.
            let bent = sides.iter().position(|s| !s.straight).unwrap_or(0);
            sides.rotate_left(bent);
            let tip = sides[1].whole[3];
            sides.insert(2, Side::tip(tip));
        }
        let patch = <&[Side; 4]>::try_from(&sides[..]).ok().map(by_sides);
        let mut own = Own { sides, kind: AreaKind::Smooth, plain: patch, normal };
        if flat {
            own.kind = AreaKind::Flat;
        } else if own.straight().contains(&true) {
            own.kind = AreaKind::OneWay;
        }
        own
    }

    /// The patch of an area where the curves are made. None without four sides.
    pub(super) fn patch(&self, area: u32) -> Option<Rc<Patch>> {
        if let Some(p) = self.patches.borrow().get(&area) {
            return Some(p.clone());
        }
        let own = self.own(area);
        let mut p = own.plain.clone()?;
        if own.kind == AreaKind::Smooth {
            self.meet(&own, &mut p);
        }
        if let Some(inner) = self.net.area(area).and_then(|a| a.inner) {
            for ([r, c], way) in INNER.into_iter().zip(&inner) {
                p.at[r][c] = add(&p.at[r][c], &self.net.made_way(way));
            }
        }
        let p = Rc::new(p);
        self.patches.borrow_mut().insert(area, p.clone());
        Some(p)
    }

    /// Takes a patch as it was made before, from the same lines and neighbors.
    pub(super) fn take(&self, area: u32, p: Rc<Patch>) {
        self.patches.borrow_mut().insert(area, p);
    }

    /// `kind_of`, kept: what its lines say, unless its inner points were set to something else.
    pub fn kind(&self, area: u32) -> AreaKind {
        let own = self.own(area);
        let Some(inner) = self.net.area(area).and_then(|a| a.inner).filter(|_| own.kind != AreaKind::Smooth) else { return own.kind };
        let Some(p) = self.patch(area) else { return own.kind };
        let n = self.turned(&own.normal);
        if own.kind == AreaKind::Flat && inner.iter().all(|i| dot(i, &n).abs() <= FACE_FLAT_FT) {
            return AreaKind::Flat;
        }
        let [along_v, along_u] = own.straight();
        let across = (along_v && [1, 2].into_iter().all(|c| is_plain(&p.at.map(|row| row[c])))) || (along_u && [1, 2].into_iter().all(|r| is_plain(&p.at[r])));
        if across { AreaKind::OneWay } else { AreaKind::Smooth }
    }

    /// A way square to the surface where the curves are made, in the body's coordinates: of length 1, and outward where the body is as it is in the ship.
    pub(super) fn turned(&self, n: &Vec3) -> Vec3 {
        let [x, y, z] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|e| self.net.out_way(&e));
        let sum = add(&add(&scale(&cross(&y, &z), n[0]), &scale(&cross(&z, &x), n[1])), &scale(&cross(&x, &y), n[2]));
        unit(&sum)
    }

    /// Which way the skin faces at `t` of a line, from its first end on: the same for both areas beside it. A flat or a one-way area gives its own, and the
    /// other goes by it; between two that bend both ways it turns evenly from one end to the other.
    pub(super) fn line_faces(&self, l: &BodyLine, t: f64) -> Vec3 {
        let beside: Vec<Rc<Own>> = self.net.beside(l.id).iter().map(|a| self.own(*a)).collect();
        let whole = || unit(&beside.iter().fold([0.0; 3], |s, a| add(&s, &a.normal)));
        let mut stiff = beside.iter().filter(|a| a.kind != AreaKind::Smooth).peekable();
        let n = if stiff.peek().is_some() {
            stiff.fold([0.0; 3], |s, a| add(&s, &rim_faces(a, l, t)))
        } else {
            let at = |p: u32| unit(&beside.iter().fold([0.0; 3], |s, a| add(&s, &a.faces_at(p))));
            let n = lerp(&at(l.ends[0]), &at(l.ends[1]), t);
            let along = unit(&way(&self.made(l), t));
            add_scaled(&n, &along, -dot(&n, &along))
        };
        unit_recip_over(&n, length(&n), 1e-6).unwrap_or_else(whole)
    }

    /// Moves the four inner points of a patch that bends both ways until it faces along its soft sides as they say.
    fn meet(&self, own: &Own, p: &mut Patch) {
        let mut rows: Vec<Row> = vec![];
        for (k, side) in own.sides.iter().enumerate() {
            // The control points on the side and those beside it, in the side's direction.
            let pick = |inward: usize, m: usize| match k {
                0 => p.at[inward][m],
                1 => p.at[m][3 - inward],
                2 => p.at[3 - inward][3 - m],
                _ => p.at[3 - m][inward],
            };
            for s in [1.0 / 3.0, 2.0 / 3.0] {
                let (i, t) = side.place(s);
                let Some(l) = side.lines.get(i).and_then(|l| self.net.line_by(*l)).filter(|l| !self.net.is_hard(l.id)) else { continue };
                let n = self.line_faces(l, if l.ends[0] == side.from[i] { t } else { 1.0 - t });
                let w = weights(s);
                let off: f64 = (0..4).map(|m| w[m] * dot(&sub(&pick(1, m), &pick(0, m)), &n)).sum();
                rows.push(Row { on: [k, (k + 1) % 4], share: [w[1], w[2]], way: n, by: -off });
            }
        }
        let Some(by) = least(&rows) else { return };
        let mut moves = [[0.0; 3]; 4];
        for (r, by) in rows.iter().zip(by) {
            for (z, w) in r.on.into_iter().zip(r.share) {
                moves[z] = add_scaled(&moves[z], &r.way, w * by);
            }
        }
        // No farther than the longest handle on its rim: where the sides want what can't be had, the patch stays near them.
        let most = own.sides.iter().flat_map(|s| [distance(&s.whole[0], &s.whole[1]), distance(&s.whole[2], &s.whole[3])]).fold(0.0, f64::max);
        for ([r, c], m) in INNER.into_iter().zip(moves) {
            let far = length(&m);
            if far.is_finite() {
                p.at[r][c] = add_scaled(&p.at[r][c], &m, if far > most { most / far } else { 1.0 });
            }
        }
    }
}

/// The way an area that isn't bent both ways faces at `t` of a line beside it, from the line's first end on.
fn rim_faces(own: &Own, l: &BodyLine, t: f64) -> Vec3 {
    let Some((k, i)) = own.holds(l.id).filter(|_| own.plain.is_some()) else { return own.normal };
    let side = &own.sides[k];
    let t = if l.ends[0] == side.from[i] { t } else { 1.0 - t };
    own.faces_plain(on_rim(k, side.shares[i] + t * (side.shares[i + 1] - side.shares[i])))
}

/// How much each equation has its points move, so that all are met with the least moving. None without any.
fn least(rows: &[Row]) -> Option<Vec<f64>> {
    let n = rows.len();
    if n == 0 {
        return None;
    }
    let shared = |a: &Row, b: &Row| -> f64 { (0..2).flat_map(|i| (0..2).map(move |j| (i, j))).filter(|(i, j)| a.on[*i] == b.on[*j]).map(|(i, j)| a.share[i] * b.share[j]).sum() };
    // Symmetric, and positive by what is on its diagonal: by its triangular root (Cholesky).
    let mut root = [[0.0; 8]; 8];
    for i in 0..n {
        for j in 0..=i {
            let mut x = shared(&rows[i], &rows[j]) * dot(&rows[i].way, &rows[j].way) + if i == j { GIVE } else { 0.0 };
            (0..j).for_each(|k| x -= root[i][k] * root[j][k]);
            root[i][j] = if i == j { x.max(1e-12).sqrt() } else { x / root[j][j] };
        }
    }
    let mut x: Vec<f64> = rows.iter().map(|r| r.by).collect();
    for i in 0..n {
        (0..i).for_each(|k| x[i] -= root[i][k] * x[k]);
        x[i] /= root[i][i];
    }
    for i in (0..n).rev() {
        (i + 1..n).for_each(|k| x[i] -= root[k][i] * x[k]);
        x[i] /= root[i][i];
    }
    Some(x)
}
