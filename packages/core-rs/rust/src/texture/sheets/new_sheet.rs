// SPDX-License-Identifier: MIT
//! New sheets, displays, own screen styles and the ship's outline (job 1). The edits' arguments are in core-rs/src/api/sheets.ts.
//!
//! A display picked for faces takes their shape and Auto density for kit, and the faces get it fitted and lit by itself in the same
//! step. On a sheet it goes in the first free box of the unused area, and the sheet grows downward when there is none. A sheet with a
//! place is committed in the step too, so the Game view, the Source view and the file agree after each edit.

use crate::companion::surface::next_texture_id;
use crate::companion::surface_paint::{stack_at, with_stack};
use crate::companion::surface_sheets::{read_screen_style, unread_whole, with_screen_style, OutlineView, PxRect, Recipe, ShipOutline, StyleName};
use crate::companion::{Blend, Depth, LayerKind, LibraryPicture, PaintLayer, PaintStack, SurfaceEntry, SurfaceTexture, Text, TextureSource};
use crate::fit::outline::{design_mask_open, DesignMaskO, DesignMaskOParts, MaskView, Outline};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::header::IMAGE_WRITE_LIMIT_PX;
use crate::given::MeshFace;
use crate::js::json::{string_value, stringify, Map};
use crate::js::jsnum::{is_js_whitespace, js_round, to_fixed, to_js_string};
use crate::js::map::JsSet;
use crate::model::args::{field, is_int, units_of};
use crate::model::commands::AttrPatch;
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use crate::texture::auto_density::{auto_density, DensityRole};
use crate::texture::charts::face_geom;
use crate::texture::finish::{FinishPatch, SetFinish};
use crate::texture::image::{png_size, thousands};
use crate::texture::paint::commit::{CommitSheets, CommitTexture, CommitTextureO};
use crate::texture::paint::fresh::next_stack_id;
use crate::texture::paint::stack::{move_stack, next_layer_id, recipe_from};
use crate::texture::project::fit_uv;
use crate::texture::screens::layouts::{screen_layouts, ScreenLayoutName};
use crate::texture::sheets::draw::{check_recipe, polygon_area, SCREEN_MIN_PX};
use crate::texture::sheets::steps::Steps;
use crate::texture::sheets::strips_edit::{keep_wide, PutFaces};
use crate::texture::sheets::trim::strips_of;
use crate::texture::surface_state::{faces_by_slot, FaceAt, WriteFacesChange};
use crate::texture::textures::{ApplySource, ApplyTexture, ApplyTextureOptions, ApplyTextureOptionsProjection};
use crate::texture::uv::{given_selection, resolve_selection, UvSelection};
use crate::vec3::{Vec2, Vec3};
use crate::wire::Value;
use std::sync::Arc;

pub fn register(makers: &mut Makers) {
    makers.own("addScreen", |a, _| {
        let sheet = match a.value(0)? {
            None | Some(Value::Null | Value::Undef) => None,
            Some(Value::Str(s)) => Some(Text::from(s.as_str())),
            Some(v) => Some(given_text(&v).ok_or_else(|| refuse(ADD, "the sheet is a texture's id, like tex-3, or null for a new one"))?),
        };
        Ok(Arc::new(AddScreen { sheet, o: NewScreen::read(a.typed(1, "o")?)? }))
    });
    makers.own("setScreenStyle", |a, _| {
        let name: Value = a.typed(0, "name")?;
        let name = given_text(&name).ok_or_else(|| refuse(STYLE, "a style's name is text of 1 to 80 characters"))?;
        let style = match a.value(1)? {
            None | Some(Value::Null | Value::Undef) => None,
            Some(v) => Some(v),
        };
        Ok(Arc::new(SetScreenStyle { name, style }))
    });
}

const ADD: &str = "can't add the display";
const STYLE: &str = "can't change the screen style";
/// The space kept round each display on a sheet: the planner's gutter, so mips to 3 show only its own texels.
const GUTTER_PX: u16 = 8;

fn refuse(what: &str, why: impl std::fmt::Display) -> SohError {
    SohError::new(format!("{what}: {why}. Nothing was changed."))
}

fn quoted(t: &Text) -> String {
    stringify(&string_value(&t.to_units()), None)
}

fn given_text(v: &Value) -> Option<Text> {
    units_of(v).map(|u| Text::from_units(&u))
}

fn blank(t: &Text) -> bool {
    t.to_string().chars().all(is_js_whitespace)
}

// ------------------------------------------------------------------ new sheets

pub struct NewSheet {
    pub name: Text,
    /// 1 to 2048 a side.
    pub size: [u16; 2],
    pub repeats: bool,
    pub depth: Depth,
    /// Fills and recipes, bottom first: none with pixels of its own.
    pub layers: Vec<PaintLayer>,
}

/// `new_sheet_beside` with no unread textures.
pub fn new_sheet(entry: &Arc<SurfaceEntry>, o: NewSheet) -> Result<(Arc<SurfaceEntry>, Text), SohError> {
    new_sheet_beside(entry, None, o)
}

/// `entry` with a new texture painted in layers, on no slot yet, and its id. Marks, lines' bar and trim sheets are made with it too.
/// `unread`: the textures the companion holds that this version can't read (`UnusedEntries.surface`), whose ids are taken as well.
pub fn new_sheet_beside(entry: &Arc<SurfaceEntry>, unread: Option<&[Value]>, o: NewSheet) -> Result<(Arc<SurfaceEntry>, Text), SohError> {
    const WHAT: &str = "can't make the sheet";
    if blank(&o.name) {
        return Err(refuse(WHAT, "a sheet's name is text that isn't empty"));
    }
    if o.size.iter().any(|x| *x < 1 || u32::from(*x) > IMAGE_WRITE_LIMIT_PX) {
        return Err(refuse(WHAT, format_args!("the size is [width, height], whole numbers of px from 1 to {IMAGE_WRITE_LIMIT_PX}")));
    }
    if let Some(l) = o.layers.iter().find(|l| l.kind != LayerKind::Fill && l.recipe.is_none()) {
        return Err(refuse(WHAT, format_args!("{} has pixels; a new sheet starts from fills, texts and displays", l.name)));
    }
    if o.layers.is_empty() {
        return Err(refuse(WHAT, "a sheet needs a layer to show"));
    }
    let id = next_texture_id(entry, unread);
    let stack = Text::from(next_stack_id(entry).as_str());
    let mut textures = (*entry.textures).clone();
    textures.push(SurfaceTexture {
        id: id.clone(),
        name: o.name,
        source: TextureSource::Stack(stack.clone()),
        depth: o.depth,
        dither: false,
        repeats: o.repeats,
        place: None,
        crop: None,
        source_hash: None,
        pictures: None,
        from: None,
        trim: None,
        game: None,
        no_source: false,
        extra: None,
    });
    let listed = Arc::new(SurfaceEntry { textures: Arc::new(textures), ..(**entry).clone() });
    let s = PaintStack { size: o.size, layers: o.layers, committed: None, planned_bytes: None, as_read: None, extra: None };
    Ok((with_stack(&listed, &stack, &Arc::new(s), None), id))
}

// ------------------------------------------------------------------ the faces a display is for

/// The faces of a selection, each with where it is.
fn faces_of(d: &Arc<Design>, on: &[UvSelection]) -> Result<Vec<FaceAt>, SohError> {
    let picked = resolve_selection(d, on, ADD)?;
    Ok(picked.iter().flat_map(|m| m.picked.iter().map(|&face| FaceAt { part: m.part, state: m.state, face, f: MeshFace { mesh: m.faces.clone(), face } })).collect())
}

struct Extent {
    area_ft2: f64,
    w: f64,
    h: f64,
}

fn dot(a: &Vec3, b: &Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: &Vec3, b: &Vec3) -> Vec3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn unit(a: Vec3) -> Vec3 {
    let l = dot(&a, &a).sqrt();
    let l = if l > 0.0 { l } else { 1.0 };
    a.map(|x| x / l)
}

/// The faces' area in square feet, and their width and height in their own plane (up the design's z, or forward on a floor), as fit_uv
/// lays them.
fn extent_of(faces: &[FaceAt]) -> Extent {
    let (mut n, mut area) = ([0.0; 3], 0.0);
    for x in faces {
        let g = face_geom((&x.f.mesh, x.f.face));
        area += g.area;
        (0..3).for_each(|k| n[k] += g.normal[k] * g.area);
    }
    let z = unit(n);
    let up: Vec3 = if z[2].abs() > 0.9 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] };
    let along_z = dot(&up, &z);
    let v = unit([up[0] - z[0] * along_z, up[1] - z[1] * along_z, up[2] - z[2] * along_z]);
    let u = cross(&v, &z);
    let along = |a: &Vec3| {
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for x in faces {
            for t in x.f.mesh.shape.pos.view().tris_of(x.f.mesh.tris(x.f.face)) {
                for p in t {
                    let s = dot(&p.map(|v| v), a);
                    (lo, hi) = (lo.min(s), hi.max(s));
                }
            }
        }
        (hi - lo).max(0.0)
    };
    Extent { area_ft2: area, w: along(&u), h: along(&v) }
}

/// Refuses a shape (width over height) outside `layout`'s, naming the layouts it fits.
fn check_aspect(layout: ScreenLayoutName, aspect: f64, of: &str) -> Result<(), SohError> {
    let all = screen_layouts();
    let fits = |a: [f64; 2]| aspect >= a[0] && aspect <= a[1];
    let Some(def) = all.get(&layout.name()).filter(|d| !fits(d.aspect)) else { return Ok(()) };
    let [lo, hi] = def.aspect;
    let others: Vec<&str> = ScreenLayoutName::ALL.iter().map(|k| k.name()).filter(|k| all.get(k).is_some_and(|d| fits(d.aspect))).collect();
    let others = if others.is_empty() { "No layout fits that shape".to_owned() } else { format!("Layouts that fit: {}", others.join(", ")) };
    Err(refuse(ADD, format_args!("{of} {} times as wide as high, and {} fits {} to {}. {others}", to_fixed(aspect, 2), layout.name(), to_js_string(lo), to_js_string(hi))))
}

/// A display's size for faces: their shape at Auto density for kit, at least a display's smallest side, at most 2048.
fn size_for_faces(d: &Arc<Design>, c: &Arc<crate::companion::Companion>, ext: &Extent) -> Result<[u16; 2], SohError> {
    let ppf = auto_density(d, c, ext.area_ft2.max(1e-6), DensityRole::Kit, 8.0, None)?.px_per_ft;
    let (mut w, mut h) = (ext.w * ppf, ext.h * ppf);
    let up = f64::from(SCREEN_MIN_PX) / w.min(h);
    if up > 1.0 {
        (w, h) = (w * up, h * up);
    }
    let down = f64::from(IMAGE_WRITE_LIMIT_PX) / w.max(h);
    if down < 1.0 {
        (w, h) = (w * down, h * down);
    }
    Ok([w, h].map(|x| js_round(x).clamp(1.0, f64::from(IMAGE_WRITE_LIMIT_PX)) as u16))
}

// ------------------------------------------------------------------ room on a sheet

/// The boxes of a sheet in use: its texts' and displays' boxes, and the texels its faces show.
fn used_boxes(d: &Arc<Design>, t: &SurfaceTexture, s: &PaintStack) -> Result<Vec<PxRect>, SohError> {
    let mut out: Vec<PxRect> = s.layers.iter().filter_map(|l| l.recipe.as_ref()?.rect()).collect();
    let Some(place) = &t.place else { return Ok(out) };
    let Some(image) = d.head.header.slots.get(usize::from(place.slot)).and_then(|x| x.image.as_ref()) else { return Ok(out) };
    let [sw, sh] = png_size(&image.png.bytes)?;
    let [x0, y0, w, h] = place.rect.map_or([0.0, 0.0, sw, sh], |r| r.map(f64::from));
    let [across, down] = s.size.map(f64::from);
    for x in faces_by_slot(d, ADD)?.get(usize::from(place.slot)).into_iter().flatten() {
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for i in x.f.mesh.tris(x.f.face) {
            for k in 0..3 {
                let [u, v] = x.f.mesh.uv.at(i * 3 + k);
                let p = [((u * sw - x0) / w) * across, (((1.0 - v) * sh - y0) / h) * down];
                (0..2).for_each(|a| {
                    lo[a] = lo[a].min(p[a]);
                    hi[a] = hi[a].max(p[a]);
                });
            }
        }
        let (lo, hi) = (lo.map(f64::floor), hi.map(f64::ceil));
        if !(hi[0] > 0.0 && hi[1] > 0.0 && lo[0] < across && lo[1] < down) {
            continue;
        }
        let at = |v: f64, n: f64| v.clamp(0.0, n) as u16;
        let (x, y) = (at(lo[0], across), at(lo[1], down));
        out.push([x, y, (at(hi[0], across) - x).max(1), (at(hi[1], down) - y).max(1)]);
    }
    Ok(out)
}

/// The first place, top to bottom and left to right, a `w` x `h` box fits on a sheet of `size` clear of `used` by the gutter.
fn free_box(size: [u16; 2], used: &[PxRect], w: u16, h: u16) -> Option<PxRect> {
    let g = u32::from(GUTTER_PX);
    let starts = |k: usize| {
        let mut all: Vec<u32> = std::iter::once(0).chain(used.iter().map(|b| u32::from(b[k]) + u32::from(b[k + 2]) + g)).collect();
        all.sort_unstable();
        all.dedup();
        all
    };
    let (w32, h32) = (u32::from(w), u32::from(h));
    let xs = starts(0);
    for y in starts(1) {
        for &x in &xs {
            if x + w32 > u32::from(size[0]) || y + h32 > u32::from(size[1]) {
                continue;
            }
            let meets = used.iter().any(|b| {
                let [bx, by, bw, bh] = b.map(u32::from);
                x < bx + bw + g && bx < x + w32 + g && y < by + bh + g && by < y + h32 + g
            });
            if !meets {
                return Some([x as u16, y as u16, w, h]);
            }
        }
    }
    None
}

// ------------------------------------------------------------------ addScreen

/// The fields addScreen takes.
const SCREEN_KEYS: [&str; 12] = ["layout", "style", "palette", "title", "labels", "values", "seed", "panelFt", "distanceFt", "silhouette", "sizePx", "on"];

/// What addScreen takes: a display's fields less its box, and its size or the faces it is for.
struct NewScreen {
    recipe: Map,
    layout: ScreenLayoutName,
    size: Option<[u16; 2]>,
    on: Option<Vec<UvSelection>>,
}

impl NewScreen {
    fn read(v: Value) -> Result<NewScreen, SohError> {
        let Value::Obj(m) = v else { return Err(refuse(ADD, "the display is { layout, style?, title?, labels?, values?, sizePx?, on?, ... }")) };
        if let Some((k, _)) = m.iter().find(|(k, _)| !SCREEN_KEYS.iter().any(|x| k.to_string() == *x)) {
            return Err(refuse(ADD, format_args!("a display has no field \"{k}\"; it is {{ {} }}", SCREEN_KEYS.join(", "))));
        }
        let names = || ScreenLayoutName::ALL.iter().map(|n| n.name()).collect::<Vec<_>>().join(", ");
        let layout = match field(&m, "layout") {
            Some(Value::Str(s)) => ScreenLayoutName::from_name(s),
            _ => None,
        };
        let layout = layout.ok_or_else(|| refuse(ADD, format_args!("the layout is one of {}", names())))?;
        let size = match field(&m, "sizePx") {
            None | Some(Value::Null) => None,
            Some(v) => {
                let side = |x: &Value| is_int(Some(x), 1.0, f64::from(IMAGE_WRITE_LIMIT_PX)).map(|x| x as u16);
                let both = if let Value::List(l) = v { if let [w, h] = &l[..] { side(w).zip(side(h)) } else { None } } else { None };
                let (w, h) = both.ok_or_else(|| refuse(ADD, format_args!("sizePx is [width, height], whole px from 1 to {IMAGE_WRITE_LIMIT_PX}")))?;
                Some([w, h])
            }
        };
        let on = match field(&m, "on") {
            None | Some(Value::Null) => None,
            Some(v @ Value::List(l)) if !l.is_empty() => Some(given_selection(Some(v.clone()))),
            Some(_) => return Err(refuse(ADD, "on is a list of faces, { part, faces? }")),
        };
        let mut recipe = Map::new();
        m.iter().filter(|(k, _)| !matches!(k.to_string().as_str(), "sizePx" | "on")).for_each(|(k, v)| drop(recipe.insert_key(k.clone(), v.clone())));
        Ok(NewScreen { recipe, layout, size, on })
    }

    /// The display as a layer named `name` with its box at `rect` on a sheet of `s`'s size, checked.
    fn layer(&self, entry: &Arc<SurfaceEntry>, s: &PaintStack, rect: PxRect, name: &Text) -> Result<PaintLayer, SohError> {
        let mut given = self.recipe.clone();
        given.insert("rect".to_owned(), Value::List(rect.iter().map(|x| Value::Num((*x).into())).collect()));
        let recipe = recipe_from(LayerKind::Screen, None, &given, s.size, ADD)?;
        let l = PaintLayer {
            id: Text::from(next_layer_id(s).as_str()),
            name: name.clone(),
            kind: LayerKind::Screen,
            visible: true,
            opacity: 1.0,
            blend: Blend::Normal,
            mask: None,
            file: None,
            sha256: None,
            fill: None,
            recipe: Some(recipe),
            extra: None,
        };
        check_recipe(entry, s, &l, ADD)?;
        Ok(l)
    }
}

/// The library pictures of a sheet that grows from `from` to `to` px, the old picture at the top left: each is all of the sheet as it
/// was, or where it lay in it since it grew before.
fn pictures_grown(known: &[LibraryPicture], from: [u16; 2], to: [u16; 2]) -> Vec<LibraryPicture> {
    let one = |p: &LibraryPicture| {
        let px = |v: [u16; 2], of: [u16; 2]| [0, 1].map(|k| js_round(f64::from(v[k]) * f64::from(from[k]) / f64::from(of[k])) as u16);
        let (at, laid) = p.sheet.map_or(([0, 0], from), |of| (px(p.at, of), px(p.laid(), of).map(|v| v.max(1))));
        LibraryPicture { at, to: Some(laid), sheet: Some(to), ..p.clone() }
    };
    known.iter().map(one).collect()
}

/// Every face on `slot` given the UVs that keep its texels when its sheet grows from `from` to `to` px, the old picture at the top
/// left.
fn keep_texels(d: &Arc<Design>, slot: u16, from: [u16; 2], to: [u16; 2]) -> Result<Vec<WriteFacesChange>, SohError> {
    let [sx, sy] = [0, 1].map(|k| f64::from(from[k]) / f64::from(to[k]));
    let mut all = faces_by_slot(d, ADD)?;
    let on = if usize::from(slot) < all.len() { all.swap_remove(usize::from(slot)) } else { vec![] };
    Ok(on
        .into_iter()
        .map(|at| {
            let uvs = at.f.mesh.tris(at.f.face).flat_map(|i| (0..3).map(move |k| i * 3 + k)).map(|i| {
                let [u, v] = at.f.mesh.uv.at(i);
                [f64::from((u * sx) as f32), f64::from((1.0 - (1.0 - v) * sy) as f32)]
            });
            let uvs: Vec<Vec2> = uvs.collect();
            WriteFacesChange { at, slot: None, uvs: Some(uvs) }
        })
        .collect())
}

struct AddScreen {
    sheet: Option<Text>,
    o: NewScreen,
}

impl AddScreen {
    fn lit(&self, on: &[UvSelection]) -> SetFinish {
        let mut patch = AttrPatch::default();
        patch.self_illumination = Some(Some(1.0));
        SetFinish { faces: on.to_vec(), patch: FinishPatch(patch) }
    }
}

impl Op for AddScreen {
    fn label(&self) -> String {
        "Add display".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let o = &self.o;
        let (d, c) = (before.design(), before.companion());
        let mut steps = Steps::begin(before);
        // On a trim sheet, wide enough to hold a display before room is looked for.
        if let Some(sheet) = &self.sheet {
            keep_wide(&mut steps, sheet)?;
        }
        let entry = steps.entry()?;
        let faces = o.on.as_deref().map(|on| faces_of(d, on)).transpose()?.unwrap_or_default();
        if o.on.is_some() && faces.is_empty() {
            return Err(refuse(ADD, "no face was selected"));
        }
        let ext = (!faces.is_empty()).then(|| extent_of(&faces));
        let [w, h] = match (o.size, &ext) {
            (Some(s), _) => s,
            (None, Some(ext)) => size_for_faces(d, c, ext)?,
            (None, None) => [320, 200],
        };
        let px = format!("{} x {}", thousands(w.into()), thousands(h.into()));
        match &ext {
            Some(e) => check_aspect(o.layout, e.w / e.h.max(1e-9), "the faces are")?,
            None => check_aspect(o.layout, f64::from(w) / f64::from(h), &format!("{px} px is"))?,
        }
        let named = entry.stacks.as_ref().map_or(0, |s| s.len());
        let title = match field(&o.recipe, "title") {
            Some(v) => given_text(v).filter(|t| !blank(t)),
            None => None,
        };
        let name = title.unwrap_or_else(|| Text::from(format!("Display {}", named + 1).as_str()));
        let layout = o.layout.name();

        let Some(sheet) = &self.sheet else {
            let blank_stack = PaintStack { size: [w, h], layers: vec![], committed: None, planned_bytes: None, as_read: None, extra: None };
            let l = o.layer(&entry, &blank_stack, [0, 0, w, h], &name)?;
            let unread = c.unused.as_ref().and_then(|u| u.surface.as_deref());
            let (next, id) = new_sheet_beside(&entry, unread, NewSheet { name: name.clone(), size: [w, h], repeats: false, depth: Depth::Auto, layers: vec![l] })?;
            steps.set_entry(&next);
            steps.note(format!("{name} is a new {layout} display, {px} px, on a sheet of its own ({id})."));
            if let Some(on) = &o.on {
                let fit = ApplyTextureOptions { projection: Some(ApplyTextureOptionsProjection::Fit), ..ApplyTextureOptions::default() };
                steps.run(Arc::new(ApplyTexture::new(on.clone(), ApplySource::Id(id.clone()), fit)?))?;
                steps.run(Arc::new(self.lit(on)))?;
                steps.run(Arc::new(CommitTexture { texture: id, o: CommitTextureO { depth: None, dither: None } }))?;
            }
            return Ok(steps.finish());
        };

        let Some(t) = entry.textures.iter().find(|x| x.id == *sheet) else { return Err(refuse(ADD, format_args!("there is no texture {}", quoted(sheet)))) };
        let TextureSource::Stack(id) = &t.source else { return Err(refuse(ADD, format_args!("{} isn't painted in layers yet; start its layers first", t.name))) };
        let s = stack_at(&entry, id).filter(|s| s.as_read.is_none()).ok_or_else(|| refuse(ADD, format_args!("the layers of {} can't be used here", t.name)))?;
        if o.on.is_some() && t.place.is_none() {
            return Err(refuse(ADD, format_args!("{0} isn't on any faces, so the display has no slot to show on. Put {0} on faces first, or give the display a sheet of its own", t.name)));
        }
        let mut next = entry.clone();
        let mut grown = None;
        let mut notes = vec![];
        let at = match free_box(s.size, &used_boxes(d, t, &s)?, w, h) {
            Some(at) => at,
            None => {
                let y = u32::from(s.size[1]) + u32::from(GUTTER_PX);
                let (across, down) = (u32::from(s.size[0].max(w)), y + u32::from(h));
                let new = format!("{} x {}", thousands(across.into()), thousands(down.into()));
                let own = "Put the display on a sheet of its own";
                if across > IMAGE_WRITE_LIMIT_PX || down > IMAGE_WRITE_LIMIT_PX {
                    return Err(refuse(ADD, format_args!("{} has no free room for {px} px, and grown to hold it would be {new} px, over {IMAGE_WRITE_LIMIT_PX}. {own}", t.name)));
                }
                if strips_of(&s).is_some() {
                    return Err(refuse(ADD, format_args!("{} has no free room, and it is a trim sheet, whose size comes from its strips. {own}", t.name)));
                }
                if t.repeats {
                    return Err(refuse(ADD, format_args!("{} has no free room, and it repeats, so growing it would change every face on it. {own}", t.name)));
                }
                if let Some(p) = t.place.as_ref().filter(|p| p.rect.is_some()) {
                    return Err(refuse(ADD, format_args!("{} has no free room, and it is a piece of the sheet in slot {}, which can't grow for it alone. {own}", t.name, p.slot)));
                }
                let whole = [0, 0, s.size[0], s.size[1]];
                let size = [across as u16, down as u16];
                let (moved, said) = move_stack(&entry, id, size, &[(whole, whole)])?;
                (next, notes) = (moved, said);
                grown = Some((s.size, size));
                let had = format!("{} x {}", thousands(s.size[0].into()), thousands(s.size[1].into()));
                notes.push(format!("{} had no free room, so it grew from {had} px to {new}; its faces show the texels they showed.", t.name));
                [0, y as u16, w, h]
            }
        };
        let s2 = stack_at(&next, id).ok_or_else(|| refuse(ADD, "the layers are gone"))?;
        let l = o.layer(&next, &s2, at, &name)?;
        let mut layers = s2.layers.clone();
        layers.push(l);
        let size = s2.size;
        let mut next = with_stack(&next, id, &Arc::new(PaintStack { layers, ..(*s2).clone() }), None);
        if let (Some((from, to)), Some(known)) = (grown, &t.pictures) {
            // A prop's faces are still found on the picture they came with.
            let pictures = Some(Arc::new(pictures_grown(known, from, to)));
            let textures = next.textures.iter().map(|x| if x.id == t.id { SurfaceTexture { pictures: pictures.clone(), ..x.clone() } } else { x.clone() }).collect();
            next = Arc::new(SurfaceEntry { textures: Arc::new(textures), ..(*next).clone() });
        }
        notes.insert(0, format!("{name} is a new {layout} display on {}, {px} px at {}, {}.", t.name, at[0], at[1]));
        steps.set_entry(&next);
        notes.into_iter().for_each(|n| steps.note(n));
        if let (Some((from, to)), Some(place)) = (grown, &t.place) {
            let changes = keep_texels(steps.state().design(), place.slot, from, to)?;
            steps.run(Arc::new(PutFaces(changes)))?;
        }
        if let (Some(on), Some(place)) = (&o.on, &t.place) {
            // The faces' UVs: the display fitted, then laid in its box on the sheet, and the sheet's px taken to the slot through the
            // texture's piece of it (used_boxes's mapping, the other way), when it is one.
            let views: Vec<_> = faces.iter().map(|x| (&*x.f.mesh, x.f.face)).collect();
            let uvs = fit_uv(&views, at[2].into(), at[3].into())?;
            let now = steps.state().design().clone();
            let of_slot = match place.rect {
                Some(r) => {
                    let image = now.head.header.slots.get(usize::from(place.slot)).and_then(|x| x.image.as_ref());
                    let image = image.ok_or_else(|| refuse(ADD, format_args!("slot {} has no picture", place.slot)))?;
                    Some((r.map(f64::from), png_size(&image.png.bytes)?))
                }
                None => None,
            };
            let [across, down] = size.map(f64::from);
            let [x, y, bw, bh] = at.map(f64::from);
            let to_slot = |[u, v]: Vec2| -> Vec2 {
                let (px, py) = (x + u * bw, y + (1.0 - v) * bh);
                match of_slot {
                    Some((r, [sw, sh])) => [(r[0] + (px * r[2]) / across) / sw, 1.0 - (r[1] + (py * r[3]) / down) / sh],
                    None => [px / across, 1.0 - py / down],
                }
            };
            let slot = u8::try_from(place.slot).ok();
            let changes = faces.iter().zip(uvs).map(|(f, uvs)| WriteFacesChange { at: f.clone(), slot, uvs: Some(uvs.into_iter().map(to_slot).collect()) }).collect();
            steps.run(Arc::new(PutFaces(changes)))?;
            steps.run(Arc::new(self.lit(on)))?;
        }
        if t.place.is_some() {
            steps.run(Arc::new(CommitTexture { texture: t.id.clone(), o: CommitTextureO { depth: None, dither: None } }))?;
        }
        Ok(steps.finish())
    }
}

// ------------------------------------------------------------------ own screen styles

/// The displays that use own style `name`: their texture and their layer, with its stack.
fn users_of(entry: &Arc<SurfaceEntry>, name: &Text) -> Vec<(SurfaceTexture, Arc<PaintStack>, PaintLayer)> {
    let mut out = vec![];
    for t in entry.textures.iter() {
        let TextureSource::Stack(id) = &t.source else { continue };
        let Some(s) = stack_at(entry, id).filter(|s| s.as_read.is_none()) else { continue };
        for l in &s.layers {
            if matches!(&l.recipe, Some(Recipe::Screen(r)) if r.style == StyleName::Own(name.clone())) {
                out.push((t.clone(), s.clone(), l.clone()));
            }
        }
    }
    out
}

struct SetScreenStyle {
    name: Text,
    /// What the caller gave, or None to remove the style.
    style: Option<Value>,
}

impl Op for SetScreenStyle {
    fn label(&self) -> String {
        if self.style.is_some() { "Set screen style" } else { "Remove screen style" }.to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let name = &self.name;
        if blank(name) || name.to_units().len() > 80 {
            return Err(refuse(STYLE, "a style's name is text of 1 to 80 characters"));
        }
        let style = self.style.as_ref().map(read_screen_style).transpose().map_err(|why| refuse(STYLE, why))?;
        if unread_whole(before.companion(), "screenStyles").is_some() {
            return Err(refuse(STYLE, "the companion file holds screen styles this version of Drydock can't read, and new ones would take their place"));
        }
        let mut steps = Steps::begin(before);
        let entry = steps.entry()?;
        let had = entry.screen_styles.as_ref().and_then(|s| s.get(name));
        let users = users_of(&entry, name);
        if style.is_none() {
            if had.is_none() {
                return Err(refuse(STYLE, format_args!("there is no screen style {}", quoted(name))));
            }
            if !users.is_empty() {
                let some = users.iter().take(6).map(|(t, _, l)| format!("{} on {}", l.name, t.name)).collect::<Vec<_>>().join(", ");
                let more = if users.len() > 6 { " and more" } else { "" };
                return Err(refuse(STYLE, format_args!("{name} is used by {some}{more}. Give them another style first")));
            }
        }
        if style.is_some() && style.as_ref() == had {
            steps.note(format!("{name} is already that style."));
            return Ok(steps.finish());
        }
        let was_there = had.is_some();
        let next = Arc::new(with_screen_style(&entry, name, style.clone()));
        // Each display in it must still draw: a font that isn't there, a layout the new bars leave no room for, is refused here.
        if style.is_some() {
            for (_, s, l) in &users {
                check_recipe(&next, s, l, STYLE)?;
            }
        }
        let placed: JsSet<Text> = users.iter().filter(|(t, ..)| t.place.is_some()).map(|(t, ..)| t.id.clone()).collect();
        steps.note(match (&style, was_there) {
            (None, _) => format!("The screen style {name} was removed."),
            (Some(_), false) => format!("{name} is a new screen style."),
            (Some(_), true) => {
                let drawn = match users.len() {
                    0 => String::new(),
                    1 => ", and its display was drawn again".to_owned(),
                    n => format!(", and its {n} displays were drawn again"),
                };
                format!("The screen style {name} changed{drawn}.")
            }
        });
        steps.set_entry(&next);
        if !placed.is_empty() {
            steps.run(Arc::new(CommitSheets { only: Some(placed) }))?;
        }
        Ok(steps.finish())
    }
}

// ------------------------------------------------------------------ the ship's outline

/// The most pixels across the picture an outline is traced from.
const TRACE_PX: f64 = 1024.0;
/// A hole or a speck under this many of them is no part of a ship's shape.
const LEAST_AREA_PX: f64 = 9.0;

/// The borders of a mask's solid pixels as closed polygons of pixel corners, each a point where the border turns.
fn borders(m: &Outline) -> Vec<Vec<[f64; 2]>> {
    let (w, h) = (m.width as usize, m.height as usize);
    let solid = |x: usize, y: usize| x < w && y < h && m.bits[y * w + x] != 0;
    let across = w + 1;
    // The edges that leave each corner, a bit a direction: right, down, left, up. The solid pixel is on each one's right hand.
    let mut out = vec![0u8; across * (h + 1)];
    for y in 0..h {
        for x in 0..w {
            if !solid(x, y) {
                continue;
            }
            if y == 0 || !solid(x, y - 1) {
                out[y * across + x] |= 1;
            }
            if !solid(x + 1, y) {
                out[y * across + x + 1] |= 2;
            }
            if !solid(x, y + 1) {
                out[(y + 1) * across + x + 1] |= 4;
            }
            if x == 0 || !solid(x - 1, y) {
                out[(y + 1) * across + x] |= 8;
            }
        }
    }
    let mut all = vec![];
    for start in 0..out.len() {
        while out[start] != 0 {
            let mut at = start;
            let mut way = out[start].trailing_zeros() as usize;
            let mut polygon = vec![[(start % across) as f64, (start / across) as f64]];
            loop {
                out[at] &= !(1 << way);
                at = match way {
                    0 => at + 1,
                    1 => at + across,
                    2 => at - 1,
                    _ => at - across,
                };
                if at == start {
                    break;
                }
                // Right first, so two pieces that touch at a corner stay two; then ahead, then left.
                let Some(next) = [(way + 1) % 4, way, (way + 3) % 4].into_iter().find(|k| out[at] & (1 << k) != 0) else { break };
                if next != way {
                    polygon.push([(at % across) as f64, (at / across) as f64]);
                }
                way = next;
            }
            all.push(polygon);
        }
    }
    all
}

/// `p` from `a` to `b` without the points that lie within `off` of the line between those kept (Douglas and Peucker), `a` kept and
/// `b` not.
fn thinned(p: &[[f64; 2]], off: f64, out: &mut Vec<[f64; 2]>) {
    let (Some(&a), Some(&b)) = (p.first(), p.last()) else { return };
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = dx.hypot(dy);
    let far = |q: [f64; 2]| if len > 0.0 { ((q[0] - a[0]) * dy - (q[1] - a[1]) * dx).abs() / len } else { (q[0] - a[0]).hypot(q[1] - a[1]) };
    let inner = p.len().saturating_sub(1);
    let worst = (1..inner).max_by(|&i, &j| far(p[i]).total_cmp(&far(p[j])));
    match worst.filter(|&i| far(p[i]) > off) {
        Some(i) => {
            thinned(&p[..=i], off, out);
            thinned(&p[i..], off, out);
        }
        None => out.push(a),
    }
}

/// A closed polygon thinned, cut first at its first point and the one farthest from it.
fn simplified(p: &[[f64; 2]], off: f64) -> Vec<[f64; 2]> {
    let Some(&a) = p.first() else { return vec![] };
    let from = |q: &[f64; 2]| (q[0] - a[0]).hypot(q[1] - a[1]);
    let far = (0..p.len()).max_by(|&i, &j| from(&p[i]).total_cmp(&from(&p[j]))).unwrap_or(0);
    let mut back = p[far..].to_vec();
    back.push(a);
    let mut out = vec![];
    thinned(&p[..=far], off, &mut out);
    thinned(&back, off, &mut out);
    out
}

/// The polygons of a mask as a schematic's outline: from 0 to 1 of a square round them, the longest side 1.
fn outline_of(m: &Outline) -> Vec<Vec<[f64; 2]>> {
    let all: Vec<Vec<[f64; 2]>> = borders(m).into_iter().filter(|p| polygon_area(p) >= LEAST_AREA_PX).collect();
    // Finer than a pixel's steps first, then coarser until the points are few enough to keep.
    let mut off = 0.75;
    let kept = loop {
        let kept: Vec<Vec<[f64; 2]>> = all.iter().map(|p| simplified(p, off)).filter(|p| p.len() >= 3).collect();
        if kept.iter().map(Vec::len).sum::<usize>() <= crate::companion::surface_sheets::OUTLINE_MAX_POINTS {
            break kept;
        }
        off *= 1.5;
    };
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in kept.iter().flatten() {
        (0..2).for_each(|k| {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        });
    }
    let span = (hi[0] - lo[0]).max(hi[1] - lo[1]);
    let to = |v: f64| js_round(v / span * 1e4) / 1e4;
    kept.into_iter().map(|p| p.into_iter().map(|q| [to(q[0] - lo[0]), to(q[1] - lo[1])]).collect()).collect()
}

/// The ship's outline as one merged shape with its holes, from `fit/outline.rs` `design_mask`: the hull and the mesh parts, seen from
/// above (bow up), from the right side (bow right) or from ahead.
pub fn ship_outline(d: &Arc<Design>, view: OutlineView) -> Result<ShipOutline, SohError> {
    let seen = match view {
        OutlineView::Top => MaskView::Top,
        OutlineView::Side => MaskView::Right,
        OutlineView::Front => MaskView::Front,
    };
    let mask = |ft_per_px: f64| design_mask_open(d, seen, &DesignMaskO { ft_per_px: Some(ft_per_px), parts: Some(DesignMaskOParts::HullMesh), only: None });
    // A coarse look for the ship's size, then one as fine as an outline needs.
    let coarse = mask(1.0)?;
    let longest = coarse.outline.width.max(coarse.outline.height);
    let outline = if longest == 0 { vec![] } else { outline_of(&mask(f64::from(longest) / TRACE_PX)?.outline) };
    if outline.is_empty() {
        return Err(SohError::new("the design has no hull or mesh part that shows from there, so there is no outline."));
    }
    Ok(ShipOutline { view, outline })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ring_of_pixels_has_an_outline_with_its_hole() {
        let mut bits = vec![1u8; 100];
        (3..7).for_each(|y| (3..7).for_each(|x| bits[y * 10 + x] = 0));
        let got = outline_of(&Outline { width: 10, height: 10, bits });
        assert_eq!(got.len(), 2);
        assert_eq!(got[0], [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
    }

    #[test]
    fn a_free_box_keeps_the_gutter() {
        assert_eq!(free_box([100, 100], &[[0, 0, 40, 40]], 30, 30), Some([48, 0, 30, 30]));
        assert_eq!(free_box([100, 50], &[[0, 0, 90, 40]], 30, 30), None);
    }
}
