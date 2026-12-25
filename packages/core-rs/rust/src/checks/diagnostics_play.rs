// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Designer diagnostics for things that pass Finalize but don't work in play (checks/diagnostics-play.ts): a hold nobody can open, a transporter
//! that isn't one or has no range, a warp drive the power plant can't keep firing, a hull door to the ground that can't be boarded or opened from
//! outside, and no Mission Status display, console or command station to show the time to arrival. Each was met on a ship built here that passed
//! every check and then failed in the game. Notes only: none blocks finalize. The sums are the game's, ported (cited at each).

// The comparisons are the original's, NaN and all.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::checks::calc::{is_solar_power_plant, CalculatedValues};
use crate::checks::data::{cid, quality_boost_f, CUBIC_FEET_PER_CUBIC_METER, U_DAYS_PER_REAL_DAY};
use crate::checks::diagnostics_collision::{live_of, once_each, told};
use crate::checks::diagnostics_door_motion::{door_motion_diagnostics, DOOR_MOTION_DIAGNOSTIC_IDS};
use crate::checks::diagnostics_inside_out::{inside_out, INSIDE_OUT};
use crate::checks::diagnostics_gear::{gear_diagnostics, GEAR_DIAGNOSTIC_IDS};
use crate::checks::diagnostics_headroom::{headroom_diagnostics, LOW_DOORWAY};
use crate::checks::diagnostics_on_edge::{on_edge, ON_EDGE};
use crate::checks::diagnostics_pads::{pads_in_no_room, PAD_NO_ROOM};
use crate::checks::diagnostics_turret::{turret_diagnostics, TURRET_DIAGNOSTIC_IDS};
use crate::checks::diagnostics_ramp::{ramp_diagnostics, RAMP_DIAGNOSTIC_IDS};
use crate::checks::diagnostics_shut_door::{shut_door_diagnostics, SHUT_DOOR_DIAGNOSTIC_IDS};
use crate::checks::diagnostics_streamline::{unstreamlined, UNSTREAMLINED};
use crate::checks::geometry_checks::number_setting;
use crate::checks::kept::{changed, Kept, WHOLE};
use crate::checks::problem::{Problem, Severity};
use crate::checks::report::ShipReport;
use crate::companion::types::DoorsAre;
use crate::companion::DesignState;
use crate::format::design::Design;
use crate::format::errors::{guarded, SohError};
use crate::format::part_types::*;
use crate::format::parts::{Part, PartBody, PartId, StateId};
use crate::format::units::FEET_PER_METER;
use crate::geometry::ground::landed_ground;
use crate::geometry::obstruction::{is_inside_hull, is_omitted, is_solid_in_model, obstruction_model, ObstructionModel};
use crate::geometry::rasterise::{part_faces, state_mesh};
use crate::geometry::state::landed_state;
use crate::geometry::voids::tie_of;
use crate::js::jsmath::{cos, hypot3, sin};
use crate::js::jsnum::{js_min, to_fixed, to_js_string};
use crate::mesh::Mesh;
use crate::model::index::Kind;
use crate::model::state_parts::{decode_door, decode_turret, TurretBody, DOOR_HULL, DOOR_HULL_LIFT, DOOR_OPEN};
use crate::planned::Makers;
use crate::rev::Rev;
use crate::vec3::{cross, dot, length_hypot, Vec3};
use std::f64::consts::PI;
use std::sync::{Arc, OnceLock};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Every id this file emits.
pub fn play_diagnostic_ids() -> &'static [&'static str] {
    static IDS: OnceLock<Vec<&str>> = OnceLock::new();
    const OWN: &[&str] = &["hold-no-access", "no-gravity", "room-named-hull", "transporter-not-working", "warp-not-sustained", "hull-door-not-boardable", "no-mission-status", "turret-view-turned", PAD_NO_ROOM, ON_EDGE, LOW_DOORWAY, UNSTREAMLINED, INSIDE_OUT];
    IDS.get_or_init(|| [OWN, RAMP_DIAGNOSTIC_IDS, SHUT_DOOR_DIAGNOSTIC_IDS, DOOR_MOTION_DIAGNOSTIC_IDS, GEAR_DIAGNOSTIC_IDS, TURRET_DIAGNOSTIC_IDS].concat())
}

/// HOLD_Hold, a room void's hold access: the low nibble of m_Access (OpenShoresMain@5972fc2 src/lib/util/audef.h:413-426).
pub const HOLD_HOLD: f64 = 6.0;
/// Warp re-fires about this often, and drops when the capacitor holds less than one firing (DaSc::CycleFTLDrive: OpenShoresMain@5972fc2
/// src/lib/atom/entities/vehicles/dasc.cpp:4258-4346).
pub const WARP_CYCLE_S: f64 = 49.0;
/// The power plant's worst skew: -25% output (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:4041-4044).
pub const WORST_SKEW_OUTPUT: f64 = 0.75;
/// The transporter station and console types.
const TRANSPORTER_TYPES: [u8; 2] = [STATION_TRANSPORTER, CONSOLE_TRANSPORTER];
/// How far above the ground a door's open state may end and still be "down to the ground" (a choice).
const REACHES_GROUND_FT: f64 = 1.5;
/// A person standing on the ground: the heights over it that must be clear, feet, body and head (a choice: the default avatar is about 6 ft tall).
/// The reach is measured from the body, 3 ft up; the game measures it from the person's location (DaSc::EnumControlPanels' sloc,
/// OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:4877), whose height over the feet isn't settled here.
const PERSON_FT: [f64; 3] = [0.5, 3.0, 5.5];
/// How far a switch may be from a standing spot on the ground and still be used: 3 m (the pathing checks' SWITCH_REACH_FT).
const SWITCH_REACH_FT: f64 = 3.0 * FEET_PER_METER;

/// CID_Warp1FTLDriveModule to CID_Warp9FTLDriveModule (OpenShoresMain@5972fc2 src/lib/global/world/dbcommodity.h:459, 775-782).
fn is_warp(module: u16) -> bool {
    module == cid::WARP1_FTL_DRIVE_MODULE || (cid::WARP2_FTL_DRIVE_MODULE..=cid::WARP9_FTL_DRIVE_MODULE).contains(&module)
}

/// The parts that show the time to arrival to someone besides the pilot (see 5. below): every console, part types 30-39, and the Command Station. The
/// nine consoles other than the Command Console show it on their lower screen; the command seat's sidebar, the player's object-interaction menu, brings
/// up any crewed station's display, the helm's among them, which shows it (per the owner, from play, with a screenshot of the sidebar at a Command
/// Station). The Command Station counts as a command seat with it (AuStation::IsCommand, OpenShoresMain@5972fc2
/// src/lib/data/designs/austation.h:141-146; the captain's switch to another station's mode takes either, OpenShoresMain@5972fc2
/// src/lib/atom/entities/actors/daperson.cpp:7083-7093); that its operator can use every manned station is per the owner.
fn shows_ete(ty: u8) -> bool {
    ty == STATION_COMMAND || (CONSOLE_COMMAND..=CONSOLE_TRANSPORTER).contains(&ty)
}

fn f1(x: f64) -> String {
    to_fixed(x, 1)
}

fn at(p: &Vec3) -> String {
    format!("({}, {}, {})", f1(p[0]), f1(p[1]), f1(p[2]))
}

/// The lowest corner of a mesh; Infinity with none.
fn lowest(m: &Mesh) -> f64 {
    m.shape.pos.view().iter().fold(f64::INFINITY, |z, p| js_min(z, p[2]))
}

/// The middle of a part's faces (state 0 for a state part); None when it has none.
pub(crate) fn middle_of(p: &Part) -> Option<Vec3> {
    let points = part_faces(p).or_else(|| state_mesh(p, StateId(0)))?.shape.pos.view().iter();
    let n = points.len();
    (n > 0).then(|| std::array::from_fn(|k| points.clone().fold(0.0, |a, q| a + q[k]) / n as f64))
}

/// The points that mark some parts (every designer problem names parts and has points).
fn marks<'a>(parts: impl IntoIterator<Item = &'a Arc<Part>>) -> Vec<Vec3> {
    parts.into_iter().filter_map(|p| middle_of(p)).collect()
}

fn ids_of(parts: &[&Arc<Part>]) -> Vec<PartId> {
    parts.iter().map(|p| p.id).collect()
}

fn live_part(d: &Design, id: PartId) -> Option<&Arc<Part>> {
    d.parts.held(id).filter(|p| !is_omitted(p))
}

/// One firing of an FTL drive at a setting: AuScReport::PowerNeededToEngageFTLDrive (OpenShoresMain@5972fc2
/// src/lib/data/designs/auscreport.cpp:4591-4616) over AuScDesign::PowerNeededToEngageFTLDrive (OpenShoresMain@5972fc2
/// src/lib/data/designs/auscdesign.cpp:2720-2724): (units to engage / 256 - 0.5) x (2 x setting + 1) / the drive's quality boost; a warp drive's
/// setting 0 costs as a wormhole drive's firing.
pub fn warp_firing(units_to_engage_cu_ft: f64, setting: f64, boost: f64) -> f64 {
    (-0.5 + units_to_engage_cu_ft / 256.0) * (setting * 2.0 + 1.0) / boost
}

/// What a warp cycle puts back, and the draw that goes on all the while (warp_recharge).
#[derive(Clone)]
pub struct WarpRecharge {
    pub recharge: f64,
    pub standing: f64,
}

/// What one warp cycle puts back in the capacitor: the plant's output a second (CalcFuelBurnRate, OpenShoresMain@5972fc2
/// src/lib/data/designs/auscreport.cpp:5079-5089, times PowerPerFuel 10, OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.h:771-774) at the worst
/// skew, less the standing draw (CalcPowerUsageIdling with shields, 5134-5147, and each FTL drive idling, FTLDrivePowerRate 4479-4486), over
/// WARP_CYCLE_S seconds. A solar array power plant charges the capacitor by SolarArrayOutput scaled by the sunlight, with no skew
/// (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:3992-4002), and the sunlight is 0 while any FTL drive is hot
/// (DaSc::SolarArraySunlight, OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:3924-3934, asks DaSc::IsAnyFTLDriveHot, 6658-6668, which is
/// any DaSc::IsFTLDriveHot, 6823-6836). A warping drive stays between FTL_COMMIT_ChargedBegin and ChargedEnd: CycleFTLDrive re-engages it at ChargedEnd
/// without moving the commit on (4309-4315), and ReengageFTLDrive sets it back to ChargedBegin (4754). So during warp a solar plant puts nothing back,
/// and the capacitor alone pays for each firing and the standing draw.
pub fn warp_recharge(r: &ShipReport, c: &CalculatedValues) -> WarpRecharge {
    let ftl_idle = r.ftl_drives.values().fold(0.0, |n, f| n + (f.volume * CUBIC_FEET_PER_CUBIC_METER / 256.0) * U_DAYS_PER_REAL_DAY / (24.0 * 3600.0));
    let standing = c.idle_power_with_shields + ftl_idle;
    let output = if is_solar_power_plant(r) { 0.0 } else { c.fuel_burn_rate * 10.0 * WORST_SKEW_OUTPUT };
    WarpRecharge { recharge: (output - standing) * WARP_CYCLE_S, standing }
}

/// The hold note alone (play diagnostic 1): hold volume and no room void with Hold access. The one play diagnostic a volume change can start or clear
/// without moving a part (a module swap changes no hold volume), so a what-if can run it without the rest.
///
/// The hold opens only to a player standing in a room void with Hold access (the low nibble of m_Access, AuScParts::RoomVoidHoldAccess,
/// OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:6109; DaSc::InsideRoomType, OpenShoresMain@5972fc2
/// src/lib/atom/entities/vehicles/dasc.cpp:6268-6369, hold access at 6313; the access window, OpenShoresMain@5972fc2
/// src/lib/client/inventory/auaccesshold.cpp:259-261). A Vehicle Bay room opens the garage, which shows only garage items (OpenShoresMain@5972fc2
/// src/lib/client/inventory/auaccesshold.cpp:292-293, 505-508), so it doesn't count.
pub fn hold_access_note(d: &Arc<Design>, r: &ShipReport) -> Result<Option<Problem>, SohError> {
    if !(r.hold_volume > 0.0) {
        return Ok(None);
    }
    let rooms = live_of(d, &[ROOM_VOID]);
    if rooms.iter().any(|v| number_setting(v, "access").unwrap_or(0.0) % 16.0 == HOLD_HOLD) {
        return Ok(None);
    }
    let marked = if rooms.is_empty() { live_of(d, &[HULL]) } else { rooms };
    let points = marks(marked.iter().copied());
    Ok((!points.is_empty()).then(|| {
        told(
            "hold-no-access",
            Severity::Note,
            "No room void gives access to the hold.".to_owned(),
            format!(
                "The ship has {} m³ of hold, but a player can open the hold only while standing in a room void whose access is Hold, and no room void is set to Hold.",
                f1(r.hold_volume)
            ),
            "Set the access of a room void the crew can walk into (a cabin, lobby or cargo room) to Hold.",
            &once_each(ids_of(&marked)),
            points,
        )
    }))
}

/// Life support without gravity: aboard, nothing falls to the floor unless the ship is in an atmosphere or inside a ship that has gravity
/// (DaSc::Gravity, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:5620-5641).
fn no_gravity(d: &Arc<Design>, r: &ShipReport) -> Result<Option<Problem>, SohError> {
    let rooms = live_of(d, &[ROOM_VOID]);
    if !(r.life_support.volume > 0.0) || r.life_support.module == cid::LIFE_SUPPORT_GRAVITY_MODULE || rooms.is_empty() {
        return Ok(None);
    }
    Ok(Some(told(
        "no-gravity",
        Severity::Note,
        "Everyone aboard floats in space.".to_owned(),
        "The ship's life support module gives no gravity, so people aboard have weight only while the ship is in an atmosphere, or inside another ship with gravity. In space they drift off the floor, and crew can't climb a walk path.".to_owned(),
        "Set the life support module to the one with gravity, unless the ship is meant to be weightless.",
        &[],
        vec![],
    )))
}

/// A room called "Hull": the game leaves that name out of its list of rooms (AuScParts::ListRoomNames, OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:7266-7279), and Go to Room picks from the list (src/lib/client/navigation/augotoroom.cpp:45, 125).
fn room_named_hull(d: &Design) -> Option<Problem> {
    let named: Vec<&Arc<Part>> = live_of(d, &[ROOM_VOID]).into_iter().filter(|p| p.header.group.as_deref().is_some_and(|g| String::from_utf16_lossy(g) == "Hull")).collect();
    (!named.is_empty()).then(|| {
        told(
            "room-named-hull",
            Severity::Note,
            "A room is named \"Hull\".".to_owned(),
            "The game keeps that name for the hull's own parts, so it leaves this room out of its list of rooms, and nobody can be sent to it by name.".to_owned(),
            "Give the room another name.",
            &once_each(ids_of(&named)),
            marks(named.iter().copied()),
        )
    })
}

/// The play diagnostics for one spacecraft.
pub fn play_diagnostics(d: &Arc<Design>, r: &ShipReport, c: &CalculatedValues) -> Result<Vec<Problem>, SohError> {
    // 1. Hold volume and no room void with Hold access.
    let mut out: Vec<Problem> = hold_access_note(d, r)?.into_iter().collect();
    out.extend(no_gravity(d, r)?);
    out.extend(room_named_hull(d));
    // 2. Transporters without a module, pads or range.
    transporter_notes(d, r, c, &mut out);
    // Their pads where no room is (diagnostics_pads.rs).
    out.extend(pads_in_no_room(d)?);
    // Berths, posts, consoles, parking spots and launchers on edge in the floor (diagnostics_on_edge.rs).
    out.extend(on_edge(d)?);
    // 3. Warp the power plant can't sustain.
    warp_notes(d, r, c, &mut out);
    // 4. Hull doors whose open state reaches the ground.
    // The ground under the landed ship: the lowest point of the hull and the extended gear (geometry/ground.rs).
    let ground = landed_ground(d)?;
    if let Some(ground) = ground {
        out.extend(hull_door_notes(d, ground)?);
    }
    // 5. No Mission Status display, console or command station showing the time to arrival (ETE).
    out.extend(ete_note(d));
    // 6. Ramps: what the game does to a person walking up a hull door's ramp from the ground (diagnostics_ramp.rs).
    if let Some(ground) = ground {
        out.extend(ramp_diagnostics(d, ground)?);
    }
    // 7. A void tied to a door's Closed state that lets a person walk through the shut door (diagnostics_shut_door.rs).
    out.extend(shut_door_diagnostics(d)?);
    // 8. How each door moves and where it stands: empty and missing states, leaves out of their wall or in the way, uncut walls, size and switches
    // (diagnostics_door_motion.rs).
    out.extend(door_motion_diagnostics(d)?);
    // 9. A turret whose gunner's view is turned over against its base.
    out.extend(turret_view_turned(d)?);
    // Turrets nobody can man, with a piece out, with points that say nothing, or with frames nobody sees (diagnostics_turret.rs).
    out.extend(turret_diagnostics(d)?);
    // 10. Landing gear, landed and flying: what the ship stands on, what gear goes through, blocks and covers, and how it is stored (diagnostics_gear.rs).
    out.extend(gear_diagnostics(d)?);
    // 11. Doorways whose head cuts into what a walking person sees (diagnostics_headroom.rs).
    out.extend(headroom_diagnostics(d)?);
    // 12. A hull that dense air crushes (diagnostics_streamline.rs).
    out.extend(unstreamlined(d)?);
    // 13. Closed pieces of Hull and Mesh parts turned inside out (diagnostics_inside_out.rs).
    out.extend(inside_out(d));
    Ok(out)
}

/// Transporters: a station of a transporter type whose module isn't a transporter (it reports as a crew station, OpenShoresMain@5972fc2
/// src/lib/data/designs/auscdesign.cpp:2084-2094), one without pads (m_PadLocs, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16734), and
/// range: the smaller of the sensor range and the transporter's nominal range (DaVessel::TransporterRange, OpenShoresMain@5972fc2
/// src/lib/atom/entities/vehicles/davessel.h:4825-4833), so no sensors means no range.
fn transporter_notes(d: &Design, r: &ShipReport, c: &CalculatedValues, out: &mut Vec<Problem>) {
    let blind = !(c.sensor_range > 0.0);
    let stations = live_of(d, &TRANSPORTER_TYPES);
    for p in &stations {
        let mut why = vec![];
        match r.transporters.get(&p.id) {
            None => why.push(format!(
                "its module ({}) isn't a transporter module, so the game counts it as an ordinary crew station and says the ship has no transporter",
                to_js_string(number_setting(p, "module").unwrap_or(0.0))
            )),
            Some(t) => {
                if t.pads == 0.0 {
                    why.push("it has no pad locations, so nothing can be sent or received".to_owned());
                }
                if blind {
                    why.push("the ship has no sensor range (sensor volume and a sensor station), and a transporter reaches no further than the sensors".to_owned());
                }
            }
        }
        if !why.is_empty() {
            out.push(told(
                "transporter-not-working",
                Severity::Note,
                format!("Transporter {} won't work in play.", p.id),
                format!("Transporter {}: {}.", p.id, why.join("; ")),
                "Give the station a transporter module (Personnel or Vehicle Transporter), pad locations on the pad, and the ship sensor volume with a sensor station.",
                &[p.id],
                vec![middle_of(p).unwrap_or([0.0; 3])],
            ));
        }
    }
    if !r.transporters.is_empty() && blind && stations.is_empty() {
        let ids: Vec<PartId> = r.transporters.keys().copied().collect();
        out.push(told(
            "transporter-not-working",
            Severity::Note,
            "The transporter has no range.".to_owned(),
            "A transporter reaches no further than the sensors, and the ship has no sensor range.".to_owned(),
            "Give the ship sensor volume and a sensor station.",
            &ids,
            marks(d.parts.iter().filter(|p| r.transporters.contains_key(&p.id) && live_part(d, p.id).is_some_and(|q| q.rev == p.rev))),
        ));
    }
}

/// Warp the power plant can't sustain: each cycle's recharge at the worst skew must cover one firing at setting 0 at the drive's own quality, and the
/// capacitor must hold one.
fn warp_notes(d: &Design, r: &ShipReport, c: &CalculatedValues, out: &mut Vec<Problem>) {
    let WarpRecharge { recharge, standing } = warp_recharge(r, c);
    let solar = is_solar_power_plant(r);
    for (id, f) in r.ftl_drives.iter().filter(|x| is_warp(x.1.module)) {
        let firing = warp_firing(c.ftl_drive_units_to_engage, 0.0, quality_boost_f(f.quality));
        let short = recharge < firing;
        if !short && !(c.capacitor_max < firing) {
            continue;
        }
        let (holds, draw) = (f1(c.capacitor_max), to_fixed(standing, 4));
        let plant = if solar {
            format!(
                "the capacitor holds {holds}. A solar array makes no power while a warp drive is firing, so the capacitor also pays a standing draw of {draw} a second, {} a cycle. ",
                f1(-recharge)
            )
        } else {
            format!("the capacitor holds {holds}, and the power plant puts back {} a cycle at its worst output (75%) after a standing draw of {draw} a second. ", f1(recharge))
        };
        let fix = match (short, solar) {
            (false, _) => "Give the capacitor more volume, or raise its quality.",
            (true, true) => "Warp lasts only as long as the capacitor. Give the capacitor more volume to stay in warp longer, or use a hydrogen power plant.",
            // A plant's output takes no quality (OpenShoresMain@063e763 src/lib/data/designs/auscreport.cpp:5086-5103).
            (true, false) => "Give the power plant more volume, or cut the standing draw (shields, sensors, maneuver).",
        };
        out.push(told(
            "warp-not-sustained",
            Severity::Note,
            format!("Warp drive {id} will drop out of warp: the {} can't keep it firing.", if short { "power plant" } else { "capacitor" }),
            format!(
                "Warp re-fires about every {WARP_CYCLE_S} s and drops when the capacitor holds less than one firing. One firing at setting 0 costs {}; \
                 {plant}Higher warp settings cost 3, 5, 7... times as much.",
                f1(firing)
            ),
            fix,
            &[*id],
            marks(live_part(d, *id)),
        ));
    }
}

/// The kinds the hull door notes don't read (as diagnostics_ramp.rs).
const NOT_READ: [Kind; 7] = [Kind::Mesh, Kind::Path, Kind::Station, Kind::Crew, Kind::Turret, Kind::Light, Kind::Other];

/// Whether a door's open state ends at the ground.
fn opens_to_ground(door: &Part, ground: f64) -> bool {
    state_mesh(door, DOOR_OPEN).is_some_and(|m| m.faces() > 0 && lowest(m) <= ground + REACHES_GROUND_FT)
}

/// The hull doors that open down to the ground.
pub(crate) fn ground_doors(d: &Arc<Design>) -> Result<Vec<PartId>, SohError> {
    let Some(ground) = landed_ground(d)? else { return Ok(vec![]) };
    let mut out = vec![];
    for door in live_of(d, &[DOOR]) {
        if matches!(door.body, PartBody::State(_)) && opens_to_ground(door, ground) && guarded(|| decode_door(door).map(|b| matches!(b.access, DOOR_HULL | DOOR_HULL_LIFT)), false)? {
            out.push(door.id);
        }
    }
    Ok(out)
}

/// Hull doors whose open state reaches the ground: boarding needs a room void tied to the door's Open state down the ramp (a walker joins the ship only
/// where IsInsideHull holds: DaSc::CheckPeerJoin and IsInOrOnHull, OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:1755-1813, 6866, and
/// OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5125), and a switch outside that can be reached from the ground.
fn hull_door_notes(d: &Arc<Design>, ground: f64) -> Result<Vec<Problem>, SohError> {
    static KEPT: Kept<Arc<[Problem]>, (Rev, u64)> = Kept::new(4);
    let notes = KEPT.get_or((WHOLE, ground.to_bits()), changed(d, &NOT_READ), || {
        let mut out = vec![];
        let mut models = None;
        let rooms = live_of(d, &[ROOM_VOID]);
        for door in live_of(d, &[DOOR]) {
            if !matches!(door.body, PartBody::State(_)) {
                continue;
            }
            let Some(switches) = guarded(|| decode_door(door).map(|b| matches!(b.access, DOOR_HULL | DOOR_HULL_LIFT).then_some(b.switches)), None)? else { continue };
            if !opens_to_ground(door, ground) {
                continue;
            }
            let models = match &models {
                Some(m) => m,
                None => &*models.insert(Landed::new(d, ground)?),
            };
            let tied = |v: &&&Arc<Part>| tie_of(v) == (door.id, DOOR_OPEN) && part_faces(v).is_some_and(|m| m.faces() > 0 && lowest(m) <= ground + REACHES_GROUND_FT + 3.0);
            let boarding: Vec<PartId> = rooms.iter().filter(tied).map(|v| v.id).collect();
            let switches: Vec<Vec3> = switches.iter().flatten().copied().collect();
            out.extend(hull_door_note(door, boarding, switches, models)?);
        }
        Ok(out.into())
    })?;
    Ok(notes.to_vec())
}

fn hull_door_note(door: &Part, boarding: Vec<PartId>, switches: Vec<Vec3>, landed: &Landed) -> Result<Option<Problem>, SohError> {
    let id = door.id;
    let mut why = vec![];
    if boarding.is_empty() {
        why.push("no room void tied to its Open state runs down to the ground, so a walker coming up from outside never joins the ship (only inside a room void or the hull with no hull void is a walker aboard)".to_owned());
    }
    let mut usable = false;
    for sw in &switches {
        usable = usable || landed.reaches(sw)?;
    }
    if !usable {
        why.push(if switches.is_empty() {
            "it has no switches".to_owned()
        } else {
            let places = switches.iter().map(at).collect::<Vec<_>>().join(", ");
            format!("neither of its switches ({places}) is within 3 m of open ground a person can stand on, door open or shut, so it can't be opened from outside")
        });
    }
    Ok((!why.is_empty()).then(|| {
        told(
            "hull-door-not-boardable",
            Severity::Note,
            format!("Hull door {id} opens to the ground but can't be used from it."),
            format!("Hull door {id}: {}.", why.join("; ")),
            "Run a room void tied to the door's Open state down the ramp to the ground, with a barrier tied the same way as its floor; put a door switch at hand height on open ground beside the ramp.",
            &once_each([id].into_iter().chain(boarding)),
            if switches.is_empty() { middle_of(door).into_iter().collect() } else { switches },
        )
    }))
}

/// The landed ship, its doors open and shut.
struct Landed {
    ground: f64,
    open: Option<ObstructionModel>,
    shut: Option<ObstructionModel>,
}

impl Landed {
    fn new(d: &Arc<Design>, ground: f64) -> Result<Landed, SohError> {
        let model = |s: &DesignState| guarded(|| obstruction_model(d, s).map(Some), None);
        Ok(Landed { ground, open: model(landed_state())?, shut: model(&DesignState { doors: DoorsAre::Closed, ..*landed_state() })? })
    }

    /// Whether a switch can be used from the ground. A switch is used from within 3 m of it (DaSc::EnumControlPanels, OpenShoresMain@5972fc2
    /// src/lib/atom/entities/vehicles/dasc.cpp:4905, 4927). From the ground: some spot on open ground (body center 3 ft over it, a choice) within that
    /// reach, solid neither with the door open nor shut, and outside the hull.
    fn reaches(&self, sw: &Vec3) -> Result<bool, SohError> {
        let mut r = 0.0;
        while r <= SWITCH_REACH_FT {
            for k in 0..if r == 0.0 { 1 } else { 16 } {
                let a = (f64::from(k) / 16.0) * 2.0 * PI;
                let spot = [sw[0] + r * cos(a), sw[1] + r * sin(a), self.ground + 3.0];
                if hypot3(spot[0] - sw[0], spot[1] - sw[1], spot[2] - sw[2]) < SWITCH_REACH_FT && self.stands(&spot)? {
                    return Ok(true);
                }
            }
            r += 1.5;
        }
        Ok(false)
    }

    /// Whether a person can stand at a spot: feet, body and head clear (PERSON_FT), outside the hull, door open or shut.
    fn stands(&self, spot: &Vec3) -> Result<bool, SohError> {
        let body = PERSON_FT.map(|h| [spot[0], spot[1], self.ground + h]);
        for q in &body {
            if let Some(m) = &self.shut {
                if guarded(|| is_inside_hull(m, q), true)? {
                    return Ok(false);
                }
            }
        }
        for m in [&self.open, &self.shut].into_iter().flatten() {
            for q in &body {
                if guarded(|| is_solid_in_model(m, q), true)? {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }
}

/// No Mission Status display, console or command station showing the time to arrival (ETE). Where the game shows it (src/lib/atom/entities/vehicles/dasc.cpp,
/// src/lib/atom/parts):
/// - a Mission Status display (DaSc::AnimateMissionStatus, OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:15196-15230);
/// - the small lower screen of a console (DpConsole::AnimateDeviceObjects, OpenShoresMain@5972fc2 src/lib/atom/parts/dpconsole.cpp:440-469, drawn by
///   RenderConsole, OpenShoresMain@5972fc2 src/lib/atom/parts/dpconsole.cpp:118-122): every console type's own view calls it (OpenShoresMain@5972fc2
///   src/lib/atom/parts/dpconsolehelm.cpp:39 and alike for engineer, fire control, medic, navigator, power, sensor, shield and transporter), and
///   unmanned consoles draw it too (dasc.cpp 2988-3003, 8878-9101). The Command Console's own model is just a chair (OpenShoresMain@5972fc2
///   src/lib/atom/entities/actors/dacreature.cpp:1714-1727; OpenShoresMain@5972fc2 src/lib/atom/parts/dpconsoleempty.cpp:51-54);
/// - from a command seat (the Command Console or a Command Station, shows_ete), the object-interaction sidebar, which brings up any crewed station's
///   display; the helm's display shows the time to arrival (per the owner, from play);
/// - the pilot's HUD at the helm (OpenShoresMain@5972fc2 src/lib/atom/entities/actors/daperson.cpp:3158-3166; DpStationHelm::RenderHud,
///   OpenShoresMain@5972fc2 src/lib/atom/parts/dpstationhelm.cpp:2449-2455).
fn ete_note(d: &Design) -> Option<Problem> {
    let index = d.parts.index();
    if (0..=u8::MAX).any(|t| (t == STATUS_MISSION || shows_ete(t)) && !index.of_type(t).is_empty()) {
        return None;
    }
    // The first helm (lowest id), where the display would be read from. It names the hull (it is about the ship, not one station) and marks the helm.
    let helm = live_of(d, &[STATION_HELM, CONSOLE_HELM]).into_iter().min_by_key(|p| p.id)?;
    let hull = live_of(d, &[HULL]).into_iter().min_by_key(|p| p.id)?;
    Some(told(
        "no-mission-status",
        Severity::Note,
        "Only the pilot sees the time to arrival.".to_owned(),
        "There's no Mission Status display and no console or command station, so only the pilot sees the time to arrival, \
         on the helm's HUD. A Mission Status display shows it, and so does every other console's lower screen; from a command \
         seat, the sidebar brings up the helm's display, which shows it too."
            .to_owned(),
        "Add a Mission Status display where the command seat can see it, or a console.",
        &[hull.id],
        vec![middle_of(helm)?],
    ))
}

// ------------------------------------------------------------------ turrets

/// Below this, a vector counts as zero (the turret's axes and firing direction are unit length in a sound file).
const ALONG: f64 = 1e-6;
/// AuScTurret::Gun, the gun that tilts (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:10018-10021).
const TURRET_GUN_STATE: StateId = StateId(1);

/// The gunner's up as the game draws the view and aims, -firing direction × gun axis (AuScTurret::TurretSightMatrix, OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:21401-21422), against the base axis; None when the turret has no up (its gun axis along its barrel) or a zero base
/// axis.
pub fn turret_view_against_base(t: &TurretBody) -> Option<f64> {
    let up = cross(&t.gun_emit_vec.map(|x| -x), &t.gun_axis);
    let (lu, lb) = (length_hypot(&up), length_hypot(&t.base_axis));
    let (le, lg) = (length_hypot(&t.gun_emit_vec), length_hypot(&t.gun_axis));
    if !(lu > ALONG * le * lg) || !(lb > ALONG) || !lu.is_finite() || !lb.is_finite() {
        return None;
    }
    Some(dot(&up, &t.base_axis) / (lu * lb))
}

/// Turrets whose gunner's up and base axis point opposite ways, which is what the game's Symmetrical Copy leaves: it mirrors a turret through its plain
/// Transform (AuDesign::PartsCopySymmetrical, OpenShoresMain@063e763 src/lib/data/designs/audesign.cpp:1399-1431; AuScTurret::Transform,
/// OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:20895-20910), which turns the view's up over (model/transform.rs says why). By the source, a
/// crew gunner then turns the base away from its target. It works out the turn as the target's angle around the gunner's up (AuScTurret::TurretAimMatrix,
/// whose y axis is that up, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:21424-21443; OpenShoresMain@063e763
/// src/lib/atom/entities/actors/dasentient.cpp:4744-4777), and asks for that turn (DaSentient::MoveInDirection, OpenShoresMain@063e763
/// src/lib/atom/entities/actors/dasentient.cpp:4367 and 4786-4787). Its turn is the base's rotation about the base axis (OpenShoresMain@063e763
/// src/lib/atom/entities/actors/dasentient.cpp:4748; AuScTurret::TurretBaseMatrix, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:21383-21389).
/// With the up against the base axis, each turn goes the other way. It fires only while the turn it asks for is under 5 - Rank degrees
/// (OpenShoresMain@063e763 src/lib/atom/entities/actors/dasentient.cpp:4788-4789). The gun's own elevation stays right: it is worked out and applied about
/// the same gun axis. The player's view is TurretSightMatrix's (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:21401-21422) at the same base
/// rotation (OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:3405-3409), so it is upside down and swings the other way to a turn key.
/// The base and gun limits play no part: the game loads, saves, copies and compares them, and nothing in play reads them (OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:20729-20870, and no use outside auscparts.cpp and auscparts.h). A turret hung under the belly by a turn has its up
/// and base axis turned together, so it gets no note; nor does a turret with no up. Only a turret with a Gun shape is noted: one built all in its Base shape
/// is decor, such as a figure standing inside the ship, and has no gun whose view matters. Read from the source and not yet tried in the game. Its repair is
/// build/repairs.rs's turn-turret-view.
pub fn turret_view_turned(d: &Arc<Design>) -> Result<Vec<Problem>, SohError> {
    let mut out = vec![];
    for p in live_of(d, &[TURRET]) {
        if state_mesh(p, TURRET_GUN_STATE).is_none_or(|m| m.faces() == 0) {
            continue;
        }
        let Some(t) = guarded(|| decode_turret(p).map(Some), None)? else { continue };
        if !turret_view_against_base(t).is_some_and(|along| along < -ALONG) {
            continue;
        }
        // Draft for the owner's text pass: title, detail and fix.
        out.push(told(
            "turret-view-turned",
            Severity::Note,
            format!("Turret {}'s gunner sees the ship upside down.", p.id),
            format!(
                "The view from turret {} is turned over against its base. The game's Symmetrical Copy leaves a mirrored turret this way. \
                 By the game's source, its gunner's view then swings the opposite way to the turn key they press, and a crew gunner turns the base away from its target instead of toward it. \
                 This comes from reading the source and has not been tried in the game yet.",
                p.id
            ),
            "Use the repair. It turns the gun axis over and swaps the base's limits, so the turret ends up as Drydock's own mirror would have made it.",
            &[p.id],
            vec![t.gun_pivot],
        ));
    }
    Ok(out)
}
