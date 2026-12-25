// SPDX-License-Identifier: MIT
//! The edits of the strips and pieces marked on a finished picture. The picture itself is never changed.

use super::bands::{selections, shown_on, Trim, TrimKind, Trims};
use super::map_strip::{put, sheet_for};
use crate::companion::surface::surface_of;
use crate::companion::surface_sheets::{between, full, only};
use crate::companion::surface_trim::{bands_trouble, marked_number, unread_trim, TrimBand, TrimBands, TrimBox};
use crate::companion::{CompanionKey, SurfaceEntry, SurfaceTexture, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::given::{plural, MeshFace};
use crate::js::json::Map;
use crate::js::jsnum::{js_max, js_min, to_js_string};
use crate::model::args::{field, is_int, FromValue};
use crate::model::change::ChangeEvent;
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use crate::texture::image_size::shown_size;
use crate::texture::surface_state::{has_image, with_entry, FaceAt, WriteFacesChange};
use crate::vec3::Vec2;
use crate::wire::Value;
use std::sync::Arc;

pub fn register(makers: &mut Makers) {
    makers.own("setTrimBands", |a, _| {
        let texture = a.typed(0, "texture")?;
        let bands = a.value(1)?.filter(|v| !matches!(v, Value::Null | Value::Undef)).map(|v| BandsInput::read(&v)).transpose()?;
        Ok(Arc::new(SetTrimBands { texture, bands }))
    });
    makers.own("refitStrip", |a, _| Ok(Arc::new(RefitStrip { texture: a.typed(0, "texture")?, strip: a.typed(1, "strip")?, was: a.typed_or_default(2, "opts")? })));
}

/// setTrimBands(texture, bands): the strips and pieces of a finished picture, all of them each time, or None for a plain texture again.
/// One without an id is new. No face moves: `refitStrip` lays those of a strip again.
pub struct SetTrimBands {
    pub texture: Text,
    pub bands: Option<BandsInput>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct BandsInput {
    /// The picture's size, that the px are counted in.
    pub size: [u16; 2],
    /// Undefined keeps what is known, null forgets it.
    pub px_per_ft: Option<Option<f64>>,
    pub bands: Vec<MarkedInput<[u16; 2]>>,
    pub boxes: Vec<MarkedInput<[u16; 4]>>,
}

/// A strip (its rows, top and bottom) or a piece (its box) as a caller gives it. One without an id is new.
#[derive(Clone, PartialEq, Debug)]
pub struct MarkedInput<T> {
    pub id: Option<Text>,
    pub name: Text,
    pub at: T,
}

/// refitStrip(texture, strip, { was? }): the faces on a strip or piece whose edges were moved, laid on it as it is now. `was`: where it
/// was, x, y, w, h in the same px: each face keeps its place on it. Without it, faces that reach over most of it are fitted to its
/// edges, and the others stay.
pub struct RefitStrip {
    pub texture: Text,
    pub strip: Text,
    pub was: Was,
}

#[derive(Clone, Copy, Default)]
pub struct Was(pub Option<[u16; 4]>);

const SET: &str = "can't set the strips";
const REFIT: &str = "can't fit the faces again";

fn refuse(what: &str, why: impl std::fmt::Display) -> SohError {
    SohError::new(format!("{what}: {why}. Nothing was changed."))
}

fn px<const N: usize>(v: Option<&Value>) -> Option<[u16; N]> {
    let Some(Value::List(l)) = v else { return None };
    let all: Vec<u16> = l.iter().map(|x| is_int(Some(x), 0.0, 65535.0).map(|x| x as u16)).collect::<Option<_>>()?;
    all.try_into().ok()
}

impl BandsInput {
    pub(super) fn read(v: &Value) -> Result<BandsInput, SohError> {
        let bad = |why: String| refuse(SET, why);
        let m = only(v, &["size", "pxPerFt", "bands", "boxes"], "the strips are { size, pxPerFt?, bands, boxes? }, or null for a texture without strips").map_err(bad)?;
        let size = px::<2>(m.get("size")).filter(|s| s.iter().all(|x| *x > 0)).ok_or_else(|| refuse(SET, "size is the picture's, [width, height] in px"))?;
        let px_per_ft = match m.get("pxPerFt") {
            None | Some(Value::Undef) => None,
            Some(Value::Null) => Some(None),
            v => Some(Some(between(v, 0.001, 100_000.0).ok_or_else(|| refuse(SET, "pxPerFt is the picture's px to a foot, above 0"))?)),
        };
        let rows = |v: &Value| {
            let m = only(v, &["id", "name", "top", "bottom"], "a strip is { id?, name, top, bottom }, its rows in whole px from the picture's top").map_err(bad)?;
            let at = is_int(m.get("top"), 0.0, 65535.0).zip(is_int(m.get("bottom"), 0.0, 65535.0)).ok_or_else(|| refuse(SET, "a strip's top and bottom are whole px from the picture's top"))?;
            marked(m, [at.0 as u16, at.1 as u16])
        };
        let boxed = |v: &Value| {
            let m = only(v, &["id", "name", "rect"], "a piece is { id?, name, rect: [x, y, width, height] }").map_err(bad)?;
            marked(m, px::<4>(m.get("rect")).ok_or_else(|| refuse(SET, "a piece's rect is [x, y, width, height] in whole px from the top left"))?)
        };
        let Some(Value::List(bands)) = field(m, "bands") else { return Err(refuse(SET, "bands is the list of the picture's strips")) };
        let boxes = match field(m, "boxes") {
            None => &[][..],
            Some(Value::List(l)) => l,
            Some(_) => return Err(refuse(SET, "boxes is the list of the picture's pieces")),
        };
        Ok(BandsInput { size, px_per_ft, bands: bands.iter().map(rows).collect::<Result<_, _>>()?, boxes: boxes.iter().map(boxed).collect::<Result<_, _>>()? })
    }
}

fn marked<T>(m: &Map, at: T) -> Result<MarkedInput<T>, SohError> {
    let id = field(m, "id").map(|v| full(Some(v)).ok_or_else(|| refuse(SET, "an id is text, like band-2"))).transpose()?;
    Ok(MarkedInput { id, name: full(m.get("name")).ok_or_else(|| refuse(SET, "each strip and piece has a name"))?, at })
}

impl FromValue for Was {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        let bad = || SohError::new(format!("{REFIT}: the options are {{ was?: [x, y, w, h] }}, where the strip was. Nothing was changed."));
        let Value::Obj(m) = v else { return Err(bad()) };
        Ok(Was(field(m, "was").map(|v| px::<4>(Some(v)).filter(|r| r[2] > 0 && r[3] > 0).ok_or_else(bad)).transpose()?))
    }
}

impl Op for SetTrimBands {
    fn label(&self) -> String {
        if self.bands.is_none() { "Remove trim strips" } else { "Set trim strips" }.to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (d, c) = (before.design(), before.companion());
        let entry = surface_of(d, c)?;
        let t = entry.textures.iter().find(|t| t.id == self.texture).ok_or_else(|| refuse(SET, format_args!("there is no texture {}", self.texture)))?;
        if unread_trim(t) {
            return Err(refuse(SET, format_args!("{} has strips from another version of Drydock, which this one can't read and would lose", t.name)));
        }
        let was = Trims::of(d, &entry, &t.id).ok();
        if was.as_ref().is_some_and(|w| w.drawn.is_some()) {
            return Err(refuse(SET, format_args!("Drydock draws the strips of {}. Change them with setTrimSheet", t.name)));
        }
        let mut notes = vec![];
        let now = match &self.bands {
            None if t.trim.is_none() => return Err(refuse(SET, format_args!("{} has no strips to remove", t.name))),
            None => {
                notes.push(format!("{} is a plain texture again. Its faces stay as they are.", t.name));
                SurfaceTexture { trim: None, ..t.clone() }
            }
            Some(b) => {
                if let Some(p) = t.place.filter(|p| p.rect.is_some()) {
                    return Err(refuse(SET, format_args!("{} is a piece of the sheet in slot {}, and strips need a slot of their own. Add its picture as a texture of its own", t.name, p.slot)));
                }
                let next = b.made(t.trim.as_deref())?;
                let slot = t.place.and_then(|p| d.head.header.slots.get(usize::from(p.slot))).filter(|s| has_image(s));
                if let Some([w, h]) = slot.map(|s| shown_size(Some(s), 0).map(|x| x as u16)).filter(|s| !next.same_shape(*s)) {
                    return Err(refuse(SET, format_args!("size is {} x {}, and the picture of {} has another shape, {w} x {h}", next.size[0], next.size[1], t.name)));
                }
                let (strips, pieces) = (next.bands.len(), next.boxes.len());
                let pieces = if pieces > 0 { format!(" and {}", plural(pieces as f64, "piece", "pieces")) } else { String::new() };
                notes.push(format!("{} has {}{pieces} to lay faces on.", t.name, plural(strips as f64, "strip", "strips")));
                if !t.repeats {
                    notes.push(format!("{} repeats from now on, as its strips run on past its sides, so it keeps a slot of its own.", t.name));
                }
                notes.extend(moved(d, was.as_ref(), &next)?);
                SurfaceTexture { trim: Some(Arc::new(next)), repeats: true, ..t.clone() }
            }
        };
        let textures = entry.textures.iter().map(|x| if x.id == t.id { now.clone() } else { x.clone() }).collect();
        let list = Arc::new(SurfaceEntry { textures: Arc::new(textures), ..(*entry).clone() });
        let made = Made::new(d.clone(), ChangeEvent::companion(vec![CompanionKey::Surface]).with_notes(notes));
        Ok(made.recording(move |c, _| Ok(with_entry(&c, &list))))
    }
}

/// What to say of faces on strips whose edges moved, or that are gone.
fn moved(d: &Arc<Design>, was: Option<&Trims>, now: &TrimBands) -> Result<Option<String>, SohError> {
    let Some((was, place)) = was.and_then(|w| Some((w, w.t.place.filter(|p| p.rect.is_none())?))) else { return Ok(None) };
    let share = |r: [f64; 4], [w, h]: [f64; 2]| [r[0] / w, r[1] / h, r[2] / w, r[3] / h];
    let size = now.size.map(f64::from);
    let rect = |id: &Text| {
        let band = now.bands.iter().find(|b| b.id == *id).map(|b| [0.0, f64::from(b.top), size[0], f64::from(b.bottom - b.top)]);
        band.or_else(|| now.boxes.iter().find(|b| b.id == *id).map(|b| b.rect.map(f64::from))).map(|r| share(r, size))
    };
    let other: Vec<bool> = was.all.iter().map(|x| rect(&x.id).is_none_or(|r| r.iter().zip(share(x.rect, was.size)).any(|(a, b)| (a - b).abs() > 1e-9))).collect();
    if !other.contains(&true) {
        return Ok(None);
    }
    let n = shown_on(d, place.slot, SET)?.iter().filter(|f| was.on(f.all_uvs()).is_some_and(|on| other[on.at])).count();
    Ok((n > 0).then(|| format!("{} on strips that were moved or removed, and stayed where {}. refitStrip lays the faces of a strip on it again.", plural(n as f64, "face lies", "faces lie"), if n == 1 { "it was" } else { "they were" })))
}

impl BandsInput {
    /// As the record has them, those without an id numbered on.
    fn made(&self, was: Option<&TrimBands>) -> Result<TrimBands, SohError> {
        if self.bands.is_empty() && self.boxes.is_empty() {
            return Err(refuse(SET, "mark one strip or piece at least, or give null for a texture without strips"));
        }
        let given = || self.bands.iter().map(|b| &b.id).chain(self.boxes.iter().map(|b| &b.id)).flatten();
        if let Some(id) = given().find(|id| marked_number(id) == 0.0) {
            return Err(refuse(SET, format_args!("{id} is no id of a strip or a piece. They are like band-2 and box-3; leave it out for a new one")));
        }
        let had = was.into_iter().flat_map(|w| w.bands.iter().map(|b| &b.id).chain(w.boxes.iter().map(|b| &b.id)));
        let mut last = given().chain(had).map(marked_number).fold(0.0, js_max);
        let mut id = |given: &Option<Text>, word: &str| {
            given.clone().unwrap_or_else(|| {
                last += 1.0;
                format!("{word}-{}", to_js_string(last)).into()
            })
        };
        let mut bands: Vec<TrimBand> = self.bands.iter().map(|b| TrimBand { id: id(&b.id, "band"), name: b.name.clone(), top: b.at[0], bottom: b.at[1] }).collect();
        bands.sort_by_key(|b| b.top);
        let boxes = self.boxes.iter().map(|b| TrimBox { id: id(&b.id, "box"), name: b.name.clone(), rect: b.at }).collect();
        let known = was.and_then(|w| w.px_per_ft.map(|d| d * f64::from(self.size[1]) / f64::from(w.size[1])));
        let t = TrimBands { size: self.size, px_per_ft: self.px_per_ft.unwrap_or(known), bands, boxes };
        bands_trouble(&t).map_or(Ok(t), |why| Err(refuse(SET, why)))
    }
}

impl Op for RefitStrip {
    fn label(&self) -> String {
        "Fit faces to strip again".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (d, c) = (before.design(), before.companion());
        let (entry, sheet) = sheet_for(d, c, &self.texture, REFIT)?;
        if sheet.drawn.is_some() {
            return Err(refuse(REFIT, format_args!("the faces of {} go with its strips by themselves, as Drydock draws it", sheet.t.name)));
        }
        if let Some(why) = sheet.trouble() {
            return Err(refuse(REFIT, why));
        }
        let at = sheet.find(&self.strip).ok_or_else(|| refuse(REFIT, format_args!("{} has no strip {}", sheet.t.name, self.strip)))?;
        let strip = &sheet.all[at];
        let place = sheet.t.place.ok_or_else(|| refuse(REFIT, format_args!("no face shows {}", sheet.t.name)))?;
        // The strip where it was, alone, so that nothing else there now claims its faces.
        let old = self.was.0.map(|r| sheet.only(Trim { rect: r.map(f64::from), ..strip.clone() }));
        let piece = strip.kind == TrimKind::Piece;
        let to = [if piece { sheet.inner_u(at) } else { [0.0, 1.0] }, sheet.inner_v(at)];
        let mut laid = vec![];
        let mut stay = 0;
        for f in shown_on(d, place.slot, REFIT)? {
            let of = old.as_ref().unwrap_or(&sheet);
            let Some(on) = of.on(f.all_uvs()).filter(|on| on.at == if old.is_some() { 0 } else { at }) else { continue };
            let left = if piece { f.all_uvs().map(|p| p[0]).fold(f64::INFINITY, js_min).floor() } else { 0.0 };
            // What of the sheet goes to the strip's edges: where the strip was, or the face's own extent.
            let from = if old.is_some() {
                if !on.whole {
                    stay += 1;
                    continue;
                }
                // As faces are laid: half a texel inside its edges, or each fit would shrink them by another half.
                [if piece { of.inner_u(0) } else { [0.0, 1.0] }, of.inner_v(0)]
            } else {
                let own: [[f64; 2]; 2] = std::array::from_fn(|k| f.all_uvs().fold([f64::INFINITY, f64::NEG_INFINITY], |b, p| [js_min(b[0], p[k]), js_max(b[1], p[k])]));
                let own = [own[0].map(|x| x - left), own[1].map(|x| x - on.up)];
                let least = |k: usize| (own[k][1] - own[k][0]) / (to[k][1] - to[k][0]) >= MOST_OF_IT;
                if !least(1) || piece && !least(0) {
                    stay += 1;
                    continue;
                }
                [if piece { own[0] } else { [0.0, 1.0] }, own[1]]
            };
            let lay = |k: usize, x: f64| {
                let share = (x - from[k][0]) / js_max(from[k][1] - from[k][0], 1e-12);
                (to[k][0] + share * (to[k][1] - to[k][0])).clamp(to[k][0], to[k][1])
            };
            let new = |p: &Vec2| [if piece { lay(0, p[0] - left) } else { p[0] }, lay(1, p[1] - on.up)];
            for (face, uvs) in f.stored.iter().zip(&f.uvs) {
                let uvs = uvs.iter().map(new).collect();
                laid.push(WriteFacesChange { at: FaceAt { part: f.part, state: f.state, face: *face, f: MeshFace { mesh: f.mesh.clone(), face: *face } }, slot: None, uvs: Some(uvs) });
            }
        }
        if laid.is_empty() {
            let note = format!("No face lies over {}{}, so none was fitted.", strip.name, if stay > 0 { " from edge to edge" } else { "" });
            return Ok(Made::new(d.clone(), ChangeEvent::nothing().with_notes(vec![note])));
        }
        let parts = selections(laid.iter().map(|x| ((x.at.part, x.at.state), vec![x.at.face])));
        let n: usize = parts.len();
        let mut notes = vec![format!("The faces on {} of {} are fitted to it again, on {}.", strip.name, sheet.t.name, plural(n as f64, "part", "parts"))];
        if stay > 0 {
            notes.push(format!("{} on it shows only a part of it or reaches past it, and stayed.", plural(f64::from(stay), "face", "faces")));
        }
        put(d, c, &entry, &sheet.t, laid, notes, None)
    }
}

/// Without knowing where a strip was, a face that covers this much of its height was laid over all of it.
const MOST_OF_IT: f64 = 0.75;
