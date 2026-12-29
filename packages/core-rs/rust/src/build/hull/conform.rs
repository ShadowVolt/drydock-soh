// SPDX-License-Identifier: MIT
//! Conforming a part's faces onto a target surface: projects picked faces (or the whole part) onto another part's
//! surface with an optional offset, thickness, projection direction, and maximum projection distance.

#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::build::hull::edits::{editable_part_state, own_mesh, points_moved_state, replaced_state, take_state_opt};
use crate::build::hull::kernel::{closest_on_tri, to_mesh, Tri, TriGrid};
use crate::build::hull::move_elements::{points_placed, MoveElementsFacesResult, MoveElementsOptionsUv};
use crate::build::hull::push_pull::metres;
use crate::build::hull::select::{point_arg, resolve_faces, FaceSelector};
use crate::build::hull::shell::{shell_faces, ShellOptions, ShellOptionsSide};
use crate::build::hull::slice::json_text;
use crate::format::errors::SohError;
use crate::format::parts::{PartId, StateId};
use crate::geometry::rasterise::{tri_collapsed, tri_normal, FUZZ};
use crate::geometry::ray_index::RayIndex;
use crate::given::plural;
use crate::js::json::Map;
use crate::mesh::Mesh;
use crate::model::args::FromValue;
use crate::model::body_common::describe_part;
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::names::check_options;
use crate::planned::Makers;
use crate::vec3::{add, add_scaled, box_of, cross, distance, dot, length, scale, sub, unit_div_over, Vec3};
use crate::wire::Value;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("conformToSurface", |a, _| {
        let part = a.id(0)?;
        let target = a.id(1)?;
        let what = format!("can't conform part {part} to part {target}");
        let (state, raw_opts) = take_state_opt(&a.value(2)?.unwrap_or(Value::Undef), &what)?;
        let (faces, opts) = read_conform_args(&raw_opts, &what)?;
        Ok(Arc::new(ConformToSurface { part, target, faces, opts, state }))
    });
}

/// Options for conforming a part onto a target surface.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct ConformOptions {
    /// Distance in feet to stand off from the target surface along its outward normal.
    pub offset: Option<f64>,
    /// Optional shell thickness in feet for the conformed surface.
    pub thickness: Option<f64>,
    /// Direction along which to project points onto the target surface; default uses nearest surface point.
    pub direction: Option<Vec3>,
    /// Maximum projection distance in feet; points beyond this are left unchanged.
    pub max_distance: Option<f64>,
}

/// Conforms `part` (or its selected `faces`) onto `target`'s surface.
#[derive(Clone)]
pub struct ConformToSurface {
    pub part: PartId,
    pub target: PartId,
    pub faces: Option<FaceSelector>,
    pub opts: ConformOptions,
    pub state: Option<StateId>,
}

/// Result of conforming one mesh's vertices onto a target mesh.
pub struct ConformedFaces {
    pub faces: Arc<Mesh>,
    pub moved: MoveElementsFacesResult,
    pub conformed: usize,
    pub skipped: usize,
    pub rims: Option<f64>,
}

/// Spatial index over a target mesh's non-degenerate triangles for closest-point and outward-normal queries.
pub(crate) struct ClosestSurface {
    tris: Vec<Tri>,
    normals: Vec<Vec3>,
    grid: TriGrid,
    long: f64,
}

impl ClosestSurface {
    pub(crate) fn on(m: &Mesh) -> ClosestSurface {
        let mut tris = Vec::with_capacity(m.corners_len() / 3);
        let view = m.shape.pos.view();
        for f in 0..m.faces() {
            for t in m.tris(f) {
                tris.push(view.tri(t).map(|p| *p));
            }
        }
        ClosestSurface::from_tris(&tris)
    }

    pub(crate) fn from_tris(raw: &[Tri]) -> ClosestSurface {
        let mut tris = Vec::with_capacity(raw.len());
        let mut normals = Vec::with_capacity(raw.len());
        for &tri in raw {
            let raw_n = cross(&sub(&tri[2], &tri[0]), &sub(&tri[1], &tri[0]));
            if let Some(n) = unit_div_over(&raw_n, length(&raw_n), 1e-12) {
                tris.push(tri);
                normals.push(n);
            }
        }
        let long = box_of(tris.iter().flatten()).map_or(0.0, |b| distance(&b.min, &b.max));
        ClosestSurface { grid: TriGrid::new(&tris), tris, normals, long }
    }

    /// Nearest point on the surface to `p` within `max_dist`, returning `(point, outward_normal, distance)`.
    /// When the closest point lies on a shared edge or vertex, averages the outward normals of meeting triangles.
    pub(crate) fn closest(&self, p: &Vec3, max_dist: f64) -> Option<(Vec3, Vec3, f64)> {
        let first = self.tris.first()?;
        let most = max_dist.min(self.long + distance(p, &first[0]));
        if !(most >= 0.0) {
            return None;
        }
        let mut reach = (self.long * 1e-3).max(1e-4).min(most);
        loop {
            let mut best: Option<(f64, usize, Vec3)> = None;
            for i in self.grid.near(&p.map(|x| x - reach), &p.map(|x| x + reach)) {
                let idx = i as usize;
                let at = closest_on_tri(p, &self.tris[idx]);
                let off = distance(p, &at);
                if off <= reach && best.is_none_or(|b| off < b.0) {
                    best = Some((off, idx, at));
                }
            }
            if let Some((off, idx, at)) = best {
                // Average outward normals of all triangles sharing this closest point (e.g. a ridge or corner).
                let mut sum = [0.0; 3];
                for j in self.grid.near(&at.map(|x| x - FUZZ), &at.map(|x| x + FUZZ)) {
                    let j = j as usize;
                    if distance(&closest_on_tri(p, &self.tris[j]), &at) <= FUZZ {
                        sum = add(&sum, &self.normals[j]);
                    }
                }
                let normal = unit_div_over(&sum, length(&sum), 1e-9).unwrap_or(self.normals[idx]);
                return Some((at, normal, off));
            }
            if reach >= most {
                return None;
            }
            reach = (reach * 4.0).min(most);
        }
    }
}

/// Conforms `part_faces` (or the faces picked by `faces_sel`) onto `target_faces`.
pub fn conform_faces(
    part_faces: &Arc<Mesh>,
    target_faces: &Arc<Mesh>,
    faces_sel: Option<&FaceSelector>,
    opts: &ConformOptions,
    what: &str,
    name: &str,
    other_tris: f64,
) -> Result<ConformedFaces, SohError> {
    if part_faces.faces() == 0 {
        return Err(SohError::new(format!("{what}: {name} has no faces to conform")));
    }
    if target_faces.faces() == 0 {
        return Err(SohError::new(format!("{what}: the target has no faces to conform to")));
    }
    let offset = opts.offset.unwrap_or(0.0);
    if !offset.is_finite() {
        return Err(SohError::new(format!("{what}: offset must be a finite number of feet")));
    }
    if let Some(t) = opts.thickness {
        if !(t.is_finite() && t > 0.0) {
            return Err(SohError::new(format!("{what}: thickness must be a number of feet above 0")));
        }
    }
    let max_dist = match opts.max_distance {
        Some(d) if d.is_finite() && d > 0.0 => d,
        Some(_) => return Err(SohError::new(format!("{what}: maxDistance must be a number of feet above 0"))),
        None => f64::INFINITY,
    };
    let unit_dir = match opts.direction {
        Some(d) => {
            if !d.iter().all(|x| x.is_finite()) {
                return Err(SohError::new(format!("{what}: direction must be three finite numbers")));
            }
            let Some(u) = unit_div_over(&d, length(&d), 0.0) else {
                return Err(SohError::new(format!("{what}: direction must be non-zero")));
            };
            Some(u)
        }
        None => None,
    };

    let mesh = to_mesh(part_faces);
    let selected_ids: Vec<u32> = match faces_sel {
        Some(sel) => {
            let picked = resolve_faces(&mesh, part_faces, sel, what)?;
            let mut ids: Vec<u32> = mesh.tris.iter().filter(|t| picked.has(&t.face)).flat_map(|t| t.v).collect();
            ids.sort_unstable();
            ids.dedup();
            ids
        }
        None => (0..mesh.pos.len() as u32).collect(),
    };

    let ray_index = unit_dir.map(|_| RayIndex::from_mesh(target_faces));
    let mut closest: Option<ClosestSurface> = None;

    let mut target_pos = mesh.pos.clone();
    let mut conformed_ids = Vec::with_capacity(selected_ids.len());
    let mut skipped = 0usize;

    for id in selected_ids {
        let p = mesh.pos[id as usize];
        let hit = if let (Some(dir), Some(index)) = (unit_dir, ray_index.as_ref()) {
            let neg = scale(&dir, -1.0);
            index
                .cast_ray(p, dir, max_dist, false)
                .or_else(|| index.cast_ray(p, neg, max_dist, false))
                .map(|h| (h.point, h.normal))
                .or_else(|| closest.get_or_insert_with(|| ClosestSurface::on(target_faces)).closest(&p, max_dist).map(|(at, n, _)| (at, n)))
        } else {
            closest.get_or_insert_with(|| ClosestSurface::on(target_faces)).closest(&p, max_dist).map(|(at, n, _)| (at, n))
        };
        match hit {
            Some((at, n)) => {
                let placed = add_scaled(&at, &n, offset).map(|x| x + 0.0);
                target_pos[id as usize] = placed;
                conformed_ids.push(id);
            }
            None => skipped += 1,
        }
    }

    if conformed_ids.is_empty() {
        return Err(SohError::new(format!("{what}: no points of {name} were within the allowed distance of the target")));
    }

    let moved = points_placed(
        part_faces,
        mesh,
        &conformed_ids,
        conformed_ids.len(),
        &|id, _| target_pos[id as usize],
        &[],
        MoveElementsOptionsUv::Keep,
        what,
    )?;

    if let Some(thickness) = opts.thickness {
        // Choose 'out' when conformed faces already face outward along the target normal, or 'in' when they face
        // inward, so thickness always builds outward away from the target surface.
        let surface = closest.get_or_insert_with(|| ClosestSurface::on(target_faces));
        let view = moved.faces.shape.pos.view();
        let mut align = 0.0;
        for f in 0..moved.faces.faces() {
            for t in moved.faces.tris(f) {
                let tri = view.tri(t).map(|p| *p);
                if tri_collapsed(&tri) {
                    continue;
                }
                let mid = scale(&add(&add(&tri[0], &tri[1]), &tri[2]), 1.0 / 3.0);
                if let Some((_, tn, _)) = surface.closest(&mid, f64::INFINITY) {
                    align += dot(&tri_normal(&tri), &tn);
                }
            }
        }
        let side = if align >= 0.0 { ShellOptionsSide::Out } else { ShellOptionsSide::In };
        let shelled = shell_faces(
            &moved.faces,
            &ShellOptions { thickness, side: Some(side), rim: None },
            what,
            Some(name),
            Some(other_tris),
        )?;
        return Ok(ConformedFaces { faces: shelled.faces, moved, conformed: conformed_ids.len(), skipped, rims: Some(shelled.rims) });
    }

    Ok(ConformedFaces { faces: moved.faces.clone(), moved, conformed: conformed_ids.len(), skipped, rims: None })
}

impl Op for ConformToSurface {
    fn label(&self) -> String {
        format!("Conform part {} to part {}", self.part, self.target)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let d = before.design();
        let what = format!("can't conform part {} to part {}", self.part, self.target);
        if self.part == self.target {
            return Err(SohError::new(format!("{what}: a part can't be conformed to itself; choose another part as the target")));
        }
        let (part_faces, st) = editable_part_state(d, self.part, self.state, &what)?;
        let Some(target_part) = d.parts.held(self.target) else {
            return Err(SohError::new(format!("{what}: there is no part {} in this design", self.target)));
        };
        let Some(target_faces) = own_mesh(target_part) else {
            return Err(SohError::new(format!("{what}: {} has no faces to conform to", describe_part(target_part))));
        };
        let other_tris: f64 = d.parts.iter().filter(|p| p.id != self.part).filter_map(|p| own_mesh(p)).fold(0.0, |n, m| n + (m.corners_len() / 3) as f64);
        let name = format!("part {}", self.part);
        let r = conform_faces(part_faces, target_faces, self.faces.as_ref(), &self.opts, &what, &name, other_tris)?;

        if let (Some(thickness), Some(rims)) = (self.opts.thickness, r.rims) {
            let mut notes = vec![format!(
                "conformed {} of part {} to part {} and shelled {} thick ({})",
                plural(r.conformed as f64, "point", "points"),
                self.part,
                self.target,
                metres(thickness, None),
                plural(rims, "rim", "rims"),
            )];
            if r.skipped > 0 {
                notes.push(format!("{} beyond maxDistance stayed put", plural(r.skipped as f64, "point", "points")));
            }
            return replaced_state(before, self.part, st, &r.faces, notes);
        }

        let mut note = format!("conformed {} of part {} to part {}", plural(r.conformed as f64, "point", "points"), self.part, self.target);
        if r.skipped > 0 {
            note += &format!("; {} beyond maxDistance stayed put", plural(r.skipped as f64, "point", "points"));
        }
        points_moved_state(before, self.part, st, &r.moved, note)
    }
}

fn given<'v>(o: &'v Map, k: &str) -> Option<&'v Value> {
    o.get(k).filter(|v| !matches!(v, Value::Null | Value::Undef))
}

fn read_options_fields(o: &Map, place: &str) -> Result<ConformOptions, SohError> {
    let offset = match given(o, "offset") {
        None => None,
        Some(Value::Num(x)) if x.is_finite() => Some(*x),
        v => return Err(SohError::new(format!("{place}: offset must be a finite number of feet, got {}", json_text(v)))),
    };
    let thickness = match given(o, "thickness") {
        None => None,
        Some(Value::Num(x)) if x.is_finite() && *x > 0.0 => Some(*x),
        v => return Err(SohError::new(format!("{place}: thickness must be a number of feet above 0, got {}", json_text(v)))),
    };
    let direction = match given(o, "direction") {
        None => None,
        Some(v) => match point_arg(v, "direction", place)? {
            [x, y, z] if x == 0.0 && y == 0.0 && z == 0.0 => {
                return Err(SohError::new(format!("{place}: direction must be non-zero, got [0, 0, 0]")));
            }
            d => Some(d),
        },
    };
    let max_distance = match given(o, "maxDistance") {
        None => None,
        Some(Value::Num(x)) if x.is_finite() && *x > 0.0 => Some(*x),
        v => return Err(SohError::new(format!("{place}: maxDistance must be a number of feet above 0, got {}", json_text(v)))),
    };
    Ok(ConformOptions { offset, thickness, direction, max_distance })
}

fn read_conform_args(v: &Value, place: &str) -> Result<(Option<FaceSelector>, ConformOptions), SohError> {
    check_options(Some(v), &["faces", "offset", "thickness", "direction", "maxDistance"], "the options", place, &[], None)?;
    let Value::Obj(o) = v else {
        return Ok((None, ConformOptions::default()));
    };
    let faces = given(o, "faces").map(|f| FaceSelector::from_value(f, place)).transpose()?;
    let opts = read_options_fields(o, place)?;
    Ok((faces, opts))
}

impl FromValue for ConformOptions {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        check_options(Some(v), &["offset", "thickness", "direction", "maxDistance"], "the options", place, &[], None)?;
        let Value::Obj(o) = v else {
            return Ok(ConformOptions::default());
        };
        read_options_fields(o, place)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::kernel::{check_closed_solid, faces_from_corners, Corner, Poly};
    use crate::build::hull::loft::{section_loft, LoftCommon, LoftForm, LoftSection, SectionLoftSpec};
    use crate::build::hull::profiles::{ProfileSpec, ProfileSpecEllipse};
    use crate::companion::Axis;

    fn curved_target() -> Arc<Mesh> {
        // Axis::Y maps profile (u, v) to (+Z, +X), so width spans Z and height spans X.
        let ellipse = |z_span: f64, x_span: f64| ProfileSpec::Ellipse { ellipse: ProfileSpecEllipse { width: z_span, height: x_span, segments: Some(24.0) } };
        section_loft(&SectionLoftSpec {
            common: LoftCommon::default(),
            form: LoftForm::Axis {
                axis: Axis::Y,
                sections: vec![
                    LoftSection { profile: ellipse(4.0, 10.0), at: -6.0 },
                    LoftSection { profile: ellipse(6.0, 12.0), at: 0.0 },
                    LoftSection { profile: ellipse(4.0, 10.0), at: 6.0 },
                ],
            },
        })
        .unwrap()
    }

    fn flat_grid(x0: f64, x1: f64, y0: f64, y1: f64, z: f64, nx: usize, ny: usize) -> Arc<Mesh> {
        let mut polys = Vec::with_capacity(nx * ny);
        let corner = |p: Vec3| Corner { pos: p, uv: [p[0], p[1]], normal: [0.0, 0.0, 1.0], extra: vec![0] };
        for ix in 0..nx {
            let xa = x0 + (x1 - x0) * (ix as f64) / (nx as f64);
            let xb = x0 + (x1 - x0) * ((ix + 1) as f64) / (nx as f64);
            for iy in 0..ny {
                let ya = y0 + (y1 - y0) * (iy as f64) / (ny as f64);
                let yb = y0 + (y1 - y0) * ((iy + 1) as f64) / (ny as f64);
                polys.push(Poly {
                    corners: vec![corner([xa, ya, z]), corner([xb, ya, z]), corner([xb, yb, z]), corner([xa, yb, z])],
                    attr: vec![0],
                });
            }
        }
        faces_from_corners(&polys, "test").unwrap()
    }

    #[test]
    fn conform_with_offset_and_thickness_builds_closed_shell() {
        let target = curved_target();
        let sheet = flat_grid(-2.5, 2.5, -2.5, 2.5, 6.0, 4, 4);

        // First: offset only (open curved surface hugging target + 0.1 ft outward).
        let opts_offset = ConformOptions { offset: Some(0.1), thickness: None, direction: Some([0.0, 0.0, -1.0]), max_distance: None };
        let r_open = conform_faces(&sheet, &target, None, &opts_offset, "test", "the patch", 0.0).unwrap();
        assert_eq!(r_open.conformed, 25);
        assert_eq!(r_open.skipped, 0);
        let surface = ClosestSurface::on(&target);
        for p in r_open.faces.shape.pos.view().iter() {
            let (_, _, d) = surface.closest(p, f64::INFINITY).unwrap();
            assert!((d - 0.1).abs() < 0.02, "expected offset ~0.1, got {d} at {p:?}");
        }

        // Second: offset + thickness -> watertight closed solid shell.
        let opts_shell = ConformOptions { offset: Some(0.05), thickness: Some(0.25), direction: Some([0.0, 0.0, -1.0]), max_distance: None };
        let r_solid = conform_faces(&sheet, &target, None, &opts_shell, "test", "the patch", 0.0).unwrap();
        assert_eq!(r_solid.rims, Some(1.0));
        check_closed_solid("test", &r_solid.faces, "the conformed shell").unwrap();
    }

    #[test]
    fn conform_respects_max_distance_and_closest_point_default() {
        let target = curved_target();
        let sheet = flat_grid(-2.0, 2.0, -2.0, 2.0, 5.0, 2, 2);

        // Default closest-point mode with generous max_distance conforms all 9 vertices.
        let opts = ConformOptions { offset: Some(0.0), thickness: None, direction: None, max_distance: Some(10.0) };
        let r = conform_faces(&sheet, &target, None, &opts, "test", "the patch", 0.0).unwrap();
        assert_eq!(r.conformed, 9);
        assert_eq!(r.skipped, 0);

        // Tight max_distance too small to reach target at z <= 3 from z = 5 refuses cleanly.
        let too_far = ConformOptions { offset: None, thickness: None, direction: None, max_distance: Some(0.5) };
        assert!(conform_faces(&sheet, &target, None, &too_far, "test", "the patch", 0.0).is_err());
    }
}
