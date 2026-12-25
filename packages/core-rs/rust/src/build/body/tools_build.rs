// SPDX-License-Identifier: MIT
//! Building out of a net: areas pulled out or pushed in, rims inside an area, strips along a line, and a tube between two rims. As tools_move.rs, with the walls told of
//! in `Went::built`, so that they take the paint of the area they were pulled from.
//!
//! - tools_build/sheet.rs: an area as a surface to measure on. rim.rs: areas cut back from some of their lines, for inset and bevel.
//! - work.rs: what a tool means its lines and areas to be, and how the record comes to say it.
//! - push.rs, inset.rs, bevel.rs, bridge.rs: the tools, each with its rules at its top.

mod bevel;
mod bridge;
mod inset;
mod push;
mod rim;
mod sheet;
mod work;

use super::net::{Net, Pick};
use super::went::Changed;
use crate::build::hull::bevel::common::BevelOptions;
use crate::build::hull::bridge::BridgeOptions;
use crate::build::hull::inset::InsetOptions;
use crate::build::hull::push_pull::PushPullOptions;
use crate::companion::body::BodyDrawing;
use crate::format::errors::SohError;
use crate::model::mat4::Mat4;
use crate::vec3::Vec3;

/// The picked areas out along their mean normal, or each its own, or one way in the ship, by `o`. The rim's lines keep their curve and are copied onto the new rim; the
/// walls between are straight. Old rim and new are hard, the walls' corners as sharp as the rim's.
pub fn pushed(b: &BodyDrawing, pick: &Pick, o: &PushPullOptions) -> Result<Changed, SohError> {
    push::pushed(b, pick, o)
}

/// A ring inside the picked areas, or in each by itself, at an even width measured on the skin. The new rim follows the curve of the old, and nothing leaves the skin.
pub fn inset(b: &BodyDrawing, pick: &Pick, o: &InsetOptions) -> Result<Changed, SohError> {
    inset::inset(b, pick, o)
}

/// The lines whose two areas meet at more than `deg` degrees, with both ends inside the box where one is given: what a bevel takes that names no edges.
pub fn sharper(net: &Net, deg: f64, within: Option<&[Vec3; 2]>) -> Result<Vec<u32>, SohError> {
    bevel::sharper(net, deg, within)
}

/// Each picked line made a strip whose two rims lie on the areas beside it. One segment is flat across; more, or Round, make it one way, curved, with soft rims. Where
/// three picked lines meet, a corner area; where a picked line ends at others, the strip ends on them.
pub fn bevelled(b: &BodyDrawing, pick: &Pick, o: &BevelOptions) -> Result<Changed, SohError> {
    bevel::bevelled(b, pick, o)
}

/// An end of a bridge.
#[derive(Clone, PartialEq, Debug)]
pub enum Rim {
    /// The rim of these areas, which go.
    Areas(Vec<u32>),
    /// The open rim that this line is part of.
    Opening(Vec<u32>),
}

/// The two rims joined by one-way areas, point to point, or by the nearest pairs. `across`: the mirror, on a body that is kept alike: the same two rims there are joined as
/// well, unless these are their own mirror image.
pub fn bridged(b: &BodyDrawing, ends: &[Rim; 2], o: &BridgeOptions, across: Option<&Mat4>) -> Result<Changed, SohError> {
    bridge::bridged(b, ends, o, across)
}
