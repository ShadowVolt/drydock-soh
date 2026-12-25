// SPDX-License-Identifier: MIT
//! The wrap projection: a skin that runs along an axis mapped round it, by the length of its sections, so the texture
//! runs on over the whole of it with one seam. A whole part's skin, its ends and what can't be wrapped are told apart here.

// A comparison is written as the original has it: a NaN goes where it went.
#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::needless_range_loop)]

use crate::js::jsmath::{atan2, cos, hypot2, sin};
use crate::js::jsnum::{js_max, js_min, js_round, parse_js_number, to_fixed, to_js_string};
use crate::js::jsstr::cmp_typed_f64;
use crate::js::map::{JsMap, JsSet};
use crate::planned::Makers;
use crate::texture::charts::{pos_key, wrap_pi, wrap_tau, ChartFace, Edge, Neighbor, TAU};
use crate::texture::mesh2d::{constrain, half_cots, least_squares, local_at, quality, weld, Constraint, Local, Quality, Term};
use crate::texture::tjoin::{t_joins, TJoin, T_OFF_LINE_FT};
use crate::vec3::{cross, distance, dot, length, scale, sub, unit_recip_or_zero as unit, Vec2, Vec3};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::f64::consts::{FRAC_PI_2, PI};
use std::rc::Rc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// `+x.toFixed(digits)` as text: no more digits than it needs.
fn short(x: f64, digits: u32) -> String {
    to_js_string(parse_js_number(&to_fixed(x, digits)))
}

fn ft(x: f64) -> String {
    format!("{} ft", short(x, 1))
}

named! {
    /// Length along the texture: along the axis; along the surface (its mean slope at each place: a cone's side); or
    /// along the surface and as dense as the texture is across there, so the pattern keeps its shape as a section shrinks.
    pub enum SkinOptionsAlong {
        Axis = "axis",
        Surface = "surface",
        Shape = "shape",
    }
}

/// How a skin is wrapped.
#[derive(Clone, Copy)]
pub struct SkinOptions<'a> {
    pub tile_ft: f64,
    /// The repeats round a closed section: by default the whole number, at least 1, nearest its mean length over tile_ft.
    pub repeats: Option<f64>,
    /// Which way from the axis the seam lies.
    pub seam: Vec3,
    pub along: SkinOptionsAlong,
    /// T-junctions the texture is to run on across, among the faces (by item).
    pub joins: &'a [&'a TJoin],
    /// The closed skin these faces, an open piece of it, take their place, rate and length along from.
    pub main: Option<&'a Skin>,
}

/// A wrapped skin.
pub struct Skin {
    pub uvs: JsMap<usize, Vec<[Vec2; 3]>>,
    pub q: Quality,
    /// Repeats round, when the section is closed; an open one keeps true scale.
    pub repeats: Option<f64>,
    /// The shortest and longest section, in feet.
    pub perimeter: [f64; 2],
    /// The edges (by key) the seam shows on: none when repeats is a whole number.
    pub seams: Vec<String>,
    /// What an open piece of this skin, joined to it by no edge, is placed by.
    pub place: Place,
}

/// A skin's sections and its corners' turns: its middle, rate round and length along at each place along the axis, and
/// its u at an angle there. (An open piece placed by another skin has its own here, which nobody asks for.)
pub struct Place {
    pub lo: f64,
    pub hi: f64,
    pub sense: f64,
    pub turn_rate: f64,
    /// The slices that are whole sections.
    whole: Vec<Slice>,
    /// Holes in the section count as part of its round.
    holes: bool,
    repeats: Option<f64>,
    tile_ft: f64,
    along: SkinOptionsAlong,
    tris: Vec<[usize; 3]>,
    /// Each corner's place along the axis and across it, and its turn about the middle there.
    t: Vec<f64>,
    x: Vec<f64>,
    y: Vec<f64>,
    theta: Vec<f64>,
    /// Each corner's u less the turn's share of it, before `shift`.
    fix: Vec<f64>,
    shift: f64,
}

/// The section's length and middle at a place along the axis.
#[derive(Clone, Copy)]
pub struct PlaceAt {
    pub length: f64,
    pub x: f64,
    pub y: f64,
}

/// Why a skin can't be wrapped, when it is only for some faces: it could be without them.
#[derive(Clone)]
pub struct Refusal {
    pub why: String,
    pub faces: Vec<usize>,
}

pub enum WrapSkinResult {
    Skin(Box<Skin>),
    Refusal(Refusal),
    Text(String),
}

/// A slice across the axis: its place, its length, the straight lengths across its holes (a doorway's), its middle
/// (holes bridged), how far round the middle it goes, the surface's length per length of axis there, and why it isn't
/// one section (None when it is).
#[derive(Clone)]
struct Slice {
    t: f64,
    length: f64,
    bridge: f64,
    x: f64,
    y: f64,
    turn: f64,
    slant: f64,
    bad: Option<String>,
}

/// Slices tried at most; a skin of more stations is sampled evenly.
const MAX_INTERVALS: usize = 160;
/// A corner turned this little past the seam, in radians, lies on it.
const ON_SEAM: f64 = 1e-6;
/// A direction, in radians from the seam's, that nothing is built along.
#[allow(clippy::approx_constant)]
const HALF_TURN_LINE: f64 = 0.7071;
/// How far inside an interval between stations its two slices lie.
const INSET: f64 = 0.01;

/// The slice of `whole` at `t`, between the two round it (or on past the first or last interval's); `holes`: bridged.
fn section_at(whole: &[Slice], holes: bool, t: f64) -> PlaceAt {
    let (mut i, mut j) = (0, whole.len() - 1);
    while j - i > 1 {
        let m = (i + j) >> 1;
        if whole[m].t <= t {
            i = m;
        } else {
            j = m;
        }
    }
    let (a, b) = (&whole[i], &whole[j]);
    let f = if b.t > a.t { js_max(-0.02, js_min(1.02, (t - a.t) / (b.t - a.t))) } else { 0.0 };
    let mix = |u: f64, v: f64| u + (v - u) * f;
    let long = |s: &Slice| s.length + if holes { s.bridge } else { 0.0 };
    let (la, lb) = (long(a), long(b));
    PlaceAt { length: js_max(mix(la, lb), 1e-3 * js_max(la, lb)), x: mix(a.x, b.x), y: mix(a.y, b.y) }
}

impl Place {
    pub fn at(&self, t: f64) -> PlaceAt {
        section_at(&self.whole, self.holes, t)
    }

    pub fn rate(&self, t: f64) -> f64 {
        self.repeats.map_or_else(|| 1.0 / self.tile_ft, |r| r / self.at(t).length)
    }

    /// Length along: the axis' own, or the surface's.
    pub fn v_at(&self, t: f64) -> f64 {
        if self.along == SkinOptionsAlong::Axis {
            return t;
        }
        let whole = &self.whole;
        let mut v = self.lo;
        for (k, s) in whole.iter().enumerate() {
            let a0 = if k == 0 { self.lo } else { (whole[k - 1].t + s.t) / 2.0 };
            let a1 = if k == whole.len() - 1 { self.hi } else { (s.t + whole[k + 1].t) / 2.0 };
            if t <= a0 {
                break;
            }
            let dense = match self.repeats {
                Some(r) if self.along == SkinOptionsAlong::Shape => (r * self.tile_ft) / js_max(s.length + if self.holes { s.bridge } else { 0.0 }, 1e-6),
                _ => 1.0,
            };
            v += (js_min(t, a1) - a0) * s.slant * dense;
        }
        v
    }

    /// u less the turn's share of it, at turn `th` about the middle at `t0`: the skin's own there, or between the nearest of it.
    pub fn fix_at(&self, t0: f64, th: f64) -> Option<f64> {
        let Place { t: big_t, x: big_x, y: big_y, theta, fix, turn_rate, shift, .. } = self;
        let span = self.hi - self.lo;
        let t = js_max(self.lo + 1e-6 * span, js_min(self.hi - 1e-6 * span, t0));
        let c0 = self.at(t);
        let (mut below, mut above, mut fb, mut fa) = (f64::INFINITY, f64::INFINITY, 0.0, 0.0);
        let mut within = None;
        for v in &self.tris {
            let mut hit = [(0.0, 0.0); 3];
            let mut n = 0;
            for c in 0..3 {
                let (i, j) = (v[c], v[(c + 1) % 3]);
                if (big_t[i] <= t) == (big_t[j] <= t) {
                    continue;
                }
                let f = (t - big_t[i]) / (big_t[j] - big_t[i]);
                let (x, y) = (big_x[i] + f * (big_x[j] - big_x[i]) - c0.x, big_y[i] + f * (big_y[j] - big_y[i]) - c0.y);
                // The correction on the edge, from u being linear along it.
                let h = atan2(y, x);
                let du = turn_rate * wrap_pi(theta[j] - theta[i]) + fix[j] - fix[i];
                hit[n] = (h, fix[i] + f * du - turn_rate * wrap_pi(h - theta[i]));
                n += 1;
            }
            if n != 2 {
                continue;
            }
            let (p, q) = (hit[0], hit[1]);
            let (span2, d) = (wrap_pi(q.0 - p.0), wrap_pi(th - p.0));
            if span2 != 0.0 && d / span2 >= 0.0 && d / span2 <= 1.0 {
                within = Some(p.1 + ((q.1 - p.1) * d) / span2);
            }
            for e in [p, q] {
                let (b, a2) = (wrap_tau(th - e.0), wrap_tau(e.0 - th));
                if b < below {
                    below = b;
                    fb = e.1;
                }
                if a2 < above {
                    above = a2;
                    fa = e.1;
                }
            }
        }
        if let Some(w) = within {
            return Some(w - shift);
        }
        if !below.is_finite() {
            return None;
        }
        Some((if below + above > 0.0 { (fb * above + fa * below) / (below + above) } else { fb }) - shift)
    }
}

/// A triangle of a skin: its welded corners, its own plane, and which member it is of.
struct Tri {
    v: [usize; 3],
    l: Local,
    m: usize,
}

/// A skin's corners along the axis and across it, and its triangles.
struct Across<'a> {
    a: Vec3,
    r0: Vec3,
    r1: Vec3,
    t: Vec<f64>,
    x: Vec<f64>,
    y: Vec<f64>,
    tris: &'a [Tri],
    joined: bool,
}

/// A piece of a slice: the mesh edges it ends on, and its two ends across the axis.
#[derive(Clone, Copy)]
struct Seg {
    e0: usize,
    e1: usize,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

fn slice_at(s: &Across, t: f64) -> Slice {
    let n = s.t.len();
    let mut segs: Vec<Seg> = Vec::new();
    let (mut big_l, mut mx, mut my, mut sl) = (0.0, 0.0, 0.0, 0.0);
    for tr in s.tris {
        let mut hit = [(0, 0.0, 0.0); 3];
        let mut hits = 0;
        for c in 0..3 {
            let (i, j) = (tr.v[c], tr.v[(c + 1) % 3]);
            if (s.t[i] <= t) == (s.t[j] <= t) {
                continue;
            }
            let f = (t - s.t[i]) / (s.t[j] - s.t[i]);
            hit[hits] = (i.min(j) * n + i.max(j), s.x[i] + f * (s.x[j] - s.x[i]), s.y[i] + f * (s.y[j] - s.y[i]));
            hits += 1;
        }
        if hits != 2 {
            continue;
        }
        let (mut p, mut q) = (hit[0], hit[1]);
        // Directed round the section, as u runs.
        let dir = cross(&s.a, &tr.l.n);
        if (q.1 - p.1) * dot(&dir, &s.r0) + (q.2 - p.2) * dot(&dir, &s.r1) < 0.0 {
            (p, q) = (q, p);
        }
        let l = hypot2(q.1 - p.1, q.2 - p.2);
        big_l += l;
        sl += l / js_max(1e-3, length(&dir));
        mx += (l * (p.1 + q.1)) / 2.0;
        my += (l * (p.2 + q.2)) / 2.0;
        segs.push(Seg { e0: p.0, e1: q.0, x0: p.1, y0: p.2, x1: q.1, y1: q.2 });
    }
    if !(big_l > 0.0) {
        return Slice { t, length: 0.0, bridge: 0.0, x: 0.0, y: 0.0, turn: 0.0, slant: 1.0, bad: None };
    }
    let (mut x, mut y) = (mx / big_l, my / big_l);
    if s.joined {
        // Across a T-junction its two sides end on different edges, at one place.
        let mut n1: HashMap<usize, u32> = HashMap::new();
        for e in segs.iter().flat_map(|g| [g.e0, g.e1]) {
            *n1.entry(e).or_default() += 1;
        }
        let mut loose: Vec<(usize, f64, f64)> = Vec::new();
        for g in &segs {
            if n1[&g.e0] == 1 {
                loose.push((g.e0, g.x0, g.y0));
            }
            if n1[&g.e1] == 1 {
                loose.push((g.e1, g.x1, g.y1));
            }
        }
        let mut alias: HashMap<usize, usize> = HashMap::new();
        for (k, p) in loose.iter().enumerate() {
            if alias.contains_key(&p.0) {
                continue;
            }
            let Some(q) = loose[k + 1..].iter().find(|r| !alias.contains_key(&r.0) && hypot2(r.1 - p.1, r.2 - p.2) < 2.0 * T_OFF_LINE_FT) else { continue };
            alias.insert(q.0, p.0);
            alias.insert(p.0, p.0);
        }
        for g in &mut segs {
            g.e0 = alias.get(&g.e0).copied().unwrap_or(g.e0);
            g.e1 = alias.get(&g.e1).copied().unwrap_or(g.e1);
        }
    }
    // Its pieces: segments joined at the mesh edges they end on; each piece's turn about the middle.
    fn find(up: &mut [usize], mut i: usize) -> usize {
        while up[i] != i {
            up[i] = up[up[i]];
            i = up[i];
        }
        i
    }
    let mut up: Vec<usize> = (0..segs.len()).collect();
    // For each mesh edge, the first segment that ends on it and how many do.
    let mut ends: HashMap<usize, (usize, u32)> = HashMap::new();
    for (k, g) in segs.iter().enumerate() {
        for e in [g.e0, g.e1] {
            if let Some(l) = ends.get_mut(&e) {
                let (a, b) = (find(&mut up, k), find(&mut up, l.0));
                up[a] = b;
                l.1 += 1;
            } else {
                ends.insert(e, (k, 1));
            }
        }
    }
    // Holes bridged: the pieces that run between two ends, in order round the middle, each joined to the next.
    #[derive(Default)]
    struct Open {
        from: Option<Seg>,
        to: Option<Seg>,
        n: u32,
    }
    let roots: Vec<usize> = (0..segs.len()).map(|k| find(&mut up, k)).collect();
    let mut open: JsMap<usize, Open> = JsMap::new();
    for (g, r) in segs.iter().zip(&roots) {
        let p = open.get_or_set(*r, Open::default);
        if ends[&g.e0].1 == 1 {
            p.from = Some(*g);
            p.n += 1;
        }
        if ends[&g.e1].1 == 1 {
            p.to = Some(*g);
            p.n += 1;
        }
    }
    let mut runs: Vec<(f64, Seg, Seg)> = open.values().filter(|p| p.n == 2).filter_map(|p| p.from.zip(p.to)).map(|(f, t)| (atan2(f.y0 - y, f.x0 - x), f, t)).collect();
    runs.sort_by(|p, q| p.0.partial_cmp(&q.0).unwrap_or(Ordering::Equal));
    let mut bridge = 0.0;
    for (k, (_, _, to)) in runs.iter().enumerate() {
        let from = &runs[(k + 1) % runs.len()].1;
        let l = hypot2(from.x0 - to.x1, from.y0 - to.y1);
        bridge += l;
        mx += (l * (to.x1 + from.x0)) / 2.0;
        my += (l * (to.y1 + from.y0)) / 2.0;
    }
    x = mx / (big_l + bridge);
    y = my / (big_l + bridge);
    struct Piece {
        turn: f64,
        length: f64,
        closed: bool,
    }
    let mut piece: JsMap<usize, Piece> = JsMap::new();
    for (g, r) in segs.iter().zip(&roots) {
        let p = piece.get_or_set(*r, || Piece { turn: 0.0, length: 0.0, closed: true });
        let (ax, ay, bx, by) = (g.x0 - x, g.y0 - y, g.x1 - x, g.y1 - y);
        p.turn += atan2(ax * by - ay * bx, ax * bx + ay * by);
        p.length += hypot2(g.x1 - g.x0, g.y1 - g.y0);
        if ends[&g.e0].1 < 2 || ends[&g.e1].1 < 2 {
            p.closed = false;
        }
    }
    let all: Vec<&Piece> = piece.values().filter(|p| p.length > 0.01 * big_l).collect();
    let place = || format!("at {} along the axis", ft(t));
    let loops: Vec<&&Piece> = all.iter().filter(|p| p.closed).collect();
    let turn = all.iter().fold(0.0, |s, p| s + p.turn.abs());
    let bad = if loops.len() > 1 {
        Some(format!("it branches, or is a tube within a tube: {} its section is {} separate rings", place(), loops.len()))
    } else if loops.len() == 1 && (loops[0].turn.abs() - TAU).abs() > 0.1 {
        Some(format!("{} its section doesn't run once round its own middle", place()))
    } else if turn > TAU + 0.3 {
        Some(format!("{} its section overlaps itself", place()))
    } else {
        None
    };
    Slice { t, length: big_l, bridge, x, y, turn, slant: sl / big_l, bad }
}

/// `members` (joined faces that run along `axis`) mapped round it, or why they can't be: the sections must each be one
/// ring (or one arc) about its middle, all the way along.
pub fn wrap_skin(items: &[ChartFace], members: &[usize], axis: &Vec3, o: &SkinOptions) -> WrapSkinResult {
    let no = |why: &str| WrapSkinResult::Text(why.to_owned());
    let a = unit(axis);
    // The plane across, with its first direction toward the seam.
    let r0 = unit(&sub(&o.seam, &scale(&a, dot(&o.seam, &a))));
    if !(length(&r0) > 0.5) {
        return no("the seam direction runs along the axis");
    }
    let r1 = cross(&a, &r0);
    let w = weld(items, members, None);
    let (ids, pos) = (&w.ids, &w.pos);
    let n = pos.len();
    let mut tris: Vec<Tri> = Vec::new();
    for (m, &i) in members.iter().enumerate() {
        for (t, &v) in items[i].tris().zip(&ids[m]) {
            if v[0] == v[1] || v[1] == v[2] || v[0] == v[2] {
                continue;
            }
            if let Some(l) = local_at(t, &items[i].g.normal) {
                tris.push(Tri { v, l, m });
            }
        }
    }
    if tris.is_empty() {
        return no("it has no area");
    }
    let along_of = |d: &Vec3| -> Vec<f64> { pos.iter().map(|p| dot(p, d)).collect() };
    let s = Across { a, r0, r1, t: along_of(&a), x: along_of(&r0), y: along_of(&r1), tris: &tris, joined: !o.joins.is_empty() };
    let (big_t, big_x, big_y) = (&s.t, &s.x, &s.y);

    // ---- the sections
    let [lo, hi] = min_max(big_t.iter().copied());
    let span = hi - lo;
    if !(span > 0.0) {
        return no("it has no length along the axis");
    }
    let mut sorted = big_t.clone();
    sorted.sort_by(|a, b| cmp_typed_f64(*a, *b));
    let mut stations: Vec<f64> = Vec::new();
    for t in sorted {
        if stations.last().is_none_or(|l| t - l > 1e-4 * span) {
            stations.push(t);
        }
    }
    let mut ivs: Vec<[f64; 2]> = stations.windows(2).map(|w| [w[0], w[1]]).collect();
    if ivs.len() > MAX_INTERVALS {
        let at = |k: usize| lo + (span * k as f64) / MAX_INTERVALS as f64;
        ivs = (0..MAX_INTERVALS).map(|k| [at(k), at(k + 1)]).collect();
    }
    if ivs.is_empty() {
        return no("it has no length along the axis");
    }
    let mut slices: Vec<Slice> = ivs.iter().flat_map(|[p, q]| [INSET, 1.0 - INSET].map(|f| p + f * (q - p))).map(|t| slice_at(&s, t)).collect();
    if let Some(why) = slices.iter_mut().find_map(|s| s.bad.take()) {
        return WrapSkinResult::Text(why);
    }
    // A slice through a mitred end is only part of a section: the nearest whole one stands for it.
    let most = slices.iter().fold(f64::NEG_INFINITY, |m, s| js_max(m, s.turn));
    let whole: Vec<Slice> = slices.into_iter().filter(|s| s.turn >= 0.75 * most).collect();
    if whole.is_empty() {
        return no("it has no length along the axis");
    }
    // The line through the sections' middles: how much of it runs more than 45 degrees off the axis.
    let (mut line, mut off) = (0.0, 0.0);
    for w in whole.windows(2) {
        let (d, dt) = (hypot2(w[1].x - w[0].x, w[1].y - w[0].y), w[1].t - w[0].t);
        line += hypot2(d, dt);
        if d > dt * (1.0 + 1e-3) {
            off += hypot2(d, dt);
        }
    }
    if off > MAX_LOST * line {
        return no("its middle turns more than 45 degrees away from the axis");
    }
    let from_main = o.main.map(|m| &m.place);
    let at_with = |t: f64, holes: bool| from_main.map_or_else(|| section_at(&whole, holes, t), |m| m.at(t));

    // ---- the turn of every corner about the sections' middles
    let mut theta = vec![0.0; n];
    let mut on_axis = vec![false; n];
    for i in 0..n {
        let c = at_with(big_t[i], false);
        let (x, y) = (big_x[i] - c.x, big_y[i] - c.y);
        on_axis[i] = hypot2(x, y) < 1e-6 * js_max(c.length, 1e-3);
        theta[i] = atan2(y, x);
    }
    // The turn from corner i to j. Half a turn exactly (an edge through the middle: a flat panel's own section) is as
    // much the one way as the other: taken by which side of a line no design's faces lie on the first is, so that
    // rounding doesn't send one corner of the panel one way and the next the other, round the axis.
    let turn_to = |i: usize, j: usize| -> f64 {
        let d = wrap_pi(theta[j] - theta[i]);
        if d.abs() < PI - ON_SEAM {
            d
        } else if wrap_tau(theta[i] - HALF_TURN_LINE) < PI {
            PI
        } else {
            -PI
        }
    };
    let mut amiss: JsSet<usize> = JsSet::new();
    for t in &tris {
        let mut s = 0.0;
        for c in 0..3 {
            s += turn_to(t.v[c], t.v[(c + 1) % 3]);
        }
        if s.abs() > 1.0 || t.v.iter().any(|c| on_axis[*c]) {
            amiss.add(members[t.m]);
        }
    }
    if !amiss.is_empty() {
        let why = "its skin crosses the middle of its section: it bends away from the axis, closes over it, or comes to a point".to_owned();
        return WrapSkinResult::Refusal(Refusal { why, faces: amiss.iter().copied().collect() });
    }
    // Closed round the axis: some walk along edges comes back a whole turn on.
    let mut nb: Vec<Vec<usize>> = vec![Vec::new(); n];
    for t in &tris {
        for c in 0..3 {
            let (i, j) = (t.v[c], t.v[(c + 1) % 3]);
            nb[i].push(j);
            nb[j].push(i);
        }
    }
    // Corners held by T-junctions: each stretch's ends are at the same place on both sides.
    let mut ties: Vec<Constraint> = Vec::new();
    if s.joined {
        let member: HashMap<usize, usize> = members.iter().enumerate().map(|(m, i)| (*i, m)).collect();
        let id_at = |m: usize, p: &Vec3| -> usize {
            let key = pos_key(p);
            let of = items[members[m]].keys.iter().zip(&ids[m]).find_map(|(ks, v)| ks.iter().position(|k| *k == key).map(|c| v[c]));
            of.unwrap_or(0)
        };
        let side = |m: usize, e: &Edge, f: f64| -> Vec<(usize, f64)> {
            let (p, q) = (id_at(m, &e.a), id_at(m, &e.b));
            let l = distance(&e.b, &e.a);
            if f * l < T_OFF_LINE_FT {
                vec![(p, 1.0)]
            } else if (1.0 - f) * l < T_OFF_LINE_FT {
                vec![(q, 1.0)]
            } else {
                vec![(p, 1.0 - f), (q, f)]
            }
        };
        for j in o.joins {
            let (Some(&mi), Some(&mj)) = (member.get(&j.i), member.get(&j.j)) else { continue };
            for e in &j.ends {
                let (p, q) = (side(mi, &j.ei, e.i), side(mj, &j.ej, e.j));
                let (one, two, edge) = if p.len() == 1 { (p, q, &j.ej) } else { (q, p, &j.ei) };
                if one.len() != 1 || (two.len() == 1 && two[0].0 == one[0].0) {
                    continue;
                }
                let c = one[0].0;
                for (k, _) in &two {
                    nb[c].push(*k);
                    nb[*k].push(c);
                }
                // u there is the turn's share and the correction: the turn's, from `c`.
                let d = two.iter().fold(0.0, |s, (k, w)| s + w * turn_to(c, *k));
                let off = if two.len() > 1 { T_OFF_LINE_FT / distance(&edge.b, &edge.a) } else { 0.0 };
                ties.push(Constraint { c, of: two, d, off });
            }
        }
    }
    let mut lift = vec![f64::NAN; n];
    let mut pins: Vec<usize> = Vec::new();
    let mut closed = false;
    let mut queue: Vec<usize> = Vec::new();
    for t0 in &tris {
        let s = t0.v[0];
        if !lift[s].is_nan() {
            continue;
        }
        lift[s] = theta[s];
        pins.push(s);
        queue.clear();
        queue.push(s);
        let mut k = 0;
        while k < queue.len() {
            let i = queue[k];
            k += 1;
            for &j in &nb[i] {
                let at2 = lift[i] + turn_to(i, j);
                if lift[j].is_nan() {
                    lift[j] = at2;
                    queue.push(j);
                } else if (at2 - lift[j]).abs() > 1.0 {
                    closed = true;
                }
            }
        }
    }

    // A closed skin's section is its whole round, holes and all; an open one's is its arc.
    let at = |t: f64| at_with(t, closed);
    let main = from_main.filter(|_| !closed);

    // ---- how fast u should grow, and the solve
    let (mut w_t, mut w_l, mut p_min, mut p_max) = (0.0, 0.0, f64::INFINITY, 0.0);
    for [p, q] in &ivs {
        let (a, b) = (at(p + INSET * (q - p)), at(q - INSET * (q - p)));
        w_t += q - p;
        w_l += ((q - p) * (a.length + b.length)) / 2.0;
        for t in [p + 1e-9 * (q - p), q - 1e-9 * (q - p)] {
            let l = at(t).length;
            p_min = js_min(p_min, l);
            p_max = js_max(p_max, l);
        }
    }
    let count = w_l / w_t / o.tile_ft;
    let repeats = closed.then(|| o.repeats.unwrap_or_else(|| js_max(1.0, js_round(count))));
    // Which way u runs about the axis: round it right-handed on an outside, the other way on an inside.
    let mut sense = 0.0;
    for t in &tris {
        let mean = |xs: &[f64]| (xs[t.v[0]] + xs[t.v[1]] + xs[t.v[2]]) / 3.0;
        let c = at(mean(big_t));
        let (x, y) = (mean(big_x) - c.x, mean(big_y) - c.y);
        sense += t.l.area * (x * dot(&t.l.n, &r0) + y * dot(&t.l.n, &r1));
    }
    let sense = if sense < 0.0 { -1.0 } else { 1.0 };
    // On an open arc the turn is only a first guess: any rate does.
    let turn_rate = main.map_or_else(|| (sense * repeats.unwrap_or(count)) / TAU, |m| m.turn_rate);
    let rate_at = |t: f64| match (main, repeats) {
        (Some(m), _) => m.rate(t),
        (None, None) => 1.0 / o.tile_ft,
        (None, Some(r)) => r / at(t).length,
    };
    for t in &mut ties {
        t.d *= turn_rate;
    }
    let held = constrain(&ties);
    let mut terms: Vec<Term> = pins.iter().map(|p| Term { i: *p, j: None, w: 1.0, want: 0.0 }).collect();
    for t in &tris {
        let g3 = cross(&a, &t.l.n);
        let gl = length(&g3);
        let rate = rate_at((big_t[t.v[0]] + big_t[t.v[1]] + big_t[t.v[2]]) / 3.0);
        let g = if gl > 1e-9 { scale(&g3, rate / gl) } else { [0.0; 3] };
        let w = half_cots(&t.l);
        for c in 0..3 {
            let (i, j) = (t.v[(c + 1) % 3], t.v[(c + 2) % 3]);
            let want = dot(&g, &sub(&pos[j], &pos[i])) - turn_rate * turn_to(i, j);
            terms.push(Term { i: j, j: Some(i), w: w[c], want });
        }
    }
    let Some(fix) = least_squares(n, terms, &held) else { return no("its triangles are too thin, or too many, to solve for") };
    // So that u is a whole number where the skin meets the seam.
    let (mut seam_sum, mut seam_w) = (0.0, 0.0);
    for t in &tris {
        for c in 0..3 {
            let (i, j) = (t.v[c], t.v[(c + 1) % 3]);
            let d = wrap_pi(theta[j] - theta[i]);
            // A corner on the seam is on one side of it, whatever its last bit says.
            if (theta[i] <= ON_SEAM) == (theta[j] <= ON_SEAM) || theta[i].abs() > FRAC_PI_2 || theta[j].abs() > FRAC_PI_2 {
                continue;
            }
            let (yi, yj) = (big_y[i] - at(big_t[i]).y, big_y[j] - at(big_t[j]).y);
            let f = yi / (yi - yj);
            let (ui, uj) = (turn_rate * theta[i] + fix[i], turn_rate * (theta[i] + d) + fix[j]);
            seam_sum += ui + f * (uj - ui);
            seam_w += 1.0;
        }
    }
    let mut shift = if seam_w > 0.0 { seam_sum / seam_w } else { 0.0 };
    if let Some(main) = main {
        // An open piece of a closed skin: where the skin's own u is, by its turn and its place along.
        let (mut d, mut m) = (0.0, 0.0);
        let mut known: Vec<Option<Option<f64>>> = vec![None; n];
        for t in &tris {
            for c in t.v {
                let Some(f) = *known[c].get_or_insert_with(|| main.fix_at(big_t[c], theta[c])) else { continue };
                d += t.l.area * (fix[c] - f);
                m += t.l.area;
            }
        }
        shift = if m > 0.0 { d / m } else { 0.0 };
    } else if !closed && seam_w == 0.0 {
        // An arc that doesn't reach the seam starts at u 0.
        shift = f64::INFINITY;
        for c in tris.iter().flat_map(|t| t.v) {
            shift = js_min(shift, turn_rate * lift[c] + fix[c]);
        }
        if !shift.is_finite() {
            shift = 0.0;
        }
    }
    let Across { t: big_t, x: big_x, y: big_y, .. } = s;
    let place = Place {
        lo,
        hi,
        sense,
        turn_rate,
        whole,
        holes: closed,
        repeats,
        tile_ft: o.tile_ft,
        along: o.along,
        tris: tris.iter().map(|t| t.v).collect(),
        t: big_t,
        x: big_x,
        y: big_y,
        theta,
        fix,
        shift,
    };
    let (theta, fix) = (&place.theta, &place.fix);
    let mut along: Vec<f64> = place.t.iter().map(|t| main.unwrap_or(&place).v_at(*t)).collect();
    // ...and the same on both sides of a T-junction.
    for (c, of) in held.iter() {
        along[*c] = of.of.iter().fold(0.0, |v, (k, w)| v + w * along[*k]);
    }
    // A seam that shows (below) is where faces are a turn apart; a whole piece on one side of it otherwise.
    let mut uvs: JsMap<usize, Vec<[Vec2; 3]>> = JsMap::new();
    for (&i, vs) in members.iter().zip(ids) {
        // Each face whole on one side of the seam: by its middle's turn, its corners' from that.
        let (mut cx, mut cy) = (0.0, 0.0);
        for &c in vs.iter().flatten() {
            cx += cos(theta[c]);
            cy += sin(theta[c]);
        }
        let mid = if closed { wrap_tau(atan2(cy, cx)) } else { vs.first().map_or(f64::NAN, |t| lift[t[0]]) };
        let at = |c: usize| -> Vec2 {
            let th = if closed {
                mid + wrap_pi(theta[c] - mid)
            } else if lift[c].is_nan() {
                mid
            } else {
                lift[c]
            };
            [turn_rate * th + fix[c] - shift, along[c] / o.tile_ft]
        };
        uvs.set(i, vs.iter().map(|t| t.map(at)).collect());
    }
    // The seam shows, when it does, where faces on either side of an edge are a turn apart.
    let mut seams: Vec<String> = Vec::new();
    if repeats.is_some_and(|r| !is_whole(r)) {
        let mut seen: HashMap<&str, f64> = HashMap::new();
        for i in members {
            let mut turn: HashMap<&str, f64> = HashMap::new();
            for (ks, t) in items[*i].keys.iter().zip(uvs.get(i).into_iter().flatten()) {
                for (k, uv) in ks.iter().zip(t) {
                    turn.insert(k, uv[0]);
                }
            }
            for e in &items[*i].edges {
                let u = turn[e.ends().0];
                match seen.get(e.key.as_str()) {
                    None => {
                        seen.insert(&e.key, u);
                    }
                    Some(was) if (was - u).abs() > 1e-6 => seams.push(e.key.clone()),
                    Some(_) => {}
                }
            }
        }
    }
    let q = quality(items, members, |i| uvs.get(&i).map_or(&[], Vec::as_slice));
    WrapSkinResult::Skin(Box::new(Skin { uvs, q, repeats, perimeter: [p_min, p_max], seams, place }))
}

/// `Number.isInteger`.
fn is_whole(x: f64) -> bool {
    x.is_finite() && x.trunc() == x
}

fn min_max(xs: impl Iterator<Item = f64>) -> [f64; 2] {
    xs.fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], x| [js_min(a, x), js_max(b, x)])
}

// ------------------------------------------------------------------ a whole part

/// What autoUV's wrap takes.
#[derive(Clone)]
pub struct WrapOptions {
    pub tile_ft: f64,
    pub crease_deg: f64,
    /// The axis along the shape; found when not given.
    pub axis: Option<Vec3>,
    /// Which way from the axis the seam lies; by default underneath (aft, for an upright shape).
    pub seam: Option<Vec3>,
    pub repeats: Option<f64>,
    /// Split at hard creases across the axis, each length taking its own count of repeats.
    pub even_density: Option<bool>,
    /// Let the texture shrink along as it does across, so it keeps its shape.
    pub keep_shape: Option<bool>,
}

#[derive(Clone)]
pub struct WrapLayout {
    /// The wrapped faces' UVs; the rest (`flat`) are to be laid out flat.
    pub layout: JsMap<usize, Vec<[Vec2; 3]>>,
    pub charts: Vec<Vec<usize>>,
    pub flat: Vec<usize>,
    /// The edges the seam shows on.
    pub seams: Vec<String>,
    pub notes: Vec<String>,
    /// The axis it runs along, for a note.
    pub axis: String,
}

/// Faces turned more than 45 degrees toward the axis are an end (a cap), not the skin, when a hard crease bounds them.
const CAP_COS: f64 = std::f64::consts::FRAC_1_SQRT_2;
/// Faces within this many degrees of each other are one flat end.
const FLAT_END_DEG: f64 = 10.0;
/// An end of more flat panels than this is a point or a dome: the faces at it that can't be wrapped are left out one by one.
const FLAT_END_PANELS: usize = 4;
/// Faces this square to the axis can't be mapped along it, even inside the skin: 90 degrees less this.
const STEEP_DEG: f64 = 15.0;
/// The most of the skin, by area, that may be so, or that may not follow the wrap.
const MAX_LOST: f64 = 0.1;
/// A break on a bend of less than this, in degrees, shows as a mistake: nothing in the shape explains it.
pub const GENTLE_DEG: f64 = 31.0;
/// A face stretched past this, beside hard creases it is joined across, is looked at again without those joins...
const SMEARED: f64 = 3.0;
/// ...which are dropped when that brings its stretch under this much of what it was.
const EASED: f64 = 0.75;
const EASE_ROUNDS: usize = 3;
/// A triangle stretched past this is named in the notes.
pub const NOTED_STRETCH: f64 = 3.0;
/// A mean stretch past this (and a thousandth, for rounding: a pipe half a tile round is stretched by 1 exactly) is no mapping.
const MAX_MEAN_STRETCH: f64 = 1.0;

fn cos_deg(deg: f64) -> f64 {
    cos((deg * PI) / 180.0)
}

fn named(a: &Vec3) -> String {
    for (x, c) in a.iter().zip(["x", "y", "z"]) {
        if x.abs() > 1.0 - 1e-9 {
            return c.to_owned();
        }
    }
    format!("[{}]", a.map(|x| short(x, 3)).join(", "))
}

/// The axis a shape runs along: the direction its faces' normals are least along (by area), of the ship's axes and the
/// normals' own; the longest of those as good.
pub fn find_axis(items: &[ChartFace], own: &[Vec3]) -> Vec3 {
    let ship: [Vec3; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    // One within 10 degrees of a ship axis stands for that axis only when it fits clearly better.
    let mut total = 0.0;
    for it in items {
        total += it.g.area;
    }
    struct Score {
        c: Vec3,
        k: usize,
        s: f64,
        span: f64,
    }
    let score: Vec<Score> = ship
        .iter()
        .chain(own)
        .enumerate()
        .map(|(k, c)| {
            let mut s = 0.0;
            for it in items {
                let d = dot(&it.g.normal, c);
                s += it.g.area * (d * d);
            }
            let [lo, hi] = min_max(items.iter().flat_map(|it| it.tris().flatten()).map(|p| dot(p, c)));
            Score { c: *c, k, s: s / if total == 0.0 || total.is_nan() { 1.0 } else { total }, span: hi - lo }
        })
        .collect();
    let best = score.iter().fold(f64::INFINITY, |m, x| js_min(m, x.s));
    let near: Vec<&Score> = score.iter().filter(|x| x.s <= best + 0.02).collect();
    let longest = near.iter().fold(f64::NEG_INFINITY, |m, x| js_max(m, x.span));
    let mut pick: Vec<&&Score> = near.iter().filter(|x| x.span >= 0.9 * longest).collect();
    if let Some(x) = pick.iter().find(|x| x.k < 3) {
        return x.c;
    }
    pick.sort_by(|x, y| x.s.total_cmp(&y.s));
    pick.first().map_or(ship[0], |x| x.c)
}

/// Lays out `items` by the wrap, or says why it can't. The skin is joined across T-junctions too: at hard creases as
/// well, then at gentle bends only (where a deck or a fin butts against the hull, it isn't one sweep with it), then, if
/// it can't be wrapped so either, not at all.
pub fn layout_wrap(items: &[ChartFace], nb: &[Vec<Neighbor>], own: &[Vec3], o: &WrapOptions) -> Result<WrapLayout, String> {
    let found = t_joins(items, false);
    let joins: Vec<&TJoin> = found.iter().collect();
    let cos_gentle = cos_deg(GENTLE_DEG);
    let is_gentle = |t: &TJoin| dot(&items[t.i].g.normal, &items[t.j].g.normal) >= cos_gentle;
    let gentle: Vec<&TJoin> = joins.iter().copied().filter(|t| is_gentle(t)).collect();
    let lay = |ts: &[&TJoin]| layout_joined(items, nb, own, o, ts);
    let mut r = match lay(&joins) {
        Ok(r) => {
            let worst = |w: &WrapLayout, f: usize| w.layout.get(&f).map_or(0.0, |uv| quality(items, &[f], |_| uv.as_slice()).max);
            let hard: Vec<usize> = (0..joins.len()).filter(|k| !is_gentle(joins[*k])).collect();
            return Ok(ease_joins(r, &joins, &hard, lay, worst));
        }
        first => first,
    };
    if gentle.len() != joins.len() {
        r = r.or_else(|first| lay(&gentle).map_err(|_| first));
    }
    if r.is_err() && !gentle.is_empty() {
        r = r.or_else(|first| lay(&[]).map_err(|_| first));
    }
    r
}

/// `best` without the `hard` joins (those at hard creases, by their numbers in `joins`) that smear a face: round a box on
/// a hull's side (a wing root, a pod), the texture can't both run over the box and along the wall behind it, so joined to
/// both, a face between takes up the difference. A break on a hard crease shows less than a smear. Only the joins whose
/// loss mends a face are dropped, and only where the wrap then loses no face and no mended one is worse. `lay`: the
/// layout with given joins; `worst`: a face's stretch in one (0 for a face not in it).
pub fn ease_joins(
    mut best: WrapLayout,
    joins: &[&TJoin],
    hard: &[usize],
    lay: impl Fn(&[&TJoin]) -> Result<WrapLayout, String>,
    worst: impl Fn(&WrapLayout, usize) -> f64,
) -> WrapLayout {
    let mut dropped: HashSet<usize> = HashSet::new();
    for _ in 0..EASE_ROUNDS {
        let of = |is: &[usize]| -> Vec<usize> { hard.iter().copied().filter(|t| !dropped.contains(t) && (is.contains(&joins[*t].i) || is.contains(&joins[*t].j))).collect() };
        let smeared: Vec<usize> = best.layout.keys().copied().filter(|i| worst(&best, *i) > SMEARED).collect();
        let tried = of(&smeared);
        if tried.is_empty() {
            break;
        }
        let without = |ts: &[usize]| lay(&joins.iter().enumerate().filter(|(k, _)| !dropped.contains(k) && !ts.contains(k)).map(|(_, t)| *t).collect::<Vec<_>>());
        let Ok(r) = without(&tried) else { break };
        let mended: Vec<usize> = smeared.iter().copied().filter(|i| worst(&r, *i) < EASED * worst(&best, *i)).collect();
        let ts = of(&mended);
        if ts.is_empty() {
            break;
        }
        let s = if ts.len() == tried.len() { Ok(r) } else { without(&ts) };
        let Ok(s) = s else { break };
        if s.flat.len() > best.flat.len() || !mended.iter().all(|i| worst(&s, *i) < worst(&best, *i)) {
            break;
        }
        dropped.extend(ts);
        best = s;
    }
    best
}

fn area_of(items: &[ChartFace], is: &[usize]) -> f64 {
    is.iter().fold(0.0, |s, i| s + items[*i].g.area)
}

fn layout_joined(items: &[ChartFace], edge_nb: &[Vec<Neighbor>], own: &[Vec3], o: &WrapOptions, joins: &[&TJoin]) -> Result<WrapLayout, String> {
    // Neighbors across shared edges, and across T-junctions.
    let mut nb: Vec<Vec<Neighbor>> = edge_nb.to_vec();
    for t in joins {
        let e = Rc::new(Edge { key: String::new(), a: t.a, b: t.b });
        nb[t.i].push(Neighbor { j: t.j, e: e.clone() });
        nb[t.j].push(Neighbor { j: t.i, e });
    }
    let area = |is: &[usize]| area_of(items, is);
    let facing = |i: usize, j: usize| dot(&items[i].g.normal, &items[j].g.normal);
    let a = unit(&o.axis.unwrap_or_else(|| find_axis(items, own)));
    // Never broken on a gentle bend, whatever the crease.
    let cos_crease = cos_deg(js_max(GENTLE_DEG, o.crease_deg)) - 1e-9;
    let seam = o.seam.unwrap_or(if a[2].abs() < 0.9 { [0.0, 0.0, -1.0] } else { [0.0, -1.0, 0.0] });
    let us = unit(&seam);
    if !(length(&sub(&us, &scale(&a, dot(&us, &a)))) > 0.05) {
        return Err(format!("the seam direction runs along the axis ({})", named(&a)));
    }
    let along: Vec<f64> = items.iter().map(|it| dot(&it.g.normal, &a).abs()).collect();
    // The area of some faces, and the sum of area times how far each is turned toward the axis.
    let slope_of = |is: &[usize]| is.iter().fold((0.0, 0.0), |(w, s), &i| (w + items[i].g.area, s + items[i].g.area * along[i]));
    let everyone: Vec<usize> = (0..items.len()).collect();
    let regions = groups(&everyone, &nb, |i, n| facing(i, n.j) >= cos_crease);
    let cos_flat_end = cos_deg(FLAT_END_DEG);
    // The flat panels that wrap_skin refused some faces of, steepest first, left out of `p` until the rest wraps; none,
    // when there are too many: which faces, and the rest's skin.
    let end_of = |p: &[usize], refused: &Refusal, so: &SkinOptions| -> Option<(Vec<usize>, Box<Skin>)> {
        let panels = groups(p, &nb, |i, n| facing(i, n.j) >= cos_flat_end);
        let of: HashMap<usize, usize> = panels.iter().enumerate().flat_map(|(k, g)| g.iter().map(move |i| (*i, k))).collect();
        let slope = |k: usize| {
            let (w, s) = slope_of(&panels[k]);
            if w > 0.0 { s / w } else { 0.0 }
        };
        let mut ends: Vec<(usize, f64)> = refused.faces.iter().map(|i| of[i]).collect::<JsSet<usize>>().iter().map(|k| (*k, slope(*k))).collect();
        ends.sort_by(|x, y| y.1.partial_cmp(&x.1).unwrap_or(Ordering::Equal).then(x.0.cmp(&y.0)));
        if ends.len() > FLAT_END_PANELS {
            return None;
        }
        let mut out: HashSet<usize> = HashSet::new();
        for (k, _) in ends {
            out.extend(&panels[k]);
            let rest: Vec<usize> = p.iter().copied().filter(|i| !out.contains(i)).collect();
            if rest.is_empty() {
                return None;
            }
            if let WrapSkinResult::Skin(q) = wrap_skin(items, &rest, &a, so) {
                if q.repeats.is_some() && q.q.mirrored == 0.0 {
                    return Some((p.iter().copied().filter(|i| out.contains(i)).collect(), q));
                }
            }
        }
        None
    };
    let (mut flat, mut steep, mut skin): (Vec<usize>, Vec<usize>, Vec<usize>) = Default::default();
    let steep_cos = cos_deg(STEEP_DEG);
    for r in regions {
        let (w, s) = slope_of(&r);
        if s > CAP_COS * w {
            flat.extend(r);
        } else {
            for i in r {
                if along[i] > steep_cos { &mut steep } else { &mut skin }.push(i);
            }
        }
    }
    let total = area(&skin) + area(&steep);
    if skin.is_empty() {
        return Err(format!("no face runs along the axis ({})", named(&a)));
    }
    let percent = |x: f64, of: f64| to_js_string(js_round((100.0 * x) / of));
    if area(&steep) > MAX_LOST * total {
        return Err(format!("{}% of its skin turns square to the axis ({}): it bends away from it, or closes over it", percent(area(&steep), total), named(&a)));
    }
    skin.sort_unstable();
    let set: HashSet<usize> = skin.iter().copied().collect();
    let even = o.even_density.unwrap_or(false);
    let apart = |i: usize, j: usize, ea: &Vec3, eb: &Vec3| {
        let d = sub(eb, ea);
        even && facing(i, j) < cos_crease && dot(&d, &a).abs() < 0.5 * length(&d)
    };
    let mut pieces = groups(&skin, &nb, |i, n| set.contains(&n.j) && !apart(i, n.j, &n.e.a, &n.e.b));
    let held: Vec<&TJoin> = joins.iter().copied().filter(|t| !apart(t.i, t.j, &t.a, &t.b)).collect();
    let mut mains: Vec<Box<Skin>> = Vec::new();
    let mut layout: JsMap<usize, Vec<[Vec2; 3]>> = JsMap::new();
    let mut charts: Vec<Vec<usize>> = Vec::new();
    let (mut notes, mut seams): (Vec<String>, Vec<String>) = Default::default();
    let mut lost = area(&steep);
    let (mut sum, mut wrapped, mut max, mut visible, mut wraps, mut on_main) = (0.0, 0.0, 0.0, false, 0, 0);
    // The first piece wrapped: its repeats and its shortest and longest section.
    let mut lead: Option<(Option<f64>, [f64; 2])> = None;
    let mut why = String::new();
    pieces.sort_by(|x, y| area(y).partial_cmp(&area(x)).unwrap_or(Ordering::Equal).then(x[0].cmp(&y[0])));
    for mut p in pieces {
        let so = SkinOptions { tile_ft: o.tile_ft, repeats: o.repeats, seam, along: if o.keep_shape.unwrap_or(false) { SkinOptionsAlong::Shape } else { SkinOptionsAlong::Axis }, joins: &held, main: None };
        let mut r = wrap_skin(items, &p, &a, &so);
        if !matches!(&r, WrapSkinResult::Skin(s) if s.repeats.is_some()) {
            // An open piece of a closed skin (a wall by a doorway, a panel set in a hole) takes the skin's u for its turn,
            // and its place along. It must face the way the skin does about the skin's own middle.
            let on = middle_along(items, &p, &a);
            for main in mains.iter().filter(|m| m.place.lo <= on && on <= m.place.hi) {
                if let WrapSkinResult::Skin(placed) = wrap_skin(items, &p, &a, &SkinOptions { main: Some(main), ..so }) {
                    if placed.repeats.is_none() && !(placed.q.mirrored > 0.0) && placed.place.sense == main.place.sense {
                        r = WrapSkinResult::Skin(placed);
                        on_main += 1;
                        break;
                    }
                }
            }
        }
        // A raked cap isn't turned far enough toward the axis to be taken for an end by its slope: it's known by crossing
        // the middle of the section. All of it is one, as far as it is flat, not only the faces that do.
        if let WrapSkinResult::Refusal(refused) = &r {
            if let Some((out, skin)) = end_of(&p, refused, &so) {
                p.retain(|i| !out.contains(i));
                flat.extend(out);
                r = WrapSkinResult::Skin(skin);
            }
        }
        // A few faces it can't take (a nose's point, say) are left out.
        for _ in 0..4 {
            let WrapSkinResult::Refusal(no) = &r else { break };
            let out: HashSet<usize> = no.faces.iter().copied().collect();
            let rest: Vec<usize> = p.iter().copied().filter(|i| !out.contains(i)).collect();
            if rest.is_empty() || lost + area(&no.faces) > MAX_LOST * total {
                break;
            }
            if why.is_empty() {
                why.clone_from(&no.why);
            }
            lost += area(&no.faces);
            steep.extend(&no.faces);
            p = rest;
            r = wrap_skin(items, &p, &a, &so);
        }
        let r = match r {
            WrapSkinResult::Text(why) | WrapSkinResult::Refusal(Refusal { why, .. }) => Err(why),
            WrapSkinResult::Skin(r) if r.q.mirrored > 0.0 => Err(format!("it folds over: {} of its triangles would be mirrored", to_js_string(r.q.mirrored))),
            WrapSkinResult::Skin(r) if o.repeats.is_none() && r.q.mean > MAX_MEAN_STRETCH + 1e-3 => Err(format!(
                "the texture would be stretched by {} on average (it bends or tapers too much, or is too thin for a whole repeat round: then give a smaller tileFt, or repeats)",
                to_fixed(r.q.mean, 1)
            )),
            WrapSkinResult::Skin(r) => Ok(r),
        };
        let mut r = match r {
            Ok(r) => r,
            Err(fail) => {
                if why.is_empty() {
                    why = fail;
                }
                lost += area(&p);
                steep.extend(p);
                continue;
            }
        };
        for (i, uv) in std::mem::take(&mut r.uvs).into_entries() {
            layout.set(i, uv);
        }
        seams.append(&mut r.seams);
        wraps += 1;
        sum += r.q.mean * area(&p);
        wrapped += area(&p);
        max = js_max(max, r.q.max);
        visible |= r.repeats.is_some_and(|x| !is_whole(x));
        lead.get_or_insert((r.repeats, r.perimeter));
        if r.repeats.is_some() {
            mains.push(r);
        }
        charts.push(p);
    }
    if lost > MAX_LOST * total {
        return Err(if why.is_empty() { "too little of it follows the axis".to_owned() } else { why });
    }
    // What breaks on the skin itself, where nothing in the shape explains it.
    let chart_of: HashMap<usize, usize> = charts.iter().enumerate().flat_map(|(k, ch)| ch.iter().map(move |i| (*i, k))).collect();
    let whole: JsSet<usize> = skin.iter().chain(&steep).copied().collect();
    let (mut gentle_all, mut gentle_broken) = (0.0, 0.0);
    for &i in whole.iter() {
        for Neighbor { j, e } in &nb[i] {
            if *j < i || !whole.has(j) || facing(i, *j) < cos_crease {
                continue;
            }
            let l = distance(&e.b, &e.a);
            gentle_all += l;
            if chart_of.get(&i) != chart_of.get(j) {
                gentle_broken += l;
            }
        }
    }
    if gentle_broken > MAX_LOST * gentle_all {
        return Err(format!("it doesn't follow the axis ({}) all round: {}% of its gentle bends, by length, would break", named(&a), percent(gentle_broken, gentle_all)));
    }
    let Some((repeats, [least, most])) = lead else { return Err("too little of it follows the axis".to_owned()) };
    notes.push(format!(
        "wrapped along {}, {}: sections {} to {} round{}; stretch {} on average, {} at worst",
        named(&a),
        repeats.map_or("an open arc at true scale".to_owned(), |r| format!("{} {} round", short(r, 3), if r == 1.0 { "repeat" } else { "repeats" })),
        ft(least),
        ft(most),
        repeats.map_or(String::new(), |_| format!(", so the texture is {} times as dense across at the smallest as at the largest", to_fixed(most / least, 1))),
        to_fixed(sum / wrapped, 2),
        to_fixed(max, 2)
    ));
    if o.axis.is_none() && a.iter().all(|x| x.abs() < 1.0 - 1e-9) {
        notes.push("the axis was found, and is none of the ship's: it can be a few degrees off the shape's own (name it with axis for a texture that runs true)".to_owned());
    }
    if wraps - on_main > 1 {
        notes.push(format!(
            "{} pieces that share no edge{}, each wrapped on its own: the texture doesn't run on between them",
            wraps - on_main,
            if even { " (or only hard creases across the axis)" } else { "" }
        ));
    }
    if visible {
        notes.push("repeats is not a whole number, so the texture breaks along the seam".to_owned());
    }
    if !steep.is_empty() {
        notes.push(format!(
            "{} {} of the skin laid out flat instead{}: the texture breaks round them",
            steep.len(),
            if steep.len() == 1 { "face" } else { "faces" },
            if why.is_empty() { " (square to the axis)".to_owned() } else { format!(" ({why})") }
        ));
    }
    flat.append(&mut steep);
    flat.sort_unstable();
    Ok(WrapLayout { layout, charts, flat, seams, notes, axis: named(&a) })
}

/// The middle of `members`' extent along `a`.
fn middle_along(items: &[ChartFace], members: &[usize], a: &Vec3) -> f64 {
    let [lo, hi] = min_max(members.iter().flat_map(|i| items[*i].tris().flatten()).map(|p| dot(p, a)));
    (lo + hi) / 2.0
}

/// `members` grouped across shared edges where `join` says so, each group in order.
fn groups(members: &[usize], nb: &[Vec<Neighbor>], join: impl Fn(usize, &Neighbor) -> bool) -> Vec<Vec<usize>> {
    let mut left: HashSet<usize> = members.iter().copied().collect();
    let mut out: Vec<Vec<usize>> = Vec::new();
    for &s in members {
        if !left.remove(&s) {
            continue;
        }
        let mut g = vec![s];
        let mut k = 0;
        while k < g.len() {
            let i = g[k];
            k += 1;
            for n in &nb[i] {
                if left.contains(&n.j) && join(i, n) {
                    left.remove(&n.j);
                    g.push(n.j);
                }
            }
        }
        g.sort_unstable();
        out.push(g);
    }
    out
}
