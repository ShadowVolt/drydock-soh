// SPDX-License-Identifier: MIT
//! What the companion keeps of a part follows the part when it is moved whole (model/symmetry-follow.ts), as Blender's
//! mirror plane follows its object. A turn that leaves a live symmetry plane at a slant turns the part's symmetry off (the
//! runner says so); for linked copies, which share theirs, either is refused.

use crate::companion::doors::follow_door_records;
use crate::companion::drawings::follow_drawings;
use crate::companion::folding::follow_folding;
use crate::companion::links::{follow_links, group_key_of, link_copies, linkable};
use crate::companion::placed_props::{follow_copies, follow_placed, placed_link_refusal, placed_of};
use crate::companion::prop_library::follow_prop_frames;
use crate::companion::rooms::follow_rooms;
use crate::companion::surface_sheets::follow_sheets;
use crate::companion::surface_uv_follow::follow_surface_uv;
use crate::companion::{Axis, Companion, IdMap, LinkGroup, LiveSymmetry, Rec};
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::js::jsnum::js_max;
use crate::model::body_common::describe_part;
use crate::model::commands::{copied, duplicate_part};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::{apply_point, determinant3, identity, invert_affine, multiply, Mat4};
use crate::vec3::{cross, dot, length, sub, unit_recip_or_zero as unit, Vec3};
use crate::planned::Makers;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("duplicateLinked", |a, _| Ok(Arc::new(DuplicateLinked { id: a.id(0)?, m: a.optional_matrix(1)? })));
}

/// Where `s` goes when its part is moved by `m`: the plane square to an axis again, or None when `m` leaves it at a slant, or skews the part so that its halves no longer mirror each other across one.
pub fn follow_plane(s: &LiveSymmetry, m: &Mat4) -> Option<LiveSymmetry> {
    let a = s.axis as usize;
    let at = |r: usize, c: usize| m[r * 4 + c];
    let scale = (0..3).flat_map(|r| (0..3).map(move |c| (r, c))).fold(0.0, |x, (r, c)| js_max(x, at(r, c).abs()));
    // How far from square a moved plane may be: rounding only.
    let tol = scale * 1e-9;
    // A point and its mirror differ along the axis; after the move they differ along the matrix's column for it, which must
    // lie along one axis k, and the plane's own two directions must have nothing along k.
    let k = (0..3).find(|r| at(*r, a).abs() > tol)?;
    if (0..3).any(|i| i != k && at(i, a).abs() > tol) || (0..3).any(|c| c != a && at(k, c).abs() > tol) {
        return None;
    }
    let place = at(k, a) * s.at + at(k, 3) + 0.0;
    Some(LiveSymmetry { axis: [Axis::X, Axis::Y, Axis::Z][k], at: place, keep_positive: s.keep_positive == (at(k, a) > 0.0) })
}

fn with_symmetry(c: &Arc<Companion>, s: Option<IdMap<LiveSymmetry>>) -> Arc<Companion> {
    s.map_or_else(|| c.clone(), |s| Arc::new(Companion { symmetry: Arc::new(s), ..(**c).clone() }))
}

fn set(rec: &mut IdMap<LiveSymmetry>, id: PartId, s: Option<LiveSymmetry>) {
    match s {
        Some(s) => rec.insert(id, s),
        None => rec.remove(&id),
    };
}

/// The companion with the live symmetry of the parts `ids` moved by `m`, an entry left at a slant dropped.
pub fn follow_symmetry(c: &Arc<Companion>, ids: &[PartId], m: &Mat4) -> Arc<Companion> {
    let mut out: Option<IdMap<LiveSymmetry>> = None;
    for id in ids {
        let Some(was) = c.symmetry.get(id) else { continue };
        let now = follow_plane(was, m);
        if now != Some(*was) {
            set(out.get_or_insert_with(|| (*c.symmetry).clone()), *id, now);
        }
    }
    with_symmetry(c, out)
}

/// The companion with the stored corners of the hidden faces of parts `ids` moved by `m`, as the parts' own corners are.
pub fn follow_hidden_faces(c: &Arc<Companion>, ids: &[PartId], m: &Mat4) -> Arc<Companion> {
    if !ids.iter().any(|id| c.hidden_faces.contains_key(id)) {
        return c.clone();
    }
    let mut hidden = (*c.hidden_faces).clone();
    for id in ids {
        if let Some(was) = c.hidden_faces.get(id) {
            hidden.insert(*id, was.iter().map(|f| f.iter().map(|p| apply_point(m, p)).collect()).collect());
        }
    }
    Arc::new(Companion { hidden_faces: Arc::new(hidden), ..(**c).clone() })
}

/// Whether every element of `m` is within `1e-6` of the identity matrix.
pub fn is_near_identity(m: &Mat4) -> bool {
    let id = identity();
    m.iter().zip(&id).all(|(a, b)| (a - b).abs() <= 1e-6)
}

/// Pure right-handed orthonormal rotation extracted from the upper-left 3x3 of `m` (zero translation).
/// Scale and skew are removed via Gram-Schmidt; if `det(m) < 0` (mirror), column 0 is negated so the
/// resulting basis stays right-handed. Returns exact identity when within `1e-6` of identity.
pub fn pure_rotation(m: &Mat4) -> Mat4 {
    let col = |j: usize| -> Vec3 { [m[j], m[4 + j], m[8 + j]] };
    let mut c0 = col(0);
    let c1 = col(1);
    if determinant3(m) < 0.0 {
        c0 = [-c0[0], -c0[1], -c0[2]];
    }
    if length(&c0) <= 1e-12 {
        return identity();
    }
    let u0 = unit(&c0);
    let proj = dot(&c1, &u0);
    let r1 = sub(&c1, &[u0[0] * proj, u0[1] * proj, u0[2] * proj]);
    let u1 = if length(&r1) <= 1e-12 {
        // Fallback perpendicular axis when column 1 is parallel to column 0.
        let seed = if u0[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        let sp = dot(&seed, &u0);
        let sr = sub(&seed, &[u0[0] * sp, u0[1] * sp, u0[2] * sp]);
        if length(&sr) <= 1e-12 { return identity(); }
        unit(&sr)
    } else {
        unit(&r1)
    };
    let u2 = cross(&u0, &u1);
    let out = [
        u0[0], u1[0], u2[0], 0.0,
        u0[1], u1[1], u2[1], 0.0,
        u0[2], u1[2], u2[2], 0.0,
        0.0, 0.0, 0.0, 1.0,
    ];
    if is_near_identity(&out) { identity() } else { out }
}

/// Updates `Companion.frames` for the parts `ids` transformed by `m`. Pure translations and positive
/// scales leave existing frames untouched; rotations compose as `pure_rotation(R * prev)` and prune
/// when returning within `1e-6` of identity.
pub fn follow_frames(c: &Arc<Companion>, ids: &[PartId], m: &Mat4) -> Arc<Companion> {
    let r = pure_rotation(m);
    if determinant3(m) >= 0.0 && is_near_identity(&r) {
        return c.clone();
    }
    let mut frames: Option<IdMap<Mat4>> = None;
    for id in ids {
        let prev = c.frames.get(id).copied().unwrap_or_else(identity);
        let next = pure_rotation(&multiply(m, &prev));
        if is_near_identity(&next) {
            if c.frames.contains_key(id) {
                frames.get_or_insert_with(|| (*c.frames).clone()).remove(id);
            }
        } else if c.frames.get(id) != Some(&next) {
            frames.get_or_insert_with(|| (*c.frames).clone()).insert(*id, next);
        }
    }
    frames.map_or_else(|| c.clone(), |f| Arc::new(Companion { frames: Arc::new(f), ..(**c).clone() }))
}

/// The companion with the parts `ids` moved whole by `m`: their live symmetry planes, their local orientation frames, their placements among linked copies, their hidden faces' corners, their door records, how their gear folds, their drawings, their UV marks, the frames of props and the placements of placed parts, and the rooms record. `c` itself when nothing changes.
pub fn follow_parts(c: &Arc<Companion>, ids: &[PartId], m: &Mat4) -> Result<Arc<Companion>, SohError> {
    let mut s = follow_frames(&follow_hidden_faces(&follow_symmetry(c, ids, m), ids, m), ids, m);
    s = follow_surface_uv(&follow_folding(&follow_door_records(&s, ids, m)?, ids, m), ids, m)?;
    // Marks and panel lines among them.
    s = follow_drawings(&follow_sheets(&s, ids, m), ids, m);
    let links = follow_links(&c.links, ids, m);
    let library = c.library.as_ref().map(|l| follow_prop_frames(l, ids, m));
    let props = c.props.as_ref().map(|p| follow_placed(p, ids, m));
    let next = Companion { links, library, props, ..(*s).clone() };
    if !crate::companion::changed_keys(&s, &next).is_empty() {
        s = Arc::new(next);
    }
    let rooms = crate::interior::canopy::follow_windows(&follow_rooms(&s, ids, m)?, ids, m)?;
    Ok(follow_copies(&s, rooms, ids, m))
}

/// The companion with each linked copy in `copies` ({ id, m }: made from part `source` moved by `m`) given `source`'s live symmetry moved by `m`, or none when `source` has none.
pub fn copy_symmetry(c: &Arc<Companion>, source: PartId, copies: &[(PartId, Mat4)]) -> Result<Arc<Companion>, SohError> {
    let from = c.symmetry.get(&source);
    let mut out: Option<IdMap<LiveSymmetry>> = None;
    for (id, m) in copies {
        let s = from.and_then(|s| follow_plane(s, m));
        if from.is_some() && s.is_none() {
            return Err(SohError::new(format!("can't make a linked copy of part {source} placed that way while it is kept symmetric: the copy's mirror plane would be at a slant. Turn its symmetry off first, or place the copy with a quarter or half turn")));
        }
        if s.is_some() || c.symmetry.contains_key(id) {
            set(out.get_or_insert_with(|| (*c.symmetry).clone()), *id, s);
        }
    }
    Ok(with_symmetry(c, out))
}

/// The live symmetry of every member of part `part`'s group of linked copies after `sym` is set on `part` (null turns it off): each member's plane is `sym` moved by M_member·M_part⁻¹. None when `part` isn't a linked copy.
pub fn group_symmetry(symmetry: &IdMap<LiveSymmetry>, links: &Arc<Rec<LinkGroup>>, part: PartId, sym: Option<&LiveSymmetry>) -> Result<Option<IdMap<LiveSymmetry>>, SohError> {
    let Some(g) = group_key_of(links, part).and_then(|k| links.get(&k)) else { return Ok(None) };
    let Some(own) = g.parts.iter().find(|p| p.id == part) else { return Ok(None) };
    let inv = invert_affine(&own.matrix)?;
    let mut out = symmetry.clone();
    for p in &g.parts {
        let s = sym.and_then(|s| if p.id == part { Some(*s) } else { follow_plane(s, &multiply(&p.matrix, &inv)) });
        if sym.is_some() && s.is_none() {
            return Err(SohError::new(format!("can't keep part {part} symmetric: part {part} and its linked copy part {0} are turned at an angle to each other, so one of their mirror planes would be at a slant. Unlink part {0} first", p.id)));
        }
        set(&mut out, p.id, s);
    }
    Ok(Some(out))
}

/// Copies a part and links the copy with it, so a change of one can go to both (api/index.ts duplicateLinkedCommand).
#[derive(Clone)]
pub struct DuplicateLinked {
    pub id: PartId,
    pub m: Option<Mat4>,
}

impl Op for DuplicateLinked {
    fn label(&self) -> String {
        format!("Duplicate linked part {}", self.id)
    }

    fn copies(&self) -> Option<PartId> {
        Some(self.id)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (d, id) = (before.design(), self.id);
        // A placed prop's part stays out of linked groups: the prop is placed again instead.
        if placed_of(before.companion(), id).is_some() {
            return Err(SohError::new(placed_link_refusal(id)));
        }
        if let Some(p) = d.parts.held(id).filter(|_| !linkable(d, id)) {
            return Err(SohError::new(format!("can't make a linked copy of {}: only Hull and Mesh parts can be linked copies; use duplicatePart for a copy of its own", describe_part(p))));
        }
        let (design, told) = duplicate_part(d, id, self.m.as_ref())?;
        let added = told.ids.as_ref().and_then(|ids| ids.added.first().copied());
        let from = copied(&told, id, self.m.as_ref());
        Ok(Made::new(design, told).made_from(from).recording(move |c, _| {
            let Some(added) = added else { return Ok(c) };
            let m = self.m.unwrap_or_else(identity);
            let mut next = Arc::new(Companion { links: link_copies(&c.links, id, &[(added, m)]), ..(*c).clone() });
            if let Some(prev) = next.frames.get(&id).copied() {
                let combined = pure_rotation(&multiply(&m, &prev));
                if !is_near_identity(&combined) {
                    let mut frames = (*next.frames).clone();
                    frames.insert(added, combined);
                    next = Arc::new(Companion { frames: Arc::new(frames), ..(*next).clone() });
                }
            }
            copy_symmetry(&next, id, &[(added, m)])
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::companion::text::{read_companion, write_companion};
    use crate::model::change::Who;
    use crate::model::document::DesignDocument;
    use crate::model::edit::{Budget, Command, Edit};
    use crate::model::mat4::{rotation, scaling, translation};
    use crate::model::op_table::Side;
    use crate::wire::Value;

    fn hull_doc() -> DesignDocument {
        let mut doc = DesignDocument::new(crate::format::new_design::new_design(crate::format::design::DesignType::Spacecraft, None).unwrap(), None).unwrap();
        let mut faces = crate::js::json::Map::new();
        let mut shape = crate::js::json::Map::new();
        shape.insert("shape".to_owned(), Value::Str("box".to_owned()));
        shape.insert("args".to_owned(), Value::List(vec![
            Value::List(vec![Value::Num(-1.0), Value::Num(-1.0), Value::Num(-1.0)]),
            Value::List(vec![Value::Num(1.0), Value::Num(1.0), Value::Num(1.0)]),
        ]));
        faces.insert("shapes".to_owned(), Value::List(vec![Value::Obj(shape)]));
        let mut opts = crate::js::json::Map::new();
        opts.insert("faces".to_owned(), Value::Obj(faces));
        run_edit(&mut doc, "addPartOfType", vec![Value::Str("Hull".to_owned()), Value::Obj(opts)]);
        doc
    }

    fn run_edit(d: &mut DesignDocument, op: &str, args: Vec<Value>) {
        let mut m = crate::js::json::Map::new();
        m.insert("op".to_owned(), Value::Str(op.to_owned()));
        m.insert("args".to_owned(), Value::List(args));
        let cmd = Command::one(Edit::read(Value::Obj(m), Side::Design, &mut Budget::default()).unwrap());
        d.apply(&cmd, Who::USER, &mut Cx::default()).unwrap();
    }

    fn mat_val(m: &Mat4) -> Value {
        Value::List(m.iter().copied().map(Value::Num).collect())
    }

    #[test]
    fn frames_tracks_rotation_and_prunes_on_return_to_identity() {
        let mut d = hull_doc();
        let r_pos = rotation(&[0.0, 1.0, 0.0], 35.0).unwrap();
        let r_neg = rotation(&[0.0, 1.0, 0.0], -35.0).unwrap();
        run_edit(&mut d, "transformParts", vec![Value::List(vec![Value::Num(1.0)]), mat_val(&r_pos)]);
        let f = d.companion().frames.get(&PartId(1)).copied().expect("frame recorded on rotation");
        assert!(!is_near_identity(&f));
        assert!(determinant3(&f) > 0.999);
        assert_eq!([f[3], f[7], f[11]], [0.0, 0.0, 0.0]);
        run_edit(&mut d, "transformParts", vec![Value::List(vec![Value::Num(1.0)]), mat_val(&r_neg)]);
        assert!(d.companion().frames.is_empty(), "frame pruned when rotated back to identity");
    }

    #[test]
    fn frames_ignores_pure_translation_and_scale_and_stays_right_handed_on_mirror() {
        let mut d = hull_doc();
        let t = translation(&[5.0, -3.0, 2.0]);
        let s = scaling(&[2.0, 0.5, 3.0]);
        run_edit(&mut d, "transformParts", vec![Value::List(vec![Value::Num(1.0)]), mat_val(&t)]);
        run_edit(&mut d, "transformParts", vec![Value::List(vec![Value::Num(1.0)]), mat_val(&s)]);
        assert!(d.companion().frames.is_empty());

        let mir = scaling(&[-1.0, 1.0, 1.0]);
        let r = rotation(&[0.0, 0.0, 1.0], 45.0).unwrap();
        run_edit(&mut d, "transformParts", vec![Value::List(vec![Value::Num(1.0)]), mat_val(&mir)]);
        run_edit(&mut d, "transformParts", vec![Value::List(vec![Value::Num(1.0)]), mat_val(&r)]);
        let f = d.companion().frames.get(&PartId(1)).copied().expect("frame recorded after mirror+rotate");
        assert!(determinant3(&f) > 0.999);
    }

    #[test]
    fn frames_copies_on_duplicate_and_separate_and_prunes_on_delete() {
        let mut d = hull_doc();
        let empty_json = write_companion(d.companion()).unwrap();
        assert!(!empty_json.contains("\"frames\""), "empty frames must be omitted from JSON");

        let r = rotation(&[0.0, 1.0, 0.0], 30.0).unwrap();
        run_edit(&mut d, "transformParts", vec![Value::List(vec![Value::Num(1.0)]), mat_val(&r)]);
        let f1 = d.companion().frames.get(&PartId(1)).copied().expect("part 1 frame");

        let saved = write_companion(d.companion()).unwrap();
        assert!(saved.contains("\"frames\""));
        let reloaded = read_companion(&saved).unwrap();
        assert_eq!(reloaded.frames.get(&PartId(1)).copied(), Some(f1));

        run_edit(&mut d, "duplicatePart", vec![Value::Num(1.0)]);
        assert_eq!(d.companion().frames.get(&PartId(2)).copied(), Some(f1), "duplicate copies frame");

        run_edit(&mut d, "deletePart", vec![Value::Num(1.0)]);
        assert!(!d.companion().frames.contains_key(&PartId(1)), "delete prunes frame");
        assert_eq!(d.companion().frames.get(&PartId(2)).copied(), Some(f1));
    }
}
