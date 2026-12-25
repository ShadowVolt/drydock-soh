// SPDX-License-Identifier: MIT
//! Moving on a net: points turned, moved and resized, slid along their lines, merged, deleted, and edges drawn out.
//!
//! Each tool gets the body as it is in the ship and a `Pick`, and gives back a `Changed` (tools.rs says how the two meet). What goes one way on the side that was
//! picked goes the mirrored way on the other (`Pick::image`, by `Pick::across`), and what is its own mirror image stays on the plane.
//!
//! - **Points nobody moved keep their bits.** So do handles and inner points of lines and areas none of whose points moved.
//! - **An open net is allowed.** The note says that cuts, slices and plates need a closed one, as a form's does (build/hull/forms.rs).

use super::cubic::{fitted, handles, long, part, Cubic};
use super::curve::{at as spot, curve, cut, turned, way};
use super::draft::{can_be, let_go, Draft};
use super::net::{pair, way_by, Net, Pick, Picked};
use super::skin::skin;
use super::surface::Surface;
use super::ways::settle_new;
use super::went::{Changed, Piece};
use crate::build::hull::elements::MeshElements;
use crate::build::hull::falloff::{distances, weight, Partly};
use crate::build::hull::frames::point_text;
use crate::build::hull::kernel::{snap_text, SNAP_FT};
use crate::build::hull::merge::{none_closer_text, MergeAt};
use crate::build::hull::move_elements::MoveOptions;
use crate::build::hull::select::EdgeRef;
use crate::build::hull::slide::{rails_of, shares, SlideKind, SlideOptions};
use crate::build::hull::symmetry::Symmetry;
use crate::build::hull::welded_view::welded_view;
use crate::build::shapes::{mesh, MIN_EDGE_FT};
use crate::companion::body::BodyDrawing;
use crate::format::errors::SohError;
use crate::geometry::normals::Welder;
use crate::given::plural;
use crate::model::mat4::{apply_point, Mat4};
use crate::vec3::{add, add_scaled, distance, dot, length, lerp, mid, scale, sub, unit_recip_or_zero as unit, Vec3};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// cos 40°: what turns more is a corner to the eye.
const COS_CORNER: f64 = 0.766_044_443_118_978;

fn no<T>(why: String) -> Result<T, SohError> {
    Err(SohError::new(why))
}

fn points_text(n: usize) -> String {
    plural(n as f64, "point", "points")
}

/// The points of a pick, each once, in the order they were picked.
fn points_of(net: &Net, x: &Picked) -> Vec<u32> {
    let mut seen = HashSet::new();
    let ends = x.lines.iter().filter_map(|l| net.line_by(*l)).flat_map(|l| l.ends);
    let rings = x.areas.iter().filter_map(|a| net.area(*a)).flat_map(|a| a.ring.iter().copied());
    x.points.iter().copied().chain(ends).chain(rings).filter(|p| seen.insert(*p)).collect()
}

// ------------------------------------------------------------------ both sides

/// The two sides of a body that is kept alike: what was asked for holds on the picked side, its mirror image on the other.
struct Sides {
    m: Mat4,
    k: usize,
    at: f64,
    /// Which way from the plane the picked side lies.
    own: f64,
}

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Own,
    Other,
    Plane,
}

impl Sides {
    fn of(net: &Net, pick: &Pick) -> Option<Sides> {
        let m = pick.across?;
        let k = (0..3).find(|k| m[5 * k] < 0.0)?;
        let at = m[4 * k + 3] / 2.0;
        let far: f64 = points_of(net, &pick.own).iter().map(|p| net.at(*p)[k] - at).sum();
        Some(Sides { m, k, at, own: if far < 0.0 { -1.0 } else { 1.0 } })
    }

    fn side(&self, p: &Vec3) -> Side {
        let off = p[self.k] - self.at;
        if off.abs() <= SNAP_FT {
            Side::Plane
        } else if off * self.own > 0.0 {
            Side::Own
        } else {
            Side::Other
        }
    }
}

fn side_of(sides: &Option<Sides>, p: &Vec3) -> Side {
    sides.as_ref().map_or(Side::Own, |s| s.side(p))
}

/// `f` of a place on the picked side; its mirror image on the other. On the plane `f`, and back onto the plane.
fn both(sides: &Option<Sides>, side: Side, p: &Vec3, f: &dyn Fn(&Vec3) -> Vec3) -> Vec3 {
    match (sides, side) {
        (Some(s), Side::Other) => apply_point(&s.m, &f(&apply_point(&s.m, p))),
        (Some(s), Side::Plane) => {
            let mut q = f(p);
            q[s.k] = p[s.k];
            q
        }
        _ => f(p),
    }
}

/// The same for a way that is the same everywhere.
fn both_ways(sides: &Option<Sides>, side: Side, d: &Vec3) -> Vec3 {
    match (sides, side) {
        (Some(s), Side::Other) => way_by(&s.m, d),
        (Some(s), Side::Plane) => std::array::from_fn(|k| if k == s.k { 0.0 } else { d[k] }),
        _ => *d,
    }
}

fn clipped(was: &Vec3, mut to: Vec3, clip: &[Symmetry]) -> Vec3 {
    for s in clip.iter().filter(|s| (was[s.k] - s.at).abs() <= SNAP_FT) {
        to[s.k] = s.at;
    }
    to
}

// ------------------------------------------------------------------ move

/// The picked points under `by`, with the points round them by a falloff, and the planes that hold points on them. Handles set by hand turn and scale with their ends.
/// A point that lands on another is merged into it, and told. `o.uv` says nothing here: the texture stays on its area.
pub fn moved(b: &BodyDrawing, pick: &Pick, by: &Mat4, o: &MoveOptions) -> Result<Changed, SohError> {
    let net = Net::of(b)?;
    let named = points_of(&net, &pick.all());
    if named.is_empty() {
        return no("select the points, edges or faces to move".to_owned());
    }
    let sides = Sides::of(&net, pick);
    let mut shares: BTreeMap<u32, f64> = named.iter().map(|p| (*p, 1.0)).collect();
    if let Some(f) = o.falloff.as_ref().filter(|f| f.reach > 0.0) {
        for (p, far) in reached(&net, &named, &sides, f.connected)? {
            let w = weight(f, far);
            if w > 0.0 {
                shares.entry(p).or_insert(w);
            }
        }
    }
    let partly = Partly::of(by);
    let mut draft = Draft::of(b);
    // A line that a tool held goes by the rules again, unless both its ends go the same way and take its curve along.
    let_go(&mut draft.to, |l| {
        let [p, q] = l.ends.map(|p| (shares.get(&p).copied().unwrap_or(0.0), side_of(&sides, &net.at(p))));
        p.0 + q.0 > 0.0 && (p != q || p.0 < 1.0)
    });
    let turns = (0..3).any(|r| (0..3).any(|c| by[4 * r + c] != if r == c { 1.0 } else { 0.0 }));
    if turns {
        // What a way from `p` becomes when `p` goes along by its share.
        let turned = |p: &Vec3, side: Side, w: f64, d: &Vec3| {
            let f = |q: &Vec3| partly.place(q, w);
            // A place on the plane is moved as those on the side that the way leads to.
            let side = if side == Side::Plane { side_of(&sides, &add(p, &scale(d, 1.0 + SNAP_FT * 2.0 / length(d)))) } else { side };
            let go = |q: &Vec3| if side == Side::Plane { f(q) } else { both(&sides, side, q, &f) };
            let mut out = sub(&go(&add(p, d)), &go(p));
            if let (Side::Plane, Some(s)) = (side, &sides) {
                out[s.k] = d[s.k];
            }
            out
        };
        for l in &mut draft.to.lines {
            let ends = l.ends;
            if let Some(h) = &mut l.handles {
                for (d, p) in h.iter_mut().zip(ends) {
                    if let Some(w) = shares.get(&p).filter(|_| *d != [0.0; 3]) {
                        let at = net.at(p);
                        *d = turned(&at, side_of(&sides, &at), *w, d);
                    }
                }
            }
        }
        for a in &mut draft.to.areas {
            let corners = if a.inner.is_some() { net.corners(a.id) } else { vec![] };
            if let Some(inner) = &mut a.inner {
                for (d, p) in inner.iter_mut().zip(corners) {
                    if let Some(w) = shares.get(&p).filter(|_| *d != [0.0; 3]) {
                        let at = net.at(p);
                        *d = turned(&at, side_of(&sides, &at), *w, d);
                    }
                }
            }
        }
    }
    let goes = |(p, w): (&u32, &f64)| {
        let at = net.at(*p);
        (*p, clipped(&at, both(&sides, side_of(&sides, &at), &at, &|q| partly.place(q, *w)), &o.clip))
    };
    let to: BTreeMap<u32, Vec3> = shares.iter().map(goes).collect();
    let mut note = format!("moved {}", points_text(named.len()));
    if to.len() > named.len() {
        note += &format!(", and {} around by a share", points_text(to.len() - named.len()));
    }
    put(&net, draft, &to, note)
}

/// How far every other point is from the picked ones, those on its own side of the plane: straight, or over the skin.
fn reached(net: &Net, named: &[u32], sides: &Option<Sides>, connected: bool) -> Result<Vec<(u32, f64)>, SohError> {
    let mut out = vec![];
    // The skin's own points, for a way over it: as today, by its faces.
    let faces = if connected { Some(skin(net.body)?.faces) } else { None };
    for side in [Side::Own, Side::Other] {
        let from: Vec<Vec3> = named.iter().map(|p| net.at(*p)).filter(|p| [side, Side::Plane].contains(&side_of(sides, p))).collect();
        let mine = |p: &Vec3| match side_of(sides, p) {
            Side::Plane => side == Side::Own,
            s => s == side,
        };
        let others: Vec<u32> = net.body.points.iter().filter(|p| mine(&p.at)).map(|p| p.id).collect();
        if from.is_empty() || others.is_empty() {
            continue;
        }
        let Some(faces) = &faces else {
            out.extend(others.iter().map(|p| (*p, from.iter().map(|q| distance(&net.at(*p), q)).fold(f64::INFINITY, f64::min))));
            continue;
        };
        let far = distances(faces, &MeshElements::Points { points: from }, true, "the falloff")?;
        let mut at = Welder::new();
        welded_view(faces).m.pos.iter().for_each(|p| {
            at.id(p);
        });
        out.extend(others.iter().filter_map(|p| Some((*p, *far.get(at.find(&net.at(*p))? as usize)?))));
    }
    Ok(out)
}

/// The body with points put where `to` says. One that lands on another goes into it, one that didn't move before one that did.
fn put(net: &Net, mut draft: Draft, to: &BTreeMap<u32, Vec3>, note: String) -> Result<Changed, SohError> {
    let mut at = Welder::new();
    let mut kept: Vec<u32> = vec![];
    let mut groups: BTreeMap<u32, Group> = BTreeMap::new();
    let still = net.body.points.iter().filter(|p| !to.contains_key(&p.id)).map(|p| (p.id, p.at));
    for (id, p) in still.chain(net.body.points.iter().filter_map(|p| Some((p.id, *to.get(&p.id)?)))) {
        if !p.iter().all(|x| x.is_finite()) {
            return no("a point would go out of all bounds".to_owned());
        }
        let k = at.id(&p) as usize;
        if k == kept.len() {
            kept.push(id);
        } else {
            let place = to.get(&kept[k]).copied().unwrap_or_else(|| net.at(kept[k]));
            groups.entry(kept[k]).or_insert_with(|| Group { ids: vec![kept[k]], to: place }).ids.push(id);
        }
    }
    draft.to.points.iter_mut().for_each(|p| if let Some(q) = to.get(&p.id) { p.at = *q });
    draft.notes.push(note);
    if groups.is_empty() {
        return Ok(draft.done());
    }
    let merged: usize = groups.values().map(|g| g.ids.len() - 1).sum();
    draft.notes.push(if merged == 1 { "1 point landed on another and was merged".to_owned() } else { format!("{merged} points landed on others and were merged") });
    joined(net, draft, &groups.into_values().collect::<Vec<_>>(), &to.keys().copied().collect::<Vec<_>>())
}

// ------------------------------------------------------------------ slide

/// The picked points along their lines, which are curves.
///
/// The rails are those of a plain part's slide, on the net as a coarse mesh of its points and rings (hull/slide.rs `rails_of`), so the page's own reckoning and this one choose
/// alike. A rail to another point is the line's curve, and a share of it one of its length.
pub fn slid(b: &BodyDrawing, pick: &Pick, o: &SlideOptions) -> Result<Changed, SohError> {
    const WHAT: &str = "slide";
    let bare = |e: SohError| SohError { message: e.message.strip_prefix("slide: ").map_or(e.message.clone(), str::to_owned), ..e };
    let net = Net::of(b)?;
    let all = pick.all();
    if all.points.is_empty() && all.lines.is_empty() {
        return no(if all.areas.is_empty() { "select the points or edges to slide" } else { "this slides points and edges; select the faces' edges" }.to_owned());
    }
    let places: Vec<Vec3> = b.points.iter().map(|p| p.at).collect();
    let number: HashMap<u32, u32> = b.points.iter().enumerate().map(|(i, p)| (p.id, i as u32)).collect();
    let rings: Vec<Vec<u32>> = b.areas.iter().map(|a| a.ring.iter().map(|p| number[p]).collect()).collect();
    let coarse = mesh(&places, &rings)?;
    let bits = |p: &Vec3| p.map(|x| (x + 0.0).to_bits());
    let ids: HashMap<[u64; 3], u32> = b.points.iter().map(|p| (bits(&p.at), p.id)).collect();
    let pos = &welded_view(&coarse).m.pos;
    let id = |w: u32| pos.get(w as usize).and_then(|p| ids.get(&bits(p))).copied();

    let sides = Sides::of(&net, pick);
    // What is asked for on one side goes the mirrored way on the other. A chain of lines that goes over the plane is one chain, and goes by its picked side.
    let (mine, other) = if all.lines.is_empty() { (picked_points(&pick.own, &pick.middle), pick.image.clone()) } else { chains(&net, pick) };
    let mut to: BTreeMap<u32, Vec3> = BTreeMap::new();
    let mut shapes: Vec<(u32, Cubic)> = vec![];
    for (x, side) in [(mine, Side::Own), (other, Side::Other)] {
        if x.is_empty() {
            continue;
        }
        let sel = if x.lines.is_empty() {
            MeshElements::Points { points: x.points.iter().map(|p| net.at(*p)).collect() }
        } else {
            MeshElements::Edges { edges: x.lines.iter().filter_map(|l| net.line_by(*l)).map(|l| EdgeRef::AB { a: net.at(l.ends[0]), b: net.at(l.ends[1]) }).collect() }
        };
        let o = SlideOptions { side: o.side.map(|d| both_ways(&sides, side, &d)), ..o.clone() };
        let r = rails_of(&coarse, &sel, o.side.as_ref(), WHAT).map_err(bare)?;
        // The line that a rail is, from the point that slides on it.
        let line = |p: u32, end: Option<u32>| net.line(p, end.and_then(id)?).map(|l| (l.id, curve(&net, l.id, p)));
        let far = |k: usize, rail: &crate::build::hull::slide::Rail| id(r.points[k]).and_then(|p| line(p, rail.end)).map_or_else(|| distance(&pos[r.points[k] as usize], &rail.to), |c| long(&c.1));
        for (k, (rail, share)) in shares(&r, pos, &o, &far).into_iter().enumerate() {
            let (Some(p), Some(rail)) = (id(r.points[k]), rail.map(|i| r.rails[k][i])) else { continue };
            let at = net.at(p);
            let place = match line(p, rail.end) {
                Some((l, c)) => {
                    let t = by_length(&c, share);
                    if (0.0..=1.0).contains(&t) {
                        shapes.extend(slid_lines(&net, p, l, &c, t));
                        if t == 1.0 { c[3] } else { spot(&c, t) }
                    } else {
                        // Past an end, straight on.
                        let end = t.clamp(0.0, 1.0);
                        add_scaled(&spot(&c, end), &unit(&way(&c, end)), (t - end) * long(&c))
                    }
                }
                None => on_skin(&net, p, &lerp(&at, &rail.to, share))?,
            };
            let mut place = clipped(&at, place, &o.clip);
            if let (Some(s), Side::Plane) = (&sides, side_of(&sides, &at)) {
                place[s.k] = at[s.k];
            }
            to.insert(p, place);
        }
        debug_assert!(r.kind == SlideKind::Points || r.rails.iter().all(|l| l.len() == 2));
    }
    let mut draft = Draft::of(b);
    // A line of which both ends slide has no part of a curve to take.
    for (l, c) in shapes {
        let one = net.line_by(l).is_some_and(|l| l.ends.iter().filter(|p| to.contains_key(p)).count() == 1);
        if one {
            draft.change_line(l, |x| (x.held, x.handles) = (!x.has_own(), Some(handles(&c))));
        }
    }
    let note = format!("slid {}", points_text(to.len()));
    put(&net, draft, &to, note)
}

fn picked_points(a: &Picked, b: &Picked) -> Picked {
    Picked { points: a.points.iter().chain(&b.points).copied().collect(), ..Picked::default() }
}

/// The picked lines in chains: those with a line of the picked side or of the middle in them, and those of the other side alone.
fn chains(net: &Net, pick: &Pick) -> (Picked, Picked) {
    let first: Vec<u32> = pick.own.lines.iter().chain(&pick.middle.lines).copied().collect();
    let mut with: HashSet<u32> = first.iter().filter_map(|l| net.line_by(*l)).flat_map(|l| l.ends).collect();
    let (mut mine, mut rest) = (first, pick.image.lines.clone());
    loop {
        let (more, left): (Vec<u32>, Vec<u32>) = rest.into_iter().partition(|l| net.line_by(*l).is_some_and(|l| l.ends.iter().any(|p| with.contains(p))));
        rest = left;
        if more.is_empty() {
            break;
        }
        with.extend(more.iter().filter_map(|l| net.line_by(*l)).flat_map(|l| l.ends));
        mine.extend(more);
    }
    let lines = |lines: Vec<u32>| Picked { lines, ..Picked::default() };
    (lines(mine), lines(rest))
}

/// The share of the way of a curve that a share of its length is.
fn by_length(c: &Cubic, share: f64) -> f64 {
    const STEPS: u32 = 64;
    if !(share > 0.0 && share < 1.0) {
        return share;
    }
    let all: Vec<f64> = (0..STEPS).map(|k| distance(&spot(c, f64::from(k) / f64::from(STEPS)), &spot(c, f64::from(k + 1) / f64::from(STEPS)))).collect();
    let mut left = share * all.iter().sum::<f64>();
    for (k, l) in all.iter().enumerate() {
        if left <= *l {
            return (k as f64 + left / l) / f64::from(STEPS);
        }
        left -= l;
    }
    1.0
}

/// The two lines at a point that slides along one of them, where either was held by handles: each keeps to the curve that both were.
fn slid_lines(net: &Net, p: u32, line: u32, c: &Cubic, t: f64) -> Vec<(u32, Cubic)> {
    let before = net.runs_on(line, p);
    let held = |l: u32| net.line_by(l).is_some_and(|l| l.handles.is_some());
    if t <= 0.0 || t >= 1.0 || !(held(line) || before.is_some_and(held)) {
        return vec![];
    }
    // In the line's own direction.
    let own = |l: u32, c: Cubic, from: u32| if net.line_by(l).is_some_and(|l| l.ends[0] == from) { (l, c) } else { (l, turned(c)) };
    let mut out = vec![own(line, part(c, t, 1.0), p)];
    if let Some(b) = before {
        let back = curve(net, b, p);
        let gone = cut(c, t)[0];
        let (x, y) = (long(&back), long(&gone));
        const N: u32 = 8;
        let steps = |c: Cubic, from: f64, by: f64| (0..=N).map(move |k| f64::from(k) / f64::from(N)).map(move |s| ((from + by * s) / (x + y), spot(&c, s)));
        let places: Vec<(f64, Vec3)> = steps(turned(back), 0.0, x).chain(steps(gone, x, y)).collect();
        let whole = fitted(&back[3], &gone[3], &places);
        out.push(own(b, turned(whole), p));
    }
    out
}

/// The nearest place on the areas at a point.
fn on_skin(net: &Net, p: u32, at: &Vec3) -> Result<Vec3, SohError> {
    let mut best: Option<(f64, Vec3)> = None;
    for a in net.areas_at(p) {
        let s = Surface::of(net, a)?;
        let q = s.at(s.found(at));
        let far = distance(&q, at);
        if best.is_none_or(|b| far < b.0) {
            best = Some((far, q));
        }
    }
    Ok(best.map_or(*at, |b| if b.0 < 1e-9 { *at } else { b.1 }))
}

// ------------------------------------------------------------------ merge

/// Points that become one: the first keeps its number.
struct Group {
    ids: Vec<u32>,
    to: Vec3,
}

/// The picked points made one, on each side by itself. `First` and `Last` go by the order they were picked in. Lines and areas of no length go.
pub fn merged(b: &BodyDrawing, pick: &Pick, at: MergeAt) -> Result<Changed, SohError> {
    let net = Net::of(b)?;
    let nothing = || no("there is nothing to merge: name at least two points".to_owned());
    if matches!(at, MergeAt::First | MergeAt::Last) && pick.all().points.is_empty() {
        return no("first and last go by the order in which points were selected; select points".to_owned());
    }
    let sides = Sides::of(&net, pick);
    let of = |x: &Picked| points_of(&net, x);
    let on_plane = |mut p: Vec3| {
        if let Some(s) = &sides {
            p[s.k] = s.at;
        }
        p
    };
    let mean = |l: &[u32]| scale(&l.iter().fold([0.0; 3], |s, p| add(&s, &net.at(*p))), 1.0 / l.len() as f64);
    let mut groups: Vec<Group> = vec![];
    if at == MergeAt::Collapse {
        // Every run of picked points with lines between them, across the plane too.
        let all = of(&pick.all());
        let mut left: BTreeSet<u32> = all.iter().copied().collect();
        for p in all {
            if !left.remove(&p) {
                continue;
            }
            let (mut ids, mut k) = (vec![p], 0);
            while k < ids.len() {
                for q in net.lines_at(ids[k]).iter().filter_map(|l| net.line_by(*l)).flat_map(|l| l.ends) {
                    if left.remove(&q) {
                        ids.push(q);
                    }
                }
                k += 1;
            }
            if ids.len() > 1 {
                let to = mean(&ids);
                let over = sides.as_ref().is_some_and(|s| ids.iter().any(|p| s.side(&net.at(*p)) != Side::Own) && ids.iter().any(|p| s.side(&net.at(*p)) != Side::Other));
                groups.push(Group { to: if over { on_plane(to) } else { to }, ids });
            }
        }
    } else {
        let middle = of(&pick.middle);
        let sets = if middle.is_empty() { vec![of(&pick.own), of(&pick.image)] } else { vec![middle.iter().copied().chain(of(&pick.own)).chain(of(&pick.image)).collect()] };
        for mut ids in sets {
            let mut seen = HashSet::new();
            ids.retain(|p| seen.insert(*p));
            if ids.len() < 2 {
                continue;
            }
            // With points on the plane among them the one point lies there, so it is one of those.
            let of_those = if middle.is_empty() { ids.len() } else { middle.len().min(ids.len()) };
            let keep = if at == MergeAt::Last { of_those - 1 } else { 0 };
            let to = match at {
                MergeAt::Centre if middle.is_empty() => mean(&ids),
                MergeAt::Centre => on_plane(mean(&ids)),
                _ => net.at(ids[keep]),
            };
            ids.swap(0, keep);
            groups.push(Group { ids, to });
        }
    }
    if groups.is_empty() {
        return nothing();
    }
    merged_all(&net, groups)
}

/// The points nearer to each other than `distance_ft` made one, all of them or those picked. The body as it was, with a note, where none are.
pub fn merged_near(b: &BodyDrawing, pick: Option<&Pick>, distance_ft: f64) -> Result<Changed, SohError> {
    let net = Net::of(b)?;
    let every = Pick { own: Picked { points: b.points.iter().map(|p| p.id).collect(), ..Picked::default() }, ..Pick::default() };
    let pick = pick.unwrap_or(&every);
    let sides = Sides::of(&net, pick);
    let in_order = |mut l: Vec<u32>| {
        l.sort_unstable();
        l
    };
    let (own, image) = (points_of(&net, &pick.own), points_of(&net, &pick.image));
    // What lies on the other side, both ways, by where it is.
    let flipped = |p: u32| sides.as_ref().and_then(|s| {
        let to = apply_point(&s.m, &net.at(p));
        own.iter().chain(&image).copied().filter(|q| *q != p).map(|q| (distance(&net.at(q), &to), q)).filter(|x| x.0 <= SNAP_FT).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1)
    });
    let other = |p: u32| sides.as_ref().is_some_and(|s| s.side(&net.at(p)) == Side::Other);
    // Each point in order takes in the later ones that near, as a merge of a plain part's does, so clusters don't chain. Those on the plane come first, then the picked side:
    // what they do is done on the other side as well.
    let first = in_order(points_of(&net, &pick.middle)).into_iter().chain(in_order(own.clone())).chain(in_order(image.clone()));
    let order: Vec<u32> = first.collect::<Vec<_>>();
    let mut taken: HashSet<u32> = HashSet::new();
    let mut groups: Vec<Group> = vec![];
    for (k, p) in order.iter().enumerate() {
        if taken.contains(p) {
            continue;
        }
        let at = net.at(*p);
        let mut ids: Vec<u32> = std::iter::once(*p).chain(order[k + 1..].iter().copied().filter(|q| !taken.contains(q) && distance(&net.at(*q), &at) < distance_ft)).collect();
        if ids.len() < 2 {
            continue;
        }
        let twins: Vec<u32> = ids.iter().filter_map(|q| flipped(*q)).filter(|q| !taken.contains(q)).collect();
        let across = side_of(&sides, &at) == Side::Plane || ids.iter().any(|q| other(*q)) != ids.iter().all(|q| other(*q));
        if across {
            // It takes in points of both sides: all of them, and it lies on the plane.
            for q in twins {
                if !ids.contains(&q) {
                    ids.push(q);
                }
            }
            let to = sides.as_ref().map_or(at, |s| std::array::from_fn(|i| if i == s.k { s.at } else { at[i] }));
            taken.extend(&ids);
            groups.push(Group { ids, to });
            continue;
        }
        taken.extend(&ids);
        groups.push(Group { ids, to: at });
        if twins.len() > 1 {
            taken.extend(&twins);
            groups.push(Group { to: net.at(twins[0]), ids: twins });
        }
    }
    if groups.is_empty() {
        return Ok(Changed::plain(b.clone(), vec![none_closer_text(distance_ft)]));
    }
    merged_all(&net, groups)
}

fn merged_all(net: &Net, groups: Vec<Group>) -> Result<Changed, SohError> {
    let gone: HashSet<u32> = groups.iter().flat_map(|g| g.ids.iter().copied()).collect();
    for g in &groups {
        if let Some(p) = net.body.points.iter().find(|p| !gone.contains(&p.id) && distance(&p.at, &g.to) < MIN_EDGE_FT) {
            return no(format!("the merged point would land on another point at {}; include it in the merge or select other points", point_text(&p.at)));
        }
    }
    let mut draft = Draft::of(net.body);
    draft.notes.push(format!("merged {} into {}", points_text(groups.iter().map(|g| g.ids.len()).sum()), groups.len()));
    joined(net, draft, &groups, &[])
}

/// The body with the points of each group made one. Lines and areas that have no length then go, of two areas that come to lie on each other one, and both where they face
/// opposite ways. `moved`: the points that a move put elsewhere, whose lines go by the rules.
fn joined(net: &Net, mut draft: Draft, groups: &[Group], moved: &[u32]) -> Result<Changed, SohError> {
    let mut into: HashMap<u32, u32> = HashMap::new();
    let pulled: HashSet<u32> = groups.iter().flat_map(|g| g.ids.iter().copied().filter(|p| net.at(*p) != g.to)).collect();
    let_go(&mut draft.to, |l| l.ends.iter().any(|p| pulled.contains(p)));
    for g in groups {
        draft.change_point(g.ids[0], |p| p.at = g.to);
        into.extend(g.ids[1..].iter().map(|p| (*p, g.ids[0])));
    }
    let to = |p: u32| into.get(&p).copied().unwrap_or(p);
    draft.to.points.retain(|p| !into.contains_key(&p.id));
    // Lines: of two between the same points one, hard if either was, held if either was.
    let mut lines: Vec<crate::companion::body::BodyLine> = vec![];
    let mut there: HashMap<[u32; 2], usize> = HashMap::new();
    for mut l in std::mem::take(&mut draft.to.lines) {
        l.ends = l.ends.map(to);
        if l.ends[0] == l.ends[1] {
            continue;
        }
        match there.get(&pair(l.ends[0], l.ends[1])) {
            Some(i) => {
                let first = &mut lines[*i];
                first.hard |= l.hard;
                first.straight &= l.straight;
            }
            None => {
                there.insert(pair(l.ends[0], l.ends[1]), lines.len());
                lines.push(l);
            }
        }
    }
    draft.to.lines = lines;
    // Areas: a ring that comes to a point twice falls into two there.
    let mut parted: Vec<(u32, Vec<Vec<u32>>)> = vec![];
    let mut other: HashSet<u32> = HashSet::new();
    for a in &mut draft.to.areas {
        let ring: Vec<u32> = a.ring.iter().map(|p| to(*p)).collect();
        if ring == a.ring {
            continue;
        }
        other.insert(a.id);
        let mut rings = loops(&ring);
        if rings.len() == 1 {
            if rings[0].len() != a.ring.len() {
                a.inner = None;
            }
            a.ring = rings.remove(0);
        } else {
            parted.push((a.id, rings));
        }
    }
    for (id, rings) in parted {
        let old = Surface::of(net, id)?;
        let place = |p: u32| old.named(old.found(&net.at(p)));
        let pieces = rings.iter().map(|r| Piece { new: draft.area(r, None), from: r.iter().map(|p| place(*p)).collect() }).collect();
        draft.parted(id, pieces);
    }
    // Areas on the same points.
    let mut same: BTreeMap<Vec<u32>, Vec<(u32, Vec<u32>)>> = BTreeMap::new();
    for a in &draft.to.areas {
        let low = a.ring.iter().enumerate().min_by_key(|x| x.1).map_or(0, |x| x.0);
        let ring: Vec<u32> = (0..a.ring.len()).map(|k| a.ring[(low + k) % a.ring.len()]).collect();
        let mut key = ring.clone();
        key.sort_unstable();
        same.entry(key).or_default().push((a.id, ring));
    }
    for l in same.values().filter(|l| l.len() > 1 && l.iter().any(|x| other.contains(&x.0) || net.area(x.0).is_none())) {
        let first = &l[0].1;
        let back: Vec<u32> = std::iter::once(first[0]).chain(first[1..].iter().rev().copied()).collect();
        let keep = if l.iter().any(|x| x.1 == back) { None } else { l.iter().find(|x| !other.contains(&x.0)).or(l.first()).map(|x| x.0) };
        for (id, ring) in l {
            if Some(*id) != keep && (ring == first || *ring == back) {
                draft.parted(*id, vec![]);
            }
        }
    }
    // What a ring fell into and then went again was never one of the body's.
    let left: HashSet<u32> = draft.to.areas.iter().map(|a| a.id).collect();
    draft.went.areas.retain(|a, _| net.area(*a).is_some());
    draft.went.areas.values_mut().for_each(|l| l.retain(|x| left.contains(&x.new)));
    draft.swept();
    can_be(&draft.to).map_err(|e| SohError { message: e.message.replace("that would leave no faces", "merging these points would leave no faces"), ..e })?;
    let free: Vec<u32> = groups.iter().map(|g| g.ids[0]).chain(moved.iter().copied()).collect();
    draft.held(net, &free)
}

/// A ring without points in a row that are one, and parted where it comes to a point again. Rings of two points are none.
fn loops(ring: &[u32]) -> Vec<Vec<u32>> {
    let mut out = vec![];
    let mut now: Vec<u32> = vec![];
    for p in ring {
        if let Some(k) = now.iter().position(|q| q == p) {
            let own = now.split_off(k);
            if own.len() > 2 {
                out.push(own);
            }
        }
        now.push(*p);
    }
    if now.len() > 2 {
        out.push(now);
    }
    out
}

// ------------------------------------------------------------------ delete, and lines drawn out

/// The first place where a body is open, if it is.
fn open_at(net: &Net) -> Option<Vec3> {
    let l = net.body.lines.iter().find(|l| net.beside(l.id).len() < 2)?;
    Some(mid(&net.at(l.ends[0]), &net.at(l.ends[1])))
}

/// The note for a body that is open now.
fn open_note(x: Changed) -> Result<Changed, SohError> {
    let at = open_at(&Net::of(&x.to)?);
    let mut notes = x.notes;
    if let Some(at) = at {
        notes.push(format!("the body is open at {}: cuts, slices and plates need a closed one", point_text(&at)));
    }
    Ok(Changed { notes, ..x })
}

/// The picked areas gone, and those at picked lines and points.
pub fn deleted(b: &BodyDrawing, pick: &Pick) -> Result<Changed, SohError> {
    let net = Net::of(b)?;
    let all = pick.all();
    let at_points = all.points.iter().flat_map(|p| net.areas_at(*p));
    let gone: BTreeSet<u32> = at_points.chain(all.lines.iter().flat_map(|l| net.beside(*l).iter().copied())).chain(all.areas.iter().copied()).collect();
    if gone.is_empty() {
        return no("select the points, edges or faces to delete".to_owned());
    }
    if gone.len() == b.areas.len() {
        return no("that would delete every face; delete the part instead".to_owned());
    }
    let mut draft = Draft::of(b);
    gone.iter().for_each(|a| draft.parted(*a, vec![]));
    draft.swept();
    let rim: BTreeSet<u32> = gone.iter().filter_map(|a| net.area(*a)).flat_map(|a| a.ring.iter().copied()).collect();
    corners_marked(&net, &mut draft.to, &rim.into_iter().collect::<Vec<_>>(), &HashSet::new())?;
    draft.notes.push(format!("deleted {}", plural(gone.len() as f64, "face", "faces")));
    open_note(draft.held(&net, &[])?)
}

/// An area drawn out from each picked line of an open rim, by `offset`. A line with an area on both sides is refused in words, as three areas can't meet at one.
pub fn extruded(b: &BodyDrawing, pick: &Pick, offset: &Vec3) -> Result<Changed, SohError> {
    let net = Net::of(b)?;
    let all = pick.all();
    if !all.areas.is_empty() {
        return no("this extrudes edges and points; faces move out with Push-pull, so select their edges here".to_owned());
    }
    let middle = |l: u32| net.line_by(l).map_or([f64::NAN; 3], |x| spot(&curve(&net, l, x.ends[0]), 0.5));
    let mut lines = all.lines.clone();
    if lines.is_empty() {
        // The rim between picked points.
        let picked: HashSet<u32> = all.points.iter().copied().collect();
        let between: Vec<u32> = b.lines.iter().filter(|l| l.ends.iter().all(|p| picked.contains(p))).map(|l| l.id).collect();
        if between.is_empty() {
            return no("no edge runs between the selected points; select both ends of each edge to extrude".to_owned());
        }
        lines = between.iter().copied().filter(|l| net.beside(*l).len() == 1).collect();
        if lines.is_empty() {
            lines = between;
        }
    }
    if let Some(l) = lines.iter().find(|l| net.beside(**l).len() != 1) {
        return no(format!("the edge at {} has a face on both sides, and a third can't meet them there; select an edge on an open rim, or pull a face out with Push-pull", point_text(&middle(*l))));
    }
    let sides = Sides::of(&net, pick);
    let goes = |p: u32| add(&net.at(p), &both_ways(&sides, side_of(&sides, &net.at(p)), offset));
    let mut draft = Draft::of(b);
    let mut out: BTreeMap<u32, u32> = BTreeMap::new();
    let mut new_lines: Vec<u32> = vec![];
    let mut copies: HashSet<u32> = HashSet::new();
    for l in &lines {
        let (Some(line), [beside]) = (net.line_by(*l), net.beside(*l)) else { continue };
        let [a, c] = line.ends.map(|p| net.at(p));
        // Of the way both ends go, what is square to the line.
        let e = sub(&c, &a);
        let by = scale(&add(&sub(&goes(line.ends[0]), &a), &sub(&goes(line.ends[1]), &c)), 0.5);
        let square = length(&sub(&by, &scale(&e, dot(&by, &e) / dot(&e, &e))));
        if square.is_nan() || square < SNAP_FT {
            return no(format!("the offset {} runs along the edge at {}, so its face would have no size; move it at least {} off the edge", point_text(offset), point_text(&middle(*l)), snap_text()));
        }
        for p in line.ends {
            if !out.contains_key(&p) {
                let at = goes(p);
                // One that lands on a point of the body is that point.
                let there = draft.to.points.iter().find(|q| distance(&q.at, &at) < MIN_EDGE_FT).map(|q| q.id);
                let new = there.unwrap_or_else(|| draft.point(at));
                let corner = net.point(p).is_some_and(|p| p.corner);
                draft.change_point(new, |q| q.corner |= corner);
                out.insert(p, new);
            }
        }
        // The other way along the line than the area that is there.
        let [p, q] = if net.goes_along(*beside, *l) { line.ends } else { [line.ends[1], line.ends[0]] };
        let ring = loops(&[q, p, out[&p], out[&q]]);
        for r in &ring {
            draft.area(r, Some(*beside));
        }
        // The new rim is a copy of the old.
        if let Some(k) = draft.to.lines.iter().position(|x| pair(x.ends[0], x.ends[1]) == pair(out[&p], out[&q])).filter(|k| net.line_by(draft.to.lines[*k].id).is_none()) {
            let c = curve(&net, *l, p);
            let x = &mut draft.to.lines[k];
            copies.insert(x.id);
            (x.straight, x.hard, x.steps) = (line.straight, line.hard, line.steps);
            x.handles = (!line.straight).then(|| if x.ends[0] == out[&p] { handles(&c) } else { handles(&turned(c)) });
            x.held = !line.has_own();
        }
        new_lines.push(*l);
        for s in [p, q] {
            let id = draft.line(s, out[&s]);
            if net.line_by(id).is_none() && !new_lines.contains(&id) {
                new_lines.push(id);
            }
        }
    }
    draft.swept();
    can_be(&draft.to)?;
    // The old rim is a line between two areas from now on, and so are the ones beside each new area.
    draft.to = settle_new(draft.to, &new_lines)?;
    let ends: Vec<u32> = out.iter().flat_map(|(p, q)| [*p, *q]).collect();
    corners_marked(&net, &mut draft.to, &ends, &copies)?;
    draft.notes.push(format!("extruded {} into {}", plural(lines.len() as f64, "edge", "edges"), plural(draft.went.built.len() as f64, "face", "faces")));
    open_note(draft.held(&net, &[])?)
}

/// Marks the points among these where two hard lines alone meet that didn't run on into each other before, and that are a corner to the eye: the lines would run on there
/// from now on, whatever their angle. `copies`: new lines that run on as the ones they were copied from.
fn corners_marked(was: &Net, b: &mut BodyDrawing, among: &[u32], copies: &HashSet<u32>) -> Result<(), SohError> {
    let net = Net::of(b)?;
    let sharp = |p: &u32| {
        let hard: Vec<u32> = net.lines_at(*p).iter().copied().filter(|l| net.is_hard(*l)).collect();
        let [l, m] = hard[..] else { return false };
        if was.runs_on(l, *p) == Some(m) || (copies.contains(&l) && copies.contains(&m)) {
            return false;
        }
        let way = |l: u32| net.line_by(l).map_or([0.0; 3], |l| unit(&sub(&net.at(if l.ends[0] == *p { l.ends[1] } else { l.ends[0] }), &net.at(*p))));
        -dot(&way(l), &way(m)) < COS_CORNER
    };
    let marked: HashSet<u32> = among.iter().copied().filter(sharp).collect();
    drop(net);
    b.points.iter_mut().filter(|p| marked.contains(&p.id)).for_each(|p| p.corner = true);
    Ok(())
}
