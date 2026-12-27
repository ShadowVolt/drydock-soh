// SPDX-License-Identifier: MIT
//! Hull-wrap generator: builds a closed, editable `Drawing::Form` Hull part that wraps all (or selected) rooms
//! in a design with outward wall clearance, tapered nose/tail caps, and rounded chines.

use super::contents::own_parts;
use super::given::RoomRef;
use super::read::{found_rooms, FoundRoom};
use super::work::room_key;
use crate::build::fresh_look::{all_plain, on_hull_material};
use crate::build::hull::boolean::{boolean_joined, BooleanMode, BooleanOptions};
use crate::build::hull::conform::ClosestSurface;
use crate::build::hull::decimate::{decimate_faces, DecimateOptions, DecimateTarget};
use crate::build::hull::kernel::{faces_from_corners, signed_volume, to_mesh, Corner, Poly};
use crate::build::hull::push_pull::offset_directions;
use crate::build::hull::rings::form_mesh;
use crate::build::hull::slice::json_text;
use crate::build::new_part::{new_part, NewPartOptions, PartGeometry};
use crate::build::rooms::group_text;
use crate::companion::drawings::{with_drawing, Drawing, FormDrawing, FormEnds, FormSection};
use crate::companion::part_names::{set_part_name, trimmed_part_name};
use crate::companion::{Axis, Companion, RoomRecord, Space, Text, Walked};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{MESH, ROOM, ROOM_VOID};
use crate::format::parts::PartId;
use crate::geometry::normals::{smooth_normals, SmoothNormalsOpts};
use crate::geometry::rasterise::{mesh_tris, part_faces};
use crate::geometry::voids::open_edges;
use crate::given::TypeOrName;
use crate::js::json::Map;
use crate::js::map::JsSet;
use crate::mesh::Mesh;
use crate::model::args::FromValue;
use crate::model::commands::add_part;
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::identity;
use crate::model::names::check_options;
use crate::planned::Makers;
use crate::vec3::{add, add_scaled, box_of, cross, length, sub, unit_div_over, Vec3};
use crate::wire::Value;
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

const DEFAULT_PADDING_FT: f64 = 0.75;
const MIN_PADDING_FT: f64 = 0.05;
const MAX_PADDING_FT: f64 = 20.0;
const DEFAULT_SECTIONS: usize = 7;
const MIN_SECTIONS: usize = 3;
const MAX_SECTIONS: usize = 15;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("wrapHull", |a, _| {
        let rooms = a.typed_or_none(0, "wrapHull: rooms")?;
        let opts = a.typed_or_default(1, "wrapHull: opts")?;
        Ok(Arc::new(WrapHull { rooms, opts }))
    });
}

fn refuse<T>(message: &str) -> Result<T, SohError> {
    Err(SohError::new(format!("{message}. Nothing was changed.")))
}

/// How WrapHull builds the enclosing hull.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum WrapStyle {
    /// Editable multi-section Loft form following the rooms' (X, Z) envelope along Y.
    #[default]
    Loft,
    /// Tight shrinkwrapped closed mesh hugging concave/asymmetric room layouts, followed by decimation.
    Shrinkwrap,
}

/// Options for wrapping rooms in an editable `Drawing::Form` Hull or shrinkwrapped Hull mesh.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct WrapHullOptions {
    /// Outward wall clearance in feet (default 0.75 ft; must be > 0.05 and <= 20.0).
    pub padding_ft: Option<f64>,
    /// Number of cross-section stations along Y for Loft style (default 7; clamped to 3..=15).
    pub sections: Option<usize>,
    /// Wrap style: "loft" (default) or "shrinkwrap".
    pub style: Option<WrapStyle>,
    /// Use flat color with 0 palette slots (default true); false applies the hull material.
    pub flat_color: Option<bool>,
    /// Optional display name for the new Hull part.
    pub name: Option<Text>,
}

/// Builds a closed `Drawing::Form` Hull wrapping `rooms` (or all rooms in the ship when omitted or empty).
#[derive(Clone)]
pub struct WrapHull {
    pub rooms: Option<Vec<RoomRef>>,
    pub opts: WrapHullOptions,
}

// ------------------------------------------------------------------ room geometry collection

fn space_part_ids(s: &Space, out: &mut BTreeSet<PartId>) {
    match s {
        Space::Parts(ids) => out.extend(ids.iter().copied()),
        Space::Fit { of, .. } | Space::Filled { of, .. } => out.extend(of.iter().copied()),
        _ => {}
    }
}

fn collect_tracked_room_parts(d: &Design, r: &RoomRecord, out: &mut BTreeSet<PartId>) {
    for id in own_parts(r) {
        if d.parts.held(id).is_some_and(|p| matches!(p.ty, ROOM | ROOM_VOID | MESH)) {
            out.insert(id);
        }
    }
    space_part_ids(&r.seen, out);
    if let Walked::Space(s) = &r.walked {
        space_part_ids(s, out);
    }
}

fn collect_found_room_parts(d: &Design, f: &FoundRoom, out: &mut BTreeSet<PartId>) {
    let mut groups: BTreeSet<String> = BTreeSet::new();
    for &id in &f.parts {
        out.insert(id);
        if let Some(p) = d.parts.held(id) {
            let g = group_text(p);
            if !g.is_empty() {
                groups.insert(g);
            }
        }
    }
    // Include visible Room wall parts sharing the same group as the found room's walkable voids.
    if !groups.is_empty() {
        for p in d.parts.iter().filter(|p| p.ty == ROOM) {
            let g = group_text(p);
            if groups.contains(&g) {
                out.insert(p.id);
            }
        }
    }
}

fn resolve_room_parts(d: &Arc<Design>, c: &Arc<Companion>, found: &[FoundRoom], rref: &RoomRef, out: &mut BTreeSet<PartId>) -> Result<(), SohError> {
    if let Ok(key) = room_key(c, rref) {
        if let Some(rec) = c.rooms.as_ref().and_then(|e| e.rooms.get(&key)) {
            collect_tracked_room_parts(d, rec, out);
            return Ok(());
        }
    }
    match rref {
        RoomRef::Key(k) => {
            if let Some(e) = &c.rooms {
                if let Some((_, rec)) = e.rooms.iter().find(|(_, r)| r.name == *k) {
                    collect_tracked_room_parts(d, rec, out);
                    return Ok(());
                }
                let lower = k.to_string().to_lowercase();
                let ci: Vec<_> = e.rooms.iter().filter(|(_, r)| r.name.to_string().to_lowercase() == lower).collect();
                if ci.len() == 1 {
                    collect_tracked_room_parts(d, ci[0].1, out);
                    return Ok(());
                }
            }
            let lower = k.to_string().to_lowercase();
            let matched = found.iter().find(|f| f.name == *k).or_else(|| {
                let ci_f: Vec<_> = found.iter().filter(|f| f.name.to_string().to_lowercase() == lower).collect();
                (ci_f.len() == 1).then(|| ci_f[0])
            });
            if let Some(f) = matched {
                collect_found_room_parts(d, f, out);
                return Ok(());
            }
            refuse(&format!("can't wrap hull: there is no room {k} in this ship"))
        }
        RoomRef::Part(id) => {
            if let Some(f) = found.iter().find(|f| f.parts.contains(id)) {
                collect_found_room_parts(d, f, out);
                return Ok(());
            }
            if let Some(p) = d.parts.held(*id).filter(|p| matches!(p.ty, ROOM | ROOM_VOID)) {
                let g = group_text(p);
                out.insert(*id);
                if !g.is_empty() {
                    for q in d.parts.iter().filter(|q| matches!(q.ty, ROOM | ROOM_VOID) && group_text(q) == g) {
                        out.insert(q.id);
                    }
                }
                return Ok(());
            }
            refuse(&format!("can't wrap hull: part {id} does not belong to any room in this ship"))
        }
    }
}

fn collect_room_part_ids(d: &Arc<Design>, c: &Arc<Companion>, rooms: Option<&[RoomRef]>) -> Result<BTreeSet<PartId>, SohError> {
    let found = found_rooms(d, c);
    let mut part_ids: BTreeSet<PartId> = BTreeSet::new();

    match rooms {
        Some(list) if !list.is_empty() => {
            for rref in list {
                resolve_room_parts(d, c, &found, rref, &mut part_ids)?;
            }
        }
        _ => {
            if let Some(e) = &c.rooms {
                for rec in e.rooms.values() {
                    collect_tracked_room_parts(d, rec, &mut part_ids);
                }
            }
            for f in &found {
                collect_found_room_parts(d, f, &mut part_ids);
            }
        }
    }

    if part_ids.is_empty() {
        return refuse("can't wrap hull: the design has no rooms to wrap");
    }
    Ok(part_ids)
}

fn collect_room_triangles(d: &Arc<Design>, c: &Arc<Companion>, rooms: Option<&[RoomRef]>) -> Result<Vec<[Vec3; 3]>, SohError> {
    let part_ids = collect_room_part_ids(d, c, rooms)?;

    let mut tris: Vec<[Vec3; 3]> = vec![];
    for id in part_ids {
        let Some(p) = d.parts.held(id) else { continue };
        let Some(m) = part_faces(p) else { continue };
        tris.extend(mesh_tris(m));
    }

    if tris.is_empty() {
        return refuse("can't wrap hull: the selected rooms have no faces to wrap");
    }
    Ok(tris)
}

// ------------------------------------------------------------------ cross-section slab math

#[derive(Clone, Copy, Debug)]
struct XzBox {
    x_min: f64,
    x_max: f64,
    z_min: f64,
    z_max: f64,
}

impl XzBox {
    fn from_point(x: f64, z: f64) -> Self {
        Self { x_min: x, x_max: x, z_min: z, z_max: z }
    }

    fn include(&mut self, x: f64, z: f64) {
        self.x_min = self.x_min.min(x);
        self.x_max = self.x_max.max(x);
        self.z_min = self.z_min.min(z);
        self.z_max = self.z_max.max(z);
    }

    fn union(self, other: Self) -> Self {
        Self {
            x_min: self.x_min.min(other.x_min),
            x_max: self.x_max.max(other.x_max),
            z_min: self.z_min.min(other.z_min),
            z_max: self.z_max.max(other.z_max),
        }
    }

    fn lerp(self, other: Self, t: f64) -> Self {
        let mix = |a: f64, b: f64| a + (b - a) * t;
        Self {
            x_min: mix(self.x_min, other.x_min),
            x_max: mix(self.x_max, other.x_max),
            z_min: mix(self.z_min, other.z_min),
            z_max: mix(self.z_max, other.z_max),
        }
    }

    fn padded(self, pad: f64) -> Self {
        Self {
            x_min: self.x_min - pad,
            x_max: self.x_max + pad,
            z_min: self.z_min - pad,
            z_max: self.z_max + pad,
        }
    }

    fn inset(self, amount: f64) -> Self {
        let w = self.x_max - self.x_min;
        let h = self.z_max - self.z_min;
        let dx = amount.min(w * 0.2).max(0.0);
        let dz = amount.min(h * 0.2).max(0.0);
        Self {
            x_min: self.x_min + dx,
            x_max: self.x_max - dx,
            z_min: self.z_min + dz,
            z_max: self.z_max - dz,
        }
    }
}

/// Computes the exact `(x, z)` bounds of all parts of `tris` lying within `y_lo <= y <= y_hi`.
fn slab_xz_bounds(tris: &[[Vec3; 3]], y_lo: f64, y_hi: f64) -> Option<XzBox> {
    let mut acc: Option<XzBox> = None;
    let mut push = |x: f64, z: f64| match &mut acc {
        Some(b) => b.include(x, z),
        None => acc = Some(XzBox::from_point(x, z)),
    };

    for tri in tris {
        let t_min = tri[0][1].min(tri[1][1]).min(tri[2][1]);
        let t_max = tri[0][1].max(tri[1][1]).max(tri[2][1]);
        if t_max < y_lo || t_min > y_hi {
            continue;
        }
        for p in tri {
            if p[1] >= y_lo && p[1] <= y_hi {
                push(p[0], p[2]);
            }
        }
        for k in 0..3 {
            let u = &tri[k];
            let v = &tri[(k + 1) % 3];
            let dy = v[1] - u[1];
            if dy.abs() < 1e-12 {
                continue;
            }
            for &plane in &[y_lo, y_hi] {
                if (u[1] - plane) * (v[1] - plane) < 0.0 {
                    let t = (plane - u[1]) / dy;
                    push(u[0] + t * (v[0] - u[0]), u[2] + t * (v[2] - u[2]));
                }
            }
        }
    }
    acc
}

/// Builds a rounded 4-corner `FormSection` on `Axis::Y` with canonical CCW corner order
/// (`[x_min, z_min] -> [x_min, z_max] -> [x_max, z_max] -> [x_max, z_min]`) so `rings.rs` produces
/// positive signed volume natively.
fn make_section(index: usize, y: f64, b: XzBox, pad: f64) -> FormSection {
    let w = b.x_max - b.x_min;
    let h = b.z_max - b.z_min;
    // Clamp fillet radius <= 0.8 * pad and <= 22% of each side so room corners keep >= 0.98 * pad clearance.
    let r = (pad * 0.8).min(w * 0.22).min(h * 0.22).max(0.0);
    FormSection {
        id: Text::from(format!("s{}", index + 1)),
        at: y,
        places: vec![
            [b.x_min, y, b.z_min],
            [b.x_min, y, b.z_max],
            [b.x_max, y, b.z_max],
            [b.x_max, y, b.z_min],
        ],
        radii: vec![r; 4],
        extra: None,
    }
}

fn build_wrap_form(tris: &[[Vec3; 3]], pad: f64, n_sections: usize) -> FormDrawing {
    let mut y_min = f64::INFINITY;
    let mut y_max = f64::NEG_INFINITY;
    let mut global_xz: Option<XzBox> = None;
    for tri in tris {
        for p in tri {
            y_min = y_min.min(p[1]);
            y_max = y_max.max(p[1]);
            match &mut global_xz {
                Some(b) => b.include(p[0], p[2]),
                None => global_xz = Some(XzBox::from_point(p[0], p[2])),
            }
        }
    }
    let global_xz = global_xz.expect("tris is non-empty");
    let n = n_sections.clamp(MIN_SECTIONS, MAX_SECTIONS);
    let y_span = y_max - y_min;

    let stations: Vec<(f64, XzBox)> = if y_span < 1e-3 {
        // Degenerate flat room in Y: evenly space stations across [y_min - pad, y_max + pad].
        let padded = global_xz.padded(pad);
        let y_start = y_min - pad;
        let y_end = y_max + pad;
        (0..n)
            .map(|i| {
                let t = i as f64 / (n - 1) as f64;
                let y = y_start + (y_end - y_start) * t;
                let b = if i == 0 || i + 1 == n { padded.inset(0.25 * pad) } else { padded };
                (y, b)
            })
            .collect()
    } else if n == 3 {
        let padded = global_xz.padded(pad);
        let cap = padded.inset(0.25 * pad);
        vec![(y_min - pad, cap), (0.5 * (y_min + y_max), padded), (y_max + pad, cap)]
    } else {
        // N >= 4: 2 tapered end caps at y_min - pad / y_max + pad + (N - 2) interior stations across [y_min, y_max].
        let m = n - 2;
        let ys: Vec<f64> = (0..m).map(|i| y_min + y_span * (i as f64 / (m - 1) as f64)).collect();

        // Compute bounds for each interior interval [ys[k], ys[k+1]] expanded by `pad` along Y so
        // adjacent room steps never undercut diagonal clearance.
        let mut intervals: Vec<Option<XzBox>> = (0..m - 1)
            .map(|k| slab_xz_bounds(tris, ys[k] - pad, ys[k + 1] + pad))
            .collect();

        // Fill any empty gap intervals by interpolating between nearest non-empty neighbors.
        let filled: Vec<XzBox> = (0..intervals.len())
            .map(|k| {
                if let Some(b) = intervals[k] {
                    return b;
                }
                let left = (0..k).rev().find_map(|i| intervals[i].map(|b| (i, b)));
                let right = (k + 1..intervals.len()).find_map(|i| intervals[i].map(|b| (i, b)));
                match (left, right) {
                    (Some((li, lb)), Some((ri, rb))) => lb.lerp(rb, (k - li) as f64 / (ri - li) as f64),
                    (Some((_, lb)), None) => lb,
                    (None, Some((_, rb))) => rb,
                    (None, None) => global_xz,
                }
            })
            .collect();
        intervals.clear();

        // Assign each interior station the union of its adjacent interval boxes (padded outward by `pad`),
        // guaranteeing linear interpolation between consecutive stations strictly encloses all room triangles.
        let interior: Vec<XzBox> = (0..m)
            .map(|i| {
                let b = match (i.checked_sub(1).map(|k| filled[k]), (i < filled.len()).then(|| filled[i])) {
                    (Some(a), Some(b)) => a.union(b),
                    (Some(a), None) => a,
                    (None, Some(b)) => b,
                    (None, None) => global_xz,
                };
                b.padded(pad)
            })
            .collect();

        let mut out = Vec::with_capacity(n);
        out.push((y_min - pad, interior[0].inset(0.35 * pad)));
        for i in 0..m {
            out.push((ys[i], interior[i]));
        }
        out.push((y_max + pad, interior[m - 1].inset(0.35 * pad)));
        out
    };

    let sections: Vec<FormSection> = stations.into_iter().enumerate().map(|(i, (y, b))| make_section(i, y, b, pad)).collect();
    FormDrawing {
        axis: Axis::Y,
        frame: identity(),
        corners: vec!["c1".into(), "c2".into(), "c3".into(), "c4".into()],
        half: false,
        sections,
        smooth: false,
        ends: FormEnds::Both,
        holes: vec![],
        steps: vec![],
        print: Default::default(),
        extra: None,
    }
}

// ------------------------------------------------------------------ Shrinkwrap / Tight-wrap builder

/// Returns a copy of `m` oriented outward (`signed_volume > 0`) as a triangle mesh suitable for `offset_directions`.
fn orient_outward(m: &Arc<Mesh>) -> Result<Arc<Mesh>, SohError> {
    let flip = signed_volume(m) < 0.0;
    let mut polys: Vec<Poly> = Vec::new();
    for tri in mesh_tris(m) {
        // `mesh_tris` is clockwise seen from outside when signed_volume > 0; `faces_from_corners` expects CCW.
        let [p0, p1, p2] = if flip { [tri[0], tri[1], tri[2]] } else { [tri[0], tri[2], tri[1]] };
        let raw_n = cross(&sub(&p1, &p0), &sub(&p2, &p0));
        let Some(n) = unit_div_over(&raw_n, length(&raw_n), 1e-12) else { continue };
        let c = |p: Vec3| Corner { pos: p, uv: [p[0] * 0.25, p[1] * 0.25], normal: n, extra: vec![0] };
        polys.push(Poly { corners: vec![c(p0), c(p1), c(p2)], attr: vec![0] });
    }
    faces_from_corners(&polys, "wrapHull")
}

/// Expands a closed outward-facing solid `m` uniformly outward by `pad` feet using exact mitered
/// face offsets (`offset_directions`), falling back to area-weighted vertex normal offsets if a
/// vertex meets at an overly sharp crease.
fn expand_solid(m: &Arc<Mesh>, pad: f64) -> Result<Arc<Mesh>, SohError> {
    let outward = orient_outward(m)?;
    let hm = to_mesh(&outward);
    let all: JsSet<u32> = (0..hm.tris.len() as u32).collect();
    let moved_pos: Vec<Vec3> = match offset_directions(&hm, &all, pad, "wrapHull") {
        Ok(dirs) => (0..hm.pos.len())
            .map(|i| match dirs.get(&(i as u32)) {
                Some(d) => add(&hm.pos[i], d),
                None => hm.pos[i],
            })
            .collect(),
        Err(_) => {
            let mut sums = vec![[0.0; 3]; hm.pos.len()];
            for t in &hm.tris {
                let [a, b, c] = [hm.pos[t.v[0] as usize], hm.pos[t.v[1] as usize], hm.pos[t.v[2] as usize]];
                let n = cross(&sub(&c, &a), &sub(&b, &a));
                for &vi in &t.v {
                    sums[vi as usize] = add(&sums[vi as usize], &n);
                }
            }
            hm.pos
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let s = &sums[i];
                    unit_div_over(s, length(s), 1e-12).map_or(*p, |n| add_scaled(p, &n, pad))
                })
                .collect()
        }
    };

    let mut polys: Vec<Poly> = Vec::with_capacity(hm.tris.len());
    for t in &hm.tris {
        // `hm.tris` is stored clockwise; pass CCW to `faces_from_corners`.
        let p0 = moved_pos[t.v[0] as usize];
        let p1 = moved_pos[t.v[2] as usize];
        let p2 = moved_pos[t.v[1] as usize];
        let raw_n = cross(&sub(&p1, &p0), &sub(&p2, &p0));
        let Some(n) = unit_div_over(&raw_n, length(&raw_n), 1e-12) else { continue };
        let c = |p: Vec3| Corner { pos: p, uv: [p[0] * 0.25, p[1] * 0.25], normal: n, extra: vec![0] };
        polys.push(Poly { corners: vec![c(p0), c(p1), c(p2)], attr: vec![0] });
    }
    faces_from_corners(&polys, "wrapHull")
}

/// Appends the triangles of two disjoint closed meshes into one mesh.
fn combine_disjoint(a: &Arc<Mesh>, b: &Arc<Mesh>) -> Result<Arc<Mesh>, SohError> {
    let mut polys: Vec<Poly> = Vec::new();
    for m in [a, b] {
        for tri in mesh_tris(m) {
            let [p0, p1, p2] = [tri[0], tri[2], tri[1]];
            let raw_n = cross(&sub(&p1, &p0), &sub(&p2, &p0));
            let Some(n) = unit_div_over(&raw_n, length(&raw_n), 1e-12) else { continue };
            let c = |p: Vec3| Corner { pos: p, uv: [p[0] * 0.25, p[1] * 0.25], normal: n, extra: vec![0] };
            polys.push(Poly { corners: vec![c(p0), c(p1), c(p2)], attr: vec![0] });
        }
    }
    faces_from_corners(&polys, "wrapHull")
}

fn boxes_overlap(a: &Arc<Mesh>, b: &Arc<Mesh>) -> bool {
    let (Some(ba), Some(bb)) = (box_of(a.shape.pos.view().iter()), box_of(b.shape.pos.view().iter())) else {
        return false;
    };
    const EPS: f64 = 1e-3;
    (0..3).all(|k| ba.min[k] <= bb.max[k] + EPS && ba.max[k] >= bb.min[k] - EPS)
}

/// Picks one closed solid per room (preferring its closed `ROOM` wall mesh for exact domes/cylinders/boxes,
/// falling back to closed `ROOM_VOID` solids when openings cut holes into the `ROOM` walls).
fn collect_room_solids(d: &Arc<Design>, c: &Arc<Companion>, rooms: Option<&[RoomRef]>) -> Result<Vec<Arc<Mesh>>, SohError> {
    let ids = collect_room_part_ids(d, c, rooms)?;
    // Group collected part IDs by room group / ownership so we don't duplicate Room + RoomVoid for the same room.
    let mut closed_rooms: Vec<(String, Arc<Mesh>)> = Vec::new();
    let mut closed_voids: Vec<(String, Arc<Mesh>)> = Vec::new();
    let mut closed_meshes: Vec<Arc<Mesh>> = Vec::new();

    for id in ids {
        let Some(p) = d.parts.held(id) else { continue };
        let Some(m) = part_faces(p) else { continue };
        if !open_edges(m).is_empty() || signed_volume(m).abs() < 1e-4 {
            continue;
        }
        let g = group_text(p);
        match p.ty {
            ROOM => closed_rooms.push((g, m.clone())),
            ROOM_VOID => closed_voids.push((g, m.clone())),
            MESH => closed_meshes.push(m.clone()),
            _ => {}
        }
    }

    let covered_groups: BTreeSet<String> = closed_rooms.iter().filter(|(g, _)| !g.is_empty()).map(|(g, _)| g.clone()).collect();
    let mut solids: Vec<Arc<Mesh>> = closed_rooms.into_iter().map(|(_, m)| m).collect();
    for (g, m) in closed_voids {
        if g.is_empty() || !covered_groups.contains(&g) {
            solids.push(m);
        }
    }
    if solids.is_empty() {
        solids = closed_meshes;
    }
    Ok(solids)
}

/// Builds a crisp, watertight tight-wrapped Hull by expanding each room's closed solid outward by `pad`
/// using exact mitered face offsets (`offset_directions`), boolean-unioning overlapping shells cleanly
/// with coplanar face merging (`boolean_joined`), and applying crease-angle smoothing.
/// Falls back to iterative shrinkwrap + decimate if the rooms have no closed solids.
fn build_tight_wrap_mesh(d: &Arc<Design>, c: &Arc<Companion>, rooms: Option<&[RoomRef]>, tris: &[[Vec3; 3]], pad: f64) -> Result<Arc<Mesh>, SohError> {
    let solids = collect_room_solids(d, c, rooms)?;
    if solids.is_empty() {
        let m = build_shrinkwrap_mesh(tris, pad)?;
        return Ok(smooth_normals(&m, &SmoothNormalsOpts::default()).unwrap_or(m));
    }

    let mut expanded: Vec<(Arc<Mesh>, Arc<Mesh>)> = Vec::with_capacity(solids.len());
    for raw in solids {
        if let Ok(exp) = expand_solid(&raw, pad) {
            if open_edges(&exp).is_empty() && signed_volume(&exp) > 0.0 {
                expanded.push((raw, exp));
            }
        }
    }
    if expanded.is_empty() {
        let m = build_shrinkwrap_mesh(tris, pad)?;
        return Ok(smooth_normals(&m, &SmoothNormalsOpts::default()).unwrap_or(m));
    }

    // Union largest solids first for numerical stability.
    expanded.sort_by(|a, b| signed_volume(&b.1).total_cmp(&signed_volume(&a.1)));
    let mut acc = expanded[0].1.clone();
    let mut pending: Vec<(Arc<Mesh>, Arc<Mesh>)> = expanded.into_iter().skip(1).collect();

    // Repeatedly union any solid overlapping `acc` (handles chains like Bridge -> Main Deck -> Engineering).
    loop {
        let mut progressed = false;
        let mut next_pending = Vec::new();
        for (raw, exp) in pending {
            if !boxes_overlap(&acc, &exp) {
                next_pending.push((raw, exp));
                continue;
            }
            let opts = BooleanOptions { new_faces: None, what: Some("wrapHull".to_owned()) };
            let merged = boolean_joined(&acc, &exp, BooleanMode::Union, &opts).or_else(|_| {
                // Retry with a 6 mm micro-offset if coplanar grazing edges caused a boolean refusal.
                let nudged = expand_solid(&raw, pad + 0.02)?;
                boolean_joined(&acc, &nudged, BooleanMode::Union, &opts)
            });
            match merged {
                Ok(res) if open_edges(&res.faces).is_empty() && signed_volume(&res.faces) > 0.0 => {
                    acc = res.faces;
                    progressed = true;
                }
                _ => {
                    // If union still fails, fall back cleanly to iterative shrinkwrap.
                    let m = build_shrinkwrap_mesh(tris, pad)?;
                    return Ok(smooth_normals(&m, &SmoothNormalsOpts::default()).unwrap_or(m));
                }
            }
        }
        pending = next_pending;
        if !progressed {
            break;
        }
    }

    // Any remaining solids are spatially disjoint from `acc`; include them as separate closed shells in the same Hull part.
    for (_, exp) in pending {
        acc = combine_disjoint(&acc, &exp)?;
    }

    Ok(smooth_normals(&acc, &SmoothNormalsOpts::default()).unwrap_or(acc))
}

/// Fallback: builds a closed, subdivided enclosing box, iteratively shrinkwraps it onto the room surfaces
/// at outward clearance `pad` with tangential Laplacian smoothing, and decimates flat stretches.
fn build_shrinkwrap_mesh(tris: &[[Vec3; 3]], pad: f64) -> Result<Arc<Mesh>, SohError> {
    let bounds = box_of(tris.iter().flatten()).ok_or_else(|| SohError::new("can't wrap hull: no room geometry"))?;
    let margin = pad + 1.5;
    let lo = [bounds.min[0] - margin, bounds.min[1] - margin, bounds.min[2] - margin];
    let hi = [bounds.max[0] + margin, bounds.max[1] + margin, bounds.max[2] + margin];
    let span = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    let max_span = span[0].max(span[1]).max(span[2]).max(1.0);
    let divs = |s: f64| ((s / (max_span / 14.0)).round() as usize).clamp(6, 16);
    let (nx, ny, nz) = (divs(span[0]), divs(span[1]), divs(span[2]));

    // Build unique boundary vertices of the (nx x ny x nz) box grid.
    let mut grid_id: HashMap<(usize, usize, usize), usize> = HashMap::new();
    let mut pos: Vec<Vec3> = Vec::new();
    let mut get_v = |ix: usize, iy: usize, iz: usize| -> usize {
        *grid_id.entry((ix, iy, iz)).or_insert_with(|| {
            let id = pos.len();
            pos.push([
                lo[0] + span[0] * (ix as f64 / nx as f64),
                lo[1] + span[1] * (iy as f64 / ny as f64),
                lo[2] + span[2] * (iz as f64 / nz as f64),
            ]);
            id
        })
    };

    // Outward clockwise quads (SOH winding: cross(c - a, b - a) points outward).
    let mut quads: Vec<[usize; 4]> = Vec::new();
    // +Z top (normal +Z): looking from +Z, clockwise is (x,y) -> (x,y+1) -> (x+1,y+1) -> (x+1,y)
    for ix in 0..nx {
        for iy in 0..ny {
            quads.push([get_v(ix, iy, nz), get_v(ix, iy + 1, nz), get_v(ix + 1, iy + 1, nz), get_v(ix + 1, iy, nz)]);
        }
    }
    // -Z bottom (normal -Z): reverse of +Z
    for ix in 0..nx {
        for iy in 0..ny {
            quads.push([get_v(ix, iy, 0), get_v(ix + 1, iy, 0), get_v(ix + 1, iy + 1, 0), get_v(ix, iy + 1, 0)]);
        }
    }
    // +X right (normal +X): looking from +X, clockwise is (y,z) -> (y+1,z) -> (y+1,z+1) -> (y,z+1)? Let's check cross(c-a, b-a):
    // a=(nx,iy,iz), b=(nx,iy,iz+1), c=(nx,iy+1,iz+1): (c-a)=(0,1,1), (b-a)=(0,0,1) => cross((0,1,1),(0,0,1)) = (1,0,0) = +X!
    for iy in 0..ny {
        for iz in 0..nz {
            quads.push([get_v(nx, iy, iz), get_v(nx, iy, iz + 1), get_v(nx, iy + 1, iz + 1), get_v(nx, iy + 1, iz)]);
        }
    }
    // -X left (normal -X): reverse of +X
    for iy in 0..ny {
        for iz in 0..nz {
            quads.push([get_v(0, iy, iz), get_v(0, iy + 1, iz), get_v(0, iy + 1, iz + 1), get_v(0, iy, iz + 1)]);
        }
    }
    // +Y fore (normal +Y): a=(ix,ny,iz), b=(ix+1,ny,iz), c=(ix+1,ny,iz+1): (c-a)=(1,0,1), (b-a)=(1,0,0) => cross((1,0,1),(1,0,0)) = (0,1,0) = +Y!
    for ix in 0..nx {
        for iz in 0..nz {
            quads.push([get_v(ix, ny, iz), get_v(ix + 1, ny, iz), get_v(ix + 1, ny, iz + 1), get_v(ix, ny, iz + 1)]);
        }
    }
    // -Y aft (normal -Y): reverse of +Y
    for ix in 0..nx {
        for iz in 0..nz {
            quads.push([get_v(ix, 0, iz), get_v(ix, 0, iz + 1), get_v(ix + 1, 0, iz + 1), get_v(ix + 1, 0, iz)]);
        }
    }

    // Build vertex adjacency for tangential smoothing.
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); pos.len()];
    for q in &quads {
        for k in 0..4 {
            let u = q[k];
            let v = q[(k + 1) % 4];
            if !adj[u].contains(&v) {
                adj[u].push(v);
            }
            if !adj[v].contains(&u) {
                adj[v].push(u);
            }
        }
    }

    let surface = ClosestSurface::from_tris(tris);
    let project_out = |p: &Vec3| -> Vec3 {
        let Some((q, _, _)) = surface.closest(p, f64::INFINITY) else { return *p };
        let diff = sub(p, &q);
        let d = length(&diff);
        if let Some(dir) = unit_div_over(&diff, d, 1e-9) {
            add_scaled(&q, &dir, pad)
        } else {
            *p
        }
    };

    // 5 iterations of shrink toward room surface + tangential Laplacian smoothing, keeping clearance >= pad.
    let mut next = pos.clone();
    for iter in 0..5 {
        let pull = if iter < 4 { 0.65 } else { 1.0 };
        for i in 0..pos.len() {
            let target = project_out(&pos[i]);
            next[i] = [
                pos[i][0] + (target[0] - pos[i][0]) * pull,
                pos[i][1] + (target[1] - pos[i][1]) * pull,
                pos[i][2] + (target[2] - pos[i][2]) * pull,
            ];
        }
        pos.copy_from_slice(&next);

        if iter < 4 {
            // Smooth tangentially and push back out to at least `pad` so vertices never dip inside rooms.
            for i in 0..pos.len() {
                if adj[i].is_empty() {
                    next[i] = pos[i];
                    continue;
                }
                let mut avg = [0.0; 3];
                for &nb in &adj[i] {
                    avg[0] += pos[nb][0];
                    avg[1] += pos[nb][1];
                    avg[2] += pos[nb][2];
                }
                let inv = 1.0 / adj[i].len() as f64;
                let relaxed = [
                    pos[i][0] + (avg[0] * inv - pos[i][0]) * 0.25,
                    pos[i][1] + (avg[1] * inv - pos[i][1]) * 0.25,
                    pos[i][2] + (avg[2] * inv - pos[i][2]) * 0.25,
                ];
                let Some((q, _, dist)) = surface.closest(&relaxed, f64::INFINITY) else {
                    next[i] = relaxed;
                    continue;
                };
                if dist < pad {
                    let diff = sub(&relaxed, &q);
                    if let Some(dir) = unit_div_over(&diff, length(&diff), 1e-9) {
                        next[i] = add_scaled(&q, &dir, pad);
                    } else {
                        next[i] = pos[i];
                    }
                } else {
                    next[i] = relaxed;
                }
            }
            pos.copy_from_slice(&next);
        }
    }

    // Build triangles with clean per-face normals.
    // `faces_from_corners` expects counter-clockwise polygons seen from outside (and stores them clockwise for the game).
    let mut polys: Vec<Poly> = Vec::with_capacity(quads.len() * 2);
    for &[a, b, c, d] in &quads {
        for [i0, i1, i2] in [[a, c, b], [a, d, c]] {
            let p0 = pos[i0];
            let p1 = pos[i1];
            let p2 = pos[i2];
            let raw_n = cross(&sub(&p1, &p0), &sub(&p2, &p0));
            let Some(n) = unit_div_over(&raw_n, length(&raw_n), 1e-12) else { continue };
            let make_c = |p: Vec3| Corner { pos: p, uv: [p[0] * 0.25, p[1] * 0.25], normal: n, extra: vec![0] };
            polys.push(Poly { corners: vec![make_c(p0), make_c(p1), make_c(p2)], attr: vec![0] });
        }
    }
    let raw_mesh = faces_from_corners(&polys, "wrapHull")?;

    // Decimate flat and near-flat triangles cleanly while preserving room clearance.
    let max_error_ft = (pad * 0.15).clamp(0.03, 0.25);
    let dec_opts = DecimateOptions {
        target: DecimateTarget::MaxErrorFt { max_error_ft },
        max_error_ft: None,
        crease_deg: None,
        locked: None,
    };
    let final_mesh = match decimate_faces(&raw_mesh, &dec_opts, "wrapHull") {
        Ok(dec) if dec.faces.faces() >= 4 => dec.faces,
        _ => raw_mesh,
    };
    Ok(final_mesh)
}

// ------------------------------------------------------------------ Op & FromValue

impl Op for WrapHull {
    fn label(&self) -> String {
        "Wrap Hull".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let pad = self.opts.padding_ft.unwrap_or(DEFAULT_PADDING_FT);
        if !pad.is_finite() || pad <= MIN_PADDING_FT || pad > MAX_PADDING_FT {
            return refuse(&format!("can't wrap hull: paddingFt must be greater than {MIN_PADDING_FT} and at most {MAX_PADDING_FT}"));
        }
        let sections = self.opts.sections.unwrap_or(DEFAULT_SECTIONS).clamp(MIN_SECTIONS, MAX_SECTIONS);
        let style = self.opts.style.unwrap_or(WrapStyle::Loft);
        let flat_color = self.opts.flat_color.unwrap_or(true);
        let name = trimmed_part_name(self.opts.name.as_ref()).map_err(|e| SohError::new(format!("can't wrap hull: {}. Nothing was changed.", e.message)))?;

        let d = before.design();
        let tris = collect_room_triangles(d, before.companion(), self.rooms.as_deref())?;
        let (built_faces, form_shape) = match style {
            WrapStyle::Loft => {
                let shape = build_wrap_form(&tris, pad, sections);
                let built = form_mesh(&shape)?;
                (built.faces, Some(shape))
            }
            WrapStyle::Shrinkwrap => (build_tight_wrap_mesh(d, before.companion(), self.rooms.as_deref(), &tris, pad)?, None),
        };
        let faces = if flat_color { all_plain(&built_faces) } else { on_hull_material(d, &built_faces) };
        let part = new_part(d, &TypeOrName::Name("Hull".into()), &PartGeometry::Faces { faces }, None, &NewPartOptions::default())?;
        let (design, told) = add_part(d, &part)?;
        let id = told.ids.as_ref().and_then(|ids| ids.added.first().copied());

        Ok(Made::new(design, told).recording(move |c, d_after| {
            let Some(id) = id else { return Ok(c) };
            let c = match form_shape {
                Some(shape) => with_drawing(&c, id, Some(Drawing::Form(shape)))?,
                None => c,
            };
            match name {
                Some(name) => set_part_name(&c, d_after, id, Some(&name)),
                None => Ok(c),
            }
        }))
    }
}

fn given<'v>(o: &'v Map, k: &str) -> Option<&'v Value> {
    o.get(k).filter(|v| !matches!(v, Value::Null | Value::Undef))
}

impl FromValue for WrapHullOptions {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        check_options(Some(v), &["paddingFt", "sections", "style", "flatColor", "name"], "the options", place, &[], None)?;
        let Value::Obj(o) = v else {
            return Ok(WrapHullOptions::default());
        };
        let padding_ft = match given(o, "paddingFt") {
            None => None,
            Some(Value::Num(x)) if x.is_finite() && *x > MIN_PADDING_FT && *x <= MAX_PADDING_FT => Some(*x),
            v => return Err(SohError::new(format!("{place}: paddingFt must be a number > {MIN_PADDING_FT} and <= {MAX_PADDING_FT}, got {}", json_text(v)))),
        };
        let sections = match given(o, "sections") {
            None => None,
            Some(Value::Num(x)) if x.is_finite() && x.fract() == 0.0 => Some((*x as i64).clamp(MIN_SECTIONS as i64, MAX_SECTIONS as i64) as usize),
            v => return Err(SohError::new(format!("{place}: sections must be a whole number, got {}", json_text(v)))),
        };
        let style = match given(o, "style") {
            None => None,
            Some(Value::Str(s)) if s.as_str() == "loft" => Some(WrapStyle::Loft),
            Some(Value::Str(s)) if s.as_str() == "shrinkwrap" => Some(WrapStyle::Shrinkwrap),
            v => return Err(SohError::new(format!("{place}: style must be 'loft' or 'shrinkwrap', got {}", json_text(v)))),
        };
        let flat_color = match given(o, "flatColor") {
            None => None,
            Some(Value::Bool(b)) => Some(*b),
            v => return Err(SohError::new(format!("{place}: flatColor must be true or false, got {}", json_text(v)))),
        };
        let name = given(o, "name").map(|n| Text::from_value(n, &format!("{place}: name"))).transpose()?;
        Ok(WrapHullOptions { padding_ft, sections, style, flat_color, name })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::fresh_look::is_plain;
    use crate::build::hull::forms::{form_state, FormState};
    use crate::build::hull::kernel::{closest_on_tri, signed_volume};
    use crate::build::rooms::list_mesh;
    use crate::checks::diagnostics_shape::shape_diagnostics;
    use crate::companion::drawings::drawing_of;
    use crate::companion::empty_companion;
    use crate::companion::part_names::part_name;
    use crate::format::design::DesignType;
    use crate::format::geometry::decode_face_attr;
    use crate::format::new_design::new_design;
    use crate::format::part_types::HULL;
    use crate::geometry::voids::open_edges;
    use crate::interior::make::{MakeRoom, RoomOpts, RoomShape, StarterShape};
    use crate::interior::shape::Starter;
    use crate::interior::winding::Winding;
    use crate::model::edit::{run, Edit};
    use crate::model::mat4::translation;
    use crate::vec3::{box_of, distance};

    fn state_with_offset_rooms() -> State {
        let s0 = State::new(new_design(DesignType::Spacecraft, None).unwrap(), empty_companion());
        // L-shape / fore-mid-aft layout with varying widths, X-offsets, and heights.
        let rooms = [
            ("Bridge", [10.0, 12.0, 8.0], [0.0, 18.0, 2.0]),
            ("Corridor", [6.0, 14.0, 8.0], [2.0, 5.0, 0.0]),
            ("Engineering", [22.0, 16.0, 11.0], [-3.0, -10.0, -2.0]),
        ];
        let mut s = s0;
        for (name, size, at) in rooms {
            let op = MakeRoom {
                shape: RoomShape::Starter(StarterShape { kind: Starter::Box, size, frame: Some(translation(&at)) }),
                opts: RoomOpts { name: Some(name.into()), ..RoomOpts::default() },
            };
            s = run(&Edit::internal(Arc::new(op)), &s, &mut Cx::default()).unwrap().state;
        }
        s
    }

    #[test]
    fn wrap_hull_encloses_offset_rooms_with_closed_drawn_form_and_zero_slots() {
        let s0 = state_with_offset_rooms();
        let pad = 0.75;
        let done = run(
            &Edit::internal(Arc::new(WrapHull {
                rooms: None,
                opts: WrapHullOptions {
                    padding_ft: Some(pad),
                    sections: Some(7),
                    style: None,
                    flat_color: Some(true),
                    name: Some("Main Hull".into()),
                },
            })),
            &s0,
            &mut Cx::default(),
        )
        .unwrap();

        let hull_id = done.told.ids.as_ref().unwrap().added[0];
        let hull = done.state.design().parts.held(hull_id).unwrap();
        assert_eq!(hull.ty, HULL);
        assert_eq!(part_name(done.state.companion(), hull_id), Some(Text::from("Main Hull")));

        // Genuine editable Drawing::Form and formState == drawn.
        assert!(matches!(drawing_of(done.state.companion(), hull_id).map(|d| d.here()), Some(Drawing::Form(_))));
        assert_eq!(form_state(done.state.design(), done.state.companion(), hull_id).unwrap(), Some(FormState::Drawn));

        // Closed solid, positive signed volume, 0 open edges, 0 inconsistent-winding faults.
        let hm = list_mesh(hull).unwrap();
        assert!(signed_volume(hm) > 100.0, "expected positive signed volume, got {}", signed_volume(hm));
        assert!(open_edges(hm).is_empty(), "expected 0 open edges");
        let shape_problems = shape_diagnostics(done.state.design()).unwrap();
        let winding_faults: Vec<_> = shape_problems
            .iter()
            .filter(|p| p.id == "inconsistent-winding" && p.parts.contains(&hull_id))
            .collect();
        assert!(winding_faults.is_empty(), "unexpected winding faults: {:?}", winding_faults.iter().map(|p| &p.detail).collect::<Vec<_>>());

        // 0 palette slots used on the hull (every face plain, no tex_index).
        for f in 0..hm.faces() {
            let attr = decode_face_attr(hm.attr(f)).unwrap();
            assert!(attr.tex_index.is_none(), "expected no palette slot on flat-color wrap hull");
            assert!(is_plain(&attr), "expected plain face attribute");
        }

        // Encloses all room bounds and vertices with clearance >= pad * 0.5.
        let hull_tris: Vec<[Vec3; 3]> = mesh_tris(hm).collect();
        let winding = Winding::new(hull_tris.iter().map(|[a, b, c]| [*c, *b, *a]).collect());
        let hull_box = box_of(hm.shape.pos.view().iter()).unwrap();
        let room_tris = collect_room_triangles(s0.design(), s0.companion(), None).unwrap();
        let room_box = box_of(room_tris.iter().flatten()).unwrap();
        for axis in 0..3 {
            assert!(hull_box.min[axis] <= room_box.min[axis] - pad * 0.5, "min clearance failed on axis {axis}");
            assert!(hull_box.max[axis] >= room_box.max[axis] + pad * 0.5, "max clearance failed on axis {axis}");
        }
        for pt in room_tris.iter().flatten() {
            assert!(winding.at(pt) > 0.5, "room vertex {pt:?} was not enclosed by wrap hull");
            let min_dist = hull_tris.iter().map(|t| distance(pt, &closest_on_tri(pt, t))).fold(f64::INFINITY, f64::min);
            assert!(min_dist >= pad * 0.5, "room vertex {pt:?} clearance {min_dist:.4} ft < {:.4} ft", pad * 0.5);
        }
    }

    #[test]
    fn wrap_hull_refuses_cleanly_with_no_rooms() {
        let empty = State::new(new_design(DesignType::Spacecraft, None).unwrap(), empty_companion());
        let err = run(
            &Edit::internal(Arc::new(WrapHull { rooms: None, opts: WrapHullOptions::default() })),
            &empty,
            &mut Cx::default(),
        )
        .err()
        .expect("should refuse design with no rooms");
        assert!(err.message.contains("no rooms"));
    }

    #[test]
    fn wrap_hull_can_wrap_selected_rooms_subset_and_clamps_sections() {
        let s0 = state_with_offset_rooms();
        let done = run(
            &Edit::internal(Arc::new(WrapHull {
                rooms: Some(vec![RoomRef::Key("Bridge".into())]),
                opts: WrapHullOptions { padding_ft: Some(1.0), sections: Some(2), style: None, flat_color: Some(true), name: None },
            })),
            &s0,
            &mut Cx::default(),
        )
        .unwrap();
        let hull_id = done.told.ids.as_ref().unwrap().added[0];
        let Some(Drawing::Form(form)) = drawing_of(done.state.companion(), hull_id).map(|d| d.here()) else {
            panic!("expected Drawing::Form");
        };
        assert_eq!(form.sections.len(), 3, "sections < 3 should clamp to 3");
        let hm = list_mesh(done.state.design().parts.held(hull_id).unwrap()).unwrap();
        assert!(signed_volume(hm) > 0.0);
        assert!(open_edges(hm).is_empty());
        let hb = box_of(hm.shape.pos.view().iter()).unwrap();
        // Should only wrap Bridge (y around 12..24), not Engineering (y down to -18).
        assert!(hb.min[1] > 0.0, "subset wrap should not extend aft to Engineering");
    }

    #[test]
    fn wrap_hull_shrinkwrap_hugs_offset_rooms_watertight_and_decimated() {
        let s0 = state_with_offset_rooms();
        let pad = 0.75;
        let done = run(
            &Edit::internal(Arc::new(WrapHull {
                rooms: None,
                opts: WrapHullOptions {
                    padding_ft: Some(pad),
                    sections: None,
                    style: Some(WrapStyle::Shrinkwrap),
                    flat_color: Some(true),
                    name: Some("Tight Hull".into()),
                },
            })),
            &s0,
            &mut Cx::default(),
        )
        .unwrap();
        let hull_id = done.told.ids.as_ref().unwrap().added[0];
        let hull = done.state.design().parts.held(hull_id).expect("new hull part");
        assert_eq!(hull.ty, HULL);
        assert_eq!(part_name(done.state.companion(), hull_id).as_ref().and_then(|k| k.as_str()), Some("Tight Hull"));
        let hm = list_mesh(hull).expect("hull mesh");
        assert!(signed_volume(hm) > 0.0, "shrinkwrap hull should have positive outward volume");
        assert!(open_edges(hm).is_empty(), "shrinkwrap hull should be watertight");
        assert!(hm.faces() < 1500, "decimation should keep shrinkwrap hull compact, got {} faces", hm.faces());
        for f in 0..hm.faces() {
            let attr = decode_face_attr(hm.attr(f)).unwrap();
            assert!(is_plain(&attr), "flatColor should leave 0 palette slots");
        }
    }
}
