// SPDX-License-Identifier: MIT
//! Areas parted along lines over them: what the loop cut and the knife end in (tools_cut.rs). They say which stretches go over which areas; here those become points, lines and
//! areas that lie where the old ones lay.
//!
//! - **All of it is reckoned in the places of the old area** (`surface::Surface`): its `u`, `v`, where its rim is the unit square, the triangle of a cone's side, or its plane
//!   where it hasn't four sides.
//! - **A stretch straight along `u` or `v` is a cubic to the last digit,** and so are the two patches beside it. Any other is the cubic that comes nearest, and where that
//!   leaves the skin it gets a point more.
//! - **On a body of straight lines** a line over an area with straight sides is straight as well, in one piece from place to place, and doesn't follow the twist of one whose corners lie in no plane.
//! - **A loose end inside an area parts nothing** and is left off. A closed line inside an area is joined to the area's rim, as no area can have a hole in it.
//! - **A bent piece without four sides** is parted at once, from its middle to the middles of its sides, on the old skin: left to `make::settled`, which knows the new net
//!   alone, it would move.

use super::cubic::{apart, fitted, handles, nearest, Cubic};
use super::curve::{at as spot, curve, way};
use super::draft::{can_be, held_with, point_in, Draft, Wanted};
use super::net::{Net, OnLine};
use super::patch::{on_rim, AreaKind, Surfaces};
use super::surface::Surface;
use super::went::{Changed, Piece};
use crate::build::hull::frames::point_text;
use crate::companion::body::BodyDrawing;
use crate::format::errors::SohError;
use crate::js::jsmath::atan2;
use crate::vec3::{cross2, distance, dot, length, lerp, sub, unit_recip_or_zero as unit, Vec2, Vec3};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// How far a new line may lie off the skin before it gets a point more, and how far beside the way that was drawn.
const OFF_SKIN_FT: f64 = 0.001;
const BESIDE_FT: f64 = 0.01;
/// A line of a rim this near to the straight way between its ends goes straight.
const STRAIGHT_FT: f64 = 1e-6;
/// cos 40°: what turns more is a corner to the eye.
const COS_CORNER: f64 = 0.766_044_443_118_978;
/// Shares of a line nearer to each other than this are one place.
const ONE_PLACE: f64 = 1e-6;
/// How often pieces are looked through again after some were parted, and how often one line may be parted.
const ROUNDS: usize = 8;
const DEEPEST: u32 = 5;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum On {
    Point(u32),
    Line(OnLine),
    Inside { area: u32, uv: Vec2 },
}

#[derive(Clone, Copy)]
struct Node {
    on: On,
    /// It is a point of the body afterward, also where a line only goes through it.
    kept: bool,
}

/// A way over an area: places, each with its share of the length.
#[derive(Clone)]
struct Path {
    uv: Vec<Vec2>,
    s: Vec<f64>,
}

fn mix(a: &Vec2, b: &Vec2, t: f64) -> Vec2 {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

impl Path {
    fn straight(a: Vec2, b: Vec2) -> Path {
        Path { uv: vec![a, b], s: vec![0.0, 1.0] }
    }

    fn measured(on: &Surface, uv: Vec<Vec2>) -> Path {
        if uv.len() < 3 {
            return Path { s: (0..uv.len()).map(|k| k as f64).collect(), uv };
        }
        let at: Vec<Vec3> = uv.iter().map(|x| on.at(*x)).collect();
        let mut s = vec![0.0];
        let mut far = 0.0;
        for w in at.windows(2) {
            far += distance(&w[0], &w[1]);
            s.push(far);
        }
        s.iter_mut().for_each(|x| *x = if far > 0.0 { *x / far } else { 0.0 });
        s[uv.len() - 1] = 1.0;
        Path { uv, s }
    }

    fn at(&self, t: f64) -> Vec2 {
        let k = (1..self.s.len() - 1).find(|k| t < self.s[*k]).unwrap_or(self.s.len() - 1);
        let by = self.s[k] - self.s[k - 1];
        mix(&self.uv[k - 1], &self.uv[k], if by > 0.0 { (t - self.s[k - 1]) / by } else { 0.0 })
    }

    fn turned(&self) -> Path {
        Path { uv: self.uv.iter().rev().copied().collect(), s: self.s.iter().rev().map(|x| 1.0 - x).collect() }
    }

    fn cut(&self, t: f64) -> [Path; 2] {
        let m = self.at(t);
        let (mut a, mut b) = (Path { uv: vec![], s: vec![] }, Path { uv: vec![m], s: vec![0.0] });
        for (p, s) in self.uv.iter().zip(&self.s) {
            if *s < t {
                a.uv.push(*p);
                a.s.push(s / t);
            } else if *s > t {
                b.uv.push(*p);
                b.s.push((s - t) / (1.0 - t));
            }
        }
        a.uv.push(m);
        a.s.push(1.0);
        [a, b]
    }

    /// The way it sets out.
    fn sets_out(&self) -> Vec2 {
        let a = self.uv[0];
        let b = self.uv[1..].iter().find(|p| (p[0] - a[0]).abs() + (p[1] - a[1]).abs() > 1e-9).unwrap_or(&a);
        [b[0] - a[0], b[1] - a[1]]
    }
}

#[derive(Clone)]
struct Edge {
    ends: [usize; 2],
    path: Path,
}

/// A line of an area's rim, the way the ring goes.
struct RimLine {
    line: u32,
    forward: bool,
    from: u32,
    path: Path,
}

struct Cut {
    /// `flat`: its pieces are flat whatever their corners, and no line leaves its plane.
    surface: Surface,
    /// All of its rim is straight, on a body whose new lines are straight, and nobody shaped its middle: then what parts it is straight too, also where its corners don't lie
    /// in one plane. Curved lines there would swell as soon as a point of theirs is pulled, between faces that don't.
    straight: bool,
    rim: Vec<RimLine>,
    edges: Vec<Edge>,
}

/// A side of a piece: one half of an edge of it.
#[derive(Clone)]
struct Half {
    from: usize,
    to: usize,
    path: Path,
    /// The line of the old rim that it lies on, with the shares it goes from and to.
    rim: Option<(u32, f64, f64)>,
}

pub struct Carved {
    pub changed: Changed,
    /// Areas parted, and what they are now.
    pub parted: usize,
    pub pieces: usize,
    /// Lines that ended inside an area.
    pub left_off: usize,
}

pub struct Carve<'n> {
    net: &'n Net<'n>,
    nodes: Vec<Node>,
    /// The nodes that are points of the body, and those on a line.
    at_point: HashMap<u32, usize>,
    on_line: HashMap<u32, Vec<usize>>,
    cuts: BTreeMap<u32, Cut>,
    left_off: usize,
}

impl<'n> Carve<'n> {
    pub fn new(net: &'n Net<'n>) -> Carve<'n> {
        Carve { net, nodes: vec![], at_point: HashMap::new(), on_line: HashMap::new(), cuts: BTreeMap::new(), left_off: 0 }
    }

    /// The number of a place, the same one for the same point and the same place on a line.
    pub fn node(&mut self, on: On, kept: bool) -> usize {
        let on = match on {
            On::Line(o) => match self.net.line_by(o.line) {
                Some(l) if o.at <= ONE_PLACE => On::Point(l.ends[0]),
                Some(l) if o.at >= 1.0 - ONE_PLACE => On::Point(l.ends[1]),
                _ => on,
            },
            _ => on,
        };
        let there = match on {
            On::Point(p) => self.at_point.get(&p).copied(),
            On::Line(o) => self.on_line.get(&o.line).and_then(|l| l.iter().copied().find(|i| matches!(self.nodes[*i].on, On::Line(q) if (q.at - o.at).abs() <= ONE_PLACE))),
            On::Inside { .. } => None,
        };
        if let Some(i) = there {
            self.nodes[i].kept |= kept;
            return i;
        }
        self.nodes.push(Node { on, kept });
        let i = self.nodes.len() - 1;
        match on {
            On::Point(p) => drop(self.at_point.insert(p, i)),
            On::Line(o) => self.on_line.entry(o.line).or_default().push(i),
            On::Inside { .. } => {}
        }
        i
    }

    /// A new point inside an area.
    fn inner_node(&mut self, area: u32, uv: Vec2) -> usize {
        self.node(On::Inside { area, uv }, true)
    }

    fn cut_of(&mut self, area: u32) -> Result<&mut Cut, SohError> {
        if !self.cuts.contains_key(&area) {
            let new = Cut::of(self.net, area)?;
            for l in &new.rim {
                self.node(On::Point(l.from), false);
            }
            self.cuts.insert(area, new);
        }
        self.cuts.get_mut(&area).ok_or_else(|| SohError::new(format!("there is no face {area}")))
    }

    /// A stretch straight over an area in its `u`, `v`.
    pub fn stretch(&mut self, area: u32, from: usize, to: usize) -> Result<(), SohError> {
        let [a, b] = [from, to].map(|n| self.nodes[n].on);
        let net = self.net;
        let cut = self.cut_of(area)?;
        let path = Path::straight(cut.uv(net, &a), cut.uv(net, &b));
        cut.edges.push(Edge { ends: [from, to], path });
        Ok(())
    }

    /// A stretch over an area along the straight way between its ends, put on the skin.
    pub fn over(&mut self, area: u32, from: usize, to: usize) -> Result<(), SohError> {
        const STEPS: u32 = 8;
        let [a, b] = [from, to].map(|n| self.nodes[n].on);
        let net = self.net;
        let cut = self.cut_of(area)?;
        let (from_uv, to_uv) = (cut.uv(net, &a), cut.uv(net, &b));
        let uv = if cut.surface.is_plane() {
            vec![from_uv, to_uv]
        } else {
            let (p, q) = (cut.surface.at(from_uv), cut.surface.at(to_uv));
            let mut uv = vec![from_uv];
            for k in 1..STEPS {
                let t = f64::from(k) / f64::from(STEPS);
                let near = mix(uv.last().unwrap_or(&from_uv), &to_uv, 1.0 / f64::from(STEPS + 1 - k));
                let at = cut.surface.nearest(&lerp(&p, &q, t), near);
                uv.push(at.map(|x| x.clamp(0.0, 1.0)));
            }
            uv.push(to_uv);
            uv
        };
        cut.edges.push(Edge { ends: [from, to], path: Path { s: (0..uv.len()).map(|k| k as f64 / (uv.len() - 1) as f64).collect(), uv } });
        Ok(())
    }

    /// The place of a node on the old skin.
    fn place(&self, n: usize) -> Vec3 {
        match self.nodes[n].on {
            On::Point(p) => self.net.at(p),
            On::Line(o) => self.net.line_by(o.line).map_or([f64::NAN; 3], |l| spot(&curve(self.net, o.line, l.ends[0]), o.at)),
            On::Inside { area, uv } => self.cuts.get(&area).map_or([f64::NAN; 3], |c| c.surface.at(uv)),
        }
    }

    /// Whether two places lie on one line of the body.
    pub fn on_one_line(&self, a: usize, b: usize) -> bool {
        let lines = |n: usize| match self.nodes[n].on {
            On::Point(p) => self.net.lines_at(p).to_vec(),
            On::Line(o) => vec![o.line],
            On::Inside { .. } => vec![],
        };
        let there = lines(b);
        lines(a).iter().any(|l| there.contains(l))
    }

    fn inside(&self, n: usize) -> bool {
        matches!(self.nodes[n].on, On::Inside { .. })
    }

    /// The areas parted along the stretches given. `crossing`: the stretches may cross where they share no place yet. `exact`: a line that leaves the skin gets points
    /// more. None where nothing is parted.
    pub fn done(mut self, crossing: bool, exact: bool) -> Result<Option<Carved>, SohError> {
        for area in self.cuts.keys().copied().collect::<Vec<_>>() {
            if crossing {
                self.crossed(area);
            }
            self.cleaned(area);
            if exact {
                self.kept_on_skin(area);
            }
            self.joined_to_rim(area)?;
        }
        self.cuts.retain(|_, c| !c.edges.is_empty());
        if self.cuts.is_empty() {
            return Ok(None);
        }
        self.apart_twice();
        let mut rounds = 0;
        loop {
            let (built, to) = self.built()?;
            let net = Net::of(&to)?;
            let kinds = Surfaces::of(&net);
            let mut again = vec![];
            for (area, new, halves) in built.pieces.iter().filter(|x| rounds < ROUNDS && self.cuts.get(&x.0).is_some_and(|c| !c.surface.flat)) {
                let corners = net.corners(*new);
                // One with three sides may be a cone's side, which is as good as one with four.
                if corners.len() != 4 && kinds.kind(*new) == AreaKind::Smooth {
                    again.push((*area, halves.clone(), (0..halves.len()).filter(|k| corners.contains(&built.ids[&halves[*k].from])).collect::<Vec<_>>()));
                }
            }
            rounds += 1;
            // Where a piece can't be parted so, `make::settled` does it.
            if !again.into_iter().fold(false, |any, (area, halves, corners)| self.middled(area, &halves, &corners) || any) {
                let (parted, pieces) = (self.cuts.len(), built.pieces.len());
                return Ok(Some(Carved { changed: self.finished(built, &net)?, parted, pieces, left_off: self.left_off }));
            }
        }
    }

    // -------------------------------------------------------------- the stretches over one area made ready

    /// Places where two stretches cross.
    fn crossed(&mut self, area: u32) {
        let Some(mut cut) = self.cuts.remove(&area) else { return };
        let mut i = 0;
        while i < cut.edges.len() {
            let mut j = i + 1;
            while j < cut.edges.len() {
                let (a, b) = (&cut.edges[i], &cut.edges[j]);
                let meet = if a.ends.iter().any(|n| b.ends.contains(n)) { None } else { meet([&a.path.uv[0], &a.path.uv[a.path.uv.len() - 1]], [&b.path.uv[0], &b.path.uv[b.path.uv.len() - 1]]) };
                if let Some((s, t)) = meet {
                    let uv = a.path.at(s);
                    let n = self.inner_node(area, uv);
                    for (k, at) in [(i, s), (j, t)] {
                        let [first, second] = cut.edges[k].path.cut(at);
                        let end = cut.edges[k].ends[1];
                        cut.edges[k] = Edge { ends: [cut.edges[k].ends[0], n], path: first };
                        cut.edges.push(Edge { ends: [n, end], path: second });
                    }
                }
                j += 1;
            }
            i += 1;
        }
        self.cuts.insert(area, cut);
    }

    /// Each stretch once, no loose ends, and one line from point to point.
    fn cleaned(&mut self, area: u32) {
        let Some(mut cut) = self.cuts.remove(&area) else { return };
        let mut seen = BTreeSet::new();
        cut.edges.retain(|e| e.ends[0] != e.ends[1] && seen.insert([e.ends[0].min(e.ends[1]), e.ends[0].max(e.ends[1])]));
        let at_node = |edges: &[Edge]| {
            let mut at: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
            edges.iter().enumerate().for_each(|(i, e)| e.ends.iter().for_each(|n| at.entry(*n).or_default().push(i)));
            at
        };
        // Loose ends, back to where something else goes on.
        let mut off: Vec<[usize; 2]> = vec![];
        loop {
            let at = at_node(&cut.edges);
            let loose: BTreeSet<usize> = at.iter().filter(|(n, l)| l.len() == 1 && self.inside(**n)).map(|(_, l)| l[0]).collect();
            if loose.is_empty() {
                break;
            }
            off.extend(loose.iter().map(|i| cut.edges[*i].ends));
            let mut i = 0;
            cut.edges.retain(|_| {
                i += 1;
                !loose.contains(&(i - 1))
            });
        }
        self.left_off += in_one(&off).len();
        // Through places that are no points.
        loop {
            let at = at_node(&cut.edges);
            let Some((n, l)) = at.iter().find(|(n, l)| l.len() == 2 && self.inside(**n) && !self.nodes[**n].kept) else { break };
            let (i, j) = (l[0], l[1]);
            let to_here = |e: &Edge| if e.ends[1] == *n { e.clone() } else { Edge { ends: [e.ends[1], e.ends[0]], path: e.path.turned() } };
            let (a, b) = (to_here(&cut.edges[i]), to_here(&cut.edges[j]));
            let mut uv = a.path.uv;
            uv.extend(b.path.uv.iter().rev().skip(1));
            cut.edges[i] = Edge { ends: [a.ends[0], b.ends[0]], path: Path::measured(&cut.surface, uv) };
            cut.edges.remove(j);
            if a.ends[0] == b.ends[0] {
                // All the way round to one point: it gets two more.
                let path = cut.edges[i].path.clone();
                let [first, rest] = path.cut(1.0 / 3.0);
                let [second, third] = rest.cut(0.5);
                let mids = [&first, &second].map(|p| self.inner_node(area, p.uv[p.uv.len() - 1]));
                let end = a.ends[0];
                cut.edges[i] = Edge { ends: [end, mids[0]], path: first };
                cut.edges.push(Edge { ends: mids, path: second });
                cut.edges.push(Edge { ends: [mids[1], end], path: third });
            }
        }
        // By their length from here on, each by itself.
        for e in &mut cut.edges {
            if e.path.uv.len() > 2 {
                e.path = Path::measured(&cut.surface, std::mem::take(&mut e.path.uv));
            }
        }
        self.cuts.insert(area, cut);
    }

    /// Points more on lines that one cubic can't keep on the skin. A line that is straight in any case gets none.
    fn kept_on_skin(&mut self, area: u32) {
        let Some(mut cut) = self.cuts.remove(&area) else { return };
        let mut todo: Vec<(Edge, u32)> = std::mem::take(&mut cut.edges).into_iter().map(|e| (e, 0)).collect();
        while let Some((e, deep)) = todo.pop() {
            if cut.straight || deep >= DEEPEST || cut.follows(&e) {
                cut.edges.push(e);
                continue;
            }
            let [a, b] = e.path.cut(0.5);
            let n = self.inner_node(area, b.uv[0]);
            todo.push((Edge { ends: [n, e.ends[1]], path: b }, deep + 1));
            todo.push((Edge { ends: [e.ends[0], n], path: a }, deep + 1));
        }
        self.cuts.insert(area, cut);
    }

    /// Joins closed lines inside an area to what lies round them: corner to corner, at least twice.
    fn joined_to_rim(&mut self, area: u32) -> Result<(), SohError> {
        let Some(mut cut) = self.cuts.remove(&area) else { return Ok(()) };
        let corners = self.net.corners(area);
        let ring = self.net.area(area).map_or(vec![], |a| a.ring.clone());
        loop {
            let groups = in_one(&cut.edges.iter().map(|e| e.ends).collect::<Vec<_>>());
            // The one nearest to the rim first: what lies in it is joined to it then.
            let mut loose: Vec<Vec<usize>> = groups.into_iter().filter(|g| g.iter().all(|n| self.inside(*n))).collect();
            if loose.is_empty() {
                break;
            }
            let to_rim = |g: &Vec<usize>| g.iter().map(|n| cut.uv(self.net, &self.nodes[*n].on)).map(|p| cut.from_rim(&p)).fold(f64::INFINITY, f64::min);
            loose.sort_by(|a, b| to_rim(a).total_cmp(&to_rim(b)));
            let own = loose.swap_remove(0);
            let turns = |n: &usize| cut.sharp(*n);
            let pointed: Vec<usize> = own.iter().copied().filter(turns).collect();
            let mine = if pointed.len() > 1 { pointed } else { own.clone() };
            let mut rim: Vec<usize> = vec![];
            for p in if corners.len() > 2 { &corners } else { &ring } {
                rim.push(self.node(On::Point(*p), false));
            }
            let others: Vec<usize> = cut.edges.iter().flat_map(|e| e.ends).chain(rim.iter().copied()).filter(|n| !own.contains(n)).collect::<BTreeSet<_>>().into_iter().collect();
            let mut made = 0;
            for theirs in [&rim, &others] {
                if made > 1 {
                    break;
                }
                let mut ways: Vec<(f64, usize, usize)> = mine.iter().flat_map(|a| theirs.iter().map(move |b| (*a, *b))).map(|(a, b)| (distance(&self.place_in(&cut, a), &self.place_in(&cut, b)), a, b)).collect();
                ways.sort_by(|x, y| x.0.total_cmp(&y.0).then((x.1, x.2).cmp(&(y.1, y.2))));
                let mut used = BTreeSet::new();
                for (_, a, b) in ways {
                    if used.contains(&a) || used.contains(&b) {
                        continue;
                    }
                    let path = Path::straight(cut.uv(self.net, &self.nodes[a].on), cut.uv(self.net, &self.nodes[b].on));
                    if cut.sees(&path) {
                        used.extend([a, b]);
                        cut.edges.push(Edge { ends: [a, b], path });
                        made += 1;
                    }
                }
            }
            if made < 2 {
                let at = point_text(&self.place_in(&cut, own[0]));
                return Err(SohError::new(format!("the closed edge at {at} lies inside a face, and there is no straight way from it to the face's points; draw it with fewer points, or nearer to an edge")));
            }
        }
        self.cuts.insert(area, cut);
        Ok(())
    }

    /// `place` while the area's own cut is taken out.
    fn place_in(&self, cut: &Cut, n: usize) -> Vec3 {
        match self.nodes[n].on {
            On::Inside { uv, .. } => cut.surface.at(uv),
            _ => self.place(n),
        }
    }

    /// No two lines between the same two points: the second gets a point in its middle.
    fn apart_twice(&mut self) {
        let mut seen: BTreeSet<[usize; 2]> = BTreeSet::new();
        for area in self.cuts.keys().copied().collect::<Vec<_>>() {
            let Some(mut cut) = self.cuts.remove(&area) else { continue };
            for e in std::mem::take(&mut cut.edges) {
                let ends = e.ends.map(|n| self.nodes[n].on);
                let there = if let [On::Point(p), On::Point(q)] = ends { self.net.line(p, q).is_some() } else { false };
                if !there && seen.insert([e.ends[0].min(e.ends[1]), e.ends[0].max(e.ends[1])]) {
                    cut.edges.push(e);
                    continue;
                }
                let [a, b] = e.path.cut(0.5);
                let n = self.inner_node(area, b.uv[0]);
                cut.edges.push(Edge { ends: [e.ends[0], n], path: a });
                cut.edges.push(Edge { ends: [n, e.ends[1]], path: b });
            }
            self.cuts.insert(area, cut);
        }
    }

    /// Parts a bent piece from its middle to the middles of its sides. False where that would leave the piece.
    fn middled(&mut self, area: u32, halves: &[Half], corners: &[usize]) -> bool {
        let Some(mut cut) = self.cuts.remove(&area) else { return false };
        let outline: Vec<Vec2> = halves.iter().flat_map(|h| h.path.uv[..h.path.uv.len() - 1].iter().copied()).collect();
        let done = (|| {
            if corners.len() < 3 {
                return false;
            }
            // The middle of each side, by the straight lengths of its lines: a point near it, or a new one.
            enum Mid {
                There(usize),
                New(usize, f64),
            }
            let mut mids = vec![];
            for (k, first) in corners.iter().enumerate() {
                let n = (corners[(k + 1) % corners.len()] + halves.len() - first) % halves.len();
                let side: Vec<usize> = (0..n).map(|i| (first + i) % halves.len()).collect();
                let long: Vec<f64> = side.iter().map(|i| distance(&self.place_in(&cut, halves[*i].from), &self.place_in(&cut, halves[*i].to))).collect();
                let all: f64 = long.iter().sum();
                let mut at = 0.0;
                let mut best: Option<(f64, usize)> = None;
                let mut new = (side[0], 0.5);
                for (i, l) in side.iter().zip(&long) {
                    if *i != side[0] {
                        let off = (at / all - 0.5).abs();
                        if off <= 0.2 && best.is_none_or(|b| off < b.0) {
                            best = Some((off, halves[*i].from));
                        }
                    }
                    if at / all < 0.5 && (at + l) / all >= 0.5 {
                        new = (*i, ((0.5 * all - at) / l).clamp(0.1, 0.9));
                    }
                    at += l;
                }
                mids.push(best.map_or(Mid::New(new.0, new.1), |b| Mid::There(b.1)));
            }
            let place = |m: &Mid| match m {
                Mid::There(n) => cut.uv(self.net, &self.nodes[*n].on),
                Mid::New(h, t) => halves[*h].path.at(*t),
            };
            let ends: Vec<Vec2> = mids.iter().map(place).collect();
            let mean = |l: &[Vec2]| [l.iter().map(|p| p[0]).sum::<f64>() / l.len() as f64, l.iter().map(|p| p[1]).sum::<f64>() / l.len() as f64];
            let at_corners: Vec<Vec2> = corners.iter().map(|k| halves[*k].path.uv[0]).collect();
            let seen = |c: &Vec2| within(c, &outline) && ends.iter().all(|e| stays(&[*c, *e], &outline));
            // One of its lines was parted for the piece beside it: the next round finds the point there.
            let edge_of = |h: &Half| cut.edges.iter().position(|e| e.ends == [h.from, h.to] || e.ends == [h.to, h.from]);
            if mids.iter().any(|m| matches!(m, Mid::New(h, _) if halves[*h].rim.is_none() && edge_of(&halves[*h]).is_none())) {
                return false;
            }
            let Some(middle) = [centroid(&outline), mean(&ends), mean(&at_corners)].into_iter().find(seen) else { return false };
            let c = self.inner_node(area, middle);
            for (m, uv) in mids.iter().zip(&ends) {
                let n = match m {
                    Mid::There(n) => *n,
                    Mid::New(h, t) => {
                        let h = &halves[*h];
                        match h.rim {
                            Some((line, from, to)) => {
                                // The area on the other side may have put one there already.
                                let share = |n: &usize| if let On::Line(o) = self.nodes[*n].on { (o.at - from) / (to - from) } else { f64::NAN };
                                let near = self.on_line.get(&line).and_then(|l| l.iter().copied().find(|n| (share(n) - t).abs() < 0.2 && (0.1..=0.9).contains(&share(n))));
                                near.unwrap_or_else(|| self.node(On::Line(OnLine { line, at: from + (to - from) * t }), true))
                            }
                            None => {
                                let n = self.inner_node(area, *uv);
                                if let Some(i) = cut.edges.iter().position(|e| e.ends == [h.from, h.to] || e.ends == [h.to, h.from]) {
                                    let e = cut.edges[i].clone();
                                    let [a, b] = e.path.cut(if e.ends[0] == h.from { *t } else { 1.0 - t });
                                    cut.edges[i] = Edge { ends: [e.ends[0], n], path: a };
                                    cut.edges.push(Edge { ends: [n, e.ends[1]], path: b });
                                }
                                n
                            }
                        }
                    }
                };
                let to = cut.uv(self.net, &self.nodes[n].on);
                cut.edges.push(Edge { ends: [c, n], path: Path::straight(middle, to) });
            }
            true
        })();
        self.cuts.insert(area, cut);
        done
    }

    // -------------------------------------------------------------- the new net

    /// The new net as far as the rules make it, and what it was made from.
    fn built(&self) -> Result<(Built, BodyDrawing), SohError> {
        let mut draft = Draft::of(self.net.body);
        let used: BTreeSet<usize> = self.cuts.values().flat_map(|c| c.edges.iter().flat_map(|e| e.ends)).collect();
        let mut ids: BTreeMap<usize, u32> = BTreeMap::new();
        for n in &used {
            let id = match self.nodes[*n].on {
                On::Point(p) => p,
                On::Line(o) => point_in(self.net, &mut draft, o)?,
                On::Inside { .. } => draft.point(self.place(*n)),
            };
            ids.insert(*n, id);
        }
        ids.extend(self.at_point.iter().map(|(p, i)| (*i, *p)));
        let mut pieces = vec![];
        for (area, cut) in &self.cuts {
            let turned = self.net.area(*area).is_some_and(|a| a.turned);
            draft.parted(*area, vec![]);
            for halves in cut.pieces(self, &used) {
                let ring: Vec<u32> = halves.iter().map(|h| ids[&h.from]).collect();
                let new = draft.area(&ring, None);
                draft.change_area(new, |a| a.turned = turned);
                pieces.push((*area, new, halves));
            }
            // The new lines, each as the curve that lies on the area.
            for e in &cut.edges {
                let c = cut.cubic(e);
                let [a, b] = e.ends.map(|n| ids[&n]);
                let plain = straight(&c);
                let level = apart(&c, &plain) <= 1e-7;
                let id = draft.line(a, b);
                draft.change_line(id, |l| {
                    l.straight = l.straight && (level || cut.straight);
                    let [p, q] = handles(if level { &plain } else { &c });
                    l.handles = (!l.straight).then_some(if l.ends[0] == a { [p, q] } else { [q, p] });
                    l.held = true;
                });
            }
            // Points where two lines alone meet, at an angle that is a corner to the eye.
            for n in cut.edges.iter().flat_map(|e| e.ends).collect::<BTreeSet<_>>() {
                if self.inside(n) && cut.sharp(n) {
                    draft.change_point(ids[&n], |p| p.corner = true);
                }
            }
        }
        draft.swept();
        can_be(&draft.to)?;
        let to = draft.to.clone();
        Ok((Built { draft, ids, pieces }, to))
    }

    /// What became of the areas, and every shape held. `net` is that of the draft.
    fn finished(&self, x: Built, net: &Net) -> Result<Changed, SohError> {
        let Built { mut draft, ids, pieces } = x;
        let mut want = Wanted::default();
        for (area, new, halves) in &pieces {
            let Some(cut) = self.cuts.get(area) else { continue };
            let corners = net.corners(*new);
            let place: HashMap<u32, Vec2> = halves.iter().map(|h| (ids[&h.from], h.path.uv[0])).collect();
            let ring = net.area(*new).map_or(&[][..], |a| &a.ring);
            let mut from: Vec<Vec2> = if corners.len() == 4 { &corners[..] } else { ring }.iter().filter_map(|p| place.get(p).map(|x| cut.surface.named(*x))).collect();
            if cut.surface.has_tip() {
                // At the tip any `u` is right: the one in the middle of the piece's others.
                let others: Vec<f64> = from.iter().filter(|x| x[1] < 1.0 - 1e-9).map(|x| x[0]).collect();
                let middle = others.iter().sum::<f64>() / others.len().max(1) as f64;
                from.iter_mut().filter(|x| x[1] >= 1.0 - 1e-9).for_each(|x| x[0] = middle);
            }
            draft.went.areas.entry(*area).or_default().push(Piece { new: *new, from });
            if corners.len() != 4 || cut.surface.flat || cut.straight {
                continue;
            }
            let first = halves.iter().position(|h| ids[&h.from] == corners[0]).unwrap_or(0);
            let mut on = first;
            let sides: Vec<(Vec<f64>, Vec<Path>)> = net.sides(*new).iter().map(|s| {
                let paths = (0..s.len()).map(|i| halves[(on + i) % halves.len()].path.clone()).collect();
                on += s.len();
                (net.shares(s), paths)
            }).collect();
            let surface = &cut.surface;
            want.areas.push((*new, Box::new(move |uv| surface.at(between(&sides, uv)))));
        }
        let to = held_with(self.net, draft.to, &[], want)?;
        Ok(Changed { to, went: draft.went, notes: vec![] })
    }
}

/// The straight line between the ends of a cubic.
fn straight(c: &Cubic) -> Cubic {
    [c[0], lerp(&c[0], &c[3], 1.0 / 3.0), lerp(&c[0], &c[3], 2.0 / 3.0), c[3]]
}

struct Built {
    draft: Draft,
    ids: BTreeMap<usize, u32>,
    /// The old area, the new one, and its sides.
    pieces: Vec<(u32, u32, Vec<Half>)>,
}

/// The place in the old area for one on a piece of it, from the ways of the piece's four sides: straight across between them (Coons), so that a piece between lines along
/// `u` and `v` is the very part of the patch.
fn between(sides: &[(Vec<f64>, Vec<Path>)], [u, v]: Vec2) -> Vec2 {
    let on = |k: usize, x: f64| {
        let (shares, paths) = &sides[k];
        let i = (1..paths.len()).rev().find(|i| x >= shares[*i]).unwrap_or(0);
        paths[i].at((x - shares[i]) / (shares[i + 1] - shares[i]))
    };
    let (a, b, c, d) = (on(0, u), on(1, v), on(2, 1.0 - u), on(3, 1.0 - v));
    let [p, q, r, s] = [on(0, 0.0), on(1, 0.0), on(2, 0.0), on(3, 0.0)];
    std::array::from_fn(|k| {
        let across = (1.0 - v) * a[k] + v * c[k] + (1.0 - u) * d[k] + u * b[k];
        across - ((1.0 - u) * (1.0 - v) * p[k] + u * (1.0 - v) * q[k] + u * v * r[k] + (1.0 - u) * v * s[k])
    })
}

impl Cut {
    fn of(net: &Net, area: u32) -> Result<Cut, SohError> {
        const STEPS: u32 = 8;
        let all = Surfaces::of(net);
        let surface = Surface::one(&all, area)?;
        let own = all.own(area);
        let mut rim = vec![];
        for (k, side) in own.sides.iter().enumerate() {
            for (i, (line, from)) in side.lines.iter().zip(&side.from).enumerate() {
                let path = if surface.is_plane() {
                    let c = all.curve(*line, *from);
                    let n = if apart(&c, &straight(&c)) <= STRAIGHT_FT { 1 } else { STEPS };
                    let shares = (0..=n).map(|i| f64::from(i) / f64::from(n));
                    Path { uv: shares.clone().map(|t| surface.nearest(&spot(&c, t), [0.0; 2])).collect(), s: shares.collect() }
                } else {
                    let at = |x: f64| surface.place(on_rim(k, x));
                    Path::straight(at(side.shares[i]), at(side.shares[i + 1]))
                };
                rim.push(RimLine { line: *line, forward: net.goes_along(area, *line), from: *from, path });
            }
        }
        let straight = net.body.plain_lines && net.area(area).is_some_and(|a| a.inner.is_none()) && own.sides.iter().flat_map(|s| &s.lines).all(|l| net.line_by(*l).is_some_and(|l| l.straight));
        Ok(Cut { surface, straight, rim, edges: vec![] })
    }

    fn uv(&self, net: &Net, on: &On) -> Vec2 {
        match on {
            On::Inside { uv, .. } => *uv,
            On::Point(p) => self.rim.iter().find(|l| l.from == *p).map_or_else(|| self.surface.found(&net.at(*p)), |l| l.path.uv[0]),
            On::Line(o) => self.rim.iter().find(|l| l.line == o.line).map_or([0.5; 2], |l| l.path.at(if l.forward { o.at } else { 1.0 - o.at })),
        }
    }

    /// The curve of a new line.
    fn cubic(&self, e: &Edge) -> Cubic {
        const N: u32 = 12;
        let at = |t: f64| self.surface.at(e.path.at(t));
        let (a, b) = (at(0.0), at(1.0));
        let places: Vec<(f64, Vec3)> = (1..N).map(|k| f64::from(k) / f64::from(N)).map(|t| (t, at(t))).collect();
        if self.surface.flat {
            let chord = sub(&b, &a);
            let off = |p: &Vec3| {
                let d = sub(p, &a);
                length(&sub(&d, &crate::vec3::scale(&chord, dot(&d, &chord) / dot(&chord, &chord))))
            };
            if places.iter().all(|p| off(&p.1) <= 1e-4) {
                return straight(&[a, a, b, b]);
            }
        }
        fitted(&a, &b, &places)
    }

    /// Whether a line's cubic stays on the skin and beside its way.
    fn follows(&self, e: &Edge) -> bool {
        let c = self.cubic(e);
        (1..8).map(|k| f64::from(k) / 8.0).all(|t| {
            let p = spot(&c, t);
            let near = e.path.at(t);
            let on = self.surface.at(self.surface.nearest(&p, near));
            // The way beside it: the cubic needn't be as far along it at the same share.
            let beside = (0..=16).map(|k| self.surface.at(e.path.at((t + (f64::from(k) - 8.0) / 64.0).clamp(0.0, 1.0)))).map(|q| distance(&q, &p)).fold(f64::INFINITY, f64::min);
            distance(&on, &p) <= OFF_SKIN_FT && beside <= BESIDE_FT + distance(&c[0], &c[3]) / 64.0
        })
    }

    /// The ways that lines leave a place by, in the ship.
    fn leaves(&self, n: usize) -> Vec<Vec3> {
        self.edges.iter().filter(|e| e.ends.contains(&n)).map(|e| {
            let c = self.cubic(e);
            unit(&if e.ends[0] == n { way(&c, 0.0) } else { crate::vec3::scale(&way(&c, 1.0), -1.0) })
        }).collect()
    }

    /// Whether two lines alone meet at a place, at more than 40 degrees.
    fn sharp(&self, n: usize) -> bool {
        matches!(&self.leaves(n)[..], [a, b] if -dot(a, b) < COS_CORNER)
    }

    /// How far a place is from the rim.
    fn from_rim(&self, p: &Vec2) -> f64 {
        self.rim.iter().flat_map(|l| l.path.uv.windows(2)).map(|w| from_segment(p, &w[0], &w[1])).fold(f64::INFINITY, f64::min)
    }

    /// Whether a straight way stays in the area and meets no other line, but at its own ends.
    fn sees(&self, path: &Path) -> bool {
        let line = [path.uv[0], path.uv[1]];
        let rim: Vec<Vec2> = self.rim.iter().flat_map(|l| l.path.uv[..l.path.uv.len() - 1].iter().copied()).collect();
        if !within(&mix(&line[0], &line[1], 0.5), &rim) || !stays(&line, &rim) {
            return false;
        }
        let same = |p: &Vec2, q: &Vec2| (q[0] - p[0]).abs() + (q[1] - p[1]).abs() < 1e-9;
        let touches = |p: &Vec2| !line.iter().any(|q| same(p, q)) && from_segment(p, &line[0], &line[1]) < 1e-9;
        self.edges.iter().flat_map(|e| e.path.uv.windows(2)).all(|w| meet([&line[0], &line[1]], [&w[0], &w[1]]).is_none() && !touches(&w[0]) && !touches(&w[1]))
    }

    /// The pieces that the lines part the area into, each by its sides, counterclockwise.
    fn pieces(&self, all: &Carve, used: &BTreeSet<usize>) -> Vec<Vec<Half>> {
        // The rim from point to point first, all the way it goes round; then the new lines.
        let there = &all.at_point;
        let mut sides: Vec<Half> = vec![];
        for (k, l) in self.rim.iter().enumerate() {
            let to = there[&self.rim[(k + 1) % self.rim.len()].from];
            let share = |t: f64| if l.forward { t } else { 1.0 - t };
            let mut on: Vec<(f64, usize)> = used.iter().filter_map(|n| if let On::Line(o) = all.nodes[*n].on { (o.line == l.line).then_some((share(o.at), *n)) } else { None }).collect();
            on.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut from = (0.0, there[&l.from]);
            for next in on.into_iter().chain([(1.0, to)]) {
                let rest = if from.0 > 0.0 { l.path.cut(from.0)[1].clone() } else { l.path.clone() };
                let path = if next.0 < 1.0 { rest.cut((next.0 - from.0) / (1.0 - from.0))[0].clone() } else { rest };
                sides.push(Half { from: from.1, to: next.1, path, rim: Some((l.line, share(from.0), share(next.0))) });
                from = next;
            }
        }
        let rim = sides.len();
        sides.extend(self.edges.iter().map(|e| Half { from: e.ends[0], to: e.ends[1], path: e.path.clone(), rim: None }));
        // Every side both ways: 2k as it is, 2k + 1 back.
        let half = |h: usize| {
            let s = &sides[h / 2];
            if h % 2 == 0 { s.clone() } else { Half { from: s.to, to: s.from, path: s.path.turned(), rim: s.rim.map(|(l, a, b)| (l, b, a)) } }
        };
        let halves: Vec<Half> = (0..2 * sides.len()).map(half).collect();
        let mut round: BTreeMap<usize, Vec<(f64, usize)>> = BTreeMap::new();
        for (h, x) in halves.iter().enumerate() {
            let d = x.path.sets_out();
            round.entry(x.from).or_default().push((atan2(d[1], d[0]), h));
        }
        round.values_mut().for_each(|l| l.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1))));
        // At the end of a side, on along the first one clockwise from the way back.
        let next = |h: usize| {
            let l = &round[&halves[h].to];
            let k = l.iter().position(|x| x.1 == h ^ 1).unwrap_or(0);
            l[(k + l.len() - 1) % l.len()].1
        };
        let mut seen = vec![false; halves.len()];
        let mut out = vec![];
        for first in 0..halves.len() {
            // What lies left of the rim the other way round is outside.
            if seen[first] || (first % 2 == 1 && first / 2 < rim) {
                continue;
            }
            let (mut piece, mut h, mut outside) = (vec![], first, false);
            while !std::mem::replace(&mut seen[h], true) {
                outside |= h % 2 == 1 && h / 2 < rim;
                piece.push(halves[h].clone());
                h = next(h);
            }
            if !outside && piece.len() > 2 {
                out.push(piece);
            }
        }
        out
    }
}

// ------------------------------------------------------------------ in the plane of u and v

/// Where two segments cross inside both, as shares of them.
fn meet([a, b]: [&Vec2; 2], [c, d]: [&Vec2; 2]) -> Option<(f64, f64)> {
    let (e, f, g) = ([b[0] - a[0], b[1] - a[1]], [d[0] - c[0], d[1] - c[1]], [c[0] - a[0], c[1] - a[1]]);
    let by = cross2(&e, &f);
    let (s, t) = (cross2(&g, &f) / by, cross2(&g, &e) / by);
    let inside = |x: f64| x > 1e-9 && x < 1.0 - 1e-9;
    (inside(s) && inside(t)).then_some((s, t))
}

fn from_segment(p: &Vec2, a: &Vec2, b: &Vec2) -> f64 {
    let (e, d) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
    let by = e[0] * e[0] + e[1] * e[1];
    let t = if by > 0.0 { ((d[0] * e[0] + d[1] * e[1]) / by).clamp(0.0, 1.0) } else { 0.0 };
    let q = [d[0] - e[0] * t, d[1] - e[1] * t];
    (q[0] * q[0] + q[1] * q[1]).sqrt()
}

/// Whether a place lies in an outline.
fn within(p: &Vec2, outline: &[Vec2]) -> bool {
    let n = outline.len();
    let crosses = |k: usize| {
        let (a, b) = (outline[k], outline[(k + 1) % n]);
        (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
    };
    (0..n).filter(|k| crosses(*k)).count() % 2 == 1
}

/// Whether a segment crosses no side of an outline.
fn stays(line: &[Vec2; 2], outline: &[Vec2]) -> bool {
    let n = outline.len();
    (0..n).all(|k| meet([&line[0], &line[1]], [&outline[k], &outline[(k + 1) % n]]).is_none())
}

fn centroid(outline: &[Vec2]) -> Vec2 {
    let (mut all, mut at) = (0.0, [0.0; 2]);
    for k in 0..outline.len() {
        let (a, b) = (outline[k], outline[(k + 1) % outline.len()]);
        let c = cross2(&a, &b);
        all += c;
        at = [at[0] + c * (a[0] + b[0]), at[1] + c * (a[1] + b[1])];
    }
    at.map(|x| x / (3.0 * all))
}

/// Pairs joined to groups: the things of each group, ascending.
fn in_one(pairs: &[[usize; 2]]) -> Vec<Vec<usize>> {
    let mut groups: Vec<BTreeSet<usize>> = vec![];
    for p in pairs {
        let (mut with, rest): (Vec<_>, Vec<_>) = groups.into_iter().partition(|g| p.iter().any(|n| g.contains(n)));
        let mut one = with.pop().unwrap_or_default();
        with.into_iter().for_each(|g| one.extend(g));
        one.extend(p);
        groups = rest;
        groups.push(one);
    }
    groups.into_iter().map(|g| g.into_iter().collect()).collect()
}

/// The line of an area nearest to a place, with the share of the way along it.
pub fn line_near(net: &Net, among: &[u32], p: &Vec3) -> Option<OnLine> {
    let on = |line: u32| {
        let c = curve(net, line, net.line_by(line)?.ends[0]);
        let at = nearest(&c, p);
        Some((distance(&spot(&c, at), p), OnLine { line, at }))
    };
    among.iter().filter_map(|l| on(*l)).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1)
}
