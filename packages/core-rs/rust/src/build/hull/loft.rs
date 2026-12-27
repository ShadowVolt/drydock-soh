// SPDX-License-Identifier: MIT
//! The section loft (build/hull/loft.ts): a closed solid through 2D sections placed along a world axis, on given frames, or
//! along a path on twist-free mitred frames, capped at either end or both, with simple UVs that run round each section and
//! along the loft.
//!
//! The axis form with plain point profiles, both caps and uv 'none' is `loft` (build/shapes.rs) exactly. Every other case
//! places each section on its frame and builds through faces_from_corners: each side a quad (two triangles where its corners
//! aren't flat), each cap one polygon, side corners lit by loft_normal over the placed points and caps flat. A smooth normal
//! more than 89 degrees from its triangle's own is not used there, as in `loft`.

#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::build::clean::clean_faces;
use crate::build::hull::frames::{axis_frames, check_self_crossing, normalize_frames, on_frame, path_frames, sample_through, stretch_profile, Frame};
use crate::build::fresh_look::{laid_polygon, tiles_round, TILE_FT};
use crate::build::hull::kernel::{faces_from_corners, planar_uv, Corner, Poly, Tri};
use crate::build::hull::loft_round::{rounded, LoftRound};
use crate::build::hull::profiles::{js_text, match_counts, profile_of, read_profile, ProfileSpec};
use crate::build::hull::slice::json_text;
use crate::build::shapes::{loft_faces, loft_normal, loft_shape, signed_area, LoftShapeSection, Shading, MAX_LOFT_POINTS, MAX_PROFILE_POINTS, MIN_EDGE_FT};
use crate::checks::triangle_budget::{max_shape_triangles, over_budget, triangles};
use crate::companion::Axis;
use crate::format::errors::SohError;
use crate::geometry::normals::fallback_min_dot;
use crate::geometry::rasterise::tri_normal;
use crate::js::jsnum::{fround, js_round, js_sign, to_js_string, to_locale_en_us};
use crate::js::json::Map;
use crate::mesh::{Columns, Mesh};
use crate::model::args::FromValue;
use crate::model::names::check_names;
use crate::planned::Makers;
use crate::vec3::{dot, length, newell, sub, unit_recip, Vec2, Vec3};
use crate::wire::Value;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// A loft through sections: across an axis, on frames of their own, or along a path.
#[derive(Clone)]
pub struct SectionLoftSpec {
    pub common: LoftCommon,
    pub form: LoftForm,
}

#[derive(Clone)]
pub enum LoftForm {
    /// Profiles square to an axis, each at its place on it.
    Axis { axis: Axis, sections: Vec<LoftSection> },
    /// Profiles on planes of their own.
    Frames(Vec<LoftFrame>),
    Path(PathLoft),
}

#[derive(Clone)]
pub struct LoftSection {
    pub profile: ProfileSpec,
    pub at: f64,
}

#[derive(Clone)]
pub struct LoftFrame {
    pub frame: Frame,
    pub profile: ProfileSpec,
}

named! {
    /// Which ends of a loft are capped.
    pub enum LoftCaps {
        Both = "both",
        Start = "start",
        End = "end",
        None = "none",
    }
}

/// The options every form of the section loft takes.
#[derive(Clone, Default)]
pub struct LoftCommon {
    /// The ends capped: 'both' (the default), 'start' (section 0's), 'end' (the last section's) or 'none'.
    pub caps: Option<LoftCaps>,
    /// 'smooth' (the default): sides lit by the lofted surface (loftNormal); 'flat': each triangle by its own normal.
    pub shading: Option<Shading>,
    /// 'along' (the default): u runs round each section from point 0 (0) by its perimeter to point 0 again (1, or without uvTileFt a whole number of tiles); v is the distance along the sections' centers over uvTileFt. 'none': each polygon's own planar UVs (planarUV).
    pub uv: Option<LoftCommonUv>,
    /// The distance along the loft that v runs 0 to 1 over (left out: build/fresh_look.rs TILE_FT).
    pub uv_tile_ft: Option<f64>,
    /// 'exact' (the default): every section must have the same number of points. 'arc-length': sections with fewer points get more (resampleProfile, on their longest edges) up to the largest count, every original point kept.
    pub match_: Option<LoftCommonMatch>,
    /// An end rounded by a radius (loft_round.rs).
    pub round: Option<LoftRound>,
}

named! {
    /// Where a loft's UVs run.
    pub enum LoftCommonUv {
        Along = "along",
        None = "none",
    }
}

named! {
    /// Whether sections may differ in how many points they have.
    pub enum LoftCommonMatch {
        Exact = "exact",
        ArcLength = "arc-length",
    }
}

/// Sections along a path: at each point of `path`, or at `points` points spaced evenly along a centripetal Catmull-Rom curve `through` the given ones.
#[derive(Clone)]
pub struct PathLoft {
    pub path: PathLoftPath,
    pub profile: PathLoftProfile,
    pub scale: Option<PathLoftScale>,
    pub up: Option<Vec3>,
    pub max_mitre: Option<f64>,
    /// On a `through` path with `perPoint` profiles or scales: how each section is made from the controls'. 'smooth' (the default): a curve through them with no change of slope at a control; 'linear': straight from each control to the next, which leaves a crease round the loft at every control where the sections change.
    pub blend: Option<PathLoftBlend>,
}

/// Sections along a path: at each point of `path`, or at `points` points spaced evenly along a centripetal Catmull-Rom curve `through` the given ones.
#[derive(Clone)]
pub enum PathLoftPath {
    Vec3s(Vec<Vec3>),
    ThroughPoints { through: Vec<Vec3>, points: f64 },
}

/// Sections along a path: at each point of `path`, or at `points` points spaced evenly along a centripetal Catmull-Rom curve `through` the given ones.
#[derive(Clone)]
pub enum PathLoftProfile {
    ProfileSpec(ProfileSpec),
    PerPoint { per_point: Vec<ProfileSpec> },
}

/// Sections along a path: at each point of `path`, or at `points` points spaced evenly along a centripetal Catmull-Rom curve `through` the given ones.
#[derive(Clone)]
pub enum PathLoftScale {
    Number(f64),
    Pair(Vec2),
    PerPoint { per_point: Vec<PathLoftScalePerPoint> },
}

/// Sections along a path: at each point of `path`, or at `points` points spaced evenly along a centripetal Catmull-Rom curve `through` the given ones.
#[derive(Clone)]
pub enum PathLoftScalePerPoint {
    Number(f64),
    Pair(Vec2),
}

named! {
    /// How a section between two controls is made from theirs.
    pub enum PathLoftBlend {
        Smooth = "smooth",
        Linear = "linear",
    }
}

const WHAT: &str = "sectionLoft";

fn refused<T>(text: String) -> Result<T, SohError> {
    Err(SohError::new(format!("{WHAT}: {text}")))
}

fn grouped(n: f64) -> String {
    to_locale_en_us(n, 0, 3)
}

// ------------------------------------------------------------------ reading a spec

/// A property that is there.
fn given<'a>(o: &'a Map, k: &str) -> Option<&'a Value> {
    o.get(k).filter(|v| **v != Value::Undef)
}

/// One of the names of an enum; None when it is left out.
fn pick<T>(o: &Map, name: &str, from: fn(&str) -> Option<T>, values: &[&str]) -> Result<Option<T>, SohError> {
    let Some(v) = given(o, name) else { return Ok(None) };
    let got = if let Value::Str(s) = v { from(s) } else { None };
    match got {
        None => refused(format!("{name} must be {}, got {}", values.iter().map(|v| format!("'{v}'")).collect::<Vec<_>>().join(", "), js_text(Some(v)))),
        got => Ok(got),
    }
}

fn read_vec3(label: &str, v: Option<&Value>) -> Result<Vec3, SohError> {
    if let Some(Value::List(l)) = v {
        if let [Value::Num(x), Value::Num(y), Value::Num(z)] = l.as_slice() {
            if [x, y, z].iter().all(|c| c.is_finite()) {
                return Ok([x + 0.0, y + 0.0, z + 0.0]);
            }
        }
    }
    refused(format!("{label} must be three finite numbers"))
}

/// A scale as given: [u, v] or one number for both; `label` names it in a refusal.
fn read_scale(label: &str, v: &Value) -> Result<PathLoftScalePerPoint, SohError> {
    let ok = |v: &Value| if let Value::Num(x) = v { Some(*x).filter(|x| x.is_finite() && *x > 0.0) } else { None };
    let pair = |l: &[Value]| if let [u, w] = l { Some([ok(u)?, ok(w)?]) } else { None };
    if let Some(x) = ok(v) {
        return Ok(PathLoftScalePerPoint::Number(x));
    }
    match if let Value::List(l) = v { pair(l) } else { None } {
        Some(p) => Ok(PathLoftScalePerPoint::Pair(p)),
        None => refused(format!("{label} must be a number above 0, or [u, v] with both above 0, got {}", json_text(Some(v)))),
    }
}

/// What `{ perPoint: ... }` holds, checked for other names; None when `v` isn't one.
fn per_point<'a>(label: &str, v: Option<&'a Value>) -> Result<Option<Option<&'a Vec<Value>>>, SohError> {
    let Some(Value::Obj(o)) = v else { return Ok(None) };
    let Some(l) = o.get("perPoint") else { return Ok(None) };
    check_names(o, &["perPoint"], label, WHAT, &[], None)?;
    Ok(Some(if let Value::List(l) = l { Some(l) } else { None }))
}

fn list_length(l: Option<&Vec<Value>>) -> String {
    l.map_or("no list".to_owned(), |l| l.len().to_string())
}

fn section_what(i: usize) -> String {
    format!("{WHAT} (section {i})")
}

/// The points of a plain section, each two numbers: `loft` counts them itself.
fn read_plain(l: &[Value], what: &str) -> Result<ProfileSpec, SohError> {
    let pts = l.iter().enumerate().map(|(i, q)| {
        if let Value::List(q) = q {
            if let [Value::Num(u), Value::Num(v)] = q.as_slice() {
                if u.is_finite() && v.is_finite() {
                    return Ok([u + 0.0, v + 0.0]);
                }
            }
        }
        Err(SohError::new(format!("{what}: profile point {i} must be two finite numbers")))
    });
    pts.collect::<Result<_, _>>().map(ProfileSpec::Vec2s)
}

fn read_sections(o: &Map, common: &LoftCommon) -> Result<LoftForm, SohError> {
    let axis_form = o.get("axis").is_some();
    let (label, one) = if axis_form { ("sections", "section") } else { ("frames", "frame") };
    let list = match o.get(label) {
        Some(Value::List(l)) if l.len() >= 2 => l,
        _ => return refused(format!("{label} must be a list of at least 2")),
    };
    let mut entries = vec![];
    for (i, e) in list.iter().enumerate() {
        let Value::Obj(e) = e else { return refused(format!("{label} {i} must be an object")) };
        let names: &[&str] = if axis_form { &["profile", "at"] } else { &["origin", "u", "v", "profile"] };
        check_names(e, names, &format!("{one} {i}"), WHAT, &[], None)?;
        entries.push(e);
    }
    if !axis_form {
        let frames = entries.iter().enumerate().map(|(i, e)| {
            let profile = read_profile(given(e, "profile"), &section_what(i))?;
            let v = |k: &str| read_vec3(&format!("frame {i}'s {k}"), e.get(k));
            Ok(LoftFrame { profile, frame: Frame { origin: v("origin")?, u: v("u")?, v: v("v")? } })
        });
        return Ok(LoftForm::Frames(frames.collect::<Result<_, SohError>>()?));
    }
    let axis = match o.get("axis") {
        Some(Value::Str(s)) if s == "x" => Axis::X,
        Some(Value::Str(s)) if s == "y" => Axis::Y,
        Some(Value::Str(s)) if s == "z" => Axis::Z,
        v => return refused(format!("the axis must be 'x', 'y' or 'z', got {}", js_text(v))),
    };
    let ats = entries.iter().enumerate().map(|(i, e)| match e.get("at") {
        Some(Value::Num(x)) if x.is_finite() => Ok(x + 0.0),
        _ => refused(format!("section {i}'s place must be a finite number")),
    });
    let ats: Vec<f64> = ats.collect::<Result<_, _>>()?;
    let points = |e: &Map| if let Some(Value::List(l)) = e.get("profile") { Some(l.len()) } else { None };
    let plain = is_plain(common) && points(entries[0]).is_some() && entries.iter().all(|e| points(e) == points(entries[0]));
    let sections = entries.iter().zip(ats).enumerate().map(|(i, (e, at))| {
        let what = section_what(i);
        let profile = match e.get("profile") {
            Some(Value::List(l)) if plain && l.len() as f64 <= MAX_PROFILE_POINTS => read_plain(l, &what)?,
            Some(Value::List(l)) if plain => return refused(format!("section {i}'s profile may have at most {MAX_PROFILE_POINTS} points, got {}", l.len())),
            v => read_profile(v, &what)?,
        };
        Ok(LoftSection { profile, at })
    });
    Ok(LoftForm::Axis { axis, sections: sections.collect::<Result<_, SohError>>()? })
}

fn read_path(o: &Map) -> Result<PathLoft, SohError> {
    // The path as given: its points, or the control points and sample count of a curve through them.
    let through = if let Some(Value::Obj(p)) = o.get("path") { Some(p) } else { None };
    if let Some(p) = through {
        check_names(p, &["through", "points"], "the path", WHAT, &[], None)?;
    }
    let label = if through.is_some() { "control point" } else { "path point" };
    let list = match through.map_or(o.get("path"), |p| p.get("through")) {
        Some(Value::List(l)) if l.len() >= 2 => l,
        _ => return refused("the path must be a list of at least 2 points [x, y, z], or { through: [...], points }".into()),
    };
    let controls = list.len();
    check_controls(controls, through.is_some())?;
    let samples = match through.map(|p| p.get("points")) {
        None => None,
        Some(Some(Value::Num(x))) => {
            check_samples(*x)?;
            Some(*x)
        }
        Some(v) => return refused(format!("the path's points must be a whole number of at least 2, got {}", js_text(v))),
    };

    let profile = match per_point("the profile", o.get("profile"))? {
        None => PathLoftProfile::ProfileSpec(read_profile(given(o, "profile"), WHAT)?),
        Some(Some(l)) if l.len() == controls => {
            PathLoftProfile::PerPoint { per_point: l.iter().enumerate().map(|(i, v)| read_profile(Some(v), &format!("{WHAT} ({label} {i})"))).collect::<Result<_, _>>()? }
        }
        Some(l) => return refused(format!("profile perPoint must list one profile per {label} ({controls}), got {}", list_length(l))),
    };
    let points: Vec<Vec3> = list.iter().enumerate().map(|(i, v)| read_vec3(&format!("{label} {i}"), Some(v))).collect::<Result<_, _>>()?;
    let up = given(o, "up").map(|v| read_vec3("up", Some(v))).transpose()?;
    let max_mitre = match given(o, "maxMitre") {
        None => None,
        Some(Value::Num(x)) if x.is_finite() && *x >= 1.0 => Some(*x),
        v => return refused(format!("maxMitre must be a number of at least 1 (how many times a bend may stretch a section), got {}", js_text(v))),
    };
    let scale = match (given(o, "scale"), per_point("the scale", o.get("scale"))?) {
        (None, _) => None,
        (_, Some(Some(l))) if l.len() == controls => Some(PathLoftScale::PerPoint { per_point: l.iter().enumerate().map(|(i, v)| read_scale(&format!("scale {i}"), v)).collect::<Result<_, _>>()? }),
        (_, Some(l)) => return refused(format!("scale perPoint must list one scale per {label} ({controls}), got {}", list_length(l))),
        (Some(v), None) => Some(match read_scale("the scale", v)? {
            PathLoftScalePerPoint::Number(x) => PathLoftScale::Number(x),
            PathLoftScalePerPoint::Pair(p) => PathLoftScale::Pair(p),
        }),
    };
    let blend = pick(o, "blend", PathLoftBlend::from_name, &["smooth", "linear"])?;
    check_blend(blend, through.is_some())?;
    let path = match samples {
        Some(n) => PathLoftPath::ThroughPoints { through: points, points: n },
        None => PathLoftPath::Vec3s(points),
    };
    Ok(PathLoft { path, profile, scale, up, max_mitre, blend })
}

/// The refusals are sectionLoft's own whatever the place is called, as in the original.
impl FromValue for SectionLoftSpec {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        const COMMON: [&str; 6] = ["caps", "shading", "uv", "uvTileFt", "match", "round"];
        let Value::Obj(o) = v else { return refused("the loft must be an object, such as { axis: 'z', sections: [...] }".into()) };
        let forms: Vec<&str> = ["axis", "frames", "path"].into_iter().filter(|k| o.get(k).is_some()).collect();
        let [form] = forms.as_slice() else {
            let got = if forms.is_empty() { "and none was given".to_owned() } else { format!("not {} together", forms.join(" and ")) };
            return refused(format!("give one of axis (with sections), frames or path, {got}"));
        };
        let own: &[&str] = match *form {
            "axis" => &["axis", "sections"],
            "frames" => &["frames"],
            _ => &["path", "profile", "scale", "up", "maxMitre", "blend"],
        };
        check_names(o, &[own, &COMMON].concat(), "the loft", WHAT, &[], None)?;
        let mut common = LoftCommon {
            caps: pick(o, "caps", LoftCaps::from_name, &["both", "start", "end", "none"])?,
            shading: pick(o, "shading", Shading::from_name, &["smooth", "flat"])?,
            uv: pick(o, "uv", LoftCommonUv::from_name, &["along", "none"])?,
            match_: pick(o, "match", LoftCommonMatch::from_name, &["exact", "arc-length"])?,
            uv_tile_ft: None,
            round: read_round(o)?,
        };
        common.uv_tile_ft = match given(o, "uvTileFt") {
            None => None,
            Some(Value::Num(x)) => Some(check_tile(*x)?),
            v => return bad_tile(js_text(v)),
        };
        let form = if *form == "path" { LoftForm::Path(read_path(o)?) } else { read_sections(o, &common)? };
        Ok(SectionLoftSpec { common, form })
    }
}

/// `round`: { start?, end? }, each a radius in feet above 0.
fn read_round(o: &Map) -> Result<Option<LoftRound>, SohError> {
    let m = match given(o, "round") {
        None => return Ok(None),
        Some(Value::Obj(m)) => m,
        _ => return refused("round must be an object, such as { end: 2 }".into()),
    };
    check_names(m, &["start", "end"], "round", WHAT, &[], None)?;
    let radius = |k: &str| match given(m, k) {
        None => Ok(None),
        Some(Value::Num(x)) if x.is_finite() && *x >= MIN_EDGE_FT => Ok(Some(*x)),
        v => refused(format!("round.{k} must be a radius in feet of at least {}, got {}", to_js_string(MIN_EDGE_FT), js_text(v))),
    };
    Ok(Some(LoftRound { start: radius("start")?, end: radius("end")? }))
}

// ------------------------------------------------------------------ checks a spec made in the core needs too

fn bad_tile<T>(got: String) -> Result<T, SohError> {
    refused(format!("uvTileFt must be a distance in feet of at least {}, got {got}", to_js_string(MIN_EDGE_FT)))
}

fn check_tile(x: f64) -> Result<f64, SohError> {
    if x.is_finite() && x >= MIN_EDGE_FT { Ok(x) } else { bad_tile(to_js_string(x)) }
}

/// A path is held to the most points a loft may have before any of them is read.
fn check_controls(n: usize, through: bool) -> Result<(), SohError> {
    if n as f64 > MAX_LOFT_POINTS {
        return refused(format!("the path {} {} points, and a loft may have at most {} points in all; use fewer", if through { "runs through" } else { "has" }, grouped(n as f64), grouped(MAX_LOFT_POINTS)));
    }
    Ok(())
}

fn check_samples(n: f64) -> Result<(), SohError> {
    if !(n.is_finite() && n.trunc() == n && n >= 2.0) {
        return refused(format!("the path's points must be a whole number of at least 2, got {}", to_js_string(n)));
    }
    Ok(())
}

fn check_blend(blend: Option<PathLoftBlend>, through: bool) -> Result<(), SohError> {
    if blend.is_some() && !through {
        return refused("blend is for a path { through, points }; a path of points has a section at each point and nothing to blend".into());
    }
    Ok(())
}

/// Whether a loft with these options and plain sections of one count along an axis is `loft` itself.
fn is_plain(o: &LoftCommon) -> bool {
    matches!(o.caps, None | Some(LoftCaps::Both)) && o.uv == Some(LoftCommonUv::None)
}

/// A whole number of points a ProfileSpec will have, at most (exact for a list, a spline and a mirror), read without checking it.
fn points_of(spec: &ProfileSpec) -> f64 {
    let x = match spec {
        ProfileSpec::Vec2s(l) => l.len() as f64,
        ProfileSpec::Spline { spline } => spline.points,
        ProfileSpec::Mirror { mirror } => 2.0 * mirror.half.len() as f64 - 2.0,
        ProfileSpec::Chamfered { chamfered } => 2.0 * chamfered.points.len() as f64,
        // Four corners of segments + 1 points each, and the middle of the +u side.
        ProfileSpec::RoundedRect { rounded_rect } => 4.0 * (rounded_rect.segments.unwrap_or(4.0) + 1.0) + 1.0,
        ProfileSpec::Ellipse { ellipse } => ellipse.segments.unwrap_or(16.0),
    };
    if x.is_finite() && x > 0.0 { x.ceil().min(MAX_PROFILE_POINTS) } else { 0.0 }
}

/// Refuses a loft over budget, counted from the spec alone, before any profile is checked (the checks grow with the square of a profile's points): `count` sections of up to `most` points.
fn check_budget(count: f64, specs: &[&ProfileSpec], caps: LoftCaps) -> Result<(), SohError> {
    let most = specs.iter().map(|s| points_of(s)).fold(0.0, |a, b| if b > a { b } else { a });
    let cap_count = match caps {
        LoftCaps::Both => 2.0,
        LoftCaps::None => 0.0,
        _ => 1.0,
    };
    let tris = (count - 1.0) * most * 2.0 + cap_count * most;
    let sections = format!("its {} sections of up to {} points", to_js_string(count), to_js_string(most));
    if tris > max_shape_triangles() {
        return Err(over_budget(WHAT, &format!("{sections} make up to {}", triangles(tris)), Some(". Use fewer sections or fewer points in each"), None));
    }
    if count * most > MAX_LOFT_POINTS {
        return refused(format!("{sections} have {} points in all, and a loft may have at most {}. Use fewer sections or fewer points in each", grouped(count * most), grouped(MAX_LOFT_POINTS)));
    }
    Ok(())
}

/// Refuses point lists among `specs` (the profiles as given) that wind differently: profile_of turns a clockwise one round with its point 0 kept, which would join different corners, so the windings must agree (as `loft` asks). `name(i)` names profile i in the refusal ("section 3").
fn check_windings(specs: &[&ProfileSpec], name: &dyn Fn(usize) -> String) -> Result<(), SohError> {
    let ccw: Vec<bool> = specs.iter().map(|p| if let ProfileSpec::Vec2s(l) = p { signed_area(l) > 0.0 } else { true }).collect();
    let Some(odd) = ccw.iter().position(|c| *c != ccw[0]) else { return Ok(()) };
    let way = |c: bool| if c { "counter-clockwise" } else { "clockwise" };
    refused(format!("{} winds {} but {} winds {}; give every section the same winding", name(odd), way(ccw[odd]), name(0), way(ccw[0])))
}

/// The checked profiles, all of one count: refused where they differ under match 'exact', naming `name(k)`, else brought to the largest.
fn matched(profiles: Vec<Vec<Vec2>>, how: LoftCommonMatch, name: &dyn Fn(usize) -> String) -> Result<Vec<Vec<Vec2>>, SohError> {
    if how == LoftCommonMatch::ArcLength {
        return match_counts(&profiles);
    }
    if let Some(k) = profiles.iter().position(|p| p.len() != profiles[0].len()) {
        return refused(format!(
            "{} has {} points and {} has {}; give every section the same number, or pass match: 'arc-length' to add points to the smaller ones",
            name(0),
            profiles[0].len(),
            name(k),
            profiles[k].len()
        ));
    }
    Ok(profiles)
}

// ------------------------------------------------------------------ the loft

/// The options the build step takes, with what goes for one left out.
struct BuildOptions {
    caps: LoftCaps,
    shading: Shading,
    along: bool,
    /// uvTileFt when given.
    tile: Option<f64>,
}

/// A closed solid through 2D sections (ProfileSpecs: point lists or named forms, see profile_of):
/// - `{ axis, sections: [{ profile, at }] }`: each section in the plane across `axis` at `at`, as `loft` places it ((u, v) and the axis right-handed), in order along the axis, ascending or descending;
/// - `{ frames: [{ origin, u, v, profile }] }`: each section on its frame (u, v unit and square; the loft runs along u × v), neighboring sections not crossing (check_frames);
/// - `{ path, profile, scale?, up?, maxMitre? }` (PathLoft): a section at each point of `path` on twist-free frames, mitred at the bends (path_frames), or, with `path: { through, points }`, at `points` points spaced evenly along a centripetal Catmull-Rom curve through the `through` points (sample_through). `profile` is one section for every point, or `{ perPoint }` with one per path point (per `through` point), and `scale` ([u, v] or one number for both, or `{ perPoint }`) sizes it there. On a curve each section's profile and scale follow a smooth curve through the controls' (`blend: 'smooth'`, when left out: no change of slope at a control, so no crease round the loft there), or run straight from each control to the next (`blend: 'linear'`).
///
/// Point j of each section joins point j of the next. With `match: 'arc-length'`, sections of fewer points are first brought up to the largest count (match_counts). The triangles are counted from the spec before any profile is checked, (sections − 1) × points × 2 for the sides and up to points for each cap, and refused past max_shape_triangles; the points, sections × the largest count, past MAX_LOFT_POINTS. A loft of three or more sections is refused where it runs through itself or through one of its caps (check_self_crossing).
pub fn section_loft(spec: &SectionLoftSpec) -> Result<Arc<Mesh>, SohError> {
    let spec = &*rounded(spec)?;
    let c = &spec.common;
    let opts = BuildOptions {
        caps: c.caps.unwrap_or(LoftCaps::Both),
        shading: c.shading.unwrap_or(Shading::Smooth),
        along: c.uv != Some(LoftCommonUv::None),
        tile: c.uv_tile_ft.map(check_tile).transpose()?,
    };
    let how = c.match_.unwrap_or(LoftCommonMatch::Exact);
    let specs: Vec<&ProfileSpec> = match &spec.form {
        LoftForm::Path(p) => return path_loft(p, how, &opts),
        LoftForm::Axis { sections, .. } => sections.iter().map(|s| &s.profile).collect(),
        LoftForm::Frames(l) => l.iter().map(|s| &s.profile).collect(),
    };
    if specs.len() < 2 {
        return refused(format!("{} must be a list of at least 2", if matches!(spec.form, LoftForm::Axis { .. }) { "sections" } else { "frames" }));
    }
    check_budget(specs.len() as f64, &specs, opts.caps)?;

    if let LoftForm::Axis { axis, sections } = &spec.form {
        if let Some(i) = sections.iter().position(|s| !s.at.is_finite()) {
            return refused(format!("section {i}'s place must be a finite number"));
        }
        // `loft` itself: plain points of equal counts, both caps, no UVs along.
        let lists: Option<Vec<LoftShapeSection>> = sections.iter().map(|s| if let ProfileSpec::Vec2s(l) = &s.profile { Some(LoftShapeSection { profile: l.iter().map(|q| q.map(|x| x + 0.0)).collect(), at: s.at + 0.0 }) } else { None }).collect();
        if let Some(lists) = lists.filter(|l| is_plain(c) && l.iter().all(|s| s.profile.len() == l[0].profile.len())) {
            return plain_loft(&lists, *axis, opts.shading);
        }
    }

    let profiles: Vec<Vec<Vec2>> = specs.iter().enumerate().map(|(i, s)| profile_of(s, &section_what(i))).collect::<Result<_, _>>()?;
    let name = |i: usize| format!("section {i}");
    check_windings(&specs, &name)?;
    let mut profiles = matched(profiles, how, &name)?;
    let clean = |p: &Vec3| p.map(|x| x + 0.0);
    // Whether the sections were put in reverse order: the given section 0 is then the last.
    let mut reversed = false;
    let frames: Vec<Frame> = match &spec.form {
        LoftForm::Axis { axis, sections } => {
            let mut ats: Vec<f64> = sections.iter().map(|s| s.at + 0.0).collect();
            let dir = js_sign(ats[1] - ats[0]);
            if let Some(i) = (1..ats.len()).find(|i| {
                let step = ats[*i] - ats[i - 1];
                !(step.abs() >= MIN_EDGE_FT) || js_sign(step) != dir
            }) {
                return refused(format!("the sections must be in order along the axis, each at a different place (section {i})"));
            }
            // Descending sections run the other way round: put them in ascending order, as `loft` does.
            if dir < 0.0 {
                ats.reverse();
                profiles.reverse();
                reversed = true;
            }
            axis_frames(*axis, &ats)
        }
        LoftForm::Frames(l) => l.iter().map(|s| Frame { origin: clean(&s.frame.origin), u: clean(&s.frame.u), v: clean(&s.frame.v) }).collect(),
        LoftForm::Path(_) => vec![],
    };
    build_loft(&frames, &profiles, &opts, reversed)
}

fn plain_loft(sections: &[LoftShapeSection], axis: Axis, shading: Shading) -> Result<Arc<Mesh>, SohError> {
    let shape = loft_shape(WHAT, sections, &axis)?;
    let faces = loft_faces(WHAT, &shape, &axis, shading)?.faces;
    if shape.count >= 3.0 {
        // The side quads as two triangles each, for the crossing test (the axis form's bands are kept apart by its stations).
        let (sides, caps) = shape.polys.split_at(shape.sides as usize);
        let bands: Vec<Vec<Tri>> = sides.chunks(shape.points as usize).map(|band| band.iter().flat_map(|p| [[p[0], p[1], p[2]], [p[0], p[2], p[3]]]).collect()).collect();
        check_self_crossing(WHAT, &bands, &caps.iter().map(|p| [p[0], p[1], p[2]]).collect::<Vec<Tri>>())?;
    }
    Ok(clean_faces(&faces).faces)
}

fn pair_of(s: &PathLoftScalePerPoint, label: &str) -> Result<Vec2, SohError> {
    let p = match s {
        PathLoftScalePerPoint::Number(x) => [*x; 2],
        PathLoftScalePerPoint::Pair(p) => *p,
    };
    if !p.iter().all(|x| x.is_finite() && *x > 0.0) {
        let got = match s {
            PathLoftScalePerPoint::Number(x) => Value::Num(*x),
            PathLoftScalePerPoint::Pair(p) => Value::List(p.map(Value::Num).to_vec()),
        };
        return refused(format!("{label} must be a number above 0, or [u, v] with both above 0, got {}", json_text(Some(&got))));
    }
    Ok(p)
}

/// The path form of section_loft.
fn path_loft(o: &PathLoft, how: LoftCommonMatch, opts: &BuildOptions) -> Result<Arc<Mesh>, SohError> {
    let (path, through) = match &o.path {
        PathLoftPath::Vec3s(l) => (l, None),
        PathLoftPath::ThroughPoints { through, points } => (through, Some(*points)),
    };
    let controls = path.len();
    let label = if through.is_some() { "control point" } else { "path point" };
    if controls < 2 {
        return refused("the path must be a list of at least 2 points [x, y, z], or { through: [...], points }".into());
    }
    check_controls(controls, through.is_some())?;
    through.map_or(Ok(()), check_samples)?;
    let count = through.unwrap_or(controls as f64);
    let (specs, per_profile): (Vec<&ProfileSpec>, bool) = match &o.profile {
        PathLoftProfile::ProfileSpec(p) => (vec![p], false),
        PathLoftProfile::PerPoint { per_point } => (per_point.iter().collect(), true),
    };
    if per_profile && specs.len() != controls {
        return refused(format!("profile perPoint must list one profile per {label} ({controls}), got {}", specs.len()));
    }
    check_budget(count, &specs, opts.caps)?;
    if let Some(x) = o.max_mitre.filter(|x| !(x.is_finite() && *x >= 1.0)) {
        return refused(format!("maxMitre must be a number of at least 1 (how many times a bend may stretch a section), got {}", to_js_string(x)));
    }
    let scales: Vec<Vec2> = match &o.scale {
        None => vec![[1.0, 1.0]],
        Some(PathLoftScale::Number(x)) => vec![pair_of(&PathLoftScalePerPoint::Number(*x), "the scale")?],
        Some(PathLoftScale::Pair(p)) => vec![pair_of(&PathLoftScalePerPoint::Pair(*p), "the scale")?],
        Some(PathLoftScale::PerPoint { per_point }) if per_point.len() == controls => per_point.iter().enumerate().map(|(i, s)| pair_of(s, &format!("scale {i}"))).collect::<Result<_, _>>()?,
        Some(PathLoftScale::PerPoint { per_point }) => return refused(format!("scale perPoint must list one scale per {label} ({controls}), got {}", per_point.len())),
    };
    let scale_at = |i: usize| &scales[if scales.len() == 1 { 0 } else { i }];
    check_blend(o.blend, through.is_some())?;
    let profile_what = |i: usize| if per_profile { format!("{WHAT} ({label} {i})") } else { WHAT.to_owned() };
    let ctrl: Vec<Vec<Vec2>> = specs.iter().enumerate().map(|(i, s)| profile_of(s, &profile_what(i))).collect::<Result<_, _>>()?;
    let name = |i: usize| format!("{label} {i}'s profile");
    check_windings(&specs, &name)?;
    // Matched before any blending, so every section between two controls joins the same points.
    let ctrl = matched(ctrl, how, &name)?;
    let ctrl_at = |i: usize| &ctrl[if ctrl.len() == 1 { 0 } else { i }];

    // Each section's point on the path, profile and scale.
    let (points, profiles, sizes): (Vec<Vec3>, Vec<Vec<Vec2>>, Vec<Vec2>) = if through.is_some() {
        let s = sample_through(path, count, WHAT)?;
        // One number's value at a sample: `at(i)` its value at control i. 'smooth' is the cubic through the controls'
        // values over the length along the path (a Hermite span whose slope at each control is the chord across its two
        // neighbors, Catmull-Rom's rule for uneven spacing; at an end, the chord of the end span), so it has no change of
        // slope at a control and the loft no crease there. 'linear' is the straight line between the two controls.
        let last = controls - 1;
        let value = |j: usize, at: &dyn Fn(usize) -> f64| {
            let (k, f) = (s.span[j] as usize, s.frac[j]);
            let (a, b) = (at(k), at(k + 1));
            if f == 0.0 {
                return a;
            }
            if f == 1.0 {
                return b;
            }
            if o.blend == Some(PathLoftBlend::Linear) {
                return a + (b - a) * f;
            }
            let l = s.lengths[k];
            let slope = |i: usize| {
                if i == 0 {
                    (at(1) - at(0)) / s.lengths[0]
                } else if i == last {
                    (at(last) - at(last - 1)) / s.lengths[last - 1]
                } else {
                    (at(i + 1) - at(i - 1)) / (s.lengths[i - 1] + s.lengths[i])
                }
            };
            let (f2, f3) = (f * f, f * f * f);
            (2.0 * f3 - 3.0 * f2 + 1.0) * a + (f3 - 2.0 * f2 + f) * l * slope(k) + (-2.0 * f3 + 3.0 * f2) * b + (f3 - f2) * l * slope(k + 1)
        };
        // A section between two controls is checked as a profile is (a curve through very different sections can cross itself).
        let mut profiles = Vec::with_capacity(s.span.len());
        let mut sizes = Vec::with_capacity(s.span.len());
        for j in 0..s.span.len() {
            let (k, f) = (s.span[j] as usize, s.frac[j]);
            profiles.push(if ctrl.len() == 1 || f == 0.0 || f == 1.0 {
                ctrl_at(k + usize::from(f == 1.0)).clone()
            } else {
                let q: Vec<Vec2> = (0..ctrl[0].len()).map(|q| [value(j, &|i| ctrl_at(i)[q][0]), value(j, &|i| ctrl_at(i)[q][1])]).collect();
                profile_of(&ProfileSpec::Vec2s(q), &format!("{WHAT} (the section at path sample {j})"))?
            });
            // A scale stays above 0: where the curve would take it to 0 or below, the straight line between the controls.
            sizes.push(if scales.len() == 1 {
                scales[0]
            } else {
                [0, 1].map(|c| {
                    let v = value(j, &|i| scale_at(i)[c]);
                    if v > 0.0 { v } else { scale_at(k)[c] + (scale_at(k + 1)[c] - scale_at(k)[c]) * f }
                })
            });
        }
        (s.points, profiles, sizes)
    } else {
        (path.clone(), (0..controls).map(|i| ctrl_at(i).clone()).collect(), (0..controls).map(|i| *scale_at(i)).collect())
    };
    let profiles = match_counts(&profiles)?;

    let frames = path_frames(&points, o.up.as_ref(), o.max_mitre, WHAT, Some(through.is_some()))?;
    let placed: Vec<Vec<Vec2>> = profiles
        .iter()
        .zip(&sizes)
        .zip(&frames)
        .map(|((q, &[su, sv]), f)| {
            if su == 1.0 && sv == 1.0 {
                return stretch_profile(q, &f.stretch);
            }
            stretch_profile(&q.iter().map(|r| [r[0] * su + 0.0, r[1] * sv + 0.0]).collect::<Vec<_>>(), &f.stretch)
        })
        .collect();
    build_loft(&frames.iter().map(|f| Frame { origin: f.origin, u: f.u, v: f.v }).collect::<Vec<_>>(), &placed, opts, false)
}

/// A 2D polygon's area centroid.
fn centroid2(p: &[Vec2]) -> Vec2 {
    let (mut a, mut cx, mut cy) = (0.0, 0.0, 0.0);
    let o = p[0];
    for w in p[1..].windows(2) {
        let (b, c) = (w[0], w[1]);
        let w = (b[0] - o[0]) * (c[1] - o[1]) - (b[1] - o[1]) * (c[0] - o[0]);
        a += w;
        cx += w * (o[0] + b[0] + c[0]);
        cy += w * (o[1] + b[1] + c[1]);
    }
    [cx / (3.0 * a), cy / (3.0 * a)]
}

/// A UV value as f32, as shapes.ts's triFace stores one; values within 1e-9 of a whole number snap to it.
fn f32_uv(x: f64) -> f64 {
    let r = js_round(x);
    if (x - r).abs() < 1e-9 { r + 0.0 } else { fround(x) }
}

/// A unit normal with -0 made 0.
fn clean_unit(a: &Vec3) -> Vec3 {
    unit_recip(a).map(|x| x + 0.0)
}

/// The faces of a loft through `profiles` (one per section, all the same count) on `frames`: check_frames first, then sides, caps, normals and the self-crossing test. `reversed`: the sections were put in reverse order, so the given section 0 is the last (caps 'start' and 'end', and v, follow the given order).
fn build_loft(frames: &[Frame], profiles: &[Vec<Vec2>], opts: &BuildOptions, reversed: bool) -> Result<Arc<Mesh>, SohError> {
    let count = frames.len();
    let n = profiles[0].len();
    let frames = normalize_frames(WHAT, frames, profiles)?;

    let placed: Vec<Vec<Vec3>> = profiles.iter().zip(&frames).map(|(p, f)| p.iter().map(|q| on_frame(f, q)).collect()).collect();
    let side = |ps: &[Vec3], j: usize| length(&sub(&ps[(j + 1) % n], &ps[j]));

    // UVs along: u by perimeter from point 0, v by the distance along the sections' centers.
    let u_at: Vec<Vec<f64>> = placed
        .iter()
        .map(|ps| {
            let mut cum = vec![0.0];
            for j in 0..n {
                cum.push(cum[j] + side(ps, j));
            }
            cum.iter().map(|c| c / cum[n]).collect()
        })
        .collect();
    let centers: Vec<Vec3> = profiles.iter().zip(&frames).map(|(p, f)| on_frame(f, &centroid2(p))).collect();
    let mut run = vec![0.0];
    for s in 1..count {
        run.push(run[s - 1] + length(&sub(&centers[s], &centers[s - 1])));
    }
    // Measured from the given section 0, whichever end that is.
    let along: Vec<f64> = run.iter().map(|d| if reversed { run[count - 1] - d } else { *d }).collect();
    // With no tile asked for, whole ones round the loft by its middling girth, and the same feet along (build/fresh_look.rs).
    let girth = placed.iter().map(|ps| (0..n).fold(0.0, |sum, j| sum + side(ps, j))).sum::<f64>() / count as f64;
    let (tiles, tile_ft) = opts.tile.map_or_else(|| (tiles_round(girth), TILE_FT), |t| (1.0, t));

    let flat = opts.shading == Shading::Flat;
    let mut polys: Vec<Poly> = Vec::with_capacity((count - 1) * n + 2);
    let mut pt = |s: f64, j: u32| placed[s as usize][j as usize % n];
    for s in 0..count - 1 {
        for i in 0..n {
            // k is the point number before wrapping, so the last quad's far edge has u 1.
            let at = [(s, i), (s, i + 1), (s + 1, i + 1), (s + 1, i)];
            let pos = at.map(|(a, k)| placed[a][k % n]);
            let own = unit_recip(&newell(&pos));
            let uvs: Vec<Vec2> = if opts.along { at.iter().map(|&(a, k)| [f32_uv(u_at[a][k] * tiles), f32_uv(along[a] / tile_ft)]).collect() } else { planar_uv(&pos, None) };
            let corners = at.iter().enumerate().map(|(c, &(a, k))| {
                // A turn further round, so the point before point 0 has a number too.
                let normal = if flat { own } else { clean_unit(&loft_normal(&mut pt, count as f64, s as f64, (i + n) as u32, a as f64, (k + n) as u32)) };
                Corner { pos: pos[c], uv: uvs[c], normal, extra: vec![0] }
            });
            polys.push(Poly { corners: corners.collect(), attr: vec![0] });
        }
    }
    let cap = |s: usize, order: &mut dyn Iterator<Item = usize>| {
        let pos: Vec<Vec3> = order.map(|j| placed[s][j]).collect();
        let normal = clean_unit(&newell(&pos));
        let uvs = if opts.along && opts.tile.is_none() { laid_polygon(&pos, &normal) } else { planar_uv(&pos, None) };
        Poly { corners: pos.iter().zip(uvs).map(|(p, uv)| Corner { pos: *p, uv, normal, extra: vec![0] }).collect(), attr: vec![0] }
    };
    // 'start' is the given section 0's end.
    let has = |end: LoftCaps| opts.caps == LoftCaps::Both || opts.caps == end;
    if has(if reversed { LoftCaps::End } else { LoftCaps::Start }) {
        polys.push(cap(0, &mut std::iter::once(0).chain((1..n).rev())));
    }
    if has(if reversed { LoftCaps::Start } else { LoftCaps::End }) {
        polys.push(cap(count - 1, &mut (0..n)));
    }
    let made = faces_from_corners(&polys, WHAT)?;

    // Normals: flat ones are each stored triangle's own; a smooth one more than 89 degrees from its triangle's is not
    // used there (the triangle's own is), as `loft` does. Each side is two triangles, however it was stored.
    let tris: Vec<Tri> = made.shape.pos.view().tris().map(|t| t.map(|p| *p)).collect();
    let in_band = 2 * n;
    let sides = (count - 1) * in_band;
    let least = fallback_min_dot();
    let nrm = made.nrm.view();
    let relit = tris.iter().enumerate().flat_map(|(t, tri)| {
        let own = tri_normal(tri).map(|x| x + 0.0);
        (0..3).map(move |k| (t * 3 + k) as u32).filter(move |c| flat || t >= sides || !(dot(nrm.at(*c), &own) >= least)).map(move |c| (c, own))
    });
    let mut columns = Columns::of(&made);
    columns.nrm = made.nrm.set(relit);
    let faces = columns.finish(Some(&made));

    // The caps are in the test: a later part of the loft running back through one is refused.
    if count >= 3 {
        check_self_crossing(WHAT, &tris[..sides].chunks(in_band).map(<[Tri]>::to_vec).collect::<Vec<_>>(), &tris[sides..])?;
    }
    Ok(clean_faces(&faces).faces)
}
