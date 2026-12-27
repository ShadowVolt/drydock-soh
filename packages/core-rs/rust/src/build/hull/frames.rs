// SPDX-License-Identifier: MIT
//! The planes a loft's sections stand on (build/hull/frames.ts): square frames along an axis or a path, the checks that
//! they don't cross, and a smooth curve through points.

// The comparisons are the original's, NaN and all.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::build::hull::kernel::{triangles_meet, Tri, TriGrid};
use crate::build::shapes::MIN_EDGE_FT;
use crate::companion::Axis;
use crate::format::errors::SohError;
use crate::geometry::rasterise::FUZZ;
use crate::js::jsmath::{acos, cos, hypot2};
use crate::js::jsnum::{js_max, js_min, js_round, parse_js_number, to_fixed, to_js_string, to_locale_en_us, to_precision};
use crate::planned::Makers;
use crate::vec3::{add, cross, distance, dot, length as len, scale, sub, unit_recip as unit, Vec2, Vec3};
use std::collections::HashSet;
use std::f64::consts::PI;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Where a section sits: its profile's point (a, b) is origin + a u + b v. u and v are unit and square to each other; the loft runs along u × v, so a profile counter-clockwise in (u, v) faces out.
#[derive(Clone)]
pub struct Frame {
    pub origin: Vec3,
    pub u: Vec3,
    pub v: Vec3,
}

#[derive(Clone)]
pub struct AheadOfPlanePlane {
    pub point: Vec3,
    pub normal: Vec3,
}

#[derive(Clone)]
pub struct PathFramesResult {
    pub origin: Vec3,
    pub u: Vec3,
    pub v: Vec3,
    pub stretch: Vec2,
}

#[derive(Clone)]
pub struct SampleThroughResult {
    pub points: Vec<Vec3>,
    pub span: Vec<f64>,
    pub frac: Vec<f64>,
    pub lengths: Vec<f64>,
}

/// A point for a message, in the design's own coordinates.
pub fn point_text(p: &Vec3) -> String {
    let [x, y, z] = p.map(|x| to_fixed(js_round(x * 10.0) / 10.0 + 0.0, 1));
    format!("({x}, {y}, {z})")
}

/// How far a frame's u and v may be from unit length, and from square to each other, before Gram-Schmidt re-normalization.
pub const AXIS_TOL: f64 = 1e-3;
/// The most pairs of triangles the check for a loft through itself looks at.
pub const MAX_SWEEP_PAIRS: usize = 2_000_000;
/// The most a section may be stretched across a bend unless told otherwise.
pub const DEFAULT_MAX_MITRE: f64 = 2.0;
const REVERSAL_TOL: f64 = 1e-9;
/// Steps the length of a curve is measured in, between two of its points.
const STEPS_PER_SPAN: usize = 256;

/// The point with -0 made 0.
fn clean0(a: &Vec3) -> Vec3 {
    a.map(|x| x + 0.0)
}

/// The frames loft() places sections on along `axis`, one at each place in `at`: the profile's (u, v) and the axis right-handed, as loft's onAxis has it ((x, y) for z, (y, z) for x, (z, x) for y).
pub fn axis_frames(axis: Axis, at: &[f64]) -> Vec<Frame> {
    at.iter()
        .map(|w| {
            let p = w + 0.0;
            let (origin, u, v) = match axis {
                Axis::Z => ([0.0, 0.0, p], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
                Axis::X => ([p, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
                Axis::Y => ([0.0, p, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
            };
            Frame { origin, u, v }
        })
        .collect()
}

/// Profile point `q` placed on frame `f`, -0 made 0.
pub fn on_frame(f: &Frame, q: &Vec2) -> Vec3 {
    [0, 1, 2].map(|k| f.origin[k] + q[0] * f.u[k] + q[1] * f.v[k] + 0.0)
}

/// The index of the first of `points` that isn't strictly ahead of `plane` (more than FUZZ along its normal, which needn't be unit), or null when all are.
pub fn ahead_of_plane(points: &[Vec3], plane: &AheadOfPlanePlane) -> Option<f64> {
    let l = len(&plane.normal);
    points.iter().position(|p| !(dot(&sub(p, &plane.point), &plane.normal) > FUZZ * l)).map(|i| i as f64)
}

/// Checks that `f`'s `u` and `v` are within `AXIS_TOL` of unit length and orthogonal, and returns an orthonormal copy (with `-0` made `0`) via Gram-Schmidt.
pub fn orthonormalize_frame(what: &str, frame_label: &str, f: &Frame) -> Result<Frame, SohError> {
    let (lu, lv, uv) = (len(&f.u), len(&f.v), dot(&f.u, &f.v));
    if !((lu - 1.0).abs() <= AXIS_TOL && (lv - 1.0).abs() <= AXIS_TOL && uv.abs() <= AXIS_TOL) {
        let [lu, lv, uv] = [lu, lv, uv].map(|x| to_js_string(parse_js_number(&to_precision(x, 6))));
        return Err(SohError::new(format!("{what}: {frame_label}'s u and v must be unit length and square to each other (their lengths are {lu} and {lv}, u · v is {uv})")));
    }
    if (lu - 1.0).abs() <= 1e-12 && (lv - 1.0).abs() <= 1e-12 && uv.abs() <= 1e-12 {
        return Ok(Frame { origin: clean0(&f.origin), u: clean0(&f.u), v: clean0(&f.v) });
    }
    let u = clean0(&unit(&f.u));
    let v_orth = sub(&f.v, &scale(&u, dot(&f.v, &u)));
    let v = clean0(&unit(&v_orth));
    Ok(Frame { origin: clean0(&f.origin), u, v })
}

/// What is wrong where sections that cross would not in the opposite order: every one stands behind the one before, so the frames were given against the way
/// the loft runs. None where they really cross. `steps`: sections in one plane with the one before, which say nothing about the way.
pub fn against_direction(frames: &[Frame], profiles: &[Vec<Vec2>], steps: &[usize]) -> Option<String> {
    let placed = |k: usize| -> Vec<Vec3> { profiles[k].iter().map(|q| on_frame(&frames[k], q)).collect() };
    let travel = |k: usize| cross(&frames[k].u, &frames[k].v);
    let clear = |k: usize, of: usize, way: f64| ahead_of_plane(&placed(k), &AheadOfPlanePlane { point: frames[of].origin, normal: scale(&travel(of), way) }).is_none();
    let backward = (1..frames.len()).filter(|k| !steps.contains(k)).all(|k| clear(k, k - 1, -1.0) && clear(k - 1, k, 1.0));
    backward.then(|| {
        let [x, y, z] = travel(0).map(|x| to_js_string(js_round(x * 100.0) / 100.0 + 0.0));
        format!("the frames stand against the loft's direction: it runs along u × v, here ({x}, {y}, {z}); give them in the opposite order")
    })
}

/// Checks and Gram-Schmidt orthonormalizes `frames` (refusing any whose u and v are off by more than `AXIS_TOL`), and refuses any pair of neighbouring sections that cross: a point of section k on or behind section k - 1's plane, or a point of section k - 1 on or ahead ...
pub fn normalize_frames(what: &str, frames: &[Frame], profiles: &[Vec<Vec2>]) -> Result<Vec<Frame>, SohError> {
    let normalized: Vec<Frame> = frames.iter().enumerate().map(|(k, f)| orthonormalize_frame(what, &format!("frame {k}"), f)).collect::<Result<_, _>>()?;
    let pts: Vec<Vec<Vec3>> = normalized.iter().zip(profiles).map(|(f, p)| p.iter().map(|q| on_frame(f, q)).collect()).collect();
    let travel: Vec<Vec3> = normalized.iter().map(|f| cross(&f.u, &f.v)).collect();
    for k in 1..normalized.len() {
        let ahead = ahead_of_plane(&pts[k], &AheadOfPlanePlane { point: normalized[k - 1].origin, normal: travel[k - 1] });
        let behind = ahead_of_plane(&pts[k - 1], &AheadOfPlanePlane { point: normalized[k].origin, normal: scale(&travel[k], -1.0) });
        if let Some(p) = ahead.map(|i| pts[k][i as usize]).or_else(|| behind.map(|i| pts[k - 1][i as usize])) {
            let why = against_direction(&normalized, profiles, &[]).unwrap_or_else(|| format!("sections {} and {k} cross near {}; space them further apart or turn them less", k - 1, point_text(&p)));
            return Err(SohError::new(format!("{what}: {why}")));
        }
    }
    Ok(normalized)
}

/// Refuses frames whose u and v aren't unit and square to each other (within `AXIS_TOL`), and any pair of neighbouring sections that cross.
pub fn check_frames(what: &str, frames: &[Frame], profiles: &[Vec<Vec2>]) -> Result<(), SohError> {
    normalize_frames(what, frames, profiles).map(|_| ())
}

/// Refuses a loft whose sides run through themselves or through a cap.
pub fn check_self_crossing(what: &str, sides: &[Vec<[Vec3; 3]>], caps: &[[Vec3; 3]]) -> Result<(), SohError> {
    let key = |p: &Vec3| p.map(|x| (x + 0.0).to_bits());
    let mut tris: Vec<Tri> = vec![];
    let mut band: Vec<usize> = vec![];
    for (b, ts) in sides.iter().enumerate() {
        tris.extend(ts);
        band.resize(tris.len(), b);
    }
    let first_cap = tris.len();
    tris.extend(caps);
    let band_corners: Vec<HashSet<[u64; 3]>> = sides.iter().map(|ts| ts.iter().flatten().map(key).collect()).collect();
    // For each triangle of a cap, whether it has a corner of each band.
    let cap_touches: Vec<Vec<bool>> = caps.iter().map(|t| band_corners.iter().map(|set| t.iter().any(|p| set.contains(&key(p)))).collect()).collect();
    let grid = TriGrid::new(&tris);
    let pair = |i: usize, j: usize| match j.checked_sub(first_cap) {
        None => band[i].abs_diff(band[j]) >= 2,
        Some(c) => !cap_touches[c][band[i]],
    };
    let mut pairs: Vec<(u32, u32)> = vec![];
    for (i, t) in tris[..first_cap].iter().enumerate() {
        let lo = [0, 1, 2].map(|k| js_min(js_min(t[0][k], t[1][k]), t[2][k]) - FUZZ);
        let hi = [0, 1, 2].map(|k| js_max(js_max(t[0][k], t[1][k]), t[2][k]) + FUZZ);
        pairs.extend(grid.near(&lo, &hi).into_iter().filter(|j| *j as usize > i && pair(i, *j as usize)).map(|j| (i as u32, j)));
        if pairs.len() > MAX_SWEEP_PAIRS {
            return Err(SohError::new(format!(
                "{what}: checking the loft for places where it runs through itself would take over {} triangle pairs; use fewer sections or fewer points in each",
                to_locale_en_us(MAX_SWEEP_PAIRS as f64, 0, 3)
            )));
        }
    }
    match pairs.iter().find(|(i, j)| triangles_meet(&tris[*i as usize], &tris[*j as usize])) {
        None => Ok(()),
        Some((i, _)) => {
            let t = &tris[*i as usize];
            let c = scale(&add(&add(&t[0], &t[1]), &t[2]), 1.0 / 3.0);
            Err(SohError::new(format!("{what}: the loft runs through itself near {}; move or turn the sections there so it clears itself", point_text(&c))))
        }
    }
}

/// Twist-free frames along `path` (a polyline, at least 2 points, each at least MIN_EDGE_FT from the one before), one at each point, each with the stretch its section takes there. - The start frame is square to the first leg, its v ... (`sampled` is false when left out.)
pub fn path_frames(path: &[Vec3], up: Option<&Vec3>, max_mitre: Option<f64>, what: &str, sampled: Option<bool>) -> Result<Vec<PathFramesResult>, SohError> {
    let refuse = |text: String| Err(SohError::new(format!("{what}: {text}")));
    let sampled = sampled.unwrap_or(false);
    let point = if sampled { "sample" } else { "point" };
    let limit = max_mitre.unwrap_or(DEFAULT_MAX_MITRE);
    let least = to_js_string(MIN_EDGE_FT);
    if path.len() < 2 {
        return refuse(format!("a path needs at least 2 points, got {}", path.len()));
    }
    let mut dirs: Vec<Vec3> = Vec::with_capacity(path.len() - 1);
    for (k, w) in path.windows(2).enumerate() {
        let d = sub(&w[1], &w[0]);
        if !(len(&d) >= MIN_EDGE_FT) {
            return refuse(match sampled {
                true => format!("samples {k} and {} of the path's curve are the same point (closer than {least} ft); give the path fewer points", k + 1),
                false => format!("path points {k} and {} are the same point (closer than {least} ft); remove one. A step, two sections at one place, is made with sections along an axis or on frames, not along a path", k + 1),
            });
        }
        dirs.push(unit(&d));
    }
    let t0 = dirs[0];
    let along_z = t0[2].abs() > cos(PI / 180.0);
    let up_dir = up.copied().unwrap_or(if along_z { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] });
    let lift = sub(&up_dir, &scale(&t0, dot(&up_dir, &t0)));
    if !(len(&up_dir) > 0.0) {
        return refuse("up must not be (0, 0, 0); give the direction the section's v should face".into());
    }
    if !(len(&lift) > 1e-6 * len(&up_dir)) {
        return refuse(format!("up {} runs along the path's first leg, so it can't say which way is up; give an up across it", point_text(&up_dir)));
    }
    let mut v = unit(&lift);
    let mut u = cross(&v, &t0);
    let frame = |origin: &Vec3, u: &Vec3, v: &Vec3, stretch: Vec2| PathFramesResult { origin: *origin, u: clean0(u), v: clean0(v), stretch };
    let mut out = Vec::with_capacity(path.len());
    out.push(frame(&path[0], &u, &v, [1.0, 0.0]));
    for k in 1..path.len() - 1 {
        let (a, b) = (dirs[k - 1], dirs[k]);
        let sum = add(&a, &b);
        if !(len(&sum) > REVERSAL_TOL) {
            let how = if sampled { "move the points the curve runs through so it turns round more widely there" } else { "move that point, or add points so it turns round in steps" };
            return refuse(format!("the path turns straight back on itself at {point} {k} {}; {how}", point_text(&path[k])));
        }
        let m = unit(&sum);
        let k2 = 1.0 / dot(&m, &a);
        if k2 > limit * (1.0 + 1e-9) {
            let deg = (acos(js_max(-1.0, js_min(1.0, dot(&a, &b)))) * 180.0) / PI;
            let how = if sampled { "give the path more points, so each of the curve's samples bends less, or raise maxMitre" } else { "add a point there so it bends in two smaller steps, or raise maxMitre" };
            return refuse(format!(
                "the path bends {}° at {point} {k} {}, which would stretch the section there {} times across the bend, more than maxMitre ({}); {how}",
                to_js_string(js_round(deg)),
                point_text(&path[k]),
                to_fixed(k2, 2),
                to_js_string(limit)
            ));
        }
        let (um, vm) = (turn(&u, &a, &m), turn(&v, &a, &m));
        let bend = sub(&b, &a);
        let mut stretch = [1.0, 0.0];
        if k2 > 1.0 && len(&bend) > REVERSAL_TOL {
            let d = unit(&bend);
            stretch = [dot(&d, &um) * k2 + 0.0, dot(&d, &vm) * k2 + 0.0];
        }
        out.push(frame(&path[k], &um, &vm, stretch));
        u = turn(&u, &a, &b);
        v = turn(&v, &a, &b);
    }
    out.push(frame(&path[path.len() - 1], &u, &v, [1.0, 0.0]));
    Ok(out)
}

/// `profile` stretched by a pathFrames `stretch`: each point q moved to q + (|s| − 1)(q · ŝ) ŝ.
pub fn stretch_profile(profile: &[Vec2], stretch: &Vec2) -> Vec<Vec2> {
    let k = hypot2(stretch[0], stretch[1]);
    if k == 1.0 {
        return profile.to_vec();
    }
    let s = [stretch[0] / k, stretch[1] / k];
    profile
        .iter()
        .map(|q| {
            let w = (k - 1.0) * (q[0] * s[0] + q[1] * s[1]);
            [q[0] + w * s[0] + 0.0, q[1] + w * s[1] + 0.0]
        })
        .collect()
}

/// `points` points along a centripetal Catmull-Rom curve through `control` (at least 2, each at least MIN_EDGE_FT from the one before), evenly spaced by arc length, the first and last exactly the end controls.
pub fn sample_through(control: &[Vec3], points: f64, what: &str) -> Result<SampleThroughResult, SohError> {
    let n = control.len();
    let refuse = |text: String| Err(SohError::new(format!("{what}: {text}")));
    if n < 2 {
        return refuse(format!("a path through control points needs at least 2, got {n}"));
    }
    if !(points.is_finite() && points.fract() == 0.0) || points < 2.0 {
        return refuse(format!("the path's points must be a whole number of at least 2, got {}", to_js_string(points)));
    }
    for (i, w) in control.windows(2).enumerate() {
        if !(distance(&w[1], &w[0]) >= MIN_EDGE_FT) {
            return refuse(format!("control points {i} and {} of the path are the same point (closer than {} ft); remove one", i + 1, to_js_string(MIN_EDGE_FT)));
        }
    }
    // The control points with one more at each end, as far past it as its neighbor is before it: point i is at i + 1.
    let mut c = Vec::with_capacity(n + 2);
    c.push(sub(&scale(&control[0], 2.0), &control[1]));
    c.extend(control);
    c.push(sub(&scale(&control[n - 1], 2.0), &control[n - 2]));
    let curve = |span: usize, t: f64| catmull_rom3(&c[span], &c[span + 1], &c[span + 2], &c[span + 3], t);
    // The length so far at each step, a row a span.
    let mut cum: Vec<Vec<f64>> = Vec::with_capacity(n - 1);
    let mut total = 0.0;
    for s in 0..n - 1 {
        let mut row = Vec::with_capacity(STEPS_PER_SPAN + 1);
        row.push(total);
        let mut prev = control[s];
        for i in 1..=STEPS_PER_SPAN {
            let p = if i == STEPS_PER_SPAN { control[s + 1] } else { curve(s, i as f64 / STEPS_PER_SPAN as f64) };
            total += distance(&p, &prev);
            row.push(total);
            prev = p;
        }
        cum.push(row);
    }
    let mut out = SampleThroughResult { points: vec![], span: vec![], frac: vec![], lengths: vec![] };
    let mut put = |p: Vec3, span: usize, frac: f64| {
        out.points.push(p);
        out.span.push(span as f64);
        out.frac.push(frac);
    };
    put(control[0], 0, 0.0);
    let mut j = 1.0;
    while j < points - 1.0 {
        let d = (total * j) / (points - 1.0);
        let mut s = 0;
        while s + 2 < n && cum[s + 1][0] <= d {
            s += 1;
        }
        let row = &cum[s];
        let mut i = 1;
        while i < STEPS_PER_SPAN && row[i] < d {
            i += 1;
        }
        let w = (d - row[i - 1]) / (row[i] - row[i - 1]);
        put(clean0(&curve(s, ((i - 1) as f64 + w) / STEPS_PER_SPAN as f64)), s, (d - row[0]) / (row[STEPS_PER_SPAN] - row[0]));
        j += 1.0;
    }
    put(control[n - 1], n - 2, 1.0);
    out.lengths = cum.iter().map(|row| row[STEPS_PER_SPAN] - row[0]).collect();
    Ok(out)
}

// ------------------------------------------------------------------ the parts

fn reflect(x: &Vec3, n: &Vec3) -> Vec3 {
    sub(x, &scale(n, (2.0 * dot(x, n)) / dot(n, n)))
}

/// `x` turned by the shortest turn that takes the unit vector `a` to `b`.
fn turn(x: &Vec3, a: &Vec3, b: &Vec3) -> Vec3 {
    reflect(&reflect(x, a), &add(a, b))
}

/// The point a share `t` of the way from p1 to p2 on the centripetal Catmull-Rom curve through the four.
fn catmull_rom3(p0: &Vec3, p1: &Vec3, p2: &Vec3, p3: &Vec3, t: f64) -> Vec3 {
    let k1 = distance(p1, p0).sqrt();
    let k2 = k1 + distance(p2, p1).sqrt();
    let k3 = k2 + distance(p3, p2).sqrt();
    let x = k1 + t * (k2 - k1);
    let mix = |a: &Vec3, b: &Vec3, ka: f64, kb: f64| crate::vec3::lerp_weighted(a, b, (x - ka) / (kb - ka));
    let (a1, a2, a3) = (mix(p0, p1, 0.0, k1), mix(p1, p2, k1, k2), mix(p2, p3, k2, k3));
    mix(&mix(&a1, &a2, 0.0, k2), &mix(&a2, &a3, k1, k3), k1, k2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square_profile() -> Vec<Vec2> {
        vec![[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]]
    }

    #[test]
    fn five_decimal_rounded_frames_are_accepted_and_orthonormalized() {
        // 5-decimal-rounded rotated basis (~30 deg tilt): |u| ≈ 0.999998, |v| ≈ 0.999998, u·v ≈ -4.5e-6.
        let u = [0.86602, 0.50000, 0.0];
        let v = [-0.50000, 0.86602, 0.0];
        assert!((len(&u) - 1.0).abs() > 1e-9 && (len(&u) - 1.0).abs() < AXIS_TOL);
        let u2 = [0.86602, 0.49999, 0.0];
        let v2 = [-0.50000, 0.86602, 0.0];
        assert!(dot(&u2, &v2).abs() > 1e-9 && dot(&u2, &v2).abs() < AXIS_TOL);

        let frames = vec![
            Frame { origin: [0.0, 0.0, 0.0], u, v },
            Frame { origin: [0.0, 0.0, 5.0], u: u2, v: v2 },
        ];
        let profiles = vec![square_profile(), square_profile()];
        check_frames("test", &frames, &profiles).expect("5-decimal-rounded frames should succeed");
        let norm = normalize_frames("test", &frames, &profiles).expect("normalize_frames should succeed");
        for f in &norm {
            assert!((len(&f.u) - 1.0).abs() < 1e-12, "u not unit: {}", len(&f.u));
            assert!((len(&f.v) - 1.0).abs() < 1e-12, "v not unit: {}", len(&f.v));
            assert!(dot(&f.u, &f.v).abs() < 1e-12, "u and v not orthogonal: {}", dot(&f.u, &f.v));
        }
    }

    #[test]
    fn frames_against_their_direction_are_told_so() {
        // u = x and v = z, so the loft runs along -y.
        let at = |y: f64| Frame { origin: [0.0, y, 0.0], u: [1.0, 0.0, 0.0], v: [0.0, 0.0, 1.0] };
        let why = |ys: &[f64]| check_frames("test", &ys.iter().map(|y| at(*y)).collect::<Vec<_>>(), &vec![square_profile(); ys.len()]).unwrap_err().message;
        for ys in [&[226.0, 252.0][..], &[0.0, 5.0, 10.0, 15.0]] {
            let said = why(ys);
            assert!(said.contains("against the loft's direction") && said.contains("here (0, -1, 0)") && said.contains("opposite order"), "{said}");
            let turned: Vec<Frame> = ys.iter().rev().map(|y| at(*y)).collect();
            check_frames("test", &turned, &vec![square_profile(); ys.len()]).expect("the opposite order builds");
        }
        // One out of place among them: the sections really cross.
        assert!(why(&[10.0, 0.0, 5.0]).contains("cross near"));
        // Turned so far that they cut through each other.
        let turned = Frame { origin: [0.0, -0.1, 0.0], u: [1.0, 0.0, 0.0], v: [0.0, 0.6, 0.8] };
        let said = check_frames("test", &[at(0.0), turned], &[square_profile(), square_profile()]).unwrap_err().message;
        assert!(said.contains("sections 0 and 1 cross near") && said.contains("turn them less"), "{said}");
    }

    #[test]
    fn skewed_non_unit_and_zero_frames_are_refused() {
        let profiles = vec![square_profile(), square_profile()];
        let good = Frame { origin: [0.0, 0.0, 5.0], u: [1.0, 0.0, 0.0], v: [0.0, 1.0, 0.0] };
        let bad_cases = [
            // Zero vector
            Frame { origin: [0.0, 0.0, 0.0], u: [0.0, 0.0, 0.0], v: [0.0, 1.0, 0.0] },
            // Non-unit (> 1e-3 off)
            Frame { origin: [0.0, 0.0, 0.0], u: [1.01, 0.0, 0.0], v: [0.0, 1.0, 0.0] },
            // Skewed (|u·v| > 1e-3)
            Frame { origin: [0.0, 0.0, 0.0], u: [1.0, 0.0, 0.0], v: [0.01, 0.99995, 0.0] },
            // NaN
            Frame { origin: [0.0, 0.0, 0.0], u: [f64::NAN, 0.0, 0.0], v: [0.0, 1.0, 0.0] },
        ];
        for bad in bad_cases {
            assert!(check_frames("test", &[bad, good.clone()], &profiles).is_err());
        }
    }
}
