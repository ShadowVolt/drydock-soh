// SPDX-License-Identifier: MIT
//! Unit 3A-1's bindings (see harness.rs): the figures, the report, the memory and the size checks; and the lane's structs as plain values,
//! which 3A-2 to 3A-4 use too.

use super::Bindings;
use super::format::{at, list, raw, units, word, wrong, Res};
use super::model::meshes_end;
use crate::api::plain_companion::Js;
use crate::api::plain_out::{arg, plain, plain_names, shared, Named, Plain};
use super::num as number;
use crate::checks::blueprint_v2 as bp;
use crate::checks::calc;
use crate::checks::catalogue as cat;
use crate::checks::data::{self, cid};
use crate::checks::geometry_checks as gc;
use crate::checks::memory as mem;
use crate::checks::modules as mo;
use crate::checks::problem::{self as pr, Problem};
use crate::checks::qt_text::{self as qt, QtValue};
use crate::checks::report::{self as rep, ShipReport};
use crate::checks::causes as ca;
use crate::checks::rounds as ro;
use crate::checks::textures as tex;
use crate::checks::triangle_budget as tri;
use crate::checks::volumes as vol;
use crate::companion::ignored::IgnoreMark;
use crate::format::errors::guarded;
use crate::format::parts::Part;
use crate::format::{qt_name, view};
use crate::js::json::{string_value, Map};
use crate::ops::Ops;
use crate::wire::Value;
use std::sync::Arc;

/// As the companion's own plain value has it, without the keys this version doesn't know: those are the file's.
impl Plain for IgnoreMark {
    fn out(&self) -> Value {
        Js::js(&IgnoreMark { extra: None, ..self.clone() })
    }
    fn read(v: &Value) -> Res<Self> {
        Js::of(v)
    }
}

plain_names!(
    bp::SizeRule, bp::CompressedSizeCheckCodec, pr::Severity, pr::ProblemSource, pr::Weight, ca::Area, ca::Topic, mo::ModuleSlot, mo::ModuleInfoFtlKind, mo::ModuleInfoScale, mo::ModuleRule, mo::ExampleRoundKey,
    ro::WeaponEffect, ro::ArmorAgainstMode, mem::FaceLayout,
);
plain! {
    bp::CompressedSizeCheck { rule, limit, ceiling, zlib, v2, v2_bound, v2_estimate, codec, ok, percent, shown, shown_limit, report_error, caveat, exact }
    bp::CompressedSizeOptions { rule[?], zlib[?], exact[?] }
    calc::CalculatedValues {
        mass_equipment_kg, mass_fuel_kg, mass_hull_kg, mass_kg, acceleration, acceleration_vert, capacitor_max, ftl_drive_units_to_engage, fuel_burn_rate, fuel_capacity,
        hold_capacity, hold_power_no_shields, hold_power_with_shields, idle_power_no_shields, idle_power_with_shields, life_support_needed, maneuver_fuel_rate, sensor_range,
        turn_rate, not_computed
    }
    cat::ProblemIdInfo { source, severity, severities[?], blocks_finalize }
    Problem { id, severity, blocks_finalize, source, shown_by_game, title, detail, fix, parts, points[?], repair[?], weight[?], far[?] }
    pr::NotCheckable { id, reason, blocks_finalize }
    pr::CheckResultMemory { bytes, limit }
    ca::Mend { name, all }
    ca::Cause { id, weight, topic, area, problems, rooms, parts, points, far, mend, ignore }
    ca::Ignore { all, each }
    ca::Ignored { cause, kind, details, marks }
    ca::Causes { causes, ignored, fine }
    pr::CheckResult { problems, report, calculated, not_checkable, memory, compressed, finalize_blocked, complete }
    mem::MemoryBreakdown { design, images, parts, spacecraft, total }
    mem::MemoryByPartTypeResult { ty, parts, bytes }
    mo::ModuleInfo { cid, name, system, slot, hull[?], ftl[?], scales, rules }
    mo::ModuleInfoHull { absorb, block, hit_factor }
    mo::ModuleInfoFtl { kind, max }
    mo::ExampleRound { cid, name, damage, damage_mod, radius_ft }
    ShipReport {
        architect_id, architect_name, design_desc, design_id, design_name, part_architects, state, landing_orient, station_orient, streamline, structure, hull, hull_volume,
        stored_hull_volume, hull_volume_not_computed, hulls_out_of_bounds, hull_extents, model_extents, armor_volume, bays, capacitor, cryo_berth_volume, ftl_drives, fuel_volume,
        hold_volume, life_support, maneuver_drive, power_plant, sensor, shield, skeleton_volume, turrets, quality, cnc_module, cnc_q, command_stations, crew_stations, transporters,
        designer_stations, service_panels, status_displays, lifts, game_tables, citizen_posts, guard_posts, livestock_posts, vehicle_launchers, vehicle_landing_systems, capt_berths,
        crew_berths, officer_berths, passenger_berths, troop_berths, park_ground, park_rocket, park_space, park_spacecraft, park_water, has_bar, has_pantry, face_count, triangle_count
    }
    rep::PartArchitect { id, name }
    rep::SysVol { module, quality, volume }
    rep::ReportTurret { module, quality, room_id }
    rep::ReportStation { module, quality, ty, type_name, room_id, effect }
    rep::ReportTransporter { module, quality, ty, type_name, room_id, effect, pads }
    rep::ReportServicePanel { ty, type_name }
    rep::ReportStatusDisplay { ty, type_name, room_name, associated_part_id }
    rep::ReportLiftStop { name, door_id }
    rep::ReportGameTable { room_id }
    rep::DoorFact { part, hull, remote_ship, remote_vehicle, stop, launcher }
    rep::DesignExtentsResult { hull, model }
    rep::BuildShipReportO { quality[?] }
    ro::Round { cid, name, bay, turret, first, second }
    ro::RoundPart { effect, damage, damage_mod, radius_ft, armor_pierce, strike_through }
    ro::ArmorAgainstResult { absorb, block }
    vol::Allocation { key, m3 }
    vol::Rebalanced { allocations, moved }
    vol::RebalancedMoved { key, by }
}
shared!(ShipReport);

impl Plain for vol::VolumeKey {
    fn out(&self) -> Value {
        view::text(self.text())
    }
    fn read(v: &Value) -> Res<Self> {
        vol::VolumeKey::from_text(word(v)?).map_or_else(|| wrong("a volume's key"), Ok)
    }
}
impl Plain for QtValue {
    fn out(&self) -> Value {
        match self {
            QtValue::Text(s) => s.out(),
            QtValue::Number(x) => x.out(),
        }
    }
    fn read(v: &Value) -> Res<Self> {
        if let Value::Num(x) = v { Ok(QtValue::Number(*x)) } else { String::read(v).map(QtValue::Text) }
    }
}

/// A list of names.
pub(super) fn names<T: Named>(xs: &[T]) -> Value {
    words(&xs.iter().map(T::text).collect::<Vec<_>>())
}
/// A list of texts.
pub(super) fn words(xs: &[&str]) -> Value {
    Value::List(xs.iter().map(|x| view::text(*x)).collect())
}
fn num(x: f64) -> Res<Value> {
    Ok(Value::Num(x))
}
fn png(v: &Value) -> Res<Option<&[u8]>> {
    if let Value::Null = v { Ok(None) } else { raw(v).map(Some) }
}
/// Some corners as a face's triangles, to ask for a function of corners alone.
fn corners(a: &[Value]) -> Res<Arc<crate::mesh::Mesh>> {
    let mut m = Map::new();
    let tris = a.to_vec();
    m.insert("type".to_owned(), Value::Num(tris.len() as f64));
    m.insert("tris".to_owned(), Value::List(tris));
    m.insert("attr".to_owned(), Value::Bytes([0].as_slice().into()));
    m.insert("edges".to_owned(), Value::List(vec![]));
    Plain::read(&Value::List(vec![Value::Obj(m)]))
}
/// A face alone, as a mesh of one.
pub(super) fn one_face(v: &Value) -> Res<Arc<crate::mesh::Mesh>> {
    Plain::read(&Value::List(vec![v.clone()]))
}
/// A table by its rows' names.
fn table<K: ToString>(rows: impl IntoIterator<Item = (K, Value)>) -> Value {
    let mut m = Map::new();
    for (k, v) in rows {
        m.insert(k.to_string(), v);
    }
    Value::Obj(m)
}
/// The module systems, as SYS names them.
const SYSTEMS: [&str; 18] = [
    "CommandAndControl", "Fuel", "ManeuverDrive", "Hold", "Hull", "VehicleLaunch", "LifeSupport", "PowerPlant", "Sensor", "Shield", "SurgeryUnit", "Transporter", "Turret", "Weapon",
    "FTLDrive", "Capacitor", "VehicleLanding", "Count",
];

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:blueprint-v2.compressedSizeCheck" => |a| Ok(bp::compressed_size_check(&arg(a, 0)?, &arg::<Option<_>>(a, 1)?.unwrap_or_default())?.out()),
        "h:calc.calculate" => |a| Ok(calc::calculate(&arg(a, 0)?).out()),
        "h:catalogue.PROBLEM_IDS" => |_| Ok(table(cat::problem_ids().iter().map(|(k, v)| (k.clone(), v.out())))),
        "h:catalogue.REPAIR_FOR" => |_| Ok(table(cat::repair_for::ALL.iter().map(|(k, v)| (*k, view::text(*v))))),
        "h:data.memoryPercent" => |a| num(data::memory_percent(number(a, 0)?, arg(a, 1)?)),
        "h:memory.memoryBreakdown" => |a| Ok(mem::memory_breakdown(&arg(a, 0)?, arg(a, 1)?)?.out()),
        "h:memory.memoryByPartType" => |a| Ok(mem::memory_by_part_type(&arg(a, 0)?)?.out()),
        "h:modules.moduleInfo" => |a| Ok(mo::module_info(arg(a, 0)?).out()),
        "h:modules.modulesForSystem" => |a| {
            let name = word(at(a, 0))?;
            let sys = match name {
                "cnc" => data::sys::COMMAND_AND_CONTROL,
                "hull" => data::sys::HULL,
                "lifeSupport" => data::sys::LIFE_SUPPORT,
                "maneuverDrive" => data::sys::MANEUVER_DRIVE,
                "powerPlant" => data::sys::POWER_PLANT,
                "capacitor" => data::sys::CAPACITOR,
                "shield" => data::sys::SHIELD,
                "ftl" => data::sys::FTL_DRIVE,
                "weapon" | "weaponBay" => data::sys::WEAPON,
                "turret" => data::sys::TURRET,
                "transporter" => data::sys::TRANSPORTER,
                "sensor" => data::sys::SENSOR,
                "medic" => data::sys::SURGERY_UNIT,
                _ => {
                    return Err(crate::format::errors::SohError::new(format!(
                        "modulesForSystem: unknown system '{name}'; expected one of cnc, hull, lifeSupport, maneuverDrive, powerPlant, capacitor, shield, ftl, weapon, weaponBay, turret, transporter, sensor, medic"
                    )));
                }
            };
            Ok(mo::modules_for(&sys).out())
        },
        "h:report.designExtents" => |a| Ok(rep::design_extents(&arg(a, 0)?)?.out()),
        "h:report.designTriangleCount" => |a| num(rep::design_triangle_count(&arg(a, 0)?)?),
        "h:report.buildShipReport" => |a| Ok(rep::build_ship_report(&arg(a, 0)?, &arg::<Option<_>>(a, 1)?.unwrap_or_default())?.out()),
        "h:triangle-budget.MAX_SHAPE_TRIANGLES" => |_| num(tri::max_shape_triangles()),
        "h:volumes.allocations" => |a| Ok(vol::allocations(&arg(a, 0)?)?.out()),
        "h:volumes.allocatedTotal" => |a| num(vol::allocated_total(&arg::<Vec<_>>(a, 0)?)),
        "h:volumes.fitToHull" => |a| Ok(vol::fit_to_hull(&arg::<Vec<_>>(a, 0)?, number(a, 1)?)?.out()),
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "h:blueprint-v2.BP_V2_HEADER_SIZE" => |_| num(bp::BP_V2_HEADER_SIZE),
        "h:blueprint-v2.SERVER_ZSTD_VERSION" => |_| num(bp::SERVER_ZSTD_VERSION),
        "h:blueprint-v2.SIZE_LEVEL_ZSTD" => |_| num(bp::SIZE_LEVEL_ZSTD.into()),
        "h:blueprint-v2.ESTIMATE_LEVEL_ZSTD" => |_| num(bp::ESTIMATE_LEVEL_ZSTD.into()),
        "h:blueprint-v2.QUICK_FIGURE_NOTE" => |_| Ok(view::text(bp::QUICK_FIGURE_NOTE)),
        "h:blueprint-v2.COMPRESSED_NEAR_LIMIT_TEXT" => |_| Ok(view::text(bp::COMPRESSED_NEAR_LIMIT_TEXT)),
        "h:blueprint-v2.compressBound" => |a| num(bp::compress_bound(number(a, 0)?)),
        "h:blueprint-v2.sizePercent" => |a| num(bp::size_percent(number(a, 0)?, number(a, 1)?)),
        "h:blueprint-v2.applyClientMargin" => |a| Ok(bp::apply_client_margin(arg(a, 0)?, arg(a, 1)?).out()),
        "h:blueprint-v2.judgeSize" => |a| Ok(bp::judge_size(arg(a, 0)?).out()),
        "h:blueprint-v2.compressedCaveat" => |a| Ok(bp::compressed_caveat(&arg::<String>(a, 0)?).out()),
        "h:blueprint-v2.oldFigure" => |a| num(bp::old_figure(&arg(a, 0)?, raw(at(a, 1))?)?),
        "h:calc.HULL_VOLUME_VALUES" => |_| Ok(words(&calc::HULL_VOLUME_VALUES)),
        "h:calc.FEET_PER_MOON_ORBIT" => |_| num(calc::FEET_PER_MOON_ORBIT),
        "h:calc.toInt" => |a| num(calc::to_int(number(a, 0)?)),
        "h:calc.fround" => |a| num(calc::fround(number(a, 0)?, number(a, 1)?)),
        "h:calc.cRound" => |a| num(calc::c_round(number(a, 0)?)),
        "h:calc.armorLevel" => |a| num(calc::armor_level(number(a, 0)?, number(a, 1)?)),
        "h:calc.isSolarPowerPlant" => |a| Ok(calc::is_solar_power_plant(&arg(a, 0)?).out()),
        "h:calc.solarArrayOutput" => |a| num(calc::solar_array_output(number(a, 0)?, number(a, 1)?, number(a, 2)?)),
        "h:calc.nominalPowerOutput" => |a| num(calc::nominal_power_output(&arg(a, 0)?, &arg(a, 1)?)),
        "h:calc.satU32" => |a| num(calc::sat_u32(number(a, 0)?)),
        "h:data.CUBIC_FEET_PER_CUBIC_METER" => |_| num(data::CUBIC_FEET_PER_CUBIC_METER),
        "h:data.KILOGRAMS_PER_POUND" => |_| num(data::KILOGRAMS_PER_POUND),
        "h:data.POUNDS_PER_KILOGRAM" => |_| num(data::POUNDS_PER_KILOGRAM),
        "h:data.U_DAYS_PER_REAL_DAY" => |_| num(data::U_DAYS_PER_REAL_DAY),
        "h:data.QUALITY_BOOST_F" => |_| Ok(data::QUALITY_BOOST_F.out()),
        "h:data.DENSITY_OF_METAL_HULL" => |_| num(data::DENSITY_OF_METAL_HULL),
        "h:data.FUEL_DENSITY" => |_| num(data::FUEL_DENSITY),
        "h:data.POWER_PER_FUEL" => |_| num(data::POWER_PER_FUEL),
        "h:data.SOLAR_ARRAY_EFFICIENCY" => |_| num(data::SOLAR_ARRAY_EFFICIENCY),
        "h:data.MANEUVER_DRIVE_FORCE" => |_| num(data::MANEUVER_DRIVE_FORCE),
        "h:data.MAX_HULL_VOLUME" => |_| num(data::MAX_HULL_VOLUME),
        "h:data.GROUND_SPAWN_SIZE_LIMIT" => |_| num(data::GROUND_SPAWN_SIZE_LIMIT),
        "h:data.MAX_COMPRESSED_BYTES" => |_| num(data::MAX_COMPRESSED_BYTES),
        "h:data.MAX_MEMORY_BYTES" => |_| num(data::MAX_MEMORY_BYTES),
        "h:data.NAME_FORBIDDEN_CHARS" => |_| Ok(view::text(data::NAME_FORBIDDEN_CHARS)),
        "h:data.MAX_STATIONS_PER_TYPE" => |_| num(data::MAX_STATIONS_PER_TYPE),
        "h:data.MAX_TRANSPORTERS" => |_| num(data::MAX_TRANSPORTERS),
        "h:data.MAX_TURRETS" => |_| num(data::MAX_TURRETS),
        "h:data.MAX_NAME_LENGTH" => |_| Ok(qt_name::MAX_NAME_LENGTH.out()),
        "h:data.STREAMLINE" => |_| Ok(table(["None", "Atmospheric", "SeaSurface", "Submersible", "Subterranean", "Count"].iter().enumerate().map(|(i, k)| (*k, i.out())))),
        "h:data.HULL_DENSITY_FACTOR" => |a| num(data::hull_density_factor(number(a, 0)?, number(a, 1)?)),
        "h:data.HULL_DENSITY" => |a| num(data::hull_density(number(a, 0)?, number(a, 1)?)),
        "h:data.CID" => |_| Ok(table(cid::ALL.iter().map(|(k, v)| (*k, v.out())))),
        "h:data.SYS" => |_| Ok(table(SYSTEMS.iter().enumerate().map(|(i, k)| (*k, i.out())))),
        "h:data.GAME_TYPE_NAMES" => |_| Ok(table((0..=u8::MAX).filter_map(|t| Some((t, view::text(data::game_type_name(t)?)))))),
        "h:data.DOOR_TYPE_NAMES" => |_| Ok(words(data::DOOR_TYPE_NAMES)),
        "h:data.FENCE_STYLE_NAMES" => |_| Ok(words(data::FENCE_STYLE_NAMES)),
        "h:data.FEET_PER_METER" => |_| num(crate::format::units::FEET_PER_METER),
        "h:data.HULL_SIZE_LIMIT_FT" => |_| num(crate::format::units::HULL_SIZE_LIMIT_FT),
        "h:data.qualityBoostF" => |a| num(data::quality_boost_f(number(a, 0)?)),
        "h:data.hullDensityFactor" => |a| num(data::hull_density_factor(number(a, 0)?, number(a, 1)?)),
        "h:data.hullDensity" => |a| num(data::hull_density(number(a, 0)?, number(a, 1)?)),
        "h:data.powerNeededToEngageFTLDrive" => |a| num(data::power_needed_to_engage_ftl_drive(number(a, 0)?)),
        "h:data.commodityName" => |a| Ok(data::commodity_name(arg(a, 0)?).out()),
        "h:data.scModuleSystem" => |a| Ok(data::sc_module_system(arg(a, 0)?).out()),
        "h:data.isWarpFTLDriveModule" => |a| Ok(data::is_warp_ftl_drive_module(arg(a, 0)?).out()),
        "h:data.isWormholeFTLDriveModule" => |a| Ok(data::is_wormhole_ftl_drive_module(arg(a, 0)?).out()),
        "h:data.maxCapacitorFTLSetting" => |a| num(data::max_capacitor_ftl_setting(arg(a, 0)?, number(a, 1)?, number(a, 2)?, number(a, 3)?)),
        "h:data.spotTypeName" => |a| Ok(data::spot_type_name(arg(a, 0)?, arg(a, 1)?).out()),
        "h:geometry-checks.partVertexLocs" => |a| Ok(gc::part_vertex_locs(&arg(a, 0)?)?.to_vec().out()),
        "h:geometry-checks.voidFacesPlanar" => |a| Ok(gc::void_faces_planar(&arg(a, 0)?)?.out()),
        "h:geometry-checks.hullExtentsSize" => |a| num(gc::hull_extents_size(&arg(a, 0)?)),
        "h:geometry-checks.anyVertexInsideModel" => |a| Ok(gc::any_vertex_inside_model(&arg(a, 0)?, &arg(a, 1)?)?.out()),
        "h:geometry-checks.anyVertexInsideModelAtAStop" => |a| Ok(gc::any_vertex_inside_model_at_a_stop(&arg(a, 0)?, &arg(a, 1)?)?.out()),
        "h:geometry-checks.firstVertexOutsideModel" => |a| Ok(gc::first_vertex_outside_model(&arg(a, 0)?, &arg(a, 1)?)?.map_or(Value::Undef, |p| p.out())),
        "h:geometry-checks.contiguousHull" => |a| {
            let (parts, seed) = (arg::<Vec<Arc<Part>>>(a, 1)?, arg::<Option<Arc<Part>>>(a, 2)?);
            // The seed is one of the parts, and crossed as another copy of it.
            let seed = seed.and_then(|s| parts.iter().find(|p| p.id == s.id));
            let r = gc::contiguous_hull(&arg(a, 0)?, &parts, seed)?;
            let joined = r.joined.iter().filter_map(|rev| parts.iter().find(|p| p.rev == *rev)).map(|p| p.out()).collect();
            Ok(view::object([("joined", Value::Set(joined)), ("size", r.size.out())]))
        },
        "h:geometry-checks.roomVoidContainingLoc" => |a| Ok(gc::room_void_containing_loc(&arg(a, 0)?, &arg(a, 1)?, number(a, 2)?)?.out()),
        "h:geometry-checks.roomVoidGravityUp" => |a| Ok(gc::room_void_gravity_up(&arg(a, 0)?, arg(a, 1)?)?.out()),
        "h:geometry-checks.operatorLoc" => |a| Ok(gc::operator_loc(&arg(a, 0)?)?.out()),
        "h:geometry-checks.screenCenter" => |a| Ok(gc::screen_center(&arg(a, 0)?).out()),
        "h:geometry-checks.metersText" => |a| Ok(gc::meters_text(&arg(a, 0)?).out()),
        "h:geometry-checks.qtDoubleL" => |a| Ok(gc::qt_double_l(number(a, 0)?).out()),
        "h:memory.SIZEOF_AUSCTRI" => |_| num(mem::SIZEOF_AUSCTRI),
        "h:memory.SIZEOF_AUSCTRIPACK" => |_| num(mem::SIZEOF_AUSCTRIPACK),
        "h:memory.SIZEOF_AUSCQUADPACK" => |_| num(mem::SIZEOF_AUSCQUADPACK),
        "h:memory.SIZEOF_AUSCCORNEREXTRA" => |_| num(mem::SIZEOF_AUSCCORNEREXTRA),
        "h:memory.FACE_FIELDS" => |_| num(mem::FACE_FIELDS),
        "h:memory.TRI_FACE_BYTES" => |_| num(mem::TRI_FACE_BYTES),
        "h:memory.QUAD_FACE_BYTES" => |_| num(mem::QUAD_FACE_BYTES),
        "h:memory.JIG_TYPES" => |_| Ok(Value::Set(mem::JIG_TYPES.iter().map(|t| t.out()).collect())),
        "h:memory.qvectorAppendCapacity" => |a| num(mem::qvector_append_capacity(arg(a, 0)?, number(a, 1)?)),
        "h:memory.qimageBytesPerLine" => |a| num(mem::qimage_bytes_per_line(number(a, 0)?, &number(a, 1)?)),
        "h:memory.qimageSizeInBytes" => |a| num(mem::qimage_size_in_bytes(number(a, 0)?, number(a, 1)?, &number(a, 2)?)),
        "h:memory.pngQImageDepth" => |a| num(mem::png_q_image_depth(raw(at(a, 0))?)),
        "h:memory.decodedImageBytes" => |a| num(mem::decoded_image_bytes(png(at(a, 0))?)),
        "h:memory.paletteImageBytes" => |a| num(mem::palette_image_bytes(png(at(a, 0))?)),
        "h:memory.recalcNormal" => |a| Ok(mem::recalc_normal(&arg(a, 0)?, &arg(a, 1)?, &arg(a, 2)?).out()),
        "h:memory.triPackBytes" => |a| num(mem::tri_pack_bytes(&*corners(a)?, 0)),
        "h:memory.quadPackBytes" => |a| num(mem::quad_pack_bytes(&*corners(a)?, 0, 1)),
        "h:memory.faceMemoryUsage" => |a| num(mem::face_memory_usage(&*one_face(at(a, 0))?, 0, arg::<Option<_>>(a, 1)?.unwrap_or(mem::FaceLayout::Packed))),
        "h:memory.partMemoryUsage" => |a| Ok(mem::part_memory_usage(&arg(a, 0)?, arg(a, 1)?)?.out()),
        "h:memory.estimateMemoryUsage" => |a| num(mem::estimate_memory_usage(&arg(a, 0)?)?),
        "h:modules.MODULES" => |_| Ok(mo::modules().to_vec().out()),
        "h:modules.EXAMPLE_ROUNDS" => |_| Ok(mo::example_rounds().out()),
        "h:modules.modulesFor" => |a| Ok(mo::modules_for(&arg(a, 0)?).out()),
        "h:problem.M3" => |_| Ok(view::text(pr::M3)),
        "h:problem.stripHtml" => |a| Ok(pr::strip_html(&arg::<String>(a, 0)?).out()),
        "h:problem.formatGameNumber" => |a| Ok(pr::format_game_number(number(a, 0)?).out()),
        "h:problem.gameProblem" => |a| {
            let t = |i: usize| arg::<String>(a, i);
            let (parts, points) = (arg::<Option<Vec<_>>>(a, 6)?, arg::<Option<Vec<_>>>(a, 7)?);
            Ok(pr::game_problem(&t(0)?, arg(a, 1)?, arg(a, 2)?, &t(3)?, &t(4)?, &t(5)?, parts.as_deref(), points.as_deref()).out())
        },
        "h:qt-text.formatQtDouble" => |a| Ok(qt::format_qt_double(number(a, 0)?).out()),
        "h:qt-text.qtArg" => |a| Ok(qt::qt_arg(&arg::<String>(a, 0)?, &rest(a, 1)?).out()),
        "h:qt-text.message" => |a| Ok(qt::message(&arg::<String>(a, 0)?, &arg::<String>(a, 1)?, &rest(a, 2)?).out()),
        "h:qt-text.isNameValid" => |a| Ok(qt_name::is_name_valid(&units(at(a, 0))?).out()),
        "h:qt-text.isQtSpace" => |a| Ok(units(at(a, 0))?.iter().any(|&u| qt_name::is_qt_space(u)).out()),
        "h:qt-text.qtSimplified" => |a| Ok(string_value(&qt_name::qt_simplified(&units(at(a, 0))?))),
        "h:qt-text.qtTrimmed" => |a| Ok(string_value(qt_name::qt_trimmed(&units(at(a, 0))?))),
        "h:report.stateMeshesOf" => |a| {
            let read = guarded(|| meshes_end(raw(at(a, 0))?).map(Some), None)?;
            Ok(view::or_null(read, |(s, end)| {
                let meshes = s.meshes.iter().map(|m| view::object([("state", m.state.out()), ("faces", m.mesh.out())])).collect();
                view::object([("current", s.current.out()), ("meshes", Value::List(meshes)), ("end", end.out())])
            }))
        },
        "h:report.partModuleSystem" => |a| Ok(rep::part_module_system(arg(a, 0)?).out()),
        "h:report.isBay" => |a| Ok(rep::is_bay(&arg(a, 0)?).out()),
        "h:report.isFTLDrive" => |a| Ok(rep::is_ftl_drive(&arg(a, 0)?)?.out()),
        "h:report.countingStation" => |a| Ok(rep::counting_station(&arg(a, 0)?, arg(a, 1)?)?.out()),
        "h:report.groupNameOf" => |a| Ok(view::qstr(&Some(rep::group_name_of(&*arg::<Arc<Part>>(a, 0)?).unwrap_or_else(|| Arc::from([]))))),
        "h:report.countFaceTriangles" => |a| Ok(rep::count_face_triangles(&*one_face(at(a, 0))?, 0).out()),
        "h:report.doorFacts" => |a| Ok(rep::door_facts(&arg(a, 0)?)?.out()),
        "h:rounds.ROUNDS" => |_| Ok(ro::rounds().to_vec().out()),
        "h:rounds.roundInfo" => |a| Ok(ro::round_info(arg(a, 0)?).out()),
        "h:rounds.armorAgainst" => |a| Ok(ro::armor_against(arg(a, 0)?, arg(a, 1)?, arg(a, 2)?).out()),
        "h:textures.TEXTURE_DIAGNOSTIC_IDS" => |_| Ok(words(&tex::TEXTURE_DIAGNOSTIC_IDS)),
        "h:textures.textureDiagnostics" => |a| Ok(tex::texture_diagnostics(&arg(a, 0)?)?.out()),
        "h:textures.compressedNearLimit" => |a| Ok(tex::compressed_near_limit(&arg(a, 0)?).out()),
        "h:triangle-budget.SAFETY_MEMORY_BYTES" => |_| num(tri::SAFETY_MEMORY_BYTES),
        "h:triangle-budget.FINALIZE_REFUSES_FROM" => |_| num(tri::finalize_refuses_from()),
        "h:triangle-budget.overGameLimitNote" => |a| Ok(tri::over_game_limit_note(number(a, 0)?).out()),
        "h:triangle-budget.triangles" => |a| Ok(tri::triangles(number(a, 0)?).out()),
        "h:triangle-budget.triangleCount" => |a| Ok(tri::triangle_count(&arg(a, 0)?).out()),
        "h:volumes.rebalance" => |a| Ok(vol::rebalance(&arg::<Vec<_>>(a, 0)?, number(a, 1)?, arg::<Option<_>>(a, 2)?.as_ref())?.out()),
        "h:volumes.volumesOverHull" => |a| Ok(vol::volumes_over_hull(&arg(a, 0)?, arg(a, 1)?)?.out()),
    );
}

/// The arguments from one on, as a list.
fn rest<T: Plain>(a: &[Value], from: usize) -> Res<Vec<T>> {
    list(&Value::List(a.iter().skip(from).cloned().collect()))?.iter().map(T::read).collect()
}
