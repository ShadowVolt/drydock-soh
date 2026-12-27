// SPDX-License-Identifier: MIT
//! A library's sheets with their layers: recipes, colors, own styles, and the marks and panel lines of the parts that came. pictures.rs
//! brings the pictures onto the palette; here the textures that hold a sheet's picture become that sheet, painted in the same layers, so
//! that the user edits it as one made here. A saved room and a paste from another design take theirs along in the same way.
//!
//! **What comes is the layers, not only the picture.** Files get names of their own here and are written by the next save, as any new
//! layer is: nothing of the library names a file for Drydock to write. A color or a style whose name means something else here gets
//! another name. What a layer says of the library's own faces (a mask by faces or by shape, a gradient in feet) is worked out there and
//! comes as pixels: here those faces are other parts, in several copies, or not placed at all.
//!
//! **How a sheet is known again.** `SurfaceTexture.from` has the library's id, the texture's there, and the stamp the layers had when
//! they came. The same stamp here now: nobody changed it here. The same stamp in the library now: nothing is new there. Which faces were
//! laid for which strips is kept with the picture they show (`LibraryPicture.strips`), for props are updated one by one and each may have
//! been read from another state of the library.
//!
//! **Update Props** (`renew`), by sheet:
//! | in the library | here | |
//! |---|---|---|
//! | as it came | either | the sheet here is used |
//! | changed | as it came, and every prop on it can be updated | replaced in place, in the same slot, and all those props are updated |
//! | changed | as it came, and some prop on it can't | the library's comes beside it |
//! | changed | changed | both are kept, the library's beside it; with no slot for it, its props stay as they are |

use crate::build::kit::has_image;
use crate::build::pictures::{faces_on, hash_of, reach, PAST_EDGE_PX};
use crate::companion::drawings::carry_drawings;
use crate::companion::surface::surface_of;
use crate::companion::surface_paint::{files_named, lower, new_layer_file, stack_at, stack_files, with_stack};
use crate::companion::surface_sheets::{
    follow_sheets, font_files, lines_of, mark_of, unread_whole, with_lines, with_mark, with_screen_style, FontName, LineNetwork, MarkEntry, OwnScreenStyle, Recipe, ScreenRecipe, StyleName, TextRecipe, TrimRecipe,
    TrimStrip,
};
use crate::companion::surface_trim::{unread_trim, TrimBands};
use crate::companion::{Companion, IdMap, LayerColor, LayerFill, LayerKind, LayerMask, LibraryPicture, PaintLayer, PaintStack, Raster, Rec, SheetFrom, SurfaceEntry, SurfaceTexture, Text, TexturePlace, TextureSource, UvLayer};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::header::{Slot, Stored};
use crate::format::parts::{Part, PartId};
use crate::interior::canopy::carry_windows;
use crate::js::map::JsSet;
use crate::model::mat4::Mat4;
use crate::planned::Makers;
use crate::texture::image::{png_size, Image};
use crate::texture::paint::commit::{after_drawing, draw_sheet, DrawSheetO};
use crate::texture::paint::flatten::{color_names_in, laid_layers, pixel_trouble, reads_faces};
use crate::texture::paint::fresh::next_stack_id;
use crate::texture::paint::raster::raster_of;
use crate::texture::paint::stamp::{commit_mark, mark_committed, stack_stamp};
use crate::texture::sheets::trim::relay_faces;
use crate::texture::source_crop::cut;
use crate::texture::surface_state::{place_is_stale, with_entry, write_faces};
use crate::texture::uv_edits::{moved_pins, LaidFace};
use crate::wire::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// A sheet painted in layers that parts of another design show.
pub struct Sheet {
    /// The texture as that design has it.
    pub texture: SurfaceTexture,
    pub slot: u8,
    /// Its slot's image there: the hash, the size, and the part of it that is this sheet, x, y, w, h.
    pub sha256: Text,
    pub size: [u16; 2],
    pub rect: [u16; 4],
    /// Its layers with nothing in them that speaks of that design's parts.
    stack: Arc<PaintStack>,
    stamp: Text,
    /// Its picture was drawn from these layers as they are.
    drawn: bool,
}

impl Sheet {
    pub fn is_whole(&self) -> bool {
        self.rect == [0, 0, self.size[0], self.size[1]]
    }

    /// The box of a face, [x0, y0, x1, y1] in the image's px, is on it. A face that repeats the image is on a sheet that is all of it.
    pub(crate) fn holds(&self, b: &[f64; 4], repeats: bool) -> bool {
        let [x, y, w, h] = self.rect.map(f64::from);
        self.is_whole() || !repeats && b[0] >= x - PAST_EDGE_PX && b[1] >= y - PAST_EDGE_PX && b[2] <= x + w + PAST_EDGE_PX && b[3] <= y + h + PAST_EDGE_PX
    }

    /// How a texture that is this sheet's picture is known by it.
    pub(crate) fn picture(&self) -> LibraryPicture {
        LibraryPicture { sha256: self.sha256.clone(), size: self.size, rect: self.rect, at: [0, 0], to: None, sheet: None, strips: strips_of(&self.stack).map(|s| Arc::new(bare(s))) }
    }

    fn is(&self, p: &LibraryPicture) -> bool {
        p.sha256 == self.sha256 && p.rect == self.rect && p.at == [0, 0]
    }
}

/// A finished picture with strips that parts of another design show.
struct Marked {
    slot: u8,
    /// Its slot's image there.
    sha256: Text,
    trim: Arc<TrimBands>,
}

/// The sheets that some parts of another design show.
pub struct Sheets {
    /// That design's own id, when it is a library.
    library: Option<Text>,
    design: Arc<Design>,
    companion: Arc<Companion>,
    /// Its texture list, with the pixels made here among its layers' own.
    entry: Arc<SurfaceEntry>,
    pub all: Vec<Sheet>,
    marked: Vec<Marked>,
    /// What the user should know of those that don't come as they are there.
    pub notes: Vec<String>,
}

/// The strips of a trim sheet's layers, the lowest when there are several.
pub(crate) fn strips_of(s: &PaintStack) -> Option<&TrimRecipe> {
    s.layers.iter().find_map(|l| if let Some(Recipe::Strips(t)) = &l.recipe { Some(t) } else { None })
}

/// The strips less what doesn't move a face.
fn bare(t: &TrimRecipe) -> TrimRecipe {
    let strips = t.strips.iter().map(|s| TrimStrip { name: Text::from(""), color: LayerColor::Rgba([0; 4]), lines: vec![], ..s.clone() });
    TrimRecipe { strips: strips.collect(), ..t.clone() }
}

fn image_in(d: &Design, slot: u16) -> Option<&Stored> {
    d.head.header.slots.get(usize::from(slot)).filter(|s| has_image(s)).and_then(|s: &Slot| s.image.as_ref())
}

/// Every design color its layers name.
fn colors_in(s: &PaintStack) -> Vec<Text> {
    let recipes = s.layers.iter().filter_map(|l| l.recipe.as_ref()).flat_map(Recipe::colors);
    let named = recipes.filter_map(|c| if let LayerColor::Name(n) = c { Some(n.clone()) } else { None });
    s.layers.iter().flat_map(|l| color_names_in(l.fill.as_ref())).chain(named).collect()
}

/// The own style a layer is drawn in.
fn style_in(l: &PaintLayer) -> Option<&Text> {
    if let Some(Recipe::Screen(ScreenRecipe { style: StyleName::Own(n), .. })) = &l.recipe { Some(n) } else { None }
}

impl Sheets {
    /// Those of `d` that the faces of `parts` show. One whose layers can't all be read comes as its picture alone, with a note.
    pub fn of(d: &Arc<Design>, c: &Arc<Companion>, library: Option<&Text>, parts: &[&Arc<Part>]) -> Result<Sheets, SohError> {
        let none = |entry| Sheets { library: library.cloned(), design: d.clone(), companion: c.clone(), entry, all: vec![], marked: vec![], notes: vec![] };
        let Some(entry) = c.surface.clone() else { return Ok(none(Arc::default())) };
        let mut out = none(entry.clone());
        let mut shown: HashMap<u8, Vec<([f64; 4], bool)>> = HashMap::new();
        for t in entry.textures.iter() {
            if let (Some(trim), Some(place)) = (&t.trim, t.place.filter(|p| p.rect.is_none())) {
                let slot = place.slot as u8;
                if let Some(image) = image_in(d, place.slot).filter(|_| !place_is_stale(t, &d.head.header.slots)) {
                    if !faces_on(parts, slot)?.is_empty() {
                        out.marked.push(Marked { slot, sha256: hash_of(image), trim: trim.clone() });
                    }
                }
            }
            let (TextureSource::Stack(id), Some(place)) = (&t.source, t.place) else { continue };
            let Some(image) = image_in(d, place.slot) else { continue };
            let slot = place.slot as u8;
            let size = png_size(&image.png.bytes)?;
            let boxes = match shown.entry(slot) {
                std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::hash_map::Entry::Vacant(e) => {
                    let all = faces_on(parts, slot)?;
                    e.insert(all.into_iter().map(|(m, f)| reach(m, f, size)).map(|b| (b.px, b.repeats)).collect())
                }
            };
            let size = size.map(|v| v as u16);
            let mut sheet = Sheet {
                texture: t.clone(),
                slot,
                sha256: hash_of(image),
                size,
                rect: place.rect.unwrap_or([0, 0, size[0], size[1]]),
                stack: Arc::new(PaintStack { size: [1, 1], layers: vec![], committed: None, planned_bytes: None, as_read: None, extra: None }),
                stamp: Text::from(""),
                drawn: false,
            };
            if !boxes.iter().any(|(b, repeats)| sheet.holds(b, *repeats)) {
                continue;
            }
            let lost = |why: &str| format!("{} comes as a picture, without its layers, as {why}.", t.name);
            let Some(stack) = stack_at(&out.entry, id) else {
                out.notes.push(lost("they aren't in the design it is from"));
                continue;
            };
            let has = |n: &Text| entry.colors.as_ref().is_some_and(|c| c.get(n).is_some());
            let why = if stack.as_read.is_some() {
                Some("they hold something this version of Drydock can't use".to_owned())
            } else if let Some(why) = pixel_trouble(&out.entry, &stack, None) {
                Some(why)
            } else if let Some(n) = colors_in(&stack).iter().find(|n| !has(n)) {
                Some(format!("they use the design color \"{n}\", which the design it is from doesn't have"))
            } else {
                stack.layers.iter().filter_map(style_in).find(|n| entry.screen_styles.as_ref().is_none_or(|s| s.get(n).is_none())).map(|n| format!("they use the screen style \"{n}\", which the design it is from doesn't have"))
            };
            if let Some(why) = why {
                out.notes.push(lost(&why));
                continue;
            }
            sheet.drawn = stack.committed.as_ref().is_some_and(|m| commit_mark(d, &out.entry, t).is_ok_and(|now| *m == *now));
            // Hidden layers too: they can be shown later.
            let all_shown = Arc::new(PaintStack { layers: stack.layers.iter().map(|l| PaintLayer { visible: true, opacity: 1.0, ..l.clone() }).collect(), ..(*stack).clone() });
            if reads_faces(&all_shown) {
                let Some((next, names)) = without_faces(d, &out.entry, t, id, &stack, &all_shown)? else {
                    out.notes.push(lost("some of them can't be drawn there"));
                    continue;
                };
                out.entry = next;
                out.notes.push(format!("{} of {} {} masked or colored by the faces' places in the design it is from, so {} as a painted picture here.", names.join(", "), t.name, if names.len() == 1 { "is" } else { "are" }, if names.len() == 1 { "it comes" } else { "each comes" }));
            }
            sheet.stamp = Text::from(stack_stamp(&out.entry, &id.to_string()));
            let Some(stack) = stack_at(&out.entry, id) else { continue };
            sheet.stack = stack;
            out.all.push(sheet);
        }
        Ok(out)
    }

    /// The texture list these make by themselves, with the marks and lines of the parts `ids`: what a clip takes along. None with neither.
    pub fn alone(&self, ids: &[PartId]) -> Option<SurfaceEntry> {
        let of = |id: &PartId| ids.contains(id);
        let marks: IdMap<MarkEntry> = self.entry.marks.iter().flat_map(|m| m.iter()).filter(|(id, _)| of(id)).map(|(id, m)| (*id, m.clone())).collect();
        let lines: IdMap<LineNetwork> = self.entry.lines.iter().flat_map(|m| m.iter()).filter(|(id, _)| of(id)).map(|(id, l)| (*id, l.clone())).collect();
        if self.all.is_empty() && self.marked.is_empty() && marks.is_empty() && lines.is_empty() {
            return None;
        }
        let shown = |t: &&SurfaceTexture| self.all.iter().any(|s| s.texture.id == t.id) || t.trim.is_some() && t.place.is_some_and(|p| self.has_strips(p.slot as u8)) || marks.values().any(|m| m.texture == t.id) || lines.values().any(|l| l.bar == t.id);
        let stacks: Rec<Arc<PaintStack>> = self.all.iter().filter_map(|s| if let TextureSource::Stack(id) = &s.texture.source { Some((id.clone(), s.stack.clone())) } else { None }).collect();
        let files: HashSet<Text> = stacks.values().flat_map(stack_files).collect();
        let pixels: Rec<Arc<Raster>> = self.entry.pixels.iter().flat_map(|p| p.iter()).filter(|(f, _)| files.contains(f)).map(|(f, r)| (f.clone(), r.clone())).collect();
        Some(SurfaceEntry {
            textures: Arc::new(self.entry.textures.iter().filter(shown).cloned().collect()),
            stacks: (!stacks.is_empty()).then(|| Arc::new(stacks)),
            pixels: (!pixels.is_empty()).then(|| Arc::new(pixels)),
            colors: self.entry.colors.clone(),
            screen_styles: self.entry.screen_styles.clone(),
            marks: (!marks.is_empty()).then(|| Arc::new(marks)),
            lines: (!lines.is_empty()).then(|| Arc::new(lines)),
            ..SurfaceEntry::default()
        })
    }

    /// Whether slot `slot` there holds a finished picture with strips. It comes whole, or its strips would have no picture to lie on.
    pub fn has_strips(&self, slot: u8) -> bool {
        self.marked.iter().any(|m| m.slot == slot)
    }

    /// The same for the windows that cut hulls.
    fn drawings_here(&self, c: Arc<Companion>, x: &Copied) -> Result<Arc<Companion>, SohError> {
        carry_windows(carry_drawings(c, &self.companion, &x.parts, &x.matrix), &self.companion, &x.parts, &x.matrix)
    }

    /// Whether nothing of these has layers, strips, marks or lines to bring.
    pub fn is_empty(&self) -> bool {
        self.all.is_empty() && self.marked.is_empty() && self.entry.marks.is_none() && self.entry.lines.is_none()
    }

    /// The names that colors and styles of these sheets get in `entry`: their own, or one with a number where that name is another's.
    fn names(&self, entry: &SurfaceEntry) -> Names {
        self.names_of(self.all.iter(), entry, &|_| false, &|_| false)
    }

    /// The same for sheet `s` in place of stack `id`: a name that nothing but that stack uses takes the library's new value.
    fn names_over(&self, entry: &SurfaceEntry, s: &Sheet, id: &Text) -> Names {
        let stacks = || entry.stacks.iter().flat_map(|l| l.iter());
        // What a stack that can't be read uses isn't known.
        if stacks().any(|(_, s)| s.as_read.is_some()) {
            return self.names_of(std::iter::once(s), entry, &|_| false, &|_| false);
        }
        let mine = |used: &dyn Fn(&PaintStack) -> bool| stacks().all(|(k, s)| used(s) == (k == id));
        self.names_of(
            std::iter::once(s),
            entry,
            &|n| mine(&|s| colors_in(s).contains(n)),
            &|n| mine(&|s| s.layers.iter().filter_map(style_in).any(|x| x == n)),
        )
    }

    /// `color_goes`, `style_goes`: whether what a name means in `entry` goes with what is replaced.
    fn names_of<'s>(&self, sheets: impl Iterator<Item = &'s Sheet>, entry: &SurfaceEntry, color_goes: &dyn Fn(&Text) -> bool, style_goes: &dyn Fn(&Text) -> bool) -> Names {
        let mut out = Names::default();
        for s in sheets {
            for n in colors_in(&s.stack) {
                let Some(v) = self.entry.colors.as_ref().and_then(|c| c.get(&n)) else { continue };
                if out.colors.get(&n).is_some() {
                    continue;
                }
                let free = |to: &Text| !out.colors.values().any(|(x, _)| x == to) && entry.colors.as_ref().and_then(|c| c.get(to)).is_none_or(|has| has == v || color_goes(to));
                let to = numbered(&n, &free);
                out.colors.insert(n, (to, *v));
            }
            for n in s.stack.layers.iter().filter_map(style_in) {
                let Some(v) = self.entry.screen_styles.as_ref().and_then(|x| x.get(n)) else { continue };
                if out.styles.get(n).is_some() {
                    continue;
                }
                let free = |to: &Text| !out.styles.values().any(|(x, _)| x == to) && entry.screen_styles.as_ref().and_then(|x| x.get(to)).is_none_or(|has| same_style(has, v) || style_goes(to));
                let to = numbered(n, &free);
                out.styles.insert(n.clone(), (to, v.clone()));
            }
        }
        out
    }

    /// Every note of bringing these into `c`: known before anything is written, as what an edit records can say nothing any more.
    pub fn notes_for(&self, c: &Companion) -> Vec<String> {
        let mut out = self.notes.clone();
        if self.all.is_empty() {
            return out;
        }
        if let Some(why) = cant_write(c) {
            out.push(why);
            return out;
        }
        let empty = SurfaceEntry::default();
        out.extend(self.names(c.surface.as_deref().unwrap_or(&empty)).notes());
        out
    }

    /// The texture of `list` that is sheet `s` here, for new faces to go on: one with the library's layers as they are now, changed
    /// here or not since it came, before one that says the same by chance.
    fn here(&self, entry: &Arc<SurfaceEntry>, s: &Sheet) -> Option<usize> {
        let placed = || entry.textures.iter().enumerate().filter(|(_, t)| t.place.is_some());
        placed().find(|(_, t)| self.is_from(t, s) && t.from.as_ref().is_some_and(|f| f.stamp == s.stamp)).or_else(|| placed().find(|(_, t)| self.is_from(t, s) && stamp_now(entry, t).as_ref() == Some(&s.stamp))).map(|x| x.0)
    }

    fn is_from(&self, t: &SurfaceTexture, s: &Sheet) -> bool {
        t.from.as_ref().is_some_and(|f| Some(&f.library) == self.library.as_ref() && f.texture == s.texture.id) && matches!(t.source, TextureSource::Stack(_))
    }

    /// `c` with the sheets that are here already known by the pictures the library has of them now, so that `bring` finds them there and
    /// brings no second one: a library packed or saved again has other images for the same layers.
    pub fn met(&self, c: &Arc<Companion>) -> Arc<Companion> {
        let Some(entry) = &c.surface else { return c.clone() };
        let mut textures: Option<Vec<SurfaceTexture>> = None;
        for s in &self.all {
            let Some(i) = self.here(entry, s) else { continue };
            let list = textures.as_ref().unwrap_or(&entry.textures);
            if let Some(known) = with_picture(&list[i], s) {
                textures.get_or_insert_with(|| (*entry.textures).clone())[i].pictures = Some(known);
            }
        }
        textures.map_or_else(|| c.clone(), |t| with_entry(c, &Arc::new(SurfaceEntry { textures: Arc::new(t), ..(**entry).clone() })))
    }

    /// `s` in `entry`: its colors, styles, files and layers under the names of this design that `names` gives, as stack `id`.
    fn adopt(&self, entry: &Arc<SurfaceEntry>, s: &Sheet, id: &Text, names: &Names) -> Arc<SurfaceEntry> {
        let mut next = (**entry).clone();
        let mut colors = next.colors.as_deref().cloned().unwrap_or_default();
        for n in colors_in(&s.stack) {
            if let Some((to, v)) = names.colors.get(&n) {
                colors.insert(to.clone(), *v);
            }
        }
        next.colors = (!colors.is_empty()).then(|| Arc::new(colors));
        // The files: a font's name is kept where it is free or that very font's, a picture always gets one of its own.
        let mut taken: JsSet<String> = files_named(entry).iter().map(|f| f.to_string()).collect();
        let has_fonts = font_files(entry);
        let font = |f: &FontName| {
            let FontName::File { file, sha256 } = f else { return f.clone() };
            let free = |to: &Text| has_fonts.iter().all(|h| lower(&h.file) != lower(to) || h.sha256 == *sha256);
            let (stem, end) = file.as_str().and_then(|n| n.rsplit_once('.')).unwrap_or(("textures/font", "ttf"));
            let mut to = file.clone();
            let mut n = 2;
            while !free(&to) {
                to = Text::from(format!("{stem} {n}.{end}"));
                n += 1;
            }
            FontName::File { file: to, sha256: sha256.clone() }
        };
        let files: Rec<Text> = stack_files(&s.stack).into_iter().map(|f| (f, new_layer_file(&mut taken, &s.texture.name))).collect();
        let file = |f: &Text| files.get(f).cloned().unwrap_or_else(|| f.clone());
        for n in s.stack.layers.iter().filter_map(style_in) {
            let Some((to, v)) = names.styles.get(n) else { continue };
            if next.screen_styles.as_ref().and_then(|x| x.get(to)).is_none_or(|has| !same_style(has, v)) {
                next = with_screen_style(&next, to, Some(OwnScreenStyle { font: font(&v.font), ..v.clone() }));
            }
        }
        let color = |c: &LayerColor| match c {
            LayerColor::Name(n) => LayerColor::Name(names.colors.get(n).map_or_else(|| n.clone(), |x| x.0.clone())),
            c => c.clone(),
        };
        let recipe = |r: &Recipe| match r.with_colors(&color) {
            Recipe::Strips(mut t) => {
                t.strips.iter_mut().filter_map(|x| x.picture.as_mut()).for_each(|p| (p.file, p.sha256) = (file(&p.file), None));
                Recipe::Strips(t)
            }
            Recipe::Text(t) => Recipe::Text(TextRecipe { font: font(&t.font), ..t }),
            Recipe::Screen(x) => match &x.style {
                StyleName::Own(n) => Recipe::Screen(ScreenRecipe { style: StyleName::Own(names.styles.get(n).map_or_else(|| n.clone(), |x| x.0.clone())), ..x }),
                _ => Recipe::Screen(x),
            },
        };
        let layer = |l: &PaintLayer| PaintLayer {
            // No hash: no file here holds it yet, so the next save writes it.
            file: l.file.as_ref().map(&file),
            sha256: None,
            mask: match &l.mask {
                Some(LayerMask::File { file: f, .. }) => Some(LayerMask::File { file: file(f), sha256: None }),
                m => m.clone(),
            },
            fill: match &l.fill {
                Some(LayerFill::Color(c)) => Some(LayerFill::Color(color(c))),
                f => f.clone(),
            },
            recipe: l.recipe.as_ref().map(recipe),
            ..l.clone()
        };
        let stack = PaintStack { layers: s.stack.layers.iter().map(layer).collect(), committed: None, ..(*s.stack).clone() };
        let pixels: Rec<Arc<Raster>> = files.iter().filter_map(|(f, to)| Some((to.clone(), self.entry.pixels.as_ref()?.get(f)?.clone()))).collect();
        with_stack(&Arc::new(next), id, &Arc::new(stack), Some(&pixels))
    }

    /// Texture `t` as sheet `s`, whose layers are stack `id` of `entry`.
    fn as_sheet(&self, entry: &Arc<SurfaceEntry>, t: &SurfaceTexture, s: &Sheet, id: &Text) -> SurfaceTexture {
        let stamp = Text::from(stack_stamp(entry, &id.to_string()));
        SurfaceTexture {
            source: TextureSource::Stack(id.clone()),
            repeats: s.texture.repeats,
            crop: None,
            source_hash: None,
            no_source: false,
            pictures: with_picture(t, s).or_else(|| t.pictures.clone()),
            from: self.library.as_ref().map(|library| SheetFrom { library: library.clone(), texture: s.texture.id.clone(), stamp }),
            ..t.clone()
        }
    }

    /// The texture here that texture `id` of that design is.
    fn texture_here(&self, d: &Design, entry: &SurfaceEntry, id: &Text) -> Option<Text> {
        let there = self.entry.textures.iter().find(|t| t.id == *id)?;
        let place = there.place?;
        let image = image_in(&self.design, place.slot)?;
        let (hash, size) = (hash_of(image), png_size(&image.png.bytes).ok()?.map(|v| v as u16));
        let rect = place.rect.unwrap_or([0, 0, size[0], size[1]]);
        let is = |t: &&SurfaceTexture| {
            let Some(at) = t.place else { return false };
            let named = t.pictures.iter().flat_map(|l| l.iter()).any(|p| p.sha256 == hash && p.rect == rect);
            named || at.rect == place.rect && image_in(d, at.slot).is_some_and(|i| hash_of(i) == hash)
        };
        entry.textures.iter().find(is).map(|t| t.id.clone())
    }
}

/// The names of what comes, by what they are there: the name here, and what it means.
#[derive(Default)]
struct Names {
    colors: Rec<(Text, [u8; 3])>,
    styles: Rec<(Text, OwnScreenStyle)>,
}

impl Names {
    /// What the user is told of those that aren't called as they were.
    fn notes(&self) -> Vec<String> {
        let other = |what: &str, from: &Text, to: &Text| (from != to).then(|| format!("The {what} \"{from}\" is \"{to}\" here, as this design has another by that name."));
        let colors = self.colors.iter().filter_map(|(n, (to, _))| other("color", n, to));
        colors.chain(self.styles.iter().filter_map(|(n, (to, _))| other("screen style", n, to))).collect()
    }
}

/// `name`, or the first of 'name 2', 'name 3', ... that is `free`.
fn numbered(name: &Text, free: &dyn Fn(&Text) -> bool) -> Text {
    let mut to = name.clone();
    let mut n = 2;
    while !free(&to) {
        to = Text::from(format!("{name} {n}"));
        n += 1;
    }
    to
}

/// The same style, whatever its font's file is called.
fn same_style(a: &OwnScreenStyle, b: &OwnScreenStyle) -> bool {
    let font = |f: &FontName| if let FontName::File { sha256, .. } = f { FontName::File { file: Text::from(""), sha256: sha256.clone() } } else { f.clone() };
    OwnScreenStyle { font: font(&a.font), ..a.clone() } == OwnScreenStyle { font: font(&b.font), ..b.clone() }
}

/// The pictures of `t` with that of `s`, or None when it has it.
fn with_picture(t: &SurfaceTexture, s: &Sheet) -> Option<Arc<Vec<LibraryPicture>>> {
    let had = t.pictures.as_deref().map_or(&[][..], |l| &l[..]);
    // On a sheet that grew here since, every picture of it lies where the one it came with does.
    let now = had.iter().find(|p| p.sheet.is_some()).map_or_else(|| s.picture(), |p| LibraryPicture { at: p.at, to: p.to, sheet: p.sheet, ..s.picture() });
    if had.contains(&now) {
        return None;
    }
    // One known by the image alone gets its strips.
    let mut all: Vec<LibraryPicture> = had.iter().filter(|p| !s.is(p)).cloned().collect();
    all.push(now);
    Some(Arc::new(all))
}

fn stamp_now(entry: &Arc<SurfaceEntry>, t: &SurfaceTexture) -> Option<Text> {
    if let TextureSource::Stack(id) = &t.source { Some(Text::from(stack_stamp(entry, &id.to_string()))) } else { None }
}

/// Why no layers can be written into this design's list: its file holds something under one of their keys that would be lost.
fn cant_write(c: &Companion) -> Option<String> {
    let key = ["stacks", "colors", "screenStyles"].into_iter().find(|k| unread_whole(c, k).is_some())?;
    Some(format!("The sheets come as pictures, without their layers, as this design's file holds {key} that Drydock can't read and would lose."))
}

/// Stack `id` of texture `t`, `stack`, with each mask by faces or by shape as a painted mask and each gradient as a picture, and the names of
/// those layers. `shown`: the same with every layer shown. None when they can't be worked out.
fn without_faces(d: &Arc<Design>, entry: &Arc<SurfaceEntry>, t: &SurfaceTexture, id: &Text, stack: &Arc<PaintStack>, shown: &Arc<PaintStack>) -> Result<Option<(Arc<SurfaceEntry>, Vec<String>)>, SohError> {
    let Some(laid) = laid_layers(&with_stack(entry, id, shown, None), d, t, None, None)?.and_then(|l| l.layers) else { return Ok(None) };
    let mut taken: JsSet<String> = files_named(entry).iter().map(|f| f.to_string()).collect();
    let [w, h] = stack.size.map(f64::from);
    let raster = |rgba: Vec<u8>| -> Result<Arc<Raster>, SohError> {
        let mut img = Image::new(w, h, None)?;
        img.data.copy_from_slice(&rgba);
        Ok(raster_of(&img, None))
    };
    let (mut pixels, mut names, mut layers) = (Rec::new(), vec![], vec![]);
    for l in &stack.layers {
        let mut l = l.clone();
        let by_faces = matches!(l.mask, Some(LayerMask::Faces(_) | LayerMask::Shape(_)));
        let gradient = matches!(l.fill, Some(LayerFill::Gradient(_)));
        if by_faces || gradient {
            let Some(x) = laid.get(&l.id.to_string()) else { return Ok(None) };
            if by_faces {
                let Some(mask) = &x.mask else { return Ok(None) };
                let file = new_layer_file(&mut taken, &t.name);
                pixels.insert(file.clone(), raster(mask.iter().flat_map(|a| if *a == 0 { [0; 4] } else { [255, 255, 255, *a] }).collect())?);
                l.mask = Some(LayerMask::File { file, sha256: None });
            }
            if gradient {
                let Some(fill) = &x.fill else { return Ok(None) };
                let file = new_layer_file(&mut taken, &t.name);
                pixels.insert(file.clone(), raster((**fill).clone())?);
                (l.kind, l.fill, l.file, l.sha256) = (LayerKind::Image, None, Some(file), None);
            }
            names.push(l.name.to_string());
        }
        layers.push(l);
    }
    Ok(Some((with_stack(entry, id, &Arc::new(PaintStack { layers, ..(**stack).clone() }), Some(&pixels)), names)))
}

/// A copy of some of that design's parts: each with the one here, and the matrix that took them from there to here.
pub struct Copied {
    pub parts: BTreeMap<PartId, PartId>,
    pub matrix: Mat4,
}

/// The companion of a ship that `from`'s parts and pictures came into: the textures that hold a sheet's picture are painted in its layers
/// from now on, and the copies' marks, panel lines and drawings have their records. `c` itself when there is nothing of the kind.
pub fn carry_stacks(d: &Arc<Design>, c: &Arc<Companion>, from: &Sheets, copies: &[Copied]) -> Result<Arc<Companion>, SohError> {
    if from.is_empty() {
        return copies.iter().try_fold(c.clone(), |c, x| from.drawings_here(c, x));
    }
    let mut out = c.clone();
    if !from.all.is_empty() && cant_write(c).is_none() {
        let mut entry = surface_of(d, c)?;
        let mut drawn: Vec<String> = vec![];
        let unread = c.unused.as_ref().and_then(|u| u.surface.as_deref());
        for s in &from.all {
            let Some((list, i)) = holding(d, &entry, unread, from, s) else { continue };
            entry = Arc::new(SurfaceEntry { textures: Arc::new(list), ..(*entry).clone() });
            let id = Text::from(next_stack_id(&entry));
            entry = from.adopt(&entry, s, &id, &from.names(&entry));
            let mut textures = (*entry.textures).clone();
            // The library's own settings: nothing here has had any for it yet.
            let t = SurfaceTexture { name: s.texture.name.clone(), depth: s.texture.depth, dither: s.texture.dither, ..textures[i].clone() };
            textures[i] = from.as_sheet(&entry, &t, s, &id);
            if s.drawn {
                drawn.push(t.id.to_string());
            }
            entry = Arc::new(SurfaceEntry { textures: Arc::new(textures), ..(*entry).clone() });
        }
        out = with_entry(&out, &mark_committed(d, &entry, &drawn)?);
    }
    let out = with_strips(d, &out, from)?;
    copies.iter().try_fold(out, |c, x| carry_records(d, &c, from, x))
}

/// The strips that finished pictures of `from` have there, on the textures here that show those pictures whole and have none.
fn with_strips(d: &Arc<Design>, c: &Arc<Companion>, from: &Sheets) -> Result<Arc<Companion>, SohError> {
    if from.marked.is_empty() {
        return Ok(c.clone());
    }
    let entry = surface_of(d, c)?;
    let mut textures = (*entry.textures).clone();
    let mut set = false;
    for t in textures.iter_mut().filter(|t| t.trim.is_none() && !unread_trim(t)) {
        let Some(place) = t.place.filter(|p| p.rect.is_none()) else { continue };
        let Some(image) = image_in(d, place.slot) else { continue };
        // The same picture, though it may have been made smaller to fit here.
        let known = |m: &&Marked| hash_of(image) == m.sha256 || t.pictures.iter().flat_map(|l| l.iter()).any(|p| p.sha256 == m.sha256 && p.rect == [0, 0, p.size[0], p.size[1]] && p.at == [0, 0]);
        if let Some(m) = from.marked.iter().find(known) {
            (t.trim, t.repeats, set) = (Some(m.trim.clone()), true, true);
        }
    }
    Ok(if set { with_entry(c, &Arc::new(SurfaceEntry { textures: Arc::new(textures), ..(*entry).clone() })) } else { c.clone() })
}

/// The texture list with a texture whose whole picture is sheet `s` and nothing more, and its place in it: one that `bring` made, or one
/// on a slot that took the library's image as it was. Such an image may be a sheet of several pieces, each of which is a texture then.
fn holding(d: &Arc<Design>, entry: &Arc<SurfaceEntry>, unread: Option<&[Value]>, from: &Sheets, s: &Sheet) -> Option<(Vec<SurfaceTexture>, usize)> {
    let bare = |t: &SurfaceTexture| matches!(t.source, TextureSource::Slot(_));
    let list = &entry.textures;
    let known = |t: &SurfaceTexture| {
        let size = t.place.and_then(|p| p.rect).map(|r| [r[2], r[3]]);
        t.place.is_some() && t.pictures.iter().flat_map(|l| l.iter()).any(|p| s.is(p) && p.to.is_none()) && size.is_none_or(|size| size == [s.rect[2], s.rect[3]])
    };
    if let Some(i) = list.iter().position(|t| bare(t) && known(t)) {
        return Some(((**list).clone(), i));
    }
    // Here already, painted in these layers or in others: it isn't made a second time.
    let grown = |t: &SurfaceTexture| t.place.is_some() && t.pictures.iter().flat_map(|l| l.iter()).any(|p| s.is(p) && p.sheet.is_some());
    if list.iter().any(|t| known(t) || grown(t)) {
        return None;
    }
    let same = |t: &SurfaceTexture| t.place.filter(|p| p.rect.is_none()).and_then(|p| image_in(d, p.slot)).is_some_and(|i| hash_of(i) == s.sha256);
    let i = list.iter().position(|t| bare(t) && same(t))?;
    let mut out = (**list).clone();
    if s.is_whole() {
        return Some((out, i));
    }
    let slot = out[i].place?.slot;
    let first = crate::companion::surface::next_texture_id(entry, unread);
    let first: u64 = first.as_str()?.strip_prefix("tex-")?.parse().ok()?;
    let there = from.entry.textures.iter().filter(|t| t.place.is_some_and(|p| p.slot == u16::from(s.slot) && p.rect.is_some()));
    let was = out[i].clone();
    let pieces: Vec<SurfaceTexture> = (0..)
        .zip(there)
        .map(|(n, t)| {
            let rect = t.place.and_then(|p| p.rect);
            let picture = rect.map(|rect| LibraryPicture { sha256: s.sha256.clone(), size: s.size, rect, at: [0, 0], to: None, sheet: None, strips: None });
            SurfaceTexture {
                id: if n == 0 { was.id.clone() } else { Text::from(format!("tex-{}", first + n - 1)) },
                name: t.name.clone(),
                depth: t.depth,
                dither: t.dither,
                repeats: false,
                place: Some(TexturePlace { slot, rect }),
                pictures: picture.map(|p| Arc::new(vec![p])),
                ..was.clone()
            }
        })
        .collect();
    let at = i + pieces.iter().position(|t| t.pictures.iter().flat_map(|l| l.iter()).any(|p| s.is(p)))?;
    out.splice(i..=i, pieces);
    Some((out, at))
}

/// The records of the marks, panel lines and drawings of one copy, as that design has them now: those of its parts that have none there have
/// none here. A mark whose texture isn't here gets none, and is a plain decal.
pub fn carry_records(d: &Arc<Design>, c: &Arc<Companion>, from: &Sheets, x: &Copied) -> Result<Arc<Companion>, SohError> {
    let c = &from.drawings_here(c.clone(), x)?;
    let any = |c: &Companion| c.surface.as_ref().is_some_and(|e| e.marks.is_some() || e.lines.is_some());
    if !any(c) && !any(&from.companion) || unread_whole(c, "marks").is_some() || unread_whole(c, "lines").is_some() {
        return Ok(c.clone());
    }
    let entry = surface_of(d, c)?;
    let mut next = (*entry).clone();
    let mut set = vec![];
    for (there, here) in &x.parts {
        let mark = mark_of(&from.companion, *there).and_then(|m| Some(MarkEntry { texture: from.texture_here(d, &entry, &m.texture)?, twin: m.twin.and_then(|t| x.parts.get(&t).copied()), ..m.clone() }));
        let lines = lines_of(&from.companion, *there).and_then(|l| Some(LineNetwork { bar: from.texture_here(d, &entry, &l.bar)?, ..l.clone() }));
        if mark.is_some() || lines.is_some() {
            set.push(*here);
        }
        if mark.is_some() || mark_of(c, *here).is_some() {
            next = with_mark(&next, *here, mark);
        }
        if lines.is_some() || lines_of(c, *here).is_some() {
            next = with_lines(&next, *here, lines);
        }
    }
    if next.marks == entry.marks && next.lines == entry.lines {
        return Ok(c.clone());
    }
    Ok(follow_sheets(&with_entry(c, &Arc::new(next)), &set, &x.matrix))
}

// ------------------------------------------------------------------ Update Props

/// What becomes of a library's sheet in an update.
pub enum Renewal {
    /// It is here as the library has it, or nothing of it is here: it comes as in a placement.
    Placed,
    /// Texture `0` of the list here was left alone since it came, so the library's takes its place when every prop on it can follow.
    InPlace(usize),
    /// Texture `0` was changed here, and so was the library's: both are kept.
    Beside(usize),
}

impl Sheets {
    /// The layers of sheet `s`.
    pub fn layers<'a>(&self, s: &'a Sheet) -> &'a PaintStack {
        &s.stack
    }

    pub fn renewal(&self, entry: &Arc<SurfaceEntry>, s: &Sheet) -> Renewal {
        if self.here(entry, s).is_some() {
            return Renewal::Placed;
        }
        let ours = || entry.textures.iter().enumerate().filter(|(_, t)| t.place.is_some() && self.is_from(t, s));
        let untouched = |t: &SurfaceTexture| stamp_now(entry, t).as_ref() == t.from.as_ref().map(|f| &f.stamp);
        match ours().find(|(_, t)| untouched(t)).or_else(|| ours().next()) {
            None => Renewal::Placed,
            Some((i, t)) if untouched(t) => Renewal::InPlace(i),
            Some((i, _)) => Renewal::Beside(i),
        }
    }

    /// The library's sheet `s` in place of texture number `i`: its layers, its picture on the same slot, and every face on it with its strip.
    /// None when some face's strip is gone, so that it has no place on the new one. The faces of the props that follow it get their library's
    /// UVs after this.
    pub fn replaced(&self, d: &Arc<Design>, c: &Arc<Companion>, s: &Sheet, i: usize, what: &str) -> Result<Option<(Arc<Design>, Arc<Companion>, Vec<String>)>, SohError> {
        if cant_write(c).is_some() {
            return Ok(None);
        }
        let mut entry = surface_of(d, c)?;
        let t = entry.textures[i].clone();
        let TextureSource::Stack(id) = &t.source else { return Ok(None) };
        let Some(was) = stack_at(&entry, id) else { return Ok(None) };
        let mut design = d.clone();
        match (strips_of(&was), strips_of(&s.stack)) {
            (Some(a), Some(b)) if bare(a) != bare(b) => {
                let laid = match relay_faces(d, &t, a, b, &Rec::new(), &HashSet::new()) {
                    Ok(x) => x,
                    Err(e) if e.kind == "SohError" && e.no_room.is_none() => return Ok(None),
                    Err(e) => return Err(e),
                };
                design = write_faces(d, &laid.changes)?;
                let moved: Vec<LaidFace> = laid.changes.into_iter().filter_map(|x| Some(LaidFace { at: x.at, uvs: x.uvs? })).collect();
                entry = moved_pins(&entry, &moved, d, UvLayer::Base);
            }
            // One has strips and the other none: nothing says where a face would go.
            (Some(_), None) | (None, Some(_)) => return Ok(None),
            _ => {}
        }
        let names = self.names_over(&entry, s, id);
        entry = self.adopt(&entry, s, id, &names);
        let now = self.as_sheet(&entry, &t, s, id);
        let mut textures = (*entry.textures).clone();
        textures[i] = now.clone();
        entry = Arc::new(SurfaceEntry { textures: Arc::new(textures), ..(*entry).clone() });
        let Some(image) = image_in(&self.design, u16::from(s.slot)) else { return Ok(None) };
        let whole = Image::from_png(&image.png.bytes)?;
        let picture = if s.is_whole() { whole } else { cut(&whole, &s.rect.map(f64::from))? };
        let drew = draw_sheet(&design, &entry, &now, &picture, &DrawSheetO { what, fresh: true, ..DrawSheetO::default() })?;
        entry = after_drawing(&entry, &t.id, &drew)?;
        if !s.drawn {
            // The library's own picture is older than its layers: the next commit draws it.
            if let Some(now) = stack_at(&entry, id) {
                entry = with_stack(&entry, id, &Arc::new(PaintStack { committed: None, ..(*now).clone() }), None);
            }
        }
        Ok(Some((drew.design, with_entry(c, &entry), names.notes().into_iter().chain(drew.notes).collect())))
    }
}

/// Whether texture `t` holds one of the images of `palette`.
pub fn holds_one_of(t: &SurfaceTexture, palette: &[Slot]) -> bool {
    let hashes: Vec<Text> = palette.iter().filter(|s| has_image(s)).filter_map(|s| s.image.as_ref()).map(hash_of).collect();
    t.pictures.iter().flat_map(|l| l.iter()).any(|p| hashes.contains(&p.sha256))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::pictures::tests::{library, picture, place, ship, shows, slot};
    use crate::build::place_props::LibraryInput;
    use crate::build::prop_overrides::prop_overrides;
    use crate::build::prop_update::UpdatePropsCommand;
    use crate::model::edit::{run, Cx, Edit, State};
    use crate::texture::paint::fresh::fresh_stack;

    /// A library whose props show one sheet, `seed`'s picture painted in layers, the last a hidden fill in the design color "Trim".
    fn painted(seed: u32, props: &[u16]) -> LibraryInput {
        let img = picture(seed, 64, 32);
        let parts: Vec<Arc<Part>> = props.iter().map(|id| shows(*id, 2, [0.1, 0.1, 0.4, 0.9])).collect();
        let lib = library(&[(2, slot(&img, "Panel"))], &parts);
        let entry = surface_of(&lib.design, &lib.companion).unwrap();
        let fresh = fresh_stack(&entry, &"Panel".into(), &img, None);
        let mut stack = (*fresh.stack).clone();
        stack.layers.push(PaintLayer { id: "layer-3".into(), name: "Tint".into(), kind: LayerKind::Fill, file: None, fill: Some(LayerFill::Color(LayerColor::Name("Trim".into()))), opacity: 0.0, ..stack.layers[0].clone() });
        let mut entry = (*with_stack(&entry, &"stack-1".into(), &Arc::new(stack), Some(&fresh.pixels))).clone();
        entry.colors = Some(Arc::new([(Text::from("Trim"), [10, 20, 30])].into_iter().collect()));
        let sheet = |t: &SurfaceTexture| if t.place.is_some_and(|p| p.slot == 2) { SurfaceTexture { source: TextureSource::Stack("stack-1".into()), name: "Panel".into(), ..t.clone() } } else { t.clone() };
        entry.textures = Arc::new(entry.textures.iter().map(sheet).collect());
        LibraryInput { companion: with_entry(&lib.companion, &Arc::new(entry)), ..lib }
    }

    fn update(s: &State, lib: &LibraryInput, only: Option<&str>) -> State {
        let op = UpdatePropsCommand { libs: [("lib-1".to_owned(), lib.clone())].into_iter().collect(), only: only.map(|k| vec![Text::from(k)]) };
        run(&Edit::internal(Arc::new(op)), s, &mut Cx::default()).unwrap().state
    }

    fn entry_of(s: &State) -> Arc<SurfaceEntry> {
        s.companion().surface.clone().unwrap()
    }

    fn sheets(s: &State) -> Vec<SurfaceTexture> {
        entry_of(s).textures.iter().filter(|t| matches!(t.source, TextureSource::Stack(_)) && t.place.is_some()).cloned().collect()
    }

    fn followed(s: &State) -> bool {
        prop_overrides(s.design(), s.companion()).is_empty()
    }

    #[test]
    fn a_sheet_comes_once_and_under_names_of_its_own() {
        let lib = painted(1, &[1, 2]);
        let s = ship();
        let mut e = (*surface_of(s.design(), s.companion()).unwrap()).clone();
        e.colors = Some(Arc::new([(Text::from("Trim"), [200, 0, 0])].into_iter().collect()));
        let s = State::new(s.design().clone(), with_entry(s.companion(), &Arc::new(e)));
        let s = place(&place(&s, &lib, &["prop-1"]).unwrap(), &lib, &["prop-2"]).unwrap();
        let [t] = &sheets(&s)[..] else { panic!("one sheet") };
        let entry = entry_of(&s);
        assert_eq!(t.from.as_ref().map(|f| f.stamp.clone()), stamp_now(&entry, t));
        let color = |n: &str| entry.colors.as_ref().unwrap().get(&n.into()).copied();
        assert_eq!([color("Trim"), color("Trim 2")], [Some([200, 0, 0]), Some([10, 20, 30])]);
        assert!(followed(&s));
    }

    #[test]
    fn a_sheet_nobody_touched_is_replaced_for_all_its_props() {
        let s = place(&ship(), &painted(1, &[1, 2]), &["prop-1", "prop-2"]).unwrap();
        let was = sheets(&s);
        let now = update(&s, &painted(3, &[1, 2]), Some("prop-1"));
        let is = sheets(&now);
        assert_eq!((is.len(), is[0].place, &is[0].id), (1, was[0].place, &was[0].id));
        assert_ne!(is[0].from, was[0].from);
        assert!(followed(&now));
    }

    #[test]
    fn a_librarys_new_color_keeps_its_name_when_nothing_else_here_has_it() {
        let recolored = |seed: u32, rgb: [u8; 3]| {
            let lib = painted(seed, &[1]);
            let mut e = (**lib.companion.surface.as_ref().unwrap()).clone();
            e.colors = Some(Arc::new([(Text::from("Trim"), rgb)].into_iter().collect()));
            LibraryInput { companion: with_entry(&lib.companion, &Arc::new(e)), ..lib }
        };
        let colors = |s: &State| entry_of(s).colors.as_ref().unwrap().iter().map(|(n, c)| (n.to_string(), *c)).collect::<Vec<_>>();
        let s = place(&ship(), &recolored(1, [10, 20, 30]), &["prop-1"]).unwrap();
        let now = update(&update(&s, &recolored(3, [40, 50, 60]), None), &recolored(4, [70, 80, 90]), None);
        assert_eq!((sheets(&now).len(), colors(&now)), (1, vec![("Trim".to_owned(), [70, 80, 90])]));
        // Another sheet here is painted in it: that one keeps its color.
        let mut e = (*entry_of(&s)).clone();
        let mut stacks = (**e.stacks.as_ref().unwrap()).clone();
        let mine = stacks.values().next().unwrap().clone();
        stacks.insert("stack-9".into(), mine);
        e.stacks = Some(Arc::new(stacks));
        let both = update(&State::new(s.design().clone(), with_entry(s.companion(), &Arc::new(e))), &recolored(3, [40, 50, 60]), None);
        assert_eq!(colors(&both), [("Trim".to_owned(), [10, 20, 30]), ("Trim 2".to_owned(), [40, 50, 60])]);
    }

    #[test]
    fn a_sheet_changed_on_both_sides_is_there_twice() {
        let s = place(&ship(), &painted(1, &[1]), &["prop-1"]).unwrap();
        let t = sheets(&s).remove(0);
        let TextureSource::Stack(id) = &t.source else { panic!("a stack") };
        let mut mine = (*stack_at(&entry_of(&s), id).unwrap()).clone();
        mine.layers[0].opacity = 0.5;
        let s = State::new(s.design().clone(), with_entry(s.companion(), &with_stack(&entry_of(&s), id, &Arc::new(mine), None)));
        let here = stamp_now(&entry_of(&s), &t);
        // The library as it was: the user's stays the only one.
        assert_eq!(sheets(&update(&s, &painted(1, &[1]), None)).len(), 1);
        let both = update(&s, &painted(3, &[1]), None);
        let list = sheets(&both);
        assert_eq!(list.len(), 2);
        assert!(list.iter().any(|x| x.id == t.id && stamp_now(&entry_of(&both), x) == here));
        assert!(followed(&both));
    }
}
