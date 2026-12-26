// SPDX-License-Identifier: MIT
//! Unit 4B-1's bindings (see harness.rs): walks over a surface, loops cut into it, UVs put right, and fillets.

use super::Bindings;
use super::common::{each_of, faces, maybe, mesh, mesh_value, named, vec, vecs};
use super::format::{at, each, field, float, int, map, opt, raw};
use super::hull::*;
use crate::build::hull::correct_uv::correct_uvs;
use crate::build::hull::fillet::{fillet_faces, fillet_floor, fit_normals, zip_loop};
use crate::build::hull::fillet_trim::{self as trim, corner_key, fillet_trim, fillet_trim_only, read_fillet_options, Join, Placement, Station, Trimmed};
use crate::build::hull::surface_walk::{imprint_loops, normal_at, point_at, walk, WalkResult, ROUTE_FT};
use crate::format::view::{num, object, or_null, text};
use crate::given::Which;
use crate::ops::Ops;
use crate::wire::Value;

fn station(s: &Station) -> Value {
    object([("a", num(s.a)), ("b", num(s.b)), ("dirA", vec(&s.dir_a)), ("dirB", vec(&s.dir_b)), ("turn", num(s.turn))])
}
fn join(j: &Join) -> Value {
    let corners = each_of(&j.corners, |c| object([("at", vec(&c.at)), ("centres", vecs(&c.centers)), ("index", num(c.index)), ("fanned", Value::Bool(c.fanned))]));
    object([("stations", each_of(&j.stations, station)), ("loopA", whole(&j.loop_a)), ("loopB", whole(&j.loop_b)), ("corners", corners)])
}
fn trimmed(t: &Trimmed) -> Value {
    let origin = each_of(&t.origin, |w| text(if *w == Which::A { "a" } else { "b" }));
    object([("mesh", hull_value(&t.mesh)), ("origin", origin), ("placement", text(t.placement.name())), ("joins", each_of(&t.joins, join))])
}

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:fillet.filletFaces" => |a| {
            let what = what(a, 3)?;
            let r = fillet_faces(&faces(a, 0)?, &faces(a, 1)?, &read_fillet_options(at(a, 2), what)?, what)?;
            let joins = each_of(&r.joins, |j| {
                let square = each_of(&j.square_corners, |c| object([("at", vec(&c.at)), ("percentOff", num(c.percent_off))]));
                object([("placement", text(j.placement.name())), ("squareCorners", square)])
            });
            Ok(object([("faces", mesh_value(&r.faces)), ("seams", num(r.seams)), ("joins", joins), ("note", or_null(r.note, text))]))
        },
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "h:surface-walk.ROUTE_FT" => |_| Ok(num(ROUTE_FT)),
        "h:surface-walk.pointAt" => |a| Ok(vec(&point_at(&*hull(a, 0)?, &surface_point_of(at(a, 1))?)?)),
        "h:surface-walk.normalAt" => |a| Ok(vec(&normal_at(&*hull(a, 0)?, &surface_point_of(at(a, 1))?)?)),
        "h:surface-walk.walk" => |a| Ok(match walk(&*hull(a, 0)?, &surface_point_of(at(a, 1))?, &super::vec3(a, 2)?, number(a, 3)?)? {
            WalkResult::WalkEnd { at, dir, crossed } => object([("at", surface_point_value(&at)), ("dir", vec(&dir)), ("crossed", num(crossed))]),
            WalkResult::WalkStop { stopped, where_ } => object([("stopped", text(stopped.name())), ("where", vec(&where_))]),
        }),
        "h:surface-walk.imprintLoops" => |a| {
            let r = imprint_loops(&*hull(a, 0)?, &loops_of(at(a, 1))?, what(a, 2)?, None)?;
            Ok(object([("mesh", hull_value(&r.mesh)), ("loops", wholes(&r.loops)), ("points", wholes(&r.points)), ("from", whole(&r.from))]))
        },

        "h:correct-uv.correctUVs" => |a| {
            let r = correct_uvs(&faces(a, 0)?, &faces(a, 1)?, &moves_of(at(a, 2))?)?;
            Ok(object([("faces", mesh_value(&r.faces)), ("offSurface", num(r.off_surface)), ("creased", num(r.creased))]))
        },

        "h:fillet-trim.FILLET_PAINTS" => |_| Ok(each_of(trim::FILLET_PAINTS, |s| text(*s))),
        "h:fillet-trim.SHUT_DEG" => |_| Ok(num(trim::SHUT_DEG)),
        "h:fillet-trim.TIP_MOVE_FT" => |_| Ok(num(trim::TIP_MOVE_FT)),
        "h:fillet-trim.TIP_MOVE_SHARE" => |_| Ok(num(trim::TIP_MOVE_SHARE)),
        "h:fillet-trim.cornerKey" => |a| Ok(text(corner_key(int(at(a, 0))?, int(at(a, 1))?))),
        "h:fillet-trim.filletTrim" => |a| {
            let what = what(a, 3)?;
            let try_radii = maybe(a, 5, super::format::flag)?;
            Ok(trimmed(&fillet_trim(&faces(a, 0)?, &faces(a, 1)?, &read_fillet_options(at(a, 2), what)?, what, maybe(a, 4, |v| named(v, Placement::from_name))?, try_radii)?))
        },
        "h:fillet-trim.filletTrimOnly" => |a| {
            let what = what(a, 3)?;
            Ok(trimmed(&fillet_trim_only(&faces(a, 0)?, &faces(a, 1)?, &read_fillet_options(at(a, 2), what)?, what, named(at(a, 4), Placement::from_name)?)?))
        },

        "h:fillet.zipLoop" => |a| {
            let r = zip_loop(&each(at(a, 0), corner_of)?, &each(at(a, 1), corner_of)?, raw(at(a, 2))?, what(a, 3)?, maybe(a, 4, pairs)?.as_deref())?;
            Ok(each_of(&r, poly_value))
        },
        "h:fillet.filletFloor" => |a| {
            let what = what(a, 3)?;
            // It checks no option itself: with a radius of 0 there is no strip.
            let o = map(at(a, 2))?;
            let opts = trim::FilletOptions { radius: trim::FilletRadius::Fixed(float(field(o, "radius"))?), segments: opt(field(o, "segments"), float)?, paint: None };
            let r = fillet_floor(&faces(a, 0)?, &faces(a, 1)?, &opts, what)?;
            Ok(object([("union", num(r.union)), ("strip", num(r.strip))]))
        },
        "h:fillet.fitNormals" => |a| {
            let (shell, strips) = fit_normals(&faces(a, 0)?, &each(at(a, 1), mesh)?)?;
            Ok(object([("shell", mesh_value(&shell)), ("strips", each_of(&strips, mesh_value))]))
        },
    );
}
