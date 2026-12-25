// SPDX-License-Identifier: MIT
//! The texture diagnostics (checks/textures.ts): what a design's palette, slots and effects show in the game. Notes and
//! warnings of Drydock's own; none blocks Finalize.

use crate::checks::blueprint_v2::{CompressedSizeCheck, COMPRESSED_NEAR_LIMIT_TEXT, QUICK_FIGURE_NOTE};
use crate::checks::problem::{designer, Problem, Severity};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::decode_face_attr;
use crate::format::header::{masked_tex_index, Png, DESIGNER_IMAGE_LIMIT_PX, IMAGE_WRITE_LIMIT_PX, LIBRARY_TEXTURE_COUNT, PALETTE_SIZE};
use crate::format::parts::{PartBody, PartId};
use crate::geometry::png::decode_png;
use crate::js::jsnum::{to_js_string, to_locale_en_us};
use crate::mesh::Mesh;
use crate::model::state_parts::decode_state_meshes;
use std::collections::BTreeMap;
use std::sync::Arc;
use crate::planned::Makers;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Every id texture_diagnostics emits. checkDesign makes the last from the compressed-size check (compressed_near_limit).
pub const TEXTURE_DIAGNOSTIC_IDS: [&str; 8] = [
    "face-empty-slot",
    "texture-library-unknown",
    "image-over-designer-limit",
    "image-over-write-limit",
    "image-undecodable",
    "effect-unknown",
    "texture-state-unreadable",
    "compressed-size-near-limit",
];

/// EFF_Count (OpenShoresMain@5972fc2 src/lib/math/auscface.h:66): effects 0 to 31 exist, 31 being EFF_Hull.
const EFFECT_COUNT: u8 = 32;
/// SCTEXI_Material (OpenShoresMain@5972fc2 src/lib/graphics/auglsl.h:45): with no image the game shows the hull material's
/// plating there, whatever the id.
const MATERIAL_SLOT: usize = 1;

/// The faces that share a fault, and the parts they are of, each once, in part order.
#[derive(Default)]
struct Tally {
    parts: Vec<PartId>,
    faces: u32,
}

fn tally(m: &mut BTreeMap<u8, Tally>, k: u8, part: PartId, faces: u32) {
    let e = m.entry(k).or_default();
    if !e.parts.contains(&part) {
        e.parts.push(part);
    }
    e.faces += faces;
}

/// Counts a mesh's faces by the slot and the effect that are wrong: each attribute block is read once, however many faces
/// have it.
fn count_faces(part: PartId, m: &Mesh, unknown: &[bool], on_empty: &mut BTreeMap<u8, Tally>, bad_effect: &mut BTreeMap<u8, Tally>) -> Result<(), SohError> {
    let mut faces = vec![0u32; m.attrs.blocks()];
    for f in 0..m.faces() {
        faces[m.attrs.block_of(f)] += 1;
    }
    for (b, n) in faces.into_iter().enumerate().filter(|(_, n)| *n > 0) {
        let a = decode_face_attr(m.attrs.block(b))?;
        // Slots 0 to 14, and 15, which has none (the game draws slot 14's texture: shown_slot).
        let slot = masked_tex_index(a.tex_index);
        if unknown.get(slot as usize).copied().unwrap_or(true) {
            tally(on_empty, slot, part, n);
        }
        if let Some(e) = a.surface_effect.filter(|e| *e >= EFFECT_COUNT) {
            tally(bad_effect, e, part, n);
        }
    }
    Ok(())
}

/// A PNG's width and height from its IHDR chunk; None when the bytes are too short to hold one.
fn png_size(png: &[u8]) -> Option<(u32, u32)> {
    let at = |i: usize| png.get(i..i + 4).map(|b| b.iter().fold(0u32, |x, y| x << 8 | u32::from(*y)));
    Some((at(16)?, at(20)?))
}

fn list<T: ToString>(xs: &[T]) -> String {
    xs.iter().map(T::to_string).collect::<Vec<_>>().join(", ")
}

/// Why a palette image doesn't decode; None when it does. Kept on the image. A fault that isn't a refusal is passed on.
fn undecodable(png: &Png) -> Result<Option<&str>, SohError> {
    let held = &png.memo.get_or_init(Box::default).undecodable;
    if held.get().is_none() {
        let why = match decode_png(&png.bytes, None) {
            Ok(_) => None,
            Err(e) if e.kind == "SohError" => Some(e.message),
            Err(e) => return Err(e),
        };
        held.get_or_init(|| why);
    }
    Ok(held.get().and_then(Option::as_deref))
}

/// The texture diagnostics for `d`, in a fixed order.
pub fn texture_diagnostics(d: &Arc<Design>) -> Result<Vec<Problem>, SohError> {
    let palette = &d.head.header.slots;
    let mut out = vec![];
    let mut say = |id: &str, severity: Severity, title: String, detail: String, fix: String, parts: &[PartId]| out.push(designer(id, severity, title, detail, fix, parts));
    // A slot with no image and an id past the library: the game shows library texture 0 there
    // (AuTextureLibItem::LibraryTextureItem, OpenShoresMain@5972fc2 src/lib/graphics/augleffects.cpp:822-823). Not slot 1,
    // which shows the hull plating.
    let unknown: Vec<bool> = palette.iter().enumerate().map(|(i, s)| i != MATERIAL_SLOT && s.image.is_none() && s.tex_lib_id >= LIBRARY_TEXTURE_COUNT).collect();

    let (mut on_empty, mut bad_effect) = (BTreeMap::new(), BTreeMap::new());
    let mut unreadable: Vec<PartId> = vec![];
    for p in d.parts.iter() {
        match &p.body {
            PartBody::List { mesh, .. } | PartBody::Quad { mesh, .. } => count_faces(p.id, mesh, &unknown, &mut on_empty, &mut bad_effect)?,
            PartBody::State(_) => match decode_state_meshes(p) {
                Ok(b) => {
                    for m in b.iter().flat_map(|b| b.meshes.iter()) {
                        count_faces(p.id, &m.mesh, &unknown, &mut on_empty, &mut bad_effect)?;
                    }
                }
                // A malformed body: its faces can't be read.
                Err(_) => unreadable.push(p.id),
            },
            PartBody::Path(_) => {}
        }
    }

    let last = PALETTE_SIZE - 1;
    for (slot, e) in &on_empty {
        let why = match palette.get(*slot as usize) {
            None => format!("slot {slot}, which doesn't exist (a design has slots 0 to {last}); the game draws slot {last}'s texture there"),
            Some(s) => format!(
                "slot {slot}, which holds no image and library id {}, past the library's {LIBRARY_TEXTURE_COUNT}; the game draws library texture 0 (ConstructionZone) there",
                s.tex_lib_id
            ),
        };
        say(
            "face-empty-slot",
            Severity::Note,
            format!("{} face{} palette slot {slot}, which holds no image or library texture", e.faces, if e.faces == 1 { " uses" } else { "s use" }),
            format!("They use {why}. Parts: {}.", list(&e.parts)),
            "If those faces should show another texture, put one in that slot (setPaletteSlot) or move them to a slot that has one (setFaceAttributes texIndex, or autoUV with slot).".into(),
            &e.parts,
        );
    }

    let last_id = LIBRARY_TEXTURE_COUNT - 1;
    for (i, s) in palette.iter().enumerate().filter(|(i, _)| unknown[*i]) {
        say(
            "texture-library-unknown",
            Severity::Warning,
            format!("Palette slot {i} holds library id {}, past the library's ids 0 to {last_id}", s.tex_lib_id),
            format!("The library has ids 0 to {last_id}; for any other id the game shows texture 0, ConstructionZone."),
            "If the slot should show something other than ConstructionZone, set it to a library id from TEXTURE_LIBRARY or to an image (setPaletteSlot).".into(),
            &[],
        );
    }

    let sized: Vec<(usize, u32, u32)> =
        palette.iter().enumerate().filter_map(|(i, s)| png_size(&s.image.as_ref()?.png.bytes).map(|(w, h)| (i, w, h))).collect();
    let over = |x: &(usize, u32, u32), limit: u32| x.1 > limit || x.2 > limit;
    // One message an image: a slot over Drydock's write limit gets its warning only, which says what the game does with it
    // too (since 1c4a45c the game's limit and the write limit are both 2048, so the note alone is for one between them).
    let limit = DESIGNER_IMAGE_LIMIT_PX;
    let over_designer: Vec<String> =
        sized.iter().filter(|x| over(x, limit) && !over(x, IMAGE_WRITE_LIMIT_PX)).map(|(i, w, h)| format!("{i} ({w}x{h})")).collect();
    if !over_designer.is_empty() {
        let one = over_designer.len() == 1;
        say(
            "image-over-designer-limit",
            Severity::Note,
            format!("{} palette image{} over {limit} px", over_designer.len(), if one { " is" } else { "s are" }),
            format!(
                "Slot{} {}. The game scales each of them down to fit {limit} px, keeping its shape and with no message, when it opens or finalizes the design, and again on a palette edit there. The memory figure counts each one at that scaled size.",
                if one { "" } else { "s" },
                over_designer.join(", ")
            ),
            format!(
                "To choose how {} scaled, scale {} to {limit} px or less here (resizeToLimit); otherwise the game does it.",
                if one { "it is" } else { "they are" },
                if one { "it" } else { "them" }
            ),
            &[],
        );
    }
    for x in sized.iter().filter(|x| over(x, IMAGE_WRITE_LIMIT_PX)) {
        let game = if over(x, limit) {
            format!(" The game scales it down to fit {limit} px, keeping its shape and with no message, when it opens or finalizes the design.")
        } else {
            String::new()
        };
        say(
            "image-over-write-limit",
            Severity::Warning,
            format!("Palette slot {}'s image is {}x{}, over {IMAGE_WRITE_LIMIT_PX} px", x.0, x.1, x.2),
            format!("Drydock writes palette images up to {IMAGE_WRITE_LIMIT_PX} px a side, the game's own limit, so this slot's image can't be put back as it is (setPaletteSlot refuses it).{game}"),
            format!("Scale it to {IMAGE_WRITE_LIMIT_PX} px or less (resizeToLimit)."),
            &[],
        );
    }
    for (i, s) in palette.iter().enumerate() {
        let Some(image) = &s.image else { continue };
        let Some(why) = undecodable(&image.png)? else { continue };
        let mut why = why.chars();
        let first = why.next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
        say(
            "image-undecodable",
            Severity::Note,
            format!("Palette slot {i}'s image can't be decoded"),
            format!("{first}{}. Renders here show the slot's library texture instead; the game shows that too if it can't read the image, but may read some kinds this can't (an interlaced PNG, or a larger one).", why.as_str()),
            "If the slot should show an image, put it in again as a plain PNG (setPaletteSlot).".into(),
            &[],
        );
    }

    let last_effect = EFFECT_COUNT - 1;
    for (eff, e) in &bad_effect {
        say(
            "effect-unknown",
            Severity::Warning,
            format!("{} face{} surface effect {eff}, past the game's effects 0 to {last_effect}", e.faces, if e.faces == 1 { " has" } else { "s have" }),
            format!(
                "The effects are 0 to {last_effect} (30 is the capacitor, 31 the hull glow). The game looks a face's effect up in a table of {EFFECT_COUNT}, so {eff} reads past its end. Parts: {}.",
                list(&e.parts)
            ),
            "If the faces should show an effect, set one from 0 to 31; clearing it shows none (setFaceAttributes surfaceEffect).".into(),
            &e.parts,
        );
    }
    if !unreadable.is_empty() {
        let one = unreadable.len() == 1;
        let pick = |a: &'static str, b: &'static str| if one { a } else { b };
        let its = pick("its", "their");
        say(
            "texture-state-unreadable",
            Severity::Note,
            format!("The state meshes of {} {} don't decode, so {its} faces weren't checked for slots or effects", pick("part", "parts"), list(&unreadable)),
            format!(
                "The texture checks read every face, state meshes included; {} decode as {its} type, so {its} faces were skipped here.",
                pick("this part's body doesn't", "these parts' bodies don't")
            ),
            format!("Repair or rebuild {}; the other checks may say more about {}.", pick("the part", "the parts"), pick("it", "them")),
            &unreadable,
        );
    }
    Ok(out)
}

/// A designer warning when the figure is within 1% below the limit it is shown against: the game re-writes custom images
/// with Qt's PNG writer and door, gear, lift and turret states in its own order when it opens a file, so its own figure can
/// sit a little above Drydock's (up to 0.6% on the samples measured). Finalize's stop stays the game's rule; this only
/// warns. None when the figure is lower, or over the limit (the game's error says so).
pub fn compressed_near_limit(c: &CompressedSizeCheck) -> Option<Problem> {
    if c.report_error || c.shown_limit <= 0.0 || c.shown < c.shown_limit * 0.99 || c.shown > c.shown_limit {
        return None;
    }
    let grouped = |x: f64| to_locale_en_us(x, 0, 3);
    let quick = if c.exact { String::new() } else { format!("{QUICK_FIGURE_NOTE} ") };
    Some(designer(
        "compressed-size-near-limit",
        Severity::Warning,
        COMPRESSED_NEAR_LIMIT_TEXT.into(),
        format!("Drydock counts {} of {} bytes ({}%) when compressed. {quick}{}", grouped(c.shown), grouped(c.shown_limit), to_js_string(c.percent), c.caveat),
        "Use fewer faces and fewer or smaller custom textures, to leave the game some room.".into(),
        &[],
    ))
}
