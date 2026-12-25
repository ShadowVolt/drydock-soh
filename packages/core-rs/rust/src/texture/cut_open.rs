// SPDX-License-Identifier: MIT
//! A closed piece cut open, so that the unwrap can lay it flat. Every continuous map of a closed surface to the plane has a
//! signed area of 0: a conformal solve of one collapses onto a line, at any scale, so no choice of size mends it. Nothing
//! here is ported from the game or from the TypeScript core.
//!
//! The cut is Sheffer's spanning tree of seams (Spanning Tree Seams for Reducing Parameterization Distortion of
//! Triangulated Surfaces, SMI 2002): it joins the corners round which the faces' angles don't add up to a full turn, as
//! only a cut through such a corner lets the faces round it lie flat, along the shortest ways over the faces' edges. A
//! ring's holes are opened by the loops left over between a tree of corners and a tree of faces (Erickson and
//! Whittlesey, Greedy Optimal Homotopy and Homology Generators, SODA 2005). What comes out is checked to be one piece with
//! one rim and no hole; anything else is refused, for the user to mark seams.

use crate::js::jsmath::{acos, cos};
use crate::js::map::JsSet;
use crate::mesh::Mesh;
use crate::texture::charts::{face_geom, outline_of, pos_key};
use crate::texture::lscm::{farthest, find, mesh_of_faces, FlatMesh, MeshOfIslandResult};
use crate::texture::uv::DEFAULT_CREASE_DEG;
use crate::vec3::{distance_hypot, dot, length_hypot, sub, Vec3};
use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap, HashMap, HashSet};
use std::f64::consts::PI;

/// How far from a full turn, in radians, the angles round a corner may add up and still lie flat: at a crease (1 degree),
/// and on a smooth surface (a tenth of a turn, Sheffer's), where every corner is a little off and a cut to each would leave
/// shreds.
const FLAT_AT_CREASE: f64 = PI / 180.0;
const FLAT_ON_SMOOTH: f64 = PI / 5.0;
/// A cut along a smooth edge counts as this many times its length, so that it keeps to the creases, where it shows least.
const SMOOTH_COST: f64 = 3.0;

/// Why a closed piece can't be cut open here.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum CutFault {
    /// No cut along its edges makes it one flat piece.
    Shape,
    /// Its pinned corners leave the cut no way that doesn't run on through one, which would then lie in two places.
    Pins,
}

/// An edge between faces of a piece.
struct Between {
    ends: [usize; 2],
    key: String,
    faces: Vec<usize>,
    cost: f64,
}

/// The shortest ways from some corners to all: how far, the corner each way starts at, and the last edge of it.
struct Ways {
    dist: Vec<f64>,
    from: Vec<usize>,
    via: Vec<Option<usize>>,
}

impl Ways {
    fn new(n: usize, edges: &[Between], at: &[Vec<usize>], starts: impl IntoIterator<Item = usize>) -> Ways {
        let mut w = Ways { dist: vec![f64::INFINITY; n], from: (0..n).collect(), via: vec![None; n] };
        let mut open = BinaryHeap::new();
        for s in starts {
            w.dist[s] = 0.0;
            open.push(Reverse((0u64, s)));
        }
        // A distance is 0 or more, so its bits order it.
        while let Some(Reverse((d, p))) = open.pop() {
            if d != w.dist[p].to_bits() {
                continue;
            }
            for &e in &at[p] {
                let to = edges[e].ends[usize::from(edges[e].ends[0] == p)];
                let far = w.dist[p] + edges[e].cost;
                if far < w.dist[to] {
                    (w.dist[to], w.from[to], w.via[to]) = (far, w.from[p], Some(e));
                    open.push(Reverse((far.to_bits(), to)));
                }
            }
        }
        w
    }

    /// The edges of the way to `p`, put into `into`.
    fn trace(&self, edges: &[Between], mut p: usize, into: &mut BTreeSet<usize>) {
        while let Some(e) = self.via[p] {
            into.insert(e);
            p = edges[e].ends[usize::from(edges[e].ends[0] == p)];
        }
    }
}

/// Joins two of a union's sets; false when they are one already.
fn join(up: &mut [usize], a: usize, b: usize) -> bool {
    let (a, b) = (find(up, a), find(up, b));
    if a != b {
        up[a.max(b)] = a.min(b);
    }
    a != b
}

/// How many triangles have each edge, those with two corners in one left out.
fn edge_counts<'a>(tris: impl IntoIterator<Item = &'a [u32; 3]>) -> HashMap<(u32, u32), u32> {
    let mut count = HashMap::new();
    for [a, b, c] in tris {
        if a != b && b != c && a != c {
            for (x, y) in [(a, b), (b, c), (c, a)] {
                *count.entry((*x.min(y), *x.max(y))).or_default() += 1;
            }
        }
    }
    count
}

/// Whether a mesh is one piece with one rim and no hole.
fn is_disk(m: &FlatMesh) -> bool {
    let tris: Vec<&[u32; 3]> = m.tris.as_chunks::<3>().0.iter().filter(|[a, b, c]| a != b && b != c && a != c).collect();
    let count = edge_counts(tris.iter().copied());
    let mut up: Vec<usize> = (0..m.pos.len() / 3).collect();
    let used: HashSet<u32> = tris.iter().flat_map(|t| t.iter().copied()).collect();
    let joins = count.keys().filter(|(a, b)| join(&mut up, *a as usize, *b as usize)).count();
    joins + 1 == used.len() && used.len() + tris.len() == count.len() + 1 && count.values().all(|c| *c <= 2) && count.values().any(|c| *c == 1)
}

/// The edges (as mesh_of_faces' `cut` names them) to cut besides `cut` for every closed piece of `faces` to lie flat: none
/// when no piece is closed. `island` is mesh_of_faces of them; `pinned` the posKeys of its pinned corners, which the cut ends
/// at and doesn't run through, so each stays one corner. A piece with every corner pinned is left, as nothing of it is laid.
pub fn cut_open(m: &Mesh, faces: &[u32], island: &MeshOfIslandResult, cut: &JsSet<String>, pinned: &HashSet<String>) -> Result<Vec<String>, CutFault> {
    let mesh = &island.mesh;
    let tris = mesh.tris.as_chunks::<3>().0;
    let n = mesh.pos.len() / 3;
    let mut up: Vec<usize> = (0..n).collect();
    for t in tris {
        join(&mut up, t[0] as usize, t[1] as usize);
        join(&mut up, t[0] as usize, t[2] as usize);
    }
    let root: Vec<usize> = (0..n).map(|i| find(&mut up, i)).collect();
    let count = edge_counts(tris);
    let open: HashSet<usize> = count.iter().filter(|(_, c)| **c == 1).map(|(e, _)| root[e.0 as usize]).collect();
    let closed: BTreeSet<usize> = count.keys().map(|e| root[e.0 as usize]).filter(|r| !open.contains(r)).collect();
    let mut out = vec![];
    for r in closed {
        let mine: Vec<(u32, &Vec<f64>)> = faces.iter().copied().zip(&island.corner).filter(|(_, ids)| ids.first().is_some_and(|i| root[*i as usize] == r)).collect();
        out.extend(open_piece(m, &mine, mesh, cut, pinned)?);
    }
    Ok(out)
}

/// cut_open for one piece: its faces, with their corners' numbers in `mesh`.
fn open_piece(m: &Mesh, mine: &[(u32, &Vec<f64>)], mesh: &FlatMesh, cut: &JsSet<String>, pinned: &HashSet<String>) -> Result<Vec<String>, CutFault> {
    let n = mesh.pos.len() / 3;
    let place = |i: usize| -> Vec3 { std::array::from_fn(|k| mesh.pos[3 * i + k]) };
    let ids: Vec<usize> = mine.iter().flat_map(|f| f.1.iter().map(|i| *i as usize)).collect::<BTreeSet<_>>().into_iter().collect();
    let is_pinned: HashSet<usize> = ids.iter().copied().filter(|i| pinned.contains(&pos_key(&place(*i)))).collect();
    if is_pinned.len() == ids.len() {
        return Ok(vec![]);
    }
    // ---- the edges between its faces. One inside a face can't be cut; where another face has it too, the two are kept apart
    // there.
    let mut out: Vec<String> = vec![];
    let mut edges: Vec<Between> = vec![];
    let mut number: HashMap<[usize; 2], usize> = HashMap::new();
    let mut inside: HashMap<[usize; 2], String> = HashMap::new();
    let mut angle = vec![0.0; n];
    for (k, (f, corner)) in mine.iter().enumerate() {
        let outline: HashSet<&str> = outline_of((m, *f)).iter().map(|e| &*e.key).collect();
        for t in corner.as_chunks::<3>().0 {
            let v = t.map(|i| i as usize);
            for c in 0..3 {
                let (o, a, b) = (v[c], v[(c + 1) % 3], v[(c + 2) % 3]);
                let (p, q) = (sub(&place(a), &place(o)), sub(&place(b), &place(o)));
                let l = length_hypot(&p) * length_hypot(&q);
                if l > 0.0 {
                    angle[o] += acos((dot(&p, &q) / l).clamp(-1.0, 1.0));
                }
                if o == a {
                    continue;
                }
                let (x, y) = (pos_key(&place(o)), pos_key(&place(a)));
                let key = if x < y { format!("{x}|{y}") } else { format!("{y}|{x}") };
                let ends = [o.min(a), o.max(a)];
                if !outline.contains(&*key) {
                    inside.insert(ends, key);
                    continue;
                }
                let e = *number.entry(ends).or_insert_with(|| {
                    edges.push(Between { ends, key, faces: vec![], cost: 0.0 });
                    edges.len() - 1
                });
                if !edges[e].faces.contains(&k) {
                    edges[e].faces.push(k);
                }
            }
        }
    }
    out.extend(inside.into_iter().collect::<std::collections::BTreeMap<_, _>>().into_values());
    edges.retain(|e| e.faces.len() > 1);
    // ---- what a cut along each costs: its length, more where it is smooth, nothing where the user marked it, and more than
    // all the rest together where it touches a pinned corner, so that the cut ends there
    let normals: Vec<Vec3> = mine.iter().map(|f| face_geom((m, f.0)).normal).collect();
    let crease = cos(DEFAULT_CREASE_DEG * PI / 180.0);
    let long = |e: &Between| distance_hypot(&place(e.ends[0]), &place(e.ends[1]));
    let past_all = SMOOTH_COST * edges.iter().map(long).sum::<f64>();
    // The corners the cut goes to: those marked, and those that can't lie flat without it.
    let mut ends: BTreeSet<usize> = BTreeSet::new();
    let mut creased = vec![false; n];
    for e in &mut edges {
        let sharp = e.faces.iter().any(|a| dot(&normals[*a], &normals[e.faces[0]]) < crease);
        if sharp {
            e.ends.iter().for_each(|i| creased[*i] = true);
        }
        let at_pins = e.ends.iter().filter(|i| is_pinned.contains(i)).count() as f64;
        e.cost = long(e) * if sharp { 1.0 } else { SMOOTH_COST } + at_pins * past_all;
        if cut.has(&e.key) {
            e.cost = 0.0;
            ends.extend(e.ends);
        }
    }
    let mut at: Vec<Vec<usize>> = vec![vec![]; n];
    for (k, e) in edges.iter().enumerate() {
        e.ends.iter().for_each(|i| at[*i].push(k));
    }
    let on_edges: Vec<usize> = ids.iter().copied().filter(|i| !at[*i].is_empty()).collect();
    ends.extend(on_edges.iter().filter(|i| (angle[**i] - 2.0 * PI).abs() > if creased[**i] { FLAT_AT_CREASE } else { FLAT_ON_SMOOTH }));
    // ---- the tree of ways between them. A cut of one edge opens nothing, so it is given farther corners until it has two.
    let mut tree: BTreeSet<usize> = BTreeSet::new();
    while tree.len() < 2 {
        let more = match ends.len() {
            0 if !on_edges.is_empty() => farthest(mesh, &on_edges, None).to_vec(),
            1 => farthest(mesh, &on_edges, ends.first().copied()).to_vec(),
            _ if tree.len() == 1 => {
                let w = Ways::new(n, &edges, &at, ends.iter().copied());
                on_edges.iter().copied().filter(|i| w.dist[*i].is_finite()).max_by(|a, b| w.dist[*a].total_cmp(&w.dist[*b])).into_iter().collect()
            }
            _ => vec![],
        };
        let had = ends.len();
        ends.extend(more);
        if ends.len() == had && (had < 2 || !tree.is_empty()) {
            return Err(CutFault::Shape);
        }
        // Mehlhorn's way: the shortest ways from all of them at once, and the tree of the edges where two of them meet.
        let w = Ways::new(n, &edges, &at, ends.iter().copied());
        let mut meets: Vec<(f64, usize)> = edges.iter().enumerate().map(|(k, e)| (w.dist[e.ends[0]] + e.cost + w.dist[e.ends[1]], k)).filter(|x| x.0.is_finite()).collect();
        meets.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let mut up: Vec<usize> = (0..n).collect();
        for (_, k) in meets {
            let [a, b] = edges[k].ends;
            if join(&mut up, w.from[a], w.from[b]) {
                tree.insert(k);
                w.trace(&edges, a, &mut tree);
                w.trace(&edges, b, &mut tree);
            }
        }
        if tree.is_empty() {
            return Err(CutFault::Shape);
        }
    }
    // ---- a ring's holes: the faces are joined by a tree over the edges that neither the cut nor the shortest ways to it use;
    // each edge left closes a loop with the ways from its two ends
    let w = Ways::new(n, &edges, &at, tree.iter().flat_map(|k| edges[*k].ends).collect::<BTreeSet<_>>());
    let ways: HashSet<usize> = w.via.iter().copied().flatten().collect();
    let mut rest: Vec<(f64, usize)> = (0..edges.len()).filter(|k| !tree.contains(k) && !ways.contains(k)).map(|k| (edges[k].ends.iter().map(|i| w.dist[*i]).sum::<f64>() + edges[k].cost, k)).collect();
    rest.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut up: Vec<usize> = (0..mine.len()).collect();
    for (_, k) in rest {
        let of = &edges[k].faces;
        if of[1..].iter().filter(|f| join(&mut up, of[0], **f)).count() == 0 {
            tree.insert(k);
            edges[k].ends.iter().for_each(|i| w.trace(&edges, *i, &mut tree));
        }
    }
    out.extend(tree.iter().map(|k| edges[*k].key.clone()).filter(|k| !cut.has(k)));
    // ---- whether it came right
    let all: JsSet<String> = cut.iter().cloned().chain(out.iter().cloned()).collect();
    let flat = mesh_of_faces(m, &mine.iter().map(|f| f.0).collect::<Vec<_>>(), Some(&all)).mesh;
    if !is_disk(&flat) {
        return Err(CutFault::Shape);
    }
    let copies = flat.pos.as_chunks::<3>().0.iter().filter(|p| pinned.contains(&pos_key(p))).count();
    if copies > is_pinned.len() { Err(CutFault::Pins) } else { Ok(out) }
}
