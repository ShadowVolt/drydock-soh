// SPDX-License-Identifier: MIT
//! Section profiles for the hull tools (build/hull/profiles.ts): closed 2D outlines (rounded rectangles, chamfered shapes,
//! splines, mirrored halves), the operations a loft needs on them (resample to a point count, blend two, offset in or out)
//! and a bend report that says which corners Drydock's smoothing will show hard. Units are feet; a profile is a list of
//! [u, v] points, counter-clockwise, point i joined to point i + 1 and the last to the first. Every result is checked by
//! check_profile, with -0 made 0 so a spec replays to the same bytes after JSON.

#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::build::hull::slice::json_text;
use crate::build::shapes::{check_profile, MAX_PROFILE_POINTS, MIN_EDGE_FT};
use crate::format::errors::SohError;
use crate::geometry::normals::SMOOTH_CREASE_DEG;
use crate::given::OneOrFour;
use crate::js::jsmath::{self, hypot2};
use crate::js::jsnum::{js_round, parse_js_number, to_fixed, to_js_string};
use crate::model::names::check_names;
use crate::planned::Makers;
use crate::vec3::Vec2;
use crate::wire::Value;
use std::cmp::Ordering;
use std::f64::consts::PI;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// A section as JSON: a list of points, or one of the named forms (the arguments of roundedRectProfile, ellipseProfile, splineProfile, mirrorProfile and chamferedProfile).
#[derive(Clone)]
pub enum ProfileSpec {
    Vec2s(Vec<Vec2>),
    RoundedRect { rounded_rect: ProfileSpecRoundedRect },
    Ellipse { ellipse: ProfileSpecEllipse },
    Spline { spline: ProfileSpecSpline },
    Mirror { mirror: ProfileSpecMirror },
    Chamfered { chamfered: ProfileSpecChamfered },
}

#[derive(Clone)]
pub struct ProfileSpecRoundedRect {
    pub width: f64,
    pub height: f64,
    pub radius: OneOrFour,
    pub segments: Option<f64>,
}

#[derive(Clone)]
pub struct ProfileSpecEllipse {
    pub width: f64,
    pub height: f64,
    pub segments: Option<f64>,
}

#[derive(Clone)]
pub struct ProfileSpecSpline {
    pub control: Vec<Vec2>,
    pub points: f64,
    pub kind: Option<SplineKind>,
}

named! {
    /// The curve a spline profile follows.
    pub enum SplineKind {
        CatmullRom = "catmull-rom",
        Bezier = "bezier",
    }
}

#[derive(Clone)]
pub struct ProfileSpecMirror {
    pub half: Vec<Vec2>,
    pub axis: Option<MirrorProfileAxis>,
}

#[derive(Clone)]
pub struct ProfileSpecChamfered {
    pub points: Vec<Vec2>,
    pub chamfer: Chamfer,
}

/// One distance for every corner, or one each.
#[derive(Clone)]
pub enum Chamfer {
    One(f64),
    Each(Vec<f64>),
}

#[derive(Clone)]
pub struct SplineProfileOpts {
    pub points: f64,
    pub kind: Option<SplineKind>,
}

named! {
    /// The axis a half profile is mirrored across.
    pub enum MirrorProfileAxis {
        U = "u",
        V = "v",
    }
}

/// One point of a profile as profileBends reports it.
#[derive(Clone)]
pub struct ProfileBend {
    /// The point's number.
    pub corner: u32,
    /// How far the outline turns at this point, 0 for a straight run to 180 for a spike, in degrees.
    pub bend_deg: f64,
    /// Whether smoothing shows it as a hard edge: the turn is past the crease angle.
    pub hard: bool,
}

/// Metres per foot, for lengths shown in messages..
const FT_TO_M: f64 = 0.3048;

fn refused<T>(what: &str, text: String) -> Result<T, SohError> {
    Err(SohError::new(format!("{what}: {text}")))
}

/// A length for a message: metres for people, as m, cm or mm, whole from 10 up (the data stays in feet).
pub(crate) fn metres(ft: f64) -> String {
    let m = ft.abs() * FT_TO_M;
    let short = |x: f64, places: u32| to_js_string(parse_js_number(&to_fixed(x, places)));
    let round = |x: f64| if x >= 10.0 { to_js_string(js_round(x)) } else { short(x, 1) };
    if m >= 1.0 {
        format!("{} m", short(m, 2))
    } else if m >= 0.01 {
        format!("{} cm", round(m * 100.0))
    } else {
        format!("{} mm", round(m * 1000.0))
    }
}

fn gap(a: &Vec2, b: &Vec2) -> f64 {
    hypot2(a[0] - b[0], a[1] - b[1])
}

/// `-0` made `0`.
fn fix_zero(p: &[Vec2]) -> Vec<Vec2> {
    p.iter().map(|q| [q[0] + 0.0, q[1] + 0.0]).collect()
}

fn is_whole(x: f64) -> bool {
    x.is_finite() && x.trunc() == x
}

/// A value as `String(x)` writes it.
pub(crate) fn js_text(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Undef) => "undefined".to_owned(),
        Some(Value::Str(s)) => s.clone(),
        Some(Value::List(l)) => l.iter().map(|x| if matches!(x, Value::Null | Value::Undef) { String::new() } else { js_text(Some(x)) }).collect::<Vec<_>>().join(","),
        Some(Value::Obj(_)) => "[object Object]".to_owned(),
        // JSON has no words for these numbers.
        Some(Value::Num(x)) => to_js_string(*x),
        v => json_text(v),
    }
}

fn finite(what: &str, label: &str, x: f64) -> Result<f64, SohError> {
    read_finite(what, label, Some(&Value::Num(x)))
}

pub(crate) fn read_finite(what: &str, label: &str, v: Option<&Value>) -> Result<f64, SohError> {
    match v {
        Some(Value::Num(x)) if x.is_finite() => Ok(*x),
        v => refused(what, format!("{label} must be a finite number, got {}", js_text(v))),
    }
}

/// How many points a list given as a profile has, held to the limits.
fn check_length(what: &str, label: &str, n: usize, least: usize) -> Result<(), SohError> {
    if n as f64 > MAX_PROFILE_POINTS {
        return refused(what, format!("{label} has {n} points, more than the {MAX_PROFILE_POINTS} a profile may have"));
    }
    if n < least {
        return refused(what, format!("{label} needs at least {least} points, got {n}"));
    }
    Ok(())
}

/// The points of a list given as a profile, each checked for two finite numbers.
fn point_list(what: &str, label: &str, pts: &[Vec2], least: usize) -> Result<Vec<Vec2>, SohError> {
    check_length(what, label, pts.len(), least)?;
    if let Some(i) = pts.iter().position(|q| !(q[0].is_finite() && q[1].is_finite())) {
        return refused(what, format!("{label} point {i} must be two finite numbers"));
    }
    Ok(fix_zero(pts))
}

/// The same from a caller's value.
fn read_points(what: &str, label: &str, v: Option<&Value>, least: usize) -> Result<Vec<Vec2>, SohError> {
    let Some(Value::List(l)) = v else { return refused(what, format!("{label} must be a list of [u, v] points")) };
    check_length(what, label, l.len(), least)?;
    l.iter()
        .enumerate()
        .map(|(i, q)| match q {
            Value::List(q) => match q.as_slice() {
                [Value::Num(u), Value::Num(v)] if u.is_finite() && v.is_finite() => Ok([u + 0.0, v + 0.0]),
                _ => refused(what, format!("{label} point {i} must be two finite numbers")),
            },
            _ => refused(what, format!("{label} point {i} must be two finite numbers")),
        })
        .collect()
}

/// A whole number from `min` to MAX_PROFILE_POINTS, else refused.
fn count(what: &str, label: &str, x: f64, min: f64) -> Result<f64, SohError> {
    let n = finite(what, label, x)?;
    if !is_whole(n) || n < min {
        return refused(what, format!("{label} must be a whole number of at least {min}, got {}", to_js_string(n)));
    }
    if n > MAX_PROFILE_POINTS {
        return refused(what, format!("{label} {} is more than the {MAX_PROFILE_POINTS} points a profile may have", to_js_string(n)));
    }
    Ok(n)
}

/// Points with each one closer than MIN_EDGE_FT to the one before it dropped (the last also against the first).
fn drop_repeats(p: &[Vec2]) -> Vec<Vec2> {
    let mut out: Vec<Vec2> = vec![];
    for q in p {
        if out.last().is_none_or(|l| gap(l, q) >= MIN_EDGE_FT) {
            out.push(*q);
        }
    }
    while out.len() > 1 && gap(&out[out.len() - 1], &out[0]) < MIN_EDGE_FT {
        out.pop();
    }
    out
}

/// The checked, counter-clockwise, -0-free profile of `pts`; a clockwise one is reversed with point 0 kept first (check_profile).
fn finish(what: &str, pts: &[Vec2]) -> Result<Vec<Vec2>, SohError> {
    if pts.len() as f64 > MAX_PROFILE_POINTS {
        return refused(what, format!("the result has {} points, more than the {MAX_PROFILE_POINTS} a profile may have", pts.len()));
    }
    Ok(fix_zero(&check_profile(what, &fix_zero(pts))?))
}

/// The width and height of a form, above 0.
fn size_of(what: &str, width: f64, height: f64) -> Result<[f64; 2], SohError> {
    let w = finite(what, "the width", width)?;
    let h = finite(what, "the height", height)?;
    if !(w > 0.0) || !(h > 0.0) {
        return refused(what, format!("the width and height must be above 0, got {} and {} ft", to_js_string(w), to_js_string(h)));
    }
    Ok([w, h])
}

// ------------------------------------------------------------------ rounded rectangle

fn rounded_rect(what: &str, width: f64, height: f64, radius: &OneOrFour, segments: Option<f64>) -> Result<Vec<Vec2>, SohError> {
    let [w, h] = size_of(what, width, height)?;
    let r = match radius {
        OneOrFour::One(x) => [finite(what, "the radius", *x)?; 4],
        OneOrFour::Four(r) => {
            for (i, x) in r.iter().enumerate() {
                finite(what, &format!("radius {i}"), *x)?;
            }
            *r
        }
    };
    if let Some(x) = r.iter().find(|x| **x < 0.0) {
        return refused(what, format!("a radius can't be negative, got {} ft", to_js_string(*x)));
    }
    let seg = segments.map_or(Ok(4.0), |x| finite(what, "segments", x))?;
    if !is_whole(seg) || seg < 0.0 {
        return refused(what, format!("segments must be a whole number from 0, got {}", to_js_string(seg)));
    }
    if seg < 1.0 && r.iter().any(|x| *x > 0.0) {
        return refused(what, format!("a rounded corner needs at least 1 segment, got {}", to_js_string(seg)));
    }
    for (name, a, b, len) in [("+u", r[0], r[3], h), ("+v", r[0], r[1], w), ("-u", r[1], r[2], h), ("-v", r[2], r[3], w)] {
        if a + b > len + 1e-9 {
            let ft = |v: f64| format!("{} ft", to_js_string((v * 100.0).round() / 100.0));
            let len = ft(len);
            return refused(what, format!("the corners on the {name} side are rounded by {} and {}, more than the side is long ({len}); use radii that add up to at most {len} there", ft(a), ft(b)));
        }
    }
    let a = w / 2.0;
    let b = h / 2.0;
    // Point 0: (a, 0) when v = 0 lies inside the +u straight run with room to each end; else the start of that run
    // (where the corner 3 arc ends) if it has length; else the point where the two +u arcs meet.
    let run_len = h - r[0] - r[3];
    let mid_in_run = run_len > MIN_EDGE_FT && r[0] <= b - MIN_EDGE_FT && r[3] <= b - MIN_EDGE_FT;
    let mut out: Vec<Vec2> = if mid_in_run { vec![[a, 0.0]] } else { vec![] };
    let centers = [[a - r[0], b - r[0]], [-(a - r[1]), b - r[1]], [-(a - r[2]), -(b - r[2])], [a - r[3], -(b - r[3])]];
    // Steps past counting: the refusal finish gives, without making the points.
    if seg > 1e6 {
        let n = r.iter().fold(out.len() as f64, |n, x| n + if *x == 0.0 { 1.0 } else { seg + 1.0 });
        return refused(what, format!("the result has {} points, more than the {MAX_PROFILE_POINTS} a profile may have", to_js_string(n)));
    }
    let steps = seg as u32;
    for (c, (&[cx, cy], &rc)) in centers.iter().zip(&r).enumerate() {
        if rc == 0.0 {
            out.push([cx, cy]);
            continue;
        }
        for k in 0..=steps {
            // exact at both ends of the arc, so the straight sides stay straight and the shape stays symmetric
            let turn = (PI / 2.0) * (f64::from(k) / seg);
            let co = if k == 0 { 1.0 } else if k == steps { 0.0 } else { jsmath::cos(turn) };
            let si = if k == 0 { 0.0 } else if k == steps { 1.0 } else { jsmath::sin(turn) };
            let [lx, ly] = [[co, si], [-si, co], [-co, -si], [si, -co]][c];
            out.push([cx + rc * lx, cy + rc * ly]);
        }
    }
    if !mid_in_run && run_len > MIN_EDGE_FT {
        out.rotate_right(1);
    }
    finish(what, &drop_repeats(&out))
}

/// A rectangle `width` (u) by `height` (v) feet centered on the origin, its corners rounded by `radius` (one radius, or four for +u+v, -u+v, -u-v, +u-v), each rounded corner `segments` (4 when left out) steps, so segments + 1 points; a corner with radius 0 is one point. Point 0 is (width / 2, 0), the middle of the +u side, when that point lies on the side's straight run with at least the minimum edge length (0.0001 ft) to each end of it; otherwise it is the start of that straight run (its lower end), or where the two +u arcs meet when no run is left. Refuses radii that add up to more than a side is long.
pub fn rounded_rect_profile(width: f64, height: f64, radius: &OneOrFour, segments: Option<f64>) -> Result<Vec<Vec2>, SohError> {
    rounded_rect("roundedRectProfile", width, height, radius, segments)
}

// ------------------------------------------------------------------ ellipse

/// The most points an ellipse section may have (and the fewest, 3)..
const MAX_ELLIPSE_SEGMENTS: f64 = 256.0;

fn ellipse(what: &str, width: f64, height: f64, segments: Option<f64>) -> Result<Vec<Vec2>, SohError> {
    let [w, h] = size_of(what, width, height)?;
    let n = segments.map_or(Ok(16.0), |x| finite(what, "segments", x))?;
    if !is_whole(n) || !(3.0..=MAX_ELLIPSE_SEGMENTS).contains(&n) {
        return refused(what, format!("segments must be a whole number from 3 to {MAX_ELLIPSE_SEGMENTS}, got {}", to_js_string(n)));
    }
    let a = w / 2.0;
    let b = h / 2.0;
    let out: Vec<Vec2> = (0..n as u32)
        .map(|i| {
            // The quarter points exact, so an ellipse with a multiple of 4 points is symmetric to the last bit.
            let q = (4.0 * f64::from(i)) / n;
            let [co, si] = if is_whole(q) {
                [[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [0.0, -1.0]][q as usize]
            } else {
                let turn = (2.0 * PI * f64::from(i)) / n;
                [jsmath::cos(turn), jsmath::sin(turn)]
            };
            [a * co, b * si]
        })
        .collect();
    finish(what, &out)
}

/// An ellipse `width` (u) by `height` (v) feet centered on the origin as `segments` points (16 when left out, 3 to 256), counter-clockwise from (width / 2, 0), evenly spaced in angle. Every ellipse section of one loft given the same count joins point for point, so the loft's sides are quads.
pub fn ellipse_profile(width: f64, height: f64, segments: Option<f64>) -> Result<Vec<Vec2>, SohError> {
    ellipse("ellipseProfile", width, height, segments)
}

// ------------------------------------------------------------------ chamfered polygon

fn chamfered(what: &str, points: &[Vec2], chamfer: &Chamfer) -> Result<Vec<Vec2>, SohError> {
    let p = point_list(what, "the points", points, 3)?;
    let n = p.len();
    let d = match chamfer {
        Chamfer::Each(l) => {
            if l.len() != n {
                return refused(what, format!("the polygon has {n} corners but {} chamfers were given; give one each or a single number", l.len()));
            }
            l.iter().enumerate().map(|(i, x)| finite(what, &format!("chamfer {i}"), *x)).collect::<Result<Vec<_>, _>>()?
        }
        Chamfer::One(x) => vec![finite(what, "the chamfer", *x)?; n],
    };
    if let Some(bad) = d.iter().position(|x| *x < 0.0) {
        return refused(what, format!("a chamfer can't be negative, got {} at corner {bad}", metres(d[bad])));
    }
    let edge: Vec<f64> = (0..n).map(|i| gap(&p[i], &p[(i + 1) % n])).collect();
    for i in 0..n {
        let j = (i + 1) % n;
        if d[i] + d[j] > edge[i] + 1e-9 {
            return refused(what, format!("the cuts at corners {i} and {j} ({} and {}) are longer than the edge between them ({}); use smaller chamfers there", metres(d[i]), metres(d[j]), metres(edge[i])));
        }
    }
    let mut out = vec![];
    for i in 0..n {
        let (before, q, next) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
        if d[i] == 0.0 {
            out.push(q);
            continue;
        }
        let (into, away) = (edge[(i + n - 1) % n], edge[i]);
        out.push([0, 1].map(|k| q[k] + ((before[k] - q[k]) / into) * d[i]));
        out.push([0, 1].map(|k| q[k] + ((next[k] - q[k]) / away) * d[i]));
    }
    finish(what, &drop_repeats(&out))
}

/// `points` (a closed polygon) with each corner cut by a chamfer: one distance for every corner, or a list with one distance per corner (0 leaves a corner sharp). A cut starts that far back along the edge into the corner and ends that far along the edge out of it. Point 0 is the first cut of corner 0. Refuses cuts that overlap along an edge. A clockwise polygon comes back counter-clockwise (the point numbers after the first then run the other way).
pub fn chamfered_profile(points: &[Vec2], chamfer: &Chamfer) -> Result<Vec<Vec2>, SohError> {
    chamfered("chamferedProfile", points, chamfer)
}

// ------------------------------------------------------------------ splines

/// Samples per spline span when measuring its length, to space points evenly..
const SAMPLES_PER_SPAN: usize = 256;

/// The point at t (0 to 1) on the centripetal Catmull-Rom span from p1 to p2, with p0 and p3 beside them (Barry and Goldman's pyramid).
fn catmull_rom([p0, p1, p2, p3]: [&Vec2; 4], t: f64) -> Vec2 {
    let k0 = 0.0;
    let k1 = k0 + gap(p0, p1).sqrt();
    let k2 = k1 + gap(p1, p2).sqrt();
    let k3 = k2 + gap(p2, p3).sqrt();
    let x = k1 + t * (k2 - k1);
    let mix = |a: &Vec2, b: &Vec2, ka: f64, kb: f64| {
        let w = (x - ka) / (kb - ka);
        [a[0] * (1.0 - w) + b[0] * w, a[1] * (1.0 - w) + b[1] * w]
    };
    let a1 = mix(p0, p1, k0, k1);
    let a2 = mix(p1, p2, k1, k2);
    let a3 = mix(p2, p3, k2, k3);
    let b1 = mix(&a1, &a2, k0, k2);
    let b2 = mix(&a2, &a3, k1, k3);
    mix(&b1, &b2, k1, k2)
}

fn bezier([p0, p1, p2, p3]: [&Vec2; 4], t: f64) -> Vec2 {
    let s = 1.0 - t;
    let (w0, w1, w2, w3) = (s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t);
    [0, 1].map(|k| w0 * p0[k] + w1 * p1[k] + w2 * p2[k] + w3 * p3[k])
}

/// The largest first, the first of equals first.
fn by_part(x: (usize, f64), y: (usize, f64)) -> Ordering {
    y.1.partial_cmp(&x.1).unwrap_or(Ordering::Equal).then(x.0.cmp(&y.0))
}

/// `extra` points shared out by length, in whole numbers by largest remainder.
fn share_out(extra: f64, lens: &[f64]) -> Vec<f64> {
    let sum = lens.iter().fold(0.0, |s, x| s + x);
    let owed: Vec<f64> = lens.iter().map(|l| (extra * l) / sum).collect();
    let mut give: Vec<f64> = owed.iter().map(|x| x.floor()).collect();
    let mut left = extra - give.iter().fold(0.0, |s, x| s + x);
    let mut order: Vec<(usize, f64)> = owed.iter().map(|x| x - x.floor()).enumerate().collect();
    order.sort_by(|x, y| by_part(*x, *y));
    for (i, _) in order.into_iter().cycle() {
        if !(left > 0.0) {
            break;
        }
        give[i] += 1.0;
        left -= 1.0;
    }
    give
}

/// How few control points a kind of spline takes.
fn least_control(kind: SplineKind) -> usize {
    if kind == SplineKind::Bezier { 6 } else { 3 }
}

fn spline(what: &str, control: &[Vec2], opts: &SplineProfileOpts) -> Result<Vec<Vec2>, SohError> {
    let kind = opts.kind.unwrap_or(SplineKind::CatmullRom);
    let is_bezier = kind == SplineKind::Bezier;
    let total = count(what, "points", opts.points, 3.0)?;
    let c = point_list(what, "the control points", control, least_control(kind))?;
    let n = c.len();
    if is_bezier && n % 3 != 0 {
        return refused(what, format!("a closed cubic Bezier takes a multiple of 3 control points (each curve has its two ends and two handles), got {n}"));
    }
    if !is_bezier {
        if let Some(i) = (0..n).find(|i| !(gap(&c[*i], &c[(i + 1) % n]) >= MIN_EDGE_FT)) {
            return refused(what, format!("control points {i} and {} are the same point (closer than {}); a spline can't pass through both", (i + 1) % n, metres(MIN_EDGE_FT)));
        }
    }
    let spans = if is_bezier { n / 3 } else { n };
    if total < spans as f64 {
        let why = if is_bezier { "number of curves, whose ends the outline passes through" } else { "number of control points, which the outline passes through" };
        return refused(what, format!("points must be at least {spans}, the {why}; got {}", to_js_string(total)));
    }
    // At t = 0 the span's own control, so every knot comes out bit for bit; the blends can be an ulp off.
    let at = |i: usize, t: f64| {
        if t == 0.0 {
            c[if is_bezier { 3 * i } else { i }]
        } else if is_bezier {
            bezier([&c[3 * i], &c[3 * i + 1], &c[3 * i + 2], &c[(3 * i + 3) % n]], t)
        } else {
            catmull_rom([&c[(i + n - 1) % n], &c[i], &c[(i + 1) % n], &c[(i + 2) % n]], t)
        }
    };
    // Each span's length, from a fine polyline, with the running length at every step to invert later.
    let runs: Vec<Vec<f64>> = (0..spans)
        .map(|i| {
            let mut cum = Vec::with_capacity(SAMPLES_PER_SPAN + 1);
            cum.push(0.0);
            let mut last = at(i, 0.0);
            for k in 1..=SAMPLES_PER_SPAN {
                let q = at(i, k as f64 / SAMPLES_PER_SPAN as f64);
                cum.push(cum[k - 1] + gap(&last, &q));
                last = q;
            }
            cum
        })
        .collect();
    let lens: Vec<f64> = runs.iter().map(|r| r[SAMPLES_PER_SPAN]).collect();
    // The points beyond the span starts go to spans in proportion to length.
    let give = share_out(total - spans as f64, &lens);
    let mut out = vec![];
    for (i, cum) in runs.iter().enumerate() {
        out.push(at(i, 0.0));
        let m = give[i];
        let mut k = 1.0;
        while k <= m {
            let s = (lens[i] * k) / (m + 1.0);
            let (mut lo, mut hi) = (0, SAMPLES_PER_SPAN);
            while hi - lo > 1 {
                let mid = (lo + hi) >> 1;
                if cum[mid] <= s {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            let w = if cum[hi] > cum[lo] { (s - cum[lo]) / (cum[hi] - cum[lo]) } else { 0.0 };
            out.push(at(i, (lo as f64 + w) / SAMPLES_PER_SPAN as f64));
            k += 1.0;
        }
    }
    finish(what, &out)
}

/// A closed curve through `control` ([u, v] points), `opts.points` points in all: a centripetal Catmull-Rom spline through every control point (the default, which doesn't overshoot at uneven spacing), or with kind 'bezier' a cubic Bezier whose controls come as end, handle, handle, end, ... (a multiple of 3, at least 6; the curve passes through every third one). Point 0 is control 0 and every span keeps its starting control as a point; the remaining points go to the spans in proportion to their length and sit evenly by arc length along each. `points` can't be fewer than the control points (the Bezier's curves), nor more than MAX_PROFILE_POINTS.
pub fn spline_profile(control: &[Vec2], opts: &SplineProfileOpts) -> Result<Vec<Vec2>, SohError> {
    spline("splineProfile", control, opts)
}

// ------------------------------------------------------------------ mirror

fn mirror(what: &str, half: &[Vec2], axis: Option<MirrorProfileAxis>) -> Result<Vec<Vec2>, SohError> {
    // 'v' mirrors across the v axis (u = 0), so the ends have u = 0; 'u' across the u axis (v = 0).
    let on = usize::from(axis == Some(MirrorProfileAxis::U));
    let h = point_list(what, "the half", half, 3)?;
    let n = h.len();
    for i in [0, n - 1] {
        let off = h[i][on].abs();
        if off > MIN_EDGE_FT / 2.0 {
            return refused(what, format!("point {i} of the half is {} off the axis; both ends of the half must be on it ({} = 0)", metres(off), ["u", "v"][on]));
        }
    }
    if let Some(i) = (1..n - 1).find(|i| h[*i][on].abs() <= MIN_EDGE_FT / 2.0) {
        return refused(what, format!("point {i} of the half is on the axis, so mirroring would double it; keep only the two ends on the axis"));
    }
    let with = |q: &Vec2, x: f64| if on == 0 { [x, q[1]] } else { [q[0], x] };
    let mut whole: Vec<Vec2> = h.iter().enumerate().map(|(i, q)| if i == 0 || i == n - 1 { with(q, 0.0) } else { *q }).collect();
    whole.extend(h[1..n - 1].iter().rev().map(|q| with(q, -q[on])));
    finish(what, &whole)
}

/// A whole profile from a half: `half` runs from the axis round one side back to the axis (both ends on it), and is mirrored across the axis, 'v' (the v axis, u = 0; when left out) or 'u' (v = 0). The two points on the axis are kept once. Point 0 is the half's first point; the result is counter-clockwise, so a half that runs clockwise comes back with the points after the first in the other order.
pub fn mirror_profile(half: &[Vec2], axis: Option<MirrorProfileAxis>) -> Result<Vec<Vec2>, SohError> {
    mirror("mirrorProfile", half, axis)
}

// ------------------------------------------------------------------ resample and blend

fn resample(what: &str, profile: &[Vec2], wanted: f64) -> Result<Vec<Vec2>, SohError> {
    let p = check_profile(what, &point_list(what, "the profile", profile, 3)?)?;
    let n = count(what, "the count", wanted, 3.0)?;
    let m = p.len();
    if n < m as f64 {
        return refused(what, format!("the count {} is fewer than the profile's {m} points; keeping every point needs at least {m}", to_js_string(n)));
    }
    let given = fix_zero(&p);
    // The extra points shared among the edges in proportion to their lengths: each edge its whole share, and the points
    // left over one each to the edges with the largest part of a point still owed (the first of equals first).
    let lens: Vec<f64> = (0..m).map(|i| gap(&given[i], &given[(i + 1) % m])).collect();
    let more = share_out(n - m as f64, &lens);
    let mut out = vec![];
    for (i, a) in given.iter().enumerate() {
        let b = &given[(i + 1) % m];
        out.push(*a);
        let k = more[i];
        for j in 1..=k as u32 {
            let j = f64::from(j);
            out.push([a[0] + ((b[0] - a[0]) * j) / (k + 1.0), a[1] + ((b[1] - a[1]) * j) / (k + 1.0)]);
        }
    }
    finish(what, &out)
}

/// `profile` with extra points so it has `count` in all (`count` at least its points, at most MAX_PROFILE_POINTS). Every original point stays, in order, so corners stay corners. The extra ones are shared among its edges in proportion to their lengths (each edge its whole share; the points left over go one each to the edges with the largest part of a point still owed, the first of equals first) and spaced evenly along each edge.
pub fn resample_profile(profile: &[Vec2], count: f64) -> Result<Vec<Vec2>, SohError> {
    resample("resampleProfile", profile, count)
}

/// `profiles` all brought to the largest count among them (resampleProfile's way), for joining point for point; profiles that have the count already are left as they are. For the lofts (loft.rs).
pub fn match_counts(profiles: &[Vec<Vec2>]) -> Result<Vec<Vec<Vec2>>, SohError> {
    let n = profiles.iter().map(Vec::len).max().unwrap_or(0);
    profiles.iter().map(|p| if p.len() < n { resample("resampleProfile", p, n as f64) } else { Ok(p.clone()) }).collect()
}

/// The point-by-point blend of `a` and `b`: `a` at t = 0, `b` at t = 1 (t outside 0 to 1 extrapolates). When the two have different numbers of points the shorter is first resampled up to the longer's count (resampleProfile), so every point of both is kept. Point 0 of each is paired, so give both the same starting corner.
pub fn blend_profiles(a: &[Vec2], b: &[Vec2], t: f64) -> Result<Vec<Vec2>, SohError> {
    let what = "blendProfiles";
    let t = finite(what, "t", t)?;
    let mut pa = check_profile(what, &point_list(what, "the first profile", a, 3)?)?;
    let mut pb = check_profile(what, &point_list(what, "the second profile", b, 3)?)?;
    match pa.len().cmp(&pb.len()) {
        Ordering::Less => pa = resample(what, &pa, pb.len() as f64)?,
        Ordering::Greater => pb = resample(what, &pb, pa.len() as f64)?,
        Ordering::Equal => {}
    }
    let out: Vec<Vec2> = pa.iter().zip(&pb).map(|(q, r)| [q[0] * (1.0 - t) + r[0] * t, q[1] * (1.0 - t) + r[1] * t]).collect();
    finish(what, &out)
}

// ------------------------------------------------------------------ offset

/// `profile` moved `distance` feet out along every edge's normal (in for a negative distance), the corners mitred, so a right angle stays a right angle. Refuses, naming the edge, when an edge would vanish or turn round, or when the result would cross itself ("the profile is too narrow to inset by 3 cm").
pub fn offset_profile(profile: &[Vec2], distance: f64) -> Result<Vec<Vec2>, SohError> {
    let what = "offsetProfile";
    let d = finite(what, "the distance", distance)?;
    let p = check_profile(what, &point_list(what, "the profile", profile, 3)?)?;
    if d == 0.0 {
        return Ok(fix_zero(&p));
    }
    let n = p.len();
    let dir: Vec<Vec2> = (0..n)
        .map(|i| {
            let (q, r) = (&p[i], &p[(i + 1) % n]);
            let l = gap(q, r);
            [(r[0] - q[0]) / l, (r[1] - q[1]) / l]
        })
        .collect();
    let mut out: Vec<Vec2> = Vec::with_capacity(n);
    for i in 0..n {
        let (a, b) = (dir[(i + n - 1) % n], dir[i]);
        // outward normals of a counter-clockwise profile are (dy, -dx); a mitre is along their sum
        let (na, nb) = ([a[1], -a[0]], [b[1], -b[0]]);
        let k = 1.0 + na[0] * nb[0] + na[1] * nb[1];
        if !(k > 1e-9) {
            return refused(what, format!("point {i} turns back on itself, so it has no miter to offset"));
        }
        out.push([p[i][0] + (d * (na[0] + nb[0])) / k, p[i][1] + (d * (na[1] + nb[1])) / k]);
    }
    let narrow = |why: String| {
        let by = metres(d);
        refused(what, if d < 0.0 { format!("the profile is too narrow to inset by {by}; {why}. Inset by less.") } else { format!("the profile can't grow by {by}; {why}. Grow it by less.") })
    };
    for i in 0..n {
        let j = (i + 1) % n;
        let (vx, vy) = (out[j][0] - out[i][0], out[j][1] - out[i][1]);
        if vx * dir[i][0] + vy * dir[i][1] <= 0.0 || hypot2(vx, vy) < MIN_EDGE_FT {
            return narrow(format!("the edge from point {i} to point {j} would vanish"));
        }
    }
    match finish(what, &out) {
        Err(e) if e.kind == "SohError" => {
            let said = e.message.split_once(':').and_then(|x| x.1.strip_prefix(' ')).unwrap_or(&e.message);
            narrow(format!("the result would cross itself ({said})"))
        }
        r => r,
    }
}

// ------------------------------------------------------------------ bends

/// How much a profile turns at each of its points, and whether the game will show that point as a hard edge. The crease test is smooth_normals': a bend within `crease_deg` (SMOOTH_CREASE_DEG, 40 degrees, when left out) is smoothed across, one past it stays sharp. The points are numbered as given, whichever way the profile winds.
pub fn profile_bends(profile: &[Vec2], crease_deg: Option<f64>) -> Result<Vec<ProfileBend>, SohError> {
    let what = "profileBends";
    let crease = finite(what, "the crease angle", crease_deg.unwrap_or(SMOOTH_CREASE_DEG))?;
    if !(0.0..=180.0).contains(&crease) {
        return refused(what, format!("the crease angle must be 0 to 180 degrees, got {}", to_js_string(crease)));
    }
    let p = point_list(what, "the profile", profile, 3)?;
    check_profile(what, &p)?;
    let min_dot = jsmath::cos((crease * PI) / 180.0) - 1e-12;
    let n = p.len();
    Ok((0..n)
        .map(|i| {
            let (a, q, c) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
            let (ix, iy, ox, oy) = (q[0] - a[0], q[1] - a[1], c[0] - q[0], c[1] - q[1]);
            let bend_deg = (jsmath::atan2((ix * oy - iy * ox).abs(), ix * ox + iy * oy) * 180.0) / PI;
            let dot = (ix * ox + iy * oy) / (hypot2(ix, iy) * hypot2(ox, oy));
            ProfileBend { corner: i as u32, bend_deg, hard: dot < min_dot }
        })
        .collect())
}

// ------------------------------------------------------------------ profile specs

const FORMS: [&str; 5] = ["roundedRect", "ellipse", "spline", "mirror", "chamfered"];

/// A ProfileSpec as a caller gives it, each value of its kind; unknown names are refused. `what` names the section in a refusal.
pub fn read_profile(v: Option<&Value>, what: &str) -> Result<ProfileSpec, SohError> {
    let spec = match v {
        Some(Value::List(_)) => return Ok(ProfileSpec::Vec2s(read_points(what, "the profile", v, 3)?)),
        Some(Value::Obj(o)) => o,
        _ => return refused(what, format!("a profile is a list of [u, v] points or one of {}", FORMS.join(", "))),
    };
    check_names(spec, &FORMS, "the profile", what, &[], None)?;
    let keys: Vec<String> = spec.iter().map(|(k, _)| k.to_string()).collect();
    let [form] = keys.as_slice() else {
        return refused(what, format!("give one of {}, not {}", FORMS.join(", "), if keys.is_empty() { "none".to_owned() } else { keys.join(" and ") }));
    };
    let Some(Value::Obj(b)) = spec.get(form) else { return refused(what, format!("{form} must be an object")) };
    let given = |k: &str| b.get(k).filter(|v| **v != Value::Undef);
    let names = |all: &[&str], needed: usize| -> Result<(), SohError> {
        check_names(b, all, form, what, &[], None)?;
        match all[..needed].iter().find(|k| given(k).is_none()) {
            Some(k) => refused(what, format!("{form} needs {k}")),
            None => Ok(()),
        }
    };
    let number = |k: &str, label: &str| read_finite(what, label, given(k));
    let segments = || given("segments").map(|v| read_finite(what, "segments", Some(v))).transpose();
    Ok(match form.as_str() {
        "roundedRect" => {
            names(&["width", "height", "radius", "segments"], 3)?;
            let (width, height) = (number("width", "the width")?, number("height", "the height")?);
            size_of(what, width, height)?;
            let radius = match given("radius") {
                Some(Value::List(l)) => {
                    let r = l.iter().enumerate().map(|(i, x)| read_finite(what, &format!("radius {i}"), Some(x)));
                    if l.len() != 4 {
                        return refused(what, format!("give four radii (+u+v, -u+v, -u-v, +u-v) or one, got {}", l.len()));
                    }
                    let r = r.collect::<Result<Vec<_>, _>>()?;
                    OneOrFour::Four([r[0], r[1], r[2], r[3]])
                }
                v => OneOrFour::One(read_finite(what, "the radius", v)?),
            };
            ProfileSpec::RoundedRect { rounded_rect: ProfileSpecRoundedRect { width, height, radius, segments: segments()? } }
        }
        "ellipse" => {
            names(&["width", "height", "segments"], 2)?;
            let (width, height) = (number("width", "the width")?, number("height", "the height")?);
            size_of(what, width, height)?;
            ProfileSpec::Ellipse { ellipse: ProfileSpecEllipse { width, height, segments: segments()? } }
        }
        "spline" => {
            names(&["control", "points", "kind"], 2)?;
            let kind = match given("kind") {
                None => None,
                Some(Value::Str(s)) if SplineKind::from_name(s).is_some() => SplineKind::from_name(s),
                v => return refused(what, format!("the kind must be 'catmull-rom' or 'bezier', got {}", js_text(v))),
            };
            let points = count(what, "points", number("points", "points")?, 3.0)?;
            let control = read_points(what, "the control points", given("control"), least_control(kind.unwrap_or(SplineKind::CatmullRom)))?;
            ProfileSpec::Spline { spline: ProfileSpecSpline { control, points, kind } }
        }
        "mirror" => {
            names(&["half", "axis"], 1)?;
            let axis = match given("axis") {
                None => None,
                Some(Value::Str(s)) if MirrorProfileAxis::from_name(s).is_some() => MirrorProfileAxis::from_name(s),
                v => return refused(what, format!("the axis must be 'u' or 'v', got {}", js_text(v))),
            };
            ProfileSpec::Mirror { mirror: ProfileSpecMirror { half: read_points(what, "the half", given("half"), 3)?, axis } }
        }
        _ => {
            names(&["points", "chamfer"], 2)?;
            let points = read_points(what, "the points", given("points"), 3)?;
            let chamfer = match given("chamfer") {
                Some(Value::List(l)) if l.len() == points.len() => Chamfer::Each(l.iter().enumerate().map(|(i, x)| read_finite(what, &format!("chamfer {i}"), Some(x))).collect::<Result<_, _>>()?),
                Some(Value::List(l)) => return refused(what, format!("the polygon has {} corners but {} chamfers were given; give one each or a single number", points.len(), l.len())),
                v => Chamfer::One(read_finite(what, "the chamfer", v)?),
            };
            ProfileSpec::Chamfered { chamfered: ProfileSpecChamfered { points, chamfer } }
        }
    })
}

/// The checked, counter-clockwise points of a ProfileSpec; `what` names the section in a refusal.
pub fn profile_of(spec: &ProfileSpec, what: &str) -> Result<Vec<Vec2>, SohError> {
    match spec {
        ProfileSpec::Vec2s(l) => finish(what, &point_list(what, "the profile", l, 3)?),
        ProfileSpec::RoundedRect { rounded_rect: b } => rounded_rect(what, b.width, b.height, &b.radius, b.segments),
        ProfileSpec::Ellipse { ellipse: b } => ellipse(what, b.width, b.height, b.segments),
        ProfileSpec::Spline { spline: b } => spline(what, &b.control, &SplineProfileOpts { points: b.points, kind: b.kind }),
        ProfileSpec::Mirror { mirror: b } => mirror(what, &b.half, b.axis),
        ProfileSpec::Chamfered { chamfered: b } => chamfered(what, &b.points, &b.chamfer),
    }
}
