// SPDX-License-Identifier: MIT
//! Unit 4A-2's bindings (see harness.rs): push and pull, inset, loop cuts, merging, dissolving, deleting, fins and shells.

use super::Bindings;
use super::common::{faces, maybe, mesh_value, named, option, point, vec, Res};
use super::format::{at, field, flag, int, map, opt, word};
use super::hull::*;
use super::u4a1::set_of;
use crate::build::hull::elements::MeshElements;
use crate::build::hull::loop_cut::{self, LoopCut, LoopCutOptions, QuadRingOpts, QuadRingResult, RingStep};
use crate::build::hull::merge::{self, MergeAt, MergeResult};
use crate::build::hull::push_pull::{self, PushPullOptions, PushPullResult};
use crate::build::hull::select::EdgeRef;
use crate::build::hull::shell::{self, ShellOptions};
use crate::build::hull::{delete, dissolve, extrude_edges, inset};
use crate::format::view::{num, object, or_null, text};
use crate::model::args::FromValue;
use crate::ops::Ops;
use crate::wire::Value;
use std::collections::HashMap;

fn pushed(r: &PushPullResult) -> Value {
    object([("faces", mesh_value(&r.faces)), ("walls", num(r.walls)), ("stretched", whole(&r.stretched)), ("moved", moves_value(&r.moved)), ("made", whole(&r.made))])
}
fn ringed(r: &inset::InsetResult) -> Value {
    object([("faces", mesh_value(&r.faces)), ("ringFaces", num(r.ring_faces))])
}
fn looped(r: &LoopCut) -> Value {
    object([("faces", mesh_value(&r.faces)), ("rings", num(r.rings)), ("quads", num(r.quads)), ("closed", Value::Bool(r.closed))])
}
fn walked(r: &QuadRingResult) -> Value {
    let step = |s: &RingStep| {
        let quad = object([("tris", whole(&s.quad.tris)), ("v", whole(&s.quad.v)), ("c", corners_value(&s.quad.c))]);
        object([("quad", quad), ("s", num(s.s)), ("t", num(s.t)), ("s2", num(s.s2)), ("t2", num(s.t2))])
    };
    object([("tris", whole(&r.tris)), ("closed", Value::Bool(r.closed)), ("steps", Value::List(r.steps.iter().map(step).collect()))])
}
fn joined(r: &MergeResult) -> Value {
    object([("faces", mesh_value(&r.faces)), ("merged", num(r.merged)), ("into", num(r.into)), ("removed", num(r.removed)), ("moves", moves_value(&r.moves))])
}
fn elements(a: &[Value], i: usize, what: &str) -> Res<MeshElements> {
    MeshElements::from_value(at(a, i), what)
}

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:push-pull.pushPullFaces" => |a| {
            let what = name(a, 3)?;
            let opts = PushPullOptions::from_value(at(a, 2), what.unwrap_or("can't push or pull the faces"))?;
            Ok(pushed(&push_pull::push_pull_faces(&faces(a, 0)?, &set_of(at(a, 1))?, &opts, what)?))
        },
        "h:inset.insetFaces" => |a| {
            let what = name(a, 3)?;
            let opts = inset::InsetOptions::from_value(at(a, 2), what.unwrap_or("can't inset"))?;
            Ok(ringed(&inset::inset_faces(&faces(a, 0)?, &set_of(at(a, 1))?, &opts, what)?))
        },
        "h:extrude-edges.EXTRUDE_FIN_NOTE" => |_| Ok(text(extrude_edges::EXTRUDE_FIN_NOTE)),
        "h:loop-cut.loopCutFaces" => |a| {
            let what = name(a, 3)?;
            let begins = what.unwrap_or("can't cut a loop");
            let opts = opt(at(a, 2), |v| LoopCutOptions::from_value(v, begins))?.unwrap_or_default();
            let r = loop_cut::loop_cut_faces(&faces(a, 0)?, &EdgeRef::from_value(at(a, 1), begins)?, &opts, what)?;
            Ok(object([("faces", mesh_value(&r.faces)), ("rings", num(r.rings))]))
        },
        "h:shell.shellFaces" => |a| {
            let what = what(a, 2)?;
            let r = shell::shell_faces(&faces(a, 0)?, &ShellOptions::from_value(at(a, 1), what)?, what, name(a, 3)?, maybe_number(a, 4)?)?;
            Ok(object([("faces", mesh_value(&r.faces)), ("rims", num(r.rims))]))
        },
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "h:push-pull.MAX_CREASE_STRETCH" => |_| Ok(num(push_pull::MAX_CREASE_STRETCH)),
        "h:push-pull.FT_TO_M" => |_| Ok(num(push_pull::FT_TO_M)),
        "h:push-pull.metres" => |a| Ok(text(push_pull::metres(number(a, 0)?, maybe_number(a, 1)?))),
        "h:push-pull.sameCornerData" => |a| Ok(Value::Bool(push_pull::same_corner_data(&corner_of(at(a, 0))?, &corner_of(at(a, 1))?))),
        "h:push-pull.facesToTris" => |a| Ok(set_value(&push_pull::faces_to_tris(&*hull(a, 0)?, &set_of(at(a, 1))?))),
        "h:push-pull.regionLoops" => |a| Ok(wholes(&push_pull::region_loops(&*hull(a, 0)?, &set_of(at(a, 1))?, what(a, 2)?)?)),
        "h:push-pull.offsetDirections" => |a| {
            let r = push_pull::offset_directions(&*hull(a, 0)?, &set_of(at(a, 1))?, number(a, 2)?, what(a, 3)?)?;
            Ok(Value::Map(r.iter().map(|(k, d)| (num(*k), vec(d))).collect()))
        },
        "h:push-pull.pushPullOptions" => |a| {
            let r = push_pull::push_pull_options(at(a, 0), what(a, 1)?)?;
            Ok(object([("distance", num(r.distance)), ("direction", or_null(r.direction, |d| vec(&d))), ("smooth", Value::Bool(r.smooth))]))
        },
        "h:push-pull.pushPullAs" => |a| {
            let what = what(a, 3)?;
            Ok(pushed(&push_pull::push_pull_as(&faces(a, 0)?, &set_of(at(a, 1))?, &PushPullOptions::from_value(at(a, 2), what)?, what, word(at(a, 4))?, maybe_number(a, 5)?)?))
        },
        "h:inset.insetOptions" => |a| {
            let r = inset::inset_options(at(a, 0), what(a, 1)?)?;
            Ok(object([("width", num(r.width)), ("each", Value::Bool(r.each))]))
        },
        "h:inset.insetAs" => |a| {
            let what = what(a, 3)?;
            Ok(ringed(&inset::inset_as(&faces(a, 0)?, &set_of(at(a, 1))?, &inset::InsetOptions::from_value(at(a, 2), what)?, what, word(at(a, 4))?, maybe_number(a, 5)?)?))
        },
        "h:extrude-edges.extrudeOffset" => |a| Ok(vec(&extrude_edges::extrude_offset(at(a, 0), what(a, 1)?)?)),
        "h:extrude-edges.checkExtrudeArgs" => |a| Ok(vec(&extrude_edges::check_extrude_args(at(a, 0), at(a, 1), what(a, 2)?)?)),
        "h:extrude-edges.extrudeEdgesAs" => |a| {
            let what = what(a, 3)?;
            let r = extrude_edges::extrude_edges_as(&faces(a, 0)?, &elements(a, 1, what)?, &point(at(a, 2))?, what, maybe_number(a, 4)?)?;
            Ok(object([("faces", mesh_value(&r.faces)), ("edges", num(r.edges)), ("added", num(r.added)), ("fins", num(r.fins))]))
        },
        "h:dissolve.dissolveFaces" => |a| {
            let what = what(a, 2)?;
            let r = dissolve::dissolve_faces(&faces(a, 0)?, &elements(a, 1, what)?, what)?;
            Ok(object([("faces", mesh_value(&r.faces)), ("removedPoints", num(r.removed_points)), ("regions", num(r.regions)), ("named", num(r.named)), ("form", text(r.form.name()))]))
        },
        "h:loop-cut.MAX_LOOP_CUTS" => |_| Ok(num(loop_cut::MAX_LOOP_CUTS)),
        "h:loop-cut.loopFractions" => |a| {
            let what = what(a, 1)?;
            let opts = opt(at(a, 0), |v| LoopCutOptions::from_value(v, what))?.unwrap_or_default();
            Ok(Value::List(loop_cut::loop_fractions(&opts, what)?.into_iter().map(num).collect()))
        },
        "h:loop-cut.checkLoopCutArgs" => |a| nothing(loop_cut::check_loop_cut_args(at(a, 0), at(a, 1), what(a, 2)?)),
        "h:loop-cut.quadRing" => |a| {
            let edge = pairs(&Value::List(vec![at(a, 1).clone()]))?[0];
            let quads: HashMap<u32, u32> = by_number(at(a, 2), int)?.into_entries().collect();
            // The edges' uses (argument 4) are left out, so each side makes its own.
            Ok(walked(&loop_cut::quad_ring(&*hull(a, 0)?, edge, &quads, name(a, 3)?, None, &QuadRingOpts { stop: option(a, 5, "stop", flag)? })?))
        },
        "h:loop-cut.loopCutAs" => |a| {
            let what = what(a, 3)?;
            let opts = opt(at(a, 2), |v| LoopCutOptions::from_value(v, what))?;
            Ok(looped(&loop_cut::loop_cut_as(&faces(a, 0)?, &EdgeRef::from_value(at(a, 1), what)?, opts.as_ref(), what, word(at(a, 4))?, maybe_number(a, 5)?)?))
        },
        "h:merge.MERGE_DISTANCE_MAX_FT" => |_| Ok(num(merge::MERGE_DISTANCE_MAX_FT)),
        "h:merge.mergeOptions" => |a| Ok(object([("at", text(merge::merge_options(at(a, 0), what(a, 1)?)?.at.name()))])),
        "h:merge.mergeDistanceOptions" => |a| {
            let r = merge::merge_distance_options(at(a, 0), what(a, 1)?)?;
            // The elements are given back as they came.
            let given = if r.elements.is_some() { field(map(at(a, 0))?, "elements").clone() } else { Value::Undef };
            Ok(object([("distanceFt", num(r.distance_ft)), ("elements", given)]))
        },
        "h:merge.mergePointsFaces" => |a| {
            let what = what(a, 3)?;
            Ok(joined(&merge::merge_points_faces(&faces(a, 0)?, &elements(a, 1, what)?, named(at(a, 2), MergeAt::from_name)?, what, word(at(a, 4))?)?))
        },
        "h:merge.mergeByDistanceFaces" => |a| {
            let what = what(a, 3)?;
            let of = maybe(a, 2, |v| MeshElements::from_value(v, what))?;
            Ok(or_null(merge::merge_by_distance_faces(&faces(a, 0)?, number(a, 1)?, of.as_ref(), what, word(at(a, 4))?)?, |r| joined(&r)))
        },
        "h:merge.noneCloserText" => |a| Ok(text(merge::none_closer_text(number(a, 0)?))),
        "h:merge.noneCloserShort" => |a| Ok(text(merge::none_closer_short(number(a, 0)?))),
        "h:delete.deleteFaces" => |a| {
            let what = what(a, 2)?;
            let r = delete::delete_faces(&faces(a, 0)?, &elements(a, 1, what)?, what, word(at(a, 3))?)?;
            Ok(object([("faces", mesh_value(&r.faces)), ("deleted", num(r.deleted))]))
        },
        "h:shell.shellOptions" => |a| {
            let r = shell::shell_options(at(a, 0), what(a, 1)?)?;
            Ok(object([("thickness", num(r.thickness)), ("side", text(r.side.name())), ("smooth", Value::Bool(r.smooth))]))
        },
    );
}
