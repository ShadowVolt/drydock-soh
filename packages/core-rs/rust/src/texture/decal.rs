// SPDX-License-Identifier: MIT
//! Decals and the marking layer. Both build Decal parts (type 65, AuScDecal: an AuScMeshBase, the same body as a Mesh,
//! OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:10968-11034, OpenShoresMain@5972fc2
//! src/lib/data/designs/auscparts.cpp:22040-22109). The designer draws Decal parts after the solid faces, always blended
//! (GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA), whatever their opacity, and with glPolygonOffset(-1, -1)
//! (OpenShoresMain@5972fc2 src/lib/atom/entities/design/dadesigner.cpp:4566-4651; -1, 0 on a ship, OpenShoresMain@5972fc2
//! src/lib/atom/entities/vehicles/dasc.cpp:17726-17762). A face of opacity exactly 1 is drawn in the opaque pass, before
//! anything translucent; the faces made here take opacity MARKING_OPACITY, so they are drawn after it, behind any Window
//! drawn over them (a Window writes depth first, so a marking seen through one is lost). They sit `offset_ft` off the
//! surface, which a Decal doesn't need to win its depth test and other views may.
//! decal_faces: one quad over a face, its UVs a region of a decal sheet. marking_layer: overlay faces over only the areas
//! the marks cover, atlas-mapped onto one transparent sheet with the marks baked in (tiled plating stays on the hull).

// `!(x > 0)` refuses a NaN too, as the original does.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::companion::{Axis, Depth};
use crate::format::binary::QColor;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::{encode_face_attr, FaceAttr};
use crate::format::header::PALETTE_SIZE;
use crate::format::part_types::{HULL, MESH};
use crate::format::parts::{Part, PartBody, PartId, StateId};
use crate::given::{FacesOrAll, StateOrAll};
use crate::js::jsmath::{cos, hypot2, sin};
use crate::js::jsnum::{fround, js_max, js_min, js_round, to_js_string};
use crate::js::map::JsMap;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::commands::FaceRef;
use crate::planned::Makers;
use crate::texture::atlas::{atlas_uv, bake_atlas, sample_fitted, AtlasMark, AtlasUVOpts, BakeAtlasOpts, Material, Mips, ATLAS_IMAGE_PX, ATLAS_MARK_DEPTH_FT};
use crate::texture::charts::{face_geom, FaceGeom};
use crate::texture::image::{Image, Rgba};
use crate::texture::report::uv_report;
use crate::texture::uv::{UvSelection, UvSelectionInclude};
use crate::vec3::{add_scaled, cross, dot, length, scale, sub, unit_div_over, Vec2, Vec3};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The default gap between a decal or marking face and the surface under it, in feet: the median gap of the community
/// samples' Decal-part faces that sit off the surface at all (AEC Draco 0.042 ft over 18 faces, AEC Starseeker 0.028 ft
/// over 113; pooled median 0.033 over 131, rounded). Most of their Decal faces lie in the surface itself, relying on the
/// designer's polygon offset.
pub const DECAL_OFFSET_FT: f64 = 0.03;
/// The gaps allowed: at least the overlay rule's floor plus a margin for f32 positions, at most OVERLAY_GAP_FT.
pub const DECAL_OFFSET_RANGE_FT: [f64; 2] = [0.005, 0.15];
/// Decal and marking faces' opacity: just under 1, so the game draws them in its blended pass. A part other than a Decal
/// needs that for soft edges (a face of opacity exactly 1 draws with blending off, so antialiased edge texels draw solid,
/// fringed: OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:2265-2276, OpenShoresMain@5972fc2
/// src/lib/atom/entities/vehicles/dasc.cpp:17605-17768); a Decal blends at 1 too (OpenShoresMain@5972fc2
/// src/lib/atom/entities/vehicles/dasc.cpp:17735-17750). At 0.99 a mark's opaque texels stay effectively solid. What each
/// choice costs on a Decal part: at 0.99 a mark seen through a Window is lost (the Window is drawn first and writes depth,
/// OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:17835-17846); at 1 it is drawn in the opaque pass, so
/// it shows through, and still blends. Which to use is an open decision.
pub const MARKING_OPACITY: f64 = 0.99;
/// How far past a mark's rectangle its overlay faces reach, in feet (room for the antialiased edge).
pub const MARK_MARGIN_FT: f64 = 0.1;

const MARK_FACING: f64 = 0.5;

#[derive(Clone)]
pub struct DecalFacesRegion {
    pub sheet_slot: u8,
    pub uv: [f64; 4],
}

#[derive(Clone)]
pub struct DecalFacesOpts {
    pub at: Vec3,
    pub size_ft: Vec2,
    pub rotate_deg: Option<f64>,
    pub offset_ft: Option<f64>,
    pub opacity: Option<f64>,
}

/// A mark for markingLayer: an AtlasMark, and optionally a paint color that colors it (a stencil).
#[derive(Clone)]
pub struct MarkingMark {
    pub image: Arc<Image>,
    pub at: Vec3,
    pub up: Vec3,
    pub normal: Vec3,
    pub size_ft: Vec2,
    pub depth_ft: Option<f64>,
    /// Paint the mark's faces this color at alpha 1 (the shader mixes paint over the texel by the paint's alpha, OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/Sc.f.glsl:80-81, for a face with no look), so its sheet region holds only the shape: marks of one image share one region whatever their colors. Draw single-color stencils in white.
    pub paint: Option<Rgba>,
}

#[derive(Clone)]
pub struct MarkingLayer {
    /// The faces of each Decal part to add, one per marked part (by the part it lies over).
    pub parts: Vec<MarkingLayerPart>,
    pub image: Image,
    /// Texels per foot of the sheet: for regions, the lowest of those drawn below their image's own size.
    pub px_per_ft: f64,
    pub notes: Vec<String>,
    /// The sheet regions, when marks share them (mirror or paint): one per distinct image.
    pub regions: Option<f64>,
}

#[derive(Clone)]
pub struct MarkingLayerPart {
    pub over: PartId,
    pub faces: Arc<Mesh>,
}

#[derive(Clone)]
pub struct MarkingLayerOpts {
    pub slot: u8,
    pub image_px: Option<f64>,
    pub offset_ft: Option<f64>,
    pub margin_px: Option<f64>,
    pub opacity: Option<f64>,
    pub mirror: Option<Axis>,
    pub depth: Option<Depth>,
}

#[derive(Clone)]
pub struct MarkingLayerAddDecal {
    pub design: Arc<Design>,
    pub id: PartId,
}

fn unit(a: &Vec3) -> Vec3 {
    unit_div_over(a, length(a), 0.0).unwrap_or([0.0; 3])
}

fn check_offset(v: Option<f64>, what: &str) -> Result<f64, SohError> {
    let (o, [lo, hi]) = (v.unwrap_or(DECAL_OFFSET_FT), DECAL_OFFSET_RANGE_FT);
    if (lo..=hi).contains(&o) { Ok(o) } else { Err(SohError::new(format!("{what}: offsetFt must be feet from {lo} to {hi}, so the face lies over the surface and still counts as an overlay"))) }
}

fn check_opacity(v: Option<f64>, what: &str) -> Result<f64, SohError> {
    let o = v.unwrap_or(MARKING_OPACITY);
    if o > 0.0 && o <= 1.0 { Ok(o) } else { Err(SohError::new(format!("{what}: opacity must be above 0 and at most 1"))) }
}

fn all_finite(v: &[f64]) -> bool {
    v.iter().all(|x| x.is_finite())
}

/// Adds a triangle face with corners a, b, c counter-clockwise seen from outside (stored clockwise, as the game has it).
fn tri(out: &mut MeshBuilder, [a, b, c]: [&Vec3; 3], uv: [Vec2; 3], n: &Vec3, attr: &[u8]) {
    for (p, uv) in [(a, uv[0]), (c, uv[2]), (b, uv[1])] {
        out.corner(*p, *n, uv.map(fround), &[0]);
    }
    out.face(1, attr, &[], None);
}

/// A part's mesh: its own, or that of a state (the one it is in when none is named).
fn mesh_of(p: &Part, state: Option<StateId>) -> Option<&Arc<Mesh>> {
    match &p.body {
        PartBody::List { mesh, .. } | PartBody::Quad { mesh, .. } => Some(mesh),
        PartBody::State(b) => b.meshes.iter().find(|m| m.state == state.unwrap_or(b.current)).map(|m| &m.mesh),
        PartBody::Path(_) => None,
    }
}

/// decalFaces(d, target, region, opts): a decal quad (two triangle faces) over face `target`, centered at `at` put onto
/// the face's plane, `size_ft` [width, height], its top toward world up (+z; +y on a face that looks up or down) turned
/// `rotate_deg` counter-clockwise, `offset_ft` out along the face's normal (default DECAL_OFFSET_FT), its UVs exactly
/// `region.uv` [u0, v0, u1, v1] on palette slot `region.sheet_slot`, at opacity MARKING_OPACITY.
pub fn decal_faces(d: &Arc<Design>, target: &FaceRef, region: &DecalFacesRegion, opts: &DecalFacesOpts) -> Result<Arc<Mesh>, SohError> {
    const WHAT: &str = "can't make the decal";
    let refuse = |m: String| Err(SohError::new(format!("{WHAT}: {m}")));
    let Some(p) = d.parts.held(target.part) else { return refuse(format!("there is no part {}", target.part)) };
    let Some(m) = mesh_of(p, target.state).filter(|m| target.face < m.faces()) else { return refuse(format!("part {} has no face {}", p.id, target.face)) };
    let g = face_geom((m, target.face));
    if !(g.area > 0.0) {
        return refuse(format!("face {} of part {} has no area", target.face, target.part));
    }
    if usize::from(region.sheet_slot) >= PALETTE_SIZE {
        return refuse(format!("region.sheetSlot must be a palette slot, 0 to {}", PALETTE_SIZE - 1));
    }
    if !all_finite(&region.uv) {
        return refuse("region.uv must be [u0, v0, u1, v1]".to_string());
    }
    if !all_finite(&opts.at) {
        return refuse("at must be [x, y, z]".to_string());
    }
    if !opts.size_ft.iter().all(|x| x.is_finite() && *x > 0.0) {
        return refuse("sizeFt must be [width, height], feet above 0".to_string());
    }
    let rot = opts.rotate_deg.unwrap_or(0.0);
    if !rot.is_finite() {
        return refuse("rotateDeg must be a number of degrees".to_string());
    }
    let off = check_offset(opts.offset_ft, WHAT)?;
    let opacity = check_opacity(opts.opacity, WHAT)?;
    let n = g.normal;
    let world: Vec3 = if n[2].abs() > 0.9 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] };
    let up = unit(&sub(&world, &scale(&n, dot(&world, &n))));
    let right = cross(&up, &n);
    let r = (rot * std::f64::consts::PI) / 180.0;
    let (c, s) = (cos(r), sin(r));
    let (right, up) = (add_scaled(&scale(&right, c), &up, s), add_scaled(&scale(&up, c), &right, -s));
    let center = add_scaled(&opts.at, &n, off - dot(&sub(&opts.at, &g.centroid), &n));
    let [w, h] = opts.size_ft.map(|x| x / 2.0);
    let corner = |sx: f64, sy: f64| add_scaled(&add_scaled(&center, &right, sx * w), &up, sy * h);
    let [u0, v0, u1, v1] = region.uv;
    let attr = encode_face_attr(&FaceAttr { tex_index: Some(region.sheet_slot), opacity: Some(opacity as f32), ..FaceAttr::default() });
    let (bl, br, tr, tl) = (corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0));
    let mut out = MeshBuilder::new(2, 2);
    tri(&mut out, [&bl, &br, &tr], [[u0, v0], [u1, v0], [u1, v1]], &n, &attr);
    tri(&mut out, [&bl, &tr, &tl], [[u0, v0], [u1, v1], [u0, v1]], &n, &attr);
    Ok(out.finish(None))
}

/// Clips a convex polygon (2D) to x ≥ bound, or to x ≤ bound (`keep_below`), on axis k.
fn clip(poly: &[Vec3], k: usize, bound: f64, keep_below: bool) -> Vec<Vec3> {
    let mut out = Vec::with_capacity(poly.len() + 1);
    let inside = |p: &Vec3| if keep_below { p[k] <= bound } else { p[k] >= bound };
    for (i, a) in poly.iter().enumerate() {
        let b = &poly[(i + 1) % poly.len()];
        let (ia, ib) = (inside(a), inside(b));
        if ia {
            out.push(*a);
        }
        if ia != ib {
            let t = (bound - a[k]) / (b[k] - a[k]);
            out.push(std::array::from_fn(|c| a[c] + (b[c] - a[c]) * t));
        }
    }
    out
}

/// `v` reflected across the plane through the origin square to axis k.
fn reflect(mut v: Vec3, k: usize) -> Vec3 {
    v[k] = -v[k];
    v
}

fn near3(a: &Vec3, b: &Vec3, tol: f64) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() <= tol)
}

/// Alpha snapped at 50%: a texel is the mark's color, opaque, or clear black.
fn snap_alpha(img: &mut Image) {
    for px in img.data.as_chunks_mut::<4>().0.iter_mut() {
        if px[3] >= 128 {
            px[3] = 255;
        } else {
            px.fill(0);
        }
    }
}

/// A mark's piece on one triangle of a surface: the clipped polygon in the mark's frame [across, up, out], and in the world.
struct Hit {
    mark: usize,
    over: PartId,
    n: Vec3,
    q: Vec<Vec3>,
    pts: Vec<Vec3>,
}

/// What both layouts are made with, checked.
struct Layer {
    slot: u8,
    image_px: f64,
    opacity: f32,
    margin_px: Option<f64>,
}

const LAYER: &str = "can't make the marking layer";
/// Adds a Decal part holding faces (the build layer's add_part_of_type; texture sits below build).
type AddDecal<'a> = &'a mut dyn FnMut(&Arc<Design>, &Arc<Mesh>) -> Result<MarkingLayerAddDecal, SohError>;

/// markingLayer(d, marks, { slot, imagePx?, offsetFt?, marginPx?, opacity?, mirror?, depth? }): the marking layer. For
/// each mark, the Hull and Mesh faces it lands on (facing its way within 60°, in its depth window, as bake_atlas places
/// marks) are clipped to its rectangle plus MARK_MARGIN_FT, and copied `offsetFt` out along their normals, onto one
/// transparent sheet of `imagePx` (default 512) in palette slot `slot` (alpha 0 everywhere a mark doesn't cover). Only the
/// marked areas carry the sheet, so its px per ft is far above a whole-hull atlas's.
///
/// By default the copies are atlas-mapped and the marks baked over them. With `mirror` ('x', 'y' or 'z') each mark is also
/// placed reflected across that axis's zero plane (unless the list already has it); with `mirror`, or any mark's `paint`,
/// the sheet is laid out by region instead: one rectangle per distinct image, each mark's faces mapped onto its image's
/// rectangle in the mark's own frame (u across as it reads, v up). So a mirrored mark samples the same texels with u
/// running the other way round the ship, and its lettering still reads; and a painted mark's region holds its shape in
/// white, colored by the faces' paint. `depth` 1 snaps coverage at 50% (no soft edges), so the sheet is a true two-color
/// stencil; 'auto' (the default), 8 and 32 keep the antialiased edges.
pub fn marking_layer(d: &Arc<Design>, marks: &[MarkingMark], opts: &MarkingLayerOpts, add_decal: AddDecal<'_>) -> Result<MarkingLayer, SohError> {
    let refuse = |m: String| Err(SohError::new(format!("{LAYER}: {m}")));
    if marks.is_empty() {
        return refuse("marks lists at least one mark".to_string());
    }
    // Every path checks the slot here (the region path writes it straight into the faces): the game reads texIndex & 0x0f.
    if usize::from(opts.slot) >= PALETTE_SIZE {
        return refuse(format!("slot must be a palette slot, 0 to {}", PALETTE_SIZE - 1));
    }
    let off = check_offset(opts.offset_ft, LAYER)?;
    let layer = Layer { slot: opts.slot, image_px: opts.image_px.unwrap_or(ATLAS_IMAGE_PX), opacity: check_opacity(opts.opacity, LAYER)? as f32, margin_px: opts.margin_px };
    for (i, mk) in marks.iter().enumerate() {
        if !mk.size_ft.iter().all(|x| x.is_finite() && *x > 0.0) {
            return refuse(format!("mark {i}: sizeFt must be [width, height], feet above 0"));
        }
        for (k, v) in [("at", &mk.at), ("up", &mk.up), ("normal", &mk.normal)] {
            if !all_finite(v) {
                return refuse(format!("mark {i}: {k} must be [x, y, z]"));
            }
        }
        if mk.paint.is_some_and(|p| !p.rgb.iter().chain(&p.a).all(|c| (0.0..=255.0).contains(c))) {
            return refuse(format!("mark {i}: paint is [r, g, b] or [r, g, b, a], each 0 to 255"));
        }
    }
    // The marks to place: those given, and with mirror each one's reflection that the list doesn't already hold.
    let mut all = marks.to_vec();
    if let Some(axis) = opts.mirror {
        let k = match axis {
            Axis::X => 0,
            Axis::Y => 1,
            Axis::Z => 2,
        };
        for mk in marks {
            let r = MarkingMark { at: reflect(mk.at, k), up: reflect(mk.up, k), normal: reflect(mk.normal, k), ..mk.clone() };
            let same = |a: &MarkingMark| near3(&a.at, &r.at, 1e-3) && near3(&unit(&a.normal), &unit(&r.normal), 1e-3) && near3(&unit(&a.up), &unit(&r.up), 1e-3);
            if !same(mk) && !all.iter().any(|a| Arc::ptr_eq(&a.image, &mk.image) && same(a)) {
                all.push(r);
            }
        }
    }
    let regional = opts.mirror.is_some() || all.iter().any(|m| m.paint.is_some());
    // Each mark's pieces: the parts of surface triangles it covers, in its frame [across, up, out] and in the world.
    let surfaces: Vec<(PartId, &Arc<Mesh>, Vec<FaceGeom>)> = d
        .parts
        .iter()
        .filter(|p| p.ty == HULL || p.ty == MESH)
        .filter_map(|p| mesh_of(p, None).map(|m| (p.id, m, (0..m.faces()).map(|f| face_geom((m, f))).collect())))
        .collect();
    let mut hits: Vec<Hit> = vec![];
    for (i, mk) in all.iter().enumerate() {
        let n = unit(&mk.normal);
        let up = unit(&sub(&mk.up, &scale(&n, dot(&mk.up, &n))));
        if length(&n) == 0.0 || length(&up) == 0.0 {
            return refuse(format!("mark {i}: normal and up must be non-zero and not parallel"));
        }
        let right = cross(&up, &n);
        let depth = mk.depth_ft.unwrap_or(ATLAS_MARK_DEPTH_FT);
        let (hw, hh) = (mk.size_ft[0] / 2.0 + MARK_MARGIN_FT, mk.size_ft[1] / 2.0 + MARK_MARGIN_FT);
        // A region layout gives each mark faces of its own: later marks sit a hair further out, so overlaps don't fight.
        let o = if regional { js_min(DECAL_OFFSET_RANGE_FT[1], off + 0.002 * i as f64) } else { off };
        for (over, m, geoms) in &surfaces {
            let pos = m.shape.pos.view();
            for (f, g) in geoms.iter().enumerate() {
                let c = dot(&g.normal, &n);
                if !(g.area > 0.0) || c < MARK_FACING {
                    continue;
                }
                let slope = js_max(0.0, 1.0 - c * c).sqrt() / c;
                for [a, b, e] in pos.tris_of(m.tris(f as u32)) {
                    // In the mark's frame: [across, up, out].
                    let start = [a, e, b].map(|p| {
                        let q = sub(p, &mk.at);
                        [dot(&q, &right), dot(&q, &up), dot(&q, &n)]
                    });
                    let poly = clip(&clip(&clip(&clip(&start, 0, -hw, false), 0, hw, true), 1, -hh, false), 1, hh, true);
                    if poly.len() < 3 {
                        continue;
                    }
                    let [cx, cy, cz]: Vec3 = std::array::from_fn(|k| poly.iter().fold(0.0, |s, q| s + q[k]) / poly.len() as f64);
                    if cz.abs() > depth + hypot2(cx, cy) * slope {
                        continue;
                    }
                    let place = |q: &Vec3| add_scaled(&add_scaled(&add_scaled(&add_scaled(&mk.at, &right, q[0]), &up, q[1]), &n, q[2]), &g.normal, o);
                    let pts = poly.iter().map(place).collect();
                    hits.push(Hit { mark: i, over: *over, n: g.normal, q: poly, pts });
                }
            }
        }
    }
    let mut r = if regional { region_layer(&all, &hits, &layer)? } else { atlas_layer(d, &all, &hits, &layer, add_decal)? };
    if opts.depth == Some(Depth::One) {
        snap_alpha(&mut r.image);
    }
    Ok(r)
}

/// Triangles fanned from a clipped polygon, skipping slivers.
fn fan(pts: &[Vec3], uv: impl Fn(usize) -> Vec2, n: &Vec3, attr: &[u8], out: &mut MeshBuilder) -> usize {
    let mut made = 0;
    for k in 1..pts.len() - 1 {
        let (a, b, e) = (&pts[0], &pts[k], &pts[k + 1]);
        if length(&cross(&sub(b, a), &sub(e, a))) / 2.0 < 1e-6 {
            continue;
        }
        tri(out, [a, b, e], [uv(0), uv(k), uv(k + 1)], n, attr);
        made += 1;
    }
    made
}

fn nothing_there() -> SohError {
    SohError::new(format!("{LAYER}: no Hull or Mesh surface faces the marks within their depth window"))
}

/// The faces of `hits`, by the part each lies over, those with no faces left out. `face` adds a hit's and counts them.
fn by_part_of(hits: &[Hit], face: impl Fn(&Hit, &mut MeshBuilder) -> usize) -> Result<Vec<(PartId, Arc<Mesh>)>, SohError> {
    let mut by_part: JsMap<PartId, (MeshBuilder, usize)> = JsMap::new();
    for h in hits {
        let (list, n) = by_part.get_or_set(h.over, || (MeshBuilder::new(0, 0), 0));
        *n += face(h, list);
    }
    let groups: Vec<_> = by_part.into_entries().filter(|(_, (_, n))| *n > 0).map(|(over, (list, _))| (over, list.finish(None))).collect();
    if groups.is_empty() { Err(nothing_there()) } else { Ok(groups) }
}

/// The default layout: the pieces atlas-mapped (as Decal parts on a scratch design) and the marks baked over them.
fn atlas_layer(d: &Arc<Design>, marks: &[MarkingMark], hits: &[Hit], opts: &Layer, add_decal: AddDecal<'_>) -> Result<MarkingLayer, SohError> {
    let attr = encode_face_attr(&FaceAttr { opacity: Some(opts.opacity), ..FaceAttr::default() });
    let groups = by_part_of(hits, |h, out| fan(&h.pts, |_| [0.0, 0.0], &h.n, &attr, out))?;
    // Lay the faces out on a scratch copy of the design, each group as a Decal part, then read back their UVs.
    let mut tmp = d.clone();
    let mut sel: Vec<UvSelection> = vec![];
    for (_, faces) in &groups {
        let r = add_decal(&tmp, faces)?;
        tmp = r.design;
        sel.push(UvSelection { part: r.id, faces: FacesOrAll::All, state: None::<StateOrAll>, include: Some(UvSelectionInclude::All), fault: None });
    }
    tmp = atlas_uv(&tmp, &sel, &AtlasUVOpts { slot: opts.slot, image_px: Some(opts.image_px), margin_px: opts.margin_px })?.0;
    let clear = Rgba { rgb: [0.0; 3], a: Some(0.0) };
    let laid_marks = marks.iter().map(|m| AtlasMark { image: m.image.clone(), at: m.at, up: m.up, normal: m.normal, size_ft: m.size_ft, depth_ft: m.depth_ft }).collect();
    let bake = bake_atlas(&tmp, &sel, &BakeAtlasOpts {
        image_px: Some(opts.image_px), material: Box::new(move |_, _, _| Material::Rgba(clear)), marks: Some(laid_marks), padding_px: None, margin_px: opts.margin_px, translucent: Some(true),
    })?;
    // Off the islands (and their 2-texel padding) the sheet is clear: alpha 0 and black, so mipmaps and a palette PNG see
    // nothing there (bake_atlas fills the space between islands with each island's mean color, alpha included).
    let laid: Vec<&Arc<Mesh>> = sel.iter().filter_map(|s| tmp.parts.held(s.part)).filter_map(|p| mesh_of(p, None)).collect();
    let mut image = bake.image;
    for (on, px) in island_mask(&laid, opts.image_px, 2).into_iter().zip(image.data.as_chunks_mut::<4>().0.iter_mut()) {
        if !on || px[3] == 0 {
            px.fill(0);
        }
    }
    let px_per_ft = uv_report(&tmp, &sel, Some(opts.image_px))?.px_per_ft.map_or(0.0, |p| p.min);
    let parts = groups.iter().zip(&laid).map(|((over, _), faces)| MarkingLayerPart { over: *over, faces: (*faces).clone() }).collect();
    Ok(MarkingLayer { parts, image, px_per_ft, notes: bake.notes, regions: None })
}

/// Texels of padding round each region, past the room its marks' margins need.
const REGION_PAD_PX: f64 = 2.0;

struct Region<'m> {
    image: &'m Arc<Image>,
    stencil: bool,
    ft: Vec2,
    marks: Vec<usize>,
}

/// A region's content size and margin in px, and where it packs.
#[derive(Clone, Copy)]
struct Spot {
    w: f64,
    h: f64,
    m: f64,
    x: f64,
    y: f64,
}

/// Where each region packs on a sheet `size` px across at `ppf` px per ft; None when they don't fit.
fn pack(list: &[Region<'_>], marks: &[MarkingMark], size: f64, ppf: f64) -> Option<Vec<Spot>> {
    let mut boxes: Vec<Spot> = list
        .iter()
        .map(|r| {
            // No more texels than the image has: a long stripe from a small image doesn't hold the lettering down. Each
            // axis is capped on its own, so a capped box can take a different aspect from the mark's feet; that is fine,
            // since the mark's faces map onto the whole box whatever its shape, and the cap only stops that axis from
            // growing past its image (more texels there would add nothing). The other axis still grows with ppf, so the
            // search stays monotonic: a box never shrinks as ppf rises.
            let w = js_max(1.0, js_min(js_round(r.ft[0] * ppf), f64::from(r.image.width)));
            let h = js_max(1.0, js_min(js_round(r.ft[1] * ppf), f64::from(r.image.height)));
            let need = r.marks.iter().fold(f64::NEG_INFINITY, |a, i| {
                let ft = marks[*i].size_ft;
                js_max(a, js_max((MARK_MARGIN_FT / ft[0]) * w, (MARK_MARGIN_FT / ft[1]) * h))
            });
            Spot { w, h, m: need.ceil() + REGION_PAD_PX, x: 0.0, y: 0.0 }
        })
        .collect();
    let mut order: Vec<usize> = (0..boxes.len()).collect();
    let tall = |b: &Spot| b.h + 2.0 * b.m;
    order.sort_by(|a, b| tall(&boxes[*b]).total_cmp(&tall(&boxes[*a])).then(a.cmp(b)));
    let (mut x, mut y, mut row_h) = (0.0, 0.0, 0.0);
    for i in order {
        let b = &mut boxes[i];
        let (bw, bh) = (b.w + 2.0 * b.m, b.h + 2.0 * b.m);
        if bw > size {
            return None;
        }
        if x + bw > size {
            (x, y, row_h) = (0.0, y + row_h, 0.0);
        }
        if y + bh > size {
            return None;
        }
        (b.x, b.y) = (x, y);
        x += bw;
        row_h = js_max(row_h, bh);
    }
    Some(boxes)
}

/// The region layout: one rectangle per distinct image (a painted mark's in white), each as large as the largest mark
/// using it but no more texels than its image has, packed in shelves at the highest px per ft that fits `image_px`
/// across; the sheet is cut to the height the shelves use. Each mark's pieces are mapped onto its image's rectangle in the
/// mark's own frame, so every mark samples its image the right way round.
fn region_layer(marks: &[MarkingMark], hits: &[Hit], opts: &Layer) -> Result<MarkingLayer, SohError> {
    let size = opts.image_px;
    let mut list: Vec<Region<'_>> = vec![];
    let mut region_of = vec![usize::MAX; marks.len()];
    for (i, mk) in marks.iter().enumerate() {
        if !hits.iter().any(|h| h.mark == i) {
            continue;
        }
        let stencil = mk.paint.is_some();
        // Images with the same pixels share a region.
        let same = |r: &Region<'_>| r.stencil == stencil && (Arc::ptr_eq(r.image, &mk.image) || (r.image.width, r.image.height) == (mk.image.width, mk.image.height) && r.image.data == mk.image.data);
        region_of[i] = match list.iter().position(same) {
            Some(k) => {
                let r = &mut list[k];
                r.ft = [js_max(r.ft[0], mk.size_ft[0]), js_max(r.ft[1], mk.size_ft[1])];
                r.marks.push(i);
                k
            }
            None => {
                list.push(Region { image: &mk.image, stencil, ft: mk.size_ft, marks: vec![i] });
                list.len() - 1
            }
        };
    }
    if list.is_empty() {
        return Err(nothing_there());
    }
    let (mut lo, mut hi) = (0.0, size);
    for _ in 0..40 {
        let mid = (lo + hi) / 2.0;
        if pack(&list, marks, size, mid).is_some() {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let Some(boxes) = (if lo > 0.0 { pack(&list, marks, size, lo) } else { None }) else {
        return Err(SohError::new(format!("{LAYER}: the marks' regions don't fit a {} px sheet; use a larger imagePx", to_js_string(size))));
    };
    // The sheet is image_px wide and only as tall as the regions need (a multiple of 8 px): fewer texels, less memory.
    let used = boxes.iter().fold(f64::NEG_INFINITY, |a, b| js_max(a, b.y + b.h + 2.0 * b.m));
    let tall = js_min(size, (used / 8.0).ceil() * 8.0);
    let mut img = Image::new(size, tall, None)?;
    let level = |v: f64| js_max(0.0, js_min(255.0, js_round(v))) as u8;
    for (r, b) in list.iter().zip(&boxes) {
        let mips = Mips::of(r.image);
        let ratio = [f64::from(r.image.width) / b.w, f64::from(r.image.height) / b.h];
        let (left, top) = ((b.x + b.m) as usize, (b.y + b.m) as usize);
        for y in 0..b.h as usize {
            for x in 0..b.w as usize {
                let mut c = [0.0; 4];
                sample_fitted(&mips, [(x as f64 + 0.5) / b.w, (y as f64 + 0.5) / b.h], ratio, [1.0 / b.w, 1.0 / b.h], 1.0, &mut c);
                let a = c[3];
                if !(a > 0.0) {
                    continue;
                }
                let j = ((top + y) * size as usize + left + x) * 4;
                for ch in 0..3 {
                    img.data[j + ch] = if r.stencil { 255 } else { level((c[ch] * 255.0) / a) };
                }
                img.data[j + 3] = level(a);
            }
        }
    }
    let attrs: Vec<Vec<u8>> = marks
        .iter()
        .map(|mk| {
            let wide = |v: f64| js_round(v) as u16 * 0x101;
            let paint = mk.paint.map(|p| QColor { spec: 1, a: 0xffff, r: wide(p.rgb[0]), g: wide(p.rgb[1]), b: wide(p.rgb[2]), pad: 0 });
            encode_face_attr(&FaceAttr { tex_index: Some(opts.slot), opacity: Some(opts.opacity), paint, ..FaceAttr::default() })
        })
        .collect();
    let groups = by_part_of(hits, |h, out| {
        let (ft, b) = (marks[h.mark].size_ft, &boxes[region_of[h.mark]]);
        let uv = |k: usize| {
            let (fx, fy) = (h.q[k][0] / ft[0] + 0.5, 0.5 - h.q[k][1] / ft[1]);
            [(b.x + b.m + fx * b.w) / size, 1.0 - (b.y + b.m + fy * b.h) / tall]
        };
        fan(&h.pts, uv, &h.n, &attrs[h.mark], out)
    })?;
    let notes = boxes
        .iter()
        .filter(|b| b.h < 12.0)
        .map(|b| format!("a mark region is {} px tall on the sheet; lettering under about 12 px won't read. Use a larger imagePx, or fewer distinct images.", to_js_string(b.h)))
        .collect();
    // The sheet's px per ft: the lowest of the regions drawn below their image's own size (the others hold every texel
    // their image has), or of all of them when every region does.
    let least = |capped: bool| {
        list.iter()
            .zip(&boxes)
            .filter(|(r, b)| capped || !(b.w >= f64::from(r.image.width) || b.h >= f64::from(r.image.height)))
            .fold(f64::INFINITY, |a, (r, b)| js_min(a, js_min(b.w / r.ft[0], b.h / r.ft[1])))
    };
    let free = least(false);
    let px_per_ft = if free == f64::INFINITY { least(true) } else { free };
    let parts = groups.into_iter().map(|(over, faces)| MarkingLayerPart { over, faces }).collect();
    Ok(MarkingLayer { parts, image: img, px_per_ft, notes, regions: Some(list.len() as f64) })
}

/// The texels whose center lies in a face's triangle in UV space (v up from the bottom row), grown by `rings`.
fn island_mask(meshes: &[&Arc<Mesh>], side: f64, rings: usize) -> Vec<bool> {
    let size = side as usize;
    let mut m = vec![false; size * size];
    for mesh in meshes {
        for t in 0..mesh.uv.len() as u32 / 3 {
            let uv: [Vec2; 3] = std::array::from_fn(|k| mesh.uv.at(3 * t + k as u32));
            let (x, y) = (uv.map(|c| c[0] * side), uv.map(|c| (1.0 - c[1]) * side));
            let den = (y[1] - y[2]) * (x[0] - x[2]) + (x[2] - x[1]) * (y[0] - y[2]);
            if !(den.abs() > 1e-12) {
                continue;
            }
            let span = |v: &[f64; 3]| js_max(0.0, js_min(js_min(v[0], v[1]), v[2]).floor()) as usize..js_min(side - 1.0, js_max(js_max(v[0], v[1]), v[2]).ceil()) as usize + 1;
            for py in span(&y) {
                for qx in span(&x) {
                    let (cx, cy) = (qx as f64 + 0.5, py as f64 + 0.5);
                    let a = ((y[1] - y[2]) * (cx - x[2]) + (x[2] - x[1]) * (cy - y[2])) / den;
                    let b = ((y[2] - y[0]) * (cx - x[2]) + (x[0] - x[2]) * (cy - y[2])) / den;
                    if a >= -1e-9 && b >= -1e-9 && 1.0 - a - b >= -1e-9 {
                        m[py * size + qx] = true;
                    }
                }
            }
        }
    }
    for _ in 0..rings {
        let was = m.clone();
        for i in (0..m.len()).filter(|i| was[*i]) {
            let (x, y) = (i % size, i / size);
            for yy in y.saturating_sub(1)..=(y + 1).min(size - 1) {
                for xx in x.saturating_sub(1)..=(x + 1).min(size - 1) {
                    m[yy * size + xx] = true;
                }
            }
        }
    }
    m
}
