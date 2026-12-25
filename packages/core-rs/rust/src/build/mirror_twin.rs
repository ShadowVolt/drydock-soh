// SPDX-License-Identifier: MIT
//! A part's copy on the other side whose pictures read right. A mirrored copy shows its texture mirrored; the UVs are turned over once
//! more, so writing runs the right way again.

use crate::companion::surface::surface_of;
use crate::companion::surface_sheets::{mark_of, with_mark, MarkEntry};
use crate::companion::{Axis, Companion, PendingSeam, SurfaceEntry, UvLayer};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::given::MeshFace;
use crate::js::jsnum::{js_max, js_min, to_js_string};
use crate::js::map::JsMap;
use crate::model::args::{field, FromValue};
use crate::model::commands::DuplicatePart;
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::{identity, Mat4};
use crate::planned::Makers;
use crate::texture::islands::{islands_of, IslandsOfO};
use crate::texture::pack_islands::{extent_of, region_of};
use crate::texture::sheets::steps::Steps;
use crate::texture::sheets::strips_edit::PutFaces;
use crate::texture::surface_state::{meshes_of, slot_of_face, FaceAt, WriteFacesChange};
use crate::texture::uv::MeshSelection;
use crate::texture::uv_edits::{seams_of, uvs_on};
use crate::vec3::{cross, length_hypot, sub, Vec2};
use crate::wire::Value;
use std::collections::BTreeSet;
use std::sync::Arc;

pub fn register(makers: &mut Makers) {
    makers.own("mirrorTwin", |a, _| Ok(Arc::new(MirrorTwin { part: a.id(0)?, o: a.typed_or_default(1, "opts")? })));
}

const TWIN: &str = "can't make the mirror copy";

/// `why` without its full stop.
fn refuse(why: impl std::fmt::Display) -> SohError {
    SohError::new(format!("{TWIN}: {why}. Nothing was changed."))
}

#[derive(Clone, Copy, Default)]
pub struct MirrorTwinOptions {
    pub axis: Option<Axis>,
    pub at: Option<f64>,
}

/// mirrorTwin(part, { axis?, at? }): a copy of the part across a plane, in every state it has, whose pictures read right, as one step. The
/// plane is square to `axis` at `at` feet: left out, the one the part is kept symmetric about, or the only one the ship has; with an axis
/// alone, that of the live symmetry on it, else the ship's middle (0). On a texture that repeats every U is turned over about 0, so
/// strips keep their rows; on a picture each island turns over within its own box, and a mark, which is one picture whatever its faces are
/// cut into, as a whole. Effect UVs stay. A mark and its copy are each other's
/// twins, unless the mark has one already.
#[derive(Clone)]
pub struct MirrorTwin {
    pub part: PartId,
    pub o: MirrorTwinOptions,
}

impl MirrorTwin {
    fn plane(&self, c: &Companion) -> Result<(Axis, f64), SohError> {
        let own = c.symmetry.get(&self.part).map(|s| (s.axis, s.at));
        let mut all = c.symmetry.values().map(|s| (s.axis, s.at)).filter(|s| self.o.axis.is_none_or(|a| a == s.0));
        let only = all.next().filter(|one| all.all(|s| s == *one));
        let live = own.filter(|s| self.o.axis.is_none_or(|a| a == s.0)).or(only);
        match (self.o.axis, live) {
            (Some(axis), live) => Ok((axis, self.o.at.or(live.map(|l| l.1)).unwrap_or(0.0))),
            (None, Some((axis, at))) => Ok((axis, self.o.at.unwrap_or(at))),
            (None, None) => Err(refuse("the part isn't kept symmetric about a plane, so give one: axis 'x', 'y' or 'z', and at, its place on that axis in feet")),
        }
    }
}

/// The mirror about the plane square to `axis` at `at`.
fn mirror(axis: Axis, at: f64) -> Mat4 {
    let k = axis as usize;
    let mut m = identity();
    m[k * 4 + k] = -1.0;
    m[k * 4 + 3] = 2.0 * at;
    m
}

/// Whether an island lies on its side on its picture: its V runs level on the part and its U up. Turned over in U its writing would then
/// stand on its head, so it is turned over in V.
fn on_its_side(faces: &[(FaceAt, Vec<Vec2>)]) -> bool {
    let (mut up_u, mut up_v, mut all) = (0.0, 0.0, 0.0);
    for (x, uvs) in faces {
        let pos = x.f.mesh.shape.pos.view();
        for (t, uv) in x.f.mesh.tris(x.face).zip(uvs.as_chunks::<3>().0) {
            let [a, b, c] = pos.tri(t);
            let (e, g) = (sub(b, a), sub(c, a));
            let ([u1, v1], [u2, v2]) = ([uv[1][0] - uv[0][0], uv[1][1] - uv[0][1]], [uv[2][0] - uv[0][0], uv[2][1] - uv[0][1]]);
            let det = u1 * v2 - u2 * v1;
            if det.abs() < 1e-12 {
                continue;
            }
            let area = length_hypot(&cross(&e, &g));
            // How steeply a step of U, or of V, climbs on the part.
            let climbs = |i: f64, j: f64| {
                let way = [0, 1, 2].map(|k: usize| (e[k] * i + g[k] * j) / det);
                (way[2] / js_max(length_hypot(&way), 1e-12)).abs() * area
            };
            up_u += climbs(v2, -v1);
            up_v += climbs(-u2, u1);
            all += area;
        }
    }
    up_u > up_v + 0.1 * all
}

/// The UVs of part `id`, a mirrored copy, turned over so that they read right, all at once for a mark (`whole`); and whether islands that
/// were turned over one by one show a picture together.
fn turned(d: &Arc<Design>, entry: &Arc<SurfaceEntry>, seams: &[PendingSeam], id: PartId, whole: bool) -> Result<(Vec<WriteFacesChange>, bool), SohError> {
    let mut out = vec![];
    let mut pieces = false;
    for (state, mesh) in d.parts.held(id).and_then(|p| meshes_of(p)).into_iter().flatten() {
        let m = MeshSelection { part: id, state, faces: mesh.clone(), picked: (0..mesh.faces()).collect(), geoms: JsMap::new(), skipped: vec![] };
        let read = islands_of(std::slice::from_ref(&m), UvLayer::Base, seams, &IslandsOfO { groups_only: Some(true), join_cleared: None })?;
        let mut islands: Vec<Vec<u32>> = read.into_iter().flat_map(|r| r.groups).collect();
        if whole {
            islands = vec![islands.concat()];
        }
        let mut shown = BTreeSet::new();
        for island in islands {
            // An island may lie over faces of several slots, and those are different pictures.
            let mut by_slot: JsMap<u8, Vec<(FaceAt, Vec<Vec2>)>> = JsMap::new();
            for face in island {
                let at = FaceAt { part: id, state, face, f: MeshFace { mesh: mesh.clone(), face } };
                by_slot.get_or_set(slot_of_face((mesh, face))?, Vec::new).push((at, uvs_on(mesh, face, UvLayer::Base)));
            }
            for faces in by_slot.values() {
                let region = region_of(d, entry, &faces[0].0)?.filter(|r| !r.t.repeats);
                let picture = region.is_some();
                pieces |= region.is_some_and(|r| !shown.insert(r.t.id.to_string()));
                let k = usize::from(picture && on_its_side(faces));
                let all = extent_of(faces.iter().flat_map(|x| x.1.iter().copied()));
                let about = if picture { all[k] + all[k + 2] } else { 0.0 };
                let over = |p: &Vec2| {
                    let mut p = *p;
                    p[k] = about - p[k];
                    p
                };
                out.extend(faces.iter().map(|(at, uvs)| WriteFacesChange { at: at.clone(), slot: None, uvs: Some(uvs.iter().map(over).collect()) }));
            }
        }
    }
    Ok((out, pieces))
}

impl Op for MirrorTwin {
    fn label(&self) -> String {
        format!("Mirror copy of part {}", self.part)
    }

    fn copies(&self) -> Option<PartId> {
        Some(self.part)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (axis, at) = self.plane(before.companion())?;
        let k = axis as usize;
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for m in before.design().parts.held(self.part).iter().flat_map(|p| p.meshes()) {
            for p in m.shape.pos.view().iter_of(0..m.corners_len() as u32) {
                (lo, hi) = (js_min(lo, p[k]), js_max(hi, p[k]));
            }
        }
        let mut steps = Steps::begin(before);
        // It takes along what is marked on the part, and how a door opens or gear folds.
        steps.run(Arc::new(DuplicatePart { id: self.part, m: Some(mirror(axis, at)) }))?;
        let there = |id: PartId| before.design().parts.held(id).is_some();
        let Some(twin) = steps.state().design().parts.iter().map(|p| p.id).find(|id| !there(*id)) else { return Err(SohError::arg("a copy that isn't there")) };
        let entry = surface_of(steps.state().design(), steps.state().companion())?;
        let whole = mark_of(before.companion(), self.part).is_some();
        let (laid, pieces) = turned(steps.state().design(), &entry, seams_of(steps.state().companion()), twin, whole)?;
        if !laid.is_empty() {
            steps.run(Arc::new(PutFaces(laid)))?;
        }
        let axis = ["x", "y", "z"][k];
        let reads = if pieces { "Each piece of its pictures reads right by itself; writing that runs on from one piece to the next doesn't, so look at it there." } else { "Its writing and pictures read right." };
        steps.note(format!("Part {twin} is the mirror copy of part {} across {axis} {} ft. {reads}", self.part, to_js_string(at)));
        if lo < at - 1e-3 && hi > at + 1e-3 {
            steps.note("The part lies across the plane itself, so the two overlap there.");
        }
        if let Some(mark) = mark_of(before.companion(), self.part) {
            if mark.twin.is_none() {
                let entry = steps.entry()?;
                if let Some(own) = mark_of(steps.state().companion(), twin).cloned() {
                    steps.set_entry(&Arc::new(with_mark(&entry, twin, Some(MarkEntry { twin: Some(self.part), ..own }))));
                    steps.note("The two marks are mirror copies now: a change of one goes to the other.");
                }
            } else {
                steps.note("The mark has a mirror copy already, so the copy is a mark of its own.");
            }
        }
        Ok(steps.finish())
    }
}

impl FromValue for MirrorTwinOptions {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        let Value::Obj(m) = v else { return Err(refuse("the options are { axis?, at? }")) };
        let axis = match field(m, "axis") {
            None => None,
            Some(Value::Str(s)) if s == "x" => Some(Axis::X),
            Some(Value::Str(s)) if s == "y" => Some(Axis::Y),
            Some(Value::Str(s)) if s == "z" => Some(Axis::Z),
            Some(_) => return Err(refuse("the axis is 'x', 'y' or 'z'")),
        };
        let at = match field(m, "at") {
            None => None,
            Some(Value::Num(x)) if x.is_finite() => Some(*x),
            Some(_) => return Err(refuse("at is a place on the axis in feet")),
        };
        Ok(MirrorTwinOptions { axis, at })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::part_types::MESH;
    use crate::format::parts::PartBody;
    use crate::mesh::MeshBuilder;
    use crate::model::edit::{run, Edit};
    use crate::model::testing::{design, mesh_of, plain};

    #[test]
    fn a_twin_on_a_repeating_texture_has_every_u_the_other_way_and_faces_out() {
        let mut b = MeshBuilder::new(1, 1);
        for (p, uv) in [([2.0, 0.0, 0.0], [0.0, 0.25]), ([2.0, 0.0, 1.0], [0.0, 0.75]), ([2.0, 1.0, 1.0], [0.5, 0.75])] {
            b.corner(p, [1.0, 0.0, 0.0], uv, &[0]);
        }
        b.face(1, &[0], &[], None);
        let d = design(vec![Arc::new(plain(1, MESH, 0x11, PartBody::List { mesh: b.finish(None), suffix: [].into() }))]);
        let before = State::alone(d);
        let twin = |o| Edit::internal(Arc::new(MirrorTwin { part: PartId(1), o }));
        assert!(run(&twin(MirrorTwinOptions::default()), &before, &mut Cx::default()).is_err());
        let o = MirrorTwinOptions { axis: Some(Axis::X), at: None };
        let done = run(&twin(o), &before, &mut Cx::default()).unwrap_or_else(|e| panic!("{}", e.message));
        let m = mesh_of(&done.state.design().parts.iter().last().unwrap()).clone();
        let mut us: Vec<(f64, f64)> = (0..3).map(|c| (m.shape.pos.view().at(c)[1], m.uv.at(c)[0])).collect();
        us.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(us, [(0.0, 0.0), (0.0, 0.0), (1.0, -0.5)]);
        assert!((0..3).all(|c| m.shape.pos.view().at(c)[0] == -2.0 && m.nrm.view().at(c)[0] == -1.0));
    }

    /// A mark over two plates with a seam between them: its picture turns over as one, so the halves change places on it.
    #[test]
    fn a_mark_in_two_pieces_turns_over_as_one_picture() {
        use crate::companion::{Depth, SurfaceTexture, TexturePlace, TextureSource};
        use crate::format::header::{Slot, Stored as StoredPng};
        use crate::texture::slots::with_slots;
        let mut b = MeshBuilder::new(2, 2);
        for (y, u) in [(0.0, 0.0), (2.0, 0.5)] {
            for (p, uv) in [([2.0, y, 0.0], [u, 0.0]), ([2.0, y, 1.0], [u, 1.0]), ([2.0, y + 1.0, 1.0], [u + 0.5, 1.0])] {
                b.corner(p, [1.0, 0.0, 0.0], uv, &[0]);
            }
            b.face(1, &[0], &[], None);
        }
        let mesh = b.finish(None);
        let slot = u16::from(slot_of_face((&mesh, 0)).unwrap());
        let d = design(vec![Arc::new(plain(1, crate::format::part_types::DECAL, 0x11, PartBody::List { mesh, suffix: [].into() }))]);
        let png = crate::texture::image::Image::new(4.0, 4.0, None).unwrap().to_png(&crate::texture::image::PngOptions::default()).unwrap();
        let d = with_slots(&d, |s| s[usize::from(slot)] = Slot { tex_lib_id: 0, image: Some(StoredPng::new(&png)), name: None }).unwrap();
        let t = SurfaceTexture {
            id: "tex-1".into(), name: "Name".into(), source: TextureSource::Slot(slot), depth: Depth::One, dither: false, repeats: false, place: Some(TexturePlace { slot, rect: None }),
            crop: None, source_hash: None, pictures: None, from: None, trim: None, game: None, no_source: false, extra: None,
        };
        let entry = Arc::new(SurfaceEntry { textures: Arc::new(vec![t]), ..SurfaceEntry::default() });
        let range = |whole: bool| {
            let (laid, pieces) = turned(&d, &entry, &[], PartId(1), whole).unwrap();
            let first = laid.iter().find(|x| x.at.face == 0).unwrap().uvs.clone().unwrap();
            (first.iter().fold(1.0, |a: f64, q| a.min(q[0])), pieces)
        };
        assert_eq!(range(true), (0.5, false));
        assert_eq!(range(false), (0.0, true));
    }
}
