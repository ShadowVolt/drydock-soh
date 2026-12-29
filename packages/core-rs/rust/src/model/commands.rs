// SPDX-License-Identifier: MIT
//! The model layer's edits (model/commands.ts). Each is a function on the design, pure and all or nothing: every check runs
//! before a new design is made, and parts it doesn't touch are shared with the one before.

use crate::build::hull::faces::whole_groups;
use crate::api::plain::{self, CornerInput, FaceInput, PartInput, NO_BUILDINGS};
use crate::build::tiles_kept::scaled_tiles_kept;
use crate::companion::doors::copy_door_record;
use crate::companion::drawings::{drawing_of, moved_by, with_drawing};
use crate::companion::folding::copy_folding;
use crate::companion::links::MovedWhole;
use crate::companion::surface::{next_texture_id, surface_of};
use crate::companion::{empty_companion, Companion, SurfaceEntry, SurfaceTexture, TextureSource};
use crate::texture::slots::image_gone;
use crate::texture::surface_state::{has_image, placed_on, with_entry};
use crate::format::binary::{u32_at, QColor, QImage, QStr, Reader, Writer};
use crate::format::build::next_part_id;
use crate::format::clamp::{clamp_note_for, clamped_slot};
use crate::format::design::{Design, DesignHead, DesignType};
use crate::format::design_fields::{description_html, description_text, design_name, is_html_document, landing_number, orbit_number, streamlining_number, structure_number};
use crate::format::errors::SohError;
use crate::build::fresh_look::{is_plain, PLAIN};
use crate::format::geometry::{decode_face_attr, encode_face_attr, read_face_list, read_quad, write_face_list, write_quad, FaceAttr, FaceListMode, ATTR_LEN, EDGE_SIZE, TRAILER_LEN};
use crate::format::header::{shown_slot, upgrade_header, with_header, Header, Slot, Stored, IMAGE_LIMIT_WHY, IMAGE_WRITE_LIMIT_PX, LIBRARY_TEXTURE_COUNT, PALETTE_SIZE};
use crate::format::part_types::OLD_PLAN;
use crate::format::parts::{
    part_family, part_kind_of, part_room, part_type_name, read_part, station_layout, write_part, write_part_header, Family, Part, PartBody, PartHeader, PartId, PartKind, PartList, StateBody, StateId, StateMesh, BIT_HIDE, BIT_LOCK,
    PART_WRITE_VERSION,
};
use crate::format::props::{decode_props, read_bd_tail, read_sc_tail, with_props, Bay, DesignProps, ScModules, MAX_BD_VERSION, MAX_SC_VERSION};
use crate::format::units::FEET_PER_METER;
use crate::format::view;
use crate::given::{FacesOrAll, StateOrAll};
use crate::interior::cuts::{has_holes, moved_with_holes, whole_of};
use crate::interior::dim_fixes::plain_part;
use crate::interior::mirrored::walls_laid_again;
use crate::js::jsnum::{fround, js_round, to_js_string, to_locale_en_us, to_radix_string};
use crate::js::json::Map;
use crate::js::map::JsMap;
use crate::mesh::{Columns, Groups, Mesh, MeshBuilder, Uvs};
use crate::model::args::{field, in_front, is_int, js_text, quoted, read_field, units_of, FromValue};
use crate::model::body_common::{body_version, describe_part};
use crate::model::build::{door_of_faces, door_options, gear_of_faces, make_door, make_door_in_group, make_landing_gear, DoorOptions, MakeLandingGearOpts};
use crate::model::change::{ChangeEvent, PartIds};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::hull_motion::{HullMotion, MadeFrom};
use crate::companion::references::follow_references;
use crate::model::symmetry_follow::follow_parts;
use crate::model::mat4::{determinant3, identity, Mat4, Vec3};
use crate::model::old_plan::{plan_carried, plan_stays, plans_only_shift};
use crate::model::op_table::Makers;
use crate::model::settings::{part_refs, read_settings, refs_readable, setting_error, setting_values_by_name, write_settings, SettingKind, SettingValue};
use crate::model::state_parts::{decode_state_meshes, with_state_meshes};
use crate::model::transform::{can_transform, clear_silhouette, path_end_offsets, point_of, put_point, transform_part};
use crate::rev::Rev;
use crate::vec3::{dot, length_hypot, same_bytes, sub, unit_div_over};
use crate::wire::Value;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};

pub fn register(makers: &mut Makers) {
    makers.add("transformParts", |a, _| Ok(Arc::new(TransformParts { ids: a.ids(0)?, m: a.matrix(1)? })));
    makers.add("addPart", |a, _| Ok(Arc::new(AddPart { part: a.part(0)? })));
    makers.add("deletePart", |a, _| Ok(Arc::new(DeletePart { id: a.id(0)? })));
    makers.add("setPartSettings", |a, _| Ok(Arc::new(SetPartSettings { id: a.id(0)?, values: a.object(1)? })));
    makers.add("setPartGroup", |a, _| {
        let group = match a.value(1)? {
            None | Some(Value::Null) | Some(Value::Undef) => None,
            Some(v) => Some(units_of(&v).ok_or_else(|| SohError::new("setPartGroup: group must be text or null"))?.into()),
        };
        Ok(Arc::new(SetPartGroup { id: a.id(0)?, group }))
    });
    makers.add("setPartState", |a, _| Ok(Arc::new(SetPartState { id: a.id(0)?, state: a.number(1)? })));
    makers.add("setPartFlags", |a, _| Ok(Arc::new(SetPartFlags { ids: a.ids(0)?, flags: a.object(1)? })));
    makers.add("setPathEnds", |a, _| Ok(Arc::new(SetPathEnds { id: a.id(0)?, ends: a.value(1)?.unwrap_or(Value::Undef) })));
    makers.add("duplicatePart", |a, _| Ok(Arc::new(DuplicatePart { id: a.id(0)?, m: a.optional_matrix(1)? })));
    makers.add("makeDoorFromPart", |a, _| Ok(Arc::new(MakeDoorFromPart { id: a.id(0)?, opts: a.value(1)? })));
    makers.add("addDoor", |a, _| Ok(Arc::new(AddDoor { faces: a.faces(0)?, opts: a.value(1)? })));
    makers.add("addLandingGear", |a, _| Ok(Arc::new(AddLandingGear { faces: a.faces(0)?, opts: a.value(1)? })));
    makers.add("setFaceAttributes", |a, _| Ok(Arc::new(SetFaceAttributes { id: a.id(0)?, faces: a.typed(1, "faces")?, patch: a.object(2)?, opts: a.object(3)? })));
    makers.add("replaceGeometry", |a, _| Ok(Arc::new(ReplaceGeometry { id: a.id(0)?, faces: a.faces(1)?, opts: a.typed_or_default(2, "opts")? })));
    makers.add("setDesignProperties", |a, _| Ok(Arc::new(SetDesignProperties { patch: Value::Obj(a.object(0)?) })));
    makers.add("setPaletteSlot", |a, _| Ok(Arc::new(SetPaletteSlot { index: a.number(0)?, slot: a.object(1)? })));
    makers.add("transformDesign", |a, _| Ok(Arc::new(TransformDesign { m: a.matrix(0)? })));
}

/// The part the game holds under an id, or the refusal that there is none.
pub fn find_part(d: &Design, id: PartId) -> Result<&Arc<Part>, SohError> {
    d.parts.held(id).ok_or_else(|| SohError::new(format!("there is no part {id} in this design")))
}

impl Design {
    /// This design with another part list: a new design, with a number of its own.
    pub fn with_parts(&self, parts: PartList) -> Arc<Design> {
        Arc::new(Design { rev: Rev::mint(), head: self.head.clone(), parts, memo: OnceLock::new() })
    }
}

/// The design with these parts in place of the ones the game holds under the same ids, wherever those are. An earlier part
/// of a repeated id, which the game never sees, is left as it is.
pub fn replace_parts(d: &Design, next: &[Arc<Part>]) -> Arc<Design> {
    let mut at: Vec<(u32, Arc<Part>)> = vec![];
    for p in next {
        let Some(place) = d.parts.place_of(p.id) else { continue };
        at.push((place, p.clone()));
    }
    if d.parts.ids() != d.parts.len() {
        // The held part itself can be in the list twice.
        for (i, p) in d.parts.iter().enumerate() {
            if let Some(n) = next.iter().find(|n| n.id == p.id) {
                if d.parts.place_of(p.id) != Some(i as u32) && d.parts.held(p.id).is_some_and(|h| h.rev == p.rev) {
                    at.push((i as u32, n.clone()));
                }
            }
        }
    }
    at.sort_unstable_by_key(|x| x.0);
    d.with_parts(d.parts.with_replaced(&at))
}

/// Refuses a matrix an edit can't move parts by: a bottom row that isn't 0, 0, 0, 1, and one that flattens or overflows.
/// Its sixteen numbers are finite already: the argument's check saw to it.
pub fn check_matrix(m: &Mat4) -> Result<(), SohError> {
    if !m.iter().all(|x| x.is_finite()) {
        return Err(SohError::new("a transform must be 16 finite numbers (a 4x4 matrix, row by row)"));
    }
    if m[12..] != [0.0, 0.0, 0.0, 1.0] {
        return Err(SohError::new("a transform must have a bottom row of 0, 0, 0, 1"));
    }
    let det = determinant3(m);
    if det == 0.0 {
        return Err(SohError::new("this transform flattens parts to nothing (its determinant is 0)"));
    }
    if !det.is_finite() {
        return Err(SohError::new("this transform's scale is too large (its determinant overflows a double)"));
    }
    Ok(())
}

/// Exactly the identity matrix, which moves nothing.
pub fn is_identity(m: &Mat4) -> bool {
    *m == identity()
}

/// Ids, each once, in the order given.
fn unique(ids: &[PartId]) -> Vec<PartId> {
    let mut seen = HashSet::new();
    ids.iter().copied().filter(|id| seen.insert(*id)).collect()
}

/// These parts moved by `m`, and which they are. The design itself when there are none or `m` moves nothing.
pub fn transform_parts(d: &Arc<Design>, ids: &[PartId], m: &Mat4) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    check_matrix(m)?;
    let ids = unique(ids);
    let parts = ids.iter().map(|id| find_part(d, *id)).collect::<Result<Vec<_>, _>>()?;
    let stuck: Vec<String> = parts.iter().filter(|p| !can_transform(p)).map(|p| describe_part(p)).collect();
    if !stuck.is_empty() {
        return Err(SohError::new(format!("nothing was moved: {} can't be moved yet", stuck.join(", "))));
    }
    if parts.is_empty() || is_identity(m) {
        return Ok((d.clone(), ChangeEvent::nothing()));
    }
    plans_only_shift(parts.iter().copied(), m)?;
    let mut told = ChangeEvent::parts(vec![], vec![], vec![]);
    // An Old Plan's ship goes along only with the rest of the ship.
    let mut whole = false;
    if parts.iter().any(|p| p.ty == OLD_PLAN) {
        let moved: HashSet<PartId> = ids.iter().copied().collect();
        whole = d.parts.iter().all(|p| moved.contains(&p.id));
        if !whole {
            told.warnings = parts.iter().filter(|p| p.ty == OLD_PLAN).map(|p| plan_stays(p)).collect();
            told.notes = told.warnings.iter().map(|w| w.note.clone()).collect();
        }
    }
    let one = |p: &Arc<Part>| transform_part(p, m).and_then(|q| if whole { plan_carried(q, m) } else { Ok(q) }).map(Arc::new);
    let next = parts.iter().map(|p| one(p)).collect::<Result<Vec<_>, _>>()?;
    told.ids = Some(PartIds { changed: ids, ..PartIds::default() });
    Ok((replace_parts(d, &next), told))
}

/// Every part moved by `m`, an earlier part of a repeated id too, so none is left behind. An edit asks `plans_only_shift` first: here an Old
/// Plan's old ship goes along with a move alone, as ramps are worked out on a copy that is turned or scaled and then dropped.
pub fn transform_design(d: &Arc<Design>, m: &Mat4) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    check_matrix(m)?;
    if let Some(p) = d.parts.iter().find(|p| !can_transform(p)) {
        return Err(SohError::new(format!("nothing was moved: {} can't be moved yet", describe_part(p))));
    }
    if d.parts.is_empty() || is_identity(m) {
        return Ok((d.clone(), ChangeEvent::nothing()));
    }
    let shift = plans_only_shift(d.parts.iter(), m).is_ok();
    let one = |p: &Arc<Part>| transform_part(p, m).and_then(|q| if shift { plan_carried(q, m) } else { Ok(q) }).map(Arc::new);
    let parts = d.parts.iter().map(one).collect::<Result<Vec<_>, _>>()?;
    let ids: Vec<PartId> = d.parts.iter().map(|p| p.id).collect();
    Ok((d.with_parts(d.parts.after(parts.into())), ChangeEvent::parts(vec![], vec![], unique(&ids))))
}

/// Moves, turns, scales or mirrors parts. Their live symmetry, their places among linked copies and the rest the companion
/// keeps of them follow.
struct TransformParts {
    ids: Vec<PartId>,
    m: Mat4,
}

impl Op for TransformParts {
    fn label(&self) -> String {
        match &self.ids[..] {
            [id] => format!("Transform part {id}"),
            ids => format!("Transform {} parts", ids.len()),
        }
    }

    fn moves_whole(&self) -> MovedWhole {
        MovedWhole::These(self.ids.iter().copied().collect())
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        // Rooms Drydock keeps track of: when it moves some whole, what is joined to them follows in the same step. So do a window and its hole.
        if (before.companion().rooms.as_ref().is_some_and(|e| !e.rooms.is_empty()) || crate::interior::canopy::any_canopies(before)) && !is_identity(&self.m) {
            check_matrix(&self.m)?;
            if let Some(made) = moved_with_holes(before, &unique(&self.ids), &self.m)? {
                return Ok(made.with_design(|d| scaled_tiles_kept(before.design(), before.companion(), d, &self.ids, &self.m)));
            }
        }
        let (design, mut told) = transform_parts(before.design(), &self.ids, &self.m)?;
        let design = scaled_tiles_kept(before.design(), before.companion(), &design, &self.ids, &self.m);
        let motions = told.ids.iter().flat_map(|ids| &ids.changed).map(|part| HullMotion::Rigid { part: *part, m: self.m }).collect();
        let prim_notes = primitive_transform_notes(before.companion(), &self.ids, &self.m);
        told.notes.extend(prim_notes);
        let before_c = before.companion().clone();
        Ok(Made::new(design, told).moving(motions).recording(move |c, _| {
            let after = follow_parts(&c, &self.ids, &self.m)?;
            apply_primitive_transforms(after, &before_c, &self.ids, &self.m)
        }))
    }
}

/// Checks transformed parts that carry a `BodyDrawing.primitive` and collects any non-blocking notes
/// when a non-uniform scale or mirror drops the parametric recipe.
fn primitive_transform_notes(before: &Companion, ids: &[PartId], m: &Mat4) -> Vec<String> {
    let mut notes = Vec::new();
    let _ = transform_primitives_inner(before, ids, m, &mut notes);
    notes
}

/// Applies scale/mirror decomposition to `BodyDrawing.primitive` entries in `after` (using `before`
/// to identify flipped local axes and pre-transform column lengths).
fn apply_primitive_transforms(after: Arc<Companion>, before: &Companion, ids: &[PartId], m: &Mat4) -> Result<Arc<Companion>, SohError> {
    let mut notes = Vec::new();
    let updates = transform_primitives_inner(before, ids, m, &mut notes);
    let mut out = after;
    for (id, body) in updates {
        out = with_drawing(&out, id, Some(crate::companion::drawings::Drawing::Body(body)))?;
    }
    Ok(out)
}

fn transform_primitives_inner(
    before: &Companion,
    ids: &[PartId],
    m: &Mat4,
    notes: &mut Vec<String>,
) -> Vec<(PartId, crate::companion::body::BodyDrawing)> {
    use crate::build::shapes::WedgeSlope;
    use crate::companion::body::{BodyDrawing, PrimitiveKind};
    use crate::companion::drawings::Drawing;
    use crate::model::mat4::{multiply, scaling};
    use crate::vec3::{length, unit_recip_or_zero as unit};

    if determinant3(m) > 0.0 && no_scale(m) {
        return Vec::new();
    }
    let Some(drawings) = &before.drawings else { return Vec::new() };
    let mut updates = Vec::new();
    let col = |mat: &Mat4, j: usize| -> Vec3 { [mat[j], mat[4 + j], mat[8 + j]] };
    let set_col = |mat: &mut Mat4, j: usize, v: Vec3| {
        mat[j] = v[0];
        mat[4 + j] = v[1];
        mat[8 + j] = v[2];
    };
    let eq = |a: f64, b: f64| (a - b).abs() <= 1e-5 * a.max(b).max(1.0);

    for id in unique(ids) {
        let Some(entry) = drawings.parts.get(&id) else { continue };
        let Drawing::Body(old_b) = &**entry else { continue };
        let Some(mut prim) = old_b.primitive.clone() else { continue };

        let old_f = old_b.frame;
        let mut new_f = multiply(m, &old_f);
        let oc = [col(&old_f, 0), col(&old_f, 1), col(&old_f, 2)];
        let mut nc = [col(&new_f, 0), col(&new_f, 1), col(&new_f, 2)];
        let old_len = oc.map(|v| length(&v));
        let new_len = nc.map(|v| length(&v));
        if old_len.iter().chain(&new_len).any(|l| *l <= 1e-12) {
            continue;
        }
        let sheared = (0..3).any(|i| {
            let j = (i + 1) % 3;
            dot(&nc[i], &nc[j]).abs() > 1e-6 * new_len[i] * new_len[j]
        });
        if sheared {
            notes.push(format!("part {id}: non-uniform scale sheared this {}, so it is no longer a parametric primitive", prim.kind.name()));
            updates.push((id, BodyDrawing { frame: new_f, primitive: None, ..old_b.clone() }));
            continue;
        }
        let mut flipped_vertical_wedge = false;
        if determinant3(&new_f) < 0.0 {
            let k = (0..3)
                .min_by(|&a, &b| dot(&unit(&oc[a]), &unit(&nc[a])).total_cmp(&dot(&unit(&oc[b]), &unit(&nc[b]))))
                .unwrap_or(0);
            if prim.kind == PrimitiveKind::Wedge {
                if k == 2 {
                    flipped_vertical_wedge = true;
                } else {
                    nc[k] = [-nc[k][0], -nc[k][1], -nc[k][2]];
                    set_col(&mut new_f, k, nc[k]);
                    let slope_axis = match prim.slope {
                        Some(WedgeSlope::PosX | WedgeSlope::NegX) => 0,
                        _ => 1,
                    };
                    if k == slope_axis {
                        prim.slope = prim.slope.map(|s| match s {
                            WedgeSlope::PosX => WedgeSlope::NegX,
                            WedgeSlope::NegX => WedgeSlope::PosX,
                            WedgeSlope::PosY => WedgeSlope::NegY,
                            WedgeSlope::NegY => WedgeSlope::PosY,
                        });
                    }
                }
            } else if !old_b.steps.is_empty() {
                nc[0] = [-nc[0][0], -nc[0][1], -nc[0][2]];
                set_col(&mut new_f, 0, nc[0]);
                notes.push(format!("part {id}: mirroring a primitive with cuts turns it into a freeform body so its cuts stay aligned"));
                updates.push((id, BodyDrawing { frame: new_f, primitive: None, ..old_b.clone() }));
                continue;
            } else {
                nc[0] = [-nc[0][0], -nc[0][1], -nc[0][2]];
                set_col(&mut new_f, 0, nc[0]);
            }
        }
        if flipped_vertical_wedge {
            notes.push(format!("part {id}: vertical mirror flipped this wedge upside down, so it is no longer a parametric primitive"));
            updates.push((id, BodyDrawing { frame: new_f, primitive: None, ..old_b.clone() }));
            continue;
        }
        let s = [new_len[0] / old_len[0], new_len[1] / old_len[1], new_len[2] / old_len[2]];
        let exact = match prim.kind {
            PrimitiveKind::Box | PrimitiveKind::Wedge => {
                if let Some(sz) = prim.size_ft {
                    prim.size_ft = Some([sz[0] * s[0], sz[1] * s[1], sz[2] * s[2]]);
                    true
                } else {
                    false
                }
            }
            PrimitiveKind::Cylinder | PrimitiveKind::Cone => {
                if eq(s[0], s[1]) {
                    prim.radius_ft = prim.radius_ft.map(|r| r * s[0]);
                    prim.height_ft = prim.height_ft.map(|h| h * s[2]);
                    true
                } else {
                    false
                }
            }
            PrimitiveKind::Capsule => {
                if eq(s[0], s[1]) && eq(s[0], s[2]) {
                    prim.radius_ft = prim.radius_ft.map(|r| r * s[0]);
                    prim.height_ft = prim.height_ft.map(|h| h * s[0]);
                    true
                } else {
                    false
                }
            }
            PrimitiveKind::Sphere => {
                if eq(s[0], s[1]) && eq(s[0], s[2]) {
                    prim.radius_ft = prim.radius_ft.map(|r| r * s[0]);
                    true
                } else {
                    false
                }
            }
            PrimitiveKind::Torus => {
                if eq(s[0], s[1]) && eq(s[0], s[2]) {
                    prim.ring_radius_ft = prim.ring_radius_ft.map(|r| r * s[0]);
                    prim.tube_radius_ft = prim.tube_radius_ft.map(|r| r * s[0]);
                    true
                } else {
                    false
                }
            }
        };
        if !exact {
            notes.push(format!("part {id}: non-uniform scale changed this {}'s proportions, so it is no longer a parametric primitive", prim.kind.name()));
            updates.push((id, BodyDrawing { frame: new_f, primitive: None, ..old_b.clone() }));
            continue;
        }
        let mut next_b = old_b.clone();
        if s.iter().any(|&x| (x - 1.0).abs() > 1e-9) {
            for j in 0..3 {
                set_col(&mut new_f, j, unit(&nc[j]));
            }
            next_b.points.iter_mut().for_each(|p| p.at = [p.at[0] * s[0], p.at[1] * s[1], p.at[2] * s[2]]);
            next_b.lines.iter_mut().for_each(|l| l.handles = l.handles.map(|h| h.map(|v| [v[0] * s[0], v[1] * s[1], v[2] * s[2]])));
            next_b.areas.iter_mut().for_each(|a| a.inner = a.inner.map(|i| i.map(|v| [v[0] * s[0], v[1] * s[1], v[2] * s[2]])));
            let sm = scaling(&s);
            for step in &mut next_b.steps {
                if let Some(cutter) = &step.cutter {
                    let mut c = (**cutter).clone();
                    c.frame = multiply(&sm, &c.frame);
                    step.cutter = Some(Arc::new(c));
                }
            }
        }
        next_b.frame = new_f;
        next_b.primitive = Some(prim);
        updates.push((id, next_b));
    }
    updates
}

/// Whether a matrix turns or mirrors with no scale: its rows unit length and square to each other.
pub fn no_scale(m: &Mat4) -> bool {
    let row = |i: usize| -> Vec3 { [m[4 * i], m[4 * i + 1], m[4 * i + 2]] };
    (0..3).all(|i| (0..3).all(|j| (crate::vec3::dot(&row(i), &row(j)) - if i == j { 1.0 } else { 0.0 }).abs() <= 1e-9))
}

/// Moves, turns, scales or mirrors every part of the design, in one undoable step. The live symmetry planes and the
/// reference pictures move with them. The camera views the design stores are kept as they are, so after a move they may no
/// longer frame the ship, and so are the volumes in its properties.
struct TransformDesign {
    m: Mat4,
}

impl Op for TransformDesign {
    fn label(&self) -> String {
        "Transform the whole design".to_owned()
    }

    fn moves_whole(&self) -> MovedWhole {
        MovedWhole::All
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        plans_only_shift(before.design().parts.iter(), &self.m)?;
        let (design, told) = transform_design(before.design(), &self.m)?;
        // A move with no scale carries every overlay with its hull: nothing to put back.
        let motions = if no_scale(&self.m) { vec![] } else { motions_by_place(before.design(), &design, determinant3(&self.m) < 0.0) };
        let ids: Vec<PartId> = design.parts.iter().map(|p| p.id).collect();
        let laid = walls_laid_again(before, &design, &ids, &self.m)?;
        let design = laid.as_ref().map_or(design, |l| l.design.clone());
        Ok(Made::new(design, told).moving(motions).recording(move |c, _| {
            let c = follow_references(&follow_parts(&c, &ids, &self.m)?, &self.m)?;
            Ok(laid.map_or_else(|| c.clone(), |l| l.record(&c)))
        }))
    }
}

// ------------------------------------------------------------------ what a caller gives

/// The most parts a design holds: the game's AvailablePartId gives no id once a design holds 0xfffe (65,534) parts, and it
/// never gives 0 or 0xffff, "used a lot by the old designs as an invalid id" (OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.cpp:852-872).
pub const fn max_parts() -> f64 {
    65534.0
}

/// The highest part id the game gives a new part (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:866-868
/// skips 0xffff).
pub const fn max_new_part_id() -> f64 {
    65534.0
}

/// Where a station's operator is put (setOperatorPlace): a new place, a direction to face or 'screen', or both.
#[derive(Clone, Default)]
pub struct OperatorPlace {
    pub at: Option<Vec3>,
    pub facing: Option<OperatorPlaceFacing>,
}

#[derive(Clone)]
pub enum OperatorPlaceFacing {
    Point(Vec3),
    Screen,
}

/// Which of the game's designer flags setPartFlags sets: hidden, locked, or both, each true to set and false to clear.
#[derive(Clone, Default)]
pub struct PartFlags {
    pub hidden: Option<bool>,
    pub locked: Option<bool>,
}

#[derive(Clone, Default)]
pub struct AddLandingGearOpts {
    pub group: Option<String>,
}

/// A patch of a face's attributes, checked: None leaves one as it is, `Some(None)` clears it.
#[derive(Clone, Default)]
pub struct AttrPatch {
    pub color_theme: Option<Option<u8>>,
    pub tex_index: Option<Option<u8>>,
    pub opacity: Option<Option<f32>>,
    pub paint: Option<Option<QColor>>,
    pub reflectivity: Option<Option<f32>>,
    pub self_illumination: Option<Option<f32>>,
    pub shine: Option<Option<f32>>,
    pub surface_effect: Option<Option<u8>>,
}

impl AttrPatch {
    /// Whether it neither sets nor clears anything.
    pub fn is_empty(&self) -> bool {
        let bytes = [self.color_theme, self.tex_index, self.surface_effect].iter().all(Option::is_none);
        bytes && self.paint.is_none() && [self.opacity, self.reflectivity, self.self_illumination, self.shine].iter().all(Option::is_none)
    }
}

/// A face named by its part, its state (for a door, landing gear, lift or turret) and its number in that state's mesh.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct FaceRef {
    pub part: PartId,
    pub state: Option<StateId>,
    pub face: u32,
}

#[derive(Clone, Default)]
pub struct SetFaceAttributesOpts {
    pub state: Option<StateOrAll>,
}

#[derive(Clone, Default)]
pub struct ReplaceGeometryOpts {
    pub state: Option<StateId>,
}

/// One mesh's new faces: part `part`'s own, or those of its state `state` (a door, landing gear, lift or turret).
#[derive(Clone)]
pub struct MeshFaces {
    pub part: PartId,
    pub state: Option<StateId>,
    pub faces: Arc<Mesh>,
}

#[derive(Clone)]
pub struct WriteMeshFacesResult {
    pub design: Arc<Design>,
    pub change: ChangeEvent,
}

/// A change of the design's own properties: the fields a caller names, or all of them as another edit worked them out.
#[derive(Clone)]
pub enum PropsChange {
    Fields(Map),
    Whole(Box<DesignProps>),
}

#[derive(Clone, Default)]
pub struct SetDesignPropertiesPatch {
    pub name: Option<Option<QStr>>,
    pub description: Option<Option<QStr>>,
    pub structure: Option<Value>,
    pub streamlining: Option<Value>,
    pub landing_orientation: Option<Value>,
    pub orbit_orientation: Option<Value>,
    pub props: Option<PropsChange>,
}

const NO_STATES: &str = "it has no states (only doors, landing gear, lifts and turrets do)";

/// The name of a part type given as any number.
fn type_name(ty: f64) -> &'static str {
    if ty.fract() == 0.0 && (0.0..=255.0).contains(&ty) { part_type_name(ty as u8) } else { "?" }
}

/// Whether every number of a corner is finite.
fn finite_corner(c: &CornerInput) -> bool {
    c.pos.iter().chain(&c.uv).chain(&c.nrm).all(|x| x.is_finite())
}

/// Writes a face a caller gave as the file has it, refusing one it can't hold (format/geometry.ts writeFace).
fn write_input(w: &mut Writer, f: &FaceInput) -> Result<(), SohError> {
    let block = |w: &mut Writer, b: &[u8]| if b.is_empty() { w.u8(0) } else { w.raw(b) };
    block(w, &f.attr);
    let tris = match f.kind {
        3 => {
            w.u32(f.edges.len() as u32);
            f.edges.iter().for_each(|e| w.raw(e));
            w.u32(f.tris.len() as u32);
            &f.tris[..]
        }
        k => f.tris.get(..k as usize).ok_or_else(|| SohError::new("triangle must have 3 vertices, got 0"))?,
    };
    for v in tris.iter().flatten() {
        w.point(&v.pos);
        v.uv.iter().for_each(|x| w.f32(*x as f32));
        w.point(&v.nrm);
        block(w, &v.trailer);
    }
    Ok(())
}

/// A face list a caller gave, written; refused as writeFaceList refuses it.
fn write_inputs(w: &mut Writer, faces: &[FaceInput], quad: bool) -> Result<(), SohError> {
    for f in faces.iter().filter(|f| f.kind == 3) {
        if let Some((i, e)) = f.edges.iter().enumerate().find(|(_, e)| e.len() != EDGE_SIZE) {
            return Err(SohError::new(format!("polygon edge {i} is {} bytes, expected {EDGE_SIZE}", e.len())));
        }
    }
    if !quad {
        w.u32(faces.len() as u32);
    }
    for f in faces {
        if !quad {
            w.u8(f.kind);
        }
        write_input(w, f)?;
    }
    Ok(())
}

/// The mesh of faces a caller gave, which have passed `write_inputs`: triangles past a triangle's one and a quad's two are
/// dropped, and so is an edge of theirs that no file could hold.
pub(crate) fn input_mesh(faces: &[FaceInput]) -> Arc<Mesh> {
    let tris = |f: &FaceInput| if f.kind == 3 { f.tris.len() } else { f.kind as usize };
    let mut b = MeshBuilder::new(faces.iter().map(tris).sum(), faces.len());
    for f in faces {
        for v in f.tris[..tris(f)].iter().flatten() {
            b.corner(v.pos, v.nrm, v.uv, &v.trailer);
        }
        let edges: Vec<[u8; EDGE_SIZE]> = f.edges.iter().filter_map(|e| e[..].try_into().ok()).collect();
        b.face(f.kind, &f.attr, &edges, f.hint);
    }
    let mut c = b.columns();
    c.groups = Groups::by_name(faces.iter().map(|f| f.group));
    c.finish(None)
}

const FACES_LEFT_OVER: &str = "the faces do not form complete geometry (check attribute and vertex trailers)";

fn whole_faces(bytes: &[u8], quad: bool) -> Result<(), SohError> {
    let mut r = Reader::new(bytes);
    if quad { read_quad(&mut r)? } else { read_face_list(&mut r)? };
    if r.pos == bytes.len() { Ok(()) } else { Err(SohError::new(FACES_LEFT_OVER)) }
}

/// The mesh of faces a caller gave, checked to load again as they are. `finite` refuses a number that isn't finite and a
/// triangle or a quad without exactly its own triangles, as replaceGeometry does.
pub fn mesh_of_faces(faces: &[FaceInput], quad: bool, finite: bool) -> Result<Arc<Mesh>, SohError> {
    if finite {
        for (i, f) in faces.iter().enumerate() {
            if !f.tris.iter().flatten().all(finite_corner) {
                return Err(SohError::new(format!("face {i} has a vertex with a coordinate that is not a finite number")));
            }
            check_count(i, f.kind, f.tris.len())?;
        }
    }
    let mut w = Writer::new();
    write_inputs(&mut w, faces, quad)?;
    whole_faces(&w.buf, quad)?;
    Ok(input_mesh(faces))
}

fn check_count(i: usize, kind: u8, tris: usize) -> Result<(), SohError> {
    match kind {
        1 if tris != 1 => Err(SohError::new(format!("face {i} is a triangle and needs exactly 1 triangle"))),
        2 if tris != 2 => Err(SohError::new(format!("face {i} is a quad and needs exactly 2 triangles"))),
        _ => Ok(()),
    }
}

/// The first face with a number that isn't finite.
pub(crate) fn not_finite_face(m: &Mesh) -> Option<u32> {
    let fine = |c: &[f64]| c.iter().all(|x| x.is_finite());
    let uvs = match &m.uv {
        Uvs::F32(c) => c.view().iter().all(|c| c.iter().all(|x| x.is_finite())),
        Uvs::F64(c) => c.view().iter().all(|c| fine(c)),
    };
    if uvs && m.shape.pos.view().iter().chain(m.nrm.view().iter()).all(|c| fine(c)) {
        return None;
    }
    (0..m.faces()).find(|&f| m.corners(f).any(|c| !fine(m.shape.pos.view().at(c)) || !fine(m.nrm.view().at(c)) || !fine(&m.uv.at(c))))
}

/// Whether each attribute block and trailer is as long as its has-what byte says, so a mesh reads back as it is written.
fn blocks_fit(m: &Mesh) -> bool {
    let fits = |b: &[u8], len: &[u8; 256]| b.is_empty() || b.len() == len[b[0] as usize] as usize;
    (0..m.attrs.blocks()).all(|b| fits(m.attrs.block(b), &ATTR_LEN)) && m.trail.as_ref().is_none_or(|t| (0..m.corners_len() as u32).all(|c| fits(t.of(c), &TRAILER_LEN)))
}

/// Refuses a mesh that would not load again, or that has a number that isn't finite.
fn check_mesh(m: &Mesh, quad: bool) -> Result<(), SohError> {
    if let Some(i) = not_finite_face(m) {
        return Err(SohError::new(format!("face {i} has a vertex with a coordinate that is not a finite number")));
    }
    if blocks_fit(m) {
        return Ok(());
    }
    let mut w = Writer::new();
    if quad { write_quad(&mut w, m) } else { write_face_list(&mut w, m, FaceListMode::Old)? }
    whole_faces(&w.buf, quad)
}

// ------------------------------------------------------------------ parts

/// The parts the game holds, in the file's order.
pub(crate) fn held_parts(d: &Design) -> impl Iterator<Item = &Arc<Part>> {
    let twice = d.parts.ids() != d.parts.len();
    d.parts.iter().enumerate().filter(move |(i, p)| !twice || d.parts.place_of(p.id) == Some(*i as u32)).map(|(_, p)| p)
}

/// The parts with faces that `after` changed or lost, ascending.
fn changed_with_faces(before: &Design, after: &Design) -> Vec<PartId> {
    let same = |p: &Arc<Part>| after.parts.held(p.id).is_some_and(|a| a.rev == p.rev);
    let mut out: Vec<PartId> = held_parts(before).filter(|p| p.kind() != PartKind::Path && !same(p)).map(|p| p.id).collect();
    out.sort_unstable();
    out
}

/// An edit's motions: those it knows itself, and the surface read again for every other part with faces that it changed or
/// removed (api/index.ts motionsOf).
pub fn motions_with_reseats(before: &Design, after: &Design, own: Vec<HullMotion>) -> Vec<HullMotion> {
    let mut out = own;
    let known: HashSet<PartId> = out.iter().map(HullMotion::part).collect();
    out.extend(changed_with_faces(before, after).into_iter().filter(|id| !known.contains(id)).map(|part| HullMotion::Reseat { part, points: None }));
    out
}

/// The motions of an edit that keeps each part's faces in their order: each corner by its place, and the surface read again
/// for a part with states. `reversed`: each triangle of a face list was turned round.
pub fn motions_by_place(before: &Design, after: &Design, reversed: bool) -> Vec<HullMotion> {
    let by_place = |id: PartId| {
        let kind = |d: &Design| d.parts.held(id).map(|p| p.kind());
        match (kind(before), kind(after)) {
            (Some(a @ (PartKind::List | PartKind::Quad)), Some(b @ (PartKind::List | PartKind::Quad))) => HullMotion::ByPlace { part: id, reversed: reversed && a == PartKind::List && b == PartKind::List },
            _ => HullMotion::Reseat { part: id, points: None },
        }
    };
    changed_with_faces(before, after).into_iter().map(by_place).collect()
}

/// Reads back what a part writes, so one that would not load again is refused.
fn check_reads_back(bytes: &[u8], id: PartId, ty: u8) -> Result<Part, SohError> {
    let mut r = Reader::new(bytes);
    let p = read_part(&mut r, id, ty)?;
    if r.pos == bytes.len() { Ok(p) } else { Err(SohError::new("its bytes do not form a complete part")) }
}

/// Writes and reads a part back, so one that would not load again is refused.
pub fn check_part_round_trip(p: &Arc<Part>) -> Result<(), SohError> {
    let mut w = Writer::with_capacity(part_room(p));
    write_part(&mut w, p)?;
    check_reads_back(&w.buf, p.id, p.ty).map(|_| ())
}

/// The design with a part after the others.
fn with_part(d: &Design, p: Arc<Part>) -> Arc<Design> {
    d.with_parts(d.parts.after(d.parts.iter().cloned().chain([p]).collect()))
}

/// What addPart asks of a new part before its bytes: the numbers a caller may have given, and the word for its kind.
fn check_new_part(d: &Design, what: &str, id: PartId, ty: f64, kind: &str) -> Result<(), SohError> {
    let no = |why: String| Err(SohError::new(format!("{what}: {why}")));
    if id.0 == 0 {
        return no("part ids run from 1 to 65535".to_owned());
    }
    if d.parts.held(id).is_some() {
        return no(format!("id {id} is already in use"));
    }
    let known = if ty.fract() == 0.0 && (0.0..=255.0).contains(&ty) { part_kind_of(ty as u8) } else { None };
    let Some(want) = known else { return no(format!("part type {} is not known", to_js_string(ty))) };
    if kind != want.name() {
        return no(format!("a {} part is a '{}' part, not '{kind}'", type_name(ty), want.name()));
    }
    if d.parts.len() >= 0xffff {
        return no("the design already has the most parts it can hold".to_owned());
    }
    Ok(())
}

/// The part a caller gave, checked against the design it is added to.
fn part_of_input(d: &Design, p: &PartInput) -> Result<Arc<Part>, SohError> {
    let what = format!("can't add part {} ({}, type {})", p.id, type_name(p.ty), to_js_string(p.ty));
    let h = &p.header;
    // What a caller builds has today's fields. A copy of a part that is there already is `add_part`'s.
    if p.read_version.is_some() {
        return Err(SohError::new(format!("{what}: it was read from a file; only newly built parts can be added")));
    }
    if h.version != f64::from(PART_WRITE_VERSION) {
        return Err(SohError::new(format!("{what}: new parts are written at part version 0x{PART_WRITE_VERSION:x}, not 0x{}", to_radix_string(h.version, 16))));
    }
    check_new_part(d, &what, p.id, p.ty, &p.kind)?;
    let ty = p.ty as u8;
    let made = || -> Result<Part, SohError> {
        let whose = format!("part {} ({}, type {ty})", p.id, part_type_name(ty));
        let mut w = Writer::new();
        if !h.long_bits {
            return Err(SohError::new(format!("short-form part header cannot hold version 0x{PART_WRITE_VERSION:x}")));
        }
        if !(0.0..=4294967295.0).contains(&h.arch_id) {
            return Err(SohError::new(format!("u32 value {} out of range", to_js_string(h.arch_id))));
        }
        let header = PartHeader {
            bits: h.bits.rem_euclid(256.0) as u8,
            version: PART_WRITE_VERSION,
            long_bits: true,
            arch_id: h.arch_id as u32,
            steam_id: h.steam_id,
            arch_name: h.arch_name.clone(),
            group: h.group.clone(),
        };
        write_part_header(&mut w, &header)?;
        match part_kind_of(ty) {
            Some(PartKind::List) => {
                write_inputs(&mut w, &p.faces, false)?;
                w.raw(&p.suffix);
            }
            Some(PartKind::Quad) => {
                if p.faces.len() != 1 || p.faces[0].kind != 2 {
                    return Err(SohError::new(format!("{whose}: needs exactly one quad face")));
                }
                write_inputs(&mut w, &p.faces, true)?;
                w.raw(&p.suffix);
            }
            _ => w.raw(p.body.as_ref().ok_or_else(|| SohError::new(format!("{whose}: {} part has no body", p.kind)))?),
        }
        let read = check_reads_back(&w.buf, p.id, ty)?;
        // The faces as they were given: their UVs in full, their hints, and the header's bits.
        let body = match &read.body {
            PartBody::List { .. } => PartBody::List { mesh: input_mesh(&p.faces), suffix: p.suffix[..].into() },
            PartBody::Quad { .. } => PartBody::Quad { mesh: input_mesh(&p.faces), suffix: p.suffix[..].into() },
            b => b.clone(),
        };
        Ok(Part { read_version: None, ..read.with(header, body) })
    };
    made().map(Arc::new).map_err(|e| in_front(&what, e))
}

/// `AddPart` on a design, for the edits that build on it. The part is a new one or a copy (`copy_part_as`), and a copy of a part that was
/// read from a file keeps the version its fields are laid out for, as a duplicate does. From 0x11 on a stored 90 or 91 isn't carried
/// over: there the game has no class for either (StarshipPartType, OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.cpp:776-815), so the part is written as its game type.
pub fn add_part(d: &Arc<Design>, part: &Arc<Part>) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    let what = format!("can't add {}", describe_part(part));
    check_new_part(d, &what, part.id, f64::from(part.ty), part.kind().name())?;
    check_part_round_trip(part).map_err(|e| in_front(&what, e))?;
    let part = if part.stored_ty.is_some() && part.header.version >= PART_WRITE_VERSION { Arc::new(Part { stored_ty: None, ..part.with_body(part.body.clone()) }) } else { part.clone() };
    let id = part.id;
    Ok((with_part(d, part), ChangeEvent::parts(vec![id], vec![], vec![])))
}

pub struct AddPart {
    pub part: PartInput,
}

impl Op for AddPart {
    fn label(&self) -> String {
        format!("Add {}", type_name(self.part.ty))
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let part = part_of_input(before.design(), &self.part)?;
        Ok(Made::new(with_part(before.design(), part), ChangeEvent::parts(vec![self.part.id], vec![], vec![])))
    }
}

/// The parts a design's bay and FTL lists name, walked from the tail when its properties can't be decoded; None when its
/// version can't be walked.
fn raw_bay_lists(d: &DesignHead) -> Option<Vec<Bay>> {
    let v = d.type_version;
    match d.design_type {
        DesignType::Spacecraft => (1..=MAX_SC_VERSION).contains(&v).then(|| read_sc_tail(&mut Reader::new(&d.tail), v).ok()).flatten().map(|t| [t.bays, t.ftl].concat()),
        DesignType::Building => (v <= MAX_BD_VERSION).then(|| read_bd_tail(&mut Reader::new(&d.tail), v).ok()).flatten().map(|t| t.bays),
    }
}

/// `DeletePart` on a design, for the edits that build on it.
pub fn delete_part(d: &Arc<Design>, id: PartId) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    let what = format!("can't delete {}", describe_part(find_part(d, id)?));
    let unreadable: Vec<String> = held_parts(d).filter(|p| p.id != id && !refs_readable(p)).map(|p| describe_part(p)).collect();
    if !unreadable.is_empty() {
        return Err(SohError::new(format!(
            "{what}: {} {} a part reference that can't be read, so it can't be checked that nothing still names the part",
            unreadable.join(", "),
            if unreadable.len() == 1 { "stores" } else { "store" }
        )));
    }
    // Settings that name the part are set to 0.
    let mut next: HashMap<PartId, Arc<Part>> = HashMap::new();
    let mut changed = vec![];
    for p in held_parts(d).filter(|p| p.id != id) {
        if let Some(q) = without_refs(p, |r| r == id).map_err(|e| in_front(&what, e))? {
            next.insert(p.id, Arc::new(q));
            changed.push(p.id);
        }
    }
    // Every part of the id goes: an earlier one of a repeated id would otherwise become the one the game holds.
    let kept = d.parts.iter().enumerate().filter(|(_, p)| p.id != id);
    let parts = kept.map(|(i, p)| next.get(&p.id).filter(|_| d.parts.place_of(p.id) == Some(i as u32)).unwrap_or(p).clone());
    let mut out = d.with_parts(d.parts.after(parts.collect()));
    // Bay and FTL entries that name the part are removed.
    let named = |b: &Bay| b.part_id == id.0;
    let mut told = ChangeEvent::parts(vec![], vec![id], changed);
    if let Some(mut props) = decode_props(&d.head)? {
        let lists = match &mut props {
            DesignProps::Spacecraft(_, t) => vec![&mut t.bays, &mut t.ftl],
            DesignProps::Building(_, t) => vec![&mut t.bays],
        };
        for l in lists {
            let n = l.len();
            l.retain(|b| !named(b));
            told.props |= l.len() != n;
        }
        if told.props {
            out = with_props(&out, &props).map_err(|e| in_front(&what, e))?;
        }
    } else {
        let Some(raw) = raw_bay_lists(&d.head) else {
            return Err(SohError::new(format!(
                "{what}: this {} design is version {}, whose bay and FTL lists can't be read, so it can't be checked that nothing there names the part",
                d.head.design_type.name(),
                d.head.type_version
            )));
        };
        if raw.iter().any(named) {
            return Err(SohError::new(format!("{what}: it is listed as a bay or FTL drive, and this design's properties can't be edited")));
        }
    }
    Ok((out, told))
}

/// The part with each of its part references that `gone` names set to 0; None when there is none.
fn without_refs(p: &Part, gone: impl Fn(PartId) -> bool) -> Result<Option<Part>, SohError> {
    let mut values = Map::new();
    for (name, _) in part_refs(p).filter(|(_, id)| gone(*id)) {
        values.insert(name.to_owned(), Value::Num(0.0));
    }
    if values.is_empty() { Ok(None) } else { write_settings(p, &values).map(Some) }
}

/// Deletes a part and every reference to it: settings that name it are set to 0, and its bay and FTL entries are removed.
/// The change names the part, the parts whose settings were cleared, and `props` when the design's bay or FTL lists changed
/// too. What was made for the part alone goes with it (interior/work.rs `deleted_with_its_own`), so a list that names both goes through.
pub struct DeletePart {
    pub id: PartId,
}

impl Op for DeletePart {
    fn label(&self) -> String {
        format!("Delete part {}", self.id)
    }

    fn run<'a>(&'a self, before: &'a State, cx: &mut Cx) -> Result<Made<'a>, SohError> {
        if before.design().parts.held(self.id).is_none() && cx.has_gone_along(self.id) {
            return Ok(Made::unchanged(before));
        }
        if let Some((made, along)) = crate::interior::work::deleted_with_its_own(before, self.id)? {
            cx.went_along(&along);
            return Ok(made);
        }
        let (design, told) = delete_part(before.design(), self.id)?;
        let motions = motions_with_reseats(before.design(), &design, vec![]);
        Ok(Made::new(design, told).moving(motions))
    }
}

/// Refuses a changed part reference that names a missing part or the part itself.
fn check_part_refs(d: &Design, p: &Part, values: &Map) -> Result<(), SohError> {
    let settings = read_settings(p);
    for (name, v) in values.iter() {
        let Some((_, now)) = settings.iter().find(|(s, _)| s.kind == SettingKind::PartRef && name == s.name) else { continue };
        let Value::Num(x) = v else { continue };
        if *x == 0.0 || matches!(now, SettingValue::Num(n) if n == x) {
            continue;
        }
        let what = setting_error(p, &name.to_string());
        if *x == f64::from(p.id.0) {
            return Err(SohError::new(format!("{what}: {} is the part itself, and a part can't name itself", to_js_string(*x))));
        }
        if is_int(Some(v), 0.0, 65535.0).is_none_or(|x| d.parts.held(PartId(x as u16)).is_none()) {
            return Err(SohError::new(format!("{what}: {} names a part that is not in this design", to_js_string(*x))));
        }
    }
    Ok(())
}

/// The bytes of a part after its faces.
fn raw_fields(p: &Part) -> &[u8] {
    match &p.body {
        PartBody::List { suffix, .. } | PartBody::Quad { suffix, .. } => suffix,
        PartBody::State(s) => &s.rest,
        PartBody::Path(b) => b,
    }
}

/// The design with one part in its place changed.
fn with_changed(d: &Design, p: Part) -> (Arc<Design>, ChangeEvent) {
    let id = p.id;
    (replace_parts(d, &[Arc::new(p)]), ChangeEvent::parts(vec![], vec![], vec![id]))
}

fn nothing(d: &Arc<Design>) -> (Arc<Design>, ChangeEvent) {
    (d.clone(), ChangeEvent::nothing())
}

/// Part `id` with these settings, as a caller gave them. A setting may be named by the game's field name.
pub fn set_settings(d: &Arc<Design>, id: PartId, values: &Map) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    let p = find_part(d, id)?;
    let by_name = setting_values_by_name(p, values)?;
    check_part_refs(d, p, &by_name)?;
    let next = write_settings(p, &by_name)?;
    // A value that stores the same bytes (an f32 set to what it already holds, say) is no change.
    Ok(if same_bytes(raw_fields(&next), raw_fields(p)) { nothing(d) } else { with_changed(d, next) })
}

/// `SetPartSettings` on a design, for the edits that build on it.
pub fn set_part_settings(d: &Arc<Design>, id: PartId, values: &JsMap<String, SettingValue>) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    set_settings(d, id, &settings_map(values))
}

/// Settings as the object a caller gives.
pub fn settings_map(values: &JsMap<String, SettingValue>) -> Map {
    let mut m = Map::new();
    values.iter().for_each(|(k, v)| drop(m.insert(k.clone(), v.to_value())));
    m
}

pub struct SetPartSettings {
    pub id: PartId,
    /// As the caller gave them: write_settings checks each against its setting.
    pub values: Map,
}

impl Op for SetPartSettings {
    fn label(&self) -> String {
        format!("Change settings of part {}", self.id)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (design, told) = set_settings(before.design(), self.id, &self.values)?;
        Ok(Made::new(design, told))
    }
}

/// Sets or clears a part's game group name (`PartHeader.group`). Empty text clears it (`None`).
pub fn set_part_group(d: &Arc<Design>, id: PartId, group: Option<QStr>) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    let p = find_part(d, id)?;
    let next = group.filter(|g| !g.is_empty());
    if p.header.group == next {
        return Ok(nothing(d));
    }
    let updated = p.with_header(PartHeader { group: next, ..p.header.clone() });
    Ok(with_changed(d, updated))
}

pub struct SetPartGroup {
    pub id: PartId,
    pub group: Option<QStr>,
}

impl Op for SetPartGroup {
    fn label(&self) -> String {
        format!("Set group of part {}", self.id)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (design, told) = set_part_group(before.design(), self.id, self.group.clone())?;
        Ok(Made::new(design, told))
    }
}

const POINT_BYTES: usize = 24;

/// The point a facing of one at `at` is stored as: one meter along `dir`, the length the designer gives an operator's facing, levelled
/// against the gravity up `g` there. Refused, in words that go after "can't place ...", for a direction that gives no way to turn.
pub(crate) fn faced_point(at: &Vec3, dir: &Vec3, g: &Vec3) -> Result<Vec3, String> {
    let dl = length_hypot(dir);
    if dl.is_nan() || dl <= 0.0 {
        return Err("the facing [0, 0, 0] has no direction".to_owned());
    }
    let up = unit_div_over(g, length_hypot(g), 0.0).unwrap_or([0.0, 0.0, 1.0]);
    let k = dot(dir, &up);
    let lev = [dir[0] - k * up[0], dir[1] - k * up[1], dir[2] - k * up[2]];
    let ll = length_hypot(&lev);
    if ll.is_nan() || ll <= 1e-9 * dl {
        return Err(format!("the facing points straight {}, so it gives no way to turn; give a direction along the floor", if k > 0.0 { "up" } else { "down" }));
    }
    Ok(std::array::from_fn(|i| at[i] + (lev[i] / ll) * FEET_PER_METER))
}

/// The design with station `id`'s operator (m_Location) moved and the way they face set, in the station's own bytes
/// (AuScStation::operator>>, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:15552-15565: has-what with 0x80 when a
/// facing point is stored, m_Location, m_Module, then the facing point).
/// - `at` rewrites m_Location. A stored facing point moves with it, so the operator keeps facing the same way; with none
///   stored they keep facing the screen.
/// - `facing` as a direction is stored as a point one meter from the operator along it, levelled against the gravity up
///   there, and sets 0x80. The designer stores a point a meter out (DdScStation::MakeIt, OpenShoresMain@5972fc2
///   src/lib/designer/commands/spacecraft/systems/ddscstation.cpp:286-292); the levelling changes nothing in the game, whose
///   OperatorStation uses only the level part of it (OpenShoresMain@5972fc2
///   src/lib/data/designs/auscparts.cpp:15717-15726). Screen stores no point and clears 0x80, as the game writes a facing
///   equal to the operator's place (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:15555-15556).
///
/// A coordinate that doesn't change keeps its bytes, and a place the station already has is no change. `gravity_up` gives the
/// gravity up at a place, and `title` a part type's name in a refusal: both come from the layers above.
pub fn set_operator_place(d: &Arc<Design>, id: PartId, place: &Value, gravity_up: &dyn Fn(&Arc<Design>, &Vec3) -> Result<Vec3, SohError>, title: &dyn Fn(u8) -> String) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    let p = find_part(d, id)?;
    let named = format!("part {} ({})", p.id, title(p.ty));
    match part_family(p.ty) {
        Some(Family::Station) => {}
        Some(Family::Console) => return Err(SohError::new(format!("{named} has no operator place of its own: a console's crew sit at its face, so move the console"))),
        _ => return Err(SohError::new(format!("{named} has no operator place to set: only a station or a turret has one"))),
    }
    let what = format!("can't place the operator of {named}");
    let no = |why: &str| SohError::new(format!("{what}: {why}"));
    // Read here, as a part that is no station is refused before its place, and a refusal of the place names the station.
    let place = OperatorPlace::from_value(place, &what)?;
    let undecoded = || no("its station bytes don't decode");
    let PartBody::Quad { mesh, suffix: b } = &p.body else { return Err(undecoded()) };
    let s = station_layout(p.ty, body_version(p), b).ok_or_else(undecoded)?;
    let (Some(posture), Some(operator)) = (s.posture, s.operator) else { return Err(undecoded()) };
    if operator + POINT_BYTES > b.len() || s.facing.is_some_and(|f| f + POINT_BYTES > b.len()) || s.extras > b.len() {
        return Err(undecoded());
    }
    let old_at = point_of(b, operator);
    let old_facing = s.facing.map(|f| point_of(b, f));
    let at = place.at.unwrap_or(old_at);
    let facing: Option<Vec3> = match &place.facing {
        Some(OperatorPlaceFacing::Screen) => None,
        Some(OperatorPlaceFacing::Point(dir)) => {
            let g = gravity_up(d, &at)?;
            Some(faced_point(&at, dir, &g).map_err(|why| no(&why))?)
        }
        None => match old_facing {
            Some(f) if place.at.is_some() => Some(std::array::from_fn(|i| f[i] + at[i] - old_at[i])),
            f => f,
        },
    };
    // The bytes before the facing (has-what, m_Location, m_Module), the facing, then the rest as they are.
    let mut out = b[..s.facing.unwrap_or(s.extras)].to_vec();
    put_point(&mut out, operator, &at);
    out[posture] = if facing.is_some() { out[posture] | 0x80 } else { out[posture] & 0x7f };
    if let Some(f) = &facing {
        match s.facing {
            Some(o) => {
                let mut old = b[o..o + POINT_BYTES].to_vec();
                put_point(&mut old, 0, f);
                out.extend(old);
            }
            None => out.extend(f.iter().flat_map(|x| x.to_be_bytes())),
        }
    }
    out.extend_from_slice(&b[s.facing.map_or(s.extras, |f| f + POINT_BYTES)..]);
    if out[..] == b[..] {
        return Ok(nothing(d));
    }
    let next = Arc::new(p.with_body(PartBody::Quad { mesh: mesh.clone(), suffix: out.into() }));
    check_part_round_trip(&next).map_err(|e| in_front(&what, e))?;
    Ok((replace_parts(d, &[next]), ChangeEvent::parts(vec![], vec![], vec![id])))
}

/// Puts a state part (a door, landing gear, lift or turret) into one of its states, as the designer's state controls do
/// through AuScParts::SetState (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:3011-3028): only a part whose
/// class can change state (CanChangeState, AuScStatePart: OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:4222) has
/// states, and setting the state it is already in is no change. The game's SetState also ignores a state beyond the class's
/// STATES_Count (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:4665-4669 and the like); here a state must be one
/// the part has a mesh for, so a part is never left showing a state it has no faces stored for. Only the state byte (m_State,
/// the first byte of AuScStatePart's stream, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:10278-10297) changes.
pub fn set_part_state(d: &Arc<Design>, id: PartId, state: f64) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    let p = find_part(d, id)?;
    let what = format!("can't set the state of {}", describe_part(p));
    let PartBody::State(s) = &p.body else { return Err(SohError::new(format!("{what}: {NO_STATES}"))) };
    if !s.meshes.iter().any(|m| f64::from(m.state.0) == state) {
        return Err(no_such_state(s, &to_js_string(state), &what));
    }
    let state = StateId(state as u8);
    if state == s.current {
        return Ok(nothing(d));
    }
    let body = StateBody { current: state, meshes: s.meshes.clone(), rest: s.rest.clone(), memo: OnceLock::new() };
    Ok(with_changed(d, p.with_body(PartBody::State(Arc::new(body)))))
}

/// The refusal of a state a part has no mesh for, with the ones it has.
fn no_such_state(s: &StateBody, state: &str, what: &str) -> SohError {
    let has: Vec<String> = s.meshes.iter().map(|m| m.state.to_string()).collect();
    SohError::new(format!("{what}: it has no state {state}; its states are {}", if has.is_empty() { "none".to_owned() } else { has.join(", ") }))
}

pub struct SetPartState {
    pub id: PartId,
    pub state: f64,
}

impl Op for SetPartState {
    fn label(&self) -> String {
        format!("Set state of part {}", self.id)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (design, told) = set_part_state(before.design(), self.id, self.state)?;
        Ok(Made::new(design, told))
    }
}

/// The design with these parts hidden, shown, locked or unlocked.
pub fn set_part_flags(d: &Arc<Design>, ids: &[PartId], flags: &PartFlags) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    let ids = unique(ids);
    let mut next = vec![];
    for id in &ids {
        let p = find_part(d, *id)?;
        let mut bits = p.header.bits;
        for (on, bit) in [(flags.hidden, BIT_HIDE), (flags.locked, BIT_LOCK)] {
            match on {
                Some(true) => bits |= bit,
                Some(false) => bits &= !bit,
                None => {}
            }
        }
        if bits != p.header.bits {
            next.push(Arc::new(p.with_header(PartHeader { bits, ..p.header.clone() })));
        }
    }
    if next.is_empty() {
        return Ok(nothing(d));
    }
    Ok((replace_parts(d, &next), ChangeEvent::parts(vec![], vec![], next.iter().map(|p| p.id).collect())))
}

/// Hides, shows, locks or unlocks parts with the game's own designer flags, as AuScParts::SetHidden and SetLocked do for
/// each part (OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:2905-2934): BIT_HIDE and BIT_LOCK of the part's
/// header bits. A part already as asked is no change, as there. Only the header's bits change: the faces, suffix and body
/// keep their bytes. Checks, hull volume and Finalize-style reports still count every part: the flags are the designer's, not
/// the ship's.
pub struct SetPartFlags {
    pub ids: Vec<PartId>,
    /// As the caller gave them.
    pub flags: Map,
}

impl Op for SetPartFlags {
    fn label(&self) -> String {
        let truthy = |v: &Value| !matches!(v, Value::Bool(false) | Value::Null) && *v != Value::Num(0.0) && *v != Value::Str(String::new());
        let verb = match (field(&self.flags, "hidden"), field(&self.flags, "locked")) {
            (Some(_), Some(_)) => return "Change Part Flags".to_owned(),
            (Some(h), None) if truthy(h) => "Hide",
            (Some(_), None) => "Show",
            (None, Some(l)) if truthy(l) => "Lock",
            _ => "Unlock",
        };
        format!("{verb} Parts")
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let flags = part_flags(&self.flags, "can't change the parts' flags")?;
        let (design, told) = set_part_flags(before.design(), &self.ids, &flags)?;
        Ok(Made::new(design, told))
    }
}

fn part_flags(m: &Map, what: &str) -> Result<PartFlags, SohError> {
    if let Some((k, _)) = m.iter().find(|(k, _)| *k != "hidden" && *k != "locked") {
        return Err(SohError::new(format!("{what}: there is no flag \"{k}\"; the flags are hidden and locked")));
    }
    let read = |k: &str| match field(m, k) {
        None => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        v => Err(SohError::new(format!("{what}: {k} is true or false, not {}", quoted(v)))),
    };
    if field(m, "hidden").is_none() && field(m, "locked").is_none() {
        return Err(SohError::new(format!("{what}: give hidden or locked, or both")));
    }
    Ok(PartFlags { hidden: read("hidden")?, locked: read("locked")? })
}

const TWO_ENDS: &str = "ends must be two points [x, y, z] of finite numbers";

/// The two ends of part `id` moved, once `ends` has found them good.
fn move_path_ends(d: &Arc<Design>, id: PartId, ends: impl FnOnce() -> Option<[Vec3; 2]>) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    let p = find_part(d, id)?;
    let what = format!("can't move the ends of {}", describe_part(p));
    let no = |why: &str| SohError::new(format!("{what}: {why}"));
    let (Some(o), PartBody::Path(old)) = (path_end_offsets(p), &p.body) else {
        return Err(no("only a walk path, ladder path or fence with a readable body has ends"));
    };
    let [a, b] = ends().ok_or_else(|| no(TWO_ENDS))?;
    let dir = sub(&b, &a);
    let l = length_hypot(&dir);
    if l.is_nan() || l <= 0.0 {
        return Err(no("the two ends are the same point; a path needs a length"));
    }
    let mut body = old.to_vec();
    put_point(&mut body, o.ends[0], &a);
    put_point(&mut body, o.ends[1], &b);
    if let Some(at) = o.facing {
        let f = point_of(&body, at);
        let u = [dir[0] / l, dir[1] / l, dir[2] / l];
        let along = dot(&f, &u);
        let fl = length_hypot(&f);
        if fl > 0.0 && along.abs() > 1e-9 * fl {
            let r = [f[0] - along * u[0], f[1] - along * u[1], f[2] - along * u[2]];
            let rl = length_hypot(&r);
            if rl.is_nan() || rl <= 1e-9 * fl {
                return Err(no("the ladder's facing would lie along its new segment"));
            }
            put_point(&mut body, at, &[r[0] / rl, r[1] / rl, r[2] / rl]);
        }
    }
    Ok(if body[..] == old[..] { nothing(d) } else { with_changed(d, p.with_body(PartBody::Path(body.into()))) })
}

/// `SetPathEnds` on a design, for the edits that build on it.
pub fn set_path_ends(d: &Arc<Design>, id: PartId, ends: &[Vec3; 2]) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    move_path_ends(d, id, || Some(*ends).filter(|e| e.iter().flatten().all(|x| x.is_finite())))
}

/// Moves a walk path's, ladder path's or fence's two ends (from, to), at whatever layout its body was read at (transform.rs
/// path_end_offsets): the has-what byte, cost, lift id and stop names of a walk or ladder path stay as they are. A ladder's
/// facing (its climber's, kept perpendicular to the segment as the designer's MakePath makes it, OpenShoresMain@5972fc2
/// src/lib/designer/commands/spacecraft/interiors/ddscladderpath.cpp:212-236) is turned perpendicular to the new segment when
/// it no longer is; when it lies along the new segment the move is refused. A coordinate whose value doesn't change keeps its
/// bytes.
pub struct SetPathEnds {
    pub id: PartId,
    /// As the caller gave them.
    pub ends: Value,
}

impl Op for SetPathEnds {
    fn label(&self) -> String {
        format!("Move the ends of part {}", self.id)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (design, told) = move_path_ends(before.design(), self.id, || <[Vec3; 2]>::from_value(&self.ends, "ends").ok())?;
        Ok(Made::new(design, told))
    }
}

/// A copy of part `p` under `id`, moved by `m` when given (as transformParts moves a part), as duplicatePart makes it: the
/// part's version, header and group kept, and the settings that name another part (assoc_part and the like) cleared. The copy
/// is not checked to round-trip: the caller does that once it is finished (`check_part_round_trip`).
pub fn copy_part_as(p: &Arc<Part>, id: PartId, what: &str, m: Option<&Mat4>) -> Result<Arc<Part>, SohError> {
    if !refs_readable(p) {
        return Err(SohError::new(format!("{what}: it has part references in its settings, and they can't be read")));
    }
    let mut copy = Part { id, ..p.with_body(p.body.clone()) };
    if let Some(q) = without_refs(&copy, |_| true).map_err(|e| in_front(what, e))? {
        copy = q;
    }
    if let Some(m) = m {
        check_matrix(m).map_err(|e| in_front(what, e))?;
        if !can_transform(&copy) {
            return Err(SohError::new(format!("{what}: it can't be moved yet")));
        }
        if !is_identity(m) {
            plans_only_shift([p], m).map_err(|e| in_front(what, e))?;
            copy = transform_part(&copy, m)?;
        }
    }
    Ok(Arc::new(copy))
}

/// The part `duplicate_part` added, as made from the one it copied.
pub fn copied(told: &ChangeEvent, of: PartId, m: Option<&Mat4>) -> Vec<MadeFrom> {
    let new = told.ids.iter().flat_map(|ids| &ids.added);
    new.map(|new| MadeFrom { new: *new, of, m: m.copied().unwrap_or_else(identity) }).collect()
}

/// `DuplicatePart` on a design, for the edits that build on it.
pub fn duplicate_part(d: &Arc<Design>, id: PartId, m: Option<&Mat4>) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    let p = find_part(d, id)?;
    let what = format!("can't duplicate {}", describe_part(p));
    if d.parts.len() as f64 >= max_parts() {
        return Err(SohError::new(format!("{what}: the design already has {} parts, the most the game gives a part id to", to_locale_en_us(max_parts(), 0, 3))));
    }
    if !refs_readable(p) {
        return Err(SohError::new(format!("{what}: it has part references in its settings, and they can't be read")));
    }
    let new_id = next_part_id(&d.parts);
    if f64::from(new_id) > max_new_part_id() {
        return Err(SohError::new(format!("{what}: every part id is in use")));
    }
    let copy = copy_part_as(p, PartId(new_id as u16), &what, m)?;
    check_part_round_trip(&copy).map_err(|e| in_front(&what, e))?;
    let told = ChangeEvent::parts(vec![copy.id], vec![], vec![]);
    Ok((with_part(d, copy), told))
}

/// Adds a copy of a part under the lowest free id, optionally moved by `m` (as transformParts moves a part), as the
/// designer's copy and paste does. The copy keeps the part's version, header and group; the settings that name another part
/// are cleared, since a copy shouldn't be tied to, or listed against, what the original is. It is not added to the bay or FTL
/// lists.
pub struct DuplicatePart {
    pub id: PartId,
    pub m: Option<Mat4>,
}

impl Op for DuplicatePart {
    fn label(&self) -> String {
        format!("Duplicate part {}", self.id)
    }

    fn copies(&self) -> Option<PartId> {
        Some(self.id)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let d = before.design();
        // A copy of a seat or a window with a light area of its own is none of that area's.
        // A copy of a hull or wall with interior door/window holes gets the whole part without those holes.
        let healed = if has_holes(before, self.id) { whole_of(before, self.id)? } else { None };
        let had_holes = healed.is_some();
        let (design, told) = match (plain_part(d, before.companion(), self.id), healed, d.parts.held(self.id)) {
            (plain, healed, Some(own)) if plain.is_some() || healed.is_some() => {
                let mut tmp = match plain {
                    Some(p) => replace_parts(d, &[p]),
                    None => d.clone(),
                };
                if let Some(whole_faces) = healed {
                    (tmp, _) = replace_geometry(&tmp, self.id, &whole_faces, &ReplaceGeometryOpts::default())?;
                }
                let (design, told) = duplicate_part(&tmp, self.id, self.m.as_ref())?;
                (replace_parts(&design, std::slice::from_ref(own)), told)
            }
            _ => duplicate_part(d, self.id, self.m.as_ref())?,
        };
        let from = copied(&told, self.id, self.m.as_ref());
        let copy = told.ids.as_ref().and_then(|ids| ids.added.first().copied());
        let m_copy = self.m.unwrap_or_else(identity);
        // How a door opens and how landing gear folds, or the copy could never be changed as the first one can.
        Ok(Made::new(design, told).made_from(from).recording(move |c, _| {
            let Some(copy) = copy else { return Ok(c) };
            let mut next = copy_folding(&copy_door_record(&c, self.id, copy, self.m.as_ref())?, self.id, copy, self.m.as_ref());
            // When interior holes were healed on the duplicate, face counts differ from the original so copy_drawings skips it; carry its drawing explicitly.
            if had_holes && drawing_of(&next, copy).is_none() {
                if let Some(of) = drawing_of(&next, self.id) {
                    next = with_drawing(&next, copy, Some(moved_by(&of.here(), &m_copy)))?;
                }
            }
            if let Some(prev) = next.frames.get(&self.id).copied() {
                let combined = crate::model::symmetry_follow::pure_rotation(&crate::model::mat4::multiply(&m_copy, &prev));
                if !crate::model::symmetry_follow::is_near_identity(&combined) {
                    let mut frames = (*next.frames).clone();
                    frames.insert(copy, combined);
                    next = Arc::new(Companion { frames: Arc::new(frames), ..(*next).clone() });
                }
            }
            Ok(next)
        }))
    }
}

// ------------------------------------------------------------------ doors and landing gear

/// The lowest free part id, for a part to be added. With none free the id is 0, which `add_part` refuses.
pub fn free_part_id(d: &Design) -> PartId {
    PartId(u16::try_from(next_part_id(&d.parts)).unwrap_or(0))
}

/// Makes a part into a door, as the designer's Make Door does (AuScParts::MakeDoor, OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.cpp:3296-3332): the part's faces become the door's Closed state, an empty Open state is
/// added, and the door keeps the part's group. Only a mesh, void or barrier part can be made into another part
/// (CanMakeIntoOtherPart: AuScMeshBase, AuScVoid and AuScBarrier, OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.h:3476, 11529, 12479), and it needs faces. The part is deleted as deletePart deletes it
/// and the door is added under a free id, as AddPart gives it one.
pub fn make_door_from_part(d: &Arc<Design>, id: PartId, opts: &DoorOptions) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    let p = find_part(d, id)?;
    let whose = describe_part(p);
    let PartBody::List { mesh, .. } = &p.body else {
        return Err(SohError::new(format!("{whose} can't be made into a door: only mesh, void and barrier parts can")));
    };
    let what = format!("can't make {whose} into a door");
    if mesh.faces() == 0 {
        return Err(SohError::new(format!("{what}: it has no faces")));
    }
    let door = make_door_in_group(free_part_id(d), mesh, opts, p.header.group.clone()).map_err(|e| in_front(&what, e))?;
    let (without, removed) = delete_part(d, id)?;
    let (design, _) = add_part(&without, &door)?;
    let mut told = ChangeEvent::parts(vec![door.id], vec![id], removed.ids.map(|i| i.changed).unwrap_or_default());
    told.props = removed.props;
    Ok((design, told))
}

pub struct MakeDoorFromPart {
    pub id: PartId,
    /// As the caller gave them.
    pub opts: Option<Value>,
}

impl Op for MakeDoorFromPart {
    fn label(&self) -> String {
        "Make Door".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        // The part is looked at first: its refusals come before the options'.
        let opts = match door_options(self.opts.as_ref()) {
            Ok(o) => o,
            Err(e) => {
                make_door_from_part(before.design(), self.id, &DoorOptions::default())?;
                let whose = describe_part(find_part(before.design(), self.id)?);
                return Err(in_front(&format!("can't make {whose} into a door"), e));
            }
        };
        let (design, told) = make_door_from_part(before.design(), self.id, &opts)?;
        let motions = motions_with_reseats(before.design(), &design, vec![]);
        let from = copied(&told, self.id, None);
        Ok(Made::new(design, told).moving(motions).made_from(from))
    }
}

/// Adds a new door built from `faces` (`make_door`) under the lowest free id.
pub fn add_door(d: &Arc<Design>, faces: &Arc<Mesh>, opts: &DoorOptions) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    add_part(d, &make_door(free_part_id(d), faces, opts).map_err(|e| in_front("can't add a door", e))?)
}

pub struct AddDoor {
    pub faces: Vec<FaceInput>,
    /// As the caller gave them.
    pub opts: Option<Value>,
}

impl Op for AddDoor {
    fn label(&self) -> String {
        "Add Door".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let d = before.design();
        let door = door_options(self.opts.as_ref()).and_then(|o| door_of_faces(free_part_id(d), &self.faces, &o)).map_err(|e| in_front("can't add a door", e))?;
        let (design, told) = add_part(d, &door)?;
        Ok(Made::new(design, told))
    }
}

/// Adds new landing gear built from `faces` (`make_landing_gear`) under the lowest free id.
pub fn add_landing_gear(d: &Arc<Design>, faces: &Arc<Mesh>, opts: &MakeLandingGearOpts) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    add_part(d, &make_landing_gear(free_part_id(d), faces, opts).map_err(|e| in_front("can't add landing gear", e))?)
}

pub struct AddLandingGear {
    pub faces: Vec<FaceInput>,
    /// As the caller gave them.
    pub opts: Option<Value>,
}

impl Op for AddLandingGear {
    fn label(&self) -> String {
        "Add Landing Gear".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let d = before.design();
        let gear = gear_of_faces(free_part_id(d), &self.faces, self.opts.as_ref()).map_err(|e| in_front("can't add landing gear", e))?;
        let (design, told) = add_part(d, &gear)?;
        Ok(Made::new(design, told))
    }
}

// ------------------------------------------------------------------ faces

/// The names of a face's attributes.
const ATTRS: [&str; 8] = ["colorTheme", "texIndex", "surfaceEffect", "opacity", "reflectivity", "selfIllumination", "shine", "paint"];

fn color_of(v: &Value) -> Option<QColor> {
    let Value::Obj(m) = v else { return None };
    let part = |k: &str| is_int(m.get(k), 0.0, 65535.0).map(|x| x as u16);
    Some(QColor { spec: is_int(m.get("spec"), -128.0, 127.0)? as i8, a: part("a")?, r: part("r")?, g: part("g")?, b: part("b")?, pad: part("pad")? })
}

/// A face attribute patch as a caller gives it, checked: each name an attribute's, set to a value that fits it or to null to
/// clear it. `what` starts a refusal.
pub fn check_face_patch(patch: &Map, what: &str) -> Result<AttrPatch, SohError> {
    let mut out = AttrPatch::default();
    for (k, v) in patch.iter() {
        let Some(name) = ATTRS.into_iter().find(|n| k == n) else {
            return Err(SohError::new(format!("{what}: \"{k}\" is not a face attribute; they are {}", ATTRS.join(", "))));
        };
        if *v == Value::Undef {
            continue;
        }
        let byte = || match v {
            Value::Null => Ok(None),
            v => is_int(Some(v), 0.0, 255.0).map(|x| Some(x as u8)).ok_or_else(|| SohError::new(format!("{what}: {name} must be a whole number from 0 to 255"))),
        };
        let float = || match v {
            Value::Null => Ok(None),
            Value::Num(x) if x.is_finite() => Ok(Some(*x as f32)),
            _ => Err(SohError::new(format!("{what}: {name} must be a number"))),
        };
        match name {
            "colorTheme" => out.color_theme = Some(byte()?),
            "texIndex" => out.tex_index = Some(byte()?),
            "surfaceEffect" => out.surface_effect = Some(byte()?),
            "opacity" => out.opacity = Some(float()?),
            "reflectivity" => out.reflectivity = Some(float()?),
            "selfIllumination" => out.self_illumination = Some(float()?),
            "shine" => out.shine = Some(float()?),
            _ if *v == Value::Null => out.paint = Some(None),
            _ => out.paint = Some(Some(color_of(v).ok_or_else(|| SohError::new(format!("{what}: paint must be a color {{spec, a, r, g, b, pad}}")))?)),
        }
    }
    Ok(out)
}

/// A face's attribute bytes with a checked patch applied.
pub fn patched_attr(attr: &[u8], p: &AttrPatch) -> Result<Vec<u8>, SohError> {
    let mut a = decode_face_attr(attr)?;
    // A texture put on a plain face shows.
    if matches!(p.tex_index, Some(Some(_))) && is_plain(&a) {
        a.paint = None;
    }
    // Clearing a texture with `texIndex: null` makes the face genuine flat color (PLAIN) when no paint is set,
    // so the game does not fall back to palette slot 0 (Wall Metal).
    if p.tex_index == Some(None) && a.paint.is_none() {
        a.paint = Some(PLAIN);
    }
    Ok(encode_face_attr(&FaceAttr {
        color_theme: p.color_theme.unwrap_or(a.color_theme),
        tex_index: p.tex_index.unwrap_or(a.tex_index),
        opacity: p.opacity.unwrap_or(a.opacity),
        paint: p.paint.unwrap_or(a.paint),
        reflectivity: p.reflectivity.unwrap_or(a.reflectivity),
        self_illumination: p.self_illumination.unwrap_or(a.self_illumination),
        shine: p.shine.unwrap_or(a.shine),
        surface_effect: p.surface_effect.unwrap_or(a.surface_effect),
    }))
}

/// The mesh with a patch on some of its faces, given ascending. A painted face loses its hint, as a new face has none.
pub fn patch_faces(m: &Arc<Mesh>, faces: &[u32], p: &AttrPatch) -> Result<Arc<Mesh>, SohError> {
    let mut made: Vec<Option<Vec<u8>>> = vec![None; m.attrs.blocks()];
    for f in faces {
        let b = m.attrs.block_of(*f);
        if made[b].is_none() {
            made[b] = Some(patched_attr(m.attrs.block(b), p)?);
        }
    }
    let mut c = Columns::of(m);
    c.set_attrs(faces.iter().map(|f| (*f, made[m.attrs.block_of(*f)].as_deref().unwrap_or(&[]))));
    if c.hints.is_some() {
        c.set_hints(faces.iter().map(|f| (*f, None)));
    }
    Ok(c.finish(Some(m)))
}

// ------------------------------------------------------------------ effect UVs

/// A trailer's f32 at a place; 0 past its end.
fn f32_at(t: &[u8], at: usize) -> f32 {
    t.get(at..).and_then(|b| b.first_chunk::<4>()).map_or(0.0, |b| f32::from_be_bytes(*b))
}

/// A corner's effect UV (AuScPoint m_EffTx, m_EffTy), from its trailer: where the surface effect's frame lands. (0, 0) when it
/// has none (OpenShoresMain@5972fc2 src/lib/math/auscface.h:504-518, which reads a missing pair as 0, 0).
pub fn effect_uv_of(trailer: &[u8]) -> [f64; 2] {
    if trailer.first().is_none_or(|has| has & 0x02 == 0) {
        return [0.0, 0.0];
    }
    [f64::from(f32_at(trailer, 1)), f64::from(f32_at(trailer, 5))]
}

/// A trailer as it is written: one of no bytes is the byte 0.
fn whole_trailer(t: &[u8]) -> &[u8] {
    if t.is_empty() { &[0] } else { t }
}

/// The bytes of a trailer from a place on.
fn from(t: &[u8], at: usize) -> &[u8] {
    &t[at.min(t.len())..]
}

/// A corner's trailer with this effect UV, keeping its effect intensity and glow; None when it has it already. As the game
/// writes it (OpenShoresMain@5972fc2 src/lib/math/auscface.h:479-501), the pair is stored only when it isn't (0, 0).
pub fn with_effect_uv(trailer: &[u8], uv: &[f64; 2]) -> Option<Vec<u8>> {
    let uv = uv.map(fround);
    if uv == effect_uv_of(trailer) {
        return None;
    }
    let old = whole_trailer(trailer);
    let has = old[0];
    let keep = uv[0] != 0.0 || uv[1] != 0.0;
    let mut w = Writer::with_capacity(old.len() + 8);
    w.u8(if keep { has | 0x02 } else { has & !0x02 });
    if keep {
        uv.iter().for_each(|x| w.f32(*x as f32));
    }
    w.raw(from(old, if has & 0x02 != 0 { 9 } else { 1 }));
    Some(w.buf)
}

/// A corner's effect intensity (AuScPoint m_EffInt, a float), from its trailer: 1 when it has none (OpenShoresMain@5972fc2
/// src/lib/math/auscface.h:523-526). It sits after the effect UV, when there is one.
pub fn effect_intensity_of(trailer: &[u8]) -> f64 {
    match trailer.first() {
        Some(has) if has & 0x04 != 0 => f64::from(f32_at(trailer, if has & 0x02 != 0 { 9 } else { 1 })),
        _ => 1.0,
    }
}

/// A corner's trailer with this effect intensity, keeping its effect UV and glow; None when it has it already. As the game
/// writes it (OpenShoresMain@5972fc2 src/lib/math/auscface.h:485-486), the float is stored only when it isn't 1. The caller
/// has seen to it that the value is finite (`check_effect_intensity`).
pub fn with_effect_intensity(trailer: &[u8], value: f64) -> Option<Vec<u8>> {
    let next = fround(value);
    if next == effect_intensity_of(trailer) {
        return None;
    }
    let old = whole_trailer(trailer);
    let has = old[0];
    let uv_end = if has & 0x02 != 0 { 9 } else { 1 };
    let keep = next != 1.0;
    let mut w = Writer::with_capacity(old.len() + 4);
    w.u8(if keep { has | 0x04 } else { has & !0x04 });
    w.raw(&old[1..uv_end.min(old.len())]);
    if keep {
        w.f32(next as f32);
    }
    w.raw(from(old, uv_end + if has & 0x04 != 0 { 4 } else { 0 }));
    Some(w.buf)
}

/// Refuses an effect intensity that isn't finite.
pub fn check_effect_intensity(value: f64) -> Result<(), SohError> {
    if value.is_finite() { Ok(()) } else { Err(SohError::new(format!("effect intensity must be a finite number, not {}", to_js_string(value)))) }
}

// ------------------------------------------------------------------ corner glow

/// The least 16-bit glow channel the game keeps. A design file streams QColor at QDataStream Qt_5_0 (OpenShoresMain@1c4a45c
/// src/lib/data/designs/auscdesign.cpp:56-57), which holds each channel as 16 bits, and the game reads it back exactly
/// (AuScPoint::operator<<, OpenShoresMain@1c4a45c src/lib/math/auscface.h:505-533) and draws with redF() and the others,
/// v / 65535 (OpenShoresMain@1c4a45c src/lib/graphics/auglsl.cpp:311-313). It writes a corner's glow only when IsGlowing,
/// red() || green() || blue() (OpenShoresMain@1c4a45c src/lib/math/auscface.h:479-504, 581-584), and in Qt 5.15 red() is the
/// 16-bit value / 257, rounded: 128 reads as 0 and 129 as 1. That last step is Qt's, not in the repo: measured by a probe
/// linked against the client's own Qt5Gui.dll (every value 0 to 65,535, for red, green and blue).
pub const GLOW_MIN: u16 = 129;

const GLOW_BYTES: usize = 11;

/// Refuses a glow with a channel outside 0 to 1.
pub fn check_glow(rgb: &[f64; 3]) -> Result<(), SohError> {
    match rgb.iter().find(|c| !(0.0..=1.0).contains(*c)) {
        Some(c) => Err(SohError::new(format!("a glow channel must be a number from 0 to 1, not {}", to_js_string(*c)))),
        None => Ok(()),
    }
}

/// The 11 glow bytes after has-what bit 0x10: spec Rgb (1), alpha 65535 (ignored), each channel as the game keeps it,
/// qRound(c x 65535) (QColor::setRgbF), and a pad of 0. None when no channel reaches GLOW_MIN.
fn glow_bytes(rgb: &[f64; 3]) -> Option<[u8; GLOW_BYTES]> {
    let c = rgb.map(|c| js_round(c * 65535.0) as u16);
    let mut out = [1, 0xff, 0xff, 0, 0, 0, 0, 0, 0, 0, 0];
    c.iter().enumerate().for_each(|(i, x)| out[3 + 2 * i..5 + 2 * i].copy_from_slice(&x.to_be_bytes()));
    c.iter().any(|x| *x >= GLOW_MIN).then_some(out)
}

/// A corner's trailer carrying glow r, g, b (each already sRGB, 0 to 1) and nothing else: has-what 0x10, then the QColor as
/// QDataStream writes it (AuScPoint::operator>>, OpenShoresMain@1c4a45c src/lib/math/auscface.h:479-504). None when no
/// channel reaches GLOW_MIN: the game would drop such a glow the next time it saved the design, so it is left out here too (it
/// is less than 1/500 of full light). The importer's writer.
pub fn glow_trailer(r: f64, g: f64, b: f64) -> Result<Option<Vec<u8>>, SohError> {
    check_glow(&[r, g, b])?;
    Ok(glow_bytes(&[r, g, b]).map(|c| [&[0x10], &c[..]].concat()))
}

/// Where a trailer's glow starts: after the has byte, the effect UV pair (0x02) and the intensity (0x04).
fn glow_at(has: u8) -> usize {
    1 + if has & 0x02 != 0 { 8 } else { 0 } + if has & 0x04 != 0 { 4 } else { 0 }
}

/// A corner's glow color (AuScPoint m_Glow) from its trailer, each 16-bit channel / 65535 as the game draws it (redF());
/// black when it stores none.
pub fn glow_of(trailer: &[u8]) -> [f64; 3] {
    let Some(has) = trailer.first().filter(|has| *has & 0x10 != 0) else { return [0.0; 3] };
    match trailer.get(glow_at(*has)..).and_then(|t| t.first_chunk::<GLOW_BYTES>()) {
        Some(b) => std::array::from_fn(|i| f64::from(u16::from_be_bytes([b[3 + 2 * i], b[4 + 2 * i]])) / 65535.0),
        None => [0.0; 3],
    }
}

/// A trailer's 11 glow bytes as they are stored; None when it has no glow.
pub(crate) fn glow_bytes_of(trailer: &[u8]) -> Option<[u8; GLOW_BYTES]> {
    let has = *trailer.first().filter(|has| *has & 0x10 != 0)?;
    trailer.get(glow_at(has)..)?.first_chunk::<GLOW_BYTES>().copied()
}

/// A corner's trailer with these very glow bytes, or without a glow, keeping its effect UV and intensity.
pub(crate) fn with_glow_bytes(trailer: &[u8], bytes: Option<&[u8; GLOW_BYTES]>) -> Vec<u8> {
    let old = whole_trailer(trailer);
    let has = old[0];
    let at = glow_at(has);
    let mut out = old[..at.min(old.len())].to_vec();
    out[0] = if bytes.is_some() { has | 0x10 } else { has & !0x10 };
    out.extend(bytes.into_iter().flatten());
    out.extend_from_slice(from(old, at + if has & 0x10 != 0 { GLOW_BYTES } else { 0 }));
    out
}

/// A corner's trailer with this glow (sRGB, each 0 to 1: `check_glow`), keeping its effect UV and intensity, as the game
/// writes a corner (OpenShoresMain@1c4a45c src/lib/math/auscface.h:479-504): the 0x10 bytes last, and none when no channel
/// reaches GLOW_MIN. None when it is so already.
pub fn with_glow(trailer: &[u8], rgb: &[f64; 3]) -> Option<Vec<u8>> {
    let bytes = glow_bytes(rgb);
    let old = whole_trailer(trailer);
    let has = old[0];
    let (at, had) = (glow_at(has), has & 0x10 != 0);
    let same = match &bytes {
        None => !had,
        Some(b) => had && old.get(at..at + GLOW_BYTES).is_some_and(|o| o[3..9] == b[3..9]),
    };
    if same {
        return None;
    }
    let mut out = old[..at.min(old.len())].to_vec();
    out[0] = if bytes.is_some() { has | 0x10 } else { has & !0x10 };
    out.extend(bytes.iter().flatten());
    out.extend_from_slice(from(old, at + if had { GLOW_BYTES } else { 0 }));
    Some(out)
}

/// The mesh of a state, refused with the part's states when it has none.
fn mesh_of_state<'a>(s: &'a StateBody, state: StateId, what: &str) -> Result<&'a Arc<Mesh>, SohError> {
    s.meshes.iter().find(|m| m.state == state).map(|m| &m.mesh).ok_or_else(|| no_such_state(s, &state.to_string(), what))
}

/// A part's meshes as the face edits see them: its own one, or its states.
enum Editable<'a> {
    Own(&'a Arc<Mesh>),
    States(&'a Arc<StateBody>),
}

/// None for a part without faces to edit: a path.
fn editable<'a>(p: &'a Part, what: &str) -> Result<Option<Editable<'a>>, SohError> {
    match &p.body {
        PartBody::List { mesh, .. } | PartBody::Quad { mesh, .. } => Ok(Some(Editable::Own(mesh))),
        PartBody::State(_) => Ok(decode_state_meshes(p).map_err(|e| in_front(what, e))?.map(Editable::States)),
        PartBody::Path(_) => Ok(None),
    }
}

/// A list or quad part with another mesh.
pub(crate) fn with_mesh(p: &Part, mesh: Arc<Mesh>) -> Part {
    let body = match &p.body {
        PartBody::Quad { suffix, .. } => PartBody::Quad { mesh, suffix: suffix.clone() },
        PartBody::List { suffix, .. } => PartBody::List { mesh, suffix: suffix.clone() },
        b => b.clone(),
    };
    p.with_body(body)
}

/// The mesh of no faces.
fn no_faces() -> Arc<Mesh> {
    static NONE: OnceLock<Arc<Mesh>> = OnceLock::new();
    NONE.get_or_init(|| MeshBuilder::new(0, 0).finish(None)).clone()
}

/// The faces of part `id`: a mesh, void, barrier or quad part's own; a door's, landing gear's, lift's or turret's in
/// `state`, or in its current state when `state` is left out (none when the current state has no mesh). A path has none.
pub fn faces_of(d: &Arc<Design>, id: PartId, state: Option<StateId>) -> Result<Arc<Mesh>, SohError> {
    let p = find_part(d, id)?;
    let what = format!("can't read the faces of {}", describe_part(p));
    match (editable(p, &what)?, state) {
        (Some(Editable::States(s)), Some(state)) => mesh_of_state(s, state, &what).cloned(),
        (Some(Editable::States(s)), None) => Ok(s.meshes.iter().find(|m| m.state == s.current).map_or_else(no_faces, |m| m.mesh.clone())),
        (_, Some(_)) => Err(SohError::new(format!("{what}: {NO_STATES}"))),
        (Some(Editable::Own(m)), None) => Ok(m.clone()),
        (None, None) => Ok(no_faces()),
    }
}

/// What setFaceAttributes was given beside its part: the patch is read once the faces are known to be there.
fn face_attributes(d: &Arc<Design>, id: PartId, faces: &FacesOrAll, state: impl FnOnce(&str) -> Result<Option<StateOrAll>, SohError>, patch: impl FnOnce(&str) -> Result<AttrPatch, SohError>) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    let p = find_part(d, id)?;
    let what = format!("can't change the faces of {}", describe_part(p));
    let no = |why: String| SohError::new(format!("{what}: {why}"));
    let on = editable(p, &what)?.ok_or_else(|| no("it has no editable faces".to_owned()))?;
    let state = state(&what)?.unwrap_or(StateOrAll::All);
    // The meshes the numbers are of: the part's own faces, one state's, or every state's.
    let meshes: Vec<&Arc<Mesh>> = match (&on, state) {
        (Editable::Own(m), StateOrAll::All) => vec![*m],
        (Editable::Own(_), _) => return Err(no(NO_STATES.to_owned())),
        (Editable::States(s), StateOrAll::All) => s.meshes.iter().map(|m| &m.mesh).collect(),
        (Editable::States(s), StateOrAll::One(state)) => vec![mesh_of_state(s, state, &what)?],
    };
    let n = meshes.iter().map(|m| m.faces()).max().unwrap_or(0);
    let picked: Vec<u32> = match faces {
        FacesOrAll::All => (0..n).collect(),
        FacesOrAll::These(l) => {
            if let Some(i) = l.iter().find(|i| **i >= n) {
                let every = matches!((&on, state), (Editable::States(_), StateOrAll::All));
                let place = if every { format!("no state has it; the most faces a state has is {n}") } else { format!("it has {n} faces, numbered from 0") };
                return Err(no(format!("face {i} doesn't exist ({place})")));
            }
            let mut l = l.clone();
            l.sort_unstable();
            l.dedup();
            l
        }
    };
    let patch = patch(&what)?;
    if picked.is_empty() || patch.is_empty() {
        return Ok(nothing(d));
    }
    // A joined face is painted whole, by any of its stored faces. Two loose triangles that look like one are not one here, or
    // painting each in its own color would paint both in the last.
    let paint = |m: &Arc<Mesh>| patch_faces(m, &whole_groups(m, &picked[..picked.partition_point(|f| *f < m.faces())]), &patch);
    let next = match on {
        Editable::Own(m) => with_mesh(p, paint(m)?),
        Editable::States(s) => {
            let one = |m: &StateMesh| match state {
                StateOrAll::One(x) if x != m.state => Ok(m.clone()),
                _ => Ok(StateMesh { state: m.state, mesh: paint(&m.mesh)? }),
            };
            let meshes = s.meshes.iter().map(one).collect::<Result<_, SohError>>()?;
            with_state_meshes(p, meshes, &[]).map_err(|e| in_front(&what, e))?
        }
    };
    Ok(with_changed(d, next))
}

/// `SetFaceAttributes` on a design, for the edits that build on it.
pub fn set_face_attributes(d: &Arc<Design>, id: PartId, faces: &FacesOrAll, patch: &AttrPatch, opts: &SetFaceAttributesOpts) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    face_attributes(d, id, faces, |_| Ok(opts.state), |_| Ok(patch.clone()))
}

/// Sets face attributes of part `id`'s faces, listed by number or all. The number of any stored face of a joined face takes all of it. For a door, landing gear, lift or turret,
/// `opts.state` picks the state mesh the numbers are in; all (the default) applies the patch to the same face number in every
/// state that has it, and a number must exist in at least one state. Only attributes change, so no silhouette goes stale.
pub struct SetFaceAttributes {
    pub id: PartId,
    pub faces: FacesOrAll,
    /// As the caller gave them, and the options too.
    pub patch: Map,
    pub opts: Map,
}

impl Op for SetFaceAttributes {
    fn label(&self) -> String {
        format!("Change faces of part {}", self.id)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let state = |what: &str| match field(&self.opts, "state") {
            None | Some(Value::Null) => Ok(None),
            Some(v) => StateOrAll::from_value(v, what).map(Some),
        };
        let (design, told) = face_attributes(before.design(), self.id, &self.faces, state, |what| check_face_patch(&self.patch, what))?;
        Ok(Made::new(design, told))
    }
}

/// Part `id` with new faces, which `mesh` gives, checked, once the part and the state are known to take them.
fn new_geometry(d: &Arc<Design>, id: PartId, state: Option<StateId>, is_one_quad: bool, mesh: impl FnOnce(bool) -> Result<Arc<Mesh>, SohError>) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    let p = find_part(d, id)?;
    let what = format!("can't replace the geometry of {}", describe_part(p));
    let no = |why: &str| SohError::new(format!("{what}: {why}"));
    let on = editable(p, &what)?.ok_or_else(|| no("only parts made of a face list, a single quad or state meshes (doors, landing gear, lifts and turrets) can have their geometry replaced"))?;
    if state.is_some() && matches!(on, Editable::Own(_)) {
        return Err(no(NO_STATES));
    }
    let quad = p.kind() == PartKind::Quad;
    if quad && !is_one_quad {
        return Err(no("this part takes exactly one quad (type 2) face"));
    }
    let mesh = mesh(quad).map_err(|e| in_front(&what, e))?;
    let next = match on {
        Editable::Own(_) => clear_silhouette(&with_mesh(p, mesh))?,
        Editable::States(s) => {
            let state = state.unwrap_or(s.current);
            mesh_of_state(s, state, &what)?;
            let meshes = s.meshes.iter().map(|m| if m.state == state { StateMesh { state, mesh: mesh.clone() } } else { m.clone() }).collect();
            with_state_meshes(p, meshes, &[state]).map_err(|e| in_front(&what, e))?
        }
    };
    Ok(with_changed(d, next))
}

/// `ReplaceGeometry` on a design, for the edits that build on it.
pub fn replace_geometry(d: &Arc<Design>, id: PartId, faces: &Arc<Mesh>, opts: &ReplaceGeometryOpts) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    new_geometry(d, id, opts.state, faces.faces() == 1 && faces.kind(0) == 2, |quad| check_mesh(faces, quad).map(|()| faces.clone()))
}

/// Gives part `id` new faces. A door's, landing gear's, lift's or turret's faces are one state's mesh: `opts.state`, or the
/// current state when left out; it must be one of the part's states. A door whose Closed mesh changes gets an invalid
/// silhouette, and landing gear an invalid one for the changed state, which the game rebuilds at Finalize
/// (`with_state_meshes`); a hull's, window's or barrier's silhouette is cleared (`clear_silhouette`).
pub struct ReplaceGeometry {
    pub id: PartId,
    pub faces: Vec<FaceInput>,
    pub opts: ReplaceGeometryOpts,
}

impl Op for ReplaceGeometry {
    fn label(&self) -> String {
        format!("Replace geometry of part {}", self.id)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let one_quad = self.faces.len() == 1 && self.faces[0].kind == 2;
        let (design, told) = new_geometry(before.design(), self.id, self.opts.state, one_quad, |quad| mesh_of_faces(&self.faces, quad, true))?;
        let motions = motions_with_reseats(before.design(), &design, vec![]);
        let id = self.id;
        Ok(Made::new(design, told).moving(motions).recording(move |c, _| {
            if let Some(of) = drawing_of(&c, id) {
                if let crate::companion::drawings::Drawing::Body(mut b) = (*of.drawing).clone() {
                    if b.primitive.is_some() {
                        b.primitive = None;
                        return with_drawing(&c, of.part, Some(crate::companion::drawings::Drawing::Body(b)));
                    }
                }
            }
            Ok(c)
        }))
    }
}

/// The design with some meshes' faces replaced by the same faces with new UVs or attributes (the texture tools' edits).
/// Positions don't change, so no silhouette goes stale; columns left alone stay the same, so they save byte-exact.
pub fn write_mesh_faces(d: &Arc<Design>, meshes: &[MeshFaces]) -> Result<WriteMeshFacesResult, SohError> {
    if meshes.is_empty() {
        return Ok(WriteMeshFacesResult { design: d.clone(), change: ChangeEvent::nothing() });
    }
    let mut by_part: JsMap<PartId, Vec<&MeshFaces>> = JsMap::new();
    for m in meshes {
        by_part.get_or_set(m.part, Vec::new).push(m);
    }
    let mut next = vec![];
    for (id, ms) in by_part.iter() {
        let p = find_part(d, *id)?;
        let what = format!("can't change the UVs of {}", describe_part(p));
        let no = |why: &str| SohError::new(format!("{what}: {why}"));
        next.push(Arc::new(match editable(p, &what)?.ok_or_else(|| no("it has no editable faces"))? {
            Editable::Own(_) => {
                if ms.iter().any(|m| m.state.is_some()) {
                    return Err(no(NO_STATES));
                }
                with_mesh(p, ms[ms.len() - 1].faces.clone())
            }
            Editable::States(s) => {
                if ms.iter().any(|m| m.state.is_none()) {
                    return Err(no("name the state whose faces change"));
                }
                for state in ms.iter().filter_map(|m| m.state) {
                    mesh_of_state(s, state, &what)?;
                }
                let one = |x: &StateMesh| ms.iter().find(|m| m.state == Some(x.state)).map_or_else(|| x.clone(), |m| StateMesh { state: x.state, mesh: m.faces.clone() });
                with_state_meshes(p, s.meshes.iter().map(one).collect(), &[]).map_err(|e| in_front(&what, e))?
            }
        }));
    }
    Ok(WriteMeshFacesResult { design: replace_parts(d, &next), change: ChangeEvent::parts(vec![], vec![], by_part.keys().copied().collect()) })
}

// ------------------------------------------------------------------ design

/// A number of a design's properties, refused as the file's writer refuses one that doesn't fit.
fn fitting(v: Option<&Value>, kind: &str, max: f64) -> Result<f64, SohError> {
    is_int(v, 0.0, max).ok_or_else(|| SohError::new(format!("{kind} value {} out of range", js_text(v))))
}

/// The spacecraft properties with the fields a caller names changed.
fn patched_props(head: &DesignHead, p: &DesignProps, patch: &Map) -> Result<DesignProps, SohError> {
    let DesignProps::Spacecraft(pre, tail) = p else { return Err(SohError::new(NO_BUILDINGS)) };
    let (mut pre, mut tail) = (pre.clone(), tail.clone());
    let now = match view::props(p) {
        Value::Obj(m) => m,
        _ => Map::new(),
    };
    let u32_of = |v: &Value| fitting(Some(v), "u32", 4294967295.0).map(|x| x as u32);
    let u16_of = |v: Option<&Value>| fitting(v, "u16", 65535.0).map(|x| x as u16);
    let u8_of = |v: &Value| fitting(Some(v), "u8", 255.0).map(|x| x as u8);
    let not_stored = || SohError::new("one of the values can't be stored as given");
    let bays = |v: &Value| -> Result<Vec<Bay>, SohError> {
        let Value::List(l) = v else { return Err(not_stored()) };
        l.iter()
            .map(|b| match b {
                Value::Obj(b) if b.len() == 2 => Ok(Bay { part_id: u16_of(b.get("partId"))?, m3: fitting(b.get("m3"), "u32", 4294967295.0)? as u32 }),
                _ => Err(not_stored()),
            })
            .collect()
    };
    for (k, v) in patch.iter().filter(|(_, v)| **v != Value::Undef) {
        let Some(was) = now.get_key(k).filter(|_| *k != "kind" && *k != "version") else {
            return Err(SohError::new(format!("\"{k}\" is not a spacecraft property that can be changed")));
        };
        if *was == Value::Null && *v != Value::Null {
            return Err(SohError::new(format!("\"{k}\" is not stored in spacecraft designs of version {}", head.type_version)));
        }
        if was == v {
            continue;
        }
        match k.as_str().unwrap_or_default() {
            "checklist" => match v {
                Value::Bytes(b) => pre.checklist = Some(b.clone()),
                Value::Null => pre.checklist = None,
                _ => return Err(not_stored()),
            },
            "hullVolume" => pre.hull_volume = u32_of(v)?,
            "landingOrient" => pre.landing_orient = if *v == Value::Null { None } else { Some(landing_number(v)? as u8) },
            "modules" => {
                let Value::Obj(m) = v else { return Err(not_stored()) };
                pre.modules = ScModules {
                    cnc: u16_of(m.get("cnc"))?,
                    hull: u16_of(m.get("hull"))?,
                    life_support: u16_of(m.get("lifeSupport"))?,
                    maneuver_drive: u16_of(m.get("maneuverDrive"))?,
                    power_plant: u16_of(m.get("powerPlant"))?,
                    capacitor: if m.get("capacitor") == Some(&Value::Null) { None } else { Some(u16_of(m.get("capacitor"))?) },
                };
                if m.len() != 6 {
                    return Err(not_stored());
                }
            }
            "stationOrient" => tail.station_orient = if *v == Value::Null { None } else { Some(orbit_number(v)? as u8) },
            // What the Properties dialog can show (design_fields.rs); the value the design already has passed above.
            "streamline" => tail.streamline = streamlining_number(v)? as u8,
            "structure" => tail.structure = structure_number(v)? as u8,
            "minQuality" => tail.min_quality = u8_of(v)?,
            "armor" => tail.armor = if *v == Value::Null { None } else { Some(u32_of(v)?) },
            "bays" => tail.bays = bays(v)?,
            "capacitor" => tail.capacitor = u32_of(v)?,
            "cryoBerths" => tail.cryo_berths = u32_of(v)?,
            "ftl" => tail.ftl = bays(v)?,
            "fuel" => tail.fuel = u32_of(v)?,
            "hold" => tail.hold = u32_of(v)?,
            "lifeSupport" => tail.life_support = u32_of(v)?,
            "maneuverDrive" => tail.maneuver_drive = u32_of(v)?,
            "powerPlant" => tail.power_plant = u32_of(v)?,
            "sensors" => tail.sensors = u32_of(v)?,
            "shields" => tail.shields = u32_of(v)?,
            _ => tail.skeleton = if *v == Value::Null { None } else { Some(u32_of(v)?) },
        }
    }
    Ok(DesignProps::Spacecraft(pre, tail))
}

/// The design with these properties: every bay and FTL entry a part of it, and every value one the file gives back.
fn store_props(d: &Design, next: &DesignProps) -> Result<Arc<Design>, SohError> {
    let lists = match next {
        DesignProps::Spacecraft(_, t) => t.bays.iter().chain(&t.ftl),
        DesignProps::Building(_, t) => t.bays.iter().chain(&[]),
    };
    if let Some(b) = lists.into_iter().find(|b| d.parts.held(PartId(b.part_id)).is_none()) {
        return Err(SohError::new(format!("a bay or FTL entry names part {}, which is not in this design", b.part_id)));
    }
    let out = with_props(d, next)?;
    if decode_props(&out.head)?.as_ref() == Some(next) { Ok(out) } else { Err(SohError::new("one of the values can't be stored as given")) }
}

fn change_props(d: &Design, change: &PropsChange) -> Result<Arc<Design>, SohError> {
    let Some(props) = decode_props(&d.head)? else {
        return Err(SohError::new(format!(
            "this {} design is version {}, whose properties can't be edited (only read and kept as they are)",
            d.head.design_type.name(),
            d.head.type_version
        )));
    };
    match change {
        PropsChange::Whole(next) => store_props(d, next),
        PropsChange::Fields(patch) => store_props(d, &patched_props(&d.head, &props, patch)?),
    }
}

/// `SetDesignProperties` on a design, for the edits that build on it.
pub fn set_design_properties(d: &Arc<Design>, patch: &SetDesignPropertiesPatch) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    let mut out = d.clone();
    if let Some(given) = patch.name.as_ref().filter(|n| **n != d.head.name) {
        let name: Option<QStr> = given.as_ref().map(|n| design_name(n).map(QStr::from)).transpose()?;
        if name != d.head.name {
            out = Design::made(DesignHead { name, ..(*d.head).clone() }, d.parts.clone());
        }
    }
    if let Some(given) = &patch.description {
        let h = &out.head.header;
        // DescriptionChanged (OpenShoresMain@5972fc2 src/lib/designer/spacecraft/workflow/auscdesignprops.cpp:1021-1028): no
        // text is a null QString, not an empty one.
        let desc: Option<QStr> = given.as_ref().and_then(|given| {
            let html = is_html_document(given);
            let text = if html { description_text(given) } else { unix_lines(given) };
            match &h.description {
                _ if text.is_empty() => None,
                _ if html => Some(given.clone()),
                Some(had) if description_text(had) == text => Some(had.clone()),
                _ => Some(description_html(&text).into()),
            }
        });
        if h.description != desc {
            // Headers below version 3 have no description; bring them to version 4.
            let base = if h.ver_state >> 4 < 3 { upgrade_header(h) } else { None }.unwrap_or_else(|| (**h).clone());
            out = with_header(&out, Header { description: desc, ..base })?;
        }
    }
    let mut change = patch.props.clone();
    let by_name = [("structure", &patch.structure), ("streamline", &patch.streamlining), ("landingOrient", &patch.landing_orientation), ("stationOrient", &patch.orbit_orientation)];
    if by_name.iter().any(|(_, v)| v.is_some()) {
        if d.head.design_type != DesignType::Spacecraft {
            return Err(SohError::new("structure, streamlining and the orientations are set this way on spacecraft only; a building takes props.structure"));
        }
        let mut fields = match change.take() {
            Some(PropsChange::Fields(m)) => m,
            Some(whole) => {
                out = change_props(&out, &whole).map_err(|e| in_front("can't change the design properties", e))?;
                Map::new()
            }
            None => Map::new(),
        };
        for (k, v) in by_name {
            if let Some(v) = v {
                fields.insert(k.to_owned(), v.clone());
            }
        }
        change = Some(PropsChange::Fields(fields));
    }
    let asks = |c: &PropsChange| !matches!(c, PropsChange::Fields(m) if m.iter().all(|(_, v)| *v == Value::Undef));
    if let Some(change) = change.filter(asks) {
        let changed = change_props(&out, &change).map_err(|e| in_front("can't change the design properties", e))?;
        if changed.head.pre != out.head.pre || changed.head.tail != out.head.tail {
            out = changed;
        }
    }
    Ok((out, ChangeEvent::design(PartIds::default())))
}

/// Line ends as \n alone.
fn unix_lines(t: &[u16]) -> Vec<u16> {
    let (cr, lf) = (u16::from(b'\r'), u16::from(b'\n'));
    t.iter().enumerate().filter(|(i, u)| !(**u == lf && *i > 0 && t[i - 1] == cr)).map(|(_, u)| if *u == cr { lf } else { *u }).collect()
}

/// Changes what the game's Spacecraft Design Properties dialog shows: the name (trimmed and checked as the dialog does,
/// `design_name`), the description, the structure, streamlining and orientations (by their names or the game's numbers), and through
/// `props` any of the design's properties. A description in plain text is stored as the rich text the dialog keeps
/// (`description_html`), so its lines show as lines in the game; an HTML document is stored as it is; one with no text is
/// stored as the dialog stores it, a null string. Values the design already has change nothing: that includes a description's
/// text as `description_text` reads it, so a game-written description sent back unedited keeps its formatting, and a structure
/// or streamlining the dialog can't show, resent as it is.
pub struct SetDesignProperties {
    /// As the caller gave it.
    pub patch: Value,
}

impl Op for SetDesignProperties {
    fn label(&self) -> String {
        "Change design properties".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (design, told) = set_design_properties(before.design(), &SetDesignPropertiesPatch::from_value(&self.patch, "patch")?)?;
        Ok(Made::new(design, told))
    }
}

fn check_png(png: &[u8]) -> Result<(), SohError> {
    const SIGNATURE: [u8; 8] = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
    if png.len() < 24 || !png.starts_with(&SIGNATURE) {
        return Err(SohError::new("the image must be a PNG"));
    }
    if png[12..16] != *b"IHDR" {
        return Err(SohError::new("the PNG has no IHDR header"));
    }
    let side = |at: usize| u32_at(png, at).unwrap_or(0);
    let (width, height) = (side(16), side(20));
    let most = IMAGE_WRITE_LIMIT_PX;
    if width < 1 || height < 1 || width > most || height > most {
        return Err(SohError::new(format!("palette images can be at most {most}x{most} pixels ({IMAGE_LIMIT_WHY}); this one is {width}x{height}")));
    }
    // The stored image must end exactly at its IEND chunk, as the reader expects.
    let mut w = Writer::with_capacity(png.len() + 4);
    w.qimage(Some(QImage { marker: 1, png }));
    let mut r = Reader::new(&w.buf);
    let read = r.qimage().map_err(|e| in_front("the PNG is incomplete", e))?;
    if read.is_none() || r.pos != w.len() { Err(SohError::new("the PNG must end with its IEND chunk")) } else { Ok(()) }
}

/// A palette slot as a caller gives it, checked.
fn slot_of(m: &Map) -> Result<Slot, SohError> {
    let id = field(m, "texLibId");
    let tex_lib_id = is_int(id, 0.0, 65535.0).ok_or_else(|| SohError::new(format!("a library texture id is 0 to 65535, not {}", js_text(id))))? as u16;
    let image = m.get("image");
    if image == Some(&Value::Null) && tex_lib_id >= LIBRARY_TEXTURE_COUNT {
        return Err(SohError::new(format!("the game's texture library has {LIBRARY_TEXTURE_COUNT} textures, ids 0 to {}; not {tex_lib_id}", LIBRARY_TEXTURE_COUNT - 1)));
    }
    let name = match m.get("imageName") {
        Some(Value::Null) => None,
        v => Some(v.and_then(units_of).ok_or_else(|| SohError::new("an image name must be text"))?.into()),
    };
    let image = match image {
        Some(Value::Null) => None,
        Some(Value::Bytes(png)) => {
            check_png(png)?;
            Some(Stored::new(png))
        }
        _ => return Err(SohError::new("the image must be a PNG")),
    };
    Ok(Slot { tex_lib_id, image, name })
}

/// The texture list after setPaletteSlot wrote slot `index`: a texture placed whole on the slot now stands for what the slot
/// stores (sourced from the slot, no source file), and a sheet's pieces leave it. A list derived from the .SoH needs nothing.
pub fn list_slot_written(c: &Arc<Companion>, index: u16) -> Arc<Companion> {
    let on = |t: &SurfaceTexture| t.place.is_some_and(|p| p.slot == index);
    let Some(s) = c.surface.as_ref().filter(|s| s.textures.iter().any(on)) else { return c.clone() };
    let one = |t: &SurfaceTexture| match t.place {
        Some(p) if p.slot == index && p.rect.is_some() => SurfaceTexture { place: None, ..t.clone() },
        Some(p) if p.slot == index => SurfaceTexture { source: TextureSource::Slot(index), pictures: None, game: None, no_source: true, ..t.clone() },
        _ => t.clone(),
    };
    let surface = SurfaceEntry { textures: Arc::new(s.textures.iter().map(one).collect()), ..(**s).clone() };
    Arc::new(Companion { surface: Some(Arc::new(surface)), ..(**c).clone() })
}

/// Every face shown with slot `s`, state meshes included (those of a body that doesn't decode aren't known).
fn faces_on(d: &Design, s: u8) -> Result<Vec<(&Mesh, u32)>, SohError> {
    let mut out: Vec<(&Mesh, u32)> = vec![];
    for p in d.parts.iter() {
        if p.kind() == PartKind::State && !decode_state_meshes(p).is_ok_and(|b| b.is_some()) {
            continue;
        }
        for m in p.meshes() {
            let on = (0..m.attrs.blocks()).map(|b| Ok(shown_slot(decode_face_attr(m.attrs.block(b))?.tex_index) == s)).collect::<Result<Vec<bool>, SohError>>()?;
            if on.contains(&true) {
                out.extend((0..m.faces()).filter(|f| on[m.attrs.block_of(*f)]).map(|f| (&**m, f)));
            }
        }
    }
    Ok(out)
}

/// `SetPaletteSlot` on a design, for the edits that build on it. None: the slot is so already.
pub fn set_palette_slot(d: &Arc<Design>, c: &Companion, index: f64, slot: &Slot) -> Result<Option<(Arc<Design>, ChangeEvent)>, SohError> {
    let at = palette_index(index)?;
    let h = &d.head.header;
    let cur = &h.slots[at];
    let bytes = |s: &Slot| s.image.as_ref().map(|i| i.png.clone());
    let same_image = match (bytes(cur), bytes(slot)) {
        (None, None) => true,
        (Some(a), Some(b)) => a.bytes == b.bytes,
        _ => false,
    };
    if cur.tex_lib_id == slot.tex_lib_id && cur.name == slot.name && same_image {
        return Ok(None);
    }
    let mut next = (**h).clone();
    next.slots[at] = slot.clone();
    let mut notes = vec![];
    if let Some(id) = clamped_slot(&next.slots, at) {
        notes.push(clamp_note_for(id, at, faces_on(d, at as u8)?.into_iter()));
    }
    // What list_slot_written does to them.
    for t in c.surface.iter().flat_map(|s| s.textures.iter()) {
        let Some(place) = t.place.filter(|p| usize::from(p.slot) == at && matches!(t.source, TextureSource::Stack(_))) else { continue };
        notes.push(if place.rect.is_some() || !has_image(slot) {
            format!("{} was painted in layers and is off slot {at} now; its layers stay with it on the texture list.", t.name)
        } else {
            format!(
                "{} was painted in layers and isn't any more: it shows what slot {at} holds now, and its layers show nowhere. Undo brings them back; Replace image would have started them over from the new picture.",
                t.name
            )
        });
    }
    Ok(Some((with_header(d, next)?, ChangeEvent::design(PartIds::default()).with_notes(notes))))
}

/// The texture list where a write to slot `at`, which held an image, takes textures off it: all of them when it holds no image now, the
/// pieces of a sheet when it holds another. Each keeps its picture, and what the slot shows now is listed on it. None where the write
/// only gives the one texture there another picture (`list_slot_written`).
fn left_slot(before: &State, after: &Arc<Design>, at: usize) -> Result<Option<(Arc<SurfaceEntry>, Vec<String>)>, SohError> {
    let (d, c) = (before.design(), before.companion());
    let [was, now] = [d, after].map(|d| &d.head.header.slots[at]);
    let bytes = |s: &Slot| s.image.as_ref().map(|i| i.png.clone());
    if !has_image(was) || bytes(was).zip(bytes(now)).is_some_and(|(a, b)| a.bytes == b.bytes) {
        return Ok(None);
    }
    let entry = surface_of(d, c)?;
    if has_image(now) && !placed_on(&entry, at as u16).any(|t| t.place.is_some_and(|p| p.rect.is_some())) {
        return Ok(None);
    }
    let off = image_gone("setPaletteSlot", d, c, &entry, at as u8, None)?;
    let notes = off.notes();
    let mut textures = (*off.entry.textures).clone();
    let unused = c.unused.as_ref().and_then(|u| u.surface.as_deref());
    let shown = surface_of(after, &empty_companion())?.textures.get(at).cloned();
    textures.extend(shown.map(|t| SurfaceTexture { id: next_texture_id(&off.entry, unused), ..t }));
    Ok(Some((Arc::new(SurfaceEntry { textures: Arc::new(textures), ..(*off.entry).clone() }), notes)))
}

fn palette_index(index: f64) -> Result<usize, SohError> {
    if index.fract() == 0.0 && index >= 0.0 && index < PALETTE_SIZE as f64 {
        return Ok(index as usize);
    }
    Err(SohError::new(format!("texture palette slots are numbered 0 to {}, not {}", PALETTE_SIZE - 1, to_js_string(index))))
}

/// Sets texture palette slot `index`: a library texture id (0 to LIBRARY_TEXTURE_COUNT - 1; with an image, which the game
/// shows instead, any 0 to 65535 is kept as given: the game reads TexLibId only for a slot with no image,
/// OpenShoresMain@5972fc2 src/lib/designer/spacecraft/appearance/auscpalettedlg.cpp:184-223, OpenShoresMain@5972fc2
/// src/lib/designer/core/audesignertexturewrap.cpp:435-466) and an optional PNG up to IMAGE_WRITE_LIMIT_PX (2048) each way,
/// the game's own limit (DESIGNER_IMAGE_LIMIT_PX): the game scales a larger image down to fit 2048 when it opens or finalizes
/// the design (format/header.rs).
pub struct SetPaletteSlot {
    pub index: f64,
    /// As the caller gave it.
    pub slot: Map,
}

impl Op for SetPaletteSlot {
    fn label(&self) -> String {
        format!("Change texture slot {}", to_js_string(self.index))
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let at = palette_index(self.index)?;
        Ok(match set_palette_slot(before.design(), before.companion(), self.index, &slot_of(&self.slot)?)? {
            None => Made::new(before.design().clone(), ChangeEvent::design(PartIds::default())),
            Some((design, told)) => match left_slot(before, &design, at)? {
                Some((entry, notes)) => Made::new(design, told.with_notes(notes)).recording(move |c, _| Ok(with_entry(&c, &entry))),
                None => Made::new(design, told).recording(move |c, _| Ok(list_slot_written(&c, at as u16))),
            },
        })
    }
}

// ------------------------------------------------------------------ reading them

/// `place` is what a refusal starts with: "can't place the operator of part 12 (Pilot Station)".
impl FromValue for OperatorPlace {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let Value::Obj(m) = v else { return Err(SohError::new(format!("{place}: the place must be {{ at?, facing? }}"))) };
        let extra: Vec<String> = m.iter().filter(|(k, _)| *k != "at" && *k != "facing").map(|(k, _)| format!("'{k}'")).collect();
        if !extra.is_empty() {
            return Err(SohError::new(format!("{place}: the place has no {}; it takes at and facing", extra.join(", "))));
        }
        let point = |v: &Value| <Vec3>::from_value(v, "").ok();
        let at = field(m, "at").map(|v| point(v).ok_or_else(|| SohError::new(format!("{place}: at must be a point [x, y, z] of finite numbers")))).transpose()?;
        let facing = match field(m, "facing") {
            None => None,
            Some(Value::Str(s)) if s == "screen" => Some(OperatorPlaceFacing::Screen),
            Some(v) => Some(OperatorPlaceFacing::Point(point(v).ok_or_else(|| SohError::new(format!("{place}: facing must be a direction [x, y, z] of finite numbers, or 'screen'")))?)),
        };
        Ok(OperatorPlace { at, facing })
    }
}

impl FromValue for FaceRef {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let bad = || SohError::new(format!("{place} must be a face {{ part, state?, face }}"));
        let Value::Obj(m) = v else { return Err(bad()) };
        let part = is_int(m.get("part"), 0.0, 65535.0).ok_or_else(bad)?;
        let face = is_int(m.get("face"), 0.0, f64::from(u32::MAX)).ok_or_else(bad)?;
        let state = field(m, "state").map(|v| is_int(Some(v), 0.0, 255.0).map(|x| StateId(x as u8)).ok_or_else(bad)).transpose()?;
        Ok(FaceRef { part: PartId(part as u16), state, face: face as u32 })
    }
}

/// `place` is what a refusal starts with.
impl FromValue for PartFlags {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        match v {
            Value::Obj(m) => part_flags(m, place),
            _ => Err(SohError::new(format!("{place}: flags is {{ hidden?, locked? }}, each true or false"))),
        }
    }
}

impl FromValue for AddLandingGearOpts {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        Ok(AddLandingGearOpts { group: read_field(plain::object(v, place)?, "group", place)? })
    }
}

/// `place` is what a refusal starts with.
impl FromValue for AttrPatch {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        match v {
            Value::Obj(m) => check_face_patch(m, place),
            _ => Err(SohError::new(format!("{place}: the attributes must be an object, as {{ texIndex: 2 }}"))),
        }
    }
}

impl FromValue for SetFaceAttributesOpts {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        Ok(SetFaceAttributesOpts { state: read_field(plain::object(v, place)?, "state", place)? })
    }
}

impl FromValue for ReplaceGeometryOpts {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        Ok(ReplaceGeometryOpts { state: read_field(plain::object(v, place)?, "state", place)? })
    }
}

impl FromValue for Slot {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        slot_of(plain::object(v, place)?)
    }
}

impl FromValue for SetDesignPropertiesPatch {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        let Value::Obj(m) = v else {
            return Err(SohError::new("the design properties to change must be an object: { name?, description?, structure?, streamlining?, landingOrientation?, orbitOrientation?, props? }"));
        };
        if let Some((k, _)) = m.iter().find(|(k, _)| !["name", "description", "structure", "streamlining", "landingOrientation", "orbitOrientation", "props"].iter().any(|n| k == n)) {
            return Err(SohError::new(format!("\"{k}\" is not a design property that can be changed; they are name, description, structure, streamlining, landingOrientation, orbitOrientation and props")));
        }
        let text = |k: &str| match field(m, k) {
            None => Ok(None),
            Some(Value::Null) => Ok(Some(None)),
            Some(v) => units_of(v).map(|u| Some(Some(QStr::from(u)))).ok_or_else(|| SohError::new(format!("a design {k} must be text"))),
        };
        let props = match field(m, "props") {
            Some(Value::Obj(p)) => Some(PropsChange::Fields(p.clone())),
            _ => None,
        };
        Ok(SetDesignPropertiesPatch {
            name: text("name")?,
            description: text("description")?,
            structure: field(m, "structure").cloned(),
            streamlining: field(m, "streamlining").cloned(),
            landing_orientation: field(m, "landingOrientation").cloned(),
            orbit_orientation: field(m, "orbitOrientation").cloned(),
            props,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::edits::SymmetrizePart;
    use crate::build::hull::symmetry::{Symmetry, SymmetrySpec};
    use crate::companion::{empty_companion, Axis};
    use crate::given::Twin;
    use crate::format::build::box_faces;
    use crate::format::design::{decode_design, encode_design};
    use crate::format::geometry::FaceListMode;
    use crate::format::part_types::MESH;
    use crate::model::edit::{run, Edit};
    use crate::model::testing::{design, plain};

    /// A ship that was saved and opened, by a game of today or an older one: its parts were read from a file.
    #[test]
    fn a_part_of_an_opened_ship_gets_a_twin() {
        for version in [0x11, 0x13] {
            let part = Arc::new(plain(1, MESH, version, PartBody::List { mesh: box_faces(&[1.0, 0.0, 0.0], &[2.0, 1.0, 1.0]), suffix: Arc::default() }));
            let opened = |d: &Arc<Design>| decode_design(&encode_design(d, FaceListMode::Old).unwrap()).unwrap();
            let s = State::new(opened(&design(vec![part])), empty_companion());
            assert_eq!(s.design().parts.held(PartId(1)).unwrap().read_version, Some(version));
            let sym = SymmetrySpec { axis: Some(Axis::X), at: Some(0.0), keep: Some(true), twin: Some(Twin::New) };
            let twin = SymmetrizePart { id: PartId(1), s: Symmetry { axis: Axis::X, k: 0, at: 0.0, keep: true, sgn: 1.0, twin: Some(Twin::New) }, sym };
            let after = run(&Edit::internal(Arc::new(twin)), &s, &mut Cx::default()).unwrap_or_else(|e| panic!("0x{version:x}: {}", e.message)).state;
            // And the ship with the twin in it is saved and opened again.
            let again = opened(after.design());
            let twin = again.parts.held(PartId(2)).unwrap();
            let x: Vec<f64> = twin.meshes().next().unwrap().shape.pos.view().iter().map(|p| p[0]).collect();
            assert!(x.iter().all(|x| (-2.0..=-1.0).contains(x)), "0x{version:x}: {x:?}");
        }
    }

    #[test]
    fn set_part_group_sets_updates_noops_clears_and_refuses_missing() {
        let q = |s: &str| -> QStr { s.encode_utf16().collect() };
        let part = Arc::new(plain(1, MESH, 0x13, PartBody::List { mesh: box_faces(&[0.0, 0.0, 0.0], &[1.0, 1.0, 1.0]), suffix: Arc::default() }));
        let d0 = design(vec![part]);

        let (d1, ev1) = set_part_group(&d0, PartId(1), Some(q("Bridge #osd1-status"))).unwrap();
        assert_eq!(ev1.ids.as_ref().unwrap().changed, vec![PartId(1)]);
        assert_eq!(d1.parts.held(PartId(1)).unwrap().header.group, Some(q("Bridge #osd1-status")));

        // Same value is a no-op.
        let (d2, ev2) = set_part_group(&d1, PartId(1), Some(q("Bridge #osd1-status"))).unwrap();
        assert_eq!(d2.rev, d1.rev);
        assert!(ev2.ids.as_ref().is_none_or(|i| i.added.is_empty() && i.removed.is_empty() && i.changed.is_empty()));

        // Update value.
        let (d3, _) = set_part_group(&d1, PartId(1), Some(q("Bridge #osm1-anim-spin-z-s60"))).unwrap();
        assert_eq!(d3.parts.held(PartId(1)).unwrap().header.group, Some(q("Bridge #osm1-anim-spin-z-s60")));

        // Empty string clears to None.
        let (d4, _) = set_part_group(&d3, PartId(1), Some(q(""))).unwrap();
        assert_eq!(d4.parts.held(PartId(1)).unwrap().header.group, None);

        // Clearing None again is a no-op.
        let (d5, _) = set_part_group(&d4, PartId(1), None).unwrap();
        assert_eq!(d5.rev, d4.rev);

        // Unknown part refused.
        let err = set_part_group(&d0, PartId(99), Some(q("x"))).err().unwrap();
        assert!(err.message.contains("99"), "{}", err.message);
    }
}
