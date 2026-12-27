// SPDX-License-Identifier: MIT
//! What is wrong where two solids meet: a thin tongue or a tooth of one that comes out of the other, and faces of the two that lie in
//! one plane over each other, which flicker in the game.
//!
//! An ordinary corner is none, though it is sharp: where a fin leaves a hull the two part for good, and a tongue comes back.
//!
//! Neither the angle between the two surfaces nor the turns of the line where they cross tell the one from the other. Two shapes do:
//! - **A step that runs out** (`steps`). Along the line one part's surface bends in and out again within a few feet, and the face between the two
//!   bends narrows to a point away from the join: a loft with a jump between two sections, or a rounded end whose faces were cut up unevenly. A
//!   step that was meant keeps its width, and a corner bends one way only.
//! - **A bit that comes through** (`through`). The line runs round a small place where one part, most of which lies deeper, comes out of the
//!   other and ends in an edge or a point. A rib, a plate or a pipe has a top as wide as its foot, and a fin goes on.

use crate::build::hull::kernel::inside2;
use crate::checks::kept::{Kept, ALWAYS};
use crate::format::parts::PartId;
use crate::geometry::coplanar::{coplanar_cos, COPLANAR_GAP_FT, COPLANAR_MIN_AREA_FT2};
use crate::geometry::joins::cross::{crossings, ordered, Crossing};
use crate::geometry::joins::place::open_ways;
use crate::geometry::joins::solid::Solid;
use crate::geometry::rasterise::{fuzzy_eq, mesh_tris, Tri};
use crate::geometry::voids::FuzzyWeld;
use crate::geometry::walls::{boxes_meet, in_box, skin_distance, skin_segment_hits, Skin};
use crate::js::jsmath::atan2;
use crate::js::jsnum::{js_max, js_min};
use crate::vec3::{add, add_scaled, area_twice, box_of, clamp01, cross, cross2, distance, dot, length, newell, scale, sub, unit_across, unit_recip_over, unit_square_to, Bounds, Vec2, Vec3};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::f64::consts::PI;
use std::sync::Arc;

// ------------------------------------------------------------------ what counts (all by choice, tried on ships of many builders)

/// A step's two bends: each at least this sharp, in degrees, and none a knife's edge.
const BEND_DEG: [f64; 2] = [20.0, 150.0];
/// How wide a step is along the line, in feet.
const STEP_FT: [f64; 2] = [0.1, 4.0];
/// Steps no further apart than this along the line are one fault.
const STEPS_APART_FT: f64 = 6.0;
/// A tongue is this many times as long as it is wide, and a step that runs out is at least `RUN_FT` long.
const LONG: f64 = 3.0;
const RUN_FT: f64 = 3.0;
/// The two edges of a step that runs out end within this share of its width of each other.
const POINT_SHARE: f64 = 0.3;

/// What comes through is at most this wide and stands out at most this far, in feet; what is larger was meant.
const THROUGH_FT: f64 = 1.5;
/// It is at least this wide, this long and this high.
const THROUGH_LEAST_FT: [f64; 3] = [0.02, 0.3, 0.05];
/// The part goes on below the surface for this many times as far as it stands out.
const DEEPER: f64 = 3.0;
/// Its mean height is at most this share of its greatest: half for an edge, a third for a point, 1 for a flat top, 0.79 for a pipe let in by half.
const POINTED: f64 = 0.62;
/// It is no needle: at most this many times as high as it is long.
const NEEDLE: f64 = 4.0;
/// Points of one part no further apart than this stand in one row.
const ROW_FT: f64 = 5.0;
/// The most corners a bit that comes through has.
const CORNERS_MAX: usize = 2000;

/// The least area two faces in one plane share for it to be told, in square feet.
const PLANE_MIN_FT2: f64 = 0.1;
/// Faces in one plane no further apart than this are one place.
const PLANE_APART_FT: f64 = 1.0;
/// Of two parts with more pieces in one plane than this the largest are looked at.
const PLANE_PIECES_MAX: usize = 2000;

named! {
    /// What is wrong at a join.
    pub enum JoinFaultKind {
        /// A thin sheet or spike of `part` that sticks out of `of`, longer than it is wide.
        Tongue = "tongue",
        /// One or a row of small points of `part` through the surface of `of`.
        Teeth = "teeth",
        /// Faces of the two in one plane, one over the other, facing the same way.
        SamePlane = "same-plane",
    }
}

/// One fault at a join. Feet, in the ship's coordinates.
#[derive(Clone, Debug)]
pub struct JoinFault {
    pub kind: JoinFaultKind,
    /// The part that sticks out; of two in one plane, the lower number.
    pub part: PartId,
    /// The part it sticks out of.
    pub of: PartId,
    /// A point on the fault, in its middle: where to look.
    pub at: Vec3,
    /// How long it is, how wide, and how far it stands out. Of a row of teeth: how long the row is, and the most that one of them is wide and stands
    /// out. In one plane: the area's longer and shorter side, and 0.
    pub size_ft: [f64; 3],
    pub box_: Bounds,
    /// How many teeth; 1 for the others.
    pub count: u32,
}

/// What is wrong where `a` and `b` meet, the largest first. It depends on the shapes of the two alone, so the answer can be kept by them.
/// Nothing for two whose boxes are apart, for one wholly inside the other, and for one that isn't closed. The same for (b, a).
pub fn faults_between(a: &Solid, b: &Solid) -> Vec<JoinFault> {
    let (a, b) = ordered(a, b);
    if a.part == b.part || !a.closed || !b.closed || !boxes_meet(a.box_, b.box_, Some(COPLANAR_GAP_FT)) {
        return vec![];
    }
    let lines = crossings(a, b);
    let mut found = vec![];
    for (join, side) in [(Join { part: a, of: b }, 0), (Join { part: b, of: a }, 1)] {
        lines.iter().for_each(|l| join.steps(l, side, &mut found));
        found.extend(join.through(&lines, side));
    }
    largest_first(&mut found);
    // Where the two are uneven against each other each may stick out of the other: one place is told once.
    let mut out: Vec<JoinFault> = vec![];
    for f in found {
        if !out.iter().any(|o| o.part != f.part && in_box(o.box_, &f.at, Some(1.0))) {
            out.push(f);
        }
    }
    out.extend(same_plane(a, b));
    largest_first(&mut out);
    out
}

fn largest_first(faults: &mut [JoinFault]) {
    let size = |f: &JoinFault| f.size_ft[0] * js_max(f.size_ft[1], f.size_ft[2]);
    faults.sort_by(|x, y| size(y).partial_cmp(&size(x)).unwrap_or(Ordering::Equal));
}

/// Whether a fault can be seen from outside the ship: not where it is shut in by what hides it (drawn.rs `hiders_of`).
pub fn seen_outside(fault: &JoinFault, hiders: &[Skin]) -> bool {
    // One way alone may be a crack between two parts.
    open_ways(&fault.at, hiders, 2).len() > 1
}

/// Two solids, looked at for what of the first sticks out of the second.
struct Join<'a> {
    part: &'a Solid,
    of: &'a Solid,
}

// ------------------------------------------------------------------ steps that run out

/// Where an edge of the part passes through the other's surface, and the part bends there.
struct Bend {
    /// How far along the line, and where.
    ft: f64,
    p: Vec3,
    /// An edge that stands out, and not a valley.
    ridge: bool,
    deg: f64,
    /// The part's triangle past the edge, either way along the line.
    beside: [u32; 2],
    /// The end of the edge that lies out of the other part.
    end: Vec3,
}

/// The face of the part between two bends that go opposite ways.
struct Step {
    from: f64,
    wide: f64,
    /// How far one of its edges stands over the surface past the other.
    high: f64,
    /// For one that runs out to a point: how far off that is, and the ends of its two edges.
    run: Option<(f64, [Vec3; 2])>,
    /// Which of the bends is its ridge.
    ridge: usize,
}

impl Join<'_> {
    fn bends(&self, line: &Crossing, side: usize) -> Vec<Bend> {
        let mut out = vec![];
        for (k, s, t) in line.bends() {
            let beside = [s.on[side], t.on[side]];
            if beside[0] == beside[1] {
                continue;
            }
            let (n, m) = (self.part.outward(beside[0]), self.part.outward(beside[1]));
            let deg = atan2(length(&cross(&n, &m)), dot(&n, &m)) * 180.0 / PI;
            if deg < BEND_DEG[0] {
                continue;
            }
            // Past a ridge the next face falls away from this one's plane.
            let far = self.part.tri(beside[1]).iter().map(|q| dot(&sub(q, &s.b), &n)).fold(0.0, |far: f64, h| if h.abs() > far.abs() { h } else { far });
            let t = self.part.tri(beside[0]);
            let (e, _) = self.part.edge_at(beside[0], &s.b);
            let (c, d) = (t[e], t[(e + 1) % 3]);
            let end = if dot(&sub(&d, &c), &self.of.outward(s.on[1 - side])) > 0.0 { d } else { c };
            out.push(Bend { ft: line.at[k + 1], p: s.b, ridge: far < 0.0, deg, beside, end });
        }
        out
    }

    fn steps(&self, line: &Crossing, side: usize, out: &mut Vec<JoinFault>) {
        let bends = self.bends(line, side);
        let whole = line.length();
        // Along a closed line what lies before the start comes after the end.
        let ahead = |from: f64, to: f64| if to < from { to + whole - from } else { to - from };
        let mut rows: Vec<Vec<Step>> = vec![];
        for k in 0..if line.closed { bends.len() } else { bends.len().saturating_sub(1) } {
            let l = (k + 1) % bends.len();
            let (u, v) = (&bends[k], &bends[l]);
            let wide = ahead(u.ft, v.ft);
            if u.ridge == v.ridge || u.deg > BEND_DEG[1] || v.deg > BEND_DEG[1] || wide < STEP_FT[0] || wide > STEP_FT[1] {
                continue;
            }
            let (high, valley, past, ridge) = if u.ridge { (u, v, v.beside[1], k) } else { (v, u, u.beside[0], l) };
            let reach = js_min(distance(&u.p, &u.end), distance(&v.p, &v.end));
            let runs_out = distance(&u.end, &v.end) < POINT_SHARE * wide && reach >= LONG * wide && reach >= RUN_FT;
            let step = Step {
                from: u.ft,
                wide,
                high: dot(&sub(&high.p, &valley.p), &self.part.outward(past)).abs(),
                run: runs_out.then_some((reach, [u.end, v.end])),
                ridge,
            };
            match rows.last_mut().filter(|r| r.last().is_some_and(|s| step.from - (s.from + s.wide) <= STEPS_APART_FT)) {
                Some(row) => row.push(step),
                None => rows.push(vec![step]),
            }
        }
        // A row over the start of a closed line.
        if let [first, .., last] = &rows[..] {
            if line.closed && last.last().zip(first.first()).is_some_and(|(s, f)| ahead(s.from, f.from) - s.wide <= STEPS_APART_FT) {
                let mut joined = rows.pop().unwrap_or_default();
                joined.append(&mut rows[0]);
                rows[0] = joined;
            }
        }
        for row in &rows {
            let (Some(first), Some(last)) = (row.first(), row.last()) else { continue };
            let reach = row.iter().filter_map(|s| s.run.as_ref()).fold(0.0, |r, x| js_max(r, x.0));
            if reach == 0.0 {
                continue;
            }
            let wide = ahead(first.from, last.from) + last.wide;
            let most = |of: fn(&Step) -> f64| row.iter().fold(0.0, |m, s| js_max(m, of(s)));
            let tongue = reach >= LONG * wide;
            let high = most(|s| s.high);
            let ends = row.iter().filter_map(|s| s.run.as_ref()).flat_map(|r| r.1);
            let on_line = row.iter().flat_map(|s| [s.from, s.from + s.wide]).map(|ft| line.point(ft));
            let at = line.point(first.from + wide / 2.0);
            let points: Vec<Vec3> = ends.chain(on_line).chain([at]).collect();
            out.extend(box_of(&points).map(|box_| JoinFault {
                kind: if tongue { JoinFaultKind::Tongue } else { JoinFaultKind::Teeth },
                part: self.part.part,
                of: self.of.part,
                at,
                size_ft: if tongue { [reach, wide, high] } else { [wide, most(|s| s.wide), high] },
                box_,
                count: if tongue { 1 } else { row.iter().map(|s| s.ridge).collect::<HashSet<_>>().len() as u32 },
            }));
        }
    }
}

// ------------------------------------------------------------------ bits that come through

/// A shape's corners, each place once, and which of them an edge joins.
struct Net {
    ids: Vec<[u32; 3]>,
    at: Vec<Vec3>,
    next: Vec<Vec<u32>>,
}

static NETS: Kept<Arc<Net>> = Kept::new(500);

impl Net {
    fn of(s: &Solid) -> Arc<Net> {
        let rev = s.mesh.shape.rev;
        NETS.get(rev, ALWAYS).unwrap_or_else(|| {
            let mut weld = FuzzyWeld::default();
            let ids: Vec<[u32; 3]> = mesh_tris(&s.mesh).map(|t| t.map(|p| weld.id_lowest(&p))).collect();
            let mut next = vec![vec![]; weld.count()];
            for t in &ids {
                for k in 0..3 {
                    next[t[k] as usize].extend([t[(k + 1) % 3], t[(k + 2) % 3]]);
                }
            }
            next.iter_mut().for_each(|l: &mut Vec<u32>| {
                l.sort_unstable();
                l.dedup();
            });
            let net = Arc::new(Net { ids, at: (0..weld.count()).map(|i| weld.at(i as u32)).collect(), next });
            NETS.put(rev, ALWAYS, net.clone());
            net
        })
    }

    /// What can be reached from some corners by edges that `open` lets pass. None past `most` corners, or where `stop` says so.
    fn reached(&self, from: &[u32], most: usize, open: impl Fn(u32, u32) -> bool, mut stop: impl FnMut(u32) -> bool) -> Option<Vec<u32>> {
        let mut seen: HashSet<u32> = from.iter().copied().collect();
        let mut all: Vec<u32> = seen.iter().copied().collect();
        all.sort_unstable();
        let mut k = 0;
        while k < all.len() {
            let v = all[k];
            if all.len() > most || stop(v) {
                return None;
            }
            for w in &self.next[v as usize] {
                if !seen.contains(w) && open(v, *w) {
                    seen.insert(*w);
                    all.push(*w);
                }
            }
            k += 1;
        }
        Some(all)
    }
}

/// Where a line passes over an edge of the part.
struct Pass {
    /// How far along the edge, from its lower corner.
    share: f64,
    line: usize,
    /// Whether the edge goes into the other part there, from its lower corner on.
    enters: bool,
}

/// The place a closed line runs round, flat enough to measure.
struct Foot {
    points: Vec<Vec3>,
    middle: Vec3,
    normal: Vec3,
    long: f64,
    wide: f64,
}

/// The foot of what may come through at a line: closed, and narrow. Its sides are those of the rectangle as long round and as large.
fn foot_of(line: &Crossing) -> Option<Foot> {
    let points: Vec<Vec3> = line.pieces.iter().filter(|_| line.closed).map(|p| p.a).collect();
    let first = points.first()?;
    // From one of its own points on, as far from the ship's origin the sums would lose the last digits.
    let own: Vec<Vec3> = points.iter().map(|p| sub(p, first)).collect();
    let twice = newell(&own);
    let normal = unit_recip_over(&twice, length(&twice), 1e-9)?;
    let (area, half) = (length(&twice) / 2.0, line.length() / 2.0);
    let left = half * half / 4.0 - area;
    let long = if left > 0.0 { half / 2.0 + left.sqrt() } else { area.sqrt() };
    let wide = area / long;
    let middle = add_scaled(first, &own.iter().fold([0.0; 3], |s, p| add(&s, p)), 1.0 / own.len() as f64);
    (wide >= THROUGH_LEAST_FT[0] && wide <= THROUGH_FT && long >= THROUGH_LEAST_FT[1]).then_some(Foot { points, middle, normal, long, wide })
}

impl Join<'_> {
    fn through(&self, lines: &[Crossing], side: usize) -> Vec<JoinFault> {
        let feet: Vec<(usize, Foot)> = lines.iter().enumerate().filter_map(|(i, l)| Some((i, foot_of(l)?))).collect();
        if feet.is_empty() {
            return vec![];
        }
        let net = Net::of(self.part);
        let passes = self.passes(&net, lines, side);
        // The corners out of the other part that each line has beside it, and the lines beside a corner.
        let mut beside: HashMap<usize, Vec<u32>> = HashMap::new();
        let mut lines_at: HashMap<u32, Vec<usize>> = HashMap::new();
        for (edge, l) in &passes {
            let (first, last) = (l.first().filter(|p| p.enters).map(|p| (edge[0], p.line)), l.last().filter(|p| !p.enters).map(|p| (edge[1], p.line)));
            for (v, line) in first.into_iter().chain(last) {
                beside.entry(line).or_default().push(v);
                lines_at.entry(v).or_default().push(line);
            }
        }
        let bits = feet.iter().filter_map(|(line, foot)| {
            let alone = |v: &u32| lines_at.get(v).is_none_or(|l| l.iter().all(|x| x == line));
            let mut high = 0.0;
            let corners = net.reached(beside.get(line)?, CORNERS_MAX, |v, w| !passes.contains_key(&[v.min(w), v.max(w)]), |v| {
                high = js_max(high, skin_distance(&self.of.skin, &net.at[v as usize], THROUGH_FT));
                high >= THROUGH_FT || !alone(&v)
            })?;
            self.bit(&net, foot, &corners, high)
        });
        self.rows(bits.collect())
    }

    /// Where the lines pass over the part's edges, by an edge's two corners, the lower first; in order from there.
    fn passes(&self, net: &Net, lines: &[Crossing], side: usize) -> BTreeMap<[u32; 2], Vec<Pass>> {
        let mut out: BTreeMap<[u32; 2], Vec<Pass>> = BTreeMap::new();
        for (line, l) in lines.iter().enumerate() {
            for (_, s, t) in l.bends().filter(|(_, s, t)| s.on[side] != t.on[side]) {
                let up = self.of.outward(s.on[1 - side]);
                for tri in [s.on[side], t.on[side]] {
                    let (k, share) = self.part.edge_at(tri, &s.b);
                    let ids = net.ids[tri as usize];
                    let (a, b) = (ids[k], ids[(k + 1) % 3]);
                    if a == b {
                        continue;
                    }
                    let (low, high, share) = if a < b { (a, b, share) } else { (b, a, 1.0 - share) };
                    let enters = dot(&sub(&net.at[high as usize], &net.at[low as usize]), &up) < 0.0;
                    out.entry([low, high]).or_default().push(Pass { share, line, enters });
                }
            }
        }
        out.values_mut().for_each(|l| l.sort_by(|x, y| x.share.partial_cmp(&y.share).unwrap_or(Ordering::Equal)));
        out
    }

    /// What comes through over a foot, with its corners and how high it stands; None for what was meant so.
    fn bit(&self, net: &Net, foot: &Foot, corners: &[u32], high: f64) -> Option<JoinFault> {
        if high < THROUGH_LEAST_FT[2] || high > NEEDLE * foot.long {
            return None;
        }
        let over = |v: &u32| dot(&sub(&net.at[*v as usize], &foot.middle), &foot.normal);
        let up = if corners.iter().map(over).sum::<f64>() < 0.0 { scale(&foot.normal, -1.0) } else { foot.normal };
        // How far down the piece of the part goes that it belongs to.
        let piece = net.reached(corners, usize::MAX, |_, _| true, |_| false)?;
        let deep = piece.iter().fold(0.0, |d, v| js_max(d, -dot(&sub(&net.at[*v as usize], &foot.middle), &up)));
        if deep < DEEPER * high {
            return None;
        }
        // Its heights, over a grid as long as the foot.
        let far = foot.points.iter().fold(&foot.points[0], |f, p| if distance(p, &foot.middle) > distance(f, &foot.middle) { p } else { f });
        let u = unit_square_to(&sub(far, &foot.middle), &up);
        let v = cross(&up, &u);
        let flat: Vec<Vec2> = foot.points.iter().map(|p| sub(p, &foot.middle)).map(|p| [dot(&p, &u), dot(&p, &v)]).collect();
        let around = box_of(&flat.iter().map(|p| [p[0], p[1], 0.0]).collect::<Vec<_>>())?;
        const GRID: [u32; 2] = [40, 16];
        let place = |k: usize, i: u32| around.min[k] + (around.max[k] - around.min[k]) * (f64::from(i) + 0.5) / f64::from(GRID[k]);
        let (mut sum, mut count, mut top) = (0.0, 0.0, 0.0);
        let mut at: Option<(f64, Vec3)> = None;
        for q in (0..GRID[0]).flat_map(|i| (0..GRID[1]).map(move |j| (i, j))).map(|(i, j)| [place(0, i), place(1, j)]) {
            if !inside2(&q, &flat) {
                continue;
            }
            let p = add_scaled(&add_scaled(&foot.middle, &u, q[0]), &v, q[1]);
            let reach = 4.0 * THROUGH_FT;
            let mut first = f64::INFINITY;
            skin_segment_hits(&self.part.skin, &p, &add_scaled(&p, &up, reach), true, |t, _| {
                if t * reach > 1e-6 && t < first {
                    first = t;
                }
            });
            if !first.is_finite() {
                continue;
            }
            let height = first * reach;
            sum += height;
            count += 1.0;
            top = js_max(top, height);
            let off = q[0] * q[0] + q[1] * q[1];
            if at.is_none_or(|a| off < a.0) {
                at = Some((off, add_scaled(&p, &up, height)));
            }
        }
        if !(sum < POINTED * top * count) {
            return None;
        }
        let points = foot.points.iter().chain(corners.iter().map(|v| &net.at[*v as usize]));
        Some(JoinFault {
            kind: if foot.long >= LONG * foot.wide { JoinFaultKind::Tongue } else { JoinFaultKind::Teeth },
            part: self.part.part,
            of: self.of.part,
            at: at?.1,
            size_ft: [foot.long, foot.wide, high],
            box_: box_of(points)?,
            count: 1,
        })
    }

    /// Bits beside each other as one row of teeth.
    fn rows(&self, bits: Vec<JoinFault>) -> Vec<JoinFault> {
        let rows = groups(bits.len(), |i, j| boxes_meet(bits[i].box_, bits[j].box_, Some(ROW_FT)));
        let one = |row: Vec<usize>| {
            let bits: Vec<&JoinFault> = row.iter().map(|i| &bits[*i]).collect();
            if let [bit] = bits[..] {
                return Some(bit.clone());
            }
            let box_ = box_of(bits.iter().flat_map(|b| [&b.box_.min, &b.box_.max]))?;
            let most = |k: usize| bits.iter().fold(0.0, |m, b| js_max(m, b.size_ft[k]));
            let apart = bits.iter().flat_map(|a| bits.iter().map(|b| distance(&a.at, &b.at))).fold(0.0, js_max);
            let middle = crate::vec3::mid(&box_.min, &box_.max);
            let at = bits.iter().map(|b| b.at).fold(bits[0].at, |m, p| if distance(&p, &middle) < distance(&m, &middle) { p } else { m });
            Some(JoinFault { kind: JoinFaultKind::Teeth, part: self.part.part, of: self.of.part, at, size_ft: [apart + most(0), most(1), most(2)], box_, count: bits.len() as u32 })
        };
        rows.into_iter().filter_map(one).collect()
    }
}

/// The numbers under `n` in groups: two that are `near`, and what is near one of them, are together.
fn groups(n: usize, near: impl Fn(usize, usize) -> bool) -> Vec<Vec<usize>> {
    let mut left: Vec<usize> = (0..n).collect();
    let mut out = vec![];
    while let Some(first) = left.first().copied() {
        left.remove(0);
        let mut group = vec![first];
        let mut k = 0;
        while k < group.len() {
            let i = group[k];
            left.retain(|j| {
                let joins = near(i, *j);
                if joins {
                    group.push(*j);
                }
                !joins
            });
            k += 1;
        }
        group.sort_unstable();
        out.push(group);
    }
    out
}

// ------------------------------------------------------------------ faces in one plane

/// What a triangle of each solid share, in one plane.
struct Shared {
    /// On the plane, in the ship's coordinates.
    points: Vec<Vec3>,
    normal: Vec3,
    area: f64,
    box_: Bounds,
}

/// What of a polygon lies in a triangle; both counter-clockwise.
fn within(mut poly: Vec<Vec2>, t: &[Vec2; 3]) -> Vec<Vec2> {
    for k in 0..3 {
        let (a, b) = (t[k], t[(k + 1) % 3]);
        let side = |p: &Vec2| cross2(&[b[0] - a[0], b[1] - a[1]], &[p[0] - a[0], p[1] - a[1]]);
        let mut out = Vec::with_capacity(poly.len() + 1);
        for (i, p) in poly.iter().enumerate() {
            let q = &poly[(i + 1) % poly.len()];
            let (sp, sq) = (side(p), side(q));
            if sp >= 0.0 {
                out.push(*p);
            }
            if (sp >= 0.0) != (sq >= 0.0) {
                let f = sp / (sp - sq);
                out.push([p[0] + (q[0] - p[0]) * f, p[1] + (q[1] - p[1]) * f]);
            }
        }
        poly = out;
    }
    poly
}

fn overlap(t: &Tri, n: &Vec3, u: &Tri, m: &Vec3) -> Option<Shared> {
    // The same triangle twice doesn't flicker: the first one drawn wins everywhere (coplanar.rs).
    if t.iter().all(|p| u.iter().any(|q| fuzzy_eq(p, q))) {
        return None;
    }
    let x = unit_square_to(&sub(&t[1], &t[0]), n);
    let y = cross(n, &x);
    let flat = |s: &Tri| {
        let mut f = s.map(|p| sub(&p, &t[0])).map(|p| [dot(&p, &x), dot(&p, &y)]);
        if area_twice(&f) < 0.0 {
            f.swap(1, 2);
        }
        f
    };
    let poly = within(flat(u).to_vec(), &flat(t));
    let area = area_twice(&poly) / 2.0;
    if poly.len() < 3 || !(area > COPLANAR_MIN_AREA_FT2) {
        return None;
    }
    let points: Vec<Vec3> = poly.iter().map(|q| add_scaled(&add_scaled(&t[0], &x, q[0]), &y, q[1])).collect();
    let level = points.iter().all(|p| dot(&sub(p, &u[0]), m).abs() <= COPLANAR_GAP_FT);
    let box_ = box_of(&points)?;
    level.then_some(Shared { points, normal: *n, area, box_ })
}

/// Where faces of the two lie in one plane over each other and face the same way, a piece for every two triangles, the largest first.
fn shared_faces(a: &Solid, b: &Solid) -> Vec<Shared> {
    let cos = coplanar_cos();
    let mut all: Vec<Shared> = vec![];
    a.pairs(b, COPLANAR_GAP_FT, |i, j| {
        let (n, m) = (a.outward(i), b.outward(j));
        if dot(&n, &m) >= cos {
            all.extend(overlap(&a.tri(i), &n, &b.tri(j), &m));
        }
    });
    all.sort_by(|x, y| y.area.partial_cmp(&x.area).unwrap_or(Ordering::Equal));
    all.truncate(PLANE_PIECES_MAX);
    all
}

/// The places with such faces. Of open parts too, unlike `faults_between`.
pub(super) fn same_plane(a: &Solid, b: &Solid) -> Vec<JoinFault> {
    let (a, b) = ordered(a, b);
    let cos = coplanar_cos();
    let all = shared_faces(a, b);
    let together = |i: usize, j: usize| {
        let (x, y) = (&all[i], &all[j]);
        boxes_meet(x.box_, y.box_, Some(PLANE_APART_FT)) && dot(&x.normal, &y.normal) >= cos
    };
    groups(all.len(), together).into_iter().filter_map(|g| told_plane(a, b, &g.iter().map(|i| &all[*i]).collect::<Vec<_>>())).collect()
}

/// The place of a piece nearest to a point in its plane.
fn nearest_in(s: &Shared, p: &Vec3) -> Vec3 {
    let sides = || s.points.iter().zip(s.points.iter().cycle().skip(1));
    let turn = |(a, b): (&Vec3, &Vec3)| dot(&cross(&sub(b, a), &sub(p, a)), &s.normal);
    if sides().all(|e| turn(e) >= -1e-9) || sides().all(|e| turn(e) <= 1e-9) {
        return *p;
    }
    let foot = |(a, b): (&Vec3, &Vec3)| {
        let along = sub(b, a);
        let whole = dot(&along, &along);
        if whole > 0.0 { add_scaled(a, &along, clamp01(dot(&sub(p, a), &along) / whole)) } else { *a }
    };
    sides().map(foot).fold(s.points[0], |m, q| if distance(&q, p) < distance(&m, p) { q } else { m })
}

/// The most lines `hatching` gives.
const HATCH_MAX: usize = 600;

/// Lines over all faces of the two that lie in one plane, `step` feet apart, for a picture; a little off the faces.
pub(super) fn hatching(a: &Solid, b: &Solid, step: f64) -> Vec<Vec<Vec3>> {
    let (a, b) = ordered(a, b);
    let mut out = vec![];
    for s in shared_faces(a, b) {
        // The same lines on every piece of a plane, so that they run on from one to the next.
        let u = unit_across(&s.normal);
        let v = cross(&s.normal, &u);
        let across = unit_recip_over(&add(&u, &v), 2f64.sqrt(), 0.0).unwrap_or(u);
        let far: Vec<f64> = s.points.iter().map(|p| dot(p, &across)).collect();
        let (lo, hi) = far.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| (js_min(lo, *x), js_max(hi, *x)));
        let mut k = (lo / step).ceil();
        while k * step <= hi {
            let at = k * step;
            let n = far.len();
            let ends: Vec<Vec3> = (0..n)
                .map(|i| (i, (i + 1) % n))
                .filter(|(i, j)| (far[*i] > at) != (far[*j] > at))
                .map(|(i, j)| crate::vec3::lerp(&s.points[i], &s.points[j], (at - far[i]) / (far[j] - far[i])))
                .map(|p| add_scaled(&p, &s.normal, step * 0.05))
                .collect();
            if ends.len() == 2 {
                out.push(ends);
                if out.len() == HATCH_MAX {
                    return out;
                }
            }
            k += 1.0;
        }
    }
    out
}

/// One such place, with the sides of the rectangle that spreads as far: a rectangle's own.
fn told_plane(a: &Solid, b: &Solid, shared: &[&Shared]) -> Option<JoinFault> {
    let area = shared.iter().map(|s| s.area).sum::<f64>();
    let first = shared.first().filter(|_| area >= PLANE_MIN_FT2)?;
    let u = unit_square_to(&sub(&first.points[1], &first.points[0]), &first.normal);
    let v = cross(&first.normal, &u);
    let on = |p: &Vec3| -> Vec2 {
        let p = sub(p, &first.points[0]);
        [dot(&p, &u), dot(&p, &v)]
    };
    // The area's middle and spread, summed over triangles.
    let (mut whole, mut mean, mut spread) = (0.0, [0.0; 2], [0.0; 3]);
    for s in shared {
        let p: Vec<Vec2> = s.points.iter().map(on).collect();
        for k in 1..p.len() - 1 {
            let t = [p[0], p[k], p[k + 1]];
            let size = area_twice(&t).abs() / 2.0;
            let sum: Vec2 = [0, 1].map(|c| t[0][c] + t[1][c] + t[2][c]);
            let square = |c: usize, d: usize| size / 12.0 * (t.iter().map(|q| q[c] * q[d]).sum::<f64>() + sum[c] * sum[d]);
            whole += size;
            mean = [mean[0] + size * sum[0] / 3.0, mean[1] + size * sum[1] / 3.0];
            spread = [spread[0] + square(0, 0), spread[1] + square(1, 1), spread[2] + square(0, 1)];
        }
    }
    if !(whole > 0.0) {
        return None;
    }
    let mean = mean.map(|x| x / whole);
    let (xx, yy, xy) = (spread[0] / whole - mean[0] * mean[0], spread[1] / whole - mean[1] * mean[1], spread[2] / whole - mean[0] * mean[1]);
    let (half, off) = ((xx + yy) / 2.0, ((xx - yy) * (xx - yy) / 4.0 + xy * xy).sqrt());
    let side = |x: f64| (12.0 * js_max(x, 0.0)).sqrt();
    // Its middle, or the place nearest to there when that lies beside it.
    let middle = add_scaled(&add_scaled(&first.points[0], &u, mean[0]), &v, mean[1]);
    let at = shared.iter().map(|s| nearest_in(s, &middle)).fold(None, |m: Option<Vec3>, p| m.filter(|m| distance(m, &middle) <= distance(&p, &middle)).or(Some(p)))?;
    let box_ = box_of(shared.iter().flat_map(|s| &s.points))?;
    Some(JoinFault { kind: JoinFaultKind::SamePlane, part: a.part, of: b.part, at, size_ft: [side(half + off), side(half - off), 0.0], box_, count: 1 })
}
