// SPDX-License-Identifier: MIT
//! The companion's UV pins, pending seams and face marks carried through hull motion (companion/surface-uv-follow.ts). They
//! are stored by corner positions, so an edit that moves a corner but keeps its UV would leave them matching nothing. The
//! edits map them through their motion instead: a matrix for a part moved whole, each point moved from one place to another
//! for the rest. A part whose faces were made again isn't mapped: its seams and pins go stale, but for a merge's pins, and its
//! face marks go to the new faces by place (face_marks.rs).

use super::surface_paint::{map_mask_faces, stack_of};
use super::surface_uv::{face_corners, marked_mesh, pin_holds, Mark, PIN_FT, PIN_UV};
use crate::checks::diagnostics_shape::SLIVER_ALTITUDE_FT;
use crate::companion::{Companion, FaceDetail, FaceOwn, LayerMask, MeshRef, PendingSeam, SurfaceEntry, Text, UvLayer, UvPin};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::js::jsnum::{fround, js_max, parse_js_number, to_fixed, to_js_string};
use crate::js::map::JsMap;
use crate::mesh::Mesh;
use crate::model::mat4::{apply_point, Mat4};
use crate::planned::Makers;
use crate::vec3::{Moved, Vec3};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Where a point of a part went, or null when it stayed.
pub type PointMap<'a> = Box<dyn Fn(&Vec3) -> Option<Vec3> + 'a>;
/// Each part's map, by its id.
pub type PointMaps = JsMap<u32, Box<dyn Fn(&Vec3) -> Option<Vec3>>>;

/// A part's mirror plane: axis `k` (0 x, 1 y, 2 z) at `at` feet.
#[derive(Clone)]
pub struct PinPlane {
    pub k: f64,
    pub at: f64,
}

/// The designs before and after the edit that moved the points: what followPins reads the corners' UVs from. `planes`: the mirror plane of each part live symmetry made whole again in this edit.
#[derive(Clone)]
pub struct PinStep {
    pub before: Arc<Design>,
    pub after: Arc<Design>,
    pub planes: Option<JsMap<u32, PinPlane>>,
}

#[derive(Clone)]
pub struct FollowPinsResult {
    pub pins: Vec<UvPin>,
    pub dropped: Vec<UvPin>,
    /// Where each pin given went, in their order: itself when it stayed, none when it is dropped.
    pub to: Vec<Vec<UvPin>>,
}

/// A pin that edits carried: where it was before them, and where it is now (nowhere when they gave it up).
#[derive(Clone)]
pub struct PinTrail {
    pub from: UvPin,
    pub now: Vec<UvPin>,
}

/// Two names of one pin: a place, a layer and a UV, as near as pins are told apart.
fn same_pin(x: &UvPin, y: &UvPin) -> bool {
    x.on_mesh == y.on_mesh && x.layer == y.layer && (0..3).all(|k| (x.at[k] - y.at[k]).abs() <= PIN_FT) && (0..2).all(|k| (x.uv[k] - y.uv[k]).abs() <= PIN_UV)
}

/// `trails` carried on by `next`, those of the edit after them.
pub fn trails_on(mut trails: Vec<PinTrail>, next: Vec<PinTrail>) -> Vec<PinTrail> {
    let known: Vec<bool> = next.iter().map(|n| trails.iter().flat_map(|t| &t.now).any(|p| same_pin(p, &n.from))).collect();
    for t in &mut trails {
        t.now = t.now.iter().flat_map(|p| next.iter().find(|n| same_pin(&n.from, p)).map_or_else(|| vec![p.clone()], |n| n.now.clone())).collect();
    }
    trails.extend(next.into_iter().zip(known).filter(|(_, known)| !known).map(|(n, _)| n));
    trails
}

/// `trails` without the pins that `pins` no longer has: an edit took them off itself, so they are not lost.
pub fn trails_still_pinned(trails: Vec<PinTrail>, pins: &[UvPin]) -> Vec<PinTrail> {
    let left = |t: PinTrail| {
        let now: Vec<UvPin> = t.now.iter().filter(|p| pins.iter().any(|q| same_pin(p, q))).cloned().collect();
        (t.now.is_empty() || !now.is_empty()).then_some(PinTrail { from: t.from, now })
    };
    trails.into_iter().filter_map(left).collect()
}

/// The pins that a wrapper's edits carried, by followPins' rule over the wrapper as a whole: where they were before it, and
/// at each of the `places` it took their point to, wherever a corner shows their UV after it (it makes the far half anew,
/// whatever its edits did there). Those that aren't in `trails` yet are put there. Gives what became of each such pin.
pub fn pins_given_back(trails: &mut [PinTrail], was: &[UvPin], before: &Design, after: &Design, places: impl Fn(&UvPin) -> Vec<Vec3>) -> Vec<PinTrail> {
    let from: Vec<UvPin> = trails.iter().map(|t| t.from.clone()).collect();
    let held = pins_held(before, &from);
    let tries: Vec<(usize, UvPin)> = (0..from.len())
        .filter(|i| held[*i] && was.contains(&from[*i]))
        .flat_map(|i| std::iter::once(from[i].at).chain(places(&from[i])).map(move |at| (i, at)).collect::<Vec<_>>())
        .map(|(i, at)| (i, UvPin { at, ..from[i].clone() }))
        .collect();
    let shown = pins_held(after, &tries.iter().map(|x| x.1.clone()).collect::<Vec<_>>());
    let mut all: Vec<Vec<UvPin>> = vec![vec![]; from.len()];
    for ((i, p), _) in tries.into_iter().zip(shown).filter(|x| x.1) {
        if !all[i].iter().any(|q| same_pin(&p, q)) {
            all[i].push(p);
        }
    }
    let mut out = vec![];
    for (t, mut all) in trails.iter_mut().zip(all) {
        if all.iter().all(|p| t.now.iter().any(|q| same_pin(p, q))) {
            continue;
        }
        let other: Vec<UvPin> = t.now.iter().filter(|q| !all.iter().any(|p| same_pin(p, q))).cloned().collect();
        all.extend(other);
        t.now = all;
        out.push(t.clone());
    }
    out.sort_by_key(|t| was.iter().position(|q| *q == t.from));
    out
}

/// `c` with the pins of `back` that its list lacks: each by the others its pin became, else behind the pin that its own
/// stood behind in `was`.
pub fn with_pins_back(c: &Arc<Companion>, back: &[PinTrail], was: &[UvPin]) -> Arc<Companion> {
    let Some(s) = c.surface.as_ref().filter(|_| !back.is_empty()) else { return c.clone() };
    let mut pins: Vec<UvPin> = s.uv_pins.as_ref().map_or_else(Vec::new, |p| p.to_vec());
    for t in back {
        for (n, p) in t.now.iter().enumerate() {
            let place = |p: &UvPin| pins.iter().position(|q| same_pin(p, q));
            if place(p).is_some() {
                continue;
            }
            let behind = || was.iter().take_while(|q| **q != t.from).filter_map(place).last().map_or(0, |i| i + 1);
            let after = t.now[..n].iter().rev().find_map(place).map(|i| i + 1);
            let at = after.or_else(|| t.now[n + 1..].iter().find_map(place)).unwrap_or_else(behind);
            pins.insert(at, p.clone());
        }
    }
    Arc::new(Companion { surface: Some(Arc::new(with_pins(s, pins))), ..(**c).clone() })
}

/// The face marks of a texture list, a list at a time: detail, own texels, and each mask by its stack and layer.
fn face_marks(s: &SurfaceEntry) -> HashMap<(Text, Text), Vec<&FaceOwn>> {
    let own = |k: &str| (Text::from(k), Text::from(""));
    let mut out = HashMap::from([
        (own("detail"), s.detail.iter().flat_map(|l| l.iter()).map(|x| &x.face).collect()),
        (own("own"), s.own_texels.iter().flat_map(|l| l.iter()).collect::<Vec<_>>()),
    ]);
    for (id, stack) in s.stacks.iter().flat_map(|s| s.iter()).filter(|(_, s)| s.as_read.is_none()) {
        for l in &stack.layers {
            if let Some(f) = l.mask.as_ref().and_then(LayerMask::faces) {
                out.insert((id.clone(), l.id.clone()), f.iter().collect());
            }
        }
    }
    out
}

/// Each mark of a list beside the one it was in `old`, less those of parts that are gone since; none when the edits took
/// some off or put others on.
fn beside<'a, T>(now: Vec<&'a T>, old: Vec<&'a T>, on: impl Fn(&T) -> MeshRef, after: &Design) -> Vec<(&'a T, &'a T)> {
    let old: Vec<&T> = old.into_iter().filter(|x| after.parts.held(on(x).part).is_some()).collect();
    if now.len() == old.len() { now.into_iter().zip(old).filter(|(a, b)| on(a) == on(b)).collect() } else { vec![] }
}

/// For each mark, given as the places each of its corners may be at now (the likeliest first), the corners of the shape
/// (a face or an edge) that has a place of each corner and no other.
fn shapes_at(marks: &[Vec<Vec<Vec3>>], shapes: impl Iterator<Item = Vec<Vec3>>) -> Vec<Option<Vec<Vec3>>> {
    let mut grid: HashMap<Cell, Vec<usize>> = HashMap::new();
    for (i, corners) in marks.iter().enumerate() {
        for k in corners.iter().flatten().flat_map(cells_near) {
            let l = grid.entry(k).or_default();
            if l.last() != Some(&i) {
                l.push(i);
            }
        }
    }
    let near = |p: &Vec3, q: &Vec3| (0..3).all(|k| (p[k] - q[k]).abs() <= PIN_FT);
    let mut best: Vec<Option<(usize, Vec<Vec3>)>> = vec![None; marks.len()];
    for shape in shapes {
        let Some(first) = shape.first() else { continue };
        for i in grid.get(&cell_of(first)).into_iter().flatten() {
            let rank = marks[*i].iter().map(|c| c.iter().position(|p| shape.iter().any(|q| near(p, q)))).sum::<Option<usize>>();
            let Some(rank) = rank.filter(|r| best[*i].as_ref().is_none_or(|b| r < &b.0)) else { continue };
            if shape.iter().all(|q| marks[*i].iter().flatten().any(|p| near(p, q))) {
                best[*i] = Some((rank, shape.clone()));
            }
        }
    }
    best.into_iter().map(|b| b.map(|b| b.1)).collect()
}

/// The pending seams and face marks of `c` looked at over a wrapper as a whole, as `pins_given_back` does for the pins: one
/// that something in the design had before it (`was`, `before`) and nothing has after it goes where the wrapper took its
/// corners, if a face or an edge is there. The wrapper makes the far half anew, whatever its edits carried the mark to.
/// `places`: where a corner of a part may be now.
pub fn marks_given_back(c: &Arc<Companion>, was: &Companion, before: &Design, after: &Design, places: impl Fn(PartId, &Vec3) -> Vec<Vec3>) -> Arc<Companion> {
    let (Some(s), Some(old)) = (&c.surface, &was.surface) else { return c.clone() };
    let changed = |on: MeshRef| before.parts.held(on.part).map(|p| p.rev) != after.parts.held(on.part).map(|p| p.rev);
    let edges = |m: &Mesh| -> Vec<Vec<Vec3>> { m.shape.pos.view().tris().flat_map(|[a, b, c]| [vec![*a, *b], vec![*b, *c], vec![*c, *a]]).collect() };
    let faces = |m: &Mesh| -> Vec<Vec<Vec3>> { (0..m.faces()).map(|f| face_corners((m, f))).collect() };
    // The marks that lost their place: how each reads in `c`, and where it goes.
    let find = |pairs: Vec<(MeshRef, Vec<Vec3>, Vec<Vec3>)>, shapes: &dyn Fn(&Mesh) -> Vec<Vec<Vec3>>| -> HashMap<(MeshRef, Mark), Vec<Vec3>> {
        let mut by_mesh: HashMap<MeshRef, Vec<(Vec<Vec3>, Vec<Vec3>)>> = HashMap::new();
        pairs.into_iter().filter(|x| changed(x.0)).for_each(|(on, now, old)| by_mesh.entry(on).or_default().push((now, old)));
        let mut out = HashMap::new();
        for (on, mut lost) in by_mesh {
            let Some(m) = marked_mesh(after, &on) else { continue };
            let there = shapes(m);
            let shown: HashSet<Mark> = there.iter().map(|x| Mark::new(x)).collect();
            lost.retain(|x| !shown.contains(&Mark::new(&x.0)));
            let Some(m) = marked_mesh(before, &on).filter(|_| !lost.is_empty()) else { continue };
            let shown: HashSet<Mark> = shapes(m).iter().map(|x| Mark::new(x)).collect();
            lost.retain(|x| shown.contains(&Mark::new(&x.1)));
            let to: Vec<Vec<Vec<Vec3>>> = lost.iter().map(|x| x.1.iter().map(|p| places(on.part, p).into_iter().chain([*p]).collect()).collect()).collect();
            let found = shapes_at(&to, there.into_iter());
            out.extend(lost.into_iter().zip(found).filter_map(|(x, to)| Some(((on, Mark::new(&x.0)), to?))));
        }
        out
    };
    fn each<T>(l: &Option<Arc<Vec<T>>>) -> Vec<&T> {
        l.iter().flat_map(|l| l.iter()).collect()
    }
    let seams = beside(each(&s.seams), each(&old.seams), |x| x.on_mesh, after);
    let seams = find(seams.into_iter().map(|(a, b)| (a.on_mesh, vec![a.a, a.b], vec![b.a, b.b])).collect(), &edges);
    let mut olds = face_marks(old);
    let marks = face_marks(s).into_iter().flat_map(|(k, now)| beside(now, olds.remove(&k).unwrap_or_default(), |x| x.on_mesh, after));
    let marks = find(marks.map(|(a, b)| (a.on_mesh, a.at.clone(), b.at.clone())).collect(), &faces);
    if seams.is_empty() && marks.is_empty() {
        return c.clone();
    }
    let face = |x: &FaceOwn| FaceOwn { on_mesh: x.on_mesh, at: marks.get(&(x.on_mesh, Mark::new(&x.at))).unwrap_or(&x.at).clone() };
    let mut next = (*map_mask_faces(s, &mut |x| face(x))).clone();
    let seam = |x: &PendingSeam| match seams.get(&(x.on_mesh, Mark::new(&[x.a, x.b]))) {
        Some(to) => PendingSeam { a: to[0], b: to[1], ..x.clone() },
        None => x.clone(),
    };
    next.seams = s.seams.as_ref().map(|l| Arc::new(l.iter().map(seam).collect()));
    next.detail = s.detail.as_ref().map(|l| Arc::new(l.iter().map(|x| FaceDetail { face: face(&x.face), high: x.high }).collect()));
    next.own_texels = s.own_texels.as_ref().map(|l| Arc::new(l.iter().map(face).collect()));
    Arc::new(Companion { surface: Some(Arc::new(next)), ..(**c).clone() })
}

pub(super) type Cell = [i64; 3];

/// Points moved one by one: a point within PIN_FT of a move's `from` goes to its `to` (the nearest `from` when two are that close); any other point stayed.
pub fn moved_map(moved: &[Moved]) -> Box<dyn Fn(&Vec3) -> Option<Vec3>> {
    let cell = |p: &Vec3| -> Cell { p.map(|x| (x / PIN_FT).floor() as i64) };
    let moved: Vec<Moved> = moved.to_vec();
    let mut grid: HashMap<Cell, Vec<usize>> = HashMap::new();
    moved.iter().enumerate().for_each(|(i, m)| grid.entry(cell(&m.from)).or_default().push(i));
    Box::new(move |p| {
        let c = cell(p);
        let (mut best, mut best_d) = (None, f64::INFINITY);
        for n in 0..27 {
            let near = [c[0] + n / 9 - 1, c[1] + n / 3 % 3 - 1, c[2] + n % 3 - 1];
            for i in grid.get(&near).into_iter().flatten() {
                let f = &moved[*i].from;
                let d = js_max(js_max((f[0] - p[0]).abs(), (f[1] - p[1]).abs()), (f[2] - p[2]).abs());
                if d <= PIN_FT && d < best_d {
                    (best, best_d) = (Some(*i), d);
                }
            }
        }
        best.map(|i| moved[i].to)
    })
}

/// Side of the cells places are filed by, in feet: many times PIN_FT, so a place and its reach lie in one cell or few.
const CELL_FT: f64 = 0.01;

pub(super) fn cell_of(p: &Vec3) -> Cell {
    p.map(|x| (x / CELL_FT).floor() as i64)
}

/// The cells within PIN_FT of a place.
pub(super) fn cells_near(p: &Vec3) -> Vec<Cell> {
    let (lo, hi) = (cell_of(&p.map(|x| x - PIN_FT)), cell_of(&p.map(|x| x + PIN_FT)));
    let mut out: Vec<Cell> = (0..8).map(|i| std::array::from_fn(|k| if i >> k & 1 == 1 { hi[k] } else { lo[k] })).collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// Whether each of `pins` is held by a corner of `d`: one at its place showing its UV on its layer. Each mesh is read once.
pub(super) fn pins_held(d: &Design, pins: &[UvPin]) -> Vec<bool> {
    let mut out = vec![false; pins.len()];
    let mut by_mesh: HashMap<MeshRef, HashMap<Cell, Vec<usize>>> = HashMap::new();
    for (i, p) in pins.iter().enumerate() {
        let grid = by_mesh.entry(p.on_mesh).or_default();
        cells_near(&p.at).into_iter().for_each(|k| grid.entry(k).or_default().push(i));
    }
    for (on, grid) in by_mesh {
        let Some(m) = marked_mesh(d, &on) else { continue };
        for (c, p) in m.shape.pos.view().iter().enumerate() {
            for i in grid.get(&cell_of(p)).into_iter().flatten() {
                out[*i] = out[*i] || pin_holds(&pins[*i], m, c as u32);
            }
        }
    }
    out
}

/// `pins` through an edit that moved points of the parts `maps` names. (`more` is [] when left out: the further new places of points that went to several.) A pin goes to its place's old and new place both, wherever a corner still shows its UV after the edit; pins brought to one place with one UV become one; under live symmetry a pin no corner shows goes straight onto the mirror plane when it was that near; one still without a corner is dropped. A pin no corner held before the edit either only moves with its place, and stays stale.
pub fn follow_pins(pins: &[UvPin], maps: &PointMaps, step: &PinStep, more: Option<&[PointMaps]>) -> Result<FollowPinsResult, SohError> {
    let part = |p: &UvPin| u32::from(p.on_mesh.part.0);
    let mine: Vec<UvPin> = pins.iter().filter(|p| maps.has(&part(p))).cloned().collect();
    if mine.is_empty() {
        return Ok(FollowPinsResult { pins: pins.to_vec(), dropped: vec![], to: pins.iter().map(|p| vec![p.clone()]).collect() });
    }
    let live = pins_held(&step.before, &mine);
    let mut tries: Vec<Vec<(UvPin, bool)>> = vec![];
    for (p, live) in mine.iter().zip(&live) {
        let all = std::iter::once(maps).chain(more.unwrap_or(&[]));
        let mut moved: Vec<UvPin> = all.filter_map(|m| m.get(&part(p))?(&p.at)).filter(|q| *q != p.at).map(|at| UvPin { at, ..p.clone() }).collect();
        if *live || moved.is_empty() {
            moved.insert(0, p.clone());
        } else {
            moved.truncate(1);
        }
        tries.push(moved.into_iter().map(|p| (p, false)).collect());
    }
    let flat: Vec<UvPin> = tries.iter().flatten().map(|x| x.0.clone()).collect();
    tries.iter_mut().flatten().zip(pins_held(&step.after, &flat)).for_each(|(x, shown)| x.1 = shown);
    let mut snapped: Vec<(usize, UvPin)> = vec![];
    for (i, t) in tries.iter().enumerate().filter(|(i, t)| live[*i] && !t.iter().any(|x| x.1)) {
        let Some(plane) = step.planes.as_ref().and_then(|p| p.get(&part(&mine[i]))) else { continue };
        let k = plane.k as usize;
        for (p, _) in t.iter().filter(|(p, _)| (p.at[k] - plane.at).abs() < SLIVER_ALTITUDE_FT) {
            let mut on = p.clone();
            on.at[k] = fround(plane.at);
            snapped.push((i, on));
        }
    }
    let there = pins_held(&step.after, &snapped.iter().map(|x| x.1.clone()).collect::<Vec<_>>());
    snapped.into_iter().zip(there).filter(|(_, held)| *held).for_each(|((i, on), _)| tries[i].push((on, true)));
    let (mut out, mut dropped): (Vec<UvPin>, Vec<UvPin>) = (vec![], vec![]);
    let mut went = Vec::with_capacity(pins.len());
    let mut placed: HashMap<(MeshRef, bool, Cell), Vec<UvPin>> = HashMap::new();
    let mut next = tries.into_iter().zip(live);
    for p in pins {
        let Some((to, live)) = maps.has(&part(p)).then(|| next.next()).flatten() else {
            out.push(p.clone());
            went.push(vec![p.clone()]);
            continue;
        };
        let to: Vec<UvPin> = to.into_iter().filter(|x| !live || x.1).map(|x| x.0).collect();
        if to.is_empty() {
            dropped.push(p.clone());
        }
        went.push(to.clone());
        for x in to {
            let keys: Vec<_> = cells_near(&x.at).into_iter().map(|k| (x.on_mesh, x.layer == UvLayer::Effect, k)).collect();
            let one = |y: &UvPin| (0..3).all(|k| (x.at[k] - y.at[k]).abs() <= PIN_FT) && (0..2).all(|k| (x.uv[k] - y.uv[k]).abs() <= PIN_UV);
            if keys.iter().any(|k| placed.get(k).is_some_and(|l| l.iter().any(one))) {
                continue;
            }
            keys.into_iter().for_each(|k| placed.entry(k).or_default().push(x.clone()));
            out.push(x);
        }
    }
    Ok(FollowPinsResult { pins: out, dropped, to: went })
}

/// The note naming the pins an edit gave up (followPins): their part, layer and place; null when there are none.
pub fn dropped_pins_note(dropped: &[UvPin]) -> Option<String> {
    /// The most dropped pins one note names.
    const NAMED: usize = 5;
    let n = |x: &f64| to_js_string(parse_js_number(&to_fixed(*x, 3)) + 0.0);
    let name = |p: &UvPin| {
        let state = p.on_mesh.state.map_or_else(String::new, |s| format!(" state {}", s.0));
        format!("part {}{state} at [{}]{}", p.on_mesh.part, p.at.iter().map(n).collect::<Vec<_>>().join(", "), if p.layer == UvLayer::Effect { " on the Effects layer" } else { "" })
    };
    let (what, whose) = match dropped.len() {
        0 => return None,
        1 => ("1 UV pin was".to_owned(), "its UV"),
        n => (format!("{n} UV pins were"), "their UVs"),
    };
    let some = dropped.iter().take(NAMED).map(name).collect::<Vec<_>>().join("; ");
    let more = if dropped.len() > NAMED { format!("; and {} more", dropped.len() - NAMED) } else { String::new() };
    Some(format!("{what} dropped, as no corner shows {whose} there now: {some}{more}."))
}

fn some<T>(l: &Option<Arc<Vec<T>>>) -> bool {
    l.as_ref().is_some_and(|l| !l.is_empty())
}

fn with_pins(s: &SurfaceEntry, pins: Vec<UvPin>) -> SurfaceEntry {
    SurfaceEntry { uv_pins: (!pins.is_empty()).then(|| Arc::new(pins)), ..s.clone() }
}

/// `c` with the pins, pending seams, face marks and paint layers' face-set masks of the parts `maps` names carried by each part's map (every state of the part alike); `c` itself when none moved. With `step`, the pins go by followPins' rule; without it (a part moved whole) each goes with its place.
pub fn move_surface_uv(c: &Arc<Companion>, maps: &PointMaps, step: Option<&PinStep>) -> Result<Arc<Companion>, SohError> {
    let Some(s) = &c.surface else { return Ok(c.clone()) };
    if maps.is_empty() || !some(&s.seams) && !some(&s.uv_pins) && !some(&s.detail) && !some(&s.own_texels) && s.stacks.is_none() {
        return Ok(c.clone());
    }
    let at = |on: &MeshRef, p: &Vec3| maps.get(&u32::from(on.part.0)).and_then(|f| f(p)).unwrap_or(*p);
    let face = |x: &FaceOwn| FaceOwn { on_mesh: x.on_mesh, at: x.at.iter().map(|p| at(&x.on_mesh, p)).collect() };
    fn each<T: PartialEq>(l: &Option<Arc<Vec<T>>>, f: impl Fn(&T) -> T) -> Option<Arc<Vec<T>>> {
        let was = l.as_ref()?;
        let new: Vec<T> = was.iter().map(f).collect();
        Some(if new == **was { was.clone() } else { Arc::new(new) })
    }
    let mut next = (*map_mask_faces(s, &mut |x| face(x))).clone();
    next.seams = each(&s.seams, |x| PendingSeam { a: at(&x.on_mesh, &x.a), b: at(&x.on_mesh, &x.b), ..x.clone() });
    next.detail = each(&s.detail, |x| FaceDetail { face: face(&x.face), high: x.high });
    next.own_texels = each(&s.own_texels, face);
    next.uv_pins = match (&s.uv_pins, step) {
        (Some(was), Some(step)) => {
            let pins = follow_pins(was, maps, step, None)?.pins;
            if pins == **was { Some(was.clone()) } else { with_pins(s, pins).uv_pins }
        }
        _ => each(&s.uv_pins, |x| UvPin { at: at(&x.on_mesh, &x.at), ..x.clone() }),
    };
    fn same<T>(a: &Option<Arc<T>>, b: &Option<Arc<T>>) -> bool {
        a.as_ref().map(Arc::as_ptr) == b.as_ref().map(Arc::as_ptr)
    }
    if same(&next.seams, &s.seams) && same(&next.uv_pins, &s.uv_pins) && same(&next.detail, &s.detail) && same(&next.own_texels, &s.own_texels) && same(&next.stacks, &s.stacks) {
        return Ok(c.clone());
    }
    Ok(Arc::new(Companion { surface: Some(Arc::new(next)), ..(**c).clone() }))
}

/// `c` with only its pins carried through an edit, by followPins' rule: for a part made again that says where its points went.
pub fn move_pins(c: &Arc<Companion>, maps: &PointMaps, step: &PinStep, more: Option<&[PointMaps]>) -> Result<Arc<Companion>, SohError> {
    let Some((s, was)) = c.surface.as_ref().and_then(|s| Some((s, s.uv_pins.as_ref().filter(|p| !p.is_empty())?))) else { return Ok(c.clone()) };
    let pins = follow_pins(was, maps, step, more)?.pins;
    Ok(if pins == **was { c.clone() } else { Arc::new(Companion { surface: Some(Arc::new(with_pins(s, pins))), ..(**c).clone() }) })
}

/// `c` with the entries of parts `ids` moved whole by `m` (followParts' step).
pub fn follow_surface_uv(c: &Arc<Companion>, ids: &[PartId], m: &Mat4) -> Result<Arc<Companion>, SohError> {
    let m = *m;
    let rigid = |id: &PartId| (u32::from(id.0), Box::new(move |p: &Vec3| Some(apply_point(&m, p))) as Box<dyn Fn(&Vec3) -> Option<Vec3>>);
    if c.surface.is_none() { Ok(c.clone()) } else { move_surface_uv(c, &ids.iter().map(rigid).collect(), None) }
}

/// Whether any paint layer of `c` shows on a set of faces.
pub fn has_mask_faces(c: Option<&Arc<Companion>>) -> bool {
    let stacks = c.and_then(|c| c.surface.as_ref()?.stacks.as_ref());
    stacks.iter().flat_map(|s| s.values()).any(|s| s.as_read.is_none() && s.layers.iter().any(|l| l.mask.as_ref().is_some_and(|m| m.faces().is_some())))
}

/// The notes naming the paint layers whose face-set mask lost faces to an edit: how many more of its faces are on nothing in `after`, as `now` names them, than were in `before`, as `was` does, and those of parts that are gone. A face the mask had lost before isn't counted again, and one cut into others isn't lost (face_marks.rs), so the two lists needn't pair. Only parts the edit changed are read.
pub fn lost_mask_notes(before: &Arc<Design>, was: &Arc<Companion>, after: &Arc<Design>, now: &Arc<Companion>) -> Vec<String> {
    let Some(s) = was.surface.as_ref().filter(|_| before.parts.rev() != after.parts.rev() && has_mask_faces(Some(was))) else { return vec![] };
    let mut meshes: [HashMap<MeshRef, HashSet<Mark>>; 2] = Default::default();
    let mut has = |which: usize, x: &FaceOwn| {
        let marks = meshes[which].entry(x.on_mesh).or_insert_with(|| {
            let m = marked_mesh([before, after][which], &x.on_mesh);
            m.into_iter().flat_map(|m| (0..m.faces()).map(|f| Mark::new(&face_corners((m, f))))).collect()
        });
        marks.contains(&Mark::new(&x.at))
    };
    let mut out = vec![];
    for t in s.textures.iter() {
        let Some(stack) = stack_of(s, t).filter(|s| s.as_read.is_none()) else { continue };
        let Some(next) = now.surface.as_ref().and_then(|n| stack_of(n, t)) else { continue };
        for l in &stack.layers {
            // The mask itself taken off or set anew is no loss.
            let to = next.layers.iter().find(|x| x.id == l.id).and_then(|l| l.mask.as_ref());
            let (Some(x), Some(y)) = (l.mask.as_ref().and_then(LayerMask::faces), to.and_then(LayerMask::faces)) else { continue };
            let rev = |d: &Design, f: &FaceOwn| d.parts.held(f.on_mesh.part).map(|p| p.rev);
            let changed = |f: &FaceOwn| rev(before, f) != rev(after, f);
            // The faces of a removed part have left the mask (drop.rs), or were handed on to the part that took them (a join).
            let parts = |l: &[FaceOwn]| l.iter().map(|g| g.on_mesh.part).collect::<HashSet<PartId>>();
            let (old, new) = (parts(x), parts(y));
            let handed = x.len() == y.len() || !new.is_subset(&old);
            let gone = |f: &FaceOwn| after.parts.held(f.on_mesh.part).is_none() && !new.contains(&f.on_mesh.part);
            let went = x.iter().filter(|f| !handed && gone(f) && has(0, f)).count();
            let on_nothing = y.iter().filter(|g| changed(g) && !has(1, g)).count();
            let before_it = x.iter().filter(|f| changed(f) && !gone(f) && !has(0, f)).count();
            let lost = (on_nothing.saturating_sub(before_it) + went).min(x.len());
            if lost > 0 {
                let (faces, were) = (if x.len() == 1 { "face" } else { "faces" }, if lost == 1 { "was" } else { "were" });
                out.push(format!("{lost} of the {} {faces} in the mask of {}, a layer of {}, {were} replaced or removed, so the mask no longer covers that area. Set the mask again with the faces that are there now.", x.len(), l.name, t.name));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::parts::PartBody;
    use crate::js::json::Map;
    use crate::mesh::MeshBuilder;
    use crate::model::edit::{run, Budget, Cx, Edit, State};
    use crate::model::op_table::Side;
    use crate::model::testing::{design, plain};
    use crate::wire::Value;

    /// A sheet of faces a foot high from y = 0 to 3, between the columns `xs`.
    fn sheet_across(xs: &[f64]) -> Arc<Mesh> {
        let mut b = MeshBuilder::new(36, 18);
        for (x, y) in xs.windows(2).flat_map(|x| (0..3).map(move |y| (x, f64::from(y)))) {
            for [i, dy] in [[0, 0], [0, 1], [1, 1], [1, 1], [1, 0], [0, 0]] {
                let (x, y) = (x[i], y + dy as f64);
                b.corner([x, y, 0.0], [0.0, 0.0, 1.0], [x.abs() / 4.0, y / 4.0], &[0]);
            }
            b.face(2, &[0], &[], None);
        }
        b.finish(None)
    }

    fn object(fields: Vec<(&str, Value)>) -> Value {
        let mut m = Map::new();
        fields.into_iter().for_each(|(k, v)| drop(m.insert(k.to_owned(), v)));
        Value::Obj(m)
    }
    fn nums(l: &[f64]) -> Value {
        Value::List(l.iter().map(|x| Value::Num(*x)).collect())
    }
    fn call(op: &str, args: Vec<Value>) -> Value {
        object(vec![("op", Value::Str(op.to_owned())), ("args", Value::List(args))])
    }
    fn points(l: &[Vec3]) -> Value {
        object(vec![("points", Value::List(l.iter().map(|p| nums(p)).collect()))])
    }

    #[test]
    fn a_mark_on_the_half_made_anew_goes_where_the_rebuild_puts_its_face() {
        let on = MeshRef { part: PartId(1), state: None };
        // The square from (-2, 1) to (-1, 2), and its left edge.
        let square = |x0: f64, x1: f64| -> Vec<Vec3> { vec![[-2.0, 2.0, 0.0], [x0, 1.0, 0.0], [x1, 1.0, 0.0], [-1.0, 2.0, 0.0]] };
        let edge = |x: f64| [[x, 1.0, 0.0], [-2.0, 2.0, 0.0]];
        let face = FaceOwn { on_mesh: on, at: square(-2.0, -1.0) };
        let [a, b] = edge(-2.0);
        let surface = SurfaceEntry {
            seams: Some(Arc::new(vec![PendingSeam { on_mesh: on, a, b, on: true }])),
            detail: Some(Arc::new(vec![FaceDetail { face: face.clone(), high: true }])),
            own_texels: Some(Arc::new(vec![face])),
            ..SurfaceEntry::default()
        };
        let part = plain(1, crate::format::part_types::MESH, 0x11, PartBody::List { mesh: sheet_across(&[-3.0, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0]), suffix: [].into() });
        let before = State::new(design(vec![Arc::new(part)]), Arc::new(Companion { surface: Some(Arc::new(surface)), ..Companion::default() }));
        let link = object(vec![("part", Value::Num(1.0)), ("axis", Value::Str("x".to_owned())), ("at", Value::Num(0.0)), ("keep", Value::Str("positive".to_owned()))]);
        let after = |edits: Vec<Value>| {
            let e = Edit::read(call("withSymmetry", vec![Value::List(vec![link.clone()]), Value::List(edits)]), Side::Design, &mut Budget::default()).unwrap();
            run(&e, &before, &mut Cx::default()).unwrap().state
        };
        let moved = |l: &[Vec3], x: f64| {
            let mut m = crate::model::mat4::identity();
            m[3] = x;
            call("moveElements", vec![Value::Num(1.0), points(l), nums(&m)])
        };
        let merged = |l: &[Vec3]| call("mergePoints", vec![Value::Num(1.0), points(l), object(vec![("at", Value::Str("first".to_owned()))])]);
        let cases = [
            // A point and its mirror image moved the same way: the far one ends where the kept one's image is.
            (vec![moved(&[[2.0, 1.0, 0.0], [-2.0, 1.0, 0.0]], 0.25)], -2.25, -1.0),
            // The far point moved first, then the kept one.
            (vec![moved(&[[-2.0, 1.0, 0.0]], 0.5), moved(&[[2.0, 1.0, 0.0]], 0.25)], -2.25, -1.0),
            // The kept side alone.
            (vec![moved(&[[2.0, 1.0, 0.0]], 0.25)], -2.25, -1.0),
            // Merged on the kept side: the square's lower right corner goes along the edge.
            (vec![merged(&[[2.0, 1.0, 0.0], [3.0, 1.0, 0.0]])], -2.0, -1.0),
            (vec![merged(&[[3.0, 1.0, 0.0], [2.0, 1.0, 0.0]])], -3.0, -1.0),
        ];
        for (i, (edits, x0, x1)) in cases.into_iter().enumerate() {
            let s = after(edits);
            let m = marked_mesh(s.design(), &on).unwrap();
            let c = s.companion().surface.as_ref().unwrap();
            let is = |x: &FaceOwn| Mark::new(&x.at) == Mark::new(&square(x0, x1)) && Mark::new(&x.at).is_in(m);
            assert!(is(&c.detail.as_ref().unwrap()[0].face) && is(&c.own_texels.as_ref().unwrap()[0]), "case {i}: {:?}", c.detail);
            let seam = &c.seams.as_ref().unwrap()[0];
            assert!(Mark::new(&[seam.a, seam.b]) == Mark::new(&edge(x0)), "case {i}: {seam:?}");
        }
    }

    #[test]
    fn a_pin_merged_over_the_mirror_plane_stays_where_the_kept_half_shows_it() {
        let on = MeshRef { part: PartId(1), state: None };
        for (keep, s) in [("positive", 1.0), ("negative", -1.0)] {
            // A column a quarter foot past the plane, on the half that is made anew, with two of its corners pinned.
            let far = -0.25 * s;
            let pin = |x: f64, y: f64| UvPin { on_mesh: on, at: [x, y, 0.0], uv: [0.0625, y / 4.0], layer: UvLayer::Base };
            let surface = SurfaceEntry { uv_pins: Some(Arc::new(vec![pin(far, 1.0), pin(far, 2.0)])), ..SurfaceEntry::default() };
            let part = plain(1, crate::format::part_types::MESH, 0x11, PartBody::List { mesh: sheet_across(&[-3.0, -2.0, -1.0, far, 1.0, 2.0, 3.0]), suffix: [].into() });
            let before = State::new(design(vec![Arc::new(part)]), Arc::new(Companion { surface: Some(Arc::new(surface)), ..Companion::default() }));
            let link = object(vec![("part", Value::Num(1.0)), ("axis", Value::Str("x".to_owned())), ("at", Value::Num(0.0)), ("keep", Value::Str(keep.to_owned()))]);
            let merge = call("mergePoints", vec![Value::Num(1.0), points(&[[s, 1.0, 0.0], [far, 1.0, 0.0]]), object(vec![("at", Value::Str("first".to_owned()))])]);
            let e = Edit::read(call("withSymmetry", vec![Value::List(vec![link]), Value::List(vec![merge])]), Side::Design, &mut Budget::default()).unwrap();
            let done = run(&e, &before, &mut Cx::default()).unwrap();
            // The merged corner is on the kept half now and shows its UV there; no corner shows the other pin's any more.
            let pins = done.state.companion().surface.as_ref().unwrap().uv_pins.as_ref().map_or_else(Vec::new, |p| p.to_vec());
            assert!(pins == [pin(s, 1.0)], "{keep}: {pins:?}");
            assert_eq!(pins_held(done.state.design(), &pins), [true], "{keep}");
            let told: Vec<&String> = done.told.notes.iter().filter(|n| n.contains("dropped, as no corner shows")).collect();
            assert!(told.len() == 1 && told[0].starts_with("1 UV pin was"), "{keep}: {told:?}");
        }
    }
}
