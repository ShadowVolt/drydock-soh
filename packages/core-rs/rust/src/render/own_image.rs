// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! What each own-textured part shows in the game's designer, for a viewer that draws the design as the designer does:
//! DaDesigner builds an own-textured part's buffers from its OwnTexture and its ordinary RenderTriangles
//! (OpenShoresMain@ae5f268 src/lib/atom/entities/design/dadesigner.cpp:4382-4451) and binds the picture as surface texture 0
//! only (OpenShoresMain@ae5f268 src/lib/atom/entities/design/dadesigner.cpp:5144-5148), so the part's slot-0 faces show it,
//! keeping their own paint, opacity and glow, and its other faces show their palette slots. The rules are core's 'edit' look
//! (own_textures.rs); this module only names and hands out what it draws.

use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::SKETCH;
use crate::format::parts::{Part, PartId};
use crate::planned::Makers;
use crate::render::icon_parts::{drydock_icon_key, uses_drydock_icon, IconParts};
use crate::render::lighting::Look;
use crate::render::own_textures::{
    drawn_by_designer, is_bright_own, is_own_textured, name_text, own_picture_file, own_texture, sketch_file_path, sketch_texture, ShownEmpire, SketchTextureResult,
};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// What a part shows on its slot-0 faces instead of the palette, as the game's designer draws it (own_picture).
#[derive(Clone)]
pub struct OwnPicture {
    /// 'picture:`<file>`' (a screen's type icon, a station's console bitmap, 'picture:ImperiumFlag.png' for every Empire
    /// Flag), 'name:`<the part's own text>`' ('name:Spacecraft Name' and the like), 'icon:`<PartTypeName>`' for an icon part
    /// drawn with Drydock's icons ('icon:ItemSpot+c_Hammer.png' for a spot holding a commodity) or 'sketch:`<stored path>`':
    /// one key per picture or text.
    pub key: String,
    /// Self-illumination 1 on every face of the part: the screens and stations whose RenderTriangles set it (is_bright_own),
    /// not the life-support screen.
    pub bright: bool,
}

/// Which pictures icon parts show (ICON_PART_TYPES): Drydock's own icons (when left out) or the game designer's.
#[derive(Clone, Default)]
pub struct IconPartsOption {
    pub icon_parts: Option<IconParts>,
}

/// The picture's pixels as core samples it in the 'edit' look (own_texture_image).
#[derive(Clone)]
pub struct OwnTextureImage {
    pub key: String,
    pub w: u32,
    pub h: u32,
    /// RGBA, top row first.
    pub px: Arc<[u8]>,
    pub wrap_u: OwnTextureImageWrap,
    pub wrap_v: OwnTextureImageWrap,
    pub mipmaps: bool,
    /// What core's 'edit' look says of the picture, if anything.
    pub note: Option<String>,
}

named! {
    /// What a picture does past its edges.
    pub enum OwnTextureImageWrap {
        Repeat = "repeat",
        Clamp = "clamp",
    }
}

#[derive(Clone, Default)]
pub struct OwnTextureImageOpts {
    pub sketch: Option<Vec<u8>>,
    pub icon_parts: Option<IconParts>,
}

/// The first part of an id in the file.
fn part_of(d: &Design, part: PartId) -> Option<&Arc<Part>> {
    if d.parts.ids() == d.parts.len() { d.parts.held(part) } else { d.parts.iter().find(|p| p.id == part) }
}

/// A design's name as text.
pub(crate) fn name_of(d: &Design) -> Option<String> {
    d.head.name.as_deref().map(String::from_utf16_lossy)
}

/// What part `part` (by id) shows on its slot-0 faces instead of the palette, as the game's designer draws it; None for a
/// part without its own texture, or one the design doesn't have.
pub fn own_picture(d: &Arc<Design>, part: PartId, o: &IconPartsOption) -> Result<Option<OwnPicture>, SohError> {
    Ok(part_of(d, part).and_then(|p| picture_of(d, p, o.icon_parts)))
}

fn picture_of(d: &Design, p: &Arc<Part>, icons: Option<IconParts>) -> Option<OwnPicture> {
    // Drydock's icon only where the designer draws the part (a spot whose commodity has no icon isn't).
    if icons != Some(IconParts::Game) && uses_drydock_icon(p.ty) && drawn_by_designer(p) {
        return Some(OwnPicture { key: drydock_icon_key(p), bright: false });
    }
    // A Sketch shows the player's own image, keyed by the path it stores (the caller reads it: sketch_path).
    if let Some(path) = sketch_file_path(p) {
        return Some(OwnPicture { key: format!("sketch:{path}"), bright: false });
    }
    if !is_own_textured(p.ty, &Look::Edit) {
        return None;
    }
    if let Some(text) = name_text(p.ty, Look::Edit, name_of(d).as_deref(), None) {
        return Some(OwnPicture { key: format!("name:{text}"), bright: false });
    }
    own_picture_file(p.ty, Look::Edit, Some(p)).map(|file| OwnPicture { key: format!("picture:{file}"), bright: is_bright_own(p.ty) })
}

/// The path of the image Sketch part `part` (by id) names, as stored (AuScSketch m_FilePath, a path on the designer's
/// computer: OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.h:10402); None for another part or one naming none. Core
/// never reads it: the caller reads it under its own file rules and passes the bytes to own_texture_image or a render.
pub fn sketch_path(d: &Arc<Design>, part: PartId) -> Option<String> {
    part_of(d, part).and_then(|p| sketch_file_path(p))
}

/// Whether the game's designer draws part `part` (by id) at all: false for an old-style console (OpenShoresMain@ae5f268
/// src/lib/atom/entities/design/dadesigner.cpp:4316-4323) and for an item or vehicle spot whose commodity has no icon
/// (OpenShoresMain@ae5f268 src/lib/atom/entities/design/dadesigner.cpp:4441-4447), true otherwise (a part the design
/// doesn't have included). Core's 'edit' look leaves the same parts out.
pub fn drawn_in_designer(d: &Arc<Design>, part: PartId) -> bool {
    part_of(d, part).is_none_or(drawn_by_designer)
}

/// The pixels of part `part`'s picture as core samples it in the 'edit' look: pictures clamped both ways and mipmapped
/// (clampEdges 1, OpenShoresMain@ae5f268 src/lib/graphics/augleffects.cpp:1191-1195), names clamped without mip levels, as
/// name_texture makes them; a Sketch's image from the bytes in `opts.sketch` (a PNG or BMP, read by the caller), clamped and
/// mipmapped. None for a part own_picture gives None for, when the picture can't be read here (core then draws its plain
/// panel), and for a Sketch without bytes or whose bytes don't decode within the limits (its plain faces show).
pub fn own_texture_image(d: &Arc<Design>, part: PartId, opts: &OwnTextureImageOpts) -> Result<Option<OwnTextureImage>, SohError> {
    let Some((p, pic)) = part_of(d, part).and_then(|p| Some((p, picture_of(d, p, opts.icon_parts)?))) else { return Ok(None) };
    let (t, note) = if p.ty == SKETCH {
        match opts.sketch.as_deref().map(sketch_texture).transpose()? {
            Some(SketchTextureResult::Texture(t)) => (t, None),
            _ => return Ok(None),
        }
    } else {
        match own_texture(p.ty, Look::Edit, name_of(d).as_deref(), &ShownEmpire::default(), Some(p), opts.icon_parts)? {
            Some(o) if !o.placeholder => (o.tex, o.note),
            _ => return Ok(None),
        }
    };
    let wrap = |clamp: bool| if clamp { OwnTextureImageWrap::Clamp } else { OwnTextureImageWrap::Repeat };
    Ok(Some(OwnTextureImage {
        key: pic.key,
        w: t.w,
        h: t.h,
        px: t.px.clone(),
        wrap_u: wrap(t.clamp_u),
        wrap_v: wrap(t.clamp_v),
        mipmaps: !t.no_mips,
        note,
    }))
}
