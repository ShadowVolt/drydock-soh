// SPDX-License-Identifier: MIT
//! Theme colors: the six an empire has (AuScFace::COLOR_THEME) and its contrail's. Also a face's paint
//! (AuScFace::PaintColor, OpenShoresMain@5972fc2 src/lib/math/auscface.h:1638-1657) and stored QColors.

use crate::format::binary::QColor;
use crate::format::errors::SohError;
use crate::js::json::Map;
use crate::model::args::FromValue;
use crate::planned::Makers;
use crate::vec3::Vec3;
use crate::wire::Value;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The theme names in AuScFace::COLOR_THEME's order (OpenShoresMain@5972fc2 src/lib/math/auscface.h:1385-1394).
pub const THEME_NAMES: &[&str] = &["exteriorPrimary", "exteriorSecondary", "exteriorTertiary", "interiorPrimary", "interiorSecondary", "interiorTertiary"];

/// The colors shown when none are given: the game designer's, so themed faces look as they do there. The
/// designer's empire is "Imperium", made in AuApp::InitDesignerMode (OpenShoresMain@ae5f268
/// src/lib/client/core/auapp.cpp:910-916) with the named constructor's theme (OpenShoresMain@ae5f268
/// src/lib/data/core/dgempire.cpp:158-163), which the designer draws with (OpenShoresMain@ae5f268
/// src/lib/atom/entities/design/dadesigner.cpp:4297-4299): primary AuStyleSheet's Hazeron blue (OpenShoresMain@ae5f268
/// src/lib/util/austylesheet.h:52-55), secondary near black, tertiary HazeronGold(2) (OpenShoresMain@ae5f268
/// src/lib/util/austylesheet.h:93-106), the interior ones the exterior's. In game a ship shows its owner's empire's
/// colors instead.
pub mod default_theme {
    pub const EXTERIOR_PRIMARY: [f64; 3] = [25.0, 54.0, 128.0];
    pub const EXTERIOR_SECONDARY: [f64; 3] = [13.0, 13.0, 13.0];
    pub const EXTERIOR_TERTIARY: [f64; 3] = [212.0, 163.0, 77.0];
    pub const INTERIOR_PRIMARY: [f64; 3] = [25.0, 54.0, 128.0];
    pub const INTERIOR_SECONDARY: [f64; 3] = [13.0, 13.0, 13.0];
    pub const INTERIOR_TERTIARY: [f64; 3] = [212.0, 163.0, 77.0];
}

/// What a render says when it draws themed faces in DEFAULT_THEME because no theme colors were given.
pub const THEMED_FACES_NOTE: &str = "faces painted in theme colors show the game designer's colors (blue, near black and gold); in game a ship shows its empire's (pass themeColors for those)";

/// A new empire's contrail: HSV hue 170/255 of the circle (240 degrees), saturation 127/255, 1 (OpenShoresMain@5972fc2
/// src/lib/data/core/dgempire.cpp:133-134; ContrailColor, OpenShoresMain@5972fc2 src/lib/data/core/dgempire.h:1117-1122).
pub const DEFAULT_CONTRAIL: Vec3 = [128.0 / 255.0, 128.0 / 255.0, 1.0];

/// An empire's theme colors, each [r, g, b] from 0 to 255; those left out are DEFAULT_THEME's.
#[derive(Clone, Default)]
pub struct ThemeColors {
    pub exterior_primary: Option<Vec3>,
    pub exterior_secondary: Option<Vec3>,
    pub exterior_tertiary: Option<Vec3>,
    pub interior_primary: Option<Vec3>,
    pub interior_secondary: Option<Vec3>,
    pub interior_tertiary: Option<Vec3>,
}

impl ThemeColors {
    /// The colors in THEME_NAMES' order.
    fn all(&self) -> [Option<Vec3>; 6] {
        [self.exterior_primary, self.exterior_secondary, self.exterior_tertiary, self.interior_primary, self.interior_secondary, self.interior_tertiary]
    }

    /// Six colors in THEME_NAMES' order.
    pub(crate) fn of([a, b, c, d, e, f]: [Option<Vec3>; 6]) -> ThemeColors {
        ThemeColors { exterior_primary: a, exterior_secondary: b, exterior_tertiary: c, interior_primary: d, interior_secondary: e, interior_tertiary: f }
    }
}

/// DEFAULT_THEME, in THEME_NAMES' order.
pub(crate) const DEFAULT_THEME: [Vec3; 6] =
    [default_theme::EXTERIOR_PRIMARY, default_theme::EXTERIOR_SECONDARY, default_theme::EXTERIOR_TERTIARY, default_theme::INTERIOR_PRIMARY, default_theme::INTERIOR_SECONDARY, default_theme::INTERIOR_TERTIARY];

fn refuse_color(name: &str) -> SohError {
    SohError::new(format!("themeColors.{name} is [r, g, b], each from 0 to 255"))
}

/// Whether each channel is from 0 to 255.
fn channels(c: &Vec3) -> bool {
    c.iter().all(|x| (0.0..=255.0).contains(x))
}

/// The six theme colors as 0..1, in THEME_NAMES' order: the caller's, with DEFAULT_THEME's for those left out.
pub fn theme_rgb(t: Option<&ThemeColors>) -> Result<Vec<Vec3>, SohError> {
    let given = t.map_or([None; 6], ThemeColors::all);
    THEME_NAMES
        .iter()
        .zip(given.iter().zip(&DEFAULT_THEME))
        .map(|(name, (c, default))| {
            let c = c.as_ref().unwrap_or(default);
            if channels(c) { Ok(c.map(|x| x / 255.0)) } else { Err(refuse_color(name)) }
        })
        .collect()
}

impl FromValue for ThemeColors {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        let names = THEME_NAMES.join(", ");
        let Value::Obj(m) = v else { return Err(SohError::new(format!("themeColors is an object of [r, g, b] colors ({names})"))) };
        if let Some((k, _)) = m.iter().find(|(k, _)| !THEME_NAMES.iter().any(|n| **k == **n)) {
            return Err(SohError::new(format!("unknown theme color '{k}' ({names})")));
        }
        let color = |m: &Map, name: &str| match m.get(name) {
            None | Some(Value::Undef | Value::Null) => Ok(None),
            Some(v) => Vec3::from_value(v, name).ok().filter(channels).map(Some).ok_or_else(|| refuse_color(name)),
        };
        let mut all = [None; 6];
        for (to, name) in all.iter_mut().zip(THEME_NAMES) {
            *to = color(m, name)?;
        }
        Ok(ThemeColors::of(all))
    }
}

/// HSV to RGB, h in degrees (negative for achromatic), s and v in 0..1.
fn hsv_rgb(h: f64, s: f64, v: f64) -> Vec3 {
    if h < 0.0 || s == 0.0 {
        return [v; 3];
    }
    let hh = (h % 360.0) / 60.0;
    let i = hh.floor();
    let f = hh - i;
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    [[v, t, p], [q, v, p], [p, v, t], [p, q, v], [t, p, v], [v, p, q]][i as usize % 6]
}

/// HSL to RGB, h in degrees (negative for achromatic), s and l in 0..1.
fn hsl_rgb(h: f64, s: f64, l: f64) -> Vec3 {
    if h < 0.0 || s == 0.0 {
        return [l; 3];
    }
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hh = (h % 360.0) / 60.0;
    let (x, m) = (c * (1.0 - ((hh % 2.0) - 1.0).abs()), l - c / 2.0);
    [[c, x, 0.0], [x, c, 0.0], [0.0, c, x], [0.0, x, c], [x, 0.0, c], [c, 0.0, x]][hh.floor() as usize % 6].map(|v| v + m)
}

/// A stored QColor's RGB (0..1), whichever spec it was saved in: RGB (1), HSV (2) or HSL (4). For HSV and HSL the hue is
/// stored in hundredths of a degree (65535 for an achromatic color) and the other two components in 0..65535, as QColor
/// keeps them. None for an invalid color (spec 0) and the specs not converted here (CMYK, extended RGB).
pub fn qcolor_rgb(c: &QColor) -> Option<Vec3> {
    const K: f64 = 1.0 / 65535.0;
    let [r, g, b] = [c.r, c.g, c.b].map(f64::from);
    let h = if c.r == 65535 { -1.0 } else { r / 100.0 };
    match c.spec {
        1 => Some([r * K, g * K, b * K]),
        2 => Some(hsv_rgb(h, g * K, b * K)),
        4 => Some(hsl_rgb(h, g * K, b * K)),
        _ => None,
    }
}

/// A face's paint as r, g, b and its blend amount: a themed face takes its theme's color with its own paint's alpha.
pub fn face_paint(theme: Option<u8>, paint: Option<&QColor>, colors: &[Vec3]) -> [f64; 4] {
    let Some(paint) = paint.filter(|p| p.a > 0) else { return [0.0; 4] };
    let rgb = theme.and_then(|t| colors.get(usize::from(t)).copied()).or_else(|| qcolor_rgb(paint));
    rgb.map_or([0.0; 4], |[r, g, b]| [r, g, b, f64::from(paint.a) / 65535.0])
}
