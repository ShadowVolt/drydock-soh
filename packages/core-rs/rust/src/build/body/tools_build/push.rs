// SPDX-License-Identifier: MIT
//! Push-pull on a net: the picked areas out or in, with walls between where they were and where they are.
//!
//! - **Each area goes square to itself,** by the mean way it faces, so one area goes along as it is and its curves with it. A point that several picked areas share goes so
//!   that each of them moves by the distance, as on a part without a net (build/hull/push_pull.rs `corner_move`). Or all of them go one way in the ship.
//! - **The rim's lines keep their curve** and are copied onto the new rim; the walls between are straight across. Old rim and new are hard. A wall's corner is hard where the
//!   rim has one of more than 40 degrees, or soft all round with walls 'smooth'.
//! - **Where the way lies in the area beside,** a flat one or one straight along the way, that area slides or stretches instead and no wall grows. So the top of a box pulled up
//!   makes a taller box, and pushing it in doesn't fold its sides.
//! - **With `segment`** that is so only where the area lies ahead of the way: a wall there would stand inside the body. One that runs straight on behind it stays as it is, and a
//!   wall goes on from it. The rim between them is hard as every old rim is, so the lines of the body end there and stay as they are when the new end is made smaller.
//! - **Refused** are a way along the rim, one that flattens the area beside, a wall that would stand inside or outside of the body, and one that runs into its other side.

use super::sheet::{angle, as_ring_goes, at, carried, facing, is_level, middle, turned, tangled, way, Sheet};
use super::work::{count, inner_of, said, sharp, Region, Work};
use super::super::draft::let_go;
use super::super::net::{way_by, Net, OnLine, Pick};
use super::super::patch::{AreaKind, Surfaces};
use super::super::skin::skin;
use super::super::draft::point_in;
use super::super::went::Changed;
use crate::build::hull::frames::point_text;
use crate::build::hull::kernel::edge_crossing;
use crate::build::hull::push_pull::{corner_move, metres, metres_below, settled, PushPullOptions, PushPullOptionsResult, MAX_CREASE_STRETCH};
use crate::build::shapes::MIN_EDGE_FT;
use crate::companion::body::BodyDrawing;
use crate::format::errors::SohError;
use crate::js::jsmath::atan2;
use crate::js::jsnum::{js_round, to_js_string};
use crate::model::mat4::apply_point;
use crate::vec3::{add, add_scaled, cross, distance, dot, length, lerp, scale, sub, unit_recip_or_zero as unit, Vec3};
use std::collections::{HashMap, HashSet};
use std::f64::consts::TAU;

/// A way lies in an area beside when it leaves its plane by no more than this, as a share of itself.
const ALONG: f64 = 1e-4;
/// The most places from which the way ahead is looked along.
const LOOKS: usize = 64;

pub(super) fn pushed(b: &BodyDrawing, pick: &Pick, o: &PushPullOptions) -> Result<Changed, SohError> {
    let o = settled(o, "push-pull")?;
    let net = Net::of(b)?;
    let areas = pick.all().areas;
    let region = Region::of(&net, &areas, "walls")?;
    let mut work = Work::of(b, &net);
    let all = work.all.clone();
    let ways = ways_of(&all, pick, &region, &o)?;
    let slid = Beside { all: &all, net: &net, region: &region, ways: &ways, segment: o.segment };
    clear_ahead(b, &mut work, &slid, &o)?;

    // Where each point of the rim goes: along with what lies beside it, or to a copy of itself.
    let mut to: HashMap<u32, u32> = HashMap::new();
    let mut on_line: HashMap<u32, u32> = HashMap::new();
    for r in &region.rim {
        let p = r.ends[0];
        let by = ways[&p];
        let far = add(&net.at(p), &by);
        if slid.takes(p) {
            slid.not_past(p, None, &o)?;
            to.insert(p, p);
            continue;
        }
        // On a line that goes the same way the copy is a point of that line.
        let new = match slid.line_along(p) {
            Some((l, x)) => {
                slid.not_past(p, Some(x), &o)?;
                on_line.insert(p, l);
                let share = length(&by) / distance(&net.at(p), &net.at(x));
                let first = net.line_by(l).is_some_and(|l| l.ends[0] == p);
                point_in(&net, &mut work.draft, OnLine { line: l, at: if first { share } else { 1.0 - share } })?
            }
            None => work.point(far),
        };
        to.insert(p, new);
    }
    let goes = |p: u32| to.get(&p).copied().unwrap_or(p);

    // The lines of the pick, each with the curve it had.
    let mut done = HashSet::new();
    for a in &region.areas {
        for l in net.lines_of(*a) {
            if region.rim.iter().any(|r| r.line == l) || !done.insert(l) {
                continue;
            }
            let Some(ends) = net.line_by(l).map(|l| l.ends) else { continue };
            let c = all.curve(l, ends[0]);
            work.retie(l, ends.map(goes), carried(&c, &ways[&ends[0]], &ways[&ends[1]]));
        }
    }
    let mut walls = 0;
    let mut slides = 0;
    for r in &region.rim {
        let [p, q] = r.ends;
        let (new_p, new_q) = (goes(p), goes(q));
        let c = as_ring_goes(&all, r.area, r.line);
        let moved = carried(&c, &ways[&p], &ways[&q]);
        // The upright lines, whether a wall ends at them or two areas that slid.
        for (x, new_x) in [(p, new_p), (q, new_q)] {
            if x != new_x && !on_line.contains_key(&x) {
                let up = work.draft.line(x, new_x);
                let hard = !o.smooth && turn_at(&all, &region, x) > sharp();
                work.draft.change_line(up, |l| (l.straight, l.hard) = (true, hard));
            }
        }
        if let Some(n) = slid.slides(r.line) {
            slides += 1;
            if (new_p, new_q) == (p, q) {
                let other_way = net.line_by(r.line).is_some_and(|l| l.ends[0] != p);
                work.retie(r.line, if other_way { [q, p] } else { [p, q] }, if other_way { turned(moved) } else { moved });
                continue;
            }
            work.line_like(new_p, new_q, moved, r.line);
            // The area beside takes in what would have been the wall.
            let own = |x: u32| on_line.get(&x).is_some_and(|l| net.lines_of(n).contains(l));
            let mut round: Vec<u32> = if new_q == q || own(q) { vec![new_q] } else { vec![q, new_q] };
            round.extend(if new_p == p || own(p) { vec![new_p] } else { vec![new_p, p] });
            work.draft.change_area(n, |a| {
                let k = a.ring.iter().position(|x| *x == p).unwrap_or(0);
                a.ring.rotate_left(k);
                a.ring.retain(|x| ![p, q, new_p, new_q].contains(x));
                a.ring.extend(round);
            });
            continue;
        }
        let (pp, qq) = (net.at(p), net.at(q));
        if is_level(&c) && [(p, new_p, pp), (q, new_q, qq)].iter().any(|x| angle_between_lines(&ways[&x.0], &sub(&qq, &pp)) < 0.01) {
            return said(format!("the move runs along the edge of the selection at {}, so the wall there would have no width; move at an angle to that edge", point_text(&lerp(&pp, &qq, 0.5))));
        }
        walls += 1;
        let new = work.line_like(new_p, new_q, moved, r.line);
        for l in [r.line, new] {
            work.draft.change_line(l, |l| l.hard = true);
        }
        work.may_turn(p);
        work.may_turn(q);
        work.draft.area(&[p, q, new_q, new_p], Some(r.area));
    }
    // The picked areas themselves, and the points inside.
    for a in &region.areas {
        work.draft.change_area(*a, |a| a.ring.iter_mut().for_each(|p| *p = goes(*p)));
        let corners = net.corners(*a);
        if let Some(p) = all.patch(*a).filter(|_| corners.len() == 4 && all.kind(*a) != AreaKind::Flat) {
            let by: Vec<Vec3> = corners.iter().map(|p| ways[p]).collect();
            // Between the corners the ways are mixed as the four inner points lie: a third or two thirds along.
            let mixed = |u: f64, v: f64| lerp(&lerp(&by[0], &by[1], u), &lerp(&by[3], &by[2], u), v);
            const T: f64 = 1.0 / 3.0;
            let has = inner_of(&net, &p);
            work.keeps(*a, [add(&has[0], &mixed(T, T)), add(&has[1], &mixed(2.0 * T, T)), add(&has[2], &mixed(2.0 * T, 2.0 * T)), add(&has[3], &mixed(T, 2.0 * T))]);
        }
    }
    let stayed: HashSet<u32> = to.iter().filter(|(p, new)| p != new).map(|(p, _)| *p).collect();
    for (p, by) in &ways {
        if !stayed.contains(p) {
            work.free.push(*p);
            work.draft.change_point(*p, |x| x.at = add(&x.at, by));
        }
    }
    work.free.sort_unstable();
    slid.let_go(&mut work, &stayed);
    // What slid or took in a wall lies on its old plane further than before: its picture stays as large as it was.
    let beside: HashSet<u32> = region.rim.iter().flat_map(|r| net.areas_at(r.ends[0])).filter(|a| !region.has(*a)).collect();
    for a in &net.body.areas {
        let ring = work.draft.to.areas.iter().find(|x| x.id == a.id).map(|x| &x.ring);
        if beside.contains(&a.id) && all.kind(a.id) != AreaKind::Smooth && (ring != Some(&a.ring) || a.ring.iter().any(|p| ways.contains_key(p) && !stayed.contains(p))) {
            work.lies_on_itself(a.id);
        }
    }
    slid.still_whole(&work, &o)?;

    let (s, far) = (if o.distance < 0.0 { -1.0 } else { 1.0 }, metres(o.distance, None));
    let went = match &o.direction {
        Some(d) => format!("moved {far} along {}", point_text(&d.map(|x| s * x + 0.0))),
        None => format!("went {} by {far}", if s > 0.0 { "out" } else { "in" }),
    };
    let grew = if walls > 0 { format!("{} grew", count(walls, "wall")) } else { "no wall grew".to_owned() };
    let beside = if slides > 0 { "; what lies in the way of the move beside them slid along instead" } else { "" };
    work.done(vec![format!("{} {went}, and {grew}{beside}", count(areas.len(), "area"))])
}

fn angle_between_lines(a: &Vec3, b: &Vec3) -> f64 {
    angle(a, b).min(angle(&scale(a, -1.0), b))
}

/// How far the rim turns at one of its points.
fn turn_at(all: &Surfaces, region: &Region, p: u32) -> f64 {
    let [out, arrives] = region.at[&p].map(|i| region.rim[i]);
    angle(&way(&as_ring_goes(all, arrives.area, arrives.line), 1.0), &way(&as_ring_goes(all, out.area, out.line), 0.0))
}

/// Where each point of the pick goes.
fn ways_of(all: &Surfaces, pick: &Pick, region: &Region, o: &PushPullOptionsResult) -> Result<HashMap<u32, Vec3>, SohError> {
    let net = all.net;
    // By areas: the way it goes, a unit long along a direction, and which side it is on.
    let mut by_area: HashMap<u32, Vec3> = HashMap::new();
    let flipped = |v: &Vec3| pick.across.as_ref().map_or(*v, |m| way_by(m, v));
    for a in &region.areas {
        let w = match &o.direction {
            None => {
                let n = facing(all, *a);
                if !(length(&n) > 1e-9) {
                    return said(format!("the face at {} faces no way, so it can't go out or in; move it along one direction", point_text(&middle(net, *a))));
                }
                unit(&n)
            }
            Some(d) if pick.image.areas.contains(a) => flipped(d),
            Some(d) => *d,
        };
        by_area.insert(*a, w);
    }
    let own: HashSet<u32> = pick.own.areas.iter().copied().collect();
    let image: HashSet<u32> = pick.image.areas.iter().copied().collect();
    let mut out: HashMap<u32, Vec3> = HashMap::new();
    for p in region.areas.iter().flat_map(|a| net.area(*a).map_or(&[][..], |a| &a.ring)) {
        if out.contains_key(p) {
            continue;
        }
        let at = net.at(*p);
        let here: Vec<u32> = net.areas_at(*p).into_iter().filter(|a| region.has(*a)).collect();
        let mut by = if let Some(d) = &o.direction {
            // Between the two sides, and on what is its own mirror image, what they have in common.
            let (one, other) = (here.iter().any(|a| own.contains(a)), here.iter().any(|a| image.contains(a)));
            let w = if one && !other { *d } else if other && !one { flipped(d) } else { scale(&add(d, &flipped(d)), 0.5) };
            scale(&w, o.distance)
        } else {
            let mut ns: Vec<Vec3> = vec![];
            for a in &here {
                if !ns.iter().any(|n| dot(n, &by_area[a]) > 1.0 - 1e-12) {
                    ns.push(by_area[a]);
                }
            }
            let by = corner_move(&ns, o.distance);
            let times = length(&by) / o.distance.abs();
            if !(times <= MAX_CREASE_STRETCH * (1.0 + 1e-9)) {
                let times = if times.is_finite() { to_js_string(js_round(times)) } else { "endlessly many".to_owned() };
                return said(format!(
                    "the faces round the corner at {} meet at too sharp a crease to move together: it would go {times} times as far as they do, past the {MAX_CREASE_STRETCH} allowed; leave out the faces on one side of the crease, or move them along one direction",
                    point_text(&at)
                ));
            }
            by
        };
        // A point on the mirror's plane stays on it.
        if let Some(m) = &pick.across {
            if distance(&apply_point(m, &at), &at) < 1e-9 {
                by = scale(&add(&by, &way_by(m, &by)), 0.5);
            }
        }
        if !(length(&by) > MIN_EDGE_FT) {
            return said(format!("the point at {} would hardly move; move the faces further, or another way", point_text(&at)));
        }
        out.insert(*p, by);
    }
    Ok(out)
}

/// What lies round the pick, and whether it can go along.
struct Beside<'a, 'n> {
    all: &'a Surfaces<'n, 'n>,
    net: &'a Net<'n>,
    region: &'a Region,
    ways: &'a HashMap<u32, Vec3>,
    /// Whether a wall grows from what lies behind the way.
    segment: bool,
}

impl Beside<'_, '_> {
    fn outside(&self, line: u32) -> Option<u32> {
        self.net.beside(line).iter().copied().find(|a| !self.region.has(*a))
    }

    /// Whether an area holds the way a point goes: in its plane, or along a straight line of its own there.
    fn holds(&self, area: u32, point: u32) -> bool {
        let by = self.ways[&point];
        match self.all.kind(area) {
            AreaKind::Flat => dot(&unit(&facing(self.all, area)), &by).abs() <= ALONG * length(&by),
            AreaKind::OneWay => self.net.lines_at(point).iter().any(|l| self.net.beside(*l).contains(&area) && !self.region.rim.iter().any(|r| r.line == *l) && self.runs_along(*l, &by)),
            AreaKind::Smooth => false,
        }
    }

    fn runs_along(&self, line: u32, by: &Vec3) -> bool {
        let Some(ends) = self.net.line_by(line).map(|l| l.ends) else { return false };
        let chord = sub(&self.net.at(ends[1]), &self.net.at(ends[0]));
        length(&cross(&unit(&chord), &unit(by))) <= ALONG && is_level(&self.all.curve(line, ends[0]))
    }

    /// The area beside a rim line that slides or stretches with it.
    fn slides(&self, line: u32) -> Option<u32> {
        let ends = self.net.line_by(line)?.ends;
        self.outside(line).filter(|a| ends.iter().all(|p| self.holds(*a, *p)) && !(self.segment && self.is_behind(*a, line, &ends)))
    }

    /// Whether an area runs back from one of its lines, against the way the line goes.
    fn is_behind(&self, area: u32, line: u32, ends: &[u32; 2]) -> bool {
        let into = cross(&facing(self.all, area), &way(&as_ring_goes(self.all, area, line), 0.5));
        dot(&into, &add(&self.ways[&ends[0]], &self.ways[&ends[1]])) < 0.0
    }

    /// Whether a point of the rim goes itself, as all that lies round it outside can go along.
    fn takes(&self, p: u32) -> bool {
        self.region.at[&p].iter().all(|i| self.slides(self.region.rim[*i].line).is_some()) && self.net.areas_at(p).into_iter().filter(|a| !self.region.has(*a)).all(|a| self.holds(a, p))
    }

    /// The lines outside of the pick that leave a point the way it goes, with their other ends.
    fn lines_ahead(&self, p: u32) -> impl Iterator<Item = (u32, u32)> + '_ {
        let by = self.ways[&p];
        self.net.lines_at(p).iter().copied().filter(|l| self.net.beside(*l).iter().all(|a| !self.region.has(*a))).filter_map(move |l| {
            let ends = self.net.line_by(l)?.ends;
            let x = if ends[0] == p { ends[1] } else { ends[0] };
            (self.runs_along(l, &by) && dot(&sub(&self.net.at(x), &self.net.at(p)), &by) > 0.0).then_some((l, x))
        })
    }

    fn line_along(&self, p: u32) -> Option<(u32, u32)> {
        self.lines_ahead(p).next()
    }

    /// Refuses a way that goes to the end of a line it runs along, or past it.
    fn not_past(&self, p: u32, only: Option<u32>, o: &PushPullOptionsResult) -> Result<(), SohError> {
        for (_, x) in self.lines_ahead(p).filter(|l| only.is_none_or(|x| x == l.1)) {
            // One whose other end goes along as well keeps its length.
            if self.ways.contains_key(&x) {
                continue;
            }
            let (room, by) = (distance(&self.net.at(p), &self.net.at(x)), length(&self.ways[&p]));
            if !(by < room - MIN_EDGE_FT) {
                let share = room / by;
                let (text, _) = metres_below(o.distance * share);
                let verb = verb_of(o);
                return said(format!("{} would flatten the face beside it at {}; {verb} less than {text}", moving(o), point_text(&lerp(&self.net.at(p), &self.net.at(x), 0.5))));
            }
        }
        Ok(())
    }

    /// Lines at a point that went, held by a tool, go by the rules again unless both ends went alike: as when points are moved (tools_move.rs `moved`).
    fn let_go(&self, work: &mut Work, stayed: &HashSet<u32>) {
        let by = |p: u32| if stayed.contains(&p) { [0.0; 3] } else { self.ways.get(&p).copied().unwrap_or([0.0; 3]) };
        let_go(&mut work.draft.to, |l| by(l.ends[0]) != by(l.ends[1]));
    }

    /// Refuses where a flat area that slid along was folded over.
    fn still_whole(&self, work: &Work, o: &PushPullOptionsResult) -> Result<(), SohError> {
        let near: HashSet<u32> = self.region.rim.iter().flat_map(|r| self.net.areas_at(r.ends[0])).filter(|a| !self.region.has(*a)).collect();
        let at: HashMap<u32, Vec3> = work.draft.to.points.iter().map(|p| (p.id, p.at)).collect();
        for a in work.draft.to.areas.iter().filter(|a| near.contains(&a.id) && self.all.kind(a.id) == AreaKind::Flat) {
            let sheet = Sheet::of(self.all, a.id)?;
            let round: Vec<_> = a.ring.iter().map(|p| sheet.place(&at[p], None)).collect();
            // A straight outline can be told by its points; one that is bent has its bends going along.
            let bent = self.net.lines_of(a.id).iter().any(|l| !is_level(&as_ring_goes(self.all, a.id, *l)));
            if !bent && tangled(&round, 1e-6) {
                return said(format!("{} would fold the face beside it at {}; try a smaller distance", moving(o), point_text(&middle(self.net, a.id))));
            }
        }
        Ok(())
    }
}

fn verb_of(o: &PushPullOptionsResult) -> &'static str {
    if o.direction.is_some() { "move" } else if o.distance < 0.0 { "push" } else { "pull" }
}

fn moving(o: &PushPullOptionsResult) -> String {
    let far = metres(o.distance, None);
    match &o.direction {
        Some(d) => format!("moving {far} along {}", point_text(&scale(d, if o.distance < 0.0 { -1.0 } else { 1.0 }).map(|x| x + 0.0))),
        None if o.distance < 0.0 => format!("pushing {far} in"),
        None => format!("pulling {far} out"),
    }
}

/// Refuses a wall that would stand on the wrong side of the skin beside it, and a way that runs into another part of the body.
fn clear_ahead(b: &BodyDrawing, work: &mut Work, slid: &Beside, o: &PushPullOptionsResult) -> Result<(), SohError> {
    let (net, region, ways) = (slid.net, slid.region, slid.ways);
    for r in &region.rim {
        let Some(n) = slid.outside(r.line).filter(|_| slid.slides(r.line).is_none()) else { continue };
        let (mine, other) = (work.sheet(r.area)?, work.sheet(n)?);
        for t in [0.1, 0.5, 0.9] {
            let by = lerp(&ways[&r.ends[0]], &ways[&r.ends[1]], t);
            let (inward, face) = (mine.inward(r.line, t), mine.normal(&mine.rim(r.line, t)));
            // Angles round the line, from the pick's own skin through the outside: to the skin beside it, and to the way it goes.
            let round = |v: &Vec3| (atan2(dot(v, &face), dot(v, &inward)) + TAU) % TAU;
            let (beside, goes) = (round(&other.inward(r.line, 1.0 - t)), round(&by));
            if (goes - beside).abs() > 1e-3 && (goes < TAU / 2.0) != (goes < beside) {
                let place = point_text(&at(mine.line(r.line), t));
                let side = if goes < TAU / 2.0 { "inside" } else { "outside" };
                return said(format!("{} would put a wall {side} of the body at {place}, as the face beside it leans over the way; move along another direction, or move its points", moving(o)));
            }
        }
    }
    // From places all over the pick, along the way each goes.
    let skin = skin(b)?;
    let pos = skin.faces.shape.pos.view();
    let (mut from, mut others): (Vec<(Vec3, Vec3)>, Vec<[Vec3; 3]>) = (vec![], vec![]);
    for (f, of) in skin.of.iter().enumerate() {
        for t in pos.tris_of(skin.faces.tris(f as u32)) {
            let t = t.map(|p| *p);
            if !region.has(of.area) {
                others.push(t);
                continue;
            }
            let ring = net.area(of.area).map_or(&[][..], |a| &a.ring);
            let by = scale(&ring.iter().fold([0.0; 3], |s, p| add(&s, &ways[p])), 1.0 / ring.len().max(1) as f64);
            let centre = scale(&add(&add(&t[0], &t[1]), &t[2]), 1.0 / 3.0);
            from.push((centre, by));
            from.extend(t.iter().map(|p| (lerp(p, &centre, 0.1), by)));
        }
    }
    let every = from.len().div_ceil(LOOKS).max(1);
    let mut nearest: Option<(f64, Vec3)> = None;
    for (p, by) in from.iter().step_by(every) {
        let (start, end) = (add_scaled(p, by, 1e-6), add(p, by));
        for t in &others {
            let Some(x) = edge_crossing(&start, &end, t) else { continue };
            let hit = add(&add(&scale(&t[0], x.w[0]), &scale(&t[1], x.w[1])), &scale(&t[2], x.w[2]));
            let share = distance(p, &hit) / length(by);
            if nearest.is_none_or(|n| share < n.0) {
                nearest = Some((share, hit));
            }
        }
    }
    if let Some((share, hit)) = nearest {
        return said(format!("{} runs into another side of the body at {}; {} less than {}", moving(o), point_text(&hit), verb_of(o), metres_below(o.distance * share).0));
    }
    Ok(())
}
