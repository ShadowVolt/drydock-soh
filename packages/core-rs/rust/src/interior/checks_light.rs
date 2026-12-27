// SPDX-License-Identifier: MIT
//! The check about light: a floor that faces another way than the ship's up. The game lights a face by how far it is turned to the ship's up,
//! whichever way down is in the room (OpenShoresMain@063e763 src/lib/graphics/resources/shaders/H_SunLight.glsl:371;
//! src/lib/atom/entities/vehicles/dasc.cpp:13508-13509), so such a floor is dark, and one that hangs over the ship's middle nearly black.

use super::checks::or_say;
use super::checks_shape::interior_problem;
use super::paths::walked_ids;
use super::room_light::{has_turned_fill, lit_faces_of};
use crate::build::rooms::num_setting;
use crate::checks::geometry_checks::room_void_gravity_up;
use crate::checks::problem::Problem;
use crate::companion::Companion;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::model::state_parts::G_ARTIFICIAL;
use crate::vec3::{box_of, mid, unit_recip_or_zero, Vec3};
use std::sync::Arc;

/// The cosine of the least turn that is worth a word, 45 degrees: a floor there has 85% of its light.
const TURNED_COS: f64 = std::f64::consts::FRAC_1_SQRT_2;

pub fn light_problems(d: &Arc<Design>, c: &Arc<Companion>) -> Result<Vec<Problem>, SohError> {
    let mut out = vec![];
    for (key, r) in c.rooms.iter().flat_map(|e| e.rooms.iter()) {
        or_say(Some(r), &mut out, |out| {
            let mut turned: Vec<(PartId, Vec3)> = vec![];
            for id in walked_ids(r) {
                let Some(p) = d.parts.held(id).filter(|p| num_setting(p, "gravity") == Some(f64::from(G_ARTIFICIAL))) else { continue };
                if unit_recip_or_zero(&room_void_gravity_up(d, id)?)[2] >= TURNED_COS {
                    continue;
                }
                if let Some(b) = p.meshes().next().and_then(|m| box_of(m.shape.pos.view().iter())) {
                    turned.push((id, mid(&b.min, &b.max)));
                }
            }
            // A room of working parts alone has no floor to see, and is finished as it is.
            if turned.is_empty() || !lit_faces_of(d, c, key)? || has_turned_fill(d, c, key)? {
                return Ok(());
            }
            out.push(interior_problem(
                "room-turned-unlit",
                format!("Floors in {} are dark.", r.name),
                "Down here isn't the ship's, and the game lights everything from the ship's own up. What faces another way gets less light, and a floor overhead next to none.".to_owned(),
                "Bake the light: Bake Room Light gives these floors what the game gives an upright room.",
                turned.iter().map(|t| t.0).collect(),
                turned.iter().map(|t| t.1).collect(),
            ));
            Ok(())
        })?;
    }
    Ok(out)
}
