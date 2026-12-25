// SPDX-License-Identifier: MIT
//! Unit 5A-5's bindings (see harness.rs): the planner and the paint layers. A texture list goes over as the oracle holds it: as
//! the companion's file has it, with the layers' pixels beside it.

use super::Bindings;
use crate::api::plain_companion::{companion, Js};
use super::format::{at, each, field, int, list, map, raw, slot, word, wrong, Res};
use crate::api::plain_out::{arg, plain, plain_names, Plain};
use super::num as number;
use crate::companion::surface_paint::read_fill;
use crate::companion::{Blend, LayerFill, PaintLayer, PaintStack, Raster, Rec, SurfaceEntry, SurfaceTexture, Text, Tile, TILE_BYTES};
use crate::format::header::Slot;
use crate::format::view::{bytes, num, object, or_null, text};
use crate::given::MeshFace;
use crate::js::json::{string_value, Map};
use crate::js::map::{JsMap, JsSet};
use crate::mesh::Mesh;
use crate::model::commands::FaceRef;
use crate::ops::Ops;
use crate::texture::image::Image;
use crate::texture::paint::{files, flatten, fresh, raster, reduce, sha256, stack, stamp};
use crate::texture::planner::{self, PlannedEdit};
use crate::texture::surface_state::{self as ss, FaceAt, PlacedPlaces, WriteFacesChange};
use crate::vec3::Vec2;
use crate::wire::Value;
use std::collections::BTreeMap;
use std::sync::Arc;

plain_names!(files::LayerTroubleWhy, flatten::LayerTroubleKind);
plain! {
    files::LayerTrouble { file, texture, why, size[?], layers[?], past[?] }
    flatten::LayerTrouble { kind, layers, why }
    FaceRef { part, state[?], face }
}

// ------------------------------------------------------------------ pixels

/// What the companion holds is as `Js` has it (api/plain_companion.rs): the oracle's own values in memory, not a file's.
macro_rules! as_held {
    ($($t:ty),* $(,)?) => { $(
        impl Plain for $t {
            fn out(&self) -> Value { Js::js(self) }
            fn read(v: &Value) -> Res<Self> { Js::of(v) }
        }
    )* };
}
as_held!(Arc<Tile>, Arc<SurfaceEntry>, SurfaceTexture, Arc<PaintStack>, PaintLayer);

/// The pixels of one call with every tile of the same bytes one tile: the wire copies what the oracle's inputs share, and
/// pixelDelta tells tiles apart by which they are.
fn sharing(kept: &mut Vec<Arc<Tile>>, p: &Pixels) -> Pixels {
    let mut one = |t: &Arc<Tile>| {
        if let Some(had) = kept.iter().find(|x| x.px == t.px) {
            return had.clone();
        }
        kept.push(t.clone());
        t.clone()
    };
    p.iter().map(|(f, r)| (f.clone(), Arc::new(Raster { rev: r.rev, w: r.w, h: r.h, tiles: r.tiles.iter().map(|t| t.as_ref().map(&mut one)).collect() }))).collect()
}
type Pixels = Rec<Arc<Raster>>;
fn image(v: &Value) -> Res<Image> {
    let m = map(v)?;
    let mut img = Image::new(super::format::float(field(m, "width"))?, super::format::float(field(m, "height"))?, None)?;
    img.data = raw(field(m, "data"))?.to_vec();
    Ok(img)
}
fn delta(d: &raster::PixelDelta) -> Value {
    let tiles = d.tiles.iter().map(|(i, t)| Value::List(vec![num(*i), t.out()])).collect();
    object([("file", string_value(&d.file.to_units())), ("w", num(d.w)), ("h", num(d.h)), ("tiles", Value::List(tiles))])
}
fn delta_of(v: &Value) -> Res<raster::PixelDelta> {
    let m = map(v)?;
    let tiles = each(field(m, "tiles"), |t| match list(t)? {
        [i, t] => Ok((int(i)?, Plain::read(t)?)),
        _ => wrong("a tile and its place"),
    })?;
    Ok(raster::PixelDelta { file: word(field(m, "file"))?.into(), w: int(field(m, "w"))?, h: int(field(m, "h"))?, tiles })
}

// ------------------------------------------------------------------ the texture list

fn fill(a: &[Value], i: usize) -> Res<Option<LayerFill>> {
    match at(a, i) {
        Value::Undef => Ok(None),
        v => read_fill(Some(v)).map(Some).or_else(|_| wrong("a fill")),
    }
}
fn palette(v: &Value) -> Res<Vec<Slot>> {
    each(v, slot)
}
fn stack_text(t: &Text) -> Value {
    string_value(&t.to_units())
}

// ------------------------------------------------------------------ faces

fn one(v: &Value) -> Res<Arc<Mesh>> {
    super::format::mesh(&Value::List(vec![v.clone()]))
}
fn face_out(m: &Mesh, f: u32) -> Value {
    match crate::format::view::faces(m) {
        Value::List(l) => l.into_iter().nth(f as usize).unwrap_or(Value::Undef),
        v => v,
    }
}
fn face_at(v: &Value) -> Res<FaceAt> {
    let m = map(v)?;
    // The face comes alone, so its number is its own in the part and 0 in the mesh made here.
    Ok(FaceAt { part: Plain::read(field(m, "part"))?, state: Plain::read(field(m, "state"))?, face: int(field(m, "face"))?, f: MeshFace { mesh: one(field(m, "f"))?, face: 0 } })
}
fn faces_at(l: &[FaceAt]) -> Value {
    let mut made: Option<(Arc<Mesh>, Vec<Value>)> = None;
    let mut out = vec![];
    for x in l {
        if !made.as_ref().is_some_and(|(m, _)| Arc::ptr_eq(m, &x.f.mesh)) {
            let Value::List(all) = crate::format::view::faces(&x.f.mesh) else { continue };
            made = Some((x.f.mesh.clone(), all));
        }
        let f = made.as_ref().and_then(|(_, all)| all.get(x.f.face as usize).cloned()).unwrap_or(Value::Undef);
        out.push(object([("part", x.part.out()), ("state", x.state.map_or(Value::Undef, |s| s.out())), ("face", num(x.face)), ("f", f)]));
    }
    Value::List(out)
}
fn with_slot_and_uvs(a: &[Value]) -> Res<Value> {
    let (m, uvs) = (one(at(a, 0))?, arg::<Option<Vec<Vec2>>>(a, 2)?);
    let edits = BTreeMap::from([(0, (arg::<Option<u8>>(a, 1)?, uvs.as_deref()))]);
    Ok(face_out(&*ss::with_slots_and_uvs(&m, &edits)?, 0))
}
fn change(v: &Value) -> Res<WriteFacesChange> {
    let m = map(v)?;
    Ok(WriteFacesChange { at: face_at(field(m, "at"))?, slot: Plain::read(field(m, "slot"))?, uvs: Plain::read(field(m, "uvs"))? })
}
fn places(v: &Value) -> Res<JsMap<String, Option<PlacedPlaces>>> {
    let Value::Map(l) = v else { return wrong("a map of places") };
    let place = |v: &Value| super::format::opt(v, |v| Ok(PlacedPlaces { slot: int(field(map(v)?, "slot"))?, rect: Plain::read(field(map(v)?, "rect"))? }));
    l.iter().map(|(k, v)| Ok((word(k)?.to_owned(), place(v)?))).collect()
}
fn edit(v: &Value) -> Res<PlannedEdit> {
    let m = map(v)?;
    let a = list(field(m, "args"))?;
    Ok(match word(field(m, "op"))? {
        "setPaletteSlot" => PlannedEdit::SetPaletteSlot { index: arg(a, 0)?, slot: slot(at(a, 1))? },
        "setUVs" => PlannedEdit::SetUvs { face: arg(a, 0)?, uvs: arg(a, 1)? },
        _ => PlannedEdit::SetFaceAttributes {
            part: arg(a, 0)?,
            faces: arg(a, 1)?,
            tex_index: int(field(map(at(a, 2))?, "texIndex"))?,
            state: if let Value::Obj(m) = at(a, 3) { Plain::read(field(m, "state"))? } else { None },
        },
    })
}

// ------------------------------------------------------------------ layers

pub fn layer_bytes(v: &Value) -> Res<files::LayerBytes> {
    Ok(match v {
        Value::Bytes(b) => files::LayerBytes::U8s(b.to_vec()),
        v => if word(v)? == "many" { files::LayerBytes::Many } else { files::LayerBytes::Missing },
    })
}
pub fn layers_read(r: &files::LayersRead) -> Value {
    let (mut pixels, mut hashes) = (Map::new(), Map::new());
    r.pixels.iter().for_each(|(f, r)| drop(pixels.insert(f.clone(), r.out())));
    r.hashes.iter().for_each(|(f, h)| drop(hashes.insert(f.clone(), h.out())));
    object([("pixels", Value::Obj(pixels)), ("hashes", Value::Obj(hashes)), ("trouble", r.trouble.out())])
}
fn read_layers(a: &[Value]) -> Res<Value> {
    let given = map(at(a, 1))?.iter().map(|(k, v)| Ok((k.to_string(), layer_bytes(v)?))).collect::<Res<_>>()?;
    let o = files::ReadLayersO { max_bytes: Plain::read(field(map(at(a, 2))?, "maxBytes"))? };
    let r = files::read_layers(Some(&files::ReadLayersOf::SurfaceEntry(arg(a, 0)?)), &given, &o)?;
    Ok(layers_read(&r))
}
fn laid_layers(a: &[Value]) -> Res<Value> {
    flatten::laid_layers(&arg(a, 0)?, &arg(a, 1)?, &arg(a, 2)?, arg::<Option<String>>(a, 3)?.as_deref(), None).map(|r| laid_value(r.as_ref()))
}
pub fn laid_value(r: Option<&flatten::LaidLayersResult>) -> Value {
    let part = |x: &Option<Arc<Vec<u8>>>| x.as_ref().map_or(Value::Undef, |b| bytes(b));
    or_null(r, |r| {
        let layers = r.layers.as_ref().map(|l| {
            let mut m = Map::new();
            l.iter().for_each(|(id, x)| drop(m.insert(id.clone(), object([("mask", part(&x.mask)), ("fill", part(&x.fill))]))));
            Value::Obj(m)
        });
        object([("key", r.key.out()), ("layers", layers.unwrap_or(Value::Null))])
    })
}
fn blend(v: &Value) -> Res<Blend> {
    Ok(match word(v)? {
        "normal" => Blend::Normal,
        "multiply" => Blend::Multiply,
        "screen" => Blend::Screen,
        "overlay" => Blend::Overlay,
        _ => return wrong("a blend"),
    })
}
fn with_tiles(a: &[Value]) -> Res<Value> {
    let Value::Map(l) = at(a, 1) else { return wrong("a map of tiles") };
    let tiles = l.iter().map(|(i, t)| Ok((super::format::float(i)?, if *t == Value::Null { None } else { Some(raw(t)?) }))).collect::<Res<Vec<_>>>()?;
    Ok(raster::with_tiles(&arg(a, 0)?, &tiles)?.out())
}
/// pixelDelta's two records, with the tiles they share shared again.
fn pixel_delta(a: &[Value]) -> Res<Value> {
    let mut kept = vec![];
    let [before, after] = [0, 1].map(|i| arg::<Option<Pixels>>(a, i).map(|p| p.map(|p| sharing(&mut kept, &p))));
    let (before, after) = (before?, after?);
    Ok(Value::List(raster::pixel_delta(before.as_ref(), after.as_ref()).iter().map(delta).collect()))
}
fn fresh_stack(a: &[Value]) -> Res<Value> {
    let r = fresh::fresh_stack(&arg(a, 0)?, &Text::from(word(at(a, 1))?), &image(at(a, 2))?, arg(a, 3)?);
    Ok(object([("stack", r.stack.out()), ("pixels", r.pixels.out())]))
}

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:stack.whyNoLayers" => |a| Ok(stack::why_no_layers(&arg(a, 0)?, &companion(a, 1)?, word(at(a, 2))?)?.out()),
        "h:raster.pixelDelta" => |a| pixel_delta(a),
        "h:raster.applyPixels" => |a| Ok(raster::apply_pixels(arg::<Option<Pixels>>(a, 0)?.as_ref(), &each(at(a, 1), delta_of)?).out()),
        "h:files.MAX_LAYER_FILES" => |_| Ok(files::MAX_LAYER_FILES.out()),
        "h:files.MAX_LAYER_FILE_BYTES" => |_| Ok(files::MAX_LAYER_FILE_BYTES.out()),
        "h:files.layerPng" => |a| Ok(bytes(&files::layer_png(&arg(a, 0)?)?)),
        "h:files.layerNotes" => |a| Ok(files::layer_notes(&arg::<Vec<_>>(a, 0)?, arg::<Option<Vec<String>>>(a, 1)?.as_deref()).out()),
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "h:surface-state.gutterBox" => |a| Ok(ss::gutter_box(&arg(a, 0)?, &arg(a, 1)?).out()),
        "h:flatten.laidLayers" => |a| laid_layers(a),
        "h:files.olderSheets" => |a| Ok(files::older_sheets(&arg(a, 0)?, arg::<Option<Arc<SurfaceEntry>>>(a, 1)?.as_ref(), &arg::<Vec<String>>(a, 2)?, &arg::<JsSet<String>>(a, 3)?)?.out()),
        "h:surface-state.withEntry" => |a| Ok(ss::with_entry(&companion(a, 0)?, &Js::of(at(a, 1))?).js()),
        "h:surface-state.slotOfFace" => |a| Ok(num(ss::slot_of_face((&*one(at(a, 0))?, 0))?)),
        "h:surface-state.imageAspect" => |a| Ok(ss::image_aspect(&arg(a, 0)?, (&*one(at(a, 1))?, 0))?.out()),
        "h:surface-state.facesBySlot" => |a| Ok(Value::List(ss::faces_by_slot(&arg(a, 0)?, word(at(a, 1))?)?.iter().map(|l| faces_at(l)).collect())),
        "h:surface-state.slotUse" => |a| Ok(ss::slot_use(&arg(a, 0)?)?.out()),
        "h:surface-state.withSlotAndUVs" => |a| with_slot_and_uvs(a),
        "h:surface-state.writeFaces" => |a| Ok(ss::write_faces(&arg(a, 0)?, &each(at(a, 1), change)?)?.out()),
        "h:surface-state.inRect" => |a| Ok(ss::in_rect(&face_at(at(a, 0))?, &arg(a, 1)?, number(a, 2)?, number(a, 3)?).out()),
        "h:surface-state.hasImage" => |a| Ok(ss::has_image(&slot(at(a, 0))?).out()),
        "h:surface-state.placeIsStale" => |a| Ok(ss::place_is_stale(&arg(a, 0)?, &palette(at(a, 1))?).out()),
        "h:surface-state.texturesOn" => |a| Ok(ss::textures_on(&arg(a, 0)?, arg(a, 1)?).out()),
        "h:surface-state.lostNote" => |a| Ok(ss::lost_note(&arg::<Vec<String>>(a, 0)?).out()),
        "h:surface-state.sameStateFace" => |a| Ok(ss::same_state_face(arg(a, 0)?, (&*one(at(a, 1))?, 0), (&*one(at(a, 2))?, 0))?.out()),
        "h:surface-state.turretIds" => |a| Ok(ss::turret_ids(&arg(a, 0)?).out()),
        "h:surface-state.placed" => |a| Ok(ss::placed(&arg(a, 0)?, &places(at(a, 1))?, arg::<Option<Vec<SurfaceTexture>>>(a, 2)?.as_deref()).out()),
        "h:planner.PLANNER_SHEET_PX" => |_| Ok(planner::PLANNER_SHEET_PX.out()),
        "h:planner.PLANNER_CLEAN_MIP" => |_| Ok(planner::PLANNER_CLEAN_MIP.out()),
        "h:planner.PLANNER_GUTTER_PX" => |_| Ok(planner::PLANNER_GUTTER_PX.out()),
        "h:planner.REQUEST_NAMES" => |_| Ok(Value::List(planner::REQUEST_NAMES.iter().map(|n| text(*n)).collect())),
        "h:planner.pieceGutter" => |a| Ok(planner::piece_gutter(number(a, 0)?).out()),
        "h:planner.sheetGutter" => |a| Ok(planner::sheet_gutter(&arg::<Vec<Vec2>>(a, 0)?).out()),
        "h:planner.farSide" => |a| Ok(planner::far_side(number(a, 0)?, arg(a, 1)?).out()),
        "h:planner.pieceBox" => |a| Ok(planner::piece_box(&arg(a, 0)?, &arg::<Vec<Vec2>>(a, 1)?).out()),
        "h:planner.applyPlannedEdits" => |a| Ok(planner::apply_planned_edits(&arg(a, 0)?, &each(at(a, 1), edit)?)?.out()),
        "h:raster.TILE_PX" => |_| Ok(crate::companion::surface_paint::TILE_PX.out()),
        "h:raster.TILE_BYTES" => |_| Ok(TILE_BYTES.out()),
        "h:raster.tilesOf" => |a| Ok(raster::tiles_of(arg(a, 0)?, arg(a, 1)?).out()),
        "h:raster.clearRaster" => |a| Ok(raster::clear_raster(arg(a, 0)?, arg(a, 1)?).out()),
        "h:raster.rasterOf" => |a| Ok(raster::raster_of(&image(at(a, 0))?, arg::<Option<Arc<Raster>>>(a, 1)?.as_ref()).out()),
        "h:raster.sharedRaster" => |a| Ok(raster::shared_raster(&arg(a, 0)?, arg::<Option<Arc<Raster>>>(a, 1)?.as_ref()).out()),
        "h:raster.seesThrough" => |a| Ok(raster::sees_through(&arg(a, 0)?).out()),
        "h:raster.withTiles" => |a| with_tiles(a),
        "h:fresh.nextStackId" => |a| Ok(fresh::next_stack_id(&arg(a, 0)?).out()),
        "h:fresh.freshStack" => |a| fresh_stack(a),
        "h:sha256.sha256" => |a| Ok(sha256::sha256(raw(at(a, 0))?).out()),
        "h:sha256.sha256Text" => |a| Ok(sha256::sha256_text(&arg::<String>(a, 0)?).out()),
        "h:stamp.hashOfRaster" => |a| Ok(stamp::hash_of_raster(&*arg::<Arc<Raster>>(a, 0)?).out()),
        "h:stamp.stackStamp" => |a| Ok(stamp::stack_stamp(&arg(a, 0)?, word(at(a, 1))?).out()),
        "h:stamp.warmStamps" => |a| Ok(stamp::warm_stamps(&arg(a, 0)?, number(a, 1)?).out()),
        "h:stamp.commitMark" => |a| Ok(stamp::commit_mark(&arg(a, 0)?, &arg(a, 1)?, &arg(a, 2)?)?.out()),
        "h:stamp.needsCommit" => |a| Ok(stamp::needs_commit(&arg(a, 0)?, &arg(a, 1)?, &arg(a, 2)?)?.out()),
        "h:stamp.markCommitted" => |a| Ok(stamp::mark_committed(&arg(a, 0)?, &arg(a, 1)?, &arg::<Vec<String>>(a, 2)?)?.out()),
        "h:flatten.drawn" => |a| Ok(flatten::drawn(&arg(a, 0)?).out()),
        "h:flatten.readsFaces" => |a| Ok(flatten::reads_faces(&arg(a, 0)?).out()),
        "h:flatten.colorNamesIn" => |a| Ok(Value::List(flatten::color_names_in(fill(a, 0)?.as_ref()).iter().map(stack_text).collect())),
        "h:flatten.rastersOf" => |a| Ok(flatten::rasters_of(&arg(a, 0)?).out()),
        "h:flatten.pixelTrouble" => |a| Ok(flatten::pixel_trouble(&arg(a, 0)?, &arg(a, 1)?, arg::<Option<Vec<PaintLayer>>>(a, 2)?.as_deref()).out()),
        "h:flatten.layerTrouble" => |a| Ok(flatten::layer_trouble(&arg(a, 0)?, word(at(a, 1))?).out()),
        "h:flatten.stackTrouble" => |a| Ok(flatten::stack_trouble(&arg(a, 0)?, word(at(a, 1))?).out()),
        "h:flatten.laidHash" => |a| Ok(flatten::laid_hash(&arg(a, 0)?, &arg(a, 1)?, &arg(a, 2)?, &arg(a, 3)?)?.out()),
        "h:flatten.blended" => |a| Ok(f64::from(flatten::blended(blend(at(a, 0))?, number(a, 1)? as f32, number(a, 2)? as f32)).out()),
        "h:flatten.lostMaskFaces" => |a| Ok(flatten::lost_mask_faces(&arg(a, 0)?, &arg(a, 1)?, &arg(a, 2)?, &arg(a, 3)?)?.out()),
        "h:flatten.maskIsShared" => |a| Ok(flatten::mask_is_shared(&arg(a, 0)?, &arg(a, 1)?, &arg(a, 2)?, &arg(a, 3)?)?.out()),
        "h:flatten.sharedMaskNote" => |a| Ok(flatten::shared_mask_note(&arg(a, 0)?, &arg(a, 1)?).out()),
        "h:reduce.sameImage" => |a| Ok(reduce::same_image(&image(at(a, 0))?, &image(at(a, 1))?)?.out()),
        "h:reduce.isTwoColors" => |a| Ok(reduce::is_two_colors(&image(at(a, 0))?).out()),
        "h:reduce.ownedBy" => |a| Ok(reduce::owned_by(word(at(a, 0))?).out()),
        "h:stack.checkColors" => |a| stack::check_colors(&*arg::<Arc<SurfaceEntry>>(a, 0)?, fill(a, 1)?.as_ref(), word(at(a, 2))?).map(|()| Value::Undef),
        "h:stack.nextLayerId" => |a| Ok(stack::next_layer_id(&*arg::<Arc<PaintStack>>(a, 0)?).out()),
        "h:files.MAX_LAYER_PIXELS" => |_| Ok(files::MAX_LAYER_PIXELS.out()),
        "h:files.readLayers" => |a| read_layers(a),
    );
}
