// SPDX-License-Identifier: MIT
//! Where a turning down is cut: a line's wedges, a curve's sections and wedges, a ball's cells, and the borders between them.
//! Borders are places on a few axes (an angle round a line, a length along a path, two angles on a cube's side), each shared by every
//! cell along it, so a border that gives way to a seat moves for all of them and no gap opens.

use super::costs::PATCH_OVERLAP_FT;
use super::gravity::{Patch, Together};
use super::solid::{Build, Solid};
use crate::build::path_frames::{col, nearest_on_path, path_at, path_steps, wrap_angle, PathStep};
use crate::build::hull::slice::Plane;
use crate::companion::GravityDown;
use crate::format::errors::SohError;
use crate::js::jsmath::{atan2, cos, sin, tan};
use crate::model::mat4::{apply_point, apply_vector, Mat4};
use crate::vec3::{add, add_scaled, cross, dot, length, lerp, mid, scale, sub, unit_across, unit_recip_or_zero, Vec3};
use std::f64::consts::PI;

const TURN: f64 = 2.0 * PI;
/// How far a border stays from the place it gave way to.
const CLEAR_FT: f64 = 1.0;
/// A straight stretch shorter than this shares a patch with the bend beside it.
const SHORT_STRAIGHT_FT: f64 = 5.0;

/// How the places of a cell's floor are found: a ray for each pair of shares, from the middle out. The rays at a share of 0 or 1 run in
/// the cell's side planes, so floors laid on them end in flat sides.
#[derive(Clone, Debug)]
pub(super) enum Grid {
    Wedge { ends: [Vec3; 2], cuts: [Vec3; 2], x: Vec3, y: Vec3, phi: [f64; 2] },
    Ball { at: Vec3, axes: [Vec3; 3], a: [f64; 2], b: [f64; 2] },
}

fn round(x: &Vec3, y: &Vec3, phi: f64) -> Vec3 {
    add(&scale(x, cos(phi)), &scale(y, sin(phi)))
}

impl Grid {
    pub fn ray(&self, u: f64, v: f64) -> (Vec3, Vec3) {
        let part = |r: &[f64; 2], t: f64| if t == 1.0 { r[1] } else { r[0] + (r[1] - r[0]) * t };
        match self {
            Grid::Wedge { ends, cuts, x, y, phi } => {
                let f = part(phi, u);
                let (out, side) = (round(x, y, f), round(x, y, f + PI / 2.0));
                // In each end's plane, one foot out for one along.
                let [p, q] = cuts.map(|n| {
                    let e = cross(&side, &n);
                    scale(&e, 1.0 / dot(&e, &out))
                });
                (lerp(&ends[0], &ends[1], v), unit_recip_or_zero(&lerp(&p, &q, v)))
            }
            Grid::Ball { at, axes, a, b } => {
                let d = add_scaled(&add_scaled(&axes[2], &axes[0], tan(part(a, u))), &axes[1], tan(part(b, v)));
                (*at, unit_recip_or_zero(&d))
            }
        }
    }

    /// The same drawn in from the sides whose turn it is: `by` feet at `reach` feet from the middle. A side that borders another cell
    /// goes `out` feet the other way, for the overlap.
    pub fn trimmed(&self, open: &[[bool; 2]; 2], by: f64, out: f64, reach: f64) -> Grid {
        let shift = |r: &[f64; 2], open: &[bool; 2], per: f64| {
            let by = |o: bool| if o { by.min((r[1] - r[0]) * per / 4.0) } else { -out } / per;
            [r[0] + by(open[0]), r[1] - by(open[1])]
        };
        let reach = reach.max(1.0);
        match self {
            Grid::Wedge { ends, cuts, x, y, phi } => {
                let way = sub(&ends[1], &ends[0]);
                let l = length(&way);
                let along = shift(&[0.0, l], &open[1], 1.0);
                let ends = if l > 0.0 { [lerp(&ends[0], &ends[1], along[0] / l), lerp(&ends[0], &ends[1], along[1] / l)] } else { *ends };
                Grid::Wedge { ends, cuts: *cuts, x: *x, y: *y, phi: shift(phi, &open[0], reach) }
            }
            Grid::Ball { at, axes, a, b } => Grid::Ball { at: *at, axes: *axes, a: shift(a, &open[0], reach), b: shift(b, &open[1], reach) },
        }
    }
}

/// The stretch of a circle that something covers: from `start` on, `span` radians.
#[derive(Clone, Copy, Debug)]
struct Spread {
    start: f64,
    span: f64,
    full: bool,
}

/// What some arcs (start, length) cover together: all but their largest gap.
fn spread(mut arcs: Vec<[f64; 2]>) -> Spread {
    let full = Spread { start: 0.0, span: TURN, full: true };
    arcs.iter_mut().for_each(|a| a[0] = (a[0] % TURN + TURN) % TURN);
    arcs.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let Some(first) = arcs.first() else { return full };
    let (mut end, mut gap, mut start) = (first[0] + first[1], 0.0, first[0]);
    for a in &arcs[1..] {
        if a[0] - end > gap {
            (gap, start) = (a[0] - end, a[0]);
        }
        end = end.max(a[0] + a[1]);
    }
    let last = first[0] + TURN - end;
    if last > gap {
        (gap, start) = (last, first[0]);
    }
    if gap < 1e-3 { full } else { Spread { start: wrap_angle(start), span: TURN - gap, full: false } }
}

fn short_way(a: f64, b: f64) -> [f64; 2] {
    let d = wrap_angle(b - a);
    if d >= 0.0 { [a, d] } else { [b, -d] }
}

/// Equal steps of `turn` at most over a stretch.
fn equal(s: &Spread, turn: f64) -> Vec<f64> {
    let n = (s.span / turn - 1e-6).ceil().max(1.0) as usize;
    (0..=n).map(|i| s.start + s.span * i as f64 / n as f64).collect()
}

/// Moves borders off the ways between places that belong together, by `limit` at most each. On a circle the first border is the last.
fn give_way(b: &mut [f64], full: bool, pairs: &[[f64; 2]], margin: f64, limit: impl Fn(usize) -> f64) {
    let n = b.len() - 1;
    let was = b.to_vec();
    for p in pairs {
        let (mut lo, mut hi) = (p[0].min(p[1]), p[0].max(p[1]));
        if full {
            let l = short_way(p[0], p[1]);
            lo = was[0] + ((l[0] - was[0]) % TURN + TURN) % TURN;
            hi = lo + l[1];
        }
        let (from, to) = if full { (1, n) } else { (1, n.saturating_sub(1)) };
        for k in from..=to {
            if !(lo < b[k] && b[k] < hi) {
                continue;
            }
            let to = if b[k] - lo < hi - b[k] { lo - margin } else { hi + margin };
            let next = if k == n { b[1] + TURN } else { b[k + 1] };
            if (to - was[k]).abs() <= limit(k) && to > b[k - 1] + margin && to < next - margin {
                b[k] = to;
                if k == n {
                    b[0] = to - TURN;
                }
            }
        }
    }
}

/// How far two neighbors overlap: enough for the tenth of a foot by which the game raises a point along each part's own up before it asks
/// which one holds it (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:23917-23928), which a turn moves apart.
pub(super) fn overlap_ft(turn: f64) -> f64 {
    PATCH_OVERLAP_FT.max(0.26 * sin(turn / 2.0))
}

/// The cells of an area, and what is round its middle.
pub(super) struct Cells {
    pub cells: Vec<Patch>,
    /// Whether the space is all round the middle, or holds it: patches there have to stop short of one another.
    pub round_middle: bool,
    pub core: Core,
    pub notes: Vec<String>,
}

/// The shape of a middle, by its distance from the line, curve or point.
pub(super) enum Core {
    /// Planes with these normals, all as far from the point: the middle of a line or a ball.
    Planes(Vec3, Vec<Vec3>),
    /// Rings of corners along a path: a place on it, and the ways out to the corners there, one foot out each.
    Rings(Vec<(Vec3, Vec<Vec3>)>, bool),
    None,
}

impl Core {
    /// The middle out to `d` feet, inside a box round the space, and the planes it lies between when it bulges everywhere.
    pub fn solid(&self, d: f64, reach: f64) -> Result<(Solid, Vec<Plane>), SohError> {
        let mut b = Build::default();
        match self {
            Core::None => Ok((Solid::default(), vec![])),
            Core::Planes(at, ways) => {
                let mut s = boxed(at, 4.0 * reach + 4.0 * d + 10.0);
                let mut planes = vec![];
                for n in ways {
                    let point = add_scaled(at, n, d);
                    s = s.clip(n, dot(&point, n))?;
                    planes.push(Plane { point, normal: *n });
                }
                Ok((s, planes))
            }
            Core::Rings(rings, closed) => {
                let at = |r: &(Vec3, Vec<Vec3>), k: usize| add_scaled(&r.0, &r.1[k % r.1.len()], d);
                let m = rings.first().map_or(0, |r| r.1.len());
                for i in 0..rings.len() - usize::from(!closed) {
                    let (r, s) = (&rings[i], &rings[(i + 1) % rings.len()]);
                    for k in 0..m {
                        b.add_bent(&[at(r, k), at(r, k + 1), at(s, k + 1), at(s, k)]);
                    }
                }
                if let (false, Some(first), Some(last)) = (closed, rings.first(), rings.last()) {
                    b.add(&(0..m).rev().map(|k| at(first, k)).collect::<Vec<_>>());
                    b.add(&(0..m).map(|k| at(last, k)).collect::<Vec<_>>());
                }
                Ok((b.done(), vec![]))
            }
        }
    }
}

/// A cube about a point, `half` feet each way.
pub(super) fn boxed(at: &Vec3, half: f64) -> Solid {
    let p = |i: usize| -> Vec3 { std::array::from_fn(|k| at[k] + if i >> k & 1 == 1 { half } else { -half }) };
    let mut b = Build::default();
    for q in [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]] {
        b.add(&q.map(p));
    }
    b.done()
}

/// What the cells are laid over: the triangles of a space or of a model's floors, and whether the space holds a place.
pub(super) struct Over<'a> {
    pub tris: &'a [[Vec3; 3]],
    pub holds: &'a dyn Fn(&Vec3) -> bool,
}

/// The cells of a down that turns about a point, a line or a curve, `turn` radians apart. Their keys start with `area`.
pub(super) fn cells_of(down: &GravityDown, turn: f64, over: &Over, together: &[Together], area: usize) -> Result<Cells, SohError> {
    match down {
        GravityDown::Point { at, inward } => Ok(ball(at, *inward, turn, over, together, area)),
        GravityDown::Line { at, along, inward } => {
            let z = unit_recip_or_zero(along);
            let (lo, hi) = over.tris.iter().flatten().fold((f64::INFINITY, f64::NEG_INFINITY), |r, p| {
                let s = dot(&sub(p, at), &z);
                (r.0.min(s), r.1.max(s))
            });
            // A straight path a little longer than the space, x along it and z across.
            let up = unit_across(&z);
            let (y, o) = (cross(&up, &z), add_scaled(at, &z, lo));
            let frame = [z[0], y[0], up[0], o[0], z[1], y[1], up[1], o[1], z[2], y[2], up[2], o[2], 0.0, 0.0, 0.0, 1.0];
            let straight = PathStep { p: [0.0, 0.0], t: [1.0, 0.0], k: 0.0, len: (hi - lo).max(1.0), at: 0.0 };
            round_path(&frame, &[straight], false, true, *inward, turn, over, together, area)
        }
        GravityDown::Curve { frame, path, closed, inward } => round_path(frame, &path_steps(path, *closed, None), *closed, false, *inward, turn, over, together, area),
        GravityDown::Flat { .. } | GravityDown::Floor => Ok(Cells { cells: vec![], round_middle: false, core: Core::None, notes: vec![] }),
    }
}

/// The borders along a path between two lengths: every bend cut evenly, short straights joined to the bends beside them.
fn sections(steps: &[PathStep], total: f64, from: f64, to: f64, closed: bool, turn: f64) -> Vec<f64> {
    let mut parts: Vec<(f64, f64, f64)> = vec![];
    for lap in 0..if closed { 3 } else { 1 } {
        let shift = if closed { (f64::from(lap) - 1.0) * total } else { 0.0 };
        for st in steps {
            let (a, b) = ((st.at + shift).max(from), (st.at + st.len + shift).min(to));
            if b - a <= 1e-6 {
                continue;
            }
            let bend = (b - a) * st.k.abs();
            let n = (bend / turn - 1e-6).ceil().max(1.0);
            parts.extend((0..n as usize).map(|i| (a + (b - a) * i as f64 / n, a + (b - a) * (i as f64 + 1.0) / n, bend / n)));
        }
    }
    let mut out: Vec<(f64, f64, f64)> = vec![];
    for p in parts {
        let long = |q: &(f64, f64, f64)| q.2 == 0.0 && q.1 - q.0 >= SHORT_STRAIGHT_FT;
        match out.last_mut() {
            Some(l) if l.2 + p.2 <= turn * (1.0 + 1e-6) && (long(l) == long(&p)) => (l.1, l.2) = (p.1, l.2 + p.2),
            _ => out.push(p),
        }
    }
    let mut b: Vec<f64> = out.iter().map(|p| p.0).collect();
    b.extend(out.last().map(|p| p.1));
    b
}

fn plane(point: Vec3, normal: Vec3, out: f64) -> Plane {
    Plane { point: add_scaled(&point, &normal, out), normal }
}

#[allow(clippy::too_many_arguments)]
fn round_path(frame: &Mat4, steps: &[PathStep], closed: bool, line: bool, inward: bool, turn: f64, over: &Over, together: &[Together], area: usize) -> Result<Cells, SohError> {
    let mut notes = vec![];
    if steps.is_empty() {
        return Err(SohError::new("the curve that down points to needs two corners apart. Nothing was changed."));
    }
    let total = steps.last().map_or(0.0, |s| s.at + s.len);
    let up = unit_recip_or_zero(&col(frame, 2));
    let local = |p: &Vec3| -> Vec3 {
        let d = sub(p, &col(frame, 3));
        std::array::from_fn(|k| dot(&d, &col(frame, k)))
    };
    // A place's length along the path, its angle round it and its distance from it.
    let place = |p: &Vec3| -> Result<[f64; 3], SohError> {
        let q = local(p);
        let s = nearest_on_path(steps, &[q[0], q[1]])?;
        let (c, t) = path_at(steps, s, false)?;
        let d = [q[0] - c[0], q[1] - c[1]];
        let left = d[1] * t[0] - d[0] * t[1];
        Ok([s, atan2(left, q[2]), length(&[0.0, left, q[2]])])
    };
    let on = |s: f64| -> Result<(Vec3, Vec3), SohError> {
        let (p, t) = path_at(steps, s, closed)?;
        Ok((apply_point(frame, &[p[0], p[1], 0.0]), unit_recip_or_zero(&apply_vector(frame, &[t[0], t[1], 0.0]))))
    };

    let (mut arcs, mut along, mut reach, mut near) = (vec![], vec![], 0.0_f64, f64::INFINITY);
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    let per = TURN / total;
    for t in over.tris {
        let c = [place(&t[0])?, place(&t[1])?, place(&t[2])?];
        for k in 0..3 {
            let (a, b) = (&c[k], &c[(k + 1) % 3]);
            // The angle right at the middle says nothing.
            if a[2] > 1e-3 && b[2] > 1e-3 {
                arcs.push(short_way(a[1], b[1]));
            }
            along.push(short_way(a[0] * per, b[0] * per));
            reach = reach.max(a[2]);
            near = near.min(a[2]);
            (lo, hi) = (lo.min(a[0]), hi.max(a[0]));
        }
    }
    // The space holds the middle when some place on it is inside.
    let mut held = false;
    for i in 0..48 {
        held = held || (over.holds)(&on(total * (f64::from(i) + 0.5) / 48.0)?.0);
    }
    let phi = if held { Spread { start: 0.0, span: TURN, full: true } } else { spread(arcs) };
    let ring = spread(along);
    let whole = closed && ring.full;
    if closed && !whole {
        lo = (ring.start % TURN + TURN) % TURN / per;
        hi = lo + ring.span / per;
    } else if whole {
        (lo, hi) = (0.0, total);
    }

    let mut b_phi = equal(&phi, turn);
    let mut b_s = if line { vec![lo, hi] } else { sections(steps, total, lo, hi, closed, turn) };
    if b_s.len() < 2 {
        b_s = vec![lo, hi.max(lo + 1.0)];
    }
    let mut pairs: Vec<([f64; 2], [f64; 2])> = vec![];
    for t in together {
        let (a, w) = (place(&t.at)?, place(&t.with)?);
        // Lengths past the seam of a closed path are counted on from the first border.
        let lap = |s: f64| if closed && s < b_s[0] { s + total } else { s };
        let turned = |f: f64| if !phi.full && f < b_phi[0] - 1e-9 { f + TURN } else { f };
        pairs.push(([turned(a[1]), turned(w[1])], [lap(a[0]), lap(w[0])]));
    }
    let margin = CLEAR_FT / reach.max(4.0);
    give_way(&mut b_phi, phi.full, &pairs.iter().map(|p| p.0).collect::<Vec<_>>(), margin, |_| turn / 2.0);
    if b_s.len() > 2 {
        let bend = |s: f64| steps.iter().find(|x| s % total >= x.at && s % total <= x.at + x.len).map_or(0.0, |x| x.k.abs());
        let limits: Vec<f64> = b_s.iter().map(|s| (turn / 2.0 / bend(*s).max(1e-9)).min(20.0)).collect();
        // The seam of a closed path stays; every other border may move.
        give_way(&mut b_s, false, &pairs.iter().map(|p| p.1).collect::<Vec<_>>(), CLEAR_FT, |k| limits[k]);
    }

    // Where a bend is tighter than the floor is far, the nearest place on the path jumps.
    for (i, st) in steps.iter().enumerate() {
        if st.k != 0.0 && 1.0 / st.k.abs() < reach && over.tris.iter().flatten().any(|p| {
            let q = local(p);
            let m = [st.p[0] - st.t[1] / st.k, st.p[1] + st.t[0] / st.k];
            length(&[q[0] - m[0], q[1] - m[1], 0.0]) < 0.5
        }) {
            let need = super::shape::long(reach + 1.0);
            notes.push(format!("Bend {} of the curve is tighter than the floor is far from it, so down jumps on its inside. A bend of at least {need} would turn it smoothly.", i + 1));
        }
    }

    let (n_phi, n_s) = (b_phi.len() - 1, b_s.len() - 1);
    let out = overlap_ft(turn) / 2.0;
    let mut cells = vec![];
    let mut rings = vec![];
    // The middle has fewer sides than there are patches round it, where that keeps its faces down.
    let sides = if n_s > 10 { 6 } else if line { n_phi.clamp(12, 24) } else { 12 };
    for j in 0..n_s {
        let (s0, s1) = (b_s[j], b_s[j + 1]);
        let ((p0, t0), (pm, tm), (p1, t1)) = (on(s0)?, on((s0 + s1) / 2.0)?, on(s1)?);
        let chord = sub(&p1, &p0);
        let way = if length(&chord) > 1e-6 { unit_recip_or_zero(&chord) } else { tm };
        // Halfway between the bend and its chord, so a cell's down is off by as little as can be.
        let at = mid(&pm, &mid(&p0, &p1));
        let y = cross(&up, &way);
        let ends = [(&p0, &t0), (&p1, &t1)].map(|(p, t)| add_scaled(&at, &way, dot(&sub(p, &at), t) / dot(&way, t)));
        // The planes that end this stretch; none where the space itself ends.
        let mut caps = vec![];
        if whole || j > 0 {
            caps.push(plane(p0, scale(&t0, -1.0), out));
        }
        if whole || j + 1 < n_s {
            caps.push(plane(p1, t1, out));
        }
        if j == 0 || !rings.is_empty() {
            let corner = |p: &Vec3, t: &Vec3| (*p, (0..sides).map(|k| scale(&round_at(&up, t, TURN * (k as f64 + 0.5) / sides as f64), 1.0 / cos(PI / sides as f64))).collect::<Vec<_>>());
            if j == 0 {
                rings.push(corner(&p0, &t0));
            }
            if !(whole && j + 1 == n_s) {
                rings.push(corner(&p1, &t1));
            }
        }
        for i in 0..n_phi {
            let f = [b_phi[i], b_phi[i + 1]];
            let m = round_at(&up, &way, (f[0] + f[1]) / 2.0);
            let mut planes = caps.clone();
            if phi.full || i > 0 {
                planes.push(plane(at, scale(&round(&up, &y, f[0] + PI / 2.0), -1.0), out));
            }
            if phi.full || i + 1 < n_phi {
                planes.push(plane(at, round(&up, &y, f[1] + PI / 2.0), out));
            }
            if !line && f[1] - f[0] < PI / 2.0 {
                // The path may come round again: what is further off than the space is from this stretch is another's. A model's floors are
                // all `over` has of it, and people on its outside stand beyond them.
                let room = if inward { super::gravity::MIDDLE_FROM_FT } else { 0.0 };
                planes.push(plane(add_scaled(&at, &m, reach + room + 1.0 + length(&sub(&pm, &at))), m, 0.0));
            }
            let key = if n_s > 1 { format!("a{}.s{}.w{}", area + 1, j + 1, i + 1) } else { format!("a{}.w{}", area + 1, i + 1) };
            let grid = Grid::Wedge { ends, cuts: [t0, t1], x: up, y, phi: f };
            let open = [[!phi.full && i == 0, !phi.full && i + 1 == n_phi], [!whole && j == 0, !whole && j + 1 == n_s]];
            cells.push(Patch { key, up: Some(if inward { m } else { scale(&m, -1.0) }), sides: planes, area, middle: at, grid: Some(grid), open, made: None });
        }
    }
    let core = if line {
        let y = cross(&up, &unit_recip_or_zero(&col(frame, 0)));
        Core::Planes(col(frame, 3), (0..sides).map(|k| round(&up, &y, TURN * (k as f64 + 0.5) / sides as f64)).collect())
    } else {
        Core::Rings(rings, whole)
    };
    let round_middle = !inward && (held || phi.full || near < super::gravity::MIDDLE_FROM_FT);
    Ok(Cells { cells, round_middle, core, notes })
}

fn round_at(up: &Vec3, way: &Vec3, phi: f64) -> Vec3 {
    round(up, &cross(up, way), phi)
}

fn ball(at: &Vec3, inward: bool, turn: f64, over: &Over, together: &[Together], area: usize) -> Cells {
    let ways: Vec<Vec3> = over.tris.iter().flatten().map(|p| sub(p, at)).filter(|d| length(d) > 1e-3).map(|d| unit_recip_or_zero(&d)).collect();
    let near = over.tris.iter().flatten().map(|p| length(&sub(p, at))).fold(f64::INFINITY, f64::min);
    let reach = over.tris.iter().flatten().map(|p| length(&sub(p, at))).fold(1.0, f64::max);
    let held = (over.holds)(at);
    let mean = ways.iter().fold([0.0; 3], |s, w| add(&s, w));
    let z = unit_recip_or_zero(&mean);
    let part = !held && length(&mean) > 1e-6 && ways.iter().all(|w| dot(w, &z) > 0.72);
    // A room on one side of the ball is cut about its own middle; one all round by the six sides of a cube.
    let frames: Vec<[Vec3; 3]> = if part {
        let x = unit_across(&z);
        vec![[x, cross(&z, &x), z]]
    } else {
        cube().to_vec()
    };
    let out = overlap_ft(turn) / 2.0;
    let mut cells = vec![];
    for (side, f) in frames.iter().enumerate() {
        let angles = |p: &Vec3| -> Option<[f64; 2]> {
            let d = sub(p, at);
            let h = dot(&d, &f[2]);
            (h > 1e-9).then(|| [atan2(dot(&d, &f[0]), h), atan2(dot(&d, &f[1]), h)])
        };
        let mut b: [Vec<f64>; 2] = [0, 1].map(|k| {
            let s = if part {
                let (lo, hi) = over.tris.iter().flatten().filter_map(angles).fold((f64::INFINITY, f64::NEG_INFINITY), |r, a| (r.0.min(a[k]), r.1.max(a[k])));
                Spread { start: lo, span: hi - lo, full: false }
            } else {
                Spread { start: -PI / 4.0, span: PI / 2.0, full: false }
            };
            equal(&s, turn)
        });
        for (k, b) in b.iter_mut().enumerate() {
            let pairs: Vec<[f64; 2]> = together
                .iter()
                .filter_map(|t| {
                    let (p, q) = (angles(&t.at)?, angles(&t.with)?);
                    let here = part || [p, q].iter().flatten().all(|a| a.abs() <= PI / 4.0);
                    here.then_some([p[k], q[k]])
                })
                .collect();
            give_way(b, false, &pairs, CLEAR_FT / reach.max(4.0), |_| turn / 2.0);
        }
        let (n, m) = (b[0].len() - 1, b[1].len() - 1);
        for i in 0..n {
            for j in 0..m {
                let (a, c) = ([b[0][i], b[0][i + 1]], [b[1][j], b[1][j + 1]]);
                // The border at an angle on one axis: the plane through the other axis.
                let wall = |k: usize, a: f64, s: f64| plane(*at, scale(&add_scaled(&scale(&f[k], cos(a)), &f[2], -sin(a)), s), out);
                let mut planes = vec![];
                for (on, w) in [(!part || i > 0, wall(0, a[0], -1.0)), (!part || i + 1 < n, wall(0, a[1], 1.0)), (!part || j > 0, wall(1, c[0], -1.0)), (!part || j + 1 < m, wall(1, c[1], 1.0))] {
                    if on {
                        planes.push(w);
                    }
                }
                let grid = Grid::Ball { at: *at, axes: *f, a, b: c };
                let d = grid.ray(0.5, 0.5).1;
                let key = if part { format!("a{}.b{}.{}", area + 1, i + 1, j + 1) } else { format!("a{}.b{}.{}.{}", area + 1, side + 1, i + 1, j + 1) };
                let open = [[part && i == 0, part && i + 1 == n], [part && j == 0, part && j + 1 == m]];
                cells.push(Patch { key, up: Some(if inward { d } else { scale(&d, -1.0) }), sides: planes, area, middle: *at, grid: Some(grid), open, made: None });
            }
        }
    }
    // The middle takes one side for each cell, or for each few where cells are many.
    let n = (PI / 2.0 / turn - 1e-6).ceil().max(1.0) as usize;
    let n = (1..=n).rev().find(|k| n.is_multiple_of(*k) && 6 * k * k <= 64).filter(|k| *k > 1 || n == 1).unwrap_or(n.min(3)).max(2);
    let mut ways = vec![];
    for f in cube() {
        for i in 0..n {
            for j in 0..n {
                let a = |i: usize| tan(-PI / 4.0 + PI / 2.0 * (i as f64 + 0.5) / n as f64);
                ways.push(unit_recip_or_zero(&add_scaled(&add_scaled(&f[2], &f[0], a(i)), &f[1], a(j))));
            }
        }
    }
    let round_middle = !inward && (held || !part || near < super::gravity::MIDDLE_FROM_FT);
    Cells { cells, round_middle, core: Core::Planes(*at, ways), notes: vec![] }
}

/// The six sides of a cube, each a frame with +z out of it.
fn cube() -> [[Vec3; 3]; 6] {
    let [x, y, z]: [Vec3; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let n = |v: &Vec3| scale(v, -1.0);
    [[x, y, z], [n(&x), y, n(&z)], [y, z, x], [n(&y), z, n(&x)], [z, x, y], [n(&z), x, n(&y)]]
}
