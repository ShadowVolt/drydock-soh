// SPDX-License-Identifier: MIT
//! What a hand can touch of a room's drawn space, in the room's frame: its surfaces by name, its walls as strips one can go along, and the lines where they meet. By the record alone
//! and kept with it (kept.rs), so a pointer asks for nothing that was worked out before.
//!
//! - **The positive way along anything is `up x out`:** to the left of whoever stands inside and looks out.
//! - **A line is found where a wall's surface ends,** not by its piece's outline: an outline goes on past a bay, and there is no edge there. A wall that ends at another piece's
//!   floor, as under a ledge, ends at that piece's edge.

use super::{Held, Which};
use crate::build::path_frames::col;
use crate::companion::{Ceiling, Corner, Leg, Piece, RoomRecord, RoomSurfaces, Run, Space, Text};
use crate::format::errors::SohError;
use crate::geometry::rasterise::tri_normal;
use crate::interior::contents::{read_side, side_ends, SideOf};
use crate::interior::extent::walked_space;
use crate::interior::kept::RoomKept;
use crate::interior::runs::{leg_place, run_length, run_place, run_surfaces, wall_ends, RunEnd};
use crate::interior::shape::{ceiling_at, floor_at, pieces_of, straight_outline, ROUND_WALL_FT};
use crate::interior::surfaces::piece_surfaces;
use crate::vec3::{add, add_scaled, area_twice, box_of, cross, distance, dot, length, lerp, scale, sub, unit_recip_or_zero, unit_square_to, Bounds, Vec2, Vec3};
use std::sync::Arc;

pub(in crate::interior) const UP: Vec3 = [0.0, 0.0, 1.0];
/// Heights and places this near each other are one.
const SAME_FT: f64 = 0.02;

/// The space of a room that is meant, None where it has none of that kind.
pub(super) fn space_of(r: &RoomRecord, which: Which) -> Option<&Space> {
    if which == Which::Seen { Some(&r.seen) } else { walked_space(r) }
}

// ------------------------------------------------------------------ a wall as a strip

/// A wall from its foot to its head, along the positive way.
#[derive(Clone, Debug)]
pub(super) struct Strip {
    pub foot: Vec<Vec3>,
    pub head: Vec<Vec3>,
    /// How far along each place is, from the strip's middle.
    at: Vec<f64>,
}

/// A place on a strip.
#[derive(Clone, Copy, Debug)]
pub(super) struct On {
    pub foot: Vec3,
    pub head: Vec3,
    pub up: Vec3,
    pub out: Vec3,
}

impl Strip {
    /// Told in plan: how long it is over the ground, whatever its foot does.
    fn new(foot: Vec<Vec3>, head: Vec<Vec3>, level: bool) -> Strip {
        let mut at = vec![0.0];
        for w in foot.windows(2) {
            let mut d = sub(&w[1], &w[0]);
            if level {
                d[2] = 0.0;
            }
            at.push(at[at.len() - 1] + length(&d));
        }
        let half = at[at.len() - 1] / 2.0;
        at.iter_mut().for_each(|x| *x -= half);
        Strip { foot, head, at }
    }

    /// A line on a wall that has no foot of its own, and so much of the wall over it.
    pub fn over(line: Vec<Vec3>, up: &Vec3, high: f64) -> Strip {
        let head = line.iter().map(|p| add_scaled(p, up, high)).collect();
        Strip::new(line, head, false)
    }

    /// Half its length.
    pub fn half(&self) -> f64 {
        self.at.last().copied().unwrap_or(0.0)
    }

    pub fn on(&self, s: f64) -> On {
        let n = self.at.len();
        // The stretch it is in; one with no length, as where two pieces' floors differ, is passed over.
        let mut i = self.at.partition_point(|x| *x <= s).clamp(1, n - 1) - 1;
        while i > 0 && self.at[i + 1] - self.at[i] < 1e-9 {
            i -= 1;
        }
        let t = ((s - self.at[i]) / (self.at[i + 1] - self.at[i]).max(1e-12)).clamp(0.0, 1.0);
        let (foot, head) = (lerp(&self.foot[i], &self.foot[i + 1], t), lerp(&self.head[i], &self.head[i + 1], t));
        let rise = sub(&head, &foot);
        let up = if length(&rise) > 1e-6 { unit_recip_or_zero(&rise) } else { UP };
        let along = unit_square_to(&sub(&self.foot[i + 1], &self.foot[i]), &up);
        On { foot, head, up, out: cross(&along, &up) }
    }

    /// How far along the place nearest a point is, whatever its height.
    pub fn nearest(&self, p: &Vec3) -> f64 {
        let mut best = (f64::INFINITY, 0.0);
        for i in 0..self.at.len() - 1 {
            let on = self.on((self.at[i] + self.at[i + 1]) / 2.0);
            let flat = |v: &Vec3| add_scaled(v, &on.up, -dot(v, &on.up));
            let (d, e) = (flat(&sub(&self.foot[i + 1], &self.foot[i])), flat(&sub(p, &self.foot[i])));
            let t = (dot(&d, &e) / dot(&d, &d).max(1e-12)).clamp(0.0, 1.0);
            let off = length(&add_scaled(&e, &d, -t));
            if off < best.0 - 1e-9 {
                best = (off, self.at[i] + (self.at[i + 1] - self.at[i]) * t);
            }
        }
        best.1
    }

    /// How far along the place is that lies as far to the side as a point, `side` being the way it runs: where the wall bends away beside the point, the nearest place is short of that. Where it gets
    /// that far nowhere near, the nearest.
    pub fn across(&self, p: &Vec3, side: &Vec3) -> f64 {
        const SAME_FT: f64 = 1e-4;
        const TRIES: u32 = 40;
        let near = self.nearest(p);
        let mut t = near;
        for _ in 0..TRIES {
            // No more than what is missing: along a wall at a slant that is short of it again, and never past it.
            let short = dot(&sub(p, &self.on(t).foot), side);
            if short.abs() <= SAME_FT {
                return t;
            }
            t = (t + short).max(-self.half()).min(self.half());
        }
        near
    }

    /// Its foot and its head from one place to another.
    pub fn lines(&self, [from, to]: Vec2) -> Vec<Vec<Vec3>> {
        let (a, b) = (self.on(from), self.on(to));
        let between: Vec<usize> = (0..self.at.len()).filter(|i| self.at[*i] > from + 1e-6 && self.at[*i] < to - 1e-6).collect();
        let line = |a: Vec3, l: &[Vec3], b: Vec3| std::iter::once(a).chain(between.iter().map(|i| l[*i])).chain([b]).collect::<Vec<_>>();
        vec![line(a.foot, &self.foot, b.foot), line(a.head, &self.head, b.head)]
    }

    /// How far its foot stands off the straight line between two of its places: inward, over 0, and outward.
    pub fn bow(&self, [from, to]: Vec2) -> Vec2 {
        let (a, b) = (self.on(from), self.on(to));
        let out = cross(&unit_square_to(&sub(&b.foot, &a.foot), &a.up), &a.up);
        let off = |p: &Vec3| dot(&sub(p, &a.foot), &out);
        self.lines([from, to])[0].iter().map(off).fold([0.0, 0.0], |[i, o], x| [f64::max(i, -x), f64::max(o, x)])
    }

    fn joined(all: Vec<Strip>) -> Strip {
        let (mut foot, mut head) = (vec![], vec![]);
        for s in all {
            foot.extend(s.foot);
            head.extend(s.head);
        }
        Strip::new(foot, head, true)
    }
}

pub(super) fn find_piece<'a>(pieces: &'a [Piece], wall: &Text) -> Option<(&'a Piece, usize)> {
    let SideOf::Wall { piece, side } = read_side(wall)? else { return None };
    pieces.iter().find(|p| p.id == piece).filter(|p| side < p.outline.len()).map(|p| (p, side))
}

/// A side of a piece, its curve in the flats its wall is made of.
pub(super) fn piece_strip(p: &Piece, side: usize) -> Option<Strip> {
    let (points, sides) = straight_outline(&p.outline, ROUND_WALL_FT);
    let mut line: Vec<Vec2> = points.iter().zip(&sides).filter(|x| *x.1 as usize == side).map(|x| *x.0).collect();
    line.push(p.outline.get((side + 1) % p.outline.len().max(1))?.at);
    if line.len() < 2 || line.windows(2).all(|w| w[0] == w[1]) {
        return None;
    }
    if area_twice(&points) < 0.0 {
        line.reverse();
    }
    // A dome stands on its walls at the height it springs from.
    let top = |q: &Vec2| if let Ceiling::Dome { z, .. } = &p.ceiling { *z } else { ceiling_at(p, q) };
    Some(Strip::new(line.iter().map(|q| [q[0], q[1], floor_at(&p.floor, q)]).collect(), line.iter().map(|q| [q[0], q[1], top(q)]).collect(), true))
}

/// The sides that are one straight wall with this one, itself among them, in order along it: what somebody sees as one wall though the floor before it is in several pieces.
pub(super) fn wall_chain(skin: &Skin, pieces: &[Piece], wall: &Text) -> Vec<Text> {
    let ends = |p: &Piece, i: usize| side_ends(p, i).filter(|_| p.outline[i].bulge.is_none_or(|b| b == 0.0));
    let Some((a, b, out)) = find_piece(pieces, wall).and_then(|(p, i)| ends(p, i)) else { return vec![wall.clone()] };
    // Along the positive way, up x out.
    let way = [-out[1], out[0]];
    let along = |q: &Vec2| (q[0] - a[0]) * way[0] + (q[1] - a[1]) * way[1];
    let off = |q: &Vec2| ((q[0] - a[0]) * out[0] + (q[1] - a[1]) * out[1]).abs();
    let mut all: Vec<(f64, f64, Text)> = vec![];
    for p in pieces {
        for i in 0..p.outline.len() {
            let Some((c, d, o)) = ends(p, i) else { continue };
            let key: Text = format!("{}.{i}", p.id).into();
            if off(&c).max(off(&d)) < SAME_FT && o[0] * out[0] + o[1] * out[1] > 0.0 && (key == *wall || skin.faces.iter().any(|f| f.of == key)) {
                all.push((along(&c).min(along(&d)), along(&c).max(along(&d)), key));
            }
        }
    }
    all.sort_by(|x, y| x.0.total_cmp(&y.0));
    // The run of them that touch, round the one asked for.
    let (mut lo, mut hi) = (along(&a).min(along(&b)), along(&a).max(along(&b)));
    loop {
        let was = (lo, hi);
        for x in &all {
            if x.0 <= hi + SAME_FT && x.1 >= lo - SAME_FT {
                (lo, hi) = (lo.min(x.0), hi.max(x.1));
            }
        }
        if was == (lo, hi) {
            break;
        }
    }
    all.into_iter().filter(|x| x.0 >= lo - SAME_FT && x.1 <= hi + SAME_FT).map(|x| x.2).collect()
}

pub(super) fn chain_strip(skin: &Skin, pieces: &[Piece], wall: &Text) -> Option<Strip> {
    let mut all: Vec<Strip> = vec![];
    for k in wall_chain(skin, pieces, wall) {
        let s = find_piece(pieces, &k).and_then(|(p, i)| piece_strip(p, i))?;
        // Two floors over each other along one wall, as at a ledge, are the lower one's length once.
        let begins = |s: &Strip| s.foot[0];
        let over = |a: &Strip| { let (p, q) = (begins(a), begins(&s)); (p[0] - q[0]).abs() + (p[1] - q[1]).abs() < SAME_FT };
        match all.iter_mut().find(|a| over(a)) {
            Some(a) if s.foot[0][2] < a.foot[0][2] => a.foot = s.foot,
            Some(a) if s.foot.len() == a.foot.len() => a.head = s.head,
            Some(_) => {}
            None => all.push(s),
        }
    }
    (!all.is_empty()).then(|| Strip::joined(all))
}

/// A wall of a hallway's leg.
pub(super) fn leg_strip(run: &Run, leg: &Leg, left: bool) -> Result<Strip, SohError> {
    let n = if leg.bulge.is_none_or(|b| b == 0.0) && leg.roll.is_none_or(|r| r == 0.0) && run.shape.is_none() { 1 } else { 16 };
    let (mut foot, mut head) = (vec![], vec![]);
    for k in 0..=n {
        let f = leg_place(run, &leg.id, f64::from(k) / f64::from(n))?.frame;
        let [low, high] = wall_ends(run, &leg.id, f64::from(k) / f64::from(n), left)?.map(|p| add_scaled(&add_scaled(&col(&f, 3), &col(&f, 1), p[0]), &col(&f, 2), p[1]));
        foot.push(low);
        head.push(high);
    }
    if left {
        foot.reverse();
        head.reverse();
    }
    Ok(Strip::new(foot, head, false))
}

/// A hallway's end wall.
pub(super) fn end_strip(run: &Run, end: RunEnd) -> Result<Strip, SohError> {
    let f = run_place(run, if end == RunEnd::Start { 0.0 } else { run_length(run) })?.frame;
    let half = if end == RunEnd::Start { -run.width / 2.0 } else { run.width / 2.0 };
    let foot = [-half, half].map(|a| add_scaled(&col(&f, 3), &col(&f, 1), a));
    Ok(Strip::new(foot.to_vec(), foot.iter().map(|p| add_scaled(p, &col(&f, 2), run.height)).collect(), false))
}

/// The wall of a hallway by its name: "l3.left".
pub(super) fn leg_of_wall<'a>(run: &'a Run, wall: &Text) -> Option<(&'a Leg, bool)> {
    let s = wall.as_str()?;
    let (leg, side) = s.rsplit_once('.')?;
    let left = match side {
        "left" => true,
        "right" => false,
        _ => return None,
    };
    run.legs.iter().find(|l| l.id == *leg).map(|l| (l, left))
}

/// A room of one box as a hallway of one leg along its longer way: what is bent when the room is. Its leg has the name l1.
pub(super) fn box_run(pieces: &[Piece]) -> Option<Run> {
    let [p] = pieces else { return None };
    let Ceiling::Slope(c) = &p.ceiling else { return None };
    let flat = p.floor.x == 0.0 && p.floor.y == 0.0 && c.x == 0.0 && c.y == 0.0;
    let [a, b, _, d] = &p.outline[..] else { return None };
    if !flat || p.outline.iter().any(|c| c.bulge.is_some_and(|b| b != 0.0)) {
        return None;
    }
    let at = |c: &Corner| [c.at[0], c.at[1], p.floor.z];
    let (a, b, d) = (at(a), at(b), at(d));
    let (u, v) = (sub(&b, &a), sub(&d, &a));
    let c2 = p.outline[2].at;
    let square = dot(&u, &v).abs() < 1e-6 * length(&u) * length(&v) && distance(&add(&b, &v), &[c2[0], c2[1], p.floor.z]) < 1e-3;
    let (long, wide) = if length(&u) >= length(&v) - 1e-9 { (u, v) } else { (v, u) };
    let start = add_scaled(&a, &wide, 0.5);
    let leg = Leg { id: "l1".into(), to: add(&start, &long), bulge: None, jog: false, facing: None, roll: None };
    square.then(|| Run { start, legs: vec![leg], closed: false, width: length(&wide), height: c.z - p.floor.z, down: None, shape: None })
}

// ------------------------------------------------------------------ the whole of it

#[derive(Clone, Debug)]
pub(super) struct Face {
    pub held: Held,
    /// As `Grab::of` names it.
    pub of: Text,
    /// Into the room.
    pub n: Vec3,
    pub tri: [Vec3; 3],
}

/// A line that can be held, in the stretches there are of it.
#[derive(Clone, Debug)]
pub(super) struct Line {
    pub held: Held,
    pub of: Text,
    pub parts: Vec<[Vec3; 2]>,
    pub out: Vec3,
    pub up: Vec3,
}

#[derive(Clone, Default, Debug)]
pub(in crate::interior) struct Skin {
    pub(super) faces: Vec<Face>,
    pub(super) lines: Vec<Line>,
    pub(super) bounds: Option<Bounds>,
}

static SKINS: RoomKept<Arc<Skin>> = RoomKept::new(2048);

/// The answers kept for a record hold for `to` too: it differs in its frame alone.
pub(in crate::interior) fn carry_skins(from: &Arc<RoomRecord>, to: &Arc<RoomRecord>) {
    SKINS.carry(from, to);
}

/// Every surface and line of one of a room's spaces, shown or not. Empty for a model, the hull and a body, which have none of the record's.
pub(super) fn skin(r: &Arc<RoomRecord>, which: Which) -> Result<Arc<Skin>, SohError> {
    SKINS.get_or(r, which as u64, || {
        const ALL: RoomSurfaces = RoomSurfaces { floor: true, walls: true, ceiling: true };
        let (made, pieces, run) = match space_of(r, which) {
            Some(Space::Run(run)) => (run_surfaces(run, &ALL)?, &[][..], Some(run)),
            Some(s) if !pieces_of(s).is_empty() => (piece_surfaces(pieces_of(s), &ALL)?, pieces_of(s), None),
            _ => return Ok(Arc::default()),
        };
        let mut out = Skin::default();
        for (key, faces) in made.of.iter() {
            let Some((held, of)) = named(key) else { continue };
            for f in faces {
                for t in made.faces.shape.pos.view().tris_of(made.faces.tris(*f)) {
                    let tri = t.map(|p| *p);
                    out.faces.push(Face { held, of: of.clone(), n: tri_normal(&tri), tri });
                }
            }
        }
        out.bounds = box_of(out.faces.iter().flat_map(|f| &f.tri));
        out.lines = match run {
            Some(run) => run_lines(run)?,
            None => piece_lines(pieces, &out.faces),
        };
        Ok(Arc::new(out))
    })
}

/// A surface's key, "wall p1.2", as what is held and its name.
fn named(key: &str) -> Option<(Held, Text)> {
    let (kind, of) = key.split_once(' ')?;
    Some(match (kind, of.rsplit_once('.')) {
        ("floor", _) => (Held::Floor, format!("{of}.floor").into()),
        ("ceiling", _) => (Held::Ceiling, format!("{of}.ceiling").into()),
        ("wall", Some((_, end @ ("start" | "end")))) => (Held::End, end.into()),
        ("wall", _) => (Held::Wall, of.into()),
        _ => return None,
    })
}

fn run_lines(run: &Run) -> Result<Vec<Line>, SohError> {
    let mut out = vec![];
    for l in &run.legs {
        for left in [true, false] {
            let s = leg_strip(run, l, left)?;
            let on = s.on(0.0);
            out.push(Line { held: Held::Edge, of: format!("{}.{}/ceiling", l.id, if left { "left" } else { "right" }).into(), parts: s.head.windows(2).map(|w| [w[0], w[1]]).collect(), out: on.out, up: on.up });
        }
    }
    for (end, of) in [(RunEnd::Start, "start"), (RunEnd::End, "end")] {
        if run.closed {
            break;
        }
        let s = end_strip(run, end)?;
        for k in [0, 1] {
            let (foot, head) = (s.foot[k], s.head[k]);
            let aside = unit_recip_or_zero(&sub(&foot, &s.foot[1 - k]));
            out.push(Line { held: Held::Post, of: of.into(), parts: vec![[foot, head]], out: aside, up: s.on(0.0).up });
        }
    }
    Ok(out)
}

fn piece_lines(pieces: &[Piece], faces: &[Face]) -> Vec<Line> {
    let mut out: Vec<Line> = vec![];
    let mut put = |held: Held, of: Text, part: [Vec3; 2], side: &Vec2| match out.iter_mut().find(|l| l.of == of) {
        Some(l) => l.parts.push(part),
        None => out.push(Line { held, of, parts: vec![part], out: [side[0], side[1], 0.0], up: UP }),
    };
    let top = |p: &Piece, q: &Vec2| if let Ceiling::Dome { z, .. } = &p.ceiling { *z } else { ceiling_at(p, q) };
    let flat = |p: &Vec3| [p[0], p[1]];
    // Whether two places are on a piece's floor (true), or on its ceiling.
    let level = |p: &Piece, a: &Vec3, b: &Vec3| -> Option<bool> {
        let at = |f: &dyn Fn(&Vec2) -> f64| [a, b].iter().all(|q| (f(&flat(q)) - q[2]).abs() < SAME_FT);
        if at(&|q| floor_at(&p.floor, q)) { Some(true) } else if at(&|q| top(p, q)) { Some(false) } else { None }
    };
    for f in faces.iter().filter(|f| f.held == Held::Wall) {
        let Some((p, side)) = find_piece(pieces, &f.of) else { continue };
        for k in 0..3 {
            let (a, b) = (f.tri[k], f.tri[(k + 1) % 3]);
            if crate::js::jsmath::hypot2(a[0] - b[0], a[1] - b[1]) < SAME_FT {
                continue;
            }
            let mine = level(p, &a, &b).map(|floor| (p, side, floor));
            // Where the wall goes on over or under another piece, it ends at that one's floor or ceiling.
            let theirs = || pieces.iter().filter(|q| q.id != p.id).find_map(|q| {
                let floor = level(q, &a, &b)?;
                let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
                (0..q.outline.len()).find(|i| on_side(q, *i, &mid)).map(|i| (q, i, floor))
            });
            let Some((q, i, floor)) = mine.or_else(theirs) else { continue };
            let Some((_, _, side_out)) = side_ends(q, i) else { continue };
            let held = if floor && slopes_from(q, i) { Held::Break } else { Held::Edge };
            put(held, format!("{}.{i}/{}", q.id, if floor { "floor" } else { "ceiling" }).into(), [a, b], &side_out);
        }
    }
    // Where two floors meet at one height and go on at different slopes: the steeper one's side.
    for (i, p) in pieces.iter().enumerate() {
        for q in &pieces[i + 1..] {
            for (m, n) in (0..p.outline.len()).flat_map(|m| (0..q.outline.len()).map(move |n| (m, n))) {
                let Some([a, b]) = shared(p, m, q, n) else { continue };
                let z = |x: &Piece, at: &Vec2| floor_at(&x.floor, at);
                if (p.floor.x - q.floor.x).abs() + (p.floor.y - q.floor.y).abs() < 1e-9 || (z(p, &a) - z(q, &a)).abs() > SAME_FT || (z(p, &b) - z(q, &b)).abs() > SAME_FT {
                    continue;
                }
                let steep = |x: &Piece| x.floor.x.hypot(x.floor.y);
                let (x, k) = if steep(p) >= steep(q) { (p, m) } else { (q, n) };
                let Some((_, _, side_out)) = side_ends(x, k) else { continue };
                put(Held::Break, format!("{}.{k}/floor", x.id).into(), [[a[0], a[1], z(x, &a)], [b[0], b[1], z(x, &b)]], &side_out);
            }
        }
    }
    out
}

/// Whether a place in plan is on a side of a piece.
fn on_side(p: &Piece, side: usize, at: &Vec2) -> bool {
    let Some(s) = piece_strip(p, side) else { return false };
    s.foot.windows(2).any(|w| {
        let d = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
        let e = [at[0] - w[0][0], at[1] - w[0][1]];
        let t = ((d[0] * e[0] + d[1] * e[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-12)).clamp(0.0, 1.0);
        (e[0] - d[0] * t).hypot(e[1] - d[1] * t) < SAME_FT
    })
}

/// Whether a piece's floor slopes straight away from this side: a slope begins or ends there.
pub(super) fn slopes_from(p: &Piece, side: usize) -> bool {
    let Some((_, _, out)) = side_ends(p, side) else { return false };
    let (along, away) = (p.floor.x * -out[1] + p.floor.y * out[0], p.floor.x * out[0] + p.floor.y * out[1]);
    away.abs() > 1e-6 && along.abs() < 1e-6
}

/// The stretch that a straight side of one piece and one of another have in common, the two facing each other.
pub(super) fn shared(p: &Piece, m: usize, q: &Piece, n: usize) -> Option<[Vec2; 2]> {
    let ((a, b, out), (c, d, back)) = (side_ends(p, m)?, side_ends(q, n)?);
    let straight = |p: &Piece, i: usize| p.outline[i].bulge.is_none_or(|b| b == 0.0);
    let off = |x: &Vec2| ((x[0] - a[0]) * out[0] + (x[1] - a[1]) * out[1]).abs();
    if !straight(p, m) || !straight(q, n) || out[0] * back[0] + out[1] * back[1] > -0.9999 || off(&c).max(off(&d)) > SAME_FT {
        return None;
    }
    let l = (b[0] - a[0]).hypot(b[1] - a[1]);
    let way = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
    let t = |x: &Vec2| (x[0] - a[0]) * way[0] + (x[1] - a[1]) * way[1];
    let (lo, hi) = (t(&c).min(t(&d)).max(0.0), t(&c).max(t(&d)).min(l));
    (hi - lo > SAME_FT).then(|| [lo, hi].map(|t| [a[0] + way[0] * t, a[1] + way[1] * t]))
}

/// How far on from a place along a way a room's surface is met from outside, within `far` feet.
pub(super) fn met_from_outside(s: &Skin, from: &Vec3, way: &Vec3, far: f64) -> Option<f64> {
    met(s, from, way, far, 1.0)
}

/// The same from inside.
pub(super) fn met_from_inside(s: &Skin, from: &Vec3, way: &Vec3, far: f64) -> Option<f64> {
    met(s, from, way, far, -1.0)
}

fn met(s: &Skin, from: &Vec3, way: &Vec3, far: f64, side: f64) -> Option<f64> {
    let mut best: Option<f64> = None;
    for f in s.faces.iter().filter(|f| dot(&f.n, way) * side > 1e-6) {
        let t = dot(&sub(&f.tri[0], from), &f.n) / dot(way, &f.n);
        if t < -SAME_FT || t > far || best.is_some_and(|b| t >= b) {
            continue;
        }
        let p = add_scaled(from, way, t);
        let beside = |i: usize| dot(&cross(&sub(&f.tri[(i + 1) % 3], &f.tri[i]), &sub(&p, &f.tri[i])), &f.n);
        if (0..3).all(|i| beside(i) >= -1e-9) || (0..3).all(|i| beside(i) <= 1e-9) {
            best = Some(t);
        }
    }
    best
}

/// The nearest place of a line, and how far it is.
pub(super) fn nearest_on(parts: &[[Vec3; 2]], p: &Vec3) -> (Vec3, f64) {
    let mut best = ([0.0; 3], f64::INFINITY);
    for [a, b] in parts {
        let d = sub(b, a);
        let q = add(a, &scale(&d, (dot(&sub(p, a), &d) / dot(&d, &d).max(1e-12)).clamp(0.0, 1.0)));
        let far = distance(p, &q);
        if far < best.1 {
            best = (q, far);
        }
    }
    best
}
