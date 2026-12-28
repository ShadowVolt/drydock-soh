// SPDX-License-Identifier: MIT
//! Holes in walls, and what goes through them: any outline, at any place and angle. A plain surface is cut
//! through its record, so the wall still follows; a hull or modeled wall in its own faces, and healed only while the hole is still
//! as Drydock cut it. Where a wall can't be cut the link is made anyway, and the answer says the cut is the user's.
//!
//! **How a wall is cut.** A wall is most often a sheet: faces seen from one side. Every face the outline falls on is cut in the
//! outline's own plane, looking along its axis, on the plan's grid (plan.rs), so the pieces of neighboring faces of a curved wall
//! meet without a crack, and is put back on its own plane with its paint and texture as they lay. Only a closed solid whose two sides
//! are both in the way is cut as a solid (build/hull/boolean.rs), which lines the hole.
//!
//! Prior art: IFC keeps a wall, the opening in it and the door that fills it as three things (IfcRelVoidsElement, IfcRelFillsElement),
//! and places the opening relative to the wall it is in, so a door can go and the opening stay, the opening goes where the wall
//! goes, and the wall heals when the opening is taken away. Pitfall: healing a wall the user has changed since.

use super::cuts::whole_kept;
use super::extent::{grown, meets, part_bounds};
use super::keep::made_of;
use super::plan::{arrange, PlanArea, PlanOutline};
use super::shape::{pieces_of, straight_outline, ROUND_WALL_FT};
use super::surfaces::{piece_surfaces, Surfaces};
use crate::build::cdt::{orient, triangulate};
use crate::build::doorway::SIDE_REACH_FT;
use crate::build::hull::boolean::{boolean_under, BooleanMode, BooleanOptions, BooleanOptionsNewFaces};
use crate::build::hull::kernel::{check_closed_solid, corner_of, inside2, to_mesh, Corner as MeshCorner, HullMesh};
use crate::build::hull::lying::Diagonals;
use crate::build::hull::regions::{corners_of, field_corner, holder_of};
use crate::build::rooms::list_mesh;
use crate::build::shapes::faces_from_polygons;
use crate::companion::{Ceiling, Companion, Corner, GapReason, LinkEnd, OwnedJob, RoomLinkKind, RoomRecord, RoomSurfaces, Space, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{HULL, MESH, ROOM};
use crate::format::parts::{Part, PartId};
use crate::format::units::FEET_PER_METER;
use crate::geometry::obstruction::is_omitted;
use crate::geometry::rasterise::tri_normal;
use crate::js::jsmath::hypot2;
use crate::js::map::JsMap;
use crate::mesh::{Mesh, MeshBuilder};
use super::work::Work;
use crate::model::commands::AttrPatch;
use crate::model::edit::State;
use crate::model::mat4::{apply_point, invert_affine, multiply, Mat4};
use crate::vec3::{add_scaled, area_twice, box_of, cross, dot, length, newell, sub, unit_div_over, Vec2, Vec3};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// How far a doorway reaches into the walked space on each side.
pub const INTO_ROOM_FT: f64 = 0.3 * FEET_PER_METER;
/// How far a round opening's straight pieces lie off its curve at most: 1.5 cm.
pub const ROUND_OPENING_FT: f64 = 0.05;
/// A corner of an opening this near a wall's end goes to it, so no strip a few thousandths wide is left (build/doors.rs SNAP_FT).
const TO_EDGE_FT: f64 = 0.05;
/// A face turned further from the opening's axis than this share isn't cut (build/windows.rs FACING).
pub(super) const FACING: f64 = 0.2;
/// A point this near an outline is on it: the plan's grid, on a face as slanted as FACING lets it be.
const ON_RIM_FT: f64 = 0.004;

/// A hole: an outline in the xy plane of `at`, whose +z points into the first room.
#[derive(Clone)]
pub struct Opening {
    pub at: Mat4,
    pub outline: Vec<Corner>,
}

impl Opening {
    /// The outline in straight pieces, counterclockwise.
    pub fn straight(&self) -> Vec<Vec2> {
        let (mut p, _) = straight_outline(&self.outline, ROUND_OPENING_FT);
        if area_twice(&p) < 0.0 {
            p.reverse();
        }
        p
    }

    /// The same hole seen from the other side.
    pub fn turned(&self) -> Opening {
        let half = [-1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
        // Mirrored across y and walked the other way, so each side keeps its bulge's side.
        let n = self.outline.len();
        let outline = (0..n).map(|i| Corner { at: [-self.outline[n - 1 - i].at[0] + 0.0, self.outline[n - 1 - i].at[1]], bulge: self.outline[(2 * n - 2 - i) % n].bulge }).collect();
        Opening { at: multiply(&self.at, &half), outline }
    }

    /// In another frame: `m` takes this one's to it.
    pub fn moved(&self, m: &Mat4) -> Opening {
        Opening { at: multiply(m, &self.at), outline: self.outline.clone() }
    }

    pub fn middle(&self) -> Vec3 {
        let p = middle2(&self.straight());
        apply_point(&self.at, &[p[0], p[1], 0.0])
    }
}

/// The middle of the box round some points.
pub(super) fn middle2(p: &[Vec2]) -> Vec2 {
    let [lo, hi] = box2(p);
    [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0]
}

pub(super) fn box2(p: &[Vec2]) -> [Vec2; 2] {
    let fold = |from: f64, f: fn(f64, f64) -> f64| [0, 1].map(|k| p.iter().fold(from, |m, q| f(m, q[k])));
    [fold(f64::INFINITY, f64::min), fold(f64::NEG_INFINITY, f64::max)]
}

/// How wide an outline is along x, and how high along y.
pub fn size_of(outline: &[Corner]) -> Vec2 {
    let [lo, hi] = box2(&straight_outline(outline, ROUND_OPENING_FT).0);
    [hi[0] - lo[0], hi[1] - lo[1]]
}

/// A rectangle standing on y = 0, its middle over the origin.
pub fn upright(width: f64, height: f64) -> Vec<Corner> {
    [[-width / 2.0, 0.0], [width / 2.0, 0.0], [width / 2.0, height], [-width / 2.0, height]].map(|at| Corner { at, bulge: None }).to_vec()
}

pub(super) fn straight_corners(p: &[Vec2]) -> Vec<Corner> {
    p.iter().map(|at| Corner { at: *at, bulge: None }).collect()
}

// ------------------------------------------------------------------ solids along an axis

/// The triangles of a flat area, counterclockwise: its outline, then its holes.
pub(super) fn filled(loops: &[Vec<Vec2>], what: &str) -> Result<Vec<[Vec2; 3]>, SohError> {
    let mut points: Vec<Vec2> = vec![];
    let mut segments = vec![];
    for l in loops {
        let from = points.len() as u32;
        let n = l.len() as u32;
        points.extend(l);
        segments.extend((0..n).map(|i| [from + i, from + (i + 1) % n]));
    }
    let cut = triangulate(&points, &segments, what)?;
    let all = cut.tris.iter().map(|t| t.map(|i| points[i as usize]));
    let holds = |p: &Vec2| loops.iter().filter(|l| inside2(p, l)).count() % 2 == 1;
    Ok(all.filter(|[a, b, c]| orient(a, b, c) > 1e-9 && holds(&[(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0])).collect())
}

/// The closed solid between two ends of one outline: the same corners, counterclockwise seen from +z, with `top` at the higher z.
/// Both in the frame `to` takes to where the faces are wanted. An end needn't be flat across z: that of a doorway on a slanting wall isn't.
pub(super) fn solid_between(top: &[Vec3], bottom: &[Vec3], to: &Mat4, what: &str) -> Result<Arc<Mesh>, SohError> {
    let mut polys: Vec<Vec<Vec3>> = vec![];
    let n = top.len();
    for i in 0..n {
        let j = (i + 1) % n;
        let q = [bottom[i], bottom[j], top[j], top[i]];
        let m = newell(&q);
        let flat = unit_div_over(&m, length(&m), 1e-12).is_some_and(|m| q.iter().all(|p| dot(&sub(p, &q[0]), &m).abs() < 1e-7));
        if flat {
            polys.push(q.to_vec());
        } else {
            polys.extend([vec![q[0], q[1], q[2]], vec![q[0], q[2], q[3]]]);
        }
    }
    for (end, up) in [(top, true), (bottom, false)] {
        let flat: Vec<Vec2> = end.iter().map(|p| [p[0], p[1]]).collect();
        let z = |p: &Vec2| end.iter().find(|q| q[0] == p[0] && q[1] == p[1]).map_or(end[0][2], |q| q[2]);
        for t in filled(&[flat], what)? {
            let mut t = t.map(|p| [p[0], p[1], z(&p)]).to_vec();
            if !up {
                t.reverse();
            }
            polys.push(t);
        }
    }
    let polys: Vec<Vec<Vec3>> = polys.into_iter().map(|p| p.iter().map(|q| apply_point(to, q)).collect()).collect();
    faces_from_polygons(&polys, Some(what))
}

pub(super) fn at_z(p: &[Vec2], z: f64) -> Vec<Vec3> {
    p.iter().map(|q| [q[0], q[1], z]).collect()
}

/// The closed prism of an opening between two distances along its axis: what cuts a wall, and the shape of a doorway's void.
pub fn prism(o: &Opening, from_ft: f64, to_ft: f64) -> Result<Arc<Mesh>, SohError> {
    let p = o.straight();
    solid_between(&at_z(&p, from_ft.max(to_ft)), &at_z(&p, from_ft.min(to_ft)), &o.at, "can't make the opening's shape")
}

// ------------------------------------------------------------------ what an outline falls on

/// A face the outline falls on, seen along the opening's axis.
#[derive(Clone, Copy)]
pub(super) struct Facet {
    pub face: u32,
    /// Its visible side's share of +z: above 0 when it is seen from the first room.
    pub up: f64,
    /// Where it lies along the axis, under the box round the outline.
    pub z: Vec2,
}

fn local_points(m: &Mesh, inv: &Mat4) -> Vec<Vec3> {
    m.shape.pos.view().iter().map(|p| apply_point(inv, p)).collect()
}

/// The part of a polygon inside a box in the plane.
fn in_box(mut p: Vec<Vec3>, lo: &Vec2, hi: &Vec2) -> Vec<Vec3> {
    for k in 0..2 {
        for (sign, c) in [(1.0, hi[k]), (-1.0, -lo[k])] {
            let mut out = vec![];
            for (i, a) in p.iter().enumerate() {
                let b = &p[(i + 1) % p.len()];
                let (sa, sb) = (c - sign * a[k], c - sign * b[k]);
                if sa >= 0.0 {
                    out.push(*a);
                }
                if (sa >= 0.0) != (sb >= 0.0) {
                    let t = sa / (sa - sb);
                    out.push(std::array::from_fn(|j| a[j] + t * (b[j] - a[j])));
                }
            }
            p = out;
        }
    }
    p
}

/// The faces an outline falls on, within `reach` along its axis. `inv` takes the mesh to the opening's frame.
pub(super) fn facets(m: &Mesh, inv: &Mat4, outline: &[Vec2], reach: &Vec2) -> Vec<Facet> {
    let local = local_points(m, inv);
    let [lo, hi] = box2(outline);
    let mut out = vec![];
    for face in 0..m.faces() {
        let mut z = [f64::INFINITY, f64::NEG_INFINITY];
        let mut up = 0.0;
        for t in m.corners(face).step_by(3).map(|c| c as usize) {
            let tri = [local[t], local[t + 1], local[t + 2]];
            let n = tri_normal(&tri)[2];
            if n.abs() < FACING || !n.is_finite() {
                continue;
            }
            let p = in_box(tri.to_vec(), &lo, &hi);
            let flat: Vec<Vec2> = p.iter().map(|q| [q[0], q[1]]).collect();
            if p.len() < 3 || area_twice(&flat).abs() < 1e-6 {
                continue;
            }
            up = n;
            for q in &p {
                z = [z[0].min(q[2]), z[1].max(q[2])];
            }
        }
        if z[0] <= reach[1] && z[1] >= reach[0] {
            out.push(Facet { face, up, z });
        }
    }
    out
}

/// Of the faces seen from one side, those of the nearest sheet: a wall further off that faces the same way isn't this wall.
fn nearest_sheet(all: &[Facet], outline: &[Vec2]) -> Vec<Facet> {
    let off = |f: &Facet| if f.z[0] <= 0.0 && f.z[1] >= 0.0 { 0.0 } else { f.z[0].abs().min(f.z[1].abs()) };
    let near = all.iter().map(off).fold(f64::INFINITY, f64::min);
    let [lo, hi] = box2(outline);
    // A sheet as slanted or as curved as a wall can be stays within the opening's own size.
    let deep = (hi[0] - lo[0]).min(hi[1] - lo[1]).max(1.0);
    all.iter().filter(|f| off(f) <= near + deep).copied().collect()
}

/// How far a point is from a line between two others, and where on it.
pub(super) fn to_segment(p: &Vec2, a: &Vec2, b: &Vec2) -> (f64, Vec2) {
    let d = [b[0] - a[0], b[1] - a[1]];
    let l2 = d[0] * d[0] + d[1] * d[1];
    let t = if l2 > 0.0 { (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l2).clamp(0.0, 1.0) } else { 0.0 };
    let q = [a[0] + d[0] * t, a[1] + d[1] * t];
    (hypot2(p[0] - q[0], p[1] - q[1]), q)
}

/// The outline with every corner that nearly meets the sheet's end put on it.
fn snapped(local: &[Vec3], outline: &[Vec2], sheet: &[Facet]) -> Vec<Vec2> {
    let Some(side) = sheet.first().map(|f| f.up > 0.0) else { return outline.to_vec() };
    let key = |p: &Vec3| [p[0], p[1]].map(|x| (x * 1000.0).round() as i64);
    let mut uses: HashMap<([i64; 2], [i64; 2]), (u32, [Vec2; 2])> = HashMap::new();
    let [lo, hi] = box2(outline);
    for t in (0..local.len()).step_by(3) {
        let tri = [local[t], local[t + 1], local[t + 2]];
        let n = tri_normal(&tri)[2];
        let apart = |k: usize| tri.iter().all(|p| p[k] < lo[k] - 1.0) || tri.iter().all(|p| p[k] > hi[k] + 1.0);
        if n.abs() < FACING || (n > 0.0) != side || apart(0) || apart(1) || tri.iter().all(|p| p[2].abs() > SIDE_REACH_FT) {
            continue;
        }
        for k in 0..3 {
            let (a, b) = (&tri[k], &tri[(k + 1) % 3]);
            let (ka, kb) = (key(a), key(b));
            let e = uses.entry(if ka < kb { (ka, kb) } else { (kb, ka) }).or_insert((0, [[a[0], a[1]], [b[0], b[1]]]));
            e.0 += 1;
        }
    }
    let ends: Vec<[Vec2; 2]> = uses.into_values().filter(|(n, _)| *n == 1).map(|(_, e)| e).collect();
    let on = |p: &Vec2| {
        let corner = ends.iter().flatten().map(|q| (hypot2(p[0] - q[0], p[1] - q[1]), *q)).min_by(|a, b| a.0.total_cmp(&b.0).then(a.1[0].total_cmp(&b.1[0])).then(a.1[1].total_cmp(&b.1[1])));
        if let Some((d, q)) = corner {
            if d <= TO_EDGE_FT {
                return q;
            }
        }
        let side = ends.iter().map(|[a, b]| to_segment(p, a, b)).min_by(|a, b| a.0.total_cmp(&b.0).then(a.1[0].total_cmp(&b.1[0])).then(a.1[1].total_cmp(&b.1[1])));
        side.filter(|(d, _)| *d <= TO_EDGE_FT).map_or(*p, |(_, q)| q)
    };
    let out: Vec<Vec2> = outline.iter().map(on).collect();
    // An opening no bigger than the snap keeps its own outline.
    if area_twice(&out) > 0.5 * area_twice(outline) { out } else { outline.to_vec() }
}

/// Faces with an outline cut out of some of them.
pub(super) struct Cut {
    pub faces: Arc<Mesh>,
    /// Which faces each old face became.
    pub of: Vec<Vec<u32>>,
    /// What was cut out, as it lay: a window's glass has this shape.
    pub piece: Arc<Mesh>,
    /// The outline as cut.
    pub rim: Vec<Vec2>,
}

/// A loop without its points on a straight stretch of the rim: where the lines between a wall's own triangles cross it. The hole is on the other
/// side, so no other face has them, and whether they are there would hang on rounding.
fn bare_rim(l: &[Vec2], rim: &[Vec2]) -> Vec<Vec2> {
    const ON_FT: f64 = 0.0015;
    let n = l.len();
    let corner = |p: &Vec2| rim.iter().any(|q| hypot2(p[0] - q[0], p[1] - q[1]) <= ON_FT);
    let along = |i: usize| {
        let near = [l[(i + n - 1) % n], l[i], l[(i + 1) % n]];
        (0..rim.len()).any(|k| near.iter().all(|p| to_segment(p, &rim[k], &rim[(k + 1) % rim.len()]).0 <= ON_FT))
    };
    (0..n).filter(|i| corner(&l[*i]) || !along(*i)).map(|i| l[i]).collect()
}

/// Cuts an outline out of some faces of a mesh, each in its own plane. None when it falls on none of them.
pub(super) fn cut_sheet(m: &Arc<Mesh>, at: &Mat4, outline: &[Vec2], sheet: &[Facet]) -> Result<Option<Cut>, SohError> {
    const WHAT: &str = "can't cut the opening";
    let inv = invert_affine(at)?;
    let local = local_points(m, &inv);
    let rim = snapped(&local, outline, sheet);
    let flat = |c: u32| [local[c as usize][0], local[c as usize][1]];
    let mut outlines = vec![PlanOutline { id: 0, points: rim.clone() }];
    for f in sheet {
        outlines.extend(m.corners(f.face).step_by(3).map(|c| PlanOutline { id: f.face + 1, points: vec![flat(c), flat(c + 1), flat(c + 2)] }));
    }
    let map = arrange(&outlines)?;
    let mut areas: HashMap<u32, (Vec<&PlanArea>, Vec<&PlanArea>)> = HashMap::new();
    for a in &map.regions {
        let cut = a.over.contains(&0);
        for id in a.over.iter().filter(|id| **id > 0) {
            let e = areas.entry(id - 1).or_default();
            if cut { e.1.push(a) } else { e.0.push(a) }
        }
    }
    if areas.values().all(|a| a.1.is_empty()) {
        return Ok(None);
    }
    let mut out = MeshBuilder::new(m.corners_len() / 3 + 16, m.faces() as usize + 16);
    let mut piece = MeshBuilder::new(8, 8);
    let mut of = vec![];
    for face in 0..m.faces() {
        let Some((keep, gone)) = areas.get(&face).filter(|a| !a.1.is_empty()) else {
            of.push(vec![out.copy_face(m, face)]);
            continue;
        };
        // The face's triangles, counterclockwise in the outline's plane, with the corners each has there.
        let tris: Vec<([Vec2; 3], [MeshCorner; 3], bool)> = m
            .corners(face)
            .step_by(3)
            .filter_map(|c| {
                let (p, k) = ([flat(c), flat(c + 1), flat(c + 2)], [0, 1, 2].map(|i| corner_of(m, c + i)));
                let turned = orient(&p[0], &p[1], &p[2]);
                (turned.abs() > 1e-9).then(|| if turned < 0.0 { ([p[0], p[2], p[1]], [k[0].clone(), k[2].clone(), k[1].clone()], true) } else { (p, k, false) })
            })
            .collect();
        let flat_tris: Vec<[Vec2; 3]> = tris.iter().map(|t| t.0).collect();
        let corner = |p: &Vec2| -> MeshCorner {
            // A corner of the face is that corner again, to the last bit.
            for (at, k, _) in &tris {
                if let Some(i) = (0..3).find(|i| hypot2(at[*i][0] - p[0], at[*i][1] - p[1]) < 1.5e-3) {
                    return k[i].clone();
                }
            }
            let (q, k, _) = &tris[holder_of(&flat_tris, p)];
            let whole = orient(&q[0], &q[1], &q[2]);
            let w = [orient(&q[1], &q[2], p) / whole, orient(&q[2], &q[0], p) / whole, orient(&q[0], &q[1], p) / whole];
            let pos = std::array::from_fn(|j| w[0] * k[0].pos[j] + w[1] * k[1].pos[j] + w[2] * k[2].pos[j]);
            field_corner(k, &pos)
        };
        let clockwise = tris.first().is_some_and(|t| t.2);
        let put = |b: &mut MeshBuilder, areas: &[&PlanArea]| -> Result<Vec<u32>, SohError> {
            let mut made = vec![];
            for a in areas {
                let loops: Vec<Vec<Vec2>> = a.loops.iter().map(|l| bare_rim(&l.iter().map(|i| map.points[*i as usize]).collect::<Vec<_>>(), &rim)).collect();
                for t in filled(&loops, WHAT)? {
                    let order = if clockwise { [0, 2, 1] } else { [0, 1, 2] };
                    for c in order.map(|i| corner(&t[i])) {
                        b.corner(c.pos, c.normal, c.uv, &c.extra);
                    }
                    made.push(b.face(1, m.attr(face), &[], None));
                }
            }
            Ok(made)
        };
        let first = out.faces();
        of.push(put(&mut out, keep)?);
        out.pieces_in(first..out.faces(), m, face);
        put(&mut piece, gone)?;
    }
    Ok(Some(Cut { faces: out.finish(Some(m)), of, piece: piece.finish(None), rim }))
}

// ------------------------------------------------------------------ a room's walls

/// What a room is enclosed by, before anything is cut from it: its plain surfaces' shape whether or not they are shown, or the
/// faces of its model or its hull, with the holes Drydock keeps in them closed. In the room's frame.
pub(super) struct Skin {
    pub faces: Arc<Mesh>,
    /// By surface key, for a shape Drydock draws.
    pub of: Option<JsMap<String, Vec<u32>>>,
}

pub(super) fn skin_of(w: &Work, r: &RoomRecord) -> Result<Skin, SohError> {
    let all = RoomSurfaces { floor: true, walls: true, ceiling: true };
    let drawn = |s: Surfaces| Skin { faces: s.faces, of: Some(s.of) };
    let ids = match &r.seen {
        Space::Run(run) => return super::runs::run_surfaces(run, &all).map(drawn),
        s if !pieces_of(s).is_empty() => return piece_surfaces(pieces_of(s), &all).map(drawn),
        Space::Body(b) => return super::body_room::body_surfaces(r, b, &all).map(drawn),
        Space::Parts(ids) | Space::Hull { ids, .. } | Space::Fit { of: ids, .. } | Space::Filled { of: ids, .. } => ids,
        Space::Pieces(_) => &[][..],
    };
    let inv = invert_affine(&r.frame)?;
    let mut out = MeshBuilder::new(0, 0);
    for id in ids {
        let Some(m) = whole_kept(w, *id)? else { continue };
        let here = crate::model::transform::transform_faces(&m, &inv)?;
        out.copy_faces(&here, 0..here.faces());
    }
    Ok(Skin { faces: out.finish(None), of: None })
}

/// Where a room's wall is under an outline, in the opening's frame (+z into the room): each corner of it on the wall.
#[derive(Clone)]
pub(super) struct WallUnder {
    /// The outline's corners, straight, on the wall.
    pub rim: Vec<Vec3>,
    /// The surface the most of it is on, for a wall Drydock draws.
    pub key: Option<String>,
    /// The attributes of the face there.
    pub attr: Vec<u8>,
}

/// Two points at each side of an outline, just outside it, where a wall with its hole cut already still is, and just inside.
fn round_it(outline: &[Vec2]) -> Vec<[Vec2; 2]> {
    const OUT_FT: f64 = 0.15;
    let n = outline.len();
    let [lo, hi] = box2(outline);
    let inner = -OUT_FT.min((hi[0] - lo[0]).min(hi[1] - lo[1]) / 4.0);
    (0..n)
        .filter_map(|i| {
            let (a, b) = (&outline[i], &outline[(i + 1) % n]);
            let d = super::plan::way(a, b)?;
            Some([OUT_FT, inner].map(|by| [(a[0] + b[0]) / 2.0 + d[1] * by, (a[1] + b[1]) / 2.0 - d[0] * by]))
        })
        .collect()
}

/// Whether some of a space's walls or floors are curves, which are cut into flats.
fn is_round(s: &Space) -> bool {
    match s {
        Space::Run(r) => r.closed || r.legs.iter().any(|l| l.bulge.is_some()),
        Space::Body(b) => b.lines.iter().any(|l| !l.straight),
        s => pieces_of(s).iter().any(|p| matches!(p.ceiling, Ceiling::Dome { .. }) || p.outline.iter().any(|c| c.bulge.is_some())),
    }
}

/// Whether an outline takes all of the wall it is on, given by its triangles' corners in the outline's frame: the rim is the wall's own then, and
/// nothing of the wall is left round it.
pub(super) fn takes_all(sheet: &[Vec3], outline: &[Vec2]) -> bool {
    let near = |p: &Vec2| (0..outline.len()).any(|i| to_segment(p, &outline[i], &outline[(i + 1) % outline.len()]).0 <= TO_EDGE_FT);
    // A corner cut into the outline would leave wall there that has no corner of its own.
    let mids = sheet.as_chunks::<3>().0.iter().flat_map(|t| [0, 1, 2].map(|i| [(t[i][0] + t[(i + 1) % 3][0]) / 2.0, (t[i][1] + t[(i + 1) % 3][1]) / 2.0]));
    !sheet.is_empty() && sheet.iter().map(|p| [p[0], p[1]]).chain(mids).all(|p| inside2(&p, outline) || near(&p))
}

/// The wall nearest an opening, in the opening's frame: its triangles, each with its face.
pub(super) struct Sheet {
    tris: Vec<(u32, [Vec3; 3])>,
}

impl Sheet {
    pub fn of(tris: Vec<(u32, [Vec3; 3])>) -> Option<Sheet> {
        (!tris.is_empty()).then_some(Sheet { tris })
    }

    pub fn faces(&self) -> impl Iterator<Item = u32> + '_ {
        self.tris.iter().map(|t| t.0)
    }

    /// The one of a room's walls under a box round the outline a little wider than it, so the wall beside a hole already cut counts. None where there is none.
    fn under(skin: &Skin, o: &Opening, outline: &[Vec2]) -> Result<Option<Sheet>, SohError> {
        let inv = invert_affine(&o.at)?;
        let m = &skin.faces;
        // A model's or hull's faces may be seen from either side.
        let either = skin.of.is_none();
        let [lo, hi] = box2(outline);
        let wide = [[lo[0] - 0.3, lo[1] - 0.3], [hi[0] + 0.3, lo[1] - 0.3], [hi[0] + 0.3, hi[1] + 0.3], [lo[0] - 0.3, hi[1] + 0.3]];
        let found: Vec<Facet> = facets(m, &inv, &wide, &[-SIDE_REACH_FT, SIDE_REACH_FT]).into_iter().filter(|f| either || f.up > 0.0).collect();
        let sheet = nearest_sheet(&found, outline);
        let local = local_points(m, &inv);
        let tris: Vec<(u32, [Vec3; 3])> = sheet.iter().flat_map(|f| m.corners(f.face).step_by(3).map(|c| (f.face, [0, 1, 2].map(|k| local[(c + k) as usize])))).collect();
        Ok(Sheet::of(tris))
    }

    /// The triangle a place is on, or nearest to, by its number, how far that is, and where the wall is there along the axis.
    pub fn at(&self, p: &Vec2) -> Option<(usize, f64, f64)> {
        let mut best: Option<(usize, f64, f64)> = None;
        for (nth, (_, t)) in self.tris.iter().enumerate() {
            let q = t.map(|x| [x[0], x[1]]);
            let whole = orient(&q[0], &q[1], &q[2]);
            if whole.abs() < 1e-9 {
                continue;
            }
            let w = [orient(&q[1], &q[2], p) / whole, orient(&q[2], &q[0], p) / whole, orient(&q[0], &q[1], p) / whole];
            let far = if w.iter().all(|x| *x >= -1e-9) { 0.0 } else { (0..3).map(|i| to_segment(p, &q[i], &q[(i + 1) % 3]).0).fold(f64::INFINITY, f64::min) };
            let z = w[0] * t[0][2] + w[1] * t[1][2] + w[2] * t[2][2];
            if best.is_none_or(|b| far < b.1 - 1e-9 || (far <= b.1 + 1e-9 && z.abs() < b.2.abs())) {
                best = Some((nth, far, z));
            }
        }
        best
    }

    /// What of it hangs together with the triangle at a place: a wall set back over a ledge is another one.
    pub fn joined_at(&self, p: &Vec2) -> Option<Sheet> {
        const TOUCH_FT: f64 = 0.01;
        let near = |p: &Vec3, t: &[Vec3; 3]| {
            (0..3).any(|i| {
                let (a, d) = (&t[i], sub(&t[(i + 1) % 3], &t[i]));
                let along = (dot(&sub(p, a), &d) / dot(&d, &d).max(1e-12)).clamp(0.0, 1.0);
                length(&sub(p, &add_scaled(a, &d, along))) <= TOUCH_FT
            })
        };
        let touch = |a: &[Vec3; 3], b: &[Vec3; 3]| a.iter().any(|p| near(p, b)) || b.iter().any(|p| near(p, a));
        let mut mine = vec![false; self.tris.len()];
        let mut todo = vec![self.at(p)?.0];
        mine[todo[0]] = true;
        while let Some(i) = todo.pop() {
            for (j, t) in self.tris.iter().enumerate() {
                if !mine[j] && touch(&self.tris[i].1, &t.1) {
                    mine[j] = true;
                    todo.push(j);
                }
            }
        }
        Some(Sheet { tris: self.tris.iter().zip(mine).filter(|x| x.1).map(|x| *x.0).collect() })
    }

    /// An outline with a corner more wherever the wall bends under one of its sides, so that straight lines between its corners lie on the wall.
    pub fn bent(&self, outline: &[Vec2]) -> Vec<Vec2> {
        const OFF_FT: f64 = 0.01;
        let n = outline.len();
        let mut out = vec![];
        for (i, a) in outline.iter().enumerate() {
            let b = &outline[(i + 1) % n];
            let d = [b[0] - a[0], b[1] - a[1]];
            let long = hypot2(d[0], d[1]);
            let on = |t: f64| [a[0] + d[0] * t, a[1] + d[1] * t];
            let mut at: Vec<f64> = vec![];
            for (_, t) in &self.tris {
                for k in 0..3 {
                    let (p, q) = (&t[k], &t[(k + 1) % 3]);
                    // How far each end of the triangle's side is off the line, and where the two meet.
                    let off = |p: &Vec3| (d[0] * (p[1] - a[1]) - d[1] * (p[0] - a[0])) / long.max(1e-9);
                    let along = |p: &Vec3| ((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / (long * long).max(1e-12);
                    let (u, v) = (off(p), off(q));
                    if u.abs() <= OFF_FT {
                        at.push(along(p));
                    }
                    if u.abs() > OFF_FT && v.abs() > OFF_FT && u * v < 0.0 {
                        let s = u / (u - v);
                        at.push(along(p) * (1.0 - s) + along(q) * s);
                    }
                }
            }
            at.retain(|t| *t * long > 0.05 && (1.0 - *t) * long > 0.05);
            at.sort_by(f64::total_cmp);
            at.dedup_by(|x, y| (*x - *y) * long < 0.02);
            at.push(1.0);
            let z = |t: f64| self.at(&on(t)).map_or(0.0, |x| x.2);
            out.push(*a);
            let mut from = (0.0, z(0.0));
            for k in 0..at.len() - 1 {
                let (t, next) = (at[k], at[k + 1]);
                let straight = from.1 + (z(next) - from.1) * (t - from.0) / (next - from.0);
                if (z(t) - straight).abs() > OFF_FT {
                    out.push(on(t));
                    from = (t, z(t));
                }
            }
        }
        out
    }
}

/// What of an outline lies on a room's wall.
pub(super) struct OnWall {
    /// In the opening's frame, counterclockwise, with a corner wherever the wall bends under it.
    pub outline: Vec<Vec2>,
    /// Where the wall is along the axis, over 0 on the room's side: nearest to the other side, and at the outline's middle.
    pub low: f64,
    pub middle: f64,
}

/// The part of an outline that lies on a room's wall: all of it, or less where the wall is lower, narrower or starts higher. None where there is no wall. `o` in the
/// room's frame, +z into the room.
pub(super) fn on_wall(w: &Work, r: &RoomRecord, o: &Opening) -> Result<Option<OnWall>, SohError> {
    /// A corner has to be on the wall with so much to spare, or one that is a hair further off when it is asked for again takes the joint apart.
    const SPARE_FT: f64 = 0.005;
    let outline = o.straight();
    let skin = skin_of(w, r)?;
    let Some(sheet) = Sheet::under(&skin, o, &outline)?.and_then(|s| s.joined_at(&middle2(&outline))) else { return Ok(None) };
    let mut all = vec![PlanOutline { id: 0, points: outline.clone() }];
    all.extend(sheet.tris.iter().map(|(_, t)| PlanOutline { id: 1, points: t.iter().map(|p| [p[0], p[1]]).collect() }));
    let map = arrange(&all)?;
    let loops = map.regions.iter().filter(|a| a.over.contains(&0) && a.over.contains(&1)).filter_map(|a| a.loops.first());
    let on = loops.map(|l| l.iter().map(|i| map.points[*i as usize]).collect::<Vec<Vec2>>()).max_by(|a, b| area_twice(a).abs().total_cmp(&area_twice(b).abs()));
    let Some(on) = on else { return Ok(None) };
    let round: f64 = (0..outline.len()).map(|i| hypot2(outline[(i + 1) % outline.len()][0] - outline[i][0], outline[(i + 1) % outline.len()][1] - outline[i][1])).sum();
    // All of it where next to nothing is off the wall. That is asked of each corner too, as `wall_under` does: an inch over the whole of one side is a small area as well.
    let corners_on = skin.of.is_none() || outline.iter().all(|p| sheet.at(p).is_some_and(|x| x.1 <= off_wall_ft(r) - SPARE_FT));
    let outline = if corners_on && area_twice(&outline) - area_twice(&on).abs() <= 2.0 * TO_EDGE_FT * 0.5 * round { outline } else { straightened(&on) };
    if outline.len() < 3 {
        return Ok(None);
    }
    let outline = apart(&sheet.bent(&outline));
    let z = |p: &Vec2| sheet.at(p).map_or(0.0, |x| x.2);
    let middle = z(&middle2(&outline));
    let low = outline.iter().map(z).fold(middle, f64::min);
    Ok(Some(OnWall { outline, low, middle }))
}

/// An outline without corners so near the one before that no face can be made between the two: where a wall bends right beside a corner.
fn apart(l: &[Vec2]) -> Vec<Vec2> {
    const APART_FT: f64 = 0.01;
    let mut out: Vec<Vec2> = vec![];
    for p in l {
        if out.last().is_none_or(|q| hypot2(p[0] - q[0], p[1] - q[1]) > APART_FT) {
            out.push(*p);
        }
    }
    while out.len() > 3 && hypot2(out[0][0] - out[out.len() - 1][0], out[0][1] - out[out.len() - 1][1]) <= APART_FT {
        out.pop();
    }
    out
}

/// An outline without the corners on a straight stretch of it.
pub(super) fn straightened(l: &[Vec2]) -> Vec<Vec2> {
    const OFF_FT: f64 = 0.003;
    let mut out = l.to_vec();
    let mut i = 0;
    while out.len() > 3 && i < out.len() {
        let n = out.len();
        if to_segment(&out[i], &out[(i + n - 1) % n], &out[(i + 1) % n]).0 <= OFF_FT {
            out.remove(i);
        } else {
            i += 1;
        }
    }
    out
}

/// How far off a room's wall a corner of an opening may be and still be on it. A curve's flats lie inside it by as much as the walls are cut to, so the foot of a wall on a floor that curves is
/// that much over a level sill.
fn off_wall_ft(r: &RoomRecord) -> f64 {
    if is_round(&r.seen) { TO_EDGE_FT + ROUND_WALL_FT } else { TO_EDGE_FT }
}

/// A room's wall under an opening, or why there is none: `o` in the room's frame, +z into the room.
pub(super) fn wall_under(w: &Work, r: &RoomRecord, o: &Opening) -> Result<Result<WallUnder, GapReason>, SohError> {
    let skin = skin_of(w, r)?;
    let outline = o.straight();
    let m = &skin.faces;
    let either = skin.of.is_none();
    let Some(sheet) = Sheet::under(&skin, o, &outline)? else { return Ok(Err(GapReason::NoWall)) };
    let first = sheet.tris[0].0;
    let under = |p: &Vec2| sheet.at(p).map(|(nth, far, z)| (sheet.tris[nth].0, far, z));
    // Every corner on the wall, or a snap off its end; and wall along most of its sides. The wall is known without
    // the holes Drydock keeps in it, so wall on either side of the outline will do: a side of it may be the wall's own end, and all of them where it takes the wall whole.
    let off = off_wall_ft(r);
    let mut rim = vec![];
    // A model or a hull may have a hole of the user's own there, or end short of a corner.
    let mut on_it = true;
    for p in &outline {
        match under(p) {
            Some((_, far, z)) if far <= off || either => {
                on_it &= far <= off;
                rim.push([p[0], p[1], z]);
            }
            _ => return Ok(Err(GapReason::TooShort)),
        }
    }
    let round = round_it(&outline);
    let on = round.iter().filter(|[out, inner]| [Some(out), Some(inner).filter(|_| on_it)].into_iter().flatten().any(|p| under(p).is_some_and(|u| u.1 <= 1e-6))).count();
    if 2 * on < round.len() {
        return Ok(Err(if on == 0 { GapReason::NoWall } else { GapReason::TooShort }));
    }
    let middle = under(&middle2(&outline)).map_or(first, |u| u.0);
    let key = skin.of.as_ref().and_then(|of| of.iter().find(|(_, l)| l.contains(&middle)).map(|(k, _)| k.clone()));
    // The skin is the bare shape: a plain room's walls have their color from its record.
    let plain = key.is_some() && crate::companion::room_look::look_in(&r.extra).is_some_and(|l| l.plain);
    let attr = if plain { crate::build::fresh_look::flat_attr() } else { m.attr(middle).to_vec() };
    Ok(Ok(WallUnder { rim, key, attr }))
}

/// The openings in a room's plain surfaces, in its frame: a door's, an opening's, a window's, a lift stop's, an entrance's, or where
/// steps go through a floor, by link; also where steps go up out of the room from a platform in it. Each has its +z into this room.
pub fn openings_of(c: &Companion, room: &Text) -> Result<Vec<(Text, Opening)>, SohError> {
    let Some(e) = &c.rooms else { return Ok(vec![]) };
    let mut out = vec![];
    for (key, l) in e.links.iter().filter(|(_, l)| !l.planned) {
        let mine = |x: &LinkEnd| matches!(x, LinkEnd::Room { room: r, .. } if r == room);
        let steps = matches!(l.kind, RoomLinkKind::Ladder | RoomLinkKind::Stairs | RoomLinkKind::Slope);
        if !l.ends.iter().any(mine) && !(steps && super::steps::up_from_platform_in(e, l, room)) {
            continue;
        }
        let made = made_of(l);
        match l.kind {
            RoomLinkKind::Ladder | RoomLinkKind::Stairs | RoomLinkKind::Slope => {
                if l.gap.is_none() {
                    out.extend(super::steps::openings_of_steps(e, l, &made, room)?.into_iter().map(|o| (key.clone(), o)));
                }
            }
            RoomLinkKind::Lift => {
                for (x, stop) in l.ends.iter().zip(&made.stops) {
                    if let LinkEnd::Room { room: r, at, .. } = x {
                        if r == room && !stop.outline.is_empty() && made.car.is_none() {
                            out.push((key.clone(), Opening { at: multiply(at, &super::lifts::door_plane(&made)), outline: stop.outline.clone() }));
                        }
                    }
                }
            }
            _ => {
                for (i, x) in l.ends.iter().enumerate() {
                    let LinkEnd::Room { room: r, at, .. } = x else { continue };
                    // A gap: the door stays in its own room's wall; every other hole closes.
                    if r != room || (l.gap.is_some() && (i > 0 || l.part.is_none())) {
                        continue;
                    }
                    let o = Opening { at: *at, outline: l.outline.clone() };
                    out.push((key.clone(), if i == 0 { o } else { o.turned() }));
                }
            }
        }
    }
    Ok(out)
}

/// Plain surfaces with their openings cut out. An opening becomes part of the surface's outline as written.
pub fn cut_openings(s: &Surfaces, openings: &[Opening]) -> Result<Surfaces, SohError> {
    let mut now = s.clone();
    for o in openings {
        let outline = o.straight();
        let found: Vec<Facet> = facets(&now.faces, &invert_affine(&o.at)?, &outline, &[-SIDE_REACH_FT, SIDE_REACH_FT]).into_iter().filter(|f| f.up > 0.0).collect();
        // The light's own small triangle belongs to no surface, and is never cut.
        let known: HashSet<u32> = now.of.values().flatten().copied().collect();
        let mut sheet: Vec<Facet> = nearest_sheet(&found, &outline).into_iter().filter(|f| known.contains(&f.face)).collect();
        // A wall that holds the whole opening is the one it goes through: the side wall of a corridor that rolls turns in right behind the
        // door at its end.
        let holds = |l: &[u32]| -> Result<Option<(f64, Vec<Facet>)>, SohError> {
            let mine: Vec<Facet> = sheet.iter().filter(|f| l.contains(&f.face)).copied().collect();
            let off = mine.iter().map(|f| f.z[0].abs().max(f.z[1].abs())).fold(0.0, f64::max);
            Ok((!mine.is_empty() && covers(&now.faces, &o.at, &outline, &mine)?).then_some((off, mine)))
        };
        let whole = now.of.values().map(|l| holds(l)).collect::<Result<Vec<_>, _>>()?;
        if let Some((_, one)) = whole.into_iter().flatten().min_by(|a, b| a.0.total_cmp(&b.0)) {
            sheet = one;
        }
        let local = local_points(&now.faces, &invert_affine(&o.at)?);
        let points: Vec<Vec3> = sheet.iter().flat_map(|f| now.faces.corners(f.face)).map(|c| local[c as usize]).collect();
        let (faces, of) = if takes_all(&points, &outline) {
            // The wall goes whole, without a sliver of it left.
            let mut b = MeshBuilder::new(now.faces.corners_len() / 3, now.faces.faces() as usize);
            let of = (0..now.faces.faces()).map(|f| if sheet.iter().any(|x| x.face == f) { vec![] } else { vec![b.copy_face(&now.faces, f)] }).collect();
            (b.finish(Some(&now.faces)), of)
        } else {
            let Some(cut) = cut_sheet(&now.faces, &o.at, &outline, &sheet)? else { continue };
            (cut.faces, cut.of)
        };
        let left = |l: &Vec<u32>| -> Vec<u32> { l.iter().flat_map(|f| of[*f as usize].iter().copied()).collect() };
        now = Surfaces { faces, of: now.of.iter().map(|(k, l)| (k.clone(), left(l))).filter(|(_, l)| !l.is_empty()).collect() };
    }
    Ok(now)
}

// ------------------------------------------------------------------ hulls and models

/// A wall an opening goes through, and whether Drydock can cut it.
#[derive(Clone)]
pub struct WallAt {
    pub part: PartId,
    /// The surface's key, for a plain wall Drydock keeps.
    pub surface: Option<Text>,
    pub can_cut: bool,
    pub why_not: Option<String>,
}

/// How a part is cut: through a solid between two depths, or out of some of its faces.
enum Way {
    Through(Vec2),
    Sheet(Vec<Facet>),
}

fn way_through(m: &Arc<Mesh>, at: &Mat4, outline: &[Vec2], range: &Vec2) -> Result<Option<Way>, SohError> {
    let found = facets(m, &invert_affine(at)?, outline, range);
    let (front, back): (Vec<Facet>, Vec<Facet>) = found.iter().partition(|f| f.up > 0.0);
    if front.is_empty() && back.is_empty() {
        return Ok(None);
    }
    if !front.is_empty() && !back.is_empty() && check_closed_solid("the wall", m, "it").is_ok() {
        let z = found.iter().fold([f64::INFINITY, f64::NEG_INFINITY], |z, f| [z[0].min(f.z[0]), z[1].max(f.z[1])]);
        return Ok(Some(Way::Through(z)));
    }
    Ok(Some(Way::Sheet(found)))
}

fn is_wall(p: &Part) -> bool {
    matches!(p.ty, HULL | ROOM | MESH) && !is_omitted(p)
}

/// Parts whose box an opening's prism meets, in part order.
fn parts_in_the_way(d: &Design, o: &Opening, range: &Vec2) -> Vec<Arc<Part>> {
    let p = o.straight();
    let ends: Vec<Vec3> = range.iter().flat_map(|z| p.iter().map(|q| apply_point(&o.at, &[q[0], q[1], *z]))).collect();
    let Some(b) = box_of(&ends).map(|b| grown(&b, 0.1)) else { return vec![] };
    d.parts.iter().filter(|p| is_wall(p) && d.parts.held(p.id).is_some_and(|h| h.rev == p.rev)).filter(|p| part_bounds(p).is_some_and(|x| meets(&b, &x))).cloned().collect()
}

/// Whether the outline is wholly on some of a part's faces: a wall, and not a shelf that stands before it.
fn covers(m: &Mesh, at: &Mat4, outline: &[Vec2], sheet: &[Facet]) -> Result<bool, SohError> {
    let local = local_points(m, &invert_affine(at)?);
    let on = |p: &Vec2| {
        sheet.iter().any(|f| {
            m.corners(f.face).step_by(3).any(|c| {
                let q = [0, 1, 2].map(|k| [local[(c + k) as usize][0], local[(c + k) as usize][1]]);
                let w = [orient(&q[0], &q[1], p), orient(&q[1], &q[2], p), orient(&q[2], &q[0], p)];
                w.iter().all(|x| *x >= -1e-9) || w.iter().all(|x| *x <= 1e-9) || (0..3).any(|i| to_segment(p, &q[i], &q[(i + 1) % 3]).0 <= TO_EDGE_FT)
            })
        })
    };
    Ok(outline.iter().all(on))
}

/// Whether a wall lies under the whole of a hole's rim within a range along its axis: the hole isn't there.
pub(super) fn wall_is_whole(m: &Mesh, at: &Mat4, rim: &[Corner], range: &Vec2) -> Result<bool, SohError> {
    let line = Opening { at: *at, outline: rim.to_vec() }.straight();
    let found = facets(m, &invert_affine(at)?, &line, range);
    let mut all = line.clone();
    all.push(middle2(&line));
    Ok(!found.is_empty() && covers(m, at, &all, &found)?)
}

/// The rooms' plain surfaces by the part they are in: the room and its marks' part.
pub(super) fn plain_part(c: &Companion, id: PartId) -> Option<Text> {
    let e = c.rooms.as_ref()?;
    let owns = |r: &RoomRecord| r.parts.iter().any(|p| p.part == Some(id) && p.job == OwnedJob::Surfaces && !p.users);
    e.rooms.iter().find(|(_, r)| owns(r)).map(|(k, _)| k.clone())
}

/// The walls an opening goes through within `range` along its axis, from the first room outward.
pub(super) fn walls_between(d: &Arc<Design>, c: &Arc<Companion>, o: &Opening, range: &Vec2) -> Result<Vec<WallAt>, SohError> {
    let outline = o.straight();
    let w = Work::reading(&State::new(d.clone(), c.clone()))?;
    let mut out: Vec<(f64, WallAt)> = vec![];
    for p in parts_in_the_way(d, o, range) {
        let Some(m) = list_mesh(&p).filter(|m| m.faces() > 0) else { continue };
        let found = facets(m, &invert_affine(&o.at)?, &outline, range);
        if found.is_empty() || (p.ty == MESH && !covers(m, &o.at, &outline, &found)?) {
            continue;
        }
        let z = found.iter().map(|f| f.z[1]).fold(f64::NEG_INFINITY, f64::max);
        let plain = plain_part(c, p.id).and_then(|room| c.rooms.as_ref()?.rooms.get(&room).cloned());
        let wall = if let Some(r) = plain {
            let here = o.moved(&invert_affine(&r.frame)?);
            let into = |o: &Opening| wall_under(&w, &r, o).map(|w| w.ok().and_then(|w| w.key));
            let key = match into(&here)? {
                Some(k) => Some(k),
                None => into(&here.turned())?,
            };
            WallAt { part: p.id, surface: key.map(|k| Text::from(k.as_str())), can_cut: true, why_not: None }
        } else {
            let tried = cut_part_faces(m, o, range);
            WallAt { part: p.id, surface: None, can_cut: tried.is_ok(), why_not: tried.err().map(|e| e.message) }
        };
        out.push((z, wall));
    }
    out.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.part.cmp(&b.1.part)));
    Ok(out.into_iter().map(|x| x.1).collect())
}

/// Whether an opening between two rooms leads from place to place inside one closed hull part, which is no wall between them then: more lines through it have the part round both their ends and
/// nothing of it between than come to its skin. Such an opening meets the skin where it reaches past the rooms, and to cut that would open the ship.
pub(super) fn is_inside_part(m: &Mesh, o: &Opening, range: &Vec2) -> Result<bool, SohError> {
    const LINES: usize = 16;
    let local = local_points(m, &invert_affine(&o.at)?);
    let outline = o.straight();
    let [lo, hi] = box2(&outline);
    let (mut free, mut met) = (0, 0);
    for i in 0..LINES * LINES {
        // Off the middle, where the edges of even faces are.
        let [u, v] = [(i % LINES) as f64 + 0.53, (i / LINES) as f64 + 0.47].map(|x| x / LINES as f64);
        let p = [lo[0] + u * (hi[0] - lo[0]), lo[1] + v * (hi[1] - lo[1])];
        if !inside2(&p, &outline) {
            continue;
        }
        // What of the part's faces lies before the opening, over it and behind it, each by the way it looks.
        let (mut before, mut behind, mut between) = (0.0, 0.0, false);
        for t in local.as_chunks::<3>().0 {
            let q = t.map(|x| [x[0], x[1]]);
            let whole = orient(&q[0], &q[1], &q[2]);
            let w = [orient(&q[1], &q[2], &p), orient(&q[2], &q[0], &p), orient(&q[0], &q[1], &p)];
            if whole.abs() < 1e-12 || !(w.iter().all(|x| *x > 0.0) || w.iter().all(|x| *x < 0.0)) {
                continue;
            }
            let z = (w[0] * t[0][2] + w[1] * t[1][2] + w[2] * t[2][2]) / whole;
            // Stored clockwise as one looks at their front.
            let up = -whole.signum();
            if z > range[1] {
                before += up;
            } else if z < range[0] {
                behind -= up;
            } else {
                between = true;
            }
        }
        if between {
            met += 1;
        } else if before > 0.5 && behind > 0.5 {
            free += 1;
        }
    }
    Ok(free > met)
}

/// The walls an opening goes through, from the first room outward.
pub fn walls_at(d: &Arc<Design>, c: &Arc<Companion>, o: &Opening) -> Result<Vec<WallAt>, SohError> {
    walls_between(d, c, o, &[-SIDE_REACH_FT, SIDE_REACH_FT])
}

/// A part's faces with the opening cut through what of them lies within `range`, the hole's rim, and whether the cut lined it. None when
/// nothing is there.
pub(super) fn cut_part_faces(m: &Arc<Mesh>, o: &Opening, range: &Vec2) -> Result<Option<(Arc<Mesh>, Vec<Vec2>, bool)>, SohError> {
    const PAST_FT: f64 = 0.05;
    let outline = o.straight();
    Ok(match way_through(m, &o.at, &outline, range)? {
        None => None,
        Some(Way::Sheet(sheet)) => cut_sheet(m, &o.at, &outline, &sheet)?.map(|c| (c.faces, c.rim, false)),
        Some(Way::Through(z)) => {
            let cutter = prism(o, z[0] - PAST_FT, z[1] + PAST_FT)?;
            let opts = BooleanOptions { new_faces: Some(BooleanOptionsNewFaces::FromCut { from_cut: AttrPatch::default() }), what: Some("can't cut the opening".to_owned()) };
            // A side that is left out of its plane couldn't be closed to what it was (cuts.rs), and what lies beside the hole would no longer lie on it.
            Some((boolean_under(m, &cutter, BooleanMode::Difference, &opts, false, &Diagonals::Stay)?.faces, outline, true))
        }
    })
}

/// Whether a place is on a hole's rim.
pub(super) fn on_rim(rim: &[Vec2], p: &Vec2) -> bool {
    (0..rim.len()).any(|i| to_segment(p, &rim[i], &rim[(i + 1) % rim.len()]).0 <= ON_RIM_FT)
}

/// A wall with a hole closed by its rim alone, filled in the planes round it, with the paint and texture round it (cuts.rs closes one
/// to its very faces where it can). `lined` when the cut lined it. None when the hole isn't there as it was cut.
pub(super) fn healed(m: &Arc<Mesh>, o: &Opening, lined: bool) -> Result<Option<Arc<Mesh>>, SohError> {
    let rim = o.straight();
    let inv = invert_affine(&o.at)?;
    let local = local_points(m, &inv);
    let near = |p: &Vec3| p[2].abs() <= 2.0 * SIDE_REACH_FT;
    // A face across the axis is wall, even with all its corners on the rim of a hole that bends inward.
    let steep = |f: u32| m.corners(f).step_by(3).map(|c| c as usize).map(|c| tri_normal(&[local[c], local[c + 1], local[c + 2]])[2]).all(|n| n.is_nan() || n.abs() < FACING);
    // Of a hole that got no lining such a face is the user's own.
    let of_rim = |f: u32| lined && steep(f) && m.corners(f).all(|c| near(&local[c as usize]) && on_rim(&rim, &[local[c as usize][0], local[c as usize][1]]));
    let mut rest = MeshBuilder::new(m.corners_len() / 3, m.faces() as usize);
    for f in (0..m.faces()).filter(|f| !of_rim(*f)) {
        rest.copy_face(m, f);
    }
    let rest = rest.finish(Some(m));
    let hm = to_mesh(&rest);
    let at: Vec<Vec3> = hm.pos.iter().map(|p| apply_point(&inv, p)).collect();
    let flat = |v: u32| [at[v as usize][0], at[v as usize][1]];
    // The open edges on the rim, each with the face it bounds, walked as the face is.
    let mut used: HashSet<(u32, u32)> = HashSet::new();
    used.extend(hm.tris.iter().flat_map(|t| (0..3).map(move |k| (t.v[k], t.v[(k + 1) % 3]))));
    let mut from: HashMap<u32, (u32, u32)> = HashMap::new();
    let mut starts = vec![];
    for (i, t) in hm.tris.iter().enumerate() {
        let n = tri_normal(&t.v.map(|v| at[v as usize]));
        if n[2].abs() < FACING {
            continue;
        }
        for k in 0..3 {
            let (a, b) = (t.v[k], t.v[(k + 1) % 3]);
            let (p, q) = (flat(a), flat(b));
            let on = on_rim(&rim, &p) && on_rim(&rim, &q) && on_rim(&rim, &[(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0]);
            if a == b || used.contains(&(b, a)) || !on || !near(&at[a as usize]) {
                continue;
            }
            if from.insert(a, (b, i as u32)).is_some() {
                // Two holes touch here: which goes on can't be told.
                return Ok(None);
            }
            starts.push(a);
        }
    }
    // Chains, each once round the rim; one with a gap is a hole that reaches the wall's own end, closed straight across.
    let ends: HashSet<u32> = from.values().map(|x| x.0).collect();
    let mut order: Vec<u32> = starts.iter().copied().filter(|a| !ends.contains(a)).collect();
    order.extend(&starts);
    let mut done: HashSet<u32> = HashSet::new();
    let mut fills = vec![];
    for s in order {
        if done.contains(&s) {
            continue;
        }
        let (mut ring, mut owner) = (vec![], vec![]);
        let mut v = s;
        while let Some((next, tri)) = from.get(&v).filter(|_| !done.contains(&v)) {
            done.insert(v);
            ring.push(v);
            owner.push(Some(*tri));
            v = *next;
        }
        if v != s {
            ring.push(v);
            owner.push(None);
            let (p, q) = (flat(v), flat(s));
            if !on_rim(&rim, &[(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0]) {
                return Ok(None);
            }
        }
        let loop2: Vec<Vec2> = ring.iter().map(|v| flat(*v)).collect();
        let whole = area_twice(&rim).abs();
        if (area_twice(&loop2).abs() - whole).abs() > 0.02 * whole + 0.02 {
            return Ok(None);
        }
        let Some(tris) = fill_ring(&hm, &at, &ring, &owner)? else { return Ok(None) };
        fills.extend(tris);
    }
    if fills.is_empty() {
        return Ok(None);
    }
    let mut out = MeshBuilder::new(rest.corners_len() / 3 + fills.len(), rest.faces() as usize + fills.len());
    out.copy_faces(&rest, 0..rest.faces());
    for (corners, tri) in &fills {
        for p in corners {
            let p = apply_point(&o.at, p);
            let c = field_corner(&corners_of(&hm, *tri), &p);
            out.corner(p, c.normal, c.uv, &c.extra);
        }
        out.face(1, &hm.tris[*tri as usize].attr, &[], None);
    }
    // Each filled piece goes on the face beside it, in its plane and paint.
    let mut out = out.columns();
    out.set_groups(fills.iter().zip(rest.faces()..).map(|((_, tri), f)| (f, rest.group_of(hm.tris[*tri as usize].face))));
    Ok(Some(out.finish(Some(m))))
}

/// A plane in the opening's frame: normal, and distance along it.
type Plane = (Vec3, f64);

fn plane_of(hm: &HullMesh, at: &[Vec3], tri: u32) -> Option<Plane> {
    let [a, b, c] = hm.tris[tri as usize].v.map(|v| at[v as usize]);
    let n = cross(&sub(&b, &a), &sub(&c, &a));
    let n = unit_div_over(&n, length(&n), 1e-12)?;
    Some((n, dot(&n, &a)))
}

/// The triangles that fill a ring, each with the triangle beside it whose plane, paint and texture it takes. The planes that meet
/// the ring go on under it to where they meet: across it, for two planes that both leave it again, or at one corner. Where they do
/// neither, as in a round hull or a wall that was bent, the ring is filled straight across.
fn fill_ring(hm: &HullMesh, at: &[Vec3], ring: &[u32], owner: &[Option<u32>]) -> Result<Option<Vec<([Vec3; 3], u32)>>, SohError> {
    let n = ring.len();
    let mut planes: Vec<Plane> = vec![];
    let mut of: Vec<Option<usize>> = vec![];
    for t in owner {
        let Some(p) = t.map(|t| plane_of(hm, at, t)) else {
            of.push(None);
            continue;
        };
        let Some(p) = p else { return Ok(None) };
        let same = |q: &Plane| dot(&q.0, &p.0) > 1.0 - 1e-5 && (q.1 - p.1).abs() < 0.01;
        of.push(Some(planes.iter().position(same).unwrap_or_else(|| {
            planes.push(p);
            planes.len() - 1
        })));
    }
    // The side with no face of its own goes with the one before it.
    let Some(first) = of.iter().position(Option::is_some) else { return Ok(None) };
    let mut last = of[first];
    for i in 0..n {
        let k = (first + i) % n;
        if of[k].is_none() {
            of[k] = last;
        }
        last = of[k];
    }
    let of: Vec<usize> = of.into_iter().flatten().collect();
    let mut points: Vec<Vec3> = ring.iter().map(|v| at[*v as usize]).collect();
    // Where the plane changes, as the corner it changes at.
    let turns: Vec<(usize, [usize; 2])> = (0..n).filter(|i| of[(i + n - 1) % n] != of[*i]).map(|i| (i, [of[(i + n - 1) % n], of[i]])).collect();
    let pair = |p: &[usize; 2]| if p[0] < p[1] { [p[0], p[1]] } else { [p[1], p[0]] };
    let mut across: HashMap<[usize; 2], Vec<usize>> = HashMap::new();
    turns.iter().for_each(|(i, p)| across.entry(pair(p)).or_default().push(*i));
    let mut chords: Vec<[u32; 2]> = vec![];
    let mut straight = false;
    if turns.is_empty() {
    } else if across.values().all(|l| l.len() == 2) {
        chords.extend(across.values().map(|l| [l[0] as u32, l[1] as u32]));
        chords.sort_unstable();
    } else if across.values().all(|l| l.len() == 1) && planes.len() >= 3 {
        let ([a, da], [b, db], [c, dc]) = ([planes[0].0, [planes[0].1; 3]], [planes[1].0, [planes[1].1; 3]], [planes[2].0, [planes[2].1; 3]]);
        let det = dot(&a, &cross(&b, &c));
        let (u, v, w) = (cross(&b, &c), cross(&c, &a), cross(&a, &b));
        let p: Vec3 = std::array::from_fn(|k| (da[0] * u[k] + db[0] * v[k] + dc[0] * w[k]) / det);
        let flat: Vec<Vec2> = points.iter().map(|q| [q[0], q[1]]).collect();
        straight = det.abs() < 1e-6 || planes.iter().any(|q| (dot(&q.0, &p) - q.1).abs() > 0.01) || !inside2(&[p[0], p[1]], &flat);
        if !straight {
            points.push(p);
            chords.extend(turns.iter().map(|(i, _)| [*i as u32, n as u32]));
        }
    } else {
        straight = true;
    }
    let flat: Vec<Vec2> = points.iter().map(|q| [q[0], q[1]]).collect();
    let mut segments: Vec<[u32; 2]> = (0..n as u32).map(|i| [i, (i + 1) % n as u32]).collect();
    segments.extend(&chords);
    let cut = triangulate(&flat, &segments, "can't close the hole")?;
    let edge_ring = &flat[..n];
    let tris: Vec<[u32; 3]> = cut
        .tris
        .into_iter()
        .filter(|t| {
            let [a, b, c] = t.map(|i| flat[i as usize]);
            orient(&a, &b, &c) > 1e-9 && inside2(&[(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0], edge_ring)
        })
        .collect();
    // Each triangle's plane, from the ring inward, never over a line where two planes meet.
    let fixed: HashSet<[u32; 2]> = chords.iter().map(|[a, b]| [*a.min(b), *a.max(b)]).collect();
    let mut beside: HashMap<[u32; 2], Vec<usize>> = HashMap::new();
    let sides = |t: &[u32; 3]| [0, 1, 2].map(|k| [t[k].min(t[(k + 1) % 3]), t[k].max(t[(k + 1) % 3])]);
    tris.iter().enumerate().for_each(|(i, t)| sides(t).into_iter().for_each(|e| beside.entry(e).or_default().push(i)));
    let mut plane: Vec<Option<usize>> = vec![None; tris.len()];
    let mut todo = vec![];
    for (i, mine) in of.iter().enumerate() {
        let j = (i + 1) % n;
        for t in beside.get(&[i.min(j) as u32, i.max(j) as u32]).into_iter().flatten() {
            if plane[*t].is_none() {
                plane[*t] = Some(*mine);
                todo.push(*t);
            }
        }
    }
    while let Some(t) = todo.pop() {
        for e in sides(&tris[t]).into_iter().filter(|e| !fixed.contains(e)) {
            for u in &beside[&e] {
                if plane[*u].is_none() {
                    plane[*u] = plane[t];
                    todo.push(*u);
                }
            }
        }
    }
    let mut out = vec![];
    for (t, p) in tris.iter().zip(plane) {
        let Some(p) = p else { return Ok(None) };
        let q = t.map(|i| points[i as usize]);
        let m = [(q[0][0] + q[1][0] + q[2][0]) / 3.0, (q[0][1] + q[1][1] + q[2][1]) / 3.0];
        // The nearest face of that plane round the hole gives the looks; of any plane where none goes on under it.
        let near = (0..n).filter(|i| straight || of[*i] == p).filter_map(|i| owner[i].map(|t| (to_segment(&m, &flat[i], &flat[(i + 1) % n]).0, t)));
        let Some((_, looks)) = near.min_by(|a, b| a.0.total_cmp(&b.0)) else { return Ok(None) };
        let [a, b, c] = hm.tris[looks as usize].v.map(|v| [at[v as usize][0], at[v as usize][1]]);
        out.push((if orient(&a, &b, &c) < 0.0 { [q[0], q[2], q[1]] } else { q }, looks));
    }
    Ok(Some(out))
}
