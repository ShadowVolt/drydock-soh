// SPDX-License-Identifier: MIT
//! The picked edges of a bevel as a graph: links (the edges), nodes (their ends), and what lies between the links round each
//! node. How much room a strip has, where its lines run and how a corner is closed are all worked out from this.
//! Nothing here is ported from the game. Units are feet, angles are in degrees.
//!
//! Round a node it always goes to the left, counter-clockwise seen from outside the solid. A mesh stores its triangles the other
//! way, clockwise.
//!
//! Where the surface at a corner of the mesh isn't one fan, as at a rim, at an edge of three faces or where two boxes touch in a
//! point, it is gone round piece by piece, and each piece with links is a node of its own.

use crate::build::hull::bevel::common::{DEG, FlatFace, MIN_BEND_DEG, flat_faces_of};
use crate::build::hull::kernel::{HullMesh, SNAP_FT};
use crate::build::hull::surface_walk::{Around, FanTri, key_of};
use crate::geometry::rasterise::FUZZ;
use crate::js::jsmath::atan2;
use crate::vec3::{Vec3, cross, distance, dot, length as len, sub, unit_recip as unit};
use std::collections::{BTreeMap, HashMap, HashSet};

/// An edge goes on past a node in another that turns no more than this from it, and bends at least this share as far.
const GOES_ON_DEG: f64 = 40.0;
const GOES_ON_BEND: f64 = 0.5;
/// An edge ends in a corner of the shape where at least this many plain edges bend by more than GENTLE_DEG. With fewer it fades out
/// in the surface.
const CORNER_CREASES: usize = 2;
/// A crease that bends no more than this, as the diagonal of a bent quad does, is part of a gentle surface and parts no faces.
pub(crate) const GENTLE_DEG: f64 = 12.0;
/// Two faces that bend more than this over their edge lie on each other.
const SHUT_DEG: f64 = 175.0;

/// A picked edge between two faces: its ends, the triangle on its left and right looking from ends[0] to ends[1] from outside,
/// how far they bend, and whether it sticks out.
#[derive(Debug)]
pub(crate) struct Link {
    pub ends: [u32; 2],
    pub sides: [u32; 2],
    pub bend_deg: f64,
    #[cfg_attr(not(test), allow(dead_code))]
    pub outer: bool,
}

/// What lies between two links round a node, going round to the left: the links, by their numbers in the graph (one and the same
/// where the node has no other; None for the open edge at a rim), the angle between them on the surface laid flat, and the plain
/// edges that bend on the way, each by its far end with its angle from where the sector begins. The link it begins at has it on its
/// left at ends[0], on its right at ends[1].
#[derive(Debug)]
pub(crate) struct Sector {
    pub from: Option<usize>,
    pub to: Option<usize>,
    pub angle: f64,
    pub creases: Vec<Crease>,
}

/// A plain edge that bends, in a sector: its far end, its angle from where the sector begins, and how far it bends.
#[derive(Debug)]
pub(crate) struct Crease {
    pub to: u32,
    pub at_deg: f64,
    pub bend_deg: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NodeKind {
    /// One link, and the edge ends in a corner of the shape, where two plain edges or more bend by more than GENTLE_DEG.
    End,
    /// Two links: the bevel turns from one into the other.
    Turn,
    /// Three links or more.
    Corner,
    /// The node lies on an open edge.
    Rim,
    /// Each link here stops by itself: the one there is goes on as a plain edge or fades out in the surface, or an edge of three
    /// faces or more ends here, or one between two faces turned against each other. Then all nodes at the corner are of this kind.
    Stop,
}

/// Where links end: the corner of the mesh, the links there in order to the left, and what lies between each and the next. It is one
/// piece of the surface at that corner; where several with links meet, each is a node, sorted by itself.
/// The first link of a whole fan is the one of the lowest number, and its last sector leads back to that. At a rim the first sector
/// leads from the open edge to the first link, and the last from the last link to the other open edge. A piece that breaks off at
/// an edge of three faces has only the sectors between its links.
#[derive(Debug)]
pub(crate) struct Node {
    pub v: u32,
    pub links: Vec<usize>,
    pub sectors: Vec<Sector>,
    pub kind: NodeKind,
}

/// Why a picked edge is no link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LeftWhy {
    /// It isn't between two faces: there is one or none, one is a needle without area, or the two are turned against each other.
    NoFaces,
    /// Its faces bend less than MIN_BEND_DEG.
    Flat,
    /// Three faces or more share it.
    ManyFaces,
    /// It is shorter than SNAP_FT.
    Short,
    /// Its faces bend more than SHUT_DEG: they lie on each other, as at the edge of a plate of no thickness.
    Shut,
}

/// The links in the order picked, the nodes in the order of their corners, the node at each end of each link, and the picked edges
/// that are no links. A corner may have several nodes, so a link's node is found by `at`, not by its corner.
#[derive(Debug)]
pub(crate) struct Graph {
    pub links: Vec<Link>,
    pub nodes: Vec<Node>,
    pub at: Vec<[usize; 2]>,
    pub left: Vec<([u32; 2], LeftWhy)>,
}

/// The graph of the edges `picked` of `m`, each taken once however often and whichever way round it is given.
pub(crate) fn graph_of(m: &HullMesh, around: &Around, picked: &[[u32; 2]]) -> Graph {
    let shape = Shape { m, around, flat: flat_faces_of(m) };
    let (mut links, mut left) = (vec![], vec![]);
    let mut had = HashSet::new();
    for e in picked.iter().filter(|e| had.insert(key_of(e[0], e[1]))) {
        match shape.link_at(*e) {
            Ok(l) => links.push(l),
            Err(why) => left.push((*e, why)),
        }
    }
    let mut ending: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (i, l) in links.iter().enumerate() {
        l.ends.iter().for_each(|v| ending.entry(*v).or_default().push(i));
    }
    let nodes: Vec<Node> = ending.iter().flat_map(|(v, l)| shape.nodes_at(*v, l, &links)).collect();
    let mut at = vec![[0; 2]; links.len()];
    for (i, n) in nodes.iter().enumerate() {
        n.links.iter().for_each(|l| at[*l][usize::from(links[*l].ends[1] == n.v)] = i);
    }
    Graph { links, nodes, at, left }
}

impl Link {
    /// The end that isn't v.
    fn far(&self, v: u32) -> u32 {
        if self.ends[0] == v { self.ends[1] } else { self.ends[0] }
    }
}

/// The angle between two directions, in degrees.
fn angle_deg(a: &Vec3, b: &Vec3) -> f64 {
    atan2(len(&cross(a, b)), dot(a, b)) / DEG
}

/// A stretch of the surface round a corner of the mesh: its triangles in order to the left, so each one's y, the far end of the
/// edge on its right, is the x of the one before. It is closed where the last leads back to the first; else it breaks off at both
/// ends.
struct Piece {
    tris: Vec<FanTri>,
    closed: bool,
}

/// The mesh, with the triangles round its corners and its flat faces.
struct Shape<'a> {
    m: &'a HullMesh,
    around: &'a Around,
    flat: HashMap<u32, FlatFace>,
}

impl Shape<'_> {
    /// The outward normal of a triangle, its flat face's where it is of one: a needle in it has none to go by. None for a loose one
    /// no higher than FUZZ, the distance at which corners are welded: which way it faces is chance.
    fn normal(&self, t: u32) -> Option<Vec3> {
        let t = &self.m.tris[t as usize];
        if let Some(f) = self.flat.get(&t.group) {
            return Some(f.n);
        }
        let [a, b, c] = t.v.map(|v| self.m.pos[v as usize]);
        let n = cross(&sub(&c, &a), &sub(&b, &a));
        let longest = distance(&a, &b).max(distance(&b, &c)).max(distance(&c, &a));
        (len(&n) > FUZZ * longest).then(|| unit(&n))
    }

    /// The link at an edge, or why it is none.
    fn link_at(&self, [a, b]: [u32; 2]) -> Result<Link, LeftWhy> {
        let runs = |t: u32, a: u32, b: u32| {
            let v = &self.m.tris[t as usize].v;
            (0..3).any(|k| v[k] == a && v[(k + 1) % 3] == b)
        };
        // A triangle lies on the right of the sides it runs along. One that runs both ways is welded into a line, and is no face.
        let beside = |a: u32, b: u32| -> Vec<u32> { self.around.on(key_of(a, b)).iter().copied().filter(|t| runs(*t, a, b) && !runs(*t, b, a)).collect() };
        let (left, right) = (beside(b, a), beside(a, b));
        if left.len() + right.len() > 2 {
            return Err(LeftWhy::ManyFaces);
        }
        let ([l], [r]) = (&left[..], &right[..]) else { return Err(LeftWhy::NoFaces) };
        let along = sub(&self.m.pos[b as usize], &self.m.pos[a as usize]);
        if len(&along) < SNAP_FT {
            return Err(LeftWhy::Short);
        }
        let (Some(n), Some(o)) = (self.normal(*l), self.normal(*r)) else { return Err(LeftWhy::NoFaces) };
        let bend_deg = angle_deg(&n, &o);
        if bend_deg < MIN_BEND_DEG {
            return Err(LeftWhy::Flat);
        }
        if bend_deg > SHUT_DEG {
            return Err(LeftWhy::Shut);
        }
        Ok(Link { ends: [a, b], sides: [*l, *r], bend_deg, outer: dot(&cross(&n, &o), &along) > 0.0 })
    }

    /// The surface round corner v, in one piece where it is one fan (surface_walk.rs `fan_of`). It breaks off at every edge that isn't
    /// between two triangles turned the same way: an open one, or one of three faces. With it, whether one of these isn't open.
    fn pieces_round(&self, v: u32) -> (Vec<Piece>, bool) {
        let fan_tri = |i: &u32| {
            let t = &self.m.tris[*i as usize].v;
            let k = t.iter().position(|x| *x == v)?;
            Some(FanTri { tri: *i, x: t[(k + 1) % 3], y: t[(k + 2) % 3] })
        };
        let all: Vec<FanTri> = self.around.round(v).iter().filter_map(fan_tri).collect();
        // At each edge from v, by its far end, the triangles that have it on their left, and those that have it on their right.
        let mut at: HashMap<u32, [Vec<usize>; 2]> = HashMap::new();
        for (i, f) in all.iter().enumerate() {
            at.entry(f.x).or_default()[0].push(i);
            at.entry(f.y).or_default()[1].push(i);
        }
        let shared = at.values().any(|[a, b]| a.len() + b.len() > 1 && (a.len(), b.len()) != (1, 1));
        // The triangle that goes on to the left of an edge.
        let across = |w: u32| match &at[&w] {
            [a, b] if a.len() == 1 && b.len() == 1 => Some(b[0]),
            _ => None,
        };
        let mut seen = vec![false; all.len()];
        let mut out = vec![];
        // First from every triangle at whose right the surface breaks off; what is left then leads back to itself.
        for i in (0..all.len()).filter(|i| across(all[*i].y).is_none()).chain(0..all.len()) {
            let mut tris = vec![];
            let mut next = Some(i);
            while let Some(k) = next.filter(|k| !seen[*k]) {
                seen[k] = true;
                tris.push(all[k]);
                next = across(all[k].x);
            }
            if !tris.is_empty() {
                out.push(Piece { tris, closed: across(all[i].y).is_some() });
            }
        }
        (out, shared)
    }

    /// The nodes at corner v, where the links `ending` end: one for each piece of the surface there that has any of them.
    fn nodes_at(&self, v: u32, ending: &[usize], links: &[Link]) -> Vec<Node> {
        let p = &self.m.pos[v as usize];
        let to = |w: u32| sub(&self.m.pos[w as usize], p);
        let by_end: HashMap<u32, usize> = ending.iter().map(|i| (links[*i].far(v), *i)).collect();
        let (pieces, shared) = self.pieces_round(v);
        let mut nodes = vec![];
        for Piece { mut tris, closed } in pieces {
            let first = tris.iter().enumerate().filter_map(|(k, f)| Some((*by_end.get(&f.y)?, k))).min();
            let Some((_, first)) = first else { continue };
            if closed {
                tris.rotate_left(first);
            }
            let rim = !closed && !shared;
            let (mut order, mut sectors) = (vec![], vec![]);
            // The edges that are no links, by their far ends, with their bends.
            let mut plain: Vec<(u32, f64)> = vec![];
            // The normal on the right of the edge. A triangle that has none hands on the one before it, so a bend across it is told
            // once, at its far side.
            let mut before: Option<Vec3> = None;
            let mut now = rim.then(|| Sector { from: None, to: None, angle: 0.0, creases: vec![] });
            for k in 0..=tris.len() {
                let next = tris.get(k);
                let w = next.map_or_else(|| tris[k - 1].x, |f| f.y);
                let n = next.and_then(|f| self.normal(f.tri));
                let bend = before.zip(n).map_or(0.0, |(a, b)| angle_deg(&a, &b));
                before = n.or(before);
                if let Some(&l) = by_end.get(&w) {
                    sectors.extend(now.take().map(|s| Sector { to: Some(l), ..s }));
                    // Not where a closed piece comes back to the link it began at.
                    if next.is_some() {
                        order.push(l);
                        now = Some(Sector { from: Some(l), to: None, angle: 0.0, creases: vec![] });
                    }
                } else {
                    plain.push((w, bend));
                    if let Some(s) = now.as_mut().filter(|_| bend >= MIN_BEND_DEG) {
                        s.creases.push(Crease { to: w, at_deg: s.angle, bend_deg: bend });
                    }
                }
                if let (Some(s), Some(f)) = (&mut now, next) {
                    s.angle += angle_deg(&to(f.x), &to(f.y));
                }
            }
            sectors.extend(now.filter(|_| rim));
            let goes_on = |l: &Link| {
                let on = sub(p, &self.m.pos[l.far(v) as usize]);
                plain.iter().any(|(w, bend)| *bend >= GOES_ON_BEND * l.bend_deg && angle_deg(&on, &to(*w)) <= GOES_ON_DEG)
            };
            let kind = match order[..] {
                _ if shared => NodeKind::Stop,
                [i] if goes_on(&links[i]) => NodeKind::Stop,
                _ if rim => NodeKind::Rim,
                [_] if sectors.iter().flat_map(|s| &s.creases).filter(|c| c.bend_deg > GENTLE_DEG).count() < CORNER_CREASES => NodeKind::Stop,
                [_] => NodeKind::End,
                [_, _] => NodeKind::Turn,
                _ => NodeKind::Corner,
            };
            nodes.push(Node { v, links: order, sectors, kind });
        }
        nodes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::bevel::one_cases::{block, corners20, prism, solid};
    use crate::build::hull::bevel::{EdgeSelector, select_edges};
    use crate::build::hull::kernel::{MeshTri, NO_GROUP, to_mesh};
    use crate::build::hull::surface_walk::fan_of;
    use crate::js::jsmath::{cos, sin};
    use crate::mesh::Mesh;
    use std::sync::Arc;

    /// The shape of this name among the twenty corners, and the edges it picks.
    fn case(name: &str) -> (HullMesh, Vec<[u32; 2]>) {
        let (_, faces, sel, _) = corners20().into_iter().find(|c| c.0 == name).unwrap();
        let m = to_mesh(&faces);
        let picked = select_edges(&m, &sel, "test").unwrap();
        (m, picked)
    }

    fn graph(m: &HullMesh, picked: &[[u32; 2]]) -> Graph {
        graph_of(m, &Around::of(m), picked)
    }

    fn id(m: &HullMesh, p: Vec3) -> u32 {
        m.pos.iter().position(|q| distance(q, &p) < 1e-6).unwrap() as u32
    }

    fn node<'a>(m: &HullMesh, g: &'a Graph, p: Vec3) -> &'a Node {
        let v = id(m, p);
        g.nodes.iter().find(|n| n.v == v).unwrap()
    }

    /// The nodes at a place, one for each piece of surface with links.
    fn nodes<'a>(m: &HullMesh, g: &'a Graph, p: Vec3) -> Vec<&'a Node> {
        let v = id(m, p);
        g.nodes.iter().filter(|n| n.v == v).collect()
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-4
    }

    /// Whether a sector has this angle and these creases.
    fn is(m: &HullMesh, s: &Sector, angle: f64, creases: &[(Vec3, f64)]) -> bool {
        near(s.angle, angle) && s.creases.len() == creases.len() && s.creases.iter().zip(creases).all(|(c, w)| c.to == id(m, w.0) && near(c.at_deg, w.1))
    }

    fn kinds(g: &Graph) -> Vec<NodeKind> {
        g.nodes.iter().map(|n| n.kind).collect()
    }

    #[test]
    fn a_box_has_twelve_links_and_eight_corners() {
        let (m, picked) = case("box_all");
        let g = graph(&m, &picked);
        assert_eq!((g.links.len(), g.left.len()), (12, 0));
        assert!(g.links.iter().all(|l| l.outer && near(l.bend_deg, 90.0)));
        assert_eq!(kinds(&g), [NodeKind::Corner; 8]);
        assert!(g.nodes.iter().all(|n| n.links.len() == 3 && n.sectors.len() == 3 && n.sectors.iter().all(|s| is(&m, s, 90.0, &[]))));
    }

    #[test]
    fn the_top_rim_of_a_box_turns_at_its_corners() {
        let (m, picked) = case("box_top_rim");
        let g = graph(&m, &picked);
        assert_eq!(kinds(&g), [NodeKind::Turn; 4]);
        let n = node(&m, &g, [0.0, 0.0, 4.0]);
        // From the front edge to the left, seen from above, over the top; and back down round the upright.
        let front = id(&m, [4.0, 0.0, 4.0]);
        let (over, under): (Vec<&Sector>, Vec<&Sector>) = n.sectors.iter().partition(|s| g.links[s.from.unwrap()].ends.contains(&front));
        assert!(over.len() == 1 && is(&m, over[0], 90.0, &[]));
        assert!(under.len() == 1 && is(&m, under[0], 180.0, &[([0.0; 3], 90.0)]));
    }

    #[test]
    fn one_edge_ends_at_both_corners() {
        let (m, picked) = case("box_one");
        let [[a, b]] = picked[..] else { panic!("{} edges", picked.len()) };
        for (one, way) in [([a, b], 1.0), ([b, a], -1.0)] {
            let g = graph(&m, &[one]);
            assert_eq!((g.links.len(), kinds(&g)), (1, vec![NodeKind::End; 2]));
            let l = &g.links[0];
            assert_eq!(l.ends, one);
            // Walking on along x the top lies on the left, the front on the right.
            let along = way * (m.pos[b as usize][0] - m.pos[a as usize][0]);
            let (top, front) = if along > 0.0 { (l.sides[0], l.sides[1]) } else { (l.sides[1], l.sides[0]) };
            assert!(m.tris[top as usize].v.iter().all(|v| m.pos[*v as usize][2] == 4.0));
            assert!(m.tris[front as usize].v.iter().all(|v| m.pos[*v as usize][1] == 0.0));
            // To the left from the edge: the top comes first at one end and last at the other.
            let (n, o) = (node(&m, &g, [0.0, 0.0, 4.0]), node(&m, &g, [4.0, 0.0, 4.0]));
            assert!(n.sectors.len() == 1 && is(&m, &n.sectors[0], 270.0, &[([0.0, 4.0, 4.0], 90.0), ([0.0; 3], 180.0)]));
            assert!(o.sectors.len() == 1 && is(&m, &o.sectors[0], 270.0, &[([4.0, 0.0, 0.0], 90.0), ([4.0, 4.0, 4.0], 180.0)]));
        }
    }

    #[test]
    fn half_an_edge_stops_where_it_goes_on() {
        let (m, picked) = case("half_an_edge");
        let (a, b, c) = ([0.0, 0.0, 4.0], [2.0, 0.0, 4.0], [4.0, 0.0, 4.0]);
        let g = graph(&m, &picked);
        assert_eq!((node(&m, &g, a).kind, node(&m, &g, b).kind), (NodeKind::End, NodeKind::Stop));
        assert!(is(&m, &node(&m, &g, b).sectors[0], 360.0, &[(c, 180.0)]));
        // Both halves: the bevel runs straight on, with half a turn on either side.
        let g = graph(&m, &[[id(&m, a), id(&m, b)], [id(&m, b), id(&m, c)]]);
        let n = node(&m, &g, b);
        assert_eq!(n.kind, NodeKind::Turn);
        assert!(n.sectors.len() == 2 && n.sectors.iter().all(|s| is(&m, s, 180.0, &[])));
    }

    #[test]
    fn an_edge_goes_on_in_one_that_turns_little() {
        for (turn, kind) in [(35.0, NodeKind::Stop), (45.0, NodeKind::End)] {
            let (x, y) = (4.0 + 3.0 * cos(turn * DEG), 3.0 * sin(turn * DEG));
            let m = to_mesh(&prism(&[[0.0, 0.0], [4.0, 0.0], [x, y], [0.0, 6.0]], 0.0, 4.0));
            let g = graph(&m, &[[id(&m, [0.0, 0.0, 4.0]), id(&m, [4.0, 0.0, 4.0])]]);
            assert_eq!(node(&m, &g, [4.0, 0.0, 4.0]).kind, kind, "{turn}");
            assert_eq!(node(&m, &g, [0.0, 0.0, 4.0]).kind, NodeKind::End, "{turn}");
        }
    }

    /// A block whose upper front edge is in two: from its middle on the top rises to the back, by `rise` ft over 4.
    fn half_risen(rise: f64) -> Arc<Mesh> {
        let high = 4.0 + rise;
        solid(&[
            vec![[0.0; 3], [0.0, 4.0, 0.0], [4.0, 4.0, 0.0], [4.0, 0.0, 0.0]],
            vec![[0.0; 3], [4.0, 0.0, 0.0], [4.0, 0.0, 4.0], [2.0, 0.0, 4.0], [0.0, 0.0, 4.0]],
            vec![[0.0, 4.0, 0.0], [0.0; 3], [0.0, 0.0, 4.0], [0.0, 4.0, 4.0]],
            vec![[0.0, 0.0, 4.0], [2.0, 0.0, 4.0], [2.0, 4.0, 4.0], [0.0, 4.0, 4.0]],
            vec![[2.0, 0.0, 4.0], [4.0, 0.0, 4.0], [4.0, 4.0, high], [2.0, 4.0, high]],
            vec![[2.0, 0.0, 4.0], [2.0, 4.0, high], [2.0, 4.0, 4.0]],
            vec![[4.0, 0.0, 0.0], [4.0, 4.0, 0.0], [4.0, 4.0, high], [4.0, 0.0, 4.0]],
            vec![[4.0, 4.0, 0.0], [0.0, 4.0, 0.0], [0.0, 4.0, 4.0], [2.0, 4.0, 4.0], [2.0, 4.0, high], [4.0, 4.0, high]],
        ])
    }

    #[test]
    fn an_edge_goes_on_in_one_that_bends_half_as_far() {
        // The first half bends 90 degrees, the other 53 and 27.
        for (rise, kind) in [(3.0, NodeKind::Stop), (8.0, NodeKind::End)] {
            let m = to_mesh(&half_risen(rise));
            let g = graph(&m, &[[id(&m, [0.0, 0.0, 4.0]), id(&m, [2.0, 0.0, 4.0])]]);
            assert!(near(g.links[0].bend_deg, 90.0), "{rise}");
            assert_eq!(node(&m, &g, [2.0, 0.0, 4.0]).kind, kind, "{rise}");
        }
    }

    #[test]
    fn an_upright_of_an_open_box_ends_on_its_rim() {
        let (m, _) = case("open_box");
        let g = graph(&m, &[[id(&m, [0.0; 3]), id(&m, [0.0, 0.0, 4.0])]]);
        let (foot, rim) = (node(&m, &g, [0.0; 3]), node(&m, &g, [0.0, 0.0, 4.0]));
        assert_eq!((g.links.len(), foot.kind, rim.kind), (1, NodeKind::End, NodeKind::Rim));
        assert_eq!((foot.sectors.len(), rim.links.len(), rim.sectors.len()), (1, 1, 2));
        assert!(rim.sectors.iter().all(|s| is(&m, s, 90.0, &[])));
    }

    #[test]
    fn a_rim_has_sectors_out_to_its_open_edges() {
        // Three sides of a pyramid, without a floor: two ridges run up to the top, one of them picked, between two open edges.
        let (top, base) = ([0.0, 0.0, 4.0], [[-2.0, -2.0, 0.0], [2.0, -2.0, 0.0], [2.0, 2.0, 0.0], [-2.0, 2.0, 0.0]]);
        let m = to_mesh(&solid(&[0, 1, 2].map(|i| vec![base[i], base[i + 1], top])));
        let g = graph(&m, &[[id(&m, base[1]), id(&m, top)]]);
        let n = node(&m, &g, top);
        assert_eq!((n.kind, n.links.len(), n.sectors.len()), (NodeKind::Rim, 1, 2));
        let (before, after) = (&n.sectors[0], &n.sectors[1]);
        assert_eq!([before.from, before.to, after.from, after.to], [None, Some(0), Some(0), None]);
        // The angle at the top of a side: its cosine is 2/3.
        let side = atan2(5.0_f64.sqrt(), 2.0) / DEG;
        assert!(is(&m, before, side, &[]) && is(&m, after, 2.0 * side, &[(base[2], side)]));
        // Both ridges, the one on the left first: the way round still begins at the open edge on the right.
        let g = graph(&m, &[[id(&m, base[2]), id(&m, top)], [id(&m, base[1]), id(&m, top)]]);
        let n = node(&m, &g, top);
        assert_eq!((n.kind, &n.links[..]), (NodeKind::Rim, &[1, 0][..]));
        assert_eq!(n.sectors.iter().map(|s| [s.from, s.to]).collect::<Vec<_>>(), [[None, Some(1)], [Some(1), Some(0)], [Some(0), None]]);
        assert!(n.sectors.iter().all(|s| is(&m, s, side, &[])));
    }

    /// A block with a low tent on its top: the ridge comes in from the left side, `high` ft up, and runs out in the top 4 ft on. The
    /// tent's foot is 2 ft wide in front of the ridge and `back` ft behind it.
    fn tented(high: f64, back: f64) -> Arc<Mesh> {
        let (a, b, c, tip) = ([0.0, 0.0, high], [0.0, -2.0, 0.0], [0.0, back, 0.0], [4.0, 0.0, 0.0]);
        let whole = block([0.0, -4.0, -4.0], [8.0, 4.0, 0.0]);
        let mut faces: Vec<Vec<Vec3>> = [0, 2, 3, 4].map(|i| whole[i].clone()).to_vec();
        faces.push(vec![[0.0, 4.0, -4.0], [0.0, -4.0, -4.0], [0.0, -4.0, 0.0], b, a, c, [0.0, 4.0, 0.0]]);
        faces.push(vec![[0.0, -4.0, 0.0], [8.0, -4.0, 0.0], [8.0, 4.0, 0.0], [0.0, 4.0, 0.0], c, tip, b]);
        faces.push(vec![a, b, tip]);
        faces.push(vec![a, tip, c]);
        solid(&faces)
    }

    #[test]
    fn an_edge_that_fades_out_stops() {
        let angle = |a: Vec3, b: Vec3| atan2(len(&cross(&a, &b)), dot(&a, &b)) / DEG;
        // The tent bends into the top by less than a degree on both sides, on one; by less than 12 on both, on one; and by 29.
        let cases = [(1.5 * DEG, 2.0, NodeKind::Stop), (1.3 * DEG, 1.0, NodeKind::Stop), (0.2, 2.0, NodeKind::Stop), (0.25, 1.0, NodeKind::Stop), (1.0, 2.0, NodeKind::End)];
        let wrong: Vec<(f64, NodeKind)> = cases.into_iter().filter_map(|(high, back, kind)| {
            let m = to_mesh(&tented(high, back));
            let g = graph(&m, &[[id(&m, [4.0, 0.0, 0.0]), m.pos.iter().position(|p| p[0] == 0.0 && p[1] == 0.0).unwrap() as u32]]);
            assert_eq!((g.links.len(), g.nodes.len()), (1, 2), "{high}");
            let n = node(&m, &g, [4.0, 0.0, 0.0]);
            // From the ridge down the front of the tent, round over the top, and up its back.
            let foot = |y: f64| angle([-4.0, 0.0, high], [-4.0, y, 0.0]);
            let top = 360.0 - angle([-4.0, 0.0, 0.0], [-4.0, -2.0, 0.0]) - angle([-4.0, 0.0, 0.0], [-4.0, back, 0.0]);
            let bend = |y: f64| atan2(high * (1.0 / 16.0 + 1.0 / (y * y)).sqrt(), 1.0) / DEG;
            let all = [([0.0, -2.0, 0.0], foot(-2.0), bend(2.0)), ([0.0, back, 0.0], foot(-2.0) + top, bend(back))];
            let (at, bends): (Vec<(Vec3, f64)>, Vec<f64>) = all.into_iter().filter(|c| c.2 >= MIN_BEND_DEG).map(|c| ((c.0, c.1), c.2)).unzip();
            assert!(is(&m, &n.sectors[0], foot(-2.0) + top + foot(back), &at), "{high}: {:?}", n.sectors);
            assert!(n.sectors[0].creases.iter().zip(&bends).all(|(c, b)| near(c.bend_deg, *b)), "{high}: {:?} for {bends:?}", n.sectors);
            assert_eq!(g.nodes.iter().find(|x| x.v != n.v).unwrap().kind, NodeKind::End, "{high}");
            (n.kind != kind).then_some((high, n.kind))
        }).collect();
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    #[test]
    fn an_edge_of_three_faces_is_left_and_the_others_stop_there() {
        let (m, mut picked) = case("wing_on_hull");
        let (a, b) = ([4.0, 0.0, 4.0], [4.0, 4.0, 4.0]);
        let shared = [id(&m, a), id(&m, b)];
        picked.push(shared);
        let g = graph(&m, &picked);
        assert_eq!((g.links.len(), &g.left[..]), (11, &[(shared, LeftWhy::ManyFaces)][..]));
        for n in &g.nodes {
            let (links, sectors, kind) = if shared.contains(&n.v) { (2, 1, NodeKind::Stop) } else { (3, 3, NodeKind::Corner) };
            assert_eq!((n.links.len(), n.sectors.len(), n.kind), (links, sectors, kind), "{:?}", m.pos[n.v as usize]);
            assert!(n.sectors.iter().all(|s| is(&m, s, 90.0, &[])));
        }
    }

    #[test]
    fn two_blocks_that_touch_in_a_corner_keep_their_corners() {
        let mut faces = block([0.0; 3], [4.0; 3]);
        faces.extend(block([4.0; 3], [8.0; 3]));
        let m = to_mesh(&solid(&faces));
        let g = graph(&m, &select_edges(&m, &EdgeSelector::SharperThanDeg { sharper_than_deg: 30.0, within: None }, "test").unwrap());
        assert_eq!((g.links.len(), kinds(&g)), (24, vec![NodeKind::Corner; 16]));
        assert!(g.nodes.iter().all(|n| n.links.len() == 3 && n.sectors.len() == 3 && n.sectors.iter().all(|s| is(&m, s, 90.0, &[]))));
        assert_eq!(nodes(&m, &g, [4.0; 3]).len(), 2);
    }

    #[test]
    fn an_edge_ends_in_a_corner_that_another_box_touches() {
        // A small box on the larger one, flush in its corner.
        let mut faces = block([0.0; 3], [4.0; 3]);
        faces.extend(block([0.0, 0.0, 4.0], [1.0, 1.0, 5.0]));
        let m = to_mesh(&solid(&faces));
        let g = graph(&m, &[[id(&m, [0.0, 0.0, 4.0]), id(&m, [4.0, 0.0, 4.0])]]);
        assert_eq!(kinds(&g), [NodeKind::End; 2]);
        assert!(is(&m, &node(&m, &g, [0.0, 0.0, 4.0]).sectors[0], 270.0, &[([0.0, 4.0, 4.0], 90.0), ([0.0; 3], 180.0)]));
    }

    #[test]
    fn two_open_roofs_that_touch_end_on_their_rims() {
        // The ridge of one ends where that of the other begins, and nothing else is shared.
        let p = [4.0, 0.0, 4.0];
        let roof = |a: Vec3, b: Vec3, x: [f64; 2]| [vec![[x[0], -2.0, 2.0], [x[1], -2.0, 2.0], b, a], vec![[x[1], 2.0, 2.0], [x[0], 2.0, 2.0], a, b]];
        let faces: Vec<Vec<Vec3>> = [roof([0.0, 0.0, 4.0], p, [0.0, 4.0]), roof(p, [8.0, 0.0, 4.0], [5.0, 8.0])].concat();
        let m = to_mesh(&solid(&faces));
        let ridges = [[id(&m, [0.0, 0.0, 4.0]), id(&m, p)], [id(&m, p), id(&m, [8.0, 0.0, 4.0])]];
        for picked in [&ridges[..1], &ridges[1..], &ridges[..]] {
            let g = graph(&m, picked);
            assert_eq!(kinds(&g), vec![NodeKind::Rim; 2 * picked.len()]);
            assert_eq!(nodes(&m, &g, p).len(), picked.len());
            assert!(g.nodes.iter().all(|n| n.links.len() == 1 && n.sectors.len() == 2));
        }
    }

    #[test]
    fn at_an_edge_of_three_faces_every_piece_stops() {
        // A sheet on an upper edge of a block, and a second block that touches one end of that edge.
        let mut faces = block([0.0; 3], [4.0; 3]);
        faces.push(vec![[4.0, 0.0, 4.0], [4.0, 4.0, 4.0], [7.0, 3.0, 5.0], [7.0, 1.0, 5.0]]);
        faces.extend(block([4.0, -4.0, 4.0], [8.0, 0.0, 8.0]));
        let m = to_mesh(&solid(&faces));
        let g = graph(&m, &select_edges(&m, &EdgeSelector::SharperThanDeg { sharper_than_deg: 30.0, within: None }, "test").unwrap());
        let mut there: Vec<(NodeKind, usize)> = nodes(&m, &g, [4.0, 0.0, 4.0]).iter().map(|n| (n.kind, n.links.len())).collect();
        there.sort_by_key(|x| x.1);
        assert_eq!(there, [(NodeKind::Stop, 2), (NodeKind::Stop, 3)]);
        assert_eq!(g.nodes.iter().filter(|n| n.kind == NodeKind::Stop).count(), 3);
    }

    #[test]
    fn an_edge_between_faces_that_lie_on_each_other_is_left() {
        // A wedge whose faces are 4 degrees apart, and one of 6.
        for (between, left) in [(4.0, vec![LeftWhy::Shut]), (6.0, vec![])] {
            let (x, y) = (10.0 * cos(between / 2.0 * DEG), 10.0 * sin(between / 2.0 * DEG));
            let m = to_mesh(&prism(&[[0.0, 0.0], [x, -y], [x, y]], 0.0, 4.0));
            let g = graph(&m, &[[id(&m, [0.0; 3]), id(&m, [0.0, 0.0, 4.0])]]);
            assert_eq!(g.left.iter().map(|l| l.1).collect::<Vec<_>>(), left, "{between}");
        }
        // A plate of no thickness, both its sides drawn.
        let side = [[0.0; 3], [4.0, 0.0, 0.0], [4.0, 4.0, 0.0], [0.0, 4.0, 0.0]];
        let m = to_mesh(&solid(&[side.to_vec(), side.iter().rev().copied().collect()]));
        let e = [id(&m, side[0]), id(&m, side[1])];
        assert_eq!(graph(&m, &[e]).left, [(e, LeftWhy::Shut)]);
    }

    #[test]
    fn the_foot_of_a_wall_bends_inwards() {
        let (m, picked) = case("wall_on_deck");
        let g = graph(&m, &picked);
        assert_eq!((g.links.len(), g.links.iter().filter(|l| !l.outer).count()), (24, 4));
        let n = node(&m, &g, [4.0, 2.0, 1.0]);
        assert_eq!((n.kind, n.sectors.len()), (NodeKind::Corner, 3));
        for s in &n.sectors {
            // Between its two inner edges lies the deck, round the outside of the wall's corner.
            let deck = [s.from, s.to].iter().all(|l| !g.links[l.unwrap()].outer);
            assert!(is(&m, s, if deck { 270.0 } else { 90.0 }, &[]));
        }
    }

    #[test]
    fn an_edge_picked_twice_is_one_link() {
        let (m, _) = case("box_all");
        let [a, b] = [[0.0; 3], [4.0, 0.0, 0.0]].map(|p| id(&m, p));
        let g = graph(&m, &[[a, b], [b, a], [a, b]]);
        assert_eq!((g.links.len(), g.links[0].ends, g.nodes.len(), g.left.len()), (1, [a, b], 2, 0));
    }

    #[test]
    fn what_is_no_edge_to_bevel_is_left_with_its_reason() {
        let (m, _) = case("open_box");
        let ids = |l: [[Vec3; 2]; 3]| l.map(|e| e.map(|p| id(&m, p)));
        // The two diagonals of the floor, one of them no edge of the mesh, and a piece of the rim.
        let g = graph(&m, &ids([[[0.0; 3], [4.0, 4.0, 0.0]], [[4.0, 0.0, 0.0], [0.0, 4.0, 0.0]], [[0.0, 0.0, 4.0], [4.0, 0.0, 4.0]]]));
        let whys: Vec<LeftWhy> = g.left.iter().map(|l| l.1).collect();
        assert_eq!((g.links.len(), g.nodes.len(), whys.len(), whys[2]), (0, 0, 3, LeftWhy::NoFaces));
        assert!(whys[..2].contains(&LeftWhy::Flat) && whys[..2].contains(&LeftWhy::NoFaces), "{whys:?}");
        // A plate 0.005 ft thick.
        let m = to_mesh(&solid(&block([0.0; 3], [4.0, 4.0, 0.005])));
        let low = id(&m, [0.0; 3]);
        let high = m.pos.iter().position(|p| p[0] == 0.0 && p[1] == 0.0 && p[2] > 0.0).unwrap() as u32;
        assert_eq!(graph(&m, &[[low, high]]).left, [([low, high], LeftWhy::Short)]);
    }

    #[test]
    fn a_needle_without_area_bends_nothing() {
        // The top's triangle at the front edge in two, and between them and the front a needle, flat or a hair turned over.
        let wrong: Vec<f64> = [0.0, -1e-6].into_iter().filter(|h| {
            let (mut m, _) = case("box_all");
            let (a, b) = (id(&m, [0.0, 0.0, 4.0]), id(&m, [4.0, 0.0, 4.0]));
            let i = m.tris.iter().position(|t| [a, b].iter().all(|v| t.v.contains(v)) && t.v.iter().all(|v| m.pos[*v as usize][2] == 4.0)).unwrap();
            let p = m.pos.len() as u32;
            m.pos.push([2.0, 0.0, 4.0 + h]);
            let top = m.tris[i].clone();
            let with = |from: u32| top.v.map(|v| if v == from { p } else { v });
            m.tris[i].v = with(b);
            m.tris.push(MeshTri { v: with(a), ..top.clone() });
            // It lies on the front edge as the top did, whose triangle runs from b to a.
            m.tris.push(MeshTri { v: [b, a, p], group: NO_GROUP, ..top.clone() });
            let back = id(&m, [0.0, 4.0, 4.0]);
            let g = graph(&m, &[[a, back], [a, b]]);
            let n = g.nodes.iter().find(|n| n.v == a).unwrap();
            // Down the side, up the front, and past the needle over the top.
            let round = n.sectors.len() == 1 && near(n.sectors[0].angle, 270.0) && n.sectors[0].creases.iter().map(|c| c.to).eq([id(&m, [0.0; 3]), p]);
            !(round && g.left == [([a, b], LeftWhy::NoFaces)])
        }).collect();
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    #[test]
    fn every_corner_is_gone_round_once() {
        for (name, faces, sel, _) in corners20() {
            let m = to_mesh(&faces);
            let around = Around::of(&m);
            let g = graph_of(&m, &around, &select_edges(&m, &sel, "test").unwrap());
            assert!(!g.links.is_empty() && g.left.is_empty(), "{name}");
            let mut ends = vec![0; g.links.len()];
            for n in &g.nodes {
                for l in &n.links {
                    assert!(g.links[*l].ends.contains(&n.v), "{name}");
                    ends[*l] += 1;
                }
                let Some(fan) = fan_of(&m, &around, n.v, around.round(n.v)[0]) else {
                    assert!(matches!(n.kind, NodeKind::Rim | NodeKind::Stop), "{name}: {:?}", n.kind);
                    // From the rim through every link to the rim.
                    let stops: Vec<Option<usize>> = std::iter::once(None).chain(n.links.iter().copied().map(Some)).chain([None]).collect();
                    assert!(n.kind == NodeKind::Stop || n.sectors.iter().map(|s| [s.from, s.to]).eq(stops.windows(2).map(|w| [w[0], w[1]])), "{name}");
                    continue;
                };
                assert_eq!(n.links.first(), n.links.iter().min(), "{name}");
                let next: Vec<[Option<usize>; 2]> = (0..n.links.len()).map(|i| [n.links[i], n.links[(i + 1) % n.links.len()]].map(Some)).collect();
                assert_eq!(n.sectors.iter().map(|s| [s.from, s.to]).collect::<Vec<_>>(), next, "{name}");
                let to = |v: u32| sub(&m.pos[v as usize], &m.pos[n.v as usize]);
                let whole: f64 = fan.iter().map(|f| atan2(len(&cross(&to(f.x), &to(f.y))), dot(&to(f.x), &to(f.y))) / DEG).sum();
                assert!((n.sectors.iter().map(|s| s.angle).sum::<f64>() - whole).abs() < 1e-6, "{name}: {whole}");
            }
            assert!(ends.iter().all(|e| *e == 2), "{name}: {ends:?}");
            for (l, at) in g.at.iter().enumerate() {
                assert_eq!(at.map(|n| g.nodes[n].v), g.links[l].ends, "{name}");
                assert!(at.iter().all(|n| g.nodes[*n].links.contains(&l)), "{name}");
            }
            assert_eq!(g.at.len(), g.links.len(), "{name}");
        }
    }
}
