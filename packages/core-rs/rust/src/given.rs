// SPDX-License-Identifier: MIT
//! What several modules take or give that isn't a design's or a mesh's own type: a choice of `auto` or a number, an axis
//! or a direction, one face of a mesh held on to. And `named!`, for the TypeScript core's sets of names.

use crate::companion::Axis;
use crate::format::parts::{PartId, StateId};
use crate::mesh::Mesh;
use crate::vec3::Vec3;
use std::sync::Arc;

/// A set of names: an enum with `ALL`, `name()`, the name the TypeScript core and JSON give each, and `from_name`.
/// ```ignore
/// named! {
///     /// How a plate's edge ends.
///     pub enum Rim { Square = "square", Chamfered = "chamfered" }
/// }
/// ```
#[macro_export]
macro_rules! named {
    ($(#[$m:meta])* pub enum $name:ident { $($(#[$vm:meta])* $v:ident = $text:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
        pub enum $name { $($(#[$vm])* $v),+ }

        impl $name {
            #[allow(dead_code)]
            pub const ALL: &'static [$name] = &[$($name::$v),+];

            /// Its name in the TypeScript core and in JSON.
            pub fn name(self) -> &'static str {
                match self { $($name::$v => $text),+ }
            }

            #[allow(dead_code)]
            pub fn from_name(s: &str) -> Option<$name> {
                match s { $($text => Some($name::$v),)+ _ => None }
            }
        }
    };
}

/// What another writer of a piece fills in, in a function that gives a Result: it refuses by its name.
#[allow(unused_macros)]
#[macro_export]
macro_rules! later {
    ($job:literal, $what:literal) => {
        Err($crate::format::errors::SohError::new(concat!($what, " isn't written yet (", $job, ")")))
    };
}

/// The same in a function that gives no Result: it stops by its name. What calls it must have been refused before.
#[allow(unused_macros)]
#[macro_export]
macro_rules! to_come {
    ($job:literal, $what:literal) => {
        panic!(concat!($what, " isn't written yet (", $job, ")"))
    };
}

/// `number | 'auto'`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum OrAuto {
    Auto,
    Is(f64),
}

/// `'x' | 'y' | 'z' | Vec3`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum AxisOrDirection {
    Axis(Axis),
    Direction(Vec3),
}

/// A part type by its number or its name, not looked up yet.
#[derive(Clone, PartialEq, Debug)]
pub enum TypeOrName {
    Type(f64),
    Name(String),
}

/// Which of a state part's meshes: one, or all of them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StateOrAll {
    All,
    One(StateId),
}

/// Which faces of a mesh: these, or all of them.
#[derive(Clone, PartialEq, Debug)]
pub enum FacesOrAll {
    All,
    These(Vec<u32>),
}

/// The part that is another's mirror image: one that is there, or a new one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Twin {
    New,
    Part(PartId),
}

/// Which of the two meshes a tool was given.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Which {
    A,
    B,
}

/// One number for both ways, or one each.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum OneOrTwo {
    One(f64),
    Two([f64; 2]),
}

/// One number for all four corners, or one each.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum OneOrFour {
    One(f64),
    Four([f64; 4]),
}

/// One face held on to: its mesh and its number. A function that only looks at a face takes a `FaceOf` (format/clamp.rs).
#[derive(Clone)]
pub struct MeshFace {
    pub mesh: Arc<Mesh>,
    pub face: u32,
}

/// "3 faces", "1 face": a number as JavaScript writes it, with the word for one or for more.
pub fn plural(n: f64, one: &str, many: &str) -> String {
    format!("{} {}", crate::js::jsnum::to_js_string(n), if n == 1.0 { one } else { many })
}

/// The refusal of a long piece of work whose `on_step` said to stop.
pub fn stopped() -> crate::format::errors::SohError {
    crate::format::errors::SohError { kind: "Stopped", ..crate::format::errors::SohError::new("stopped") }
}
