// SPDX-License-Identifier: MIT
//! Barrier boxes: invisible boxes people can't walk through, for furniture, railings and the sides of stair ramps in rooms
//! whose look comes from kit pieces (Mesh parts, which never block). The game tests barriers before anything else and they
//! always block, even inside a room void, where every other solid is ignored (AuScParts::IsPathBlocked,
//! OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:4831-4872). All of that only inside the box the Hull parts span
//! (landing gear included, in its state), plus 2 ft: a step that stays wholly outside it is never blocked, while a step
//! crossing into it is tested along its whole length (OpenShoresMain@5972fc2
//! src/lib/data/designs/auscparts.cpp:4833-4842, 4890-4895; with gear states, 4963-5023), and gravity only works inside the
//! box of every part with a model, plus 2 ft (QueryGravity, OpenShoresMain@5972fc2
//! src/lib/data/designs/auscparts.cpp:5172-5180); a barrier's precise test is against its own faces once its silhouette is
//! hit (AuScBarrier::IsPathBlocked, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:25413-25426). A barrier is
//! never drawn (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:12588-12592).

use crate::build::new_part::{add_part_of_type, NewPartOptions, PartGeometry};
use crate::build::shape_args::three;
use crate::build::shapes::{box_, check_vec3};
use crate::format::errors::SohError;
use crate::format::part_types::BARRIER;
use crate::format::units::HULL_SIZE_LIMIT_FT;
use crate::given::TypeOrName;
use crate::js::jsnum::{js_round, to_js_string};
use crate::js::json::Map;
use crate::model::args::field;
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use crate::wire::Value;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("addBarrierBox", |a, _| Ok(Arc::new(AddBarrierBox { min: a.typed(0, "min")?, max: a.typed(1, "max")?, opts: a.object(2)? })));
}

/// Adds an untied Barrier part filling the box min..max (six outward quads) as one undoable step, in `opts.group` when
/// given (its room's name, usually; the game blocks with a barrier whatever its group). The arguments are kept as they were
/// given: `min` and `max` are refused in `box_`'s words.
///
/// How high it must reach: the game tests a walker's step as a line from its old location to its new one
/// (DaAtom::CheckCollisionRelativeToAtom, OpenShoresMain@5972fc2 src/lib/atom/entities/base/daatom.cpp:2281), and a
/// creature's location is its middle, CGHeight over its feet (DaCreature::GroundHeightAboveCG, OpenShoresMain@5972fc2
/// src/lib/atom/entities/actors/dacreature.cpp:2207-2231; CGHeight, 8468-8480). So a barrier stops walkers only where it spans
/// that line: a 1 ft high box stops a step tested 0.5 ft up but not one 1.64 or 3 ft up. Run furniture and railing barriers
/// from the floor to at least head height, 6 ft or so. A barrier outside the hull's box does nothing; the checks note it
/// (barrier-past-hull).
#[derive(Clone)]
pub struct AddBarrierBox {
    pub min: Value,
    pub max: Value,
    pub opts: Map,
}

impl Op for AddBarrierBox {
    fn label(&self) -> String {
        "Add barrier box".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let no = |why: &str| Err(SohError::new(format!("can't add the barrier box: {why}")));
        let extra: Vec<String> = self.opts.iter().filter(|(k, _)| **k != "group").map(|(k, _)| k.to_string()).collect();
        if !extra.is_empty() {
            return no(&format!("the only option is group, not {}", extra.join(", ")));
        }
        let group = match field(&self.opts, "group") {
            None => None,
            Some(Value::Str(s)) if !s.is_empty() => Some(s.clone()),
            Some(Value::Wtf16(u)) => Some(String::from_utf16_lossy(u)),
            Some(_) => return no("group must be non-empty text"),
        };
        let what = "can't make a box";
        let min = check_vec3(what, "min", three(&self.min).as_ref())?;
        let max = check_vec3(what, "max", three(&self.max).as_ref())?;
        let faces = box_(&min, &max)?;
        if min.iter().chain(&max).any(|x| x.abs() > HULL_SIZE_LIMIT_FT) {
            return no(&format!("it reaches past {} ft from the ship's origin, further than the game allows", to_js_string(js_round(HULL_SIZE_LIMIT_FT))));
        }
        let (design, told) = add_part_of_type(before.design(), &TypeOrName::Type(f64::from(BARRIER)), &PartGeometry::Faces { faces }, None, &NewPartOptions { group, operator: None })?;
        Ok(Made::new(design, told))
    }
}
