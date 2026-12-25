// SPDX-License-Identifier: MIT
//! Unit 5A-6's bindings (see harness.rs): sheets, the palette's slots, islands packed, UV edits, and layers committed.
//!
//! What gives or takes an Image or a function has no `h:` op. It runs here by name, so that a test
//! can compare it:
//! - `harness.transferLook`, `harness.resized`, `harness.bakeSheet`, `harness.planAtlas`: pictures, pixel for pixel.
//! - `harness.writeSheet`, `harness.redrawTexture`, `harness.drawSheet` (with afterDrawing on what it gave),
//!   `harness.eachRaster`, `harness.keepStackLook`: a picture put on a design, with all they give.
//! - `harness.mapped`: toPiece, fromPiece, toPx and fromPx at points. `harness.shareInside`, `harness.placeInRegion`,
//!   `harness.squeezedByFixed`: with the function each takes given as its numbers.
//! - `harness.packReport`, `harness.transformTold`: what packIslands and transformUVTold say beside their edit.
//!   `harness.redrawSource`: that edit, which the op table doesn't have, on a design with its companion.
//!
//! A face given beside its design is the design's own, looked up by its part, its state and its number. One given alone is a
//! mesh of its own.

use super::Bindings;
use crate::api::plain_out::design_value;
use super::common::{design, maybe, option, yes};
use super::format::{at, each, field, flag, float, floats, int, list, map, opt, raw, word, wrong, Res};
use crate::api::plain_out::{arg, plain, plain_names, Plain};
use crate::api::plain_companion::Js;
use super::surface::{companion, entry_of, entry_value, pixels_value, sources_of, stack_of, texture_of};
use super::num as number;
use crate::checks::blueprint_v2::CompressedSizeCheck;
use crate::companion::surface_uv::mesh_faces;
use crate::companion::text::write_companion;
use crate::companion::{Depth, SurfaceEntry, SurfaceTexture, Text, TextureSource, UvLayer};
use crate::format::design::Design;
use crate::format::parts::{PartId, StateId};
use crate::format::view::{self, num, nums, object, or_undef, text, whole_design};
use crate::given::{MeshFace, OrAuto};
use crate::js::json::{string_value, Map};
use crate::js::map::{JsMap, JsSet};
use crate::model::args::FromValue;
use crate::model::change::Who;
use crate::model::document::DesignDocument;
use crate::model::edit::{Command, Cx, Edit, State};
use crate::ops::Ops;
use crate::texture::atlas_sheet::{self as sheet, AtlasPlan, LookSource, ReductionFigures, RelaidIsland, SheetForResult, SheetIsland, SheetIslandFace, WriteSheetO, WriteSheetResult};
use crate::texture::auto_density::{self as auto, AutoDensity, AutoDensityCapped, AutoDensityFrom, DensityRole};
use crate::texture::image::Image;
use crate::texture::look::{self, FaceUvs, KeepLookO, OwnTexels, RelaidKind, TransferLookO, TransferLookResultBoxArea};
use crate::texture::pack_islands::{self as pack, IslandBox, IslandPackReport, IslandPackReportPxPerFt, IslandPackReportWaste, LayoutIslandsO, Laying, Listed, PlaceInRegionO, Rect, Region};
use crate::texture::paint::commit::{self, DrawSheetO, DrawnSheet};
use crate::texture::paint::reduce::{Shown, Stored};
use crate::texture::paint::relay::{self, KeepStackLookO, KeepStackLookOKeepOn};
use crate::texture::paint::stamp;
use crate::texture::slots::{self, PaletteReport, PaletteReportMemory, PaletteReportSlotHolds, PaletteReportTextureKind, RedrawSource, RedrawTextureO, SourceUse};
use crate::texture::source_crop::{Part, RepackedPlaces};
use crate::texture::surface_state::{in_rect, FaceAt};
use crate::texture::uv::{MeshSelection, UvSelection};
use crate::texture::uv_edits::{self as edits, KeepLooksO, Laid, LaidFace, MeshKey, RunEditOfO, UvTarget, UvTransform};
use crate::vec3::Vec2;
use crate::wire::Value;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

type Tri = [Vec2; 3];

plain_names!(DensityRole, AutoDensityCapped, RelaidKind, PaletteReportTextureKind, PaletteReportSlotHolds);
plain! {
    AutoDensity { px_per_ft, sheet_px, decoded_bytes, worst_compressed_bytes, capped, max_side_px, notes }
    AutoDensityFrom { area_ft2, role, depth, existing_px_per_ft[?], memory_free, compressed_free }
    ReductionFigures { worst, mean, changed_pct }
    SheetForResult { px_per_ft, side, max_side, notes }
    Rect { x, y, w, h }
    IslandBox { id, w, h, pinned[?] }
    TransferLookResultBoxArea { x0, y0, x1, y1 }
    IslandPackReport { px_per_ft, waste, sheet_px, decoded_bytes, moved, pinned }
    IslandPackReportPxPerFt { min, median, max }
    IslandPackReportWaste { before, after }
    PaletteReportMemory { bytes, limit, share }
}

// ------------------------------------------------------------------ names, points and faces

fn t16(t: &Text) -> Value {
    string_value(&t.to_units())
}
fn ids(l: &[Text]) -> Value {
    Value::List(l.iter().map(t16).collect())
}
fn name_of(v: &Value) -> Res<Text> {
    Ok(match v {
        Value::Wtf16(u) => Text::from_units(u),
        v => Text::from(word(v)?),
    })
}
fn what(a: &[Value], i: usize) -> Res<&str> {
    word(at(a, i))
}
fn layer_of(v: &Value) -> Res<UvLayer> {
    match word(v)? {
        "base" => Ok(UvLayer::Base),
        "effect" => Ok(UvLayer::Effect),
        _ => wrong("a layer"),
    }
}
fn of<T: Plain>(m: &Map, k: &str) -> Res<T> {
    T::read(field(m, k))
}
/// A point `{ x, y }` or a size `{ w, h }`.
fn pair(v: &Value, k: [&str; 2]) -> Res<Option<Vec2>> {
    opt(v, |v| Ok([of(map(v)?, k[0])?, of(map(v)?, k[1])?]))
}

/// Every face's corners, as triangles end to end.
fn tris(v: &Value) -> Res<Vec<Tri>> {
    let mut out: Vec<Vec2> = vec![];
    for f in list(v)? {
        out.extend(each(f, floats::<2>)?);
    }
    if out.len().is_multiple_of(3) { Ok(out.as_chunks::<3>().0.to_vec()) } else { wrong("triangles") }
}
/// How many corners each face of such a list has.
fn sizes(v: &Value) -> Res<Vec<usize>> {
    each(v, |f| Ok(list(f)?.len()))
}
/// Triangles end to end as each face's corners.
fn by_face(tris: &[Tri], sizes: &[usize]) -> Value {
    let (all, mut from) = (tris.as_flattened(), 0);
    let mut face = |n: &usize| {
        from += n;
        Value::List(all[from - n..from].iter().map(|p| nums(p)).collect())
    };
    Value::List(sizes.iter().map(&mut face).collect())
}
fn uvs_value(l: &[Vec2]) -> Value {
    Value::List(l.iter().map(|p| nums(p)).collect())
}

fn mesh_key(m: &Map) -> Res<MeshKey> {
    Ok((of(m, "part")?, of(m, "state")?))
}
/// The design's own face that a value names.
fn face_in(d: &Arc<Design>, v: &Value) -> Res<FaceAt> {
    let m = map(v)?;
    let ((part, state), face) = (mesh_key(m)?, of(m, "face")?);
    match mesh_faces(d, part, state, None).filter(|mesh| face < mesh.faces()) {
        Some(mesh) => Ok(FaceAt { part, state, face, f: MeshFace { mesh, face } }),
        None => wrong("a face of the design"),
    }
}
/// A face as given, with no design beside it.
fn face_alone(v: &Value) -> Res<FaceAt> {
    let m = map(v)?;
    let (part, state) = mesh_key(m)?;
    let mesh = super::format::mesh(&Value::List(vec![field(m, "f").clone()]))?;
    Ok(FaceAt { part, state, face: of(m, "face")?, f: MeshFace { mesh, face: 0 } })
}
fn face_from(d: Option<&Arc<Design>>, v: &Value) -> Res<FaceAt> {
    d.map_or_else(|| face_alone(v), |d| face_in(d, v))
}
fn faces_in(d: &Arc<Design>, v: &Value) -> Res<Vec<FaceAt>> {
    each(v, |v| face_in(d, v))
}
fn one_face(f: &MeshFace) -> Value {
    match view::faces(&pack::mesh_of(std::iter::once(f))) {
        Value::List(mut l) if l.len() == 1 => l.swap_remove(0),
        _ => Value::Null,
    }
}
fn face_value(x: &FaceAt) -> Value {
    object([("part", x.part.out()), ("state", or_undef(x.state, |s| s.out())), ("face", x.face.out()), ("f", one_face(&x.f))])
}
fn corners_of(x: &FaceAt) -> usize {
    pack::tris_len(x) * 3
}
fn slot_no(v: &Value) -> Res<u8> {
    int(v)
}
fn bytes_of(v: &Value) -> Res<Option<&[u8]>> {
    opt(v, raw)
}

// ------------------------------------------------------------------ textures, regions, islands

fn entry(a: &[Value], i: usize) -> Res<Arc<SurfaceEntry>> {
    entry_of(at(a, i))
}
fn texture_value(t: &SurfaceTexture) -> Value {
    t.js()
}
/// A region; its texture is the list's own, or one alone where no list is given.
fn region(v: &Value, e: Option<&Arc<SurfaceEntry>>) -> Res<Region> {
    let m = map(v)?;
    let t = field(m, "t");
    let alone;
    let e = match e {
        Some(e) => e,
        None => {
            alone = entry_of(&object([("textures", Value::List(vec![t.clone()])), ("pins", Value::List(vec![])), ("repeatSize", Value::Null)]))?;
            &alone
        }
    };
    let Some(t) = Listed::by_id(e, &name_of(field(map(t)?, "id"))?) else { return wrong("a texture of the list") };
    Ok(Region { t, slot: of(m, "slot")?, rect: of(m, "rect")?, sw: of(m, "sw")?, sh: of(m, "sh")?, w: of(m, "W")?, h: of(m, "H")?, alone: of::<Option<bool>>(m, "alone")? == Some(true) })
}
fn region_value(r: &Region) -> Value {
    object([
        ("t", texture_value(&r.t)), ("slot", r.slot.out()), ("rect", or_undef(r.rect, |x| nums(&x))), ("sw", num(r.sw)), ("sh", num(r.sh)), ("W", num(r.w)), ("H", num(r.h)),
        ("alone", if r.alone { Value::Bool(true) } else { Value::Undef }),
    ])
}
fn laying(v: &Value, d: Option<&Arc<Design>>) -> Res<Laying> {
    let m = map(v)?;
    Ok(Laying { id: of(m, "id")?, at: each(field(m, "at"), |v| face_from(d, v))?, uvs: tris(field(m, "uvs"))?, pinned: of(m, "pinned")? })
}
fn laying_value(l: &Laying) -> Value {
    let sizes: Vec<usize> = l.at.iter().map(corners_of).collect();
    object([("id", l.id.out()), ("at", Value::List(l.at.iter().map(face_value).collect())), ("uvs", by_face(&l.uvs, &sizes)), ("pinned", l.pinned.out())])
}
/// The corners of the faces of each island of a list, whose UVs or shapes are the field `k`.
fn shapes(v: &Value, k: &str) -> Res<Vec<Vec<usize>>> {
    each(v, |v| sizes(field(map(v)?, k)))
}
fn islands_value(uvs: &[Vec<Tri>], shapes: &[Vec<usize>]) -> Value {
    Value::List(uvs.iter().zip(shapes).map(|(u, s)| by_face(u, s)).collect())
}
/// A sheet's islands. Their faces are the design's own when one is given; each source's picture is read once.
fn sheet_islands(v: &Value, d: Option<&Arc<Design>>) -> Res<Vec<SheetIsland>> {
    let mut held: HashMap<Text, Arc<LookSource>> = HashMap::new();
    let mut source = |v: &Value| -> Res<Arc<LookSource>> {
        let m = map(v)?;
        let key = name_of(field(m, "key"))?;
        if let Some(s) = held.get(&key) {
            return Ok(s.clone());
        }
        let s = Arc::new(LookSource { key: key.clone(), img: of(m, "img")?, repeats: of(m, "repeats")? });
        held.insert(key, s.clone());
        Ok(s)
    };
    each(v, |v| {
        let m = map(v)?;
        let one = |v: &Value| {
            let f = map(v)?;
            Ok(SheetIslandFace { at: face_from(d, field(f, "at"))?, src: opt(field(f, "src"), &mut source)?, before: tris(&Value::List(vec![field(f, "before").clone()]))? })
        };
        Ok(SheetIsland {
            id: of(m, "id")?,
            faces: each(field(m, "faces"), one)?,
            shape: tris(field(m, "shape"))?,
            pinned: pair(field(m, "pinned"), ["x", "y"])?,
            frame: pair(field(m, "frame"), ["w", "h"])?,
            point: of(m, "point")?,
            fixed: of::<Option<bool>>(m, "fixed")? == Some(true),
            own_px_per_ft: of(m, "ownPxPerFt")?,
        })
    })
}
fn each_uvs(v: &Value) -> Res<Vec<Vec<Tri>>> {
    each(v, tris)
}
fn moved_of(v: &Value) -> Res<Vec<FaceUvs>> {
    each(v, |v| {
        let m = map(v)?;
        Ok(FaceUvs { faces: super::format::mesh(field(m, "faces"))?, before: tris(field(m, "before"))?, after: tris(field(m, "after"))? })
    })
}

// ------------------------------------------------------------------ UVs laid by an edit

/// A mesh's name as the oracle writes it, by which its maps of UVs go. Rust's own is the pair (uv_edits.rs MeshKey), so
/// this text is only here, where such a map is read and given.
fn key_text((part, state): MeshKey) -> String {
    format!("{part}/{}", state.map_or(String::new(), |s| s.0.to_string()))
}
fn key_of(v: &Value) -> Res<MeshKey> {
    let read = |s: &str| {
        let (p, s) = s.split_once('/')?;
        Some((PartId(p.parse().ok()?), if s.is_empty() { None } else { Some(StateId(s.parse().ok()?)) }))
    };
    read(word(v)?).map_or_else(|| wrong("a mesh's name"), Ok)
}
fn pairs(v: &Value) -> Res<&[(Value, Value)]> {
    if let Value::Map(l) = v { Ok(l) } else { wrong("a Map") }
}
fn laid(a: &[Value], i: usize) -> Res<Laid> {
    let faces = |v: &Value| pairs(v)?.iter().map(|(f, uvs)| Ok((int(f)?, each(uvs, floats::<2>)?))).collect::<Res<JsMap<u32, Vec<Vec2>>>>();
    pairs(at(a, i))?.iter().map(|(k, v)| Ok((key_of(k)?, faces(v)?))).collect()
}
fn laid_value(l: &Laid) -> Value {
    let faces = |m: &JsMap<u32, Vec<Vec2>>| Value::Map(m.iter().map(|(f, uvs)| (f.out(), uvs_value(uvs))).collect());
    Value::Map(l.iter().map(|(k, m)| (text(key_text(*k)), faces(m))).collect())
}
fn laid_faces(d: &Arc<Design>, v: &Value) -> Res<Vec<LaidFace>> {
    each(v, |v| Ok(LaidFace { at: face_in(d, field(map(v)?, "at"))?, uvs: each(field(map(v)?, "uvs"), floats::<2>)? }))
}
fn selection_of(v: &Value) -> Res<MeshSelection> {
    let m = map(v)?;
    let (part, state) = mesh_key(m)?;
    Ok(MeshSelection { part, state, faces: super::format::mesh(field(m, "faces"))?, picked: of(m, "picked")?, geoms: JsMap::new(), skipped: vec![] })
}
fn selection_value(m: &MeshSelection) -> Value {
    let geoms = m.geoms.iter().map(|(f, g)| (f.out(), object([("area", num(g.area)), ("normal", nums(&g.normal)), ("centroid", nums(&g.centroid))]))).collect();
    let skipped = m.skipped.iter().map(|s| {
        let r = &s.ref_;
        object([("ref", object([("part", r.part.out()), ("state", or_undef(r.state, |s| s.out())), ("face", r.face.out())])), ("why", s.why.out())])
    });
    object([("part", m.part.out()), ("state", or_undef(m.state, |s| s.out())), ("faces", view::faces(&m.faces)), ("picked", m.picked.out()), ("geoms", Value::Map(geoms)), ("skipped", Value::List(skipped.collect()))])
}
fn picked(a: &[Value]) -> Res<Value> {
    let (d, c, layer, w) = (design(a, 0)?, companion(a, 1)?, layer_of(at(a, 3))?, what(a, 4)?);
    let target = match at(a, 2) {
        v @ Value::List(_) => UvTarget::Faces(Vec::from_value(v, w)?),
        v => match (field(map(v)?, "islands"), field(map(v)?, "corners")) {
            (l @ Value::List(_), _) => UvTarget::Islands(Vec::read(l)?),
            (_, l) => UvTarget::Corners(each(l, |v| edits::read_corner(v, w))?),
        },
    };
    let from: Option<Vec<UvSelection>> = maybe(a, 5, |v| Vec::from_value(v, w))?;
    let l = edits::picked_corners(&d, &c, &target, layer, w, from.as_deref())?;
    let one = |p: &edits::PickedCorners| object([("m", selection_value(&p.m)), ("corners", Value::Map(p.corners.iter().map(|(f, cs)| (f.out(), cs.out())).collect()))]);
    Ok(Value::List(l.iter().map(one).collect()))
}

// ------------------------------------------------------------------ results

fn design_and_list(d: &Arc<Design>, e: &Arc<SurfaceEntry>, notes: &[String]) -> Res<[(&'static str, Value); 3]> {
    Ok([("design", whole_design(d)?), ("entry", entry_value(e)), ("notes", notes.to_vec().out())])
}
fn with_more(first: [(&'static str, Value); 3], more: impl IntoIterator<Item = (&'static str, Value)>) -> Value {
    object(first.into_iter().chain(more))
}
fn place_value(p: &RepackedPlaces) -> Value {
    object([("slot", p.slot.out()), ("rect", or_undef(p.rect, |r| nums(&r)))])
}
fn places_value(m: &JsMap<String, Option<RepackedPlaces>>) -> Value {
    Value::Map(m.iter().map(|(k, p)| (k.out(), view::or_null(p.as_ref(), place_value))).collect())
}
fn parts_value(m: &JsMap<String, Part>) -> Value {
    Value::Map(m.iter().map(|(k, p)| (k.out(), object([("size", nums(&p.size)), ("rect", nums(&p.rect))]))).collect())
}
fn shown_value(s: &Shown) -> Value {
    object([("visible", s.visible.out()), ("tiles", Value::F64s(s.tiles[..].into())), ("worst", num(s.worst)), ("mean", num(s.mean))])
}
fn drawn_value(x: &DrawnSheet) -> Res<Value> {
    Ok(object([
        ("design", whole_design(&x.design)?), ("places", places_value(&x.places)), ("parts", parts_value(&x.parts)), ("fromLayers", x.from_layers.out()), ("notes", x.notes.out()), ("img", x.img.out()),
        ("error", shown_value(&x.error)),
    ]))
}
fn size_check(k: &CompressedSizeCheck) -> Value {
    object([
        ("rule", text(k.rule.name())), ("limit", num(k.limit)), ("ceiling", num(k.ceiling)), ("zlib", num(k.zlib)), ("v2", num(k.v2)), ("v2Bound", num(k.v2_bound)), ("v2Estimate", num(k.v2_estimate)),
        ("codec", text(k.codec.name())), ("ok", k.ok.out()), ("percent", num(k.percent)), ("shown", num(k.shown)), ("shownLimit", num(k.shown_limit)), ("reportError", k.report_error.out()),
        ("caveat", k.caveat.out()), ("exact", k.exact.out()),
    ])
}
pub fn report_value(r: &PaletteReport) -> Value {
    let yes_only = |b: bool| if b { Value::Bool(true) } else { Value::Undef };
    let place = |t: &slots::PaletteReportTexture| view::or_null(t.place.as_ref(), |p| object([("slot", num(p.slot)), ("rect", or_undef(p.rect, |r| nums(&r.map(f64::from))))]));
    let textures = r.textures.iter().map(|t| {
        object([
            ("id", t16(&t.id)), ("name", t16(&t.name)), ("kind", t.kind.out()), ("repeats", t.repeats.out()), ("place", place(t)), ("faces", t.faces.out()), ("area", num(t.area)), ("strips", t.strips.out()), ("pieces", t.pieces.out()), ("found", t.found.out()),
            ("bytes", num(t.bytes)), ("noSource", t.no_source.out()), ("kindDiffers", yes_only(t.kind_differs)),
        ])
    });
    let slots = r.slots.iter().map(|s| {
        object([
            ("slot", s.slot.out()), ("pinned", s.pinned.out()), ("holds", s.holds.out()), ("ids", ids(&s.ids)), ("size", s.size.out()), ("depth", s.depth.out()), ("faces", s.faces.out()), ("bytes", num(s.bytes)), ("lent", yes_only(s.lent)),
        ])
    });
    object([
        ("textures", Value::List(textures.collect())), ("slots", Value::List(slots.collect())), ("used", r.used.out()), ("memory", r.memory.out()),
        ("compressed", view::or_null(r.compressed.as_ref(), size_check)),
    ])
}
/// An atlas's plan, and its sheet under this name.
pub fn plan_value(p: &AtlasPlan, sheet: (&'static str, Value)) -> Value {
    let tiling = p.tiling_lost.iter().map(|t| object([("texture", t16(&t.texture)), ("pxPerFt", num(t.px_per_ft))])).collect();
    let refused = p.refused.iter().map(|r| object([("part", r.part.out()), ("why", r.why.out())])).collect();
    object([
        ("textures", ids(&p.textures)), ("faces", p.faces.out()), ("sheetPx", nums(&p.sheet_px)), ("pxPerFt", num(p.px_per_ft)), ("waste", num(p.waste)), ("decodedBytes", num(p.decoded_bytes)),
        ("compressedBytes", num(p.compressed_bytes)), ("freedSlots", p.freed_slots.out()), ("tilingLost", Value::List(tiling)), ("refused", Value::List(refused)), ("notes", p.notes.out()), sheet,
    ])
}
fn uses_value(l: &[SourceUse]) -> Value {
    Value::List(l.iter().map(|u| object([("id", t16(&u.id)), ("ask", u.ask.out())])).collect())
}

// ------------------------------------------------------------------ the functions with more to read

fn layout(a: &[Value]) -> Res<Value> {
    let (boxes, o): (Vec<IslandBox>, _) = (arg(a, 0)?, map(at(a, 1))?);
    let free: Option<Vec<Rect>> = opt(field(o, "pinnedFree"), |v| of(map(v)?, "free"))?;
    let l = pack::layout_islands(&boxes, &LayoutIslandsO {
        sheet: of(o, "sheet")?,
        margin_px: of(o, "marginPx")?,
        rotate: of(o, "rotate")?,
        pinned_free: free.as_deref(),
        grid_px: of(o, "gridPx")?,
        to_edge: of::<Option<bool>>(o, "toEdge")? == Some(true),
    });
    // The oracle's map has the pinned boxes first, then the rest as they were laid: largest first, then by their names.
    let mut order: Vec<usize> = (0..boxes.len()).collect();
    order.sort_by(|a, b| {
        let (a, b) = (&boxes[*a], &boxes[*b]);
        let rest = || (b.w * b.h).total_cmp(&(a.w * a.h)).then(b.w.max(b.h).total_cmp(&a.w.max(a.h))).then_with(|| a.id.cmp(&b.id));
        b.pinned.is_some().cmp(&a.pinned.is_some()).then_with(|| if a.pinned.is_some() { std::cmp::Ordering::Equal } else { rest() })
    });
    let spots = order.iter().filter_map(|k| l.at[*k].map(|s| (boxes[*k].id.out(), object([("x", num(s.x)), ("y", num(s.y)), ("turned", s.turned.out())]))));
    Ok(object([("at", Value::Map(spots.collect())), ("fits", l.fits.out())]))
}
fn pack_sheet(a: &[Value]) -> Res<Value> {
    let r = sheet::pack_sheet(&sheet_islands(at(a, 0), None)?, number(a, 1)?, number(a, 2)?, what(a, 3)?, option(a, 4, "size", floats)?)?;
    Ok(object([("size", nums(&r.size)), ("fit", num(r.fit)), ("demoted", r.demoted.out()), ("uvs", islands_value(&r.uvs, &shapes(at(a, 0), "shape")?))]))
}
fn relaid_own(a: &[Value]) -> Res<Value> {
    let (d, e) = (design(a, 0)?, entry(a, 1)?);
    let read = |v: &Value| {
        let m = map(v)?;
        Ok((laying(field(m, "x"), Some(&d))?, tris(field(m, "before"))?, sizes(field(map(field(m, "x"))?, "uvs"))?, of::<f64>(m, "s")?))
    };
    let l = each(at(a, 3), read)?;
    let given: Vec<RelaidIsland<'_>> = l.iter().map(|(x, before, _, s)| RelaidIsland { x, before, s: *s }).collect();
    let r = sheet::relaid_own_texels(&d, &crate::companion::Companion::default(), &e, &region(at(a, 2), Some(&e))?, &given, &sources_of(at(a, 4))?, what(a, 5)?)?;
    let shapes: Vec<Vec<usize>> = l.into_iter().map(|x| x.2).collect();
    Ok(with_more(design_and_list(&r.design, &r.entry, &r.notes)?, [("size", nums(&r.size)), ("fit", num(r.fit)), ("uvs", islands_value(&r.uvs, &shapes)), ("slot", r.slot.out())]))
}
fn sample_own(a: &mut [Value]) -> Res<Value> {
    let img: Image = arg(a, 0)?;
    let own = match at(a, 1) {
        // A mask over the whole picture.
        Value::Bytes(b) => OwnTexels { x0: 0, y0: 0, w: i64::from(img.width), h: i64::from(img.height), mask: b.to_vec() },
        v => {
            let m = map(v)?;
            OwnTexels { x0: int(field(m, "x0"))?, y0: int(field(m, "y0"))?, w: int(field(m, "w"))?, h: int(field(m, "h"))?, mask: raw(field(m, "mask"))?.to_vec() }
        }
    };
    let mut out: [f64; 4] = floats(at(a, 4))?;
    look::sample_own(&img, &own, number(a, 2)?, number(a, 3)?, &mut out);
    a[4] = nums(&out);
    Ok(Value::Undef)
}
fn keep_look(a: &[Value]) -> Res<Value> {
    let (d, e) = (design(a, 0)?, entry(a, 1)?);
    let o = KeepLookO { size_px: option(a, 6, "sizePx", floats)?, keep: option(a, 6, "keep", tris)? };
    let r = look::keep_look(&d, &e, &texture_of(&e, at(a, 2))?, &moved_of(at(a, 3))?, &sources_of(at(a, 4))?, what(a, 5)?, &o)?;
    r.map_or(Ok(Value::Null), |r| Ok(with_more(design_and_list(&r.design, &r.entry, &r.notes)?, [("lostPct", num(r.lost_pct))])))
}
fn density_or_auto(v: &Value) -> Res<OrAuto> {
    if let Value::Str(_) = v { Ok(OrAuto::Auto) } else { float(v).map(OrAuto::Is) }
}
fn role(a: &[Value], i: usize) -> Res<DensityRole> {
    arg(a, i)
}
fn sheet_result(v: &Value) -> Res<WriteSheetResult> {
    let m = map(v)?;
    Ok(WriteSheetResult { design: of(m, "design")?, entry: entry_of(field(m, "entry"))?, slot: of(m, "slot")?, freed: of(m, "freed")?, notes: of(m, "notes")? })
}
fn layered(a: &[Value]) -> Res<Value> {
    let r = relay::layered_sheet(&sheet_result(at(a, 0))?, &entry(a, 1)?, &sheet_islands(at(a, 2), None)?, &each_uvs(at(a, 3))?, &arg(a, 4)?, what(a, 5)?)?;
    r.map_or(Ok(Value::Null), |r| Ok(object(design_and_list(&r.design, &r.entry, &r.notes)?)))
}
fn run_edit(a: &mut [Value]) -> Res<Value> {
    let (d, c, o) = (design(a, 0)?, companion(a, 1)?, map(at(a, 2))?);
    let sources = opt(field(o, "sources"), sources_of)?;
    let o = RunEditOfO { layer: layer_of(field(o, "layer"))?, all_states: of::<Option<bool>>(o, "allStates")? == Some(true), keep: of(o, "keep")?, sources: sources.as_ref(), what: word(field(o, "what"))? };
    let r = edits::run_edit_of(&d, &c, &o, laid(a, 3)?, arg(a, 4)?)?;
    // The oracle adds what it says to the list it was given; the change has them all.
    a[4] = r.told.notes.out();
    Ok(object([("result", object([("design", whole_design(&r.design)?), ("change", super::common::event(&r.told))])), ("entry", view::or_null(r.entry.as_ref(), entry_value))]))
}
fn keep_looks(a: &[Value]) -> Res<Value> {
    let (before, after, c, e, sources) = (design(a, 0)?, design(a, 1)?, companion(a, 2)?, entry(a, 3)?, sources_of(at(a, 6))?);
    let o = KeepLooksO { before: &before, after: &after, companion: &c, entry: &e, keep: arg(a, 5)?, sources: Some(&sources), what: what(a, 7)? };
    let r = edits::keep_looks(&o, &laid(a, 4)?)?;
    Ok(object(design_and_list(&r.design, &r.entry, &r.notes)?))
}
fn write_laid(a: &[Value]) -> Res<Value> {
    let r = edits::write_laid(&design(a, 0)?, &laid(a, 1)?, layer_of(at(a, 2))?)?;
    Ok(object([("design", whole_design(&r.design)?), ("change", super::common::event(&r.change)), ("written", Value::List(r.written.iter().map(one_face).collect()))]))
}
fn with_effect_uvs(a: &[Value]) -> Res<Value> {
    let mesh = super::common::face(a, 0)?;
    let new = [(0, each(at(a, 1), floats::<2>)?)].into_iter().collect();
    Ok(one_face(&MeshFace { mesh: edits::with_layer_uvs(&mesh, &new, UvLayer::Effect), face: 0 }))
}

// ------------------------------------------------------------------ what holds a picture or a function

fn transfer(a: &[Value]) -> Res<Value> {
    let r = look::transfer_look(&arg(a, 0)?, arg(a, 1)?, &moved_of(at(a, 2))?, TransferLookO {
        into: option(a, 3, "into", Image::read)?,
        keep: option(a, 3, "keep", raw)?,
        wrap: option(a, 3, "wrap", flag)? == Some(true),
    });
    Ok(object([("image", r.image.out()), ("lostPct", num(r.lost_pct)), ("written", view::bytes(&r.written)), ("box", r.box_.out())]))
}
/// `[which, its first argument, sw, sh, points]`; toPx and fromPx take a region alone.
fn mapped(a: &[Value]) -> Res<Value> {
    let piece = || -> Res<([f64; 4], f64, f64)> { Ok((floats::<4>(at(a, 1))?, number(a, 2)?, number(a, 3)?)) };
    let f: Box<dyn Fn(&Vec2) -> Vec2> = match what(a, 0)? {
        "toPiece" => piece().map(|(r, w, h)| Box::new(look::to_piece(&r, w, h)) as _)?,
        "fromPiece" => piece().map(|(r, w, h)| Box::new(look::from_piece(&r, w, h)) as _)?,
        "toPx" => Box::new(pack::to_px(&region(at(a, 1), None)?)),
        "fromPx" => Box::new(pack::from_px(&region(at(a, 1), None)?)),
        _ => return wrong("a mapping"),
    };
    Ok(uvs_value(&each(at(a, 4), floats::<2>)?.iter().map(f).collect::<Vec<_>>()))
}
/// `[bounds, uvs, by, about, k]`: the move by a share t takes a UV `p` to `p + (by + (p - about) * k) * t`.
fn share_inside(a: &[Value]) -> Res<Value> {
    let (b, uvs, by, about, k): ([f64; 4], _, Vec2, Vec2, Vec2) = (arg(a, 0)?, tris(at(a, 1))?, arg(a, 2)?, arg(a, 3)?, arg(a, 4)?);
    let go = |p: Vec2, t: f64| [0, 1].map(|i| p[i] + (by[i] + (p[i] - about[i]) * k[i]) * t);
    Ok(num(pack::share_inside(&b, &mut |t| uvs.iter().map(|x| x.map(|p| go(p, t))).collect())))
}
fn place(a: &[Value]) -> Res<Value> {
    let l = each(at(a, 1), |v| laying(v, None))?;
    let r = pack::place_in_region(&region(at(a, 0), None)?, &l, &Vec::<f64>::read(at(a, 2))?, &PlaceInRegionO { rotate: arg(a, 3)?, shrink: arg(a, 4)?, what: what(a, 5)? })?;
    Ok(object([("uvs", islands_value(&r.uvs, &shapes(at(a, 1), "uvs")?)), ("moved", r.moved.out()), ("fit", num(r.fit)), ("which", r.which.out())]))
}
fn squeezed(a: &[Value]) -> Res<Value> {
    let l = each(at(a, 1), |v| laying(v, None))?;
    pack::squeezed_by_fixed(&region(at(a, 0), None)?, &l, &Vec::<f64>::read(at(a, 2))?, number(a, 3)?, arg(a, 4)?, what(a, 5)?).map(|r| r.out())
}
fn write_sheet(a: &[Value]) -> Res<Value> {
    let (d, e, o) = (design(a, 0)?, entry(a, 1)?, map(at(a, 4))?);
    let unused = opt(field(o, "unusedIds"), list)?;
    let name = name_of(field(o, "name"))?;
    let o = WriteSheetO { name: &name, depth: of(o, "depth")?, kind: of(o, "kind")?, what: word(field(o, "what"))?, unused_ids: unused, depth_hint: of::<Option<bool>>(o, "depthHint")? != Some(false), keep: None };
    let r = sheet::write_sheet(&d, &e, &laid_faces(&d, at(a, 2))?, &arg(a, 3)?, &o)?;
    Ok(object([("design", whole_design(&r.design)?), ("entry", entry_value(&r.entry)), ("slot", r.slot.out()), ("freed", r.freed.out()), ("notes", r.notes.out())]))
}
/// `stored`, a function in the oracle, is `{ notes, shows }`: what it says of any picture.
fn redraw(a: &[Value]) -> Res<Value> {
    let (d, e, o) = (design(a, 0)?, entry(a, 1)?, map(at(a, 4))?);
    let sources = opt(field(o, "sources"), sources_of)?;
    let said: Option<(Vec<String>, bool)> = opt(field(o, "stored"), |v| Ok((of(map(v)?, "notes")?, of(map(v)?, "shows")?)))?;
    let stored = said.map(|(notes, shows)| move |_: &Image| Stored { notes: notes.clone(), shows });
    let o = RedrawTextureO { png: bytes_of(field(o, "png"))?.map(<[u8]>::to_vec), sources: sources.as_ref(), stored: stored.as_ref().map(|f| f as &dyn Fn(&Image) -> Stored), what: word(field(o, "what"))? };
    let r = slots::redraw_texture(&d, &e, &texture_of(&e, at(a, 2))?, &arg(a, 3)?, &o)?;
    Ok(object([("design", whole_design(&r.design)?), ("places", places_value(&r.places)), ("notes", r.notes.out()), ("fromLayers", r.from_layers.out()), ("parts", parts_value(&r.parts))]))
}
fn draw(a: &[Value]) -> Res<Value> {
    let (d, e, o) = (design(a, 0)?, entry(a, 1)?, map(at(a, 4))?);
    let (t, sources) = (texture_of(&e, at(a, 2))?, opt(field(o, "sources"), sources_of)?);
    let o = DrawSheetO { what: word(field(o, "what"))?, depth: of::<Option<Depth>>(o, "depth")?, dither: of(o, "dither")?, prior: of(o, "prior")?, fresh: of::<Option<bool>>(o, "fresh")? == Some(true), sources: sources.as_ref() };
    let r = commit::draw_sheet(&d, &e, &t, &arg(a, 3)?, &o)?;
    Ok(object([("drew", drawn_value(&r)?), ("after", entry_value(&commit::after_drawing(&e, &t.id, &r)?))]))
}
/// `[list, texture, size]`: each layer's pixels turned about both axes and cut or grown to the size.
fn each_raster(a: &[Value]) -> Res<Value> {
    let (e, size): (_, Vec2) = (entry(a, 0)?, arg(a, 2)?);
    let TextureSource::Stack(id) = texture_of(&e, at(a, 1))?.source else { return wrong("a texture painted in layers") };
    let turned = &mut |img: &Image| {
        let mut out = Image::new(size[0], size[1], None)?;
        let (w, h, n) = (out.width as usize, img.data.len() / 4, img.width as usize);
        for (i, px) in out.data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (i % w, i / w);
            if x < n && y * n + x < h {
                px.copy_from_slice(&img.data[(h - 1 - (y * n + x)) * 4..][..4]);
            }
        }
        Ok(out)
    };
    Ok(pixels_value(&relay::each_raster(&e, &*stack_of(&e, &id.to_string())?, &size, turned)?))
}
/// `[design, list, texture, moved, sources, what, { sizePx?, keep?, wrap? }]`: `keep` the triangles no ring writes over.
fn keep_stack(a: &[Value]) -> Res<Value> {
    let (d, e) = (design(a, 0)?, entry(a, 1)?);
    let (kept, wrap): (Option<Vec<Tri>>, _) = (option(a, 6, "keep", tris)?, option(a, 6, "wrap", flag)?);
    let keep_on = Box::new(move |i: &relay::KeepStackLookOImg| KeepStackLookOKeepOn { keep: kept.as_ref().map(|t| look::texels_in(t, i.width, i.height)), wrap });
    let o = KeepStackLookO { size_px: option(a, 6, "sizePx", floats)?, keep_on };
    let r = relay::keep_stack_look(&d, &e, &texture_of(&e, at(a, 2))?, &moved_of(at(a, 3))?, &sources_of(at(a, 4))?, what(a, 5)?, &o)?;
    Ok(with_more(design_and_list(&r.design, &r.entry, &r.notes)?, [("lostPct", num(r.lost_pct))]))
}
fn plan(a: &[Value]) -> Res<Value> {
    // As planAtlas is called with no options, or with some.
    let opts = maybe(a, 3, |v| FromValue::from_value(v, "opts"))?.unwrap_or_default();
    let (p, image) = sheet::plan_atlas(&design(a, 0)?, &companion(a, 1)?, &FromValue::from_value(at(a, 2), "target")?, &opts)?;
    Ok(plan_value(&p, ("image", image.out())))
}
fn pack_report(a: &[Value]) -> Res<Value> {
    let opts = maybe(a, 3, |v| FromValue::from_value(v, "opts"))?.unwrap_or_default();
    let r = pack::pack_islands(&State::new(design(a, 0)?, companion(a, 1)?), &FromValue::from_value(at(a, 2), "target")?, &opts)?;
    Ok(r.report.out())
}
fn told(a: &[Value]) -> Res<Value> {
    let t = UvTransform::from_value(at(a, 3), "t")?;
    let sel: Vec<UvSelection> = Vec::from_value(at(a, 2), "faces")?;
    edits::transform_uv_told(&design(a, 0)?, &companion(a, 1)?, &sel, &t).map(|r| nums(&r.1))
}
/// `[design, companion, file, png, { only?, sources? }]`, as `harness.surfaceEdit` gives an edit of the op table.
fn redraw_source(a: &[Value]) -> Res<Value> {
    let e = RedrawSource { file: name_of(at(a, 2))?, png: raw(at(a, 3))?.to_vec(), only: option(a, 4, "only", |v| each(v, name_of))?, sources: option(a, 4, "sources", sources_of)? };
    let mut doc = DesignDocument::new(design(a, 0)?, Some(companion(a, 1)?))?;
    let told = doc.apply(&Command::one(Edit::internal(Arc::new(e))), Who::USER, &mut Cx::default())?.event;
    let c = doc.companion();
    Ok(object([
        ("design", whole_design(doc.design())?),
        ("change", super::common::event(&told)),
        ("label", or_undef(doc.undo_label(), |l| text(&**l))),
        ("companionText", write_companion(c)?.out()),
        ("pixels", c.surface.as_ref().and_then(|s| s.pixels.as_ref()).map_or(Value::Undef, |p| pixels_value(p))),
        ("unsaved", c.surface.as_ref().map_or(Value::Undef, |s| if let Value::Obj(m) = entry_value(s) { field(&m, "unsaved").clone() } else { Value::Undef })),
    ]))
}

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:auto-density.BOARDING_FT" => |_| Ok(num(auto::BOARDING_FT)),
        "h:auto-density.AUTO_VIEW_PX" => |_| Ok(num(auto::AUTO_VIEW_PX)),
        "h:auto-density.AUTO_VIEW_FOV_DEG" => |_| Ok(num(auto::AUTO_VIEW_FOV_DEG)),
        "h:auto-density.autoDensity" => |a| auto::auto_density(&design(a, 0)?, &companion(a, 1)?, number(a, 2)?, role(a, 3)?, number(a, 4)?, arg(a, 5)?).map(|x| x.out()),
        "h:look.hasAuthoredPixels" => |a| look::has_authored_pixels(&design(a, 0)?, &companion(a, 1)?, what(a, 2)?).and_then(yes),
        "h:slots.paletteReport" => |a| Ok(report_value(&slots::palette_report(&design(a, 0)?, &companion(a, 1)?)?)),
        "h:commit.committedSheets" => |a| {
            let only: Option<JsSet<Text>> = maybe(a, 2, |v| if let Value::Set(l) = v { l.iter().map(name_of).collect() } else { wrong("a Set") })?;
            let r = commit::committed_sheets(&design(a, 0)?, &*companion(a, 1)?, only.as_ref())?;
            let not = r.uncommitted.iter().map(|u| object([("texture", t16(&u.texture)), ("name", t16(&u.name)), ("why", u.why.out())])).collect();
            Ok(object([("design", design_value(&r.design)?), ("notes", r.notes.out()), ("uncommitted", Value::List(not))]))
        },
        "h:commit.committedDesign" => |a| commit::committed_design(&design(a, 0)?, &*companion(a, 1)?).and_then(|d| design_value(&d)),
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "harness.transferLook" => |a| transfer(a),
        "harness.resized" => |a| look::resized(&arg(a, 0)?, number(a, 1)?, number(a, 2)?).map(|i| i.out()),
        "harness.bakeSheet" => |a| sheet::bake_sheet(&arg(a, 0)?, &sheet_islands(at(a, 1), None)?, &each_uvs(at(a, 2))?).map(|i| i.out()),
        "harness.planAtlas" => |a| plan(a),
        "harness.writeSheet" => |a| write_sheet(a),
        "harness.redrawTexture" => |a| redraw(a),
        "harness.drawSheet" => |a| draw(a),
        "harness.eachRaster" => |a| each_raster(a),
        "harness.keepStackLook" => |a| keep_stack(a),
        "harness.mapped" => |a| mapped(a),
        "harness.shareInside" => |a| share_inside(a),
        "harness.placeInRegion" => |a| place(a),
        "harness.squeezedByFixed" => |a| squeezed(a),
        "harness.packReport" => |a| pack_report(a),
        "harness.transformTold" => |a| told(a),
        "harness.redrawSource" => |a| redraw_source(a),

        "h:atlas-sheet.PICTURE_COPY_SHARE" => |_| Ok(num(sheet::PICTURE_COPY_SHARE)),
        "h:atlas-sheet.NO_PIXELS" => |_| Ok(nums(&sheet::NO_PIXELS.map(f64::from))),
        "h:atlas-sheet.packSheet" => |a| pack_sheet(a),
        "h:atlas-sheet.releasedBytes" => |a| { let d = design(a, 0)?; sheet::released_bytes(&d, &entry(a, 1)?, &faces_in(&d, at(a, 2))?, what(a, 3)?).map(num) },
        "h:atlas-sheet.movedPins" => |a| moved_pins(a),
        "h:atlas-sheet.emptiedBy" => |a| { let d = design(a, 0)?; sheet::emptied_by(&d, &faces_in(&d, at(a, 1))?, what(a, 2)?).map(|l| l.out()) },
        "h:atlas-sheet.reductionFigures" => |a| Ok(sheet::reduction_figures(&arg(a, 0)?, &arg(a, 1)?).out()),
        "h:atlas-sheet.relaidOwnTexels" => |a| relaid_own(a),
        "h:atlas-sheet.faceAreaFt" => |a| Ok(num(sheet::face_area_ft((&*super::common::face(a, 0)?, 0)))),
        "h:atlas-sheet.slotBytes" => |a| Ok(num(sheet::slot_bytes(&*design(a, 0)?, &each(at(a, 1), slot_no)?))),
        "h:atlas-sheet.sheetFor" => |a| sheet::sheet_for(&design(a, 0)?, &companion(a, 1)?, number(a, 2)?, role(a, 3)?, density_or_auto(at(a, 4))?, number(a, 5)?, arg::<Option<f64>>(a, 6)?.unwrap_or(0.0)).map(|r| r.out()),
        "h:atlas-sheet.limitNotes" => |a| sheet::limit_notes(&design(a, 0)?).map(|n| n.out()),
        "h:atlas-sheet.sheetCostNotes" => |a| sheet::sheet_cost_notes(&design(a, 0)?, &design(a, 1)?).map(|n| n.out()),
        "h:atlas-sheet.checkBlocks" => |a| sheet::check_blocks(&sheet_islands(at(a, 0), None)?, what(a, 1)?).map(|()| Value::Undef),
        "h:atlas-sheet.roleOf" => |a| Ok(sheet::role_of(&design(a, 0)?, &companion(a, 1)?, arg::<Vec<PartId>>(a, 2)?).out()),

        "h:auto-density.AUTO_PACK_FILL" => |_| Ok(num(auto::AUTO_PACK_FILL)),
        "h:auto-density.targetPxPerFt" => |a| Ok(num(auto::target_px_per_ft(number(a, 0)?))),
        "h:auto-density.up8" => |a| Ok(num(auto::up8(number(a, 0)?))),
        "h:auto-density.autoDensityFrom" => |a| Ok(auto::auto_density_from(&arg(a, 0)?).out()),
        "h:auto-density.isKitPart" => |a| yes(auto::is_kit_part(&design(a, 0)?, &companion(a, 1)?, arg(a, 2)?)),
        "h:auto-density.existingDensity" => |a| auto::existing_density(&design(a, 0)?, &companion(a, 1)?, role(a, 2)?).map(|x| x.out()),

        "h:look.texelsIn" => |a| Ok(Value::Bytes(look::texels_in(&tris(at(a, 0))?, number(a, 1)?, number(a, 2)?).into())),
        "h:look.sampleOwn" => sample_own,
        "h:look.relaid" => |a| { let e = entry(a, 0)?; Ok(look::relaid(&e, &texture_of(&e, at(a, 1))?, arg(a, 2)?).out()) },
        "h:look.keepLook" => |a| keep_look(a),

        "h:pack-islands.smallGutter" => |a| Ok(num(pack::small_gutter(number(a, 0)?))),
        "h:pack-islands.layoutIslands" => |a| layout(a),
        "h:pack-islands.freeAfterPinned" => |a| Ok(pack::free_after_pinned(&arg::<Vec<IslandBox>>(a, 0)?, arg(a, 1)?, number(a, 2)?, arg(a, 3)?, arg::<Option<bool>>(a, 4)? == Some(true)).out()),
        "h:pack-islands.regionOf" => |a| { let d = design(a, 0)?; Ok(view::or_null(pack::region_of(&d, &entry(a, 1)?, &face_in(&d, at(a, 2))?)?.as_ref(), region_value)) },
        "h:pack-islands.PICTURE_NEVER_TILED" => |_| yes(pack::PICTURE_NEVER_TILED),
        "h:pack-islands.heldInside" => |a| yes(pack::held_inside(&region(at(a, 0), None)?)),
        "h:pack-islands.repeatsNote" => |a| Ok(pack::repeats_note(what(a, 0)?).out()),
        "h:pack-islands.pictureBounds" => |a| Ok(nums(&pack::picture_bounds(&region(at(a, 0), None)?))),
        "h:pack-islands.insideBounds" => |a| yes(pack::inside_bounds(&arg(a, 0)?, &tris(at(a, 1))?)),
        "h:pack-islands.fitInside" => |a| { let r = pack::fit_inside(&arg(a, 0)?, &tris(at(a, 1))?); Ok(object([("uvs", by_face(&r.uvs, &sizes(at(a, 1))?)), ("fitted", r.fitted.out())])) },
        "h:pack-islands.FIT_PINNED_MIN" => |_| Ok(num(pack::FIT_PINNED_MIN)),
        "h:pack-islands.stackedGroups" => |a| { let l = each(at(a, 1), |v| tris(field(map(v)?, "uvs")))?; Ok(pack::stacked_groups(&region(at(a, 0), None)?, &l.iter().map(|t| &t[..]).collect::<Vec<_>>()).out()) },
        "h:pack-islands.othersOn" => |a| {
            let (d, e) = (design(a, 0)?, entry(a, 1)?);
            let picked = each(at(a, 3), |v| { let m = map(v)?; let (p, s) = mesh_key(m)?; Ok((p, s, of(m, "face")?)) })?.into_iter().collect::<HashSet<_>>();
            Ok(Value::List(pack::others_on(&d, &e, &region(at(a, 2), Some(&e))?, &picked, what(a, 4)?)?.iter().map(laying_value).collect()))
        },
        "h:pack-islands.costNotes" => |a| Ok(pack::cost_notes(arg(a, 0)?, arg(a, 1)?, arg(a, 2)?, arg(a, 3)?).out()),

        "h:slots.inRect" => |a| { let x = object([("part", num(0u8)), ("face", num(0u8)), ("f", field(map(at(a, 0))?, "f").clone())]); yes(in_rect(&face_alone(&x)?, &arg(a, 1)?, number(a, 2)?, number(a, 3)?)) },
        "h:slots.MATERIAL_SLOT" => |_| Ok(num(slots::MATERIAL_SLOT)),
        "h:slots.freedSlot" => |a| Ok(view::slot(&slots::freed_slot(arg(a, 0)?))),
        "h:slots.sourceUses" => |a| slots::source_uses(&design(a, 0)?, &companion(a, 1)?, &name_of(at(a, 2))?, &arg(a, 3)?).map(|l| uses_value(&l)),
        "h:slots.changedUses" => |a| slots::changed_uses(&design(a, 0)?, &companion(a, 1)?, &name_of(at(a, 2))?, raw(at(a, 3))?).map(|l| Value::List(l.iter().map(|u| object([("id", t16(&u.id)), ("ask", u.ask.out()), ("another", Value::Bool(true))])).collect())),
        "h:slots.comparedUses" => |a| slots::compared_uses(&design(a, 0)?, &companion(a, 1)?, &name_of(at(a, 2))?, raw(at(a, 3))?).map(|l| Value::List(l.iter().map(|(u, other)| object([("id", t16(&u.id)), ("ask", u.ask.out()), ("another", other.out())])).collect())),

        "h:uv-edits.meshKey" => |a| Ok(text(key_text((arg(a, 0)?, arg(a, 1)?)))),
        "h:uv-edits.statesOf" => |a| Ok(view::or_null(edits::states_of(&*design(a, 0)?, arg(a, 1)?), |l| Value::List(l.iter().map(|(s, m)| object([("state", s.out()), ("faces", view::faces(m))])).collect()))),
        "h:uv-edits.pickedCorners" => |a| picked(a),
        "h:uv-edits.uvsOf" => |a| Ok(uvs_value(&edits::uvs_on(&*super::common::face(a, 0)?, 0, layer_of(at(a, 1))?))),
        "h:uv-edits.withEffectUVs" => |a| with_effect_uvs(a),
        "h:uv-edits.movedPins" => |a| moved_pins(a),
        "h:uv-edits.changesOf" => |a| Ok(Value::List(edits::changes_of(&design(a, 0)?, &laid(a, 1)?).iter().map(|c| object([("at", face_value(&c.at)), ("uvs", uvs_value(&c.uvs))])).collect())),
        "h:uv-edits.writeLaid" => |a| write_laid(a),
        "h:uv-edits.copyToStates" => |a| edits::copy_to_states(&design(a, 0)?, &laid(a, 1)?, &companion(a, 2)?, layer_of(at(a, 3))?).map(|r| object([("laid", laid_value(&r.laid)), ("notes", r.notes.out())])),
        "h:uv-edits.keepLooks" => |a| keep_looks(a),
        "h:uv-edits.pinnedFacesOf" => |a| edits::pinned_faces_of(&selection_of(at(a, 0))?, layer_of(at(a, 1))?, &*companion(a, 2)?).map(|s| s.out()),
        "h:uv-edits.pinnedNote" => |a| Ok(edits::pinned_note(arg(a, 0)?).out()),
        "h:uv-edits.runEditOf" => run_edit,
        "h:uv-edits.checkAspect" => |a| edits::check_aspect(what(a, 0)?, what(a, 1)?, Some(at(a, 2))).map(|()| Value::Undef),

        "h:commit.commitMark" => |a| { let e = entry(a, 1)?; stamp::commit_mark(&design(a, 0)?, &e, &texture_of(&e, at(a, 2))?).map(|s| s.out()) },
        "h:commit.needsCommit" => |a| { let e = entry(a, 1)?; stamp::needs_commit(&design(a, 0)?, &e, &texture_of(&e, at(a, 2))?).and_then(yes) },
        "h:commit.stackStamp" => |a| Ok(stamp::stack_stamp(&entry(a, 0)?, what(a, 1)?).out()),
        "h:commit.plannedShare" => |a| commit::planned_share(&design(a, 0)?, bytes_of(at(a, 1))?).map(|x| or_undef(x, num)),
        "h:commit.dueCommits" => |a| commit::due_commits(&design(a, 0)?, &*companion(a, 1)?).map(|l| ids(&l)),

        "h:relay.movableStack" => |a| { let e = entry(a, 0)?; relay::movable_stack(&e, &texture_of(&e, at(a, 1))?, what(a, 2)?).map(|s| s.js()) },
        "h:relay.checkMovable" => |a| relay::check_movable(&entry(a, 0)?, &sheet_islands(at(a, 1), None)?, what(a, 2)?).map(|()| Value::Undef),
        "h:relay.layeredSheet" => |a| layered(a),
    );
}

/// `[list, changes, design, layer]`: the oracle's last two may be left out, Rust's callers give both.
fn moved_pins(a: &[Value]) -> Res<Value> {
    let d = design(a, 2)?;
    Ok(entry_value(&edits::moved_pins(&entry(a, 0)?, &laid_faces(&d, at(a, 1))?, &d, layer_of(at(a, 3))?)))
}
