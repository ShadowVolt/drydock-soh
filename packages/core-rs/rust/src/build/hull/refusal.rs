// SPDX-License-Identifier: MIT
//! The refusals of the hull tools that another tool catches to do something about them (the classes over Error and SohError
//! of build/hull: TooWide, Thin, CornerRefusal, FanRefusal, CloseOutlinePoints, SliverRefusal, TipRefusal,
//! SeamSliverRefusal). A function that can meet one gives `Result<_, Stop>`; `?` makes a `Stop` of a plain refusal, and a
//! plain refusal of a `Stop` where nobody catches it.

use crate::build::hull::bevel::common::{FanKind, Plan};
use crate::build::hull::frames::point_text;
use crate::build::hull::surface_walk::NarrowTip;
use crate::format::errors::SohError;
use crate::vec3::Vec3;

pub enum Stop {
    Refused(SohError),
    Caught(Box<Caught>),
}

/// A refusal some other tool may catch, with what it needs to go on.
pub enum Caught {
    /// The bevel is wider than there is room for at an edge; or it would run into another loop of the outline of the face it cuts
    /// back, at `p`: that of a hole (`hole` true) or the outer one.
    TooWide { edge: u32, p: Option<Vec3>, hole: Option<bool>, plan: Option<Plan> },
    /// The bevel makes a sliver at a point.
    Thin(Thin),
    /// The bevel was built, and is folded at this place (bevel/sound.rs).
    Folded(Vec3),
    /// A corner of the bevel that can't be made.
    Corner { said: SohError, v: u32 },
    /// A fillet's fan: the refusal, and the points that were fanned, by key and place.
    Fan { said: SohError, fanned: Vec<(String, Vec3)> },
    /// Two points of a plate's outline too close together.
    CloseOutline { said: SohError, head: String, advice: String, a: u32, b: u32, top: bool },
    Sliver { said: SohError, corner: Vec3, away_ft: f64 },
    /// The surface ends in tips too narrow to walk past.
    Tip { said: SohError, tips: Vec<NarrowTip> },
    SeamSliver { said: SohError, head: String, advice: String },
}

pub struct Thin {
    pub p: Vec3,
    pub plan: Option<Plan>,
    pub fold: bool,
    pub folds: Vec<(u32, FanKind)>,
    pub turned: Option<Turned>,
    /// Whether a flat face couldn't be cut again without a thin triangle, which may be no fault by that face (hull/thin.rs).
    pub cut: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Turned {
    Strip,
    Patch,
    /// A patch that hangs back over a strip beside it.
    Under,
}

impl From<SohError> for Stop {
    fn from(e: SohError) -> Stop {
        Stop::Refused(e)
    }
}

impl From<Caught> for Stop {
    fn from(c: Caught) -> Stop {
        Stop::Caught(Box::new(c))
    }
}

impl From<Stop> for SohError {
    /// The refusal as a caller that doesn't catch it shows it.
    fn from(s: Stop) -> SohError {
        let c = match s {
            Stop::Refused(e) => return e,
            Stop::Caught(c) => *c,
        };
        match c {
            Caught::Corner { said, .. } | Caught::Fan { said, .. } | Caught::CloseOutline { said, .. } | Caught::Sliver { said, .. } | Caught::Tip { said, .. } | Caught::SeamSliver { said, .. } => said,
            // The bevel catches these itself: one that gets out is a fault of the core, as in the TypeScript core.
            Caught::TooWide { edge, .. } => SohError::arg(format!("the bevel is too wide at edge {edge}")),
            Caught::Thin(_) => SohError::arg("the bevel makes a sliver"),
            Caught::Folded(p) => SohError::arg(format!("the bevel folds the surface at {}", point_text(&p))),
        }
    }
}
