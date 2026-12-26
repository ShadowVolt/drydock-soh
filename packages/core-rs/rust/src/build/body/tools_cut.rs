// SPDX-License-Identifier: MIT
//! Cutting on a net: rings, knife lines, and lines taken out again. Lines and patches are parted exactly, and what the rules alone would bend otherwise is held
//! (`draft::held`), so a cut moves nothing.

pub use super::draft::point_on;

use super::carve::{line_near, Carve, On};
use super::cubic::{fitted, handles, long, Cubic};
use super::curve::{at as spot, curve, turned, way};
use super::draft::{can_be, held_with, turned_back, Draft, Wanted};
use super::net::{closes, Crossed, Net, OnLine, Pick};
use super::skin::skin;
use super::patch::Surfaces;
use super::surface::Surface;
use super::went::{Changed, Piece};
use crate::build::hull::frames::point_text;
use crate::build::hull::kernel::SNAP_FT;
use crate::build::hull::knife::{knife_walk, KnifeLine, KnifeView};
use crate::build::hull::loop_cut::{loop_fractions, LoopCutOptions};
use crate::companion::body::BodyDrawing;
use crate::format::errors::SohError;
use crate::given::plural;
use crate::model::mat4::{apply_point, Mat4};
use crate::vec3::{distance, dot, length, sub, unit_recip_or_zero as unit, Vec2, Vec3};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

fn no<T>(why: String) -> Result<T, SohError> {
    Err(SohError::new(why))
}

fn count(n: usize, one: &str, many: &str) -> String {
    plural(n as f64, one, many)
}

/// The middle of a line, on its curve.
fn middle_of(net: &Net, line: u32) -> String {
    net.line_by(line).map_or_else(String::new, |l| point_text(&spot(&curve(net, line, l.ends[0]), 0.5)))
}

// ------------------------------------------------------------------ the loop cut

/// Rings through the picked line, `from` the end that `o.at` is measured from (`Net::ring_from`): several evenly, or one at its place. The mirror image is cut with
/// it, once where both are one ring. The notes say how many areas it crossed and where it ended.
pub fn cut_by_loop(b: &BodyDrawing, pick: &Pick, from: u32, o: &LoopCutOptions) -> Result<Changed, SohError> {
    let net = Net::of(b)?;
    let shares = loop_fractions(o, "the loops")?;
    let own = pick.own.lines.first().or(pick.middle.lines.first());
    let Some(line) = own.and_then(|l| net.line_by(*l)) else { return no("there is no edge there".to_owned()) };
    // The share from the end that was named, by the line's own direction.
    let on = |line: u32, first: bool, t: f64| OnLine { line, at: if first { t } else { 1.0 - t } };
    let mut starts: Vec<Vec<OnLine>> = shares.iter().map(|t| vec![on(line.id, line.ends[0] == from, *t)]).collect();
    if let Some(m) = &pick.across {
        // The same line on the other side, or this very one the other way round.
        let there = apply_point(m, &net.at(from));
        let other = pick.own.lines.first().map_or(Some(line.id), |_| pick.image.lines.first().copied());
        if let Some(l) = other.and_then(|l| net.line_by(l)) {
            let first = distance(&net.at(l.ends[0]), &there) <= distance(&net.at(l.ends[1]), &there);
            starts.iter_mut().zip(&shares).for_each(|(s, t)| s.push(on(l.id, first, *t)));
        }
    }
    let mut carve = Carve::new(&net);
    let mut crossed: BTreeSet<u32> = BTreeSet::new();
    let mut way = String::new();
    for (k, on) in starts.iter().flatten().enumerate() {
        let ring = net.ring_from(on.line, on.at);
        if ring.is_empty() {
            let sides = net.beside(on.line).first().map_or(0, |a| net.sides(*a).len());
            return no(format!("the edge at {} lies beside {}, and a ring crosses faces with four sides; select an edge of one of those", middle_of(&net, on.line), with_sides(sides)));
        }
        if k == 0 {
            way = way_of(&net, &ring);
        }
        for c in &ring {
            crossed.insert(c.area);
            let ends = [c.enter, c.leave].map(|p| carve.node(On::Line(p), true));
            carve.stretch(c.area, ends[0], ends[1])?;
        }
    }
    let Some(done) = carve.done(true, false)? else { return no(format!("the ring at {} runs along edges that are there already", middle_of(&net, line.id))) };
    let cut = if shares.len() == 1 { "cut a loop".to_owned() } else { format!("cut {} loops", shares.len()) };
    let mut x = done.changed;
    x.notes.push(format!("{cut} through {}, {way}", count(crossed.len(), "face", "faces")));
    Ok(x)
}

fn with_sides(n: usize) -> String {
    match n {
        0 | 1 => "a face without corners".to_owned(),
        n => format!("a face with {n} sides"),
    }
}

/// How a ring runs, for the note.
fn way_of(net: &Net, ring: &[Crossed]) -> String {
    let (Some(first), Some(last)) = (ring.first(), ring.last()) else { return String::new() };
    if closes(ring) {
        return "round a closed ring".to_owned();
    }
    let end = |on: &OnLine, area: u32| {
        let next = net.beside(on.line).iter().copied().find(|a| *a != area);
        let at = net.line_by(on.line).map_or([f64::NAN; 3], |l| spot(&curve(net, on.line, l.ends[0]), on.at));
        let what = match next {
            None => "an open rim".to_owned(),
            Some(_) if on.at <= 0.0 || on.at >= 1.0 => "a point that was there".to_owned(),
            Some(a) if net.sides(a).len() != 4 => with_sides(net.sides(a).len()),
            Some(_) => "the ring itself".to_owned(),
        };
        format!("{}, where it ends at {what}", point_text(&at))
    };
    format!("from {}, to {}", end(&first.enter, first.area), end(&last.leave, last.area))
}

// ------------------------------------------------------------------ the knife

/// The knife's lines over the skin: each stretch lies on it between two lines, as the curve that lies on the area. An end inside an area is left off, and told.
/// `across`: the mirror, on a body that is kept alike.
pub fn cut_by_knife(b: &BodyDrawing, lines: &[KnifeLine], across: Option<&Mat4>) -> Result<Changed, SohError> {
    const WHAT: &str = "knife";
    let net = Net::of(b)?;
    let skin = skin(b)?;
    let mut all = lines.to_vec();
    if let Some(m) = across {
        let flipped = |l: &KnifeLine| KnifeLine {
            points: l.points.iter().map(|p| apply_point(m, p)).collect(),
            from: match l.from {
                KnifeView::Eye(e) => KnifeView::Eye(apply_point(m, &e)),
                KnifeView::Along(d) => KnifeView::Along(super::net::way_by(m, &d)),
            },
            project: l.project,
        };
        all.extend(lines.iter().map(flipped));
    }
    // It walks over the faces of the skin, as it does over any part's; here its places become places of the net.
    let bare = |e: SohError| SohError { message: e.message.strip_prefix("knife: ").map_or(e.message.clone(), str::to_owned), ..e };
    let walk = knife_walk(&skin.faces, &all, WHAT).map_err(bare)?;
    let area_of = |face: u32| skin.of.get(face as usize).map(|f| f.area);
    let mut carve = Carve::new(&net);
    let mut surfaces: HashMap<u32, Surface> = HashMap::new();
    let mut nodes: Vec<(usize, BTreeSet<u32>)> = vec![];
    for p in &walk.places {
        let areas: BTreeSet<u32> = p.faces.iter().filter_map(|f| area_of(*f)).collect();
        let Some(first) = areas.first().copied() else { return no(format!("the point {} isn't on the skin", point_text(&p.at))) };
        let on = if areas.len() == 1 && !p.on_rim {
            if let std::collections::hash_map::Entry::Vacant(e) = surfaces.entry(first) {
                e.insert(Surface::of(&net, first)?);
            }
            On::Inside { area: first, uv: surfaces.get(&first).map_or([0.5; 2], |s| s.found(&p.at)) }
        } else {
            on_the_lines(&net, &areas, &p.at)?
        };
        nodes.push((carve.node(on, p.clicked), areas));
    }
    for (places, over) in &walk.ways {
        for (k, face) in over.iter().enumerate() {
            let [(a, near), (b, far)] = [&nodes[places[k]], &nodes[places[k + 1]]];
            let area = match face {
                Some(f) => area_of(*f),
                // Along an edge of the skin's faces: a line of the body, which is there already, or one inside an area.
                None if carve.on_one_line(*a, *b) => None,
                None => near.intersection(far).next().copied(),
            };
            if let Some(area) = area {
                carve.over(area, *a, *b)?;
            }
        }
    }
    let at = walk.places.first().map_or_else(String::new, |p| point_text(&p.at));
    let Some(done) = carve.done(false, true)? else { return no(format!("the edges part no face, at {at}; run them from edge to edge, or close them")) };
    let mut x = done.changed;
    x.notes.push(format!("cut {} into {}", count(done.parted, "face", "faces"), done.pieces));
    if done.left_off > 0 {
        x.notes.push(format!("{} ended inside a face and parted nothing, so {} left off", count(done.left_off, "edge", "edges"), if done.left_off == 1 { "it was" } else { "they were" }));
    }
    Ok(x)
}

/// A place where areas meet: a point of the body, or a place on the line between them.
fn on_the_lines(net: &Net, areas: &BTreeSet<u32>, at: &Vec3) -> Result<On, SohError> {
    let ring = areas.iter().filter_map(|a| net.area(*a)).flat_map(|a| a.ring.iter().copied());
    let near = ring.map(|p| (distance(&net.at(p), at), p)).min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    if let Some((_, p)) = near.filter(|n| n.0 < SNAP_FT) {
        return Ok(On::Point(p));
    }
    let of = |a: &u32| net.lines_of(*a);
    let shared: Vec<u32> = areas.iter().flat_map(of).filter(|l| if areas.len() == 1 { net.beside(*l).len() == 1 } else { areas.iter().all(|a| net.beside(*l).contains(a)) }).collect();
    match line_near(net, &shared, at) {
        Some(on) => Ok(On::Line(on)),
        None => no(format!("the point {} lies on no edge of the body", point_text(at))),
    }
}

// ------------------------------------------------------------------ dissolve

/// A picked line between two areas gone, which makes one of them; a picked point between two lines gone, which makes one line of those. The handles are those that keep
/// the shape as near as one cubic can.
///
/// As on a plain part: a point where more lines meet takes the areas round it along, picked areas become one, and an end of a picked line that is left with two lines goes too.
pub fn dissolved(b: &BodyDrawing, pick: &Pick) -> Result<Changed, SohError> {
    let net = Net::of(b)?;
    let pick = pick.all();
    if pick.is_empty() {
        return no("select the points, edges or faces to dissolve".to_owned());
    }
    let mut up: BTreeMap<u32, u32> = BTreeMap::new();
    // Points that go, and the ends of lines, which go if two lines are left there.
    let (mut cut, mut ends): (BTreeSet<u32>, BTreeSet<u32>) = Default::default();
    for p in &pick.points {
        let (lines, areas) = (net.lines_at(*p), net.areas_at(*p));
        cut.insert(*p);
        if lines.len() > 2 {
            areas.iter().for_each(|a| join(&mut up, areas[0], *a));
        }
    }
    for l in &pick.lines {
        let [a, b] = net.beside(*l) else {
            return no(format!("the edge at {} is on an open rim, with a face on one side only, so there is nothing to join across it", middle_of(&net, *l)));
        };
        join(&mut up, *a, *b);
        ends.extend(net.line_by(*l).map_or([0; 2], |l| l.ends));
    }
    for a in &pick.areas {
        join(&mut up, *a, *a);
    }
    for a in &pick.areas {
        for l in net.lines_of(*a) {
            net.beside(l).iter().filter(|x| pick.areas.contains(x)).for_each(|x| join(&mut up, *a, *x));
        }
    }
    let one = |up: &BTreeMap<u32, u32>, l: u32| matches!(net.beside(l), [a, b] if root(up, *a).is_some() && root(up, *a) == root(up, *b));
    cut.extend(ends.iter().filter(|p| net.lines_at(**p).iter().filter(|l| !one(&up, **l)).count() == 2));

    let mut regions: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for a in up.keys() {
        regions.entry(root(&up, *a).unwrap_or(*a)).or_default().push(*a);
    }
    regions.retain(|_, l| l.len() > 1);
    if regions.is_empty() && cut.is_empty() {
        return no("one face alone has nothing to dissolve into; select the faces beside it as well".to_owned());
    }
    // Every ring afterward: those of the regions, and those of the areas that only lose points.
    let mut rings: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for (r, l) in &regions {
        rings.insert(*r, outline(&net, l)?);
    }
    let inner: HashSet<u32> = regions.values().flatten().copied().collect();
    for a in &b.areas {
        if !inner.contains(&a.id) && a.ring.iter().any(|p| cut.contains(p)) {
            rings.insert(a.id, a.ring.clone());
        }
    }
    // A point stays where an area would be left with two points, or two lines would have the same two.
    let kept_lines: HashSet<u32> = b.lines.iter().map(|l| l.id).filter(|l| !one(&up, *l)).collect();
    let runs = runs_through(&net, &kept_lines, &mut cut, &rings);
    for (id, ring) in &mut rings {
        ring.retain(|p| !cut.contains(p));
        if ring.len() < 3 {
            let at = net.area(*id).and_then(|a| a.ring.first()).map_or([f64::NAN; 3], |p| net.at(*p));
            return no(format!("dissolving these would leave a face with two points at {}; dissolve fewer", point_text(&at)));
        }
    }

    let mut draft = Draft::of(b);
    // One line for each run, as near to it as a cubic comes.
    for run in &runs {
        let lines: Vec<_> = run.lines.iter().filter_map(|l| net.line_by(*l)).collect();
        draft.to.lines.retain(|l| !run.lines.contains(&l.id));
        let id = draft.line(run.ends[0], run.ends[1]);
        let straight = lines.iter().all(|l| l.straight);
        let c = run.joined(&net).filter(|_| !straight);
        draft.change_line(id, |l| {
            l.straight = straight;
            l.hard = lines.iter().any(|l| l.hard);
            l.steps = lines.iter().try_fold(0u16, |all, l| Some(all.saturating_add(l.steps?).min(crate::companion::body::MOST_STEPS)));
            l.handles = c.as_ref().map(|c| if l.ends[0] == run.ends[0] { handles(c) } else { handles(&turned(*c)) });
            l.held = !lines.iter().any(|l| l.has_own());
        });
    }
    let mut new_areas: Vec<(u32, Vec<u32>, Option<Sheet>)> = vec![];
    for (id, ring) in rings {
        let Some(members) = regions.get(&id) else {
            draft.change_area(id, |a| a.ring = ring);
            continue;
        };
        let sheet = Sheet::of(&net, members)?;
        for a in members {
            draft.parted(*a, vec![]);
        }
        new_areas.push((draft.area(&ring, None), members.clone(), sheet));
    }
    draft.swept();
    can_be(&draft.to)?;
    let after = draft.to.clone();
    let now = Net::of(&after)?;
    let mut want = Wanted::default();
    for (id, members, sheet) in &new_areas {
        let corners = now.corners(*id);
        let places = if corners.len() == 4 { corners.clone() } else { now.area(*id).map_or(vec![], |a| a.ring.clone()) };
        // The corner of the sheet that the new area begins at.
        let turn = sheet.as_ref().filter(|_| corners.len() == 4).and_then(|s| (0..4).find(|k| s.corners[*k] == corners[0]).filter(|t| (0..4).all(|k| s.corners[(k + t) % 4] == corners[k])));
        for (k, a) in members.iter().enumerate() {
            let from = match (sheet, turn) {
                (Some(s), Some(_)) => places.iter().map(|p| s.from_corner(k, s.corners.iter().position(|c| c == p).unwrap_or(0))).collect(),
                _ => {
                    let old = Surface::of(&net, *a)?;
                    places.iter().map(|p| old.named(old.found(&now.at(*p)))).collect()
                }
            };
            draft.went.areas.entry(*a).or_default().push(Piece { new: *id, from });
        }
        if let (Some(s), Some(turn)) = (sheet, turn) {
            want.areas.push((*id, Box::new(move |uv| s.at(turned_back(uv, turn)))));
        }
    }
    // Lines near the runs that got handles when the point was put there do without them again where the rules alone give their curve. A line's curve goes by its neighbors and
    // by what lies one line farther.
    let mut near: BTreeSet<u32> = runs.iter().flat_map(|r| r.ends).collect();
    for l in near.iter().flat_map(|p| net.lines_at(*p)).copied().collect::<Vec<_>>() {
        near.extend(net.line_by(l).map_or([0; 2], |l| l.ends));
    }
    let loose: BTreeSet<u32> = near.iter().flat_map(|p| net.lines_at(*p)).copied().collect();
    for l in loose.into_iter().filter_map(|l| after.lines.iter().find(|x| x.id == l)) {
        if net.line_by(l.id) == Some(l) && l.held && !l.straight {
            want.lines.push((l.id, curve(&net, l.id, l.ends[0]), true));
        }
    }
    let to = held_with(&net, draft.to, &[], want)?;
    let gone = b.lines.len().saturating_sub(kept_lines.len());
    let mut notes = vec![];
    if !regions.is_empty() {
        notes.push(format!("dissolved {}: {} became {}", count(gone, "edge", "edges"), count(inner.len(), "face", "faces"), regions.len()));
    }
    if !cut.is_empty() {
        notes.push(format!("{} gone", if cut.len() == 1 { "1 point is".to_owned() } else { format!("{} points are", cut.len()) }));
    }
    Ok(Changed { to, went: draft.went, notes })
}

fn root(up: &BTreeMap<u32, u32>, a: u32) -> Option<u32> {
    let mut r = *up.get(&a)?;
    while up[&r] != r {
        r = up[&r];
    }
    Some(r)
}

fn join(up: &mut BTreeMap<u32, u32>, a: u32, b: u32) {
    up.entry(a).or_insert(a);
    up.entry(b).or_insert(b);
    if let (Some(x), Some(y)) = (root(up, a), root(up, b)) {
        up.insert(x.max(y), x.min(y));
    }
}

/// The ring round some areas together.
fn outline(net: &Net, areas: &[u32]) -> Result<Vec<u32>, SohError> {
    let mut next: BTreeMap<u32, u32> = BTreeMap::new();
    let at = |p: u32| point_text(&net.at(p));
    let first = net.area(areas[0]).map_or(0, |a| a.ring[0]);
    for a in areas.iter().filter_map(|a| net.area(*a)) {
        for (k, p) in a.ring.iter().enumerate() {
            let q = a.ring[(k + 1) % a.ring.len()];
            let inside = net.line(*p, q).is_some_and(|l| net.beside(l.id).len() == 2 && net.beside(l.id).iter().all(|x| areas.contains(x)));
            if !inside && next.insert(*p, q).is_some() {
                return no(format!("the faces to dissolve touch each other only at {}; dissolve fewer", at(*p)));
            }
        }
    }
    let Some(start) = next.keys().next().copied() else {
        return no(format!("dissolving these would take in the whole closed surface round {}; leave some of it out", at(first)));
    };
    let mut ring = vec![start];
    while let Some(q) = next.remove(&ring[ring.len() - 1]).filter(|q| *q != start) {
        ring.push(q);
    }
    if let Some(p) = next.keys().next() {
        return no(format!("the faces go all the way round a hole, with its rim through {}, and a face can't have a hole in it; leave one of them out", at(*p)));
    }
    Ok(ring)
}

/// Lines that become one, through points that go.
struct Run {
    ends: [u32; 2],
    /// From the first end to the second.
    lines: Vec<u32>,
    points: Vec<u32>,
}

/// The runs of kept lines through the points that go. A point that can't go, as the line would have the points of another or end where it begins, is taken out of `cut`.
fn runs_through(net: &Net, kept: &HashSet<u32>, cut: &mut BTreeSet<u32>, rings: &BTreeMap<u32, Vec<u32>>) -> Vec<Run> {
    let lines_at = |p: u32| net.lines_at(p).iter().copied().filter(|l| kept.contains(l)).collect::<Vec<u32>>();
    // Points inside a region have no line left; those with more than two stay.
    let on_ring: HashSet<u32> = rings.values().flatten().copied().collect();
    cut.retain(|p| !on_ring.contains(p) || lines_at(*p).len() == 2);
    let other = |l: u32, p: u32| net.line_by(l).map_or(p, |l| if l.ends[0] == p { l.ends[1] } else { l.ends[0] });
    loop {
        let mut runs: Vec<Run> = vec![];
        let mut seen: HashSet<u32> = HashSet::new();
        let mut stays: Option<u32> = None;
        let mut pairs: HashSet<[u32; 2]> = HashSet::new();
        for l in net.body.lines.iter().filter(|l| kept.contains(&l.id) && !l.ends.iter().any(|p| cut.contains(p))) {
            pairs.insert([l.ends[0].min(l.ends[1]), l.ends[0].max(l.ends[1])]);
        }
        for p in cut.iter().copied().filter(|p| lines_at(*p).len() == 2) {
            if seen.contains(&p) {
                continue;
            }
            seen.insert(p);
            let two = lines_at(p);
            let mut walk = |first: u32| {
                let (mut lines, mut points, mut at) = (vec![first], vec![], other(first, p));
                while cut.contains(&at) && seen.insert(at) {
                    points.push(at);
                    let last = lines[lines.len() - 1];
                    let Some(on) = lines_at(at).into_iter().find(|l| *l != last) else { break };
                    lines.push(on);
                    at = other(on, at);
                }
                (lines, points, at)
            };
            let (mut back, mut before, from) = walk(two[0]);
            let (on, after, to) = walk(two[1]);
            if from == to || cut.contains(&from) || cut.contains(&to) || !pairs.insert([from.min(to), from.max(to)]) {
                stays = Some(p);
                break;
            }
            back.reverse();
            before.reverse();
            back.extend(on);
            before.push(p);
            before.extend(after);
            runs.push(Run { ends: [from, to], lines: back, points: before });
        }
        match stays {
            Some(p) => drop(cut.remove(&p)),
            None => return runs,
        }
    }
}

/// How two cubics that follow each other share the way of the one they were cut from, as the second's part for one of the first: by their handles where they run on, else
/// by their lengths. And whether they meet at a corner to the eye.
fn shared(a: &Cubic, b: &Cubic) -> (f64, bool) {
    let (p, q) = (sub(&a[3], &a[2]), sub(&b[1], &b[0]));
    let turn = dot(&unit(&way(a, 1.0)), &unit(&way(b, 0.0)));
    let by = length(&q) / length(&p);
    (if turn > 0.996 && by.is_finite() && by > 0.0 { by } else { long(b) / long(a) }, turn < 0.766)
}

impl Run {
    /// The one cubic for all its lines. None where they meet at a corner, which no cubic keeps: that line is left to the rules.
    fn joined(&self, net: &Net) -> Option<Cubic> {
        const N: u32 = 8;
        let mut at = self.ends[0];
        let mut parts: Vec<Cubic> = vec![];
        for l in &self.lines {
            parts.push(curve(net, *l, at));
            at = net.line_by(*l).map_or(at, |l| if l.ends[0] == at { l.ends[1] } else { l.ends[0] });
        }
        let mut wide = vec![1.0];
        for w in parts.windows(2) {
            let (by, corner) = shared(&w[0], &w[1]);
            if corner {
                return None;
            }
            wide.push(wide[wide.len() - 1] * by);
        }
        let all: f64 = wide.iter().sum();
        let mut from = 0.0;
        let mut places = vec![];
        for (c, w) in parts.iter().zip(&wide) {
            places.extend((0..=N).map(|k| f64::from(k) / f64::from(N)).map(|t| ((from + w * t) / all, spot(c, t))));
            from += w;
        }
        debug_assert_eq!(self.points.len() + 1, self.lines.len());
        Some(fitted(&parts[0][0], &parts[parts.len() - 1][3], &places))
    }
}

/// Four-sided areas side by side in columns and rows, as a ring or several leave them: one surface with `u` and `v` of its own.
struct Sheet {
    /// Its corners, as an area's.
    corners: [u32; 4],
    /// Where its columns and rows begin, and 1.
    columns: Vec<f64>,
    rows: Vec<f64>,
    /// The area in each column and row, by its place in the list given, and the corner of it that lies first there.
    cells: BTreeMap<(usize, usize), (usize, usize)>,
    surfaces: Vec<Surface>,
}

impl Sheet {
    /// None where they don't lie so.
    fn of(net: &Net, areas: &[u32]) -> Result<Option<Sheet>, SohError> {
        let sides: Vec<Vec<Vec<u32>>> = areas.iter().map(|a| net.sides(*a)).collect();
        if sides.iter().any(|s| s.len() != 4) {
            return Ok(None);
        }
        // Each area's place, column and row, and the side of it that lies lowest: from one to the next over whole sides.
        let mut at: BTreeMap<usize, (i64, i64, usize)> = BTreeMap::from([(0, (0, 0, 0))]);
        let mut todo = vec![0];
        while let Some(i) = todo.pop() {
            let (x, y, low) = at[&i];
            for k in 0..4 {
                let side = &sides[i][(low + k) % 4];
                let mut turned = side.clone();
                turned.reverse();
                let Some((j, s)) = (0..areas.len()).filter(|j| *j != i).find_map(|j| sides[j].iter().position(|l| *l == turned).map(|s| (j, s))) else {
                    if side.iter().any(|l| net.beside(*l).iter().filter(|a| areas.contains(a)).count() > 1) {
                        return Ok(None);
                    }
                    continue;
                };
                // The neighbor's side `s` lies on this side `k`: its lowest side is the one that then lies lowest.
                let to = ([0, 1, 0, -1][k] + x, [-1, 0, 1, 0][k] + y, (s + 4 - (k + 2) % 4) % 4);
                match at.get(&j) {
                    Some(there) if *there != to => return Ok(None),
                    Some(_) => {}
                    None => {
                        at.insert(j, to);
                        todo.push(j);
                    }
                }
            }
        }
        let (lx, ly) = (at.values().map(|p| p.0).min().unwrap_or(0), at.values().map(|p| p.1).min().unwrap_or(0));
        let cells: BTreeMap<(usize, usize), (usize, usize)> = at.iter().map(|(i, (x, y, low))| (((x - lx) as usize, (y - ly) as usize), (*i, *low))).collect();
        let (w, h) = (cells.keys().map(|c| c.0 + 1).max().unwrap_or(0), cells.keys().map(|c| c.1 + 1).max().unwrap_or(0));
        if at.len() != areas.len() || cells.len() != w * h || w * h != areas.len() {
            return Ok(None);
        }
        let all = Surfaces::of(net);
        // How wide the columns and rows are, by the lines along the first of each.
        let side = |c: (usize, usize), k: usize| {
            let (i, low) = cells[&c];
            let l = &sides[i][(low + k) % 4];
            let along = |line: u32| net.line_by(line).map_or([[0.0; 3]; 4], |x| all.curve(line, x.ends[usize::from(!net.goes_along(areas[i], line))]));
            (along(l[0]), along(l[l.len() - 1]))
        };
        let starts = |ways: Vec<(Cubic, Cubic)>| {
            let mut wide = vec![1.0];
            for w in ways.windows(2) {
                wide.push(wide[wide.len() - 1] * shared(&w[0].1, &w[1].0).0);
            }
            let all: f64 = wide.iter().sum();
            let mut out = vec![0.0];
            for x in &wide {
                out.push(out[out.len() - 1] + x / all);
            }
            let last = out.len() - 1;
            out[last] = 1.0;
            out
        };
        let columns = starts((0..w).map(|x| side((x, 0), 0)).collect());
        // The left side runs down: up along it is the other way round.
        let up = |c: (Cubic, Cubic)| (turned(c.1), turned(c.0));
        let rows = starts((0..h).map(|y| up(side((0, y), 3))).collect());
        let corner = |x: usize, y: usize, k: usize| {
            let (i, low) = cells[&(x, y)];
            net.corners(areas[i])[(low + k) % 4]
        };
        let corners = [corner(0, 0, 0), corner(w - 1, 0, 1), corner(w - 1, h - 1, 2), corner(0, h - 1, 3)];
        let surfaces = areas.iter().map(|a| Surface::one(&all, *a)).collect::<Result<_, _>>()?;
        Ok(Some(Sheet { corners, columns, rows, cells, surfaces }))
    }

    fn at(&self, [u, v]: Vec2) -> Vec3 {
        let cell = |l: &[f64], x: f64| (1..l.len() - 1).rev().find(|k| x >= l[*k]).unwrap_or(0);
        let (x, y) = (cell(&self.columns, u), cell(&self.rows, v));
        let local = [(u - self.columns[x]) / (self.columns[x + 1] - self.columns[x]), (v - self.rows[y]) / (self.rows[y + 1] - self.rows[y])];
        let (i, low) = self.cells[&(x, y)];
        self.surfaces[i].at(turned_back(local, low))
    }

    /// The `u`, `v` of one of the sheet's corners on its `k`th area, past that area's rim where it lies beyond.
    fn from_corner(&self, k: usize, corner: usize) -> Vec2 {
        let [u, v]: Vec2 = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]][corner];
        let Some(((x, y), (_, low))) = self.cells.iter().find(|c| c.1 .0 == k) else { return [u, v] };
        let local = [(u - self.columns[*x]) / (self.columns[x + 1] - self.columns[*x]), (v - self.rows[*y]) / (self.rows[y + 1] - self.rows[*y])];
        turned_back(local, *low)
    }
}
