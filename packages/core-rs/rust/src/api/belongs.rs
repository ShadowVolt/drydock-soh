// SPDX-License-Identifier: MIT
//! What belongs to what (build/belongs.rs) as the api answers it. packages/core-rs/src/api/groups.ts has the names and the shapes:
//! a field changed here is changed there.

use super::plain;
use super::plain_companion::companion;
use super::plain_in::{at, design_of, Res};
use super::plain_out::{plain, Plain};
use crate::build::belongs::{self, Belonging, Belongings, CarriedBy, LineFaces, SharedLines};
use crate::wire::Value;

plain! {
    Belonging { part, lines, set }
    SharedLines { part, hulls }
    Belongings { of, shared }
    LineFaces { part, faces, all }
    CarriedBy { part, by }
}

pub fn belongings(a: Vec<Value>) -> Res<Value> {
    Ok(belongs::belongings(&design_of(at(&a, 0))?, &companion(&a, 1)?)?.out())
}
pub fn lines_on(a: Vec<Value>) -> Res<Value> {
    let parts = plain::ids(at(&a, 2), "linesOn: parts")?;
    Ok(belongs::lines_on(&design_of(at(&a, 0))?, &companion(&a, 1)?, &parts)?.out())
}
pub fn carried_by(a: Vec<Value>) -> Res<Value> {
    let parts = plain::ids(at(&a, 2), "carriedBy: parts")?;
    Ok(belongs::carried_by(&design_of(at(&a, 0))?, &companion(&a, 1)?, &parts)?.out())
}
pub fn volume_parts(a: Vec<Value>) -> Res<Value> {
    Ok(belongs::volume_parts(&*design_of(at(&a, 0))?).out())
}
