// SPDX-License-Identifier: MIT
//! Which triangles of a welded mesh make four-sided faces (build/hull/quads.ts), and the refusal of an edge with more than
//! two faces: anywhere in the mesh, or near the faces a tool changes.

// The comparisons are the original's, NaN and all.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::build::hull::frames::point_text;
use crate::build::hull::kernel::{edge_uses, lone, placed, Corner, EdgeUses, HullMesh, NO_GROUP};
use crate::geometry::normals::SMOOTH_CREASE_DEG;
use crate::geometry::rasterise::{tri_collapsed, tri_normal};
use crate::js::jsmath::acos;
use crate::js::jsnum::{js_max, js_min};
use crate::vec3::{cross, dot, length as len, mid, newell, sub, Vec3};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::f64::consts::PI;
use crate::format::errors::SohError;
use crate::js::map::JsMap;
use crate::planned::Makers;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// One four-sided face of the mesh: its two triangles (`tris0` the lower index), its welded corners in the order the game stores them (clockwise seen from outside), and each corner's UV, normal and trailer (`pos` as `m.pos` has ...
#[derive(Clone)]
pub struct Quad {
    pub tris: [u32; 2],
    pub v: [u32; 4],
    pub c: [Corner; 4],
}

/// The quad triangles `i` and `j` make, or null when they don't share exactly one edge, wound the same way.
pub fn quad_of(m: &HullMesh, i: u32, j: u32) -> Option<Quad> {
    let v = corners_of_pair(m, i, j)?;
    let (a, b) = (&m.tris[i as usize], &m.tris[j as usize]);
    let (ka, kb) = (lone(a, b)?, lone(b, a)?);
    Some(Quad { tris: [i.min(j), i.max(j)], v, c: [placed(m, a, (ka + 2) % 3), placed(m, a, ka), placed(m, a, (ka + 1) % 3), placed(m, b, kb)] })
}

/// quad_of's four welded corners alone, with no corner copied.
fn corners_of_pair(m: &HullMesh, i: u32, j: u32) -> Option<[u32; 4]> {
    let (a, b) = (&m.tris[i as usize], &m.tris[j as usize]);
    let (ka, kb) = (lone(a, b)?, lone(b, a)?);
    let (x, p, y, q) = (a.v[(ka + 2) % 3], a.v[ka], a.v[(ka + 1) % 3], b.v[kb]);
    (b.v[(kb + 2) % 3] == y && b.v[(kb + 1) % 3] == x && x != y && p != q).then_some([x, p, y, q])
}

/// The angle between two vectors.
fn angle(a: &Vec3, b: &Vec3) -> f64 {
    acos(js_max(-1.0, js_min(1.0, dot(a, b) / (len(a) * len(b)))))
}

/// The least turn at a corner, as a sine: less is a straight side.
const MIN_TURN_SIN: f64 = 1e-3;

/// How badly triangles `i` and `j` make a quad: how far it bends, and how far its corners are from square. None when they
/// can't: other attributes, a bend past the crease angle, or a corner that is straight or turns in.
fn pair_cost(m: &HullMesh, i: u32, j: u32, v: &[u32; 4]) -> Option<f64> {
    let (a, b) = (&m.tris[i as usize], &m.tris[j as usize]);
    let at = |g: u32| m.pos[g as usize];
    let (ta, tb) = (a.v.map(at), b.v.map(at));
    if a.attr != b.attr || tri_collapsed(&ta) || tri_collapsed(&tb) {
        return None;
    }
    let bend = angle(&tri_normal(&ta), &tri_normal(&tb));
    if !(bend < (SMOOTH_CREASE_DEG * PI) / 180.0) {
        return None;
    }
    let ps = v.map(at);
    let n = newell(&ps);
    let nl = len(&n);
    if !(nl > 0.0) {
        return None;
    }
    let mut shape = 0.0;
    for k in 0..4 {
        let (e1, e2) = (sub(&ps[(k + 1) % 4], &ps[k]), sub(&ps[(k + 2) % 4], &ps[(k + 1) % 4]));
        let turn = dot(&cross(&e1, &e2), &n) / (nl * len(&e1) * len(&e2));
        if !(turn > MIN_TURN_SIN) {
            return None;
        }
        shape += (PI - angle(&e1, &e2) - PI / 2.0).abs();
    }
    Some(bend + shape / 4.0).filter(|c| *c < f64::INFINITY)
}

/// Which triangles of `m` pair up as quads: each triangle's index to its partner's (both ways). - First a stored quad's two halves (their quadOf), when they still share an edge. - Then two triangles across an edge (an edge of ...
pub fn quad_pairs(m: &HullMesh) -> JsMap<u32, u32> {
    let mut out: JsMap<u32, u32> = JsMap::new();
    let pair = |out: &mut JsMap<u32, u32>, i: u32, j: u32| {
        out.set(i, j);
        out.set(j, i);
    };
    for (i, t) in m.tris.iter().enumerate() {
        let i = i as u32;
        let Some(j) = t.quad_of.filter(|j| *j != i && m.tris.get(*j as usize).is_some_and(|o| o.quad_of == Some(i))) else { continue };
        if !out.has(&i) && !out.has(&j) && corners_of_pair(m, i, j).is_some() {
            pair(&mut out, i, j);
        }
    }
    let mut cands: Vec<(f64, u32, u32)> = vec![];
    for users in edge_uses(m).values() {
        let &[i, j] = &users[..] else { continue };
        // Two triangles of different faces are no quad.
        if out.has(&i) || out.has(&j) || m.tris[i as usize].group != m.tris[j as usize].group {
            continue;
        }
        let Some(v) = corners_of_pair(m, i, j) else { continue };
        if let Some(cost) = pair_cost(m, i.min(j), i.max(j), &v) {
            cands.push((cost, i.min(j), i.max(j)));
        }
    }
    cands.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(Ordering::Equal).then((a.1, a.2).cmp(&(b.1, b.2))));
    for &(_, i, j) in &cands {
        if !out.has(&i) && !out.has(&j) {
            pair(&mut out, i, j);
        }
    }
    // A triangle left over takes a neighbor whose partner can pair with another one left over.
    let mut adj: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for &(_, i, j) in &cands {
        adj.entry(i).or_default().push(j);
        adj.entry(j).or_default().push(i);
    }
    adj.values_mut().for_each(|l| l.sort_unstable());
    let mut changed = true;
    while changed {
        changed = false;
        for (&u, near) in &adj {
            if out.has(&u) {
                continue;
            }
            for &v in near {
                let Some(&w) = out.get(&v) else {
                    pair(&mut out, u, v);
                    changed = true;
                    break;
                };
                let Some(x) = adj.get(&w).and_then(|l| l.iter().copied().find(|c| *c != u && !out.has(c))) else { continue };
                pair(&mut out, u, v);
                pair(&mut out, w, x);
                changed = true;
                break;
            }
        }
    }
    out
}

/// The pairs that are a four-sided face to the user too: stored quads, loose triangles, and a face that is cut in those two
/// triangles and no more. Two triangles inside a larger face are left out. For what walks from face to face; what works on the
/// cut itself (subdivide, decimate) takes all of `quad_pairs`.
pub fn quad_faces(m: &HullMesh, pairs: &JsMap<u32, u32>) -> JsMap<u32, u32> {
    let mut size: HashMap<u32, u32> = HashMap::new();
    m.tris.iter().filter(|t| t.group != NO_GROUP).for_each(|t| *size.entry(t.group).or_insert(0) += 1);
    let alone = |i: &u32| size.get(&m.tris[*i as usize].group).is_none_or(|n| *n == 2);
    pairs.iter().filter(|(i, _)| alone(i)).map(|(i, j)| (*i, *j)).collect()
}

/// How many faces an edge of more than two has, and where it is: "part 5 has three faces on one edge at (1.0, 2.0, 0.0)".
fn too_many(m: &HullMesh, name: &str, (a, b): (u32, u32), users: usize) -> String {
    const COUNT_WORDS: [&str; 10] = ["no", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine"];
    let n = COUNT_WORDS.get(users).map_or_else(|| users.to_string(), |w| w.to_string());
    format!("{name} has {n} faces on one edge at {}", point_text(&mid(&m.pos[a as usize], &m.pos[b as usize])))
}

/// The edges of `m` (edgeUses), after refusing a mesh with an edge used by more than two triangles: for the tools that need each edge shared by two faces, wherever it is (plan, decision 23). A tool that changes a few faces asks `BadEdges`.
pub fn two_faces_per_edge(m: &HullMesh, name: &str, what: &str) -> Result<EdgeUses, SohError> {
    let uses = edge_uses(m);
    if let Some((e, users)) = uses.iter().find(|x| x.1.len() > 2) {
        return Err(SohError::new(format!("{what}: {}; these tools need each edge shared by two faces", too_many(m, name, *e, users.len()))));
    }
    Ok(uses)
}

/// The bad edges of a mesh, those used by more than two triangles, for a tool that changes a few of its faces: only one near
/// those is refused. The tool then finds at most two triangles at every edge of the faces it changes and of those beside them,
/// and at every edge that ends at a corner of the faces it changes, so it may walk round those corners. Anywhere else it must
/// not count on two, and leaves the faces as they are.
pub struct BadEdges<'a> {
    m: &'a HullMesh,
    uses: &'a EdgeUses,
    /// Each with its triangles, in the order of `uses`.
    bad: Vec<((u32, u32), &'a [u32])>,
    /// For each triangle, the first triangle of its face as the user has it (as faces.rs `face_numbers`), and whether a bad
    /// edge is near that face. Both empty where no edge is bad.
    face: Vec<u32>,
    close: Vec<bool>,
}

impl<'a> BadEdges<'a> {
    /// `uses`: the edges of `m`.
    pub fn of(m: &'a HullMesh, uses: &'a EdgeUses) -> BadEdges<'a> {
        let bad: Vec<_> = uses.iter().filter(|x| x.1.len() > 2).map(|(e, l)| (*e, &l[..])).collect();
        if bad.is_empty() {
            return BadEdges { m, uses, bad, face: vec![], close: vec![] };
        }
        let face = first_of_face(m);
        let own: HashSet<u32> = bad.iter().flat_map(|x| x.1).map(|i| face[*i as usize]).collect();
        let ends: HashSet<u32> = bad.iter().flat_map(|((a, b), _)| [*a, *b]).collect();
        let mut near = around(m, uses, &face, &own).0;
        near.extend(m.tris.iter().zip(&face).filter(|(t, _)| t.v.iter().any(|v| ends.contains(v))).map(|x| *x.1));
        let close = face.iter().map(|f| near.contains(f)).collect();
        BadEdges { m, uses, bad, face, close }
    }

    /// Whether a bad edge is near the face of triangle `i`: it belongs to that face or to one that shares an edge with it, or
    /// ends at a corner of it. A face is judged whole, whichever of its triangles is named.
    pub fn near(&self, i: u32) -> bool {
        self.close.get(i as usize) == Some(&true)
    }

    /// Refuses a change of the faces of the triangles `changed` where a bad edge is near one of them (`near`), by its place.
    /// `name` names the mesh ("part 5"), `what` begins the refusal.
    pub fn check(&self, changed: impl IntoIterator<Item = u32>, name: &str, what: &str) -> Result<(), SohError> {
        let mine: HashSet<u32> = changed.into_iter().filter(|i| self.near(*i)).map(|i| self.face[i as usize]).collect();
        if mine.is_empty() {
            return Ok(());
        }
        let (faces, corners) = around(self.m, self.uses, &self.face, &mine);
        let is_near = |((a, b), on): &&((u32, u32), &[u32])| corners.contains(a) || corners.contains(b) || on.iter().any(|i| faces.contains(&self.face[*i as usize]));
        let Some((e, on)) = self.bad.iter().find(is_near) else { return Ok(()) };
        Err(SohError::new(format!("{what}: {}, on or beside the faces this would change; delete the extra face there first, or work farther from that edge", too_many(self.m, name, *e, on.len()))))
    }
}

/// These faces with those that share an edge with one of them, and the corners of these faces alone. `face`: each triangle's.
fn around(m: &HullMesh, uses: &EdgeUses, face: &[u32], mine: &HashSet<u32>) -> (HashSet<u32>, HashSet<u32>) {
    let (mut faces, mut corners) = (mine.clone(), HashSet::new());
    for t in m.tris.iter().zip(face).filter(|x| mine.contains(x.1)).map(|x| x.0) {
        corners.extend(t.v);
        for k in 0..3 {
            let (a, b) = (t.v[k], t.v[(k + 1) % 3]);
            faces.extend(uses.get(&(a.min(b), a.max(b))).into_iter().flatten().map(|j| face[*j as usize]));
        }
    }
    (faces, corners)
}

/// For each triangle, the first one of its face: its group's, else its stored quad's, else that of the pair two loose ones make.
fn first_of_face(m: &HullMesh) -> Vec<u32> {
    let pairs = quad_faces(m, &quad_pairs(m));
    let mut first: HashMap<u32, u32> = HashMap::new();
    m.tris.iter().enumerate().map(|(i, t)| {
        let i = i as u32;
        if t.group != NO_GROUP {
            return *first.entry(t.group).or_insert(i);
        }
        // A stored quad is one face even where its halves don't pair.
        let other = t.quad_of.or_else(|| pairs.get(&i).copied().filter(|j| m.tris[*j as usize].quad_of.is_none()));
        other.filter(|j| m.tris[*j as usize].group == NO_GROUP).map_or(i, |j| i.min(j))
    }).collect()
}
