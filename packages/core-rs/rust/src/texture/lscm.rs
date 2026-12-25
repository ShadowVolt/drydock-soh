// SPDX-License-Identifier: MIT
//! A UV island laid out flat: a least squares conformal map (Levy et al. 2002), the as-rigid-as-possible relax (Liu et
//! al. 2008) that evens it out, and whether a layout is one the relax would leave alone.

// A comparison is written as the original has it: a NaN goes where it went.
#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::needless_range_loop)]

use crate::js::jsmath::pow;
use crate::js::jsnum::js_max;
use crate::js::map::{JsMap, JsSet};
use crate::mesh::Mesh;
use crate::planned::Makers;
use crate::texture::charts::pos_key;
use crate::texture::mesh2d::{constrain, half_cots, laplacian, least_squares_rows, Constraint, Factored, Local, Row};
use crate::vec3::{cross, distance_hypot, dot, length_hypot, sub, Vec2, Vec3};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// An island's triangles on welded corners: 3 numbers a corner in `pos` (feet), 3 corner ids a triangle in `tris`.
#[derive(Clone)]
pub struct FlatMesh {
    pub pos: Vec<f64>,
    pub tris: Vec<u32>,
}

impl FlatMesh {
    fn corner(&self, i: usize) -> Vec3 {
        [self.pos[3 * i], self.pos[3 * i + 1], self.pos[3 * i + 2]]
    }

    fn corners(&self) -> usize {
        self.pos.len() / 3
    }

    fn tri_count(&self) -> usize {
        self.tris.len() / 3
    }

    fn tri(&self, t: usize) -> [usize; 3] {
        [self.tris[3 * t] as usize, self.tris[3 * t + 1] as usize, self.tris[3 * t + 2] as usize]
    }

    fn dist(&self, a: usize, b: usize) -> f64 {
        distance_hypot(&self.corner(a), &self.corner(b))
    }
}

/// Relaxation steps at most; it stops sooner once no corner moves by RELAX_SETTLED of the island's size (unfold_chart's rule).
pub const RELAX_MAX_STEPS: usize = 30;
pub const RELAX_SETTLED: f64 = 1e-4;
/// The same for a relax asked to settle (relax_steps).
const SETTLE_STEPS: usize = 400;
const SETTLED: f64 = 1e-5;
/// The least half-cotangent weight: very blunt triangles would otherwise push their corners apart.
pub const RELAX_MIN_WEIGHT: f64 = 1e-3;
/// The least share of its area in feet a piece may have in UV, its two pins as far apart as in feet, and be scaled by it: a
/// piece laid thinner has collapsed onto a line, which no scale mends.
const LEAST_AREA: f64 = 1e-6;
/// Boundary corners past this many are searched for the farthest pair in two sweeps, not every pair.
const PAIR_SEARCH_MAX: usize = 2048;

/// Triangle `t` of `m` in its own plane, seen from the side its winding faces: corner 0 at the origin, 1 at (x1, 0), 2
/// at (x2, y2), y2 above 0. None for one with no area (thinner than a millionth of its longest side).
pub fn local_of(m: &FlatMesh, t: usize) -> Option<Local> {
    let [a, b, c] = m.tri(t).map(|i| m.corner(i));
    let (e1, e2) = (sub(&b, &a), sub(&c, &a));
    let n = cross(&e1, &e2);
    let a2 = length_hypot(&n);
    let x1 = length_hypot(&e1);
    let long = js_max(js_max(x1, length_hypot(&e2)), distance_hypot(&b, &c));
    if !(a2 > 1e-6 * long * long) || !(x1 > 0.0) {
        return None;
    }
    Some(Local { x1, x2: dot(&e2, &e1) / x1, y2: a2 / x1, area: a2 / 2.0, n: [n[0] / a2, n[1] / a2, n[2] / a2] })
}

/// The root of `i`; the least corner of a piece is its root.
pub(crate) fn find(up: &mut [usize], mut i: usize) -> usize {
    while up[i] != i {
        up[i] = up[up[i]];
        i = up[i];
    }
    i
}

fn unite(up: &mut [usize], a: usize, b: usize) {
    let (a, b) = (find(up, a), find(up, b));
    if a != b {
        up[a.max(b)] = a.min(b);
    }
}

/// The corners in one piece with each other through triangles, as lists in id order.
fn components(m: &FlatMesh) -> Vec<Vec<usize>> {
    let n = m.corners();
    let mut up: Vec<usize> = (0..n).collect();
    for t in 0..m.tri_count() {
        let [a, b, c] = m.tri(t);
        unite(&mut up, a, b);
        unite(&mut up, a, c);
    }
    let mut at = vec![usize::MAX; n];
    let mut out: Vec<Vec<usize>> = Vec::new();
    for i in 0..n {
        let r = find(&mut up, i);
        if at[r] == usize::MAX {
            at[r] = out.len();
            out.push(Vec::new());
        }
        out[at[r]].push(i);
    }
    out
}

/// The corners on the open edge of the piece `ids` (an edge of one triangle only), ascending; all of them when there is none.
fn boundary(m: &FlatMesh, ids: &[usize]) -> Vec<usize> {
    let among: HashSet<usize> = ids.iter().copied().collect();
    let mut count: HashMap<(usize, usize), u32> = HashMap::new();
    for t in 0..m.tri_count() {
        let v = m.tri(t);
        if !among.contains(&v[0]) {
            continue;
        }
        for k in 0..3 {
            let (a, b) = (v[k], v[(k + 1) % 3]);
            *count.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    let mut out: Vec<usize> = count.iter().filter(|(_, c)| **c == 1).flat_map(|(k, _)| [k.0, k.1]).collect();
    if out.is_empty() {
        out = ids.to_vec();
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// The two of `ids` farthest apart in 3D (every pair, or two sweeps past PAIR_SEARCH_MAX); with `from`, the one farthest from it.
pub(crate) fn farthest(m: &FlatMesh, ids: &[usize], from: Option<usize>) -> [usize; 2] {
    let far = |s: usize| {
        let (mut b, mut bd) = (ids[0], m.dist(ids[0], s));
        for &i in ids {
            let d = m.dist(i, s);
            if d > bd {
                (b, bd) = (i, d);
            }
        }
        b
    };
    if let Some(from) = from {
        return [from, far(from)];
    }
    if ids.len() > PAIR_SEARCH_MAX {
        let a = far(ids[0]);
        return [a, far(a)];
    }
    let mut best = [ids[0], ids[0]];
    let mut bd = -1.0;
    for (x, &a) in ids.iter().enumerate() {
        for &b in &ids[x + 1..] {
            let d = m.dist(a, b);
            if d > bd {
                bd = d;
                best = [a, b];
            }
        }
    }
    best
}

fn turned_over(over: Option<&[u8]>, t: usize) -> bool {
    over.is_some_and(|o| o.get(t).is_some_and(|x| *x != 0))
}

/// Least squares conformal map (Levy et al. 2002); u, v per corner in feet, interleaved (u of corner i at 2i). Each
/// triangle with area gives two rows, the real and imaginary parts of the Cauchy-Riemann condition in its own plane
/// (du/dx = dv/dy, du/dy = -dv/dx, seen from the side its winding faces), weighted by its area; the pins hold exactly
/// (constrain). A piece with fewer than two pins gets the two farthest-apart corners of its open edge (or the one
/// farthest from its one pin), a straight line's length apart, and is then scaled about its first pin so its area in UV
/// is its area in feet, a triangle turned over counting as any other: summed with their signs, a closed or folded piece's
/// cancel, and what is left is rounding (LEAST_AREA). None when the system is too big or singular. A triangle with `over` 1 is laid turned over (an
/// island folded along a line keeps both halves' hands): its own plane is seen from the other side.
pub fn lscm(m: &FlatMesh, pins: &JsMap<u32, Vec2>, over: Option<&[u8]>) -> Option<Vec<f64>> {
    let n = m.corners();
    let mut rows: Vec<Row> = Vec::new();
    for t in 0..m.tri_count() {
        let Some(l) = local_of(m, t) else { continue };
        let p = l.corners();
        let a2 = 2.0 * l.area;
        let (mut gx, mut gy) = ([0.0; 3], [0.0; 3]);
        for j in 0..3 {
            let (q, r) = (p[(j + 2) % 3], p[(j + 1) % 3]);
            gx[j] = -(q[1] - r[1]) / a2;
            gy[j] = (if turned_over(over, t) { r[0] - q[0] } else { q[0] - r[0] }) / a2;
        }
        let v = m.tri(t);
        rows.push(Row { of: (0..3).flat_map(|j| [(2 * v[j], gx[j]), (2 * v[j] + 1, -gy[j])]).collect(), want: 0.0, w: l.area });
        rows.push(Row { of: (0..3).flat_map(|j| [(2 * v[j], gy[j]), (2 * v[j] + 1, gx[j])]).collect(), want: 0.0, w: l.area });
    }
    let mut all: Vec<Option<Vec2>> = vec![None; n];
    for (i, uv) in pins.iter() {
        all[*i as usize] = Some(*uv);
    }
    // The pieces given pins here, each with the pin it is scaled about.
    let mut scaled: Vec<(Vec<usize>, usize)> = Vec::new();
    for ids in components(m) {
        let own: Vec<usize> = ids.iter().copied().filter(|i| all[*i].is_some()).take(2).collect();
        if own.len() >= 2 {
            continue;
        }
        let [a, b] = farthest(m, &boundary(m, &ids), own.first().copied());
        let pa = all[a].unwrap_or([0.0, 0.0]);
        all[a] = Some(pa);
        if b != a {
            all[b] = Some([pa[0] + m.dist(a, b), pa[1]]);
        }
        scaled.push((ids, a));
    }
    let held = || all.iter().enumerate().filter_map(|(i, uv)| uv.map(|uv| (i, uv)));
    let cs: Vec<Constraint> = held().flat_map(|(i, uv)| [0, 1].map(|k: usize| Constraint { c: 2 * i + k, of: vec![], d: uv[k], off: 0.0 })).collect();
    let mut x = least_squares_rows(2 * n, &rows, &constrain(&cs))?;
    if !x.iter().all(|v| v.is_finite()) {
        return None;
    }
    // Every pin as given, bit for bit (constrain's solving can turn a 0 into -0).
    for (i, uv) in held() {
        x[2 * i] = uv[0];
        x[2 * i + 1] = uv[1];
    }
    for (ids, about) in &scaled {
        let (mut ft, mut uv_area) = (0.0, 0.0);
        let inside: HashSet<usize> = ids.iter().copied().collect();
        for t in 0..m.tri_count() {
            let [i, j, k] = m.tri(t);
            if !inside.contains(&i) {
                continue;
            }
            let Some(l) = local_of(m, t) else { continue };
            ft += l.area;
            let a = ((x[2 * j] - x[2 * i]) * (x[2 * k + 1] - x[2 * i + 1]) - (x[2 * k] - x[2 * i]) * (x[2 * j + 1] - x[2 * i + 1])) / 2.0;
            uv_area += a.abs();
        }
        let s = if uv_area > LEAST_AREA * ft { (ft / uv_area).sqrt() } else { 1.0 };
        if s == 1.0 {
            continue;
        }
        let (ou, ov) = (x[2 * about], x[2 * about + 1]);
        for &i in ids {
            if pins.has(&(i as u32)) {
                continue;
            }
            x[2 * i] = ou + (x[2 * i] - ou) * s;
            x[2 * i + 1] = ov + (x[2 * i + 1] - ov) * s;
        }
    }
    Some(x)
}

// ------------------------------------------------------------------ the relax

/// A triangle as the relax sees it: its corner ids and its edges' weights (weight k for the edge opposite corner k).
#[derive(Clone, Copy)]
pub struct RelaxTri {
    pub v: [usize; 3],
    pub w: [f64; 3],
}

impl RelaxTri {
    /// Its edges as laplacian takes them.
    fn edges(&self) -> [(usize, usize, f64); 3] {
        [0, 1, 2].map(|c: usize| (self.v[(c + 1) % 3], self.v[(c + 2) % 3], self.w[c]))
    }
}

/// The as-rigid-as-possible steps (Liu et al. 2008, local/global): each step turns each triangle's own shape (`locals`)
/// to fit the layout best (local), then solves the cotangent Laplacian for the corners nearest those turned shapes
/// (global). `seed` adds the anchors' terms to the right-hand sides first, from the layout as it stands; `solve` answers
/// one side (0 u, 1 v). Stops after RELAX_MAX_STEPS, or once no corner moves by RELAX_SETTLED of `size`. `uv` is updated
/// in place. unfold_chart and arap_relax share it. With `settle` it goes on to SETTLE_STEPS and SETTLED, for a layout
/// that was at rest and should come to rest again. `after` may change each step's corners.
#[allow(clippy::too_many_arguments)]
pub fn relax_steps(
    tris: &[RelaxTri],
    locals: &[[Vec2; 3]],
    uv: &mut [Vec2],
    size: f64,
    seed: impl Fn(&mut [f64], &mut [f64], &[Vec2]),
    solve: impl Fn(&[f64], usize) -> Vec<f64>,
    settle: bool,
    after: impl Fn(&mut [f64], &mut [f64]),
) {
    let n = uv.len();
    let (mut bx, mut by) = (vec![0.0; n], vec![0.0; n]);
    for _ in 0..if settle { SETTLE_STEPS } else { RELAX_MAX_STEPS } {
        bx.fill(0.0);
        by.fill(0.0);
        seed(&mut bx, &mut by, uv);
        for (RelaxTri { v, w }, l) in tris.iter().zip(locals) {
            let (mut cs, mut sn) = (0.0, 0.0);
            for c in 0..3 {
                let (a, b) = ((c + 1) % 3, (c + 2) % 3);
                let (p, q) = (uv[v[a]], uv[v[b]]);
                let (lx, ly, ux, uy) = (l[a][0] - l[b][0], l[a][1] - l[b][1], p[0] - q[0], p[1] - q[1]);
                cs += w[c] * (lx * ux + ly * uy);
                sn += w[c] * (lx * uy - ly * ux);
            }
            let h = (cs * cs + sn * sn).sqrt();
            if !(h > 0.0) {
                continue;
            }
            cs /= h;
            sn /= h;
            for c in 0..3 {
                let (a, b) = ((c + 1) % 3, (c + 2) % 3);
                let (lx, ly) = (l[a][0] - l[b][0], l[a][1] - l[b][1]);
                let (rx, ry) = (w[c] * (cs * lx - sn * ly), w[c] * (sn * lx + cs * ly));
                bx[v[a]] += rx;
                by[v[a]] += ry;
                bx[v[b]] -= rx;
                by[v[b]] -= ry;
            }
        }
        let (mut x, mut y) = (solve(&bx, 0), solve(&by, 1));
        after(&mut x, &mut y);
        let mut moved = 0.0;
        for c in 0..n {
            moved = js_max(js_max(moved, (x[c] - uv[c][0]).abs()), (y[c] - uv[c][1]).abs());
            uv[c] = [x[c], y[c]];
        }
        if !(moved > (if settle { SETTLED } else { RELAX_SETTLED }) * size) {
            break;
        }
    }
}

/// The triangles the relax works on (those with area), each with its own shape, the ones `over` names turned over; `of`
/// is each one's number in the mesh.
struct RelaxTris {
    tris: Vec<RelaxTri>,
    locals: Vec<[Vec2; 3]>,
    of: Vec<usize>,
}

fn relax_tris(m: &FlatMesh, over: Option<&[u8]>) -> RelaxTris {
    let mut r = RelaxTris { tris: Vec::new(), locals: Vec::new(), of: Vec::new() };
    for t in 0..m.tri_count() {
        let v = m.tri(t);
        if v[0] == v[1] || v[1] == v[2] || v[0] == v[2] {
            continue;
        }
        let Some(l) = local_of(m, t) else { continue };
        r.tris.push(RelaxTri { v, w: half_cots(&l).map(|x| js_max(RELAX_MIN_WEIGHT, x)) });
        r.locals.push([[0.0, 0.0], [l.x1, 0.0], [l.x2, if turned_over(over, t) { -l.y2 } else { l.y2 }]]);
        r.of.push(t);
    }
    r
}

/// As-rigid-as-possible relax from `start` (interleaved u, v per corner, as lscm gives it), with unfold_chart's steps and
/// stop rule (relax_steps). Pinned corners are no unknowns of the system: they come out bit for bit as pinned. With no
/// pin, the first triangle's first corner is anchored softly where it starts, as unfold_chart anchors a chart. A corner
/// of no triangle keeps its start. `over` as lscm takes it, `settle` (false when left out) as relax_steps. With `about`
/// (a pin), the free corners as a whole aren't turned about it from where they start, for pins that leave the turn open.
pub fn arap_relax(m: &FlatMesh, start: &[f64], pins: &JsMap<u32, Vec2>, over: Option<&[u8]>, settle: Option<bool>, about: Option<f64>) -> Vec<f64> {
    let pinned: Vec<f64> = pins.keys().map(|i| f64::from(*i)).collect();
    relaxer(m, &pinned, over)(start, pins, settle, about)
}

/// One relax of a mesh from a layout, its pins at the places given (arap_relax's arguments).
pub type Relax<'a> = Box<dyn Fn(&[f64], &JsMap<u32, Vec2>, Option<bool>, Option<f64>) -> Vec<f64> + 'a>;

/// arap_relax for several relaxes of `m` with the same corners pinned, wherever to: the linear system is set up once.
pub fn relaxer(m: &FlatMesh, pinned: &[f64], over: Option<&[u8]>) -> Relax<'static> {
    const HELD: usize = usize::MAX;
    let n = m.corners();
    let RelaxTris { tris, locals, .. } = relax_tris(m, over);
    // The free corners as their own system: an edge to a pinned corner is a term on the free one's diagonal, its pin on the right.
    let mut free = vec![0; n];
    for i in pinned {
        free[*i as usize] = HELD;
    }
    let none_held = pinned.is_empty();
    let mut nf = 0;
    for f in free.iter_mut().filter(|f| **f != HELD) {
        *f = nf;
        nf += 1;
    }
    let mut to_pin: Vec<(usize, u32, f64)> = Vec::new();
    let mut system: Option<Factored> = None;
    if !tris.is_empty() && nf > 0 {
        let edges = tris.iter().flat_map(RelaxTri::edges);
        if none_held {
            system = laplacian(n, edges, &[(tris[0].v[0], 1.0)]);
        } else {
            let mut fe: Vec<(usize, usize, f64)> = Vec::new();
            let mut diag = vec![0.0; nf];
            for (i, j, w) in edges {
                match (free[i], free[j]) {
                    (HELD, HELD) => {}
                    (fi, HELD) => {
                        diag[fi] += w;
                        to_pin.push((fi, j as u32, w));
                    }
                    (HELD, fj) => {
                        diag[fj] += w;
                        to_pin.push((fj, i as u32, w));
                    }
                    (fi, fj) => fe.push((fi, fj, w)),
                }
            }
            let pins: Vec<(usize, f64)> = diag.into_iter().enumerate().collect();
            system = laplacian(nf, fe, &pins);
        }
    }
    Box::new(move |start, pins, settle, about| {
        let mut out = start.to_vec();
        for (i, p) in pins.iter() {
            out[2 * *i as usize] = p[0];
            out[2 * *i as usize + 1] = p[1];
        }
        let Some(s) = &system else { return out };
        let mut uv: Vec<Vec2> = (0..n).map(|i| [out[2 * i], out[2 * i + 1]]).collect();
        let anchor = tris[0].v[0];
        let mut size = 0.0;
        for c in tris.iter().flat_map(|t| t.v) {
            size = js_max(js_max(size, (uv[c][0] - uv[anchor][0]).abs()), (uv[c][1] - uv[anchor][1]).abs());
        }
        let pin = |i: u32| pins.get(&i).copied().unwrap_or([f64::NAN; 2]);
        let from = about.map(|a| (pin(a as u32), uv.clone())).filter(|_| !none_held);
        relax_steps(
            &tris,
            &locals,
            &mut uv,
            size,
            |bx, by, uv| {
                if none_held {
                    bx[anchor] += uv[anchor][0];
                    by[anchor] += uv[anchor][1];
                }
            },
            |b, axis| {
                if none_held {
                    return s.solve(b);
                }
                let mut r = vec![0.0; nf];
                for i in 0..n {
                    if free[i] != HELD {
                        r[free[i]] = b[i];
                    }
                }
                for &(f, j, w) in &to_pin {
                    r[f] += w * pin(j)[axis];
                }
                let xf = s.solve(&r);
                (0..n).map(|i| if free[i] != HELD { xf[free[i]] } else { pin(i as u32)[axis] }).collect()
            },
            settle.unwrap_or(false),
            |x, y| {
                let Some((at, from)) = &from else { return };
                let (mut cs, mut sn) = (0.0, 0.0);
                for i in (0..n).filter(|i| free[*i] != HELD) {
                    let (a, b, c, d) = (x[i] - at[0], y[i] - at[1], from[i][0] - at[0], from[i][1] - at[1]);
                    cs += a * c + b * d;
                    sn += a * d - b * c;
                }
                let h = (cs * cs + sn * sn).sqrt();
                if h > 0.0 {
                    for i in (0..n).filter(|i| free[*i] != HELD) {
                        let (a, b) = (x[i] - at[0], y[i] - at[1]);
                        x[i] = at[0] + (cs * a - sn * b) / h;
                        y[i] = at[1] + (sn * a + cs * b) / h;
                    }
                }
            },
        );
        for (i, p) in uv.iter().enumerate() {
            if !pins.has(&(i as u32)) {
                out[2 * i] = p[0];
                out[2 * i + 1] = p[1];
            }
        }
        out
    })
}

// ------------------------------------------------------------------ whether a layout is at rest

/// A symmetric 2 x 2 matrix [[a, b], [b, c]] taking feet to UV, as [a, b, c].
pub type Frame = Vec3;

/// Steps at most to find the frame a layout rests in, and the change of its misfit that ends them.
const REST_STEPS: usize = 60;
const REST_SETTLED: f64 = 1e-6;

#[derive(Clone, Copy)]
pub struct RestOfResult {
    pub frame: Vec3,
    pub off: f64,
}

/// The inverse of a symmetric matrix, None when it has none.
fn inverse(&[a, b, c]: &Frame) -> Option<Frame> {
    let det = a * c - b * b;
    (det.abs() > 1e-12 * (a * a + c * c + 2.0 * b * b)).then(|| [c / det, -b / det, a / det])
}

/// How near layout `uv` (interleaved, a UV per corner of `m`) is to one the relax stops at with corners `held` pinned:
/// the frame (feet to UV) it rests in best, and `off`, what is left of the relax's pulls on the free corners there, as
/// a share of those pulls before they cancel (0: the relax would move nothing). The relax leaves about 1e-4, whatever
/// the pins were dragged to, so this tells how a layout was made. With `over` as lscm takes it, each of the two hands
/// is measured against its own pulls and the worse one counts, so a small one isn't lost beside a large. `frame` is
/// where the search starts; with `even` (false when left out) only its size is sought, its proportion kept. None when
/// nothing can be read.
///
/// The relax's end is linear in the frame once each triangle's turn is fixed (relax_steps' global step: L uv = F R), so
/// this alternates the same two steps, solving for the frame where the relax solves for the corners.
pub fn rest_of(m: &FlatMesh, uv: &[f64], held: &JsSet<u32>, frame: &Vec3, over: Option<&[u8]>, even: Option<bool>) -> Option<RestOfResult> {
    let n = m.corners();
    let even = even.unwrap_or(false);
    let RelaxTris { tris, locals, of } = relax_tris(m, over);
    if tris.is_empty() || !uv.iter().chain(frame).all(|x| x.is_finite()) {
        return None;
    }
    let mut pull = vec![0.0; 2 * n];
    for (a, b, w) in tris.iter().flat_map(RelaxTri::edges) {
        for k in 0..2 {
            let x = w * (uv[2 * a + k] - uv[2 * b + k]);
            pull[2 * a + k] += x;
            pull[2 * b + k] -= x;
        }
    }
    // Which hands' triangles each corner is on: 1, 2 or both.
    let hand: Vec<usize> = of.iter().map(|&t| usize::from(turned_over(over, t))).collect();
    let mut hands = vec![0u8; n];
    for (t, h) in tris.iter().zip(&hand) {
        for v in t.v {
            hands[v] |= 1 << h;
        }
    }
    let free: Vec<usize> = (0..n).filter(|i| !held.has(&(*i as u32))).collect();
    // Sought the other way round, UV to feet, so a layout squeezed one way is measured where its triangles have their shape.
    let [mut ia, mut ib, mut ic] = inverse(frame)?;
    let mut off = f64::INFINITY;
    for _ in 0..REST_STEPS {
        // Each triangle's own shape turned to fit the layout best, and its pulls: `want` per corner, `all` per hand.
        let mut want = vec![0.0; 2 * n];
        let mut all = [0.0; 2];
        for ((t, l), h2) in tris.iter().zip(&locals).zip(&hand) {
            let p = t.v.map(|v| [ia * uv[2 * v] + ib * uv[2 * v + 1], ib * uv[2 * v] + ic * uv[2 * v + 1]]);
            let (mut cs, mut sn) = (0.0, 0.0);
            for k in 0..3 {
                let (q, r) = ((k + 1) % 3, (k + 2) % 3);
                let (lx, ly, ux, uy) = (l[q][0] - l[r][0], l[q][1] - l[r][1], p[q][0] - p[r][0], p[q][1] - p[r][1]);
                cs += t.w[k] * (lx * ux + ly * uy);
                sn += t.w[k] * (lx * uy - ly * ux);
            }
            let h = (cs * cs + sn * sn).sqrt();
            if !(h > 0.0) {
                continue;
            }
            cs /= h;
            sn /= h;
            for k in 0..3 {
                let (q, r) = ((k + 1) % 3, (k + 2) % 3);
                let (lx, ly) = (l[q][0] - l[r][0], l[q][1] - l[r][1]);
                let (x, y) = (t.w[k] * (cs * lx - sn * ly), t.w[k] * (sn * lx + cs * ly));
                want[2 * t.v[q]] += x;
                want[2 * t.v[q] + 1] += y;
                want[2 * t.v[r]] -= x;
                want[2 * t.v[r] + 1] -= y;
                all[*h2] += 2.0 * (x * x + y * y);
            }
        }
        // The frame that takes `pull` nearest `want` at the free corners.
        let (mut uu, mut uv2, mut vv, mut pu, mut qv, mut mix) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        for &i in &free {
            let (p, q, u, v) = (want[2 * i], want[2 * i + 1], pull[2 * i], pull[2 * i + 1]);
            uu += u * u;
            uv2 += u * v;
            vv += v * v;
            pu += p * u;
            qv += q * v;
            mix += p * v + q * u;
        }
        let s = uu + vv;
        let d = uu * s * vv - uv2 * uv2 * s;
        if !even && d.abs() > 1e-9 * pow(s, 3.0) {
            [ia, ib, ic] = [
                (pu * (s * vv - uv2 * uv2) - uv2 * (mix * vv - uv2 * qv)) / d,
                (uu * (mix * vv - uv2 * qv) - pu * uv2 * vv) / d,
                (uu * (s * qv - uv2 * mix) - uv2 * uv2 * qv + pu * uv2 * uv2) / d,
            ];
        } else {
            // Only the size can be read: as `even` asks, or with too few free corners to tell more.
            let (mut num, mut den) = (0.0, 0.0);
            for &i in &free {
                let (x, y) = (ia * pull[2 * i] + ib * pull[2 * i + 1], ib * pull[2 * i] + ic * pull[2 * i + 1]);
                num += x * want[2 * i] + y * want[2 * i + 1];
                den += x * x + y * y;
            }
            let k = if den > 0.0 { num / den } else { 1.0 };
            [ia, ib, ic] = [k * ia, k * ib, k * ic];
        }
        let mut left = [0.0; 2];
        for &i in &free {
            let x = want[2 * i] - ia * pull[2 * i] - ib * pull[2 * i + 1];
            let y = want[2 * i + 1] - ib * pull[2 * i] - ic * pull[2 * i + 1];
            for h in 0..2 {
                if hands[i] & (1 << h) != 0 {
                    left[h] += x * x + y * y;
                }
            }
        }
        let was = off;
        let share = |h: usize| if all[h] > 0.0 { left[h] / all[h] } else { 0.0 };
        off = js_max(share(0), share(1)).sqrt();
        if !((was - off).abs() > REST_SETTLED) {
            break;
        }
    }
    inverse(&[ia, ib, ic]).filter(|_| off.is_finite()).map(|frame| RestOfResult { frame, off })
}

// ------------------------------------------------------------------ an island as a flat mesh

#[derive(Clone)]
pub struct MeshOfIslandResult {
    pub mesh: FlatMesh,
    /// Each face's corners (in order, 3 a triangle) as mesh corner ids.
    pub corner: Vec<Vec<f64>>,
}

/// All of a mesh's faces as one FlatMesh (`mesh_of_faces`).
pub fn mesh_of_island(faces: &Arc<Mesh>, cut: Option<&JsSet<String>>) -> MeshOfIslandResult {
    let all: Vec<u32> = (0..faces.faces()).collect();
    mesh_of_faces(faces, &all, cut)
}

/// Some of a mesh's faces as one FlatMesh: corners at one place within a face are one corner, and two faces' corners at a
/// shared edge's ends are one unless the edge (posKey pair, sorted, joined with '|') is in `cut`. Faces only touching at
/// a corner keep their own.
pub fn mesh_of_faces(m: &Mesh, faces: &[u32], cut: Option<&JsSet<String>>) -> MeshOfIslandResult {
    let view = m.shape.pos.view();
    let mut names: HashMap<String, usize> = HashMap::new();
    let mut texts: Vec<String> = Vec::new();
    // Each face's corners by the number of their key.
    let keys: Vec<Vec<usize>> = faces
        .iter()
        .map(|&f| {
            view.iter_of(m.corners(f))
                .map(|p| {
                    let k = pos_key(p);
                    let next = texts.len();
                    *names.entry(k).or_insert_with_key(|k| {
                        texts.push(k.clone());
                        next
                    })
                })
                .collect()
        })
        .collect();
    let mut up: Vec<usize> = Vec::new();
    let mut at: Vec<Vec3> = Vec::new();
    let own: Vec<HashMap<usize, usize>> = faces
        .iter()
        .zip(&keys)
        .map(|(&f, ks)| {
            let mut o = HashMap::new();
            for (p, k) in view.iter_of(m.corners(f)).zip(ks) {
                o.entry(*k).or_insert_with(|| {
                    up.push(at.len());
                    at.push(*p);
                    at.len() - 1
                });
            }
            o
        })
        .collect();
    let mut by_edge: HashMap<(usize, usize), usize> = HashMap::new();
    let cut = cut.filter(|c| !c.is_empty());
    for (fi, ks) in keys.iter().enumerate() {
        for t in ks.as_chunks::<3>().0 {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                if a == b {
                    continue;
                }
                if let Some(cut) = cut {
                    let (x, y) = (&texts[a], &texts[b]);
                    if cut.has(&if x < y { format!("{x}|{y}") } else { format!("{y}|{x}") }) {
                        continue;
                    }
                }
                let o = *by_edge.entry((a.min(b), a.max(b))).or_insert(fi);
                if o != fi {
                    for p in [a, b] {
                        unite(&mut up, own[o][&p], own[fi][&p]);
                    }
                }
            }
        }
    }
    let mut id = vec![usize::MAX; at.len()];
    let mut pos: Vec<f64> = Vec::new();
    let mut tris: Vec<u32> = Vec::new();
    let corner = keys
        .iter()
        .enumerate()
        .map(|(fi, ks)| {
            ks.iter()
                .map(|k| {
                    let r = find(&mut up, own[fi][k]);
                    if id[r] == usize::MAX {
                        id[r] = pos.len() / 3;
                        pos.extend(at[r]);
                    }
                    tris.push(id[r] as u32);
                    id[r] as f64
                })
                .collect()
        })
        .collect();
    MeshOfIslandResult { mesh: FlatMesh { pos, tris }, corner }
}
