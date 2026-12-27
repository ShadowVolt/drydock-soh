// SPDX-License-Identifier: MIT
//! A fillet where its join has no room for the radius: the strip narrows as it comes near such a place, down to nothing where
//! the join meets it, and widens again behind it. fillet.rs tries this only where the fillet is refused and no smaller
//! radius builds either. Nothing here is ported from the game. Units are feet.
//!
//! Such a place stops every radius alike. A seam that crosses a hard edge of a shell at a slant has stations beside the
//! edge whose way back from the seam runs onto it, however short that way is; and where the seam turns sharply towards the
//! side it is trimmed on, the trim lines from its two sides cross. (Where the ball can turn about the edge, the fan of
//! fillet_trim.rs rounds the corner, and there is no such place.)
//!
//! Room. A strip's width here is the greater of its radius and its setback. What is known of the room along a seam is a list
//! of `Room`s: a place and the width there is room for in it. Further off there is SLOPE more of it a foot, so the width
//! anywhere is the least that any of them leaves, and never more than the radius asked for gives. Known before anything is
//! cut: where the shells meet too flat or too nearly shut (`angles`), where the seam turns (`bends`), and where the walk
//! back from the seam stops short (`walks`). What the imprint and the strip refuse after that is met with a `Room` at the
//! station nearest the place they name (Narrowing::narrow_at), and the join is tried again.
//!
//! Strips. Where the width is under what a strip can be made of (`least`) the seam stays as it is. Each stretch between two
//! such gaps gets a strip of its own, which starts and ends in one point on the seam; a seam with no gap gets one that runs
//! round, as ever. The stations are those of fillet_trim.rs, each made with the radius at its own place.
//!
//! A rim of one solid (Joined::of_rim) is given by its width in place of a radius: there a strip's size, what this file calls
//! its radius, is its setback. A rim that ends is read as a ring all the same, closed by a last edge that is none
//! (Seam::beyond), with no room anywhere on it: so the strip runs out before the rim does.

use super::{Fan, Joined, Placed, Placement, Run, SHUT_DEG, FLAT_DEG, SIDES, Seam, SeamCorner, SeamEdge, Side, SquaredCorners, Trim, Trimmed, Walked, angle_of, deg, facing};
use crate::build::hull::fillet::steps_of;
use crate::build::hull::kernel::SNAP_FT;
use crate::build::hull::refusal::Stop;
use crate::build::hull::slice::SurfacePoint;
use crate::build::hull::surface_walk::{ROUTE_FT, WalkResult, WalkResultStopped, key_of, walk_on};
use crate::build::hull::thin::ThinWays;
use crate::geometry::normals::SMOOTH_CREASE_DEG;
use crate::js::jsmath::{cos, tan};
use crate::js::jsnum::{js_max, js_min};
use crate::vec3::{Vec3, distance, dot, sub, unit_recip as unit};
use std::cell::RefCell;
use std::f64::consts::PI;

/// How much wider a strip gets in each foot along the seam.
const SLOPE: f64 = 0.5;
/// The least setback of a station: the imprint takes a line through any corner within ROUTE_FT of it, and the seam's own
/// corners are that near one set back less.
const LEAST_SETBACK_FT: f64 = 2.0 * ROUTE_FT;
/// The least a step of a section may be long, so that the triangles from a strip's end to its first section are no slivers.
const LEAST_STEP_FT: f64 = 2.0 * SNAP_FT;
/// How far a trim line stays off the edge its walk stopped at.
const CLEAR_FT: f64 = 2.0 * ROUTE_FT;
/// The nearest two stations are placed, a strip ends to the middle of a gap, and its lines pass a corner of the seam.
const APART_FT: f64 = 1.25 * ROUTE_FT;
/// The least a shell must bend at a corner of the seam for that corner to get a fan.
const FAN_FROM_DEG: f64 = 15.0;
/// The least turn of the seam that is looked at, in radians.
const LEAST_TURN: f64 = 0.02;
/// How much of the way from one station to the next the turn of the seam between them may take off the trim line.
const TURN_SHARE: f64 = 0.9;

/// Why there is no room for the radius at a place.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Why {
    /// The way back from the seam runs onto an edge, or onto another stretch of the seam.
    Edge,
    /// The seam turns.
    Bend,
    /// The shells meet too flat or too nearly shut.
    Angle,
    /// The imprint or the strip was refused there.
    Joint,
}

/// The room within `w` of a place `s` along the seam: a strip `q` wide.
#[derive(Clone, Copy, Debug)]
struct Room {
    s: f64,
    q: f64,
    w: f64,
    why: Why,
}

/// A stretch of a seam that stays as it is, from `lo` (0 up to the seam's length) to `hi`, which can pass the seam's first
/// corner; and the room that has least there.
struct Gap {
    lo: f64,
    hi: f64,
    worst: Room,
}

/// A corner with its fan, made with the radius `r`; `held` where no larger one could be walked, so that the strip is to be
/// no wider there.
struct Fanned {
    c: SeamCorner,
    s: f64,
    r: f64,
    held: bool,
    fan: Fan,
}

/// What is known of a seam before anything of it is cut.
struct Known {
    angles: Vec<Room>,
    bends: Vec<Room>,
    walks: Vec<Room>,
    /// The corners the ball turns about.
    found: Vec<SeamCorner>,
}

struct Plan {
    rooms: Vec<Room>,
    gaps: Vec<Gap>,
    fans: Vec<Fanned>,
}

/// A stretch between two gaps, and how far past each of its ends its strip may run to come to nothing.
#[derive(Clone, Copy)]
struct Span {
    lo: f64,
    hi: f64,
    room: [f64; 2],
}

/// A station as it was placed: its seam and place on it, the width there and the full one, the least a strip can have there,
/// the seam's length, and its two trim points and the point on the seam.
struct Stand {
    seam: usize,
    s: f64,
    q: f64,
    full: f64,
    least: f64,
    total: f64,
    at: [Vec3; 3],
}

/// What came of narrowing a fillet, for the user.
#[derive(Clone, Debug, Default)]
pub(crate) struct Told {
    /// Where the join stays as it was: the place, or where a longer stretch of it starts and ends.
    pub gaps: Vec<(Vec3, Option<Vec3>, Why)>,
    /// The least radius away from the gaps, where it is less than the one asked for, and where that is.
    pub least: Option<(f64, Vec3)>,
    /// How long the seams are, how much of that has a strip, and how much one of the whole radius.
    pub length: f64,
    pub rounded: f64,
    pub full: f64,
    /// How many seams have a strip.
    pub seams: usize,
    /// For a rim of one solid, the stretches of it that stay crisp, but for the short one at its own end: the middle of each and
    /// its length.
    pub crisp: Vec<(Vec3, f64)>,
}

/// A fillet being narrowed: call `trim`, and after each refusal `narrow_at` with the place it names.
pub(crate) struct Narrowing<'a> {
    u: &'a Joined,
    radius: f64,
    segments: Option<f64>,
    what: &'a str,
    known: Vec<Option<Known>>,
    /// The rooms refusals have made, by seam.
    spots: Vec<Vec<Room>>,
    stands: Vec<Stand>,
    pub told: Told,
}

impl<'a> Narrowing<'a> {
    pub(crate) fn new(u: &'a Joined, radius: f64, segments: Option<f64>, what: &'a str) -> Self {
        let n = u.seams.len();
        Narrowing { u, radius, segments, what, known: (0..n).map(|_| None).collect(), spots: vec![vec![]; n], stands: vec![], told: Told::default() }
    }

    /// The trim with the room as it is known so far.
    pub(crate) fn trim(&mut self, thin: &ThinWays) -> Result<Trimmed, Stop> {
        let squared = SquaredCorners::none();
        let t = self.start(&squared, thin);
        let joins = self.place(&t)?;
        if joins.is_empty() {
            return t.refuse("the join has no room for a fillet anywhere".into());
        }
        t.cut(joins)
    }

    fn start<'t>(&self, squared: &'t SquaredCorners, thin: &'t ThinWays) -> Trim<'t>
    where
        'a: 't,
    {
        Trim { u: self.u, m: &self.u.m, radius: self.radius, what: self.what, builds: None, placement: Placement::Corners, squared, thin, points: RefCell::new(vec![]) }
    }

    /// Every seam's strips with their stations placed, and `told` and `stands` with them.
    fn place(&mut self, t: &Trim<'_>) -> Result<Vec<Placed>, Stop> {
        self.stands.clear();
        self.told = Told::default();
        let mut out = vec![];
        let u = self.u;
        for (j, sm) in u.seams.iter().enumerate() {
            let seam = Seam::of(t, &sm.ids);
            let lane = Lane::of(&seam, self.segments)?;
            let known = self.known[j].get_or_insert_with(|| lane.known());
            let plan = lane.plan(known, &self.spots[j]);
            let spans: Vec<Option<Span>> = if plan.gaps.is_empty() { vec![None] } else { lane.spans(&plan.gaps).into_iter().map(Some).collect() };
            let mut rounded: Vec<[f64; 2]> = vec![];
            for span in spans {
                let [lo, hi] = span.map_or([0.0, seam.total], |s| [s.lo, s.hi]);
                let Some((placed, stands)) = lane.strip(&plan, &known.found, span) else {
                    self.told.gaps.push((lane.point(lo), Some(lane.point(hi)), Why::Joint));
                    continue;
                };
                self.stands.extend(stands.into_iter().map(|(s, at)| {
                    let k = lane.edge_at(s);
                    let full = self.radius * lane.wide(k);
                    Stand { seam: j, s, q: js_min(full, lane.size(&plan.rooms, s)), full, least: lane.least(k) * lane.wide(k), total: seam.total, at }
                }));
                rounded.push([lo, hi]);
                out.push(placed);
            }
            lane.tell(&plan, &rounded, &mut self.told);
        }
        Ok(out)
    }

    /// Makes less room at the station nearest `place`: half the width there, nothing the next time, then nothing for a
    /// stretch that doubles. False where there is nothing left to narrow.
    pub(crate) fn narrow_at(&mut self, place: &Vec3) -> bool {
        let mut near: Option<(f64, &Stand)> = None;
        for x in &self.stands {
            let d = x.at.iter().fold(f64::INFINITY, |d, p| js_min(d, distance(p, place)));
            if near.is_none_or(|n| d < n.0) {
                near = Some((d, x));
            }
        }
        let Some((_, x)) = near else { return false };
        let away = |r: &Room| js_max(0.0, ring_apart(r.s, x.s, x.total) - r.w);
        let spots = &mut self.spots[x.seam];
        let mut same: Option<usize> = None;
        for (i, r) in spots.iter().enumerate() {
            if away(r) <= js_max(x.full / 2.0, 4.0 * LEAST_SETBACK_FT) && same.is_none_or(|b| away(r) < away(&spots[b])) {
                same = Some(i);
            }
        }
        let Some(r) = same.and_then(|i| spots.get_mut(i)) else {
            spots.push(Room { s: x.s, q: if x.q / 2.0 < x.least { 0.0 } else { x.q / 2.0 }, w: 0.0, why: Why::Joint });
            return true;
        };
        if r.q > 0.0 {
            *r = Room { s: x.s, q: 0.0, ..*r };
        } else {
            r.w = if r.w > 0.0 { 2.0 * r.w } else { x.full / 4.0 };
        }
        r.w <= x.total / 2.0
    }
}

/// The largest radius up to a quarter of the longest seam's length at which a narrowed strip has its whole radius along half of the joins or more, to 2 %, and two smaller
/// ones, for a caller that asks for the largest that fits: that one may not build.
pub(crate) fn roomy_radii(u: &Joined, segments: Option<f64>, what: &str) -> Vec<f64> {
    let long = |s: &crate::build::hull::boolean::BooleanResultSeam| (0..s.pos.len()).fold(0.0, |l, i| l + distance(&s.pos[i], &s.pos[(i + 1) % s.pos.len()]));
    let longest = u.seams.iter().fold(0.0, |l, s| js_max(l, long(s)));
    let (squared, thin) = (SquaredCorners::none(), ThinWays::default());
    let thousandth = |r: f64| (r * 1000.0).floor() / 1000.0;
    let roomy = |radius: f64| {
        let mut n = Narrowing::new(u, radius, segments, what);
        let t = n.start(&squared, &thin);
        n.place(&t).is_ok_and(|l| !l.is_empty()) && 2.0 * n.told.full >= n.told.length
    };
    let least = js_max(LEAST_SETBACK_FT, 2.0 * longest / super::MOST_STATIONS);
    let (mut lo, mut hi) = (thousandth(longest / 4.0), None);
    while !roomy(lo) {
        hi = Some(lo);
        lo = thousandth(lo * 0.7);
        if !(lo > least) {
            return vec![];
        }
    }
    let mut hi = hi.unwrap_or(lo);
    while hi - lo > js_max(0.02 * lo, 0.002) {
        let mid = thousandth((lo + hi) / 2.0);
        if roomy(mid) { lo = mid } else { hi = mid }
    }
    [1.0, 0.8, 0.6].map(|x| thousandth(lo * x)).to_vec()
}

/// How far apart two places are round a seam `total` long.
fn ring_apart(a: f64, b: f64, total: f64) -> f64 {
    let d = (a - b).abs() % total;
    js_min(d, total - d)
}

/// A seam with the angle between the shells at each of its edges, and how many steps a section of its strip takes.
struct Lane<'l, 't, 'a> {
    seam: &'l Seam<'t, 'a>,
    theta: Vec<f64>,
    steps: f64,
}

impl<'l, 't, 'a> Lane<'l, 't, 'a> {
    fn of(seam: &'l Seam<'t, 'a>, segments: Option<f64>) -> Result<Self, Stop> {
        let theta = (0..seam.n()).map(|k| if seam.beyond(k) { Ok(PI / 2.0) } else { Ok(seam.edge(k)?.theta) }).collect::<Result<Vec<f64>, Stop>>()?;
        let mut lane = Lane { seam, theta, steps: 1.0 };
        let turn = (0..seam.n()).filter(|k| lane.rounds(*k)).fold(0.0, |m, k| js_max(m, PI - lane.theta[k]));
        lane.steps = steps_of(segments, turn);
        Ok(lane)
    }

    fn radius(&self) -> f64 {
        self.seam.t.radius
    }

    /// Whether a strip's size is its width, and not the ball's radius.
    fn by_width(&self) -> bool {
        self.seam.t.u.by_width
    }

    /// How long the seam is, without the way from the end of an open one back to its start.
    fn long(&self) -> f64 {
        let last = self.seam.n() - 1;
        if self.seam.beyond(last) { self.seam.starts[last] } else { self.seam.total }
    }

    /// Whether the shells meet at an angle a fillet can round at seam edge k.
    fn rounds(&self, k: usize) -> bool {
        !self.seam.beyond(k) && (SHUT_DEG..=FLAT_DEG).contains(&deg(self.theta[k]))
    }

    /// The angle there, held to those a fillet can round.
    fn held(&self, k: usize) -> f64 {
        js_max(SHUT_DEG * PI / 180.0, js_min(FLAT_DEG * PI / 180.0, self.theta[k]))
    }

    /// The radius for a setback of 1 at seam edge k; by width, the width for it.
    fn half(&self, k: usize) -> f64 {
        if self.by_width() { 1.0 } else { tan(self.held(k) / 2.0) }
    }

    /// The radius of the ball for a radius of 1, or for a width of 1.
    fn ball(&self, k: usize) -> f64 {
        if self.by_width() { tan(self.held(k) / 2.0) } else { 1.0 }
    }

    /// The width for a radius of 1.
    fn wide(&self, k: usize) -> f64 {
        js_max(1.0, 1.0 / self.half(k))
    }

    /// The least radius of a station on seam edge k.
    fn least(&self, k: usize) -> f64 {
        js_max(LEAST_SETBACK_FT * self.half(k), (LEAST_STEP_FT * self.steps) / ((PI - self.held(k)) * self.ball(k)))
    }

    /// The shortest strip worth its two ends.
    fn least_span(&self) -> f64 {
        js_max(self.radius() / 2.0, 6.0 * APART_FT)
    }

    fn ring(&self, s: f64) -> f64 {
        ((s % self.seam.total) + self.seam.total) % self.seam.total
    }

    fn apart(&self, a: f64, b: f64) -> f64 {
        ring_apart(a, b, self.seam.total)
    }

    /// The seam edge that holds a place.
    fn edge_at(&self, s: f64) -> usize {
        let s = self.ring(s);
        self.seam.starts.partition_point(|x| *x <= s).max(1) - 1
    }

    /// A place along the seam as a point of A's face there.
    fn on_seam(&self, s: f64) -> Option<(SurfacePoint, Vec3)> {
        let (seam, s) = (self.seam, self.ring(s));
        // Past the end of an open rim: its end or its start, whichever is nearer.
        let (k, s) = match self.edge_at(s) {
            k if !seam.beyond(k) => (k, s),
            k if s - seam.starts[k] < seam.total - s => (k.checked_sub(1)?, s),
            _ => (0, 0.0),
        };
        let e = seam.edge(k).ok()?;
        let f = js_max(0.0, js_min(1.0, (s - seam.starts[k]) / seam.lens[k]));
        let on = SurfacePoint { tri: e.tri[0], w: weights(seam, &e, 0, f) };
        let p = seam.t.point_of(&on);
        Some((on, p))
    }

    fn point(&self, s: f64) -> Vec3 {
        self.on_seam(s).map_or([0.0; 3], |x| x.1)
    }

    /// The width there is room for at a place.
    fn size(&self, rooms: &[Room], s: f64) -> f64 {
        rooms.iter().fold(f64::INFINITY, |q, r| js_min(q, r.q + SLOPE * js_max(0.0, self.apart(s, r.s) - r.w)))
    }

    fn radius_at(&self, rooms: &[Room], s: f64) -> f64 {
        js_min(self.radius(), self.size(rooms, s) / self.wide(self.edge_at(s)))
    }

    fn known(&self) -> Known {
        let found: Vec<SeamCorner> = (0..self.seam.n()).filter_map(|v| self.seam.corner_at(v).ok().flatten()).filter(|c| deg(c.omega) >= FAN_FROM_DEG).collect();
        Known { angles: self.angles(), bends: self.bends(&found), walks: self.walks(), found }
    }

    /// No room along the edges where the shells meet too flat, too nearly shut, or too flat for the radius.
    fn angles(&self) -> Vec<Room> {
        // (On a rim of one solid an edge that short is passed over: what the union before left there says nothing of the rim.)
        let counts = |k: &usize| !self.by_width() || self.seam.beyond(*k) || self.seam.lens[*k] >= APART_FT;
        let edges = (0..self.seam.n()).filter(|k| !(self.rounds(*k) && self.least(*k) <= self.radius())).filter(counts);
        edges.map(|k| Room { s: self.seam.starts[k] + self.seam.lens[k] / 2.0, q: 0.0, w: self.seam.lens[k] / 2.0, why: Why::Angle }).collect()
    }

    /// How much the seam turns at each corner towards side x of it, by the surface: a straight line less the angle x's faces
    /// fill there. Over 0 where the ways back from the seam run together.
    fn turns(&self, x: Side) -> Vec<f64> {
        let (u, m) = (self.seam.t.u, self.seam.t.m);
        let angle = |v: u32, i: u32| -> f64 {
            let mut to = m.tris[i as usize].v.into_iter().filter(|w| *w != v).map(|w| unit(&sub(&m.pos[w as usize], &m.pos[v as usize])));
            match (to.next(), to.next()) {
                (Some(a), Some(b)) => angle_of(dot(&a, &b)),
                _ => 0.0,
            }
        };
        let filled = |v: &u32| u.round(*v).iter().filter(|i| u.side_of[**i as usize] == x).fold(0.0, |s, i| s + angle(*v, *i));
        self.seam.ids.iter().map(|v| PI - filled(v)).collect()
    }

    /// The room where the seam turns. Two stations half a radius r apart with a turn of T between them have their trim points
    /// 2 tan(T / 2) setbacks nearer together, which may be TURN_SHARE of the half radius at most; T is taken over a third of
    /// r either way. So a curve leaves room for a strip a little narrower than the curve's own radius, and a sharp corner for
    /// none, whatever r is. A corner that gets a fan counts for nothing at the others: the ball turns about it.
    fn bends(&self, found: &[SeamCorner]) -> Vec<Room> {
        let (seam, n) = (self.seam, self.seam.n());
        let mut out = vec![];
        for x in SIDES {
            let mut turn = self.turns(x);
            if seam.beyond(n - 1) {
                // An open rim turns nowhere at its two ends.
                (turn[0], turn[n - 1]) = (0.0, 0.0);
            }
            let counted = |k: usize| if found.iter().any(|c| c.v == k) { 0.0 } else { turn[k] };
            for v in 0..n {
                if !(turn[v] > LEAST_TURN) {
                    continue;
                }
                let before = seam.before(v);
                let fits = |r: f64| -> bool {
                    let mut sum = turn[v];
                    for back in [false, true] {
                        let (mut k, mut far) = (v, 0.0);
                        for _ in 1..n {
                            far += if back { seam.lens[seam.before(k)] } else { seam.lens[k] };
                            if far > r / 3.0 {
                                break;
                            }
                            k = if back { seam.before(k) } else { (k + 1) % n };
                            sum += counted(k);
                        }
                    }
                    !(4.0 * tan(js_max(0.0, js_min(3.0, sum)) / 2.0) > TURN_SHARE * js_min(self.half(v), self.half(before)))
                };
                let least = js_min(self.least(v), self.least(before));
                let mut r = self.radius();
                while r >= least && !fits(r) {
                    r *= 0.7;
                }
                if r < self.radius() {
                    out.push(Room { s: seam.starts[v], q: if r < least { 0.0 } else { r * self.wide(v) }, w: 0.0, why: Why::Bend });
                }
            }
        }
        out
    }

    /// The room where the walk back from the seam stops before its setback: at places a quarter of the radius apart or less,
    /// and nearer and nearer to each corner where the seam crosses a hard edge of a shell.
    fn walks(&self) -> Vec<Room> {
        let (seam, r) = (self.seam, self.radius());
        let n = seam.n();
        let hard: Vec<bool> = (0..n).map(|v| self.hard_at(v)).collect();
        let mut out = vec![];
        for k in (0..n).filter(|k| self.rounds(*k)) {
            let Ok(e) = seam.edge(k) else { continue };
            let len = seam.lens[k];
            let m = js_max(1.0, js_min(64.0, (len / (r / 4.0)).ceil()));
            let mut places: Vec<f64> = (0..m as usize).map(|i| (len * (i as f64 + 0.5)) / m).collect();
            for (v, end) in [(k, false), ((k + 1) % n, true)] {
                let mut d = APART_FT;
                while hard[v] && d < len && d < 4.0 * r {
                    places.push(if end { len - d } else { d });
                    d *= 1.6;
                }
            }
            for at in places {
                for x in SIDES {
                    if let Some(setback) = self.stopped(&e, at / len, x) {
                        out.push(Room { s: seam.starts[k] + at, q: setback * self.half(k) * self.wide(k), w: 0.0, why: Why::Edge });
                    }
                }
            }
        }
        out
    }

    /// The setback there is room for on shell x at `f` of the way along seam edge e, where that is less than the edge's own.
    fn stopped(&self, e: &SeamEdge, f: f64, x: Side) -> Option<f64> {
        let t = self.seam.t;
        let sh = &t.u.own[x];
        let w = weights(self.seam, e, x, f);
        let from = t.point_of(&SurfacePoint { tri: e.tri[x], w });
        let far = match walk_on(&sh.mesh, &sh.around, &SurfacePoint { tri: *sh.local.get(&e.tri[x])?, w }, &e.d[x], e.setback) {
            Ok(WalkResult::WalkEnd { .. }) => return None,
            // The shell's own mesh is open along the seams alone: another stretch of one has its own trim line to make room for.
            Ok(WalkResult::WalkStop { stopped: WalkResultStopped::OpenEdge, where_ }) => distance(&from, &where_) / 2.0,
            Ok(WalkResult::WalkStop { where_, .. }) => distance(&from, &where_),
            Err(_) => 0.0,
        };
        Some(js_max(0.0, far - CLEAR_FT))
    }

    /// Whether a hard edge of either shell ends at a corner of the seam: one no walk crosses.
    fn hard_at(&self, v: usize) -> bool {
        let (t, id) = (self.seam.t, self.seam.ids[v]);
        let least = cos((SMOOTH_CREASE_DEG * PI) / 180.0);
        SIDES.iter().any(|x| {
            let sh = &t.u.own[*x];
            let hard = |w: u32| match sh.around.on(key_of(id, w)) {
                [a, b] => matches!((facing(&sh.mesh, *a), facing(&sh.mesh, *b)), (Some(p), Some(q)) if dot(&p, &q) < least),
                _ => false,
            };
            sh.around.round(id).iter().any(|i| sh.mesh.tris[*i as usize].v.iter().any(|w| *w != id && hard(*w)))
        })
    }

    /// Corner c's fan with the largest radius up to `most` that can be walked.
    fn fanned(&self, c: SeamCorner, most: f64, held: bool) -> Option<Fanned> {
        let mut r = most;
        while r >= self.least(c.v) {
            if let Ok(fan) = self.seam.with_radius(r, |s| s.fan(&c, c.v, false), |f| &mut f.stations) {
                return Some(Fanned { c, s: self.seam.starts[c.v], r, held: held || r < most, fan });
            }
            r *= 0.7;
        }
        None
    }

    /// The gaps of a seam, the fans that stand between them, and the room everywhere else.
    ///
    /// Round a corner with a fan nobody walks square to the seam from where the ball first touches the edge to where it
    /// leaves it, so what stops such a walk there is no matter, nor is the turn at the corner. A fan's reach goes with its
    /// radius, which goes by the room, so the two are worked out in turn until they agree. A fan with too little room, or
    /// one that reaches into a gap or its neighbor's, is given up, and what it covered counts again.
    fn plan(&self, known: &Known, spots: &[Room]) -> Plan {
        let firm: Vec<Room> = known.angles.iter().chain(spots).copied().collect();
        let mut fans: Vec<Fanned> = known.found.iter().filter_map(|c| self.fanned(*c, self.radius(), false)).collect();
        let mut tries = 6 * fans.len() + 8;
        loop {
            if tries == 0 {
                fans.clear();
            }
            tries = tries.saturating_sub(1);
            let covered = |r: &Room| {
                fans.iter().any(|f| {
                    // How far past the corner, the short way round.
                    let past = self.ring(r.s - f.s + self.seam.total / 2.0) - self.seam.total / 2.0;
                    if r.why == Why::Bend { past.abs() < 1e-9 } else { past > f.fan.enter - 1e-9 && past < f.fan.leave + 1e-9 }
                })
            };
            let held = fans.iter().filter(|f| f.held).map(|f| Room { s: f.s, q: f.r * self.wide(f.c.v), w: 0.0, why: Why::Edge });
            let rooms: Vec<Room> = firm.iter().copied().chain(held).chain(known.bends.iter().chain(&known.walks).copied().filter(|r| !covered(r))).collect();
            let gaps = self.gaps(&rooms);
            let mut next: Vec<Fanned> = vec![];
            let mut same = true;
            for f in fans {
                let r = self.radius_at(&rooms, f.s);
                let reach = js_max(js_max(f.fan.enter.abs(), f.fan.leave.abs()), APART_FT);
                let in_gap = gaps.iter().any(|g| self.apart(f.s, (g.lo + g.hi) / 2.0) <= (g.hi - g.lo) / 2.0 + reach);
                let into_last = next.last().is_some_and(|p: &Fanned| f.s + f.fan.enter - (p.s + p.fan.leave) < APART_FT);
                if r < self.least(f.c.v) || in_gap || into_last {
                    same = false;
                } else if r < 0.97 * f.r {
                    same = false;
                    next.extend(self.fanned(f.c, r, f.held));
                } else {
                    next.push(f);
                }
            }
            if let [first, .., last] = &next[..] {
                if first.s + self.seam.total + first.fan.enter - (last.s + last.fan.leave) < APART_FT {
                    next.pop();
                    same = false;
                }
            }
            fans = next;
            if same {
                return Plan { rooms, gaps, fans };
            }
        }
    }

    /// Where a seam stays as it is: round every room that is under the least, and between two of those too near each other
    /// for a strip. One that covers the whole seam runs from its first corner round to it.
    fn gaps(&self, rooms: &[Room]) -> Vec<Gap> {
        let total = self.seam.total;
        let mut all: Vec<Gap> = vec![];
        for r in rooms {
            let k = self.edge_at(r.s);
            let need = self.least(k) * self.wide(k);
            if r.q < need {
                // As far as the width is under the least; and far enough for the strips on both sides to end in it.
                let half = js_max(r.w + (need - r.q) / SLOPE, need + 2.0 * APART_FT);
                if 2.0 * half >= total {
                    return vec![Gap { lo: 0.0, hi: total, worst: *r }];
                }
                let lo = self.ring(r.s - half);
                all.push(Gap { lo, hi: lo + 2.0 * half, worst: *r });
            }
        }
        all.sort_by(|a, b| a.lo.total_cmp(&b.lo));
        let near = self.least_span();
        let mut out: Vec<Gap> = vec![];
        let onto = |g: &mut Gap, hi: f64, worst: Room| {
            g.hi = js_max(g.hi, hi);
            if worst.q < g.worst.q {
                g.worst = worst;
            }
        };
        for g in all {
            match out.last_mut() {
                Some(l) if g.lo <= l.hi + near => onto(l, g.hi, g.worst),
                _ => out.push(g),
            }
        }
        while out.len() > 1 && out[0].lo + total <= out[out.len() - 1].hi + near {
            let g = out.remove(0);
            if let Some(l) = out.last_mut() {
                onto(l, g.hi + total, g.worst);
            }
        }
        match &out[..] {
            [g] if g.hi - g.lo >= total - near => vec![Gap { lo: 0.0, hi: total, worst: g.worst }],
            _ => out,
        }
    }

    /// The stretches between the gaps; none where one gap is the whole seam.
    fn spans(&self, gaps: &[Gap]) -> Vec<Span> {
        let (long, total) = (self.long(), self.seam.total);
        // Into the gap at the ends of an open rim, as far as the rim goes.
        let ends = |g: &Gap| long < total && g.lo <= long && g.hi >= total;
        let room = |g: &Gap| (g.hi - g.lo) / 2.0 - APART_FT;
        let after = |i: usize| {
            let next = (i + 1) % gaps.len();
            let hi = gaps[next].lo + if next > i { 0.0 } else { self.seam.total };
            let from = if ends(&gaps[i]) { gaps[i].hi - total } else { room(&gaps[i]) };
            let to = if ends(&gaps[next]) { long - gaps[next].lo } else { room(&gaps[next]) };
            Span { lo: gaps[i].hi, hi, room: [from, to] }
        };
        (0..gaps.len()).map(after).filter(|s| s.hi - s.lo > APART_FT).collect()
    }

    /// Places from lo to hi, a step of half the radius there apart, at the `shares` of the way that so many steps are given.
    fn places(&self, rooms: &[Room], lo: f64, hi: f64, shares: impl Fn(f64) -> Vec<f64>) -> Vec<f64> {
        // How many steps there are up to each of a row of places close together.
        let mut along = vec![(lo, 0.0)];
        let (mut s, mut sum) = (lo, 0.0);
        while s < hi {
            let step = js_max(self.radius_at(rooms, s) / 2.0, APART_FT);
            let by = js_min(step / 4.0, hi - s);
            s = if by < step / 4.0 { hi } else { s + by };
            sum += by / step;
            along.push((s, sum));
        }
        let mut i = 1;
        let mut out = vec![];
        for share in shares(sum) {
            while i + 1 < along.len() && along[i].1 < share * sum {
                i += 1;
            }
            let Some(&[(s0, n0), (s1, n1)]) = along.get(i - 1..=i).and_then(|l| l.first_chunk::<2>()) else { break };
            out.push(s0 + (s1 - s0) * if n1 > n0 { js_max(0.0, js_min(1.0, (share * sum - n0) / (n1 - n0))) } else { 0.0 });
        }
        out
    }

    /// The stations along one stretch between two fans or the strip's ends, those at the stretch's own ends where `with` says
    /// so. One that can't be walked is left out: the trim line steps past its place.
    fn stretch(&self, rooms: &[Room], run: &Run, with: [bool; 2]) -> Vec<(f64, Walked)> {
        let places = self.places(rooms, run.lo, run.hi, |sum| {
            let n = js_max(1.0, (sum - 1e-9).ceil());
            (0..=n as usize).filter(|i| (*i > 0 || with[0]) && (*i < n as usize || with[1])).map(|i| i as f64 / n).collect()
        });
        places.into_iter().filter_map(|s| Some((s, self.station(rooms, run, s)?))).collect()
    }

    fn station(&self, rooms: &[Room], run: &Run, s: f64) -> Option<Walked> {
        let r = self.radius_at(rooms, s);
        if r < 0.999 * self.least(self.edge_at(s)) {
            return None;
        }
        self.seam.with_radius(r, |seam| seam.between(std::slice::from_ref(run), 0, true, s, f64::INFINITY), std::slice::from_mut).ok()
    }

    /// The strip of one stretch between two gaps, or the one that runs round where there are none: with its stations, and
    /// where each stands. None where too few of them can be walked.
    #[allow(clippy::type_complexity)]
    fn strip(&self, plan: &Plan, found: &[SeamCorner], span: Option<Span>) -> Option<(Placed, Vec<(f64, [Vec3; 3])>)> {
        let (seam, t) = (self.seam, self.seam.t);
        let (total, rooms) = (seam.total, &plan.rooms);
        let start = plan.fans.first().map_or(0.0, |f| f.s);
        let [lo, hi] = span.map_or([start, start + total], |s| [s.lo, s.hi]);
        // The fans in it, in order along the seam.
        let mut fans: Vec<(f64, &Fanned)> = plan.fans.iter().flat_map(|f| [(f.s, f), (f.s + total, f)]).filter(|(s, _)| *s < hi && (*s > lo || (span.is_none() && *s == lo))).collect();
        fans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out: Vec<(f64, Walked)> = vec![];
        if span.is_none() && fans.is_empty() {
            // A ring with no fan: each station half a step from the next.
            let run = Run { from: lo, to: hi, lo, hi, first: 0, last: seam.n() - 1 };
            let places = self.places(rooms, lo, hi, |sum| {
                let n = js_max(super::MIN_STATIONS as f64, sum.ceil());
                (0..n as usize).map(|i| (i as f64 + 0.5) / n).collect()
            });
            out.extend(places.into_iter().filter_map(|s| Some((s, self.station(rooms, &run, s)?))));
        } else {
            for i in 0..=fans.len() {
                let (before, after) = (i.checked_sub(1).map(|b| fans[b]), fans.get(i).copied());
                // Round a ring the first stretch is the one after the last fan.
                if before.is_some() || span.is_some() {
                    let (from, first_lo, first) = before.map_or((lo, lo, 0), |(s, f)| (s, s + f.fan.leave, f.c.v));
                    let next = if span.is_none() && after.is_none() { fans.first().map(|(s, f)| (s + total, *f)) } else { after };
                    let (to, last_hi, last) = next.map_or((hi, hi, 0), |(s, f)| (s, s + f.fan.enter, seam.before(f.c.v)));
                    let run = Run { from, to, lo: first_lo, hi: last_hi, first, last };
                    out.extend(self.stretch(rooms, &run, [before.is_none(), next.is_none()]));
                }
                if let Some((s, f)) = after {
                    out.extend(f.fan.stations.iter().map(|w| (s, *w)));
                }
            }
        }
        let mut kept: Vec<(f64, Walked)> = vec![];
        for (s, mut w) in out {
            if !kept.last().is_some_and(|l| t.meet(&l.1, &mut w)) {
                kept.push((s, w));
            }
        }
        while span.is_none() && kept.len() > 1 {
            let last = kept[kept.len() - 1].1;
            if !t.meet(&last, &mut kept[0].1) {
                break;
            }
            kept.pop();
        }
        if kept.len() < if span.is_some() { 2 } else { 4 } {
            return None;
        }

        // ---- where it ends on the seam, and the seam's corners it rounds
        let (mut ends, mut inside) = (None, seam.ids.to_vec());
        if let Some(sp) = span {
            let (first, last) = (&kept[0], &kept[kept.len() - 1]);
            let from = self.end(first, -1.0, first.0 - sp.lo + sp.room[0]);
            let to = self.end(last, 1.0, sp.hi - last.0 + sp.room[1]);
            let between = |s: f64| s > from + 1e-6 && s < to - 1e-6;
            inside = (0..seam.n()).filter(|v| between(seam.starts[*v]) || between(seam.starts[*v] + total)).map(|v| seam.ids[v]).collect();
            let ((a, pa), (b, pb)) = (self.on_seam(from)?, self.on_seam(to)?);
            ends = Some([t.add_point(a, pa, 0.0), t.add_point(b, pb, 0.0)]);
        }

        // The corners it goes round at the whole radius, for the note on those cut square.
        let within = |s: f64| span.is_none_or(|x| (s > x.lo && s < x.hi) || (s + total > x.lo && s + total < x.hi));
        let mut corners = vec![];
        for c in found.iter().filter(|c| within(seam.starts[c.v]) && self.radius_at(rooms, seam.starts[c.v]) >= 0.999 * self.radius()) {
            corners.push(seam.path_of(c, plan.fans.iter().any(|f| f.c.v == c.v)).ok()?);
        }
        let stands = kept.iter().map(|(s, w)| (*s, [t.point(w.trim[0]), t.point(w.trim[1]), self.point(*s)])).collect();
        Some((Placed { stations: kept.into_iter().map(|x| x.1).collect(), corners, inside, tapered: true, ends }, stands))
    }

    /// Where on the seam a strip ends beyond its last station, `way` along it (-1 back, 1 on) and at most `room` from it. As
    /// far as that station is set back, or nearer, so that the lines to its end pass no corner of the seam within ROUTE_FT:
    /// the imprint would take them through it.
    fn end(&self, station: &(f64, Walked), way: f64, room: f64) -> f64 {
        let s = station.0;
        let back = js_max(LEAST_SETBACK_FT, self.seam.t.points.borrow()[station.1.trim[0]].setback);
        let most = js_min(back, room);
        let mut corners: Vec<f64> = self.seam.starts.iter().map(|c| self.ring(way * (c - s))).filter(|d| *d > 1e-9 && *d < room + APART_FT).collect();
        corners.sort_by(|a, b| b.total_cmp(a));
        let clear = |d: &f64| {
            corners.iter().all(|c| {
                let x = d - c;
                if x.abs() <= 1e-9 { true } else if x > 0.0 { x * back >= APART_FT * (d * d + back * back).sqrt() } else { -x >= 3.0 * SNAP_FT }
            })
        };
        let at_corners = corners.iter().copied().filter(|d| *d >= ROUTE_FT && *d <= room);
        let nearer = (1..=12).map(|i| most * (1.0 - 0.05 * f64::from(i)));
        s + way * std::iter::once(most).chain(at_corners).chain(nearer).find(clear).unwrap_or(most)
    }

    /// Adds what came of this seam to `told`: `rounded` are the stretches with a strip.
    fn tell(&self, plan: &Plan, rounded: &[[f64; 2]], told: &mut Told) {
        let total = self.seam.total;
        if self.by_width() {
            told.crisp.extend(self.crisp(rounded));
        }
        for g in &plan.gaps {
            let long = g.hi - g.lo > js_max(2.0, self.radius()) && g.hi - g.lo < total;
            told.gaps.push(if long { (self.point(g.lo), Some(self.point(g.hi)), g.worst.why) } else { (self.point(g.worst.s), None, g.worst.why) });
        }
        // Narrower than asked for by itself, and not on its way to a gap.
        for r in &plan.rooms {
            let k = self.edge_at(r.s);
            let here = self.radius_at(&plan.rooms, r.s);
            let taper = (self.radius() * self.wide(k)) / SLOPE;
            let by_itself = here * self.wide(k) >= r.q - 1e-9 && plan.gaps.iter().all(|g| self.apart(r.s, (g.lo + g.hi) / 2.0) > (g.hi - g.lo) / 2.0 + taper);
            if here < 0.95 * self.radius() && by_itself && told.least.is_none_or(|l| here < l.0) {
                told.least = Some((here, self.point(r.s)));
            }
        }
        let n = js_max(64.0, js_min(4096.0, (total / (self.radius() / 8.0)).ceil()));
        let each = total / n;
        for i in 0..n as usize {
            let s = (i as f64 + 0.5) * each;
            if rounded.iter().any(|[lo, hi]| (s >= *lo && s <= *hi) || (s + total >= *lo && s + total <= *hi)) {
                told.rounded += each;
                told.full += if self.radius_at(&plan.rooms, s) >= 0.99 * self.radius() { each } else { 0.0 };
            }
        }
        told.length += self.long();
        told.seams += usize::from(!rounded.is_empty());
    }

    /// The stretches of a rim between its strips, each by its middle and its length. An open rim is crisp just before its end
    /// by itself, over the width there at most.
    fn crisp(&self, rounded: &[[f64; 2]]) -> Vec<(Vec3, f64)> {
        let (long, total) = (self.long(), self.seam.total);
        let mut strips: Vec<[f64; 2]> = rounded.iter().map(|[lo, hi]| { let from = self.ring(*lo); [from, from + hi - lo] }).collect();
        strips.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let Some(first) = strips.first().copied() else { return vec![(self.point(long / 2.0), long)] };
        let mut out = vec![];
        let mut at = if long < total { 0.0 } else { strips[strips.len() - 1][1] - total };
        let mut add = |lo: f64, hi: f64, end: bool| {
            if hi - lo > if end { self.radius() } else { 1e-6 } {
                out.push((self.point((lo + hi) / 2.0), hi - lo));
            }
        };
        for [lo, hi] in &strips {
            add(at, *lo, long < total && *lo == first[0]);
            at = *hi;
        }
        if long < total {
            add(at, long, true);
        }
        out
    }
}

/// The weights of the point `f` of the way along seam edge e in shell x's triangle on it.
fn weights(seam: &Seam<'_, '_>, e: &SeamEdge, x: Side, f: f64) -> Vec3 {
    seam.t.m.tris[e.tri[x] as usize].v.map(|v| if v == e.e0 { 1.0 - f } else if v == e.e1 { f } else { 0.0 })
}

impl Seam<'_, '_> {
    /// What `make` places on this seam with the radius r in place of the trim's own; `of` names its stations, whose points
    /// are added to the trim's.
    fn with_radius<T>(&self, r: f64, make: impl Fn(&Seam<'_, '_>) -> Result<T, Stop>, of: impl Fn(&mut T) -> &mut [Walked]) -> Result<T, Stop> {
        let t = self.t;
        let own = Trim { u: t.u, m: t.m, radius: r, what: t.what, builds: None, placement: Placement::Corners, squared: t.squared, thin: t.thin, points: RefCell::new(vec![]) };
        let mut made = make(&Seam::of(&own, self.ids))?;
        let mut points = t.points.borrow_mut();
        let from = points.len();
        for w in of(&mut made) {
            w.trim = w.trim.map(|i| i + from);
        }
        points.extend(own.points.into_inner());
        Ok(made)
    }
}
