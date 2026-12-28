// SPDX-License-Identifier: MIT
//! A triangulation of points in a plane that has given segments as edges (build/cdt.ts): Bowyer and Watson's Delaunay
//! triangulation by flips, each segment then forced in by flipping what it crosses, and what is left flipped back to
//! Delaunay. `refine` adds points inside where it would leave thin triangles. The tests are plain doubles, on points
//! scaled to 0 to 1.

// The comparisons are the original's, NaN and all.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::format::errors::SohError;
use crate::js::jsmath::hypot2;
use crate::js::jsnum::{js_max, js_min};
use crate::model::index::QuickMap;
use crate::planned::Makers;
use crate::vec3::Vec2;
use std::cell::Cell;
use std::cmp::Ordering;
use std::collections::{HashSet, VecDeque};
use std::rc::Rc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Work left, in points cut, shared by the calls that are given it: each cut takes the points it cuts from it, and no
/// point is tried once none is left.
pub type Work = Rc<Cell<f64>>;

/// What refine needs to know of the area it cuts.
pub struct Fatten<'a> {
    /// Whether a triangle is too thin to keep.
    pub thin: Box<dyn Fn(&Vec2, &Vec2, &Vec2) -> bool + 'a>,
    /// Whether a point is in the area kept: a triangle whose middle isn't is left as it is.
    pub keeps: Box<dyn Fn(&Vec2) -> bool + 'a>,
    /// Whether a point may be added there, given those added already: in the area, and clear of its segments and points.
    pub free: Box<dyn Fn(&Vec2, &[Vec2]) -> bool + 'a>,
    /// The most points it may add.
    pub most: f64,
    pub work: Option<Work>,
}

/// A triangulation: its triangles by point, and the edges it had to keep, the lower point first.
#[derive(Clone)]
pub struct Triangulated {
    pub tris: Vec<[u32; 3]>,
    pub fixed: HashSet<(u32, u32)>,
}

/// The same with the points it added.
pub struct Refined {
    pub tris: Vec<[u32; 3]>,
    pub fixed: HashSet<(u32, u32)>,
    pub points: Vec<Vec2>,
}

/// A point within this of an edge (as a share of the points' extent) is on it.
const ON_EDGE: f64 = 1e-10;
/// The most points one triangulation takes: its walks and its forcing go through all of them.
pub const MAX_CDT_POINTS: usize = 6000;

/// Twice the area of a, b, c: above 0 when they run counterclockwise.
#[inline(always)]
pub fn orient(a: &Vec2, b: &Vec2, c: &Vec2) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// Above 0 when `d` is inside the circle through a, b, c (counterclockwise).
fn in_circle(a: &Vec2, b: &Vec2, c: &Vec2, d: &Vec2) -> f64 {
    let (ax, ay, bx, by, cx, cy) = (a[0] - d[0], a[1] - d[1], b[0] - d[0], b[1] - d[1], c[0] - d[0], c[1] - d[1]);
    let (a2, b2, c2) = (ax * ax + ay * ay, bx * bx + by * by, cx * cx + cy * cy);
    ax * (by * c2 - b2 * cy) - ay * (bx * c2 - b2 * cx) + a2 * (bx * cy - by * cx)
}

type Edge = [u32; 2];

#[derive(Clone)]
struct Net {
    /// The points, room for those still to come, and last the corners of the triangle round everything: their numbers are above every point's.
    pts: Vec<Vec2>,
    /// How many points are in.
    count: usize,
    /// The points from left to right.
    across: Vec<(f64, u32)>,
    tris: Vec<[u32; 3]>,
    /// The triangle that has each directed edge.
    edge: QuickMap<u64, u32>,
    fixed: HashSet<(u32, u32)>,
}

impl Net {
    fn key(a: u32, b: u32) -> u64 {
        u64::from(a) << 32 | u64::from(b)
    }

    fn at(&self, a: u32, b: u32) -> Option<u32> {
        self.edge.get(&Self::key(a, b)).copied()
    }

    fn p(&self, i: u32) -> &Vec2 {
        &self.pts[i as usize]
    }

    fn put(&mut self, t: [u32; 3], at: Option<u32>) {
        let at = at.unwrap_or(self.tris.len() as u32);
        if at as usize == self.tris.len() {
            self.tris.push(t);
        } else {
            self.tris[at as usize] = t;
        }
        for i in 0..3 {
            self.edge.insert(Self::key(t[i], t[(i + 1) % 3]), at);
        }
    }

    fn drop(&mut self, t: u32) {
        let x = self.tris[t as usize];
        for i in 0..3 {
            let k = Self::key(x[i], x[(i + 1) % 3]);
            if self.edge.get(&k) == Some(&t) {
                self.edge.remove(&k);
            }
        }
    }

    /// The triangle's corner off the edge a-b.
    fn apex(&self, t: u32, a: u32, b: u32) -> u32 {
        let x = self.tris[t as usize];
        x.into_iter().find(|v| *v != a && *v != b).unwrap_or(x[0])
    }

    /// Turns the edge a-b into the other diagonal of its two triangles, when they make a convex quad.
    fn flip(&mut self, a: u32, b: u32) -> Option<Edge> {
        let (t, s) = (self.at(a, b)?, self.at(b, a)?);
        let (c, d) = (self.apex(t, a, b), self.apex(s, a, b));
        if !(orient(self.p(c), self.p(d), self.p(b)) > 1e-18 && orient(self.p(d), self.p(c), self.p(a)) > 1e-18) {
            return None;
        }
        self.drop(t);
        self.drop(s);
        self.put([c, a, d], Some(t));
        self.put([d, b, c], Some(s));
        Some([c, d])
    }

    fn legalize(&mut self, mut stack: Vec<Edge>) {
        let mut guard = 200 * self.pts.len() + 1000;
        while guard > 0 {
            let Some([a, b]) = stack.pop() else { return };
            guard -= 1;
            if self.fixed.contains(&(a.min(b), a.max(b))) {
                continue;
            }
            let (Some(t), Some(s)) = (self.at(a, b), self.at(b, a)) else { continue };
            let (c, d) = (self.apex(t, a, b), self.apex(s, a, b));
            if in_circle(self.p(a), self.p(b), self.p(c), self.p(d)) > 1e-13 && self.flip(a, b).is_some() {
                stack.extend([[a, d], [d, b], [b, c], [c, a]]);
            }
        }
    }

    /// Puts point `i` in the triangle it is found in, walking from `last`; gives that triangle's number.
    fn insert(&mut self, i: u32, last: u32) -> u32 {
        let p = *self.p(i);
        let mut t = last;
        for _ in 0..4 * self.tris.len() {
            let x = self.tris[t as usize];
            let mut worst = 0.0;
            let mut to = None;
            for j in 0..3 {
                let (a, b) = (x[j], x[(j + 1) % 3]);
                let o = orient(self.p(a), self.p(b), &p);
                if o < worst {
                    if let Some(over) = self.at(b, a) {
                        worst = o;
                        to = Some(over);
                    }
                }
            }
            let Some(next) = to else { break };
            t = next;
        }
        let x = self.tris[t as usize];
        let on = (0..3).rfind(|j| {
            let (a, b) = (self.p(x[*j]), self.p(x[(j + 1) % 3]));
            orient(a, b, &p).abs() <= ON_EDGE * hypot2(b[0] - a[0], b[1] - a[1])
        });
        let k = on.unwrap_or(2);
        let (a, b, c) = (x[k], x[(k + 1) % 3], x[(k + 2) % 3]);
        let stack = match on.and_then(|_| self.at(b, a)) {
            Some(s) => {
                let d = self.apex(s, a, b);
                self.drop(t);
                self.drop(s);
                self.put([c, a, i], Some(t));
                self.put([b, c, i], Some(s));
                self.put([a, d, i], None);
                self.put([d, b, i], None);
                vec![[c, a], [b, c], [a, d], [d, b]]
            }
            None => {
                self.drop(t);
                self.put([a, b, i], Some(t));
                self.put([b, c, i], None);
                self.put([c, a, i], None);
                vec![[a, b], [b, c], [c, a]]
            }
        };
        self.legalize(stack);
        t
    }

    /// The points on the segment a-b, in its order.
    fn between(&self, a: u32, b: u32) -> Vec<u32> {
        /// Farther to the side than this no point is on a segment.
        const ASIDE: f64 = 1e-6;
        let (pa, pb) = (self.p(a), self.p(b));
        let l = hypot2(pb[0] - pa[0], pb[1] - pa[1]);
        let mut out: Vec<(f64, u32)> = vec![];
        let from = self.across.partition_point(|p| p.0 < pa[0].min(pb[0]) - ASIDE);
        let near = self.across[from..].iter().take_while(|p| p.0 <= pa[0].max(pb[0]) + ASIDE).map(|p| p.1);
        for i in near.filter(|i| *i != a && *i != b) {
            let q = self.p(i);
            if orient(pa, pb, q).abs() > ON_EDGE * 10.0 * l {
                continue;
            }
            let t = ((q[0] - pa[0]) * (pb[0] - pa[0]) + (q[1] - pa[1]) * (pb[1] - pa[1])) / (l * l);
            if t > 0.0 && t < 1.0 {
                out.push((t, i));
            }
        }
        out.sort_by(|p, q| p.0.partial_cmp(&q.0).unwrap_or(Ordering::Equal).then(p.1.cmp(&q.1)));
        out.into_iter().map(|e| e.1).collect()
    }

    /// Whether the edge c-d crosses the segment a-b inside both.
    fn crosses(&self, a: u32, b: u32, c: u32, d: u32) -> bool {
        if c == a || c == b || d == a || d == b {
            return false;
        }
        let (a, b, c, d) = (self.p(a), self.p(b), self.p(c), self.p(d));
        orient(a, b, c) * orient(a, b, d) < 0.0 && orient(c, d, a) * orient(c, d, b) < 0.0
    }

    /// Makes a-b an edge by flipping those it crosses.
    fn force(&mut self, a: u32, b: u32, what: &str) -> Result<(), SohError> {
        if self.at(a, b).is_none() && self.at(b, a).is_none() {
            let edges = self.tris.iter().flat_map(|t| [[t[0], t[1]], [t[1], t[2]], [t[2], t[0]]]);
            let mut queue: VecDeque<Edge> = edges.filter(|[c, d]| c < d && self.crosses(a, b, *c, *d)).collect();
            let mut guard = 50 * queue.len() + 200;
            while let Some([c, d]) = queue.pop_front() {
                if guard == 0 {
                    return Err(SohError::new(format!("{what}: the opening's outline can't be fitted into a face it crosses")));
                }
                guard -= 1;
                match self.flip(c, d) {
                    None => queue.push_back([c, d]),
                    Some(e) if self.crosses(a, b, e[0], e[1]) => queue.push_back(e),
                    Some(_) => {}
                }
            }
        }
        self.fixed.insert((a.min(b), a.max(b)));
        Ok(())
    }
}

/// Points in a triangulation without segments yet, one more at a time: `cut` gives what `triangulate` gives for the same points in the same
/// order, without putting all of them in again.
#[derive(Clone)]
pub struct Growing {
    net: Net,
    lo: Vec2,
    hi: Vec2,
    scale: f64,
    /// The triangle the last point was put in.
    last: u32,
}

impl Growing {
    /// `most`: how many points there may be in the end.
    pub fn new(points: &[Vec2], most: usize, what: &str) -> Result<Growing, SohError> {
        let n = points.len();
        if n > MAX_CDT_POINTS {
            return Err(SohError::new(format!("{what}: one face would be cut into pieces with {n} corners (more than {MAX_CDT_POINTS})")));
        }
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for p in points {
            for k in 0..2 {
                lo[k] = js_min(lo[k], p[k]);
                hi[k] = js_max(hi[k], p[k]);
            }
        }
        let scale = 1.0 / js_max(js_max(hi[0] - lo[0], hi[1] - lo[1]), 1e-9);
        let most = most.max(n);
        let mut pts: Vec<Vec2> = vec![[0.0; 2]; most];
        // A triangle round everything, whose own corners are left out at the end.
        pts.extend([[-30.0, -20.0], [40.0, -20.0], [0.5, 60.0]]);
        let mut g = Growing { net: Net { pts, count: 0, across: vec![], tris: vec![], edge: QuickMap::default(), fixed: HashSet::new() }, lo, hi, scale, last: 0 };
        let m = most as u32;
        g.net.put([m, m + 1, m + 2], None);
        for p in points {
            g.put(p);
        }
        g.net.across = (0..n as u32).map(|i| (g.net.p(i)[0], i)).collect();
        g.net.across.sort_by(|p, q| p.0.total_cmp(&q.0));
        Ok(g)
    }

    fn put(&mut self, p: &Vec2) {
        let i = self.net.count;
        self.net.pts[i] = [(p[0] - self.lo[0]) * self.scale, (p[1] - self.lo[1]) * self.scale];
        self.net.count += 1;
        self.last = self.net.insert(i as u32, self.last);
    }

    /// Puts one more point in. False, and nothing done, where it would change the scale of the others or there is no room for it.
    pub fn push(&mut self, p: &Vec2) -> bool {
        if self.net.count + 3 >= self.net.pts.len() || !(0..2).all(|k| p[k] >= self.lo[k] && p[k] <= self.hi[k]) {
            return false;
        }
        let i = self.net.count as u32;
        self.put(p);
        let x = self.net.p(i)[0];
        let at = self.net.across.partition_point(|q| q.0 <= x);
        self.net.across.insert(at, (x, i));
        true
    }

    /// How many points are in.
    pub fn count(&self) -> usize {
        self.net.count
    }

    /// The triangulation of the points there are that has every segment as an edge.
    pub fn cut(&self, segments: &[[u32; 2]], what: &str) -> Result<Triangulated, SohError> {
        self.clone().finish(segments, what)
    }

    fn finish(self, segments: &[[u32; 2]], what: &str) -> Result<Triangulated, SohError> {
        let mut net = self.net;
        let n = net.count as u32;
        for &[a, b] in segments.iter().filter(|s| s[0] != s[1]) {
            let mut from = a;
            for to in net.between(a, b).into_iter().chain([b]) {
                net.force(from, to, what)?;
                from = to;
            }
        }
        let all = net.tris.iter().flat_map(|t| [[t[0], t[1]], [t[1], t[2]], [t[2], t[0]]]).collect();
        net.legalize(all);
        net.tris.retain(|t| t.iter().all(|v| *v < n));
        Ok(Triangulated { tris: net.tris, fixed: net.fixed })
    }
}

/// The triangles (counter-clockwise, as indices into `points`) of the points' triangulation that has every segment as an edge, or as several where it passes through points; it covers at least the area any closed chain of segments
/// encloses.
pub fn triangulate(points: &[Vec2], segments: &[[u32; 2]], what: &str) -> Result<Triangulated, SohError> {
    Growing::new(points, points.len(), what)?.finish(segments, what)
}

const FATTEN_CUTS: usize = 400;
const FATTEN_STEPS: usize = 12;

/// Whether the way from p to q crosses a segment.
pub(crate) fn blocked(points: &[Vec2], segments: &[[u32; 2]], p: &Vec2, q: &Vec2) -> bool {
    segments.iter().any(|[i, j]| {
        let (a, b) = (&points[*i as usize], &points[*j as usize]);
        orient(p, q, a) * orient(p, q, b) < 0.0 && orient(a, b, p) * orient(a, b, q) < 0.0
    })
}

pub(crate) fn sorted3(t: &[u32; 3]) -> [u32; 3] {
    let mut s = *t;
    s.sort_unstable();
    s
}

pub(crate) fn middle(t: &[u32; 3], at: &[Vec2]) -> Vec2 {
    let [a, b, c] = t.map(|i| at[i as usize]);
    [(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0]
}

/// triangulate, with points added inside where it would leave thin triangles: one at a time, each only when it leaves
/// fewer of them and no new one.
pub fn refine(points: &[Vec2], segments: &[[u32; 2]], what: &str, o: &mut Fatten<'_>) -> Result<Refined, SohError> {
    let mut pts = points.to_vec();
    let thin_of = |tris: &[[u32; 3]], at: &[Vec2]| -> Vec<[u32; 3]> {
        tris.iter().filter(|t| (o.thin)(&at[t[0] as usize], &at[t[1] as usize], &at[t[2] as usize]) && (o.keeps)(&middle(t, at))).copied().collect()
    };
    let spare = || o.work.as_ref().is_none_or(|w| w.get() > 0.0);
    let charge = |n: usize| {
        if let Some(w) = &o.work {
            w.set(w.get() - n as f64);
        }
    };
    let mut r = triangulate(&pts, segments, what)?;
    charge(pts.len());
    let mut bad = thin_of(&r.tris, &pts);
    let mut cuts = 0;
    let mut stuck: HashSet<[u32; 3]> = HashSet::new();
    while !bad.is_empty() && ((pts.len() - points.len()) as f64) < o.most && cuts < FATTEN_CUTS && spare() {
        let was: HashSet<[u32; 3]> = bad.iter().map(sorted3).collect();
        let mut better = None;
        for t in &bad {
            if stuck.contains(&sorted3(t)) {
                continue;
            }
            for (from, q) in spots(&t.map(|i| pts[i as usize])) {
                if cuts >= FATTEN_CUTS || !spare() {
                    break;
                }
                if blocked(points, segments, &from, &q) || !(o.free)(&q, &pts[points.len()..]) {
                    continue;
                }
                pts.push(q);
                let s = triangulate(&pts, segments, what)?;
                cuts += 1;
                charge(pts.len());
                let left = thin_of(&s.tris, &pts);
                pts.pop();
                if left.len() < bad.len() && left.iter().all(|x| was.contains(&sorted3(x))) {
                    better = Some((s, left, q));
                    break;
                }
            }
            if better.is_some() || !spare() {
                break;
            }
            stuck.insert(sorted3(t));
        }
        let Some((s, left, q)) = better else { break };
        pts.push(q);
        (r, bad) = (s, left);
    }
    Ok(Refined { tris: r.tris, fixed: r.fixed, points: pts })
}

/// Where a point may help a thin triangle, best first, each with the point it is seen from: out from the middle of its
/// shortest side, then toward the middle of its circle.
fn spots(ring: &[Vec2; 3]) -> Vec<(Vec2, Vec2)> {
    let len = |i: usize| hypot2(ring[(i + 1) % 3][0] - ring[i][0], ring[(i + 1) % 3][1] - ring[i][1]);
    let k = (1..3).fold(0, |x, i| if len(i) < len(x) { i } else { x });
    let (p, q, r) = (ring[k], ring[(k + 1) % 3], ring[(k + 2) % 3]);
    let s = len(k);
    let mid = [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0];
    let mut n = [-(q[1] - p[1]) / s, (q[0] - p[0]) / s];
    if n[0] * (r[0] - mid[0]) + n[1] * (r[1] - mid[1]) < 0.0 {
        n = [-n[0], -n[1]];
    }
    let mut out: Vec<(Vec2, Vec2)> = [4.0, 2.0, 1.0, 0.5].map(|f| (mid, [mid[0] + f * s * n[0], mid[1] + f * s * n[1]])).into();
    if let Some(m) = circle_middle(&ring[0], &ring[1], &ring[2]) {
        let g = middle(&[0, 1, 2], ring);
        let mut f = 1.0;
        for _ in 0..FATTEN_STEPS {
            out.push((g, [g[0] + f * (m[0] - g[0]), g[1] + f * (m[1] - g[1])]));
            f /= 2.0;
        }
    }
    out.retain(|(_, x)| x.iter().all(|v| v.is_finite()));
    out
}

/// The middle of the circle through three points.
pub(crate) fn circle_middle(a: &Vec2, b: &Vec2, c: &Vec2) -> Option<Vec2> {
    let (bx, by, cx, cy) = (b[0] - a[0], b[1] - a[1], c[0] - a[0], c[1] - a[1]);
    let d = 2.0 * (bx * cy - by * cx);
    if d == 0.0 {
        return None;
    }
    let (b2, c2) = (bx * bx + by * by, cx * cx + cy * cy);
    let m = [a[0] + (cy * b2 - by * c2) / d, a[1] + (bx * c2 - cx * b2) / d];
    m.iter().all(|v| v.is_finite()).then_some(m)
}

/// Points put in one at a time, with room for more, are cut as they are all at once: the same triangles in the same order, turned the same way.
#[test]
fn growing_cuts_as_all_at_once_does() {
    let mut seed = 11_u64;
    let mut next = || {
        seed = seed * 48271 % 2147483647;
        seed as f64 / 2147483647.0
    };
    // A star of 60 corners, and points in it, some of them on a grid so that four lie on one circle.
    let rim: Vec<Vec2> = (0..60).map(|i| (f64::from(i) / 60.0 * std::f64::consts::TAU, if i % 2 == 0 { 100.0 } else { 62.0 })).map(|(a, r)| [r * crate::js::jsmath::cos(a), r * crate::js::jsmath::sin(a)]).collect();
    let segments: Vec<[u32; 2]> = (0..60).map(|i| [i, (i + 1) % 60]).collect();
    let mut points = rim.clone();
    let mut g = Growing::new(&points, 160, "a test").unwrap();
    for i in 0..100 {
        let p = [next() * 80.0 - 40.0, next() * 80.0 - 40.0];
        let p = if i % 3 == 0 { p.map(|x| (x / 10.0).round() * 10.0 + 0.25 * f64::from(i / 30)) } else { p };
        if points.contains(&p) {
            continue;
        }
        points.push(p);
        assert!(g.push(&p));
        let (a, b) = (g.cut(&segments, "a test").unwrap(), triangulate(&points, &segments, "a test").unwrap());
        assert_eq!((a.tris, a.fixed), (b.tris, b.fixed), "{} points", points.len());
    }
    assert!(!g.push(&[101.0, 0.0]), "a point outside changes the scale of all others");
}
