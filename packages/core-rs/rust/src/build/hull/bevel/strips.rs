// SPDX-License-Identifier: MIT
//! Bevel (see bevel.rs): building at one width: the strips swept along each span, their ends at lone ends, chains,
//! notches and fan corners, and every face beside them cut back (build).
//! Nothing here is ported from the game. Units are feet.

// `!(a > b)` is as the original has it: true for a NaN.
#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::needless_range_loop)]

use crate::build::hull::arc::{arc_section, arc_tangents};
use crate::build::hull::bevel::common::{DEG, Edge, FanKind, FanState, FlatCut, Joint, JointCap, Plan, PosKey, Sector, as_thin, flat_of, into_loop, next_in_loops, pair_key, pos_key, thin_at, thin_cut, too_wide, turned};
use crate::build::hull::bevel::corners::{Notch, corner_patches, fold_in, ring_patch};
use crate::build::hull::bevel::cut::{CutPatchResult, OUTSIDE_W, Outline, OutlineAdded, Patch, PatchBy, agrees, corner_in, cut_patch, flat_at, flat_cut, foot_on, in_or_on, keys_of, orient2, patches_of, reaches, segments_meet, sliver_in};
use crate::build::hull::frames::point_text as at;
use crate::build::hull::kernel::{Corner, HullMesh, MeshTri, NEW_FACE, NewGroups, Poly, center, corner_of, faces_from_corners, inside2, lerp_corner, plane_axes, planar_uv};
use crate::build::hull::refusal::{Caught, Stop, Thin, Turned};
use crate::build::hull::surface_walk::{by_number, key_of};
use crate::build::hull::thin::FlatFaces;
use crate::build::shapes::MIN_EDGE_FT;
use crate::checks::diagnostics_shape::{SLIVER_ALTITUDE_FT, is_sliver};
use crate::format::errors::SohError;
use crate::geometry::rasterise::{FUZZ, tri_collapsed, tri_normal};
use crate::js::jsmath::cos;
use crate::js::jsnum::{js_max, js_min};
use crate::js::map::JsMap;
use crate::mesh::Mesh;
use crate::planned::Makers;
use crate::vec3::{Vec2, Vec3, add, cross, distance, dot, length as len, mid, newell, scale, sub, unit_recip as unit};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// this apart (twice the sliver line's 3 mm), so no point moves 3 mm or more off its face, and where no triangle moved
/// tilts more than FAN_TILT_DEG.
///.
/// const FAN_MERGE_FT = 2 * SLIVER_ALTITUDE_FT;
///
///
const FAN_MERGE_FT: f64 = 2.0 * SLIVER_ALTITUDE_FT;

/// Where a notch's patch would hang back over a strip, the two strips share a point halfway between their own ends, but at most
/// MOST_SHARED times as far from the corner as the nearer one. The strip whose own end is the farther gets narrower towards the
/// corner there: that is told from TOLD_UNDER of the width down, and under LEAST_SHARED of it the corner is refused.
const MOST_SHARED: f64 = 1.5;
const TOLD_UNDER: f64 = 0.95;
const LEAST_SHARED: f64 = 0.25;

///.
/// const FAN_TILT_DEG = 5;
///
///
const FAN_TILT_DEG: f64 = 5.0;

/// the hint names a width that builds within the cap, so the range of widths offered is narrower than the faces allow.
///.
/// const GROW_RINGS = 3;
///
///
const GROW_RINGS: usize = 3;

/// One quad of a span's strip (between its points k and k + 1 across), with what cutting it into sections needs: its corners
/// A[k], A[k + 1], B[k + 1], B[k] (before any turning round, `rev`), the points of the sections inside the span on its sides
/// (lo: k, hi: k + 1), at the strip's first side and at its last, whether each side is the strip's edge on a face, and the
/// strip's four corners.
struct SpanQuad {
    quad: [Corner; 4],
    rev: bool,
    lo: Vec<Vec3>,
    hi: Vec<Vec3>,
    outer_lo: bool,
    outer_hi: bool,
    mid0: Vec<Vec3>,
    mid_s: Vec<Vec3>,
    a: [Vec3; 2],
    b: [Vec3; 2],
}

/// New corners lying inside a segment of the cut (where it crosses a UV seam), by the segment's two ends.
type OnCut = HashMap<(PosKey, PosKey), Vec<Vec3>>;

fn extra_on<'a>(on: &'a OnCut, a: &Vec3, b: &Vec3) -> &'a [Vec3] {
    on.get(&pair_key(a, b)).map_or(&[], |l| l)
}

/// A span's strip quad cut into sections at the corners inside the span, each with the trailer of the face beside its own
/// middle (so glow changes where the faces' does, whatever order the span's edges were given in; `glow_at`); UV and normal mixed
/// along the quad as before. It is cut only at a corner where a face beside the span has a seam (the cut crosses it there, so
/// the face has a new corner on the strip's side), and only where the section's point lies inside the quad's side (an end
/// section on a mitre plane may reach past it); elsewhere the quad stays whole, as a span without seams does. A side on a face
/// gets a section's point only where the face has that corner, so no T-junction; inside the strip both sides do. Where only one
/// side has it, the section runs on to the next point on both sides and its polygon is triangulated (flat_cut), its trailer
/// that of its own middle.
fn span_faces(q: &SpanQuad, attr: &[u8], glow_at: &dyn Fn(&Vec3) -> Vec<u8>, on: &OnCut, thin_too: bool, what: &str) -> Result<Vec<Arc<Mesh>>, Stop> {
    #[derive(Clone, Copy)]
    struct Node {
        t: f64,
        pos: Vec3,
        j: Option<usize>,
    }
    let [a0, a1, b1, b0] = &q.quad;
    let n = q.mid0.len();
    let seam_at = |s: usize, p: &Vec3| extra_on(on, &q.a[s], &q.b[s]).iter().any(|x| distance(x, p) <= FUZZ);
    let active: Vec<bool> = (0..n).map(|j| seam_at(0, &q.mid0[j]) || seam_at(1, &q.mid_s[j])).collect();
    let side = |from: &Corner, to: &Corner, mids: &[Vec3], outer: bool| -> Vec<Node> {
        let d = sub(&to.pos, &from.pos);
        let t_of = |p: &Vec3| dot(&sub(p, &from.pos), &d) / dot(&d, &d);
        let more = if outer { extra_on(on, &from.pos, &to.pos) } else { &[] };
        let mut used = vec![false; more.len()];
        let mut out: Vec<Node> = vec![];
        for (j, p) in mids.iter().enumerate().filter(|(j, _)| active[*j]) {
            if !outer {
                let t = t_of(p);
                if t * len(&d) >= MIN_EDGE_FT && (1.0 - t) * len(&d) >= MIN_EDGE_FT {
                    out.push(Node { t, pos: *p, j: Some(j) });
                }
            } else if let Some(h) = more.iter().position(|x| distance(x, p) <= FUZZ) {
                used[h] = true;
                out.push(Node { t: t_of(&more[h]), pos: more[h], j: Some(j) });
            }
        }
        out.extend(more.iter().zip(&used).filter(|x| !x.1).map(|(x, _)| Node { t: t_of(x), pos: *x, j: None }));
        out.sort_by(|a, b| by_number(a.t, b.t));
        out
    };
    let lo = side(a0, b0, &q.lo, q.outer_lo);
    let hi = side(a1, b1, &q.hi, q.outer_hi);
    let find = |l: &[Node], j: usize| l.iter().copied().find(|x| x.j == Some(j));
    // Each rung's node on both sides.
    let rungs: Vec<(usize, Node, Node)> = (0..n).filter_map(|j| Some((j, find(&lo, j)?, find(&hi, j)?))).collect();
    let node = |from: &Corner, to: &Corner, n: &Node| Corner { pos: n.pos, ..lerp_corner(from, to, n.t) };
    let mut faces = vec![];
    // Sections from one rung (or the span's start) to the next (or its end).
    for s in 0..=rungs.len() {
        let start = s.checked_sub(1).map(|s| &rungs[s]);
        let end = rungs.get(s);
        let within = |l: &[Node], x: Option<&Node>, y: Option<&Node>| -> Vec<Node> { l.iter().copied().filter(|n| n.t > x.map_or(0.0, |x| x.t) && n.t < y.map_or(1.0, |y| y.t)).collect() };
        let lo_in = within(&lo, start.map(|r| &r.1), end.map(|r| &r.1));
        let hi_in = within(&hi, start.map(|r| &r.2), end.map(|r| &r.2));
        let mut cs = vec![start.map_or_else(|| a0.clone(), |r| node(a0, b0, &r.1)), start.map_or_else(|| a1.clone(), |r| node(a1, b1, &r.2))];
        cs.extend(hi_in.iter().map(|n| node(a1, b1, n)));
        cs.push(end.map_or_else(|| b1.clone(), |r| node(a1, b1, &r.2)));
        cs.push(end.map_or_else(|| b0.clone(), |r| node(a0, b0, &r.1)));
        cs.extend(lo_in.iter().rev().map(|n| node(a0, b0, n)));
        let p0 = start.map_or(q.a[0], |r| q.mid0[r.0]);
        let p1 = end.map_or(q.b[0], |r| q.mid0[r.0]);
        let glow = glow_at(&mid(&p0, &p1));
        cs.iter_mut().for_each(|c| c.extra.clone_from(&glow));
        if q.rev {
            cs.reverse();
        }
        let poly = Poly { corners: cs, attr: attr.to_vec() };
        faces.push(if poly.corners.len() == 4 { faces_from_corners(&[poly], what)? } else { flat_cut(&poly, thin_too, what)? });
    }
    Ok(faces)
}

/// Point p, in soft region r's own plane, moved along that plane's normal onto the triangle of the region it lies over (the one
/// it is furthest inside); p itself in a flat region, or over none of its triangles.
fn on_surface(plan: &Plan, r: usize, p: Vec3) -> Vec3 {
    let reg = &plan.regions[r];
    if !reg.soft {
        return p;
    }
    let q = flat_of(reg, &p);
    let mut best: Option<([u32; 3], f64)> = None;
    for ti in &reg.tris {
        let v = plan.m.tris[*ti as usize].v;
        let [a, b, c] = v.map(|v| flat_at(&plan.m, reg, v));
        let area = orient2(&a, &b, &c);
        if area == 0.0 {
            continue;
        }
        let score = js_min(js_min(orient2(&q, &b, &c) / area, orient2(&a, &q, &c) / area), orient2(&a, &b, &q) / area);
        if best.is_none_or(|b| score > b.1) {
            best = Some((v, score));
        }
    }
    let Some((v, _)) = best.filter(|b| b.1 >= -OUTSIDE_W) else { return p };
    let [a, b, c] = v.map(|v| plan.pos(v));
    let n = cross(&sub(b, a), &sub(c, a));
    add(&p, &scale(&reg.n, dot(&sub(a, &p), &n) / dot(&reg.n, &n)))
}

/// A bevel built: the mesh, and the narrowest its strips get, with the place, where that is less than the width asked for.
pub struct Built {
    pub mesh: HullMesh,
    pub least: Option<(f64, Vec3)>,
}

/// The bevel at one width and segment count. Where it leaves
/// a piece too thin and has a fan corner whose patch could instead be closed onto one point (build_once), it is built again that
/// way; if that fails too, the first refusal stands. `way` is how flat faces are cut back; where that may leave
/// thin triangles, the result is refused where one of those is at fault by the face it lies in (hull/thin.rs).
pub fn build(plan: &Plan, width: f64, steps: usize, round: bool, what: &str, way: FlatCut) -> Result<Built, Stop> {
    let mut state = FanState::default();
    // A try that leaves a strip or patch triangle turned over at fan corners is made again without the patch shape used at each,
    // so the next shape, the merge or the refusal takes over there. Each round rules out a shape at a corner, so there are at
    // most three for a corner, and as a rule every corner that folds is found in one.
    let attempt = |state: &mut FanState, merge: bool| loop {
        let e = match Once::new(plan, width, steps, round, way, what).run(merge, state) {
            Err(e) => as_thin(e)?,
            Ok(mesh) => return Ok(Built { mesh, least: state.least }),
        };
        let mut fresh = false;
        for &(v, kind) in &e.folds {
            fresh |= kind != FanKind::Merge && state.banned.insert((v, kind));
        }
        if !fresh {
            return Err(Caught::Thin(e).into());
        }
    };
    let mut e = match attempt(&mut state, false) {
        Err(e) => as_thin(e)?,
        made => return made,
    };
    if !state.mergeable {
        return Err(Caught::Thin(e).into());
    }
    attempt(&mut state, true).map_err(|e2| match e2 {
        Stop::Caught(c) if matches!(*c, Caught::Thin(_) | Caught::TooWide { .. }) => {
            e.cut |= matches!(*c, Caught::Thin(Thin { cut: true, .. }));
            Caught::Thin(e).into()
        }
        e2 => e2,
    })
}

/// A chain corner whose strips end apart on the plain edge: the face between the edges' new corner, each strip's point on the
/// plain edge, and the face (into) whose own point is nearer the corner, which takes the other (far) too. Points by number.
struct Apart {
    top: usize,
    qe: usize,
    qf: usize,
    into: usize,
    far: usize,
}

/// A fan corner (plain faces between the two edges' faces) closed by a patch: the top face's new corner and the chain of points
/// on the plain edges, from edges[0]'s strip's end to edges[1]'s, that the patch's foot runs along.
struct FanPatch {
    top: usize,
    chain: Vec<usize>,
    kind: FanKind,
}

/// Strip and patch triangles turned over, and where the first is.
#[derive(Default)]
struct Folds {
    at: Option<(Vec3, bool)>,
    list: Vec<(u32, FanKind)>,
}

impl Folds {
    fn refuse(&mut self) -> Result<(), Stop> {
        let Some((p, patch)) = self.at else { return Ok(()) };
        Err(Caught::Thin(Thin { p, plan: None, fold: false, folds: std::mem::take(&mut self.list), turned: Some(if patch { Turned::Patch } else { Turned::Strip }), cut: false }).into())
    }
}

struct StripQuad {
    corners: Vec<Corner>,
    faces: Arc<Mesh>,
    span: Option<SpanQuad>,
    e: usize,
}

/// shape is tried, so the next takes over; the strips' and the finished patch's once made, as a Thin that names the
/// corners and the shapes used (`folds`), for build to try again without them.
/// function build_once(plan: Plan, width: number, segments: number, round: boolean, what: string, trial: boolean, mergeFans: boolean, state: FanState): HullMesh | None {
/// const { m, edges, regions, joints } = plan;
/// const S = segments;
/// // Each edge's profile, from the point `width` into r1 (k = 0) to the one into r2 (k = S), as offsets from a point
/// // on the edge, with the strip's own normal at each.
/// const profiles = edges.map((e) => {
struct Once<'a> {
    plan: &'a Plan,
    width: f64,
    steps: usize,
    round: bool,
    way: FlatCut,
    /// Whether a face was cut by its outline, or a cap is thin at its tips, so a thin triangle may be left in it.
    outlined: Cell<bool>,
    what: &'a str,
    /// Each edge's profile, from the point `width` into r1 to the one into r2, as offsets from a point on the edge, with the
    /// strip's own normal at each.
    profiles: Vec<(Vec<Vec3>, Vec<Vec3>)>,
    /// The sections' points. Strips, faces and patches that share one hold its number, so one that comes to rest on a corner
    /// moves for all of them.
    pts: Vec<Vec3>,
    /// Each edge's end sections, by vertex and edge, oriented as its profile; at a chain both edges share the points.
    sections: HashMap<(u32, usize), Vec<usize>>,
    /// For a chain, whether the second edge's profile runs the other way round from the first's.
    flipped: HashMap<u32, bool>,
    notches: JsMap<u32, Apart>,
    fans: JsMap<u32, FanPatch>,
    /// The corners of more edges (Joint::ring): between each two of them the new corner of their face, or the points on the plain edges.
    rings: Vec<(u32, Vec<Vec<usize>>)>,
    /// How each fan corner was closed.
    fan_kind: HashMap<u32, FanKind>,
    /// Points to be moved where a fan corner's strips end on one point (each with that point), once every face is made.
    moves: Vec<[usize; 2]>,
    /// At a fan corner, what each plain face between the two edges' faces takes for the corner, by vertex and region: the plain
    /// edge's next corner on the side of the first, and the two points on its plain edges, or the corner itself, to be moved.
    fan_points: HashMap<(u32, usize), (u32, Vec<usize>)>,
}

impl<'a> Once<'a> {
    fn new(plan: &'a Plan, width: f64, steps: usize, round: bool, way: FlatCut, what: &'a str) -> Self {
        Once { plan, width, steps, round, way, outlined: Cell::new(false), what, profiles: vec![], pts: vec![], sections: HashMap::new(), flipped: HashMap::new(), notches: JsMap::new(), fans: JsMap::new(), rings: vec![], fan_kind: HashMap::new(), moves: vec![], fan_points: HashMap::new() }
    }

    fn put(&mut self, p: Vec3) -> usize {
        self.pts.push(p);
        self.pts.len() - 1
    }

    fn places(&self, ids: &[usize]) -> Vec<Vec3> {
        ids.iter().map(|i| self.pts[*i]).collect()
    }

    fn profile(&self, e: &Edge) -> Result<(Vec<Vec3>, Vec<Vec3>), SohError> {
        let (pa, pb) = (scale(&e.i1, self.width), scale(&e.i2, self.width));
        let out = add(&self.plan.regions[e.r1].n, &self.plan.regions[e.r2].n);
        let facing = |n: Vec3| if dot(&n, &out) >= 0.0 { n } else { scale(&n, -1.0) };
        if !self.round {
            return Ok((vec![pa, pb], vec![facing(unit(&cross(&sub(&pb, &pa), &e.u)))]));
        }
        let (da, db, s) = (scale(&e.i1, -1.0), scale(&e.i2, -1.0), self.steps as f64);
        let q = arc_section(&pa, &da, &pb, &db, s, Some(self.what))?;
        let n = arc_tangents(&pa, &da, &pb, &db, s, Some(self.what))?.iter().map(|t| facing(unit(&cross(t, &e.u)))).collect();
        Ok((q, n))
    }

    /// Edge ei's profile at v swept along it to the plane through v with normal `plane`.
    fn project(&self, ei: usize, v: u32, plane: &Vec3) -> Vec<Vec3> {
        let u = &self.plan.edges[ei].u;
        let du = dot(u, plane);
        self.profiles[ei].0.iter().map(|q| add(self.plan.pos(v), &sub(q, &scale(u, dot(q, plane) / du)))).collect()
    }

    /// Edge ei's end section at v between its border points pa (in r1) and pb (in r2), those very points at its ends: on the
    /// plane through both whose normal is nearest the edge's direction. The refusal can't be met by the joints that call it,
    /// short of faces folded flat onto each other.
    fn end_section(&mut self, ei: usize, v: u32, pa: usize, pb: usize) -> Result<Vec<usize>, SohError> {
        let u = self.plan.edges[ei].u;
        let (o, d) = (self.pts[pa], sub(&self.pts[pb], &self.pts[pa]));
        let n = sub(&u, &scale(&d, dot(&u, &d) / dot(&d, &d)));
        if !(dot(&unit(&n), &u).abs() > 1e-6) {
            return Err(SohError::new(format!("{}: the strips at {} can't end there, as the end would run along the edge; leave one of the edges out", self.what, at(self.plan.pos(v)))));
        }
        let du = dot(&u, &n);
        let mut out = vec![pa];
        for k in 1..self.steps {
            let p = add(self.plan.pos(v), &self.profiles[ei].0[k]);
            out.push(self.put(add(&p, &scale(&u, dot(&sub(&o, &p), &n) / du))));
        }
        out.push(pb);
        Ok(out)
    }

    /// Region r's new corner at v, where the cut lines of e and f, both beside it, meet.
    fn meet(&mut self, v: u32, r: usize, e: &Edge, f: &Edge) -> usize {
        let (ae, af) = (e.away(v), f.away(v));
        let p = add(self.plan.pos(v), &add(&scale(&ae, self.width / dot(&ae, &f.into(r))), &scale(&af, self.width / dot(&af, &e.into(r)))));
        self.put(on_surface(self.plan, r, p))
    }

    /// Edge x's end section at v from the top face's new corner down to point q on the plain side.
    fn down(&mut self, x: usize, v: u32, top: usize, top_pt: usize, q: usize) -> Result<Vec<usize>, SohError> {
        if self.plan.edges[x].r1 == top {
            return self.end_section(x, v, top_pt, q);
        }
        let mut s = self.end_section(x, v, q, top_pt)?;
        s.reverse();
        Ok(s)
    }

    /// A section from the top face down, turned to run as edge x's profile does (from r1 to r2).
    fn oriented(&self, x: usize, top: usize, mut d: Vec<usize>) -> Vec<usize> {
        if self.plan.edges[x].r1 != top {
            d.reverse();
        }
        d
    }

    /// Chain joint j's two strips ending on one section from the top face's new corner down to `m`, as at a mitre: each strip's
    /// profile swept to the plane through both, the two averaged (they differ by well under the gap between the points the
    /// faces' cut lines would end on). The strips' sections end on `ends` instead where that is the point its face takes, moved
    /// to `m` later.
    fn merged(&mut self, j: &Joint, top: usize, top_pt: usize, m: usize, ends: [usize; 2]) -> Result<(), SohError> {
        let de = self.down(j.edges[0], j.v, top, top_pt, m)?;
        let df = self.down(j.edges[1], j.v, top, top_pt, m)?;
        let mut d = vec![top_pt];
        for k in 1..self.steps {
            d.push(self.put(mid(&self.pts[de[k]], &self.pts[df[k]])));
        }
        for (ei, end) in [j.edges[0], j.edges[1]].into_iter().zip(ends) {
            let s = self.oriented(ei, top, d.iter().copied().chain([end]).collect());
            self.sections.insert((j.v, ei), s);
        }
        self.flipped.insert(j.v, (self.plan.edges[j.edges[0]].r1 == top) != (self.plan.edges[j.edges[1]].r1 == top));
        Ok(())
    }

    /// The patch a shape of notch gives, tried with sections `own` for the joint's two edges.
    fn try_patch(&self, j: &Joint, own: [&[usize]; 2], top: usize, chain: &[usize], kind: Option<FanKind>) -> Result<(), Stop> {
        let foot = kind == Some(FanKind::Foot);
        let nt = Notch { j, top: self.pts[top], chain: self.places(chain), foot, even: kind.is_some() && !foot, straight: kind == Some(FanKind::Straight), lit: true };
        let section = |_: u32, i: usize| self.places(own[usize::from(i != j.edges[0])]);
        corner_patches(self.plan, self.steps, self.round, &section, &|_, i, k| self.profiles[i].1[k], &[], &[nt], self.what, false).map(drop)
    }

    /// The end sections at every joint.
    fn join(&mut self, merge_fans: bool, state: &mut FanState) -> Result<(), Stop> {
        let (plan, s, width) = (self.plan, self.steps, self.width);
        state.least = None;
        for j in plan.joints.values() {
            let v = j.v;
            let x = *plan.pos(v);
            let ei = j.edges[0];
            let e = &plan.edges[ei];
            if j.edges.len() == 1 {
                let mut sec = self.project(ei, v, &j.plane);
                if let Some(c) = &j.cap {
                    // The two points on the plain edges themselves, whatever the plane's own rounding.
                    for (k, i) in [(0, 0), (1, s)] {
                        sec[i] = add(&x, &scale(&c.dir[k], width * c.per[k]));
                    }
                }
                let sec = sec.into_iter().map(|p| self.put(p)).collect();
                self.sections.insert((v, ei), sec);
                continue;
            }
            if let Some(ring) = &j.ring {
                self.join_ring(v, ring, state)?;
                continue;
            }
            if j.edges.len() == 3 {
                let mut pts: HashMap<usize, usize> = HashMap::new();
                for r in j.edges.iter().flat_map(|i| [plan.edges[*i].r1, plan.edges[*i].r2]) {
                    let two: Vec<&Edge> = j.edges.iter().map(|i| &plan.edges[*i]).filter(|e| e.beside(r)).collect();
                    pts.entry(r).or_insert_with(|| self.meet(v, r, two[0], two[1]));
                }
                for &ei in &j.edges {
                    let sec = self.end_section(ei, v, pts[&plan.edges[ei].r1], pts[&plan.edges[ei].r2])?;
                    self.sections.insert((v, ei), sec);
                }
                continue;
            }
            let fi = j.edges[1];
            let f = &plan.edges[fi];
            if let Some(nt) = j.notch.as_ref().filter(|nt| nt.fan.len() > 2) {
                // Plain faces between the two edges' faces (a fan). Each strip ends on its own face's cut line where it meets
                // the plain edge next to that face (qe on the first, qf on the last). Each plain edge between them gets the
                // point where the plane through the top face's new corner, qe and qf crosses it (the plane a chamfer's patch lies
                // in), or, where it doesn't cross it ahead of the corner, a point as far along as qe and qf are, in turn. Each
                // plain face then loses the corner piece its two points cut off, in its own plane, and a patch fills from the top
                // face's corner down to the chain of points.
                let top = self.meet(v, nt.top, e, f);
                let n = nt.dir.len();
                let (first, last) = (width * nt.ke, width * nt.kf);
                if !(first <= nt.reach[0] - MIN_EDGE_FT) {
                    return Err(too_wide(ei, None));
                }
                if !(last <= nt.reach[n - 1] - MIN_EDGE_FT) {
                    return Err(too_wide(fi, None));
                }
                let pe = add(&x, &scale(&nt.dir[0], first));
                let pf = add(&x, &scale(&nt.dir[n - 1], last));
                let across = cross(&sub(&pe, &self.pts[top]), &sub(&pf, &self.pts[top]));
                let mut chain = vec![self.put(pe)];
                for k in 1..n - 1 {
                    let t = dot(&across, &sub(&pe, &x)) / dot(&across, &nt.dir[k]);
                    let along = if t.is_finite() && t >= MIN_EDGE_FT { t } else { first + ((last - first) * k as f64) / (n - 1) as f64 };
                    // The limit here is this plain edge, so the refusal names it, not the bevelled edge.
                    if !(along <= nt.reach[k] - MIN_EDGE_FT) {
                        return Err(too_wide(ei, Some(mid(&x, plan.pos(nt.next[k])))));
                    }
                    chain.push(self.put(add(&x, &scale(&nt.dir[k], along))));
                }
                chain.push(self.put(pf));
                let (qe, qf) = (chain[0], chain[n - 1]);
                let own = [self.down(ei, v, nt.top, top, qe)?, self.down(fi, v, nt.top, top, qf)?];
                let own = [self.oriented(ei, nt.top, own[0].clone()), self.oriented(fi, nt.top, own[1].clone())];
                let m = mid(&pe, &pf);
                let can_merge = distance(&pe, &pf) < FAN_MERGE_FT && nt.fan[1..nt.fan.len() - 1].iter().all(|r| dot(&sub(&m, &x), &plan.regions[*r].n).abs() < FAN_MERGE_FT / 2.0);
                let m = self.put(m);
                // The patch between the two strips' own end sections, its rows arcs; where that folds (the arcs of a round bulging
                // past the straight foot at a sharp corner), its rows straight; or, where that has a sliver (a round's sections
                // close together for most of their length), both strips on one section but for its last point, each ending on its
                // own point, and a fan from the point before over the chain.
                let mut thin: Option<Stop> = None;
                let kinds: &[FanKind] = if merge_fans && can_merge { &[] } else { &[FanKind::Arcs, FanKind::Straight, FanKind::Foot] };
                let mut done = false;
                for &kind in kinds {
                    if kind == FanKind::Straight && !self.round {
                        continue;
                    }
                    if state.banned.contains(&(v, kind)) {
                        thin.get_or_insert_with(|| thin_at(x));
                        continue;
                    }
                    let foot = kind == FanKind::Foot;
                    if foot {
                        self.merged(j, nt.top, top, m, [qe, qf])?;
                    }
                    let tried = {
                        let secs = if foot { [&self.sections[&(v, ei)][..], &self.sections[&(v, fi)][..]] } else { [&own[0][..], &own[1][..]] };
                        self.try_patch(j, secs, top, &chain, Some(kind))
                    };
                    if let Err(err) = tried {
                        thin = Some(Caught::Thin(as_thin(err)?).into());
                        continue;
                    }
                    state.mergeable |= can_merge;
                    if !foot {
                        self.sections.insert((v, ei), own[0].clone());
                        self.sections.insert((v, fi), own[1].clone());
                    }
                    for k in 1..n {
                        self.fan_points.insert((v, nt.fan[k]), (nt.next[k - 1], vec![chain[k - 1], chain[k]]));
                    }
                    self.fans.set(v, FanPatch { top, chain: chain.clone(), kind });
                    self.fan_kind.insert(v, kind);
                    done = true;
                    break;
                }
                if done {
                    continue;
                }
                // The patch would be a sliver (or a face beside it was left with one, and this is the second try). Where the
                // strips' own ends are under 6 mm apart, both strips end on the point halfway between them: the two edges' faces
                // are cut back to their own points, each plain face between keeps the corner, and those points are moved there
                // once every face is made (a triangle that would tilt too far is refused then). So the ends move under 3 mm, and
                // the point is within 3 mm of each plain face's plane too, or the corner is refused as the sliver it is.
                if !can_merge {
                    return Err(thin.unwrap_or_else(|| thin_at(x)));
                }
                self.fan_kind.insert(v, FanKind::Merge);
                self.merged(j, nt.top, top, m, [qe, qf])?;
                let corner = self.put(x);
                self.moves.extend([[qe, m], [qf, m], [corner, m]]);
                for k in 1..n {
                    self.fan_points.insert((v, nt.fan[k]), (nt.next[k - 1], vec![corner]));
                }
                continue;
            }
            let se = self.project(ei, v, &j.plane);
            let sf = self.project(fi, v, &j.plane);
            let close = |p: &Vec3, q: &Vec3| distance(p, q) <= FUZZ;
            // A shared mitred end must also lie on the plain edge between the two faces. Beside a soft face it may not, though
            // both strips agree: the face's own plane, which its strip leaves along, need not hold that edge.
            let on_plain = j.notch.as_ref().is_none_or(|nt| {
                let foot = sub(&se[if e.r1 == nt.top { s } else { 0 }], &x);
                len(&sub(&foot, &scale(&nt.dir[0], dot(&foot, &nt.dir[0])))) <= FUZZ
            });
            let same = on_plain && close(&se[0], &sf[0]) && close(&se[s], &sf[s]);
            if same || (on_plain && close(&se[0], &sf[s]) && close(&se[s], &sf[0])) {
                let mut sec: Vec<usize> = se.into_iter().map(|p| self.put(p)).collect();
                self.sections.insert((v, ei), sec.clone());
                if !same {
                    sec.reverse();
                }
                self.sections.insert((v, fi), sec);
                self.flipped.insert(v, !same);
                continue;
            }
            // The faces between the two edges don't meet both strips at one point. At a corner of three faces each strip ends on
            // the plain edge: where its own face's cut line meets it, with a patch filling the notch between, where that patch
            // clears the sliver line; else both on one point between the two (the faces' cut lines then end a little off their true
            // points, by at most half the gap). Elsewhere it is refused. The sections grow in proportion to the width, so no other
            // width would do.
            let Some(nt) = &j.notch else {
                let said = SohError::new(format!("{}: the two beveled edges at {} can't turn the corner there, as the faces between them don't meet both strips at the same points", self.what, at(&x)));
                return Err(Caught::Corner { said, v }.into());
            };
            let top = self.meet(v, nt.top, e, f);
            let pe = add(&x, &scale(&nt.dir[0], width * nt.ke));
            let pf = add(&x, &scale(&nt.dir[0], width * nt.kf));
            // A notch only before the plain edge's next corner; the shared point may lie past corners on its straight run.
            let mut m = mid(&pe, &pf);
            if !(distance(&m, &x) <= nt.reach[0] - MIN_EDGE_FT) {
                return Err(too_wide(if nt.ke > nt.kf { ei } else { fi }, None));
            }
            if distance(&pe, &pf) >= MIN_EDGE_FT && width * js_max(nt.ke, nt.kf) <= distance(plan.pos(nt.next[0]), &x) - MIN_EDGE_FT {
                let (qe, qf) = (self.put(pe), self.put(pf));
                let own = [self.down(ei, v, nt.top, top, qe)?, self.down(fi, v, nt.top, top, qf)?];
                let own = [self.oriented(ei, nt.top, own[0].clone()), self.oriented(fi, nt.top, own[1].clone())];
                match self.try_patch(j, [&own[0], &own[1]], top, &[qe, qf], None) {
                    Err(err) => {
                        // A patch turned over is no sliver: the strips share a point only where their ends are close enough that
                        // it moves each under 3 mm (as at a fan corner), else it is refused, for fewer segments or another width.
                        // One that hangs back over a strip does so at every width, as where the plain edge meets the bevelled ones
                        // at a slant: there the strips share a point too, but not where they would end far apart.
                        let t = as_thin(err)?;
                        let (near, far) = (js_min(nt.ke, nt.kf), js_max(nt.ke, nt.kf));
                        if t.turned == Some(Turned::Under) {
                            let to = js_min((near + far) / 2.0, MOST_SHARED * near);
                            let share = to / far;
                            if !(share >= LEAST_SHARED) {
                                let said = SohError::new(format!("{}: the two bevelled edges at {} can't turn the corner there, as the plain edge between their faces leaves it at too sharp a slant", self.what, at(&x)));
                                return Err(Caught::Corner { said, v }.into());
                            }
                            m = add(&x, &scale(&nt.dir[0], width * to));
                            if share < TOLD_UNDER && state.least.is_none_or(|l| width * share < l.0) {
                                state.least = Some((width * share, x));
                            }
                        } else if t.fold && !(distance(&pe, &pf) < FAN_MERGE_FT) {
                            return Err(Caught::Thin(t).into());
                        }
                    }
                    Ok(()) => {
                        let [oe, of] = own;
                        self.sections.insert((v, ei), oe);
                        self.sections.insert((v, fi), of);
                        let nearer = nt.ke < nt.kf;
                        self.notches.set(v, Apart { top, qe, qf, into: if nearer { nt.fan[0] } else { nt.fan[1] }, far: if nearer { qf } else { qe } });
                        continue;
                    }
                }
            }
            let m = self.put(m);
            self.merged(j, nt.top, top, m, [m, m])?;
        }
        Ok(())
    }

    /// The end sections at a corner of more edges. In a face beside two of them their cut lines meet in one point. On a plain edge
    /// between two of them both strips end on one point, halfway between where their own faces' cut lines meet it, so one of them
    /// narrows a little there. Of several plain edges the first and the last have their strip's own point, and each face between
    /// loses the piece its two points cut off.
    fn join_ring(&mut self, v: u32, ring: &[Sector], state: &mut FanState) -> Result<(), Stop> {
        let (plan, width, x) = (self.plan, self.width, *self.plan.pos(v));
        let mut chains: Vec<Vec<usize>> = vec![];
        for s in ring {
            let n = s.next.len();
            if n == 0 {
                chains.push(vec![self.meet(v, s.fan[0], &plan.edges[s.from], &plan.edges[s.to])]);
                continue;
            }
            let (near, far) = (js_min(s.ke, s.kf), js_max(s.ke, s.kf));
            let along = |k: usize| if n == 1 { js_min((near + far) / 2.0, MOST_SHARED * near) } else { s.ke + (s.kf - s.ke) * k as f64 / (n - 1) as f64 };
            if n == 1 {
                let share = along(0) / far;
                if !(share >= LEAST_SHARED) {
                    let said = SohError::new(format!("{}: the beveled edges at {} can't turn the corner there, as a plain edge between them leaves it at too sharp a slant", self.what, at(&x)));
                    return Err(Caught::Corner { said, v }.into());
                }
                if share < TOLD_UNDER && state.least.is_none_or(|l| width * share < l.0) {
                    state.least = Some((width * share, x));
                }
            }
            for k in 1..n.saturating_sub(1) {
                if !(width * along(k) <= distance(plan.pos(s.next[k]), &x) - MIN_EDGE_FT) {
                    return Err(too_wide(s.from, Some(mid(&x, plan.pos(s.next[k])))));
                }
            }
            let chain: Vec<usize> = (0..n).map(|k| self.put(add(&x, &scale(&s.dir[k], width * along(k))))).collect();
            for k in 1..n {
                self.fan_points.insert((v, s.fan[k]), (s.next[k - 1], vec![chain[k - 1], chain[k]]));
            }
            chains.push(chain);
        }
        for (i, s) in ring.iter().enumerate() {
            let k = (i + 1) % ring.len();
            let (a, b) = (chains[i][chains[i].len() - 1], chains[k][0]);
            let same = s.fan.last() == Some(&plan.edges[s.to].r1);
            let sec = if same { self.end_section(s.to, v, a, b)? } else { self.end_section(s.to, v, b, a)? };
            self.sections.insert((v, s.to), sec);
        }
        self.rings.push((v, chains));
        Ok(())
    }

    fn section(&self, v: u32, ei: usize) -> &[usize] {
        &self.sections[&(v, ei)]
    }

    /// The strip normal at point k of edge ei's section at v: its own, or averaged with the other strip's at a gentle chain
    /// corner.
    fn strip_normal(&self, v: u32, ei: usize, k: usize) -> Vec3 {
        let own = self.profiles[ei].1[k];
        let Some(j) = self.plan.joints.get(&v).filter(|j| self.round && j.smooth) else { return own };
        if self.notches.has(&v) || self.fans.get(&v).is_some_and(|f| f.kind != FanKind::Foot) {
            return own;
        }
        let first = j.edges[0] == ei;
        let fi = if first { j.edges[1] } else { j.edges[0] };
        let other = self.profiles[fi].1[if self.flipped.get(&v) == Some(&true) { self.steps - k } else { k }];
        if first { unit(&add(&own, &other)) } else { unit(&add(&other, &own)) }
    }

    /// Border points that slide along an outline edge, from the corner they replace towards the next one, and on past corners
    /// lying on a straight run of the edge (a loop cut's, say) that only the two faces beside it use: those are gone, taken away
    /// with the corner. A point within FUZZ of a corner is that corner. Done for every region first, as the two faces beside an
    /// edge share its border point. Corners inside a span are gone too.
    fn slide(&mut self) -> Result<HashSet<u32>, Stop> {
        let plan = self.plan;
        let mut gone: HashSet<u32> = plan.through.iter().copied().collect();
        for &r in &plan.touched {
            let reg = &plan.regions[r];
            for (l, i) in reg.loops().flat_map(|l| (0..l.len()).map(move |i| (l, i))).filter(|(l, i)| plan.joints.has(&l[*i])) {
                let (v, n) = (l[i], l.len());
                let e_in = plan.bevelled.get(&key_of(l[(i + n - 1) % n], v));
                let e_out = plan.bevelled.get(&key_of(v, l[(i + 1) % n]));
                // A strip that ends across a crease that goes on ends inside the face.
                if plan.joints.get(&v).is_some_and(|j| j.cap.as_ref().is_some_and(|c| c.on)) {
                    continue;
                }
                let (ei, forward) = match (e_in, e_out) {
                    (Some(e), None) => (*e, true),
                    (None, Some(e)) => (*e, false),
                    _ => continue,
                };
                let sec = self.section(v, ei);
                let id = if r == plan.edges[ei].r1 { sec[0] } else { sec[self.steps] };
                let pt = self.pts[id];
                let step = |k: usize| l[if forward { (i + k) % n } else { (i + n - k % n) % n }];
                let across = plan.on(key_of(v, step(1))).iter().map(|t| plan.region(*t)).find(|x| *x != Some(r)).flatten();
                let from = plan.pos(v);
                // Beside a soft face the point also comes to rest on a corner it would pass so closely that either face would be
                // left a sliver there: the piece between the cut and the corner's other edges (a ring's edge, say) under 3 mm
                // across at its widest. Only within 9 mm of the corner, so the width is never off by more.
                let soft = reg.soft || across.is_some_and(|a| plan.regions[a].soft);
                let rests_on = |x: u32| -> bool {
                    let to = plan.pos(x);
                    let d = sub(&pt, to);
                    if len(&d) <= FUZZ {
                        return true;
                    }
                    soft && len(&d) <= 3.0 * SLIVER_ALTITUDE_FT
                        && [Some(r), across].iter().any(|q| {
                            let mut widest = -1.0;
                            for ti in plan.round(x).iter().filter(|ti| plan.region(**ti) == *q) {
                                for y in plan.m.tris[*ti as usize].v.into_iter().filter(|y| *y != x) {
                                    let e = sub(plan.pos(y), to);
                                    widest = js_max(widest, len(&cross(&d, &e)) / len(&e));
                                }
                            }
                            (0.0..SLIVER_ALTITUDE_FT).contains(&widest)
                        })
                };
                for k in 1.. {
                    let x = step(k);
                    let to = plan.pos(x);
                    if rests_on(x) {
                        self.pts[id] = *to;
                        break;
                    }
                    let d = sub(to, from);
                    let t = dot(&sub(&pt, from), &d) / dot(&d, &d);
                    if t > 0.0 && t < 1.0 && distance(to, &pt) >= MIN_EDGE_FT {
                        break;
                    }
                    // On past x only where it lies on the straight run from v to the corner after it, is no joint, and is used by
                    // the two faces of this edge alone.
                    let d2 = sub(plan.pos(step(k + 1)), from);
                    let straight = k + 1 < n && len(&cross(&d2, &d)) / len(&d2) <= FUZZ && dot(&d2, &d) > dot(&d, &d);
                    let only = plan.round(x).iter().all(|t| plan.region(*t).is_some_and(|q| q == r || Some(q) == across));
                    if !(t > 0.0) || !straight || !only || plan.joints.has(&x) {
                        return Err(too_wide(ei, None));
                    }
                    gone.insert(x);
                }
            }
        }
        Ok(gone)
    }

    /// Notes strip triangles turned over (fold_in): every round strip's, and a chamfer's at a fan corner. At a fan corner (a
    /// strip's end row folding back where its section's last point lies far from the one before) the corner nearer the triangle
    /// is noted, with the way it was closed, or the edge's other end where that one is no fan corner or its strips already end on
    /// one point. A round strip that ends at no fan corner has no patch shape to blame: the refusal names no corner, so it stands
    /// and the hint looks for fewer segments or another width.
    fn note_fold(&self, folds: &mut Folds, ei: usize, made: &Mesh) {
        let e = &self.plan.edges[ei];
        let at_fan = self.fan_kind.contains_key(&e.a) || self.fan_kind.contains_key(&e.b);
        if !at_fan && !self.round {
            return;
        }
        let Some(p) = fold_in(made) else { return };
        folds.at.get_or_insert((p, false));
        let near = distance(&p, self.plan.pos(e.a)) <= distance(&p, self.plan.pos(e.b));
        let kinds = if near { [e.a, e.b] } else { [e.b, e.a] }.map(|v| self.fan_kind.get(&v).map(|k| (v, *k)));
        let kinds = || kinds.into_iter().flatten();
        if let Some(x) = kinds().find(|x| x.1 != FanKind::Merge).or_else(|| kinds().next()).filter(|x| folds.list.iter().all(|y| y.0 != x.0)) {
            folds.list.push(x);
        }
    }

    /// The corner of edge e's face at place `pt` on its strip's side k.
    fn border(&self, e: &Edge, pt: &Vec3, k: usize) -> Corner {
        corner_in(&self.plan.m, &self.plan.regions[if k == 0 { e.r1 } else { e.r2 }].tris, pt, None)
    }

    /// Edge ei's strip, made and checked.
    fn strip(&self, ei: usize, folds: &mut Folds, strips: &mut Vec<StripQuad>) -> Result<(), Stop> {
        let (plan, s) = (self.plan, self.steps);
        let e = &plan.edges[ei];
        let (a, b) = (self.places(self.section(e.a, ei)), self.places(self.section(e.b, ei)));
        // A span's sections at the corners inside it, square to the edge: where it is cut into its pieces' sections.
        let mids: Vec<Vec<Vec3>> = e.path[1..e.path.len() - 1].iter().map(|x| self.project(ei, *x, &e.u)).collect();
        if (0..=s).any(|k| !(dot(&sub(&b[k], &a[k]), &e.u) >= MIN_EDGE_FT)) {
            return Err(too_wide(ei, None));
        }
        let attr = &plan.m.tris[e.t1 as usize].attr;
        let extra = self.border(e, &a[0], 0).extra;
        let corner = |pt: &Vec3, v: u32, k: usize, along: f64| -> Corner {
            let normal = if !self.round {
                self.profiles[ei].1[0]
            } else if k == 0 || k == s {
                self.border(e, pt, k).normal
            } else {
                self.strip_normal(v, ei, k)
            };
            Corner { pos: *pt, uv: [f64::from((k as f64 / s as f64) as f32), along], normal, extra: extra.clone() }
        };
        let out = add(&plan.regions[e.r1].n, &plan.regions[e.r2].n);
        for k in 0..s {
            let quad = [corner(&a[k], e.a, k, 0.0), corner(&a[k + 1], e.a, k + 1, 0.0), corner(&b[k + 1], e.b, k + 1, 1.0), corner(&b[k], e.b, k, 1.0)];
            let rev = dot(&newell(&[a[k], a[k + 1], b[k + 1], b[k]]), &out) < 0.0;
            let mut corners = quad.to_vec();
            if rev {
                corners.reverse();
            }
            let faces = faces_from_corners(&[Poly { corners: corners.clone(), attr: attr.clone() }], self.what).map_err(|_| thin_at(corners[0].pos))?;
            if let Some(p) = sliver_in(&faces) {
                return Err(thin_at(p));
            }
            let col = |k: usize| mids.iter().map(|x| x[k]).collect::<Vec<Vec3>>();
            let span = (!mids.is_empty()).then(|| SpanQuad { quad, rev, lo: col(k), hi: col(k + 1), outer_lo: k == 0, outer_hi: k + 1 == s, mid0: col(0), mid_s: col(s), a: [a[0], a[s]], b: [b[0], b[s]] });
            self.note_fold(folds, ei, &faces);
            strips.push(StripQuad { corners, faces, span, e: ei });
        }
        Ok(())
    }

    /// The flat face that closes edge j.edges[0]'s strip at a corner of four faces or more: the corner, then the strip's end from
    /// one plain edge to the other (ENDS.md). Too wide where a face past it runs through it. It takes the strip's attributes and
    /// trailer, as a corner's patch does, and is lit flat.
    fn cap(&self, j: &Joint, c: &JointCap) -> Result<Arc<Mesh>, Stop> {
        let (plan, m, ei) = (self.plan, &*self.plan.m, j.edges[0]);
        let (e, v) = (&plan.edges[ei], j.v);
        let mut ring = vec![*plan.pos(v)];
        ring.extend(self.places(self.section(v, ei)));
        let axes = plane_axes(&j.plane);
        let flat = |p: &Vec3| axes.each_ref().map(|a| dot(p, a));
        let ring2: Vec<Vec2> = ring.iter().map(flat).collect();
        // Whether a point of the cap's plane is inside it, not on its outline.
        let holds = |p: &Vec3| {
            let q = flat(p);
            inside2(&q, &ring2) && (0..ring2.len()).all(|i| foot_on(&q, &ring2[i], &ring2[(i + 1) % ring2.len()]).d > FUZZ)
        };
        let high = |p: &Vec3| dot(&sub(p, &ring[0]), &j.plane);
        for t in c.past.iter().flat_map(|r| &plan.regions[*r].tris) {
            let p = m.tris[*t as usize].v.map(|x| plan.pos(x));
            for k in 0..3 {
                let (a, b) = (p[k], p[(k + 1) % 3]);
                let (ha, hb) = (high(a), high(b));
                let through = ha.abs() > FUZZ && hb.abs() > FUZZ && (ha > 0.0) != (hb > 0.0);
                if (ha.abs() <= FUZZ && holds(a)) || (through && holds(&add(a, &scale(&sub(b, a), ha / (ha - hb))))) {
                    return Err(too_wide(ei, Some(ring[0])));
                }
            }
        }
        let extra = self.border(e, &ring[1], 0).extra;
        if dot(&newell(&ring), &j.plane) < 0.0 {
            ring.reverse();
        }
        let corners = ring.iter().zip(planar_uv(&ring, None)).map(|(p, uv)| Corner { pos: *p, uv, normal: j.plane, extra: extra.clone() }).collect();
        let made = faces_from_corners(&[Poly { corners, attr: m.tris[e.t1 as usize].attr.clone() }], self.what).map_err(|_| thin_at(*plan.pos(v)))?;
        if let Some(p) = sliver_in(&made) {
            if self.steps == 1 {
                return Err(thin_at(p));
            }
            // A round's cap is thin at its tips: judged at the end, by the whole face.
            self.outlined.set(true);
        }
        Ok(made)
    }

    /// The new corners of loop `l` of region r's outline, each with its number where it is one of the sections' points, and the
    /// bevelled edge that names the loop in a refusal (one it is cut by or ends).
    fn new_loop(&self, r: usize, l: &[u32], gone: &HashSet<u32>) -> (Vec<(Vec3, Option<usize>)>, Option<usize>) {
        let plan = self.plan;
        let n = l.len();
        let mut ps: Vec<(Vec3, Option<usize>)> = vec![];
        let own = |i: usize| (self.pts[i], Some(i));
        let mut named: Option<usize> = None;
        for (i, &v) in l.iter().enumerate().filter(|(_, v)| !gone.contains(v)) {
            let (before, after) = (l[(i + n - 1) % n], l[(i + 1) % n]);
            let Some(j) = plan.joints.get(&v) else {
                ps.push((*plan.pos(v), None));
                continue;
            };
            let e_in = plan.bevelled.get(&key_of(before, v)).copied();
            if let Some(ei) = e_in.or(plan.bevelled.get(&key_of(v, after)).copied()) {
                named.get_or_insert(ei);
                let sec = self.section(v, ei);
                let id = if r == plan.edges[ei].r1 { sec[0] } else { sec[self.steps] };
                ps.push(own(id));
                if j.cap.as_ref().is_some_and(|c| c.on) {
                    // The outline goes on along the crease from the corner itself.
                    ps.insert(if e_in.is_none() { ps.len() - 1 } else { ps.len() }, (*plan.pos(v), None));
                    continue;
                }
                // At a notch, the face whose point on the plain edge is nearer the corner keeps the piece of that edge out to
                // the other strip's point, so it takes that point too, on the plain edge's side.
                if let Some(nt) = self.notches.get(&v).filter(|nt| nt.into == r && nt.far != id) {
                    ps.insert(if e_in.is_none() { ps.len() - 1 } else { ps.len() }, own(nt.far));
                }
                continue;
            }
            // A plain face round a fan corner: its two points on the plain edges, in the outline's order, or the corner kept.
            if let Some((from, pts)) = self.fan_points.get(&(v, r)) {
                let mut pts: Vec<_> = pts.iter().map(|i| own(*i)).collect();
                if *from != before {
                    pts.reverse();
                }
                ps.extend(pts);
                continue;
            }
            // A face past a cap keeps the corner; the two next to the bevelled edge's own get the strip's point beside it.
            if let Some(c) = &j.cap {
                let ei = j.edges[0];
                named.get_or_insert(ei);
                let sec = self.section(v, ei);
                let mut pts = vec![(*plan.pos(v), None)];
                for (k, id) in [(0, sec[0]), (1, sec[self.steps])] {
                    if c.faces[k] == r {
                        pts.insert(if c.next[k] == before { 0 } else { pts.len() }, own(id));
                    }
                }
                ps.extend(pts);
                continue;
            }
            // An end face: the end section, starting from the side of the outline edge coming in.
            let ei = j.edges[0];
            named.get_or_insert(ei);
            let across = plan.on(key_of(before, v)).iter().map(|t| plan.region(*t)).find(|x| *x != Some(r)).flatten();
            let mut sec: Vec<_> = self.section(v, ei).iter().map(|i| own(*i)).collect();
            if across != Some(plan.edges[ei].r1) {
                sec.reverse();
            }
            ps.extend(sec);
        }
        // A border point that came to rest on a corner is that corner, once.
        for i in (0..ps.len()).rev() {
            if ps.len() > 1 && pos_key(&ps[i].0) == pos_key(&ps[(i + 1) % ps.len()].0) {
                ps.remove(i);
            }
        }
        (ps, named)
    }

    /// Region r's new outline, all of its loops, and the bevelled edge that names it in a refusal.
    fn outline(&self, r: usize, gone: &HashSet<u32>, is_gone: &dyn Fn(u32) -> bool) -> Result<(Outline, usize), Stop> {
        let plan = self.plan;
        let reg = &plan.regions[r];
        let loops: Vec<_> = reg.loops().map(|l| self.new_loop(r, l, gone)).collect();
        // Every region made again has a vertex the bevel reaches on its outline, so this is named; the first edge otherwise.
        let named = loops.iter().find_map(|l| l.1).unwrap_or(0);
        let wide = || too_wide(named, None);
        // Each corner's loop, and its next corner there.
        let loop_of: Vec<usize> = loops.iter().enumerate().flat_map(|(i, l)| vec![i; l.0.len()]).collect();
        let next = next_in_loops(loops.iter().map(|l| l.0.len()));
        let ps: Vec<(Vec3, Option<usize>)> = loops.iter().flat_map(|l| l.0.iter().copied()).collect();
        // Points on the old outline that end no segment of the cut (a notch's far point, a cap's two): the patches' outlines are split there
        // too.
        let mut far: HashSet<usize> = self.notches.values().filter(|x| x.into == r).map(|x| x.far).collect();
        for j in plan.joints.values() {
            if let Some(c) = j.cap.as_ref().filter(|c| !c.on) {
                let sec = self.section(j.v, j.edges[0]);
                far.extend([sec[0], sec[self.steps]].into_iter().zip(c.faces).filter(|x| x.1 == r).map(|x| x.0));
            }
        }
        let pins = (0..ps.len()).filter(|i| ps[*i].1.is_some_and(|id| far.contains(&id))).collect();
        let p: Vec<Vec3> = ps.iter().map(|x| x.0).collect();
        let flat: Vec<Vec2> = p.iter().map(|p| flat_of(reg, p)).collect();
        let f = flat.len();
        // Two loops that would meet: named by the one a bevelled edge cuts back, at a place on the other.
        let run_in = |i: usize, j: usize, on_i: Vec3, on_j: Vec3| match (loops[i].1, loops[j].1) {
            (Some(e), _) => into_loop(e, on_j, j > 0),
            (None, e) => into_loop(e.unwrap_or(named), on_i, i > 0),
        };
        // The cut lines must stay inside the face: each loop simple, no edge under MIN_EDGE_FT, and still running its way round;
        // no two meeting, and every hole still inside the outer one and outside the others.
        for a in 0..f {
            if !(distance(&p[next[a]], &p[a]) >= MIN_EDGE_FT) {
                return Err(wide());
            }
            for b in a + 1..f {
                if next[a] == b || next[b] == a || !segments_meet(&flat[a], &flat[next[a]], &flat[b], &flat[next[b]]) {
                    continue;
                }
                if loop_of[a] == loop_of[b] {
                    return Err(wide());
                }
                return Err(run_in(loop_of[a], loop_of[b], mid(&p[a], &p[next[a]]), mid(&p[b], &p[next[b]])));
            }
        }
        let places = |i: usize| -> Vec<Vec3> { loops[i].0.iter().map(|x| x.0).collect() };
        for i in 0..loops.len() {
            let way = dot(&newell(&places(i)), &reg.n);
            if !(if i == 0 { way > 0.0 } else { way < 0.0 }) {
                return Err(wide());
            }
        }
        for j in 1..loops.len() {
            let on_j = loops[j].0[0].0;
            for i in 0..j {
                let ring: Vec<Vec2> = places(i).iter().map(|p| flat_of(reg, p)).collect();
                let within = inside2(&flat_of(reg, &on_j), &ring);
                let round = i > 0 && inside2(&ring[0], &places(j).iter().map(|p| flat_of(reg, p)).collect::<Vec<_>>());
                if within != (i == 0) || round {
                    return Err(run_in(i, j, loops[i].0[0].0, on_j));
                }
            }
        }
        // The cut: the new outline's edges that don't run along the old outline.
        let sides = reg.sides();
        let old_next = next_in_loops(reg.loops().map(Vec::len));
        let loop_at: HashMap<PosKey, usize> = sides.iter().enumerate().map(|(i, s)| (pos_key(plan.pos(s.0)), i)).collect();
        let old_edges: Vec<[Vec2; 2]> = sides.iter().map(|(a, b)| [*a, *b].map(|v| flat_at(&plan.m, reg, v))).collect();
        let half = |a: usize, b: usize| [(flat[a][0] + flat[b][0]) / 2.0, (flat[a][1] + flat[b][1]) / 2.0];
        let mut chain: Vec<[usize; 2]> = vec![];
        for a in 0..f {
            let b = next[a];
            if let (Some(ia), Some(ib)) = (loop_at.get(&pos_key(&p[a])), loop_at.get(&pos_key(&p[b]))) {
                if *ib == old_next[*ia] || *ia == old_next[*ib] {
                    continue;
                }
            }
            if !old_edges.iter().any(|[q, w]| foot_on(&half(a, b), q, w).d <= FUZZ) {
                chain.push([a, b]);
            }
        }
        // Runs of the cut outside the old outline, each taken in by the patch holding the old outline edge where it starts (the one
        // with a corner the cut takes away).
        let out: Vec<bool> = chain.iter().map(|[a, b]| !in_or_on(&half(*a, *b), &old_edges)).collect();
        let mut added: Vec<OutlineAdded> = vec![];
        for (ci, &[a, _]) in chain.iter().enumerate() {
            if !out[ci] || chain.iter().position(|x| x[1] == a).is_some_and(|b| out[b]) {
                continue;
            }
            let mut segs = vec![ci];
            let mut k = ci;
            while let Some(next) = chain.iter().position(|x| x[0] == chain[k][1]).filter(|x| out[*x] && *x != ci) {
                segs.push(next);
                k = next;
            }
            let near = |x: usize, i: usize| foot_on(&flat[x], &old_edges[i][0], &old_edges[i][1]).d;
            let k = (0..sides.len()).find(|i| near(a, *i) <= FUZZ && (is_gone(sides[*i].0) || is_gone(sides[*i].1))).ok_or_else(wide)?;
            let tri = plan.on(key_of(sides[k].0, sides[k].1)).iter().copied().find(|t| plan.region(*t) == Some(r)).ok_or_else(wide)?;
            // The old outline the run goes round: from the edge it starts on, forward to the one its end lies on.
            let to = chain[segs[segs.len() - 1]][1];
            let mut span = vec![k];
            let mut i = k;
            while near(to, i) > FUZZ {
                i = old_next[i];
                if i == k {
                    return Err(wide());
                }
                span.push(i);
            }
            added.push(OutlineAdded { segs, tri, span, from: a, to });
        }
        let edges2 = (0..f).map(|a| [flat[a], flat[next[a]]]).collect();
        Ok((Outline { p, flat, edges2, chain, added, pins }, named))
    }

    /// Region r cut to its new outline: the triangles made again go in `removed`, their faces in `faces`, and the new corners on
    /// the cut in `on`.
    fn cut_region(&self, r: usize, gone: &HashSet<u32>, removed: &mut [bool], faces: &mut Vec<Arc<Mesh>>, on: &mut OnCut) -> Result<(), Stop> {
        let plan = self.plan;
        let m = &*plan.m;
        let reg = &plan.regions[r];
        let is_gone = |v: u32| gone.contains(&v) || (plan.joints.has(&v) && !plan.keeps(v, r));
        let (o, _) = self.outline(r, gone, &is_gone)?;
        // The triangles the cut reaches: those using a corner it takes away, those it runs into, and those left outside it.
        let mut cut: BTreeSet<u32> = BTreeSet::new();
        // A face past a cap only gets a point on a side: the triangle there is made again.
        let past = plan.joints.values().filter_map(|j| j.cap.as_ref()).any(|c| !c.on && c.faces.contains(&r));
        let pinned = |tri: &[Vec2; 3]| {
            o.pins.iter().any(|i| {
                (0..3).any(|k| {
                    let f = foot_on(&o.flat[*i], &tri[k], &tri[(k + 1) % 3]);
                    f.d <= FUZZ && f.t > 0.0 && f.t < 1.0
                })
            })
        };
        for &ti in &reg.tris {
            let v = m.tris[ti as usize].v;
            // Stored clockwise seen from outside: reversed, counter-clockwise in the plane.
            let tri = [v[2], v[1], v[0]].map(|v| flat_at(m, reg, v));
            let c = [0, 1].map(|k: usize| (tri[0][k] + tri[1][k] + tri[2][k]) / 3.0);
            if v.into_iter().any(is_gone) || !o.holds(&c) || o.chain.iter().any(|[a, b]| reaches(&o.flat[*a], &o.flat[*b], &tri)) || (past && pinned(&tri)) {
                cut.insert(ti);
            }
        }
        // Patch by patch. A patch the cut touches beside it takes that triangle in; one left with a sliver takes in the triangles
        // beside it whose corners agree with it, a ring at a time, up to GROW_RINGS rings for each patch (a width that leaves
        // slivers in a fan cap would otherwise take in the whole cap, at a cost that grows as the cube of its corners, before being
        // refused anyway). Each triangle taken in remembers its ring; a patch's rings are the most of its triangles', so two
        // patches in one face count apart, and patches that grow into one keep the larger count.
        let mut ring_of: HashMap<u32, usize> = HashMap::new();
        // In a soft face each flat part is cut on its own, so the cut gets a corner on every edge between two parts. Where that
        // leaves a part with a sliver (the cut passing close by a corner or along an edge), it is joined with the parts beside it
        // and they are made again as one, the cut running straight across; the corners stay on the surface.
        let mut joined: HashMap<u32, u32> = HashMap::new();
        // The faces of several triangles in this one, by group: each the cut reaches is cut by its outline and stays one face. One
        // that can't be goes with the loose triangles, in patches.
        let mut whole: BTreeMap<u32, &[u32]> = BTreeMap::new();
        if self.way != FlatCut::ThinPatches {
            for t in &reg.tris {
                let g = m.tris[*t as usize].group;
                if let Some(f) = plan.faces.get(&g).filter(|_| !whole.contains_key(&g)) {
                    if f.tris.iter().all(|x| plan.region(*x) == Some(r) && plan.facet_of[*x as usize] == plan.facet_of[*t as usize]) {
                        whole.insert(g, &f.tris);
                    }
                }
            }
        }
        for _ in 0..=reg.tris.len() + whole.len() + 1 {
            let of_whole = |t: u32| whole.contains_key(&m.tris[t as usize].group);
            // A four-sided face goes whole too: the half the cut doesn't reach would be left standing as a face of its own.
            if self.way != FlatCut::ThinPatches {
                let halves: Vec<u32> = cut.iter().filter_map(|t| plan.half(*t)).collect();
                cut.extend(halves);
            }
            for f in whole.values().filter(|f| f.iter().any(|t| cut.contains(t))).collect::<Vec<_>>() {
                cut.extend(f.iter());
            }
            let part = |t: u32| {
                let mut f = plan.facet_of[t as usize];
                while let Some(g) = joined.get(&f) {
                    f = *g;
                }
                f
            };
            let mut made: Vec<Arc<Mesh>> = vec![];
            // This round's new corners inside the cut's segments; kept only from the round in which no patch grows.
            let mut corners: Vec<(usize, Vec3)> = vec![];
            let mut grew: Option<(Vec<u32>, usize, Vec<u32>, u32)> = None;
            // A face to be cut in patches after all.
            let mut given_up: Option<u32> = None;
            let loose: BTreeSet<u32> = cut.iter().copied().filter(|t| !of_whole(*t)).collect();
            let by = match self.way {
                FlatCut::Outlines if !reg.soft => PatchBy::Outline,
                FlatCut::Faces => PatchBy::Fattest,
                _ => PatchBy::ThinToo,
            };
            let mut units: Vec<(Patch<'_>, Option<u32>)> = patches_of(plan, &loose, &part).into_iter().map(|p| (p, None)).collect();
            units.extend(whole.iter().filter(|x| cut.contains(&x.1[0])).map(|(g, f)| (Patch::whole(plan, f), Some(*g))));
            for (patch, face) in units {
                let rings = patch.tris.iter().filter_map(|t| ring_of.get(t)).copied().max().unwrap_or(0);
                let by = if face.is_some() { PatchBy::Outline } else { by };
                match cut_patch(plan, r, &patch, &o, &cut, &is_gone, by, self.what) {
                    Ok(CutPatchResult::Faces { faces, on_cut }) => {
                        if by == PatchBy::Outline {
                            self.outlined.set(true);
                        }
                        made.extend(faces);
                        corners.extend(on_cut);
                    }
                    Ok(CutPatchResult::More(more)) => {
                        // A triangle taken in to keep the cut's corner off its edge is the patch's own ring, not a new one.
                        grew = Some((more, rings, vec![], 0));
                        break;
                    }
                    Err(_) if face.is_some() => {
                        given_up = face;
                        break;
                    }
                    Err(e) => {
                        let e = as_thin(e)?;
                        let own = part(patch.tris[0]);
                        let mut beside: Vec<u32> = vec![];
                        // Flat parts beside the patch's own, joined with it.
                        let mut parts: Vec<u32> = vec![];
                        for ti in &patch.tris {
                            let v = m.tris[*ti as usize].v;
                            for k in 0..3 {
                                for &j in plan.on(key_of(v[k], v[(k + 1) % 3])) {
                                    if plan.region(j) != Some(r) || of_whole(j) || !agrees(&m.tris[j as usize], &patch.data) {
                                        continue;
                                    }
                                    if part(j) != own && !parts.contains(&part(j)) {
                                        parts.push(part(j));
                                    }
                                    if !cut.contains(&j) && !beside.contains(&j) {
                                        beside.push(j);
                                    }
                                }
                            }
                        }
                        if (beside.is_empty() && parts.is_empty()) || rings + 1 > GROW_RINGS {
                            return Err(Caught::Thin(e).into());
                        }
                        // Every triangle of the patch counts the ring, so parts joined without a new triangle count too.
                        if beside.is_empty() {
                            for t in &patch.tris {
                                ring_of.insert(*t, rings + 1);
                            }
                        }
                        grew = Some((beside, rings + 1, parts, own));
                        break;
                    }
                }
            }
            if let Some(g) = given_up {
                whole.remove(&g);
                continue;
            }
            if let Some((more, rings, parts, own)) = grew {
                for j in more {
                    ring_of.entry(j).or_insert(rings);
                    cut.insert(j);
                }
                joined.extend(parts.into_iter().map(|f| (f, own)));
                continue;
            }
            faces.extend(made);
            for (seg, pos) in corners {
                let [a, b] = o.chain[seg];
                let l = on.entry(pair_key(&o.p[a], &o.p[b])).or_default();
                if !l.iter().any(|q| pos_key(q) == pos_key(&pos)) {
                    l.push(pos);
                }
            }
            cut.iter().for_each(|t| removed[*t as usize] = true);
            return Ok(());
        }
        Err(SohError::arg("bevel: a patch kept growing").into())
    }

    /// build's one try.
    fn run(&mut self, merge_fans: bool, state: &mut FanState) -> Result<HullMesh, Stop> {
        let plan = self.plan;
        let m = &*plan.m;
        for e in &plan.edges {
            let p = self.profile(e)?;
            self.profiles.push(p);
        }
        self.join(merge_fans, state)?;
        let gone = self.slide()?;
        // The strips, made and checked before the faces beside them (a fine round's strip too thin across is the usual refusal, and
        // the cheapest found). Their sides take in the faces' new corners later, where the cut crosses a seam.
        let mut folds = Folds::default();
        let mut strips: Vec<StripQuad> = vec![];
        for ei in 0..plan.edges.len() {
            self.strip(ei, &mut folds, &mut strips)?;
        }
        folds.refuse()?;
        // The patches closing corners where three strips end, and notches. One with a triangle turned over (a round's rows bulging
        // across each other where the corner's faces meet at a slant) is too thin there, as at a fan corner: the refusal's hint then
        // names the segments or width that build.
        let section = |v: u32, ei: usize| self.places(self.section(v, ei));
        let normal = |v: u32, ei: usize, k: usize| self.strip_normal(v, ei, k);
        let patches = |corners: &[&Joint], notches: &[Notch<'_>], lit: bool| corner_patches(plan, self.steps, self.round, &section, &normal, corners, notches, self.what, lit);
        let three: Vec<&Joint> = plan.joints.values().filter(|j| j.edges.len() == 3).collect();
        let notches: Vec<Notch<'_>> = self
            .notches
            .iter()
            .filter_map(|(v, x)| Some(Notch { j: plan.joints.get(v)?, top: self.pts[x.top], chain: self.places(&[x.qe, x.qf]), foot: false, even: false, straight: false, lit: true }))
            .collect();
        let mut patch_faces = patches(&three, &notches, true)?;
        for j in plan.joints.values() {
            if let Some(c) = &j.cap {
                patch_faces.push(self.cap(j, c)?);
            }
        }

        // Each region's new outline, and the triangles the cut reaches made again, patch by patch.
        let mut removed = vec![false; m.tris.len()];
        let mut faces: Vec<Arc<Mesh>> = vec![];
        let mut on: OnCut = HashMap::new();
        for &r in &plan.touched {
            self.cut_region(r, &gone, &mut removed, &mut faces, &mut on)?;
        }
        // Faces, then triangles over welded ids. A strip whose side the cut's new corners lie on takes them in, so it has no
        // T-junction there.
        for x in strips {
            let e = &plan.edges[x.e];
            let attr = &m.tris[e.t1 as usize].attr;
            if let Some(span) = &x.span {
                let made = span_faces(span, attr, &|p| self.border(e, p, 0).extra, &on, self.way.thin_too(), self.what)?;
                // The first turned over, section by section.
                if let Some(f) = made.iter().find(|f| fold_in(f).is_some()) {
                    self.note_fold(&mut folds, x.e, f);
                }
                faces.extend(made);
                continue;
            }
            let mut all: Vec<Corner> = vec![];
            for (i, c) in x.corners.iter().enumerate() {
                let d = &x.corners[(i + 1) % x.corners.len()];
                all.push(c.clone());
                let along = |p: &Vec3| distance(p, &c.pos) / distance(&d.pos, &c.pos);
                let mut extra = extra_on(&on, &c.pos, &d.pos).to_vec();
                extra.sort_by(|x, y| by_number(along(x), along(y)));
                all.extend(extra.iter().map(|p| Corner { pos: *p, ..lerp_corner(c, d, along(p)) }));
            }
            if all.len() > x.corners.len() {
                let made = flat_cut(&Poly { corners: all, attr: attr.clone() }, self.way.thin_too(), self.what)?;
                self.note_fold(&mut folds, x.e, &made);
                faces.push(made);
            } else {
                faces.push(x.faces);
            }
        }
        faces.extend(patch_faces);
        // A fan corner's patch, made once the faces are: where a plain face's cut between two of the chain's points crosses a seam in
        // it, the face has a new corner there, and the patch's foot takes it in too.
        for (v, x) in self.fans.iter() {
            let Some(j) = plan.joints.get(v) else { continue };
            let mut chain = vec![];
            for (k, c) in self.places(&x.chain).into_iter().enumerate() {
                chain.push(c);
                if let Some(d) = x.chain.get(k + 1) {
                    let mut extra = extra_on(&on, &c, &self.pts[*d]).to_vec();
                    extra.sort_by(|p, q| by_number(distance(p, &c), distance(q, &c)));
                    chain.extend(extra);
                }
            }
            let foot = x.kind == FanKind::Foot;
            match patches(&[], &[Notch { j, top: self.pts[x.top], chain, foot, even: !foot, straight: x.kind == FanKind::Straight, lit: true }], false) {
                Ok(made) => faces.extend(made),
                Err(e) => {
                    let e = as_thin(e)?;
                    if !e.fold {
                        return Err(Caught::Thin(e).into());
                    }
                    folds.at.get_or_insert((e.p, true));
                    folds.list.push((*v, x.kind));
                }
            }
        }
        // The corners of more edges, their plain faces' new corners taken in likewise.
        for (v, chains) in &self.rings {
            let Some((j, ring)) = plan.joints.get(v).and_then(|j| Some((j, j.ring.as_ref()?))) else { continue };
            let sides = chains.iter().map(|chain| {
                let mut side = vec![];
                for (k, c) in self.places(chain).into_iter().enumerate() {
                    side.push(c);
                    if let Some(d) = chain.get(k + 1) {
                        let mut extra = extra_on(&on, &c, &self.pts[*d]).to_vec();
                        extra.sort_by(|p, q| by_number(distance(p, &c), distance(q, &c)));
                        side.extend(extra);
                    }
                }
                side
            });
            faces.push(ring_patch(plan, self.steps, self.round, &section, &normal, j, ring, &sides.collect::<Vec<_>>(), self.what)?);
        }
        folds.refuse()?;
        if !self.way.thin_too() && !self.outlined.get() {
            return self.assemble(&faces, &removed);
        }
        let m = self.assemble(&faces, &removed)?;
        let flat = FlatFaces::new(&m);
        if let Some(i) = (0..m.tris.len() as u32).find(|i| m.tris[*i as usize].face == NEW_FACE && flat.fault(*i).is_some()) {
            return Err(thin_cut(center(&m.tris[i as usize].v.map(|v| m.pos[v as usize]))));
        }
        Ok(m)
    }

    /// The faces and the kept triangles as a mesh. Points are moved here where a fan corner's strips end on one point: a triangle
    /// the move would leave a sliver, collapsed, turned over or tilted more than FAN_TILT_DEG is refused as too thin there. A
    /// moved corner's normal turns as its triangle's does, so it is lit by the triangle it is now in. Faces moved are kept as
    /// triangles (a quad may no longer be flat).
    fn assemble(&self, faces: &[Arc<Mesh>], removed: &[bool]) -> Result<HullMesh, Stop> {
        let plan = self.plan;
        let m = &*plan.m;
        let shift: HashMap<PosKey, Vec3> = self.moves.iter().map(|[p, m]| (pos_key(&self.pts[*p]), self.pts[*m])).collect();
        // For each triangle with a moved corner, its corners' new normals (None where the corner stays), by mesh and triangle.
        let mut bent: HashMap<(usize, u32), [Option<Vec3>; 3]> = HashMap::new();
        if !shift.is_empty() {
            for (fi, f) in faces.iter().enumerate() {
                let (pos, nrm) = (f.shape.pos.view(), f.nrm.view());
                for t in 0..f.corners_len() as u32 / 3 {
                    let was = pos.tri(t).map(|p| *p);
                    let to = was.map(|p| shift.get(&pos_key(&p)).copied());
                    let Some(place) = to.iter().flatten().next().copied() else { continue };
                    let now = [0, 1, 2].map(|k: usize| to[k].unwrap_or(was[k]));
                    let longest = js_max(js_max(distance(&now[1], &now[0]), distance(&now[2], &now[1])), distance(&now[0], &now[2]));
                    if tri_collapsed(&now) || is_sliver(len(&cross(&sub(&now[1], &now[0]), &sub(&now[2], &now[0]))) / longest, longest) {
                        return Err(thin_at(place));
                    }
                    let (n0, n1) = (tri_normal(&was), tri_normal(&now));
                    if !(dot(&n0, &n1) >= cos(FAN_TILT_DEG * DEG)) {
                        return Err(thin_at(place));
                    }
                    let n = nrm.tri(t);
                    bent.insert((fi, t), [0, 1, 2].map(|k: usize| to[k].map(|_| turned(n[k], &n0, &n1))));
                }
            }
        }
        let mut pos = m.pos.clone();
        let mut ids: HashMap<PosKey, u32> = HashMap::new();
        for r in &plan.touched {
            ids.extend(keys_of(m, &plan.regions[*r]));
        }
        // Kept triangles keep their source faces; a quad half whose partner was made again is no longer half of a quad.
        let mut kept = 0;
        let moved: Vec<Option<u32>> = removed
            .iter()
            .map(|gone| {
                kept += u32::from(!gone);
                (!gone).then(|| kept - 1)
            })
            .collect();
        let mut tris: Vec<MeshTri> = m.tris.iter().zip(removed).filter(|x| !x.1).map(|(t, _)| MeshTri { quad_of: t.quad_of.and_then(|q| moved[q as usize]), ..t.clone() }).collect();
        for (fi, mesh) in faces.iter().enumerate() {
            let mut groups = NewGroups::of(mesh);
            for f in 0..mesh.faces() {
                let group = groups.group(f);
                let range = mesh.tris(f);
                let base = tris.len() as u32;
                let quad = mesh.kind(f) == 2 && range.len() == 2 && !range.clone().any(|t| bent.contains_key(&(fi, t)));
                for t in range.clone() {
                    let c = [0, 1, 2].map(|k| {
                        let mut c = corner_of(mesh, t * 3 + k);
                        c.normal = bent.get(&(fi, t)).and_then(|n| n[k as usize]).unwrap_or(c.normal);
                        c
                    });
                    let v = [0, 1, 2].map(|k: usize| {
                        let p = shift.get(&pos_key(&c[k].pos)).copied().unwrap_or(c[k].pos);
                        *ids.entry(pos_key(&p)).or_insert_with(|| {
                            pos.push(p);
                            pos.len() as u32 - 1
                        })
                    });
                    tris.push(MeshTri { v, c, attr: mesh.attr(f).to_vec(), face: NEW_FACE, group, quad_of: quad.then(|| base + 1 - (t - range.start)) });
                }
            }
        }
        Ok(HullMesh { pos, tris })
    }
}
