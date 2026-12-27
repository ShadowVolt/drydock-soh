// SPDX-License-Identifier: MIT
//! Lighting a mesh again after an edit: the corners at the points that moved get new normals, smoothed as the part was
//! before. The normals are the only marks there are: an edge is sharp at an end where the corners on its two sides differ,
//! and smooth where they share one. So an edge that was there keeps what its normals showed, however far the edit bends it,
//! and faces lit flat stay flat. SMOOTH_CREASE_DEG decides for the edges that showed nothing: those the edit made, and
//! those between two faces in one plane, where sharp and smooth look the same. Every other corner keeps its bytes.
//! `relight_marked` changes the marks themselves (build/hull/shade.rs: Mark Sharp, Clear Sharp, Shade Smooth, Shade Flat).

// The comparisons are the original's, NaN and all.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::format::clamp::FaceOf;
use crate::format::errors::SohError;
use crate::geometry::normals::{face_facing, flat_normals, smooth_normals_told, SmoothNormalsOpts, SmoothNormalsOptsVote, Welder, SMOOTH_CREASE_DEG};
use crate::geometry::rasterise::{each_tri, fuzzy_eq, mesh_tris, tri_collapsed, tri_normal, Tri, FUZZ};
use crate::js::jsmath::{atan2, cos};
use crate::js::map::JsMap;
use crate::mesh::{Columns, Mesh, MeshBuilder};
use crate::model::index::QuickMap;
use crate::planned::Makers;
use crate::vec3::{cross, dot, length_hypot, sub, unit_div_hypot as unit, Bounds, Moved, Vec3};
use std::f64::consts::PI;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// STALE_DEG: a stored normal further than this from the one relightAround would give is stale. 25.
pub const STALE_DEG: f64 = 25.0;

/// Two stored normals within this many degrees of each other count as one (a face lit flat, an edge left smooth).
pub const SAME_DEG: f64 = 1.0;

fn cos_deg(deg: f64) -> f64 {
    cos((deg * PI) / 180.0)
}

pub(crate) fn cos_same() -> f64 {
    cos_deg(SAME_DEG)
}

/// A corner normal is lit from behind when its dot with its triangle's own normal is below this: cos 95 degrees, a normal tipped more than 5 degrees past side-on.
pub fn behind_dot() -> f64 {
    cos_deg(95.0)
}

#[derive(Clone)]
pub struct StaleCornersResult {
    pub count: f64,
    pub faces: f64,
    pub points: Vec<Vec3>,
}

/// `after` with the stored normal of every corner at every point of each touched face recomputed; every face with no corner at such a point is returned as the same object.
pub fn relight_around(before: &Arc<Mesh>, after: &Arc<Mesh>, moved: &[Moved]) -> Result<Arc<Mesh>, SohError> {
    let mut to_w = Welder::new();
    let mut froms_at: Vec<Vec<Vec3>> = vec![];
    for m in moved {
        let id = to_w.id(&m.to) as usize;
        if id == froms_at.len() {
            froms_at.push(vec![m.from]);
        } else if !froms_at[id].iter().any(|q| fuzzy_eq(q, &m.from)) {
            froms_at[id].push(m.from);
        }
    }
    let mut back = PointMap::new();
    let mut fwd = PointMap::new();
    for m in moved {
        fwd.set(&m.from, || m.to);
        back.set(&m.to, || to_w.find(&m.to).unwrap_or(0));
    }
    let pos = after.shape.pos.view();
    let touched: Vec<u32> = (0..after.faces()).filter(|f| pos.iter_of(after.corners(*f)).any(|p| back.get(p).is_some())).collect();
    if touched.is_empty() {
        return Ok(after.clone());
    }
    relight(before, after, &touched, Some(&Follow { froms_at: &froms_at, back: &back, fwd: &fwd }), false)
}

/// What relighting would make of a mesh, and which corners it is about.
pub struct Relit {
    pub lit: Arc<Mesh>,
    /// By corner: its normal is far from what its faces say.
    pub stale: Vec<bool>,
    /// By corner: its normal looks behind its face.
    pub behind: Vec<bool>,
    /// By face: it is shaded flat.
    pub flat: Vec<bool>,
}

/// The mesh lit again, and which corners that changes; only `only`'s faces when given.
pub fn relit_corners(faces: &Arc<Mesh>, only: Option<&[u32]>) -> Result<Relit, SohError> {
    let all: Vec<u32>;
    let relit = match only {
        Some(o) => o,
        None => {
            all = (0..faces.faces()).collect();
            &all
        }
    };
    let lit = relight(faces, faces, relit, None, true)?;
    let (pos, nrm, new) = (faces.shape.pos.view(), faces.nrm.view(), lit.nrm.view());
    let read = only.map(|only| {
        let mut read = PointMap::new();
        for f in only {
            pos.iter_of(faces.corners(*f)).for_each(|p| read.set(p, || ()));
        }
        read
    });
    let (behind_dot, cos_stale) = (behind_dot(), cos_deg(STALE_DEG));
    let n = faces.corners_len();
    let (mut stale, mut behind) = (vec![false; n], vec![false; n]);
    for (t, ps) in mesh_tris(faces).enumerate() {
        if tri_collapsed(&ps) {
            continue;
        }
        let tn = tri_normal(&ps);
        for (k, p) in ps.iter().enumerate() {
            let c = 3 * t + k;
            if read.as_ref().is_some_and(|r| r.get(p).is_none()) {
                continue;
            }
            let v = nrm.at(c as u32);
            behind[c] = dot(v, &tn) < behind_dot;
            stale[c] = !behind[c] && !(dot(&unit(v), &unit(new.at(c as u32))) >= cos_stale);
        }
    }
    let same = cos_same();
    let flat = (0..faces.faces()).map(|f| lit_flat((faces, f), same)).collect();
    Ok(Relit { lit, stale, behind, flat })
}

/// The corners of `faces` whose stored normal is more than STALE_DEG from the one relightAround gives them with every point moved (relitCorners).
pub fn stale_corners(faces: &Arc<Mesh>) -> Result<StaleCornersResult, SohError> {
    let stale = relit_corners(faces, None)?.stale;
    let pos = faces.shape.pos.view();
    let points: Vec<Vec3> = stale.iter().zip(pos.iter()).filter(|x| *x.0).map(|x| *x.1).collect();
    let hit = (0..faces.faces()).filter(|f| faces.corners(*f).any(|c| stale[c as usize])).count();
    Ok(StaleCornersResult { count: points.len() as f64, faces: hit as f64, points })
}

/// How many corners store a normal more than STALE_DEG from what relightAround gives them with every point moved.
pub fn stale_normal_corners(faces: &Arc<Mesh>) -> Result<f64, SohError> {
    Ok(stale_corners(faces)?.count)
}

// ------------------------------------------------------------------ the parts

/// Values by place: points within the weld distance are one, and the first value given stays.
struct PointMap<T> {
    w: Welder,
    vals: Vec<T>,
    around: Bounds,
}

impl<T: Copy> PointMap<T> {
    fn new() -> PointMap<T> {
        PointMap { w: Welder::new(), vals: vec![], around: Bounds { min: [f64::INFINITY; 3], max: [f64::NEG_INFINITY; 3] } }
    }

    fn set(&mut self, p: &Vec3, v: impl FnOnce() -> T) {
        if self.w.id(p) as usize == self.vals.len() {
            self.vals.push(v());
            for k in 0..3 {
                if p[k] < self.around.min[k] {
                    self.around.min[k] = p[k];
                }
                if p[k] > self.around.max[k] {
                    self.around.max[k] = p[k];
                }
            }
        }
    }

    /// The number of a point's place.
    fn place(&self, p: &Vec3) -> Option<u32> {
        let far = (0..3).any(|k| p[k] < self.around.min[k] - 2.0 * FUZZ || p[k] > self.around.max[k] + 2.0 * FUZZ);
        if far { None } else { self.w.find(p) }
    }

    fn get(&self, p: &Vec3) -> Option<T> {
        self.place(p).map(|i| self.vals[i as usize])
    }
}

/// Where the points came from and went.
struct Follow<'a> {
    /// The places the points at one came from, by its number.
    froms_at: &'a [Vec<Vec3>],
    back: &'a PointMap<u32>,
    fwd: &'a PointMap<Vec3>,
}

impl Follow<'_> {
    fn back<'p>(&'p self, p: &'p Vec3) -> &'p [Vec3] {
        self.back.get(p).map_or(std::slice::from_ref(p), |i| &self.froms_at[i as usize])
    }

    fn fwd(&self, p: &Vec3) -> Vec3 {
        self.fwd.get(p).unwrap_or(*p)
    }
}

/// Three numbers of a triangle's corners from the lowest on, its winding kept.
fn cycle_key(ids: [u32; 3]) -> [u32; 3] {
    let k = (0..3).fold(0, |m, i| if ids[i] < ids[m] { i } else { m });
    [ids[k], ids[(k + 1) % 3], ids[(k + 2) % 3]]
}

fn edge_key(a: u32, b: u32) -> u64 {
    u64::from(a.min(b)) << 32 | u64::from(a.max(b))
}

/// Whether every corner of a face has its triangle's own normal.
pub(crate) fn lit_flat((m, f): FaceOf<'_>, cos_same: f64) -> bool {
    lit_flat_at((m, f), each_tri((m, f)), cos_same)
}

/// The same with the triangles at the places given: where they were before an edit that left the normals as they were.
fn lit_flat_at((m, f): FaceOf<'_>, tris: impl Iterator<Item = Tri>, cos_same: f64) -> bool {
    let nrm = m.nrm.view();
    tris.zip(nrm.tris_of(m.tris(f))).all(|(ps, ns)| {
        if tri_collapsed(&ps) {
            return true;
        }
        let n = tri_normal(&ps);
        ns.iter().all(|v| dot(&unit(v), &n) >= cos_same)
    })
}

/// The edges across which corners don't share a normal, each end by itself: the end it is hard at first.
fn hard_ends(m: &Mesh, cos_same: f64) -> Vec<[Vec3; 2]> {
    #[derive(Default)]
    struct Ends {
        lo: Vec<Vec3>,
        hi: Vec<Vec3>,
    }
    let mut w = Welder::new();
    let mut edges: JsMap<u64, Ends> = JsMap::new();
    for (ps, ns) in mesh_tris(m).zip(m.nrm.view().tris()) {
        if tri_collapsed(&ps) {
            continue;
        }
        let ids = ps.map(|p| w.id(&p));
        for k in 0..3 {
            let k2 = (k + 1) % 3;
            if ids[k] == ids[k2] {
                continue;
            }
            let (i, j) = if ids[k] < ids[k2] { (k, k2) } else { (k2, k) };
            let e = edges.get_or_set(edge_key(ids[i], ids[j]), Ends::default);
            e.lo.push(unit(ns[i]));
            e.hi.push(unit(ns[j]));
        }
    }
    let apart = |ns: &[Vec3]| {
        let firsts = if ns.len() > 16 { 1 } else { ns.len() };
        (0..firsts).any(|a| ns[a + 1..].iter().any(|b| !(dot(&ns[a], b) >= cos_same)))
    };
    let mut out = vec![];
    for (key, e) in edges.iter().filter(|x| x.1.lo.len() >= 2) {
        let (lo, hi) = (w.at((key >> 32) as u32), w.at(*key as u32));
        if apart(&e.lo) {
            out.push([lo, hi]);
        }
        if apart(&e.hi) {
            out.push([hi, lo]);
        }
    }
    out
}

/// The angle of a triangle at corner k; normals.rs has the same with the square root in place of `hypot`.
fn corner_angle(t: &Tri, k: usize) -> f64 {
    let (u, v) = (sub(&t[(k + 1) % 3], &t[k]), sub(&t[(k + 2) % 3], &t[k]));
    atan2(length_hypot(&cross(&u, &v)), dot(&u, &v))
}

/// Which way the mesh was smoothed, by which of the two fits the normals it stores at the places asked for: each triangle's
/// normal weighed by its angle, or each face's once, as the game does.
fn smoothing_of(m: &Mesh, at: &dyn Fn(u32) -> bool, cos_same: f64) -> SmoothNormalsOptsVote {
    struct Group {
        n: Vec3,
        by_angle: Vec3,
        by_face: Vec3,
        faces: u32,
        last: u32,
    }
    let mut w = Welder::new();
    let mut groups: Vec<Vec<Group>> = vec![];
    let add = |s: &mut Vec3, v: &Vec3, k: f64| (0..3).for_each(|i| s[i] += v[i] * k);
    let nrm = m.nrm.view();
    for f in 0..m.faces() {
        let mut facing: Option<Vec3> = None;
        for (t, ps) in m.tris(f).zip(each_tri((m, f))) {
            if tri_collapsed(&ps) {
                continue;
            }
            let tn = tri_normal(&ps);
            for (k, p) in ps.iter().enumerate() {
                let c = 3 * t + k as u32;
                if !at(c) {
                    continue;
                }
                let n = unit(nrm.at(c));
                if !(n[0] + n[1] + n[2]).is_finite() {
                    continue;
                }
                let id = w.id(p) as usize;
                if id == groups.len() {
                    groups.push(vec![]);
                }
                let list = &mut groups[id];
                let g = match list.iter().position(|x| dot(&x.n, &n) >= cos_same) {
                    Some(i) => &mut list[i],
                    None => {
                        list.push(Group { n, by_angle: [0.0; 3], by_face: [0.0; 3], faces: 0, last: u32::MAX });
                        let last = list.len() - 1;
                        &mut list[last]
                    }
                };
                add(&mut g.by_angle, &tn, corner_angle(&ps, k));
                if g.last != f {
                    g.last = f;
                    g.faces += 1;
                    add(&mut g.by_face, facing.get_or_insert_with(|| face_facing((m, f))), 1.0);
                }
            }
        }
    }
    let cos_tells = cos((2.0 * PI) / 180.0);
    let (mut by_face, mut by_angle) = (0, 0);
    for g in groups.iter().flatten().filter(|g| g.faces >= 2) {
        let (a, b) = (unit(&g.by_angle), unit(&g.by_face));
        if !(dot(&a, &b) < cos_tells) {
            continue;
        }
        let s = if dot(&g.n, &a) < 0.0 { -1.0 } else { 1.0 };
        if s * dot(&g.n, &b) > s * dot(&g.n, &a) {
            by_face += 1;
        } else {
            by_angle += 1;
        }
    }
    if by_face > by_angle { SmoothNormalsOptsVote::Face } else { SmoothNormalsOptsVote::Angle }
}

/// The edges the crease angle decides for that bend past it: those the edit made, and those of `before` whose faces lay in
/// one plane. `pid` says which of `after`'s corners are at relit points, `was` where each of its triangles was.
fn new_creases(before: &Mesh, after: &Mesh, pid: &[u32], was: &[Source], cos_same: f64) -> Vec<[Vec3; 2]> {
    const NOT_OLD: u64 = u64::MAX;
    struct Edge {
        ends: [Vec3; 2],
        now: Vec<Vec3>,
        then: Vec<Option<Vec3>>,
        from: Vec<u64>,
    }
    let mut w = Welder::new();
    let mut uses: QuickMap<u64, u32> = QuickMap::default();
    for t in mesh_tris(before) {
        let ids = t.map(|p| w.id(&p));
        for k in 0..3 {
            let (a, b) = (ids[k], ids[(k + 1) % 3]);
            if a != b {
                *uses.entry(edge_key(a, b)).or_default() += 1;
            }
        }
    }
    let mut places = Welder::new();
    let mut edges: JsMap<u64, Edge> = JsMap::new();
    for (t, ps) in mesh_tris(after).enumerate() {
        if tri_collapsed(&ps) {
            continue;
        }
        let tn = tri_normal(&ps);
        let was3 = &was[t].was;
        let wn = (!tri_collapsed(was3)).then(|| tri_normal(was3));
        for k in 0..3 {
            let k2 = (k + 1) % 3;
            if pid[3 * t + k] == NOWHERE && pid[3 * t + k2] == NOWHERE {
                continue;
            }
            let (i, j) = (places.id(&ps[k]), places.id(&ps[k2]));
            let was_key = match (w.find(&was3[k]), w.find(&was3[k2])) {
                (Some(a), Some(b)) if a != b && uses.contains_key(&edge_key(a, b)) => edge_key(a, b),
                _ => NOT_OLD,
            };
            let e = edges.get_or_set(edge_key(i, j), || Edge { ends: [ps[k], ps[k2]], now: vec![], then: vec![], from: vec![] });
            e.now.push(tn);
            e.then.push(wn);
            if !e.from.contains(&was_key) {
                e.from.push(was_key);
            }
        }
    }
    let limit = cos_deg(SMOOTH_CREASE_DEG);
    let apart = |ns: &[Vec3], cos: f64| ns.iter().enumerate().any(|(i, x)| ns[i + 1..].iter().any(|y| dot(x, y) < cos));
    let decides = |e: &Edge| {
        // Inner edges a merge joins count as an edge of `before`; open ones it closes make a new edge.
        let from_old = !e.from.contains(&NOT_OLD) && (e.from.len() == 1 || e.from.iter().all(|k| uses.get(k).is_some_and(|n| *n >= 2)));
        let then: Option<Vec<Vec3>> = if from_old { e.then.iter().copied().collect() } else { None };
        then.is_none_or(|then| !apart(&then, cos_same))
    };
    edges.values().filter(|e| e.now.len() >= 2 && apart(&e.now, limit) && decides(e)).map(|e| e.ends).collect()
}

/// Where a triangle was before the edit, and in which face; None when it was in none.
struct Source {
    was: Tri,
    face: Option<u32>,
}

/// The triangles of the mesh before, by their places.
struct BeforeTris {
    w: Welder,
    of: QuickMap<[u32; 3], u32>,
}

impl BeforeTris {
    fn new(m: &Mesh) -> BeforeTris {
        let (mut w, mut of) = (Welder::new(), QuickMap::default());
        for f in 0..m.faces() {
            for t in each_tri((m, f)) {
                of.entry(cycle_key(t.map(|p| w.id(&p)))).or_insert(f);
            }
        }
        BeforeTris { w, of }
    }

    fn source_of(&self, t: &Tri, follow: &Follow<'_>) -> Source {
        let cs = [follow.back(&t[0]), follow.back(&t[1]), follow.back(&t[2])];
        let ids = cs.map(|c| c.iter().map(|p| self.w.find(p)).collect::<Vec<_>>());
        for (a, i) in cs[0].iter().zip(&ids[0]) {
            for (b, j) in cs[1].iter().zip(&ids[1]) {
                for (c, k) in cs[2].iter().zip(&ids[2]) {
                    let (Some(i), Some(j), Some(k)) = (*i, *j, *k) else { continue };
                    if let Some(f) = self.of.get(&cycle_key([i, j, k])) {
                        return Source { was: [*a, *b, *c], face: Some(*f) };
                    }
                }
            }
        }
        Source { was: [cs[0][0], cs[1][0], cs[2][0]], face: None }
    }
}

/// Some faces of a mesh, or the mesh itself for all of them.
fn some_faces(m: &Arc<Mesh>, faces: &[u32]) -> Arc<Mesh> {
    if faces.len() == m.faces() as usize {
        return m.clone();
    }
    let tris = faces.iter().map(|f| m.tris(*f).len()).sum();
    let mut b = MeshBuilder::new(tris, faces.len());
    for f in faces {
        b.copy_face(m, *f);
    }
    b.finish(None)
}

/// Whether two faces are the same bit for bit: what the original asks as "the very same object".
fn same_face((a, f): FaceOf<'_>, (b, g): FaceOf<'_>) -> bool {
    let (ca, cb) = (a.corners(f), b.corners(g));
    ca.len() == cb.len()
        && a.kind(f) == b.kind(g)
        && a.shape.pos.same_run(ca.clone(), &b.shape.pos, cb.start)
        && a.nrm.same_run(ca.clone(), &b.nrm, cb.start)
        && ca.zip(cb).all(|(x, y)| a.uv.at(x).map(f64::to_bits) == b.uv.at(y).map(f64::to_bits) && a.trailer(x) == b.trailer(y))
        && a.attr(f) == b.attr(g)
        && a.face_edges(f) == b.face_edges(g)
}

/// The faces of a mesh by their first corner, to ask whether it has a very face.
struct KeptFaces<'a> {
    m: &'a Mesh,
    by_first: QuickMap<[u64; 3], Vec<u32>>,
}

impl KeptFaces<'_> {
    fn first((m, f): FaceOf<'_>) -> Option<[u64; 3]> {
        let c = m.corners(f);
        (!c.is_empty()).then(|| m.shape.pos.view().at(c.start).map(f64::to_bits))
    }

    fn new(m: &Mesh) -> KeptFaces<'_> {
        let mut by_first: QuickMap<[u64; 3], Vec<u32>> = QuickMap::default();
        for f in 0..m.faces() {
            if let Some(k) = Self::first((m, f)) {
                by_first.entry(k).or_default().push(f);
            }
        }
        KeptFaces { m, by_first }
    }

    fn has(&self, face: FaceOf<'_>) -> bool {
        Self::first(face).and_then(|k| self.by_first.get(&k)).is_some_and(|l| l.iter().any(|g| same_face(face, (self.m, *g))))
    }
}

/// How often `settled` smooths again at most.
const SETTLE_ROUNDS: u32 = 8;

/// The mesh smoothed with no crease angle, its fans cut at `creases` and at the ends `sharp`. A corner too far round from the
/// others of its fan (over 89 degrees) can't share their normal and takes its own; its edges are then sharp there, so the
/// fan is cut at them and smoothed again without it, up to `rounds` times. Without that the others would keep leaning
/// towards a face they no longer run on into, and a later relighting, which reads the sharp edges, would light them otherwise.
fn settled(faces: &Arc<Mesh>, points: &PointMap<()>, creases: Vec<[Vec3; 2]>, sharp: Vec<[Vec3; 2]>, vote: SmoothNormalsOptsVote, rounds: u32) -> Result<Arc<Mesh>, SohError> {
    let mut opts = SmoothNormalsOpts { crease_deg: Some(180.0), sharp_edges: Some(creases), sharp_ends: Some(sharp), vote: Some(vote), ..SmoothNormalsOpts::default() };
    let mut left = rounds;
    loop {
        let (smooth, parted) = smooth_normals_told(faces, &opts)?;
        if !parted || left == 0 {
            return Ok(smooth);
        }
        left -= 1;
        let mut w = Welder::new();
        let mut cut: std::collections::HashSet<[u32; 2]> = Default::default();
        for [x, y] in opts.sharp_edges.iter().flatten() {
            let (i, j) = (w.id(x), w.id(y));
            cut.extend([[i, j], [j, i]]);
        }
        for [x, y] in opts.sharp_ends.iter().flatten() {
            cut.insert([w.id(x), w.id(y)]);
        }
        let mut more = hard_ends(&smooth, cos_same());
        more.retain(|[x, y]| points.place(x).is_some() && cut.insert([w.id(x), w.id(y)]));
        if more.is_empty() {
            return Ok(smooth);
        }
        opts.sharp_ends.get_or_insert_default().extend(more);
    }
}

/// The number of a corner that is at no relit point.
const NOWHERE: u32 = u32::MAX;

/// The faces with a corner at a point of `relit` lit again there. `follow` is None when nothing moved and `before` is
/// `after`; with `whole_vote` the whole mesh tells how it was smoothed.
fn relight(before: &Arc<Mesh>, after: &Arc<Mesh>, relit: &[u32], follow: Option<&Follow<'_>>, whole_vote: bool) -> Result<Arc<Mesh>, SohError> {
    let pos = after.shape.pos.view();
    let mut points = PointMap::new();
    let mut was_at = PointMap::new();
    for i in relit {
        for p in pos.iter_of(after.corners(*i)) {
            points.set(p, || ());
            if let Some(x) = follow {
                x.back(p).iter().for_each(|q| was_at.set(q, || ()));
            }
        }
    }
    if points.vals.is_empty() {
        return Ok(after.clone());
    }
    let same = cos_same();
    let near: Vec<u32> = (0..after.faces()).filter(|f| pos.iter_of(after.corners(*f)).any(|p| points.place(p).is_some())).collect();
    let was_at = if follow.is_some() { &was_at } else { &points };
    let old = match follow {
        None => before.clone(),
        Some(_) => {
            let pos = before.shape.pos.view();
            let kept: Vec<u32> = (0..before.faces()).filter(|f| pos.iter_of(before.corners(*f)).any(|p| was_at.place(p).is_some())).collect();
            some_faces(before, &kept)
        }
    };
    let faces = some_faces(after, &near);
    let pid: Vec<u32> = faces.shape.pos.view().iter().map(|p| points.place(p).unwrap_or(NOWHERE)).collect();
    // Where each triangle was, looked up once.
    let was: Vec<Source> = match follow {
        None => mesh_tris(&faces).map(|t| Source { was: t, face: None }).collect(),
        Some(x) => {
            let before = BeforeTris::new(&old);
            mesh_tris(&faces).map(|t| before.source_of(&t, x)).collect()
        }
    };
    let mut sharp = vec![];
    for [x, y] in hard_ends(&old, same) {
        let [p, q] = follow.map_or([x, y], |f| [f.fwd(&x), f.fwd(&y)]);
        if points.place(&p).is_some() {
            sharp.push([p, q]);
        }
    }
    let creases = if follow.is_some() { new_creases(&old, &faces, &pid, &was, same) } else { vec![] };
    let old_pos = old.shape.pos.view();
    let vote = smoothing_of(&old, &|c| whole_vote || was_at.place(old_pos.at(c)).is_some(), same);
    let smooth = settled(&faces, &points, creases, sharp, vote, if follow.is_some() { SETTLE_ROUNDS } else { 0 })?;
    let flat_of = flat_normals(&faces);
    let kept = follow.map(|_| KeptFaces::new(&old));
    let flat: Vec<bool> = (0..faces.faces())
        .map(|f| {
            if kept.as_ref().is_none_or(|k| k.has((&faces, f))) {
                return lit_flat((&faces, f), same);
            }
            let from = || faces.tris(f).map(|t| was[t as usize].face);
            if from().any(|x| x.is_none()) {
                // Cut otherwise by the edit: its corners have the normals from before, so it is judged where it was. A face
                // that was nowhere (grown out of an edge) is judged where it is.
                let places = each_tri((&faces, f)).zip(faces.tris(f)).map(|(now, t)| {
                    let then = was[t as usize].was;
                    if tri_collapsed(&then) { now } else { then }
                });
                return lit_flat_at((&faces, f), places, same);
            }
            let mut last = None;
            from().flatten().all(|g| last.replace(g) == Some(g) || lit_flat((&old, g), same))
        })
        .collect();
    // Corners that share a place and a new normal turn together, to the side the stored ones were on.
    let (nrm, new, flat_nrm) = (faces.nrm.view(), smooth.nrm.view(), flat_of.nrm.view());
    let group = |c: u32| (pid[c as usize], new.at(c).map(|x| if x.is_nan() { f64::NAN.to_bits() } else { (x + 0.0).to_bits() }));
    let mut turn: QuickMap<(u32, [u64; 3]), f64> = QuickMap::default();
    for f in (0..faces.faces()).filter(|f| !flat[*f as usize]) {
        for t in faces.tris(f) {
            let was3 = &was[t as usize].was;
            if tri_collapsed(was3) {
                continue;
            }
            let tn = tri_normal(was3);
            for c in (3 * t..3 * t + 3).filter(|c| pid[*c as usize] != NOWHERE) {
                let d = dot(&unit(nrm.at(c)), &tn);
                if d.is_finite() {
                    *turn.entry(group(c)).or_default() += d;
                }
            }
        }
    }
    let mut out: Vec<(u32, Vec3)> = vec![];
    for (j, i) in near.iter().enumerate() {
        let flat = flat[j];
        for (c, to) in faces.corners(j as u32).zip(after.corners(*i)) {
            if pid[c as usize] == NOWHERE {
                continue;
            }
            let n = if flat { *flat_nrm.at(c) } else { *new.at(c) };
            let turns = !flat && turn.get(&group(c)).is_some_and(|d| *d < 0.0);
            out.push((to, if turns { n.map(|x| -x) } else { n }));
        }
    }
    let mut c = Columns { nrm: after.nrm.set(out), ..Columns::of(after) };
    c.set_hints(near.iter().map(|f| (*f, None)));
    Ok(c.finish(Some(after)))
}

// ------------------------------------------------------------------ marks changed by hand

/// Which marks of a mesh are to change.
pub(crate) struct Remark {
    /// By face: lit flat, each triangle by itself.
    pub flat: Vec<bool>,
    /// By face: every corner gets a new normal. A corner of another face gets one only where the corners it shares its
    /// normal with change, so a normal set by another program stays where nothing about it was asked.
    pub whole: Vec<bool>,
    /// Edges to make sharp, and to make smooth.
    pub sharp: Vec<[Vec3; 2]>,
    pub smooth: Vec<[Vec3; 2]>,
}

/// The ends where a sharp edge can't show: it is sharp at its other end, and here the faces on its two sides are joined
/// round it by smooth edges, so they share a normal all the same. Sharp edges meeting it later part them. As `hard_ends`
/// gives them, the end it doesn't show at first. An end where the edge itself is what joins its two sides is a smooth one,
/// as at the foot of a cone's sides, whose tip alone is sharp.
fn hidden_ends(m: &Mesh, hard: &[[Vec3; 2]]) -> Vec<[Vec3; 2]> {
    let mut w = Welder::new();
    let ends: std::collections::HashSet<[u32; 2]> = hard.iter().map(|[x, y]| [w.id(x), w.id(y)]).collect();
    // By place: the edges that may be such, by their other ends.
    let mut may: JsMap<u32, Vec<u32>> = JsMap::new();
    for [x, y] in hard {
        let (x, y) = (w.id(x), w.id(y));
        if !ends.contains(&[y, x]) {
            may.get_or_set(y, Vec::new).push(x);
        }
    }
    if may.is_empty() {
        return vec![];
    }
    // The triangles there, each by the other ends of its two edges.
    let mut round: QuickMap<u32, Vec<[u32; 2]>> = QuickMap::default();
    for t in mesh_tris(m) {
        let ids = t.map(|p| w.id(&p));
        if ids[0] == ids[1] || ids[1] == ids[2] || ids[2] == ids[0] {
            continue;
        }
        for k in 0..3 {
            if may.has(&ids[k]) {
                round.entry(ids[k]).or_default().push([ids[(k + 1) % 3], ids[(k + 2) % 3]]);
            }
        }
    }
    let mut out = vec![];
    for (at, others) in may.iter() {
        let Some(tris) = round.get(at) else { continue };
        // How many groups the triangles make, joined over every edge not cut.
        let groups = |more: &[u32]| {
            let mut up: Vec<usize> = (0..tris.len()).collect();
            fn root(up: &[usize], mut i: usize) -> usize {
                while up[i] != i {
                    i = up[i];
                }
                i
            }
            let mut first: QuickMap<u32, usize> = QuickMap::default();
            let mut n = tris.len();
            for (i, t) in tris.iter().enumerate() {
                for e in t.iter().filter(|e| !ends.contains(&[*at, **e]) && !more.contains(e)) {
                    let (a, b) = (root(&up, *first.entry(*e).or_insert(i)), root(&up, i));
                    if a != b {
                        up[a.max(b)] = a.min(b);
                        n -= 1;
                    }
                }
            }
            n
        };
        if groups(others) == groups(&[]) {
            out.extend(others.iter().map(|x| [w.at(*at), w.at(*x)]));
        }
    }
    out
}

/// The mesh with marks changed: the corners at the edges named, and those of the faces lit whole, get the normals that
/// the marks then give. Normals alone change.
pub(crate) fn relight_marked(m: &Arc<Mesh>, r: &Remark) -> Result<Arc<Mesh>, SohError> {
    let same = cos_same();
    let pos = m.shape.pos.view();
    let mut points = PointMap::new();
    r.sharp.iter().chain(&r.smooth).flatten().for_each(|p| points.set(p, || ()));
    for f in (0..m.faces()).filter(|f| r.whole[*f as usize]) {
        pos.iter_of(m.corners(f)).for_each(|p| points.set(p, || ()));
    }
    let near: Vec<u32> = (0..m.faces()).filter(|f| pos.iter_of(m.corners(*f)).any(|p| points.place(p).is_some())).collect();
    if near.is_empty() {
        return Ok(m.clone());
    }
    let faces = some_faces(m, &near);
    let pid: Vec<u32> = faces.shape.pos.view().iter().map(|p| points.place(p).unwrap_or(NOWHERE)).collect();

    // The sharp ends there: those that show, those that can't, and the new ones, but for the ones made smooth.
    let hard = hard_ends(&faces, same);
    let hidden = hidden_ends(&faces, &hard);
    let mut w = Welder::new();
    let mut soft: std::collections::HashSet<[u32; 2]> = Default::default();
    for [x, y] in &r.smooth {
        let (i, j) = (w.id(x), w.id(y));
        soft.extend([[i, j], [j, i]]);
    }
    let mut sharp: Vec<[Vec3; 2]> = hard.into_iter().chain(hidden).filter(|[x, y]| points.place(x).is_some() && !soft.contains(&[w.id(x), w.id(y)])).collect();
    sharp.extend(r.sharp.iter().flat_map(|[x, y]| [[*x, *y], [*y, *x]]));
    let vote = smoothing_of(&faces, &|c| pid[c as usize] != NOWHERE, same);
    let smooth = settled(&faces, &points, vec![], sharp, vote, SETTLE_ROUNDS)?;
    let flat_of = flat_normals(&faces);

    let (nrm, new, flat_nrm) = (faces.nrm.view(), smooth.nrm.view(), flat_of.nrm.view());
    let group = |c: u32| (pid[c as usize], new.at(c).map(|x| if x.is_nan() { f64::NAN.to_bits() } else { (x + 0.0).to_bits() }));
    // Corners lit from behind stay so where no face is lit whole, as an edit leaves them.
    let mut turn: QuickMap<(u32, [u64; 3]), f64> = QuickMap::default();
    let mut lit: Vec<bool> = vec![];
    for (f, i) in near.iter().enumerate() {
        for (t, ps) in faces.tris(f as u32).zip(each_tri((&faces, f as u32))) {
            let real = !tri_collapsed(&ps);
            lit.push(real);
            if !real || r.whole[*i as usize] {
                continue;
            }
            let tn = tri_normal(&ps);
            for c in (3 * t..3 * t + 3).filter(|c| pid[*c as usize] != NOWHERE) {
                let d = dot(&unit(nrm.at(c)), &tn);
                if d.is_finite() {
                    *turn.entry(group(c)).or_default() += d;
                }
            }
        }
    }
    struct At {
        to: u32,
        was: Vec3,
        new: Vec3,
        whole: bool,
        lit: bool,
    }
    let mut at: JsMap<u32, Vec<At>> = JsMap::new();
    for (f, i) in near.iter().enumerate() {
        let (flat, whole) = (r.flat[*i as usize], r.whole[*i as usize]);
        for (c, to) in faces.corners(f as u32).zip(m.corners(*i)) {
            if pid[c as usize] == NOWHERE {
                continue;
            }
            let n = if flat { *flat_nrm.at(c) } else { *new.at(c) };
            let turns = !flat && turn.get(&group(c)).is_some_and(|d| *d < 0.0);
            let new = if turns { n.map(|x| -x) } else { n };
            at.get_or_set(pid[c as usize], Vec::new).push(At { to, was: unit(nrm.at(c)), new, whole, lit: lit[c as usize / 3] });
        }
    }
    let mut out: Vec<(u32, Vec3)> = vec![];
    for l in at.values() {
        let others = |a: &At| l.iter().enumerate().filter({ let to = a.to; move |(_, b)| b.lit && b.to != to });
        // Written: the faces' own, the corners whose company (those there that share its normal) changes, and the company of
        // one written, so that it still shares the normal.
        let first: Vec<bool> = l.iter().map(|a| a.whole || (a.lit && others(a).any(|(_, b)| (dot(&a.was, &b.was) >= same) != (dot(&a.new, &b.new) >= same)))).collect();
        for (i, a) in l.iter().enumerate() {
            let asked = first[i] || (a.lit && others(a).any(|(j, b)| first[j] && dot(&a.new, &b.new) >= same));
            // One that comes out as it was, but for the rounding of a stored normal, keeps its bytes.
            if asked && !(dot(&a.was, &unit(&a.new)) >= 1.0 - 1e-12) {
                out.push((a.to, a.new));
            }
        }
    }
    out.sort_unstable_by_key(|x| x.0);
    Ok(Columns { nrm: m.nrm.set(out), ..Columns::of(m) }.finish(Some(m)))
}
