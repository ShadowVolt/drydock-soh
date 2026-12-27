// SPDX-License-Identifier: MIT
//! The design's own font files, by the SHA-256 of their bytes, outside the document: each copy of the core (the page, a worker, Claude's
//! server) is given one once. So undo, patches and recovery copies hold none.
//!
//! A recipe names a font by file and hash. The hash alone makes it that font: other bytes under the name are another font, whose letters
//! would change the text without a word, so they are never used. A font that isn't given is no error here: the sheet stays as it was
//! committed. That answer is kept nowhere, as the font can still come.

use crate::companion::surface_sheets::{fonts_of, FontFile, FontName};
use crate::companion::{PaintLayer, SurfaceEntry, Text};
use crate::format::errors::SohError;
use crate::planned::Makers;
use crate::texture::font::{load_font, parse_font, FontChoice, OutlineFont};
use crate::texture::paint::sha256::sha256;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The largest font file: no text font is near it, and one for Chinese or Japanese can be.
pub const MAX_FONT_BYTES: usize = 8 * 1024 * 1024;

static GIVEN: LazyLock<Mutex<HashMap<Text, Arc<OutlineFont>>>> = LazyLock::new(Mutex::default);

/// Keeps a font. Refused when the bytes have another hash, are over 8 MB, or are no TrueType or CFF font.
pub fn give_own_font(sha256_of: &str, bytes: &[u8]) -> Result<(), SohError> {
    let cant = |why: &str| SohError::new(format!("can't use the font file: {why}"));
    if bytes.len() > MAX_FONT_BYTES {
        return Err(cant("it is larger than 8 MB"));
    }
    if own_font(sha256_of).is_some() {
        return Ok(());
    }
    if sha256(bytes) != sha256_of {
        return Err(cant("it isn't the file the design names, as its bytes are others"));
    }
    let font = parse_font(&Arc::from(bytes)).map_err(|e| SohError { message: format!("can't use the font file: {}", e.message), ..e })?;
    GIVEN.lock().unwrap_or_else(PoisonError::into_inner).insert(Text::from(sha256_of), Arc::new(font));
    Ok(())
}

/// The font of that hash, None until it is given.
pub fn own_font(sha256: &str) -> Option<Arc<OutlineFont>> {
    GIVEN.lock().unwrap_or_else(PoisonError::into_inner).get(&Text::from(sha256)).cloned()
}

/// The font a recipe names; None for a file that isn't given.
pub fn font_of(f: &FontName) -> Result<Option<Arc<OutlineFont>>, SohError> {
    match f {
        FontName::Lcars => load_font(&FontChoice::Lcars).map(Some),
        FontName::Sans => load_font(&FontChoice::Sans).map(Some),
        FontName::File { sha256, .. } => Ok(own_font(&sha256.to_string())),
    }
}

/// The font file layer `l` is drawn with, its text's or its own style's, when that isn't given.
pub fn missing_font(entry: &SurfaceEntry, l: &PaintLayer) -> Option<FontFile> {
    match fonts_of(entry, l)? {
        FontName::File { file, sha256 } if own_font(&sha256.to_string()).is_none() => Some(FontFile { file: file.clone(), sha256: sha256.clone() }),
        _ => None,
    }
}

/// Refuses, in the words of the edit `what`, a layer whose font isn't there: for every edit that has to draw it anew.
pub fn check_font(entry: &SurfaceEntry, l: &PaintLayer, what: &str) -> Result<(), SohError> {
    let Some(f) = missing_font(entry, l) else { return Ok(()) };
    Err(SohError::new(format!(
        "{what}: {} is drawn with the font file {}, which isn't in the textures folder beside the design, or isn't the same file any more. Put the file back and open the design again, or give the layer another font. Nothing was changed.",
        l.name, f.file
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_very_bytes_are_the_font() {
        let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../assets/fonts/Inter.ttf")).unwrap();
        let hash = sha256(&bytes);
        let name = |sha256: &str| FontName::File { file: "textures/Mine.ttf".into(), sha256: sha256.into() };
        let other = "0".repeat(64);
        assert!(give_own_font(&other, &bytes).unwrap_err().message.contains("its bytes are others"));
        assert!(font_of(&name(&other)).unwrap().is_none());
        let bad = b"no font";
        assert!(give_own_font(&sha256(bad), bad).unwrap_err().message.contains("not a font file"));
        give_own_font(&hash, &bytes).unwrap();
        assert!(font_of(&name(&hash)).unwrap().is_some());
    }
}
