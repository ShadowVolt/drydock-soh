// SPDX-License-Identifier: MIT
//! What walls a room void in (geometry/walls.ts): its Room part, by the winding number of that part about the void's middle,
//! or, where it has none, the Mesh, Window and Hull parts that rays from its middle meet; and the corners of a void past
//! those walls.

// The comparisons are the original's, NaN and all.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::checks::kept::{Kept, ALWAYS};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::{Part, PartId};
use crate::format::part_types::{HULL, MESH, ROOM, ROOM_VOID, WINDOW};
use crate::format::parts::PartBody;
use crate::geometry::obstruction::live_of;
use crate::geometry::rasterise::mesh_tris;
use crate::geometry::rays::face_list_extents;
use crate::geometry::voids::is_inside_stored_faces;
use crate::js::jsmath::{atan2, cos, hypot3, sin};
use crate::js::jsnum::{js_max, js_min, js_sign};
use crate::js::map::JsMap;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::index::{Box3, QuickMap};
use crate::planned::Makers;
use crate::rev::Rev;
use crate::vec3::{add, box_of, cross, dot, each, length as len, lerp, scale, sub, Bounds, Vec3};
use std::f64::consts::PI;
use std::ops::Deref;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Within this of a face a point is on it.
pub const ON_WALL_FT: f64 = 1e-3;
/// The least volume a Room part encloses.
pub const ROOM_MIN_VOLUME_FT3: f64 = 1.0;
pub const ROOM_MIN_THICKNESS_FT: f64 = 0.5;
/// The least winding number of a Room part about a void's middle for the void to be its.
pub const ROOM_MATCH_MIN: f64 = 0.25;
/// How far past its box a void's walls are looked for.
pub const WALL_REACH_FT: f64 = 3.0;

/// A fast winding number this close to a threshold is recomputed exactly: on an open skin (a lone window quad, an open-topped hull) the winding number is fractional, and the far-field approximation could tip it across.
pub const EXACT_BAND: f64 = 0.1;

named! {
    /// What counts as segment ab meeting triangle t, each within 1e-9: - 'interior': passing through the triangle's inside; touching an edge or a corner doesn't count, nor do the segment's ends; - 'edges': the inside, the edges and the ...
    pub enum SegmentTriRule {
        Interior = "interior",
        Edges = "edges",
        Closed = "closed",
    }
}

/// A part's faces as triangles, with their box, unique vertices and centroid. The numbers are kept with the mesh's shape
/// and shared, so a copy of a Shell costs nothing.
#[derive(Clone)]
pub struct Shell {
    pub part: Arc<Part>,
    pub faces: Arc<Mesh>,
    data: Arc<ShellData>,
}

pub struct ShellData {
    pub tris: Vec<[Vec3; 3]>,
    pub box_: Bounds,
    /// Unique vertices, in first-seen order.
    pub vertices: Vec<Vec3>,
    /// Mean of the unique vertices.
    pub centroid: Vec3,
    /// Each triangle's corners by their place in `vertices`.
    ids: Vec<[u32; 3]>,
    /// The box round each triangle.
    boxes: Vec<Bounds>,
    /// The winding numbers asked for, by the point.
    winding: Mutex<QuickMap<[u64; 3], f64>>,
}

impl Deref for Shell {
    type Target = ShellData;
    fn deref(&self) -> &ShellData {
        &self.data
    }
}

/// One part's triangles in a bounding-volume tree, for its winding number about a point (Barill et al., "Fast winding numbers for soups and clouds", 2018): near a node the triangles' exact solid angles (Van Oosterom and Strackee), far from it one dipole for them all. Shared, as a Shell is.
#[derive(Clone)]
pub struct Skin(Arc<SkinData>);

pub struct SkinData {
    /// Each triangle's corners, 9 numbers apiece.
    pub tri: Vec<f64>,
    /// Per node: box lo (3), box hi (3), area vector (3), middle (3), radius (1).
    pub node: Vec<f64>,
    /// Per node, in preorder: first triangle (in `order`) and count for a leaf; -1 and the right child for a node (the left is next).
    pub kids: Vec<i32>,
    pub order: Vec<i32>,
}

impl From<SkinData> for Skin {
    fn from(s: SkinData) -> Skin {
        Skin(Arc::new(s))
    }
}

impl Deref for Skin {
    type Target = SkinData;
    fn deref(&self) -> &SkinData {
        &self.0
    }
}

/// The walls of a room void that has no Room part: the parts round it. Shared, as a Shell is.
#[derive(Clone)]
pub struct MeshWalls(Arc<MeshWallsData>);

pub struct MeshWallsData {
    /// The void.
    pub shell: Shell,
    /// Every wall part, in part order: the Mesh and Window parts near the void that aren't furnishing (the walls its corners are checked against), and the Room and Hull parts its middle sees round it.
    pub parts: Vec<Arc<Part>>,
    /// The wall parts' faces (a hull's near the void only), and the same per part.
    pub faces: Arc<Mesh>,
    pub part_faces: Vec<MeshWallsPartFace>,
    /// Of the rays from the void's centroid, the share whose first hit is a wall, and a Mesh or Window wall.
    pub share: f64,
    pub mesh_share: f64,
    /// @internal The Mesh and Window walls, with their skins: what a corner past the walls passes through.
    pub skins: Vec<WallSkin>,
}

impl From<MeshWallsData> for MeshWalls {
    fn from(m: MeshWallsData) -> MeshWalls {
        MeshWalls(Arc::new(m))
    }
}

impl Deref for MeshWalls {
    type Target = MeshWallsData;
    fn deref(&self) -> &MeshWallsData {
        &self.0
    }
}

#[derive(Clone)]
pub struct MeshWallsPartFace {
    pub part: Arc<Part>,
    pub faces: Arc<Mesh>,
    /// Which faces of the part these are, by number, in the same order.
    pub of: Vec<u32>,
}

/// One wall part with its skin.
#[derive(Clone)]
pub struct WallSkin {
    pub part: Arc<Part>,
    pub skin: Skin,
    /// The side of its faces the part presents to the void's middle: the sign of a face's normal along a ray from there where it meets the part (most of the rays that meet it; for a part no ray meets, the side the faces seen first ...
    pub facing: f64,
}

#[derive(Clone)]
pub struct CornersPastMeshWallsResult {
    pub p: Vec3,
    pub wall: Arc<Part>,
}

#[derive(Clone)]
pub struct VoidWallsResult {
    pub faces: Arc<Mesh>,
    pub parts: Vec<PartId>,
}

/// Whether a point is in a box grown by `grow` on every side. (`grow` is 0 when left out.)
pub fn in_box(b: Bounds, p: &Vec3, grow: Option<f64>) -> bool {
    let grow = grow.unwrap_or(0.0);
    (0..3).all(|k| p[k] >= b.min[k] - grow && p[k] <= b.max[k] + grow)
}

pub fn box_volume(b: &Bounds) -> f64 {
    (b.max[0] - b.min[0]) * (b.max[1] - b.min[1]) * (b.max[2] - b.min[2])
}

/// Whether two boxes meet, one of them grown by `grow`. (`grow` is 0 when left out.)
pub fn boxes_meet(a: Bounds, b: Bounds, grow: Option<f64>) -> bool {
    let grow = grow.unwrap_or(0.0);
    (0..3).all(|k| a.min[k] <= b.max[k] + grow && a.max[k] >= b.min[k] - grow)
}

/// The distance from `p` to triangle `abc` (closest point by Voronoi regions).
pub fn point_tri_distance(p: &Vec3, a: &Vec3, b: &Vec3, c: &Vec3) -> f64 {
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(&ab, &ap), dot(&ac, &ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return len(&ap);
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(&ab, &bp), dot(&ac, &bp));
    if d3 >= 0.0 && d4 <= d3 {
        return len(&bp);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return len(&sub(p, &add(a, &scale(&ab, d1 / (d1 - d3)))));
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(&ab, &cp), dot(&ac, &cp));
    if d6 >= 0.0 && d5 <= d6 {
        return len(&cp);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return len(&sub(p, &add(a, &scale(&ac, d2 / (d2 - d6)))));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        return len(&sub(p, &lerp(b, c, (d4 - d3) / (d4 - d3 + (d5 - d6)))));
    }
    let den = va + vb + vc;
    if den == 0.0 || !den.is_finite() {
        return js_min(js_min(len(&ap), len(&bp)), len(&cp));
    }
    len(&sub(p, &add(a, &add(&scale(&ab, vb / den), &scale(&ac, vc / den)))))
}

/// Where segment ab meets triangle t under `rule` (default 'interior'), as a fraction of the way from a to b (Möller–Trumbore), or null when it doesn't. (`rule` is 'interior' when left out.)
pub fn segment_tri_hit(a: &Vec3, b: &Vec3, t: &[Vec3; 3], rule: Option<SegmentTriRule>) -> Option<f64> {
    let rule = rule.unwrap_or(SegmentTriRule::Interior);
    let (e1, e2, dir) = (sub(&t[1], &t[0]), sub(&t[2], &t[0]), sub(b, a));
    let h = cross(&dir, &e2);
    let det = dot(&e1, &h);
    if det.abs() < 1e-12 {
        return None;
    }
    let s0 = sub(a, &t[0]);
    if rule == SegmentTriRule::Closed {
        let inv = 1.0 / det;
        let u = dot(&s0, &h) * inv;
        if u < -EPS || u > 1.0 + EPS {
            return None;
        }
        let q = cross(&s0, &e1);
        let v = dot(&dir, &q) * inv;
        if v < -EPS || u + v > 1.0 + EPS {
            return None;
        }
        let k = dot(&e2, &q) * inv;
        return if k < -EPS || k > 1.0 + EPS { None } else { Some(k) };
    }
    let edge = if rule == SegmentTriRule::Edges { -EPS } else { EPS };
    let u = dot(&s0, &h) / det;
    if u <= edge || u >= 1.0 - edge {
        return None;
    }
    let q = cross(&s0, &e1);
    let v = dot(&dir, &q) / det;
    if v <= edge || u + v >= 1.0 - edge {
        return None;
    }
    let w = dot(&e2, &q) / det;
    (w > EPS && w < 1.0 - EPS).then_some(w)
}

/// `faces` (the part's own, or one state's) as a frozen Shell; null when they have no triangles or a vertex isn't finite.
pub fn shell_from(p: &Arc<Part>, faces: &Arc<Mesh>) -> Option<Shell> {
    let data = faces.shape.memo.get_or_init(Box::default).shell.get_or_init(|| shell_data(faces).map(Arc::new)).clone()?;
    Some(Shell { part: p.clone(), faces: faces.clone(), data })
}

/// A list part's Shell (see shellFrom), cached per part.
pub fn shell_of(p: &Arc<Part>) -> Option<Shell> {
    list_mesh(p).and_then(|m| shell_from(p, m))
}

/// Whether `p` is within `eps` of one of the shell's triangles.
pub fn near_shell(m: &Shell, p: &Vec3, eps: f64) -> bool {
    m.boxes.iter().zip(&m.tris).any(|(b, t)| (0..3).all(|k| !(p[k] < b.min[k] - eps || p[k] > b.max[k] + eps)) && point_tri_distance(p, &t[0], &t[1], &t[2]) <= eps)
}

/// Whether `p` is inside a Room part, for the designer's own matching of voids to rooms (the game never asks this): on its faces, or a winding number of at least `threshold` (one half). (`threshold` is 0.5 when left out.)
pub fn inside_shell(room: &Shell, p: &Vec3, threshold: Option<f64>) -> bool {
    in_box(room.box_, p, Some(ON_WALL_FT)) && (near_shell(room, p, ON_WALL_FT) || shell_winding(room, p) >= threshold.unwrap_or(0.5))
}

/// Whether a Room part encloses a volume: |signed volume| of its triangles at least ROOM_MIN_VOLUME_FT3 and its box at least ROOM_MIN_THICKNESS_FT on every axis.
pub fn encloses_volume(m: &Shell) -> bool {
    let Bounds { min, max } = m.box_;
    if (0..3).any(|k| max[k] - min[k] < ROOM_MIN_THICKNESS_FT) {
        return false;
    }
    let o = crate::vec3::mid(&min, &max);
    let v6 = m.tris.iter().fold(0.0, |v, t| v + dot(&sub(&t[0], &o), &cross(&sub(&t[1], &o), &sub(&t[2], &o))));
    v6.abs() / 6.0 >= ROOM_MIN_VOLUME_FT3
}

/// The room of `rooms` that holds the point `c` best: its place in the list and how well it fits.
pub fn match_room(rooms: &[&Shell], c: &Vec3) -> Option<(usize, f64)> {
    let volume = |i: usize| box_volume(&rooms[i].box_);
    let (mut best, mut most): (Option<(usize, f64)>, Option<(usize, f64)>) = (None, None);
    for (i, r) in rooms.iter().enumerate() {
        if !in_box(r.box_, c, Some(ON_WALL_FT)) {
            continue;
        }
        let w = if near_shell(r, c, ON_WALL_FT) { 1.0 } else { shell_winding(r, c) };
        if w >= 0.5 && best.is_none_or(|b| volume(i) < volume(b.0)) {
            best = Some((i, w));
        }
        if w >= ROOM_MATCH_MIN && most.is_none_or(|m| w > m.1) {
            most = Some((i, w));
        }
    }
    best.or(most)
}

/// The Skin of `faces`, cached per faces array (a part's own faces never change); null when they have no triangles.
pub fn skin_of_faces(faces: &Arc<Mesh>) -> Option<Skin> {
    faces.shape.memo.get_or_init(Box::default).skin.get_or_init(|| build_skin(faces)).clone()
}

/// The Skin of `faces`, uncached (for faces built on the fly, such as a door's Closed mesh).
pub fn build_skin(faces: &Arc<Mesh>) -> Option<Skin> {
    skin_data(faces).map(|s| Skin(Arc::new(s)))
}

/// The distance from `p` to the box of the skin's node (0 for the whole skin).
pub fn skin_box_dist(s: &Skin, node: u32, p: &Vec3) -> f64 {
    let n = s.at(node);
    let mut d2 = 0.0;
    for k in 0..3 {
        let e = js_max(js_max(n[k] - p[k], 0.0), p[k] - n[3 + k]);
        d2 += e * e;
    }
    d2.sqrt()
}

/// Whether `p` is within `eps` of one of the skin's triangles.
pub fn skin_within(s: &Skin, p: &Vec3, eps: f64) -> bool {
    let mut todo = Stack::new();
    while let Some(node) = todo.pop() {
        if !(skin_box_dist(s, node, p) <= eps) {
            continue;
        }
        match s.leaf(node) {
            Err(right) => todo.push2(node + 1, right),
            Ok(mut tris) => {
                if tris.any(|[u, v, w]| point_tri_distance(p, &u, &v, &w) <= eps) {
                    return true;
                }
            }
        }
    }
    false
}

/// The signed winding number of the skin about `p`; `exact` never uses a node's dipole.
pub fn skin_winding(s: &Skin, p: &Vec3, exact: bool) -> f64 {
    let mut sum = 0.0;
    let mut todo = Stack::new();
    while let Some(node) = todo.pop() {
        let n = s.at(node);
        let (dx, dy, dz) = (n[9] - p[0], n[10] - p[1], n[11] - p[2]);
        if !exact {
            let dist = hypot3(dx, dy, dz);
            if dist > FAR * n[12] {
                sum += (n[6] * dx + n[7] * dy + n[8] * dz) / (dist * dist * dist);
                continue;
            }
        }
        match s.leaf(node) {
            Err(right) => todo.push2(node + 1, right),
            Ok(tris) => {
                for t in tris {
                    let [[ax, ay, az], [bx, by, bz], [cx, cy, cz]] = each(t, |x| sub(&x, p));
                    let (la, lb, lc) = (hypot3(ax, ay, az), hypot3(bx, by, bz), hypot3(cx, cy, cz));
                    let num = ax * (by * cz - bz * cy) - ay * (bx * cz - bz * cx) + az * (bx * cy - by * cx);
                    let den = la * lb * lc + (ax * bx + ay * by + az * bz) * lc + (ax * cx + ay * cy + az * cz) * lb + (bx * cx + by * cy + bz * cz) * la;
                    sum += 2.0 * atan2(num, den);
                }
            }
        }
    }
    sum / (4.0 * PI)
}

/// The Mesh walls of room void `v` in `d`: null when Mesh parts don't wall it in. Kept by the void while the parts that can wall it in are the
/// same ones: an edit elsewhere in the ship keeps them.
pub fn mesh_walls(d: &Arc<Design>, v: &Shell) -> Option<MeshWalls> {
    static KEPT: Kept<(Arc<[Rev]>, Option<MeshWalls>)> = Kept::new(2048);
    let reach = reach_of(v);
    let near = near_parts(d, v, reach);
    if !near.iter().any(|(p, _)| p.ty == MESH) {
        return None;
    }
    let read = || near.iter().map(|(p, _)| p.rev);
    if let Some((_, w)) = KEPT.get(v.part.rev, ALWAYS).filter(|k| k.0.iter().copied().eq(read())) {
        return w;
    }
    let w = find_mesh_walls(v, reach, &near);
    KEPT.put(v.part.rev, ALWAYS, (read().collect(), w.clone()));
    w
}

/// The distance from `p` to the nearest face of Mesh wall `part` of `m` (Infinity when it is none of them).
pub fn mesh_wall_distance(m: &MeshWalls, p: &Vec3, part: &Arc<Part>) -> f64 {
    m.skins.iter().find(|k| Arc::ptr_eq(&k.part, part)).map_or(f64::INFINITY, |s| skin_distance(&s.skin, p, f64::INFINITY))
}

/// The corners of the void of Mesh walls `m` past them, each with the wall it passes through (null-free, unfiltered: the checks apply their tolerance and exceptions).
pub fn corners_past_mesh_walls(m: &MeshWalls) -> Vec<CornersPastMeshWallsResult> {
    let v = &m.shell;
    let c = &v.centroid;
    // The corners past a wall, by their place in the void's vertices, with the wall's.
    let mut past: Vec<Option<(Vec3, usize)>> = vec![None; v.vertices.len()];
    for (p, past) in v.vertices.iter().zip(&mut past) {
        if let Some(hit) = mesh_wall_crossing(m, c, p, |x| in_walled_void(m, x, ON_VOID_FT)) {
            *past = Some((*p, hit.wall));
        }
    }
    let mut edges: JsMap<(u32, u32), [(u32, Vec3); 2]> = JsMap::new();
    for (t, ids) in v.tris.iter().zip(&v.ids) {
        for k in 0..3 {
            let j = (k + 1) % 3;
            edges.set((ids[k].min(ids[j]), ids[k].max(ids[j])), [(ids[k], t[k]), (ids[j], t[j])]);
        }
    }
    let mut hits: Vec<Crossing> = vec![];
    for [(ia, a), (ib, b)] in edges.values() {
        let (ia, ib) = (*ia as usize, *ib as usize);
        if past[ia].is_some() && past[ib].is_some() {
            continue;
        }
        hits.clear();
        for (wall, s) in m.skins.iter().enumerate() {
            skin_segment_hits(&s.skin, a, b, true, |t, n| hits.push(Crossing { t, n, wall }));
        }
        hits.sort_by(|x, y| x.t.partial_cmp(&y.t).unwrap_or(std::cmp::Ordering::Equal));
        let (Some(first), Some(last)) = (hits.first(), hits.last()) else { continue };
        let crossings = 1 + hits.windows(2).filter(|w| w[1].t - w[0].t > SAME_HIT).count();
        if crossings % 2 == 0 {
            continue;
        }
        let d = sub(b, a);
        let into = |h: &Crossing, sign: f64| {
            let x = lerp(a, b, h.t);
            let clear = mesh_wall_crossing(m, c, &x, |q| {
                let e = sub(q, &x);
                e[0] * e[0] + e[1] * e[1] + e[2] * e[2] > 1e-6
            })
            .is_none();
            let f = if clear { js_sign(dot(&h.n, &sub(&x, c))) } else { m.skins[h.wall].facing };
            f != 0.0 && js_sign(dot(&h.n, &d)) * sign == f
        };
        if past[ib].is_none() && into(last, 1.0) {
            past[ib] = Some((*b, last.wall));
        }
        if past[ia].is_none() && into(first, -1.0) {
            past[ia] = Some((*a, first.wall));
        }
    }
    past.into_iter().flatten().map(|(p, w)| CornersPastMeshWallsResult { p, wall: m.skins[w].part.clone() }).collect()
}

/// The visible walls around room void `voidId` of `d`: the faces of its Room part when it has one (the room the checks match it to: the smallest Room part enclosing its centroid), otherwise its Mesh walls (meshWalls: the Mesh, ...
pub fn void_walls(d: &Arc<Design>, void_id: PartId) -> Result<VoidWallsResult, SohError> {
    let void = live_of(d, &[ROOM_VOID]).into_iter().find(|p| p.id == void_id);
    let Some(shell) = void.and_then(shell_of) else { return Err(SohError::new(format!("part {void_id} is not a room void with faces"))) };
    let rooms = room_shells(d);
    if let Some((i, _)) = match_room(&rooms.iter().collect::<Vec<_>>(), &shell.centroid) {
        return Ok(VoidWallsResult { faces: rooms[i].faces.clone(), parts: vec![rooms[i].part.id] });
    }
    Ok(match mesh_walls(d, &shell) {
        Some(m) => VoidWallsResult { faces: m.faces.clone(), parts: m.parts.iter().map(|p| p.id).collect() },
        None => VoidWallsResult { faces: MeshBuilder::new(0, 0).finish(None), parts: vec![] },
    })
}

/// Each live room void of `d` with faces that has no Room part (matchRoom) but has Mesh walls (meshWalls), with them, in part order.
pub fn mesh_walled_voids(d: &Arc<Design>) -> Vec<MeshWalls> {
    let rooms: Vec<&Shell> = room_shells(d).iter().collect();
    let voids = live_of(d, &[ROOM_VOID]).into_iter().filter_map(shell_of);
    voids.filter(|s| match_room(&rooms, &s.centroid).is_none()).filter_map(|s| mesh_walls(d, &s)).collect()
}

// ------------------------------------------------------------------ shells

const EPS: f64 = 1e-9;

fn list_mesh(p: &Part) -> Option<&Arc<Mesh>> {
    if let PartBody::List { mesh, .. } = &p.body { Some(mesh) } else { None }
}

/// A point as the original's key of its text tells it from others: -0 is 0.
fn key(p: &Vec3) -> [u64; 3] {
    each(*p, |x| (x + 0.0).to_bits())
}

fn shell_data(m: &Mesh) -> Option<ShellData> {
    let tris: Vec<[Vec3; 3]> = mesh_tris(m).collect();
    let mut seen: QuickMap<[u64; 3], u32> = QuickMap::default();
    let mut vertices: Vec<Vec3> = vec![];
    let ids = tris
        .iter()
        .map(|t| {
            each(*t, |v| {
                *seen.entry(key(&v)).or_insert_with(|| {
                    vertices.push(v);
                    vertices.len() as u32 - 1
                })
            })
        })
        .collect();
    let box_ = box_of(&vertices)?;
    if !vertices.iter().flatten().all(|x| x.is_finite()) {
        return None;
    }
    let sum = vertices.iter().fold([0.0; 3], |s, v| add(&s, v));
    let boxes = tris.iter().filter_map(box_of).collect();
    Some(ShellData { centroid: scale(&sum, 1.0 / vertices.len() as f64), tris, box_, vertices, ids, boxes, winding: Mutex::default() })
}

/// The most winding numbers a shape keeps.
const WINDINGS_MAX: usize = 1 << 14;

/// The winding number of a Room part about a point, as a magnitude.
pub(crate) fn shell_winding(room: &Shell, p: &Vec3) -> f64 {
    let k = key(p);
    if let Some(w) = room.winding.lock().unwrap_or_else(PoisonError::into_inner).get(&k) {
        return *w;
    }
    let mut sum = 0.0;
    for t in &room.tris {
        let [a, b, c] = each(*t, |x| sub(&x, p));
        let (la, lb, lc) = (len(&a), len(&b), len(&c));
        let num = dot(&a, &cross(&b, &c));
        let den = la * lb * lc + dot(&a, &b) * lc + dot(&a, &c) * lb + dot(&b, &c) * la;
        sum += 2.0 * atan2(num, den);
    }
    let w = sum.abs() / (4.0 * PI);
    let mut kept = room.winding.lock().unwrap_or_else(PoisonError::into_inner);
    if kept.len() >= WINDINGS_MAX {
        kept.clear();
    }
    kept.insert(k, w);
    w
}

/// The Room parts of a design that enclose a volume, in part order.
pub(crate) fn room_shells(d: &Design) -> &[Shell] {
    d.parts.memo().room_shells.get_or_init(|| live_of(d, &[ROOM]).into_iter().filter_map(shell_of).filter(encloses_volume).collect())
}

// ------------------------------------------------------------------ skins

/// Numbers a node.
const NODE: usize = 13;
/// The most triangles in a leaf.
const LEAF_TRIS: usize = 4;
/// Past this many of its radii a node is one dipole.
const FAR: f64 = 2.0;

/// The nodes still to look at. Each split halves the triangles, so there are never more than one a level.
struct Stack {
    held: [u32; 64],
    n: usize,
}

impl Stack {
    fn new() -> Stack {
        Stack { held: [0; 64], n: 1 }
    }

    fn pop(&mut self) -> Option<u32> {
        self.n = self.n.checked_sub(1)?;
        Some(self.held[self.n])
    }

    /// The second is looked at first.
    fn push2(&mut self, a: u32, b: u32) {
        self.held[self.n] = a;
        self.held[self.n + 1] = b;
        self.n += 2;
    }
}

impl SkinData {
    fn at(&self, node: u32) -> &[f64] {
        &self.node[node as usize * NODE..][..NODE]
    }

    /// A leaf's triangles, or a node's right child (its left is the next one).
    fn leaf(&self, node: u32) -> Result<impl Iterator<Item = [Vec3; 3]> + '_, u32> {
        let (a, b) = (self.kids[node as usize * 2], self.kids[node as usize * 2 + 1]);
        if a == -1 {
            return Err(b as u32);
        }
        Ok(self.order[a as usize..(a + b) as usize].iter().map(|i| {
            let x = &self.tri[*i as usize * 9..][..9];
            [[x[0], x[1], x[2]], [x[3], x[4], x[5]], [x[6], x[7], x[8]]]
        }))
    }

    /// Whether a ray from `o` meets a node's box within `tmax`.
    fn ray_meets(&self, node: u32, o: &Vec3, dir: &Vec3, tmax: f64) -> bool {
        let b = self.at(node);
        let (mut t0, mut t1) = (0.0, tmax);
        for k in 0..3 {
            let (lo, hi) = (b[k], b[3 + k]);
            if dir[k].abs() < 1e-15 {
                if o[k] < lo || o[k] > hi {
                    return false;
                }
                continue;
            }
            let (mut a, mut c) = ((lo - o[k]) / dir[k], (hi - o[k]) / dir[k]);
            if a > c {
                (a, c) = (c, a);
            }
            t0 = js_max(t0, a);
            t1 = js_min(t1, c);
            if t0 > t1 {
                return false;
            }
        }
        true
    }
}

fn skin_data(m: &Mesh) -> Option<SkinData> {
    let n = m.corners_len() / 3;
    if n == 0 {
        return None;
    }
    let mut tri = Vec::with_capacity(n * 9);
    let mut all = Vec::with_capacity(n);
    for t in mesh_tris(m) {
        t.iter().for_each(|p| tri.extend(p));
        let ([ux, uy, uz], [vx, vy, vz]) = (sub(&t[1], &t[0]), sub(&t[2], &t[0]));
        let area = [(uy * vz - uz * vy) / 2.0, (uz * vx - ux * vz) / 2.0, (ux * vy - uy * vx) / 2.0];
        all.push(SkinTri {
            mid: [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0),
            lo: [0, 1, 2].map(|k| js_min(js_min(t[0][k], t[1][k]), t[2][k])),
            hi: [0, 1, 2].map(|k| js_max(js_max(t[0][k], t[1][k]), t[2][k])),
            area,
            size: hypot3(area[0], area[1], area[2]),
        });
    }
    let mut s = SkinData { tri, node: Vec::with_capacity(n * NODE), kids: Vec::with_capacity(2 * n), order: (0..n as i32).collect() };
    build_node(&mut s, &all, 0, n);
    Some(s)
}

struct SkinTri {
    mid: Vec3,
    lo: Vec3,
    hi: Vec3,
    area: Vec3,
    size: f64,
}

/// The node of `count` triangles from `from` on in the order, and those below it. Gives its number.
fn build_node(s: &mut SkinData, all: &[SkinTri], from: usize, count: usize) -> i32 {
    let at = s.kids.len() / 2;
    let (mut lo, mut hi, mut area, mut mid, mut total) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3], [0.0; 3], [0.0; 3], 0.0);
    for i in &s.order[from..from + count] {
        let t = &all[*i as usize];
        total += t.size;
        for k in 0..3 {
            lo[k] = js_min(lo[k], t.lo[k]);
            hi[k] = js_max(hi[k], t.hi[k]);
            area[k] += t.area[k];
            mid[k] += t.size * t.mid[k];
        }
    }
    let mid = [0, 1, 2].map(|k| if total > 0.0 { mid[k] / total } else { (lo[k] + hi[k]) / 2.0 });
    let radius = (0..8).fold(0.0, |r, c| {
        let far = |k: usize| (if c >> k & 1 == 1 { hi[k] } else { lo[k] }) - mid[k];
        js_max(r, hypot3(far(0), far(1), far(2)))
    });
    for v in [lo, hi, area, mid] {
        s.node.extend(v);
    }
    s.node.push(radius);
    if count <= LEAF_TRIS {
        s.kids.extend([from as i32, count as i32]);
        return at as i32;
    }
    s.kids.extend([-1, 0]);
    let ext = sub(&hi, &lo);
    let axis = (1..3).fold(0, |a, k| if ext[k] > ext[a] { k } else { a });
    let half = count / 2;
    select_median(&mut s.order, from as isize, (from + count - 1) as isize, (from + half) as isize, |i| all[i as usize].mid[axis]);
    build_node(s, all, from, half);
    let right = build_node(s, all, from + half, count - half);
    s.kids[at * 2 + 1] = right;
    at as i32
}

/// Puts the k-th triangle by `key`, then by number, at its place, the lesser before it and the greater after.
fn select_median(order: &mut [i32], mut lo: isize, mut hi: isize, k: isize, key: impl Fn(i32) -> f64) {
    let less = |a: i32, b: i32| {
        let (ka, kb) = (key(a), key(b));
        ka < kb || (ka == kb && a < b)
    };
    while hi > lo {
        let pivot = order[((lo + hi) / 2) as usize];
        let (mut i, mut j) = (lo, hi);
        while i <= j {
            while less(order[i as usize], pivot) {
                i += 1;
            }
            while less(pivot, order[j as usize]) {
                j -= 1;
            }
            if i <= j {
                order.swap(i as usize, j as usize);
                i += 1;
                j -= 1;
            }
        }
        if k <= j {
            hi = j;
        } else if k >= i {
            lo = i;
        } else {
            return;
        }
    }
}

/// The distance from a point to the nearest of a skin's triangles, `up_to` when none is nearer.
pub(crate) fn skin_distance(s: &Skin, p: &Vec3, up_to: f64) -> f64 {
    let mut best = up_to;
    let mut todo = Stack::new();
    while let Some(node) = todo.pop() {
        if !(skin_box_dist(s, node, p) < best) {
            continue;
        }
        match s.leaf(node) {
            Err(right) => todo.push2(node + 1, right),
            Ok(tris) => tris.for_each(|[u, v, w]| best = js_min(best, point_tri_distance(p, &u, &v, &w))),
        }
    }
    best
}

/// Where a line from `o` along `d` passes through a triangle, as a share of `d`, with the triangle's normal (not unit).
fn line_meets([a, b, c]: &[Vec3; 3], o: &Vec3, d: &Vec3, edge: f64) -> Option<(f64, Vec3)> {
    let (e1, e2) = (sub(b, a), sub(c, a));
    let h = cross(d, &e2);
    let det = dot(&e1, &h);
    if det.abs() < 1e-12 {
        return None;
    }
    let s = sub(o, a);
    let u = dot(&s, &h) / det;
    if u <= edge || u >= 1.0 - edge {
        return None;
    }
    let q = cross(&s, &e1);
    let v = dot(d, &q) / det;
    if v <= edge || u + v >= 1.0 - edge {
        return None;
    }
    let w = dot(&e2, &q) / det;
    (w > EPS && w < 1.0 - EPS).then(|| (w, cross(&e1, &e2)))
}

/// Every place the piece from `a` to `b` passes through a skin, as a share of the way with the triangle's normal; with
/// `edges` a pass through a triangle's edge counts.
pub(crate) fn skin_segment_hits(s: &Skin, a: &Vec3, b: &Vec3, edges: bool, mut hit: impl FnMut(f64, Vec3)) {
    let edge = if edges { -EPS } else { EPS };
    let lo = each([0, 1, 2], |k| js_min(a[k], b[k]) - EPS);
    let hi = each([0, 1, 2], |k| js_max(a[k], b[k]) + EPS);
    let d = sub(b, a);
    let mut todo = Stack::new();
    while let Some(node) = todo.pop() {
        let n = s.at(node);
        if (0..3).any(|k| n[k] > hi[k] || n[3 + k] < lo[k]) || !s.ray_meets(node, a, &d, 1.0) {
            continue;
        }
        match s.leaf(node) {
            Err(right) => todo.push2(node + 1, right),
            Ok(tris) => tris.filter_map(|t| line_meets(&t, a, &d, edge)).for_each(|(t, n)| hit(t, n)),
        }
    }
}

/// How far along a ray a skin is first met, up to `tmax`, and the sign of the met triangle's normal along the ray.
pub(crate) fn skin_ray_hit(s: &Skin, o: &Vec3, dir: &Vec3, tmax: f64) -> Option<(f64, f64)> {
    let d = scale(dir, tmax);
    let mut best = 1.0;
    let mut facing = None;
    let mut todo = Stack::new();
    while let Some(node) = todo.pop() {
        if !s.ray_meets(node, o, dir, best * tmax) {
            continue;
        }
        match s.leaf(node) {
            Err(right) => todo.push2(node + 1, right),
            Ok(tris) => {
                for (w, n) in tris.filter_map(|t| line_meets(&t, o, &d, EPS)) {
                    if w < best {
                        best = w;
                        facing = Some(js_sign(dot(&n, &d)));
                    }
                }
            }
        }
    }
    facing.map(|f| (best * tmax, f))
}

// ------------------------------------------------------------------ mesh walls

const RAY_COUNT: usize = 128;
/// Crossings this close together along an edge are one.
const SAME_HIT: f64 = 1e-7;
/// Within this of a void's faces a point counts as in it.
const ON_VOID_FT: f64 = 0.25;
/// The least share of the rays that meet a Room part first for it to be a wall.
pub const WALL_MIN_SHARE: f64 = 2.0 / RAY_COUNT as f64;
/// The least share of the rays that meet a wall first for the void to be walled in.
pub const ENCLOSED_SHARE: f64 = 0.75;
/// The least share that meet a Mesh or Window wall.
pub const MESH_MIN_SHARE: f64 = 0.25;

/// Directions spread evenly over a sphere, on a spiral from one pole to the other.
fn rays() -> &'static [Vec3; RAY_COUNT] {
    static RAYS: OnceLock<[Vec3; RAY_COUNT]> = OnceLock::new();
    RAYS.get_or_init(|| {
        std::array::from_fn(|i| {
            let z = 1.0 - (2 * i + 1) as f64 / RAY_COUNT as f64;
            let r = (1.0 - z * z).sqrt();
            let a = i as f64 * PI * (3.0 - 5f64.sqrt());
            [r * cos(a), r * sin(a), z]
        })
    })
}

/// Where each ray meets a part first and the sign of its facing there.
type OwnHits = Vec<Option<(f64, f64)>>;

/// A part one of the rays meets: its place in the list, how far along, and the sign of its facing.
#[derive(Clone, Copy)]
struct Met {
    part: usize,
    t: f64,
    facing: f64,
}

type NearPart<'a> = (&'a Arc<Part>, &'a Arc<Mesh>);

/// Where the walls of a void are looked for.
fn reach_of(v: &Shell) -> Bounds {
    let g = [WALL_REACH_FT; 3];
    Bounds { min: sub(&v.box_.min, &g), max: add(&v.box_.max, &g) }
}

/// The parts that can wall in a void, in part order: all of the design that find_mesh_walls reads.
fn near_parts<'a>(d: &'a Design, v: &Shell, reach: Bounds) -> Vec<NearPart<'a>> {
    let mut places = vec![];
    d.parts.index().parts(&d.parts).meeting(&Box3::around(&reach), &mut places);
    let near = |p: &'a Arc<Part>| {
        let m = list_mesh(p)?;
        let wanted = [MESH, WINDOW, ROOM, HULL].contains(&p.ty) && !Arc::ptr_eq(p, &v.part);
        let b = if wanted { face_list_extents(m) } else { None }?;
        boxes_meet(b, reach, None).then_some((p, m))
    };
    places.iter().filter_map(|i| d.parts.get(*i as usize)).filter_map(near).collect()
}

fn find_mesh_walls(v: &Shell, reach: Bounds, parts: &[NearPart<'_>]) -> Option<MeshWalls> {
    let ty = |i: usize| parts[i].0.ty;
    let of_type = |t: u8| (0..parts.len()).filter(move |i| ty(*i) == t);
    let c = &v.centroid;
    if !is_inside_stored_faces(&v.faces, c) || shell_winding(v, c) < 0.5 {
        return None;
    }
    let is_mesh = |i: usize| ty(i) == MESH || ty(i) == WINDOW;
    let across = sub(&reach.max, &reach.min);
    let far = hypot3(across[0], across[1], across[2]);
    // The parts some ray meets, Mesh parts first, then Windows, then Rooms: the order of two met at one distance.
    let mut own: Vec<(usize, OwnHits)> = vec![];
    let meet = |t: u8, own: &mut Vec<(usize, OwnHits)>| {
        for i in of_type(t) {
            let Some(skin) = skin_of_faces(parts[i].1) else { continue };
            let hits: OwnHits = rays().iter().map(|dir| skin_ray_hit(&skin, c, dir, far)).collect();
            if hits.iter().any(|h| h.is_some()) {
                own.push((i, hits));
            }
        }
    };
    meet(MESH, &mut own);
    if own.is_empty() {
        return None;
    }
    meet(WINDOW, &mut own);
    let reached = (0..RAY_COUNT).filter(|i| own.iter().any(|(_, h)| h[*i].is_some())).count();
    if (reached as f64) < MESH_MIN_SHARE * RAY_COUNT as f64 {
        return None;
    }
    meet(ROOM, &mut own);
    let order: Vec<Vec<Met>> = (0..RAY_COUNT)
        .map(|i| {
            let mut met: Vec<Met> = own.iter().filter_map(|(part, h)| h[i].map(|(t, facing)| Met { part: *part, t, facing })).collect();
            met.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
            met
        })
        .collect();
    let or = |x: f64, other: f64| if x == 0.0 || x.is_nan() { other } else { x };
    // The side of its walls the void sees.
    let sigma = or(js_sign(order.iter().fold(0.0, |s, met| s + met.first().map_or(0.0, |h| h.facing))), -1.0);
    // Furnishing: a part most of whose rays meet another wall, near and turned to the void, right behind it.
    let mut first_met = vec![(0u32, 0u32); parts.len()];
    for (met, dir) in order.iter().zip(rays()) {
        let Some(h) = met.first().filter(|h| is_mesh(h.part)) else { continue };
        let e = &mut first_met[h.part];
        e.0 += 1;
        let next = met.iter().find(|x| x.part != h.part && x.t > h.t);
        if next.is_some_and(|x| x.facing == sigma && in_box(reach, &add(c, &scale(dir, x.t)), None)) {
            e.1 += 1;
        }
    }
    let furnishing: Vec<bool> = first_met.iter().map(|(n, covered)| covered * 2 > *n).collect();
    let hulls: Vec<(usize, Skin)> = of_type(HULL).filter_map(|i| Some((i, skin_of_faces(parts[i].1)?))).collect();
    let first: Vec<Option<usize>> = order
        .iter()
        .zip(rays())
        .map(|(met, dir)| {
            let mut best = met.iter().find(|h| !furnishing[h.part]).map(|h| (h.part, h.t));
            for (i, skin) in &hulls {
                if let Some((t, _)) = skin_ray_hit(skin, c, dir, best.map_or(far, |b| b.1)) {
                    if t < best.map_or(f64::INFINITY, |b| b.1) {
                        best = Some((*i, t));
                    }
                }
            }
            best.map(|b| b.0)
        })
        .collect();
    let seen = |i: usize| first.iter().filter(|p| **p == Some(i)).count() as f64;
    let mesh_wall: Vec<bool> = (0..parts.len()).map(|i| is_mesh(i) && !furnishing[i] && parts[i].1.corners_len() > 0).collect();
    let is_wall: Vec<bool> = (0..parts.len())
        .map(|i| mesh_wall[i] || (ty(i) == HULL && seen(i) > 0.0) || (ty(i) == ROOM && seen(i) >= WALL_MIN_SHARE * RAY_COUNT as f64))
        .collect();
    let share_of = |which: &[bool]| first.iter().flatten().filter(|i| which[**i]).count() as f64 / RAY_COUNT as f64;
    let (share, mesh_share) = (share_of(&is_wall), share_of(&mesh_wall));
    if share < ENCLOSED_SHARE || mesh_share < MESH_MIN_SHARE || !first.iter().flatten().any(|i| ty(*i) == MESH && mesh_wall[*i]) {
        return None;
    }
    let walls: Vec<usize> = (0..parts.len()).filter(|i| is_wall[*i]).collect();
    let part_faces: Vec<MeshWallsPartFace> = walls.iter().map(|i| wall_faces(parts[*i].0, parts[*i].1, reach)).collect();
    let mut all = MeshBuilder::new(part_faces.iter().map(|w| w.faces.corners_len() / 3).sum(), part_faces.iter().map(|w| w.of.len()).sum());
    for w in &part_faces {
        all.copy_faces(&w.faces, 0..w.faces.faces());
    }
    let facing = |i: usize| {
        let hits = own.iter().find(|x| x.0 == i).map_or(&[][..], |x| &x.1);
        or(js_sign(hits.iter().flatten().fold(0.0, |s, h| s + h.1)), sigma)
    };
    let skins = walls.iter().filter(|i| mesh_wall[**i]).filter_map(|i| Some(WallSkin { part: parts[*i].0.clone(), skin: skin_of_faces(parts[*i].1)?, facing: facing(*i) }));
    Some(MeshWalls(Arc::new(MeshWallsData {
        shell: v.clone(),
        parts: walls.iter().map(|i| parts[*i].0.clone()).collect(),
        faces: all.finish(None),
        share,
        mesh_share,
        skins: skins.collect(),
        part_faces,
    })))
}

/// A wall part's faces: all of them, or a hull's near the void.
fn wall_faces(p: &Arc<Part>, m: &Arc<Mesh>, reach: Bounds) -> MeshWallsPartFace {
    let near = |f: u32| {
        let b = box_of(m.shape.pos.view().iter_of(m.corners(f)));
        b.is_some_and(|b| boxes_meet(b, reach, None))
    };
    let of: Vec<u32> = (0..m.faces()).filter(|f| p.ty != HULL || near(*f)).collect();
    if of.len() == m.faces() as usize {
        return MeshWallsPartFace { part: p.clone(), faces: m.clone(), of };
    }
    let mut b = MeshBuilder::new(of.iter().map(|f| m.tris(*f).len()).sum(), of.len());
    of.iter().for_each(|f| {
        b.copy_face(m, *f);
    });
    MeshWallsPartFace { part: p.clone(), faces: b.finish(None), of }
}

/// A place a piece passes through a wall: how far along it, the triangle's normal, and the wall's place in `skins`.
pub(crate) struct Crossing {
    pub(crate) t: f64,
    pub(crate) n: Vec3,
    pub(crate) wall: usize,
}

/// The first place from `a` to `b` through a Mesh or Window wall that `keep` takes.
pub(crate) fn mesh_wall_crossing(m: &MeshWalls, a: &Vec3, b: &Vec3, keep: impl Fn(&Vec3) -> bool) -> Option<Crossing> {
    let mut best: Option<Crossing> = None;
    for (wall, s) in m.skins.iter().enumerate() {
        skin_segment_hits(&s.skin, a, b, true, |t, n| {
            if best.as_ref().is_none_or(|x| !(t >= x.t)) && keep(&lerp(a, b, t)) {
                best = Some(Crossing { t, n, wall });
            }
        });
    }
    best
}

pub(crate) fn in_walled_void(m: &MeshWalls, x: &Vec3, eps: f64) -> bool {
    is_inside_stored_faces(&m.shell.faces, x) || near_shell(&m.shell, x, eps)
}
