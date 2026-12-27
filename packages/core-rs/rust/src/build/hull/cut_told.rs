// SPDX-License-Identifier: MIT
//! What a cut did, in a sentence: that it goes through, or how deep it stops and how much is left behind it. A recess that was meant to go through is easy to miss in a picture.
//!
//! It is read from the part before the cut and after it, along straight lines the way the cut goes in. What is left can't be told from
//! where the lines of the cut are: two of them are a hole, or a ring let into one side.
//!
//! - **The way in** is that of the cutter's walls where they run one way, so a slanted hole is measured along its slant. A cone, a ball
//!   or a wedge has no way of its own: it goes in square to the opening.
//! - **Deep** is from the surface that was there to the deepest place; **left** is from there on to the next surface, so in a shell the
//!   wall that was cut counts and the one across the hollow doesn't. A cut through one wall goes through.
//! - **Over an edge, or open on three sides,** a cut has as many ways in. It is told from the side with the least left behind, and goes
//!   through only when nothing stops it from any of them: a slot along a deck is open at both ends, and its floor is what matters. A
//!   side that has less than a third of the longest rim is no way in, but one the cut comes out at (cut_opens.rs tells of slips there).
//! - **Through in one place and stopped in another,** it goes through in part. The least left is then nothing, where the floor ends, so
//!   the most is told. The same goes for a floor that runs out over an undercut side, which isn't called through.
//! - **A side its floor isn't seen from** is none the cut goes in at, while there is another: a slot down across a step in a hull is open at the
//!   step too, but most of what stops it there lies behind the part.
//! - **A cut that goes on from an older one** in line with its walls meets the part along those walls, and goes in at the older cut's floor.
//! - **Deep** is told only where nothing of the part is left on the line in. Otherwise nothing is told.
//! - **Tapered walls** aren't a floor where the cut goes through between them, and are where it doesn't.
//! - **Several shapes** at once are one cut: the deepest of all, and the least left.

use crate::build::hull::boolean::BooleanResult;
use crate::build::hull::contacts::edges_of;
use crate::build::hull::frames::point_text;
use crate::build::hull::kernel::{center, closest_on_tri, plane_axes, TriGrid, SNAP_FT};
use crate::build::hull::thin::is_thin;
use crate::build::shapes::cross2;
use crate::geometry::normals::Welder;
use crate::geometry::rasterise::{mesh_tris, tri_normal, Tri};
use crate::geometry::walls::{skin_of_faces, skin_segment_hits, skin_winding, Skin};
use crate::given::Which;
use crate::js::jsnum::{js_max, js_min, js_round, js_sign, to_fixed};
use crate::mesh::Mesh;
use crate::vec3::{add_scaled, area_twice, box_of, cross, distance, dot, length, mid, scale, sub, unit_recip_or_zero as unit, Vec2, Vec3};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

/// Two stretches of a rim whose surfaces' normals have less than this for a product are on two sides, 60 degrees or more apart, as in cut_opens.rs.
const OTHER_SIDE: f64 = 0.5;
/// Two stretches apart from each other are on one side of the part within this: about 25 degrees.
const SAME_SIDE: f64 = 0.9;
/// The least of the longest rim that a side has where the cut goes in, as in cut_opens.rs.
const SMALL: f64 = 1.0 / 3.0;
/// A face runs along a way when its normal has no more than this along it: about 1 degree.
const ALONG: f64 = 0.02;
/// How much of a rim the cutter's walls must have for the way they run to be the way in.
const STRAIGHT: f64 = 0.75;
/// A face that looks back up the way in by more than this is a floor and no tapered wall: 45 degrees.
const FLOOR: f64 = 0.7;
/// How far from the rim, in feet, a line is tried for whether the cut goes through there.
const BESIDE_FT: f64 = 0.03;
/// The most places on one side's rim that are tried.
const TRIED: usize = 64;
/// How near two lengths are taken for the same, in feet.
const CLOSE_FT: f64 = 0.005;
/// How far inside a corner a length is read, in feet, so that the line passes beside the edges there.
const INSIDE_FT: f64 = 0.002;
/// The part's surface and the cut's look nearly the same way where a cut may go on from an older one in line with its wall: under 25 degrees.
const IN_LINE: f64 = 0.9;
/// The most places on a floor that are looked at from a side.
const LOOKED: usize = 200;

/// What the difference `r` of `part` and a cutter did, for `ChangeEvent::told`:
/// - "Goes through."
/// - "Stops 22.0 ft deep; 6.0 ft left behind it at the thinnest, at (x, y, z)."
/// - "Goes through in part; up to 6.0 ft left behind it elsewhere, at (x, y, z)."
/// - "Stops 22.0 ft deep; up to 6.0 ft left behind it, at (x, y, z), and nothing where it runs out at a side."
///
/// The place is on the cut's side of what is left. None where nothing sure can be said. The cutter isn't asked: what it left is in `r`.
pub fn cut_told(part: &Arc<Mesh>, _cutter: &Arc<Mesh>, r: &BooleanResult) -> Option<String> {
    let cut = Cut { was: Solid::of(part)?, now: Solid::of(&r.faces)? };
    let seen: Vec<Seen> = hollows(r, &cut.was)?.iter().filter(|h| !h.sides.is_empty()).map(|h| cut.seen(h)).collect::<Option<_>>()?;
    let through = seen.iter().any(|s| s.through);
    let floors: Vec<&Floor> = seen.iter().filter_map(|s| s.floor.as_ref()).collect();
    let most = |along: f64| {
        let open = (along < 0.0).then_some(&cut.now);
        floors.iter().filter_map(|f| cut.was.spot(&f.faces, &scale(&f.way, along), true, open)).max_by(|a, b| a.ft.total_cmp(&b.ft))
    };
    let Some(least) = floors.iter().map(|f| f.least).min_by(|a, b| a.ft.total_cmp(&b.ft)) else { return through.then(|| "Goes through.".to_owned()) };
    if through {
        let left = most(1.0)?;
        return Some(format!("Goes through in part; up to {} left behind it elsewhere, at {}.", feet(left.ft), point_text(&left.at)));
    }
    let deep = feet(most(-1.0)?.ft);
    // No wall is left thinner than SNAP_FT (boolean.rs): under half of it the floor ends at an edge.
    if least.ft < SNAP_FT / 2.0 {
        let left = most(1.0)?;
        return Some(format!("Stops {deep} deep; up to {} left behind it, at {}, and nothing where it runs out at a side.", feet(left.ft), point_text(&left.at)));
    }
    Some(format!("Stops {deep} deep; {} left behind it at the thinnest, at {}.", feet(least.ft), point_text(&least.at)))
}

/// "22.0 ft"; under 1 ft "0.35 ft" (packages/tools/src/part-words.ts feetText).
fn feet(ft: f64) -> String {
    let (by, digits) = if ft < 0.995 { (100.0, 2) } else { (10.0, 1) };
    format!("{} ft", to_fixed(js_round(ft * by) / by, digits))
}

// ------------------------------------------------------------------ what the cut left

/// A stretch of the line where the cut meets the part's surface.
struct Rim {
    at: Vec3,
    len: f64,
    /// The way the part's surface faces here, and the cut's: into what was taken out.
    part: Vec3,
    cut: Vec3,
    /// Which closed line it is in, by number.
    opening: usize,
}

impl Rim {
    /// A place beside it, in what was taken out and just under the surface that was there.
    fn beside(&self) -> Vec3 {
        add_scaled(&self.at, &unit(&sub(&self.cut, &self.part)), BESIDE_FT)
    }
}

/// The rims on one side of the part.
type Side = Vec<Rim>;

fn long(side: &[Rim]) -> f64 {
    side.iter().map(|r| r.len).sum()
}

/// One piece of the cut's surface, its faces joined edge to edge, and the sides of the part it opens.
#[derive(Default)]
struct Hollow {
    faces: Vec<Tri>,
    sides: Vec<Side>,
}

fn root(of: &mut [usize], mut i: usize) -> usize {
    while of[i] != i {
        of[i] = of[of[i]];
        i = of[i];
    }
    i
}

/// Joins two groups; the lower number stands for both.
fn join(of: &mut [usize], a: usize, b: usize) {
    let (a, b) = (root(of, a), root(of, b));
    of[a.max(b)] = a.min(b);
}

/// None where the cut meets the part in a way that can't be read.
fn hollows(r: &BooleanResult, was: &Solid) -> Option<Vec<Hollow>> {
    let pos = r.faces.shape.pos.view();
    let of = |which: Which| r.origin.iter().enumerate().filter(move |(_, o)| **o == which).flat_map(move |(f, _)| pos.tris_of(r.faces.tris(f as u32))).map(|t| t.map(|p| *p));
    let cut: Vec<Tri> = of(Which::B).collect();
    let Some(round) = box_of(cut.iter().flatten()) else { return Some(vec![]) };

    // The cut's faces, joined over their edges.
    let mut w = Welder::new();
    let mut piece: Vec<usize> = (0..cut.len()).collect();
    let mut at_edge: HashMap<[u32; 2], usize> = HashMap::new();
    for (i, t) in cut.iter().enumerate() {
        for e in edges_of(t.each_ref().map(|p| w.id(p))) {
            join(&mut piece, *at_edge.entry(e).or_insert(i), i);
        }
    }

    // The edges where a face of the part meets one of them.
    struct Seam {
        rim: Rim,
        ends: [u32; 2],
        piece: usize,
    }
    let near = |p: &Vec3| (0..3).all(|k| p[k] >= round.min[k] - SNAP_FT && p[k] <= round.max[k] + SNAP_FT);
    let mut seams: Vec<Seam> = vec![];
    for t in of(Which::A).filter(|t| t.iter().filter(|p| near(p)).count() >= 2) {
        for ends in edges_of(t.each_ref().map(|p| w.find(p).unwrap_or(u32::MAX))) {
            let Some(&i) = at_edge.get(&ends) else { continue };
            let [p, q] = ends.map(|g| w.at(g));
            let (at, wall) = (mid(&p, &q), tri_normal(&cut[i]));
            let mut part = tri_normal(&t);
            if dot(&part, &wall) > IN_LINE {
                part = was.taken_at(&at, &wall)?;
            }
            seams.push(Seam { rim: Rim { at, len: distance(&p, &q), part, cut: wall, opening: 0 }, ends, piece: root(&mut piece, i) });
        }
    }

    // Those that run on into each other: in one closed line, and in one stretch of it where the surface doesn't turn over an edge.
    let mut line: Vec<usize> = (0..seams.len()).collect();
    let mut run = line.clone();
    let mut at_point: HashMap<u32, Vec<usize>> = HashMap::new();
    for (i, s) in seams.iter().enumerate() {
        for g in s.ends {
            let there = at_point.entry(g).or_default();
            for &j in there.iter().filter(|j| seams[**j].piece == s.piece) {
                join(&mut line, j, i);
                if dot(&seams[j].rim.part, &s.rim.part) >= OTHER_SIDE {
                    join(&mut run, j, i);
                }
            }
            there.push(i);
        }
    }

    let mut out: BTreeMap<usize, Hollow> = BTreeMap::new();
    for (i, t) in cut.iter().enumerate() {
        out.entry(root(&mut piece, i)).or_default().faces.push(*t);
    }
    let mut runs: BTreeMap<usize, (usize, Side)> = BTreeMap::new();
    for (i, s) in seams.into_iter().enumerate() {
        let opening = root(&mut line, i);
        runs.entry(root(&mut run, i)).or_insert((s.piece, vec![])).1.push(Rim { opening, ..s.rim });
    }
    // The two edges of a slot that runs out at both ends are one side.
    for (piece, rims) in runs.into_values() {
        let sides = &mut out.entry(piece).or_default().sides;
        match sides.iter_mut().find(|s| dot(&square(s), &square(&rims)) >= SAME_SIDE) {
            Some(s) => s.extend(rims),
            None => sides.push(rims),
        }
    }
    Some(out.into_values().collect())
}

/// Into the part, square to a side: against the mean of its surface's normals. All round a rod they cancel, and the longest stretch says.
fn square(side: &[Rim]) -> Vec3 {
    let sum = side.iter().fold([0.0; 3], |s, r| add_scaled(&s, &r.part, r.len));
    let longest = || side.iter().reduce(|m, r| if r.len > m.len { r } else { m }).map_or([0.0; 3], |r| r.part);
    let out = if length(&sum) > 0.1 * long(side) { unit(&sum) } else { longest() };
    scale(&out, -1.0)
}

/// The way the cut goes in at a side: the way most of the cutter's walls there run, or square to the side.
fn way_in(side: &[Rim]) -> Vec3 {
    let square = square(side);
    // The ways the walls look, the longest first; twelve of them, 6 degrees apart, are enough of a round one.
    let mut by_len: Vec<&Rim> = side.iter().collect();
    by_len.sort_by(|a, b| b.len.total_cmp(&a.len));
    let mut walls: Vec<Vec3> = vec![];
    for r in by_len {
        if walls.len() < 12 && walls.iter().all(|w| dot(w, &r.cut) < 0.995) {
            walls.push(r.cut);
        }
    }
    let share = |d: &Vec3| side.iter().filter(|r| dot(&r.cut, d).abs() <= ALONG).map(|r| r.len).sum::<f64>() / long(side);
    let mut best: Option<(f64, f64, Vec3)> = None;
    for (i, m) in walls.iter().enumerate() {
        for n in &walls[i + 1..] {
            // Two walls run along the line they would meet in; two that face each other run any way in their plane, so as near to square as can be.
            let d = if dot(m, n) < -0.995 { add_scaled(&square, m, -dot(&square, m)) } else { cross(m, n) };
            let l = length(&d);
            if l < 0.09 {
                continue;
            }
            let d = scale(&d, if dot(&d, &square) < 0.0 { -1.0 / l } else { 1.0 / l });
            let (s, k) = (share(&d), dot(&d, &square));
            if s >= STRAIGHT && k >= OTHER_SIDE && best.is_none_or(|(t, j, _)| s > t + 1e-6 || (s > t - 1e-6 && k > j)) {
                best = Some((s, k, d));
            }
        }
    }
    best.map_or(square, |b| b.2)
}

// ------------------------------------------------------------------ how far it goes

/// What stops a cut: its faces that look back up the way in, and the place with the least left behind.
struct Floor {
    way: Vec3,
    faces: Vec<Tri>,
    least: Spot,
}

/// A hollow seen from a side: whether it goes through there, and what stops it, elsewhere when it does.
struct Seen {
    through: bool,
    floor: Option<Floor>,
    /// Whether what stops it is seen from that side.
    open: bool,
}

struct Cut {
    was: Solid,
    now: Solid,
}

impl Cut {
    /// A hollow, from the side it goes into with the least left behind it.
    fn seen(&self, h: &Hollow) -> Option<Seen> {
        let longest = h.sides.iter().fold(0.0, |m, s| js_max(m, long(s)));
        let left = |s: &Seen| s.floor.as_ref().map_or(f64::INFINITY, |f| if s.through { -1.0 } else { f.least.ft });
        let from = h.sides.iter().filter(|s| long(s) >= SMALL * longest).map(|s| self.seen_from(h, s)).collect::<Option<Vec<_>>>()?;
        from.into_iter().min_by(|a, b| b.open.cmp(&a.open).then(left(a).total_cmp(&left(b))))
    }

    fn seen_from(&self, h: &Hollow, side: &Side) -> Option<Seen> {
        let (way, square) = (way_in(side), square(side));
        let seen = self.seen_along(h, side, way)?;
        // Along the lowest facet of a round groove in an edge its floor runs out at the side; square to the surface it doesn't.
        let runs_out = |s: &Seen| s.floor.as_ref().is_some_and(|f| f.least.ft < SNAP_FT / 2.0);
        if dot(&way, &square) < 1.0 - 1e-9 && !seen.through && runs_out(&seen) {
            if let Some(other) = self.seen_along(h, side, square).filter(|s| !s.through && !runs_out(s)) {
                return Some(other);
            }
        }
        Some(seen)
    }

    fn seen_along(&self, h: &Hollow, side: &Side, way: Vec3) -> Option<Seen> {
        let back = |by: f64| -> Vec<Tri> { h.faces.iter().filter(|t| dot(&tri_normal(t), &way) < -by && !is_thin(t)).copied().collect() };
        let (mut faces, floors) = (back(ALONG), back(FLOOR));
        if faces.is_empty() {
            return Some(Seen { through: true, floor: None, open: true });
        }
        let open = self.open(if floors.is_empty() { &faces } else { &floors }, &way);
        // Tried beside the rims. One of another opening is where the cut comes out; along its own a floor may only end at an edge.
        let own = |x: &Rim| side.iter().any(|r| r.opening == x.opening);
        let beside = |s: &Side, mine: bool| s.iter().step_by(s.len().div_ceil(TRIED).max(1)).any(|r| own(r) == mine && self.clear(&r.beside(), &way));
        let middle = scale(&side.iter().fold([0.0; 3], |s, r| add_scaled(&s, &r.at, r.len)), 1.0 / long(side));
        let mut through = self.clear(&add_scaled(&middle, &way, BESIDE_FT), &way) || h.sides.iter().any(|s| beside(s, false));
        if floors.is_empty() {
            through = through || h.sides.iter().any(|s| beside(s, true));
            if through {
                return Some(Seen { through, floor: None, open: true });
            }
        } else if through {
            faces = floors;
        }
        let least = self.was.spot(&faces, &way, false, None)?;
        Some(Seen { through, floor: Some(Floor { way, faces, least }), open })
    }

    /// Whether nearly all of a floor is seen from where the cut goes in along `way`, by places spread over it.
    fn open(&self, floor: &[Tri], way: &Vec3) -> bool {
        const AT: [Vec3; 6] = [[0.8, 0.1, 0.1], [0.1, 0.8, 0.1], [0.1, 0.1, 0.8], [0.1, 0.45, 0.45], [0.45, 0.1, 0.45], [0.45, 0.45, 0.1]];
        let up = scale(way, -1.0);
        let (mut seen, mut all) = (0.0, 0.0);
        for t in floor.iter().step_by((floor.len() * AT.len()).div_ceil(LOOKED).max(1)) {
            let area = length(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0])));
            for w in AT {
                let p = add_scaled(&add_scaled(&scale(&t[0], w[0]), &t[1], w[1]), &t[2], w[2]);
                all += area;
                if self.was.runs(&p, &up).is_some_and(|ft| self.now.free(&p, &up, ft)) {
                    seen += area;
                }
            }
        }
        seen >= 0.9 * all
    }

    /// Whether all of the part that was on the line through `p` along `way`, from the surface before it to the one behind, is gone.
    fn clear(&self, p: &Vec3, way: &Vec3) -> bool {
        if !self.was.holds(p) || self.now.holds(p) {
            return false;
        }
        let (Some(on), Some(back)) = (self.was.runs(p, way), self.was.runs(p, &scale(way, -1.0))) else { return false };
        if on + back <= 2.0 * INSIDE_FT {
            return false;
        }
        let mut met = false;
        skin_segment_hits(&self.now.skin, &add_scaled(p, way, INSIDE_FT - back), &add_scaled(p, way, on - INSIDE_FT), true, |_, _| met = true);
        !met
    }
}

/// A place on a cut's floor, and how far it is from there to the part's surface.
#[derive(Clone, Copy)]
struct Spot {
    ft: f64,
    at: Vec3,
}

/// A part, for what lies along a line.
struct Solid {
    skin: Skin,
    /// Its triangles, each with the way it faces.
    tris: Vec<(Tri, Vec3)>,
    /// Further than from any of its points to another.
    far: f64,
}

impl Solid {
    fn of(m: &Arc<Mesh>) -> Option<Solid> {
        let b = box_of(m.shape.pos.view().iter())?;
        Some(Solid { skin: skin_of_faces(m)?, tris: mesh_tris(m).map(|t| (t, tri_normal(&t))).collect(), far: distance(&b.min, &b.max) + 1.0 })
    }

    fn holds(&self, p: &Vec3) -> bool {
        skin_winding(&self.skin, p, false).abs() > 0.5
    }

    /// Whether nothing of it is met from `p` along `way` for so many feet, but for what lies at the two ends.
    fn free(&self, p: &Vec3, way: &Vec3, ft: f64) -> bool {
        if ft <= 2.0 * INSIDE_FT {
            return true;
        }
        let mut met = false;
        skin_segment_hits(&self.skin, &add_scaled(p, way, INSIDE_FT), &add_scaled(p, way, ft - INSIDE_FT), true, |_, _| met = true);
        !met
    }

    /// The way the surface faces that runs from `at`, a place on it, to the side `wall` looks to: what an older cut had for a floor there. None where there is none.
    fn taken_at(&self, at: &Vec3, wall: &Vec3) -> Option<Vec3> {
        let lean = |t: &Tri| t.iter().map(|p| dot(&sub(p, at), wall)).fold(0.0, js_max);
        let there = self.tris.iter().filter(|(t, _)| (0..3).all(|k| t.iter().any(|p| p[k] >= at[k] - INSIDE_FT) && t.iter().any(|p| p[k] <= at[k] + INSIDE_FT)));
        let there = there.filter(|(t, _)| !is_thin(t) && distance(&closest_on_tri(at, t), at) < INSIDE_FT).map(|(t, n)| (lean(t), *n));
        there.filter(|(by, _)| *by > CLOSE_FT).max_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1)
    }

    /// How far the part goes on along `way` from `p`, which lies in it: to the first surface with nothing of the part behind. One inside another of its shells is passed.
    fn runs(&self, p: &Vec3, way: &Vec3) -> Option<f64> {
        let mut out: Vec<f64> = vec![];
        // The normals it is given look into the part.
        skin_segment_hits(&self.skin, p, &add_scaled(p, way, self.far), true, |t, n| {
            if dot(&n, way) < 0.0 {
                out.push(t * self.far);
            }
        });
        out.sort_by(f64::total_cmp);
        out.into_iter().find(|t| !self.holds(&add_scaled(p, way, t + INSIDE_FT)))
    }

    /// The place on `floor` with the least of the part along `way` before its surface, or the most. Both change evenly where one face of
    /// the floor lies over one of the surface, so they are at the corners of such a stretch: none is missed, a ridge that crosses under the floor's edge neither.
    /// With `open`, only places from which nothing of that solid is in the way.
    fn spot(&self, floor: &[Tri], way: &Vec3, most: bool, open: Option<&Solid>) -> Option<Spot> {
        let [e, n] = plane_axes(way);
        let flat = |t: &Tri| -> Tri { t.each_ref().map(|p| [dot(p, &e), dot(p, &n), dot(p, way)]) };
        let level = |t: &Tri| -> Tri { t.map(|p| [p[0], p[1], 0.0]) };
        let ship = |x: &Vec2, h: f64| add_scaled(&add_scaled(&scale(&e, x[0]), &n, x[1]), way, h);
        let floors: Vec<Tri> = floor.iter().map(flat).collect();
        let round = box_of(floors.iter().flatten())?;
        let over = |t: &Tri| (0..2).all(|k| t.iter().any(|p| p[k] >= round.min[k]) && t.iter().any(|p| p[k] <= round.max[k]));
        let surface: Vec<Tri> = self.tris.iter().filter(|(_, n)| dot(n, way) > ALONG).map(|(t, _)| flat(t)).filter(over).collect();
        let grid = TriGrid::new(&surface.iter().map(level).collect::<Vec<_>>());
        let mut best: Option<Spot> = None;
        for f in &floors {
            let b = box_of(&level(f))?;
            for i in grid.near(&b.min, &b.max) {
                let s = &surface[i as usize];
                let stretch = shared(f, s);
                if area_twice(&stretch).abs() < 1e-6 {
                    continue;
                }
                let middle = stretch.iter().fold([0.0; 2], |m, x| [m[0] + x[0] / stretch.len() as f64, m[1] + x[1] / stretch.len() as f64]);
                let gap = |x: &Vec2| height(s, x) - height(f, x);
                for x in &stretch {
                    let ft = gap(x);
                    if ft < -CLOSE_FT || best.is_some_and(|b| if most { ft <= b.ft + CLOSE_FT } else { ft >= b.ft - CLOSE_FT }) {
                        continue;
                    }
                    // It counts when this surface is the first one there.
                    let d = [middle[0] - x[0], middle[1] - x[1]];
                    let k = js_min(0.5, INSIDE_FT / (d[0] * d[0] + d[1] * d[1]).sqrt());
                    let q = [x[0] + d[0] * k, x[1] + d[1] * k];
                    let from = ship(&q, height(f, &q));
                    if self.runs(&from, way).is_some_and(|l| (l - gap(&q)).abs() <= 2.0 * CLOSE_FT && open.is_none_or(|o| o.free(&from, way, l))) {
                        best = Some(Spot { ft: js_max(ft, 0.0), at: ship(x, height(f, x)) });
                    }
                }
            }
        }
        let best = best?;
        // Where it is the same all over, the floor's middle says more than one of its corners.
        let (sum, all) = floor.iter().fold(([0.0; 3], 0.0), |(s, all), t| {
            let a = length(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0])));
            (add_scaled(&s, &center(t), a), all + a)
        });
        let middle = scale(&sum, 1.0 / all);
        let there = floor.iter().any(|t| distance(&closest_on_tri(&middle, t), &middle) < CLOSE_FT) && self.runs(&middle, way).is_some_and(|l| (l - best.ft).abs() <= 2.0 * CLOSE_FT && open.is_none_or(|o| o.free(&middle, way, l)));
        Some(if there { Spot { at: middle, ..best } } else { best })
    }
}

/// How high the plane of a triangle is over a place.
fn height(t: &Tri, x: &Vec2) -> f64 {
    let n = cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]));
    t[0][2] - (n[0] * (x[0] - t[0][0]) + n[1] * (x[1] - t[0][1])) / n[2]
}

/// Where two triangles lie over each other, seen along the third axis.
fn shared(a: &Tri, b: &Tri) -> Vec<Vec2> {
    let [p, q, r]: [Vec2; 3] = b.map(|x| [x[0], x[1]]);
    let turn = js_sign(cross2(&p, &q, &r));
    let mut out: Vec<Vec2> = a.iter().map(|x| [x[0], x[1]]).collect();
    for (c, d) in [(p, q), (q, r), (r, p)] {
        let side = |x: &Vec2| cross2(&c, &d, x) * turn;
        let was = std::mem::take(&mut out);
        for (i, x) in was.iter().enumerate() {
            let y = &was[(i + 1) % was.len()];
            let (s, t) = (side(x), side(y));
            if s >= 0.0 {
                out.push(*x);
            }
            if (s > 0.0 && t < 0.0) || (s < 0.0 && t > 0.0) {
                let k = s / (s - t);
                out.push([x[0] + (y[0] - x[0]) * k, x[1] + (y[1] - x[1]) * k]);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::boolean::{boolean_joined, BooleanMode, BooleanOptions};
    use crate::build::shapes::{box_, cone, cylinder, extrude, mesh, revolve, sphere, ShadingOpts};
    use crate::companion::Axis;
    use crate::format::errors::SohError;
    use crate::mesh::MeshBuilder;

    fn made(m: Result<Arc<Mesh>, SohError>) -> Arc<Mesh> {
        m.unwrap_or_else(|e| panic!("{}", e.message))
    }

    fn block(min: Vec3, max: Vec3) -> Arc<Mesh> {
        made(box_(&min, &max))
    }

    /// 20 ft wide, 30 long and 10 thick.
    fn slab() -> Arc<Mesh> {
        block([-10.0, 0.0, 0.0], [10.0, 30.0, 10.0])
    }

    /// Six sides from the corners below and above, each counter-clockwise from above.
    fn six(low: [Vec3; 4], high: [Vec3; 4]) -> Arc<Mesh> {
        let v: Vec<Vec3> = low.into_iter().chain(high).collect();
        made(mesh(&v, &[vec![3, 2, 1, 0], vec![4, 5, 6, 7], vec![0, 1, 5, 4], vec![1, 2, 6, 5], vec![2, 3, 7, 6], vec![3, 0, 4, 7]]))
    }

    fn cut(part: &Arc<Mesh>, cutter: &Arc<Mesh>) -> BooleanResult {
        boolean_joined(part, cutter, BooleanMode::Difference, &BooleanOptions::default()).unwrap_or_else(|e| panic!("{}", e.message))
    }

    fn told(part: &Arc<Mesh>, cutter: &Arc<Mesh>) -> String {
        cut_told(part, cutter, &cut(part, cutter)).unwrap_or_default()
    }

    /// The numbers in a sentence.
    fn numbers(text: &str) -> Vec<f64> {
        text.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).filter_map(|x| x.trim_end_matches('.').parse().ok()).collect()
    }

    #[test]
    fn a_hole_goes_through_and_a_pocket_says_what_is_left() {
        let slab = slab();
        assert_eq!(told(&slab, &block([-3.0, 10.0, -2.0], [3.0, 16.0, 12.0])), "Goes through.");
        assert_eq!(told(&slab, &made(cylinder(&[0.0, 15.0, -1.0], 3.0, 12.0, Some(32.0), &ShadingOpts::default()))), "Goes through.");
        assert_eq!(told(&slab, &block([2.0, 10.0, 6.0], [6.0, 16.0, 12.0])), "Stops 4.0 ft deep; 6.0 ft left behind it at the thinnest, at (4.0, 13.0, 6.0).");
        assert_eq!(told(&slab, &block([2.0, 10.0, 0.5], [6.0, 16.0, 12.0])), "Stops 9.5 ft deep; 0.50 ft left behind it at the thinnest, at (4.0, 13.0, 0.5).");
        // From below.
        assert_eq!(told(&slab, &block([2.0, 10.0, -2.0], [6.0, 16.0, 3.0])), "Stops 3.0 ft deep; 7.0 ft left behind it at the thinnest, at (4.0, 13.0, 3.0).");
    }

    #[test]
    fn the_thinnest_place_is_found_where_the_part_thins() {
        // The underside rises from 0 to 4 across it.
        let thins = six([[-10.0, 0.0, 0.0], [10.0, 0.0, 4.0], [10.0, 30.0, 4.0], [-10.0, 30.0, 0.0]], [[-10.0, 0.0, 10.0], [10.0, 0.0, 10.0], [10.0, 30.0, 10.0], [-10.0, 30.0, 10.0]]);
        let text = told(&thins, &block([-5.0, 10.0, 7.0], [5.0, 16.0, 12.0]));
        assert!(text.starts_with("Stops 3.0 ft deep; 4.0 ft left behind it at the thinnest, at (5.0, "), "{text}");
        // A groove across the underside, 2 ft deep along its middle: its line passes under the pocket's edges and no corner.
        let groove = made(extrude(&[[11.0, -1.0], [15.0, -1.0], [13.0, 2.0]], -20.0, 20.0, Some(&Axis::X)));
        let text = told(&cut(&slab(), &groove).faces, &block([-3.0, 10.0, 4.0], [3.0, 16.0, 12.0]));
        assert!(text.starts_with("Stops 6.0 ft deep; 2.0 ft left behind it at the thinnest, at ("), "{text}");
        assert!((numbers(&text)[3] - 13.0).abs() < 0.05, "{text}");
    }

    #[test]
    fn a_slanted_cutter_is_measured_along_its_slant() {
        // It moves half a foot aside for each foot up.
        let slanted = |low: f64| {
            let at = |z: f64| [[-2.0, 12.0], [2.0, 12.0], [2.0, 16.0], [-2.0, 16.0]].map(|[x, y]| [x + z / 2.0, y, z]);
            six(at(low), at(12.0))
        };
        assert_eq!(told(&slab(), &slanted(-2.0)), "Goes through.");
        let along = 1.25_f64.sqrt();
        let text = told(&slab(), &slanted(6.0));
        let n = numbers(&text);
        assert!(text.starts_with("Stops ") && (n[0] - 4.0 * along).abs() <= 0.05 && (n[1] - 6.0 * along).abs() <= 0.05, "{text}");
    }

    #[test]
    fn tapered_walls_are_no_floor_of_a_hole() {
        let slab = slab();
        let up = made(cone(&[0.0, 15.0, -2.0], 5.0, 30.0, Some(32.0), &ShadingOpts::default()));
        assert_eq!(told(&slab, &up), "Goes through.");
        // A point that ends inside.
        let down = made(revolve(&[[0.0, 6.0], [3.0, 12.0], [0.0, 12.0]], &Axis::Z, Some(32.0), None, &ShadingOpts::default()));
        assert_eq!(told(&block([-10.0, -10.0, 0.0], [10.0, 10.0, 10.0]), &down), "Stops 4.0 ft deep; 6.0 ft left behind it at the thinnest, at (0.0, 0.0, 6.0).");
    }

    #[test]
    fn through_in_one_place_and_stopped_in_another_is_in_part() {
        let block_ = block([-10.0, -10.0, 0.0], [10.0, 10.0, 10.0]);
        // A hole 6 ft wide with a shoulder 10 ft wide, 2 ft down.
        let stepped = made(revolve(&[[0.0, -1.0], [3.0, -1.0], [3.0, 8.0], [5.0, 8.0], [5.0, 12.0], [0.0, 12.0]], &Axis::Z, Some(32.0), None, &ShadingOpts::default()));
        let text = told(&block_, &stepped);
        assert!(text.starts_with("Goes through in part; up to 8.0 ft left behind it elsewhere, at (") && text.ends_with(", 8.0)."), "{text}");
        // A floor that comes out at the back, which cut_opens.rs tells of too.
        let text = told(&block_, &made(sphere(&[0.0, 0.0, 6.0], 6.2, Some(32.0), Some(24.0), &ShadingOpts::default())));
        assert!(text.starts_with("Goes through in part; up to "), "{text}");
    }

    #[test]
    fn a_wall_of_a_shell_counts_alone() {
        let shell = cut(&slab(), &block([-9.0, 1.0, 1.0], [9.0, 29.0, 12.0])).faces;
        assert_eq!(told(&shell, &block([8.0, 10.0, 3.0], [12.0, 16.0, 7.0])), "Goes through.");
        assert_eq!(told(&shell, &block([9.5, 10.0, 3.0], [12.0, 16.0, 7.0])), "Stops 0.50 ft deep; 0.50 ft left behind it at the thinnest, at (9.5, 13.0, 5.0).");
        // Through one wall, and halfway into the one across.
        assert_eq!(told(&shell, &block([-9.5, 10.0, 3.0], [12.0, 16.0, 7.0])), "Goes through in part; up to 0.50 ft left behind it elsewhere, at (-9.5, 13.0, 5.0).");
    }

    #[test]
    fn over_an_edge_the_side_with_the_least_left_is_told() {
        let slab = slab();
        // A notch, 4 ft deep from above and 6 from the side.
        assert_eq!(told(&slab, &block([4.0, 10.0, 6.0], [12.0, 16.0, 12.0])), "Stops 4.0 ft deep; 6.0 ft left behind it at the thinnest, at (7.0, 13.0, 6.0).");
        // A corner taken off: open on three sides.
        assert_eq!(told(&slab, &block([5.0, 20.0, 5.0], [12.0, 32.0, 12.0])), "Stops 5.0 ft deep; 5.0 ft left behind it at the thinnest, at (7.5, 25.0, 5.0).");
        // Slots that run out at one end and at both: the floor is told.
        assert_eq!(told(&slab, &block([-2.0, -1.0, 7.0], [2.0, 20.0, 12.0])), "Stops 3.0 ft deep; 7.0 ft left behind it at the thinnest, at (0.0, 10.0, 7.0).");
        assert_eq!(told(&slab, &block([-2.0, -1.0, 7.0], [2.0, 31.0, 12.0])), "Stops 3.0 ft deep; 7.0 ft left behind it at the thinnest, at (0.0, 15.0, 7.0).");
        // A notch in the edge of a plate, an end taken off, and a slab cut in two.
        assert_eq!(told(&block([-10.0, 0.0, 0.0], [10.0, 30.0, 1.0]), &block([7.0, 10.0, -1.0], [12.0, 14.0, 3.0])), "Goes through.");
        assert_eq!(told(&slab, &block([-12.0, 20.0, -2.0], [12.0, 32.0, 12.0])), "Goes through.");
        assert_eq!(told(&slab, &block([-12.0, 14.0, -2.0], [12.0, 16.0, 12.0])), "Goes through.");
    }

    #[test]
    fn a_floor_that_runs_out_over_an_undercut_side_says_so() {
        // The side leans in below: 10 ft out at the top, 5 at the bottom.
        let leaning = six([[-10.0, 0.0, 0.0], [5.0, 0.0, 0.0], [5.0, 30.0, 0.0], [-10.0, 30.0, 0.0]], [[-10.0, 0.0, 10.0], [10.0, 0.0, 10.0], [10.0, 30.0, 10.0], [-10.0, 30.0, 10.0]]);
        let text = told(&leaning, &block([0.0, 10.0, 6.0], [12.0, 16.0, 12.0]));
        assert!(text.starts_with("Stops 4.0 ft deep; up to 6.0 ft left behind it, at (") && text.ends_with(", 6.0), and nothing where it runs out at a side."), "{text}");
    }

    #[test]
    fn a_hole_cut_on_in_line_with_its_walls_is_told_from_its_floor() {
        let part = block([-30.0, -60.0, -10.0], [30.0, 60.0, 10.0]);
        let round = |z: f64, r: f64| made(cylinder(&[0.0, 20.0, z], r, 12.0 - z, None, &ShadingOpts::default()));
        let square = |z: f64| block([-6.0, 14.0, z], [6.0, 26.0, 12.0]);
        for (first, on) in [(round(-9.6, 6.0), [round(-15.0, 6.0), round(-9.9, 6.0)]), (square(-9.6), [square(-15.0), square(-9.9)])] {
            let socket = cut(&part, &first).faces;
            assert_eq!(told(&socket, &on[0]), "Goes through.");
            let text = told(&socket, &on[1]);
            assert!(text.starts_with("Stops 0.30 ft deep; 0.10 ft left behind it at the thinnest, at ("), "{text}");
        }
        // In line with one of its walls only.
        let socket = cut(&part, &square(-5.0)).faces;
        let text = told(&socket, &block([-6.0, 16.0, -8.0], [0.0, 20.0, 12.0]));
        assert!(text.starts_with("Stops 3.0 ft deep; 2.0 ft left behind it at the thinnest, at ("), "{text}");
    }

    #[test]
    fn a_slot_down_across_a_step_goes_through() {
        // Along y, 20 ft wide and high as far as 20, then 12.
        let at = |a: f64, y: f64| -> Vec<Vec3> { vec![[-a, y, -a], [a, y, -a], [a, y, a], [-a, y, a]] };
        let v: Vec<Vec3> = [at(10.0, 0.0), at(10.0, 20.0), at(6.0, 20.0), at(6.0, 40.0)].concat();
        let mut faces = vec![vec![0, 1, 2, 3], vec![15, 14, 13, 12]];
        for ring in 0..3 {
            faces.extend((0..4).map(|k| [k, k + 4, (k + 1) % 4 + 4, (k + 1) % 4].map(|i| i + 4 * ring).to_vec()));
        }
        let stepped = made(mesh(&v, &faces));
        assert_eq!(told(&stepped, &block([-2.0, 17.0, -20.0], [2.0, 24.0, 20.0])), "Goes through.");
        assert_eq!(told(&stepped, &block([-20.0, 17.0, -2.0], [20.0, 24.0, 2.0])), "Goes through.");
        let text = told(&stepped, &block([-2.0, 17.0, 3.0], [2.0, 24.0, 20.0]));
        assert!(text.starts_with("Stops 7.0 ft deep; ") && !text.contains(" 17.0,"), "{text}");
    }

    #[test]
    fn a_round_notch_in_an_edge_is_told_as_one_along_it() {
        let part = block([-10.0, -10.0, 0.0], [10.0, 10.0, 20.0]);
        // A cylinder along y, laid on the edge at x = 10, z = 20.
        let along = |from: f64, to: f64| {
            let ring: Vec<Vec2> = (0..24).map(|i| (15.0 * f64::from(i)).to_radians()).map(|a| [10.0 + 3.0 * crate::js::jsmath::cos(a), 20.0 + 3.0 * crate::js::jsmath::sin(a)]).collect();
            let at = |y: f64| ring.iter().map(move |[x, z]| [*x, y, *z]);
            let v: Vec<Vec3> = at(from).chain(at(to)).collect();
            let mut faces = vec![(0..24).collect::<Vec<_>>(), (24..48).rev().collect()];
            faces.extend((0..24).map(|k| vec![k, k + 24, (k + 1) % 24 + 24, (k + 1) % 24]));
            made(mesh(&v, &faces))
        };
        for cutter in [along(-5.0, 2.0), along(-12.0, 12.0)] {
            let text = told(&part, &cutter);
            assert!(text.starts_with("Stops 3.0 ft deep; 17.0 ft left behind it at the thinnest, at ("), "{text}");
        }
    }

    #[test]
    fn several_shapes_at_once_are_told_as_one_cut() {
        let two = |a: Arc<Mesh>, b: Arc<Mesh>| {
            let mut out = MeshBuilder::new(0, 0);
            for m in [a, b] {
                out.copy_faces(&m, 0..m.faces());
            }
            out.finish(None)
        };
        let shallow = || block([-6.0, 5.0, 6.0], [-2.0, 9.0, 12.0]);
        assert_eq!(told(&slab(), &two(shallow(), block([2.0, 5.0, 3.0], [6.0, 9.0, 12.0]))), "Stops 7.0 ft deep; 3.0 ft left behind it at the thinnest, at (4.0, 7.0, 3.0).");
        assert_eq!(told(&slab(), &two(shallow(), block([2.0, 5.0, -3.0], [6.0, 9.0, 12.0]))), "Goes through in part; up to 6.0 ft left behind it elsewhere, at (-4.0, 7.0, 6.0).");
    }

    #[test]
    fn lengths_are_worded_as_the_tools_word_them() {
        assert_eq!([22.04, 0.996, 0.994, 0.35, 0.0].map(feet), ["22.0 ft", "1.0 ft", "0.99 ft", "0.35 ft", "0.00 ft"]);
    }
}
