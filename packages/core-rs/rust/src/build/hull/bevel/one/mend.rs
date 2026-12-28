// SPDX-License-Identifier: MIT
//! Looks at what a bevel made (one.rs), and where it isn't sound has it made again, narrower at that place alone. Nothing here is ported
//! from the game. Units are feet.
//!
//! **Sound** is a bevel that leaves the surface nowhere folded (sound.rs), no strip turned over, and nothing open that wasn't: on the rim
//! of an open part a strip has its own end, and only there may an open edge be new. The pieces refuse much by themselves, but only this
//! look counts.
//!
//! **All at once, or a piece alone.** All edges are made at once, and where that isn't sound all hard places are mended at once and all is
//! made again. So however many there are, it takes as many tries as the hardest one. Where only few are left, each is mended on a piece of
//! the part, with all that lies near it (`Piece`), and the whole waits for none of them. What holds on the piece is tried on the whole.
//!
//! **A hard place** (`Spot`). The piece that refuses, or this look, names it, and all there are at once. Every strip whose lines can come
//! there gets less than it had (`EASE`), the narrowest of them counting for all, and widens again beside the place as the room lets it
//! (room.rs). A trouble that runs along an edge, as something close behind the surface may, comes as a row of places: the strip gets one
//! width all along it, or it would go in and out from each to the next. After MOST_ROUNDS, or where it has the least width already, a
//! strip runs out there and begins again behind it, and the others there get their width back. Where that doesn't help either, that
//! stretch of the edge stays sharp.
//!
//! What is tried is counted (MOST_WORK). When that is used up, the places that still fail lose their edges at once: first a stretch, then
//! whatever is near, further round them each time.

use crate::build::hull::bevel::checks::CROSSED_WIDTHS;
use crate::build::hull::bevel::one::graph::Graph;
use crate::build::hull::bevel::one::room::{LEAST_SHARE, Lid, Tight, Width, joint};
use crate::build::hull::bevel::one::{Made, Plan, Ready, Work, runs_of};
use crate::build::hull::bevel::one::sound::Skin;
use crate::build::hull::kernel::{HullMesh, MeshTri, NO_GROUP, SNAP_FT, Tri, TriGrid, edge_uses, segment_distance};
use crate::build::hull::surface_walk::{Around, key_of, on_segment};
use crate::geometry::normals::Welder;
use crate::geometry::rasterise::FUZZ;
use crate::vec3::{Vec3, distance, distance2_to_segment, lerp};
use std::collections::{BTreeSet, HashMap, HashSet};

/// How far from the edges the mesh is made ready, in widths.
pub(super) const NEAR_WIDTHS: f64 = 3.0;
/// A piece has all edges no further from its hard places than this, in widths, and all of the surface no further from those edges than
/// ROUND_WIDTHS: two strips have less than two widths between them, each reaching out as far as its square end does.
const PIECE_WIDTHS: f64 = 5.0;
const ROUND_WIDTHS: f64 = 6.0;
/// What a piece finds out counts no further from its places than this, in widths. Places no further from each other are of one piece.
const HEAP_WIDTHS: f64 = 3.0;
/// Pieces are taken where all of them, so many times over, are less work than one more look at all of the part.
const PIECE_TRIES: usize = 4;
/// How far off the old rim, or off a strip's end, an open edge may lie and still be on it.
const ON_RIM_FT: f64 = 10.0 * FUZZ;

/// How much of its width a strip keeps at a place where it wasn't sound, the first times and after GENTLY of them, and how often it is made
/// narrower there: down to the least width.
const EASE: f64 = 0.7;
const EASE_MORE: f64 = 0.5;
const GENTLY: usize = 3;
const MOST_ROUNDS: usize = 6;
/// Faults this near each other, in widths, are at one place.
const SPOT_WIDTHS: f64 = 1.0;
/// How far from its edge a strip's line may lie, in widths: along the edge; and at an end, where it runs out to a plain edge that leads
/// on past the corner.
const REACH: f64 = 1.5;
const END_REACH: f64 = 4.0;
/// An edge is parted beside a hard place only where this many widths are left of it.
const KEPT_WIDTHS: f64 = 4.0;
/// Widths no further apart than this share are the same.
const SAME_SHARE: f64 = 0.01;
/// The most work, in triangles looked at, and at least so many looks at all of it. An edge to bevel counts as EDGE_WORK triangles.
/// MOST_WORK takes not quite a second. After HARD_END times as much whole edges are left where it still fails.
const MOST_WORK: usize = 60_000;
const HARD_END: usize = 2;
const LEAST_LOOKS: usize = 16;
const EDGE_WORK: usize = 20;

/// The part as it was before its bevel, to look at the bevel against.
pub(super) struct Soundness {
    skin: Skin,
    /// How near a place triangles may go through each other as they did before.
    near: f64,
    /// Its open edges: by their ends, and as pairs of these places' numbers.
    rim: Vec<[Vec3; 2]>,
    places: Welder,
    pairs: HashSet<(u32, u32)>,
}

impl Soundness {
    pub(super) fn of(m: &HullMesh, width: f64) -> Soundness {
        let mut places = Welder::new();
        let rim = open_edges(m);
        let pairs = rim.iter().map(|[a, b]| key_of(places.id(a), places.id(b))).collect();
        Soundness { skin: Skin::of(m), near: CROSSED_WIDTHS * width, rim, places, pairs }
    }

    /// Where a mesh made of the part is folded, or open though the part was closed.
    pub(super) fn fold(&self, m: &HullMesh) -> Option<Vec3> {
        self.skin.fold(m, self.near)
    }

    /// Where a bevel isn't sound; nowhere where it is.
    /// One that runs along a line is told by places a width apart.
    pub(super) fn faults(&self, made: &Made) -> Vec<Vec3> {
        if !made.turned.is_empty() {
            return made.turned.clone();
        }
        let step = self.near / CROSSED_WIDTHS;
        // Further from every strip than its lines go it can't have made anything.
        let at_work = |[p, q]: &[Vec3; 2]| made.plan.strips.iter().any(|[a, b]| segment_distance(p, q, a, b).d <= END_REACH * step);
        let open = self.opened(&made.mesh, &made.ends);
        let lines = if open.is_empty() { self.skin.folds(&made.mesh, self.near, &at_work) } else { open };
        let places: Vec<Vec3> = lines.iter().flat_map(|[a, b]| {
            let n = (distance(a, b) / step).ceil() as usize;
            (0..=n).map(move |i| lerp(a, b, i as f64 / n.max(1) as f64))
        }).collect();
        places
    }

    /// Whether a mesh made ready of the part can be told from the part by none of this.
    pub(super) fn takes(&self, m: &HullMesh) -> bool {
        self.opened(m, &[]).is_empty() && self.fold(m).is_none()
    }

    /// Whether a place wasn't one of the part's.
    pub(super) fn is_new(&self, p: &Vec3) -> bool {
        !self.skin.has(p)
    }

    /// Whether both places lie on one old open edge.
    fn on_rim(&self, places: [&Vec3; 2]) -> bool {
        let on = |[a, b]: &[Vec3; 2]| places.iter().all(|p| distance2_to_segment(p, a, b) <= ON_RIM_FT * ON_RIM_FT);
        matches!(places.map(|p| self.places.find(p)), [Some(a), Some(b)] if self.pairs.contains(&key_of(a, b))) || self.rim.iter().any(on)
    }

    /// The open edges that a bevel has no right to. `ends`: the points of the ends of strips and of the corners on a rim.
    fn opened(&self, m: &HullMesh, ends: &[Vec<Vec3>]) -> Vec<[Vec3; 2]> {
        if self.rim.is_empty() {
            return vec![];
        }
        // A strip that comes to the rim ends there from one of its lines to the other.
        let ends: Vec<&Vec<Vec3>> = ends.iter().filter(|l| [&l[0], &l[l.len() - 1]].iter().all(|p| self.on_rim([p, p]))).collect();
        let of_end = |[a, b]: &[Vec3; 2]| {
            let has = |l: &[Vec3], p: &Vec3| l.windows(2).any(|w| distance2_to_segment(p, &w[0], &w[1]) <= ON_RIM_FT * ON_RIM_FT);
            ends.iter().any(|l| has(l, a) && has(l, b))
        };
        open_edges(m).into_iter().filter(|e| !self.on_rim([&e[0], &e[1]]) && !of_end(e)).collect()
    }
}

/// The edges with a triangle on one side alone, by their ends.
fn open_edges(m: &HullMesh) -> Vec<[Vec3; 2]> {
    edge_uses(m).iter().filter(|(_, l)| l.len() == 1).map(|(k, _)| [k.0, k.1].map(|v| m.pos[v as usize])).collect()
}

/// What is known of one hard place, or of a row of them along an edge.
#[derive(Clone)]
struct Spot {
    /// The place, twice; or from where to where on the edge the row goes.
    at: [Vec3; 2],
    /// How often it was made narrower there since an edge was left out last.
    rounds: usize,
    /// Places of edges, each twice, and stretches, with the width there.
    tight: Vec<([Vec3; 2], f64)>,
    /// Something was done about it in this round.
    now: bool,
}

/// Faults that lie along one edge, no further apart than one place is wide.
struct Row {
    /// The edge, by its number among the runs, and from where to where on it.
    run: usize,
    at: [f64; 2],
    /// The first of them, and the strips there.
    p: Vec3,
    beside: Vec<Beside>,
}

/// The edges as far as they are mended.
#[derive(Default)]
struct Edges {
    own: Vec<[u32; 2]>,
    spots: Vec<Spot>,
    /// Edges, or pieces of them, that stay sharp for the sake of the others.
    left: Vec<Vec<[u32; 2]>>,
}

/// Some hard places near each other with all that lies near them, as a part by itself: the edges there, and the surface round these. Its
/// points are numbered in the order they have in the whole.
struct Piece<'b> {
    work: Work<'b>,
    edges: Edges,
    places: Vec<Vec3>,
}

/// A link near a hard place: how far off, how far along it from its first end, and its strip's width there.
struct Beside {
    link: usize,
    off: f64,
    at: f64,
    ft: f64,
}

struct Mender<'a, 'b> {
    work: &'a mut Work<'b>,
    sound: &'a Soundness,
    /// How much was looked at, and how much may be, in triangles (MOST_WORK).
    looked: usize,
    most: usize,
    /// Where it failed last.
    stuck: Option<Vec3>,
}

impl<'b> Mender<'_, 'b> {
    /// How much one look at all of it is.
    fn look(&self, edges: &Edges) -> usize {
        self.work.m().tris.len() + EDGE_WORK * edges.own.len()
    }

    /// The edges beveled at once as they stand, and `others` that can't be: None where no strip has room. Else the places that aren't sound.
    fn attempt(&mut self, edges: &Edges, others: &[[u32; 2]]) -> Result<Option<Made>, (Plan, Vec<Vec3>)> {
        self.looked += self.look(edges);
        let tight: Vec<([Vec3; 2], f64)> = edges.spots.iter().flat_map(|s| s.tight.iter().copied()).collect();
        let plan = self.work.plan(&[&edges.own, others].concat(), &tight);
        if plan.widths.iter().flatten().all(|w| w.ft <= 0.0) {
            return Ok(None);
        }
        let failed = match self.work.make(plan) {
            Ok(made) => {
                let places = self.sound.faults(&made);
                if places.is_empty() {
                    return Ok(Some(made));
                }
                (made.plan, places)
            }
            Err(x) => x,
        };
        self.stuck = failed.1.first().copied().or(self.stuck);
        Err(failed)
    }

    /// Mends the edges until they are sound. None where nothing of them can be made.
    fn settle(&mut self, edges: &mut Edges, others: &[[u32; 2]]) -> Option<Made> {
        let mut far = 1.0;
        while !edges.own.is_empty() {
            let (plan, mut places) = match self.attempt(edges, others) {
                Ok(made) => return made,
                Err(x) => x,
            };
            if self.looked >= HARD_END * self.most {
                self.drop_near(edges, &plan, &places, far);
                far *= 2.0;
                continue;
            }
            for piece in self.pieces(edges, &plan, &places) {
                let near = piece.near(self.work.o.width);
                if self.settle_piece(piece, edges) {
                    places.retain(|p| !near(p));
                }
            }
            if !places.is_empty() && !self.ease(edges, &plan, &places, self.looked >= self.most) {
                return None;
            }
        }
        None
    }

    /// Leaves all edges that lie within so many widths of places which aren't sound, and those nearest to them in any case.
    fn drop_near(&self, edges: &mut Edges, plan: &Plan, places: &[Vec3], widths: f64) {
        let own: Vec<[Vec3; 2]> = plan.graph.links.iter().map(|l| l.ends.map(|v| self.work.pos(v))).collect();
        let mut gone: BTreeSet<usize> = BTreeSet::new();
        for p in places {
            let off: Vec<f64> = own.iter().map(|[a, b]| distance2_to_segment(p, a, b).sqrt()).collect();
            let least = off.iter().fold(f64::INFINITY, |n, x| n.min(*x)) + SNAP_FT;
            gone.extend((0..off.len()).filter(|l| off[*l] <= least.max(widths * self.work.o.width)));
        }
        let keys: HashSet<(u32, u32)> = gone.iter().map(|l| plan.graph.links[*l].ends).map(|e| key_of(e[0], e[1])).collect();
        let (out, kept): (Vec<[u32; 2]>, Vec<[u32; 2]>) = edges.own.iter().partition(|e| keys.contains(&key_of(e[0], e[1])));
        edges.own = kept;
        edges.left.extend(out.into_iter().map(|e| vec![e]));
    }

    /// The pieces to mend places on; none where one more look at all of the part is less work.
    fn pieces(&self, edges: &Edges, plan: &Plan, places: &[Vec3]) -> Vec<Piece<'b>> {
        let width = self.work.o.width;
        let mut heaps: Vec<Vec<Vec3>> = vec![];
        for p in places {
            let is_near = |h: &Vec<Vec3>| h.iter().any(|q| distance(p, q) <= HEAP_WIDTHS * width);
            let (near, mut rest): (Vec<Vec<Vec3>>, Vec<Vec<Vec3>>) = heaps.into_iter().partition(is_near);
            rest.push(near.into_iter().flatten().chain([*p]).collect());
            heaps = rest;
        }
        let m = self.work.m();
        if PIECE_TRIES * EDGE_WORK * heaps.len() > self.look(edges) {
            return vec![];
        }
        let shapes: Vec<Tri> = m.tris.iter().map(|t| t.v.map(|v| m.pos[v as usize])).collect();
        let grid = TriGrid::new(&shapes);
        let mut faces: HashMap<u32, Vec<u32>> = HashMap::new();
        (0..).zip(&m.tris).filter(|(_, t)| t.group != NO_GROUP).for_each(|(i, t)| faces.entry(t.group).or_default().push(i));
        let (mut out, mut work) = (vec![], 0);
        for h in heaps {
            let near = |l: &usize| {
                let [a, b] = plan.graph.links[*l].ends.map(|v| m.pos[v as usize]);
                h.iter().any(|p| distance2_to_segment(p, &a, &b) <= (PIECE_WIDTHS * width).powi(2))
            };
            let links: Vec<[u32; 2]> = (0..plan.graph.links.len()).filter(near).map(|l| plan.graph.links[l].ends).collect();
            let piece = self.piece(edges, links, h, &grid, &faces);
            work += piece.work.m().tris.len() + EDGE_WORK * piece.edges.own.len();
            if PIECE_TRIES * work > self.look(edges) {
                return vec![];
            }
            out.push(piece);
        }
        out
    }

    /// These edges and what lies round them as a part. `faces`: the triangles of one face each, which stay together.
    fn piece(&self, edges: &Edges, own: Vec<[u32; 2]>, places: Vec<Vec3>, grid: &TriGrid, faces: &HashMap<u32, Vec<u32>>) -> Piece<'b> {
        let (m, far) = (self.work.m(), ROUND_WIDTHS * self.work.o.width);
        let ends: Vec<[Vec3; 2]> = own.iter().map(|e| e.map(|v| m.pos[v as usize])).collect();
        let mut tris: BTreeSet<u32> = BTreeSet::new();
        for [a, b] in &ends {
            // By short pieces: the box of a long edge that goes aslant is large.
            let n = (distance(a, b) / far).ceil().max(1.0) as usize;
            for k in 0..n {
                let [p, q] = [k, k + 1].map(|k| lerp(a, b, k as f64 / n as f64));
                tris.extend(grid.near(&std::array::from_fn(|k| p[k].min(q[k]) - far), &std::array::from_fn(|k| p[k].max(q[k]) + far)));
            }
        }
        let whole: BTreeSet<u32> = tris.iter().map(|i| m.tris[*i as usize].group).filter(|g| *g != NO_GROUP).collect();
        tris.extend(whole.iter().flat_map(|g| &faces[g]));
        let halves: Vec<u32> = tris.iter().filter_map(|i| m.tris[*i as usize].quad_of).collect();
        tris.extend(halves);
        let points: BTreeSet<u32> = tris.iter().flat_map(|i| m.tris[*i as usize].v).chain(own.iter().flatten().copied()).collect();
        let points: Vec<u32> = points.into_iter().collect();
        let now = |v: u32| points.binary_search(&v).map_or(0, |k| k as u32);
        let place: HashMap<u32, u32> = tris.iter().zip(0..).map(|(i, k)| (*i, k)).collect();
        let tri = |i: &u32| { let t = &m.tris[*i as usize]; MeshTri { v: t.v.map(now), quad_of: t.quad_of.map(|q| place[&q]), ..t.clone() } };
        let mesh = HullMesh { pos: points.iter().map(|v| m.pos[*v as usize]).collect(), tris: tris.iter().map(tri).collect() };
        let own: Vec<[u32; 2]> = own.iter().map(|e| e.map(now)).collect();
        let near = |s: &&Spot| ends.iter().any(|[a, b]| segment_distance(&s.at[0], &s.at[1], a, b).d <= far);
        let edges = Edges { spots: edges.spots.iter().filter(near).cloned().collect(), own: own.clone(), left: vec![] };
        let work = Work {
            around: Around::of(&mesh),
            depths: self.work.depths.of_edges(&own.iter().map(|e| (e.map(|v| points[v as usize]), *e)).collect::<Vec<_>>()),
            ready: Ready { mesh, asked: own.len(), shared: vec![], edges: own.into_iter().zip(0..).collect() },
            ..*self.work
        };
        Piece { work, edges, places }
    }

    /// Mends the places of a piece on it, and tells the edges of the whole what came of it. Whether anything did.
    fn settle_piece(&mut self, piece: Piece<'b>, edges: &mut Edges) -> bool {
        let near = piece.near(self.work.o.width);
        let Piece { mut work, edges: mut own, .. } = piece;
        let sound = Soundness::of(work.m(), work.o.width);
        let mut m = Mender { work: &mut work, sound: &sound, looked: 0, most: 0, stuck: None };
        m.most = LEAST_LOOKS * m.look(&own);
        let mut any = false;
        while !own.own.is_empty() && m.looked < HARD_END * m.most {
            // Far from its places the piece is another thing than the whole.
            let Err((plan, places)) = m.attempt(&own, &[]) else { break };
            if !places.iter().any(&near) || !m.ease(&mut own, &plan, &places, m.looked >= m.most) {
                break;
            }
            any = true;
        }
        self.looked += m.looked;
        if any {
            edges.spots.retain(|s| !s.at.iter().any(&near));
            edges.spots.extend(own.spots.into_iter().filter(|s| s.at.iter().any(&near)));
            for l in own.left {
                let l: Vec<[Vec3; 2]> = l.iter().map(|e| e.map(|v| work.pos(v))).collect();
                if l.iter().any(|[a, b]| near(a) || near(b) || near(&lerp(a, b, 0.5))) {
                    self.leave(edges, &l);
                }
            }
        }
        any
    }

    /// Leaves stretches of edges sharp, wherever the edges they lie on have been parted by now.
    fn leave(&mut self, edges: &mut Edges, stretches: &[[Vec3; 2]]) {
        let mut out = vec![];
        for s in stretches {
            let mut k = 0;
            while let Some([p, q]) = edges.own.get(k).copied() {
                match overlap(&[p, q].map(|v| self.work.pos(v)), s) {
                    Some(at) => out.push(self.taken_out(edges, k, [p, q], at)),
                    None => k += 1,
                }
            }
        }
        if !out.is_empty() {
            edges.left.push(out);
        }
    }

    /// Takes the stretch from and to so far along it out of an edge, number `k`, and gives it. No piece is left that is too short to be an
    /// edge.
    fn taken_out(&mut self, edges: &mut Edges, k: usize, [mut p, q]: [u32; 2], [a, b]: [f64; 2]) -> [u32; 2] {
        edges.own.remove(k);
        let long = distance(&self.work.pos(p), &self.work.pos(q));
        let (a, b) = (if a < 2.0 * SNAP_FT { 0.0 } else { a }, if long - b < 2.0 * SNAP_FT { long } else { b });
        if a > 0.0 {
            let v = self.work.part([p, q], a);
            edges.own.push([p, v]);
            p = v;
        }
        if b < long {
            let v = self.work.part([p, q], b - a);
            edges.own.push([v, q]);
            return [p, v];
        }
        [p, q]
    }

    /// Makes the edges narrower at places where they weren't sound. Where that didn't help a strip runs out there, and then the edge is left
    /// out there; the last at once where the work is `spent`. Whether there was anything to change.
    fn ease(&mut self, edges: &mut Edges, plan: &Plan, places: &[Vec3], spent: bool) -> bool {
        let g = &plan.graph;
        let links_of = |edges: &Edges| -> Vec<usize> {
            let own: HashSet<(u32, u32)> = edges.own.iter().map(|e| key_of(e[0], e[1])).collect();
            (0..g.links.len()).filter(|l| own.contains(&key_of(g.links[*l].ends[0], g.links[*l].ends[1]))).collect()
        };
        let (width, runs) = (self.work.o.width, Runs::of(self.work.m(), g));
        let mut links = links_of(edges);
        edges.spots.iter_mut().for_each(|s| s.now = false);
        let mut any = false;
        for row in self.rows(plan, &runs, &links, places) {
            // What it has come to by now, with what was known there: one place, or a stretch.
            // The nearest link is gone where it was left out for another row, and its strip with it.
            let Some(first) = row.beside.first().filter(|b| links.contains(&b.link)) else { continue };
            let mut at = row.at;
            let mut ends = if at[1] - at[0] > SPOT_WIDTHS * width { at.map(|x| runs.place(row.run, x)) } else { [row.p; 2] };
            let (mut rounds, mut had) = (0, false);
            // A stretch of another edge is another trouble, however near.
            let own = |s: &Spot| s.at[0] == s.at[1] || s.at.iter().all(|p| distance(p, &runs.place(row.run, runs.nearest(row.run, p))) <= ON_RIM_FT);
            let near = |s: &Spot, ends: &[Vec3; 2]| segment_distance(&s.at[0], &s.at[1], &ends[0], &ends[1]).d <= SPOT_WIDTHS * width;
            while let Some(k) = edges.spots.iter().position(|s| near(s, &ends) && own(s)) {
                // Several faults at one place are one.
                if edges.spots[k].now {
                    had = true;
                    break;
                }
                let s = edges.spots.swap_remove(k);
                rounds = s.rounds.max(rounds);
                if s.at[0] != s.at[1] || ends[0] != ends[1] {
                    let there = s.at.map(|p| runs.nearest(row.run, &p));
                    at = [at[0].min(there[0]).min(there[1]), at[1].max(there[0]).max(there[1])];
                    ends = at.map(|x| runs.place(row.run, x));
                } else {
                    ends = s.at;
                }
            }
            any = true;
            if had {
                continue;
            }
            let long = ends[0] != ends[1];
            let pieces = if long { runs.pieces(row.run, at) } else { vec![] };
            let over = pieces.iter().flat_map(|(l, [a, b])| least_between(&plan.widths[*l], *a, *b));
            let least = row.beside.iter().map(|b| b.ft).chain(over).fold(f64::INFINITY, f64::min);
            let mut spot = Spot { at: ends, rounds, tight: vec![], now: true };
            let lowest = LEAST_SHARE * width;
            if !spent && least > 0.0 && rounds <= MOST_ROUNDS {
                let stretches = |ft: f64| pieces.iter().map(|(l, at)| (runs.on_link(*l, *at), ft)).collect::<Vec<_>>();
                if rounds < MOST_ROUNDS && least > lowest * (1.0 + SAME_SHARE) {
                    let ft = (if rounds < GENTLY { EASE } else { EASE_MORE } * least).max(lowest);
                    let aside = row.beside.iter().filter(|b| pieces.iter().all(|p| p.0 != b.link)).map(|b| (runs.on_link(b.link, [b.at; 2]), ft));
                    spot.tight = stretches(ft).into_iter().chain(aside).collect();
                    spot.rounds = rounds + 1;
                } else {
                    // The others there have their width again.
                    spot.tight = if long { stretches(0.0) } else { vec![(runs.on_link(first.link, [first.at; 2]), 0.0)] };
                    spot.rounds = MOST_ROUNDS + 1;
                }
                edges.spots.push(spot);
                continue;
            }
            spot.rounds = 0;
            edges.spots.push(spot);
            let out = self.left_at(edges, plan, &runs, first.link, at);
            edges.left.push(out);
            links = links_of(edges);
        }
        any
    }

    /// The faults by the edges they lie along. First those that a strip comes to; only where there is none of them the nearest edge is as
    /// good as any.
    fn rows(&self, plan: &Plan, runs: &Runs, links: &[usize], places: &[Vec3]) -> Vec<Row> {
        let near = SPOT_WIDTHS * self.work.o.width;
        let mut out: Vec<Row> = vec![];
        for (p, reached) in places.iter().map(|p| (p, true)).chain(places.iter().map(|p| (p, false))) {
            if !reached && !out.is_empty() {
                break;
            }
            let beside = self.beside(plan, links, p);
            let Some(first) = beside.first().filter(|b| !reached || b.ft > 0.0) else { continue };
            let (run, x) = runs.at(first.link, first.at);
            if let Some(r) = out.iter_mut().find(|r| r.run == run && r.at[0] - near <= x && x <= r.at[1] + near) {
                // What is beside only the next one counts too, once that is a place of its own.
                if x < r.at[0] - near / 2.0 || x > r.at[1] + near / 2.0 {
                    r.beside.extend(beside);
                }
                r.at = [r.at[0].min(x), r.at[1].max(x)];
            } else if out.iter().all(|r| distance(&r.p, p) > near) {
                out.push(Row { run, at: [x; 2], p: *p, beside });
            }
        }
        out
    }

    /// The links whose strips can reach a place, the one to leave out first: of those as near as any the one that bends the most.
    fn beside(&self, plan: &Plan, links: &[usize], p: &Vec3) -> Vec<Beside> {
        let g = &plan.graph;
        let all: Vec<Beside> = links.iter().map(|&link| {
            let [a, b] = g.links[link].ends.map(|v| self.work.m().pos[v as usize]);
            let q = on_segment(p, &a, &b);
            let at = distance(&a, &q);
            Beside { link, off: distance(p, &q), at, ft: width_at(&plan.widths[link], at) }
        }).collect();
        let reaches = |b: &Beside| {
            let long = plan.widths[b.link].last().map_or(0.0, |w| w.at);
            // Round the end of an edge its line may lie far out.
            let at_end = [(0, b.at), (1, long - b.at)].iter().any(|(end, off)| *off <= b.ft && !joint(&g.nodes[g.at[b.link][*end]]));
            b.ft > 0.0 && b.off <= b.ft * if at_end { END_REACH } else { REACH }
        };
        let nearest = |l: &[Beside]| l.iter().fold(f64::INFINITY, |n, b| n.min(b.off));
        let (mut near, mut others): (Vec<Beside>, Vec<Beside>) = all.into_iter().partition(reaches);
        if near.is_empty() {
            // A fault where no strip should come: the nearest is as good as any.
            let least = nearest(&others);
            others.retain(|b| b.off <= least);
            near = others;
        }
        let least = nearest(&near) + SNAP_FT;
        let bend = |b: &Beside| if b.off <= least { g.links[b.link].bend_deg } else { 0.0 };
        near.sort_by(|a, b| bend(b).total_cmp(&bend(a)).then(a.off.total_cmp(&b.off)));
        near
    }

    /// The stretch of an edge to leave out for the sake of a place or a row of them, from and to so far along its run: a width more on both
    /// sides, where the strips beside it have run out, and up to the edge's end where too little would be left there.
    fn left_at(&mut self, edges: &mut Edges, plan: &Plan, runs: &Runs, link: usize, at: [f64; 2]) -> Vec<[u32; 2]> {
        let (g, width) = (&plan.graph, self.work.o.width);
        // Each piece with its ends in the run's direction, and where it begins.
        let (mut pieces, mut long) = (vec![], 0.0);
        for (l, turned) in &runs.all[runs.of[link].0] {
            let [p, q] = g.links[*l].ends;
            let own = distance(&self.work.m().pos[p as usize], &self.work.m().pos[q as usize]);
            pieces.push((if *turned { [q, p] } else { [p, q] }, long, own));
            long += own;
        }
        let ([first, _], [_, last]) = (pieces[0].0, pieces[pieces.len() - 1].0);
        let ring = first == last && g.nodes.iter().any(|n| n.v == first && joint(n));
        let (mut lo, mut hi) = (at[0] - width, at[1] + width);
        if !ring || long < hi - lo + KEPT_WIDTHS * width {
            (lo, hi) = (if lo < KEPT_WIDTHS * width { 0.0 } else { lo }, if long - hi < KEPT_WIDTHS * width { long } else { hi });
        }
        let mut out = vec![];
        for ([p, q], from, own) in pieces {
            // Round a ring's beginning too.
            let part = [0.0, long, -long].into_iter().take(if ring { 3 } else { 1 }).map(|by| (lo + by - from, hi + by - from)).find(|(a, b)| *a < own && *b > 0.0);
            let Some(k) = edges.own.iter().position(|e| key_of(e[0], e[1]) == key_of(p, q)) else { continue };
            let Some((a, b)) = part else { continue };
            out.push(self.taken_out(edges, k, [p, q], [a, b]));
        }
        out
    }

}

impl Piece<'_> {
    /// Whether a place is near enough to those it was made for that what holds on it counts.
    fn near(&self, width: f64) -> impl Fn(&Vec3) -> bool + use<> {
        let places = self.places.clone();
        move |p| places.iter().any(|q| distance(p, q) <= HEAP_WIDTHS * width)
    }
}

/// A strip's width at a place of its link.
fn width_at(l: &[Width], at: f64) -> f64 {
    let k = l.partition_point(|w| w.at < at).clamp(1, l.len() - 1);
    let (a, b) = (&l[k - 1], &l[k]);
    if b.at > a.at { a.ft + (b.ft - a.ft) * ((at - a.at) / (b.at - a.at)).clamp(0.0, 1.0) } else { a.ft }
}

/// The least width of a strip on a stretch of its link, and None where there is no strip on it at all.
fn least_between(l: &[Width], a: f64, b: f64) -> Option<f64> {
    let inside = l.iter().filter(|w| a <= w.at && w.at <= b).map(|w| w.ft);
    inside.chain([width_at(l, a), width_at(l, b)]).filter(|ft| *ft > 0.0).reduce(f64::min)
}

/// The edges of a plan, each as its links in order (`runs_of`), with places on them by how far along they are.
struct Runs {
    all: Vec<Vec<(usize, bool)>>,
    /// By link: its run, how far along that it begins, and whether it goes against it.
    of: Vec<(usize, f64, bool)>,
    ends: Vec<[Vec3; 2]>,
}

impl Runs {
    fn of(m: &HullMesh, g: &Graph) -> Runs {
        let ends: Vec<[Vec3; 2]> = g.links.iter().map(|l| l.ends.map(|v| m.pos[v as usize])).collect();
        let all = runs_of(g);
        let mut of = vec![(0, 0.0, false); ends.len()];
        for (r, run) in all.iter().enumerate() {
            let mut from = 0.0;
            for (l, turned) in run {
                of[*l] = (r, from, *turned);
                from += distance(&ends[*l][0], &ends[*l][1]);
            }
        }
        Runs { all, of, ends }
    }

    fn long(&self, link: usize) -> f64 {
        distance(&self.ends[link][0], &self.ends[link][1])
    }

    /// A place of a link, by its run and how far along that it is.
    fn at(&self, link: usize, at: f64) -> (usize, f64) {
        let (run, from, turned) = self.of[link];
        (run, from + if turned { self.long(link) - at } else { at })
    }

    /// The links of a run that a stretch of it goes over, each with from where to where on it.
    fn pieces(&self, run: usize, [lo, hi]: [f64; 2]) -> Vec<(usize, [f64; 2])> {
        self.all[run].iter().filter_map(|(l, turned)| {
            let (from, long) = (self.of[*l].1, self.long(*l));
            let [a, b] = [lo, hi].map(|x| (x - from).clamp(0.0, long));
            (b > a).then(|| (*l, if *turned { [long - b, long - a] } else { [a, b] }))
        }).collect()
    }

    /// Two places of a link.
    fn on_link(&self, link: usize, at: [f64; 2]) -> [Vec3; 2] {
        let ([a, b], long) = (self.ends[link], self.long(link));
        at.map(|x| lerp(&a, &b, if long > 0.0 { x / long } else { 0.0 }))
    }

    /// The place so far along a run.
    fn place(&self, run: usize, x: f64) -> Vec3 {
        let at = |(l, turned): &(usize, bool)| {
            let y = (x - self.of[*l].1).clamp(0.0, self.long(*l));
            self.on_link(*l, [if *turned { self.long(*l) - y } else { y }; 2])[0]
        };
        let past = self.all[run].iter().rposition(|(l, _)| self.of[*l].1 <= x).unwrap_or(0);
        at(&self.all[run][past])
    }

    /// How far along a run it comes nearest to a place.
    fn nearest(&self, run: usize, p: &Vec3) -> f64 {
        let all = self.all[run].iter().map(|(l, _)| {
            let [a, b] = &self.ends[*l];
            let q = on_segment(p, a, b);
            (distance(p, &q), self.at(*l, distance(a, &q)).1)
        });
        all.min_by(|x, y| x.0.total_cmp(&y.0)).map_or(0.0, |x| x.1)
    }
}

/// Known room as room.rs takes it: places by themselves, and stretches by the links they lie on.
pub(super) fn known(m: &HullMesh, g: &Graph, tight: &[([Vec3; 2], f64)]) -> (Vec<Tight>, Vec<Lid>) {
    let (places, stretches): (Vec<_>, Vec<_>) = tight.iter().partition(|t| t.0[0] == t.0[1]);
    let mut lids = vec![];
    for (link, l) in g.links.iter().enumerate().filter(|_| !stretches.is_empty()) {
        let ends = l.ends.map(|v| m.pos[v as usize]);
        // A link may be a piece of the one it was told of.
        lids.extend(stretches.iter().filter_map(|(s, ft)| Some(Lid { link, at: overlap(&ends, s)?, ft: [*ft; 2] })));
    }
    (places.into_iter().map(|(p, ft)| Tight { p: p[0], ft }).collect(), lids)
}

/// From where to where along an edge another lies on it, None where they share no stretch.
fn overlap([a, b]: &[Vec3; 2], [p, q]: &[Vec3; 2]) -> Option<[f64; 2]> {
    let on = [on_segment(a, p, q), on_segment(b, p, q), on_segment(p, a, b), on_segment(q, a, b)];
    let is_on = |x: &&Vec3| distance2_to_segment(x, a, b) <= ON_RIM_FT * ON_RIM_FT && distance2_to_segment(x, p, q) <= ON_RIM_FT * ON_RIM_FT;
    let at: Vec<f64> = on.iter().filter(is_on).map(|x| distance(a, x)).collect();
    let (from, to) = (at.iter().copied().reduce(f64::min)?, at.iter().copied().reduce(f64::max)?);
    (to - from > ON_RIM_FT).then_some([from, to])
}

/// A bevel that is sound, None where nothing of it can be made, and the edges that stay sharp for the sake of others.
pub(super) struct Mended {
    pub made: Option<Made>,
    /// The last place that wasn't sound.
    pub stuck: Option<Vec3>,
    pub left: Vec<Vec<[u32; 2]>>,
}

/// The bevel of all of the part's edges that can be made, for one so many'th of the work that may be done for it.
pub(super) fn mended(work: &mut Work, sound: &Soundness, share: usize) -> Mended {
    let look = work.m().tris.len() + EDGE_WORK * work.ready.edges.len();
    mended_within(MOST_WORK.max(LEAST_LOOKS * look) / share, work, sound)
}

/// `mended`, for which so many triangles may be looked at.
fn mended_within(most: usize, work: &mut Work, sound: &Soundness) -> Mended {
    let all: Vec<[u32; 2]> = work.ready.edges.iter().map(|e| e.0).collect();
    let graph = work.plan(&all, &[]).graph;
    let others: Vec<[u32; 2]> = graph.left.iter().map(|x| x.0).collect();
    let mut edges = Edges { own: graph.links.iter().map(|l| l.ends).collect(), ..Edges::default() };
    let mut m = Mender { work, sound, looked: 0, most, stuck: None };
    let made = m.settle(&mut edges, &others).map(|x| m.work.thickened(x, sound));
    let stuck = m.stuck;
    Mended { made: made.filter(|m| m.strips.iter().any(|l| !l.is_empty())), stuck, left: edges.left }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::bevel::common::BevelOptionsResult;
    use crate::build::hull::bevel::one::Ready;
    use crate::build::hull::bevel::one_cases::{Chance, asked, block, solid, windowed};
    use crate::build::hull::bevel::{EdgeSelector, select_edges};
    use crate::build::hull::kernel::to_mesh;
    use crate::mesh::Mesh;
    use std::sync::Arc;

    /// `then` with a part made ready for the bevel of some of its sharp edges.
    fn with<T>(m: &Arc<Mesh>, o: &BevelOptionsResult, pick: impl Fn([Vec3; 2]) -> bool, then: impl FnOnce(&mut Work, &Soundness) -> T) -> T {
        let h = to_mesh(m);
        let mut picked = select_edges(&h, &EdgeSelector::SharperThanDeg { sharper_than_deg: 30.0, within: None }, "test").unwrap();
        picked.retain(|e| pick(e.map(|v| h.pos[v as usize])));
        let sound = Soundness::of(&h, o.width);
        then(&mut Work::of(m, Ready::of(m, &h, &picked, &sound, o.width), o, "test"), &sound)
    }

    fn all_edges(work: &Work) -> Vec<[u32; 2]> {
        work.ready.edges.iter().map(|e| e.0).collect()
    }

    /// Plates with a window, some of the edges beveled: at a few of them strips run into each other where no walk square to an edge sees
    /// it. Each with the edges picked.
    fn windows() -> Vec<(Arc<Mesh>, Vec<bool>, BevelOptionsResult)> {
        let mut any = Chance(7);
        (0..120).map(|_| {
            let (x, y) = (any.within(3.0, 9.0), any.within(3.0, 9.0));
            let (a, b) = (any.within(0.1, 0.5 * x), any.within(0.1, 0.5 * y));
            let m = windowed([x, y, any.within(0.5, 3.0)], [a, b], [any.within(a + 0.2, x - 0.1), any.within(b + 0.2, y - 0.1)]);
            let some = (0..24).map(|_| any.next() < 0.5).collect();
            (m, some, asked(any.within(0.2, 0.9), true))
        }).collect()
    }

    /// `with` for one of these.
    fn with_window<T>((m, some, o): &(Arc<Mesh>, Vec<bool>, BevelOptionsResult), then: impl FnOnce(&mut Work, &Soundness) -> T) -> T {
        let next = std::cell::Cell::new(0);
        with(m, o, |_| some[next.replace(next.get() + 1) % some.len()], then)
    }

    #[test]
    fn what_the_room_cant_know_is_mended_there_alone() {
        let mut mends = 0;
        for w in &windows() {
            with_window(w, |work, sound| {
                let edges = all_edges(work);
                let first = work.plan(&edges, &[]).widths;
                let places = match work.make(work.plan(&edges, &[])) {
                    Ok(made) => sound.faults(&made),
                    Err((_, places)) => places,
                };
                if places.is_empty() {
                    return;
                }
                mends += 1;
                let done = mended(work, sound, 1);
                let made = done.made.unwrap_or_else(|| panic!("nothing is made: {places:?}"));
                assert!(sound.faults(&made).is_empty() && done.left.is_empty(), "{:?}", done.left);
                // Narrower at the place, but some edge is as it was. (One may get wider: what its neighbor leaves of the room they share.)
                let pairs = || first.iter().zip(&made.plan.widths);
                assert!(pairs().any(|(a, b)| a.iter().any(|w| width_at(b, w.at) < w.ft - 1e-9)));
                let same = pairs().filter(|(a, b)| a.iter().all(|w| (width_at(b, w.at) - w.ft).abs() < 1e-9)).count();
                assert!(same > 0 || first.len() < 6, "none of {} edges is as wide as before", first.len());
            });
        }
        assert!(mends >= 3, "only {mends} had to be mended");
    }

    #[test]
    fn a_strip_runs_out_at_a_hard_place_and_at_last_the_edge_is_left_out_there() {
        let m = solid(&block([0.0; 3], [12.0, 4.0, 4.0]));
        let front = |e: [Vec3; 2]| e.iter().all(|p| p[1] == 0.0 && p[2] == 4.0);
        with(&m, &asked(0.25, true), front, |work, sound| {
            let edges = all_edges(work);
            let hard = [8.0, 0.1, 4.0];
            let mut group = Edges { own: edges, ..Edges::default() };
            let mut mender = Mender { work, sound, looked: 0, most: MOST_WORK, stuck: None };
            let mut had = 0.25;
            for k in 0..MOST_ROUNDS {
                let tight: Vec<([Vec3; 2], f64)> = group.spots.iter().flat_map(|s| s.tight.clone()).collect();
                let plan = mender.work.plan(&group.own, &tight);
                mender.ease(&mut group, &plan, &[hard], false);
                assert!(group.left.is_empty());
                let now = group.spots[0].tight.last().unwrap().1;
                let less = if k < GENTLY { EASE } else { EASE_MORE } * had;
                assert!((now - less.max(LEAST_SHARE * 0.25)).abs() < 1e-6, "{now} after {had}");
                had = now;
            }
            // By then it has the least width there is.
            assert!((had - LEAST_SHARE * 0.25).abs() < 1e-6);
            let plan = mender.work.plan(&group.own, &[]);
            mender.ease(&mut group, &plan, &[hard], false);
            assert!(group.left.is_empty() && group.spots[0].tight.len() == 1 && group.spots[0].tight[0].1 == 0.0);
            let made = mender.attempt(&group, &[]).ok().flatten().unwrap();
            assert!(made.strips.iter().flatten().count() == 2);
            mender.ease(&mut group, &plan, &[hard], false);
            // A width on both sides of the place, for the strips to have run out.
            let of = |mender: &Mender, e: &[u32; 2]| { let [a, b] = e.map(|v| mender.work.m().pos[v as usize][0]); [a.min(b), a.max(b)] };
            let near = |a: [f64; 2], b: [f64; 2]| (0..2).all(|k| (a[k] - b[k]).abs() < 1e-9);
            let [left] = &group.left[..] else { panic!("{:?}", group.left) };
            let mut kept: Vec<[f64; 2]> = group.own.iter().map(|e| of(&mender, e)).collect();
            kept.sort_by(|a, b| a[0].total_cmp(&b[0]));
            assert!(left.len() == 1 && near(of(&mender, &left[0]), [7.75, 8.25]) && near(kept[0], [0.0, 7.75]) && near(kept[1], [8.25, 12.0]), "{left:?} {kept:?}");
            let made = mender.attempt(&group, &[]).ok().flatten().unwrap();
            assert!(made.strips.iter().flatten().count() == 2 && group.spots[0].tight.is_empty());
            // Too near a corner for another strip behind it.
            let plan = mender.work.plan(&group.own, &[]);
            mender.ease(&mut group, &plan, &[[11.5, 0.1, 4.0]], true);
            assert!(group.left.len() == 2 && near(of(&mender, &group.left[1][0]), [11.25, 12.0]), "{:?}", group.left);
        });
    }

    #[test]
    fn faults_in_a_row_get_one_width() {
        let m = solid(&block([0.0; 3], [12.0, 4.0, 4.0]));
        let front = |e: [Vec3; 2]| e.iter().all(|p| p[1] == 0.0 && p[2] == 4.0);
        with(&m, &asked(0.4, true), front, |work, sound| {
            let edges = all_edges(work);
            let mut group = Edges { own: edges, ..Edges::default() };
            let mut mender = Mender { work, sound, looked: 0, most: MOST_WORK, stuck: None };
            let widths = |mender: &Mender, group: &Edges| {
                let tight: Vec<([Vec3; 2], f64)> = group.spots.iter().flat_map(|s| s.tight.clone()).collect();
                let plan = mender.work.plan(&group.own, &tight);
                let across = |x: f64| { let [a, b] = plan.graph.links[0].ends.map(|v| mender.work.m().pos[v as usize][0]); (x - a) / (b - a) * 12.0 };
                [3.0, 3.2, 4.7, 6.1, 7.0].map(|x| width_at(&plan.widths[0], across(x)))
            };
            let row: Vec<Vec3> = (0..11).map(|k| [3.0 + 0.4 * f64::from(k), 0.1, 3.9]).collect();
            let plan = mender.work.plan(&group.own, &[]);
            mender.ease(&mut group, &plan, &row, false);
            assert!(group.spots.len() == 1 && widths(&mender, &group).iter().all(|w| (w - 0.28).abs() < 1e-6), "{:?}", widths(&mender, &group));
            // The next time only one of them is left: the row stays as wide as itself all along.
            let tight: Vec<([Vec3; 2], f64)> = group.spots.iter().flat_map(|s| s.tight.clone()).collect();
            let plan = mender.work.plan(&group.own, &tight);
            mender.ease(&mut group, &plan, &row[5..6], false);
            assert!(group.spots.len() == 1 && widths(&mender, &group).iter().all(|w| (w - 0.196).abs() < 1e-6), "{:?}", widths(&mender, &group));
        });
    }

    /// The plates of `windows` that aren't sound at first.
    fn hard() -> Vec<(Arc<Mesh>, Vec<bool>, BevelOptionsResult)> {
        let is_hard = |w: &(Arc<Mesh>, Vec<bool>, BevelOptionsResult)| with_window(w, |work, sound| {
            let plan = work.plan(&all_edges(work), &[]);
            work.make(plan).map_or(true, |made| !sound.faults(&made).is_empty())
        });
        windows().into_iter().filter(is_hard).collect()
    }

    /// Several parts as one.
    fn as_one(all: &[Arc<Mesh>]) -> Arc<Mesh> {
        let mut b = crate::mesh::MeshBuilder::new(0, 0);
        for m in all {
            b.copy_faces(m, 0..m.faces());
        }
        b.finish(None)
    }

    fn moved(m: &Arc<Mesh>, by: f64) -> Arc<Mesh> {
        let mut h = to_mesh(m);
        h.pos.iter_mut().for_each(|p| p[1] += by);
        crate::build::hull::kernel::mesh_faces(&h, Some(m), None).unwrap()
    }

    #[test]
    fn however_many_hard_places_there_are_each_costs_only_itself() {
        // Hard plates side by side, a foot apart: as good as each alone, and in hardly more looks at all of it than the hardest takes.
        let looks = |work: &mut Work, sound: &Soundness| {
            let mut mender = Mender { work, sound, looked: 0, most: usize::MAX / HARD_END, stuck: None };
            let mut edges = Edges { own: all_edges(mender.work), ..Edges::default() };
            let look = mender.look(&edges);
            (mender.settle(&mut edges, &[]).is_some() && edges.left.is_empty()).then(|| mender.looked as f64 / look as f64)
        };
        let mut hard: Vec<(Arc<Mesh>, Vec<bool>, f64)> = vec![];
        for (m, some, _) in windows() {
            let w = (m, some, asked(0.6, true));
            hard.extend(with_window(&w, looks).filter(|n| *n > 1.0).map(|n| (w.0, w.1, n)));
        }
        let most = hard.iter().fold(0.0_f64, |n, w| n.max(w.2));
        let (mut all, mut from, mut picked) = (vec![], 0.0, vec![]);
        for (m, some, _) in hard.iter().cycle().take(24) {
            let m = moved(m, from);
            let h = to_mesh(&m);
            let own = select_edges(&h, &EdgeSelector::SharperThanDeg { sharper_than_deg: 30.0, within: None }, "test").unwrap();
            picked.extend(own.iter().zip(some.iter().cycle()).filter(|x| *x.1).map(|x| x.0.map(|v| h.pos[v as usize])));
            from = h.pos.iter().map(|p| p[1]).fold(from, f64::max) + 1.0;
            all.push(m);
        }
        let together = with(&as_one(&all), &asked(0.6, true), |e| picked.iter().any(|p| *p == e || [p[1], p[0]] == e), looks);
        assert!(hard.len() > 3 && together.is_some_and(|n| n <= most + 3.0), "{together:?} for {most}, {} plates", hard.len());
    }

    #[test]
    fn when_the_work_is_used_up_only_what_fails_is_left() {
        // One of the plates that have to be mended, and a cube far from it.
        let hard = hard().into_iter().next().unwrap();
        let both = as_one(&[hard.0.clone(), solid(&block([40.0, 0.0, 0.0], [44.0, 4.0, 4.0]))]);
        let next = std::cell::Cell::new(0);
        let pick = |e: [Vec3; 2]| e[0][0] > 30.0 || hard.1[next.replace(next.get() + 1) % hard.1.len()];
        with(&both, &hard.2, pick, |work, sound| {
            // Enough for one look at all of it.
            let done = mended_within(work.m().tris.len() + EDGE_WORK * work.ready.edges.len(), work, sound);
            let made = done.made.unwrap();
            assert!(made.plan.graph.links.len() >= 12 && sound.faults(&made).is_empty() && !done.left.is_empty());
            // Nothing of the cube.
            let at = |e: &[u32; 2]| work.m().pos[e[0] as usize][0];
            assert!(done.left.iter().flatten().all(|e| at(e) < 30.0), "{:?}", done.left);
        });
    }
}
