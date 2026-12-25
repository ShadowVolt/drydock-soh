// SPDX-License-Identifier: MIT
//! The layer's ops. A design stays in this instance and is named by its handle (handles.rs):
//!
//! - `format.load({ bytes }) -> handle`: reads a .SoH file.
//! - `format.save({ design, version? }) -> Uint8Array`: writes one, of file version 2 (compressed) unless 1 is asked for.
//! - `format.view({ design, from?, to? }) -> Design`: the design as the TypeScript core's plain object, with its parts,
//!   or those from place `from` up to `to`. For the harness: a full-size design as objects takes most of a gigabyte.
//! - `format.close(handle)`: lets the design go. The handle is refused from then on.

use crate::format::container::FileVersion;
use crate::format::design::{load_soh, save_soh};
use crate::format::view;
use crate::handles;
use crate::js::json::Map;
use crate::ops::Ops;
use crate::wire::{SohError, Value};

pub fn register(ops: &mut Ops) {
    ops.add("format.load", load);
    ops.add("format.save", save);
    ops.add("format.view", view_of);
    ops.add("format.close", close);
}

fn fields(op: &str, args: Value) -> Result<Map, SohError> {
    match args {
        Value::Obj(m) => Ok(m),
        _ => Err(SohError::arg(format!("{op} takes an object"))),
    }
}

fn load(args: Value) -> Result<Value, SohError> {
    let m = fields("format.load", args)?;
    let Some(Value::Bytes(b)) = m.get("bytes") else { return Err(SohError::arg("format.load takes { bytes: Uint8Array }")) };
    handles::keep(load_soh(b)?)
}

fn save(args: Value) -> Result<Value, SohError> {
    let m = fields("format.save", args)?;
    let version = match m.get("version") {
        None => FileVersion::Compressed,
        Some(Value::Num(x)) if *x == 2.0 => FileVersion::Compressed,
        Some(Value::Num(x)) if *x == 1.0 => FileVersion::Plain,
        Some(_) => return Err(SohError::arg("format.save's version is 1 or 2")),
    };
    let d = handles::design(m.get("design").unwrap_or(&Value::Null))?;
    Ok(Value::Bytes(save_soh(&d, version)?.into()))
}

fn view_of(args: Value) -> Result<Value, SohError> {
    let m = fields("format.view", args)?;
    let d = handles::design(m.get("design").unwrap_or(&Value::Null))?;
    let place = |k: &str, or: usize| match m.get(k) {
        None => Ok(or),
        Some(Value::Num(x)) if *x >= 0.0 => Ok((*x as usize).min(d.parts.len())),
        Some(_) => Err(SohError::arg(format!("format.view's {k} is a place in the part list"))),
    };
    let (from, to) = (place("from", 0)?, place("to", d.parts.len())?);
    view::design(&d.head, d.parts.iter().take(to).skip(from))
}

fn close(args: Value) -> Result<Value, SohError> {
    handles::close(&args)?;
    Ok(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::container::{pack_file, unpack_file};
    use crate::format::design::tests::payload;
    use crate::format::view::{bytes, num, object};

    #[test]
    fn a_design_loads_is_viewed_saved_and_closed_by_its_handle() {
        let b = payload(1, 6, false);
        let h = load(object([("bytes", bytes(&pack_file(&b, FileVersion::Compressed)))])).unwrap();
        let parts = |from: f64, to: f64| match view_of(object([("design", h.clone()), ("from", num(from)), ("to", num(to))])) {
            Ok(Value::Obj(m)) => match m.get("parts") {
                Some(Value::List(l)) => l.len(),
                _ => panic!("no parts"),
            },
            r => panic!("{r:?}"),
        };
        assert_eq!((parts(0.0, 9.0), parts(1.0, 2.0), parts(1.0, 1.0), parts(2.0, 1.0)), (2, 1, 0, 0));
        for (version, want) in [(1.0, FileVersion::Plain), (2.0, FileVersion::Compressed)] {
            let Ok(Value::Bytes(f)) = save(object([("design", h.clone()), ("version", num(version))])) else { panic!("not saved") };
            assert_eq!(unpack_file(&f), Ok((b.clone(), want)));
        }
        assert!(save(object([("design", h.clone()), ("version", num(3))])).is_err_and(|e| e.kind == "ArgError"));
        assert_eq!(close(h.clone()), Ok(Value::Null));
        assert!(save(object([("design", h)])).is_err_and(|e| e.message.ends_with("is closed")));
        assert!(load(object([("bytes", bytes(&[1; 9]))])).is_err_and(|e| e.kind == "SohError"));
    }
}
