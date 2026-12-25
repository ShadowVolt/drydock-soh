// SPDX-License-Identifier: MIT
//! What the flat and wrapped UV layouts share: faces put in one order whatever order they came in, corners welded
//! across shared edges, how well a layout keeps its triangles' shapes, and a solver for the linear systems both relax
//! with.

// A comparison is written as the original has it: a NaN goes where it went.
#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::needless_range_loop)]

use crate::given::MeshFace;
use crate::js::jsnum::{js_max, js_min, js_sign};
use crate::js::jsstr::{cmp_typed_f64, cmp_utf16};
use crate::js::map::{JsMap, JsSet};
use crate::mesh::{Hint, MeshBuilder};
use crate::planned::Makers;
use crate::texture::charts::{edges_by_keys, face_geom, pos_key, ChartFace, FaceGeom};
use crate::vec3::{cross, distance, dot, length, mirror_x, sub, Vec2, Vec3};
use std::cmp::Ordering;
use std::collections::HashMap;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

// ------------------------------------------------------------------ one order

/// Faces in an order that depends only on their geometry, and how to take a layout of them back to the faces given.
pub struct Canonical {
    pub items: Vec<ChartFace>,
    /// For item k: its index among the faces given.
    pub from: Vec<usize>,
    /// The items are the part's mirror image, left to right.
    pub flipped: bool,
    /// For item k, each of its triangles: its number in the face given, and which of its corners each one is.
    turned: Vec<Vec<(usize, [usize; 3])>>,
    /// Where a corner's key isn't the one its place among the faces given has: that one.
    unkey: HashMap<String, String>,
}

impl Canonical {
    /// A layout of item k, its triangles and corners back in the order given.
    pub fn restore(&self, k: usize, uvs: &[[Vec2; 3]]) -> Vec<[Vec2; 3]> {
        let r = &self.turned[k];
        let mut out = vec![[[0.0; 2]; 3]; r.len()];
        for (t, (ti, corners)) in r.iter().enumerate() {
            for q in 0..3 {
                let [u, v] = uvs[t][q];
                out[*ti][corners[q]] = [if self.flipped { -u } else { u }, v];
            }
        }
        out
    }

    /// An edge's key among the faces given.
    pub fn edge_key(&self, key: &str) -> String {
        if self.unkey.is_empty() {
            return key.to_owned();
        }
        let mut ends: Vec<&str> = key.split('|').map(|x| self.unkey.get(x).map_or(x, String::as_str)).collect();
        ends.sort_by(|a, b| cmp_utf16(a, b));
        ends.join("|")
    }
}

/// A face to put in order.
#[derive(Clone)]
pub struct CanonicalAsGiven {
    pub face: MeshFace,
}

/// Positions this close, in feet, are one place when faces are put in order.
const SAME_FT: f64 = 1e-5;

/// Numbers as ranks (`ranks`).
pub struct Ranks {
    first: Vec<f64>,
}

impl Ranks {
    /// The rank of `x`: how many ranks start at or below it, less one (0 below them all, and for NaN).
    pub fn of(&self, x: f64) -> f64 {
        let (mut lo, mut hi) = (0, self.first.len());
        while hi - lo > 1 {
            let m = (lo + hi) >> 1;
            if self.first[m] <= x {
                lo = m;
            } else {
                hi = m;
            }
        }
        lo as f64
    }
}

/// Each of `xs` as its rank, those within `tol` of the next smaller sharing one: no boundary a rounding error can fall
/// either side of.
pub fn ranks(mut xs: Vec<f64>, tol: impl Fn(f64) -> f64) -> Ranks {
    xs.sort_by(|a, b| cmp_typed_f64(*a, *b));
    let first = (0..xs.len()).filter(|&k| k == 0 || xs[k] - xs[k - 1] > tol(xs[k])).map(|k| xs[k]).collect();
    Ranks { first }
}

/// Whole-number lists in order, each as the rank of its place among them.
fn rank_lists(lists: &[Vec<f64>]) -> Vec<u32> {
    let mut order: Vec<usize> = (0..lists.len()).collect();
    order.sort_by(|&x, &y| compare(&lists[x], &lists[y]));
    let mut out = vec![0; lists.len()];
    let mut r = 0;
    for (q, &k) in order.iter().enumerate() {
        if q > 0 && compare(&lists[order[q - 1]], &lists[k]).is_ne() {
            r += 1;
        }
        out[k] = r;
    }
    out
}

/// Corners this near, in feet along each of x, y and z, are one: three times what moves each of two by SAME_FT, and
/// under posKey's grid.
const WELD_FT: f64 = 3e-5;

/// One coordinate of every corner, with those that others are within WELD_FT of at one value.
struct Snap {
    first: Vec<f64>,
}

impl Snap {
    fn new(mut xs: Vec<f64>) -> Snap {
        xs.sort_by(|a, b| cmp_typed_f64(*a, *b));
        let mut first: Vec<f64> = Vec::new();
        for x in xs {
            // Never further than WELD_FT from the run's first, so a run of many close together isn't drawn to one end.
            if first.last().is_none_or(|f| x - f > WELD_FT) {
                first.push(x);
            }
        }
        Snap { first }
    }

    fn to(&self, x: f64) -> f64 {
        let n = if x.is_nan() { self.first.len() } else { self.first.partition_point(|f| *f <= x) };
        self.first[n - 1]
    }
}

/// How an item's triangle lies in the one order.
struct Turned {
    ti: usize,
    corners: [usize; 3],
    key: [f64; 3],
}

struct OrderedRow {
    from: usize,
    tris: Vec<Turned>,
}

/// Sorts faces, each face's triangles and the corner each triangle starts at (the way round is kept), so a layout comes
/// out the same, to the last bit, however the faces were ordered and their corners turned. Faces go by size, outline and
/// distance from the middle, which no move, turn or mirroring of the part changes, and only then by position; by ranks,
/// with everything within a rounding error of each other level. A part and its mirror image (left to right) are put in
/// one order: one of the two, whichever comes first, is what is laid out, and the other takes its layout mirrored.
pub fn canonical(as_given: &[CanonicalAsGiven]) -> Canonical {
    // Every coordinate that others are within WELD_FT of at one value: posKey's grid alone would put some of two corners
    // a rounding error apart in different cells, and the edges between them would not be shared. `moved`: the faces that
    // have one; the others are the ones given.
    let mut coords: [Vec<f64>; 3] = Default::default();
    let mut pos: Vec<Vec<[Vec3; 3]>> = Vec::with_capacity(as_given.len());
    for it in as_given {
        let view = it.face.mesh.shape.pos.view();
        let tris: Vec<[Vec3; 3]> = view.tris_of(it.face.mesh.tris(it.face.face)).map(|[a, b, c]| [*a, *b, *c]).collect();
        for p in tris.iter().flatten() {
            for k in 0..3 {
                coords[k].push(p[k]);
            }
        }
        pos.push(tris);
    }
    let snap = coords.map(Snap::new);
    let mut coords: [Vec<f64>; 3] = Default::default();
    let mut moved = vec![false; as_given.len()];
    for (i, tris) in pos.iter_mut().enumerate() {
        moved[i] = !tris.iter().flatten().all(|p| (0..3).all(|k| snap[k].to(p[k]) == p[k]));
        for p in tris.iter_mut().flatten() {
            if moved[i] {
                *p = [snap[0].to(p[0]), snap[1].to(p[1]), snap[2].to(p[2])];
            }
            for k in 0..3 {
                coords[k].push(p[k]);
            }
        }
    }
    let normals = |i: usize, t: usize| -> [Vec3; 3] {
        let f = &as_given[i].face;
        f.mesh.nrm.view().tri(f.mesh.tris(f.face).start + t as u32).map(|n| *n)
    };
    let gs: Vec<FaceGeom> = as_given
        .iter()
        .enumerate()
        .map(|(i, it)| if moved[i] { crate::texture::charts::geom_of((0..pos[i].len()).map(|t| (pos[i][t], normals(i, t)))) } else { face_geom((&it.face.mesh, it.face.face)) })
        .collect();
    let rank_at = coords.map(|c| ranks(c, |_| SAME_FT));
    let [nx, ny, nz] = [0, 1, 2].map(|k: usize| rank_at[k].of(f64::INFINITY) + 1.0);
    // Each corner's place as one number, in order of x, then y, then z; and its mirror image's.
    let place: Vec<Vec<[[f64; 3]; 2]>> = pos
        .iter()
        .map(|tris| {
            tris.iter()
                .map(|t| {
                    let mut at = [[0.0; 3]; 2];
                    for (c, p) in t.iter().enumerate() {
                        let (x, yz) = (rank_at[0].of(p[0]), rank_at[1].of(p[1]) * nz + rank_at[2].of(p[2]));
                        at[0][c] = x * ny * nz + yz;
                        at[1][c] = (nx - 1.0 - x) * ny * nz + yz;
                    }
                    at
                })
                .collect()
        })
        .collect();

    // What no move, turn or mirroring changes.
    let area_rank = ranks(gs.iter().map(|g| g.area).collect(), |x| 1e-6 * x + 1e-9);
    let keys: Vec<Vec<Vec<String>>> = pos.iter().map(|tris| tris.iter().map(|t| t.iter().map(pos_key).collect()).collect()).collect();
    let lengths: Vec<Vec<f64>> = pos.iter().zip(&keys).map(|(tris, ks)| edges_by_keys(tris.len(), |t, c| tris[t][c], ks).iter().map(|e| distance(&e.a, &e.b)).collect()).collect();
    let length_rank = ranks(lengths.iter().flatten().copied().collect(), |x| 1e-6 * x + SAME_FT);
    let mut w = 0.0;
    let mut c = [0.0; 3];
    for g in &gs {
        w += g.area;
        for k in 0..3 {
            c[k] += g.area * g.centroid[k];
        }
    }
    let middle: Vec3 = if w > 0.0 { [c[0] / w, c[1] / w, c[2] / w] } else { [0.0; 3] };
    let far: Vec<f64> = gs.iter().map(|g| distance(&g.centroid, &middle)).collect();
    let far_rank = ranks(far.clone(), |_| 1e-4);
    let most = area_rank.of(f64::INFINITY);
    let lists: Vec<Vec<f64>> = gs
        .iter()
        .enumerate()
        .map(|(i, g)| {
            let mut ls: Vec<f64> = lengths[i].iter().map(|l| length_rank.of(*l)).collect();
            ls.sort_by(f64::total_cmp);
            let mut l = vec![most - area_rank.of(g.area), lengths[i].len() as f64];
            l.extend(ls);
            l.push(far_rank.of(far[i]));
            l
        })
        .collect();
    let cls = rank_lists(&lists);
    // The faces' order by position, and how each one's triangles and corners go; `flip`: of the mirror image.
    let ordered = |flip: bool| -> Vec<OrderedRow> {
        let mut rows: Vec<OrderedRow> = place
            .iter()
            .enumerate()
            .map(|(from, tris)| {
                let mut tris: Vec<Turned> = tris
                    .iter()
                    .enumerate()
                    .map(|(ti, at)| {
                        let p = &at[usize::from(flip)];
                        // The way round it is, starting at the first corner in order.
                        let of = |r: usize| {
                            let corners = if flip { [r, (r + 2) % 3, (r + 1) % 3] } else { [r, (r + 1) % 3, (r + 2) % 3] };
                            Turned { ti, corners, key: corners.map(|c| p[c]) }
                        };
                        let mut best = of(0);
                        for r in 1..3 {
                            let x = of(r);
                            if compare(&x.key, &best.key).is_lt() {
                                best = x;
                            }
                        }
                        best
                    })
                    .collect();
                tris.sort_by(|a, b| compare(&a.key, &b.key));
                OrderedRow { from, tris }
            })
            .collect();
        rows.sort_by(|a, b| {
            cls[a.from].cmp(&cls[b.from]).then_with(|| {
                let first = a.tris.iter().zip(&b.tris).map(|(x, y)| compare(&x.key, &y.key)).find(|d| d.is_ne());
                first.unwrap_or_else(|| a.tris.len().cmp(&b.tris.len()))
            })
        });
        rows
    };
    let (plain, turned) = (ordered(false), ordered(true));
    let flat_key = |rows: &[OrderedRow]| -> Vec<f64> { rows.iter().flat_map(|r| r.tris.iter().flat_map(|t| t.key)).collect() };
    let flip = compare(&flat_key(&turned), &flat_key(&plain)).is_lt();
    let rows = if flip { turned } else { plain };
    let mut unkey = HashMap::new();
    let mut b = MeshBuilder::new(pos.iter().map(Vec::len).sum(), rows.len());
    let mut item_keys: Vec<Vec<Vec<String>>> = Vec::with_capacity(rows.len());
    for r in &rows {
        let src = &as_given[r.from].face;
        for t in &r.tris {
            let nrm = normals(r.from, t.ti);
            for q in t.corners {
                let (p, n) = (pos[r.from][t.ti][q], nrm[q]);
                if flip {
                    b.corner(mirror_x(&p), mirror_x(&n), [0.0; 2], &[0]);
                } else {
                    b.corner(p, n, [0.0; 2], &[0]);
                }
            }
        }
        let hint = src.mesh.hint(src.face).map(|h| match h {
            Hint::Around { kind, axis, center } if flip => Hint::Around { kind, axis: mirror_x(&axis), center: mirror_x(&center) },
            h => h,
        });
        b.face(src.mesh.kind(src.face), &[0], &[], hint);
        let mut ks = Vec::with_capacity(r.tris.len());
        for t in &r.tris {
            let was = &keys[r.from][t.ti];
            let now: Vec<String> = t.corners.iter().map(|&q| if flip { pos_key(&mirror_x(&pos[r.from][t.ti][q])) } else { was[q].clone() }).collect();
            if flip {
                for k in 0..3 {
                    unkey.insert(now[k].clone(), was[t.corners[k]].clone());
                }
            }
            ks.push(now);
        }
        if moved[r.from] {
            let first = src.mesh.tris(src.face).start;
            let given = src.mesh.shape.pos.view();
            for (t, now) in r.tris.iter().zip(&ks) {
                let tri = given.tri(first + t.ti as u32);
                for k in 0..3 {
                    unkey.insert(now[k].clone(), pos_key(tri[t.corners[k]]));
                }
            }
        }
        item_keys.push(ks);
    }
    let mesh = b.finish(None);
    let items = rows
        .iter()
        .zip(item_keys)
        .enumerate()
        .map(|(k, (r, keys))| {
            let face = MeshFace { mesh: mesh.clone(), face: k as u32 };
            let g = face_geom((&mesh, k as u32));
            let v = mesh.shape.pos.view();
            let first = mesh.tris(k as u32).start;
            let edges = edges_by_keys(keys.len(), |t, c| *v.tri(first + t as u32)[c], &keys);
            ChartFace { face, g, edges, keys, size: most - area_rank.of(gs[r.from].area) }
        })
        .collect();
    Canonical {
        items,
        flipped: flip,
        from: rows.iter().map(|r| r.from).collect(),
        turned: rows.iter().map(|r| r.tris.iter().map(|t| (t.ti, t.corners)).collect()).collect(),
        unkey,
    }
}

/// Two lists of numbers, in order of their first difference.
fn compare(a: &[f64], b: &[f64]) -> Ordering {
    for (x, y) in a.iter().zip(b) {
        if x < y {
            return Ordering::Less;
        }
        if x > y {
            return Ordering::Greater;
        }
    }
    a.len().cmp(&b.len())
}

// ------------------------------------------------------------------ welded corners

/// A chart's triangles on welded corners.
#[derive(Clone)]
pub struct Weld {
    /// For each member (in order), each triangle's three corner ids.
    pub ids: Vec<Vec<[usize; 3]>>,
    /// Each id's position.
    pub pos: Vec<Vec3>,
}

/// Welds `members`' corners: one id per position within a face, and across edges two members share (less `cut`, edge
/// keys): faces that only touch at a corner keep their own.
pub fn weld(items: &[ChartFace], members: &[usize], cut: Option<&JsSet<String>>) -> Weld {
    fn find(up: &mut [usize], mut i: usize) -> usize {
        let mut r = i;
        while up[r] != r {
            r = up[r];
        }
        while up[i] != r {
            i = std::mem::replace(&mut up[i], r);
        }
        r
    }
    let mut up: Vec<usize> = Vec::new();
    let mut at: Vec<Vec3> = Vec::new();
    let corner: Vec<HashMap<&str, usize>> = members
        .iter()
        .map(|&i| {
            let mut m = HashMap::new();
            for (ks, t) in items[i].keys.iter().zip(items[i].tris()) {
                for (k, p) in ks.iter().zip(t) {
                    m.entry(k.as_str()).or_insert_with(|| {
                        up.push(at.len());
                        at.push(*p);
                        at.len() - 1
                    });
                }
            }
            m
        })
        .collect();
    let mut by_edge: HashMap<&str, usize> = HashMap::new();
    for (k, &i) in members.iter().enumerate() {
        for e in &items[i].edges {
            if cut.is_some_and(|c| c.has(&e.key)) {
                continue;
            }
            let Some(&o) = by_edge.get(e.key.as_str()) else {
                by_edge.insert(&e.key, k);
                continue;
            };
            for p in e.key.split('|') {
                let (a, b) = (find(&mut up, corner[o][p]), find(&mut up, corner[k][p]));
                // The earlier corner stands for both, so the numbering follows the members' order.
                match a.cmp(&b) {
                    Ordering::Less => up[b] = a,
                    Ordering::Greater => up[a] = b,
                    Ordering::Equal => {}
                }
            }
        }
    }
    let mut id = vec![usize::MAX; at.len()];
    let mut pos: Vec<Vec3> = Vec::new();
    let ids = members
        .iter()
        .enumerate()
        .map(|(k, &i)| {
            items[i]
                .keys
                .iter()
                .map(|t| {
                    [0, 1, 2].map(|c: usize| {
                        let r = find(&mut up, corner[k][t[c].as_str()]);
                        if id[r] == usize::MAX {
                            id[r] = pos.len();
                            pos.push(at[r]);
                        }
                        id[r]
                    })
                })
                .collect()
        })
        .collect();
    Weld { ids, pos }
}

// ------------------------------------------------------------------ triangles in their planes

/// A triangle in its own plane, seen from the face's outside: corner 0 at the origin, 1 at (x1, 0), 2 at (x2, y2).
#[derive(Clone, Copy)]
pub struct Local {
    pub x1: f64,
    pub x2: f64,
    pub y2: f64,
    pub area: f64,
    /// Its outward unit normal.
    pub n: Vec3,
}

impl Local {
    /// Its three corners in the plane.
    pub fn corners(&self) -> [Vec2; 3] {
        [[0.0, 0.0], [self.x1, 0.0], [self.x2, self.y2]]
    }
}

#[derive(Clone)]
pub struct LocalTriT {
    pub pos: Vec3,
}

/// `t` in its plane; None when it has no area (it is thinner than a millionth of its length).
pub fn local_tri(t: &[LocalTriT], outward: &Vec3) -> Option<Local> {
    local_at([&t[0].pos, &t[1].pos, &t[2].pos], outward)
}

/// `local_tri` of three positions.
pub fn local_at(t: [&Vec3; 3], outward: &Vec3) -> Option<Local> {
    let (e1, e2) = (sub(t[1], t[0]), sub(t[2], t[0]));
    let n = cross(&e1, &e2);
    let a2 = length(&n);
    let x1 = length(&e1);
    let long = js_max(js_max(x1, length(&e2)), distance(t[2], t[1]));
    if !(a2 > 1e-6 * long * long) || !(x1 > 0.0) {
        return None;
    }
    let s = if dot(&n, outward) < 0.0 { -1.0 } else { 1.0 };
    Some(Local { x1, x2: dot(&e2, &e1) / x1, y2: (s * a2) / x1, area: a2 / 2.0, n: [(s * n[0]) / a2, (s * n[1]) / a2, (s * n[2]) / a2] })
}

/// The larger scale over the smaller of the map from `l` to `uv` (at least 1), negative when it mirrors; -Infinity for a
/// flattened one.
pub fn stretch_of(l: &Local, uv: &[Vec2]) -> f64 {
    let (du1, dv1, du2, dv2) = (uv[1][0] - uv[0][0], uv[1][1] - uv[0][1], uv[2][0] - uv[0][0], uv[2][1] - uv[0][1]);
    let (a, c) = (du1 / l.x1, dv1 / l.x1);
    let (b, d) = ((du2 - a * l.x2) / l.y2, (dv2 - c * l.x2) / l.y2);
    let (p, det) = (a * a + b * b + c * c + d * d, a * d - b * c);
    if !(det.abs() > 0.0) {
        return f64::NEG_INFINITY;
    }
    (js_sign(det) * (p + js_max(0.0, p * p - 4.0 * det * det).sqrt())) / (2.0 * det.abs())
}

/// How a layout keeps shapes: area-weighted mean stretch (larger scale over smaller, less 1), the worst, and how many
/// triangles are mirrored.
#[derive(Clone, Copy)]
pub struct Quality {
    pub mean: f64,
    pub max: f64,
    pub mirrored: f64,
}

/// How well `uvs` (of an item) keeps the shapes of `members`.
pub fn quality<'a>(items: &[ChartFace], members: &[usize], uvs: impl Fn(usize) -> &'a [[Vec2; 3]]) -> Quality {
    let (mut sum, mut area, mut max, mut mirrored) = (0.0, 0.0, 0.0, 0.0);
    for &i in members {
        let it = &items[i];
        let uv = uvs(i);
        for (k, t) in it.tris().enumerate() {
            let Some(l) = local_at(t, &it.g.normal) else { continue };
            let st = stretch_of(&l, &uv[k]);
            if !(st > 0.0) {
                mirrored += 1.0;
            }
            let s = js_min(1e6, st.abs() - 1.0);
            sum += s * l.area;
            area += l.area;
            max = js_max(max, s);
        }
    }
    Quality { mean: if area > 0.0 { sum / area } else { 0.0 }, max, mirrored }
}

/// Half the cotangent of the angle at each corner of `l`.
pub fn half_cots(l: &Local) -> [f64; 3] {
    let p = l.corners();
    [0, 1, 2].map(|c: usize| {
        let (o, q, r) = (p[c], p[(c + 1) % 3], p[(c + 2) % 3]);
        ((q[0] - o[0]) * (r[0] - o[0]) + (q[1] - o[1]) * (r[1] - o[1])) / (4.0 * l.area)
    })
}

// ------------------------------------------------------------------ solver

/// The most multiply-adds factoring a system may take; past it there is no solver, and the caller splits its chart.
const MAX_FACTOR_WORK: f64 = 2e9;

/// Weights by unknown, in the order they first came. Few enough each to be searched along.
type Sparse = Vec<(usize, f64)>;

/// `(m.get(k) ?? 0) + w`, put back.
fn add_to(m: &mut Sparse, k: usize, w: f64) {
    match m.iter_mut().find(|e| e.0 == k) {
        Some(e) => e.1 += w,
        None => m.push((k, 0.0 + w)),
    }
}

/// Solves the weighted graph Laplacian of `edges` (nodes i and j, weight) plus `pins` (node, weight) for any right-hand
/// side, by Cholesky factorization in reverse Cuthill-McKee order. None when the system is too big or not positive
/// definite.
pub fn laplacian(n: usize, edges: impl IntoIterator<Item = (usize, usize, f64)>, pins: &[(usize, f64)]) -> Option<Factored> {
    let mut adj: Vec<Sparse> = vec![Vec::new(); n];
    let mut diag = vec![0.0; n];
    for (i, j, w) in edges {
        if i == j {
            continue;
        }
        add_to(&mut adj[i], j, -w);
        add_to(&mut adj[j], i, -w);
        diag[i] += w;
        diag[j] += w;
    }
    for &(i, w) in pins {
        diag[i] += w;
    }
    factor(n, &adj, diag)
}

/// Unknown `c` is the sum of `of` (unknown, weight), and `d`.
#[derive(Clone)]
pub struct Constraint {
    pub c: usize,
    pub of: Vec<(usize, f64)>,
    pub d: f64,
    /// How far off each of its weights may be (measured from corners only so near to where they should be); 0 for not at all.
    pub off: f64,
}

/// A row whose largest weight is no more than this many times what it may be off by says nothing.
const SURE: f64 = 2.0;

/// `cs` solved for as many unknowns as they fix, each in terms of those left free. One that follows from the rest
/// comes out with no weights but the error in theirs: taken at its word it would be a false constraint (a corner on an
/// edge, found at 0.3 of it from one side and at 0.30000001 from the other, would force the edge's two ends to one
/// value). So the error is carried along with the weights, and a row that isn't clear of its own is left out.
pub fn constrain(cs: &[Constraint]) -> JsMap<usize, Constraint> {
    struct Sum {
        row: Sparse,
        d: f64,
        off: f64,
    }
    fn add(s: &mut Sum, done: &JsMap<usize, Constraint>, k: usize, w: f64) {
        match done.get(&k) {
            Some(x) => {
                for &(q, v) in &x.of {
                    add(s, done, q, w * v);
                }
                s.d += w * x.d;
                s.off += w.abs() * x.off;
            }
            None => add_to(&mut s.row, k, w),
        }
    }
    let mut done: JsMap<usize, Constraint> = JsMap::new();
    // The solved unknowns that use an unknown.
    let mut used_by: HashMap<usize, JsSet<usize>> = HashMap::new();
    for x in cs {
        // Row: the sum of w * unknown, less d, is 0.
        let mut s = Sum { row: Vec::new(), d: 0.0, off: x.off };
        add(&mut s, &done, x.c, 1.0);
        for &(k, w) in &x.of {
            add(&mut s, &done, k, -w);
        }
        let Sum { row, mut d, off } = s;
        d -= x.d;
        let mut p: Option<usize> = None;
        let mut best = js_max(1e-9, SURE * off);
        for &(k, w) in &row {
            if w.abs() > best * (1.0 + 1e-6) || (w.abs() > best * (1.0 - 1e-6) && p.is_none_or(|p| k > p)) {
                p = Some(k);
                best = js_max(best, w.abs());
            }
        }
        let Some(p) = p else { continue };
        let wp = row.iter().find(|e| e.0 == p).map_or(0.0, |e| e.1);
        let of: Sparse = row.iter().filter(|(k, w)| *k != p && w.abs() > 1e-9).map(|&(k, w)| (k, -w / wp)).collect();
        let solved = Constraint { c: p, of: of.clone(), d: -d / wp, off: off / wp.abs() };
        let (solved_d, solved_off) = (solved.d, solved.off);
        done.set(p, solved);
        for (k, _) in &of {
            used_by.entry(*k).or_default().add(p);
        }
        // Those found in terms of it, now in terms of what it is.
        for u in used_by.remove(&p).iter().flat_map(JsSet::iter).copied() {
            let Some(was) = done.get(&u) else { continue };
            let mut m: Sparse = Vec::new();
            let (mut e, mut o) = (was.d, was.off);
            for &(k, w) in &was.of {
                if k != p {
                    add_to(&mut m, k, w);
                } else {
                    for &(q, v) in &of {
                        add_to(&mut m, q, w * v);
                    }
                    e += w * solved_d;
                    o += w.abs() * solved_off;
                }
            }
            for (k, _) in &m {
                used_by.entry(*k).or_default().add(u);
            }
            m.retain(|(_, w)| w.abs() > 1e-9);
            done.set(u, Constraint { c: u, of: m, d: e, off: o });
        }
    }
    done
}

/// Asks that unknown i less unknown j (none, when there is no j) be `want`, as strongly as `w`.
#[derive(Clone, Copy)]
pub struct Term {
    pub i: usize,
    pub j: Option<usize>,
    pub w: f64,
    pub want: f64,
}

/// The unknowns that come nearest to `terms`, holding exactly to `held` (from constrain); None where laplacian's is.
pub fn least_squares(n: usize, terms: impl IntoIterator<Item = Term>, held: &JsMap<usize, Constraint>) -> Option<Vec<f64>> {
    let rows = terms.into_iter().map(|t| (std::iter::once((t.i, 1.0)).chain(t.j.map(|j| (j, -1.0))), t.want, t.w));
    normal_equations(n, rows, held, false)
}

/// One row: the sum over `of` of weight times unknown should be `want`, as strongly as `w`. Terms are rows with two entries.
#[derive(Clone)]
pub struct Row {
    pub of: Vec<(usize, f64)>,
    pub want: f64,
    pub w: f64,
}

/// The unknowns that come nearest to `rows` (least squares, each row's square weighted by its `w`), holding exactly to
/// `held` (from constrain): the normal equations, factored as least_squares does (Cholesky in reverse Cuthill-McKee
/// order). None where laplacian's is: too big, or not positive definite (an unknown the rows leave free).
pub fn least_squares_rows(n: usize, rows: &[Row], held: &JsMap<usize, Constraint>) -> Option<Vec<f64>> {
    normal_equations(n, rows.iter().map(|r| (r.of.iter().copied(), r.want, r.w)), held, true)
}

/// Both of the above; `skip_zeros`: a weight of 0 makes no entry in the system.
fn normal_equations<R: Iterator<Item = (usize, f64)>>(n: usize, rows: impl Iterator<Item = (R, f64, f64)>, held: &JsMap<usize, Constraint>, skip_zeros: bool) -> Option<Vec<f64>> {
    let mut adj: Vec<Sparse> = vec![Vec::new(); n];
    let (mut diag, mut rhs) = (vec![0.0; n], vec![0.0; n]);
    let mut row: Sparse = Vec::new();
    for (of, mut want, strength) in rows {
        row.clear();
        for (k, w) in of {
            match held.get(&k) {
                None => add_to(&mut row, k, w),
                Some(s) => {
                    for &(q, v) in &s.of {
                        add_to(&mut row, q, w * v);
                    }
                    want -= w * s.d;
                }
            }
        }
        for &(k, w) in &row {
            if skip_zeros && w == 0.0 {
                continue;
            }
            diag[k] += strength * w * w;
            rhs[k] += strength * w * want;
            for &(q, v) in &row {
                if q != k && !(skip_zeros && v == 0.0) {
                    add_to(&mut adj[k], q, strength * w * v);
                }
            }
        }
    }
    // A held unknown is in no row once substituted, so the factoring takes it as free with any value; it is put back after.
    let mut x = factor(n, &adj, diag)?.solve(&rhs);
    for (c, s) in held.iter() {
        x[*c] = s.of.iter().fold(s.d, |v, (k, w)| v + w * x[*k]);
    }
    Some(x)
}

/// A symmetric system factored: solves it for any right-hand side.
pub struct Factored {
    order: Vec<usize>,
    /// The first column of each row that isn't 0.
    first: Vec<usize>,
    /// Each row from there to the diagonal, end to end; `start` where each starts.
    rows: Vec<f64>,
    start: Vec<usize>,
}

/// The symmetric system of `adj` (off the diagonal) and `diag`, factored.
fn factor(n: usize, adj: &[Sparse], mut diag: Vec<f64>) -> Option<Factored> {
    // A corner of no triangle with area: any value does.
    for i in 0..n {
        if adj[i].is_empty() && diag[i] == 0.0 {
            diag[i] = 1.0;
        }
    }
    let mut order: Vec<usize> = Vec::with_capacity(n);
    let mut seen = vec![false; n];
    let by_degree = |a: &usize, b: &usize| adj[*a].len().cmp(&adj[*b].len()).then(a.cmp(b));
    let mut starts: Vec<usize> = (0..n).collect();
    starts.sort_by(by_degree);
    let mut next: Vec<usize> = Vec::new();
    for s in starts {
        if seen[s] {
            continue;
        }
        seen[s] = true;
        order.push(s);
        let mut k = order.len() - 1;
        while k < order.len() {
            next.clear();
            next.extend(adj[order[k]].iter().map(|e| e.0).filter(|q| !seen[*q]));
            next.sort_by(by_degree);
            for &j in &next {
                seen[j] = true;
                order.push(j);
            }
            k += 1;
        }
    }
    order.reverse();
    let mut at = vec![0; n];
    for (k, &o) in order.iter().enumerate() {
        at[o] = k;
    }
    let mut first = vec![0; n];
    let mut start = vec![0; n + 1];
    let mut work = 0.0;
    for k in 0..n {
        first[k] = adj[order[k]].iter().map(|e| at[e.0]).fold(k, usize::min);
        let wide = k - first[k] + 1;
        start[k + 1] = start[k] + wide;
        work += (wide as f64) * (wide as f64);
    }
    if work > MAX_FACTOR_WORK {
        return None;
    }
    let mut rows = vec![0.0; start[n]];
    for i in 0..n {
        let fi = first[i];
        let (before, rest) = rows.split_at_mut(start[i]);
        let row = &mut rest[..i - fi + 1];
        for &(j, w) in &adj[order[i]] {
            if at[j] < i {
                row[at[j] - fi] = w;
            }
        }
        for j in fi..i {
            let fj = first[j];
            let rj = &before[start[j]..start[j + 1]];
            let from = fi.max(fj);
            let mut s = row[j - fi];
            if from < j {
                for (a, b) in row[from - fi..j - fi].iter().zip(&rj[from - fj..j - fj]) {
                    s -= a * b;
                }
            }
            row[j - fi] = s / rj[j - fj];
        }
        let mut d = diag[order[i]];
        for a in &row[..i - fi] {
            d -= a * a;
        }
        if !(d > 0.0) {
            return None;
        }
        row[i - fi] = d.sqrt();
    }
    Some(Factored { order, first, rows, start })
}

impl Factored {
    pub fn solve(&self, b: &[f64]) -> Vec<f64> {
        let n = self.order.len();
        let mut y = vec![0.0; n];
        for i in 0..n {
            let row = &self.rows[self.start[i]..self.start[i + 1]];
            let (last, row) = (row[row.len() - 1], &row[..row.len() - 1]);
            let mut s = b[self.order[i]];
            for (a, v) in row.iter().zip(&y[self.first[i]..i]) {
                s -= a * v;
            }
            y[i] = s / last;
        }
        let mut x = vec![0.0; n];
        for i in (0..n).rev() {
            let row = &self.rows[self.start[i]..self.start[i + 1]];
            let (last, row) = (row[row.len() - 1], &row[..row.len() - 1]);
            let v = y[i] / last;
            x[self.order[i]] = v;
            for (a, o) in row.iter().zip(&mut y[self.first[i]..i]) {
                *o -= a * v;
            }
        }
        x
    }
}
