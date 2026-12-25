// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The game's texture library by name (the TEX_LIBRARY ids). A palette slot holding a library texture stores only the id,
//! so it costs no design memory (AuDesignTex::MemoryUsage grows only with m_Image, OpenShoresMain@ae5f268
//! src/lib/data/designs/audesign.cpp:81-92). Also the texturing techniques the samples use and the named face looks. The
//! tables are in texture_entries.rs.

use super::texture_entries::{LIBRARY, TECHNIQUES};
use crate::api::plain::must_be;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::js::map::JsMap;
use crate::model::args::FromValue;
use crate::planned::Makers;
use crate::vec3::Vec2;
use crate::wire::Value;
use std::sync::OnceLock;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The library textures the v.7b2 archive (from about 2022) has; the rest are a newer client's.
const ARCHIVED: usize = 122;

/// Every library texture, by id (0 to 128). Generated textures are Drydock's default; these are for when a builder asks for
/// one.
pub fn texture_library() -> &'static [LibraryTexture] {
    static ALL: OnceLock<Vec<LibraryTexture>> = OnceLock::new();
    ALL.get_or_init(|| {
        LIBRARY
            .iter()
            .enumerate()
            .map(|(id, &(name, label, file, size, role, tiles, rotatable))| LibraryTexture {
                id: PartId(id as u16),
                name: name.to_owned(),
                label: label.to_owned(),
                file: file.to_owned(),
                size,
                client_only: (id >= ARCHIVED).then_some(true),
                role: role.to_owned(),
                tiles,
                rotatable,
            })
            .collect()
    })
}

/// The techniques the community samples use. Each cites only the samples and the game source.
pub fn texture_techniques() -> &'static [TextureTechnique] {
    static ALL: OnceLock<Vec<TextureTechnique>> = OnceLock::new();
    ALL.get_or_init(|| TECHNIQUES.iter().map(|(name, seen, how)| TextureTechnique { name: (*name).to_owned(), seen_in: seen.iter().map(|s| (*s).to_owned()).collect(), how: (*how).to_owned() }).collect())
}

/// EFF_Capacitor (OpenShoresMain@5972fc2 src/lib/math/auscface.h:64): the effect that loops whenever the ship has capacitor
/// charge.
pub const EFFECT_CAPACITOR: u8 = 30;
/// EFF_Count (OpenShoresMain@5972fc2 src/lib/math/auscface.h:66): effects 0 to 31 exist (31 is EFF_Hull); past them the game
/// reads off its frame table.
pub const SURFACE_EFFECT_COUNT: u8 = 32;

/// The named looks applyLook sets. On opacity: at exactly 1 a face draws with blending off (OpenShoresMain@5972fc2
/// src/lib/math/auscface.cpp:2265-2276), so its partly clear texels draw solid; markingLayer's marks use 0.99, blended yet
/// still solid to the eye; glass is about 0.6.
/// - light strip: the capacitor effect (30) at self-illumination 1, effect UVs over the frame (Normandy's Room 1533).
/// - animated sign: the sign's image at opacity 0.8 with the capacitor effect over the frame, in front of a white backing
///   face that shows through by about a fifth and brightens it (applyLook says when none lies behind). The backing's opacity
///   must be exactly 1: blended faces aren't sorted and write depth, so a backing below 1 may be drawn after the sign and be
///   lost (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:17769-17925).
/// - flat colour: zero surface UVs, so paint gives the color.
/// - glass: opacity 0.6.
/// - lamp: the face's paint at full alpha, so its color covers the texture, and self-illumination 1, so it shows lit whatever
///   the light (Sc.v.glsl's mix toward white). Glow spilling onto the faces around it is a separate step (setCornerGlow), so
///   a lamp never tints the hull by surprise.
pub fn looks() -> &'static JsMap<LookName, Look> {
    static ALL: OnceLock<JsMap<LookName, Look>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut m = JsMap::new();
        m.set(LookName::LightStrip, Look { surface_effect: Some(EFFECT_CAPACITOR), self_illumination: Some(1.0), effect_uv: Some(LookEffectUV::Frame), ..Look::default() });
        m.set(LookName::AnimatedSign, Look { opacity: Some(0.8), surface_effect: Some(EFFECT_CAPACITOR), effect_uv: Some(LookEffectUV::Frame), ..Look::default() });
        m.set(LookName::FlatColor, Look { surface_uv: Some(LookSurfaceUV::Zero), ..Look::default() });
        m.set(LookName::Glass, Look { opacity: Some(0.6), ..Look::default() });
        m.set(LookName::Lamp, Look { self_illumination: Some(1.0), paint_alpha: Some(1.0), ..Look::default() });
        m
    })
}

/// How far behind an animated sign its white backing face may lie, in feet.
pub const SIGN_BACKING_GAP_FT: f64 = 0.15;

/// One library texture: its id, its TEX_LIBRARY name, the name the designer shows, its image file and what it suits.
#[derive(Clone)]
pub struct LibraryTexture {
    pub id: PartId,
    /// The TEX_LIBRARY name, without TEXLIB_ (what autoUV's material: 'library:`<name>`' takes).
    pub name: String,
    /// The name the game's palette list shows (AuTextureLibItem, OpenShoresMain@ae5f268 src/lib/graphics/augleffects.cpp:48-437).
    pub label: String,
    /// The image file.
    pub file: String,
    /// The image's own [width, height] in pixels, as the bundled file has it.
    pub size: Vec2,
    /// Ids 122 to 128, which the v.7b2 archive (from about 2022) lacks.
    pub client_only: Option<bool>,
    /// What it typically suits, read off its picture; informational, not a recommendation.
    pub role: String,
    /// Whether it is made to repeat (false: a picture, a sign sheet or an atlas).
    pub tiles: bool,
    /// Whether it still looks right turned a quarter turn, so staggering may turn it (autoUV's rotatable default).
    pub rotatable: bool,
}

/// A texturing technique: where the samples use it, and how to make it.
#[derive(Clone)]
pub struct TextureTechnique {
    pub name: String,
    /// Samples (resources/*.SoH) and their part ids where known.
    pub seen_in: Vec<String>,
    pub how: String,
}

named! {
    /// A named face look.
    pub enum LookName {
        LightStrip = "light strip",
        AnimatedSign = "animated sign",
        FlatColor = "flat colour",
        Glass = "glass",
        Lamp = "lamp",
    }
}

/// What a look sets: face attributes, and how it lays the effect UVs and the surface UVs.
#[derive(Clone, Default)]
pub struct Look {
    pub opacity: Option<f64>,
    pub self_illumination: Option<f64>,
    pub surface_effect: Option<u8>,
    /// 'frame': each face spans the whole effect frame; 'flat': all (0, 0), one texel.
    pub effect_uv: Option<LookEffectUV>,
    /// 'zero': every surface UV (0, 0), so the face shows one texel: a flat color for paint.
    pub surface_uv: Option<LookSurfaceUV>,
    /// The paint's alpha, 0 to 1 (1 is the game's 255): the face's own paint color kept, white where it has none.
    pub paint_alpha: Option<f64>,
}

named! {
    /// What a look sets: face attributes, and how it lays the effect UVs and the surface UVs.
    pub enum LookEffectUV {
        Frame = "frame",
        Flat = "flat",
    }
}

named! {
    /// What a look sets: face attributes, and how it lays the effect UVs and the surface UVs.
    pub enum LookSurfaceUV {
        Zero = "zero",
    }
}

/// A library texture's name by id, or the id as text past the library's end.
pub fn library_texture_name(id: u16) -> String {
    LIBRARY.get(usize::from(id)).map_or_else(|| id.to_string(), |t| t.0.to_owned())
}

/// A library texture's id from its name (any case; 'library:' in front is allowed) or its id as text; None when none.
pub fn library_texture_id(name: &str) -> Option<u16> {
    const AHEAD: &str = "library:";
    let n = name.get(..AHEAD.len()).filter(|s| s.eq_ignore_ascii_case(AHEAD)).map_or(name, |_| &name[AHEAD.len()..]).trim_matches(crate::js::jsnum::is_js_whitespace);
    if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) {
        return n.parse().ok().filter(|id| usize::from(*id) < LIBRARY.len());
    }
    let n = n.to_lowercase();
    LIBRARY.iter().position(|t| t.0.to_lowercase() == n).map(|k| k as u16)
}

impl FromValue for LookName {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let named = if let Value::Str(s) = v { LookName::from_name(s) } else { None };
        named.ok_or_else(|| must_be(place, &format!("one of {}", LookName::ALL.iter().map(|l| format!("'{}'", l.name())).collect::<Vec<_>>().join(", "))))
    }
}
