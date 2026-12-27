// SPDX-License-Identifier: MIT
//! A part as a solid: its triangles in the ship's coordinates (feet), the tree that finds them, and what lies inside.
//!
//! The tree is the kept `Skin` of the part's mesh (geometry/walls.rs), so asking again costs nothing, and an edited part has
//! another. `skin_winding`, `skin_segment_hits`, `skin_ray_hit` and `skin_distance` there do the work.

use crate::build::hull::kernel::signed_volume;
use crate::checks::kept::{Kept, ALWAYS};
use crate::companion::OverlayMode;
use crate::format::errors::SohError;
use crate::format::part_types::{HULL, MESH};
use crate::format::parts::{Part, PartBody, PartId};
use crate::geometry::rasterise::{part_faces, Tri};
use crate::geometry::voids::{open_edges, welded_open_edges, WeldedOpenEdgesOpts};
use crate::geometry::walls::{boxes_meet, in_box, skin_distance, skin_of_faces, skin_winding, Skin, EXACT_BAND};
use crate::interior::cuts::hull_before_windows;
use crate::mesh::Mesh;
use crate::model::bodies::in_ship;
use crate::model::edit::State;
use crate::model::index::is_omitted;
use crate::rev::Rev;
use crate::vec3::{clamp01, cross, distance, distance2_to_segment, dot, scale, sub, unit_recip_or_zero, Bounds, Vec3};
use std::sync::Arc;

/// A part's faces as a solid. Cheap to copy.
#[derive(Clone)]
pub struct Solid {
    pub part: PartId,
    /// The part's own change number: an answer about two solids holds while both keep theirs.
    pub rev: Rev,
    /// In the ship's coordinates, as `model::bodies::in_ship` gives them.
    pub mesh: Arc<Mesh>,
    pub skin: Skin,
    pub box_: Bounds,
    /// No open edge once its corners are welded. One that isn't closed has no inside: `holds` is false everywhere, and its
    /// section is lines.
    pub closed: bool,
    /// Which way (b - a) x (c - a) of a triangle looks: 1 out of the solid, -1 into it, as the game winds its faces.
    out: f64,
}

/// Which parts are asked for when none are named.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Solids {
    /// For the join check and volumes: the Hull parts of the finished ship (`is_omitted` left out), open ones too, without panel lines and other
    /// overlays (`SurfaceEntry::overlays` of the companion, and what build/hull/overlay_follow.rs takes for one).
    Hulls,
    /// For a section: every Hull and Mesh part of the finished ship, open ones and overlays too.
    Built,
}

/// What a shape is asked once: whether its numbers are all finite, whether it is closed, and `Solid::out`.
#[derive(Clone, Copy)]
struct Facts {
    finite: bool,
    closed: bool,
    out: f64,
}

/// By the shape's number, so that paint asks nothing again.
static FACTS: Kept<Facts> = Kept::new(20_000);

/// With more open edges than this a part isn't looked at for edges that meet in a T (each is held against each): it is a sheet.
const T_EDGES_MAX: usize = 3000;

fn facts_of(m: &Arc<Mesh>) -> Facts {
    FACTS.get(m.shape.rev, ALWAYS).unwrap_or_else(|| {
        let finite = m.shape.pos.view().iter().all(|p| p.iter().all(|x| x.is_finite()));
        let open = if finite { welded_open_edges(m, &WeldedOpenEdgesOpts::default()).len() } else { usize::MAX };
        let volume = if finite { signed_volume(m) } else { 0.0 };
        let closed = volume != 0.0 && (open == 0 || open <= T_EDGES_MAX && open_edges(m).is_empty());
        let f = Facts { finite, closed, out: if volume < 0.0 { 1.0 } else { -1.0 } };
        FACTS.put(m.shape.rev, ALWAYS, f);
        f
    })
}

/// The faces a part shows: its own, or those of the state it is stored in (of its first with faces where that has none).
pub(super) fn shown_mesh(p: &Part) -> Option<&Arc<Mesh>> {
    part_faces(p).or_else(|| {
        let PartBody::State(s) = &p.body else { return None };
        let filled = || s.meshes.iter().filter(|m| m.mesh.faces() > 0);
        filled().find(|m| m.state == s.current).or_else(|| filled().next()).map(|m| &m.mesh)
    })
}

/// None for a part with no faces, or with a corner that is nowhere.
/// A hull that a window or a door opened is taken as it was before that.
fn solid_of(on: &State, p: &Part) -> Result<Option<Solid>, SohError> {
    let own = || Some(in_ship(p, shown_mesh(p)?));
    let mesh = if p.ty == HULL { hull_before_windows(on, p.id)?.or_else(own) } else { own() };
    Ok(mesh.and_then(|m| Solid::of_mesh(p.id, p.rev, m)))
}

impl Solid {
    /// Faces that are in the ship's coordinates already.
    pub(crate) fn of_mesh(part: PartId, rev: Rev, mesh: Arc<Mesh>) -> Option<Solid> {
        let facts = facts_of(&mesh);
        let skin = skin_of_faces(&mesh).filter(|_| facts.finite)?;
        let at = |k: usize| skin.node.get(k).copied();
        let box_ = Bounds { min: [at(0)?, at(1)?, at(2)?], max: [at(3)?, at(4)?, at(5)?] };
        Some(Solid { part, rev, mesh, skin, box_, closed: facts.closed, out: facts.out })
    }
}

/// The solids of a ship, in file order; those with no faces are left out.
pub fn solids_of(on: &State, which: Solids) -> Result<Vec<Solid>, SohError> {
    let marks = on.companion().surface.as_ref().and_then(|s| s.overlays.as_ref());
    // Of the Hull parts only those marked so are overlays (texture/overlay_parts.rs).
    let laid = |id: PartId| marks.is_some_and(|m| m.get(&id) == Some(&OverlayMode::Follow));
    let wanted = |p: &Part| match which {
        Solids::Hulls => p.ty == HULL && !laid(p.id),
        Solids::Built => matches!(p.ty, HULL | MESH),
    };
    on.design().parts.iter().filter(|p| !is_omitted(p) && wanted(p)).filter_map(|p| solid_of(on, p).transpose()).collect()
}

/// The parts named, in that order, each once. Any part with faces of its own or of a state will do (a door, gear or a lift in
/// the state it is stored in). Refused in the words "there is no part 12 in this design" and "part 12 has no faces".
pub fn solids_named(on: &State, parts: &[PartId]) -> Result<Vec<Solid>, SohError> {
    let mut out: Vec<Solid> = Vec::with_capacity(parts.len());
    for id in parts {
        if out.iter().any(|s| s.part == *id) {
            continue;
        }
        let Some(p) = on.design().parts.held(*id) else { return Err(SohError::new(format!("there is no part {id} in this design"))) };
        out.push(solid_of(on, p)?.ok_or_else(|| SohError::new(format!("part {id} has no faces")))?);
    }
    Ok(out)
}

impl Solid {
    /// Whether a point lies inside; one on the surface may be either. Always false for a solid that isn't closed.
    pub fn holds(&self, p: &Vec3) -> bool {
        if !self.closed || !in_box(self.box_, p, None) {
            return false;
        }
        let near = skin_winding(&self.skin, p, false).abs();
        (if (near - 0.5).abs() < EXACT_BAND { skin_winding(&self.skin, p, true).abs() } else { near }) > 0.5
    }

    /// How far a point is from the surface, in feet: below 0 inside a closed solid, 0 on it. Never less than `-up_to` nor more
    /// than `up_to`, which bounds the search.
    pub fn off(&self, p: &Vec3, up_to: f64) -> f64 {
        let far = skin_distance(&self.skin, p, up_to);
        if self.holds(p) { -far } else { far }
    }

    /// A triangle by its number, which is its place among all the mesh's triangles.
    pub(crate) fn tri(&self, i: u32) -> Tri {
        let x = &self.skin.tri[i as usize * 9..][..9];
        [[x[0], x[1], x[2]], [x[3], x[4], x[5]], [x[6], x[7], x[8]]]
    }

    /// The unit normal of a triangle, out of the solid; zeros for one with no area.
    pub(crate) fn outward(&self, i: u32) -> Vec3 {
        let [a, b, c] = self.tri(i);
        scale(&unit_recip_or_zero(&cross(&sub(&b, &a), &sub(&c, &a))), self.out)
    }

    /// The edge of a triangle that a point on it lies on: from which corner, and how far along to the next as a share.
    pub(super) fn edge_at(&self, i: u32, p: &Vec3) -> (usize, f64) {
        let t = self.tri(i);
        let mut best = (0, f64::INFINITY);
        for k in 0..3 {
            let d = distance2_to_segment(p, &t[k], &t[(k + 1) % 3]);
            if d < best.1 {
                best = (k, d);
            }
        }
        let k = best.0;
        let along = sub(&t[(k + 1) % 3], &t[k]);
        let whole = dot(&along, &along);
        (k, if whole > 0.0 { clamp01(dot(&sub(p, &t[k]), &along) / whole) } else { 0.0 })
    }

    /// A node of the tree: its box, with the triangles of a leaf or the two nodes below it.
    pub(crate) fn node(&self, n: u32) -> (Bounds, Result<&[i32], [u32; 2]>) {
        // Its numbers are written at walls.rs `SkinData`.
        const NUMBERS: usize = 13;
        let n = n as usize;
        let b = &self.skin.node[n * NUMBERS..][..6];
        let (from, count) = (self.skin.kids[n * 2], self.skin.kids[n * 2 + 1]);
        let below = if from < 0 { Err([n as u32 + 1, count as u32]) } else { Ok(&self.skin.order[from as usize..(from + count) as usize]) };
        (Bounds { min: [b[0], b[1], b[2]], max: [b[3], b[4], b[5]] }, below)
    }

    /// Every triangle whose box comes within `apart` of a box.
    pub(crate) fn near(&self, area: Bounds, apart: f64, mut found: impl FnMut(u32)) {
        let mut todo = vec![0];
        while let Some(n) = todo.pop() {
            let (b, below) = self.node(n);
            if !boxes_meet(b, area, Some(apart)) {
                continue;
            }
            match below {
                Err([left, right]) => todo.extend([right, left]),
                Ok(tris) => tris.iter().map(|i| *i as u32).filter(|i| boxes_meet(self.tri_box(*i), area, Some(apart))).for_each(&mut found),
            }
        }
    }

    /// Every triangle of this solid with every one of another whose boxes come within `apart` of each other.
    pub(crate) fn pairs(&self, other: &Solid, apart: f64, mut found: impl FnMut(u32, u32)) {
        let mut todo = vec![(0, 0)];
        while let Some((m, n)) = todo.pop() {
            let ((a, own), (b, theirs)) = (self.node(m), other.node(n));
            if !boxes_meet(a, b, Some(apart)) {
                continue;
            }
            match (own, theirs) {
                (Ok(own), Ok(theirs)) => {
                    for i in own.iter().map(|i| *i as u32) {
                        let area = self.tri_box(i);
                        theirs.iter().map(|j| *j as u32).filter(|j| boxes_meet(other.tri_box(*j), area, Some(apart))).for_each(|j| found(i, j));
                    }
                }
                // The larger of the two is taken apart.
                (Err([left, right]), theirs) if theirs.is_ok() || distance(&a.min, &a.max) >= distance(&b.min, &b.max) => todo.extend([(right, n), (left, n)]),
                (_, Err([left, right])) => todo.extend([(m, right), (m, left)]),
                (Err(_), Ok(_)) => {}
            }
        }
    }

    pub(crate) fn tri_box(&self, i: u32) -> Bounds {
        let [a, b, c] = self.tri(i);
        Bounds { min: std::array::from_fn(|k| a[k].min(b[k]).min(c[k])), max: std::array::from_fn(|k| a[k].max(b[k]).max(c[k])) }
    }
}
