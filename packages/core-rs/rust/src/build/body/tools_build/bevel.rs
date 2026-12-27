// SPDX-License-Identifier: MIT
//! Bevel on a net: each picked line made a strip whose two rims lie on the areas beside it, a width from the line on the skin (rim.rs).
//!
//! - **It takes the lines that are picked.** Where one goes on into another that is picked, so does the strip, over any number of areas; the two share the line across.
//! - **At each point** the lines round it that aren't picked are cut where the strips beside them come to lie. Where three picked lines or more meet, an area closes the corner, also
//!   between two whose areas leave several lines on one side.
//! - **Where one picked line ends:** at a point with two other lines the strip ends on the area across, as at the end of a box's edge. At a point with more, or where the edge goes on
//!   unpicked, the point stays and a small area closes the strip off, square to the line. Where the skin is flat across there, the strip simply ends in it.
//! - **A chamfer or one segment** is flat across, and its lines are hard where the areas meet at more than 40 degrees. Else the strip leaves both areas the way they go, round, with
//!   soft rims; so many segments are so many steps of the lines across.

use super::rim::{stands, widest, Corners, End};
use super::sheet::{angle, arc, at, facing, is_level, plain, part, through, way, Cubic};
use super::work::{after, before, count, said, Stop, Work};
use super::super::net::{Net, Pick};
use super::super::went::Changed;
use crate::build::hull::bevel::checks::width_is;
use crate::build::hull::bevel::common::{checked, BevelOptions, MIN_BEND_DEG};
use crate::build::hull::frames::point_text;
use crate::build::hull::inset::{mm_text, mm_to_ft, with_a};
use crate::build::hull::kernel::{snap_text, SNAP_FT};
use crate::build::hull::push_pull::metres;
use crate::companion::body::BodyDrawing;
use crate::format::errors::SohError;
use crate::js::jsnum::to_js_string;
use crate::vec3::{add_scaled, distance, dot, length, scale, sub, unit_recip_or_zero as unit, Vec3};
use std::collections::{HashMap, HashSet};

/// Two lines at a point that open wider than this have no place between them that lies a width from one and on the other: 150 degrees.
const TOO_OPEN: f64 = 2.617_993_877_991_494;
/// A skin is flat across at the end of a strip from here on: 170 degrees.
const FLAT_ACROSS: f64 = 2.967_059_728_390_36;

/// How a strip is made across.
#[derive(Clone, Copy)]
struct Shape {
    flat: bool,
    steps: Option<u16>,
}

pub(super) fn bevelled(b: &BodyDrawing, pick: &Pick, o: &BevelOptions) -> Result<Changed, SohError> {
    let o = checked(o, "bevel")?;
    let net = Net::of(b)?;
    let lines = pick.all().lines;
    if lines.is_empty() {
        return said("no edge is selected; select at least one".to_owned());
    }
    let this = with_a(&metres(o.width, None));
    if o.width < SNAP_FT {
        return said(format!("{this} bevel is too narrow: its strip would be under {} across", snap_text()));
    }
    let shape = Shape { flat: !o.round || o.segments == Some(1.0), steps: o.segments.filter(|_| o.round).map(|n| n as u16) };
    let mut first = Work::of(b, &net);
    for l in &lines {
        let place = point_text(&at(&first.all.curve(*l, net.line_by(*l).map_or(0, |l| l.ends[0])), 0.5));
        if net.beside(*l).len() < 2 {
            return said(format!("the edge at {place} is on an open rim, with a face on one side only; there is no second face to bevel to"));
        }
        if lean(&mut first, *l, &[0.02, 0.25, 0.5, 0.75, 0.98])? < MIN_BEND_DEG.to_radians() {
            return said(format!("the faces at {place} are flat across this edge; there is nothing to bevel"));
        }
    }
    let build = |w: f64| -> Result<Work, Stop> {
        let mut work = first.fresh();
        stripped(&mut work, &lines, w, shape)?;
        Ok(work)
    };
    match build(o.width) {
        Ok(work) => {
            let how = match (o.round, o.segments) {
                (false, _) => "chamfered".to_owned(),
                (true, None) => "rounded".to_owned(),
                (true, Some(n)) => format!("rounded in {}", count(n as usize, "segment")),
            };
            let mut notes = vec![format!("{} {} {how} by {}", count(lines.len(), "line"), if lines.len() == 1 { "was" } else { "were" }, metres(o.width, None))];
            let stops = goes_on(&mut first, &lines)?;
            if let Some(p) = stops.first() {
                let more = if stops.len() > 1 { format!(" and at {}", count(stops.len() - 1, "more place")) } else { String::new() };
                notes.push(format!("the bevel stops at {}{more}, where the edge goes on; select the whole edge to go on with it", point_text(p)));
            }
            work.done(notes)
        }
        Err(Stop::Said(e)) => Err(e),
        Err(Stop::Wide(p)) => {
            let base = format!("{this} bevel is wider than there is room for at {}", point_text(&p));
            Err(match widest(o.width, &|w| build(w).is_ok(), &|w| build(w).is_ok_and(|x| stands(x.done(vec![])))) {
                Some(mm) => SohError::with_suggest(format!("{base}; the widest that fits is about {}", mm_text(mm)), width_is(mm_to_ft(mm))),
                None => SohError::new(format!("{base}; leave that edge out")),
            })
        }
    }
}

/// The most that the two areas beside a line lean from each other at some of its places, in radians.
fn lean(work: &mut Work, line: u32, places: &[f64]) -> Result<f64, SohError> {
    let [a, b] = *work.net.beside(line) else { return Ok(0.0) };
    let (a, b) = (work.sheet(a)?, work.sheet(b)?);
    Ok(places.iter().fold(0.0, |most, t| angle(&a.normal(&a.rim(line, *t)), &b.normal(&b.rim(line, 1.0 - t))).max(most)))
}

/// Where a picked line goes on as an edge into one that isn't picked.
fn goes_on(work: &mut Work, lines: &[u32]) -> Result<Vec<Vec3>, SohError> {
    let net = work.net;
    let mut out = vec![];
    for l in lines {
        for p in net.line_by(*l).map_or([0; 2], |l| l.ends) {
            if let Some(next) = net.runs_on(*l, p).filter(|n| !lines.contains(n)) {
                if lean(work, next, &[0.25, 0.5, 0.75])? >= MIN_BEND_DEG.to_radians() {
                    out.push(net.at(p));
                }
            }
        }
    }
    Ok(out)
}

pub(super) fn sharper(net: &Net, deg: f64, within: Option<&[Vec3; 2]>) -> Result<Vec<u32>, SohError> {
    const EDGE: f64 = 1e-5;
    let inside = |p: u32| within.is_none_or(|[lo, hi]| net.at(p).iter().zip(lo.iter().zip(hi)).all(|(x, (lo, hi))| *x >= lo - EDGE && *x <= hi + EDGE));
    let mut work = Work::of(net.body, net);
    let mut out = vec![];
    for l in &net.body.lines {
        if l.ends.iter().all(|p| inside(*p)) && lean(&mut work, l.id, &[0.5])?.to_degrees() > deg {
            out.push(l.id);
        }
    }
    if out.is_empty() {
        let place = within.map_or(String::new(), |[lo, hi]| format!(" inside the box from {} to {}", point_text(lo), point_text(hi)));
        let larger = if within.is_some() { " or make the box larger" } else { "" };
        return said(format!("no edge{place} bends more than {} degrees; lower sharperThanDeg{larger}", to_js_string(deg)));
    }
    Ok(out)
}

// ------------------------------------------------------------------ what is made

/// A line at a point, and the area that lies counterclockwise of it, seen from outside. None where the body is open there.
#[derive(Clone, Copy)]
struct Spoke {
    line: u32,
    area: Option<u32>,
}

/// The lines round a point, counterclockwise.
fn around(net: &Net, p: u32) -> Result<Vec<Spoke>, SohError> {
    let begins = |l: u32| net.beside(l).iter().copied().find(|a| after(net, *a, p) == Some(l));
    let all = net.lines_at(p);
    // At an open rim it begins with the line that has nothing clockwise of it.
    let first = all.iter().copied().find(|l| net.beside(*l).len() == 1 && begins(*l).is_some()).or(all.first().copied());
    let mut out: Vec<Spoke> = vec![];
    let mut line = first;
    while let Some(l) = line {
        let area = begins(l);
        out.push(Spoke { line: l, area });
        line = area.and_then(|a| before(net, a, p)).filter(|l| !out.iter().any(|s| s.line == *l));
    }
    if out.len() != all.len() {
        return said(format!("the body touches itself at the point {}, so an edge can't be beveled there", point_text(&net.at(p))));
    }
    Ok(out)
}

/// The two new points at an end of a strip: beside the area that lies counterclockwise of its line there, and beside the other. `through`: the old point stays between them, on
/// the strip's end.
#[derive(Clone, Copy)]
struct Tail {
    after: u32,
    before: u32,
    through: bool,
}

struct Making<'w, 'n> {
    work: &'w mut Work<'n>,
    corners: Corners,
    w: f64,
    shape: Shape,
    /// From each new point, the way toward the line it was cut back from.
    leads: HashMap<u32, Vec3>,
    tails: HashMap<(u32, u32), Tail>,
    across: HashSet<[u32; 2]>,
}

fn stripped(work: &mut Work, lines: &[u32], w: f64, shape: Shape) -> Result<(), Stop> {
    let net = work.net;
    let cut: HashSet<u32> = lines.iter().copied().collect();
    let mut m = Making { work, corners: Corners::default(), w, shape, leads: HashMap::new(), tails: HashMap::new(), across: HashSet::new() };
    let mut seen = HashSet::new();
    for p in lines.iter().flat_map(|l| net.line_by(*l).map_or([0; 2], |l| l.ends)).filter(|p| seen.insert(*p)) {
        let spokes = around(net, p)?;
        let picked: Vec<usize> = (0..spokes.len()).filter(|i| cut.contains(&spokes[*i].line)).collect();
        match picked[..] {
            [i] => m.ends_at(p, &spokes, i)?,
            _ => m.meets_at(p, &spokes, &cut, picked.len())?,
        }
    }
    m.corners.retie(m.work)?;
    let mut rims = vec![];
    for a in &net.body.areas {
        if a.ring.iter().any(|p| m.corners.for_point.contains_key(&(a.id, *p))) {
            rims.extend(m.corners.cut_back(m.work, a.id, &|l| cut.contains(&l), &|_| true, w)?.into_iter().map(|s| [s.from, s.to]));
        }
    }
    for l in lines {
        let (Some(ends), &[a, b]) = (net.line_by(*l).map(|l| l.ends), net.beside(*l)) else { continue };
        let [p, q] = ends;
        let (tp, tq) = (m.tails[&(*l, p)], m.tails[&(*l, q)]);
        let mut ring = vec![tp.before, tq.after];
        ring.extend(tq.through.then_some(q));
        ring.extend([tq.before, tp.after]);
        ring.extend(tp.through.then_some(p));
        // It takes the paint of the larger of the two, so that both halves of a body do alike.
        let of = if length(&facing(&m.work.all, b)) > length(&facing(&m.work.all, a)) * (1.0 + 1e-6) { b } else { a };
        m.work.draft.area(&ring, Some(of));
    }
    if shape.flat {
        for [a, b] in rims {
            let id = m.work.draft.line(a, b);
            m.work.settle(id);
        }
    }
    Ok(())
}

impl Making<'_, '_> {
    /// Where a line that isn't picked is cut by a strip beside it: the share of the way from the point on. None where the two go on into each other. `cut` is the picked line,
    /// both of the area given.
    fn place_on(&mut self, area: u32, cut: u32, plain: u32, p: u32) -> Result<Option<f64>, Stop> {
        let sheet = self.work.sheet(area)?;
        let begins = after(self.work.net, area, p) == Some(plain);
        let leaves = |l: u32, begins: bool| if begins { way(sheet.line(l), 0.0) } else { scale(&way(sheet.line(l), 1.0), -1.0) };
        let (one, other) = (leaves(cut, !begins), leaves(plain, begins));
        // Past 180 degrees the angle between them says nothing: then the turn of the rim is the wrong way round.
        let n = sheet.normal(&sheet.rim(plain, if begins { 0.0 } else { 1.0 }));
        let (first, last) = if begins { (&other, &one) } else { (&one, &other) };
        let inward = dot(&crate::vec3::cross(first, last), &n);
        if angle(&one, &other) > TOO_OPEN || inward < 0.0 {
            return Ok(None);
        }
        sheet.crossing(cut, plain, begins, self.w).map(Some).ok_or(Stop::Wide(self.work.net.at(p)))
    }

    /// A new point on a line, which ends there from now on.
    fn on_line(&mut self, line: u32, p: u32, s: f64, area: u32) -> Result<u32, Stop> {
        let net = self.work.net;
        if !(s < 1.0 - 1e-3) {
            return Err(Stop::Wide(net.at(p)));
        }
        let c = self.work.all.curve(line, p);
        let place = at(&c, s);
        let sheet = self.work.sheet(area)?;
        let n = sheet.normal(&sheet.place(&place, None));
        let new = self.corners.point(self.work, place, n);
        self.corners.end(net, line, p, End::On(new, s));
        self.leads.insert(new, scale(&way(&c, s), -1.0));
        Ok(new)
    }

    /// A new point inside an area, square to a picked line at its end.
    fn inside(&mut self, area: u32, cut: u32, p: u32) -> Result<u32, Stop> {
        let (net, sheet) = (self.work.net, self.work.sheet(area)?);
        let t = if after(net, area, p) == Some(cut) { 0.0 } else { 1.0 };
        let uv = sheet.beside(cut, t, self.w);
        if !uv.iter().all(|x| x.is_finite()) || !sheet.holds(&uv) {
            return Err(Stop::Wide(net.at(p)));
        }
        let new = self.corners.point(self.work, sheet.spot(&uv), sheet.normal(&uv));
        self.toward(new, &net.at(p));
        // The end of the strip there, on the skin.
        let on: Vec<Vec3> = [0.25, 0.5, 0.75].iter().map(|x| sheet.spot(&sheet.beside(cut, t, self.w * x))).collect();
        let c = through(&net.at(p), &self.corners.at[&new].0, &on).0;
        let id = self.work.line(p, new, c);
        self.work.settle(id);
        Ok(new)
    }

    /// Sets the way from a new point toward a place, along the skin.
    fn toward(&mut self, new: u32, to: &Vec3) {
        let (at, n) = self.corners.at[&new];
        let d = sub(to, &at);
        self.leads.insert(new, unit(&add_scaled(&d, &n, -dot(&d, &n))));
    }

    /// The line across a strip's end, or across what a strip took of an area's corner. `on`: the area it has to lie on.
    fn line_across(&mut self, a: u32, b: u32, on: Option<u32>, soft: bool) -> Result<(), Stop> {
        if !self.across.insert([a.min(b), a.max(b)]) {
            return Ok(());
        }
        let (p, q) = (self.corners.at[&a].0, self.corners.at[&b].0);
        let mut c: Cubic = if self.shape.flat { plain(p, q) } else { arc(&p, &q, &self.leads[&a], &self.leads[&b]) };
        if let Some(sheet) = on.map(|a| self.work.sheet(a)).transpose()?.filter(|s| !s.is_flat()) {
            let on: Vec<Vec3> = [0.2, 0.4, 0.6, 0.8].iter().map(|t| sheet.spot(&sheet.place(&at(&c, *t), None))).collect();
            c = through(&p, &q, &on).0;
        }
        let id = self.work.line(a, b, c);
        let (straight, steps) = (is_level(&c) && self.shape.flat, self.shape.steps.filter(|_| !self.shape.flat));
        self.work.draft.change_line(id, |l| (l.straight, l.steps) = (straight, steps));
        if !soft {
            self.work.settle(id);
        }
        Ok(())
    }

    /// A point at which one picked line ends.
    fn ends_at(&mut self, p: u32, spokes: &[Spoke], i: usize) -> Result<(), Stop> {
        let (net, n) = (self.work.net, spokes.len());
        let (next, last) = (spokes[(i + 1) % n], spokes[(i + n - 1) % n]);
        let r = spokes[i].line;
        let (Some(a), Some(b)) = (spokes[i].area, last.area) else { return Err(Stop::Wide(net.at(p))) };
        // With one other line both would be on it.
        let sa = if n > 2 { self.place_on(a, r, next.line, p)? } else { None };
        let sb = if n > 2 { self.place_on(b, r, last.line, p)? } else { None };
        let stays = n != 3 || sa.is_none() || sb.is_none();
        let new = |m: &mut Self, area: u32, line: u32, s: Option<f64>| -> Result<u32, Stop> {
            let Some(s) = s else { return m.inside(area, r, p) };
            let new = m.on_line(line, p, s, area)?;
            if stays {
                let c = part(&m.work.all.curve(line, p), 0.0, s);
                // The area that closes the strip off stands on it from now on.
                let id = m.work.line_like(p, new, c, line);
                m.work.settle(id);
            }
            Ok(new)
        };
        let ca = new(self, a, next.line, sa)?;
        let cb = new(self, b, last.line, sb)?;
        self.corners.for_point.insert((a, p), if sa.is_some() { vec![ca] } else { vec![p, ca] });
        self.corners.for_point.insert((b, p), if sb.is_some() { vec![cb] } else { vec![cb, p] });
        if !stays {
            if let Some(c) = next.area {
                self.corners.for_point.insert((c, p), vec![cb, ca]);
            }
            self.line_across(cb, ca, next.area, false)?;
            self.tails.insert((r, p), Tail { after: ca, before: cb, through: false });
            return Ok(());
        }
        // The lines beside go on to the old point, and the areas across from them have the new points in their rings.
        if sa.is_some() {
            if let Some(c) = next.area {
                self.corners.for_point.entry((c, p)).or_insert_with(|| vec![p]).push(ca);
            }
        }
        if sb.is_some() {
            if let Some(c) = spokes[(i + n - 2) % n].area {
                self.corners.for_point.entry((c, p)).or_insert_with(|| vec![p]).insert(0, cb);
            }
        }
        let from = |new: u32| sub(&self.corners.at[&new].0, &net.at(p));
        let through = angle(&from(ca), &from(cb)) > FLAT_ACROSS;
        if !through {
            self.line_across(cb, ca, None, false)?;
            self.work.draft.area(&[cb, ca, p], Some(a));
        }
        self.tails.insert((r, p), Tail { after: ca, before: cb, through });
        Ok(())
    }

    /// A point at which two picked lines or more meet. It goes, and every other line there is cut.
    fn meets_at(&mut self, p: u32, spokes: &[Spoke], cut: &HashSet<u32>, picked: usize) -> Result<(), Stop> {
        let (net, n) = (self.work.net, spokes.len());
        let is = |i: usize| cut.contains(&spokes[i % n].line);
        let area = |i: usize| spokes[i % n].area;
        let mut shares: Vec<Option<f64>> = vec![None; n];
        let mut asked = 0;
        for i in (0..n).filter(|i| !is(*i)) {
            let mut found = vec![];
            // The picked line counterclockwise of it, and the one clockwise.
            for (other, on) in [(i + 1, area(i)), (i + n - 1, area(i + n - 1))] {
                if let (true, Some(on)) = (is(other), on) {
                    asked += 1;
                    found.extend(self.place_on(on, spokes[other % n].line, spokes[i].line, p)?);
                }
            }
            if !found.is_empty() {
                shares[i] = Some(found.iter().sum::<f64>() / found.len() as f64);
            }
        }
        let far: Vec<f64> = (0..n).filter_map(|i| shares[i].map(|s| s * self.length_of(spokes[i].line))).collect();
        if far.is_empty() && asked > 0 {
            return said(format!("the selected edges at {} go on into one that isn't selected, so the strip can't turn the corner there; select that edge as well, or leave one out", point_text(&net.at(p))));
        }
        // Lines between others that are cut go as far as those do.
        let mean = far.iter().sum::<f64>() / far.len().max(1) as f64;
        let mut at_spoke: Vec<Option<u32>> = vec![None; n];
        for i in (0..n).filter(|i| !is(*i)) {
            let s = shares[i].unwrap_or(mean / self.length_of(spokes[i].line));
            let Some(on) = area(i).or(area(i + n - 1)) else { return Err(Stop::Wide(net.at(p))) };
            at_spoke[i] = Some(self.on_line(spokes[i].line, p, s, on)?);
        }
        let mut round = vec![];
        let mut in_area: Vec<Option<u32>> = vec![None; n];
        for i in 0..n {
            round.extend(at_spoke[i]);
            let Some(a) = area(i) else { continue };
            match (at_spoke[i], at_spoke[(i + 1) % n]) {
                (None, None) => {
                    let new = self.corners.turn(self.work, a, p, self.w)?;
                    self.toward(new, &net.at(p));
                    in_area[i] = Some(new);
                    round.push(new);
                }
                (Some(x), Some(y)) => {
                    self.corners.for_point.insert((a, p), vec![y, x]);
                }
                (x, y) => {
                    self.corners.for_point.insert((a, p), x.or(y).into_iter().collect());
                }
            }
        }
        // Rounded, the corner of three strips or more is one with them.
        let ball = picked > 2 && !self.shape.flat;
        for i in (0..n).filter(|i| is(*i)) {
            let after = at_spoke[(i + 1) % n].or(in_area[i]);
            let before = at_spoke[(i + n - 1) % n].or(in_area[(i + n - 1) % n]);
            let (Some(after), Some(before)) = (after, before) else { return Err(Stop::Wide(net.at(p))) };
            self.line_across(before, after, None, ball)?;
            self.tails.insert((spokes[i].line, p), Tail { after, before, through: false });
        }
        if round.len() > 2 {
            for i in 0..n {
                if let (Some(x), Some(y), Some(a)) = (at_spoke[i], at_spoke[(i + 1) % n], area(i)) {
                    self.line_across(y, x, Some(a), false)?;
                }
            }
            let of = (0..n).find(|i| is(*i)).and_then(area);
            self.work.draft.area(&round, of);
        }
        Ok(())
    }

    fn length_of(&self, line: u32) -> f64 {
        self.work.net.line_by(line).map_or(f64::NAN, |l| distance(&self.work.net.at(l.ends[0]), &self.work.net.at(l.ends[1])))
    }
}
