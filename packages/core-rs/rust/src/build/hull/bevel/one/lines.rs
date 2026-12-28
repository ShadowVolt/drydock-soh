// SPDX-License-Identifier: MIT
//! Draws the two lines of a bevel beside each of its edges, cuts the surface along all of them in one go and takes out the band
//! between them. What is left is the trimmed mesh; the strips and the corners fill it again. Nothing here is ported from the game.
//! Units are feet, angles are in degrees.
//!
//! **Along an edge** a line lies as far from it as the strip is wide there, measured over the surface square to the edge. It is drawn
//! through sections: where the width bends, where two pieces of an edge join, where the face beside it changes its look, and where the
//! surface bends so far that a strip straight on would leave it. Between two sections it runs in the plane through its two places
//! there that stands square to the surface.
//!
//! **Round a corner** it goes from edge to edge to the left, as in the graph. Between two picked edges on one face their lines cross in one
//! place, as far from both. Where a sharp plain edge lies between them each ends on the first such edge that it comes to (`parting`): a
//! strip whose line went on over that edge would stand on end there, or fold. Are the two places on it near each other, they are one, and
//! the strips meet in it; else a line goes from the one to the other, and the corner is closed. Where a line would come to that edge only
//! past the corner and far out, or two lines never meet, it ends beside the corner. The outline goes straight on from there, or over the
//! corner itself where that lies between: a detour round it, out into a flat face, would only be filled with more of that face. Where one edge ends alone, its two lines run up to the
//! plain edges beside it. One face across from there takes the section's curve into its outline, or grows by it where it stands round
//! the edge. Over several the line goes on in the plane square to the strip, and the corner is closed. Where a line comes to no such
//! edge, the outline goes back to the corner of the mesh itself, which stays: that always closes.
//!
//! The cut is the knife's (knife/ready.rs). It takes a line through a corner of the mesh only within SNAP_FT, less for a narrow strip.

use crate::build::hull::arc::arc_section;
use crate::build::hull::bevel::common::{FlatFace, DEG, flat_faces_of};
use crate::build::hull::bevel::one::graph::{Crease, Graph, Node, NodeKind, Sector, GENTLE_DEG};
use crate::build::hull::bevel::one::room::{joint, Width};
use crate::build::hull::faces::same_attr;
use crate::build::hull::kernel::{HullMesh, NO_GROUP, SNAP_FT};
use crate::build::hull::knife::ready::{every, take_out, Grown, Halt, Ready, ReadyLine, ReadyOn, TakenOut};
use crate::build::hull::recut::same_picture;
use crate::build::hull::slice::SurfacePoint;
use crate::build::hull::surface_walk::{creased, key_of, on_segment, walk_on, Around, FanTri, WalkResult};
use crate::geometry::normals::SMOOTH_CREASE_DEG;
use crate::geometry::rasterise::FUZZ;
use crate::js::jsmath::{atan2, cos, sin, tan};
use crate::vec3::{add, add_scaled, cross, distance, distance2_to_segment, dot, length as len, lerp_weighted as lerp, mid, scale, sub, unit_recip_or_zero as unit, Vec3};
use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};

/// A line that comes to an edge at more than this angle meets it too far out, if at all: over four widths from the corner.
pub(crate) const FAR_DEG: f64 = 165.0;
/// Between two strips a line goes on to a sharp plain edge at up to this angle, which it meets about a width past the corner.
const PLAIN_DEG: f64 = 140.0;
/// Two lines come to one plain edge in one place where the further off of theirs is no more than this many times as far as the other: up to
/// the first of these in the nearer, so that no strip is wider than it is to be, and else between the two.
const ONE_PLACE: [f64; 2] = [1.45, 4.0];
/// How fast such a line comes to its own width again, in feet a foot: as a width changes (room.rs).
const FLARE: f64 = 0.25;
/// A line round a corner runs straight on from place to place, but over the corner itself where the two lie further round than this: straight
/// on it would pass close by it, or on its other side.
const OVER_CORNER_DEG: f64 = 150.0;
/// It has no place of its own on an edge that bends little and lies nearer than this to where it begins or ends.
const BY_DEG: f64 = 10.0;
/// Two sides of a face this near to a straight line leave no corner to cut off or to fill.
const STRAIGHT_DEG: f64 = 5.0;
/// Where two pieces of an edge join, the line bends on an edge of the mesh that leads away from there within this angle of its place.
const BESIDE_DEG: f64 = 15.0;
/// How far the plane at an edge's end may cut the tip off along another edge there, in widths.
const TIP_WIDTHS: [f64; 2] = [0.25, 4.0];
/// Sections stay this far apart, and from the places where lines cross: as far as a line stays from what stops it (room.rs).
const APART_FT: f64 = 0.0125;
/// The same for sections that nothing but the surface asks for, as a share of the width.
const APART_SHARE: f64 = 0.1;
/// A line that strays further than this from straight between two sections gets another: half of what Drydock calls a sliver.
const BENT_FT: f64 = SNAP_FT / 2.0;
/// A corner or an edge of the mesh takes a line over within this share of the width, or SNAP_FT if that is less.
const PULL_SHARE: f64 = 0.25;
/// Places this near an edge of the mesh, or ends of an edge, are on it.
const ON_FT: f64 = 1e-6;
/// How often a stretch of a line that can't be drawn straight on is halved.
const HALVED: u32 = 5;

/// A section of a strip: its two points in the trimmed mesh, `ids[0]` on the link's left (`Link::sides[0]`) and `ids[1]` on its right;
/// for each the unit direction, square to the edge, that leads over the surface from the line toward the edge, so into the strip; its
/// width and its segments. Both points are one where the strip runs out, with a width of 0 and no segments.
#[derive(Clone, Debug)]
pub(crate) struct Section {
    pub ids: [u32; 2],
    pub dirs: [Vec3; 2],
    pub ft: f64,
    pub segments: u32,
}

/// A side of a corner's outline: its first point, and the link and end whose section it is, None for a line over the surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Side {
    pub id: u32,
    pub strip: Option<(usize, usize)>,
}

/// The mesh without the band, and what is to fill it.
///
/// `mesh`: its points begin with those of the mesh before, under their old numbers, so the graph's hold in it. Its open edges are those
/// it had, less what of them was in the band, and the band's border. Points that nothing uses any more stay in the list.
///
/// `strips`: for each link its stretches, more than one where the strip runs out and begins again, each a list of sections from
/// `ends[0]` toward `ends[1]`. There is one wherever the width bends or the segments change, wherever the face on either side changes
/// its paint, picture or trailer, both its points at the same place along the edge, wherever a line bends more than BENT_FT, and where two
/// pieces of an edge join. On the way from one to the next a line may have more points, where it crosses an edge of the mesh: they are
/// the open edges between the two. Two links that go on in each other in one section both have it, swapped where they run against each
/// other. That is so at a joint, and at a `Turn` that needs no closing; there both have the lower of their two counts of segments. A
/// joint nearer to the strip's end than a tenth of its width has no section.
///
/// A corner's lines may cross past the first link of an edge in pieces. The links before that have no stretch, and the strip's end is
/// with the link that has its last section.
///
/// `outlines`: the nodes to close, each by its number with its outline, going round to the left: counterclockwise seen from outside.
/// A node that isn't in it needs no closing, whatever its kind: no strip comes to it, or two strips end in one section there, or a face
/// across has taken the section's curve. In the last case the open edges from `ids[0]` to `ids[1]` are the curve, with a point for
/// every segment, and more where it crosses a gentle edge. At a `Rim` nothing lies between the two.
pub(crate) struct Trimmed {
    pub mesh: HullMesh,
    pub strips: Vec<Vec<Vec<Section>>>,
    pub outlines: Vec<(usize, Vec<Side>)>,
}

/// Cuts the lines of strips as wide as `w` says into `m` and takes out the band between them. The refusal names the places where the
/// lines can't be drawn, or one where they can't be cut in. As a rule a narrower strip there is the way out.
pub(crate) fn trim(m: &HullMesh, around: &Around, g: &Graph, w: &[Vec<Width>], what: &str) -> Result<Trimmed, Vec<Vec3>> {
    trimmed(m, around, g, w, what).map_err(|l| {
        l.iter().map(|h| h.at).collect()
    })
}

/// `trim`, which says why where it can't.
fn trimmed(m: &HullMesh, around: &Around, g: &Graph, w: &[Vec<Width>], what: &str) -> Result<Trimmed, Vec<Halt>> {
    let mut l = Lines { m, around, g, w, chains: chains_of(m, g, w), rounds: vec![], picked: HashMap::new(), flat: OnceCell::new() };
    l.picked = g.links.iter().enumerate().map(|(i, x)| (key_of(x.ends[0], x.ends[1]), i)).collect();
    l.rounds = every((0..g.nodes.len()).map(|n| l.round(n, what)))?;
    l.cut(what)
}

/// A place on the surface.
#[derive(Clone, Copy, Debug)]
struct Spot {
    at: Vec3,
    on: ReadyOn,
}

/// A line's place at a section, and the way from there to the edge.
#[derive(Clone, Copy)]
struct Foot {
    spot: Spot,
    dir: Vec3,
}

/// Where a way over the surface came to: the place, the unit direction there, and the way the surface faces; and the edge of the mesh it
/// went along, if it did: that may be a sharp one, with a face on each side.
struct Reach {
    spot: Spot,
    way: Vec3,
    up: Vec3,
    edge: Option<[u32; 2]>,
}

/// An edge of the part: a link, or several that go straight on in each other, which have one strip. It runs the way of the link of the
/// lowest number.
struct Chain {
    pieces: Vec<Piece>,
    long: f64,
    /// It leads back to itself.
    ring: bool,
    /// All its widths, by the feet from where it begins.
    widths: Vec<Width>,
}

struct Piece {
    link: usize,
    /// The link runs the other way.
    turned: bool,
    from: f64,
    long: f64,
}

impl Chain {
    /// The piece at a place, and how far into it that is. Past the end of a ring it begins again.
    fn at(&self, x: f64) -> (usize, f64) {
        let x = if self.ring && x > self.long { x - self.long } else { x };
        let k = self.pieces.partition_point(|p| p.from <= x).max(1) - 1;
        (k, (x - self.pieces[k].from).clamp(0.0, self.pieces[k].long))
    }

    /// The joint at a place, by the piece that begins there.
    fn joint_at(&self, x: f64) -> Option<usize> {
        let (k, y) = self.at(x);
        let n = self.pieces.len();
        if y <= ON_FT && (k > 0 || self.ring) {
            return Some(k);
        }
        (self.pieces[k].long - y <= ON_FT && (k + 1 < n || self.ring)).then_some((k + 1) % n)
    }

    /// The width at a place, and the segments a section there can have.
    fn width(&self, x: f64) -> (f64, u32) {
        let x = if self.ring && x > self.long { x - self.long } else { x };
        let k = self.widths.partition_point(|w| w.at < x).clamp(1, self.widths.len() - 1);
        let (a, b) = (&self.widths[k - 1], &self.widths[k]);
        for w in [a, b] {
            if (w.at - x).abs() <= ON_FT {
                return (w.ft, w.segments);
            }
        }
        let segments = [a, b].iter().map(|w| w.segments).filter(|n| *n > 0).min().unwrap_or(0);
        (a.ft + (b.ft - a.ft) * ((x - a.at) / (b.at - a.at)).clamp(0.0, 1.0), segments)
    }

    /// Where it has a strip, from where to where. One that runs on over a ring's beginning ends past its length.
    fn stretches(&self) -> Vec<[f64; 2]> {
        let mut out: Vec<[f64; 2]> = vec![];
        for p in self.widths.windows(2).filter(|p| p[0].ft > 0.0 || p[1].ft > 0.0) {
            match out.last_mut() {
                Some(l) if l[1] == p[0].at && p[0].ft > 0.0 => l[1] = p[1].at,
                _ => out.push([p[0].at, p[1].at]),
            }
        }
        let last = self.widths[self.widths.len() - 1];
        if self.ring && out.len() > 1 && self.widths[0].ft > 0.0 && out[out.len() - 1][1] == last.at {
            let first = out.remove(0);
            let n = out.len();
            out[n - 1][1] = self.long + first[1];
        }
        out
    }
}

/// The link that goes on where this one ends, with its end there; None at the end of an edge.
fn next(g: &Graph, l: usize, end: usize) -> Option<(usize, usize)> {
    let n = &g.nodes[g.at[l][end]];
    let o = *n.links.iter().find(|o| **o != l).filter(|_| joint(n))?;
    Some((o, end_at(g, o, n.v)))
}

/// Which end of a link a corner is.
fn end_at(g: &Graph, l: usize, v: u32) -> usize {
    usize::from(g.links[l].ends[1] == v)
}

fn chains_of(m: &HullMesh, g: &Graph, w: &[Vec<Width>]) -> Vec<Chain> {
    let mut had = vec![false; g.links.len()];
    let mut out = vec![];
    for l in 0..g.links.len() {
        if had[l] {
            continue;
        }
        // Back to where it begins; a ring begins where its first link does.
        let (mut first, mut end) = (l, 0);
        while let Some((o, there)) = next(g, first, end).filter(|x| x.0 != l) {
            (first, end) = (o, 1 - there);
        }
        let ring = next(g, first, end).is_some();
        if ring {
            (first, end) = (l, 0);
        }
        let mut c = Chain { pieces: vec![], long: 0.0, ring, widths: vec![] };
        let mut at = Some((first, end));
        while let Some((l, end)) = at.filter(|x| c.pieces.is_empty() || x.0 != first) {
            had[l] = true;
            let [a, b] = g.links[l].ends.map(|v| m.pos[v as usize]);
            c.add(Piece { link: l, turned: end == 1, from: c.long, long: distance(&a, &b) }, &w[l]);
            at = next(g, l, 1 - end);
        }
        out.push(c);
    }
    out
}

impl Chain {
    fn add(&mut self, p: Piece, w: &[Width]) {
        let place = |w: &Width| Width { at: p.from + if p.turned { p.long - w.at } else { w.at }, ..*w };
        let mut l: Vec<Width> = w.iter().map(place).collect();
        if p.turned {
            l.reverse();
        }
        // Where two pieces join both say the same.
        if let (Some(a), Some(b)) = (self.widths.last_mut(), l.first()) {
            (a.ft, a.segments) = if a.ft <= 0.0 || b.ft <= 0.0 { (0.0, 0) } else { (a.ft.min(b.ft), a.segments.min(b.segments)) };
            l.remove(0);
        }
        self.widths.append(&mut l);
        self.long += p.long;
        self.pieces.push(p);
    }
}

/// The triangles from one edge at a corner round to another, in order to the left, each with the angle at which it begins.
struct Fan {
    v: u32,
    tris: Vec<(FanTri, f64)>,
    angle: f64,
}

/// What becomes of a sector: the place the line on the left of its first link comes to at the corner, that on the right of its last, and
/// the way from the one to the other, a single place where they meet.
struct Turn {
    /// By link: how far along it from the corner, less than 0 past it, and the way to the edge.
    from: Option<(f64, Vec3)>,
    to: Option<(f64, Vec3)>,
    path: Vec<Spot>,
    how: How,
    /// How long the lines take from their places to run as far off their edges as the strips are wide, for a width of 1.
    flare: f64,
}

/// How two lines end round a corner with sharp plain edges between them: for each the angle from its link at which its place lies there,
/// how far off the corner that is for a width of 1, and whether it is on the plain edge next to it. If not, it is beside the corner.
pub(crate) struct Parting {
    pub deg: [f64; 2],
    pub far: [f64; 2],
    pub on: [bool; 2],
}

impl Parting {
    /// How long a line takes from its place on a plain edge to be as far off its own link as the strip is wide, for a width of 1. Beside a
    /// plain edge that leads away at a sharp angle it widens half as fast as that at the most, and so stays clear of it.
    pub(crate) fn flare(&self, k: usize) -> f64 {
        let off = 1.0 - self.far[k] * sin(self.deg[k] * DEG);
        let beside = if off > 0.0 && self.deg[k] < 45.0 { tan(self.deg[k] * DEG) / 2.0 } else { FLARE };
        if self.on[k] { off.abs() / beside.min(FLARE) } else { 0.0 }
    }
}

/// `next`: at what angle from each link the first sharp plain edge lies on its side; `one`: whether that is the same edge.
pub(crate) fn parting(next: [Option<f64>; 2], one: bool) -> Parting {
    let on = next.map(|deg| deg.is_some_and(|deg| deg < PLAIN_DEG));
    let deg = [0, 1].map(|k| next[k].filter(|_| on[k]).unwrap_or(90.0));
    let mut far = deg.map(|deg| 1.0 / sin(deg * DEG));
    let (near, beyond) = (far[0].min(far[1]), far[0].max(far[1]) / far[0].min(far[1]));
    if one && on == [true; 2] && beyond <= ONE_PLACE[1] {
        far = [if beyond <= ONE_PLACE[0] { near } else { near * beyond.sqrt() }; 2];
    }
    Parting { deg, far, on }
}

enum How {
    /// Straight from place to place.
    Lines,
    /// A section's curve on the face across, which it leaves over this triangle, seen along the link.
    Curve { along: Vec3, over: u32 },
    /// The face of this triangle grows by the curve.
    Grows { over: u32 },
}

/// What becomes of a node: its strips' width and segments there, and its sectors.
struct Round {
    ft: f64,
    segments: u32,
    turns: Vec<Turn>,
    /// It has an outline to close.
    open: bool,
}

/// A place of a strip where one of its lines, or both, have a place: a section where it is both.
struct Post {
    at: f64,
    ft: f64,
    segments: u32,
    feet: [Option<Foot>; 2],
}

/// Where a line crosses an edge of the mesh, from one triangle into the other.
struct Cross {
    spot: Spot,
    tris: [u32; 2],
}

/// A step of a line drawn over the surface: the edges it crosses and the triangles it goes over, one more than those.
struct Leg {
    crosses: Vec<Cross>,
    over: Vec<u32>,
}

/// A line's way from one post to the next: legs, and between two of them a place it was led through, with its place along the edge.
struct Run {
    legs: Vec<Leg>,
    through: Vec<(f64, Spot)>,
}

/// How far along a chain the two lines of a stretch come at its beginning and its end.
struct Reached {
    from: [f64; 2],
    to: [f64; 2],
}

/// The end of a stretch.
struct Tail {
    post: Post,
    at: [f64; 2],
    /// How long the strip takes from there to have its own width.
    flares: f64,
}

/// A place on one line where a section is wanted.
struct Wanted {
    at: f64,
    side: usize,
    spot: Spot,
}

/// A plain edge followed from a corner for some way: the place, the corners passed, the way it goes there, and the edge of the mesh.
struct Followed {
    spot: Spot,
    passed: Vec<u32>,
    way: Vec3,
    edge: [u32; 2],
}

/// Which edges go on in each other.
#[derive(Clone, Copy)]
enum Along {
    /// Those where the surface ends.
    Rim,
    /// Those that bend more than so many degrees.
    Bend(f64),
}

/// One line's end at a corner where no other picked edge comes to meet it.
struct End {
    /// From there to the corner of the mesh.
    path: Vec<Spot>,
    at: (f64, Vec3),
    /// The edge it ends on, away from the corner; None where it ends beside the corner in the face.
    on: Option<[u32; 2]>,
}

/// A line to cut in: a strip's by chain and posts, for the sections it makes.
struct Strip {
    chain: usize,
    posts: Vec<Post>,
    /// Its left line and its right one among all lines.
    lines: [usize; 2],
}

struct Lines<'a> {
    m: &'a HullMesh,
    around: &'a Around,
    g: &'a Graph,
    w: &'a [Vec<Width>],
    chains: Vec<Chain>,
    /// By node; None where no strip ends.
    rounds: Vec<Option<Round>>,
    picked: HashMap<(u32, u32), usize>,
    flat: OnceCell<HashMap<u32, FlatFace>>,
}

/// The angle between two directions, in degrees.
fn angle_deg(a: &Vec3, b: &Vec3) -> f64 {
    atan2(len(&cross(a, b)), dot(a, b)) / DEG
}

/// Whether a triangle runs along a side from a to b, so that it lies on the right of the two.
fn runs(v: &[u32; 3], a: u32, b: u32) -> bool {
    (0..3).any(|k| v[k] == a && v[(k + 1) % 3] == b)
}

/// How near a line of a strip so wide lets itself be pulled.
fn pull(ft: f64) -> f64 {
    if ft > 0.0 { (PULL_SHARE * ft).min(SNAP_FT) } else { SNAP_FT }
}

/// The way from a line's place to its edge, square to the edge, by the direction `way` in which the place lies from the corner and the
/// angle between that and the edge. `left`: whether the place is on the edge's left, looking out from the corner.
fn toward(deg: f64, way: &Vec3, up: &Vec3, left: bool) -> Vec3 {
    let aside = scale(&cross(up, way), if left { cos(deg * DEG) } else { -cos(deg * DEG) });
    unit(&scale(&add(&scale(way, sin(deg * DEG)), &aside), -1.0))
}

impl Lines<'_> {
    fn pos(&self, v: u32) -> Vec3 {
        self.m.pos[v as usize]
    }

    fn corners(&self, t: u32) -> [Vec3; 3] {
        self.m.tris[t as usize].v.map(|v| self.pos(v))
    }

    /// The way a triangle faces, 0 for one without area.
    fn facing(&self, t: u32) -> Vec3 {
        let [a, b, c] = self.corners(t);
        unit(&cross(&sub(&c, &a), &sub(&b, &a)))
    }

    /// How far the two triangles at an edge bend; None for an edge that isn't between two.
    fn bend(&self, a: u32, b: u32) -> Option<f64> {
        match self.around.on(key_of(a, b)) {
            [t, u] => Some(angle_deg(&self.facing(*t), &self.facing(*u))),
            _ => None,
        }
    }

    fn halt<T>(&self, v: u32, why: &str) -> Result<T, Halt> {
        Err(Halt::new(self.pos(v), why))
    }

    // -------------------------------------------------------------- places

    /// The place on an edge `far` ft from its first corner.
    fn on_edge(&self, a: u32, b: u32, far: f64) -> Spot {
        let (p, q) = (self.pos(a), self.pos(b));
        let long = distance(&p, &q);
        if far <= FUZZ {
            return Spot { at: p, on: ReadyOn::Point(a) };
        }
        if long - far <= FUZZ {
            return Spot { at: q, on: ReadyOn::Point(b) };
        }
        Spot { at: lerp(&p, &q, far / long), on: ReadyOn::Edge([a, b], far / long) }
    }

    /// The place of a point that lies on a triangle: on a corner or a side of it where it is as near as that.
    fn on_tri(&self, t: u32, p: &Vec3) -> Spot {
        let v = self.m.tris[t as usize].v;
        if let Some(c) = v.iter().find(|c| distance(&self.pos(**c), p) <= FUZZ) {
            return Spot { at: self.pos(*c), on: ReadyOn::Point(*c) };
        }
        for [a, b] in [[v[0], v[1]], [v[1], v[2]], [v[2], v[0]]] {
            let q = on_segment(p, &self.pos(a), &self.pos(b));
            if distance(&q, p) <= FUZZ {
                return self.on_edge(a, b, distance(&self.pos(a), &q));
            }
        }
        Spot { at: *p, on: ReadyOn::Tri(t) }
    }

    /// Straight on over the surface from a place on a triangle.
    fn walked(&self, from: &SurfacePoint, way: &Vec3, far: f64) -> Result<Reach, Halt> {
        let at = |s: &SurfacePoint| {
            let [a, b, c] = self.corners(s.tri);
            add(&add(&scale(&a, s.w[0]), &scale(&b, s.w[1])), &scale(&c, s.w[2]))
        };
        match walk_on(self.m, self.around, from, way, far) {
            Ok(WalkResult::WalkEnd { at: end, dir, .. }) => Ok(Reach { spot: self.on_tri(end.tri, &at(&end)), way: dir, up: self.facing(end.tri), edge: None }),
            Ok(WalkResult::WalkStop { where_, .. }) => Err(Halt::new(where_, "the surface beside an edge doesn't go on far enough")),
            Err(e) => Err(Halt::new(at(from), e.message)),
        }
    }

    /// The unit way into the face on one side of a link, square to it.
    fn into(&self, l: usize, side: usize) -> Vec3 {
        let link = &self.g.links[l];
        let [a, b] = link.ends.map(|v| self.pos(v));
        let third = self.m.tris[link.sides[side] as usize].v.into_iter().find(|v| !link.ends.contains(v)).unwrap_or(link.ends[0]);
        let (u, to) = (unit(&sub(&b, &a)), sub(&self.pos(third), &a));
        unit(&add_scaled(&to, &u, -dot(&to, &u)))
    }

    /// The place `ft` from a place along a chain, on one side of it.
    fn foot(&self, c: &Chain, x: f64, side: usize, ft: f64) -> Result<Foot, Halt> {
        if let Some(k) = c.joint_at(x) {
            return self.joint_foot(c, k, side, ft);
        }
        let (k, y) = c.at(x);
        let p = &c.pieces[k];
        let link = &self.g.links[p.link];
        let (y, side) = if p.turned { (p.long - y, 1 - side) } else { (y, side) };
        let (f, tri) = (y / p.long, link.sides[side]);
        let w = self.m.tris[tri as usize].v.map(|v| if v == link.ends[0] { 1.0 - f } else if v == link.ends[1] { f } else { 0.0 });
        let r = self.walked(&SurfacePoint { tri, w }, &self.into(p.link, side), ft)?;
        Ok(Foot { spot: r.spot, dir: scale(&r.way, -1.0) })
    }

    /// The place on one side of the joint where a piece begins, as far from it as from the piece before. The line bends there, so where
    /// an edge between two faces leads away close by, it bends on that.
    fn joint_foot(&self, c: &Chain, k: usize, side: usize, ft: f64) -> Result<Foot, Halt> {
        let p = &c.pieces[k];
        let node = &self.g.nodes[self.g.at[p.link][usize::from(p.turned)]];
        // Looking along the piece, what is on its left begins at it.
        let own = |s: &&Sector| (if side == 0 { s.from } else { s.to }) == Some(p.link);
        let Some(s) = node.sectors.iter().find(own) else { return self.halt(node.v, "two pieces of an edge don't join") };
        let fan = self.fan(node, s)?;
        let half = fan.angle / 2.0;
        let mut at = half;
        for f in fan.tris.windows(2) {
            let [t, u] = [&f[0], &f[1]].map(|f| &self.m.tris[f.0.tri as usize]);
            if (t.group == NO_GROUP || t.group != u.group) && (f[1].1 - half).abs() <= BESIDE_DEG && (at == half || (f[1].1 - half).abs() < (at - half).abs()) {
                at = f[1].1;
            }
        }
        let far = ft * (1.0 / sin(at * DEG) + 1.0 / sin((fan.angle - at) * DEG)) / 2.0;
        let r = self.out(&fan, at, far)?;
        Ok(Foot { spot: r.spot, dir: scale(&r.way, -1.0) })
    }

    /// The triangles of a sector.
    fn fan(&self, node: &Node, s: &Sector) -> Result<Fan, Halt> {
        let v = node.v;
        let fan_tri = |tri: u32| {
            let t = &self.m.tris[tri as usize].v;
            let k = t.iter().position(|x| *x == v).unwrap_or(0);
            FanTri { tri, x: t[(k + 1) % 3], y: t[(k + 2) % 3] }
        };
        let across = |t: u32, w: u32| match self.around.on(key_of(v, w)) {
            [a, b] => Some(if *a == t { *b } else { *a }),
            _ => None,
        };
        // The triangle on the left of a link, looking out from the corner, or on its right.
        let beside = |l: usize, right: usize| self.g.links[l].sides[right ^ end_at(self.g, l, v)];
        let most = self.around.round(v).len();
        let mut tris = vec![];
        if let Some(l) = s.from {
            let last = s.to.map(|o| self.g.links[o].ends[1 - end_at(self.g, o, v)]);
            let mut next = Some(beside(l, 0));
            while let Some(t) = next.filter(|_| tris.len() < most) {
                tris.push(fan_tri(t));
                let x = tris[tris.len() - 1].x;
                next = if Some(x) == last { None } else { across(t, x) };
            }
        } else if let Some(l) = s.to {
            let mut next = Some(beside(l, 1));
            while let Some(t) = next.filter(|_| tris.len() < most) {
                tris.push(fan_tri(t));
                next = across(t, tris[tris.len() - 1].y);
            }
            tris.reverse();
        }
        if tris.is_empty() {
            return self.halt(v, "nothing lies between two edges");
        }
        let p = self.pos(v);
        let mut angle = 0.0;
        let tris = tris.into_iter().map(|f| {
            let from = angle;
            angle += angle_deg(&sub(&self.pos(f.x), &p), &sub(&self.pos(f.y), &p));
            (f, from)
        }).collect();
        Ok(Fan { v, tris, angle })
    }

    /// Straight out from a fan's corner, `far` ft at an angle from where it begins.
    fn out(&self, fan: &Fan, deg: f64, far: f64) -> Result<Reach, Halt> {
        let k = fan.tris.partition_point(|x| x.1 <= deg).max(1) - 1;
        let (f, from) = fan.tris[k];
        let to = fan.tris.get(k + 1).map_or(fan.angle, |x| x.1);
        let (v, up) = (self.pos(fan.v), self.facing(f.tri));
        let slot = |w: u32| self.m.tris[f.tri as usize].v.iter().position(|x| *x == w).unwrap_or(0);
        let weights = |l: &[(u32, f64)]| {
            let mut w = [0.0; 3];
            l.iter().for_each(|(g, x)| w[slot(*g)] = *x);
            SurfacePoint { tri: f.tri, w }
        };
        let on = |off: f64| off < 1.0 && far * sin(off.max(0.0) * DEG) <= ON_FT;
        if let Some(w) = if on(deg - from) { Some(f.y) } else if on(to - deg) { Some(f.x) } else { None } {
            let e = sub(&self.pos(w), &v);
            let long = len(&e);
            if far <= long + FUZZ {
                return Ok(Reach { spot: self.on_edge(fan.v, w, far), way: unit(&e), up, edge: Some([fan.v, w]) });
            }
            // A sharp edge goes on in the next sharp one: the surface on either side of it leads elsewhere.
            if self.bend(fan.v, w).is_none_or(|x| x > SMOOTH_CREASE_DEG) {
                let f = self.follow(fan.v, w, far, Along::Bend(SMOOTH_CREASE_DEG))?;
                return Ok(Reach { spot: f.spot, way: f.way, up, edge: Some(f.edge) });
            }
            return self.walked(&weights(&[(fan.v, 0.5), (w, 0.5)]), &e, far - long / 2.0);
        }
        let (x, y) = (self.pos(f.x), self.pos(f.y));
        let ey = unit(&sub(&y, &v));
        let ex = unit(&cross(&up, &ey));
        let way = add(&scale(&ey, cos((deg - from) * DEG)), &scale(&ex, sin((deg - from) * DEG)));
        // Where it leaves this triangle.
        let side = sub(&x, &y);
        let square = cross(&up, &side);
        let there = dot(&sub(&y, &v), &square) / dot(&way, &square);
        if !(there > 0.0) {
            return self.halt(fan.v, "a face at a corner has no area");
        }
        if far <= there + FUZZ {
            return Ok(Reach { spot: self.on_tri(f.tri, &add_scaled(&v, &way, far)), way, up, edge: None });
        }
        let share = (dot(&sub(&add_scaled(&v, &way, there), &y), &side) / dot(&side, &side)).clamp(0.0, 1.0);
        self.walked(&weights(&[(fan.v, 0.5), (f.x, 0.5 * share), (f.y, 0.5 * (1.0 - share))]), &way, far - there / 2.0)
    }

    /// The place `far` ft along the plain edge from corner v that begins toward w. It goes on past w in the edge of its kind that runs
    /// on most nearly straight.
    fn follow(&self, v: u32, w: u32, far: f64, along: Along) -> Result<Followed, Halt> {
        let (mut a, mut b, mut left) = (v, w, far);
        let mut passed = vec![];
        loop {
            let e = sub(&self.pos(b), &self.pos(a));
            let long = len(&e);
            if left <= long + FUZZ {
                return Ok(Followed { spot: self.on_edge(a, b, left), passed, way: unit(&e), edge: [a, b] });
            }
            passed.push(b);
            left -= long;
            let goes = |c: &u32| match along {
                Along::Rim => self.around.on(key_of(b, *c)).len() == 1,
                Along::Bend(deg) => self.bend(b, *c).is_some_and(|x| x > deg),
            };
            let ends = self.around.round(b).iter().flat_map(|t| self.m.tris[*t as usize].v).filter(|c| *c != a && *c != b && goes(c));
            let turns = ends.map(|c| (angle_deg(&e, &sub(&self.pos(c), &self.pos(b))), c));
            match turns.min_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1))) {
                Some((turn, c)) if turn <= SMOOTH_CREASE_DEG && passed.len() < self.m.tris.len() => (a, b) = (b, c),
                _ => return self.halt(b, "the edge that a line runs up to ends too soon"),
            }
        }
    }

    // -------------------------------------------------------------- round a corner

    /// The width and the segments of a link's strip at a corner.
    fn width_at(&self, l: usize, v: u32) -> (f64, u32) {
        let w = &self.w[l];
        let x = w[end_at(self.g, l, v) * (w.len() - 1)];
        (x.ft, x.segments)
    }

    fn round(&self, n: usize, what: &str) -> Result<Option<Round>, Halt> {
        let node = &self.g.nodes[n];
        let (ft, segments) = node.links.iter().map(|l| self.width_at(*l, node.v)).fold((f64::INFINITY, u32::MAX), |(ft, n), x| (x.0.min(ft), x.1.min(n)));
        if node.kind == NodeKind::Stop || joint(node) || !(ft > 0.0) {
            return Ok(None);
        }
        let turns: Vec<Turn> = node.sectors.iter().map(|s| self.turn(node, s, ft, segments, what)).collect::<Result<_, _>>()?;
        let places: usize = turns.iter().map(|t| t.path.len()).sum();
        let open = places > 2 && turns.iter().all(|t| matches!(t.how, How::Lines));
        Ok(Some(Round { ft, segments, turns, open }))
    }

    fn turn(&self, node: &Node, s: &Sector, ft: f64, segments: u32, what: &str) -> Result<Turn, Halt> {
        let fan = self.fan(node, s)?;
        let lines = |from, to, path| Turn { from, to, path, how: How::Lines, flare: 0.0 };
        let sharp = s.creases.iter().any(|c| c.bend_deg > SMOOTH_CREASE_DEG);
        match (s.from, s.to) {
            (Some(a), Some(b)) if a == b => self.end_turn(node, s, &fan, a, ft, segments, what),
            (Some(_), Some(_)) if !sharp && fan.angle < 2.0 * FAR_DEG => {
                let half = fan.angle / 2.0;
                let far = ft / sin(half * DEG);
                let r = self.out(&fan, half, far)?;
                let at = far * cos(half * DEG);
                let [a, b] = [true, false].map(|left| match r.edge {
                    Some(e) => self.off_edge(e, half, &r.way, left),
                    None => toward(half, &r.way, &r.up, left),
                });
                Ok(lines(Some((at, a)), Some((at, b)), vec![r.spot]))
            }
            (Some(_), Some(_)) => {
                let (a, b, path, flare) = self.parted(s, &fan, ft)?;
                Ok(Turn { flare, ..lines(Some(a), Some(b), path) })
            }
            (from, _) => {
                // From an open edge to a link, or from a link to one.
                let left = from.is_some();
                let walls: Vec<&Crease> = s.creases.iter().filter(|c| c.bend_deg > SMOOTH_CREASE_DEG).collect();
                let wall = if left { walls.first() } else { walls.last() };
                let (last, first) = (&fan.tris[fan.tris.len() - 1].0, &fan.tris[0].0);
                let (deg, to, along) = match wall {
                    Some(c) => (if left { c.at_deg } else { fan.angle - c.at_deg }, c.to, Along::Bend(SMOOTH_CREASE_DEG)),
                    None => (fan.angle, if left { last.x } else { first.y }, Along::Rim),
                };
                let end = self.end(&fan, left, deg, to, along, ft)?;
                let mut path = if wall.is_none() && end.on.is_some() { end.path[..1].to_vec() } else { end.path };
                if left {
                    return Ok(lines(Some(end.at), None, path));
                }
                path.reverse();
                Ok(lines(None, Some(end.at), path))
            }
        }
    }

    /// Round a corner between two links whose lines don't cross in one face: where the line of the first comes to there, and that of the
    /// last, each by how far along its link and the way to it; the places from the one to the other; and the flare of the lines.
    #[allow(clippy::type_complexity)]
    fn parted(&self, s: &Sector, fan: &Fan, ft: f64) -> Result<((f64, Vec3), (f64, Vec3), Vec<Spot>, f64), Halt> {
        let sharp: Vec<&Crease> = s.creases.iter().filter(|c| c.bend_deg > SMOOTH_CREASE_DEG).collect();
        let ends = [sharp.first(), sharp.last()];
        let p = parting([ends[0].map(|c| c.at_deg), ends[1].map(|c| fan.angle - c.at_deg)], sharp.len() == 1);
        // A line's place, the corners of the mesh on the plain edge up to there, and what `Turn` has of it.
        let place = |k: usize| -> Result<(Spot, Vec<u32>, (f64, Vec3)), Halt> {
            let (deg, far) = (p.deg[k], p.far[k] * ft);
            let Some(c) = ends[k].filter(|_| p.on[k]) else {
                let r = self.out(fan, if k == 0 { deg } else { fan.angle - deg }, far)?;
                return Ok((r.spot, vec![], (0.0, scale(&r.way, -1.0))));
            };
            let f = self.follow(fan.v, c.to, far, Along::Bend(SMOOTH_CREASE_DEG))?;
            Ok((f.spot, f.passed, (far * cos(deg * DEG), self.off_edge(f.edge, deg, &f.way, k == 0))))
        };
        let ((a, on_a, at_a), (b, on_b, at_b)) = (place(0)?, place(1)?);
        let (from, to, [near, far]) = (p.deg[0], fan.angle - p.deg[1], p.far);
        if to - from <= ON_FT {
            // On one edge.
            if near == far {
                return Ok((at_a, at_b, vec![a], p.flare(0).max(p.flare(1))));
            }
            let corner = |v: &u32| Spot { at: self.pos(*v), on: ReadyOn::Point(*v) };
            let between: Vec<Spot> = if near < far { on_b[on_a.len()..].iter().map(corner).collect() } else { on_a[on_b.len()..].iter().rev().map(corner).collect() };
            return Ok((at_a, at_b, [&[a], &between[..], &[b]].concat(), 0.0));
        }
        let clear = |c: &Crease| if c.bend_deg > SMOOTH_CREASE_DEG { ON_FT } else { BY_DEG };
        let mut at: Vec<f64> = s.creases.iter().filter(|c| c.bend_deg > GENTLE_DEG && from + clear(c) < c.at_deg && c.at_deg < to - clear(c)).map(|c| c.at_deg).collect();
        at.push(to);
        let (mut path, mut last) = (vec![a], from);
        for next in at {
            if next - last > OVER_CORNER_DEG {
                path.push(Spot { at: self.pos(fan.v), on: ReadyOn::Point(fan.v) });
            }
            if next < to - ON_FT {
                path.push(self.out(fan, next, ft * (near + (far - near) * (next - from) / (to - from)))?.spot);
            }
            last = next;
        }
        path.push(b);
        Ok((at_a, at_b, path, 0.0))
    }

    /// Where a line comes to at a corner whose next edge on that side, toward `to`, stands at `deg` from its own; or, where it would meet
    /// that too far out, its place beside the corner. `left`: whether it is on its edge's left, looking out from the corner.
    fn end(&self, fan: &Fan, left: bool, deg: f64, to: u32, along: Along, ft: f64) -> Result<End, Halt> {
        let corner = Spot { at: self.pos(fan.v), on: ReadyOn::Point(fan.v) };
        if deg >= FAR_DEG {
            let r = self.out(fan, if left { 90.0 } else { fan.angle - 90.0 }, ft)?;
            return Ok(End { path: vec![r.spot, corner], at: (0.0, scale(&r.way, -1.0)), on: None });
        }
        let far = ft / sin(deg * DEG);
        let f = self.follow(fan.v, to, far, along)?;
        let dir = self.off_edge(f.edge, deg, &f.way, left);
        let mut path = vec![f.spot];
        path.extend(f.passed.iter().rev().map(|v| Spot { at: self.pos(*v), on: ReadyOn::Point(*v) }));
        path.push(corner);
        Ok(End { path, at: (far * cos(deg * DEG), dir), on: Some(f.edge) })
    }

    /// The way from a line's place on a plain edge, which runs along `way` at `deg` from the line's own, to that own edge. `left`: whether
    /// the place is on its left, looking out from the corner.
    fn off_edge(&self, [a, b]: [u32; 2], deg: f64, way: &Vec3, left: bool) -> Vec3 {
        // The face on the line's side of the plain edge.
        let (x, y) = if left { (a, b) } else { (b, a) };
        let up = self.around.on(key_of(a, b)).iter().find(|t| runs(&self.m.tris[**t as usize].v, x, y)).map_or([0.0; 3], |t| self.facing(*t));
        toward(deg, way, &up, left)
    }

    /// Round the corner where one link ends alone.
    #[allow(clippy::too_many_arguments)]
    fn end_turn(&self, node: &Node, s: &Sector, fan: &Fan, l: usize, ft: f64, segments: u32, what: &str) -> Result<Turn, Halt> {
        let over = |deg: f64| s.creases.iter().filter(|c| c.bend_deg > deg).collect::<Vec<&Crease>>();
        let (sharp, gentle) = (over(SMOOTH_CREASE_DEG), over(GENTLE_DEG));
        let (walls, along) = if sharp.len() > 1 { (&sharp, SMOOTH_CREASE_DEG) } else { (&gentle, GENTLE_DEG) };
        let [first, .., last] = walls[..] else { return self.halt(node.v, "an edge ends where no other meets it") };
        let a = self.end(fan, true, first.at_deg, first.to, Along::Bend(along), ft)?;
        let b = self.end(fan, false, fan.angle - last.at_deg, last.to, Along::Bend(along), ft)?;
        let between: Vec<&Crease> = gentle.iter().copied().filter(|c| first.at_deg < c.at_deg && c.at_deg < last.at_deg).collect();
        let wide = last.at_deg - first.at_deg;
        let [p, q] = [a.path[0].at, b.path[0].at];
        let (path, how) = 'way: {
            if let (Some([x, y]), Some(_)) = (a.on, b.on) {
                let out = unit(&sub(&self.pos(self.g.links[l].ends[1 - end_at(self.g, l, node.v)]), &self.pos(node.v)));
                let across: Vec<u32> = fan.tris.iter().filter(|f| first.at_deg - ON_FT <= f.1 && f.1 < last.at_deg - ON_FT).map(|f| f.0.tri).collect();
                let ends = [a.path[0], b.path[0]];
                let with = |between: Vec<Spot>| [&ends[..1], &between[..], &ends[1..]].concat();
                if between.is_empty() && (wide - 180.0).abs() > STRAIGHT_DEG {
                    let curve = self.curve(node.v, l, [&p, &q], ft, segments, what)?;
                    if wide > 180.0 {
                        let group = across.first().map(|t| self.m.tris[*t as usize].group).filter(|g| self.flat.get_or_init(|| flat_faces_of(self.m)).contains_key(g));
                        if group.is_some_and(|g| across.iter().all(|t| self.m.tris[*t as usize].group == g)) {
                            let places = curve.into_iter().map(|at| Spot { at, on: ReadyOn::Tri(across[0]) }).collect();
                            break 'way (with(places), How::Grows { over: across[0] });
                        }
                    } else if let Some(over) = self.around.on(key_of(x, y)).iter().copied().find(|t| runs(&self.m.tris[*t as usize].v, y, x)) {
                        let reach = distance(&p, &self.pos(node.v)).max(distance(&q, &self.pos(node.v)));
                        let across = self.gentle_round(node.v, across, reach);
                        if let Some(places) = curve.iter().map(|c| self.onto(c, &out, &across)).collect::<Option<Vec<Spot>>>() {
                            break 'way (with(places), How::Curve { along: out, over });
                        }
                    }
                }
                if !between.is_empty() && wide < 180.0 - STRAIGHT_DEG {
                    if let Some(places) = self.tip(node.v, &out, [&p, &q], &between, ft) {
                        break 'way (with(places), How::Lines);
                    }
                }
            }
            // Back to the corner itself.
            (a.path.iter().chain(b.path.iter().rev().skip(1)).copied().collect(), How::Lines)
        };
        Ok(Turn { from: Some(a.at), to: Some(b.at), path, how, flare: 0.0 })
    }

    /// The points of a strip's section between its two places p and q beside the corner where its edge ends: the straight strip's own,
    /// as it is cut by the plane of the corner and the two.
    fn curve(&self, v: u32, l: usize, [p, q]: [&Vec3; 2], ft: f64, segments: u32, what: &str) -> Result<Vec<Vec3>, Halt> {
        let at = self.pos(v);
        // Looking out from the corner.
        let end = end_at(self.g, l, v);
        let [i, j] = [self.into(l, end), self.into(l, 1 - end)];
        let round = arc_section(&scale(&i, ft), &scale(&i, -1.0), &scale(&j, ft), &scale(&j, -1.0), f64::from(segments.max(1)), Some(what)).map_err(|e| Halt::new(at, e.message))?;
        let c = dot(&i, &j);
        let part = |r: &Vec3, i: &Vec3, j: &Vec3| (dot(r, i) - c * dot(r, j)) / (ft * (1.0 - c * c));
        let (to_p, to_q) = (sub(p, &at), sub(q, &at));
        let mix = |r: &Vec3| add(&at, &add(&scale(&to_p, part(r, &i, &j)), &scale(&to_q, part(r, &j, &i))));
        Ok(round[1..round.len() - 1].iter().map(mix).collect())
    }

    /// These triangles with all that hang together with them over gentle edges no further than `reach` from a corner.
    fn gentle_round(&self, v: u32, tris: Vec<u32>, reach: f64) -> Vec<u32> {
        let (p, mut had, mut out) = (self.pos(v), tris.iter().copied().collect::<HashSet<u32>>(), tris);
        let mut k = 0;
        while k < out.len() {
            let t = self.m.tris[out[k] as usize].v;
            for [a, b] in [[t[0], t[1]], [t[1], t[2]], [t[2], t[0]]] {
                if distance2_to_segment(&p, &self.pos(a), &self.pos(b)) > reach * reach || self.bend(a, b).is_none_or(|x| x > GENTLE_DEG) {
                    continue;
                }
                out.extend(self.around.on(key_of(a, b)).iter().filter(|u| had.insert(**u)));
            }
            k += 1;
        }
        out
    }

    /// Where a line along `way` through a point comes to some triangles, the nearest such place.
    fn onto(&self, p: &Vec3, way: &Vec3, tris: &[u32]) -> Option<Spot> {
        let mut best: Option<(f64, u32, Vec3)> = None;
        for t in tris {
            let ([a, b, c], n) = (self.corners(*t), self.facing(*t));
            let fall = dot(&n, way);
            if fall.abs() < 1e-9 {
                continue;
            }
            let far = dot(&n, &sub(&a, p)) / fall;
            let q = add_scaled(p, way, far);
            // Stored clockwise seen from outside.
            let inside = |a: &Vec3, b: &Vec3| dot(&cross(&sub(&q, a), &sub(b, a)), &n) >= -ON_FT * distance(a, b);
            if inside(&a, &b) && inside(&b, &c) && inside(&c, &a) && best.is_none_or(|x| far.abs() < x.0) {
                best = Some((far.abs(), *t, q));
            }
        }
        best.map(|(_, t, q)| self.on_tri(t, &q))
    }

    /// Where the plane through p and q that stands square to a strip running `out` from a corner cuts the edges between them there; None
    /// where it doesn't, or too near the corner or too far off.
    fn tip(&self, v: u32, out: &Vec3, [p, q]: [&Vec3; 2], edges: &[&Crease], ft: f64) -> Option<Vec<Spot>> {
        let (at, pq) = (self.pos(v), unit(&sub(q, p)));
        let n = unit(&add_scaled(out, &pq, -dot(out, &pq)));
        edges.iter().map(|c| {
            let far = dot(&n, &sub(p, &at)) / dot(&n, &unit(&sub(&self.pos(c.to), &at)));
            let fits = TIP_WIDTHS[0] * ft <= far && far <= TIP_WIDTHS[1] * ft;
            fits.then(|| self.follow(v, c.to, far, Along::Bend(GENTLE_DEG)).ok()).flatten().map(|f| f.spot)
        }).collect()
    }

    // -------------------------------------------------------------- over the surface

    /// The triangles a place is on.
    fn tris_at(&self, s: &Spot) -> Vec<u32> {
        match s.on {
            ReadyOn::Tri(t) => vec![t],
            ReadyOn::Edge([a, b], _) => self.around.on(key_of(a, b)).to_vec(),
            ReadyOn::Point(v) => self.around.round(v).to_vec(),
        }
    }

    /// The way the surface faces between two places. At one on a sharp edge that is the way of the side that faces most as the other does.
    fn up(&self, a: &Spot, b: &Spot) -> Vec3 {
        let ways = |s: &Spot| self.tris_at(s).into_iter().map(|t| self.facing(t)).collect::<Vec<_>>();
        let there = ways(b);
        let pairs = ways(a).into_iter().flat_map(|x| there.iter().map(move |y| (x, *y)).collect::<Vec<_>>());
        pairs.max_by(|x, y| dot(&x.0, &x.1).total_cmp(&dot(&y.0, &y.1))).map_or([0.0; 3], |(x, y)| unit(&add(&x, &y)))
    }

    /// From a to b over the surface, in the plane through both that `up` lies in. It crosses no picked edge, and none that bends more
    /// than SMOOTH_CREASE_DEG: a line has a place of its own on such a one. `first`: the triangle it sets off over, where that isn't the
    /// one that leads there most nearly.
    fn leg(&self, a: &Spot, b: &Spot, up: &Vec3, first: Option<u32>) -> Result<Leg, Halt> {
        let goal = self.tris_at(b);
        let own = first.map_or_else(|| self.tris_at(a), |t| vec![t]);
        if let Some(t) = own.iter().find(|t| goal.contains(t)) {
            return Ok(Leg { crosses: vec![], over: vec![*t] });
        }
        let way = sub(&b.at, &a.at);
        let (long2, n) = (dot(&way, &way), cross(&way, up));
        if !(len(&n) > 1e-6 * long2.sqrt()) || !(long2 > 0.0) {
            return Err(Halt::new(a.at, "a line stands on end"));
        }
        let off = |v: u32| dot(&n, &sub(&self.pos(v), &a.at));
        let share = |p: &Vec3| dot(&way, &sub(p, &a.at)) / long2;
        // Where the plane crosses a side, both its ends asked in one order.
        let cut = |x: u32, y: u32| {
            let (x, y) = key_of(x, y);
            let (d, e) = (off(x), off(y));
            ((d >= 0.0) != (e >= 0.0)).then(|| (d / (d - e), lerp(&self.pos(x), &self.pos(y), d / (d - e)), [x, y]))
        };
        let mut best: Option<(f64, u32, (f64, Vec3, [u32; 2]))> = None;
        for t in own {
            let v = self.m.tris[t as usize].v;
            for [x, y] in [[v[0], v[1]], [v[1], v[2]], [v[2], v[0]]] {
                let from = match a.on {
                    ReadyOn::Point(p) => p == x || p == y,
                    ReadyOn::Edge([p, q], _) => key_of(p, q) == key_of(x, y),
                    ReadyOn::Tri(_) => false,
                };
                let Some(c) = cut(x, y).filter(|c| !from && share(&c.1) > 0.0) else { continue };
                let f = share(&c.1);
                let astray = distance(&c.1, &add_scaled(&a.at, &way, f)) / f;
                if best.as_ref().is_none_or(|b| astray < b.0) {
                    best = Some((astray, t, c));
                }
            }
        }
        let Some((_, mut t, (mut s, mut p, mut e))) = best else { return Err(Halt::new(a.at, "a line has no way on")) };
        let mut leg = Leg { crosses: vec![], over: vec![t] };
        for _ in 0..self.m.tris.len() {
            let [u, w] = self.around.on((e[0], e[1])) else { return Err(Halt::new(p, "a line runs off the surface")) };
            let to = if *u == t { *w } else { *u };
            if self.picked.contains_key(&(e[0], e[1])) || creased(self.m, t, to) {
                return Err(Halt::new(p, "a line runs into an edge"));
            }
            leg.crosses.push(Cross { spot: Spot { at: p, on: ReadyOn::Edge(e, s) }, tris: [t, to] });
            leg.over.push(to);
            if goal.contains(&to) || distance(&p, &b.at) <= 2.0 * FUZZ {
                return Ok(leg);
            }
            let third = self.m.tris[to as usize].v.into_iter().find(|v| !e.contains(v)).unwrap_or(e[0]);
            let on = cut(e[0], third).or_else(|| cut(e[1], third));
            let was = share(&p);
            let Some((s2, p2, e2)) = on.filter(|c| (was - 1e-9..=1.0 + 1e-6).contains(&share(&c.1))) else { return Err(Halt::new(p, "a line loses its way")) };
            (t, s, p, e) = (to, s2, p2, e2);
        }
        Err(Halt::new(p, "a line loses its way"))
    }

    /// One line of a strip from post to post.
    fn run(&self, c: &Chain, side: usize, a: (f64, &Spot), b: (f64, &Spot)) -> Result<Run, Halt> {
        let mut out = Run { legs: vec![], through: vec![] };
        self.run_on(c, side, a, b, HALVED, &mut out)?;
        Ok(out)
    }

    /// Adds a leg, or, where there is none straight on, two over the line's own place halfway.
    fn run_on(&self, c: &Chain, side: usize, a: (f64, &Spot), b: (f64, &Spot), more: u32, out: &mut Run) -> Result<(), Halt> {
        match self.leg(a.1, b.1, &self.up(a.1, b.1), None) {
            Ok(l) => {
                out.legs.push(l);
                Ok(())
            }
            Err(why) => {
                let x = (a.0 + b.0) / 2.0;
                if more == 0 || b.0 - a.0 < 2.0 * APART_FT {
                    return Err(why);
                }
                let Ok(f) = self.foot(c, x, side, c.width(x).0) else { return Err(why) };
                self.run_on(c, side, a, (x, &f.spot), more - 1, out)?;
                out.through.push((x, f.spot));
                self.run_on(c, side, (x, &f.spot), b, more - 1, out)
            }
        }
    }

    // -------------------------------------------------------------- along an edge

    /// Where a chain ends at a node: the strip there, and how far along the chain its two lines come, with their places.
    fn at_node(&self, c: &Chain, end: usize) -> Result<Tail, Halt> {
        let p = &c.pieces[end * (c.pieces.len() - 1)];
        let n = self.g.at[p.link][end ^ usize::from(p.turned)];
        let node = &self.g.nodes[n];
        let Some(r) = &self.rounds[n] else { return self.halt(node.v, "a strip ends at a corner that has none") };
        let left = node.sectors.iter().zip(&r.turns).find(|(s, _)| s.from == Some(p.link)).and_then(|(_, t)| Some((t.from?, t.path.first()?, t.flare)));
        let right = node.sectors.iter().zip(&r.turns).find(|(s, _)| s.to == Some(p.link)).and_then(|(_, t)| Some((t.to?, t.path.last()?, t.flare)));
        let (Some(left), Some(right)) = (left, right) else { return self.halt(node.v, "an edge has only one side at a corner") };
        let along = |x: f64| if end == 0 { x } else { c.long - x };
        // Looking out from the corner: at the chain's end that is against it.
        let sides = if end == 0 { [left, right] } else { [right, left] };
        let own = c.width(along(0.0)).1;
        let flares = left.2.max(right.2) * r.ft;
        let feet = sides.map(|((_, dir), spot, _)| Some(Foot { spot: *spot, dir }));
        Ok(Tail { post: Post { at: along(0.0), ft: r.ft, segments: if r.open { own } else { r.segments }, feet }, at: sides.map(|s| along(s.0.0)), flares })
    }

    /// The first post of a stretch, or its last.
    fn tail(&self, c: &Chain, x: f64, end: usize) -> Result<Tail, Halt> {
        let (ft, segments) = c.width(x);
        let one = |post: Post| Ok(Tail { post, at: [x; 2], flares: 0.0 });
        if ft <= 0.0 {
            let (k, y) = c.at(x);
            let p = &c.pieces[k];
            let ends = self.g.links[p.link].ends;
            let spot = self.on_edge(ends[0], ends[1], if p.turned { p.long - y } else { y });
            let feet = [0, 1].map(|side| Some(Foot { spot, dir: scale(&self.into(p.link, side ^ usize::from(p.turned)), -1.0) }));
            return one(Post { at: x, ft: 0.0, segments: 0, feet });
        }
        if c.ring {
            let feet = [self.foot(c, x, 0, ft)?, self.foot(c, x, 1, ft)?].map(Some);
            return one(Post { at: x, ft, segments, feet });
        }
        self.at_node(c, end)
    }

    /// The posts of a stretch in order: its ends, every joint, where the width bends, and where a line that comes to its end nearer to the
    /// edge or further off has its own width again. With them how far along its lines reach.
    fn posts(&self, c: &Chain, [lo, hi]: [f64; 2]) -> Result<(Vec<Post>, Reached), Halt> {
        let (first, last) = (self.tail(c, lo, 0)?, self.tail(c, hi, 1)?);
        let ends = Reached { from: first.at, to: last.at };
        let (from, to) = (ends.from, ends.to);
        if (0..2).any(|k| from[k] > to[k] + ON_FT) {
            let (k, y) = c.at((lo + hi) / 2.0);
            let [a, b] = self.g.links[c.pieces[k].link].ends.map(|v| self.pos(v));
            let f = y / c.pieces[k].long;
            return Err(Halt::new(if c.pieces[k].turned { lerp(&b, &a, f) } else { lerp(&a, &b, f) }, "the lines from the two ends of an edge pass each other"));
        }
        let round = |l: Vec<f64>| if c.ring { l.iter().flat_map(|x| [*x, x + c.long]).collect() } else { l };
        let within = |x: &f64| lo + ON_FT < *x && *x < hi - ON_FT;
        let joints: Vec<f64> = round(c.pieces.iter().map(|p| p.from).collect()).into_iter().filter(within).collect();
        // A joint's place stands for one beside it: there the line bends.
        let alone = |x: &f64| joints.iter().all(|j| (x - j).abs() > APART_FT.max(APART_SHARE * c.width(*j).0));
        let bends: Vec<f64> = round(c.widths.iter().map(|w| w.at).collect()).into_iter().filter(|x| within(x) && alone(x)).collect();
        let mut all: Vec<(f64, f64)> = joints.iter().map(|x| (*x, APART_FT.max(APART_SHARE * c.width(*x).0))).chain(bends.iter().map(|x| (*x, APART_FT))).collect();
        for (x, flares) in [(from[0].max(from[1]) + first.flares, first.flares), (to[0].min(to[1]) - last.flares, last.flares)] {
            if flares > APART_FT && all.iter().all(|y| (x - y.0).abs() > APART_FT.max(APART_SHARE * c.width(x).0)) {
                all.push((x, APART_FT));
            }
        }
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        all.dedup_by(|a, b| a.0 - b.0 <= ON_FT);
        let mut posts = vec![];
        for (x, clear) in all {
            let (ft, segments) = c.width(x);
            let mut feet = [None; 2];
            for side in 0..2 {
                if from[side] + clear < x && x < to[side] - clear {
                    feet[side] = Some(self.foot(c, x, side, ft)?);
                }
            }
            if feet.iter().any(Option::is_some) {
                posts.push(Post { at: x, ft, segments, feet });
            }
        }
        posts.sort_by(|a, b| a.at.total_cmp(&b.at));
        posts.insert(0, first.post);
        posts.push(last.post);
        Ok((posts, ends))
    }

    /// Both lines of a strip, each from one of its own posts to the next.
    fn runs(&self, c: &Chain, posts: &[Post], ends: &Reached) -> Result<[Vec<Run>; 2], Halt> {
        let line = |side: usize| -> Result<Vec<Run>, Halt> {
            let own: Vec<(usize, &Post, &Spot)> = posts.iter().enumerate().filter_map(|(i, p)| Some((i, p, &p.feet[side].as_ref()?.spot))).collect();
            let last = posts.len() - 1;
            own.windows(2).map(|w| {
                let place = |(i, p, _): &(usize, &Post, &Spot)| if *i == 0 { ends.from[side] } else if *i == last { ends.to[side] } else { p.at };
                self.run(c, side, (place(&w[0]), w[0].2), (place(&w[1]), w[1].2))
            }).collect()
        };
        Ok([line(0)?, line(1)?])
    }

    /// Whether the two triangles where a line crosses an edge look unlike there: another paint, or a picture or a trailer that breaks off.
    fn looks_change(&self, c: &Cross) -> bool {
        let ReadyOn::Edge(e, _) = c.spot.on else { return false };
        let [t, u] = c.tris.map(|t| &self.m.tris[t as usize]);
        let at = |v: &[u32; 3], g: u32| v.iter().position(|x| *x == g).unwrap_or(0);
        !same_attr(&t.attr, &u.attr) || e.iter().any(|g| !same_picture(&t.c[at(&t.v, *g)], &u.c[at(&u.v, *g)]))
    }

    /// The places on a strip's lines where it needs a section more: first those where a face changes its look, then those where the
    /// surface bends away.
    fn wanted(&self, posts: &[Post], ends: &Reached, runs: &[Vec<Run>; 2]) -> [Vec<Wanted>; 2] {
        let mut out = [vec![], vec![]];
        let last = posts.len() - 1;
        for side in 0..2 {
            let own: Vec<(usize, &Post, &Spot)> = posts.iter().enumerate().filter_map(|(i, p)| Some((i, p, &p.feet[side].as_ref()?.spot))).collect();
            for (w, run) in own.windows(2).zip(&runs[side]) {
                let place = |(i, p, _): &(usize, &Post, &Spot)| if *i == 0 { ends.from[side] } else if *i == last { ends.to[side] } else { p.at };
                let (a, b) = ((place(&w[0]), w[0].2.at), (place(&w[1]), w[1].2.at));
                let way = sub(&b.1, &a.1);
                let along = |p: &Vec3| a.0 + (b.0 - a.0) * (dot(&sub(p, &a.1), &way) / dot(&way, &way)).clamp(0.0, 1.0);
                let mut line: Vec<(f64, Spot)> = vec![(a.0, *w[0].2)];
                for (k, leg) in run.legs.iter().enumerate() {
                    for c in &leg.crosses {
                        let at = along(&c.spot.at);
                        line.push((at, c.spot));
                        if self.looks_change(c) {
                            out[0].push(Wanted { at, side, spot: c.spot });
                        }
                    }
                    line.extend(run.through.get(k));
                }
                line.push((b.0, *w[1].2));
                let places: Vec<Vec3> = line.iter().map(|x| x.1.at).collect();
                let mut bends = vec![];
                strays(&places, 0, places.len() - 1, &mut bends);
                out[1].extend(bends.into_iter().map(|k| Wanted { at: line[k].0, side, spot: line[k].1 }));
            }
        }
        out.iter_mut().for_each(|l| l.sort_by(|a, b| a.at.total_cmp(&b.at).then(a.side.cmp(&b.side))));
        out
    }

    /// The posts and lines of a stretch, with a section wherever its faces ask for one.
    fn strip(&self, c: &Chain, stretch: [f64; 2]) -> Result<(Vec<Post>, [Vec<Run>; 2]), Halt> {
        let (mut posts, ends) = self.posts(c, stretch)?;
        let runs = self.runs(c, &posts, &ends)?;
        let mut more: Vec<Post> = vec![];
        for (l, share) in self.wanted(&posts, &ends, &runs).iter().zip([0.0, APART_SHARE]) {
            let mut l = l.iter().peekable();
            while let Some(w) = l.next() {
                let clear = APART_FT.max(share * c.width(w.at).0);
                let mut spots = [None; 2];
                spots[w.side] = Some(w.spot);
                // The other line may ask for one at the same place.
                if let Some(o) = l.next_if(|o| o.side != w.side && o.at - w.at < clear) {
                    spots[o.side] = Some(o.spot);
                }
                let inside = (0..2).all(|k| ends.from[k] + clear < w.at && w.at < ends.to[k] - clear);
                if !inside || posts.iter().chain(&more).any(|p| (p.at - w.at).abs() < clear) {
                    continue;
                }
                let (ft, segments) = c.width(w.at);
                let [Ok(a), Ok(b)] = [0, 1].map(|side| self.foot(c, w.at, side, ft)) else { continue };
                let foot = |f: Foot, spot: Option<Spot>| Some(Foot { spot: spot.unwrap_or(f.spot), ..f });
                more.push(Post { at: w.at, ft, segments, feet: [foot(a, spots[0]), foot(b, spots[1])] });
            }
        }
        if more.is_empty() {
            return Ok((posts, runs));
        }
        let last = posts.pop();
        posts.extend(more);
        posts[1..].sort_by(|a, b| a.at.total_cmp(&b.at));
        posts.extend(last);
        let runs = self.runs(c, &posts, &ends)?;
        Ok((posts, runs))
    }

    // -------------------------------------------------------------- all of it

    /// One line of a strip, ready for the knife.
    fn ready(&self, posts: &[Post], runs: &[Run], side: usize) -> ReadyLine {
        let named = |p: &Post, s: &Spot| Ready { at: s.at, on: s.on, pull: pull(p.ft), named: true };
        let own: Vec<(&Post, &Spot)> = posts.iter().filter_map(|p| Some((p, &p.feet[side].as_ref()?.spot))).collect();
        let mut out = ReadyLine { places: vec![named(own[0].0, own[0].1)], over: vec![], left: side == 1 };
        for (w, run) in own.windows(2).zip(runs) {
            let ((p, a), (q, b)) = (w[0], w[1]);
            let long = distance(&a.at, &b.at).max(FUZZ);
            let unnamed = |s: &Spot| Ready { at: s.at, on: s.on, pull: pull((p.ft + (q.ft - p.ft) * (distance(&a.at, &s.at) / long).min(1.0)).max(FUZZ)), named: false };
            for (k, leg) in run.legs.iter().enumerate() {
                out.places.extend(leg.crosses.iter().map(|c| unnamed(&c.spot)).chain(run.through.get(k).map(|t| unnamed(&t.1))));
                out.over.extend(&leg.over);
            }
            out.places.push(named(q, b));
        }
        out
    }

    /// The way round a corner, ready for the knife.
    fn ready_path(&self, t: &Turn, ft: f64) -> Result<ReadyLine, Halt> {
        let last = t.path.len() - 1;
        // The places of a curve are where they are.
        let pull = |k: usize| if k > 0 && k < last && matches!(t.how, How::Curve { .. }) { FUZZ } else { pull(ft) };
        let place = |k: usize| Ready { at: t.path[k].at, on: t.path[k].on, pull: pull(k), named: true };
        let mut out = ReadyLine { places: vec![place(0)], over: vec![], left: true };
        for k in 0..last {
            let (a, b) = (&t.path[k], &t.path[k + 1]);
            let leg = match t.how {
                How::Curve { along, over } => self.leg(a, b, &along, Some(over).filter(|_| k == 0))?,
                _ => self.leg(a, b, &self.up(a, b), None)?,
            };
            out.places.extend(leg.crosses.iter().map(|c| Ready { at: c.spot.at, on: c.spot.on, pull: pull(k + 1).min(pull(k)), named: false }));
            out.over.extend(leg.over);
            out.places.push(place(k + 1));
        }
        Ok(out)
    }

    fn cut(&self, what: &str) -> Result<Trimmed, Vec<Halt>> {
        let (mut strips, mut lines, mut inside) = (vec![], vec![], vec![]);
        let all = self.chains.iter().map(|c| (c, c.stretches())).collect::<Vec<_>>();
        let mut drawn = every(all.iter().flat_map(|(c, l)| l.iter().map(|s| self.strip(c, *s))))?.into_iter();
        for (chain, (c, stretches)) in all.iter().enumerate() {
            for ([lo, hi], (posts, runs)) in stretches.iter().copied().zip(drawn.by_ref()) {
                let own = [lines.len(), lines.len() + 1];
                lines.extend([0, 1].map(|side| self.ready(&posts, &runs[side], side)));
                strips.push(Strip { chain, posts, lines: own });
                // A place on each piece of the edge that the strip takes.
                for (p, from) in c.pieces.iter().flat_map(|p| [(p, p.from), (p, p.from + c.long)]).filter(|x| c.ring || x.1 == x.0.from) {
                    let (a, b) = (lo.max(from), hi.min(from + p.long));
                    if b - a > ON_FT {
                        let f = ((a + b) / 2.0 - from) / p.long;
                        inside.push((self.g.links[p.link].ends, if p.turned { 1.0 - f } else { f }));
                    }
                }
            }
        }
        let (mut paths, mut grown, mut bad) = (HashMap::new(), vec![], vec![]);
        for (n, r) in self.rounds.iter().enumerate().filter_map(|(n, r)| Some((n, r.as_ref()?))) {
            for (k, t) in r.turns.iter().enumerate().filter(|(_, t)| t.path.len() > 1) {
                if let How::Grows { over } = t.how {
                    let end = |s: &Spot| Ready { at: s.at, on: s.on, pull: pull(r.ft), named: true };
                    let last = t.path.len() - 1;
                    grown.push(Grown { corner: self.g.nodes[n].v, tri: over, from: end(&t.path[0]), between: t.path[1..last].iter().map(|s| s.at).collect(), to: end(&t.path[last]) });
                    continue;
                }
                paths.insert((n, k), lines.len());
                match self.ready_path(t, r.ft) {
                    Ok(l) => lines.push(l),
                    Err(h) => bad.push(h),
                }
            }
        }
        if !bad.is_empty() {
            return Err(bad);
        }
        if lines.is_empty() {
            return Ok(Trimmed { mesh: self.m.clone(), strips: vec![vec![]; self.g.links.len()], outlines: vec![] });
        }
        let taken = take_out(self.m, &lines, &grown, &inside, what)?;
        let (sections, ends) = self.sections(&strips, &taken).map_err(|h| vec![h])?;
        Ok(Trimmed { outlines: self.outlines(&taken, &paths, &ends), strips: sections, mesh: taken.mesh })
    }

    /// The sections by link, and for each end of a chain, by the link and the end of it that is at the node, the section there: whose it
    /// is, and its points on the left and the right looking out from the corner.
    #[allow(clippy::type_complexity)]
    fn sections(&self, strips: &[Strip], taken: &TakenOut) -> Result<(Vec<Vec<Vec<Section>>>, HashMap<(usize, usize), ((usize, usize), [u32; 2])>), Halt> {
        let mut out = vec![vec![]; self.g.links.len()];
        let mut ends = HashMap::new();
        for s in strips {
            let c = &self.chains[s.chain];
            let mut next = [0; 2];
            let mut all: Vec<(f64, Section)> = vec![];
            for p in &s.posts {
                let mut ids = [0; 2];
                for side in (0..2).filter(|k| p.feet[*k].is_some()) {
                    ids[side] = taken.named[s.lines[side]][next[side]];
                    next[side] += 1;
                }
                let [Some(a), Some(b)] = &p.feet else { continue };
                // Two that were pulled together are one.
                if all.last().is_none_or(|l| l.1.ids != ids) {
                    all.push((p.at, Section { ids, dirs: [a.dir, b.dir], ft: p.ft, segments: p.segments }));
                }
            }
            if all.len() < 2 {
                return Err(Halt::new(taken.mesh.pos[all[0].1.ids[0] as usize], "a strip is left no length"));
            }
            // From each section to the next it is the strip of the piece it lies along.
            let of: Vec<usize> = all.windows(2).map(|w| c.at((w[0].0 + w[1].0) / 2.0).0).collect();
            let mut k = 0;
            while k < of.len() {
                let n = of[k..].iter().take_while(|p| **p == of[k]).count();
                let p = &c.pieces[of[k]];
                let mut l: Vec<Section> = all[k..=k + n].iter().map(|x| x.1.clone()).collect();
                if p.turned {
                    l.reverse();
                    l.iter_mut().for_each(|s| {
                        s.ids.reverse();
                        s.dirs.reverse();
                    });
                }
                out[p.link].push(l);
                k += n;
            }
            if let (false, Some(first), Some(last)) = (c.ring, of.first(), of.last()) {
                for (end, k, section) in [(0, *first, &all[0].1), (1, *last, &all[all.len() - 1].1)] {
                    let (at, holds) = (&c.pieces[end * (c.pieces.len() - 1)], &c.pieces[k]);
                    if section.segments > 0 {
                        let [a, b] = section.ids;
                        let seen = if end == 0 { [a, b] } else { [b, a] };
                        ends.insert((at.link, end ^ usize::from(at.turned)), ((holds.link, end ^ usize::from(holds.turned)), seen));
                    }
                }
            }
        }
        // A strip that goes over a ring's beginning, or a chain that is turned, has its stretches out of order.
        for (l, own) in out.iter_mut().enumerate() {
            let a = self.pos(self.g.links[l].ends[0]);
            own.sort_by(|x: &Vec<Section>, y| {
                let far = |s: &Vec<Section>| distance(&a, &mid(&taken.mesh.pos[s[0].ids[0] as usize], &taken.mesh.pos[s[0].ids[1] as usize]));
                far(x).total_cmp(&far(y))
            });
        }
        Ok((out, ends))
    }

    #[allow(clippy::type_complexity)]
    fn outlines(&self, taken: &TakenOut, paths: &HashMap<(usize, usize), usize>, ends: &HashMap<(usize, usize), ((usize, usize), [u32; 2])>) -> Vec<(usize, Vec<Side>)> {
        let mut out = vec![];
        for n in (0..self.rounds.len()).filter(|n| self.rounds[*n].as_ref().is_some_and(|r| r.open)) {
            let node = &self.g.nodes[n];
            let mut ring: Vec<Side> = vec![];
            let mut add = |id: u32, strip: Option<(usize, usize)>| {
                // A line's last place is the next one's first.
                if strip.is_none() && ring.last().is_some_and(|s| s.id == id) {
                    return;
                }
                if ring.last().is_some_and(|s| s.id == id && s.strip.is_none()) {
                    ring.pop();
                }
                ring.push(Side { id, strip });
            };
            let path = |k: usize| paths.get(&(n, k)).map(|l| &taken.lines[*l][..]);
            for l in &node.links {
                let Some((strip, [left, right])) = ends.get(&(*l, end_at(self.g, *l, node.v))) else { continue };
                add(*right, Some(*strip));
                add(*left, None);
                if let Some(p) = node.sectors.iter().position(|s| s.from == Some(*l)).and_then(path) {
                    p.iter().for_each(|id| add(*id, None));
                }
            }
            // At a rim the way in from the open edge comes before the first link.
            if let Some(p) = node.sectors.iter().position(|s| s.from.is_none()).and_then(path) {
                p.iter().for_each(|id| add(*id, None));
            }
            while ring.len() > 1 && ring[ring.len() - 1].strip.is_none() && ring[ring.len() - 1].id == ring[0].id {
                ring.pop();
            }
            out.push((n, ring));
        }
        out
    }
}

/// The places between two of a line, by their numbers, that it has to be led through so that none of the rest strays more than BENT_FT.
fn strays(line: &[Vec3], a: usize, b: usize, out: &mut Vec<usize>) {
    let far = |k: usize| distance2_to_segment(&line[k], &line[a], &line[b]);
    let Some(k) = (a + 1..b).max_by(|x, y| far(*x).total_cmp(&far(*y))).filter(|k| far(*k) > BENT_FT * BENT_FT) else { return };
    strays(line, a, k, out);
    out.push(k);
    strays(line, k, b, out);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::bevel::common::BevelOptionsResult;
    use crate::build::hull::bevel::one::graph::graph_of;
    use crate::build::hull::bevel::one::room::widths;
    use crate::build::hull::bevel::one_cases::{block, corners20, form, frame, l_block, prism, solid, walls};
    use crate::build::hull::bevel::{EdgeSelector, select_edges};
    use crate::build::hull::kernel::{Corner, MeshTri, Poly, closest_on_tri, edge_uses, faces_from_corners, to_mesh};
    use crate::mesh::Mesh;
    use crate::vec3::newell;
    use std::collections::{BTreeSet, VecDeque};
    use std::sync::Arc;

    fn asked(width: f64, segments: Option<f64>) -> BevelOptionsResult {
        BevelOptionsResult { width, segments, round: segments != Some(1.0), more: false }
    }

    fn case(name: &str) -> (HullMesh, Vec<[u32; 2]>) {
        let (_, faces, sel, _) = corners20().into_iter().find(|c| c.0 == name).unwrap();
        let m = to_mesh(&faces);
        let picked = select_edges(&m, &sel, "test").unwrap();
        (m, picked)
    }

    fn id(m: &HullMesh, p: Vec3) -> u32 {
        m.pos.iter().position(|q| distance(q, &p) < 1e-6).unwrap() as u32
    }

    fn line(m: &HullMesh, l: &[Vec3]) -> Vec<[u32; 2]> {
        l.windows(2).map(|e| [id(m, e[0]), id(m, e[1])]).collect()
    }

    fn sharp(m: &HullMesh) -> Vec<[u32; 2]> {
        select_edges(m, &EdgeSelector::SharperThanDeg { sharper_than_deg: 30.0, within: None }, "test").unwrap()
    }

    fn done(m: &HullMesh, picked: &[[u32; 2]], o: &BevelOptionsResult) -> Result<(Graph, Trimmed), Halt> {
        let around = Around::of(m);
        let g = graph_of(m, &around, picked);
        let w = widths(m, &around, &g, o, &[]);
        let t = trimmed(m, &around, &g, &w, "test").map_err(|mut l| l.remove(0))?;
        Ok((g, t))
    }

    fn cut(m: &HullMesh, picked: &[[u32; 2]], width: f64, segments: Option<f64>) -> (Graph, Trimmed) {
        let (g, t) = done(m, picked, &asked(width, segments)).unwrap();
        told(m, &g, &t).unwrap();
        same_look(m, &t.mesh).unwrap();
        (g, t)
    }

    fn area_vec(m: &HullMesh, t: u32) -> Vec3 {
        let [a, b, c] = m.tris[t as usize].v.map(|v| m.pos[v as usize]);
        scale(&cross(&sub(&c, &a), &sub(&b, &a)), 0.5)
    }

    /// The area of all triangles that lie at `at` on an axis and face along it or against it.
    fn area_at(m: &HullMesh, axis: usize, at: f64) -> f64 {
        let there = |t: &u32| m.tris[*t as usize].v.iter().all(|v| (m.pos[*v as usize][axis] - at).abs() < 1e-9);
        (0..m.tris.len() as u32).filter(there).map(|t| len(&area_vec(m, t))).sum()
    }

    /// The open edges of a mesh, each the way its triangle runs it.
    fn open(m: &HullMesh) -> BTreeSet<[u32; 2]> {
        let uses = edge_uses(m);
        let sides = m.tris.iter().flat_map(|t| (0..3).map(|k| [t.v[k], t.v[(k + 1) % 3]]));
        sides.filter(|[a, b]| a != b && uses.get(&key_of(*a, *b)).unwrap().len() == 1).collect()
    }

    /// Whether what was handed over tells every open edge of the trimmed mesh, each once: those the mesh had, and the band's border from
    /// section to section, round each corner, and along the curve at an end. And no edge has more triangles than before.
    fn told(old: &HullMesh, g: &Graph, t: &Trimmed) -> Result<(), String> {
        let m = &t.mesh;
        if m.pos[..old.pos.len()] != old.pos[..] {
            return Err("the old places have moved".into());
        }
        if t.strips.iter().all(Vec::is_empty) {
            return Err("there is no strip".into());
        }
        let rim: Vec<[Vec3; 2]> = open(old).iter().map(|e| e.map(|v| old.pos[v as usize])).collect();
        let was_open = |[a, b]: &[u32; 2]| rim.iter().any(|[p, q]| [a, b].iter().all(|v| distance2_to_segment(&m.pos[**v as usize], p, q) < 1e-12));
        let mut left: BTreeSet<[u32; 2]> = open(m).into_iter().filter(|e| !was_open(e)).collect();
        let whole = left.clone();
        // The shortest way along the border, taken off what is left of it.
        let mut walk = |a: u32, b: u32| -> Result<usize, String> {
            let mut from: HashMap<u32, u32> = HashMap::from([(a, a)]);
            let mut todo = VecDeque::from([a]);
            while let Some(x) = todo.pop_front().filter(|_| a != b && !from.contains_key(&b)) {
                for [_, y] in whole.range([x, 0]..=[x, u32::MAX]) {
                    if !from.contains_key(y) {
                        from.insert(*y, x);
                        todo.push_back(*y);
                    }
                }
            }
            let (mut at, mut n) = (b, 0);
            while at != a {
                let Some(x) = from.get(&at).copied() else { return Err(format!("no border from {:?} to {:?}", m.pos[a as usize], m.pos[b as usize])) };
                if !left.remove(&[x, at]) {
                    return Err(format!("the border at {:?} is told twice", m.pos[at as usize]));
                }
                (at, n) = (x, n + 1);
            }
            Ok(n)
        };
        for s in t.strips.iter().flatten() {
            if s.len() < 2 {
                return Err("a stretch of one section".into());
            }
            for w in s.windows(2) {
                walk(w[0].ids[1], w[1].ids[1])?;
                walk(w[1].ids[0], w[0].ids[0])?;
            }
            if s.iter().any(|x| (x.ft == 0.0) != (x.segments == 0) || (x.ft == 0.0) != (x.ids[0] == x.ids[1])) {
                return Err(format!("a section without width: {s:?}"));
            }
        }
        for (n, ring) in &t.outlines {
            for (k, s) in ring.iter().enumerate() {
                let to = ring[(k + 1) % ring.len()].id;
                let Some((l, end)) = s.strip else {
                    if g.nodes[*n].kind != NodeKind::Rim || whole.contains(&[s.id, to]) {
                        if walk(s.id, to)? != 1 {
                            return Err("an outline leaves out a point".into());
                        }
                    }
                    continue;
                };
                let last = if end == 0 { t.strips[l].first().and_then(|s| s.first()) } else { t.strips[l].last().and_then(|s| s.last()) };
                let ids = last.ok_or("an outline names a link without a strip")?.ids;
                if [s.id, to] != if end == 0 { [ids[1], ids[0]] } else { ids } {
                    return Err(format!("an outline's side isn't its strip's end: {ring:?} at link {l}, end {end}"));
                }
            }
        }
        // The curves at ends that need no closing.
        for (i, n) in g.nodes.iter().enumerate().filter(|(_, n)| n.kind == NodeKind::End) {
            let l = n.links[0];
            let last = if g.links[l].ends[0] == n.v { t.strips[l].first().and_then(|s| s.first()) } else { t.strips[l].last().and_then(|s| s.last()) };
            let Some(s) = last.filter(|s| s.segments > 0 && t.outlines.iter().all(|o| o.0 != i)) else { continue };
            let [a, b] = if g.links[l].ends[0] == n.v { s.ids } else { [s.ids[1], s.ids[0]] };
            if walk(a, b)? < s.segments as usize {
                return Err(format!("a curve of fewer than {} segments", s.segments));
            }
        }
        if let Some([a, b]) = left.first() {
            return Err(format!("{} open edges nobody tells, one from {:?} to {:?}", left.len(), m.pos[*a as usize], m.pos[*b as usize]));
        }
        let most = |m: &HullMesh| edge_uses(m).values().map(Vec::len).max().unwrap_or(0).max(2);
        if most(m) > most(old) { Err("an edge has too many triangles".into()) } else { Ok(()) }
    }

    /// Whether every triangle lies on one of the old mesh with the same paint, and each of its corners has the picture's place there.
    fn same_look(old: &HullMesh, new: &HullMesh) -> Result<(), String> {
        let of = |m: &HullMesh, i: usize| m.tris[i].v.map(|v| m.pos[v as usize]);
        for (i, t) in new.tris.iter().enumerate() {
            let c = of(new, i);
            let mid = scale(&add(&add(&c[0], &c[1]), &c[2]), 1.0 / 3.0);
            let fits = |j: usize| {
                let o = &old.tris[j];
                let [a, b, d] = of(old, j);
                if o.attr != t.attr || distance(&closest_on_tri(&mid, &[a, b, d]), &mid) > 1e-6 {
                    return false;
                }
                let n = cross(&sub(&b, &a), &sub(&d, &a));
                let share = |p: &Vec3, q: &Vec3, r: &Vec3| dot(&cross(&sub(q, p), &sub(r, p)), &n) / dot(&n, &n);
                (0..3).all(|k| {
                    let w = [share(&c[k], &b, &d), share(&c[k], &d, &a), share(&c[k], &a, &b)];
                    (0..2).all(|x| ((0..3).map(|j| w[j] * o.c[j].uv[x]).sum::<f64>() - t.c[k].uv[x]).abs() < 1e-6)
                })
            };
            if !(0..old.tris.len()).any(fits) {
                return Err(format!("the triangle at {mid:?} has lost its look"));
            }
        }
        Ok(())
    }

    /// Flat faces with their paint, each counter-clockwise seen from outside.
    fn painted(faces: &[(Vec<Vec3>, u8)]) -> Arc<Mesh> {
        let poly = |(ps, paint): &(Vec<Vec3>, u8)| {
            let normal = unit(&newell(ps));
            Poly { corners: ps.iter().map(|p| Corner { pos: *p, uv: [p[0] / 8.0, (p[1] + p[2]) / 8.0], normal, extra: vec![0] }).collect(), attr: vec![*paint] }
        };
        faces_from_corners(&faces.iter().map(poly).collect::<Vec<_>>(), "test").unwrap()
    }

    /// A block of 4 ft whose top is in two paints on both sides of a line from its front edge at x = a to its back at b.
    fn two_tops(a: f64, b: f64) -> Arc<Mesh> {
        let mut faces: Vec<(Vec<Vec3>, u8)> = block([0.0; 3], [4.0; 3]).into_iter().map(|f| (f, 0)).collect();
        faces[1] = (vec![[0.0, 0.0, 4.0], [a, 0.0, 4.0], [b, 4.0, 4.0], [0.0, 4.0, 4.0]], 1);
        faces.push((vec![[a, 0.0, 4.0], [4.0, 0.0, 4.0], [4.0, 4.0, 4.0], [b, 4.0, 4.0]], 2));
        faces[2].0 = vec![[0.0; 3], [4.0, 0.0, 0.0], [4.0, 0.0, 4.0], [a, 0.0, 4.0], [0.0, 0.0, 4.0]];
        faces[4].0 = vec![[4.0, 4.0, 0.0], [0.0, 4.0, 0.0], [0.0, 4.0, 4.0], [b, 4.0, 4.0], [4.0; 3]];
        painted(&faces)
    }

    fn strips_of(ring: &[Side]) -> usize {
        ring.iter().filter(|s| s.strip.is_some()).count()
    }

    #[test]
    fn a_box_is_left_with_smaller_faces_and_three_sides_at_every_corner() {
        let (m, picked) = case("box_all");
        let (_, t) = cut(&m, &picked, 0.5, Some(1.0));
        for axis in 0..3 {
            for at in [0.0, 4.0] {
                assert!((area_at(&t.mesh, axis, at) - 9.0).abs() < 1e-6, "{axis} {at}: {}", area_at(&t.mesh, axis, at));
            }
        }
        assert_eq!(t.outlines.len(), 8);
        assert!(t.outlines.iter().all(|(_, r)| r.len() == 3 && strips_of(r) == 3), "{:?}", t.outlines);
        assert!(t.strips.iter().all(|l| l.len() == 1 && l[0].len() == 2 && l[0].iter().all(|s| s.ft == 0.5 && s.segments == 1)));
        assert_eq!(t.mesh.tris.len(), 12);
    }

    #[test]
    fn a_section_says_which_way_the_strip_goes() {
        let (m, _) = case("box_one");
        for (from, to) in [([0.0, 0.0, 4.0], [4.0, 0.0, 4.0]), ([4.0, 0.0, 4.0], [0.0, 0.0, 4.0])] {
            let (g, t) = cut(&m, &line(&m, &[from, to]), 0.5, Some(4.0));
            let [first, last] = &t.strips[0][0][..] else { panic!("{:?}", t.strips) };
            for (s, end) in [(first, from), (last, to)] {
                for k in 0..2 {
                    // On the link's own side, and from there toward the edge.
                    let n = scale(&area_vec(&m, g.links[0].sides[k]), 1.0 / len(&area_vec(&m, g.links[0].sides[k])));
                    let p = t.mesh.pos[s.ids[k] as usize];
                    assert!(dot(&n, &sub(&p, &end)).abs() < 1e-9 && (distance(&p, &end) - 0.5).abs() < 1e-9, "{p:?}");
                    assert!(distance(&add_scaled(&p, &s.dirs[k], 0.5), &end) < 1e-9, "{:?}", s.dirs);
                }
            }
        }
    }

    #[test]
    fn the_face_at_an_edges_end_takes_its_curve() {
        let (m, picked) = case("box_one");
        let (_, t) = cut(&m, &picked, 0.5, Some(6.0));
        assert!(t.outlines.is_empty());
        for x in [0.0, 4.0] {
            let on = |p: &&Vec3| p[0] == x && p[1] <= 0.5 && p[2] >= 3.5 && (distance(p, &[x, 0.5, 3.5]) - 0.5).abs() < 2e-4;
            assert_eq!(t.mesh.pos[m.pos.len()..].iter().filter(on).count(), 7, "{x}");
            // A square less a quarter of a circle drawn in six chords.
            let gone = 0.25 - 6.0 * 0.125 * sin(15.0 * DEG);
            assert!((area_at(&t.mesh, 0, x) - 16.0 + gone).abs() < 1e-4, "{}", area_at(&t.mesh, 0, x));
        }
    }

    #[test]
    fn an_inner_edges_end_grows_the_face_there() {
        let m = to_mesh(&l_block());
        let picked = line(&m, &[[6.0, 5.0, 0.0], [6.0, 5.0, 4.0]]);
        let (g, t) = done(&m, &picked, &asked(0.5, Some(1.0))).unwrap();
        told(&m, &g, &t).unwrap();
        assert!(t.outlines.is_empty() && t.strips[0].len() == 1);
        for z in [0.0, 4.0] {
            assert!((area_at(&t.mesh, 2, z) - 68.125).abs() < 1e-9, "{}", area_at(&t.mesh, 2, z));
        }
    }

    #[test]
    fn a_pyramids_top_has_a_side_for_each_strip() {
        let top = [0.0, 0.0, 4.0];
        let (m, picked) = case("pyramid4_three");
        let (g, t) = cut(&m, &picked, 0.3, None);
        let ring = |t: &Trimmed, g: &Graph| t.outlines.iter().find(|(n, _)| g.nodes[*n].v == id(&m, top)).unwrap().1.clone();
        let r = ring(&t, &g);
        assert_eq!((r.len(), strips_of(&r)), (3, 3), "{r:?}");
        // Two of them meet on the plain edge.
        let on = |s: &&Side| distance2_to_segment(&t.mesh.pos[s.id as usize], &top, &[-2.0, 2.0, 0.0]) < 1e-18;
        assert_eq!(r.iter().filter(on).count(), 1);
        // Every strip leaves its lines square to its own edge, there too, where two faces have the point.
        for (l, s) in g.links.iter().zip(&t.strips) {
            let along = unit(&sub(&m.pos[l.ends[1] as usize], &m.pos[l.ends[0] as usize]));
            assert!(s.iter().flatten().flat_map(|s| s.dirs).all(|d| dot(&d, &along).abs() < 1e-9 && (len(&d) - 1.0).abs() < 1e-9), "{s:?}");
        }
        // One edge alone.
        let (g, t) = cut(&m, &picked[..1], 0.3, None);
        let r = ring(&t, &g);
        assert_eq!((r.len(), strips_of(&r)), (3, 1), "{r:?}");
    }

    #[test]
    fn on_a_thin_plate_the_lines_lie_where_they_belong() {
        let thick = 0.0427;
        let m = to_mesh(&solid(&block([0.0; 3], [4.0, 3.0, thick])));
        let rim = |z: f64| line(&m, &[[0.0, 0.0, z], [4.0, 0.0, z], [4.0, 3.0, z], [0.0, 3.0, z], [0.0, 0.0, z]]);
        for (picked, ft) in [(rim(thick), thick - 0.0125), (sharp(&m), (thick - 0.0125) / 2.0)] {
            let (_, t) = cut(&m, &picked, 0.25, None);
            let s: Vec<&Section> = t.strips.iter().flatten().flatten().collect();
            assert!(s.iter().all(|s| (s.ft - ft).abs() < 1e-6), "{ft}: {s:?}");
            // Every new place is as far from the plate's sides as a line, from two of them at least.
            for p in &t.mesh.pos[m.pos.len()..] {
                let off = |k: usize, high: f64| p[k].min(high - p[k]);
                let near = [off(0, 4.0), off(1, 3.0), off(2, thick)].iter().filter(|x| x.abs() < 1e-6 || (**x - ft).abs() < 1e-6 || (**x - thick + ft).abs() < 1e-6).count();
                assert!(near >= 2, "{ft}: {p:?}");
            }
        }
    }

    #[test]
    fn a_strip_ends_open_on_a_rim() {
        let (m, _) = case("open_box");
        let (_, t) = cut(&m, &line(&m, &[[0.0; 3], [0.0, 0.0, 4.0]]), 0.5, Some(3.0));
        assert!(t.outlines.is_empty());
        let s = t.strips[0][0].last().unwrap();
        assert!(s.ids.iter().all(|i| t.mesh.pos[*i as usize][2] == 4.0) && s.ft == 0.5, "{s:?}");
        // Nothing on the rim between the two.
        assert_eq!(t.mesh.pos[m.pos.len()..].iter().filter(|p| p[2] == 4.0).count(), 2);
    }

    #[test]
    fn every_triangle_keeps_its_paint_and_every_corner_its_place_in_the_picture() {
        for (a, b) in [(2.0, 2.0), (1.0, 3.0)] {
            let m = to_mesh(&two_tops(a, b));
            let (_, t) = cut(&m, &line(&m, &[[0.0, 0.0, 4.0], [a, 0.0, 4.0], [4.0, 0.0, 4.0]]), 0.25, None);
            let of = |paint: u8| t.mesh.tris.iter().enumerate().filter(|x| x.1.attr == [paint]).map(|x| len(&area_vec(&t.mesh, x.0 as u32))).sum::<f64>();
            let all = [(a + b) * 2.0, (8.0 - a - b) * 2.0];
            // The band has as much of each as lies under it.
            let gone = 0.25 * (a + (b - a) * 0.25 / 8.0);
            assert!((of(1) - all[0] + gone).abs() < 1e-6 && (of(2) - all[1] + 1.0 - gone).abs() < 1e-6, "{} {}", of(1), of(2));
        }
        // A bent face whose picture is no plain map of its four corners: each half has its own.
        let uv = [[0.0, 0.0], [1.0, 0.1], [0.7, 1.2], [-0.2, 0.9]];
        let p = [[0.0, 0.0, 4.0], [4.0, 0.0, 4.0], [4.0, 4.0, 4.6], [0.0, 4.0, 4.0]];
        let tri = |k: [usize; 3]| {
            let normal = unit(&newell(&k.map(|k| p[k])));
            Poly { corners: k.iter().map(|k| Corner { pos: p[*k], uv: uv[*k], normal, extra: vec![0] }).collect(), attr: vec![3] }
        };
        let low = |k: usize| [p[k][0], p[k][1], 0.0];
        let mut faces: Vec<Poly> = (0..4).map(|k| {
            let q = (k + 1) % 4;
            let l = vec![low(k), low(q), p[q], p[k]];
            let normal = unit(&newell(&l));
            Poly { corners: l.iter().map(|p| Corner { pos: *p, uv: [p[0] + p[1], p[2]], normal, extra: vec![0] }).collect(), attr: vec![0] }
        }).collect();
        for halves in [[[0, 1, 2], [0, 2, 3]], [[0, 1, 3], [1, 2, 3]]] {
            faces.truncate(4);
            faces.extend(halves.map(tri));
            let m = to_mesh(&faces_from_corners(&faces, "test").unwrap());
            for rim in [&[p[0], p[1]][..], &[p[0], p[1], p[2], p[3], p[0]]] {
                let (_, t) = cut(&m, &line(&m, rim), 0.3, None);
                assert!(t.mesh.tris.iter().any(|t| t.attr == [3]));
            }
        }
    }

    #[test]
    fn a_strip_has_a_section_where_a_face_changes_its_look() {
        // The line between the paints leaves the edge at x = 1 and crosses the strip's line at 1.125.
        let m = to_mesh(&two_tops(1.0, 3.0));
        let (_, t) = cut(&m, &line(&m, &[[0.0, 0.0, 4.0], [1.0, 0.0, 4.0], [4.0, 0.0, 4.0]]), 0.25, None);
        let there = |s: &&Section| s.ids.iter().all(|i| (t.mesh.pos[*i as usize][0] - 1.125).abs() < 1e-9);
        assert_eq!(t.strips[1][0].iter().filter(there).count(), 1, "{:?}", t.strips);
        assert_eq!((t.strips[0][0].len(), t.strips[1][0].len()), (2, 3));
        // One paint, and a picture that breaks off there.
        let mut m = m;
        for t in &mut m.tris {
            if t.attr == [2] {
                t.c.iter_mut().for_each(|c| c.uv[0] += 0.5);
            }
            t.attr = vec![0];
        }
        let (_, t) = cut(&m, &line(&m, &[[0.0, 0.0, 4.0], [1.0, 0.0, 4.0], [4.0, 0.0, 4.0]]), 0.25, None);
        assert_eq!(t.strips[1][0].len(), 3);
    }

    /// The corners of a square of 4 ft with its front side in n pieces.
    fn in_pieces(n: u32) -> Vec<[f64; 2]> {
        let mut out: Vec<[f64; 2]> = (0..n).map(|i| [4.0 * f64::from(i) / f64::from(n), 0.0]).collect();
        out.extend([[4.0, 0.0], [4.0, 4.0], [0.0, 4.0]]);
        out
    }

    #[test]
    fn links_that_go_on_in_each_other_share_a_section() {
        let m = to_mesh(&prism(&in_pieces(12), 0.0, 4.0));
        let front: Vec<Vec3> = in_pieces(12)[..13].iter().map(|p| [p[0], p[1], 4.0]).collect();
        // Every other one the other way round.
        let picked: Vec<[u32; 2]> = line(&m, &front).into_iter().enumerate().map(|(i, [a, b])| if i % 2 == 1 { [b, a] } else { [a, b] }).collect();
        let (_, t) = cut(&m, &picked, 0.25, None);
        assert!(t.outlines.is_empty() && t.strips.iter().all(|l| l.len() == 1 && l[0].len() == 2), "{:?}", t.strips);
        for i in 0..11 {
            let ([a, b], [c, d]) = (&t.strips[i][0][..], &t.strips[i + 1][0][..]) else { panic!() };
            let (end, start) = if i % 2 == 1 { (a, c) } else { (b, d) };
            assert_eq!(end.ids, [start.ids[1], start.ids[0]], "{i}");
        }
        // Round a corner that needs no closing.
        let (m, picked) = case("box_top_rim");
        let (g, t) = cut(&m, &picked, 0.25, None);
        assert!(t.outlines.is_empty());
        for n in &g.nodes {
            let at = |l: usize| {
                let end = usize::from(g.links[l].ends[1] == n.v);
                let ids = t.strips[l][0][end].ids;
                if end == 0 { ids } else { [ids[1], ids[0]] }
            };
            assert_eq!(at(n.links[0]), [at(n.links[1])[1], at(n.links[1])[0]]);
        }
    }

    #[test]
    fn a_corners_lines_may_cross_past_a_short_piece() {
        let m = to_mesh(&prism(&in_pieces(30), 0.0, 4.0));
        let picked = sharp(&m);
        let (g, t) = cut(&m, &picked, 0.5, Some(3.0));
        assert_eq!(t.outlines.len(), 8);
        let long = |l: usize| distance(&m.pos[g.links[l].ends[0] as usize], &m.pos[g.links[l].ends[1] as usize]);
        assert_eq!((0..g.links.len()).filter(|l| t.strips[*l].is_empty()).map(long).filter(|x| *x > 0.2).count(), 0);
        // Four at each end of both sides that are in pieces.
        assert_eq!(t.strips.iter().filter(|l| l.is_empty()).count(), 16);
    }

    #[test]
    fn a_strip_runs_out_and_begins_again() {
        let (m, picked) = case("half_an_edge");
        let (g, t) = cut(&m, &picked, 0.3, None);
        let stop = g.nodes.iter().find(|n| n.kind == NodeKind::Stop).unwrap().v;
        assert_eq!(t.strips[0][0].iter().filter(|s| s.ids == [stop; 2] && s.segments == 0).count(), 1);
        // No room at a place in the middle.
        let (m, picked) = case("box_one");
        let around = Around::of(&m);
        let g = graph_of(&m, &around, &picked);
        let o = asked(0.5, None);
        let w = widths(&m, &around, &g, &o, &[crate::build::hull::bevel::one::room::Tight { p: [2.0, 0.0, 4.0], ft: 0.0 }]);
        let t = trimmed(&m, &around, &g, &w, "test").unwrap();
        told(&m, &g, &t).unwrap();
        let [a, b] = &t.strips[0][..] else { panic!("{:?}", t.strips) };
        assert_eq!((a.last().unwrap().ids, a.last().unwrap().ft), (b[0].ids, 0.0));
        assert!(distance(&t.mesh.pos[b[0].ids[0] as usize], &[2.0, 0.0, 4.0]) < 1e-9);
    }

    #[test]
    fn an_edge_that_runs_into_a_wall_flush_with_it_is_closed_there() {
        // A step: its upper front edge ends at a wall whose front goes on from the step's own.
        let side = [[0.0, 0.0], [8.0, 0.0], [8.0, 4.0], [4.0, 4.0], [4.0, 2.0], [0.0, 2.0]];
        let at = |p: &[f64; 2], y: f64| [p[0], y, p[1]];
        let mut faces: Vec<Vec<Vec3>> = vec![side.iter().map(|p| at(p, 0.0)).collect(), side.iter().rev().map(|p| at(p, 4.0)).collect()];
        faces.extend((0..6).map(|k| (side[k], side[(k + 1) % 6])).map(|(p, q)| vec![at(&q, 0.0), at(&p, 0.0), at(&p, 4.0), at(&q, 4.0)]));
        let m = to_mesh(&solid(&faces));
        let foot = [4.0, 0.0, 2.0];
        let (g, t) = cut(&m, &line(&m, &[[0.0, 0.0, 2.0], foot]), 0.5, Some(3.0));
        let [(n, ring)] = &t.outlines[..] else { panic!("{:?}", t.outlines) };
        assert_eq!((g.nodes[*n].v, ring.len(), strips_of(ring)), (id(&m, foot), 3, 1));
        assert!(ring.iter().any(|s| s.id == id(&m, foot)));
    }

    #[test]
    fn a_joined_face_that_bends_stays_one() {
        let m = to_mesh(&form(12));
        // The rim at the far end, and all of the form's sides one joined face.
        let mut m = m;
        let sides: Vec<usize> = (0..m.tris.len()).filter(|i| area_vec(&m, *i as u32)[1].abs() < 0.9 * len(&area_vec(&m, *i as u32))).collect();
        let g = m.tris[sides[0]].face;
        for i in sides {
            m.tris[i].group = g;
        }
        let picked = select_edges(&m, &EdgeSelector::SharperThanDeg { sharper_than_deg: 60.0, within: None }, "test").unwrap();
        let (_, t) = cut(&m, &picked, 0.5, None);
        let groups: HashSet<u32> = (0..t.mesh.tris.len()).filter(|i| area_vec(&t.mesh, *i as u32)[1].abs() < 0.9 * len(&area_vec(&t.mesh, *i as u32))).map(|i| t.mesh.tris[i].group).collect();
        assert_eq!(groups.len(), 1);
    }

    #[test]
    fn two_lines_come_to_a_plain_edge_between_them_in_one_place() {
        // At the front left corner of its base the left edge is plain, between the front edge and the one that leads up.
        let (m, _) = case("pyramid4_all");
        let (corner, top) = ([-2.0, -2.0, 0.0], [0.0, 0.0, 4.0]);
        let (g, t) = cut(&m, &[line(&m, &[[2.0, -2.0, 0.0], corner])[0], line(&m, &[corner, top])[0]], 0.056, None);
        assert!(t.outlines.iter().all(|(n, _)| g.nodes[*n].v != id(&m, corner)));
        // Square off the edge that leads up, whose cosine there is one over the root of 6, a line 0.056 ft off comes to it a little further
        // out than square off the front edge: both come to it in the nearer place.
        let there = [-2.0, -2.0 + 0.056, 0.0];
        assert!(t.mesh.pos[m.pos.len()..].iter().any(|p| distance(p, &there) < 1e-9), "{there:?}");
    }

    #[test]
    fn lines_meet_on_a_plain_edge_past_its_first_piece() {
        // The upright between two sides of a block, in pieces of 0.2 ft.
        let ring = |z: f64| [[0.0, 0.0, z], [4.0, 0.0, z], [4.0, 4.0, z], [0.0, 4.0, z]];
        let cuts: Vec<f64> = (0..=20).map(|i| 0.2 * f64::from(i)).collect();
        let mut faces: Vec<Vec<Vec3>> = vec![ring(0.0).into_iter().rev().collect(), ring(4.0).to_vec()];
        for w in cuts.windows(2) {
            let (a, b) = (ring(w[0]), ring(w[1]));
            faces.extend((0..4).map(|k| vec![a[k], a[(k + 1) % 4], b[(k + 1) % 4], b[k]]));
        }
        let m = to_mesh(&solid(&faces));
        let top = ring(4.0);
        let (_, t) = cut(&m, &line(&m, &[top[0], top[1], top[2], top[3], top[0]]), 0.5, None);
        assert!(t.outlines.is_empty());
        assert_eq!(t.mesh.pos[m.pos.len()..].iter().filter(|p| (p[2] - 3.5).abs() < 1e-9).count(), 4);
    }

    #[test]
    fn a_round_rim_leads_back_to_itself() {
        let round: Vec<[f64; 2]> = (0..60).map(|i| f64::from(i) * 6.0 * DEG).map(|a| [2.0 * cos(a), 2.0 * sin(a)]).collect();
        let m = to_mesh(&prism(&round, 0.0, 4.0));
        let rim: Vec<Vec3> = round.iter().chain(&round[..1]).map(|p| [p[0], p[1], 4.0]).collect();
        let (_, t) = cut(&m, &line(&m, &rim), 0.25, None);
        assert!(t.outlines.is_empty() && t.strips.iter().all(|l| l.len() == 1 && l[0].len() == 2));
        assert_eq!(t.strips[0][0][0].ids, t.strips[59][0][1].ids);
    }

    #[test]
    fn a_hole_the_room_missed_is_found_by_the_lines() {
        // Strips as wide as the edges are asked for, whatever room there is: the window beside the edge is 0.25 ft away.
        let (m, picked) = case("cut_beside_edge");
        let around = Around::of(&m);
        let g = graph_of(&m, &around, &picked);
        let w = [vec![Width { at: 0.0, ft: 0.5, segments: 3 }, Width { at: 8.0, ft: 0.5, segments: 3 }]];
        let why = trimmed(&m, &around, &g, &w, "test").err().unwrap().remove(0);
        assert!(why.at[0] > 2.9 && why.at[0] < 5.1 && why.at[1] < 1.6, "{why:?}");
        assert!(trim(&m, &around, &g, &w, "test").is_err());
    }

    /// A solid that stands on the ground under the faces `top`, whose common outline is `rim`, all counter-clockwise from above.
    fn under(rim: &[Vec3], mut top: Vec<Vec<Vec3>>) -> HullMesh {
        let low = |p: &Vec3| [p[0], p[1], 0.0];
        top.push(rim.iter().rev().map(low).collect());
        top.extend((0..rim.len()).map(|k| (rim[k], rim[(k + 1) % rim.len()])).map(|(p, q)| vec![low(&p), low(&q), q, p]));
        to_mesh(&solid(&top))
    }

    #[test]
    fn a_line_goes_along_a_seam_and_over_a_corner_beside_it() {
        // A front panel of 0.5 ft with three behind it, and a line 0.6 mm before the seam.
        let at = |x: f64, y: f64| [x, y, 1.0];
        let across = [0.0, 2.7, 5.3, 8.0];
        let mut top = vec![[at(0.0, 0.0), at(8.0, 0.0)].into_iter().chain(across.iter().rev().map(|x| at(*x, 0.5))).collect::<Vec<_>>()];
        top.extend(across.windows(2).map(|w| vec![at(w[0], 0.5), at(w[1], 0.5), at(w[1], 4.0), at(w[0], 4.0)]));
        let rim: Vec<Vec3> = [at(0.0, 0.0), at(8.0, 0.0), at(8.0, 0.5)].into_iter().chain(across.iter().rev().map(|x| at(*x, 4.0))).chain([at(0.0, 0.5)]).collect();
        let m = under(&rim, top);
        let (_, t) = cut(&m, &line(&m, &[at(0.0, 0.0), at(8.0, 0.0)]), 0.498, None);
        assert!(t.strips[0][0].iter().all(|s| s.ft == 0.498), "{:?}", t.strips);
        let border: HashSet<u32> = open(&t.mesh).into_iter().flatten().collect();
        assert!(across.iter().all(|x| border.contains(&id(&m, at(*x, 0.5)))));
        // Four triangles that bend a little, the one behind with a corner of 120 degrees 2.3 mm before the line.
        let (a, b, c, d) = ([0.0, 0.0, 1.0], [8.0, 0.0, 1.0], [8.0, 4.0, 1.1], [0.0, 4.0, 1.1]);
        let (tip, r, l) = ([4.0, 0.4925, 1.0], [8.0, 2.8, 1.1], [0.0, 2.8, 1.1]);
        let m = under(&[a, b, r, c, d, l], vec![vec![a, b, tip], vec![b, r, tip], vec![tip, r, l], vec![a, tip, l], vec![l, r, c, d]]);
        let (_, t) = cut(&m, &line(&m, &[a, b]), 0.5, None);
        assert!(t.strips[0][0].iter().all(|s| s.ft == 0.5), "{:?}", t.strips);
        assert!(open(&t.mesh).iter().flatten().any(|v| *v == id(&m, tip)));
    }

    #[test]
    fn a_triangle_without_area_goes_with_the_band() {
        let at = |x: f64, y: f64| [x, y, 1.0];
        let (a, b, c, d) = (at(0.0, 0.0), at(8.0, 0.0), at(8.0, 4.0), at(0.0, 4.0));
        let [p, q, r] = [3.0, 4.0, 5.0].map(|x| at(x, 0.2));
        // The front face has a straight side where the one behind has a point more, and a triangle on one line fills it up.
        let mut m = under(&[a, b, c, d], vec![vec![a, b, r, p], vec![a, p, q, r, b, c, d]]);
        let filled = MeshTri { v: [p, q, r].map(|x| id(&m, x)), group: NO_GROUP, quad_of: None, face: m.tris.len() as u32, ..m.tris[0].clone() };
        m.tris.push(filled);
        assert!(open(&m).is_empty());
        let picked = line(&m, &[a, b]);
        let around = Around::of(&m);
        let g = graph_of(&m, &around, &picked);
        let w = [vec![Width { at: 0.0, ft: 0.5, segments: 1 }, Width { at: 8.0, ft: 0.5, segments: 1 }]];
        let t = trimmed(&m, &around, &g, &w, "test").unwrap();
        told(&m, &g, &t).unwrap();
        assert!((area_at(&t.mesh, 2, 1.0) - 28.0).abs() < 1e-9);
    }

    /// A block of 4 ft whose right side has a square opening of 0.05 ft, 0.1 ft off its top and its front, and `more` faces there. With
    /// `filled` the opening has a point more on each of its sides, and a triangle without area fills the side up to it.
    fn opened(more: impl Fn([Vec3; 4], &mut Vec<Vec<Vec3>>), filled: bool) -> HullMesh {
        let ring = [[4.0, 0.1, 3.85], [4.0, 0.15, 3.85], [4.0, 0.15, 3.9], [4.0, 0.1, 3.9]];
        let mut faces = block([0.0; 3], [4.0; 3]);
        let side = faces.remove(3);
        let halfway = |k: usize| mid(&ring[k], &ring[(k + 1) % 4]);
        faces.extend(frame([side[0], side[1], side[2], side[3]], ring).enumerate().map(|(k, mut f)| {
            if filled {
                f.insert(3, halfway(k));
            }
            f
        }));
        more(ring, &mut faces);
        let mut m = to_mesh(&solid(&faces));
        for k in (0..4).filter(|_| filled) {
            let v = [ring[k], ring[(k + 1) % 4], halfway(k)].map(|x| id(&m, x));
            let t = MeshTri { v, group: NO_GROUP, quad_of: None, face: m.tris.len() as u32, ..m.tris[0].clone() };
            m.tris.push(t);
        }
        assert!(open(&m).is_empty());
        m
    }

    #[test]
    fn what_stands_in_the_corner_an_end_cuts_off_is_named() {
        // A post 1 ft long.
        let post = |ring: [Vec3; 4], faces: &mut Vec<Vec<Vec3>>| {
            let top = ring.map(|p| [5.0, p[1], p[2]]);
            faces.extend(walls(ring, top));
            faces.push(top.to_vec());
        };
        // A hole that goes in there and comes out at the bottom.
        let hole = |ring: [Vec3; 4], faces: &mut Vec<Vec<Vec3>>| {
            let bend = [3.45, 3.45, 3.4, 3.4];
            let [inner, out] = [None, Some(0.0)].map(|z| std::array::from_fn(|k| [bend[k], ring[k][1], z.unwrap_or(ring[k][2])]));
            faces.extend(walls(ring, inner).chain(walls(inner, out)));
            let bottom = faces.remove(0);
            faces.extend(frame([bottom[0], bottom[1], bottom[2], bottom[3]], [out[2], out[1], out[0], out[3]]));
        };
        let near = |h: &Halt| distance(&h.at, &[4.0, 0.125, 3.875]) < 0.1;
        let mut wrong = vec![];
        for (what, m) in [("a post", opened(post, false)), ("a post on filled sides", opened(post, true)), ("a hole", opened(hole, false))] {
            // The far one first in the list.
            let picked = [line(&m, &[[0.0, 4.0, 0.0], [0.0, 4.0, 4.0]]), line(&m, &[[0.0, 0.0, 4.0], [4.0, 0.0, 4.0]])].concat();
            match done(&m, &picked, &asked(0.5, Some(1.0))) {
                Err(h) if near(&h) => {}
                Err(h) => wrong.push(format!("{what}: {} at {:?}", h.why, h.at)),
                Ok(_) => wrong.push(format!("{what}: cut off")),
            }
            // A bevel too narrow to come to it.
            wrong.extend(done(&m, &picked, &asked(0.15, Some(1.0))).err().map(|h| format!("{what}, narrow: {} at {:?}", h.why, h.at)));
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn at_every_corner_the_border_is_told() {
        let mut wrong = vec![];
        for (name, faces, sel, width) in corners20() {
            let m = to_mesh(&faces);
            let picked = select_edges(&m, &sel, "test").unwrap();
            let turned: Vec<[u32; 2]> = picked.iter().rev().enumerate().map(|(i, [a, b])| if i % 2 == 0 { [*b, *a] } else { [*a, *b] }).collect();
            for (wide, segments) in [(width, None), (0.3 * width, Some(3.0)), (3.0 * width, Some(1.0))] {
                for picked in [&picked, &turned] {
                    match done(&m, picked, &asked(wide, segments)) {
                        Err(h) => wrong.push(format!("{name} at {wide}: {} at {:?}", h.why, h.at)),
                        Ok((g, t)) => wrong.extend(told(&m, &g, &t).err().map(|e| format!("{name} at {wide}: {e}"))),
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{} of 120:\n{}", wrong.len(), wrong.join("\n"));
    }
}
