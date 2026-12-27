// SPDX-License-Identifier: MIT
//! UV charts: faces split into charts across shared edges, and each chart laid out in texture repeats (UV 1.0 is one
//! tile, which repeats). A flat or gently bent chart is unfolded across its shared edges
//! into one plane, framed on the ship's nearest axis or its longest straight edge; a cylinder, cone or revolved shape
//! is mapped around its axis, as the designer's Cylindrical tool does (OpenShoresMain@5972fc2
//! src/lib/math/auscface.cpp:695-734), with the seam on its least visible edge.

// A comparison is written as the original has it: a NaN goes where it went.
#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::needless_range_loop)]

use crate::format::clamp::FaceOf;
use crate::given::MeshFace;
use crate::js::jsmath::{asin, atan2, cos, hypot2, sin};
use crate::js::jsnum::{js_max, js_min, js_round, js_sign, to_js_string};
use crate::js::map::{JsMap, JsSet};
use crate::mesh::{Around, Hint, MeshBuilder};
use crate::planned::Makers;
use crate::texture::mesh2d::{canonical, half_cots, least_squares, local_at, quality, ranks, weld, Canonical, CanonicalAsGiven, Constraint, Quality, Term};
use crate::texture::symmetry::{mates_of, split_patches, Mates};
use crate::texture::tjoin::{t_joins, TJoin};
use crate::texture::unfold::{unfold_chart, UnfoldChartO};
use crate::texture::wrap::{layout_wrap, wrap_skin, SkinOptions, SkinOptionsAlong, WrapOptions, WrapSkinResult, GENTLE_DEG};
use crate::vec3::{cross, distance, dot, each, largest_up, length, scale, sub, unit_across, unit_recip_or_zero as unit, Vec2, Vec3};
use std::cell::Cell;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::f64::consts::{FRAC_1_SQRT_2, FRAC_PI_2, PI};
use std::rc::Rc;
use std::sync::OnceLock;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

pub type UV = Vec2;

pub(crate) const TAU: f64 = 2.0 * PI;

/// `x` wrapped into (-π, π].
pub(crate) fn wrap_pi(x: f64) -> f64 {
    x - TAU * ((x - PI) / TAU).ceil()
}

/// `x` wrapped into [0, 2π).
pub(crate) fn wrap_tau(x: f64) -> f64 {
    ((x % TAU) + TAU) % TAU
}

fn radians(deg: f64) -> f64 {
    (deg * PI) / 180.0
}

// ------------------------------------------------------------------ faces

/// Below this, in square feet, a face has no area to texture.
pub const ZERO_AREA_SQFT: f64 = 1e-8;

/// A face's area, outward unit normal (area-weighted over its triangles) and centroid.
#[derive(Clone, Copy)]
pub struct FaceGeom {
    pub area: f64,
    pub normal: Vec3,
    pub centroid: Vec3,
}

/// A face's geometry, kept on its mesh once worked out.
pub fn face_geom((m, f): FaceOf<'_>) -> FaceGeom {
    let all = m.memo.get_or_init(Box::default).face_geoms.get_or_init(|| (0..m.faces()).map(|_| OnceLock::new()).collect());
    *all[f as usize].get_or_init(|| {
        let (pos, nrm) = (m.shape.pos.view(), m.nrm.view());
        geom_of(pos.tris_of(m.tris(f)).zip(nrm.tris_of(m.tris(f))).map(|(p, n)| (each(p, |v| *v), each(n, |v| *v))))
    })
}

/// The geometry of a face of these triangles: their corners' positions and normals.
pub(crate) fn geom_of(tris: impl Iterator<Item = ([Vec3; 3], [Vec3; 3])>) -> FaceGeom {
    fn add_to(acc: &mut Vec3, a: &Vec3, k: f64) {
        for i in 0..3 {
            acc[i] += a[i] * k;
        }
    }
    let (mut n, mut c, mut vn) = ([0.0; 3], [0.0; 3], [0.0; 3]);
    let mut area = 0.0;
    let mut first = None;
    for (p, normals) in tris {
        first.get_or_insert(p[0]);
        let cr = cross(&sub(&p[1], &p[0]), &sub(&p[2], &p[0]));
        let ar = length(&cr) / 2.0;
        if !ar.is_finite() {
            continue;
        }
        add_to(&mut n, &cr, 1.0);
        area += ar;
        for k in 0..3 {
            add_to(&mut c, &p[k], ar / 3.0);
            add_to(&mut vn, &normals[k], 1.0);
        }
    }
    // The game stores triangles clockwise seen from outside, so the cross product points in; the stored normals say
    // which way is out when they are there.
    let mut normal = unit(&n);
    let hint = dot(&normal, &vn);
    if hint < 0.0 || (hint == 0.0 && length(&normal) > 0.0) {
        normal = scale(&normal, -1.0);
    }
    let centroid = if area > 0.0 { [c[0] / area, c[1] / area, c[2] / area] } else { first.unwrap_or([0.0; 3]) };
    FaceGeom { area, normal, centroid }
}

/// Why a face can't be textured (no area), or None.
pub fn degenerate((m, f): FaceOf<'_>, g: &FaceGeom) -> Option<String> {
    if g.area > ZERO_AREA_SQFT {
        return None;
    }
    let ps = || m.shape.pos.view().iter_of(m.corners(f));
    let far = ps().any(|p| ps().any(|q| distance(p, q) > 1e-6));
    Some(if far { "zero area: its corners are collinear" } else { "zero area: its corners coincide" }.to_owned())
}

/// Off the round numbers, so that values that come up (a half, a 32nd, a tenth) don't lie where rounding goes either
/// way on the last bit.
const OFF: f64 = 0.2371;

/// `x` rounded to `1/k`, for telling ties.
fn tie_at(x: f64, k: f64) -> f64 {
    js_round(x * k + OFF)
}

fn tie(x: f64) -> f64 {
    tie_at(x, 1e4)
}

/// A position's key: equal positions within 1e-4 ft share one (shared edges are equal positions, not shared vertices).
pub fn pos_key(p: &Vec3) -> String {
    let [x, y, z] = p.map(|v| js_round(v * 1e4 + OFF));
    if [x, y, z].iter().all(|v| v.abs() < 1e15) {
        return format!("{},{},{}", x as i64, y as i64, z as i64);
    }
    format!("{},{},{}", to_js_string(x), to_js_string(y), to_js_string(z))
}

#[derive(Clone, Debug)]
pub struct Edge {
    pub key: String,
    pub a: Vec3,
    pub b: Vec3,
}

impl Edge {
    /// Its key's two halves: its ends' posKeys, the lesser first.
    pub fn ends(&self) -> (&str, &str) {
        self.key.split_once('|').unwrap_or((&self.key, ""))
    }
}

/// A face's outline: the edges of its triangles that no other triangle of the face shares. `keys`: its corners' posKeys,
/// when known. (`outline_of` gives the kept one without a copy.)
pub fn face_edges(f: FaceOf<'_>, keys: Option<&[Vec<String>]>) -> Vec<Edge> {
    match keys {
        Some(keys) => {
            let (pos, first) = (f.0.shape.pos.view(), f.0.tris(f.1).start);
            edges_by_keys(keys.len(), |t, c| *pos.tri(first + t as u32)[c], keys)
        }
        None => outline_of(f).to_vec(),
    }
}

/// face_edges with no keys given, kept on the mesh's shape once worked out.
pub fn outline_of((m, f): FaceOf<'_>) -> &[Edge] {
    let all = m.shape.memo.get_or_init(Box::default).outlines.get_or_init(|| (0..m.faces()).map(|_| OnceLock::new()).collect());
    all[f as usize].get_or_init(|| face_edges((m, f), Some(&face_keys((m, f)))).into())
}

/// Each triangle corner's posKey.
pub fn face_keys((m, f): FaceOf<'_>) -> Vec<Vec<String>> {
    m.shape.pos.view().tris_of(m.tris(f)).map(|t| t.iter().map(|p| pos_key(p)).collect()).collect()
}

/// The outline of `n` triangles with these positions (of a triangle's corner) and keys.
pub(crate) fn edges_by_keys(n: usize, pos: impl Fn(usize, usize) -> Vec3, keys: &[Vec<String>]) -> Vec<Edge> {
    fn ordered<'a>(ka: &'a str, kb: &'a str) -> (&'a str, &'a str) {
        if ka < kb { (ka, kb) } else { (kb, ka) }
    }
    let edge = |t: usize, i: usize| {
        let (x, y) = ordered(&keys[t][i], &keys[t][(i + 1) % 3]);
        Edge { key: format!("{x}|{y}"), a: pos(t, i), b: pos(t, (i + 1) % 3) }
    };
    if let [k] = &keys[..n] {
        if k[0] != k[1] && k[1] != k[2] && k[0] != k[2] {
            return (0..3).map(|i| edge(0, i)).collect();
        }
    }
    let mut at: HashMap<(&str, &str), usize> = HashMap::with_capacity(n * 2);
    let mut seen: Vec<(usize, usize, u32)> = Vec::new();
    for t in 0..n {
        for i in 0..3 {
            let (ka, kb) = (keys[t][i].as_str(), keys[t][(i + 1) % 3].as_str());
            if ka == kb {
                continue;
            }
            let k = *at.entry(ordered(ka, kb)).or_insert(seen.len());
            if k == seen.len() {
                seen.push((t, i, 0));
            }
            seen[k].2 += 1;
        }
    }
    seen.into_iter().filter(|e| e.2 == 1).map(|(t, i, _)| edge(t, i)).collect()
}

// ------------------------------------------------------------------ charts

/// One face to lay out.
#[derive(Clone)]
pub struct ChartFace {
    pub face: MeshFace,
    pub g: FaceGeom,
    pub edges: Vec<Edge>,
    /// Each triangle corner's posKey.
    pub keys: Vec<Vec<String>>,
    /// Its place among the faces by area, the largest 0; faces of one area share one.
    pub size: f64,
}

impl ChartFace {
    /// Its triangles' corners.
    pub fn tris(&self) -> impl ExactSizeIterator<Item = [&Vec3; 3]> + Clone {
        let m = &self.face.mesh;
        m.shape.pos.view().tris_of(m.tris(self.face.face))
    }
}

/// A face's neighbor across a shared edge.
#[derive(Clone)]
pub struct Neighbor {
    pub j: usize,
    pub e: Rc<Edge>,
}

/// For each face, its neighbors across shared edges, with the edge.
fn neighbors(items: &[ChartFace]) -> Vec<Vec<Neighbor>> {
    let mut by_edge: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, it) in items.iter().enumerate() {
        for e in &it.edges {
            by_edge.entry(&e.key).or_default().push(i);
        }
    }
    items
        .iter()
        .enumerate()
        .map(|(i, it)| {
            let mut out = Vec::new();
            for e in &it.edges {
                let l = &by_edge[e.key.as_str()];
                if l.iter().any(|j| *j != i) {
                    let e = Rc::new(e.clone());
                    out.extend(l.iter().filter(|j| **j != i).map(|j| Neighbor { j: *j, e: e.clone() }));
                }
            }
            out
        })
        .collect()
}

/// Flood fill: faces joined across shared edges where `join(from, to, root)` says so; each chart lists face numbers.
fn flood(items: &[ChartFace], members: &[usize], nb: &[Vec<Neighbor>], join: impl Fn(usize, usize, usize) -> bool) -> Vec<Vec<usize>> {
    let mut left: HashSet<usize> = members.iter().copied().collect();
    let mut out = Vec::new();
    // The largest face left seeds the chart, so the frame comes from the face that shows most; of equals, the first.
    for root in by_size(items, members) {
        if left.remove(&root) {
            out.push(grown(root, nb, &mut left, &join));
        }
    }
    out
}

/// The chart that grows from `root` over the faces `left`, which it takes out of them.
fn grown(root: usize, nb: &[Vec<Neighbor>], left: &mut HashSet<usize>, join: &impl Fn(usize, usize, usize) -> bool) -> Vec<usize> {
    let mut chart = vec![root];
    let mut k = 0;
    while k < chart.len() {
        let i = chart[k];
        k += 1;
        for &Neighbor { j, .. } in &nb[i] {
            if left.contains(&j) && join(i, j, root) {
                left.remove(&j);
                chart.push(j);
            }
        }
    }
    chart
}

/// Faces by size, the largest first; of equals, the first.
fn by_size(items: &[ChartFace], members: &[usize]) -> Vec<usize> {
    let mut l = members.to_vec();
    l.sort_by(|i, j| items[*i].size.total_cmp(&items[*j].size).then(i.cmp(j)));
    l
}

// ------------------------------------------------------------------ eigen (3×3 symmetric, Jacobi)

/// The eigenvalues, largest first, and a vector for each.
pub(crate) fn eigen_sym(m: &[[f64; 3]; 3]) -> ([f64; 3], [Vec3; 3]) {
    let mut a = *m;
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..50 {
        let off = a[0][1] * a[0][1] + a[0][2] * a[0][2] + a[1][2] * a[1][2];
        if off < 1e-24 {
            break;
        }
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            if a[p][q].abs() < 1e-300 {
                continue;
            }
            let theta: f64 = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
            let sign = if theta == 0.0 || theta.is_nan() { 1.0 } else { js_sign(theta) };
            let t = sign / (theta.abs() + (theta * theta + 1.0).sqrt());
            let c = 1.0 / (t * t + 1.0).sqrt();
            let s = t * c;
            for row in &mut a {
                let (akp, akq) = (row[p], row[q]);
                row[p] = c * akp - s * akq;
                row[q] = s * akp + c * akq;
            }
            for k in 0..3 {
                let (apk, aqk) = (a[p][k], a[q][k]);
                a[p][k] = c * apk - s * aqk;
                a[q][k] = s * apk + c * aqk;
            }
            for row in &mut v {
                let (vkp, vkq) = (row[p], row[q]);
                row[p] = c * vkp - s * vkq;
                row[q] = s * vkp + c * vkq;
            }
        }
    }
    let mut idx = [0, 1, 2];
    idx.sort_by(|&i, &j| a[j][j].partial_cmp(&a[i][i]).unwrap_or(Ordering::Equal));
    (idx.map(|i: usize| a[i][i]), idx.map(|i| [v[0][i], v[1][i], v[2][i]]))
}

/// How far, in degrees, normals may stray from a fitted cylinder or cone.
const FIT_DEG: f64 = 5.0;

/// The axis a chart's normals fit, when they are all at one angle to it within FIT_DEG (a cylinder: square to it; a
/// cone: at its slope), and spread round it; with the axis' place, from the normals' lines. None when they don't fit.
fn fit_around(items: &[ChartFace], chart: &[usize]) -> Option<(Vec3, Vec3)> {
    if chart.len() < 3 {
        return None;
    }
    let mut w = 0.0;
    let mut mean = [0.0; 3];
    for &i in chart {
        let g = &items[i].g;
        for k in 0..3 {
            mean[k] += g.normal[k] * g.area;
        }
        w += g.area;
    }
    if !(w > 0.0) {
        return None;
    }
    let m = [mean[0] / w, mean[1] / w, mean[2] / w];
    let mut cov = [[0.0; 3]; 3];
    for &i in chart {
        let d = sub(&items[i].g.normal, &m);
        for r in 0..3 {
            for c in 0..3 {
                cov[r][c] += (items[i].g.area * d[r] * d[c]) / w;
            }
        }
    }
    let (values, vectors) = eigen_sym(&cov);
    // The normals must spread in two directions (a ring), not one (a fold between two flat faces) or none.
    if !(values[1] > 1e-3) {
        return None;
    }
    let axis = largest_up(&unit(&vectors[2]));
    let along = dot(&m, &axis);
    // A shallow cone (faces turned more than 45° toward its axis) is nearly flat: mapped round, it would stretch along v.
    if along.abs() > FRAC_1_SQRT_2 {
        return None;
    }
    let tol = sin(radians(FIT_DEG));
    if chart.iter().any(|i| (dot(&items[*i].g.normal, &axis) - along).abs() > tol) {
        return None;
    }
    // The axis' place: the point, in the plane across the axis, nearest every face's normal line.
    let r0 = unit_across(&axis);
    let r1 = cross(&axis, &r0);
    let (mut a11, mut a12, mut a22, mut b1, mut b2) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for &i in chart {
        let FaceGeom { normal, centroid, area } = &items[i].g;
        let (nx, ny) = (dot(normal, &r0), dot(normal, &r1));
        let l = hypot2(nx, ny);
        if !(l > 1e-9) {
            continue;
        }
        let (mx, my) = (-ny / l, nx / l); // square to the normal's line, in the plane
        let (cx, cy) = (dot(centroid, &r0), dot(centroid, &r1));
        let k = mx * cx + my * cy;
        a11 += area * mx * mx;
        a12 += area * mx * my;
        a22 += area * my * my;
        b1 += area * mx * k;
        b2 += area * my * k;
    }
    let det: f64 = a11 * a22 - a12 * a12;
    if !(det.abs() > 1e-12 * ((a11 + a22) * (a11 + a22))) {
        return None;
    }
    let px = (b1 * a22 - b2 * a12) / det;
    let py = (a11 * b2 - a12 * b1) / det;
    Some((axis, [px * r0[0] + py * r1[0], px * r0[1] + py * r1[1], px * r0[2] + py * r1[2]]))
}

// ------------------------------------------------------------------ layouts

/// Each face's UVs, one per triangle corner in `tris` order, in repeats.
pub type Layout = JsMap<u32, Vec<Vec<Vec2>>>;

/// The same by item, as it is worked with here.
type Lay = JsMap<usize, Vec<[Vec2; 3]>>;

/// Which way is up the ship on a face with this normal: z on a wall, y on a deck. The frame [U, V] of its texture.
fn upright(n: &Vec3) -> [Vec3; 2] {
    let up = if n[2].abs() < FRAC_1_SQRT_2 - 1e-5 { [0.0, 0.0, 1.0] } else { [0.0, 1.0, 0.0] };
    let v = unit(&sub(&up, &scale(n, dot(&up, n))));
    [cross(&v, n), v]
}

/// The frame a flat chart takes from its first face: v up the ship (z) on a wall, forward (y) on a deck; u = v × n, so
/// the texture reads unmirrored from outside. Or the chart's longest straight edge, when it runs within 10° of that:
/// panel lines then follow the edge.
fn frame_of(items: &[ChartFace], chart: &[usize]) -> [Vec3; 2] {
    let n = &items[chart[0]].g.normal;
    let [u, v] = upright(n);
    let mut count: HashMap<&str, u32> = HashMap::new();
    if chart.len() > 1 {
        for e in chart.iter().flat_map(|i| &items[*i].edges) {
            *count.entry(&e.key).or_default() += 1;
        }
    }
    // Edges as long as each other that run different ways (a trapezoid's two sides) don't say which.
    struct Best {
        l: f64,
        alpha: f64,
        split: bool,
    }
    let mut best: Option<Best> = None;
    for &i in chart {
        if dot(&items[i].g.normal, n) < 0.9999 {
            continue;
        }
        for e in &items[i].edges {
            if chart.len() > 1 && count[e.key.as_str()] != 1 {
                continue;
            }
            let d = sub(&e.b, &e.a);
            let (du, dv) = (dot(&d, &u), dot(&d, &v));
            let l = hypot2(du, dv);
            let mut alpha = atan2(dv, du);
            alpha -= FRAC_PI_2 * js_round(alpha / FRAC_PI_2);
            match &mut best {
                Some(b) if !(l > b.l + 1e-4) => {
                    let off = (alpha - b.alpha).abs();
                    if l > b.l - 1e-4 && off > 1e-4 && off < FRAC_PI_2 - 1e-4 {
                        b.split = true;
                    }
                }
                _ => best = Some(Best { l, alpha, split: false }),
            }
        }
    }
    let Some(Best { alpha, split: false, .. }) = best else { return [u, v] };
    if !(alpha.abs() > 1e-12) || alpha.abs() > (10.0 * PI) / 180.0 {
        return [u, v];
    }
    let (c, s) = (cos(alpha), sin(alpha));
    [
        [c * u[0] + s * v[0], c * u[1] + s * v[1], c * u[2] + s * v[2]],
        [-s * u[0] + c * v[0], -s * u[1] + c * v[1], -s * u[2] + c * v[2]],
    ]
}

/// The most any triangle of a flat chart may be stretched, and all of it on average (larger scale over smaller, less
/// 1), before the chart is split.
pub const FLAT_MAX_STRETCH: f64 = 0.2;
pub const FLAT_MEAN_STRETCH: f64 = 0.1;

/// How far a flat chart may be stretched (at most, and on average), and two joined by relaxing (on average).
struct Limits {
    max: f64,
    mean: f64,
    join: f64,
}

/// A flat chart: its faces, the one that frames it first, and their UVs in feet.
struct FlatPiece {
    faces: Vec<usize>,
    uvs: HashMap<usize, Rc<[[Vec2; 3]]>>,
    /// Edges inside it that it doesn't join across (an unrolled pipe's seam).
    cut: JsSet<String>,
}

/// One of a list of pieces: a number no other has, and on a part that is its own mirror image the number of the piece
/// that is this one's (its own, when it lies across the middle).
#[derive(Clone)]
struct Piece {
    p: Rc<FlatPiece>,
    id: usize,
    mate: Option<usize>,
}

impl FlatPiece {
    fn new(faces: Vec<usize>, uvs: JsMap<usize, Vec<[Vec2; 3]>>, cut: JsSet<String>) -> Rc<FlatPiece> {
        Rc::new(FlatPiece { faces, uvs: uvs.into_entries().map(|(i, uv)| (i, uv.into())).collect(), cut })
    }

    fn quality(&self, items: &[ChartFace]) -> Quality {
        quality(items, &self.faces, |i| &self.uvs[&i])
    }
}

/// `p` mirrored, left to right. It lies where its own frame would put it (a flat chart's UVs are its place in the ship
/// along its frame), so it runs on from what it meets at T-junctions.
fn mirrored(items: &[ChartFace], m: &Mates, p: &FlatPiece) -> Rc<FlatPiece> {
    let [u, v] = frame_of(items, &p.faces);
    // A face of no shape to lay out, all at 0, stays there.
    let none = p.uvs.values().all(|ts| ts.iter().flatten().all(|q| q[0] == 0.0 && q[1] == 0.0));
    let (du, dv) = if none { (0.0, 0.0) } else { (m.twice * u[0], -m.twice * v[0]) };
    let faces: Vec<usize> = p.faces.iter().map(|i| m.face[*i] as usize).collect();
    let uvs = p.faces.iter().zip(&faces).map(|(i, j)| (*j, (m.uvs)(*i as u32, &p.uvs[i]).iter().map(|t| t.map(|[a, b]| [a + du, b + dv])).collect())).collect();
    Rc::new(FlatPiece { faces, uvs, cut: p.cut.iter().map(|k| (m.edge_key)(k)).collect() })
}

/// Charts unroll together exactly when no triangle of the two is stretched more than this.
const EXACT_STRETCH: f64 = 0.02;
/// Two charts of at most this many faces may also be joined when relaxing them keeps the mean stretch to JOIN_MEAN_STRETCH.
const JOIN_FACES: usize = 64;
const JOIN_MEAN_STRETCH: f64 = 0.03;
const STRICT: Limits = Limits { max: FLAT_MAX_STRETCH, mean: FLAT_MEAN_STRETCH, join: JOIN_MEAN_STRETCH };
/// What charts may be stretched instead where that breaks the texture much less (LOOSE_GAIN of the breaks at most): a
/// few pinched corners on a small bowl show less than panel lines that end in the middle of it.
const LOOSE: Limits = Limits { max: 1.25, mean: 0.12, join: 0.12 };
const LOOSE_GAIN: f64 = 0.85;
/// Tried on regions of up to this many faces: larger ones gained next to nothing where measured, and cost the most.
const LOOSE_FACES: usize = 128;

/// An edge between two charts, the face of each on it, and whether the bend there is gentle.
struct Border<'a> {
    e: &'a Edge,
    i: usize,
    j: usize,
    gentle: bool,
}

/// A chart moved rigidly to meet another: its middle, theirs, and the turn.
struct RigidMove {
    ax: f64,
    ay: f64,
    bx: f64,
    by: f64,
    c: f64,
    s: f64,
    h: f64,
}

impl RigidMove {
    fn of(&self, q: &Vec2) -> Vec2 {
        let (x, y) = (q[0] - self.bx, q[1] - self.by);
        [self.ax + (self.c * x - self.s * y) / self.h, self.ay + (self.s * x + self.c * y) / self.h]
    }
}

/// Breaks, and the length of them; gentle: those on bends under GENTLE_DEG.
#[derive(Default)]
struct Breaks {
    count: u32,
    gentle: u32,
    ft: f64,
    gentle_ft: f64,
}

impl Breaks {
    /// Whether it breaks the texture nowhere more than `a`: not in number, nor on gentle bends, where a break shows
    /// more, in number or in length.
    fn no_worse(&self, a: &Breaks) -> bool {
        self.count <= a.count && self.gentle <= a.gentle && self.gentle_ft <= a.gentle_ft + 1e-2
    }

    /// One more, `l` long, between faces whose normals' cosine is `c`.
    fn tally(&mut self, c: f64, l: f64) {
        static GENTLE: OnceLock<f64> = OnceLock::new();
        self.count += 1;
        self.ft += l;
        if c > *GENTLE.get_or_init(|| cos(radians(GENTLE_DEG))) {
            self.gentle += 1;
            self.gentle_ft += l;
        }
    }
}

/// The keys of the longest run of `edges` joined end to end.
fn longest_run<'a>(edges: &[Border<'a>]) -> HashSet<&'a str> {
    let mut ends: HashMap<&str, Vec<usize>> = HashMap::new();
    for (k, x) in edges.iter().enumerate() {
        for p in x.e.key.split('|') {
            ends.entry(p).or_default().push(k);
        }
    }
    let mut left = vec![true; edges.len()];
    let (mut best, mut best_l): (Vec<usize>, f64) = (Vec::new(), -1.0);
    for s in 0..edges.len() {
        if !std::mem::replace(&mut left[s], false) {
            continue;
        }
        let mut run = vec![s];
        let mut k = 0;
        while k < run.len() {
            let e = edges[run[k]].e;
            k += 1;
            for q in e.key.split('|').flat_map(|p| &ends[p]) {
                if std::mem::replace(&mut left[*q], false) {
                    run.push(*q);
                }
            }
        }
        let l = tie(run.iter().fold(0.0, |t, k| t + distance(&edges[*k].e.a, &edges[*k].e.b)));
        if l > best_l {
            best = run;
            best_l = l;
        }
    }
    best.iter().map(|k| edges[*k].e.key.as_str()).collect()
}

/// A face no flat chart takes whole (its triangles fold over each other): each triangle in its own plane.
fn layout_triangles(it: &ChartFace) -> Vec<[Vec2; 3]> {
    it.tris()
        .map(|t| match local_at(t, &it.g.normal) {
            None => [[0.0; 2]; 3],
            Some(l) => {
                let [u, v] = upright(&l.n);
                t.map(|p| [dot(p, &u), dot(p, &v)])
            }
        })
        .collect()
}

/// How many repeats of the image a unit of v is, up it: a layout's unit is `tile_ft` feet both ways, and a repeat that
/// wide is tile_ft / rise high on an image `rise` times as wide as it is high (1 for a square one). The layout stays in
/// units (its shape is the faces'); only what counts whole repeats reads this, and `shaped` makes v repeats last.
type Rise = f64;

/// `v` units to the nearest whole repeat up the image, as units.
fn whole_up(v: f64, rise: Rise) -> f64 {
    if rise == 1.0 { js_round(v) } else { js_round(v * rise) / rise }
}

/// Shifts a chart's UVs by whole repeats so they start near 0: the same look (textures repeat), smaller numbers.
fn recenter(chart: &[usize], out: &mut Lay, rise: Rise) {
    let (mut mu, mut mv) = (f64::INFINITY, f64::INFINITY);
    for uv in chart.iter().filter_map(|i| out.get(i)).flatten().flatten() {
        mu = js_min(mu, uv[0]);
        mv = js_min(mv, uv[1]);
    }
    let su = if mu.is_finite() { (mu + 1e-9).floor() } else { 0.0 };
    let sv = if mv.is_finite() { (mv * rise + 1e-9).floor() / rise } else { 0.0 };
    if su == 0.0 && sv == 0.0 {
        return;
    }
    for i in chart {
        for uv in out.get_mut(i).into_iter().flatten().flatten() {
            uv[0] -= su;
            uv[1] -= sv;
        }
    }
}

/// Two hints that map the same way round the same axis.
fn same_around(h: &Hint, k: &Hint) -> bool {
    match (h, k) {
        (Hint::Around { kind, axis, center }, Hint::Around { kind: k2, axis: a2, center: c2 }) => {
            kind == k2 && (0..3).all(|i| (axis[i] - a2[i]).abs() < 1e-9) && (0..3).all(|i| (center[i] - c2[i]).abs() < 1e-6)
        }
        _ => false,
    }
}

/// How far, in degrees, a flat chart's faces may turn from its root face before it is split.
const FLAT_SPREAD_DEG: f64 = 60.0;
const WIDE_SPREAD_DEG: f64 = 75.0;
/// The least a chart that came out badly is split to: below this its faces are flat to each other.
const MIN_SPREAD_DEG: f64 = 2.0;
/// A ring found from the geometry may be stretched this much when mapped round its axis by angle (a whole number of
/// repeats costs up to 0.5); past it, it isn't round, or is too small for a whole repeat, and is wrapped by its
/// section's length instead. A shape builder's cylinder may be stretched twice that; its cones and spheres, which
/// pinch by nature, however much.
const AROUND_MAX_STRETCH: f64 = 0.5;
/// A tapered ring pinches at its small end: allowed to here, where the ring as a whole is stretched AROUND_MAX_STRETCH at most.
const TAPER_MAX_STRETCH: f64 = 2.0;

#[derive(Clone)]
pub struct LayoutChartsGiven {
    pub face: MeshFace,
}

/// A layout, its charts, and the edges (by key) inside a chart it doesn't join across: the seams of the pipes and cones
/// it unrolled, so several where a part has several (Atlantis part 15: 3). For telling a seam from a fault only: the
/// texture breaks there all the same, and uv_report's breaks count it.
#[derive(Clone)]
pub struct Charts {
    pub layout: Layout,
    pub charts: Vec<Vec<u32>>,
    pub seams: JsSet<String>,
}

/// The same by item.
struct ItemCharts {
    layout: Lay,
    charts: Vec<Vec<usize>>,
    seams: JsSet<String>,
}

/// UVs, in repeats of `tile_ft` feet, for faces of one mesh: charts by flood fill across shared edges whose faces are
/// within `crease_deg` of each other, each laid out around its axis (a shape builder's hint, or found from the
/// geometry) or unfolded flat. The layout, and the charts and their order, depend only on the faces' geometry: not on
/// their order, their triangles', or the corner each starts at. On an image `rise` times as wide as it is high (1 when
/// left out) a repeat is tile_ft across and tile_ft / rise up, so the texture keeps its shape.
pub fn layout_charts(given: &[LayoutChartsGiven], tile_ft: f64, crease_deg: f64, rise: Option<f64>) -> Charts {
    let rise = rise.unwrap_or(1.0);
    let given: Vec<CanonicalAsGiven> = given.iter().map(|g| CanonicalAsGiven { face: g.face.clone() }).collect();
    let c = canonical(&given);
    let all: Vec<usize> = (0..c.items.len()).collect();
    let l = restored(&c, charts_of(&c.items, &neighbors(&c.items), &all, tile_ft, crease_deg, rise), rise);
    let layout = l.layout.into_entries().map(|(i, uvs)| (i as u32, uvs.iter().map(|t| t.to_vec()).collect())).collect();
    Charts { layout, charts: numbers(l.charts), seams: l.seams }
}

fn numbers(charts: Vec<Vec<usize>>) -> Vec<Vec<u32>> {
    charts.into_iter().map(|ch| ch.into_iter().map(|i| i as u32).collect()).collect()
}

/// What the wrap projection gives: a layout and its charts, and what the caller should know.
#[derive(Clone)]
pub struct WrappedLayout {
    pub layout: JsMap<u32, Vec<[Vec2; 3]>>,
    pub charts: Vec<Vec<u32>>,
    pub seams: JsSet<String>,
    pub notes: Vec<String>,
    /// The length of the gentle bends it breaks on, in feet.
    pub gentle_ft: f64,
}

/// UVs for faces of one mesh by the wrap projection (wrap.rs), its ends and what it can't take laid out as charts; or
/// why the faces can't be wrapped. Independent of order, as layout_charts is, and shaped to the image as it is (`rise`,
/// 1 when left out).
pub fn layout_wrapped(given: &[LayoutChartsGiven], o: &WrapOptions, rise: Option<f64>) -> Result<WrappedLayout, String> {
    let rise = rise.unwrap_or(1.0);
    let given: Vec<CanonicalAsGiven> = given.iter().map(|g| CanonicalAsGiven { face: g.face.clone() }).collect();
    let c = canonical(&given);
    let nb = neighbors(&c.items);
    // The directions the faces' normals are least and most along.
    let mut m = [[0.0; 3]; 3];
    for g in c.items.iter().map(|it| &it.g) {
        for r in 0..3 {
            for k in 0..3 {
                m[r][k] += g.area * g.normal[r] * g.normal[k];
            }
        }
    }
    let turned = |v: Option<Vec3>| v.map(|v| if c.flipped { [-v[0], v[1], v[2]] } else { v });
    let own = eigen_sym(&m).1.map(|v| largest_up(&unit(&v)));
    let mut w = layout_wrap(&c.items, &nb, &own, &WrapOptions { axis: turned(o.axis), seam: turned(o.seam), ..o.clone() })?;
    for ch in &w.charts {
        recenter(ch, &mut w.layout, rise);
    }
    let rest = charts_of(&c.items, &nb, &w.flat, o.tile_ft, o.crease_deg, rise);
    for (i, uv) in rest.layout.into_entries() {
        w.layout.set(i, uv);
    }
    run_on(&c.items, &nb, &mut w.layout, &rest.charts, &w.charts.concat(), rise);
    // Counted once everything is laid out: faces left out of the wrap may share a chart.
    let joins = t_joins(&c.items, false);
    let broken = breaks_in(&c.items, &nb, |i| w.layout.get(&i).map(Vec::as_slice), rise, &placed_joins(&c.items, joins.iter()));
    if broken.gentle > 0 {
        let one = broken.gentle == 1;
        w.notes.push(format!(
            "{} {} on gentle bends {}{}",
            broken.gentle,
            if one { "edge" } else { "edges" },
            if one { "breaks" } else { "break" },
            if o.axis.is_some() { String::new() } else { format!(" (the axis, {}, was found: if the shape runs along another direction, however little off it, name that with axis)", w.axis) }
        ));
    }
    let mut charts = w.charts;
    charts.extend(rest.charts);
    let seams = w.seams.into_iter().chain(rest.seams.iter().cloned()).collect();
    let l = restored(&c, ItemCharts { layout: w.layout, charts, seams }, rise);
    let layout = l.layout.into_entries().map(|(i, uvs)| (i as u32, uvs)).collect();
    Ok(WrappedLayout { layout, charts: numbers(l.charts), seams: l.seams, notes: w.notes, gentle_ft: broken.gentle_ft })
}

/// How much more a foot of rim beside a deck counts than one beside a wall, and a wall than a belly: an end runs on from the top sooner.
const END_UP: f64 = 0.25;
/// Rim edges an end is tried along at most: one of hundreds is no hull's.
const END_RIM: usize = 256;

fn area_of(items: &[ChartFace], chart: &[usize]) -> f64 {
    chart.iter().fold(0.0, |s, i| s + items[*i].g.area)
}

/// The wrap's ends (caps, steps) run on from the skin. Each flat chart of `ends`, largest first, is moved, turned and
/// scaled to meet what is laid out beside it along the longest run of its rim it can, its other corners following (so
/// it is as dense as the skin there): the rest of its rim is a seam. It is stretched no more than a flat chart may be,
/// and left as it lies where it meets nothing.
fn run_on(items: &[ChartFace], nb: &[Vec<Neighbor>], layout: &mut Lay, ends: &[Vec<usize>], skin: &[usize], rise: Rise) {
    let mut done: HashSet<usize> = skin.iter().copied().collect();
    let found = t_joins(items, true);
    let joins = placed_joins(items, found.iter().filter(|t| !t.flush));
    let mut order: Vec<(f64, &Vec<usize>)> = ends.iter().map(|ch| (tie(area_of(items, ch)), ch)).collect();
    order.sort_by(|x, y| y.0.partial_cmp(&x.0).unwrap_or(Ordering::Equal));
    for (_, ch) in order {
        if let Some(p) = along_rim(items, nb, layout, ch, &done, rise) {
            // ...unless it ran on from more than that where it lay: at T-junctions, or from another flat chart.
            let with = breaks_in(items, nb, |i| p.get(&i).or_else(|| layout.get(&i)).map(Vec::as_slice), rise, &joins);
            if with.no_worse(&breaks_in(items, nb, |i| layout.get(&i).map(Vec::as_slice), rise, &joins)) {
                for (i, uv) in p.into_entries() {
                    layout.set(i, uv);
                }
            }
        }
        done.extend(ch);
    }
}

/// The last corner of a face with this key: its triangle and its place there.
fn corner_at(it: &ChartFace, key: &str) -> Option<(usize, usize)> {
    it.keys.iter().enumerate().rev().find_map(|(t, ks)| ks.iter().rposition(|k| k == key).map(|c| (t, c)))
}

/// Chart `ch` run on from the faces `done`, or None.
fn along_rim(items: &[ChartFace], nb: &[Vec<Neighbor>], layout: &Lay, ch: &[usize], done: &HashSet<usize>, rise: Rise) -> Option<Lay> {
    struct Rim {
        a: usize,
        b: usize,
        ua: Vec2,
        ub: Vec2,
        weight: f64,
    }
    let inside: HashSet<usize> = ch.iter().copied().collect();
    let w = weld(items, ch, None);
    let ids = &w.ids;
    let n = w.pos.len();
    let mut start = vec![[0.0; 2]; n];
    let corners = || ch.iter().zip(ids).flat_map(|(i, vs)| vs.iter().flatten().zip(layout.get(i).into_iter().flatten().flatten()));
    for (c, p) in corners() {
        start[*c] = *p;
    }
    // One that isn't one piece (an unrolled pipe, a face whose triangles lie apart) stays as it lies.
    if corners().any(|(c, p)| (p[0] - start[*c][0]).abs() > 1e-6 || (p[1] - start[*c][1]).abs() > 1e-6) {
        return None;
    }
    let mut rim: Vec<Rim> = Vec::new();
    for (&i, vs) in ch.iter().zip(ids) {
        for Neighbor { j, e } in &nb[i] {
            if inside.contains(j) || !done.contains(j) {
                continue;
            }
            let (ka, kb) = e.ends();
            let id = |k: &str| corner_at(&items[i], k).map(|(t, c)| vs[t][c]);
            let uv = |k: &str| corner_at(&items[*j], k).zip(layout.get(j)).map(|((t, c), uvs)| uvs[t][c]);
            rim.push(Rim { a: id(ka)?, b: id(kb)?, ua: uv(ka)?, ub: uv(kb)?, weight: distance(&e.a, &e.b) * (1.0 + END_UP * items[*j].g.normal[2]) });
        }
    }
    if rim.is_empty() || rim.len() > END_RIM {
        return None;
    }
    let mut terms: Vec<Term> = Vec::new();
    for (&i, vs) in ch.iter().zip(ids) {
        for (t, v) in items[i].tris().zip(vs) {
            let Some(l) = local_at(t, &items[i].g.normal) else { continue };
            if v[0] != v[1] && v[1] != v[2] && v[0] != v[2] {
                let w = half_cots(&l).map(|x| js_max(1e-3, x));
                terms.extend((0..3).map(|q| Term { i: v[(q + 1) % 3], j: Some(v[(q + 2) % 3]), w: w[q], want: 0.0 }));
            }
        }
    }
    let layout_of = |uv: &[Vec2]| -> Lay { ch.iter().zip(ids).map(|(i, vs)| (*i, vs.iter().map(|t| t.map(|c| uv[c])).collect())).collect() };
    // The chart with the corners of `to` held there, and the rest moved as they are; None when it can't be.
    let placed = |to: &[(usize, Vec2)]| -> Option<(Vec<Vec2>, f64)> {
        // As near as moving, turning and scaling bring it...
        let size = to.len() as f64;
        let (mut ax, mut ay, mut bx, mut by) = (0.0, 0.0, 0.0, 0.0);
        for (c, p) in to {
            ax += p[0] / size;
            ay += p[1] / size;
            bx += start[*c][0] / size;
            by += start[*c][1] / size;
        }
        let (mut cs, mut sn, mut d) = (0.0, 0.0, 0.0);
        for (c, p) in to {
            let (x, y) = (start[*c][0] - bx, start[*c][1] - by);
            cs += x * (p[0] - ax) + y * (p[1] - ay);
            sn += x * (p[1] - ay) - y * (p[0] - ax);
            d += x * x + y * y;
        }
        if !(cs * cs + sn * sn > 0.0) {
            return None;
        }
        let mut uv: Vec<Vec2> = start.iter().map(|[x, y]| [ax + (cs * (x - bx) - sn * (y - by)) / d, ay + (sn * (x - bx) + cs * (y - by)) / d]).collect();
        // ...and the rest of the way smoothly.
        if to.iter().any(|(c, p)| (uv[*c][0] - p[0]).abs() > 1e-9 || (uv[*c][1] - p[1]).abs() > 1e-9) {
            for x in 0..2 {
                let held = to.iter().map(|(c, p)| (*c, Constraint { c: *c, of: vec![], d: p[x] - uv[*c][x], off: 0.0 })).collect();
                let off = least_squares(n, terms.iter().copied(), &held)?;
                for (p, o) in uv.iter_mut().zip(off) {
                    p[x] += o;
                }
            }
        }
        let l = layout_of(&uv);
        let q = quality(items, ch, |i| l.get(&i).map_or(&[], Vec::as_slice));
        (q.mirrored == 0.0).then_some((uv, q.max))
    };
    let was = quality(items, ch, |i| layout.get(&i).map_or(&[], Vec::as_slice)).max + 1e-6;
    #[derive(Default)]
    struct Run {
        to: Vec<(usize, Vec2)>,
        on: Vec<usize>,
        weight: f64,
        uv: Vec<Vec2>,
    }
    let held_at = |to: &[(usize, Vec2)], c: usize| to.iter().find(|e| e.0 == c).map(|e| e.1);
    // `cur` with rim edge k too, the skin's whole repeats taken out.
    let more = |cur: &Run, k: usize| -> Option<Run> {
        let r = &rim[k];
        let off = match (held_at(&cur.to, r.a), held_at(&cur.to, r.b)) {
            (Some(p), _) => [p[0] - r.ua[0], p[1] - r.ua[1]],
            (None, Some(p)) => [p[0] - r.ub[0], p[1] - r.ub[1]],
            _ => [0.0, 0.0],
        };
        let w = [js_round(off[0]), whole_up(off[1], rise)];
        let mut to = cur.to.clone();
        for (c, p) in [(r.a, r.ua), (r.b, r.ub)] {
            let q = [p[0] + w[0], p[1] + w[1]];
            match held_at(&to, c) {
                Some(had) if (had[0] - q[0]).abs() > 5e-4 || (had[1] - q[1]).abs() > 5e-4 => return None,
                Some(_) => {}
                None => to.push((c, q)),
            }
        }
        let (uv, max) = placed(&to)?;
        let mut on = cur.on.clone();
        on.push(k);
        (max <= js_max(FLAT_MAX_STRETCH, was)).then_some(Run { to, on, weight: cur.weight + r.weight, uv })
    };
    let mut best: Option<Run> = None;
    for s in 0..rim.len() {
        let Some(mut run) = more(&Run::default(), s) else { continue };
        loop {
            // The next along, at either end: the longer.
            let mut next: Vec<(f64, usize)> = rim
                .iter()
                .enumerate()
                .filter(|(k, r)| !run.on.contains(k) && (held_at(&run.to, r.a).is_some() || held_at(&run.to, r.b).is_some()))
                .map(|(k, r)| (tie_at(r.weight, 1e2), k))
                .collect();
            next.sort_by(|x, y| y.0.partial_cmp(&x.0).unwrap_or(Ordering::Equal));
            match next.iter().find_map(|(_, k)| more(&run, *k)) {
                Some(g) => run = g,
                None => break,
            }
        }
        if best.as_ref().is_none_or(|b| tie_at(run.weight, 1e2) > tie_at(b.weight, 1e2)) {
            best = Some(run);
        }
    }
    best.map(|b| layout_of(&b.uv))
}

/// A T-junction with the corners of each of its faces at the ends of their edges.
struct PlacedJoin<'a> {
    t: &'a TJoin,
    at: [[(usize, usize); 2]; 2],
}

fn placed_joins<'a>(items: &[ChartFace], joins: impl Iterator<Item = &'a TJoin>) -> Vec<PlacedJoin<'a>> {
    joins.map(|t| PlacedJoin { t, at: [edge_at(&items[t.i], &t.ei), edge_at(&items[t.j], &t.ej)] }).collect()
}

/// The corners of `it` at an edge's a and b.
fn edge_at(it: &ChartFace, e: &Edge) -> [(usize, usize); 2] {
    let (ka, kb) = e.ends();
    let (x, y) = (corner_at(it, ka).unwrap_or_default(), corner_at(it, kb).unwrap_or_default());
    if pos_key(&e.a) == ka { [x, y] } else { [y, x] }
}

/// The edges, and `joins`, between laid-out faces where the layout `of` (each item's UVs) breaks.
fn breaks_in<'a>(items: &[ChartFace], nb: &[Vec<Neighbor>], of: impl Fn(usize) -> Option<&'a [[Vec2; 3]]>, rise: Rise, joins: &[PlacedJoin]) -> Breaks {
    let on = |uvs: &[[Vec2; 3]], [(ta, ca), (tb, cb)]: [(usize, usize); 2], f: f64| -> Vec2 {
        let (a, b) = (uvs[ta][ca], uvs[tb][cb]);
        [a[0] + f * (b[0] - a[0]), a[1] + f * (b[1] - a[1])]
    };
    let differs = |d: [Vec2; 2]| -> bool {
        let w = d.map(|[u, v]| [js_round(u), whole_up(v, rise)]);
        (0..2).any(|k| (d[k][0] - w[k][0]).abs() > 1e-3 || (d[k][1] - w[k][1]).abs() > 1e-3) || w[0][0] != w[1][0] || w[0][1] != w[1][1]
    };
    let facing = |i: usize, j: usize| dot(&items[i].g.normal, &items[j].g.normal);
    let mut b = Breaks::default();
    for i in 0..items.len() {
        let Some(ui) = of(i) else { continue };
        for Neighbor { j, e } in &nb[i] {
            if *j <= i {
                continue;
            }
            let Some(uj) = of(*j) else { continue };
            let (x, y) = (edge_at(&items[i], e), edge_at(&items[*j], e));
            if differs([0.0, 1.0].map(|f| less(on(ui, x, f), on(uj, y, f)))) {
                b.tally(facing(i, *j), distance(&e.a, &e.b));
            }
        }
    }
    for PlacedJoin { t, at } in joins {
        let (Some(ui), Some(uj)) = (of(t.i), of(t.j)) else { continue };
        if differs(t.ends.map(|x| less(on(ui, at[0], x.i), on(uj, at[1], x.j)))) {
            b.tally(facing(t.i, t.j), t.length);
        }
    }
    b
}

fn less(p: Vec2, q: Vec2) -> Vec2 {
    [p[0] - q[0], p[1] - q[1]]
}

/// A layout of canonical faces, for the faces as they were given, its v in repeats of an image `rise` times as wide as
/// it is high.
fn restored(c: &Canonical, l: ItemCharts, rise: Rise) -> ItemCharts {
    let mut layout: Lay = l.layout.iter().map(|(k, uvs)| (c.from[*k], c.restore(*k, uvs))).collect();
    let charts: Vec<Vec<usize>> = l.charts.iter().map(|ch| ch.iter().map(|k| c.from[*k]).collect()).collect();
    if c.flipped {
        for ch in &charts {
            recenter(ch, &mut layout, rise);
        }
    }
    if rise != 1.0 {
        for p in layout.iter_mut().flat_map(|(_, uvs)| uvs.iter_mut().flatten()) {
            p[1] *= rise;
        }
    }
    ItemCharts { layout, charts, seams: l.seams.iter().map(|k| c.edge_key(k)).collect() }
}

/// layout_charts' work, on `members` of canonical faces: a patch that only as a whole has a mirror image is one face.
fn charts_of(items: &[ChartFace], nb: &[Vec<Neighbor>], members: &[usize], tile_ft: f64, crease_deg: f64, rise: Rise) -> ItemCharts {
    let cos_crease = cos(radians(crease_deg)) - 1e-5;
    let inside: HashSet<usize> = members.iter().copied().collect();
    let patches = split_patches(items, nb, |i, j| inside.contains(&i) && inside.contains(&j) && dot(&items[i].g.normal, &items[j].g.normal) >= cos_crease);
    let own = mates_of(items);
    let apart = charts_in(items, nb, members, tile_ft, crease_deg, own.as_ref(), rise);
    if patches.is_empty() {
        return apart;
    }
    let first: HashMap<usize, usize> = patches.iter().map(|p| (p[0], p[1])).collect();
    let second: HashSet<usize> = patches.iter().map(|p| p[1]).collect();
    let of: Vec<Vec<usize>> = (0..items.len()).filter(|i| !second.contains(i)).map(|i| std::iter::once(i).chain(first.get(&i).copied()).collect()).collect();
    // The patches' faces, each a patch.
    let mut b = MeshBuilder::new(patches.len() * 2, patches.len());
    for is in of.iter().filter(|is| is.len() > 1) {
        for f in is.iter().map(|i| &items[*i].face) {
            let (pos, nrm) = (f.mesh.shape.pos.view(), f.mesh.nrm.view());
            for c in f.mesh.corners(f.face) {
                b.corner(*pos.at(c), *nrm.at(c), [0.0; 2], &[0]);
            }
        }
        b.face(3, &[0], &[], None);
    }
    let mesh = b.finish(None);
    let mut patch = 0;
    let mut merged: Vec<ChartFace> = of
        .iter()
        .map(|is| {
            if is.len() == 1 {
                return items[is[0]].clone();
            }
            let face = MeshFace { mesh: mesh.clone(), face: patch };
            patch += 1;
            let keys: Vec<Vec<String>> = is.iter().flat_map(|i| items[*i].keys.iter().cloned()).collect();
            let g = face_geom((&mesh, face.face));
            let edges = face_edges((&mesh, face.face), Some(&keys));
            ChartFace { face, g, edges, keys, size: 0.0 }
        })
        .collect();
    let rank = ranks(merged.iter().map(|m| m.g.area).collect(), |x| 1e-6 * x + 1e-9);
    let most = rank.of(f64::INFINITY);
    for m in &mut merged {
        m.size = most - rank.of(m.g.area);
    }
    // Too little of it is symmetric even so.
    let Some(mates) = mates_of(&merged) else { return apart };
    let chosen: Vec<usize> = (0..of.len()).filter(|k| inside.contains(&of[*k][0])).collect();
    let r = charts_in(&merged, &neighbors(&merged), &chosen, tile_ft, crease_deg, Some(&mates), rise);
    let mut layout: Lay = JsMap::new();
    for (k, uvs) in r.layout.iter() {
        let mut at = 0;
        for i in &of[*k] {
            let n = items[*i].keys.len();
            layout.set(*i, uvs[at..at + n].to_vec());
            at += n;
        }
    }
    // Taken whole only where that costs no breaks, and no more stretch than any flat chart may have.
    let worst = |l: &Lay| -> f64 {
        let q = quality(items, members, |i| l.get(&i).map_or(&[], Vec::as_slice));
        if q.mirrored > 0.0 { f64::INFINITY } else { q.max }
    };
    let breaks = |l: &Lay| breaks_in(items, nb, |i| l.get(&i).map(Vec::as_slice), rise, &[]);
    if !breaks(&layout).no_worse(&breaks(&apart.layout)) || worst(&layout) > js_max(FLAT_MAX_STRETCH, worst(&apart.layout)) {
        return apart;
    }
    ItemCharts { layout, charts: r.charts.iter().map(|ch| ch.iter().flat_map(|k| of[*k].iter().copied()).collect()).collect(), seams: r.seams }
}

/// Some faces laid out flat, and where they break.
struct Attempt {
    joined: Vec<Piece>,
    breaks: Breaks,
}

/// The work of charts_in: what it lays out by, and what it has laid out.
struct Laying<'a> {
    items: &'a [ChartFace],
    nb: &'a [Vec<Neighbor>],
    tile_ft: f64,
    cos_crease: f64,
    mates: Option<&'a Mates<'a>>,
    rise: Rise,
    layout: Lay,
    charts: Vec<Vec<usize>>,
    seams: JsSet<String>,
    next_id: Cell<usize>,
}

fn charts_in(items: &[ChartFace], nb: &[Vec<Neighbor>], members: &[usize], tile_ft: f64, crease_deg: f64, mates: Option<&Mates>, rise: Rise) -> ItemCharts {
    // A thousandth of a degree's grace: positions are f32, and 12-sided tubes turn exactly the default 30 degrees.
    let cos_crease = cos(radians(crease_deg)) - 1e-5;
    let mut l = Laying { items, nb, tile_ft, cos_crease, mates, rise, layout: JsMap::new(), charts: Vec::new(), seams: JsSet::new(), next_id: Cell::new(0) };
    for chart in flood(items, members, nb, |i, j, _| dot(&items[i].g.normal, &items[j].g.normal) >= cos_crease) {
        let hint = |i: usize| items[i].face.mesh.hint(items[i].face.face);
        if let Some(h0 @ Hint::Around { kind, axis, center }) = hint(chart[0]) {
            if chart.iter().all(|i| hint(*i).is_some_and(|h| same_around(&h0, &h))) {
                l.around(&chart, &axis, &center, kind, if kind == Around::Cylinder { 2.0 * AROUND_MAX_STRETCH } else { f64::INFINITY });
                continue;
            }
        }
        match fit_around(items, &chart) {
            Some((axis, center)) => l.around(&chart, &axis, &center, Around::Cylinder, AROUND_MAX_STRETCH),
            None => l.flat(&chart),
        }
    }
    ItemCharts { layout: l.layout, charts: l.charts, seams: l.seams }
}

fn good(q: &Quality, lim: &Limits) -> bool {
    q.mirrored == 0.0 && q.max <= lim.max && q.mean <= lim.mean
}

impl<'a> Laying<'a> {
    fn facing(&self, i: usize, j: usize) -> f64 {
        dot(&self.items[i].g.normal, &self.items[j].g.normal)
    }

    fn piece(&self, p: Rc<FlatPiece>) -> Piece {
        let id = self.next_id.get();
        self.next_id.set(id + 1);
        Piece { p, id, mate: None }
    }

    /// `p` and its mirror image, each the other's mate.
    fn pair(&self, m: &Mates, mut p: Piece) -> [Piece; 2] {
        let mut q = self.piece(mirrored(self.items, m, &p.p));
        q.mate = Some(p.id);
        p.mate = Some(q.id);
        [p, q]
    }

    fn unfold(&self, faces: &[usize], o: &UnfoldChartO) -> Option<crate::texture::unfold::UnfoldChartResult> {
        unfold_chart(self.items, faces, &frame_of(self.items, faces), o)
    }

    /// A chart as it is laid out: its UVs (of an item) times `k`.
    fn take<'u>(&mut self, chart: &[usize], uvs: impl Fn(usize) -> Option<&'u [[Vec2; 3]]>, k: f64) {
        for &i in chart {
            self.layout.set(i, uvs(i).unwrap_or(&[]).iter().map(|t| t.map(|p| [p[0] * k, p[1] * k])).collect());
        }
        recenter(chart, &mut self.layout, self.rise);
        self.charts.push(chart.to_vec());
    }

    /// Flat charts: split where faces turn too far from the root, so a dome or a sphere isn't unfolded into one sheet;
    /// a chart that comes out mirrored or too stretched is split finer, until its faces are flat to each other. Then
    /// neighbors that unroll together exactly are joined (the strips of a pipe, or a deck, its rounded edge and a wall).
    /// A few faces are tried with a wider turn too, and laid out whichever way breaks fewer edges.
    fn flat(&mut self, faces: &[usize]) {
        // Faces that are their own mirror image are laid out so: what one side does, the other does.
        let inside: HashSet<i32> = faces.iter().map(|i| *i as i32).collect();
        let paired = self.mates.filter(|m| faces.iter().any(|i| m.side[*i] != 0) && faces.iter().all(|i| inside.contains(&m.face[*i])));
        let mut best = self.best_of(faces, None);
        if let Some(m) = paired.filter(|_| best.breaks.count > 0) {
            // Unless one side's breaks being the other's costs more of them, or (a mirror image of the same corners may be
            // triangulated another way) a side comes out worse.
            let both = self.best_of(faces, Some(m));
            let stretched = |ps: &[Piece]| {
                ps.iter().map(|p| p.p.quality(self.items)).fold(f64::NEG_INFINITY, |s, q| js_max(s, if q.mirrored > 0.0 { f64::INFINITY } else { q.max }))
            };
            if both.breaks.no_worse(&best.breaks) && stretched(&both.joined) <= js_max(FLAT_MAX_STRETCH, stretched(&best.joined)) {
                best = both;
            }
        }
        for Piece { p, .. } in best.joined {
            for k in p.cut.iter() {
                self.seams.add(k.clone());
            }
            self.take(&p.faces, |i| p.uvs.get(&i).map(|uv| &**uv), 1.0 / self.tile_ft);
        }
    }

    fn attempt(&self, faces: &[usize], m: Option<&Mates>, spread: f64, lim: &Limits) -> Attempt {
        let mut joined: Vec<Piece> = Vec::new();
        match m {
            Some(m) => self.both_sides(m, faces, spread, &mut joined, lim),
            None => self.flat_into(faces, spread, &mut joined, lim),
        }
        if joined.len() >= 2 {
            joined = self.join_pieces(&self.join_pieces(&joined, false, lim, m), true, lim, m);
        }
        let breaks = self.breaks_of(&joined);
        Attempt { joined, breaks }
    }

    fn best_of(&self, faces: &[usize], m: Option<&Mates>) -> Attempt {
        let tries = |lim: &Limits, wide: bool| -> Attempt {
            let x = self.attempt(faces, m, FLAT_SPREAD_DEG, lim);
            if !wide {
                return x;
            }
            let y = self.attempt(faces, m, WIDE_SPREAD_DEG, lim);
            if y.breaks.count < x.breaks.count { y } else { x }
        };
        let best = tries(&STRICT, faces.len() <= JOIN_FACES);
        if best.breaks.count > 0 && faces.len() <= LOOSE_FACES {
            let loose = tries(&LOOSE, true);
            if f64::from(loose.breaks.count) <= LOOSE_GAIN * f64::from(best.breaks.count) {
                return loose;
            }
        }
        best
    }

    fn flat_into(&self, faces: &[usize], spread: f64, out: &mut Vec<Piece>, lim: &Limits) {
        let cos_spread = cos(radians(spread)) - 1e-5;
        for chart in flood(self.items, faces, self.nb, |i, j, root| self.facing(i, j) >= self.cos_crease && self.facing(j, root) >= cos_spread) {
            self.flat_chart(chart, spread, out, lim);
        }
    }

    fn single(&self, i: usize) -> Piece {
        let uvs = match self.unfold(&[i], &UnfoldChartO::default()) {
            Some(one) if one.q.mirrored == 0.0 => one.uvs,
            _ => [(i, layout_triangles(&self.items[i]))].into_iter().collect(),
        };
        self.piece(FlatPiece::new(vec![i], uvs, JsSet::new()))
    }

    /// `chart` in one piece, when it comes out well or can't be split finer.
    fn whole(&self, chart: &[usize], spread: f64, lim: &Limits) -> Option<Piece> {
        let r = self.unfold(chart, &UnfoldChartO::default()).filter(|r| r.q.mirrored == 0.0)?;
        (good(&r.q, lim) || chart.len() == 1 || spread <= MIN_SPREAD_DEG).then(|| self.piece(FlatPiece::new(chart.to_vec(), r.uvs, JsSet::new())))
    }

    /// One chart of flat_into's: as it is, or split finer.
    fn flat_chart(&self, chart: Vec<usize>, spread: f64, out: &mut Vec<Piece>, lim: &Limits) {
        if let Some(p) = self.whole(&chart, spread, lim) {
            out.push(p);
        } else if chart.len() > 1 && spread > MIN_SPREAD_DEG {
            self.flat_into(&chart, spread / 2.0, out, lim);
        } else {
            out.extend(chart.iter().map(|i| self.single(*i)));
        }
    }

    /// flat_into for faces that are their own mirror image, left to right: charts across the middle grow from faces across
    /// it, and a chart on one side is mirrored on the other.
    fn both_sides(&self, m: &Mates, faces: &[usize], spread: f64, out: &mut Vec<Piece>, lim: &Limits) {
        // Its own image.
        let own = |i: usize| m.face[i] == i as i32;
        let cos_spread = cos(radians(spread)) - 1e-5;
        let join = |i: usize, j: usize, root: usize| (own(root) || m.side[j] == m.side[root]) && self.facing(i, j) >= self.cos_crease && self.facing(j, root) >= cos_spread;
        let mut left: HashSet<usize> = faces.iter().copied().collect();
        for root in by_size(self.items, faces) {
            if !left.remove(&root) {
                continue;
            }
            let chart = grown(root, self.nb, &mut left, &join);
            if !own(root) {
                for i in &chart {
                    left.remove(&(m.face[*i] as usize));
                }
                let mut here: Vec<Piece> = Vec::new();
                self.flat_chart(chart, spread, &mut here, lim);
                let (one, other): (Vec<Piece>, Vec<Piece>) = here.into_iter().map(|p| self.pair(m, p).into()).collect::<Vec<(Piece, Piece)>>().into_iter().unzip();
                out.extend(one);
                out.extend(other);
                continue;
            }
            if let Some(mut p) = self.whole(&chart, spread, lim) {
                p.mate = Some(p.id);
                out.push(p);
            } else if chart.len() > 1 && spread > MIN_SPREAD_DEG {
                self.both_sides(m, &chart, spread / 2.0, out, lim);
            } else {
                for i in chart {
                    if m.side[i] < 0 {
                        continue;
                    }
                    let mut p = self.single(i);
                    if own(i) {
                        p.mate = Some(p.id);
                        out.push(p);
                    } else {
                        out.extend(self.pair(m, p));
                    }
                }
            }
        }
    }

    /// The edges between two of `pieces`, or cut inside one.
    fn breaks_of(&self, pieces: &[Piece]) -> Breaks {
        let of: HashMap<usize, usize> = pieces.iter().enumerate().flat_map(|(k, p)| p.p.faces.iter().map(move |i| (*i, k))).collect();
        let mut b = Breaks::default();
        for (k, p) in pieces.iter().enumerate() {
            for &i in &p.p.faces {
                for Neighbor { j, e } in &self.nb[i] {
                    if *j > i && of.get(j).is_some_and(|q| *q != k || p.p.cut.has(&e.key)) {
                        b.tally(self.facing(i, *j), distance(&e.a, &e.b));
                    }
                }
            }
        }
        b
    }

    /// Flat charts joined, across their longest gentle shared edges first, wherever the two unroll together exactly (or,
    /// when `relaxed`, nearly): the texture then runs on across the bend. When they won't join along everything they
    /// share (the last strip of a pipe would close it), they are joined along the longest run of it. With `m`, every
    /// piece has a mate, and they are joined on both sides or on neither.
    fn join_pieces(&self, pieces: &[Piece], relaxed: bool, lim: &Limits, m: Option<&Mates>) -> Vec<Piece> {
        let mut j = Joining { l: self, relaxed, lim, live: BTreeMap::new(), mate: HashMap::new(), shared: Vec::new(), todo: BTreeSet::new(), made_of: HashMap::new() };
        let id_of: HashMap<usize, usize> = pieces.iter().enumerate().map(|(k, p)| (p.id, k)).collect();
        let mut of: HashMap<usize, usize> = HashMap::new();
        for (k, p) in pieces.iter().enumerate() {
            j.live.insert(k, p.clone());
            of.extend(p.p.faces.iter().map(|i| (*i, k)));
            if let Some(q) = p.mate.filter(|_| m.is_some()).and_then(|q| id_of.get(&q)) {
                j.mate.insert(k, *q);
            }
        }
        // Gentle shared length per pair of charts.
        for (k, p) in pieces.iter().enumerate() {
            let mut r: HashMap<usize, f64> = HashMap::new();
            for &i in &p.p.faces {
                for Neighbor { j: x, e } in &self.nb[i] {
                    if let Some(q) = of.get(x).filter(|q| **q != k && self.facing(i, *x) >= self.cos_crease) {
                        *r.entry(*q).or_insert(0.0) += distance(&e.a, &e.b);
                    }
                }
            }
            j.todo.extend(r.iter().filter(|(b, _)| k < **b).map(|(b, l)| (-(tie(*l) as i64), k, *b)));
            j.shared.push(r);
        }
        j.run(m)
    }

    /// A chart mapped around `axis` through `center`: u round the axis, v along it (a sphere: v along its meridians). A
    /// closed ring takes a whole number of repeats round, at least one, with the seam on its least visible edge: the most
    /// downward-facing, then the sharpest crease. An open arc keeps true scale, with its gap as the seam.
    fn layout_around(&self, chart: &[usize], axis: &Vec3, center: &Vec3, kind: Around) -> Lay {
        let (items, tile_ft) = (self.items, self.tile_ft);
        let a = unit(axis);
        let r0 = unit_across(&a);
        let r1 = cross(&a, &r0);
        let polar = |p: &Vec3| -> (Option<f64>, f64) {
            let d = sub(p, center);
            let (x, y) = (dot(&d, &r0), dot(&d, &r1));
            let r = hypot2(x, y);
            ((r > 1e-6).then(|| atan2(y, x)), r)
        };
        // Each face's angle (its corners' directions averaged) and the corners' angles relative to it.
        let mut face_th: Vec<f64> = Vec::with_capacity(chart.len());
        let (mut r_sum, mut w_sum) = (0.0, 0.0);
        let mut spans: Vec<[f64; 2]> = Vec::with_capacity(chart.len());
        for &i in chart {
            let (mut sx, mut sy) = (0.0, 0.0);
            for p in items[i].tris().flatten() {
                let (Some(th), r) = polar(p) else { continue };
                sx += cos(th);
                sy += sin(th);
                r_sum += r * items[i].g.area;
                w_sum += items[i].g.area;
            }
            let thc = if sx == 0.0 && sy == 0.0 { 0.0 } else { atan2(sy, sx) };
            face_th.push(thc);
            let (mut lo, mut hi) = (0.0, 0.0);
            for p in items[i].tris().flatten() {
                let Some(th) = polar(p).0 else { continue };
                let d = wrap_pi(th - thc);
                lo = js_min(lo, d);
                hi = js_max(hi, d);
            }
            spans.push([wrap_tau(thc + lo), hi - lo]);
        }
        // Gaps round the circle that no face covers: an open arc.
        spans.sort_by(|x, y| x[0].partial_cmp(&y[0]).unwrap_or(Ordering::Equal));
        // Where the widest starts, and its size.
        let mut gap: Option<[f64; 2]> = None;
        let mut reach = spans[0][0] + spans[0][1];
        for [s, w] in &spans[1..] {
            if *s > reach + 1e-6 && gap.is_none_or(|g| s - reach > g[1]) {
                gap = Some([reach, s - reach]);
            }
            reach = js_max(reach, s + w);
        }
        let last = spans[0][0] + TAU - reach;
        if last > 1e-6 && gap.is_none_or(|g| last > g[1]) {
            gap = Some([reach, last]);
        }
        let mean_r = if w_sum > 0.0 { r_sum / w_sum } else { 1.0 };
        let (seam, per_radian);
        if let Some([from, size]) = gap {
            seam = from + size / 2.0;
            per_radian = mean_r / tile_ft;
        } else {
            // A closed ring: the seam on the least visible edge running along the axis.
            let in_chart: HashSet<usize> = chart.iter().copied().collect();
            let mut best: Option<[f64; 3]> = None;
            for &i in chart {
                for Neighbor { j, e } in &self.nb[i] {
                    if !in_chart.contains(j) || *j < i {
                        continue;
                    }
                    let (pa, pb) = (polar(&e.a).0, polar(&e.b).0);
                    let Some(at) = pa.or(pb) else { continue };
                    if pa.zip(pb).is_some_and(|(x, y)| wrap_pi(x - y).abs() > 1e-4) {
                        continue;
                    }
                    let th = wrap_tau(at + 1e-6);
                    let (n, k) = (&items[i].g.normal, &items[*j].g.normal);
                    let nrm = unit(&[n[0] + k[0], n[1] + k[1], n[2] + k[2]]);
                    let z = tie_at(nrm[2], 1e3);
                    let crease = tie_at(1.0 - dot(n, k), 1e5);
                    if best.is_none_or(|[bz, bc, bt]| z < bz || (z == bz && (crease > bc || (crease == bc && th < bt - 1e-6)))) {
                        best = Some([z, crease, th]);
                    }
                }
            }
            seam = best.map_or(0.0, |b| b[2] - 1e-6);
            per_radian = js_max(1.0, js_round((TAU * mean_r) / tile_ft)) / TAU;
        }
        // u runs right-handed round the axis, which reads unmirrored from outside a ring whose faces point away from the
        // axis; on one whose faces point toward it (the inside of a tube), u runs the other way.
        let mut outward = 0.0;
        for &i in chart {
            let FaceGeom { normal, centroid, area } = &items[i].g;
            let d = sub(centroid, center);
            outward += area * dot(normal, &sub(&d, &scale(&a, dot(&d, &a))));
        }
        let sense = if outward < 0.0 { -1.0 } else { 1.0 };
        let mut out: Lay = JsMap::new();
        for (&i, th) in chart.iter().zip(&face_th) {
            let thc = wrap_tau(th - seam);
            let uv = |p: &Vec3| -> Vec2 {
                let tv = polar(p).0.map_or(thc, |th| thc + wrap_pi(th - seam - thc));
                let v = if kind == Around::Sphere {
                    let d = sub(p, center);
                    let l = length(&d);
                    (mean_r * asin(js_max(-1.0, js_min(1.0, dot(&d, &a) / if l == 0.0 || l.is_nan() { 1.0 } else { l })))) / tile_ft
                } else {
                    dot(p, &a) / tile_ft
                };
                [sense * tv * per_radian, v]
            };
            out.set(i, items[i].tris().map(|t| t.map(uv)).collect());
        }
        out
    }

    /// Faces meeting at a point on the axis (a cone's tip, a sphere's pole), where mapped round each would give that
    /// point its own u: laid out as a disc when that is nearly flat (a pole), else unrolled about the point like a paper
    /// cone, with one seam, on the least visible edge to the point.
    fn fan(&mut self, faces: &[usize]) {
        let (items, nb) = (self.items, self.nb);
        for part in flood(items, faces, nb, |_, _, _| true) {
            if let Some(disc) = self.unfold(&part, &UnfoldChartO::default()).filter(|d| good(&d.q, &STRICT)) {
                self.take(&part, |i| disc.uvs.get(&i).map(Vec::as_slice), 1.0 / self.tile_ft);
                continue;
            }
            let in_part: HashSet<usize> = part.iter().copied().collect();
            let mut seam: Option<(&str, f64, f64)> = None;
            let mut ordered = part.clone();
            ordered.sort_unstable();
            for i in ordered {
                for Neighbor { j, e } in &nb[i] {
                    if *j < i || !in_part.contains(j) {
                        continue;
                    }
                    let z = tie(items[i].g.normal[2] + items[*j].g.normal[2]);
                    let crease = tie_at(1.0 - self.facing(i, *j), 1e5);
                    if seam.is_none_or(|s| z < s.1 || (z == s.1 && crease > s.2)) {
                        seam = Some((&e.key, z, crease));
                    }
                }
            }
            let unrolled = seam.and_then(|(key, ..)| {
                let cut: JsSet<String> = [key.to_owned()].into_iter().collect();
                let r = self.unfold(&part, &UnfoldChartO { cut: Some(&cut), ..Default::default() })?;
                good(&r.q, &STRICT).then_some((key, r))
            });
            match unrolled {
                Some((key, r)) => {
                    self.seams.add(key.to_owned());
                    self.take(&part, |i| r.uvs.get(&i).map(Vec::as_slice), 1.0 / self.tile_ft);
                }
                None => self.flat(&part),
            }
        }
    }

    /// Mapped round its axis, less the faces with a corner on the axis.
    fn around(&mut self, chart: &[usize], axis: &Vec3, center: &Vec3, kind: Around, limit: f64) {
        let (items, nb) = (self.items, self.nb);
        let a = unit(axis);
        let on_axis = |p: &Vec3| {
            let d = sub(p, center);
            length(&sub(&d, &scale(&a, dot(&d, &a)))) < 1e-4
        };
        let (tips, ring): (Vec<usize>, Vec<usize>) = chart.iter().partition(|i| items[**i].tris().flatten().any(on_axis));
        if !ring.is_empty() {
            let trial = self.layout_around(&ring, axis, center, kind);
            let of = |i: usize| trial.get(&i).map_or(&[][..], Vec::as_slice);
            let q = quality(items, &ring, of);
            if q.mirrored == 0.0 && q.max <= limit {
                self.take(&ring, |i| Some(of(i)), 1.0);
            } else {
                // Not round after all, or not all facing one way: by the section's length instead, else flat.
                let seam = if a[2].abs() < 0.9 { [0.0, 0.0, -1.0] } else { [0.0, -1.0, 0.0] };
                for part in flood(items, &ring, nb, |_, _, _| true) {
                    let o = SkinOptions { tile_ft: self.tile_ft, repeats: None, seam, along: SkinOptionsAlong::Surface, joins: &[], main: None };
                    if let WrapSkinResult::Skin(w) = wrap_skin(items, &part, &a, &o) {
                        if !(w.q.mirrored > 0.0) && w.q.max <= AROUND_MAX_STRETCH {
                            self.take(&part, |i| w.uvs.get(&i).map(Vec::as_slice), 1.0);
                            continue;
                        }
                    }
                    let p = quality(items, &part, of);
                    if p.mirrored == 0.0 && p.mean <= AROUND_MAX_STRETCH && p.max <= TAPER_MAX_STRETCH {
                        self.take(&part, |i| Some(of(i)), 1.0);
                    } else {
                        // Too small for a whole repeat, say: unrolled, with a seam.
                        self.flat(&part);
                    }
                }
            }
        }
        if !tips.is_empty() {
            self.fan(&tips);
        }
    }
}

/// join_pieces at work.
struct Joining<'a> {
    l: &'a Laying<'a>,
    relaxed: bool,
    lim: &'a Limits,
    live: BTreeMap<usize, Piece>,
    /// Each chart's mirror image.
    mate: HashMap<usize, usize>,
    /// For each chart, the gentle length it shares with others.
    shared: Vec<HashMap<usize, f64>>,
    /// The pairs to try, the longest first: less the length they share, and the two.
    todo: BTreeSet<(i64, usize, usize)>,
    /// The charts each joined one was made from.
    made_of: HashMap<usize, Vec<Piece>>,
}

impl Joining<'_> {
    fn run(mut self, m: Option<&Mates>) -> Vec<Piece> {
        while let Some((_, a, b)) = self.todo.pop_first() {
            let (Some(pa), Some(pb)) = (self.live.get(&a), self.live.get(&b)) else { continue };
            let Some(joined) = self.join(&pa.p, &pb.p) else { continue };
            let (a2, b2) = (self.mate.get(&a).copied(), self.mate.get(&b).copied());
            let (Some(m), Some(a2), Some(b2)) = (m, a2, b2) else {
                self.put(joined, &[a, b]);
                continue;
            };
            if a2 == b || (a2 == a && b2 == b) {
                let k = self.put(joined, &[a, b]);
                self.mate.insert(k, k);
            } else if a2 == a || b2 == b {
                // One across the middle and one at its side: with the one at its other side too, or not at all.
                let c = if a2 == a { b2 } else { a2 };
                let Some(both) = self.live.get(&c).and_then(|p| self.join(&joined, &p.p)) else { continue };
                let k = self.put(both, &[a, b, c]);
                self.mate.insert(k, k);
            } else {
                let other = mirrored(self.l.items, m, &joined);
                let k = self.put(joined, &[a, b]);
                let k2 = self.put(other, &[a2, b2]);
                self.mate.insert(k, k2);
                self.mate.insert(k2, k);
            }
        }
        let mut out: Vec<Piece> = Vec::new();
        for (k, p) in &self.live {
            let k2 = self.mate.get(k);
            if k2.is_some_and(|q| q < k) {
                continue;
            }
            let p = &p.p;
            let uvs = if let Some(parts) = self.made_of.get(k) {
                let r = self.l.unfold(&p.faces, &UnfoldChartO { cut: Some(&p.cut), exact_only: true, within: None });
                let Some(r) = r.filter(|r| r.q.mirrored == 0.0 && r.q.max <= EXACT_STRETCH) else {
                    out.extend(parts.iter().cloned());
                    out.extend(k2.filter(|q| *q != k).and_then(|q| self.made_of.get(q)).into_iter().flatten().cloned());
                    continue;
                };
                FlatPiece::new(p.faces.clone(), r.uvs, p.cut.clone())
            } else {
                p.clone()
            };
            let mut whole = self.l.piece(uvs);
            match (k2, m) {
                (Some(q), _) if q == k => {
                    whole.mate = Some(whole.id);
                    out.push(whole);
                }
                (Some(_), Some(m)) => out.extend(self.l.pair(m, whole)),
                _ => out.push(whole),
            }
        }
        out
    }

    /// A and B as one chart; None when they won't go.
    fn join(&self, a: &FlatPiece, b: &FlatPiece) -> Option<Rc<FlatPiece>> {
        let items = self.l.items;
        if self.relaxed && a.faces.len() + b.faces.len() > JOIN_FACES {
            return None;
        }
        // Framed by the larger.
        let (big, small) = if area_of(items, &a.faces) >= area_of(items, &b.faces) * (1.0 - 1e-6) { (a, b) } else { (b, a) };
        let faces = [big.faces.as_slice(), &small.faces].concat();
        let attempt = |cut: JsSet<String>, to: &RigidMove| -> Option<Rc<FlatPiece>> {
            // Exactly: B as it lies, moved to meet A; the whole is unfolded once, when it is complete.
            if !self.relaxed {
                let mut uvs = a.uvs.clone();
                uvs.extend(b.uvs.iter().map(|(i, ts)| (*i, ts.iter().map(|t| [to.of(&t[0]), to.of(&t[1]), to.of(&t[2])]).collect())));
                return Some(Rc::new(FlatPiece { faces: faces.clone(), uvs, cut }));
            }
            let r = self.l.unfold(&faces, &UnfoldChartO { cut: Some(&cut), exact_only: false, within: Some(0.1) })?;
            (r.q.mirrored == 0.0 && r.q.max <= self.lim.max && r.q.mean <= self.lim.join).then(|| FlatPiece::new(faces.clone(), r.uvs, cut))
        };
        let had: JsSet<String> = a.cut.iter().chain(b.cut.iter()).cloned().collect();
        let all = self.between(a, b);
        if let Some(p) = self.fits(a, b, &all).and_then(|to| attempt(had.clone(), &to)) {
            return Some(p);
        }
        if !all.iter().all(|x| x.gentle) {
            return None;
        }
        let run = longest_run(&all);
        let count = all.len();
        let (part, rest): (Vec<Border>, Vec<Border>) = all.into_iter().partition(|x| run.contains(x.e.key.as_str()));
        if part.len() == count {
            return None;
        }
        let mut more = had;
        for x in rest {
            more.add(x.e.key.clone());
        }
        self.fits(a, b, &part).and_then(|to| attempt(more, &to))
    }

    /// Charts `was` are one now.
    fn put(&mut self, joined: Rc<FlatPiece>, was: &[usize]) -> usize {
        let k = self.shared.len();
        if !self.relaxed {
            let parts = was.iter().flat_map(|x| self.made_of.get(x).cloned().unwrap_or_else(|| self.live.get(x).cloned().into_iter().collect())).collect();
            self.made_of.insert(k, parts);
        }
        for x in was {
            self.live.remove(x);
            if let Some(p) = self.mate.remove(x) {
                self.mate.remove(&p);
            }
        }
        self.live.insert(k, self.l.piece(joined));
        let mut r: HashMap<usize, f64> = HashMap::new();
        for x in was {
            for (q, l) in &self.shared[*x] {
                if self.live.contains_key(q) && *q != k {
                    *r.entry(*q).or_insert(0.0) += l;
                }
            }
        }
        for (q, l) in &r {
            self.shared[*q].insert(k, *l);
            self.todo.insert((-(tie(*l) as i64), *q, k));
        }
        self.shared.push(r);
        k
    }

    /// The edges between two charts, each once, with the face on each side.
    fn between(&self, a: &FlatPiece, b: &FlatPiece) -> Vec<Border<'_>> {
        let mut seen: HashSet<&str> = HashSet::new();
        let mut out = Vec::new();
        for &i in &a.faces {
            for Neighbor { j, e } in &self.l.nb[i] {
                if b.uvs.contains_key(j) && seen.insert(&e.key) {
                    out.push(Border { e, i, j: *j, gentle: self.l.facing(i, *j) >= self.l.cos_crease });
                }
            }
        }
        out
    }

    /// How B moves, rigidly, to meet A along `edges`; None when it can't: exactly (within a hundredth of their size) or,
    /// when relaxed, near enough to be worth unfolding the two together.
    fn fits(&self, a: &FlatPiece, b: &FlatPiece, edges: &[Border]) -> Option<RigidMove> {
        let at = |p: &FlatPiece, i: usize, key: &str| -> Vec2 {
            let found = self.l.items[i].keys.iter().enumerate().find_map(|(t, ks)| ks.iter().position(|k| k == key).map(|c| (t, c)));
            found.map_or([0.0; 2], |(t, c)| p.uvs[&i][t][c])
        };
        let pts: Vec<[Vec2; 2]> = edges.iter().flat_map(|x| x.e.key.split('|').map(|k| [at(a, x.i, k), at(b, x.j, k)])).collect();
        let n = pts.len() as f64;
        let (mut ax, mut ay, mut bx, mut by) = (0.0, 0.0, 0.0, 0.0);
        for [p, q] in &pts {
            ax += p[0] / n;
            ay += p[1] / n;
            bx += q[0] / n;
            by += q[1] / n;
        }
        let (mut c, mut s, mut size) = (0.0, 0.0, 0.0);
        for [p, q] in &pts {
            c += (q[0] - bx) * (p[0] - ax) + (q[1] - by) * (p[1] - ay);
            s += (q[0] - bx) * (p[1] - ay) - (q[1] - by) * (p[0] - ax);
            size = js_max(size, hypot2(p[0] - ax, p[1] - ay));
        }
        let h = hypot2(c, s);
        if !(h > 0.0) {
            return None;
        }
        let tol = (if self.relaxed { 0.08 } else { 0.01 }) * size;
        let to = RigidMove { ax, ay, bx, by, c, s, h };
        let near = pts.iter().all(|[p, q]| {
            let m = to.of(q);
            hypot2(m[0] - p[0], m[1] - p[1]) <= tol
        });
        near.then_some(to)
    }
}
