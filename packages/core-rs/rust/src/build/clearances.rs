// SPDX-License-Identifier: MIT
//! The clearances and default sizes the builders use, in one table, each with where it comes from (build/clearances.ts).
//! Distances are in feet.
//! 
//! "The archive" is the 119 readable v.7b2 blueprints (resources/Shores-of-Hazeron-v.7b2/Blueprints), and each median is
//! taken per component. Offsets are [right, forward, up] in the part's frame:
//! - a station, console or icon: from the quad's center (FaceLocation); forward is the way its user looks along the floor
//!   (for a station, from the operator to the screen; otherwise ul - ll, or against the visible side when ul - ll is more
//!   upright than level), right = forward × z, up = +z;
//! - a turret: from the center of its Base state's bounds, along its gun axis, base axis × gun axis (the way it fires) and
//!   its base axis.

use crate::format::units::FEET_PER_METER;
use std::sync::OnceLock;
use crate::js::map::JsMap;
use crate::planned::Makers;
use crate::vec3::Vec2;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

pub mod clearances_ft {
    /// How far above the floor a seated operator's place (m_Location) is: the game's seat height, 20 inches (AuStation:.
    pub const OPERATOR_SEAT_HEIGHT_FT: f64 = crate::checks::operators::SEAT_HEIGHT_FT;
    /// How far in front of a station's screen its operator is, along the floor from the quad's center (FaceLocation) to
    /// the operator's place: the community's medians, 2.33 ft over its 43 seated (quartiles 2.05 and 3.34; by ship 0.62
    /// to 3.72, the Draco's screens being beside the seat) and 3.50 ft over its 20 standing (quartiles 2.60 and 4.10; by
    /// ship 1.65 to 4.07). The game sets none: it turns the operator to face the screen from there
    /// (AuScStation::OperatorStation, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:15702-15719).
    pub const OPERATOR_DISTANCE_FT: f64 = 2.33;
    pub const OPERATOR_STAND_DISTANCE_FT: f64 = 3.5;
    /// How far below a station's center its operator's place is when no floor is found there (with one, see
    /// operatorSeatHeightFt): the community's medians, 1.50 ft over its 43 seated (quartiles 1.13 and 2.38) and 4.53 ft
    /// over its 20 standing (quartiles 3.78 and 4.58).
    pub const OPERATOR_DROP_FT: f64 = 1.5;
    pub const OPERATOR_STAND_DROP_FT: f64 = 4.53;
    /// The furthest below a new station's center a floor is taken for its own: twice the archive's largest drop (5.906 ft, 1.8 m), 11.81 ft.
    pub const OPERATOR_MAX_DROP_FT: f64 = 2.0 * 1.8 * crate::format::units::FEET_PER_METER;
    /// A medic station's or console's patient (m_PatientLoc, AuScStationMedic, OpenShoresMain@5972fc2
    /// src/lib/data/designs/auscparts.cpp:16196-16237): the archive's four medic stations, all one design (Clinic, Colony
    /// Clinic, Hospital, Atlantis), put the patient 4.26 ft on the operator's side, 3.99 ft to the left and 1.97 ft below
    /// the center. The height is only used for a patient lying down, or where no floor is found: new-part.ts patientAt
    /// puts the others on the floor or at a seat's height.
    pub const PATIENT_OFFSET_FT: [f64; 3] = [-3.994, -4.26, -1.969];
    /// A fire-control station's or console's weapon emit point (m_EmitLoc, AuScStationFireControl, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:15995-16023): the part's center.
    pub const EMIT_OFFSET_FT: [f64; 3] = [0.0, 0.0, 0.0];
    /// A space vehicle launcher's exit point (m_ExitLoc, AuScSpaceVehicleLauncher, OpenShoresMain@5972fc2
    /// src/lib/data/designs/auscparts.cpp:19071-19092): the archive's two (Atlantis, a mirrored pair) are 90 m (295.28
    /// ft) straight ahead of the launcher.
    pub const LAUNCHER_EXIT_OFFSET_FT: [f64; 3] = [0.0, 90.0 * crate::format::units::FEET_PER_METER, 0.0];
    /// A turret's points (AuScTurret, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:20469-20580; the
    /// designer's Turret Base and Turret Gun commands, src/lib/designer/commands/spacecraft/systems/ddscturretbase.cpp
    /// and ddscturretgun.cpp), medians over the archive's 14 turrets. A new turret is laid out in the archive's frame:
    /// base axis +z, gun axis +x, firing along +y (m_GunEmitVec), the way most of them are. The gunner (the turret's
    /// operator location, checks/geometry-checks.ts operatorLoc) sits 13.37 ft below the base, inside the hull. Every
    /// archive turret has pivot limits of 0, as the constructor gives. Known limitation: a new turret has only its Base
    /// state, so two of its points are off its geometry: the gun emit point, on the gun 15.7 ft ahead, and the gunner,
    /// 13.4 ft below the base, where the archive's gunners sit in a room inside the hull. Neither is checked against the
    /// design: give the turret its Gun state and move the gunner into a room void (the gunner is the turret's operator
    /// location, which station-unreachable tests).
    pub const TURRET_BASE_PIVOT_OFFSET_FT: [f64; 3] = [0.0, 0.0, 2.543];
    pub const TURRET_GUN_PIVOT_OFFSET_FT: [f64; 3] = [0.0, 1.482, 0.811];
    pub const TURRET_GUN_EMIT_OFFSET_FT: [f64; 3] = [0.0, 15.748, 1.312];
    pub const TURRET_GUNNER_OFFSET_FT: [f64; 3] = [0.0, -0.35, -13.365];
    /// How far a room void stands in from its room's walls: 0.5 m (1.64 ft).
    pub const VOID_INSET_FT: f64 = crate::checks::diagnostics_door_motion::VOID_INSET_FT;
    /// How far a room void's floor stands above its room's floor: 0.
    pub const VOID_FLOOR_INSET_FT: f64 = 0.0;
    /// How far a room void's top stands below its room's ceiling, measured straight down: 0.1 m (0.33 ft), so a sloped ceiling's void follows the slope.
    pub const VOID_CEILING_INSET_FT: f64 = 0.1 * crate::format::units::FEET_PER_METER;
    /// The thinnest a repaired room void may be on any axis: 0.5 ft, ROOM_MIN_THICKNESS_FT, the thickness under which the collision checks take a Room part for a plate rather than a room (checks/diagnostics-collision.ts hasVolume).
    pub const VOID_MIN_THICKNESS_FT: f64 = crate::geometry::walls::ROOM_MIN_THICKNESS_FT;
    /// How far the pieces of one room's void reach into each other across the cuts between them (a concave footprint, or
    /// a ceiling that isn't one plane, gives a void in several convex pieces): 0.3 m (0.98 ft), as the void-gap fix asks
    /// ("make the voids overlap where they meet, by about 1 ft (0.3 m)", checks/diagnostics-collision.ts). Voids that
    /// only touch leave the seam itself in neither: the game's inside test (TestInside, a ray down) counts a point on a
    /// shared face in neither void.
    pub const VOID_OVERLAP_FT: f64 = 0.3 * crate::format::units::FEET_PER_METER;
    /// A usual room void, floor to ceiling, which the builders keep to (the low-headroom check speaks up under 2 m): 2.8 m (9.19 ft), the
    /// wiki's 3 m room less a 0.1 m inset at the floor and at the ceiling (checks/diagnostics-pathing.ts
    /// HEADROOM_VOID_FT, which this is). The archive's Atlantis builds its decks exactly so.
    pub const HEADROOM_FT: f64 = crate::checks::diagnostics_pathing::HEADROOM_VOID_FT;
    /// The OpenShores wiki's room height: at least 3 m (9.84 ft) floor to ceiling (SD).
    pub const HEADROOM_GUIDE_FT: f64 = 3.0 * crate::format::units::FEET_PER_METER;
    /// How near a door switch someone must stand to use it: the game shows and works door switches within 3 m (9.84 ft;
    /// OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:4905, and for buildings OpenShoresMain@5972fc2
    /// src/lib/atom/entities/structures/dabd.cpp:5585; checks/diagnostics-pathing.ts SWITCH_REACH_FT, which this is).
    pub const SWITCH_REACH_FT: f64 = crate::checks::diagnostics_pathing::SWITCH_REACH_FT;
    /// How far above the floor walk paths run: 0.5 m (1.64 ft).
    pub const PATH_HEIGHT_FT: f64 = 0.5 * crate::format::units::FEET_PER_METER;
    /// The narrowest and lowest door a builder makes: 38 in by 2 m (3.17 by 6.56 ft).
    pub const DOOR_MIN_WIDTH_FT: f64 = 38.0 / 12.0;
    pub const DOOR_MIN_HEIGHT_FT: f64 = crate::checks::diagnostics_door_motion::DOOR_MIN_HEIGHT_FT;
    /// How high a door switch (m_OpLoc1, m_OpLoc2) is above the door's floor (the bottom of its closed mesh): 1.15 m (3.77 ft).
    pub const SWITCH_HEIGHT_FT: f64 = 1.15 * crate::format::units::FEET_PER_METER;
    /// How far a doorway void (a room void tied to its door's Open state) stands in from the opening's jambs: 0.2 m (0.66 ft).
    pub const DOORWAY_INSET_FT: f64 = 0.2 * crate::format::units::FEET_PER_METER;
    /// How far outside the hull a hull door's walk path ends: past the hull's collision margin (d_ObstructMargin, 2 ft,
    /// OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:46; geometry/silhouette.ts OBSTRUCT_MARGIN_FT) and one
    /// silhouette pixel more (0.5 m, OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:201-219; PIXEL_FT), as the
    /// lookup can read a pixel off. Closer in, the end is inside the hull's collision while the door is shut, and NPCs
    /// outside can't reach the door (checks/diagnostics-pathing.ts hull-door-outside). Scout's door 7 ends its path 2.6
    /// ft out.
    pub const HULL_DOOR_OUTSIDE_FT: f64 = crate::geometry::silhouette::OBSTRUCT_MARGIN_FT + crate::geometry::silhouette::PIXEL_FT;
    /// The floor a console needs about its center: 3.48 ft (1.06 m) to the nearest wall of its room void, level.
    pub const CONSOLE_CLEARANCE_FT: f64 = 3.48;
    /// How high a station's screen stands above its room's floor: 0.8 m (2.62 ft), desk height.
    pub const STATION_DESK_HEIGHT_FT: f64 = 0.8 * crate::format::units::FEET_PER_METER;
    /// How thick a door's closed slab is: 0.2 m (0.66 ft), about the median over the archive's 123 doors' closed meshes
    /// (their thinnest extent, 0.70 ft; Scout's door 7 is 1.1 ft). addDoorBetween makes the slab at least this thick, so
    /// a door between rooms whose walls touch stands proud of both, and never lies in a wall's plane.
    pub const DOOR_THICKNESS_FT: f64 = 0.2 * crate::format::units::FEET_PER_METER;
    /// The opacity of a new void's faces: 0.25, as every void in Scout and the archive's voids at large store it (test/build-conventions.test.ts).
    pub const VOID_OPACITY: f64 = 0.25;
}

/// The posture a new station's operator takes when none is given, by type name (OPERATOR_POSITION, OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.h:6361-6368: 2 SitStationary, 4 StandStationary): what the community's designs use most
/// for that kind. Counts as [Sit, SitSwivel3D, SitStationary, Stand, StandStationary]: Command [1,0,7,1,1], Designer
/// [1,0,2,1,0], Engineer [0,0,5,1,2], FireControl [0,0,6,0,2], Helm and Navigator [0,0,5,0,1], PowerRelay [0,0,4,0,1],
/// Sensor [0,0,4,1,1], Shield [0,0,2,0,1], Medic [0,0,0,2,2] and Transporter [0,0,1,1,1]. The last two stand more than
/// they sit, and Stand and StandStationary tie; StandStationary is the one used more overall (13 to 7). Three to ten
/// examples each, so a habit and not a rule. The game's constructor gives Sit (OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.cpp:15530-15534). test/operators.test.ts recounts them.
pub mod station_posture {
    pub const STATION_COMMAND: f64 = 2.0;
    pub const STATION_DESIGNER: f64 = 2.0;
    pub const STATION_ENGINEER: f64 = 2.0;
    pub const STATION_FIRE_CONTROL: f64 = 2.0;
    pub const STATION_HELM: f64 = 2.0;
    pub const STATION_MEDIC: f64 = 4.0;
    pub const STATION_NAVIGATOR: f64 = 2.0;
    pub const STATION_POWER_RELAY: f64 = 2.0;
    pub const STATION_SENSOR: f64 = 2.0;
    pub const STATION_SHIELD: f64 = 2.0;
    pub const STATION_TRANSPORTER: f64 = 4.0;

    /// All of them by the name they have in the TypeScript core.
    pub const ALL: &[(&str, f64)] = &[("StationCommand", STATION_COMMAND), ("StationDesigner", STATION_DESIGNER), ("StationEngineer", STATION_ENGINEER), ("StationFireControl", STATION_FIRE_CONTROL), ("StationHelm", STATION_HELM), ("StationMedic", STATION_MEDIC), ("StationNavigator", STATION_NAVIGATOR), ("StationPowerRelay", STATION_POWER_RELAY), ("StationSensor", STATION_SENSOR), ("StationShield", STATION_SHIELD), ("StationTransporter", STATION_TRANSPORTER)];
}

/// The size a new quad part of a given type gets when none is given, by type name: the median over that type's quads in
/// the 119 v.7b2 archive blueprints, for every type with at least three there, each a round metric size (a few, marked,
/// are not). The game's designer has no default (a quad is dragged out corner to corner). Taken per type, not per family:
/// a berth is 1 by 2 m but a tree 4 by 4 m, a console 1 by 1.7 m but a status screen 0.2 by 0.3 m. The Light Bulb is left
/// out: its 400 by 200 m quad is the area it lights, which is the room's, not a default. Types not listed take
/// DEFAULT_QUAD_SIZE_FT by family. test/build-conventions.test.ts recomputes each.
pub fn quad_size_by_type_ft() -> &'static JsMap<String, Vec2> {
    static SIZES: OnceLock<JsMap<String, Vec2>> = OnceLock::new();
    SIZES.get_or_init(|| {
        [
            // Consoles: the floor spot the game draws a console model on.
            ("ConsoleCommand", 1.0, 1.7),
            ("ConsoleEngineer", 1.0, 1.7),
            ("ConsoleFireControl", 1.0, 1.7),
            ("ConsoleHelm", 1.0, 1.7),
            ("ConsoleNavigator", 1.0, 1.7),
            ("ConsoleSensor", 1.0, 1.7),
            ("ConsoleTransporter", 1.0, 1.7),
            // Stations: screens, over a desk.
            ("StationDesigner", 1.0, 0.6),
            ("StationHelm", 1.0, 0.5),
            ("StationMedic", 1.6, 0.8245),
            ("StationNavigator", 1.0, 0.5),
            ("StationSensor", 1.0, 0.5),
            // Berths: one person lying down.
            ("BerthCapt", 1.0, 2.0),
            ("BerthCrew", 1.0, 2.0),
            ("BerthOfficer", 1.0, 2.0),
            ("BerthPassenger", 1.0, 2.0),
            ("BerthTroop", 1.0, 2.0),
            // Screens and panels.
            ("StatusAlert", 0.2, 0.3),
            ("StatusLifeSupport", 0.6, 0.4243),
            ("StatusMission", 0.8, 0.4),
            ("StatusWorldMap", 2.0, 1.0),
            ("PanelCapacitor", 0.6, 0.6),
            ("PanelLifeSupport", 0.6, 0.6),
            ("PanelManeuverDrive", 0.6, 0.6),
            ("PanelPowerPlant", 0.6, 0.6),
            ("PanelSensor", 0.6, 0.6),
            ("PanelFTLDrive", 0.95, 0.95),
            ("CaptName", 3.4, 0.4),
            ("EmpireName", 6.0, 1.0),
            ("ShipName", 6.0, 2.0),
            // Posts, spots and the rest.
            ("CitizenPost", 1.0, 1.0),
            ("TroopPost", 1.0, 1.0),
            ("LivestockPost", 2.0, 3.0),
            ("Camera", 0.5, 0.5),
            ("EmpireFlag", 4.0, 4.0),
            ("GameTable", 4.0, 4.0),
            ("Tree", 4.0, 4.0),
            ("Shrub", 2.0, 2.0),
            ("ContrailEmitter", 4.0, 4.0),
            ("PodBay", 5.0, 5.0),
            ("RocketParkingSpot", 10.0, 10.0),
            ("GroundVehicleParkingSpot", 6.0, 12.0),
            ("SpaceVehicleParkingSpot", 12.0, 17.0),
            ("SpacecraftParkingSpot", 72.5424, 72.5424),
        ]
        .into_iter()
        .map(|(name, w, h)| (name.to_owned(), meters(w, h)))
        .collect()
    })
}

/// The size a new quad part gets when none is given, by the class it derives from (format/parts.ts partFamily).
pub fn default_quad_size_ft() -> &'static JsMap<DEFAULTQUADSIZEFTItemKey, Vec2> {
    static SIZES: OnceLock<JsMap<DEFAULTQUADSIZEFTItemKey, Vec2>> = OnceLock::new();
    SIZES.get_or_init(|| {
        use DEFAULTQUADSIZEFTItemKey::*;
        [(Screen, meters(0.6, 0.4)), (Station, meters(1.0, 0.6)), (Console, meters(1.0, 1.7)), (Icon, meters(2.0, 2.0)), (Post, meters(1.0, 1.0))].into_iter().collect()
    })
}

/// [width, height] in feet: width along a quad's right edge (lr − ll), height along its up edge (ul − ll).
pub type QuadSize = Vec2;

named! {
    pub enum DEFAULTQUADSIZEFTItemKey {
        Screen = "screen",
        Station = "station",
        Console = "console",
        Icon = "icon",
        Post = "post",
    }
}

fn meters(w: f64, h: f64) -> QuadSize {
    [w * FEET_PER_METER, h * FEET_PER_METER]
}
