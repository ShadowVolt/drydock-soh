// SPDX-License-Identifier: MIT
//! UV islands (texture/islands.ts), read live from the corner UVs. The game keeps every corner's UV per face (AuScPoint
//! m_Tx, m_Ty, OpenShoresMain@1c4a45c src/lib/math/aupoint.h:3180-3181), so a seam is any edge whose two faces' corner UVs
//! differ at either end: faces join across an edge whose two sides agree (within 1e-6), and a seam marked by hand and
//! waiting for the next unwrap (companion surface.seams, on) cuts an island before then. On the Effects layer the faces'
//! effect UVs are read instead.

#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::companion::surface_uv::{pin_holds, seam_on, uv_on};
use crate::companion::{Companion, MeshRef, PendingSeam, UvLayer, UvPin};
use crate::format::clamp::FaceOf;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::decode_face_attr;
use crate::format::header::LIBRARY_TEXTURE_COUNT;
use crate::format::parts::{PartId, StateId};
use crate::given::{stopped, FacesOrAll, StateOrAll};
use crate::js::json::stringify;
use crate::js::jsnum::{js_max, js_min, parse_js_number, to_js_string};
use crate::js::jsstr::cmp_utf16;
use crate::js::map::JsSet;
use crate::mesh::Mesh;
use crate::model::commands::FaceRef;
use crate::planned::Makers;
use crate::texture::charts::{face_geom, face_keys, outline_of, pos_key};
use crate::texture::image_size::{shown_size, stored_size};
use crate::texture::mesh2d::{local_at, stretch_of};
use crate::texture::surface_state::{has_image, slot_of_face};
use crate::texture::uv::{resolve_selection, MeshSelection, Skipped, UvSelection, UvSelectionInclude};
use crate::vec3::{Segment, Vec2, Vec3};
use crate::wire::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Two UVs this close are one (the game's floats round-tripped are bit for bit; this allows for edits that recompute).
pub const SAME_UV: f64 = 1e-6;

/// Faces or shared edges one step of islandsSteps goes through: about 10 ms on a hull of 541 parts (15 µs a face, measured).
pub const ISLAND_STEP: f64 = 600.0;

/// One corner of a face: its part, state, face, and corner in tris order (3 a triangle, as setUVs counts them).
#[derive(Clone)]
pub struct UvCornerRef {
    pub part: PartId,
    pub state: Option<StateId>,
    pub face: u32,
    pub corner: u32,
}

/// One island: faces of one mesh joined across edges whose two sides' UVs agree.
#[derive(Clone)]
pub struct Island {
    /// `<part>/<state or ->/<lowest face>/<b|e>`: stable while the faces don't change.
    pub id: String,
    pub part: PartId,
    pub state: Option<StateId>,
    pub layer: UvLayer,
    /// Face indices in the mesh, ascending.
    pub faces: Vec<u32>,
    /// [u0, v0, u1, v1]: the island's UV bounds.
    pub bounds: [f64; 4],
    /// Its area in UV (each repeat or picture 1 by 1).
    pub area_uv: f64,
    /// Its area in square feet.
    pub area_ft2: f64,
    /// Texture pixels per foot (its slot's image or library texture, at its own size), or null on the Effects layer or with no area.
    pub px_per_ft: Option<f64>,
    /// Area-weighted mean of each triangle's stretch in texture pixels (larger scale over smaller, less 1).
    pub stretch: f64,
    /// The worst triangle's stretch.
    pub max_stretch: f64,
    /// A corner of it is pinned on its layer (companion surface.uvPins).
    pub pinned: bool,
}

/// One mesh's islands: each a list of picked face indices, and the edges inside the mesh where islands meet.
#[derive(Clone)]
pub struct MeshIslands {
    pub m: MeshSelection,
    /// Each island's faces, ascending, islands in order of their lowest face.
    pub groups: Vec<Vec<u32>>,
    /// The edges (posKey pair key) not joined.
    pub cut: JsSet<String>,
    /// Every edge two picked faces share, with how it reads.
    pub shared: Vec<MeshIslandsShared>,
}

#[derive(Clone)]
pub struct MeshIslandsShared {
    pub key: String,
    pub a: Vec3,
    pub b: Vec3,
    pub kind: MeshIslandsSharedKind,
}

named! {
    /// One mesh's islands: each a list of picked face indices, and the edges inside the mesh where islands meet.
    pub enum MeshIslandsSharedKind {
        Join = "join",
        Break = "break",
        Marked = "marked",
        Cleared = "cleared",
    }
}

#[derive(Clone, Default)]
pub struct IslandsOfO {
    pub join_cleared: Option<bool>,
    pub groups_only: Option<bool>,
}

#[derive(Clone, Copy)]
pub struct FiguresResult {
    /// [u0, v0, u1, v1]: the island's UV bounds.
    pub bounds: [f64; 4],
    /// Its area in UV (each repeat or picture 1 by 1).
    pub area_uv: f64,
    /// Its area in square feet.
    pub area_ft2: f64,
    /// Texture pixels per foot (its slot's image or library texture, at its own size), or null on the Effects layer or with no area.
    pub px_per_ft: Option<f64>,
    /// Area-weighted mean of each triangle's stretch in texture pixels (larger scale over smaller, less 1).
    pub stretch: f64,
    /// The worst triangle's stretch.
    pub max_stretch: f64,
}

#[derive(Clone)]
pub struct SeamEdge {
    pub part: PartId,
    pub state: Option<StateId>,
    pub a: Vec3,
    pub b: Vec3,
    pub kind: SeamEdgeKind,
}

named! {
    /// One edge two picked faces share that isn't joined (seamEdges).
    pub enum SeamEdgeKind {
        Break = "break",
        Marked = "marked",
        Cleared = "cleared",
    }
}

#[derive(Clone)]
pub struct IslandFacesResult {
    pub mesh: MeshSelection,
    pub faces: Vec<u32>,
}

/// A face that shows a surface effect: AuScFace::SURFACE_EFFECT 1-30.
pub fn has_effect((m, f): FaceOf<'_>) -> Result<bool, SohError> {
    Ok(decode_face_attr(m.attr(f))?.surface_effect.is_some_and(|e| (1..=30).contains(&e)))
}

/// The faces `sel` names on `layer`, mesh by mesh (resolve_selection). On the Effects layer a whole part takes the faces
/// that have an effect and leaves the rest; on Base it keeps resolve_selection's default.
pub fn layer_selection(d: &Arc<Design>, sel: &[UvSelection], layer: UvLayer, what: &str) -> Result<Vec<MeshSelection>, SohError> {
    if layer == UvLayer::Base {
        return resolve_selection(d, sel, what);
    }
    let mut sel = sel.to_vec();
    // A mesh named whole: its faces with no effect are left.
    let mut whole: HashSet<PartId> = HashSet::new();
    for s in sel.iter_mut().filter(|s| s.faces == FacesOrAll::All && s.include != Some(UvSelectionInclude::All)) {
        s.include = Some(UvSelectionInclude::All);
        whole.insert(s.part);
    }
    let mut out = resolve_selection(d, &sel, what)?;
    for m in out.iter_mut().filter(|m| whole.contains(&m.part)) {
        let mut keep = vec![];
        for face in std::mem::take(&mut m.picked) {
            if has_effect((&m.faces, face))? {
                keep.push(face);
            } else {
                m.skipped.push(Skipped { ref_: FaceRef { part: m.part, state: m.state, face }, why: "no surface effect: the Effects layer lays out effect faces".to_owned() });
            }
        }
        m.picked = keep;
    }
    Ok(out)
}

/// The corner UVs of a face on `layer`, by corner posKey (the first corner at each place).
fn uv_at(m: &Mesh, f: u32, layer: UvLayer) -> HashMap<String, Vec2> {
    let mut out = HashMap::new();
    for (k, c) in face_keys((m, f)).into_iter().flatten().zip(m.corners(f)) {
        out.entry(k).or_insert_with(|| uv_on(m, c, layer));
    }
    out
}

fn same_uv(a: &Vec2, b: &Vec2) -> bool {
    (a[0] - b[0]).abs() <= SAME_UV && (a[1] - b[1]).abs() <= SAME_UV
}

/// The islands of each mesh of `meshes` on `layer`: faces joined across each edge two picked faces share whose UVs agree
/// at both ends, unless a pending seam (`seams`, of that part and state) marks it on. A seam marked off (`on` false) reads
/// 'cleared' and is joined only when the UVs agree, or always with `join_cleared` (the next unwrap).
pub fn islands_of(meshes: &[MeshSelection], layer: UvLayer, seams: &[PendingSeam], o: &IslandsOfO) -> Result<Vec<MeshIslands>, SohError> {
    islands_steps(meshes, layer, seams, o, false, f64::INFINITY, &mut || true)
}

/// islands_of as a job in steps: `on_step` is called after about `every` faces, or shared edges, and once after the edges'
/// sort. With `shared_only` the islands are left out (their `groups` are empty): for seam_edges, which reads only `shared`.
pub fn islands_steps(meshes: &[MeshSelection], layer: UvLayer, seams: &[PendingSeam], o: &IslandsOfO, shared_only: bool, every: f64, on_step: &mut dyn FnMut() -> bool) -> Result<Vec<MeshIslands>, SohError> {
    struct Shared<'a> {
        key: &'a str,
        /// The first face's ends, `a` the one whose key comes first.
        a: Vec3,
        b: Vec3,
        faces: Vec<u32>,
    }
    let (join_cleared, groups_only) = (o.join_cleared == Some(true), o.groups_only == Some(true));
    let mut work = 0.0;
    let mut step = |sorted: bool| {
        if !sorted {
            work += 1.0;
            if !(work >= every) {
                return Ok(());
            }
            work = 0.0;
        }
        if on_step() { Ok(()) } else { Err(stopped()) }
    };
    let mut result = vec![];
    for ms in meshes {
        let m = &*ms.faces;
        let on_mesh = MeshRef { part: ms.part, state: ms.state };
        let mine: Vec<&PendingSeam> = seams.iter().filter(|s| s.on_mesh == on_mesh).collect();
        let mut place: HashMap<&str, usize> = HashMap::new();
        let mut edges: Vec<Shared> = vec![];
        for &face in &ms.picked {
            for e in outline_of((m, face)) {
                let n = *place.entry(&e.key).or_insert_with(|| {
                    let a_first = pos_key(&e.a) == e.ends().0;
                    let (a, b) = if a_first { (e.a, e.b) } else { (e.b, e.a) };
                    edges.push(Shared { key: &e.key, a, b, faces: vec![] });
                    edges.len() - 1
                });
                edges[n].faces.push(face);
            }
            step(false)?;
        }
        let mut uvs: HashMap<u32, HashMap<String, Vec2>> = HashMap::new();
        for &f in edges.iter().filter(|e| e.faces.len() > 1).flat_map(|e| &e.faces) {
            uvs.entry(f).or_insert_with(|| uv_at(m, f, layer));
        }
        let mut up: Vec<u32> = (0..m.faces()).collect();
        fn find(up: &mut [u32], i: u32) -> u32 {
            let mut r = i;
            while up[r as usize] != r {
                r = up[r as usize];
            }
            up[i as usize] = r;
            r
        }
        let mut cut: JsSet<String> = JsSet::new();
        let mut shared = vec![];
        // The edges in key order, for the order of `shared` and `cut`; the groups don't depend on it.
        if !groups_only {
            edges.sort_by(|x, y| cmp_utf16(x.key, y.key));
        }
        if every != f64::INFINITY {
            step(true)?;
        }
        for e in &edges {
            step(false)?;
            if e.faces.len() < 2 {
                continue;
            }
            let (ka, kb) = e.key.split_once('|').unwrap_or((e.key, ""));
            let first = e.faces[0];
            let pending = mine.iter().find(|s| seam_on(Segment { a: s.a, b: s.b }, &e.a, &e.b)).map(|s| s.on);
            for (n, &other) in e.faces.iter().enumerate().skip(1) {
                let (ua, ub) = (&uvs[&first], &uvs[&other]);
                let agree = [ka, kb].iter().all(|k| ua.get(*k).zip(ub.get(*k)).is_some_and(|(x, y)| same_uv(x, y)));
                if n == 1 && !groups_only {
                    let kind = match pending {
                        Some(true) => MeshIslandsSharedKind::Marked,
                        Some(false) => MeshIslandsSharedKind::Cleared,
                        None if agree => MeshIslandsSharedKind::Join,
                        None => MeshIslandsSharedKind::Break,
                    };
                    shared.push(MeshIslandsShared { key: e.key.to_owned(), a: e.a, b: e.b, kind });
                }
                if shared_only {
                    continue;
                }
                // An unwrap (join_cleared) joins a cleared edge whatever its UVs: that is what clearing it asks.
                if (agree && pending != Some(true)) || (join_cleared && pending == Some(false)) {
                    let (x, y) = (find(&mut up, first), find(&mut up, other));
                    if x != y {
                        up[x.max(y) as usize] = x.min(y);
                    }
                } else if !groups_only {
                    cut.add(e.key.to_owned());
                }
            }
        }
        // Each root is its island's lowest face, and the picked faces ascend.
        let mut groups: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        if !shared_only {
            for &i in &ms.picked {
                groups.entry(find(&mut up, i)).or_default().push(i);
            }
        }
        result.push(MeshIslands { m: ms.clone(), groups: groups.into_values().collect(), cut, shared });
    }
    Ok(result)
}

/// The texture px each way that face `f`'s UVs are measured in (image_size_of), or None for a slot holding nothing or an
/// image that can't be read.
pub fn texture_px(d: &Arc<Design>, f: FaceOf<'_>) -> Result<Option<Vec2>, SohError> {
    let slot = slot_of_face(f)?;
    let Some(s) = d.head.header.slots.get(slot as usize) else { return Ok(None) };
    Ok(match &s.image {
        Some(i) if has_image(s) => stored_size(&i.png.bytes),
        _ if s.tex_lib_id >= LIBRARY_TEXTURE_COUNT && slot != 1 => None,
        _ => Some(shown_size(Some(s), slot)),
    })
}

/// An island's figures from its faces (or one face's: face_figures.rs).
pub fn figures(d: &Arc<Design>, m: &MeshSelection, faces: &[u32], layer: UvLayer) -> Result<FiguresResult, SohError> {
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    let (mut area_uv, mut area_ft2, mut s_sum, mut s_area, mut max_stretch) = (0.0, 0.0, 0.0, 0.0, 0.0);
    let mesh = &*m.faces;
    let px = match (layer, faces.first()) {
        (UvLayer::Base, Some(f)) => texture_px(d, (mesh, *f))?,
        _ => None,
    };
    let [sx, sy] = px.unwrap_or([1.0, 1.0]);
    let pos = mesh.shape.pos.view();
    for &i in faces {
        let n = face_geom((mesh, i)).normal;
        for t in mesh.tris(i) {
            let uv = [0, 1, 2].map(|k| uv_on(mesh, 3 * t + k, layer));
            for p in &uv {
                for k in 0..2 {
                    lo[k] = js_min(lo[k], p[k]);
                    hi[k] = js_max(hi[k], p[k]);
                }
            }
            area_uv += ((uv[1][0] - uv[0][0]) * (uv[2][1] - uv[0][1]) - (uv[2][0] - uv[0][0]) * (uv[1][1] - uv[0][1])).abs() / 2.0;
            let Some(l) = local_at(pos.tri(t), &n) else { continue };
            area_ft2 += l.area;
            let st = js_min(1e6, stretch_of(&l, &uv.map(|p| [p[0] * sx, p[1] * sy])).abs() - 1.0);
            s_sum += st * l.area;
            s_area += l.area;
            max_stretch = js_max(max_stretch, st);
        }
    }
    Ok(FiguresResult {
        bounds: [lo[0], lo[1], hi[0], hi[1]],
        area_uv,
        area_ft2,
        px_per_ft: px.filter(|_| area_ft2 > 0.0).map(|px| ((area_uv * px[0] * px[1]) / area_ft2).sqrt()),
        stretch: if s_area > 0.0 { s_sum / s_area } else { 0.0 },
        max_stretch,
    })
}

/// The id of an island of part `part` (state `state`) whose lowest face is `face`, on `layer`.
pub fn island_id(part: PartId, state: Option<StateId>, face: u32, layer: UvLayer) -> String {
    format!("{part}/{}/{face}/{}", state.map_or_else(|| "-".to_owned(), |s| s.to_string()), if layer == UvLayer::Base { "b" } else { "e" })
}

/// The seams of a companion waiting for the next unwrap.
fn seams_of(c: &Companion) -> &[PendingSeam] {
    c.surface.as_ref().and_then(|s| s.seams.as_ref()).map_or(&[], |s| s)
}

/// uvIslands(d, c, sel, layer?): the islands of the picked faces on `layer` (Base by default): faces joined across edges
/// whose two sides' corner UVs agree (1e-6), cut at pending seams marked on. Mesh by mesh, each mesh's in order of their
/// lowest face. Refuses a selection the design can't answer, as resolve_selection does.
pub fn uv_islands(d: &Arc<Design>, c: &Arc<Companion>, sel: &[UvSelection], layer: Option<UvLayer>) -> Result<Vec<Island>, SohError> {
    let layer = layer.unwrap_or(UvLayer::Base);
    let meshes = layer_selection(d, sel, layer, "can't find UV islands")?;
    let pins: &[UvPin] = c.surface.as_ref().and_then(|s| s.uv_pins.as_ref()).map_or(&[], |p| p);
    let mut out = vec![];
    for mi in islands_of(&meshes, layer, seams_of(c), &IslandsOfO { groups_only: Some(true), join_cleared: None })? {
        let m = &mi.m;
        let on_mesh = MeshRef { part: m.part, state: m.state };
        let mine: Vec<&UvPin> = pins.iter().filter(|p| p.layer == layer && p.on_mesh == on_mesh).collect();
        for faces in mi.groups {
            let f = figures(d, m, &faces, layer)?;
            let pinned = !mine.is_empty() && faces.iter().flat_map(|i| m.faces.corners(*i)).any(|c| mine.iter().any(|p| pin_holds(p, &m.faces, c)));
            out.push(Island {
                id: island_id(m.part, m.state, faces[0], layer),
                part: m.part,
                state: m.state,
                layer,
                faces,
                bounds: f.bounds,
                area_uv: f.area_uv,
                area_ft2: f.area_ft2,
                px_per_ft: f.px_per_ft,
                stretch: f.stretch,
                max_stretch: f.max_stretch,
                pinned,
            });
        }
    }
    Ok(out)
}

/// seamEdges(d, c, sel, layer?): every edge two picked faces share that isn't joined: 'break' where their corner UVs
/// differ, 'marked' where a pending seam marks it, 'cleared' where one clears it (the next unwrap joins it). In order of
/// mesh, then edge. (`layer` is 'base' when left out.)
pub fn seam_edges(d: &Arc<Design>, c: &Arc<Companion>, sel: &[UvSelection], layer: Option<UvLayer>) -> Result<Vec<SeamEdge>, SohError> {
    seam_edges_steps(d, c, sel, layer, None, &mut || true)
}

/// seam_edges as a job in steps of about `every` faces or edges. (`layer` is 'base' when left out, `every` is Infinity when
/// left out.) It calls `on_step` at each step the TypeScript core yields, and stops with the refusal `given::stopped()`
/// when that says false.
pub fn seam_edges_steps(d: &Arc<Design>, c: &Arc<Companion>, sel: &[UvSelection], layer: Option<UvLayer>, every: Option<f64>, on_step: &mut dyn FnMut() -> bool) -> Result<Vec<SeamEdge>, SohError> {
    let (layer, every) = (layer.unwrap_or(UvLayer::Base), every.unwrap_or(f64::INFINITY));
    let meshes = layer_selection(d, sel, layer, "can't find seams")?;
    if !on_step() {
        return Err(stopped());
    }
    let mut out = vec![];
    let mut work = 0.0;
    for mi in islands_steps(&meshes, layer, seams_of(c), &IslandsOfO::default(), true, every, on_step)? {
        for e in &mi.shared {
            work += 1.0;
            if work >= every {
                work = 0.0;
                if !on_step() {
                    return Err(stopped());
                }
            }
            let kind = match e.kind {
                MeshIslandsSharedKind::Join => continue,
                MeshIslandsSharedKind::Break => SeamEdgeKind::Break,
                MeshIslandsSharedKind::Marked => SeamEdgeKind::Marked,
                MeshIslandsSharedKind::Cleared => SeamEdgeKind::Cleared,
            };
            out.push(SeamEdge { part: mi.m.part, state: mi.m.state, a: e.a, b: e.b, kind });
        }
    }
    Ok(out)
}

/// An island id's part, state and face, when it is one of `layer`.
fn read_island_id(id: &str, layer: UvLayer) -> Option<(f64, Option<f64>, f64)> {
    let mut p = id.split('/');
    let (part, state, face, end, None) = (p.next()?, p.next()?, p.next()?, p.next()?, p.next()) else { return None };
    let digits = |s: &str| (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())).then(|| parse_js_number(s));
    let state = if state == "-" { None } else { Some(digits(state)?) };
    (end == if layer == UvLayer::Base { "b" } else { "e" }).then_some((digits(part)?, state, digits(face)?))
}

/// The faces of island `id` (as uv_islands gives it) on `layer`: read from `faces` when given (the selection uv_islands was
/// asked, so a partial pick's id names that island); else from the island holding the id's face in its whole mesh, which
/// must be the face it starts from: an id read from some of a mesh's faces whose island runs on into lower faces is
/// refused, so no more corners are taken than uv_islands showed. Answers the mesh and the island's faces.
pub fn island_faces(d: &Arc<Design>, c: &Arc<Companion>, id: &str, layer: UvLayer, faces: Option<&[UvSelection]>, what: &str) -> Result<IslandFacesResult, SohError> {
    let refuse = |why: String| Err(SohError::new(format!("{what}: {why}")));
    let Some((part, state, face)) = read_island_id(id, layer) else {
        let (name, end) = if layer == UvLayer::Base { ("Base", "b") } else { ("Effects", "e") };
        return refuse(format!("{} isn't an island id of the {name} layer, like 7/-/0/{end}. Nothing was changed.", stringify(&Value::Str(id.to_owned()), None)));
    };
    if part > 65535.0 {
        return refuse("selection 0: part must be a part id".to_owned());
    }
    if state.is_some_and(|s| s > 255.0) {
        return refuse("selection 0: a state is a whole number from 0 to 255, or 'all'".to_owned());
    }
    let (part, state) = (PartId(part as u16), state.map(|s| StateId(s as u8)));
    let mut sel: Vec<UvSelection> = faces.unwrap_or(&[]).iter().filter(|x| x.part == part && (matches!(x.state, None | Some(StateOrAll::All)) || x.state == state.map(StateOrAll::One))).cloned().collect();
    let given = !sel.is_empty();
    if !given {
        sel.push(UvSelection { part, faces: FacesOrAll::All, state: None, include: Some(UvSelectionInclude::All), fault: None });
    }
    if let Some(s) = state {
        sel.iter_mut().for_each(|x| x.state = Some(StateOrAll::One(s)));
    }
    let gone = || refuse(format!("part {part} has no island {id} now. Nothing was changed."));
    let Some(mesh) = layer_selection(d, &sel, layer, what)?.into_iter().next() else { return gone() };
    let read = islands_of(std::slice::from_ref(&mesh), layer, seams_of(c), &IslandsOfO { groups_only: Some(true), join_cleared: None })?;
    let mut groups = read.into_iter().flat_map(|r| r.groups);
    let is_face = |i: u32| f64::from(i) == face;
    let Some(holding) = groups.find(|g| g.iter().any(|i| is_face(*i))) else { return gone() };
    if !is_face(holding[0]) {
        if given {
            return gone();
        }
        return refuse(format!("island {id} runs on into face {} of part {part}, so it was read from some of its faces; give the faces uv_islands was given. Nothing was changed.", to_js_string(f64::from(holding[0]))));
    }
    Ok(IslandFacesResult { mesh, faces: holding })
}
