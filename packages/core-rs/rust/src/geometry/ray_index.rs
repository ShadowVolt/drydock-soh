// SPDX-License-Identifier: MIT
//! Drydock's own rays (geometry/ray-index.ts): a tree of boxes over triangles, and the first triangle on each of many
//! lines. The game's rays, with their own idea of a hit, are rays.rs's. Written over plain arrays so the page can ask for
//! thousands of lines in one call.

// The comparisons are the original's, NaN and all.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use super::rasterise::{beyond, in_triangle2, FUZZ};
use crate::js::jsnum::{js_max, js_min};
use crate::js::map::JsMap;
use crate::mesh::Mesh;
use crate::planned::Makers;
use crate::vec3::{cross, dot, length, sub, unit_div_or_x as unit, Vec3};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// A bounding tree over triangles.
#[derive(Clone)]
pub struct RayIndex {
    /// 9 numbers a triangle: three corners.
    pub tris: Vec<f64>,
    /// Whose each triangle is, any number from 0.
    pub owner: Vec<i32>,
    /// 6 numbers a node: its box, lowest corner first.
    pub nodes: Vec<f64>,
    /// 2 numbers a node: its two children, or for a leaf the complement of its first place and how many; then the
    /// triangles in the leaves' order.
    pub links: Vec<i32>,
}

/// How far past a triangle's own box a hit may lie.
const HIT_SLACK: f64 = 1e-3;
const NODE_SLACK: f64 = 2.0 * HIT_SLACK;
const BINS: usize = 16;
const MAX_LEAF: usize = 8;
/// Past this depth a node is cut in the middle, so the tree is never deeper than the walk's stack.
const MAX_SAH_DEPTH: usize = 40;
const NODE_COST: f64 = 0.5;

type Line = (Vec3, Vec3);

/// How far along the line (from `e`, one foot `v`) triangle `i` is met, up to `limit`; -1 when it isn't. The game's own
/// tests (rays.rs), with none for a plane close to the start, and never past the triangle's box by more than HIT_SLACK.
fn triangle_hit(tris: &[f64], i: usize, (e, v): &Line, limit: f64) -> f64 {
    let c = &tris[i * 9..i * 9 + 9];
    let (a, b, c) = ([c[0], c[1], c[2]], [c[3], c[4], c[5]], [c[6], c[7], c[8]]);
    let (p, q) = (sub(&b, &a), sub(&c, &a));
    let (pu, qu) = (unit_or_axis(&p), unit_or_axis(&q));
    let n = unit(&cross(&qu, &pu));
    let r = dot(v, &n);
    if r == 0.0 {
        return -1.0;
    }
    let t = (dot(&a, &n) - dot(e, &n)) / r;
    if !(t >= 0.0 && t <= limit) {
        return -1.0;
    }
    let x = [e[0] + v[0] * t, e[1] + v[1] * t, e[2] + v[2] * t];
    if a[2] == b[2] && b[2] == c[2] {
        if !in_triangle2(x[0], x[1], [a[0], a[1]], [b[0], b[1]], [c[0], c[1]]) {
            return -1.0;
        }
    } else {
        let d = sub(&x, &a);
        if dot(&d, &n).abs() > FUZZ {
            return -1.0;
        }
        let (bu, cu, u) = (dot(&p, &qu), dot(&q, &qu), dot(&d, &qu));
        if beyond(u, bu, cu) {
            return -1.0;
        }
        let w = unit(&cross(&n, &qu));
        let (bw, cw, w) = (dot(&p, &w), dot(&q, &w), dot(&d, &w));
        if beyond(w, bw, cw) || !in_triangle2(u, w, [0.0, 0.0], [bu, bw], [cu, cw]) {
            return -1.0;
        }
    }
    let off = (0..3).any(|k| x[k] < js_min(js_min(a[k], b[k]), c[k]) - HIT_SLACK || x[k] > js_max(js_max(a[k], b[k]), c[k]) + HIT_SLACK);
    if off { -1.0 } else { t }
}

/// The unit vector, or x alone at no length.
fn unit_or_axis(a: &Vec3) -> Vec3 {
    let l = length(a);
    if l != 0.0 { [a[0] / l, a[1] / l, a[2] / l] } else { [1.0, 0.0, 0.0] }
}

/// A box being grown: lowest corner, highest corner.
type Six = [f64; 6];
const NOTHING: Six = [f64::INFINITY, f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];

fn grow(b: &mut Six, c: &Six) {
    for a in 0..3 {
        if c[a] < b[a] {
            b[a] = c[a];
        }
        if c[a + 3] > b[a + 3] {
            b[a + 3] = c[a + 3];
        }
    }
}

fn area(b: &Six) -> f64 {
    let (x, y, z) = (b[3] - b[0], b[4] - b[1], b[5] - b[2]);
    if x >= 0.0 { x * y + y * z + z * x } else { 0.0 }
}

/// Where a node is cut: which axis, and before which of its bins.
struct Cut {
    axis: usize,
    bin: usize,
    lo: f64,
    scale: f64,
}

fn bin_of(mid: f64, lo: f64, scale: f64) -> usize {
    (((mid - lo) * scale).floor() as usize).min(BINS - 1)
}

/// The tree over `tris` (9 numbers a triangle), whose triangle k belongs to owner[k]. Cut by the surface area of the two
/// sides, in 16 bins an axis. A triangle with a number that isn't finite is never met.
pub fn build_ray_index(tris: &[f64], owner: &[i32]) -> RayIndex {
    let mut order: Vec<u32> = vec![];
    let boxes: Vec<Six> = tris
        .as_chunks::<9>()
        .0
        .iter()
        .enumerate()
        .map(|(i, t)| {
            if t.iter().all(|x| x.is_finite()) {
                order.push(i as u32);
            }
            std::array::from_fn(|a| if a < 3 { js_min(js_min(t[a], t[a + 3]), t[a + 6]) } else { js_max(js_max(t[a - 3], t[a]), t[a + 3]) })
        })
        .collect();
    let m = order.len();
    if m == 0 {
        return RayIndex { tris: tris.to_vec(), owner: owner.to_vec(), nodes: vec![], links: vec![] };
    }
    let mid = |i: u32, a: usize| boxes[i as usize][a] * 0.5 + boxes[i as usize][a + 3] * 0.5;
    let mut nodes: Vec<Six> = vec![NOTHING];
    let mut links: Vec<[i32; 2]> = vec![[0; 2]];
    let mut work = vec![(0, 0, m, 0)];
    while let Some((node, start, end, depth)) = work.pop() {
        let size = end - start;
        let held = &mut order[start..end];
        let mut whole = NOTHING;
        held.iter().for_each(|i| grow(&mut whole, &boxes[*i as usize]));
        nodes[node] = std::array::from_fn(|a| if a < 3 { whole[a] - NODE_SLACK } else { whole[a] + NODE_SLACK });
        let mut best_cost = f64::INFINITY;
        let mut best: Option<Cut> = None;
        if size > 1 && depth < MAX_SAH_DEPTH {
            let total = area(&whole);
            for axis in 0..3 {
                let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
                for i in held.iter() {
                    let c = mid(*i, axis);
                    lo = if c < lo { c } else { lo };
                    hi = if c > hi { c } else { hi };
                }
                let scale = BINS as f64 / (hi - lo);
                if !(hi > lo) || !scale.is_finite() {
                    continue;
                }
                let mut bins = [(0, NOTHING); BINS];
                for i in held.iter() {
                    let b = &mut bins[bin_of(mid(*i, axis), lo, scale)];
                    b.0 += 1;
                    grow(&mut b.1, &boxes[*i as usize]);
                }
                let mut right_area = [0.0; BINS];
                let mut run = NOTHING;
                for b in (1..BINS).rev() {
                    grow(&mut run, &bins[b].1);
                    right_area[b] = area(&run);
                }
                run = NOTHING;
                let mut left = 0;
                for b in 1..BINS {
                    grow(&mut run, &bins[b - 1].1);
                    left += bins[b - 1].0;
                    if left == 0 || left == size {
                        continue;
                    }
                    let cost = if total > 0.0 {
                        NODE_COST + (area(&run) * left as f64 + right_area[b] * (size - left) as f64) / total
                    } else {
                        NODE_COST + left.max(size - left) as f64
                    };
                    if cost < best_cost {
                        best_cost = cost;
                        best = Some(Cut { axis, bin: b, lo, scale });
                    }
                }
            }
        }
        if size == 1 || (size <= MAX_LEAF && best_cost >= size as f64) {
            links[node] = [!(start as i32), size as i32];
            continue;
        }
        let cut = match best {
            Some(c) => {
                let (mut cut, mut end) = (0, size);
                while cut < end {
                    if bin_of(mid(held[cut], c.axis), c.lo, c.scale) < c.bin {
                        cut += 1;
                    } else {
                        end -= 1;
                        held.swap(cut, end);
                    }
                }
                start + cut
            }
            None => start + (size >> 1),
        };
        let l = nodes.len();
        nodes.extend([NOTHING; 2]);
        links.extend([[0; 2]; 2]);
        links[node] = [l as i32, l as i32 + 1];
        work.push((l + 1, cut, end, depth + 1));
        work.push((l, start, cut, depth + 1));
    }
    let links = links.into_iter().flatten().chain(order.into_iter().map(|i| i as i32)).collect();
    RayIndex { tris: tris.to_vec(), owner: owner.to_vec(), nodes: nodes.into_iter().flatten().collect(), links }
}

/// How far along the line it enters node `k`'s box, or None when it misses it before `limit`.
#[inline(always)]
fn box_entry(nodes: &[f64], k: usize, (e, v): &Line, limit: f64) -> Option<f64> {
    let b = &nodes[k * 6..k * 6 + 6];
    let (mut near, mut far) = (0.0, limit);
    for a in 0..3 {
        if v[a] == 0.0 {
            if e[a] < b[a] || e[a] > b[a + 3] {
                return None;
            }
        } else {
            let (x, y) = ((b[a] - e[a]) / v[a], (b[a + 3] - e[a]) / v[a]);
            near = js_max(near, js_min(x, y));
            far = js_min(far, js_max(x, y));
        }
    }
    (near <= far && near != f64::INFINITY).then_some(near)
}

/// The first triangle on each of n lines, from a point of `from` to the same one of `to` (3 numbers a point): its owner,
/// or -1, and where it is met, or the line's end. Of two at one distance the earlier one, wherever the tree has them.
pub fn first_hits(x: &RayIndex, from: &[f64], to: &[f64], out_owner: &mut Vec<i32>, out_at: &mut Vec<f64>) {
    let (nodes, links) = (&x.nodes[..], &x.links[..]);
    let first = nodes.len() / 6 * 2;
    each_line(from, to, out_owner, out_at, &x.owner, |line, length| {
        let mut best = length;
        let mut hit: Option<usize> = None;
        let mut stack = [(0usize, 0.0); 128];
        let mut top = 0;
        if !nodes.is_empty() {
            if let Some(near) = box_entry(nodes, 0, line, best) {
                stack[0] = (0, near);
                top = 1;
            }
        }
        while top > 0 {
            top -= 1;
            let (mut k, near) = stack[top];
            if near > best {
                continue;
            }
            loop {
                let (a, b) = (links[k * 2], links[k * 2 + 1]);
                if a < 0 {
                    let from = first + !a as usize;
                    for i in &links[from..from + b as usize] {
                        let i = *i as usize;
                        let t = triangle_hit(&x.tris, i, line, best);
                        if t >= 0.0 && (t < best || hit.is_some_and(|h| i < h)) {
                            best = t;
                            hit = Some(i);
                        }
                    }
                    break;
                }
                let (a, b) = (a as usize, b as usize);
                match (box_entry(nodes, a, line, best), box_entry(nodes, b, line, best)) {
                    (None, None) => break,
                    (Some(_), None) => k = a,
                    (None, Some(_)) => k = b,
                    (Some(na), Some(nb)) => {
                        let (now, later) = if na <= nb { (a, (b, nb)) } else { (b, (a, na)) };
                        stack[top] = later;
                        top += 1;
                        k = now;
                    }
                }
            }
        }
        hit.map(|i| (i, best))
    });
}

/// first_hits by every triangle in turn: for a few lines, or few triangles.
pub fn first_hits_plain(tris: &[f64], owner: &[i32], from: &[f64], to: &[f64], out_owner: &mut Vec<i32>, out_at: &mut Vec<f64>) {
    each_line(from, to, out_owner, out_at, owner, |line, length| {
        let mut best = length;
        let mut hit = None;
        for i in 0..tris.len() / 9 {
            let t = triangle_hit(tris, i, line, best);
            if t >= 0.0 && t < best {
                best = t;
                hit = Some(i);
            }
        }
        hit.map(|i| (i, best))
    });
}

/// Every owner with a triangle on the line before its end, nearest first, each once.
pub fn owners_along(tris: &[f64], owner: &[i32], from: &[f64], to: &[f64]) -> Vec<i32> {
    let mut nearest: JsMap<i32, f64> = JsMap::new();
    each_line(from, to, &mut vec![], &mut vec![], owner, |line, length| {
        for (i, whose) in owner.iter().enumerate().take(tris.len() / 9) {
            let t = triangle_hit(tris, i, line, length);
            if t >= 0.0 && t < length && t < nearest.get(whose).copied().unwrap_or(f64::INFINITY) {
                nearest.set(*whose, t);
            }
        }
        None
    });
    let mut all: Vec<(i32, f64)> = nearest.into_entries().collect();
    all.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal).then(a.0.cmp(&b.0)));
    all.into_iter().map(|e| e.0).collect()
}

/// Walks each line, one foot at a time in its direction, and writes what `walk` finds: the triangle and how far along.
fn each_line(from: &[f64], to: &[f64], out_owner: &mut Vec<i32>, out_at: &mut Vec<f64>, owner: &[i32], mut walk: impl FnMut(&Line, f64) -> Option<(usize, f64)>) {
    let n = from.len() / 3;
    out_owner.clear();
    out_at.clear();
    out_owner.reserve(n);
    out_at.reserve(n * 3);
    for (e, to) in from.as_chunks::<3>().0.iter().zip(to.as_chunks::<3>().0) {
        let v = sub(to, e);
        let length = length(&v);
        let mut found = None;
        if length > 0.0 && length < f64::INFINITY {
            let v = [v[0] / length, v[1] / length, v[2] / length];
            found = walk(&(*e, v), length).map(|(i, at)| (owner[i], [e[0] + v[0] * at, e[1] + v[1] * at, e[2] + v[2] * at]));
        }
        let (whose, at) = found.unwrap_or((-1, *to));
        out_owner.push(whose);
        out_at.extend(at);
    }
}

/// One ray to cast against a part's surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceRay {
    pub origin: Vec3,
    pub dir: Vec3,
}

/// Where a ray hits a mesh's surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceHit {
    pub point: Vec3,
    pub normal: Vec3,
    pub face: u32,
    pub distance: f64,
}

/// Casts `rays` against `m`, returning the nearest hit for each ray or None when it misses.
pub fn sample_surface(m: &Mesh, rays: &[SurfaceRay]) -> Vec<Option<SurfaceHit>> {
    if rays.is_empty() {
        return vec![];
    }
    let index = RayIndex::from_mesh(m);
    rays.iter().map(|r| index.cast_ray(r.origin, r.dir, f64::INFINITY, false)).collect()
}

/// Exact Möller-Trumbore ray-triangle intersection for triangle `i` in `tris`.
/// Returns `(t, outward_unit_normal)` when the ray `(origin, unit_dir)` meets the triangle at `0.0 <= t <= limit`.
/// When `front_only` is true, only accepts hits meeting the outward side (`dot(normal, dir) < -EDGE_ON`).
fn exact_triangle_hit(tris: &[f64], i: usize, (origin, dir): &Line, limit: f64, front_only: bool) -> Option<(f64, Vec3)> {
    const BARY_EPS: f64 = 1e-9;
    const EDGE_ON: f64 = 1e-6;
    let s = &tris[i * 9..i * 9 + 9];
    let (a, b, c) = ([s[0], s[1], s[2]], [s[3], s[4], s[5]], [s[6], s[7], s[8]]);
    let e1 = sub(&b, &a);
    let e2 = sub(&c, &a);
    // SoH triangles are stored clockwise seen from outside, so (c - a) × (b - a) points outward.
    let raw_n = cross(&e2, &e1);
    let n_len = length(&raw_n);
    if !(n_len > 1e-12) || !n_len.is_finite() {
        return None;
    }
    let pvec = cross(dir, &e2);
    // det = e1 · (dir × e2) = dir · (e2 × e1) = dir · raw_n
    let det = dot(&e1, &pvec);
    if front_only {
        if !(-det > EDGE_ON * n_len) {
            return None;
        }
    } else if !(det.abs() > 1e-12 * n_len) {
        return None;
    }
    let inv_det = 1.0 / det;
    let tvec = sub(origin, &a);
    let u = dot(&tvec, &pvec) * inv_det;
    if u < -BARY_EPS || u > 1.0 + BARY_EPS {
        return None;
    }
    let qvec = cross(&tvec, &e1);
    let v = dot(dir, &qvec) * inv_det;
    if v < -BARY_EPS || u + v > 1.0 + BARY_EPS {
        return None;
    }
    let t = dot(&e2, &qvec) * inv_det;
    if !t.is_finite() || !(t >= 0.0 && t <= limit) {
        return None;
    }
    let normal = [raw_n[0] / n_len + 0.0, raw_n[1] / n_len + 0.0, raw_n[2] / n_len + 0.0];
    Some((t + 0.0, normal))
}

impl RayIndex {
    /// Builds an SAH BVH over all non-degenerate triangles of `m`, storing each triangle's face index in `owner`.
    pub fn from_mesh(m: &Mesh) -> RayIndex {
        let tri_count = m.corners_len() / 3;
        let mut tris = Vec::with_capacity(tri_count * 9);
        let mut owner = Vec::with_capacity(tri_count);
        let view = m.shape.pos.view();
        for f in 0..m.faces() {
            for t in m.tris(f) {
                let [a, b, c] = view.tri(t).map(|p| *p);
                let raw_n = cross(&sub(&c, &a), &sub(&b, &a));
                let n_len = length(&raw_n);
                if n_len > 1e-12 && n_len.is_finite() {
                    tris.extend_from_slice(&a);
                    tris.extend_from_slice(&b);
                    tris.extend_from_slice(&c);
                    owner.push(f as i32);
                }
            }
        }
        build_ray_index(&tris, &owner)
    }

    /// Casts one ray `(origin, dir)` up to `limit` feet, returning the closest hit.
    /// When `front_only` is true, only front-facing hits (`dot(normal, dir) < 0`) are accepted.
    pub fn cast_ray(&self, origin: Vec3, dir: Vec3, limit: f64, front_only: bool) -> Option<SurfaceHit> {
        if !origin.iter().all(|x| x.is_finite()) || !dir.iter().all(|x| x.is_finite()) || !(limit >= 0.0) {
            return None;
        }
        let d_len = length(&dir);
        if !(d_len > 0.0) || !d_len.is_finite() {
            return None;
        }
        let udir = [dir[0] / d_len, dir[1] / d_len, dir[2] / d_len];
        let line = (origin, udir);
        let (nodes, links) = (&self.nodes[..], &self.links[..]);
        if nodes.is_empty() {
            return None;
        }
        let first = nodes.len() / 6 * 2;
        let mut best = limit;
        let mut hit: Option<(usize, Vec3)> = None;
        let mut stack = [(0usize, 0.0); 128];
        let mut top = 0;
        if let Some(near) = box_entry(nodes, 0, &line, best) {
            stack[0] = (0, near);
            top = 1;
        }
        while top > 0 {
            top -= 1;
            let (mut k, near) = stack[top];
            if near > best {
                continue;
            }
            loop {
                let (a, b) = (links[k * 2], links[k * 2 + 1]);
                if a < 0 {
                    let from = first + !a as usize;
                    for i in &links[from..from + b as usize] {
                        let i = *i as usize;
                        if let Some((t, normal)) = exact_triangle_hit(&self.tris, i, &line, best, front_only) {
                            if t < best || hit.is_none() || (t == best && hit.is_some_and(|(h, _)| i < h)) {
                                best = t;
                                hit = Some((i, normal));
                            }
                        }
                    }
                    break;
                }
                let (a, b) = (a as usize, b as usize);
                match (box_entry(nodes, a, &line, best), box_entry(nodes, b, &line, best)) {
                    (None, None) => break,
                    (Some(_), None) => k = a,
                    (None, Some(_)) => k = b,
                    (Some(na), Some(nb)) => {
                        let (now, later) = if na <= nb { (a, (b, nb)) } else { (b, (a, na)) };
                        stack[top] = later;
                        top += 1;
                        k = now;
                    }
                }
            }
        }
        hit.map(|(i, normal)| SurfaceHit {
            point: [origin[0] + udir[0] * best + 0.0, origin[1] + udir[1] * best + 0.0, origin[2] + udir[2] * best + 0.0],
            normal,
            face: self.owner[i] as u32,
            distance: best,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::loft::{section_loft, LoftCommon, LoftForm, LoftSection, SectionLoftSpec};
    use crate::build::hull::profiles::{ProfileSpec, ProfileSpecEllipse};
    use crate::companion::Axis;

    fn curved_loft() -> std::sync::Arc<Mesh> {
        // Axis::Y maps profile (u, v) to (+Z, +X), so width spans Z and height spans X.
        let ellipse = |z_span: f64, x_span: f64| ProfileSpec::Ellipse { ellipse: ProfileSpecEllipse { width: z_span, height: x_span, segments: Some(24.0) } };
        section_loft(&SectionLoftSpec {
            common: LoftCommon::default(),
            form: LoftForm::Axis {
                axis: Axis::Y,
                sections: vec![
                    LoftSection { profile: ellipse(2.0, 4.0), at: -6.0 },
                    LoftSection { profile: ellipse(4.0, 10.0), at: 0.0 },
                    LoftSection { profile: ellipse(2.0, 4.0), at: 6.0 },
                ],
            },
        })
        .unwrap()
    }

    #[test]
    fn sample_surface_hits_curved_loft_with_outward_normals() {
        let m = curved_loft();
        let rays = vec![
            // Straight down onto the dorsal crown at (0, 0): ellipse height 4 -> z = +2.
            SurfaceRay { origin: [0.0, 0.0, 10.0], dir: [0.0, 0.0, -2.0] },
            // Straight up onto the ventral keel at (0, 0): z = -2.
            SurfaceRay { origin: [0.0, 0.0, -10.0], dir: [0.0, 0.0, 1.0] },
            // Off-center dorsal hit where the loft slopes outward in +x and +z.
            SurfaceRay { origin: [2.5, 0.0, 10.0], dir: [0.0, 0.0, -1.0] },
            // Complete miss far outside the hull.
            SurfaceRay { origin: [50.0, 0.0, 10.0], dir: [0.0, 0.0, -1.0] },
            // Invalid zero direction -> None.
            SurfaceRay { origin: [0.0, 0.0, 10.0], dir: [0.0, 0.0, 0.0] },
            // Non-finite direction -> None.
            SurfaceRay { origin: [0.0, 0.0, 10.0], dir: [f64::NAN, 0.0, -1.0] },
        ];
        let hits = sample_surface(&m, &rays);
        assert_eq!(hits.len(), 6);

        let top = hits[0].expect("dorsal crown ray should hit");
        assert!((top.point[2] - 2.0).abs() < 0.05, "top point {:?}", top.point);
        assert!(top.normal[2] > 0.9, "top outward normal {:?}", top.normal);
        assert!((length(&top.normal) - 1.0).abs() < 1e-9);
        assert!((top.distance - (10.0 - top.point[2])).abs() < 1e-6);
        assert!(top.face < m.faces());

        let bottom = hits[1].expect("ventral ray should hit");
        assert!((bottom.point[2] + 2.0).abs() < 0.05, "bottom point {:?}", bottom.point);
        assert!(bottom.normal[2] < -0.9, "bottom outward normal {:?}", bottom.normal);

        let slope = hits[2].expect("off-center dorsal ray should hit");
        assert!(slope.point[2] > 1.0 && slope.point[2] < 2.0, "slope point {:?}", slope.point);
        assert!(slope.normal[0] > 0.1 && slope.normal[2] > 0.5, "slope outward normal {:?}", slope.normal);

        assert!(hits[3].is_none());
        assert!(hits[4].is_none());
        assert!(hits[5].is_none());
    }
}
