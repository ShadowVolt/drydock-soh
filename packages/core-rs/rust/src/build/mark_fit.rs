// SPDX-License-Identifier: MIT
//! Where a mark fits on the hull (job 3): the one rule behind the preview, Show room and the edits of build/marks.rs. Units are feet.
//!
//! **The rule.** The faces near the place are cut to the mark's box (Sutherland-Hodgman, in the mark's own frame: across, up, out).
//! - *Covered:* what lies within FLAT_FT of the plane and faces the mark's side is **taken away** from the box, piece by piece. Areas are
//!   never added up: two plates in one place would count twice and hide a hole. Something left over means the hull ends or bends there.
//! - *Blocked:* anything drawn, whichever way it faces, that reaches into the room from FLAT_FT to ROOM_FT over the plane.
//!
//! **Slivers.** Each covering piece is grown by half of SEAM_FT, round its corners too, so that the seam between two plates is no hole while
//! a hole keeps its size. What is left counts only from a small area on.
//!
//! **A gentle curve told from a bend.** The *surface* is what is reached from the place over pieces that touch and lean less than
//! GENTLE_DEG from the mark's plane. Where the flat cover fails and the surface goes on, the hull bends; where it doesn't, it ends. A mark
//! laid over bends asks for the surface in place of the plane, and measures the room over it.
//!
//! The answer hangs on the numbers alone: nothing here is kept but the faces' boxes, and ties go by size, then by number.

use crate::build::hull::kernel::closest_on_tri;
use crate::companion::surface_sheets::lines_of;
use crate::companion::Companion;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::decode_face_attr;
use crate::format::part_types::{BUILD_ZONE, CUTTING_JIG, DECAL_JIG, DOOR_JIG, HULL, LAUNCH_TUBE_JIG, LIFT, MESH, SITE, SKETCH, TURRET, WINDOW_JIG};
use crate::format::parts::{part_family, Family, Part, PartBody, PartId, StateId};
use crate::given::{FacesOrAll, StateOrAll};
use crate::mesh::Mesh;
use crate::model::index::{Box3, BoxTree};
use crate::texture::decal::{DECAL_OFFSET_FT, DECAL_OFFSET_RANGE_FT};
use crate::texture::overlay_parts::overlays_kept;
use crate::texture::uv::UvSelection;
use crate::vec3::{add_scaled, box_of, cross, dot, length, sub, unit_div_over, Bounds, Vec2, Vec3};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// How far from the mark's plane the hull may lie under it.
pub const FLAT_FT: f64 = 0.01;
/// The room a mark needs over it.
pub const ROOM_FT: f64 = 0.5;
/// The widest seam between two plates that is no hole.
const SEAM_FT: f64 = 0.01;
/// How far a surface may lean from the mark's plane and still go on under it.
pub const GENTLE_DEG: f64 = 30.0;
/// How far from the point given the hull is looked for: a pointer may have met a panel line or a mark over it.
const REACH_FT: f64 = 0.25;
/// Pieces nearer than this touch.
pub(super) const TOUCH_FT: f64 = 0.01;
/// How much higher than what it lies over a mark goes.
const OVER_FT: f64 = 0.002;
/// What is left of a box uncovered counts from this many square feet on, or from this share of a small box.
const HOLE_FT2: f64 = 1e-4;
const HOLE_SHARE: f64 = 0.01;
/// A wall that stands right on the box's edge isn't in it.
const RIM_FT: f64 = 1e-4;

fn gentle_cos() -> f64 {
    crate::js::jsmath::cos(GENTLE_DEG.to_radians())
}

pub(super) fn unit(a: &Vec3) -> Option<Vec3> {
    unit_div_over(a, length(a), 1e-12)
}

/// The mark's frame: `o` on the hull, `r` across as it reads, `u` up, `n` out.
#[derive(Clone, Copy, Debug)]
pub(super) struct Frame {
    pub o: Vec3,
    pub r: Vec3,
    pub u: Vec3,
    pub n: Vec3,
}

impl Frame {
    /// The frame at `o` facing `n`, its top toward `up`: the ship's up when that is left out, or ahead on a face that looks up or down.
    /// None when `up` points along `n`.
    pub fn new(o: Vec3, n: Vec3, up: Option<&Vec3>) -> Option<Frame> {
        let up = up.copied().unwrap_or(if n[2].abs() > 0.9 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] });
        let up = unit(&up)?;
        let flat = add_scaled(&up, &n, -dot(&up, &n));
        let u = unit_div_over(&flat, length(&flat), 1e-6)?;
        Some(Frame { o, r: cross(&u, &n), u, n })
    }

    pub fn to(&self, p: &Vec3) -> Vec3 {
        let q = sub(p, &self.o);
        [dot(&q, &self.r), dot(&q, &self.u), dot(&q, &self.n)]
    }

    pub fn from(&self, q: &Vec3) -> Vec3 {
        add_scaled(&add_scaled(&add_scaled(&self.o, &self.r, q[0]), &self.u, q[1]), &self.n, q[2])
    }
}

/// The mark's box in its frame, x and y from and to. The place is at 0, 0, which needn't be its middle: lettering hangs under its line.
#[derive(Clone, Copy, Debug)]
pub(super) struct Rect {
    pub lo: Vec2,
    pub hi: Vec2,
}

impl Rect {
    fn grown(&self, by: f64) -> Rect {
        Rect { lo: self.lo.map(|x| x - by), hi: self.hi.map(|x| x + by) }
    }
    fn area(&self) -> f64 {
        (self.hi[0] - self.lo[0]) * (self.hi[1] - self.lo[1])
    }
    fn reach(&self) -> f64 {
        self.lo.iter().chain(&self.hi).fold(0.0, |a: f64, x| a.max(x.abs()))
    }
    /// Bottom left, bottom right, top right, top left.
    pub fn corners(&self) -> [Vec2; 4] {
        [self.lo, [self.hi[0], self.lo[1]], self.hi, [self.lo[0], self.hi[1]]]
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Role {
    /// A Hull or Mesh part's: a mark can lie on it.
    Hull,
    /// Of a part that lies over the hull.
    Over,
    /// Of anything else the game draws.
    Other,
}

/// One triangle of the ship near the place.
#[derive(Clone)]
pub(super) struct Near<'d> {
    pub part: PartId,
    state: Option<StateId>,
    pub mesh: &'d Arc<Mesh>,
    pub face: u32,
    /// Its place among the mesh's triangles.
    pub tri: u32,
    /// Its corners as stored.
    pub p: [&'d Vec3; 3],
    /// Outward, by the winding: that side the game draws.
    pub n: Vec3,
    role: Role,
}

/// The meshes of a part that the game draws as solid, in the state it is saved in. Voids, paths and barriers aren't drawn, nor are jigs and
/// spots. A lift's car stands in its shaft and is left out.
fn drawn(p: &Part) -> Vec<(Option<StateId>, &Arc<Mesh>)> {
    let hidden = matches!(p.ty, DOOR_JIG | WINDOW_JIG | LAUNCH_TUBE_JIG | CUTTING_JIG | DECAL_JIG | SITE | BUILD_ZONE | SKETCH | LIFT);
    let unseen = matches!(part_family(p.ty), None | Some(Family::Icon | Family::Console | Family::Post | Family::Void | Family::Path | Family::Fence | Family::Barrier));
    if hidden || unseen {
        return vec![];
    }
    match &p.body {
        PartBody::List { mesh, .. } | PartBody::Quad { mesh, .. } => vec![(None, mesh)],
        // A turret shows its base and its gun, states 0 and 1.
        PartBody::State(s) => s.meshes.iter().filter(|m| if p.ty == TURRET { m.state.0 <= 1 } else { m.state == s.current }).map(|m| (Some(m.state), &m.mesh)).collect(),
        PartBody::Path(_) => vec![],
    }
}

/// What a place is judged against: the design, what lies over the hull, and the parts that don't count (the mark being changed).
pub(super) struct Ship<'d> {
    d: &'d Arc<Design>,
    c: &'d Arc<Companion>,
    over: Arc<BTreeSet<PartId>>,
    skip: Vec<PartId>,
}

impl<'d> Ship<'d> {
    pub fn new(d: &'d Arc<Design>, c: &'d Arc<Companion>, skip: Vec<PartId>) -> Result<Ship<'d>, SohError> {
        Ok(Ship { d, c, over: overlays_kept(d, c)?, skip })
    }

    fn role(&self, p: &Part) -> Role {
        if self.over.contains(&p.id) {
            Role::Over
        } else if p.ty == HULL || p.ty == MESH {
            Role::Hull
        } else {
            Role::Other
        }
    }

    /// The triangles whose faces' boxes meet `b`, by part and number. Hidden parts are among them: hiding is the designer's alone.
    fn near(&self, b: &Bounds) -> Vec<Near<'d>> {
        let mut places = vec![];
        self.d.parts.index().parts(&self.d.parts).meeting(&Box3::around(b), &mut places);
        let mut out = vec![];
        let mut faces = vec![];
        for p in places.iter().filter_map(|i| self.d.parts.get(*i as usize)).filter(|p| !self.skip.contains(&p.id)) {
            let role = self.role(p);
            for (state, mesh) in drawn(p) {
                tree(mesh).meeting(&Box3::around(b), &mut faces);
                for face in &faces {
                    out.extend(tris_of(mesh, *face).map(|(tri, p3, n)| Near { part: p.id, state, mesh, face: *face, tri, p: p3, n, role }));
                }
            }
        }
        out
    }

    /// Every triangle a mark can lie on that faces within `cos` of `n`.
    fn hull_facing(&self, n: &Vec3, cos: f64) -> Vec<Near<'d>> {
        let live = self.d.parts.index();
        let mut out = vec![];
        for (i, p) in self.d.parts.iter().enumerate() {
            if !live.is_live(i as u32) || self.role(p) != Role::Hull || self.skip.contains(&p.id) {
                continue;
            }
            for (state, mesh) in drawn(p) {
                for face in 0..mesh.faces() {
                    out.extend(tris_of(mesh, face).filter(|t| dot(&t.2, n) >= cos).map(|(tri, p3, n)| Near { part: p.id, state, mesh, face, tri, p: p3, n, role: Role::Hull }));
                }
            }
        }
        out
    }

    /// The hull under a point: the nearest triangle within REACH_FT that faces `normal`'s side, when one is given, and the point on it. Of
    /// several as near, the widest: a sliver's own plane is worth little.
    pub fn foot(&self, at: &Vec3, normal: Option<&Vec3>) -> Option<(Near<'d>, Vec3)> {
        let b = Bounds { min: at.map(|x| x - REACH_FT), max: at.map(|x| x + REACH_FT) };
        let all = self.near(&b).into_iter().filter(|t| t.role == Role::Hull && normal.is_none_or(|n| dot(n, &t.n) > 0.0));
        let met: Vec<(f64, Near<'d>, Vec3)> = all
            .map(|t| {
                let q = closest_on_tri(at, &t.p.map(|p| *p));
                (length(&sub(&q, at)), t, q)
            })
            .filter(|x| x.0 <= REACH_FT)
            .collect();
        let least = met.iter().fold(f64::INFINITY, |a, x| a.min(x.0));
        // The first of equals stays, and they come by number.
        let mut best: Option<(f64, Near<'d>, Vec3)> = None;
        for (gap, t, q) in met {
            let area = length(&t.normal2());
            if gap <= least + 1e-4 && best.as_ref().is_none_or(|b| area > b.0) {
                best = Some((area, t, q));
            }
        }
        best.map(|(_, t, q)| (t, q))
    }
}

/// The boxes of a mesh's faces, kept with it.
fn tree(m: &Arc<Mesh>) -> &BoxTree {
    m.shape.memo.get_or_init(Box::default).face_tree.get_or_init(|| {
        let pos = m.shape.pos.view();
        BoxTree::new((0..m.faces()).filter_map(|f| Some((Box3::around(&box_of(pos.iter_of(m.corners(f)))?), f))).collect())
    })
}

/// A face's triangles with an area, each with its number and outward normal; none of a face that can't be seen at all.
pub(super) fn tris_of(m: &Arc<Mesh>, face: u32) -> impl Iterator<Item = (u32, [&Vec3; 3], Vec3)> {
    let seen = decode_face_attr(m.attr(face)).map_or(true, |a| a.opacity != Some(0.0));
    let tris = if seen { m.tris(face) } else { 0..0 };
    let first = tris.start;
    m.shape.pos.view().tris_of(tris).enumerate().filter_map(move |(k, p)| {
        // Stored clockwise as seen from outside.
        Some((first + k as u32, p, unit(&cross(&sub(p[2], p[0]), &sub(p[1], p[0])))?))
    })
}

impl Near<'_> {
    fn normal2(&self) -> Vec3 {
        cross(&sub(self.p[2], self.p[0]), &sub(self.p[1], self.p[0]))
    }
}

// ------------------------------------------------------------------ cutting

/// The part of a convex polygon where `side` is 0 or more. A flat polygon seen from its edge is cut as well as any other.
pub(super) fn keep(poly: &[Vec3], side: impl Fn(&Vec3) -> f64) -> Vec<Vec3> {
    let mut out = Vec::with_capacity(poly.len() + 1);
    for (i, a) in poly.iter().enumerate() {
        let b = &poly[(i + 1) % poly.len()];
        let (sa, sb) = (side(a), side(b));
        if sa >= 0.0 {
            out.push(*a);
        }
        if (sa >= 0.0) != (sb >= 0.0) {
            let t = sa / (sa - sb);
            out.push(std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t));
        }
    }
    out
}

pub(super) fn in_rect(poly: &[Vec3], r: &Rect) -> Vec<Vec3> {
    let mut p = poly.to_vec();
    for k in 0..2 {
        if p.iter().any(|q| q[k] < r.lo[k]) {
            p = keep(&p, |q| q[k] - r.lo[k]);
        }
        if p.iter().any(|q| q[k] > r.hi[k]) {
            p = keep(&p, |q| r.hi[k] - q[k]);
        }
    }
    p
}

fn between(poly: &[Vec3], lo: f64, hi: f64) -> Vec<Vec3> {
    keep(&keep(poly, |q| q[2] - lo), |q| hi - q[2])
}

/// Twice a polygon's own area, whichever way it lies.
pub(super) fn twice_area3(p: &[Vec3]) -> f64 {
    let sum = p.windows(2).skip(1).fold([0.0; 3], |s: Vec3, w| {
        let c = cross(&sub(&w[0], &p[0]), &sub(&w[1], &p[0]));
        [s[0] + c[0], s[1] + c[1], s[2] + c[2]]
    });
    length(&sum)
}

fn twice_area2(p: &[Vec2]) -> f64 {
    p.iter().enumerate().fold(0.0, |s, (i, a)| {
        let b = &p[(i + 1) % p.len()];
        s + a[0] * b[1] - b[0] * a[1]
    })
}

/// What covers a part of the box: a convex shape as the half planes it is in, each [x, y, how far], and its box.
struct Cover {
    sides: Vec<[f64; 3]>,
    lo: Vec2,
    hi: Vec2,
    area: f64,
}

/// A piece as a cover, seen from outside, grown by `by` on all sides. A corner is cut off square to its middle line, so a sharp one doesn't
/// grow into a spike. None for a piece seen from its edge.
fn cover(poly: &[Vec3], by: f64) -> Option<Cover> {
    let mut p: Vec<Vec2> = vec![];
    for q in poly {
        if p.last().is_none_or(|l| (l[0] - q[0]).abs() > 1e-9 || (l[1] - q[1]).abs() > 1e-9) {
            p.push([q[0], q[1]]);
        }
    }
    while p.len() > 1 && (p[0][0] - p[p.len() - 1][0]).abs() <= 1e-9 && (p[0][1] - p[p.len() - 1][1]).abs() <= 1e-9 {
        p.pop();
    }
    if p.len() < 3 {
        return None;
    }
    let area = twice_area2(&p) / 2.0;
    if !(area.abs() > 1e-10) {
        return None;
    }
    if area < 0.0 {
        p.reverse();
    }
    let n = p.len();
    let out: Vec<Vec2> = (0..n)
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % n]);
            let (x, y) = (b[0] - a[0], b[1] - a[1]);
            let l = (x * x + y * y).sqrt();
            [y / l, -x / l]
        })
        .collect();
    let mut sides: Vec<[f64; 3]> = (0..n).map(|i| [out[i][0], out[i][1], out[i][0] * p[i][0] + out[i][1] * p[i][1] + by]).collect();
    if by > 0.0 {
        for i in 0..n {
            let (a, b) = (out[(i + n - 1) % n], out[i]);
            if a[0] * b[0] + a[1] * b[1] < 0.5 {
                // Between two sides that nearly face each other the way out is along either.
                let (x, y) = (a[0] + b[0], a[1] + b[1]);
                let l = (x * x + y * y).sqrt();
                let m = if l > 1e-6 { [x / l, y / l] } else { [-a[1], a[0]] };
                sides.push([m[0], m[1], m[0] * p[i][0] + m[1] * p[i][1] + by]);
            }
        }
    }
    let lo = [0, 1].map(|k| p.iter().fold(f64::INFINITY, |a, q| a.min(q[k])) - by * 1.5);
    let hi = [0, 1].map(|k| p.iter().fold(f64::NEG_INFINITY, |a, q| a.max(q[k])) + by * 1.5);
    Some(Cover { sides, lo, hi, area: area.abs() })
}

/// The part of a convex shape inside a half plane, or outside it.
fn half(p: &[Vec2], s: &[f64; 3], inside: bool) -> Vec<Vec2> {
    let mut out = Vec::with_capacity(p.len() + 1);
    let side = |q: &Vec2| {
        let d = s[2] - q[0] * s[0] - q[1] * s[1];
        if inside { d } else { -d }
    };
    for (i, a) in p.iter().enumerate() {
        let b = &p[(i + 1) % p.len()];
        let (sa, sb) = (side(a), side(b));
        if sa >= 0.0 {
            out.push(*a);
        }
        if (sa >= 0.0) != (sb >= 0.0) {
            let t = sa / (sa - sb);
            out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
    }
    out
}

/// Less than this of a shape is rounding.
const CRUMB_FT2: f64 = 1e-9;

/// What is left of the shapes once the covers are taken away.
fn uncovered(mut left: Vec<Vec<Vec2>>, mut covers: Vec<Cover>) -> Vec<Vec<Vec2>> {
    // The large ones first, so that little is left to hold the many small ones against.
    covers.sort_by(|a, b| b.area.total_cmp(&a.area));
    for c in &covers {
        if left.is_empty() {
            break;
        }
        let mut next = Vec::with_capacity(left.len());
        for p in left {
            let apart = (0..2).any(|k| p.iter().all(|q| q[k] <= c.lo[k]) || p.iter().all(|q| q[k] >= c.hi[k]));
            if apart || c.sides.iter().any(|s| half(&p, s, true).len() < 3) {
                next.push(p);
                continue;
            }
            let mut rest = p;
            for s in &c.sides {
                let out = half(&rest, s, false);
                if out.len() > 2 && twice_area2(&out) > CRUMB_FT2 {
                    next.push(out);
                }
                rest = half(&rest, s, true);
                if rest.len() < 3 {
                    break;
                }
            }
        }
        left = next;
    }
    left
}

/// A box in as many tiles as the number of covers asks for.
fn tiles(r: &Rect, covers: usize) -> Vec<Vec<Vec2>> {
    let k = ((covers as f64 / 8.0).sqrt().ceil() as usize).clamp(1, 24);
    let at = |i: usize, a: usize| r.lo[a] + (r.hi[a] - r.lo[a]) * i as f64 / k as f64;
    (0..k * k).map(|i| (i % k, i / k)).map(|(x, y)| Rect { lo: [at(x, 0), at(y, 1)], hi: [at(x + 1, 0), at(y + 1, 1)] }.corners().to_vec()).collect()
}

fn area_of(all: &[Vec<Vec2>]) -> f64 {
    all.iter().fold(0.0, |s, p| s + twice_area2(p) / 2.0)
}

/// Whether what is left of a box is more than slivers.
fn is_hole(left: &[Vec<Vec2>], r: &Rect) -> bool {
    area_of(left) > HOLE_FT2.min(HOLE_SHARE * r.area())
}

// ------------------------------------------------------------------ the surface

/// How far apart two straight pieces come.
fn segments_apart(a: &Vec3, b: &Vec3, c: &Vec3, d: &Vec3) -> f64 {
    let (u, v, w) = (sub(b, a), sub(d, c), sub(a, c));
    let (uu, uv, vv, uw, vw) = (dot(&u, &u), dot(&u, &v), dot(&v, &v), dot(&u, &w), dot(&v, &w));
    let den = uu * vv - uv * uv;
    let mut s = if den > 1e-12 * uu * vv { ((uv * vw - vv * uw) / den).clamp(0.0, 1.0) } else { 0.0 };
    let mut t = if vv > 0.0 { (uv * s + vw) / vv } else { 0.0 };
    if !(0.0..=1.0).contains(&t) {
        t = t.clamp(0.0, 1.0);
    }
    if uu > 0.0 {
        s = ((uv * t - uw) / uu).clamp(0.0, 1.0);
    }
    length(&sub(&add_scaled(a, &u, s), &add_scaled(c, &v, t)))
}

/// How far a point is from a convex polygon.
pub(super) fn from_polygon(p: &Vec3, poly: &[Vec3]) -> f64 {
    (1..poly.len().saturating_sub(1)).fold(f64::INFINITY, |a, k| a.min(length(&sub(p, &closest_on_tri(p, &[poly[0], poly[k], poly[k + 1]])))))
}

pub(super) fn touch(a: &[Vec3], b: &[Vec3], within: f64) -> bool {
    let sides = |p: &[Vec3]| (0..p.len()).map(|i| (p[i], p[(i + 1) % p.len()])).collect::<Vec<_>>();
    let sb = sides(b);
    sides(a).iter().any(|(p, q)| sb.iter().any(|(r, s)| segments_apart(p, q, r, s) <= within)) || a.iter().any(|p| from_polygon(p, b) <= within) || b.iter().any(|p| from_polygon(p, a) <= within)
}

/// A piece of the hull inside the box, in the mark's frame.
#[derive(Clone)]
pub(super) struct Piece {
    /// Its triangle's place in the list judged.
    pub of: usize,
    pub poly: Vec<Vec3>,
    /// The cosine of how far it leans.
    pub c: f64,
}

/// The boxes of some pieces, grown.
fn piece_boxes(all: &[Piece], by: f64) -> Vec<Box3> {
    all.iter().map(|p| box_of(&p.poly).map_or(Box3::EVERYTHING, |b| Box3::around(&Bounds { min: b.min.map(|x| x - by), max: b.max.map(|x| x + by) }))).collect()
}

/// The pieces reached from the one the place is on, over pieces that touch. `pieces` lean no more than they may.
fn reached(pieces: &[Piece]) -> Vec<bool> {
    let mut on = vec![false; pieces.len()];
    let gap: Vec<f64> = pieces.iter().map(|p| from_polygon(&[0.0; 3], &p.poly)).collect();
    let least = gap.iter().fold(f64::INFINITY, |a, g| a.min(*g));
    // The place may lie in a seam, or a hair off the plane that was fitted.
    let mut todo: Vec<usize> = (0..pieces.len()).filter(|i| gap[*i] <= least + 1e-6 && gap[*i] <= 2.0 * TOUCH_FT).collect();
    todo.iter().for_each(|i| on[*i] = true);
    let boxes = piece_boxes(pieces, TOUCH_FT);
    let tree = BoxTree::new(boxes.iter().enumerate().map(|(i, b)| (*b, i as u32)).collect());
    let mut near = vec![];
    while let Some(i) = todo.pop() {
        tree.meeting(&boxes[i], &mut near);
        for j in near.iter().map(|j| *j as usize) {
            if !on[j] && touch(&pieces[i].poly, &pieces[j].poly, TOUCH_FT) {
                on[j] = true;
                todo.push(j);
            }
        }
    }
    on
}

/// How high polygon `a` lies over the surface pieces it is over: the least and the most. None when it is over none.
fn height_over(a: &[Vec3], surface: &[(&Piece, Cover)]) -> Option<(f64, f64)> {
    let mut out: Option<(f64, f64)> = None;
    for (s, c) in surface {
        let Some((p0, n)) = plane_of(&s.poly) else { continue };
        let mut q = a.to_vec();
        for side in &c.sides {
            q = keep(&q, |p| side[2] - p[0] * side[0] - p[1] * side[1]);
        }
        for p in &q {
            // Straight up from the piece's plane, along the mark's own way out.
            let h = dot(&sub(p, &p0), &n) / n[2];
            out = Some(out.map_or((h, h), |(lo, hi)| (lo.min(h), hi.max(h))));
        }
    }
    out
}

/// A polygon's plane, turned to face out.
fn plane_of(p: &[Vec3]) -> Option<(Vec3, Vec3)> {
    let sum = p.windows(2).skip(1).fold([0.0; 3], |s: Vec3, w| {
        let c = cross(&sub(&w[0], &p[0]), &sub(&w[1], &p[0]));
        [s[0] + c[0], s[1] + c[1], s[2] + c[2]]
    });
    let n = unit(&sum)?;
    Some((p[0], if n[2] < 0.0 { n.map(|x| -x) } else { n })).filter(|x| x.1[2] > 1e-6)
}

// ------------------------------------------------------------------ the rule

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Why {
    Bent,
    Edge,
    Blocked,
}

/// What the rule says of one box.
pub(super) struct Judged {
    pub why: Option<Why>,
    pub frame: Frame,
    /// Triangles in the way, or where it bends, by place in the list judged.
    pub at: Vec<usize>,
    pub stretch: f64,
    /// Decals and marks under it.
    pub over: BTreeSet<PartId>,
    /// How far off the hull it has to lie.
    pub lift: f64,
    /// For a mark laid over bends: the surface under it. Empty where it lies flat.
    pub surface: Vec<Piece>,
}

/// What is asked of a place.
#[derive(Clone, Copy)]
pub(super) struct Ask {
    pub over_bends: bool,
    pub offset: Option<f64>,
}

/// All the triangles that a box as far as `r` reaches could be judged by, whichever plane is fitted.
pub(super) fn around<'d>(ship: &Ship<'d>, f: &Frame, r: &Rect) -> Vec<Near<'d>> {
    // A surface that leans GENTLE_DEG rises by 0.58 of the way.
    let deep = 0.6 * 2f64.sqrt() * r.reach() + ROOM_FT + REACH_FT;
    let g = r.grown(0.05 + 0.02 * r.reach());
    let ends: Vec<Vec3> = g.corners().iter().flat_map(|c| [-deep, deep].map(|z| f.from(&[c[0], c[1], z]))).collect();
    box_of(&ends).map_or_else(Vec::new, |b| ship.near(&b))
}

/// The mark's plane at a place of the hull: that of the triangle there, then that of all the hull in it under the box, by area, so that a
/// sliver under the pointer doesn't tilt the mark.
fn fitted(near: &[Near<'_>], first: &Frame, up: Option<&Vec3>, r: &Rect) -> Frame {
    let mut f = *first;
    for _ in 0..3 {
        let (mut n, mut mid, mut area) = ([0.0; 3], [0.0; 3], 0.0);
        for t in near.iter().filter(|t| t.role == Role::Hull && dot(&t.n, &f.n) > gentle_cos()) {
            let q = between(&in_rect(&t.p.map(|p| f.to(p)), r), -FLAT_FT, FLAT_FT);
            let a = if q.len() < 3 { 0.0 } else { twice_area3(&q) };
            if a > 0.0 {
                let c: f64 = q.iter().map(|p| p[2]).sum::<f64>() / q.len() as f64;
                n = add_scaled(&n, &t.n, a);
                let m = [0, 1].map(|k| q.iter().map(|p| p[k]).sum::<f64>() / q.len() as f64);
                mid = add_scaled(&mid, &[m[0], m[1], c], a);
                area += a;
            }
        }
        let Some(n) = unit(&n).filter(|_| area > 0.0) else { return f };
        // The place itself, moved along the way out onto the plane through the middle of what lies there.
        let mid = f.from(&mid.map(|x| x / area));
        let o = add_scaled(&f.o, &n, dot(&sub(&mid, &f.o), &n));
        let Some(next) = Frame::new(o, n, up) else { return f };
        let still = length(&sub(&next.n, &f.n)) < 1e-9 && length(&sub(&next.o, &f.o)) < 1e-9;
        f = next;
        if still {
            break;
        }
    }
    f
}

/// Whether a mark's box fits at a place: the whole rule.
pub(super) fn judge(c: &Companion, near: &[Near<'_>], first: &Frame, up: Option<&Vec3>, r: &Rect, ask: &Ask) -> Judged {
    let f = fitted(near, first, up, r);
    let inner = r.grown(-RIM_FT);
    let gentle = gentle_cos();
    let mut hull: Vec<Piece> = vec![];
    // What stands over the plane, and what lies on the hull, each cut to the box.
    let (mut above, mut over): (Vec<(usize, Vec<Vec3>)>, Vec<(usize, Vec<Vec3>)>) = (vec![], vec![]);
    for (i, t) in near.iter().enumerate() {
        let local = t.p.map(|p| f.to(p));
        if (0..2).any(|k| local.iter().all(|q| q[k] <= r.lo[k]) || local.iter().all(|q| q[k] >= r.hi[k])) {
            continue;
        }
        let poly = in_rect(&local, r);
        if poly.len() < 3 {
            continue;
        }
        let lean = dot(&t.n, &f.n);
        match t.role {
            Role::Over if lean > 0.5 => over.push((i, poly)),
            Role::Over => {}
            role => {
                if poly.iter().any(|q| q[2] > FLAT_FT) || ask.over_bends {
                    let q = in_rect(&poly, &inner);
                    if q.len() > 2 && twice_area3(&q) > 1e-9 {
                        above.push((i, q));
                    }
                }
                if role == Role::Hull && lean > 1e-3 {
                    hull.push(Piece { of: i, poly, c: lean });
                }
            }
        }
    }
    let grow = SEAM_FT / 2.0;
    let flat: Vec<Vec<Vec3>> = hull.iter().map(|p| between(&p.poly, -FLAT_FT, FLAT_FT)).collect();
    let covers: Vec<Cover> = flat.iter().filter_map(|p| cover(p, grow)).collect();
    let left = uncovered(tiles(r, covers.len()), covers);
    let whole = !is_hole(&left, r);
    let risen: Vec<(usize, Vec<Vec3>)> = above.iter().map(|(i, p)| (*i, between(p, FLAT_FT + 1e-6, ROOM_FT))).filter(|(_, p)| p.len() > 2 && twice_area3(p) > 1e-9).collect();

    let mut out = Judged { why: None, frame: f, at: vec![], stretch: 1.0, over: BTreeSet::new(), lift: 0.0, surface: vec![] };
    if whole && risen.is_empty() {
        let top = flat.iter().filter(|p| cover(p, 0.0).is_some()).flatten().fold(0.0, |a: f64, q| a.max(q[2]));
        let under = over.iter().filter_map(|(i, p)| {
            // What is behind the hull isn't under the mark, nor is what stands in the room over it.
            let q = between(&in_rect(p, &inner), -FLAT_FT, ROOM_FT);
            cover(&q, 0.0).map(|_| (*i, q.iter().fold(f64::NEG_INFINITY, |a, p| a.max(p[2]))))
        });
        settle(c, near, &mut out, under.collect(), top, ask);
        return out;
    }

    // The surface the place is on.
    let lean: Vec<Piece> = hull.iter().filter(|p| p.c >= gentle).cloned().collect();
    let on = reached(&lean);
    let surface: Vec<Piece> = lean.into_iter().zip(on).filter(|(_, on)| *on).map(|(p, _)| p).collect();
    let ours: BTreeSet<usize> = surface.iter().map(|p| p.of).collect();
    let bends = |p: &&Piece| p.poly.iter().any(|q| q[2].abs() > FLAT_FT);
    out.stretch = surface.iter().filter(|p| cover(&p.poly, 0.0).is_some()).fold(1.0, |a: f64, p| a.max(1.0 / p.c));
    let gone = uncovered(tiles(r, surface.len()), surface.iter().filter_map(|p| cover(&p.poly, grow)).collect());

    if !ask.over_bends {
        let standing: Vec<usize> = risen.iter().map(|x| x.0).filter(|i| !ours.contains(i)).collect();
        if !standing.is_empty() {
            (out.why, out.at) = (Some(Why::Blocked), standing);
        } else if surface.iter().any(|p| bends(&p)) && (whole || area_of(&gone) < area_of(&left) - HOLE_FT2.min(HOLE_SHARE * r.area())) {
            (out.why, out.at) = (Some(Why::Bent), surface.iter().filter(bends).map(|p| p.of).collect());
        } else {
            out.why = Some(Why::Edge);
        }
        return out;
    }

    let laid: Vec<(&Piece, Cover)> = surface.iter().filter_map(|p| Some((p, cover(&p.poly, 0.0)?))).collect();
    let stands = |(i, p): &(usize, Vec<Vec3>)| !ours.contains(i) && height_over(p, &laid).is_some_and(|(lo, hi)| hi > FLAT_FT + 1e-6 && lo < ROOM_FT);
    let standing: Vec<usize> = above.iter().filter(|x| stands(x)).map(|x| x.0).collect();
    if !standing.is_empty() {
        (out.why, out.at) = (Some(Why::Blocked), standing);
    } else if is_hole(&gone, r) {
        // Where the hull goes on but leans too far it bends; else it ends.
        let steep: Vec<&Piece> = hull.iter().filter(|p| p.c < gentle && p.c > 0.2 && surface.iter().any(|s| touch(&s.poly, &p.poly, TOUCH_FT))).collect();
        let more = uncovered(gone.clone(), steep.iter().filter_map(|p| cover(&p.poly, grow)).collect());
        let bent = area_of(&more) < area_of(&gone) - HOLE_FT2.min(HOLE_SHARE * r.area());
        (out.why, out.at) = if bent { (Some(Why::Bent), steep.iter().map(|p| p.of).collect()) } else { (Some(Why::Edge), vec![]) };
    } else {
        let under = over.iter().filter_map(|(i, p)| Some((*i, height_over(p, &laid).filter(|h| h.1 > -FLAT_FT && h.0 < ROOM_FT)?.1)));
        settle(c, near, &mut out, under.collect(), 0.0, ask);
        out.surface = surface;
    }
    out
}

/// How high a mark that fits has to lie: at its own offset, over the hull's highest place under it (`top`) and over what lies there already.
/// With no room left for that within what an overlay may have, what lies there is in the way.
fn settle(c: &Companion, near: &[Near<'_>], out: &mut Judged, under: Vec<(usize, f64)>, top: f64, ask: &Ask) {
    let [lo, most] = DECAL_OFFSET_RANGE_FT;
    let mut lift = ask.offset.unwrap_or(DECAL_OFFSET_FT).max(top + lo);
    for (i, h) in &under {
        lift = lift.max(h + OVER_FT);
        // Lines are no marks.
        if lines_of(c, near[*i].part).is_none() {
            out.over.insert(near[*i].part);
        }
    }
    let high: Vec<usize> = under.iter().filter(|x| x.1 + OVER_FT / 2.0 > most).map(|x| x.0).collect();
    out.lift = lift.min(most);
    if !high.is_empty() {
        (out.why, out.at) = (Some(Why::Blocked), high);
    }
}

/// How far a decal over pieces of a surface, each with its way out, has to lie off it: as far as `asked`, and over the marks, lines and
/// decals that are there, as a mark does. What stands too far off for that is left over it.
pub(super) fn over_covers(ship: &Ship<'_>, pieces: &[(Vec<Vec3>, Vec3)], asked: f64) -> f64 {
    let most = DECAL_OFFSET_RANGE_FT[1];
    let mut lift = asked;
    for (poly, n) in pieces {
        let Some(f) = poly.first().and_then(|p| Frame::new(*p, *n, None)) else { continue };
        // What only meets its edge isn't under it.
        let Some(c) = cover(&poly.iter().map(|p| f.to(p)).collect::<Vec<_>>(), -RIM_FT) else { continue };
        let Some(b) = box_of(poly).map(|b| Bounds { min: b.min.map(|x| x - most), max: b.max.map(|x| x + most) }) else { continue };
        for t in ship.near(&b).iter().filter(|t| t.role == Role::Over && dot(&t.n, n) > 0.5) {
            let mut q = between(&t.p.map(|p| f.to(p)), -FLAT_FT, ROOM_FT);
            for s in &c.sides {
                q = keep(&q, |p| s[2] - p[0] * s[0] - p[1] * s[1]);
            }
            let top = q.iter().fold(f64::NEG_INFINITY, |a: f64, p| a.max(p[2]));
            if q.len() > 2 && twice_area3(&q) > 1e-9 && top + OVER_FT <= most {
                lift = lift.max(top + OVER_FT);
            }
        }
    }
    lift
}

/// The faces of these triangles as selections, one a mesh, ascending.
pub(super) fn selections(near: &[Near<'_>], at: &[usize]) -> Vec<UvSelection> {
    let mut by: BTreeMap<(PartId, Option<u8>), BTreeSet<u32>> = BTreeMap::new();
    at.iter().filter_map(|i| near.get(*i)).for_each(|t| _ = by.entry((t.part, t.state.map(|s| s.0))).or_default().insert(t.face));
    let one = |((part, state), faces): ((PartId, Option<u8>), BTreeSet<u32>)| UvSelection {
        part, faces: FacesOrAll::These(faces.into_iter().collect()), state: state.map(|s| StateOrAll::One(StateId(s))), include: None, fault: None,
    };
    by.into_iter().map(one).collect()
}

// ------------------------------------------------------------------ Show room

/// The most places tried on one flat area and on all of them: a wall so full that none of these fits isn't one to offer. The page waits for
/// the answer, so what all of them may take is bound.
const TRIES: usize = 1500;
const ALL_TRIES: usize = 4000;
/// The most triangles looked at to find those places, on one area and on all of them.
const LOOKS: usize = 20_000_000;
const ALL_LOOKS: usize = 60_000_000;

/// The flat areas of the hull that face within GENTLE_DEG of `n` where a box fits somewhere, on a grid of `step`: their faces.
pub(super) fn areas_with_room(ship: &Ship<'_>, n: &Vec3, up: Option<&Vec3>, r: &Rect, step: f64) -> Vec<UvSelection> {
    let hull = ship.hull_facing(n, gentle_cos());
    let boxes: Vec<Box3> = hull.iter().map(|t| box_of(t.p).map_or(Box3::EVERYTHING, |b| Box3::around(&Bounds { min: b.min.map(|x| x - TOUCH_FT), max: b.max.map(|x| x + TOUCH_FT) }))).collect();
    let tree = BoxTree::new(boxes.iter().enumerate().map(|(i, b)| (*b, i as u32)).collect());
    let area: Vec<f64> = hull.iter().map(|t| length(&t.normal2()) / 2.0).collect();
    let mut order: Vec<usize> = (0..hull.len()).collect();
    order.sort_by(|a, b| area[*b].total_cmp(&area[*a]).then(a.cmp(b)));
    let mut taken = vec![false; hull.len()];
    let (mut found, mut left, mut near) = (vec![], Left { tries: ALL_TRIES, looks: ALL_LOOKS }, vec![]);
    for seed in order {
        if taken[seed] {
            continue;
        }
        // The area: what is reached from the widest triangle over ones that touch and lie in its plane.
        taken[seed] = true;
        let (from, way) = (*hull[seed].p[0], hull[seed].n);
        let in_plane = |t: &Near<'_>| dot(&t.n, &way) > 0.9 && t.p.iter().all(|p| dot(&sub(p, &from), &way).abs() <= FLAT_FT);
        let (mut its, mut k) = (vec![seed], 0);
        while k < its.len() {
            let i = its[k];
            k += 1;
            tree.meeting(&boxes[i], &mut near);
            for j in near.iter().map(|j| *j as usize) {
                if !taken[j] && in_plane(&hull[j]) && touch(&hull[i].p.map(|p| *p), &hull[j].p.map(|p| *p), TOUCH_FT) {
                    taken[j] = true;
                    its.push(j);
                }
            }
        }
        // Plates in one place count twice here, so this only leaves out what can't hold the box.
        if its.iter().map(|i| area[*i]).sum::<f64>() < 0.98 * r.area() {
            continue;
        }
        let Some(f) = Frame::new(from, way, up) else { continue };
        if has_room(ship, &f, up, r, step, &its.iter().map(|i| hull[*i].p.map(|p| f.to(p))).collect::<Vec<_>>(), &mut left) {
            found.extend(its);
        }
    }
    found.sort_unstable();
    selections(&hull, &found)
}

/// What is left of the work that all the areas together may take.
struct Left {
    tries: usize,
    looks: usize,
}

/// Whether the box fits at some place of an area, given in the frame `f`: the coarse grid first, then the places between.
fn has_room(ship: &Ship<'_>, f: &Frame, up: Option<&Vec3>, r: &Rect, step: f64, tris: &[[Vec3; 3]], left: &mut Left) -> bool {
    let all = || tris.iter().flatten();
    let lo = [0, 1].map(|k| all().fold(f64::INFINITY, |a, p| a.min(p[k])) - r.lo[k]);
    let hi = [0, 1].map(|k| all().fold(f64::NEG_INFINITY, |a, p| a.max(p[k])) - r.hi[k]);
    if (0..2).any(|k| hi[k] < lo[k] - SEAM_FT) {
        return false;
    }
    // The middle is always on the grid, so an area as large as the box has its one place.
    let count = [0, 1].map(|k| ((hi[k] - lo[k]).max(0.0) / 2.0 / step).floor() as i64);
    let place = |i: i64, j: i64| [(lo[0] + hi[0]) / 2.0 + i as f64 * step, (lo[1] + hi[1]) / 2.0 + j as f64 * step];
    let holds = |q: &Vec2| tris.iter().any(|[a, b, c]| {
        let side = |a: &Vec3, b: &Vec3| (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0]);
        let s = [side(a, b), side(b, c), side(c, a)];
        s.iter().all(|x| *x >= -1e-9) || s.iter().all(|x| *x <= 1e-9)
    });
    let mut stride = (count[0].max(count[1]).max(1) as u64).next_power_of_two() as i64;
    // A place's five points are each held against the area's triangles.
    let cost = 5 * tris.len().max(1);
    let (mut here, mut looks, mut first) = (TRIES, LOOKS / cost, true);
    loop {
        for j in (-count[1] / stride)..=(count[1] / stride) {
            for i in (-count[0] / stride)..=(count[0] / stride) {
                // What the coarser grid had isn't tried again.
                if !first && i % 2 == 0 && j % 2 == 0 {
                    continue;
                }
                if looks == 0 || left.looks < cost {
                    return false;
                }
                (looks, left.looks) = (looks - 1, left.looks - cost);
                let at = place(i * stride, j * stride);
                let ends = r.grown(-SEAM_FT.min((r.hi[1] - r.lo[1]) / 4.0)).corners();
                if !holds(&at) || !ends.iter().all(|e| holds(&[at[0] + e[0], at[1] + e[1]])) {
                    continue;
                }
                if here == 0 || left.tries == 0 {
                    return false;
                }
                (here, left.tries) = (here - 1, left.tries - 1);
                let g = Frame { o: f.from(&[at[0], at[1], 0.0]), ..*f };
                if judge(ship.c, &around(ship, &g, r), &g, up, r, &Ask { over_bends: false, offset: None }).why.is_none() {
                    return true;
                }
            }
        }
        if stride == 1 {
            return false;
        }
        (stride, first) = (stride / 2, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::build::box_faces;
    use crate::mesh::MeshBuilder;
    use crate::model::testing::{design, plain};

    fn part(id: u16, mesh: Arc<Mesh>) -> Arc<Part> {
        Arc::new(plain(id, HULL, 0x11, PartBody::List { mesh, suffix: Arc::default() }))
    }
    fn block(id: u16, lo: Vec3, hi: Vec3) -> Arc<Part> {
        part(id, box_faces(&lo, &hi))
    }
    /// Strips along y whose edges run through these points (x, z).
    fn bent(id: u16, line: &[Vec2]) -> Arc<Part> {
        let mut b = MeshBuilder::new(line.len() * 2, line.len());
        for w in line.windows(2) {
            let c = [[w[0][0], -20.0, w[0][1]], [w[1][0], -20.0, w[1][1]], [w[1][0], 20.0, w[1][1]], [w[0][0], 20.0, w[0][1]]];
            let n = unit(&cross(&sub(&c[1], &c[0]), &sub(&c[3], &c[0]))).unwrap();
            for i in [0, 3, 2, 2, 1, 0] {
                b.corner(c[i], n, [0.0; 2], &[0]);
            }
            b.face(2, &[0], &[], None);
        }
        part(id, b.finish(None))
    }
    /// A mark 4 ft wide and 2 ft high on what lies at z = 0.
    fn asked(parts: Vec<Arc<Part>>, at: Vec2, over_bends: bool) -> Judged {
        let (d, c) = (design(parts), Arc::default());
        let ship = Ship::new(&d, &c, vec![]).unwrap();
        let (t, q) = ship.foot(&[at[0], at[1], 0.0], None).unwrap();
        let f = Frame::new(q, t.n, None).unwrap();
        let r = Rect { lo: [-2.0, -1.0], hi: [2.0, 1.0] };
        judge(&c, &around(&ship, &f, &r), &f, None, &r, &Ask { over_bends, offset: None })
    }
    fn plate() -> Arc<Part> {
        block(1, [-10.0, -10.0, -1.0], [10.0, 10.0, 0.0])
    }

    #[test]
    fn a_flat_plate_takes_a_mark_and_its_edge_does_not() {
        let j = asked(vec![plate()], [0.0, 0.0], false);
        assert!(j.why.is_none() && j.lift == DECAL_OFFSET_FT && j.stretch == 1.0);
        assert_eq!(asked(vec![plate()], [9.0, 0.0], false).why, Some(Why::Edge));
    }

    #[test]
    fn a_seam_between_two_plates_is_no_hole_and_a_slot_is() {
        let two = |gap: f64| vec![block(1, [-10.0, -10.0, -1.0], [0.0, 10.0, 0.0]), block(2, [gap, -10.0, -1.0], [10.0, 10.0, 0.0])];
        assert_eq!(asked(two(0.0), [0.0, 0.0], false).why, None);
        assert_eq!(asked(two(0.005), [0.0, 0.0], false).why, None);
        assert_eq!(asked(two(0.05), [-0.5, 0.0], false).why, Some(Why::Edge));
    }

    /// Areas are taken away: a second plate in the first one's place doesn't make up for the hole beside them.
    #[test]
    fn plates_in_one_place_dont_hide_a_hole() {
        let parts = (1..4).map(|i| block(i, [-10.0, -10.0, -1.0], [1.0, 10.0, 0.0])).collect();
        assert_eq!(asked(parts, [0.0, 0.0], false).why, Some(Why::Edge));
    }

    #[test]
    fn a_step_and_a_thin_fin_are_in_the_way() {
        let step = asked(vec![plate(), block(2, [1.0, -3.0, -0.5], [3.0, 3.0, 0.02])], [0.0, 0.0], false);
        assert_eq!(step.why, Some(Why::Blocked));
        // Between the points any grid would try.
        let fin = asked(vec![plate(), block(2, [0.7123, 0.3, -0.5], [0.7133, 0.31, 0.2])], [0.0, 0.0], false);
        assert_eq!(fin.why, Some(Why::Blocked));
        // What stands higher than the room it needs, and what is behind the hull, don't count.
        assert_eq!(asked(vec![plate(), block(2, [0.0, 0.0, 0.6], [1.0, 1.0, 2.0]), block(3, [0.0, 0.0, -3.0], [1.0, 1.0, -2.0])], [0.0, 0.0], false).why, None);
    }

    #[test]
    fn a_gentle_bend_is_told_from_an_edge_and_takes_a_mark_laid_over_it() {
        let (s, c) = 1.5f64.to_radians().sin_cos();
        let gentle = || vec![bent(1, &[[-20.0, 0.0], [0.0, 0.0], [20.0 * c, -20.0 * s]])];
        let j = asked(gentle(), [-0.5, 0.0], false);
        assert_eq!(j.why, Some(Why::Bent));
        assert!((j.stretch - 1.0 / c).abs() < 1e-3);
        let over = asked(gentle(), [-0.5, 0.0], true);
        assert!(over.why.is_none() && over.surface.len() >= 2);
        // Up as well as down, and a corner of 45 degrees is no gentle bend.
        assert_eq!(asked(vec![bent(1, &[[-20.0, 0.0], [0.0, 0.0], [20.0 * c, 20.0 * s]])], [-0.5, 0.0], false).why, Some(Why::Bent));
        assert_eq!(asked(vec![bent(1, &[[-20.0, 0.0], [0.0, 0.0], [10.0, -10.0]])], [-0.5, 0.0], false).why, Some(Why::Edge));
        assert_eq!(asked(vec![bent(1, &[[-20.0, 0.0], [0.0, 0.0], [10.0, -10.0]])], [-0.5, 0.0], true).why, Some(Why::Bent));
    }

    #[test]
    fn a_decal_under_a_mark_lifts_it() {
        let mut low = plain(2, crate::format::part_types::DECAL, 0x11, PartBody::List { mesh: box_faces(&[0.0, 0.0, 0.0], &[1.0, 1.0, 0.05]), suffix: Arc::default() });
        low.header.group = None;
        let j = asked(vec![plate(), Arc::new(low)], [0.0, 0.0], false);
        assert!(j.why.is_none() && (j.lift - 0.052).abs() < 1e-9 && j.over.len() == 1);
    }

    #[test]
    fn show_room_lists_the_plate_and_not_the_narrow_ledge() {
        let (d, c) = (design(vec![plate(), block(2, [20.0, -10.0, -1.0], [21.0, 10.0, 0.0])]), Arc::default());
        let ship = Ship::new(&d, &c, vec![]).unwrap();
        let r = Rect { lo: [-2.0, -1.0], hi: [2.0, 1.0] };
        let found = areas_with_room(&ship, &[0.0, 0.0, 1.0], None, &r, 0.5);
        assert_eq!(found.iter().map(|s| s.part.0).collect::<Vec<_>>(), [1]);
    }
}
