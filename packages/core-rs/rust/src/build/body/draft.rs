// SPDX-License-Identifier: MIT
//! A body while a tool changes it: new points, lines and areas get their ids here, and what goes is told of. All tools write with it, so that no id is
//! given twice and nothing is left lying about.
//!
//! A tool that parts, joins or hardens lines ends with `Draft::held`, or with `held` and then `done`: what it didn't mean to change keeps its shape there.

use super::cubic::{apart, handles, part, Cubic};
use super::curve::{angle, curve, cut};
use super::net::{pair, Net, OnLine};
use super::patch::Surfaces;
use super::surface::{inner_for, Surface};
use super::went::{Changed, Piece, Went};
use crate::build::hull::frames::point_text;
use crate::companion::body::{BodyArea, BodyDrawing, BodyLine, BodyPoint};
use crate::format::errors::SohError;
use crate::vec3::{mid, scale, Vec3};
use std::collections::{HashMap, HashSet};

/// What keeps its shape to within this counts as the same: a tenth of what a cut may move.
const HELD_FT: f64 = 1e-7;
/// A place on a line this near to a point of it, as a share of the line, is that point (net.rs `AT_END`).
const AT_POINT: f64 = 1e-6;
/// 7.5 degrees: a line that bends less is drawn in one step (skin.rs `STEP`).
const NEARLY_STRAIGHT: f64 = std::f64::consts::PI / 24.0;

pub struct Draft {
    pub to: BodyDrawing,
    pub went: Went,
    pub notes: Vec<String>,
    /// The points put on the lines of the body it was made of, by the line, each with its share of the way from the line's first end. In order along it.
    pub put: HashMap<u32, Vec<(f64, u32)>>,
}

impl Draft {
    pub fn of(b: &BodyDrawing) -> Draft {
        Draft { to: b.clone(), went: Went::default(), notes: vec![], put: HashMap::new() }
    }

    pub fn point(&mut self, at: Vec3) -> u32 {
        let id = self.to.new_id();
        self.to.points.push(BodyPoint { id, at, corner: false });
        id
    }

    /// The line between two points: the one that is there, or a new one, curved unless New Lines Are Straight, and soft until somebody says otherwise
    /// (`ways::settle_new`).
    pub fn line(&mut self, a: u32, b: u32) -> u32 {
        if let Some(l) = self.to.lines.iter().find(|l| pair(l.ends[0], l.ends[1]) == pair(a, b)) {
            return l.id;
        }
        let id = self.to.new_id();
        self.to.lines.push(BodyLine { id, ends: [a, b], straight: self.to.plain_lines, hard: false, handles: None, held: false, steps: None });
        id
    }

    /// A new area, with the lines of its ring that aren't there yet. `of`: the old area it was pulled from, whose paint it takes.
    pub fn area(&mut self, ring: &[u32], of: Option<u32>) -> u32 {
        for k in 0..ring.len() {
            self.line(ring[k], ring[(k + 1) % ring.len()]);
        }
        let id = self.to.new_id();
        self.to.areas.push(BodyArea { id, ring: ring.to_vec(), inner: None, turned: false });
        if let Some(of) = of {
            self.went.built.insert(id, of);
        }
        id
    }

    /// Takes an old area out. `pieces`: the new ones it became, none for one that is gone.
    pub fn parted(&mut self, area: u32, pieces: Vec<Piece>) {
        self.to.areas.retain(|a| a.id != area);
        self.went.areas.insert(area, pieces);
    }

    pub fn change_point(&mut self, id: u32, f: impl FnOnce(&mut BodyPoint)) {
        if let Some(p) = self.to.points.iter_mut().find(|p| p.id == id) {
            f(p);
        }
    }

    pub fn change_line(&mut self, id: u32, f: impl FnOnce(&mut BodyLine)) {
        if let Some(l) = self.to.lines.iter_mut().find(|l| l.id == id) {
            f(l);
        }
    }

    pub fn change_area(&mut self, id: u32, f: impl FnOnce(&mut BodyArea)) {
        if let Some(a) = self.to.areas.iter_mut().find(|a| a.id == id) {
            f(a);
        }
    }

    /// Drops the lines that no area has any more, and the points that no line has.
    pub fn swept(&mut self) {
        sweep(&mut self.to);
    }

    pub fn done(mut self) -> Changed {
        self.swept();
        Changed { to: self.to, went: self.went, notes: self.notes }
    }

    /// The end of a tool that parts, joins or hardens lines: `held`, and done.
    pub fn held(self, was: &Net, free: &[u32]) -> Result<Changed, SohError> {
        Ok(Changed { to: held(was, self.to, free)?, went: self.went, notes: self.notes })
    }
}

fn sweep(b: &mut BodyDrawing) {
    let n = |r: &[u32], k: usize| pair(r[k], r[(k + 1) % r.len()]);
    let used: HashSet<[u32; 2]> = b.areas.iter().flat_map(|a| (0..a.ring.len()).map(|k| n(&a.ring, k))).collect();
    b.lines.retain(|l| used.contains(&pair(l.ends[0], l.ends[1])));
    let there: HashSet<u32> = b.lines.iter().flat_map(|l| l.ends).collect();
    b.points.retain(|p| there.contains(&p.id));
}

// ------------------------------------------------------------------ a point on a line

/// A new point on a line of `net`, which becomes two: both keep what the line was (straight, hard, its steps shared out), and the areas beside it get the point in their
/// rings. Gives the point: one at 0 or 1 is the end that is there, and one asked for again at the same place is the first one. A line takes any number of them. `net` is the
/// body the draft was made of, whose curve is parted exactly.
pub fn point_in(net: &Net, draft: &mut Draft, on: OnLine) -> Result<u32, SohError> {
    let Some(l) = net.line_by(on.line) else { return Err(SohError::new(format!("there is no edge {}", on.line))) };
    if on.at.is_nan() || on.at <= AT_POINT {
        return Ok(l.ends[0]);
    }
    if on.at >= 1.0 - AT_POINT {
        return Ok(l.ends[1]);
    }
    let there = draft.put.get(&on.line).map_or(&[][..], |x| x);
    if let Some(p) = there.iter().find(|p| (p.0 - on.at).abs() <= AT_POINT) {
        return Ok(p.1);
    }
    let k = there.iter().position(|p| p.0 > on.at).unwrap_or(there.len());
    let from = if k > 0 { there[k - 1] } else { (0.0, l.ends[0]) };
    let to = there.get(k).copied().unwrap_or((1.0, l.ends[1]));
    let Some(i) = draft.to.lines.iter().position(|x| pair(x.ends[0], x.ends[1]) == pair(from.1, to.1)) else {
        return Err(SohError::new(format!("edge {} isn't there any more", on.line)));
    };
    let c = part(&curve(net, on.line, l.ends[0]), from.0, to.0);
    let t = (on.at - from.0) / (to.0 - from.0);
    let halves = cut(&c, t);
    let p = draft.point(halves[0][3]);
    draft.put.entry(on.line).or_default().insert(k, (on.at, p));

    let old = draft.to.lines[i];
    let first = old.steps.map(|n| ((f64::from(n) * t).round() as u16).clamp(1, n.saturating_sub(1).max(1)));
    let steps = [first, old.steps.zip(first).map(|(n, f)| n.saturating_sub(f).max(1))];
    let ends = [[from.1, p], [p, to.1]];
    let half = |id: u32, k: usize| BodyLine { id, ends: ends[k], handles: (!old.straight).then(|| handles(&halves[k])), held: !l.has_own(), steps: steps[k], ..old };
    let ids = [draft.to.new_id(), draft.to.new_id()];
    draft.to.lines.splice(i..=i, [half(ids[0], 0), half(ids[1], 1)]);
    for a in &mut draft.to.areas {
        let n = a.ring.len();
        if let Some(k) = (0..n).find(|k| pair(a.ring[*k], a.ring[(k + 1) % n]) == pair(from.1, to.1)) {
            a.ring.insert(k + 1, p);
        }
    }
    Ok(p)
}

/// `point_in` for a tool that has the body alone. It makes the net each time: a tool that puts many points has its own net and asks that one.
pub fn point_on(was: &BodyDrawing, draft: &mut Draft, on: OnLine) -> Result<u32, SohError> {
    point_in(&Net::of(was)?, draft, on)
}

// ------------------------------------------------------------------ what keeps its shape

/// What a line or an area is to be, whatever the rules say of it.
#[derive(Default)]
pub struct Wanted<'w> {
    /// By the line, from its first end on. The bool: whether it may do without handles where the rules alone give that curve.
    pub lines: Vec<(u32, Cubic, bool)>,
    /// By the area: the place for each `u`, `v` of it, as `Net::corners` of the new net has its corners.
    pub areas: Vec<(u32, Box<dyn Fn([f64; 2]) -> Vec3 + 'w>)>,
}

/// `to`, made from `was` by a tool, with every line and area that the tool didn't mean to change holding its shape: where the rules now say otherwise than they did,
/// as a line beside it ends or runs on elsewhere, it gets handles or inner points of its own. `free`: the points that the tool moved or made, whose lines are
/// left to the rules. Every tool that parts, joins or hardens lines goes through it at its end; one that moves points alone doesn't.
///
/// - **A line that is there still** keeps its curve, unless the tool changed its ends, its handles or its Straight.
/// - **A new line with handles,** as `point_on` makes them, keeps that curve too, and loses the handles where the rules alone give it.
/// - **A new line without** is the rules' own.
pub fn held(was: &Net, to: BodyDrawing, free: &[u32]) -> Result<BodyDrawing, SohError> {
    held_with(was, to, free, Wanted::default())
}

/// `held`, with what the tool knows of its own new lines and areas.
pub fn held_with(was: &Net, mut to: BodyDrawing, free: &[u32], mut want: Wanted<'_>) -> Result<BodyDrawing, SohError> {
    sweep(&mut to);
    can_be(&to)?;
    let free: HashSet<u32> = free.iter().copied().collect();
    let told: HashSet<u32> = want.lines.iter().map(|x| x.0).collect();
    let places: HashMap<u32, Vec3> = to.points.iter().map(|p| (p.id, p.at)).collect();
    // Lines that are not what they were, for what lies beside them.
    let mut other: HashSet<u32> = HashSet::new();
    for l in &to.lines {
        let old = was.line_by(l.id);
        if old != Some(l) {
            other.insert(l.id);
        }
        if l.straight || told.contains(&l.id) || l.ends.iter().any(|p| free.contains(p)) {
            continue;
        }
        match old {
            Some(o) if (o.ends, o.straight, o.handles) == (l.ends, l.straight, l.handles) => {
                if l.ends.iter().all(|p| places.get(p) == Some(&was.at(*p))) {
                    want.lines.push((l.id, curve(was, l.id, l.ends[0]), false));
                }
            }
            None => {
                if let (Some(h), [Some(a), Some(b)]) = (l.handles, l.ends.map(|p| places.get(&p))) {
                    want.lines.push((l.id, [*a, crate::vec3::add(a, &h[0]), crate::vec3::add(b, &h[1]), *b], true));
                }
            }
            _ => {}
        }
    }
    let own: HashSet<u32> = to.lines.iter().filter(|l| l.has_own() || was.line_by(l.id).is_some_and(|o| o.has_own())).map(|l| l.id).collect();
    other.extend(lines_held(&mut to, &want.lines, &own)?);

    // Areas beside what changed.
    let net = Net::of(&to)?;
    let (before, after) = (Surfaces::of(was), Surfaces::of(&net));
    let told: HashSet<u32> = want.areas.iter().map(|x| x.0).collect();
    let changed = |id: u32| was.area(id) != net.area(id) || net.lines_of(id).iter().any(|l| other.contains(l));
    let new: HashSet<u32> = to.areas.iter().map(|a| a.id).filter(|a| changed(*a)).collect();
    let near = |a: &BodyArea| new.contains(&a.id) || net.lines_of(a.id).iter().any(|l| net.beside(*l).iter().any(|x| new.contains(x)));
    let mut inner: Vec<(u32, Option<[Vec3; 4]>)> = vec![];
    for a in to.areas.iter().filter(|a| !told.contains(&a.id) && near(a)) {
        let Some(old) = was.area(a.id).filter(|o| o.inner == a.inner) else { continue };
        let (from, now) = (was.corners(a.id), net.corners(a.id));
        // The same four corners in the same places, whatever is new on the sides between them.
        let Some(turn) = from.iter().position(|p| Some(p) == now.first()).filter(|_| from.len() == 4 && now.len() == 4) else { continue };
        if (0..4).any(|k| from[(k + turn) % 4] != now[k] || net.at(now[k]) != was.at(now[k])) || old.ring.iter().any(|p| free.contains(p)) {
            continue;
        }
        let there = Surface::one(&before, a.id)?;
        inner.push((a.id, inner_for(&after, a.id, &|uv| there.at(turned_back(uv, turn)), HELD_FT)?));
    }
    for (id, at) in &want.areas {
        if net.corners(*id).len() == 4 {
            inner.push((*id, inner_for(&after, *id, at, HELD_FT)?));
        }
    }
    let inner: HashMap<u32, Option<[Vec3; 4]>> = inner.into_iter().collect();
    to.areas.iter_mut().for_each(|a| if let Some(i) = inner.get(&a.id) { a.inner = *i });
    Ok(to)
}

/// The place on an area for one on the same area that counts its corners from its `turn`th on.
pub fn turned_back([u, v]: [f64; 2], turn: usize) -> [f64; 2] {
    match turn {
        0 => [u, v],
        1 => [1.0 - v, u],
        2 => [1.0 - u, 1.0 - v],
        _ => [v, 1.0 - u],
    }
}

/// Gives handles to the lines that the rules alone would make otherwise, and to no others, marked as held but for `own`. Gives those that got some.
fn lines_held(to: &mut BodyDrawing, want: &[(u32, Cubic, bool)], own: &HashSet<u32>) -> Result<Vec<u32>, SohError> {
    let at: HashMap<u32, usize> = to.lines.iter().enumerate().map(|(i, l)| (l.id, i)).collect();
    for (id, _, loose) in want {
        if let Some(i) = at.get(id).filter(|_| *loose) {
            to.lines[*i].handles = None;
        }
    }
    let mut out = vec![];
    // Handles on one may bend the next, so until nothing more bends. Each round gives some their handles and takes none away.
    loop {
        let net = Net::of(to)?;
        let bent = |(id, c, _): &(u32, Cubic, bool)| {
            let i = *at.get(id)?;
            let l = &to.lines[i];
            (!l.straight && l.handles.is_none() && apart(&curve(&net, *id, l.ends[0]), c) > HELD_FT).then(|| (i, handles(c)))
        };
        let more: Vec<(usize, [Vec3; 2])> = want.iter().filter_map(bent).collect();
        if more.is_empty() {
            return Ok(out);
        }
        for (i, h) in more {
            to.lines[i].handles = Some(h);
            to.lines[i].held = !own.contains(&to.lines[i].id);
            out.push(to.lines[i].id);
        }
    }
}

/// Whether a line with these handles bends so little that it is drawn in one step. One that a tool would hold so on a body of straight lines stands for a straight one.
pub(super) fn nearly_straight([h, g]: &[Vec3; 2]) -> bool {
    angle(h, &scale(g, -1.0)) < NEARLY_STRAIGHT
}

/// Lets the lines that `goes` names go by the rules again where a tool held them (`BodyLine::held`), and with each the inner points beside it, which were kept for that curve.
/// Handles that somebody set stay. For every edit that pulls at a line or says anew what runs on.
///
/// On a body whose lines are straight until somebody curves them, and where nobody has, a tool held lines all the same, a few degrees bent over a twisted face. By the rules
/// for curves the faces beside those would swell between others that don't, whichever of their lines or of those beside them is pulled, so all of them become the straight lines they stand for.
pub fn let_go(b: &mut BodyDrawing, goes: impl Fn(&BodyLine) -> bool) {
    let stands_for_straight = |l: &BodyLine| l.straight || (l.held && l.handles.is_some_and(|h| nearly_straight(&h)));
    let plain = b.plain_lines && b.lines.iter().any(|l| l.held && !l.straight) && b.lines.iter().all(stands_for_straight) && {
        // Those beside an area that bends decide how it does, so it is pulled along with them.
        let round = |a: &BodyArea| (0..a.ring.len()).map(|k| pair(a.ring[k], a.ring[(k + 1) % a.ring.len()])).collect::<Vec<_>>();
        let named = |f: &dyn Fn(&BodyLine) -> bool| b.lines.iter().filter(|l| f(l)).map(|l| pair(l.ends[0], l.ends[1])).collect::<HashSet<_>>();
        let (pulled, bent) = (named(&goes), named(&|l| l.held && !l.straight));
        let near: HashSet<[u32; 2]> = b.areas.iter().map(round).filter(|r| r.iter().any(|l| pulled.contains(l))).flatten().collect();
        b.areas.iter().map(round).any(|r| r.iter().any(|l| bent.contains(l)) && r.iter().any(|l| near.contains(l)))
    };
    let mut free: HashSet<[u32; 2]> = HashSet::new();
    for l in b.lines.iter_mut().filter(|l| l.held && (goes(l) || plain)) {
        (l.handles, l.held) = (None, false);
        l.straight |= plain;
        free.insert(pair(l.ends[0], l.ends[1]));
    }
    for a in b.areas.iter_mut().filter(|a| a.inner.is_some()) {
        if (0..a.ring.len()).any(|k| free.contains(&pair(a.ring[k], a.ring[(k + 1) % a.ring.len()]))) {
            a.inner = None;
        }
    }
}

/// Keeps the edges among the lines as they ran in `was` when another line becomes hard: those of a run that closes on itself, as a cylinder's rim does, and those held
/// before. A run with an end bent only because an edge at one of its points had been made soft, and goes back.
pub fn edges_held(was: &Net, to: &mut BodyDrawing) -> Result<(), SohError> {
    let on = |l: u32| was.line_by(l).is_some_and(|x| x.ends.iter().all(|p| was.runs_on(l, *p).is_some()));
    let round = |l: &BodyLine| was.line_by(l.id).is_some_and(|o| o.handles.is_some()) || was.run_of(l.id).into_iter().all(on);
    let edge = |l: &BodyLine| was.is_hard(l.id) && !l.straight && l.handles.is_none() && round(l);
    let want: Vec<(u32, Cubic, bool)> = to.lines.iter().filter(|l| edge(l)).map(|l| (l.id, curve(was, l.id, l.ends[0]), false)).collect();
    lines_held(to, &want, &HashSet::new()).map(drop)
}

/// Refuses, by the place, what `Net::of` would refuse by numbers that nobody sees: a line of three areas, and two areas back to front at one.
pub fn can_be(b: &BodyDrawing) -> Result<(), SohError> {
    if b.areas.is_empty() {
        return Err(SohError::new("that would leave no faces; delete the part instead"));
    }
    let mut ways: HashMap<[u32; 2], [u32; 2]> = HashMap::new();
    for a in &b.areas {
        for k in 0..a.ring.len() {
            let (p, q) = (a.ring[k], a.ring[(k + 1) % a.ring.len()]);
            let n = ways.entry(pair(p, q)).or_default();
            n[usize::from(p > q)] += 1;
            if n[0] < 2 && n[1] < 2 {
                continue;
            }
            let place = |id: u32| b.points.iter().find(|x| x.id == id).map_or([f64::NAN; 3], |x| x.at);
            let at = point_text(&mid(&place(p), &place(q)));
            return Err(SohError::new(if n[0] + n[1] > 2 {
                format!("three faces would meet at the edge at {at}, and an edge has two at most")
            } else {
                format!("two faces would lie back to front at the edge at {at}")
            }));
        }
    }
    Ok(())
}
