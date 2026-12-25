// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! What streamlining does to a ship, which nothing in the game's own checks tells: the note on a hull without it, and what
//! each choice costs in mass and gives in hits.
//!
//! On a world people live on, an Unstreamlined ship meets two things:
//! - It is slow. A hull stands a drag of 256 Unstreamlined, 512 Atmospheric, 640 Sea Surface, 768 Submersible
//!   (AuScReport::MaxDrag, OpenShoresMain@063e763 src/lib/data/designs/auscreport.cpp:4359-4370), and its safe speed goes by the
//!   root of that (DaSc::MaxAtmosphereSpeed, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:8237-8255; the drag
//!   coefficient and the area are the same for every ship, OpenShoresMain@063e763
//!   src/lib/atom/entities/base/daatom.h:2808-2848): 152, 215, 240 and 263 m/s in air of 50%. Above it the ship is braked, and
//!   after 2 to 10 seconds it takes damage (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:10914-10949,
//!   11572-11610; OpenShoresMain@063e763 src/lib/atom/entities/vehicles/auhullheat.h:18-31).
//! - Water destroys it. Standing in more than a tenth of a foot of it, it loses 1/50 of its hits every second, an Atmospheric
//!   hull the same every minute (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:15832-15890; the water,
//!   OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:11902-11917; a second between tocks, :745-797).
//!
//! It also weathers twice as fast, but that is 1% of its hits an hour in such air (:15930-15944).
//!
//! In air denser than .95 a ship below Atmospheric that isn't under a liquid or the ground loses a tenth of its structural
//! hits every second (DaVessel::TestHullStress, :11612-11636; asked once a second, DaAtom::Tock, OpenShoresMain@063e763
//! src/lib/atom/entities/base/daatom.cpp:857-863). The density is a world's own at sea level, falling off evenly with height
//! (OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworld.h:329-346). Home worlds have .40 to .70 and other livable
//! worlds .15 to .85 (OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldglobe.cpp:2330-2381), so neither ever
//! does it; worlds nobody can live on have anything up to 1 (:2291-2302), and gas giants .90 to 1 (OpenShoresMain@063e763
//! src/lib/atom/entities/celestial/daworldgasgiant.cpp:501, 561).

use crate::checks::calc::calculate;
use crate::checks::combat::{combat_report, CombatValuesHitsKey};
use crate::checks::data::streamline;
use crate::checks::diagnostics_collision::{live_of, told};
use crate::checks::diagnostics_play::{ground_doors, middle_of};
use crate::checks::problem::{Problem, Severity};
use crate::checks::report::ShipReport;
use crate::format::design::Design;
use crate::format::design_fields::STREAMLINING;
use crate::format::errors::{guarded, SohError};
use crate::format::part_types::{HULL, LANDING_GEAR};
use crate::format::parts::PartId;
use crate::format::props::{decode_props, DesignProps};
use crate::planned::Makers;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The problem's id.
pub const UNSTREAMLINED: &str = "hull-unstreamlined";

/// SC_Starship and SC_Spaceship (OpenShoresMain@063e763 src/lib/util/audef.h:729-737): the structures that fly. A station is
/// put in orbit and stays there, and a powerless hull goes nowhere.
const FLIES: [u8; 2] = [1, 2];

/// An Unstreamlined ship: a warning when it is made to land (landing gear, or a hull door that opens down to the ground), else
/// a note. Nothing for a station, a building or a design with no hull. A ship small enough to be built on the ground gets the
/// note alone: nearly every ship is.
pub fn unstreamlined(d: &Arc<Design>) -> Result<Option<Problem>, SohError> {
    let Some(DesignProps::Spacecraft(_, props)) = guarded(|| decode_props(&d.head), None)? else { return Ok(None) };
    if f64::from(props.streamline) >= streamline::ATMOSPHERIC || !FLIES.contains(&props.structure) {
        return Ok(None);
    }
    let Some(hull) = live_of(d, &[HULL]).into_iter().min_by_key(|p| p.id) else { return Ok(None) };
    let mut lands: Vec<PartId> = live_of(d, &[LANDING_GEAR]).iter().map(|p| p.id).collect();
    lands.extend(ground_doors(d)?);
    let made_to_land = !lands.is_empty();
    let parts = if made_to_land { lands } else { vec![hull.id] };
    let points = parts.iter().filter_map(|id| middle_of(d.parts.held(*id)?)).collect();
    Ok(Some(told(
        UNSTREAMLINED,
        if made_to_land { Severity::Warning } else { Severity::Note },
        "The hull is Unstreamlined: slow in air, and lost within a minute in water.".to_owned(),
        format!(
            "{}In the air of an ordinary world an Unstreamlined ship can safely fly about 150 m/s, where an Atmospheric one can fly 215. \
             If it sets down in water it loses 2% of its hits every second, where an Atmospheric one loses that in a minute. \
             And in air above 95% density, which many gas giants have low down and livable worlds never do, about ten seconds destroy it.",
            if made_to_land { "This ship is built to land. " } else { "" }
        ),
        "Set the streamlining to Atmospheric, which the repair does. The hull gets 10% heavier and 10% stronger.",
        &parts,
        points,
    )))
}

/// What one streamlining makes of a ship.
#[derive(Clone)]
pub struct StreamliningFigures {
    /// Its name in the dialog.
    pub name: String,
    pub streamline: f64,
    /// kg.
    pub mass_hull_kg: f64,
    pub mass_kg: f64,
    /// The hits its structure takes before the ship is lost; None when they can't be worked out (no hull, or a module without figures).
    pub structure_hits: Option<f64>,
}

/// The ship's mass and structural hits at each streamlining the dialog offers, everything else as it is.
pub fn streamlining_figures(r: &ShipReport) -> Vec<StreamliningFigures> {
    STREAMLINING
        .iter()
        .map(|&(name, n)| {
            let with = ShipReport { streamline: f64::from(n), ..r.clone() };
            let c = calculate(&with);
            let fight = combat_report(&with, &c);
            let known = !fight.not_computed.iter().any(|k| k == "hits.structure");
            StreamliningFigures {
                name: name.to_owned(),
                streamline: f64::from(n),
                mass_hull_kg: c.mass_hull_kg,
                mass_kg: c.mass_kg,
                structure_hits: known.then(|| fight.hits.get(&CombatValuesHitsKey::Structure).copied()).flatten(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::repairs::Repair;
    use crate::format::design::DesignType;
    use crate::format::new_design::new_design;
    use crate::format::parts::PartList;
    use crate::model::commands::{set_design_properties, SetDesignPropertiesPatch};
    use crate::model::testing::{listed, state_part};
    use crate::wire::Value;

    /// A design with a hull, and landing gear when asked, of this structure and streamlining.
    fn ship(structure: f64, streamlining: f64, gear: bool) -> Arc<Design> {
        let d = new_design(DesignType::Spacecraft, None).unwrap();
        let mut parts = vec![Arc::new(listed(HULL, 0, &[]))];
        if gear {
            parts.push(Arc::new(state_part(LANDING_GEAR, 0, 0, &[0, 10], &[])));
        }
        let patch = SetDesignPropertiesPatch { structure: Some(Value::Num(structure)), streamlining: Some(Value::Num(streamlining)), ..Default::default() };
        set_design_properties(&d.with_parts(PartList::new(parts.into())), &patch).unwrap().0
    }

    #[test]
    fn an_unstreamlined_ship_is_told_and_the_repair_makes_it_atmospheric() {
        let said = |d: &Arc<Design>| unstreamlined(d).unwrap().map(|p| p.severity.name());
        assert_eq!(said(&ship(1.0, 0.0, false)), Some("note"));
        assert_eq!(said(&ship(2.0, 0.0, true)), Some("warning"));
        for quiet in [ship(1.0, 1.0, true), ship(1.0, 3.0, true), ship(4.0, 0.0, false)] {
            assert_eq!(said(&quiet), None);
        }
        let d = ship(1.0, 0.0, false);
        let mended = Repair::of("streamline-hull", unstreamlined(&d).unwrap().unwrap()).unwrap().apply(&d).unwrap().0;
        assert_eq!(said(&mended), None);
    }
}
