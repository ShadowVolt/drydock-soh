// SPDX-License-Identifier: MIT
//! Four faults of a part's surface that show in the light and in nothing else, for the shape notes (diagnostics_shape.rs, which has their words):
//!
//! - **`ragged-seam`:** the points of a crisp line go to and fro about it in teeth of about one size, as where a cut runs through sides that aren't flat.
//!   A polygon, a curve and a zigzag that was drawn aren't, nor is a polygon with more points on its sides, as where a cutter's round corner runs over the
//!   faces of a hull.
//! - **`thin-wedges`:** long narrow triangles side by side, with a jump in the light over both of their long sides, which show as a fan of streaks. A strip
//!   of four-sided faces isn't, and neither is the tip of a cone.
//! - **`flat-bands`:** rows of edges at which the surface bends a little and is lit flat, so that a round wall shows in bands. A chamfer along a curved
//!   edge is lit flat on purpose, and isn't one.
//! - **`light-breaks`:** edges at which the surface hardly bends and the light jumps, all along.
//!
//! The last three are told only of a part that is otherwise lit smooth: one that is shaded flat on purpose has nothing of them. A bend is in degrees between
//! the faces' own normals, a jump of the light in degrees between the normals stored at the corners.
//!
//! The numbers are choices, tuned on real ships. Eight by several builders, about 5,000 parts, have no ragged seam, wedge or band by them, and light that
//! breaks on five parts. A sound ship is to get none of these notes, so where a fault can't be told from a shape that was meant, nothing is said.

use crate::build::hull::welded_view::with_view;
use crate::checks::diagnostics_shape::{invisible, spread, Found};
use crate::geometry::normals::SMOOTH_CREASE_DEG;
use crate::js::jsmath::acos;
use crate::js::jsnum::{js_max, js_min, js_sign};
use crate::mesh::Mesh;
use crate::vec3::{add, add_scaled, clamp, cross, distance, dot, length, mid, sub, unit_recip_or_zero, Vec3};
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;
use std::ops::Range;
use std::sync::Arc;

/// The light is alike on both sides of an edge where it jumps by no more than this.
const LIT_ALIKE_DEG: f64 = 3.0;

/// A crisp line bends by more than the first, and the light jumps over it. One that bends by more than the second is the rim of a sheet seen from both sides, as a door's
/// leaf or a sign: it was drawn, no cut leaves one, and there is no up to tell to from fro by.
const CRISP_DEG: Range<f64> = 20.0..179.0;
/// A line goes on straight where the cosine between the two edges, both seen from the point they share, is under this.
const STRAIGHT_ON: f64 = -0.9;
/// Points of a line nearer to each other than this are one.
const ONE_POINT_FT: f64 = 0.05;
/// How many points in a row go to and fro in a ragged line, and how many about a curve, where the teeth are of about one size too: the largest at most
/// UNEVEN times the middle one.
const TEETH: usize = 5;
const TEETH_ON_A_CURVE: usize = 7;
const UNEVEN: f64 = 2.2;
/// The middle tooth stands off the line by at least TOOTH_FT and TOOTH of a step along it, about 9 degrees. Teeth of more than DRAWN of a step, or with
/// one over DRAWN_FT, were drawn.
const TOOTH_FT: f64 = 0.025;
const TOOTH: f64 = 0.04;
const DRAWN: f64 = 0.25;
const DRAWN_FT: f64 = 1.0;

/// The bends of a round surface: more than the first, which is as good as flat, and less than the second.
const ROUND_DEG: Range<f64> = 1.5..15.0;

/// A wedge is this many times as long as it is wide, and at least WEDGE_FT long; WEDGES of them side by side show.
const WEDGE_ASPECT: f64 = 12.0;
const WEDGE_FT: f64 = 1.0;
const WEDGES: usize = 3;
/// The faces round a point of a surface take up about 360 degrees there, and those round a spike's tip few.
const TIP_DEG: f64 = 180.0;

/// This many edges in a row are bands. Next to each other, one band is at most BAND_UNEVEN times as wide as the other.
const BANDS: usize = 8;
const BAND_UNEVEN: f64 = 3.0;
/// A flat face with more edges of a round surface about it than this is no band.
const BAND_EDGES: usize = 64;
/// A band is a piece of a chamfer where the light breaks along both of its sides and the surface bends the same way over both, by less than this: a
/// chamfer takes the bend of the edge it was made on in two. A wall between two rims bends by 90 degrees over each, or not the same way.
const CHAMFER_DEG: f64 = 80.0;
/// Two sides of a band are across from each other where the cosine between the ways from them into it is under this.
const ACROSS: f64 = -0.5;

/// The light breaks where the surface bends by less than BREAK_BEND_DEG and the light jumps by more than BREAK_DEG, and by BREAK_OVER_DEG more than the
/// bend. A row of such edges shorter than BREAK_FT is too small to matter.
const BREAK_BEND_DEG: f64 = 12.0;
const BREAK_DEG: f64 = 4.0;
const BREAK_OVER_DEG: f64 = 3.0;
const BREAK_FT: f64 = 5.0;
/// An edge shorter than this, or beside a triangle narrower than NARROW_FT, says nothing of bands and breaks.
const SHORT_FT: f64 = 0.3;
const NARROW_FT: f64 = 0.02;

/// What was found of one kind in one part.
pub struct Seam {
    /// `count`: teeth, wedges or edges, by the kind. `faces`: those beside them.
    pub found: Found,
    /// The largest of them, in feet: how far a tooth stands off the line, how long a wedge is, how wide a band is, how far a row of breaking edges runs.
    pub size_ft: f64,
}

/// What was found in one part, by kind.
#[derive(Default)]
pub struct SeamLines {
    pub ragged: Option<Seam>,
    pub wedges: Option<Seam>,
    pub bands: Option<Seam>,
    pub breaks: Option<Seam>,
}

/// Looks through `drawn`, the meshes of one part that are drawn: one, or every state's of a part with states, of which the one with the most of a kind
/// speaks for all. `shaded`: the part is one whose light is its builder's to set, so it is looked at for wedges, bands and breaks too. The caller asks only of parts whose faces
/// Model can change, and keeps the answer on the part.
pub fn seam_lines(drawn: &[&Arc<Mesh>], shaded: bool) -> SeamLines {
    let mut out = SeamLines::default();
    for m in drawn {
        let s = surface_of(m);
        let smooth = shaded && lit_smooth(&s);
        let look = |f: fn(&Surface) -> Vec<Place>| if smooth { f(&s) } else { vec![] };
        let found = [ragged(&s), look(wedges), look(bands), look(breaks)];
        for (kept, places) in [&mut out.ragged, &mut out.wedges, &mut out.bands, &mut out.breaks].into_iter().zip(found) {
            let new = seam_of(&s, places);
            if new.as_ref().is_some_and(|n| kept.as_ref().is_none_or(|k| k.found.count < n.found.count)) {
                *kept = new;
            }
        }
    }
    out
}

// ------------------------------------------------------------------ the surface

struct Tri {
    v: [u32; 3],
    /// The normal stored at each corner.
    light: [Vec3; 3],
    /// The way it faces.
    way: Vec3,
    long: f64,
    width: f64,
    face: u32,
    /// The edge from each corner to the next, where just one other triangle has it.
    edges: [Option<usize>; 3],
}

impl Tri {
    /// Which of its corners is at point `v`.
    fn corner(&self, v: u32) -> usize {
        self.v.iter().position(|x| *x == v).unwrap_or(0)
    }

    /// Which of its corners isn't on the edge `v`.
    fn off(&self, v: &[u32; 2]) -> usize {
        self.v.iter().position(|x| !v.contains(x)).unwrap_or(0)
    }
}

/// An edge of just two triangles.
struct Edge {
    v: [u32; 2],
    tris: [usize; 2],
    bend: f64,
    /// How far the light jumps at each of its two points.
    jump: [f64; 2],
    ft: f64,
    /// The surface bends away from the side it shows, as on the outside of a pipe.
    outward: bool,
}

impl Edge {
    fn most(&self) -> f64 {
        js_max(self.jump[0], self.jump[1])
    }

    fn least(&self) -> f64 {
        js_min(self.jump[0], self.jump[1])
    }
}

/// A mesh as welded triangles, without those that are collapsed or can't be seen, and its edges in the order they are first met.
struct Surface {
    pos: Vec<Vec3>,
    tris: Vec<Tri>,
    edges: Vec<Edge>,
}

impl Surface {
    fn at(&self, v: u32) -> &Vec3 {
        &self.pos[v as usize]
    }

    fn middle(&self, e: &Edge) -> Vec3 {
        mid(self.at(e.v[0]), self.at(e.v[1]))
    }
}

/// The angle whose cosine this is, in degrees.
fn degrees(cos: f64) -> f64 {
    (acos(clamp(cos, -1.0, 1.0)) * 180.0) / PI
}

fn surface_of(m: &Arc<Mesh>) -> Surface {
    let hidden: Vec<bool> = (0..m.attrs.blocks()).map(|b| invisible(m.attrs.block(b))).collect();
    with_view(m, |w| {
        let pos = w.m.pos.clone();
        let mut tris: Vec<Tri> = Vec::with_capacity(w.m.tris.len());
        // Where each stored triangle is in `tris`.
        let mut place = vec![None; w.m.tris.len()];
        for (i, t) in w.m.tris.iter().enumerate() {
            let [a, b, c] = t.v;
            if a == b || b == c || c == a || hidden[m.attrs.block_of(t.face)] {
                continue;
            }
            let [p, q, r] = t.v.map(|v| pos[v as usize]);
            let n = cross(&sub(&r, &p), &sub(&q, &p));
            let long = js_max(js_max(distance(&p, &q), distance(&q, &r)), distance(&r, &p));
            place[i] = Some(tris.len());
            tris.push(Tri {
                v: t.v,
                light: std::array::from_fn(|k| unit_recip_or_zero(&t.c[k].normal)),
                way: unit_recip_or_zero(&n),
                long,
                width: length(&n) / long,
                face: t.face,
                edges: [None; 3],
            });
        }
        let mut edges: Vec<Edge> = vec![];
        for (&(lo, hi), users) in w.uses.iter() {
            let mut users = users.iter().filter_map(|t| place[*t as usize]);
            let (Some(i), Some(j), None) = (users.next(), users.next(), users.next()) else { continue };
            let v = [lo, hi];
            let (a, b) = (&tris[i], &tris[j]);
            let (off_a, off_b) = (a.off(&v), b.off(&v));
            let (from, to) = (&pos[lo as usize], &pos[hi as usize]);
            edges.push(Edge {
                v,
                tris: [i, j],
                bend: degrees(dot(&a.way, &b.way)),
                jump: v.map(|x| degrees(dot(&a.light[a.corner(x)], &b.light[b.corner(x)]))),
                ft: distance(from, to),
                outward: dot(&sub(&pos[b.v[off_b] as usize], from), &a.way) < 0.0,
            });
            // The side after the corner that isn't on the edge.
            tris[i].edges[(off_a + 1) % 3] = Some(edges.len() - 1);
            tris[j].edges[(off_b + 1) % 3] = Some(edges.len() - 1);
        }
        Surface { pos, tris, edges }
    })
}

/// Whether most of the round surface is lit as one, by the length of its edges.
fn lit_smooth(s: &Surface) -> bool {
    let (mut soft, mut all) = (0.0, 0.0);
    for e in s.edges.iter().filter(|e| is_round(e)) {
        all += e.ft;
        if e.most() < 0.5 * e.bend {
            soft += e.ft;
        }
    }
    soft * 2.0 > all
}

fn is_round(e: &Edge) -> bool {
    e.bend > ROUND_DEG.start && e.bend < ROUND_DEG.end
}

// ------------------------------------------------------------------ what is found

/// One place of a kind: a run of teeth, a fan of wedges, an edge between two bands, a row of edges where the light breaks.
struct Place {
    size: f64,
    count: usize,
    tris: Vec<usize>,
    points: Vec<Vec3>,
}

/// The places together, the largest first.
fn seam_of(s: &Surface, mut places: Vec<Place>) -> Option<Seam> {
    places.sort_by(|a, b| b.size.total_cmp(&a.size));
    let size_ft = places.first()?.size;
    let faces: HashSet<u32> = places.iter().flat_map(|p| &p.tris).map(|t| s.tris[*t].face).collect();
    let points: Vec<Vec3> = places.iter().flat_map(|p| p.points.iter().copied()).collect();
    let count = places.iter().map(|p| p.count).sum::<usize>() as f64;
    Some(Seam { found: Found { faces: faces.len() as f64, count, points: spread(&points) }, size_ft })
}

/// The numbers under `n` in groups, each of those that lead to one another. `next` adds what one leads to.
fn groups(n: usize, next: impl Fn(usize, &mut Vec<usize>)) -> Vec<Vec<usize>> {
    let (mut met, mut out, mut to) = (vec![false; n], vec![], vec![]);
    for first in 0..n {
        if std::mem::replace(&mut met[first], true) {
            continue;
        }
        let mut group = vec![first];
        let mut k = 0;
        while k < group.len() {
            next(group[k], &mut to);
            group.extend(to.drain(..).filter(|t| !std::mem::replace(&mut met[*t], true)));
            k += 1;
        }
        out.push(group);
    }
    out
}

// ------------------------------------------------------------------ ragged seams

/// A point of a crisp line.
struct Point {
    at: Vec3,
    /// The way the surface looks there, of any length.
    up: Vec3,
    /// How many edges of the line lie before it.
    edges: usize,
}

fn ragged(s: &Surface) -> Vec<Place> {
    let crisp: Vec<usize> = (0..s.edges.len()).filter(|i| s.edges[*i].bend > CRISP_DEG.start && s.edges[*i].bend < CRISP_DEG.end && s.edges[*i].most() > LIT_ALIKE_DEG && s.edges[*i].ft > 1e-3).collect();
    let mut at: HashMap<u32, Vec<usize>> = HashMap::new();
    for i in &crisp {
        s.edges[*i].v.iter().for_each(|v| at.entry(*v).or_default().push(*i));
    }
    let other = |i: usize, v: u32| s.edges[i].v[usize::from(s.edges[i].v[0] == v)];
    let away = |i: usize, v: u32| unit_recip_or_zero(&sub(s.at(other(i, v)), s.at(v)));
    // The edge a line goes on with past `v`: the only other one there, or the one straight on.
    let goes = |i: usize, v: u32| -> Option<usize> {
        let back = away(i, v);
        let mut rest = at.get(&v)?.iter().filter(|x| **x != i).map(|x| (*x, dot(&away(*x, v), &back)));
        let mut best = rest.next()?;
        let mut only = true;
        for x in rest {
            only = false;
            if x.1 < best.1 {
                best = x;
            }
        }
        (only || best.1 < STRAIGHT_ON).then_some(best.0)
    };
    let mut used = vec![false; s.edges.len()];
    let mut out = vec![];
    for first in crisp {
        if used[first] {
            continue;
        }
        // Back to where the line starts, or once round it.
        let (mut e, mut v) = (first, s.edges[first].v[0]);
        let mut met = HashSet::from([first]);
        while let Some(n) = goes(e, v).filter(|n| !used[*n] && met.insert(*n)) {
            (e, v) = (n, other(n, v));
        }
        let mut line = vec![Point { at: *s.at(v), up: [0.0; 3], edges: 0 }];
        let mut along: Vec<usize> = vec![];
        let mut next = Some(e);
        while let Some(i) = next.filter(|i| !used[*i]) {
            used[i] = true;
            along.push(i);
            v = other(i, v);
            if line.last().is_some_and(|q| distance(&q.at, s.at(v)) >= ONE_POINT_FT) {
                let [a, b] = s.edges[i].tris.map(|t| s.tris[t].way);
                line.push(Point { at: *s.at(v), up: add(&a, &b), edges: along.len() });
            }
            next = goes(i, v);
        }
        out.extend(teeth(&line).into_iter().map(|(run, size)| Place {
            size,
            count: run.len(),
            tris: along[line[run.start].edges..line[run.end - 1].edges].iter().flat_map(|i| s.edges[*i].tris).collect(),
            points: line[run].iter().map(|p| p.at).collect(),
        }));
    }
    out
}

/// The runs of teeth along a line, none of them empty, each with how far its largest tooth stands off.
fn teeth(line: &[Point]) -> Vec<(Range<usize>, f64)> {
    let n = line.len();
    // How far each point stands off the line between its neighbors: above 0 on one side of it, below on the other.
    let mut off = vec![0.0; n];
    for i in 1..n.saturating_sub(1) {
        let (to, on) = (sub(&line[i].at, &line[i - 1].at), sub(&line[i + 1].at, &line[i].at));
        off[i] = js_sign(dot(&cross(&to, &on), &line[i].up)) * length(&cross(&to, &unit_recip_or_zero(&add(&to, &on))));
    }
    // Half of how much more it does than they: a curve's points all stand off alike, and teeth to and fro.
    let mut more = vec![0.0; n];
    for i in 2..n.saturating_sub(2) {
        more[i] = (off[i] - (off[i - 1] + off[i + 1]) / 2.0) / 2.0;
    }
    let mut out: Vec<(Range<usize>, f64)> = vec![];
    for (stands, least, uneven) in [(&off, TEETH, f64::INFINITY), (&more, TEETH_ON_A_CURVE, UNEVEN)] {
        let mut from = 1;
        for i in 1..n {
            // Half the tooth that would do for the middle one: a smaller one ends the run. The line's last point always does.
            // So does a point on the straight line between its neighbors: about a curve it is on a polygon's side, and the points beside it are the corners.
            let tooth = i + 1 < n && js_min(stands[i].abs(), off[i].abs()) >= TOOTH * distance(&line[i - 1].at, &line[i + 1].at) / 4.0;
            if tooth && (i == from || (stands[i] > 0.0) != (stands[i - 1] > 0.0)) {
                continue;
            }
            let run = from..i;
            from = if tooth { i } else { i + 1 };
            if run.len() < least || out.iter().any(|(r, _)| r.start < run.end && run.start < r.end) {
                continue;
            }
            if let Some(most) = of_one_size(&line[run.clone()], &stands[run.clone()], uneven) {
                out.push((run, most));
            }
        }
    }
    out
}

/// How far the largest of a run's teeth stands off, if they are teeth that nobody drew. The run has more than one.
fn of_one_size(run: &[Point], stands: &[f64], uneven: f64) -> Option<f64> {
    let step = run.windows(2).map(|p| distance(&p[0].at, &p[1].at)).sum::<f64>() / (run.len() - 1) as f64;
    let mut all: Vec<f64> = stands.iter().map(|x| x.abs()).collect();
    all.sort_by(f64::total_cmp);
    let (middle, most) = (all[all.len() / 2], all[all.len() - 1]);
    let teeth = middle >= TOOTH_FT && middle >= TOOTH * step && middle <= DRAWN * step;
    (teeth && most <= DRAWN_FT && most <= uneven * middle).then_some(most)
}

// ------------------------------------------------------------------ thin wedges

struct Wedge {
    tri: usize,
    /// Its two long sides.
    long: [usize; 2],
    /// The point they meet in.
    tip: u32,
}

fn wedges(s: &Surface) -> Vec<Place> {
    // Smoothing leaves no jump of more than its crease between faces it lights as one.
    let jumps = |e: usize| s.edges[e].most() > LIT_ALIKE_DEG && s.edges[e].most() < SMOOTH_CREASE_DEG;
    let mut all: Vec<Wedge> = vec![];
    for (tri, t) in s.tris.iter().enumerate() {
        if !(t.long >= WEDGE_ASPECT * t.width && t.long >= WEDGE_FT && t.width >= 1e-3) {
            continue;
        }
        let side = |k: usize| distance(s.at(t.v[k]), s.at(t.v[(k + 1) % 3]));
        let short = (1..3).fold(0, |a, b| if side(b) < side(a) { b } else { a });
        let (Some(a), Some(b)) = (t.edges[(short + 1) % 3], t.edges[(short + 2) % 3]) else { continue };
        if jumps(a) && jumps(b) {
            all.push(Wedge { tri, long: [a, b], tip: t.v[(short + 2) % 3] });
        }
    }
    if all.len() < WEDGES {
        return vec![];
    }
    // How much the faces round each tip take up there. The point of a spike is lit this way and is sound.
    let mut round: HashMap<u32, f64> = all.iter().map(|w| (w.tip, 0.0)).collect();
    for t in &s.tris {
        for (k, v) in t.v.iter().enumerate() {
            if let Some(sum) = round.get_mut(v) {
                let [a, b] = [1, 2].map(|q| unit_recip_or_zero(&sub(s.at(t.v[(k + q) % 3]), s.at(*v))));
                *sum += degrees(dot(&a, &b));
            }
        }
    }
    all.retain(|w| round.get(&w.tip).is_some_and(|r| *r >= TIP_DEG));
    let mut at: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, w) in all.iter().enumerate() {
        w.long.iter().for_each(|e| at.entry(*e).or_default().push(i));
    }
    let beside = |e: usize| at.get(&e).map_or(&[][..], Vec::as_slice);
    // Those that go all the way round are a cone.
    let ends = |g: &[usize]| g.iter().any(|i| all[*i].long.iter().any(|e| beside(*e).len() < 2));
    let fans = groups(all.len(), |i, to| all[i].long.iter().for_each(|e| to.extend(beside(*e))));
    let fan = |g: Vec<usize>| Place {
        size: g.iter().fold(0.0, |m, i| js_max(m, s.tris[all[*i].tri].long)),
        count: g.len(),
        tris: g.iter().map(|i| all[*i].tri).collect(),
        points: g.first().map(|i| *s.at(all[*i].tip)).into_iter().collect(),
    };
    fans.into_iter().filter(|g| g.len() >= WEDGES && ends(g)).map(fan).collect()
}

// ------------------------------------------------------------------ flat bands

/// One side of an edge between two bands: the edge, which of its two triangles, and the way into that one, square to the edge.
struct BandSide {
    edge: usize,
    side: usize,
    into: Vec3,
}

/// The edge across a band, the side of it that looks back, and how wide the band is.
#[derive(Clone, Copy)]
struct Across {
    edge: usize,
    side: usize,
    ft: f64,
}

fn bands(s: &Surface) -> Vec<Place> {
    let flat = |e: &&Edge| is_round(e) && e.least() > 0.7 * e.bend && e.most() < 1.5 * e.bend && e.ft > SHORT_FT;
    let all: Vec<&Edge> = s.edges.iter().filter(flat).collect();
    if all.len() < BANDS {
        return vec![];
    }
    // The way into a triangle from one of its edges, square to the edge.
    let into = |e: &Edge, t: usize| {
        let a = s.at(e.v[0]);
        let along = unit_recip_or_zero(&sub(s.at(e.v[1]), a));
        let w = sub(s.at(s.tris[t].v[s.tris[t].off(&e.v)]), a);
        unit_recip_or_zero(&add_scaled(&w, &along, -dot(&w, &along)))
    };
    // The flat faces, each a group of triangles that hardly bend from one to the next.
    let mut flat_of = vec![0; s.tris.len()];
    let level = |e: &&Edge| e.bend <= ROUND_DEG.start;
    let flats = groups(s.tris.len(), |t, to| s.tris[t].edges.iter().flatten().map(|e| &s.edges[*e]).filter(level).for_each(|e| to.extend(e.tris)));
    for (n, g) in flats.iter().enumerate() {
        g.iter().for_each(|t| flat_of[*t] = n);
    }
    let mut about: HashMap<usize, Vec<BandSide>> = HashMap::new();
    for (edge, e) in all.iter().enumerate() {
        for (side, t) in e.tris.into_iter().enumerate() {
            about.entry(flat_of[t]).or_default().push(BandSide { edge, side, into: into(e, t) });
        }
    }
    // For each side of each edge, the nearest one across the flat face there that bends the same way.
    let mut across: Vec<[Option<Across>; 2]> = vec![[None; 2]; all.len()];
    for list in about.values().filter(|l| l.len() <= BAND_EDGES) {
        for a in list {
            for b in list {
                if a.edge == b.edge || all[a.edge].outward != all[b.edge].outward || dot(&a.into, &b.into) > STRAIGHT_ON {
                    continue;
                }
                let ft = dot(&a.into, &sub(&s.middle(all[b.edge]), &s.middle(all[a.edge])));
                let kept = &mut across[a.edge][a.side];
                if ft > 0.0 && kept.is_none_or(|k| ft < k.ft) {
                    *kept = Some(Across { edge: b.edge, side: b.side, ft });
                }
            }
        }
    }
    // The bands on both sides of an edge are of about one width: a flat field beyond the last one isn't one.
    let alike = |edge: usize, ft: f64| across[edge].iter().flatten().all(|o| ft <= BAND_UNEVEN * o.ft);
    let step = |edge: usize, side: usize| across[edge][side].filter(|o| alike(edge, o.ft) && alike(o.edge, o.ft));
    // How many edges follow in a row on that side, as far as it matters, and the widest band on the way.
    let row = |first: usize, side: usize| {
        let (mut at, mut n, mut wide) = ((first, side), 0, 0.0);
        while let Some(o) = step(at.0, at.1).filter(|o| n < BANDS && o.edge != first) {
            (at, n, wide) = ((o.edge, 1 - o.side), n + 1, js_max(wide, o.ft));
        }
        (n, wide)
    };
    // Whether a flat face is a piece of a chamfer, by its edges but for those to the next bands.
    let mut number: HashMap<[u32; 2], usize> = HashMap::new();
    number.extend(all.iter().enumerate().map(|(i, e)| (e.v, i)));
    let chamfer = |flat: usize| {
        let mut ways: Vec<Vec3> = vec![];
        let mut outward = None;
        for t in &flats[flat] {
            for e in s.tris[*t].edges.iter().flatten().map(|e| &s.edges[*e]).filter(|e| !level(e) && e.most() > LIT_ALIKE_DEG) {
                let side = usize::from(e.tris[0] != *t);
                if number.get(&e.v).is_some_and(|i| across[*i][side].is_some()) {
                    continue;
                }
                if e.bend >= CHAMFER_DEG || outward.replace(e.outward).is_some_and(|o| o != e.outward) {
                    return false;
                }
                ways.push(into(e, *t));
            }
        }
        ways.iter().any(|a| ways.iter().any(|b| dot(a, b) < ACROSS))
    };
    let place = |(i, e): (usize, &&Edge)| {
        let (a, b) = (row(i, 0), row(i, 1));
        (1 + a.0 + b.0 >= BANDS && !e.tris.iter().any(|t| chamfer(flat_of[*t]))).then(|| Place { size: js_max(a.1, b.1), count: 1, tris: e.tris.to_vec(), points: vec![s.middle(e)] })
    };
    all.iter().enumerate().filter_map(place).collect()
}

// ------------------------------------------------------------------ light that breaks

fn breaks(s: &Surface) -> Vec<Place> {
    // At both ends: where a round narrows to a point the light jumps there alone, and shows no line. A jump of more than the crease was set by hand.
    let breaks = |e: &&Edge| {
        e.bend < BREAK_BEND_DEG
            && e.least() > js_max(BREAK_DEG, e.bend + BREAK_OVER_DEG)
            && e.most() < SMOOTH_CREASE_DEG
            && e.ft > SHORT_FT
            && e.tris.iter().all(|t| s.tris[*t].width > NARROW_FT)
    };
    let all: Vec<&Edge> = s.edges.iter().filter(breaks).collect();
    let mut at: HashMap<u32, Vec<usize>> = HashMap::new();
    for (i, e) in all.iter().enumerate() {
        e.v.iter().for_each(|v| at.entry(*v).or_default().push(i));
    }
    let rows = groups(all.len(), |i, to| all[i].v.iter().for_each(|v| to.extend(at.get(v).into_iter().flatten())));
    let row = |g: Vec<usize>| Place {
        size: g.iter().map(|i| all[*i].ft).sum(),
        count: g.len(),
        tris: g.iter().flat_map(|i| all[*i].tris).collect(),
        points: g.iter().map(|i| s.middle(all[*i])).collect(),
    };
    rows.into_iter().map(row).filter(|p| p.size >= BREAK_FT).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::rasterise::tri_normal;
    use crate::js::jsmath::{cos, sin};
    use crate::mesh::MeshBuilder;
    use crate::vec3::Vec2;

    /// A corner, and its light where that isn't its face's own.
    type Lit = (Vec3, Option<Vec3>);

    /// A triangle and a four-sided face, counter-clockwise seen from outside.
    fn three(a: Lit, b: Lit, c: Lit) -> Vec<[Lit; 3]> {
        vec![[a, c, b]]
    }
    fn four(a: Lit, b: Lit, c: Lit, d: Lit) -> Vec<[Lit; 3]> {
        vec![[a, c, b], [a, d, c]]
    }

    fn told(tris: &[[Lit; 3]]) -> SeamLines {
        let mut b = MeshBuilder::new(tris.len(), tris.len());
        for t in tris {
            let own = tri_normal(&t.map(|c| c.0));
            t.iter().for_each(|(p, light)| b.corner(*p, light.unwrap_or(own), [0.0; 2], &[0]));
            b.face(1, &[0], &[], None);
        }
        seam_lines(&[&b.finish(None)], true)
    }

    /// How many there are, how many faces are beside them, and the largest in hundredths of a foot.
    fn figures(s: &Option<Seam>) -> Option<(f64, f64, f64)> {
        s.as_ref().map(|s| (s.found.count, s.found.faces, (s.size_ft * 100.0).round()))
    }

    fn quiet(tris: &[[Lit; 3]]) -> bool {
        let s = told(tris);
        s.ragged.is_none() && s.wedges.is_none() && s.bands.is_none() && s.breaks.is_none()
    }

    fn turn(deg: f64) -> [f64; 2] {
        let a = deg * PI / 180.0;
        [cos(a), sin(a)]
    }

    /// A part of a pipe along y in `n` pieces of `step` degrees, on its upper side.
    fn pipe(r: f64, step: f64, n: usize, y: [f64; 2], smooth: bool) -> Vec<[Lit; 3]> {
        let at = |k: usize, y: f64| {
            let [c, s] = turn((k as f64 - n as f64 / 2.0) * step);
            ([s * r, y, c * r], smooth.then_some([s, 0.0, c]))
        };
        (0..n).flat_map(|k| four(at(k, y[0]), at(k + 1, y[0]), at(k + 1, y[1]), at(k, y[1]))).collect()
    }

    /// A part that is lit smooth, with `more` beside it.
    fn smooth_with(more: Vec<[Lit; 3]>) -> Vec<[Lit; 3]> {
        [pipe(30.0, 5.0, 20, [0.0, 200.0], true), more].concat()
    }

    /// A flat top along `line`, which has it on its left, and the wall under the line. `inner`: the top's far side, point by point.
    fn ledge(line: &[Vec2], inner: fn(&Vec2) -> Vec2) -> Vec<[Lit; 3]> {
        let at = |p: Vec2, z: f64| ([p[0], p[1], z], None);
        let piece = |w: &[Vec2]| {
            let (a, b) = (w[0], w[1]);
            [four(at(a, 0.0), at(b, 0.0), at(inner(&b), 0.0), at(inner(&a), 0.0)), four(at(a, -5.0), at(b, -5.0), at(b, 0.0), at(a, 0.0))].concat()
        };
        line.windows(2).flat_map(piece).collect()
    }
    fn straight(n: usize, y: impl Fn(usize) -> f64) -> Vec<[Lit; 3]> {
        ledge(&(0..n).map(|i| [i as f64, y(i)]).collect::<Vec<_>>(), |p| [p[0], 20.0])
    }
    fn about(n: usize, step: f64, r: impl Fn(usize) -> f64) -> Vec<[Lit; 3]> {
        ledge(&(0..n).map(|i| turn(i as f64 * step).map(|x| x * r(i))).collect::<Vec<_>>(), |p| [p[0] / 2.0, p[1] / 2.0])
    }
    fn to_and_fro(i: usize, ft: f64) -> f64 {
        if i % 2 == 0 { ft } else { -ft }
    }

    #[test]
    fn teeth_are_told_and_a_polygon_a_curve_and_a_drawn_zigzag_are_not() {
        // Twelve points, of which the first and the last have no neighbor on one side.
        assert_eq!(figures(&told(&straight(12, |i| to_and_fro(i, 0.05))).ragged), Some((10.0, 18.0, 10.0)));
        let curved = told(&about(14, 11.46, |i| 5.0 + to_and_fro(i, 0.03))).ragged;
        assert_eq!(figures(&curved).map(|f| (f.0, f.2)), Some((10.0, 6.0)));

        assert!(quiet(&straight(12, |_| 0.0)), "a straight line");
        assert!(quiet(&straight(6, |i| to_and_fro(i, 0.05))), "four teeth");
        assert!(quiet(&straight(12, |i| to_and_fro(i, 0.005))), "teeth nobody sees");
        assert!(quiet(&straight(12, |i| to_and_fro(i, 0.5))), "a zigzag");
        assert!(quiet(&straight(40, |i| 3.0 * sin(i as f64 / 6.0))), "a wave");
        assert!(quiet(&about(25, 15.0, |_| 6.0)), "a circle of 24 points");
        assert!(quiet(&about(9, 45.0, |_| 6.0)), "an octagon");
        // Every other point is in the middle of a side: the corners stand off by 0.6 ft, the others not at all.
        assert!(quiet(&about(17, 11.25, |i| if i % 2 == 0 { 16.0 } else { 16.0 * cos(PI / 16.0) })), "a round corner in eight pieces that crosses an edge on each");
    }

    #[test]
    fn the_rim_of_a_sheet_seen_from_both_sides_is_not_a_seam() {
        let [c, s] = turn(35.0);
        let at = |k: usize| {
            let [x, y] = turn(7.5 * (k % 48) as f64);
            ([300.0 + 6.0 * x, 6.0 * y * c, 6.0 * y * s], None)
        };
        let mid = ([300.0, 0.0, 0.0], None);
        assert!(quiet(&(0..48).flat_map(|k| [three(mid, at(k), at(k + 1)), three(at(k + 1), at(k), mid)].concat()).collect::<Vec<_>>()));
    }

    /// Six wedges, 20 ft long and 0.4 ft wide, that meet in a point of a flat field, each lit its own way there.
    fn fan() -> Vec<[Lit; 3]> {
        let tip = ([200.0, 0.0, 0.0], None);
        let rim = |k: usize| {
            let [c, s] = turn(10.0 * k as f64 - 30.0);
            ([220.0, 2.3 * s, 2.3 * c - 2.3], Some([0.0, s, c]))
        };
        let far = [(rim(6).0, None), ([200.0, 30.0, -0.3], None), ([170.0, 0.0, -0.3], None), ([200.0, -30.0, -0.3], None), (rim(0).0, None)];
        [(0..6).flat_map(|k| three(tip, rim(k), rim(k + 1))).collect(), far.windows(2).flat_map(|w| three(tip, w[0], w[1])).collect::<Vec<_>>()].concat()
    }

    /// A cone's side, each piece lit its own way at the tip.
    fn cone(n: usize, r: f64, h: f64) -> Vec<[Lit; 3]> {
        let at = |k: usize| {
            let [c, s] = turn((k % n) as f64 * 360.0 / n as f64);
            ([300.0 + r * c, r * s, 0.0], Some(unit_recip_or_zero(&[c * h, s * h, r])))
        };
        (0..n).flat_map(|k| three(([300.0, 0.0, h], None), at(k), at(k + 1))).collect()
    }

    #[test]
    fn a_fan_of_wedges_is_told_and_a_strip_of_quads_is_not() {
        assert_eq!(figures(&told(&smooth_with(fan())).wedges), Some((6.0, 6.0, 2004.0)));
        // As narrow and as long, but four-sided: no jump over the diagonals.
        assert!(told(&smooth_with(pipe(4.6, 5.0, 12, [250.0, 270.0], false))).wedges.is_none());
        assert!(quiet(&smooth_with(cone(48, 1.0, 20.0))), "a spike");
        assert!(quiet(&smooth_with(cone(64, 10.0, 10.0))), "a blunt cone");
    }

    #[test]
    fn a_banded_round_wall_is_told() {
        let wall = |pieces: usize| told(&smooth_with(pipe(10.0, 7.5, pieces, [250.0, 260.0], false))).bands;
        // Twelve bands have eleven edges between them.
        assert_eq!(figures(&wall(12)), Some((11.0, 22.0, 131.0)));
        assert_eq!(figures(&wall(9)).map(|f| f.0), Some(8.0));
        assert!(wall(8).is_none(), "seven edges in a row");
    }

    /// A chamfer 1 ft wide round the top of a round post of `r` ft, `bend` degrees over the edge it was made on, the post and its lid smooth.
    fn chamfered_post(r: f64, bend: f64) -> Vec<[Lit; 3]> {
        let (n, [c, s]) = (48, turn(bend / 2.0));
        let [cb, sb] = turn(bend);
        let at = |k: usize, r: f64, z: f64, light: [f64; 2]| {
            let [x, y] = turn((k % n) as f64 * 360.0 / n as f64);
            ([300.0 + r * x, r * y, z], Some([light[0] * x, light[0] * y, light[1]]))
        };
        // The way down from the lid's rim, over the chamfer, then down the side, which leans out where the edge bends less than 90 degrees.
        let (r1, z1) = (r + c, -s);
        let piece = |k: usize| {
            let chamfer = [(k, r, 0.0), (k, r1, z1), (k + 1, r1, z1), (k + 1, r, 0.0)].map(|(k, r, z)| (at(k, r, z, [0.0, 1.0]).0, None));
            let side = [(k, r1, z1), (k, r1 + 5.0 * cb, z1 - 5.0 * sb), (k + 1, r1 + 5.0 * cb, z1 - 5.0 * sb), (k + 1, r1, z1)].map(|(k, r, z)| at(k, r, z, [sb, cb]));
            let up = [0.0, 1.0];
            [three(at(0, 0.0, 0.0, up), at(k, r, 0.0, up), at(k + 1, r, 0.0, up)), four(chamfer[0], chamfer[1], chamfer[2], chamfer[3]), four(side[0], side[1], side[2], side[3])].concat()
        };
        (0..n).flat_map(piece).collect()
    }

    #[test]
    fn a_chamfer_round_a_curved_edge_is_not_a_banded_wall() {
        for bend in [40.0, 60.0, 90.0, 120.0] {
            assert!(told(&smooth_with(chamfered_post(8.0, bend))).bands.is_none(), "{bend}");
        }
        // As steep on both sides as a wall between two rims: 90 degrees over each.
        assert!(told(&smooth_with(chamfered_post(8.0, 180.0))).bands.is_some());
    }

    #[test]
    fn a_part_shaded_flat_on_purpose_is_not() {
        assert!(quiet(&pipe(30.0, 5.0, 20, [0.0, 200.0], false)));
        assert!(quiet(&pipe(30.0, 5.0, 20, [0.0, 200.0], true)), "nor one that is all smooth");
    }

    /// A flat field in two halves of 10 by 20 ft, the second lit as if it leaned by so many degrees at the two ends of the edge between them.
    fn field(lean: [f64; 2]) -> Vec<[Lit; 3]> {
        let light = |deg: f64| {
            let [c, s] = turn(deg);
            Some([s, 0.0, c])
        };
        let at = |x: f64, y: f64, l: Option<Vec3>| ([x, y, 0.0], l);
        let (near, far) = (light(lean[0]), light(lean[1]));
        [
            four(at(100.0, 0.0, None), at(110.0, 0.0, None), at(110.0, 20.0, None), at(100.0, 20.0, None)),
            four(at(110.0, 0.0, near), at(120.0, 0.0, near), at(120.0, 20.0, far), at(110.0, 20.0, far)),
        ]
        .concat()
    }

    #[test]
    fn light_that_breaks_on_a_flat_surface_is_told() {
        assert_eq!(figures(&told(&smooth_with(field([10.0, 10.0]))).breaks), Some((1.0, 2.0, 2000.0)));
        assert!(quiet(&smooth_with(field([10.0, 0.0]))), "it fades out");
        assert!(quiet(&smooth_with(field([3.0, 3.0]))), "nobody sees it");
        assert!(quiet(&field([10.0, 10.0])), "nothing in the part is lit smooth");
    }
}
