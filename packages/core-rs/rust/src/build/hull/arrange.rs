// SPDX-License-Identifier: MIT
//! The second part of the solid cut: every triangle the meeting line touches is cut along it in its own plane, the
//! meeting line is traced into closed seams, and the pieces and untouched faces are flooded into regions for the boolean
//! to keep or drop one region at a time (build/hull/arrange.ts).
//!
//! **Welded ids.** Both solids share one id space: contact point k is id k; a corner of either solid that is a contact
//! point (or a cutter corner on a target corner) has that point's id; every other corner gets an id of its own, the
//! target's first. Every corner of a piece with a given id is at that id's one position, so the two solids' pieces meet
//! bit for bit along the seam.
//!
//! **Which points lie on a triangle** is decided by the points' keys, so the two triangles on an edge always agree. A
//! corner of the other solid is the one point with no key here: it is placed once per edge (on it when within FUZZ) or
//! else inside the triangle it lies on. A face using a moved corner counts as touched and comes back as pieces.

use crate::build::cdt::triangulate;
use crate::build::hull::bevel::cut::orient2;
use crate::build::hull::contacts::{other, Contacts, PointKey, WedgeRelation};
use crate::build::hull::frames::point_text;
use crate::build::hull::kernel::{bary_corner, closest_on_tri, plane_axes, segment_distance, Corner, HullMesh, Tri, TriGrid, SNAP_FT};
use crate::format::errors::SohError;
use crate::geometry::rasterise::{fuzzy_eq, tri_normal, FUZZ};
use crate::given::Which;
use crate::js::map::JsSet;
use crate::planned::Makers;
use crate::vec3::{cross, distance, dot, length, mid, sub, Vec2, Vec3};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// A triangle of the cut surface: corners in the game's winding (clockwise seen from outside, as MeshTri.c), each with its UV, normal and trailer (the source triangle's corners mixed by baryCorner for a new point) and its position ...
#[derive(Clone)]
pub struct Piece {
    pub c: [Corner; 3],
    pub attr: Vec<u8>,
    pub from: Which,
    pub tri: u32,
    pub face: u32,
    pub region: u32,
    pub on: Option<PieceOn>,
    pub ids: [u32; 3],
}

named! {
    /// A triangle of the cut surface: corners in the game's winding (clockwise seen from outside, as MeshTri.c), each with its UV, normal and trailer (the source triangle's corners mixed by baryCorner for a new point) and its position ...
    pub enum PieceOn {
        Same = "same",
        Opposite = "opposite",
    }
}

/// The two solids cut along where they meet.
#[derive(Clone)]
pub struct Arranged {
    pub pieces: Vec<Piece>,
    pub untouched: Vec<ArrangedUntouched>,
    /// How many regions there are, numbered from 0 in the order met: the target's faces first.
    pub regions: u32,
    pub seams: Vec<ArrangedSeam>,
    pub lines: Vec<ArrangedLine>,
}

#[derive(Clone)]
pub struct ArrangedUntouched {
    pub from: Which,
    pub face: u32,
    pub region: u32,
}

#[derive(Clone)]
pub struct ArrangedSeam {
    pub ids: Vec<u32>,
    pub pos: Vec<Vec3>,
}

#[derive(Clone)]
pub struct ArrangedLine {
    pub ids: Vec<u32>,
    pub pos: Vec<Vec3>,
    pub wedge: WedgeRelation,
}

const MOVE: &str = "move the cutter about 0.02 ft";

/// An edge or a segment by its two points, the lower first.
pub(crate) type EdgeKey = (u32, u32);

pub(crate) fn ekey(x: u32, y: u32) -> EdgeKey {
    if x < y { (x, y) } else { (y, x) }
}

const fn name(s: Which) -> &'static str {
    match s {
        Which::A => "the target",
        Which::B => "the cutter",
    }
}

/// Whether triangle i of a mesh has three corners and area.
fn ok_tri(m: &HullMesh, i: u32) -> bool {
    let v = m.tris[i as usize].v;
    if v[0] == v[1] || v[1] == v[2] || v[2] == v[0] {
        return false;
    }
    let [p, q, r] = v.map(|v| &m.pos[v as usize]);
    length(&cross(&sub(q, p), &sub(r, p))) > 0.0
}

/// `k` put into a key's list, once.
fn push<K: Eq + std::hash::Hash>(m: &mut HashMap<K, Vec<u32>>, key: K, k: u32) {
    let l = m.entry(key).or_default();
    if !l.contains(&k) {
        l.push(k);
    }
}

/// A seam segment on a triangle, with the relation when one solid's wedge round the line lies in the other's.
type Seg = (u32, u32, Option<WedgeRelation>);

/// One solid as the cut reads it.
#[derive(Default)]
struct Side {
    /// The welded id of each of its corners.
    id: Vec<u32>,
    /// Points on each edge (welded corner ids of its own mesh).
    on_edge: HashMap<EdgeKey, Vec<u32>>,
    /// Points inside each triangle.
    in_tri: HashMap<u32, Vec<u32>>,
    segs: HashMap<u32, Vec<Seg>>,
    /// The other's triangles lying in each triangle's plane and over it, and whether they face the same way.
    partners: HashMap<u32, Vec<(u32, bool)>>,
}

/// What the cutting of the triangles adds to: the seam edges, split at the points on them.
#[derive(Default)]
struct Seams {
    segs: HashSet<EdgeKey>,
    /// The relations of each seam edge cut from a nested segment (see Arranged.lines).
    nested: HashMap<EdgeKey, HashSet<WedgeRelation>>,
    /// Seam edges cut from a segment that isn't nested (a crossing).
    crossing: HashSet<EdgeKey>,
}

struct Cutter<'a> {
    m: [&'a HullMesh; 2],
    sides: [Side; 2],
    pos: Vec<Vec3>,
    what: &'a str,
}

/// A piece or an untouched face, for the flood.
struct Item {
    from: Which,
    on: bool,
    edges: Vec<[u32; 2]>,
    /// The piece's index, or the untouched face.
    is: Result<usize, u32>,
}

/// Cuts the two solids of `c` along where they meet. Each touched triangle (one with contact points on its edges or inside it, seam segments, or a coplanar partner) is re-triangulated in its plane by the constrained Delaunay triangulation: its outline given as constraints already split at the points on each edge, its seam segments split at the points lying on them, so no two constraints cross; the triangles inside the outline kept. A face with a touched triangle or a moved corner comes back as pieces (its other triangles whole). Regions are flooded, within each solid, across shared edges that are not seam edges: every seam segment, and every edge of a piece lying on the other solid's surface. The seam segments, less those with on pieces all round (inside a coplanar overlap), are traced into closed loops, except those where one solid's wedge round an edge lies inside the other's, which are returned as `lines`. Refuses, with `what` first, where a loop doesn't close, where a triangle can't be cut cleanly, and where no loop is left and the shapes only touch along a line or at a point.
pub fn arrange(c: &Contacts, what: &str) -> Result<Arranged, SohError> {
    let count = c.points.len() as u32;
    let mut cut = Cutter { m: [&c.a, &c.b], sides: Default::default(), pos: c.points.iter().map(|p| p.pos).collect(), what };
    cut.weld(c);
    cut.place_points(c, count)?;
    for s in &c.segs {
        let nested = s.wedge.filter(|w| matches!(w, WedgeRelation::AInB | WedgeRelation::BInA));
        cut.sides[s.tri.of as usize].segs.entry(s.tri.i).or_default().push((s.p, s.q, nested));
    }
    for p in &c.coplanar {
        cut.sides[0].partners.entry(p.a).or_default().push((p.b, p.same));
        cut.sides[1].partners.entry(p.b).or_default().push((p.a, p.same));
    }

    // ---- pieces
    let mut items: Vec<Item> = vec![];
    let mut pieces: Vec<Piece> = vec![];
    let mut seam = Seams::default();
    for x in [Which::A, Which::B] {
        let (m, side) = (cut.m[x as usize], &cut.sides[x as usize]);
        let faces = m.tris.iter().map(|t| t.face as usize + 1).max().unwrap_or(0);
        let mut face_touched = vec![false; faces];
        let mut of_face: Vec<Vec<u32>> = vec![vec![]; faces];
        for (i, t) in m.tris.iter().enumerate() {
            let k = i as u32;
            of_face[t.face as usize].push(k);
            let touched = side.segs.contains_key(&k)
                || side.in_tri.contains_key(&k)
                || side.partners.contains_key(&k)
                || (0..3).any(|j| side.on_edge.contains_key(&ekey(t.v[j], t.v[(j + 1) % 3])))
                || (0..3).any(|j| !fuzzy_eq(&m.pos[t.v[j] as usize], &t.c[j].pos));
            if touched {
                face_touched[t.face as usize] = true;
            }
        }
        for (i, t) in m.tris.iter().enumerate() {
            let i = i as u32;
            if !face_touched[t.face as usize] {
                // An untouched face goes in whole, once, where its first triangle is.
                let tris = &of_face[t.face as usize];
                if tris[0] == i {
                    let edges = tris.iter().flat_map(|u| {
                        let v = m.tris[*u as usize].v.map(|v| side.id[v as usize]);
                        (0..3).map(move |j| [v[j], v[(j + 1) % 3]])
                    });
                    items.push(Item { from: x, on: false, edges: edges.collect(), is: Err(t.face) });
                }
                continue;
            }
            if !ok_tri(m, i) {
                continue;
            }
            for pc in cut.triangle(x, i, &mut seam)? {
                items.push(Item { from: x, on: pc.on.is_some(), edges: (0..3).map(|k| [pc.ids[k], pc.ids[(k + 1) % 3]]).collect(), is: Ok(pieces.len()) });
                pieces.push(pc);
            }
        }
    }

    // ---- regions: flooded within each solid across shared edges that aren't seam edges
    let mut on_edges: HashSet<EdgeKey> = HashSet::new();
    let mut off_round: HashSet<EdgeKey> = HashSet::new();
    for it in &items {
        let into = if it.on { &mut on_edges } else { &mut off_round };
        into.extend(it.edges.iter().map(|[x, y]| ekey(*x, *y)));
    }
    let mut parent: Vec<usize> = (0..items.len()).collect();
    fn find(parent: &mut [usize], mut k: usize) -> usize {
        while parent[k] != k {
            parent[k] = parent[parent[k]];
            k = parent[k];
        }
        k
    }
    let mut first_on: HashMap<(Which, EdgeKey), usize> = HashMap::new();
    for (k, it) in items.iter().enumerate() {
        for &[x, y] in &it.edges {
            let e = ekey(x, y);
            if x == y || seam.segs.contains(&e) || on_edges.contains(&e) {
                continue;
            }
            let o = *first_on.entry((it.from, e)).or_insert(k);
            if o != k {
                let (r, s) = (find(&mut parent, o), find(&mut parent, k));
                if r != s {
                    parent[r.max(s)] = r.min(s);
                }
            }
        }
    }
    let mut number: HashMap<usize, u32> = HashMap::new();
    let mut untouched = vec![];
    for (k, it) in items.iter().enumerate() {
        let next = number.len() as u32;
        let r = *number.entry(find(&mut parent, k)).or_insert(next);
        match it.is {
            Ok(p) => pieces[p].region = r,
            Err(face) => untouched.push(ArrangedUntouched { from: it.from, face, region: r }),
        }
    }

    // ---- seams and lines: the seam edges, less those inside a coplanar overlap (on pieces all round)
    let mut kept: Vec<EdgeKey> = seam.segs.iter().copied().filter(|e| off_round.contains(e)).collect();
    kept.sort();
    // Crossings are traced into seams. An edge cut only from nested segments goes into a line with its relation; one cut
    // from a crossing segment too is traced.
    let mut crossings: Vec<EdgeKey> = vec![];
    let mut nested_edges: [Vec<EdgeKey>; 2] = Default::default();
    let pos = &cut.pos;
    for e in kept {
        match seam.nested.get(&e) {
            Some(n) if !seam.crossing.contains(&e) => {
                if n.len() > 1 {
                    return Err(SohError::new(format!("{what}: four faces would meet along the line at {}, which can't be closed; {MOVE}", point_text(&mid(&pos[e.0 as usize], &pos[e.1 as usize])))));
                }
                nested_edges[usize::from(!n.contains(&WedgeRelation::AInB))].push(e);
            }
            _ => crossings.push(e),
        }
    }
    let pos_of = |ids: &[u32]| ids.iter().map(|g| pos[*g as usize]).collect::<Vec<Vec3>>();
    let stops = |g: u32| SohError::new(format!("{what}: the line where the two shapes meet stops at {} instead of closing; {MOVE}", point_text(&pos[g as usize])));

    // Seams. Each walk starts at the lowest id with an unused edge and takes the lowest unused neighbor each step. Where
    // it comes back to a point already in the loop, that sub-loop is closed off as a seam of its own and the walk goes on.
    // A stretch of crossings that borders a coplanar overlap and has a point where an odd number of its edges meet can't
    // be traced into loops: which line the result keeps there depends on the operation. Such stretches, where every such
    // point is an end of an edge bordering the overlap, stay seam edges for the regions but aren't traced; the boolean
    // traces its seams from what it keeps. Any other stretch with such a point is a line that stops there: refused.
    {
        let all = adjacency(&crossings);
        let mut seen: HashSet<u32> = HashSet::new();
        let mut drop: HashSet<EdgeKey> = HashSet::new();
        for &start in all.keys() {
            if !seen.insert(start) {
                continue;
            }
            let mut part = vec![];
            let mut todo = vec![start];
            while let Some(g) = todo.pop() {
                part.push(g);
                for &y in &all[&g] {
                    if seen.insert(y) {
                        todo.push(y);
                    }
                }
            }
            let mut odd: Vec<u32> = part.iter().copied().filter(|g| all[g].len() % 2 == 1).collect();
            odd.sort();
            if odd.is_empty() {
                continue;
            }
            // An end anywhere else is a line that stops, refused as the walk below would.
            if let Some(loose) = odd.into_iter().find(|g| !all[g].iter().any(|y| on_edges.contains(&ekey(*g, *y)))) {
                return Err(stops(loose));
            }
            drop.extend(part.iter().flat_map(|g| all[g].iter().map(|y| ekey(*g, *y))));
        }
        crossings.retain(|e| !drop.contains(e));
    }
    let adj = adjacency(&crossings);
    let mut used: HashSet<EdgeKey> = HashSet::new();
    let mut seams = vec![];
    let unused = |used: &HashSet<EdgeKey>, adj: &BTreeMap<u32, Vec<u32>>, g: u32| adj[&g].iter().copied().find(|y| !used.contains(&ekey(g, *y)));
    for &start in adj.keys() {
        while let Some(first) = unused(&used, &adj, start) {
            let mut ring = vec![start];
            let mut place: HashMap<u32, usize> = HashMap::from([(start, 0)]);
            used.insert(ekey(start, first));
            let mut cur = first;
            while cur != start {
                if let Some(&k) = place.get(&cur) {
                    let sub = ring.split_off(k + 1);
                    for g in &sub {
                        place.remove(g);
                    }
                    let mut closed = vec![cur];
                    closed.extend(sub);
                    seams.push(ArrangedSeam { pos: pos_of(&closed), ids: closed });
                } else {
                    place.insert(cur, ring.len());
                    ring.push(cur);
                }
                let next = unused(&used, &adj, cur).ok_or_else(|| stops(cur))?;
                used.insert(ekey(cur, next));
                cur = next;
            }
            seams.push(ArrangedSeam { pos: pos_of(&ring), ids: ring });
        }
    }

    // Lines: longest chains of nested edges with one relation, broken where more or fewer than two meet.
    let mut lines = vec![];
    for (wedge, edges) in [WedgeRelation::AInB, WedgeRelation::BInA].into_iter().zip(&nested_edges) {
        let adj = adjacency(edges);
        let mut used: HashSet<EdgeKey> = HashSet::new();
        // Chains from their ends (and branch points) first, then any that close on themselves.
        for ends in [true, false] {
            for (&g, near) in &adj {
                if ends && near.len() == 2 {
                    continue;
                }
                for &y in near {
                    if !used.insert(ekey(g, y)) {
                        continue;
                    }
                    let mut ids = vec![g];
                    let mut cur = y;
                    loop {
                        ids.push(cur);
                        if cur == g || adj[&cur].len() != 2 {
                            break;
                        }
                        let Some(next) = unused(&used, &adj, cur) else { break };
                        used.insert(ekey(cur, next));
                        cur = next;
                    }
                    lines.push(ArrangedLine { pos: pos_of(&ids), ids, wedge });
                }
            }
        }
    }

    // No seam: the shapes only touch along a line or at a point. Segments with none of these (every one inside a
    // coplanar overlap) are left to the boolean.
    if seams.is_empty() {
        if let Some(l) = lines.first() {
            let p = mid(&l.pos[0], &l.pos[l.pos.len() - 1]);
            return Err(SohError::new(format!("{what}: the shapes only touch along a line at {}; move the cutter into the target or clear of it", point_text(&p))));
        }
        if count > 0 && c.segs.is_empty() {
            return Err(SohError::new(format!("{what}: the cutter doesn't reach the target, it only touches it at {}; move the cutter into the target or clear of it", point_text(&pos[0]))));
        }
    }
    Ok(Arranged { pieces, untouched, regions: number.len() as u32, seams, lines })
}

/// The points at the other end of each point's edges, ascending; the points ascending too.
pub(crate) fn adjacency(edges: &[EdgeKey]) -> BTreeMap<u32, Vec<u32>> {
    let mut adj: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for (x, y) in edges {
        adj.entry(*x).or_default().push(*y);
        adj.entry(*y).or_default().push(*x);
    }
    for l in adj.values_mut() {
        l.sort();
        l.dedup();
    }
    adj
}

impl Cutter<'_> {
    /// Gives every corner of both solids its welded id, and a place in `pos` where it isn't a contact point.
    fn weld(&mut self, c: &Contacts) {
        let mut own: [HashMap<u32, u32>; 2] = Default::default();
        // A cutter corner on a target corner has the target corner's point: found within FUZZ of it, among the target's
        // corner points in cells SNAP_FT wide (contacts keeps other corners at least that far from them).
        let cell_of = |p: &Vec3| p.map(|x| (x / SNAP_FT).floor() as i64);
        let mut target_corners: HashMap<[i64; 3], Vec<u32>> = HashMap::new();
        for (k, p) in c.points.iter().enumerate() {
            if let PointKey::Corner { of, id } = p.key {
                own[of as usize].insert(id, k as u32);
                if of == Which::A {
                    target_corners.entry(cell_of(&p.pos)).or_default().push(k as u32);
                }
            }
        }
        let on_target_corner = |p: &Vec3| {
            let mut best: Option<(f64, u32)> = None;
            let [x, y, z] = cell_of(p);
            for i in -1..=1 {
                for j in -1..=1 {
                    for k in -1..=1 {
                        for &q in target_corners.get(&[x + i, y + j, z + k]).into_iter().flatten() {
                            let d = distance(&c.points[q as usize].pos, p);
                            if d <= FUZZ && best.is_none_or(|(bd, b)| d < bd || (d == bd && q < b)) {
                                best = Some((d, q));
                            }
                        }
                    }
                }
            }
            best.map(|b| b.1)
        };
        for x in [Which::A, Which::B] {
            for (v, p) in self.m[x as usize].pos.iter().enumerate() {
                let mut k = own[x as usize].get(&(v as u32)).copied();
                if x == Which::B {
                    k = k.or_else(|| on_target_corner(p));
                }
                self.sides[x as usize].id.push(k.unwrap_or(self.pos.len() as u32));
                if k.is_none() {
                    self.pos.push(*p);
                }
            }
        }
    }

    /// Puts each contact point on the edges and in the triangles it lies on.
    fn place_points(&mut self, c: &Contacts, count: u32) -> Result<(), SohError> {
        // For each solid, the point ids that are its own corners.
        let corner_ids = [0, 1].map(|x: usize| self.sides[x].id.iter().copied().filter(|k| *k < count).collect::<HashSet<u32>>());
        // Corners of the other solid (points with no key on this side) to place on the surface.
        let mut loose: [Vec<u32>; 2] = Default::default();
        for (k, p) in c.points.iter().enumerate() {
            let k = k as u32;
            match p.key {
                PointKey::EdgeTri { of, edge, tri } => {
                    push(&mut self.sides[of as usize].on_edge, ekey(edge[0], edge[1]), k);
                    push(&mut self.sides[other(of) as usize].in_tri, tri, k);
                }
                PointKey::EdgeEdge { a, b } => {
                    push(&mut self.sides[0].on_edge, ekey(a[0], a[1]), k);
                    push(&mut self.sides[1].on_edge, ekey(b[0], b[1]), k);
                }
                PointKey::Corner { of, .. } => {
                    let y = other(of) as usize;
                    if !corner_ids[y].contains(&k) {
                        loose[y].push(k);
                    }
                }
            }
        }
        for x in [Which::A, Which::B] {
            let loose = &loose[x as usize];
            if loose.is_empty() {
                continue;
            }
            let (m, side) = (self.m[x as usize], &mut self.sides[x as usize]);
            let tri: Vec<Tri> = m.tris.iter().map(|t| t.v.map(|v| m.pos[v as usize])).collect();
            let grid = TriGrid::new(&tri);
            for &k in loose {
                let p = &self.pos[k as usize];
                // Whether the point lies on an edge, decided once per edge: the same answer from both its triangles.
                let on = |e: EdgeKey| segment_distance(p, p, &m.pos[e.0 as usize], &m.pos[e.1 as usize]).d <= FUZZ;
                let mut placed = false;
                for i in grid.near(&p.map(|x| x - FUZZ), &p.map(|x| x + FUZZ)) {
                    if !ok_tri(m, i) || distance(&closest_on_tri(p, &tri[i as usize]), p) > FUZZ {
                        continue;
                    }
                    placed = true;
                    let v = m.tris[i as usize].v;
                    let mut edge = false;
                    for j in 0..3 {
                        let e = ekey(v[j], v[(j + 1) % 3]);
                        if on(e) {
                            push(&mut side.on_edge, e, k);
                            edge = true;
                        }
                    }
                    if !edge {
                        push(&mut side.in_tri, i, k);
                    }
                }
                if !placed {
                    return Err(SohError::new(format!("{}: the corner of {} at {} touches {} but no face of it there; {MOVE}", self.what, name(other(x)), point_text(p), name(x))));
                }
            }
        }
        Ok(())
    }

    /// Triangle i of X cut along the points and seam segments on it, as pieces (region filled in later).
    fn triangle(&self, x: Which, i: u32, seam: &mut Seams) -> Result<Vec<Piece>, SohError> {
        let (m, side, pos, what) = (self.m[x as usize], &self.sides[x as usize], &self.pos, self.what);
        let t = &m.tris[i as usize];
        let tri: Tri = t.v.map(|v| m.pos[v as usize]);
        let n = tri_normal(&tri);
        let [e1, e2] = plane_axes(&n);
        let flat = |p: &Vec3| -> Vec2 { [dot(p, &e1), dot(p, &e2)] };
        // Local points: the three corners (stored order), then the points on the edges, then those inside.
        let mut gid: Vec<u32> = t.v.map(|v| side.id[v as usize]).to_vec();
        let mut local: HashMap<u32, u32> = gid.iter().enumerate().map(|(k, g)| (*g, k as u32)).collect();
        let mut add = |g: u32| {
            *local.entry(g).or_insert_with(|| {
                gid.push(g);
                gid.len() as u32 - 1
            })
        };
        // The outline counterclockwise seen from outside (stored corners 0, 2, 1), each edge split at its points in the
        // order they lie along the edge from its lower welded corner, so both triangles on an edge split it alike.
        let mut outline: Vec<u32> = vec![];
        for (k, l) in [(0, 2), (2, 1), (1, 0)] {
            outline.push(k as u32);
            let e = ekey(t.v[k], t.v[l]);
            let Some(on) = side.on_edge.get(&e) else { continue };
            let lo = &m.pos[e.0 as usize];
            let d = sub(&m.pos[e.1 as usize], lo);
            let far = |x: u32| dot(&sub(&pos[x as usize], lo), &d);
            let mut along = on.clone();
            along.sort_by(|x, y| far(*x).partial_cmp(&far(*y)).unwrap_or(Ordering::Equal).then(x.cmp(y)));
            if t.v[k] != e.0 {
                along.reverse();
            }
            outline.extend(along.into_iter().map(&mut add));
        }
        // How many points are on the outline: they were numbered first.
        let boundary_points = outline.iter().max().map_or(0, |k| *k as usize + 1);
        for g in side.in_tri.get(&i).into_iter().flatten() {
            add(*g);
        }
        let mut segs: Vec<Seg> = vec![];
        for &(p, q, nested) in side.segs.get(&i).into_iter().flatten() {
            let (Some(lp), Some(lq)) = (local.get(&p), local.get(&q)) else {
                let g = if local.contains_key(&p) { q } else { p };
                return Err(SohError::new(format!("{what}: the meeting point at {} isn't on the face of {} it should cut; {MOVE}", point_text(&pos[g as usize]), name(x))));
            };
            segs.push((*lp, *lq, nested));
        }
        let at: Vec<Vec3> = gid.iter().map(|g| pos[*g as usize]).collect();
        let p2: Vec<Vec2> = at.iter().map(flat).collect();
        let corner_at = |k: u32| -> Corner {
            let p = at[k as usize];
            if k < 3 {
                return Corner { pos: p, ..t.c[k as usize].clone() };
            }
            // Weights of the triangle's corners at the point, from areas in the plane.
            let (a, b, c, q) = (&p2[0], &p2[1], &p2[2], &p2[k as usize]);
            let all = orient2(a, b, c);
            Corner { pos: p, ..bary_corner(&t.c, &[orient2(q, b, c) / all, orient2(a, q, c) / all, orient2(a, b, q) / all]) }
        };
        // Whether the piece lies in a coplanar partner of the other solid, and which way that partner faces.
        let on_of = |cs: &[Corner; 3]| -> Option<PieceOn> {
            let ps = side.partners.get(&i)?;
            let cen = flat(&[0, 1, 2].map(|k| (cs[0].pos[k] + cs[1].pos[k] + cs[2].pos[k]) / 3.0));
            let my = self.m[other(x) as usize];
            ps.iter()
                .find(|(j, _)| {
                    let u = my.tris[*j as usize].v.map(|v| flat(&my.pos[v as usize]));
                    let o = [orient2(&u[0], &u[1], &cen), orient2(&u[1], &u[2], &cen), orient2(&u[2], &u[0], &cen)];
                    o.iter().all(|x| *x > 0.0) || o.iter().all(|x| *x < 0.0)
                })
                .map(|(_, same)| if *same { PieceOn::Same } else { PieceOn::Opposite })
        };
        // The triangulation's triangles are counterclockwise seen from outside; stored clockwise, as the game winds.
        let piece_of = |[k0, k1, k2]: [u32; 3]| -> Piece {
            let order = [k0, k2, k1];
            let c = order.map(corner_at);
            Piece { on: on_of(&c), c, attr: t.attr.clone(), from: x, tri: i, face: t.face, region: 0, ids: order.map(|k| gid[k as usize]) }
        };
        if gid.len() == 3 && segs.is_empty() {
            return Ok(vec![piece_of([0, 2, 1])]);
        }

        // Seam segments split at every point of the triangle lying on them (a crossing of two of them is an edge-edge
        // point, so it is one of the points); what is left must not cross.
        let mut split: JsSet<EdgeKey> = JsSet::new();
        for (p, q, nested) in segs {
            let mut chain: Vec<(f64, u32)> = vec![];
            for (k, a) in at.iter().enumerate() {
                let k = k as u32;
                if k == p || k == q {
                    continue;
                }
                let r = segment_distance(a, a, &at[p as usize], &at[q as usize]);
                if r.d <= FUZZ && r.t > 0.0 && r.t < 1.0 {
                    chain.push((r.t, k));
                }
            }
            chain.sort_by(|x, y| x.0.partial_cmp(&y.0).unwrap_or(Ordering::Equal).then(x.1.cmp(&y.1)));
            let ks: Vec<u32> = std::iter::once(p).chain(chain.into_iter().map(|x| x.1)).chain([q]).collect();
            for w in ks.windows(2) {
                split.add(ekey(w[0], w[1]));
                let e = ekey(gid[w[0] as usize], gid[w[1] as usize]);
                seam.segs.insert(e);
                match nested {
                    Some(r) => drop(seam.nested.entry(e).or_default().insert(r)),
                    None => drop(seam.crossing.insert(e)),
                }
            }
        }
        let boundary: Vec<[u32; 2]> = outline.iter().enumerate().map(|(j, k)| [*k, outline[(j + 1) % outline.len()]]).collect();
        let bset: HashSet<EdgeKey> = boundary.iter().map(|[x, y]| ekey(*x, *y)).collect();
        let inner: Vec<EdgeKey> = split.iter().copied().filter(|e| !bset.contains(e)).collect();
        for (s, &(a0, a1)) in inner.iter().enumerate() {
            for &(b0, b1) in &inner[s + 1..] {
                if a0 == b0 || a0 == b1 || a1 == b0 || a1 == b1 {
                    continue;
                }
                let [a, b, c, d] = [a0, a1, b0, b1].map(|k| &p2[k as usize]);
                if orient2(a, b, c) * orient2(a, b, d) < 0.0 && orient2(c, d, a) * orient2(c, d, b) < 0.0 {
                    return Err(SohError::new(format!("{what}: two pieces of the meeting line cross on a face of {} near {} without a point where they cross; {MOVE}", name(x), point_text(&at[a0 as usize]))));
                }
            }
        }
        let fail = || SohError::new(format!("{what}: a face of {} at {} can't be cut cleanly along the meeting line; {MOVE}", name(x), point_text(&tri[0])));
        let constraints: Vec<EdgeKey> = boundary.iter().map(|[x, y]| (*x, *y)).chain(inner).collect();
        let tris = triangulate(&p2, constraints.iter().map(|(x, y)| [*x as _, *y as _]).collect::<Vec<_>>().as_slice(), what)?.tris;
        // The triangle on the left of each edge as it runs. Every constraint must be an edge of the result.
        let mut by_edge: HashMap<(u32, u32), usize> = HashMap::new();
        for (k, u) in tris.iter().enumerate() {
            for j in 0..3 {
                by_edge.insert((u[j], u[(j + 1) % 3]), k);
            }
        }
        if constraints.iter().any(|(x, y)| !by_edge.contains_key(&(*x, *y)) && !by_edge.contains_key(&(*y, *x))) {
            return Err(fail());
        }
        // Inside: the triangle on the left of each outline edge (walked counterclockwise), flooded across edges that
        // aren't on the outline; the triangle on its right is outside.
        let mut inside: Vec<Option<bool>> = vec![None; tris.len()];
        let mut todo: Vec<usize> = vec![];
        for &[x, y] in &boundary {
            for (e, is) in [((x, y), true), ((y, x), false)] {
                if let Some(&k) = by_edge.get(&e).filter(|k| inside[**k].is_none()) {
                    inside[k] = Some(is);
                    todo.push(k);
                }
            }
        }
        while let Some(k) = todo.pop() {
            let u = tris[k];
            for j in 0..3 {
                let (x, y) = (u[j], u[(j + 1) % 3]);
                if bset.contains(&ekey(x, y)) {
                    continue;
                }
                if let Some(&o) = by_edge.get(&(y, x)).filter(|o| inside[**o].is_none()) {
                    inside[o] = inside[k];
                    todo.push(o);
                }
            }
        }
        let kept: Vec<Piece> = tris.iter().zip(&inside).filter(|(_, i)| **i == Some(true)).map(|(u, _)| piece_of(*u)).collect();
        // A triangulation of a polygon with V points, B of them on its outline, has 2V - B - 2 triangles.
        if kept.len() + boundary_points + 2 != 2 * gid.len() || inside.contains(&None) {
            return Err(fail());
        }
        Ok(kept)
    }
}
