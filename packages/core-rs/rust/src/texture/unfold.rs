// SPDX-License-Identifier: MIT
//! A chart laid out flat: unfolded triangle by triangle onto its first face's plane and, where the surface doesn't
//! unroll exactly, relaxed as-rigid-as-possible (Sorkine and Alexa 2007; Liu et al. 2008), which spreads the closure
//! error over the chart. Every corner has one UV, so no edge inside a chart can break.

// A comparison is written as the original has it: a NaN goes where it went.
#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::needless_range_loop)]

use crate::js::jsmath::{atan2, cos, hypot2, sin};
use crate::js::jsnum::js_max;
use crate::js::map::{JsMap, JsSet};
use crate::planned::Makers;
use crate::texture::charts::ChartFace;
use crate::texture::lscm::{relax_steps, RelaxTri};
use crate::texture::mesh2d::{half_cots, laplacian, local_at, quality, weld, Quality};
use crate::vec3::{dot, Vec2, Vec3};
use std::collections::HashMap;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The least half-cotangent weight: very blunt triangles would otherwise push their corners apart (lscm.rs RELAX_MIN_WEIGHT).
const MIN_WEIGHT: f64 = 1e-3;
/// Corners whose triangles put them within this share of the chart's size of each other unrolled exactly.
const EXACT: f64 = 1e-6;

/// `cut`: edges not to join across; `exact_only`: unfolded, never relaxed; `within`: None when its corners don't come
/// within this share of its size of closing.
#[derive(Clone, Copy, Default)]
pub struct UnfoldChartO<'a> {
    pub cut: Option<&'a JsSet<String>>,
    pub exact_only: bool,
    pub within: Option<f64>,
}

#[derive(Clone)]
pub struct UnfoldChartResult {
    pub uvs: JsMap<usize, Vec<[Vec2; 3]>>,
    pub q: Quality,
}

/// `members`' UVs in feet, framed on (U, V) in the plane of the first member, and how they came out; None when there is
/// no system to solve (too big, or no triangle with area).
pub fn unfold_chart(items: &[ChartFace], members: &[usize], frame: &[Vec3; 2], o: &UnfoldChartO) -> Option<UnfoldChartResult> {
    let [big_u, big_v] = frame;
    let seen = |p: &Vec3| -> Vec2 { [dot(p, big_u), dot(p, big_v)] };
    // All in one plane: as it lies.
    let n0 = &items[members[0]].g.normal;
    let flat = members.iter().all(|&i| items[i].tris().all(|t| local_at(t, &items[i].g.normal).is_some_and(|l| dot(&l.n, n0) > 1.0 - 1e-9)));
    if flat && dot(big_u, n0).abs() < 1e-6 && dot(big_v, n0).abs() < 1e-6 {
        let uvs = members.iter().map(|&i| (i, items[i].tris().map(|t| t.map(seen)).collect())).collect();
        return Some(UnfoldChartResult { uvs, q: Quality { mean: 0.0, max: 0.0, mirrored: 0.0 } });
    }
    let w = weld(items, members, o.cut);
    let (ids, pos) = (&w.ids, &w.pos);
    let mut tris: Vec<RelaxTri> = Vec::new();
    let mut locals: Vec<[Vec2; 3]> = Vec::new();
    for (k, &i) in members.iter().enumerate() {
        for (t, &v) in items[i].tris().zip(&ids[k]) {
            if v[0] == v[1] || v[1] == v[2] || v[0] == v[2] {
                continue;
            }
            if let Some(l) = local_at(t, &items[i].g.normal) {
                tris.push(RelaxTri { v, w: half_cots(&l) });
                locals.push(l.corners());
            }
        }
    }
    if tris.is_empty() {
        return None;
    }
    let n = pos.len();

    // ---- unfold: each triangle turned onto its neighbor's far side of their shared edge
    let mut by_edge: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    let edge_key = |a: usize, b: usize| (a.min(b), a.max(b));
    for (k, t) in tris.iter().enumerate() {
        for c in 0..3 {
            by_edge.entry(edge_key(t.v[c], t.v[(c + 1) % 3])).or_default().push(k);
        }
    }
    let mut placed: Vec<Option<[Vec2; 3]>> = vec![None; tris.len()];
    let mut starts: Vec<usize> = Vec::new();
    let mut queue: Vec<usize> = Vec::new();
    for s in 0..tris.len() {
        if placed[s].is_some() {
            continue;
        }
        // A component's first triangle lies as the frame sees it, turned rigidly.
        let t = &tris[s];
        placed[s] = Some(rigid(&locals[s], &t.v.map(|c| seen(&pos[c])), &t.w));
        starts.push(s);
        queue.clear();
        queue.push(s);
        let mut k = 0;
        while k < queue.len() {
            let a = queue[k];
            k += 1;
            let Some(pa) = placed[a] else { continue };
            for c in 0..3 {
                let (i, j) = (tris[a].v[c], tris[a].v[(c + 1) % 3]);
                for &b in &by_edge[&edge_key(i, j)] {
                    if placed[b].is_some() {
                        continue;
                    }
                    let lb = &locals[b];
                    let at = |x: usize| tris[b].v.iter().position(|v| *v == x).unwrap_or(0);
                    let (bi, bj) = (lb[at(i)], lb[at(j)]);
                    let (pi, pj) = (pa[c], pa[(c + 1) % 3]);
                    let phi = atan2(pj[1] - pi[1], pj[0] - pi[0]) - atan2(bj[1] - bi[1], bj[0] - bi[0]);
                    let (cs, sn) = (cos(phi), sin(phi));
                    placed[b] = Some(lb.map(|[x, y]| [pi[0] + cs * (x - bi[0]) - sn * (y - bi[1]), pi[1] + sn * (x - bi[0]) + cs * (y - bi[1])]));
                    queue.push(b);
                }
            }
        }
    }
    let placed: Vec<[Vec2; 3]> = placed.into_iter().map(Option::unwrap_or_default).collect();
    let mut uv: Vec<Vec2> = pos.iter().map(seen).collect();
    let mut sum = vec![[0.0; 3]; n];
    for (t, p) in tris.iter().zip(&placed) {
        for q in 0..3 {
            let s = &mut sum[t.v[q]];
            s[0] += p[q][0];
            s[1] += p[q][1];
            s[2] += 1.0;
        }
    }
    for (p, s) in uv.iter_mut().zip(&sum) {
        if s[2] > 0.0 {
            *p = [s[0] / s[2], s[1] / s[2]];
        }
    }
    let (mut size, mut off) = (0.0, 0.0);
    for (t, p) in tris.iter().zip(&placed) {
        for q in 0..3 {
            let c = &uv[t.v[q]];
            size = js_max(js_max(size, (c[0] - uv[0][0]).abs()), (c[1] - uv[0][1]).abs());
            off = js_max(off, hypot2(p[q][0] - c[0], p[q][1] - c[1]));
        }
    }

    // ---- relax
    if o.within.is_some_and(|w| off > w * size) {
        return None;
    }
    if off > EXACT * size && !o.exact_only {
        let own: Vec<[f64; 3]> = tris.iter().map(|t| t.w).collect();
        for t in &mut tris {
            t.w = t.w.map(|x| js_max(MIN_WEIGHT, x));
        }
        // Weight k of a triangle is for the edge opposite corner k.
        let edges = tris.iter().flat_map(|t| [0, 1, 2].map(|c: usize| (t.v[(c + 1) % 3], t.v[(c + 2) % 3], t.w[c])));
        let pins: Vec<(usize, f64)> = starts.iter().map(|&s| (tris[s].v[0], 1.0)).collect();
        let system = laplacian(n, edges, &pins)?;
        // The starts anchored softly.
        let seed = |bx: &mut [f64], by: &mut [f64], uv: &[Vec2]| {
            for (c, _) in &pins {
                bx[*c] += uv[*c][0];
                by[*c] += uv[*c][1];
            }
        };
        relax_steps(&tris, &locals, &mut uv, size, seed, |b, _| system.solve(b), false, |_, _| {});
        // Turned so the first triangle lies as the frame sees it: relaxing leaves the whole chart free to turn. Pieces
        // that don't touch are left as they lie.
        if let [s] = starts[..] {
            let (v, l) = (tris[s].v, &locals[s]);
            let want = rigid(l, &v.map(|c| seen(&pos[c])), &own[s]);
            let have = rigid(l, &v.map(|c| uv[c]), &own[s]);
            let phi = atan2(want[1][1] - want[0][1], want[1][0] - want[0][0]) - atan2(have[1][1] - have[0][1], have[1][0] - have[0][0]);
            let (cs, sn) = (cos(phi), sin(phi));
            for p in &mut uv {
                *p = [cs * p[0] - sn * p[1], sn * p[0] + cs * p[1]];
            }
        }
    }
    let uvs: JsMap<usize, Vec<[Vec2; 3]>> = members.iter().zip(ids).map(|(&i, ts)| (i, ts.iter().map(|t| t.map(|c| uv[c])).collect())).collect();
    let q = quality(items, members, |i| uvs.get(&i).map_or(&[], Vec::as_slice));
    Some(UnfoldChartResult { uvs, q })
}

/// Triangle `l` moved rigidly (no mirroring) to lie as near `p` as it can, its middle on p's.
fn rigid(l: &[Vec2; 3], p: &[Vec2; 3], w: &[f64; 3]) -> [Vec2; 3] {
    let (mut cs, mut sn) = (0.0, 0.0);
    for c in 0..3 {
        let (a, b) = ((c + 1) % 3, (c + 2) % 3);
        let k = js_max(MIN_WEIGHT, w[c]);
        let (lx, ly, ux, uy) = (l[a][0] - l[b][0], l[a][1] - l[b][1], p[a][0] - p[b][0], p[a][1] - p[b][1]);
        cs += k * (lx * ux + ly * uy);
        sn += k * (lx * uy - ly * ux);
    }
    let h = hypot2(cs, sn);
    if h > 0.0 {
        cs /= h;
        sn /= h;
    } else {
        cs = 1.0;
    }
    let (mx, my) = ((l[0][0] + l[1][0] + l[2][0]) / 3.0, (l[0][1] + l[1][1] + l[2][1]) / 3.0);
    let (px, py) = ((p[0][0] + p[1][0] + p[2][0]) / 3.0, (p[0][1] + p[1][1] + p[2][1]) / 3.0);
    l.map(|[x, y]| [px + cs * (x - mx) - sn * (y - my), py + sn * (x - mx) + cs * (y - my)])
}
