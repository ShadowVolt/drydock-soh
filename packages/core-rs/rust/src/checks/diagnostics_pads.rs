// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Transporter pads that stand in no room.
//!
//! Whoever arrives is put with their feet on the pad, upright in the ship: their location, the body's middle, is the pad and
//! GroundHeightAboveCG over it (DaTeleporter::MoveSubatom, OpenShoresMain@063e763 src/lib/atom/entities/base/dateleporter.cpp:465-474; the
//! teleporter stands DeckHeight / 2 over the pad, DaCapsule::EnergizeTransporter, OpenShoresMain@063e763
//! src/lib/atom/entities/units/dacapsule.cpp:426-430, 545-558). A place aboard that isn't a pad is asked first whether a room holds it
//! (:487-499; DaSc::TestTransportLocation, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:11536-11547). A pad never is, neither
//! as the end that receives (:422-431) nor as the ship's own when it beams somebody aboard. So with no room there:
//! - in the hull, each step that no void holds is blocked (AuScParts::IsPathBlocked, OpenShoresMain@063e763
//!   src/lib/data/designs/auscparts.cpp:5210-5295), but for a way out through the last few inches of a solid;
//! - out of the hull, the first move hands them over to whatever the ship is in, so they are left outside (DaSc::MoveSubatom and
//!   CheckChildExit, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:1862-1892, 8409-8424);
//! - either way they have no air of the ship's (DaAtom::CreateEnvironmentQuery, OpenShoresMain@063e763
//!   src/lib/atom/entities/base/daatom.cpp:3756-3765), and in space a player without a closed suit takes damage each second once out of
//!   breath (OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:8895-8907).
//!
//! Leaving from such a pad is seldom possible either: one has to come within 1.3 ft of it to the side (DaTeleporter::CheckPeerJoin,
//! OpenShoresMain@063e763 src/lib/atom/entities/base/dateleporter.cpp:369-429).

use crate::checks::diagnostics_collision::{live_of, told};
use crate::checks::problem::{Problem, Severity};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{CONSOLE_TRANSPORTER, STATION_TRANSPORTER};
use crate::geometry::obstruction::{is_inside_hull, obstruction_model};
use crate::geometry::state::flight_state;
use crate::geometry::voids::{void_containing, VoidKind};
use crate::model::old_plan::plan_answers_room_lookups;
use crate::model::pads::read_pads;
use crate::planned::Makers;
use crate::vec3::{add, Vec3};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

pub const PAD_NO_ROOM: &str = "transporter-pad-no-room";

/// Where a body's middle may be over its feet, by its build. A choice, wide on purpose: a pad is told of only when no room holds any of them.
const MIDDLES_FT: [f64; 5] = [2.0, 2.5, 3.0, 3.5, 4.0];
/// The middle that says whether the arriving person is in the hull: a grown human's, about.
const MIDDLE_FT: f64 = 3.0;

/// One finding for each transporter with pads that stand in no room. Doors are open and lifts at any stop, so a pad that some room holds at
/// times is passed over. A ship from the old designer finds its rooms by its plan, which isn't asked here.
pub(crate) fn pads_in_no_room(d: &Arc<Design>) -> Result<Vec<Problem>, SohError> {
    let mut out = vec![];
    let stations = live_of(d, &[STATION_TRANSPORTER, CONSOLE_TRANSPORTER]);
    if stations.is_empty() || plan_answers_room_lookups(d)? {
        return Ok(out);
    }
    for p in stations {
        let pads = read_pads(p);
        let (mut walled, mut outside): (Vec<usize>, Vec<usize>) = (vec![], vec![]);
        let mut points: Vec<Vec3> = vec![];
        'pad: for (i, pad) in pads.iter().enumerate() {
            for h in MIDDLES_FT {
                if void_containing(d, &add(pad, &[0.0, 0.0, h]), flight_state(), Some(&[VoidKind::Room]), None)?.is_some() {
                    continue 'pad;
                }
            }
            let held = is_inside_hull(&obstruction_model(d, flight_state())?, &add(pad, &[0.0, 0.0, MIDDLE_FT]))?;
            if held { &mut walled } else { &mut outside }.push(i + 1);
            points.push(*pad);
        }
        if points.is_empty() {
            continue;
        }
        let list = |of: &[usize]| format!("{} {}", if of.len() == 1 { "Pad" } else { "Pads" }, of.iter().map(usize::to_string).collect::<Vec<_>>().join(", "));
        let mut detail = format!("Transporter {} has {} of {} pads where no room is. The game doesn't look at that before it puts somebody there.", p.id, points.len(), pads.len());
        if !walled.is_empty() {
            detail += &format!(" {}: whoever arrives is stuck inside the hull.", list(&walled));
        }
        if !outside.is_empty() {
            detail += &format!(" {}: whoever arrives is left outside the ship.", list(&outside));
        }
        detail += " There is no air from the ship there, so in space a player without a closed suit suffocates.";
        out.push(told(
            PAD_NO_ROOM,
            Severity::Warning,
            format!("People who beam to transporter {} arrive outside its rooms.", p.id),
            detail,
            "Move the pads onto the floor of the transporter's room, or make the room's walkable space reach over them.",
            &[p.id],
            points,
        ));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::rooms::part_of_faces;
    use crate::format::build::box_faces;
    use crate::format::part_types::{HULL, ROOM_VOID};
    use crate::format::parts::{PartBody, PartList};
    use crate::js::map::JsMap;
    use crate::model::commands::add_part;
    use crate::model::pads::set_pads;
    use crate::model::testing::{design, plain};

    /// A hull of 40 ft each way with a room of 20 ft in its middle, its floor at 0, and a transporter with these pads.
    fn ship(pads: &[Vec3]) -> Arc<Design> {
        // Each part takes the next free id, so the hull is there before the room is made.
        let with = |d: &Arc<Design>, ty, min: Vec3, max: Vec3| add_part(d, &part_of_faces(d, ty, &box_faces(&min, &max), &JsMap::new(), Some("Pads")).unwrap()).unwrap().0;
        let d = with(&design(vec![]), HULL, [-20.0, -20.0, -15.0], [20.0, 20.0, 25.0]);
        let d = with(&d, ROOM_VOID, [-10.0, -10.0, 0.0], [10.0, 10.0, 9.0]);
        let station = plain(90, STATION_TRANSPORTER, 0x11, PartBody::Quad { mesh: box_faces(&[0.0; 3], &[1.0; 3]), suffix: [0; 29].into() });
        let station = set_pads(&Arc::new(station), pads).unwrap();
        let parts: Vec<_> = d.parts.iter().cloned().chain([station]).collect();
        d.with_parts(PartList::new(parts.into()))
    }

    #[test]
    fn pads_in_the_wall_or_outside_are_told_and_those_on_the_floor_are_not() {
        // On the floor, and sunk a foot into it: the game lifts whoever arrives onto the floor.
        assert!(pads_in_no_room(&ship(&[[0.0; 3], [3.0, 0.0, -1.0]])).unwrap().is_empty());
        let (wall, out) = ([15.0, 0.0, 0.0], [60.0, 0.0, 0.0]);
        let told = pads_in_no_room(&ship(&[[0.0; 3], wall, out])).unwrap();
        assert_eq!(told.len(), 1);
        assert_eq!(told[0].points, Some(vec![wall, out]));
        for said in ["2 of 3 pads", "Pad 2: whoever arrives is stuck", "Pad 3: whoever arrives is left outside"] {
            assert!(told[0].detail.contains(said), "{}", told[0].detail);
        }
    }
}
