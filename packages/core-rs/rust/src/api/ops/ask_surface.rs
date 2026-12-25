// SPDX-License-Identifier: MIT
//! Surface's questions: the finish of picked faces, the palette's rows, and the UV arrays the editor and the view's
//! displays draw. Compared with app/src/renderer/surface (finish-panel, uv-pick, image-source) and
//! app/src/shared/uv-display.ts; the old api's answers to the same questions are in app/src/shared/questions/surface.ts.

use super::draw::OnAsk;
use super::{ops, On};
use crate::api::plain_companion::Js;
use crate::api::plain_in::{list, Res};
use crate::api::plain_out::{plain, plain_names, Plain};
use crate::checks::memory::png_q_image_depth;
use crate::companion::surface::surface_of;
use crate::companion::surface_uv::uv_on;
use crate::companion::{Companion, UvLayer};
use crate::format::binary::Bytes;
use crate::format::design::Design;
use crate::build::fresh_look::is_plain;
use crate::format::geometry::{decode_face_attr, FaceAttr};
use crate::format::header::{masked_tex_index, shown_slot};
use crate::format::part_types::TURRET;
use crate::format::parts::{Part, PartBody, PartId, StateId};
use crate::given::{FacesOrAll, StateOrAll};
use crate::js::json::stringify;
use crate::js::jsmath::hypot3;
use crate::js::jsnum::js_round;
use crate::mesh::Mesh;
use crate::model::bodies::{design_stop, in_ship};
use crate::model::commands::{effect_intensity_of, faces_of};
use crate::model::mat4::{apply_point, identity};
use crate::model::state_parts::decode_state_meshes;
use crate::ops::Ops;
use crate::render::sampler::{slot_sources, SlotSource};
use crate::render::scene::{corner_glow, drawn_meshes};
use crate::texture::face_figures::face_figures;
use crate::texture::finish::{faces_where, FacesWhere};
use crate::texture::image_size::stored_size;
use crate::texture::islands::{seam_edges, SeamEdgeKind};
use crate::texture::uv::{given_selection, UvSelection};
use crate::vec3::Vec3;
use crate::wire::{SohError, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub fn register(ops: &mut Ops) {
    ops!(ops,
        "surface.finishValues" => finish_values,
        "surface.cornerValues" => corner_values,
        "surface.paletteRows" => palette_rows,
        "surface.paletteImage" => palette_image,
        "surface.uvView" => uv_view,
        "surface.uvDisplay" => uv_display,
        "surface.figuresSign" => figures_sign,
        "surface.drawnFaces" => drawn_faces,
        "surface.faceRead" => face_read,
    );
}

/// Faces as a caller names them: `{ part, faces?, state?, include? }`, a list.
pub struct Faces(pub Vec<UvSelection>);

impl Plain for Faces {
    fn out(&self) -> Value {
        Value::Undef
    }
    fn read(v: &Value) -> Res<Faces> {
        list(v).map(|_| Faces(given_selection(Some(v.clone()))))
    }
}
impl Plain for UvLayer {
    fn out(&self) -> Value {
        Value::Str(match self { UvLayer::Base => "base", UvLayer::Effect => "effect" }.to_owned())
    }
    fn read(v: &Value) -> Res<UvLayer> {
        match v {
            Value::Str(s) if s == "base" => Ok(UvLayer::Base),
            Value::Str(s) if s == "effect" => Ok(UvLayer::Effect),
            _ => crate::api::plain_in::wrong("a UV layer"),
        }
    }
}

/// One value every face has, `mixed` for faces that differ, or none for no face: `T | 'mixed' | null`.
pub enum Mixed<T> {
    None,
    Mixed,
    One(T),
}
impl<T: Plain> Plain for Mixed<T> {
    fn out(&self) -> Value {
        match self {
            Mixed::None => Value::Null,
            Mixed::Mixed => Value::Str("mixed".to_owned()),
            Mixed::One(x) => x.out(),
        }
    }
    fn read(_: &Value) -> Res<Self> {
        crate::api::plain_in::wrong("anything Rust reads")
    }
}

pub struct FacesAsk {
    pub on: On,
    pub faces: Faces,
}
/// finish-panel.ts FinishValues. Colors are "#rrggbb".
pub struct FinishValues {
    pub count: u32,
    /// The texture's id in the list; One(None) for faces on none.
    pub texture: Mixed<Option<String>>,
    /// Empty for no paint.
    pub paint: Mixed<String>,
    pub blend: Mixed<f64>,
    /// Whether they are Plain (build/fresh_look.rs): no texture and no paint of the user's, so those read as none.
    pub plain: Mixed<bool>,
    /// -1 for a face that takes no color of the theme.
    pub theme: Mixed<f64>,
    pub opacity: Mixed<f64>,
    pub shine: Mixed<f64>,
    pub reflectivity: Mixed<f64>,
    pub self_illumination: Mixed<f64>,
    pub glow: Mixed<String>,
    pub effect: Mixed<f64>,
    pub intensity: Mixed<f64>,
}
named! {
    pub enum CornerValue { Glow = "glow", Intensity = "intensity" }
}
plain_names!(CornerValue);
pub struct CornerValuesAsk {
    pub on: On,
    pub faces: Faces,
    pub what: CornerValue,
    /// Only the corners within core's reach of one of these.
    pub at: Option<Vec<Vec3>>,
}
named! {
    /// What the game shows of a slot (`slotSources`).
    pub enum SlotShows { Image = "image", Library = "library", Plate = "plate", Nothing = "nothing" }
}
plain_names!(SlotShows);
/// A palette slot without its picture. All 15, in order.
pub struct PaletteRow {
    pub shows: SlotShows,
    pub library: u32,
    /// The image's name as stored.
    pub name: Option<Value>,
    /// The picture's own number in this instance, for a cache; 0 for none. Equal: the same picture.
    pub image: f64,
    pub size: Option<[u32; 2]>,
    /// Bits a pixel: 1, 8 or 32.
    pub depth: Option<u8>,
    /// The PNG's bytes as stored.
    pub bytes: u32,
}
/// 0 to 14, or 15 for the thumbnail.
pub struct SlotAsk {
    pub on: On,
    pub slot: u8,
}
pub struct UvViewAsk {
    pub on: On,
    pub faces: Faces,
    pub layer: UvLayer,
}
/// A mesh of the UV editor's view (uv-pick.ts `uvViewOf`): its faces shown, and their corners end to end.
pub struct UvUnit {
    pub part: PartId,
    pub state: Option<StateId>,
    /// The mesh's own number in this instance, for a cache.
    pub mesh: f64,
    pub faces: Arc<[u32]>,
    /// Where each face's corners start, and one more for the end.
    pub starts: Arc<[u32]>,
    pub slots: Arc<[u8]>,
    pub effects: Arc<[u8]>,
    /// Two a corner, on the layer asked for.
    pub uv: Arc<[f64]>,
    /// Three a corner.
    pub pos: Arc<[f64]>,
    /// The outline's edges: pairs of corners, counted in the face.
    pub outline: Arc<[u32]>,
    /// Where each face's edges start in `outline`, counted in its numbers (two an edge), and one more for the end.
    pub outline_starts: Arc<[u32]>,
}
/// uv-display.ts UvDisplayItem, each about one mesh list.
pub struct UvDisplayItem {
    pub sel: Value,
    pub geo: bool,
    pub figs: bool,
    pub seams: bool,
}
pub struct UvDisplayAsk {
    pub on: On,
    pub items: Vec<UvDisplayItem>,
}
/// uv-display.ts UvDisplayUnit, with its field names.
pub struct UvDisplayUnit {
    pub part: PartId,
    pub state: Option<StateId>,
    pub size: u32,
    pub faces: Arc<[i32]>,
    pub geo: Option<UvGeo>,
    pub figs: Option<UvFigures>,
    pub seams: Option<UvSeams>,
}
pub struct UvGeo {
    pub corners: Arc<[u16]>,
    pub pos: Arc<[f32]>,
    pub uv: Arc<[f32]>,
    pub slots: Arc<[u8]>,
}
pub struct UvFigures {
    pub has: Arc<[u8]>,
    pub px: Arc<[f64]>,
    pub target: Arc<[f64]>,
    pub stretch: Arc<[f64]>,
}
pub struct UvSeams {
    pub break_: Arc<[f32]>,
    pub marked: Arc<[f32]>,
    pub cleared: Arc<[f32]>,
}
pub struct DrawnAsk {
    pub on: On,
    pub part: PartId,
    /// By number in the view's list of the part.
    pub faces: Vec<u32>,
}
/// Which stored face a face of the view's list is.
#[derive(Clone)]
pub struct DrawnFace {
    pub state: Option<StateId>,
    pub face: u32,
    /// Every state's mesh matches this one face by face (triangle count and slot); never for a turret.
    pub same_in_every: bool,
}
pub struct FaceAsk {
    pub on: On,
    pub part: PartId,
    pub state: Option<StateId>,
    pub face: u32,
}
/// A face's paint as stored, 16 bits a channel.
pub struct FacePaint {
    pub spec: i32,
    pub a: u16,
    pub r: u16,
    pub g: u16,
    pub b: u16,
    pub pad: u16,
}
/// One stored face's finish, as setFinish takes it, and the texture it shows (finish-panel.ts `readFace`).
pub struct FaceFinish {
    pub texture: Option<String>,
    pub name: String,
    pub paint: Option<FacePaint>,
    pub color_theme: Option<u8>,
    pub opacity: f64,
    pub shine: f64,
    pub reflectivity: f64,
    pub self_illumination: f64,
}
plain! {
    DrawnAsk { on, part, faces }
    DrawnFace { state, face, same_in_every }
    FaceAsk { on, part, state, face }
    FacePaint { spec, a, r, g, b, pad }
    FaceFinish { texture, name, paint, color_theme, opacity, shine, reflectivity, self_illumination }
    FacesAsk { on, faces }
    FinishValues { count, texture, paint, blend, plain, theme, opacity, shine, reflectivity, self_illumination, glow, effect, intensity }
    CornerValuesAsk { on, faces, what, at }
    PaletteRow { shows, library, name, image, size, depth, bytes }
    SlotAsk { on, slot }
    UvViewAsk { on, faces, layer }
    UvUnit { part, state[?], mesh, faces, starts, slots, effects, uv, pos, outline, outline_starts }
    UvDisplayItem { sel, geo, figs, seams }
    UvDisplayAsk { on, items }
    UvDisplayUnit { part, state[?], size, faces, geo[?], figs[?], seams[?] }
    UvGeo { corners, pos, uv, slots }
    UvFigures { has, px, target, stretch }
    UvSeams { break_, marked, cleared }
}

// ------------------------------------------------------------------ the finish of picked faces

/// The mesh a pick names, and its faces that are there, in the order given: as stored in the part's current state, or in
/// the state named. None for a part or a state that isn't there, which the panel passes over.
fn picked_mesh(d: &Arc<Design>, s: &UvSelection) -> Option<(Arc<Mesh>, Vec<u32>)> {
    let state = if let Some(StateOrAll::One(st)) = s.state { Some(st) } else { None };
    let mesh = s.fault.is_none().then(|| faces_of(d, s.part, state).ok())??;
    let faces = listed(&mesh, &s.faces);
    Some((mesh, faces))
}

/// The faces of a mesh a pick names, those that aren't there left out.
fn listed(mesh: &Mesh, faces: &FacesOrAll) -> Vec<u32> {
    match faces {
        FacesOrAll::All => (0..mesh.faces()).collect(),
        FacesOrAll::These(l) => l.iter().copied().filter(|f| *f < mesh.faces()).collect(),
    }
}

/// The one value every item added holds, each compared with the first.
struct Same<T> {
    first: Option<T>,
    mixed: bool,
}
impl<T> Same<T> {
    fn new() -> Self {
        Same { first: None, mixed: false }
    }
    fn add_by(&mut self, x: T, eq: impl Fn(&T, &T) -> bool) {
        match &self.first {
            _ if self.mixed => {}
            None => self.first = Some(x),
            Some(f) => self.mixed = !eq(&x, f),
        }
    }
    fn value(self) -> Mixed<T> {
        match self.first {
            _ if self.mixed => Mixed::Mixed,
            None => Mixed::None,
            Some(x) => Mixed::One(x),
        }
    }
}
impl<T: PartialEq> Same<T> {
    fn add(&mut self, x: T) {
        self.add_by(x, T::eq);
    }
}
impl Same<f64> {
    fn add_near(&mut self, x: f64) {
        self.add_by(x, |a, b| (a - b).abs() < 1e-6);
    }
}

/// A color, 0 to 255 a channel, as #RRGGBB.
fn hex(rgb: [f64; 3]) -> String {
    let [r, g, b] = rgb.map(|x| js_round(x) as u32);
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// The texture list by slot, for saying which texture a face shows.
struct Shown<'a> {
    d: &'a Arc<Design>,
    c: &'a Arc<Companion>,
    /// Each slot's textures, ids and names, in the list's order. Empty for a list that can't be read.
    by_slot: HashMap<u16, Vec<(String, String)>>,
    /// The faces on a sheet's piece, by its id: asked for the first face that needs it.
    on_sheet: HashMap<String, HashSet<(PartId, u32)>>,
}
impl<'a> Shown<'a> {
    fn of(d: &'a Arc<Design>, c: &'a Arc<Companion>) -> Self {
        let mut by_slot: HashMap<u16, Vec<(String, String)>> = HashMap::new();
        if let Ok(entry) = surface_of(d, c) {
            for t in entry.textures.iter() {
                if let Some(p) = t.place {
                    by_slot.entry(p.slot).or_default().push((t.id.to_string(), t.name.to_string()));
                }
            }
        }
        Shown { d, c, by_slot, on_sheet: HashMap::new() }
    }
    /// The one placed on the face's slot, or among a sheet's the one whose rectangle holds it.
    fn by(&mut self, part: PartId, face: u32, a: &FaceAttr) -> Result<Option<&(String, String)>, SohError> {
        let Some(on) = self.by_slot.get(&u16::from(a.tex_index.unwrap_or(0))) else { return Ok(None) };
        if on.len() == 1 {
            return Ok(on.first());
        }
        for t in on {
            if !self.on_sheet.contains_key(&t.0) {
                let by = FacesWhere { texture: Some(t.0.as_str().into()), slot: None, paint: None, effect: None, look: None };
                let faces = faces_where(self.d, self.c, &by)?;
                let all = faces.iter().flat_map(|s| match &s.faces {
                    FacesOrAll::These(l) => l.iter().map(|f| (s.part, *f)).collect(),
                    FacesOrAll::All => vec![],
                });
                self.on_sheet.insert(t.0.clone(), all.collect());
            }
            if self.on_sheet[&t.0].contains(&(part, face)) {
                return Ok(Some(t));
            }
        }
        Ok(None)
    }
}

/// A color theme's number; one past the game's six colors none.
fn theme_of(a: &FaceAttr) -> Option<u8> {
    a.color_theme.filter(|t| *t < 6)
}
fn or(x: Option<f32>, none: f64) -> f64 {
    x.map_or(none, f64::from)
}

pub fn finish_values(a: FacesAsk) -> Result<FinishValues, SohError> {
    let (d, c) = (a.on.0.design(), a.on.0.companion());
    let mut shown = Shown::of(d, c);
    let mut count = 0;
    let (mut texture, mut paint, mut glow) = (Same::<Option<String>>::new(), Same::<Option<[u32; 3]>>::new(), Same::<[u32; 3]>::new());
    let mut plain = Same::<bool>::new();
    let (mut blend, mut theme, mut effect) = (Same::<f64>::new(), Same::<f64>::new(), Same::<f64>::new());
    let [mut opacity, mut shine, mut reflectivity, mut lit, mut intensity] = [(); 5].map(|()| Same::<f64>::new());
    for s in &a.faces.0 {
        let Some((m, faces)) = picked_mesh(d, s) else { continue };
        for f in faces {
            count += 1;
            let at = decode_face_attr(m.attr(f))?;
            // A pick over a whole texture is mostly mixed: each field stops being read once two faces differ.
            let flat = is_plain(&at);
            plain.add(flat);
            if !texture.mixed {
                texture.add(if flat { None } else { shown.by(s.part, f, &at)?.map(|t| t.0.clone()) });
            }
            let p = at.paint.as_ref().filter(|_| !flat);
            // QColor's 8-bit channel: the 16-bit value / 257, rounded.
            paint.add(p.filter(|p| p.a > 0).map(|p| [p.r, p.g, p.b].map(|x| js_round(f64::from(x) / 257.0) as u32)));
            blend.add(p.map_or(0.0, |p| f64::from(p.a) / 65535.0));
            theme.add(theme_of(&at).map_or(-1.0, f64::from));
            opacity.add_near(or(at.opacity, 1.0));
            shine.add_near(or(at.shine, 0.0));
            reflectivity.add_near(or(at.reflectivity, 0.0));
            lit.add_near(or(at.self_illumination, 0.0));
            effect.add(f64::from(at.surface_effect.unwrap_or(0)));
            for k in m.corners(f) {
                if glow.mixed && intensity.mixed {
                    break;
                }
                let t = m.trailer(k);
                if !glow.mixed {
                    glow.add(corner_glow(t)?.map(|x| js_round(x * 255.0) as u32));
                }
                intensity.add_near(effect_intensity_of(t));
            }
        }
    }
    let color = |c: [u32; 3]| hex(c.map(f64::from));
    Ok(FinishValues {
        count,
        texture: texture.value(),
        paint: match paint.value() {
            Mixed::One(p) => Mixed::One(p.map_or_else(String::new, color)),
            Mixed::Mixed => Mixed::Mixed,
            Mixed::None => Mixed::None,
        },
        blend: blend.value(),
        plain: plain.value(),
        theme: theme.value(),
        opacity: opacity.value(),
        shine: shine.value(),
        reflectivity: reflectivity.value(),
        self_illumination: lit.value(),
        glow: match glow.value() {
            Mixed::One(g) => Mixed::One(color(g)),
            Mixed::Mixed => Mixed::Mixed,
            Mixed::None => Mixed::None,
        },
        effect: effect.value(),
        intensity: intensity.value(),
    })
}

/// A corner this close (feet) to a picked one is it.
const AT_CORNER_FT: f64 = 1e-4;

/// Three numbers a corner for the glow, one for the intensity.
pub fn corner_values(a: CornerValuesAsk) -> Result<Arc<[f32]>, SohError> {
    let mut out: Vec<f32> = vec![];
    for (m, faces) in a.faces.0.iter().filter_map(|s| picked_mesh(a.on.0.design(), s)) {
        let pos = m.shape.pos.view();
        for k in faces.into_iter().flat_map(|f| m.corners(f)) {
            let p = pos.at(k);
            if a.at.as_ref().is_some_and(|l| !l.iter().any(|q| hypot3(p[0] - q[0], p[1] - q[1], p[2] - q[2]) <= AT_CORNER_FT)) {
                continue;
            }
            match a.what {
                CornerValue::Glow => out.extend(corner_glow(m.trailer(k))?.map(|x| x as f32)),
                CornerValue::Intensity => out.push(effect_intensity_of(m.trailer(k)) as f32),
            }
        }
    }
    Ok(out.into())
}

/// One stored face's finish; None when the part, the state or the face isn't there.
pub fn face_read(a: FaceAsk) -> Result<Option<FaceFinish>, SohError> {
    let (d, c) = (a.on.0.design(), a.on.0.companion());
    let Some(m) = faces_of(d, a.part, a.state).ok().filter(|m| a.face < m.faces()) else { return Ok(None) };
    let at = decode_face_attr(m.attr(a.face))?;
    let (texture, name) = Shown::of(d, c).by(a.part, a.face, &at)?.cloned().map_or((None, String::new()), |(id, name)| (Some(id), name));
    Ok(Some(FaceFinish {
        texture,
        name,
        paint: at.paint.as_ref().filter(|p| p.a > 0).map(|p| FacePaint { spec: i32::from(p.spec), a: p.a, r: p.r, g: p.g, b: p.b, pad: p.pad }),
        color_theme: theme_of(&at),
        opacity: or(at.opacity, 1.0),
        shine: or(at.shine, 0.0),
        reflectivity: or(at.reflectivity, 0.0),
        self_illumination: or(at.self_illumination, 0.0),
    }))
}

// ------------------------------------------------------------------ the states the view shows

/// The states part `p` shows in the view, least first; empty for none.
fn shown_states(d: &Arc<Design>, p: &Part) -> Result<Vec<StateId>, SohError> {
    let mut out: Vec<StateId> = drawn_meshes(d, p.id)?.into_iter().filter(|(_, m)| m.faces() > 0).filter_map(|(s, _)| s).collect();
    out.sort_unstable();
    out.dedup();
    Ok(out)
}

/// Whether every state's mesh of part `p` that has faces has `mesh`'s: as many, each with as many triangles on the same slot.
fn same_in_every(p: &Part, mesh: &Arc<Mesh>) -> Result<bool, SohError> {
    let Some(body) = decode_state_meshes(p).ok().flatten() else { return Ok(false) };
    for m in body.meshes.iter().map(|m| &m.mesh).filter(|m| m.faces() > 0 && !Arc::ptr_eq(m, mesh)) {
        if m.shape.topo.start != mesh.shape.topo.start {
            return Ok(false);
        }
        for f in 0..m.faces() {
            if m.attr(f) != mesh.attr(f) && shown_slot(decode_face_attr(m.attr(f))?.tex_index) != shown_slot(decode_face_attr(mesh.attr(f))?.tex_index) {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// Each of the faces asked for as a face of the part's stored mesh, or of its state's; None for one the view doesn't have.
pub fn drawn_faces(a: DrawnAsk) -> Result<Vec<Option<DrawnFace>>, SohError> {
    let d = a.on.0.design();
    let drawn = drawn_meshes(d, a.part)?;
    let Some(p) = d.parts.held(a.part) else { return Ok(vec![None; a.faces.len()]) };
    // Worked out for the first face asked of a part with states: only one mesh of it is drawn but for a turret, which never is.
    let every = match drawn.first() {
        Some((Some(_), m)) if p.ty != TURRET => same_in_every(p, m)?,
        _ => false,
    };
    let find = |face: u32| {
        let mut face = face;
        for (state, m) in &drawn {
            if face < m.faces() {
                return Some(DrawnFace { state: *state, face, same_in_every: every });
            }
            face -= m.faces();
        }
        None
    };
    Ok(a.faces.iter().map(|f| find(*f)).collect())
}

// ------------------------------------------------------------------ the palette

pub fn palette_rows(a: OnAsk) -> Result<Vec<PaletteRow>, SohError> {
    let d = a.on.0.design();
    let row = |(s, src): (&crate::format::header::Slot, SlotSource)| {
        let png = s.image.as_ref().map(|i| &i.png).filter(|p| !p.bytes.is_empty());
        let (shows, library) = match src {
            SlotSource::Image { fallback, .. } => (SlotShows::Image, fallback.id),
            SlotSource::Library(l) => (if l.plate { SlotShows::Plate } else { SlotShows::Library }, l.id),
            SlotSource::None => (SlotShows::Nothing, 0),
        };
        PaletteRow {
            shows,
            library: u32::from(library),
            name: s.name.as_ref().map(|n| crate::format::view::text(String::from_utf16_lossy(n))),
            image: png.map_or(0.0, |p| p.rev.as_number()),
            size: png.and_then(|p| stored_size(&p.bytes)).map(|s| s.map(|x| x as u32)),
            depth: png.map(|p| match png_q_image_depth(&p.bytes) {
                1.0 => 1,
                8.0 => 8,
                _ => 32,
            }),
            bytes: png.map_or(0, |p| p.bytes.len() as u32),
        }
    };
    Ok(d.head.header.slots.iter().zip(slot_sources(d, None)).map(row).collect())
}

/// The PNG as stored; None for a slot with none.
pub fn palette_image(a: SlotAsk) -> Result<Option<Bytes>, SohError> {
    let h = &a.on.0.design().head.header;
    let stored = if a.slot == 15 { h.thumb.as_ref() } else { h.slots.get(usize::from(a.slot)).and_then(|s| s.image.as_ref()) };
    Ok(stored.map(|i| &i.png.bytes).filter(|b| !b.is_empty()).map(|b| Arc::from(&b[..])))
}

// ------------------------------------------------------------------ the UV editor's view

/// The meshes a pick shows: a part with states in the state named, else in those the view shows. One that isn't there is
/// left out.
fn shown_meshes(d: &Arc<Design>, s: &UvSelection) -> Result<Vec<(Option<StateId>, Arc<Mesh>)>, SohError> {
    if let Some(why) = s.fault {
        return Err(SohError::new(format!("can't show the faces: {why}")));
    }
    let Some(p) = d.parts.held(s.part) else { return Ok(vec![]) };
    let states = match (&p.body, s.state) {
        (PartBody::State(_), Some(StateOrAll::One(st))) => vec![Some(st)],
        (PartBody::State(_), _) => shown_states(d, p)?.into_iter().map(Some).collect(),
        _ => vec![None],
    };
    Ok(states.into_iter().filter_map(|st| Some((st, faces_of(d, s.part, st).ok()?))).collect())
}

/// Appends a face's outline to `out`: each triangle edge whose two places no other edge of the face has, as two corners
/// counted in the face. Places are one when their numbers are (-0 is 0, as the page's text of them reads).
fn outline(pos: &[&Vec3], out: &mut Vec<u32>, ids: &mut Vec<u32>, edges: &mut Vec<(u32, u32)>) {
    let n = pos.len();
    ids.clear();
    edges.clear();
    if n <= 48 {
        let same = |a: &Vec3, b: &Vec3| (0..3).all(|k| a[k] == b[k] || (a[k].is_nan() && b[k].is_nan()));
        ids.extend((0..n).map(|c| (0..c).find(|e| same(pos[*e], pos[c])).unwrap_or(c) as u32));
    } else {
        let key = |p: &Vec3| p.map(|x| if x == 0.0 { 0 } else if x.is_nan() { u64::MAX } else { x.to_bits() });
        let mut first: HashMap<[u64; 3], u32> = HashMap::with_capacity(n);
        ids.extend(pos.iter().enumerate().map(|(c, p)| *first.entry(key(p)).or_insert(c as u32)));
    }
    let next = |c: usize| if c % 3 == 2 { c - 2 } else { c + 1 };
    edges.extend((0..n).map(|c| (ids[c].min(ids[next(c)]), ids[c].max(ids[next(c)]))));
    if n <= 48 {
        for c in 0..n {
            if edges.iter().filter(|e| **e == edges[c]).count() == 1 {
                out.extend([c as u32, next(c) as u32]);
            }
        }
    } else {
        let mut count: HashMap<(u32, u32), u32> = HashMap::with_capacity(n);
        edges.iter().for_each(|e| *count.entry(*e).or_default() += 1);
        for c in 0..n {
            if count[&edges[c]] == 1 {
                out.extend([c as u32, next(c) as u32]);
            }
        }
    }
}

pub fn uv_view(a: UvViewAsk) -> Result<Vec<UvUnit>, SohError> {
    let d = a.on.0.design();
    let mut out = vec![];
    let (mut ids, mut edges, mut places) = (vec![], vec![], vec![]);
    for s in &a.faces.0 {
        // On the Effects layer a whole part shows its faces with an effect only.
        let effects_only = matches!(s.faces, FacesOrAll::All) && a.layer == UvLayer::Effect;
        for (state, m) in shown_meshes(d, s)? {
            let (mut faces, mut slots, mut effects) = (vec![], vec![], vec![]);
            let (mut starts, mut outline_starts) = (vec![0u32], vec![0u32]);
            let (mut uv, mut pos, mut lines): (Vec<f64>, Vec<f64>, Vec<u32>) = (vec![], vec![], vec![]);
            let at = m.shape.pos.view();
            for f in listed(&m, &s.faces) {
                let corners = m.corners(f);
                if corners.is_empty() {
                    continue;
                }
                let attr = decode_face_attr(m.attr(f))?;
                let effect = attr.surface_effect.unwrap_or(0);
                if effects_only && !(1..=30).contains(&effect) {
                    continue;
                }
                faces.push(f);
                slots.push(masked_tex_index(attr.tex_index));
                effects.push(effect);
                places.clear();
                for c in corners {
                    uv.extend(uv_on(&m, c, a.layer));
                    pos.extend(at.at(c));
                    places.push(c);
                }
                let of: Vec<&Vec3> = places.iter().map(|c| at.at(*c)).collect();
                outline(&of, &mut lines, &mut ids, &mut edges);
                starts.push((uv.len() / 2) as u32);
                outline_starts.push(lines.len() as u32);
            }
            if faces.is_empty() {
                continue;
            }
            out.push(UvUnit {
                part: s.part,
                state,
                mesh: m.rev.as_number(),
                faces: faces.into(),
                starts: starts.into(),
                slots: slots.into(),
                effects: effects.into(),
                uv: uv.into(),
                pos: pos.into(),
                outline: lines.into(),
                outline_starts: outline_starts.into(),
            });
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------ the view's UV displays

fn geometry(m: &Mesh, faces: &[u32]) -> Result<UvGeo, SohError> {
    let at = m.shape.pos.view();
    let corners = || faces.iter().flat_map(|f| m.corners(*f));
    let slot = |f: &u32| Ok(shown_slot(decode_face_attr(m.attr(*f))?.tex_index));
    Ok(UvGeo {
        corners: faces.iter().map(|f| m.corners(*f).len() as u16).collect(),
        pos: corners().flat_map(|c| at.at(c).map(|x| x as f32)).collect(),
        uv: corners().flat_map(|c| m.uv.at(c).map(|x| x as f32)).collect(),
        slots: faces.iter().map(slot).collect::<Result<_, SohError>>()?,
    })
}

/// Density and stretch, a number a face of the list; a face core leaves out (an overlay, one with no area) has none.
fn figures(d: &Arc<Design>, c: &Arc<Companion>, sel: &UvSelection, faces: &[u32]) -> Result<UvFigures, SohError> {
    let n = faces.len();
    let (mut has, mut px, mut target, mut stretch) = (vec![0u8; n], vec![f64::NAN; n], vec![0.0; n], vec![0.0; n]);
    if n > 0 {
        let at: HashMap<u32, usize> = faces.iter().enumerate().map(|(j, f)| (*f, j)).collect();
        for f in face_figures(d, c, std::slice::from_ref(sel), UvLayer::Base).map_err(|e| said_by("faceFigures", e))? {
            let Some(j) = at.get(&f.face).copied() else { continue };
            has[j] = 1;
            px[j] = f.px_per_ft.unwrap_or(f64::NAN);
            target[j] = f.target;
            stretch[j] = f.stretch;
        }
    }
    Ok(UvFigures { has: has.into(), px: px.into(), target: target.into(), stretch: stretch.into() })
}

/// A refusal with the name of the api's function in front, as a call of that function gives it.
fn said_by(name: &str, e: SohError) -> SohError {
    if e.message.starts_with(name) { e } else { SohError { message: format!("{name}: {}", e.message), ..e } }
}

/// The seams between the faces, six numbers an edge.
fn seams(d: &Arc<Design>, c: &Arc<Companion>, sel: &UvSelection) -> Result<UvSeams, SohError> {
    // They are drawn over the part, and the faces and marks they come from are as stored.
    let at = d.parts.held(sel.part).map(|p| design_stop(p.as_ref())).filter(|m| *m != identity());
    let [mut broken, mut marked, mut cleared] = [(); 3].map(|()| Vec::<f32>::new());
    for e in seam_edges(d, c, std::slice::from_ref(sel), Some(UvLayer::Base)).map_err(|e| said_by("seamEdgeSteps", e))? {
        let to = match e.kind {
            SeamEdgeKind::Break => &mut broken,
            SeamEdgeKind::Marked => &mut marked,
            SeamEdgeKind::Cleared => &mut cleared,
        };
        for q in [e.a, e.b] {
            to.extend(at.as_ref().map_or(q, |m| apply_point(m, &q)).map(|x| x as f32));
        }
    }
    Ok(UvSeams { break_: broken.into(), marked: marked.into(), cleared: cleared.into() })
}

/// By item, its meshes. One call a mesh or so: the worker asks for a few items at a time, so other requests get in between.
pub fn uv_display(a: UvDisplayAsk) -> Result<Vec<Vec<UvDisplayUnit>>, SohError> {
    let (d, c) = (a.on.0.design(), a.on.0.companion());
    let unit = |item: &UvDisplayItem, part: PartId, picked: &FacesOrAll, (state, m): (Option<StateId>, Arc<Mesh>)| {
        let mut faces = listed(&m, picked);
        faces.retain(|f| !m.corners(*f).is_empty());
        let sel = UvSelection { part, faces: FacesOrAll::These(faces.clone()), state: state.map(StateOrAll::One), include: None, fault: None };
        // A mesh with nothing to draw is still answered (with no faces), so the page knows it was asked.
        Ok(UvDisplayUnit {
            part,
            state,
            size: m.faces(),
            geo: item.geo.then(|| geometry(&d.parts.held(part).map_or_else(|| m.clone(), |p| in_ship(p, &m)), &faces)).transpose()?,
            figs: item.figs.then(|| figures(d, c, &sel, &faces)).transpose()?,
            seams: item.seams.then(|| seams(d, c, &sel)).transpose()?,
            faces: faces.iter().map(|f| *f as i32).collect(),
        })
    };
    a.items
        .iter()
        .map(|item| {
            let sel = given_selection(Some(Value::List(vec![item.sel.clone()]))).remove(0);
            shown_meshes(d, &sel)?.into_iter().map(|m| unit(item, sel.part, &sel.faces, m)).collect()
        })
        .collect()
}

/// What the figures were worked out against besides the part (`figsSig`): the texture list as text, the same text as the
/// TypeScript core's, since a page and a worker of different cores compare theirs. Empty for a list that can't be read.
pub fn figures_sign(a: OnAsk) -> Result<String, SohError> {
    let Ok(entry) = surface_of(a.on.0.design(), a.on.0.companion()) else { return Ok(String::new()) };
    Ok(stringify(&Value::List(vec![entry.textures.js(), entry.repeat_size.out()]), None))
}
