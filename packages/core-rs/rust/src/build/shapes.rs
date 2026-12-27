// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Primitive and shape builders: closed solids in the game's winding, for hulls and for the voids and rooms later built
//! from them. Units are feet; z is up.
//!
//! How a solid is stored. Every builder first makes flat polygons, each with its corners counter-clockwise seen from
//! outside, and `PolygonFaces` turns each into faces:
//! - a triangle becomes a tri face (type 1);
//! - four corners that are coplanar (the fourth within a tenth of the game's FUZZ of the first triangle's plane, the test
//!   AuScFaceQuad::IsPlane makes, OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:2433-2441) and strictly convex become a
//!   quad face (type 2), stored as `box_faces` stores one;
//! - any other four corners become two tri faces, split along a diagonal that leaves neither triangle collapsed.
//!
//! Larger flat polygons (caps) are ear-clipped into tri faces first. A triangle's UVs are its corners projected onto its
//! plane and scaled to 0..1. Every builder's last step is `clean_faces`; `mirror` is an exact reflection and doesn't clean.
//!
//! Normals. Flat shading gives every corner its face's flat outward normal. The round builders shade smooth by default,
//! each side corner lit from the shape; caps, and the ends of a part-turn revolve, stay flat. Where the surface is known
//! the normal is its exact one; a revolve's profile and a loft's sections are known only by their points, so there a
//! corner's normal is its edge's own, averaged with the neighbor's where they bend by less than SMOOTH_CREASE_DEG. A
//! smooth normal more than 89 degrees from its triangle's own is not used.
//!
//! What a caller gives as plain data (`{ shape, args }`) is read in shape_args.rs, with the checks here.

// A comparison is written as the original has it: a NaN goes where it went.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::build::clean::clean_faces;
use crate::build::hull::fold::flat_together;
use crate::checks::triangle_budget::{max_shape_triangles, over_budget, triangle_count, triangles};
use crate::companion::Axis;
use crate::format::build::box_faces;
use crate::format::errors::SohError;
use crate::geometry::normals::{fallback_min_dot, SMOOTH_CREASE_DEG};
use crate::geometry::rasterise::{tri_collapsed, tri_normal, FUZZ};
use crate::given::OrAuto;
use crate::js::jsmath::{cos, hypot2};
use crate::js::jsnum::{fround, js_max, js_min, js_sign, to_js_string, to_locale_en_us};
use crate::mesh::{Around, Hint, Mesh, MeshBuilder};
use crate::model::args::js_text;
use crate::model::mat4::{cos_sin, translation};
use crate::model::transform::{same_number, transform_faces};
use crate::planned::Makers;
use crate::texture::strips::{divide_lengthwise, TriangleLimit, MAX_STRIPS};
use crate::vec3::{add, area_twice, cross, dot, length, newell, same_point, scale, sub, unit_recip as unit, Vec2, Vec3};
use crate::wire::Value;
use std::f64::consts::PI;
use std::sync::{Arc, LazyLock};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

pub const DEFAULT_SEGMENTS: f64 = 16.0;

pub const MIN_SEGMENTS: f64 = 3.0;

pub const DEFAULT_RINGS: f64 = 8.0;

pub const MIN_RINGS: f64 = 2.0;

/// The most segments a round shape may have.
pub const MAX_SEGMENTS: f64 = 256.0;

/// The most rings a sphere may have.
pub const MAX_RINGS: f64 = 128.0;

/// The most sides a torus's tube may have.
pub const MAX_SIDES: f64 = 128.0;

/// The most corners a profile given to revolve may have.
pub const MAX_REVOLVE_POINTS: f64 = 128.0;

/// The most points one profile given to extrude or loft may have.
pub const MAX_PROFILE_POINTS: f64 = 512.0;

/// The most points a loft's sections may have in all (sections times points).
pub const MAX_LOFT_POINTS: f64 = 8192.0;

/// The shortest edge a builder makes, in feet.
pub const MIN_EDGE_FT: f64 = 10.0 * FUZZ;

/// The most copies array makes.
pub const MAX_ARRAY_COUNT: f64 = 1000.0;

named! {
    /// How a round builder lights its corners: 'smooth' (the default) by the surface's normal there, or 'flat' by its face's own.
    pub enum Shading {
        Smooth = "smooth",
        Flat = "flat",
    }
}

named! {
    pub enum WedgeSlope {
        PosX = "x+",
        NegX = "x-",
        PosY = "y+",
        NegY = "y-",
    }
}

/// The round builders' last, optional argument.
#[derive(Clone, Default)]
pub struct ShadingOpts {
    pub shading: Option<Shading>,
}

#[derive(Clone)]
pub struct TriangulateProfileResult {
    pub profile: Vec<Vec2>,
    pub tris: Vec<[u32; 3]>,
}

#[derive(Clone)]
pub struct LoftSection {
    pub profile: Vec<Vec2>,
    pub at: f64,
}

#[derive(Clone, Default)]
pub struct LoftOpts {
    pub lengthwise_strips: Option<OrAuto>,
    pub shading: Option<Shading>,
}

/// A loft's polygons (each counter-clockwise seen from outside): first `sides` side quads, then the caps' triangles;
/// `normal_at(side, corner)`, the smooth normal at a side's corner (see `loft_normal`); and `count` sections of `points`
/// points each, placed by `pt(s, j)` (j taken round the section).
pub struct LoftShape<'a> {
    pub polys: Vec<Vec<Vec3>>,
    pub sides: f64,
    /// How many of the caps' triangles are the start's; the rest are the end's.
    pub start_cap: usize,
    pub normal_at: Box<dyn Fn(f64, u32) -> Vec3 + 'a>,
    pub count: f64,
    pub points: f64,
    pub pt: Box<dyn Fn(f64, u32) -> Vec3 + 'a>,
}

#[derive(Clone)]
pub struct LoftFacesResult {
    pub faces: Arc<Mesh>,
    pub sides: Vec<u32>,
}

#[derive(Clone)]
pub struct LoftShapeSection {
    pub profile: Vec<Vec2>,
    pub at: f64,
}

// ------------------------------------------------------------------ faces

/// Whether a triangle has no area, so that no face can be made of it.
pub(crate) fn collapsed(a: &Vec3, b: &Vec3, c: &Vec3) -> bool {
    tri_collapsed(&[*a, *b, *c]) || !(length(&cross(&sub(b, a), &sub(c, a))) > 0.0)
}

/// Whether four corners (counter-clockwise about `n`) make a quad the game takes as planar, and strictly convex.
pub fn is_good_quad(c: &[Vec3], n: &Vec3) -> bool {
    for k in 0..4 {
        let (a, b, d) = (&c[k], &c[(k + 1) % 4], &c[(k + 2) % 4]);
        if !(dot(&cross(&sub(b, a), &sub(d, b)), n) > 0.0) {
            return false;
        }
    }
    let t1 = [c[0], c[3], c[2]];
    if tri_collapsed(&t1) || tri_collapsed(&[c[2], c[1], c[0]]) {
        return false;
    }
    dot(&sub(&c[1], &c[0]), &tri_normal(&t1)).abs() <= FUZZ / 10.0
}

/// The smooth normal at a corner of the polygon being made, by the corner's place in it.
type Light<'a> = &'a dyn Fn(usize) -> Vec3;

/// The hint of a face, by its flat normal.
type HintOf<'a> = &'a dyn Fn(&Vec3) -> Hint;

/// Flat polygons made into faces, one after another.
struct PolygonFaces<'a> {
    b: MeshBuilder,
    /// The faces made so far.
    faces: u32,
    what: &'a str,
}

impl<'a> PolygonFaces<'a> {
    fn new(what: &'a str, polys: usize) -> Self {
        PolygonFaces { b: MeshBuilder::new(polys * 2, polys), faces: 0, what }
    }

    fn refuse(&self, why: &str) -> SohError {
        SohError::new(format!("{}: {why}", self.what))
    }

    /// One triangle's corners, lit by `light` where that is within 89 degrees of the triangle's own normal.
    fn corners(&mut self, poly: &[Vec3], t: [(Vec3, Vec2); 3], n: &Vec3, light: Option<Light<'_>>) {
        let Some(light) = light else {
            for (p, uv) in t {
                self.b.corner(p, *n, uv, &[0]);
            }
            return;
        };
        let own = tri_normal(&t.map(|v| v.0));
        for (p, uv) in t {
            // By position: a polygon's corners are distinct, and copied exactly.
            let at = poly.iter().position(|q| same_point(q, &p));
            let lit = at.and_then(|c| {
                let s = light(c);
                let l = length(&s);
                // + 0 turns -0 into 0.
                (l > 0.0 && dot(&s, &own) >= fallback_min_dot() * l).then(|| [s[0] / l + 0.0, s[1] / l + 0.0, s[2] / l + 0.0])
            });
            self.b.corner(p, lit.unwrap_or(*n), uv, &[0]);
        }
    }

    /// A tri face from corners counter-clockwise seen from outside, stored clockwise (the game's winding).
    fn tri(&mut self, poly: &[Vec3], [a, b, c]: [Vec3; 3], hint: Option<HintOf<'_>>, light: Option<Light<'_>>) {
        let n = unit(&cross(&sub(&b, &a), &sub(&c, &a)));
        let e1 = unit(&sub(&b, &a));
        let e2 = cross(&n, &e1);
        let st = [a, b, c].map(|p| [dot(&sub(&p, &a), &e1), dot(&sub(&p, &a), &e2)]);
        let ends = |k: usize, f: fn(f64, f64) -> f64| f(f(st[0][k], st[1][k]), st[2][k]);
        let lo = [ends(0, js_min), ends(1, js_min)];
        let hi = [ends(0, js_max), ends(1, js_max)];
        // The file stores UVs as f32, so they are rounded to f32 here and read back unchanged; ends within 1e-9 snap to 0 or 1.
        let f32_of = |x: f64| if x < 1e-9 { 0.0 } else if x > 1.0 - 1e-9 { 1.0 } else { fround(x) };
        let uv = |k: usize| [f32_of((st[k][0] - lo[0]) / (hi[0] - lo[0])), f32_of((st[k][1] - lo[1]) / (hi[1] - lo[1]))];
        self.corners(poly, [(a, uv(0)), (c, uv(2)), (b, uv(1))], &n, light);
        self.faces = self.b.face(1, &[0], &[], hint.map(|h| h(&n))) + 1;
    }

    /// A flat polygon of 3 or 4 corners, counter-clockwise seen from outside: one face, or two.
    fn polygon(&mut self, p: &[Vec3], hint: Option<HintOf<'_>>, light: Option<Light<'_>>) -> Result<(), SohError> {
        if p.len() != 3 && p.len() != 4 {
            return Err(self.refuse(&format!("a polygon must have 3 or 4 corners, got {}", p.len())));
        }
        for (i, q) in p.iter().enumerate() {
            if !(length(&sub(&p[(i + 1) % p.len()], q)) >= MIN_EDGE_FT) {
                return Err(self.refuse(&format!("it would have an edge shorter than {} ft, too small for the game to keep", to_js_string(MIN_EDGE_FT))));
            }
        }
        let &[a, b, c, d] = p else {
            if collapsed(&p[0], &p[1], &p[2]) {
                return Err(self.refuse("it would have a triangle with no area"));
            }
            self.tri(p, [p[0], p[1], p[2]], hint, light);
            return Ok(());
        };
        let nn = newell(p);
        if length(&nn) > 0.0 {
            let n = unit(&nn);
            if is_good_quad(p, &n) {
                // Stored exactly as box_faces stores one.
                const UVS: [Vec2; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
                self.corners(p, [0, 3, 2].map(|i| (p[i], UVS[i])), &n, light);
                self.corners(p, [2, 1, 0].map(|i| (p[i], UVS[i])), &n, light);
                self.faces = self.b.face(2, &[0], &[], hint.map(|h| h(&n))) + 1;
                return Ok(());
            }
        }
        // Split along a diagonal that leaves neither triangle collapsed nor turned over: both must wind the polygon's way
        // round its normal, so a concave quad (a dart) is split through its reflex corner. When both diagonals do (a bent
        // quad, such as a twisted loft's side), a pair that would fold back is avoided where the other doesn't fold.
        let normal = |t: &[Vec3; 3]| cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]));
        let along = |t: &[Vec3; 3]| !collapsed(&t[0], &t[1], &t[2]) && dot(&normal(t), &nn) > 0.0;
        let folds = |[t, u]: &[[Vec3; 3]; 2]| dot(&unit(&normal(t)), &unit(&normal(u))) < 0.0;
        let first = Some([[a, b, c], [a, c, d]]).filter(|s| s.iter().all(along));
        let second = Some([[b, c, d], [b, d, a]]).filter(|s| s.iter().all(along));
        let split = match (first, second) {
            (Some(x), Some(y)) => if folds(&x) && !folds(&y) { y } else { x },
            (Some(x), None) | (None, Some(x)) => x,
            (None, None) => return Err(self.refuse("it would have a four-sided face with no area, or one that crosses itself")),
        };
        let first = self.faces;
        for t in split {
            self.tri(p, t, hint, light);
        }
        self.b.one_face(first..self.faces);
        Ok(())
    }

    fn done(self) -> Arc<Mesh> {
        self.b.finish(None)
    }
}

/// Faces for flat polygons of 3 or 4 corners, each counter-clockwise seen from outside (see the file comment for what
/// becomes a quad). It doesn't run `clean_faces`: these checks already refuse everything that would drop or split, and
/// each normal is its face's own. (`what` is 'shape' when left out.)
pub fn faces_from_polygons(polys: &[Vec<Vec3>], what: Option<&str>) -> Result<Arc<Mesh>, SohError> {
    let mut out = PolygonFaces::new(what.unwrap_or("shape"), polys.len());
    for p in polys {
        out.polygon(p, None, None)?;
    }
    Ok(out.done())
}

/// A builder's finished faces through `clean_faces`: its last step, after the smooth normals and loft's strips are set.
fn made(faces: &Arc<Mesh>) -> Arc<Mesh> {
    clean_faces(faces).faces
}

/// cos(SMOOTH_CREASE_DEG): two directions closer than this (a larger dot) are one smooth surface.
static COS_CREASE: LazyLock<f64> = LazyLock::new(|| cos((SMOOTH_CREASE_DEG * PI) / 180.0));

// ------------------------------------------------------------------ checks

pub(super) fn refused<T>(what: &str, why: &str) -> Result<T, SohError> {
    Err(SohError::new(format!("{what}: {why}")))
}

pub(super) fn check_vec3(what: &str, name: &str, v: Option<&Vec3>) -> Result<Vec3, SohError> {
    match v {
        Some(v) if v.iter().all(|x| x.is_finite()) => Ok(*v),
        _ => refused(what, &format!("{name} must be three finite numbers")),
    }
}

/// `got` is the value as text, for one that isn't a number.
pub(super) fn check_positive(what: &str, name: &str, v: &Value) -> Result<f64, SohError> {
    match v {
        Value::Num(x) if x.is_finite() && *x > 0.0 => Ok(*x),
        _ => refused(what, &format!("{name} must be a number greater than 0, got {}", js_text(Some(v)))),
    }
}

/// Refuses `v` unless it is a whole number from `min` (to `max` when given), naming `name` and the limits.
pub(super) fn check_count(what: &str, name: &str, v: &Value, min: f64, max: Option<f64>) -> Result<f64, SohError> {
    match v {
        Value::Num(x) if x.is_finite() && x.trunc() == *x && *x >= min && max.is_none_or(|m| *x <= m) => Ok(*x),
        _ => {
            let (got, min) = (js_text(Some(v)), to_js_string(min));
            refused(what, &match max {
                None => format!("{name} must be a whole number of at least {min}, got {got}"),
                Some(max) => format!("{name} must be a whole number from {min} to {}, got {got}", to_js_string(max)),
            })
        }
    }
}

/// A count of steps with its default.
fn steps(what: &str, name: &str, v: Option<f64>, default: f64, min: f64, max: f64) -> Result<f64, SohError> {
    check_count(what, name, &Value::Num(v.unwrap_or(default)), min, Some(max))
}

pub(super) fn check_box(what: &str, min: &Vec3, max: &Vec3) -> Result<(), SohError> {
    for (i, axis) in ["x", "y", "z"].iter().enumerate() {
        if !(max[i] - min[i] >= MIN_EDGE_FT) {
            return refused(what, &format!("max must be above min on every axis ({axis})"));
        }
    }
    Ok(())
}

pub(super) fn check_capsule(what: &str, h: f64, r: f64) -> Result<(), SohError> {
    if h >= 2.0 * r { Ok(()) } else { refused(what, &format!("the height ({}) must be at least twice the radius ({})", to_js_string(h), to_js_string(r))) }
}

pub(super) fn check_tube(what: &str, r: f64, big_r: f64) -> Result<(), SohError> {
    if r < big_r { Ok(()) } else { refused(what, &format!("the tube radius ({}) must be less than the ring radius ({})", to_js_string(r), to_js_string(big_r))) }
}

/// A profile a builder was given, by a caller of the crate or as plain data; it is read where the original first looks at
/// its points, so a call with several faults is refused for the same one.
#[derive(Clone, Copy)]
pub(super) enum Points<'a> {
    Are(&'a [Vec2]),
    Given(Option<&'a Value>),
}

impl Points<'_> {
    /// How many there are; 0 for what isn't a list.
    pub(super) fn len(&self) -> usize {
        match self {
            Points::Are(p) => p.len(),
            Points::Given(Some(Value::List(l))) => l.len(),
            Points::Given(_) => 0,
        }
    }

    fn read(&self, what: &str) -> Result<Vec<Vec2>, SohError> {
        if self.len() < 3 {
            return refused(what, &format!("a profile needs at least 3 points, got {}", self.len()));
        }
        let point = |i: usize| match self {
            Points::Are(p) => Some(p[i]),
            Points::Given(Some(Value::List(l))) => match &l[i] {
                Value::List(q) => match q[..] {
                    [Value::Num(u), Value::Num(v)] => Some([u, v]),
                    _ => None,
                },
                _ => None,
            },
            Points::Given(_) => None,
        };
        (0..self.len()).map(|i| point(i).filter(|q| q[0].is_finite() && q[1].is_finite()).ok_or_else(|| SohError::new(format!("{what}: profile point {i} must be two finite numbers")))).collect()
    }
}

/// An axis a builder was given, read where the original checks it.
#[derive(Clone, Copy)]
pub(super) enum GivenAxis<'a> {
    Is(Axis),
    Given(&'a Value),
}

impl GivenAxis<'_> {
    fn read(&self, what: &str) -> Result<Axis, SohError> {
        let v = match self {
            GivenAxis::Is(a) => return Ok(*a),
            GivenAxis::Given(v) => *v,
        };
        match v {
            Value::Str(s) if s == "x" => Ok(Axis::X),
            Value::Str(s) if s == "y" => Ok(Axis::Y),
            Value::Str(s) if s == "z" => Ok(Axis::Z),
            _ => refused(what, &format!("the axis must be 'x', 'y' or 'z', got {}", js_text(Some(v)))),
        }
    }
}

/// The 2D cross product (a − o) × (b − o): above 0 when o, a, b turn counter-clockwise.
#[inline(always)]
pub fn cross2(o: &Vec2, a: &Vec2, b: &Vec2) -> f64 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

fn dist2(a: &Vec2, b: &Vec2) -> f64 {
    hypot2(a[0] - b[0], a[1] - b[1])
}

/// A 2D polygon's area, above 0 when it winds counter-clockwise.
pub fn signed_area(p: &[Vec2]) -> f64 {
    area_twice(p) / 2.0
}

/// Whether closed segments ab and cd meet, with `tol` as the zero of cross2.
fn segments_meet(a: &Vec2, b: &Vec2, c: &Vec2, d: &Vec2, tol: f64) -> bool {
    let sign = |v: f64| if v.abs() <= tol { 0.0 } else { js_sign(v) };
    let (o1, o2) = (sign(cross2(a, b, c)), sign(cross2(a, b, d)));
    let (o3, o4) = (sign(cross2(c, d, a)), sign(cross2(c, d, b)));
    if o1 * o2 < 0.0 && o3 * o4 < 0.0 {
        return true;
    }
    let within = |p: &Vec2, q: &Vec2, r: &Vec2| (0..2).all(|k| js_min(p[k], q[k]) - tol <= r[k] && r[k] <= js_max(p[k], q[k]) + tol);
    (o1 == 0.0 && within(a, b, c)) || (o2 == 0.0 && within(a, b, d)) || (o3 == 0.0 && within(c, d, a)) || (o4 == 0.0 && within(c, d, b))
}

/// The largest coordinate of a profile, 1 at least.
fn extent(p: &[Vec2]) -> f64 {
    p.iter().fold(1.0, |m, q| js_max(m, js_max(q[0].abs(), q[1].abs())))
}

/// A copy of a closed 2D profile, counter-clockwise. A clockwise one is reversed with its first point kept first, so its
/// point i becomes point n − i: fine for one profile on its own, but sections of a loft would then join different corners,
/// so `loft_shape` refuses sections of mixed winding. Refuses fewer than 3 points, one that isn't finite, consecutive ones
/// closer than MIN_EDGE_FT, no area, and an edge that doubles back on, touches or crosses another.
pub fn check_profile(what: &str, profile: &[Vec2]) -> Result<Vec<Vec2>, SohError> {
    check_points(what, Points::Are(profile))
}

fn check_points(what: &str, profile: Points<'_>) -> Result<Vec<Vec2>, SohError> {
    let mut p = profile.read(what)?;
    let n = p.len();
    let ext = extent(&p);
    let tol = 1e-9 * ext * ext;
    for i in 0..n {
        let j = (i + 1) % n;
        if !(dist2(&p[i], &p[j]) >= MIN_EDGE_FT) {
            return refused(what, &format!("profile points {i} and {j} are the same point (closer than {} ft)", to_js_string(MIN_EDGE_FT)));
        }
    }
    let area = signed_area(&p);
    if !(area.abs() > tol) {
        return refused(what, "the profile has no area (its points are all on one line)");
    }
    for i in 0..n {
        let (a, b, c) = (&p[(i + n - 1) % n], &p[i], &p[(i + 1) % n]);
        let along = (b[0] - a[0]) * (c[0] - b[0]) + (b[1] - a[1]) * (c[1] - b[1]);
        if cross2(a, b, c).abs() <= tol && along < 0.0 {
            return refused(what, &format!("the profile doubles back on itself at point {i}"));
        }
    }
    for i in 0..n {
        for j in i + 2..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            if segments_meet(&p[i], &p[(i + 1) % n], &p[j], &p[(j + 1) % n], tol) {
                return refused(what, &format!("the profile crosses or touches itself (edges {i} and {j})"));
            }
        }
    }
    if !(area > 0.0) {
        p[1..].reverse();
    }
    Ok(p)
}

/// Ear-clipping triangulation of a simple counter-clockwise polygon (`check_profile`'s output): index triples, each
/// counter-clockwise. A vertex is an ear when it is strictly convex and no other vertex lies in or on its triangle.
fn ear_clip(what: &str, p: &[Vec2]) -> Result<Vec<[u32; 3]>, SohError> {
    const NOT_CUT: &str = "the profile could not be cut into triangles";
    let ext = extent(p);
    let tol = 1e-9 * ext * ext;
    let mut idx: Vec<u32> = (0..p.len() as u32).collect();
    let mut out = Vec::with_capacity(p.len().saturating_sub(2));
    let at = |i: u32| &p[i as usize];
    while idx.len() > 3 {
        let n = idx.len();
        let ear = (0..n).find(|&k| {
            let t = [idx[(k + n - 1) % n], idx[k], idx[(k + 1) % n]];
            let [a, b, c] = t.map(at);
            cross2(a, b, c) > tol
                && !idx.iter().any(|j| {
                    let q = at(*j);
                    !t.contains(j)
                        && cross2(a, b, q) >= -tol
                        && cross2(b, c, q) >= -tol
                        && cross2(c, a, q) >= -tol
                        && !(dist2(q, a) < MIN_EDGE_FT || dist2(q, b) < MIN_EDGE_FT || dist2(q, c) < MIN_EDGE_FT)
                })
        });
        let Some(k) = ear else { return refused(what, NOT_CUT) };
        out.push([idx[(k + n - 1) % n], idx[k], idx[(k + 1) % n]]);
        idx.remove(k);
    }
    if !(cross2(at(idx[0]), at(idx[1]), at(idx[2])) > tol) {
        return refused(what, NOT_CUT);
    }
    out.push([idx[0], idx[1], idx[2]]);
    Ok(out)
}

/// A closed 2D profile checked as extrude checks one (see `check_profile`), counter-clockwise, and cut into
/// counter-clockwise triangles by ear clipping: index triples into the returned profile.
pub fn triangulate_profile(what: &str, profile: &[Vec2]) -> Result<TriangulateProfileResult, SohError> {
    let profile = check_profile(what, profile)?;
    let tris = ear_clip(what, &profile)?;
    Ok(TriangulateProfileResult { profile, tris })
}

// ------------------------------------------------------------------ axes

/// A point from in-plane (u, v) and the distance w along `axis`; (u, v, axis) is right-handed.
fn on_axis(axis: Axis, u: f64, v: f64, w: f64) -> Vec3 {
    match axis {
        Axis::Z => [u, v, w],
        Axis::X => [w, u, v],
        Axis::Y => [v, w, u],
    }
}

// ------------------------------------------------------------------ solids

/// An axis-aligned box: `box_faces`, six quad faces. Refuses unless max is above min on every axis.
pub fn box_(min: &Vec3, max: &Vec3) -> Result<Arc<Mesh>, SohError> {
    let what = "can't make a box";
    check_vec3(what, "min", Some(min))?;
    check_vec3(what, "max", Some(max))?;
    check_box(what, min, max)?;
    Ok(made(&box_faces(min, max)))
}

/// A right-angle ramp filling the box min..max: its floor is the box's bottom, and its top slopes from the floor at one
/// side up to the box's top at the side `slope` names ('x+': full height at max x, 'x-' at min x, and so on). Three quads
/// (floor, the tall end, the slope) and two triangles.
pub fn wedge(min: &Vec3, max: &Vec3, slope: WedgeSlope) -> Result<Arc<Mesh>, SohError> {
    let what = "can't make a wedge";
    check_vec3(what, "min", Some(min))?;
    check_vec3(what, "max", Some(max))?;
    check_box(what, min, max)?;
    let ([x0, y0, z0], [x1, y1, z1]) = (*min, *max);
    // Along y the profile is (u, v) = (z, x); along x it is (y, z).
    let (profile, from, to, axis) = match slope {
        WedgeSlope::PosX => ([[z0, x0], [z0, x1], [z1, x1]], y0, y1, Axis::Y),
        WedgeSlope::NegX => ([[z0, x0], [z0, x1], [z1, x0]], y0, y1, Axis::Y),
        WedgeSlope::PosY => ([[y0, z0], [y1, z0], [y1, z1]], x0, x1, Axis::X),
        WedgeSlope::NegY => ([[y0, z0], [y1, z0], [y0, z1]], x0, x1, Axis::X),
    };
    prism(what, Points::Are(&profile), Some(from), Some(to), GivenAxis::Is(axis))
}

/// A cylinder about +z: its base circle centered on `c`, `h` tall. Quad sides, triangle caps. Smooth (the default): the
/// sides' normals are radial; the caps are flat. (`segments` is DEFAULT_SEGMENTS when left out.)
pub fn cylinder(c: &Vec3, r: f64, h: f64, segments: Option<f64>, opts: &ShadingOpts) -> Result<Arc<Mesh>, SohError> {
    let what = "can't make a cylinder";
    check_vec3(what, "the center", Some(c))?;
    check_positive(what, "the radius", &Value::Num(r))?;
    check_positive(what, "the height", &Value::Num(h))?;
    let segments = steps(what, "segments", segments, DEFAULT_SEGMENTS, MIN_SEGMENTS, MAX_SEGMENTS)?;
    let profile = [[0.0, 0.0], [r, 0.0], [r, h], [0.0, h]];
    round(what, &profile, segments, c, Around::Cylinder, opts, &|p, i, j| profile_normal2(true, p, i, j))
}

/// A cone about +z: its base circle centered on `c`, its point `h` above. Smooth (the default): the side's normals are
/// square to its slope, tilted atan(r/h) up from level, the point lit along the middle of each side triangle; the base is
/// flat. (`segments` is DEFAULT_SEGMENTS when left out.)
pub fn cone(c: &Vec3, r: f64, h: f64, segments: Option<f64>, opts: &ShadingOpts) -> Result<Arc<Mesh>, SohError> {
    let what = "can't make a cone";
    check_vec3(what, "the center", Some(c))?;
    check_positive(what, "the radius", &Value::Num(r))?;
    check_positive(what, "the height", &Value::Num(h))?;
    let segments = steps(what, "segments", segments, DEFAULT_SEGMENTS, MIN_SEGMENTS, MAX_SEGMENTS)?;
    round(what, &[[0.0, 0.0], [r, 0.0], [0.0, h]], segments, c, Around::Cone, opts, &|p, i, j| profile_normal2(false, p, i, j))
}

/// A sphere centered on `c`, about +z: `segments` around, `rings` bands from pole to pole (triangles at the poles).
/// Smooth (the default): every corner's normal points from the center. (`segments` is DEFAULT_SEGMENTS when left out,
/// `rings` is DEFAULT_RINGS when left out.)
pub fn sphere(c: &Vec3, r: f64, segments: Option<f64>, rings: Option<f64>, opts: &ShadingOpts) -> Result<Arc<Mesh>, SohError> {
    let what = "can't make a sphere";
    check_vec3(what, "the center", Some(c))?;
    check_positive(what, "the radius", &Value::Num(r))?;
    let segments = steps(what, "segments", segments, DEFAULT_SEGMENTS, MIN_SEGMENTS, MAX_SEGMENTS)?;
    let rings = steps(what, "rings", rings, DEFAULT_RINGS, MIN_RINGS, MAX_RINGS)?;
    let last = rings as u32;
    let profile: Vec<Vec2> = (0..=last)
        .map(|k| {
            let [cos, sin] = cos_sin((180.0 * f64::from(k)) / rings);
            [if k == 0 || k == last { 0.0 } else { r * sin }, -r * cos]
        })
        .collect();
    round(what, &profile, segments, c, Around::Sphere, opts, &|p, _, j| unit2(p[j]))
}

/// A capsule about +z: a cylinder with hemisphere ends, `h` tall overall with its bottom pole at `c`. Each end has
/// max(2, ceil(segments / 4)) bands. Needs h ≥ 2r (h = 2r is a sphere). Smooth (the default): the ends' normals point from
/// their hemisphere's center, the middle's are radial. (`segments` is DEFAULT_SEGMENTS when left out.)
pub fn capsule(c: &Vec3, r: f64, h: f64, segments: Option<f64>, opts: &ShadingOpts) -> Result<Arc<Mesh>, SohError> {
    let what = "can't make a capsule";
    check_vec3(what, "the center", Some(c))?;
    check_positive(what, "the radius", &Value::Num(r))?;
    check_positive(what, "the height", &Value::Num(h))?;
    let segments = steps(what, "segments", segments, DEFAULT_SEGMENTS, MIN_SEGMENTS, MAX_SEGMENTS)?;
    check_capsule(what, h, r)?;
    let q = js_max(2.0, (segments / 4.0).ceil());
    let last = q as u32;
    let mut profile: Vec<Vec2> = Vec::with_capacity(2 * last as usize + 2);
    for k in 0..=last {
        let [cos, sin] = cos_sin((90.0 * f64::from(k)) / q);
        profile.push([if k == 0 { 0.0 } else { r * sin }, r - r * cos]);
    }
    let straight = h - 2.0 * r >= MIN_EDGE_FT;
    for k in u32::from(!straight)..=last {
        let [cos, sin] = cos_sin((90.0 * f64::from(k)) / q);
        profile.push([if k == last { 0.0 } else { r * cos }, h - r + r * sin]);
    }
    // From the bottom end's center (0, r) at or below it, the top end's (0, h - r) at or above it, else straight out.
    let from = |p: Vec2| if p[1] <= r { [p[0], p[1] - r] } else if p[1] >= h - r { [p[0], p[1] - (h - r)] } else { [1.0, 0.0] };
    round(what, &profile, segments, c, Around::Cylinder, opts, &|p, _, j| unit2(from(p[j])))
}

/// A torus about +z centered on `c` (its middle plane through c): ring radius R, tube radius r < R. Smooth (the default):
/// every corner's normal points from the tube's center circle. (`segments` and `sides` are DEFAULT_SEGMENTS when left out.)
pub fn torus(c: &Vec3, big_r: f64, r: f64, segments: Option<f64>, sides: Option<f64>, opts: &ShadingOpts) -> Result<Arc<Mesh>, SohError> {
    let what = "can't make a torus";
    check_vec3(what, "the center", Some(c))?;
    check_positive(what, "the ring radius", &Value::Num(big_r))?;
    check_positive(what, "the tube radius", &Value::Num(r))?;
    let segments = steps(what, "segments", segments, DEFAULT_SEGMENTS, MIN_SEGMENTS, MAX_SEGMENTS)?;
    let sides = steps(what, "sides", sides, DEFAULT_SEGMENTS, MIN_SEGMENTS, MAX_SIDES)?;
    check_tube(what, r, big_r)?;
    let profile: Vec<Vec2> = (0..sides as u32)
        .map(|k| {
            let [cos, sin] = cos_sin((360.0 * f64::from(k)) / sides);
            [big_r + r * cos, r * sin]
        })
        .collect();
    round(what, &profile, segments, c, Around::Cylinder, opts, &|p, _, j| unit2([p[j][0] - big_r, p[j][1]]))
}

/// A closed prism: `profile` (in the plane across `axis`, as (u, v) with (u, v, axis) right-handed: (x, y) for z, (y, z)
/// for x, (z, x) for y) swept from `from` to `to` along the axis. Either winding of the profile gives the same solid; a
/// concave profile is fine; a self-crossing or flat one is refused. (`axis` is 'z' when left out.)
pub fn extrude(profile: &[Vec2], from: f64, to: f64, axis: Option<&Axis>) -> Result<Arc<Mesh>, SohError> {
    prism("can't extrude", Points::Are(profile), Some(from), Some(to), GivenAxis::Is(axis.copied().unwrap_or(Axis::Z)))
}

/// `from` and `to` are None for what isn't a number.
pub(super) fn prism(what: &str, profile: Points<'_>, from: Option<f64>, to: Option<f64>, axis: GivenAxis<'_>) -> Result<Arc<Mesh>, SohError> {
    let (Some(from), Some(to)) = (from.filter(|x| x.is_finite()), to.filter(|x| x.is_finite())) else {
        return refused(what, "from and to must be finite numbers");
    };
    if !((to - from).abs() >= MIN_EDGE_FT) {
        return refused(what, &format!("from and to must differ (got {} and {})", to_js_string(from), to_js_string(to)));
    }
    if profile.len() as f64 > MAX_PROFILE_POINTS {
        return refused(what, &format!("a profile may have at most {} points, got {}", to_js_string(MAX_PROFILE_POINTS), profile.len()));
    }
    let shape = loft_shape_of(what, Some(&[(profile, Some(from)), (profile, Some(to))]), axis)?.0;
    Ok(made(&loft_shape_faces(what, &shape, false)?.0))
}

/// The faces of a loft's polygons, each cap one face, and how many of them are the sides'.
fn loft_shape_faces(what: &str, shape: &LoftShape<'_>, smooth: bool) -> Result<(Arc<Mesh>, u32), SohError> {
    let mut out = PolygonFaces::new(what, shape.polys.len());
    let sides = shape.sides as usize;
    let (mut side_faces, mut cap) = (0, 0);
    for (q, poly) in shape.polys.iter().enumerate() {
        if q == sides {
            (side_faces, cap) = (out.faces, out.faces);
        }
        if q == sides + shape.start_cap {
            out.b.one_face(cap..out.faces);
            cap = out.faces;
        }
        let light = |c: usize| (shape.normal_at)(q as f64, c as u32);
        out.polygon(poly, None, (smooth && q < sides).then_some(&light as Light<'_>))?;
    }
    out.b.one_face(cap..out.faces);
    Ok((out.done(), side_faces))
}

/// A closed solid through cross-sections along `axis` (each profile in the plane across it, as extrude's), capped at both
/// ends. Every section needs the same number of points; point i of each section joins point i of the next. The sections
/// must all wind the same way and be in order along the axis, ascending or descending. A side whose four corners aren't
/// flat becomes two triangles. `lengthwise_strips` divides the flat sides into that many strips along the axis, or `Auto`:
/// those wider at one end than the other, as finely as it takes for a texture that follows the sides to run straight over
/// them. Smooth shading (the default) lights the sides by the lofted surface's own normal (see `loft_normal`); the caps
/// stay flat. (`axis` is 'z' when left out.)
pub fn loft(sections: &[LoftSection], axis: Option<&Axis>, opts: &LoftOpts) -> Result<Arc<Mesh>, SohError> {
    let what = "can't loft";
    let strips = opts.lengthwise_strips;
    check_strips(what, strips)?;
    let given: Vec<SectionIn<'_>> = sections.iter().map(|s| (Points::Are(&s.profile), Some(s.at))).collect();
    loft_of(what, Some(&given), GivenAxis::Is(axis.copied().unwrap_or(Axis::Z)), strips, opts.shading.unwrap_or(Shading::Smooth))
}

pub(super) fn check_strips(what: &str, strips: Option<OrAuto>) -> Result<(), SohError> {
    match strips {
        Some(OrAuto::Is(n)) if !(n.trunc() == n && (2.0..=MAX_STRIPS).contains(&n)) => strips_refused(what),
        _ => Ok(()),
    }
}

pub(super) fn strips_refused<T>(what: &str) -> Result<T, SohError> {
    refused(what, &format!("lengthwiseStrips must be 'auto' or a whole number from 2 to {}", to_js_string(MAX_STRIPS)))
}

/// A section as it was given: its profile, and its place (None for what isn't a number).
pub(super) type SectionIn<'a> = (Points<'a>, Option<f64>);

pub(super) fn loft_of(what: &str, sections: Option<&[SectionIn<'_>]>, axis: GivenAxis<'_>, strips: Option<OrAuto>, shading: Shading) -> Result<Arc<Mesh>, SohError> {
    let (shape, axis) = loft_shape_of(what, sections, axis)?;
    let LoftFacesResult { faces, sides } = loft_faces(what, &shape, &axis, shading)?;
    let Some(strips) = strips else { return Ok(made(&faces)) };
    let limit = TriangleLimit {
        max: max_shape_triangles(),
        refuse: Box::new(|n| over_budget(what, &format!("divided into lengthwise strips, its faces would make {}", triangles(n)), Some(". Use fewer sections, fewer points or fewer strips"), None)),
    };
    Ok(made(&divide_lengthwise(&faces, &sides, &on_axis(axis, 0.0, 0.0, 1.0), strips, Some(&limit))?.faces))
}

/// A loft's faces before cleaning, from `loft_shape`'s polygons, and which of them are sides. Flat: the faces of every
/// polygon; the sides are the faces not facing along the axis. Smooth: the side polygons' faces lit by `normal_at`, the
/// caps as they are.
pub fn loft_faces(what: &str, shape: &LoftShape<'_>, axis: &Axis, shading: Shading) -> Result<LoftFacesResult, SohError> {
    if shading == Shading::Flat {
        let faces = loft_shape_faces(what, shape, false)?.0;
        let along = on_axis(*axis, 0.0, 0.0, 1.0);
        let nrm = faces.nrm.view();
        let sides = (0..faces.faces()).filter(|f| dot(nrm.at(faces.corners(*f).start), &along).abs() < 1.0 - 1e-9).collect();
        return Ok(LoftFacesResult { faces, sides });
    }
    // The side polygons' faces are the ones the flat test above picks: no side faces along the axis, since its sections
    // are at different places.
    let (faces, sides) = loft_shape_faces(what, shape, true)?;
    Ok(LoftFacesResult { faces, sides: (0..sides).collect() })
}

/// A loft along `axis` (see LoftShape), its sections checked and put in ascending order: loft()'s checks.
pub fn loft_shape(what: &str, sections: &[LoftShapeSection], axis: &Axis) -> Result<LoftShape<'static>, SohError> {
    let given: Vec<SectionIn<'_>> = sections.iter().map(|s| (Points::Are(&s.profile), Some(s.at))).collect();
    Ok(loft_shape_of(what, Some(&given), GivenAxis::Is(*axis))?.0)
}

/// `sections` is None for what isn't a list. Gives the axis it read too.
fn loft_shape_of(what: &str, sections: Option<&[SectionIn<'_>]>, axis: GivenAxis<'_>) -> Result<(LoftShape<'static>, Axis), SohError> {
    let axis = axis.read(what)?;
    let Some(sections) = sections.filter(|s| s.len() >= 2) else { return refused(what, "a loft needs at least 2 sections") };
    // Counted before any profile is checked, since the checks grow with the square of a profile's points.
    let mut points = 0;
    for (i, (profile, _)) in sections.iter().enumerate() {
        let n = profile.len();
        if n as f64 > MAX_PROFILE_POINTS {
            return refused(what, &format!("section {i}'s profile may have at most {} points, got {n}", to_js_string(MAX_PROFILE_POINTS)));
        }
        points += n;
    }
    if points as f64 > MAX_LOFT_POINTS {
        return refused(
            what,
            &format!(
                "the sections have {} points in all, and a loft may have at most {}. Use fewer sections or fewer points in each",
                to_locale_en_us(points as f64, 0, 3),
                to_locale_en_us(MAX_LOFT_POINTS, 0, 3)
            ),
        );
    }
    struct Section {
        at: f64,
        profile: Vec<Vec2>,
        ccw: bool,
    }
    let mut secs: Vec<Section> = Vec::with_capacity(sections.len());
    for (i, (profile, at)) in sections.iter().enumerate() {
        let Some(at) = at.filter(|x| x.is_finite()) else { return refused(what, &format!("section {i}'s place must be a finite number")) };
        let place = format!("{what} (section {i})");
        let checked = check_points(&place, *profile)?;
        // As it was given, before check_profile turned it.
        let ccw = signed_area(&profile.read(&place)?) > 0.0;
        secs.push(Section { at, profile: checked, ccw });
    }
    let way = |ccw: bool| if ccw { "counter-clockwise" } else { "clockwise" };
    if let Some(i) = secs.iter().position(|s| s.ccw != secs[0].ccw) {
        return refused(what, &format!("section {i} winds {} but section 0 winds {}; give every section the same winding", way(secs[i].ccw), way(secs[0].ccw)));
    }
    let n = secs[0].profile.len();
    if let Some(i) = secs.iter().position(|s| s.profile.len() != n) {
        return refused(what, &format!("every section needs the same number of points (section 0 has {n}, section {i} has {})", secs[i].profile.len()));
    }
    let dir = js_sign(secs[1].at - secs[0].at);
    for i in 1..secs.len() {
        let step = secs[i].at - secs[i - 1].at;
        if !(step.abs() >= MIN_EDGE_FT) || js_sign(step) != dir {
            return refused(what, &format!("the sections must be in order along the axis, each at a different place (section {i}); sectionLoft takes two sections at one place, as a step"));
        }
    }
    if dir < 0.0 {
        secs.reverse();
    }
    let (start, end) = (ear_clip(what, &secs[0].profile)?, ear_clip(what, &secs[secs.len() - 1].profile)?);
    let count = secs.len();
    let secs = Arc::new(secs);
    let pt = move |s: f64, j: u32| {
        let s = &secs[s as usize];
        let q = s.profile[j as usize % n];
        on_axis(axis, q[0], q[1], s.at)
    };
    Ok((loft_polys(pt, count, n, &start, &end), axis))
}

/// The LoftShape of `count` sections of `n` points placed by `pt(s, j)`, each counter-clockwise about the direction the
/// sections run in: side quads, section s's point j to point j + 1 and on to section s + 1, then the caps from triangles
/// of point numbers, `start` (turned to face back) and `end`.
fn loft_polys(pt: impl Fn(f64, u32) -> Vec3 + Clone + 'static, count: usize, n: usize, start: &[[u32; 3]], end: &[[u32; 3]]) -> LoftShape<'static> {
    let round = n as u32;
    let mut polys: Vec<Vec<Vec3>> = Vec::with_capacity((count - 1) * n + start.len() + end.len());
    for s in 0..count - 1 {
        let (a, b) = (s as f64, (s + 1) as f64);
        for j in 0..round {
            polys.push(vec![pt(a, j), pt(a, j + 1), pt(b, j + 1), pt(b, j)]);
        }
    }
    let sides = polys.len() as f64;
    let last = (count - 1) as f64;
    polys.extend(start.iter().map(|&[a, b, c]| vec![pt(0.0, a), pt(0.0, c), pt(0.0, b)]));
    polys.extend(end.iter().map(|&[a, b, c]| vec![pt(last, a), pt(last, b), pt(last, c)]));
    let at = pt.clone();
    let normal_at = move |side: f64, corner: u32| {
        let band = (side / f64::from(round)).floor();
        // A turn further round, so the point before point 0 has a number too.
        let i = (side % f64::from(round)) as u32 + round;
        let section = if corner <= 1 { band } else { band + 1.0 };
        loft_normal(&mut |s, j| at(s, j), count as f64, band, i, section, if corner == 0 || corner == 3 { i } else { i + 1 })
    };
    LoftShape { polys, sides, start_cap: start.len(), normal_at: Box::new(normal_at), count: count as f64, points: n as f64, pt: Box::new(pt) }
}

/// The smooth normal of a loft's side (between sections `band` and band + 1, from profile point i to i + 1) at its corner
/// on section `at`, point `j` (i or i + 1). A choice (the game has no lofts): the side is the ruled surface between the two
/// sections, whose normal at a corner is the cross product of the two directions there, round the section and along the
/// side. Round the section: the side's own edge, or where the section bends by less than SMOOTH_CREASE_DEG at that point,
/// the mean of the edge directions either side of it. Along: the side's own run from section to section, or where the next
/// band runs on by less than SMOOTH_CREASE_DEG from it, the mean of the two runs. With the profile counter-clockwise about
/// the axis and the sections ascending, round × along points out. Points come from `pt(s, j)` (j taken round the section)
/// over `count` sections. Give `i` and `j` a turn further round (plus the points of a section): it asks for point i - 1.
pub fn loft_normal(pt: &mut dyn FnMut(f64, u32) -> Vec3, count: f64, band: f64, i: u32, at: f64, j: u32) -> Vec3 {
    let mut run_of = |s: f64, a: u32, t: f64, b: u32| unit(&sub(&pt(s, a), &pt(t, b)));
    let own = run_of(at, i + 1, at, i);
    let other = if j == i { run_of(at, i, at, i - 1) } else { run_of(at, i + 2, at, i + 1) };
    let round = if dot(&own, &other) > *COS_CREASE { unit(&add(&own, &other)) } else { own };
    let run = run_of(band + 1.0, j, band, j);
    let next = if at == band {
        (band > 0.0).then(|| run_of(band, j, band - 1.0, j))
    } else {
        (band + 2.0 < count).then(|| run_of(band + 2.0, j, band + 1.0, j))
    };
    let along = next.filter(|next| dot(&run, next) > *COS_CREASE).map_or(run, |next| unit(&add(&run, &next)));
    cross(&round, &along)
}

/// A solid of revolution: the closed `profile`, as (u, v) with u the distance from `axis` (≥ 0) and v the place along it,
/// swept `sweep_deg` (0 < sweep ≤ 360) right-handed about the axis from the plane through the axis and the next axis round
/// (x for z, y for x, z for y) in `segments` steps. Edges on the axis are where the solid meets itself; corners on it
/// become triangles. A sweep under 360 is capped flat at both ends. Smooth (the default): each side corner is lit square
/// to the profile there (see `profile_normal2`); the end caps stay flat. (`segments` is DEFAULT_SEGMENTS when left out,
/// `sweep_deg` is 360 when left out.)
pub fn revolve(profile: &[Vec2], axis: &Axis, segments: Option<f64>, sweep_deg: Option<f64>, opts: &ShadingOpts) -> Result<Arc<Mesh>, SohError> {
    let segments = Value::Num(segments.unwrap_or(DEFAULT_SEGMENTS));
    let sweep = Value::Num(sweep_deg.unwrap_or(360.0));
    let shading = opts.shading.unwrap_or(Shading::Smooth);
    revolve_of(Points::Are(profile), GivenAxis::Is(*axis), &segments, &sweep, &|_| Ok(shading))
}

pub(super) fn revolve_of(profile: Points<'_>, axis: GivenAxis<'_>, segments: &Value, sweep_deg: &Value, shading: &dyn Fn(&str) -> Result<Shading, SohError>) -> Result<Arc<Mesh>, SohError> {
    let what = "can't revolve";
    let segments = check_count(what, "segments", segments, MIN_SEGMENTS, Some(MAX_SEGMENTS))?;
    if profile.len() as f64 > MAX_REVOLVE_POINTS {
        return refused(what, &format!("the profile has {} corners; a revolved profile may have at most {}", profile.len(), to_js_string(MAX_REVOLVE_POINTS)));
    }
    let shading = shading(what)?;
    revolve_at(what, profile, axis, segments, sweep_deg, &[0.0; 3], Around::Cylinder, shading, &|p, i, j| profile_normal2(true, p, i, j))
}

/// The normal, in the profile's (u, v) plane, of side edge i (from profile point i to i + 1) at its point j: the outward
/// direction a revolved surface has there, turned about the axis to the corner's place.
type Normal2<'a> = &'a dyn Fn(&[Vec2], usize, usize) -> Vec2;

fn unit2(a: Vec2) -> Vec2 {
    let l = hypot2(a[0], a[1]);
    [a[0] / l, a[1] / l]
}

/// Normals of a profile known only by its points (a cylinder's, a cone's, revolve's): square to the edge, outward (the
/// profile is counter-clockwise), averaged with the next edge's where the profile bends by less than SMOOTH_CREASE_DEG at
/// point j. A point on the axis has no next edge but the edge's own mirror image across the axis: when `across_axis` and
/// that bend is under SMOOTH_CREASE_DEG (a sphere-like pole), it is lit along the axis; else (a cone's point) by the edge's
/// own normal. A choice: the game has no revolve.
fn profile_normal2(across_axis: bool, p: &[Vec2], i: usize, j: usize) -> Vec2 {
    let n = p.len();
    let edge = |e: usize| {
        let (a, b) = (&p[e % n], &p[(e + 1) % n]);
        unit2([b[1] - a[1], -(b[0] - a[0])])
    };
    let own = edge(i);
    if p[j][0] == 0.0 {
        // The mirror image (-u, v) bends from it by the angle whose cosine is v² - u².
        return if across_axis && own[1] * own[1] - own[0] * own[0] > *COS_CREASE { [0.0, js_sign(own[1])] } else { own };
    }
    let other = edge(if j == i { i + n - 1 } else { i + 1 });
    if own[0] * other[0] + own[1] * other[1] > *COS_CREASE { unit2([own[0] + other[0], own[1] + other[1]]) } else { own }
}

/// A whole turn about +z, from `c`.
fn round(what: &str, profile: &[Vec2], segments: f64, c: &Vec3, kind: Around, opts: &ShadingOpts, normal2: Normal2<'_>) -> Result<Arc<Mesh>, SohError> {
    revolve_at(what, Points::Are(profile), GivenAxis::Is(Axis::Z), segments, &Value::Num(360.0), c, kind, opts.shading.unwrap_or(Shading::Smooth), normal2)
}

#[allow(clippy::too_many_arguments)]
fn revolve_at(what: &str, profile: Points<'_>, axis: GivenAxis<'_>, segments: f64, sweep_deg: &Value, origin: &Vec3, kind: Around, shading: Shading, normal2: Normal2<'_>) -> Result<Arc<Mesh>, SohError> {
    let axis = axis.read(what)?;
    let sweep_deg = match sweep_deg {
        Value::Num(x) if x.is_finite() && *x > 0.0 && *x <= 360.0 => *x,
        v => return refused(what, &format!("the sweep must be more than 0 and at most 360 degrees, got {}", js_text(Some(v)))),
    };
    let mut p = check_points(what, profile)?;
    let ext = extent(&p);
    for (i, q) in p.iter_mut().enumerate() {
        if q[0] < -1e-9 * ext {
            return refused(what, &format!("profile point {i} is across the axis (u must be 0 or more)"));
        }
        if q[0] <= 1e-9 * ext {
            q[0] = 0.0;
        }
    }
    let full = sweep_deg == 360.0;
    let turns = segments as usize;
    let rings = if full { turns } else { turns + 1 };
    let dirs: Vec<Vec2> = (0..rings).map(|k| cos_sin((sweep_deg * k as f64) / segments)).collect();
    let n = p.len();
    let pt = |i: usize, k: usize| {
        let [u, v] = p[i % n];
        let [cos, sin] = dirs[k % rings];
        add(origin, &if u == 0.0 { on_axis(axis, 0.0, 0.0, v) } else { on_axis(axis, u * cos, u * sin, v) })
    };
    let caps = if full { vec![] } else { ear_clip(what, &p)? };
    // The sides are mapped around the axis, the caps flat (autoUV reads these hints; they are never saved). A side that
    // faces along the axis (a disc where the profile meets the axis) is flat; told by its flat normal.
    let along = on_axis(axis, 0.0, 0.0, 1.0);
    let around = Hint::Around { kind, axis: along, center: *origin };
    let hint = |n: &Vec3| if dot(n, &along).abs() > 0.999 { Hint::Planar } else { around };
    let mut out = PolygonFaces::new(what, n * turns + caps.len() * 2);
    // Halfway to the next ring, for a corner on the axis.
    let half: Vec<Vec2> = if shading == Shading::Smooth && p.iter().any(|q| q[0] == 0.0) { (0..turns).map(|k| cos_sin((sweep_deg * (k as f64 + 0.5)) / segments)).collect() } else { vec![] };
    for i in 0..n {
        let j = (i + 1) % n;
        let (p_on, q_on) = (p[i][0] == 0.0, p[j][0] == 0.0);
        if p_on && q_on {
            continue;
        }
        // The profile's normal at each end, the same all the way round.
        let ends = if shading == Shading::Smooth { [normal2(&p, i, i), normal2(&p, i, j)] } else { [[0.0; 2]; 2] };
        let first = out.faces;
        for k in 0..turns {
            let (a, b, c, d) = (pt(i, k), pt(i, k + 1), pt(i + 1, k + 1), pt(i + 1, k));
            let light = |corner: usize| {
                // Each corner's end of the profile's edge, and its direction round the axis.
                let (end, [cos, sin]) = match (p_on, q_on, corner) {
                    (true, _, 0) => (0, half[k]),
                    (true, _, 1) => (1, dirs[(k + 1) % rings]),
                    (true, _, _) => (1, dirs[k % rings]),
                    (_, true, 2) => (1, half[k]),
                    (_, _, 0) => (0, dirs[k % rings]),
                    (_, _, 1) => (0, dirs[(k + 1) % rings]),
                    (_, _, 2) => (1, dirs[(k + 1) % rings]),
                    _ => (1, dirs[k % rings]),
                };
                let [nu, nv] = ends[end];
                on_axis(axis, nu * cos, nu * sin, nv)
            };
            let light = (shading == Shading::Smooth).then_some(&light as Light<'_>);
            if p_on {
                out.polygon(&[a, c, d], Some(&hint), light)?;
            } else if q_on {
                out.polygon(&[a, b, c], Some(&hint), light)?;
            } else {
                out.polygon(&[a, b, c, d], Some(&hint), light)?;
            }
        }
        // A disc about the axis is one face; a flat ring stays the quads it is.
        if (p_on || q_on) && p[i][1] == p[j][1] {
            out.b.one_face(first..out.faces);
        }
    }
    // The two ends' triangles come in turns.
    let ends = out.faces;
    for t in caps {
        let [a, b, c] = t.map(|i| i as usize);
        out.polygon(&[pt(a, 0), pt(b, 0), pt(c, 0)], Some(&|_| Hint::Planar), None)?;
        out.polygon(&[pt(a, turns), pt(c, turns), pt(b, turns)], Some(&|_| Hint::Planar), None)?;
    }
    for end in [ends, ends + 1] {
        out.b.one_face((end..out.faces).step_by(2));
    }
    Ok(made(&out.done()))
}

// ------------------------------------------------------------------ operations

/// A mirror image of `faces` across the plane `plane` = `at`: an exact reflection, which doesn't clean. Every corner's
/// position has its coordinate along the plane's axis reflected (2·at − c, exactly −c when at is 0) and its normal has that
/// component negated; nothing else about it changes. Each triangle is reversed as AuScTri::ReverseFacing reverses it (V0
/// and V2 swap, OpenShoresMain@5972fc2 src/lib/math/auscface.h:807-814), so every face keeps facing outward and a quad
/// keeps its Tri1/Tri2 layout; a polygon's edges have their two points reflected. (`at` is 0 when left out.)
pub fn mirror(faces: &Arc<Mesh>, plane: &Axis, at: Option<f64>) -> Result<Arc<Mesh>, SohError> {
    let what = "can't mirror";
    let at = at.unwrap_or(0.0);
    if !at.is_finite() {
        return refused(what, "the plane's place must be a finite number");
    }
    let k = *plane as usize;
    let twice = 2.0 * at;
    // + 0 turns a -0 into 0; the subtraction is exact when at is 0.
    let across = |c: f64| {
        let r = twice - c + 0.0;
        if !r.is_finite() && c.is_finite() { refused(what, "the transform would move a coordinate to a value that is not a finite number") } else { Ok(r) }
    };
    let (pos, nrm) = (faces.shape.pos.view(), faces.nrm.view());
    let mut b = MeshBuilder::new(faces.corners_len() / 3, faces.faces() as usize);
    let mut edges: Vec<[u8; 48]> = Vec::new();
    for f in 0..faces.faces() {
        for t in faces.tris(f) {
            for c in [t * 3 + 2, t * 3 + 1, t * 3] {
                let (mut p, mut n) = (*pos.at(c), *nrm.at(c));
                p[k] = across(p[k])?;
                n[k] = 0.0 - n[k];
                b.corner(p, n, faces.uv.at(c), faces.trailer(c));
            }
        }
        // An edge is its two points, 48 bytes of big-endian f64s; a coordinate that doesn't change keeps its bytes.
        edges.clear();
        for e in faces.face_edges(f) {
            let mut e = *e;
            for coordinate in e.as_chunks_mut::<8>().0.iter_mut().skip(k).step_by(3) {
                let c = f64::from_be_bytes(*coordinate);
                let r = across(c)?;
                if !same_number(r, c) {
                    *coordinate = r.to_be_bytes();
                }
            }
            edges.push(e);
        }
        b.face(faces.kind(f), faces.attr(f), &edges, None);
        b.as_in(faces, f);
    }
    Ok(b.finish(Some(faces)))
}

/// The faces turned to face the other way, as AuScTri::ReverseFacing turns each triangle (OpenShoresMain@5972fc2
/// src/lib/math/auscface.h:807-814): its first and third corners swap, each keeping its UV, and its normal is worked out
/// again from the new order (RecalcNormal, OpenShoresMain@5972fc2 src/lib/math/auscface.h:797-805), which every corner of
/// the triangle stores. A quad keeps its Tri1 and Tri2.
pub fn reverse_facing(faces: &Arc<Mesh>) -> Arc<Mesh> {
    let pos = faces.shape.pos.view();
    let mut b = MeshBuilder::new(faces.corners_len() / 3, faces.faces() as usize);
    for f in 0..faces.faces() {
        for t in faces.tris(f) {
            let [p, q, r] = pos.tri(t);
            let turned = [*r, *q, *p];
            let n = tri_normal(&turned);
            for (at, c) in turned.iter().zip([t * 3 + 2, t * 3 + 1, t * 3]) {
                b.corner(*at, n, faces.uv.at(c), faces.trailer(c));
            }
        }
        b.face(faces.kind(f), faces.attr(f), faces.face_edges(f), None);
        b.as_in(faces, f);
    }
    b.finish(Some(faces))
}

/// The marked faces turned to face the other way, the rest as they are. Unlike `reverse_facing` this keeps how the surface is
/// lit: a face's stored normals turn over with it, or stay when they are on its new side already.
pub fn turned_pieces(faces: &Arc<Mesh>, turn: &[bool]) -> Arc<Mesh> {
    let (pos, nrm) = (faces.shape.pos.view(), faces.nrm.view());
    let mut b = MeshBuilder::new(faces.corners_len() / 3, faces.faces() as usize);
    for f in 0..faces.faces() {
        if !turn[f as usize] {
            b.copy_face(faces, f);
            continue;
        }
        let along: f64 = faces.tris(f).map(|t| {
            let n = tri_normal(&pos.tri(t).map(|p| *p));
            nrm.tri(t).iter().map(|c| dot(c, &n)).sum::<f64>()
        }).sum();
        for t in faces.tris(f) {
            let (p, n) = (pos.tri(t), nrm.tri(t));
            for k in [2, 1, 0] {
                // 0 - x, so no -0 is stored.
                let normal = if along > 0.0 { n[k].map(|x| 0.0 - x) } else { *n[k] };
                let c = t * 3 + k as u32;
                b.corner(*p[k], normal, faces.uv.at(c), faces.trailer(c));
            }
        }
        b.face(faces.kind(f), faces.attr(f), faces.face_edges(f), None);
        b.as_in(faces, f);
    }
    b.finish(Some(faces))
}

/// A copy of `faces` with every number as it was, and the mapping hints: the same mesh, since nothing can write in it.
pub fn copy_faces_exact(faces: &Arc<Mesh>) -> Arc<Mesh> {
    faces.clone()
}

/// `count` (1..MAX_ARRAY_COUNT) copies of `faces` (the first in place), each `step` further on than the one before. A zero
/// step would stack the copies on each other, so it is refused.
pub fn array(faces: &Arc<Mesh>, count: f64, step: &Vec3) -> Result<Arc<Mesh>, SohError> {
    let what = "can't make an array";
    check_count(what, "count", &Value::Num(count), 1.0, None)?;
    if count > MAX_ARRAY_COUNT {
        return refused(what, &format!("count must be at most {}, got {}", to_js_string(MAX_ARRAY_COUNT), to_js_string(count)));
    }
    check_vec3(what, "step", Some(step))?;
    if step.iter().all(|x| *x == 0.0) {
        return refused(what, "the step must not be zero");
    }
    // Counted from the input before any copy is made: the output is the input times count.
    let per = f64::from(triangle_count(faces));
    if per * count > max_shape_triangles() {
        let makes = format!("{} copies of {} make {}", to_locale_en_us(count, 0, 3), triangles(per), triangles(per * count));
        return Err(over_budget(what, &makes, Some(". Use fewer copies or a simpler shape"), None));
    }
    let mut b = MeshBuilder::new((per * count) as usize, faces.faces() as usize * count as usize);
    // The first copy is the input as it is: a transform would make its normals unit again, changing the last digit.
    b.copy_faces(faces, 0..faces.faces());
    for i in 1..count as u32 {
        let copy = transform_faces(faces, &translation(&scale(step, f64::from(i)))).map_err(|e| SohError::new(format!("{what}: {}", e.message)))?;
        b.copy_faces(&copy, 0..copy.faces());
    }
    Ok(b.finish(Some(faces)))
}

/// Faces from indexed polygons: each polygon's corners counter-clockwise about its outward side (the right-hand rule). A
/// triangle is a tri face; four corners are a quad when flat and convex, else two triangles; more are fan-triangulated from
/// the first corner, which is only right for a convex, flat polygon. The result is closed only when the input is.
pub fn mesh(vertices: &[Vec3], polys: &[Vec<u32>]) -> Result<Arc<Mesh>, SohError> {
    let index = |i: usize, k: usize| Ok(polys[i][k]);
    mesh_of(vertices.len(), &|i| Some(vertices[i]), polys.len(), &|i| Some(polys[i].len()), &index)
}

/// `mesh` over vertices and polygons in any form: `vertex(i)` is None for what isn't three numbers, `corners(i)` for what
/// isn't a list, and `index(i, k)` gives a corner's vertex, or as text what is there and isn't a whole number from 0.
pub(super) fn mesh_of(
    vertices: usize, vertex: &dyn Fn(usize) -> Option<Vec3>, polys: usize, corners: &dyn Fn(usize) -> Option<usize>, index: &dyn Fn(usize, usize) -> Result<u32, String>,
) -> Result<Arc<Mesh>, SohError> {
    let what = "can't make a mesh";
    // Counted from the polygons' lengths before any is walked: one list can be named many times over, so the output can be
    // far larger than what was sent. A quad counts 2 (it may split), n corners n - 2; a polygon refused later counts 0.
    let count: usize = (0..polys).filter_map(corners).filter(|n| *n >= 3).map(|n| n - 2).sum();
    if count as f64 > max_shape_triangles() {
        return Err(over_budget(what, &format!("these polygons make {}", triangles(count as f64)), Some(". Send fewer polygons"), None));
    }
    let points = (0..vertices).map(|i| check_vec3(what, &format!("vertex {i}"), vertex(i).as_ref())).collect::<Result<Vec<Vec3>, _>>()?;
    // Every polygon is read before any face is made, as the original refuses.
    let mut at: Vec<u32> = Vec::with_capacity(count + 2 * polys);
    let mut ends = Vec::with_capacity(polys);
    for i in 0..polys {
        let Some(n) = corners(i).filter(|n| *n >= 3) else { return refused(what, &format!("polygon {i} needs at least 3 corners")) };
        for k in 0..n {
            let ix = index(i, k).and_then(|ix| if (ix as usize) < vertices { Ok(ix) } else { Err(ix.to_string()) });
            match ix {
                Ok(ix) => at.push(ix),
                Err(got) => return refused(what, &format!("polygon {i} names vertex {got}, but there are {vertices}")),
            }
        }
        ends.push(at.len());
    }
    let mut out = PolygonFaces::new(what, polys);
    let mut from = 0;
    for end in ends {
        let poly = &at[from..end];
        from = end;
        let p = |k: usize| points[poly[k] as usize];
        match poly.len() {
            3 => out.polygon(&[p(0), p(1), p(2)], None, None)?,
            4 => out.polygon(&[p(0), p(1), p(2), p(3)], None, None)?,
            n => {
                let first = out.faces;
                (1..n - 1).try_for_each(|k| out.polygon(&[p(0), p(k), p(k + 1)], None, None))?;
                if flat_together(&[(0..n).map(p).collect()]) {
                    out.b.one_face(first..out.faces);
                }
            }
        }
    }
    Ok(made(&out.done()))
}
