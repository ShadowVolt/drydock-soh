// SPDX-License-Identifier: MIT
//! Reference pictures (companion/references.ts): where a new one goes, and how one is scaled to a known length and moved by a
//! matrix. Nothing here is ported from the game; the pictures are Drydock's own. Units are feet. A picture is a flat plane:
//! an origin at its center, a right (u) and up (v), and a size. One put on an axis view faces the camera the renders use for
//! that view, so the side a fit scores and the side the view draws are the same, never mirrored.

use super::given::{num_list, number_after, obj, text, text_value};
use super::sketches::{follow_picture_size, follow_world_sketches};
use super::surface_paint::{move_layers, rename_layer_files, RenameLayerFilesFiles};
use super::text::{axis_frame, reference_file_problem};
use crate::build::hull::move_elements::check_affine;
use crate::companion::{Companion, Rec, ReferencePlane, SourceCrop, SourceHash, SurfaceEntry, SurfaceTexture, Text, TextureSource};
use crate::fit::reference::FitView;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartBody;
use crate::format::units::FEET_PER_METER;
use crate::js::json::stringify;
use crate::js::jsmath::hypot;
use crate::js::jsnum::{js_max, js_min, to_js_string};
use crate::model::commands::{held_parts, is_identity};
use crate::model::mat4::{determinant3, Mat4};
use crate::planned::Makers;
use crate::vec3::{add_scaled, cross, dot, Vec2, Vec3};
use crate::wire::Value;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// A new picture's width when the design has no size along its right: 10 m.
const EMPTY_WIDTH_FT: f64 = 10.0 * FEET_PER_METER;
/// The closest two picked points may be for the scale tool: 1 mm.
const MIN_PICK_FT: f64 = 0.001 * FEET_PER_METER;
/// How near u and v must stay to an axis view's frame for a moved plane to keep that view.
const SAME_FRAME: f64 = 1e-9;

#[derive(Clone)]
pub struct ReferenceFrameResult {
    pub u: Vec3,
    pub v: Vec3,
}

/// -0 made 0.
fn z0(p: Vec3) -> Vec3 {
    p.map(|x| x + 0.0)
}

/// The companion's own name for a view.
fn view_of(view: FitView) -> crate::companion::FitView {
    use crate::companion::FitView as C;
    match view {
        FitView::Front => C::Front,
        FitView::Back => C::Back,
        FitView::Left => C::Left,
        FitView::Right => C::Right,
        FitView::Top => C::Top,
        FitView::Bottom => C::Bottom,
    }
}

/// The frame of a picture put on an axis plane through the origin, facing the camera core's named view of that side: u is the view's right, v its up.
pub fn reference_frame(view: FitView) -> Result<ReferenceFrameResult, SohError> {
    let (u, v) = axis_frame(view_of(view));
    Ok(ReferenceFrameResult { u, v })
}

/// A new plane as the References panel makes one: the id one above the highest in the companion (its unused entries and the pictures its sketches name counted too, so a plane the reader set aside, or one removed under a sketch, never shares an id with a new one), `file`, the frame of `view`, width the design's size along u (10 m when it has none), height that width times `aspect`, centered on the design's box moved onto the view's plane through the origin, half seen through, not locked, shown.
pub fn new_reference_plane(d: &Arc<Design>, c: &Arc<Companion>, file: &Text, view: FitView, aspect: f64) -> Result<ReferencePlane, SohError> {
    let quoted = |v: &Value| stringify(v, None);
    if let Some(bad) = reference_file_problem(Some(&text_value(file))) {
        return Err(SohError::new(format!("the new reference picture's {}, got {}", bad.strip_prefix("its ").unwrap_or(&bad), quoted(&text_value(file)))));
    }
    let view = view_of(view);
    let (u, v) = axis_frame(view);
    if !(aspect.is_finite() && aspect > 0.0) {
        return Err(SohError::new(format!("the picture's aspect (its height over its width) must be a number above 0, got {}", quoted(&Value::Num(aspect)))));
    }
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in held_parts(d) {
        let (PartBody::List { mesh, .. } | PartBody::Quad { mesh, .. }) = &p.body else { continue };
        for q in mesh.shape.pos.view().iter() {
            for i in 0..3 {
                lo[i] = js_min(lo[i], q[i]);
                hi[i] = js_max(hi[i], q[i]);
            }
        }
    }
    let empty = lo[0].partial_cmp(&hi[0]).is_none_or(|o| o.is_gt());
    let size = if empty { 0.0 } else { (0..3).fold(0.0, |s, i| s + u[i].abs() * (hi[i] - lo[i])) };
    let width_ft = if size > 0.0 { size } else { EMPTY_WIDTH_FT };
    let n = cross(&u, &v);
    let center: Vec3 = if empty { [0.0; 3] } else { std::array::from_fn(|i| (lo[i] + hi[i]) / 2.0) };
    let origin = z0(add_scaled(&center, &n, -dot(&center, &n)));
    // The pictures a sketch names count too: a new picture never takes the id of a removed one whose sketches are still kept.
    let unused = c.unused.iter().flat_map(|u| &u.references).filter_map(|r| text(obj(r)?.get("id")));
    let used = c.references.iter().map(|r| r.id.clone()).chain(unused).chain(c.sketches.iter().filter_map(|s| s.on.clone()));
    let most = used.map(|t| t.as_str().and_then(|s| number_after(s, "ref-")).unwrap_or(0.0)).fold(0.0, js_max);
    Ok(ReferencePlane {
        id: format!("ref-{}", to_js_string(most + 1.0)).into(),
        file: file.clone(),
        view: Some(view),
        origin,
        u,
        v,
        width_ft,
        height_ft: width_ft * aspect,
        opacity: 0.5,
        locked: false,
        shown: true,
        extra: None,
    })
}

/// The plane scaled so the points `a` and `b` (feet along its right and up from its origin, as picked on the picture) are `realFt` apart, about `a`: the picture's point at `a` stays where it is in the world; width and height scale together.
pub fn scale_reference(p: &ReferencePlane, a: &Vec2, b: &Vec2, real_ft: f64) -> Result<ReferencePlane, SohError> {
    if p.locked {
        return Err(SohError::new(format!("reference {} is locked; unlock it to scale it", p.id)));
    }
    for (q, name) in [(a, "a"), (b, "b")] {
        if !q.iter().all(|x| x.is_finite()) {
            return Err(SohError::new(format!("the point {name} must be [right, up] in feet on the picture, got {}", stringify(&num_list(q), None))));
        }
    }
    if !(real_ft.is_finite() && real_ft > 0.0) {
        return Err(SohError::new(format!("the real distance must be a number of feet above 0, got {}", stringify(&Value::Num(real_ft), None))));
    }
    let gap = hypot(&[b[0] - a[0], b[1] - a[1]]);
    if gap.is_nan() || gap < MIN_PICK_FT {
        return Err(SohError::new("the two points chosen are less than 1 mm apart on the picture; choose two points farther apart"));
    }
    let k = real_ft / gap;
    let (width_ft, height_ft) = (p.width_ft * k, p.height_ft * k);
    let good = |x: f64| x.is_finite() && x > 0.0;
    if !good(width_ft) || !good(height_ft) {
        return Err(SohError::new("that scale would make the picture too large or too small to keep; check the distance"));
    }
    // The picture's point a was at origin + a0 u + a1 v; after the scale it sits at k a from the new origin.
    let origin = z0(add_scaled(&add_scaled(&p.origin, &p.u, (1.0 - k) * a[0]), &p.v, (1.0 - k) * a[1]));
    Ok(ReferencePlane { origin, width_ft, height_ft, ..p.clone() })
}

/// The plane moved by the affine matrix `m` (built about a pivot by the caller): its origin moved; u and v turned by the matrix and made unit and square again (u first, then v square to it); width and height both scaled by the matrix's stretch along u, so the picture keeps its aspect. `view` stays when u and v still equal its frame, else it becomes null.
pub fn transform_reference(p: &ReferencePlane, m: &Mat4) -> Result<ReferencePlane, SohError> {
    if p.locked {
        return Err(SohError::new(format!("reference {} is locked; unlock it to move it", p.id)));
    }
    check_affine(&num_list(m), "transformReference")?;
    let lin = |x: &Vec3| -> Vec3 { std::array::from_fn(|i| m[4 * i] * x[0] + m[4 * i + 1] * x[1] + m[4 * i + 2] * x[2]) };
    let (mu, mv) = (lin(&p.u), lin(&p.v));
    let stretch = hypot(&mu);
    let nothing = || SohError::new("transformReference: a reference can't be scaled to nothing or turned inside out");
    let above_0 = |x: f64| x > 0.0;
    if !above_0(determinant3(m)) || !above_0(stretch) || !stretch.is_finite() {
        return Err(nothing());
    }
    let u = mu.map(|x| x / stretch);
    let w = add_scaled(&mv, &u, -dot(&mv, &u));
    let wl = hypot(&w);
    if !above_0(wl) {
        return Err(nothing());
    }
    let v = w.map(|x| x / wl);
    let (width_ft, height_ft) = (p.width_ft * stretch, p.height_ft * stretch);
    let o = &p.origin;
    let origin = z0(std::array::from_fn(|i| m[4 * i] * o[0] + m[4 * i + 1] * o[1] + m[4 * i + 2] * o[2] + m[4 * i + 3]));
    if !width_ft.is_finite() || !height_ft.is_finite() || !origin.iter().all(|x| x.is_finite()) {
        return Err(SohError::new("transformReference: that transform would put the picture too far away or make it too large to keep"));
    }
    let near = |x: &Vec3, y: &Vec3| (0..3).all(|i| (x[i] - y[i]).abs() <= SAME_FRAME);
    let view = p.view.filter(|view| {
        let (fu, fv) = axis_frame(*view);
        near(&u, &fu) && near(&v, &fv)
    });
    // An axis view's frame is kept exactly, so a plane only moved stays on that view's frame.
    let (u, v) = view.map_or((z0(u), z0(v)), axis_frame);
    Ok(ReferencePlane { view, origin, u, v, width_ft, height_ft, ..p.clone() })
}

/// `transform_reference` on a picture whether it is locked or not, its lock kept: a move of what the picture belongs to. None where it can't be moved that way (a mirror would turn it inside out).
pub(crate) fn carried_reference(p: &ReferencePlane, m: &Mat4) -> Option<ReferencePlane> {
    let next = transform_reference(&ReferencePlane { locked: false, ..p.clone() }, m).ok()?;
    Some(ReferencePlane { locked: p.locked, ..next })
}

/// The companion with every reference picture moved by `m` with the whole ship (transformDesign, scaleShip), by transformReference, so the pictures stay on the hull they were traced for. A locked picture moves too. The sketches go with them: those on a picture scale with its size, those in the view move by `m`; and the gradient fills and the masks by shape of the paint layers.
pub fn follow_references(c: &Arc<Companion>, m: &Mat4) -> Result<Arc<Companion>, SohError> {
    if is_identity(m) {
        return Ok(c.clone());
    }
    // A gradient fill and a mask by the ship's shape are in feet, so they go with the ship too.
    let mut c = c.clone();
    if let Some(s) = &c.surface {
        let moved = move_layers(s, m);
        if !Arc::ptr_eq(&moved, s) {
            c = Arc::new(Companion { surface: Some(moved), ..(*c).clone() });
        }
    }
    let mut out = follow_world_sketches(&c, m);
    let mut references: Option<Vec<ReferencePlane>> = None;
    for (i, p) in c.references.iter().enumerate() {
        if let Some(next) = carried_reference(p, m) {
            out = follow_picture_size(&out, p, &next);
            references.get_or_insert_with(|| (*c.references).clone())[i] = next;
        }
    }
    Ok(references.map_or_else(|| out.clone(), |r| Arc::new(Companion { references: Arc::new(r), ..(*out).clone() })))
}

/// `surface` with the files its textures' sources name renamed (old path to new), the part a piece holds of one with it; `surface` itself when none was.
pub fn rename_sources(surface: &Arc<SurfaceEntry>, renamed: &Rec<String>) -> Arc<SurfaceEntry> {
    rename_sources_but(surface, renamed, &|_| false)
}

/// The same, but for the files `stays` names.
fn rename_sources_but(surface: &Arc<SurfaceEntry>, renamed: &Rec<String>, stays: &dyn Fn(&Text) -> bool) -> Arc<SurfaceEntry> {
    let to = |f: &Text| -> Text { renamed.get(f).filter(|_| !stays(f)).map_or_else(|| f.clone(), |t| t.as_str().into()) };
    let mut textures: Option<Vec<SurfaceTexture>> = None;
    for (i, t) in surface.textures.iter().enumerate() {
        let TextureSource::File { file: was, original: first } = &t.source else { continue };
        let (file, original) = (to(was), first.as_ref().map(to));
        if file == *was && original == *first {
            continue;
        }
        // The part a piece holds (crop) names the file it was measured on: the source's own goes with it.
        let crop = t.crop.clone().map(|c| if c.file == *was { SourceCrop { file: file.clone(), ..c } } else { c });
        let source_hash = t.source_hash.clone().map(|h| if h.file == *was { SourceHash { file: file.clone(), ..h } } else { h });
        textures.get_or_insert_with(|| (*surface.textures).clone())[i] = SurfaceTexture { source: TextureSource::File { file, original }, crop, source_hash, ..t.clone() };
    }
    textures.map_or_else(|| surface.clone(), |t| Arc::new(SurfaceEntry { textures: Arc::new(t), ..(**surface).clone() }))
}

/// The companion with each reference picture whose file `renamed` names (old relative path to new) under its new name, and each texture of the list whose source file or original it names, and each paint layer's file; `c` itself when none is. Pictures live in references/ and texture sources in textures/, so one map renames both after a save. The document asks once for each state (document.rs `in_every_state`), so one reached twice stays one object.
pub fn rename_reference_files_in(c: &Arc<Companion>, renamed: &Rec<String>) -> Arc<Companion> {
    let mut references: Option<Vec<ReferencePlane>> = None;
    for (i, p) in c.references.iter().enumerate() {
        if let Some(to) = renamed.get(&p.file) {
            references.get_or_insert_with(|| (*c.references).clone())[i].file = to.as_str().into();
        }
    }
    let surface = c.surface.as_ref().map(|s| {
        // A name this state holds an unsaved image under is not the file on disk that was renamed.
        let held = |f: &Text| s.unsaved.as_ref().is_some_and(|u| u.get(f).is_some());
        let files = renamed.iter().map(|(from, to)| (from.clone(), RenameLayerFilesFiles { file: to.as_str().into(), sha256: None })).collect();
        rename_layer_files(&rename_sources_but(s, renamed, &held), &files)
    });
    let same = references.is_none() && surface.as_ref().zip(c.surface.as_ref()).is_none_or(|(a, b)| Arc::ptr_eq(a, b));
    if same {
        return c.clone();
    }
    Arc::new(Companion { references: references.map_or_else(|| c.references.clone(), Arc::new), surface, ..(**c).clone() })
}
