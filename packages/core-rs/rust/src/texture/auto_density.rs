// SPDX-License-Identifier: MIT
//! Auto density: the px per foot a new sheet aims at, from how near the faces are seen, then capped. The target is one
//! texel per screen pixel on a 1080 px tall view at the app's vertical angle (50 degrees, FOV_DEG in the app's
//! camera-math.ts): px per ft = 1080 / (2 x distance x tan 25), the distance boarding distance (50 ft) for the hull's own
//! sheets and standing distance (STANDING_FT, 5 ft) for kit and interior ones. Never below the design's existing sheets of
//! the same role. Caps, in order: 2048 px a side (the game's image limit); the memory left (decoded bytes at the sheet's
//! depth); half the compressed budget left, costing a painted indexed sheet at its worst (one byte a texel).

use crate::checks::blueprint_v2::{compressed_size_check, CompressedSizeOptions};
use crate::checks::data::MAX_MEMORY_BYTES;
use crate::checks::memory::{memory_breakdown, qimage_size_in_bytes};
use crate::companion::surface::surface_of;
use crate::companion::Companion;
use crate::format::design::Design;
use crate::format::errors::{guarded, SohError};
use crate::format::header::IMAGE_WRITE_LIMIT_PX;
use crate::format::part_types::{DECAL, MESH};
use crate::format::parts::PartId;
use crate::js::jsmath::tan;
use crate::js::jsnum::{is_js_whitespace, js_max, js_min, js_round, to_fixed, to_js_string, to_locale_en_us};
use crate::planned::Makers;
use crate::texture::pack_islands::{region_of, to_px};
use crate::texture::screens::draw::STANDING_FT;
use crate::texture::surface_state::{faces_by_slot, has_image};
use crate::vec3::{cross, length_hypot, sub, Vec2};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// How far the hull is seen from: boarding distance, in feet.
pub const BOARDING_FT: f64 = 50.0;

/// The view Auto aims at: its height in px, and its vertical angle in degrees (the app's FOV_DEG).
pub const AUTO_VIEW_PX: f64 = 1080.0;

pub const AUTO_VIEW_FOV_DEG: f64 = 50.0;

/// The share of a sheet that packed islands cover, with their gutters, as Auto sizes a sheet for an area.
pub const AUTO_PACK_FILL: f64 = 0.6;

named! {
    /// Whose sheet it is: the hull's own (seen from boarding distance) or a kit piece's or prop's (seen standing by it).
    pub enum DensityRole {
        Hull = "hull",
        Kit = "kit",
    }
}

/// What Auto chose: the density, the sheet it implies and its costs, the cap that bound ('none' when none did), and why.
#[derive(Clone)]
pub struct AutoDensity {
    pub px_per_ft: f64,
    /// The area of sheet it budgets for, as a square: packing gives the sheet its real sides (atlas-sheet.ts packSheet).
    pub sheet_px: Vec2,
    pub decoded_bytes: f64,
    pub worst_compressed_bytes: f64,
    pub capped: AutoDensityCapped,
    /// The side of the largest square every cap allows at this depth: how far packing may grow the sheet, whatever its shape.
    pub max_side_px: f64,
    pub notes: Vec<String>,
}

named! {
    /// What Auto chose: the density, the sheet it implies and its costs, the cap that bound ('none' when none did), and why.
    pub enum AutoDensityCapped {
        None = "none",
        N2048 = "2048",
        Memory = "memory",
        Compressed = "compressed",
    }
}

/// The px per foot one texel per screen pixel gives at `distance_ft` on the Auto view.
pub fn target_px_per_ft(distance_ft: f64) -> f64 {
    AUTO_VIEW_PX / (2.0 * distance_ft * tan(((AUTO_VIEW_FOV_DEG / 2.0) * std::f64::consts::PI) / 180.0))
}

/// A painted sheet's compressed bytes a texel at its worst: 1-bit an eighth, indexed one, full color four.
fn worst_per_texel(depth: f64) -> f64 {
    if depth == 1.0 {
        1.0 / 8.0
    } else if depth == 8.0 {
        1.0
    } else {
        4.0
    }
}

/// A side on the 8 px grid that keeps mips to 3 whole; under 8 px, whole px (a sheet is never larger than it needs to be).
fn down8(x: f64) -> f64 {
    if x < 8.0 { js_max(1.0, x.floor()) } else { (x / 8.0).floor() * 8.0 }
}

/// down8's other way: the least such side that is no less than `x`.
pub fn up8(x: f64) -> f64 {
    if x <= 7.0 { js_max(1.0, (x - 1e-9).ceil()) } else { (x / 8.0 - 1e-9).ceil() * 8.0 }
}

pub(crate) fn thousands(n: f64) -> String {
    to_locale_en_us(js_round(n), 0, 3)
}

/// auto_density_from's figures.
#[derive(Clone)]
pub struct AutoDensityFrom {
    pub area_ft2: f64,
    pub role: DensityRole,
    pub depth: f64,
    pub existing_px_per_ft: Option<f64>,
    pub memory_free: f64,
    pub compressed_free: f64,
}

/// Auto from its figures: the target for `role` (at least `existing_px_per_ft`), the square sheet it implies for
/// `area_ft2` square feet at AUTO_PACK_FILL (a multiple of 8 px), then the caps in order: 2048 px a side, `memory_free`
/// decoded bytes at `depth`, half of `compressed_free` at the worst. The note names the cap that bound.
pub fn auto_density_from(o: &AutoDensityFrom) -> AutoDensity {
    let (dist, standing) = match o.role {
        DensityRole::Hull => (BOARDING_FT, "boarding"),
        DensityRole::Kit => (STANDING_FT, "standing"),
    };
    let aim = target_px_per_ft(dist);
    let floor = o.existing_px_per_ft.unwrap_or(0.0);
    let mut px_per_ft = js_max(aim, floor);
    let view = format!("one texel a screen pixel at {dist} ft ({standing} distance) on a {AUTO_VIEW_PX} px tall view");
    let mut notes = vec![if floor > aim {
        format!("Auto aims at {} px per foot, the density of the design's other {} sheets, which is above the {} for {view}.", to_fixed(px_per_ft, 2), o.role.name(), to_fixed(aim, 2))
    } else {
        format!("Auto aims at {} px per foot: {view}.", to_fixed(px_per_ft, 2))
    }];
    let side = |k: f64| (js_max(0.0, o.area_ft2) / AUTO_PACK_FILL).sqrt() * k;
    let mut s = up8(side(px_per_ft));
    let mut capped = AutoDensityCapped::None;
    let mut fit_to = |s: &mut f64, limit: f64, why: AutoDensityCapped, because: &str| {
        if *s <= limit {
            return;
        }
        *s = down8(limit);
        px_per_ft = if side(1.0) > 0.0 { *s / side(1.0) } else { px_per_ft };
        capped = why;
        let n = to_js_string(*s);
        notes.push(format!("Capped at {n} x {n} px, {} px per foot: {because}", to_fixed(px_per_ft, 2)));
    };
    let most = f64::from(IMAGE_WRITE_LIMIT_PX);
    fit_to(&mut s, most, AutoDensityCapped::N2048, &format!("the game takes no image over {IMAGE_WRITE_LIMIT_PX} px a side."));
    let bytes = |x: f64| qimage_size_in_bytes(x, x, &o.depth);
    // The largest side whose decoded bytes fit what memory is left.
    let within = |mut x: f64| {
        while x > 8.0 && bytes(x) > o.memory_free {
            x -= 8.0;
        }
        x
    };
    let mut mem_side = within(s);
    if bytes(mem_side) > o.memory_free {
        mem_side = 0.0;
    }
    let texel = match o.depth {
        1.0 => "a bit",
        8.0 => "a byte",
        _ => "four bytes",
    };
    fit_to(&mut s, mem_side, AutoDensityCapped::Memory, &format!("the design has {} bytes of memory left, and the sheet decodes to {texel} a texel.", thousands(js_max(0.0, o.memory_free))));
    let free = js_max(0.0, o.compressed_free);
    let half = free / 2.0;
    let comp_side = (half / worst_per_texel(o.depth)).sqrt();
    // The text is made only when it is needed: with no limit known there is no number to write.
    if s > comp_side {
        fit_to(&mut s, comp_side, AutoDensityCapped::Compressed, &format!("half the compressed size left ({} of {} bytes), costing a painted sheet at its worst.", thousands(half), thousands(free)));
    }
    // How far packing may grow the sheet and stay under every cap.
    let max_side_px = js_max(s, js_min(within(most), down8(comp_side)));
    AutoDensity { px_per_ft, sheet_px: [s, s], decoded_bytes: bytes(s), worst_compressed_bytes: s * s * worst_per_texel(o.depth), capped, max_side_px, notes }
}

/// Whether part `id` is a kit piece or a prop: placed from a prop library, or a Mesh in a room's group (kit.ts).
pub fn is_kit_part(d: &Arc<Design>, c: &Arc<Companion>, id: PartId) -> bool {
    if c.props.as_ref().is_some_and(|p| p.placed.iter().any(|(_, p)| p.parts.iter().any(|x| x.id == id))) {
        return true;
    }
    let Some(p) = d.parts.held(id).filter(|p| p.ty == MESH) else { return false };
    let group = p.header.group.as_ref().map(|g| String::from_utf16_lossy(g)).unwrap_or_default();
    let group = group.trim_matches(is_js_whitespace);
    !group.is_empty() && !["Hull", "Post", "Section"].contains(&group)
}

/// The px per foot of the design's existing sheets (pictures with an image, Decal parts aside) of role `role`: each
/// texture's faces' px area over their area in feet, square-rooted; the highest. None with none.
pub fn existing_density(d: &Arc<Design>, c: &Arc<Companion>, role: DensityRole) -> Result<Option<f64>, SohError> {
    let entry = surface_of(d, c)?;
    let palette = &d.head.header.slots;
    let Some(by_slot) = guarded(|| faces_by_slot(d, "autoDensity").map(Some), None)? else { return Ok(None) };
    let mut best: Option<f64> = None;
    for t in entry.textures.iter() {
        let Some(slot) = t.place.as_ref().map(|p| usize::from(p.slot)).filter(|s| !t.repeats && palette.get(*s).is_some_and(has_image)) else { continue };
        let mut faces = vec![];
        let mut region = None;
        for x in &by_slot[slot] {
            if d.parts.held(x.part).is_some_and(|p| p.ty == DECAL) {
                continue;
            }
            let r = region_of(d, &entry, x)?;
            if r.as_ref().is_some_and(|r| r.t.id == t.id) {
                region = region.or(r);
                faces.push(x);
            }
        }
        let Some(r) = region else { continue };
        if (role == DensityRole::Kit) != faces.iter().all(|x| is_kit_part(d, c, x.part)) {
            continue;
        }
        let px = to_px(&r);
        let (mut a, mut ft) = (0.0, 0.0);
        for x in faces {
            let m = &x.f.mesh;
            let pos = m.shape.pos.view();
            for t in m.tris(x.f.face) {
                let [p, q, s]: [Vec2; 3] = std::array::from_fn(|k| px(&m.uv.at(3 * t + k as u32)));
                a += ((q[0] - p[0]) * (s[1] - p[1]) - (s[0] - p[0]) * (q[1] - p[1])).abs() / 2.0;
                let [p, q, s] = pos.tri(t);
                ft += length_hypot(&cross(&sub(q, p), &sub(s, p))) / 2.0;
            }
        }
        if ft > 0.0 && a > 0.0 {
            best = Some(js_max(best.unwrap_or(0.0), (a / ft).sqrt()));
        }
    }
    Ok(best)
}

/// Auto's density for a new sheet of `area_ft2` square feet of faces of `role`, at `depth` (the depth the sheet will be
/// stored at): auto_density_from with the design's own figures (its existing sheets of the role, the memory it has left
/// under 120,000,000 bytes plus `released_bytes` (0 when left out), the images of the slots the edit frees, and the
/// compressed size it has left by the quick check).
pub fn auto_density(d: &Arc<Design>, c: &Arc<Companion>, area_ft2: f64, role: DensityRole, depth: f64, released_bytes: Option<f64>) -> Result<AutoDensity, SohError> {
    let mem = guarded(|| memory_breakdown(d, None).map(|m| m.total), 0.0)?;
    let quick = CompressedSizeOptions { rule: None, zlib: None, exact: Some(false) };
    let compressed_free = guarded(|| compressed_size_check(d, &quick).map(|k| k.shown_limit - k.shown), f64::INFINITY)?;
    let existing_px_per_ft = existing_density(d, c, role)?;
    let memory_free = MAX_MEMORY_BYTES - mem + js_max(0.0, released_bytes.unwrap_or(0.0));
    Ok(auto_density_from(&AutoDensityFrom { area_ft2, role, depth, existing_px_per_ft, memory_free, compressed_free }))
}
