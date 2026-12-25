// SPDX-License-Identifier: MIT
//! Unit 1C-1's bindings (see harness.rs): the companion's file and its sections but for props and rooms.

use super::Bindings;
use crate::api::plain_out::companion_value;
use super::common::{design, each_of, face, faces, mesh_value, named, option, vec, yes};
use crate::api::plain_companion::{arg, arg_opt, companion, items, obj, record, Js};
use super::format::{at, field, flag, word, Res};
use crate::build::hull::elements::MeshElements;
use crate::companion::index::{self as ix, CompanionEdit, ReadCompanionO, RecoveryLeftOut, StaleEntry, WriteCompanionOptions};
use crate::companion::layer_copy as lc;
use crate::companion::links::{self as lk, MovedWhole};
use crate::companion::rec::{Rec, Text};
use crate::companion::surface_paint::{LayerRecordsResult, RenameLayerFilesFiles};
use crate::companion::surface_uv::{DetailOfS, OwnsTexelsS, StaleSurfaceUvResult};
use crate::companion::{cursor, doors, drop, empty_companion, hidden_faces as hf, new_part_type as nt, part_names as pn, references as re, sketches as sk, surface as su, surface_paint as sp, surface_uv as uv, systems as sy};
use crate::companion::{Companion, LinkGroup};
use crate::fit::reference::FitView;
use crate::format::parts::PartId;
use crate::format::view::{num, object, text};
use crate::format::clamp::FaceOf;
use crate::js::json::Map;
use crate::js::map::JsSet;
use crate::mesh::Mesh;
use crate::model::args::{Args, FromValue};
use crate::model::edit::{Budget, Edit};
use crate::model::op_table::{find, Side, ROWS};
use crate::ops::Ops;
use crate::vec3::Segment;
use crate::wire::{SohError, Value};
use std::sync::Arc;

/// The view a picture is made for: the fit's own type, by the same names.
fn view(a: &[Value], i: usize) -> Res<FitView> {
    named(at(a, i), FitView::from_name)
}

record!(StaleSurfaceUvResult { seams = "seams", pins = "pins", marks = "marks" });
record!(LayerRecordsResult { file = "file", sha256 = "sha256" });
record!(RenameLayerFilesFiles { file = "file", sha256 ? "sha256" });

/// A result: a value, null or a companion, by `Js`.
pub(super) fn out<T: Js>(x: T) -> Res<Value> {
    Ok(x.js())
}
pub(super) fn made(c: Result<Arc<Companion>, SohError>) -> Res<Value> {
    companion_value(&c?)
}
pub(super) fn matrix(a: &[Value], i: usize) -> Res<[f64; 16]> {
    arg(a, i)
}
/// A Set of texts.
pub(super) fn texts(v: &Value) -> Res<JsSet<String>> {
    let Value::Set(l) = v else { return Err(SohError::arg("not a Set")) };
    let mut out = JsSet::new();
    for x in l {
        out.add(word(x)?.to_owned());
    }
    Ok(out)
}
/// The names of some rows, in the table's order.
fn rows(good: fn(&crate::model::op_table::OpRow) -> bool) -> Value {
    Value::List(ROWS.iter().filter(|r| good(r)).map(|r| text(r.name)).collect())
}
fn stale(e: &StaleEntry) -> Value {
    object([("where", text(e.where_.name())), ("key", e.key.js()), ("missing", e.missing.js()), ("text", e.text.js())])
}
/// The one face an argument holds.
fn one(m: &Arc<Mesh>) -> FaceOf<'_> {
    (m, 0)
}
/// A face whose first corner is the vertex argument `i` is.
fn vertex(a: &[Value], i: usize) -> Res<Arc<Mesh>> {
    let v = at(a, i).clone();
    let tri = Value::List(vec![v.clone(), v.clone(), v]);
    let f = object([("type", num(1)), ("attr", Value::Bytes(Arc::from([0u8]))), ("tris", Value::List(vec![tri])), ("edges", Value::List(vec![]))]);
    face(&[f], 0)
}
/// writeCompanion's options, which it writes its warnings and what it left out into.
fn write_companion(a: &mut [Value]) -> Res<Value> {
    let c = companion(a, 0)?;
    if matches!(at(a, 1), Value::Undef) {
        return out(ix::write_companion(&c, None));
    }
    let mut o = WriteCompanionOptions {
        unsaved: option(a, 1, "unsaved", flag)?.unwrap_or(false),
        recovery: option(a, 1, "recovery", flag)?.unwrap_or(false),
        layers: option(a, 1, "layers", Vec::of)?,
        warnings: option(a, 1, "warnings", Vec::of)?,
        left_out: option(a, 1, "leftOut", |l| items(l)?.iter().map(|x| RecoveryLeftOut::from_name(word(x)?).ok_or_else(|| SohError::arg("not a name of what is left out"))).collect())?,
    };
    let text_made = ix::write_companion(&c, Some(&mut o));
    let mut m = obj(&a[1])?.clone();
    if let Some(w) = &o.warnings {
        m.insert("warnings".to_owned(), w.js());
    }
    if let Some(l) = &o.left_out {
        m.insert("leftOut".to_owned(), Value::List(l.iter().map(|x| text(x.name())).collect()));
    }
    a[1] = Value::Obj(m);
    out(text_made)
}
fn label(a: &mut [Value]) -> Res<Value> {
    let op = word(at(a, 0))?;
    let row = find(op).ok_or_else(|| SohError::arg("not a companion edit"))?;
    let edit = CompanionEdit::read(op, &mut Args::read(row, at(a, 1).clone(), &mut Budget::default())?)?;
    out(ix::companion_edit_label(&edit, arg_opt::<Arc<Companion>>(a, 2)?.as_ref()))
}
fn moved_whole(v: &Value) -> Res<MovedWhole> {
    let Value::Set(l) = v else { return Ok(MovedWhole::All) };
    let mut s = JsSet::new();
    for x in l {
        s.add(PartId::of(x)?);
    }
    Ok(MovedWhole::These(s))
}

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:cursor.cursorOf" => |a| Ok(vec(&cursor::cursor_of(&companion(a, 0)?))),
        "h:cursor.withCursor" => |a| companion_value(&cursor::with_cursor(&companion(a, 0)?, &arg(a, 1)?)),
        "h:doors.doorRecordOf" => |a| out(doors::door_record_of(&companion(a, 0)?, arg(a, 1)?)),
        "h:hidden-faces.hiddenFaceIndices" => |a| out(hf::hidden_face_indices(&companion(a, 0)?, arg(a, 1)?, &faces(a, 2)?)?),
        "h:hidden-faces.facesOfElements" => |a| {
            let what = word(at(a, 2))?;
            out(hf::faces_of_elements(&faces(a, 0)?, &MeshElements::from_value(at(a, 1), what)?, what)?)
        },
        "h:index.EMPTY_COMPANION" => |_| out(empty_companion()),
        "h:index.referencePlaneProblem" => |a| out(ix::reference_plane_problem(at(a, 0))),
        "h:index.liveSymmetryProblem" => |a| out(ix::live_symmetry_problem(at(a, 0))),
        "h:index.readCompanion" => |a| {
            let o = ReadCompanionO { unsaved: option(a, 1, "unsaved", flag)?, check: option(a, 1, "check", flag)? };
            let r = ix::read_companion(word(at(a, 0))?, &o);
            Ok(object([("companion", companion_value(&r.companion)?), ("readable", r.readable.js()), ("warnings", r.warnings.js())]))
        },
        "h:index.writeCompanion" => write_companion,
        "h:index.companionJson" => |a| out(ix::companion_json(at(a, 0), arg_opt::<String>(a, 1)?.as_deref().unwrap_or(""))),
        "h:index.staleEntries" => |a| Ok(each_of(&ix::stale_entries(&design(a, 0)?, &companion(a, 1)?)?, stale)),
        "h:index.companionPathOf" => |a| out(ix::companion_path_of(word(at(a, 0))?)),
        "h:layer-copy.tilesToPack" => |a| out(lc::tiles_to_pack(arg_opt(a, 0)?.as_ref(), &arg::<Vec<Text>>(a, 1)?)),
        "h:links.linkGroupProblem" => |a| out(lk::link_group_problem(at(a, 0))),
        "h:new-part-type.newPartTypeOf" => |a| out(nt::new_part_type_of(&companion(a, 0)?)),
        "h:part-names.PART_NAME_MAX" => |_| out(pn::PART_NAME_MAX),
        "h:part-names.partName" => |a| out(pn::part_name(&companion(a, 0)?, arg(a, 1)?)),
        "h:references.referenceFrame" => |a| {
            let r = re::reference_frame(view(a, 0)?)?;
            Ok(object([("u", vec(&r.u)), ("v", vec(&r.v))]))
        },
        "h:references.newReferencePlane" => |a| out(re::new_reference_plane(&design(a, 0)?, &companion(a, 1)?, &arg(a, 2)?, view(a, 3)?, arg(a, 4)?)?),
        "h:references.scaleReference" => |a| out(re::scale_reference(&arg(a, 0)?, &arg(a, 1)?, &arg(a, 2)?, arg(a, 3)?)?),
        "h:references.transformReference" => |a| out(re::transform_reference(&arg(a, 0)?, &matrix(a, 1)?)?),
        "h:references.renameReferenceFilesIn" => |a| companion_value(&re::rename_reference_files_in(&companion(a, 0)?, &arg(a, 1)?)),
        "h:sketches.newSketchId" => |a| out(sk::new_sketch_id(&companion(a, 0)?)),
        "h:sketches.picturePoint" => |a| Ok(vec(&sk::picture_point(&arg(a, 0)?, &arg(a, 1)?))),
        "h:sketches.sketchShown" => |a| yes(sk::sketch_shown(&arg(a, 0)?, &arg::<Vec<_>>(a, 1)?)),
        "h:sketches.sketchStrokesWorld" => |a| out(sk::sketch_strokes_world(&arg(a, 0)?, &arg::<Vec<_>>(a, 1)?)),
        "h:surface.DEFAULT_PINS" => |_| out(su::DEFAULT_PINS.to_vec()),
        "h:surface.misplacedNotes" => |a| out(su::misplaced_notes(&design(a, 0)?, &companion(a, 1)?)?),
        "h:surface.surfaceOf" => |a| out(su::surface_of(&design(a, 0)?, &companion(a, 1)?)?),
        "h:surface-uv.DETAIL_WEIGHT" => |_| Ok(object(uv::detail_weight::ALL.iter().map(|(k, x)| (*k, num(*x))))),
        "h:systems.DEFAULT_QUALITY" => |_| out(sy::DEFAULT_QUALITY),
        "h:systems.qualityOf" => |a| out(sy::quality_of(&companion(a, 0)?)),
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "h:surface-paint.layerRecords" => |a| out(sp::layer_records(arg_opt(a, 0)?.as_ref())),
        "h:cursor.cursorProblem" => |a| out(cursor::cursor_problem(at(a, 0))),
        "h:doors.doorRecordProblem" => |a| out(doors::door_record_problem(at(a, 0))),
        "h:doors.readDoorRecord" => |a| out(doors::read_door_record(at(a, 0))),
        "h:doors.withDoorRecord" => |a| made(doors::with_door_record(&companion(a, 0)?, arg(a, 1)?, arg_opt(a, 2)?.as_ref())),
        "h:doors.followDoorRecords" => |a| made(doors::follow_door_records(&companion(a, 0)?, &arg::<Vec<PartId>>(a, 1)?, &matrix(a, 2)?)),
        "h:hidden-faces.hiddenFacesProblem" => |a| out(hf::hidden_faces_problem(at(a, 0))),
        "h:hidden-faces.storedFacesMatched" => |a| out(hf::stored_faces_matched(&faces(a, 0)?, &arg::<Vec<_>>(a, 1)?)?),
        "h:hidden-faces.staleHiddenFaces" => |a| {
            let l = hf::stale_hidden_faces(&design(a, 0)?, &companion(a, 1)?)?;
            Ok(each_of(&l, |x| object([("part", x.part.js()), ("gone", x.gone.js()), ("unmatched", x.unmatched.js())])))
        },
        "h:hidden-faces.dropStaleHiddenFaces" => |a| made(hf::drop_stale_hidden_faces(&companion(a, 0)?, &design(a, 1)?, &texts(at(a, 2))?)),
        "h:hidden-faces.hideFaces" => |a| made(hf::hide_faces(&companion(a, 0)?, &design(a, 1)?, arg(a, 2)?, &arg::<Vec<_>>(a, 3)?)),
        "h:hidden-faces.showFaces" => |a| out(hf::show_faces(&companion(a, 0)?, arg(a, 1)?)),
        "h:index.COMPANION_OPS" => |_| Ok(rows(|r| r.side == Side::Companion)),
        "h:index.referenceFileProblem" => |a| out(ix::reference_file_problem(at(a, 0))),
        "h:index.companionEditLabel" => label,
        "h:layer-copy.LAYER_COPY_BYTES" => |_| out(lc::LAYER_COPY_BYTES),
        "h:layer-copy.LAYER_COPY_TEXT" => |_| out(lc::layer_copy_text()),
        // The compressor of the layers' tiles, for the oracle's copies too.
        "harness.deflateTile" => |a| Ok(crate::format::view::bytes(&lc::deflated(super::format::raw(at(a, 0))?))),
        "h:layer-copy.unpackLayers" => |a| {
            let mut warnings: Vec<String> = arg(a, 2)?;
            let r = lc::unpack_layers(at(a, 0), &arg(a, 1)?, &mut warnings);
            a[2] = warnings.js();
            out(r)
        },
        "h:links.WHOLE_MOVE_OPS" => |_| Ok(rows(|r| r.moves_whole())),
        "h:links.readLinkGroup" => |a| out(lk::read_link_group(at(a, 0))),
        "h:links.groupKeyOf" => |a| out(lk::group_key_of(&arg(a, 0)?, arg(a, 1)?)),
        "h:links.linkCopies" => |a| {
            let copies = items(at(a, 2))?.iter().map(|c| Ok((PartId::of(field(obj(c)?, "id"))?, Js::of(field(obj(c)?, "m"))?))).collect::<Res<Vec<_>>>()?;
            out(lk::link_copies(&arg(a, 0)?, arg(a, 1)?, &copies))
        },
        "h:links.unlinkParts" => |a| out(drop::unlink_parts(&arg(a, 0)?, &arg::<Vec<PartId>>(a, 1)?.into_iter().collect())),
        "h:links.followLinks" => |a| out(lk::follow_links(&arg(a, 0)?, &arg::<Vec<PartId>>(a, 1)?, &matrix(a, 2)?)),
        "h:links.linkable" => |a| yes(lk::linkable(&design(a, 0)?, arg(a, 1)?)),
        "h:links.sameFaces" => |a| yes(lk::same_faces(&*faces(a, 0)?, &*faces(a, 1)?)),
        "h:links.carryLinked" => |a| {
            let r = lk::carry_linked(&design(a, 0)?, &design(a, 1)?, &arg::<Vec<LinkGroup>>(a, 2)?, &moved_whole(at(a, 3))?)?;
            Ok(object([("replace", each_of(&r.replace, |x| object([("id", x.id.js()), ("faces", mesh_value(&x.faces))]))), ("notes", r.notes.js())]))
        },
        "h:links.movedWholeBy" => |a| {
            let mut budget = Budget::default();
            let edits = items(at(a, 0))?.iter().map(|e| Edit::read(e.clone(), Side::Design, &mut budget)).collect::<Res<Vec<_>>>()?;
            Ok(match lk::moved_whole_by(&edits) {
                MovedWhole::All => text("all"),
                MovedWhole::These(ids) => Value::Set(ids.iter().map(Js::js).collect()),
            })
        },
        "h:new-part-type.readNewPartType" => |a| {
            let r = nt::read_new_part_type(at(a, 0));
            Ok(object([("type", r.ty.js())].into_iter().chain(r.problem.map(|p| ("problem", p.js())))))
        },
        "h:new-part-type.isNewPartType" => |a| yes(nt::read_new_part_type(at(a, 0)).ty.is_some()),
        "h:new-part-type.applySetNewPartType" => |a| made(nt::apply_set_new_part_type(&companion(a, 0)?, &arg(a, 1)?)),
        "h:part-names.partNameProblem" => |a| out(pn::part_name_problem(at(a, 0))),
        "h:part-names.trimmedPartName" => |a| out(pn::trimmed_part_name(arg_opt(a, 0)?.as_ref())?),
        "h:part-names.setPartName" => |a| made(pn::set_part_name(&companion(a, 0)?, &design(a, 1)?, arg(a, 2)?, arg_opt(a, 3)?.as_ref())),
        "h:part-names.partNameLabel" => |a| out(pn::part_name_label(at(a, 0))),
        "h:references.followReferences" => |a| made(re::follow_references(&companion(a, 0)?, &matrix(a, 1)?)),
        "h:references.renameSources" => |a| out(re::rename_sources(&arg(a, 0)?, &arg(a, 1)?)),
        "h:sketches.MAX_SKETCH_STROKES" => |_| out(sk::MAX_SKETCH_STROKES),
        "h:sketches.MAX_STROKE_POINTS" => |_| out(sk::MAX_STROKE_POINTS),
        "h:sketches.sketchProblem" => |a| out(sk::sketch_problem(at(a, 0))),
        "h:sketches.readSketch" => |a| out(sk::read_sketch(at(a, 0))),
        "h:sketches.setSketch" => |a| made(sk::set_sketch(&companion(a, 0)?, &arg(a, 1)?)),
        "h:sketches.removeSketch" => |a| made(sk::remove_sketch(&companion(a, 0)?, &arg(a, 1)?)),
        "h:sketches.sketchEditLabel" => |a| out(sk::sketch_edit_label(arg_opt(a, 0)?.as_ref(), &arg(a, 1)?)),
        "h:sketches.followPictureSize" => |a| out(sk::follow_picture_size(&companion(a, 0)?, &arg(a, 1)?, &arg(a, 2)?)),
        "h:sketches.followWorldSketches" => |a| out(sk::follow_world_sketches(&companion(a, 0)?, &matrix(a, 1)?)),
        "h:surface.HULL_MATERIAL_NAME" => |_| Ok(text(su::HULL_MATERIAL_NAME)),
        "h:surface.PAST_UNIT_SQUARE" => |_| out(su::PAST_UNIT_SQUARE),
        "h:surface.UNSAVED_READ_EACH" => |_| out(su::UNSAVED_READ_EACH),
        "h:surface.UNSAVED_READ_TOTAL" => |_| out(su::UNSAVED_READ_TOTAL),
        "h:surface.withSourceHashes" => |a| out(su::with_source_hashes(&arg(a, 0)?, &arg(a, 1)?)),
        "h:surface.misplacedStacks" => |a| {
            let l = su::misplaced_stacks(&design(a, 0)?, &arg(a, 1)?)?;
            Ok(each_of(&l, |x| object([("texture", x.texture.js()), ("name", x.name.js()), ("slot", x.slot.js()), ("why", x.why.js())])))
        },
        "h:surface.tiledSlots" => |a| Ok(Value::Set(su::tiled_slots(&design(a, 0)?).iter().map(Js::js).collect())),
        "h:surface.nextTextureId" => |a| out(su::next_texture_id(&arg(a, 0)?, arg_opt::<Vec<Value>>(a, 1)?.as_deref())),
        "h:surface.surfaceTextureProblem" => |a| out(su::surface_texture_problem(at(a, 0))),
        "h:surface.readSurface" => |a| {
            let r = su::read_surface(at(a, 0), &su::ReadSurfaceO { unsaved: option(a, 1, "unsaved", flag)? });
            let fields = [("entry", r.entry.js()), ("unused", r.unused.js()), ("extra", r.extra.js()), ("warnings", r.warnings.js()), ("notices", r.notices.js())];
            Ok(object(fields.into_iter().chain(r.problem.map(|p| ("problem", p.js())))))
        },
        "h:surface.writeSurface" => |a| {
            let o = su::WriteSurfaceO { unsaved: option(a, 3, "unsaved", flag)?, layers: None, layers_left: None };
            out(su::write_surface(&arg(a, 0)?, arg_opt::<Vec<Value>>(a, 1)?.as_deref(), arg_opt::<Map>(a, 2)?.as_ref(), Some(&o)))
        },
        "h:surface-paint.TILE_PX" => |_| out(sp::TILE_PX),
        "h:surface-paint.LAYER_KINDS" => |_| Ok(each_of(&sp::LAYER_KINDS, |k| text(k.0))),
        "h:surface-paint.BLENDS" => |_| Ok(each_of(&sp::BLENDS, |k| text(k.0))),
        "h:surface-paint.isLayerFile" => |a| yes(sp::is_layer_file(at(a, 0))),
        "h:surface-paint.layerColorProblem" => |a| out(sp::layer_color_problem(at(a, 0))),
        "h:surface-paint.fillProblem" => |a| out(sp::fill_problem(at(a, 0))),
        "h:surface-paint.maskProblem" => |a| out(sp::mask_problem(at(a, 0))),
        "h:surface-paint.stackFiles" => |a| out(sp::stack_files(&arg(a, 0)?)),
        "h:surface-paint.layerFileOf" => |a| Ok(sp::layer_file_of(&arg(a, 0)?, arg(a, 1)?).map_or(Value::Undef, |f| f.js())),
        "h:surface-paint.writeStack" => |a| Ok(sp::write_stack(&arg(a, 0)?)),
        "h:surface-paint.readColors" => |a| {
            let mut notices: Vec<String> = arg(a, 1)?;
            let r = sp::read_colors(at(a, 0), &mut notices);
            a[1] = notices.js();
            Ok(object([("colors", r.colors.js())].into_iter().chain(r.kept.map(|k| ("kept", k)))))
        },
        "h:surface-paint.stackAt" => |a| out(sp::stack_at(&arg(a, 0)?, &arg(a, 1)?)),
        "h:surface-paint.stackOf" => |a| out(sp::stack_of(&arg(a, 0)?, &arg(a, 1)?)),
        "h:surface-paint.pixelsAt" => |a| out(sp::pixels_at(&arg(a, 0)?, &arg(a, 1)?)),
        "h:surface-paint.layerFileTaken" => |a| {
            let files = items(at(a, 1))?.iter().map(|f| if *f == Value::Undef { Ok(None) } else { Text::of(f).map(Some) }).collect::<Res<Vec<_>>>()?;
            out(sp::layer_file_taken(&arg(a, 0)?, &files))
        },
        "h:surface-paint.filesNamed" => |a| Ok(Value::Set(sp::files_named(&arg(a, 0)?).iter().map(Js::js).collect())),
        "h:surface-paint.newLayerFile" => |a| {
            let mut taken = texts(at(a, 0))?;
            let r = sp::new_layer_file(&mut taken, &arg(a, 1)?);
            a[0] = Value::Set(taken.iter().map(Js::js).collect());
            out(r)
        },
        "h:surface-paint.withStack" => |a| out(sp::with_stack(&arg(a, 0)?, &arg(a, 1)?, &arg(a, 2)?, arg_opt::<Rec<_>>(a, 3)?.as_ref())),
        "h:surface-paint.renameLayerFiles" => |a| out(sp::rename_layer_files(&arg(a, 0)?, &arg(a, 1)?)),
        "h:surface-uv.PIN_FT" => |_| out(uv::PIN_FT),
        "h:surface-uv.PIN_UV" => |_| out(uv::PIN_UV),
        "h:surface-uv.seamProblem" => |a| out(uv::seam_problem(at(a, 0))),
        "h:surface-uv.pinProblem" => |a| out(uv::pin_problem(at(a, 0))),
        "h:surface-uv.faceMarkProblem" => |a| out(uv::face_mark_problem(at(a, 0), arg(a, 1)?)),
        "h:surface-uv.faceCorners" => |a| out(uv::face_corners(one(&face(a, 0)?))),
        "h:surface-uv.cornersKey" => |a| out(uv::corners_key(&arg::<Vec<_>>(a, 0)?)),
        "h:surface-uv.markHolds" => |a| yes(uv::mark_holds(&arg::<Vec<_>>(a, 0)?, one(&face(a, 1)?))),
        "h:surface-uv.detailOf" => |a| {
            let s = DetailOfS { detail: option(a, 0, "detail", Vec::of)? };
            out(uv::detail_of(&s, arg(a, 1)?, arg_opt(a, 2)?, one(&face(a, 3)?)))
        },
        "h:surface-uv.ownsTexels" => |a| {
            let s = OwnsTexelsS { own_texels: option(a, 0, "ownTexels", Vec::of)? };
            yes(uv::owns_texels(&s, arg(a, 1)?, arg_opt(a, 2)?, one(&face(a, 3)?)))
        },
        "h:surface-uv.uvOn" => |a| out(uv::uv_on(&*vertex(a, 0)?, 0, arg(a, 1)?)),
        "h:surface-uv.pinHolds" => |a| yes(uv::pin_holds(&arg(a, 0)?, &*vertex(a, 1)?, 0)),
        "h:surface-uv.seamOn" => |a| {
            let s = obj(at(a, 0))?;
            yes(uv::seam_on(Segment { a: Js::of(field(s, "a"))?, b: Js::of(field(s, "b"))? }, &arg(a, 1)?, &arg(a, 2)?))
        },
        "h:surface-uv.meshFaces" => |a| Ok(uv::mesh_faces(&design(a, 0)?, arg(a, 1)?, arg_opt(a, 2)?, None).map_or(Value::Null, |m| mesh_value(&m))),
        "h:surface-uv.staleSurfaceUv" => |a| out(uv::stale_surface_uv(&design(a, 0)?, &companion(a, 1)?)?),
        "h:surface-uv.staleSurfaceUvParts" => |a| out(uv::stale_surface_uv_parts(&design(a, 0)?, &companion(a, 1)?)?),
        "h:surface-uv.staleOverlayParts" => |a| out(uv::stale_overlay_parts(&design(a, 0)?, &companion(a, 1)?)),
        "h:surface-uv.dropStaleSurfaceUv" => |a| made(uv::drop_stale_surface_uv(&companion(a, 0)?, &design(a, 1)?, &texts(at(a, 2))?)),
        "h:systems.isQuality" => |a| yes(sy::read_systems(&object([("quality", at(a, 0).clone())])).entry.is_some()),
        "h:systems.systemsEntryProblem" => |a| out(sy::read_systems(at(a, 0)).problem),
        "h:systems.readSystems" => |a| {
            let r = sy::read_systems(at(a, 0));
            Ok(object([("entry", r.entry.js())].into_iter().chain(r.problem.map(|p| ("problem", p.js())))))
        },
        "h:systems.writeSystems" => |a| out(sy::write_systems(&arg(a, 0)?)),
        "h:systems.applySetQuality" => |a| made(sy::apply_set_quality(&companion(a, 0)?, arg(a, 1)?)),
    );
}
