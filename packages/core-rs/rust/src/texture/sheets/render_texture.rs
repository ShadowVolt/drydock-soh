// SPDX-License-Identifier: MIT
//! A texture's picture to look at (job 1): its layers in full color, some or all of them, or its piece of the stored sheet. It reads
//! only: nothing changes.

use crate::companion::surface::surface_of;
use crate::companion::surface_paint::{stack_at, with_stack};
use crate::companion::{Companion, PaintLayer, PaintStack, Text, TextureSource};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::js::json::{string_value, stringify};
use crate::js::map::JsMap;
use crate::planned::Makers;
use crate::texture::image::Image;
use crate::texture::paint::flatten::{stack_image, stack_trouble, StackImageO};
use crate::texture::surface_state::{picture_of, piece_of};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// `game`: as the game gets it, else as it is painted. `layers`: these alone, by id.
pub fn render_texture(d: &Arc<Design>, c: &Arc<Companion>, texture: &Text, game: bool, layers: Option<&[Text]>) -> Result<Image, SohError> {
    let refuse = |why: String| SohError::new(format!("{why}."));
    let entry = surface_of(d, c)?;
    let t = entry.textures.iter().find(|x| x.id == *texture).ok_or_else(|| refuse(format!("there is no texture {}", stringify(&string_value(&texture.to_units()), None))))?;
    let slots = &d.head.header.slots;
    if game {
        let shown = t.place.as_ref().and_then(|p| Some((p, slots.get(usize::from(p.slot))?.image.as_ref()?)));
        let (place, image) = shown.ok_or_else(|| refuse(format!("{} is on no slot with a picture, so the game shows none of it", t.name)))?;
        return piece_of(&Image::from_png(&image.png.bytes)?, place.rect.map(|r| r.map(f64::from)).as_ref());
    }
    let TextureSource::Stack(id) = &t.source else {
        if layers.is_some() {
            return Err(refuse(format!("{} isn't painted in layers", t.name)));
        }
        let pic = picture_of(t, slots, &JsMap::new(), &entry, d)?.ok_or_else(|| refuse(format!("{} has no picture of its own (the game's library or the hull material)", t.name)))?;
        return Ok(pic.raw.unwrap_or(pic.img));
    };
    let s = stack_at(&entry, id).ok_or_else(|| refuse(format!("the layers of {} aren't in the companion file", t.name)))?;
    let mut drawn = entry.clone();
    if let Some(only) = layers {
        if let Some(lost) = only.iter().find(|l| !s.layers.iter().any(|x| x.id == **l)) {
            let ids = s.layers.iter().map(|l| l.id.to_string()).collect::<Vec<_>>().join(", ");
            return Err(refuse(format!("{} has no layer {lost}; its layers are {ids}", t.name)));
        }
        let shown = s.layers.iter().map(|l| PaintLayer { visible: only.contains(&l.id), ..l.clone() }).collect();
        drawn = with_stack(&entry, id, &Arc::new(PaintStack { layers: shown, ..(*s).clone() }), None);
    }
    let id = id.to_string();
    if let Some(why) = stack_trouble(&drawn, &id) {
        return Err(refuse(format!("{}'s layers can't be drawn, as {why}", t.name)));
    }
    stack_image(&drawn, &id, &StackImageO { tiles: None, design: Some(d.clone()) })?.ok_or_else(|| refuse(format!("{}'s layers can't be drawn", t.name)))
}
