// SPDX-License-Identifier: MIT
//! The files the core works with and can't read itself: a host gives them once, before the first call that needs one.
//! Without one, the function that needs it refuses in words or draws its stand-in, as the original does where a file is
//! missing.

use super::ops;
use crate::api::plain_out::{plain, plain_names};
use crate::checks::modules::module_info;
use crate::format::binary::Bytes;
use crate::ops::Ops;
use crate::render::commodity_icons::commodity_icon;
use crate::render::library::{give_file, give_texture_library, Bundled, TextureLibrary};
use crate::texture::font::{give_font, give_panel_font, FontChoice};
use crate::texture::fonts::give_own_font;
use crate::wire::SohError;

pub fn register(ops: &mut Ops) {
    ops!(ops, "files.font" => font, "files.file" => file, "files.source" => source, "files.icon" => icon, "files.ownFont" => own_font);
}

plain_names!(Bundled);

pub struct FontAsk {
    /// `lcars`, `sans` or `pixel`.
    pub name: String,
    pub bytes: Bytes,
}
/// A font file of the user's, by the SHA-256 of its bytes: 64 lower-case hex digits.
pub struct OwnFontAsk {
    pub sha256: String,
    pub bytes: Bytes,
}
/// A bundled file by its folder and name; `bytes` None takes it away.
pub struct FileAsk {
    pub of: Bundled,
    pub name: String,
    pub bytes: Option<Bytes>,
}
/// The game's source tree a host found, its texture library's text files by path; `root` None for none.
pub struct SourceAsk {
    pub root: Option<String>,
    pub files: Vec<SourceFile>,
}
pub struct SourceFile {
    pub path: String,
    pub text: String,
}
/// The icon file of a module's commodity (`moduleIconFile`); None for one that is no module.
pub struct IconAsk {
    pub commodity: u16,
}
plain! {
    FontAsk { name, bytes }
    OwnFontAsk { sha256, bytes }
    FileAsk { of, name, bytes }
    SourceAsk { root, files }
    SourceFile { path, text }
    IconAsk { commodity }
}

pub fn font(a: FontAsk) -> Result<(), SohError> {
    let choice = match &a.name[..] {
        "lcars" => FontChoice::Lcars,
        "sans" => FontChoice::Sans,
        // The two of the station panels, which are no choice of a user's.
        "panel" => return give_panel_font(false, a.bytes),
        "panelBold" => return give_panel_font(true, a.bytes),
        // It is drawn from a table of the core's own, so no file is needed.
        "pixel" => return Ok(()),
        name => return Err(SohError::arg(format!("no bundled font is named {name}"))),
    };
    give_font(&choice, a.bytes);
    Ok(())
}

pub fn own_font(a: OwnFontAsk) -> Result<(), SohError> {
    give_own_font(&a.sha256, &a.bytes)
}

pub fn file(a: FileAsk) -> Result<(), SohError> {
    give_file(a.of, &a.name, a.bytes.map(|b| b.to_vec()));
    Ok(())
}

pub fn source(a: SourceAsk) -> Result<(), SohError> {
    give_texture_library(a.root.map(|root| TextureLibrary { root, files: a.files.into_iter().map(|f| (f.path, f.text)).collect() }));
    Ok(())
}

pub fn icon(a: IconAsk) -> Result<Option<String>, SohError> {
    Ok(module_info(a.commodity).and_then(|m| commodity_icon(f64::from(m.cid))).map(str::to_owned))
}
