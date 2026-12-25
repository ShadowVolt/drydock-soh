// SPDX-License-Identifier: MIT
//! The ship's edges as a mask reads them (shape_mask.rs): where the surface turns, outward or into a corner, by how much,
//! and which way the surface runs on from there on each side.
//!
//! They are found on the ship, in feet, and never on the sheet: texture tools that read a curvature picture blur it across
//! the sheet, so an edge ends at a UV seam or shows twice there. A distance to an edge has no seams.
//!
//! An edge is of the ship and not of a part. Every part's edges are taken in stretches, and round each stretch stand all the
//! faces that end on it or run under it, the part's own and those of parts that lie on it. Two faces of two parts that lie
//! against one another go: nothing is seen between them. What is left stands round the edge in turn, and each opening
//! between one face and the next is a turn of the surface: over half a circle of air is an outer edge, under it a corner.
//! So a box on a floor has a corner at its foot and no edge there, and two boxes side by side have no edge between their
//! level tops. Parts that run into one another have no edge where they cross, as none is stored there.
//!
//! Left out: edges inside one face (build/hull/FACES.md), those of panel lines, which count as their hull, and an edge with
//! air all round it and one face, as nothing turns there.

use crate::build::hull::faces::faces_of;
use crate::build::hull::kernel::{Tri, TriGrid};
use crate::build::hull::welded_view::with_view;
use crate::checks::diagnostics_shape::invisible;
use crate::checks::report::box_of_faces;
use crate::companion::{Companion, MeshRef, SurfaceEntry};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::{PartBody, PartId};
use crate::geometry::coplanar::drawn_meshes;
use crate::geometry::obstruction::live;
use crate::geometry::rasterise::{tri_collapsed, tri_normal};
use crate::mesh::Mesh;
use crate::rev::Rev;
use crate::vec3::{add_scaled, cross, dot, length, scale, sub, unit_across, Bounds, Vec3};
use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};

/// Adds the edits this file brings: none.
pub fn register(_: &mut crate::planned::Makers) {}

/// How near a face has to come to an edge to lie on it, in feet: the hull tools' own closeness (kernel.rs SNAP_FT).
const ON_FT: f64 = 0.01;
/// An edge that turns by less than this many degrees is no edge to any mask: a rule asks for 1 at least.
const LEAST_DEG: f64 = 1.0;
/// Two directions this near (about 2 degrees) are one.
const ONE_WAY: f64 = 0.9994;

/// One side of an edge: the way its face runs from the edge, square to it, and that face's normal.
#[derive(Clone, Copy, Debug)]
pub struct Wing {
    pub along: Vec3,
    pub n: Vec3,
}

impl Wing {
    /// Whether a face that runs `along` with the normal `n` lies on this one, facing as it does (`way` 1) or against it (-1).
    fn lies_with(&self, along: &Vec3, n: &Vec3, way: f64) -> bool {
        dot(&self.along, along) > ONE_WAY && dot(&self.n, n) * way > ONE_WAY
    }
}

/// A stretch of an edge where the surface turns.
#[derive(Clone, Debug)]
pub struct Crease {
    pub a: Vec3,
    pub b: Vec3,
    pub wings: [Wing; 2],
    /// By how much the surface turns, in degrees, from 0 (flat) to 180.
    pub turn: f64,
    pub outer: bool,
    /// The mesh whose edge it is.
    pub on: MeshRef,
    /// It is there when the ship is as it is stored: not of a door's or a gear's other state.
    pub main: bool,
}

/// A mesh of the ship, as the edges see it.
struct Piece {
    on: MeshRef,
    main: bool,
    mesh: Arc<Mesh>,
}

/// The meshes a ship shows, in part order, but its panel lines.
fn pieces(d: &Arc<Design>, entry: &Arc<SurfaceEntry>) -> Result<Vec<Piece>, SohError> {
    let c = Arc::new(Companion { surface: Some(entry.clone()), ..Companion::default() });
    let b = crate::build::belongs::belongings(d, &c)?;
    let lines: HashSet<PartId> = b.of.iter().flat_map(|x| x.lines.iter().copied()).chain(b.shared.iter().map(|s| s.part)).collect();
    let mut out = vec![];
    for (_, p) in live(d).filter(|(_, p)| !lines.contains(&p.id)) {
        let current = if let PartBody::State(s) = &p.body { Some(s.current) } else { None };
        out.extend(drawn_meshes(p, false).into_iter().map(|(state, m)| Piece { on: MeshRef { part: p.id, state }, main: state.is_none() || state == current, mesh: m.clone() }));
    }
    Ok(out)
}

/// A mesh's own edges that a turn of the surface could be at: not inside a face, not flat.
type OwnEdges = Arc<Vec<[Vec3; 2]>>;

fn own_edges(m: &Arc<Mesh>) -> OwnEdges {
    with_view(m, |v| {
        let of_tri = &faces_of(v).of_tri;
        let normal = |t: u32| {
            let v3 = v.m.tris[t as usize].v.map(|p| v.m.pos[p as usize]);
            (!tri_collapsed(&v3)).then(|| tri_normal(&v3))
        };
        let turns = |users: &[u32]| match users {
            [a, b] => of_tri[*a as usize] != of_tri[*b as usize] && normal(*a).zip(normal(*b)).is_none_or(|(m, n)| dot(&m, &n) < 0.99996),
            _ => true,
        };
        Arc::new(v.uses.iter().filter(|(_, users)| turns(users)).map(|((a, b), _)| [v.m.pos[*a as usize], v.m.pos[*b as usize]]).collect())
    })
}

/// A part's edges by its mesh's number, those of the last ship asked about: an edit of one part takes only that one apart anew.
static OWN: Mutex<Vec<(Rev, OwnEdges)>> = Mutex::new(vec![]);

fn meets(a: &Bounds, b: &Bounds, by: f64) -> bool {
    (0..3).all(|k| a.min[k] - by <= b.max[k] && b.min[k] - by <= a.max[k])
}

/// What the last edges were found for, and they: the meshes that could show, and the box they were looked for in.
type Asked = (Vec<(Rev, MeshRef, bool)>, [u64; 6]);
static FOUND: Mutex<Option<(Asked, Arc<Vec<Crease>>)>> = Mutex::new(None);

/// Every stretch of edge in `within`, a box in feet, at which the ship's surface turns.
pub fn creases(d: &Arc<Design>, entry: &Arc<SurfaceEntry>, within: &Bounds) -> Result<Arc<Vec<Crease>>, SohError> {
    let mut all = pieces(d, entry)?;
    all.retain(|p| box_of_faces(&p.mesh).is_some_and(|b| meets(&b, within, ON_FT)));
    let asked: Asked = (all.iter().map(|p| (p.mesh.rev, p.on, p.main)).collect(), std::array::from_fn(|k| if k < 3 { within.min[k] } else { within.max[k - 3] }.to_bits()));
    let found = || FOUND.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, had)) = found().as_ref().filter(|(k, _)| *k == asked) {
        return Ok(had.clone());
    }
    let edges: Vec<OwnEdges> = {
        let mut held = OWN.lock().unwrap_or_else(PoisonError::into_inner);
        let now: Vec<(Rev, OwnEdges)> = all.iter().map(|p| (p.mesh.rev, held.iter().find(|(r, _)| *r == p.mesh.rev).map_or_else(|| own_edges(&p.mesh), |(_, e)| e.clone()))).collect();
        let edges = now.iter().map(|(_, e)| e.clone()).collect();
        *held = now;
        edges
    };
    let made = Arc::new(Round::new(&all, within).creases(&all, &edges));
    *found() = Some((asked, made.clone()));
    Ok(made)
}

/// All triangles a stretch of edge could have round it.
struct Round {
    tris: Vec<Tri>,
    normals: Vec<Vec3>,
    /// The place in the list of meshes of the one each is of.
    of: Vec<u32>,
    grid: TriGrid,
    within: Bounds,
}

/// A face at an edge, by the angle it stands at round it.
struct Side {
    wing: Wing,
    /// From 0 to a full circle.
    at: f64,
    /// The air is on the side the angle grows to.
    ahead: bool,
    mesh: u32,
}

/// The stretch of the line that a triangle covers, and whether it lies on each side of it.
struct Cover {
    tri: u32,
    from: f64,
    to: f64,
    sides: [bool; 2],
}

impl Round {
    fn new(all: &[Piece], within: &Bounds) -> Round {
        let (mut tris, mut normals, mut of) = (vec![], vec![], vec![]);
        let grown = |t: &Tri| (0..3).all(|k| t.iter().any(|p| p[k] <= within.max[k] + ON_FT) && t.iter().any(|p| p[k] >= within.min[k] - ON_FT));
        for (i, p) in all.iter().enumerate() {
            let m = &p.mesh;
            for f in (0..m.faces()).filter(|f| !invisible(m.attr(*f))) {
                for t in m.shape.pos.view().tris_of(m.tris(f)).map(|t| t.map(|p| *p)) {
                    if t.iter().flatten().all(|x| x.is_finite()) && grown(&t) && !tri_collapsed(&t) {
                        normals.push(tri_normal(&t));
                        tris.push(t);
                        of.push(i as u32);
                    }
                }
            }
        }
        Round { grid: TriGrid::new(&tris), tris, normals, of, within: *within }
    }

    fn creases(&self, all: &[Piece], edges: &[OwnEdges]) -> Vec<Crease> {
        let mut out = vec![];
        for (i, own) in edges.iter().enumerate() {
            let p = &all[i];
            // Beside a mesh stand its own faces, and what else of the ship is there at the same time.
            let stands = |t: u32| {
                let mesh = self.of[t as usize] as usize;
                mesh == i || all[mesh].main && all[mesh].on.part != p.on.part
            };
            for [a, b] in own.iter() {
                self.at_edge(a, b, &stands, &mut |a, b, wings, turn, outer| out.push(Crease { a, b, wings, turn, outer, on: p.on, main: p.main }));
            }
        }
        out
    }

    fn at_edge(&self, a: &Vec3, b: &Vec3, stands: &dyn Fn(u32) -> bool, put: &mut dyn FnMut(Vec3, Vec3, [Wing; 2], f64, bool)) {
        let (lo, hi): (Vec3, Vec3) = (std::array::from_fn(|k| a[k].min(b[k]) - ON_FT), std::array::from_fn(|k| a[k].max(b[k]) + ON_FT));
        let len = length(&sub(b, a));
        if !(len > ON_FT) || !meets(&Bounds { min: lo, max: hi }, &self.within, 0.0) {
            return;
        }
        let u = scale(&sub(b, a), 1.0 / len);
        let mut covers = vec![];
        for t in self.grid.near(&lo, &hi) {
            if stands(t) {
                covers.extend(self.cover(t, a, &u, len));
            }
        }
        if covers.iter().flat_map(|c| c.sides).filter(|s| *s).count() < 2 {
            return;
        }
        let mut ends = vec![0.0, len];
        ends.extend(covers.iter().flat_map(|c| [c.from, c.to]));
        ends.sort_unstable_by(f64::total_cmp);
        // Ends as near as two faces that touch may lie are one.
        ends.dedup_by(|later, kept| *later - *kept < ON_FT);
        if let Some(last) = ends.last_mut() {
            *last = len;
        }
        for w in ends.windows(2) {
            let mid = (w[0] + w[1]) / 2.0;
            let sides = self.round(covers.iter().filter(|c| c.from <= mid && mid <= c.to), &u);
            for (i, s) in sides.iter().enumerate().filter(|(_, s)| s.ahead) {
                // The next face round, or itself again when it stands alone.
                let next = &sides[(i + 1) % sides.len()];
                if next.ahead {
                    // The back of a face with one side: it bounds no air.
                    continue;
                }
                let open = (next.at - s.at).to_degrees().rem_euclid(360.0);
                // The two sides of a sheet without a thickness: all the air is round it.
                let open = if open < 0.5 { 360.0 } else { open };
                let turn = (open - 180.0).abs();
                if turn >= LEAST_DEG {
                    put(add_scaled(a, &u, w[0]), add_scaled(a, &u, w[1]), [s.wing, next.wing], turn, open > 180.0);
                }
            }
        }
    }

    /// What of the line from `a` along `u` a triangle has on it, when it lies along it at all.
    fn cover(&self, t: u32, a: &Vec3, u: &Vec3, len: f64) -> Option<Cover> {
        let (tri, n) = (&self.tris[t as usize], &self.normals[t as usize]);
        let off = dot(n, &sub(a, &tri[0]));
        if !(off.abs() <= ON_FT && (off + dot(n, u) * len).abs() <= ON_FT) {
            return None;
        }
        let across = cross(n, u);
        // Along the line and off it, a corner as near as ON_FT being on it.
        let at = tri.map(|p| {
            let q = sub(&p, a);
            let y = dot(&q, &across);
            [dot(&q, u), if y.abs() <= ON_FT { 0.0 } else { y }]
        });
        let (mut from, mut to) = (f64::INFINITY, f64::NEG_INFINITY);
        for k in 0..3 {
            let (p, q) = (at[k], at[(k + 1) % 3]);
            let x = if p[1] == 0.0 {
                p[0]
            } else if (p[1] < 0.0) != (q[1] < 0.0) && q[1] != 0.0 {
                p[0] + (q[0] - p[0]) * p[1] / (p[1] - q[1])
            } else {
                continue;
            };
            (from, to) = (from.min(x), to.max(x));
        }
        let (from, to) = (from.max(0.0), to.min(len));
        let sides = [at.iter().any(|p| p[1] > 0.0), at.iter().any(|p| p[1] < 0.0)];
        (to - from > ON_FT / 2.0 && (sides[0] || sides[1])).then_some(Cover { tri: t, from, to, sides })
    }

    /// The faces round one stretch in turn, less those that lie against one another.
    fn round<'a>(&self, covers: impl Iterator<Item = &'a Cover>, u: &Vec3) -> Vec<Side> {
        let e1 = unit_across(u);
        let e2 = cross(u, &e1);
        let mut sides: Vec<Side> = vec![];
        for c in covers {
            let n = self.normals[c.tri as usize];
            let across = cross(&n, u);
            let of = self.of[c.tri as usize];
            for along in [(c.sides[0], 1.0), (c.sides[1], -1.0)].into_iter().filter(|s| s.0).map(|s| scale(&across, s.1)) {
                if sides.iter().any(|s| s.wing.lies_with(&along, &n, 1.0)) {
                    continue;
                }
                let at = crate::js::jsmath::atan2(dot(&along, &e2), dot(&along, &e1)).rem_euclid(std::f64::consts::TAU);
                sides.push(Side { wing: Wing { along, n }, at, ahead: dot(&n, &cross(u, &along)) > 0.0, mesh: of });
            }
        }
        // Faces of two parts that lie against one another; the two sides of a sheet are one mesh's, and stay.
        let against = |s: &Side| sides.iter().any(|o| o.mesh != s.mesh && o.wing.lies_with(&s.wing.along, &s.wing.n, -1.0));
        let hidden: Vec<bool> = sides.iter().map(against).collect();
        let mut hidden = hidden.into_iter();
        sides.retain(|_| !hidden.next().unwrap_or(false));
        // At one angle the face whose air lies behind comes first, so that two sheets back to back open away from each other.
        sides.sort_by(|a, b| if (a.at - b.at).abs() < 1e-6 { a.ahead.cmp(&b.ahead) } else { a.at.total_cmp(&b.at) });
        sides
    }
}
