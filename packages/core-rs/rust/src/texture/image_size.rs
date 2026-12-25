// SPDX-License-Identifier: MIT
//! The size in px of what a palette slot shows: an image's own, or its library texture's.

use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::header::{Slot, LIBRARY_TEXTURE_COUNT};
use crate::format::parts::PartId;
use crate::knowledge::textures::texture_library;
use crate::planned::Makers;
use crate::texture::image::png_size;
use crate::vec3::Vec2;
use std::sync::Arc;

/// The size of the hull material's plate, which slot 1 shows when it holds no image. The game picks the plate by the
/// hull's material (OpenShoresMain@1c4a45c src/lib/data/designs/auscdesign.cpp:1735-1763) from seven library textures
/// (OpenShoresMain@1c4a45c src/lib/graphics/augleffects.cpp:828-867), each 256 x 256 in the bundled files.
const HULL_PLATE_SIZE: Vec2 = [256.0, 256.0];

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// A library texture's own size: an id past the end shows ConstructionZone (render/library.ts libraryTextureRule).
pub fn library_size(id: PartId) -> Vec2 {
    let all = texture_library();
    all.get(id.0 as usize).filter(|_| id.0 < LIBRARY_TEXTURE_COUNT).unwrap_or(&all[0]).size.map(Into::into)
}

/// A stored image's [width, height], or null when its header can't be read or gives a side of 0.
pub fn stored_size(png: &[u8]) -> Option<Vec2> {
    png_size(png).ok().filter(|[w, h]| *w > 0.0 && *h > 0.0)
}

/// imageSizeOf(d, slot): the [width, height] in px of what slot `slot` shows: its stored image's own size, else its library texture's real one (ConstructionZone's for an id past the library, and for a slot the palette doesn't have), ...
pub fn image_size_of(d: &Arc<Design>, slot: u8) -> Result<Vec2, SohError> {
    Ok(shown_size(d.head.header.slots.get(slot as usize), slot))
}

/// imageSizeOf for a caller that has read the palette: what slot `slot` shows when the palette holds `s` there.
pub fn shown_size(s: Option<&Slot>, slot: u8) -> Vec2 {
    let own = s.and_then(|s| s.image.as_ref()).and_then(|i| stored_size(&i.png.bytes));
    own.unwrap_or_else(|| if slot == 1 { HULL_PLATE_SIZE } else { library_size(PartId(s.map_or(0, |s| s.tex_lib_id))) })
}

/// How many of an image's texels a UV unit spans each way, over their geometric mean: [1, 1] for a square image, so UVs times it are in square texels and a density measured on them is the same.
pub fn texel_shape(size: &Vec2) -> Vec2 {
    let [w, h] = *size;
    if w == h {
        return [1.0, 1.0];
    }
    let mean = (w * h).sqrt();
    [w / mean, h / mean]
}

/// An image's width over its height: what a repeat's v is multiplied by so that it is as high as its shape makes it (1 for a square image).
pub fn aspect_of(size: &Vec2) -> f64 {
    size[0] / size[1]
}
