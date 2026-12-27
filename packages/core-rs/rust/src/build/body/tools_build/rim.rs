// SPDX-License-Identifier: MIT
//! Areas cut back from some of their lines by one width on the skin: what an inset does inside its rim and a bevel on both sides of its lines.
//!
//! - **One new point for each corner,** where the two lines beside it, moved in, meet. So what is left of an area has as many corners as it had, and the strip along a line
//!   has four sides.
//! - **Where a line leaves the rim** the new point is on that line, as wide of the rim as asked for. The line keeps its curve.
//! - **A side of several lines** that lie on one curve gets one line across from it: a point in the middle of a side is no corner. Where one line can't follow them to 1.5 mm,
//!   it gets as many as they are.

use super::sheet::{at, carried, clean_samples, cut_corner, is_level, middle, tangled, through, turn_of, Cubic, Sheet, Turn};
use super::super::net::Net;
use super::super::skin::skin;
use super::super::went::Changed;
use super::work::{after, before, left_of, said, sharp, Stop, Work};
use crate::build::hull::frames::point_text;
use crate::build::hull::inset::mm_to_ft;
use crate::build::hull::kernel::SNAP_FT;
use crate::build::hull::push_pull::{FT_TO_M, MAX_CREASE_STRETCH};
use crate::companion::body::MOST_STEPS;
use crate::format::errors::SohError;
use crate::js::jsnum::to_js_string;
use crate::vec3::{distance, dot, sub, Vec2, Vec3};
use std::collections::HashMap;

/// Places on a new line between its ends, from which its curve is made.
const SAMPLES: usize = 5;
/// The most that one line may stay off the even width along a side of several, in feet.
pub(super) const OFF: f64 = 0.005;

/// A line that runs beside some lines of an area, at one width.
pub(super) struct Along {
    pub curve: Cubic,
    /// How far it stays off the even width at worst.
    pub off: f64,
    /// Its places on the area, without its ends.
    pub on: Vec<Vec2>,
}

/// Where a place lies along a chain of lines: the number of the line and the share of it.
fn along(sheet: &Sheet, chain: &[u32], p: &Vec3, n: &Vec3) -> f64 {
    let last = chain.len() - 1;
    let mut best = (f64::INFINITY, 0.0);
    for (i, l) in chain.iter().enumerate() {
        let foot = sheet.foot(*l, p, n);
        // Only the first and the last go on past their ends.
        let t = if i > 0 { foot.t.max(0.0) } else { foot.t };
        let t = if i < last { t.min(1.0) } else { t };
        if foot.far.abs() < best.0 - 1e-9 {
            best = (foot.far.abs(), i as f64 + t);
        }
    }
    best.1
}

/// The line `w` inside of a chain of an area's lines, from `a` to `b`, which are given with the way the skin faces there. None where nothing is left of it, or it leaves the area.
pub(super) fn beside(sheet: &Sheet, chain: &[u32], a: (&Vec3, &Vec3), b: (&Vec3, &Vec3), w: f64) -> Option<Along> {
    let (from, to) = (along(sheet, chain, a.0, a.1), along(sheet, chain, b.0, b.1));
    if !(to - from > 1e-3) {
        return None;
    }
    // Past the ends of the chain it goes on straight to its own.
    let (from, to) = (from.max(0.0), to.min(chain.len() as f64));
    let n = SAMPLES * chain.len();
    let on: Vec<Vec2> = (1..=n)
        .map(|j| {
            let t = from + (to - from) * j as f64 / (n + 1) as f64;
            let i = (t.floor() as usize).min(chain.len() - 1);
            sheet.beside(chain[i], t - i as f64, w)
        })
        .collect();
    if !on.iter().all(|uv| uv.iter().all(|x| x.is_finite()) && sheet.holds(uv)) {
        return None;
    }
    let (curve, off) = through(a.0, b.0, &on.iter().map(|uv| sheet.spot(uv)).collect::<Vec<_>>());
    Some(Along { curve, off, on })
}

/// Whether what is left of an area is no area any more. `round`: its outline on the sheet.
pub(super) fn nothing_left(sheet: &Sheet, round: &[Vec2]) -> bool {
    let round = clean_samples(round);
    round.len() < 3 || tangled(&round, if sheet.is_flat() { 1e-5 } else { 1e-7 })
}

/// The lines of an area in chains that become one line each: those between two of the points that count. `cut`: the lines it is cut back from.
pub(super) fn chains(net: &Net, area: u32, cut: &dyn Fn(u32) -> bool, counts: &dyn Fn(u32) -> bool) -> Vec<(Vec<u32>, Vec<u32>)> {
    let ring = net.area(area).map_or(&[][..], |a| &a.ring);
    let lines = net.lines_of(area);
    let n = ring.len();
    let Some(first) = (0..n).find(|k| cut(lines[*k]) && (counts(ring[*k]) || !cut(lines[(k + n - 1) % n]))) else { return vec![] };
    let mut out: Vec<(Vec<u32>, Vec<u32>)> = vec![];
    let mut open = false;
    for k in (0..n).map(|i| (first + i) % n) {
        if !cut(lines[k]) {
            open = false;
            continue;
        }
        let next = ring[(k + 1) % n];
        match out.last_mut() {
            Some((points, chain)) if open && !counts(ring[k]) => {
                points.push(next);
                chain.push(lines[k]);
            }
            _ => out.push((vec![ring[k], next], vec![lines[k]])),
        }
        open = true;
    }
    out
}

// ------------------------------------------------------------------ the new corners

/// Where an old line ends now.
#[derive(Clone, Copy)]
pub(super) enum End {
    /// At a new point that is on it, this share of the way from its old end.
    On(u32, f64),
    /// At a new point beside it.
    Off(u32),
}

/// The new points round some areas, and where the lines that lead there end.
#[derive(Default)]
pub(super) struct Corners {
    /// By area and old point, what stands in the area's ring for the point, in the ring's order.
    pub for_point: HashMap<(u32, u32), Vec<u32>>,
    /// Where each new point is, and the way the skin faces there.
    pub at: HashMap<u32, (Vec3, Vec3)>,
    /// By line, for its first end and its second.
    pub ends: HashMap<u32, [Option<End>; 2]>,
}

/// Some lines of an area that have one new line beside them.
pub(super) struct Strip {
    /// The old points along them, in the ring's order.
    pub points: Vec<u32>,
    pub lines: Vec<u32>,
    /// The new line's ends, beside the first of the points and the last.
    pub from: u32,
    pub to: u32,
}

impl Corners {
    /// A new point of `work`.
    pub fn point(&mut self, work: &mut Work, at: Vec3, facing: Vec3) -> u32 {
        let id = work.point(at);
        self.at.insert(id, (at, facing));
        id
    }

    /// Ends a line elsewhere, at the end where the old point `at` is.
    pub fn end(&mut self, net: &Net, line: u32, at: u32, end: End) {
        let k = usize::from(net.line_by(line).is_some_and(|l| l.ends[0] != at));
        self.ends.entry(line).or_default()[k] = Some(end);
    }

    /// How much of a line is cut off at its two ends.
    fn cut(&self, line: u32) -> [f64; 2] {
        self.ends.get(&line).map_or([0.0; 2], |e| e.map(|e| if let Some(End::On(_, s)) = e { s } else { 0.0 }))
    }

    /// The lines that end elsewhere, with their curves.
    pub fn retie(&self, work: &mut Work) -> Result<(), Stop> {
        let net = work.net;
        for l in &net.body.lines {
            let Some(ends) = self.ends.get(&l.id) else { continue };
            let cut = self.cut(l.id);
            let old = work.all.curve(l.id, l.ends[0]);
            if !(cut[0] + cut[1] < 1.0 - 1e-3) {
                return Err(Stop::Wide(at(&old, 0.5)));
            }
            let mut c = left_of(&work.all, l.id, l.ends[0], cut);
            let new: [u32; 2] = std::array::from_fn(|k| match ends[k] {
                Some(End::On(p, _) | End::Off(p)) => p,
                None => l.ends[k],
            });
            if ends.iter().any(|e| matches!(e, Some(End::Off(_)))) {
                let to = |k: usize| self.at.get(&new[k]).map_or(net.at(new[k]), |x| x.0);
                let (a, b) = (to(0), to(1));
                if !(dot(&sub(&b, &a), &sub(&c[3], &c[0])) > 0.0) {
                    return Err(Stop::Wide(at(&old, 0.5)));
                }
                c = carried(&c, &sub(&a, &c[0]), &sub(&b, &c[3]));
                (c[0], c[3]) = (a, b);
                let sheets = net.beside(l.id).iter().map(|a| work.sheet(*a)).collect::<Result<Vec<_>, _>>()?;
                if sheets.iter().any(|s| !s.is_flat()) {
                    // It lay on the skin, and lies on it again: on the area beside it that is nearer at each place.
                    let on = |t: f64| {
                        let p = at(&c, t);
                        let there = sheets.iter().map(|s| s.spot(&s.place(&p, None)));
                        there.fold((f64::INFINITY, p), |best, q| if distance(&q, &p) < best.0 { (distance(&q, &p), q) } else { best }).1
                    };
                    c = through(&a, &b, &[0.2, 0.4, 0.6, 0.8].map(on)).0;
                }
            }
            work.retie(l.id, new, c);
        }
        Ok(())
    }

    /// Cuts an area back: the lines beside those it is cut from, and what is left of it as a piece. `counts`: the points across from which there has to be one.
    pub fn cut_back(&mut self, work: &mut Work, area: u32, cut: &dyn Fn(u32) -> bool, counts: &dyn Fn(u32) -> bool, w: f64) -> Result<Vec<Strip>, Stop> {
        let (net, sheet) = (work.net, work.sheet(area)?);
        let ring = net.area(area).map_or(vec![], |a| a.ring.clone());
        let lines = net.lines_of(area);
        let mut asked: Vec<u32> = ring.iter().copied().filter(|p| counts(*p) || self.for_point.contains_key(&(area, *p))).collect();
        loop {
            let mut strips = vec![];
            let mut found: HashMap<u32, Along> = HashMap::new();
            let mut poor: Option<Vec<u32>> = None;
            for (points, chain) in chains(net, area, cut, &|p| asked.contains(&p)) {
                let wide = || Stop::Wide(at(sheet.line(chain[chain.len() / 2]), 0.5));
                let new = |p: u32, last: bool| self.for_point.get(&(area, p)).and_then(|l| if last { l.last() } else { l.first() }).copied();
                let (Some(from), Some(to)) = (new(points[0], true), new(points[points.len() - 1], false)) else { return Err(wide()) };
                let (a, b) = (self.at[&from], self.at[&to]);
                let Some(x) = beside(&sheet, &chain, (&a.0, &a.1), (&b.0, &b.1), w) else { return Err(wide()) };
                if x.off > OFF && chain.len() > 1 {
                    poor = Some(points[1..points.len() - 1].to_vec());
                    break;
                }
                found.insert(chain[0], x);
                strips.push(Strip { points, lines: chain, from, to });
            }
            // One line can't follow these: a point across from each after all.
            if let Some(more) = poor {
                for p in more {
                    self.turn(work, area, p, w)?;
                    asked.push(p);
                }
                continue;
            }
            // Its outline, with the places of the new lines and those of the bends that it keeps.
            let (mut now, mut round) = (vec![], vec![]);
            for (k, p) in ring.iter().enumerate() {
                let here = match self.for_point.get(&(area, *p)) {
                    Some(l) => l.clone(),
                    None if cut(lines[k]) && cut(lines[(k + ring.len() - 1) % ring.len()]) => vec![],
                    None => vec![*p],
                };
                round.extend(here.iter().map(|p| sheet.place(&self.at.get(p).map_or_else(|| net.at(*p), |x| x.0), None)));
                now.extend(here);
                if let Some(x) = found.get(&lines[k]) {
                    round.extend(&x.on);
                } else if !cut(lines[k]) && sheet.is_flat() && !is_level(sheet.line(lines[k])) {
                    let c = self.cut(lines[k]);
                    let c = if net.goes_along(area, lines[k]) { c } else { [c[1], c[0]] };
                    round.extend([0.25, 0.5, 0.75].map(|t| sheet.rim(lines[k], c[0] + (1.0 - c[0] - c[1]) * t)));
                }
            }
            if nothing_left(&sheet, &round) {
                return Err(Stop::Wide(middle(net, area)));
            }
            for s in &strips {
                let id = work.line(s.from, s.to, found[&s.lines[0]].curve);
                // As many steps as were typed for what it runs beside.
                let typed: Option<u16> = s.lines.iter().map(|l| net.line_by(*l).and_then(|l| l.steps)).sum();
                work.draft.change_line(id, |l| l.steps = typed.map(|n| n.min(MOST_STEPS)));
            }
            work.left(area, now);
            return Ok(strips);
        }
    }

    /// The new point in the corner between two lines of one area that are both cut back.
    pub fn turn(&mut self, work: &mut Work, area: u32, p: u32, w: f64) -> Result<u32, Stop> {
        let (net, sheet) = (work.net, work.sheet(area)?);
        let (Some(a), Some(b)) = (before(net, area, p), after(net, area, p)) else { return Err(Stop::Wide(net.at(p))) };
        let turn = turn_of((&sheet, a), (&sheet, b));
        not_too_sharp(net, p, &turn)?;
        let uv = cut_corner(&sheet, &sheet.rim(b, 0.0), (&sheet, a), (&sheet, b), &turn, w);
        if !uv.iter().all(|x| x.is_finite()) || !sheet.holds(&uv) {
            return Err(Stop::Wide(net.at(p)));
        }
        let id = self.point(work, sheet.spot(&uv), sheet.normal(&uv));
        self.for_point.insert((area, p), vec![id]);
        if turn.turn > sharp() {
            work.corner(id);
        }
        Ok(id)
    }
}

/// Refuses a corner whose new point would lie many times the width away.
pub(super) fn not_too_sharp(net: &Net, p: u32, turn: &Turn) -> Result<(), Stop> {
    if turn.reach <= MAX_CREASE_STRETCH * (1.0 + 1e-9) {
        return Ok(());
    }
    let times = if turn.reach < 1e5 { to_js_string((turn.reach * 10.0 - 1e-9).ceil() / 10.0) } else { "endlessly many".to_owned() };
    said(format!("the corner at {} is too sharp to go round evenly: the new edge would reach {times} times the width there, past the {MAX_CREASE_STRETCH} allowed, at any width", point_text(&net.at(p))))
}

/// The widest that fits under a width that doesn't, in whole millimeters: found by halving, and tried. `fits` tells whether there is
/// room for a width, and `stands` whether what it makes stands as a body: that is dearer, so it is asked of the width to be named,
/// and of others only where that one doesn't.
pub(super) fn widest(width: f64, fits: &dyn Fn(f64) -> bool, stands: &dyn Fn(f64) -> bool) -> Option<f64> {
    let halved = |mut bad: f64, ok: &dyn Fn(f64) -> bool| {
        let mut good = 0.0;
        while bad - good > mm_to_ft(1.0) {
            let half = (good + bad) / 2.0;
            if ok(half) { good = half } else { bad = half }
        }
        (good * FT_TO_M * 1000.0 + 1e-9).floor()
    };
    let whole = |w: f64| w >= SNAP_FT && stands(w);
    let named = |mm: f64| (0..4).map(|k| mm - f64::from(k)).find(|x| *x >= 1.0 && whole(mm_to_ft(*x)));
    let mm = halved(width, fits);
    named(mm).or_else(|| named(halved(mm_to_ft(mm), &whole)))
}

/// Whether what a tool made can be shown: a net may be made whole and an outline in it cross itself.
pub(super) fn stands(made: Result<Changed, SohError>) -> bool {
    made.is_ok_and(|x| skin(&x.to).is_ok())
}
