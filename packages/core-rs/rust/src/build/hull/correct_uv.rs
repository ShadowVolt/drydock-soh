// SPDX-License-Identifier: MIT
//! Correct UVs for a move of some points (moveElements with uv: 'correct'): each moved corner takes the UV and trailer
//! the old surface had where the point lands, so the texture stays where it was and the points slide over it. Nothing
//! here is ported from the game. Units are feet.
//!
//! The idea is Blender's Correct Face Attributes (the transform option once called Correct UVs, with its Keep Connected
//! sub-option): a moved vertex finds where it lands on the original faces round it and reads the UV there by
//! barycentric interpolation, per UV island. The pitfalls it guards against, and how:
//! - A point on a UV seam has corners in two or more islands. Each corner reads only from its own island's faces: the
//!   old mesh is split along every edge whose two sides' UVs differ, so a seam is an open edge of the surface read.
//! - A fan round a point on a curved hull isn't flat. The landing place is found on the surface by walking it
//!   (surface_walk.rs walk, the straightest path) along the move's part across the surface; the move's part along the
//!   surface's normal changes no UV.
//! - Corners of one point in different islands are never averaged into one UV.
//! - A point slid past its fan walks on into the next faces of its island, never extrapolating past the fan.
//! - A point that leaves its island's surface keeps its UVs, and the caller says so.
//! - A face moved whole must not read in part: if some of its corners read the old surface and the rest keep their UVs
//!   (a face that is its own island, or one moved past its island's edge), its UVs pinch, down to a line or a point.
//!   So the corners of a face moved whole read together or all keep their UVs. Only the faces holding a corner that
//!   can't read keep theirs (and so the points they hold); the rest of a patch moved with them reads, as Blender decides
//!   per vertex (review I5's ruling).
//! - A walk that ends where it meets an open edge (a slide by exactly the loop spacing, as snapping does, ends on the
//!   next ring's corner, a rounding short of it) has landed on the island's boundary, not left it.
//! - A corner on its island's boundary (a seam or the rim) whose landing is within the walk's tolerance (SNAP_FT) of the
//!   boundary reads its UV along the boundary edge by the edge's parameter, so the two sides of a seam keep meeting.
//! - Corners of a face moved whole must split the move the same way: read along each corner's own fan normal, a move
//!   mostly along the normal of a face on a curved hull leaves each corner a small slide toward the face's middle, and
//!   the face's UVs close in on one spot. So they share the normal of what moved whole.

// `!(a > b)` is as the original has it: true for a NaN.
#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::needless_range_loop)]

use crate::build::hull::kernel::{Corner, EdgeUses, HullMesh, MeshTri, NO_GROUP, SNAP_FT, closest_on_tri, edge_uses, to_mesh};
use crate::build::hull::regions::held_corner;
use crate::build::hull::slice::SurfacePoint;
use crate::build::hull::surface_walk::{Around as WalkAround, WalkResult, WalkResultStopped, key_of, point_at, walk_on};
use crate::format::errors::SohError;
use crate::geometry::normals::{SMOOTH_CREASE_DEG, Welder};
use crate::geometry::rasterise::FUZZ;
use crate::js::jsmath::{atan2, cos, hypot2};
use crate::js::jsnum::{js_max, js_min};
use crate::js::map::JsMap;
use crate::mesh::{Columns, Mesh};
use crate::planned::Makers;
use crate::vec3::{Moved, Vec2, Vec3, cross, distance, dot, length as len, scale, sub, unit_recip as unit};
use std::cell::OnceCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

#[derive(Clone)]
pub struct CorrectUVsResult {
    pub faces: Arc<Mesh>,
    pub off_surface: f64,
    pub creased: f64,
}

/// Two UVs this close on both axes are one (the corners share a UV island there)..
const SAME_UV: f64 = 1e-6;
/// How many times a walk along an open edge may set off again from a corner it reached. A choice: a slide along a rim
/// crosses one corner per edge..
const RESTARTS: usize = 16;
/// A piece moved whole shares one normal only when its normals, summed by area, keep at least this share of their summed
/// lengths (close to flat); otherwise each corner splits the move with its own fan's normal.
/// (A choice.)
const FLAT_PIECE: f64 = 0.9;

fn same_uv(a: &Vec2, b: &Vec2) -> bool {
    (a[0] - b[0]).abs() <= SAME_UV && (a[1] - b[1]).abs() <= SAME_UV
}

/// Sets of numbers joined, each known by its lowest.
struct Joined(Vec<u32>);

impl Joined {
    fn new(n: usize) -> Self {
        Joined((0..n as u32).collect())
    }

    fn root(&mut self, mut x: u32) -> u32 {
        while self.0[x as usize] != x {
            self.0[x as usize] = self.0[self.0[x as usize] as usize];
            x = self.0[x as usize];
        }
        x
    }

    fn join(&mut self, a: u32, b: u32) {
        let (a, b) = (self.root(a), self.root(b));
        self.0[a.max(b) as usize] = a.min(b);
    }
}

/// Which corner of a stored triangle `v` is (every caller has it from that triangle).
fn slot(t: &[u32; 3], v: u32) -> u32 {
    t.iter().position(|x| *x == v).unwrap_or(0) as u32
}

/// A triangle's points, each once.
fn points_of(t: &[u32; 3]) -> impl Iterator<Item = u32> + '_ {
    (0..3).filter(|k| !t[..*k].contains(&t[*k])).map(|k| t[k])
}

/// The mesh `m` split into its UV islands: a copy whose triangles are the same (same corners, attributes and order) but
/// whose corners are one point only where they are joined across an edge with the same UV at both ends on both sides. So a
/// seam (an edge whose sides' UVs differ) is an open edge of the copy, and a walk on it stays in one island. The copy's
/// points stand where `m`'s do.
fn islands(m: &HullMesh) -> HullMesh {
    let mut joined = Joined::new(3 * m.tris.len());
    for (&(a, b), ts) in edge_uses(m).iter() {
        for (i, &ti) in ts.iter().enumerate() {
            for &tj in &ts[i + 1..] {
                let (s, t) = (&m.tris[ti as usize], &m.tris[tj as usize]);
                let (sa, sb, ta, tb) = (slot(&s.v, a), slot(&s.v, b), slot(&t.v, a), slot(&t.v, b));
                if !same_uv(&s.c[sa as usize].uv, &t.c[ta as usize].uv) || !same_uv(&s.c[sb as usize].uv, &t.c[tb as usize].uv) {
                    continue;
                }
                joined.join(3 * ti + sa, 3 * tj + ta);
                joined.join(3 * ti + sb, 3 * tj + tb);
            }
        }
    }
    // A corner joins the other corners of its point in the same triangle too (a triangle with two corners on one point).
    for (i, t) in m.tris.iter().enumerate() {
        for k in 0..3 {
            for l in k + 1..3 {
                if t.v[k] == t.v[l] {
                    joined.join((3 * i + k) as u32, (3 * i + l) as u32);
                }
            }
        }
    }
    let mut id_of: Vec<Option<u32>> = vec![None; 3 * m.tris.len()];
    let mut pos: Vec<Vec3> = vec![];
    let tris = m
        .tris
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let v = [0, 1, 2].map(|k| {
                *id_of[joined.root((3 * i + k) as u32) as usize].get_or_insert_with(|| {
                    pos.push(m.pos[t.v[k] as usize]);
                    pos.len() as u32 - 1
                })
            });
            MeshTri { v, ..t.clone() }
        })
        .collect();
    HullMesh { pos, tris }
}

/// Triangle i of `m` as its three corner positions.
fn tri3(m: &HullMesh, i: u32) -> [Vec3; 3] {
    m.tris[i as usize].v.map(|v| m.pos[v as usize])
}

/// A stored triangle's normal by its winding, twice its area long.
fn wound(t: &[Vec3; 3]) -> Vec3 {
    cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]))
}

/// The angle at corner k of a triangle, in radians.
fn corner_angle(t: &[Vec3; 3], k: usize) -> f64 {
    let u = sub(&t[(k + 1) % 3], &t[k]);
    let v = sub(&t[(k + 2) % 3], &t[k]);
    atan2(len(&cross(&u, &v)), dot(&u, &v))
}

/// One island's corners at a moved point: its triangles there (indices into the split mesh), the corner's UV, and the
/// surface's normal there.
struct Group {
    tris: Vec<u32>,
    uv: Vec2,
    normal: Vec3,
}

/// The split mesh round its triangles: each point's triangles, each triangle's island, and the points at a position.
struct Around {
    at: Vec<Vec<u32>>,
    /// Each edge's triangles in the split mesh: an edge with one is open (a seam or the rim).
    edges: EdgeUses,
    island: Vec<u32>,
    by_pos: Vec<Vec<u32>>,
    places: Welder,
}

impl Around {
    fn of(s: &HullMesh) -> Around {
        let mut at: Vec<Vec<u32>> = vec![vec![]; s.pos.len()];
        for (i, t) in s.tris.iter().enumerate() {
            for v in points_of(&t.v) {
                at[v as usize].push(i as u32);
            }
        }
        // Triangles joined across an edge they share in the split mesh are one island.
        let edges = edge_uses(s);
        let mut joined = Joined::new(s.tris.len());
        for ts in edges.values() {
            for &t in &ts[1..] {
                joined.join(ts[0], t);
            }
        }
        let island = (0..s.tris.len() as u32).map(|i| joined.root(i)).collect();
        let mut places = Welder::new();
        let mut by_pos: Vec<Vec<u32>> = vec![];
        for (v, p) in s.pos.iter().enumerate() {
            let id = places.id(p) as usize;
            if id == by_pos.len() {
                by_pos.push(vec![]);
            }
            by_pos[id].push(v as u32);
        }
        Around { at, edges, island, by_pos, places }
    }

    fn points_at(&mut self, p: &Vec3) -> &[u32] {
        let id = self.places.id(p) as usize;
        self.by_pos.get(id).map_or(&[], |l| l)
    }

    /// Point v's first triangle in island `own`.
    fn first_in(&self, v: u32, own: u32) -> Option<u32> {
        self.at[v as usize].iter().copied().find(|x| self.island[*x as usize] == own)
    }

    /// Triangle i, then those sharing a corner with it.
    fn near(&self, s: &HullMesh, i: u32) -> Vec<u32> {
        let mut out = vec![i];
        let mut seen: HashSet<u32> = HashSet::from([i]);
        for v in s.tris[i as usize].v {
            out.extend(self.at[v as usize].iter().filter(|j| seen.insert(**j)));
        }
        out
    }

    /// The open edges of the split mesh from point `v` (each used by one triangle there), as unit directions: a seam or the
    /// part's rim.
    fn open_edges_from(&self, s: &HullMesh, v: u32) -> Vec<Vec3> {
        let mut uses: JsMap<u32, u32> = JsMap::new();
        for ti in &self.at[v as usize] {
            for o in points_of(&s.tris[*ti as usize].v) {
                if o != v {
                    *uses.get_or_set(o, || 0) += 1;
                }
            }
        }
        let mut out = vec![];
        for (&o, &n) in uses.iter() {
            let e = sub(&s.pos[o as usize], &s.pos[v as usize]);
            if n == 1 && len(&e) > 0.0 {
                out.push(unit(&e));
            }
        }
        out
    }

    /// A triangle of island `own` with `p` on it (within FUZZ): one at a point there first, else any.
    fn on_island(&mut self, s: &HullMesh, own: u32, p: &Vec3) -> Option<u32> {
        for v in self.points_at(p).to_vec() {
            let ti = self.first_in(v, own);
            if ti.is_some() {
                return ti;
            }
        }
        let mut best = None;
        let mut best_off = FUZZ;
        for ti in 0..s.tris.len() as u32 {
            if self.island[ti as usize] != own {
                continue;
            }
            let off = distance(p, &closest_on_tri(p, &tri3(s, ti)));
            if off <= best_off {
                best = Some(ti);
                best_off = off;
            }
        }
        best
    }

    /// `c` read along the nearest open edge of `tris` (all in one island) within SNAP_FT of it: its place taken onto the edge,
    /// and its UV the edge's ends' UVs mixed by the edge's parameter there (rounded to a stored float), its trailer kept.
    /// None when no open edge is that near.
    fn on_boundary(&self, s: &HullMesh, tris: &[u32], c: &Corner) -> Option<Corner> {
        let island = self.island[tris[0] as usize];
        let mut best: Option<(Vec3, Vec2, f64)> = None;
        for &ti in tris {
            if self.island[ti as usize] != island {
                continue;
            }
            let t = &s.tris[ti as usize];
            for k in 0..3 {
                let (a, b) = (t.v[k], t.v[(k + 1) % 3]);
                if a == b || self.edges.get(&key_of(a, b)).map_or(0, Vec::len) != 1 {
                    continue;
                }
                let (pa, pb) = (&s.pos[a as usize], &s.pos[b as usize]);
                let e = sub(pb, pa);
                let ll = dot(&e, &e);
                if !(ll > 0.0) {
                    continue;
                }
                let r = js_max(0.0, js_min(1.0, dot(&sub(&c.pos, pa), &e) / ll));
                let q = [pa[0] + e[0] * r, pa[1] + e[1] * r, pa[2] + e[2] * r];
                let off = distance(&c.pos, &q);
                if !(off <= SNAP_FT) || best.is_some_and(|b| off >= b.2) {
                    continue;
                }
                let (ua, ub) = (t.c[k].uv, t.c[(k + 1) % 3].uv);
                best = Some((q, [0, 1].map(|x: usize| f64::from((ua[x] + (ub[x] - ua[x]) * r) as f32)), off));
            }
        }
        best.map(|(pos, uv, _)| Corner { pos, uv, ..c.clone() })
    }
}

/// What a group reads where it lands.
#[derive(Clone)]
enum Landing {
    /// The corner there.
    Read(Corner),
    /// The move's part across the surface is under FUZZ: the point stays where it was on the surface.
    Stay,
    /// The walk there meets an edge bending more than SMOOTH_CREASE_DEG, which it doesn't cross.
    Crease,
    /// The landing place is off the island's surface any other way.
    Off,
}

/// A surface point at corner k of triangle `tri`.
fn at_corner(tri: u32, k: u32) -> SurfacePoint {
    let mut w = [0.0; 3];
    w[k as usize] = 1.0;
    SurfacePoint { tri, w }
}

/// The split mesh with what is asked of it, made on first need.
struct Split {
    s: HullMesh,
    walks: OnceCell<WalkAround>,
    topo: Option<Around>,
}

impl Split {
    /// What a group's corners read where they land. `to`'s part along the island's normal at the point doesn't count.
    fn landing(&mut self, g: &Group, at: u32, from: &Vec3, to: &Vec3) -> Result<Landing, SohError> {
        let s = &self.s;
        let d = sub(to, from);
        let along = sub(&d, &scale(&g.normal, dot(&d, &g.normal)));
        let dist = len(&along);
        if !(dist > FUZZ) {
            return Ok(Landing::Stay);
        }
        let around = self.topo.get_or_insert_with(|| Around::of(s));
        let walks = self.walks.get_or_init(|| WalkAround::of(s));
        let first = g.tris[0];
        let own = around.island[first as usize];
        // The triangle and corner it sets off from, and that corner's point.
        let mut start = (first, slot(&s.tris[first as usize].v, at));
        let mut start_pt = at;
        let mut left = dist;
        let mut dir = along;
        let mut slid = false;
        let mut end: Option<u32> = None;
        for _ in 0..=RESTARTS {
            let from = at_corner(start.0, start.1);
            let (stopped, place) = match walk_on(s, walks, &from, &dir, left)? {
                WalkResult::WalkEnd { at, .. } => {
                    end = Some(at.tri);
                    break;
                }
                WalkResult::WalkStop { stopped, where_ } => (stopped, where_),
            };
            // A walk along an open edge stops at each corner on it: it sets off again from that corner, in the same island,
            // while it gets on. Any other stop (a crease, a triangle too thin to cross) leaves the surface.
            match stopped {
                WalkResultStopped::Crease => return Ok(Landing::Crease),
                WalkResultStopped::Degenerate => return Ok(Landing::Off),
                WalkResultStopped::OpenEdge => {}
            }
            let gone = distance(&place, &point_at(s, &from)?);
            if !(gone > FUZZ) {
                // Stopped where it set off: the way on points out past an open edge there. It goes on along the open edge
                // nearest that way, as far as the move runs along it (a point on the rim slid along a rim that bends keeps to
                // it); the part of the move out past the edge is judged at the end, against SNAP_FT. Once per corner.
                if slid {
                    return Ok(Landing::Off);
                }
                let u = unit(&dir);
                let mut e: Option<Vec3> = None;
                for x in around.open_edges_from(s, start_pt) {
                    if dot(&x, &u) > e.map_or(0.0, |e| dot(&e, &u)) {
                        e = Some(x);
                    }
                }
                let Some(e) = e else { return Ok(Landing::Off) };
                left *= dot(&e, &u);
                dir = e;
                slid = true;
                continue;
            }
            if !(left - gone > FUZZ) {
                // The walk ran out where it met the open edge (a slide by exactly the loop spacing ends on the next ring's
                // corner, a rounding short of it): it landed on the island's boundary there, not past it.
                end = around.on_island(s, own, &place);
                if end.is_none() {
                    return Ok(Landing::Off);
                }
                break;
            }
            // Of the island's points there, the one whose UV is nearest the point it set off from: where an island wraps
            // round to meet itself at a seam, two of its points lie there, and the walk goes on along its own side.
            let uv_of = |p: (u32, u32)| s.tris[p.0 as usize].c[p.1 as usize].uv;
            let was = uv_of(start);
            let mut next: Option<(u32, u32)> = None;
            let mut next_gap = f64::INFINITY;
            for v in around.points_at(&place).to_vec() {
                let Some(ti) = around.first_in(v, own) else { continue };
                let c = (ti, slot(&s.tris[ti as usize].v, v));
                let uv = uv_of(c);
                let gap = hypot2(uv[0] - was[0], uv[1] - was[1]);
                if gap < next_gap {
                    next = Some(c);
                    next_gap = gap;
                }
            }
            let Some(next) = next else { return Ok(Landing::Off) };
            left -= gone;
            start = next;
            start_pt = s.tris[next.0 as usize].v[next.1 as usize];
            slid = false;
        }
        let Some(end) = end else { return Ok(Landing::Off) };
        // The triangle the walk ended in, then those sharing a corner with it in the island: the one `to`, taken along the
        // normal onto its plane, lies in or nearest to, if within SNAP_FT of it.
        let near = around.near(s, end);
        let mut best: Option<Corner> = None;
        let mut best_off = f64::INFINITY;
        for &ti in &near {
            if around.island[ti as usize] != around.island[end as usize] {
                continue;
            }
            let t = tri3(s, ti);
            if !(len(&wound(&t)) > 0.0) {
                continue;
            }
            let c = held_corner(s, ti, to, &g.normal);
            let off = distance(&c.pos, &closest_on_tri(&c.pos, &t));
            if off < best_off {
                best = Some(c);
                best_off = off;
            }
            if off == 0.0 {
                break;
            }
        }
        let Some(best) = best.filter(|_| best_off <= SNAP_FT) else { return Ok(Landing::Off) };
        // A corner that set off on its island's boundary and lands within SNAP_FT of it reads along the boundary edge.
        if !around.open_edges_from(s, at).is_empty() {
            return Ok(Landing::Read(around.on_boundary(s, &near, &best).unwrap_or(best)));
        }
        Ok(Landing::Read(best))
    }
}

/// The root of a piece's point, which is put in when it is new.
fn piece_of(piece: &mut HashMap<u32, u32>, x: u32) -> u32 {
    let mut r = x;
    while let Some(&n) = piece.get(&r).filter(|n| **n != r) {
        r = n;
    }
    piece.insert(x, r);
    r
}

/// A group at a moved point: its split-mesh point, its old UV and what it reads (None: kept).
struct Read {
    id: u32,
    uv: Vec2,
    got: Landing,
}

/// What a moved point's corners become: where it is now, the corners of the point it was merged into, and its groups.
struct Reads {
    to: Vec3,
    kept: Option<Vec<Corner>>,
    groups: Vec<Read>,
}

/// `after` with the UV (and trailer) of every corner at a moved point read from `before` where it lands, island by
/// island; returns the faces, how many points left the surface, and how many met a sharp edge (both keep their UVs).
///
/// `moved` gives each moved point where it was in `before` (`from`) and where it is in `after` (`to`). For each, its
/// corners in `before` are grouped by UV island: corners whose UVs agree within 1e-6 and whose faces meet across an
/// edge of the point's fan where both sides' UVs agree. Each group reads only from its own island: its part of the fan,
/// then the island's faces beyond, reached by walking the old surface (surface_walk.rs walk) along the move's part
/// across the surface (the group's normal is its fan's angle-weighted average, taking in the point's triangles in other
/// islands that meet it smoothly, so a seam doesn't tilt it; or its piece's normal, below). Where the island wraps round to
/// meet itself at a seam, a walk that sets off again from a corner goes on from the point on its own side (nearest in UV). A walk that meets an open edge (the rim,
/// or a seam) at a corner sets off again from there; one that can't set off at all, its way pointing out past an open
/// edge, goes on along that edge as far as the move runs along it, so a point slid along a rim that bends keeps to the
/// rim, and the part of the move out past the edge is judged at the end. The landing place is `to` taken along
/// that normal onto the triangle the walk ends in (or one sharing a corner with it); the corner's new UV and trailer are
/// read there with held_corner (fieldCorner and bary_corner inside), as rebuild_region reads them. Its position and normal
/// stay as `after` has them (the caller relights). A group whose landing place is off its island's surface (past an
/// open edge or a seam, or more than SNAP_FT from the surface) keeps its UVs, and its point is counted in `off_surface`.
/// A group whose walk meets a crease (an edge bending more than SMOOTH_CREASE_DEG) keeps its UVs too: within one UV
/// island across a sharp edge, the fan's mean normal fits neither face, and reading on past it would be a guess. Its
/// point is counted in `creased` instead, unless another of its groups left the surface. A move whose part across the surface is under FUZZ changes no UV.
///
/// A triangle whose three points all move goes as one piece: the groups its corners join, island by island (and on
/// through the next such triangle). Every group of a piece close to flat (FLAT_PIECE) splits the move with the piece's
/// normal (its triangles' area-weighted normal in `before`), so its corners slide the same way across the surface; a
/// piece whose faces turn further apart, such as a ring of faces round a hull, leaves each group its own normal. A group
/// that can't read (left the surface, or met a crease) keeps the UVs of every face moved whole that holds it, and so
/// the groups of those faces keep theirs: such a face keeps its UVs whole rather than reading some corners and keeping
/// others, and the rest of the piece reads. Only the points with a group that itself couldn't read are counted; those
/// kept because a face holding them was are not. Merged points neither stop a piece reading nor are stopped by one.
///
/// A moved point whose `to` is an unmoved point of `before` (merged into it) takes that point's UVs: each of its
/// corners takes the UV and trailer of the kept point's corner nearest in UV to what it read (or had); the kept point's
/// own corners are told apart by their UVs, which are the kept point's, and left alone. Corners at unmoved points are
/// never changed, and every face with no changed corner is returned as the same object; a changed face keeps its
/// attribute bytes as the same array, and its new trailers are their own bytes.
pub fn correct_uvs(before: &Arc<Mesh>, after: &Arc<Mesh>, moved: &[Moved]) -> Result<CorrectUVsResult, SohError> {
    if moved.is_empty() {
        return Ok(CorrectUVsResult { faces: after.clone(), off_surface: 0.0, creased: 0.0 });
    }
    let m = to_mesh(before);
    // The welded points of `m`, to find the one within FUZZ of a place. A place welds to an existing point or is added past
    // the end, where it is no point of the mesh.
    let mut points_of_m = Welder::new();
    for p in &m.pos {
        points_of_m.id(p);
    }
    let mut find = |p: &Vec3| -> Option<u32> { Some(points_of_m.id(p)).filter(|id| (*id as usize) < m.pos.len()) };
    let mut split = Split { s: islands(&m), walks: OnceCell::new(), topo: None };
    // Each point's triangles in `m`, for the moved points' fans.
    let points: Vec<Option<u32>> = moved.iter().map(|mv| find(&mv.from)).collect();
    let mut fan_of: HashMap<u32, Vec<u32>> = points.iter().flatten().map(|p| (*p, vec![])).collect();
    for (i, t) in m.tris.iter().enumerate() {
        for v in points_of(&t.v) {
            if let Some(l) = fan_of.get_mut(&v) {
                l.push(i as u32);
            }
        }
    }

    // The pieces: groups (split-mesh points) joined by triangles whose three points all move, so each piece lies in one
    // island and moves as one. Each piece's normal is its triangles' area-weighted normal in `before`.
    let mut piece: HashMap<u32, u32> = HashMap::new();
    let whole: Vec<u32> = (0..m.tris.len() as u32).filter(|ti| m.tris[*ti as usize].v.iter().all(|v| fan_of.contains_key(v))).collect();
    for &ti in &whole {
        let [a, b, c] = split.s.tris[ti as usize].v.map(|v| piece_of(&mut piece, v));
        for o in [b, c] {
            if o != a {
                piece.insert(o, a);
            }
        }
    }
    // A piece's normal, summed over its triangles (each twice its area), and those areas summed: their ratio is 1 for a flat
    // piece and falls as its faces turn apart, to 0 for a ring around a tube.
    let mut piece_sum: HashMap<u32, (Vec3, f64)> = HashMap::new();
    for &ti in &whole {
        let k = piece_of(&mut piece, split.s.tris[ti as usize].v[0]);
        let n = wound(&tri3(&m, ti));
        let (sum, area) = piece_sum.entry(k).or_insert(([0.0; 3], 0.0));
        *sum = [sum[0] + n[0], sum[1] + n[1], sum[2] + n[2]];
        *area += len(&n);
    }
    // Only a piece close to flat shares one normal; any other piece's corners keep their own fans'.
    piece_sum.retain(|_, (n, area)| *area > 0.0 && len(n) >= FLAT_PIECE * *area);

    // The cosine of SMOOTH_CREASE_DEG: two triangles at a point whose normals are further apart meet at a crease.
    let cos_crease = cos((SMOOTH_CREASE_DEG * std::f64::consts::PI) / 180.0);
    let mut reads: Vec<Reads> = vec![];
    for (mv, p) in moved.iter().zip(&points) {
        let Some(p) = *p else { continue };
        struct Fan {
            ti: u32,
            n: Option<Vec3>,
            angle: f64,
        }
        let mut fan: Vec<Fan> = vec![];
        // The point's corners in `before`, by island (a split-mesh point each), with the island's normal there.
        let mut by_island: JsMap<u32, Group> = JsMap::new();
        for &ti in &fan_of[&p] {
            let t = &m.tris[ti as usize];
            let ps = tri3(&m, ti);
            let n = wound(&ps);
            let l = len(&n);
            for k in 0..3 {
                if t.v[k] != p {
                    continue;
                }
                let g = by_island.get_or_set(split.s.tris[ti as usize].v[k], || Group { tris: vec![], uv: t.c[k].uv, normal: [0.0; 3] });
                if !g.tris.contains(&ti) {
                    g.tris.push(ti);
                }
                if l > 0.0 {
                    let angle = corner_angle(&ps, k);
                    g.normal = [g.normal[0] + (n[0] / l) * angle, g.normal[1] + (n[1] / l) * angle, g.normal[2] + (n[2] / l) * angle];
                }
            }
            fan.push(Fan { ti, n: (l > 0.0).then(|| scale(&n, 1.0 / l)), angle: corner_angle(&ps, slot(&t.v, p) as usize) });
        }
        // Merged into an unmoved point of `before`: that point's corners.
        let kept = find(&mv.to).filter(|q| *q != p && !fan_of.contains_key(q)).map(|q| m.tris.iter().flat_map(|t| (0..3).filter(|k| t.v[*k] == q).map(|k| t.c[k].clone())).collect());
        // A group's normal takes in the point's other triangles that meet its own smoothly, whatever their island, so a corner
        // on a seam splits the move as the surface there does rather than as its own side of the seam leans; the triangles
        // across a crease stay out.
        let mut groups = vec![];
        for (&id, g) in by_island.iter_mut() {
            if len(&g.normal) > 0.0 {
                let own = unit(&g.normal);
                for f in &fan {
                    if let Some(n) = f.n.filter(|n| !g.tris.contains(&f.ti) && dot(n, &own) >= cos_crease) {
                        g.normal = [g.normal[0] + n[0] * f.angle, g.normal[1] + n[1] * f.angle, g.normal[2] + n[2] * f.angle];
                    }
                }
            }
            // A corner of a piece close to flat splits the move with the piece's normal, so the piece's corners walk the same
            // way and don't close in on each other on a curved surface; any other corner with its own fan's.
            if piece.contains_key(&id) {
                if let Some((n, _)) = piece_sum.get(&piece_of(&mut piece, id)) {
                    g.normal = *n;
                }
            }
            let got = if len(&g.normal) > 0.0 {
                g.normal = unit(&g.normal);
                split.landing(g, id, &mv.from, &mv.to)?
            } else {
                Landing::Off
            };
            groups.push(Read { id, uv: g.uv, got });
        }
        reads.push(Reads { to: mv.to, kept, groups });
    }

    // A group that can't read (left the surface, or met a crease) keeps the UVs of every face moved whole that holds it (all
    // of the face's triangles moved whole, island by island), so no such face reads in part; the rest of its piece reads.
    // Only the groups that themselves couldn't read are counted.
    let failing: HashSet<u32> = reads
        .iter()
        .filter(|r| r.kept.is_none())
        .flat_map(|r| &r.groups)
        .filter(|g| matches!(g.got, Landing::Off | Landing::Crease) && piece.contains_key(&g.id))
        .map(|g| g.id)
        .collect();
    let mut blocked: HashSet<u32> = HashSet::new();
    if !failing.is_empty() {
        let v_of = |ti: u32| split.s.tris[ti as usize].v;
        // By the face the user has: a joined one is named by its lowest stored face, which no loose one has.
        let face_of = |ti: u32| {
            let t = &m.tris[ti as usize];
            if t.group == NO_GROUP { t.face } else { t.group }
        };
        let faces: HashSet<u32> = whole.iter().filter(|ti| v_of(**ti).iter().any(|v| failing.contains(v))).map(|ti| face_of(*ti)).collect();
        blocked = whole.iter().filter(|ti| faces.contains(&face_of(**ti))).flat_map(|ti| v_of(*ti)).collect();
    }

    let mut off_surface = 0.0;
    let mut creased = 0.0;
    for r in &mut reads {
        // A point kept for a crease alone is counted apart, so the note can say why.
        if r.kept.is_none() {
            if r.groups.iter().any(|g| matches!(g.got, Landing::Off)) {
                off_surface += 1.0;
            } else if r.groups.iter().any(|g| matches!(g.got, Landing::Crease)) {
                creased += 1.0;
            }
        }
        for g in &mut r.groups {
            if r.kept.is_none() && piece.contains_key(&g.id) && blocked.contains(&g.id) && matches!(g.got, Landing::Read(_)) {
                g.got = Landing::Stay;
            }
        }
    }

    // The moved points where they are in `after`, by welded position; several moves may land on one.
    let mut w = Welder::new();
    let mut by_to: Vec<Vec<usize>> = vec![];
    for (i, r) in reads.iter().enumerate() {
        let id = w.id(&r.to) as usize;
        if id == by_to.len() {
            by_to.push(vec![]);
        }
        by_to[id].push(i);
    }
    // The corner a corner at `pos` with this UV becomes, or None to leave it.
    let mut corrected = |pos: &Vec3, uv: &Vec2| -> Option<&Corner> {
        let id = w.id(pos) as usize;
        for ri in by_to.get(id)? {
            let r = &reads[*ri];
            // The kept point's own corners carry its UVs.
            if r.kept.iter().flatten().any(|c| same_uv(&c.uv, uv)) {
                return None;
            }
            let Some(g) = r.groups.iter().find(|x| same_uv(&x.uv, uv)) else { continue };
            let to = if let Landing::Read(c) = &g.got { Some(c) } else { None };
            if let Some((first, rest)) = r.kept.as_ref().and_then(|k| k.split_first()) {
                let near = to.map_or(uv, |c| &c.uv);
                let gap = |c: &Corner| hypot2(c.uv[0] - near[0], c.uv[1] - near[1]);
                return Some(rest.iter().fold(first, |b, c| if gap(c) < gap(b) { c } else { b }));
            }
            return to;
        }
        None
    };

    let mut uvs: Vec<(u32, Vec2)> = vec![];
    let mut trailers: Vec<(u32, &[u8])> = vec![];
    let mut changed: BTreeSet<u32> = BTreeSet::new();
    let pos = after.shape.pos.view();
    for f in 0..after.faces() {
        for c in after.corners(f) {
            let uv = after.uv.at(c);
            let Some(n) = corrected(pos.at(c), &uv) else { continue };
            if n.uv == uv && n.extra == after.trailer(c) {
                continue;
            }
            changed.insert(f);
            uvs.push((c, n.uv));
            trailers.push((c, &n.extra));
        }
    }
    let mut cols = Columns::of(after);
    if !changed.is_empty() {
        cols.uv = after.uv.set(uvs);
        cols.set_trailers(trailers);
        cols.set_hints(changed.into_iter().map(|f| (f, None)));
    }
    Ok(CorrectUVsResult { faces: cols.finish(Some(after)), off_surface, creased })
}
