// SPDX-License-Identifier: MIT
//! What the `surface` entry keeps of sheets (texture/sheets/SHEETS.md): the recipes of a stack's layers (trim strips, a text, a
//! display), the user's own screen styles, and by their Decal parts the marks and the panel lines on the hull.
//!
//! - A recipe is drawn whenever its sheet is (texture/sheets/draw.rs), so it can be changed later. Nothing here is pixels.
//! - Fonts are named by file and hash. Their bytes are in texture/fonts.rs, never in the document.
//! - What can't be read is never thrown away. A recipe of the wrong shape, or with a key this version doesn't know, makes its stack
//!   one kept as read; a mark, a network or a style like that stays in the entry's unknown keys.
//! - An edit that moves, copies or removes parts calls the functions here. No other code writes `marks` and `lines` but the edits of
//!   build/marks.rs and build/panel_lines.rs, through `with_mark` and `with_lines`.

use super::given::{flag, has_other_keys, id, id_key, list, num, num_list, nums, obj, text, text_value, Out};
use super::layer_copy::quoted_key;
use super::rec::{IdMap, Rec, Text};
use super::surface_paint::{plain_file, read_hash, read_layer_color, walk, write_layer_color};
use super::types::{Axis, Companion, LayerColor, LayerKind, LiveSymmetry, PaintLayer, SurfaceEntry};
use crate::format::header::IMAGE_WRITE_LIMIT_PX;
use crate::format::parts::PartId;
use crate::given::OrAuto;
use crate::js::json::{Key, Map};
use crate::js::jsnum::is_js_whitespace;
use crate::model::args::is_int;
use crate::model::hull_motion::MadeFrom;
use crate::model::mat4::{apply_point, determinant3, Mat4};
use crate::model::symmetry_follow::follow_plane;
use crate::planned::Makers;
use crate::texture::screens::layouts::ScreenLayoutName;
use crate::vec3::Vec3;
use crate::wire::Value;
use std::collections::HashSet;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

// ------------------------------------------------------------------ the recipes

/// The recipe of a layer of one of the three kinds that have one. In the file its key is the kind's name.
#[derive(Clone, PartialEq, Debug)]
pub enum Recipe {
    Strips(TrimRecipe),
    Text(TextRecipe),
    Screen(ScreenRecipe),
}

/// A box on a sheet, px: x, y from the top left, width and height.
pub type PxRect = [u16; 4];

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum FontName {
    /// Antonio, which Drydock carries.
    Lcars,
    /// Inter, which Drydock carries.
    Sans,
    /// A font file of the design's textures folder, and the SHA-256 of its bytes. Other bytes under that name aren't the font.
    File { file: Text, sha256: Text },
}

named! {
    pub enum Align { Left = "left", Center = "center", Right = "right" }
}

/// One line of text: the largest capitals that fit its box, never stretched.
#[derive(Clone, PartialEq, Debug)]
pub struct TextRecipe {
    pub text: Text,
    pub font: FontName,
    pub color: LayerColor,
    pub rect: PxRect,
    pub align: Align,
    /// No soft edges, for a 1-bit sheet.
    pub hard: bool,
}

/// A display's style: one that Drydock carries, or one of the user's own by its name (`SurfaceEntry::screen_styles`).
#[derive(Clone, PartialEq, Debug)]
pub enum StyleName {
    Lcars,
    Plain,
    Own(Text),
}

/// A display, drawn by `render_screen` into its box.
#[derive(Clone, PartialEq, Debug)]
pub struct ScreenRecipe {
    pub rect: PxRect,
    pub layout: ScreenLayoutName,
    pub style: StyleName,
    /// One of the style's palettes.
    pub palette: Option<Text>,
    pub title: Option<Text>,
    pub labels: Option<Vec<Text>>,
    pub values: Option<Vec<Text>>,
    /// A whole number.
    pub seed: f64,
    /// The panel's shorter side, and how far it is read from: what sets the least lettering that can be read.
    pub panel_ft: f64,
    pub distance_ft: f64,
    /// The ship of a schematic; without it a plain stand-in is drawn.
    pub silhouette: Option<ShipOutline>,
}

named! {
    pub enum OutlineView { Top = "top", Side = "side", Front = "front" }
}

/// The ship's outline seen from `view`, as it was when it was taken. Filled even-odd, so a polygon inside another is a hole. The points
/// are [x, y] from 0 to 1 of a square round the outline, its longest side 1, y down: one scale both ways, so the ship keeps its
/// proportions whatever the shape of the display.
#[derive(Clone, PartialEq, Debug)]
pub struct ShipOutline {
    pub view: OutlineView,
    pub outline: Vec<Vec<[f64; 2]>>,
}
/// The most points an outline's polygons hold together: about 100 KB of text.
pub const OUTLINE_MAX_POINTS: usize = 4096;
/// How far short of 1 its longest side may be: a file may write its numbers to three decimals.
const OUTLINE_SLACK: f64 = 0.001;

named! {
    pub enum Corners { Square = "square", Round = "round", Cut = "cut" }
}

#[derive(Clone, PartialEq, Debug)]
pub struct OwnColors {
    pub background: [u8; 3],
    /// 1 to 16, which the shapes take in turn.
    pub accents: Vec<[u8; 3]>,
    pub text: [u8; 3],
    pub ink: [u8; 3],
    pub dim: [u8; 3],
}

/// A screen style of the user's own: the few choices a whole style is made from (texture/sheets/draw.rs `own_style`).
#[derive(Clone, PartialEq, Debug)]
pub struct OwnScreenStyle {
    pub colors: OwnColors,
    pub corners: Corners,
    pub font: FontName,
    /// How thick bars and sidebars are, 0.5 to 2 times the built-in style's.
    pub bar: f64,
}

/// A trim sheet's strips, top to bottom.
#[derive(Clone, PartialEq, Debug)]
pub struct TrimRecipe {
    pub strips: Vec<TrimStrip>,
    /// Px a foot.
    pub density: OrAuto,
    pub width_ft: OrAuto,
    /// As it was laid last. Where the strips are is worked out from it (texture/sheets/trim.rs `trim_layout`).
    pub px_per_ft: f64,
}

named! {
    /// A strip that repeats along U, or a row of displays and pictures laid once.
    pub enum StripKind { Band = "band", Pictures = "pictures" }
}

#[derive(Clone, PartialEq, Debug)]
pub struct TrimStrip {
    /// By which a face's strip is known when the sheet changes, never by its order or name.
    pub id: Text,
    pub name: Text,
    pub kind: StripKind,
    pub height_ft: f64,
    pub color: LayerColor,
    /// A grain or a weave that repeats, over the color and under the lines.
    pub picture: Option<StripPicture>,
    pub lines: Vec<TrimLine>,
    pub pattern: Option<TrimPattern>,
}

/// A picture that repeats along a strip and up it, in its own proportions. It is a layer file like a layer's own picture, so what loads,
/// saves, renames and copies those does it with this; its size is its own.
#[derive(Clone, PartialEq, Debug)]
pub struct StripPicture {
    pub file: Text,
    pub sha256: Option<Text>,
    /// How wide one repeat of it is.
    pub width_ft: f64,
}

named! {
    pub enum LineKind { Line = "line", Highlight = "highlight" }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct TrimLine {
    /// 0 the strip's bottom, 1 its top.
    pub at: f64,
    pub width_ft: f64,
    pub kind: LineKind,
    /// -1 black to 1 white, mixed with what is under it.
    pub tone: f64,
}

named! {
    pub enum PatternKind { Holes = "holes", Ribs = "ribs", Rivets = "rivets" }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct TrimPattern {
    pub kind: PatternKind,
    pub spacing_ft: f64,
    pub size_ft: f64,
    pub at: f64,
    pub tone: f64,
}

impl Recipe {
    pub fn kind(&self) -> LayerKind {
        match self {
            Recipe::Strips(_) => LayerKind::Strips,
            Recipe::Text(_) => LayerKind::Text,
            Recipe::Screen(_) => LayerKind::Screen,
        }
    }

    /// The box a text or a display lies in. Strips lie along the faces' UVs and have none.
    pub fn rect(&self) -> Option<PxRect> {
        match self {
            Recipe::Strips(_) => None,
            Recipe::Text(t) => Some(t.rect),
            Recipe::Screen(s) => Some(s.rect),
        }
    }

    /// The same with its box at `rect`; strips as they are.
    pub fn at_rect(&self, rect: PxRect) -> Recipe {
        match self {
            Recipe::Strips(_) => self.clone(),
            Recipe::Text(t) => Recipe::Text(TextRecipe { rect, ..t.clone() }),
            Recipe::Screen(s) => Recipe::Screen(ScreenRecipe { rect, ..s.clone() }),
        }
    }

    /// The colors it says as the layers' own: a text's and the strips'. A display's are its style's.
    pub fn colors(&self) -> Vec<&LayerColor> {
        match self {
            Recipe::Strips(t) => t.strips.iter().map(|s| &s.color).collect(),
            Recipe::Text(t) => vec![&t.color],
            Recipe::Screen(_) => vec![],
        }
    }

    /// The same with each of those colors through `f`.
    pub fn with_colors(&self, f: &dyn Fn(&LayerColor) -> LayerColor) -> Recipe {
        match self {
            Recipe::Strips(t) => Recipe::Strips(TrimRecipe { strips: t.strips.iter().map(|s| TrimStrip { color: f(&s.color), ..s.clone() }).collect(), ..t.clone() }),
            Recipe::Text(t) => Recipe::Text(TextRecipe { color: f(&t.color), ..t.clone() }),
            Recipe::Screen(_) => self.clone(),
        }
    }

    /// The pictures in its strips. Two strips may show one file.
    pub fn pictures(&self) -> impl Iterator<Item = &StripPicture> {
        let strips = if let Recipe::Strips(t) = self { &t.strips[..] } else { &[] };
        strips.iter().filter_map(|s| s.picture.as_ref())
    }

    /// The font it names itself. A display in an own style has that style's (`fonts_of`).
    pub fn font(&self) -> Option<&FontName> {
        if let Recipe::Text(t) = self { Some(&t.font) } else { None }
    }

    /// The same with each file it names (pictures, fonts) under the name and hash `to` gives; None when `to` changes none.
    pub(super) fn renamed(&self, to: &dyn Fn(&Text, Option<&Text>) -> Option<(Text, Option<Text>)>) -> Option<Recipe> {
        match self {
            Recipe::Strips(t) => {
                let mut t = t.clone();
                let mut changed = false;
                for p in t.strips.iter_mut().filter_map(|s| s.picture.as_mut()) {
                    if let Some((file, sha256)) = to(&p.file, p.sha256.as_ref()) {
                        (p.file, p.sha256, changed) = (file, sha256, true);
                    }
                }
                changed.then_some(Recipe::Strips(t))
            }
            Recipe::Text(t) => renamed_font(&t.font, to).map(|font| Recipe::Text(TextRecipe { font, ..t.clone() })),
            Recipe::Screen(_) => None,
        }
    }
}

/// A font under the name `to` gives its file. Its hash is what makes it that font, so a rename that says another one is of another file.
pub(super) fn renamed_font(f: &FontName, to: &dyn Fn(&Text, Option<&Text>) -> Option<(Text, Option<Text>)>) -> Option<FontName> {
    let FontName::File { file, sha256 } = f else { return None };
    let (file, hash) = to(file, Some(sha256))?;
    (hash.as_ref() == Some(sha256)).then(|| FontName::File { file, sha256: sha256.clone() })
}

/// The fonts layer `l` is drawn with: its text's, or its own style's.
pub fn fonts_of<'a>(entry: &'a SurfaceEntry, l: &'a PaintLayer) -> Option<&'a FontName> {
    match l.recipe.as_ref()? {
        Recipe::Screen(ScreenRecipe { style: StyleName::Own(name), .. }) => Some(&entry.screen_styles.as_ref()?.get(name)?.font),
        r => r.font(),
    }
}

/// A font file of the design's, as a recipe or an own style names it.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct FontFile {
    pub file: Text,
    pub sha256: Text,
}

/// The font files the entry names, each once: those of its layers, of its own styles, and of stacks kept as read. What a host reads
/// beside the design, saves with the layers and takes along with a copy.
pub fn font_files(entry: &SurfaceEntry) -> Vec<FontFile> {
    let mut out: Vec<FontFile> = vec![];
    let mut add = |f: FontFile| {
        if !out.contains(&f) {
            out.push(f);
        }
    };
    let mut named = |f: &FontName| {
        if let FontName::File { file, sha256 } = f {
            add(FontFile { file: file.clone(), sha256: sha256.clone() });
        }
    };
    let stacks = || entry.stacks.iter().flat_map(|s| s.values());
    stacks().flat_map(|s| &s.layers).filter_map(|l| l.recipe.as_ref()?.font()).for_each(&mut named);
    entry.screen_styles.iter().flat_map(|s| s.values()).for_each(|s| named(&s.font));
    for v in stacks().filter_map(|s| s.as_read.as_ref()) {
        walk(v, &mut |o| {
            let file = text(o.get("file")).filter(is_plain_font);
            if let Some((file, sha256)) = file.zip(read_hash(o.get("sha256"))) {
                add(FontFile { file, sha256 });
            }
            None
        });
    }
    out
}

/// Whether it names a font file directly in the textures folder, by a plain name.
pub fn is_plain_font(t: &Text) -> bool {
    plain_file(t, &[".ttf", ".otf"])
}

// ------------------------------------------------------------------ the marks and the lines

/// Lettering or a picture on the hull, by its Decal part. Where it is, is read from the part's own faces, never from here.
#[derive(Clone, PartialEq, Debug)]
pub struct MarkEntry {
    /// The texture it shows, by id. One the list no longer has makes the part an ordinary decal.
    pub texture: Text,
    /// The height of its capitals, or of a picture.
    pub cap_ft: f64,
    /// Laid over gentle bends, where the flat rule is set aside.
    pub over_bends: bool,
    /// The mark on the other side. Each of the two names the other.
    pub twin: Option<PartId>,
}

/// A network of panel lines, by its Decal part: what its strips are built from again when it is edited.
#[derive(Clone, PartialEq, Debug)]
pub struct LineNetwork {
    /// On the hull's skin, not lifted off it.
    pub points: Vec<Vec3>,
    /// Each a run of two or more of the points, by place.
    pub lines: Vec<Vec<u32>>,
    pub ink_ft: f64,
    pub opacity: f64,
    pub color: [u8; 3],
    /// The texture whose picture every strip shows, by id.
    pub bar: Text,
    /// The lines are built on the other side of this plane too, on the hull that is there. The points are those of one side.
    pub mirror: Option<(Axis, f64)>,
    /// How many stored faces the part had when its strips were built. Another number: somebody cut it by hand.
    pub faces: u32,
}

pub type Marks = IdMap<MarkEntry>;
pub type Lines = IdMap<LineNetwork>;

/// How near its mirror plane a point of a network counts as on it, ft.
pub const ON_MIRROR_FT: f64 = 1e-4;

impl LineNetwork {
    /// Both sides' points and lines, for building: without a mirror, its own. A point on the plane is one point of both, and what runs
    /// along the plane is there once.
    pub fn both_sides(&self) -> (Vec<Vec3>, Vec<Vec<u32>>) {
        let (mut points, mut lines) = (self.points.clone(), self.lines.clone());
        let Some((axis, at)) = self.mirror else { return (points, lines) };
        let k = axis as usize;
        let on = |i: u32| (self.points[i as usize][k] - at).abs() <= ON_MIRROR_FT;
        let twin: Vec<u32> = (0..self.points.len() as u32)
            .map(|i| {
                if on(i) {
                    return i;
                }
                let mut p = self.points[i as usize];
                p[k] = 2.0 * at - p[k];
                points.push(p);
                points.len() as u32 - 1
            })
            .collect();
        for l in &self.lines {
            let mut run: Vec<u32> = vec![];
            for w in l.windows(2) {
                if on(w[0]) && on(w[1]) {
                    lines.extend((run.len() > 1).then(|| std::mem::take(&mut run)));
                    run.clear();
                    continue;
                }
                if run.is_empty() {
                    run.push(twin[w[0] as usize]);
                }
                run.push(twin[w[1] as usize]);
            }
            lines.extend((run.len() > 1).then_some(run));
        }
        (points, lines)
    }

    /// A network whose part was moved whole by `m`. Where the mirror plane would be at a slant, both sides' points are its own from then
    /// on.
    pub fn moved_by(&self, m: &Mat4) -> LineNetwork {
        let plane = self.mirror.map(|(axis, at)| follow_plane(&LiveSymmetry { axis, at, keep_positive: true }, m));
        let (points, lines, mirror) = match plane {
            Some(None) => {
                let (points, lines) = self.both_sides();
                (points, lines, None)
            }
            plane => (self.points.clone(), self.lines.clone(), plane.flatten().map(|s| (s.axis, s.at))),
        };
        LineNetwork { points: points.iter().map(|p| apply_point(m, p)).collect(), lines, mirror, ink_ft: self.ink_ft * scale_of(m), ..self.clone() }
    }
}

/// How much larger `m` makes things: exactly 1 for a move, a turn or a mirror to within rounding, so those leave a size as it is.
fn scale_of(m: &Mat4) -> f64 {
    let s = determinant3(m).abs().cbrt();
    if (s - 1.0).abs() < 1e-9 { 1.0 } else { s }
}

/// The mark on part `id`.
pub fn mark_of(c: &Companion, id: PartId) -> Option<&MarkEntry> {
    c.surface.as_ref()?.marks.as_ref()?.get(&id)
}

/// The network of panel lines that part `id` is.
pub fn lines_of(c: &Companion, id: PartId) -> Option<&LineNetwork> {
    c.surface.as_ref()?.lines.as_ref()?.get(&id)
}

/// `e` with the mark of part `id` set, or taken away with None; and a twin that it names no longer, or a new one, told. `e` as it is
/// when that changes nothing.
pub fn with_mark(e: &SurfaceEntry, id: PartId, mark: Option<MarkEntry>) -> SurfaceEntry {
    let mut all = e.marks.as_deref().cloned().unwrap_or_default();
    let was = all.get(&id).and_then(|m| m.twin);
    let now = mark.as_ref().and_then(|m| m.twin);
    if let Some(old) = was.filter(|w| Some(*w) != now).and_then(|w| all.get_mut(&w)).filter(|m| m.twin == Some(id)) {
        old.twin = None;
    }
    if let Some(new) = now.and_then(|n| all.get_mut(&n)) {
        new.twin = Some(id);
    }
    match mark {
        Some(m) => all.insert(id, m),
        None => all.remove(&id),
    };
    with_marks(e, all)
}

fn with_marks(e: &SurfaceEntry, all: Marks) -> SurfaceEntry {
    SurfaceEntry { marks: some(all), ..e.clone() }
}

/// `e` with the network of part `id` set, or taken away with None.
pub fn with_lines(e: &SurfaceEntry, id: PartId, lines: Option<LineNetwork>) -> SurfaceEntry {
    let mut all = e.lines.as_deref().cloned().unwrap_or_default();
    match lines {
        Some(l) => all.insert(id, l),
        None => all.remove(&id),
    };
    SurfaceEntry { lines: some(all), ..e.clone() }
}

/// `e` with own screen style `name` set, or taken away with None.
pub fn with_screen_style(e: &SurfaceEntry, name: &Text, style: Option<OwnScreenStyle>) -> SurfaceEntry {
    let mut all = e.screen_styles.as_deref().cloned().unwrap_or_default();
    match style {
        Some(s) => all.insert(name.clone(), s),
        None => drop(all.remove(name)),
    }
    SurfaceEntry { screen_styles: (!all.is_empty()).then(|| Arc::new(all)), ..e.clone() }
}

fn some<T>(all: IdMap<T>) -> Option<Arc<IdMap<T>>> {
    (!all.is_empty()).then(|| Arc::new(all))
}

// ------------------------------------------------------------------ what follows an edit

/// `e` without what it says of the parts `gone`, or None when it says nothing of them. The twin of a mark that is gone is a mark alone.
pub(super) fn drop_sheet_parts(e: &SurfaceEntry, gone: &super::drop::Ids) -> Option<SurfaceEntry> {
    let names = |id: &PartId, m: &MarkEntry| gone.contains(id) || m.twin.is_some_and(|t| gone.contains(&t));
    let marks = e.marks.as_ref().filter(|all| all.iter().any(|(id, m)| names(id, m)));
    let lines = e.lines.as_ref().filter(|all| all.keys().any(|id| gone.contains(id)));
    if marks.is_none() && lines.is_none() {
        return None;
    }
    let mut next = e.clone();
    if let Some(all) = marks {
        let left = all.iter().filter(|(id, _)| !gone.contains(id));
        next.marks = some(left.map(|(id, m)| (*id, MarkEntry { twin: m.twin.filter(|t| !gone.contains(t)), ..m.clone() })).collect());
    }
    if let Some(all) = lines {
        next.lines = some(all.iter().filter(|(id, _)| !gone.contains(id)).map(|(id, l)| (*id, l.clone())).collect());
    }
    Some(next)
}

/// How a mark or a network went when the hull under it moved (build/hull/overlay_follow.rs).
#[derive(Clone, Debug)]
pub struct SheetMove {
    pub part: PartId,
    pub how: SheetWent,
}

#[derive(Clone, Debug)]
pub enum SheetWent {
    /// All the hull under it moved by one matrix, and its own corners with that.
    Whole(Mat4),
    /// These points of a network, by place, went here. The others stayed.
    Points(Vec<(u32, Vec3)>),
}

/// The companion with the marks and networks among `moves` where those say. `c` itself when that changes nothing.
pub fn move_sheets(c: &Arc<Companion>, moves: &[SheetMove]) -> Arc<Companion> {
    let Some(e) = c.surface.as_ref().filter(|_| !moves.is_empty()) else { return c.clone() };
    let mut marks = e.marks.as_deref().cloned().unwrap_or_default();
    let mut lines = e.lines.as_deref().cloned().unwrap_or_default();
    for SheetMove { part, how } in moves {
        match how {
            SheetWent::Whole(m) => {
                if let Some(k) = marks.get_mut(part) {
                    k.cap_ft *= scale_of(m);
                }
                if let Some(l) = lines.get_mut(part) {
                    *l = l.moved_by(m);
                }
            }
            SheetWent::Points(to) => {
                let Some(l) = lines.get_mut(part) else { continue };
                for (i, p) in to {
                    if let Some(x) = l.points.get_mut(*i as usize) {
                        *x = *p;
                    }
                }
            }
        }
    }
    if e.marks.as_deref().is_none_or(|was| *was == marks) && e.lines.as_deref().is_none_or(|was| *was == lines) {
        return c.clone();
    }
    let next = SurfaceEntry { marks: some(marks), lines: some(lines), ..(**e).clone() };
    Arc::new(Companion { surface: Some(Arc::new(next)), ..(**c).clone() })
}

/// The marks and networks of the parts `ids`, each moved whole by `m` with its part.
pub fn follow_sheets(c: &Arc<Companion>, ids: &[PartId], m: &Mat4) -> Arc<Companion> {
    let mut met = HashSet::new();
    let moves: Vec<SheetMove> = ids.iter().filter(|id| met.insert(**id)).filter(|id| mark_of(c, **id).is_some() || lines_of(c, **id).is_some()).map(|id| SheetMove { part: *id, how: SheetWent::Whole(*m) }).collect();
    move_sheets(c, &moves)
}

/// `e` with the marks and networks of whole copies: each of `copies` was made of all the faces of its `of`, and is a part of its own.
/// `old` is the entry before the edit. A copy has no twin.
pub(super) fn copy_sheets(e: &SurfaceEntry, old: &SurfaceEntry, copies: &[&MadeFrom]) -> Option<SurfaceEntry> {
    let mut next: Option<SurfaceEntry> = None;
    for x in copies {
        let one = SheetMove { part: x.new, how: SheetWent::Whole(x.m) };
        let SheetWent::Whole(m) = &one.how else { continue };
        if let Some(k) = old.marks.as_ref().and_then(|all| all.get(&x.of)) {
            let k = MarkEntry { cap_ft: k.cap_ft * scale_of(m), twin: None, ..k.clone() };
            next = Some(with_mark(next.as_ref().unwrap_or(e), x.new, Some(k)));
        }
        if let Some(l) = old.lines.as_ref().and_then(|all| all.get(&x.of)) {
            next = Some(with_lines(next.as_ref().unwrap_or(e), x.new, Some(l.moved_by(m))));
        }
    }
    next
}

// ------------------------------------------------------------------ reading

/// A name of a set, or why not.
fn known<T>(v: Option<&Value>, from: impl Fn(&str) -> Option<T>, why: &str) -> Result<T, String> {
    let name = if let Some(Value::Str(s)) = v { from(s) } else { None };
    name.ok_or_else(|| why.to_owned())
}

pub(crate) fn between(v: Option<&Value>, lo: f64, hi: f64) -> Option<f64> {
    num(v).filter(|x| (lo..=hi).contains(x)).map(|x| x + 0.0)
}

/// A key that may be left out.
fn may<T>(m: &Map, k: &str, f: impl FnOnce(&Value) -> Result<T, String>) -> Result<Option<T>, String> {
    match m.get(k) {
        None | Some(Value::Undef) => Ok(None),
        Some(v) => f(v).map(Some),
    }
}

/// Text with something besides spaces in it.
pub(crate) fn full(v: Option<&Value>) -> Option<Text> {
    text(v).filter(is_full)
}

fn is_full(t: &Text) -> bool {
    match t {
        Key::Str(s) => !s.chars().all(is_js_whitespace),
        Key::Wtf16(_) => true,
    }
}

pub(crate) fn rgb(v: Option<&Value>) -> Option<[u8; 3]> {
    let l = list(v).filter(|l| l.len() == 3)?;
    let mut out = [0; 3];
    for (o, x) in out.iter_mut().zip(l) {
        *o = is_int(Some(x), 0.0, 255.0)? as u8;
    }
    Some(out)
}

/// `v` as an object with none but `keys`, or `form`.
pub(crate) fn only<'a>(v: &'a Value, keys: &[&str], form: &str) -> Result<&'a Map, String> {
    let m = obj(v).ok_or(form)?;
    match m.iter().find(|(k, _)| !keys.iter().any(|n| k == n)) {
        Some((k, _)) => Err(format!("{form}, with no {}", quoted_key(k))),
        None => Ok(m),
    }
}

pub fn read_font(v: Option<&Value>) -> Result<FontName, String> {
    const WHAT: &str = "a font is 'lcars', 'sans' or { file, sha256 }, a font file in the textures folder";
    match v {
        Some(Value::Str(s)) if s == "lcars" => Ok(FontName::Lcars),
        Some(Value::Str(s)) if s == "sans" => Ok(FontName::Sans),
        Some(Value::Obj(m)) if !has_other_keys(m, &["file", "sha256"]) => {
            let file = text(m.get("file")).filter(is_plain_font).ok_or("a font file is a .ttf or .otf directly in the textures folder")?;
            Ok(FontName::File { file, sha256: read_hash(m.get("sha256")).ok_or("a font file's sha256 is 64 lower-case hex digits")? })
        }
        _ => Err(WHAT.to_owned()),
    }
}

/// A box. With `size`, it has to lie inside a sheet of that size.
pub fn read_rect(v: Option<&Value>, size: Option<[u16; 2]>) -> Result<PxRect, String> {
    let read = || {
        let l = list(v).filter(|l| l.len() == 4)?;
        let mut out = [0; 4];
        for (i, (o, x)) in out.iter_mut().zip(l).enumerate() {
            *o = is_int(Some(x), if i < 2 { 0.0 } else { 1.0 }, f64::from(IMAGE_WRITE_LIMIT_PX))? as u16;
        }
        Some(out)
    };
    let r = read().ok_or_else(|| format!("a box is [x, y, width, height], whole px, width and height from 1, each up to {IMAGE_WRITE_LIMIT_PX}"))?;
    match size {
        Some([w, h]) if u32::from(r[0]) + u32::from(r[2]) > u32::from(w) || u32::from(r[1]) + u32::from(r[3]) > u32::from(h) => {
            Err(format!("the box [{}, {}, {}, {}] reaches past the sheet, which is {w} x {h} px", r[0], r[1], r[2], r[3]))
        }
        _ => Ok(r),
    }
}

/// One line of 1 to 400 characters.
pub fn read_line_of_text(v: Option<&Value>) -> Result<Text, String> {
    let t = full(v).filter(|t| t.to_units().len() <= 400).ok_or("its text is up to 400 characters, not all of them spaces")?;
    if t.to_units().iter().any(|c| *c == 10 || *c == 13) { Err("its text is one line".to_owned()) } else { Ok(t) }
}

const TEXT_KEYS: [&str; 6] = ["text", "font", "color", "rect", "align", "hard"];

/// A text as the file and the api have it, or why it isn't one. With `size`, its box has to lie inside a sheet of that size.
pub fn read_text_recipe(v: &Value, size: Option<[u16; 2]>) -> Result<TextRecipe, String> {
    let m = only(v, &TEXT_KEYS, "a text is { text, font, color, rect, align, hard }")?;
    Ok(TextRecipe {
        text: read_line_of_text(m.get("text"))?,
        font: read_font(m.get("font"))?,
        color: read_layer_color(m.get("color"))?,
        rect: read_rect(m.get("rect"), size)?,
        align: known(m.get("align"), Align::from_name, "its align is 'left', 'center' or 'right'")?,
        hard: flag(m.get("hard")).ok_or("its hard is true or false")?,
    })
}

pub fn read_ship_outline(v: &Value) -> Result<ShipOutline, String> {
    const WHAT: &str = "its silhouette is { view, outline }: view 'top', 'side' or 'front', and outline polygons of 3 or more [x, y] points, each from 0 to 1 of a square round the outline, scaled so its longest side is 1";
    let m = only(v, &["view", "outline"], WHAT)?;
    let view = known(m.get("view"), OutlineView::from_name, WHAT)?;
    let point = |v: &Value| nums::<2>(Some(v)).filter(|p| p.iter().all(|x| (0.0..=1.0).contains(x)));
    let polygon = |v: &Value| list(Some(v)).filter(|l| l.len() >= 3)?.iter().map(point).collect::<Option<Vec<_>>>();
    let outline: Vec<Vec<[f64; 2]>> = list(m.get("outline")).filter(|l| !l.is_empty()).and_then(|l| l.iter().map(polygon).collect()).ok_or(WHAT)?;
    let n: usize = outline.iter().map(Vec::len).sum();
    if n > OUTLINE_MAX_POINTS {
        return Err(format!("its silhouette has {n} points; {OUTLINE_MAX_POINTS} is the most"));
    }
    let side = |k: usize| {
        let all = || outline.iter().flatten().map(|p| p[k]);
        all().fold(0.0, f64::max) - all().fold(1.0, f64::min)
    };
    // One with no polygon over a px² of the largest sheet fills nothing (texture/sheets/draw.rs `silhouette_image`).
    let fills = outline.iter().any(|p| crate::texture::sheets::draw::polygon_area(p) >= 1.0 / f64::from(IMAGE_WRITE_LIMIT_PX).powi(2));
    if fills && side(0).max(side(1)) >= 1.0 - OUTLINE_SLACK { Ok(ShipOutline { view, outline }) } else { Err(WHAT.to_owned()) }
}

const SCREEN_KEYS: [&str; 11] = ["rect", "layout", "style", "palette", "title", "labels", "values", "seed", "panelFt", "distanceFt", "silhouette"];

pub fn read_layout(v: Option<&Value>) -> Result<ScreenLayoutName, String> {
    let names = ScreenLayoutName::ALL.iter().map(|n| n.name()).collect::<Vec<_>>().join(", ");
    known(v, ScreenLayoutName::from_name, &format!("its layout is one of {names}"))
}

pub fn read_style_name(v: Option<&Value>) -> Result<StyleName, String> {
    let own = || full(obj(v?).filter(|m| m.len() == 1)?.get("own"));
    match v {
        Some(Value::Str(s)) if s == "lcars" => Ok(StyleName::Lcars),
        Some(Value::Str(s)) if s == "plain" => Ok(StyleName::Plain),
        _ => own().map(StyleName::Own).ok_or_else(|| "its style is 'lcars', 'plain' or { own }, the name of a style of your own".to_owned()),
    }
}

/// A display as the file and the api have it, or why it isn't one.
pub fn read_screen_recipe(v: &Value, size: Option<[u16; 2]>) -> Result<ScreenRecipe, String> {
    let m = only(v, &SCREEN_KEYS, "a display is { rect, layout, style, seed, panelFt, distanceFt, palette?, title?, labels?, values?, silhouette? }")?;
    let short = |v: &Value| full(Some(v)).filter(|t| t.to_units().len() <= 200);
    let texts = |k: &str| {
        may(m, k, |v| {
            let l = list(Some(v)).filter(|l| (1..=200).contains(&l.len())).and_then(|l| l.iter().map(short).collect());
            l.ok_or_else(|| format!("its {k} are 1 to 200 pieces of text, each up to 200 characters"))
        })
    };
    let feet = |k: &str| between(m.get(k), 0.01, 1000.0).ok_or("its panelFt and distanceFt are feet, above 0");
    Ok(ScreenRecipe {
        rect: read_rect(m.get("rect"), size)?,
        layout: read_layout(m.get("layout"))?,
        style: read_style_name(m.get("style"))?,
        palette: may(m, "palette", |v| full(Some(v)).ok_or_else(|| "its palette is the name of one of its style's palettes".to_owned()))?,
        title: may(m, "title", |v| short(v).ok_or_else(|| "its title is text of up to 200 characters".to_owned()))?,
        labels: texts("labels")?,
        values: texts("values")?,
        seed: is_int(m.get("seed"), f64::from(i32::MIN), f64::from(i32::MAX)).ok_or("its seed is a whole number")? + 0.0,
        panel_ft: feet("panelFt")?,
        distance_ft: feet("distanceFt")?,
        silhouette: may(m, "silhouette", read_ship_outline)?,
    })
}

/// An own screen style as the file and the api have it, or why it isn't one.
pub fn read_screen_style(v: &Value) -> Result<OwnScreenStyle, String> {
    let m = only(v, &["colors", "corners", "font", "bar"], "a screen style is { colors, corners, font, bar }")?;
    let c = only(m.get("colors").unwrap_or(&Value::Undef), &["background", "accents", "text", "ink", "dim"], "its colors are { background, accents, text, ink, dim }")?;
    let one = |k: &str| rgb(c.get(k)).ok_or("its background, text, ink and dim are each [r, g, b], whole numbers from 0 to 255");
    let accents: Option<Vec<[u8; 3]>> = list(c.get("accents")).filter(|l| (1..=16).contains(&l.len())).and_then(|l| l.iter().map(|x| rgb(Some(x))).collect());
    Ok(OwnScreenStyle {
        colors: OwnColors { background: one("background")?, accents: accents.ok_or("its accents are 1 to 16 colors, each [r, g, b]")?, text: one("text")?, ink: one("ink")?, dim: one("dim")? },
        corners: known(m.get("corners"), Corners::from_name, "its corners are 'square', 'round' or 'cut'")?,
        font: read_font(m.get("font"))?,
        bar: between(m.get("bar"), 0.5, 2.0).ok_or("its bar is 0.5 to 2, times the thickness of the built-in style's bars")?,
    })
}

/// 'auto' or a number above 0.
pub fn read_auto(v: Option<&Value>, why: &str) -> Result<OrAuto, String> {
    match v {
        Some(Value::Str(s)) if s == "auto" => Ok(OrAuto::Auto),
        v => between(v, 0.01, 10_000.0).map(OrAuto::Is).ok_or_else(|| why.to_owned()),
    }
}

/// The lines of a strip.
pub fn read_trim_lines(v: Option<&Value>) -> Result<Vec<TrimLine>, String> {
    let one = |v: &Value| {
        let m = obj(v).filter(|m| !has_other_keys(m, &["at", "widthFt", "kind", "tone"]))?;
        Some(TrimLine { at: between(m.get("at"), 0.0, 1.0)?, width_ft: between(m.get("widthFt"), 0.0001, 1000.0)?, kind: known(m.get("kind"), LineKind::from_name, "").ok()?, tone: between(m.get("tone"), -1.0, 1.0)? })
    };
    let l = list(v).filter(|l| l.len() <= 64).ok_or("a strip's lines are a list of up to 64")?;
    l.iter().map(one).collect::<Option<_>>().ok_or_else(|| "a strip's line is { at: 0 to 1, widthFt, kind: 'line' or 'highlight', tone: -1 to 1 }".to_owned())
}

pub fn read_trim_pattern(v: &Value) -> Result<TrimPattern, String> {
    let read = || {
        let m = obj(v).filter(|m| !has_other_keys(m, &["kind", "spacingFt", "sizeFt", "at", "tone"]))?;
        Some(TrimPattern {
            kind: known(m.get("kind"), PatternKind::from_name, "").ok()?,
            spacing_ft: between(m.get("spacingFt"), 0.001, 1000.0)?,
            size_ft: between(m.get("sizeFt"), 0.0001, 1000.0)?,
            at: between(m.get("at"), 0.0, 1.0)?,
            tone: between(m.get("tone"), -1.0, 1.0)?,
        })
    };
    read().ok_or_else(|| "a strip's pattern is { kind: 'holes', 'ribs' or 'rivets', spacingFt, sizeFt, at: 0 to 1, tone: -1 to 1 }".to_owned())
}

/// How wide a strip's picture may be laid.
pub fn read_picture_width(v: Option<&Value>) -> Result<f64, String> {
    between(v, 0.001, 1000.0).ok_or_else(|| "a strip's picture is as many feet wide as its widthFt says, above 0".to_owned())
}

fn read_strip_picture(v: &Value) -> Result<StripPicture, String> {
    let m = only(v, &["file", "sha256", "widthFt"], "a strip's picture is { file, sha256?, widthFt }")?;
    let file = text(m.get("file")).filter(|f| plain_file(f, &[".png"])).ok_or("a strip's picture is a PNG in the textures folder")?;
    let sha256 = may(m, "sha256", |v| read_hash(Some(v)).ok_or_else(|| "the checksum of a strip's picture is 64 lower-case hex digits".to_owned()))?;
    Ok(StripPicture { file, sha256, width_ft: read_picture_width(m.get("widthFt"))? })
}

pub fn read_strip_height(v: Option<&Value>) -> Result<f64, String> {
    between(v, 0.001, 1000.0).ok_or_else(|| "a strip's heightFt is feet above 0".to_owned())
}

pub fn read_strip_kind(v: Option<&Value>) -> Result<StripKind, String> {
    known(v, StripKind::from_name, "a strip's kind is 'band' or 'pictures'")
}

fn read_strip(v: &Value) -> Result<TrimStrip, String> {
    let m = only(v, &["id", "name", "kind", "heightFt", "color", "picture", "lines", "pattern"], "a strip is { id, name, kind, heightFt, color, picture?, lines, pattern? }")?;
    Ok(TrimStrip {
        id: full(m.get("id")).ok_or("each strip has an id of its own")?,
        name: text(m.get("name")).ok_or("a strip's name is text")?,
        kind: read_strip_kind(m.get("kind"))?,
        height_ft: read_strip_height(m.get("heightFt"))?,
        color: read_layer_color(m.get("color"))?,
        picture: may(m, "picture", read_strip_picture)?,
        lines: read_trim_lines(m.get("lines"))?,
        pattern: may(m, "pattern", read_trim_pattern)?,
    })
}

/// The most strips a trim sheet has.
pub const MAX_STRIPS: usize = 512;

/// A trim sheet's strips as the file has them, or why they aren't that.
pub fn read_trim_recipe(v: &Value) -> Result<TrimRecipe, String> {
    let m = only(v, &["strips", "density", "widthFt", "pxPerFt"], "a trim sheet is { strips, density, widthFt, pxPerFt }")?;
    let strips = list(m.get("strips")).filter(|l| l.len() <= MAX_STRIPS).ok_or_else(|| format!("its strips are a list of up to {MAX_STRIPS}"))?;
    let strips = strips.iter().map(read_strip).collect::<Result<Vec<_>, _>>()?;
    let mut ids = HashSet::new();
    if !strips.iter().all(|s| ids.insert(&s.id)) {
        return Err("each strip has an id of its own".to_owned());
    }
    Ok(TrimRecipe {
        density: read_auto(m.get("density"), "its density is 'auto' or px per foot above 0")?,
        width_ft: read_auto(m.get("widthFt"), "its widthFt is 'auto' or feet above 0")?,
        px_per_ft: between(m.get("pxPerFt"), 0.01, 10_000.0).ok_or("its pxPerFt is a number above 0")?,
        strips,
    })
}

/// The keys of a layer that hold a recipe.
pub(super) const RECIPE_KEYS: [(&str, LayerKind); 3] = [("strips", LayerKind::Strips), ("text", LayerKind::Text), ("screen", LayerKind::Screen)];

/// The recipe of a layer `m` of kind `kind`, None for a kind without one; or why it can't be used, as the end of a sentence about the
/// layer. `size` is the stack's, when that could be read.
pub(super) fn read_recipe(m: &Map, kind: LayerKind, size: Option<[u16; 2]>) -> Result<Option<Recipe>, String> {
    let given = |k: &str| m.get(k).filter(|v| **v != Value::Undef);
    if let Some((k, _)) = RECIPE_KEYS.iter().find(|(k, of)| *of != kind && given(k).is_some()) {
        return Err(format!("its kind has no {k}, and this one does"));
    }
    let Some((k, _)) = RECIPE_KEYS.iter().find(|(_, of)| *of == kind) else { return Ok(None) };
    let v = given(k).unwrap_or(&Value::Undef);
    let read = match kind {
        LayerKind::Strips => read_trim_recipe(v).map(Recipe::Strips),
        LayerKind::Text => read_text_recipe(v, size).map(Recipe::Text),
        _ => read_screen_recipe(v, size).map(Recipe::Screen),
    };
    let what = match kind {
        LayerKind::Strips => "trim strips",
        LayerKind::Text => "text",
        _ => "display",
    };
    read.map(Some).map_err(|why| format!("its {what} can't be read: {why}"))
}

const AXES: [(&str, Axis); 3] = [("x", Axis::X), ("y", Axis::Y), ("z", Axis::Z)];

/// A mirror plane, square to an axis.
pub(crate) fn read_plane(v: &Value) -> Result<(Axis, f64), String> {
    let read = || {
        let m = obj(v).filter(|m| !has_other_keys(m, &["axis", "at"]))?;
        Some((super::given::one_of(m.get("axis"), &AXES)?, num(m.get("at"))?))
    };
    read().ok_or_else(|| "its mirror is { axis: 'x', 'y' or 'z', at }, at in feet".to_owned())
}

pub fn read_mark(v: &Value) -> Result<MarkEntry, String> {
    let m = only(v, &["texture", "capFt", "overBends", "twin"], "a mark is { texture, capFt, overBends?, twin? }")?;
    Ok(MarkEntry {
        texture: full(m.get("texture")).ok_or("a mark's texture is the id of a texture of the list")?,
        cap_ft: between(m.get("capFt"), 0.001, 1000.0).ok_or("a mark's capFt is feet above 0")?,
        over_bends: may(m, "overBends", |v| flag(Some(v)).ok_or_else(|| "a mark's overBends is true or false".to_owned()))?.unwrap_or(false),
        twin: may(m, "twin", |v| id(Some(v)).ok_or_else(|| "a mark's twin is a part id".to_owned()))?,
    })
}

/// The most points a network has.
pub const MAX_LINE_POINTS: usize = 100_000;

pub fn read_lines(v: &Value) -> Result<LineNetwork, String> {
    let m = only(v, &["points", "lines", "inkFt", "opacity", "color", "bar", "mirror", "faces"], "a line network is { points, lines, inkFt, opacity, color, bar, mirror?, faces }")?;
    let points: Vec<Vec3> = list(m.get("points")).filter(|l| l.len() <= MAX_LINE_POINTS).and_then(|l| l.iter().map(|p| nums::<3>(Some(p))).collect()).ok_or("its points are [x, y, z] in feet")?;
    let last = points.len() as f64 - 1.0;
    let run = |v: &Value| list(Some(v)).filter(|l| l.len() >= 2)?.iter().map(|i| is_int(Some(i), 0.0, last).map(|i| i as u32)).collect::<Option<Vec<u32>>>();
    Ok(LineNetwork {
        lines: list(m.get("lines")).and_then(|l| l.iter().map(run).collect()).ok_or("its lines are runs of two or more of its points, by place")?,
        points,
        ink_ft: between(m.get("inkFt"), 0.0001, 100.0).ok_or("its inkFt is feet above 0")?,
        opacity: between(m.get("opacity"), 0.0, 1.0).ok_or("its opacity is 0 to 1")?,
        color: rgb(m.get("color")).ok_or("its color is [r, g, b]")?,
        bar: text(m.get("bar")).ok_or("its bar is text")?,
        mirror: may(m, "mirror", read_plane)?,
        faces: is_int(m.get("faces"), 0.0, 10_000_000.0).ok_or("its faces is a count")? as u32,
    })
}

/// What the entry's `marks`, `lines` and `screenStyles` gave.
#[derive(Default)]
pub(super) struct ReadSheets {
    pub marks: Option<Arc<Marks>>,
    pub lines: Option<Arc<Lines>>,
    pub screen_styles: Option<Arc<Rec<OwnScreenStyle>>>,
    /// What couldn't be used, by the entry's key: it goes back there as it was read.
    pub kept: Vec<(&'static str, Value)>,
}

/// The entry's keys that are read here.
pub(super) const SHEET_KEYS: [&str; 3] = ["marks", "lines", "screenStyles"];

/// The records of `m[key]` that `one` reads, by key; the others in `kept`, with a notice that names them.
fn records<K, T>(m: &Map, key: &'static str, (a, many): (&str, &str), of: impl Fn(&Key) -> Option<K>, one: impl Fn(&Value) -> Result<T, String>, kept: &mut Vec<(&'static str, Value)>, notices: &mut Vec<String>) -> Vec<(K, T)> {
    let raw = match m.get(key) {
        None | Some(Value::Undef) => return vec![],
        Some(Value::Obj(raw)) => raw,
        Some(v) => {
            notices.push(format!("The {many} can't be read. They are kept in the file as they are."));
            kept.push((key, v.clone()));
            return vec![];
        }
    };
    let (mut good, mut bad, mut first) = (vec![], Map::new(), None);
    for (k, v) in raw.iter() {
        match of(k).ok_or_else(|| "its key is of another kind".to_owned()).and_then(|k| Ok((k, one(v)?))) {
            Ok(x) => good.push(x),
            Err(why) => {
                first.get_or_insert(why);
                bad.insert_key(k.clone(), v.clone());
            }
        }
    }
    if let Some(why) = first {
        let names = bad.iter().map(|(k, _)| quoted_key(k)).collect::<Vec<_>>().join(", ");
        let (what, are) = if bad.len() == 1 { (format!("The {a}"), "It is") } else { (format!("{} {many}", bad.len()), "They are") };
        notices.push(format!("{what} {names} can't be used: {why}. {are} kept in the file as read."));
        kept.push((key, Value::Obj(bad)));
    }
    good
}

pub(super) fn read_sheets(m: &Map, notices: &mut Vec<String>) -> ReadSheets {
    let mut out = ReadSheets::default();
    let kept = &mut out.kept;
    let mut marks: Marks = records(m, "marks", ("mark", "marks"), id_key, read_mark, kept, notices).into_iter().collect();
    // Each of two twins names the other; a twin that doesn't is none.
    let mutual: Vec<PartId> = marks.iter().filter(|(id, k)| k.twin.is_some_and(|t| t != **id && marks.get(&t).is_some_and(|x| x.twin == Some(**id)))).map(|(id, _)| *id).collect();
    marks.iter_mut().filter(|(id, _)| !mutual.contains(id)).for_each(|(_, k)| k.twin = None);
    let lines: Lines = records(m, "lines", ("panel line network", "panel line networks"), id_key, read_lines, kept, notices).into_iter().collect();
    let name = |k: &Key| (is_full(k) && k.to_units().len() <= 80).then(|| k.clone());
    let styles: Rec<OwnScreenStyle> = records(m, "screenStyles", ("screen style", "screen styles"), name, read_screen_style, kept, notices).into_iter().collect();
    (out.marks, out.lines) = (some(marks), some(lines));
    out.screen_styles = (!styles.is_empty()).then(|| Arc::new(styles));
    out
}

/// What the companion file holds under `key` ('marks', 'lines', 'screenStyles', 'colors') that isn't a set of records at all. An edit
/// that would write a first one there refuses, or its own would take that value's place.
pub fn unread_whole<'a>(c: &'a Companion, key: &str) -> Option<&'a Value> {
    c.unused.as_ref()?.surface_keys.as_ref()?.get(key).filter(|v| obj(v).is_none())
}

// ------------------------------------------------------------------ writing

pub fn write_font(f: &FontName) -> Value {
    match f {
        FontName::Lcars => super::given::str_value("lcars"),
        FontName::Sans => super::given::str_value("sans"),
        FontName::File { file, sha256 } => Out::new().put("file", text_value(file)).put("sha256", text_value(sha256)).done(),
    }
}

fn name(s: &'static str) -> Value {
    super::given::str_value(s)
}
fn n(x: f64) -> Value {
    Value::Num(x)
}
fn wide(x: &[u16]) -> Value {
    num_list(&x.iter().map(|x| f64::from(*x)).collect::<Vec<_>>())
}
fn bytes(x: &[u8; 3]) -> Value {
    num_list(&x.map(f64::from))
}
fn auto(x: OrAuto) -> Value {
    match x {
        OrAuto::Auto => name("auto"),
        OrAuto::Is(x) => n(x),
    }
}

pub fn write_text_recipe(t: &TextRecipe) -> Value {
    Out::new()
        .put("text", text_value(&t.text))
        .put("font", write_font(&t.font))
        .put("color", write_layer_color(&t.color))
        .put("rect", wide(&t.rect))
        .put("align", name(t.align.name()))
        .put("hard", Value::Bool(t.hard))
        .done()
}

pub fn write_ship_outline(s: &ShipOutline) -> Value {
    let polygon = |p: &Vec<[f64; 2]>| Value::List(p.iter().map(|x| num_list(x)).collect());
    Out::new().put("view", name(s.view.name())).put("outline", Value::List(s.outline.iter().map(polygon).collect())).done()
}

pub fn write_screen_recipe(s: &ScreenRecipe) -> Value {
    let style = match &s.style {
        StyleName::Lcars => name("lcars"),
        StyleName::Plain => name("plain"),
        StyleName::Own(own) => Out::new().put("own", text_value(own)).done(),
    };
    let texts = |l: &Option<Vec<Text>>| l.as_ref().map(|l| super::given::text_list(l));
    Out::new()
        .put("rect", wide(&s.rect))
        .put("layout", name(s.layout.name()))
        .put("style", style)
        .maybe("palette", s.palette.as_ref().map(text_value))
        .maybe("title", s.title.as_ref().map(text_value))
        .maybe("labels", texts(&s.labels))
        .maybe("values", texts(&s.values))
        .put("seed", n(s.seed))
        .put("panelFt", n(s.panel_ft))
        .put("distanceFt", n(s.distance_ft))
        .maybe("silhouette", s.silhouette.as_ref().map(write_ship_outline))
        .done()
}

pub fn write_screen_style(s: &OwnScreenStyle) -> Value {
    let c = &s.colors;
    let colors = Out::new()
        .put("background", bytes(&c.background))
        .put("accents", Value::List(c.accents.iter().map(bytes).collect()))
        .put("text", bytes(&c.text))
        .put("ink", bytes(&c.ink))
        .put("dim", bytes(&c.dim))
        .done();
    Out::new().put("colors", colors).put("corners", name(s.corners.name())).put("font", write_font(&s.font)).put("bar", n(s.bar)).done()
}

fn write_strip(s: &TrimStrip) -> Value {
    let line = |l: &TrimLine| Out::new().put("at", n(l.at)).put("widthFt", n(l.width_ft)).put("kind", name(l.kind.name())).put("tone", n(l.tone)).done();
    let pattern = |p: &TrimPattern| Out::new().put("kind", name(p.kind.name())).put("spacingFt", n(p.spacing_ft)).put("sizeFt", n(p.size_ft)).put("at", n(p.at)).put("tone", n(p.tone)).done();
    let picture = |p: &StripPicture| Out::new().put("file", text_value(&p.file)).maybe("sha256", p.sha256.as_ref().map(text_value)).put("widthFt", n(p.width_ft)).done();
    Out::new()
        .put("id", text_value(&s.id))
        .put("name", text_value(&s.name))
        .put("kind", name(s.kind.name()))
        .put("heightFt", n(s.height_ft))
        .put("color", write_layer_color(&s.color))
        .maybe("picture", s.picture.as_ref().map(picture))
        .put("lines", Value::List(s.lines.iter().map(line).collect()))
        .maybe("pattern", s.pattern.as_ref().map(pattern))
        .done()
}

pub fn write_trim_recipe(t: &TrimRecipe) -> Value {
    Out::new().put("strips", Value::List(t.strips.iter().map(write_strip).collect())).put("density", auto(t.density)).put("widthFt", auto(t.width_ft)).put("pxPerFt", n(t.px_per_ft)).done()
}

/// The key of a recipe in its layer, and its value there.
pub fn write_recipe(r: &Recipe) -> (&'static str, Value) {
    match r {
        Recipe::Strips(t) => ("strips", write_trim_recipe(t)),
        Recipe::Text(t) => ("text", write_text_recipe(t)),
        Recipe::Screen(s) => ("screen", write_screen_recipe(s)),
    }
}

pub fn write_mark(m: &MarkEntry) -> Value {
    Out::new()
        .put("texture", text_value(&m.texture))
        .put("capFt", n(m.cap_ft))
        .maybe("overBends", m.over_bends.then_some(Value::Bool(true)))
        .maybe("twin", m.twin.map(|t| n(f64::from(t.0))))
        .done()
}

pub fn write_lines(l: &LineNetwork) -> Value {
    let run = |r: &Vec<u32>| num_list(&r.iter().map(|i| f64::from(*i)).collect::<Vec<_>>());
    let mirror = l.mirror.map(|(axis, at)| Out::new().put("axis", super::given::word(axis, &AXES)).put("at", n(at)).done());
    Out::new()
        .put("points", Value::List(l.points.iter().map(|p| num_list(p)).collect()))
        .put("lines", Value::List(l.lines.iter().map(run).collect()))
        .put("inkFt", n(l.ink_ft))
        .put("opacity", n(l.opacity))
        .put("color", bytes(&l.color))
        .put("bar", text_value(&l.bar))
        .maybe("mirror", mirror)
        .put("faces", n(f64::from(l.faces)))
        .done()
}

/// The entry's `marks`, `lines` and `screenStyles` over what a read couldn't use of each; nothing for one the entry has none of.
pub(super) fn written_sheets(e: &SurfaceEntry, extra: Option<&Map>) -> [(&'static str, Option<Value>); 3] {
    let kept = |k: &str| extra.and_then(|x| x.get(k)).and_then(obj);
    let marks = e.marks.as_ref().filter(|m| !m.is_empty()).map(|m| Value::Obj(super::given::id_record(kept("marks"), m, write_mark)));
    let lines = e.lines.as_ref().filter(|m| !m.is_empty()).map(|m| Value::Obj(super::given::id_record(kept("lines"), m, write_lines)));
    let styles = e.screen_styles.as_ref().filter(|m| !m.is_empty()).map(|m| Value::Obj(super::given::record(kept("screenStyles"), m, write_screen_style)));
    [("marks", marks), ("lines", lines), ("screenStyles", styles)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::companion::index::ReadCompanionO;
    use crate::companion::text::{read as read_text, write};
    use crate::companion::{Blend, PaintStack, SurfaceTexture, Depth, TextureSource};
    use crate::model::mat4::{rotation, scaling, translation};

    fn hash() -> Text {
        "ab".repeat(32).into()
    }
    fn layer(id: &str, recipe: Recipe) -> PaintLayer {
        PaintLayer { id: id.into(), name: id.into(), kind: recipe.kind(), visible: true, opacity: 1.0, blend: Blend::Normal, mask: None, file: None, sha256: None, fill: None, recipe: Some(recipe), extra: None }
    }
    fn strips() -> Recipe {
        let strip = |id: &str, picture| TrimStrip { id: id.into(), name: "Wall".into(), kind: StripKind::Band, height_ft: 2.0, color: LayerColor::Name("Hull".into()), picture, lines: vec![TrimLine { at: 0.5, width_ft: 0.03, kind: LineKind::Highlight, tone: 0.25 }], pattern: Some(TrimPattern { kind: PatternKind::Rivets, spacing_ft: 0.5, size_ft: 0.05, at: 0.9, tone: -0.35 }) };
        let grain = StripPicture { file: "textures/grain-layer-1.png".into(), sha256: Some(hash()), width_ft: 1.5 };
        Recipe::Strips(TrimRecipe { strips: vec![strip("s1", None), strip("s2", Some(grain))], density: OrAuto::Auto, width_ft: OrAuto::Is(4.0), px_per_ft: 32.0 })
    }
    fn text_in(font: FontName) -> Recipe {
        Recipe::Text(TextRecipe { text: "NCC-1701".into(), font, color: LayerColor::Rgba([255, 255, 255, 255]), rect: [0, 0, 300, 100], align: Align::Center, hard: true })
    }
    fn display() -> Recipe {
        let outline = vec![vec![[0.0, 0.0], [1.0, 0.0], [1.0, 0.5]]];
        Recipe::Screen(ScreenRecipe { rect: [0, 100, 300, 200], layout: ScreenLayoutName::Schematic, style: StyleName::Own("Mine".into()), palette: None, title: Some("Ship".into()), labels: None, values: None, seed: 7.0, panel_ft: 0.75, distance_ft: 3.5, silhouette: Some(ShipOutline { view: OutlineView::Top, outline }) })
    }
    fn network() -> LineNetwork {
        LineNetwork { points: vec![[0.0, 0.0, 1.0], [2.0, 0.0, 1.0], [2.0, 3.0, 1.0]], lines: vec![vec![0, 1, 2]], ink_ft: 0.03, opacity: 0.25, color: [0; 3], bar: "tex-2".into(), mirror: Some((Axis::X, 0.0)), faces: 12 }
    }
    fn mark(twin: Option<u16>) -> MarkEntry {
        MarkEntry { texture: "tex-1".into(), cap_ft: 1.0, over_bends: false, twin: twin.map(PartId) }
    }
    fn entry() -> SurfaceEntry {
        let font = FontName::File { file: "textures/Plate.ttf".into(), sha256: hash() };
        let stack = PaintStack { size: [300, 700], layers: vec![layer("layer-1", strips()), layer("layer-2", text_in(font)), layer("layer-3", display())], committed: None, planned_bytes: None, as_read: None, extra: None };
        let sheet = SurfaceTexture { id: "tex-1".into(), name: "Sheet".into(), source: TextureSource::Stack("stack-1".into()), depth: Depth::Auto, dither: false, repeats: true, place: None, crop: None, source_hash: None, pictures: None, game: None, from: None, trim: None, no_source: false, extra: None };
        let style = OwnScreenStyle { colors: OwnColors { background: [0; 3], accents: vec![[255, 153, 0]], text: [255; 3], ink: [0; 3], dim: [90; 3] }, corners: Corners::Cut, font: FontName::Sans, bar: 1.5 };
        SurfaceEntry {
            textures: Arc::new(vec![sheet]),
            pins: Arc::new(vec![0, 1]),
            stacks: Some(Arc::new([("stack-1".into(), Arc::new(stack))].into_iter().collect())),
            marks: some([(PartId(4), mark(Some(5))), (PartId(5), mark(Some(4)))].into()),
            lines: some([(PartId(9), network())].into()),
            screen_styles: Some(Arc::new([("Mine".into(), style)].into_iter().collect())),
            ..SurfaceEntry::default()
        }
    }
    fn ship(e: SurfaceEntry) -> Arc<Companion> {
        Arc::new(Companion { surface: Some(Arc::new(e)), ..Companion::default() })
    }

    #[test]
    fn every_record_is_read_as_it_was_written_and_a_ship_without_them_has_no_key() {
        let e = entry();
        let written = write(&ship(e.clone()), None);
        let r = read_text(&written, &ReadCompanionO::default());
        let s = r.companion.surface.as_ref().unwrap();
        assert!(r.warnings.is_empty() && s.marks == e.marks && s.lines == e.lines && s.screen_styles == e.screen_styles);
        let recipes = |e: &SurfaceEntry| e.stacks.as_ref().unwrap().values().flat_map(|s| s.layers.iter().map(|l| l.recipe.clone())).collect::<Vec<_>>();
        assert_eq!(recipes(s), recipes(&e));
        assert_eq!(write(&r.companion, None), written);
        let bare = write(&ship(SurfaceEntry { stacks: None, marks: None, lines: None, screen_styles: None, ..e }), None);
        assert!(!["marks", "\"lines\"", "screenStyles", "\"from\""].iter().any(|k| bare.contains(k)));
    }

    #[test]
    fn what_cant_be_read_is_kept_as_it_was() {
        let text = write(&ship(entry()), None).replace("\"capFt\": 1", "\"capFt\": -1").replace("\"align\": \"center\"", "\"align\": \"center\", \"curve\": 3");
        let r = read_text(&text, &ReadCompanionO::default());
        let s = r.companion.surface.as_ref().unwrap();
        assert!(s.marks.is_none() && s.lines.is_some() && s.stacks.as_ref().unwrap().values().all(|s| s.as_read.is_some()));
        let again = write(&r.companion, None);
        assert!(again.contains("\"capFt\": -1") && again.contains("\"curve\": 3"));
    }

    #[test]
    fn the_files_of_recipes_are_named_and_renamed() {
        let e = entry();
        assert_eq!(font_files(&e), [FontFile { file: "textures/Plate.ttf".into(), sha256: hash() }]);
        let to = |f: &Text, h: Option<&Text>| (*f != "textures/x.png").then(|| (Text::from("textures/x.png"), h.cloned()));
        let Some(Recipe::Strips(t)) = strips().renamed(&to) else { panic!("not renamed") };
        assert_eq!(t.strips[1].picture.as_ref().unwrap().file, "textures/x.png");
        assert!(Recipe::Strips(t).renamed(&to).is_none());
    }

    #[test]
    fn a_moved_network_takes_its_points_and_plane_along_and_ends_the_mirror_at_a_slant() {
        let c = ship(entry());
        let l = |c: &Arc<Companion>| lines_of(c, PartId(9)).unwrap().clone();
        let moved = l(&follow_sheets(&c, &[PartId(9)], &translation(&[5.0, 0.0, 0.0])));
        assert!(moved.points[1] == [7.0, 0.0, 1.0] && moved.mirror == Some((Axis::X, 5.0)) && moved.ink_ft == 0.03);
        assert_eq!(l(&follow_sheets(&c, &[PartId(9)], &scaling(&[2.0; 3]))).ink_ft, 0.06);
        // The point on the plane is one of both sides'.
        let turned = l(&follow_sheets(&c, &[PartId(9)], &rotation(&[0.0, 0.0, 1.0], 30.0).unwrap()));
        assert!(turned.mirror.is_none() && turned.points.len() == 5 && turned.lines == [vec![0, 1, 2], vec![0, 3, 4]]);
        assert!(Arc::ptr_eq(&follow_sheets(&c, &[PartId(40)], &scaling(&[2.0; 3])), &c));
    }

    #[test]
    fn what_runs_along_the_mirror_plane_is_there_once() {
        let l = LineNetwork { points: vec![[1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 4.0, 0.0], [1.0, 4.0, 0.0]], lines: vec![vec![0, 1, 2, 3]], ..network() };
        let (points, lines) = l.both_sides();
        assert_eq!((points.len(), lines), (6, vec![vec![0, 1, 2, 3], vec![4, 1], vec![2, 5]]));
    }

    #[test]
    fn a_copy_has_no_twin_and_a_mark_that_is_left_alone_has_none_either() {
        let e = entry();
        let copy = MadeFrom { new: PartId(20), of: PartId(4), m: translation(&[0.0, 1.0, 0.0]) };
        let with = copy_sheets(&e, &e, &[&copy]).unwrap();
        let of = |e: &SurfaceEntry, id: u16| e.marks.as_ref().unwrap().get(&PartId(id)).cloned();
        assert!(of(&with, 20) == Some(mark(None)) && of(&with, 5) == Some(mark(Some(4))));
        let left = drop_sheet_parts(&with, &[PartId(4), PartId(9)].into()).unwrap();
        assert!(of(&left, 4).is_none() && of(&left, 5) == Some(mark(None)) && left.lines.is_none());
        assert!(drop_sheet_parts(&left, &[PartId(9)].into()).is_none());
    }
}
