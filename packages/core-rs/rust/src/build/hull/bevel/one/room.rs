// SPDX-License-Identifier: MIT
//! How much room a bevel has at every place of its edges, and so how wide its strip may be there. Nothing here is ported from the
//! game. Units are feet, angles are in degrees.
//!
//! From places along an edge, on both sides of it, a walk goes over the surface square to the edge (surface_walk.rs `walk_asking`),
//! until something stops it: an edge that bends more than SMOOTH_CREASE_DEG, an open one, or a picked one, however little that bends.
//! A line stays CLEAR_FT away from it. Two picked edges that face each other have the room between them together: where they run alike
//! each has half, or what the other leaves when it wants less; where they lean towards each other their lines keep to both sides of
//! the line in the middle. So a walk says that a sum of widths may be no more than so much (`Shared`).
//!
//! **Near a corner** the walk soon comes to the next edge there, however roomy the corner is, and that is no tight spot. There the
//! line doesn't run on to the corner: it ends where it crosses its neighbor's. Two lines as far from their edges as each other cross on
//! the line that halves the angle between these; with an angle A between the edges that is width / tan(A / 2) from the corner, along
//! both. A plain edge or a rim at an angle A is crossed width / tan(A) from it, and there the line ends, whatever comes behind it. So what a corner asks for is that the two crossings at
//! the ends of an edge lie in order along it; a triangle with three picked sides thus holds the circle in it. And a plain edge that
//! lines come to, from one of its ends or both, has to be long enough for them (`Plain`): it may lie before the line in the middle,
//! as a cut-off corner's does. A walk that ends at a side of its own corner says nothing beyond that (`Rooms::look`). Where the angle
//! is more than 180 degrees the lines cross out in the face, and one more walk goes there from the corner.
//!
//! All edges have one width at a corner, else their lines wouldn't meet over a plain edge between two of them, and nothing round would
//! fit between their strips. They keep it up to the corner from where the lines cross. Where one can't have the least width there, no
//! strip comes to that corner.
//!
//! An edge in pieces, as a cut or a union leaves it, is one here (`Edge`): a corner's crossings may lie past its first piece.
//!
//! Beside flat faces the room changes evenly but at the feet of the corners where walls begin and end, so walks go from just before
//! and just after each of these (`Rooms::wall_feet`). A tooth or a slot isn't missed, however narrow.
//!
//! All widths then rise together from nothing, and each stays where something stops it (`Raise`). So the narrowest place is
//! settled first, and what comes out doesn't hang on the order of the links. Where a strip stops, or has too little room, it is known
//! before they rise how it runs out to that place, and what is beside it changes with it.
//!
//! At last an edge that would swell between two narrow corners is made even (`Run::even`): it runs straight from the width at the one to
//! that at the other, though there is room for more. A tight spot on the way narrows it only there, and a long edge keeps its full width.

use crate::build::hull::bevel::common::{BevelOptionsResult, DEG};
use crate::build::hull::bevel::one::graph::{GENTLE_DEG, Graph, Node, NodeKind};
use crate::build::hull::bevel::one::lines::{FAR_DEG, Parting, parting};
use crate::build::hull::kernel::{HullMesh, SNAP_FT};
use crate::build::hull::slice::SurfacePoint;
use crate::build::hull::surface_walk::{Around, Meets, WalkResult, WalkResultStopped, creased, key_of, on_segment, walk_asking};
use crate::geometry::normals::SMOOTH_CREASE_DEG;
use crate::geometry::rasterise::FUZZ;
use crate::js::jsmath::{atan2, cos, sin, tan};
use crate::model::index::QuickMap;
use crate::vec3::{Vec3, add, cross, distance, dot, length as len, scale, sub, unit_recip as unit};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BinaryHeap};

/// How far a walk goes, in widths asked for, and CLEAR_FT more: an edge that faces another shares the room with it. Over twice, since
/// one that leans counts for more (`lean_of`), up to a lean of 28 degrees: at more than that the room grows faster than CHANGE from
/// the last place where it was seen to be less.
const WALK_WIDTHS: f64 = 2.15;
/// How far a line stays away from what stops it, about 4 mm. At SNAP_FT itself rounding would decide whether it falls onto that edge.
const CLEAR_FT: f64 = 0.0125;
/// How much a width changes along an edge, in feet a foot.
const CHANGE: f64 = 0.25;
/// The same where a strip runs out to a point, over two of its widths.
pub(crate) const RUN_OUT: f64 = 0.5;
/// The least width, as a share of the one asked for.
pub(crate) const LEAST_SHARE: f64 = 0.05;
/// A strip swells where it gets wider than at both its corners and this share of its greatest width is more than it has there.
const SWELLS_SHARE: f64 = 0.95;
/// It may, where it is that wide over at least this share of its length.
const LEVEL_SHARE: f64 = 2.0 / 3.0;
/// Between two places of an edge another is looked at where the room at one is less than this share of that at the other.
const UNLIKE: f64 = 0.75;
/// A walk that comes at least this share of the way to where a side of its corner would lie, were it straight and long, has met the
/// corner's own side: a side may be in pieces, and bend inwards a little.
const CORNER_SHARE: f64 = 0.9;
/// The most a slanting edge counts for in the room it shares, and the furthest past a corner that lines cross, in widths.
const MOST_LEAN: f64 = 4.0;
/// How far from a corner of the mesh a walk sets off at least: at the corner it would have no side to set off on.
const BESIDE_FT: f64 = 10.0 * FUZZ;
/// How far before and after the foot of a corner beside an edge walks go.
const FOOT_FT: f64 = 0.004;
/// A place is left out of the answer where the strip gets no more than this share of the width asked for narrower without it.
const SLACK_SHARE: f64 = 0.01;
/// The most a section's step turns when no segment count is given.
const SEGMENT_TURN_DEG: f64 = 20.0;
/// Shares and slacks smaller than this are rounding.
const TINY: f64 = 1e-9;

/// How wide a strip is at one place of a link, in feet from ends[0], and in how many segments; 0 segments: none there.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Width {
    pub at: f64,
    pub ft: f64,
    pub segments: u32,
}

/// Known room: near `p` a strip may be no wider than `ft`.
pub(crate) struct Tight {
    pub p: Vec3,
    pub ft: f64,
}

/// Known room along a stretch of a link, from and to so many feet from its ends[0]: how wide a strip may be at both, and even between
/// them (depth.rs).
pub(crate) struct Lid {
    pub link: usize,
    pub at: [f64; 2],
    pub ft: [f64; 2],
}

/// In how many segments a strip goes that takes `ft` off each of two faces which bend by `bend_deg`: as many of those asked for as
/// keep each at least SNAP_FT across; 0 where not even a flat strip is.
pub(crate) fn segments_at(ft: f64, bend_deg: f64, asked: u32, round: bool) -> u32 {
    count_at(&steps(bend_deg, asked, round), ft)
}

/// The least widths at which a strip over such a bend can go in one segment, in two, and so on up to those asked for.
fn steps(bend_deg: f64, asked: u32, round: bool) -> Vec<f64> {
    let half = bend_deg / 2.0 * DEG;
    // The section is an arc of the radius ft / tan(half), so a segment is 2 ft / tan(half) sin(half / n) across.
    let flat = SNAP_FT * tan(half) / 2.0;
    (1..=if round { asked.max(1) } else { 1 }).map(|n| flat / sin(half / f64::from(n))).collect()
}

/// How many segments a strip this wide can have, by its `steps`.
fn count_at(steps: &[f64], ft: f64) -> u32 {
    steps.partition_point(|least| *least <= ft) as u32
}

/// The widths of every link's strip: for each link its places in order, from 0 to its length, straight between two. `tight` is what
/// is known of places where a strip could not be built as wide as this gives it.
///
/// Both sides of an edge have one width, and so have all links at a node. It is what was asked for or what there is room for, and
/// changes by no more than CHANGE. It goes to nothing, by RUN_OUT, at a `Stop` and at a place with less room than the least width;
/// after such a place it begins again. Where no width is, there are no segments, and only there.
#[cfg(test)]
pub(crate) fn widths(m: &HullMesh, around: &Around, g: &Graph, o: &BevelOptionsResult, tight: &[Tight]) -> Vec<Vec<Width>> {
    widths_under(m, around, g, o, tight, &[])
}

/// `widths`, where stretches of links have less room than the walks tell.
pub(crate) fn widths_under(m: &HullMesh, around: &Around, g: &Graph, o: &BevelOptionsResult, tight: &[Tight], lids: &[Lid]) -> Vec<Vec<Width>> {
    let rooms = Rooms::of(m, around, g, o.width);
    // A flat strip is never wider across than the two widths it takes: this one is nowhere wide enough.
    if 2.0 * o.width < SNAP_FT {
        return rooms.long.iter().map(|long| [0.0, *long].map(|at| Width { at, ft: 0.0, segments: 0 }).to_vec()).collect();
    }
    let feet = rooms.feet(tight, lids);
    let places: Vec<Vec<Place>> = (0..rooms.edges.len()).map(|e| rooms.places(e, &feet)).collect();
    let runs = rooms.runs(&places, &feet);
    let known = Known { feet, crossed: rooms.crossed(), out: rooms.out_of_corners(), places };
    let sharpest = g.links.iter().fold(0.0, |s, l| l.bend_deg.max(s));
    let asked = o.segments.unwrap_or_else(|| (sharpest / SEGMENT_TURN_DEG - TINY).ceil().max(1.0)) as u32;
    // Most edges of a part bend alike.
    let mut by_bend: QuickMap<u64, Vec<f64>> = QuickMap::default();
    for e in &rooms.edges {
        by_bend.entry(e.bend_deg.to_bits()).or_insert_with(|| steps(e.bend_deg, asked, o.round));
    }
    let of_edge: Vec<&[f64]> = rooms.edges.iter().map(|e| &by_bend[&e.bend_deg.to_bits()][..]).collect();
    let least: Vec<f64> = of_edge.iter().map(|s| s[0].max(LEAST_SHARE * o.width)).collect();
    // Where there is no strip: at first where one stops. Each time the widths have risen, places with too little room may join these.
    let mut none = vec![false; runs.iter().flat_map(|r| &r.var).fold(g.nodes.len(), |n, v| n.max(v + 1))];
    for r in &runs {
        [0, 1].into_iter().filter(|end| r.stops[*end]).for_each(|end| none[r.var[end * (r.var.len() - 1)]] = true);
    }
    let (w, fades) = loop {
        let fades: Vec<Vec<f64>> = runs.iter().map(|r| r.fades(&none)).collect();
        let w = Raise::of(&rooms, &runs, &known, &none, &fades).settled();
        if !rooms.too_narrow(&runs, &least, &w, &fades, &mut none) {
            break (w, fades);
        }
    };
    let mut out = vec![vec![]; g.links.len()];
    for (((e, r), steps), fades) in rooms.edges.iter().zip(&runs).zip(of_edge).zip(&fades) {
        let segments = |ft: f64| count_at(steps, ft);
        let line = straightened(&r.line(&w, fades, o.width, segments), o.width);
        for p in &e.pieces {
            out[p.link] = p.part_of(&line, rooms.long[p.link], segments);
        }
    }
    out
}

/// What a walk came to: how far it went, how much of a width facing it counts (`lean_of`; nothing for a plain edge), and, where it is a
/// side of the corner at one of its own edge's ends, that end.
struct Wall {
    gone: f64,
    lean: f64,
    faced: Faced,
    corner: Option<usize>,
}

enum Faced {
    /// A plain edge that bends, or an open one.
    Plain,
    /// A picked edge, so far along it.
    Edge { edge: usize, at: f64 },
    /// A corner of the mesh where picked edges end.
    Corner(u32),
}

impl Wall {
    /// The width of both where nothing else narrows one of them.
    fn even(&self) -> f64 {
        ((self.gone - CLEAR_FT) / (1.0 + self.lean)).max(0.0)
    }
}

/// How much an edge's width counts on a walk that comes to it with this cosine to the square: the strip's line lies that much further
/// down the walk than it is wide.
fn lean_of(square: f64) -> f64 {
    (1.0 / square).min(MOST_LEAN)
}

/// The corner at one end of an edge, on one side of it.
#[derive(Clone, Copy)]
struct Nook {
    /// The first edge there that stops a walk: from a place x ft off the corner the walk comes to it after x * rise ft. Infinite where
    /// it stands square to this edge, or leans away.
    rise: f64,
    /// How far from the corner the strip's line crosses its neighbor's, or that first edge where there is no other link, for a width of
    /// 1; less than 0 where they cross past the corner.
    crossing: f64,
}

/// One over the tangent, of an angle between 0 and 180 degrees.
fn cot(deg: f64) -> f64 {
    1.0 / tan(deg.clamp(0.05, 179.95) * DEG)
}

/// The first edge that stops a walk, going round a corner of the mesh over the surface: its far end, by how many degrees on, the
/// triangle before it, and the one behind it, if it is a plain edge between two.
struct Met {
    far: u32,
    deg: f64,
    tri: u32,
    picked: bool,
    behind: Option<u32>,
}

/// A plain edge that a line comes to, from the line's corner on, with those that go nearly straight on from it: the edges of the mesh it
/// begins and ends with, and how high it is over the line's own link, by the way along it.
struct Plain {
    ends: [u64; 2],
    up: Vec<[f64; 2]>,
}

impl Plain {
    /// How far along it a line comes to it that is so far from its link; endless where it never does.
    fn way_up(&self, ft: f64) -> f64 {
        let there = self.up.windows(2).find(|p| p[1][1] >= ft);
        there.map_or(f64::INFINITY, |p| p[0][0] + (p[1][0] - p[0][0]) * (ft - p[0][1]) / (p[1][1] - p[0][1]))
    }
}

/// The face on one side of a link: the way into it square to the link, as long as the triangle there is high, and a stretch of the link
/// from which walks come to nothing, by that triangle and those beside it (none where it ends before it begins).
struct Beside {
    way: Vec3,
    clear: [f64; 2],
}

/// An edge of the part: a link, or several that go straight on in each other, bending by no more than GENTLE_DEG at a time. It begins
/// at one end of its first piece; its places are told in feet from there.
struct Edge {
    pieces: Vec<Piece>,
    long: f64,
    /// The sharpest bend of its pieces.
    bend_deg: f64,
    /// The nodes it ends at, one and the same for an edge that leads back to itself.
    ends: [usize; 2],
    /// By end, and by side looking along the edge: 0 the left, 1 the right.
    nooks: [[Nook; 2]; 2],
    /// The pieces on whose inner side a line of the whole width would have nothing left between its turns: their numbers, each with how
    /// much of the piece the turns at both its ends take there, for a width of 1.
    bows: Vec<(usize, f64)>,
}

impl Edge {
    /// Where the stretches of such pieces begin and end.
    fn bow_ends(&self) -> impl Iterator<Item = f64> + '_ {
        let has = |k: usize| self.bows.iter().any(|b| b.0 == k);
        let end = |k: usize| self.pieces.get(k + 1).map_or(self.long, |p| p.from);
        self.bows.iter().flat_map(move |(k, _)| [(*k == 0 || !has(k - 1)).then(|| self.pieces[*k].from), (!has(k + 1)).then(|| end(*k))]).flatten()
    }
}

/// A link in an edge: where it begins there, and whether it runs the other way.
struct Piece {
    link: usize,
    turned: bool,
    from: f64,
}

/// A place of an edge, with what the walks to the left and the right of it came to.
struct Place {
    at: f64,
    walls: [Option<Wall>; 2],
}

/// Where a known tight place, or a stretch, lies on an edge: from where to where its foot is, the width at both, and how much further off
/// it is than from the nearest edge.
struct Foot {
    edge: usize,
    at: [f64; 2],
    ft: [f64; 2],
    off: f64,
}

impl Foot {
    /// How wide a strip may be for it at a place of its edge. A place so near it stands for it (`Rooms::places`).
    fn leaves(&self, at: f64) -> f64 {
        let [from, to] = self.at;
        let away = Some((from - at).max(at - to)).filter(|x| *x > CLEAR_FT).unwrap_or(0.0);
        let along = if to > from { ((at - from) / (to - from)).clamp(0.0, 1.0) } else { 0.0 };
        self.ft[0] + (self.ft[1] - self.ft[0]) * along + CHANGE * (away + self.off)
    }
}

/// The picked edges with what the walks need to know of them.
struct Rooms<'a> {
    m: &'a HullMesh,
    around: &'a Around,
    g: &'a Graph,
    /// The width asked for.
    full: f64,
    /// By link: its length, what is beside it, and its edge with its number among the pieces.
    long: Vec<f64>,
    beside: Vec<[Beside; 2]>,
    of_link: Vec<(usize, usize)>,
    edges: Vec<Edge>,
    /// By node: the edges that end there, each with which end.
    ending: Vec<Vec<(usize, usize)>>,
    /// The plain edges that lines come to at a node.
    plain: Vec<(usize, Plain)>,
    /// The link at an edge of the mesh, and the nodes at a corner.
    at_edge: QuickMap<u64, usize>,
    at_corner: QuickMap<u32, Vec<usize>>,
}

/// How much of a stretch this long the crossings at its two ends may take, which come to `both` for a width of 1, so that they lie in
/// order along it. The widths stay CLEAR_FT under those at which the two fall together, or the two that far apart, whichever leaves
/// more.
fn crossings_room(long: f64, both: f64) -> f64 {
    long - CLEAR_FT * both.clamp(0.0, 1.0)
}

/// An edge of the mesh as one number.
fn edge_id(a: u32, b: u32) -> u64 {
    let (a, b) = key_of(a, b);
    u64::from(a) << 32 | u64::from(b)
}

/// Whether two links are one edge in pieces at their node: nothing there but the two, straight on.
pub(crate) fn joint(n: &Node) -> bool {
    n.kind == NodeKind::Turn && n.sectors.iter().all(|s| (s.angle - 180.0).abs() <= GENTLE_DEG && s.creases.iter().all(|c| c.bend_deg <= SMOOTH_CREASE_DEG))
}

impl<'a> Rooms<'a> {
    fn of(m: &'a HullMesh, around: &'a Around, g: &'a Graph, full: f64) -> Rooms<'a> {
        let long: Vec<f64> = g.links.iter().map(|l| distance(&m.pos[l.ends[0] as usize], &m.pos[l.ends[1] as usize])).collect();
        let at_edge = g.links.iter().enumerate().map(|(i, l)| (edge_id(l.ends[0], l.ends[1]), i)).collect();
        let mut at_corner: QuickMap<u32, Vec<usize>> = QuickMap::default();
        for (i, n) in g.nodes.iter().enumerate() {
            at_corner.entry(n.v).or_default().push(i);
        }
        let mut r = Rooms { m, around, g, full, long, beside: vec![], of_link: vec![(usize::MAX, 0); g.links.len()], edges: vec![], ending: vec![vec![]; g.nodes.len()], plain: vec![], at_edge, at_corner };
        r.beside = (0..g.links.len()).map(|l| [0, 1].map(|side| r.beside_of(l, side))).collect();
        for l in 0..g.links.len() {
            if r.of_link[l].0 == usize::MAX {
                r.add_edge(l);
            }
        }
        r
    }

    /// The link that goes on where this one ends, with the end of it that is there; None at the end of an edge.
    fn next(&self, l: usize, end: usize) -> Option<(usize, usize)> {
        let n = &self.g.nodes[self.g.at[l][end]];
        let o = *n.links.iter().find(|o| **o != l).filter(|_| joint(n))?;
        Some((o, usize::from(self.g.links[o].ends[1] == n.v)))
    }

    /// Adds the edge that link l is a piece of.
    fn add_edge(&mut self, l: usize) {
        // Back to where it begins; for one that leads back to itself that is where l does.
        let (mut first, mut end) = (l, 0);
        while let Some((o, there)) = self.next(first, end).filter(|x| x.0 != l) {
            (first, end) = (o, 1 - there);
        }
        if self.next(first, end).is_some() {
            (first, end) = (l, 0);
        }
        let ends_at = |r: &Self, l: usize, end: usize| r.g.at[l][end];
        let start = ends_at(self, first, end);
        let (mut pieces, mut from, mut bend_deg) = (vec![], 0.0, 0.0_f64);
        let (mut at, mut stop) = (Some((first, end)), start);
        while let Some((l, end)) = at.filter(|x| pieces.is_empty() || x.0 != first) {
            self.of_link[l] = (self.edges.len(), pieces.len());
            pieces.push(Piece { link: l, turned: end == 1, from });
            from += self.long[l];
            bend_deg = bend_deg.max(self.g.links[l].bend_deg);
            stop = ends_at(self, l, 1 - end);
            at = self.next(l, 1 - end);
        }
        let nooks = [0, 1].map(|end| {
            let p = &pieces[end * (pieces.len() - 1)];
            [0, 1].map(|side| if p.turned { self.nook_of(p.link, 1 - end, 1 - side) } else { self.nook_of(p.link, end, side) })
        });
        for (p, end, node) in [(&pieces[0], 0, start), (&pieces[pieces.len() - 1], 1, stop)] {
            for side in 0..2 {
                self.plain.extend(self.plain_of(p.link, if p.turned { 1 - end } else { end }, side).into_iter().map(|p| (node, p)));
            }
        }
        let ring = start == stop && joint(&self.g.nodes[start]);
        let bows = if pieces.len() > 1 { (0..pieces.len()).filter_map(|k| Some((k, self.bow_of(&pieces, k, ring)?))).collect() } else { vec![] };
        self.ending[start].push((self.edges.len(), 0));
        self.ending[stop].push((self.edges.len(), 1));
        self.edges.push(Edge { pieces, long: from, bend_deg, ends: [start, stop], nooks, bows });
    }

    /// How much of a piece the turns at its ends take on their inner side, for a width of 1; None where that leaves enough of it. At
    /// the ends of the edge itself the lines may cross past this piece, but not in a ring, which goes on there.
    fn bow_of(&self, pieces: &[Piece], k: usize, ring: bool) -> Option<f64> {
        let p = &pieces[k];
        let turns = [0, 1].map(|side| {
            let at = |end: usize| self.nook_of(p.link, if p.turned { 1 - end } else { end }, side).crossing;
            (if ring || k > 0 { at(0) } else { 0.0 }) + if ring || k + 1 < pieces.len() { at(1) } else { 0.0 }
        });
        Some(turns[0].max(turns[1])).filter(|t| *t > TINY && t * self.full > crossings_room(self.long[p.link], *t))
    }

    /// The unit direction of a link, from ends[0] to ends[1].
    fn along(&self, l: usize) -> Vec3 {
        let [a, b] = self.g.links[l].ends.map(|v| self.m.pos[v as usize]);
        scale(&sub(&b, &a), 1.0 / self.long[l])
    }

    /// How far a walk goes.
    fn reach(&self) -> f64 {
        WALK_WIDTHS * self.full + CLEAR_FT
    }

    fn beside_of(&self, l: usize, side: usize) -> Beside {
        let link = &self.g.links[l];
        let third = self.m.tris[link.sides[side] as usize].v.into_iter().find(|v| !link.ends.contains(v)).unwrap_or(link.ends[0]);
        let to = sub(&self.m.pos[third as usize], &self.m.pos[link.ends[0] as usize]);
        let u = self.along(l);
        let x = dot(&to, &u);
        let way = sub(&to, &scale(&u, x));
        let (high, far, long) = (len(&way), self.reach(), self.long[l]);
        let clear = if high >= far {
            let ([a, b], tri) = (link.ends, link.sides[side]);
            [self.clear_from(tri, [a, third], [x, high], far), long - self.clear_from(tri, [b, third], [long - x, high], far)]
        } else {
            [long, 0.0]
        };
        Beside { way, clear }
    }

    /// How far from its corner a, along a side of a triangle, walks square to that side go on for `far`, up to the foot of the third
    /// corner c, which lies at `foot` with the side as the first axis. They may cross into the triangle over a-c, if nothing stops them.
    fn clear_from(&self, tri: u32, [a, c]: [u32; 2], foot: [f64; 2], far: f64) -> f64 {
        let [x, high] = foot;
        let own = x.max(0.0) * far / high;
        let over = match *self.around.on(key_of(a, c)) {
            [t, u] if own > 0.0 && !self.at_edge.contains_key(&edge_id(a, c)) && !creased(self.m, t, u) => if t == tri { u } else { t },
            _ => return own,
        };
        let Some(d) = self.m.tris[over as usize].v.into_iter().find(|v| *v != a && *v != c) else { return own };
        // Its third corner, laid flat beyond a-c.
        let [e, to] = [c, d].map(|v| sub(&self.m.pos[v as usize], &self.m.pos[a as usize]));
        let long = len(&e);
        let (on, off) = (dot(&to, &e) / long, len(&cross(&to, &e)) / long);
        if off <= FUZZ {
            return own;
        }
        let (dx, dy) = ((on * x - off * high) / long, (on * high + off * x) / long);
        // Out of that triangle they go over a-d, or over d-c.
        let mut from = if dx > 0.0 { far * dx / dy } else { 0.0 };
        if dx < x && dy < far {
            from = from.max(dx + (far - dy) * (x - dx) / (high - dy));
        }
        from.min(own)
    }

    /// Round corner v of the mesh from its edge to x, over the triangle there.
    fn go_round(&self, v: u32, mut x: u32, mut tri: u32) -> Met {
        let to = |w: u32| sub(&self.m.pos[w as usize], &self.m.pos[v as usize]);
        let mut deg = 0.0;
        // At most back to where it began.
        for _ in 0..=self.around.round(v).len() {
            let far = self.m.tris[tri as usize].v.into_iter().find(|w| *w != v && *w != x).unwrap_or(x);
            deg += atan2(len(&cross(&to(x), &to(far))), dot(&to(x), &to(far))) / DEG;
            let picked = self.at_edge.contains_key(&edge_id(v, far));
            let behind = match *self.around.on(key_of(v, far)) {
                [t, u] if !picked => Some((if t == tri { u } else { t }, creased(self.m, t, u))),
                _ => None,
            };
            match behind {
                Some((next, false)) => (x, tri) = (far, next),
                _ => return Met { far, deg, tri, picked, behind: behind.map(|b| b.0) },
            }
        }
        Met { far: x, deg, tri, picked: true, behind: None }
    }

    /// The angle over the surface between a link and the next round an end of it, on one side, if there is another. For the link's own
    /// left it is the sector that begins at the link at its ends[0], and for its right at its ends[1].
    fn to_next(&self, l: usize, end: usize, side: usize) -> Option<f64> {
        let begins = end == side;
        let ways = self.g.nodes[self.g.at[l][end]].sectors.iter().map(|s| (if begins { [s.from, s.to] } else { [s.to, s.from] }, s.angle));
        ways.filter(|([this, _], _)| *this == Some(l)).find_map(|([_, o], deg)| (o.is_some_and(|o| o != l) && deg < 360.0).then_some(deg))
    }

    /// The corner at an end of a link, on the side that is the link's own left (0) or right (1).
    fn nook_of(&self, l: usize, end: usize, side: usize) -> Nook {
        let link = &self.g.links[l];
        let met = self.go_round(link.ends[end], link.ends[1 - end], link.sides[side]);
        let first = met.deg;
        // At the next link's line, or, where a plain edge lies before that, there or beside the corner (`parting`).
        let crossing = match self.to_next(l, end, side) {
            _ if self.stops(self.g.at[l][end]) => 0.0,
            Some(next) if met.picked => if next < 2.0 * FAR_DEG { cot(next / 2.0) } else { 0.0 },
            Some(next) => self.parting_of(&self.between(l, end, side, next), next).map_or(0.0, |p| if p.on[0] { p.far[0] * cos(p.deg[0] * DEG) } else { 0.0 }),
            None => if first < 180.0 { cot(first) } else { 0.0 },
        };
        Nook { rise: if first < 90.0 { 1.0 / cot(first) } else { f64::INFINITY }, crossing: crossing.max(-MOST_LEAN) }
    }

    /// The sharp plain edges from a link round an end of it to the next, `all` degrees on, each by its angle.
    fn between(&self, l: usize, end: usize, side: usize, all: f64) -> Vec<(f64, Met)> {
        let link = &self.g.links[l];
        let v = link.ends[end];
        let mut met = self.go_round(v, link.ends[1 - end], link.sides[side]);
        let (mut out, mut deg) = (vec![], met.deg);
        while let Some(behind) = met.behind.filter(|_| !met.picked && deg < all) {
            let on = self.go_round(v, met.far, behind);
            let own = deg;
            deg += on.deg;
            out.push((own, std::mem::replace(&mut met, on)));
        }
        out
    }

    /// How the lines of two links end that have these edges between them, if there are any.
    fn parting_of(&self, between: &[(f64, Met)], all: f64) -> Option<Parting> {
        let (first, last) = (between.first()?.0, between.last()?.0);
        Some(parting([Some(first), Some(all - last)], between.len() == 1))
    }

    /// The plain edges that the line of a link comes to at an end of it, on one side: the first, and those which the way round the corner
    /// to the next link's line crosses.
    fn plain_of(&self, l: usize, end: usize, side: usize) -> Vec<Plain> {
        let link = &self.g.links[l];
        let v = link.ends[end];
        if self.stops(self.g.at[l][end]) {
            return vec![];
        }
        let Some(all) = self.to_next(l, end, side) else {
            let first = self.go_round(v, link.ends[1 - end], link.sides[side]);
            return if !first.picked && first.deg < 179.95 { vec![self.plain_from(v, &first, first.deg)] } else { vec![] };
        };
        let between = self.between(l, end, side, all);
        let Some(p) = self.parting_of(&between, all) else { return vec![] };
        let (from, to) = (p.deg[0], all - p.deg[1]);
        between.iter().map(|(deg, met)| {
            // How far out the way is there for a width of 1.
            let share = if to - from > 1e-6 { ((deg - from) / (to - from)).clamp(0.0, 1.0) } else { 0.0 };
            let far = p.far[0] + (p.far[1] - p.far[0]) * share;
            let mut plain = self.plain_from(v, met, 90.0);
            plain.up.iter_mut().for_each(|up| up[1] = up[0] / far);
            plain
        }).collect()
    }

    /// The plain edge `met` from corner v on, which stands at so many degrees to the link there.
    fn plain_from(&self, v: u32, met: &Met, mut deg: f64) -> Plain {
        let (mut a, mut b, mut tri) = (v, met.far, met.tri);
        let mut up = vec![[0.0, 0.0]];
        let mut on = [0.0, 0.0];
        loop {
            let long = distance(&self.m.pos[a as usize], &self.m.pos[b as usize]);
            on = [on[0] + long, on[1] + long * sin(deg * DEG)];
            up.push(on);
            let next = self.go_round(b, a, tri);
            if next.picked || (next.deg - 180.0).abs() > GENTLE_DEG || next.far == v || up.len() > self.m.tris.len() {
                return Plain { ends: [edge_id(v, met.far), edge_id(a, b)], up };
            }
            deg += next.deg - 180.0;
            (a, b, tri) = (b, next.far, next.tri);
        }
    }

    /// Room shared along the plain edges: the lines that come to one from both its ends don't go past each other on it, and one that
    /// comes alone doesn't go past its end. By node, with the share of its width.
    fn crossed(&self) -> Vec<(Vec<(usize, f64)>, f64)> {
        let mut by: BTreeMap<[u64; 2], Vec<(usize, &Plain)>> = BTreeMap::new();
        for (node, p) in &self.plain {
            by.entry([p.ends[0].min(p.ends[1]), p.ends[0].max(p.ends[1])]).or_default().push((*node, p));
        }
        let mut out = vec![];
        for l in by.values() {
            let long = l.iter().map(|(_, p)| p.up[p.up.len() - 1][0]).fold(f64::INFINITY, f64::min) - CLEAR_FT;
            // How far along it the lines come to it from each end, at one width.
            let ways = |ft: f64| {
                let mut ways: Vec<(usize, f64)> = vec![];
                for (n, p) in l {
                    let way = p.way_up(ft);
                    match ways.iter_mut().find(|w| w.0 == *n) {
                        Some(w) => w.1 = w.1.max(way),
                        None => ways.push((*n, way)),
                    }
                }
                ways
            };
            let fits = |ft: f64| ways(ft).iter().map(|w| w.1).sum::<f64>() <= long;
            if fits(self.full) {
                continue;
            }
            let (mut lo, mut hi) = (0.0, self.full);
            while hi - lo > FUZZ * self.full {
                let ft = (lo + hi) / 2.0;
                if fits(ft) { lo = ft } else { hi = ft }
            }
            let ft = lo.max(FUZZ * FUZZ);
            out.push((ways(ft).into_iter().map(|(n, way)| (n, way / ft)).collect(), long));
        }
        out
    }

    fn stops(&self, node: usize) -> bool {
        self.g.nodes[node].kind == NodeKind::Stop
    }

    /// Where a place of a link, in feet from its ends[0], lies on its edge.
    fn on_edge(&self, l: usize, at: f64) -> (usize, f64) {
        let (edge, k) = self.of_link[l];
        let p = &self.edges[edge].pieces[k];
        (edge, p.from + if p.turned { self.long[l] - at } else { at })
    }

    /// What a walk comes to, if anything. One that stops at a triangle too nearly a line says nothing: the places beside it do.
    fn walk(&self, from: &SurfacePoint, dir: &Vec3, dist: f64) -> Option<Wall> {
        let mut met = None;
        let end = walk_asking(self.m, self.around, from, dir, dist, &mut |on, gone| {
            let picked = match on {
                Meets::Edge { ends: [a, b], along, square } => self.at_edge.get(&edge_id(a, b)).map(|l| {
                    let (edge, at) = self.on_edge(*l, if self.g.links[*l].ends[0] == a { along } else { self.long[*l] - along });
                    (Faced::Edge { edge, at }, lean_of(square))
                }),
                Meets::Corner { v, dir } => self.at_corner.get(&v).map(|nodes| {
                    let there = nodes.iter().flat_map(|n| &self.g.nodes[*n].links);
                    let lean = lean_of(there.map(|l| len(&cross(&dir, &self.along(*l)))).fold(0.0, f64::max));
                    // Between two pieces of an edge it is a place of that edge like any other.
                    let inside = nodes.iter().find(|n| self.ending[**n].is_empty()).map(|n| {
                        let l = self.g.nodes[*n].links[0];
                        self.on_edge(l, if self.g.at[l][0] == *n { 0.0 } else { self.long[l] })
                    });
                    (inside.map_or(Faced::Corner(v), |(edge, at)| Faced::Edge { edge, at }), lean)
                }),
            };
            let stop = picked.is_some();
            let (faced, lean) = picked.unwrap_or((Faced::Plain, 0.0));
            met = Some(Wall { gone, lean, faced, corner: None });
            stop
        });
        match end {
            Ok(WalkResult::WalkStop { stopped, .. }) if stopped != WalkResultStopped::Degenerate => met,
            _ => None,
        }
    }

    /// What the walk from a place of an edge comes to on one side. It is a side of the edge's own corner where it lies no nearer than the
    /// first edge there would, going on straight: what lies further off is behind that. It is one too where the place is nearer to a corner
    /// than the strip's line comes, at the width the wall leaves: no line runs there.
    fn look(&self, edge: usize, side: usize, at: f64) -> Option<Wall> {
        let e = &self.edges[edge];
        let p = &e.pieces[e.pieces.partition_point(|p| p.from <= at).max(1) - 1];
        let (link, long) = (&self.g.links[p.link], self.long[p.link]);
        let on = (at - p.from).clamp(BESIDE_FT, long - BESIDE_FT);
        let (on, side_there) = if p.turned { (long - on, 1 - side) } else { (on, side) };
        let b = &self.beside[p.link][side_there];
        if b.clear[0] <= on && on <= b.clear[1] {
            return None;
        }
        let (f, tri) = (on / long, link.sides[side_there]);
        let w = self.m.tris[tri as usize].v.map(|v| if v == link.ends[0] { 1.0 - f } else if v == link.ends[1] { f } else { 0.0 });
        let mut wall = self.walk(&SurfacePoint { tri, w }, &b.way, self.reach())?;
        let high = [at.max(BESIDE_FT) * e.nooks[0][side].rise, (e.long - at).max(BESIDE_FT) * e.nooks[1][side].rise];
        let end = usize::from(high[1] < high[0]);
        let off = [at, e.long - at];
        let near = usize::from(off[1] < off[0]);
        let short = |end: &usize| !self.stops(e.ends[*end]) && off[*end] < e.nooks[*end][side].crossing * wall.even();
        wall.corner = Some(end).filter(|end| wall.gone >= CORNER_SHARE * high[*end]).or_else(|| [near, 1 - near].into_iter().find(short));
        Some(wall)
    }

    /// Where the walks for an end of an edge go from, by side: from where the line would cross its neighbor's at the whole width, since the
    /// strip keeps one width from there on.
    fn spots(&self, e: &Edge, end: usize) -> [f64; 2] {
        e.nooks[end].map(|n| (self.full * n.crossing.max(0.0) + BESIDE_FT).min(e.long / 2.0)).map(|x| if end == 0 { x } else { e.long - x })
    }

    /// What there is for an edge at its end itself, on the sides where its line runs up to there. Elsewhere the spot is a place of its own.
    fn look_at_end(&self, edge: usize, end: usize) -> [Option<Wall>; 2] {
        let e = &self.edges[edge];
        if self.stops(e.ends[end]) {
            return [None, None];
        }
        let spots = self.spots(e, end);
        [0, 1].map(|side| Some(spots[side]).filter(|x| x.min(e.long - x) <= CLEAR_FT).and_then(|x| self.look(edge, side, x)))
    }

    /// Just before and just after the feet, on an edge, of the corners where walls beside it begin and end: those of the flat stretch of
    /// surface square to it, as far as a walk goes. Bent surface is laid out flat for it.
    fn wall_feet(&self, e: &Edge) -> Vec<f64> {
        let mut out = vec![];
        for (p, side) in e.pieces.iter().flat_map(|p| [(p, 0), (p, 1)]) {
            let (link, long, [lo, hi]) = (&self.g.links[p.link], self.long[p.link], self.beside[p.link][side].clear);
            if lo <= BESIDE_FT && hi >= long - BESIDE_FT {
                continue;
            }
            let mut seen: QuickMap<u32, ()> = std::iter::once((link.sides[side], ())).collect();
            // Triangles, each with the side it was come to over and where that lies, the triangle on its left.
            let mut next = vec![(link.sides[side], link.ends, [[0.0, 0.0], [long, 0.0]])];
            while let Some((t, [a, b], [p_a, p_b])) = next.pop() {
                let Some(c) = self.m.tris[t as usize].v.into_iter().find(|v| *v != a && *v != b) else { continue };
                let [to_b, to_c] = [b, c].map(|v| sub(&self.m.pos[v as usize], &self.m.pos[a as usize]));
                let l = len(&to_b);
                if l <= FUZZ {
                    continue;
                }
                let (on, off) = (dot(&to_c, &to_b) / l, len(&cross(&to_c, &to_b)) / l);
                let u = [(p_b[0] - p_a[0]) / l, (p_b[1] - p_a[1]) / l];
                let p_c: [f64; 2] = [p_a[0] + on * u[0] - off * u[1], p_a[1] + on * u[1] + off * u[0]];
                for (ids, at) in [([a, c], [p_a, p_c]), ([c, b], [p_c, p_b])] {
                    let [i, j]: [[f64; 2]; 2] = at;
                    if i[1].min(j[1]) > self.reach() || i[0].max(j[0]) < 0.0 || i[0].min(j[0]) > long {
                        continue;
                    }
                    let behind = match *self.around.on(key_of(ids[0], ids[1])) {
                        [x, y] if !self.at_edge.contains_key(&edge_id(ids[0], ids[1])) && !creased(self.m, x, y) => Some(if x == t { y } else { x }),
                        _ => None,
                    };
                    match behind {
                        Some(n) if seen.insert(n, ()).is_none() => next.push((n, ids, at)),
                        Some(_) => {}
                        None => {
                            let feet = at.iter().filter(|q| q[1] <= self.reach() && (-FOOT_FT..=long + FOOT_FT).contains(&q[0]) && !(lo < q[0] && q[0] < hi));
                            out.extend(feet.map(|q| p.from + if p.turned { long - q[0] } else { q[0] }));
                        }
                    }
                }
            }
        }
        if e.long <= 2.0 * CLEAR_FT {
            return vec![];
        }
        let mut out: Vec<f64> = out.into_iter().flat_map(|x| [x - FOOT_FT, x + FOOT_FT]).map(|x| x.clamp(CLEAR_FT, e.long - CLEAR_FT)).collect();
        out.sort_by(f64::total_cmp);
        out.dedup_by(|b, a| *b - *a <= BESIDE_FT);
        out
    }

    /// The widest that a place could be by its own walks.
    fn even(&self, p: &Place) -> f64 {
        p.walls.iter().flatten().filter(|w| w.corner.is_none()).fold(self.full, |ft, w| w.even().min(ft))
    }

    /// The places of an edge: its ends, the feet of known tight places, where a strip that stops has its whole width again, where a bow
    /// begins and ends, where its line would cross those beside it, the feet of walls, and others no more than one width apart. There
    /// are none where walks come to nothing (`Beside`). Where the room at two is unlike, more lie between them, until they are so near
    /// each other that it makes no difference: on bent faces the feet don't tell all.
    fn places(&self, edge: usize, feet: &[Foot]) -> Vec<Place> {
        let e = &self.edges[edge];
        let (long, out) = (e.long, self.full / RUN_OUT);
        let mut at = vec![0.0, long];
        let whole = [(e.ends[0], out), (e.ends[1], long - out)].into_iter().filter(|(n, _)| out < long && self.stops(*n)).map(|x| x.1);
        let spots = [0, 1].into_iter().filter(|end| !self.stops(e.ends[*end])).flat_map(|end| self.spots(e, end));
        for x in feet.iter().filter(|f| f.edge == edge).flat_map(|f| f.at).chain(whole).chain(e.bow_ends()).chain(spots) {
            if at.iter().all(|y| (x - y).abs() > CLEAR_FT) {
                at.push(x);
            }
        }
        let walls: Vec<f64> = self.wall_feet(e).into_iter().filter(|x| at.iter().all(|y| (x - y).abs() > BESIDE_FT)).collect();
        at.extend(walls);
        at.sort_by(f64::total_cmp);
        let n = (long / self.full - TINY).ceil().max(2.0) as usize;
        let step = long / n as f64;
        // The first of the even places in the clear stretch, and the last.
        let (mut first, mut last) = (n, 0);
        if let [p] = &e.pieces[..] {
            let [a, b] = &self.beside[p.link];
            let (lo, hi) = (a.clear[0].max(b.clear[0]), a.clear[1].min(b.clear[1]));
            let (lo, hi) = if p.turned { (long - hi, long - lo) } else { (lo, hi) };
            if lo < hi {
                (first, last) = ((lo / step).ceil() as usize, (hi / step).floor() as usize);
            }
        }
        let even = (1..n.min(first + 1)).chain(last.max(first + 1)..n).map(|i| i as f64 * step);
        let near = |x: f64| {
            let k = at.partition_point(|y| *y < x);
            [k.checked_sub(1), Some(k)].into_iter().flatten().filter_map(|k| at.get(k)).any(|y| (x - y).abs() <= CLEAR_FT)
        };
        let even: Vec<f64> = even.filter(|x| !near(*x)).collect();
        at.extend(even);
        at.sort_by(f64::total_cmp);
        let end = at.len() - 1;
        let looked = |(i, at): (usize, f64)| {
            let walls = if i == 0 || i == end { self.look_at_end(edge, usize::from(i == end)) } else { [0, 1].map(|side| self.look(edge, side, at)) };
            Place { at, walls }
        };
        let mut l: Vec<Place> = at.into_iter().enumerate().map(looked).collect();
        let mut i = 0;
        while i + 1 < l.len() {
            let (p, q) = (&l[i], &l[i + 1]);
            let (a, b) = (self.even(p), self.even(q));
            if q.at - p.at > CLEAR_FT && a.min(b) < UNLIKE * a.max(b) {
                let at = (p.at + q.at) / 2.0;
                l.insert(i + 1, Place { at, walls: [0, 1].map(|side| self.look(edge, side, at)) });
            } else {
                i += 1;
            }
        }
        l
    }

    /// The known tight places on the edges they narrow: every edge no further off than one width, and the nearest in any case.
    fn feet(&self, tight: &[Tight], lids: &[Lid]) -> Vec<Foot> {
        let mut out: Vec<Foot> = lids.iter().map(|l| {
            let [(edge, a), (_, b)] = l.at.map(|at| self.on_edge(l.link, at));
            let ([p, q], at) = (l.ft.map(|ft| ft.max(0.0)), [a.min(b), a.max(b)]);
            Foot { edge, at, ft: if a <= b { [p, q] } else { [q, p] }, off: 0.0 }
        }).collect();
        for t in tight {
            let on = |p: &Piece| {
                let [a, b] = self.g.links[p.link].ends.map(|v| self.m.pos[v as usize]);
                let q = on_segment(&t.p, &a, &b);
                (distance(&q, &t.p), p.from + distance(if p.turned { &b } else { &a }, &q))
            };
            let foot = |e: &Edge| e.pieces.iter().map(on).fold((f64::INFINITY, 0.0), |m, x| if x.0 < m.0 { x } else { m });
            let all: Vec<(f64, f64)> = self.edges.iter().map(foot).collect();
            let nearest = all.iter().fold(f64::INFINITY, |n, f| f.0.min(n));
            let these = all.iter().enumerate().filter(|(_, f)| f.0 <= self.full.max(nearest + FUZZ));
            out.extend(these.map(|(edge, f)| Foot { edge, at: [f.1; 2], ft: [t.ft.max(0.0); 2], off: f.0 - nearest }));
        }
        out
    }

    /// Where two links stand more than half a turn apart in a face, their lines cross out in it: what lies that way, by node, with how far
    /// out they cross for a width of 1.
    fn out_of_corners(&self) -> Vec<(usize, f64, Wall)> {
        let mut out = vec![];
        for (n, node) in self.g.nodes.iter().enumerate().filter(|(n, _)| !self.stops(*n)) {
            for s in node.sectors.iter().filter(|s| s.from != s.to && 180.0 + GENTLE_DEG < s.angle && s.angle < 360.0) {
                let (Some(l), Some(_)) = (s.from, s.to) else { continue };
                if s.creases.iter().any(|c| c.bend_deg > GENTLE_DEG) {
                    continue;
                }
                // The sector begins at this link, so it lies on its left at ends[0], on its right at ends[1].
                let end = usize::from(self.g.links[l].ends[1] == node.v);
                let away = scale(&self.along(l), if end == 0 { 1.0 } else { -1.0 });
                let tri = self.g.links[l].sides[end];
                let w = self.m.tris[tri as usize].v.map(|v| if v == node.v { 1.0 } else { 0.0 });
                // To where they cross, and on both sides to where the lines run on past the corner.
                let mid = (90.0 + s.angle / 2.0) / 2.0;
                for deg in [s.angle / 2.0, mid, s.angle - mid] {
                    let way = add(&scale(&away, cos(deg * DEG)), &scale(&unit(&self.beside[l][end].way), sin(deg * DEG)));
                    let far = lean_of(sin(deg.min(s.angle - deg) * DEG));
                    out.extend(self.walk(&SurfacePoint { tri, w }, &way, far * self.reach()).map(|wall| (n, far, wall)));
                }
            }
        }
        out
    }

    /// The edges as runs of places whose widths are numbered: a node's number is its own, the others follow.
    fn runs(&self, places: &[Vec<Place>], feet: &[Foot]) -> Vec<Run> {
        let mut next = self.g.nodes.len();
        let mut out = vec![];
        for (e, places) in self.edges.iter().zip(places) {
            let stops = e.ends.map(|n| self.stops(n));
            let last = places.len() - 1;
            let mut var = vec![];
            for i in 0..=last {
                let end = usize::from(i == last);
                if (i == 0 || i == last) && !stops[end] {
                    var.push(e.ends[end]);
                } else {
                    var.push(next);
                    next += 1;
                }
            }
            let mut corner = vec![[f64::INFINITY; 2]; places.len()];
            for (p, corner) in places.iter().zip(&mut corner) {
                for (end, w) in p.walls.iter().flatten().filter_map(|w| Some((w.corner?, w))) {
                    corner[end] = corner[end].min(w.even());
                }
            }
            let kept = e.nooks.map(|[a, b]| a.crossing.max(b.crossing).max(0.0));
            // The sides of its corners too leave the whole width there.
            let roomy = |p: &Place| p.walls.iter().flatten().all(|w| w.even() >= self.full);
            let bow = |p: &Place, q: &Place| e.bows.iter().map(|b| &e.pieces[b.0]).any(|b| b.from < q.at && p.at < b.from + self.long[b.link]);
            let free = places.windows(2).map(|p| roomy(&p[0]) && roomy(&p[1]) && !bow(&p[0], &p[1])).collect();
            let ring = e.ends[0] == e.ends[1] && joint(&self.g.nodes[e.ends[0]]);
            out.push(Run { at: places.iter().map(|p| p.at).collect(), var, kept, corner, free, stops, ring });
        }
        // Over a stretch with less room no strip widens between two places.
        for f in feet.iter().filter(|f| f.at[1] > f.at[0]) {
            let r = &mut out[f.edge];
            r.at.windows(2).zip(&mut r.free).filter(|(p, _)| p[0] < f.at[1] - TINY && p[1] > f.at[0] + TINY).for_each(|(_, free)| *free = false);
        }
        // An edge may be too short for the places of the one it faces.
        for w in places.iter().flatten().flat_map(|p| p.walls.iter().flatten()).filter(|w| w.corner.is_none()) {
            if let Faced::Edge { edge, at } = w.faced {
                let k = out[edge].after(at);
                out[edge].free[k - 1] = false;
            }
        }
        out
    }

    /// Notes where there is no strip after all: where the widths `w` came out less than their edge's least one, by the room and not
    /// because the strip runs out there. Whether there was any.
    fn too_narrow(&self, runs: &[Run], least: &[f64], w: &[f64], fades: &[Vec<f64>], none: &mut [bool]) -> bool {
        let nodes = self.g.nodes.len();
        // At a node all edges count.
        let mut at_node: Vec<(f64, f64)> = self.ending.iter().map(|l| (l.iter().fold(0.0, |m, (e, _)| least[*e].max(m)), f64::INFINITY)).collect();
        for (r, fades) in runs.iter().zip(fades) {
            r.var.iter().zip(fades).filter(|(v, _)| **v < nodes).for_each(|(v, fade)| at_node[*v].1 = at_node[*v].1.min(*fade));
        }
        let mut more = false;
        let mut drop = |v: usize| {
            more |= !none[v];
            none[v] = true;
        };
        for ((r, least), fades) in runs.iter().zip(least).zip(fades) {
            for (v, fade) in r.var.iter().zip(fades) {
                let (least, fade) = if *v < nodes { at_node[*v] } else { (*least, *fade) };
                if w[*v] < least && w[*v] < fade - TINY {
                    drop(*v);
                }
            }
        }
        if more {
            return true;
        }
        let mut drop = |v: usize| {
            more |= !none[v];
            none[v] = true;
        };
        // What is left between two such places may be nowhere wide enough, and so may a corner.
        (0..nodes).filter(|v| 0.0 < w[*v] && w[*v] < at_node[*v].0).for_each(&mut drop);
        for (r, least) in runs.iter().zip(least) {
            for strip in r.var.split(|v| w[*v] == 0.0).filter(|s| s.iter().all(|v| w[*v] < *least)) {
                strip.iter().copied().for_each(&mut drop);
            }
        }
        more
    }
}

impl Piece {
    /// This link's part of its edge's line, in feet from its own ends[0].
    fn part_of(&self, line: &[Width], long: f64, segments: impl Fn(f64) -> u32) -> Vec<Width> {
        let (from, to) = (self.from, self.from + long);
        // Where two pieces join both have the same width, which is none where it is too narrow for a section.
        let there = |x: f64| {
            let k = line.partition_point(|p| p.at < x).clamp(1, line.len() - 1);
            let (p, q) = (&line[k - 1], &line[k]);
            let ft = p.ft + (q.ft - p.ft) * ((x - p.at) / (q.at - p.at)).clamp(0.0, 1.0);
            match segments(ft) {
                0 => (0.0, 0),
                n => (ft, n),
            }
        };
        let mut l = vec![Width { at: 0.0, ft: there(from).0, segments: there(from).1 }];
        let clear = |p: &&Width| {
            let off = (p.at - from).min(to - p.at);
            off > CLEAR_FT || (off > TINY && p.ft == 0.0)
        };
        l.extend(line.iter().filter(clear).map(|p| Width { at: p.at - from, ..*p }));
        l.push(Width { at: long, ft: there(to).0, segments: there(to).1 });
        if self.turned {
            l.reverse();
            l.iter_mut().for_each(|p| p.at = long - p.at);
        }
        l
    }
}

/// An edge's places, each with the number of its width.
struct Run {
    at: Vec<f64>,
    var: Vec<usize>,
    /// How far from each end the strip keeps the width it has there, for a width of 1.
    kept: [f64; 2],
    /// By place and end: the width by the walls that are sides of the corner at that end. Nearer to the corner than where the lines
    /// cross it holds nothing up, so a place may be as wide as this or as the strip is at that end.
    corner: Vec<[f64; 2]>,
    /// By place: whether nothing is known on the way to the next that a strip of the whole width would come to.
    free: Vec<bool>,
    /// Whether the strip stops at an end.
    stops: [bool; 2],
    /// Whether it leads back to where it begins, with no corner there.
    ring: bool,
}

impl Run {
    /// The first place not before this one, and never the edge's beginning.
    fn after(&self, at: f64) -> usize {
        self.at.partition_point(|x| *x < at).clamp(1, self.at.len() - 1)
    }

    /// How far a place is from an end.
    fn from(&self, end: usize, i: usize) -> f64 {
        if end == 0 { self.at[i] } else { self.at[self.at.len() - 1] - self.at[i] }
    }

    /// How wide the strip may be at each place, running out by RUN_OUT to the places where there is none. Where that is an end there is no
    /// line for others to cross, and the sides of the corner there hold it up like any wall.
    fn fades(&self, none: &[bool]) -> Vec<f64> {
        let last = self.at.len() - 1;
        let mut from = f64::NEG_INFINITY;
        let up = |(at, v): (&f64, &usize)| {
            from = if none[*v] { *at } else { from };
            RUN_OUT * (at - from)
        };
        let mut out: Vec<f64> = self.at.iter().zip(&self.var).map(up).collect();
        let mut from = f64::INFINITY;
        for i in (0..=last).rev() {
            from = if none[self.var[i]] { self.at[i] } else { from };
            out[i] = out[i].min(RUN_OUT * (from - self.at[i]));
        }
        for (end, i) in [(0, 0), (1, last)] {
            if none[self.var[i]] {
                out.iter_mut().zip(&self.corner).for_each(|(ft, c)| *ft = ft.min(c[end]));
            } else {
                // It has the corner's width up to where the lines cross.
                out[i] /= 1.0 + RUN_OUT * self.kept[end];
            }
        }
        out
    }

    /// The strip's widths in order, with what the places alone don't say: where it begins to change after a corner, and where between two
    /// places, with nothing in the way, it comes to its whole width, or as far as it can where they are far apart.
    fn line(&self, w: &[f64], fades: &[f64], full: f64, segments: impl Fn(f64) -> u32) -> Vec<Width> {
        // Each place with its width, and whether the way to the next is free.
        let ways = self.free.iter().copied().chain([false]);
        let mut l: Vec<(f64, f64, bool)> = self.at.iter().zip(&self.var).zip(ways).map(|((at, v), free)| (*at, w[*v], free)).collect();
        let last = self.at.len() - 1;
        let long = self.at[last];
        for end in [0, 1] {
            let ft = l[end * (l.len() - 1)].1;
            let x = if end == 0 { self.kept[0] * ft } else { long - self.kept[1] * ft };
            let k = l.partition_point(|p| p.0 < x);
            if k > 0 && k < l.len() && x - l[k - 1].0 > CLEAR_FT && l[k].0 - x > CLEAR_FT {
                let ((a, p, free), (b, q, _)) = (l[k - 1], l[k]);
                // With nothing in the way it has the corner's width right up to there, if it can change so fast after it.
                let (far, to) = if end == 0 { (b, q) } else { (a, p) };
                let i = self.at.partition_point(|y| *y < far).min(last);
                let by = if to >= fades[i] - TINY { RUN_OUT } else { CHANGE };
                let whole = free && (ft - to).abs() <= by * (far - x).abs() + TINY;
                l.insert(k, (x, if whole { ft } else { ft.min(p + (q - p) * (x - a) / (b - a)) }, free));
            }
            // Up to there it keeps its width.
            let near = |a: f64, b: f64| if end == 0 { a < x - CLEAR_FT } else { b > x + CLEAR_FT };
            for i in 1..l.len() {
                l[i - 1].2 &= !near(l[i - 1].0, l[i].0);
            }
        }
        let mut out = vec![];
        for (i, (a, p, free)) in l.iter().enumerate() {
            out.push([*a, *p]);
            let Some((b, q, _)) = l.get(i + 1).filter(|(b, q, _)| *free && (q - p).abs() <= CHANGE * (b - a) + TINY) else { continue };
            // Up from both, to the whole width or to where they meet.
            let top = full.min((p + q + CHANGE * (b - a)) / 2.0);
            if top < full && b - a <= full + CLEAR_FT {
                continue;
            }
            for x in [a + (top - p) / CHANGE, b - (top - q) / CHANGE] {
                if x - out[out.len() - 1][0] > CLEAR_FT && b - x > CLEAR_FT {
                    out.push([x, top]);
                }
            }
        }
        // Towards the point where a strip runs out it is too narrow for a section.
        self.even(out).into_iter().map(|[at, ft]| Width { at, ft, segments: segments(ft) }).filter(|x| x.ft == 0.0 || x.segments > 0).collect()
    }

    /// The same line without a swelling: a strip that gets wide between two narrow corners only to get narrow again looks like a blister,
    /// and has no straight side. It runs from the width at the one corner to that at the other, where it isn't narrower anyway. One that
    /// is at its widest from soon after the one corner to shortly before the other stays as it is, whatever is between.
    fn even(&self, l: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
        let last = l.len() - 1;
        let (p, q, long) = (l[0][1], l[last][1], l[last][0]);
        let wide = SWELLS_SHARE * l.iter().fold(0.0, |top: f64, x| top.max(x[1]));
        // Each corner's own width goes as far as where the lines cross.
        let (from, to) = (self.kept[0] * p, long - self.kept[1] * q);
        if self.ring || l.iter().any(|x| x[1] <= 0.0) || wide <= p.max(q) || to - from <= CLEAR_FT {
            return l;
        }
        let up = |a: &[f64; 2], b: &[f64; 2]| a[0] + (b[0] - a[0]) * (wide - a[1]) / (b[1] - a[1]);
        let first = l.windows(2).find(|w| w[1][1] >= wide).map_or(0.0, |w| up(&w[0], &w[1]));
        let end = l.windows(2).rev().find(|w| w[0][1] >= wide).map_or(long, |w| up(&w[1], &w[0]));
        if end - first >= LEVEL_SHARE * long {
            return l;
        }
        let even = |x: f64| p + (q - p) * ((x - from) / (to - from)).clamp(0.0, 1.0);
        let mut out: Vec<[f64; 2]> = vec![];
        for w in l.windows(2) {
            let [a, b] = [w[0], w[1]];
            let over = |x: f64| a[1] + (b[1] - a[1]) * (x - a[0]) / (b[0] - a[0]) - even(x);
            out.push([a[0], a[1].min(even(a[0]))]);
            // Where the even line turns, and where the strip comes under it or up to it again.
            let mut on: Vec<f64> = [from, to].into_iter().filter(|x| a[0] < *x && *x < b[0]).collect();
            let ends = [&[a[0]][..], &on[..], &[b[0]]].concat();
            for x in ends.windows(2) {
                let (s, t) = (over(x[0]), over(x[1]));
                if s * t < 0.0 {
                    on.push(x[0] + (x[1] - x[0]) * s / (s - t));
                }
            }
            on.sort_by(f64::total_cmp);
            for x in on {
                if x - out[out.len() - 1][0] > CLEAR_FT && b[0] - x > CLEAR_FT {
                    out.push([x, even(x).min(even(x) + over(x))]);
                }
            }
        }
        out.push(l[last]);
        out
    }
}

/// The same line without the places between which it runs straight, or lies a little above that (SLACK_SHARE). Where it has the whole
/// width it keeps all of it.
fn straightened(l: &[Width], full: f64) -> Vec<Width> {
    let mut out = vec![l[0]];
    let (mut a, mut lo, mut hi) = (l[0], f64::NEG_INFINITY, f64::INFINITY);
    for p in l.windows(3) {
        let [_, p, q] = p else { continue };
        // How steeply a line from a may run that passes p, and all before it, at or just under them.
        let steep = |at: f64, ft: f64| (ft - a.ft) / (at - a.at);
        let slack = if p.ft < full { SLACK_SHARE * full } else { TINY };
        (lo, hi) = (steep(p.at, p.ft - slack).max(lo), steep(p.at, p.ft + TINY).min(hi));
        let on = steep(q.at, q.ft);
        if on < lo || on > hi || p.segments != a.segments || p.segments != q.segments {
            out.push(*p);
            (a, lo, hi) = (*p, f64::NEG_INFINITY, f64::INFINITY);
        }
    }
    out.push(l[l.len() - 1]);
    out
}

/// Room that several widths have together: each times its share, they may come to `left`. `open` is the sum of the shares of those that
/// still rise.
struct Shared {
    /// Up to three; one that isn't there has no share.
    parts: [(usize, f64); 3],
    left: f64,
    open: f64,
}

/// A width at which something stops: the width of that number, or, past the last of them, a shared room that is used up.
struct Next {
    ft: f64,
    what: usize,
}

/// The lowest is the greatest, for a heap that gives it first.
impl Ord for Next {
    fn cmp(&self, o: &Next) -> Ordering {
        o.ft.total_cmp(&self.ft).then(o.what.cmp(&self.what))
    }
}

impl PartialOrd for Next {
    fn partial_cmp(&self, o: &Next) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

impl PartialEq for Next {
    fn eq(&self, o: &Next) -> bool {
        self.cmp(o) == Ordering::Equal
    }
}

impl Eq for Next {}

/// The width at a corner by that at a place `from` ft off it, where the strip keeps the corner's width for `kept` times as far as it is
/// wide, and only then changes, so fast. A place within CLEAR_FT of there holds the corner itself, or the strip would begin with a dent.
fn at_corner_from(ft: f64, from: f64, kept: f64, change: f64) -> f64 {
    ((ft + change * (from - CLEAR_FT).max(0.0)) / (1.0 + change * kept)).max(ft)
}

/// What the walks and the corners told, before any width is known.
struct Known {
    places: Vec<Vec<Place>>,
    feet: Vec<Foot>,
    /// Shared room along the plain edges at corners.
    crossed: Vec<(Vec<(usize, f64)>, f64)>,
    /// What lies out in the face where two lines cross there: the node, how far out they do for a width of 1, and the wall.
    out: Vec<(usize, f64, Wall)>,
}

/// All widths, rising together from nothing to the width asked for. The lowest thing that stops any of them comes first, and nothing
/// that comes of it stops another lower than that. So one pass settles all, each as wide as it can be without taking from one that
/// is no wider.
struct Raise<'a> {
    rooms: &'a Rooms<'a>,
    runs: &'a [Run],
    /// The widths that are none, and how wide the others may be for that (`Run::fades`).
    none: &'a [bool],
    fades: &'a [Vec<f64>],
    /// Of every width that isn't a node's: its run, and its place there.
    place: Vec<(usize, usize)>,
    width: Vec<Option<f64>>,
    shared: Vec<Shared>,
    /// The shared rooms each width has a part in: the last of them by its place in `uses`, which has each with the share and the place of
    /// the one before.
    last_use: Vec<Option<usize>>,
    uses: Vec<(usize, f64, Option<usize>)>,
    next: BinaryHeap<Next>,
}

impl<'a> Raise<'a> {
    fn of(rooms: &'a Rooms<'a>, runs: &'a [Run], known: &Known, none: &'a [bool], fades: &'a [Vec<f64>]) -> Raise<'a> {
        let nodes = rooms.g.nodes.len();
        let mut place: Vec<(usize, usize)> = vec![];
        for (e, r) in runs.iter().enumerate() {
            place.extend((0..r.var.len()).filter(|i| r.var[*i] >= nodes).map(|i| (e, i)));
        }
        let n = nodes + place.len();
        let mut r = Raise { rooms, runs, none, fades, place, width: vec![None; n], shared: vec![], last_use: vec![None; n], uses: vec![], next: BinaryHeap::new() };
        for (run, places) in runs.iter().zip(&known.places) {
            for (v, p) in run.var.iter().zip(places) {
                p.walls.iter().flatten().filter(|w| w.corner.is_none()).for_each(|w| r.hold((*v, 1.0), w));
            }
        }
        for (e, run) in rooms.edges.iter().zip(runs) {
            let ends = [run.var[0], run.var[run.var.len() - 1]];
            for side in 0..2 {
                let [a, b] = e.nooks.map(|n| n[side].crossing);
                r.share(&[(ends[0], a), (ends[1], b)], crossings_room(e.long, a + b));
            }
        }
        // A bow holds no more than its radius.
        for (i, e) in rooms.edges.iter().enumerate() {
            for (k, both) in &e.bows {
                let (from, long) = (e.pieces[*k].from, rooms.long[e.pieces[*k].link]);
                let room = crossings_room(long, *both);
                let parts = r.part(i, from + long / 2.0, *both);
                r.share(&parts, room);
                // And no place on the piece rises over its middle.
                for (v, _) in runs[i].var.iter().zip(&runs[i].at).filter(|(_, at)| (from..=from + long).contains(*at)) {
                    r.offer(*v, (room / both).max(0.0));
                }
            }
        }
        known.crossed.iter().for_each(|(parts, left)| r.share(parts, *left));
        known.out.iter().for_each(|(n, far, wall)| r.hold((*n, *far), wall));
        for (run, fades) in runs.iter().zip(fades) {
            run.var.iter().zip(fades).for_each(|(v, ft)| r.offer(*v, *ft));
        }
        for f in &known.feet {
            let run = &runs[f.edge];
            run.var.iter().zip(&run.at).for_each(|(v, at)| r.offer(*v, f.leaves(*at)));
        }
        r
    }

    /// The widths that make up that of an edge at one of its places, for a share in a room.
    fn part(&self, edge: usize, at: f64, share: f64) -> [(usize, f64); 2] {
        let r = &self.runs[edge];
        let k = r.after(at);
        let f = ((at - r.at[k - 1]) / (r.at[k] - r.at[k - 1])).clamp(0.0, 1.0);
        [(r.var[k - 1], share * (1.0 - f)), (r.var[k], share * f)]
    }

    /// What a walk came to holds up a width, by its share, and what faces it.
    fn hold(&mut self, one: (usize, f64), wall: &Wall) {
        let left = wall.gone - CLEAR_FT;
        match wall.faced {
            Faced::Plain => self.share(&[one], left),
            Faced::Edge { edge, at } => {
                let [a, b] = self.part(edge, at, wall.lean);
                self.share(&[one, a, b], left);
            }
            Faced::Corner(v) => {
                let rooms = self.rooms;
                for n in &rooms.at_corner[&v] {
                    self.share(&[one, (*n, if rooms.stops(*n) { 0.0 } else { wall.lean })], left);
                }
            }
        }
    }

    /// Notes a shared room, where it could hold anything up.
    fn share(&mut self, parts: &[(usize, f64)], left: f64) {
        if parts.iter().map(|p| p.1.max(0.0)).sum::<f64>() * self.rooms.full <= left {
            return;
        }
        let s = self.shared.len();
        let mut all = Shared { parts: [(0, 0.0); 3], left, open: 0.0 };
        for (to, (v, share)) in all.parts.iter_mut().zip(parts.iter().filter(|p| p.1.abs() > TINY)) {
            *to = (*v, *share);
            all.open += share;
            self.uses.push((s, *share, self.last_use[*v]));
            self.last_use[*v] = Some(self.uses.len() - 1);
        }
        self.shared.push(all);
        self.weigh(s);
    }

    /// The width at which a shared room is used up if all in it that still rise go on together; None where it never is.
    fn full_at(&self, s: usize) -> Option<f64> {
        let s = &self.shared[s];
        (s.open > TINY).then(|| (s.left / s.open).max(0.0)).filter(|ft| *ft < self.rooms.full)
    }

    fn weigh(&mut self, s: usize) {
        if let Some(ft) = self.full_at(s) {
            self.next.push(Next { ft, what: self.width.len() + s });
        }
    }

    /// A width may go no further than this.
    fn offer(&mut self, v: usize, ft: f64) {
        if ft < self.rooms.full && self.width[v].is_none() {
            self.next.push(Next { ft, what: v });
        }
    }

    fn settle(&mut self, v: usize, ft: f64) {
        if self.width[v].is_some() {
            return;
        }
        self.width[v] = Some(ft);
        let mut last = self.last_use[v];
        while let Some((s, share, before)) = last.map(|u| self.uses[u]) {
            self.shared[s].left -= share * ft;
            self.shared[s].open -= share;
            self.weigh(s);
            last = before;
        }
        // What is beside a place without a strip has that from `fades`.
        if self.none[v] {
            return;
        }
        let (rooms, runs) = (self.rooms, self.runs);
        let nodes = rooms.g.nodes.len();
        if v >= nodes {
            let (e, i) = self.place[v - nodes];
            let r = &runs[e];
            let change = if ft >= self.fades[e][i] - TINY { RUN_OUT } else { CHANGE };
            for j in [i.wrapping_sub(1), i + 1] {
                if let Some(n) = r.var.get(j).filter(|n| **n >= nodes) {
                    self.offer(*n, ft + change * (r.at[i] - r.at[j]).abs());
                }
            }
            for end in 0..2 {
                let n = r.var[end * (r.var.len() - 1)];
                if n < nodes {
                    self.offer(n, at_corner_from(ft, r.from(end, i), r.kept[end], change));
                }
            }
            return;
        }
        for (e, end) in &rooms.ending[v] {
            let r = &runs[*e];
            let on = |i: usize| (r.from(*end, i) - r.kept[*end] * ft).max(0.0);
            for i in 1..r.at.len() - 1 {
                self.offer(r.var[i], (ft + CHANGE * on(i)).min(r.corner[i][*end].max(ft)));
            }
            let far = (1 - end) * (r.at.len() - 1);
            let most = if r.var[far] < nodes { at_corner_from(ft, on(far), r.kept[1 - end], CHANGE) } else { ft + CHANGE * on(far) };
            self.offer(r.var[far], most);
        }
    }

    fn settled(mut self) -> Vec<f64> {
        while let Some(Next { ft, what }) = self.next.pop() {
            let Some(s) = what.checked_sub(self.width.len()) else {
                self.settle(what, ft);
                continue;
            };
            match self.full_at(s) {
                // One in it was settled lower since, and left the others more.
                Some(now) if now > ft + TINY => self.weigh(s),
                Some(_) => {
                    self.shared[s].parts.into_iter().filter(|p| p.1 > 0.0).for_each(|p| self.settle(p.0, ft));
                }
                None => {}
            }
        }
        self.width.iter().map(|w| w.unwrap_or(self.rooms.full)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::bevel::one::graph::graph_of;
    use crate::build::hull::bevel::one_cases::{block, corners20, prism, solid, windowed};
    use crate::build::hull::bevel::select_edges;
    use crate::build::hull::kernel::to_mesh;

    fn asked(width: f64) -> BevelOptionsResult {
        BevelOptionsResult { width, segments: None, round: true, more: false }
    }

    /// The shape of this name among the twenty corners, and the edges it picks.
    fn case(name: &str) -> (HullMesh, Vec<[u32; 2]>) {
        let (_, faces, sel, _) = corners20().into_iter().find(|c| c.0 == name).unwrap();
        let m = to_mesh(&faces);
        let picked = select_edges(&m, &sel, "test").unwrap();
        (m, picked)
    }

    fn id(m: &HullMesh, p: Vec3) -> u32 {
        m.pos.iter().position(|q| distance(q, &p) < 1e-6).unwrap() as u32
    }

    /// The edges between these places, one after the other.
    fn line(m: &HullMesh, l: &[Vec3]) -> Vec<[u32; 2]> {
        l.windows(2).map(|e| [id(m, e[0]), id(m, e[1])]).collect()
    }

    /// The upper corners of an outline stood up, back to the first.
    fn rim(outline: &[[f64; 2]], high: f64) -> Vec<Vec3> {
        outline.iter().chain(&outline[..1]).map(|p| [p[0], p[1], high]).collect()
    }

    fn measured(m: &HullMesh, picked: &[[u32; 2]], width: f64, tight: &[Tight]) -> (Graph, Vec<Vec<Width>>) {
        let around = Around::of(m);
        let g = graph_of(m, &around, picked);
        assert_eq!((g.links.len(), g.left.len()), (picked.len(), 0));
        let w = widths(m, &around, &g, &asked(width), tight);
        (g, w)
    }

    /// The width `x` ft along a link.
    fn at(l: &[Width], x: f64) -> f64 {
        let k = l.partition_point(|w| w.at < x).clamp(1, l.len() - 1);
        let (a, b) = (l[k - 1], l[k]);
        a.ft + (b.ft - a.ft) * ((x - a.at) / (b.at - a.at)).clamp(0.0, 1.0)
    }

    /// The narrowest and the widest place of all links.
    fn span(w: &[Vec<Width>]) -> (f64, f64) {
        w.iter().flatten().fold((f64::INFINITY, 0.0), |(lo, hi), x| (x.ft.min(lo), x.ft.max(hi)))
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-3
    }

    /// Whether every place of every link has this width.
    fn all(w: &[Vec<Width>], ft: f64) -> bool {
        let (lo, hi) = span(w);
        near(lo, ft) && near(hi, ft)
    }

    #[test]
    fn a_strip_has_as_many_segments_as_are_no_slivers() {
        let mm = |x: f64| x / 304.8;
        let at = |x: f64, asked: u32, round: bool| segments_at(mm(x), 90.0, asked, round);
        assert_eq!([9.8, 8.0, 2.5, 2.0].map(|x| at(x, 5, true)), [5, 4, 1, 0]);
        assert_eq!([at(100.0, 5, true), at(100.0, 32, true), at(100.0, 5, false), at(2.0, 5, false)], [5, 32, 1, 0]);
        // A flat strip over a sharp edge is far narrower than what it takes off the faces.
        assert_eq!([segments_at(0.05, 170.0, 9, true), segments_at(0.06, 170.0, 9, true)], [0, 1]);
    }

    #[test]
    fn a_roomy_edge_has_the_width_asked_for_from_end_to_end() {
        let (m, picked) = case("box_one");
        let (_, w) = measured(&m, &picked, 0.5, &[]);
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].iter().map(|x| (x.at, x.ft, x.segments)).collect::<Vec<_>>(), [(0.0, 0.5, 5), (4.0, 0.5, 5)]);
        let (m, picked) = case("box_all");
        assert!(all(&measured(&m, &picked, 0.5, &[]).1, 0.5));
        // Edges two widths apart don't have the whole of it either.
        let m = to_mesh(&solid(&block([0.0; 3], [4.0, 3.0, 1.0])));
        let w = measured(&m, &line(&m, &rim(&[[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [0.0, 3.0]], 1.0)), 0.5, &[]).1;
        assert!(all(&w, 0.5), "{w:?}");
        let both = [0.0, 1.0].map(|z| line(&m, &[[0.0, 0.0, z], [4.0, 0.0, z]])[0]);
        let w = measured(&m, &both, 0.5, &[]).1;
        assert!(all(&w, 0.49375), "{w:?}");
        let (m, picked) = case("box_all");
        // Wider than the box holds: the lines of two edges that face each other meet in the middle of every side.
        assert!(all(&measured(&m, &picked, 3.0, &[]).1, 1.99375));
    }

    #[test]
    fn a_thin_plate_holds_its_thickness_or_half_of_it() {
        let (m, picked) = case("plate_thin");
        let top = [[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [0.0, 3.0]];
        let one = measured(&m, &line(&m, &rim(&top, 0.1)), 0.5, &[]).1;
        assert!(all(&one, 0.0875), "{:?}", span(&one));
        let both = [line(&m, &rim(&top, 0.1)), line(&m, &rim(&top, 0.0))].concat();
        let two = measured(&m, &both, 0.5, &[]).1;
        assert!(all(&two, 0.04375), "{:?}", span(&two));
        // With its uprights, which are as short as the plate is thin.
        let every = measured(&m, &picked, 0.5, &[]).1;
        assert!(all(&every, 0.04375), "{:?}", span(&every));
        // A plate whose sides lean a little.
        let askew = [[0.0, 0.0], [4.0, 0.03], [3.97, 3.0], [0.02, 2.96]];
        let m = to_mesh(&prism(&askew, 0.0, 0.1));
        let one = measured(&m, &line(&m, &rim(&askew, 0.1)), 0.5, &[]).1;
        assert!(all(&one, 0.0875), "{:?}", span(&one));
        assert!(one.iter().all(|l| l.len() == 2), "{one:?}");
    }

    #[test]
    fn two_rims_on_one_face_share_it() {
        let (m, picked) = case("plate_both_rims");
        let (g, w) = measured(&m, &picked, 0.6, &[]);
        for (l, w) in g.links.iter().zip(&w) {
            // The outer rim is 4 ft long. At its corners the inner one is a little further off, and there it is wider.
            let outer = w[w.len() - 1].at > 3.0;
            let (lo, hi) = span(std::slice::from_ref(w));
            assert!(near(lo, 0.49375) && if outer { hi < 0.4975 && near(at(w, 2.0), 0.49375) } else { near(hi, 0.49375) }, "{:?}: {w:?}", l.ends);
        }
    }

    #[test]
    fn one_edge_has_what_the_other_leaves() {
        // Two uprights 1 ft apart, one of them with a side of 0.2125 ft behind it.
        let m = to_mesh(&prism(&[[0.0, 0.0], [1.0, 0.0], [1.0, 0.2125], [3.0, 0.2125], [3.0, 3.0], [0.0, 3.0]], 0.0, 6.0));
        let (a, b) = (line(&m, &[[0.0; 3], [0.0, 0.0, 6.0]]), line(&m, &[[1.0, 0.0, 0.0], [1.0, 0.0, 6.0]]));
        let w = measured(&m, &[a[0], b[0]], 0.9, &[]).1;
        assert!(all(&w[..1], 0.7875) && all(&w[1..], 0.2), "{w:?}");
        let w = measured(&m, &[b[0], a[0]], 0.9, &[]).1;
        assert!(all(&w[..1], 0.2) && all(&w[1..], 0.7875), "{w:?}");
    }

    #[test]
    fn a_picked_edge_that_bends_little_shares_and_a_plain_one_is_no_wall() {
        let on = [0.6 + 3.0 * cos(30.0 * DEG), 3.0 * sin(30.0 * DEG)];
        let m = to_mesh(&prism(&[[0.0, 0.0], [0.6, 0.0], on, [0.0, 4.0]], 0.0, 4.0));
        let [a, b] = [0.0, 0.6].map(|x| line(&m, &[[x, 0.0, 0.0], [x, 0.0, 4.0]])[0]);
        assert!(all(&measured(&m, &[a, b], 0.5, &[]).1, 0.29375));
        assert!(all(&measured(&m, &[a], 0.5, &[]).1, 0.5));
    }

    #[test]
    fn a_strip_narrows_with_its_face() {
        let outline = [[0.0, 0.0], [10.0, 0.0], [10.0, 0.2], [0.0, 2.0]];
        let m = to_mesh(&prism(&outline, 0.0, 2.0));
        let (g, w) = measured(&m, &line(&m, &[[0.0, 0.0, 2.0], [10.0, 0.0, 2.0]]), 0.5, &[]);
        let l = &w[0];
        assert!(near(at(l, 0.0), 0.5) && near(at(l, 10.0), 0.1875), "{l:?}");
        assert_eq!((g.links.len(), l[0].at, l[l.len() - 1].at), (1, 0.0, 10.0));
        assert!(l.windows(2).all(|p| (p[1].ft - p[0].ft).abs() <= 0.25 * (p[1].at - p[0].at) + 1e-9), "{l:?}");
        for x in (0..=100).map(|i| f64::from(i) / 10.0) {
            assert!(at(l, x) <= 2.0 - 0.18 * x - CLEAR_FT + 1e-3, "{x}: {l:?}");
        }
    }

    #[test]
    fn a_strip_runs_out_where_it_stops() {
        let (m, _) = case("half_an_edge");
        for way in [[0.0, 2.0], [2.0, 0.0]] {
            let (_, w) = measured(&m, &line(&m, &way.map(|x| [x, 0.0, 4.0])), 0.5, &[]);
            let l = &w[0];
            // From the stop, in the middle of the box's edge.
            let from = |x: f64| at(l, if way[0] == 0.0 { 2.0 - x } else { x });
            assert_eq!(from(0.0), 0.0);
            assert!(near(from(0.5), 0.25) && near(from(1.0), 0.5) && near(from(1.5), 0.5) && near(from(2.0), 0.5), "{l:?}");
            assert_eq!(l.iter().filter(|x| x.segments == 0).count(), 1, "{l:?}");
        }
    }

    #[test]
    fn narrow_faces_that_bend_little_are_room() {
        let (m, picked) = case("loft_end");
        let w = measured(&m, &picked, 0.5, &[]).1;
        assert!(all(&w, 0.5), "{:?}", span(&w));
        // An upright beside a bow of strips 0.05 ft wide.
        let turn = |i: u32| 0.05 / 20.0 * f64::from(i);
        let mut outline = vec![[0.0, 0.0]];
        outline.extend((1..=60).map(|i| [20.0 * sin(turn(i)), 20.0 - 20.0 * cos(turn(i))]));
        outline.push([0.0, 6.0]);
        let m = to_mesh(&prism(&outline, 0.0, 4.0));
        let w = measured(&m, &line(&m, &[[0.0; 3], [0.0, 0.0, 4.0]]), 0.5, &[]).1;
        assert!(all(&w, 0.5), "{:?}", span(&w));
    }

    #[test]
    fn a_sharp_corner_is_no_tight_spot() {
        let (x, y) = (10.0 * cos(20.0 * DEG), 10.0 * sin(20.0 * DEG));
        // Its far side whole, and in short pieces that turn a little.
        let whole = vec![[0.0, 0.0], [10.0, 0.0], [x, y]];
        let mut pieces = whole.clone();
        pieces.extend((1..20).rev().map(|i| f64::from(i) / 20.0).map(|f| [x * f - 0.1 * f * (1.0 - f), y * f + 0.3 * f * (1.0 - f)]));
        for outline in [whole, pieces] {
            let m = to_mesh(&prism(&outline, 0.0, 2.0));
            let w = measured(&m, &line(&m, &rim(&outline, 2.0)), 0.25, &[]).1;
            assert!(all(&w, 0.25), "{} sides: {:?}", outline.len(), span(&w));
            // The edge alone, beside the plain ones.
            let w = measured(&m, &line(&m, &rim(&outline, 2.0)[..2]), 0.25, &[]).1;
            assert!(all(&w, 0.25), "{} sides, one: {:?}", outline.len(), span(&w));
        }
        // Asked for more than the triangle holds, the lines meet about the middle of its inner circle.
        let outline = [[0.0, 0.0], [10.0, 0.0], [x, y]];
        let m = to_mesh(&prism(&outline, 0.0, 2.0));
        let circle = 10.0 * y / (20.0 + distance(&[10.0, 0.0, 0.0], &[x, y, 0.0]));
        let (lo, hi) = span(&measured(&m, &line(&m, &rim(&outline, 2.0)), 1.9, &[]).1);
        assert!(circle - 0.02 < lo && hi < circle, "{lo} to {hi}, circle {circle}");
    }

    #[test]
    fn a_corner_with_a_short_side_is_tight_and_only_the_corner() {
        // A box with one upright cut off, by a side 0.1 ft wide.
        let c = 0.1 / 2.0_f64.sqrt();
        let outline = [[c, 0.0], [6.0, 0.0], [6.0, 6.0], [0.0, 6.0], [0.0, c]];
        let m = to_mesh(&prism(&outline, 0.0, 4.0));
        let (g, w) = measured(&m, &line(&m, &rim(&outline, 4.0)), 0.5, &[]);
        // The lines of the long edges would meet on that of the short one at the first of these widths.
        let there = 0.1 / (2.0 / tan(67.5 * DEG)) - CLEAR_FT;
        assert!(all(&w[4..], there), "{:?} for {there}", w[4]);
        assert!(near(at(&w[0], 0.0), there) && near(at(&w[0], 2.5), 0.5) && near(at(&w[3], 6.0 - c), there), "{w:?}");
        assert!(all(&w[1..3], 0.5));
        assert_eq!(g.links.len(), 5);
    }

    /// The corners of an outline with those between a and b that cut the side there into n pieces.
    fn in_pieces(outline: &[[f64; 2]], side: usize, n: u32) -> Vec<[f64; 2]> {
        let (a, b) = (outline[side], outline[(side + 1) % outline.len()]);
        let mut out = outline.to_vec();
        let between = (1..n).map(|i| f64::from(i) / f64::from(n)).map(|f| [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f]);
        out.splice(side + 1..side + 1, between);
        out
    }

    #[test]
    fn an_edge_in_pieces_is_as_wide_as_a_whole_one() {
        let square = [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]];
        let narrowing = [[0.0, 0.0], [10.0, 0.0], [10.0, 0.2], [0.0, 2.0]];
        // Pieces far shorter than the strip is wide; past the corner the lines cross on the fifth of them.
        for (outline, width) in [(square, 0.5), (square, 3.0), (narrowing, 0.5)] {
            let whole = to_mesh(&prism(&outline, 0.0, 4.0));
            let one = &measured(&whole, &line(&whole, &rim(&outline, 4.0)), width, &[]).1[0];
            let cut = in_pieces(&outline, 0, 40);
            let m = to_mesh(&prism(&cut, 0.0, 4.0));
            let w = measured(&m, &line(&m, &rim(&cut, 4.0)), width, &[]).1;
            let long = outline[1][0] / 40.0;
            for (i, l) in w[..40].iter().enumerate() {
                let from = long * i as f64;
                // Beside a slanting edge the width goes down in steps, from place to place, and these lie elsewhere.
                let slack = if outline == narrowing { 0.1 } else { 0.02 } * width;
                assert!([0.0, 0.5, 1.0].iter().all(|f| (at(l, f * long) - at(one, from + f * long)).abs() < slack), "{width}, piece {i}: {l:?} for {one:?}");
            }
            assert!(w[..40].windows(2).all(|p| p[0][p[0].len() - 1].ft == p[1][0].ft), "{w:?}");
            assert!(width != 0.5 || outline != square || w.iter().all(|l| l.len() == 2), "{w:?}");
        }
    }

    #[test]
    fn a_bow_holds_a_strip_up_to_its_radius() {
        // A corner rounded by 0.3 ft in steps of 6 degrees.
        let step = |i: u32, r: f64, c: [f64; 2]| [c[0] + r * cos(f64::from(i) * 6.0 * DEG), c[1] + r * sin(f64::from(i) * 6.0 * DEG)];
        let mut outline = vec![[0.0, 0.0], [6.0, 0.0]];
        outline.extend((0..=15).map(|i| step(i, 0.3, [5.7, 5.7])));
        outline.push([0.0, 6.0]);
        let m = to_mesh(&prism(&outline, 0.0, 4.0));
        let w = measured(&m, &line(&m, &rim(&outline, 4.0)), 0.5, &[]).1;
        let there = 0.3 * cos(3.0 * DEG) - CLEAR_FT;
        // Its first and last pieces have half as much of a turn at one end and hold more: there it widens already.
        assert!(all(&w[4..15], there) && span(&w[2..17]).1 < there + 0.01, "{:?} for {there}", span(&w[2..17]));
        assert!([0.0, 4.8].iter().all(|x| near(at(&w[1], *x), 0.5)) && near(at(&w[17], 0.9), 0.5), "{:?} and {:?}", w[1], w[17]);
        // A round post, whose rim is one edge that leads back to itself and faces itself.
        let round: Vec<[f64; 2]> = (0..60).map(|i| step(i, 0.3, [0.0; 2])).collect();
        let m = to_mesh(&prism(&round, 0.0, 4.0));
        let w = measured(&m, &line(&m, &rim(&round, 4.0)), 0.5, &[]).1;
        assert!(all(&w, there), "{:?} for {there}", span(&w));
    }

    #[test]
    fn lines_round_an_inner_corner_cross_in_the_face() {
        // A slanted side runs past the inner corner at (6, 5), 0.707 ft away; square to each of the two edges it is 1 ft.
        let outline = [[10.0, 0.0], [10.0, 5.0], [6.0, 5.0], [6.0, 9.0], [1.0, 9.0]];
        let m = to_mesh(&prism(&outline, 0.0, 4.0));
        let w = measured(&m, &line(&m, &[[10.0, 5.0, 4.0], [6.0, 5.0, 4.0], [6.0, 9.0, 4.0]]), 0.9, &[]).1;
        let there = (0.5_f64.sqrt() - CLEAR_FT) / 2.0_f64.sqrt();
        assert!(near(at(&w[0], 4.0), there) && near(at(&w[1], 0.0), there), "{w:?} for {there}");
        assert!(near(at(&w[0], 2.3), 0.9) && near(at(&w[1], 1.7), 0.9) && w.iter().all(|l| l.len() == 3), "{w:?}");
    }

    #[test]
    fn a_window_beside_an_edge_narrows_it_there_alone() {
        let (m, picked) = case("cut_beside_edge");
        let l = &measured(&m, &picked, 0.5, &[]).1[0];
        for x in (0..=160).map(|i| f64::from(i) / 20.0) {
            let room = if (3.0..=5.0).contains(&x) { 0.25 - CLEAR_FT } else { 0.25 - CLEAR_FT + 0.25 * (3.0 - x).max(x - 5.0) };
            assert!(at(l, x) <= room.min(0.5) + 0.004, "{x}: {l:?}");
        }
        assert!(near(at(l, 4.0), 0.2375) && [0.0, 1.5, 6.5, 8.0].iter().all(|x| near(at(l, *x), 0.5)), "{l:?}");
    }

    #[test]
    fn a_strip_with_no_room_begins_again_after_the_spot() {
        let m = to_mesh(&windowed([8.0, 4.0, 1.0], [3.0, 0.02], [5.0, 1.5]));
        let l = &measured(&m, &line(&m, &[[0.0, 0.0, 1.0], [8.0, 0.0, 1.0]]), 0.5, &[]).1[0];
        assert!([3.0, 4.0, 5.0].iter().all(|x| at(l, *x) == 0.0), "{l:?}");
        assert!([0.0, 1.0, 7.0, 8.0].iter().all(|x| near(at(l, *x), 0.5)) && at(l, 2.8) > 0.0 && at(l, 5.2) > 0.0, "{l:?}");
        assert!(l.iter().all(|w| (w.ft == 0.0) == (w.segments == 0)), "{l:?}");
        // A plate too thin for the least width has none at all.
        let m = to_mesh(&solid(&block([0.0; 3], [4.0, 3.0, 0.018])));
        let w = measured(&m, &line(&m, &[[0.0, 0.0, 0.018], [4.0, 0.0, 0.018]]), 0.5, &[]).1;
        assert!(w[0].iter().all(|x| x.ft == 0.0 && x.segments == 0) && w[0].len() == 2, "{w:?}");
    }

    #[test]
    fn a_known_tight_place_narrows_the_strip_round_it() {
        let (m, picked) = case("box_all");
        let p = [2.2, 0.0, 4.0];
        // On the edge, and on the strip's line in the top beside it.
        for off in [0.0, 0.4] {
            let (g, w) = measured(&m, &picked, 0.5, &[Tight { p: [p[0], off, p[2]], ft: 0.2 }]);
            for (l, w) in g.links.iter().zip(&w) {
                let [a, b] = l.ends.map(|v| m.pos[v as usize]);
                let x = distance(&a, &p);
                if near(x + distance(&p, &b), 4.0) {
                    assert!(near(at(w, x), 0.2) && near(at(w, x + 0.4), 0.3) && near(at(w, x - 0.4), 0.3), "{off}: {w:?}");
                    assert!(near(at(w, 0.0), 0.5) && near(at(w, 4.0), 0.5), "{off}: {w:?}");
                } else {
                    assert!(all(std::slice::from_ref(w), 0.5), "{off}: {w:?}");
                }
            }
        }
        // At a corner, every edge that ends there, and none that doesn't.
        let (g, w) = measured(&m, &picked, 0.5, &[Tight { p: [0.0; 3], ft: 0.2 }]);
        for (l, w) in g.links.iter().zip(&w) {
            let end = l.ends.iter().position(|v| *v == id(&m, [0.0; 3]));
            let there = end.map(|e| at(w, 4.0 * e as f64));
            assert!(there.map_or(all(std::slice::from_ref(w), 0.5), |ft| near(ft, 0.2)), "{w:?}");
        }
        // No room at all: the strip runs out to a point there, and begins again.
        let (m, picked) = case("box_one");
        let l = &measured(&m, &picked, 0.5, &[Tight { p: [2.0, 0.0, 4.0], ft: 0.0 }]).1[0];
        assert!(at(l, 2.0) == 0.0 && l.iter().filter(|x| x.segments == 0).count() == 1, "{l:?}");
        assert!([0.0, 4.0].iter().all(|x| near(at(l, *x), 0.5)) && near(at(l, 1.0), 0.25), "{l:?}");
    }

    #[test]
    fn the_order_in_which_edges_are_picked_changes_nothing() {
        for (name, faces, sel, width) in corners20() {
            let m = to_mesh(&faces);
            let picked = select_edges(&m, &sel, "test").unwrap();
            let turned: Vec<[u32; 2]> = picked.iter().rev().enumerate().map(|(i, [a, b])| if i % 2 == 0 { [*b, *a] } else { [*a, *b] }).collect();
            for wide in [width, 3.0 * width] {
                let ((g, w), (h, x)) = (measured(&m, &picked, wide, &[]), measured(&m, &turned, wide, &[]));
                for (i, l) in g.links.iter().enumerate() {
                    let j = h.links.iter().position(|k| l.ends.iter().all(|v| k.ends.contains(v))).unwrap();
                    let long = distance(&m.pos[l.ends[0] as usize], &m.pos[l.ends[1] as usize]);
                    for k in 0..=12 {
                        let s = long * f64::from(k) / 12.0;
                        let (a, b) = (at(&w[i], s), at(&x[j], if h.links[j].ends == l.ends { s } else { long - s }));
                        assert!((a - b).abs() < 0.02 * wide, "{name} at {wide}, link {i}, {s}: {a} and {b}");
                    }
                }
            }
        }
    }

    #[test]
    fn where_walks_are_left_out_they_would_come_to_nothing() {
        let mut left_out = 0;
        for (name, faces, sel, width) in corners20() {
            let m = to_mesh(&faces);
            let around = Around::of(&m);
            let g = graph_of(&m, &around, &select_edges(&m, &sel, "test").unwrap());
            for wide in [0.3 * width, width, 3.0 * width] {
                let quick = Rooms::of(&m, &around, &g, wide);
                let mut slow = Rooms::of(&m, &around, &g, wide);
                slow.beside.iter_mut().flatten().for_each(|b| b.clear = [1.0, 0.0]);
                for (l, side) in (0..g.links.len()).flat_map(|l| [(l, 0), (l, 1)]) {
                    let [lo, hi] = quick.beside[l][side].clear;
                    // Where it begins and ends, and between.
                    for f in [1e-6, 0.03, 0.5, 0.97, 1.0 - 1e-6].into_iter().filter(|_| lo < hi) {
                        let (edge, x) = quick.on_edge(l, lo + f * (hi - lo));
                        let turned = quick.edges[edge].pieces[quick.of_link[l].1].turned;
                        let wall = slow.look(edge, if turned { 1 - side } else { side }, x);
                        assert!(wall.is_none(), "{name} at {wide}, link {l} side {side}, {f} of {lo} to {hi}: {}", wall.unwrap().gone);
                        left_out += 1;
                    }
                }
            }
        }
        assert!(left_out > 1000, "{left_out}");
    }

    // Whether the strips have the room they take is judged in room_cases.rs.
    #[test]
    fn every_list_is_whole_and_all_at_a_corner_have_one_width() {
        for (name, faces, sel, width) in corners20() {
            let m = to_mesh(&faces);
            let around = Around::of(&m);
            let g = graph_of(&m, &around, &select_edges(&m, &sel, "test").unwrap());
            for wide in [0.3 * width, width, 3.0 * width] {
                let w = widths(&m, &around, &g, &asked(wide), &[]);
                assert_eq!(w.len(), g.links.len(), "{name}");
                let rooms = Rooms::of(&m, &around, &g, wide);
                for (i, l) in w.iter().enumerate() {
                    let long = rooms.long[i];
                    assert!(l.len() > 1 && l[0].at == 0.0 && l[l.len() - 1].at == long, "{name}: {l:?}");
                    assert!(l.iter().all(|x| (0.0..=wide).contains(&x.ft) && (x.ft == 0.0) == (x.segments == 0)), "{name}: {l:?}");
                    assert!(l.windows(2).all(|p| p[0].at < p[1].at), "{name}: {l:?}");
                    for end in 0..2 {
                        let (n, ft) = (&g.nodes[g.at[i][end]], l[end * (l.len() - 1)].ft);
                        assert!(n.kind != NodeKind::Stop || ft == 0.0, "{name}: {l:?}");
                        // One width for all that meet at a corner.
                        for k in &n.links {
                            let there = &w[*k][usize::from(g.links[*k].ends[1] == n.v) * (w[*k].len() - 1)];
                            assert_eq!(there.ft, ft, "{name}: {l:?} and {:?}", w[*k]);
                        }
                    }
                }
            }
        }
    }
}
