// SPDX-License-Identifier: MIT
//! The ops of the main module that stand for the api: what the app and the tools call. Each is a function on a struct of what it
//! is asked, giving a struct of what it answers; `ops!` below puts it in the table (ops.rs) and turns both into plain
//! values by their fields' names in camelCase. packages/core-rs/src/api/ops.ts has the same names and types for
//! TypeScript: a field changed here is changed there. The rules both sides keep to: packages/core-rs/SWITCH.md.
//!
//! What every op keeps to:
//! - It reads its whole argument before it touches anything, so a wrong argument changes nothing.
//! - A design or a companion in an answer is a new handle, the caller's to free. Refused, it leaves none.
//! - An `Option` crosses as null, or left out where a field has `[?]`. A bool is always given.

pub mod ask;
pub mod ask_surface;
pub mod call;
pub mod clouds;
pub mod displays;
pub mod doc;
pub mod draw;
pub mod fight;
pub mod files;
pub mod inside;
pub mod game;
pub mod ground;
pub mod interior;
pub mod look;
pub mod mirror;
pub mod preview;
pub mod read;
pub mod save;
pub mod shapes;
pub mod ship;
pub mod tools;
pub mod trial;

use crate::api::plain_in::{check_parts, field, map, wrong, Res};
use crate::api::plain_out::Plain;
use crate::handles;
use crate::model::edit::State;
use crate::ops::Ops;
use crate::wire::{SohError, Value};

pub fn register(ops: &mut Ops) {
    doc::register(ops);
    trial::register(ops);
    mirror::register(ops);
    save::register(ops);
    ship::register(ops);
    draw::register(ops);
    ask::register(ops);
    ask_surface::register(ops);
    files::register(ops);
    inside::register(ops);
    game::register(ops);
    interior::register(ops);
    look::register(ops);
    preview::register(ops);
    ground::register(ops);
    clouds::register(ops);
    fight::register(ops);
    displays::register(ops);
    call::register(ops);
    read::register(ops);
    tools::register(ops);
    shapes::register(ops);
}

/// What a question is asked of (`On` in ops.ts): the handle of a document (the state it shows), of a state, or of a design
/// (then with the empty companion); or `{ design, companion }`, each by its handle or whole. `{ design }` says that no companion
/// was given: an edit that needs it is refused.
pub struct On(pub State);

impl Plain for On {
    fn out(&self) -> Value {
        Value::Undef
    }
    fn read(v: &Value) -> Res<On> {
        let Value::Obj(m) = v else { return handles::state(v).map(On) };
        check_parts(field(m, "design"))?;
        if m.get("companion").is_none() {
            return Ok(On(State::alone(Plain::read(field(m, "design"))?)));
        }
        Ok(On(State::new(Plain::read(field(m, "design"))?, Plain::read(field(m, "companion"))?)))
    }
}

/// A handle in an ask or an answer, not looked up.
#[derive(Clone, Debug)]
pub struct Kept(pub Value);

impl Plain for Kept {
    fn out(&self) -> Value {
        self.0.clone()
    }
    fn read(v: &Value) -> Res<Kept> {
        if matches!(v, Value::Handle(_) | Value::Num(_)) { Ok(Kept(v.clone())) } else { wrong("a handle") }
    }
}

/// The answer of an op that has none.
impl Plain for () {
    fn out(&self) -> Value {
        Value::Null
    }
    fn read(_: &Value) -> Res<()> {
        Ok(())
    }
}

/// Reads what an op is asked, runs it, and gives its answer as a plain value.
pub(crate) fn run<A: Plain, R: Plain>(v: &Value, f: impl FnOnce(A) -> Result<R, SohError>) -> Result<Value, SohError> {
    let asked = A::read(v)?;
    let answer = f(asked)?;
    Ok(crate::api::plain_out::by_handle(|| answer.out()))
}

/// The document an ask names under `doc`.
pub(crate) fn doc_of(v: &Value) -> Result<&Value, SohError> {
    Ok(field(map(v)?, "doc"))
}

/// Puts ops in the table. `"x.y" => f` for `f(ask) -> Result<answer, SohError>`; `"x.y" => doc f` for
/// `f(&mut DesignDocument, ask) -> Result<answer, SohError>`, whose document the ask names under `doc`.
macro_rules! ops {
    ($ops:expr, $($name:literal => $($f:ident)+),* $(,)?) => {
        $({
            fn op(v: $crate::wire::Value) -> Result<$crate::wire::Value, $crate::wire::SohError> {
                ops!(@run v, $($f)+)
            }
            $ops.add($name, op);
        })*
    };
    (@run $v:ident, doc $f:ident) => {
        $crate::api::ops::run(&$v, |asked| $crate::handles::with_doc($crate::api::ops::doc_of(&$v)?, |d| $f(d, asked)))
    };
    (@run $v:ident, $f:ident) => {
        $crate::api::ops::run(&$v, $f)
    };
}
pub(crate) use ops;
