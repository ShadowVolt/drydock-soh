// SPDX-License-Identifier: MIT
//! A new paint stack (texture/paint/fresh.ts): a picture as the bottom image layer and an empty paint layer above it. Every
//! layer gets a file name of its own that nothing on the list has, so saving a layer never writes over the picture the stack
//! began from.

use crate::companion::surface_paint::{files_named, new_layer_file};
use crate::companion::{Blend, LayerKind, PaintLayer, PaintStack, SurfaceEntry, Text, TextureSource};
use crate::js::jsnum::{is_js_whitespace, js_max, to_js_string};
use crate::js::map::JsSet;
use crate::planned::Makers;
use crate::texture::image::Image;
use crate::texture::paint::raster::{clear_raster, raster_of, Pixels};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

#[derive(Clone)]
pub struct FreshStackResult {
    pub stack: Arc<PaintStack>,
    /// Its layers' pixels by file.
    pub pixels: Pixels,
}

/// The number of a stack's id, 'stack-' and a number from 1 of at most 15 digits; 0 for any other.
fn number_of(id: &Text) -> f64 {
    let n = id.as_str().and_then(|s| s.strip_prefix("stack-")).unwrap_or("");
    let good = (1..=15).contains(&n.len()) && !n.starts_with('0') && n.bytes().all(|b| b.is_ascii_digit());
    if good { n.parse().unwrap_or(0.0) } else { 0.0 }
}

/// The id a new stack takes: 'stack-' and one above the highest number in the list.
pub fn next_stack_id(entry: &Arc<SurfaceEntry>) -> String {
    let held = entry.stacks.iter().flat_map(|s| s.iter().map(|(id, _)| id));
    let named = entry.textures.iter().filter_map(|t| if let TextureSource::Stack(s) = &t.source { Some(s) } else { None });
    let top = held.chain(named).map(number_of).fold(0.0, js_max);
    format!("stack-{}", to_js_string(top + 1.0))
}

/// The stack texture `name` begins with from `img`, and its layers' pixels by file.
pub fn fresh_stack(entry: &Arc<SurfaceEntry>, name: &Text, img: &Image, planned_bytes: Option<f64>) -> FreshStackResult {
    let mut taken: JsSet<String> = files_named(entry).iter().map(|f| f.to_string()).collect();
    let picture = new_layer_file(&mut taken, name);
    let paint = new_layer_file(&mut taken, name);
    let layer = |id: &str, name: Text, kind, file: &Text| PaintLayer {
        id: Text::from(id),
        name,
        kind,
        visible: true,
        opacity: 1.0,
        blend: Blend::Normal,
        mask: None,
        file: Some(file.clone()),
        sha256: None,
        fill: None,
        recipe: None,
        extra: None,
    };
    let trimmed = match name.as_str() {
        Some(s) => Text::from(s.trim_matches(is_js_whitespace)),
        // Half a surrogate pair is no white space, so there is a name; its ends are left as they are.
        None => name.clone(),
    };
    let shown = if trimmed.as_str() == Some("") { Text::from("Picture") } else { trimmed };
    let stack = PaintStack {
        size: [img.width as u16, img.height as u16],
        layers: vec![layer("layer-1", shown, LayerKind::Image, &picture), layer("layer-2", Text::from("Paint"), LayerKind::Paint, &paint)],
        committed: None,
        planned_bytes,
        as_read: None,
        extra: None,
    };
    let pixels = [(picture, raster_of(img, None)), (paint, clear_raster(img.width, img.height))].into_iter().collect();
    FreshStackResult { stack: Arc::new(stack), pixels }
}
