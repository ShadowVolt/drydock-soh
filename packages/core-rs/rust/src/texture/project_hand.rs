// SPDX-License-Identifier: MIT
//! Projections by hand: the game's Project, Cylindrical and Spherical (game_projections.rs project_uv, ported number for
//! number from AuScTri::TextureProject, TextureCylindrical and TextureSpherical, OpenShoresMain@1c4a45c
//! src/lib/math/auscface.cpp:737-825, applied per face list at OpenShoresMain@1c4a45c
//! src/lib/math/auscface.cpp:4559-4590), placed by a gizmo (a center, an axis and an up) instead of the designer's grid
//! plane, and Box: one plane per axis of the gizmo, each face by the axis nearest its normal. The op keeps the name
//! projectUV.

use crate::companion::surface::surface_of;
use crate::companion::{Text, UvLayer};
use crate::format::errors::SohError;
use crate::given::{plural, MeshFace, OneOrTwo};
use crate::js::map::{JsMap, JsSet};
use crate::mesh::Mesh;
use crate::model::args::{field, in_front, FromValue};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::Mat4;
use crate::planned::Makers;
use crate::texture::charts::face_geom;
use crate::texture::game_projections::{project_uv, ProjectMode, ProjectOptions};
use crate::texture::image_size::{aspect_of, image_size_of};
use crate::texture::islands::layer_selection;
use crate::texture::look::from_piece;
use crate::texture::pack_islands::{fit_inside, held_inside, inside_bounds, mesh_of, option_flag, option_layer, option_sources, region_of, repeats_note, Region};
use crate::texture::surface_state::{slot_of_face, FaceAt, SurfaceSources};
use crate::texture::uv::UvSelection;
use crate::texture::uv_edits::{pinned_faces_of, pinned_note, run_edit_of, Laid, RunEditOfO};
use crate::vec3::{cross, dot, length_hypot, scale, unit_recip_hypot, Vec2, Vec3};
use crate::wire::Value;
use std::sync::Arc;

const PROJECT: &str = "can't project UVs";

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("projectUV", |a, _| {
        let p = a.typed(1, "projection")?;
        let opts = a.typed_or_default(2, "opts")?;
        Ok(Arc::new(ProjectByHand { sel: crate::texture::uv::given_selection(a.value(0)?), p, opts }))
    });
}

/// A projection placed by hand: its kind, where its gizmo sits (center), which way it faces or runs (axis), its up, its size.
#[derive(Clone)]
pub struct HandProjection {
    pub kind: HandProjectionKind,
    pub center: Vec3,
    /// Plane and box: the way the plane faces (toward the viewer); cylinder: along its length; sphere: pole to pole.
    pub axis: Vec3,
    /// Plane and box: v's way up the plane; cylinder: where its seam lies; sphere: where u starts (its seam opposite). The
    /// design's up (z) when left out, or forward (y) for an axis near it.
    pub up: Option<Vec3>,
    /// Plane and box: feet across one repeat, its height following the shape of the image each face shows, or [across, up]
    /// as given; cylinder: feet one repeat covers along it (one repeat round), or [repeats round, feet along]; sphere:
    /// repeats round the turn and pole to pole (a whole number).
    pub size: OneOrTwo,
}

named! {
    /// What a projection by hand is laid from.
    pub enum HandProjectionKind {
        Plane = "plane",
        Cylinder = "cylinder",
        Sphere = "sphere",
        BoxArea = "box",
    }
}

#[derive(Clone, Default)]
pub struct ProjectByHandOpts {
    pub layer: Option<UvLayer>,
    pub all_states: Option<bool>,
    pub keep_look: Option<bool>,
    pub sources: Option<SurfaceSources>,
}

/// A grid plane (row by row) with axes X, Y, Z as its columns and its origin at O, as the designer's grid is.
pub fn grid_of(x: &Vec3, y: &Vec3, z: &Vec3, o: &Vec3) -> Mat4 {
    [x[0], y[0], z[0], o[0], x[1], y[1], z[1], o[1], x[2], y[2], z[2], o[2], 0.0, 0.0, 0.0, 1.0]
}

/// The gizmo's frame [X, Y, Z]: Z its axis (unit), Y its up made square to Z (the design's up, z, when left out, or
/// forward, y, for an axis within 25 degrees of z, as Surface A's plane projection picks it), X = Y x Z, so X, Y, Z are
/// right-handed and a plane reads unmirrored from the side Z faces. Refuses an up along the axis.
pub fn hand_frame(axis: &Vec3, up: Option<&Vec3>, what: &str) -> Result<[Vec3; 3], SohError> {
    let finite = |v: &Vec3| v.iter().all(|x| x.is_finite());
    if !finite(axis) || length_hypot(axis) < 1e-9 {
        return Err(SohError::new(format!("{what}: axis is a direction [x, y, z], not zero")));
    }
    let z = unit_recip_hypot(axis);
    let u0 = up.copied().unwrap_or(if z[2].abs() > 0.9 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] });
    if !finite(&u0) {
        return Err(SohError::new(format!("{what}: up is a direction [x, y, z]")));
    }
    let y: Vec3 = std::array::from_fn(|k| u0[k] - z[k] * dot(&u0, &z));
    if length_hypot(&y) < 1e-6 {
        return Err(SohError::new(format!("{what}: up runs along the axis, so it gives no way up; give another")));
    }
    let y = unit_recip_hypot(&y);
    Ok([cross(&y, &z), y, z])
}

/// The game's projection of faces of a mesh for hand projection `p` (not box): each face's corner UVs, tris order, floats.
/// Plane: Project on the grid through `center` with X, Y, Z as hand_frame gives them (size feet a repeat, or [across, up]).
/// Cylinder: Cylindrical round grid X = the axis, grid Z = the up (its seam), Y = Z x X. Sphere: Spherical about `center`,
/// the poles on grid Z = the axis, grid X = the up (u starts there; the seam is opposite), Y = Z x X.
fn projected(m: &Arc<Mesh>, faces: &[u32], p: &HandProjection, what: &str) -> Result<Vec<Vec<Vec2>>, SohError> {
    let [x, y, z] = hand_frame(&p.axis, p.up.as_ref(), what)?;
    let (mode, grid, opts) = match (p.kind, p.size) {
        (HandProjectionKind::Plane | HandProjectionKind::BoxArea, OneOrTwo::Two([across, up])) => {
            (ProjectMode::Planar, grid_of(&scale(&x, across), &scale(&y, up), &z, &p.center), ProjectOptions { size: Some(1.0), reps: None })
        }
        (HandProjectionKind::Plane | HandProjectionKind::BoxArea, OneOrTwo::One(size)) => (ProjectMode::Planar, grid_of(&x, &y, &z, &p.center), ProjectOptions { size: Some(size), reps: None }),
        (HandProjectionKind::Cylinder, size) => {
            let (reps, size) = match size {
                OneOrTwo::One(size) => (1.0, size),
                OneOrTwo::Two([reps, size]) => (reps, size),
            };
            (ProjectMode::Cylindrical, grid_of(&z, &cross(&y, &z), &y, &p.center), ProjectOptions { size: Some(size), reps: Some(reps) })
        }
        (HandProjectionKind::Sphere, OneOrTwo::One(reps)) => (ProjectMode::Spherical, grid_of(&y, &cross(&z, &y), &z, &p.center), ProjectOptions { size: None, reps: Some(reps) }),
        (HandProjectionKind::Sphere, OneOrTwo::Two(_)) => return Err(SohError::new(format!("{what}: a sphere's size is its repeats round the turn, one whole number"))),
    };
    let picked: Vec<MeshFace> = faces.iter().map(|face| MeshFace { mesh: m.clone(), face: *face }).collect();
    let out = project_uv(&mesh_of(picked.iter()), mode, &grid, &opts).map_err(|e| in_front(what, e))?;
    Ok((0..out.faces()).map(|f| out.corners(f).map(|c| out.uv.at(c)).collect()).collect())
}

/// Box: each face by the gizmo axis (±X, ±Y, ±Z) nearest its normal, projected on that side's plane (its up: Y for ±Z, Z
/// for the rest).
fn boxed(m: &Arc<Mesh>, faces: &[u32], p: &HandProjection, what: &str) -> Result<Vec<Vec<Vec2>>, SohError> {
    let frame = hand_frame(&p.axis, p.up.as_ref(), what)?;
    let mut out = vec![vec![]; faces.len()];
    let mut sides: JsMap<(usize, bool), Vec<usize>> = JsMap::new();
    for (i, f) in faces.iter().enumerate() {
        let n = face_geom((m, *f)).normal;
        let c = frame.map(|a| dot(&n, &a));
        let k = (0..3).fold(2, |b, j| if c[j].abs() > c[b].abs() { j } else { b });
        sides.get_or_set((k, c[k] < 0.0), Vec::new).push(i);
    }
    for (&(k, back), idx) in sides.iter() {
        let side = HandProjection { kind: HandProjectionKind::Plane, axis: scale(&frame[k], if back { -1.0 } else { 1.0 }), up: Some(if k == 2 { frame[1] } else { frame[2] }), ..p.clone() };
        let list: Vec<u32> = idx.iter().map(|i| faces[*i]).collect();
        for (i, uvs) in idx.iter().zip(projected(m, &list, &side, what)?) {
            out[*i] = uvs;
        }
    }
    Ok(out)
}

/// projectUV(faces, projection, opts?): the game's Project, Cylindrical or Spherical (or Box, a plane per side) placed by a
/// gizmo, on the picked faces' Base UVs or (layer 'effect') their effect UVs, as one undo step. Each picked state is
/// projected where its faces are; all_states copies the result to every other state's same face. On a picture the UVs are
/// the picture's own 0 to 1 (its rect, on a sheet), and faces that would run past it are fitted inside it, moved and scaled
/// down (ruling R29: a picture is never tiled); the note says so. Like G, R and S it places the image: the UVs move over
/// the picture unless keep_look asks to re-lay its pixels. An island holding a pinned corner stays as it lies.
#[derive(Clone)]
pub struct ProjectByHand {
    pub sel: Vec<UvSelection>,
    pub p: HandProjection,
    pub opts: ProjectByHandOpts,
}

impl Op for ProjectByHand {
    fn label(&self) -> String {
        match self.p.kind {
            HandProjectionKind::BoxArea => "Project UVs by box".to_string(),
            kind => format!("Project UVs by {}", kind.name()),
        }
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (d, c, p, what) = (before.design(), before.companion(), &self.p, PROJECT);
        let layer = self.opts.layer.unwrap_or(UvLayer::Base);
        let entry = surface_of(d, c)?;
        let meshes = layer_selection(d, &self.sel, layer, what)?;
        let mut laid = Laid::new();
        let mut notes: Vec<String> = vec![];
        let mut fitted: JsSet<String> = JsSet::new();
        let mut tiled: JsSet<String> = JsSet::new();
        let mut kept = 0;
        for m in &meshes {
            // An island holding a pinned corner stays as it lies: the rest are projected.
            let held = pinned_faces_of(m, layer, c)?;
            let picked: Vec<u32> = m.picked.iter().copied().filter(|i| !held.has(i)).collect();
            kept += m.picked.len() - picked.len();
            if picked.is_empty() {
                continue;
            }
            // On the Base layer, where each face lies: a plane's or box's size given as a number is the repeat's width, its
            // height the image's own shape (a piece's on a sheet, a library texture's). An effect's frame is laid the same
            // feet both ways, as the game's dialogs do.
            let region = |face: u32| region_of(d, &entry, &FaceAt { part: m.part, state: m.state, face, f: MeshFace { mesh: m.faces.clone(), face } });
            let regions: Vec<Option<Region>> = if layer == UvLayer::Base { picked.iter().map(|f| region(*f)).collect::<Result<_, _>>()? } else { vec![None; picked.len()] };
            let flat = match (p.kind, p.size) {
                (HandProjectionKind::Plane | HandProjectionKind::BoxArea, OneOrTwo::One(size)) if layer == UvLayer::Base => Some(size),
                _ => None,
            };
            let mut by_shape: Vec<(f64, Vec<usize>)> = vec![];
            for (k, r) in regions.iter().enumerate() {
                let aspect = match (flat, r) {
                    (None, _) => 1.0,
                    (_, Some(r)) => aspect_of(&[r.w, r.h]),
                    _ => aspect_of(&image_size_of(d, slot_of_face((&m.faces, picked[k]))?)?),
                };
                match by_shape.iter_mut().find(|s| s.0 == aspect) {
                    Some(s) => s.1.push(k),
                    None => by_shape.push((aspect, vec![k])),
                }
            }
            let mut uvs: Vec<Vec<Vec2>> = vec![vec![]; picked.len()];
            for (aspect, ks) in by_shape {
                let q = match flat {
                    Some(size) if aspect != 1.0 => HandProjection { size: OneOrTwo::Two([size, size / aspect]), ..p.clone() },
                    _ => p.clone(),
                };
                let some: Vec<u32> = ks.iter().map(|k| picked[*k]).collect();
                let made = if p.kind == HandProjectionKind::BoxArea { boxed(&m.faces, &some, &q, what)? } else { projected(&m.faces, &some, &q, what)? };
                for (k, uv) in ks.into_iter().zip(made) {
                    uvs[k] = uv;
                }
            }
            let mut out: JsMap<u32, Vec<Vec2>> = JsMap::new();
            // A picture's faces: its own 0 to 1, fitted inside it (R29), taken to its rect on a sheet.
            let mut on_picture: JsMap<Text, (Region, Vec<usize>)> = JsMap::new();
            for (k, r) in regions.into_iter().enumerate() {
                match r.filter(|r| !r.t.repeats) {
                    None => drop(out.set(picked[k], std::mem::take(&mut uvs[k]))),
                    Some(r) => on_picture.get_or_set(r.t.id.clone(), || (r, vec![])).1.push(k),
                }
            }
            for (_, (r, idx)) in on_picture.into_entries() {
                let tris: Vec<[Vec2; 3]> = idx.iter().flat_map(|k| uvs[*k].as_chunks::<3>().0.iter().copied()).collect();
                if !held_inside(&r) {
                    // Alone on its slot: the projection stands as made, repeating past the edge where it runs over.
                    if !inside_bounds(&[0.0, 0.0, 1.0, 1.0], &tris) {
                        tiled.add(r.t.name.to_string());
                    }
                    for k in idx {
                        out.set(picked[k], std::mem::take(&mut uvs[k]));
                    }
                    continue;
                }
                let fit = fit_inside(&[0.0, 0.0, 1.0, 1.0], &tris);
                if fit.fitted {
                    fitted.add(r.t.name.to_string());
                }
                let mut laid = fit.uvs.as_flattened();
                for k in idx {
                    let (mine, rest) = laid.split_at(uvs[k].len());
                    laid = rest;
                    out.set(picked[k], match &r.rect {
                        Some(rect) => mine.iter().map(from_piece(rect, r.sw, r.sh)).collect(),
                        None => mine.to_vec(),
                    });
                }
            }
            laid.set((m.part, m.state), out);
        }
        let n: usize = laid.values().map(|x| x.len()).sum();
        if n == 0 {
            let why = match meshes.first().and_then(|m| m.skipped.first()) {
                _ if kept > 0 => format!(" ({})", pinned_note(kept)),
                Some(s) => format!(" ({})", s.why),
                None => String::new(),
            };
            return Err(SohError::new(format!("{what}: the selection holds no face to project{why}. Nothing was changed.")));
        }
        notes.push(format!("{} projected by {}{}.", plural(n as f64, "face", "faces"), p.kind.name(), if layer == UvLayer::Effect { " on the Effects layer" } else { "" }));
        if kept > 0 {
            notes.push(pinned_note(kept));
        }
        if !fitted.is_empty() {
            let names: Vec<&str> = fitted.iter().map(String::as_str).collect();
            notes.push(format!("{}: the faces were fitted inside the picture, as a picture on a shared sheet is never tiled.", names.join(", ")));
        }
        notes.extend(tiled.iter().map(|name| repeats_note(name)));
        let o = RunEditOfO { layer, all_states: self.opts.all_states.unwrap_or(false), keep: Some(self.opts.keep_look.unwrap_or(false)), sources: self.opts.sources.as_ref(), what };
        Ok(run_edit_of(d, c, &o, laid, notes)?.made())
    }
}

impl FromValue for HandProjection {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        let refuse = |m: &str| SohError::new(format!("{PROJECT}: {m}"));
        let Value::Obj(m) = v else { return Err(refuse("the projection is { kind, center, axis, up?, size }")) };
        let kind = match m.get("kind") {
            Some(Value::Str(s)) => HandProjectionKind::from_name(s),
            _ => None,
        };
        let kind = kind.ok_or_else(|| refuse("kind is 'plane', 'cylinder', 'sphere' or 'box'"))?;
        let center = m.get("center").and_then(|v| Vec3::from_value(v, "center").ok()).ok_or_else(|| refuse("center is a point [x, y, z] in feet"))?;
        let ok = |x: f64| x.is_finite() && x > 0.0;
        let size = match m.get("size") {
            Some(Value::Num(x)) if ok(*x) => OneOrTwo::One(*x),
            Some(v @ Value::List(_)) => match Vec2::from_value(v, "size") {
                Ok(pair) if pair.iter().all(|x| ok(*x)) => OneOrTwo::Two(pair),
                _ => return Err(refuse("size is a number above 0, or two of them")),
            },
            _ => return Err(refuse("size is a number above 0, or two of them")),
        };
        match (kind, size) {
            (HandProjectionKind::Sphere, OneOrTwo::One(n)) if n.fract() == 0.0 => {}
            (HandProjectionKind::Sphere, _) => return Err(refuse("a sphere's size is its repeats round the turn, a whole number")),
            (HandProjectionKind::Cylinder, OneOrTwo::Two([n, _])) if n.fract() != 0.0 => {
                return Err(refuse("a cylinder's [repeats round, feet along] takes a whole number of repeats"));
            }
            _ => {}
        }
        let axis = m.get("axis").and_then(|v| Vec3::from_value(v, "axis").ok()).ok_or_else(|| refuse("axis is a direction [x, y, z], not zero"))?;
        // An axis of zero is refused before an up that is none.
        hand_frame(&axis, None, PROJECT)?;
        let up = match field(m, "up") {
            None | Some(Value::Null) => None,
            Some(v) => Some(Vec3::from_value(v, "up").map_err(|_| refuse("up is a direction [x, y, z]"))?),
        };
        hand_frame(&axis, up.as_ref(), PROJECT)?;
        Ok(HandProjection { kind, center, axis, up, size })
    }
}

impl FromValue for ProjectByHandOpts {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        let Value::Obj(m) = v else { return Err(SohError::new(format!("{PROJECT}: the options are {{ layer?, allStates?, keepLook?, sources? }}"))) };
        Ok(ProjectByHandOpts { layer: Some(option_layer(m, PROJECT)?), all_states: option_flag(m, "allStates", PROJECT)?, keep_look: option_flag(m, "keepLook", PROJECT)?, sources: option_sources(m, PROJECT)? })
    }
}
