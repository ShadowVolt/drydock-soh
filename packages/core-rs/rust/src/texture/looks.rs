// SPDX-License-Identifier: MIT
//! Face looks (texture/looks.ts): effect UVs (setEffectUV) and the named looks of knowledge/textures.rs (applyLook). Faces
//! an edit doesn't touch stay as they are, and those it does keep their mapping hints. Effect UVs are per vertex (AuScPoint
//! m_EffTx/m_EffTy, OpenShoresMain@5972fc2 src/lib/math/auscface.h:479-532), separate from the surface UVs, and place the
//! 32 px effect frame (OpenShoresMain@5972fc2 src/lib/graphics/augleffects.cpp:439-653) on the face.

use crate::format::binary::QColor;
use crate::format::clamp::FaceOf;
use crate::format::errors::SohError;
use crate::build::fresh_look::is_plain;
use crate::format::geometry::{decode_face_attr, encode_face_attr};
use crate::given::MeshFace;
use crate::js::jsnum::{js_max, js_min, js_round, to_js_string};
use crate::js::map::JsSet;
use crate::knowledge::textures::{looks, LookEffectUV, LookName, LookSurfaceUV, SIGN_BACKING_GAP_FT};
use crate::mesh::{Columns, Mesh, MeshBuilder};
use crate::model::args::{quoted, FromValue};
use crate::model::commands::{with_effect_uv, write_mesh_faces, MeshFaces};
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use crate::texture::charts::face_geom;
use crate::texture::uv::{faces_behind, resolve_selection, FacesBehindItem, UvSelection, UvSelectionInclude};
use crate::vec3::{cross, dot, length, sub, Vec2, Vec3};
use crate::wire::Value;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("setEffectUV", |a, _| {
        let mode = a.typed(1, "mode")?;
        Ok(Arc::new(SetEffectUV { sel: crate::texture::uv::given_selection(a.value(0)?), mode }))
    });
    makers.add("applyLook", |a, _| {
        let look: Value = a.typed(1, "look")?;
        let what = format!("can't apply the look {}", quoted(Some(&look)));
        let named = if let Value::Str(s) = &look { LookName::from_name(s) } else { None };
        let look = named.ok_or_else(|| {
            let all: Vec<String> = looks().keys().map(|k| format!("'{}'", k.name())).collect();
            SohError::new(format!("{what}: the looks are {}", all.join(", ")))
        })?;
        Ok(Arc::new(ApplyLook { sel: crate::texture::uv::given_selection(a.value(0)?), look }))
    });
}

const LAY_OUT: &str = "can't lay out effect UVs";

/// A face's paint where a look gives paint to a face that has none: white, as QColor stores it (spec Rgb, 16-bit
/// channels).
const WHITE: QColor = QColor { spec: 1, a: 0xffff, r: 0xffff, g: 0xffff, b: 0xffff, pad: 0 };

named! {
    /// How setEffectUV lays effect UVs: 'frame', each face over the whole frame; 'flat', every vertex (0, 0), one texel.
    pub enum EffectUvMode {
        Frame = "frame",
        Flat = "flat",
    }
}

/// Effect UVs that put the whole frame, [0, 1] both ways, over a face, a corner each: u along its longest edge, v across it
/// in its plane. (0, 0) everywhere for a face with no area.
fn frame_uvs((m, f): FaceOf<'_>) -> Vec<Vec2> {
    let g = face_geom((m, f));
    let n = &g.normal;
    let pos = m.shape.pos.view();
    let (mut best, mut best_len) = ([0.0; 3], 0.0);
    for t in pos.tris_of(m.tris(f)) {
        for k in 0..3 {
            let e = sub(t[(k + 1) % 3], t[k]);
            let l = length(&e);
            if l > best_len {
                (best, best_len) = (e, l);
            }
        }
    }
    if !(best_len > 0.0 && g.area > 0.0) {
        return vec![[0.0, 0.0]; m.corners(f).len()];
    }
    // The edge put into the face's plane, then the in-plane direction across it.
    let off = dot(&best, n);
    let along = sub(&best, &[n[0] * off, n[1] * off, n[2] * off]);
    let la = length(&along);
    let u: Vec3 = if la > 0.0 { along.map(|x| x / la) } else { best.map(|x| x / best_len) };
    let v = cross(n, &u);
    let mut pts: Vec<Vec2> = pos.iter_of(m.corners(f)).map(|p| [dot(p, &u), dot(p, &v)]).collect();
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in &pts {
        for k in 0..2 {
            lo[k] = js_min(lo[k], p[k]);
            hi[k] = js_max(hi[k], p[k]);
        }
    }
    for p in &mut pts {
        for k in 0..2 {
            let size = hi[k] - lo[k];
            p[k] = if size > 0.0 { (p[k] - lo[k]) / size } else { 0.0 };
        }
    }
    pts
}

/// The trailers that change when these faces (ascending) have their effect UVs laid out by `mode`.
fn effect_trailers(m: &Mesh, faces: &[u32], mode: EffectUvMode) -> Vec<(u32, Vec<u8>)> {
    let lay = |f: &u32| {
        let uvs = if mode == EffectUvMode::Frame { frame_uvs((m, *f)) } else { vec![[0.0, 0.0]; m.corners(*f).len()] };
        m.corners(*f).zip(uvs).filter_map(|(c, uv)| Some((c, with_effect_uv(m.trailer(c), &uv)?))).collect::<Vec<_>>()
    };
    faces.iter().flat_map(lay).collect()
}

fn set_trailers(c: &mut Columns, new: &[(u32, Vec<u8>)]) {
    if !new.is_empty() {
        c.set_trailers(new.iter().map(|(k, t)| (*k, &t[..])));
    }
}

/// `m` with these faces' effect UVs (ascending) laid out by `mode`.
pub(crate) fn mesh_with_effect_uvs(m: &Arc<Mesh>, faces: &[u32], mode: EffectUvMode) -> Arc<Mesh> {
    let mut c = Columns::of(m);
    set_trailers(&mut c, &effect_trailers(m, faces, mode));
    c.finish(Some(m))
}

/// `f` with its effect UVs laid out by `mode`.
pub fn with_effect_uvs((m, f): FaceOf<'_>, mode: EffectUvMode) -> Result<MeshFace, SohError> {
    let mut b = MeshBuilder::new(m.tris(f).len(), 1);
    b.copy_face(m, f);
    Ok(MeshFace { mesh: mesh_with_effect_uvs(&b.finish(None), &[0], mode), face: 0 })
}

/// A whole part means all its faces here (the UV tools' defaults skip effect and overlay faces, which looks are for).
pub fn all_faces(sel: &[UvSelection]) -> Vec<UvSelection> {
    sel.iter().map(|s| UvSelection { include: s.include.or(Some(UvSelectionInclude::All)), ..s.clone() }).collect()
}

/// setEffectUV(faces, mode): lays out the faces' effect UVs. 'frame' maps each face onto the whole effect frame (as
/// Normandy's light strips do); 'flat' sets every vertex to (0, 0), so the face shows one texel of each frame, an even
/// color. Surface UVs and attributes stay. A whole part takes all its faces.
#[derive(Clone)]
pub struct SetEffectUV {
    pub sel: Vec<UvSelection>,
    pub mode: EffectUvMode,
}

impl Op for SetEffectUV {
    fn label(&self) -> String {
        "Lay out effect UVs".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let d = before.design();
        let writes: Vec<MeshFaces> = resolve_selection(d, &all_faces(&self.sel), LAY_OUT)?
            .into_iter()
            .filter(|m| !m.picked.is_empty())
            .map(|m| MeshFaces { part: m.part, state: m.state, faces: mesh_with_effect_uvs(&m.faces, &m.picked, self.mode) })
            .collect();
        let r = write_mesh_faces(d, &writes)?;
        Ok(Made::new(r.design, r.change))
    }
}

/// applyLook(faces, look): gives the faces one of the named looks (knowledge/textures.rs): its face attributes, and its
/// effect and surface UVs. What the look doesn't name stays. A whole part takes all its faces.
#[derive(Clone)]
pub struct ApplyLook {
    pub sel: Vec<UvSelection>,
    pub look: LookName,
}

impl Op for ApplyLook {
    fn label(&self) -> String {
        format!("Apply the {} look", self.look.name())
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let d = before.design();
        let what = format!("can't apply the look {}", quoted(Some(&Value::Str(self.look.name().to_owned()))));
        let spec = looks().get(&self.look).ok_or_else(|| SohError::new(format!("{what}: there is no such look")))?;
        let meshes = resolve_selection(d, &all_faces(&self.sel), &what)?;
        let mut notes = vec![];
        if self.look == LookName::AnimatedSign {
            let items: Vec<FacesBehindItem> = meshes.iter().flat_map(|m| m.picked.iter().map(|i| FacesBehindItem { part: m.part, face: MeshFace { mesh: m.faces.clone(), face: *i } })).collect();
            let behind = faces_behind(d, &items, SIGN_BACKING_GAP_FT)?;
            let bare: JsSet<_> = items.iter().zip(behind).filter(|(_, behind)| !behind).map(|(i, _)| i.part).collect();
            for p in bare.iter() {
                notes.push(format!(
                    "part {p}: no face lies within {} ft behind its sign faces; the animated sign wants a white face there, which shows through its 0.8 opacity and brightens it",
                    to_js_string(SIGN_BACKING_GAP_FT)
                ));
            }
        }
        let sets = spec.opacity.is_some() || spec.self_illumination.is_some() || spec.surface_effect.is_some() || spec.paint_alpha.is_some();
        let mut writes = vec![];
        for m in meshes.iter().filter(|m| !m.picked.is_empty()) {
            let mut c = Columns::of(&m.faces);
            if sets {
                let mut attrs = Vec::with_capacity(m.picked.len());
                for i in &m.picked {
                    let mut a = decode_face_attr(m.faces.attr(*i))?;
                    a.opacity = spec.opacity.map(|x| x as f32).or(a.opacity);
                    a.self_illumination = spec.self_illumination.map(|x| x as f32).or(a.self_illumination);
                    a.surface_effect = spec.surface_effect.or(a.surface_effect);
                    // The face's own paint color kept (white where it has none), at the look's alpha.
                    if let Some(alpha) = spec.paint_alpha {
                        a.paint = Some(QColor { a: js_round(alpha * 65535.0) as u16, ..a.paint.filter(|_| !is_plain(&a)).unwrap_or(WHITE) });
                    }
                    attrs.push((*i, encode_face_attr(&a)));
                }
                c.set_attrs(attrs.iter().map(|(f, a)| (*f, &a[..])));
            }
            if let Some(e) = spec.effect_uv {
                let mode = if e == LookEffectUV::Frame { EffectUvMode::Frame } else { EffectUvMode::Flat };
                set_trailers(&mut c, &effect_trailers(&m.faces, &m.picked, mode));
            }
            if spec.surface_uv == Some(LookSurfaceUV::Zero) {
                let uv = &m.faces.uv;
                c.uv = uv.set(m.picked.iter().flat_map(|f| m.faces.corners(*f)).filter(|k| uv.at(*k) != [0.0, 0.0]).map(|k| (k, [0.0, 0.0])));
            }
            writes.push(MeshFaces { part: m.part, state: m.state, faces: c.finish(Some(&m.faces)) });
        }
        let r = write_mesh_faces(d, &writes)?;
        Ok(Made::new(r.design, r.change.with_notes(notes)))
    }
}

impl FromValue for EffectUvMode {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        let mode = if let Value::Str(s) = v { EffectUvMode::from_name(s) } else { None };
        mode.ok_or_else(|| SohError::new(format!("{LAY_OUT}: the mode must be 'frame' (the whole effect frame over each face) or 'flat' (one texel)")))
    }
}
