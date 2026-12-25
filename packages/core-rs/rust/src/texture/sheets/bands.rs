// SPDX-License-Identifier: MIT
//! The strips and pieces of a trim sheet, wherever they come from: the recipe of a sheet that Drydock draws, or the marks on a finished
//! picture (companion/surface_trim.rs). Whatever lays faces on a strip, or asks which strip a face is on, asks here.

use super::map_strip::{by_number, lone_way, Lay, StripScale};
use super::strips_edit::sheet_of;
use super::trim::{strip_of_uvs, trim_layout, TrimLayout};
use crate::companion::surface::surface_of;
use crate::companion::surface_sheets::{StripKind, TrimRecipe};
use crate::companion::surface_trim::{unread_trim, TrimBands};
use crate::companion::{Companion, SurfaceEntry, SurfaceTexture, Text, UvLayer};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::{PartId, StateId};
use crate::given::{FacesOrAll, StateOrAll};
use crate::js::jsnum::{js_max, js_min};
use crate::js::map::JsMap;
use crate::mesh::Mesh;
use crate::texture::image::png_size;
use crate::texture::image_size::shown_size;
use crate::texture::pack_islands::by_mesh;
use crate::texture::strip_uv::{across_of, StripFace};
use crate::texture::surface_state::{faces_by_slot, place_is_stale, slot_of_face, FaceAt};
use crate::texture::uv::{resolve_selection, UvSelection};
use crate::texture::uv_edits::uvs_on;
use crate::vec3::{cross, dot, length_hypot, scale, sub, Vec2, Vec3};
use std::sync::Arc;

named! {
    pub enum TrimKind {
        /// The whole width, repeating along U.
        Strip = "strip",
        /// A box, laid once.
        Piece = "piece",
        /// A drawn sheet's row of displays and pictures, which takes no faces as a strip.
        Pictures = "pictures",
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct TrimStripInfo {
    pub id: Text,
    pub name: Text,
    pub kind: TrimKind,
    /// x, y, w, h in px of `TrimInfo::size`.
    pub rect: [u16; 4],
    /// Its height and its width once, where the sheet's px a foot are known.
    pub height_ft: Option<f64>,
    pub width_ft: Option<f64>,
    /// The faces whose middle lies on it, as the user counts faces, and those of them that don't lie on it to its edges or within them.
    pub faces: usize,
    pub off: usize,
}

#[derive(Clone, PartialEq, Debug)]
pub struct TrimInfo {
    pub drawn: bool,
    pub size: [u16; 2],
    pub px_per_ft: Option<f64>,
    pub strips: Vec<TrimStripInfo>,
    /// Why no faces can be laid on them now, as a sentence.
    pub problem: Option<String>,
}

/// Faces and where they lie.
#[derive(Clone)]
pub struct OnStrips {
    pub faces: Vec<UvSelection>,
    pub texture: Text,
    /// None: the texture has strips, and these lie across several or on none.
    pub strip: Option<Text>,
}

// ------------------------------------------------------------------ the strips, in one form

/// A strip or a piece.
#[derive(Clone, Debug)]
pub(super) struct Trim {
    pub id: Text,
    pub name: Text,
    pub kind: TrimKind,
    /// x, y, w, h in px of the sheet.
    pub rect: [f64; 4],
    /// Its height, and what one width of the sheet covers along it: in feet, or in px where the px a foot aren't known.
    pub height: f64,
    pub repeat: f64,
    /// It looks the same all along, so that a jump along it can't be seen.
    pub plain: bool,
}

/// A trim sheet of the list, as whatever uses its strips finds it.
pub(super) struct Trims {
    /// With no place when its slot holds something else by now.
    pub t: SurfaceTexture,
    pub size: Vec2,
    /// None: not known, and the strips' feet are px.
    pub px_per_ft: Option<f64>,
    pub drawn: Option<(TrimRecipe, TrimLayout)>,
    pub all: Vec<Trim>,
    /// How far UVs stay in from an edge, as shares of the sheet: half a texel of the picture its slot holds. A drawn strip has rows of its
    /// own round it and needs none.
    inset: Vec2,
}

/// Where UVs are.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct On {
    /// The strip's place in `Trims::all`.
    pub at: usize,
    /// It shows nothing beside the strip.
    pub whole: bool,
    /// How much of what it shows, up and down, is on the strip.
    pub share: f64,
    /// How many whole sheets up it lies.
    pub up: f64,
}

/// `lo..hi`, `by` in from both ends, but never more than a quarter of it.
fn within([lo, hi]: Vec2, by: f64) -> Vec2 {
    let by = js_min(by, (hi - lo) / 4.0);
    [lo + by, hi - by]
}

impl Trims {
    /// Err with why it is no trim sheet, without a full stop.
    pub fn of(d: &Design, entry: &Arc<SurfaceEntry>, id: &Text) -> Result<Trims, String> {
        let why = match sheet_of(d, entry, id) {
            Ok(s) => {
                let l = trim_layout(&s.recipe, s.recipe.px_per_ft).map_err(|e| e.message.trim_end_matches('.').to_owned())?;
                let above = s.stack.layers.len() > s.layer + 1;
                let one = |x: &crate::companion::surface_sheets::TrimStrip| {
                    let r = l.rows.get(&x.id)?;
                    let kind = if x.kind == StripKind::Pictures { TrimKind::Pictures } else { TrimKind::Strip };
                    let rect = [0.0, f64::from(r.y), f64::from(l.size[0]), f64::from(r.h)];
                    Some(Trim { id: x.id.clone(), name: x.name.clone(), kind, rect, height: x.height_ft, repeat: r.repeat_ft, plain: x.pattern.is_none() && x.picture.is_none() && !above })
                };
                let all = s.recipe.strips.iter().filter_map(one).collect();
                return Ok(Trims { t: s.t, size: l.size.map(f64::from), px_per_ft: Some(l.px_per_ft), all, drawn: Some((s.recipe, l)), inset: [0.0; 2] });
            }
            Err(why) => why,
        };
        let Some(t) = entry.textures.iter().find(|t| t.id == *id) else { return Err(why) };
        let Some(b) = &t.trim else {
            return Err(if unread_trim(t) { format!("the strips of {} were made by another version of Drydock, which this one can't read", t.name) } else { why });
        };
        Ok(Trims::marked(d, t, b))
    }

    /// The strips `b` on the finished picture `t`: those of the notes, or some that were found.
    pub fn marked(d: &Design, t: &SurfaceTexture, b: &Arc<TrimBands>) -> Trims {
        let slots = &d.head.header.slots;
        let place = t.place.filter(|_| !place_is_stale(t, slots));
        let texels = place.filter(|p| p.rect.is_none()).and_then(|p| slots.get(usize::from(p.slot))?.image.as_ref()).and_then(|i| png_size(&i.png.bytes).ok()).unwrap_or(b.size.map(f64::from));
        // A slot whose picture was replaced by one of another shape: each strip keeps its share.
        let now = texels.map(|x| x as u16);
        let b = if b.same_shape(now) { b.clone() } else { Arc::new(b.at(now)) };
        let size = b.size.map(f64::from);
        let ft = b.px_per_ft.unwrap_or(1.0);
        let one = |id: &Text, name: &Text, kind, rect: [f64; 4]| Trim { id: id.clone(), name: name.clone(), kind, rect, height: rect[3] / ft, repeat: size[0] / ft, plain: false };
        let bands = b.bands.iter().map(|x| one(&x.id, &x.name, TrimKind::Strip, [0.0, f64::from(x.top), size[0], f64::from(x.bottom - x.top)]));
        let boxes = b.boxes.iter().map(|x| one(&x.id, &x.name, TrimKind::Piece, x.rect.map(f64::from)));
        Trims { all: bands.chain(boxes).collect(), t: SurfaceTexture { place, ..t.clone() }, size, px_per_ft: b.px_per_ft, drawn: None, inset: texels.map(|x| 0.5 / x) }
    }

    pub fn find(&self, id: &Text) -> Option<usize> {
        self.all.iter().position(|s| s.id == *id)
    }

    /// The same sheet with this strip alone.
    pub fn only(&self, strip: Trim) -> Trims {
        Trims { t: self.t.clone(), size: self.size, px_per_ft: self.px_per_ft, drawn: None, all: vec![strip], inset: self.inset }
    }

    /// The V of strip `at`, its bottom's and its top's.
    pub fn v(&self, at: usize) -> Vec2 {
        let [_, y, _, h] = self.all[at].rect;
        [1.0 - (y + h) / self.size[1], 1.0 - y / self.size[1]]
    }

    pub fn u(&self, at: usize) -> Vec2 {
        let [x, _, w, _] = self.all[at].rect;
        [x / self.size[0], (x + w) / self.size[0]]
    }

    /// The V and the U that faces may show of it.
    pub fn inner_v(&self, at: usize) -> Vec2 {
        within(self.v(at), self.inset[1])
    }

    pub fn inner_u(&self, at: usize) -> Vec2 {
        within(self.u(at), self.inset[0])
    }

    /// The strip or piece that UVs are on: the smallest piece that holds them, else the strip under their middle, else the piece under it.
    /// None for those on none, for UVs that are no numbers, and on a picture for those that are all one point.
    pub fn on<'a>(&self, uvs: impl Iterator<Item = &'a Vec2> + Clone) -> Option<On> {
        if let Some((recipe, l)) = &self.drawn {
            let on = strip_of_uvs(uvs, recipe, l)?;
            let at = self.find(&recipe.strips[on.strip].id)?;
            return Some(On { at, whole: on.whole, share: if on.whole { 1.0 } else { 0.0 }, up: on.up });
        }
        let start = [[f64::INFINITY, f64::NEG_INFINITY]; 2];
        let [[u0, u1], [v0, v1]] = uvs.fold(start, |b, p| std::array::from_fn(|k| [js_min(b[k][0], p[k]), js_max(b[k][1], p[k])]));
        if ![u0, u1, v0, v1].iter().all(|x| x.is_finite()) || (u0 == u1 && v0 == v1) {
            return None;
        }
        let [w, h] = self.size;
        let (left, up) = (((u0 + u1) / 2.0).floor(), ((v0 + v1) / 2.0).floor());
        let (x0, x1, top, bottom) = ((u0 - left) * w, (u1 - left) * w, (1.0 - (v1 - up)) * h, (1.0 - (v0 - up)) * h);
        // Faces laid by hand lie a px off here and there.
        let tol = [js_max(1.0, 2.0 * self.inset[0] * w), js_max(1.0, 2.0 * self.inset[1] * h)];
        let rows = |r: &[f64; 4]| top >= r[1] - tol[1] && bottom <= r[1] + r[3] + tol[1];
        let columns = |r: &[f64; 4]| x0 >= r[0] - tol[0] && x1 <= r[0] + r[2] + tol[0];
        let share = |r: &[f64; 4]| if bottom > top { ((js_min(bottom, r[1] + r[3]) - js_max(top, r[1])) / (bottom - top)).clamp(0.0, 1.0) } else { 1.0 };
        let of = |kind: TrimKind| self.all.iter().enumerate().filter(move |(_, s)| s.kind == kind);
        let area = |r: &[f64; 4]| r[2] * r[3];
        if let Some((at, _)) = of(TrimKind::Piece).filter(|(_, s)| rows(&s.rect) && columns(&s.rect)).min_by(|a, b| area(&a.1.rect).total_cmp(&area(&b.1.rect))) {
            return Some(On { at, whole: true, share: 1.0, up });
        }
        let (x, y) = ((x0 + x1) / 2.0, (top + bottom) / 2.0);
        let holds = |s: &Trim| y >= s.rect[1] && y < s.rect[1] + s.rect[3];
        if let Some((at, s)) = of(TrimKind::Strip).find(|(_, s)| holds(s)) {
            return Some(On { at, whole: rows(&s.rect), share: share(&s.rect), up });
        }
        of(TrimKind::Piece).find(|(_, s)| holds(s) && x >= s.rect[0] && x < s.rect[0] + s.rect[2]).map(|(at, s)| On { at, whole: false, share: share(&s.rect), up })
    }

    /// Why no faces can be laid on these strips now, as the end of a sentence.
    pub fn trouble(&self) -> Option<String> {
        shared_trouble(&self.t)
    }
}

/// The same of a texture that shares its slot's picture with others, whether it has strips or not.
pub(super) fn shared_trouble(t: &SurfaceTexture) -> Option<String> {
    let place = t.place.filter(|p| p.rect.is_some())?;
    Some(format!("{} is a piece of the sheet in slot {}, and strips need a slot of their own", t.name, place.slot))
}

// ------------------------------------------------------------------ the faces on them

/// A face as the user sees it, on the slot of a sheet.
pub(super) struct Shown {
    pub part: PartId,
    pub state: Option<StateId>,
    pub mesh: Arc<Mesh>,
    pub stored: Vec<u32>,
    /// Each stored face's.
    pub uvs: Vec<Vec<Vec2>>,
}

impl Shown {
    pub fn all_uvs(&self) -> impl Iterator<Item = &Vec2> + Clone {
        self.uvs.iter().flatten()
    }
}

/// Every face on slot `slot`.
pub(super) fn shown_on(d: &Arc<Design>, slot: u16, what: &str) -> Result<Vec<Shown>, SohError> {
    Ok(shown_of(&faces_by_slot(d, what)?.swap_remove(usize::from(slot))))
}

/// Stored faces as the user sees them.
pub(super) fn shown_of(faces: &[FaceAt]) -> Vec<Shown> {
    let mut out = vec![];
    for mesh in by_mesh(faces) {
        let (first, stored) = (mesh[0], mesh.iter().map(|x| x.face).collect::<Vec<_>>());
        for stored in by_number(&first.f.mesh, &stored) {
            let uvs = stored.iter().map(|f| uvs_on(&first.f.mesh, *f, UvLayer::Base)).collect();
            out.push(Shown { part: first.part, state: first.state, mesh: first.f.mesh.clone(), stored, uvs });
        }
    }
    out
}

/// Stored faces as a selection.
pub(super) fn selected(part: PartId, state: Option<StateId>, mut faces: Vec<u32>) -> UvSelection {
    faces.sort_unstable();
    faces.dedup();
    UvSelection { part, faces: FacesOrAll::These(faces), state: state.map(StateOrAll::One), include: None, fault: None }
}

/// The same for faces of several parts, a selection a mesh.
pub(super) fn selections(faces: impl IntoIterator<Item = ((PartId, Option<StateId>), Vec<u32>)>) -> Vec<UvSelection> {
    let mut by: JsMap<(PartId, Option<StateId>), Vec<u32>> = JsMap::new();
    faces.into_iter().for_each(|(of, l)| by.get_or_set(of, Vec::new).extend(l));
    by.into_entries().map(|((part, state), l)| selected(part, state, l)).collect()
}

/// Texture `texture` as a trim sheet; None for one without strips.
pub fn trim_of(d: &Arc<Design>, c: &Arc<Companion>, texture: &Text) -> Result<Option<TrimInfo>, SohError> {
    let entry = surface_of(d, c)?;
    let Some(t) = entry.textures.iter().find(|t| t.id == *texture) else { return Err(SohError::new(format!("there is no texture {texture}."))) };
    let sheet = match Trims::of(d, &entry, texture) {
        Ok(s) => s,
        Err(why) if unread_trim(t) => {
            return Ok(Some(TrimInfo { drawn: false, size: [1, 1], px_per_ft: None, strips: vec![], problem: Some(format!("{}.", capital(&why))) }));
        }
        Err(_) => return Ok(None),
    };
    let problem = sheet.trouble();
    let mut count = vec![[0; 2]; sheet.all.len()];
    if let Some(p) = sheet.t.place.filter(|_| problem.is_none()) {
        for f in shown_on(d, p.slot, "can't count the faces on the strips")? {
            if let Some(on) = sheet.on(f.all_uvs()) {
                count[on.at][0] += 1;
                count[on.at][1] += usize::from(!on.whole);
            }
        }
    }
    let known = sheet.px_per_ft.is_some();
    let one = |(s, [faces, off]): (&Trim, [usize; 2])| {
        let width = s.rect[2] / sheet.size[0] * s.repeat;
        TrimStripInfo { id: s.id.clone(), name: s.name.clone(), kind: s.kind, rect: s.rect.map(|x| x as u16), height_ft: known.then_some(s.height), width_ft: known.then_some(width), faces, off }
    };
    let strips = sheet.all.iter().zip(count).map(one).collect();
    Ok(Some(TrimInfo { drawn: sheet.drawn.is_some(), size: sheet.size.map(|x| x as u16), px_per_ft: sheet.px_per_ft, strips, problem: problem.map(|p| format!("{p}.")) }))
}

/// `s` with a capital in front.
pub(super) fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

/// How much of a face has to be on a strip for the user to say it is on it.
const MOSTLY: f64 = 0.75;

impl On {
    /// Whether the user says it is on that strip.
    pub fn counts(&self) -> bool {
        self.whole || self.share >= MOSTLY
    }
}

/// `faces` by the strip or piece they lie on, in the order met. Those on textures without strips aren't in it.
pub fn strips_of_faces(d: &Arc<Design>, c: &Arc<Companion>, faces: &[UvSelection]) -> Result<Vec<OnStrips>, SohError> {
    let entry = surface_of(d, c)?;
    let mut sheets: JsMap<u8, Option<Trims>> = JsMap::new();
    let mut out: JsMap<(Text, Option<Text>), Vec<((PartId, Option<StateId>), Vec<u32>)>> = JsMap::new();
    for m in resolve_selection(d, faces, "stripsOfFaces")? {
        for stored in by_number(&m.faces, &m.picked) {
            let slot = slot_of_face((&m.faces, stored[0]))?;
            let sheet = sheets.get_or_set(slot, || {
                let on = entry.textures.iter().filter(|t| t.place.is_some_and(|p| p.slot == u16::from(slot) && p.rect.is_none()));
                on.filter_map(|t| Trims::of(d, &entry, &t.id).ok()).find(|s| s.t.place.is_some())
            });
            let Some(sheet) = sheet else { continue };
            let uvs: Vec<Vec2> = stored.iter().flat_map(|f| uvs_on(&m.faces, *f, UvLayer::Base)).collect();
            let strip = sheet.on(uvs.iter()).filter(On::counts).map(|on| sheet.all[on.at].id.clone());
            out.get_or_set((sheet.t.id.clone(), strip), Vec::new).push(((m.part, m.state), stored));
        }
    }
    Ok(out.into_entries().map(|((texture, strip), l)| OnStrips { faces: selections(l), texture, strip }).collect())
}

// ------------------------------------------------------------------ how one face lies

/// How a face lies on its texture, read from its UVs, so of one laid by hand too.
#[derive(Clone, PartialEq, Debug)]
pub struct Placement {
    pub texture: Text,
    /// The strip or piece it lies on.
    pub strip: Option<Text>,
    /// None when it lies in none of the three ways: `scale` is how to lay another like it.
    pub lay: Option<Lay>,
    pub flip: bool,
    pub turn: bool,
    pub scale: StripScale,
}

/// How a face's U and V grow over it, each a direction and how fast, per foot: by its largest triangle.
pub(super) fn growth(f: &StripFace, uvs: &[Vec2]) -> Option<[Vec3; 2]> {
    let at: Vec<&Vec3> = f.corners().collect();
    let area = |t: usize| length_hypot(&cross(&sub(at[t + 1], at[t]), &sub(at[t + 2], at[t])));
    let t = (0..at.len() / 3).map(|t| t * 3).max_by(|a, b| area(*a).total_cmp(&area(*b)))?;
    let (e, g) = (sub(at[t + 1], at[t]), sub(at[t + 2], at[t]));
    let (ee, eg, gg) = (dot(&e, &e), dot(&e, &g), dot(&g, &g));
    let den = ee * gg - eg * eg;
    if den <= 0.0 {
        return None;
    }
    let one = |k: usize| {
        let (a, b) = (uvs[t + 1][k] - uvs[t][k], uvs[t + 2][k] - uvs[t][k]);
        let (x, y) = ((a * gg - b * eg) / den, (b * ee - a * eg) / den);
        std::array::from_fn(|i| e[i] * x + g[i] * y)
    };
    let out: [Vec3; 2] = [one(0), one(1)];
    out.iter().all(|g| g.iter().all(|x| x.is_finite())).then_some(out)
}

/// Two scales this near are one.
const SAME_SCALE: f64 = 0.03;

/// None for a face whose UVs have no size, or on no texture of the list.
pub fn placement_of(d: &Arc<Design>, c: &Arc<Companion>, face: &UvSelection) -> Result<Option<Placement>, SohError> {
    let entry = surface_of(d, c)?;
    let sel = resolve_selection(d, std::slice::from_ref(face), "placementOf")?;
    let Some(m) = sel.iter().find(|m| !m.picked.is_empty()) else { return Ok(None) };
    let stored = by_number(&m.faces, &m.picked).swap_remove(0);
    let slot = slot_of_face((&m.faces, stored[0]))?;
    let uvs: Vec<Vec2> = stored.iter().flat_map(|f| uvs_on(&m.faces, *f, UvLayer::Base)).collect();
    let mid = uvs.iter().fold([0.0; 2], |s, p| [s[0] + p[0] / uvs.len() as f64, s[1] + p[1] / uvs.len() as f64]);
    let slots = &d.head.header.slots;
    let whole = shown_size(slots.get(usize::from(slot)), slot);
    // A piece of a shared sheet is told by its place there.
    let here = |t: &&SurfaceTexture| {
        t.place.is_some_and(|p| {
            let [x, y] = [mid[0] * whole[0], (1.0 - mid[1]) * whole[1]];
            let on = p.rect.is_none_or(|r| x >= f64::from(r[0]) && y >= f64::from(r[1]) && x <= f64::from(r[0]) + f64::from(r[2]) && y <= f64::from(r[1]) + f64::from(r[3]));
            p.slot == u16::from(slot) && on && !place_is_stale(t, slots)
        })
    };
    let Some(t) = entry.textures.iter().find(here) else { return Ok(None) };
    let sheet = Trims::of(d, &entry, &t.id).ok().filter(|s| s.trouble().is_none());
    let f = StripFace::new(&m.faces, stored);
    let Some([gu, gv]) = growth(&f, &uvs) else { return Ok(None) };
    let size = sheet.as_ref().map_or(whole, |s| s.size);
    let (along, across) = (length_hypot(&gu) * size[0], length_hypot(&gv) * size[1]);
    if along <= 1e-9 || across <= 1e-9 {
        return Ok(None);
    }
    let on = sheet.as_ref().and_then(|s| Some((s, s.on(uvs.iter()).filter(On::counts)?)));
    let kind = on.as_ref().map_or(TrimKind::Strip, |(s, on)| s.all[on.at].kind);
    // The way of the four that lays it as it lies, told by where its top is: on the half of a ship that was mirrored U runs backward, which is
    // no strip upside down.
    let ways = [(false, false), (true, false), (false, true), (true, true)];
    let height = on.as_ref().and_then(|(s, on)| s.px_per_ft.map(|_| s.all[on.at].height));
    let near = |(flip, turn): &(bool, bool)| dot(&across_of(&f, &lone_way(&f, kind, height, *flip, *turn)).0, &scale(&gv, 1.0 / length_hypot(&gv)));
    let (flip, turn) = ways.into_iter().fold(ways[0], |best, w| if near(&w) > near(&best) + 1e-6 { w } else { best });
    let (mut lay, mut up) = (None, 0.0);
    if let Some((s, on)) = &on {
        let x = &s.all[on.at];
        let span = |k: usize| uvs.iter().fold([f64::INFINITY, f64::NEG_INFINITY], |b, p| [js_min(b[0], p[k]), js_max(b[1], p[k])]);
        let ([u0, u1], [v0, v1]) = (span(0), span(1));
        up = (v0 - on.up - s.v(on.at)[0]) * size[1];
        let over = |px: f64, of: f64| (px - of).abs() <= js_max(2.0, SAME_SCALE * of);
        let high = over((v1 - v0) * size[1], x.rect[3]);
        let wide = over((u1 - u0) * size[0], x.rect[2]);
        let same = |a: f64, b: f64| (a / b - 1.0).abs() <= SAME_SCALE;
        // The px a foot at which it is as large as it is.
        let (along_of, across_of) = (size[0] / x.repeat, x.rect[3] / x.height);
        let known = s.px_per_ft.is_some();
        let even = same(along / along_of, across / across_of);
        lay = if x.kind == TrimKind::Piece {
            if high && wide { Some(Lay::Fit) } else if (high || wide) && even { Some(Lay::Proportions) } else { None }
        } else if high && known && same(along, along_of) {
            Some(Lay::Fit)
        } else if high && even {
            Some(Lay::Proportions)
        } else {
            None
        };
        if lay.is_none() && known && same(along, along_of) && same(across, across_of) && (x.kind == TrimKind::Piece || up.abs() <= 2.0) {
            lay = Some(Lay::True);
        }
        up = js_max(0.0, up);
    }
    Ok(Some(Placement { texture: t.id.clone(), strip: on.map(|(s, on)| s.all[on.at].id.clone()), lay, flip, turn, scale: StripScale { along, across, up } }))
}
