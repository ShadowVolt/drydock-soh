// SPDX-License-Identifier: MIT
//! Slide: points run along an edge, and edges along the faces beside them, each point on a rail of its own (DETAIL.md,
//! "Slide"). `draw.slide` gives the page the same rails.

use crate::build::body::tools::{in_ship, OnNet, Tool};
use crate::build::hull::edits::{editable_part_state, points_moved_state, take_state_opt};
use crate::build::hull::elements::{points_inside, resolve_points, topology, MeshElements};
use crate::build::hull::faces::{faces_of, Face, Faces, NONE};
use crate::build::hull::frames::point_text;
use crate::build::hull::kernel::{plane_axes, HullMesh};
use crate::build::hull::move_elements::{clip_planes, points_placed, MoveElementsFacesResult, MoveElementsOptionsUv};
use crate::build::hull::select::{edge_resolver, point_arg, EdgeRef};
use crate::build::hull::symmetry::Symmetry;
use crate::build::hull::welded_view::{welded_view, WeldedView};
use crate::format::errors::SohError;
use crate::format::parts::{PartId, StateId};
use crate::geometry::rasterise::{fuzzy_eq, FUZZ};
use crate::given::plural;
use crate::js::jsmath::{atan2, cos, sin};
use crate::mesh::Mesh;
use crate::model::args::quoted;
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::names::check_options;
use crate::planned::Makers;
use crate::vec3::{add, add_scaled, cross, cross2, distance, dot, length, lerp, mid, scale, sub, unit_recip_or_zero, Vec2, Vec3};
use crate::wire::Value;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("slideElements", |a, _| {
        let id = a.id(0)?;
        let what = format!("can't slide points of part {id}");
        let elements = a.typed(1, &what)?;
        let (state, raw_opts) = take_state_opt(&a.value(2)?.unwrap_or(Value::Undef), &what)?;
        Ok(Arc::new(SlideElements { id, elements, opts: slide_options(&raw_opts, &what)?, state }))
    });
}

/// slideElements' options, checked.
#[derive(Clone)]
pub struct SlideOptions {
    /// How far along its rail each point goes: 0 stays, 1 is the rail's end. Edges have two rails, and below 0 they take the
    /// other one.
    pub factor: f64,
    /// Which way is ahead. Of a point's edges, the one that runs most this way is its rail. Of the two sides of the first edge,
    /// the one that lies this way is above 0, and the rest of the chain goes by the first. Left out: the edge to the lowest
    /// point, the side of the lowest face; the page always gives it.
    pub side: Option<Vec3>,
    /// All points keep the first one's distance in feet, and not its share of the rail.
    pub even: bool,
    /// With `even`: the distance is kept from the other end.
    pub flip: bool,
    /// No point leaves its rail. On unless turned off.
    pub clamp: bool,
    /// The planes whose points stay on them, as in a move. Live symmetry gives its own (api/live_symmetry.rs).
    pub clip: Vec<Symmetry>,
}

/// A slide's bag for `what`: { factor, side?, even?, flip?, clamp?, clip? }.
pub fn slide_options(opts: &Value, what: &str) -> Result<SlideOptions, SohError> {
    check_options(Some(opts), &["factor", "side", "even", "flip", "clamp", "clip"], "the options", what, &[], None)?;
    let given = |name: &str| if let Value::Obj(o) = opts { o.get(name).filter(|v| !matches!(v, Value::Null | Value::Undef)) } else { None };
    let flag = |name: &str, or: bool| match given(name) {
        None => Ok(or),
        Some(Value::Bool(b)) => Ok(*b),
        v => Err(SohError::new(format!("{what}: {name} must be true or false, got {}", quoted(v)))),
    };
    let factor = match given("factor") {
        Some(Value::Num(f)) if f.is_finite() => *f,
        v => return Err(SohError::new(format!("{what}: factor must be a number, how far along its rail each point goes (1 is its end), got {}", quoted(v)))),
    };
    let side = given("side").map(|v| point_arg(v, "side", what)).transpose()?;
    if side == Some([0.0; 3]) {
        return Err(SohError::new(format!("{what}: side must be a direction, and [0, 0, 0] is none")));
    }
    Ok(SlideOptions { factor, side, even: flag("even", false)?, flip: flag("flip", false)?, clamp: flag("clamp", true)?, clip: clip_planes(given("clip"), what)? })
}

/// A straight way a point can go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rail {
    /// Where it ends. The point's own place where there is no way on this side.
    pub to: Vec3,
    /// The welded point there; None for a place inside a face, between two edges that are both picked.
    pub end: Option<u32>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SlideKind {
    Points,
    Edges,
}

/// The rails of what a slide names.
#[derive(Clone)]
pub struct SlideRails {
    pub kind: SlideKind,
    /// The welded points that slide, in `to_mesh`'s numbers, ascending.
    pub points: Vec<u32>,
    /// By point of `points`. A point slides on one of its edges, all of them listed by their other end, ascending. An edge's
    /// point has two: the side of factors above 0, then the other.
    pub rails: Vec<Vec<Rail>>,
    /// The place in `points` of the one `even` measures by: the first point named, or the first edge's `a`.
    pub first: usize,
}

/// The rails for `sel` on `faces`. Refused, with `what` first and the place: faces (their edges are asked for), a point with no
/// edge, an edge of three faces, picked edges that fork.
pub fn rails_of(faces: &Arc<Mesh>, sel: &MeshElements, side: Option<&Vec3>, what: &str) -> Result<SlideRails, SohError> {
    let v = welded_view(faces);
    match sel {
        MeshElements::Points { points } => point_rails(v, faces, sel, points, what),
        MeshElements::Edges { edges } => edge_rails(v, faces, edges, side, what),
        MeshElements::FaceSelector(_) => Err(SohError::new(format!("{what}: this slides points and edges; give the faces' edges"))),
    }
}

/// `faces` with what `sel` names slid: each of `rails_of` put on its rail (DETAIL.md has the formula), then as any move, with
/// `uv: 'correct'` always.
pub fn slide_elements_faces(faces: &Arc<Mesh>, sel: &MeshElements, o: &SlideOptions, what: &str) -> Result<MoveElementsFacesResult, SohError> {
    let r = rails_of(faces, sel, o.side.as_ref(), what)?;
    let v = welded_view(faces);
    let mut to: HashMap<u32, Vec3> = r.points.iter().copied().zip(slid(&r, &v.m.pos, o)).collect();
    // What lies inside a face whose whole outline slides goes along with the outline.
    let inside = points_inside(faces, &r.points);
    let of = faces_of(v);
    let with: Vec<(u32, Vec3)> = inside.iter().map(|p| (*p, carried(&v.m, &of.all[of.inside[*p as usize] as usize], *p, &to))).collect();
    to.extend(with);
    let mut ids: Vec<u32> = to.keys().copied().collect();
    ids.sort_unstable();
    points_placed(faces, v.m.clone(), &ids, r.points.len(), &|i, p| to.get(&i).copied().unwrap_or(*p), &o.clip, MoveElementsOptionsUv::Correct, what)
}

/// Where each point of the rails goes, by place in `points`.
fn slid(r: &SlideRails, pos: &[Vec3], o: &SlideOptions) -> Vec<Vec3> {
    let at = |k: usize| &pos[r.points[k] as usize];
    let far = |k: usize, rail: &Rail| distance(at(k), &rail.to);
    let goes = |(k, (rail, share)): (usize, (Option<usize>, f64))| match rail.map(|i| &r.rails[k][i]) {
        Some(x) if share == 1.0 => x.to,
        Some(x) if share != 0.0 => lerp(at(k), &x.to, share),
        _ => *at(k),
    };
    shares(r, pos, o, &far).into_iter().enumerate().map(goes).collect()
}

/// Which of its rails each point goes along, by place in `points`, and how far, as a share of the rail. `far`: how long a rail of a point is, which on a body is the length
/// of a curve (build/body/tools_move.rs).
pub fn shares(r: &SlideRails, pos: &[Vec3], o: &SlideOptions, far: &dyn Fn(usize, &Rail) -> f64) -> Vec<(Option<usize>, f64)> {
    let at = |k: usize| &pos[r.points[k] as usize];
    // By point, the rail above 0 and the one below it. A point has one rail, so nothing is below it.
    let two: Vec<[Option<usize>; 2]> = (0..r.points.len())
        .map(|k| match (r.kind, &r.rails[k][..]) {
            (SlideKind::Edges, [_, _]) => [Some(0), Some(1)],
            (_, l) => [ahead(l, at(k), o.side.as_ref()), None],
        })
        .collect();
    let long: Vec<[f64; 2]> = two.iter().enumerate().map(|(k, e)| e.map(|i| i.map_or(0.0, |i| far(k, &r.rails[k][i])))).collect();
    let f = if o.clamp { o.factor.clamp(-1.0, 1.0) } else { o.factor };
    // How far along its way a point goes by the factor: feet from its place, below 0 on the other rail. A point's one rail goes on
    // backwards.
    let by_factor = |k: usize| f * if f < 0.0 && r.kind == SlideKind::Edges { long[k][1] } else { long[k][0] };
    let first = by_factor(r.first);
    let [first_a, first_b] = long[r.first];
    (0..r.points.len())
        .map(|k| {
            let [a, b] = long[k];
            let mut x = match (o.even, o.flip, r.kind) {
                (false, ..) => by_factor(k),
                (true, false, SlideKind::Points) => first,
                (true, true, SlideKind::Edges) => first + first_b - b,
                // As far from the end above 0 as the first.
                _ => a - (first_a - first),
            };
            if o.clamp {
                x = x.clamp(-b, a);
            }
            if x == a {
                return (two[k][0], 1.0);
            }
            if x < 0.0 && r.kind == SlideKind::Edges {
                return if x == -b { (two[k][1], 1.0) } else if b > 0.0 { (two[k][1], -x / b) } else { (None, 0.0) };
            }
            if a > 0.0 { (two[k][0], x / a) } else { (None, 0.0) }
        })
        .collect()
}

/// Of a point's rails, the one that runs most the way of `side`; the first without one.
fn ahead(l: &[Rail], from: &Vec3, side: Option<&Vec3>) -> Option<usize> {
    let Some(side) = side else { return (!l.is_empty()).then_some(0) };
    let most = |i: usize| dot(&unit_recip_or_zero(&sub(&l[i].to, from)), side);
    (0..l.len()).reduce(|a, b| if most(b) > most(a) { b } else { a })
}

/// Where a point inside a face goes when the face's outline goes to `to`: by its mean value coordinates in the outline (Floater
/// 2003; Hormann and Floater 2006 for holes), which take it along exactly where the outline goes as one.
fn carried(m: &HullMesh, f: &Face, p: u32, to: &HashMap<u32, Vec3>) -> Vec3 {
    let from = m.pos[p as usize];
    let axes = plane_axes(&f.plane.n);
    let flat = |q: u32| {
        let d = sub(&m.pos[q as usize], &from);
        axes.map(|e| dot(&d, &e))
    };
    let far = |a: &Vec2| (a[0] * a[0] + a[1] * a[1]).sqrt();
    let (mut sum, mut all) = ([0.0; 3], 0.0);
    for l in &f.loops {
        for k in 0..l.len() {
            let (i, j) = (l[k], l[(k + 1) % l.len()]);
            let (a, b) = (flat(i), flat(j));
            let half = atan2(cross2(&a, &b), a[0] * b[0] + a[1] * b[1]) / 2.0;
            let tan = sin(half) / cos(half);
            for (q, r) in [(i, far(&a)), (j, far(&b))] {
                let w = tan / r;
                if let Some(t) = to.get(&q).filter(|_| w.is_finite()) {
                    sum = add_scaled(&sum, &sub(t, &m.pos[q as usize]), w);
                    all += w;
                }
            }
        }
    }
    if all.abs() > 0.0 { add(&from, &scale(&sum, 1.0 / all)) } else { from }
}

// ------------------------------------------------------------------ a point's rails

fn point_rails(v: &WeldedView, faces: &Arc<Mesh>, sel: &MeshElements, named: &[Vec3], what: &str) -> Result<SlideRails, SohError> {
    let points = resolve_points(&v.m, faces, sel, what)?;
    let mut others: HashMap<u32, Vec<u32>> = HashMap::new();
    for [x, y] in &topology(faces).edges {
        others.entry(*x).or_default().push(*y);
        others.entry(*y).or_default().push(*x);
    }
    let mut rails = Vec::with_capacity(points.len());
    for p in &points {
        let Some(l) = others.get_mut(p) else {
            return Err(SohError::new(format!("{what}: no edge ends at the point {}, so it has nothing to slide along", point_text(&v.m.pos[*p as usize]))));
        };
        l.sort_unstable();
        rails.push(l.iter().map(|q| Rail { to: v.m.pos[*q as usize], end: Some(*q) }).collect());
    }
    let first = named.first().and_then(|n| points.iter().position(|p| fuzzy_eq(&v.m.pos[*p as usize], n))).unwrap_or(0);
    Ok(SlideRails { kind: SlideKind::Points, points, rails, first })
}

// ------------------------------------------------------------------ an edge's rails

/// A run of picked edges by its points in order, no point twice.
struct Chain {
    points: Vec<u32>,
    /// Whether the last point's edge goes on to the first.
    closed: bool,
    /// The place in `points` of the first edge named, which runs on from there.
    first: usize,
}

impl Chain {
    /// The points before and after the one at `k`.
    fn beside(&self, k: usize) -> [Option<u32>; 2] {
        let n = self.points.len();
        [(k > 0 || self.closed).then(|| self.points[(k + n - 1) % n]), (k + 1 < n || self.closed).then(|| self.points[(k + 1) % n])]
    }

    /// Its edges, each the way the chain runs.
    fn edges(&self) -> Vec<[u32; 2]> {
        let n = self.points.len();
        (0..if self.closed { n } else { n - 1 }).map(|k| [self.points[k], self.points[(k + 1) % n]]).collect()
    }
}

fn edge_rails(v: &WeldedView, faces: &Arc<Mesh>, named: &[EdgeRef], side: Option<&Vec3>, what: &str) -> Result<SlideRails, SohError> {
    let m = &v.m;
    let refuse = |text: String| Err(SohError::new(format!("{what}: {text}")));
    let at = |p: u32| point_text(&m.pos[p as usize]);
    let key = |a: u32, b: u32| (a.min(b), a.max(b));
    let is_edge: HashSet<(u32, u32)> = topology(faces).edges.iter().map(|[x, y]| key(*x, *y)).collect();
    let resolver = edge_resolver(m, None);
    let mut edges: Vec<[u32; 2]> = vec![];
    let mut seen = HashSet::new();
    let mut next: HashMap<u32, Vec<u32>> = HashMap::new();
    for e in named {
        let [a, b] = resolver.edge(e, what)?;
        if !is_edge.contains(&key(a, b)) {
            return refuse(format!("the edge from {} to {} runs corner to corner across a four-sided face; select one of its sides", at(a), at(b)));
        }
        if !seen.insert(key(a, b)) {
            continue;
        }
        let ways: Vec<bool> = v.uses.get(&key(a, b)).into_iter().flatten().filter_map(|i| runs(m.tris[*i as usize].v, a, b)).collect();
        let middle = || point_text(&mid(&m.pos[a as usize], &m.pos[b as usize]));
        if ways.len() > 2 {
            return refuse(format!("{} faces meet on the edge at {}, and an edge slides between two", ways.len(), middle()));
        }
        if ways.len() == 2 && ways[0] == ways[1] {
            return refuse(format!("the two faces on the edge at {} face opposite ways; flip one of them first", middle()));
        }
        edges.push([a, b]);
        next.entry(a).or_default().push(b);
        next.entry(b).or_default().push(a);
    }
    let Some(first) = edges.first().map(|e| e[0]) else { return refuse("edges must be a list with at least one in it".into()) };
    if let Some(p) = edges.iter().flatten().find(|p| next[*p].len() > 2) {
        return refuse(format!("{} of the selected edges meet at {}; select edges that run on without a fork", next[p].len(), at(*p)));
    }
    let of = faces_of(v);
    let walk = Sides { v, of };
    let mut rails: Vec<(u32, Vec<Rail>)> = vec![];
    let mut done: HashSet<u32> = HashSet::new();
    for [a, b] in &edges {
        if done.contains(a) {
            continue;
        }
        let chain = chain_of(*a, *b, &next);
        done.extend(&chain.points);
        let [left, right] = [true, false].map(|left| walk.rails(&chain, left));
        let swap = !walk.left_ahead([chain.points[chain.first], *b], side);
        rails.extend(chain.points.iter().zip(left.into_iter().zip(right)).map(|(p, (l, r))| (*p, if swap { vec![r, l] } else { vec![l, r] })));
    }
    rails.sort_by_key(|x| x.0);
    let (points, rails): (Vec<u32>, Vec<Vec<Rail>>) = rails.into_iter().unzip();
    let first = points.binary_search(&first).unwrap_or(0);
    Ok(SlideRails { kind: SlideKind::Edges, points, rails, first })
}

/// Whether a triangle's side runs from a to b (true) or from b to a; None for one with two corners in one point.
fn runs(t: [u32; 3], a: u32, b: u32) -> Option<bool> {
    let three = t[0] != t[1] && t[1] != t[2] && t[2] != t[0];
    three.then(|| (0..3).any(|k| t[k] == a && t[(k + 1) % 3] == b))
}

/// The chain that the edge from a to b is of, running that way.
fn chain_of(a: u32, b: u32, next: &HashMap<u32, Vec<u32>>) -> Chain {
    let on = |from: u32, at: u32| next[&at].iter().copied().find(|x| *x != from);
    let mut points = vec![a, b];
    let (mut from, mut at) = (a, b);
    while let Some(x) = on(from, at) {
        if x == a {
            return Chain { points, closed: true, first: 0 };
        }
        points.push(x);
        (from, at) = (at, x);
    }
    let mut before = vec![];
    (from, at) = (b, a);
    while let Some(x) = on(from, at) {
        before.push(x);
        (from, at) = (at, x);
    }
    let first = before.len();
    before.reverse();
    before.append(&mut points);
    Chain { points: before, closed: false, first }
}

/// What lies on one side of a point between two edges, or from one edge on.
struct Fan {
    /// The other ends of the edges met, none of them hidden, with the angle turned to each.
    met: Vec<(u32, f64)>,
    /// The whole angle.
    all: f64,
    /// Whether it came to the edge it was to end at.
    whole: bool,
}

/// A point's way on one side.
#[derive(Clone, Copy)]
enum Way {
    /// Along an edge to this point.
    Edge(u32),
    /// Inside a face: both of the point's edges there are picked.
    Inside,
    /// No face there.
    None,
}

struct Sides<'a> {
    v: &'a WeldedView,
    of: &'a Faces,
}

impl Sides<'_> {
    fn pos(&self, p: u32) -> &Vec3 {
        &self.v.m.pos[p as usize]
    }

    /// The triangle on the left of the way from a to b, as the stored winding has it, with its side there; or the one on the right.
    fn beside(&self, [a, b]: [u32; 2], left: bool) -> Option<(u32, usize)> {
        let (x, y) = if left { (a, b) } else { (b, a) };
        self.v.uses.get(&(a.min(b), a.max(b)))?.iter().find_map(|i| {
            let t = self.v.m.tris[*i as usize].v;
            runs(t, x, y).and((0..3).find(|k| t[*k] == x && t[(k + 1) % 3] == y)).map(|k| (*i, k))
        })
    }

    /// From triangle to triangle round point p, from the one at a side that begins or ends there to the edge to `until`.
    fn round(&self, from: (u32, usize), p: u32, until: u32) -> Fan {
        let m = &self.v.m;
        let mut out = Fan { met: vec![], all: 0.0, whole: false };
        let mut at = from;
        loop {
            let t = m.tris[at.0 as usize].v;
            // The triangle's other side at p, and the points at the far ends of both.
            let (other, x, y) = if t[at.1] == p { ((at.1 + 2) % 3, t[(at.1 + 2) % 3], t[(at.1 + 1) % 3]) } else { ((at.1 + 1) % 3, t[(at.1 + 2) % 3], t[at.1]) };
            let (d, e) = (sub(self.pos(y), self.pos(p)), sub(self.pos(x), self.pos(p)));
            out.all += atan2(length(&cross(&d, &e)), dot(&d, &e));
            if x == until {
                out.whole = true;
                return out;
            }
            let beyond = self.of.across.at(at.0, other);
            if beyond.is_none_or(|(j, _)| self.of.of_tri[j as usize] != self.of.of_tri[at.0 as usize]) {
                out.met.push((x, out.all));
            }
            match beyond {
                Some(b) if b.0 != from.0 => at = b,
                _ => return out,
            }
        }
    }

    /// The way of the chain's point at `k` on one side.
    fn way(&self, c: &Chain, k: usize, left: bool) -> Way {
        let p = c.points[k];
        let (from, until) = match c.beside(k) {
            [Some(u), Some(w)] => match self.beside([u, p], left) {
                Some(t) => (Some(t), w),
                None => (self.beside([p, w], left), u),
            },
            [Some(u), None] => (self.beside([u, p], left), u),
            [None, Some(w)] => (self.beside([p, w], left), w),
            [None, None] => (None, p),
        };
        let Some(from) = from else { return Way::None };
        let fan = self.round(from, p, until);
        let ends = c.beside(k).contains(&None);
        let Some(first) = fan.met.first() else { return if fan.whole && !ends { Way::Inside } else { Way::None } };
        if !fan.whole || ends {
            return Way::Edge(first.0);
        }
        // Of several the one nearest the middle; of two as near, the one met first, so that a chain over even triangles keeps to one.
        let off = |x: &(u32, f64)| (x.1 - fan.all / 2.0).abs();
        Way::Edge(fan.met.iter().fold(first, |best, x| if off(x) < off(best) - 1e-6 { x } else { best }).0)
    }

    /// The unit way into the face on one side of an edge, square to the edge.
    fn inward(&self, e: [u32; 2], left: bool) -> Option<Vec3> {
        let (i, k) = self.beside(e, left)?;
        let t = self.v.m.tris[i as usize].v;
        let n = &self.of.all[self.of.of_tri[i as usize] as usize].plane.n;
        let into = unit_recip_or_zero(&cross(n, &sub(self.pos(t[(k + 1) % 3]), self.pos(t[k]))));
        (into != [0.0; 3]).then_some(into)
    }

    /// Whether the left side of an edge is the one above 0.
    fn left_ahead(&self, e: [u32; 2], side: Option<&Vec3>) -> bool {
        let most = |left: bool| Some(dot(&self.inward(e, left)?, side?));
        match (most(true), most(false)) {
            (Some(l), Some(r)) if l != r => l > r,
            (Some(l), None) if l != 0.0 => l > 0.0,
            (None, Some(r)) if r != 0.0 => r < 0.0,
            _ => {
                let number = |left: bool| self.beside(e, left).map_or(NONE, |(i, _)| self.of.all[self.of.of_tri[i as usize] as usize].number);
                number(true) <= number(false)
            }
        }
    }

    /// The rails of a chain on one side, by place in the chain.
    ///
    /// Of a point whose rail lies inside a face, both edges go in parallel to themselves: each by the depth its rail at its other
    /// end has, or that of the nearest edge of the chain that has one. Where none has (a face's whole outline), by the depth at
    /// which the first side closes up.
    fn rails(&self, c: &Chain, left: bool) -> Vec<Rail> {
        let n = c.points.len();
        let ways: Vec<Way> = (0..n).map(|k| self.way(c, k, left)).collect();
        let here = |k: usize| Rail { to: *self.pos(c.points[k]), end: None };
        if !ways.iter().any(|w| matches!(w, Way::Inside)) {
            return ways.iter().enumerate().map(|(k, w)| if let Way::Edge(q) = w { Rail { to: *self.pos(*q), end: Some(*q) } } else { here(k) }).collect();
        }
        let edges = c.edges();
        let into: Vec<Option<Vec3>> = edges.iter().map(|e| self.inward(*e, left)).collect();
        // By edge, how deep it goes.
        let known: Vec<Option<f64>> = (0..edges.len())
            .map(|e| {
                let to = |k: usize| if let Way::Edge(q) = ways[k] { Some(dot(&sub(self.pos(q), self.pos(c.points[k])), &into[e]?)) } else { None };
                [to(e), to((e + 1) % n)].into_iter().flatten().filter(|d| *d > FUZZ).reduce(f64::min)
            })
            .collect();
        let inside = |k: usize, depth: &[f64]| {
            let (e, g) = ((k + n - 1) % n, k);
            Some(corner_in(&into[e]?, &into[g]?, depth[e], depth[g]))
        };
        let depth: Vec<f64> = if known.iter().any(|d| d.is_some()) {
            nearest_known(&known, c.closed)
        } else {
            let one = vec![1.0; edges.len()];
            let goes = |k: usize| if matches!(ways[k], Way::Inside) { inside(k, &one).unwrap_or([0.0; 3]) } else { [0.0; 3] };
            let closes = |(e, [a, b]): (usize, &[u32; 2])| {
                let along = sub(self.pos(*b), self.pos(*a));
                let l = length(&along);
                let by = dot(&sub(&goes(e), &goes((e + 1) % n)), &along) / l;
                (by > 1e-9).then_some(l / by)
            };
            let shortest = || edges.iter().map(|[a, b]| distance(self.pos(*a), self.pos(*b))).fold(f64::INFINITY, f64::min);
            vec![edges.iter().enumerate().filter_map(closes).reduce(f64::min).unwrap_or_else(shortest); edges.len()]
        };
        let rail = |k: usize| match ways[k] {
            Way::Edge(q) => Rail { to: *self.pos(q), end: Some(q) },
            Way::None => here(k),
            Way::Inside => {
                let Some(way) = inside(k, &depth) else { return here(k) };
                let p = c.points[k];
                let Some((i, _)) = self.beside([p, c.points[(k + 1) % n]], left) else { return here(k) };
                let share = self.room(&self.of.all[self.of.of_tri[i as usize] as usize], p, &way);
                Rail { to: add_scaled(self.pos(p), &way, share), end: None }
            }
        };
        (0..n).map(rail).collect()
    }

    /// How much of the way from point p a face has room for: up to its outline, and no more than all of it.
    fn room(&self, f: &Face, p: u32, way: &Vec3) -> f64 {
        let axes = plane_axes(&f.plane.n);
        let flat = |d: &Vec3| axes.map(|e| dot(d, &e));
        let at = |q: u32| flat(&sub(self.pos(q), self.pos(p)));
        let w = flat(way);
        let mut most = 1.0;
        for l in &f.loops {
            for k in 0..l.len() {
                let (a, b) = (l[k], l[(k + 1) % l.len()]);
                if a == p || b == p {
                    continue;
                }
                let (a, b) = (at(a), at(b));
                let e = [b[0] - a[0], b[1] - a[1]];
                let by = cross2(&w, &e);
                let (t, u) = (cross2(&a, &e) / by, cross2(&a, &w) / by);
                if t > 0.0 && t < most && (-1e-9..=1.0 + 1e-9).contains(&u) {
                    most = t;
                }
            }
        }
        most
    }
}

/// The way from a corner to where one of its edges has gone in by `d` along `a`, and the other by `e` along `b`, both unit ways
/// square to their edges. Along a straight side it is the mean of the two; for a side there and back there is none.
fn corner_in(a: &Vec3, b: &Vec3, d: f64, e: f64) -> Vec3 {
    let c = dot(a, b);
    if c > 0.9999 {
        return scale(&add(a, b), (d + e) / 4.0);
    }
    if c < -0.9999 {
        return [0.0; 3];
    }
    let by = 1.0 - c * c;
    add(&scale(a, (d - c * e) / by), &scale(b, (e - c * d) / by))
}

/// Each edge's own depth, or that of the nearest edge along the chain that has one; the lesser of two as near.
fn nearest_known(known: &[Option<f64>], closed: bool) -> Vec<f64> {
    let n = known.len();
    let at = |k: usize, by: usize, on: bool| {
        let i = if on { k + by } else { k + n - by };
        // Counted from n on where it goes back, so a chain that ends has nothing past either end.
        let there = if on { i < n } else { i >= n };
        if closed || there { known[i % n] } else { None }
    };
    (0..n).map(|k| (0..n).find_map(|by| [at(k, by, true), at(k, by, false)].into_iter().flatten().reduce(f64::min)).unwrap_or(0.0)).collect()
}

/// Slides points or edges of a Hull or Mesh part along the edges and faces beside them.
#[derive(Clone)]
pub struct SlideElements {
    pub id: PartId,
    pub elements: MeshElements,
    pub opts: SlideOptions,
    pub state: Option<StateId>,
}

impl Op for SlideElements {
    fn label(&self) -> String {
        format!("Slide points of part {}", self.id)
    }

    fn on_net(&self) -> OnNet<'_> {
        OnNet::Tool(Tool::Slide { elements: &self.elements, o: &self.opts })
    }

    fn run<'a>(&'a self, before: &'a State, cx: &mut Cx) -> Result<Made<'a>, SohError> {
        let id = self.id;
        let what = format!("can't slide points of part {id}");
        // A body that keeps its lines (C).
        if let Some(made) = in_ship(self, self.id, before, cx, &what)? {
            return Ok(made);
        }
        let (faces, st) = editable_part_state(before.design(), id, self.state, &what)?;
        let r = slide_elements_faces(faces, &self.elements, &self.opts, &what)?;
        points_moved_state(before, id, st, &r, format!("slid {} of part {id}", plural(r.moved, "point", "points")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::extrude_edges::extrude_edges_as;
    use crate::build::hull::faces::tests::{joined, joined_box, tiles};
    use crate::build::hull::kernel::signed_volume;
    use crate::build::shapes::box_;
    use crate::geometry::relight::stale_normal_corners;
    use crate::model::testing::tells;

    const WHAT: &str = "test";

    fn ok<T>(r: Result<T, SohError>) -> T {
        r.unwrap_or_else(|e| panic!("{}", e.message))
    }

    fn edges(l: &[[Vec3; 2]]) -> MeshElements {
        MeshElements::Edges { edges: l.iter().map(|[a, b]| EdgeRef::AB { a: *a, b: *b }).collect() }
    }

    fn how(factor: f64) -> SlideOptions {
        SlideOptions { factor, side: Some([0.0, 0.0, 1.0]), even: false, flip: false, clamp: true, clip: vec![] }
    }

    /// The four sides of a box's top, x and y from 0 to 4, with the heights of its corners given.
    fn ring(z: [f64; 4]) -> [[Vec3; 2]; 4] {
        let p: [Vec3; 4] = [[0.0, 0.0, z[0]], [4.0, 0.0, z[1]], [4.0, 4.0, z[2]], [0.0, 4.0, z[3]]];
        std::array::from_fn(|k| [p[k], p[(k + 1) % 4]])
    }

    /// The heights the corners of `ring(z)` go to.
    fn heights(r: &MoveElementsFacesResult, z: [f64; 4]) -> [f64; 4] {
        ring(z).map(|[a, _]| r.moves.iter().find(|m| fuzzy_eq(&m.from, &a)).map_or(f64::NAN, |m| m.to[2]))
    }

    #[test]
    fn a_ring_round_a_box_slides_halfway_even_and_flipped() {
        // A box 4 by 4, with a slanted ring round it: from 3 feet up on one side to 5 on the other, of 8.
        let z = [3.0, 5.0, 5.0, 3.0];
        let m = belt(z);
        let sel = edges(&ring(z));
        for (o, to) in [
            (how(0.5), [5.5, 6.5, 6.5, 5.5]),
            (how(-0.5), [1.5, 2.5, 2.5, 1.5]),
            // As far from the top as the first, 2.5 feet; as far from the bottom, 5.5.
            (SlideOptions { even: true, ..how(0.5) }, [5.5; 4]),
            (SlideOptions { even: true, flip: true, ..how(0.5) }, [5.5; 4]),
        ] {
            let r = ok(slide_elements_faces(&m, &sel, &o, WHAT));
            assert!(r.merged == 0 && heights(&r, z).iter().zip(to).all(|(h, t)| (h - t).abs() < 1e-9), "{:?}, not {to:?}", heights(&r, z));
            assert!((signed_volume(&r.faces) - signed_volume(&m)).abs() < 1e-6);
            assert_eq!(ok(stale_normal_corners(&r.faces)), 0.0);
        }
        // To the end, and past it: it is clamped, and merges with the top.
        assert_eq!(ok(slide_elements_faces(&m, &sel, &how(1.5), WHAT)).merged, 4);
    }

    /// The sides of a box 4 by 4 by 8, each of two faces with the ring between them, and its top and bottom.
    fn belt(z: [f64; 4]) -> Arc<Mesh> {
        use crate::build::hull::kernel::{faces_from_corners, Corner, Poly};
        use crate::vec3::{newell, unit_recip};
        let poly = |ps: Vec<Vec3>| {
            let normal = unit_recip(&newell(&ps));
            Poly { corners: ps.iter().map(|p| Corner { pos: *p, uv: [p[0] + p[1], p[2]], normal, extra: vec![0] }).collect(), attr: vec![0] }
        };
        let (low, mid, top) = (ring([0.0; 4]), ring(z), ring([8.0; 4]));
        let wall = |a: [Vec3; 2], b: [Vec3; 2]| poly(vec![a[0], a[1], b[1], b[0]]);
        let mut polys: Vec<Poly> = (0..4).flat_map(|k| [wall(low[k], mid[k]), wall(mid[k], top[k])]).collect();
        polys.push(poly(top.iter().map(|e| e[0]).collect()));
        polys.push(poly(low.iter().rev().map(|e| e[0]).collect()));
        ok(faces_from_corners(&polys, WHAT))
    }

    #[test]
    fn inside_a_face_both_edges_keep_their_distance() {
        // The whole outline of a box's top: to its middle, or down the sides.
        let m = ok(box_(&[0.0; 3], &[4.0, 4.0, 4.0]));
        let r = ok(rails_of(&m, &edges(&ring([4.0; 4])), Some(&[0.0, 0.0, -1.0]), WHAT));
        for l in &r.rails {
            assert!(l[0].end.is_some() && l[0].to[2] == 0.0 && l[1].end.is_none() && distance(&l[1].to, &[2.0, 2.0, 4.0]) < 1e-9);
        }
        // Two sides of it: all go to the corner across, the one between them through the face.
        let r = ok(rails_of(&m, &edges(&ring([4.0; 4])[..2]), Some(&[0.0, 0.0, 1.0]), WHAT));
        let top: Vec<Rail> = r.rails.iter().map(|l| l[0]).collect();
        assert!(top.iter().all(|x| distance(&x.to, &[0.0, 4.0, 4.0]) < 1e-9) && top.iter().filter(|x| x.end.is_none()).count() == 1, "{top:?}");
    }

    #[test]
    fn a_point_slides_on_the_edge_that_runs_its_way_and_never_on_a_hidden_line() {
        // The front is two quads joined: (4, 0, 0) is a point on its lower side, and the line up from there is hidden.
        let m = joined_box();
        let r = ok(rails_of(&m, &MeshElements::Points { points: vec![[4.0, 0.0, 0.0]] }, None, WHAT));
        assert_eq!(r.rails[0].iter().map(|x| x.to[0]).fold([8.0f64, 0.0], |[l, h], x| [l.min(x), h.max(x)]), [0.0, 8.0]);
        assert_eq!(r.rails[0].len(), 2);
        let o = SlideOptions { side: Some([1.0, 0.0, 0.2]), ..how(0.25) };
        let to = |p: Vec3, o: &SlideOptions| ok(slide_elements_faces(&m, &MeshElements::Points { points: vec![p] }, o, WHAT)).moves[0].to;
        assert_eq!((to([4.0, 0.0, 0.0], &o), to([0.0; 3], &how(0.25))), ([5.0, 0.0, 0.0], [0.0, 0.0, 1.0]));
    }

    #[test]
    fn a_fork_and_an_edge_of_three_faces_are_refused_with_their_place() {
        let m = tiles(&[([0.0, 0.0], 1), ([1.0, 0.0], 1), ([0.0, 1.0], 1), ([1.0, 1.0], 1)]);
        let c = [1.0, 1.0, 0.0];
        let said = |m: &Arc<Mesh>, l: &[[Vec3; 2]]| rails_of(m, &edges(l), None, WHAT).err().map_or(String::new(), |e| e.message);
        let fork = said(&m, &[[c, [0.0, 1.0, 0.0]], [c, [2.0, 1.0, 0.0]], [c, [1.0, 2.0, 0.0]]]);
        assert!(tells(&fork, &[3.0]) && fork.contains(&point_text(&c)), "{fork}");
        let e = [c, [1.0, 2.0, 0.0]];
        let fin = ok(extrude_edges_as(&m, &edges(&[e]), &[0.0, 0.0, 1.0], WHAT, None)).faces;
        let on = said(&fin, &[e]);
        assert!(tells(&on, &[3.0]) && on.contains(&point_text(&[1.0, 1.5, 0.0])), "{on}");
        // A hidden line is no edge to slide.
        assert!(!said(&joined(&m, &[0, 1]), &[[c, [1.0, 0.0, 0.0]]]).is_empty());
    }
}
