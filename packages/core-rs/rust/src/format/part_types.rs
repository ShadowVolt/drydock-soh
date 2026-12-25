// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The part-type numbers by name (format/part-types.ts): the one place source code gets a part type's number from. The
//! names are the PART_TYPE enumerators without their Part_ prefix (OpenShoresMain@063e763
//! src/lib/data/designs/auscparts.h:1327-1423), which parts.rs's `part_type_name` gives too. WALK_PATH and LADDER are
//! short names for PATH_WALK and PATH_LADDER.
//!
//! The game's PART_TYPE goes on Part_ItemSpot = 92, Part_VehicleSpot (93) and Part_OldPlan (94), with nothing at 90 or
//! 91 (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:1418-1422). A part stored as 90 or 91 at part version
//! 0x12 or later is a Hazeron Starship spot, which the game reads as 92 or 93 (StarshipPartType, OpenShoresMain@063e763
//! src/lib/data/designs/auscparts.cpp:782-792); parts.rs `read_parts` does the same.

macro_rules! part_types {
    ($($rust:ident $name:literal $n:literal)*) => {
        $(pub const $rust: u8 = $n;)*
        /// Every name with its number, in the TypeScript table's order.
        pub const PART_TYPES: &[(&str, u8)] = &[$(($name, $n)),*];
    };
}

part_types! {
    MESH "Mesh" 1
    DOOR_JIG "DoorJig" 2
    WINDOW_JIG "WindowJig" 3
    HULL "Hull" 4
    ROOM "Room" 5
    DOOR "Door" 6
    WINDOW "Window" 7
    LANDING_GEAR "LandingGear" 8
    LIFT "Lift" 9
    STATUS_ALERT "StatusAlert" 10
    STATUS_LIFE_SUPPORT "StatusLifeSupport" 11
    STATUS_MISSION "StatusMission" 12
    PANEL_FTL_DRIVE "PanelFTLDrive" 13
    PANEL_LIFE_SUPPORT "PanelLifeSupport" 14
    PANEL_MANEUVER_DRIVE "PanelManeuverDrive" 15
    PANEL_POWER_PLANT "PanelPowerPlant" 16
    PANEL_SENSOR "PanelSensor" 17
    PANEL_SHIELD "PanelShield" 18
    PANEL_WEAPON "PanelWeapon" 19
    STATION_COMMAND "StationCommand" 20
    STATION_ENGINEER "StationEngineer" 21
    STATION_FIRE_CONTROL "StationFireControl" 22
    STATION_HELM "StationHelm" 23
    STATION_MEDIC "StationMedic" 24
    STATION_NAVIGATOR "StationNavigator" 25
    STATION_POWER_RELAY "StationPowerRelay" 26
    STATION_SENSOR "StationSensor" 27
    STATION_SHIELD "StationShield" 28
    STATION_TRANSPORTER "StationTransporter" 29
    CONSOLE_COMMAND "ConsoleCommand" 30
    CONSOLE_ENGINEER "ConsoleEngineer" 31
    CONSOLE_FIRE_CONTROL "ConsoleFireControl" 32
    CONSOLE_HELM "ConsoleHelm" 33
    CONSOLE_MEDIC "ConsoleMedic" 34
    CONSOLE_NAVIGATOR "ConsoleNavigator" 35
    CONSOLE_POWER_RELAY "ConsolePowerRelay" 36
    CONSOLE_SENSOR "ConsoleSensor" 37
    CONSOLE_SHIELD "ConsoleShield" 38
    CONSOLE_TRANSPORTER "ConsoleTransporter" 39
    ENVIRONMENT_VOID "EnvironmentVoid" 40
    CAMERA "Camera" 41
    TROOP_POST "TroopPost" 42
    GROUND_VEHICLE_PARKING_SPOT "GroundVehicleParkingSpot" 43
    SPACE_VEHICLE_PARKING_SPOT "SpaceVehicleParkingSpot" 44
    SPACE_VEHICLE_LAUNCHER "SpaceVehicleLauncher" 45
    BERTH_CAPT "BerthCapt" 46
    BERTH_CREW "BerthCrew" 47
    BERTH_OFFICER "BerthOfficer" 48
    BERTH_PASSENGER "BerthPassenger" 49
    BERTH_TROOP "BerthTroop" 50
    GAME_TABLE "GameTable" 51
    CONTRAIL_EMITTER "ContrailEmitter" 52
    HEADLIGHT_LENS "HeadlightLens" 53
    NAV_LIGHT_LENS "NavLightLens" 54
    ROTATING_BEACON_LENS "RotatingBeaconLens" 55
    STROBE_LENS "StrobeLens" 56
    TURRET "Turret" 57
    POD_BAY "PodBay" 58
    SKETCH "Sketch" 59
    LAUNCH_TUBE_JIG "LaunchTubeJig" 60
    CUTTING_JIG "CuttingJig" 61
    SPACE_VEHICLE_LANDING_SYSTEM "SpaceVehicleLandingSystem" 62
    LIGHT_BULB "LightBulb" 63
    STATUS_WORLD_MAP "StatusWorldMap" 64
    DECAL "Decal" 65
    EMPIRE_FLAG "EmpireFlag" 66
    EMPIRE_NAME "EmpireName" 67
    SHIP_NAME "ShipName" 68
    CAPT_NAME "CaptName" 69
    DECAL_JIG "DecalJig" 70
    HULL_VOID "HullVoid" 71
    ROOM_VOID "RoomVoid" 72
    PATH_WALK "PathWalk" 73
    WALK_PATH "WalkPath" 73
    PATH_LADDER "PathLadder" 74
    LADDER "Ladder" 74
    PANEL_CAPACITOR "PanelCapacitor" 75
    WATER_VEHICLE_PARKING_SPOT "WaterVehicleParkingSpot" 76
    BARRIER "Barrier" 77
    ROCKET_PARKING_SPOT "RocketParkingSpot" 78
    SITE "Site" 79
    TREE "Tree" 80
    SHRUB "Shrub" 81
    FENCE "Fence" 82
    CITIZEN_POST "CitizenPost" 83
    LIVESTOCK_POST "LivestockPost" 84
    SPACECRAFT_PARKING_SPOT "SpacecraftParkingSpot" 85
    STATION_DESIGNER "StationDesigner" 86
    LIGHT_LENS "LightLens" 87
    BERTH_NAME "BerthName" 88
    BUILD_ZONE "BuildZone" 89
    ITEM_SPOT "ItemSpot" 92
    VEHICLE_SPOT "VehicleSpot" 93
    OLD_PLAN "OldPlan" 94
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::parts::{class_of, part_type_name};

    #[test]
    fn part_types_matches_part_type_name_for_every_known_type() {
        let short = |n: &str| match n {
            "WalkPath" => "PathWalk",
            "Ladder" => "PathLadder",
            _ => n,
        }.to_owned();
        for (name, t) in PART_TYPES {
            assert_eq!(part_type_name(*t), short(name));
        }
        let known = (0..=255u8).filter(|t| class_of(*t).is_some()).count();
        assert_eq!(known, PART_TYPES.len() - 2);
    }
}
