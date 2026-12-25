// SPDX-License-Identifier: MIT
//! A layer's file, changed by another program, taken into the design (texture/paint/outside.ts): the step that gives the
//! layer (or its painted mask) the file's pixels and, unless they were fitted to the layer, the file itself with the hash of
//! its bytes: a save then knows the file holds them, and the file's next change comes in by itself. Whether to take it is the
//! host's to judge (host/outside.ts).

use crate::companion::surface_paint::{files_named, layer_file_of, lower, pixels_at, with_stack};
use crate::companion::{LayerMask, PaintLayer, PaintStack, Raster, Text};
use crate::format::errors::SohError;
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use crate::texture::paint::raster::{sees_through, shared_raster};
use crate::texture::paint::stack::{same_layer, stack_edit};
use std::sync::Arc;

/// Adds the edits this file brings: none. The host makes TakeLayerFile itself (Edit::internal).
pub fn register(_: &mut Makers) {}

/// Layer `layer` of texture `texture` (its painted mask with `mask`) with the pixels `raster`, read from `file`. `sha256`: the
/// hash of that file when it holds just these pixels: it is the layer's file from here on, whichever it had (a save may have
/// put it in another). None, or a file something else in the list names by now, leaves the layer's record as it is.
#[derive(Clone)]
pub struct TakeLayerFile {
    pub texture: Text,
    pub layer: Text,
    pub mask: bool,
    pub file: Text,
    pub raster: Arc<Raster>,
    pub sha256: Option<Text>,
}

impl Op for TakeLayerFile {
    fn label(&self) -> String {
        "Load changed file".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        const WHAT: &str = "can't load the changed file";
        let file = &self.file;
        stack_edit(before, WHAT, &self.texture, |x| {
            let found = x.s.layers.iter().position(|l| l.id == self.layer).and_then(|i| Some((i, layer_file_of(&x.s.layers[i], self.mask)?)));
            let Some((at, own)) = found else { return Err(SohError::new(format!("{WHAT}: {} has no such layer now. Nothing was changed.", x.t.name))) };
            let l = &x.s.layers[at];
            let was = pixels_at(x.entry, &own);
            let now = shared_raster(&self.raster, was.as_ref());
            let sha256 = self.sha256.as_ref().filter(|_| *file == own || !files_named(x.entry).has(&lower(file)));
            let next = match sha256 {
                None => l.clone(),
                sha256 if self.mask => PaintLayer { mask: Some(LayerMask::File { file: file.clone(), sha256: sha256.cloned() }), ..l.clone() },
                sha256 => PaintLayer { file: Some(file.clone()), sha256: sha256.cloned(), ..l.clone() },
            };
            if was.as_ref().is_some_and(|was| Arc::ptr_eq(was, &now)) && same_layer(&next, l) {
                return Ok(None);
            }
            let to = if sha256.is_some() { file.clone() } else { own };
            let into = if self.mask { format!("the mask of {}", l.name) } else { l.name.to_string() };
            let mut notes = vec![format!("Loaded {file} into {into} of {}.", x.t.name)];
            if !self.mask && at != 0 && was.is_some_and(|was| sees_through(&was)) && !sees_through(&now) {
                notes.push(format!("{} has no transparency now, so it covers the layers under it.", l.name));
            }
            let mut layers = x.s.layers.clone();
            layers[at] = next;
            let s = Arc::new(PaintStack { layers, ..(**x.s).clone() });
            Ok(Some((with_stack(x.entry, x.id, &s, Some(&[(to, now)].into_iter().collect())), notes)))
        })
    }
}
