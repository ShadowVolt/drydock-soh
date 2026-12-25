// SPDX-License-Identifier: MIT
//! The flat-face merge (build/hull/merge-flat.ts): faces joined edge to edge that lie in one plane, look the same and share
//! one texture map are a region; the points inside it that only it uses are dropped, and it is triangulated again from
//! what is left. Its outline stays as it was, collinear points too, so no T-junction appears. Faces outside the merged
//! regions come back as they were, in their order; a region's new triangles take the place of its first face, and are one face
//! (FACES.md), with what is left of the faces they were part of.

#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::build::cdt::triangulate;
use crate::build::hull::bevel::cut::orient2;
use crate::build::hull::fold::flat_together;
use crate::build::hull::kernel::{mesh_faces, new_group, plane_axes, to_mesh, Corner, HullMesh, MeshTri, NEW_FACE, NO_GROUP, Tri};
use crate::build::hull::slice::thin3;
use crate::format::errors::SohError;
use crate::geometry::rasterise::tri_collapsed;
use crate::js::jsmath;
use crate::js::jsnum::{js_max, to_js_string};
use crate::js::map::JsSet;
use crate::mesh::Mesh;
use crate::planned::Makers;
use crate::vec3::{add, cross, dot, length, same_bytes, sub, unit_div, Vec2, Vec3};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

/// How far apart two normals, two UVs or a UV and its map's value may be and still count as the same.
const SAME: f64 = 1e-6;
/// The largest max_deg taken: past a few degrees a "flat" region is a bent one.
const MAX_DEG: f64 = 5.0;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Options for mergeFlatFaces.
#[derive(Clone, Default)]
pub struct MergeFlatOptions {
    /// The most a face of a region may turn from the region's first face (0.3 by default).
    pub max_deg: Option<f64>,
}

/// What mergeFlatFaces gave: the faces, and how many points it dropped from inside the regions it merged.
#[derive(Clone)]
pub struct MergedFlat {
    pub faces: Arc<Mesh>,
    pub removed_points: f64,
}

fn same2(a: &Vec2, b: &Vec2) -> bool {
    (0..2).all(|k| (a[k] - b[k]).abs() <= SAME)
}

fn same3(a: &Vec3, b: &Vec3) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() <= SAME)
}

/// A stored triangle's outward normal, not unit length (the game stores triangles clockwise seen from outside).
fn facing(t: &Tri) -> Vec3 {
    cross(&sub(&t[2], &t[0]), &sub(&t[1], &t[0]))
}

/// The affine map from a plane to UV that a triangle's three corners give.
struct UvOf {
    p: [Vec2; 3],
    uv: [Vec2; 3],
    d: f64,
}

impl UvOf {
    /// None when the corners are on one line.
    fn of(p: [Vec2; 3], uv: [Vec2; 3]) -> Option<UvOf> {
        let d = orient2(&p[0], &p[1], &p[2]);
        (d.abs() > 1e-12).then_some(UvOf { p, uv, d })
    }

    fn at(&self, q: &Vec2) -> Vec2 {
        let ([a, b, c], uv) = (&self.p, &self.uv);
        // q's barycentric weights in the triangle, then the corners' UVs mixed by them.
        let wb = ((q[0] - a[0]) * (c[1] - a[1]) - (q[1] - a[1]) * (c[0] - a[0])) / self.d;
        let wc = ((b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0])) / self.d;
        let wa = 1.0 - wb - wc;
        [wa * uv[0][0] + wb * uv[1][0] + wc * uv[2][0], wa * uv[0][1] + wb * uv[1][1] + wc * uv[2][1]]
    }
}

/// Merges flat regions of `faces`. A region is faces joined edge to edge (each edge used once each way), every triangle of each within `max_deg` (0.3 by default, at most 5) of the first face's normal, with the same attribute bytes, and with every corner's UV within 1e-6 of one affine map from the plane to UV (the first face's). In a region of two or more faces, a point is dropped when only the region's triangles use it, it isn't on the region's outline, and every corner there has a normal within 1e-6 of the region's plane normal (flat shading, so dropping it changes no lighting). The region is left as it was if the corners at a kept point differ, or if the new triangles would hold a sliver or a triangle with no area, or not cover it exactly.
pub fn merge_flat_faces(faces: &Arc<Mesh>, opts: &MergeFlatOptions) -> Result<MergedFlat, SohError> {
    merge_flat_touched(faces, opts, None)
}

/// mergeFlatFaces, limited to the regions that hold at least one face whose index is in `touched`; a region with none comes back as it was.
pub fn merge_flat_touched(faces: &Arc<Mesh>, opts: &MergeFlatOptions, touched: Option<&JsSet<u32>>) -> Result<MergedFlat, SohError> {
    let what = "can't merge flat faces";
    let max_deg = opts.max_deg.unwrap_or(0.3);
    if !(0.0..=MAX_DEG).contains(&max_deg) {
        let got = if max_deg.is_finite() { to_js_string(max_deg) } else { "null".to_owned() };
        return Err(SohError::new(format!("{what}: maxDeg must be a number of degrees from 0 to {MAX_DEG}, got {got}")));
    }
    let cos_max = jsmath::cos((max_deg * std::f64::consts::PI) / 180.0);

    let m = to_mesh(faces);
    let tn: Vec<Option<Vec3>> = m.tris.iter().map(|t| {
        let p = at(&m, t);
        let f = facing(&p);
        (!tri_collapsed(&p) && length(&f) > 0.0).then(|| unit_div(&f))
    }).collect();
    // A face's triangles have the same numbers in the welded mesh as in the stored one.
    let tris_of = |f: u32| faces.tris(f).map(|i| i as usize);
    // Each directed edge's triangle, None where it has more than one, for joining faces across an edge used once each way.
    let mut directed: HashMap<(u32, u32), Option<u32>> = HashMap::with_capacity(m.tris.len() * 3);
    // How many corners use each point, in all.
    let mut uses = vec![0_u32; m.pos.len()];
    for (i, t) in m.tris.iter().enumerate() {
        for k in 0..3 {
            directed.entry((t.v[k], t.v[(k + 1) % 3])).and_modify(|x| *x = None).or_insert(Some(i as u32));
            uses[t.v[k] as usize] += 1;
        }
    }
    let single = |e: (u32, u32)| directed.get(&e).copied().flatten();
    let neighbors = |f: u32| {
        let mut out: Vec<u32> = vec![];
        for i in tris_of(f) {
            let v = m.tris[i].v;
            for k in 0..3 {
                let (a, b) = (v[k], v[(k + 1) % 3]);
                if let (Some(_), Some(back)) = (single((a, b)), single((b, a))) {
                    out.push(m.tris[back as usize].face);
                }
            }
        }
        out.retain(|g| *g != f);
        out.sort();
        out.dedup();
        out
    };

    let mut taken = vec![false; faces.faces() as usize];
    let mut merged = vec![false; faces.faces() as usize];
    // The new triangles of each region with a point to drop, at its first face.
    let mut replaced: BTreeMap<u32, Vec<MeshTri>> = BTreeMap::new();
    let mut removed_points = 0;
    let mut names = Names::default();
    for seed in 0..faces.faces() {
        if std::mem::replace(&mut taken[seed as usize], true) {
            continue;
        }
        let Some(first) = tris_of(seed).next() else { continue };
        let Some(n0) = tn[first] else { continue };
        let level = |i: usize| tn[i].is_some_and(|n| !(dot(&n, &n0) < cos_max));
        if !tris_of(seed).all(level) {
            continue;
        }
        let [e1, e2] = plane_axes(&n0);
        let flat = |g: u32| -> Vec2 { [dot(&m.pos[g as usize], &e1), dot(&m.pos[g as usize], &e2)] };
        let t0 = &m.tris[first];
        let Some(map) = UvOf::of(t0.v.map(flat), t0.c.each_ref().map(|c| c.uv)) else { continue };
        let fits = |f: u32| tris_of(f).len() > 0 && tris_of(f).all(|i| level(i) && m.tris[i].v.iter().zip(&m.tris[i].c).all(|(g, c)| same2(&map.at(&flat(*g)), &c.uv)));
        if !fits(seed) {
            continue;
        }
        let mut members = vec![seed];
        let mut q = 0;
        while q < members.len() {
            for g in neighbors(members[q]) {
                if !taken[g as usize] && same_bytes(faces.attr(g), faces.attr(seed)) && fits(g) {
                    taken[g as usize] = true;
                    members.push(g);
                }
            }
            q += 1;
        }
        if members.len() < 2 || touched.is_some_and(|t| !members.iter().any(|f| t.has(f))) {
            continue;
        }
        let region: Vec<&MeshTri> = members.iter().flat_map(|f| tris_of(*f)).map(|i| &m.tris[i]).collect();
        // The seed is the region's lowest face: every lower one was taken before it.
        if let Some((mut tris, removed)) = remesh(&m, &region, &uses) {
            let name = names.region(region.iter().map(|t| t.group));
            tris.iter_mut().for_each(|t| t.group = name);
            replaced.insert(seed, tris);
            removed_points += removed;
            for f in members {
                merged[f as usize] = true;
            }
        }
    }
    if replaced.is_empty() {
        return Ok(MergedFlat { faces: faces.clone(), removed_points: 0.0 });
    }

    // The mesh again: the triangles of faces outside the merged regions as they were, each merged region's new triangles
    // where its first face was.
    let mut tris: Vec<MeshTri> = vec![];
    let mut index: Vec<Option<u32>> = vec![None; m.tris.len()];
    for f in 0..faces.faces() {
        if let Some(redo) = replaced.remove(&f) {
            tris.extend(redo);
        }
        if merged[f as usize] {
            continue;
        }
        for i in tris_of(f) {
            index[i] = Some(tris.len() as u32);
            tris.push(m.tris[i].clone());
        }
    }
    for t in &mut tris {
        t.quad_of = t.quad_of.and_then(|q| index[q as usize]);
    }
    names.put(&m.pos, &mut tris);
    let out = mesh_faces(&HullMesh { pos: m.pos, tris }, Some(faces), Some(what))?;
    Ok(MergedFlat { faces: out, removed_points: f64::from(removed_points) })
}

/// Which faces the merged regions become. A region can hold a part of a face alone, where the rest has other UVs: the rest goes
/// with it.
#[derive(Default)]
struct Names {
    /// The region each group is with, by the region's own group.
    with: BTreeMap<u32, u32>,
    regions: HashSet<u32>,
}

impl Names {
    /// The group of a region made of triangles of these groups.
    fn region(&mut self, groups: impl Iterator<Item = u32>) -> u32 {
        let name = new_group();
        self.regions.insert(name);
        for g in groups.filter(|g| *g != NO_GROUP) {
            // Regions that share a face are one.
            if let Some(was) = self.with.insert(g, name).filter(|was| *was != name) {
                self.with.values_mut().filter(|n| **n == was).for_each(|n| *n = name);
                self.with.insert(was, name);
            }
        }
        name
    }

    /// Gives the triangles their faces' groups; one that isn't flat stays triangles.
    fn put(&self, pos: &[Vec3], tris: &mut [MeshTri]) {
        let mut by: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
        for (i, t) in tris.iter_mut().enumerate() {
            t.group = self.with.get(&t.group).copied().unwrap_or(t.group);
            if self.regions.contains(&t.group) {
                by.entry(t.group).or_default().push(i);
            }
        }
        for l in by.values() {
            if !flat_together(&l.iter().map(|i| tris[*i].v.map(|g| pos[g as usize]).to_vec()).collect::<Vec<_>>()) {
                l.iter().for_each(|i| tris[*i].group = NO_GROUP);
            }
        }
    }
}

fn at(m: &HullMesh, t: &MeshTri) -> Tri {
    t.v.map(|g| m.pos[g as usize])
}

/// The new triangles of a region and how many points it drops; None when it is to be left as it was. `uses` is how many corners of the whole mesh use each point.
fn remesh(m: &HullMesh, region: &[&MeshTri], uses: &[u32]) -> Option<(Vec<MeshTri>, u32)> {
    // The region's normal: its triangles' normals weighted by area.
    let n = unit_div(&region.iter().fold([0.0; 3], |n, t| add(&n, &facing(&at(m, t)))));
    // The outline: directed edges whose reverse the region doesn't hold. An edge the region holds twice the same way
    // leaves it as it is.
    let edges = || region.iter().flat_map(|t| (0..3).map(|k| (t.v[k], t.v[(k + 1) % 3])));
    let mut own: HashSet<(u32, u32)> = HashSet::new();
    if !edges().all(|e| own.insert(e)) {
        return None;
    }
    let outline: Vec<(u32, u32)> = edges().filter(|(a, b)| !own.contains(&(*b, *a))).collect();
    let on_outline: HashSet<u32> = outline.iter().flat_map(|(a, b)| [*a, *b]).collect();
    // Each point's corners in the region.
    let mut corners_at: BTreeMap<u32, Vec<&Corner>> = BTreeMap::new();
    for t in region {
        for (g, c) in t.v.iter().zip(&t.c) {
            corners_at.entry(*g).or_default().push(c);
        }
    }
    let all = corners_at.len();
    // Dropped: a point inside, used by the region alone and lit flat.
    corners_at.retain(|g, cs| on_outline.contains(g) || uses[*g as usize] as usize > cs.len() || !cs.iter().all(|c| same3(&c.normal, &n)));
    let removed = (all - corners_at.len()) as u32;
    if removed == 0 {
        return None;
    }
    // Every kept point needs one corner for the new triangles: the region's corners there must agree.
    let agree = |cs: &Vec<&Corner>| cs.iter().all(|c| same2(&c.uv, &cs[0].uv) && same3(&c.normal, &cs[0].normal) && same_bytes(&c.extra, &cs[0].extra));
    if !corners_at.values().all(agree) {
        return None;
    }
    let keep: Vec<(u32, &Corner)> = corners_at.iter().map(|(g, cs)| (*g, cs[0])).collect();
    let [e1, e2] = plane_axes(&n);
    let flat = |g: u32| -> Vec2 { [dot(&m.pos[g as usize], &e1), dot(&m.pos[g as usize], &e2)] };
    let slot: HashMap<u32, usize> = keep.iter().enumerate().map(|(k, (g, _))| (*g, k)).collect();
    let pts: Vec<Vec2> = keep.iter().map(|(g, _)| flat(*g)).collect();
    let segs: Vec<[usize; 2]> = outline.iter().map(|(a, b)| [slot[a], slot[b]]).collect();
    let cut = triangulate(&pts, segs.iter().map(|s| s.map(|k| k as _)).collect::<Vec<_>>().as_slice(), "merge").ok()?;
    // Inside the region: an odd number of outline edges crossed by a ray from the triangle's centroid along +s.
    let inside = |q: &Vec2| {
        segs.iter().fold(false, |odd, [a, b]| {
            let (p, r) = (&pts[*a], &pts[*b]);
            odd ^ ((p[1] > q[1]) != (r[1] > q[1]) && q[0] < ((r[0] - p[0]) * (q[1] - p[1])) / (r[1] - p[1]) + p[0])
        })
    };
    // The new triangles must cover the region exactly: the same area in the plane, and every outline edge once, the same
    // way round. Stored clockwise from outside, so an old one's area is its negated signed area.
    let before = region.iter().fold(0.0, |s, t| s - orient2(&flat(t.v[0]), &flat(t.v[1]), &flat(t.v[2])));
    let mut after = 0.0;
    let mut out = vec![];
    let mut made: HashSet<(u32, u32)> = HashSet::new();
    for t in &cut.tris {
        let t = t.map(|k| k as usize);
        let [a, b, c] = t.map(|k| pts[k]);
        if !inside(&[(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0]) {
            continue;
        }
        // Counterclockwise in the plane, so counterclockwise from outside; stored the other way round.
        let area = orient2(&a, &b, &c);
        let ks = if area > 0.0 { [t[0], t[2], t[1]] } else { t };
        after += area.abs();
        let v = ks.map(|k| keep[k].0);
        let p = v.map(|g| m.pos[g as usize]);
        if tri_collapsed(&p) || !(length(&facing(&p)) > 0.0) || thin3(&p) {
            return None;
        }
        made.extend((0..3).map(|k| (v[k], v[(k + 1) % 3])));
        let c = ks.map(|k| Corner { pos: m.pos[keep[k].0 as usize], ..keep[k].1.clone() });
        out.push(MeshTri { v, c, attr: region[0].attr.clone(), face: NEW_FACE, group: NO_GROUP, quad_of: None });
    }
    let covers = (after - before).abs() <= 1e-9 * js_max(1.0, before);
    (covers && outline.iter().all(|e| made.contains(e))).then_some((out, removed))
}
