// SPDX-License-Identifier: MIT
//! What the hull tools share (build/hull/kernel.ts): corners taken apart and mixed, faces made from polygons and back
//! from a welded mesh, closed solids, and how segments and triangles meet.

// The comparisons are the original's, NaN and all.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::build::cdt::{middle, triangulate};
use crate::build::hull::fold::flat_together;
use crate::build::hull::frames::point_text;
use crate::build::shapes::{is_good_quad, MIN_EDGE_FT};
use crate::checks::diagnostics_shape::{is_sliver, t_junctions};
use crate::checks::triangle_budget::{max_shape_triangles, over_budget, triangles};
use crate::geometry::normals::Welder;
use crate::geometry::rasterise::{fuzzy_eq, mesh_tris, tri_collapsed, tri_normal, FUZZ};
use crate::geometry::relight::behind_dot;
use crate::geometry::voids::open_edges;
use crate::js::jsmath::atan2;
use crate::js::jsnum::{fround, js_max, js_min, js_round};
use crate::mesh::MeshBuilder;
use crate::model::index::QuickMap;
use crate::vec3::{add, clamp01, cross, dot, length as len, lerp_weighted, mid, newell, same_bytes, scale, sub, unit_div_or_x as game_unit, unit_recip as unit};
use crate::checks::diagnostics_shape::SLIVER_ALTITUDE_FT;
use crate::format::errors::SohError;
use crate::js::map::JsMap;
use crate::mesh::{Groups, Mesh};
use crate::planned::Makers;
use crate::vec3::{Vec2, Vec3};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// How close a new point may come to an existing vertex, or two near-parallel edges to each other, without being made the same (within FUZZ) before a tool refuses: the sliver line, 0.01 ft (about 3 mm).
pub const SNAP_FT: f64 = SLIVER_ALTITUDE_FT;

/// SNAP_FT for a message.
pub fn snap_text() -> &'static str {
    "0.01 ft"
}

#[derive(Clone)]
pub struct Corner {
    pub pos: Vec3,
    pub uv: Vec2,
    pub normal: Vec3,
    pub extra: Vec<u8>,
}

/// A flat polygon: corners counter-clockwise seen from outside, and the attribute block its faces get.
#[derive(Clone)]
pub struct Poly {
    pub corners: Vec<Corner>,
    pub attr: Vec<u8>,
}

/// A stored triangle of a mesh: its welded corner ids and corners (as stored), its face's attributes and source.
#[derive(Clone)]
pub struct MeshTri {
    pub v: [u32; 3],
    /// UV, normal and trailer of each corner.
    pub c: [Corner; 3],
    pub attr: Vec<u8>,
    /// The index of the face it came from, or NEW_FACE for a new one (the original has -1).
    pub face: u32,
    /// The index in `tris` of the other half of the quad it is half of, or null.
    pub quad_of: Option<u32>,
    /// Which face it is of, to the user (FACES.md): triangles of one number are one face. A number of the mesh's own as
    /// `to_mesh` gives it (`group_ids`), one by `new_group`, or NO_GROUP. Goes with the triangle wherever `face` does.
    pub group: u32,
}

/// A triangle that came from no face.
pub const NEW_FACE: u32 = u32::MAX;

/// A triangle that stands alone, or is half of a stored quad or of a pair that does.
pub const NO_GROUP: u32 = u32::MAX;

/// Group numbers from here on are a tool's own (`new_group`); those below are a stored face's.
const NEW_GROUPS: u32 = 1 << 31;

static NEXT_GROUP: AtomicU32 = AtomicU32::new(0);

/// A number for a face a tool makes, which no other face has, of this mesh or another, so meshes can be put together.
/// It never leaves the tools: a stored group is named by its lowest face.
pub fn new_group() -> u32 {
    NEW_GROUPS + NEXT_GROUP.fetch_add(1, Relaxed) % (NEW_GROUPS - 1)
}

/// For each stored face, the number `to_mesh` gives its triangles: the lowest face of its group; its own for a polygon of
/// several triangles that stands alone, so that what a tool leaves of it is still one face; else NO_GROUP.
pub fn group_ids(m: &Mesh) -> Vec<u32> {
    let sizes = m.groups.as_ref().map(|g| g.sizes());
    let id = |f: u32| {
        let g = m.group_of(f);
        let several = m.kind(f) == 3 && m.tris(f).len() > 1;
        if several || sizes.as_ref().is_some_and(|s| s[g as usize] > 1) { g } else { NO_GROUP }
    };
    (0..m.faces()).map(id).collect()
}

/// New numbers for the faces of a mesh a tool made, for when its triangles go into another one: a stored number there would
/// be another face's.
pub struct NewGroups {
    ids: Vec<u32>,
    new: HashMap<u32, u32>,
}

impl NewGroups {
    pub fn of(m: &Mesh) -> NewGroups {
        NewGroups { ids: group_ids(m), new: HashMap::new() }
    }

    /// The number for the triangles of this stored face of it.
    pub fn group(&mut self, face: u32) -> u32 {
        match self.ids[face as usize] {
            NO_GROUP => NO_GROUP,
            id => *self.new.entry(id).or_insert_with(new_group),
        }
    }
}

/// New numbers for a mesh's own faces, for when its triangles are made faces without it (`mesh_faces` with no original): a
/// stored number says nothing there, and its face would come apart. For `MeshTri::group`, a triangle at a time.
pub fn renamed() -> impl FnMut(u32) -> u32 {
    let mut new: HashMap<u32, u32> = HashMap::new();
    move |g| if g < NEW_GROUPS { *new.entry(g).or_insert_with(new_group) } else { g }
}

pub type Tri = [Vec3; 3];

/// Faces as triangles over welded corners.
#[derive(Clone)]
pub struct HullMesh {
    pub pos: Vec<Vec3>,
    pub tris: Vec<MeshTri>,
}

#[derive(Clone)]
pub struct EdgeCrossingResult {
    pub t: f64,
    pub w: Vec3,
}

#[derive(Clone)]
pub struct SegmentDistanceResult {
    pub d: f64,
    pub s: f64,
    pub t: f64,
}

/// The triangles of a mesh by where they are, to find those near a box.
#[derive(Clone)]
pub struct TriGrid {
    lo: Vec<Vec3>,
    hi: Vec<Vec3>,
    /// The first has cells about as large as the triangles; those that would lie over many of them are in the next, whose
    /// cells are twice as wide, and so on. So a few large triangles beside many small ones are found by place too.
    levels: Vec<Level>,
}

#[derive(Clone)]
struct Level {
    /// How wide its cells are.
    h: f64,
    cells: QuickMap<u64, Vec<u32>>,
    all: Vec<u32>,
}

impl TriGrid {
    pub fn new(tris: &[Tri]) -> TriGrid {
        let round = |t: &Tri| len(&sub(&t[1], &t[0])) + len(&sub(&t[2], &t[1])) + len(&sub(&t[0], &t[2]));
        let sum = tris.iter().fold(0.0, |s, t| s + round(t));
        let mean = if tris.is_empty() { 1.0 } else { sum / (3 * tris.len()) as f64 };
        let least = |t: &Tri| -> Vec3 { std::array::from_fn(|k| js_min(js_min(t[0][k], t[1][k]), t[2][k])) };
        let most = |t: &Tri| -> Vec3 { std::array::from_fn(|k| js_max(js_max(t[0][k], t[1][k]), t[2][k])) };
        let h = if mean > 1e-3 { mean } else { 1e-3 };
        let level = |h: f64| Level { h, cells: QuickMap::default(), all: vec![] };
        let mut g = TriGrid { lo: tris.iter().map(least).collect(), hi: tris.iter().map(most).collect(), levels: vec![level(h)] };
        for i in 0..tris.len() {
            let mut n = 0;
            loop {
                if n == g.levels.len() {
                    g.levels.push(level(g.levels[n - 1].h * 2.0));
                }
                let l = &mut g.levels[n];
                let (a, b, span) = l.span(&g.lo[i], &g.hi[i]);
                n += 1;
                if span > MAX_TRI_CELLS && n < MAX_LEVELS {
                    continue;
                }
                l.all.push(i as u32);
                // One too large for every level is found by its level's list.
                if !(span > MAX_TRI_CELLS) {
                    each_cell(a, b, |k| l.cells.entry(k).or_default().push(i as u32));
                }
                break;
            }
        }
        g
    }

    /// The triangles whose boxes may meet this one, each once, ascending.
    pub fn near(&self, lo: &Vec3, hi: &Vec3) -> Vec<u32> {
        let meets = |i: &u32| {
            let (l, h) = (&self.lo[*i as usize], &self.hi[*i as usize]);
            (0..3).all(|k| l[k] <= hi[k] && h[k] >= lo[k])
        };
        let mut got = vec![];
        for (n, l) in self.levels.iter().enumerate().filter(|(_, l)| !l.all.is_empty()) {
            let (a, b, span) = l.span(lo, hi);
            if !(span <= l.all.len() as f64) || n + 1 == MAX_LEVELS {
                got.extend(l.all.iter().copied().filter(meets));
            } else {
                each_cell(a, b, |k| got.extend(l.cells.get(&k).into_iter().flatten().copied().filter(meets)));
            }
        }
        got.sort_unstable();
        got.dedup();
        got
    }
}

/// A triangle over more cells than this goes to the next level.
const MAX_TRI_CELLS: f64 = 64.0;
/// How many levels there are at most: the last one's cells are 2^31 times as wide as the first's, and it is asked whole.
const MAX_LEVELS: usize = 32;

impl Level {
    /// The cells a box covers, first and last on each axis, and how many.
    fn span(&self, lo: &Vec3, hi: &Vec3) -> (Vec3, Vec3, f64) {
        let c = |p: &Vec3| p.map(|x| (x / self.h).floor());
        let (a, b) = (c(lo), c(hi));
        (a, b, (b[0] - a[0] + 1.0) * (b[1] - a[1] + 1.0) * (b[2] - a[2] + 1.0))
    }
}

/// The key of each cell from a to b. Two cells may share one: a triangle found by it is tested by its box.
fn each_cell(a: Vec3, b: Vec3, mut f: impl FnMut(u64)) {
    let [x, y, z] = std::array::from_fn(|k| a[k] as i64..=b[k] as i64);
    for x in x {
        for y in y.clone() {
            for z in z.clone() {
                f((x.wrapping_mul(0x9e37_79b1) ^ y.wrapping_mul(0x85eb_ca77_c2b3) ^ z.wrapping_mul(0x27d4_eb2f_1656_67c5)) as u64);
            }
        }
    }
}

/// What faceFaults finds: counts of each fault, and where (each fault's points, in the order counted).
#[derive(Clone)]
pub struct FaceFaults {
    /// Open edges once T-junctions are paired (geometry/voids.ts openEdges).
    pub open: f64,
    /// Corners lying on another face's edge (checks/diagnostics-shape.ts tJunctions).
    pub t_junctions: f64,
    /// Stored triangles thinner than the sliver line (isSliver).
    pub slivers: f64,
    /// Stored triangles the game drops as collapsed (AuScTri::Collapsed).
    pub degenerate: f64,
    /// Corners whose normal is more than 95 degrees from their triangle's (BEHIND_DOT).
    pub lit_behind: f64,
    /// Edges used by more than two stored triangles, corners welded at FUZZ and collapsed triangles left out: where two sheets touch along a line, or a triangle is stored twice (its three edges).
    pub odd_edges: f64,
    /// Stored triangles that repeat an earlier one: the same three welded corners, wound the same way.
    pub repeated: f64,
    /// Where the faults above oddEdges are, in the order counted: one point per collapsed or thin triangle and per corner lit from behind, triangle by triangle; then the T-junctions; then one per open edge.
    pub points: Vec<Vec3>,
    /// Where the odd edges are (each edge's middle), then the repeated triangles (each one's center).
    pub odd_points: Vec<Vec3>,
}

/// `text`, a figure and what follows it ("8 cm", "11-cornered"), with "a" or "an" before it as the figure is said.
pub fn a_figure(text: &str) -> String {
    let whole: String = text.chars().filter(|c| *c != ',').take_while(char::is_ascii_digit).collect();
    let an = whole.starts_with('8') || (whole.len() % 3 == 2 && (whole.starts_with("11") || whole.starts_with("18")));
    format!("{} {text}", if an { "an" } else { "a" })
}

/// A corner of a mesh as the tools take it apart.
pub fn corner_of(m: &Mesh, corner: u32) -> Corner {
    Corner { pos: *m.shape.pos.view().at(corner), uv: m.uv.at(corner), normal: *m.nrm.view().at(corner), extra: m.trailer(corner).to_vec() }
}

/// Trailers mixed at weights `w`: the same bytes when all are the same; else the heaviest one's, with the numbers of a
/// second UV, a glow and a paint color mixed where all have the same fields.
fn mix_extra(es: &[&Vec<u8>], w: &[f64]) -> Vec<u8> {
    if es.iter().all(|x| *x == es[0]) {
        return es[0].clone();
    }
    let k = (1..es.len()).fold(0, |k, i| if w[i] > w[k] { i } else { k });
    let mut out = es[k].clone();
    if out.is_empty() || !es.iter().all(|x| x.len() == out.len() && x[0] == out[0]) {
        return out;
    }
    let mix = |get: &dyn Fn(&[u8]) -> f64| es.iter().zip(w).fold(0.0, |s, (x, w)| s + w * get(x));
    let mut at = 1;
    let has = out[0];
    let floats = 2 * usize::from(has & 0x02 != 0) + usize::from(has & 0x04 != 0);
    for _ in 0..floats {
        if at + 4 <= out.len() {
            let x = mix(&|b| f64::from(f32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])));
            out[at..at + 4].copy_from_slice(&(x as f32).to_be_bytes());
        }
        at += 4;
    }
    if has & 0x10 != 0 && at + 9 <= out.len() {
        for p in [at + 3, at + 5, at + 7] {
            let x = js_round(mix(&|b| f64::from(u16::from_be_bytes([b[p], b[p + 1]]))));
            out[p..p + 2].copy_from_slice(&(x as u16).to_be_bytes());
        }
    }
    out
}

pub(crate) fn center(ps: &[Vec3]) -> Vec3 {
    scale(&ps.iter().fold([0.0; 3], |s, p| add(&s, p)), 1.0 / ps.len() as f64)
}

fn no_area(a: &Vec3, b: &Vec3, c: &Vec3) -> bool {
    tri_collapsed(&[*a, *b, *c]) || !(len(&cross(&sub(b, a), &sub(c, a))) > 0.0)
}

/// A triangle's longest edge, and its shortest altitude: twice its area over that.
fn longest_and_thinness(a: &Vec3, b: &Vec3, c: &Vec3) -> (f64, f64) {
    let longest = js_max(js_max(len(&sub(b, a)), len(&sub(c, b))), len(&sub(a, c)));
    (longest, len(&cross(&sub(b, a), &sub(c, a))) / longest)
}

fn sliver_tri(a: &Vec3, b: &Vec3, c: &Vec3) -> bool {
    let (longest, thin) = longest_and_thinness(a, b, c);
    is_sliver(thin, longest)
}

fn thinness(a: &Vec3, b: &Vec3, c: &Vec3) -> f64 {
    longest_and_thinness(a, b, c).1
}

/// The middle of a polygon by the area of its fan, with everything a corner carries mixed by the same weights. The place
/// is worked out from the first corner, so it keeps its digits far from the origin.
fn centroid_corner(c: &[Corner]) -> Corner {
    let mut w = vec![0.0; c.len()];
    let mut total = 0.0;
    for k in 1..c.len() - 1 {
        let a = len(&cross(&sub(&c[k].pos, &c[0].pos), &sub(&c[k + 1].pos, &c[0].pos)));
        w[0] += a;
        w[k] += a;
        w[k + 1] += a;
        total += 3.0 * a;
    }
    w.iter_mut().for_each(|x| *x /= total);
    let m = |f: &dyn Fn(&Corner) -> f64| c.iter().zip(&w).fold(0.0, |s, (x, w)| s + w * f(x));
    let o = c[0].pos;
    Corner {
        pos: std::array::from_fn(|k| o[k] + m(&|x| x.pos[k] - o[k])),
        uv: std::array::from_fn(|k| fround(m(&|x| x.uv[k]))),
        normal: game_unit(&std::array::from_fn(|k| m(&|x| x.normal[k]))),
        extra: mix_extra(&c.iter().map(|x| &x.extra).collect::<Vec<_>>(), &w),
    }
}

/// A face over these corners, as they are to be stored.
fn put_face(b: &mut MeshBuilder, kind: u8, corners: &[&Corner], attr: &[u8]) {
    corners.iter().for_each(|c| b.corner(c.pos, c.normal, c.uv, &c.extra));
    b.face(kind, attr, &[], None);
}

/// faces_from_corners, added to a mesh being made: what each polygon becomes is one face. Gives where each one's stored faces begin, and where the
/// last one's end.
fn add_polys(b: &mut MeshBuilder, polys: &[Poly], what: &str) -> Result<Vec<u32>, SohError> {
    let mut firsts = Vec::with_capacity(polys.len() + 1);
    put_polys(b, polys, what, &mut firsts)?;
    Ok(firsts)
}

fn put_polys(b: &mut MeshBuilder, polys: &[Poly], what: &str, firsts: &mut Vec<u32>) -> Result<(), SohError> {
    let refuse = |text: String| Err(SohError::new(format!("{what}: {text}")));
    let total = polys.iter().map(|p| p.corners.len().max(3) - 2).sum::<usize>() as f64;
    let too_many = |n: f64| over_budget(what, &format!("these polygons make {}", triangles(n)), None, None);
    if total > max_shape_triangles() {
        return Err(too_many(total));
    }
    let mut added = 0.0;
    for poly in polys {
        firsts.push(b.faces());
        let c = &poly.corners;
        let n = c.len();
        if n < 3 {
            return refuse(format!("a face needs at least 3 corners, got {n}"));
        }
        let ps: Vec<Vec3> = c.iter().map(|x| x.pos).collect();
        for (i, p) in ps.iter().enumerate() {
            let q = &ps[(i + 1) % n];
            if !(len(&sub(q, p)) >= MIN_EDGE_FT) {
                return refuse(format!("it would have an edge under 0.03 mm long at {}, too short for the game to keep; move those corners apart", point_text(&mid(p, q))));
            }
        }
        // Stored clockwise.
        let mut tri = |x: &Corner, y: &Corner, z: &Corner| {
            if no_area(&x.pos, &y.pos, &z.pos) {
                return refuse(format!("it would have a triangle with no area at {}; move its corners off one line", point_text(&center(&[x.pos, y.pos, z.pos]))));
            }
            put_face(b, 1, &[x, z, y], &poly.attr);
            Ok(())
        };
        if n == 3 {
            tri(&c[0], &c[1], &c[2])?;
            continue;
        }
        let nn = newell(&ps);
        let named = || format!("{} face at {}", a_figure(&format!("{n}-cornered")), point_text(&center(&ps)));
        if !(len(&nn) > 0.0) {
            return refuse(format!("{} has no area; move its corners off one line", named()));
        }
        let nu = unit(&nn);
        let flat_at: Vec<bool> = (0..n).map(|k| thinness(&ps[(k + n - 1) % n], &ps[k], &ps[(k + 1) % n]) <= FUZZ).collect();
        let normal_of = |i: usize, j: usize, k: usize| cross(&sub(&ps[j], &ps[i]), &sub(&ps[k], &ps[i]));
        if n == 4 {
            if !flat_at.contains(&true) && is_good_quad(&ps, &nu) {
                put_face(b, 2, &[&c[0], &c[3], &c[2], &c[2], &c[1], &c[0]], &poly.attr);
                continue;
            }
            let along = |[i, j, k]: [usize; 3]| !no_area(&ps[i], &ps[j], &ps[k]) && thinness(&ps[i], &ps[j], &ps[k]) > FUZZ && dot(&normal_of(i, j, k), &nn) > 0.0;
            let facing = |[i, j, k]: [usize; 3]| unit(&normal_of(i, j, k));
            let splits: Vec<[[usize; 3]; 2]> = [[[0, 1, 2], [0, 2, 3]], [[1, 2, 3], [1, 3, 0]]].into_iter().filter(|s| along(s[0]) && along(s[1])).collect();
            let folds = |s: &[[usize; 3]; 2]| dot(&facing(s[0]), &facing(s[1])) < 0.0;
            let pick = match &splits[..] {
                [] => return refuse(format!("a four-sided face at {} has no area or crosses itself; move its corners", point_text(&center(&ps)))),
                [s, t] if folds(s) && !folds(t) => t,
                [s, ..] => s,
            };
            for [i, j, k] in *pick {
                tri(&c[i], &c[j], &c[k])?;
            }
            continue;
        }
        let convex = (0..n).all(|k| {
            let (e, f) = (sub(&ps[(k + 1) % n], &ps[k]), sub(&ps[(k + 2) % n], &ps[(k + 1) % n]));
            dot(&cross(&e, &f), &nn) > 0.0 || (flat_at[(k + 1) % n] && dot(&e, &f) > 0.0)
        });
        if convex {
            if !(1..n - 1).any(|k| sliver_tri(&ps[0], &ps[k], &ps[k + 1])) {
                for k in 1..n - 1 {
                    tri(&c[0], &c[k], &c[k + 1])?;
                }
                continue;
            }
            // A fan with a sliver in it: from the middle instead, two triangles more.
            let mc = centroid_corner(c);
            for k in 0..n {
                tri(&mc, &c[k], &c[(k + 1) % n])?;
            }
            added += 2.0;
            if total + added > max_shape_triangles() {
                return Err(too_many(total + added));
            }
            continue;
        }
        let [e1, e2] = plane_axes(&nu);
        let flat: Vec<Vec2> = ps.iter().map(|p| [dot(p, &e1), dot(p, &e2)]).collect();
        let segments: Vec<[u32; 2]> = (0..n).map(|i| [i as u32, ((i + 1) % n) as u32]).collect();
        let mut kept = triangulate(&flat, &segments, what)?.tris;
        kept.retain(|t| inside2(&middle(t, &flat), &flat));
        if kept.len() != n - 2 {
            return refuse(format!("{} crosses or folds over itself; move its corners so its outline doesn't cross", named()));
        }
        for t in kept {
            let [x, y, z] = t.map(|i| &c[i as usize]);
            tri(x, y, z)?;
        }
    }
    firsts.push(b.faces());
    for (poly, w) in polys.iter().zip(firsts.windows(2)).filter(|(_, w)| w[1] - w[0] > 1) {
        // Four corners may bend; more are one face where they lie flat.
        if poly.corners.len() == 4 || flat_together(&[poly.corners.iter().map(|c| c.pos).collect()]) {
            b.one_face(w[0]..w[1]);
        }
    }
    Ok(())
}

/// Whether a mesh's corner is still as the original's: its place within FUZZ (the welded one is another corner's), the
/// rest the very same.
fn same_corner(p: &Vec3, c: &Corner, o: &Mesh, corner: u32) -> bool {
    fuzzy_eq(p, o.shape.pos.view().at(corner)) && c.uv == o.uv.at(corner) && c.normal == *o.nrm.view().at(corner) && same_bytes(&c.extra, o.trailer(corner))
}

/// Corner `k` of a triangle where the mesh has it: the welded place is the one that counts.
pub(crate) fn placed(m: &HullMesh, t: &MeshTri, k: usize) -> Corner {
    Corner { pos: m.pos[t.v[k] as usize], ..t.c[k].clone() }
}

/// The one corner of `t` that `o` doesn't have.
pub(crate) fn lone(t: &MeshTri, o: &MeshTri) -> Option<usize> {
    let mut ks = (0..3).filter(|k| !o.v.contains(&t.v[*k]));
    ks.next().filter(|_| ks.next().is_none())
}

/// The six corners of the quad that triangles `i` and `j` still make, judged from both halves; None when they don't.
fn quad_from(m: &HullMesh, i: u32, j: u32) -> Option<[Corner; 6]> {
    let a = &m.tris[i as usize];
    let b = m.tris.get(j as usize).filter(|b| i != j && b.quad_of == Some(i) && a.group == b.group && same_bytes(&a.attr, &b.attr))?;
    let turn = |t: &MeshTri, k: usize| [(k + 2) % 3, k, (k + 1) % 3].map(|x| (t.v[x], placed(m, t, x)));
    let ([a0, a1, a2], [b0, b1, b2]) = (turn(a, lone(a, b)?), turn(b, lone(b, a)?));
    if a0.0 != b2.0 || a2.0 != b0.0 || a0.0 == a2.0 {
        return None;
    }
    let ps = [a0.1.pos, b1.1.pos, a2.1.pos, a1.1.pos];
    let nn = newell(&ps);
    if !(len(&nn) > 0.0) {
        return None;
    }
    let n = unit(&nn);
    (is_good_quad(&ps, &n) && is_good_quad(&[ps[2], ps[3], ps[0], ps[1]], &n)).then_some([a0.1, a1.1, a2.1, b0.1, b1.1, b2.1])
}

/// Six times the signed volume of a, b, c, d.
fn vol(a: &Vec3, b: &Vec3, c: &Vec3, d: &Vec3) -> f64 {
    dot(&cross(&sub(b, a), &sub(c, a)), &sub(d, a))
}

/// By x, then y, then z.
fn before(a: &Vec3, b: &Vec3) -> bool {
    if a[0] != b[0] {
        a[0] < b[0]
    } else if a[1] != b[1] {
        a[1] < b[1]
    } else {
        a[2] < b[2]
    }
}

/// Where the segment p-q goes through triangle `t`, from one side to the other.
fn pierce_point(p: &Vec3, q: &Vec3, t: &Tri) -> Option<Vec3> {
    let n = cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]));
    let nl = len(&n);
    if !(nl > 0.0) {
        return None;
    }
    let (sp, sq) = (dot(&n, &sub(p, &t[0])) / nl, dot(&n, &sub(q, &t[0])) / nl);
    if !((sp > 0.0 && sq < 0.0) || (sp < 0.0 && sq > 0.0)) {
        return None;
    }
    let x = add(p, &scale(&sub(q, p), sp / (sp - sq)));
    on_tri(&x, t).then_some(x)
}

/// Whether the point is within FUZZ of the triangle.
fn on_tri(p: &Vec3, t: &Tri) -> bool {
    len(&sub(&closest_on_tri(p, t), p)) <= FUZZ
}

/// The corner `t` of the way from `a` to `b`: position, UV and trailer mixed, and the normal mixed and then made unit, as the game splits a point (AuPointTexN::LinearInterpolate, OpenShoresMain@5972fc2 ...
pub fn lerp_corner(a: &Corner, b: &Corner, t: f64) -> Corner {
    let s = 1.0 - t;
    let two = |x: &Vec2, y: &Vec2, k: usize| fround(x[k] * s + y[k] * t);
    Corner {
        pos: lerp_weighted(&a.pos, &b.pos, t),
        uv: [two(&a.uv, &b.uv, 0), two(&a.uv, &b.uv, 1)],
        normal: game_unit(&lerp_weighted(&a.normal, &b.normal, t)),
        extra: mix_extra(&[&a.extra, &b.extra], &[s, t]),
    }
}

/// The corner at weights `w` of three corners: as lerpCorner, over a triangle.
pub fn bary_corner(c: &[Corner; 3], w: &Vec3) -> Corner {
    let m = |f: &dyn Fn(&Corner) -> f64| w[0] * f(&c[0]) + w[1] * f(&c[1]) + w[2] * f(&c[2]);
    Corner {
        pos: std::array::from_fn(|k| m(&|x| x.pos[k])),
        uv: std::array::from_fn(|k| fround(m(&|x| x.uv[k]))),
        normal: game_unit(&std::array::from_fn(|k| m(&|x| x.normal[k]))),
        extra: mix_extra(&[&c[0].extra, &c[1].extra, &c[2].extra], w),
    }
}

/// Whether a point is inside a 2D polygon (crossing number; on the outline is either).
pub fn inside2(p: &Vec2, poly: &[Vec2]) -> bool {
    let mut inn = false;
    for (i, a) in poly.iter().enumerate() {
        let b = &poly[if i == 0 { poly.len() - 1 } else { i - 1 }];
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < ((b[0] - a[0]) * (p[1] - a[1])) / (b[1] - a[1]) + a[0] {
            inn = !inn;
        }
    }
    inn
}

/// A plane's in-plane axes for unit normal `n`.
pub fn plane_axes(n: &Vec3) -> [Vec3; 2] {
    let [ax, ay, az] = n.map(f64::abs);
    let pick = if ax <= ay && ax <= az {
        [1.0, 0.0, 0.0]
    } else if ay <= az {
        [0.0, 1.0, 0.0]
    } else {
        [0.0, 0.0, 1.0]
    };
    let e1 = unit(&cross(&pick, n));
    [e1, cross(n, &e1)]
}

/// Faces for flat polygons, each counter-clockwise seen from outside, in the game's winding (stored clockwise): - 3 corners, a tri face; - 4, a quad face when isGoodQuad (planar within FUZZ/10 and strictly convex, build/shapes.ts), ...
pub fn faces_from_corners(polys: &[Poly], what: &str) -> Result<Arc<Mesh>, SohError> {
    let mut b = MeshBuilder::new(0, polys.len());
    add_polys(&mut b, polys, what)?;
    Ok(b.finish(None))
}

/// The same, with the polygon each stored face is of.
pub fn faces_of_polys(polys: &[Poly], what: &str) -> Result<(Arc<Mesh>, Vec<u32>), SohError> {
    let mut b = MeshBuilder::new(0, polys.len());
    let firsts = add_polys(&mut b, polys, what)?;
    let of = firsts.windows(2).enumerate().flat_map(|(i, w)| std::iter::repeat_n(i as u32, (w[1] - w[0]) as usize)).collect();
    Ok((b.finish(None), of))
}

/// A polygon's corners projected onto its plane and scaled to 0..1 on each axis: the rule shapes.ts's triFace uses for each triangle (the first edge along u, the plane's normal (Newell's) crossed with it along v), applied to the ... (`more` is [] when left out.)
pub fn planar_uv(poly: &[Vec3], more: Option<&[Vec3]>) -> Vec<Vec2> {
    let n = unit(&newell(poly));
    let a = &poly[0];
    let e1 = unit(&sub(&poly[1], a));
    let e2 = cross(&n, &e1);
    let flat = |p: &Vec3| [dot(&sub(p, a), &e1), dot(&sub(p, a), &e2)];
    let mut st: Vec<Vec2> = poly.iter().map(flat).collect();
    let [lo, hi]: [Vec2; 2] = [(js_min as fn(f64, f64) -> f64, f64::INFINITY), (js_max, f64::NEG_INFINITY)].map(|(f, from)| [0, 1].map(|k| st.iter().fold(from, |x, p| f(x, p[k]))));
    st.extend(more.unwrap_or(&[]).iter().map(flat));
    let share = |x: f64, k: usize| {
        if !(hi[k] > lo[k]) {
            return 0.0;
        }
        let s = (x - lo[k]) / (hi[k] - lo[k]);
        if s < 1e-9 {
            0.0
        } else if s > 1.0 - 1e-9 {
            1.0
        } else {
            fround(s)
        }
    };
    st.iter().map(|p| [share(p[0], 0), share(p[1], 1)]).collect()
}

/// `faces` as a mesh: corners welded at FUZZ (geometry/normals.ts Welder, the game's FuzzyEquals), one entry per stored triangle (a quad's two halves, every triangle of a polygon, collapsed ones too), each with its source face and, ...
pub fn to_mesh(faces: &Arc<Mesh>) -> HullMesh {
    let mut w = Welder::new();
    let mut tris = Vec::with_capacity(faces.corners_len() / 3);
    let pos = faces.shape.pos.view();
    let groups = group_ids(faces);
    for f in 0..faces.faces() {
        let quad = faces.kind(f) == 2;
        let all = faces.tris(f);
        for t in all.clone() {
            tris.push(MeshTri {
                v: pos.tri(t).map(|p| w.id(p)),
                c: std::array::from_fn(|k| corner_of(faces, t * 3 + k as u32)),
                attr: faces.attr(f).to_vec(),
                face: f,
                quad_of: quad.then(|| all.start + all.end - 1 - t),
                group: groups[f as usize],
            });
        }
    }
    HullMesh { pos: (0..w.count() as u32).map(|i| w.at(i)).collect(), tris }
}

/// Which of the original's own group numbers still stand: those whose every triangle is there, of the face it was of. A face
/// a tool lost or cut a part of without naming a new group comes apart, so what a tool doesn't know of faces does no harm.
fn standing(m: &HullMesh, original: Option<&Arc<Mesh>>, by_face: &QuickMap<u64, Vec<u32>>) -> HashSet<u32> {
    // For each number, how many triangles have it, less those found where the original has them.
    let mut over: HashMap<u32, i64> = HashMap::new();
    for t in m.tris.iter().filter(|t| t.group < NEW_GROUPS) {
        *over.entry(t.group).or_insert(0) += 1;
    }
    let Some(o) = original.filter(|_| !over.is_empty()) else { return HashSet::new() };
    let mut lost: HashSet<u32> = HashSet::new();
    for f in 0..o.faces() {
        let g = o.group_of(f);
        let Some(n) = over.get_mut(&g) else { continue };
        let ids = by_face.get(&f.into()).map_or(&[][..], |l| l);
        if ids.len() == o.tris(f).len() && ids.iter().all(|i| m.tris[*i as usize].group == g) {
            *n -= ids.len() as i64;
        } else {
            lost.insert(g);
        }
    }
    over.into_iter().filter(|(g, n)| *n == 0 && !lost.contains(g)).map(|(g, _)| g).collect()
}

/// A mesh back as faces, in the order of its triangles: - every triangle of an `original` face that the mesh still holds unchanged (the same triangles, corners and attributes, and no others from that face; each corner's position ... (`what` is 'the hull tool' when left out.)
pub fn mesh_faces(m: &HullMesh, original: Option<&Arc<Mesh>>, what: Option<&str>) -> Result<Arc<Mesh>, SohError> {
    let what = what.unwrap_or("the hull tool");
    // Each source face's triangles, in order.
    let mut by_face: QuickMap<u64, Vec<u32>> = QuickMap::default();
    for (i, t) in m.tris.iter().enumerate().filter(|x| x.1.face != NEW_FACE) {
        by_face.entry(t.face.into()).or_default().push(i as u32);
    }
    let unchanged = |f: u32| {
        let (o, ids) = (original.filter(|o| f < o.faces())?, by_face.get(&f.into())?);
        let same = |(ti, s): (&u32, u32)| {
            let t = &m.tris[*ti as usize];
            same_bytes(&t.attr, o.attr(f)) && (0..3).all(|j| same_corner(&m.pos[t.v[j] as usize], &t.c[j], o, s * 3 + j as u32))
        };
        let one = |ti: &u32| m.tris[*ti as usize].group == m.tris[ids[0] as usize].group;
        (ids.len() == o.tris(f).len() && ids.iter().all(one) && ids.iter().zip(o.tris(f)).all(same)).then_some((o, ids))
    };
    let mut done = vec![false; m.tris.len()];
    let mut out = MeshBuilder::new(m.tris.len(), 0);
    // The group number of each face made: every turn of the loop that isn't passed over makes one.
    let mut groups: Vec<u32> = Vec::with_capacity(m.tris.len());
    for (i, t) in m.tris.iter().enumerate() {
        if done[i] {
            continue;
        }
        groups.push(t.group);
        if let Some((o, ids)) = unchanged(t.face) {
            out.copy_face(o, t.face);
            ids.iter().for_each(|k| done[*k as usize] = true);
            continue;
        }
        done[i] = true;
        // A pair is judged once, from both halves (quad_from).
        if let Some(j) = t.quad_of.filter(|j| done.get(*j as usize) == Some(&false)) {
            if let Some(q) = quad_from(m, i as u32, j) {
                done[j as usize] = true;
                put_face(&mut out, 2, &q.iter().collect::<Vec<_>>(), &t.attr);
                continue;
            }
        }
        add_polys(&mut out, &[Poly { corners: vec![placed(m, t, 0), placed(m, t, 2), placed(m, t, 1)], attr: t.attr.clone() }], what)?;
    }
    let kept = standing(m, original, &by_face);
    let mut out = out.columns();
    out.groups = Groups::by_name(groups.into_iter().map(|g| Some(g).filter(|g| *g != NO_GROUP && (*g >= NEW_GROUPS || kept.contains(g)))));
    Ok(out.finish(original))
}

/// Each edge of the mesh's triangles, keyed "lo,hi" by its welded corner ids, with the triangles using it in order.
pub fn edge_uses(m: &HullMesh) -> EdgeUses {
    let mut at: QuickMap<u64, u32> = QuickMap::default();
    let mut all: Vec<((u32, u32), Vec<u32>)> = vec![];
    for (i, t) in m.tris.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (t.v[k].min(t.v[(k + 1) % 3]), t.v[k].max(t.v[(k + 1) % 3]));
            if a == b {
                continue;
            }
            let e = *at.entry(u64::from(a) << 32 | u64::from(b)).or_insert_with(|| {
                all.push(((a, b), Vec::with_capacity(2)));
                all.len() as u32 - 1
            });
            let users = &mut all[e as usize].1;
            if users.last() != Some(&(i as u32)) {
                users.push(i as u32);
            }
        }
    }
    let mut out = EdgeUses::new();
    all.into_iter().for_each(|(k, v)| {
        out.set(k, v);
    });
    out
}

/// The volume `faces` enclose, over every stored triangle: above 0 for a closed solid in the game's winding (clockwise seen from outside), below 0 for one inside out.
pub fn signed_volume(faces: &Arc<Mesh>) -> f64 {
    let mut tris = mesh_tris(faces).peekable();
    let Some(&[o, ..]) = tris.peek() else { return 0.0 };
    let mut v = 0.0;
    for t in tris {
        let [a, b, c] = [sub(&t[0], &o), sub(&t[1], &o), sub(&t[2], &o)];
        v -= dot(&a, &cross(&b, &c));
    }
    v / 6.0
}

/// Refuses `faces` (called `name` in the message) unless they are a closed solid wound outward: an open edge (geometry/ voids.ts openEdges, T-junctions paired) is named by its midpoint, and a solid inside out by its volume's sign.
pub fn check_closed_solid(what: &str, faces: &Arc<Mesh>, name: &str) -> Result<(), SohError> {
    if let Some(e) = open_edges(faces).first() {
        let at = point_text(&mid(&e.a, &e.b));
        return Err(SohError::new(format!("{what}: {name} isn't closed: it has an open edge at {at}; close the gap there so it holds a volume")));
    }
    let v = signed_volume(faces);
    if v < 0.0 {
        return Err(SohError::new(format!("{what}: {name} is inside out (its faces face inwards); reverse its faces")));
    }
    if !(v > 0.0) {
        return Err(SohError::new(format!("{what}: {name} holds no volume; give it some thickness")));
    }
    Ok(())
}

/// The generalised winding number of `faces` at `p`: the signed solid angles of every stored triangle seen from `p` (Van Oosterom and Strackee's formula), over 4 pi. 1 inside a closed solid wound outward (the game's winding), 0 ...
pub fn winding_number(faces: &Arc<Mesh>, p: &Vec3) -> f64 {
    let mut s = 0.0;
    for t in mesh_tris(faces) {
        let [a, b, c] = [sub(&t[0], p), sub(&t[1], p), sub(&t[2], p)];
        let (la, lb, lc) = (len(&a), len(&b), len(&c));
        let num = dot(&a, &cross(&b, &c));
        let den = la * lb * lc + dot(&a, &b) * lc + dot(&a, &c) * lb + dot(&b, &c) * la;
        s += 2.0 * atan2(num, den);
    }
    -s / (4.0 * std::f64::consts::PI)
}

/// Where the segment e0 to e1 crosses the inside of triangle `t`: its parameter along the segment and the crossing's weights of t's corners.
pub fn edge_crossing(e0: &Vec3, e1: &Vec3, t: &[Vec3; 3]) -> Option<EdgeCrossingResult> {
    // From the triangle's first corner in space, so either way round it gives the same numbers.
    let mut r = 0;
    for k in 1..3 {
        if before(&t[k], &t[r]) {
            r = k;
        }
    }
    let (a, b, c) = (&t[r], &t[(r + 1) % 3], &t[(r + 2) % 3]);
    let nl = len(&cross(&sub(b, a), &sub(c, a)));
    if !(nl > 0.0) {
        return None;
    }
    let (s0, s1) = (vol(a, b, c, e0), vol(a, b, c, e1));
    if s0.abs() <= FUZZ * nl || s1.abs() <= FUZZ * nl || (s0 > 0.0) == (s1 > 0.0) {
        return None;
    }
    let w = [vol(e0, e1, b, c), vol(e0, e1, c, a), vol(e0, e1, a, b)];
    if !(w.iter().all(|x| *x > 0.0) || w.iter().all(|x| *x < 0.0)) {
        return None;
    }
    let sum = w[0] + w[1] + w[2];
    let w = w.map(|x| x / sum);
    let edges = [len(&sub(c, b)), len(&sub(a, c)), len(&sub(b, a))];
    if (0..3).any(|k| w[k] * nl <= FUZZ * edges[k]) {
        return None;
    }
    let mut out = [0.0; 3];
    (0..3).for_each(|k| out[(r + k) % 3] = w[k]);
    Some(EdgeCrossingResult { t: s0 / (s0 - s1), w: out })
}

/// The closest points of segments a0-a1 and b0-b1 (Ericson, Real-Time Collision Detection, 5.1.9): their distance and the parameters along each.
pub fn segment_distance(a0: &Vec3, a1: &Vec3, b0: &Vec3, b1: &Vec3) -> SegmentDistanceResult {
    let (d1, d2, r) = (sub(a1, a0), sub(b1, b0), sub(a0, b0));
    let (a, e, f) = (dot(&d1, &d1), dot(&d2, &d2), dot(&d2, &r));
    let (mut s, mut t);
    if a <= 0.0 && e <= 0.0 {
        (s, t) = (0.0, 0.0);
    } else if a <= 0.0 {
        (s, t) = (0.0, clamp01(f / e));
    } else {
        let c = dot(&d1, &r);
        if e <= 0.0 {
            (s, t) = (clamp01(-c / a), 0.0);
        } else {
            let b = dot(&d1, &d2);
            let denom = a * e - b * b;
            s = if denom > 0.0 { clamp01((b * f - c * e) / denom) } else { 0.0 };
            t = (b * s + f) / e;
            if t < 0.0 {
                (s, t) = (clamp01(-c / a), 0.0);
            } else if t > 1.0 {
                (s, t) = (clamp01((b - c) / a), 1.0);
            }
        }
    }
    let (p, q) = (add(a0, &scale(&d1, s)), add(b0, &scale(&d2, t)));
    SegmentDistanceResult { d: len(&sub(&p, &q)), s, t }
}

/// The point of triangle `t` closest to `p` (Ericson, 5.1.5). Over a needle, whose shares are lost in rounding, it is the one square under `p` in its plane: by the
/// shares it would lie some way along the needle, by as much as 0.07 ft on one 56 ft long.
pub fn closest_on_tri(p: &Vec3, t: &[Vec3; 3]) -> Vec3 {
    let [a, b, c] = t;
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(&ab, &ap), dot(&ac, &ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return *a;
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(&ab, &bp), dot(&ac, &bp));
    if d3 >= 0.0 && d4 <= d3 {
        return *b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return add(a, &scale(&ab, d1 / (d1 - d3)));
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(&ab, &cp), dot(&ac, &cp));
    if d6 >= 0.0 && d5 <= d6 {
        return *c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return add(a, &scale(&ac, d2 / (d2 - d6)));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        return add(b, &scale(&sub(c, b), (d4 - d3) / (d4 - d3 + (d5 - d6))));
    }
    let all = va + vb + vc;
    if all <= NEEDLE * dot(&ab, &ab) * dot(&ac, &ac) {
        let n = cross(&ab, &ac);
        return sub(p, &scale(&n, dot(&ap, &n) / dot(&n, &n)));
    }
    let den = 1.0 / all;
    add(a, &add(&scale(&ab, vb * den), &scale(&ac, vc * den)))
}

/// The square of the sine of a corner, 0.006 degrees: with one as narrow, or as near to flat, a triangle is a needle.
const NEEDLE: f64 = 1e-8;

/// Where two triangles meet, by trianglesMeet's tests: each edge's crossing of the other triangle, each corner within FUZZ of the other, and the midpoint of each pair of edges within FUZZ.
pub fn meeting_points(a: &[Vec3; 3], b: &[Vec3; 3]) -> Vec<Vec3> {
    let mut out = vec![];
    for k in 0..3 {
        let (a0, a1, b0, b1) = (&a[k], &a[(k + 1) % 3], &b[k], &b[(k + 1) % 3]);
        out.extend(pierce_point(a0, a1, b));
        out.extend(pierce_point(b0, b1, a));
        out.extend(on_tri(a0, b).then_some(*a0));
        out.extend(on_tri(b0, a).then_some(*b0));
        for l in 0..3 {
            let (b0, b1) = (&b[l], &b[(l + 1) % 3]);
            let r = segment_distance(a0, a1, b0, b1);
            if r.d <= FUZZ {
                out.push(scale(&add(&add(a0, &scale(&sub(a1, a0), r.s)), &add(b0, &scale(&sub(b1, b0), r.t))), 0.5));
            }
        }
    }
    out
}

/// Whether two triangles have a point in common, within FUZZ: touching counts, a shared corner included.
pub fn triangles_meet(a: &[Vec3; 3], b: &[Vec3; 3]) -> bool {
    let next = |k: usize| (k + 1) % 3;
    (0..3).any(|k| pierce_point(&a[k], &a[next(k)], b).is_some() || pierce_point(&b[k], &b[next(k)], a).is_some())
        || (0..3).any(|k| on_tri(&a[k], b) || on_tri(&b[k], a) || (0..3).any(|l| segment_distance(&a[k], &a[next(k)], &b[l], &b[next(l)]).d <= FUZZ))
}

/// The faults a hull tool's output must not have, over every stored triangle (a quad's both halves and every triangle of a polygon, where the shape notes look only at a face's facing triangle): - collapsed triangles: two corners ...
pub fn face_faults(faces: &Arc<Mesh>) -> FaceFaults {
    let behind = behind_dot();
    counted(faces, &|_, [a, b, c]| sliver_tri(a, b, c), &|_, n, lit| dot(lit, n) < behind)
}

/// face_faults, with what makes a triangle a sliver (by its number and corners) and what makes a corner lit from behind (by its
/// triangle's number and normal, and its own) the caller's: hull/thin.rs judges both by the face the triangle lies in.
pub(crate) fn counted(faces: &Arc<Mesh>, sliver: &dyn Fn(u32, &Tri) -> bool, lit_behind: &dyn Fn(u32, &Vec3, &Vec3) -> bool) -> FaceFaults {
    let mut out = FaceFaults { open: 0.0, t_junctions: 0.0, slivers: 0.0, degenerate: 0.0, lit_behind: 0.0, odd_edges: 0.0, repeated: 0.0, points: vec![], odd_points: vec![] };
    let mut w = Welder::new();
    // Each edge by its two points and how many use it, listed by its lower point as that is first met, then as it is.
    let mut edges: JsMap<u32, Vec<(u32, u32)>> = JsMap::new();
    let mut at: QuickMap<u64, u32> = QuickMap::default();
    let mut seen: HashSet<[u32; 3]> = HashSet::new();
    let mut again = vec![];
    let normals = faces.nrm.view();
    for (i, tri) in mesh_tris(faces).enumerate() {
        if tri_collapsed(&tri) {
            out.degenerate += 1.0;
            out.points.push(center(&tri));
            continue;
        }
        let ids = [w.id(&tri[0]), w.id(&tri[1]), w.id(&tri[2])];
        if ids[0] != ids[1] && ids[1] != ids[2] && ids[2] != ids[0] {
            let k = if ids[0] < ids[1] && ids[0] < ids[2] {
                0
            } else if ids[1] < ids[2] {
                1
            } else {
                2
            };
            if !seen.insert([ids[k], ids[(k + 1) % 3], ids[(k + 2) % 3]]) {
                again.push(center(&tri));
            }
            for e in 0..3 {
                let (a, b) = (ids[e].min(ids[(e + 1) % 3]), ids[e].max(ids[(e + 1) % 3]));
                let row = edges.get_or_set(a, Vec::new);
                let place = *at.entry(u64::from(a) << 32 | u64::from(b)).or_insert_with(|| {
                    row.push((b, 0));
                    row.len() as u32 - 1
                });
                row[place as usize].1 += 1;
            }
        }
        if sliver(i as u32, &tri) {
            out.slivers += 1.0;
            out.points.push(center(&tri));
        }
        let n = tri_normal(&tri);
        for (p, lit) in tri.iter().zip(normals.tri(i as u32)) {
            if lit_behind(i as u32, &n, lit) {
                out.lit_behind += 1.0;
                out.points.push(*p);
            }
        }
    }
    if let Some(tj) = t_junctions(faces) {
        out.t_junctions = tj.count;
        out.points.extend(tj.points);
    }
    for e in open_edges(faces) {
        out.open += 1.0;
        out.points.push(mid(&e.a, &e.b));
    }
    for (a, row) in edges.iter() {
        for (b, _) in row.iter().filter(|x| x.1 > 2) {
            out.odd_edges += 1.0;
            out.odd_points.push(mid(&w.at(*a), &w.at(*b)));
        }
    }
    out.repeated = again.len() as f64;
    out.odd_points.extend(again);
    out
}

/// The triangles at each edge, in the order the edges are first met; an edge is its two points, the lower first (the TypeScript core has a text for a key).
pub type EdgeUses = JsMap<(u32, u32), Vec<u32>>;

#[cfg(test)]
mod grid_tests {
    use super::*;
    use crate::model::testing::mixed_tris;

    #[test]
    fn the_grid_finds_what_asking_every_triangle_finds() {
        let tris = mixed_tris();
        let g = TriGrid::new(&tris);
        assert!(g.levels.len() > 3);
        for (i, t) in tris.iter().enumerate().take(400) {
            for r in [0.0, 0.01, 3.0, 80.0] {
                let (lo, hi) = (t[i % 3].map(|x| x - r), t[i % 3].map(|x| x + r));
                let every: Vec<u32> = (0..tris.len() as u32).filter(|j| (0..3).all(|k| g.lo[*j as usize][k] <= hi[k] && g.hi[*j as usize][k] >= lo[k])).collect();
                assert_eq!(g.near(&lo, &hi), every);
            }
        }
    }
}

#[cfg(test)]
mod group_tests {
    use super::*;

    #[test]
    fn a_face_stays_one_only_while_all_of_it_is_there_or_is_named_anew() {
        // A bent four-cornered face is two triangles and one face; a flat five-cornered one is three.
        let corner = |p: Vec3| Corner { pos: p, uv: [0.0; 2], normal: [0.0, 0.0, 1.0], extra: vec![0] };
        let poly = |ps: &[Vec3]| Poly { corners: ps.iter().map(|p| corner(*p)).collect(), attr: vec![0] };
        let bent = poly(&[[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 4.0, 1.0], [0.0, 4.0, 0.0]]);
        let five = poly(&[[10.0, 0.0, 0.0], [14.0, 0.0, 0.0], [16.0, 2.0, 0.0], [14.0, 4.0, 0.0], [10.0, 4.0, 0.0]]);
        let m = faces_from_corners(&[bent, five], "test").unwrap();
        let of = |m: &Mesh| (0..m.faces()).map(|f| m.group_of(f)).collect::<Vec<_>>();
        assert_eq!(of(&m), [0, 0, 2, 2, 2]);
        let back = |h: &HullMesh| of(&mesh_faces(h, Some(&m), None).unwrap());
        // Moved whole it stays one; with a triangle gone, or one the tool made without a word, it comes apart.
        let mut h = to_mesh(&m);
        h.pos.iter_mut().for_each(|p| p[2] += 1.0);
        assert_eq!(back(&h), [0, 0, 2, 2, 2]);
        let mut cut = h.clone();
        cut.tris.pop();
        assert_eq!(back(&cut), [0, 0, 2, 3]);
        let mut made = h.clone();
        made.tris[4].face = NEW_FACE;
        assert_eq!(back(&made), [0, 0, 2, 3, 4]);
        // Named anew, what is left is one face.
        let g = new_group();
        cut.tris[2..].iter_mut().for_each(|t| t.group = g);
        assert_eq!(back(&cut), [0, 0, 2, 2]);
    }
}

#[cfg(test)]
mod needle_tests {
    use super::*;

    #[test]
    fn the_middle_of_a_needle_lies_on_it() {
        // 56 ft long and 0.000003 ft high.
        let [a, b, c] = [[92.0, -464.0, 24.0], [91.5, -408.0, 22.25], [91.930003, -456.16, 23.755]];
        let p = scale(&add(&add(&a, &b), &c), 1.0 / 3.0);
        for t in [[a, b, c], [b, c, a], [c, a, b]] {
            assert!(len(&sub(&closest_on_tri(&p, &t), &p)) < 1e-9, "{:?}", closest_on_tri(&p, &t));
        }
    }
}
