// SPDX-License-Identifier: MIT
//! Lettering and pictures on the hull (job 3). The edits' arguments are in core-rs/src/api/sheets.ts. `mark_spot` is the one rule: the
//! preview, the click and the edits ask it with the same numbers. The rule itself is in build/mark_fit.rs, the faces in
//! build/mark_mesh.rs, the edits placeDecal and copyToDecal in build/decal_edits.rs.
//!
//! **What a mark is.** A Decal part of one flat face (over bends, one for each flat piece of the hull), marked to follow, with a record
//! (`MarkEntry`) that names its texture. Lettering is a text recipe in white on a clear 1-bit sheet, colored by its faces' paint: marks of
//! one text share a sheet whatever their colors and heights.
//!
//! **Where it is** is read from its own faces, never from the record: the plane and the axes fitted through their UVs. So a mark whose hull
//! moved is changed where it is now, and one whose faces no longer lie in one plane takes a color but no new text.
//!
//! **A place** is the middle of the capitals, or of the picture. So new text stays on the line the old one stood on.

use crate::build::mark_fit::{around, areas_with_room, in_rect, judge, selections, touch, unit, Ask, Frame, Judged, Near, Piece, Rect, Ship, Why, FLAT_FT};
use crate::build::mark_mesh::{decal_attr, lifted, paint_of, quad, Bit};
use crate::build::hull::kernel::{closest_on_tri, Corner};
use crate::build::hull::regions::field_weights;
use crate::build::new_part::{new_part, NewPartOptions, PartGeometry};
use crate::companion::placed_props::from_base64;
use crate::companion::surface::next_texture_id;
use crate::companion::surface_paint::{stack_of, with_stack};
use crate::companion::surface_sheets::{mark_of, only, read_font, read_line_of_text, rgb, unread_whole, with_mark, Align, FontName, MarkEntry, PxRect, Recipe, TextRecipe};
use crate::companion::{Axis, Blend, Companion, Depth, LayerColor, LayerKind, OverlayMode, PaintLayer, PaintStack, SurfaceEntry, SurfaceTexture, Text, TextureSource};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::decode_face_attr;
use crate::format::part_types::DECAL;
use crate::format::parts::{Part, PartBody, PartHeader, PartId};
use crate::given::{FacesOrAll, TypeOrName};
use crate::js::jsnum::to_js_string;
use crate::js::json::Map;
use crate::mesh::Mesh;
use crate::model::args::{field, in_front};
use crate::model::change::ChangeEvent;
use crate::model::commands::{add_part, patch_faces, replace_parts, AttrPatch};
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use crate::texture::auto_density::{auto_density, is_kit_part, DensityRole};
use crate::texture::decal::{DECAL_OFFSET_RANGE_FT, MARK_MARGIN_FT};
use crate::texture::font::{load_font, require_glyphs, text_edges, FontChoice, OutlineFont, TextEdgesOpts};
use crate::texture::fonts::own_font;
use crate::texture::image::{png_size, Image};
use crate::texture::paint::commit::{CommitTexture, CommitTextureO};
use crate::texture::sheets::draw::check_recipe;
use crate::texture::sheets::given::{read_mark_height, read_mark_spec};
use crate::texture::sheets::new_sheet::{new_sheet, NewSheet};
use crate::texture::sheets::steps::Steps;
use crate::texture::surface_state::{faces_by_slot, has_image, in_rect as on_piece, option_sources, picture_of, slot_of_face, SurfaceSources};
use crate::texture::textures::{ApplySource, ApplyTexture, ApplyTextureOptions, ApplyTextureOptionsProjection};
use crate::texture::uv::{UvSelection, UvSelectionInclude};
use crate::vec3::{add_scaled, cross, dot, length, scale, sub, Vec2, Vec3};
use crate::wire::Value;
use std::sync::Arc;

const ADD: &str = "can't add the mark";
const SET: &str = "can't change the mark";
pub(super) const SAME: &str = "Nothing was changed.";

pub fn register(makers: &mut Makers) {
    makers.own("addMark", |a, _| {
        let v = a.value(0)?.unwrap_or(Value::Undef);
        let (mark, sources) = read_mark(&v).map_err(|why| refused(ADD, &why))?;
        Ok(Arc::new(AddMark { mark, sources }))
    });
    makers.own("setMark", |a, _| {
        let part = a.id(0)?;
        let v = a.value(1)?.unwrap_or(Value::Undef);
        let sources = sources_in(&v).map_err(|why| refused(SET, &why))?;
        Ok(Arc::new(SetMark { part, patch: read_patch(&v).map_err(|why| refused(SET, &why))?, sources }))
    });
    makers.own("placeDecal", super::decal_edits::read_place_decal);
    makers.own("copyToDecal", super::decal_edits::read_copy_to_decal);
}

/// The pictures a host read, among the fields of a mark or of a change to one.
fn sources_in(v: &Value) -> Result<Option<SurfaceSources>, String> {
    if let Value::Obj(m) = v { option_sources(m, "the mark").map_err(|e| e.message) } else { Ok(None) }
}

/// A mark as an edit or a question gets it, and the pictures its host read (`sources`: PNGs by texture id). A question needs no more of a
/// PNG than its first 64 bytes, which have its size.
pub fn read_mark(v: &Value) -> Result<(MarkSpec, Option<SurfaceSources>), String> {
    let sources = sources_in(v)?;
    let Value::Obj(m) = v else { return Ok((read_mark_spec(v)?, sources)) };
    let mut rest = Map::new();
    m.iter().filter(|(k, _)| k.as_str() != Some("sources")).for_each(|(k, v)| _ = rest.insert_key(k.clone(), v.clone()));
    Ok((read_mark_spec(&Value::Obj(rest))?, sources))
}

/// The refusal of an edit: what can't be done, and why, without its full stop.
pub(super) fn refused(what: &str, why: &str) -> SohError {
    SohError::new(format!("{what}: {why}. {SAME}"))
}

#[derive(Clone, PartialEq, Debug)]
pub enum MarkWhat {
    Text { text: Text, font: FontName },
    Texture(Text),
}

#[derive(Clone, PartialEq, Debug)]
pub struct MarkSpec {
    pub what: MarkWhat,
    pub at: Vec3,
    /// The hull's own there when left out. The mark always lies in the hull's plane: this says which side of the hull is meant.
    pub normal: Option<Vec3>,
    pub up: Option<Vec3>,
    pub height_ft: f64,
    pub color: Option<[u8; 3]>,
    pub mirror: Option<(Axis, f64)>,
    pub offset_ft: Option<f64>,
    pub over_bends: bool,
}

named! {
    pub enum MarkWhy { Bent = "bent", Edge = "edge", Blocked = "blocked" }
}

#[derive(Clone)]
pub struct MarkSpot {
    /// None: it fits.
    pub why: Option<MarkWhy>,
    /// The box, with its margin, off the hull as the mark would lie: bottom left, bottom right, top right, top left, as it reads.
    pub corners: [Vec3; 4],
    /// The faces in the way, or where it bends.
    pub faces: Vec<UvSelection>,
    /// The largest height that would fit at that point, when it doesn't.
    pub fits_ft: Option<f64>,
    /// How far a mark over bends is stretched at most: 1 is not at all.
    pub stretch: f64,
    /// The marks under it, which lift it.
    pub over: u32,
}

pub fn mark_spot(d: &Arc<Design>, c: &Arc<Companion>, m: &MarkSpec, sources: Option<&SurfaceSources>) -> Result<MarkSpot, SohError> {
    let sentence = |e: SohError| SohError { no_room: e.no_room, ..SohError::new(format!("{}.", e.message.trim_end_matches('.'))) };
    let form = form_of(d, &crate::companion::surface::surface_of(d, c)?, &m.what, sources).map_err(sentence)?;
    let Some(p) = place(d, c, m, &form, vec![]).map_err(sentence)? else {
        // The pointer is over something else than the hull: the box stands there in red.
        let f = m.normal.as_ref().and_then(unit).and_then(|n| Frame::new(m.at, n, m.up.as_ref()));
        let f = f.ok_or_else(|| SohError::new(format!("{NO_HULL}.")))?;
        return Ok(MarkSpot { why: Some(MarkWhy::Edge), corners: form.rect(m.height_ft).corners().map(|q| f.from(&[q[0], q[1], 0.0])), faces: vec![], fits_ft: None, stretch: 1.0, over: 0 });
    };
    let j = &p.judged;
    Ok(MarkSpot {
        why: j.why.map(|w| match w {
            Why::Bent => MarkWhy::Bent,
            Why::Edge => MarkWhy::Edge,
            Why::Blocked => MarkWhy::Blocked,
        }),
        corners: p.rect.corners().map(|q| j.frame.from(&[q[0], q[1], j.lift])),
        faces: selections(&p.near, &j.at),
        fits_ft: p.fits_ft,
        stretch: j.stretch,
        over: j.over.len() as u32,
    })
}

/// Where such a mark would fit: Show room. The flat areas that face about its way (its normal, or the hull's at its place) with a place for
/// it somewhere, on a grid a quarter of its height apart.
pub fn flat_areas(d: &Arc<Design>, c: &Arc<Companion>, m: &MarkSpec, sources: Option<&SurfaceSources>) -> Result<Vec<UvSelection>, SohError> {
    let form = form_of(d, &crate::companion::surface::surface_of(d, c)?, &m.what, sources)?;
    let ship = Ship::new(d, c, vec![])?;
    let n = match &m.normal {
        Some(n) => unit(n),
        None => ship.foot(&m.at, None).map(|(t, _)| t.n),
    };
    let n = n.ok_or_else(|| SohError::new(format!("{NO_HULL}, so give the way it should face.")))?;
    Ok(areas_with_room(&ship, &n, m.up.as_ref(), &form.rect(m.height_ft), m.height_ft / 4.0))
}

const NO_HULL: &str = "there is no hull at that point: a mark goes on a Hull or Mesh part, within 0.25 ft of the point given";

// ------------------------------------------------------------------ what a mark looks like, in feet

/// Lettering for capitals 1 ft high.
#[derive(Clone, Copy, Debug)]
struct Letters {
    wide: f64,
    /// From the line it stands on up to its top, 1 at least, and down to its foot.
    top: f64,
    foot: f64,
}

/// What it shows, before it has a height.
#[derive(Clone, Copy, Debug)]
enum Form {
    Text(Letters),
    /// Width over height.
    Picture(f64),
}

impl Form {
    /// The box round the place for capitals, or a picture, `h` high. Lettering has a margin round it, a quarter of its capitals' height at
    /// most; a picture has its own.
    fn rect(&self, h: f64) -> Rect {
        match self {
            Form::Text(l) => {
                let (m, w) = (margin_ft(h), l.wide * h / 2.0);
                Rect { lo: [-w - m, -(l.foot + 0.5) * h - m], hi: [w + m, (l.top - 0.5) * h + m] }
            }
            Form::Picture(aspect) => Rect { lo: [-aspect * h / 2.0, -h / 2.0], hi: [aspect * h / 2.0, h / 2.0] },
        }
    }
}

fn margin_ft(h: f64) -> f64 {
    MARK_MARGIN_FT.min(h / 4.0)
}

/// The font a mark names.
fn font_named(f: &FontName) -> Result<Arc<OutlineFont>, SohError> {
    match f {
        FontName::Lcars => load_font(&FontChoice::Lcars),
        FontName::Sans => load_font(&FontChoice::Sans),
        FontName::File { file, sha256 } => own_font(&sha256.to_string()).ok_or_else(|| SohError::new(format!("the font file {file} isn't there. Put it back in the design's textures folder, or choose another font"))),
    }
}

/// The capitals' height that lettering is measured at, px: whole pixels are nothing beside it.
const MEASURE_PX: f64 = 512.0;

/// How large a text is, by the box `text_masks` draws it in: as wide as its letters' advances, or as its ink where that goes past them.
fn letters_of(text: &Text, font: &OutlineFontRef) -> Result<Letters, SohError> {
    let text = text.to_string();
    require_glyphs(font, &text)?;
    let em_px = MEASURE_PX * font.units_per_em / font.cap_height;
    let t = text_edges(font, &text, &TextEdgesOpts { em_px, pad: None, track_em: None, draws: Some(true) })?;
    let past = |x: f64| if x > 0.0 { x } else { 0.0 };
    let l = Letters {
        wide: (t.text_width + past(-t.x0) + past(t.x1 - t.text_width)) / MEASURE_PX,
        top: ((t.baseline - t.top) / MEASURE_PX).max(1.0),
        foot: past((t.bottom - t.baseline) / MEASURE_PX),
    };
    if l.wide > 0.0 && l.wide.is_finite() { Ok(l) } else { Err(SohError::new("the text has no letters to show")) }
}
type OutlineFontRef = Arc<OutlineFont>;

/// Texture `id` of the list, one that a mark or a decal can show.
pub(super) fn picture_named<'e>(entry: &'e SurfaceEntry, id: &Text) -> Result<&'e SurfaceTexture, SohError> {
    let t = entry.textures.iter().find(|t| t.id == *id).ok_or_else(|| SohError::new(format!("there is no texture {id} in the list")))?;
    if t.repeats {
        return Err(SohError::new(format!("{} is a Surface, which repeats, and this takes a Picture. Set its kind to Picture first, or choose another texture", t.name)));
    }
    Ok(t)
}

/// A picture's size in px, from what says it soonest: this is asked at every move of the pointer.
fn picture_px(d: &Design, entry: &SurfaceEntry, t: &SurfaceTexture, sources: Option<&SurfaceSources>) -> Result<Vec2, SohError> {
    if let TextureSource::Stack(id) = &t.source {
        if let Some(s) = entry.stacks.as_ref().and_then(|s| s.get(id)) {
            return Ok(s.size.map(f64::from));
        }
    }
    if let Some(p) = &t.place {
        if let Some([_, _, w, h]) = p.rect {
            return Ok([f64::from(w), f64::from(h)]);
        }
        if let Some(i) = d.head.header.slots.get(usize::from(p.slot)).filter(|s| has_image(s)).and_then(|s| s.image.as_ref()) {
            return png_size(&i.png.bytes);
        }
    }
    // On no slot: as `picture_of` takes it, the list's own, then what the host read, then the copy kept of it.
    if let TextureSource::File { file, original } = &t.source {
        // The header is in the first 24 bytes.
        let kept = |f: &Text| entry.unsaved.as_ref().and_then(|u| u.get(f)).and_then(|b| b.get(..64)).map(|head| from_base64(head));
        let read = || sources.and_then(|s| s.get(&t.id.to_string())).cloned();
        if let Some(png) = kept(file).or_else(read).or_else(|| original.as_ref().and_then(kept)) {
            return png_size(&png);
        }
    }
    Err(SohError::new(format!("{} is on no face yet, and its picture can't be read. Look whether its file is in the design's textures folder", t.name)))
}

fn form_of(d: &Design, entry: &Arc<SurfaceEntry>, what: &MarkWhat, sources: Option<&SurfaceSources>) -> Result<Form, SohError> {
    match what {
        MarkWhat::Text { text, font } => Ok(Form::Text(letters_of(text, &font_named(font)?)?)),
        MarkWhat::Texture(id) => {
            let t = picture_named(entry, id)?;
            if let Some((_, r)) = lettering(entry, t) {
                return Ok(Form::Text(letters_of(&r.text, &font_named(&r.font)?)?));
            }
            let [w, h] = picture_px(d, entry, t, sources)?;
            Ok(Form::Picture(w / h))
        }
    }
}

// ------------------------------------------------------------------ a place

/// A place judged, and what it was judged by.
struct Place<'d> {
    near: Vec<Near<'d>>,
    judged: Judged,
    rect: Rect,
    /// The part under the place.
    host: PartId,
    fits_ft: Option<f64>,
}

/// The least height that is offered in place of one that doesn't fit.
const LEAST_FT: f64 = 0.02;

/// The mark's place judged; None where there is no hull. `skip`: parts that don't count, the mark itself when it is changed.
fn place<'d>(d: &'d Arc<Design>, c: &'d Arc<Companion>, m: &MarkSpec, form: &Form, skip: Vec<PartId>) -> Result<Option<Place<'d>>, SohError> {
    let [lo, hi] = DECAL_OFFSET_RANGE_FT;
    if m.offset_ft.is_some_and(|o| !(lo..=hi).contains(&o)) {
        return Err(SohError::new(format!("its offsetFt is from {lo} to {hi} ft off the hull")));
    }
    let ship = Ship::new(d, c, skip)?;
    let Some((under, at)) = ship.foot(&m.at, m.normal.as_ref()) else { return Ok(None) };
    let first = Frame::new(at, under.n, m.up.as_ref()).ok_or_else(|| SohError::new("its up points straight out of the hull, so nothing says which way it reads"))?;
    // Settled once, so that a plane fitted a hair otherwise doesn't turn it.
    let up = m.up.unwrap_or(first.u);
    let rect = form.rect(m.height_ft);
    let near = around(&ship, &first, &rect);
    let ask = Ask { over_bends: m.over_bends, offset: m.offset_ft };
    let judged = judge(c, &near, &first, Some(&up), &rect, &ask);
    let fits_ft = judged.why.and_then(|_| largest(m.height_ft, &|h| judge(c, &near, &first, Some(&up), &form.rect(h), &ask).why.is_none()));
    Ok(Some(Place { near, judged, rect, host: under.part, fits_ft }))
}

/// The largest height under `h` that `fits`, found by halving and rounded down to three digits.
fn largest(h: f64, fits: &dyn Fn(f64) -> bool) -> Option<f64> {
    let (mut lo, mut hi) = (LEAST_FT.min(h / 2.0), h);
    if !fits(lo) {
        return None;
    }
    for _ in 0..12 {
        let mid = (lo * hi).sqrt();
        if fits(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let unit = 10f64.powi(lo.log10().floor() as i32 - 2);
    let round = (lo / unit).floor() * unit;
    // Without the tail that a power of ten leaves.
    let round = (round * 1e6).round() / 1e6;
    Some(if round > 0.0 && round <= lo && fits(round) { round } else { lo })
}

/// Why a mark isn't made at a place: what stops it, where, and what would do.
fn why_not(p: &Place<'_>, m: &MarkSpec, form: &Form, side: &str) -> String {
    let parts = |at: &[usize]| {
        let mut ids: Vec<PartId> = at.iter().filter_map(|i| p.near.get(*i)).map(|t| t.part).collect();
        ids.sort_unstable();
        ids.dedup();
        let more = if ids.len() > 4 { " and others" } else { "" };
        let named = ids.iter().take(4).map(|i| i.to_string()).collect::<Vec<_>>().join(", ");
        format!("{} {named}{more}", if ids.len() == 1 { "part" } else { "parts" })
    };
    let at = &p.judged.at;
    let (why, or) = match p.judged.why {
        Some(Why::Bent) if m.over_bends => (format!("the hull leans more than 30 degrees away under it ({})", parts(at)), ""),
        Some(Why::Bent) => (format!("the hull bends under it, by more than {FLAT_FT} ft ({})", parts(at)), ", or lay it over the bend with overBends"),
        Some(Why::Blocked) => (format!("{} {} in the way, less than 0.5 ft over the hull there", parts(at), if at.iter().all(|i| p.near[*i].part == p.near[at[0]].part) { "stands" } else { "stand" }), ""),
        _ => ("the hull ends or steps inside its box".to_owned(), ""),
    };
    let what = if matches!(form, Form::Text(_)) { "Capitals" } else { "A picture" };
    let fits = p.fits_ft.map_or_else(|| "Nothing of any height fits at that point".to_owned(), |h| format!("{what} {} ft high would fit at that point", to_js_string(h)));
    format!("{side}{why}. {fits}; else move it{or}")
}

/// The mark on the other side of its mirror plane, a mark alone.
fn mirrored(m: &MarkSpec, (axis, at): (Axis, f64)) -> MarkSpec {
    let k = match axis {
        Axis::X => 0,
        Axis::Y => 1,
        Axis::Z => 2,
    };
    let turned = |v: &Vec3| {
        let mut v = *v;
        v[k] = -v[k];
        v
    };
    let mut p = m.at;
    p[k] = 2.0 * at - p[k];
    MarkSpec { at: p, normal: m.normal.as_ref().map(turned), up: m.up.as_ref().map(turned), mirror: None, ..m.clone() }
}

/// Whether two boxes lie over each other.
fn overlap(a: &Place<'_>, b: &Place<'_>) -> bool {
    let at: Vec<Vec3> = b.rect.corners().iter().map(|q| a.judged.frame.to(&b.judged.frame.from(&[q[0], q[1], 0.0]))).collect();
    let near = at.iter().any(|q| q[2].abs() < 0.1) && dot(&a.judged.frame.n, &b.judged.frame.n) > 0.5;
    near && in_rect(&at, &a.rect).len() > 2
}

// ------------------------------------------------------------------ a mark's picture

/// How a texture's own picture lies on a mark: px of the picture against feet round the place.
#[derive(Clone, Copy, Debug)]
struct Art {
    size: Vec2,
    /// The place, y down.
    middle: Vec2,
    px_per_ft: f64,
}

impl Art {
    /// The UV in the picture of a point of the mark's frame.
    fn uv(&self, q: Vec2) -> Vec2 {
        let v = [(self.middle[0] + q[0] * self.px_per_ft) / self.size[0], 1.0 - (self.middle[1] - q[1] * self.px_per_ft) / self.size[1]];
        v.map(|x| x.clamp(0.0, 1.0))
    }

    /// The box, no larger than the picture: past it the picture would repeat.
    fn within(&self, r: &Rect) -> Rect {
        let [w, h] = self.size;
        let ([x, y], k) = (self.middle, 1.0 / self.px_per_ft);
        Rect { lo: [r.lo[0].max(-x * k), r.lo[1].max(-(h - y) * k)], hi: [r.hi[0].min((w - x) * k), r.hi[1].min(y * k)] }
    }
}

/// Where text recipe `r` puts its letters: the capitals' height in px, and their middle. It draws the largest that fit its box, centered up
/// and down (texture/sheets/draw.rs).
fn drawn_at(r: &TextRecipe, l: &Letters) -> (f64, Vec2) {
    let [x, y, w, h] = r.rect.map(f64::from);
    let cap = (w / l.wide).min(h / (l.top + l.foot));
    let slack = w - l.wide * cap;
    let left = match r.align {
        Align::Left => 0.0,
        Align::Center => slack / 2.0,
        Align::Right => slack,
    };
    let top = y + (h - (l.top + l.foot) * cap) / 2.0;
    (cap, [x + left + l.wide * cap / 2.0, top + (l.top - 0.5) * cap])
}

/// The first text layer of a texture and its stack.
fn text_of(entry: &Arc<SurfaceEntry>, t: &SurfaceTexture) -> Option<(Arc<PaintStack>, TextRecipe)> {
    let s = stack_of(entry, t).filter(|s| s.as_read.is_none())?;
    let r = s.layers.iter().find_map(|l| if let Some(Recipe::Text(r)) = &l.recipe { Some(r.clone()) } else { None })?;
    Some((s, r))
}

/// The text of a texture that is lettering and nothing else, as the marks' own are. With more on it a texture is a picture, shown whole.
fn lettering(entry: &Arc<SurfaceEntry>, t: &SurfaceTexture) -> Option<(Arc<PaintStack>, TextRecipe)> {
    text_of(entry, t).filter(|(s, _)| is_plain(s))
}

/// The art of a texture that is there, for a mark of height `h`.
fn art_of(d: &Design, entry: &Arc<SurfaceEntry>, t: &SurfaceTexture, h: f64, sources: Option<&SurfaceSources>) -> Result<Art, SohError> {
    if let Some((s, r)) = lettering(entry, t) {
        let (cap, middle) = drawn_at(&r, &letters_of(&r.text, &font_named(&r.font)?)?);
        return Ok(Art { size: s.size.map(f64::from), middle, px_per_ft: cap / h });
    }
    let size = picture_px(d, entry, t, sources)?;
    Ok(Art { size, middle: size.map(|x| x / 2.0), px_per_ft: size[1] / h })
}

/// Texels a foot over Auto's for the hull: a 1-bit texel costs an eighth of a byte.
const SHARPER: f64 = 4.0;
/// Capitals under this can't be read, whatever Auto says.
const LEAST_CAP_PX: f64 = 24.0;

/// A sheet for lettering: its size, the text's box in it, and the capitals' height.
fn sheet_for(l: &Letters, h: f64, px_per_ft: f64) -> Result<([u16; 2], PxRect, f64), SohError> {
    let edge = margin_ft(h) / h;
    // The most that a sheet of 2048 px holds, with whole pixels to spare all round.
    let most = 2036.0 / (l.wide + 2.0 * edge).max(l.top + l.foot + 2.0 * edge);
    if most < 4.0 {
        return Err(SohError::new("the text is too long for one line: 2,048 px, the widest a picture may be, leaves its capitals under 4 px. Make two marks of it"));
    }
    let cap = (px_per_ft * h).max(LEAST_CAP_PX).min(most);
    let m = (edge * cap).ceil().max(2.0) as u16;
    // A pixel more than the letters, which are drawn in whole ones.
    let (w, tall) = ((l.wide * cap).ceil() as u16 + 1, ((l.top + l.foot) * cap).ceil() as u16 + 1);
    Ok(([w + 2 * m, tall + 2 * m], [m, m, w, tall], cap))
}

/// The texel density a new mark on `host` should have.
fn density(d: &Arc<Design>, c: &Arc<Companion>, host: PartId, r: &Rect) -> Result<f64, SohError> {
    let role = if is_kit_part(d, c, host) { DensityRole::Kit } else { DensityRole::Hull };
    let area = ((r.hi[0] - r.lo[0]) * (r.hi[1] - r.lo[1])).max(1e-6);
    Ok(auto_density(d, c, area, role, 1.0, None)?.px_per_ft * SHARPER)
}

/// The recipe of a new mark's text: white, as its faces' paint colors it, with hard edges. `sheet_for` gives it its box.
fn new_text(text: &Text, font: &FontName) -> TextRecipe {
    TextRecipe { text: text.clone(), font: font.clone(), color: LayerColor::Rgba([255; 4]), rect: [0; 4], align: Align::Center, hard: true }
}

fn text_layer(id: Text, r: TextRecipe) -> PaintLayer {
    PaintLayer { id, name: r.text.clone(), kind: LayerKind::Text, visible: true, opacity: 1.0, blend: Blend::Normal, mask: None, file: None, sha256: None, fill: None, recipe: Some(Recipe::Text(r)), extra: None }
}

/// Whether a stack is lettering alone, as marks have it.
fn is_plain(s: &PaintStack) -> bool {
    matches!(&s.layers[..], [l] if l.visible && l.opacity == 1.0 && l.mask.is_none())
}

/// A sheet that some mark shows already with this very text in the same looks, sharp enough for capitals of `cap` px.
fn shared(entry: &Arc<SurfaceEntry>, new: &TextRecipe, cap: f64, l: &Letters) -> Option<Text> {
    let marks = entry.marks.as_ref()?;
    marks.values().find_map(|m| {
        let t = entry.textures.iter().find(|t| t.id == m.texture)?;
        let (_, r) = lettering(entry, t)?;
        (r.color == new.color && r.hard == new.hard && r.text == new.text && r.font == new.font && drawn_at(&r, l).0 >= cap / 2.0).then(|| t.id.clone())
    })
}

/// The list with lettering for a mark, and the texture that has it: one that is there, or a new one. `new`: its text and looks.
fn lettered(entry: &Arc<SurfaceEntry>, c: &Companion, new: &TextRecipe, depth: Depth, l: &Letters, h: f64, px_per_ft: f64) -> Result<(Arc<SurfaceEntry>, Text), SohError> {
    let (size, rect, cap) = sheet_for(l, h, px_per_ft)?;
    if let Some(id) = shared(entry, new, cap, l) {
        return Ok((entry.clone(), id));
    }
    let layer = text_layer("layer-1".into(), TextRecipe { rect, ..new.clone() });
    let stack = PaintStack { size, layers: vec![layer.clone()], committed: None, planned_bytes: None, as_read: None, extra: None };
    check_recipe(entry, &stack, &layer, "the lettering")?;
    let (next, id) = new_sheet(entry, NewSheet { name: new.text.clone(), size, repeats: false, depth, layers: vec![layer] })?;
    // The textures that this version can't read keep their ids.
    let free = next_texture_id(entry, c.unused.as_ref().and_then(|u| u.surface.as_deref()));
    if free == id {
        return Ok((next, id));
    }
    let textures = next.textures.iter().map(|t| SurfaceTexture { id: if t.id == id { free.clone() } else { t.id.clone() }, ..t.clone() }).collect();
    Ok((Arc::new(SurfaceEntry { textures: Arc::new(textures), ..(*next).clone() }), free))
}

/// Whether a picture is one flat shape on nothing, so that paint can color it.
fn is_shape(img: &Image) -> bool {
    let px = || img.data.as_chunks::<4>().0.iter();
    let Some(solid) = px().find(|p| p[3] != 0) else { return false };
    px().any(|p| p[3] == 0) && px().all(|p| p[3] == 0 || p == solid)
}

/// Refuses a color for a picture that has its own.
fn check_color(d: &Arc<Design>, entry: &Arc<SurfaceEntry>, t: &SurfaceTexture, sources: Option<&SurfaceSources>) -> Result<(), SohError> {
    if lettering(entry, t).is_some() {
        return Ok(());
    }
    let none = SurfaceSources::new();
    let p = picture_of(t, &d.head.header.slots, sources.unwrap_or(&none), entry, d)?;
    if p.is_some_and(|p| is_shape(&p.img)) { Ok(()) } else { Err(SohError::new(format!("{} has colors of its own, and only a picture of one color on a clear ground can take another. Leave the color out", t.name))) }
}

// ------------------------------------------------------------------ a mark's faces

/// The faces of a mark at a place that fits, with the UVs of its own picture.
fn faces_at(p: &Place<'_>, art: &Art, attr: &[u8]) -> Result<Arc<Mesh>, SohError> {
    let (f, rect) = (&p.judged.frame, art.within(&p.rect));
    if p.judged.surface.is_empty() {
        return quad(f, &rect, p.judged.lift, &|q| art.uv(q), attr);
    }
    let pieces: Vec<Piece> = p.judged.surface.iter().map(|s| Piece { poly: in_rect(&s.poly, &rect), ..s.clone() }).filter(|s| s.poly.len() > 2).collect();
    let face = clusters(&pieces, |i| p.near[pieces[i].of].n);
    let bits: Vec<Bit> = pieces
        .iter()
        .zip(face)
        .map(|(s, face)| {
            let t = &p.near[s.of];
            let (stored, tri) = (t.mesh.nrm.view(), t.p.map(|p| *p));
            let normals: [Vec3; 3] = std::array::from_fn(|k| *stored.at(t.tri * 3 + k as u32));
            let corner = |q: &Vec3| {
                // Lit as the hull under it is.
                let pos = f.from(q);
                let [a, b] = field_weights(&tri, &pos);
                let normal = add_scaled(&add_scaled(&scale(&normals[0], a), &normals[1], b), &normals[2], 1.0 - a - b);
                Corner { pos, uv: art.uv([q[0], q[1]]), normal, extra: vec![0] }
            };
            // Stored clockwise as seen from outside.
            Bit { corners: s.poly.iter().rev().map(corner).collect(), n: t.n, attr: attr.to_vec(), face }
        })
        .collect();
    lifted(&bits, p.judged.lift)
}

/// Which face each piece is of: pieces that touch and lie in one plane are one.
fn clusters(pieces: &[Piece], n: impl Fn(usize) -> Vec3) -> Vec<u64> {
    let mut of: Vec<usize> = (0..pieces.len()).collect();
    fn root(of: &mut [usize], mut i: usize) -> usize {
        while of[i] != i {
            of[i] = of[of[i]];
            i = of[i];
        }
        i
    }
    for i in 0..pieces.len() {
        for j in 0..i {
            let (a, b) = (root(&mut of, i), root(&mut of, j));
            if a != b && dot(&n(i), &n(j)) > 1.0 - 1e-9 && touch(&pieces[i].poly, &pieces[j].poly, 1e-4) {
                of[a.max(b)] = a.min(b);
            }
        }
    }
    (0..pieces.len()).map(|i| root(&mut of, i) as u64).collect()
}

/// A Decal part of these faces, under a free number, in the group of the part it lies on.
pub(super) fn decal_part(d: &Arc<Design>, faces: Arc<Mesh>, host: PartId) -> Result<Arc<Part>, SohError> {
    let p = new_part(d, &TypeOrName::Type(f64::from(DECAL)), &PartGeometry::Faces { faces }, None, &NewPartOptions::default())?;
    let group = d.parts.held(host).and_then(|h| h.header.group.clone());
    Ok(Arc::new(p.with_header(PartHeader { group, ..p.header.clone() })))
}

/// A design an edit made already, as a step.
pub(super) struct Put {
    pub design: Arc<Design>,
    pub told: ChangeEvent,
}

impl Op for Put {
    fn label(&self) -> String {
        "Mark".to_owned()
    }
    fn run<'a>(&'a self, _: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        Ok(Made::new(self.design.clone(), self.told.clone()))
    }
}

/// New Decal parts, one after another, each marked to follow the hull. Their numbers.
pub(super) fn put_decals(s: &mut Steps, all: Vec<(Arc<Mesh>, PartId)>) -> Result<Vec<PartId>, SohError> {
    let mut d = s.state().design().clone();
    let mut ids = vec![];
    for (faces, host) in all {
        let p = decal_part(&d, faces, host)?;
        ids.push(p.id);
        d = add_part(&d, &p)?.0;
    }
    s.run(Arc::new(Put { design: d, told: ChangeEvent::parts(ids.clone(), vec![], vec![]) }))?;
    let entry = s.entry()?;
    let mut over = entry.overlays.as_deref().cloned().unwrap_or_default();
    ids.iter().for_each(|id| _ = over.insert(*id, OverlayMode::Follow));
    s.set_entry(&Arc::new(SurfaceEntry { overlays: Some(Arc::new(over)), ..(*entry).clone() }));
    Ok(ids)
}

/// Texture `id` on all the faces of parts `ids`, with a slot when it has none.
pub(super) fn show(s: &mut Steps, ids: &[PartId], id: &Text, how: ApplyTextureOptionsProjection, sources: Option<&SurfaceSources>) -> Result<(), SohError> {
    let all = ids.iter().map(|part| UvSelection { part: *part, faces: FacesOrAll::All, state: None, include: Some(UvSelectionInclude::All), fault: None }).collect();
    s.run(Arc::new(ApplyTexture::new(all, ApplySource::Id(id.clone()), ApplyTextureOptions { projection: Some(how), sources: sources.cloned(), ..ApplyTextureOptions::default() })?))
}

/// Refuses to write a first mark where the file holds something else under that name.
fn check_kept(c: &Companion) -> Result<(), SohError> {
    if unread_whole(c, "marks").is_some() {
        return Err(SohError::new("the ship's file holds marks that this version of Drydock can't read, and new ones would take their place. Open it in a newer Drydock"));
    }
    Ok(())
}

// ------------------------------------------------------------------ addMark

/// addMark(mark): lettering or a picture on the hull, as a Decal part in the group of the part under it; with `mirror` a second one across
/// the plane, which reads right there. Both are held against the rule, and neither is made when one doesn't fit.
#[derive(Clone)]
pub struct AddMark {
    pub mark: MarkSpec,
    /// For a picture on no face yet, and for the repack when no slot is free.
    pub sources: Option<SurfaceSources>,
}

impl Op for AddMark {
    fn label(&self) -> String {
        "Add mark".to_owned()
    }

    fn sources(&self) -> Option<&SurfaceSources> {
        self.sources.as_ref()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        self.made(before).map_err(|e| said(ADD, e))
    }
}

/// A refusal with what couldn't be done in front and the last word after it.
pub(super) fn said(what: &str, e: SohError) -> SohError {
    let e = if e.message.starts_with(what) { e } else { in_front(what, e) };
    if e.message.contains(SAME) {
        return e;
    }
    let message = format!("{}. {SAME}", e.message.trim_end_matches('.'));
    SohError { message, ..e }
}

impl AddMark {
    fn made<'a>(&self, before: &State) -> Result<Made<'a>, SohError> {
        let (d, c, m, sources) = (before.design(), before.companion(), &self.mark, self.sources.as_ref());
        check_kept(c)?;
        let mut s = Steps::begin(before);
        let entry = s.entry()?;
        let form = form_of(d, &entry, &m.what, sources)?;
        let one = placed(d, c, m, &form, vec![], "")?;
        let mut sides = vec![one];
        let mut alone = false;
        if let Some(plane) = m.mirror {
            let far = mirrored(m, plane);
            // On the plane itself the other one would be this one again.
            alone = length(&sub(&far.at, &m.at)) < 1e-3;
            if !alone {
                let twin = placed(d, c, &far, &form, vec![], "on the other side ")?;
                if overlap(&sides[0], &twin) {
                    return Err(SohError::new("it reaches over its mirror plane, so the two would lie over each other. Move it away from the plane, or leave the mirror out"));
                }
                sides.push(twin);
            }
        }
        let (entry, texture) = match &m.what {
            MarkWhat::Text { text, font } => {
                let Form::Text(l) = &form else { return Err(SohError::arg("lettering without letters")) };
                lettered(&entry, c, &new_text(text, font), Depth::One, l, m.height_ft, density(d, c, sides[0].host, &sides[0].rect)?)?
            }
            MarkWhat::Texture(id) => {
                if m.color.is_some() {
                    check_color(d, &entry, picture_named(&entry, id)?, sources)?;
                }
                (entry, id.clone())
            }
        };
        let t = entry.textures.iter().find(|t| t.id == texture).ok_or_else(|| SohError::arg("a mark's texture that isn't there"))?;
        let art = art_of(d, &entry, t, m.height_ft, sources)?;
        let attr = decal_attr(m.color.or(matches!(m.what, MarkWhat::Text { .. }).then_some([255; 3])));
        let faces = sides.iter().map(|p| Ok((faces_at(p, &art, &attr)?, p.host))).collect::<Result<Vec<_>, SohError>>()?;
        s.set_entry(&entry);
        let ids = put_decals(&mut s, faces)?;
        show(&mut s, &ids, &texture, ApplyTextureOptionsProjection::Keep, sources)?;
        let mut entry = (*s.entry()?).clone();
        for id in &ids {
            entry = with_mark(&entry, *id, Some(MarkEntry { texture: texture.clone(), cap_ft: m.height_ft, over_bends: m.over_bends, twin: None }));
        }
        if let [a, b] = ids[..] {
            let first = MarkEntry { texture, cap_ft: m.height_ft, over_bends: m.over_bends, twin: Some(b) };
            entry = with_mark(&entry, a, Some(first));
        }
        s.set_entry(&Arc::new(entry));
        let named = ids.iter().map(|i| format!("part {i}")).collect::<Vec<_>>().join(" and ");
        s.note(format!("The mark is {named}."));
        if alone {
            s.note("It stands on the mirror plane, so it has no mirror copy.");
        }
        sides.iter().filter(|p| p.judged.stretch > 1.005).for_each(|p| s.note(format!("Laid over the bend it is stretched by {}% at most.", ((p.judged.stretch - 1.0) * 100.0).round())));
        Ok(s.finish())
    }
}

/// A place that fits, or the refusal.
fn placed<'d>(d: &'d Arc<Design>, c: &'d Arc<Companion>, m: &MarkSpec, form: &Form, skip: Vec<PartId>, side: &str) -> Result<Place<'d>, SohError> {
    let p = place(d, c, m, form, skip)?.ok_or_else(|| SohError::new(format!("{side}{NO_HULL}")))?;
    if p.judged.why.is_some() { Err(SohError::new(why_not(&p, m, form, side))) } else { Ok(p) }
}

// ------------------------------------------------------------------ setMark

#[derive(Clone, Default, Debug)]
pub struct MarkPatch {
    pub text: Option<Text>,
    pub font: Option<FontName>,
    pub color: Option<[u8; 3]>,
    pub height_ft: Option<f64>,
}

fn read_patch(v: &Value) -> Result<MarkPatch, String> {
    const FORM: &str = "a change is { text?, font?, color?, heightFt? }";
    let m = only(v, &["text", "font", "color", "heightFt", "sources"], FORM)?;
    let given = |k: &str| field(m, k).filter(|v| **v != Value::Null);
    let p = MarkPatch {
        text: given("text").map(|v| read_line_of_text(Some(v))).transpose()?,
        font: given("font").map(|v| read_font(Some(v))).transpose()?,
        color: given("color").map(|v| rgb(Some(v)).ok_or("its color is [r, g, b], whole numbers from 0 to 255")).transpose()?,
        height_ft: given("heightFt").map(|v| read_mark_height(Some(v))).transpose()?,
    };
    if p.text.is_none() && p.font.is_none() && p.color.is_none() && p.height_ft.is_none() { Err(format!("{FORM}, and this one says nothing")) } else { Ok(p) }
}

/// setMark(part, patch): a mark's text, font, color or height, where it is now; its twin changes with it. New text keeps the capitals'
/// height and the line it stands on.
#[derive(Clone)]
pub struct SetMark {
    pub part: PartId,
    pub patch: MarkPatch,
    /// For the repack when new text finds no slot free.
    pub sources: Option<SurfaceSources>,
}

impl Op for SetMark {
    fn label(&self) -> String {
        "Change mark".to_owned()
    }

    fn sources(&self) -> Option<&SurfaceSources> {
        self.sources.as_ref()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        self.made(before).map_err(|e| said(SET, e))
    }
}

/// Where a mark lies by its own faces.
struct Lies {
    /// The middle of its capitals, off the hull as the mark is.
    at: Vec3,
    n: Vec3,
    up: Vec3,
    /// The height of its capitals, or of the picture.
    height_ft: f64,
    /// Its faces lie in one plane and show the picture without a slant.
    flat: bool,
    /// It reads backward, as a copy does that was mirrored as it was.
    backward: bool,
}

/// The mark's place read back: the plane and the two axes that fit its corners' places to their UVs best. None when its UVs don't span an
/// area. `cap`: its capitals' height in px of the picture.
fn lies(d: &Design, t: &SurfaceTexture, m: &Mesh, art: &Art, cap: f64) -> Result<Option<Lies>, SohError> {
    // From the slot's image to the texture's own picture.
    let piece = match t.place.as_ref().and_then(|p| Some((p.rect?, d.head.header.slots.get(usize::from(p.slot))?.image.as_ref()?))) {
        Some((r, image)) => {
            let [sw, sh] = png_size(&image.png.bytes)?;
            Some((r.map(f64::from), sw, sh))
        }
        None => None,
    };
    let px = |uv: Vec2| {
        let [u, v] = match &piece {
            Some(([x, y, w, h], sw, sh)) => [(uv[0] * sw - x) / w, ((1.0 - uv[1]) * sh - y) / h],
            None => [uv[0], 1.0 - uv[1]],
        };
        [u * art.size[0], v * art.size[1]]
    };
    let pos = m.shape.pos.view();
    let all: Vec<(Vec2, Vec3)> = (0..m.corners_len() as u32).map(|k| (px(m.uv.at(k)), *pos.at(k))).collect();
    let n = all.len() as f64;
    if all.len() < 3 {
        return Ok(None);
    }
    let q0 = [0, 1].map(|k| all.iter().map(|x| x.0[k]).sum::<f64>() / n);
    let p0: Vec3 = std::array::from_fn(|k| all.iter().map(|x| x.1[k]).sum::<f64>() / n);
    let (mut xx, mut xy, mut yy, mut xp, mut yp) = (0.0, 0.0, 0.0, [0.0; 3], [0.0; 3]);
    for (q, p) in &all {
        let (x, y, w) = (q[0] - q0[0], q[1] - q0[1], sub(p, &p0));
        (xx, xy, yy) = (xx + x * x, xy + x * y, yy + y * y);
        (xp, yp) = (add_scaled(&xp, &w, x), add_scaled(&yp, &w, y));
    }
    let det = xx * yy - xy * xy;
    if !(det > 1e-9 * xx * yy) {
        return Ok(None);
    }
    // Feet a px across and down.
    let across = scale(&add_scaled(&scale(&xp, yy), &yp, -xy), 1.0 / det);
    let down = scale(&add_scaled(&scale(&yp, xx), &xp, -xy), 1.0 / det);
    let off = all.iter().fold(0.0, |a: f64, (q, p)| {
        let on = add_scaled(&add_scaled(&p0, &across, q[0] - q0[0]), &down, q[1] - q0[1]);
        a.max(length(&sub(p, &on)))
    });
    let (Some(r), Some(up)) = (unit(&across), unit(&scale(&down, -1.0))) else { return Ok(None) };
    let Some(mut way) = unit(&cross(&r, &up)) else { return Ok(None) };
    let out = pos.tris().fold([0.0; 3], |s, [a, b, c]| add_scaled(&s, &cross(&sub(c, a), &sub(b, a)), 1.0));
    let backward = dot(&way, &out) < 0.0;
    if backward {
        way = scale(&way, -1.0);
    }
    let (w, h) = (length(&across), length(&down));
    let even = dot(&r, &up).abs() < 0.02 && (w / h - 1.0).abs() < 0.03;
    let mut at = add_scaled(&add_scaled(&p0, &across, art.middle[0] - q0[0]), &down, art.middle[1] - q0[1]);
    if off > FLAT_FT {
        // Laid over a bend, the plane passes through the middle of it all, away from the hull: the place is on its own faces, straight out.
        let met = pos.tris().filter_map(|t| {
            let t = t.map(|p| *p);
            let n = cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]));
            let s = dot(&sub(&t[0], &at), &n) / dot(&way, &n);
            let q = add_scaled(&at, &way, s);
            (s.is_finite() && length(&sub(&q, &closest_on_tri(&q, &t))) < 1e-4).then_some((s, q))
        });
        at = met.min_by(|a, b| a.0.abs().total_cmp(&b.0.abs())).map_or(at, |x| x.1);
    }
    Ok(Some(Lies { at, n: way, up, height_ft: cap * h, flat: off <= FLAT_FT && even, backward }))
}

impl SetMark {
    fn made<'a>(&self, before: &State) -> Result<Made<'a>, SohError> {
        let (d, c, p, sources) = (before.design(), before.companion(), &self.patch, self.sources.as_ref());
        let none = || SohError::new(format!("part {} is no mark. Only what Add Mark made can be changed so; place a new one instead", self.part));
        let mark = mark_of(c, self.part).ok_or_else(none)?;
        let mut s = Steps::begin(before);
        let entry = s.entry()?;
        let gone = || SohError::new("the texture it showed is no longer in the list, so it is an ordinary decal now. Place a new mark");
        let t = entry.textures.iter().find(|t| t.id == mark.texture).ok_or_else(gone)?.clone();
        let ids: Vec<PartId> = std::iter::once(self.part).chain(mark.twin.filter(|w| mark_of(c, *w).is_some() && d.parts.held(*w).is_some())).collect();
        if p.color.is_some() {
            check_color(d, &entry, &t, sources)?;
        }
        if p.text.is_none() && p.font.is_none() && p.height_ft.is_none() {
            let Some(color) = p.color else { return Err(SohError::arg("a change that changes nothing")) };
            let patch = AttrPatch { paint: Some(Some(paint_of(color))), ..AttrPatch::default() };
            let parts = ids.iter().map(|id| {
                let (part, m) = own_faces(d, *id)?;
                Ok(with_faces(part, patch_faces(m, &(0..m.faces()).collect::<Vec<_>>(), &patch)?))
            });
            let parts = parts.collect::<Result<Vec<_>, SohError>>()?;
            s.run(Arc::new(Put { design: replace_parts(d, &parts), told: ChangeEvent::parts(vec![], vec![], ids) }))?;
            return Ok(s.finish());
        }

        // ---- what it shows from now on
        let had = lettering(&entry, &t);
        // A mark laid by its letters whose sheet has more on it by now is a picture and shown whole, but its height is still its capitals':
        // so much of the picture's.
        let part = match text_of(&entry, &t).filter(|_| had.is_none()) {
            Some((s, r)) => font_named(&r.font).and_then(|f| letters_of(&r.text, &f)).ok().map(|l| drawn_at(&r, &l).0 / f64::from(s.size[1])),
            None => None,
        };
        let what = match (&had, &p.text, &p.font) {
            (Some((_, r)), text, font) => MarkWhat::Text { text: text.clone().unwrap_or_else(|| r.text.clone()), font: font.clone().unwrap_or_else(|| r.font.clone()) },
            (None, None, None) => MarkWhat::Texture(t.id.clone()),
            _ if text_of(&entry, &t).is_some() => return Err(SohError::new(format!("{} has more on it than this text. Change the text in its layers instead", t.name))),
            _ => return Err(SohError::new(format!("it shows the picture {}, which has no text to change. Place a new mark with the text", t.name))),
        };
        let form = form_of(d, &entry, &what, sources)?;
        // ---- where each of the two is now
        let now = art_of(d, &entry, &t, 1.0, sources)?;
        let mut sides = vec![];
        for (k, id) in ids.iter().enumerate() {
            let side = if k == 0 { "" } else { "on the other side " };
            let (_, m) = own_faces(d, *id)?;
            let bent = || SohError::new(format!("{side}its faces no longer lie as one flat mark, as it was bent, cut or slanted. Its color can still be changed; to change more, delete it and place it again"));
            if slot_of_face((m, 0)).ok().map(u16::from) != t.place.as_ref().map(|p| p.slot) {
                return Err(SohError::new(format!("{side}its faces show another texture than {}. Put that on them again, or place a new mark", t.name)));
            }
            let l = lies(d, &t, m, &now, now.px_per_ft)?.filter(|l| l.flat || mark.over_bends).ok_or_else(bent)?;
            // The record's height is the one that was asked for; what the faces say is it but for whole pixels, unless they were scaled.
            let kept = mark_of(c, *id).map_or(l.height_ft, |e| e.cap_ft);
            let about = |h: f64| (h / kept - 1.0).abs() < 0.08;
            let part = part.filter(|k| !about(l.height_ft) && about(l.height_ft * k)).unwrap_or(1.0);
            let height = p.height_ft.unwrap_or(if about(l.height_ft * part) { kept } else { l.height_ft });
            let tall = height / part;
            // It stays as far off the hull as it was.
            let [lo, hi] = DECAL_OFFSET_RANGE_FT;
            let off = Ship::new(d, c, ids.clone())?.foot(&l.at, Some(&l.n)).map(|(t, q)| dot(&sub(&l.at, &q), &t.n).clamp(lo, hi));
            let spec = MarkSpec { what: what.clone(), at: l.at, normal: Some(l.n), up: Some(l.up), height_ft: tall, color: None, mirror: None, offset_ft: off, over_bends: mark.over_bends };
            sides.push((placed(d, c, &spec, &form, ids.clone(), side)?, height, tall, l.backward));
        }
        // ---- its picture
        let (first, height) = (&sides[0].0, sides[0].1);
        let texture = match (&what, &form, &had) {
            (MarkWhat::Text { text, font }, Form::Text(l), Some((_, r))) if *text != r.text || *font != r.font => {
                // In the color and with the edges that its layer has by now.
                let new = TextRecipe { text: text.clone(), font: font.clone(), ..r.clone() };
                self.relettered(&mut s, &ids, &t, (&new, l), height, density(d, c, first.host, &first.rect)?)?
            }
            _ => t.id.clone(),
        };
        // ---- its faces
        let entry = s.entry()?;
        let shown = entry.textures.iter().find(|x| x.id == texture).ok_or_else(|| SohError::arg("a mark's texture that isn't there"))?;
        let mut parts = vec![];
        for (id, (place, _, tall, _)) in ids.iter().zip(&sides) {
            let (part, m) = own_faces(d, *id)?;
            let paint = decode_face_attr(m.attr(0))?;
            let attr = crate::format::geometry::encode_face_attr(&crate::format::geometry::FaceAttr { tex_index: None, paint: p.color.map(paint_of).or(paint.paint), ..paint });
            parts.push(with_faces(part, faces_at(place, &art_of(d, &entry, shown, *tall, sources)?, &attr)?));
        }
        let design = replace_parts(s.state().design(), &parts);
        s.run(Arc::new(Put { design, told: ChangeEvent::parts(vec![], vec![], ids.clone()) }))?;
        show(&mut s, &ids, &texture, ApplyTextureOptionsProjection::Keep, sources)?;
        let mut entry = (*s.entry()?).clone();
        for (id, (_, height, _, _)) in ids.iter().zip(&sides) {
            let was = entry.marks.as_ref().and_then(|m| m.get(id)).cloned().ok_or_else(none)?;
            entry = with_mark(&entry, *id, Some(MarkEntry { texture: texture.clone(), cap_ft: *height, ..was }));
        }
        s.set_entry(&Arc::new(entry));
        if sides.iter().any(|x| x.3) {
            s.note("It read backward, as a mirrored copy does, and reads right now.");
        }
        Ok(s.finish())
    }

    /// New text for a mark: its own sheet lettered anew, or, where other faces show that too, a sheet of its own.
    fn relettered(&self, s: &mut Steps, ids: &[PartId], t: &SurfaceTexture, (new, l): (&TextRecipe, &Letters), h: f64, px_per_ft: f64) -> Result<Text, SohError> {
        let (d, entry) = (s.state().design().clone(), s.entry()?);
        let TextureSource::Stack(stack) = &t.source else { return Err(SohError::arg("lettering without layers")) };
        if !shown_by_others(&d, &entry, t, ids)? {
            let (size, rect, _) = sheet_for(l, h, px_per_ft)?;
            let was = stack_of(&entry, t).ok_or_else(|| SohError::arg("lettering without layers"))?;
            let layer = text_layer(was.layers[0].id.clone(), TextRecipe { rect, ..new.clone() });
            let stacked = PaintStack { size, layers: vec![layer.clone()], ..(*was).clone() };
            check_recipe(&entry, &stacked, &layer, "the lettering")?;
            let next = with_stack(&entry, stack, &Arc::new(stacked), None);
            // A name the user gave it stays.
            let old = text_of(&entry, t).map(|x| x.1.text);
            let textures = next.textures.iter().map(|x| if x.id == t.id && Some(&x.name) == old.as_ref() { SurfaceTexture { name: new.text.clone(), ..x.clone() } } else { x.clone() }).collect();
            s.set_entry(&Arc::new(SurfaceEntry { textures: Arc::new(textures), ..(*next).clone() }));
            let done = if t.place.is_some() { s.run(Arc::new(CommitTexture { texture: t.id.clone(), o: CommitTextureO::default() })) } else { Ok(()) };
            match done {
                Ok(()) => return Ok(t.id.clone()),
                // A shared sheet with no room for the new size: it keeps the old text, and this gets a sheet of its own.
                Err(_) if t.place.as_ref().is_some_and(|p| p.rect.is_some()) => s.set_entry(&entry),
                Err(e) => return Err(e),
            }
        }
        let (next, id) = lettered(&entry, s.state().companion(), new, t.depth, l, h, px_per_ft)?;
        s.set_entry(&next);
        Ok(id)
    }
}

/// Whether another mark, or any other face, shows texture `t`.
fn shown_by_others(d: &Arc<Design>, entry: &SurfaceEntry, t: &SurfaceTexture, ids: &[PartId]) -> Result<bool, SohError> {
    if entry.marks.iter().flat_map(|m| m.iter()).any(|(id, m)| m.texture == t.id && !ids.contains(id)) {
        return Ok(true);
    }
    let Some(p) = &t.place else { return Ok(false) };
    let all = faces_by_slot(d, SET)?;
    let on = all.get(usize::from(p.slot)).map_or(&[][..], |l| l);
    let size = match (&p.rect, d.head.header.slots.get(usize::from(p.slot)).and_then(|s| s.image.as_ref())) {
        (Some(_), Some(i)) => png_size(&i.png.bytes)?,
        _ => [1.0; 2],
    };
    Ok(on.iter().any(|f| !ids.contains(&f.part) && p.rect.is_none_or(|r| on_piece(f, &r.map(f64::from), size[0], size[1]))))
}

/// A mark's part and its faces.
fn own_faces(d: &Design, id: PartId) -> Result<(&Arc<Part>, &Arc<Mesh>), SohError> {
    let p = d.parts.held(id).ok_or_else(|| SohError::new(format!("there is no part {id}")))?;
    match &p.body {
        PartBody::List { mesh, .. } if mesh.faces() > 0 => Ok((p, mesh)),
        _ => Err(SohError::new(format!("part {id} has no faces of a mark"))),
    }
}

fn with_faces(p: &Arc<Part>, mesh: Arc<Mesh>) -> Arc<Part> {
    let PartBody::List { suffix, .. } = &p.body else { return p.clone() };
    Arc::new(p.with_body(PartBody::List { mesh, suffix: suffix.clone() }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::companion::TexturePlace;
    use crate::format::build::box_faces;
    use crate::model::testing::{design, plain};
    use crate::vec3::add;

    const LETTERS: Letters = Letters { wide: 4.0, top: 1.0, foot: 0.25 };

    fn hull() -> Arc<Design> {
        design(vec![Arc::new(plain(1, crate::format::part_types::HULL, 0x11, PartBody::List { mesh: box_faces(&[-10.0, -10.0, -1.0], &[10.0, 10.0, 0.0]), suffix: Arc::default() }))])
    }
    fn spec(at: Vec3, height_ft: f64) -> MarkSpec {
        MarkSpec { what: MarkWhat::Texture("tex-3".into()), at, normal: None, up: None, height_ft, color: None, mirror: None, offset_ft: None, over_bends: false }
    }
    fn texture() -> SurfaceTexture {
        SurfaceTexture {
            id: "tex-3".into(), name: "Name".into(), source: TextureSource::Slot(3), depth: Depth::One, dither: false, repeats: false, place: Some(TexturePlace { slot: 3, rect: None }),
            crop: None, source_hash: None, pictures: None, from: None, trim: None, game: None, no_source: false, extra: None,
        }
    }

    /// The sheet of a text: the box holds the letters with its margin, and its recipe's place is where the mark's is.
    #[test]
    fn a_sheet_has_its_letters_where_the_mark_has_its_place() {
        let (size, rect, cap) = sheet_for(&LETTERS, 1.0, 64.0).unwrap();
        assert_eq!((size, rect, cap), ([271, 95], [7, 7, 257, 81], 64.0));
        let r = TextRecipe { text: "NCC".into(), font: FontName::Sans, color: LayerColor::Rgba([255; 4]), rect, align: Align::Center, hard: true };
        let (drawn, middle) = drawn_at(&r, &LETTERS);
        assert!((drawn - 64.25).abs() < 1e-9 && (middle[0] - 135.5).abs() < 1e-9 && (middle[1] - 39.5).abs() < 0.5);
        assert!(sheet_for(&Letters { wide: 900.0, ..LETTERS }, 1.0, 64.0).is_err());
    }

    /// A mark is found again where its faces are, after a move and a turn, and a copy that was mirrored is known by its UVs.
    #[test]
    fn a_marks_place_is_read_back_from_its_faces() {
        let (d, c, form) = (hull(), Arc::default(), Form::Text(LETTERS));
        let p = place(&d, &c, &spec([1.0, 2.0, 0.0], 1.0), &form, vec![]).unwrap().unwrap();
        assert!(p.judged.why.is_none());
        let art = Art { size: [271.0, 95.0], middle: [135.5, 39.5], px_per_ft: 64.0 };
        let m = faces_at(&p, &art, &decal_attr(None)).unwrap();
        assert_eq!((m.faces(), m.kind(0)), (1, 2));
        let l = lies(&d, &texture(), &m, &art, 64.0).unwrap().unwrap();
        assert!(l.flat && !l.backward && (l.height_ft - 1.0).abs() < 1e-5);
        assert!(length(&sub(&l.at, &[1.0, 2.0, 0.03])) < 1e-4 && length(&sub(&l.n, &[0.0, 0.0, 1.0])) < 1e-6 && length(&sub(&l.up, &[0.0, 1.0, 0.0])) < 1e-6);
        // The hull moved, and turned a quarter about x.
        let moved = |f: &dyn Fn(&Vec3) -> Vec3, turn: bool| {
            let mut b = crate::mesh::MeshBuilder::new(2, 1);
            for k in if turn { [0u32, 2, 1, 3, 5, 4] } else { [0, 1, 2, 3, 4, 5] } {
                b.corner(f(m.shape.pos.view().at(k)), [0.0; 3], m.uv.at(k), &[0]);
            }
            b.face(2, &[0], &[], None);
            lies(&d, &texture(), &b.finish(None), &art, 64.0).unwrap().unwrap()
        };
        let l = moved(&|p| add(&[p[0], -p[2], p[1]], &[5.0, 0.0, 0.0]), false);
        assert!(l.flat && !l.backward && length(&sub(&l.at, &[6.0, -0.03, 2.0])) < 1e-4 && length(&sub(&l.up, &[0.0, 0.0, 1.0])) < 1e-6);
        let l = moved(&|p| [-p[0], p[1], p[2]], true);
        assert!(l.flat && l.backward && length(&sub(&l.n, &[0.0, 0.0, 1.0])) < 1e-6);
        // One corner bent up.
        assert!(!moved(&|p| if p[0] > 2.0 && p[1] > 2.0 { [p[0], p[1], p[2] + 0.1] } else { *p }, false).flat);
    }

    /// The hull, and a list with textures of its own.
    fn state(entry: SurfaceEntry) -> State {
        State::new(hull(), Arc::new(Companion { surface: Some(Arc::new(entry)), ..Companion::default() }))
    }
    fn done(op: impl Op + 'static, on: &State) -> Result<State, SohError> {
        Ok(crate::model::edit::run(&crate::model::edit::Edit::internal(Arc::new(op)), on, &mut Cx::default())?.state)
    }

    /// A picture whose file alone is known goes on as a mark and as a decal when the host has read it, and is refused when nobody has.
    #[test]
    fn a_picture_on_no_face_yet_is_placed_from_what_the_host_read() {
        let t = SurfaceTexture { source: TextureSource::File { file: "textures/logo.png".into(), original: None }, depth: Depth::Eight, place: None, ..texture() };
        let before = state(SurfaceEntry { textures: Arc::new(vec![t]), ..SurfaceEntry::default() });
        let mut img = Image::new(32.0, 16.0, None).unwrap();
        img.data.iter_mut().for_each(|x| *x = 255);
        let png = img.to_png(&crate::texture::image::PngOptions::default()).unwrap();
        let sources: SurfaceSources = [("tex-3".to_owned(), png.clone())].into_iter().collect();
        let mark = spec([0.0; 3], 1.0);
        assert!(done(AddMark { mark: mark.clone(), sources: None }, &before).is_err_and(|e| e.message.contains("can't be read")));
        // Its first bytes tell a question its size.
        let head: SurfaceSources = [("tex-3".to_owned(), png[..64].to_vec())].into_iter().collect();
        let spot = mark_spot(before.design(), before.companion(), &mark, Some(&head)).unwrap();
        assert!(spot.why.is_none() && (length(&sub(&spot.corners[1], &spot.corners[0])) - 2.0).abs() < 1e-9);
        let placed = |s: &State| s.companion().surface.as_ref().unwrap().textures[0].place.is_some();
        let after = done(AddMark { mark, sources: Some(sources.clone()) }, &before).unwrap_or_else(|e| panic!("{}", e.message));
        assert!(placed(&after) && after.companion().surface.as_ref().unwrap().marks.is_some());
        let at = super::super::decal_edits::DecalWhere::At { at: [0.0; 3], normal: [0.0, 0.0, 1.0], up: None, size_ft: [2.0, 1.0] };
        let decal = |sources| super::super::decal_edits::PlaceDecal { texture: "tex-3".into(), at: at.clone(), proud_ft: 0.03, sources };
        assert!(done(decal(None), &before).is_err());
        assert!(placed(&done(decal(Some(sources)), &before).unwrap_or_else(|e| panic!("{}", e.message))));
    }

    /// The host gives a native test no files.
    fn sans() {
        crate::texture::font::give_font(&crate::texture::font::FontChoice::Sans, std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../assets/fonts/Inter.ttf")).unwrap().into());
    }

    /// A sheet with more on it than its text is a picture and shown whole; lettering alone is laid by its letters.
    #[test]
    fn a_picture_with_a_text_layer_is_shown_whole() {
        sans();
        let words = text_layer("layer-2".into(), TextRecipe { rect: [100, 60, 300, 100], ..new_text(&"NCC".into(), &FontName::Sans) });
        let under = PaintLayer { id: "layer-1".into(), kind: LayerKind::Fill, recipe: None, fill: Some(crate::companion::LayerFill::Color(LayerColor::Rgba([9, 9, 9, 255]))), ..words.clone() };
        let entry = |layers| {
            let s = PaintStack { size: [512, 256], layers, committed: None, planned_bytes: None, as_read: None, extra: None };
            let t = SurfaceTexture { source: TextureSource::Stack("stack-1".into()), place: None, ..texture() };
            let e = SurfaceEntry { textures: Arc::new(vec![t.clone()]), ..SurfaceEntry::default() };
            (Arc::new(SurfaceEntry { stacks: Some(Arc::new([("stack-1".into(), Arc::new(s))].into_iter().collect())), ..e }), t)
        };
        let what = MarkWhat::Texture("tex-3".into());
        let (e, t) = entry(vec![under, words.clone()]);
        assert!(matches!(form_of(&hull(), &e, &what, None).unwrap(), Form::Picture(a) if a == 2.0));
        let art = art_of(&hull(), &e, &t, 1.0, None).unwrap();
        assert_eq!((art.middle, art.px_per_ft), ([256.0, 128.0], 256.0));
        let (e, t) = entry(vec![words]);
        assert!(matches!(form_of(&hull(), &e, &what, None).unwrap(), Form::Text(_)));
        assert!(art_of(&hull(), &e, &t, 1.0, None).unwrap().px_per_ft < 101.0);
    }

    /// A texture that this version can't read keeps its id: the new sheet takes the next.
    #[test]
    fn a_marks_sheet_leaves_the_id_of_a_texture_kept_unread() {
        sans();
        let mut kept = Map::new();
        kept.insert("id".to_owned(), Value::Str("tex-1".to_owned()));
        let c = Companion { unused: Some(crate::companion::UnusedEntries { surface: Some(vec![Value::Obj(kept)].into()), ..Default::default() }.into()), surface: Some(Arc::default()), ..Companion::default() };
        let what = MarkWhat::Text { text: "NCC".into(), font: FontName::Sans };
        let s = done(AddMark { mark: MarkSpec { what, ..spec([0.0; 3], 1.0) }, sources: None }, &State::new(hull(), Arc::new(c))).unwrap_or_else(|e| panic!("{}", e.message));
        let e = s.companion().surface.clone().unwrap();
        assert_eq!(e.textures.iter().map(|t| t.id.to_string()).collect::<Vec<_>>(), ["tex-2"]);
        assert!(e.marks.as_ref().unwrap().values().all(|m| m.texture == "tex-2"));
    }

    #[test]
    fn a_height_too_large_is_refused_with_the_largest_that_fits() {
        let (d, c, form) = (hull(), Arc::default(), Form::Text(LETTERS));
        // From x = 7 it is 3 ft to the edge: half of 4 h and the margin of 0.1.
        let p = place(&d, &c, &spec([7.0, 0.0, 0.0], 3.0), &form, vec![]).unwrap().unwrap();
        assert_eq!(p.judged.why, Some(Why::Edge));
        assert!(p.fits_ft.is_some_and(|h| h > 1.43 && h < 1.46), "{:?}", p.fits_ft);
        assert!(why_not(&p, &spec([7.0, 0.0, 0.0], 3.0), &form, "").contains("ft high would fit"));
    }

    /// The far one reads right: its way across runs the other way round the ship.
    #[test]
    fn a_mirrored_mark_reads_right_on_its_side() {
        let (d, c, form) = (hull(), Arc::default(), Form::Text(LETTERS));
        let near = MarkSpec { up: Some([1.0, 0.0, 0.0]), ..spec([5.0, 1.0, 0.0], 0.5) };
        let far = mirrored(&near, (Axis::X, 0.0));
        assert_eq!((far.at, far.up), ([-5.0, 1.0, 0.0], Some([-1.0, 0.0, 0.0])));
        let (a, b) = (place(&d, &c, &near, &form, vec![]).unwrap().unwrap(), place(&d, &c, &far, &form, vec![]).unwrap().unwrap());
        for p in [&a, &b] {
            let f = &p.judged.frame;
            assert!(dot(&cross(&f.r, &f.u), &f.n) > 0.999);
        }
        assert!(length(&sub(&a.judged.frame.r, &[0.0, -1.0, 0.0])) < 1e-9 && length(&sub(&b.judged.frame.r, &[0.0, 1.0, 0.0])) < 1e-9);
        assert!(!overlap(&a, &b));
    }
}
