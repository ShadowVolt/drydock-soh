// SPDX-License-Identifier: MIT
//! A room's shape from its record: outlines with floors and ceilings of any slope,
//! joined in plan and raised once into closed shells. Everything here is in the room's own frame, in feet, +z up out of its
//! floor, and depends on the record alone.
//!
//! The method: cut the outlines into straight pieces, map them in plan (plan.rs), work out the open heights over each area of
//! the map, put walls and risers where they change, and build the faces on the map's shared corners (raise.rs). No solid is ever
//! joined to a solid, pieces over one another with solid between them included: they are two open heights of one area.

use super::costs::WALKED_FACES;
use super::kept::RoomKept;
use super::plan::{arrange, way, PlanOutline};
use super::raise::{beside, raise, z_of, Foot, Job, Raised};
use super::runs::run_shells;
use crate::build::clearances::clearances_ft::VOID_CEILING_INSET_FT;
use crate::build::rooms::f2;
use crate::build::shapes::faces_from_polygons;
use crate::companion::{Ceiling, Companion, Corner, GravityDown, Piece, RoomRecord, Run, Slope, Space, Text, Walked};
use crate::format::errors::SohError;
use crate::mesh::Mesh;
use crate::model::mat4::{multiply, scaling, translation};
use crate::wire::Value;
use crate::geometry::normals::Welder;
use crate::geometry::rasterise::mesh_tris;
use crate::geometry::voids::{non_planar_faces, open_edges};
use crate::build::hull::kernel::signed_volume;
use crate::js::jsmath::{acos, atan, atan2, cos, hypot2, sin};
use crate::vec3::{area_twice, cross2, dot, sub, Vec2, Vec3};
use std::collections::{BTreeSet, HashMap};
use std::f64::consts::PI;
use std::sync::Arc;

/// How far a round wall's straight pieces may lie off its curve: 20 cm.
pub const ROUND_WALL_FT: f64 = 0.2 * crate::format::units::FEET_PER_METER;
/// The least straight pieces a whole circle is cut into.
pub const LEAST_ROUND: f64 = 12.0;
/// How far the walked space is set in from plain walls, and the least it is set in where a room is too small for that.
pub const SET_IN_FT: f64 = 0.5 * crate::format::units::FEET_PER_METER;
pub const LEAST_SET_IN_FT: f64 = 0.2 * crate::format::units::FEET_PER_METER;
/// A rise within a walked space that people can't step up: a body's middle has to pass into the higher piece.
pub const MIDDLE_FT: f64 = 3.0;
/// The least walked height of a crawlspace that crew use (a standing middle and half a foot), and of one for players only.
pub const CREW_CRAWL_FT: f64 = 3.5;
pub const PLAYER_CRAWL_FT: f64 = 2.0;

named! {
    /// What a new room starts from.
    pub enum Starter { Box = "box", Round = "round", Dome = "dome", /** People walk on its inside all round, its middle weightless. */ Ball = "ball" }
}
by_name!(Starter);

const FLAT: Slope = Slope { z: 0.0, x: 0.0, y: 0.0 };

/// A ball of a size [x, y, height], its lowest place at the origin, as a body whose areas face its middle: people walk on its inside all round.
pub fn ball(size: &Vec3) -> Result<Space, SohError> {
    let mut b = crate::build::body::shapes::shape_body("sphere", &[Value::List([0.0, 0.0, 0.0].map(Value::Num).to_vec().into()), Value::Num(size[2] / 2.0)])?;
    for a in &mut b.areas {
        // Seen from inside the ring runs the other way round, and what is told of its corners with it.
        a.ring.reverse();
        a.inner = a.inner.map(|[p, q, r, s]| [s, r, q, p]);
    }
    // As a long or a flat one is made: its curves are the round ball's, stretched by its frame.
    let wide = [size[0] / size[2], size[1] / size[2], 1.0];
    b.frame = multiply(&translation(&[0.0, 0.0, size[2] / 2.0]), &multiply(&scaling(&wide), &b.frame));
    Ok(Space::Body(Arc::new(b)))
}

/// The pieces of a starter shape of a size [x, y, height], centered on the origin, its floor at 0. A round one longer one way than
/// the other has straight sides between two half circles. A dome springs from half its height.
pub fn starter(kind: Starter, size: &Vec3) -> Vec<Piece> {
    let [x, y] = [size[0] / 2.0, size[1] / 2.0];
    let quarter = Some(std::f64::consts::SQRT_2 - 1.0);
    let corner = |x: f64, y: f64, bulge: Option<f64>| Corner { at: [x, y], bulge };
    let outline = match kind {
        Starter::Box => vec![corner(-x, -y, None), corner(x, -y, None), corner(x, y, None), corner(-x, y, None)],
        _ if (x - y).abs() <= 1e-6 => vec![corner(x, 0.0, quarter), corner(0.0, y, quarter), corner(-x, 0.0, quarter), corner(0.0, -y, quarter)],
        _ if x > y => vec![corner(y - x, -y, None), corner(x - y, -y, Some(1.0)), corner(x - y, y, None), corner(y - x, y, Some(1.0))],
        _ => vec![corner(x, x - y, None), corner(x, y - x, Some(1.0)), corner(-x, y - x, None), corner(-x, x - y, Some(1.0))],
    };
    let ceiling = match kind {
        Starter::Dome => Ceiling::Dome { z: size[2] / 2.0, rise: size[2] / 2.0 },
        _ => Ceiling::Slope(Slope { z: size[2], ..FLAT }),
    };
    vec![Piece { id: Text::from("p1"), outline, floor: FLAT, ceiling }]
}

/// The circle of a curved side from `a` to `b`: its middle, its radius and the angle it turns through, over 0 to the left.
fn arc(a: &Vec2, b: &Vec2, bulge: f64) -> Option<(Vec2, f64, f64)> {
    let d = [b[0] - a[0], b[1] - a[1]];
    let (long, turn) = (hypot2(d[0], d[1]), 4.0 * atan(bulge));
    if long < 1e-9 || turn.abs() < 1e-9 {
        return None;
    }
    // From the middle of the chord to the circle's middle, along the chord's left.
    let off = (1.0 - bulge * bulge) / (4.0 * bulge);
    let c = [(a[0] + b[0]) / 2.0 - d[1] * off, (a[1] + b[1]) / 2.0 + d[0] * off];
    Some((c, hypot2(a[0] - c[0], a[1] - c[1]), turn))
}

/// An outline's corners with its curved sides cut into straight ones, `within_ft` off the curve at most, always from the arc
/// itself. The second list says which side of the outline each came from.
pub fn straight_outline(outline: &[Corner], within_ft: f64) -> (Vec<Vec2>, Vec<u32>) {
    let (mut points, mut sides) = (vec![], vec![]);
    for (i, c) in outline.iter().enumerate() {
        let next = outline[(i + 1) % outline.len()].at;
        points.push(c.at);
        sides.push(i as u32);
        let Some(bulge) = c.bulge else { continue };
        // From the lower end always, so that two pieces on one curve cut it at the same places.
        let turned = (next[0], next[1]) < (c.at[0], c.at[1]);
        let (a, b, bulge) = if turned { (next, c.at, -bulge) } else { (c.at, next, bulge) };
        let Some((m, r, turn)) = arc(&a, &b, bulge) else { continue };
        let step = 2.0 * acos((1.0 - within_ft / r).clamp(-1.0, 1.0));
        let n = (turn.abs() / step).max(turn.abs() / (2.0 * PI) * LEAST_ROUND - 1e-9).ceil().max(1.0) as usize;
        let from = atan2(a[1] - m[1], a[0] - m[0]);
        let mut cut: Vec<Vec2> = (1..n).map(|k| from + turn * k as f64 / n as f64).map(|t| [m[0] + r * cos(t), m[1] + r * sin(t)]).collect();
        if turned {
            cut.reverse();
        }
        sides.extend(cut.iter().map(|_| i as u32));
        points.extend(cut);
    }
    (points, sides)
}

/// Whether a place lies in an outline, its curves as they are.
pub(super) fn outline_holds(outline: &[Corner], p: &Vec2) -> bool {
    let mut odd = false;
    for (i, c) in outline.iter().enumerate() {
        let (a, b) = (&c.at, &outline[(i + 1) % outline.len()].at);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            odd = !odd;
        }
        // The piece of the circle between the side and its chord turns the answer round.
        if let Some((m, r, turn)) = c.bulge.and_then(|x| arc(a, b, x)) {
            let right = cross2(&[b[0] - a[0], b[1] - a[1]], &[p[0] - a[0], p[1] - a[1]]) < 0.0;
            if hypot2(p[0] - m[0], p[1] - m[1]) < r && right == (turn > 0.0) {
                odd = !odd;
            }
        }
    }
    odd
}

/// A place in an outline that sees every corner of it: its middle when that does. None when there is none, and a dome over such an
/// outline is flat at the height it springs from.
fn middle(points: &[Vec2]) -> Option<Vec2> {
    let turn = if area_twice(points) < 0.0 { -1.0 } else { 1.0 };
    let n = points.len();
    let sees = |c: &Vec2| (0..n).all(|i| turn * area_twice(&[*c, points[i], points[(i + 1) % n]]) > 1e-6);
    let middle = |l: &[Vec2]| -> Option<Vec2> {
        let o = *l.first()?;
        let (mut s, mut c) = (0.0, [0.0; 2]);
        for i in 1..l.len().saturating_sub(1) {
            let t = area_twice(&[o, l[i], l[i + 1]]);
            s += t;
            (0..2).for_each(|k| c[k] += t * (o[k] + l[i][k] + l[i + 1][k]) / 3.0);
        }
        (s.abs() > 1e-9).then(|| [c[0] / s, c[1] / s])
    };
    let c = middle(points)?;
    if sees(&c) {
        return Some(c);
    }
    // What every side has on its inner hand.
    let mut kernel = points.to_vec();
    for i in 0..n {
        let (a, b) = (points[i], points[(i + 1) % n]);
        let in_by = |p: &Vec2| turn * area_twice(&[a, b, *p]);
        let mut next = vec![];
        for (j, p) in kernel.iter().enumerate() {
            let q = &kernel[(j + 1) % kernel.len()];
            let (u, v) = (in_by(p), in_by(q));
            if u >= 0.0 {
                next.push(*p);
            }
            if (u >= 0.0) != (v >= 0.0) {
                let t = u / (u - v);
                next.push([p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]);
            }
        }
        kernel = next;
    }
    middle(&kernel).filter(sees)
}

/// A floor's height at a place, and a ceiling's: a dome's falls from its rise over its walls at the outline's middle to its z at the
/// walls, as a quarter of an ellipse along every line from the middle.
pub fn floor_at(s: &Slope, at: &Vec2) -> f64 {
    s.z + s.x * at[0] + s.y * at[1]
}
pub fn ceiling_at(p: &Piece, at: &Vec2) -> f64 {
    let (z, rise) = match &p.ceiling {
        Ceiling::Slope(s) => return floor_at(s, at),
        Ceiling::Dome { z, rise } => (*z, *rise),
    };
    let points = straight_outline(&p.outline, 0.005).0;
    let Some(c) = middle(&points) else { return z };
    let e = [at[0] - c[0], at[1] - c[1]];
    // The share of the way to the wall: the largest any side it heads for gives, since the middle sees them all.
    let share = (0..points.len()).filter_map(|i| {
        let (a, b) = (&points[i], &points[(i + 1) % points.len()]);
        let (u, v) = ([a[0] - c[0], a[1] - c[1]], [b[0] - c[0], b[1] - c[1]]);
        let (whole, s, t) = (cross2(&u, &v), cross2(&e, &v), cross2(&u, &e));
        (s / whole >= -1e-12 && t / whole >= -1e-12).then(|| (s + t) / whole)
    });
    let share = share.fold(0.0, f64::max).min(1.0);
    z + rise * (1.0 - share * share).sqrt()
}

/// Whether a point lies in some of the pieces, told from the outlines and slopes alone, arcs and all. The right answer the
/// shells are compared with, so it never goes through one.
pub fn pieces_hold(pieces: &[Piece], p: &Vec3) -> bool {
    let at = [p[0], p[1]];
    pieces.iter().any(|q| outline_holds(&q.outline, &at) && p[2] >= floor_at(&q.floor, &at) && p[2] <= ceiling_at(q, &at))
}

/// The walked height of the pieces at a place: the floor and the top of each space there, lowest first.
pub fn heights_at(pieces: &[Piece], at: &Vec2) -> Vec<Vec2> {
    let mut all: Vec<Vec2> = pieces.iter().filter(|q| outline_holds(&q.outline, at)).map(|q| [floor_at(&q.floor, at), ceiling_at(q, at)]).filter(|h| h[1] > h[0]).collect();
    all.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut out: Vec<Vec2> = vec![];
    for h in all {
        match out.last_mut().filter(|o| h[0] <= o[1]) {
            Some(o) => o[1] = o[1].max(h[1]),
            None => out.push(h),
        }
    }
    out
}

/// One closed outer shell, for one walked part: flat faces seen from outside, no inner walls. Its key is the lowest piece in
/// it, such as "p1".
#[derive(Clone)]
pub struct Shell {
    pub key: String,
    pub faces: Arc<Mesh>,
}

#[derive(Clone, Default)]
pub struct Shells {
    /// More than one only when they can't share a part: pieces that meet along a line, at a corner, or not at all.
    pub shells: Vec<Shell>,
    /// Sentences for the answer: set in less than usual, curves cut coarser and by how much, a rise nobody can step up, two parts
    /// where crew can't go straight to a seat in the other.
    pub notes: Vec<String>,
}

#[derive(Clone, Default)]
pub struct ShellOptions {
    /// SET_IN_FT when left out; 0 keeps the outline.
    pub set_in_ft: Option<f64>,
    /// How far the tops stay under the seen ceiling: VOID_CEILING_INSET_FT when left out, and 0 when `set_in_ft` is 0.
    pub under_ft: Option<f64>,
    /// The tops of the walked space, held down to this height over the room's floor (z in its frame) for the least slab: None leaves
    /// them.
    pub lowered_ft: Option<f64>,
    pub crawl: bool,
    /// A crawlspace crew use keeps CREW_CRAWL_FT, a players-only one PLAYER_CRAWL_FT.
    pub crew: bool,
}

/// A dome's facets are cut in rings no farther off its curve than this, and at least this many.
const LEAST_RINGS: f64 = 2.0;

/// The feet of a piece: its outline under one ceiling, or a dome's facets.
fn feet_of(p: &Piece, at: usize, points: &[Vec2], within_ft: f64, more: &[Slope], under_ft: f64) -> Vec<Foot> {
    let foot = |points: Vec<Vec2>, c: Slope| Foot { piece: at, points, floor: p.floor, ceilings: std::iter::once(Slope { z: c.z - under_ft, ..c }).chain(more.iter().copied()).collect() };
    let (z, rise) = match &p.ceiling {
        Ceiling::Slope(s) => return vec![foot(points.to_vec(), *s)],
        Ceiling::Dome { z, rise } => (*z, *rise),
    };
    let Some(c) = middle(points).filter(|_| rise.abs() > 0.01) else { return vec![foot(points.to_vec(), Slope { z, ..FLAT })] };
    let far = points.iter().map(|p| hypot2(p[0] - c[0], p[1] - c[1])).fold(rise.abs(), f64::max);
    let rings = (PI / 4.0 / acos((1.0 - within_ft / far).clamp(0.0, 1.0))).ceil().clamp(LEAST_RINGS, 16.0);
    // Each ring is the outline drawn in toward the middle, so the facets between two of them are flat.
    let ring = |k: f64| (cos(k / rings * PI / 2.0), z + rise * sin(k / rings * PI / 2.0));
    let place = |p: &Vec2, s: f64| [c[0] + (p[0] - c[0]) * s, c[1] + (p[1] - c[1]) * s];
    let mut out = vec![];
    for (i, a) in points.iter().enumerate() {
        let b = &points[(i + 1) % points.len()];
        let Some(d) = way(a, b) else { continue };
        // Out from the middle, square to the side: the share of the way to the wall is (p - c)·n / deep.
        let n = [d[1], -d[0]];
        let deep = (a[0] - c[0]) * n[0] + (a[1] - c[1]) * n[1];
        for k in 0..rings as usize {
            let ((s0, z0), (mut s1, z1)) = (ring(k as f64), ring(k as f64 + 1.0));
            let last = k + 1 == rings as usize;
            if last {
                s1 = 0.0;
            }
            let fall = (z0 - z1) / ((s0 - s1) * deep);
            let slope = Slope { z: z1 - s1 * deep * fall - (c[0] * n[0] + c[1] * n[1]) * fall, x: n[0] * fall, y: n[1] * fall };
            let mut l = vec![place(a, s0), place(b, s0)];
            l.extend(if last { vec![c] } else { vec![place(b, s1), place(a, s1)] });
            out.push(foot(l, slope));
        }
    }
    out
}

/// The strips `by_ft` deep inside the walls of some outlines joined in plan. Their inner edge is the outline set in, with square
/// corners, however narrow the outline is.
fn strips(outlines: &[&Vec<Vec2>], by_ft: f64) -> Result<Vec<Vec<Vec2>>, SohError> {
    let plan: Vec<PlanOutline> = outlines.iter().map(|p| PlanOutline { id: 0, points: (*p).clone() }).collect();
    let map = arrange(&plan)?;
    let mut out = vec![];
    for l in map.regions.iter().flat_map(|r| &r.loops) {
        let at: Vec<Vec2> = l.iter().map(|i| map.points[*i as usize]).collect();
        let n = at.len();
        // The room is on the left of every loop, a hole's too.
        let ways: Vec<Vec2> = (0..n).map(|i| way(&at[i], &at[(i + 1) % n]).unwrap_or([1.0, 0.0])).collect();
        let moved = |p: &Vec2, d: &Vec2| [p[0] - d[1] * by_ft, p[1] + d[0] * by_ft];
        for i in 0..n {
            let (p, q, d) = (at[i], at[(i + 1) % n], &ways[i]);
            out.push(vec![p, q, moved(&q, d), moved(&p, d)]);
            // Round a corner that sticks into the room, up to where the two inner edges meet.
            let e = &ways[(i + n - 1) % n];
            if cross2(e, d) < 0.0 {
                let share = 1.0 + e[0] * d[0] + e[1] * d[1];
                let mut kite = vec![p, moved(&p, e)];
                if share > 0.2 {
                    kite.push([p[0] - (e[1] + d[1]) * by_ft / share, p[1] + (e[0] + d[0]) * by_ft / share]);
                }
                kite.push(moved(&p, d));
                out.push(kite);
            }
        }
    }
    Ok(out)
}

/// The pieces' outlines cut straight, with corners that nearly meet another piece's corner or side put on it: two outlines within
/// 0.005 ft are the same.
fn straight(pieces: &[Piece], within_ft: f64) -> Vec<(Vec<Vec2>, Vec<u32>)> {
    use crate::companion::rooms::SAME_OUTLINE_FT;
    let mut out: Vec<(Vec<Vec2>, Vec<u32>)> = vec![];
    for p in pieces {
        let (mut points, sides) = straight_outline(&p.outline, within_ft);
        for q in &mut points {
            let near = |a: &Vec2| hypot2(a[0] - q[0], a[1] - q[1]) <= SAME_OUTLINE_FT;
            if let Some(a) = out.iter().flat_map(|o| &o.0).find(|a| near(a)) {
                *q = *a;
                continue;
            }
            let on = out.iter().find_map(|(l, _)| (0..l.len()).map(|i| (l[i], l[(i + 1) % l.len()])).find(|(a, b)| beside(q, a, b) <= SAME_OUTLINE_FT));
            if let Some((a, d)) = on.and_then(|(a, b)| Some((a, way(&a, &b)?))) {
                let t = (q[0] - a[0]) * d[0] + (q[1] - a[1]) * d[1];
                *q = [a[0] + d[0] * t, a[1] + d[1] * t];
            }
        }
        out.push((points, sides));
    }
    out
}

/// What a set of pieces is raised to, and how it had to be done.
pub(super) struct Room {
    pub raised: Raised,
    /// The set-in used.
    pub set_in_ft: f64,
}

/// Pieces raised: `apart` keeps each piece's floor, ceiling and walls to themselves (raise.rs). Where the set-in would shut a piece
/// or cut the room in two, less is used, down to none.
pub(super) fn raise_pieces(pieces: &[Piece], o: &ShellOptions, within_ft: f64, apart: bool) -> Result<Room, SohError> {
    let outlines = straight(pieces, within_ft);
    let want = o.set_in_ft.unwrap_or(SET_IN_FT);
    let under = o.under_ft.unwrap_or(if want == 0.0 { 0.0 } else { VOID_CEILING_INSET_FT });
    let least = if o.crew { CREW_CRAWL_FT } else { PLAYER_CRAWL_FT };
    let mut feet = vec![];
    for (i, p) in pieces.iter().enumerate() {
        let points = &outlines[i].0;
        let over = |c: f64| points.iter().map(|q| c - z_of(&p.floor, q)).fold(f64::INFINITY, f64::min);
        // A top that would come down to the floor somewhere leaves the piece as it is.
        let held: Vec<Slope> = o.lowered_ft.filter(|c| over(*c) >= PLAYER_CRAWL_FT).map(|z| Slope { z, ..FLAT }).into_iter().collect();
        let low = points.iter().map(|q| ceiling_at(p, q) - z_of(&p.floor, q)).fold(f64::INFINITY, f64::min);
        let under = if low - under >= PLAYER_CRAWL_FT.min(low / 2.0) { under } else { 0.0 };
        feet.extend(feet_of(p, i, points, within_ft, &held, under));
        if o.crawl {
            feet.push(Foot { piece: i, points: points.clone(), floor: p.floor, ceilings: std::iter::once(Slope { z: p.floor.z + least, ..p.floor }).chain(held).collect() });
        }
    }
    let raised = |strips: &[Vec<Vec<Vec2>>]| raise(&Job { feet: &feet, outlines: &outlines, strips, apart });
    let whole = raised(&vec![vec![]; pieces.len()])?;
    if want <= 0.0 {
        return Ok(Room { raised: whole, set_in_ft: 0.0 });
    }
    let alive = |r: &Raised| r.bodies.iter().flat_map(|b| b.pieces.iter().copied()).collect::<BTreeSet<_>>();
    let (all, bodies) = (alive(&whole), whole.bodies.len());
    let near: Vec<Vec<usize>> = (0..pieces.len()).map(|i| round_corners(i, pieces, &outlines, &whole.joined)).collect();
    let mut tries: Vec<f64> = [1.0, 0.8, 0.6].iter().map(|k| want * k).filter(|d| *d > LEAST_SET_IN_FT).collect();
    tries.extend([LEAST_SET_IN_FT.min(want), LEAST_SET_IN_FT.min(want) / 2.0]);
    for by_ft in tries {
        let mut all_strips = vec![];
        for l in &near {
            all_strips.push(strips(&l.iter().map(|j| &outlines[*j].0).collect::<Vec<_>>(), by_ft)?);
        }
        let r = raised(&all_strips)?;
        if r.bodies.len() == bodies && alive(&r) == all {
            return Ok(Room { raised: r, set_in_ft: by_ft });
        }
    }
    Ok(Room { raised: whole, set_in_ft: 0.0 })
}

/// Pieces as people walk them behind the walls and under the ceiling, for a space of its own: what `walked_shells` makes of them, drawn. A side keeps its number where the
/// outline keeps its corners; a curved one is cut into its flats.
pub(super) fn set_in(pieces: &[Piece], o: &ShellOptions) -> Result<Vec<Piece>, SohError> {
    let want = o.set_in_ft.unwrap_or(SET_IN_FT);
    let under = o.under_ft.unwrap_or(if want == 0.0 { 0.0 } else { VOID_CEILING_INSET_FT });
    let by_ft = raise_pieces(pieces, o, ROUND_WALL_FT, false)?.set_in_ft;
    let joined = raise_pieces(pieces, &ShellOptions { set_in_ft: Some(0.0), ..o.clone() }, ROUND_WALL_FT, false)?.raised.joined;
    let outlines = straight(pieces, ROUND_WALL_FT);
    let mut next = pieces.iter().map(|p| number(&p.id)).filter(|n| n.is_finite()).fold(0.0, f64::max) as u32;
    let mut out = vec![];
    for (i, p) in pieces.iter().enumerate() {
        let points = &outlines[i].0;
        let low = points.iter().map(|q| ceiling_at(p, q) - z_of(&p.floor, q)).fold(f64::INFINITY, f64::min);
        let under = if low - under >= PLAYER_CRAWL_FT.min(low / 2.0) { under } else { 0.0 };
        let ceiling = match &p.ceiling {
            Ceiling::Slope(s) => Ceiling::Slope(Slope { z: s.z - under, ..*s }),
            Ceiling::Dome { z, rise } => Ceiling::Dome { z: z - under, rise: *rise },
        };
        if by_ft <= 0.0 {
            out.push(Piece { ceiling, ..p.clone() });
            continue;
        }
        let near: Vec<&Vec<Vec2>> = round_corners(i, pieces, &outlines, &joined).into_iter().map(|j| &outlines[j].0).collect();
        let mut plan = vec![PlanOutline { id: 1, points: points.clone() }];
        plan.extend(strips(&near, by_ft)?.into_iter().map(|points| PlanOutline { id: 2, points }));
        let map = arrange(&plan)?;
        let mut first = true;
        for r in map.regions.iter().filter(|r| r.over == [1]) {
            let [l] = &r.loops[..] else { return Err(SohError::new("where people can be goes round a wall that stands free there, so it can't be a space of its own. Nothing was changed.")) };
            let mut l: Vec<Vec2> = l.iter().map(|k| map.points[*k as usize]).collect();
            if area_twice(&l).abs() < 0.1 {
                continue;
            }
            if (area_twice(&l) > 0.0) != (area_twice(points) > 0.0) {
                l.reverse();
            }
            // The corner nearest to the outline's first is its first.
            let n = l.len();
            let far = |k: usize| if n == points.len() { (0..n).map(|j| hypot2(l[(k + j) % n][0] - points[j][0], l[(k + j) % n][1] - points[j][1])).sum::<f64>() } else { hypot2(l[k][0] - points[0][0], l[k][1] - points[0][1]) };
            let from = (0..n).min_by(|a, b| far(*a).total_cmp(&far(*b))).unwrap_or(0);
            l.rotate_left(from);
            let id = if std::mem::take(&mut first) {
                p.id.clone()
            } else {
                next += 1;
                format!("p{next}").into()
            };
            out.push(Piece { id, outline: l.into_iter().map(|at| Corner { at, bulge: None }).collect(), ceiling: ceiling.clone(), ..p.clone() });
        }
    }
    if out.is_empty() {
        return Err(SohError::new("the room is too narrow for a walkable space of its own. Nothing was changed."));
    }
    Ok(out)
}

/// Where people are in a room whose walked space goes by what one sees, as a space of its own: behind its walls and under its ceiling. None for one that has its own already, or
/// that nobody walks in, or whose space is fitted to a model or to its points.
pub(super) fn own_walked(r: &RoomRecord) -> Result<Option<Space>, SohError> {
    if r.walked != Walked::Seen {
        return Ok(None);
    }
    let Some((_, o)) = walked_from(r) else { return Ok(None) };
    Ok(match &r.seen {
        Space::Pieces(l) => Some(Space::Pieces(set_in(l, &o)?)),
        Space::Run(run) => Some(Space::Run(super::body_room::within_walls(r, run))),
        _ => None,
    })
}

/// A piece with those that open into it, and those one comes to from there by pieces that all touch it: where pieces meet at a point, the
/// ones across the corner count too, or the corner would be taken for solid that sticks into the room.
fn round_corners(i: usize, pieces: &[Piece], outlines: &[(Vec<Vec2>, Vec<u32>)], joined: &BTreeSet<(usize, usize)>) -> Vec<usize> {
    use crate::companion::rooms::SAME_OUTLINE_FT;
    let with = |i: usize| joined.iter().filter_map(move |(a, b)| if *a == i { Some(*b) } else if *b == i { Some(*a) } else { None });
    let on = |p: &Vec2, l: &[Vec2]| (0..l.len()).any(|k| beside(p, &l[k], &l[(k + 1) % l.len()]) <= SAME_OUTLINE_FT);
    let touches = |j: usize| {
        let (a, b) = (&outlines[i].0, &outlines[j].0);
        let (p, q) = (&pieces[i], &pieces[j]);
        a.iter().filter(|x| on(x, b)).chain(b.iter().filter(|x| on(x, a))).any(|x| floor_at(&p.floor, x).max(floor_at(&q.floor, x)) < ceiling_at(p, x).min(ceiling_at(q, x)))
    };
    let mut out: Vec<usize> = std::iter::once(i).chain(with(i)).collect();
    let mut at = 1;
    while at < out.len() {
        for j in with(out[at]).collect::<Vec<_>>() {
            if !out.contains(&j) && touches(j) {
                out.push(j);
            }
        }
        at += 1;
    }
    out
}

/// A piece's number: 3 of "p3".
fn number(id: &Text) -> f64 {
    id.as_str().and_then(|s| s.strip_prefix('p')?.parse().ok()).unwrap_or(f64::INFINITY)
}

/// Names in a sentence: "p1, p2 and p3".
pub(super) fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// Feet with their meters, as answers give a length.
pub(super) fn long(ft: f64) -> String {
    format!("{} ft ({} m)", f2(ft), f2(ft / crate::format::units::FEET_PER_METER))
}

/// The closed shells people walk in, from pieces.
pub fn walked_shells(pieces: &[Piece], o: &ShellOptions) -> Result<Shells, SohError> {
    if pieces.is_empty() {
        return Ok(Shells::default());
    }
    let curved = pieces.iter().any(|p| matches!(p.ceiling, Ceiling::Dome { .. }) || p.outline.iter().any(|c| c.bulge.is_some_and(|b| b != 0.0)));
    let faces = |r: &Room| r.raised.bodies.iter().map(|b| b.sides.len()).max().unwrap_or(0) as f64;
    let mut within = ROUND_WALL_FT;
    let mut room = raise_pieces(pieces, o, within, false)?;
    while curved && faces(&room) > WALKED_FACES.note && within < 4.0 * ROUND_WALL_FT {
        within *= 1.5;
        room = raise_pieces(pieces, o, within, false)?;
    }
    let want = o.set_in_ft.unwrap_or(SET_IN_FT);
    let mut notes = vec![];
    if room.set_in_ft < want - 1e-9 {
        let by = if room.set_in_ft > 0.0 { format!("{} from the walls instead of {}", long(room.set_in_ft), long(want)) } else { "right up to the walls".to_owned() };
        notes.push(format!("The room is narrow, so people can walk {by}."));
    }
    if within > ROUND_WALL_FT {
        notes.push(format!("The curves of the walkable space are cut coarser, up to {} off, to keep its faces down.", long(within)));
    }
    if faces(&room) > WALKED_FACES.quiet {
        notes.push(format!("The walkable space has {} faces. The game tests each of them for everyone in the room; {} or fewer is lighter.", faces(&room), WALKED_FACES.quiet));
    }
    if o.crawl {
        let least = if o.crew { CREW_CRAWL_FT } else { PLAYER_CRAWL_FT };
        for p in pieces {
            let low = straight_outline(&p.outline, 1.0).0.iter().map(|q| ceiling_at(p, q) - floor_at(&p.floor, q)).fold(f64::INFINITY, f64::min);
            if low < least {
                let who = if o.crew { "crew" } else { "players" };
                notes.push(format!("The crawlspace is {} high at its lowest, and the walkable space is kept {} high for {who}. They stay upright, so their heads show through the ceiling.", long(low), long(least)));
            }
        }
    }
    let name = |i: &usize| pieces[*i].id.to_string();
    for ((a, b), rise) in room.raised.rises.iter().filter(|x| *x.1 > MIDDLE_FT) {
        notes.push(format!("The floors of {} and {} are {} apart where they meet. People can't step up that far; add steps between them.", name(a), name(b), long(*rise)));
    }
    let mut shells: Vec<Shell> = vec![];
    for b in &room.raised.bodies {
        let polys: Vec<Vec<Vec3>> = b.sides.iter().map(|s| s.corners.clone()).collect();
        let lowest = b.pieces.iter().min_by(|x, y| number(&pieces[**x].id).total_cmp(&number(&pieces[**y].id))).map_or(String::new(), name);
        let same = shells.iter().filter(|s| s.key.split('.').next() == Some(&lowest)).count();
        let key = if same == 0 { lowest } else { format!("{lowest}.{}", same + 1) };
        shells.push(Shell { key, faces: faces_from_polygons(&polys, Some("the walkable space"))? });
    }
    if shells.len() > 1 {
        notes.push(format!("The walkable space is in {} separate parts. Crew in one can't go straight to a seat in another.", shells.len()));
    }
    Ok(Shells { shells, notes })
}

static SHELLS: RoomKept<Shells> = RoomKept::new(2048);

/// The walked shells of a space of any kind, in the room's frame: pieces, a corridor's run (runs.rs), a fit (fit.rs), or parts and
/// the hull's inside, whose walked space is given as pieces. Kept while the record is (kept.rs). A fit's levels that aren't one plane
/// aren't in its pieces: make.rs asks fit.rs for those.
pub fn shells_of(r: &Arc<RoomRecord>) -> Result<Shells, SohError> {
    shells_held(r, None)
}

/// The same with the tops held down to a height over the room's floor.
pub fn shells_held(r: &Arc<RoomRecord>, lowered_ft: Option<f64>) -> Result<Shells, SohError> {
    // A fit for a look is a coarser one than a step's.
    SHELLS.get_or(r, lowered_ft.unwrap_or(f64::INFINITY).to_bits() ^ super::body_room::cell_now().to_bits(), || {
        let Some((space, o)) = walked_from(r) else { return Ok(Shells::default()) };
        match space {
            Space::Run(run) => {
                let run = run.clone();
                let height = lowered_ft.map_or(run.height, |h| h.min(run.height));
                run_shells(&Run { height, ..run }, o.set_in_ft.unwrap_or(SET_IN_FT))
            }
            Space::Body(b) => super::body_room::body_shells(r, b, &ShellOptions { lowered_ft, ..o }),
            s => walked_shells(pieces_of(s), &ShellOptions { lowered_ft, ..o }),
        }
    })
}

/// The answers kept for a record hold for `to` too, its plain surfaces and patches with them: it differs in its frame alone.
pub fn carry_shells(from: &Arc<RoomRecord>, to: &Arc<RoomRecord>) {
    SHELLS.carry(from, to);
    super::surfaces::carry_surfaces(from, to);
    super::gravity::carry_patches(from, to);
    super::hands::skin::carry_skins(from, to);
}

/// The space people walk in and how it is made. The seen space is set in from plain walls and kept under a plain ceiling; a walked
/// space of its own is already what the user drew or a fit gave. None for a look-only room.
pub fn walked_from(r: &RoomRecord) -> Option<(&Space, ShellOptions)> {
    let o = ShellOptions { crawl: r.crawl, crew: r.crew, ..ShellOptions::default() };
    match &r.walked {
        Walked::Nowhere => None,
        // Where the down goes round a middle, what people stand on is the walls themselves.
        Walked::Seen if matches!(r.seen, Space::Body(_)) && r.gravity.iter().any(|g| g.on && matches!(g.down, GravityDown::Point { .. } | GravityDown::Line { .. } | GravityDown::Curve { .. })) => Some((&r.seen, ShellOptions { set_in_ft: Some(0.0), under_ft: Some(0.0), ..o })),
        Walked::Seen => {
            let set_in_ft = if r.surfaces.walls { None } else { Some(0.0) };
            let under_ft = Some(if r.surfaces.ceiling { VOID_CEILING_INSET_FT } else { 0.0 });
            Some((&r.seen, ShellOptions { set_in_ft, under_ft, ..o }))
        }
        Walked::Space(s) => Some((s, ShellOptions { set_in_ft: Some(0.0), ..o })),
    }
}

/// The record as people walk it: with the flights that run within the room as pieces of its own, and without the pieces that are lift
/// cars, which carry their own space. The same `Arc` when it has neither.
pub fn walked_record(c: &Companion, key: &Text, r: &Arc<RoomRecord>) -> Result<Arc<RoomRecord>, SohError> {
    if !c.rooms.as_ref().is_some_and(|e| !e.links.is_empty()) {
        return Ok(r.clone());
    }
    let (steps, cars) = (super::steps::pieces_in(c, key)?, super::lifts::car_pieces(c, key));
    let drawn = |s: &Space| match s {
        Space::Pieces(p) => Some(Space::Pieces(p.iter().filter(|p| !cars.contains(&p.id)).chain(&steps).cloned().collect())),
        _ => None,
    };
    if steps.is_empty() && cars.is_empty() {
        return Ok(r.clone());
    }
    Ok(match &r.walked {
        Walked::Seen => drawn(&r.seen).map(|seen| Arc::new(RoomRecord { seen, ..(**r).clone() })),
        Walked::Space(s) => drawn(s).map(|s| Arc::new(RoomRecord { walked: Walked::Space(Box::new(s)), ..(**r).clone() })),
        Walked::Nowhere => None,
    }
    .unwrap_or_else(|| r.clone()))
}

/// The pieces of a space, when it has any: what the user drew or a fit was turned into.
pub fn pieces_of(s: &Space) -> &[Piece] {
    match s {
        Space::Pieces(p) | Space::Fit { pieces: p, .. } => p,
        Space::Run(_) | Space::Parts(_) | Space::Hull { .. } | Space::Filled { .. } | Space::Body(_) => &[],
    }
}

/// The next free piece id: p and one more than the highest number the room has held, in its pieces and in the keys of its parts,
/// edges and areas.
pub fn next_piece_id(r: &RoomRecord) -> String {
    let mut most = 0.0;
    let mut see = |t: &str| {
        for word in t.split([' ', '.']) {
            most = f64::max(most, word.strip_prefix('p').and_then(|n| n.parse::<u32>().ok()).map_or(0.0, f64::from));
        }
    };
    let walked = if let Walked::Space(s) = &r.walked { pieces_of(s) } else { &[] };
    pieces_of(&r.seen).iter().chain(walked).for_each(|p| see(&p.id.to_string()));
    r.parts.iter().for_each(|p| {
        see(&p.key.to_string());
        p.surfaces.iter().flat_map(|l| l.iter()).for_each(|m| see(&m.key.to_string()));
    });
    r.open_edges.iter().chain(&super::platforms::held_edges(r)).for_each(|k| see(&k.to_string()));
    let areas = r.light.iter().map(|a| &a.pieces).chain(r.gravity.iter().map(|a| &a.pieces));
    areas.flatten().flatten().for_each(|k| see(&k.to_string()));
    format!("p{}", most + 1.0)
}

/// How many closed sets of faces a mesh is, by the corners they share: each triangle's set, counted from 0.
pub(super) fn separate(faces: &Arc<Mesh>) -> Vec<usize> {
    let mut w = Welder::new();
    let tris: Vec<[usize; 3]> = mesh_tris(faces).map(|t| t.map(|p| w.id(&p) as usize)).collect();
    let mut uf: Vec<usize> = (0..w.count()).collect();
    fn find(uf: &mut [usize], mut x: usize) -> usize {
        while uf[x] != x {
            uf[x] = uf[uf[x]];
            x = uf[x];
        }
        x
    }
    for t in &tris {
        for k in 1..3 {
            let (a, b) = (find(&mut uf, t[0]), find(&mut uf, t[k]));
            uf[a.max(b)] = a.min(b);
        }
    }
    let mut names: HashMap<usize, usize> = HashMap::new();
    tris.iter()
        .map(|t| {
            let (root, next) = (find(&mut uf, t[0]), names.len());
            *names.entry(root).or_insert(next)
        })
        .collect()
}

/// The faces that lie on another of the same mesh, by number.
pub(super) fn coinciding(faces: &Arc<Mesh>) -> Vec<u32> {
    let mut all = vec![];
    for f in 0..faces.faces() {
        for t in faces.shape.pos.view().tris_of(faces.tris(f)) {
            let n = crate::vec3::cross(&sub(t[1], t[0]), &sub(t[2], t[0]));
            if let Some(n) = crate::vec3::unit_div_over(&n, crate::vec3::length(&n), 1e-12) {
                all.push((f, n, t.map(|p| *p)));
            }
        }
    }
    let mut out = BTreeSet::new();
    for (i, (f, n, a)) in all.iter().enumerate() {
        for (g, m, b) in &all[i + 1..] {
            if f == g || dot(n, m).abs() < 1.0 - 1e-9 || b.iter().any(|p| dot(&sub(p, &a[0]), n).abs() > 1e-4) {
                continue;
            }
            let [x, y] = crate::build::hull::kernel::plane_axes(n);
            let flat = |t: &[Vec3; 3]| t.map(|p| [dot(&p, &x), dot(&p, &y)]);
            if share_area(&flat(a), &flat(b)) {
                out.extend([*f, *g]);
            }
        }
    }
    out.into_iter().collect()
}

/// Whether two triangles in a plane share more than a border.
fn share_area(a: &[Vec2; 3], b: &[Vec2; 3]) -> bool {
    let apart = |a: &[Vec2; 3], b: &[Vec2; 3]| {
        let turn = area_twice(a).signum();
        (0..3).any(|i| {
            let (p, q) = (&a[i], &a[(i + 1) % 3]);
            let Some(d) = way(p, q) else { return false };
            b.iter().all(|r| turn * cross2(&d, &[r[0] - p[0], r[1] - p[1]]) <= 1e-3)
        })
    };
    !apart(a, b) && !apart(b, a)
}

/// Whether a shell is what the game needs of a void: closed, flat, no face on another, one shell. The first fault in words.
pub fn shell_fault(faces: &Arc<Mesh>) -> Option<String> {
    let at = |p: &Vec3| format!("({}, {}, {})", f2(p[0]), f2(p[1]), f2(p[2]));
    if faces.faces() == 0 {
        return Some("it has no faces".to_owned());
    }
    if let Some(e) = open_edges(faces).first() {
        return Some(format!("it is open along an edge from {} to {}", at(&e.a), at(&e.b)));
    }
    if let Some(f) = non_planar_faces(faces).first() {
        return Some(format!("face {f} isn't flat"));
    }
    if signed_volume(faces) <= 0.0 {
        return Some("it is inside out".to_owned());
    }
    if let Some(f) = coinciding(faces).first() {
        return Some(format!("face {f} lies on another"));
    }
    let sets = separate(faces).iter().max().map_or(0, |m| m + 1);
    (sets > 1).then(|| format!("it is {sets} shells in one part"))
}

/// The outline of a caller's corners, checked as a room's: three corners or more that hold an area.
pub(super) fn outline_fault(o: &[Corner]) -> Option<&'static str> {
    (area_twice(&straight_outline(o, 0.1).0).abs() < 0.01).then_some("the outline holds no floor")
}
