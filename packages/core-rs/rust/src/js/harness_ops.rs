// SPDX-License-Identifier: MIT
//! The harness module's ops over the JavaScript rules (the `harness` feature), so test/js-rules.test.ts can hold
//! each rule against the engine it runs in, on many inputs per call:
//!
//! - `js.numText({ fn, xs, ns?, min?, max? }) -> string`: each number's text, one per line. fn is "string" (String),
//!   "fixed", "precision", "exponential", "radix" (with ns[i] the digits or radix), or "locale" (en-US, min and max
//!   fraction digits).
//! - `js.parseNumber({ fn, strings, radix? }) -> Float64Array`: "number" (Number) or "int" (parseInt) of each.
//! - `js.math({ fn, xs, ys? }) -> Float64Array`: a Math function of each x (and y), by its JavaScript name.
//! - `js.hypot({ xs, n }) -> Float64Array`: Math.hypot of each run of n.
//! - `js.caseMap({ fn, strings }) -> string[]`: toLowerCase (fn "lower") or toUpperCase ("upper") of each string.
//! - `js.stringify({ value, indent? }) -> string`, `js.parse({ text }) -> value`, `js.reparse({ text, indent? })
//!   -> string` (parse, then stringify, inside Rust).
//! - `js.sortStrings({ strings }) -> string[]`, sorted by cmp_utf16 (by units for a string with a lone surrogate);
//!   `js.lenUtf16({ strings }) -> Uint32Array`.
//! - `js.sortTyped({ xs, n }) -> Float64Array`: each run of n sorted as `Float64Array.prototype.sort()` sorts it.

use crate::js::json::{parse, try_stringify, Map};
use crate::js::{jsmath, jsnum, jsstr};
use crate::ops::Ops;
use crate::wire::{SohError, Value};
use std::sync::Arc;

pub fn register(ops: &mut Ops) {
    ops.add("js.numText", num_text);
    ops.add("js.parseNumber", parse_number);
    ops.add("js.math", math);
    ops.add("js.hypot", hypot);
    ops.add("js.stringify", stringify);
    ops.add("js.parse", parse_op);
    ops.add("js.reparse", reparse);
    ops.add("js.sortStrings", sort_strings);
    ops.add("js.lenUtf16", len_utf16);
    ops.add("js.caseMap", case_map);
    ops.add("js.sortTyped", sort_typed);
}

fn obj<'a>(args: &'a Value, op: &str) -> Result<&'a Map, SohError> {
    match args {
        Value::Obj(m) => Ok(m),
        _ => Err(SohError::arg(format!("{op} takes an object"))),
    }
}

fn f64s<'a>(m: &'a Map, op: &str, k: &str) -> Result<&'a [f64], SohError> {
    match m.get(k) {
        Some(Value::F64s(a)) => Ok(a),
        _ => Err(SohError::arg(format!("{op} takes {k} as a Float64Array"))),
    }
}

fn text<'a>(m: &'a Map, op: &str, k: &str) -> Result<&'a str, SohError> {
    match m.get(k) {
        Some(Value::Str(s)) => Ok(s),
        _ => Err(SohError::arg(format!("{op} takes {k} as a string"))),
    }
}

fn num(m: &Map, k: &str, default: f64) -> f64 {
    match m.get(k) {
        Some(Value::Num(x)) => *x,
        _ => default,
    }
}

fn strings<'a>(m: &'a Map, op: &str) -> Result<Vec<&'a str>, SohError> {
    match m.get("strings") {
        Some(Value::List(l)) => l
            .iter()
            .map(|v| match v {
                Value::Str(s) => Ok(s.as_str()),
                _ => Err(SohError::arg(format!("{op} takes strings as well-formed strings"))),
            })
            .collect(),
        _ => Err(SohError::arg(format!("{op} takes strings as a list"))),
    }
}

fn num_text(args: Value) -> Result<Value, SohError> {
    const OP: &str = "js.numText";
    let m = obj(&args, OP)?;
    let xs = f64s(m, OP, "xs")?;
    let ns: &[u32] = match m.get("ns") {
        Some(Value::U32s(a)) if a.len() == xs.len() => a,
        None => &[],
        _ => return Err(SohError::arg("js.numText takes ns as a Uint32Array as long as xs")),
    };
    let n = |i: usize| -> Result<u32, SohError> { ns.get(i).copied().ok_or_else(|| SohError::arg("js.numText needs ns for this fn")) };
    let (min, max) = (num(m, "min", 0.0) as u32, num(m, "max", 3.0) as u32);
    let f = text(m, OP, "fn")?;
    let mut out = String::with_capacity(xs.len() * 24);
    for (i, &x) in xs.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let s = match f {
            "string" => jsnum::to_js_string(x),
            "fixed" => jsnum::to_fixed(x, n(i)?),
            "precision" => jsnum::to_precision(x, n(i)?),
            "exponential" => jsnum::to_exponential(x, n(i)?),
            "radix" => jsnum::to_radix_string(x, n(i)?),
            "locale" => jsnum::to_locale_en_us(x, min, max),
            _ => return Err(SohError::arg(format!("js.numText has no fn {f}"))),
        };
        out.push_str(&s);
    }
    Ok(Value::Str(out))
}

fn parse_number(args: Value) -> Result<Value, SohError> {
    const OP: &str = "js.parseNumber";
    let m = obj(&args, OP)?;
    let ss = strings(m, OP)?;
    let radix = num(m, "radix", 0.0) as u32;
    let out: Vec<f64> = match text(m, OP, "fn")? {
        "number" => ss.iter().map(|s| jsnum::parse_js_number(s)).collect(),
        "int" => ss.iter().map(|s| jsnum::parse_int(s, radix)).collect(),
        f => return Err(SohError::arg(format!("js.parseNumber has no fn {f}"))),
    };
    Ok(Value::F64s(Arc::from(out)))
}

/// A Math function of one argument, by its JavaScript name.
fn unary(f: &str) -> Option<fn(f64) -> f64> {
    Some(match f {
        "sin" => jsmath::sin,
        "cos" => jsmath::cos,
        "tan" => jsmath::tan,
        "asin" => jsmath::asin,
        "acos" => jsmath::acos,
        "atan" => jsmath::atan,
        "exp" => jsmath::exp,
        "log" => jsmath::log,
        "log2" => jsmath::log2,
        "log10" => jsmath::log10,
        "cbrt" => jsmath::cbrt,
        "fround" => jsnum::fround,
        "round" => jsnum::js_round,
        "sign" => jsnum::js_sign,
        "toInt32" => |x| f64::from(jsnum::to_int32(x)),
        "toUint32" => |x| f64::from(jsnum::to_uint32(x)),
        "sqrt" => f64::sqrt,
        "floor" => f64::floor,
        "ceil" => f64::ceil,
        "trunc" => f64::trunc,
        "abs" => f64::abs,
        _ => return None,
    })
}

/// A Math function of two arguments.
fn binary(f: &str) -> Option<fn(f64, f64) -> f64> {
    Some(match f {
        "atan2" => jsmath::atan2,
        "pow" => jsmath::pow,
        "max" => jsnum::js_max,
        "min" => jsnum::js_min,
        "imul" => |a, b| f64::from(jsnum::imul(a, b)),
        _ => return None,
    })
}

fn math(args: Value) -> Result<Value, SohError> {
    const OP: &str = "js.math";
    let m = obj(&args, OP)?;
    let xs = f64s(m, OP, "xs")?;
    let f = text(m, OP, "fn")?;
    let out: Vec<f64> = if let Some(g) = unary(f) {
        xs.iter().map(|&x| g(x)).collect()
    } else if let Some(g) = binary(f) {
        let ys = f64s(m, OP, "ys")?;
        if ys.len() != xs.len() {
            return Err(SohError::arg("js.math takes ys as long as xs"));
        }
        xs.iter().zip(ys).map(|(&x, &y)| g(x, y)).collect()
    } else {
        return Err(SohError::arg(format!("js.math has no fn {f}")));
    };
    Ok(Value::F64s(Arc::from(out)))
}

fn hypot(args: Value) -> Result<Value, SohError> {
    const OP: &str = "js.hypot";
    let m = obj(&args, OP)?;
    let xs = f64s(m, OP, "xs")?;
    let n = num(m, "n", 0.0) as usize;
    if n == 0 || xs.len() % n != 0 {
        return Err(SohError::arg("js.hypot takes n above 0 that divides xs's length"));
    }
    Ok(Value::F64s(xs.chunks(n).map(jsmath::hypot).collect()))
}

fn sort_typed(args: Value) -> Result<Value, SohError> {
    const OP: &str = "js.sortTyped";
    let m = obj(&args, OP)?;
    let xs = f64s(m, OP, "xs")?;
    let n = num(m, "n", 0.0) as usize;
    if n == 0 || xs.len() % n != 0 {
        return Err(SohError::arg("js.sortTyped takes n above 0 that divides xs's length"));
    }
    let mut out = xs.to_vec();
    for run in out.chunks_mut(n) {
        run.sort_by(|a, b| jsstr::cmp_typed_f64(*a, *b));
    }
    Ok(Value::F64s(Arc::from(out)))
}

fn indent(m: &Map) -> Option<&str> {
    match m.get("indent") {
        Some(Value::Str(s)) => Some(s),
        _ => None,
    }
}

fn stringify(args: Value) -> Result<Value, SohError> {
    let m = obj(&args, "js.stringify")?;
    let v = m.get("value").ok_or_else(|| SohError::arg("js.stringify takes { value }"))?;
    Ok(Value::Str(try_stringify(v, indent(m))?))
}

fn parse_op(args: Value) -> Result<Value, SohError> {
    let m = obj(&args, "js.parse")?;
    parse(text(m, "js.parse", "text")?)
}

fn reparse(args: Value) -> Result<Value, SohError> {
    let m = obj(&args, "js.reparse")?;
    let v = parse(text(m, "js.reparse", "text")?)?;
    Ok(Value::Str(try_stringify(&v, indent(m))?))
}

/// Sorts strings by cmp_utf16, and any with a lone surrogate (slicing a pair makes one) by their units.
fn sort_strings(args: Value) -> Result<Value, SohError> {
    let m = obj(&args, "js.sortStrings")?;
    let Some(Value::List(l)) = m.get("strings") else {
        return Err(SohError::arg("js.sortStrings takes strings as a list"));
    };
    let mut ss: Vec<&Value> = l.iter().collect();
    if ss.iter().any(|v| !matches!(v, Value::Str(_) | Value::Wtf16(_))) {
        return Err(SohError::arg("js.sortStrings takes strings as a list of strings"));
    }
    ss.sort_by(|a, b| match (a, b) {
        (Value::Str(x), Value::Str(y)) => jsstr::cmp_utf16(x, y),
        _ => jsstr::cmp_utf16_units(&units(a), &units(b)),
    });
    Ok(Value::List(ss.into_iter().cloned().collect()))
}

fn units(v: &Value) -> Vec<u16> {
    match v {
        Value::Str(s) => s.encode_utf16().collect(),
        Value::Wtf16(u) => u.to_vec(),
        _ => Vec::new(),
    }
}

fn len_utf16(args: Value) -> Result<Value, SohError> {
    let m = obj(&args, "js.lenUtf16")?;
    let Some(Value::List(l)) = m.get("strings") else {
        return Err(SohError::arg("js.lenUtf16 takes strings as a list"));
    };
    Ok(Value::U32s(l.iter().map(|v| match v {
        Value::Str(s) => jsstr::len_utf16(s) as u32,
        v => units(v).len() as u32,
    }).collect()))
}

/// toLowerCase or toUpperCase (fn "lower" or "upper") of each string; a string with a lone surrogate as its units.
fn case_map(args: Value) -> Result<Value, SohError> {
    const OP: &str = "js.caseMap";
    let m = obj(&args, OP)?;
    let upper = match text(m, OP, "fn")? {
        "lower" => false,
        "upper" => true,
        f => return Err(SohError::arg(format!("js.caseMap has no fn {f}"))),
    };
    let Some(Value::List(l)) = m.get("strings") else {
        return Err(SohError::arg("js.caseMap takes strings as a list"));
    };
    let out: Result<Vec<Value>, SohError> = l
        .iter()
        .map(|v| match v {
            Value::Str(s) => Ok(Value::Str(if upper { jsstr::to_upper_case(s) } else { jsstr::to_lower_case(s) })),
            Value::Wtf16(u) => {
                let mapped = jsstr::case_map_units(u, upper);
                Ok(match String::from_utf16(&mapped) {
                    Ok(s) => Value::Str(s),
                    Err(_) => Value::Wtf16(Arc::from(mapped)),
                })
            }
            _ => Err(SohError::arg("js.caseMap takes strings as a list of strings")),
        })
        .collect();
    Ok(Value::List(out?))
}
