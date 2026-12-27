// SPDX-License-Identifier: MIT
//! The section loft (build/hull/loft.ts): a closed solid through 2D sections placed along a world axis, on given frames, or
//! along a path on twist-free mitred frames, capped at either end or both, with simple UVs that run round each section and
//! along the loft.
//!
//! The axis form with plain point profiles, both caps and uv 'none' is `loft` (build/shapes.rs) exactly. Every other case
//! places each section on its frame and builds through faces_from_corners: each side a quad (two triangles where its corners
//! aren't flat), each cap one polygon, side corners lit by loft_normal over the placed points and caps flat. A smooth normal
//! more than 89 degrees from its triangle's own is not used there, as in `loft`.
//!
//! Two sections in one place are a step, a flat shoulder. Those lofts are made as a form drawn with a step is (rings.rs), whose points may stay where they are.

#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::build::clean::clean_faces;
use crate::build::hull::forms::drawn_loft;
use crate::build::hull::frames::{against_direction, ahead_of_plane, axis_frames, check_self_crossing, normalize_frames, on_frame, orthonormalize_frame, path_frames, point_text, sample_through, stretch_profile, AheadOfPlanePlane, Frame};
use crate::build::fresh_look::{laid_polygon, tiles_round, TILE_FT};
use crate::build::hull::kernel::{faces_from_corners, planar_uv, Corner, Poly, Tri};
use crate::build::hull::loft_round::{rounded, LoftRound};
use crate::build::hull::profiles::{js_text, match_counts, profile_of, read_profile, ProfileSpec};
use crate::build::hull::rings::{build_dressed, through_itself, Dress, FaceOf};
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
use crate::vec3::{add, cross, dot, length, newell, scale, sub, unit_recip, Vec2, Vec3};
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

pub(super) const WHAT: &str = "sectionLoft";

pub(super) fn refused<T>(text: String) -> Result<T, SohError> {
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

/// A loft's sections as it joins them, in the order it runs.
pub(super) struct Laid {
    /// Unit and square, but for those along a path as path_frames gives them.
    pub frames: Vec<Frame>,
    /// Counter-clockwise, all with as many points.
    pub profiles: Vec<Vec<Vec2>>,
    /// It runs the other way than its sections were given: down an axis. The given section 0 is then the last.
    pub reversed: bool,
    /// The sections that stand in one place with the one before them.
    pub steps: Vec<usize>,
}

/// The profiles of a loft across an axis or on frames, held to the limits before any is checked; none for one along a path.
fn given_profiles(spec: &SectionLoftSpec) -> Result<Vec<&ProfileSpec>, SohError> {
    let (specs, label): (Vec<&ProfileSpec>, &str) = match &spec.form {
        LoftForm::Path(_) => return Ok(vec![]),
        LoftForm::Axis { sections, .. } => (sections.iter().map(|s| &s.profile).collect(), "sections"),
        LoftForm::Frames(l) => (l.iter().map(|s| &s.profile).collect(), "frames"),
    };
    if specs.len() < 2 {
        return refused(format!("{label} must be a list of at least 2"));
    }
    check_budget(specs.len() as f64, &specs, spec.common.caps.unwrap_or(LoftCaps::Both))?;
    if let LoftForm::Axis { sections, .. } = &spec.form {
        if let Some(i) = sections.iter().position(|s| !s.at.is_finite()) {
            return refused(format!("section {i}'s place must be a finite number"));
        }
    }
    Ok(specs)
}

/// The sections of a loft, checked, without its rounding (loft_round.rs) and before they are held against one another in space.
pub(super) fn laid(spec: &SectionLoftSpec) -> Result<Laid, SohError> {
    let how = spec.common.match_.unwrap_or(LoftCommonMatch::Exact);
    let specs = given_profiles(spec)?;
    let profiles: Vec<Vec<Vec2>> = specs.iter().enumerate().map(|(i, s)| profile_of(s, &section_what(i))).collect::<Result<_, _>>()?;
    let name = |i: usize| format!("section {i}");
    check_windings(&specs, &name)?;
    let mut profiles = matched(profiles, how, &name)?;
    let count = profiles.len();
    match &spec.form {
        LoftForm::Axis { axis, sections } => {
            let mut ats: Vec<f64> = sections.iter().map(|s| s.at + 0.0).collect();
            let mut steps = steps_along(&mut ats)?;
            check_steps(&steps, count)?;
            // Descending sections run the other way round: put them in ascending order, as `loft` does.
            let reversed = ats[count - 1] < ats[0];
            if reversed {
                ats.reverse();
                profiles.reverse();
                steps = steps.iter().rev().map(|k| count - k).collect();
            }
            Ok(Laid { frames: axis_frames(*axis, &ats), profiles, reversed, steps })
        }
        LoftForm::Frames(l) => {
            let frames: Vec<Frame> = l.iter().enumerate().map(|(k, s)| orthonormalize_frame(WHAT, &format!("frame {k}"), &s.frame)).collect::<Result<_, _>>()?;
            let steps: Vec<usize> = (1..count).filter(|k| in_one_plane([&frames[k - 1], &frames[*k]], [&profiles[k - 1], &profiles[*k]])).collect();
            check_steps(&steps, count)?;
            if !steps.is_empty() {
                check_apart(&frames, &profiles, &steps)?;
            }
            Ok(Laid { frames, profiles, reversed: false, steps })
        }
        LoftForm::Path(p) => {
            let (frames, profiles) = path_sections(p, how, spec.common.caps.unwrap_or(LoftCaps::Both))?;
            Ok(Laid { frames, profiles, reversed: false, steps: vec![] })
        }
    }
}

/// The steps among sections along an axis: those nearer than MIN_EDGE_FT to the one before them, which are put in its place. Refused where the rest don't follow one another.
fn steps_along(ats: &mut [f64]) -> Result<Vec<usize>, SohError> {
    let mut steps = vec![];
    let mut dir = 0.0;
    for i in 1..ats.len() {
        let step = ats[i] - ats[i - 1];
        if step.abs() < MIN_EDGE_FT {
            ats[i] = ats[i - 1];
            steps.push(i);
            continue;
        }
        if dir == 0.0 {
            dir = js_sign(step);
        }
        if js_sign(step) != dir {
            return refused(format!("the sections must be in order along the axis, and section {i} goes back"));
        }
    }
    Ok(steps)
}

/// Whether two sections lie in one plane and face one way. Their frames are unit and square.
fn in_one_plane(f: [&Frame; 2], p: [&Vec<Vec2>; 2]) -> bool {
    let n = f.map(|f| cross(&f.u, &f.v));
    let on = |of: usize, plane: usize| p[of].iter().all(|q| dot(&sub(&on_frame(f[of], q), &f[plane].origin), &n[plane]).abs() < MIN_EDGE_FT);
    dot(&n[0], &n[1]) > 0.0 && on(1, 0) && on(0, 1)
}

/// Refuses more than two sections in one place, and a step at an end, where its shoulder would lie on the cap.
fn check_steps(steps: &[usize], count: usize) -> Result<(), SohError> {
    if let Some(w) = steps.windows(2).find(|w| w[1] == w[0] + 1) {
        return refused(format!("sections {}, {} and {} are at one place; a step has two there, the larger and the smaller", w[0] - 1, w[0], w[1]));
    }
    match steps.iter().find(|k| **k == 1 || **k + 1 == count) {
        Some(k) => refused(format!("sections {} and {k} are at one place, at an end of the loft; a step needs a section before it and one after it", k - 1)),
        None => Ok(()),
    }
}

/// normalize_frames' check for sections among which there are steps: that no two neighbors cross but those that lie in one plane.
fn check_apart(frames: &[Frame], profiles: &[Vec<Vec2>], steps: &[usize]) -> Result<(), SohError> {
    let placed = |k: usize| -> Vec<Vec3> { profiles[k].iter().map(|q| on_frame(&frames[k], q)).collect() };
    let plane = |k: usize, way: f64| AheadOfPlanePlane { point: frames[k].origin, normal: scale(&cross(&frames[k].u, &frames[k].v), way) };
    for k in (1..frames.len()).filter(|k| !steps.contains(k)) {
        if ahead_of_plane(&placed(k), &plane(k - 1, 1.0)).is_some() || ahead_of_plane(&placed(k - 1), &plane(k, -1.0)).is_some() {
            return refused(against_direction(frames, profiles, steps).unwrap_or_else(|| format!("sections {} and {k} cross; space them further apart or turn them less", k - 1)));
        }
    }
    Ok(())
}

/// A closed solid through 2D sections (ProfileSpecs: point lists or named forms, see profile_of):
/// - `{ axis, sections: [{ profile, at }] }`: each section in the plane across `axis` at `at`, as `loft` places it ((u, v) and the axis right-handed), in order along the axis, ascending or descending;
/// - `{ frames: [{ origin, u, v, profile }] }`: each section on its frame (u, v unit and square; the loft runs along u × v), neighboring sections not crossing (check_frames);
/// - `{ path, profile, scale?, up?, maxMitre? }` (PathLoft): a section at each point of `path` on twist-free frames, mitred at the bends (path_frames), or, with `path: { through, points }`, at `points` points spaced evenly along a centripetal Catmull-Rom curve through the `through` points (sample_through). `profile` is one section for every point, or `{ perPoint }` with one per path point (per `through` point), and `scale` ([u, v] or one number for both, or `{ perPoint }`) sizes it there. On a curve each section's profile and scale follow a smooth curve through the controls' (`blend: 'smooth'`, when left out: no change of slope at a control, so no crease round the loft there), or run straight from each control to the next (`blend: 'linear'`).
///
/// Point j of each section joins point j of the next. With `match: 'arc-length'`, sections of fewer points are first brought up to the largest count (match_counts). The triangles are counted from the spec before any profile is checked, (sections − 1) × points × 2 for the sides and up to points for each cap, and refused past max_shape_triangles; the points, sections × the largest count, past MAX_LOFT_POINTS. A loft of three or more sections is refused where it runs through itself or through one of its caps (check_self_crossing).
///
/// Two sections at one place across an axis, or on frames in one plane, make a step (`stepped`). An end with a radius (`round`) is rounded (loft_round.rs).
pub fn section_loft(spec: &SectionLoftSpec) -> Result<Arc<Mesh>, SohError> {
    let spec = &*rounded(spec)?;
    let c = &spec.common;
    let opts = BuildOptions {
        caps: c.caps.unwrap_or(LoftCaps::Both),
        shading: c.shading.unwrap_or(Shading::Smooth),
        along: c.uv != Some(LoftCommonUv::None),
        tile: c.uv_tile_ft.map(check_tile).transpose()?,
    };
    given_profiles(spec)?;
    if let LoftForm::Axis { axis, sections } = &spec.form {
        // `loft` itself: plain points of equal counts, both caps, no UVs along. It has no steps.
        let lists: Option<Vec<LoftShapeSection>> = sections.iter().map(|s| if let ProfileSpec::Vec2s(l) = &s.profile { Some(LoftShapeSection { profile: l.iter().map(|q| q.map(|x| x + 0.0)).collect(), at: s.at + 0.0 }) } else { None }).collect();
        let is_loft = |l: &Vec<LoftShapeSection>| is_plain(c) && l.iter().all(|s| s.profile.len() == l[0].profile.len()) && l.windows(2).all(|w| (w[1].at - w[0].at).abs() >= MIN_EDGE_FT);
        if let Some(lists) = lists.filter(is_loft) {
            return plain_loft(&lists, *axis, opts.shading);
        }
    }
    let laid = laid(spec)?;
    if !laid.steps.is_empty() {
        return stepped(spec, &opts);
    }
    build_loft(&laid.frames, &laid.profiles, &opts, laid.reversed)
}

/// A loft with a step: the faces of the form it is kept as (`drawn_loft`), lit and laid as the loft's options say. Between the two sections of a step is a flat shoulder. All of it faces one way,
/// or its faces would lie over one another; and then it is all that the larger outline has round the smaller, once.
fn stepped(spec: &SectionLoftSpec, opts: &BuildOptions) -> Result<Arc<Mesh>, SohError> {
    let Some(form) = drawn_loft(spec, None) else {
        return refused("a loft with a step must run on one way, and its sections turn too far from the first; make two lofts, one up to the step and one from it".into());
    };
    let made = build_dressed(&form, &Dress { flat: opts.shading == Shading::Flat, tile: opts.tile, planar: !opts.along })?.mesh;
    let pos = made.faces.shape.pos.view();
    let tri = |t: u32| pos.tri(t).map(|p| *p);
    let middle = |t: &Tri| point_text(&scale(&add(&add(&t[0], &t[1]), &t[2]), 1.0 / 3.0));
    for ring in (1..form.sections.len()).filter(|k| form.sections[*k].at == form.sections[k - 1].at).map(|k| k as u32 - 1) {
        let shoulder: Vec<Tri> = (0..made.faces.faces()).filter(|f| matches!(made.of[*f as usize], FaceOf::Side { ring: r, .. } if r == ring)).flat_map(|f| made.faces.tris(f)).map(tri).collect();
        let all = shoulder.iter().fold([0.0; 3], |sum, t| add(&sum, &newell(t)));
        if let Some(t) = shoulder.iter().find(|t| !(dot(&newell(*t), &all) > 0.0)) {
            return refused(format!(
                "the shoulder of the step folds over itself near {}; of the two sections there one must lie within the other, and point j of one must be beside point j of the other",
                middle(t)
            ));
        }
    }
    if let Some(t) = through_itself(&made)? {
        return refused(format!("the loft runs through itself near {}; move or turn the sections there so it clears itself", middle(&tri(t))));
    }
    Ok(made.faces)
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

/// The sections of a loft along a path: the frame at each of its points, or samples, and the profile there, scaled and mitred.
fn path_sections(o: &PathLoft, how: LoftCommonMatch, caps: LoftCaps) -> Result<(Vec<Frame>, Vec<Vec<Vec2>>), SohError> {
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
    check_budget(count, &specs, caps)?;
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
    Ok((frames.iter().map(|f| Frame { origin: f.origin, u: f.u, v: f.v }).collect(), placed))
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

#[cfg(test)]
mod step_tests {
    use super::*;
    use crate::build::hull::kernel::{check_closed_solid, signed_volume};

    /// Corners up and across, as a profile on the y axis is given: `z` from and to, and `x` to either side.
    fn boxed(z: [f64; 2], x: f64) -> ProfileSpec {
        ProfileSpec::Vec2s(vec![[z[0], -x], [z[1], -x], [z[1], x], [z[0], x]])
    }
    fn along(sections: Vec<(f64, ProfileSpec)>) -> SectionLoftSpec {
        SectionLoftSpec { common: LoftCommon::default(), form: LoftForm::Axis { axis: Axis::Y, sections: sections.into_iter().map(|(at, profile)| LoftSection { profile, at }).collect() } }
    }
    /// 10 by 10 ft for 20 ft, then as `then` has it for 10 more.
    fn stepped_to(then: ProfileSpec) -> SectionLoftSpec {
        along(vec![(0.0, boxed([-5.0, 5.0], 5.0)), (20.0, boxed([-5.0, 5.0], 5.0)), (20.0, then.clone()), (30.0, then)])
    }
    #[track_caller]
    fn closed(spec: &SectionLoftSpec) -> Arc<Mesh> {
        let m = section_loft(spec).unwrap_or_else(|e| panic!("{}", e.message));
        check_closed_solid("the loft", &m, "it").unwrap_or_else(|e| panic!("{}", e.message));
        m
    }
    #[track_caller]
    fn why(spec: &SectionLoftSpec) -> String {
        section_loft(spec).err().unwrap_or_else(|| panic!("not refused")).message
    }
    /// The area of the triangles that lie at `y`, with 1 or -1 for the way each looks along the ship.
    fn shoulder(m: &Mesh, y: f64) -> (f64, Vec<f64>) {
        let tris: Vec<Tri> = m.shape.pos.view().tris().map(|t| t.map(|p| *p)).filter(|t| t.iter().all(|p| (p[1] - y).abs() < 1e-9)).collect();
        let mut ways: Vec<f64> = tris.iter().map(|t| tri_normal(t)[1].signum()).collect();
        ways.dedup();
        (tris.iter().map(|t| length(&newell(t)) / 2.0).sum(), ways)
    }

    #[test]
    fn a_step_is_a_flat_shoulder_that_looks_one_way() {
        let m = closed(&stepped_to(boxed([-2.0, 2.0], 2.0)));
        assert!((signed_volume(&m) - 2160.0).abs() < 1e-6, "{}", signed_volume(&m));
        let (area, ways) = shoulder(&m, 20.0);
        assert!((area - 84.0).abs() < 1e-6 && ways == [1.0], "{area} {ways:?}");
        // From the smaller to the larger it looks back, and the same sections given from the far end on are the same loft.
        let LoftForm::Axis { axis, mut sections } = stepped_to(boxed([-2.0, 2.0], 2.0)).form else { panic!("an axis") };
        sections.iter_mut().for_each(|s| s.at = 30.0 - s.at);
        let turned = |sections: Vec<LoftSection>| closed(&SectionLoftSpec { common: LoftCommon::default(), form: LoftForm::Axis { axis, sections } });
        let down = turned(sections.clone());
        sections.reverse();
        let up = turned(sections);
        for m in [&down, &up] {
            assert!((signed_volume(m) - 2160.0).abs() < 1e-6 && shoulder(m, 10.0).1 == [-1.0]);
        }
    }

    #[test]
    fn a_step_may_leave_a_side_where_it_is() {
        // The floor goes on, and on it the smaller part stands.
        let m = closed(&stepped_to(boxed([-5.0, 1.0], 3.0)));
        assert!((signed_volume(&m) - (2000.0 + 360.0)).abs() < 1e-6);
        assert!((shoulder(&m, 20.0).0 - (100.0 - 36.0)).abs() < 1e-6);
        // Only the roof comes down.
        let m = closed(&stepped_to(boxed([-5.0, 1.0], 5.0)));
        assert!((signed_volume(&m) - 2600.0).abs() < 1e-6 && (shoulder(&m, 20.0).0 - 40.0).abs() < 1e-6);
        // Two that are alike leave no shoulder, and two a hair apart are in one place.
        assert_eq!(shoulder(&closed(&stepped_to(boxed([-5.0, 5.0], 5.0))), 20.0).0, 0.0);
        let near = along(vec![(0.0, boxed([-5.0, 5.0], 5.0)), (20.0, boxed([-5.0, 5.0], 5.0)), (20.00005, boxed([-2.0, 2.0], 2.0)), (30.0, boxed([-2.0, 2.0], 2.0))]);
        assert!((signed_volume(&closed(&near)) - 2160.0).abs() < 1e-3);
    }

    #[test]
    fn a_step_that_shares_a_side_can_be_cut_across() {
        use crate::build::hull::boolean::{boolean_joined, BooleanMode, BooleanOptions};
        use crate::build::hull::kernel::face_faults;
        // Half as wide behind the step, one side running on, given from either end; and one whose sides before it are bent.
        let half = || boxed([-5.0, 0.0], 5.0);
        let up = stepped_to(half());
        let down = along(vec![(0.0, half()), (10.0, half()), (10.0, boxed([-5.0, 5.0], 5.0)), (20.0, boxed([-5.0, 5.0], 5.0))]);
        let leaning = ProfileSpec::Vec2s(vec![[-5.0, -5.0], [4.0, -7.0], [5.0, 5.0], [-6.0, 4.0]]);
        let bent = along(vec![(0.0, leaning), (20.0, boxed([-5.0, 5.0], 5.0)), (20.0, half()), (30.0, half())]);
        for (spec, y) in [(up, 20.0), (down, 10.0), (bent, 20.0)] {
            let m = closed(&spec);
            let f = face_faults(&m);
            assert_eq!((f.open, f.t_junctions, f.degenerate, f.lit_behind, f.odd_edges), (0.0, 0.0, 0.0, 0.0, 0.0), "{:?}", f.points);
            for (lo, hi) in [([-1.0, y - 2.0, -9.0], [1.0, y + 2.0, 9.0]), ([-1.1, y - 1.9, -9.0], [1.3, y + 2.2, 9.0]), ([1.1, y - 1.9, -9.0], [2.3, y + 2.2, 9.0])] {
                let cutter = crate::build::shapes::box_(&lo, &hi).unwrap_or_else(|e| panic!("{}", e.message));
                let r = boolean_joined(&m, &cutter, BooleanMode::Difference, &BooleanOptions::default()).unwrap_or_else(|e| panic!("{}", e.message));
                check_closed_solid("test", &r.faces, "the cut loft").unwrap_or_else(|e| panic!("{}", e.message));
            }
        }
    }

    #[test]
    fn a_step_with_other_shapes_inward_corners_and_a_groove() {
        let ring = |r: f64, turn: f64| ProfileSpec::Vec2s((0..12).map(|i| f64::from(i) * std::f64::consts::PI / 6.0 + turn).map(|a| [r * a.cos(), r * a.sin()]).collect());
        let l = |t: f64, by: f64| ProfileSpec::Vec2s(vec![[by, by], [20.0 - by, by], [20.0 - by, t - by], [t - by, t - by], [t - by, 16.0 - by], [by, 16.0 - by]]);
        // A round one whose inner ring is turned a little.
        assert_eq!(shoulder(&closed(&along(vec![(0.0, ring(6.0, 0.0)), (9.0, ring(6.0, 0.0)), (9.0, ring(3.0, 0.2)), (12.0, ring(3.0, 0.2))])), 9.0).1, [1.0]);
        closed(&along(vec![(0.0, l(6.0, 0.0)), (9.0, l(6.0, 0.0)), (9.0, l(6.0, 1.0)), (12.0, l(6.0, 1.0))]));
        // Down and up again: two steps, 1 ft apart.
        let (wide, thin) = (|| boxed([-5.0, 5.0], 5.0), || boxed([-4.0, 4.0], 4.0));
        let m = closed(&along(vec![(0.0, wide()), (10.0, wide()), (10.0, thin()), (11.0, thin()), (11.0, wide()), (20.0, wide())]));
        assert!((signed_volume(&m) - (1900.0 + 64.0)).abs() < 1e-6 && (shoulder(&m, 10.0).1, shoulder(&m, 11.0).1) == (vec![1.0], vec![-1.0]));
    }

    #[test]
    fn a_step_on_frames_that_lean() {
        let (s, c) = (0.3_f64, (1.0 - 0.09_f64).sqrt());
        // Up and across, leaning about the ship's x; the smaller one's origin is off in its plane.
        let frame = |d: f64, up: f64, profile: ProfileSpec| LoftFrame { frame: Frame { origin: [0.0, d - up * s, up * c], u: [0.0, -s, c], v: [1.0, 0.0, 0.0] }, profile };
        let (wide, thin) = (|| boxed([-5.0, 5.0], 5.0), || boxed([-2.0, 2.0], 2.0));
        let on = |l: Vec<LoftFrame>| SectionLoftSpec { common: LoftCommon::default(), form: LoftForm::Frames(l) };
        let m = closed(&on(vec![frame(0.0, 0.0, wide()), frame(20.0, 0.0, wide()), frame(20.0, 1.0, thin()), frame(30.0, 1.0, thin())]));
        // Its sections stand 20 c and 10 c apart, square to themselves.
        assert!((signed_volume(&m) - (2000.0 + 160.0) * c).abs() < 1e-6, "{}", signed_volume(&m));
        assert!(why(&on(vec![frame(0.0, 0.0, wide()), frame(20.0, 0.0, wide()), frame(20.0, 1.0, thin()), frame(15.0, 1.0, thin())])).contains("sections 2 and 3 cross"));
    }

    #[test]
    fn light_and_texture_are_as_the_options_say() {
        let with = |change: &dyn Fn(&mut LoftCommon)| {
            let mut spec = stepped_to(boxed([-2.0, 2.0], 2.0));
            change(&mut spec.common);
            closed(&spec)
        };
        let most = |m: &Mesh, k: usize| (0..m.corners_len() as u32).map(|c| m.uv.at(c)[k]).fold(0.0, f64::max);
        let own = with(&|_| {});
        assert!(most(&own, 0) >= 2.0 && most(&own, 0).fract() == 0.0);
        // One tile round, one each 5 ft: 30 ft and the shoulder's own way.
        let tiled = with(&|c| c.uv_tile_ft = Some(5.0));
        assert!(most(&tiled, 0) == 1.0 && most(&tiled, 1) > 6.0 && most(&tiled, 1) < 8.0, "{} {}", most(&tiled, 0), most(&tiled, 1));
        let bare = with(&|c| c.uv = Some(LoftCommonUv::None));
        assert_eq!([most(&bare, 0), most(&bare, 1)], [1.0, 1.0]);
        // Flat: each triangle by its own normal, as a loft of many corners shows.
        let ring = |r: f64| ProfileSpec::Vec2s((0..16).map(|i| f64::from(i) * std::f64::consts::PI / 8.0).map(|a| [r * a.cos(), r * a.sin()]).collect());
        let mut round = along(vec![(0.0, ring(6.0)), (9.0, ring(6.0)), (9.0, ring(3.0)), (12.0, ring(3.0))]);
        let by_itself = |m: &Mesh| m.shape.pos.view().tris().enumerate().all(|(t, p)| (0..3).all(|k| dot(m.nrm.view().at((t * 3 + k) as u32), &tri_normal(&p.map(|p| *p))) > 1.0 - 1e-9));
        assert!(!by_itself(&closed(&round)));
        round.common.shading = Some(Shading::Flat);
        assert!(by_itself(&closed(&round)));
        // Open at an end: no cap there, and the step all the same.
        let mut open = stepped_to(boxed([-2.0, 2.0], 2.0));
        open.common.caps = Some(LoftCaps::Start);
        let m = section_loft(&open).unwrap();
        assert!(shoulder(&m, 30.0).0 == 0.0 && (shoulder(&m, 0.0).0 - 100.0).abs() < 1e-9 && (shoulder(&m, 20.0).0 - 84.0).abs() < 1e-6);
    }

    #[test]
    fn a_step_that_cant_be_is_refused_with_why() {
        let (wide, thin) = (|| boxed([-5.0, 5.0], 5.0), || boxed([-2.0, 2.0], 2.0));
        // Wider here and lower there.
        assert!(why(&stepped_to(boxed([-5.0, 1.0], 7.0))).contains("one must lie within the other"));
        // Begun at the corner across.
        let ProfileSpec::Vec2s(mut turned) = thin() else { panic!("points") };
        turned.rotate_left(2);
        assert!(why(&stepped_to(ProfileSpec::Vec2s(turned))).contains("the shoulder of the step folds over itself near ("));
        assert!(why(&along(vec![(0.0, wide()), (0.0, thin()), (9.0, thin())])).contains("sections 0 and 1 are at one place, at an end of the loft"));
        assert!(why(&along(vec![(0.0, wide()), (9.0, wide()), (9.0, thin())])).contains("sections 1 and 2 are at one place, at an end of the loft"));
        assert!(why(&along(vec![(0.0, wide()), (9.0, wide()), (9.0, thin()), (9.0, wide()), (12.0, wide())])).contains("sections 1, 2 and 3 are at one place"));
        assert!(why(&along(vec![(0.0, wide()), (9.0, wide()), (9.0, thin()), (5.0, thin())])).contains("section 3 goes back"));
        assert!(why(&along(vec![(4.0, wide()), (4.0, thin())])).contains("at one place"));
    }
}
