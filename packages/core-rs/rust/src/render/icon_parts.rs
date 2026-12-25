// SPDX-License-Identifier: MIT
//! Icon parts (berths, posts, spots, launchers and the rest: the AuScIcon part types that aren't consoles,
//! OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.h:7262-13633) drawn with Drydock's own icon set
//! (packages/core-rs/assets/icons, the repository's own drawings) or with the game designer's pictures. 'drydock' is the
//! default; 'game' shows what the designer shows (own_textures.rs own_picture_file). An item or vehicle spot set to a
//! commodity shows that commodity's icon in both: alone under 'game', as the designer does (OpenShoresMain@ae5f268
//! src/lib/data/designs/auscparts.cpp:18688-18693, 18852-18857), and as a badge over Drydock's spot icon under 'drydock',
//! at the rectangle the icon set's README gives.

use crate::format::errors::SohError;
use crate::format::part_types::*;
use crate::format::parts::{part_type_name, Part};
use crate::js::jsmath::hypot2;
use crate::js::json::stringify;
use crate::js::jsnum::{js_max, js_min, js_round};
use crate::model::settings::{setting_of, SettingValue};
use crate::planned::Makers;
use crate::render::commodity_icons::commodity_icon;
use crate::render::library::{bundled_icon, bundled_picture, GivenFile};
use crate::render::sampler::{decode_texture, from_rgba, game_image, Texture};
use crate::vec3::clamp;
use crate::wire::Value;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The 25 icon part types, by type number: the AuScIcon descendants a design can hold, consoles left out (the designer
/// doesn't draw them: OpenShoresMain@ae5f268 src/lib/atom/entities/design/dadesigner.cpp:4316-4323), and
/// Part_SurgeryUnit_NeverUsed and Part_TransporterPad_NeverUsed, which are never placed.
pub const ICON_PART_TYPES: [u8; 25] = [
    CAMERA, TROOP_POST, GROUND_VEHICLE_PARKING_SPOT, SPACE_VEHICLE_PARKING_SPOT, SPACE_VEHICLE_LAUNCHER, BERTH_CAPT,
    BERTH_CREW, BERTH_OFFICER, BERTH_PASSENGER, BERTH_TROOP, GAME_TABLE, CONTRAIL_EMITTER, POD_BAY,
    SPACE_VEHICLE_LANDING_SYSTEM, LIGHT_BULB, WATER_VEHICLE_PARKING_SPOT, ROCKET_PARKING_SPOT, TREE, SHRUB,
    CITIZEN_POST, LIVESTOCK_POST, SPACECRAFT_PARKING_SPOT, ITEM_SPOT, VEHICLE_SPOT, OLD_PLAN,
];

named! {
    /// Which pictures icon parts show: Drydock's own icons, or the game designer's.
    pub enum IconParts {
        Drydock = "drydock",
        Game = "game",
    }
}

/// Whether Drydock's own icon stands in for a part of type `ty` when icon parts show Drydock's icons: every icon part but
/// the runway. A runway is always 20 m wide and 500 m long (SpacecraftRecoveryWidth and SpacecraftRecoveryLength,
/// OpenShoresMain@1c4a45c src/lib/util/audef.h:1487-1495 and OpenShoresMain@1c4a45c
/// src/lib/data/designs/auscparts.cpp:21650-21669), 25 times as long as wide, so a square icon would be drawn stretched. It
/// keeps the strip of its own with edge lights that the game draws (txLandingSystem.png, OpenShoresMain@1c4a45c
/// src/lib/data/designs/auscparts.cpp:21670-21675); no other icon part is more than 3 times as long as wide.
pub fn uses_drydock_icon(ty: u8) -> bool {
    ty != SPACE_VEHICLE_LANDING_SYSTEM && ICON_PART_TYPES.contains(&ty)
}

/// Where a spot's commodity badge sits on Drydock's icon, on the icons' 128-pixel grid (the icon set's README): the
/// square from (64, 64), 60 pixels across, so its right and bottom edges are 4 pixels in from the picture's.
pub mod icon_badge {
    pub const GRID: f64 = 128.0;
    pub const X: f64 = 64.0;
    pub const Y: f64 = 64.0;
    pub const SIZE: f64 = 60.0;

    /// All of them by the name they have in the TypeScript core.
    pub const ALL: &[(&str, f64)] = &[("grid", GRID), ("x", X), ("y", Y), ("size", SIZE)];
}

/// iconParts as given: 'drydock' when left out; refuses anything else.
pub fn check_icon_parts(x: &Value, what: &str) -> Result<IconParts, SohError> {
    match x {
        Value::Undef => Ok(IconParts::Drydock),
        Value::Str(s) if IconParts::from_name(s).is_some() => Ok(IconParts::from_name(s).unwrap_or(IconParts::Drydock)),
        _ => Err(SohError::new(format!("{what} is 'drydock' or 'game', not {}", stringify(x, None)))),
    }
}

/// The commodity a spot is set to; 0 (CID_Invalid) for none or another part.
pub fn spot_commodity(p: Option<&Arc<Part>>) -> f64 {
    match p.filter(|p| p.ty == ITEM_SPOT || p.ty == VEHICLE_SPOT).and_then(|p| setting_of(p, "commodity")) {
        Some(SettingValue::Num(c)) => *c,
        _ => 0.0,
    }
}

/// The icon file of the commodity spot `p` holds; None for none, another part, or a commodity with no icon.
pub fn spot_commodity_icon(p: Option<&Arc<Part>>) -> Option<&'static str> {
    Some(spot_commodity(p)).filter(|c| *c != 0.0).and_then(commodity_icon)
}

/// Drydock's key for icon part `p`: `icon:<PartTypeName>`, and `+<commodity icon file>` for a spot holding one.
pub fn drydock_icon_key(p: &Arc<Part>) -> String {
    let name = part_type_name(p.ty);
    spot_commodity_icon(Some(p)).map_or_else(|| format!("icon:{name}"), |c| format!("icon:{name}+{c}"))
}

/// An icon made: the files it is made from, and the texture.
type Made = (Arc<GivenFile>, Option<Arc<GivenFile>>, Option<Arc<Texture>>);

/// The icons made, by their keys.
static MADE: LazyLock<Mutex<HashMap<String, Made>>> = LazyLock::new(Mutex::default);

/// Drydock's icon for part `p` (an icon part), as drawn: its `<PartTypeName>.png`, clamped both ways and mipmapped as the
/// designer loads its own pictures (clampEdges 1, OpenShoresMain@ae5f268 src/lib/graphics/augleffects.cpp:1191-1195),
/// with the spot's commodity badge when it holds one (compose_badge). None when the icon can't be read here.
pub fn drydock_icon(p: &Arc<Part>) -> Option<Arc<Texture>> {
    let icon = bundled_icon(&format!("{}.png", part_type_name(p.ty)))?;
    let file = spot_commodity_icon(Some(p));
    let badge = file.and_then(bundled_picture);
    let mut made = MADE.lock().unwrap_or_else(PoisonError::into_inner);
    let key = drydock_icon_key(p);
    if let Some((i, b, t)) = made.get(&key) {
        if Arc::ptr_eq(i, &icon) && b.as_ref().map(Arc::as_ptr) == badge.as_ref().map(Arc::as_ptr) {
            return t.clone();
        }
    }
    let draw = || -> Result<Arc<Texture>, SohError> {
        let base = decode_texture(&icon.bytes)?;
        let base = match file.and_then(game_image) {
            Some(commodity) => compose_badge(&base, &commodity)?,
            None => base,
        };
        Ok(Arc::new(base).as_drawn(true, false))
    };
    let t = draw().ok();
    made.insert(key, (icon, badge, t.clone()));
    t
}

/// sRGB bytes of the badge's backing and rim (the icon set's README: #dfe2e6, #1d1f22).
const BACKING: [f64; 3] = [0xdf as f64, 0xe2 as f64, 0xe6 as f64];
const RIM: [u8; 4] = [0x1d, 0x1f, 0x22, 255];
/// The share of the badge the commodity's picture fills, centered.
const BADGE_FILL: f64 = 0.88;

/// `icon` with `commodity` as a badge over its lower right, as the icon set's README draws it: on the icon_badge square
/// (scaled to the icon's size), a light backing with a dark rim 1/64 of the icon's size (at least a pixel) and corners
/// rounded to 1/16 of it, the commodity's picture scaled to fill 88% of the badge and centered, laid over the backing by
/// its alpha. Pixels outside the badge are the icon's own. Every icon in the set is square, and the badge's place is worked
/// out on a square: a non-square icon is refused, naming its size.
pub fn compose_badge(icon: &Texture, commodity: &Texture) -> Result<Texture, SohError> {
    if icon.w != icon.h {
        return Err(SohError::new(format!("a part icon must be square to take a commodity badge; this one is {} by {} px", icon.w, icon.h)));
    }
    let mut px = icon.px.to_vec();
    let (w, h) = (f64::from(icon.w), f64::from(icon.h));
    let s = w / icon_badge::GRID;
    let (x0, y0, side) = (icon_badge::X * s, icon_badge::Y * s * (h / w), icon_badge::SIZE * s);
    let (rim, radius) = (js_max(1.0, w / 64.0), w / 16.0);
    let inset = (side * (1.0 - BADGE_FILL)) / 2.0;
    let pixels = |from: f64, n: f64| from.floor() as usize..js_min(n, (from + side).ceil()) as usize;
    for y in pixels(y0, h) {
        for x in pixels(x0, w) {
            // Each pixel by its center, in the badge's own coordinates.
            let (bx, by) = (x as f64 + 0.5 - x0, y as f64 + 0.5 - y0);
            let edge = rounded_distance(bx, by, side, radius);
            if edge < 0.0 {
                continue;
            }
            let out = &mut px.as_chunks_mut::<4>().0[y * icon.w as usize + x];
            if edge < rim {
                *out = RIM;
                continue;
            }
            let [u, v] = [bx, by].map(|b| (b - inset) / (side - 2.0 * inset));
            let on = (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v);
            let q = if on { sample_top_first(commodity, u, v) } else { [0.0; 4] };
            let a = q[3] / 255.0;
            for k in 0..3 {
                out[k] = js_round(q[k] * a + BACKING[k] * (1.0 - a)) as u8;
            }
            out[3] = 255;
        }
    }
    Ok(from_rgba(icon.w, icon.h, px))
}

/// How far point (x, y) is inside a square of side `side` with corners rounded to `r` (negative outside).
fn rounded_distance(x: f64, y: f64, side: f64, r: f64) -> f64 {
    let (cx, cy) = (clamp(x, r, side - r), clamp(y, r, side - r));
    if (x < r || x > side - r) && (y < r || y > side - r) {
        return r - hypot2(x - cx, y - cy);
    }
    js_min(js_min(x, y), js_min(side - x, side - y))
}

/// Texture `t` at (u, v), 0 to 1 from its top left, bilinear between texel centers with the edges clamped, in straight
/// alpha with the color weighted by alpha so clear texels lend no color; 0 to 255.
fn sample_top_first(t: &Texture, u: f64, v: f64) -> [f64; 4] {
    let (w, h) = (f64::from(t.w), f64::from(t.h));
    let (fx, fy) = (clamp(u * w - 0.5, 0.0, w - 1.0), clamp(v * h - 0.5, 0.0, h - 1.0));
    let (x0, y0) = (fx.floor(), fy.floor());
    let (x1, y1) = (js_min(x0 + 1.0, w - 1.0), js_min(y0 + 1.0, h - 1.0));
    let (ax, ay) = (fx - x0, fy - y0);
    let mut sum = [0.0; 4];
    for (x, y, share) in [(x0, y0, (1.0 - ax) * (1.0 - ay)), (x1, y0, ax * (1.0 - ay)), (x0, y1, (1.0 - ax) * ay), (x1, y1, ax * ay)] {
        let p = t.px.as_chunks::<4>().0[y as usize * t.w as usize + x as usize].map(f64::from);
        let wa = share * p[3];
        for k in 0..3 {
            sum[k] += p[k] * wa;
        }
        sum[3] += wa;
    }
    let a = sum[3];
    if a > 0.0 { [sum[0] / a, sum[1] / a, sum[2] / a, a] } else { [0.0, 0.0, 0.0, a] }
}
