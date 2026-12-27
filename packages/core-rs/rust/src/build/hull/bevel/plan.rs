// SPDX-License-Identifier: MIT
//! Bevel (see bevel.rs): what doesn't depend on the width: the faces beside the edges (grown over nearly flat
//! triangles), spans of edges in line, the joints at their ends and fan corners (prepare).
//! Nothing here is ported from the game. Units are feet.

// `!(a > b)` is as the original has it: true for a NaN.
#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::needless_range_loop)]

use crate::build::hull::bevel::common::{DEG, Edge, FarEnds, FlatFace, Joint, JointCap, JointNotch, MIN_BEND_DEG, Plan, Region, Sector, flat_faces_of, place_of};
use crate::build::hull::frames::point_text as at;
use crate::build::hull::kernel::{EdgeUses, HullMesh, edge_uses, plane_axes};
use crate::build::hull::push_pull::region_loops_in;
use crate::build::hull::quads::BadEdges;
use crate::build::hull::refusal::{Caught, Stop};
use crate::build::hull::surface_walk::{by_number, key_of};
use crate::format::errors::SohError;
use crate::geometry::normals::SMOOTH_CREASE_DEG;
use crate::geometry::rasterise::{FUZZ, tri_collapsed, tri_normal};
use crate::js::jsmath::{acos, atan2, cos};
use crate::js::jsnum::{js_max, js_min};
use crate::js::map::{JsMap, JsSet};
use crate::planned::Makers;
use crate::vec3::{Vec3, add, cross, distance, dot, length as len, mid, newell, same_bytes, scale, sub, unit_recip as unit};
use std::cell::OnceCell;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Two triangles whose normals are this close (about 0.003 degrees apart) and that lie in one plane are one flat face.
///.
const FLAT_DOT: f64 = 1.0 - 1e-9;

/// How far a triangle may lean from a bevelled edge's flat face, and from the triangle it is reached across, to count as
/// part of the surface that face's cut runs over (soften). A choice: 3 degrees takes in a finely sectioned loft's column
/// for the few rings a rim bevel crosses (each ring of a 30-section loft between unlike sections twists about half a
/// degree), keeps the columns of a 64-gon (5.6 degrees apart) as faces of their own, and leaves lengths measured in the
/// flat face's plane within 0.14 % of those along the surface (1 - cos 3°).
///.
/// const SOFT_DEG = 3;
///
const SOFT_DEG: f64 = 3.0;

/// The bevelled edges at each vertex, by vertex.
fn edges_at(edges: &[Edge]) -> BTreeMap<u32, Vec<usize>> {
    let mut at: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (i, e) in edges.iter().enumerate() {
        for v in [e.a, e.b] {
            at.entry(v).or_default().push(i);
        }
    }
    at
}

/// The parts of a plan the mesh alone gives, and the regions grown so far.
struct Faces<'a> {
    m: &'a HullMesh,
    uses: &'a EdgeUses,
    /// The edges of three faces or more: none may be near a face the bevel changes.
    bad: BadEdges<'a>,
    corners: &'a HashMap<u32, Vec<u32>>,
    /// Each triangle's normal: its flat face's where it is of one.
    normals: Vec<Option<Vec3>>,
    /// The flat faces of several triangles, by group.
    faces: HashMap<u32, FlatFace>,
    regions: Vec<Region>,
    region_of: Vec<Option<usize>>,
    facet_of: Vec<u32>,
}

/// face uses the corner (a loop cut's corner on the run, say), the two are one edge from end to end, and the corner lies
/// inside it (`through`). The strip then runs straight on past the corner with its sections only at the span's ends, so
/// the corner doesn't limit the width: a section on a plane square to the run there would meet a mitre near it. A run is
/// kept as its edges if a corner inside it is more than FUZZ off the line through the span's ends. `bevelled` is updated
/// to give each edge's span.
/// function straight_spans(
/// m: HullMesh,
/// edges: readonly Edge[],
/// bevelled: Map<string, number>,
fn straight_spans(f: &Faces<'_>, edges: &[Edge], bevelled: &mut JsMap<(u32, u32), usize>) -> (Vec<Edge>, Vec<u32>) {
    let pos = |v: u32| &f.m.pos[v as usize];
    let at = edges_at(edges);
    let far = |e: &Edge, v: u32| if e.a == v { e.b } else { e.a };
    let off_line = |p: &Vec3, a: &Vec3, b: &Vec3| -> f64 {
        let d = sub(b, a);
        len(&cross(&d, &sub(p, a))) / len(&d)
    };
    let straight = |v: u32| -> bool {
        let Some([e, g]) = at.get(&v).map(|l| &l[..]) else { return false };
        let (e, g) = (&edges[*e], &edges[*g]);
        if !((e.r1 == g.r1 && e.r2 == g.r2) || (e.r1 == g.r2 && e.r2 == g.r1)) {
            return false;
        }
        let (pa, pb) = (pos(far(e, v)), pos(far(g, v)));
        let d = sub(pb, pa);
        let t = dot(&sub(pos(v), pa), &d) / dot(&d, &d);
        if !(t > 0.0 && t < 1.0) || !(off_line(pos(v), pa, pb) <= FUZZ) {
            return false;
        }
        f.corners[&v].iter().all(|ti| f.region_of[*ti as usize].is_some_and(|r| e.beside(r)))
    };
    // The other edge at a corner where two meet.
    let other = |v: u32, i: usize| at[&v].iter().copied().find(|x| *x != i).unwrap_or(i);
    let mut used = vec![false; edges.len()];
    let mut spans: Vec<Edge> = vec![];
    let mut through: Vec<u32> = vec![];
    let mut span_of = vec![0; edges.len()];
    for i in 0..edges.len() {
        if used[i] {
            continue;
        }
        // Walk back from edge i to the run's first corner, then forward to its last.
        let mut first = i;
        let mut v = edges[i].a;
        for _ in 0..edges.len() {
            if !straight(v) {
                break;
            }
            let next = other(v, first);
            v = far(&edges[next], v);
            first = next;
        }
        let mut path = vec![v];
        let mut run: Vec<usize> = vec![];
        let mut cur = first;
        for _ in 0..=edges.len() {
            run.push(cur);
            v = far(&edges[cur], v);
            path.push(v);
            if !straight(v) {
                break;
            }
            cur = other(v, cur);
        }
        run.iter().for_each(|x| used[*x] = true);
        let (a, b) = (path[0], path[path.len() - 1]);
        let inner = &path[1..path.len() - 1];
        if run.len() == 1 || !inner.iter().all(|x| off_line(pos(*x), pos(a), pos(b)) <= FUZZ) {
            for x in run {
                span_of[x] = spans.len();
                spans.push(edges[x].clone());
            }
            continue;
        }
        // The first edge's faces and directions into them stand for the span's (the edges are in line, in the same faces).
        through.extend(inner);
        run.iter().for_each(|x| span_of[*x] = spans.len());
        spans.push(Edge { a, b, u: unit(&sub(pos(b), pos(a))), path, ..edges[run[0]].clone() });
    }
    bevelled.iter_mut().for_each(|(_, i)| *i = span_of[*i]);
    (spans, through)
}

/// The faces round chain corner v from edge e's other face to edge f's, across plain edges, with the face both edges share
/// (Joint.notch), when every face round v is that one or on the way; else None.
fn fan_of(plan: &Plan, v: u32, e: &Edge, f: &Edge, around: &HashSet<usize>) -> Option<JointNotch> {
    let pos = |x: u32| plan.pos(x);
    // The loop of a face that v is on.
    let loop_of = |r: usize| plan.regions[r].loop_with(v);
    let top = [e.r1, e.r2].into_iter().find(|r| f.beside(*r))?;
    let fe = if e.r1 == top { e.r2 } else { e.r1 };
    let ff = if f.r1 == top { f.r2 } else { f.r1 };
    if fe == ff {
        return None;
    }
    let mut fan = vec![fe];
    let mut next: Vec<u32> = vec![];
    let mut dir: Vec<Vec3> = vec![];
    let mut from = e.next(v);
    for _ in 0..=around.len() {
        let r = fan[fan.len() - 1];
        let l = loop_of(r);
        let k = place_of(l, v)?;
        let (a, b) = (l[(k + 1) % l.len()], l[(k + l.len() - 1) % l.len()]);
        let x = if a == from {
            b
        } else if b == from {
            a
        } else {
            return None;
        };
        if r == ff {
            if x != f.next(v) || fan.len() + 1 != around.len() {
                return None;
            }
            let de = dot(dir.first()?, &e.into(fe));
            let df = dot(dir.last()?, &f.into(ff));
            if !(de > 1e-6 && df > 1e-6) {
                return None;
            }
            let reach = (0..next.len())
                .map(|k| {
                    let x = next[k];
                    if k > 0 && k < next.len() - 1 {
                        return distance(pos(x), pos(v));
                    }
                    // Along the face before the plain edge, from v past its next corners while they lie on the edge's line,
                    // are no joint, and only the two faces of the edge use them.
                    let l = loop_of(fan[k]);
                    let i = place_of(l, v).unwrap_or(0);
                    let step = if l[(i + 1) % l.len()] == x { 1 } else { l.len() - 1 };
                    let d = sub(pos(x), pos(v));
                    let mut c = x;
                    for n in 1..l.len() - 1 {
                        if plan.joints.has(&c) || !plan.round(c).iter().all(|t| plan.region(*t).is_some_and(|q| q == fan[k] || q == fan[k + 1])) {
                            break;
                        }
                        let after = l[(i + step * (n + 1)) % l.len()];
                        let to = sub(pos(after), pos(v));
                        if !(len(&cross(&d, &to)) / len(&d) <= FUZZ && dot(&to, &d) > dot(&sub(pos(c), pos(v)), &d)) {
                            break;
                        }
                        c = after;
                    }
                    distance(pos(c), pos(v))
                })
                .collect();
            return Some(JointNotch { top, fan, next, dir, ke: 1.0 / de, kf: 1.0 / df, reach });
        }
        if plan.bevelled.has(&key_of(v, x)) {
            return None;
        }
        let across: Vec<Option<usize>> = plan.on(key_of(v, x)).iter().map(|t| plan.region(*t)).filter(|q| *q != Some(r)).collect();
        let [Some(q)] = across[..] else { return None };
        if fan.contains(&q) || q == top {
            return None;
        }
        next.push(x);
        dir.push(unit(&sub(pos(x), pos(v))));
        fan.push(q);
        from = x;
    }
    None
}

/// The least angle left between a cap and the faces past it, or their edges: nearer, a blade would stay between them. A choice
/// (ENDS.md).
const END_ROOM_DEG: f64 = 10.0;

/// How the lone end of `e` at v, a corner of four faces or more, is closed, and the cap's outward normal (ENDS.md); or why it
/// can't be, as the end of a refusal.
fn far_end(f: &Faces<'_>, v: u32, e: &Edge) -> Result<(JointCap, Vec3), &'static str> {
    const OPEN: &str = "where the mesh is open; close it there first, or leave that edge out";
    const TURNS: &str = "where a face beside it turns inwards, so the bevel's side has no edge there to end on; bevel on round that corner or leave that edge out";
    const NO_ROOM: &str = "where the faces past its end leave no room for a flat face to close the bevel; bevel on along one of the other edges there or leave that edge out";
    let round = f.corners.get(&v).map_or(&[][..], |l| l);
    let region = |t: u32| f.region_of[t as usize];
    let away = |x: u32| unit(&sub(f.pos(x), f.pos(v)));
    // Round the corner from the edge's first face to its second: each edge met, and the region across it.
    let from = e.next(v);
    let start = f.uses.get(&key_of(v, from)).and_then(|l| l.iter().copied().find(|t| region(*t) == Some(e.r1)));
    let mut t = start.ok_or(OPEN)?;
    let mut via = from;
    let mut met: Vec<u32> = vec![];
    // The edges between two regions, as places in `met`, each with the region it leads into.
    let mut borders: Vec<(usize, usize)> = vec![];
    loop {
        let c = f.m.tris[t as usize].v.into_iter().find(|x| *x != v && *x != via).ok_or(OPEN)?;
        if c == from {
            break;
        }
        let across = match f.uses.get(&key_of(v, c)).map(|l| &l[..]) {
            Some([a, b]) if *a == t => *b,
            Some([a, b]) if *b == t => *a,
            _ => return Err(OPEN),
        };
        if met.len() > round.len() {
            return Err(OPEN);
        }
        if let Some(r) = region(across).filter(|r| region(t) != Some(*r)) {
            borders.push((met.len(), r));
        }
        met.push(c);
        (t, via) = (across, c);
    }
    let [(first, g1), .., (last, r2)] = borders[..] else { return Err(NO_ROOM) };
    let past: Vec<usize> = borders[..borders.len() - 1].iter().map(|x| x.1).collect();
    if r2 != e.r2 || past.iter().any(|r| e.beside(*r)) {
        return Err(TURNS);
    }
    let next = [met[first], met[last]];
    let dir = next.map(away);
    let sin = [dot(&dir[0], &e.i1), dot(&dir[1], &e.i2)];
    if !sin.iter().all(|s| *s > 1e-6) {
        return Err(TURNS);
    }
    // The cap's plane, its normal along the edge.
    let u = e.away(v);
    let n = cross(&dir[0], &dir[1]);
    let n = if len(&n) > 0.0 { unit(&n) } else { n };
    let n = if dot(&n, &u) < 0.0 { scale(&n, -1.0) } else { n };
    if !(dot(&n, &u) > 1e-6) {
        return Err(NO_ROOM);
    }
    // How far a direction lies turned about a plain edge from the cap, away from the bevelled edge, which itself is below 0.
    let turn = |k: usize, g: &Vec3| -> f64 {
        let d = &dir[k];
        let across = unit(&sub(&dir[1 - k], &scale(d, dot(&dir[1 - k], d))));
        atan2(-dot(g, &n), dot(g, &across))
    };
    let edge = [turn(0, &u), turn(1, &u)];
    let near = |k: usize, g: &Vec3| -> bool {
        let a = turn(k, g);
        !(a <= edge[k] || a >= END_ROOM_DEG * DEG)
    };
    // The faces across the two plain edges, by their triangles there.
    if near(0, &away(met[first + 1])) || near(1, &away(met[last - 1])) {
        return Err(NO_ROOM);
    }
    // Every other edge at the corner past the two plain ones, another shell's touching there too.
    let beside: HashSet<u32> = met[..=first].iter().chain(&met[last..]).copied().chain([v, from]).collect();
    let others: BTreeSet<u32> = round.iter().flat_map(|t| f.m.tris[*t as usize].v).filter(|x| !beside.contains(x)).collect();
    if others.into_iter().map(away).any(|g| near(0, &g) && near(1, &g)) {
        return Err(NO_ROOM);
    }
    // Convex: the second face falls away behind the first's plane. The wedge is taken off, so the cap faces along the edge;
    // at a concave edge it is filled in, and the cap faces back.
    let convex = dot(&f.regions[e.r1].n, &e.i2) < 0.0;
    let plane = if convex { n } else { scale(&n, -1.0) };
    Ok((JointCap { faces: [g1, past[past.len() - 1]], next, dir, per: sin.map(|s| 1.0 / s), past, on: false }, plane))
}

/// What lies between the beveled edges `es` round v, in order; None where the mesh is open there or meets itself, where a face has the
/// corner twice, or where one turns inwards so that its cut lines meet no edge of it.
fn ring_of(f: &Faces<'_>, v: u32, es: &[usize], edges: &[Edge], bevelled: &JsMap<(u32, u32), usize>) -> Option<Vec<Sector>> {
    let round = f.corners.get(&v)?;
    let region = |t: u32| f.region_of[t as usize];
    let away = |x: u32| unit(&sub(f.pos(x), f.pos(v)));
    let first = edges[es[0]].next(v);
    let (mut t, mut via, mut from) = (*f.uses.get(&key_of(v, first))?.first()?, first, es[0]);
    let mut out: Vec<Sector> = vec![];
    let (mut fan, mut next) = (vec![region(t)?], vec![]);
    for step in 1.. {
        let c = f.m.tris[t as usize].v.into_iter().find(|x| *x != v && *x != via)?;
        let across = match f.uses.get(&key_of(v, c)).map(|l| &l[..]) {
            Some([a, b]) if *a == t => *b,
            Some([a, b]) if *b == t => *a,
            _ => return None,
        };
        if let Some(&to) = bevelled.get(&key_of(v, c)) {
            let (e, g) = (&edges[from], &edges[to]);
            let dir: Vec<Vec3> = next.iter().map(|x| away(*x)).collect();
            let (r, q) = (fan[0], *fan.last()?);
            let (de, df) = match (dir.first(), dir.last()) {
                (Some(a), Some(b)) => (dot(a, &e.into(r)), dot(b, &g.into(q))),
                _ => (dot(&g.away(v), &e.into(r)), dot(&e.away(v), &g.into(r))),
            };
            if !(e.beside(r) && g.beside(q) && de > 1e-6 && df > 1e-6) {
                return None;
            }
            out.push(Sector { from, to, fan: std::mem::replace(&mut fan, vec![region(across)?]), next: std::mem::take(&mut next), dir, ke: 1.0 / de, kf: 1.0 / df });
            from = to;
        } else if region(across) != region(t) {
            next.push(c);
            fan.push(region(across)?);
        }
        if c == first {
            if step != round.len() {
                return None;
            }
            break;
        }
        if step >= round.len() {
            return None;
        }
        (t, via) = (across, c);
    }
    let mut seen = HashSet::new();
    (out.len() == es.len() && out.iter().flat_map(|s| &s.fan).all(|r| seen.insert(*r))).then_some(out)
}

/// The plane in which the strip of `e` ends at v, where only the two faces beside it meet and the mesh is open past them, as a box
/// without its floor is at the foot of an upright: that of the two open edges there, so the strip's end lies on the rim. None
/// where the crease goes on past v.
fn rim_end(f: &Faces<'_>, v: u32, e: &Edge) -> Option<Vec3> {
    let mut open: Vec<(usize, u32)> = vec![];
    for t in f.corners.get(&v)? {
        for x in f.m.tris[*t as usize].v.into_iter().filter(|x| *x != v) {
            if f.uses.get(&key_of(v, x)).is_some_and(|l| l.len() == 1) {
                open.push((f.region_of[*t as usize]?, x));
            }
        }
    }
    let [(r, a), (q, b)] = open[..] else { return None };
    let n = cross(&sub(f.pos(a), f.pos(v)), &sub(f.pos(b), f.pos(v)));
    (r != q && len(&n) > 0.0).then(|| unit(&n)).filter(|n| dot(n, &e.u).abs() > 1e-6)
}

/// A triangle a region may take, by the bend it is reached across. The least cost is the greatest in the heap; no two that
/// differ are equal, so the order they come out in is the original's.
#[derive(PartialEq)]
struct Offer {
    cost: f64,
    r: usize,
    t: u32,
}

impl Eq for Offer {}

impl Ord for Offer {
    fn cmp(&self, o: &Self) -> Ordering {
        by_number(o.cost, self.cost).then(o.r.cmp(&self.r)).then(o.t.cmp(&self.t))
    }
}

impl PartialOrd for Offer {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

impl Faces<'_> {
    fn pos(&self, v: u32) -> &Vec3 {
        &self.m.pos[v as usize]
    }

    /// The triangles on the edges of triangle t where two are.
    fn beside(&self, t: u32) -> impl Iterator<Item = u32> + '_ {
        let v = self.m.tris[t as usize].v;
        (0..3).flat_map(move |k| self.uses.get(&key_of(v[k], v[(k + 1) % 3])).filter(|l| l.len() == 2).into_iter().flatten().copied())
    }

    fn in_plane(&self, t: u32, p0: &Vec3, n0: &Vec3) -> bool {
        self.m.tris[t as usize].v.iter().all(|v| dot(&sub(self.pos(*v), p0), n0).abs() <= FUZZ)
    }

    /// Whether two triangles are of one flat face: then they lie in one plane, whatever their own corners tell.
    fn one_face(&self, i: u32, j: u32) -> bool {
        let [g, h] = [i, j].map(|t| self.m.tris[t as usize].group);
        g == h && self.faces.contains_key(&g)
    }

    /// The region of a triangle, grown when it has none yet.
    fn grow(&mut self, seed: u32) -> usize {
        if let Some(r) = self.region_of[seed as usize] {
            return r;
        }
        let id = self.regions.len();
        let p0 = self.faces.get(&self.m.tris[seed as usize].group).map_or(*self.pos(self.m.tris[seed as usize].v[0]), |f| f.p);
        let attr = &self.m.tris[seed as usize].attr;
        let mut tris = vec![seed];
        self.region_of[seed as usize] = Some(id);
        if let Some(n0) = self.normals[seed as usize] {
            let mut q = 0;
            while q < tris.len() {
                let near: Vec<u32> = self.beside(tris[q]).collect();
                for j in near {
                    let Some(nj) = &self.normals[j as usize] else { continue };
                    if self.region_of[j as usize].is_some() || !same_bytes(&self.m.tris[j as usize].attr, attr) {
                        continue;
                    }
                    if !self.one_face(tris[q], j) && (dot(nj, &n0) < FLAT_DOT || !self.in_plane(j, &p0, &n0)) {
                        continue;
                    }
                    self.region_of[j as usize] = Some(id);
                    tris.push(j);
                }
                q += 1;
            }
        }
        tris.sort_unstable();
        let mut n = [0.0; 3];
        for ti in &tris {
            let [a, b, c] = self.m.tris[*ti as usize].v.map(|v| self.pos(v));
            n = add(&n, &cross(&sub(b, a), &sub(c, a)));
        }
        // Stored clockwise seen from outside, so (v1 - v0) x (v2 - v0) points in.
        let some = len(&n) > 0.0;
        let rn = if some { scale(&unit(&n), -1.0) } else { [0.0, 0.0, 1.0] };
        let [e1, e2] = plane_axes(&rn);
        self.regions.push(Region { tris, n: if some { rn } else { [0.0; 3] }, loop_: vec![], holes: vec![], e1, e2, keys: OnceCell::new(), soft: false });
        id
    }

    fn offer(&self, heap: &mut BinaryHeap<Offer>, r: usize, from: u32, cost: f64) {
        let cos_soft = cos(SOFT_DEG * DEG);
        let Some(nf) = &self.normals[from as usize] else { return };
        for j in self.beside(from) {
            let Some(nj) = &self.normals[j as usize] else { continue };
            if self.region_of[j as usize].is_some() || !same_bytes(&self.m.tris[j as usize].attr, &self.m.tris[from as usize].attr) {
                continue;
            }
            // A face near a bad edge is left as it is.
            if self.bad.near(j) {
                continue;
            }
            let c = dot(nj, nf);
            if c < cos_soft || dot(nj, &self.regions[r].n) < cos_soft {
                continue;
            }
            heap.push(Offer { cost: cost + acos(js_min(1.0, c)), r, t: j });
        }
    }

    /// type Item = { cost: number; r: number; t: number };
    /// const heap: Item[] = [];
    /// const less = (a: Item, b: Item): boolean => (a.cost !== b.cost ? a.cost < b.cost : a.r !== b.r ? a.r < b.r : a.t < b.t);
    /// const push = (x: Item): void => {
    /// let i = heap.length;
    /// heap.push(x);
    /// while (i > 0) {
    /// const p = (i - 1) >> 1;
    /// if (!less(heap[i]!, heap[p]!)) break;
    /// [heap[i], heap[p]] = [heap[p]!, heap[i]!];
    /// i = p;
    fn soften(&mut self, cores: &BTreeSet<usize>, what: &str) -> bool {
        let mut heap: BinaryHeap<Offer> = BinaryHeap::new();
        for &r in cores {
            for &t in &self.regions[r].tris {
                self.offer(&mut heap, r, t, 0.0);
            }
        }
        let mut taken: BTreeMap<usize, Vec<u32>> = BTreeMap::new();
        while let Some(it) = heap.pop() {
            if self.region_of[it.t as usize].is_some() {
                continue;
            }
            self.region_of[it.t as usize] = Some(it.r);
            taken.entry(it.r).or_default().push(it.t);
            self.offer(&mut heap, it.r, it.t, it.cost);
        }
        let mut any = false;
        for (r, ts) in taken {
            let mut all: Vec<u32> = self.regions[r].tris.iter().chain(&ts).copied().collect();
            all.sort_unstable();
            if !region_loops_in(self.m, self.uses, &all.iter().copied().collect::<JsSet<u32>>(), what).is_ok_and(|l| l.len() == 1) {
                ts.iter().for_each(|t| self.region_of[*t as usize] = None);
                continue;
            }
            // Its flat parts: the face itself is 0, the rest numbered as they are met.
            let mut seen: HashSet<u32> = self.regions[r].tris.iter().copied().collect();
            let mut next = 1;
            for &t0 in &all {
                if !seen.insert(t0) {
                    continue;
                }
                let id = next;
                next += 1;
                let n0 = self.normals[t0 as usize].unwrap_or_default();
                let p0 = *self.pos(self.m.tris[t0 as usize].v[0]);
                let mut part = vec![t0];
                self.facet_of[t0 as usize] = id;
                let mut q = 0;
                while q < part.len() {
                    let v = self.m.tris[part[q] as usize].v;
                    for k in 0..3 {
                        for &j in self.uses.get(&key_of(v[k], v[(k + 1) % 3])).into_iter().flatten() {
                            if seen.contains(&j) || self.region_of[j as usize] != Some(r) {
                                continue;
                            }
                            if !self.one_face(part[q], j) && (self.normals[j as usize].is_some_and(|nj| dot(&nj, &n0) < FLAT_DOT) || !self.in_plane(j, &p0, &n0)) {
                                continue;
                            }
                            seen.insert(j);
                            self.facet_of[j as usize] = id;
                            part.push(j);
                        }
                    }
                    q += 1;
                }
            }
            self.regions[r].tris = all;
            self.regions[r].soft = true;
            any = true;
        }
        any
    }
}

/// The regions, edges and joints of a bevel, after the refusals that don't depend on the width. `by_faces`: a flat face of
/// several triangles lies whole in one region; without, regions are grown by the triangles alone. `far`: whether an edge may end
/// at a corner of four faces or more.
pub fn prepare(m: &Arc<HullMesh>, list: &[[u32; 2]], what: &str, soft: bool, by_faces: bool, far: &FarEnds) -> Result<Plan, Stop> {
    let refuse = |text: String| -> Stop { SohError::new(format!("{what}: {text}")).into() };
    let corner = |text: String, v: u32| -> Stop { Caught::Corner { said: SohError::new(format!("{what}: {text}")), v }.into() };
    if list.is_empty() {
        return Err(refuse("give at least one edge to bevel".into()));
    }
    let uses = Arc::new(edge_uses(m));
    let mut corners: HashMap<u32, Vec<u32>> = HashMap::new();
    for (i, t) in m.tris.iter().enumerate() {
        for k in 0..3 {
            if !t.v[..k].contains(&t.v[k]) {
                corners.entry(t.v[k]).or_default().push(i as u32);
            }
        }
    }
    let corners = Arc::new(corners);
    let faces = if by_faces { flat_faces_of(m) } else { HashMap::new() };
    let normals = m
        .tris
        .iter()
        .map(|t| {
            if let Some(f) = faces.get(&t.group) {
                return Some(f.n);
            }
            let tri = t.v.map(|v| m.pos[v as usize]);
            (!tri_collapsed(&tri)).then(|| tri_normal(&tri))
        })
        .collect();
    let mut f = Faces { m, uses: &uses, bad: BadEdges::of(m, &uses), corners: &corners, normals, faces, regions: vec![], region_of: vec![None; m.tris.len()], facet_of: vec![0; m.tris.len()] };
    let pos = |v: u32| &m.pos[v as usize];

    let mut edges: Vec<Edge> = vec![];
    let mut bevelled: JsMap<(u32, u32), usize> = JsMap::new();
    for &[a, b] in list {
        let key = key_of(a, b);
        if bevelled.has(&key) {
            continue;
        }
        let Some(users) = uses.get(&key).filter(|_| a != b) else { return Err(refuse(format!("the mesh has no edge between corners {a} and {b}"))) };
        let (pa, pb) = (pos(a), pos(b));
        let place = at(&mid(pa, pb));
        f.bad.check(users.iter().copied(), "the mesh", what)?;
        let [t1, t2] = users[..] else { return Err(refuse(format!("the edge at {place} is on an open rim, with a face on one side only; there is no second face to bevel to"))) };
        let r1 = f.grow(t1);
        let r2 = f.grow(t2);
        let (n1, n2) = (f.regions[r1].n, f.regions[r2].n);
        let bend = acos(js_max(-1.0, js_min(1.0, dot(&n1, &n2))));
        if r1 == r2 || !(bend >= MIN_BEND_DEG * DEG) {
            return Err(refuse(format!("the faces at {place} are flat across this edge; there is nothing to bevel")));
        }
        let u = unit(&sub(pb, pa));
        let inward = |n: &Vec3, t: u32| -> Vec3 {
            let i = unit(&cross(n, &u));
            let c = m.tris[t as usize].v.into_iter().find(|v| *v != a && *v != b).unwrap_or(a);
            if dot(&i, &sub(pos(c), pa)) >= 0.0 { i } else { scale(&i, -1.0) }
        };
        bevelled.set(key, edges.len());
        edges.push(Edge { a, b, path: vec![a, b], u, t1, r1, r2, i1: inward(&n1, t1), i2: inward(&n2, t2), bend });
    }
    // The faces beside the edges first: after that every edge at an end of one has at most two faces.
    f.bad.check(edges.iter().flat_map(|e| [e.r1, e.r2]).flat_map(|r| f.regions[r].tris.iter().copied()), "the mesh", what)?;
    let softened = soft && f.soften(&edges.iter().flat_map(|e| [e.r1, e.r2]).collect(), what);
    let (edges, through) = straight_spans(&f, &edges, &mut bevelled);

    // The vertices the bevel reaches, each with its bevelled edges.
    let mut joints: JsMap<u32, Joint> = JsMap::new();
    let mut touched: BTreeSet<usize> = BTreeSet::new();
    for (v, es) in edges_at(&edges) {
        let p = at(pos(v));
        let round = corners.get(&v).map_or(&[][..], |l| l);
        let mut around: JsSet<usize> = JsSet::new();
        for t in round {
            around.add(f.grow(*t));
        }
        if es.len() >= 4 || (es.len() == 3 && around.len() != 3) {
            if let Some(ring) = if far.more { ring_of(&f, v, &es, &edges, &bevelled) } else { None } {
                touched.extend(around.iter());
                joints.set(v, Joint { v, edges: es, plane: [0.0; 3], smooth: false, notch: None, cap: None, ring: Some(ring) });
                continue;
            }
            let more = if es.len() == 3 { format!(" and {} plain one{}", around.len() as i64 - 3, if around.len() == 4 { "" } else { "s" }) } else { String::new() };
            return Err(corner(format!("this version can't bevel a corner where {} beveled edges{more} meet, at {p}", es.len()), v));
        }
        // Past a lone end at a corner of four faces or more only the two faces next to the edge's own change.
        if es.len() == 1 && around.iter().filter(|r| !edges[es[0]].beside(**r)).count() > 1 {
            if !far.allow {
                far.met.set(true);
                return Err(refuse(format!("the beveled edge ends at {p}, a corner of {} faces", around.len())));
            }
            let (cap, plane) = far_end(&f, v, &edges[es[0]]).map_err(|why| refuse(format!("the beveled edge ends at {p}, {why}")))?;
            touched.extend(cap.faces);
            joints.set(v, Joint { v, edges: es, plane, smooth: false, notch: None, cap: Some(cap), ring: None });
            continue;
        }
        touched.extend(around.iter());
        if es.len() == 3 {
            // A corner of three faces, each beside two of the edges: each face's two cut lines must meet inside it, so its corner
            // there turns less than a straight angle.
            for &r in around.iter() {
                let two: Vec<&Edge> = es.iter().map(|i| &edges[*i]).filter(|e| e.beside(r)).collect();
                let turns = |e: &Edge, f: &Edge| dot(&f.away(v), &e.into(r)) > 1e-6 && dot(&e.away(v), &f.into(r)) > 1e-6;
                if two.len() != 2 || !turns(two[0], two[1]) {
                    return Err(corner(format!("this version can't bevel the corner at {p}, as a face there turns inwards at it; the join of two parts is rounded by fillet_parts, before they are united"), v));
                }
            }
            joints.set(v, Joint { v, edges: es, plane: [0.0; 3], smooth: false, notch: None, cap: None, ring: None });
            continue;
        }
        if es.len() == 1 {
            let e = &edges[es[0]];
            let others: Vec<usize> = around.iter().copied().filter(|r| !e.beside(*r)).collect();
            let Some(&end) = others.first() else {
                if far.more && round.iter().flat_map(|t| m.tris[*t as usize].v).all(|x| x == v || uses.get(&key_of(v, x)).is_some_and(|l| l.len() == 2)) {
                    // The crease goes on: the strip ends square across it, closed by a flat face.
                    let (u, convex) = (e.away(v), dot(&f.regions[e.r1].n, &e.i2) < 0.0);
                    let cap = JointCap { faces: [e.r1, e.r2], next: [v; 2], dir: [e.i1, e.i2], per: [1.0; 2], past: vec![], on: true };
                    joints.set(v, Joint { v, edges: es, plane: if convex { u } else { scale(&u, -1.0) }, smooth: false, notch: None, cap: Some(cap), ring: None });
                    continue;
                }
                let Some(plane) = (if far.more { rim_end(&f, v, e) } else { None }) else { return Err(refuse(format!("the bevel stops partway along a crease at {p}; bevel the crease on past that point, or end it at a corner"))) };
                joints.set(v, Joint { v, edges: es, plane, smooth: false, notch: None, cap: None, ring: None });
                continue;
            };
            // The end section lies in the end face's plane, so that face must be flat at the corner.
            if f.regions[end].soft && round.iter().any(|t| f.region_of[*t as usize] == Some(end) && f.facet_of[*t as usize] != 0) {
                return Err(refuse(format!("the beveled edge ends at {p}, in a face that is not flat there; this version ends a bevel only in a flat face, so bevel on along one of that face's edges")));
            }
            let plane = f.regions[end].n;
            if !(dot(&plane, &e.u).abs() > 1e-6) {
                return Err(refuse(format!("the face at the end of the beveled edge at {p} runs along the edge, so the bevel can't end in it")));
            }
            joints.set(v, Joint { v, edges: es, plane, smooth: false, notch: None, cap: None, ring: None });
            continue;
        }
        let (e, g) = (&edges[es[0]], &edges[es[1]]);
        let u_in = if e.b == v { e.u } else { scale(&e.u, -1.0) };
        let u_out = g.away(v);
        let s = add(&u_in, &u_out);
        if !(len(&s) > 1e-6) {
            return Err(refuse(format!("the two beveled edges at {p} fold back on each other; leave one of them out")));
        }
        let turn = acos(js_max(-1.0, js_min(1.0, dot(&u_in, &u_out))));
        joints.set(v, Joint { v, edges: es, plane: unit(&s), smooth: turn < SMOOTH_CREASE_DEG * DEG, notch: None, cap: None, ring: None });
    }
    touched.extend(edges.iter().flat_map(|e| [e.r1, e.r2]));
    f.bad.check(touched.iter().flat_map(|r| f.regions[*r].tris.iter().copied()), "the mesh", what)?;
    let Faces { regions, region_of, facet_of, faces, .. } = f;
    let pairs = if by_faces { OnceCell::new() } else { OnceCell::from(JsMap::new()) };
    let mut plan = Plan { m: m.clone(), edges, regions, region_of, facet_of, softened, joints, through, touched: touched.into_iter().collect(), faces, pairs, bevelled, uses: uses.clone(), around: corners.clone() };
    for i in 0..plan.touched.len() {
        let r = plan.touched[i];
        let mut loops = region_loops_in(m, &uses, &plan.regions[r].tris.iter().copied().collect::<JsSet<u32>>(), what)?;
        // The outer loop goes round the face's own way, a hole's the other.
        let n = plan.regions[r].n;
        let outer = |l: &Vec<u32>| dot(&newell(&l.iter().map(|v| sub(pos(*v), pos(l[0]))).collect::<Vec<_>>()), &n) > 0.0;
        let k = if loops.len() == 1 { Some(0) } else { loops.iter().position(outer).filter(|k| !loops[k + 1..].iter().any(outer)) };
        let Some(k) = k else {
            let p = loops.first().and_then(|l| l.first()).map_or([0.0; 3], |v| *pos(*v));
            return Err(refuse(format!("the outline of the face by {} that the bevel cuts back can't be told from its holes; check the faces there all face out", at(&p))));
        };
        plan.regions[r].loop_ = loops.remove(k);
        plan.regions[r].holes = loops;
    }
    // Chain corners where the faces round the corner lead from one edge's face to the other's across plain edges (one at a corner
    // of three faces, more where plain faces lie between): where the two strips can't share a mitred end (worked out in build, as
    // it needs the profile), they end on the plain edges, notched or on one shared point.
    let mut notches: Vec<(u32, JointNotch)> = vec![];
    for j in plan.joints.values().filter(|j| j.edges.len() == 2) {
        let (e, g) = (&plan.edges[j.edges[0]], &plan.edges[j.edges[1]]);
        let around: HashSet<usize> = plan.round(j.v).iter().filter_map(|t| plan.region(*t)).collect();
        if let Some(fan) = fan_of(&plan, j.v, e, g, &around) {
            notches.push((j.v, fan));
        } else if around.iter().any(|r| !e.beside(*r) && !g.beside(*r)) {
            return Err(corner(format!("the two beveled edges at {} can't turn the corner there, as the faces between them don't meet both strips at the same points", at(pos(j.v))), j.v));
        }
    }
    for (v, fan) in notches {
        if let Some(j) = plan.joints.get_mut(&v) {
            j.notch = Some(fan);
        }
    }
    // A lone end at an inner corner: the end face runs on into a face beside the edge (its plane cuts that face's inside, not
    // along its outline), so the border point there would have nowhere to slide. No width gives that.
    for j in plan.joints.values().filter(|j| j.edges.len() == 1 && j.cap.is_none()) {
        let e = &plan.edges[j.edges[0]];
        // The corner next along the edge from the end (on a span, the first corner in line).
        let other = e.next(j.v);
        for (r, i) in [(e.r1, &e.i1), (e.r2, &e.i2)] {
            let l = plan.regions[r].loop_with(j.v);
            let k = place_of(l, j.v).unwrap_or(0);
            let after = l[(k + 1) % l.len()];
            let x = if after == other { l[(k + l.len() - 1) % l.len()] } else { after };
            let d = sub(i, &scale(&e.u, dot(i, &j.plane) / dot(&e.u, &j.plane)));
            if !(dot(&d, &sub(pos(x), pos(j.v))) > 0.0) {
                return Err(refuse(format!(
                    "the beveled edge ends at the inner corner at {}, where the face at its end runs on into the face beside it; this version ends a bevel only at an outer corner, so bevel on round that corner or leave that edge out",
                    at(pos(j.v))
                )));
            }
        }
    }
    Ok(plan)
}
