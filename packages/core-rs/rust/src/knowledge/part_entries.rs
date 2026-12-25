// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
// Collision and pathing guidance paraphrased from the OpenShores wiki (https://wiki.openshores.net/wiki/Designer,
// /wiki/Design_Parts, /wiki/Spacecraft_Design), CC BY-SA 4.0.
//! What the part reference says of each part type, and of each setting (knowledge/parts.ts ENTRIES and MEANING): text,
//! and the values the game's constructors give. parts.rs makes the reference of it.

use super::parts::Placement;

/// A setting's default.
#[derive(Clone, Copy)]
pub(super) enum Default_ {
    Num(f64),
    Bool(bool),
    Text(&'static str),
    Three([f64; 3]),
}
use Default_::*;

pub(super) struct Entry {
    pub ty: u8,
    /// The class's TypeName (auscparts.cpp).
    pub title: &'static str,
    pub purpose: &'static str,
    pub requires: &'static [&'static str],
    pub placement: Option<Placement>,
    /// Each setting's default, by name.
    pub defaults: &'static [(&'static str, Default_)],
    /// Setting meanings that replace the shared ones for this type.
    pub meanings: &'static [(&'static str, &'static str)],
    pub source: &'static str,
}

/// What each setting means, by name; a type's own entry can say more.
pub(super) const MEANING: &[(&str, &str)] = &[
    ("assoc_part", "The id of the part this one is tied to; 0 for none."),
    ("assoc_state", "The state of the tied part in which this part counts (a door is Open at 10, landing gear Retracted at 10)."),
    ("light", "How the room is lit when the ship is first built: Dark, Bright or Dim."),
    ("sunlit", "Whether the room is lit by the sun as well as by its own lights (\"Interior is sunlit\" in the room properties)."),
    ("door_access", "How the door works: Automatic doors open when someone is near and close when clear; Standard doors only open from a switch; Lift doors open onto a lift stop; Hull and Hull Lift doors lead outside; Decor and Decor Automatic doors are for show: NPCs never work them, they have no stop name and never serve a lift stop, and the door checks in the game skip them (a Decor Automatic door still opens by itself, unless it starts locked)."),
    ("door_locked", "The door starts locked when the ship is built (not used on hull and lift doors)."),
    ("door_remote_ship", "The door opens on a remote door request from a spacecraft."),
    ("door_remote_vehicle", "The door opens on a remote door request from a vehicle."),
    ("door_stop", "For a lift door: the name of the lift stop it opens onto; empty for any other door."),
    ("lift_gravity", "The gravity in the lift car: Natural (from the surroundings), Artificial or Zero."),
    ("posture", "How the operator sits or stands at the station, and whether they can turn."),
    ("module", "The commodity id of the module fitted here; 0 for none."),
    ("effect", "Which of the role's surface effects this station animates, counting from 0."),
    ("patient_posture", "How the patient sits, stands or lies at the medic station."),
    ("gravity", "The gravity in the room void: Natural (from the surroundings), Artificial (towards the floor whenever power or life support with gravity is on) or Zero."),
    ("gravity_up", "The up direction for artificial gravity, as [x, y, z]; [0, 0, 1] is the design's +z."),
    ("access", "A byte: its low 4 bits pick the hold that can be reached from the void (0 Inaccessible, 1 Armory, 2 Bar, 3 Feeder, 4 Fuel Coupling, 5 Vehicle Bay, 6 Hold, 7 Pantry, 8 Pharmacy, 9 Wardrobe); its high 4 bits restrict who may enter (0x10 captain and officers, 0x20 crew, 0x40 passengers, 0x80 troops), and 0 there lets everyone in."),
    ("color", "The light color as [red, green, blue], each from 0 to 1."),
    ("fade_linear", "How fast the light fades with distance (the linear term)."),
    ("fade_square", "How fast the light fades with the square of the distance."),
    ("inner_cone", "Half-angle in degrees of the fully lit cone around the aim direction; 180 lights every direction."),
    ("outer_cone", "Half-angle in degrees beyond which the light gives none; 180 lights every direction."),
    ("grade", "How the ground under the site is shaped: Terrain (left as it is), Level, Fill or Cut."),
    ("grass", "What happens to grass on the site: Remove, Leave, Mow or Lawn."),
    ("pavement", "The pavement texture, a WORLDTEX_TYPE number; 0 is Construction Zone."),
    ("shrubs", "Whether natural shrubs on the site are removed or left."),
    ("blend", "How the ground texture blends where faces glow: Linear or Cosine."),
    ("trees", "Whether natural trees on the site are removed or left."),
    ("rocks", "Whether natural rocks on the site are removed or left."),
    ("plant", "The commodity id of the plant; 0 picks one at random."),
    ("fence_style", "The look of the fence: posts, wire, chain link, rails or walls, or Custom."),
    ("commodity", "The commodity id the spot holds."),
    ("rotation", "The rotation of the item at the spot, a number as the client stores it (radians, by its values)."),
    ("switch", "The spot's switch: Off, On or None."),
];

/// Every part type's entry, by type number.
pub(super) static ENTRIES: &[Entry] = &[
    // Mesh
    Entry {
        ty: 1,
        title: "Mesh",
        purpose: "Plain visible geometry with no special role, for furniture, trim and fittings. It adds no collision, so it does not stop people walking through it.",
        requires: &["every vertex inside the hull (mesh-outside-hull)"],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:9401 (constructor), 9491 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1260-1281",
    },
    // DoorJig
    Entry {
        ty: 2,
        title: "Jig, Door",
        purpose: "A cutting shape that makes a door: jig-cutting a hull or room with it cuts the opening and builds a door from the faces inside the jig. Jigs are removed when the design is finalized.",
        requires: &["a hull or room part to cut"],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:9528 (constructor), 9582 (TypeName), 1938-2066 (JigCutParts); OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:3815-3833",
    },
    // WindowJig
    Entry {
        ty: 3,
        title: "Jig, Window",
        purpose: "A cutting shape that makes a window: jig-cutting a hull or room with it cuts the opening and builds window panes inside the jig. Jigs are removed when the design is finalized.",
        requires: &["a hull or room part to cut"],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:9597 (constructor), 9651 (TypeName), 2066-2165 (JigCutParts)",
    },
    // Hull
    Entry {
        ty: 4,
        title: "Hull",
        purpose: "The outer shell of the craft, which defines its shape, its volume and its collision. Every design needs at least one hull part, and every other part must sit inside the hull.",
        requires: &[
            "at least one hull part in the design (no-hull)",
            "all hull parts joined into one body (hull-separate)",
            "inside the build limits (hull-out-of-bounds-*)",
        ],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:9666 (constructor), 9730 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:516-525, 667-743, 1318-1415",
    },
    // Room
    Entry {
        ty: 5,
        title: "Room",
        purpose: "The visible inside walls, floor and ceiling of a room. A room adds no collision, so it needs a room void inside it for people to walk in.",
        requires: &[
            "a group name, which names the room for lighting (room-mesh-no-group)",
            "a room void inside it, a little in from its walls",
            "at least one vertex inside the hull (outside-hull)",
        ],
        placement: None,
        defaults: &[("light", Num(1.0)), ("sunlit", Bool(true))],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:10021-10025 (constructor: INTLIGHT_Bright, sunlit), 10039-10046 (operator>>), 10102 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1171-1175",
    },
    // Door
    Entry {
        ty: 6,
        title: "Door",
        purpose: "A door that opens and closes, with a mesh for its Closed and Open states. People pass through it when it is open, and closing it blocks the way.",
        requires: &[
            "an Open state (door-no-open-state)",
            "a room void tied to its Open state, filling the doorway (door-open-no-room-void)",
            "for a hull door, a hull void tied to its Open state reaching outside (hull-door-open-no-hull-void)",
            "a walk path through it tied to its Open state, with each end in a void not tied to the door",
            "switches within reach of a walk-path node, unless it is automatic",
            "for a lift door, a stop name that a lift has (lift-door-no-stop)",
        ],
        placement: None,
        defaults: &[("door_access", Num(0.0)), ("door_locked", Bool(false)), ("door_remote_ship", Bool(false)), ("door_remote_vehicle", Bool(false)), ("door_stop", Text(""))],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:11204-11208 (constructor: DOOR_Automatic, no bits), 11228-11372 (stream), 3296-3332 (MakeDoor); OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:4482-4519; OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1524-1596",
    },
    // Window
    Entry {
        ty: 7,
        title: "Window",
        purpose: "Glass panes, usually made by cutting with a window jig. A window keeps a silhouette that the game's IsPathBlocked test checks, so a path through it counts as blocked.",
        requires: &[
            "a group name if it is transparent, so room lighting lights it (window-no-group)",
            "at least one vertex inside the hull (outside-hull)",
        ],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:12005 (constructor), 12083 (TypeName), 2066-2165 (JigCutParts); OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:4727 (m_Silhouette, used by IsPathBlocked); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1176-1180",
    },
    // LandingGear
    Entry {
        ty: 8,
        title: "Landing Gear",
        purpose: "Gear the craft stands on when landed, with a mesh for its Extended and Retracted states. Its Extended state blocks movement like the hull.",
        requires: &["an Extended and a Retracted state"],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:12184 (constructor), 12197-12229 (stream), 12265 (TypeName), 3453-3489 (MakeLandingGear); OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:4823-4839",
    },
    // Lift
    Entry {
        ty: 9,
        title: "Turbo Lift",
        purpose: "A turbo lift car that carries people between named stops, each served by a lift door. The designer checks note a lift that has no other route between its stops (lift-no-backup).",
        requires: &[
            "at least one stop (lift-no-stops)",
            "a lift door at each stop, named after the stop (lift-stop-no-door)",
            "a group name for lighting and air pressure (lift-no-group)",
            "a room void state inside the car",
        ],
        placement: None,
        defaults: &[("lift_gravity", Num(0.0))],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:12541-12544 (constructor: G_Natural), 12561-12636 (stream), 12680 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:4997-5013; OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1161-1165, 1474-1504; checks/catalogue.ts lift-no-backup",
    },
    // StatusAlert
    Entry {
        ty: 10,
        title: "Alert Status",
        purpose: "A screen that shows the craft's alert status.",
        requires: &[],
        placement: Some(Placement::WallQuad),
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:14670 (constructor), 14724 (TypeName); OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:3534",
    },
    // StatusLifeSupport
    Entry {
        ty: 11,
        title: "Room Life Support Status",
        purpose: "A screen that shows the air pressure in one room, and whether life support works.",
        requires: &["tied to the room void whose status it shows (per the OpenShores wiki)"],
        placement: None,
        defaults: &[("assoc_part", Num(0.0))],
        meanings: &[("assoc_part", "The room void whose life support status the screen shows; 0 for none.")],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:14739-14742 (constructor: m_PartId 0), 14800 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:5657",
    },
    // StatusMission
    Entry {
        ty: 12,
        title: "Mission Status",
        purpose: "A screen that shows where the craft is, where it goes and when it arrives, its worst system and what is left of its structure.",
        requires: &[],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:14827 (constructor), 14881 (TypeName); OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:3152",
    },
    // PanelFTLDrive
    Entry {
        ty: 13,
        title: "FTL Drive Service Panel",
        purpose: "A service panel for an FTL drive, which crew use to repair it.",
        requires: &["tied to an engineer station (service-panel-unassociated)"],
        placement: None,
        defaults: &[("assoc_part", Num(0.0))],
        meanings: &[("assoc_part", "The engineer station whose FTL drive this panel services; 0 for none, which blocks finalize.")],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:14971-14974 (constructor: m_PartId 0), 15035 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1598-1613",
    },
    // PanelLifeSupport
    Entry {
        ty: 14,
        title: "Life Support Service Panel",
        purpose: "A service panel for the life support system, which crew use to repair it.",
        requires: &[],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:15063 (constructor), 15117 (TypeName)",
    },
    // PanelManeuverDrive
    Entry {
        ty: 15,
        title: "Maneuver Drive Service Panel",
        purpose: "A service panel for the maneuver drive, which crew use to repair it.",
        requires: &[],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:15138 (constructor), 15192 (TypeName)",
    },
    // PanelPowerPlant
    Entry {
        ty: 16,
        title: "Power Plant Service Panel",
        purpose: "A service panel for the power plant, which crew use to repair it.",
        requires: &[],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:15213 (constructor), 15267 (TypeName)",
    },
    // PanelSensor
    Entry {
        ty: 17,
        title: "Sensor Service Panel",
        purpose: "A service panel for the sensors, which crew use to repair them.",
        requires: &[],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:15288 (constructor), 15342 (TypeName)",
    },
    // PanelShield
    Entry {
        ty: 18,
        title: "Shield Service Panel",
        purpose: "A service panel for the shields, which crew use to repair them.",
        requires: &[],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:15363 (constructor), 15417 (TypeName)",
    },
    // PanelWeapon
    Entry {
        ty: 19,
        title: "Weapon Service Panel",
        purpose: "A service panel for a weapon, which crew use to repair it.",
        requires: &["tied to a fire control station (service-panel-unassociated)"],
        placement: None,
        defaults: &[("assoc_part", Num(0.0))],
        meanings: &[("assoc_part", "The fire control station whose weapon this panel services; 0 for none, which blocks finalize.")],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:15438-15441 (constructor: m_PartId 0), 15502 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1598-1613",
    },
    // StationCommand
    Entry {
        ty: 20,
        title: "Command Station",
        purpose: "The captain's command station: a screen with an operator position in front of it.",
        requires: &[
            "an operator position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)",
            "no more than the station limit (too-many-command-stations)",
        ],
        placement: None,
        defaults: &[("posture", Num(0.0)), ("module", Num(0.0))],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:15530-15534 (AuScStation constructor), 15552-15565 (stream), 15772, 15826 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1017-1021",
    },
    // StationEngineer
    Entry {
        ty: 21,
        title: "Engineer Station",
        purpose: "An engineer's station: a screen with an operator position. It is recommended once the power plant and maneuver drive together exceed 100 m³, and the finalize report warns without one.",
        requires: &[
            "an operator position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)",
            "recommended when the power plant and maneuver drive together exceed 100 m³; without one the report warns (engineer-needed)",
            "an FTL drive service panel tied to it, for each FTL drive panel",
        ],
        placement: None,
        defaults: &[("posture", Num(0.0)), ("module", Num(0.0)), ("effect", Num(0.0))],
        meanings: &[("effect", "Which of the 4 FTL surface effects this station animates, counting from 0.")],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:15908-15911 (constructor: m_WhichEffect 0), 15969 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:863-867; OpenShoresMain@5972fc2 src/lib/designer/spacecraft/systems/auscconsolemoduledlg.cpp:39-62",
    },
    // StationFireControl
    Entry {
        ty: 22,
        title: "Fire Control Station",
        purpose: "A gunner's station: a screen with an operator position, from which a weapon is fired. It stores the point the weapon fires from.",
        requires: &[
            "an operator position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)",
            "a weapon service panel tied to it, for each weapon panel",
        ],
        placement: None,
        defaults: &[("posture", Num(0.0)), ("module", Num(0.0)), ("effect", Num(0.0))],
        meanings: &[("effect", "Which of the 10 weapon surface effects this station animates, counting from 0.")],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:15995-15998 (constructor: m_WhichEffect 0), 16063 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:6657-6658",
    },
    // StationHelm
    Entry {
        ty: 23,
        title: "Helm Station",
        purpose: "The pilot's station: a screen with an operator position, from which the craft is flown. Every spacecraft needs one.",
        requires: &[
            "at least one helm station or helm console in the design (no-helm)",
            "an operator position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)",
        ],
        placement: None,
        defaults: &[("posture", Num(0.0)), ("module", Num(0.0))],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16128 (constructor), 16182 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:320-326 (HasHelm), 564-568",
    },
    // StationMedic
    Entry {
        ty: 24,
        title: "Medic Station",
        purpose: "A medic's station: a screen with an operator position and a patient position, where the injured are treated.",
        requires: &["an operator position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)"],
        placement: None,
        defaults: &[("posture", Num(0.0)), ("module", Num(0.0)), ("patient_posture", Num(2.0))],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16196-16199 (constructor: Patient_Stand), 16224-16237 (stream), 16278 (TypeName)",
    },
    // StationNavigator
    Entry {
        ty: 25,
        title: "Navigator Station",
        purpose: "The navigator's station: a screen with an operator position.",
        requires: &["an operator position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)"],
        placement: None,
        defaults: &[("posture", Num(0.0)), ("module", Num(0.0))],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16436 (constructor), 16490 (TypeName)",
    },
    // StationPowerRelay
    Entry {
        ty: 26,
        title: "Power Relay Station",
        purpose: "A power relay station: a screen with an operator position.",
        requires: &["an operator position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)"],
        placement: None,
        defaults: &[("posture", Num(0.0)), ("module", Num(0.0))],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16504 (constructor), 16558 (TypeName)",
    },
    // StationSensor
    Entry {
        ty: 27,
        title: "Sensor Station",
        purpose: "The station that runs the sensors: a screen with an operator position.",
        requires: &[
            "needed when the design has sensors (sensor-no-station)",
            "hull volume allocated to sensors (sensor-no-volume)",
            "an operator position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)",
        ],
        placement: None,
        defaults: &[("posture", Num(0.0)), ("module", Num(0.0))],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16572 (constructor), 16626 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:883-891",
    },
    // StationShield
    Entry {
        ty: 28,
        title: "Shield Station",
        purpose: "The station that runs the shields: a screen with an operator position.",
        requires: &[
            "needed when the design has shields (shield-no-station)",
            "hull volume allocated to shields (shield-no-volume)",
            "an operator position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)",
        ],
        placement: None,
        defaults: &[("posture", Num(0.0)), ("module", Num(0.0))],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16645 (constructor), 16699 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:893-901",
    },
    // StationTransporter
    Entry {
        ty: 29,
        title: "Transporter Station",
        purpose: "The station that runs a transporter: a screen with an operator position and the transporter pad locations.",
        requires: &[
            "no other transporter station in the same room void (transporters-share-room)",
            "no more than the station limit (too-many-transporters)",
            "an operator position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)",
        ],
        placement: None,
        defaults: &[("posture", Num(0.0)), ("module", Num(0.0)), ("effect", Num(0.0))],
        meanings: &[("effect", "Which of the 10 transporter surface effects this station animates, counting from 0.")],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16713-16716 (constructor: m_WhichEffect 0), 16739-16752 (stream), 16791 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1022-1026, 1645-1652",
    },
    // ConsoleCommand
    Entry {
        ty: 30,
        title: "Command Console",
        purpose: "A command station of the older kind: the point where a swivel chair and screen stand, the screen itself coming from a 3D model. It is shown as an icon on the floor.",
        requires: &["a position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)"],
        placement: None,
        defaults: &[("module", Num(0.0))],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:7322-7327; OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16936-16939 (AuScConsole constructor: CID_Invalid), 17102, 17156 (TypeName)",
    },
    // ConsoleEngineer
    Entry {
        ty: 31,
        title: "Engineer Console",
        purpose: "An engineer station of the older kind, shown as a chair-and-screen icon on the floor.",
        requires: &["a position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)"],
        placement: None,
        defaults: &[("module", Num(0.0)), ("effect", Num(0.0))],
        meanings: &[("effect", "Which of the 4 FTL surface effects this console animates, counting from 0.")],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16936-16939, 17163-17166 (constructor: m_WhichEffect 0), 17224 (TypeName)",
    },
    // ConsoleFireControl
    Entry {
        ty: 32,
        title: "Fire Control Console",
        purpose: "A fire control station of the older kind, shown as a chair-and-screen icon on the floor.",
        requires: &["a position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)"],
        placement: None,
        defaults: &[("module", Num(0.0)), ("effect", Num(0.0))],
        meanings: &[("effect", "Which of the 10 weapon surface effects this console animates, counting from 0.")],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16936-16939, 17243-17246 (constructor: m_WhichEffect 0), 17311 (TypeName)",
    },
    // ConsoleHelm
    Entry {
        ty: 33,
        title: "Helm Console",
        purpose: "A helm of the older kind, shown as a chair-and-screen icon on the floor. It counts as the helm the design needs.",
        requires: &["a position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)"],
        placement: None,
        defaults: &[("module", Num(0.0))],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16936-16939, 17369 (constructor), 17423 (TypeName)",
    },
    // ConsoleMedic
    Entry {
        ty: 34,
        title: "Medic Console",
        purpose: "A medic station of the older kind, shown as a chair-and-screen icon on the floor, with a patient position.",
        requires: &["a position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)"],
        placement: None,
        defaults: &[("module", Num(0.0)), ("patient_posture", Num(2.0))],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16936-16939, 17430-17433 (constructor: Patient_Stand), 17512 (TypeName)",
    },
    // ConsoleNavigator
    Entry {
        ty: 35,
        title: "Navigator Console",
        purpose: "A navigator station of the older kind, shown as a chair-and-screen icon on the floor.",
        requires: &["a position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)"],
        placement: None,
        defaults: &[("module", Num(0.0))],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16936-16939, 17662 (constructor), 17716 (TypeName)",
    },
    // ConsolePowerRelay
    Entry {
        ty: 36,
        title: "Power Relay Console",
        purpose: "A power relay station of the older kind, shown as a chair-and-screen icon on the floor.",
        requires: &["a position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)"],
        placement: None,
        defaults: &[("module", Num(0.0))],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16936-16939, 17723 (constructor), 17777 (TypeName)",
    },
    // ConsoleSensor
    Entry {
        ty: 37,
        title: "Sensor Console",
        purpose: "A sensor station of the older kind, shown as a chair-and-screen icon on the floor.",
        requires: &["a position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)"],
        placement: None,
        defaults: &[("module", Num(0.0))],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16936-16939, 17784 (constructor), 17838 (TypeName)",
    },
    // ConsoleShield
    Entry {
        ty: 38,
        title: "Shield Console",
        purpose: "A shield station of the older kind, shown as a chair-and-screen icon on the floor.",
        requires: &["a position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)"],
        placement: None,
        defaults: &[("module", Num(0.0))],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16936-16939, 17850 (constructor), 17904 (TypeName)",
    },
    // ConsoleTransporter
    Entry {
        ty: 39,
        title: "Transporter Console",
        purpose: "A transporter station of the older kind, shown as a chair-and-screen icon on the floor, with the pad locations.",
        requires: &[
            "no other transporter station in the same room void (transporters-share-room)",
            "a position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)",
        ],
        placement: None,
        defaults: &[("module", Num(0.0)), ("effect", Num(0.0))],
        meanings: &[("effect", "Which of the 10 transporter surface effects this console animates, counting from 0.")],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16936-16939, 17911-17914 (constructor: m_WhichEffect 0), 17989 (TypeName)",
    },
    // EnvironmentVoid
    Entry {
        ty: 40,
        title: "Environment Void",
        purpose: "A hull void that holds a breathable natural environment, used in enclosures such as biodomes and platforms. It is not allowed in a spacecraft.",
        requires: &[
            "a building or platform design, not a spacecraft (environment-void)",
            "a closed, flat-faced shell",
        ],
        placement: None,
        defaults: &[("assoc_state", Num(0.0)), ("assoc_part", Num(0.0))],
        meanings: &[
            ("assoc_part", "The door or landing gear this void is tied to; 0 for none. A tied void is only open in the tied state."),
            ("assoc_state", "The state of the tied part in which the void is open (a door is Open at 10)."),
        ],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:13913-13914; OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:22741-22745 (AuScVoid constructor), 28506 (constructor), 28558 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1417-1418",
    },
    // Camera
    Entry {
        ty: 41,
        title: "Camera",
        purpose: "Marks the location of a remote camera, a viewpoint that can be watched from elsewhere.",
        requires: &[],
        placement: Some(Placement::Point),
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:27804 (constructor), 27857 (TypeName); OpenShoresMain@5972fc2 src/lib/designer/commands/spacecraft/systems/ddscremotecamera.cpp:32 (\"Remote Camera location\"); OpenShoresMain@5972fc2 src/lib/atom/entities/structures/dabd.cpp:42163",
    },
    // TroopPost
    Entry {
        ty: 42,
        title: "Troop Post",
        purpose: "A place where a troop stands guard, shown as an icon for the position and posture they take.",
        requires: &[
            "no more troop posts than troop berths (too-many-troop-posts)",
            "a walk-path node that can reach it (post-unreachable)",
        ],
        placement: None,
        defaults: &[("posture", Num(0.0))],
        meanings: &[("posture", "How the occupant stands, sits or lies at the post.")],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:8123-8135; OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:18052-18055 (AuScPost constructor: Occupant_Stand), 18278, 18332 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1441-1450",
    },
    // GroundVehicleParkingSpot
    Entry {
        ty: 43,
        title: "Ground Vehicle Parking Spot",
        purpose: "A spot where a ground vehicle parks aboard. Leave walk-path nodes outside the spot itself.",
        requires: &[],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:18481 (constructor), 18536 (TypeName)",
    },
    // SpaceVehicleParkingSpot
    Entry {
        ty: 44,
        title: "Space Vehicle Parking Spot",
        purpose: "A spot where a space vehicle parks aboard. Keep walk-path nodes out of the spot itself.",
        requires: &[],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:18946 (constructor), 19001 (TypeName)",
    },
    // SpaceVehicleLauncher
    Entry {
        ty: 45,
        title: "Space Vehicle Launcher",
        purpose: "A launch pad for space vehicles, with the point where a launched vehicle leaves the hull.",
        requires: &[],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:19071 (constructor), 19138 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:8880; src/lib/designer/commands/spacecraft/systems/ddsclaunchtube.cpp",
    },
    // BerthCapt
    Entry {
        ty: 46,
        title: "Captain Berth",
        purpose: "Where the captain starts aboard, shown as an icon: a spawn point, not furniture. A spacecraft should have one.",
        requires: &[
            "one in the design (no-captain-berth)",
            "a walk-path node that can reach it (berth-unreachable)",
        ],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:19313 (constructor), 19367 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:999-1000; src/lib/designer/commands/spacecraft/interiors/ddscberth.cpp",
    },
    // BerthCrew
    Entry {
        ty: 47,
        title: "Crew Berth",
        purpose: "Where one NPC crew member starts aboard, shown as an icon: a spawn point, not furniture. A new crew member whose berth is under 4 ft from its station sits down there without walking, and goes back to its berth's room only when every station is taken.",
        requires: &[
            "the game warns when there are fewer crew berths than crew stations (crew-berths-short), and that is only a warning",
            "a walk-path node that can reach it, unless its crew member sits at a station from it or walks a clear straight line there (berth-unreachable)",
        ],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:19374 (constructor), 19428 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1005-1007",
    },
    // BerthOfficer
    Entry {
        ty: 48,
        title: "Officer Berth",
        purpose: "Where an NPC officer starts aboard, shown as an icon: a spawn point, not furniture. A spacecraft with an NPC officer should have one.",
        requires: &[
            "one in the design (no-officer-berth)",
            "a walk-path node that can reach it, unless its officer sits at a command seat from it or walks a clear straight line there (berth-unreachable)",
        ],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:19435 (constructor), 19489 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1002-1003",
    },
    // BerthPassenger
    Entry {
        ty: 49,
        title: "Passenger Berth",
        purpose: "Where one passenger starts aboard, shown as an icon: a spawn point, not furniture.",
        requires: &["a walk-path node that can reach it (berth-unreachable)"],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:19496 (constructor), 19550 (TypeName)",
    },
    // BerthTroop
    Entry {
        ty: 50,
        title: "Troop Berth",
        purpose: "Where one troop starts aboard, shown as an icon: a spawn point, not furniture.",
        requires: &[
            "no more troop posts than troop berths (too-many-troop-posts); the game also warns when there are fewer troop berths than turrets and troop posts (troop-berths-short), and that is only a warning",
            "a walk-path node that can reach it, unless its troop sits at a turret from it or walks a clear straight line there (berth-unreachable)",
        ],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:19557 (constructor), 19611 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1009-1012",
    },
    // GameTable
    Entry {
        ty: 51,
        title: "Game Table",
        purpose: "A table where people sit to play card games, marked as an icon with its seats.",
        requires: &[],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:19618 (constructor), 19672 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:9317-9334; OpenShoresMain@5972fc2 src/lib/atom/entities/structures/dabd.cpp:14668",
    },
    // ContrailEmitter
    Entry {
        ty: 52,
        title: "Contrail Emitter",
        purpose: "Marks a point the craft trails a contrail from.",
        requires: &[],
        placement: Some(Placement::Point),
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:19788 (constructor), 19842 (TypeName); src/lib/designer/commands/spacecraft/systems/ddsccontrailemitter.cpp",
    },
    // HeadlightLens
    Entry {
        ty: 53,
        title: "Headlight Lens",
        purpose: "The lens of a headlight; the game marks this type deprecated (Part_HeadlightLens_Deprecated).",
        requires: &["at least one vertex inside the hull (loose-part-outside-hull)"],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:1341, 9477; OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:19897 (constructor), 19956 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1233-1259",
    },
    // NavLightLens
    Entry {
        ty: 54,
        title: "Nav Light Lens",
        purpose: "The lens of a navigation light, which glows in its color.",
        requires: &["at least one vertex inside the hull (loose-part-outside-hull)"],
        placement: None,
        defaults: &[("color", Three([1.0, 0.0, 0.0]))],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:9561; OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:20122-20125 (constructor: QColor(255,0,0)), 20183 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1233-1259",
    },
    // RotatingBeaconLens
    Entry {
        ty: 55,
        title: "Rotating Beacon Lens",
        purpose: "The lens of a rotating beacon light, which turns about its axis.",
        requires: &["at least one vertex inside the hull (loose-part-outside-hull)"],
        placement: None,
        defaults: &[("color", Three([1.0, 0.0, 0.0]))],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:9656; OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:20235-20239 (constructor: QColor(255,0,0), axis +z), 20312 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1233-1259",
    },
    // StrobeLens
    Entry {
        ty: 56,
        title: "Strobe Lens",
        purpose: "The lens of a strobe light, which flashes.",
        requires: &["at least one vertex inside the hull (loose-part-outside-hull)"],
        placement: None,
        defaults: &[("color", Three([1.0, 0.9921568627450981, 0.9803921568627451]))],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:9754; OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:20361-20364 (constructor: ColorXenonStrobe), 20422 (TypeName); OpenShoresMain@5972fc2 src/lib/graphics/augllight.cpp:40, 200-203",
    },
    // Turret
    Entry {
        ty: 57,
        title: "Turret",
        purpose: "A gun turret, with meshes for its swiveling base, its gun and its firing and reloading frames. It needs an integrated gunner station, which gives it its module.",
        requires: &[
            "a module, from creating an integrated gunner station (turret-no-module)",
            "no more than 30 turrets (too-many-turrets)",
        ],
        placement: None,
        defaults: &[("module", Num(0.0))],
        meanings: &[("module", "The commodity id of the turret's gunner station module; 0 for none, which blocks finalize.")],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:9971-10010 (states); OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:20469-20477 (constructor: CID_Invalid), 20517-20578 (stream), 20659 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:869-881, 1051-1056",
    },
    // PodBay
    Entry {
        ty: 58,
        title: "Pod Bay",
        purpose: "Marks the base point of a pod bay. It does nothing in play: no code of the running game reads it, so it only shows in the designer.",
        requires: &[],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:21233 (constructor), 21287 (TypeName); OpenShoresMain@5972fc2 src/lib/designer/commands/spacecraft/systems/ddscpodbay.cpp:33 (\"Base point of pod bay\"); at OpenShoresMain@063e763 the only files under src/lib that name it are data/designs/auscparts.cpp and .h and the designer folder, and none under src/lib/atom",
    },
    // Sketch
    Entry {
        ty: 59,
        title: "Sketch",
        purpose: "A reference picture shown in the designer for tracing over. It is not part of the final design.",
        requires: &[],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:10398-10402; OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:21339 (constructor), 21399 (TypeName)",
    },
    // LaunchTubeJig
    Entry {
        ty: 60,
        title: "Jig, Launch Tube",
        purpose: "A cutting shape that makes a launch tube door: it cuts one room and one hull, and builds a two-sided door from the hull faces inside it. Jigs are removed when the design is finalized.",
        requires: &["exactly one room and one hull part to cut"],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:21438 (constructor), 21492 (TypeName), 1990-2018, 2166-2239 (JigCutParts)",
    },
    // CuttingJig
    Entry {
        ty: 61,
        title: "Jig, Cutting",
        purpose: "A general cutting shape that cuts the parts it overlaps and keeps nothing from the cut. Jigs are removed when the design is finalized.",
        requires: &[],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:10586; OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:21508 (constructor), 21562 (TypeName)",
    },
    // SpaceVehicleLandingSystem
    Entry {
        ty: 62,
        title: "Runway",
        purpose: "A runway that brings space vehicles back aboard, placed by the end where it terminates.",
        requires: &[],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:21577 (constructor), 21637-21640 (TypeName: \"Runway\"); OpenShoresMain@5972fc2 src/lib/designer/commands/spacecraft/systems/ddsclandingsystem.cpp:34 (\"Terminating end of runway\")",
    },
    // LightBulb
    Entry {
        ty: 63,
        title: "Light Bulb",
        purpose: "The ship's headlight, placed at a point and aimed at another. It lights what is outside the ship, not a room; a ship has one at most.",
        requires: &[],
        placement: Some(Placement::Point),
        defaults: &[("color", Three([1.0, 0.9803921568627451, 0.9568627450980393])), ("fade_linear", Num(0.004999999888241291)), ("fade_square", Num(0.000002322576165170176)), ("inner_cone", Num(180.0)), ("outer_cone", Num(180.0))],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:21718-21725 (constructor: ColorCarbonArc, kL .005, kQ 1/d_SpacecraftLight², cones -1), 21755-21769 (stream), 21814 (TypeName); OpenShoresMain@5972fc2 src/lib/graphics/augllight.cpp:39, 55-58",
    },
    // StatusWorldMap
    Entry {
        ty: 64,
        title: "World Map",
        purpose: "A screen that shows a map of the planet or moon the craft is at, and stars in open space.",
        requires: &[],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:21962 (constructor), 22016 (TypeName); OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:3548",
    },
    // Decal
    Entry {
        ty: 65,
        title: "Decal",
        purpose: "A picture laid on a surface, usually made with a decal jig.",
        requires: &[],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:22040 (constructor), 22094 (TypeName), 2240-2278 (JigCutParts)",
    },
    // EmpireFlag
    Entry {
        ty: 66,
        title: "Empire Flag",
        purpose: "A rectangle that shows the owning empire's flag.",
        requires: &[],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:22132 (constructor), 22186 (TypeName); src/lib/designer/commands/spacecraft/appearance/ddscempireflag.cpp",
    },
    // EmpireName
    Entry {
        ty: 67,
        title: "Empire Name",
        purpose: "A rectangle that shows the owning empire's name.",
        requires: &[],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:22270 (constructor), 22324 (TypeName)",
    },
    // ShipName
    Entry {
        ty: 68,
        title: "Spacecraft Name",
        purpose: "A name decal that shows the craft's name.",
        requires: &[],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:22404 (constructor), 22458 (TypeName); src/lib/designer/commands/spacecraft/interiors/ddscshipname.cpp",
    },
    // CaptName
    Entry {
        ty: 69,
        title: "Captain's Name",
        purpose: "A name decal that shows the captain's name.",
        requires: &[],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:22538 (constructor), 22592 (TypeName)",
    },
    // DecalJig
    Entry {
        ty: 70,
        title: "Jig, Decal",
        purpose: "A shape that makes a decal from the surface it covers, without cutting the surface. Jigs are removed when the design is finalized.",
        requires: &[],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:22672 (constructor), 22726 (TypeName), 2240-2278 (JigCutParts)",
    },
    // HullVoid
    Entry {
        ty: 71,
        title: "Hull Void",
        purpose: "Removes collision from part of the hull so people can pass through it, as they must at a hull door's opening. The finalize report warns when a hull door's Open state has no hull void tied to it.",
        requires: &[
            "a closed, flat-faced shell (void-faces-not-planar, void-not-closed)",
            "for a hull door: tied to the door's Open state",
        ],
        placement: None,
        defaults: &[("assoc_state", Num(0.0)), ("assoc_part", Num(0.0))],
        meanings: &[
            ("assoc_part", "The door or landing gear this void is tied to; 0 for none. A tied void is only open in the tied state."),
            ("assoc_state", "The state of the tied part in which the void is open (a door is Open at 10)."),
        ],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:22741-22745 (AuScVoid constructor), 23416 (constructor), 23469 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1104-1113, 1552-1575",
    },
    // RoomVoid
    Entry {
        ty: 72,
        title: "Room Void",
        purpose: "The walkable, breathable space inside a room; a room part on its own adds no space to stand in. Its group name ties it to a room for lighting and air pressure, and the finalize report warns when it has none.",
        requires: &[
            "at least one room void in the design (no-room-voids)",
            "a group name for lighting and air pressure (room-void-no-group)",
            "set inside its room, short of the walls, floor and ceiling (per the OpenShores wiki: roughly 0.5 m, 0.1 m and 3 m of headroom)",
            "a closed, flat-faced shell (void-faces-not-planar, void-not-closed)",
            "a walk-path node that people inside can see in a straight line (room-uncovered)",
        ],
        placement: None,
        defaults: &[("assoc_state", Num(0.0)), ("assoc_part", Num(0.0)), ("gravity", Num(0.0)), ("gravity_up", Three([0.0, 0.0, 1.0])), ("access", Num(0.0))],
        meanings: &[
            ("assoc_part", "The door or landing gear this void is tied to; 0 for none. A tied void is only open in the tied state."),
            ("assoc_state", "The state of the tied part in which the void is open (a door is Open at 10)."),
        ],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:23476-23480 (constructor: m_Access 0, G_Natural), 23497-23543 (stream), 23643 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:11836-11841; OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1166-1170, 1427-1431",
    },
    // WalkPath
    Entry {
        ty: 73,
        title: "Walk Path",
        purpose: "One segment of the path network NPCs use to get around inside the craft, joined to others where an end of one meets an end of another. Without any paths the finalize report warns that NPCs cannot find their way inside.",
        requires: &[
            "joined end to end with other segments into one network (network-split)",
            "segment ends raised off the floor (per the OpenShores wiki, at least 0.5 m)",
            "a clear straight line from each room to one of its nodes (room-uncovered)",
            "not running through walls (path-through-solid), and ends not blocked (path-end-blocked)",
            "through a closable door: tied to the door (its Open state), or crew don't open it (door-path-untied)",
            "across a floor hatch: not tied to the hatch in a state other than Open, or crew open the hatch and walk over the hole (hatch-crossed-open)",
            "not through a door with Decor access, or a Decor Automatic one that starts locked: crew never open one, so they stop at it while it is shut (decor-door-blocks-path)",
        ],
        placement: Some(Placement::Segment),
        defaults: &[("assoc_state", Num(0.0)), ("assoc_part", Num(0.0))],
        meanings: &[
            ("assoc_part", "The door this segment passes through; 0 for none. NPCs open the door to pass."),
            ("assoc_state", "The state of the tied door in which the segment can be used: the door's Open state, 10."),
        ],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:23791-23795 (AuScPath constructor), 23812-23852 (stream), 24480, 24534 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1189-1230, 1656-1657",
    },
    // Ladder
    Entry {
        ty: 74,
        title: "Ladder Path",
        purpose: "Crew climb a ladder from end 1, the bottom, to end 2, the top, so a ladder with its top end first climbs down. It joins the walk network at its ends.",
        requires: &[
            "joined to the walk network at its ends",
            "its top end raised past the ledge it reaches, so climbers can get off (per the OpenShores wiki)",
            "set a little away from the ladder mesh (per the OpenShores wiki)",
            "not through a door with Decor access, or a Decor Automatic one that starts locked: crew never open one, so they stop at it while it is shut (decor-door-blocks-path)",
        ],
        placement: Some(Placement::Segment),
        defaults: &[("assoc_state", Num(0.0)), ("assoc_part", Num(0.0))],
        meanings: &[
            ("assoc_part", "The door this ladder passes through; 0 for none."),
            ("assoc_state", "The state of the tied door in which the ladder can be used: the door's Open state, 10."),
        ],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:24541-24544 (constructor: m_Ladder), 24562 (stream: m_Facing), 24620 (TypeName); src/lib/designer/commands/spacecraft/interiors/ddscladderpath.cpp",
    },
    // PanelCapacitor
    Entry {
        ty: 75,
        title: "Capacitor Service Panel",
        purpose: "A service panel for the capacitor, which crew use to repair it.",
        requires: &[],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:14896 (constructor), 14950 (TypeName)",
    },
    // WaterVehicleParkingSpot
    Entry {
        ty: 76,
        title: "Water Vehicle Parking Spot",
        purpose: "A spot where a water vehicle parks. Keep walk-path nodes out of the spot itself.",
        requires: &[],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:24663 (constructor), 24718 (TypeName)",
    },
    // Barrier
    Entry {
        ty: 77,
        title: "Barrier",
        purpose: "An invisible collision shape that people cannot pass through, which can also serve as a floor or a ramp. Tied to a door or landing gear, it stops nobody in the game, whatever state that is in: people walk through it. It still catches a fall, as a floor does, and stops shots and sight.",
        requires: &[],
        placement: None,
        defaults: &[("assoc_state", Num(0.0)), ("assoc_part", Num(0.0))],
        meanings: &[
            ("assoc_part", "The door or landing gear this barrier is tied to; 0 for none, which a barrier needs to block people."),
            ("assoc_state", "The state of the tied part that the barrier names. The game never finds the part in it, so a tied barrier does not block people in any state."),
        ],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:24792-24796 (constructor), 24811-24842 (stream), 25475 (TypeName)",
    },
    // RocketParkingSpot
    Entry {
        ty: 78,
        title: "Space Rocket Parking Spot",
        purpose: "A spot where a space rocket parks. Keep walk-path nodes out of the spot itself.",
        requires: &[],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:25541 (constructor), 25595 (TypeName)",
    },
    // Site
    Entry {
        ty: 79,
        title: "Site",
        purpose: "The ground a building stands on: how the terrain under it is graded and paved, and what happens to the grass, shrubs, trees and rocks there. Site meshes are not visible in the final model.",
        requires: &[],
        placement: None,
        defaults: &[("grade", Num(1.0)), ("grass", Num(0.0)), ("pavement", Num(0.0)), ("shrubs", Num(0.0)), ("blend", Num(0.0)), ("trees", Num(0.0)), ("rocks", Num(0.0))],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:25664-25673 (constructor: Level, WORLDTEX_ConstructionZone, the rest 0), 25697-25767 (stream), 25833 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:12822-12840",
    },
    // Tree
    Entry {
        ty: 80,
        title: "Tree",
        purpose: "Marks where a tree grows on a site.",
        requires: &[],
        placement: None,
        defaults: &[("plant", Num(0.0))],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:26218-26221 (constructor: CID_Invalid), 26278 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:13022",
    },
    // Shrub
    Entry {
        ty: 81,
        title: "Shrub",
        purpose: "Marks where a shrub grows on a site.",
        requires: &[],
        placement: None,
        defaults: &[("plant", Num(0.0))],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:26360-26363 (constructor: CID_Invalid), 26420 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:13103",
    },
    // Fence
    Entry {
        ty: 82,
        title: "Fence",
        purpose: "One segment of a fence or wall around a building site, in one of the fence styles.",
        requires: &[],
        placement: Some(Placement::Segment),
        defaults: &[("fence_style", Num(3.0))],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:26502-26506 (constructor: WireT), 26523-26555 (stream), 26586 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:13184-13204",
    },
    // CitizenPost
    Entry {
        ty: 83,
        title: "Citizen Post",
        purpose: "A place where a citizen stands or sits in a building, shown as an icon for the position and posture they take.",
        requires: &["no more than 100 citizen posts (too-many-citizen-posts)"],
        placement: None,
        defaults: &[("posture", Num(0.0))],
        meanings: &[("posture", "How the occupant stands, sits or lies at the post.")],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:18052-18055 (AuScPost constructor: Occupant_Stand), 18339, 18393 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1433-1439",
    },
    // LivestockPost
    Entry {
        ty: 84,
        title: "Livestock Post",
        purpose: "A place where livestock stands, shown as an icon. Up to 2 are used at a time, picked at random.",
        requires: &["no more than 10 livestock posts (too-many-livestock-posts)"],
        placement: None,
        defaults: &[("posture", Num(0.0))],
        meanings: &[("posture", "How the animal stands, sits or lies at the post.")],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:18052-18055 (AuScPost constructor: Occupant_Stand), 18400, 18454 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1452-1461",
    },
    // SpacecraftParkingSpot
    Entry {
        ty: 85,
        title: "Spacecraft Parking Spot",
        purpose: "Marks a spot where a spacecraft parks, but only on a building: the game reads it from a building for its airport beacon and for where visiting ships land. On a ship it does nothing in play, and the ship's report only counts it.",
        requires: &[],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:27677 (constructor), 27732 (TypeName); read from a building by OpenShoresMain@063e763 src/lib/atom/entities/structures/dabd.cpp:9548-9638 and 30645-30650, OpenShoresMain@063e763 src/lib/atom/entities/actors/dasentient.cpp:7362-7428 and OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldll.cpp:4649; counted in a ship's report only, OpenShoresMain@063e763 src/lib/data/designs/auscreport.cpp:3042-3045",
    },
    // StationDesigner
    Entry {
        ty: 86,
        title: "Designer Station",
        purpose: "A station for working the designer: a screen with an operator position.",
        requires: &[],
        placement: None,
        defaults: &[("posture", Num(0.0)), ("module", Num(0.0))],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:15840 (constructor), 15894 (TypeName)",
    },
    // LightLens
    Entry {
        ty: 87,
        title: "Light Lens",
        purpose: "The lens of a light, which glows in its color.",
        requires: &["at least one vertex inside the hull (loose-part-outside-hull)"],
        placement: None,
        defaults: &[("color", Three([1.0, 0.7058823529411765, 0.4392156862745098]))],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:9873; OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:20006-20009 (constructor: ColorSodiumVapor), 20072 (TypeName); OpenShoresMain@5972fc2 src/lib/graphics/augllight.cpp:31, 170-173",
    },
    // BerthName
    Entry {
        ty: 88,
        title: "Berth Assignee's Name",
        purpose: "A name decal that shows the name of whoever is assigned the berth it is tied to.",
        requires: &["tied to a berth (per the OpenShores wiki)"],
        placement: None,
        defaults: &[("assoc_part", Num(0.0))],
        meanings: &[("assoc_part", "The berth whose occupant's name the decal shows; 0 for none.")],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:13814-13816; OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:28354-28357 (constructor: m_PartId 0), 28414 (TypeName)",
    },
    // BuildZone
    Entry {
        ty: 89,
        title: "Build Zone",
        purpose: "Marks the areas of a platform where buildings can be built.",
        requires: &[],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:13982; OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:28614 (constructor), 28672 (TypeName)",
    },
    // ItemSpot
    Entry {
        ty: 92,
        title: "Item Spot",
        purpose: "A placement spot that holds an item, by its commodity, at a rotation, with a switch.",
        requires: &[],
        placement: None,
        defaults: &[("commodity", Num(0.0)), ("rotation", Num(0.0)), ("switch", Num(2.0))],
        meanings: &[
            ("commodity", "The commodity the spot holds, 0 for none. The game reads a stored value outside its commodity list (1 to 673) as none."),
            ("switch", "The spot's switch: Off, On or None (None in all but one of the Lancer's spots)."),
        ],
        source: "AuScItemSpot (AuScPart::Create, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:222-223; Part_ItemSpot = 92, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:1385). A Hazeron Starship file stores the spots as types 90 and 91, which the game reads at part version 0x12 or newer as 92 and 93 (StarshipPartType, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:776-786); Drydock reads them the same way and writes the stored number back. Defaults from its constructor (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:18610-18615): commodity CID_Invalid (0, OpenShoresMain@5972fc2 src/lib/global/world/dbcommodity.h:258), rotation 0, switch None",
    },
    // VehicleSpot
    Entry {
        ty: 93,
        title: "Vehicle Spot",
        purpose: "A placement spot that holds a vehicle, by its commodity, at a rotation.",
        requires: &[],
        placement: None,
        defaults: &[("commodity", Num(0.0)), ("rotation", Num(0.0))],
        meanings: &[("commodity", "The commodity the spot holds, 0 for none. The game reads a stored value outside its commodity list (1 to 673) as none.")],
        source: "AuScVehicleSpot (AuScPart::Create, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:224-225; Part_VehicleSpot, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:1386). A Hazeron Starship file stores the spots as types 90 and 91, which the game reads at part version 0x12 or newer as 92 and 93 (StarshipPartType, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:776-786); Drydock reads them the same way and writes the stored number back. Defaults from its constructor (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:18783-18787): commodity CID_Invalid (0, OpenShoresMain@5972fc2 src/lib/global/world/dbcommodity.h:258), rotation 0",
    },
    // OldPlan
    Entry {
        ty: 94,
        title: "Old Plan",
        purpose: "Carries a whole pre-Starship ship design, and the game client turns it into hull, room and door parts each time it loads the design, without saving them. The game skips the door checks, the path-end checks and the no-paths warning for any plan, and without those parts it takes the hull volume and the rooms' light from a compact plan; Drydock reads a plan and follows those rules, but can't build one or the parts the client makes from it.",
        requires: &[],
        placement: None,
        defaults: &[],
        meanings: &[],
        source: "AuScOldPlan (AuScPart::Create, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:318-319; Part_OldPlan, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:1387); its record, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:28010-28063; TypeName, :28301-28304",
    },
];
