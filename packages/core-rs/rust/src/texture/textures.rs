// SPDX-License-Identifier: MIT
//! The texture list's edits: add a texture, rename one, set whether it repeats. Each leaves the design as it is and changes
//! the list, so undo restores the list with the palette. A texture takes no slot until faces use it. applyTexture places a
//! texture on faces. No file is read here; a host places the source image in the design's textures folder first and passes
//! its path.

use crate::companion::surface::{next_texture_id, surface_of};
use crate::companion::surface_paint::layer_file_taken;
use crate::companion::{Companion, CompanionKey, Depth, SurfaceEntry, SurfaceTexture, Text, TexturePlace, TextureSource};
use crate::format::clamp::FaceOf;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::header::{Slot, Stored as StoredPng, IMAGE_WRITE_LIMIT_PX, LIBRARY_TEXTURE_COUNT, PALETTE_SIZE};
use crate::format::part_types::TURRET;
use crate::format::parts::PartId;
use crate::given::{plural, MeshFace, OrAuto};
use crate::js::json::Map;
use crate::js::jsnum::{is_js_whitespace, js_max, js_min, js_round, parse_js_number, to_fixed, to_js_string};
use crate::js::map::{JsMap, JsSet};
use crate::knowledge::textures::texture_library;
use crate::model::args::{field, is_int, js_text, quoted, units_of, FromValue};
use crate::model::change::ChangeEvent;
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use crate::texture::atlas_sheet::option_depth;
use crate::texture::auto_density::thousands;
use crate::texture::charts::face_geom;
use crate::texture::game_projections::{project_uv, ProjectMode, ProjectOptions};
use crate::texture::image::{color_error, png_size, resize_to_limit, Image, PngOptions};
use crate::texture::image_size::{aspect_of, library_size, shown_size, texel_shape};
use crate::texture::make_room::{let_go, may_pack_all};
use crate::texture::pack::{pack_with, ExtraTexture, PackOptions};
use crate::texture::pack_islands::{mesh_of, option_sources, recording_entry, uvs_of};
use crate::texture::paint::flatten::stack_trouble;
use crate::texture::paint::stamp::mark_committed;
use crate::texture::preview::{guess_kind, preview_image, stored_image, visible_error, GuessKindResult, ImagePreview, ImagePreviewKind, PreviewImageOpts, PreviewImageSrc};
use crate::texture::project_hand::grid_of;
use crate::texture::slots::{texture_file, with_slots, MATERIAL_SLOT};
use crate::texture::source_crop::with_part;
use crate::texture::surface_state::{faces_by_slot, has_image, lost_note, picture_of, place_is_stale, same_state_face, slot_of_face, slot_use, turret_ids, uncovered, write_shown, FaceAt, SurfaceSources, WriteFacesChange};
use crate::texture::game_projections::FrameOptions;
use crate::texture::project::{box_uv, facing_uv, fit_uv};
use crate::texture::uv::{face_stretch, resolve_selection, UvSelection};
use crate::texture::uv_edits::{moved_pins, LaidFace, UvEdited};
use crate::texture::wrap::NOTED_STRETCH;
use crate::vec3::{cross, dot, length_hypot, Vec2, Vec3};
use crate::wire::Value;
use std::collections::BTreeMap;
use std::f64::consts::PI;
use std::sync::Arc;

const ADD: &str = "addTexture";
const RENAME: &str = "renameTexture";
const KIND: &str = "setTextureKind";
const APPLY: &str = "applyTexture";

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("addTexture", |a, _| {
        let source = AddTextureSource::read(a.value(0)?.as_ref())?;
        let opts = a.typed_or_default(1, "opts")?;
        Ok(Arc::new(AddTexture::new(source, &opts)?))
    });
    makers.add("renameTexture", |a, _| {
        let id = read_id(a.value(0)?.as_ref(), RENAME)?;
        let name = a.value(1)?.as_ref().and_then(read_name).ok_or_else(|| SohError::new(format!("{RENAME}: a name is text that isn't empty")))?;
        Ok(Arc::new(RenameTexture { id, name }))
    });
    makers.add("setTextureKind", |a, _| {
        let id = read_id(a.value(0)?.as_ref(), KIND)?;
        let Some(Value::Bool(repeats)) = a.value(1)? else { return Err(SohError::new(format!("{KIND}: repeats is true (a Surface) or false (a Picture)"))) };
        Ok(Arc::new(SetTextureKind { id, repeats }))
    });
    makers.add("applyTexture", |a, _| {
        let opts = a.typed_or_default(2, "opts")?;
        let texture = a.typed(1, "texture")?;
        Ok(Arc::new(ApplyTexture::new(crate::texture::uv::given_selection(a.value(0)?), texture, opts)?))
    });
}

fn read_id(v: Option<&Value>, what: &str) -> Result<Text, SohError> {
    v.and_then(units_of).map(|u| Text::from_units(&u)).ok_or_else(|| SohError::new(format!("{what}: the id is text, like tex-3")))
}

/// A name as a caller gives it: text that isn't empty.
fn read_name(v: &Value) -> Option<Text> {
    let units = units_of(v)?;
    (!String::from_utf16_lossy(&units).trim_matches(is_js_whitespace).is_empty()).then(|| Text::from_units(&units))
}

/// A texture's source as addTexture takes it: a PNG with its path in the design's folder, or a library texture.
#[derive(Clone)]
pub enum AddTextureSource {
    Png { png: Vec<u8>, file: Text, original: Option<Text>, name: Option<Text> },
    Library { library: u16, name: Option<Text> },
}

#[derive(Clone, Default)]
pub struct AddTextureOptions {
    pub depth: Option<Depth>,
    pub dither: Option<bool>,
    /// A Surface (true) or a Picture; the kind guess (guess_kind) when left out, and true for a library texture.
    pub repeats: Option<bool>,
}

/// A file's name without its folders and extension: 'textures/deck sign.png' is 'deck sign'.
fn stem_of(file: &Text) -> Text {
    let file = file.to_string();
    let last = file.rsplit('/').next().unwrap_or(&file);
    Text::from(last.rfind('.').filter(|dot| *dot > 0).map_or(last, |dot| &last[..dot]))
}

/// The texture `id` of the list, or a refusal naming the ids there are.
fn texture_of<'a>(entry: &'a SurfaceEntry, id: &Text, what: &str) -> Result<&'a SurfaceTexture, SohError> {
    entry.textures.iter().find(|x| x.id == *id).ok_or_else(|| {
        let ids: Vec<String> = entry.textures.iter().map(|x| x.id.to_string()).collect();
        SohError::new(format!("{what}: there is no texture {}; the textures are {}", quoted(Some(&Value::Str(id.to_string()))), if ids.is_empty() { "none".to_string() } else { ids.join(", ") }))
    })
}

/// The preview's numbers for an added picture, as one note.
fn preview_note(id: &Text, p: &ImagePreview, depth: Depth) -> String {
    let shown = match depth {
        Depth::Auto => p.default_depth,
        Depth::One => 1.0,
        Depth::Eight => 8.0,
        Depth::ThirtyTwo => 32.0,
    };
    let kind = if shown == 32.0 { "full color" } else if shown == 8.0 { "8-bit indexed" } else { "1-bit" };
    format!(
        "Texture {id} is {} x {} px as {kind}: {} bytes of the 120,000,000-byte memory limit, a {}-byte PNG, about {} bytes compressed, {} colors (worst error {} of 255). It takes no slot until faces use it.",
        thousands(p.size.to[0]), thousands(p.size.to[1]), thousands(p.decoded_bytes), thousands(p.png_bytes), thousands(p.compressed_bytes), thousands(p.colors.after), to_js_string(p.error.worst)
    )
}

/// The ids of a companion's textures this version can't use: they stay theirs.
fn unused_ids(c: &Companion) -> Option<&[Value]> {
    c.unused.as_ref().and_then(|u| u.surface.as_deref())
}

/// An edit of the list alone.
fn list_made<'a>(d: &Arc<Design>, notes: Vec<String>, entry: Option<Arc<SurfaceEntry>>) -> Made<'a> {
    recording_entry(Made::new(d.clone(), ChangeEvent::companion(vec![CompanionKey::Surface]).with_notes(notes)), entry)
}

/// addTexture(source, opts?): adds a texture to the list; it takes no slot until faces use it (its place is None). `file` is
/// the source's path from the design's folder ('textures/plates.png'), set by the host after placing it; a PNG source
/// without one is refused, as the list could never find the picture again. `original` names the file it was made from when
/// that wasn't a PNG. The name is `name`, else the file's, else the library texture's. The reply's notes give the
/// preview's numbers (preview_image at the depth). On a design with no list yet, the derived list (surface_of) is kept
/// first.
#[derive(Clone)]
pub struct AddTexture {
    source: TextureSource,
    name: Text,
    depth: Depth,
    dither: bool,
    repeats: bool,
    /// Worked out once, when the edit is made: it may run more than once (an amend, a redo of the same step).
    preview: Option<Arc<ImagePreview>>,
}

impl AddTexture {
    pub fn new(source: AddTextureSource, opts: &AddTextureOptions) -> Result<AddTexture, SohError> {
        let (depth, dither) = (opts.depth.unwrap_or(Depth::Auto), opts.dither.unwrap_or(false));
        let (source, name, preview) = match source {
            AddTextureSource::Library { library, name } => (TextureSource::Library(library), name.unwrap_or_else(|| Text::from(texture_library()[usize::from(library)].name.as_str())), None),
            AddTextureSource::Png { png, file, original, name } => {
                png_size(&png)?; // a PNG, or the refusal saying why
                let preview = preview_image(&PreviewImageSrc::U8s(png), Some(&PreviewImageOpts { depth: Some(depth), dither: Some(dither), max_px: None, compress: None }))?;
                let name = name.unwrap_or_else(|| stem_of(&file));
                (TextureSource::File { file, original }, name, Some(Arc::new(preview)))
            }
        };
        let repeats = opts.repeats.unwrap_or_else(|| preview.as_ref().is_none_or(|p| p.kind == ImagePreviewKind::Surface));
        Ok(AddTexture { source, name, depth, dither, repeats, preview })
    }
}

/// A texture that takes no place yet.
fn new_texture(id: Text, name: Text, source: TextureSource, (depth, dither, repeats): (Depth, bool, bool)) -> SurfaceTexture {
    SurfaceTexture { id, name, source, depth, dither, repeats, place: None, crop: None, source_hash: None, pictures: None, from: None, trim: None, game: None, no_source: false, extra: Default::default() }
}

impl Op for AddTexture {
    fn label(&self) -> String {
        format!("Add texture {}", self.name)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (d, c) = (before.design(), before.companion());
        let entry = surface_of(d, c)?;
        if let TextureSource::File { file, original } = &self.source {
            if let Some(taken) = layer_file_taken(&entry, &[Some(file.clone()), original.clone()]) {
                return Err(SohError::new(format!("{ADD}: {taken} Nothing was changed.")));
            }
        }
        let id = next_texture_id(&entry, unused_ids(c));
        let notes = match (&self.preview, &self.source) {
            (Some(p), _) => std::iter::once(preview_note(&id, p, self.depth)).chain(p.notes.iter().cloned()).collect(),
            (None, TextureSource::Library(n)) => vec![format!("Texture {id} is library texture {n} ({}). It takes no slot until faces use it.", self.name)],
            _ => vec![],
        };
        let mut textures = (*entry.textures).clone();
        textures.push(new_texture(id, self.name.clone(), self.source.clone(), (self.depth, self.dither, self.repeats)));
        Ok(list_made(d, notes, Some(Arc::new(SurfaceEntry { textures: Arc::new(textures), ..(*entry).clone() }))))
    }
}

/// An edit of one texture of the list: `change` gives it as it is after, None when that is as it was.
fn texture_edit<'a>(before: &State, id: &Text, what: &str, change: impl FnOnce(&SurfaceTexture) -> Option<SurfaceTexture>) -> Result<Made<'a>, SohError> {
    let entry = surface_of(before.design(), before.companion())?;
    let after = change(texture_of(&entry, id, what)?).map(|t| {
        let textures = entry.textures.iter().map(|x| if x.id == *id { t.clone() } else { x.clone() }).collect();
        Arc::new(SurfaceEntry { textures: Arc::new(textures), ..(*entry).clone() })
    });
    Ok(list_made(before.design(), vec![], after))
}

/// renameTexture(id, name): renames texture `id`; refused for an id the list doesn't hold, or an empty name.
#[derive(Clone)]
pub struct RenameTexture {
    pub id: Text,
    pub name: Text,
}

impl Op for RenameTexture {
    fn label(&self) -> String {
        format!("Rename texture {}", self.name)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        texture_edit(before, &self.id, RENAME, |t| (t.name != self.name).then(|| SurfaceTexture { name: self.name.clone(), ..t.clone() }))
    }
}

/// setTextureKind(id, repeats): sets whether texture `id` repeats (a Surface) or is laid once (a Picture); refused for an
/// id the list doesn't hold.
#[derive(Clone)]
pub struct SetTextureKind {
    pub id: Text,
    pub repeats: bool,
}

impl Op for SetTextureKind {
    fn label(&self) -> String {
        if self.repeats { "Make texture a Surface" } else { "Make texture a Picture" }.to_string()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let entry = surface_of(before.design(), before.companion())?;
        let t = texture_of(&entry, &self.id, KIND)?;
        // A Picture is laid once and may be cut to share a sheet, where strips have no place.
        let lost = t.trim.is_some() && !self.repeats;
        if t.repeats == self.repeats && !lost {
            return Ok(list_made(before.design(), vec![], None));
        }
        let now = SurfaceTexture { repeats: self.repeats, trim: t.trim.clone().filter(|_| self.repeats), ..t.clone() };
        let notes = if lost { vec![format!("The strips of {} are gone, as a Picture may share a sheet with others. Undo brings them back.", t.name)] } else { vec![] };
        let textures = entry.textures.iter().map(|x| if x.id == self.id { now.clone() } else { x.clone() }).collect();
        Ok(list_made(before.design(), notes, Some(Arc::new(SurfaceEntry { textures: Arc::new(textures), ..(*entry).clone() }))))
    }
}

// ------------------------------------------------------------------ applyTexture

/// The texture applyTexture puts on faces: one of the list's (its id), a library texture, or a new picture's PNG.
#[derive(Clone)]
pub enum ApplySource {
    Id(Text),
    Library(u16),
    Png { png: Vec<u8>, name: Option<Text>, file: Option<Text>, repeats: Option<bool>, depth: Option<Depth>, dither: Option<bool>, original: Option<Text> },
}

#[derive(Clone, Default)]
pub struct ApplyTextureOptions {
    /// How the UVs are laid: 'keep' (as they are), or a projection; left out, they are kept when usable (a Surface's v scaled
    /// to keep its proportions on an image of another shape), else 'repeat' for a Surface and 'fit' for a Picture. 'repeat',
    /// 'box', 'cylinder' and 'plane' keep the image's shape: a repeat is `size` wide and as high as the image's shape makes
    /// it. 'facing' is the game's By Facing, whose repeat is `size` both ways.
    pub projection: Option<ApplyTextureOptionsProjection>,
    /// Feet across one repeat, for a Surface: the list's repeat size, else 2. Refused for a Picture.
    pub size: Option<f64>,
    /// 'auto' (its slot, a free one, else the automatic repack) or a slot number.
    pub slot: Option<OrAuto>,
    pub sources: Option<SurfaceSources>,
}

named! {
    pub enum ApplyTextureOptionsProjection {
        Keep = "keep",
        Repeat = "repeat",
        Facing = "facing",
        BoxArea = "box",
        Cylinder = "cylinder",
        Plane = "plane",
        Fit = "fit",
    }
}

const PROJECTIONS: &str = "keep, repeat, facing, box, cylinder, plane, fit";
const DEFAULT_REPEAT_FT: f64 = 2.0;

/// Each face's corner UVs.
type FaceUvLists = Vec<Vec<Vec2>>;

/// By Facing one mesh at a time, as the game unwraps by facing one part at a time, and a door's, gear's, lift's or turret's
/// current state only (AuScParts, OpenShoresMain@1c4a45c src/lib/data/designs/auscparts.cpp:4315-4327; AuScMeshBase,
/// OpenShoresMain@1c4a45c src/lib/data/designs/auscparts.cpp:9324-9327; AuScStatePart, OpenShoresMain@1c4a45c
/// src/lib/data/designs/auscparts.cpp:11074-11080): each part's, or each state's, faces find their references among their
/// own. Here each picked state is a mesh of its own. The UVs come back in `picked`'s order.
pub fn facing_by_mesh(picked: &[FaceAt], size: f64) -> Result<FaceUvLists, SohError> {
    let mut meshes: JsMap<_, Vec<usize>> = JsMap::new();
    for (i, x) in picked.iter().enumerate() {
        meshes.get_or_set((x.part, x.state), Vec::new).push(i);
    }
    let mut out = vec![vec![]; picked.len()];
    for idx in meshes.values() {
        let faces: Vec<FaceOf<'_>> = idx.iter().map(|i| face_of(&picked[*i])).collect();
        for (i, uvs) in idx.iter().zip(facing_uv(&faces, size, &FrameOptions::default())?) {
            out[*i] = uvs;
        }
    }
    Ok(out)
}

fn face_of(x: &FaceAt) -> FaceOf<'_> {
    (&x.f.mesh, x.f.face)
}

/// A projection laid mesh by mesh, one fit shared across parts (every picked face shares the one fit, so a sign across two
/// door leaves reads as one picture). A door's, gear's, lift's or turret's states are never fitted together, so a picture
/// doesn't slide as the part moves: when the picked states of a part pick the same faces, each with the same triangles
/// (same_state_face, R5), only its first state joins the shared fit, with the faces of parts with no states and every other
/// such part's first state, and its other states take those UVs face by face: the picture rides on the part. A part whose
/// states differ is laid state by state, each state number of those parts together. The UVs come back in `picked`'s order.
pub fn lay_by_mesh(picked: &[FaceAt], project: &dyn Fn(&[FaceOf<'_>]) -> Result<FaceUvLists, SohError>, turrets: &JsSet<u32>) -> Result<FaceUvLists, SohError> {
    let mut shared: Vec<usize> = vec![];
    let mut parts: JsMap<PartId, BTreeMap<u8, Vec<usize>>> = JsMap::new();
    for (i, x) in picked.iter().enumerate() {
        match x.state {
            None => shared.push(i),
            Some(s) => parts.get_or_set(x.part, BTreeMap::new).entry(s.0).or_default().push(i),
        }
    }
    let mut copies: Vec<(Vec<usize>, Vec<usize>)> = vec![];
    let mut apart: JsMap<u8, Vec<usize>> = JsMap::new();
    for (part, states) in parts.into_entries() {
        // The shared rule (same_state_face, R5): the same index, triangle count and slot, and never a turret's states.
        let ty = if turrets.has(&u32::from(part.0)) { TURRET } else { 0 };
        let first = states.values().next().cloned().unwrap_or_default();
        let mut same = true;
        for idx in states.values() {
            same = same && idx.len() == first.len();
            for (i, k) in idx.iter().zip(&first) {
                same = same && picked[*i].face == picked[*k].face && same_state_face(ty, face_of(&picked[*k]), face_of(&picked[*i]))?;
            }
        }
        if same {
            copies.extend(states.into_values().skip(1).map(|to| (first.clone(), to)));
            shared.extend(first);
        } else {
            states.into_iter().for_each(|(state, idx)| apart.get_or_set(state, Vec::new).extend(idx));
        }
    }
    let mut out = vec![vec![]; picked.len()];
    for idx in std::iter::once(&shared).chain(apart.values()).filter(|idx| !idx.is_empty()) {
        let faces: Vec<FaceOf<'_>> = idx.iter().map(|i| face_of(&picked[*i])).collect();
        for (i, uvs) in idx.iter().zip(project(&faces)?) {
            out[*i] = uvs;
        }
    }
    for (from, to) in copies {
        for (i, k) in to.into_iter().zip(from) {
            out[i] = out[k].clone();
        }
    }
    Ok(out)
}

/// A mesh's faces' UVs, corner by corner, of the game's projection of `faces`.
fn projected(faces: &[MeshFace], mode: ProjectMode, grid: &[f64; 16], opts: &ProjectOptions) -> Result<FaceUvLists, SohError> {
    let m = project_uv(&mesh_of(faces.iter()), mode, grid, opts)?;
    Ok((0..m.faces()).map(|f| m.corners(f).map(|c| m.uv.at(c)).collect()).collect())
}

/// The faces a projection is laid on, held on to.
fn held_faces(picked: &[FaceAt], faces: &[FaceOf<'_>]) -> Vec<MeshFace> {
    faces.iter().filter_map(|(m, f)| picked.iter().find(|x| std::ptr::eq(&*x.f.mesh, *m)).map(|x| MeshFace { mesh: x.f.mesh.clone(), face: *f })).collect()
}

/// The game's Project (project_uv 'planar') on a grid plane facing the faces: its Z their area-weighted outward normal, its
/// Y the design's up as it lies there (forward on a floor or ceiling), its X = Y × Z, through the origin; size feet a
/// repeat. u runs right and v up as one looks at the faces.
fn plane_uv(faces: &[MeshFace], size: f64) -> Result<FaceUvLists, SohError> {
    let mut sum = [0.0; 3];
    for f in faces {
        let g = face_geom((&f.mesh, f.face));
        for k in 0..3 {
            sum[k] += g.normal[k] * g.area;
        }
    }
    let l = Some(length_hypot(&sum)).filter(|l| *l != 0.0 && !l.is_nan()).unwrap_or(1.0);
    let z: Vec3 = if l > 1e-9 { sum.map(|s| s / l) } else { [0.0, 0.0, 1.0] };
    let up: Vec3 = if z[2].abs() > 0.9 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] };
    let d = dot(&up, &z);
    let y: Vec3 = std::array::from_fn(|k| up[k] - z[k] * d);
    let ly = length_hypot(&y);
    let y = y.map(|v| v / ly);
    projected(faces, ProjectMode::Planar, &grid_of(&cross(&y, &z), &y, &z, &[0.0; 3]), &ProjectOptions { size: Some(size), reps: None })
}

/// The game's Cylindrical (project_uv 'cylindrical', round grid X) with grid X along the design axis the faces' bounds are
/// longest on, through the bounds' middle; v is size feet a repeat along it, and u has as many repeats round the turn as
/// the widest corner's circumference holds (at least 1), so a repeat is about square there. The grid is right-handed with
/// X along +axis and Y, Z the next two axes in turn, which reads unmirrored from outside.
fn cylinder_uv(faces: &[MeshFace], size: f64) -> Result<FaceUvLists, SohError> {
    let corners = || faces.iter().flat_map(|f| f.mesh.corners(f.face).map(|c| *f.mesh.shape.pos.view().at(c)));
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in corners() {
        for k in 0..3 {
            (lo[k], hi[k]) = (js_min(lo[k], p[k]), js_max(hi[k], p[k]));
        }
    }
    let axis = (0..3).fold(0, |b, k| if hi[k] - lo[k] > hi[b] - lo[b] { k } else { b });
    let e = |k: usize| -> Vec3 { std::array::from_fn(|i| if i == k { 1.0 } else { 0.0 }) };
    let (y, z) = ((axis + 1) % 3, (axis + 2) % 3);
    let o: Vec3 = std::array::from_fn(|k| (lo[k] + hi[k]) / 2.0);
    let r = corners().fold(1e-6, |r, p| js_max(r, crate::js::jsmath::hypot(&[p[y] - o[y], p[z] - o[z]])));
    let reps = js_max(1.0, js_min(65535.0, js_round((2.0 * PI * r) / size)));
    projected(faces, ProjectMode::Cylindrical, &grid_of(&e(axis), &e(y), &e(z), &o), &ProjectOptions { size: Some(size), reps: Some(reps) })
}

/// How far a picture's UVs may stretch it, measured in its pixels, and still be kept: 5%, so its aspect holds.
const PICTURE_STRETCH: f64 = 0.05;

/// Whether a UV lies on a picture, a hair past its edges allowed.
fn on_picture(q: &Vec2) -> bool {
    q.iter().all(|x| *x >= -1e-4 && *x <= 1.0 + 1e-4)
}

/// Whether a UV lies off a picture; one that is no number doesn't.
fn off_picture(q: &Vec2) -> bool {
    q.iter().any(|x| *x < -1e-4 || *x > 1.0 + 1e-4)
}

/// Whether a face can show an image of `size` with the UVs `own` (3 a triangle): no triangle flattened to a line, and its
/// pixels stretched at most NOTED_STRETCH; for a picture, every corner in 0-1 and its pixels stretched at most
/// PICTURE_STRETCH, so its aspect is kept.
fn usable_uvs(f: FaceOf<'_>, own: &[Vec2], size: &Vec2, picture: bool) -> bool {
    let px = if picture { *size } else { texel_shape(size) };
    if picture && own.iter().any(off_picture) {
        return false;
    }
    let tris = own.as_chunks::<3>().0;
    if tris.iter().any(|[a, b, c]| ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs() < 1e-12) {
        return false;
    }
    let uvs: Vec<[Vec2; 3]> = tris.iter().map(|t| t.map(|q| [q[0] * px[0], q[1] * px[1]])).collect();
    let s = face_stretch(f, &face_geom(f), &uvs).stretch;
    s.is_finite() && s <= if picture { PICTURE_STRETCH } else { NOTED_STRETCH }
}

/// A new picture, decoded and stored once (its depth by the import rule), when the edit is made.
struct NewPicture {
    img: Image,
    png: Vec<u8>,
    depth: Depth,
    dither: bool,
    repeats: bool,
    name: Text,
    file: Option<Text>,
    original: Option<Text>,
    note: Option<String>,
}

#[derive(Clone)]
enum Applied {
    Id(Text),
    Library(u16),
    New(Arc<NewPicture>),
}

/// applyTexture(faces, texture, opts?): puts a texture on the picked faces as one undo step. The texture is one of the
/// list's (its id), a library texture (the list's, or added), or a new picture ({ png, name?, file?, original?, repeats?,
/// depth?, dither? }: added at that depth; a Surface when its edges match, else a Picture, unless `repeats` says). It is
/// placed: its own slot or rect when it has one; slot `opts.slot` when named (a library texture never goes on slot 1, whose
/// hull material shows whenever it holds no image; a slot faces outside the pick use is refused); else a free slot
/// (unpinned, no face uses it, those holding nothing first, an image last); else the palette is repacked (packPalette's
/// rule) with it, in the same step. The faces take its slot and their UVs. With no projection named they keep the UVs they
/// have when every face's are usable (every corner in 0-1 for a picture, no triangle flattened, its texels stretched at
/// most NOTED_STRETCH). On a Surface each face's v is scaled first, by the new image's width over height over that of the
/// image the face shows now, so the texture keeps its proportions; images of one shape leave the UVs as they are. v is
/// scaled about 0 on every face: one map takes equal UVs to equal UVs, so joined faces stay joined, faces that meet whole
/// repeats of u apart (a texture wrapped round a tube) still meet, and going back to the first image brings the first UVs
/// back. UVs laid for this image before it is put on want 'keep', which never changes them. Else every picked face is
/// projected, 'repeat' (By Facing's frame, a repeat as high as the image's shape makes it) for a Surface and 'fit'
/// (covered, aspect kept, centered) for a Picture, or as `opts.projection` asks; a sheet piece's UVs land in its rect.
/// `size` is feet across a repeat (the list's repeat size, else 2), and the size sent becomes the list's repeat size; a
/// Picture refuses it, since it is fitted to the faces instead. Every picked face is taken, flat-color and effect faces
/// too; a face with no area is left and noted. The notes say which slot, the faces projected, what moved and any color
/// reduced.
#[derive(Clone)]
pub struct ApplyTexture {
    faces: Vec<UvSelection>,
    texture: Applied,
    opts: ApplyTextureOptions,
}

impl ApplyTexture {
    pub fn new(faces: Vec<UvSelection>, texture: ApplySource, opts: ApplyTextureOptions) -> Result<ApplyTexture, SohError> {
        let texture = match texture {
            ApplySource::Id(id) => Applied::Id(id),
            ApplySource::Library(id) => Applied::Library(id),
            ApplySource::Png { png, name, file, repeats, depth, dither, original } => {
                let [w, h] = png_size(&png)?;
                let limit = f64::from(IMAGE_WRITE_LIMIT_PX);
                let over = w > limit || h > limit;
                let src = if over { Image::from_png(&resize_to_limit(&png, None)?.png)? } else { Image::from_png(&png)? };
                // At the depth the import preview chose (addTexture's rule), 'auto' when left out.
                let (depth, dither) = (depth.unwrap_or(Depth::Auto), dither == Some(true));
                let img = stored_image(&src, depth, dither)?;
                let name = name.unwrap_or_else(|| file.as_ref().map_or_else(|| Text::from("Picture"), stem_of));
                // Stored as an import stores it (indexed by default); a reduction is said with its error, and whether it
                // shows. Shrunk to the game's limit: said as the import preview says it.
                let mut said = vec![];
                if over {
                    said.push(format!("The image is {} x {} pixels, over the {} pixel limit, so it comes in at {} x {}.", thousands(w), thousands(h), thousands(limit), thousands(f64::from(src.width)), thousands(f64::from(src.height))));
                }
                if img.data != src.data {
                    let e = color_error(&[[src.clone(), img.clone()]])?;
                    if e.worst > 0.0 {
                        let shows = if visible_error(&src, &img)?.visible { "shows, and add_texture with depth 32 keeps every color" } else { "doesn't show" };
                        said.push(format!(
                            "{name} came in with {} colors of its {} (worst {} of 255, mean {}); the change {shows}.",
                            thousands(img.color_count() as f64), thousands(src.color_count() as f64), to_js_string(e.worst), to_fixed(e.mean, 3)
                        ));
                    }
                }
                let repeats = match repeats {
                    Some(r) => r,
                    None => guess_kind(&src)? == GuessKindResult::Surface,
                };
                let png = img.to_png(&PngOptions { depth: Some(depth), ..PngOptions::default() })?;
                Applied::New(Arc::new(NewPicture { img, png, depth, dither, repeats, name, file, original, note: (!said.is_empty()).then(|| said.join(" ")) }))
            }
        };
        Ok(ApplyTexture { faces, texture, opts })
    }
}

impl Op for ApplyTexture {
    fn label(&self) -> String {
        "Apply texture".to_string()
    }

    fn sources(&self) -> Option<&SurfaceSources> {
        self.opts.sources.as_ref()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        Ok(self.on(before.design(), before.companion())?.made())
    }
}

impl ApplyTexture {
    /// The texture as the list has it or will, and whether it is new there.
    fn listed(&self, entry: &Arc<SurfaceEntry>, c: &Companion, palette: &[Slot]) -> Result<(SurfaceTexture, bool), SohError> {
        let next = || next_texture_id(entry, unused_ids(c));
        Ok(match &self.texture {
            Applied::Id(id) => {
                let mut t = texture_of(entry, id, APPLY)?.clone();
                // A place its slot contradicts (an edit wrote the slot without the list): placed afresh.
                if place_is_stale(&t, palette) {
                    t.place = None;
                }
                (t, false)
            }
            Applied::Library(id) => match entry.textures.iter().find(|x| matches!(x.source, TextureSource::Library(l) if l == *id)) {
                Some(t) => (t.clone(), false),
                None => (new_texture(next(), Text::from(texture_library()[usize::from(*id)].name.as_str()), TextureSource::Library(*id), (Depth::Auto, false, true)), true),
            },
            Applied::New(p) => {
                let source = p.file.as_ref().map_or(TextureSource::Slot(0), |file| TextureSource::File { file: file.clone(), original: p.original.clone() });
                (new_texture(next(), p.name.clone(), source, (p.depth, p.dither, p.repeats)), true)
            }
        })
    }

    /// The edit on a design.
    pub fn on(&self, d: &Arc<Design>, c: &Arc<Companion>) -> Result<UvEdited, SohError> {
        use ApplyTextureOptionsProjection as P;
        let (what, opts) = (APPLY, &self.opts);
        let refuse = |m: String| SohError::new(format!("{what}: {m}"));
        let entry = surface_of(d, c)?;
        let palette = &d.head.header.slots;
        let new_pic = if let Applied::New(p) = &self.texture { Some(&**p) } else { None };
        if let Some(taken) = new_pic.and_then(|p| layer_file_taken(&entry, &[p.file.clone(), p.original.clone()])) {
            return Err(refuse(format!("{taken} Nothing was changed.")));
        }
        // ---- the texture
        let (t, is_new) = self.listed(&entry, c, palette)?;
        let place = t.place.as_ref();
        let on_slot = |s: u8| place.is_some_and(|p| p.slot == u16::from(s));
        // A texture sourced from its slot stands for what the slot holds: a library texture there is that library texture.
        let library = match &t.source {
            TextureSource::Library(l) => Some(*l),
            TextureSource::Slot(s) => place.filter(|p| p.slot == *s && p.slot != u16::from(MATERIAL_SLOT)).and_then(|p| palette.get(usize::from(p.slot))).filter(|s| !has_image(s) && s.tex_lib_id < LIBRARY_TEXTURE_COUNT).map(|s| s.tex_lib_id),
            _ => None,
        };
        if !t.repeats && opts.size.is_some() {
            return Err(refuse(format!("Size is for repeating textures; {} is fitted to the faces instead.", t.name)));
        }
        let asked = match opts.slot {
            Some(OrAuto::Is(s)) => Some(s as u8),
            _ => None,
        };
        if library.is_some() && asked == Some(MATERIAL_SLOT) {
            return Err(refuse("slot 1 shows the hull material whenever it holds no image, so a library texture can't go there. Choose another slot, or leave the slot to Drydock.".to_string()));
        }
        // The hull material: slot 1 with no image. It has no picture to copy, and needs none, as the game shows it there by itself.
        let material = matches!(t.source, TextureSource::Slot(s) if s == u16::from(MATERIAL_SLOT)) && !palette.get(usize::from(MATERIAL_SLOT)).is_some_and(has_image);
        if material && asked.is_some_and(|s| s != MATERIAL_SLOT) {
            return Err(refuse(format!("{} shows on slot 1 alone, so it can't go to another slot. Nothing was changed.", t.name)));
        }
        let none = SurfaceSources::new();
        let sources = opts.sources.as_ref().unwrap_or(&none);
        let mut pic = if new_pic.is_some() || library.is_some() { None } else { picture_of(&t, palette, sources, &entry, d)? };
        let picture: Option<Image> = new_pic.map(|p| p.img.clone()).or_else(|| pic.as_ref().map(|p| p.img.clone()));
        if !material && library.is_none() && picture.is_none() {
            let why = if let TextureSource::Stack(id) = &t.source {
                format!("it is on no slot, and {}", stack_trouble(&entry, id.as_str().unwrap_or("")).unwrap_or_else(|| "its layers can't be drawn".to_string()))
            } else {
                "no source and no stored image".to_string()
            };
            return Err(refuse(format!("{} has no picture to show ({why}). Nothing was changed.", t.name)));
        }
        // ---- the faces
        let mut picked: Vec<FaceAt> = vec![];
        let mut left: Vec<String> = vec![];
        // The selection's own default: a whole part leaves its flat-color, overlay and effect faces unless include is 'all'.
        for m in resolve_selection(d, &self.faces, what)? {
            left.extend(m.skipped.iter().map(|s| s.why.clone()));
            picked.extend(m.picked.iter().map(|i| FaceAt { part: m.part, state: m.state, face: *i, f: MeshFace { mesh: m.faces.clone(), face: *i } }));
        }
        if picked.is_empty() {
            let why = left.first().map_or(String::new(), |w| format!(" ({w})"));
            return Err(refuse(format!("the selection holds no face to texture{why}. Nothing was changed.")));
        }
        // ---- the UVs on the texture's own picture
        let size = opts.size.or(entry.repeat_size).unwrap_or(DEFAULT_REPEAT_FT);
        // A picture is fitted to its faces, never repeated: signs, screens and decals are never tiled.
        if !t.repeats {
            if opts.projection.is_some_and(|p| p != P::Fit && p != P::Keep) {
                return Err(refuse(format!("{} is a picture, so it is fitted to the faces, never repeated; leave the projection out, or use 'fit'. Nothing was changed.", t.name)));
            }
            if opts.projection == Some(P::Keep) && picked.iter().any(|x| uvs_of(&x.f).any(|t| t.iter().any(off_picture))) {
                return Err(refuse(format!("{} is a picture, so its faces' UVs must stay within it; these run past it and would repeat it. Fit it instead (leave the projection out). Nothing was changed.", t.name)));
            }
        }
        // A texture that stays where it is shows what its place holds, whatever shape its source file has been given since:
        // the faces are fitted to that.
        let stays = place.filter(|_| asked.is_none_or(on_slot));
        let held = match stays.and_then(|p| Some((p, palette.get(usize::from(p.slot)).filter(|s| has_image(s))?.image.as_ref()?))) {
            Some((TexturePlace { rect: Some([_, _, w, h]), .. }, _)) => Some([f64::from(*w), f64::from(*h)]),
            Some((_, image)) => Some(png_size(&image.png.bytes)?),
            None => None,
        };
        let drawn = picture.as_ref().map(|p| [f64::from(p.width), f64::from(p.height)]);
        let shape = held.or(drawn).unwrap_or_else(|| if material { shown_size(None, MATERIAL_SLOT) } else { library_size(PartId(library.unwrap_or(0))) });
        // Automatic (no projection named) keeps a repeating texture's proportions: each face's v goes by the shape of the
        // image it will show over the shape of the one it shows now. The texture's own slot is left as it is, so what that
        // slot holds is the image it will show. A piece of a sheet can't repeat, so its faces' UVs aren't scaled.
        let shown: Vec<f64> = palette.iter().enumerate().map(|(i, p)| aspect_of(&shown_size(Some(p), i as u8))).collect();
        let its = stays.map_or_else(|| aspect_of(&shape), |p| shown[usize::from(p.slot)]);
        let slots: Vec<u8> = picked.iter().map(|x| slot_of_face(face_of(x))).collect::<Result<_, _>>()?;
        let scales = opts.projection.is_none() && t.repeats && place.is_none_or(|p| p.rect.is_none());
        let ratios: Vec<f64> = slots.iter().map(|s| if scales { its / shown[usize::from(*s)] } else { 1.0 }).collect();
        let kept_uvs: FaceUvLists = picked.iter().zip(&ratios).map(|(x, k)| uvs_of(&x.f).flatten().map(|q| [q[0], q[1] * k]).collect()).collect();
        let projection = opts.projection.unwrap_or_else(|| {
            let keepable = picked.iter().zip(&kept_uvs).all(|(x, own)| usable_uvs(face_of(x), own, &shape, !t.repeats));
            if keepable { P::Keep } else if t.repeats { P::Repeat } else { P::Fit }
        });
        // A repeat `size` wide is as high as the image's shape makes it, however it is laid but by the game's By Facing.
        let tall = aspect_of(&shape);
        let turrets = turret_ids(d);
        let laid = |project: &dyn Fn(&[FaceOf<'_>]) -> Result<FaceUvLists, SohError>| lay_by_mesh(&picked, project, &turrets);
        let mut uvs = match projection {
            P::Keep => kept_uvs,
            P::Facing | P::Repeat => facing_by_mesh(&picked, size)?,
            P::BoxArea => laid(&|g| box_uv(g, size))?,
            P::Plane => laid(&|g| plane_uv(&held_faces(&picked, g), size))?,
            P::Cylinder => laid(&|g| cylinder_uv(&held_faces(&picked, g), size))?,
            P::Fit => laid(&|g| fit_uv(g, shape[0], shape[1]))?,
        };
        if tall != 1.0 && matches!(projection, P::Repeat | P::BoxArea | P::Plane | P::Cylinder) {
            uvs.iter_mut().flatten().for_each(|q| q[1] *= tall);
        }
        // Pins go with the corners that moved, as under every UV edit.
        let scaled: Vec<LaidFace> = if projection == P::Keep { picked.iter().zip(&uvs).zip(&ratios).filter(|(_, k)| **k != 1.0).map(|((at, uvs), _)| LaidFace { at: at.clone(), uvs: uvs.clone() }).collect() } else { vec![] };
        let with_pins = |e: &Arc<SurfaceEntry>| moved_pins(e, &scaled, d, crate::companion::UvLayer::Base);
        let faces_text = |n: usize| plural(n as f64, "face", "faces");
        let mut notes: Vec<String> = vec![];
        if projection != P::Keep {
            let ft = to_js_string(size);
            let sized = if tall == 1.0 || projection == P::Facing { format!("{ft} ft a repeat") } else { format!("{ft} ft across a repeat and {} ft up it", to_js_string(parse_js_number(&to_fixed(size / tall, 4)))) };
            let how = match projection {
                P::Fit => format!("fitted with {}, aspect kept and centered", t.name),
                P::Facing | P::Repeat => format!("projected by facing at {sized}"),
                p => format!("projected by {} at {sized}", p.name()),
            };
            notes.push(format!("{} {how}.", faces_text(picked.len())));
        }
        if !scaled.is_empty() {
            notes.push(format!("{} kept the texture's proportions: {} UVs were scaled in v, since {} isn't the shape of the image shown before.", faces_text(scaled.len()), if scaled.len() == 1 { "its" } else { "their" }, t.name));
        }
        let kept = if projection == P::Keep { picked.len() - scaled.len() } else { 0 };
        if kept > 0 {
            notes.push(format!("{} kept {} UVs.", faces_text(kept), if kept == 1 { "its" } else { "their" }));
        }
        notes.extend(new_pic.and_then(|p| p.note.clone()));
        if pic.as_ref().is_some_and(|p| p.lost == Some(true)) {
            notes.push(lost_note(&[t.name.to_string()]));
        }
        if !left.is_empty() {
            let why: Vec<String> = left.iter().cloned().collect::<JsSet<String>>().iter().cloned().collect();
            notes.push(format!("{} left as {}: {}.", faces_text(left.len()), if left.len() == 1 { "it was" } else { "they were" }, why.join("; ")));
        }
        // ---- the slot
        let Some(counts) = slot_use(d)? else {
            faces_by_slot(d, what)?; // the refusal naming the part that doesn't decode
            return Err(SohError::arg("a design whose faces can't be counted"));
        };
        let mut mine = [0.0; PALETTE_SIZE];
        slots.iter().for_each(|s| mine[usize::from(*s)] += 1.0);
        let others = |s: u8| counts[usize::from(s)] - mine[usize::from(s)];
        let holds_it = |s: u8| library.is_some_and(|l| !has_image(&palette[usize::from(s)]) && palette[usize::from(s)].tex_lib_id == l && s != MATERIAL_SLOT);
        let mut rect: Option<[u16; 4]> = None;
        let slot: Option<u8> = if let Some(slot) = asked {
            // Its own sheet's slot named: it stays the piece it is. Another slot for a piece is refused.
            if let Some(TexturePlace { slot: s, rect: Some(r) }) = place {
                if *s != u16::from(slot) {
                    return Err(refuse(format!("{} is a piece of the sheet in slot {s}, so it can't move to slot {slot} on its own; apply it without a slot, or pack the palette. Nothing was changed.", t.name)));
                }
                rect = Some(*r);
            }
            let n = others(slot);
            if n != 0.0 && !on_slot(slot) && !holds_it(slot) && !material {
                if crate::interior::lent::lent_slots(d, c)?.iter().any(|l| l.slot == slot) {
                    return Err(refuse(format!("slot {slot} has default floors or ceilings on it. Nothing was changed.")).for_room(1));
                }
                let one = n == 1.0;
                return Err(refuse(format!(
                    "{} not selected {} slot {slot}, so {} can't take it without changing how {}. Choose a free slot, or leave the slot to Drydock. Nothing was changed.",
                    plural(n, "face", "faces"), if one { "uses" } else { "use" }, t.name, if one { "it looks" } else { "they look" }
                )));
            }
            Some(slot)
        } else if let Some(p) = place {
            rect = p.rect;
            Some(p.slot as u8)
        } else if material {
            Some(MATERIAL_SLOT)
        } else {
            let rank = |s: u8| {
                let p = &palette[usize::from(s)];
                if holds_it(s) { 0 } else if has_image(p) { 4 } else if s == MATERIAL_SLOT { 3 } else if p.tex_lib_id < LIBRARY_TEXTURE_COUNT { 2 } else { 1 }
            };
            // The one that shows this library texture already, whoever is on it: a second copy would take a slot for nothing.
            let shown = (0..PALETTE_SIZE as u8).filter(|s| holds_it(*s) && others(*s) > 0.0).max_by_key(|s| (mine[usize::from(*s)] > 0.0, std::cmp::Reverse(*s)));
            let free = || (0..PALETTE_SIZE as u8)
                .filter(|s| !entry.pins.contains(s) && others(*s) == 0.0 && (mine[usize::from(*s)] > 0.0 || !has_image(&palette[usize::from(*s)])) && !(library.is_some() && *s == MATERIAL_SLOT)).min_by_key(|s| (rank(*s), *s));
            shown.or_else(free)
        };
        let within = uvs.iter().flatten().all(on_picture);
        let Some(slot) = slot else {
            // ---- no free slot: the automatic repack, in this same step, once nothing cheaper gives one
            if !may_pack_all() {
                return Err(refuse(format!("no slot is free for {}. Nothing was changed.", t.name)).for_room(1));
            }
            let stored = pic.as_mut().and_then(|p| p.stored.take());
            let extra = ExtraTexture { texture: t.clone(), is_new, picture, stored: stored.as_deref(), library: library.map(f64::from), faces: picked.clone(), uvs: uvs.clone(), tiles: t.repeats || !within };
            let p = pack_with(d, c, sources, &PackOptions::default(), &[extra])?;
            let design = uncovered(&p.design, picked.iter().map(|x| (x.part, x.state, x.face)))?;
            let at = p.entry.textures.iter().find(|x| x.id == t.id).and_then(|x| x.place.as_ref());
            let at = at.map_or(String::new(), |at| format!(" (slot {}{})", at.slot, if at.rect.is_some() { ", on a shared sheet" } else { "" }));
            let mut said = vec![format!("No slot was free, so the palette was repacked to make room for {}{at}.", t.name)];
            said.append(&mut notes);
            said.extend(p.plan.notes);
            return Ok(UvEdited { design, told: ChangeEvent::unknown().with_notes(said), entry: Some(with_pins(&p.entry)) });
        };
        // ---- its slot: the palette entry, the faces' slot and UVs (in its rect on a sheet)
        let takes = rect.is_none() && !on_slot(slot) && !material;
        // What the slot held stays in the list with its picture.
        let off = if takes && has_image(&palette[usize::from(slot)]) { let_go(d, c, &entry, slot, Some(sources))? } else { None };
        notes.extend(off.iter().flat_map(|x| x.notes()));
        let entry = off.map_or(entry, |x| x.entry);
        let mut design = d.clone();
        if takes && !holds_it(slot) {
            let png = match (library, new_pic, &picture) {
                (Some(_), ..) => None,
                (_, Some(p), _) => Some(p.png.clone()),
                (_, _, Some(p)) => Some(p.to_png(&PngOptions { depth: Some(Depth::Auto), ..PngOptions::default() })?),
                _ => None,
            };
            let name = png.as_ref().map(|_| t.name.to_units().into());
            let at = Slot { tex_lib_id: library.unwrap_or(0), image: png.as_deref().map(StoredPng::new), name };
            design = with_slots(d, |s| s[usize::from(slot)] = at)?;
        }
        if let Some(rect) = rect {
            if !within {
                return Err(refuse(format!("{} is a piece of the sheet in slot {slot}, so its faces' UVs must stay within its picture; these run past it. Fit it (projection: 'fit'), or pack it into a slot of its own. Nothing was changed.", t.name)));
            }
            let image = palette[usize::from(slot)].image.as_ref().ok_or_else(|| SohError::arg("a sheet with no image"))?;
            let [sw, sh] = png_size(&image.png.bytes)?;
            let [x, y, w, h] = rect.map(f64::from);
            uvs.iter_mut().flatten().for_each(|q| *q = [(x + q[0] * w) / sw, 1.0 - (y + (1.0 - q[1]) * h) / sh]);
        }
        let changes: Vec<WriteFacesChange> = picked.into_iter().zip(uvs).map(|(at, uvs)| WriteFacesChange { at, slot: Some(slot), uvs: Some(uvs) }).collect();
        design = write_shown(&design, &changes)?;
        notes.insert(0, format!("{} is on slot {slot}{}{}.", t.name, if rect.is_none() { ", its own slot" } else { ", on a shared sheet" }, if is_new { "; it joined the texture list" } else { "" }));
        let mut placed = if rect.is_some() || on_slot(slot) { t.clone() } else { with_part(&t, None) };
        placed.place = Some(TexturePlace { slot: slot.into(), rect });
        if matches!(t.source, TextureSource::Slot(_)) {
            placed.source = TextureSource::Slot(slot.into());
        }
        // A texture taking a slot whole, where it wasn't, takes it from every other texture the list had there, whole or a
        // piece: the list must describe what the slot holds now.
        let mut textures: Vec<SurfaceTexture> = entry
            .textures
            .iter()
            .map(|x| match &x.place {
                _ if x.id == t.id && !is_new => placed.clone(),
                Some(p) if takes && x.id != t.id && p.slot == u16::from(slot) => SurfaceTexture { place: None, ..x.clone() },
                _ => x.clone(),
            })
            .collect();
        if is_new {
            textures.push(placed);
        }
        let mut after = with_pins(&Arc::new(SurfaceEntry { textures: Arc::new(textures), ..(*entry).clone() }));
        // Painted in layers, and put on a slot it wasn't on: its image there was drawn from them just now.
        if takes {
            after = mark_committed(&design, &after, &[t.id.to_string()])?;
            if let Some((stored, img)) = pic.as_ref().and_then(|p| Some((p.stored.as_ref()?, &p.img))) {
                notes.extend(stored(img).notes);
            }
        }
        // The size sent becomes the list's repeat size, the default for the next apply (the Surface tab's Size field).
        if let Some(size) = opts.size {
            after = Arc::new(SurfaceEntry { repeat_size: Some(size), ..(*after).clone() });
        }
        Ok(UvEdited { design, told: ChangeEvent::unknown().with_notes(notes), entry: Some(after) })
    }
}

// ------------------------------------------------------------------ what a caller gives

/// The PNG's bytes of an object that names one.
fn png_field(m: &Map, what: &str) -> Result<Vec<u8>, SohError> {
    if let Some(Value::Bytes(b)) = m.get("png") { Ok(b.to_vec()) } else { Err(SohError::new(format!("{what}: png is the image's PNG bytes"))) }
}

/// A field that is true, false or left out.
fn flag(m: &Map, k: &str, what: &str) -> Result<Option<bool>, SohError> {
    crate::texture::pack_islands::option_flag(m, k, what)
}

/// A library texture's id; None for what isn't one.
fn library_id(v: Option<&Value>) -> Option<u16> {
    is_int(v, 0.0, f64::from(LIBRARY_TEXTURE_COUNT - 1)).map(|x| x as u16)
}

impl AddTextureSource {
    fn read(v: Option<&Value>) -> Result<AddTextureSource, SohError> {
        let refuse = |m: String| SohError::new(format!("{ADD}: {m}"));
        let shape = || refuse("the source is { png, file, original?, name? } or { library, name? }".to_string());
        let Some(Value::Obj(m)) = v else { return Err(shape()) };
        let name = field(m, "name").map(|v| read_name(v).ok_or_else(|| refuse("a name is text that isn't empty".to_string()))).transpose()?;
        if m.get("library").is_some() {
            let library = library_id(m.get("library")).ok_or_else(|| refuse(format!("a library texture is an id from 0 to {}, not {}", LIBRARY_TEXTURE_COUNT - 1, js_text(m.get("library")))))?;
            return Ok(AddTextureSource::Library { library, name });
        }
        if m.get("png").is_none() {
            return Err(shape());
        }
        let png = png_field(m, ADD)?;
        png_size(&png)?; // a PNG, or the refusal saying why
        let file = field(m, "file").ok_or_else(|| refuse("a PNG source needs its file, its path in the design's textures folder, which the host sets once the image is placed there".to_string()))?;
        // Only a file directly in the textures folder is ever read back as the source.
        let read = |v: &Value| texture_file(v).ok_or_else(|| refuse(format!("{} must be a file directly in the textures folder, like textures/plates.png, so it can be read back as the source", quoted(Some(v)))));
        Ok(AddTextureSource::Png { png, file: read(file)?, original: field(m, "original").map(read).transpose()?, name })
    }
}

impl FromValue for AddTextureSource {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        AddTextureSource::read(Some(v))
    }
}

impl FromValue for AddTextureOptions {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        let refuse = |m: &str| SohError::new(format!("{ADD}: {m}"));
        let Value::Obj(m) = v else { return Err(refuse("opts is { depth?, dither?, repeats? }")) };
        let depth = option_depth(m.get("depth").filter(|v| **v != Value::Null)).map_err(|()| refuse("depth is 'auto', 1, 8 or 32"))?;
        Ok(AddTextureOptions { depth, dither: flag(m, "dither", ADD)?, repeats: flag(m, "repeats", ADD)? })
    }
}

impl FromValue for ApplySource {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        let refuse = |m: String| SohError::new(format!("{APPLY}: {m}"));
        if let Some(id) = units_of(v) {
            return Ok(ApplySource::Id(Text::from_units(&id)));
        }
        let m = match v {
            Value::Obj(m) if m.get("png").is_some() => m,
            Value::Obj(m) if m.get("library").is_some() => {
                return library_id(m.get("library")).map(ApplySource::Library).ok_or_else(|| refuse(format!("a library texture is an id from 0 to {}", LIBRARY_TEXTURE_COUNT - 1)));
            }
            _ => return Err(refuse("the texture is an id of the list (like tex-3), { library } or { png, name?, file?, original?, repeats?, depth?, dither? }".to_string())),
        };
        let png = png_field(m, APPLY)?;
        let file = field(m, "file").map(|v| texture_file(v).ok_or_else(|| refuse(format!("{} must be a file directly in the textures folder, like textures/plates.png", quoted(Some(v)))))).transpose()?;
        let repeats = flag(m, "repeats", APPLY)?;
        let beside = |v: &Value| texture_file(v).filter(|_| file.is_some()).ok_or_else(|| refuse(format!("{} must be a file directly in the textures folder, like textures/sign.jpg, beside the PNG named by file", quoted(Some(v)))));
        let original = field(m, "original").map(beside).transpose()?;
        let depth = option_depth(m.get("depth")).map_err(|()| refuse("depth is 'auto', 1, 8 or 32".to_string()))?;
        let dither = flag(m, "dither", APPLY)?;
        let name = field(m, "name").filter(|v| **v != Value::Null).map(|v| read_name(v).ok_or_else(|| refuse("a name is text that isn't empty".to_string()))).transpose()?;
        Ok(ApplySource::Png { png, name, file, repeats, depth, dither, original })
    }
}

impl FromValue for ApplyTextureOptions {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let refuse = |m: String| SohError::new(format!("{APPLY}: {m}"));
        let Value::Obj(m) = v else { return Err(refuse("opts is { projection?, size?, slot? }".to_string())) };
        let projection = field(m, "projection").map(|v| if let Value::Str(s) = v { ApplyTextureOptionsProjection::from_name(s) } else { None }.ok_or_else(|| refuse(format!("projection is one of {PROJECTIONS}")))).transpose()?;
        let size = match field(m, "size") {
            None => None,
            Some(Value::Num(x)) if x.is_finite() && *x > 0.0 => Some(*x),
            Some(_) => return Err(refuse("size is a number of feet above 0".to_string())),
        };
        let slot = match field(m, "slot") {
            None => None,
            Some(Value::Str(s)) if s == "auto" => Some(OrAuto::Auto),
            v => Some(OrAuto::Is(is_int(v, 0.0, PALETTE_SIZE as f64 - 1.0).ok_or_else(|| refuse(format!("slot is 'auto' or a slot from 0 to {}", PALETTE_SIZE - 1)))?)),
        };
        Ok(ApplyTextureOptions { projection, size, slot, sources: option_sources(m, place)? })
    }
}
