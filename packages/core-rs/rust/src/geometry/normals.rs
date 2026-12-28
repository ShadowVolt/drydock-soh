// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Corner normals (geometry/normals.ts): flat ones, and smooth ones with a crease angle. A smooth normal is shared by the
//! corners at a place that hang together over edges bent less than the crease; a fan of them that bends further than the
//! crease as a whole is cut at its sharpest edges, part by part. Fans that fit are left exactly as they are.

// The comparisons are the original's, NaN and all.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::geometry::rasterise::{each_tri, tri_collapsed, tri_normal, Tri};
use crate::js::jsmath::{atan2, cos, hypot3};
use crate::js::jsnum::{js_min, to_js_string};
use crate::js::map::JsMap;
use crate::mesh::Columns;
use crate::model::index::QuickMap;
use crate::vec3::{cross, dot, length as len, sub};
use std::cmp::Ordering;
use std::f64::consts::PI;
use crate::format::clamp::FaceOf;
use crate::format::errors::SohError;
use crate::mesh::Mesh;
use crate::geometry::voids::FuzzyWeld;
use crate::planned::Makers;
use crate::vec3::Vec3;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The crease angle smoothNormals uses unless told otherwise, in degrees: an edge whose two triangles' normals differ by more than this stays sharp.
pub const SMOOTH_CREASE_DEG: f64 = 40.0;

/// cos(89 degrees): a smooth normal further than this from a triangle's own normal is not used for it, and the corner keeps its flat one.
pub fn fallback_min_dot() -> f64 {
    cos((89.0 * PI) / 180.0)
}

/// Gives points within the weld distance of each other one number, in the order they are first seen.
#[derive(Clone, Default)]
pub struct Welder(FuzzyWeld);

impl Welder {
    pub fn new() -> Welder {
        Welder::default()
    }

    /// How many places there are.
    pub fn count(&self) -> usize {
        self.0.count()
    }

    /// A place's first point.
    pub fn at(&self, id: u32) -> Vec3 {
        self.0.at(id)
    }

    /// The number of a point's place, a new one when none is near enough.
    pub fn id(&mut self, p: &Vec3) -> u32 {
        self.0.id_lowest(p)
    }

    /// The number of a point's place if it has one.
    pub fn find(&self, p: &Vec3) -> Option<u32> {
        self.0.find_lowest(p)
    }
}

#[derive(Clone, Default)]
pub struct SmoothNormalsOpts {
    pub crease_deg: Option<f64>,
    pub sharp_edges: Option<Vec<[Vec3; 2]>>,
    pub sharp_ends: Option<Vec<[Vec3; 2]>>,
    pub vote: Option<SmoothNormalsOptsVote>,
    /// Where a flat field, much larger than all else that meets at a corner, meets a bend there, the light is the field's
    /// own and the bend takes up the turn. Off when left out.
    pub keep_flat: Option<bool>,
}

named! {
    pub enum SmoothNormalsOptsVote {
        Angle = "angle",
        Face = "face",
    }
}

/// A face's facing: the unit normal its clockwise winding gives (the front is the side the corners turn clockwise seen from).
pub fn face_facing(face: FaceOf<'_>) -> Vec3 {
    super::rays::face_normal(face)
}

/// Every triangle's corners set to that triangle's own normal, as the game's Flatten does (see lightNormals).
pub fn flat_normals(faces: &Arc<Mesh>) -> Arc<Mesh> {
    let mut out = Vec::with_capacity(faces.corners_len());
    let mut light = vec![];
    for f in 0..faces.faces() {
        light_normals((faces, f), &mut light);
        out.extend(light.iter().flat_map(|n| [*n; 3]));
    }
    with_normals(faces, out)
}

/// Smooth corner normals with a crease angle (auto-smooth).
pub fn smooth_normals(faces: &Arc<Mesh>, opts: &SmoothNormalsOpts) -> Result<Arc<Mesh>, SohError> {
    Ok(smooth_normals_told(faces, opts)?.0)
}

/// The same, and whether some corner took its triangle's own normal because it is too far round from the rest of its fan.
pub(crate) fn smooth_normals_told(faces: &Arc<Mesh>, opts: &SmoothNormalsOpts) -> Result<(Arc<Mesh>, bool), SohError> {
    let crease_deg = opts.crease_deg.unwrap_or(SMOOTH_CREASE_DEG);
    if !(crease_deg.is_finite() && (0.0..=180.0).contains(&crease_deg)) {
        return Err(SohError::new(format!("can't smooth normals: the crease angle must be 0 to 180 degrees, got {}", to_js_string(crease_deg))));
    }
    let min_dot = cos((crease_deg * PI) / 180.0) - 1e-12;
    let mut welder = Welder::new();
    let tris = lit_triangles(faces, opts.vote == Some(SmoothNormalsOptsVote::Face), &mut welder)?;
    let n = welder.count() as u32;
    let key = |a: u32, b: u32| u64::from(a.min(b)) << 32 | u64::from(a.max(b));
    // Each use of an edge by a triangle, edge by edge: the triangle's corners at its lower and its higher place.
    let mut uses: Vec<Use> = Vec::with_capacity(tris.iter().filter(|t| t.joins).count() * 3);
    for (g, t) in tris.iter().enumerate().filter(|x| x.1.joins) {
        for k in 0..3 {
            let (a, b) = (t.ids[k], t.ids[(k + 1) % 3]);
            let (ca, cb) = ((3 * g + k) as u32, (3 * g + (k + 1) % 3) as u32);
            if a != b {
                uses.push(Use { edge: key(a, b), lo: if a < b { ca } else { cb }, hi: if a < b { cb } else { ca } });
            }
        }
    }
    // An edge's uses stay in the triangles' order, told from the corners, so the sort needs no second list.
    uses.sort_unstable_by_key(|u| (u.edge, u.place()));
    // The edges cut at both ends, or at one (1 the lower place's, 2 the higher's).
    let mut cuts: QuickMap<u64, u8> = QuickMap::default();
    for (list, ends) in [(&opts.sharp_edges, false), (&opts.sharp_ends, true)] {
        for [p, q] in list.iter().flatten() {
            let (a, b) = (welder.id(p), welder.id(q));
            if a < n && b < n && a != b {
                *cuts.entry(key(a, b)).or_default() |= match ends {
                    false => 3,
                    true if a < b => 1,
                    true => 2,
                };
            }
        }
    }
    let each_join = |join: &mut dyn FnMut(&Use, &Use, f64, u8)| {
        for list in uses.chunk_by(|a, b| a.edge == b.edge) {
            let cut = cuts.get(&list[0].edge).copied().unwrap_or(0);
            if cut != 3 {
                let (a, b) = (welder.at((list[0].edge >> 32) as u32), welder.at(list[0].edge as u32));
                edge_joins(list, &tris, &a, &b, min_dot, &mut |i, j, d| join(i, j, d, cut));
            }
        }
    };
    let mut fans = Fans { parent: (0..tris.len() as u32 * 3).collect() };
    each_join(&mut |i, j, _, cut| {
        if cut & 1 == 0 {
            fans.union(i.lo, j.lo);
        }
        if cut & 2 == 0 {
            fans.union(i.hi, j.hi);
        }
    });
    let mut sums = vec![Sum::default(); fans.parent.len()];
    for (g, t) in tris.iter().enumerate() {
        let Some(w) = t.w else { continue };
        for (k, w) in w.iter().enumerate() {
            sums[fans.find((3 * g + k) as u32) as usize].add(&t.v, *w);
        }
    }
    let settled = cut_bent_fans(&tris, &each_join, &mut fans, &sums, min_dot);
    let least = fallback_min_dot();
    let mut parted = false;
    let mut out = Vec::with_capacity(faces.corners_len());
    for (g, t) in tris.iter().enumerate() {
        for k in 0..3 {
            let c = (3 * g + k) as u32;
            out.push(match settled.get(&c) {
                _ if t.w.is_none() => t.n,
                Some(n) => *n,
                None => {
                    let s = &sums[fans.find(c) as usize];
                    let l = len(&s.v);
                    let own = s.count < 2 || !(l > 1e-9 * s.total) || dot(&s.v, &t.n) < least * l;
                    parted |= own && s.count >= 2;
                    if own { t.n } else { s.v.map(|x| x / l) }
                }
            });
        }
    }
    if opts.keep_flat == Some(true) {
        keep_flat(&tris, &uses, &welder, &mut out);
    }
    // All of it is done with before the mesh is made: on a large import that is 400 bytes a triangle.
    drop((tris, uses, welder, fans, sums, settled));
    Ok((with_normals(faces, out), parted))
}

// ------------------------------------------------------------------ flat fields

/// Triangles this close to one way, in degrees, and joined edge to edge are one flat field.
const FLAT_DEG: f64 = 0.5;
/// A field lights a corner only where its area is this many times that of the other fields there, so that the strips of a
/// round side, all about one size, stay as they are.
const FLAT_SHARE: f64 = 2.0;

/// Gives the corners that share a normal with a flat field larger than all else there that field's own normal. `out` has
/// the smooth normals, three a triangle.
fn keep_flat(tris: &[Lit], uses: &[Use], welder: &Welder, out: &mut [Vec3]) {
    let area: Vec<f64> = tris
        .iter()
        .map(|t| {
            let [a, b, c] = t.ids.map(|id| welder.at(id));
            len(&cross(&sub(&b, &a), &sub(&c, &a))) / 2.0
        })
        .collect();
    // Who is beside whom: each pair of an edge's users, both ways round.
    let mut beside: Vec<(u32, u32)> = vec![];
    for list in uses.chunk_by(|a, b| a.edge == b.edge).filter(|l| l.len() <= PAIRED_USERS) {
        for (k, i) in list.iter().enumerate() {
            for j in &list[k + 1..] {
                let (a, b) = (i.lo / 3, j.lo / 3);
                beside.extend([(a, b), (b, a)]);
            }
        }
    }
    beside.sort_unstable();
    // Each field is known by its largest triangle, which the others are measured against, so that a fine curve isn't one.
    let flat = cos((FLAT_DEG * PI) / 180.0);
    let mut order: Vec<u32> = (0..tris.len() as u32).filter(|g| tris[*g as usize].w.is_some()).collect();
    order.sort_by(|a, b| area[*b as usize].total_cmp(&area[*a as usize]).then(a.cmp(b)));
    let mut field = vec![u32::MAX; tris.len()];
    let mut size = vec![0.0; tris.len()];
    let mut work = vec![];
    for seed in order {
        if field[seed as usize] != u32::MAX {
            continue;
        }
        field[seed as usize] = seed;
        work.push(seed);
        while let Some(g) = work.pop() {
            size[seed as usize] += area[g as usize];
            for &(_, next) in beside[beside.partition_point(|x| x.0 < g)..].iter().take_while(|x| x.0 == g) {
                let t = &tris[next as usize];
                if field[next as usize] == u32::MAX && t.w.is_some() && dot(&t.n, &tris[seed as usize].n) >= flat {
                    field[next as usize] = seed;
                    work.push(next);
                }
            }
        }
    }
    // The corners that share a normal at a place.
    let shared = |c: u32, out: &[Vec3]| (tris[c as usize / 3].ids[c as usize % 3], out[c as usize].map(f64::to_bits));
    let mut corners: Vec<u32> = (0..tris.len() as u32 * 3).filter(|c| tris[*c as usize / 3].w.is_some()).collect();
    corners.sort_by_cached_key(|c| shared(*c, out));
    let least = fallback_min_dot();
    let mut start = 0;
    while start < corners.len() {
        let key = shared(corners[start], out);
        let end = start + corners[start..].iter().take_while(|c| shared(**c, out) == key).count();
        let group = &corners[start..end];
        start = end;
        let mut here: Vec<u32> = group.iter().map(|c| field[*c as usize / 3]).collect();
        here.sort_unstable();
        here.dedup();
        let all: f64 = here.iter().map(|f| size[*f as usize]).sum();
        let Some(&top) = here.iter().find(|f| here.len() > 1 && size[**f as usize] > FLAT_SHARE * (all - size[**f as usize])) else { continue };
        let n = tris[top as usize].n;
        for &c in group {
            if dot(&n, &tris[c as usize / 3].n) >= least {
                out[c as usize] = n;
            }
        }
    }
}

// ------------------------------------------------------------------ the parts

/// Past this many cuts one after another a fan keeps its own normals.
const MAX_FAN_CUTS: u32 = 64;
/// Bends this close together are cut together.
const EQUAL_BEND: f64 = 1e-9;
/// Up to this many users of an edge each pair is looked at; past it only neighbors round the edge.
const PAIRED_USERS: usize = 16;
/// The most corners and links the cutting goes through in one call; past it fans keep their own normals.
pub const FAN_CUT_WORK: usize = 4_000_000;

/// The normal each of a face's triangles is lit by: its own, or for a collapsed one the face's first real one's.
fn light_normals(f: FaceOf<'_>, out: &mut Vec<Vec3>) {
    let own = |t: Tri| (!tri_collapsed(&t)).then(|| tri_normal(&t));
    let first = each_tri(f).find_map(own).unwrap_or_else(|| face_facing(f));
    out.clear();
    out.extend(each_tri(f).map(|t| own(t).unwrap_or(first)));
}

/// The mesh with other normals, a corner each; new faces, so with no hints.
pub(crate) fn with_normals(m: &Arc<Mesh>, normals: Vec<Vec3>) -> Arc<Mesh> {
    let nrm = m.nrm.set(normals.into_iter().enumerate().map(|(i, n)| (i as u32, n)));
    Columns { nrm, hints: None, ..Columns::of(m) }.finish(Some(m))
}

/// The angle of a triangle at corner k.
fn corner_angle(t: &Tri, k: usize) -> f64 {
    let (a, b) = (sub(&t[(k + 1) % 3], &t[k]), sub(&t[(k + 2) % 3], &t[k]));
    atan2(len(&cross(&a, &b)), dot(&a, &b))
}

/// One triangle of the input.
struct Lit {
    /// Its corners' places.
    ids: [u32; 3],
    /// The normal it is lit by.
    n: Vec3,
    /// The normal it votes with: `n`, or with face votes its face's facing.
    v: Vec3,
    /// None for a triangle that doesn't vote: collapsed, or with two corners welded together. Otherwise its weight at each
    /// corner: the corner's angle, or with face votes its face's share (1 over how many of the face's voting triangles
    /// have a corner there).
    w: Option<Vec3>,
    /// Whether fans go on over its edges: a voter's, and those of a collapsed triangle in a face with a real one.
    joins: bool,
}

fn lit_triangles(m: &Mesh, by_face: bool, welder: &mut Welder) -> Result<Vec<Lit>, SohError> {
    let mut out: Vec<Lit> = Vec::with_capacity(m.corners_len() / 3);
    let mut light = vec![];
    for f in 0..m.faces() {
        light_normals((m, f), &mut light);
        let lit = each_tri((m, f)).any(|t| !tri_collapsed(&t));
        let facing = by_face.then(|| face_facing((m, f)));
        let first = out.len();
        let mut at: JsMap<u32, f64> = JsMap::new();
        for (t, n) in each_tri((m, f)).zip(&light) {
            if let Some(p) = t.iter().find(|p| !p.iter().all(|x| x.is_finite())) {
                let p = p.map(to_js_string).join(", ");
                return Err(SohError::new(format!("can't smooth normals: face {f} has a corner at ({p}), not a finite position")));
            }
            let ids = t.map(|p| welder.id(&p));
            let collapsed = tri_collapsed(&t);
            let votes = !collapsed && ids[0] != ids[1] && ids[1] != ids[2] && ids[2] != ids[0];
            if by_face && votes {
                ids.iter().for_each(|id| *at.get_or_set(*id, || 0.0) += 1.0);
            }
            let w = votes.then(|| [corner_angle(&t, 0), corner_angle(&t, 1), corner_angle(&t, 2)]);
            out.push(Lit { ids, n: *n, v: facing.unwrap_or(*n), w, joins: votes || (lit && collapsed) });
        }
        if by_face {
            for t in out[first..].iter_mut().filter(|t| t.w.is_some()) {
                t.w = Some(t.ids.map(|id| 1.0 / at.get(&id).copied().unwrap_or(1.0)));
            }
        }
    }
    Ok(out)
}

/// A triangle's use of an edge: the edge by its two places, and the triangle's corners there (3 a triangle).
struct Use {
    edge: u64,
    lo: u32,
    hi: u32,
}

impl Use {
    /// The triangle's side it is, 3 t + k: from corner k to the next one.
    fn place(&self) -> u32 {
        let (a, b) = (self.lo.min(self.hi), self.lo.max(self.hi));
        if b - a == 2 { b } else { a }
    }
}

/// Corners that share a normal, each known by its lowest corner.
struct Fans {
    parent: Vec<u32>,
}

impl Fans {
    fn find(&mut self, mut x: u32) -> u32 {
        while self.parent[x as usize] != x {
            let up = self.parent[self.parent[x as usize] as usize];
            self.parent[x as usize] = up;
            x = up;
        }
        x
    }

    fn union(&mut self, a: u32, b: u32) {
        let (a, b) = (self.find(a), self.find(b));
        if a != b {
            self.parent[a.max(b) as usize] = a.min(b);
        }
    }
}

/// Votes added up.
#[derive(Clone, Copy, Default)]
struct Sum {
    v: Vec3,
    total: f64,
    count: u32,
}

impl Sum {
    fn add(&mut self, v: &Vec3, w: f64) {
        (0..3).for_each(|i| self.v[i] += v[i] * w);
        self.total += w;
        self.count += 1;
    }
}

/// The pairs of an edge's users that a fan goes on between, each with the dot of their normals: those bent no more than
/// the crease. With many users (fins on one edge) only neighbors in the order round the edge are looked at.
fn edge_joins(list: &[Use], tris: &[Lit], a: &Vec3, b: &Vec3, min_dot: f64, join: &mut dyn FnMut(&Use, &Use, f64)) {
    let normal = |u: &Use| &tris[u.lo as usize / 3].n;
    let mut pair = |i: &Use, j: &Use| {
        let d = dot(normal(i), normal(j));
        if !(d < min_dot) {
            join(i, j, d);
        }
    };
    if list.len() <= PAIRED_USERS {
        for (k, i) in list.iter().enumerate() {
            list[k + 1..].iter().for_each(|j| pair(i, j));
        }
        return;
    }
    let d0 = sub(b, a);
    let l = len(&d0);
    let e = d0.map(|x| x / l);
    let [ex, ey, ez] = e.map(f64::abs);
    let side = if ex <= ey && ex <= ez {
        [1.0, 0.0, 0.0]
    } else if ey <= ez {
        [0.0, 1.0, 0.0]
    } else {
        [0.0, 0.0, 1.0]
    };
    let c = cross(&e, &side);
    let cl = len(&c);
    let u = c.map(|x| x / cl);
    let w = cross(&e, &u);
    let mut order: Vec<(f64, usize)> = list.iter().enumerate().map(|(s, x)| (atan2(dot(normal(x), &w), dot(normal(x), &u)), s)).collect();
    order.sort_by(|x, y| x.0.partial_cmp(&y.0).unwrap_or(Ordering::Equal).then(x.1.cmp(&y.1)));
    for s in 0..order.len() {
        let (x, y) = (order[s].1, order[(s + 1) % order.len()].1);
        pair(&list[x.min(y)], &list[x.max(y)]);
    }
}

/// A fan, or a part of one, being cut: its corners, and the joins between them with the dot of their normals.
#[derive(Default)]
struct FanPart {
    corners: Vec<u32>,
    links: Vec<(u32, u32, f64)>,
    cuts: u32,
}

/// The normals of the corners in fans that some corner of is lit further from its own triangle than the crease: such a fan
/// is cut at its sharpest bends until each part fits, or is one corner.
fn cut_bent_fans(tris: &[Lit], each_join: &dyn Fn(&mut dyn FnMut(&Use, &Use, f64, u8)), fans: &mut Fans, sums: &[Sum], min_dot: f64) -> QuickMap<u32, Vec3> {
    let mut out: QuickMap<u32, Vec3> = QuickMap::default();
    let mut bent: JsMap<u32, FanPart> = JsMap::new();
    for (g, t) in tris.iter().enumerate().filter(|x| x.1.w.is_some()) {
        for k in 0..3 {
            let r = fans.find((3 * g + k) as u32);
            let s = &sums[r as usize];
            let l = hypot3(s.v[0], s.v[1], s.v[2]);
            if s.count >= 2 && l > 1e-9 * s.total && dot(&s.v, &t.n) < min_dot * l {
                bent.get_or_set(r, FanPart::default);
            }
        }
    }
    if bent.is_empty() {
        return out;
    }
    for c in 0..tris.len() as u32 * 3 {
        if tris[c as usize / 3].joins {
            if let Some(fan) = bent.get_mut(&fans.find(c)) {
                fan.corners.push(c);
            }
        }
    }
    each_join(&mut |i, j, d, cut| {
        for (bit, a, b) in [(1, i.lo, j.lo), (2, i.hi, j.hi)] {
            if cut & bit == 0 {
                if let Some(fan) = bent.get_mut(&fans.find(a)) {
                    fan.links.push((a, b, d));
                }
            }
        }
    });
    let least = fallback_min_dot();
    // Gives the corners one normal when it fits them all, or (with `own`, or when there is none) each its own.
    let mut settle = |corners: &[u32], own: bool| {
        let tri = |c: u32| &tris[c as usize / 3];
        let mut s = Sum::default();
        for c in corners {
            if let Some(w) = tri(*c).w {
                s.add(&tri(*c).v, w[*c as usize % 3]);
            }
        }
        let l = hypot3(s.v[0], s.v[1], s.v[2]);
        let one = !own && s.count >= 2 && l > 1e-9 * s.total;
        if one && corners.iter().any(|c| tri(*c).w.is_some() && dot(&s.v, &tri(*c).n) < min_dot * l) {
            return false;
        }
        for c in corners {
            let t = tri(*c);
            let keeps = t.w.is_none() || !one || dot(&s.v, &t.n) < least * l;
            out.insert(*c, if keeps { t.n } else { s.v.map(|x| x / l) });
        }
        true
    };
    let mut work: Vec<FanPart> = bent.into_entries().map(|x| x.1).collect();
    let mut spent = 0;
    while let Some(fan) = work.pop() {
        spent += fan.corners.len() + fan.links.len();
        if spent > FAN_CUT_WORK {
            settle(&fan.corners, true);
            continue;
        }
        if settle(&fan.corners, false) {
            continue;
        }
        if fan.cuts >= MAX_FAN_CUTS || fan.links.is_empty() {
            settle(&fan.corners, true);
            continue;
        }
        let sharpest = fan.links.iter().fold(f64::INFINITY, |s, x| js_min(s, x.2));
        // The corners are ascending, so the lowest place of a group is its lowest corner.
        let place = |c: u32| fan.corners.binary_search(&c).map_or(0, |i| i as u32);
        let mut groups = Fans { parent: (0..fan.corners.len() as u32).collect() };
        let kept = || fan.links.iter().filter(|x| !(x.2 <= sharpest + EQUAL_BEND));
        kept().for_each(|(a, b, _)| groups.union(place(*a), place(*b)));
        let mut parts: JsMap<u32, FanPart> = JsMap::new();
        for (i, c) in fan.corners.iter().enumerate() {
            parts.get_or_set(groups.find(i as u32), || FanPart { cuts: fan.cuts + 1, ..FanPart::default() }).corners.push(*c);
        }
        for link in kept() {
            if let Some(p) = parts.get_mut(&groups.find(place(link.0))) {
                p.links.push(*link);
            }
        }
        work.extend(parts.into_entries().map(|x| x.1));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::kernel::{faces_from_corners, Corner, Poly};
    use crate::js::jsmath::sin;

    /// A flat top 10 ft wide, a round edge of 1 ft in five strips and a side 4 ft high, 20 ft long.
    fn rounded() -> Arc<Mesh> {
        let turn = |i: i32| f64::from(i) * PI / 10.0;
        let mut profile = vec![[0.0, 0.0]];
        profile.extend((0..=5).map(|i| [10.0 + sin(turn(i)), cos(turn(i)) - 1.0]));
        profile.push([11.0, -5.0]);
        let corner = |p: [f64; 2], y: f64| Corner { pos: [p[0], y, p[1]], uv: [p[0], y], normal: [0.0, 0.0, 1.0], extra: vec![0] };
        // Counter-clockwise seen from outside.
        let strip = |w: &[[f64; 2]]| Poly { corners: vec![corner(w[0], 0.0), corner(w[1], 0.0), corner(w[1], 20.0), corner(w[0], 20.0)], attr: vec![0] };
        let polys: Vec<Poly> = profile.windows(2).map(strip).collect();
        faces_from_corners(&polys, "test").unwrap_or_else(|e| panic!("{}", e.message))
    }

    fn lit(keep_flat: Option<bool>) -> Arc<Mesh> {
        smooth_normals(&rounded(), &SmoothNormalsOpts { keep_flat, ..Default::default() }).unwrap_or_else(|e| panic!("{}", e.message))
    }

    /// The furthest, in degrees, that a corner of the faces whose own way is `way` is lit from it.
    fn lean(m: &Arc<Mesh>, way: usize) -> f64 {
        let own = flat_normals(m);
        let corners = (0..m.corners_len() as u32).filter(|c| own.nrm.view().at(*c)[way].abs() > 0.999999);
        corners.fold(0.0, |most: f64, c| {
            let (n, f) = (m.nrm.view().at(c), own.nrm.view().at(c));
            most.max(atan2(len(&cross(n, f)), dot(n, f)) * 180.0 / PI)
        })
    }

    #[test]
    fn a_flat_top_beside_a_round_edge_is_lit_flat_with_keep_flat() {
        let (plain, kept) = (lit(None), lit(Some(true)));
        // Way 2 is up, the top's; way 0 is +x, the side's.
        assert!(lean(&plain, 2) > 1.0 && lean(&plain, 0) > 1.0);
        assert!(lean(&kept, 2) < 1e-4 && lean(&kept, 0) < 1e-4);
    }

    #[test]
    fn without_it_nothing_changes() {
        assert!(lit(None).nrm.same_bits(&lit(Some(false)).nrm));
        let unrounded = smooth_normals(&rounded(), &SmoothNormalsOpts::default()).unwrap_or_else(|e| panic!("{}", e.message));
        assert!(lit(None).nrm.same_bits(&unrounded.nrm));
    }
}
