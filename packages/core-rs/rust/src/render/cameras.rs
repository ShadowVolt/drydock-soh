// SPDX-License-Identifier: MIT
//! The views a picture is drawn from (render/cameras.ts).


use crate::format::errors::SohError;
use crate::js::jsmath::{hypot3, tan};
use crate::js::jsnum::{js_max, to_js_string};
use crate::planned::Makers;
use crate::vec3::{cross, dot, Vec3};
use crate::wire::Value;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

pub const VIEW_NAMES: &[&str] = &["front", "back", "left", "right", "top", "bottom", "three-quarter", "three-quarter-rear"];

/// What a label calls each view: which side of the ship is seen.
pub mod view_captions {
    pub const FRONT: &str = "FRONT (BOW)";
    pub const BACK: &str = "BACK (STERN)";
    pub const LEFT: &str = "LEFT (PORT SIDE)";
    pub const RIGHT: &str = "RIGHT (STARBOARD SIDE)";
    pub const TOP: &str = "TOP (BOW UP)";
    pub const BOTTOM: &str = "BOTTOM (BOW UP)";
    pub const THREE_QUARTER: &str = "THREE-QUARTER (BOW, PORT, ABOVE)";
    pub const THREE_QUARTER_REAR: &str = "THREE-QUARTER REAR (STERN, STARBOARD, ABOVE)";

    /// All of them by the name they have in the TypeScript core.
    pub const ALL: &[(&str, &str)] = &[("front", FRONT), ("back", BACK), ("left", LEFT), ("right", RIGHT), ("top", TOP), ("bottom", BOTTOM), ("three-quarter", THREE_QUARTER), ("three-quarter-rear", THREE_QUARTER_REAR)];
}

/// A custom perspective camera's field of view when it gives none: the picture is square, so it is the vertical one and the horizontal one alike.
pub const FOV_DEG: f64 = 70.0;

named! {
    pub enum ViewName {
        Front = "front",
        Back = "back",
        Left = "left",
        Right = "right",
        Top = "top",
        Bottom = "bottom",
        ThreeQuarter = "three-quarter",
        ThreeQuarterRear = "three-quarter-rear",
    }
}

/// A camera of the caller's own: at `eye`, looking at `target`, with `up` (default z) up on the picture.
#[derive(Clone)]
pub struct CustomView {
    pub eye: Vec3,
    pub target: Vec3,
    pub up: Option<Vec3>,
    pub fov_deg: Option<f64>,
    pub ortho_height: Option<f64>,
}

/// A camera, with camera space x = (p - origin)·right, y = (p - origin)·up and t = (p - origin)·fwd (the distance in front).
#[derive(Clone)]
pub struct Camera {
    pub ortho: bool,
    pub origin: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    pub fwd: Vec3,
    /// Orthographic: pixels per foot.
    pub scale: f64,
    pub cx: f64,
    pub cy: f64,
    pub near: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone)]
pub struct ViewBasisResult {
    pub right: Vec3,
    pub up: Vec3,
    pub fwd: Vec3,
}

#[derive(Clone)]
pub struct ViewExtentsResult {
    pub x0: f64,
    pub x1: f64,
    pub y0: f64,
    pub y1: f64,
}



/// TODO-DOC
pub fn is_view_name(v: &Value) -> bool {
    matches!(v, Value::Str(s) if ViewName::from_name(s).is_some())
}

/// The axes of a named view.
pub fn view_basis(view: ViewName) -> ViewBasisResult {
    let (from, up) = view_from(view);
    basis(unit(&from.map(|x| -x)).unwrap_or(from), &up)
}

/// The extents of `points` (x, y, z triples) across a view's right and up axes; null when there are none.
pub fn view_extents(view: ViewName, points: &[f64]) -> Option<ViewExtentsResult> {
    if points.is_empty() {
        return None;
    }
    let ViewBasisResult { right: r, up: u, .. } = view_basis(view);
    let mut e = ViewExtentsResult { x0: f64::INFINITY, x1: f64::NEG_INFINITY, y0: f64::INFINITY, y1: f64::NEG_INFINITY };
    for [px, py, pz] in points.as_chunks::<3>().0 {
        let x = px * r[0] + py * r[1] + pz * r[2];
        let y = px * u[0] + py * u[1] + pz * u[2];
        if x < e.x0 {
            e.x0 = x;
        }
        if x > e.x1 {
            e.x1 = x;
        }
        if y < e.y0 {
            e.y0 = y;
        }
        if y > e.y1 {
            e.y1 = y;
        }
    }
    Some(e)
}

/// The pixels per foot that fit extents into a size × size image with the margin.
pub fn fit_scale(e: Option<&ViewExtentsResult>, size: f64) -> f64 {
    let Some(e) = e else { return 1.0 };
    let span = js_max(js_max(e.x1 - e.x0, e.y1 - e.y0), 1e-3);
    (size * (1.0 - 2.0 * FIT_MARGIN)) / span
}

/// An orthographic camera for a named view, centerd on the extents, at `scale` pixels per foot.
pub fn ortho_camera(view: ViewName, e: Option<&ViewExtentsResult>, size: f64, scale: f64) -> Camera {
    let ViewBasisResult { right, up, fwd } = view_basis(view);
    let (mx, my) = e.map_or((0.0, 0.0), |e| ((e.x0 + e.x1) / 2.0, (e.y0 + e.y1) / 2.0));
    Camera { ortho: true, origin: [0.0; 3], right, up, fwd, scale, cx: size / 2.0 - mx * scale, cy: size / 2.0 + my * scale, near: f64::NEG_INFINITY, width: size, height: size }
}

/// True when a custom view is orthographic: it gives orthoHeight.
pub fn is_ortho_view(v: &CustomView) -> bool {
    v.ortho_height.is_some()
}

/// The field of view a custom perspective view draws with: its fovDeg, or FOV_DEG.
pub fn view_fov(v: &CustomView) -> f64 {
    v.fov_deg.unwrap_or(FOV_DEG)
}

/// The camera of a custom view: perspective at `eye` looking at `target`, or orthographic along eye to target, centerd on the target, when it gives orthoHeight.
pub fn custom_camera(v: &CustomView, size: f64) -> Result<Camera, SohError> {
    if !v.eye.iter().chain(&v.target).chain(v.up.iter().flatten()).all(|x| x.is_finite()) {
        return Err(SohError::new("a camera needs finite eye, target and up points"));
    }
    if let Some(fov) = v.fov_deg.filter(|f| !(1.0..=170.0).contains(f)) {
        return Err(SohError::new(format!("fovDeg is the vertical field of view in degrees, from 1 to 170, not {}", to_js_string(fov))));
    }
    if let Some(h) = v.ortho_height.filter(|h| !h.is_finite() || *h <= 0.0) {
        return Err(SohError::new(format!("orthoHeight is the height the picture shows, in feet above 0, not {}", to_js_string(h))));
    }
    let fwd = unit(&[v.target[0] - v.eye[0], v.target[1] - v.eye[1], v.target[2] - v.eye[2]]).ok_or_else(|| SohError::new("a camera needs its target away from its eye"))?;
    let ViewBasisResult { right, up, fwd } = basis(fwd, &v.up.unwrap_or([0.0, 0.0, 1.0]));
    let half = size / 2.0;
    // Orthographic: the target lies on the line of sight from the eye, so it is at the picture's center.
    let (ortho, scale, near) = match v.ortho_height {
        Some(h) => (true, size / h, f64::NEG_INFINITY),
        None => (false, half / tan((view_fov(v) * std::f64::consts::PI) / 360.0), NEAR_FT),
    };
    Ok(Camera { ortho, origin: v.eye, right, up, fwd, scale, cx: half, cy: half, near, width: size, height: size })
}

/// Camera-space x, y and t of a point.
pub fn to_camera(c: &Camera, p: &Vec3) -> Vec3 {
    let d = [p[0] - c.origin[0], p[1] - c.origin[1], p[2] - c.origin[2]];
    [dot(&d, &c.right), dot(&d, &c.up), dot(&d, &c.fwd)]
}

/// A perspective camera's near plane, in feet.
const NEAR_FT: f64 = 0.05;
/// The share of the image left clear on each side of a fitted view.
pub const FIT_MARGIN: f64 = 0.07;

/// Where each named view looks from (the direction from the design to the eye) and which way is up on the image. Front
/// looks at the bow (from +y), left at the port side (from -x); top and bottom put the bow at the top.
fn view_from(view: ViewName) -> (Vec3, Vec3) {
    const Z: Vec3 = [0.0, 0.0, 1.0];
    const Y: Vec3 = [0.0, 1.0, 0.0];
    match view {
        ViewName::Front => ([0.0, 1.0, 0.0], Z),
        ViewName::Back => ([0.0, -1.0, 0.0], Z),
        ViewName::Left => ([-1.0, 0.0, 0.0], Z),
        ViewName::Right => ([1.0, 0.0, 0.0], Z),
        ViewName::Top => ([0.0, 0.0, 1.0], Y),
        ViewName::Bottom => ([0.0, 0.0, -1.0], Y),
        ViewName::ThreeQuarter => ([-1.0, 1.0, 0.8], Z),
        ViewName::ThreeQuarterRear => ([1.0, -1.0, 0.8], Z),
    }
}

fn unit(a: &Vec3) -> Option<Vec3> {
    let l = hypot3(a[0], a[1], a[2]);
    (l > 1e-12 && l.is_finite()).then(|| a.map(|x| x / l))
}

/// The axes of a view along `fwd`, of length 1, with `up_hint` up on the picture (y when looking straight up or down).
pub fn looking(fwd: &Vec3, up_hint: &Vec3) -> ViewBasisResult {
    basis(*fwd, up_hint)
}

/// The right, up and forward axes looking along `fwd` with `upHint` up (z, or y when looking straight up or down).
fn basis(fwd: Vec3, up_hint: &Vec3) -> ViewBasisResult {
    let right = unit(&cross(&fwd, up_hint)).or_else(|| unit(&cross(&fwd, &[0.0, 1.0, 0.0]))).unwrap_or([1.0, 0.0, 0.0]);
    ViewBasisResult { right, up: cross(&right, &fwd), fwd }
}
