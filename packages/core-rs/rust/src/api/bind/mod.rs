// SPDX-License-Identifier: MIT
//! The bindings: a function of the core by its TypeScript name (`h:mat4.applyPoint`), from a list of plain arguments to its
//! plain result. A row is all there is between the api's table (api/ops/call.rs) and the port, and it is the row the
//! harness compares with the original, so what that proves holds for the api's callers.
//!
//! - `a_ops!` has the rows the api goes on to. They are in every module, in a table of their own (`bindings`), not among the
//!   ops. The harness module has them as ops too.
//! - `h_ops!` has the rest, which only the harness calls. They are built with the `harness` feature alone.
//!   A row that the api comes to need moves from the second to the first.
//! - A design or a companion among the arguments is a handle or whole. One in a result goes through `plain_out::design_value`
//!   or `Plain::out`, which give a handle to the main module's callers and the whole of it to the harness.
//!
//! The files are the port's units, as in the comparison with an older core.
// What only the harness's rows use is left out of the main module by the compiler, which would name each piece of it here.
#![cfg_attr(not(feature = "harness"), allow(dead_code, unused_imports))]

use crate::api::plain_in::Res;
#[cfg(feature = "harness")]
use crate::format::units;
use crate::js::json::Map;
use crate::model::mat4::{self, Mat4, Vec3};
#[cfg(feature = "harness")]
use crate::ops::{OpFn, Ops};
use crate::wire::{SohError, Value};
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// A binding: its arguments in, which it may write to, its result or refusal out.
pub type Body = fn(&mut [Value]) -> Res<Value>;

#[derive(Default)]
pub struct Bindings {
    map: BTreeMap<&'static str, Body>,
    #[cfg(feature = "harness")]
    ops: Vec<(&'static str, OpFn)>,
}

impl Bindings {
    /// Adds a binding. A name added twice panics, as an op does.
    fn add(&mut self, name: &'static str, body: Body) {
        if self.map.insert(name, body).is_some() {
            panic!("the binding {name} is registered twice");
        }
    }
}

/// The api's bindings, made on first use.
pub fn bindings() -> &'static Bindings {
    static TABLE: OnceLock<Bindings> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut b = Bindings::default();
        register(&mut b);
        b
    })
}

/// A function of the core by its binding.
pub fn core(name: &str, mut args: Vec<Value>) -> Res<Value> {
    let body = bindings().map.get(name).ok_or_else(|| SohError::arg(format!("no binding is named {name}")))?;
    #[allow(unused_mut)]
    let mut out = body(&mut args)?;
    #[cfg(feature = "harness")]
    one_nan(&mut out);
    Ok(out)
}

macro_rules! a_ops {
    ($b:expr, $($name:literal => $body:expr),* $(,)?) => {
        $({
            $b.add($name, $body);
            #[cfg(feature = "harness")]
            {
                fn op(v: $crate::wire::Value) -> Result<$crate::wire::Value, $crate::wire::SohError> {
                    $crate::api::bind::batch($name, v, $crate::api::bind::bindings().map[$name])
                }
                $b.ops.push(($name, op));
            }
        })*
    };
}
#[cfg(feature = "harness")]
macro_rules! h_ops {
    ($ops:expr, $($name:literal => $body:expr),* $(,)?) => {
        $({
            fn op(v: $crate::wire::Value) -> Result<$crate::wire::Value, $crate::wire::SohError> {
                $crate::api::bind::batch($name, v, $body)
            }
            $ops.add($name, op);
        })*
    };
}
#[cfg(feature = "harness")]
pub(crate) use h_ops;

/// Arguments and results the layers from geometry up share.
pub mod common;
/// The format layer's bindings.
pub mod format;
/// The hull tools' meshes, points on them and polygons.
pub mod hull;
/// The model layer's bindings.
pub mod model;
/// Pictures, colors and fonts.
pub mod pictures;
/// The texture list and whole companions, and texture edits.
pub mod surface;

mod u1b2;
mod u1c1;
mod u1c2;
mod u2a1;
mod u2a2;
mod u2a3;
mod u3a1;
mod u3a2;
mod u3a3;
mod u3a4;
mod u4a1;
mod u4a2;
mod u4a3;
mod u4b1;
mod u4b2;
mod u4b3;
mod u4b4;
mod u4c1;
mod u4c2;
mod u4c3;
mod u4c4;
mod u4c5;
pub mod u4c6;
mod u4d;
mod u5a1;
pub mod u5a2;
pub mod u5a3;
mod u5a4;
pub mod u5a5;
pub mod u5a6;
pub mod u5a7;
pub mod u5b1;
pub mod u5b2;
mod u5c1;

fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:mat4.identity" => |_| Ok(list(&mat4::identity())),
        "h:mat4.translation" => |a| Ok(list(&mat4::translation(&vec3(a, 0)?))),
        "h:mat4.scaling" => |a| Ok(list(&mat4::scaling(&vec3(a, 0)?))),
        "h:mat4.rotation" => |a| Ok(list(&mat4::rotation(&vec3(a, 0)?, num(a, 1)?)?)),
        "h:mat4.multiply" => |a| Ok(list(&mat4::multiply(&mat(a, 0)?, &mat(a, 1)?))),
        "h:mat4.applyPoint" => |a| Ok(list(&mat4::apply_point(&mat(a, 0)?, &vec3(a, 1)?))),
    );
    format::register(b);
    model::register(b);
    u1b2::register(b);
    u2a1::register(b);
    u2a2::register(b);
    u2a3::register(b);
    u1c1::register(b);
    u1c2::register(b);
    u3a1::register(b);
    u3a2::register(b);
    u3a3::register(b);
    u3a4::register(b);
    u4c1::register(b);
    u4a1::register(b);
    u4a2::register(b);
    u4a3::register(b);
    u4b1::register(b);
    u4b2::register(b);
    u4b3::register(b);
    u4c2::register(b);
    u4c3::register(b);
    u4c4::register(b);
    u4c5::register(b);
    u4c6::register(b);
    u4d::register(b);
    u5a1::register(b);
    u5a2::register(b);
    u5a4::register(b);
    u5a5::register(b);
    u5a6::register(b);
    u5a7::register(b);
    u5b1::register(b);
    u5b2::register(b);
    u5c1::register(b);
}

/// Every binding as an op of the harness: the api's, then the rest.
#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    for (name, op) in &bindings().ops {
        ops.add(name, *op);
    }
    h_ops!(ops,
        "h:mat4.cosSin" => |a| Ok(list(&mat4::cos_sin(num(a, 0)?))),
        "h:mat4.determinant3" => |a| Ok(Value::Num(mat4::determinant3(&mat(a, 0)?))),
        "h:mat4.invertAffine" => |a| Ok(list(&mat4::invert_affine(&mat(a, 0)?)?)),
        "h:mat4.applyDirection" => |a| Ok(list(&mat4::apply_direction(&mat(a, 0)?, &vec3(a, 1)?)?)),
        "h:mat4.applyVector" => |a| Ok(list(&mat4::apply_vector(&mat(a, 0)?, &vec3(a, 1)?))),
        "h:units.FEET_PER_METER" => |_| Ok(Value::Num(units::FEET_PER_METER)),
        "h:units.HULL_SIZE_LIMIT_FT" => |_| Ok(Value::Num(units::HULL_SIZE_LIMIT_FT)),
    );
    format::register_harness(ops);
    model::register_harness(ops);
    surface::register_harness(ops);
    u1b2::register_harness(ops);
    u2a1::register_harness(ops);
    u2a2::register_harness(ops);
    u2a3::register_harness(ops);
    u1c1::register_harness(ops);
    u1c2::register_harness(ops);
    u3a1::register_harness(ops);
    u3a2::register_harness(ops);
    u3a3::register_harness(ops);
    u3a4::register_harness(ops);
    u4c1::register_harness(ops);
    u4a1::register_harness(ops);
    u4a2::register_harness(ops);
    u4a3::register_harness(ops);
    u4b1::register_harness(ops);
    u4b2::register_harness(ops);
    u4b3::register_harness(ops);
    u4b4::register_harness(ops);
    u4c2::register_harness(ops);
    u4c3::register_harness(ops);
    u4c4::register_harness(ops);
    u4c5::register_harness(ops);
    u4c6::register_harness(ops);
    u4d::register_harness(ops);
    u5a1::register_harness(ops);
    u5a2::register_harness(ops);
    u5a3::register_harness(ops);
    u5a4::register_harness(ops);
    u5a5::register_harness(ops);
    u5a6::register_harness(ops);
    u5a7::register_harness(ops);
    u5b1::register_harness(ops);
    u5b2::register_harness(ops);
    u5c1::register_harness(ops);
}

#[cfg(feature = "harness")]
/// The arguments a function writes, from `{ writes }`: none when it is not there.
fn marks(op: &str, writes: Option<&Value>) -> Result<Vec<usize>, SohError> {
    let bad = || SohError::arg(format!("{op} takes writes as a list of argument numbers"));
    match writes {
        None => Ok(Vec::new()),
        Some(Value::List(l)) => l.iter().map(|v| if let Value::Num(x) = v { Ok(*x as usize) } else { Err(bad()) }).collect(),
        Some(_) => Err(bad()),
    }
}

#[cfg(feature = "harness")]
/// The numbers of a result, in lists of any depth, with every NaN the one NaN: JavaScript can't tell two apart, and the
/// harness first compares results by their bytes. One inside an object is left (its seed is then compared by value).
fn one_nan(v: &mut Value) {
    match v {
        Value::Num(x) if x.is_nan() => *x = f64::NAN,
        Value::List(l) => l.iter_mut().for_each(one_nan),
        _ => {}
    }
}

#[cfg(feature = "harness")]
/// Runs `body` on each input of `{ inputs, writes? }`: `{ ok }` or `{ refusal }` for each, with `wrote` when the function
/// is marked as one that writes its arguments (see harness.rs); a fault ends the call.
pub fn batch(op: &str, args: Value, body: fn(&mut [Value]) -> Result<Value, SohError>) -> Result<Value, SohError> {
    let Value::Obj(mut m) = args else { return Err(SohError::arg(format!("{op} takes {{ inputs }}"))) };
    let writes = marks(op, m.get("writes"))?;
    // Taken out of the map, so each body has its arguments as its own with no copy.
    let Some(Value::List(inputs)) = m.insert("inputs".to_owned(), Value::Null) else { return Err(SohError::arg(format!("{op} takes inputs as a list of argument lists"))) };
    let mut out = Vec::with_capacity(inputs.len());
    for (n, input) in inputs.into_iter().enumerate() {
        let Value::List(mut a) = input else { return Err(SohError::arg(format!("{op}: inputs[{n}] is not a list"))) };
        let mut r = Map::new();
        match body(&mut a) {
            Ok(mut v) => {
                one_nan(&mut v);
                r.insert("ok".to_owned(), v);
            }
            Err(e) if e.kind == "SohError" => {
                let mut refusal = Map::new();
                refusal.insert("message".to_owned(), Value::Str(e.message));
                if let Some(s) = e.suggest {
                    refusal.insert("suggest".to_owned(), s);
                }
                r.insert("refusal".to_owned(), Value::Obj(refusal));
            }
            Err(e) => return Err(SohError { message: format!("{op}: inputs[{n}]: {}", e.message), ..e }),
        }
        if !writes.is_empty() {
            // An argument that is not there was not written: undefined, as JavaScript has it.
            r.insert("wrote".to_owned(), Value::List(writes.iter().map(|&i| a.get(i).cloned().unwrap_or(Value::Undef)).collect()));
        }
        out.push(Value::Obj(r));
    }
    Ok(Value::List(out))
}

fn nums<const N: usize>(a: &[Value], i: usize) -> Result<[f64; N], SohError> {
    let mut out = [0.0; N];
    match a.get(i) {
        Some(Value::List(l)) if l.len() == N => {
            for (o, v) in out.iter_mut().zip(l) {
                let Value::Num(x) = v else { return Err(SohError::arg(format!("argument {i} holds a value that is not a number"))) };
                *o = *x;
            }
        }
        Some(Value::F64s(l)) if l.len() == N => out.copy_from_slice(l),
        _ => return Err(SohError::arg(format!("argument {i} is not a list of {N} numbers"))),
    }
    Ok(out)
}

fn vec3(a: &[Value], i: usize) -> Result<Vec3, SohError> {
    nums::<3>(a, i)
}

fn mat(a: &[Value], i: usize) -> Result<Mat4, SohError> {
    nums::<16>(a, i)
}

fn num(a: &[Value], i: usize) -> Result<f64, SohError> {
    match a.get(i) {
        Some(Value::Num(x)) => Ok(*x),
        _ => Err(SohError::arg(format!("argument {i} is not a number"))),
    }
}

fn list(xs: &[f64]) -> Value {
    Value::List(xs.iter().map(|&x| Value::Num(x)).collect())
}
