// SPDX-License-Identifier: MIT
//! Whether a bevel (one.rs) is sound. Strips or patches that run back over each other leave every edge with two faces and the skin
//! folded: an edge that both of its faces run the same way, a face turned over onto the one beside it, or triangles that go through each
//! other. The next cut on such a part is refused. Only what the bevel made is looked at, against what lies near it, and a fault that was
//! there before is none of the bevel's. The older ways have a look of their own (bevel/sound.rs), which goes when they go: it tells one
//! fault at a time, and knows nothing of the solids that a part is made of.
//! Nothing here is ported from the game. Units are feet.

use crate::build::hull::bevel::common::DEG;
use crate::build::hull::bevel::one::solids::bodies_of;
use crate::build::hull::kernel::{HullMesh, SNAP_FT, Tri, TriGrid, center, closest_on_tri};
use crate::geometry::normals::Welder;
use crate::js::jsmath::cos;
use crate::js::jsnum::{js_max, js_min};
use crate::model::index::QuickMap;
use crate::vec3::{Vec3, cross, distance, distance2_to_segment, dot, length as len, lerp, mid, sub};
use std::cell::{OnceCell, RefCell};

/// Triangles go through each other where an edge of one passes the other by more than this, on both sides and inside its outline.
const THROUGH_FT: f64 = 5e-4;
/// Two faces lie on each other where they turn this near to 180 degrees over their edge. Of thinner ones than FOLD_FT the way they
/// face says nothing. Beside an edge that was a blade before, of less than BLADE_DEG, they may.
pub(super) const SHUT_DEG: f64 = 1.0;
const BLADE_DEG: f64 = 30.0;
const FOLD_FT: f64 = 2e-3;
/// A triangle lies on the surface as it was where its corners and its middle are this near it, and it faces within so much of the way that
/// does there: not on the other side of a thin plate.
const SAME_FT: f64 = SNAP_FT;
const SAME_DEG: f64 = 30.0;
/// Bodies that went through each other no deeper than this only touched, as a box does that stands on a deck a hair too low. That excuses
/// their touching still, and nothing that goes deeper now.
const GRAZE_FT: f64 = 2.0 * THROUGH_FT;
/// A triangle is of an old one's face where it lies in its plane, by so much and so many degrees.
const PLANE_FT: f64 = 5e-3;
const PLANE_DEG: f64 = 1.0;
/// More places than this aren't told at once.
const MOST_FOLDS: usize = 256;

/// Each way an edge is run by triangles, by its two points: how many do, and the first that does.
type Runs = QuickMap<u64, (u32, u32)>;

/// The runs of a mesh, with all triangles of those that more than one triangle has, as where two solids of a part touch: the first of
/// them says nothing about the others.
struct Edges {
    runs: Runs,
    shared: QuickMap<u64, Vec<u32>>,
}

impl Edges {
    fn of(tris: &[[u32; 3]]) -> Edges {
        let runs = runs_of(tris);
        let mut shared: QuickMap<u64, Vec<u32>> = QuickMap::default();
        if runs.values().any(|x| x.0 > 1) {
            for (i, t) in tris.iter().enumerate().filter(|(_, t)| whole(t)) {
                for w in (0..3).map(|k| way(t[k], t[(k + 1) % 3])).filter(|w| runs[w].0 > 1) {
                    shared.entry(w).or_default().push(i as u32);
                }
            }
        }
        Edges { runs, shared }
    }

    /// How many triangles run an edge this way.
    fn count(&self, way: u64) -> u32 {
        self.runs.get(&way).map_or(0, |x| x.0)
    }

    /// The triangles that do.
    fn on(&self, way: u64) -> &[u32] {
        match self.runs.get(&way) {
            Some((1, i)) => std::slice::from_ref(i),
            _ => self.shared.get(&way).map_or(&[], |l| l),
        }
    }
}

pub(super) fn way(a: u32, b: u32) -> u64 {
    u64::from(a) << 32 | u64::from(b)
}

pub(super) fn whole(t: &[u32; 3]) -> bool {
    t[0] != t[1] && t[1] != t[2] && t[2] != t[0]
}

fn runs_of(tris: &[[u32; 3]]) -> Runs {
    let mut out = Runs::default();
    for (i, t) in tris.iter().enumerate().filter(|(_, t)| whole(t)) {
        for k in 0..3 {
            out.entry(way(t[k], t[(k + 1) % 3])).or_insert((0, i as u32)).0 += 1;
        }
    }
    out
}

/// The surface as it was before the bevel.
pub(crate) struct Skin {
    places: Welder,
    tris: Vec<[u32; 3]>,
    shapes: Vec<Tri>,
    edges: Edges,
    /// Every edge has a triangle on both sides.
    closed: bool,
    /// Where its triangles go through each other, the body each is of (`bodies_of`), and its blades, as a cut leaves them that goes by
    /// just under a face; each found when it is first asked for.
    crossed: OnceCell<Vec<Crossing>>,
    bodies: OnceCell<Vec<u32>>,
    blades: OnceCell<Vec<[Vec3; 2]>>,
    /// Its triangles by where they are.
    grid: OnceCell<TriGrid>,
}

/// A line along which two triangles of the surface go through each other: the two, and how deep what hangs on them goes (`depth`).
struct Crossing {
    line: [Vec3; 2],
    of: [u32; 2],
    deep: f64,
}

/// Whether a line, or a place, is near enough to what was made to have to do with it.
pub(crate) type Near<'a> = &'a dyn Fn(&[Vec3; 2]) -> bool;

impl Skin {
    pub(crate) fn of(m: &HullMesh) -> Skin {
        let mut places = Welder::new();
        let ids: Vec<u32> = m.pos.iter().map(|p| places.id(p)).collect();
        let tris: Vec<[u32; 3]> = m.tris.iter().map(|t| t.v.map(|v| ids[v as usize])).collect();
        let edges = Edges::of(&tris);
        let closed = open_edge(&tris, &edges.runs).is_none();
        Skin { places, tris, shapes: shapes_of(m), edges, closed, crossed: OnceCell::new(), bodies: OnceCell::new(), blades: OnceCell::new(), grid: OnceCell::new() }
    }

    /// Whether a corner of the surface lies there.
    pub(crate) fn has(&self, p: &Vec3) -> bool {
        self.places.find(p).is_some()
    }

    /// Where `m`, made of this surface, is folded; None where it is sound. Two bodies of it that went through each other before within
    /// `near` of a place may do so still (`Skin::excused`), and triangles beside a blade there may lie on each other.
    pub(crate) fn fold(&self, m: &HullMesh, near: f64) -> Option<Vec3> {
        self.found(m, near, 1, &|_| true).first().map(|l| l[0])
    }

    /// All that `fold` finds, up to MOST_FOLDS: each a line along which triangles go through each other, or a place, twice the same. Where a
    /// large face is cut again, its triangles lie another way than before, and with a second face on it they may share an edge now or lie
    /// a hair through each other, though nothing has moved. So of what isn't `at_work` only that counts which isn't the surface as it was.
    pub(crate) fn folds(&self, m: &HullMesh, near: f64, at_work: Near) -> Vec<[Vec3; 2]> {
        self.found(m, near, MOST_FOLDS, at_work)
    }

    /// The triangle of the surface as it was that a place lies on, of those that face as `way` does.
    fn on(&self, p: &Vec3, way: &Option<Vec3>) -> Option<u32> {
        let there = self.grid.get_or_init(|| TriGrid::new(&self.shapes)).near(&p.map(|x| x - SAME_FT), &p.map(|x| x + SAME_FT));
        there.into_iter().find(|i| {
            let o = &self.shapes[*i as usize];
            let alike = way.is_none_or(|n| facing(o).is_some_and(|w| dot(&n, &w) > cos(SAME_DEG * DEG)));
            alike && distance(p, &closest_on_tri(p, o)) <= SAME_FT
        })
    }

    /// Whether a triangle lies on the surface as it was.
    fn had(&self, t: &Tri) -> bool {
        let way = facing(t);
        t.iter().chain([&center(t)]).all(|p| self.on(p, &way).is_some())
    }

    /// The old triangle that a new one lies on, if it does all over.
    fn under(&self, t: &Tri) -> Option<u32> {
        let way = facing(t);
        way?;
        t.iter().all(|p| self.on(p, &way).is_some()).then(|| self.on(&center(t), &way)).flatten()
    }

    /// The first folds of `m`, no more than so many.
    fn found(&self, m: &HullMesh, near: f64, most: usize, at_work: Near) -> Vec<[Vec3; 2]> {
        let (mut new, had) = (Welder::new(), self.places.count() as u32);
        let ids: Vec<u32> = m.pos.iter().map(|p| self.places.find(p).unwrap_or_else(|| had + new.id(p))).collect();
        let tris: Vec<[u32; 3]> = m.tris.iter().map(|t| t.v.map(|v| ids[v as usize])).collect();
        let (edges, shapes) = (Edges::of(&tris), shapes_of(m));
        let middle = |i: usize, k: usize| mid(&shapes[i][k], &shapes[i][(k + 1) % 3]);
        let counts = |line: &[Vec3; 2], of: &[usize]| at_work(line) || !of.iter().all(|i| self.had(&shapes[*i]));
        if self.closed {
            let open: Vec<[Vec3; 2]> = open_edges(&tris, &edges.runs).filter(|(i, k)| counts(&[middle(*i, *k); 2], &[*i])).take(most).map(|(i, k)| [middle(i, k); 2]).collect();
            if !open.is_empty() {
                return open;
            }
        }
        // The same triangle was there, whatever else runs its edges.
        let fresh: Vec<u32> = (0..tris.len() as u32).filter(|i| whole(&tris[*i as usize]) && self.same(&tris[*i as usize]).is_none()).collect();
        let new = New { shapes: &shapes, tris: &tris, bodies: OnceCell::new(), was: RefCell::default(), round: OnceCell::new() };
        let mut out = vec![];
        for i in fresh.iter().map(|i| *i as usize) {
            for k in 0..3 {
                if out.len() == most {
                    return out;
                }
                let (there, back) = (way(tris[i][k], tris[i][(k + 1) % 3]), way(tris[i][(k + 1) % 3], tris[i][k]));
                let again = edges.count(there);
                if again > 1 && again > self.edges.count(there) {
                    let all: Vec<usize> = edges.on(there).iter().map(|j| *j as usize).collect();
                    // Where two solids touch, the bevels of both may end in one line: that is an edge of each, and no fold.
                    let own = edges.count(back) == again && {
                        let mut of: Vec<Option<u32>> = all.iter().map(|j| self.body(&new, *j as u32)).collect();
                        of.sort_unstable();
                        of[0].is_some() && of.windows(2).all(|w| w[0] != w[1])
                    };
                    if !own && counts(&[middle(i, k); 2], &all) {
                        out.push([middle(i, k); 2]);
                    }
                    continue;
                }
                // Where several run it back, as where two solids touch, the surface goes on in any of them that doesn't lie on this one.
                let behind = edges.on(back);
                if !behind.is_empty() && behind.iter().all(|j| lie_on(&shapes[i], &shapes[*j as usize], SHUT_DEG)) {
                    // A long thin one is out of place at its short side.
                    let long = |k: usize| distance(&shapes[i][k], &shapes[i][(k + 1) % 3]);
                    let p = middle(i, (1..3).fold(0, |b, k| if long(k) < long(b) { k } else { b }));
                    let far = |[a, b]: &[Vec3; 2]| [p, middle(i, k)].iter().all(|q| distance2_to_segment(q, a, b) > near * near);
                    if self.blades().iter().all(far) && counts(&[p; 2], &behind.iter().map(|j| *j as usize).chain([i]).collect::<Vec<_>>()) {
                        out.push([p; 2]);
                    }
                }
            }
        }
        if !out.is_empty() {
            return out;
        }
        each_crossing(&shapes, &tris, &fresh, &mut |line, i, j| {
            if !counts(&line, &[i as usize, j as usize]) {
                return false;
            }
            if !self.excused(&new, &line, [i, j], near) {
                out.push(line);
            }
            out.len() == most
        });
        out
    }

    /// The triangle of the surface that this one is, by its places.
    fn same(&self, t: &[u32; 3]) -> Option<u32> {
        self.edges.on(way(t[0], t[1])).iter().copied().find(|i| third(&self.tris[*i as usize], t[0], t[1]) == t[2])
    }

    pub(super) fn bodies(&self) -> &[u32] {
        self.bodies.get_or_init(|| bodies_of(&self.tris, &self.shapes))
    }

    fn crossed(&self) -> &[Crossing] {
        self.crossed.get_or_init(|| {
            let mut out = vec![];
            let all: Vec<u32> = (0..self.tris.len() as u32).filter(|i| whole(&self.tris[*i as usize])).collect();
            let round = OnceCell::new();
            each_crossing(&self.shapes, &self.tris, &all, &mut |line, i, j| {
                out.push(Crossing { line, of: [i, j], deep: depth(&self.shapes, round.get_or_init(|| Round::of(&self.tris)), &self.tris, [i, j]) });
                false
            });
            out
        })
    }

    /// The old body that a new triangle's is made of, None where nothing tells: that of a triangle which is as it was, else of the one that
    /// a new one lies on.
    fn body(&self, new: &New, i: u32) -> Option<u32> {
        let of = new.bodies.get_or_init(|| bodies_of(new.tris, new.shapes));
        let mine = of[i as usize];
        *new.was.borrow_mut().entry(mine).or_insert_with(|| {
            let all = || (0..of.len()).filter(|k| of[*k] == mine && whole(&new.tris[*k]));
            let old = all().find_map(|k| self.same(&new.tris[k])).or_else(|| all().find_map(|k| self.under(&new.shapes[k])));
            old.map(|i| self.bodies()[i as usize])
        })
    }

    /// Whether two new triangles go through each other along a line where the surface did before: the same two bodies within `near` of there,
    /// and where one goes through itself, one of the same two faces.
    fn excused(&self, new: &New, line: &[Vec3; 2], [i, j]: [u32; 2], near: f64) -> bool {
        let crossed = self.crossed();
        let close = |p: &Vec3, o: &Crossing| distance2_to_segment(p, &o.line[0], &o.line[1]) <= near * near;
        if !line.iter().all(|p| crossed.iter().any(|o| close(p, o))) {
            return false;
        }
        let (Some(a), Some(b)) = (self.body(new, i), self.body(new, j)) else { return true };
        let deep = OnceCell::new();
        let had = |p: &Vec3| crossed.iter().filter(|o| close(p, o)).any(|o| {
            let [c, d] = o.of.map(|t| self.bodies()[t as usize]);
            let own = |f: u32| [i, j].iter().any(|t| in_plane(&new.shapes[*t as usize], &self.shapes[f as usize]));
            ([c, d] == [a, b] || [c, d] == [b, a])
                && (c != d || o.of.into_iter().any(own))
                && (o.deep > GRAZE_FT || *deep.get_or_init(|| depth(new.shapes, new.round.get_or_init(|| Round::of(new.tris)), new.tris, [i, j])) <= GRAZE_FT)
        });
        line.iter().all(had)
    }
}

/// What was made of a surface, and what is found out about it only where it is asked for.
struct New<'a> {
    shapes: &'a [Tri],
    tris: &'a [[u32; 3]],
    bodies: OnceCell<Vec<u32>>,
    /// By its bodies, which old one each is made of.
    was: RefCell<QuickMap<u32, Option<u32>>>,
    round: OnceCell<Round>,
}

/// The triangles at each corner of a surface.
struct Round(QuickMap<u32, Vec<u32>>);

impl Round {
    fn of(tris: &[[u32; 3]]) -> Round {
        let mut out: QuickMap<u32, Vec<u32>> = QuickMap::default();
        for (i, t) in tris.iter().enumerate().filter(|(_, t)| whole(t)) {
            t.iter().for_each(|v| out.entry(*v).or_default().push(i as u32));
        }
        Round(out)
    }
}

/// How deep two triangles that go through each other do so: how far the one with those that hang on its corners goes past the other's plane,
/// on the side where that is less; and of the two the one that goes less deep.
fn depth(shapes: &[Tri], round: &Round, tris: &[[u32; 3]], [i, j]: [u32; 2]) -> f64 {
    let past = |a: u32, b: u32| {
        let o = &shapes[b as usize];
        let n = cross(&sub(&o[1], &o[0]), &sub(&o[2], &o[0]));
        let l = len(&n);
        let corners = tris[a as usize].iter().filter_map(|v| round.0.get(v)).flatten().flat_map(|t| &shapes[*t as usize]);
        let (lo, hi) = corners.map(|p| dot(&sub(p, &o[0]), &n) / l).fold((0.0, 0.0), |(lo, hi), h| (js_min(lo, h), js_max(hi, h)));
        js_min(-lo, hi)
    };
    js_min(past(i, j), past(j, i))
}

/// Whether a triangle lies in the plane of another and faces the same way.
fn in_plane(t: &Tri, f: &Tri) -> bool {
    matches!((facing(t), facing(f)), (Some(n), Some(o)) if dot(&n, &o) > cos(PLANE_DEG * DEG) && t.iter().all(|p| dot(&sub(p, &f[0]), &o).abs() < PLANE_FT))
}

impl Skin {
    fn blades(&self) -> &[[Vec3; 2]] {
        self.blades.get_or_init(|| {
            let edges = self.tris.iter().enumerate().filter(|(_, t)| whole(t)).flat_map(|(i, t)| (0..3).map(move |k| (i, k, way(t[(k + 1) % 3], t[k]))));
            let on = |(i, k, back): (usize, usize, u64)| {
                let blade = self.edges.on(back).iter().any(|j| i < *j as usize && lie_on(&self.shapes[i], &self.shapes[*j as usize], BLADE_DEG));
                blade.then(|| [self.shapes[i][k], self.shapes[i][(k + 1) % 3]])
            };
            edges.filter_map(on).collect()
        })
    }
}

/// Whether two triangles on an edge lie on each other, to so many degrees.
pub(super) fn lie_on(a: &Tri, b: &Tri, deg: f64) -> bool {
    matches!((facing(a), facing(b)), (Some(n), Some(o)) if dot(&n, &o) < -cos(deg * DEG))
}

fn shapes_of(m: &HullMesh) -> Vec<Tri> {
    m.tris.iter().map(|t| t.v.map(|v| m.pos[v as usize])).collect()
}

/// The corner of a triangle that is neither of these.
fn third(t: &[u32; 3], a: u32, b: u32) -> u32 {
    t.iter().copied().find(|v| *v != a && *v != b).unwrap_or(a)
}

/// The edges no triangle runs the other way: the triangle of each, and which of its edges it is.
fn open_edges<'a>(tris: &'a [[u32; 3]], runs: &'a Runs) -> impl Iterator<Item = (usize, usize)> + 'a {
    let all = tris.iter().enumerate().filter(|(_, t)| whole(t)).flat_map(|(i, t)| (0..3).map(move |k| (i, t, k)));
    all.filter(|(_, t, k)| !runs.contains_key(&way(t[(k + 1) % 3], t[*k]))).map(|(i, _, k)| (i, k))
}

fn open_edge(tris: &[[u32; 3]], runs: &Runs) -> Option<(usize, usize)> {
    open_edges(tris, runs).next()
}

/// The way a triangle faces, None for a thin one.
pub(super) fn facing(t: &Tri) -> Option<Vec3> {
    let n = cross(&sub(&t[2], &t[0]), &sub(&t[1], &t[0]));
    let (area2, longest) = (len(&n), js_max(js_max(distance(&t[0], &t[1]), distance(&t[1], &t[2])), distance(&t[2], &t[0])));
    (area2 > FOLD_FT * longest).then(|| n.map(|x| x / area2))
}

/// Calls `found` with the ends of each line along which a triangle of `some` goes through any other, and the two, until it says true.
fn each_crossing(shapes: &[Tri], ids: &[[u32; 3]], some: &[u32], found: &mut dyn FnMut([Vec3; 2], u32, u32) -> bool) {
    let least = |t: &Tri| -> Vec3 { std::array::from_fn(|k| js_min(js_min(t[0][k], t[1][k]), t[2][k])) };
    let most = |t: &Tri| -> Vec3 { std::array::from_fn(|k| js_max(js_max(t[0][k], t[1][k]), t[2][k])) };
    let of: Vec<Tri> = some.iter().map(|i| shapes[*i as usize]).collect();
    let Some(lo) = of.iter().map(least).reduce(|a, b| std::array::from_fn(|k| js_min(a[k], b[k]))) else { return };
    let Some(hi) = of.iter().map(most).reduce(|a, b| std::array::from_fn(|k| js_max(a[k], b[k]))) else { return };
    let mut one_of = vec![false; shapes.len()];
    some.iter().for_each(|i| one_of[*i as usize] = true);
    let grid = TriGrid::new(&of);
    for (j, t) in shapes.iter().enumerate() {
        let (l, h) = (least(t), most(t));
        if !whole(&ids[j]) || (0..3).any(|k| l[k] > hi[k] || h[k] < lo[k]) {
            continue;
        }
        for i in grid.near(&l, &h).into_iter().map(|n| some[n as usize] as usize) {
            // Each two once, and none that share an edge.
            if i == j || (one_of[j] && i > j) || ids[i].iter().filter(|v| ids[j].contains(v)).count() > 1 {
                continue;
            }
            let mut ends = through(&shapes[i], t).chain(through(t, &shapes[i]));
            let Some(first) = ends.next() else { continue };
            if found(line_of(&shapes[i], t).unwrap_or([first, ends.last().unwrap_or(first)]), i as u32, j as u32) {
                return;
            }
        }
    }
}

/// The line along which two triangles go through each other, all of it: it may end in a corner that lies on the other one, where no edge
/// goes through anything. None where they lie too nearly in one plane.
fn line_of(a: &Tri, b: &Tri) -> Option<[Vec3; 2]> {
    let [n, m] = [a, b].map(|t| cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]))).map(|n| n.map(|x| x / len(&n)));
    let way = cross(&n, &m);
    let steep = len(&way);
    // From where to where each lies on the other's plane, along the line.
    let on = |t: &Tri, p: &Vec3, n: &Vec3| {
        let high = t.each_ref().map(|q| dot(&sub(q, p), n));
        let cut = (0..3).flat_map(|k| {
            let l = (k + 1) % 3;
            let past = (high[k] * high[l] < 0.0).then(|| lerp(&t[k], &t[l], high[k] / (high[k] - high[l])));
            [(high[k].abs() <= THROUGH_FT).then_some(t[k]), past]
        });
        let all: Vec<(f64, Vec3)> = cut.flatten().map(|q| (dot(&q, &way) / steep, q)).collect();
        let least = all.iter().min_by(|x, y| x.0.total_cmp(&y.0))?;
        Some([*least, *all.iter().max_by(|x, y| x.0.total_cmp(&y.0))?])
    };
    if !(steep > 1e-3) {
        return None;
    }
    let ([p, q], [r, s]) = (on(a, &b[0], &m)?, on(b, &a[0], &n)?);
    let (from, to) = (if p.0 > r.0 { p } else { r }, if q.0 < s.0 { q } else { s });
    (from.0 <= to.0).then_some([from.1, to.1])
}

/// Where edges of `a` go through `b`; nowhere where that one has no area.
pub(super) fn through<'a>(a: &'a Tri, b: &'a Tri) -> impl Iterator<Item = Vec3> + 'a {
    let n = cross(&sub(&b[1], &b[0]), &sub(&b[2], &b[0]));
    let l = len(&n);
    let n = n.map(|x| x / l);
    let high = a.each_ref().map(|p| dot(&sub(p, &b[0]), &n));
    (0..3).filter_map(move |k| {
        let (p, q) = (high[k], high[(k + 1) % 3]);
        if !(js_min(p, q) < -THROUGH_FT && js_max(p, q) > THROUGH_FT) {
            return None;
        }
        let x = lerp(&a[k], &a[(k + 1) % 3], p / (p - q));
        let inside = |j: usize| {
            let side = sub(&b[(j + 1) % 3], &b[j]);
            dot(&cross(&n, &side), &sub(&x, &b[j])) > THROUGH_FT * len(&side)
        };
        (0..3).all(inside).then_some(x)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::kernel::{center, to_mesh};
    use crate::format::build::box_faces;

    fn cube(lo: Vec3, hi: Vec3) -> HullMesh {
        to_mesh(&box_faces(&lo, &hi))
    }

    /// Two solids as one part.
    fn both(a: &HullMesh, b: &HullMesh) -> HullMesh {
        let n = a.pos.len() as u32;
        let mut out = a.clone();
        out.pos.extend(&b.pos);
        out.tris.extend(b.tris.iter().cloned().map(|mut t| {
            t.v = t.v.map(|v| v + n);
            t
        }));
        out
    }

    #[test]
    fn a_fold_is_found_and_what_was_there_before_is_none() {
        let m = cube([0.0; 3], [4.0, 4.0, 2.0]);
        let skin = Skin::of(&m);
        assert!(skin.fold(&m, 1.0).is_none());
        // A corner lowered is a sound solid; one pushed down through the floor isn't.
        let moved = |z: f64| {
            let mut m = m.clone();
            m.pos.iter_mut().filter(|p| **p == [4.0, 4.0, 2.0]).for_each(|p| p[2] = z);
            m
        };
        assert!(skin.fold(&moved(1.5), 1.0).is_none());
        assert!(skin.fold(&moved(-1.5), 1.0).is_some());
        // A face turned about, and one left out.
        let mut turned = m.clone();
        turned.tris[0].v.reverse();
        assert!(skin.fold(&turned, 1.0).is_some());
        let mut open = m.clone();
        open.tris.pop();
        assert!(skin.fold(&open, 1.0).is_some());
        // A surface that was open stays so, and solids that went through each other still may, there and no further off.
        assert!(Skin::of(&open).fold(&open, 1.0).is_none());
        let bar = |x: f64| both(&m, &cube([x, 1.0, 1.0], [x + 1.0, 3.0, 3.0]));
        assert!(Skin::of(&bar(1.0)).fold(&bar(1.1), 1.0).is_none());
        assert!(skin.fold(&bar(1.0), 1.0).is_some());
        assert!(Skin::of(&bar(0.2)).fold(&bar(2.8), 0.5).is_some());
    }

    #[test]
    fn a_crossing_is_known_by_all_of_its_line() {
        // A slanting fin on a deck goes through a slanting plate from a corner on: the line begins in that corner, where no edge goes through.
        let plate: Tri = [[4.0, 2.2, 8.0], [0.0, 0.0, 0.0], [0.0, 8.0, 0.0]];
        let fin: Tri = [[0.0, 2.0, 0.0], [2.0, 2.2, 7.0], [4.0, 2.2, 7.0]];
        let line = line_of(&fin, &plate).unwrap();
        assert!(line.iter().any(|p| distance(p, &[0.0, 2.0, 0.0]) < 1e-9) && line.iter().any(|p| (p[2] - 7.0).abs() < 1e-9), "{line:?}");
        // Cut in pieces it is where it was, at the end that is far from the other as well.
        let mesh = |tris: &[Tri]| HullMesh { pos: tris.iter().flatten().copied().collect(), tris: (0..).step_by(3).zip(tris).map(|(v, _)| { let mut t = cube([0.0; 3], [1.0; 3]).tris[0].clone(); t.v = [v, v + 1, v + 2]; t }).collect() };
        let half = lerp(&fin[0], &fin[2], 0.3);
        let skin = Skin::of(&mesh(&[plate, fin]));
        let cut = mesh(&[plate, [fin[0], fin[1], half], [half, fin[1], fin[2]]]);
        assert!(skin.folds(&cut, 0.1, &|_| true).is_empty(), "{:?}", skin.folds(&cut, 0.1, &|_| true));
    }

    #[test]
    fn faces_of_two_solids_that_touch_are_none_and_a_new_one_on_them_is() {
        let (a, b) = (cube([0.0; 3], [4.0, 4.0, 2.0]), cube([4.0, 0.0, 0.0], [8.0, 4.0, 2.0]));
        for m in [both(&a, &b), both(&b, &a)] {
            let skin = Skin::of(&m);
            assert!(skin.folds(&m, 0.1, &|_| true).is_empty());
            // A corner far from where they touch is moved, and the faces there are new.
            let mut far = m.clone();
            far.pos.iter_mut().filter(|p| p[0] == 8.0 && p[1] == 4.0).for_each(|p| p[0] = 7.0);
            assert!(skin.folds(&far, 0.1, &|_| true).is_empty(), "{:?}", skin.folds(&far, 0.1, &|_| true));
        }
        // One solid as it was and grown up to a second one's place: what lies on the other now didn't.
        assert!(Skin::of(&both(&a, &cube([5.0, 0.0, 0.0], [8.0, 4.0, 2.0]))).folds(&both(&a, &cube([3.0, 1.0, 1.0], [8.0, 3.0, 3.0])), 0.1, &|_| true).len() > 1);
    }

    #[test]
    fn a_face_cut_another_way_is_no_fold_and_hides_none() {
        // Two blocks on each other, and a bar inside the upper one. The upper one's floor can be cut along either of its diagonals, and one of
        // them the lower one's top has too: then more triangles run it than before, but as many of each block as of any other edge.
        let stack = |high: f64| both(&both(&cube([0.0; 3], [4.0, 4.0, 2.0]), &cube([0.0, 0.0, -2.0], [4.0, 4.0, 0.0])), &cube([1.0, 1.0, 0.5], [2.0, 2.0, high]));
        let cut_over = |mut m: HullMesh| {
            let floor: Vec<usize> = (0..12).filter(|i| m.tris[*i].v.iter().all(|v| m.pos[*v as usize][2] == 0.0)).collect();
            let [t, u] = [floor[0], floor[1]].map(|i| m.tris[i].v);
            let k = (0..3).find(|k| !u.contains(&t[*k])).unwrap();
            let (p, s, r, q) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3], u.into_iter().find(|v| !t.contains(v)).unwrap());
            (m.tris[floor[0]].v, m.tris[floor[1]].v) = ([p, s, q], [q, r, p]);
            m
        };
        let (one, other) = (stack(1.5), cut_over(stack(1.5)));
        let ways: [(HullMesh, &dyn Fn(HullMesh) -> HullMesh); 2] = [(one, &cut_over), (other, &|m| m)];
        for (was, is) in ways {
            let skin = Skin::of(&was);
            assert!(skin.folds(&is(stack(1.5)), 0.1, &|_| true).is_empty());
            // The bar through the top is found all the same, and wherever the work is.
            let all: [Near; 3] = [&|_| true, &|l| l[0][2] > 1.0, &|_| false];
            for at_work in all {
                let found = skin.folds(&is(stack(2.5)), 0.1, at_work);
                assert!(!found.is_empty() && found.iter().all(|l| (l[0][2] - 2.0).abs() < 1e-6), "{found:?}");
            }
        }
    }

    #[test]
    fn an_old_crossing_excuses_only_its_own_two_bodies_as_deep_as_it_went() {
        let all: Near = &|_| true;
        let deck = cube([0.0; 3], [10.0, 6.0, 2.0]);
        let folds = |was: &HullMesh, is: &HullMesh| Skin::of(was).folds(is, 1.0, all).len();
        // A box on the deck, a hair too low; a tenth of a foot lower it goes through it, and a hair further aside it doesn't.
        let on = |low: f64, x: f64| both(&deck, &cube([x, 1.0, 2.0 - low], [x + 1.0, 2.0, 4.0]));
        assert!(folds(&on(0.0007, 3.0), &on(0.0007, 3.1)) == 0 && folds(&on(0.0007, 3.0), &on(0.1, 3.0)) > 0);
        assert_eq!(folds(&on(0.1, 3.0), &on(0.3, 3.0)), 0);
        // A mast through the deck, and beside it a second box that stands on the deck and touches the mast along an edge: what the one does
        // excuses nothing of the other.
        let two = |low: f64| both(&both(&deck, &cube([3.0, 1.0, -1.0], [4.0, 2.0, 4.0])), &cube([4.0, 2.0, 2.0 - low], [5.0, 3.0, 4.0]));
        assert!(folds(&two(0.0), &two(0.0)) == 0 && folds(&two(0.0), &two(0.1)) > 0);
    }

    #[test]
    fn a_face_turned_over_onto_its_neighbor_is_a_fold() {
        // A step in the middle of a flat top, drawn out past the edge it comes from: closed, every edge run once each way.
        let m = cube([0.0; 3], [4.0, 4.0, 2.0]);
        let top: Vec<usize> = (0..m.tris.len()).filter(|i| m.tris[*i].v.iter().all(|v| m.pos[*v as usize][2] == 2.0)).collect();
        // The top's first triangle in three about a point; inside it that is sound, outside it one of the three is turned over.
        let about = |p: Vec3| {
            let mut out = m.clone();
            let t = out.tris.remove(top[0]);
            out.pos.push(p);
            let v = out.pos.len() as u32 - 1;
            for k in 0..3 {
                let mut n = t.clone();
                n.v[k] = v;
                out.tris.push(n);
            }
            out
        };
        let t: Tri = m.tris[top[0]].v.map(|v| m.pos[v as usize]);
        let inside = center(&t);
        let skin = Skin::of(&m);
        assert!(skin.fold(&about(inside), 1.0).is_none());
        let other = [4.0 - inside[0], 4.0 - inside[1], 2.0];
        assert!(skin.fold(&about(other), 1.0).is_some());
        // Where it lay so before, it may still.
        let was = about(other);
        assert!(Skin::of(&was).fold(&m, 1.0).is_none() && Skin::of(&was).fold(&about([other[0] + 0.1, other[1], 2.0]), 1.0).is_none());
    }
}
