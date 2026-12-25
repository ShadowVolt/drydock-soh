// SPDX-License-Identifier: MIT
//! Unit 3A-4's bindings (see harness.rs): combat, a fight, a turret's shots, the crew's roles, and the report's text.

use super::Bindings;
use super::format::{at, field, float, map, Res};
use super::model::turret_of;
use crate::api::plain_out::{arg, plain, plain_names, Plain};
use super::num as number;
use super::u3a1::names;
use crate::checks::combat as cb;
use crate::checks::crew_roles as ro;
use crate::checks::display as di;
use crate::checks::fight as fi;
use crate::checks::report_text as rt;
use crate::checks::turret_fire as tf;
use crate::format::view;
use crate::ops::Ops;
use crate::wire::Value;
use std::sync::Arc;

plain_names!(
    cb::CombatValuesHitsKey, ro::CrewJob, ro::CrewRolesTransporterNeed, ro::CrewRolesBerthsKey, fi::LeftOutEffect, rt::ReportSection, rt::ReportLineTone, rt::ReportLineFrom,
    tf::ShotResult,
);
plain! {
    cb::DamageRange { name, min, max, radius_m, all_min, all_max }
    cb::BayFigures { part, module, count, range_m, shots, rounds, harvest[?], tractor[?] }
    cb::BayFiguresHarvest { units, at_m }
    cb::BayFiguresTractor { force_ms2 }
    cb::CombatValues {
        armor_level, absorb, block, framework_share, hits, shield_per_side, warp_signature_pc, capacitor_fill_sec, teu, cryo_berths, bays, turrets, not_computed
    }
    cb::CombatValuesTurret { part, module, range_m, rounds }
    ro::CrewRow { job, part, name, room, module, problems }
    ro::CrewRoles { rows, missing, flies_itself, officer, bays, transporter, berths, life_support_for, doors }
    ro::CrewRolesOfficer { seats, berths, ready }
    ro::CrewRolesBays { crewed, of }
    ro::CrewRolesTransporter { pads, range_m, needs }
    di::DisplayedValue { key, label, text, source }
    fi::Target { hull, hull_q, armor_level, structure, systems, shield, shield_q, side_units, radius_ft }
    fi::Volley { round, quality, count, range_m, power_per_volley }
    fi::Rolls { crit, crit2, damage, damage2 }
    fi::Side { units, down }
    fi::Hit { shield, armor, damage, crits, to_hull, to_systems, side }
    fi::Die { faces, mod_ }
    fi::BayVolley { part, round, quality, count, range_m, power_per_volley }
    fi::Attacker { volleys, capacitor, spare_per_second, sensor_q, no_power }
    fi::FightSetup { distance, speed_ms, rounds, rounds_q, seed, fights }
    fi::Spread { half, most, unfinished }
    fi::LeftOut { text, effect }
    fi::FightEstimate { shield_down, destroyed, seconds, hit_chance, direct, left, idle_bays, cant_estimate }
    fi::FightEstimateDirect { bay, round, on_shield, on_hull }
    fi::DamageDice { first, second }
    rt::ReportLine { key, text, indent, tone[?], from }
    rt::ReportLinesResult { section, lines }
    tf::Pose { turn, tilt }
    tf::TurretFacts { part, module, range_m, view_upside_down, problem }
    tf::Shot { from, dir, result, part, at, through_mesh }
    tf::Aim { pose, miss_ft, in_tilt }
    tf::Muzzle { at, dir }
}

fn num(x: f64) -> Res<Value> {
    Ok(Value::Num(x))
}
/// A side of a fight, or why it can't be worked out: `{ cantEstimate }`.
fn side<T: Plain>(x: &fi::Read<T>) -> Value {
    match x {
        Ok(x) => x.out(),
        Err(why) => view::object([("cantEstimate", why.out())]),
    }
}

/// What checks/index.ts gives on from the other files, each by the op it has there. This unit's bindings come last of the four.
const PASSED_ON: &[(&str, &str)] = &[
    ("h:index.checkDelta", "h:delta.checkDelta"),
    ("h:index.problemKey", "h:delta.problemKey"),
    ("h:index.calculate", "h:calc.calculate"),
    ("h:index.combatReport", "h:combat.combatReport"),
    ("h:index.displayCalculated", "h:display.displayCalculated"),
    ("h:index.fround", "h:calc.fround"),
    ("h:index.EXAMPLE_ROUNDS", "h:modules.EXAMPLE_ROUNDS"),
    ("h:index.moduleInfo", "h:modules.moduleInfo"),
    ("h:index.MODULES", "h:modules.MODULES"),
    ("h:index.modulesFor", "h:modules.modulesFor"),
    ("h:index.buildShipReport", "h:report.buildShipReport"),
    ("h:index.countingStation", "h:report.countingStation"),
    ("h:index.doorFacts", "h:report.doorFacts"),
    ("h:index.CREW_JOBS", "h:crew-roles.CREW_JOBS"),
    ("h:index.crewRoles", "h:crew-roles.crewRoles"),
    ("h:index.FLIGHT_JOBS", "h:crew-roles.FLIGHT_JOBS"),
    ("h:index.turretViewTurned", "h:diagnostics-play.turretViewTurned"),
    ("h:index.qualityGap", "h:report-text.qualityGap"),
    ("h:index.reportLines", "h:report-text.reportLines"),
    ("h:index.checkShipParts", "h:ship-parts.checkShipParts"),
    ("h:index.PROBLEM_IDS", "h:catalogue.PROBLEM_IDS"),
    ("h:index.REPAIR_FOR", "h:catalogue.REPAIR_FOR"),
    ("h:index.allocatedTotal", "h:volumes.allocatedTotal"),
    ("h:index.allocations", "h:volumes.allocations"),
    ("h:index.fitToHull", "h:volumes.fitToHull"),
    ("h:index.rebalance", "h:volumes.rebalance"),
    ("h:index.volumesOverHull", "h:volumes.volumesOverHull"),
    ("h:index.COLLISION_DIAGNOSTIC_IDS", "h:diagnostics-collision.COLLISION_DIAGNOSTIC_IDS"),
    ("h:index.collisionDiagnostics", "h:diagnostics-collision.collisionDiagnostics"),
    ("h:index.roomVoidSamples", "h:diagnostics-collision.roomVoidSamples"),
    ("h:index.SAMPLE_CAP", "h:diagnostics-collision.SAMPLE_CAP"),
    ("h:index.shellGaps", "h:diagnostics-collision.shellGaps"),
    ("h:index.voidShape", "h:diagnostics-collision.voidShape"),
    ("h:index.COVER_TRIES", "h:diagnostics-pathing.COVER_TRIES"),
    ("h:index.HEADROOM_VOID_FT", "h:diagnostics-pathing.HEADROOM_VOID_FT"),
    ("h:index.NEAR_MISS_FT", "h:diagnostics-pathing.NEAR_MISS_FT"),
    ("h:index.PATHING_DIAGNOSTIC_IDS", "h:diagnostics-pathing.PATHING_DIAGNOSTIC_IDS"),
    ("h:index.pathingDiagnostics", "h:diagnostics-pathing.pathingDiagnostics"),
    ("h:index.isSeatedPosture", "h:operators.isSeatedPosture"),
    ("h:index.OPERATOR_NOTE_IDS", "h:operators.OPERATOR_NOTE_IDS"),
    ("h:index.operatorNotes", "h:operators.operatorNotes"),
    ("h:index.SEAT_HEIGHT_FT", "h:operators.SEAT_HEIGHT_FT"),
    ("h:index.TEXTURE_DIAGNOSTIC_IDS", "h:textures.TEXTURE_DIAGNOSTIC_IDS"),
    ("h:index.textureDiagnostics", "h:textures.textureDiagnostics"),
    ("h:index.PLAY_DIAGNOSTIC_IDS", "h:diagnostics-play.PLAY_DIAGNOSTIC_IDS"),
    ("h:index.playDiagnostics", "h:diagnostics-play.playDiagnostics"),
    ("h:index.warpFiring", "h:diagnostics-play.warpFiring"),
    ("h:index.warpRecharge", "h:diagnostics-play.warpRecharge"),
    ("h:index.SHAPE_DIAGNOSTIC_IDS", "h:diagnostics-shape.SHAPE_DIAGNOSTIC_IDS"),
    ("h:index.shapeDiagnostics", "h:diagnostics-shape.shapeDiagnostics"),
    ("h:index.SLIVER_ALTITUDE_FT", "h:diagnostics-shape.SLIVER_ALTITUDE_FT"),
    ("h:index.T_JUNCTION_TOL_FT", "h:diagnostics-shape.T_JUNCTION_TOL_FT"),
    ("h:index.TRI_FACE_BYTES", "h:memory.TRI_FACE_BYTES"),
    ("h:index.estimateMemoryUsage", "h:memory.estimateMemoryUsage"),
    ("h:index.memoryBreakdown", "h:memory.memoryBreakdown"),
    ("h:index.memoryByPartType", "h:memory.memoryByPartType"),
    ("h:index.compressedNearLimit", "h:textures.compressedNearLimit"),
    ("h:index.applyClientMargin", "h:blueprint-v2.applyClientMargin"),
    ("h:index.COMPRESSED_NEAR_LIMIT_TEXT", "h:blueprint-v2.COMPRESSED_NEAR_LIMIT_TEXT"),
    ("h:index.compressBound", "h:blueprint-v2.compressBound"),
    ("h:index.compressedSizeCheck", "h:blueprint-v2.compressedSizeCheck"),
    ("h:index.judgeSize", "h:blueprint-v2.judgeSize"),
    ("h:index.sizePercent", "h:blueprint-v2.sizePercent"),
    ("h:index.M3", "h:problem.M3"),
    ("h:index.stripHtml", "h:problem.stripHtml"),
    ("h:index.formatGameNumber", "h:problem.formatGameNumber"),
    ("h:index.gameProblem", "h:problem.gameProblem"),
];

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:combat.combatReport" => |a| Ok(cb::combat_report(&*arg::<Arc<_>>(a, 0)?, &arg(a, 1)?).out()),
        "h:crew-roles.CREW_JOBS" => |_| Ok(names(ro::CREW_JOBS)),
        "h:crew-roles.FLIGHT_JOBS" => |_| Ok(names(ro::FLIGHT_JOBS)),
        "h:crew-roles.crewRoles" => |a| Ok(ro::crew_roles(&arg(a, 0)?, &*arg::<Arc<_>>(a, 1)?, &arg(a, 2)?, &arg::<Vec<_>>(a, 3)?)?.out()),
        "h:report-text.reportLines" => |a| Ok(rt::report_lines(&*arg::<Arc<_>>(a, 0)?, &arg(a, 1)?, &arg(a, 2)?, arg::<Option<Vec<_>>>(a, 3)?.as_deref()).out()),
        "h:report-text.qualityGap" => |a| Ok(rt::quality_gap(&arg(a, 0)?, number(a, 1)?, &arg::<Vec<_>>(a, 2)?)?.out()),
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "h:combat.hullGap" => |a| Ok(cb::hull_gap(&*arg::<Arc<_>>(a, 0)?).out()),
        "h:combat.moduleGap" => |a| Ok(cb::module_gap(arg(a, 0)?, &arg(a, 1)?).out()),
        "h:combat.driveGap" => |a| Ok(cb::drive_gap(&*arg::<Arc<_>>(a, 0)?).out()),
        "h:combat.plantGap" => |a| Ok(cb::plant_gap(&*arg::<Arc<_>>(a, 0)?).out()),
        "h:combat.equipmentVolumeHits" => |a| num(cb::equipment_volume_hits(number(a, 0)?)),
        "h:combat.bayWeaponProjectors" => |a| num(cb::bay_weapon_projectors(number(a, 0)?)),
        "h:display.fround" => |a| num(crate::checks::calc::fround(number(a, 0)?, number(a, 1)?)),
        "h:display.displayCalculated" => |a| Ok(di::display_calculated(&arg(a, 0)?, &*arg::<Arc<_>>(a, 1)?).out()),
        "h:fight.FIGHT_CHECKED" => |_| Ok(view::or_null(fi::FIGHT_CHECKED, |f| view::object([("date", view::text(f.date)), ("source", view::text(f.source))]))),
        "h:fight.damageDice" => |a| Ok(fi::damage_dice(&arg(a, 0)?).out()),
        "h:fight.resolveHit" => |a| Ok(fi::resolve_hit(&arg(a, 0)?, &arg(a, 1)?, number(a, 2)?, &arg(a, 3)?, arg(a, 4)?, &arg(a, 5)?).out()),
        "h:fight.stopsShots" => |a| Ok(fi::stops_shots(&arg(a, 0)?).out()),
        "h:fight.hitChance" => |a| num(fi::hit_chance(&arg(a, 0)?, number(a, 1)?, number(a, 2)?, number(a, 3)?, number(a, 4)?)),
        "h:fight.shieldSecond" => |a| Ok(fi::shield_second(&arg(a, 0)?, &arg(a, 1)?, arg(a, 2)?).out()),
        "h:fight.shieldSeconds" => |a| Ok(fi::shield_seconds(&arg(a, 0)?, &arg(a, 1)?, number(a, 2)?).out()),
        "h:fight.bayVolley" => |a| Ok(fi::bay_volley(arg(a, 0)?, arg(a, 1)?, number(a, 2)?, number(a, 3)?).out()),
        "h:fight.attackerOf" => |a| Ok(side(&fi::attacker_of(&arg(a, 0)?, number(a, 1)?)?)),
        "h:fight.targetOf" => |a| Ok(side(&fi::target_of(&arg(a, 0)?, number(a, 1)?)?)),
        "h:fight.estimateFight" => |a| {
            let who = match field(map(at(a, 0))?, "cantEstimate") {
                Value::Undef => Ok(arg(a, 0)?),
                why => Err(String::read(why)?),
            };
            Ok(fi::estimate_fight(&who, &arg(a, 1)?, &arg(a, 2)?).out())
        },
        "h:turret-fire.muzzleAt" => |a| Ok(tf::muzzle_at(&turret_of(map(at(a, 0))?)?, &arg(a, 1)?).out()),
        "h:turret-fire.turretFacts" => |a| Ok(tf::turret_facts(&arg(a, 0)?, arg(a, 1)?, number(a, 2)?)?.out()),
        "h:turret-fire.shotAt" => |a| Ok(tf::shot_at(&arg(a, 0)?, arg(a, 1)?, &arg(a, 2)?, &arg(a, 3)?)?.out()),
        "h:turret-fire.aimAt" => |a| Ok(tf::aim_at(&turret_of(map(at(a, 0))?)?, &arg(a, 1)?).out()),
        "h:turret-fire.sweepPose" => |a| {
            let x = map(at(a, 0))?;
            Ok(tf::sweep_pose(float(field(x, "turns"))?, float(field(x, "tilts"))?, number(a, 1)?, number(a, 2)?).out())
        },
    );
    for (name, from) in PASSED_ON {
        ops.add(name, ops.get(from).unwrap_or_else(|| panic!("no op {from}")));
    }
}
