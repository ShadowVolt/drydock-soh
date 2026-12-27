// SPDX-License-Identifier: MIT
//! Bevel (see bevel.rs) over the surface: for edges whose flat faces leave no room, as beside a cut or a union, where the face
//! next to each edge is a strip. The fillet's own walk (fillet_trim.rs) goes back from the edge on both sides, over whatever
//! lies there up to a hard edge, the band between the two lines is taken away, and the fillet's strip closes it (fillet.rs).
//! Nothing here is ported from the game. Units are feet.
//!
//! The edges are sorted into runs, each all outer edges or all inner ones, and rounded one run after another on what the one
//! before left. The fillet fills an inner corner, so for a run of outer edges the solid is turned inside out and back again.
//!
//! Corners. Where two edges of a kind meet they are one run. The odd edge of the other kind there, as the upright of an L's
//! inner corner between the two edges of its rim, stays crisp (`odd_edges`). Where three or more of a kind meet, the two that
//! run nearly straight on are one run, and the rest end there; with no such two, all end there. A run that ends narrows to a
//! point on its edge over about twice its width.
//!
//! Needles. A union can leave faces so narrow that near their tip no line can cross them without leaving a sliver, and a rim
//! has many with their tips on it: a width of 1.5 ft may build where 1 ft, nearer the tips, doesn't. So near a run the edge
//! between a needle and its neighbor is turned to the other two corners of the pair where that moves the surface by next to
//! nothing (`blunt`).

use crate::build::hull::bevel::common::{BevelOptionsResult, DEG, MIN_BEND_DEG, flat_faces_of};
use crate::build::hull::fillet::round_rim;
use crate::build::hull::fillet_trim::{Joined, NARROW_WORK, Side, ft_text};
use crate::build::hull::frames::point_text as at;
use crate::build::hull::kernel::{EdgeUses, HullMesh, MeshTri, NEW_FACE, NO_GROUP, SNAP_FT, Tri, edge_uses, mesh_faces, segment_distance, to_mesh};
use crate::build::hull::refusal::Stop;
use crate::build::hull::surface_walk::{key_of, on_segment};
use crate::build::hull::thin::is_thin;
use crate::format::errors::SohError;
use crate::geometry::rasterise::{tri_collapsed, tri_normal};
use crate::js::jsmath::{atan2, cos};
use crate::js::jsnum::{js_max, js_min};
use crate::mesh::{Mesh, MeshBuilder};
use crate::vec3::{Vec3, cross, distance, dot, length as len, lerp_weighted as lerp, mid, sub, unit_recip as unit};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BinaryHeap, HashMap, HashSet, VecDeque};
use std::sync::Arc;

/// The most a section's step turns when no segment count is given, and the fewest steps then: the fillet's own.
const SEGMENT_TURN_DEG: f64 = 20.0;
const MIN_SEGMENTS: f64 = 2.0;
/// Edges that turn less than this from one to the next are one straight edge.
const STRAIGHT_DEG: f64 = 5.0;
/// Of three or more edges of a kind at a corner two are one run where they turn this much less than any other two would, as a
/// difference of cosines.
const CLEARLY: f64 = 0.2;
/// How far from its place before a point of a run may be found: the welding of the mesh moves one by less.
const FOUND_FT: f64 = 2e-3;
/// The least share of a run that must have the whole width: with less, the width is too large for it, and it stays crisp.
const LEAST_FULL: f64 = 0.25;
/// The most work for all runs together, as a multiple of what one may take.
const MOST_WORK: f64 = 4.0;

/// How far turning the edge beside a needle may move the surface.
const BLUNT_OFF_FT: f64 = 0.004;
/// The widest angle at the tip of a needle, in radians, and how wide a trim line must find a face half its width from the tip.
const NEEDLE: f64 = 0.05;
const CROSS_FT: f64 = 2.0 * SNAP_FT;
/// How far from the rim needles are looked for, in widths, and how often: turning one edge can leave the next.
const NEAR_WIDTHS: f64 = 2.0;
const BLUNT_ROUNDS: usize = 8;

/// The faces beveled, how many edges that took, how many steps a section has, and the edges left crisp.
pub(crate) struct Over {
    pub faces: Arc<Mesh>,
    pub edges: u32,
    pub segments: f64,
    pub crisp: Vec<Crisp>,
}

/// An edge, or a stretch of one, that was asked for and stays crisp: its middle and its length.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Crisp {
    pub at: Vec3,
    pub length_ft: f64,
    pub why: CrispWhy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CrispWhy {
    /// The odd edge at a corner that two beveled edges turn.
    InnerCorner,
    /// The surface beside it, or a turn of the edge, leaves no room.
    NoRoom,
    /// It is too short for the width: a strip narrows over about twice its width at either end.
    Short,
}

/// The edges left crisp in words, the first few by name, or None where there are none.
pub(crate) fn crisp_text(crisp: &[Crisp]) -> Option<String> {
    const SHOWN: usize = 6;
    let one = |c: &Crisp| match c.why {
        CrispWhy::InnerCorner => format!("the edge at {}, at an inner corner between two beveled edges", at(&c.at)),
        CrispWhy::NoRoom => format!("{} of the edge at {}, with no room for the width", ft_text(c.length_ft), at(&c.at)),
        CrispWhy::Short => format!("the edge at {}, {} long and too short for the width", at(&c.at), ft_text(c.length_ft)),
    };
    let mut said: Vec<String> = crisp.iter().take(SHOWN).map(one).collect();
    if crisp.len() > SHOWN {
        said.push(format!("{} more", crisp.len() - SHOWN));
    }
    (!said.is_empty()).then(|| format!("left crisp: {}", said.join("; ")))
}

/// An edge to bevel: its corners, whether it stands out, and how far its faces bend, in degrees.
struct Link {
    ends: [u32; 2],
    outer: bool,
    bend: f64,
}

impl Link {
    fn far(&self, v: u32) -> u32 {
        if self.ends[0] == v { self.ends[1] } else { self.ends[0] }
    }
}

/// Edges end to end, all outer or all inner, by their places: the mesh changes from one run to the next. A closed one doesn't
/// repeat its first point.
#[derive(Clone)]
struct Run {
    line: Vec<Vec3>,
    closed: bool,
    outer: bool,
}

impl Run {
    /// Its edges, by their ends.
    fn edges(&self) -> impl Iterator<Item = [Vec3; 2]> + '_ {
        let n = if self.closed { self.line.len() } else { self.line.len().saturating_sub(1) };
        (0..n).map(|i| [self.line[i], self.line[(i + 1) % self.line.len()]])
    }

    fn length(&self) -> f64 {
        self.edges().fold(0.0, |s, [a, b]| s + distance(&a, &b))
    }

    /// The place halfway along.
    fn middle(&self) -> Vec3 {
        let mut left = self.length() / 2.0;
        for [a, b] in self.edges() {
            let l = distance(&a, &b);
            if l > 0.0 && left <= l {
                return lerp(&a, &b, left / l);
            }
            left -= l;
        }
        self.line.first().copied().unwrap_or_default()
    }
}

/// The outward normals of a mesh's triangles, a flat face's where one is of one: a needle in it has none to go by.
fn normals(m: &HullMesh) -> Vec<Option<Vec3>> {
    let faces = flat_faces_of(m);
    let own = |t: &[u32; 3]| {
        let tri = t.map(|v| m.pos[v as usize]);
        (!tri_collapsed(&tri)).then(|| tri_normal(&tri))
    };
    m.tris.iter().map(|t| faces.get(&t.group).map(|f| f.n).or_else(|| own(&t.v))).collect()
}

/// How far the two faces on an edge bend, in degrees, and whether the edge stands out; None where they don't bend, or there
/// aren't two.
fn bend_at(m: &HullMesh, uses: &EdgeUses, normals: &[Option<Vec3>], a: u32, b: u32) -> Option<(f64, bool)> {
    let [t, u] = uses.get(&key_of(a, b))?[..] else { return None };
    let (n, o) = (normals[t as usize]?, normals[u as usize]?);
    let c = cross(&n, &o);
    let bend = atan2(len(&c), dot(&n, &o)) / DEG;
    // Triangles are stored clockwise seen from outside.
    let along = if runs(&m.tris[t as usize].v, a, b) { sub(&m.pos[a as usize], &m.pos[b as usize]) } else { sub(&m.pos[b as usize], &m.pos[a as usize]) };
    (bend >= MIN_BEND_DEG).then(|| (bend, dot(&c, &along) > 0.0))
}

/// Whether a triangle's corners go from a to b.
fn runs(t: &[u32; 3], a: u32, b: u32) -> bool {
    (0..3).any(|k| t[k] == a && t[(k + 1) % 3] == b)
}

/// The edges given, each once; None where one is between no two faces that bend.
fn links_of(m: &HullMesh, edges: &[[u32; 2]]) -> Option<Vec<Link>> {
    let (uses, normals) = (edge_uses(m), normals(m));
    let mut had = HashSet::new();
    let once = edges.iter().filter(|e| had.insert(key_of(e[0], e[1])));
    once.map(|e| bend_at(m, &uses, &normals, e[0], e[1]).map(|(bend, outer)| Link { ends: *e, outer, bend })).collect()
}

/// The links at each corner.
fn at_corners(links: &[Link]) -> BTreeMap<u32, Vec<usize>> {
    let mut out: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (i, l) in links.iter().enumerate() {
        l.ends.iter().for_each(|v| out.entry(*v).or_default().push(i));
    }
    out
}

/// The cosine of the angle at corner v between two links: -1 where they run straight on.
fn turn_at(m: &HullMesh, v: u32, a: &Link, b: &Link) -> f64 {
    let away = |l: &Link| unit(&sub(&m.pos[l.far(v) as usize], &m.pos[v as usize]));
    dot(&away(a), &away(b))
}

/// Which links are the odd one at a corner: a straight edge, of one link or several, that alone of its kind meets two of the
/// other kind there.
fn odd_links(m: &HullMesh, links: &[Link]) -> HashSet<usize> {
    let corners = at_corners(links);
    let kinds = |v: u32, outer: bool| corners[&v].iter().filter(|i| links[**i].outer == outer).count();
    let straight = -cos(STRAIGHT_DEG * DEG);
    let mut out: HashSet<usize> = HashSet::new();
    let mut seen: HashSet<usize> = HashSet::new();
    for i in 0..links.len() {
        if seen.contains(&i) {
            continue;
        }
        // The straight edge the link is of, and the corner it stops at each way.
        let mut run = vec![i];
        let mut single = true;
        let mut odd = false;
        for from in links[i].ends {
            let (mut v, mut last) = (from, i);
            for _ in 0..links.len() {
                let next = match corners[&v][..] {
                    [a, b] if links[a].outer == links[b].outer => if a == last { b } else { a },
                    _ => break,
                };
                if run.contains(&next) || turn_at(m, v, &links[last], &links[next]) > straight {
                    single = false;
                    break;
                }
                run.push(next);
                v = links[next].far(v);
                last = next;
            }
            let kind = links[i].outer;
            odd |= kinds(v, kind) == 1 && kinds(v, !kind) == 2;
        }
        seen.extend(&run);
        if single && odd {
            out.extend(run);
        }
    }
    out
}

/// The edges without the odd ones at their corners, and those as crisp ones; None where there are none, or nothing else.
pub(crate) fn without_odd(m: &HullMesh, edges: &[[u32; 2]]) -> Option<(Vec<[u32; 2]>, Vec<Crisp>)> {
    let links = links_of(m, edges)?;
    let odd = odd_links(m, &links);
    let kept: Vec<[u32; 2]> = links.iter().enumerate().filter(|(i, _)| !odd.contains(i)).map(|(_, l)| l.ends).collect();
    (!odd.is_empty() && !kept.is_empty()).then(|| (kept, crisp_odd(m, &links, &odd)))
}

/// The odd links, each straight edge as one.
fn crisp_odd(m: &HullMesh, links: &[Link], odd: &HashSet<usize>) -> Vec<Crisp> {
    let rest: HashSet<usize> = (0..links.len()).filter(|i| !odd.contains(i)).collect();
    runs_of(m, links, &rest).iter().map(|r| Crisp { at: r.middle(), length_ft: r.length(), why: CrispWhy::InnerCorner }).collect()
}

/// The runs of the links but for those left `out`, the longest first.
fn runs_of(m: &HullMesh, links: &[Link], out: &HashSet<usize>) -> Vec<Run> {
    // At each corner, which link each goes on in.
    let mut next: HashMap<(u32, usize), usize> = HashMap::new();
    for (v, all) in at_corners(links) {
        for outer in [true, false] {
            let l: Vec<usize> = all.iter().copied().filter(|i| links[*i].outer == outer && !out.contains(i)).collect();
            let mut pairs: Vec<(f64, usize, usize)> = vec![];
            for (k, a) in l.iter().enumerate() {
                pairs.extend(l[k + 1..].iter().map(|b| (turn_at(m, v, &links[*a], &links[*b]), *a, *b)));
            }
            pairs.sort_by(|p, q| p.0.total_cmp(&q.0));
            if let Some((_, a, b)) = pairs.first().filter(|p| pairs.get(1).is_none_or(|q| q.0 - p.0 > CLEARLY)) {
                next.extend([((v, *a), *b), ((v, *b), *a)]);
            }
        }
    }
    let mut seen = out.clone();
    let mut found: Vec<Run> = vec![];
    let mut trace = |i: usize, from: u32| {
        if !seen.insert(i) {
            return;
        }
        let (mut ids, mut last) = (vec![from, links[i].far(from)], i);
        let mut closed = false;
        while let Some(&n) = next.get(&(ids[ids.len() - 1], last)) {
            if !seen.insert(n) {
                closed = n == i;
                break;
            }
            ids.push(links[n].far(ids[ids.len() - 1]));
            last = n;
        }
        if closed {
            ids.pop();
        }
        found.push(Run { line: ids.iter().map(|v| m.pos[*v as usize]).collect(), closed, outer: links[i].outer });
    };
    // Those that end first, from an end; what is left goes round.
    for (i, l) in links.iter().enumerate() {
        if let Some(v) = l.ends.iter().find(|v| !next.contains_key(&(**v, i))) {
            trace(i, *v);
        }
    }
    (0..links.len()).for_each(|i| trace(i, links[i].ends[0]));
    found.sort_by(|a, b| b.length().total_cmp(&a.length()));
    found
}

/// The solid with every face turned the other way, its light with it. Twice gives the same solid.
fn inside_out(faces: &Arc<Mesh>) -> Arc<Mesh> {
    let (pos, nrm) = (faces.shape.pos.view(), faces.nrm.view());
    let mut b = MeshBuilder::new(faces.corners_len() / 3, faces.faces() as usize);
    for f in 0..faces.faces() {
        for t in faces.tris(f) {
            for k in [2, 1, 0] {
                let c = t * 3 + k;
                b.corner(*pos.at(c), nrm.at(c).map(|x| -x), faces.uv.at(c), faces.trailer(c));
            }
        }
        b.face(faces.kind(f), faces.attr(f), faces.face_edges(f), None);
        b.as_in(faces, f);
    }
    b.finish(Some(faces))
}

/// A run in the mesh as it is now: its corners in order and whether it is closed. In several pieces, or shorter, where a run
/// before it took some of it away.
fn find(m: &HullMesh, uses: &EdgeUses, run: &Run) -> Vec<(Vec<u32>, bool)> {
    // Each point as the corner nearest it, where that is it.
    let mut near = vec![(FOUND_FT, u32::MAX); run.line.len()];
    for (v, p) in m.pos.iter().enumerate() {
        for (q, best) in run.line.iter().zip(&mut near) {
            let d = distance(p, q);
            if d < best.0 {
                *best = (d, v as u32);
            }
        }
    }
    let ids: Vec<u32> = near.iter().map(|x| x.1).collect();
    let steps = if run.closed { ids.len() } else { ids.len() - 1 };
    if (0..steps).all(|i| uses.get(&key_of(ids[i], ids[(i + 1) % ids.len()])).is_some_and(|l| l.len() == 2)) {
        return vec![(ids, run.closed)];
    }
    // The edges that lie on it, each by how far along it starts.
    let normals = normals(m);
    let sides: Vec<[Vec3; 2]> = run.edges().collect();
    let mut on: Vec<(f64, u32, u32)> = vec![];
    for &(a, b) in uses.keys() {
        let (p, q) = (&m.pos[a as usize], &m.pos[b as usize]);
        let lies = |x: &Vec3, [s, e]: &[Vec3; 2]| distance(x, &on_segment(x, s, e)) <= FOUND_FT;
        let Some(k) = sides.iter().position(|s| lies(p, s) && lies(q, s)) else { continue };
        if distance(p, q) <= FOUND_FT || bend_at(m, uses, &normals, a, b).is_none_or(|x| x.1 != run.outer) {
            continue;
        }
        let long = distance(&sides[k][0], &sides[k][1]);
        let [x, y] = [p, q].map(|x| k as f64 + distance(x, &sides[k][0]) / long);
        on.push(if x < y { (x, a, b) } else { (y, b, a) });
    }
    on.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut out: Vec<Vec<u32>> = vec![];
    for (_, a, b) in on {
        match out.last_mut() {
            Some(l) if l.last() == Some(&a) => l.push(b),
            _ => out.push(vec![a, b]),
        }
    }
    // Round a closed run the last piece goes on in the first.
    if run.closed && out.len() > 1 && out[out.len() - 1].last() == out[0].first() {
        let first = out.remove(0);
        if let Some(l) = out.last_mut() {
            l.extend(&first[1..]);
        }
    }
    let ring = |mut l: Vec<u32>| {
        let closed = l.len() > 3 && l.first() == l.last();
        if closed {
            l.pop();
        }
        (l, closed)
    };
    out.into_iter().map(ring).collect()
}

/// Turns the edges beside needles near a rim, given by its edges (see the file comment). Only between loose triangles of one
/// look, which are no part of a larger flat face, and never an edge that bends so much that it shows. The neighbor's own light
/// and UVs go on over the needle. Whether anything changed.
fn blunt(m: &mut HullMesh, rim: &[[Vec3; 2]], width: f64) -> bool {
    let most = js_min(NEEDLE, 2.0 * CROSS_FT / width);
    let at = |m: &HullMesh, t: [u32; 3]| -> Tri { t.map(|v| m.pos[v as usize]) };
    let swap = |t: [u32; 3], a: u32, b: u32| t.map(|v| if v == a { b } else { v });
    let mut changed = false;
    for _ in 0..BLUNT_ROUNDS {
        let uses = edge_uses(m);
        let mut busy: HashSet<u32> = HashSet::new();
        let mut made: HashSet<(u32, u32)> = HashSet::new();
        for t in 0..m.tris.len() as u32 {
            let v = m.tris[t as usize].v;
            // The tip: the corner across from the shortest side.
            let side = |k: usize| distance(&m.pos[v[(k + 1) % 3] as usize], &m.pos[v[(k + 2) % 3] as usize]);
            let k = (0..3).fold(0, |b, k| if side(k) < side(b) { k } else { b });
            let (tip, p, q) = (v[k], v[(k + 1) % 3], v[(k + 2) % 3]);
            let [a, b, c] = at(m, [tip, p, q]);
            let (to_p, to_q) = (sub(&b, &a), sub(&c, &a));
            let long = len(&to_p) * len(&to_q);
            if busy.contains(&t) || m.tris[t as usize].group != NO_GROUP || !(long > 0.0) || len(&cross(&to_p, &to_q)) > most * long || side(k) < SNAP_FT {
                continue;
            }
            if !rim.iter().any(|[s, e]| segment_distance(&a, &mid(&b, &c), s, e).d <= NEAR_WIDTHS * width) {
                continue;
            }
            // Across each long side, the neighbor and what turning that side does.
            let turned = |far: u32, other: u32| -> Option<(f64, u32, [u32; 3], [u32; 3])> {
                let [i, j] = uses.get(&key_of(tip, far))?[..] else { return None };
                let n = if i == t { j } else { i };
                let (own, next) = (&m.tris[t as usize], &m.tris[n as usize]);
                let x = next.v.into_iter().find(|w| *w != tip && *w != far)?;
                let new = key_of(x, other);
                if busy.contains(&n) || next.group != NO_GROUP || next.attr != own.attr || x == other || uses.has(&new) || made.contains(&new) {
                    return None;
                }
                let d = segment_distance(&m.pos[tip as usize], &m.pos[far as usize], &m.pos[x as usize], &m.pos[other as usize]);
                let inside = |f: f64| f > 1e-6 && f < 1.0 - 1e-6;
                if !(d.d <= BLUNT_OFF_FT && inside(d.s) && inside(d.t)) {
                    return None;
                }
                // The needle's far corner takes the place of the edge's in the neighbor; what is left is the piece past it.
                let (whole, rest) = (swap(next.v, far, other), swap(v, tip, x));
                let was = tri_normal(&at(m, next.v));
                let sound = |t: [u32; 3]| { let t = at(m, t); !is_thin(&t) && dot(&tri_normal(&t), &was) > cos(STRAIGHT_DEG * DEG) };
                (!tri_collapsed(&at(m, next.v)) && sound(whole) && sound(rest)).then_some((d.d, n, whole, rest))
            };
            let ways = [turned(p, q).map(|w| (w, p, q)), turned(q, p).map(|w| (w, q, p))];
            let Some(((_, n, whole, rest), far, other)) = ways.into_iter().flatten().min_by(|x, y| x.0.0.total_cmp(&y.0.0)) else { continue };
            made.insert(key_of(whole.into_iter().find(|w| *w != tip && *w != other).unwrap_or(tip), other));
            busy.extend([t, n]);
            // By the neighbor's own corners: its far one stands for the needle's other one too, next to it.
            let old = m.tris[n as usize].clone();
            let corner = |w: u32| old.v.iter().position(|o| *o == w).or_else(|| old.v.iter().position(|o| *o == far)).unwrap_or(0);
            for (i, v) in [(n, whole), (t, rest)] {
                for j in [m.tris[i as usize].quad_of].into_iter().flatten() {
                    m.tris[j as usize].quad_of = None;
                }
                let c = v.map(|w| old.c[corner(w)].clone());
                m.tris[i as usize] = MeshTri { v, c, attr: old.attr.clone(), face: NEW_FACE, quad_of: None, group: NO_GROUP };
            }
            changed = true;
        }
        if made.is_empty() {
            break;
        }
    }
    changed
}

/// A triangle the flood may reach, the nearest first.
struct Near {
    far: f64,
    tri: u32,
    side: Side,
    from: Vec3,
}

impl PartialEq for Near {
    fn eq(&self, o: &Self) -> bool {
        self.cmp(o) == Ordering::Equal
    }
}

impl Eq for Near {}

impl PartialOrd for Near {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

impl Ord for Near {
    fn cmp(&self, o: &Self) -> Ordering {
        o.far.total_cmp(&self.far).then(o.tri.cmp(&self.tri)).then(o.side.cmp(&self.side))
    }
}

/// The side of the rim each triangle is on: that of the rim's edges it is on, then round each corner of the rim from one of its
/// edges to the other, then the side whose edges are nearer over the surface. Side 0, whose paint the strip takes, is that of the
/// lower of the first edge's two triangles, as the bevel of flat faces has it.
fn sides_of(m: &HullMesh, uses: &EdgeUses, rim: &[u32], closed: bool) -> Vec<Side> {
    let steps = if closed { rim.len() } else { rim.len() - 1 };
    let edges: Vec<(u32, u32)> = (0..steps).map(|i| (rim[i], rim[(i + 1) % rim.len()])).collect();
    let on_rim: HashSet<(u32, u32)> = edges.iter().map(|(a, b)| key_of(*a, *b)).collect();
    let on = |a: u32, b: u32| uses.get(&key_of(a, b)).map_or(&[][..], |l| l);
    let first = on(edges[0].0, edges[0].1).iter().min().is_some_and(|t| runs(&m.tris[*t as usize].v, edges[0].0, edges[0].1));
    let mut side: Vec<Option<Side>> = vec![None; m.tris.len()];
    let mut heap: BinaryHeap<Near> = BinaryHeap::new();
    let half = |a: u32, b: u32| mid(&m.pos[a as usize], &m.pos[b as usize]);
    for &(a, b) in &edges {
        for &t in on(a, b) {
            let x = Side::from(runs(&m.tris[t as usize].v, a, b) != first);
            // Round each end to the rim's next edge, or to nothing where the rim ends.
            for v in [a, b] {
                let (mut t, mut via) = (t, if v == a { b } else { a });
                for _ in 0..m.tris.len() {
                    let Some(c) = m.tris[t as usize].v.into_iter().find(|c| *c != v && *c != via) else { break };
                    let ends = !closed && (v == rim[0] || v == rim[rim.len() - 1]);
                    if side[t as usize].is_none() {
                        side[t as usize] = Some(x);
                        heap.push(Near { far: 0.0, tri: t, side: x, from: half(a, b) });
                    }
                    if ends || on_rim.contains(&key_of(v, c)) {
                        break;
                    }
                    let Some(n) = on(v, c).iter().copied().find(|n| *n != t) else { break };
                    (t, via) = (n, c);
                }
            }
        }
    }
    let mut done = vec![false; m.tris.len()];
    while let Some(Near { far, tri, side: x, from }) = heap.pop() {
        if std::mem::replace(&mut done[tri as usize], true) {
            continue;
        }
        let x = *side[tri as usize].get_or_insert(x);
        let v = m.tris[tri as usize].v;
        for k in 0..3 {
            let (a, b) = (v[k], v[(k + 1) % 3]);
            if on_rim.contains(&key_of(a, b)) {
                continue;
            }
            let p = on_segment(&from, &m.pos[a as usize], &m.pos[b as usize]);
            for &n in on(a, b).iter().filter(|n| !done[**n as usize]) {
                heap.push(Near { far: far + distance(&from, &p), tri: n, side: x, from: p });
            }
        }
    }
    side.into_iter().map(|x| x.unwrap_or(0)).collect()
}

/// `faces` with `edges` (corners of to_mesh(faces)) rounded or chamfered over the surface beside them, as the file comment tells.
/// The strip takes the paint of the side of the lower of its first edge's two triangles. Refused where nothing at all can be
/// rounded, or it takes too long to work out.
pub(crate) fn over_surface(faces: &Arc<Mesh>, edges: &[[u32; 2]], o: &BevelOptionsResult, what: &str) -> Result<Over, Stop> {
    let refuse = |text: &str| -> Stop { SohError::new(format!("{what}: {text}")).into() };
    let m = to_mesh(faces);
    let links = links_of(&m, edges).ok_or_else(|| refuse("an edge given isn't between two faces that bend"))?;
    let odd = odd_links(&m, &links);
    let mut crisp = crisp_odd(&m, &links, &odd);
    let sharpest = links.iter().fold(0.0, |b, l| js_max(b, l.bend));
    let segments = if o.round { o.segments.unwrap_or_else(|| js_max(MIN_SEGMENTS, (sharpest / SEGMENT_TURN_DEG - 1e-9).ceil())) } else { 1.0 };
    let mut rounded = 0;
    let mut todo: VecDeque<Run> = runs_of(&m, &links, &odd).into();
    let mut now = faces.clone();
    let mut work = MOST_WORK * NARROW_WORK;
    while let Some(run) = todo.pop_front() {
        let mut solid = if run.outer { inside_out(&now) } else { now.clone() };
        let mut m = to_mesh(&solid);
        if blunt(&mut m, &run.edges().collect::<Vec<_>>(), o.width) {
            solid = mesh_faces(&m, Some(&solid), Some(what))?;
            m = to_mesh(&solid);
        }
        let uses = edge_uses(&m);
        // (Turned inside out, an outer edge is an inner one.)
        let mut pieces = find(&m, &uses, &Run { outer: false, ..run.clone() });
        if pieces.is_empty() {
            continue;
        }
        let (rim, closed) = pieces.remove(0);
        let places = |l: &[u32]| l.iter().map(|v| m.pos[*v as usize]).collect();
        for (l, closed) in pieces.iter().rev() {
            todo.push_front(Run { line: places(l), closed: *closed, outer: run.outer });
        }
        let piece = Run { line: places(&rim), closed, outer: run.outer };
        let side_of = sides_of(&m, &uses, &rim, closed);
        let u = Joined::of_rim(&solid, m, side_of, rim, !closed);
        let given = js_min(work, NARROW_WORK);
        u.give_work(Some(given));
        let made = round_rim(&u, o.width, segments, !o.round, what);
        work -= given - u.left();
        if !(work > 0.0) {
            return Err(refuse("these edges are too long and too fine to bevel at once, it takes too long to work out; bevel fewer of them at a time"));
        }
        match made {
            Some((made, told)) if told.full >= LEAST_FULL * told.length => {
                now = if run.outer { inside_out(&made) } else { made };
                rounded += piece.edges().count() as u32;
                crisp.extend(told.crisp.into_iter().map(|(at, length_ft)| Crisp { at, length_ft, why: CrispWhy::NoRoom }));
            }
            _ => {
                let length_ft = piece.length();
                crisp.push(Crisp { at: piece.middle(), length_ft, why: if length_ft < 4.0 * o.width { CrispWhy::Short } else { CrispWhy::NoRoom } });
            }
        }
    }
    if rounded == 0 {
        return Err(refuse("the surface beside these edges has no room for the width"));
    }
    Ok(Over { faces: now, edges: rounded, segments, crisp })
}
