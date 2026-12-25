// SPDX-License-Identifier: MIT
//! Points, edges or faces of a mesh dissolved: the faces round them join into regions, each triangulated again from its
//! outline (build/hull/dissolve.ts). A flat region is filled in its plane by the one cutter (recut.rs), holes and hidden lines
//! kept, a bent one only with four corners at most. A face here is what the user sees: a group, a quad, a pair (faces.rs).

#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::build::hull::arrange::ekey;
use crate::build::hull::elements::{resolve_points, MeshElements};
use crate::build::hull::faces::{face_numbers, inner_edges};
use crate::build::hull::fold::{flat_together, plane_of_loops, FACE_FLAT_FT};
use crate::build::hull::frames::point_text;
use crate::build::hull::kernel::{faces_from_corners, mesh_faces, Corner, EdgeUses, HullMesh, MeshTri, NEW_FACE, NO_GROUP, Poly, Tri};
use crate::build::hull::push_pull::tri_of;
use crate::build::hull::quads::quad_pairs;
use crate::build::hull::recut::{cut_again, hidden_lines, in_one_piece, loops_in, split_sides, NewOutline, OldFace};
use crate::build::hull::select::{edge_resolver, resolve_faces};
use crate::build::hull::thin::is_thin;
use crate::build::hull::welded_view::welded_view;
use crate::format::errors::SohError;
use crate::geometry::relight::relight_around;
use crate::js::jsmath;
use crate::js::jsnum::{js_max, js_min, js_round, to_js_string};
use crate::js::map::{JsMap, JsSet};
use crate::mesh::{Mesh, MeshBuilder};
use crate::planned::Makers;
use crate::vec3::{add, cross, distance, dot, length, sub, unit_div, Moved, Vec3};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// A region whose triangles all lie within this many degrees of each other is flat, and is filled in its plane.
const DISSOLVE_FLAT_DEG: f64 = 5.0;
/// A bent region is filled only when its outline has at most this many corners.
const BENT_CORNERS: usize = 4;
/// Two edges at a point within this many degrees of a straight line are on one line.
const LINE_DEG: f64 = 1.0;
/// A stored normal within this many degrees of its triangle's own counts as lit flat.
const FLAT_LIT_DEG: f64 = 1.0;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// What dissolveFaces did: the faces, the points it took out, and how many regions it triangulated again.
#[derive(Clone)]
pub struct Dissolved {
    pub faces: Arc<Mesh>,
    pub removed_points: f64,
    pub regions: f64,
    /// How many elements were named: points, edges or faces, as `form` says.
    pub named: f64,
    pub form: DissolvedForm,
}

named! {
    /// What dissolveFaces did: the faces, the points it took out, and how many regions it triangulated again.
    pub enum DissolvedForm {
        Points = "points",
        Edges = "edges",
        Faces = "faces",
    }
}

fn cos_deg(deg: f64) -> f64 {
    jsmath::cos((deg * std::f64::consts::PI) / 180.0)
}

/// A stored triangle's outward area vector (the game stores triangles clockwise seen from outside).
fn facing(t: &Tri) -> Vec3 {
    cross(&sub(&t[2], &t[0]), &sub(&t[1], &t[0]))
}

/// The faces being dissolved, by their numbers, joined into regions; a region is known by its lowest face.
#[derive(Default)]
struct Joined(HashMap<u32, u32>);

impl Joined {
    fn take(&mut self, f: u32) {
        self.0.entry(f).or_insert(f);
    }

    /// The region a face is in; None for one that isn't dissolved.
    fn root(&self, f: u32) -> Option<u32> {
        let mut r = *self.0.get(&f)?;
        while self.0[&r] != r {
            r = self.0[&r];
        }
        Some(r)
    }

    fn join(&mut self, a: u32, b: u32) {
        self.take(a);
        self.take(b);
        if let (Some(ra), Some(rb)) = (self.root(a), self.root(b)) {
            for f in [ra, rb, a, b] {
                self.0.insert(f, ra.min(rb));
            }
        }
    }
}

/// `faces` (one part's mesh) with the elements `sel` names dissolved. Points: each named point is taken out of every face outline it is on; inside the surface the faces round it become one region, on an open edge its two open-edge neighbors are joined, and a point with exactly two edges on one line just leaves both faces' outlines. Edges: the faces on both sides of each named edge join into one region; then every end of a named edge left with exactly two edges, at any angle, is taken out of the faces on both sides, unless a hidden line of a flat one ends there. Faces: each connected group of named faces becomes one region, its outline kept point for point. The new faces take the region's first face's attributes; each outline corner keeps the UV, normal and trailer a face of the region had there, the hidden lines of the faces joined stay but those at a point that goes, and a region lit flat throughout is lit flat again. Last, every face round each region's outline is relit. Refused, with `what` first: the elements, an open edge or an edge on more than two faces, the diagonal across a four-sided face, a bent region round a hole, a fold, and a region bent past DISSOLVE_FLAT_DEG with more than four outline corners.
pub fn dissolve_faces(faces: &Arc<Mesh>, sel: &MeshElements, what: &str) -> Result<Dissolved, SohError> {
    let refuse = |text: String| Err(SohError::new(format!("{what}: {text}")));
    let v = welded_view(faces);
    let (m, uses) = (&v.m, &v.uses);
    // Each triangle's face, and the edges between faces.
    let numbers = face_numbers(v);
    let inside: HashSet<[u32; 2]> = inner_edges(v, &numbers).into_iter().collect();
    let mut edges_at: HashMap<u32, Vec<[u32; 2]>> = HashMap::new();
    for e in uses.keys().map(|(a, b)| [*a, *b]).filter(|e| !inside.contains(e)) {
        for v in e {
            edges_at.entry(v).or_default().push(e);
        }
    }
    let mut faces_at: Vec<Vec<u32>> = vec![vec![]; m.pos.len()];
    for (t, face) in m.tris.iter().zip(&numbers) {
        for v in t.v {
            let l = &mut faces_at[v as usize];
            if !l.contains(face) {
                l.push(*face);
            }
        }
    }
    let tris_on = |[a, b]: [u32; 2]| uses.get(&ekey(a, b)).map_or(&[][..], |l| l);
    let face_of = |i: u32| numbers[i as usize];
    let edges_round = |p: u32| edges_at.get(&p).map_or(&[][..], |l| l);

    let mut up = Joined::default();
    // Points taken out of every outline they are on.
    let mut cut: HashSet<u32> = HashSet::new();
    // Where a region's refusal names it: a named point in it, if any.
    let mut named_points: HashSet<u32> = HashSet::new();
    let (named, form) = match sel {
        MeshElements::Points { .. } => {
            let ids = resolve_points(m, faces, sel, what)?;
            let cos_line = cos_deg(LINE_DEG);
            for &p in &ids {
                let (es, fs) = (edges_round(p), &faces_at[p as usize]);
                named_points.insert(p);
                let way = |[a, b]: [u32; 2]| unit_div(&sub(&m.pos[if a == p { b } else { a } as usize], &m.pos[p as usize]));
                if es.len() == 2 && dot(&way(es[0]), &way(es[1])) <= -cos_line {
                    cut.insert(p);
                    fs.iter().for_each(|f| up.take(*f));
                    continue;
                }
                fs.iter().for_each(|f| up.join(fs[0], *f));
                if es.iter().any(|e| tris_on(*e).len() < 2) {
                    cut.insert(p);
                }
            }
            (ids.len(), DissolvedForm::Points)
        }
        MeshElements::Edges { edges } => {
            let mut seen: HashSet<(u32, u32)> = HashSet::new();
            let mut ends: JsSet<u32> = JsSet::new();
            let pairs = quad_pairs(m);
            let resolver = edge_resolver(m, Some(&pairs));
            for e in edges {
                let [a, b] = resolver.edge(e, what)?;
                if !seen.insert(ekey(a, b)) {
                    continue;
                }
                let users = tris_on([a, b]);
                let this = format!("the edge from {} to {}", point_text(&m.pos[a as usize]), point_text(&m.pos[b as usize]));
                if inside.contains(&[a.min(b), a.max(b)]) {
                    let four = numbers.iter().filter(|n| **n == face_of(users[0])).count() == 2;
                    let runs = if four { "runs corner to corner across a four-sided face" } else { "lies inside a face, between two of its triangles" };
                    return refuse(format!("{this} {runs}; select one of its sides"));
                }
                if users.len() < 2 {
                    return refuse(format!("{this} is an open edge, with a face on one side only, so there is nothing to join across it"));
                }
                if users.len() > 2 {
                    return refuse(format!("{this} is on {} faces; dissolve an edge between two faces", users.len()));
                }
                up.join(face_of(users[0]), face_of(users[1]));
                ends.add(a);
                ends.add(b);
            }
            // Blender's Dissolve Vertices option: an end left with exactly two edges goes too, at any angle. The faces
            // taken for one end count for the next.
            for &p in ends.iter() {
                let inner = |e: &[u32; 2]| {
                    let on = tris_on(*e);
                    on.len() > 1 && on.iter().all(|i| up.root(face_of(*i)).is_some_and(|r| Some(r) == up.root(face_of(on[0]))))
                };
                if edges_round(p).iter().filter(|e| !inner(e)).count() == 2 {
                    cut.insert(p);
                    faces_at[p as usize].iter().for_each(|f| up.take(*f));
                }
            }
            (seen.len(), DissolvedForm::Edges)
        }
        MeshElements::FaceSelector(s) => {
            let picked = resolve_faces(m, faces, s, what)?;
            m.tris.iter().zip(&numbers).filter(|(t, _)| picked.has(&t.face)).for_each(|(_, n)| up.take(*n));
            let named = up.0.len();
            for users in uses.values() {
                let mut on = users.iter().map(|i| face_of(*i)).filter(|f| up.root(*f).is_some()).collect::<Vec<_>>().into_iter();
                if let Some(first) = on.next() {
                    on.for_each(|f| up.join(first, f));
                }
            }
            (named, DissolvedForm::Faces)
        }
    };

    // Each region's triangles, in the mesh's order.
    let mut regions: JsMap<u32, Vec<u32>> = JsMap::new();
    let mut removed = vec![false; m.tris.len()];
    let mut used: HashSet<u32> = HashSet::new();
    for (i, t) in m.tris.iter().enumerate() {
        if let Some(r) = up.root(numbers[i]) {
            regions.get_or_set(r, Vec::new).push(i as u32);
            removed[i] = true;
            used.extend(t.v);
        }
    }
    // Each flat region's new triangles, at its first triangle; bent regions' faces go last.
    let mut replaced: HashMap<usize, Vec<MeshTri>> = HashMap::new();
    let mut bent: Vec<Arc<Mesh>> = vec![];
    let mut kept: JsSet<u32> = JsSet::new();
    // The points hidden lines still end on inside a region.
    let mut held: HashSet<u32> = HashSet::new();
    // Points put on sides where hidden lines meet them, for the faces on their other sides.
    let (mut pos, mut border) = (m.pos.clone(), vec![]);
    let given = m.pos.len() as u32;
    // The mesh with the normals of regions lit flat made one, so that their shading parts nothing.
    let mut even = m.clone();
    let areas: Vec<(&Vec<u32>, Region)> = regions.values().map(|r| (r, Region::of(&mut even, r))).collect();
    if form == DissolvedForm::Edges {
        // An edge's end that a hidden line comes to stays: without it the picture beside the line couldn't.
        areas.iter().flat_map(|(_, a)| a.lines.iter().flatten()).for_each(|p| {
            cut.remove(p);
        });
    }
    for (r, area) in areas {
        let (outline, made) = fill(&even, uses, r, &area, &cut, &named_points, what)?;
        for p in outline {
            kept.add(p);
        }
        match made {
            Filled::Flat(mut tris, points) => {
                let first = pos.len() as u32;
                for t in &mut tris {
                    held.extend(t.v.iter().filter(|g| **g < given));
                    t.v = t.v.map(|g| if g < given { g } else { first + g - given });
                }
                for (k, (side, p)) in points.into_iter().enumerate() {
                    pos.push(p);
                    border.push((side, first + k as u32));
                }
                replaced.insert(r[0] as usize, tris);
            }
            Filled::Bent(faces) => bent.push(faces),
        }
    }

    // The mesh again.
    let mut tris: Vec<MeshTri> = vec![];
    let mut index: Vec<Option<u32>> = vec![None; m.tris.len()];
    for (i, t) in m.tris.iter().enumerate() {
        if let Some(redo) = replaced.remove(&i) {
            let base = tris.len() as u32;
            tris.extend(redo.into_iter().map(|n| MeshTri { quad_of: n.quad_of.map(|q| base + q), ..n }));
        }
        if !removed[i] {
            index[i] = Some(tris.len() as u32);
            tris.push(t.clone());
        }
    }
    for t in tris.iter_mut().filter(|t| t.face != NEW_FACE) {
        t.quad_of = t.quad_of.and_then(|q| index[q as usize]);
    }
    let moved: Vec<Moved> = kept.iter().map(|p| m.pos[*p as usize]).map(|p| Moved { from: p, to: p }).collect();
    let removed_points = used.iter().filter(|p| !kept.has(p) && !held.contains(p)).count();
    let mut mesh = HullMesh { pos, tris };
    split_sides(&mut mesh, &border);
    let own = mesh_faces(&mesh, Some(faces), Some(what))?;
    let mut out = MeshBuilder::new(m.tris.len(), own.faces() as usize);
    out.copy_faces(&own, 0..own.faces());
    for b in bent {
        out.copy_faces(&b, 0..b.faces());
    }
    Ok(Dissolved { faces: relight_around(faces, &out.finish(Some(faces)), &moved)?, removed_points: removed_points as f64, regions: regions.len() as f64, named: named as f64, form })
}

/// What a region became: triangles, with the points on its sides that `Cut::border` has, or a bent face.
enum Filled {
    Flat(Vec<MeshTri>, Vec<([u32; 2], Vec3)>),
    Bent(Arc<Mesh>),
}

/// What the faces of a region are together.
struct Region {
    /// The way it faces, not finite where its triangles cancel out.
    n: Vec3,
    /// Its triangles, and the outward area vector of each.
    tris: Vec<Tri>,
    area: Vec<Vec3>,
    /// Whether it is one flat face, by the plane of all its points.
    one_plane: bool,
    /// Else how far it bends: the widest angle between two of its triangles, in degrees.
    bend: f64,
    lit_flat: bool,
    /// Its hidden lines, where it is flat.
    lines: Vec<[u32; 2]>,
}

impl Region {
    /// The normals of a flat region lit flat are made one in `m`.
    fn of(m: &mut HullMesh, r: &[u32]) -> Region {
        let tris: Vec<Tri> = r.iter().map(|i| tri_of(&m.pos, m.tris[*i as usize].v)).collect();
        let area: Vec<Vec3> = tris.iter().map(facing).collect();
        let n = unit_div(&area.iter().fold([0.0; 3], |s, a| add(&s, a)));
        let one_plane = flat_together(&tris.iter().map(|t| t.to_vec()).collect::<Vec<_>>()) && tris.iter().zip(&area).all(|(t, a)| is_thin(t) || dot(a, &n) > 0.0);
        let mut bend = 0.0;
        if !one_plane {
            let ns: Vec<Vec3> = area.iter().filter(|a| length(a) > 0.0).map(unit_div).collect();
            for (i, a) in ns.iter().enumerate() {
                for b in &ns[i + 1..] {
                    bend = js_max(bend, (jsmath::acos(js_max(-1.0, js_min(1.0, dot(a, b)))) * 180.0) / std::f64::consts::PI);
                }
            }
        }
        let mut out = Region { n, tris, area, one_plane, bend, lit_flat: false, lines: vec![] };
        let cos_lit = cos_deg(FLAT_LIT_DEG);
        out.lit_flat = r.iter().zip(&out.tris).zip(&out.area).all(|((i, t), a)| !(length(a) > 0.0) || m.tris[*i as usize].c.iter().all(|c| dot(&unit_div(&c.normal), &out.own(t, a)) >= cos_lit));
        if out.flat() {
            if out.lit_flat {
                r.iter().for_each(|i| m.tris[*i as usize].c.iter_mut().for_each(|c| c.normal = n));
            }
            out.lines = hidden_lines(m, r);
        }
        out
    }

    fn flat(&self) -> bool {
        self.bend <= DISSOLVE_FLAT_DEG
    }

    /// The flat normal of a triangle in it. A thin one's own facing says nothing where the region's does.
    fn own(&self, t: &Tri, area: &Vec3) -> Vec3 {
        if self.one_plane && is_thin(t) { self.n } else { unit_div(area) }
    }
}

/// Region `r` triangulated again; gives the outline it kept too.
fn fill(m: &HullMesh, uses: &EdgeUses, r: &[u32], region: &Region, cut: &HashSet<u32>, named: &HashSet<u32>, what: &str) -> Result<(Vec<u32>, Filled), SohError> {
    let refuse = |text: String| Err(SohError::new(format!("{what}: {text}")));
    let (n, bend, flat, lit_flat) = (region.n, region.bend, region.flat(), region.lit_flat);
    let place = point_text(&m.pos[r.iter().flat_map(|i| m.tris[*i as usize].v).find(|g| named.contains(g)).unwrap_or_else(|| middle(m, r)) as usize]);
    let fold = || SohError::new(format!("{what}: dissolving here would fold the surface at {place}; dissolve fewer"));
    if !(n[0] + n[1] + n[2]).is_finite() {
        return Err(fold());
    }

    let mut loops = loops_in(m, uses, r).ok_or_else(fold)?;
    if loops.is_empty() {
        return refuse(format!("dissolving these would take in the whole closed surface round {place}; leave some of it out"));
    }
    if !in_one_piece(m, r) {
        let mut seen = HashSet::new();
        let twice = loops.iter().flatten().find(|g| !seen.insert(**g)).copied().unwrap_or(loops[0][0]);
        return refuse(format!("the faces to dissolve touch each other only at {}; dissolve fewer", point_text(&m.pos[twice as usize])));
    }

    if let Some(hole) = loops.get(1).filter(|_| !flat) {
        return refuse(format!("the faces go all the way round a hole, with its edge through {}, and bend by {}°; only a flat face can have a hole in it, so leave one of them out", point_text(&m.pos[hole[0] as usize]), to_js_string(js_round(bend))));
    }
    let outer: HashSet<u32> = loops[0].iter().copied().collect();
    // The cut points taken out; a hole left with no area is closed.
    loops.retain_mut(|l| {
        let slit = l.len() == 2;
        l.retain(|p| !cut.contains(p));
        l.len() > 2 || (slit && l.len() == 2)
    });
    if !(loops.first().is_some_and(|l| l.len() > 2 && l.iter().any(|p| outer.contains(p)))) {
        return Err(fold());
    }
    if !flat && loops[0].len() > BENT_CORNERS {
        return refuse(format!("the faces round {place} bend by {}°; dissolve fewer, or flatten them first", to_js_string(js_round(bend))));
    }

    if !flat {
        // Each kept point's corner: the first the region has there. Stored outlines run clockwise from outside.
        let mut corner_at: HashMap<u32, Corner> = HashMap::new();
        for t in r.iter().map(|i| &m.tris[*i as usize]) {
            for (g, c) in t.v.iter().zip(&t.c) {
                corner_at.entry(*g).or_insert_with(|| Corner { pos: m.pos[*g as usize], ..c.clone() });
            }
        }
        let corners = loops[0].iter().rev().map(|g| corner_at[g].clone()).collect();
        let attr = m.tris[r[0] as usize].attr.clone();
        let made = faces_from_corners(&[Poly { corners, attr }], what).map_err(|_| fold())?;
        if made.shape.pos.view().tris().any(|t| !(dot(&facing(&t.map(|p| *p)), &n) > 0.0)) {
            return Err(fold());
        }
        return Ok((loops.remove(0), Filled::Bent(if lit_flat { flat_lit(&made) } else { made })));
    }

    // A hidden line at a point that goes, goes with it.
    let goes = |g: &u32| cut.contains(g) || named.contains(g);
    let lines: Vec<[u32; 2]> = region.lines.iter().filter(|l| !l.iter().any(goes)).copied().collect();
    // The outline must still face as the region did: cut points can turn it inside out, and the fill would then lie over
    // the faces round it. The cutter refuses that.
    let mut made = cut_again(&OldFace { m, tris: r }, &NewOutline { loops: &loops, lines: &lines, pos: &m.pos }, what).map_err(|_| fold())?;
    // A region lit flat throughout is lit flat again here, not by relighting: that judges a new face by its own stored normals,
    // and a new triangle facing more than a degree away from the old ones would carry their normals and be smoothed.
    if lit_flat {
        for t in made.tris.iter_mut().filter(|t| t.v.iter().all(|g| (*g as usize) < m.pos.len())) {
            let q = tri_of(&m.pos, t.v);
            let own = region.own(&q, &facing(&q));
            if own[0].is_finite() {
                t.c.iter_mut().for_each(|c| c.normal = own);
            }
        }
    }
    // Four corners may bend; more are one face only where they lie flat. A region that bends by a few degrees stays triangles.
    let rings: Vec<Vec<Vec3>> = loops.iter().map(|l| l.iter().map(|g| m.pos[*g as usize]).collect()).collect();
    let is_face = made.tris.len() == 2 || plane_of_loops(rings.iter().map(|l| &l[..])).is_some_and(|p| p.off <= FACE_FLAT_FT);
    if !is_face {
        made.tris.iter_mut().for_each(|t| t.group = NO_GROUP);
    }
    Ok((loops.concat(), Filled::Flat(made.tris, made.border)))
}

/// The point of region `r` nearest the middle of its points: where a refusal names it.
fn middle(m: &HullMesh, r: &[u32]) -> u32 {
    let ps: JsSet<u32> = r.iter().flat_map(|i| m.tris[*i as usize].v).collect();
    let c = ps.iter().fold([0.0; 3], |c, g| add(&c, &m.pos[*g as usize].map(|x| x / ps.len() as f64)));
    let off = |g: u32| distance(&m.pos[g as usize], &c);
    ps.iter().copied().reduce(|best, g| if off(g) < off(best) { g } else { best }).unwrap_or(0)
}

/// Faces with every corner given its own triangle's flat normal.
fn flat_lit(faces: &Arc<Mesh>) -> Arc<Mesh> {
    let mut out = MeshBuilder::new(faces.corners_len() / 3, faces.faces() as usize);
    for f in 0..faces.faces() {
        for (t, p) in faces.tris(f).zip(faces.shape.pos.view().tris_of(faces.tris(f))) {
            let n = unit_div(&facing(&p.map(|p| *p)));
            for (k, p) in p.into_iter().enumerate() {
                let c = t * 3 + k as u32;
                out.corner(*p, n, faces.uv.at(c), faces.trailer(c));
            }
        }
        out.face(faces.kind(f), faces.attr(f), faces.face_edges(f), None);
        out.as_in(faces, f);
    }
    out.finish(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::kernel::{new_group, to_mesh};
    use crate::build::hull::recut::tests::{halves, mesh};
    use crate::build::hull::select::{EdgeRef, FaceSelector};

    /// A mesh stored, each triangle in the group given.
    fn stored(mut m: HullMesh, group: impl Fn(usize) -> u32) -> Arc<Mesh> {
        m.tris.iter_mut().enumerate().for_each(|(i, t)| (t.face, t.group) = (NEW_FACE, group(i)));
        mesh_faces(&m, None, None).unwrap()
    }

    #[test]
    fn faces_round_a_hole_become_one_face_with_the_hole_in_it() {
        // Nine squares; the middle one stays.
        let pos: Vec<Vec3> = (0..16).map(|k| [f64::from(k % 4), f64::from(k / 4), 0.0]).collect();
        let squares: Vec<[u32; 3]> = (0..9).map(|k| k / 3 * 4 + k % 3).flat_map(|a| [[a, a + 4, a + 5], [a, a + 5, a + 1]]).collect();
        let m = stored(mesh(&pos, &squares, |_, p| [p[0], p[1]]), |_| NO_GROUP);
        let sel = MeshElements::FaceSelector(FaceSelector::Faces { faces: (0..18).filter(|f| f / 2 != 4).collect() });
        let r = dissolve_faces(&m, &sel, "test").unwrap();
        // Twelve corners round and four round the hole.
        assert_eq!((r.regions, r.faces.faces()), (1.0, 12 + 4 + 2));
        let sizes = r.faces.groups.as_ref().unwrap().sizes();
        assert!(sizes.contains(&16) && sizes.iter().filter(|n| **n > 2).count() == 1);
    }

    #[test]
    fn a_point_inside_goes_where_the_picture_runs_on_and_stays_where_each_square_has_its_own() {
        // Four squares about a point.
        let pos: Vec<Vec3> = (0..9).map(|k| [f64::from(k % 3), f64::from(k / 3), 0.0]).collect();
        let squares: Vec<[u32; 3]> = [0, 1, 3, 4].into_iter().flat_map(|a| [[a, a + 3, a + 4], [a, a + 4, a + 1]]).collect();
        let sel = MeshElements::FaceSelector(FaceSelector::Faces { faces: (0..8).collect() });
        let even = stored(mesh(&pos, &squares, |_, p| [p[0], p[1]]), |_| NO_GROUP);
        let r = dissolve_faces(&even, &sel, "test").unwrap();
        assert_eq!((r.faces.faces(), r.removed_points), (6, 1.0));
        // The whole image on each square: without the point the picture would be stretched over all four.
        let own = |i: usize, p: &Vec3| [p[0] - f64::from(i as u32 / 2 % 2), p[1] - f64::from(i as u32 / 4)];
        let r = dissolve_faces(&stored(mesh(&pos, &squares, own), |_| NO_GROUP), &sel, "test").unwrap();
        assert_eq!((r.faces.faces(), r.removed_points), (8, 0.0));
        assert_eq!(r.faces.groups.as_ref().unwrap().sizes()[0], 8);
    }

    #[test]
    fn a_dissolved_edge_keeps_the_picture_and_a_dissolved_point_takes_its_hidden_line_along() {
        let two = [new_group(), new_group()];
        let m = stored(halves(), |i| two[i / 2]);
        let edge = MeshElements::Edges { edges: vec![EdgeRef::AB { a: [2.0, 0.0, 0.0], b: [2.0, 4.0, 0.0] }] };
        let one = dissolve_faces(&m, &edge, "test").unwrap().faces;
        assert_eq!((one.faces(), one.groups.as_ref().unwrap().sizes()[0]), (4, 4));
        assert_eq!(hidden_lines(&to_mesh(&one), &[0, 1, 2, 3]).len(), 1);
        let point = MeshElements::Points { points: vec![[2.0, 4.0, 0.0]] };
        let gone = dissolve_faces(&one, &point, "test").unwrap().faces;
        assert_eq!((gone.faces(), gone.groups.as_ref().unwrap().sizes()[0]), (3, 3));
    }
}
