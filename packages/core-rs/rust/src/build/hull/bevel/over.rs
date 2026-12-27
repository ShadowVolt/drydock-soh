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
//! run nearly straight on are one run, and the rest end there; a corner with no such two can't be made this way (`unfit_for`),
//! nor is a straight edge between flat faces, which only its ends stop. A run that ends narrows to a
//! point on its edge over about twice its width.
//!
//! What a run leaves is looked at as every bevel is (sound.rs): where it folds there is less room for the strip, as anywhere it is
//! refused.
//!
//! Needles, faces so narrow that near their tip no line can cross them, are taken off the rim first: bevel/needles.rs.

use crate::build::hull::bevel::common::{BevelOptionsResult, DEG, MIN_BEND_DEG, flat_faces_of};
use crate::build::hull::bevel::checks::CROSSED_WIDTHS;
use crate::build::hull::bevel::needles::{blunt, draw_back};
use crate::build::hull::bevel::sound::Skin;
use crate::build::hull::fillet::round_rim;
use crate::build::hull::fillet_trim::{Joined, NARROW_WORK, Side, ft_text};
use crate::build::hull::frames::point_text as at;
use crate::build::hull::kernel::{EdgeUses, HullMesh, edge_uses, mesh_faces, to_mesh};
use crate::build::hull::refusal::Stop;
use crate::build::hull::slice::SurfacePoint;
use crate::build::hull::surface_walk::{Around, WalkResult, key_of, on_segment, walk_on};
use crate::format::errors::SohError;
use crate::geometry::rasterise::{tri_collapsed, tri_normal};
use crate::js::jsmath::{atan2, cos};
use crate::js::jsnum::{js_max, js_min};
use crate::mesh::{Mesh, MeshBuilder};
use crate::vec3::{Vec3, cross, distance, dot, length as len, lerp_weighted as lerp, mid, scale, sub, unit_recip as unit};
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

/// Faces this near an edge, in widths, are worked on, and the rest of the part is put back as it was: a rim is worked out many
/// times over, each time as dear as what it is given. And how many rows of their neighbors come along.
const NEAR_WIDTHS: f64 = 3.0;
const NEAR_ROWS: usize = 2;

/// The faces beveled, how many edges that took, how many steps a section has, the narrowest a strip gets and where, if that is less
/// than the width, and the edges left crisp.
pub(crate) struct Over {
    pub faces: Arc<Mesh>,
    pub edges: u32,
    pub segments: f64,
    pub least: Option<(f64, Vec3)>,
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
    /// The faces at one of its ends or beside it can't take it.
    Place,
    /// So many edges, all that hang together there, of which too few could be made.
    Group(u32),
}

/// The edges left crisp in words, the first few by name, or None where there are none.
pub(crate) fn crisp_text(crisp: &[Crisp]) -> Option<String> {
    const SHOWN: usize = 6;
    let one = |c: &Crisp| match c.why {
        CrispWhy::InnerCorner => format!("the edge at {}, at an inner corner between two beveled edges", at(&c.at)),
        CrispWhy::NoRoom => format!("{} of the edge at {}, with no room for the width", ft_text(c.length_ft), at(&c.at)),
        CrispWhy::Short => format!("the edge at {}, {} long and too short for the width", at(&c.at), ft_text(c.length_ft)),
        CrispWhy::Place => format!("the edge at {}, {} long, where the faces beside it or at its end can't take it", at(&c.at), ft_text(c.length_ft)),
        CrispWhy::Group(n) => format!("the {n} edges at {}, where the faces beside them or at their ends can't take the bevel", at(&c.at)),
    };
    let mut said: Vec<String> = crisp.iter().take(SHOWN).map(one).collect();
    if crisp.len() > SHOWN {
        said.push(format!("{} more", crisp.len() - SHOWN));
    }
    (!said.is_empty()).then(|| format!("left crisp: {}", said.join("; ")))
}

/// An edge to bevel: its corners, whether it stands out, and how far its faces bend, in degrees.
pub(super) struct Link {
    pub(super) ends: [u32; 2],
    pub(super) outer: bool,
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
pub(super) fn links_of(m: &HullMesh, edges: &[[u32; 2]]) -> Option<Vec<Link>> {
    let (uses, normals) = (edge_uses(m), normals(m));
    let mut had = HashSet::new();
    let once = edges.iter().filter(|e| had.insert(key_of(e[0], e[1])));
    once.map(|e| bend_at(m, &uses, &normals, e[0], e[1]).map(|(bend, outer)| Link { ends: *e, outer, bend })).collect()
}

/// The links at each corner.
pub(super) fn at_corners(links: &[Link]) -> BTreeMap<u32, Vec<usize>> {
    let mut out: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (i, l) in links.iter().enumerate() {
        l.ends.iter().for_each(|v| out.entry(*v).or_default().push(i));
    }
    out
}

/// The cosine of the angle at corner v between two links: -1 where they run straight on.
pub(super) fn turn_at(m: &HullMesh, v: u32, a: &Link, b: &Link) -> f64 {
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

/// Of links that meet at a corner, the two that are one run there; None for one alone, and where no two go on more nearly
/// straight than any others.
pub(super) fn through(m: &HullMesh, v: u32, links: &[Link], l: &[usize]) -> Option<[usize; 2]> {
    let mut pairs: Vec<(f64, usize, usize)> = vec![];
    for (k, a) in l.iter().enumerate() {
        pairs.extend(l[k + 1..].iter().map(|b| (turn_at(m, v, &links[*a], &links[*b]), *a, *b)));
    }
    pairs.sort_by(|p, q| p.0.total_cmp(&q.0));
    pairs.first().filter(|p| pairs.get(1).is_none_or(|q| q.0 - p.0 > CLEARLY)).map(|p| [p.1, p.2])
}

/// The links of each kind at each corner, but for those left `out`.
fn kinds_at(links: &[Link], out: &HashSet<usize>) -> Vec<(u32, Vec<usize>)> {
    let of = |all: &[usize], outer: bool| all.iter().copied().filter(|i| links[*i].outer == outer && !out.contains(i)).collect();
    at_corners(links).iter().flat_map(|(v, all)| [(*v, of(all, true)), (*v, of(all, false))]).collect()
}

/// Why these edges aren't for the surface beside them, though the flat faces refuse them.
pub(crate) enum Unfit {
    /// Three or more of a kind meet here and no two go on in one another. Each strip would run out to a point, and leave the
    /// corner standing as a spike.
    Corner(Vec3),
    /// Each is one straight edge that ends, between flat faces with room for the width: what stops it is how it ends, and here it
    /// would only run out to a point at both ends.
    Flat,
}

pub(crate) fn unfit_for(m: &HullMesh, edges: &[[u32; 2]], width: f64) -> Option<Unfit> {
    let links = links_of(m, edges)?;
    let odd = odd_links(m, &links);
    if let Some((v, _)) = kinds_at(&links, &odd).iter().find(|(v, l)| l.len() > 2 && through(m, *v, &links, l).is_none()) {
        return Some(Unfit::Corner(m.pos[*v as usize]));
    }
    let straight = |r: &Run| {
        let all = unit(&sub(&r.line[r.line.len() - 1], &r.line[0]));
        !r.closed && r.edges().all(|[a, b]| dot(&unit(&sub(&b, &a)), &all) > cos(DEG))
    };
    if !runs_of(m, &links, &odd).iter().all(straight) {
        return None;
    }
    // From the middle of each edge a width back into both faces: the way there is flat.
    let around = Around::of(m);
    let flat = |t: u32, [a, b]: [u32; 2]| -> bool {
        let tri = &m.tris[t as usize].v;
        let (p, q) = (&m.pos[a as usize], &m.pos[b as usize]);
        let Some(third) = tri.iter().find(|v| **v != a && **v != b) else { return false };
        let (along, into) = (unit(&sub(q, p)), sub(&m.pos[*third as usize], p));
        let back = unit(&sub(&into, &scale(&along, dot(&into, &along))));
        let from = SurfacePoint { tri: t, w: tri.map(|v| if v == *third { 0.0 } else { 0.5 }) };
        matches!(walk_on(m, &around, &from, &back, width), Ok(WalkResult::WalkEnd { dir, .. }) if dot(&dir, &back) > cos(MIN_BEND_DEG * DEG))
    };
    links.iter().all(|l| around.on(key_of(l.ends[0], l.ends[1])).iter().all(|t| flat(*t, l.ends))).then_some(Unfit::Flat)
}

/// The runs of the links but for those left `out`, the longest first.
fn runs_of(m: &HullMesh, links: &[Link], out: &HashSet<usize>) -> Vec<Run> {
    // At each corner, which link each goes on in.
    let mut next: HashMap<(u32, usize), usize> = HashMap::new();
    for (v, l) in kinds_at(links, out) {
        if let Some([a, b]) = through(m, v, links, &l) {
            next.extend([((v, a), b), ((v, b), a)]);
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

/// Which faces are within NEAR_WIDTHS of these edges by their boxes, or next to one that is, or next to that, as a face cut may
/// need a corner on an edge it shares, however far off; with all of each flat face of several.
pub(super) fn near_faces(faces: &Arc<Mesh>, m: &HullMesh, uses: &EdgeUses, edges: &[[Vec3; 2]], width: f64) -> HashSet<u32> {
    let boxed = |ps: &[&Vec3], by: f64| -> [Vec3; 2] {
        let of = |pick: fn(f64, f64) -> f64, from: f64, by: f64| std::array::from_fn(|k| ps.iter().fold(from, |m, p| pick(m, p[k])) + by);
        [of(js_min, f64::INFINITY, -by), of(js_max, f64::NEG_INFINITY, by)]
    };
    let rims: Vec<[Vec3; 2]> = edges.iter().map(|[a, b]| boxed(&[a, b], NEAR_WIDTHS * width)).collect();
    let pos = faces.shape.pos.view();
    let is_near = |f: &u32| faces.tris(*f).any(|t| {
        let [lo, hi] = boxed(&pos.tri(t), 0.0);
        rims.iter().any(|[l, h]| (0..3).all(|k| lo[k] <= h[k] && hi[k] >= l[k]))
    });
    let mut near: HashSet<u32> = (0..faces.faces()).filter(is_near).collect();
    for row in 0..=NEAR_ROWS {
        let groups: HashSet<u32> = near.iter().map(|f| faces.group_of(*f)).collect();
        near = (0..faces.faces()).filter(|f| groups.contains(&faces.group_of(*f))).collect();
        if row < NEAR_ROWS {
            let beside: Vec<u32> = uses.values().filter(|l| l.iter().any(|t| near.contains(&m.tris[*t as usize].face))).flatten().map(|t| m.tris[*t as usize].face).collect();
            near.extend(beside);
        }
    }
    near
}

/// These faces of a mesh as a mesh of their own.
pub(super) fn some_faces(m: &Arc<Mesh>, is: impl Fn(u32) -> bool) -> Arc<Mesh> {
    let mut b = MeshBuilder::new(0, 0);
    (0..m.faces()).filter(|f| is(*f)).for_each(|f| { b.copy_face(m, f); });
    b.finish(Some(m))
}

/// The edges of a mesh with a face on one side alone, by their places.
pub(super) fn open_edges(m: &Arc<Mesh>) -> HashSet<[[u64; 3]; 2]> {
    let h = to_mesh(m);
    let bits = |v: u32| h.pos[v as usize].map(|x| (x + 0.0).to_bits());
    edge_uses(&h).iter().filter(|(_, l)| l.len() == 1).map(|(k, _)| { let (a, b) = (bits(k.0), bits(k.1)); if a < b { [a, b] } else { [b, a] } }).collect()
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
    let crisp = crisp_odd(&m, &links, &odd);
    let sharpest = links.iter().fold(0.0, |b, l| js_max(b, l.bend));
    let segments = if o.round { o.segments.unwrap_or_else(|| js_max(MIN_SEGMENTS, (sharpest / SEGMENT_TURN_DEG - 1e-9).ceil())) } else { 1.0 };
    let runs = runs_of(&m, &links, &odd);
    let done = |x: Rounded| Over { faces: x.faces, edges: x.edges, segments, least: x.least, crisp: crisp.iter().cloned().chain(x.crisp).collect() };
    let near = near_faces(faces, &m, &edge_uses(&m), &links.iter().map(|l| l.ends.map(|v| m.pos[v as usize])).collect::<Vec<_>>(), o.width);
    if near.len() < faces.faces() as usize {
        let part = some_faces(faces, |f| near.contains(&f));
        let x = round_runs(&part, runs.clone(), o, segments, what)?;
        if open_edges(&part) == open_edges(&x.faces) {
            let far = some_faces(faces, |f| !near.contains(&f));
            let mut all = MeshBuilder::new(0, 0);
            [&far, &x.faces].into_iter().for_each(|m| { all.copy_faces(m, 0..m.faces()); });
            return Ok(done(Rounded { faces: all.finish(Some(faces)), ..x }));
        }
    }
    Ok(done(round_runs(faces, runs, o, segments, what)?))
}

/// Runs rounded: the faces, how many edges that took, the narrowest of it, and what of them stays crisp.
struct Rounded {
    faces: Arc<Mesh>,
    edges: u32,
    least: Option<(f64, Vec3)>,
    crisp: Vec<Crisp>,
}

fn round_runs(faces: &Arc<Mesh>, runs: Vec<Run>, o: &BevelOptionsResult, segments: f64, what: &str) -> Result<Rounded, Stop> {
    let refuse = |text: &str| -> Stop { SohError::new(format!("{what}: {text}")).into() };
    let (mut rounded, mut least, mut crisp) = (0, None::<(f64, Vec3)>, vec![]);
    let mut todo: VecDeque<Run> = runs.into();
    let mut now = faces.clone();
    let mut work = MOST_WORK * NARROW_WORK;
    while let Some(run) = todo.pop_front() {
        let mut solid = if run.outer { inside_out(&now) } else { now.clone() };
        let mut m = to_mesh(&solid);
        let skin = Skin::of(&m);
        let line: Vec<[Vec3; 2]> = run.edges().collect();
        let drawn = draw_back(&mut m, &line, o.width);
        if blunt(&mut m, &line, o.width) || drawn {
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
        let made = round_rim(&u, o.width, segments, !o.round, what, &|made| skin.fold(&to_mesh(made), CROSSED_WIDTHS * o.width));
        work -= given - u.left();
        if !(work > 0.0) {
            return Err(refuse("these edges are too long and too fine to bevel at once, it takes too long to work out; bevel fewer of them at a time"));
        }
        match made {
            Some((made, told)) if told.full >= LEAST_FULL * told.length => {
                now = if run.outer { inside_out(&made) } else { made };
                rounded += piece.edges().count() as u32;
                least = least.into_iter().chain(told.least).min_by(|a, b| a.0.total_cmp(&b.0));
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
    Ok(Rounded { faces: now, edges: rounded, least, crisp })
}
