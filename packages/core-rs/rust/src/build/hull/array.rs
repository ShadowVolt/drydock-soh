// SPDX-License-Identifier: MIT
//! Arrays (build/hull/array.ts): copies of faces along a line (`shapes::array`) or round an axis (radial_array), and the
//! copies of a part that arrayPart makes. Units are feet and degrees.
//!
//! A turn that is a whole multiple of 90 degrees uses exact 0 and 1, and every number of a turned copy has its sign of zero
//! cleared, so a quarter turn of (x, y, z) is exactly (-y, x, z) and never holds -0. No weld follows: copies that must not
//! meet are refused by arrayPart's 'same' mode, never merged.

#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::build::hull::kernel::{closest_on_tri, segment_distance, triangles_meet, Tri, TriGrid};
use crate::build::hull::slice::json_text;
use crate::build::shapes::{array, copy_faces_exact, MAX_ARRAY_COUNT};
use crate::checks::triangle_budget::{max_shape_triangles, over_budget, triangle_count, triangles};
use crate::companion::Axis;
use crate::format::errors::SohError;
use crate::geometry::rasterise::FUZZ;
use crate::given::AxisOrDirection;
use crate::js::jsnum::{js_max, js_min, to_locale_en_us};
use crate::mesh::{Columns, Mesh, MeshBuilder};
use crate::model::args::FromValue;
use crate::model::mat4::{identity, multiply, rotation, translation, Mat4};
use crate::model::names::check_names;
use crate::model::transform::transform_faces;
use crate::planned::Makers;
use crate::vec3::{add, cross, dot, length, scale, sub, Vec3};
use crate::wire::Value;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The line a radial array turns about: its direction (a world axis or any non-zero vector) and a point it passes through (the origin when left out).
#[derive(Clone)]
pub struct TurnAxis {
    pub dir: AxisOrDirection,
    pub through: Option<Vec3>,
}

/// Copies along a line, or round an axis (as radialArray takes it); the first copy is the original.
#[derive(Clone)]
pub enum ArraySpec {
    Line { line: ArraySpecLine },
    Radial { radial: ArraySpecRadial },
}

#[derive(Clone)]
pub struct ArraySpecLine {
    pub count: f64,
    pub step: Vec3,
}

#[derive(Clone)]
pub struct ArraySpecRadial {
    pub count: f64,
    pub axis: AxisOrDirection,
    pub through: Option<Vec3>,
    pub sweep_deg: Option<f64>,
}

#[derive(Clone, Default)]
pub struct RadialArrayOpts {
    pub sweep_deg: Option<f64>,
}

/// An ArraySpec checked: which form it is, the count (2 to MAX_ARRAY_COUNT: one copy is the part itself), and the form's own values.
pub struct CheckedArray {
    pub count: f64,
    /// Each copy's matrix, the first the identity.
    pub matrices: Vec<Mat4>,
    spec: ArraySpec,
}

impl CheckedArray {
    /// The copies of `faces`, as `array` or radial_array makes them.
    pub fn faces(&self, faces: &Arc<Mesh>) -> Result<Arc<Mesh>, SohError> {
        match &self.spec {
            ArraySpec::Line { line } => array(faces, line.count, &line.step),
            ArraySpec::Radial { radial: r } => radial_array(faces, r.count, &TurnAxis { dir: r.axis, through: r.through }, &RadialArrayOpts { sweep_deg: r.sweep_deg }),
        }
    }
}

#[derive(Clone)]
pub struct MeetingCopiesResult {
    pub a: usize,
    pub b: usize,
    pub at: Vec3,
    pub touch: bool,
}

fn refused<T>(what: &str, text: String) -> Result<T, SohError> {
    Err(SohError::new(format!("{what}: {text}")))
}

fn read_vec3(v: Option<&Value>) -> Option<Vec3> {
    match v {
        Some(Value::List(l)) => match l.as_slice() {
            [Value::Num(x), Value::Num(y), Value::Num(z)] if [x, y, z].iter().all(|c| c.is_finite()) => Some([*x, *y, *z]),
            _ => None,
        },
        _ => None,
    }
}

fn vec3_value(p: &Vec3) -> Value {
    Value::List(p.iter().map(|x| Value::Num(*x)).collect())
}

/// `count` checked: a whole number from `min` to MAX_ARRAY_COUNT.
fn check_count(count: Option<&Value>, min: f64, what: &str) -> Result<f64, SohError> {
    match count {
        Some(Value::Num(n)) if n.trunc() == *n && *n >= min && *n <= MAX_ARRAY_COUNT => Ok(*n),
        v => refused(what, format!("count must be a whole number from {min} to {MAX_ARRAY_COUNT}, got {}", json_text(v))),
    }
}

/// The axis as a direction and its point, refused when it is a vector of no length.
fn check_axis(axis: &AxisOrDirection, through: Option<Vec3>, what: &str) -> Result<(Vec3, Vec3), SohError> {
    let dir = match axis {
        AxisOrDirection::Axis(Axis::X) => [1.0, 0.0, 0.0],
        AxisOrDirection::Axis(Axis::Y) => [0.0, 1.0, 0.0],
        AxisOrDirection::Axis(Axis::Z) => [0.0, 0.0, 1.0],
        AxisOrDirection::Direction(d) => {
            let l = length(d);
            if !(l > 0.0) || !l.is_finite() {
                return refused(what, format!("the axis must not be zero length, got {}", json_text(Some(&vec3_value(d)))));
            }
            *d
        }
    };
    Ok((dir, through.unwrap_or([0.0; 3])))
}

/// The sweep in degrees (360 when left out) checked for `count` copies.
fn check_sweep(sweep_deg: Option<f64>, count: f64, what: &str) -> Result<f64, SohError> {
    let Some(x) = sweep_deg else { return Ok(360.0) };
    let shown = json_text(Some(&Value::Num(x)));
    if !x.is_finite() {
        return refused(what, format!("sweepDeg must be a number of degrees, got {shown}"));
    }
    if x.abs() > 360.0 {
        return refused(what, format!("sweepDeg must be at most 360 degrees either way, got {shown}"));
    }
    if x == 0.0 && count > 1.0 {
        return refused(what, format!("a sweepDeg of 0 would stack {count} copies on each other; give the angle the copies are spread over, up to 360"));
    }
    Ok(x)
}

/// The turn of copy `k` of `count`, degrees: k whole shares of the sweep when it is a full circle (no copy at the end), else spread so both ends get a copy.
fn turn_of(k: f64, count: f64, sweep_deg: f64) -> f64 {
    if sweep_deg.abs() == 360.0 {
        (k * sweep_deg) / count
    } else if count == 1.0 {
        0.0
    } else {
        (k * sweep_deg) / (count - 1.0)
    }
}

/// The matrix of a right-handed turn by `degrees` about the line through `through` along `dir`.
fn turn_matrix(dir: &Vec3, through: &Vec3, degrees: f64) -> Result<Mat4, SohError> {
    let r = rotation(dir, degrees)?;
    if *through == [0.0; 3] {
        return Ok(r);
    }
    Ok(multiply(&translation(through), &multiply(&r, &translation(&scale(through, -1.0)))))
}

/// `faces` with every sign of zero cleared.
pub fn clear_negative_zero(faces: &Arc<Mesh>) -> Arc<Mesh> {
    let mut c = Columns::of(faces);
    let clear = |p: &Vec3| p.map(|x| x + 0.0);
    c.pos = faces.shape.pos.map(clear);
    c.nrm = faces.nrm.map(clear);
    c.finish(Some(faces))
}

/// The copies' matrices of a radial array: the checked axis, count and sweep.
fn radial_matrices(count: f64, dir: &Vec3, through: &Vec3, sweep_deg: f64) -> Result<Vec<Mat4>, SohError> {
    (0..count as u32).map(|k| if k == 0 { Ok(identity()) } else { turn_matrix(dir, through, turn_of(f64::from(k), count, sweep_deg)) }).collect()
}

/// Triangles `per` times `count` against the most one call may build, said before any copy is made.
pub fn check_budget(per: f64, count: f64, what: &str) -> Result<(), SohError> {
    if per * count > max_shape_triangles() {
        return Err(over_budget(what, &format!("{} copies of {} make {}", to_locale_en_us(count, 0, 3), triangles(per), triangles(per * count)), Some(". Use fewer copies or a simpler shape"), None));
    }
    Ok(())
}

/// `count` (1 to MAX_ARRAY_COUNT) copies of `faces` turned about the line through `axis.through` (the origin when left out) along `axis.dir` ('x', 'y', 'z' or a direction): copy k by k * 360 / count degrees when `opts.sweep_deg` is 360 (or left out), so no copy sits at the end of the circle, else by k * sweepDeg / (count - 1), so both ends get a copy. A sweep may be negative to turn the other way. Turns that are whole multiples of 90 degrees are exact, with no -0. Normals turn with the faces. The copies' triangles are counted before any is made; a zero axis, a sweepDeg of 0 with more than one copy, and a sweep past 360 either way are refused. The first copy equals the input.
pub fn radial_array(faces: &Arc<Mesh>, count: f64, axis: &TurnAxis, opts: &RadialArrayOpts) -> Result<Arc<Mesh>, SohError> {
    let what = "can't make a radial array";
    check_count(Some(&Value::Num(count)), 1.0, what)?;
    let (dir, through) = check_axis(&axis.dir, axis.through, what)?;
    let sweep = check_sweep(opts.sweep_deg, count, what)?;
    let per = triangle_count(faces);
    check_budget(f64::from(per), count, what)?;
    let mut out = MeshBuilder::new(per as usize * count as usize, faces.faces() as usize * count as usize);
    for (k, m) in radial_matrices(count, &dir, &through, sweep)?.iter().enumerate() {
        let copy = if k == 0 { copy_faces_exact(faces) } else { clear_negative_zero(&transform_faces(faces, m)?) };
        out.copy_faces(&copy, 0..copy.faces());
    }
    Ok(out.finish(None))
}

/// `place` begins the refusal: "can't array part 5".
impl FromValue for ArraySpec {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let Value::Obj(spec) = v else { return refused(place, "the spec must be { line: { count, step } } or { radial: { count, axis } }".into()) };
        check_names(spec, &["line", "radial"], "the spec", place, &[], None)?;
        let forms: Vec<_> = spec.iter().collect();
        let [(form, body)] = forms.as_slice() else {
            return refused(place, "the spec must have exactly one of line or radial: { line: { count, step } } or { radial: { count, axis, through?, sweepDeg? } }".into());
        };
        let Value::Obj(o) = body else { return refused(place, format!("{form} must be an object of names and values")) };
        if **form == "line" {
            check_names(o, &["count", "step"], "line", place, &[], None)?;
            let count = check_count(o.get("count"), 2.0, place)?;
            let Some(step) = read_vec3(o.get("step")) else { return refused(place, format!("step must be [x, y, z], three numbers, got {}", json_text(o.get("step")))) };
            return Ok(ArraySpec::Line { line: ArraySpecLine { count, step } });
        }
        check_names(o, &["count", "axis", "through", "sweepDeg"], "radial", place, &[], None)?;
        let count = check_count(o.get("count"), 2.0, place)?;
        let axis = match o.get("axis") {
            Some(Value::Str(s)) if s == "x" => AxisOrDirection::Axis(Axis::X),
            Some(Value::Str(s)) if s == "y" => AxisOrDirection::Axis(Axis::Y),
            Some(Value::Str(s)) if s == "z" => AxisOrDirection::Axis(Axis::Z),
            v => match read_vec3(v) {
                Some(d) => AxisOrDirection::Direction(d),
                None => return refused(place, format!("the axis must be 'x', 'y', 'z' or a direction [x, y, z], got {}", json_text(v))),
            },
        };
        check_axis(&axis, None, place)?;
        let through = match o.get("through") {
            None | Some(Value::Undef) => None,
            v => match read_vec3(v) {
                Some(p) => Some(p),
                None => return refused(place, format!("through must be a point [x, y, z], got {}", json_text(v))),
            },
        };
        let sweep_deg = match o.get("sweepDeg") {
            None | Some(Value::Undef | Value::Null) => None,
            Some(Value::Num(x)) => Some(*x),
            v => return refused(place, format!("sweepDeg must be a number of degrees, got {}", json_text(v))),
        };
        Ok(ArraySpec::Radial { radial: ArraySpecRadial { count, axis, through, sweep_deg } })
    }
}

/// `spec` checked for `what`: the count and values of its form.
pub fn checked_array(spec: &ArraySpec, what: &str) -> Result<CheckedArray, SohError> {
    match spec {
        ArraySpec::Line { line } => {
            let count = check_count(Some(&Value::Num(line.count)), 2.0, what)?;
            if !line.step.iter().all(|x| x.is_finite()) {
                return refused(what, format!("step must be [x, y, z], three numbers, got {}", json_text(Some(&vec3_value(&line.step)))));
            }
            if line.step == [0.0; 3] {
                return refused(what, "the step must not be zero, or the copies would stack on each other".into());
            }
            let step = line.step.map(|x| x + 0.0);
            let matrices = (0..count as u32).map(|k| translation(&scale(&step, f64::from(k)))).collect();
            Ok(CheckedArray { count, matrices, spec: ArraySpec::Line { line: ArraySpecLine { count, step } } })
        }
        ArraySpec::Radial { radial: r } => {
            let count = check_count(Some(&Value::Num(r.count)), 2.0, what)?;
            let (dir, through) = check_axis(&r.axis, r.through, what)?;
            let sweep = check_sweep(r.sweep_deg, count, what)?;
            let radial = ArraySpecRadial { count, axis: AxisOrDirection::Direction(dir), through: Some(through), sweep_deg: Some(sweep) };
            Ok(CheckedArray { count, matrices: radial_matrices(count, &dir, &through, sweep)?, spec: ArraySpec::Radial { radial } })
        }
    }
}

/// Checks `spec` for `what`: the names, count and values of its one form, refusing anything else.
pub fn check_array_spec(spec: &Value, what: &str) -> Result<CheckedArray, SohError> {
    checked_array(&ArraySpec::from_value(spec, what)?, what)
}

/// One point two triangles that meet have in common, or very near it: where the two come closest.
fn meeting_point(a: &Tri, b: &Tri) -> Vec3 {
    let mut best = (f64::INFINITY, a[0]);
    let mut consider = |d: f64, p: Vec3| {
        if d < best.0 {
            best = (d, p);
        }
    };
    let to_tri = |p: &Vec3, t: &Tri| {
        let q = closest_on_tri(p, t);
        (length(&sub(&q, p)), q)
    };
    for i in 0..3 {
        let (a0, a1) = (&a[i], &a[(i + 1) % 3]);
        for j in 0..3 {
            let (b0, b1) = (&b[j], &b[(j + 1) % 3]);
            let s = segment_distance(a0, a1, b0, b1);
            consider(s.d, scale(&add(&add(a0, &scale(&sub(a1, a0), s.s)), &add(b0, &scale(&sub(b1, b0), s.t))), 0.5));
        }
        for (p, t) in [(a0, b), (&b[i], a)] {
            let (d, q) = to_tri(p, t);
            consider(d, scale(&add(p, &q), 0.5));
        }
        // An edge of one that passes through the other's face.
        for (p0, p1, t) in [(a0, a1, b), (&b[i], &b[(i + 1) % 3], a)] {
            let n = cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]));
            let (sp, sq) = (dot(&n, &sub(p0, &t[0])), dot(&n, &sub(p1, &t[0])));
            if sp != sq && ((sp >= 0.0 && sq <= 0.0) || (sp <= 0.0 && sq >= 0.0)) {
                let x = add(p0, &scale(&sub(p1, p0), sp / (sp - sq)));
                consider(to_tri(&x, t).0, x);
            }
        }
    }
    best.1
}

/// How near two triangles that don't meet come (corner to triangle and edge to edge), and a point of the first where they are nearest.
fn nearest(a: &Tri, b: &Tri) -> (f64, Vec3) {
    let mut best = (f64::INFINITY, a[0]);
    let mut take = |d: f64, at: Vec3| {
        if d < best.0 {
            best = (d, at);
        }
    };
    for k in 0..3 {
        let next = &a[(k + 1) % 3];
        take(length(&sub(&closest_on_tri(&a[k], b), &a[k])), a[k]);
        let q = closest_on_tri(&b[k], a);
        take(length(&sub(&q, &b[k])), q);
        for l in 0..3 {
            take(segment_distance(&a[k], next, &b[l], &b[(l + 1) % 3]).d, scale(&add(&a[k], next), 0.5));
        }
    }
    best
}

/// The two copies among `copies` (lists of faces) that meet, as { a, b, at } with a < b, or None when none do. Meeting is triangles_meet's: touching counts, a shared corner included, and copies sharing a face meet. Of the pairs that meet, the one with the highest-numbered copies is given, the highest b first and then the highest a; `at` is a point where they come together. With `near` (feet; 0 when left out), copies that don't meet but come within that of each other count too (`touch` false for those): the hull tools leave no two points under SNAP_FT apart. A TriGrid over every copy's triangles finds the candidates, so the work follows the triangles that lie near each other, not every pair of copies.
pub fn meeting_copies(copies: &[Arc<Mesh>], near: Option<f64>) -> Option<MeetingCopiesResult> {
    let near = near.unwrap_or(0.0);
    let mut tris: Vec<Tri> = vec![];
    let mut owner: Vec<usize> = vec![];
    let mut first = vec![0];
    for (c, m) in copies.iter().enumerate() {
        tris.extend(m.shape.pos.view().tris().map(|t| t.map(|p| *p)));
        owner.resize(tris.len(), c);
        first.push(tris.len());
    }
    if tris.is_empty() {
        return None;
    }
    let grid = TriGrid::new(&tris);
    // Copies from the last: the first copy that has a triangle meeting an earlier copy settles b, and a is the highest of
    // those it meets.
    let pad = FUZZ + near;
    for b in (1..copies.len()).rev() {
        let mut found: Option<MeetingCopiesResult> = None;
        for t in &tris[first[b]..first[b + 1]] {
            let lo = [0, 1, 2].map(|k| js_min(js_min(t[0][k], t[1][k]), t[2][k]) - pad);
            let hi = [0, 1, 2].map(|k| js_max(js_max(t[0][k], t[1][k]), t[2][k]) + pad);
            for j in grid.near(&lo, &hi) {
                let other = &tris[j as usize];
                let a = owner[j as usize];
                if a >= b || found.as_ref().is_some_and(|f| a <= f.a) {
                    continue;
                }
                if triangles_meet(t, other) {
                    found = Some(MeetingCopiesResult { a, b, at: meeting_point(t, other), touch: true });
                } else if near > 0.0 {
                    let (d, at) = nearest(t, other);
                    if d < near {
                        found = Some(MeetingCopiesResult { a, b, at, touch: false });
                    }
                }
            }
        }
        if found.is_some() {
            return found;
        }
    }
    None
}
