// SPDX-License-Identifier: MIT
//! Unwrap for painting: unwrap's method 'painting' gives every face texels of its own on one new sheet, ready to paint:
//! charts by facing and crease (charts.rs layout_charts, each framed on the ship's nearest axis), faces no one can see from
//! outside collapsed to one texel (visibility.rs), mirror images sharing their texels unless a face keeps its own
//! (symmetry.rs mates_of; a mirrored face reads its texels mirrored, as game studios' mirrored UVs do), each island's px
//! per foot scaled by its Detail weight, packed with the planner's gutters at Auto density or one asked (auto_density.rs),
//! the faces' looks baked in (atlas_sheet.rs: copied, never lit). Detail weights and own texels are companion marks by
//! corner positions (surface_uv.rs).

use crate::checks::memory::png_q_image_depth;
use crate::companion::surface::surface_of;
use crate::companion::surface_uv::{corners_key, detail_weight, face_corners, mark_of};
use crate::companion::{Companion, CompanionKey, Depth, FaceDetail, FaceOwn, MeshRef, SurfaceEntry, Text, UvLayer};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::build::fresh_look::{is_plain, PLAIN_GRAY};
use crate::format::geometry::decode_face_attr;
use crate::format::part_types::{DECAL, DECAL_JIG};
use crate::given::{plural, MeshFace, OrAuto};
use crate::js::json::Map;
use crate::js::jsnum::{js_max, to_fixed, to_js_string};
use crate::js::map::JsMap;
use crate::model::args::FromValue;
use crate::model::change::ChangeEvent;
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use crate::texture::atlas_sheet::{bake_sheet, block_of, check_blocks, face_area_ft, laid_faces, option_density, pack_sheet, released_bytes, role_of, sheet_cost_notes, sheet_for, write_sheet, LookSource, SheetIsland, SheetIslandFace, WriteSheetO};
use crate::texture::auto_density::DensityRole;
use crate::texture::charts::{face_edges, face_geom, face_keys, layout_charts, ChartFace, LayoutChartsGiven};
use crate::texture::islands::layer_selection;
use crate::texture::look::{to_piece, RelaidKind};
use crate::texture::pack_islands::{face_key, option_flag, option_sources, recording_entry, region_of, tris_len, uvs_of, Region};
use crate::texture::paint::relay::{check_movable, layered_sheet};
use crate::texture::image::Image;
use crate::texture::surface_state::{lost_note, picture_of, uncovered, FaceAt, SurfaceSources};
use crate::texture::symmetry::{mates_of, Mates};
use crate::texture::uv::{left_note, UvSelection, DEFAULT_CREASE_DEG};
use crate::texture::uv_edits::{moved_pins, pinned_faces_of, LaidFace, UvEdited};
use crate::texture::visibility::{seen_faces, seen_key};
use crate::vec3::Vec2;
use crate::wire::Value;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

const DETAIL: &str = "can't set the detail";
const OWN: &str = "can't set own texels";
const PAINTING: &str = "can't unwrap for painting";

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("setDetail", |a, _| {
        let weight = a.typed(1, "weight")?;
        Ok(Arc::new(SetDetail { sel: crate::texture::uv::given_selection(a.value(0)?), weight }))
    });
    makers.add("setOwnTexels", |a, _| {
        let Some(Value::Bool(own)) = a.value(1)? else { return Err(SohError::new(format!("{OWN}: own is true or false"))) };
        Ok(Arc::new(SetOwnTexels { sel: crate::texture::uv::given_selection(a.value(0)?), own }))
    });
}

named! {
    pub enum SetDetailWeight {
        High = "high",
        Normal = "normal",
        Low = "low",
    }
}

/// What unwrap for painting may be told (unwrap.rs UnwrapOptions carries it).
#[derive(Clone, Default)]
pub struct PaintingOptions {
    /// Px per foot, or 'auto' (the default).
    pub density: Option<OrAuto>,
    /// 'share' (the default: a face and its mirror image share texels) or 'own' (every face its own).
    pub mirror: Option<PaintingOptionsMirror>,
    /// Whose sheet: 'hull' unless every picked part is a kit piece or prop.
    pub role: Option<DensityRole>,
    /// Bake the faces' looks into the sheet (true by default); false starts it gray.
    pub keep_look: Option<bool>,
    pub sources: Option<SurfaceSources>,
}

named! {
    /// Whether mirror images share their texels.
    pub enum PaintingOptionsMirror {
        Share = "share",
        Own = "own",
    }
}

impl PaintingOptions {
    /// These options out of unwrap's.
    pub(crate) fn of(m: &Map) -> Result<PaintingOptions, SohError> {
        let refuse = |m: &str| SohError::new(format!("{PAINTING}: {m}"));
        let given = |k: &str| m.get(k).filter(|v| **v != Value::Undef);
        // A null density is left out too, as the original has it.
        let density = match given("density") {
            None | Some(Value::Null) => None,
            Some(_) => option_density(m).map_err(|()| refuse("density is 'auto' or a number of px per foot above 0"))?,
        };
        let mirror = match given("mirror") {
            None => None,
            Some(Value::Str(s)) if PaintingOptionsMirror::from_name(s).is_some() => PaintingOptionsMirror::from_name(s),
            Some(_) => return Err(refuse("mirror is 'share' or 'own'")),
        };
        let role = match given("role") {
            None => None,
            Some(Value::Str(s)) if DensityRole::from_name(s).is_some() => DensityRole::from_name(s),
            Some(_) => return Err(refuse("role is 'hull' or 'kit'")),
        };
        Ok(PaintingOptions { density, mirror, role, keep_look: option_flag(m, "keepLook", PAINTING)?, sources: option_sources(m, PAINTING)? })
    }
}

// ------------------------------------------------------------------ marks

/// The faces a selection picks, each with its mark: its mesh and its corners' places.
struct Marked {
    entry: Arc<SurfaceEntry>,
    marks: Vec<FaceOwn>,
    /// How many of the faces picked are slivers the companion can't name.
    slivers: usize,
    keys: HashSet<(MeshRef, String)>,
}

impl Marked {
    fn of(before: &State, sel: &[UvSelection], what: &str) -> Result<Marked, SohError> {
        let (d, c) = (before.design(), before.companion());
        let entry = surface_of(d, c)?;
        let (mut marks, mut slivers) = (vec![], 0);
        for m in layer_selection(d, sel, UvLayer::Base, what)? {
            let on_mesh = MeshRef { part: m.part, state: m.state };
            let had = marks.len();
            marks.extend(m.picked.iter().filter_map(|i| mark_of(on_mesh, (&m.faces, *i))));
            slivers += m.picked.len() - (marks.len() - had);
        }
        if marks.is_empty() && slivers > 0 {
            return Err(SohError::new(format!("{what}: every face selected is a sliver with fewer than three separate corners, so none can be marked. Nothing was changed.")));
        }
        if marks.is_empty() {
            return Err(SohError::new(format!("{what}: the selection holds no face. Nothing was changed.")));
        }
        let keys = marks.iter().map(|x| (x.on_mesh, corners_key(&x.at))).collect();
        Ok(Marked { entry, marks, slivers, keys })
    }

    /// Whether the mark `x` is of one of the faces picked.
    fn hit(&self, x: &FaceOwn) -> bool {
        self.keys.contains(&(x.on_mesh, corners_key(&x.at)))
    }

    /// A companion edit over the marks: `now` is the entry with them. Only the marks can have changed.
    fn made<'a>(self, before: &State, now: SurfaceEntry, note: String) -> Made<'a> {
        let same = |a: &SurfaceEntry, b: &SurfaceEntry| a.detail.as_deref().map_or(&[][..], |v| v) == b.detail.as_deref().map_or(&[][..], |v| v) && a.own_texels.as_deref().map_or(&[][..], |v| v) == b.own_texels.as_deref().map_or(&[][..], |v| v);
        let entry = (!same(&now, &self.entry)).then(|| Arc::new(now));
        let left_out = match self.slivers {
            0 => None,
            1 => Some("1 face is a sliver with fewer than three separate corners, and was left out.".to_owned()),
            n => Some(format!("{n} faces are slivers with fewer than three separate corners, and were left out.")),
        };
        recording_entry(Made::new(before.design().clone(), ChangeEvent::companion(vec![CompanionKey::Surface]).with_notes(std::iter::once(note).chain(left_out))), entry)
    }
}

/// A list of marks as the entry holds it: None when it is empty.
fn held<T>(list: Vec<T>) -> Option<Arc<Vec<T>>> {
    (!list.is_empty()).then(|| Arc::new(list))
}

/// setDetail(faces, weight): the picked faces' Detail: 'high' (twice Normal's px per foot when unwrapped for painting or
/// packed at one density), 'normal' or 'low' (half), kept by their corners in the companion, as one undo step that changes
/// no UV.
#[derive(Clone)]
pub struct SetDetail {
    pub sel: Vec<UvSelection>,
    pub weight: SetDetailWeight,
}

impl Op for SetDetail {
    fn label(&self) -> String {
        "Set detail".to_string()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let m = Marked::of(before, &self.sel, DETAIL)?;
        let mut detail: Vec<FaceDetail> = m.entry.detail.iter().flat_map(|l| l.iter()).filter(|x| !m.hit(&x.face)).cloned().collect();
        if self.weight != SetDetailWeight::Normal {
            detail.extend(m.marks.iter().map(|face| FaceDetail { face: face.clone(), high: self.weight == SetDetailWeight::High }));
        }
        let note = format!("{} set to {} detail; no UV changed.", plural(m.marks.len() as f64, "face", "faces"), self.weight.name());
        let now = SurfaceEntry { detail: held(detail), ..(*m.entry).clone() };
        Ok(m.made(before, now, note))
    }
}

/// setOwnTexels(faces, own): whether the picked faces keep texels of their own when unwrapped for painting (never shared
/// with a mirror image), as one undo step that changes no UV.
#[derive(Clone)]
pub struct SetOwnTexels {
    pub sel: Vec<UvSelection>,
    pub own: bool,
}

impl Op for SetOwnTexels {
    fn label(&self) -> String {
        if self.own { "Own texels" } else { "Share texels" }.to_string()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let m = Marked::of(before, &self.sel, OWN)?;
        let mut own: Vec<FaceOwn> = m.entry.own_texels.iter().flat_map(|l| l.iter()).filter(|x| !m.hit(x)).cloned().collect();
        if self.own {
            own.extend(m.marks.iter().cloned());
        }
        let note = format!(
            "{} {} when unwrapped for painting; no UV changed.",
            plural(m.marks.len() as f64, "face", "faces"), if self.own { "keep texels of their own" } else { "may share texels with a mirror image" }
        );
        let now = SurfaceEntry { own_texels: held(own), ..(*m.entry).clone() };
        Ok(m.made(before, now, note))
    }
}

/// The marks of an entry, by mesh and corners, for asking about many faces.
struct Marks {
    detail: HashMap<(MeshRef, String), f64>,
    own: HashSet<(MeshRef, String)>,
}

impl Marks {
    fn of(entry: &SurfaceEntry) -> Marks {
        let mut detail = HashMap::new();
        for x in entry.detail.iter().flat_map(|l| l.iter()) {
            // The first mark of a face counts.
            detail.entry((x.face.on_mesh, corners_key(&x.face.at))).or_insert(if x.high { detail_weight::HIGH } else { detail_weight::LOW });
        }
        Marks { detail, own: entry.own_texels.iter().flat_map(|l| l.iter()).map(|x| (x.on_mesh, corners_key(&x.at))).collect() }
    }

    fn key(x: &FaceAt) -> (MeshRef, String) {
        (MeshRef { part: x.part, state: x.state }, corners_key(&face_corners((&x.f.mesh, x.f.face))))
    }

    fn detail_of(&self, x: &FaceAt) -> f64 {
        if self.detail.is_empty() { detail_weight::NORMAL } else { self.detail.get(&Marks::key(x)).copied().unwrap_or(detail_weight::NORMAL) }
    }

    fn owns_texels(&self, x: &FaceAt) -> bool {
        !self.own.is_empty() && self.own.contains(&Marks::key(x))
    }
}

// ------------------------------------------------------------------ the unwrap

/// The painting unwrap as an edit (unwrap.rs hands method 'painting' here): the picked faces' Base UVs laid with texels of
/// their own on a new sheet, the look baked, the sheet put on a slot (atlas_sheet.rs write_sheet: one the faces empty, else
/// a free one; the others they empty freed). Refuses Decal parts (overlays never bake).
#[derive(Clone)]
pub struct PaintingUnwrap {
    pub sel: Vec<UvSelection>,
    pub opts: PaintingOptions,
}

impl Op for PaintingUnwrap {
    fn label(&self) -> String {
        "Unwrap for painting".to_string()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        Ok(painting_unwrap(before.design(), before.companion(), &self.sel, &self.opts)?.made())
    }
}

/// A face as charts.rs and symmetry.rs read it.
fn chart_face(x: &FaceAt) -> ChartFace {
    let f = (&*x.f.mesh, x.f.face);
    let keys = face_keys(f);
    ChartFace { face: x.f.clone(), g: face_geom(f), edges: face_edges(f, Some(&keys)), keys, size: 0.0 }
}

/// The faces of one mesh to chart: which of all the faces they are, and each as charts reads it.
struct Charting {
    of: Vec<usize>,
    items: Vec<ChartFace>,
}

/// A face on its mirror image's texels: of all the faces, which it is and which its mate, whose place in the mesh's list is
/// `j`.
struct Shared<'a, 'b> {
    at: usize,
    mate: usize,
    mates: &'b Mates<'a>,
    j: usize,
}

/// A chart: its faces, and its triangles' corners in feet.
struct Chart {
    at: Vec<usize>,
    layout: Vec<[Vec2; 3]>,
    weight: f64,
}

/// `PaintingUnwrap` on a design, for the edits that build on it.
pub fn painting_unwrap(d: &Arc<Design>, c: &Arc<Companion>, sel: &[UvSelection], opts: &PaintingOptions) -> Result<UvEdited, SohError> {
    let what = PAINTING;
    let entry = surface_of(d, c)?;
    let palette = &d.head.header.slots;
    let meshes = layer_selection(d, sel, UvLayer::Base, what)?;
    for m in meshes.iter().filter(|m| !m.picked.is_empty()) {
        if d.parts.held(m.part).is_some_and(|p| matches!(p.ty, DECAL | DECAL_JIG)) {
            return Err(SohError::new(format!("{what}: part {} is a Decal, and overlays never bake into a sheet. Nothing was changed. Leave it out.", m.part)));
        }
    }
    let all: Vec<FaceAt> = meshes.iter().flat_map(|m| m.picked.iter().map(|i| FaceAt { part: m.part, state: m.state, face: *i, f: MeshFace { mesh: m.faces.clone(), face: *i } })).collect();
    if all.is_empty() {
        let why = meshes.first().and_then(|m| m.skipped.first()).map_or(String::new(), |s| format!(" ({})", s.why));
        return Err(SohError::new(format!("{what}: the selection holds no face to unwrap{why}. Nothing was changed.")));
    }
    let seen = seen_faces(d, sel)?;
    let regions: Vec<Option<Region>> = all.iter().map(|x| region_of(d, &entry, x)).collect::<Result<_, _>>()?;
    let mut place: HashMap<_, usize> = HashMap::with_capacity(all.len());
    for (k, x) in all.iter().enumerate() {
        place.entry(face_key(x)).or_insert(k);
    }
    // ---- pinned islands: on a picture, the texture's picked faces go in as one block where they lie on it; on
    // a repeating texture, a library texture or none, refused by name.
    let mut block_on: JsMap<Text, (Region, Vec<usize>)> = JsMap::new();
    for m in &meshes {
        for i in pinned_faces_of(m, UvLayer::Base, c)?.iter() {
            let r = place.get(&(m.part, m.state, *i)).and_then(|k| regions[*k].as_ref());
            match r {
                Some(r) if !r.t.repeats => {
                    block_on.get_or_set(r.t.id.clone(), || (r.clone(), vec![]));
                }
                _ => {
                    let on = r.map_or("a texture with no picture".to_string(), |r| format!("{}, which repeats", r.t.name));
                    return Err(SohError::new(format!("{what}: face {i} of part {}'s island holds a pinned corner on {on}, so it has no place to keep on a new sheet. Unpin it or leave it out. Nothing was changed.", m.part)));
                }
            }
        }
    }
    let mut in_block = vec![false; all.len()];
    if !block_on.is_empty() {
        for (k, r) in regions.iter().enumerate() {
            if let Some(b) = r.as_ref().and_then(|r| block_on.get_mut(&r.t.id)) {
                b.1.push(k);
                in_block[k] = true;
            }
        }
    }
    // ---- where each face's look comes from
    let none = SurfaceSources::new();
    let sources = opts.sources.as_ref().unwrap_or(&none);
    let keep = opts.keep_look != Some(false);
    let mut srcs: HashMap<Text, Option<Arc<LookSource>>> = HashMap::new();
    let mut lost: Vec<String> = vec![];
    let mut one = Image::new(1.0, 1.0, None)?;
    one.data = vec![PLAIN_GRAY, PLAIN_GRAY, PLAIN_GRAY, 255];
    let gray = Arc::new(LookSource { key: Text::from("plain"), img: one, repeats: true });
    let mut sheet_face = |k: usize| -> Result<SheetIslandFace, SohError> {
        let x = &all[k];
        // A plain face goes in as its gray, and shows the sheet from then on.
        if keep && is_plain(&decode_face_attr(x.f.mesh.attr(x.f.face))?) {
            return Ok(SheetIslandFace { at: x.clone(), src: Some(gray.clone()), before: uvs_of(&x.f).collect() });
        }
        let Some(r) = regions[k].as_ref().filter(|_| keep) else { return Ok(SheetIslandFace { at: x.clone(), src: None, before: uvs_of(&x.f).collect() }) };
        if !srcs.contains_key(&r.t.id) {
            let pic = picture_of(&r.t, palette, sources, &entry, d)?;
            if pic.as_ref().is_some_and(|p| p.lost == Some(true)) {
                lost.push(r.t.name.to_string());
            }
            srcs.insert(r.t.id.clone(), pic.map(|p| Arc::new(LookSource { key: r.t.id.clone(), img: p.img, repeats: r.t.repeats })));
        }
        let before = match &r.rect {
            Some(rect) => {
                let local = to_piece(rect, r.sw, r.sh);
                uvs_of(&x.f).map(|t| t.map(|q| local(&q))).collect()
            }
            None => uvs_of(&x.f).collect(),
        };
        Ok(SheetIslandFace { at: x.clone(), src: srcs[&r.t.id].clone(), before })
    };
    // ---- the density and the sheet: by the area of the faces that take texels
    let role = opts.role.unwrap_or_else(|| role_of(d, c, all.iter().map(|x| x.part)));
    // ---- each mesh: hidden faces apart, mirror images sharing, the rest charted
    let marks = Marks::of(&entry);
    let mut hidden: Vec<usize> = vec![];
    let mut charting: Vec<Charting> = vec![];
    let mut from = 0;
    for m in &meshes {
        let mine = from..from + m.picked.len();
        from = mine.end;
        let (picked, unseen): (Vec<usize>, Vec<usize>) = mine.filter(|k| !in_block[*k]).partition(|k| seen.has(&seen_key(m.part, m.state, all[*k].face)));
        hidden.extend(unseen);
        if !picked.is_empty() {
            charting.push(Charting { items: picked.iter().map(|k| chart_face(&all[*k])).collect(), of: picked });
        }
    }
    let share = opts.mirror != Some(PaintingOptionsMirror::Own);
    let mates: Vec<Option<Mates<'_>>> = charting.iter().map(|x| if share { mates_of(&x.items) } else { None }).collect();
    let mut shared: Vec<Shared<'_, '_>> = vec![];
    let mut charted: Vec<Chart> = vec![];
    let mut area = 0.0;
    for (x, mates) in charting.iter().zip(&mates) {
        let mut laid: Vec<usize> = Vec::with_capacity(x.of.len());
        for (k, of) in x.of.iter().enumerate() {
            let mate = mates.as_ref().and_then(|m| Some((m, usize::try_from(m.face[k]).ok().filter(|j| *j != k && m.side[k] == -1)?)));
            match mate.filter(|(_, j)| !marks.owns_texels(&all[*of]) && !marks.owns_texels(&all[x.of[*j]])) {
                Some((mates, j)) => shared.push(Shared { at: *of, mate: x.of[j], mates, j }),
                None => laid.push(*of),
            }
        }
        let given: Vec<LayoutChartsGiven> = laid.iter().map(|k| LayoutChartsGiven { face: all[*k].f.clone() }).collect();
        let lay = layout_charts(&given, 1.0, DEFAULT_CREASE_DEG, None);
        for ch in &lay.charts {
            let at: Vec<usize> = ch.iter().map(|q| laid[*q as usize]).collect();
            let (mut wsum, mut asum) = (0.0, 0.0);
            for k in &at {
                let f = &all[*k];
                let a = face_area_ft((&f.f.mesh, f.f.face));
                wsum += a * marks.detail_of(f);
                asum += a;
                area += a;
            }
            let layout = ch.iter().filter_map(|q| lay.layout.get(q)).flatten().map(|t| [t[0], t[1], t[2]]).collect();
            charted.push(Chart { at, layout, weight: if asum > 0.0 { wsum / asum } else { 1.0 } });
        }
    }
    // The depth it will be stored at, before it is sized: full color when any face's look comes from a full-color picture,
    // else indexed or less ('auto'), budgeted at 8 bits.
    let mut looked: HashSet<u8> = HashSet::new();
    let full = keep
        && regions.iter().flatten().filter(|r| looked.insert(r.slot)).any(|r| {
            let depth = palette.get(usize::from(r.slot)).and_then(|s| s.image.as_ref()).map(|i| png_q_image_depth(&i.png.bytes));
            depth.is_some_and(|q| q != 1.0 && q != 8.0)
        });
    for (_, faces) in block_on.values() {
        area += faces.iter().fold(0.0, |a, k| a + face_area_ft((&all[*k].f.mesh, all[*k].f.face)));
    }
    let sheet0 = sheet_for(d, c, js_max(area, 1e-6), role, opts.density.unwrap_or(OrAuto::Auto), if full { 32.0 } else { 8.0 }, released_bytes(d, &entry, &all, what)?)?;
    let px = sheet0.px_per_ft;
    let mut islands: Vec<SheetIsland> = vec![];
    for (r, faces) in block_on.values() {
        islands.push(block_of(r, faces.iter().map(|k| sheet_face(*k)).collect::<Result<_, _>>()?));
    }
    check_blocks(&islands, what)?;
    for ch in &charted {
        islands.push(SheetIsland {
            id: format!("chart {}", islands.len()),
            faces: ch.at.iter().map(|k| sheet_face(*k)).collect::<Result<_, _>>()?,
            shape: ch.layout.iter().map(|t| t.map(|q| [q[0] * px * ch.weight, -q[1] * px * ch.weight])).collect(),
            ..SheetIsland::default()
        });
    }
    let shown = islands.len();
    // Every hidden face on one texel of its own, in the middle of a one-texel island the gutters keep apart.
    if !hidden.is_empty() {
        let faces: Vec<SheetIslandFace> = hidden.iter().map(|k| SheetIslandFace { at: all[*k].clone(), src: None, before: vec![[[0.5; 2]; 3]; tris_len(&all[*k])] }).collect();
        let shape = faces.iter().flat_map(|f| f.before.iter().copied()).collect();
        islands.push(SheetIsland { id: "hidden".to_string(), faces, shape, frame: Some([1.0, 1.0]), ..SheetIsland::default() });
    }
    if islands.is_empty() {
        return Err(SohError::new(format!("{what}: no face is left to lay. Nothing was changed.")));
    }
    check_movable(&entry, &islands, what)?;
    let packed = pack_sheet(&islands, sheet0.side, sheet0.max_side, what, None)?;
    let image = bake_sheet(&packed.size, &islands[..shown], &packed.uvs[..shown])?;
    // ---- the faces' UVs: laid, hidden, and the mirror images on their mates' texels
    let mut out: Vec<LaidFace> = laid_faces(&islands, &packed.uvs);
    let by_key: HashMap<_, usize> = out.iter().enumerate().map(|(k, x)| (face_key(&x.at), k)).collect();
    for s in &shared {
        let mate = by_key.get(&face_key(&all[s.mate])).ok_or_else(|| SohError::arg("a mirror image with no texels"))?;
        // mates_of gives the face's UVs as its mate's mirror image reads them, u turned over: turned back, the same texels.
        let mine = (s.mates.uvs)(s.j as u32, out[*mate].uvs.as_chunks::<3>().0);
        out.push(LaidFace { at: all[s.at].clone(), uvs: mine.into_iter().flatten().map(|q| [-q[0], q[1]]).collect() });
    }
    let unused_ids = c.unused.as_ref().and_then(|u| u.surface.as_deref());
    let name = Text::from("Paint sheet");
    let mut w = write_sheet(d, &entry, &out, &image, &WriteSheetO { name: &name, depth: if full { Depth::ThirtyTwo } else { Depth::Auto }, kind: RelaidKind::Atlas, what, unused_ids, depth_hint: false, keep: Some((c, sources)) })?;
    w.design = uncovered(&w.design, all.iter().map(|x| (x.part, x.state, x.face)))?;
    // Faces painted in layers bring each of their layers along, on a stack of the sheet's own.
    if let Some(layered) = layered_sheet(&w, &entry, &islands[..shown], &packed.uvs[..shown], &packed.size, what)? {
        (w.design, w.entry) = (layered.design, layered.entry);
        w.notes.extend(layered.notes);
    }
    // A pinned block's pins go with it to its new UVs, so its island stays pinned.
    let after = moved_pins(&w.entry, &out, d, UvLayer::Base);
    let either = |n: usize, one: &'static str, many: &'static str| if n == 1 { one } else { many };
    let faces = |n: usize| plural(n as f64, "face", "faces");
    let [sw, sh] = packed.size.map(to_js_string);
    let mut notes = vec![format!(
        "{} unwrapped for painting into {} on a new {sw} x {sh} px sheet (slot {}) at {} px per foot.",
        faces(all.len()), plural(charted.len() as f64, "island", "islands"), w.slot, to_fixed(px * packed.fit, 2)
    )];
    notes.extend(left_note(&meshes));
    notes.extend(sheet0.notes);
    if packed.fit < 1.0 {
        let side = to_js_string(sheet0.max_side);
        notes.push(format!("They needed more than one sheet of {side} x {side} px or as many texels, so they were scaled to {}% to fit one; the sheet is never over 2048 px a side.", to_fixed(packed.fit * 100.0, 0)));
    }
    if !hidden.is_empty() {
        notes.push(format!("{} no one can see from outside {} one texel.", faces(hidden.len()), either(hidden.len(), "shares", "share")));
    }
    if !shared.is_empty() {
        notes.push(format!("{} {} texels, read mirrored; Own texels keeps a face's apart.", faces(shared.len()), either(shared.len(), "shares its mirror image's", "share their mirror images'")));
    }
    if !block_on.is_empty() {
        let n = block_on.len();
        let names: Vec<String> = block_on.values().map(|b| b.0.t.name.to_string()).collect();
        notes.push(format!(
            "{} {} a pinned island, so {} in as laid, where they lie on {}.",
            names.join(", "), either(n, "holds", "hold"), either(n, "its faces go", "their faces go"), either(n, "it", "them")
        ));
    }
    if !lost.is_empty() {
        notes.push(lost_note(&lost));
    }
    notes.extend(w.notes);
    notes.extend(sheet_cost_notes(d, &w.design)?);
    Ok(UvEdited { design: w.design, told: ChangeEvent::unknown().with_notes(notes), entry: Some(after) })
}

impl FromValue for SetDetailWeight {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        let weight = if let Value::Str(s) = v { SetDetailWeight::from_name(s) } else { None };
        weight.ok_or_else(|| SohError::new(format!("{DETAIL}: the weight is 'high', 'normal' or 'low'")))
    }
}
