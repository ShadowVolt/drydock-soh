// SPDX-License-Identifier: MIT
//! Unit 4C-4's bindings (see harness.rs): windows, screen plates, projected UVs and turret pieces. Its edits run
//! through `harness.edit` too.

use super::Bindings;
use super::common::*;
use super::format::{at, field, float, int, map};
use super::model::piece_name;
use super::common::event;
use super::num;
use crate::build::{screen_plate as plate, turret_pieces, windows};
use crate::format::parts::PartId;
use crate::format::view::{nums, object, or_null, text, whole_design};
use crate::model::args::FromValue;
use crate::model::edit::{run, Budget, Cx, Edit, State};
use crate::model::op_table::Side;
use crate::model::transform::{TurretPiece, TURRET_PIECES};
use crate::ops::Ops;
use crate::wire::Value;

/// `harness.edit`: the edit `{ op, args }` of argument 1 on the design of argument 0 with no companion: the design it
/// gives, what it says changed, and its name in the history.
fn edit(a: &mut [Value]) -> Res<Value> {
    let e = Edit::read(at(a, 1).clone(), Side::Design, &mut Budget::default())?;
    let done = run(&e, &State::alone(design(a, 0)?), &mut Cx::default())?;
    Ok(object([("design", whole_design(done.state.design())?), ("change", event(&done.told)), ("label", text(done.label))]))
}
fn plate_options(v: &Value) -> Res<plate::ScreenPlateOptions> {
    let m = map(v)?;
    let some = |k: &str| super::format::opt(field(m, k), float);
    Ok(plate::ScreenPlateOptions {
        at: point(field(m, "at"))?,
        facing: point(field(m, "facing"))?,
        up: super::format::opt(field(m, "up"), point)?,
        width_ft: float(field(m, "widthFt"))?,
        height_ft: some("heightFt")?,
        thickness_ft: some("thicknessFt")?,
        slot: int(field(m, "slot"))?,
        glow: some("glow")?,
    })
}

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:screen-plate.screenPlate" => |a| Ok(mesh_value(&plate::screen_plate(&plate::PlateScreen::from_value(at(a, 0), "screenPlate")?, &plate_options(at(a, 1))?)?)),
        "h:turret-pieces.turretPiecePivots" => |a| {
            let p = turret_pieces::turret_piece_pivots(&design(a, 0)?, PartId(int(at(a, 1))?));
            Ok(or_null(p, |p| {
                let of = |k: TurretPiece| or_null(p.get(&k).and_then(|x| x.as_ref()), vec);
                object([("base", of(TurretPiece::Base)), ("gun", of(TurretPiece::Gun)), ("screen", of(TurretPiece::Screen)), ("gunner", of(TurretPiece::Gunner))])
            }))
        },
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "harness.edit" => edit,

        "h:windows.WINDOW_OPACITY" => |_| Ok(Value::Num(windows::WINDOW_OPACITY)),
        "h:windows.GLASS_COLOUR" => |_| Ok(nums(&windows::GLASS_COLOR)),
        "h:windows.openingSlack" => |a| Ok(Value::Num(windows::opening_slack(num(a, 0)?))),
        "h:turret-pieces.TURRET_PIECES" => |_| Ok(each_of(&TURRET_PIECES, |p| text(piece_name(*p)))),
    );
}
