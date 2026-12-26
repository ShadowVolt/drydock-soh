// SPDX-License-Identifier: MIT
//! 2D polygon-with-holes earcut triangulation, inward mitered offset, and containment/clearance checks for multi-hole Lofts.

use crate::format::errors::SohError;
use crate::vec3::Vec2;

/// Geometric tolerance for 2D collinearity / coincidence checks.
const EPS: f64 = 1e-10;
/// Degenerate area tolerance (in square feet) for triangulation and validation.
const AREA_EPS: f64 = 1e-12;
/// Miter clamp factor for inward polygon offsets (`Follow` mode holes).
const MITER_LIMIT: f64 = 4.0;

#[inline]
fn sub2(a: Vec2, b: Vec2) -> Vec2 {
    [a[0] - b[0], a[1] - b[1]]
}

#[inline]
fn dot2(a: Vec2, b: Vec2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

#[inline]
fn len2(a: Vec2) -> f64 {
    (a[0] * a[0] + a[1] * a[1]).sqrt()
}

#[inline]
fn dist2(a: Vec2, b: Vec2) -> f64 {
    len2(sub2(a, b))
}

#[inline]
fn same2(a: Vec2, b: Vec2) -> bool {
    (a[0] - b[0]).abs() <= EPS && (a[1] - b[1]).abs() <= EPS
}

/// Twice the signed area of a closed 2D polygon. Positive for CCW, negative for CW.
pub fn signed_area2(poly: &[Vec2]) -> f64 {
    let n = poly.len();
    if n < 3 {
        return 0.0;
    }
    (0..n)
        .map(|i| {
            let a = poly[i];
            let b = poly[(i + 1) % n];
            a[0] * b[1] - b[0] * a[1]
        })
        .sum()
}

/// Twice the signed area of triangle `(a, b, c)`. Positive iff `a -> b -> c` turns left (CCW).
#[inline]
fn orient(a: Vec2, b: Vec2, c: Vec2) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// Removes consecutive duplicate vertices (and wrap-around duplicate) within `eps`.
pub fn clean_loop(poly: &[Vec2], eps: f64) -> Vec<Vec2> {
    let mut out: Vec<Vec2> = Vec::with_capacity(poly.len());
    for &p in poly {
        if out.last().is_none_or(|q| dist2(*q, p) > eps) {
            out.push(p);
        }
    }
    while out.len() > 1 && dist2(out[0], out[out.len() - 1]) <= eps {
        out.pop();
    }
    out
}

/// Same as `clean_loop` but keeps each surviving vertex's original index.
fn clean_indexed(poly: &[Vec2], base_index: usize) -> Vec<(usize, Vec2)> {
    let mut out: Vec<(usize, Vec2)> = Vec::with_capacity(poly.len());
    for (i, &p) in poly.iter().enumerate() {
        if out.last().is_none_or(|(_, q)| dist2(*q, p) > EPS) {
            out.push((base_index + i, p));
        }
    }
    while out.len() > 1 && dist2(out[0].1, out[out.len() - 1].1) <= EPS {
        out.pop();
    }
    out
}

/// Distance from point `p` to segment `(a, b)` in 2D.
pub fn dist_point_to_segment2(p: Vec2, a: Vec2, b: Vec2) -> f64 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let l2 = dx * dx + dy * dy;
    if l2 <= 1e-24 {
        return dist2(p, a);
    }
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0);
    dist2(p, [a[0] + dx * t, a[1] + dy * t])
}

/// True iff closed 2D segment `(a, b)` intersects `(c, d)` (including touching endpoints).
pub fn segments_intersect(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> bool {
    let on_seg = |p: Vec2, q: Vec2, r: Vec2| {
        r[0] >= p[0].min(q[0]) - EPS
            && r[0] <= p[0].max(q[0]) + EPS
            && r[1] >= p[1].min(q[1]) - EPS
            && r[1] <= p[1].max(q[1]) + EPS
    };
    let o1 = orient(a, b, c);
    let o2 = orient(a, b, d);
    let o3 = orient(c, d, a);
    let o4 = orient(c, d, b);
    let z1 = o1.abs() <= EPS * dist2(a, b).max(1.0);
    let z2 = o2.abs() <= EPS * dist2(a, b).max(1.0);
    let z3 = o3.abs() <= EPS * dist2(c, d).max(1.0);
    let z4 = o4.abs() <= EPS * dist2(c, d).max(1.0);
    if (z1 && on_seg(a, b, c)) || (z2 && on_seg(a, b, d)) || (z3 && on_seg(c, d, a)) || (z4 && on_seg(c, d, b)) {
        return true;
    }
    (o1 > 0.0) != (o2 > 0.0) && (o3 > 0.0) != (o4 > 0.0)
}

/// Minimum Euclidean distance between closed 2D segments `(a, b)` and `(c, d)`.
pub fn min_segment_dist2(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> f64 {
    if segments_intersect(a, b, c, d) {
        return 0.0;
    }
    dist_point_to_segment2(a, c, d)
        .min(dist_point_to_segment2(b, c, d))
        .min(dist_point_to_segment2(c, a, b))
        .min(dist_point_to_segment2(d, a, b))
}

/// True if `p` lies strictly inside simple closed polygon `poly` (even-odd horizontal ray rule).
pub fn point_in_polygon(p: Vec2, poly: &[Vec2]) -> bool {
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let a = poly[i];
        let b = poly[j];
        if (a[1] > p[1]) != (b[1] > p[1]) {
            let x = a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]);
            if p[0] < x {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

/// True if polygon `poly` is simple (at least 3 distinct vertices, non-zero area, no self-intersection).
pub fn is_simple_polygon(poly: &[Vec2]) -> bool {
    let loop_ = clean_loop(poly, 1e-9);
    let n = loop_.len();
    if n < 3 || signed_area2(&loop_).abs() <= AREA_EPS {
        return false;
    }
    for i in 0..n {
        let a = loop_[i];
        let b = loop_[(i + 1) % n];
        // Adjacent edge reversal check.
        let c = loop_[(i + 2) % n];
        if n > 2 {
            let ab = dist2(a, b);
            if orient(a, b, c).abs() <= EPS * ab.max(1.0) && dot2(sub2(c, b), sub2(b, a)) < -EPS {
                return false;
            }
        }
        for k in (i + 2)..n {
            if (k + 1) % n == i {
                continue;
            }
            if segments_intersect(a, b, loop_[k], loop_[(k + 1) % n]) {
                return false;
            }
        }
    }
    true
}

/// Minimum edge-to-edge distance between two closed polygons.
pub fn polygon_clearance(a: &[Vec2], b: &[Vec2]) -> f64 {
    let la = clean_loop(a, 1e-9);
    let lb = clean_loop(b, 1e-9);
    if la.is_empty() || lb.is_empty() {
        return 0.0;
    }
    let mut best = f64::INFINITY;
    for i in 0..la.len() {
        let (a0, a1) = (la[i], la[(i + 1) % la.len()]);
        for j in 0..lb.len() {
            let (b0, b1) = (lb[j], lb[(j + 1) % lb.len()]);
            let d = min_segment_dist2(a0, a1, b0, b1);
            if d < best {
                best = d;
                if best == 0.0 {
                    return 0.0;
                }
            }
        }
    }
    best
}

/// True if any pair of edges between polygons `a` and `b` intersects.
pub fn polygons_intersect(a: &[Vec2], b: &[Vec2]) -> bool {
    let la = clean_loop(a, 1e-9);
    let lb = clean_loop(b, 1e-9);
    for i in 0..la.len() {
        let (a0, a1) = (la[i], la[(i + 1) % la.len()]);
        for j in 0..lb.len() {
            let (b0, b1) = (lb[j], lb[(j + 1) % lb.len()]);
            if segments_intersect(a0, a1, b0, b1) {
                return true;
            }
        }
    }
    false
}

/// Checks that `hole` lies strictly inside `outer` with at least `min_clearance` edge-to-edge gap.
pub fn hole_inside_outer(hole: &[Vec2], outer: &[Vec2], min_clearance: f64) -> Result<(), String> {
    let lh = clean_loop(hole, 1e-9);
    let lo = clean_loop(outer, 1e-9);
    if lh.len() < 3 || signed_area2(&lh).abs() <= AREA_EPS {
        return Err("it has collapsed to no area".to_owned());
    }
    if !lh.iter().all(|&p| point_in_polygon(p, &lo)) {
        return Err("it extends outside the outer outline".to_owned());
    }
    if polygons_intersect(&lh, &lo) {
        return Err("it crosses the outer outline".to_owned());
    }
    let gap = polygon_clearance(&lh, &lo);
    if gap + 1e-9 < min_clearance {
        return Err(format!("it comes within {gap:.4} ft of the outer wall (needs at least {min_clearance:.2} ft)"));
    }
    Ok(())
}

/// Checks that two hole loops are completely disjoint with at least `min_clearance` edge-to-edge gap.
pub fn holes_disjoint(a: &[Vec2], b: &[Vec2], min_clearance: f64) -> Result<(), String> {
    let la = clean_loop(a, 1e-9);
    let lb = clean_loop(b, 1e-9);
    if polygons_intersect(&la, &lb) {
        return Err("it overlaps another hole".to_owned());
    }
    if la.iter().any(|&p| point_in_polygon(p, &lb)) || lb.iter().any(|&p| point_in_polygon(p, &la)) {
        return Err("it lies inside another hole".to_owned());
    }
    let gap = polygon_clearance(&la, &lb);
    if gap + 1e-9 < min_clearance {
        return Err(format!("it comes within {gap:.4} ft of another hole (needs at least {min_clearance:.2} ft)"));
    }
    Ok(())
}

/// 2D inward mitered polygon offset with miter clamp.
/// Preserves input vertex count and coincident-vertex structure (e.g. sharp corners expanded for rounding).
pub fn inset_polygon(poly: &[Vec2], dist: f64) -> Result<Vec<Vec2>, String> {
    let n = poly.len();
    if n < 3 {
        return Err("the outer section has fewer than 3 points".to_owned());
    }
    if !dist.is_finite() || dist < 0.0 {
        return Err("wall thickness must be a positive number".to_owned());
    }
    let area2 = signed_area2(poly);
    if area2.abs() <= AREA_EPS {
        return Err("the outer section has no area to inset".to_owned());
    }
    if dist == 0.0 {
        return Ok(poly.to_vec());
    }
    let ccw = area2 > 0.0;
    let inward = |d: Vec2| -> Vec2 {
        let l = len2(d);
        if ccw { [-d[1] / l, d[0] / l] } else { [d[1] / l, -d[0] / l] }
    };
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let cur = poly[i];
        let prev = (1..n).map(|k| poly[(i + n - k) % n]).find(|&q| dist2(q, cur) > 1e-9);
        let next = (1..n).map(|k| poly[(i + k) % n]).find(|&q| dist2(q, cur) > 1e-9);
        let (Some(prev), Some(next)) = (prev, next) else {
            return Err("the outer section has collapsed to a point or line".to_owned());
        };
        let n_in = inward(sub2(cur, prev));
        let n_out = inward(sub2(next, cur));
        let bis = [n_in[0] + n_out[0], n_in[1] + n_out[1]];
        let b_len = len2(bis);
        let offset = if b_len < 1e-6 {
            // Hairpin reversal: stay bounded along the incoming inward normal.
            [n_in[0] * dist, n_in[1] * dist]
        } else {
            let b_unit = [bis[0] / b_len, bis[1] / b_len];
            let denom = dot2(b_unit, n_in);
            let miter = if denom.abs() < 1e-6 {
                MITER_LIMIT * dist
            } else {
                (dist / denom).clamp(0.0, MITER_LIMIT * dist)
            };
            [b_unit[0] * miter, b_unit[1] * miter]
        };
        out.push([cur[0] + offset[0], cur[1] + offset[1]]);
    }
    Ok(out)
}

// ------------------------------------------------------------------ earcut with holes

/// True if target `p` lies inside the interior angular cone of CCW polygon vertex `(prev, cur, next)`.
fn in_cone(prev: Vec2, cur: Vec2, next: Vec2, p: Vec2) -> bool {
    let o_turn = orient(prev, cur, next);
    let o1 = orient(prev, cur, p);
    let o2 = orient(cur, next, p);
    if o_turn >= -EPS {
        // Convex or flat vertex: interior is left of both incident edges.
        o1 >= -EPS && o2 >= -EPS
    } else {
        // Reflex vertex: interior is everywhere except strictly right of both edges.
        !(o1 < -EPS && o2 < -EPS)
    }
}

/// True if `p` lies inside or on triangle `(a, b, c)` regardless of triangle winding.
fn point_in_triangle_any(p: Vec2, a: Vec2, b: Vec2, c: Vec2) -> bool {
    let o1 = orient(a, b, p);
    let o2 = orient(b, c, p);
    let o3 = orient(c, a, p);
    let has_neg = o1 < -EPS || o2 < -EPS || o3 < -EPS;
    let has_pos = o1 > EPS || o2 > EPS || o3 > EPS;
    !(has_neg && has_pos)
}

/// Finds a visible bridge vertex in CCW `poly` for rightmost vertex `m` of a CW hole (David Eberly's algorithm).
fn find_bridge_vertex(poly: &[(usize, Vec2)], m: Vec2) -> Option<usize> {
    let n = poly.len();
    let mut best_x = f64::INFINITY;
    let mut best_edge: Option<usize> = None;
    let mut best_vertex: Option<usize> = None;

    for i in 0..n {
        let a = poly[i].1;
        let b = poly[(i + 1) % n].1;

        // Direct vertex hit on horizontal +x ray from m.
        if (a[1] - m[1]).abs() <= EPS && a[0] >= m[0] - EPS {
            let prev = poly[(i + n - 1) % n].1;
            if in_cone(prev, a, b, m) && a[0] < best_x - EPS {
                best_x = a[0];
                best_vertex = Some(i);
                best_edge = None;
            }
        }

        // Strict upward edge crossing (ray exits CCW polygon from interior).
        if (a[1] <= m[1] && b[1] > m[1]) || (b[1] <= m[1] && a[1] > m[1]) {
            let x = a[0] + (m[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]);
            if x >= m[0] - EPS && x < best_x - EPS {
                // Only outward-facing (upward) edges are visible from inside.
                if b[1] > a[1] {
                    best_x = x;
                    best_edge = Some(i);
                    best_vertex = None;
                }
            }
        }
    }

    if let Some(v) = best_vertex {
        return Some(v);
    }

    let edge_i = best_edge?;
    let hit = [best_x, m[1]];
    let a_idx = edge_i;
    let b_idx = (edge_i + 1) % n;
    let a = poly[a_idx].1;
    let b = poly[b_idx].1;

    // Choose endpoint with larger x (guaranteed visible if no reflex vertex blocks the triangle).
    let mut p_idx = if a[0] > b[0] + EPS {
        a_idx
    } else if b[0] > a[0] + EPS {
        b_idx
    } else if (a[1] - m[1]).abs() <= (b[1] - m[1]).abs() {
        a_idx
    } else {
        b_idx
    };
    let p = poly[p_idx].1;

    // If `hit` sits exactly on endpoint `p`, pick the occurrence whose interior cone sees `m`.
    if same2(hit, p) {
        let p_best = (0..n)
            .filter(|&i| same2(poly[i].1, p))
            .find(|&i| in_cone(poly[(i + n - 1) % n].1, poly[i].1, poly[(i + 1) % n].1, m));
        if let Some(i) = p_best {
            return Some(i);
        }
        return Some(p_idx);
    }

    // Search for any reflex vertex inside triangle (m, hit, p) that minimizes angle to +x ray.
    use std::f64::consts::PI;

    let mut best_angle = f64::INFINITY;
    let mut best_dist2 = f64::INFINITY;
    let mut best_reflex: Option<usize> = None;

    for i in 0..n {
        let r = poly[i].1;
        if same2(r, m) || same2(r, p) {
            continue;
        }
        let prev = poly[(i + n - 1) % n].1;
        let next = poly[(i + 1) % n].1;
        // Must be a reflex vertex (interior angle > 180 deg).
        if orient(prev, r, next) >= -EPS {
            continue;
        }
        if !point_in_triangle_any(r, m, hit, p) {
            continue;
        }
        if !in_cone(prev, r, next, m) {
            continue;
        }
        let dx = r[0] - m[0];
        let dy = (r[1] - m[1]).abs();
        let angle = dy.atan2(dx).abs().min(PI);
        let d2 = dx * dx + dy * dy;
        if angle < best_angle - 1e-12 || ((angle - best_angle).abs() <= 1e-12 && d2 < best_dist2) {
            best_angle = angle;
            best_dist2 = d2;
            best_reflex = Some(i);
        }
    }

    if let Some(r_idx) = best_reflex {
        p_idx = r_idx;
    } else {
        // Resolve duplicate bridge vertices sharing position `p` by angular cone.
        let p_pos = poly[p_idx].1;
        if let Some(cone_idx) = (0..n)
            .filter(|&i| same2(poly[i].1, p_pos))
            .find(|&i| in_cone(poly[(i + n - 1) % n].1, poly[i].1, poly[(i + 1) % n].1, m))
        {
            p_idx = cone_idx;
        }
    }
    Some(p_idx)
}

/// True if vertex `i` in CCW polygon `poly` is a strict positive-area ear.
fn is_ear(poly: &[(usize, Vec2)], i: usize) -> bool {
    let n = poly.len();
    let prev = poly[(i + n - 1) % n].1;
    let cur = poly[i].1;
    let next = poly[(i + 1) % n].1;
    if orient(prev, cur, next) <= AREA_EPS {
        return false;
    }
    for (j, &(_, p)) in poly.iter().enumerate() {
        if j == (i + n - 1) % n || j == i || j == (i + 1) % n {
            continue;
        }
        // Skip duplicate bridge vertices sitting on the ear's own corners.
        if same2(p, prev) || same2(p, cur) || same2(p, next) {
            continue;
        }
        if point_in_triangle_any(p, prev, cur, next) {
            return false;
        }
    }
    true
}

/// Triangulates a simple outer polygon with zero or more disjoint inner holes into CCW triangle indices.
/// Vertex indices index `outer` (`0..outer.len()`), followed by each hole's vertices concatenated in order.
pub fn triangulate_with_holes(outer: &[Vec2], holes: &[Vec<Vec2>]) -> Result<Vec<[usize; 3]>, SohError> {
    let mut poly = clean_indexed(outer, 0);
    if poly.len() < 3 {
        return Err(SohError::new("can't triangulate outline: outer loop has fewer than 3 distinct points"));
    }
    let outer_area2 = signed_area2(&poly.iter().map(|p| p.1).collect::<Vec<_>>());
    if outer_area2.abs() <= AREA_EPS {
        return Err(SohError::new("can't triangulate outline: outer loop has no area"));
    }
    if outer_area2 < 0.0 {
        poly.reverse();
    }

    // Collect valid CW holes with global vertex indices, sorted by rightmost vertex X descending.
    let mut offset = outer.len();
    let mut ordered_holes: Vec<(f64, f64, usize, Vec<(usize, Vec2)>)> = Vec::with_capacity(holes.len());
    for (hi, h) in holes.iter().enumerate() {
        let mut h_idx = clean_indexed(h, offset);
        offset += h.len();
        if h_idx.len() < 3 {
            return Err(SohError::new(format!("can't triangulate outline: hole {} has fewer than 3 distinct points", hi + 1)));
        }
        let ha2 = signed_area2(&h_idx.iter().map(|p| p.1).collect::<Vec<_>>());
        if ha2.abs() <= AREA_EPS {
            return Err(SohError::new(format!("can't triangulate outline: hole {} has no area", hi + 1)));
        }
        if ha2 > 0.0 {
            h_idx.reverse();
        }
        let (m_pos, &(_, m)) = h_idx
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| a.1[0].total_cmp(&b.1[0]).then(a.1[1].total_cmp(&b.1[1])))
            .unwrap();
        ordered_holes.push((m[0], m[1], m_pos, h_idx));
    }
    ordered_holes.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.total_cmp(&a.1)));

    // Bridge-merge each hole into the outer CCW loop.
    for (_, _, m_pos, h_idx) in ordered_holes {
        let m = h_idx[m_pos].1;
        let Some(vis) = find_bridge_vertex(&poly, m) else {
            return Err(SohError::new("can't triangulate outline: couldn't connect a hole to the outer wall"));
        };
        let mut merged = Vec::with_capacity(poly.len() + h_idx.len() + 2);
        merged.extend_from_slice(&poly[..=vis]);
        merged.extend_from_slice(&h_idx[m_pos..]);
        merged.extend_from_slice(&h_idx[..=m_pos]);
        merged.extend_from_slice(&poly[vis..]);
        poly = merged;
    }

    // Ear clipping.
    let mut tris: Vec<[usize; 3]> = Vec::with_capacity(poly.len().saturating_sub(2));
    let mut guard = poly.len() * poly.len() + 64;
    while poly.len() > 3 {
        if guard == 0 {
            return Err(SohError::new("can't triangulate outline: ear clipping stalled"));
        }
        guard -= 1;

        let n = poly.len();
        if let Some(i) = (0..n).find(|&i| is_ear(&poly, i)) {
            let prev = poly[(i + n - 1) % n].0;
            let cur = poly[i].0;
            let next = poly[(i + 1) % n].0;
            tris.push([prev, cur, next]);
            poly.remove(i);
            continue;
        }

        // Remove degenerate spikes (a -> b -> a) or zero-area collinear vertices left by bridges.
        let mut removed = false;
        for i in 0..n {
            let prev = poly[(i + n - 1) % n].1;
            let cur = poly[i].1;
            let next = poly[(i + 1) % n].1;
            if same2(prev, next) || orient(prev, cur, next).abs() <= AREA_EPS {
                poly.remove(i);
                removed = true;
                break;
            }
        }
        if !removed {
            // Last-resort relaxation: clip the smallest-angle positive-area corner whose triangle contains no foreign point.
            if let Some(i) = (0..n).find(|&i| {
                let prev = poly[(i + n - 1) % n].1;
                let cur = poly[i].1;
                let next = poly[(i + 1) % n].1;
                orient(prev, cur, next) > 0.0
                    && !(0..n).any(|j| {
                        j != (i + n - 1) % n
                            && j != i
                            && j != (i + 1) % n
                            && !same2(poly[j].1, prev)
                            && !same2(poly[j].1, cur)
                            && !same2(poly[j].1, next)
                            && point_in_triangle_any(poly[j].1, prev, cur, next)
                    })
            }) {
                let prev = poly[(i + n - 1) % n].0;
                let cur = poly[i].0;
                let next = poly[(i + 1) % n].0;
                tris.push([prev, cur, next]);
                poly.remove(i);
            } else {
                return Err(SohError::new("can't triangulate outline: polygon with holes is degenerate or overlapping"));
            }
        }
    }
    if poly.len() == 3 && orient(poly[0].1, poly[1].1, poly[2].1) > AREA_EPS {
        tris.push([poly[0].0, poly[1].0, poly[2].0]);
    }
    Ok(tris)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    fn circle(cx: f64, cy: f64, r: f64, n: usize, cw: bool) -> Vec<Vec2> {
        (0..n)
            .map(|i| {
                let a = 2.0 * PI * (i as f64) / (n as f64);
                let a = if cw { -a } else { a };
                [cx + r * a.cos(), cy + r * a.sin()]
            })
            .collect()
    }

    fn total_tri_area(verts: &[Vec2], tris: &[[usize; 3]]) -> f64 {
        tris.iter()
            .map(|&[i, j, k]| {
                let o = orient(verts[i], verts[j], verts[k]);
                assert!(o > 0.0, "triangle [{i}, {j}, {k}] is not CCW (orient={o})");
                0.5 * o
            })
            .sum()
    }

    #[test]
    fn triangulates_square_with_circle_hole() {
        let outer = vec![[-5.0, -5.0], [5.0, -5.0], [5.0, 5.0], [-5.0, 5.0]];
        let hole = circle(0.0, 0.0, 2.0, 24, true);
        let tris = triangulate_with_holes(&outer, &[hole.clone()]).expect("triangulate");
        let mut verts = outer.clone();
        verts.extend_from_slice(&hole);
        let got = total_tri_area(&verts, &tris);
        let want = 0.5 * (signed_area2(&outer) + signed_area2(&hole));
        assert!((got - want).abs() < 1e-6, "got {got}, want {want}");
    }

    #[test]
    fn triangulates_square_with_two_holes() {
        let outer = vec![[-10.0, -5.0], [10.0, -5.0], [10.0, 5.0], [-10.0, 5.0]];
        let h1 = circle(-4.0, 0.0, 2.0, 16, true);
        let h2 = vec![[2.0, -2.0], [2.0, 2.0], [6.0, 2.0], [6.0, -2.0]]; // CW square
        let tris = triangulate_with_holes(&outer, &[h1.clone(), h2.clone()]).expect("triangulate");
        let mut verts = outer.clone();
        verts.extend_from_slice(&h1);
        verts.extend_from_slice(&h2);
        let got = total_tri_area(&verts, &tris);
        let want = 0.5 * (signed_area2(&outer) + signed_area2(&h1) + signed_area2(&h2));
        assert!((got - want).abs() < 1e-6, "got {got}, want {want}");
    }

    #[test]
    fn triangulates_concave_outer_with_two_holes() {
        // U-shaped / notched concave outer polygon (CCW).
        let outer = vec![
            [-10.0, -6.0],
            [10.0, -6.0],
            [10.0, 6.0],
            [3.0, 6.0],
            [3.0, 1.0],
            [-3.0, 1.0],
            [-3.0, 6.0],
            [-10.0, 6.0],
        ];
        let h1 = circle(-6.5, 0.0, 1.5, 14, true);
        let h2 = circle(6.5, 0.0, 1.5, 10, true);
        let tris = triangulate_with_holes(&outer, &[h1.clone(), h2.clone()]).expect("triangulate");
        let mut verts = outer.clone();
        verts.extend_from_slice(&h1);
        verts.extend_from_slice(&h2);
        let got = total_tri_area(&verts, &tris);
        let want = 0.5 * (signed_area2(&outer) + signed_area2(&h1) + signed_area2(&h2));
        assert!((got - want).abs() < 1e-6, "got {got}, want {want}");
    }

    #[test]
    fn inset_square_matches_exact_thickness() {
        let outer = vec![[-5.0, -4.0], [5.0, -4.0], [5.0, 4.0], [-5.0, 4.0]];
        let inner = inset_polygon(&outer, 1.0).expect("inset");
        let want = vec![[-4.0, -3.0], [4.0, -3.0], [4.0, 3.0], [-4.0, 3.0]];
        for (a, b) in inner.iter().zip(&want) {
            assert!((a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9, "{inner:?}");
        }
    }
}
