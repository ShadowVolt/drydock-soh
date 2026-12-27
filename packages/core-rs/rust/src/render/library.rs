// SPDX-License-Identifier: MIT
//! The game's library textures and its own pictures, and Drydock's icon set, from the copies bundled with the core, whose
//! bytes the host gives before (`give_file`) or when one is first asked for (`boundary::host_file`: a worker, Node); and a
//! tree of the game's source texts, for the little that is read from one, when the host has found one. A file the host
//! hasn't is as one that can't be read.

use crate::boundary::host_file;
use crate::format::clamp::clamps_in_v;
use crate::planned::Makers;
use crate::render::library_files::LIBRARY_FILES;
use crate::render::picture_files::PICTURE_FILES;
use crate::render::sampler::{decode_texture, Texture};
use crate::texture::palette::PictureLook;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock, PoisonError, RwLock};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// A tree of the game's source texts, by their paths in it.
#[derive(Clone, Default)]
pub struct TextureLibrary {
    pub root: String,
    pub files: HashMap<String, String>,
}

impl TextureLibrary {
    /// A source file's text by its path in the tree; None when absent.
    pub fn source(&self, path: &str) -> Option<&str> {
        self.files.get(path).map(String::as_str)
    }
}

/// How the game loads library id `id` (AuTextureLibItem::LibraryTexture, OpenShoresMain@ae5f268
/// src/lib/graphics/augleffects.cpp:672-692).
#[derive(Clone, Copy)]
pub struct LibraryTextureRule {
    /// The id whose image shows: an id past the end reads item 0, ConstructionZone (LibraryTextureItem,
    /// OpenShoresMain@ae5f268 src/lib/graphics/augleffects.cpp:815-824).
    pub shown_id: u16,
    /// 'clamp' for ids 122 to 128 (clampEdges 3: GL_REPEAT across, GL_CLAMP_TO_EDGE up and down, OpenShoresMain@ae5f268
    /// src/lib/graphics/augleffects.cpp:1196-1200); u always repeats.
    pub wrap_v: LibraryTextureRuleWrapV,
    /// Every library texture is mipmapped, GL_LINEAR.
    pub mipmaps: bool,
    /// 51 for 122 (OldSpacecraftTexture, OpenShoresMain@ae5f268 src/lib/graphics/augleffects.cpp:655-667): a texel with
    /// alpha at or below it gets alpha 0, its RGB kept; else None.
    pub clear_at_or_below: Option<u8>,
}

named! {
    /// What a library texture does past its top and bottom.
    pub enum LibraryTextureRuleWrapV {
        Repeat = "repeat",
        Clamp = "clamp",
    }
}

const OLD_SPACECRAFT: u16 = 122;
const GLASS_ALPHA: u8 = 51;

/// How the game loads library id `id`: which image shows, how it wraps and what of its alpha is cut. 122 goes through
/// OldSpacecraftTexture; 122 to 128 clamp up and down, as the format layer says (format/clamp.rs), so the notes and the
/// draw agree.
pub fn library_texture_rule(id: u16) -> LibraryTextureRule {
    let shown_id = if usize::from(id) < LIBRARY_FILES.len() { id } else { 0 };
    let wrap_v = if clamps_in_v(shown_id) { LibraryTextureRuleWrapV::Clamp } else { LibraryTextureRuleWrapV::Repeat };
    LibraryTextureRule { shown_id, wrap_v, mipmaps: true, clear_at_or_below: (shown_id == OLD_SPACECRAFT).then_some(GLASS_ALPHA) }
}

// ------------------------------------------------------------------ what the host gives

named! {
    /// Which of the bundled folders a file is of.
    pub enum Bundled {
        Textures = "textures",
        Pictures = "pictures",
        Icons = "icons",
        Models = "models",
        Bodies = "bodies",
    }
}

/// A bundled file, and the texture it decodes to once that is asked.
pub struct GivenFile {
    pub bytes: Arc<[u8]>,
    pub(crate) made: OnceLock<Option<Arc<Texture>>>,
    /// Of a library texture, what a custom image is told to be a copy of it by (texture/palette.rs).
    pub(crate) look: OnceLock<Option<PictureLook>>,
}

impl GivenFile {
    pub fn new(bytes: Arc<[u8]>) -> Self {
        GivenFile { bytes, made: OnceLock::new(), look: OnceLock::new() }
    }
}

#[derive(Default)]
struct Given {
    /// By name; None for one the host was asked for and hasn't, or took away.
    files: [HashMap<String, Option<Arc<GivenFile>>>; 5],
    /// None before it is given or asked for.
    library: Option<Option<Arc<TextureLibrary>>>,
}

/// `host_file`'s folder for the source tree, and what is read of one (render/single_user.rs).
const SOURCE_FOLDER: u32 = 3;
/// Its folder for the models: 4 is the fonts' (texture/font.rs), and 0 to 2 the other bundled ones' own numbers.
const MODELS_FOLDER: u32 = 5;
const BODIES_FOLDER: u32 = 6;
const SOURCE_FILES: [&str; 3] = ["audata/dgempire.cpp", "auutil/austylesheet.h", "auclient/auapp.cpp"];

static GIVEN: OnceLock<RwLock<Given>> = OnceLock::new();

fn given() -> &'static RwLock<Given> {
    GIVEN.get_or_init(RwLock::default)
}

/// Gives a bundled file's bytes, or takes it away.
pub fn give_file(of: Bundled, name: &str, bytes: Option<Vec<u8>>) {
    let mut g = given().write().unwrap_or_else(PoisonError::into_inner);
    g.files[of as usize].insert(name.to_owned(), bytes.map(given_file));
}

/// Bundled files from the source tree, for a native test: no host gives it any.
#[cfg(any(test, feature = "test-support"))]
pub fn give_from_tree(of: Bundled, folder: &str, names: &[&str]) {
    for name in names {
        let bytes = std::fs::read(format!("{}/../../../assets/{folder}/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap_or_else(|e| panic!("{folder}/{name}: {e}"));
        give_file(of, name, Some(bytes));
    }
}

fn given_file(b: Vec<u8>) -> Arc<GivenFile> {
    Arc::new(GivenFile::new(b.into()))
}

/// Gives the source tree found, or None when there is none.
pub fn give_texture_library(library: Option<TextureLibrary>) {
    given().write().unwrap_or_else(PoisonError::into_inner).library = Some(library.map(Arc::new));
}

/// The source tree the host found; None when there is none.
pub fn texture_library() -> Option<Arc<TextureLibrary>> {
    if let Some(l) = &given().read().unwrap_or_else(PoisonError::into_inner).library {
        return l.clone();
    }
    let text = |f: &str| host_file(SOURCE_FOLDER, f).map(|b| (f.to_owned(), String::from_utf8_lossy(&b).into_owned()));
    let files: HashMap<String, String> = SOURCE_FILES.iter().filter_map(|f| text(f)).collect();
    let found = (!files.is_empty()).then(|| Arc::new(TextureLibrary { root: String::new(), files }));
    given().write().unwrap_or_else(PoisonError::into_inner).library = Some(found.clone());
    found
}

/// A file as the host gave it, or gives it now; None for one it hasn't.
pub fn bundled_file(of: Bundled, name: &str) -> Option<Arc<GivenFile>> {
    if let Some(f) = given().read().unwrap_or_else(PoisonError::into_inner).files[of as usize].get(name) {
        return f.clone();
    }
    let folder = match of {
        Bundled::Models => MODELS_FOLDER,
        Bundled::Bodies => BODIES_FOLDER,
        _ => of as u32,
    };
    let found = host_file(folder, name).map(given_file);
    given().write().unwrap_or_else(PoisonError::into_inner).files[of as usize].insert(name.to_owned(), found.clone());
    found
}

/// Where a folder's files are read from now: 'bundle', or 'none' where the host has given none and hasn't `one` of them.
fn source_of(of: Bundled, one: &str) -> String {
    let some = given().read().unwrap_or_else(PoisonError::into_inner).files[of as usize].values().any(Option::is_some);
    if some || bundled_file(of, one).is_some() { "bundle" } else { "none" }.to_owned()
}

pub fn bundled_icons_source() -> String {
    source_of(Bundled::Icons, "BerthCapt.png")
}

pub fn bundled_textures_source() -> String {
    source_of(Bundled::Textures, LIBRARY_FILES[0])
}

pub fn bundled_pictures_source() -> String {
    source_of(Bundled::Pictures, PICTURE_FILES[0])
}

/// Whether the bundled library textures can be read here.
pub fn bundled_textures_readable() -> bool {
    bundled_library_texture(0).is_some()
}

/// Library texture `id` (0 to 128), from the copy bundled in packages/core-rs/assets/textures, which is the official repo's
/// file unchanged; None for another id or when it wasn't given.
pub fn bundled_library_texture(id: u16) -> Option<Arc<GivenFile>> {
    bundled_file(Bundled::Textures, LIBRARY_FILES.get(usize::from(id))?)
}

/// The game's own picture `file` (one of PICTURE_FILES), from the copy bundled in packages/core-rs/assets/pictures, the
/// official repo's file unchanged; None for another name or when it wasn't given.
pub fn bundled_picture(file: &str) -> Option<Arc<GivenFile>> {
    PICTURE_FILES.contains(&file).then(|| bundled_file(Bundled::Pictures, file)).flatten()
}

/// `file` from Drydock's own icon set for icon parts (packages/core-rs/assets/icons); None for a name that isn't letters with
/// .png or .svg, or when it wasn't given.
pub fn bundled_icon(file: &str) -> Option<Arc<GivenFile>> {
    let stem = file.strip_suffix(".png").or_else(|| file.strip_suffix(".svg"))?;
    (!stem.is_empty() && stem.bytes().all(|b| b.is_ascii_alphabetic())).then(|| bundled_file(Bundled::Icons, file)).flatten()
}

/// A picture of the game's bodies (packages/core-rs/assets/bodies, the official repo's files unchanged), by the names `figure::SkinLook` has: repeating, without mip levels, as
/// CreateTextureFromBitmap's defaults have it (OpenShoresMain@063e763 src/lib/graphics/augleffects.h:939-940). None for another name or when it wasn't given.
pub fn body_picture(file: &str) -> Option<Arc<Texture>> {
    let f = file.ends_with(".png").then(|| bundled_file(Bundled::Bodies, file)).flatten()?;
    f.made.get_or_init(|| decode_texture(&f.bytes).ok().map(Arc::new)).as_ref().map(|t| t.as_drawn(false, true))
}
