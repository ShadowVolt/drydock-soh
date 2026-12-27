// SPDX-License-Identifier: MIT
//! Bevel (see bevel.rs): corners: the patch that closes three strips at a corner of three faces, or fills the notch
//! where a chain turns at a corner of three faces, and the check for triangles turned over against their normals.
//! Nothing here is ported from the game. Units are feet.

// `!(a > b)` is as the original has it: true for a NaN.
#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::needless_range_loop)]

use crate::build::hull::arc::{arc_section, arc_tangents};
use crate::build::hull::bevel::common::{DEG, Joint, Plan, thin_at};
use crate::build::hull::bevel::cut::{corner_in, sliver_in};
use crate::build::hull::kernel::{Corner, Poly, faces_from_corners};
use crate::build::hull::refusal::{Caught, Stop, Thin, Turned};
use crate::geometry::normals::fallback_min_dot;
use crate::geometry::rasterise::{tri_collapsed, tri_normal};
use crate::js::jsmath::cos;
use crate::js::jsnum::{js_max, js_min, js_round};
use crate::mesh::Mesh;
use crate::planned::Makers;
use crate::vec3::{Vec2, Vec3, add, cross, distance, dot, length as len, newell, same_point, scale, sub, unit_recip as unit};
use std::collections::BTreeSet;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// A notch or a fan corner to close: the top face's new corner, and the foot from edges[0]'s strip's end to edges[1]'s.
#[derive(Clone)]
pub struct Notch<'a> {
    pub j: &'a Joint,
    pub top: Vec3,
    pub chain: Vec<Vec3>,
    pub foot: bool,
    pub even: bool,
    pub straight: bool,
    pub lit: bool,
}

/// The first triangle of `faces` turned over against one of its own corners' normals (more than 89 degrees from it, the line
/// the hull tools' outputs are held to; the game lights a corner from behind past 95, kernel.rs face_faults), as its middle;
/// None if none is.
pub fn fold_in(faces: &Mesh) -> Option<Vec3> {
    let (pos, nrm) = (faces.shape.pos.view(), faces.nrm.view());
    (0..faces.corners_len() as u32 / 3).find_map(|t| {
        let tri = pos.tri(t).map(|p| *p);
        if tri_collapsed(&tri) {
            return None;
        }
        let n = tri_normal(&tri);
        nrm.tri(t).iter().any(|c| !(dot(c, &n) >= fallback_min_dot())).then(|| scale(&add(&add(&tri[0], &tri[1]), &tri[2]), 1.0 / 3.0))
    })
}

/// A point of a patch: its place, its own normal where it has one, and its UV.
struct Pt {
    p: Vec3,
    n: Option<Vec3>,
    uv: Vec2,
}

/// The attributes and trailer a patch takes.
struct Owner<'a> {
    attr: &'a [u8],
    extra: Vec<u8>,
}

/// An edge's section at a vertex, and the strip's normal at a point of it.
pub type SectionAt<'a> = &'a dyn Fn(u32, usize) -> Vec<Vec3>;
pub type NormalAt<'a> = &'a dyn Fn(u32, usize, usize) -> Vec3;

struct Patches<'a> {
    plan: &'a Plan,
    steps: usize,
    round: bool,
    section: SectionAt<'a>,
    strip_normal: NormalAt<'a>,
    what: &'a str,
    pts: Vec<Pt>,
}

impl<'a> Patches<'a> {
    fn point(&mut self, p: Vec3, n: Option<Vec3>) -> usize {
        self.pts.push(Pt { p, n, uv: [0.0; 2] });
        self.pts.len() - 1
    }

    /// Edge ei's section at v, with the strip's normals there.
    fn on_section(&mut self, ei: usize, v: u32) -> Vec<usize> {
        let e = &self.plan.edges[ei];
        let ps = (self.section)(v, ei);
        (0..=self.steps)
            .map(|k| {
                let n = self.round.then(|| {
                    if k == 0 || k == self.steps {
                        corner_in(&self.plan.m, &self.plan.regions[if k == 0 { e.r1 } else { e.r2 }].tris, &ps[k], None).normal
                    } else {
                        (self.strip_normal)(v, ei, k)
                    }
                });
                self.point(ps[k], n)
            })
            .collect()
    }

    /// The trailer and attributes a patch at joint j takes: those of the strip of its lowest-numbered edge at this corner (its
    /// face's at the section the strip ends on here, as the strip's own end there takes on a span).
    fn owner(&self, j: &Joint) -> Owner<'a> {
        let ei = j.edges.iter().copied().min().unwrap_or(0);
        let e = &self.plan.edges[ei];
        Owner { attr: &self.plan.m.tris[e.t1 as usize].attr, extra: corner_in(&self.plan.m, &self.plan.regions[e.r1].tris, &(self.section)(j.v, ei)[0], None).extra }
    }

    fn out_of(&self, j: &Joint) -> Vec3 {
        j.edges.iter().map(|i| &self.plan.edges[*i]).fold([0.0; 3], |s, e| add(&s, &add(&self.plan.regions[e.r1].n, &self.plan.regions[e.r2].n)))
    }

    /// Whether edge ei's strip runs its end section at v from its first point to its last, as a patch beside it then mustn't.
    fn runs_on(&self, ei: usize, v: u32) -> bool {
        let e = &self.plan.edges[ei];
        let ps = (self.section)(v, ei);
        let out = add(&self.plan.regions[e.r1].n, &self.plan.regions[e.r2].n);
        (dot(&cross(&sub(&ps[self.steps], &ps[0]), &e.u), &out) >= 0.0) == (v == e.a)
    }

    /// Triangles of points as faces, each turned to face `out`, normals filled in where missing (or flat for a chamfer). `turn`,
    /// where given: whether they must be turned about to run on from the strips beside them; if one that faces out then doesn't,
    /// the patch hangs back over a strip.
    fn faces_of(&self, tris: &[[usize; 3]], j: &Joint, even: bool, lit: bool, turn: Option<bool>) -> Result<Arc<Mesh>, Stop> {
        let (out, own) = (self.out_of(j), self.owner(j));
        let at = |t: &[usize; 3]| t.map(|i| self.pts[i].p);
        let back = |t: &[usize; 3]| dot(&newell(&at(t)), &out) < 0.0;
        // `even`: the patch must lie evenly, every triangle facing the same way round as the rest (they are given wound alike)
        // and none more than 80 degrees from a strip's normal at its corners; a patch that folds is too thin there.
        if even {
            if let Some(t) = tris.iter().find(|t| back(t) != back(&tris[0])) {
                return Err(thin_at(self.pts[t[0]].p));
            }
        }
        if let Some(t) = turn.and_then(|turn| tris.iter().find(|t| back(t) != turn)) {
            let p = scale(&at(t).iter().fold([0.0; 3], |s, p| add(&s, p)), 1.0 / 3.0);
            return Err(Caught::Thin(Thin { p, plan: None, fold: true, folds: vec![], turned: Some(Turned::Under), cut: false }).into());
        }
        let turned: Vec<[usize; 3]> = tris.iter().map(|t| if back(t) { [t[2], t[1], t[0]] } else { *t }).collect();
        // Each point's triangles' normals summed (area-weighted); a point whose own normal is more than 80 degrees from one of
        // its triangles (where a notch twists between faces that meet steeply) takes their mean instead.
        let mut sums = vec![[0.0; 3]; self.pts.len()];
        let mut off = vec![false; self.pts.len()];
        let steep = cos(80.0 * DEG);
        for t in &turned {
            let [a, b, c] = at(t);
            let n = cross(&sub(&b, &a), &sub(&c, &a));
            for &x in t {
                sums[x] = add(&sums[x], &n);
                if self.pts[x].n.is_some_and(|xn| !(dot(&xn, &n) >= steep * len(&n))) && !off[x] {
                    if even {
                        // The first found; nothing before the end of this loop refuses otherwise.
                        return Err(thin_at(self.pts[x].p));
                    }
                    off[x] = true;
                }
            }
        }
        let mut polys: Vec<Poly> = vec![];
        for t in &turned {
            let flat = unit(&newell(&at(t)));
            let corners: Vec<Corner> = t
                .iter()
                .map(|&x| {
                    let p = &self.pts[x];
                    let normal = if self.round { p.n.filter(|_| !off[x]).unwrap_or_else(|| unit(&sums[x])) } else { flat };
                    Corner { pos: p.p, uv: p.uv.map(|x| f64::from(x as f32)), normal, extra: own.extra.clone() }
                })
                .collect();
            let first = corners[0].pos;
            polys.push(Poly { corners, attr: own.attr.to_vec() });
            let made = faces_from_corners(&polys[polys.len() - 1..], self.what).map_err(|_| thin_at(first))?;
            if let Some(p) = sliver_in(&made) {
                return Err(thin_at(p));
            }
        }
        let faces = faces_from_corners(&polys, self.what)?;
        match fold_in(&faces).filter(|_| lit) {
            Some(p) => Err(Caught::Thin(Thin { p, plan: None, fold: true, folds: vec![], turned: Some(Turned::Patch), cut: false }).into()),
            None => Ok(faces),
        }
    }

    /// The patch with corner s1[0] (= s2[0]) whose sides are s1 and s2 (steps + 1 points each) and `last`: rows of arcs between
    /// s1[i] and s2[i] in `count(i)` segments, then `last` as the last row. A row of one more point than the one above is joined
    /// as a triangular grid; any other (a notch's rows, and its last, the two points on the plain edge) by zipping the two rows
    /// along, taking the shorter diagonal each step.
    fn grid(&mut self, s1: &[usize], s2: &[usize], last: Vec<usize>, count: &dyn Fn(usize) -> f64, straight: bool) -> Result<Vec<[usize; 3]>, Stop> {
        let steps = self.steps;
        let mut rows: Vec<Vec<usize>> = vec![vec![s1[0]]];
        for i in 1..steps {
            let (l, r) = (s1[i], s2[i]);
            let ((lp, ln), (rp, rn)) = ((self.pts[l].p, self.pts[l].n), (self.pts[r].p, self.pts[r].n));
            let n = count(i);
            let mut row = vec![l];
            if straight {
                // Rows straight across, lit by their own triangles: a ruled patch, which can't bulge past its foot.
                for k in 1..n as usize {
                    row.push(self.point(add(&lp, &scale(&sub(&rp, &lp), k as f64 / n)), None));
                }
            } else {
                let leave = |from: &Vec3, n: Option<Vec3>, to: &Vec3| {
                    let c = sub(to, from);
                    n.map_or(c, |n| sub(&c, &scale(&n, dot(&c, &n))))
                };
                let (dl, dr) = (leave(&lp, ln, &rp), leave(&rp, rn, &lp));
                let ps = arc_section(&lp, &dl, &rp, &dr, n, Some(self.what))?;
                // Lit by the arc's own surface, as a strip is: its tangent crossed with the axis it turns about (square to both
                // ends' normals; on a box corner the row is a great circle of the corner sphere, and this is the sphere's normal).
                let mut ns: Vec<Option<Vec3>> = vec![None; ps.len()];
                if let (Some(ln), Some(rn)) = (ln, rn) {
                    let axis = cross(&ln, &rn);
                    if len(&axis) > 1e-9 {
                        let ax = unit(&axis);
                        let out = add(&ln, &rn);
                        ns = arc_tangents(&lp, &dl, &rp, &dr, n, Some(self.what))?
                            .iter()
                            .map(|t| {
                                let c = unit(&cross(t, &ax));
                                Some(if dot(&c, &out) >= 0.0 { c } else { scale(&c, -1.0) })
                            })
                            .collect();
                    }
                }
                for k in 1..ps.len() - 1 {
                    row.push(self.point(ps[k], ns[k]));
                }
            }
            row.push(r);
            rows.push(row);
        }
        rows.push(last);
        for (i, row) in rows.iter().enumerate() {
            for (k, x) in row.iter().enumerate() {
                self.pts[*x].uv = [if row.len() > 1 { k as f64 / (row.len() - 1) as f64 } else { 0.0 }, i as f64 / steps as f64];
            }
        }
        let mut tris = vec![];
        for r in rows.windows(2) {
            let (a, b) = (&r[0], &r[1]);
            if b.len() == a.len() + 1 {
                tris.extend((0..a.len()).map(|k| [a[k], b[k], b[k + 1]]));
                tris.extend((0..a.len() - 1).map(|k| [a[k], b[k + 1], a[k + 1]]));
                continue;
            }
            let (mut x, mut y) = (0, 0);
            let far = |p: usize, q: usize| distance(&self.pts[p].p, &self.pts[q].p);
            while x + 1 < a.len() || y + 1 < b.len() {
                if x + 1 >= a.len() || (y + 1 < b.len() && far(a[x], b[y + 1]) <= far(a[x + 1], b[y])) {
                    tris.push([a[x], b[y], b[y + 1]]);
                    y += 1;
                } else {
                    tris.push([a[x], b[y], a[x + 1]]);
                    x += 1;
                }
            }
        }
        Ok(tris)
    }
}

/// A corner of three faces A, B, C (by region number) is closed by the triangular grid of S rows whose sides are the
/// three strips' end sections: row 0 is A's new corner, row i (0 < i < S) runs from point i of the section from A to B
/// to point i of the section from A to C, its points arc_section's between those two, leaving each along the surface
/// there (the chord made square to the strip's normal at that end), and row S is the section from B to C itself, so the
/// patch meets every strip's end exactly. A chamfer's is one flat triangle. On a box corner each row is a great circle
/// of the corner sphere.
///
/// A notch is closed by the patch between the two strips' end sections, from the top face's new corner down to its
/// foot (`chain`): the two points on the plain edge, or at a fan corner the points on its plain edges, with any corner
/// the plain faces' cuts have between them. Its rows run across from one section to the other, arcs as above or, for
/// `straight`, straight lines; the last row is the foot. With `foot`, the strips share their end section but for its
/// last point, and the patch is a fan from the point before it over the chain. With `even`, a patch that folds is a
/// Thin refusal too (faces_of); with `lit`, so is one with a triangle turned over against a corner's normal (fold_in),
/// and with `lit_corners` so is a three-edge corner's patch.
///
/// Points on a section take the strip's normal there (the faces' own at its ends), and points inside a round patch's
/// row the arc's own surface normal (its tangent crossed with the axis it turns about), unless that is more than 80
/// degrees from one of their triangles; those, a row whose ends face alike, and a notch's two points on the plain edge
/// take the mean of their triangles' normals. A chamfer's patch is lit flat. A patch takes the attributes and trailer of
/// the strip of its lowest-numbered edge, and its own UV (row and place in it over S), as a strip does, so it mixes no
/// face's map with another's. A Thin refusal where it has a sliver.
/// export function corner_patches(
/// plan: Plan,
/// S: number,
/// round: boolean,
/// section: (v: number, ei: number) => Vec3[],
#[allow(clippy::too_many_arguments)]
pub fn corner_patches(plan: &Plan, steps: usize, round: bool, section: SectionAt<'_>, strip_normal: NormalAt<'_>, corners: &[&Joint], notches: &[Notch<'_>], what: &str, lit_corners: bool) -> Result<Vec<Arc<Mesh>>, Stop> {
    let mut out = vec![];
    for j in corners {
        let mut w = Patches { plan, steps, round, section, strip_normal, what, pts: vec![] };
        let rs: Vec<usize> = j.edges.iter().flat_map(|i| [plan.edges[*i].r1, plan.edges[*i].r2]).collect::<BTreeSet<_>>().into_iter().collect();
        // The section from region x's new corner to region y's.
        let mut side = |x: usize, y: usize| -> Vec<usize> {
            let ei = j.edges.iter().copied().find(|i| plan.edges[*i].beside(x) && plan.edges[*i].beside(y)).unwrap_or(j.edges[0]);
            let mut pts = w.on_section(ei, j.v);
            if plan.edges[ei].r1 != x {
                pts.reverse();
            }
            pts
        };
        let (ab, ac, bc) = (side(rs[0], rs[1]), side(rs[0], rs[2]), side(rs[1], rs[2]));
        let tris = w.grid(&ab, &ac, bc, &|i| i as f64, false)?;
        out.push(w.faces_of(&tris, j, false, lit_corners, None)?);
    }
    for nt in notches {
        let mut w = Patches { plan, steps, round, section, strip_normal, what, pts: vec![] };
        // Edge x's section from the top corner down to the plain edge.
        let mut down = |x: usize| -> Vec<usize> {
            let mut pts = w.on_section(x, nt.j.v);
            if !same_point(&w.pts[pts[0]].p, &nt.top) {
                pts.reverse();
            }
            pts
        };
        let (se, sf) = (down(nt.j.edges[0]), down(nt.j.edges[1]));
        // Its triangles are given running down the first edge's section, from the top corner.
        let (first, v) = (nt.j.edges[0], nt.j.v);
        let turn = Some(w.runs_on(first, v) == same_point(&(section)(v, first)[0], &nt.top));
        // The two points on the plain edge are lit by the patch's own triangles there: a triangle holding both sits between the
        // two faces of the plain edge, so neither face's normal need suit it.
        let qs: Vec<usize> = nt.chain.iter().map(|p| w.point(*p, None)).collect();
        if nt.foot {
            // The strips share their end section but for its last point: a fan from the point before it over the chain.
            let apex = se[steps - 1];
            w.pts[apex].uv = [0.5, (steps as f64 - 1.0) / steps as f64];
            for (k, q) in qs.iter().enumerate() {
                w.pts[*q].uv = [if qs.len() > 1 { k as f64 / (qs.len() - 1) as f64 } else { 0.0 }, 1.0];
            }
            let tris: Vec<[usize; 3]> = qs.windows(2).map(|q| [apex, q[0], q[1]]).collect();
            out.push(w.faces_of(&tris, nt.j, false, nt.lit, turn)?);
            continue;
        }
        // A notch is narrow at both ends (a point at the top, the gap on the plain edge at the foot), so each row takes about as
        // many segments as its length holds of the sections' own, at least one and at most its number.
        let ps = |s: &[usize]| s.iter().map(|i| w.pts[*i].p).collect::<Vec<Vec3>>();
        let (pe, pf) = (ps(&se), ps(&sf));
        let long = |s: &[Vec3]| s.windows(2).fold(0.0, |t, p| t + distance(&p[1], &p[0]));
        let step = (long(&pe) + long(&pf)) / (2.0 * steps as f64);
        let count = |i: usize| js_max(1.0, js_min(i as f64, js_round(distance(&pe[i], &pf[i]) / step)));
        let tris = w.grid(&se, &sf, qs, &count, nt.straight)?;
        out.push(w.faces_of(&tris, nt.j, nt.even, nt.lit, turn)?);
    }
    Ok(out)
}
