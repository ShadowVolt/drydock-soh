// SPDX-License-Identifier: MIT
//! A body while one of these tools builds on it. The tool says which lines and areas there are and what curve or surface each is meant to have; `done` settles which new
//! lines are hard, holds what lies beside (`draft::held`), and gives handles and inner points only where the rules alone would make something else of it.

use super::super::cubic::handles;
use super::super::draft::{held_with, nearly_straight, Draft, Wanted};
use super::super::net::Net;
use super::super::patch::{AreaKind, Patch, Surfaces};
use super::super::ways::settle_new;
use super::super::went::{Changed, Piece};
use super::sheet::{angle, at, facing, is_level, middle, turned, part, way, Cubic, Sheet};
use crate::build::hull::frames::point_text;
use crate::companion::body::BodyDrawing;
use crate::format::errors::SohError;
use crate::geometry::normals::SMOOTH_CREASE_DEG;
use crate::vec3::{add, add_scaled, distance, scale, sub, Vec2, Vec3};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// What the rules give is good enough within this, in feet: 3 thousandths of a millimeter.
const NEAR: f64 = 1e-5;

/// Why a tool can't do it at this width.
pub(super) enum Stop {
    /// It is too wide there. A narrower one may do.
    Wide(Vec3),
    Said(SohError),
}

impl From<SohError> for Stop {
    fn from(e: SohError) -> Stop {
        Stop::Said(e)
    }
}

pub(super) fn said<T, E: From<SohError>>(why: String) -> Result<T, E> {
    Err(SohError::new(why).into())
}

/// `n` of something, in words for a note.
pub(super) fn count(n: usize, one: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") }
}

/// The turn at which a corner is one to the eye, in radians.
pub(super) fn sharp() -> f64 {
    SMOOTH_CREASE_DEG.to_radians()
}

pub(super) struct Work<'n> {
    pub b: &'n BodyDrawing,
    pub net: &'n Net<'n>,
    /// The curves and patches of the body as it was.
    pub all: Rc<Surfaces<'n, 'n>>,
    pub draft: Draft,
    sheets: HashMap<u32, Rc<Sheet>>,
    /// The curves that lines are meant to have, by the points at their ends.
    bent: Vec<([u32; 2], Cubic)>,
    /// Areas that lie on an old one, each with the old one. What is left of it is among them, under its own id.
    pieces: Vec<(u32, u32)>,
    /// Old areas that are one smooth skin with others at a new corner, across which their pieces reach.
    with: HashMap<u32, Vec<u32>>,
    /// Areas that kept their id, with the inner points they are meant to have.
    inner: Vec<(u32, [Vec3; 4])>,
    /// New lines whose hardness goes by the angle between their areas.
    ask: Vec<u32>,
    /// The points it made or moved.
    pub free: Vec<u32>,
    /// Points that become corners where only two hard lines meet at them at an angle.
    turns: Vec<u32>,
}

impl<'n> Work<'n> {
    pub fn of(b: &'n BodyDrawing, net: &'n Net<'n>) -> Work<'n> {
        Work { b, net, all: Rc::new(Surfaces::of(net)), draft: Draft::of(b), sheets: HashMap::new(), bent: vec![], pieces: vec![], with: HashMap::new(), inner: vec![], ask: vec![], free: vec![], turns: vec![] }
    }

    /// Another start on the same body, with the areas that were looked at.
    pub fn fresh(&self) -> Work<'n> {
        Work { sheets: self.sheets.clone(), all: self.all.clone(), ..Work::of(self.b, self.net) }
    }

    pub fn sheet(&mut self, area: u32) -> Result<Rc<Sheet>, SohError> {
        if let Some(s) = self.sheets.get(&area) {
            return Ok(s.clone());
        }
        let s = Rc::new(Sheet::of(&self.all, area)?);
        self.sheets.insert(area, s.clone());
        Ok(s)
    }

    /// A new point.
    pub fn point(&mut self, at: Vec3) -> u32 {
        let id = self.draft.point(at);
        self.free.push(id);
        self.turns.push(id);
        id
    }

    /// An old point to look at for a corner as well.
    pub fn may_turn(&mut self, point: u32) {
        self.turns.push(point);
    }

    /// Marks a new point as a corner: one to the eye, at which two lines would run on into each other as soon as they are hard.
    pub fn corner(&mut self, point: u32) {
        self.draft.change_point(point, |p| p.corner = true);
    }

    /// The line from `a` to `b`, new if there is none, with this curve.
    pub fn line(&mut self, a: u32, b: u32, c: Cubic) -> u32 {
        let id = self.draft.line(a, b);
        self.bent.push(([a, b], c));
        id
    }

    /// A new line like an old one: as straight and as hard, with as many steps.
    pub fn line_like(&mut self, a: u32, b: u32, c: Cubic, old: u32) -> u32 {
        let id = self.line(a, b, c);
        if let Some(was) = self.net.line_by(old) {
            self.draft.change_line(id, |l| (l.straight, l.hard, l.steps) = (was.straight, was.hard, was.steps));
        }
        id
    }

    /// An old line that ends elsewhere now, with this curve from its first end on.
    pub fn retie(&mut self, line: u32, ends: [u32; 2], c: Cubic) {
        self.draft.change_line(line, |l| (l.ends, l.handles) = (ends, None));
        self.bent.push((ends, c));
    }

    /// New lines that are hard where their areas meet at more than 40 degrees.
    pub fn settle(&mut self, line: u32) {
        self.ask.push(line);
    }

    /// A new area that is a piece of an old one, and lies on it.
    pub fn piece(&mut self, ring: &[u32], of: u32) -> u32 {
        let id = self.draft.area(ring, None);
        self.pieces.push((id, of));
        id
    }

    /// Areas whose pieces may reach over the lines between them.
    pub fn one_skin(&mut self, areas: &[u32]) {
        for a in areas {
            self.with.entry(*a).or_default().extend(areas.iter().filter(|b| *b != a));
        }
    }

    /// What is left of an area, which keeps its id, so that the pick stays on it.
    pub fn left(&mut self, area: u32, ring: Vec<u32>) {
        for k in 0..ring.len() {
            self.draft.line(ring[k], ring[(k + 1) % ring.len()]);
        }
        self.draft.change_area(area, |a| (a.turned, a.ring, a.inner) = (a.turned && a.ring.len() == ring.len(), ring, None));
        self.pieces.push((area, area));
    }

    /// An old area whose corners went along on its own surface.
    pub fn lies_on_itself(&mut self, area: u32) {
        self.pieces.push((area, area));
    }

    /// An area that is itself still, though its corners moved, with the inner points its patch is meant to have.
    pub fn keeps(&mut self, area: u32, inner: [Vec3; 4]) {
        self.inner.push((area, inner));
    }

    pub fn done(mut self, notes: Vec<String>) -> Result<Changed, SohError> {
        self.draft.swept();
        let there: HashSet<u32> = self.draft.to.lines.iter().map(|l| l.id).collect();
        self.ask.retain(|l| there.contains(l));
        if !self.ask.is_empty() {
            self.draft.to = settle_new(self.draft.to, &self.ask)?;
        }
        self.corners()?;
        self.bend()?;
        self.fill()?;
        self.told()?;
        self.draft.notes = notes;
        Ok(self.draft.done())
    }

    /// Two hard lines run on into each other whatever their angle, so a new point where only two meet at more than 40 degrees is marked.
    fn corners(&mut self) -> Result<(), SohError> {
        let bent: HashMap<[u32; 2], Cubic> = self.bent.iter().copied().collect();
        let mut sharp_ones = vec![];
        {
            let net = Net::of(&self.draft.to)?;
            let all = Surfaces::of(&net);
            for p in &self.turns {
                let hard: Vec<u32> = net.lines_at(*p).iter().copied().filter(|l| net.is_hard(*l)).collect();
                let [a, b] = hard[..] else { continue };
                let leaves = |l: u32| -> Vec3 {
                    let Some(l) = net.line_by(l) else { return [0.0; 3] };
                    let q = if l.ends[0] == *p { l.ends[1] } else { l.ends[0] };
                    if let Some(c) = bent.get(&[*p, q]) {
                        way(c, 0.0)
                    } else if let Some(c) = bent.get(&[q, *p]) {
                        scale(&way(c, 1.0), -1.0)
                    } else {
                        way(&all.curve(l.id, *p), 0.0)
                    }
                };
                if angle(&scale(&leaves(a), -1.0), &leaves(b)) > sharp() {
                    sharp_ones.push(*p);
                }
            }
        }
        sharp_ones.into_iter().for_each(|p| self.draft.change_point(p, |p| p.corner = true));
        Ok(())
    }

    /// The lines as they are meant, and those beside them as they were: `held_with` gives handles where the rules alone make something else.
    fn bend(&mut self) -> Result<(), SohError> {
        let meant: Vec<(u32, Cubic, bool)> = {
            let net = Net::of(&self.draft.to)?;
            let own = |(ends, c): &([u32; 2], Cubic)| net.line(ends[0], ends[1]).map(|l| (l.id, if l.ends[0] == ends[0] { *c } else { turned(*c) }, true));
            self.bent.iter().filter_map(own).collect()
        };
        for (id, c, _) in &meant {
            // A plain body has bent lines all the same where the skin bends, but none for the slight twist of a face with straight sides: beside it they would swell when pulled.
            let level = is_level(c) || (self.b.plain_lines && nearly_straight(&handles(c)));
            self.draft.change_line(*id, |l| l.straight &= level);
        }
        let to = std::mem::replace(&mut self.draft.to, BodyDrawing::empty());
        self.draft.to = held_with(self.net, to, &self.free, Wanted { lines: meant, areas: vec![] })?;
        Ok(())
    }

    /// Inner points for the areas that the rules alone would fill otherwise than meant.
    fn fill(&mut self) -> Result<(), SohError> {
        let mut found: Vec<(u32, [Vec3; 4])> = vec![];
        {
            let net = Net::of(&self.draft.to)?;
            let all = Surfaces::of(&net);
            let four = |id: u32| net.sides(id).len() == 4 && all.kind(id) != AreaKind::Flat;
            // Between straight lines on a plain body it is as straight as they are, unless it was given inner points before.
            let plain = |id: u32, of: u32| {
                let bare = |n: &Net, a: u32| n.area(a).is_none_or(|a| a.inner.is_none());
                self.b.plain_lines && bare(&net, id) && bare(self.net, of) && net.lines_of(id).iter().all(|l| net.line_by(*l).is_some_and(|l| l.straight))
            };
            for (id, meant) in &self.inner {
                if let Some(p) = all.patch(*id).filter(|_| four(*id) && !plain(*id, *id)) {
                    let has = inner_of(&net, &p);
                    let old = net.area(*id).and_then(|a| a.inner).unwrap_or([[0.0; 3]; 4]);
                    found.push((*id, std::array::from_fn(|k| add(&old[k], &sub(&meant[k], &has[k])))));
                }
            }
            for (id, of) in &self.pieces {
                if !four(*id) || plain(*id, *of) {
                    continue;
                }
                let on: Vec<u32> = std::iter::once(*of).chain(self.with.get(of).into_iter().flatten().copied()).collect();
                let on = on.iter().map(|a| self.sheets.get(a).cloned().map_or_else(|| Sheet::of(&self.all, *a).map(Rc::new), Ok)).collect::<Result<Vec<_>, _>>()?;
                // An area that slid along may have had inner points of its own.
                let old = net.area(*id).and_then(|a| a.inner).unwrap_or([[0.0; 3]; 4]);
                let by = laid_on(&all, *id, &on)?;
                found.push((*id, std::array::from_fn(|k| add(&old[k], &by[k]))));
            }
        }
        for (id, by) in found {
            let some = by.iter().any(|v| distance(v, &[0.0; 3]) > NEAR);
            self.draft.change_area(id, |a| a.inner = some.then_some(by));
        }
        Ok(())
    }

    /// Where the pieces of each old area lie on it.
    fn told(&mut self) -> Result<(), SohError> {
        let net = Net::of(&self.draft.to)?;
        for (id, of) in &self.pieces {
            let corners = net.corners(*id);
            let corners = if corners.len() == 4 { corners } else { net.area(*id).map_or(vec![], |a| a.ring.clone()) };
            let from = places_on(&self.all, *of, &corners.iter().map(|p| net.at(*p)).collect::<Vec<_>>())?;
            self.draft.went.areas.entry(*of).or_default().push(Piece { new: *id, from });
        }
        Ok(())
    }
}

/// The four inner control points of a patch in the order of its corners.
pub(super) fn inner_of(net: &Net, p: &Patch) -> [Vec3; 4] {
    [p.at[1][1], p.at[1][2], p.at[2][2], p.at[2][1]].map(|q| net.out(&q))
}

/// Places on an old area by the two numbers that `skin::spot_on` takes. A flat area with four sides has them of its patch too.
fn places_on(all: &Surfaces, area: u32, at: &[Vec3]) -> Result<Vec<Vec2>, SohError> {
    let sheet = Sheet::of(all, area)?;
    match all.patch(area).filter(|_| sheet.is_flat() && all.net.sides(area).len() == 4) {
        Some(p) => {
            let p = p.at.map(|row| row.map(|q| all.net.out(&q)));
            Ok(at.iter().map(|q| on_level_patch(&p, q)).collect())
        }
        None => Ok(at.iter().map(|p| sheet.place(p, None)).collect()),
    }
}

/// The `u` and `v` of a place on a level patch.
fn on_level_patch(p: &[[Vec3; 4]; 4], q: &Vec3) -> Vec2 {
    let look = |uv: &Vec2| {
        let across: Cubic = std::array::from_fn(|r| at(&p[r], uv[0]));
        at(&across, uv[1])
    };
    const LOOKS: usize = 7;
    let all = (0..LOOKS * LOOKS).map(|k| [(k % LOOKS) as f64, (k / LOOKS) as f64].map(|x| x / (LOOKS - 1) as f64));
    let mut uv = all.map(|x| (distance(&look(&x), q), x)).fold((f64::INFINITY, [0.5; 2]), |best, x| if x.0 < best.0 { x } else { best }).1;
    for _ in 0..24 {
        const H: f64 = 1e-6;
        let s = look(&uv);
        let slope = |x: Vec2| scale(&sub(&look(&x), &s), 1.0 / H);
        let Some(by) = super::sheet::solved(&slope([uv[0] + H, uv[1]]), &slope([uv[0], uv[1] + H]), &sub(q, &s)) else { break };
        uv = std::array::from_fn(|k| uv[k] + by[k].clamp(-0.4, 0.4));
        if by[0].abs() + by[1].abs() < 1e-12 {
            break;
        }
    }
    uv
}

/// How far the inner points of a new area have to go for it to lie on an old one, by least squares over places inside of it. `on`: the old area, and those it may reach over.
/// It sets out from the patch by the four sides alone. The rules turn a patch to face as its neighbors do, and on a strip a foot wide and 30 long that takes its inner points
/// a foot along the skin, from where no distance to the skin brings them back: the strip folds over its own rim.
fn laid_on(all: &Surfaces, area: u32, on: &[Rc<Sheet>]) -> Result<[Vec3; 4], SohError> {
    const TIMES: usize = 5;
    let (net, own) = (all.net, all.one(area)?);
    let old = &on[0];
    let corners: Vec<Vec2> = net.corners(area).iter().map(|p| old.place(&net.at(*p), None)).collect();
    // The old skin's place nearest to one: on the area itself, or on the one beside it where that ends.
    let nearest = |p: &Vec3, guess: Vec2| {
        let uv = old.place(p, Some(guess));
        if on.len() == 1 || old.holds(&uv) {
            return old.spot(&uv);
        }
        let beside = on[1..].iter().map(|s| (s, s.place(p, None))).find(|(s, uv)| s.holds(uv));
        beside.map_or_else(|| old.spot(&uv), |(s, uv)| s.spot(&uv))
    };
    let mut by = match (&all.own(area).plain, all.patch(area)) {
        (Some(plain), Some(p)) => {
            let (from, has) = (inner_of(net, plain), inner_of(net, &p));
            std::array::from_fn(|k| sub(&from[k], &has[k]))
        }
        _ => [[0.0; 3]; 4],
    };
    // What moves with each inner point, in the order of the corners.
    let weigh = |u: f64, v: f64| {
        let (a, b) = ([3.0 * (1.0 - u) * (1.0 - u) * u, 3.0 * (1.0 - u) * u * u], [3.0 * (1.0 - v) * (1.0 - v) * v, 3.0 * (1.0 - v) * v * v]);
        [a[0] * b[0], a[1] * b[0], a[1] * b[1], a[0] * b[1]]
    };
    for _ in 0..2 {
        let (mut m, mut r) = ([[0.0; 4]; 4], [[0.0; 3]; 4]);
        for k in 0..TIMES * TIMES {
            let [u, v] = [k % TIMES, k / TIMES].map(|x| (x as f64 + 1.0) / (TIMES as f64 + 1.0));
            let w = weigh(u, v);
            let has = (0..4).fold(own.spot([u, v]).at, |s, i| add_scaled(&s, &by[i], w[i]));
            let guess: Vec2 = std::array::from_fn(|i| (1.0 - v) * ((1.0 - u) * corners[0][i] + u * corners[1][i]) + v * (u * corners[2][i] + (1.0 - u) * corners[3][i]));
            let off = sub(&nearest(&has, guess), &has);
            if !off.iter().all(|x| x.is_finite()) {
                return Err(SohError::new(format!("the face at {} can't be parted there", point_text(&middle(net, area)))));
            }
            for i in 0..4 {
                (0..4).for_each(|j| m[i][j] += w[i] * w[j]);
                (0..3).for_each(|x| r[i][x] += w[i] * off[x]);
            }
        }
        (0..4).for_each(|i| m[i][i] += 1e-9);
        let more = solved_four(m, r);
        by = std::array::from_fn(|i| add(&by[i], &more[i]));
    }
    Ok(by)
}

/// Four equations, their right side a place each.
fn solved_four(mut m: [[f64; 4]; 4], mut r: [Vec3; 4]) -> [Vec3; 4] {
    for c in 0..4 {
        let p = (c..4).fold(c, |best, i| if m[i][c].abs() > m[best][c].abs() { i } else { best });
        m.swap(c, p);
        r.swap(c, p);
        for i in 0..4 {
            if i != c {
                let f = m[i][c] / m[c][c];
                (c..4).for_each(|j| m[i][j] -= f * m[c][j]);
                r[i] = add_scaled(&r[i], &r[c].clone(), -f);
            }
        }
    }
    std::array::from_fn(|i| scale(&r[i], 1.0 / m[i][i]))
}

// ------------------------------------------------------------------ the areas a tool works on

/// Areas with the lines round them.
pub(super) struct Region {
    pub areas: Vec<u32>,
    pub rim: Vec<RimLine>,
    /// For each point of the rim, the rim line that sets out there and the one that arrives, by their places in `rim`.
    pub at: HashMap<u32, [usize; 2]>,
}

/// A line with the region on one side of it, as the ring of that area goes.
#[derive(Clone, Copy)]
pub(super) struct RimLine {
    pub line: u32,
    pub area: u32,
    pub ends: [u32; 2],
}

/// The areas at a point of a rim, counterclockwise from outside, from the rim line that sets out there to the one that arrives, and the lines between them.
pub(super) struct Fan {
    pub areas: Vec<u32>,
    pub lines: Vec<u32>,
}

impl Region {
    /// `grows`: what has its place on the rim, for a refusal.
    pub fn of(net: &Net, areas: &[u32], grows: &str) -> Result<Region, SohError> {
        if areas.is_empty() {
            return said("no face is selected; select at least one".to_owned());
        }
        let inside: HashSet<u32> = areas.iter().copied().collect();
        let mut rim = vec![];
        for a in areas {
            let ring = net.area(*a).map_or(&[][..], |a| &a.ring);
            for (k, l) in net.lines_of(*a).into_iter().enumerate() {
                if net.beside(l).iter().filter(|x| inside.contains(x)).count() == 1 {
                    rim.push(RimLine { line: l, area: *a, ends: [ring[k], ring[(k + 1) % ring.len()]] });
                }
            }
        }
        if rim.is_empty() {
            return said(format!("the selection takes in every face of the body, so there is no edge for {grows} to grow from; leave some faces out"));
        }
        let mut at: HashMap<u32, [usize; 2]> = HashMap::new();
        for (i, r) in rim.iter().enumerate() {
            for k in 0..2 {
                let has = at.entry(r.ends[k]).or_insert([usize::MAX; 2]);
                if has[k] != usize::MAX {
                    return said(format!("the edge of the selection meets itself at {}; add or leave out a face there so its edge doesn't touch itself", point_text(&net.at(r.ends[k]))));
                }
                has[k] = i;
            }
        }
        Ok(Region { areas: areas.to_vec(), rim, at })
    }

    pub fn has(&self, area: u32) -> bool {
        self.areas.contains(&area)
    }

    pub fn fan(&self, net: &Net, point: u32) -> Fan {
        let [out, arrives] = self.at[&point];
        let mut fan = Fan { areas: vec![self.rim[out].area], lines: vec![] };
        while let Some(l) = before(net, fan.areas[fan.areas.len() - 1], point).filter(|l| *l != self.rim[arrives].line) {
            let Some(next) = net.beside(l).iter().copied().find(|a| !fan.areas.contains(a)) else { break };
            fan.lines.push(l);
            fan.areas.push(next);
        }
        fan
    }

    /// Its rim as loops of points, each with the region on its left.
    pub fn loops(&self) -> Vec<Vec<usize>> {
        let mut seen = HashSet::new();
        let mut out = vec![];
        for first in 0..self.rim.len() {
            let (mut round, mut i) = (vec![], first);
            while seen.insert(i) {
                round.push(i);
                i = self.at[&self.rim[i].ends[1]][0];
                if i == usize::MAX {
                    break;
                }
            }
            if !round.is_empty() {
                out.push(round);
            }
        }
        out
    }
}

/// The line by which an area's ring comes to a point.
pub(super) fn before(net: &Net, area: u32, point: u32) -> Option<u32> {
    let ring = &net.area(area)?.ring;
    let k = ring.iter().position(|p| *p == point)?;
    net.line(ring[(k + ring.len() - 1) % ring.len()], point).map(|l| l.id)
}

/// The line by which an area's ring leaves a point.
pub(super) fn after(net: &Net, area: u32, point: u32) -> Option<u32> {
    let ring = &net.area(area)?.ring;
    let k = ring.iter().position(|p| *p == point)?;
    net.line(point, ring[(k + 1) % ring.len()]).map(|l| l.id)
}

/// The mean way areas face, a vector as long as twice their area.
pub(super) fn facing_all(all: &Surfaces, areas: &[u32]) -> Vec3 {
    areas.iter().fold([0.0; 3], |s, a| add(&s, &facing(all, *a)))
}

/// The stretch of an old line from one of its points on, as `Sheet::crossing` measures it, up to where its other end is cut.
pub(super) fn left_of(all: &Surfaces, line: u32, from: u32, cut: [f64; 2]) -> Cubic {
    part(&all.curve(line, from), cut[0], 1.0 - cut[1])
}
