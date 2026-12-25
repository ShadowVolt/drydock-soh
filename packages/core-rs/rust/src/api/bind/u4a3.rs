// SPDX-License-Identifier: MIT
//! Unit 4A-3's bindings (see harness.rs): arcs, outlines, lofts, plates, arrays and bridges.

use super::Bindings;
use super::common::{each_of, faces, maybe, mesh_value, named, option, point, vec, vec2, vecs, Res};
use super::format::{at, each, field, float, floats, map, mesh, opt, word, wrong};
use super::hull::*;
use crate::build::hull::array::{self, RadialArrayOpts, TurnAxis};
use crate::build::hull::bridge::{self, BridgeEndFaces, BridgeOptions, Bridged};
use crate::build::hull::kernel::to_mesh;
use crate::build::hull::loft::{self, SectionLoftSpec};
use crate::build::hull::plate_patch::{self, PlateSpec};
use crate::build::hull::plates;
use crate::build::hull::profiles::{self, read_profile, Chamfer, MirrorProfileAxis, SplineKind, SplineProfileOpts};
use crate::build::hull::select::EdgeRef;
use crate::build::hull::live_plane;
use crate::companion::Axis;
use crate::format::view::{num, object, or_null, or_undef, text};
use crate::given::{AxisOrDirection, OneOrFour};
use crate::model::args::FromValue;
use crate::ops::Ops;
use crate::vec3::Vec2;
use crate::wire::Value;

fn axis_of(v: &Value) -> Res<Axis> {
    Ok(match word(v)? {
        "x" => Axis::X,
        "y" => Axis::Y,
        "z" => Axis::Z,
        _ => return wrong("an axis"),
    })
}
fn side(positive: bool) -> Value {
    text(if positive { "positive" } else { "negative" })
}
fn profile(a: &[Value], i: usize) -> Res<Vec<Vec2>> {
    each(at(a, i), vec2_of)
}
fn outline(l: &[Vec2]) -> Value {
    each_of(l, vec2)
}
fn arc(a: &[Value], f: fn(&[[f64; 3]; 4], f64, Option<&str>) -> Res<Vec<[f64; 3]>>) -> Res<Value> {
    let ends = [point(at(a, 0))?, point(at(a, 1))?, point(at(a, 2))?, point(at(a, 3))?];
    Ok(vecs(&f(&ends, number(a, 4)?, name(a, 5)?)?))
}
fn turn_axis(v: &Value) -> Res<TurnAxis> {
    let m = map(v)?;
    let dir = match field(m, "dir") {
        Value::Str(_) => AxisOrDirection::Axis(axis_of(field(m, "dir"))?),
        v => AxisOrDirection::Direction(point(v)?),
    };
    Ok(TurnAxis { dir, through: opt(field(m, "through"), point)? })
}
fn end_of(v: &Value, what: &str) -> Res<BridgeEndFaces> {
    let m = map(v)?;
    Ok(match field(m, "region") {
        Value::Undef => BridgeEndFaces::Opening { opening: EdgeRef::from_value(field(m, "opening"), what)? },
        l => BridgeEndFaces::Region { region: u32s(l)? },
    })
}
fn bridged(r: &Bridged) -> Value {
    let zipped = or_undef(r.zipped.as_ref(), |z| object([("at", vec(&z.at)), ("points", num(z.points)), ("ring", num(z.ring))]));
    object([("faces", mesh_value(&r.faces)), ("tubeFaces", num(r.tube_faces)), ("zipped", zipped)])
}

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:live-plane.livePlaneFor" => |a| {
            let r = live_plane::live_plane_for(&faces(a, 0)?, &axis_of(at(a, 1))?);
            Ok(object([("axis", text(axis_name(r.axis))), ("at", num(r.at)), ("keep", side(r.keep))]))
        },
        "h:profiles.roundedRectProfile" => |a| {
            let radius = if let Value::Num(r) = at(a, 2) { OneOrFour::One(*r) } else { OneOrFour::Four(floats(at(a, 2))?) };
            Ok(outline(&profiles::rounded_rect_profile(number(a, 0)?, number(a, 1)?, &radius, maybe_number(a, 3)?)?))
        },
        "h:profiles.ellipseProfile" => |a| Ok(outline(&profiles::ellipse_profile(number(a, 0)?, number(a, 1)?, maybe_number(a, 2)?)?)),
        "h:profiles.chamferedProfile" => |a| {
            let by = if let Value::Num(x) = at(a, 1) { Chamfer::One(*x) } else { Chamfer::Each(each(at(a, 1), float)?) };
            Ok(outline(&profiles::chamfered_profile(&profile(a, 0)?, &by)?))
        },
        "h:profiles.splineProfile" => |a| {
            let points = option(a, 1, "points", float)?.map_or_else(|| wrong("a count of points"), Ok)?;
            let kind = option(a, 1, "kind", |k| named(k, SplineKind::from_name))?;
            Ok(outline(&profiles::spline_profile(&profile(a, 0)?, &SplineProfileOpts { points, kind })?))
        },
        "h:profiles.mirrorProfile" => |a| Ok(outline(&profiles::mirror_profile(&profile(a, 0)?, maybe(a, 1, |v| named(v, MirrorProfileAxis::from_name))?)?)),
        "h:profiles.resampleProfile" => |a| Ok(outline(&profiles::resample_profile(&profile(a, 0)?, number(a, 1)?)?)),
        "h:profiles.blendProfiles" => |a| Ok(outline(&profiles::blend_profiles(&profile(a, 0)?, &profile(a, 1)?, number(a, 2)?)?)),
        "h:profiles.offsetProfile" => |a| Ok(outline(&profiles::offset_profile(&profile(a, 0)?, number(a, 1)?)?)),
        "h:profiles.profileBends" => |a| {
            let r = profiles::profile_bends(&profile(a, 0)?, maybe_number(a, 1)?)?;
            Ok(each_of(&r, |b| object([("corner", num(b.corner)), ("bendDeg", num(b.bend_deg)), ("hard", Value::Bool(b.hard))])))
        },
        "h:profiles.profileOf" => |a| {
            let what = what(a, 1)?;
            Ok(outline(&profiles::profile_of(&read_profile(Some(at(a, 0)), what)?, what)?))
        },
        "h:loft.sectionLoft" => |a| Ok(mesh_value(&loft::section_loft(&SectionLoftSpec::from_value(at(a, 0), "sectionLoft")?)?)),
        "h:plates.plateFaces" => |a| {
            let what = what(a, 2)?;
            // The original asks whether the host is closed before it reads the plate.
            let host = faces(a, 0)?;
            plate_patch::check_host_closed(&to_mesh(&host), what)?;
            Ok(mesh_value(&plates::plate_faces(&host, &PlateSpec::from_value(at(a, 1), what)?, what)?))
        },
        "h:array.radialArray" => |a| {
            let opts = RadialArrayOpts { sweep_deg: option(a, 3, "sweepDeg", float)? };
            Ok(mesh_value(&array::radial_array(&faces(a, 0)?, number(a, 1)?, &turn_axis(at(a, 2))?, &opts)?))
        },
        "h:bridge.bridgeFaces" => |a| {
            let what = name(a, 5)?;
            let begins = what.unwrap_or("can't bridge");
            let names = maybe(a, 6, |v| each(v, |s| word(s).map(str::to_owned))?.try_into().or_else(|_| wrong("two names")))?;
            let r = bridge::bridge_faces(
                &faces(a, 0)?,
                &end_of(at(a, 1), begins)?,
                maybe(a, 2, mesh)?.as_ref(),
                &end_of(at(a, 3), begins)?,
                &BridgeOptions::from_value(at(a, 4), begins)?,
                what,
                names.as_ref(),
                maybe_number(a, 7)?,
            )?;
            Ok(bridged(&r))
        },
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "h:arc.arcSection" => |a| arc(a, |[p, d, q, e], n, what| crate::build::hull::arc::arc_section(p, d, q, e, n, what)),
        "h:arc.arcTangents" => |a| arc(a, |[p, d, q, e], n, what| crate::build::hull::arc::arc_tangents(p, d, q, e, n, what)),
        "h:live-plane.keptSide" => |a| Ok(side(live_plane::kept_side(&faces(a, 0)?, axis_of(at(a, 1))?, number(a, 2)?))),
        "h:live-plane.planeAt" => |a| Ok(num(live_plane::plane_at(&faces(a, 0)?, axis_of(at(a, 1))?))),
        "h:profiles.matchCounts" => |a| Ok(each_of(&profiles::match_counts(&each(at(a, 0), |p| each(p, vec2_of))?)?, |p| outline(p))),
        "h:plate-patch.MATCH_FT" => |_| Ok(num(plate_patch::MATCH_FT)),
        "h:plate-patch.plateSizes" => |a| {
            let what = what(a, 1)?;
            let r = plate_patch::plate_sizes(&PlateSpec::from_value(at(a, 0), what)?, what)?;
            Ok(object([
                ("kind", text(r.kind.name())),
                ("lift", num(r.lift)),
                ("sink", num(r.sink)),
                ("inset", num(r.inset)),
                ("chamfer", num(r.chamfer)),
                ("chamferDeg", num(r.chamfer_deg)),
            ]))
        },
        "h:plate-patch.checkHostClosed" => |a| nothing(plate_patch::check_host_closed(&*hull(a, 0)?, what(a, 1)?)),
        "h:plates.MAX_PLATES" => |_| Ok(num(plates::MAX_PLATES)),
        "h:plates.shellFault" => |a| nothing(plates::shell_fault(&faces(a, 0)?, what(a, 1)?)),
        "h:plates.plateNotes" => |a| Ok(texts(&plates::plate_notes(number(a, 0)?, number(a, 1)?))),
        // The original clears the list it is given; here that is the one given back.
        "h:array.clearNegativeZero" => |a| {
            a[0] = mesh_value(&array::clear_negative_zero(&faces(a, 0)?));
            Ok(a[0].clone())
        },
        "h:array.checkBudget" => |a| nothing(array::check_budget(number(a, 0)?, number(a, 1)?, what(a, 2)?)),
        "h:array.meetingCopies" => |a| {
            let r = array::meeting_copies(&each(at(a, 0), mesh)?, maybe_number(a, 1)?);
            Ok(or_null(r, |r| object([("a", num(r.a as f64)), ("b", num(r.b as f64)), ("at", vec(&r.at)), ("touch", Value::Bool(r.touch))])))
        },
        // The inputs give no face attributes that would be taken: the patch is always null.
        "h:bridge.bridgeOptions" => |a| {
            let r = bridge::bridge_options(at(a, 0), what(a, 1)?)?;
            let patch = if r.patch.is_some() { return wrong("options without face attributes") } else { Value::Null };
            Ok(object([("segments", or_null(r.segments, num)), ("smooth", Value::Bool(r.smooth)), ("strength", num(r.strength)), ("twist", num(r.twist)), ("patch", patch)]))
        },
    );
}
