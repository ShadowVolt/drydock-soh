// SPDX-License-Identifier: MIT
//! What a stack looked like when its sheet was last drawn (texture/paint/stamp.ts): a hash of everything that shows (each
//! visible layer's settings and its tiles), kept in the stack as `committed`. A sheet whose stack has another stamp now is
//! out of date, and the next commit draws it again. A name, an id, a file's name or a hidden layer changes no texel, so none
//! of them is in it. Each tile is hashed once for as long as it lives, so after a stroke only the tiles it made are read.
//! The stamps are in files, so the text that is hashed is the original's, to the letter.

use crate::companion::surface::misplaced_stacks;
use crate::companion::shape_mask::write_shape_mask;
use crate::companion::surface_paint::{pixels_at, stack_at, stack_of};
use crate::companion::{Blend, LayerColor, LayerFill, LayerMask, PaintLayer, PaintStack, Raster, SurfaceEntry, SurfaceTexture, Text, TextureSource};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::js::json::{string_value, stringify};
use crate::planned::Makers;
use crate::texture::paint::flatten::{drawn, laid_hash, reads_faces, stack_trouble};
use crate::texture::paint::sha256::{digest, hex, sha256_text};
use crate::texture::sheets::draw::recipe_key;
use crate::wire::Value;
use std::collections::HashSet;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// A raster's hash: its size and its tiles', each tile hashed once.
pub fn hash_of_raster(r: &Raster) -> String {
    let tiles: Vec<String> = r.tiles.iter().map(|t| t.as_ref().map_or_else(|| "-".to_owned(), |t| hex(t.sha256.get_or_init(|| digest(&t.px))))).collect();
    sha256_text(&format!("{}x{} {}", r.w, r.h, tiles.join(" ")))
}

fn num(x: impl Into<f64>) -> Value {
    Value::Num(x.into())
}

fn nums<T: Copy + Into<f64>>(l: &[T]) -> Value {
    Value::List(l.iter().map(|x| num(*x)).collect())
}

fn text(s: impl Into<String>) -> Value {
    Value::Str(s.into())
}

fn name_value(t: &Text) -> Value {
    string_value(&t.to_units())
}

fn blend_name(b: Blend) -> &'static str {
    match b {
        Blend::Normal => "normal",
        Blend::Multiply => "multiply",
        Blend::Screen => "screen",
        Blend::Overlay => "overlay",
    }
}

/// What stack `stack` shows, as a hash: its size, and its visible layers' settings and tiles. Empty when the list has no
/// such stack.
pub fn stack_stamp(entry: &Arc<SurfaceEntry>, stack: &str) -> String {
    stack_at(entry, &Text::from(stack)).map_or_else(String::new, |s| stamp_of(entry, &s, true))
}

/// stack_stamp, with or without where masked faces and gradients lie in feet.
fn stamp_of(entry: &Arc<SurfaceEntry>, s: &PaintStack, places: bool) -> String {
    let color = |c: &LayerColor| match c {
        LayerColor::Rgba(c) => nums(c),
        LayerColor::Name(n) => match entry.colors.as_ref().and_then(|all| all.get(n)) {
            Some([r, g, b]) => nums(&[*r, *g, *b, 255]),
            None => name_value(n),
        },
    };
    let raster = |file: &Text| text(pixels_at(entry, file).map_or_else(|| format!("not loaded: {file}"), |r| hash_of_raster(&r)));
    let fill = |f: &LayerFill| match f {
        LayerFill::Color(c) => color(c),
        LayerFill::Gradient(g) => {
            let mut l = vec![text(if g.radial { "radial" } else { "linear" })];
            if places {
                l.extend([nums(&g.from), nums(&g.to)]);
            }
            l.push(Value::List(g.colors.iter().map(color).collect()));
            Value::List(l)
        }
    };
    let mask = |m: &LayerMask| match m {
        LayerMask::File { file, .. } => raster(file),
        LayerMask::Faces(_) if !places => text("faces"),
        LayerMask::Shape(_) if !places => text("shape"),
        LayerMask::Shape(s) => write_shape_mask(s),
        LayerMask::Faces(faces) => {
            let face = |x: &crate::companion::FaceOwn| Value::List(vec![num(x.on_mesh.part.0), x.on_mesh.state.map_or(Value::Null, |s| num(s.0)), Value::List(x.at.iter().map(|p| nums(p)).collect())]);
            Value::List(faces.iter().map(face).collect())
        }
    };
    let layers = s.layers.iter().filter(|l| drawn(l)).map(|l| {
        let or_null = |v: Option<Value>| v.unwrap_or(Value::Null);
        let mut parts = vec![num(l.opacity), text(blend_name(l.blend)), or_null(l.file.as_ref().map(raster)), or_null(l.fill.as_ref().map(fill)), or_null(l.mask.as_ref().map(mask))];
        // A recipe: what it is, the own style and the fonts' hashes, so a changed style or font is a change. The stamps of stacks
        // without one are what they were.
        parts.extend(recipe_key(entry, s.size, l).map(|k| text(sha256_text(&k))));
        Value::List(parts)
    });
    sha256_text(&stringify(&Value::List(vec![num(1.0), nums(&s.size), Value::List(layers.collect())]), None))
}

/// What layer `layer` of stack `s` shows, as a hash: whether it shows, its strength, its settings, its tiles and its painted mask's, and
/// its recipe with the own style and the fonts that names. By it a view tells that an edit changed the layer; a text's changes no tile.
/// A hidden layer has one too, of what it would show.
pub fn layer_stamp(entry: &Arc<SurfaceEntry>, s: &PaintStack, layer: &PaintLayer) -> Result<String, SohError> {
    // Shown at full strength for the hash, so a hidden layer's look still counts; whether it shows, and how much, beside it.
    let alone = PaintStack { layers: vec![PaintLayer { visible: true, opacity: 1.0, ..layer.clone() }], ..s.clone() };
    let parts = vec![Value::Bool(layer.visible), num(layer.opacity), text(stamp_of(entry, &alone, true))];
    Ok(sha256_text(&stringify(&Value::List(parts), None)))
}

/// The mark a commit leaves in the stack of texture `t`: its stamp, and for a stack drawn by where the faces' texels lie (a
/// face-set mask, a gradient) a hash of what those come to texel by texel, in place of where they are in feet: moved UVs
/// make the sheet out of date, and a part moved with its mask doesn't. Only for a stack stack_trouble passes.
pub fn commit_mark(d: &Arc<Design>, entry: &Arc<SurfaceEntry>, t: &SurfaceTexture) -> Result<String, SohError> {
    let Some(s) = stack_of(entry, t) else { return Ok(String::new()) };
    if reads_faces(&s) { Ok(format!("{}+{}", stamp_of(entry, &s, false), laid_hash(entry, d, t, &s)?)) } else { Ok(stamp_of(entry, &s, true)) }
}

/// The stack of a texture that is on a slot and whose layers can be drawn.
fn drawable(entry: &Arc<SurfaceEntry>, t: &SurfaceTexture) -> Option<Text> {
    match &t.source {
        TextureSource::Stack(id) if t.place.is_some() && stack_trouble(entry, &id.to_string()).is_none() => Some(id.clone()),
        _ => None,
    }
}

/// Whether texture `t`'s sheet is out of date with its layers: it is on a slot, its stack can be drawn, and what the stack
/// shows now isn't what the sheet was drawn from. A texture with no stack, no slot, a place that can't be its own
/// (misplaced_stacks) or layers that can't be drawn has nothing to commit.
pub fn needs_commit(d: &Arc<Design>, entry: &Arc<SurfaceEntry>, t: &SurfaceTexture) -> Result<bool, SohError> {
    if drawable(entry, t).is_none() || misplaced_stacks(d, entry)?.iter().any(|x| x.texture == t.id) {
        return Ok(false);
    }
    let committed = stack_of(entry, t).and_then(|s| s.committed.clone());
    Ok(committed != Some(Text::from(commit_mark(d, entry, t)?.as_str())))
}

/// `entry` with the stacks of textures `ids` marked as drawn on their sheets in `d`; textures with no stack are passed over.
pub fn mark_committed(d: &Arc<Design>, entry: &Arc<SurfaceEntry>, ids: &[String]) -> Result<Arc<SurfaceEntry>, SohError> {
    let wanted: HashSet<&str> = ids.iter().map(String::as_str).collect();
    let mut stacks = None;
    for t in entry.textures.iter().filter(|t| wanted.contains(&*t.id.to_string())) {
        let (Some(id), Some(s)) = (drawable(entry, t), stack_of(entry, t)) else { continue };
        let committed = Some(Text::from(commit_mark(d, entry, t)?.as_str()));
        let all = stacks.get_or_insert_with(|| entry.stacks.as_deref().cloned().unwrap_or_default());
        all.insert(id, Arc::new(PaintStack { committed, ..(*s).clone() }));
    }
    Ok(stacks.map_or_else(|| entry.clone(), |s| Arc::new(SurfaceEntry { stacks: Some(Arc::new(s)), ..(**entry).clone() })))
}

/// Hashes tiles of the drawn layers of every stack in `entry` that no stamp has hashed yet, at most `limit` of them (16 KB
/// each), so a screen can make the hashes ready a few at a time and then ask needs_commit, which would otherwise hash them
/// all at once. True when none is left to hash.
pub fn warm_stamps(entry: &Arc<SurfaceEntry>, limit: f64) -> bool {
    let mut left = if limit > 0.0 { limit.floor() } else { 0.0 };
    let stacks = entry.stacks.iter().flat_map(|s| s.values()).filter(|s| s.as_read.is_none());
    for l in stacks.flat_map(|s| s.layers.iter()).filter(|l| drawn(l)) {
        let mask = if let Some(LayerMask::File { file, .. }) = &l.mask { Some(file) } else { None };
        let pictures = l.recipe.iter().flat_map(|r| r.pictures()).map(|p| &p.file);
        for r in l.file.iter().chain(mask).chain(pictures).filter_map(|f| pixels_at(entry, f)) {
            for t in r.tiles.iter().flatten().filter(|t| t.sha256.get().is_none()) {
                if left == 0.0 {
                    return false;
                }
                t.sha256.get_or_init(|| digest(&t.px));
                left -= 1.0;
            }
        }
    }
    true
}
