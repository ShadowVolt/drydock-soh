// SPDX-License-Identifier: MIT
//! Unit 5C's bindings (see harness.rs): mesh files in and out.

use super::Bindings;
use super::common::{design, faces, maybe, named, option};
use crate::api::plain_companion::{arg, items, obj, Js};
use super::format::{at, field, flag, raw, word, Res};
use super::u1c1::out;
use crate::checks::triangle_budget::finalize_refuses_from;
use crate::export::mesh::{export_mesh, exported_faces, ExportOptions, ExportOptionsFormat, ExportOptionsUpAxis};
use crate::api::plain_out::for_callers;
use crate::format::view::{bytes, num, object, or_null, or_undef, text};
use crate::import::gltf::{parse_glb, parse_gltf, MAX_NODE_DEPTH};
use crate::import::index::{self as im, ImportOptions, ImportOptionsOrient};
use crate::import::obj::parse_obj;
use crate::import::raw::{self, MeshWants, RawMesh};
use crate::import::stl::parse_stl;
use crate::model::args::FromValue;
use crate::ops::Ops;
use crate::wire::{SohError, Value};
use std::sync::Arc;

/// Numbers in a row, as the TypeScript core keeps a file's triangles.
fn flat<const N: usize>(l: &[[[f64; N]; 3]]) -> Value {
    Value::List(l.iter().flatten().flatten().map(|x| Value::Num(*x)).collect())
}
fn mesh(m: RawMesh) -> Res<Value> {
    // A file with no UVs has zeros there.
    let uv = m.uv.as_deref().map_or_else(|| Value::List(vec![Value::Num(0.0); m.pos.len() * 6]), flat);
    Ok(object([
        ("pos", flat(&m.pos)),
        ("uv", uv),
        ("count", num(m.pos.len() as f64)),
        ("material", Value::List(m.material.iter().map(|x| num(*x)).collect())),
        ("materials", m.materials.js()),
        ("normal", or_null(m.normal.as_deref(), flat)),
        ("colour", or_null(m.color.as_deref(), flat)),
    ]))
}
fn wants(a: &[Value]) -> Res<MeshWants> {
    Ok(MeshWants { normals: option(a, 2, "normals", flag)?.unwrap_or(false), colors: option(a, 2, "colours", flag)?.unwrap_or(false), flat: None })
}
/// orient's triangles as a mesh, a face each.
fn triangles(v: &Value) -> Res<Value> {
    let face = |t: &Value| object([("type", num(1)), ("attr", Value::Bytes(Arc::from([0u8]))), ("tris", Value::List(vec![t.clone()])), ("edges", Value::List(vec![]))]);
    Ok(Value::List(items(v)?.iter().map(face).collect()))
}

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:index.MAX_FILE_BYTES" => |_| out(im::MAX_FILE_BYTES),
        "h:index.previewImport" => |a| {
            let r = im::preview_import(&design(a, 0)?, raw(at(a, 1))?, &ImportOptions::from_value(at(a, 2), "opts")?)?;
            let mut report = vec![
                ("triangles", num(r.triangles)), ("dropped", num(r.dropped)), ("flippedToCw", num(r.flipped_to_cw)), ("parts", num(r.parts)), ("bytesEstimate", num(r.bytes_estimate)),
                ("budgetLeftAfter", num(r.budget_left_after)), ("materialsUsed", r.materials_used.js()), ("glowClampedCorners", num(r.glow_clamped_corners)),
                ("fileNormalsFlipped", num(r.file_normals_flipped)),
                // Set after the rest, as the original adds it to the report.
                ("warning", or_undef(r.warning, text)),
            ];
            // What the TypeScript core has nothing of.
            if for_callers() {
                report.extend([("faces", num(r.faces)), ("bent", num(r.bent))]);
            }
            Ok(object(report))
        },
        "h:mesh.exportFaces" => |a| {
            let ids = maybe(a, 1, Vec::of)?;
            let f = exported_faces(&design(a, 0)?, ids.as_deref())?;
            Ok(object([("faces", num(f.faces)), ("cut", num(f.cut)), ("pieces", num(f.pieces)), ("holes", num(f.holes)), ("trianglesOnly", num(f.triangles_only))]))
        },
        "h:mesh.exportMesh" => |a| {
            let m = obj(at(a, 2))?;
            let o = ExportOptions {
                format: named(field(m, "format"), ExportOptionsFormat::from_name)?,
                units_to_feet: f64::of(field(m, "unitsToFeet"))?,
                up_axis: named(field(m, "upAxis"), ExportOptionsUpAxis::from_name)?,
            };
            let ids = maybe(a, 1, Vec::of)?;
            Ok(bytes(&export_mesh(&design(a, 0)?, ids.as_deref(), &o)?))
        },
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "h:index.MAX_PARTS" => |_| out(im::MAX_PARTS),
        "h:index.orient" => |a| {
            let m = faces(&[triangles(at(a, 0))?], 0)?;
            out(im::orient(&m, &arg::<Vec<[u32; 3]>>(a, 1)?, named(at(a, 3), ImportOptionsOrient::from_name)?)?)
        },
        "h:index.OVER_LIMIT_BYTES" => |_| out(finalize_refuses_from()),
        "h:gltf.MAX_NODE_DEPTH" => |_| out(MAX_NODE_DEPTH),
        "h:gltf.parseGltf" => |a| mesh(parse_gltf(raw(at(a, 0))?, None, wants(a)?)?),
        "h:gltf.parseGlb" => |a| mesh(parse_glb(raw(at(a, 0))?, None, wants(a)?)?),
        "h:obj.parseObj" => |a| mesh(parse_obj(raw(at(a, 0))?, None, wants(a)?)?),
        "h:stl.parseStl" => |a| mesh(parse_stl(raw(at(a, 0))?, None)?),
        "h:raw.MAX_TRIANGLES" => |_| out(raw::MAX_TRIANGLES),
        "h:raw.isBlank" => |a| out(raw::is_blank(char::from_u32(arg(a, 0)?).ok_or_else(|| SohError::arg("not a character"))?)),
        "h:raw.parseNumber" => |a| {
            let place = word(at(a, 2))?.to_owned();
            out(raw::parse_number(word(at(a, 0))?, word(at(a, 1))?, &|| place.clone(), word(at(a, 3))?)?)
        },
    );
}
