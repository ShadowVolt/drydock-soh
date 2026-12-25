// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Static data for the ship design checks, from the game's source (checks/data.ts). Every value names the place in the
//! official source where it was checked.

pub use crate::format::qt_name::MAX_NAME_LENGTH;
pub use crate::format::units::{FEET_PER_METER, HULL_SIZE_LIMIT_FT};
use crate::js::jsnum::to_int32;
use crate::planned::Makers;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// OpenShoresMain@5972fc2 src/lib/util/audef.h:886-889
pub const CUBIC_FEET_PER_CUBIC_METER: f64 = 35.314666212661322;

/// OpenShoresMain@5972fc2 src/lib/util/audef.h:906-909
pub const KILOGRAMS_PER_POUND: f64 = 0.45359237;

/// OpenShoresMain@5972fc2 src/lib/util/audef.h:923-926
pub const POUNDS_PER_KILOGRAM: f64 = 2.20462262;

/// OpenShoresMain@5972fc2 src/lib/util/audef.h:1549-1552 (days that pass in the universe per real day)
pub const U_DAYS_PER_REAL_DAY: f64 = 28.0;

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscdesign.h:278-284 (lbs per cubic foot of fuel)
pub const FUEL_DENSITY: f64 = 0.07 * POUNDS_PER_KILOGRAM * 28.3168466;

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscdesign.h:655-658 (power units per cubic foot of fuel burned)
pub const POWER_PER_FUEL: f64 = 10.0;

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.h:370-373 (AuScReport::SolarArrayEfficiency: a solar array
/// gives this share of what a hydrogen plant of the same volume would)
pub const SOLAR_ARRAY_EFFICIENCY: f64 = 0.1;

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscdesign.cpp:2308-2318 (force of one cubic foot of maneuver drive, in lbs)
pub const MANEUVER_DRIVE_FORCE: f64 = (500.0 * FEET_PER_METER * (2250.0 * POUNDS_PER_KILOGRAM)) / 256.0;

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscdesign.cpp:3044-3047 (AuScDesign::MaxVolume; the report checks it at
/// OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:521)
pub const MAX_HULL_VOLUME: f64 = 255.0 * 255.0 * 1600.0;

/// OpenShoresMain@5972fc2 src/lib/util/audef.h:1431-1434 (box radius of the largest hull that can spawn on the ground)
pub const GROUND_SPAWN_SIZE_LIMIT: f64 = 119.0;

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:337-340 (AuScReport::CompressedSizeLimit)
pub const MAX_COMPRESSED_BYTES: f64 = 14000000.0;

/// OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:350-353 (AuScReport::SizeLimit; 28,000,000 before the new
/// blueprint format)
pub const MAX_MEMORY_BYTES: f64 = 120000000.0;

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1016 (stationLimit: command stations, and each other station type)
pub const MAX_STATIONS_PER_TYPE: f64 = 10.0;

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1022 (transporter stations use the same stationLimit)
pub const MAX_TRANSPORTERS: f64 = 10.0;

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1051 (turretLimit)
pub const MAX_TURRETS: f64 = 30.0;

pub mod cid {
    pub const INVALID: u16 = 0;
    pub const ELECTRONIC_PART: u16 = 27;
    pub const MECHANICAL_PART: u16 = 50;
    pub const METAL: u16 = 51;
    pub const MAGMIUM: u16 = 146;
    pub const VULCIUM: u16 = 145;
    pub const ADAMANTINE: u16 = 610;
    pub const COMMAND_AND_CONTROL_MODULE: u16 = 234;
    pub const GRAVITY_DRIVE_MODULE: u16 = 235;
    pub const ROCKET_DRIVE_MODULE: u16 = 236;
    pub const METAL_HULL_MODULE: u16 = 237;
    pub const MAGMIUM_HULL_MODULE: u16 = 280;
    pub const VULCIUM_HULL_MODULE: u16 = 281;
    pub const ADAMANTINE_HULL_MODULE: u16 = 638;
    pub const LIFE_SUPPORT_MODULE: u16 = 238;
    pub const LIFE_SUPPORT_GRAVITY_MODULE: u16 = 351;
    pub const HYDROGEN_POWER_PLANT_MODULE: u16 = 239;
    pub const SOLAR_ARRAY_MODULE: u16 = 644;
    pub const ENERGY_SHIELD_MODULE: u16 = 240;
    pub const KINETIC_SHIELD_MODULE: u16 = 241;
    pub const CLOAKING_SHIELD_MODULE: u16 = 242;
    pub const SURGERY_MEDICAL_MODULE: u16 = 243;
    pub const GENETICS_MEDICAL_MODULE: u16 = 244;
    pub const CYBERNETICS_MEDICAL_MODULE: u16 = 245;
    pub const PERSONNEL_TRANSPORTER_MODULE: u16 = 246;
    pub const VEHICLE_TRANSPORTER_MODULE: u16 = 247;
    pub const ENERGY_WEAPON_TURRET_MODULE: u16 = 248;
    pub const WEAPON_LAUNCHER_TURRET_MODULE: u16 = 250;
    pub const BALLISTIC_WEAPON_TURRET_MODULE: u16 = 262;
    pub const ENERGY_WEAPON_BAY_MODULE: u16 = 252;
    pub const WEAPON_LAUNCHER_BAY_MODULE: u16 = 254;
    pub const BALLISTIC_WEAPON_BAY_MODULE: u16 = 261;
    pub const ATMOSPHERE_CONDENSER_BAY_MODULE: u16 = 256;
    pub const PROSPECTOR_BAY_MODULE: u16 = 257;
    pub const TRACTOR_BEAM_BAY_MODULE: u16 = 258;
    pub const PARTICLE_COLLECTOR_BAY_MODULE: u16 = 283;
    pub const SIPHON_BAY_MODULE: u16 = 289;
    pub const WILDCATTER_BAY_MODULE: u16 = 291;
    pub const WEAPON_DEPLOYMENT_BAY_MODULE: u16 = 319;
    pub const WORMHOLE_PFTL_DRIVE_MODULE: u16 = 259;
    pub const WORMHOLE_PNFTL_DRIVE_MODULE: u16 = 589;
    pub const WORMHOLE_PNNFTL_DRIVE_MODULE: u16 = 590;
    pub const WARP1_FTL_DRIVE_MODULE: u16 = 260;
    pub const WARP2_FTL_DRIVE_MODULE: u16 = 591;
    pub const WARP3_FTL_DRIVE_MODULE: u16 = 592;
    pub const WARP4_FTL_DRIVE_MODULE: u16 = 593;
    pub const WARP5_FTL_DRIVE_MODULE: u16 = 594;
    pub const WARP6_FTL_DRIVE_MODULE: u16 = 595;
    pub const WARP7_FTL_DRIVE_MODULE: u16 = 596;
    pub const WARP8_FTL_DRIVE_MODULE: u16 = 597;
    pub const WARP9_FTL_DRIVE_MODULE: u16 = 598;
    pub const SENSOR_MODULE: u16 = 263;
    pub const CAPACITOR_MODULE: u16 = 352;

    /// All of them by the name they have in the TypeScript core.
    pub const ALL: &[(&str, u16)] = &[("Invalid", INVALID), ("ElectronicPart", ELECTRONIC_PART), ("MechanicalPart", MECHANICAL_PART), ("Metal", METAL), ("Magmium", MAGMIUM), ("Vulcium", VULCIUM), ("Adamantine", ADAMANTINE), ("CommandAndControlModule", COMMAND_AND_CONTROL_MODULE), ("GravityDriveModule", GRAVITY_DRIVE_MODULE), ("RocketDriveModule", ROCKET_DRIVE_MODULE), ("MetalHullModule", METAL_HULL_MODULE), ("MagmiumHullModule", MAGMIUM_HULL_MODULE), ("VulciumHullModule", VULCIUM_HULL_MODULE), ("AdamantineHullModule", ADAMANTINE_HULL_MODULE), ("LifeSupportModule", LIFE_SUPPORT_MODULE), ("LifeSupportGravityModule", LIFE_SUPPORT_GRAVITY_MODULE), ("HydrogenPowerPlantModule", HYDROGEN_POWER_PLANT_MODULE), ("SolarArrayModule", SOLAR_ARRAY_MODULE), ("EnergyShieldModule", ENERGY_SHIELD_MODULE), ("KineticShieldModule", KINETIC_SHIELD_MODULE), ("CloakingShieldModule", CLOAKING_SHIELD_MODULE), ("SurgeryMedicalModule", SURGERY_MEDICAL_MODULE), ("GeneticsMedicalModule", GENETICS_MEDICAL_MODULE), ("CyberneticsMedicalModule", CYBERNETICS_MEDICAL_MODULE), ("PersonnelTransporterModule", PERSONNEL_TRANSPORTER_MODULE), ("VehicleTransporterModule", VEHICLE_TRANSPORTER_MODULE), ("EnergyWeaponTurretModule", ENERGY_WEAPON_TURRET_MODULE), ("WeaponLauncherTurretModule", WEAPON_LAUNCHER_TURRET_MODULE), ("BallisticWeaponTurretModule", BALLISTIC_WEAPON_TURRET_MODULE), ("EnergyWeaponBayModule", ENERGY_WEAPON_BAY_MODULE), ("WeaponLauncherBayModule", WEAPON_LAUNCHER_BAY_MODULE), ("BallisticWeaponBayModule", BALLISTIC_WEAPON_BAY_MODULE), ("AtmosphereCondenserBayModule", ATMOSPHERE_CONDENSER_BAY_MODULE), ("ProspectorBayModule", PROSPECTOR_BAY_MODULE), ("TractorBeamBayModule", TRACTOR_BEAM_BAY_MODULE), ("ParticleCollectorBayModule", PARTICLE_COLLECTOR_BAY_MODULE), ("SiphonBayModule", SIPHON_BAY_MODULE), ("WildcatterBayModule", WILDCATTER_BAY_MODULE), ("WeaponDeploymentBayModule", WEAPON_DEPLOYMENT_BAY_MODULE), ("WormholePFTLDriveModule", WORMHOLE_PFTL_DRIVE_MODULE), ("WormholePNFTLDriveModule", WORMHOLE_PNFTL_DRIVE_MODULE), ("WormholePNNFTLDriveModule", WORMHOLE_PNNFTL_DRIVE_MODULE), ("Warp1FTLDriveModule", WARP1_FTL_DRIVE_MODULE), ("Warp2FTLDriveModule", WARP2_FTL_DRIVE_MODULE), ("Warp3FTLDriveModule", WARP3_FTL_DRIVE_MODULE), ("Warp4FTLDriveModule", WARP4_FTL_DRIVE_MODULE), ("Warp5FTLDriveModule", WARP5_FTL_DRIVE_MODULE), ("Warp6FTLDriveModule", WARP6_FTL_DRIVE_MODULE), ("Warp7FTLDriveModule", WARP7_FTL_DRIVE_MODULE), ("Warp8FTLDriveModule", WARP8_FTL_DRIVE_MODULE), ("Warp9FTLDriveModule", WARP9_FTL_DRIVE_MODULE), ("SensorModule", SENSOR_MODULE), ("CapacitorModule", CAPACITOR_MODULE)];
}

/// OpenShoresMain@5972fc2 src/lib/global/world/dbcommodity.h:1084-1104 (enum SYSTEM)
pub mod sys {
    pub const COMMAND_AND_CONTROL: u8 = 0;
    pub const FUEL: u8 = 1;
    pub const MANEUVER_DRIVE: u8 = 2;
    pub const HOLD: u8 = 3;
    pub const HULL: u8 = 4;
    pub const VEHICLE_LAUNCH: u8 = 5;
    pub const LIFE_SUPPORT: u8 = 6;
    pub const POWER_PLANT: u8 = 7;
    pub const SENSOR: u8 = 8;
    pub const SHIELD: u8 = 9;
    pub const SURGERY_UNIT: u8 = 10;
    pub const TRANSPORTER: u8 = 11;
    pub const TURRET: u8 = 12;
    pub const WEAPON: u8 = 13;
    pub const FTL_DRIVE: u8 = 14;
    pub const CAPACITOR: u8 = 15;
    pub const VEHICLE_LANDING: u8 = 16;
    pub const COUNT: u8 = 17;

    /// All of them by the name they have in the TypeScript core.
    pub const ALL: &[(&str, u8)] = &[("CommandAndControl", COMMAND_AND_CONTROL), ("Fuel", FUEL), ("ManeuverDrive", MANEUVER_DRIVE), ("Hold", HOLD), ("Hull", HULL), ("VehicleLaunch", VEHICLE_LAUNCH), ("LifeSupport", LIFE_SUPPORT), ("PowerPlant", POWER_PLANT), ("Sensor", SENSOR), ("Shield", SHIELD), ("SurgeryUnit", SURGERY_UNIT), ("Transporter", TRANSPORTER), ("Turret", TURRET), ("Weapon", WEAPON), ("FTLDrive", FTL_DRIVE), ("Capacitor", CAPACITOR), ("VehicleLanding", VEHICLE_LANDING), ("Count", COUNT)];
}

pub mod game_type_names {
    pub const N1: &str = "Mesh";
    pub const N2: &str = "Jig, Door";
    pub const N3: &str = "Jig, Window";
    pub const N4: &str = "Hull";
    pub const N5: &str = "Room";
    pub const N7: &str = "Window";
    pub const N8: &str = "Landing Gear";
    pub const N9: &str = "Turbo Lift";
    pub const N10: &str = "Alert Status";
    pub const N11: &str = "Room Life Support Status";
    pub const N12: &str = "Mission Status";
    pub const N13: &str = "FTL Drive Service Panel";
    pub const N14: &str = "Life Support Service Panel";
    pub const N15: &str = "Maneuver Drive Service Panel";
    pub const N16: &str = "Power Plant Service Panel";
    pub const N17: &str = "Sensor Service Panel";
    pub const N18: &str = "Shield Service Panel";
    pub const N19: &str = "Weapon Service Panel";
    pub const N20: &str = "Command Station";
    pub const N21: &str = "Engineer Station";
    pub const N22: &str = "Fire Control Station";
    pub const N23: &str = "Helm Station";
    pub const N24: &str = "Medic Station";
    pub const N25: &str = "Navigator Station";
    pub const N26: &str = "Power Relay Station";
    pub const N27: &str = "Sensor Station";
    pub const N28: &str = "Shield Station";
    pub const N29: &str = "Transporter Station";
    pub const N30: &str = "Command Console";
    pub const N31: &str = "Engineer Console";
    pub const N32: &str = "Fire Control Console";
    pub const N33: &str = "Helm Console";
    pub const N34: &str = "Medic Console";
    pub const N35: &str = "Navigator Console";
    pub const N36: &str = "Power Relay Console";
    pub const N37: &str = "Sensor Console";
    pub const N38: &str = "Shield Console";
    pub const N39: &str = "Transporter Console";
    pub const N40: &str = "Environment Void";
    pub const N41: &str = "Camera";
    pub const N42: &str = "Troop Post";
    pub const N43: &str = "Ground Vehicle Parking Spot";
    pub const N44: &str = "Space Vehicle Parking Spot";
    pub const N45: &str = "Space Vehicle Launcher";
    pub const N46: &str = "Captain Berth";
    pub const N47: &str = "Crew Berth";
    pub const N48: &str = "Officer Berth";
    pub const N49: &str = "Passenger Berth";
    pub const N50: &str = "Troop Berth";
    pub const N51: &str = "Game Table";
    pub const N52: &str = "Contrail Emitter";
    pub const N53: &str = "Headlight Lens";
    pub const N54: &str = "Nav Light Lens";
    pub const N55: &str = "Rotating Beacon Lens";
    pub const N56: &str = "Strobe Lens";
    pub const N57: &str = "Turret";
    pub const N58: &str = "Pod Bay";
    pub const N59: &str = "Sketch";
    pub const N60: &str = "Jig, Launch Tube";
    pub const N61: &str = "Jig, Cutting";
    pub const N62: &str = "Runway";
    pub const N63: &str = "Light Bulb";
    pub const N64: &str = "World Map";
    pub const N65: &str = "Decal";
    pub const N66: &str = "Empire Flag";
    pub const N67: &str = "Empire Name";
    pub const N68: &str = "Spacecraft Name";
    pub const N69: &str = "Captain's Name";
    pub const N70: &str = "Jig, Decal";
    pub const N71: &str = "Hull Void";
    pub const N72: &str = "Room Void";
    pub const N73: &str = "Walk Path";
    pub const N74: &str = "Ladder Path";
    pub const N75: &str = "Capacitor Service Panel";
    pub const N76: &str = "Water Vehicle Parking Spot";
    pub const N77: &str = "Barrier";
    pub const N78: &str = "Space Rocket Parking Spot";
    pub const N79: &str = "Site";
    pub const N80: &str = "Tree";
    pub const N81: &str = "Shrub";
    pub const N83: &str = "Citizen Post";
    pub const N84: &str = "Livestock Post";
    pub const N85: &str = "Spacecraft Parking Spot";
    pub const N86: &str = "Designer Station";
    pub const N87: &str = "Light Lens";
    pub const N88: &str = "Berth Assignee's Name";
    pub const N89: &str = "Build Zone";
    pub const N94: &str = "Old Plan";

    /// All of them by the name they have in the TypeScript core.
    pub const ALL: &[(&str, &str)] = &[("1", N1), ("2", N2), ("3", N3), ("4", N4), ("5", N5), ("7", N7), ("8", N8), ("9", N9), ("10", N10), ("11", N11), ("12", N12), ("13", N13), ("14", N14), ("15", N15), ("16", N16), ("17", N17), ("18", N18), ("19", N19), ("20", N20), ("21", N21), ("22", N22), ("23", N23), ("24", N24), ("25", N25), ("26", N26), ("27", N27), ("28", N28), ("29", N29), ("30", N30), ("31", N31), ("32", N32), ("33", N33), ("34", N34), ("35", N35), ("36", N36), ("37", N37), ("38", N38), ("39", N39), ("40", N40), ("41", N41), ("42", N42), ("43", N43), ("44", N44), ("45", N45), ("46", N46), ("47", N47), ("48", N48), ("49", N49), ("50", N50), ("51", N51), ("52", N52), ("53", N53), ("54", N54), ("55", N55), ("56", N56), ("57", N57), ("58", N58), ("59", N59), ("60", N60), ("61", N61), ("62", N62), ("63", N63), ("64", N64), ("65", N65), ("66", N66), ("67", N67), ("68", N68), ("69", N69), ("70", N70), ("71", N71), ("72", N72), ("73", N73), ("74", N74), ("75", N75), ("76", N76), ("77", N77), ("78", N78), ("79", N79), ("80", N80), ("81", N81), ("83", N83), ("84", N84), ("85", N85), ("86", N86), ("87", N87), ("88", N88), ("89", N89), ("94", N94)];
}

/// OpenShoresMain@5972fc2 src/lib/util/audef.h:2196-2453 (QualityBoostF table; entry 0 is invalid, entry 87 is the 1x
/// baseline). The game stores these as C++ floats; the table holds the decimal literals and quality_boost_f rounds them.
#[allow(clippy::approx_constant)]
pub const QUALITY_BOOST_F: [f64; 256] = [
  0.0, 0.9, 0.915205, 0.921441, 0.926182, 0.930143, 0.9336, 0.936697,
  0.939518, 0.942118, 0.944537, 0.946801, 0.948934, 0.950951, 0.952865, 0.954688,
  0.956428, 0.958093, 0.959689, 0.961221, 0.962694, 0.964112, 0.965479, 0.966797,
  0.96807, 0.969301, 0.97049, 0.971641, 0.972756, 0.973835, 0.97488, 0.975894,
  0.976876, 0.977829, 0.978753, 0.979649, 0.980519, 0.981362, 0.982181, 0.982975,
  0.983745, 0.984493, 0.985218, 0.985921, 0.986603, 0.987264, 0.987904, 0.988525,
  0.989126, 0.989708, 0.990272, 0.990817, 0.991344, 0.991853, 0.992345, 0.99282,
  0.993277, 0.993718, 0.994143, 0.994551, 0.994944, 0.99532, 0.995681, 0.996027,
  0.996357, 0.996673, 0.996973, 0.997258, 0.997529, 0.997785, 0.998027, 0.998254,
  0.998467, 0.998666, 0.998851, 0.999022, 0.999179, 0.999322, 0.999451, 0.999566,
  0.999668, 0.999756, 0.999831, 0.999892, 0.999939, 0.999973, 0.999993, 1.0,
  1.00003, 1.00011, 1.00024, 1.00043, 1.00066, 1.00096, 1.0013, 1.0017,
  1.00215, 1.00266, 1.00322, 1.00383, 1.0045, 1.00522, 1.00599, 1.00682,
  1.0077, 1.00863, 1.00962, 1.01067, 1.01176, 1.01292, 1.01412, 1.01539,
  1.0167, 1.01807, 1.0195, 1.02098, 1.02252, 1.02411, 1.02576, 1.02746,
  1.02922, 1.03104, 1.03291, 1.03484, 1.03683, 1.03888, 1.04098, 1.04314,
  1.04536, 1.04763, 1.04997, 1.05236, 1.05481, 1.05732, 1.0599, 1.06253,
  1.06522, 1.06797, 1.07079, 1.07366, 1.0766, 1.0796, 1.08266, 1.08579,
  1.08897, 1.09223, 1.09554, 1.09893, 1.10237, 1.10588, 1.10946, 1.11311,
  1.11682, 1.1206, 1.12445, 1.12837, 1.13235, 1.13641, 1.14054, 1.14474,
  1.14901, 1.15335, 1.15777, 1.16226, 1.16683, 1.17147, 1.17619, 1.18099,
  1.18586, 1.19081, 1.19585, 1.20096, 1.20616, 1.21144, 1.2168, 1.22225,
  1.22778, 1.2334, 1.23911, 1.24491, 1.2508, 1.25678, 1.26285, 1.26902,
  1.27529, 1.28165, 1.28811, 1.29468, 1.30134, 1.30811, 1.31499, 1.32197,
  1.32906, 1.33627, 1.34359, 1.35102, 1.35857, 1.36625, 1.37404, 1.38197,
  1.39002, 1.3982, 1.40651, 1.41497, 1.42356, 1.4323, 1.44118, 1.45022,
  1.45941, 1.46876, 1.47827, 1.48796, 1.49781, 1.50784, 1.51806, 1.52847,
  1.53907, 1.54987, 1.56089, 1.57212, 1.58357, 1.59526, 1.60719, 1.61937,
  1.63181, 1.64453, 1.65754, 1.67084, 1.68446, 1.69842, 1.71271, 1.72738,
  1.74244, 1.75791, 1.77382, 1.79019, 1.80707, 1.82449, 1.84249, 1.86112,
  1.88044, 1.90052, 1.92143, 1.94327, 1.96615, 1.99021, 2.01563, 2.04263,
  2.07152, 2.1027, 2.13677, 2.17463, 2.21779, 2.26923, 2.33658, 2.5,
];

/// OpenShoresMain@5972fc2 src/lib/util/audef.h:1096-1099
pub const DENSITY_OF_METAL_HULL: f64 = 200.0 / (32.0 * 8.0);

/// OpenShoresMain@5972fc2 src/lib/util/audef.h:1176-1190 (IsNameValid rejects these characters; it also rejects empty names)
pub const NAME_FORBIDDEN_CHARS: &str = "/\\:!|%";

/// OpenShoresMain@5972fc2 src/lib/util/audef.h:719-727 (enum STREAMLINE)
pub mod streamline {
    pub const NONE: f64 = 0.0;
    pub const ATMOSPHERIC: f64 = 1.0;
    pub const SEA_SURFACE: f64 = 2.0;
    pub const SUBMERSIBLE: f64 = 3.0;
    pub const SUBTERRANEAN: f64 = 4.0;
    pub const COUNT: f64 = 5.0;
}

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:11428-11441 (AuScDoor::TypeName, indexed by DOOR_ACCESS, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:4482-4492).
/// An access value past the end can't reach it: decodeDoor reads one as Standard, as the game's reader does.
pub const DOOR_TYPE_NAMES: &[&str] = &["Automatic Door", "Door", "Turbo Lift Door", "Hull Turbo Lift Door", "Hull Door", "Decor Door", "Decor Automatic Door"];

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:26598-26620 (AuScFence::StyleName, indexed by STYLE)
pub const FENCE_STYLE_NAMES: &[&str] = &["Wood Posts", "Tee Posts", "Wire Fence on Wood Posts", "Wire Fence on Tee Posts", "Range Fence on Wood Posts", "Range Fence on Tee Posts", "Chain Link Fence", "Chain Link Fence with Razor Wire", "Split Rail Fence", "Stockade Fence", "Sand Bag Wall", "Brick Wall", "Stone Wall", "Custom Wall or Fence"];

/// A ship system by its number (`sys`).
pub type ScSystem = u8;

/// The game's quality boost (OpenShoresMain@5972fc2 src/lib/util/audef.h:2193-2456: QualityBoostF gives a C++ float, so
/// 0.9f widens to 0.89999997...), by the quality as a quint8.
pub fn quality_boost_f(q: f64) -> f64 {
    f64::from(QUALITY_BOOST_F[(to_int32(q) & 0xff) as usize] as f32)
}

/// The memory figure's whole percent of the limit as the game's report works it: perc = memSize / SizeLimitPerc(), both
/// whole numbers (OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:389-390), so 99.6% is 99 and 100.5% is 100.
/// The game reports an error only past 100 and warns from 90 (:391-404). `limit` is MAX_MEMORY_BYTES when left out.
pub fn memory_percent(bytes: f64, limit: Option<f64>) -> f64 {
    (bytes / (limit.unwrap_or(MAX_MEMORY_BYTES) / 100.0).trunc()).trunc()
}

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscdesign.cpp:2682-2710 (HullDensityFactor)
pub fn hull_density_factor(armor_level: f64, streamline: f64) -> f64 {
    let stream_fact = if streamline == streamline::ATMOSPHERIC {
        1.1
    } else if streamline == streamline::SEA_SURFACE {
        1.2
    } else if streamline == streamline::SUBMERSIBLE {
        1.3
    } else if streamline == streamline::SUBTERRANEAN {
        1.4
    } else {
        1.0
    };
    stream_fact * (armor_level + 1.0)
}

/// Pounds per cubic foot of empty hull; the armor level is 0 to 10 (OpenShoresMain@5972fc2 src/lib/data/designs/auscdesign.h:363-367).
pub fn hull_density(armor_level: f64, streamline: f64) -> f64 {
    DENSITY_OF_METAL_HULL * hull_density_factor(armor_level, streamline)
}

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscdesign.cpp:2720-2724 (PowerNeededToEngageFTLDrive(double), static)
pub fn power_needed_to_engage_ftl_drive(ftl_drive_units_to_engage_cu_ft: f64) -> f64 {
    -0.5 + ftl_drive_units_to_engage_cu_ft / 256.0
}

/// The names the module catalog (modules.rs) shows too, and the enum names of the commodities that aren't modules.
/// source: deploy/server/postgres/schema/initstatic.sql of OpenShoresMain@1c4a45c, lines 351-376, 393-401, 452, 481-482,
/// 685-694, 734-735
fn known_commodity(cid: u16) -> Option<&'static str> {
    Some(match cid {
        cid::INVALID => "CID_Invalid",
        cid::ELECTRONIC_PART => "CID_ElectronicPart",
        cid::MECHANICAL_PART => "CID_MechanicalPart",
        cid::METAL => "CID_Metal",
        cid::MAGMIUM => "CID_Magmium",
        cid::VULCIUM => "CID_Vulcium",
        cid::ADAMANTINE => "CID_Adamantine",
        cid::COMMAND_AND_CONTROL_MODULE => "Command And Control Module",
        cid::GRAVITY_DRIVE_MODULE => "Gravity Drive Module",
        cid::ROCKET_DRIVE_MODULE => "Rocket Drive Module",
        cid::METAL_HULL_MODULE => "Metal Hull",
        cid::MAGMIUM_HULL_MODULE => "Magmium Hull",
        cid::VULCIUM_HULL_MODULE => "Vulcium Hull",
        cid::ADAMANTINE_HULL_MODULE => "Adamantine Hull",
        cid::LIFE_SUPPORT_MODULE => "Life Support Module",
        cid::LIFE_SUPPORT_GRAVITY_MODULE => "Life Support Gravity Module",
        cid::HYDROGEN_POWER_PLANT_MODULE => "Hydrogen Power Plant Module",
        cid::SOLAR_ARRAY_MODULE => "Solar Array Module",
        cid::ENERGY_SHIELD_MODULE => "Energy Shield Module",
        cid::KINETIC_SHIELD_MODULE => "Kinetic Shield Module",
        cid::CLOAKING_SHIELD_MODULE => "Cloaking Shield Module",
        cid::SURGERY_MEDICAL_MODULE => "Surgery Medical Module",
        cid::GENETICS_MEDICAL_MODULE => "Genetics Medical Module",
        cid::CYBERNETICS_MEDICAL_MODULE => "Cybernetics Medical Module",
        cid::PERSONNEL_TRANSPORTER_MODULE => "Personnel Transporter Module",
        cid::VEHICLE_TRANSPORTER_MODULE => "Vehicle Transporter Module",
        cid::ENERGY_WEAPON_TURRET_MODULE => "Energy Weapon Turret Module",
        cid::WEAPON_LAUNCHER_TURRET_MODULE => "Weapon Launcher Turret Module",
        cid::BALLISTIC_WEAPON_TURRET_MODULE => "Ballistic Weapon Turret Module",
        cid::ENERGY_WEAPON_BAY_MODULE => "Energy Weapon Bay Module",
        cid::WEAPON_LAUNCHER_BAY_MODULE => "Weapon Launcher Bay Module",
        cid::BALLISTIC_WEAPON_BAY_MODULE => "Ballistic Weapon Bay Module",
        cid::ATMOSPHERE_CONDENSER_BAY_MODULE => "Atmosphere Condenser Bay Module",
        cid::PROSPECTOR_BAY_MODULE => "Prospector Bay Module",
        cid::TRACTOR_BEAM_BAY_MODULE => "Tractor Beam Bay Module",
        cid::PARTICLE_COLLECTOR_BAY_MODULE => "Particle Collector Bay Module",
        cid::SIPHON_BAY_MODULE => "Siphon Bay Module",
        cid::WILDCATTER_BAY_MODULE => "Wildcatter Bay Module",
        cid::WEAPON_DEPLOYMENT_BAY_MODULE => "Weapon Deployment Bay Module",
        cid::WORMHOLE_PFTL_DRIVE_MODULE => "Wormhole P FTL Drive Module",
        cid::WORMHOLE_PNFTL_DRIVE_MODULE => "Wormhole PN FTL Drive Module",
        cid::WORMHOLE_PNNFTL_DRIVE_MODULE => "Wormhole PNN FTL Drive Module",
        cid::WARP1_FTL_DRIVE_MODULE => "Warp 1 FTL Drive Module",
        cid::WARP2_FTL_DRIVE_MODULE => "Warp 2 FTL Drive Module",
        cid::WARP3_FTL_DRIVE_MODULE => "Warp 3 FTL Drive Module",
        cid::WARP4_FTL_DRIVE_MODULE => "Warp 4 FTL Drive Module",
        cid::WARP5_FTL_DRIVE_MODULE => "Warp 5 FTL Drive Module",
        cid::WARP6_FTL_DRIVE_MODULE => "Warp 6 FTL Drive Module",
        cid::WARP7_FTL_DRIVE_MODULE => "Warp 7 FTL Drive Module",
        cid::WARP8_FTL_DRIVE_MODULE => "Warp 8 FTL Drive Module",
        cid::WARP9_FTL_DRIVE_MODULE => "Warp 9 FTL Drive Module",
        cid::SENSOR_MODULE => "Sensor Module",
        cid::CAPACITOR_MODULE => "Capacitor Module",
        _ => return None,
    })
}

/// A module's game name (e.g. 'Warp 1 FTL Drive Module'), another known commodity's enum name ('CID_Metal'), else `CID_<n>`.
pub fn commodity_name(cid: u16) -> String {
    known_commodity(cid).map_or_else(|| format!("CID_{cid}"), str::to_owned)
}

/// OpenShoresMain@5972fc2 src/lib/global/world/dbcommodity.h:1427-1497 (ScModuleSystem); `sys::COUNT` is the "invalid" result.
pub fn sc_module_system(cid: u16) -> ScSystem {
    use cid::*;
    match cid {
        CAPACITOR_MODULE => sys::CAPACITOR,
        COMMAND_AND_CONTROL_MODULE => sys::COMMAND_AND_CONTROL,
        GRAVITY_DRIVE_MODULE | ROCKET_DRIVE_MODULE => sys::MANEUVER_DRIVE,
        METAL_HULL_MODULE | MAGMIUM_HULL_MODULE | VULCIUM_HULL_MODULE | ADAMANTINE_HULL_MODULE => sys::HULL,
        LIFE_SUPPORT_MODULE | LIFE_SUPPORT_GRAVITY_MODULE => sys::LIFE_SUPPORT,
        HYDROGEN_POWER_PLANT_MODULE | SOLAR_ARRAY_MODULE => sys::POWER_PLANT,
        ENERGY_SHIELD_MODULE | KINETIC_SHIELD_MODULE | CLOAKING_SHIELD_MODULE => sys::SHIELD,
        SURGERY_MEDICAL_MODULE | GENETICS_MEDICAL_MODULE | CYBERNETICS_MEDICAL_MODULE => sys::SURGERY_UNIT,
        PERSONNEL_TRANSPORTER_MODULE | VEHICLE_TRANSPORTER_MODULE => sys::TRANSPORTER,
        BALLISTIC_WEAPON_TURRET_MODULE | ENERGY_WEAPON_TURRET_MODULE | WEAPON_LAUNCHER_TURRET_MODULE => sys::TURRET,
        ATMOSPHERE_CONDENSER_BAY_MODULE | PARTICLE_COLLECTOR_BAY_MODULE | PROSPECTOR_BAY_MODULE | SIPHON_BAY_MODULE | WILDCATTER_BAY_MODULE
        | TRACTOR_BEAM_BAY_MODULE | ENERGY_WEAPON_BAY_MODULE | WEAPON_DEPLOYMENT_BAY_MODULE | BALLISTIC_WEAPON_BAY_MODULE
        | WEAPON_LAUNCHER_BAY_MODULE => sys::WEAPON,
        _ if is_wormhole_ftl_drive_module(cid) || is_warp_ftl_drive_module(cid) => sys::FTL_DRIVE,
        SENSOR_MODULE => sys::SENSOR,
        ELECTRONIC_PART => sys::VEHICLE_LANDING,
        MECHANICAL_PART => sys::VEHICLE_LAUNCH,
        _ => sys::COUNT,
    }
}

/// OpenShoresMain@5972fc2 src/lib/global/world/dbcommodity.h:2068-2086 (DbCommodity::IsWarpFTLDriveModule)
pub fn is_warp_ftl_drive_module(cid: u16) -> bool {
    max_warp_factor(cid).is_some()
}

/// OpenShoresMain@5972fc2 src/lib/global/world/dbcommodity.h:2112-2124 (DbCommodity::IsWormholeFTLDriveModule)
pub fn is_wormhole_ftl_drive_module(cid: u16) -> bool {
    matches!(cid, cid::WORMHOLE_PFTL_DRIVE_MODULE | cid::WORMHOLE_PNFTL_DRIVE_MODULE | cid::WORMHOLE_PNNFTL_DRIVE_MODULE)
}

/// The highest warp factor each warp module allows, `maxWarpFactor` in each case of OpenShoresMain@5972fc2
/// src/lib/data/designs/auscdesign.cpp:2473-2634: Warp 1 allows 0, up to Warp 9 and 8. None for another module.
fn max_warp_factor(cid: u16) -> Option<f64> {
    match cid {
        cid::WARP1_FTL_DRIVE_MODULE => Some(0.0),
        cid::WARP2_FTL_DRIVE_MODULE..=cid::WARP9_FTL_DRIVE_MODULE => Some(f64::from(cid - cid::WARP2_FTL_DRIVE_MODULE + 1)),
        _ => None,
    }
}

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscdesign.cpp:2466-2679 (AuScDesign::MaxCapacitorFTLSetting). The highest
/// setting available for the FTL drive, or -1 if the capacitor cannot engage it. Warp modules give a warp factor (capped
/// per module), wormhole modules 0 (P), 1 (PN) or 2 (PNN). An unrecognized module gives 0 when engageable, as the source
/// does (:2668), even though the source comment says -1.
pub fn max_capacitor_ftl_setting(ftl_drive_mod: u16, ftl_drive_q: f64, ftl_drive_units_to_engage_cu_ft: f64, capacitor_max: f64) -> f64 {
    let ftl_power_needed = power_needed_to_engage_ftl_drive(ftl_drive_units_to_engage_cu_ft) / quality_boost_f(ftl_drive_q);
    if ftl_power_needed >= capacitor_max {
        return -1.0;
    }
    if let Some(max) = max_warp_factor(ftl_drive_mod) {
        // Limited by the warp module. C++ (int) truncates toward zero.
        let warp_factor = ((capacitor_max / ftl_power_needed - 1.0) / 2.0).trunc();
        return if warp_factor > max { max } else { warp_factor };
    }
    match ftl_drive_mod {
        cid::WORMHOLE_PNFTL_DRIVE_MODULE => 1.0,
        cid::WORMHOLE_PNNFTL_DRIVE_MODULE => 2.0,
        // The P drive, and at :2668 an unrecognized module.
        _ => 0.0,
    }
}

/// GAME_TYPE_NAMES by type; None for a door, a fence, an item or a vehicle spot, whose names depend on their settings.
pub fn game_type_name(ty: u8) -> Option<&'static str> {
    static BY_TYPE: std::sync::OnceLock<[Option<&'static str>; 256]> = std::sync::OnceLock::new();
    BY_TYPE.get_or_init(|| {
        let mut t = [None; 256];
        game_type_names::ALL.iter().for_each(|(n, name)| t[n.parse::<usize>().unwrap_or(0)] = Some(*name));
        t
    })[ty as usize]
}

/// An enum name split into words: "ElectronicPart" to "Electronic Part". The commodities that aren't modules have letters alone.
fn words(name: &str) -> String {
    let mut out = String::new();
    let mut lower = false;
    for c in name.chars() {
        if lower && c.is_ascii_uppercase() {
            out.push(' ');
        }
        lower = c.is_ascii_lowercase();
        out.push(c);
    }
    out
}

/// AuScItemSpot::TypeName and AuScVehicleSpot::TypeName (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:18692-18697,
/// 18856-18861): "Item Spot, %1" or "Vehicle Spot, %1", %1 being "None" for CID_Invalid, else the commodity's name. The game
/// takes that name from its commodity table (g_Au.CommodityName). Drydock has those names for ship modules only. Known limit:
/// for another commodity it knows, Drydock uses the enum name without CID_, split into words ("Electronic Part"), which may
/// differ from the game's name; for one it doesn't know, "commodity <id>".
pub fn spot_type_name(ty: u8, commodity: u16) -> String {
    let what = match known_commodity(commodity) {
        _ if commodity == cid::INVALID => "None".to_owned(),
        Some(known) => known.strip_prefix("CID_").map_or_else(|| known.to_owned(), words),
        None => format!("commodity {commodity}"),
    };
    format!("{}, {what}", if ty == crate::format::part_types::ITEM_SPOT { "Item Spot" } else { "Vehicle Spot" })
}
